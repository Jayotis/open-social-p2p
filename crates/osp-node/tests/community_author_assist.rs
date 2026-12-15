//! The author's help, a variant (ADR 0047, amended 2026-12-13, second, part
//! 5). Before Kim's node asks Alice's for a new post's file it knows no
//! other source of, it asks her node who holds it. Her node names one
//! holder whose copy it checked, never the same one twice to one asker
//! about one file in a day, and Kim's node asks that holder first and
//! Alice's after it, in the same fetch. It asks at most twice about a file
//! a day, a round apart, an answer that names nobody counted. A holder's
//! hosting notification for a new post's file that came by automatic
//! distribution goes at once; one for a file the owner opened waits, as
//! before. Alice's node checks the announced copies of new posts' files
//! with fewer than 3 checked holders first.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::CommunityDiag,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const HOUR: Duration = Duration::from_secs(60 * 60);
const MINUTE: Duration = Duration::from_secs(60);

async fn start(root: &Path, net: &SimNet, name: &str, tweak: fn(&mut SimSettings)) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let mut sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_announce: true,
        community_author_assist: true,
        // Only Bob's node has peer recovery (on by default since
        // 2026-12-15), so the others ask the author's node who holds a
        // file without asking a peer first.
        community_recover_early: false,
        ..SimSettings::default()
    };
    tweak(&mut sim);
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `node` posts a note with a 1 MB file no other file shares.
async fn post(node: &Node, id: &CommunityId, root: &Path, name: &str) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; 1 << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    let file = node.import_community_file(id, &path).await.unwrap();
    node.post_community_note(id, name, vec![file]).unwrap();
    file
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

/// Rounds an hour apart until every node has each other as a reachable
/// peer. The first posts a note without files each round, so each pull
/// brings a record and the nodes introduce themselves and ask for
/// referrals.
async fn mesh(id: &CommunityId, nodes: &[&Node]) {
    let mut all = Vec::new();
    for n in nodes {
        all.push(media(n).await);
    }
    for _ in 0..40 {
        nodes[0]
            .post_community_note(id, "hello", Vec::new())
            .unwrap();
        osp_proto::clock::advance(HOUR);
        for n in nodes {
            n.pull_communities().await.unwrap();
        }
        let mut full = true;
        for (i, n) in nodes.iter().enumerate() {
            let (reachable, _) = n.community_peers(id).unwrap();
            if all
                .iter()
                .enumerate()
                .any(|(j, e)| j != i && !reachable.contains(e))
            {
                full = false;
            }
        }
        if full {
            // The hour's copies and any busy delays start afresh.
            osp_proto::clock::advance(HOUR);
            return;
        }
    }
    panic!("the nodes didn't all become each other's peers");
}

/// What `node` counted since `before`.
fn since(node: &Node, before: &CommunityDiag) -> CommunityDiag {
    node.community_diag().since(before)
}

/// Alice's, Bob's, Dan's and Kim's nodes are each other's peers, all with
/// the author's help on, and Bob's with peer recovery too. Alice's node
/// sends one copy of a file an hour.
///
/// 1. Dan's and Kim's nodes are out of reach while Alice posts a, so they
///    miss its announcements. Bob's node has no peer but Alice's to ask
///    about a, so recovery asks nobody, and with peer recovery on it
///    doesn't ask Alice's node who holds a either: it fetches a from it.
///    Its notification goes in its next round, at once; Alice's node
///    checks Bob's copy, as one of a new post's file with fewer than 3
///    checked holders.
/// 2. Dan's node comes back, asks Alice's who holds a, is named Bob's
///    node, and fetches a from it: Alice's node isn't asked for it.
/// 3. Bob's and Dan's nodes go out of reach, and Kim's comes back. It's
///    named one of them, can't reach it, and asks Alice's node in the same
///    fetch, which is busy for a. A round later, while it still waits for
///    Alice's node as busy, it asks again at once and is named the other.
///    After that, its 2 for the day are used.
/// 4. Kim's node out of reach, Bob's fetches Alice's b, then goes away
///    before it tells her node. Kim's node asks about b twice, is named
///    nobody twice, and then its 2 are used: an empty answer counts.
/// 5. An hour later, Alice's node sends Kim's a and b, which it isn't
///    busy for now, and Kim's notifications of them go at once, in its
///    next round. Kim opens c before its record comes: its fetch asks
///    nobody first, and its notification isn't one to go at once.
#[tokio::test(flavor = "multi_thread")]
async fn an_author_names_one_checked_holder_before_sending_a_copy() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(52);
    // Alice's node sends one copy of a file an hour, and others find it
    // busy for the file.
    let alice = start(root, &net, "Alice", |s| s.community_file_copies_an_hour = 1).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let bob = start(root, &net, "Bob", |s| s.community_recover_early = true).await;
    let dan = start(root, &net, "Dan", |_| {}).await;
    let kim = start(root, &net, "Kim", |_| {}).await;
    for n in [&bob, &dan, &kim] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &dan, &kim]).await;
    let (bobs, dans, kims) = (media(&bob).await, media(&dan).await, media(&kim).await);

    // 1. Bob's node: recovery asked nobody, so neither does the author's
    //    help; a from Alice's; its notification at once.
    assert!(net.set_online(dans, false));
    assert!(net.set_online(kims, false));
    let a0 = alice.community_diag();
    let a = post(&alice, &id, root, "a").await;
    alice.pull_communities().await.unwrap();
    let b0 = bob.community_diag();
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &a.blob).await, "a didn't come to Bob's node");
    let d = since(&bob, &b0);
    assert_eq!(
        (
            d.assist.asked,
            d.assist.waits_recovery,
            d.assist.prompt_notes
        ),
        (0, 1, 1),
        "{:?}",
        d.assist
    );
    assert_eq!(d.selection.author.completed, 1, "{:?}", d.selection);
    bob.pull_communities().await.unwrap();
    let h = since(&bob, &b0).hosting;
    assert_eq!((h.sent, h.kept), (1, 1), "{h:?}");
    alice.pull_communities().await.unwrap();
    let d = since(&alice, &a0);
    assert_eq!(
        (d.assist.served, d.assist.checks_first),
        (0, 1),
        "{:?}",
        d.assist
    );
    assert_eq!(d.hosting.checks_passed, 1, "{:?}", d.hosting);

    // 2. Dan's node: named Bob's, a from it, not from Alice's.
    assert!(net.set_online(dans, true));
    let d0 = dan.community_diag();
    dan.pull_communities().await.unwrap();
    assert!(held(&dan, &a.blob).await, "a didn't come to Dan's node");
    let d = since(&dan, &d0);
    assert_eq!(
        (d.assist.asked, d.assist.answered, d.assist.names_received),
        (1, 1, 1),
        "{:?}",
        d.assist
    );
    assert_eq!(d.selection.named.completed, 1, "{:?}", d.selection);
    assert_eq!(
        d.selection.author,
        Default::default(),
        "Alice's node was asked for a: {:?}",
        d.selection
    );
    dan.pull_communities().await.unwrap();
    alice.pull_communities().await.unwrap();
    let d = since(&alice, &a0);
    assert_eq!((d.assist.served, d.assist.named), (1, 1), "{:?}", d.assist);
    assert_eq!(d.assist.checks_first, 2, "{:?}", d.assist);

    // 3. Kim's node: a name that fails, then Alice's node, then another
    //    name a round later, then no more that day.
    assert!(net.set_online(bobs, false));
    assert!(net.set_online(dans, false));
    assert!(net.set_online(kims, true));
    let k0 = kim.community_diag();
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &a.blob).await);
    let d = since(&kim, &k0);
    assert_eq!(
        (d.assist.asked, d.assist.names_received),
        (1, 1),
        "{:?}",
        d.assist
    );
    assert_eq!(
        (d.selection.named.unreachable, d.selection.author.busy),
        (1, 1),
        "{:?}",
        d.selection
    );
    // Two minutes: a round apart, and within the busy wait of 3 minutes or
    // so. Kim's node asks at once; Alice's node's answer ends that wait,
    // as any answer not busy does, so it's asked after the name again.
    osp_proto::clock::advance(2 * MINUTE);
    kim.pull_communities().await.unwrap();
    let d = since(&kim, &k0);
    assert_eq!(
        (d.assist.asked, d.assist.names_received),
        (2, 2),
        "{:?}",
        d.assist
    );
    assert_eq!(
        (d.selection.named.unreachable, d.selection.author.busy),
        (2, 2),
        "{:?}",
        d.selection
    );
    let d = since(&alice, &a0);
    assert_eq!(
        (d.assist.served, d.assist.named, d.assist.named_another),
        (3, 3, 1),
        "{:?}",
        d.assist
    );
    osp_proto::clock::advance(8 * MINUTE);
    kim.pull_communities().await.unwrap();
    let d = since(&kim, &k0);
    assert_eq!(
        (d.assist.asked, d.assist.day_used),
        (2, 1),
        "{:?}",
        d.assist
    );
    // The busy author's `who_hosts` of part E isn't asked as well.
    assert_eq!(d.hosting.who_hosts_due, 0, "{:?}", d.hosting);

    // 4. Empty answers count toward the 2.
    assert!(net.set_online(kims, false));
    assert!(net.set_online(bobs, true));
    let b = post(&alice, &id, root, "b").await;
    alice.pull_communities().await.unwrap();
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &b.blob).await, "b didn't come to Bob's node");
    assert!(net.set_online(bobs, false));
    assert!(net.set_online(kims, true));
    let k1 = kim.community_diag();
    kim.pull_communities().await.unwrap();
    osp_proto::clock::advance(4 * MINUTE);
    kim.pull_communities().await.unwrap();
    osp_proto::clock::advance(8 * MINUTE);
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &b.blob).await);
    let d = since(&kim, &k1);
    assert_eq!(
        (d.assist.asked, d.assist.answered_empty, d.assist.day_used),
        (2, 2, 2),
        "{:?}",
        d.assist
    );

    // 5. Automatic fetches' notifications at once; an opened file's
    //    fetch asks nobody first, and its notification waits.
    osp_proto::clock::advance(HOUR);
    let k2 = kim.community_diag();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &a.blob).await, "a didn't come to Kim's node");
    assert!(held(&kim, &b.blob).await, "b didn't come to Kim's node");
    let d = since(&kim, &k2);
    assert_eq!(
        (
            d.assist.asked,
            d.assist.prompt_notes,
            d.selection.author.completed
        ),
        (0, 2, 2),
        "{:?} {:?}",
        d.assist,
        d.selection
    );
    let c = post(&alice, &id, root, "c").await;
    kim.open_community_file(&id, &c.blob).unwrap();
    let k3 = kim.community_diag();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &c.blob).await, "c didn't come to Kim's node");
    let d = since(&kim, &k3);
    assert_eq!(
        (d.assist.asked, d.assist.prompt_notes, d.hosting.queued),
        (0, 0, 1),
        "{:?} {:?}",
        d.assist,
        d.hosting
    );
    // a's and b's went in this round, before the fetches.
    assert_eq!((d.hosting.sent, d.hosting.kept), (2, 2), "{:?}", d.hosting);
    osp_proto::clock::reset();
}
