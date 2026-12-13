//! An author's node busy at its upload limit (ADR 0047, amended
//! 2026-12-12): a known source of a file left out of a fetch only for its
//! busy delay counts as busy. A fetch whose other sources all say no
//! doesn't begin or lengthen the file's own wait while that delay goes on;
//! the file waits only until the delay ends. Leaving the source out doesn't
//! touch its delay, and once the delay ends it's asked as any source is.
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
        record_passed: true,
        ..sim
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

fn on(net: &SimNet) -> SimSettings {
    SimSettings {
        network: Some(net.link(Link::default())),
        // What this file tests came before ADR 0047's 2026-12-13 amendment,
        // and its fixtures count on peers asked at random for new posts' files.
        community_announce: false,
        // Alice's node busy at its per-file limit for a file she has just
        // posted is what this file tests: her first spread off (ADR 0047,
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

/// One of `node`'s rounds: the sources it asked for `blob`, in order, and
/// why it passed `blob` over, if it did.
async fn round(node: &Node, blob: &BlobHash) -> (Vec<EndpointId>, Vec<PassedWhy>) {
    node.pull_communities().await.unwrap();
    let mut asked = Vec::new();
    let mut passed = Vec::new();
    for d in node.take_community_decisions() {
        match d {
            CommunityDecision::Attempt { blob: b, peer, .. } if b == *blob => asked.push(peer),
            CommunityDecision::Passed { blob: b, why, .. } if b == *blob => passed.push(why),
            _ => {}
        }
    }
    (asked, passed)
}

/// Moves the test clock on `by`. A node's pool closes a connection unused
/// for 5 seconds, as it would have in that time: that takes real time.
async fn time_passes(by: Duration) {
    osp_proto::clock::advance(by);
    tokio::time::sleep(Duration::from_secs(6)).await;
}

/// Alice's node founds Gardeners and sends at most one whole copy of a
/// file an hour. Bob's node, with room for records only, subscribes
/// through hers, and Dan's, which fetches her file a: the hour's copy. Then
/// Dan's node goes away. Kim's node subscribes through Bob's.
///
/// Kim's node asks Bob's for a, which doesn't hold it, and Alice's, which
/// answers busy: no wait. Bob's claims a; asked again, it says no, and
/// Alice's node, waiting out its busy delay, isn't asked: the fetch counts
/// as busy, so a waits only for her delay, its own wait not begun. Once
/// the delay is over, her node is asked again, and busy again. When she
/// pulls the cable, the next fetch that brings nothing begins a's own
/// wait: the first, 15 minutes, as though the busy delays had never been.
/// Two hours on, her node is back and sends a.
#[tokio::test(flavor = "multi_thread")]
async fn a_busy_authors_delay_doesnt_lengthen_the_files_wait() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(1));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(123);
    let alices_sim = SimSettings {
        community_file_copies_an_hour: 1,
        ..on(&net)
    };
    let alice = start(root, "Alice", alices_sim).await;
    let bob = start(root, "Bob", on(&net)).await;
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
    let dan = start(root, "Dan", on(&net)).await;
    dan.subscribe_community(&id, Some(alices)).await.unwrap();
    dan.pull_communities().await.unwrap();

    // Dan's node takes the hour's copy of a, and goes away.
    let a = post(&alice, &id, root, "a", 1024).await;
    bob.pull_communities().await.unwrap();
    dan.pull_communities().await.unwrap();
    assert!(held(&dan, &a.blob).await, "Dan's node didn't get a");
    assert!(net.set_online(media(&dan).await, false));

    // Bob's node says no, Alice's busy: a doesn't wait.
    let kim = start(root, "Kim", on(&net)).await;
    kim.subscribe_community(&id, Some(bobs)).await.unwrap();
    let (asked, _) = round(&kim, &a.blob).await;
    assert!(
        asked.contains(&bobs) && asked.contains(&alices),
        "{asked:?}"
    );
    assert!(!held(&kim, &a.blob).await, "a came past the limit");
    let f = failures(&kim);
    assert_eq!((f.file_waits_begun, f.waited_for_busy), (0, 0), "{f:?}");

    // Bob's claim brings it back; it says no, and Alice's node, in its
    // busy delay, is left out. The fetch counts as busy.
    kim.note_community_claim(&id, &a.blob, &bobs).unwrap();
    let (asked, _) = round(&kim, &a.blob).await;
    assert!(
        asked.contains(&bobs) && !asked.contains(&alices),
        "{asked:?}"
    );
    let f = failures(&kim);
    assert_eq!((f.file_waits_begun, f.waited_for_busy), (0, 1), "{f:?}");
    // a waits for Alice's node's delay, nobody asked.
    let (asked, passed) = round(&kim, &a.blob).await;
    assert!(asked.is_empty(), "{asked:?}");
    assert_eq!(passed, [PassedWhy::FileWaiting]);

    // Her delay, 3 minutes give or take a fifth, wasn't renewed by
    // leaving her out: once it's over, she's asked, and busy again.
    time_passes(4 * MINUTE).await;
    let (asked, _) = round(&kim, &a.blob).await;
    assert!(
        asked.contains(&alices) && !asked.contains(&bobs),
        "{asked:?}"
    );
    let f = failures(&kim);
    assert_eq!((f.file_waits_begun, f.waited_for_busy), (0, 1), "{f:?}");

    // Her doubled delay over, she pulls the cable: the next fetch brings
    // nothing with no source busy, and a's own wait begins, the first.
    time_passes(8 * MINUTE).await;
    assert!(net.set_online(alices, false));
    kim.note_community_claim(&id, &a.blob, &bobs).unwrap();
    let (asked, _) = round(&kim, &a.blob).await;
    assert!(
        asked.contains(&bobs) && asked.contains(&alices),
        "{asked:?}"
    );
    assert_eq!(failures(&kim).file_waits_begun, 1);
    time_passes(14 * MINUTE).await;
    let (_, passed) = round(&kim, &a.blob).await;
    assert_eq!(passed, [PassedWhy::FileWaiting]);
    time_passes(2 * MINUTE).await;
    let (_, passed) = round(&kim, &a.blob).await;
    assert!(!passed.contains(&PassedWhy::FileWaiting), "{passed:?}");

    // Back, past the hour and the sources' waits: her node sends a.
    assert!(net.set_online(alices, true));
    time_passes(2 * 60 * MINUTE).await;
    let (asked, _) = round(&kim, &a.blob).await;
    assert!(asked.contains(&alices), "{asked:?}");
    assert!(held(&kim, &a.blob).await, "a didn't come");
    osp_proto::clock::reset();
}
