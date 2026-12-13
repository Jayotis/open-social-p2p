//! What a stopped community fetch left of its file (ADR 0047, amended
//! 2026-12-11, when copies go): kept for the next try, which fetches only
//! the rest; counted in the community's budget, as a copy is; and once
//! nothing came to it for a while (6 hours by default), the first to go
//! for another file's room, before any whole copy, unless its own file may
//! be tried then.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDecision, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
};

const MB: u64 = 1 << 20;
const HOUR: Duration = Duration::from_secs(60 * 60);

async fn start(root: &Path, net: &SimNet, name: &str, link: Link) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(link)),
        record_community_decisions: true,
        community_part_stall: HOUR,
        // What this file tests came before ADR 0047's 2026-12-13 amendment,
        // and its fixtures count on peers asked at random for new posts' files.
        community_announce: false,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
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

/// Alice's node founds Gardeners; Alice posts notes through it, each with
/// a file it holds.
struct Gardeners {
    alice: SecretKey,
    node: Node,
    id: CommunityId,
}

impl Gardeners {
    async fn found(root: &Path, net: &SimNet) -> Self {
        let node = start(root, net, "Alice", Link::default()).await;
        let alice = SecretKey::generate();
        let founded = sign(
            &alice,
            None,
            CommunityBody::FixtureFounding(FixtureFounding {
                name: "Gardeners".into(),
                members: vec![alice.public()],
                rules: String::new(),
                founders: Vec::new(),
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
        );
        let id = CommunityId::of_founding(founded.id());
        write(&node, &founded);
        node.subscribe_community(&id, None).await.unwrap();
        Self { alice, node, id }
    }

    /// A note with `name` and a file of `mb` megabytes, published now.
    async fn post(&self, root: &Path, name: &str, mb: usize) -> CommunityMedia {
        let file = self
            .node
            .import_community_file(&self.id, &some_file(root, name, mb))
            .await
            .unwrap();
        let note = CommunityBody::FixtureNote(FixtureNote {
            content: name.into(),
            media: vec![file],
        });
        write(&self.node, &sign(&self.alice, Some(self.id), note));
        file
    }
}

/// Moves the test clock on `by`. A node's pool closes a connection unused
/// for 5 seconds, as it would have in those hours: that takes real time.
async fn hours_pass(by: Duration) {
    osp_proto::clock::advance(by);
    tokio::time::sleep(Duration::from_secs(6)).await;
}

/// What Kim's node holds for `community`, records left out: its copies
/// and parts.
fn held_bytes(node: &Node, community: &CommunityId) -> u64 {
    node.community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == *community)
        .unwrap()
        .held_bytes
}

/// What went for room, in order: `(file, whole copy, made room for)`.
fn went(decisions: &[CommunityDecision]) -> Vec<(BlobHash, bool, Option<BlobHash>)> {
    decisions
        .iter()
        .filter_map(|d| match d {
            CommunityDecision::TurnedOver { blob, wanted, .. } => Some((*blob, true, *wanted)),
            CommunityDecision::PartLetGo { blob, wanted, .. } => Some((*blob, false, *wanted)),
            _ => None,
        })
        .collect()
}

/// Kim's node, on a 2 Mbit/s link, has room for 6 MB and holds files 1
/// and 2, of 2 MB each. Alice posts file 3, and her node goes away about
/// a second into Kim's fetch of it: what came, a part, is kept and counts
/// in Kim's budget. With her node back two hours later, past her failed
/// ask's wait, the next try fetches only the rest, and file 1 goes for
/// its last bytes' room.
///
/// The same happens to file 4. Kim's node counts a part as stalled after
/// an hour without new bytes here (6 hours by default). An hour and a half
/// after file 4's part came, before its file's 2-hour wait is over, Alice's
/// node is back and she posts file 5, which needs room: the stalled part
/// goes first, then file 2, the copy used least lately, for the last
/// bytes.
///
/// File 4 comes whole once its wait is over. File 6's part stalls too,
/// but its file's wait is over in the round that brings file 7, which
/// Kim opened, so its room is planned first: a part whose file may be
/// tried stays, and file 6 comes from it.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_fetch_keeps_its_part_and_a_stalled_one_goes_first() {
    osp_proto::clock::reset();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(97);
    let gardeners = Gardeners::found(root, &net).await;
    let alices = gardeners.node.media_addr().await.unwrap().id;
    // 2 Mbit/s: a 2 MB file takes about 8 seconds.
    let slow = Link {
        down_bps: 2_000_000,
        ..Link::default()
    };
    let kim = start(root, &net, "Kim", slow).await;
    kim.set_community_quota(6 * MB).await.unwrap();
    kim.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    let one = gardeners.post(root, "one", 2).await;
    kim.pull_communities().await.unwrap();
    let two = gardeners.post(root, "two", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "file 1 didn't come");
    assert!(held(&kim, &two.blob).await, "file 2 didn't come");
    assert_eq!(held_bytes(&kim, &gardeners.id), 4 * MB);
    kim.take_community_decisions();

    // Alice's node goes away a second into file 3.
    let stop_a_second_in = || async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(net.set_online(alices, false));
    };
    let three = gardeners.post(root, "three", 2).await;
    let (pulled, ()) = tokio::join!(kim.pull_communities(), stop_a_second_in());
    pulled.unwrap();
    assert!(!held(&kim, &three.blob).await, "file 3 came whole");
    let d = kim.community_diag().distribution;
    assert_eq!(d.parts_kept, 1, "no part kept");
    let part = held_bytes(&kim, &gardeners.id) - 4 * MB;
    assert!(part > 0 && part < 2 * MB, "the part isn't counted: {part}");

    // Back two hours later: only the rest comes.
    assert!(net.set_online(alices, true));
    hours_pass(2 * HOUR + Duration::from_secs(60)).await;
    let before = gardeners.node.community_traffic();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &three.blob).await, "file 3 didn't come");
    let after = gardeners.node.community_traffic();
    let sent = after.media_bytes - before.media_bytes;
    assert!(sent < 2 * MB, "all of file 3 was sent again: {sent}");
    assert_eq!(after.whole_files, before.whole_files);
    assert!(!held(&kim, &one.blob).await, "file 1 didn't go");
    assert_eq!(
        went(&kim.take_community_decisions()),
        [(one.blob, true, Some(three.blob))]
    );
    assert_eq!(
        held_bytes(&kim, &gardeners.id),
        4 * MB,
        "file 3's part still counts"
    );

    // File 4 stops too.
    let four = gardeners.post(root, "four", 2).await;
    let (pulled, ()) = tokio::join!(kim.pull_communities(), stop_a_second_in());
    pulled.unwrap();
    assert!(!held(&kim, &four.blob).await, "file 4 came whole");
    assert_eq!(kim.community_diag().distribution.parts_kept, 2);
    assert!(
        held_bytes(&kim, &gardeners.id) > 4 * MB,
        "file 4's part isn't counted"
    );
    kim.take_community_decisions();

    // An hour and a half on, its part has stalled, and its file waits out
    // the failed ask. Alice's node is back, and file 5 needs room.
    hours_pass(HOUR + HOUR / 2).await;
    assert!(net.set_online(alices, true));
    let five = gardeners.post(root, "five", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &five.blob).await, "file 5 didn't come");
    assert_eq!(
        went(&kim.take_community_decisions()),
        [
            (four.blob, false, Some(five.blob)),
            (two.blob, true, Some(five.blob))
        ]
    );
    let d = kim.community_diag().distribution;
    assert_eq!(d.parts_let_go, 1);
    assert!(held(&kim, &three.blob).await, "file 3 went");
    assert_eq!(held_bytes(&kim, &gardeners.id), 4 * MB);

    // File 4's wait over, it comes whole.
    hours_pass(HOUR).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &four.blob).await, "file 4 didn't come");

    // File 6 stops too. Two and a half hours on, its part has stalled, but
    // its wait is over: it's tried in the round that brings file 7, which
    // needs room. The part stays, and file 6 comes from it; whole copies
    // go for both.
    let six = gardeners.post(root, "six", 2).await;
    let (pulled, ()) = tokio::join!(kim.pull_communities(), stop_a_second_in());
    pulled.unwrap();
    assert!(!held(&kim, &six.blob).await, "file 6 came whole");
    kim.take_community_decisions();
    hours_pass(2 * HOUR + HOUR / 2).await;
    assert!(net.set_online(alices, true));
    let seven = gardeners.post(root, "seven", 2).await;
    // Kim opens it, so its room is planned before file 6's.
    kim.open_community_file(&gardeners.id, &seven.blob).unwrap();
    let before = gardeners.node.community_traffic();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &six.blob).await, "file 6 didn't come");
    assert!(held(&kim, &seven.blob).await, "file 7 didn't come");
    let after = gardeners.node.community_traffic();
    assert_eq!(
        after.whole_files - before.whole_files,
        1,
        "file 6 came whole again"
    );
    let went = went(&kim.take_community_decisions());
    assert!(
        went.iter().all(|(_, whole, _)| *whole),
        "a part went: {went:?}"
    );
    let mut wanted: Vec<_> = went.iter().filter_map(|(_, _, w)| *w).collect();
    wanted.sort();
    let mut both = vec![six.blob, seven.blob];
    both.sort();
    assert_eq!(wanted, both);
    assert_eq!(kim.community_diag().distribution.parts_let_go, 1);
    assert_eq!(held_bytes(&kim, &gardeners.id), 4 * MB);
    osp_proto::clock::reset();
}
