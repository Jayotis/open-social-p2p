//! A community file's own wait (ADR 0047, amended 2026-12-11). One fetch
//! asks at most so many sources; after one that brought nothing, the file
//! waits before any source is asked, a source not yet asked with the rest,
//! longer each time. While a new post's file is known to exist, as a
//! source sent this node checked bytes of it, a peer's "not held" makes
//! it wait a short while, a few times at most, instead of 2 hours.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDecision, Failures, PassedWhy},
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
/// room for records only, subscribes through hers, and Kim's through
/// Bob's. Kim's node asks one source a fetch here (8 by default), on a
/// 2 Mbit/s link; Alice's node is the other, as her profile names it,
/// asked after every peer.
///
/// Alice posts file a. Kim's node asks Bob's, which says it doesn't hold
/// it: the fetch brought nothing, so a waits 15 minutes, and Alice's node
/// isn't asked meanwhile; a trace records it passed over as it waits. Then
/// it is, and a comes.
///
/// Alice posts file b, which waits the same way. Then her node sends part
/// of it and goes away: Kim's node knows b exists. When Bob's says it
/// doesn't hold b, it waits 15 minutes, not the 2 hours, three times; the
/// fourth time it waits as its strikes say, 4 hours. Each fetch that
/// brought nothing made b wait longer: 30 minutes, then 60, then 120.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_waits_after_a_fetch_that_brought_nothing() {
    osp_proto::clock::reset();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(99);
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
    let kims = SimSettings {
        community_cycle_sources: 1,
        record_passed: true,
        ..on(
            &net,
            Link {
                down_bps: 2_000_000,
                ..Link::default()
            },
        )
    };
    let kim = start(root, "Kim", kims).await;
    kim.subscribe_community(&id, Some(bobs)).await.unwrap();
    kim.pull_communities().await.unwrap();
    kim.take_community_decisions();

    // File a: Bob's node says no, and a waits with Alice's not asked.
    let a = post(&alice, &id, root, "a", 1024).await;
    bob.pull_communities().await.unwrap();
    kim.pull_communities().await.unwrap();
    assert_eq!(asked(&kim, &a.blob), [bobs]);
    let f = failures(&kim);
    assert_eq!((f.cycles_cut, f.file_waits_begun), (1, 1), "{f:?}");
    kim.pull_communities().await.unwrap();
    let d = kim.take_community_decisions();
    assert!(
        !d.iter()
            .any(|d| matches!(d, CommunityDecision::Attempt { blob, .. } if *blob == a.blob)),
        "a was asked while it waited"
    );
    assert!(
        d.iter().any(|d| matches!(
            d,
            CommunityDecision::Passed { blob, why: PassedWhy::FileWaiting, .. } if *blob == a.blob
        )),
        "a wasn't passed over as it waited: {d:?}"
    );
    assert!(failures(&kim).files_waiting >= 1);
    time_passes(16 * MINUTE).await;
    kim.pull_communities().await.unwrap();
    assert_eq!(asked(&kim, &a.blob), [alices]);
    assert!(held(&kim, &a.blob).await, "a didn't come");

    // File b waits the same way; then Alice's node sends part of it.
    let b = post(&alice, &id, root, "b", 2048).await;
    bob.pull_communities().await.unwrap();
    kim.pull_communities().await.unwrap();
    assert_eq!(asked(&kim, &b.blob), [bobs]);
    time_passes(16 * MINUTE).await;
    let (pulled, ()) = tokio::join!(kim.pull_communities(), async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(net.set_online(alices, false));
    });
    pulled.unwrap();
    assert_eq!(asked(&kim, &b.blob), [alices]);
    assert!(!held(&kim, &b.blob).await, "b came whole");
    let f = failures(&kim);
    assert_eq!((f.evidence, f.file_waits_begun), (1, 2), "{f:?}");

    // Bob's node says no three times, each a short wait; b waits longer
    // after each.
    time_passes(2 * 60 * MINUTE).await;
    for (n, then) in [(1, 31), (2, 61), (3, 121)] {
        kim.pull_communities().await.unwrap();
        assert_eq!(asked(&kim, &b.blob), [bobs], "short wait {n}");
        let f = failures(&kim);
        assert_eq!((f.short_waits, f.file_waits_begun), (n, n + 2), "{f:?}");
        time_passes(then * MINUTE).await;
    }
    // The fourth no starts its second ordinary wait: 4 hours.
    let before = failures(&kim);
    kim.pull_communities().await.unwrap();
    assert_eq!(asked(&kim, &b.blob), [bobs]);
    let f = failures(&kim);
    assert_eq!(f.short_waits, 3);
    assert_eq!(f.waits_second - before.waits_second, 1, "{f:?}");
    osp_proto::clock::reset();
}
