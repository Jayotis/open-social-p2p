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
        // What this file tests came before ADR 0047's 2026-12-13 amendment,
        // and its fixtures count on peers asked at random for new posts' files.
        community_announce: false,
        // Nodes fetch Alice's new file from hers at once, which her first
        // spread's share of her places wouldn't let them: off (ADR 0047,
        // amended 2026-12-13, item 4).
        community_first_spread: false,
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
/// Alice posts file b. Each node asks Bob's, which doesn't hold it, and
/// Alice's, which sends part of it and goes away: each knows b exists, as
/// the fetch's evidence is noted before its answers. At Kim's node, Bob's
/// no is a short wait of 15 minutes; at Lee's, the 2 hours of a first no.
/// Kim's node asks Bob's again as b's own wait allows, 16, 32 and 63
/// minutes on: two more short waits, then, past the three, the 2 hours of
/// Bob's first ordinary no. Lee's node asks nobody meanwhile, and asks
/// Bob's again once its 2 hours are over.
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
    bob.set_community_quota(MB).await.unwrap();
    bob.subscribe_community(&id, Some(alices)).await.unwrap();
    bob.pull_communities().await.unwrap();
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

    // Bob's node says no; Alice's sends part of b and goes away.
    let b = post(&alice, &id, root, "b", 2048).await;
    bob.pull_communities().await.unwrap();
    let (k, l, ()) = tokio::join!(kim.pull_communities(), lee.pull_communities(), async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(net.set_online(alices, false));
    });
    k.unwrap();
    l.unwrap();
    for node in [&kim, &lee] {
        let a = asked(node, &b.blob);
        assert!(a.contains(&bobs) && a.contains(&alices), "{a:?}");
        assert!(!held(node, &b.blob).await, "b came whole");
        assert_eq!(failures(node).evidence, 1, "no evidence b exists");
    }
    assert_eq!(failures(&kim).short_waits, 1);
    assert_eq!(failures(&lee).short_waits, 0);

    // Kim's node asks Bob's again as b's own wait allows: two more short
    // waits. Lee's asks nobody: Bob's node waits 2 hours, Alice's too.
    for (n, wait) in [(2, 16), (3, 16)] {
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
    time_passes(31 * MINUTE).await;
    let (k, l) = tokio::join!(kim.pull_communities(), lee.pull_communities());
    k.unwrap();
    l.unwrap();
    assert_eq!(asked(&kim, &b.blob), [bobs]);
    assert!(asked(&lee, &b.blob).is_empty(), "Lee's node asked");
    let fk = failures(&kim);
    assert_eq!(fk.short_waits, 3, "{fk:?}");
    assert_eq!(fk.waits_first - before.waits_first, 1, "{fk:?}");

    // Two hours and five minutes after b's post: Lee's node asks Bob's
    // again; Kim's doesn't, its 2 hours begun later.
    time_passes(62 * MINUTE).await;
    let (k, l) = tokio::join!(kim.pull_communities(), lee.pull_communities());
    k.unwrap();
    l.unwrap();
    assert!(asked(&lee, &b.blob).contains(&bobs));
    assert!(!asked(&kim, &b.blob).contains(&bobs));
    assert_eq!(failures(&lee).short_waits, 0);
    osp_proto::clock::reset();
}
