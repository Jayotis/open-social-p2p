//! Scarcity first on the simulated network (ADR 0047 §4.4): Kim's node
//! counts the copies other subscribers hold, fetches the scarce files first,
//! and lets a copy go only when enough others check out now, or at once when
//! the owner's limits say so.
//!
//! Counting copies is for the preservation stage since ADR 0047's
//! amendment of 2026-12-10 (stage 9b); these tests turn it on
//! (`SimSettings::community_counting`).

use std::path::{Path, PathBuf};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{Received, StandingEvent},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
    rpc::{ClientRequest, ClientResponse},
};

const MB: u64 = 1 << 20;

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// A node aiming for `copies` confirmed copies elsewhere, its copies
/// waiting an hour before they're checked again: tests make them due.
async fn start(root: &Path, net: &SimNet, name: &str, copies: usize) -> Node {
    start_with(root, net, name, copies, |_| {}).await
}

/// As `start`, with `tweak` made to its settings. A copy due to be let go
/// goes at once, as no claim hold is set, unless `tweak` sets one.
async fn start_with(
    root: &Path,
    net: &SimNet,
    name: &str,
    copies: usize,
    tweak: impl FnOnce(&mut SimSettings),
) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let mut sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_copies: copies,
        community_release_delay: std::time::Duration::from_secs(3600),
        community_claim_hold: std::time::Duration::ZERO,
        record_standing_events: true,
        community_counting: true,
        ..SimSettings::default()
    };
    tweak(&mut sim);
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
    let published = osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64);
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published,
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

fn founding(by: &SecretKey, name: &str) -> (SignedObject, CommunityId) {
    let founded = sign(
        by,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: name.into(),
            members: vec![by.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    );
    let id = CommunityId::of_founding(founded.id());
    (founded, id)
}

fn note(
    by: &SecretKey,
    community: CommunityId,
    text: &str,
    media: &[CommunityMedia],
) -> SignedObject {
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: text.into(),
        media: media.to_vec(),
    });
    sign(by, Some(community), body)
}

fn write(node: &Node, obj: &SignedObject) {
    assert!(matches!(
        node.receive_community(obj, None).unwrap(),
        Received::Stored { .. }
    ));
}

/// `mb` megabytes no other file shares.
fn some_file(dir: &Path, name: &str, mb: usize) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0; mb << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    path
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

async fn problems(node: &Node) -> Vec<String> {
    match node.handle(ClientRequest::Status).await {
        ClientResponse::Status(status) => status.problems,
        other => panic!("{other:?}"),
    }
}

/// Alice's node founds Gardeners and posts a note with `name`, a file of
/// `mb` megabytes.
struct Gardeners {
    alice: SecretKey,
    node: Node,
    id: CommunityId,
}

impl Gardeners {
    async fn found(root: &Path, net: &SimNet, copies: usize) -> Self {
        Self::found_with(root, net, copies, |_| {}).await
    }

    /// As `found`, with `tweak` made to Alice's node's settings.
    async fn found_with(
        root: &Path,
        net: &SimNet,
        copies: usize,
        tweak: impl FnOnce(&mut SimSettings),
    ) -> Self {
        let node = start_with(root, net, "Alice", copies, tweak).await;
        let alice = SecretKey::generate();
        let (founded, id) = founding(&alice, "Gardeners");
        write(&node, &founded);
        node.subscribe_community(&id, None).await.unwrap();
        Self { alice, node, id }
    }

    async fn post(&self, root: &Path, name: &str, mb: usize) -> CommunityMedia {
        let file = self
            .node
            .import_community_file(&self.id, &some_file(root, name, mb))
            .await
            .unwrap();
        write(&self.node, &note(&self.alice, self.id, name, &[file]));
        file
    }
}

/// Kim's node subscribes to Gardeners through Alice's and fetches file 1,
/// while Alice's is the only other copy. Then Bob's, Carol's and Dan's
/// fetch it too, and Kim adds them as contacts, until all four are reachable
/// peers of hers and she counts at least `copies` confirmed copies of file 1
/// elsewhere. (Had they held it first, Kim would have counted the target
/// and never fetched it.)
async fn four_holders(
    root: &Path,
    net: &SimNet,
    gardeners: &Gardeners,
    copies: usize,
) -> (Node, Vec<Node>, CommunityMedia) {
    let one = gardeners.post(root, "one", 4).await;
    let alices = media(&gardeners.node).await;
    let kim = start(root, net, "Kim", copies).await;
    kim.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "Kim didn't fetch file 1");
    // The standing event log (ADR 0048 §5.6): the fetch, not held before,
    // and the file done, with Alice as the author of what names it.
    let log: Vec<_> = kim
        .take_standing_events()
        .into_iter()
        .map(|l| l.event)
        .collect();
    assert!(
        log.iter().any(
            |e| matches!(e, StandingEvent::FileAsked { blob, held_before: false, peers, .. }
            if *blob == one.blob && !peers.is_empty())
        ),
        "{log:?}"
    );
    assert!(
        log.iter().any(
            |e| matches!(e, StandingEvent::FileDone { blob, authors, sources, .. }
            if *blob == one.blob && *authors == [gardeners.alice.public()] && !sources.is_empty())
        ),
        "{log:?}"
    );
    let mut others = Vec::new();
    for name in ["Bob", "Carol", "Dan"] {
        let node = start(root, net, name, copies).await;
        node.subscribe_community(&gardeners.id, Some(alices))
            .await
            .unwrap();
        node.pull_communities().await.unwrap();
        assert!(held(&node, &one.blob).await, "{name} didn't fetch file 1");
        let contact = ClientRequest::CommunityContact {
            community: gardeners.id,
            endpoint: media(&node).await,
        };
        assert!(matches!(kim.handle(contact).await, ClientResponse::Ok));
        others.push(node);
    }
    for _ in 0..8 {
        kim.pull_communities().await.unwrap();
        let (reachable, _) = kim.community_peers(&gardeners.id).unwrap();
        if reachable.len() == 4 && kim.community_copies(&gardeners.id, &one.blob).unwrap() >= copies
        {
            break;
        }
    }
    let (reachable, _) = kim.community_peers(&gardeners.id).unwrap();
    assert_eq!(reachable.len(), 4);
    let counted = kim.community_copies(&gardeners.id, &one.blob).unwrap();
    assert!(counted >= copies, "Kim counts {counted} copies of file 1");
    (kim, others, one)
}

/// Kim's budget holds one file. A scarcer file 2 wants the room: file 1,
/// with copies elsewhere, waits to be let go, and goes once at least 2
/// others pass a fresh check, so file 2 comes. A file 3 then finds no copy
/// that can go for it, and Kim is told.
#[tokio::test(flavor = "multi_thread")]
async fn a_scarce_file_takes_the_room_of_one_others_hold_checked_again() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(71);
    let gardeners = Gardeners::found(dir.path(), &net, 2).await;
    let (kim, _others, one) = four_holders(dir.path(), &net, &gardeners, 2).await;
    kim.set_community_quota(5 * MB).await.unwrap();
    assert!(held(&kim, &one.blob).await, "file 1 went at once");

    let two = gardeners.post(dir.path(), "two", 4).await;
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &two.blob).await, "file 2 came past the budget");
    assert!(held(&kim, &one.blob).await, "file 1 went without its wait");
    assert_eq!(kim.community_releases_due_now().unwrap(), 1);
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &one.blob).await, "file 1 wasn't let go");
    // Kim's `have` turns were spent within the hour, so she knows nothing
    // of file 2's copies: a fetch tries 3 of her 4 peers at random (ADR
    // 0047 §4.4, amended 2026-12-07). If Alice, the only holder, wasn't
    // among them, the 3 said no and the next round asks her.
    for _ in 0..2 {
        kim.pull_communities().await.unwrap();
        if held(&kim, &two.blob).await {
            break;
        }
    }
    assert!(held(&kim, &two.blob).await, "file 2 didn't come");

    // File 2 has only Alice's copy: nothing can go for file 3.
    let three = gardeners.post(dir.path(), "three", 4).await;
    kim.pull_communities().await.unwrap();
    assert_eq!(kim.community_releases_due_now().unwrap(), 0);
    assert!(!held(&kim, &three.blob).await);
    let told = problems(&kim).await;
    assert!(
        told.iter()
            .any(|p| p.contains("wants more room than its share")),
        "{told:?}"
    );
}

/// As above, but when file 1's wait is over, only Alice's copy checks out:
/// the release is cancelled and file 1 kept, though Kim counted copies
/// enough before the wait.
#[tokio::test(flavor = "multi_thread")]
async fn a_release_with_too_few_fresh_confirmations_is_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(72);
    let gardeners = Gardeners::found(dir.path(), &net, 2).await;
    let (kim, others, one) = four_holders(dir.path(), &net, &gardeners, 2).await;
    kim.set_community_quota(5 * MB).await.unwrap();
    let two = gardeners.post(dir.path(), "two", 4).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await);

    // Bob, Carol and Dan pause Gardeners while file 1 waits.
    for other in &others {
        let pause = ClientRequest::CommunityPause {
            community: gardeners.id,
        };
        assert!(matches!(other.handle(pause).await, ClientResponse::Ok));
    }
    let before = kim.community_copies(&gardeners.id, &one.blob).unwrap();
    assert!(before >= 2, "{before}");
    assert_eq!(kim.community_releases_due_now().unwrap(), 1);
    kim.pull_communities().await.unwrap();
    assert!(
        held(&kim, &one.blob).await,
        "file 1 went on old confirmations"
    );
    assert!(!held(&kim, &two.blob).await);
    // Kept for 7 days: nothing else waits, and from the next round Kim is
    // told.
    assert_eq!(kim.community_releases_due_now().unwrap(), 0);
    kim.pull_communities().await.unwrap();
    assert_eq!(kim.community_releases_due_now().unwrap(), 0);
    assert!(held(&kim, &one.blob).await);
    let told = problems(&kim).await;
    assert!(
        told.iter()
            .any(|p| p.contains("wants more room than its share")),
        "{told:?}"
    );
}

/// Kim holds three files, none with the target of 5 copies elsewhere: file
/// 1 with 3, file 2 with 2, file 3 with none. Lowering her budget to one
/// file lets files 1 and 2 go at once, file 3, the scarcest, last. Then the
/// disk under its floor lets file 3 go too, at once, and nothing comes.
#[tokio::test(flavor = "multi_thread")]
async fn the_owners_limits_are_met_at_once_scarcest_last() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(73);
    let gardeners = Gardeners::found(dir.path(), &net, 5).await;
    let files = [
        gardeners.post(dir.path(), "one", 2).await,
        gardeners.post(dir.path(), "two", 2).await,
        gardeners.post(dir.path(), "three", 2).await,
    ];
    let kim = start(dir.path(), &net, "Kim", 5).await;
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    kim.pull_communities().await.unwrap();
    for f in &files {
        assert!(held(&kim, &f.blob).await);
    }
    let others: Vec<EndpointId> = (1..=3u8)
        .map(|b| SecretKey::from_bytes(&[b; 32]).public())
        .collect();
    for (f, copies) in files.iter().zip([3, 2, 0]) {
        for peer in &others[..copies] {
            kim.note_community_copy(&gardeners.id, &f.blob, peer)
                .unwrap();
        }
    }

    kim.set_community_quota(3 * MB).await.unwrap();
    assert!(!held(&kim, &files[0].blob).await);
    assert!(!held(&kim, &files[1].blob).await);
    assert!(held(&kim, &files[2].blob).await, "the scarcest went");
    assert_eq!(kim.community_releases_due_now().unwrap(), 0);

    kim.set_community_quota(100 * MB).await.unwrap();
    kim.set_community_disk_floor(u64::MAX / 2);
    kim.pull_communities().await.unwrap();
    for f in &files {
        assert!(!held(&kim, &f.blob).await, "a file stayed or came");
    }
    let told = problems(&kim).await;
    assert!(
        told.iter().any(|p| p.contains("the disk is nearly full")),
        "{told:?}"
    );
}

/// A failed check is judged by what it shows. Kim's node holds files 1 and
/// 2, with Alice's node's copies. A subscriber holding neither has just
/// claimed file 1, and one that can't be reached claims file 2. The lie fails: the
/// liar's claims aren't taken for a while. The node out of reach isn't held
/// to account: its claim stays, unconfirmed, to be checked again.
#[tokio::test(flavor = "multi_thread")]
async fn a_claim_is_judged_by_its_check() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(74);
    let gardeners = Gardeners::found(dir.path(), &net, 2).await;
    let one = gardeners.post(dir.path(), "one", 1).await;
    let two = gardeners.post(dir.path(), "two", 1).await;
    let kim = start(dir.path(), &net, "Kim", 2).await;
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await && held(&kim, &two.blob).await);
    // A subscriber with no room for files holds none of them.
    let liars_node = start(dir.path(), &net, "Liar", 2).await;
    // Room for records, none for a 1 MB file.
    liars_node.set_community_quota(64 * 1024).await.unwrap();
    liars_node
        .subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    liars_node.pull_communities().await.unwrap();
    assert!(!held(&liars_node, &one.blob).await);
    let liar = media(&liars_node).await;
    let away = SecretKey::generate().public();
    kim.note_community_claim(&gardeners.id, &one.blob, &liar)
        .unwrap();
    kim.note_community_claim(&gardeners.id, &two.blob, &away)
        .unwrap();
    kim.pull_communities().await.unwrap();
    assert_eq!(kim.community_copies(&gardeners.id, &one.blob).unwrap(), 1);
    assert!(
        !kim.community_claimed(&gardeners.id, &one.blob, &liar)
            .unwrap()
    );
    kim.note_community_claim(&gardeners.id, &one.blob, &liar)
        .unwrap();
    assert!(
        !kim.community_claimed(&gardeners.id, &one.blob, &liar)
            .unwrap(),
        "the liar's claims are taken"
    );
    assert!(
        kim.community_claimed(&gardeners.id, &two.blob, &away)
            .unwrap()
    );
    assert_eq!(kim.community_copies(&gardeners.id, &two.blob).unwrap(), 1);
}

/// File 1 waits to be let go for file 2, then Kim raises her budget before
/// its wait is over: the room isn't needed, file 1 stays, and file 2 comes.
#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_copy_stays_when_its_room_isnt_needed() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(75);
    let gardeners = Gardeners::found(dir.path(), &net, 2).await;
    let (kim, _others, one) = four_holders(dir.path(), &net, &gardeners, 2).await;
    kim.set_community_quota(5 * MB).await.unwrap();
    let two = gardeners.post(dir.path(), "two", 4).await;
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &two.blob).await);

    kim.set_community_quota(100 * MB).await.unwrap();
    assert_eq!(kim.community_releases_due_now().unwrap(), 1);
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "file 1 went though not needed");
    // As in `a_scarce_file_takes_the_room_of_one_others_hold_checked_again`:
    // Kim knows nothing current of file 2's copies, so a fetch tries 3 of
    // her 4 peers at random. If Alice, the only holder, wasn't among them,
    // the 3 said no and are left out, and the next round asks her.
    if !held(&kim, &two.blob).await {
        kim.pull_communities().await.unwrap();
    }
    assert!(held(&kim, &one.blob).await, "file 1 went though not needed");
    assert!(held(&kim, &two.blob).await, "file 2 didn't come");
    assert_eq!(kim.community_releases_due_now().unwrap(), 0);
}

/// Kim's and Lee's budgets each hold files 1 and 2, both with the target of
/// copies confirmed elsewhere. Alice posts files 3 and 4, scarcer. Lee's
/// node is set to hold room for one file at a time, as before the amendment
/// of 2026-12-09: one copy waits to be let go. Kim's holds room for two at
/// once: both copies wait, side by side.
#[tokio::test(flavor = "multi_thread")]
async fn room_is_held_for_several_files_only_when_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(76);
    let gardeners = Gardeners::found(dir.path(), &net, 2).await;
    let early = [
        gardeners.post(dir.path(), "one", 2).await,
        gardeners.post(dir.path(), "two", 2).await,
    ];
    let others: Vec<EndpointId> = (1..=2u8)
        .map(|b| SecretKey::from_bytes(&[b; 32]).public())
        .collect();
    let mut nodes = Vec::new();
    for (name, room_files) in [("Kim", 2), ("Lee", 1)] {
        let node = start_with(dir.path(), &net, name, 2, |s| {
            s.community_room_files = room_files;
        })
        .await;
        node.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
            .await
            .unwrap();
        node.pull_communities().await.unwrap();
        node.pull_communities().await.unwrap();
        for f in &early {
            assert!(held(&node, &f.blob).await, "{name} didn't fetch a file");
            for peer in &others {
                node.note_community_copy(&gardeners.id, &f.blob, peer)
                    .unwrap();
            }
        }
        // Room for the two files and the records, not a third file.
        node.set_community_quota(5 * MB).await.unwrap();
        for f in &early {
            assert!(held(&node, &f.blob).await, "{name}'s file went at once");
        }
        nodes.push((name, node));
    }

    let later = [
        gardeners.post(dir.path(), "three", 2).await,
        gardeners.post(dir.path(), "four", 2).await,
    ];
    for ((name, node), waiting) in nodes.iter().zip([2, 1]) {
        node.pull_communities().await.unwrap();
        for f in &later {
            assert!(
                !held(node, &f.blob).await,
                "{name}: a file came past the budget"
            );
        }
        assert_eq!(
            node.community_releases_due_now().unwrap(),
            waiting,
            "{name}'s copies waiting"
        );
    }
}

/// A copy stays a while after its node tells a peer it holds it, or after
/// the node starts: a peer that checks it within 10 minutes of the claim
/// and hears "not held" takes the claim for a lie (ADR 0051). Kim's and
/// Lee's budgets each hold files 1 and 2, with copies confirmed elsewhere,
/// and Alice posts file 3: a copy of each waits to be let go, made due at
/// once. Kim's node, just started with the claim hold, keeps it waiting.
/// Lee's, with none, checks it now; its confirmations don't check out, so
/// the release is cancelled and nothing waits.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_waits_a_while_after_its_node_says_it_holds_it() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(77);
    let gardeners = Gardeners::found(dir.path(), &net, 2).await;
    let early = [
        gardeners.post(dir.path(), "one", 2).await,
        gardeners.post(dir.path(), "two", 2).await,
    ];
    let others: Vec<EndpointId> = (1..=2u8)
        .map(|b| SecretKey::from_bytes(&[b; 32]).public())
        .collect();
    // The hold as amended 2026-12-09; off by default since 2026-12-10.
    let set = std::time::Duration::from_secs(11 * 60);
    assert!(SimSettings::default().community_claim_hold.is_zero());
    let mut nodes = Vec::new();
    for (name, hold) in [("Kim", set), ("Lee", std::time::Duration::ZERO)] {
        let node = start_with(dir.path(), &net, name, 2, |s| {
            s.community_claim_hold = hold;
        })
        .await;
        node.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
            .await
            .unwrap();
        node.pull_communities().await.unwrap();
        node.pull_communities().await.unwrap();
        for f in &early {
            assert!(held(&node, &f.blob).await, "{name} didn't fetch a file");
            for peer in &others {
                node.note_community_copy(&gardeners.id, &f.blob, peer)
                    .unwrap();
            }
        }
        node.set_community_quota(5 * MB).await.unwrap();
        nodes.push((name, node));
    }

    let three = gardeners.post(dir.path(), "three", 2).await;
    for ((name, node), still_waiting) in nodes.iter().zip([1, 0]) {
        node.pull_communities().await.unwrap();
        assert_eq!(
            node.community_releases_due_now().unwrap(),
            1,
            "{name}: a copy should wait for file 3"
        );
        node.pull_communities().await.unwrap();
        for f in &early {
            assert!(held(node, &f.blob).await, "{name}: a copy went");
        }
        assert!(!held(node, &three.blob).await);
        assert_eq!(
            node.community_releases_due_now().unwrap(),
            still_waiting,
            "{name}'s copies still waiting"
        );
    }
}

/// Alice's node sends at most one whole copy of a file an hour. Kim's node
/// fetches files 1 to 4 from it. Lee's, aiming for 3 copies elsewhere so
/// the 2 it finds don't do, fetches them next: it finds Alice's busy for
/// each and gets them from Kim's. Alice's node sent one copy of each.
/// (With no limit, Lee's node takes each from Alice's or Kim's at random.)
#[tokio::test(flavor = "multi_thread")]
async fn a_file_past_its_copies_for_the_hour_comes_from_another_holder() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(82);
    let gardeners = Gardeners::found_with(dir.path(), &net, 2, |s| {
        s.community_file_copies_an_hour = 1;
        // Alice's node busy at its per-file limit for files she has just
        // posted is what this tests: her first spread off (ADR 0047,
        // amended 2026-12-13, item 4).
        s.community_first_spread = false;
    })
    .await;
    let mut files = Vec::new();
    for name in ["one", "two", "three", "four"] {
        files.push(gardeners.post(dir.path(), name, 1).await);
    }
    let alices = media(&gardeners.node).await;
    let kim = start(dir.path(), &net, "Kim", 2).await;
    kim.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    pull_until_held(&kim, &files).await;
    for f in &files {
        assert!(held(&kim, &f.blob).await, "Kim didn't fetch a file");
    }
    let sent = gardeners.node.community_traffic();
    assert_eq!((sent.whole_files, sent.media_bytes), (4, 4 * MB));

    let lee = start(dir.path(), &net, "Lee", 3).await;
    lee.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    let contact = ClientRequest::CommunityContact {
        community: gardeners.id,
        endpoint: media(&kim).await,
    };
    assert!(matches!(lee.handle(contact).await, ClientResponse::Ok));
    pull_until_held(&lee, &files).await;
    for f in &files {
        assert!(held(&lee, &f.blob).await, "Lee didn't get a file");
    }
    let sent = gardeners.node.community_traffic();
    assert_eq!(
        (sent.whole_files, sent.media_bytes),
        (4, 4 * MB),
        "Alice's node sent more than one copy of a file within the hour"
    );
}

/// Pulls, at most 6 times, until `node` holds every one of `files`.
async fn pull_until_held(node: &Node, files: &[CommunityMedia]) {
    for _ in 0..6 {
        node.pull_communities().await.unwrap();
        let mut all = true;
        for f in files {
            all &= held(node, &f.blob).await;
        }
        if all {
            return;
        }
    }
}
