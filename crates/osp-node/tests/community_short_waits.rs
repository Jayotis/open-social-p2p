//! Short waits for a new post's file known to exist (ADR 0047, amended
//! 2026-12-11: a file's own wait), at the numbers as built, 15 minutes
//! and 3 a file, against a control with none. The small worlds never had
//! evidence that a file exists; this world is built to give it, as part of
//! the file comes before its sender goes away.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDecision, Failures},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const MB: u64 = 1 << 20;
const MINUTE: Duration = Duration::from_secs(60);

async fn start(root: &Path, name: &str, sim: SimSettings) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        record_community_decisions: true,
        ..sim
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

fn on(net: &SimNet, link: Link) -> SimSettings {
    SimSettings {
        network: Some(net.link(link)),
        ..SimSettings::default()
    }
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `node` posts a note with a file of `kb` KB no other file shares.
async fn post(node: &Node, id: &CommunityId, root: &Path, name: &str, kb: usize) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; kb << 10];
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

fn failures(node: &Node) -> Failures {
    node.community_diag().failures
}

/// The sources `node` asked for `blob` since it was last asked, in order.
fn asked(node: &Node, blob: &BlobHash) -> Vec<EndpointId> {
    node.take_community_decisions()
        .into_iter()
        .filter_map(|d| match d {
            CommunityDecision::Attempt { blob: b, peer, .. } if b == *blob => Some(peer),
            _ => None,
        })
        .collect()
}

/// Moves the test clock on `by`. A node's pool closes a connection unused
/// for 5 seconds, as it would have in that time: that takes real time.
async fn time_passes(by: Duration) {
    osp_proto::clock::advance(by);
    tokio::time::sleep(Duration::from_secs(6)).await;
}

/// Alice's node founds Gardeners, with Bob as a member. Bob's node, with
/// room for records only, subscribes through hers; Kim's, with the short
/// waits as built, and Lee's, the control, with none, subscribe through
/// Bob's, each on a 2 Mbit/s link.
///
/// Alice has posted a note by then, so Bob's node has her profile, which
/// names her node, the only one b can come from. A node asks one of its
/// peers at random for an author's profile, and Kim's and Lee's introduce
/// themselves in their first round: asked for only once b is posted, the
/// question could go to one of them, which hasn't got it.
///
/// Alice posts file b. Each node asks hers, which sends part of it and
/// goes away: each knows b exists. Then each has Bob's node's claim to b,
/// which isn't true, and asks it: at Kim's node, Bob's no is a short wait
/// of 15 minutes; at Lee's, the 2 hours of a first no. Kim's node asks
/// Bob's again as b's own wait allows, 16, 47 and 108 minutes on: two
/// more short waits, then, past the three, the 2 hours of Bob's first
/// ordinary no. Lee's node asks nobody meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_known_to_exist_gets_three_short_waits() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(1));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(132);
    let alice = start(root, "Alice", on(&net, Link::default())).await;
    let bob = start(root, "Bob", on(&net, Link::default())).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity(), bob.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    alice.post_community_note(&id, "Hello", vec![]).unwrap();
    bob.set_community_quota(MB).await.unwrap();
    bob.subscribe_community(&id, Some(alices)).await.unwrap();
    bob.pull_communities().await.unwrap();
    let profiles = bob.community_diag().profiles;
    assert_eq!(profiles.taken, 1, "no profile of Alice's: {profiles:?}");
    let bobs = media(&bob).await;
    let slow = Link {
        down_bps: 2_000_000,
        ..Link::default()
    };
    let kim = start(root, "Kim", on(&net, slow)).await;
    let lees = SimSettings {
        community_short_waits: 0,
        ..on(&net, slow)
    };
    let lee = start(root, "Lee", lees).await;
    for node in [&kim, &lee] {
        node.subscribe_community(&id, Some(bobs)).await.unwrap();
        node.pull_communities().await.unwrap();
        node.take_community_decisions();
    }

    // Alice's node sends part of b and goes away. All of b takes 8.4
    // seconds at 2 Mbit/s, so 3 real seconds leave it far from whole. A
    // single second was too little on a busy runner: a node had asked
    // Alice's but had no checked part of b yet (#534).
    let b = post(&alice, &id, root, "b", 2048).await;
    bob.pull_communities().await.unwrap();
    let (k, l, ()) = tokio::join!(kim.pull_communities(), lee.pull_communities(), async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert!(net.set_online(alices, false));
    });
    k.unwrap();
    l.unwrap();
    for node in [&kim, &lee] {
        assert_eq!(asked(node, &b.blob), [alices]);
        assert!(!held(node, &b.blob).await, "b came whole");
        assert_eq!(failures(node).evidence, 1, "no evidence b exists");
    }

    // Bob's node claims b, as an answer to `have` would, and says no when
    // asked for it: a short wait at Kim's node, 2 hours at Lee's.
    for node in [&kim, &lee] {
        node.note_community_claim(&id, &b.blob, &bobs).unwrap();
    }
    let (k, l) = tokio::join!(kim.pull_communities(), lee.pull_communities());
    k.unwrap();
    l.unwrap();
    for node in [&kim, &lee] {
        assert_eq!(asked(node, &b.blob), [bobs]);
    }
    assert_eq!(failures(&kim).short_waits, 1);
    assert_eq!(failures(&lee).short_waits, 0);

    // Kim's node asks Bob's again as b's own wait allows, longer after
    // each fetch that brought nothing: two more short waits. Lee's asks
    // nobody: Bob's node waits 2 hours, Alice's too.
    for (n, wait) in [(2, 16), (3, 31)] {
        time_passes(wait * MINUTE).await;
        let (k, l) = tokio::join!(kim.pull_communities(), lee.pull_communities());
        k.unwrap();
        l.unwrap();
        assert_eq!(asked(&kim, &b.blob), [bobs], "short wait {n}");
        assert_eq!(failures(&kim).short_waits, n);
        assert!(asked(&lee, &b.blob).is_empty(), "Lee's node asked");
    }
    // The fourth no, past the three: Bob's first ordinary wait, 2 hours.
    let before = failures(&kim);
    time_passes(61 * MINUTE).await;
    let (k, l) = tokio::join!(kim.pull_communities(), lee.pull_communities());
    k.unwrap();
    l.unwrap();
    assert_eq!(asked(&kim, &b.blob), [bobs]);
    assert!(asked(&lee, &b.blob).is_empty(), "Lee's node asked");
    let fk = failures(&kim);
    assert_eq!(fk.short_waits, 3, "{fk:?}");
    assert_eq!(fk.waits_first - before.waits_first, 1, "{fk:?}");
    assert_eq!(failures(&lee).short_waits, 0);
    osp_proto::clock::reset();
}
