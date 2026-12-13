//! A busy source holds up only itself (ADR 0047, amended 2026-12-13, item
//! 8). Since 2026-12-12, a fetch that brings nothing while a known source
//! is left out for its busy delay makes the file wait until that delay
//! ends. A new source of the file, announced during that wait, ends it:
//! the file comes from the new source in the next round, while the busy
//! source's own delay stays as it was and it's left out until it ends.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::CommunityDecision,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const HOUR: Duration = Duration::from_secs(60 * 60);

async fn start(root: &Path, net: &SimNet, name: &str, tweak: fn(&mut SimSettings)) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let mut sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_hosting_delay: Duration::ZERO,
        community_announce: true,
        // Alice's node busy at its per-file limit for a file she has just
        // posted is what this file tests: her first spread off (ADR 0047,
        // amended 2026-12-13, item 4).
        community_first_spread: false,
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

/// The sources `node` asked for `blob` in one round.
async fn round(node: &Node, blob: &BlobHash) -> Vec<EndpointId> {
    node.pull_communities().await.unwrap();
    node.take_community_decisions()
        .into_iter()
        .filter_map(|d| match d {
            CommunityDecision::Attempt { blob: b, peer, .. } if b == *blob => Some(peer),
            _ => None,
        })
        .collect()
}

/// Alice's node sends one whole copy of a file an hour; Bob's, Dan's,
/// Kim's and Eve's are each other's peers. Alice posts file a, and Dan's
/// node takes the hour's copy, tells the others, and goes away. Kim's node
/// finds Alice's busy and Dan's out of reach. Then, with Alice's node in
/// its busy delay, Eve's claimed copy turns out not to be there: the fetch
/// counts as busy, and a waits for Alice's delay. Dan's node comes back,
/// Bob's fetches a from it and tells Kim's: a new source. Kim's wait ends,
/// and a comes from Bob's node in the next round, with Alice's left out.
#[tokio::test(flavor = "multi_thread")]
async fn a_busy_source_holds_up_only_itself() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(32);
    let alice = start(root, &net, "Alice", |s| s.community_file_copies_an_hour = 1).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let bob = start(root, &net, "Bob", |_| {}).await;
    let dan = start(root, &net, "Dan", |_| {}).await;
    let kim = start(root, &net, "Kim", |s| s.record_community_decisions = true).await;
    let eve = start(root, &net, "Eve", |_| {}).await;
    for n in [&bob, &dan, &kim, &eve] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &dan, &kim, &eve]).await;
    let (bobs, dans, eves) = (media(&bob).await, media(&dan).await, media(&eve).await);
    kim.take_community_decisions();

    // Alice posts a; Dan's node takes the hour's copy, tells the others
    // and goes away.
    let a = post(&alice, &id, root, "a").await;
    alice.pull_communities().await.unwrap();
    dan.pull_communities().await.unwrap();
    assert!(held(&dan, &a.blob).await, "a didn't come to Dan's node");
    assert_eq!(dan.community_diag().announcements.messages, 3);
    assert!(net.set_online(dans, false));

    // Kim's node: Alice's busy, Dan's out of reach.
    let asked = round(&kim, &a.blob).await;
    assert_eq!(asked, [alices], "{asked:?}");
    assert!(!held(&kim, &a.blob).await);

    // Eve's claim, not true: asked while Alice's node waits out its busy
    // delay, the fetch counts as busy and a waits for that delay.
    kim.note_community_claim(&id, &a.blob, &eves).unwrap();
    let asked = round(&kim, &a.blob).await;
    assert_eq!(asked, [eves], "{asked:?}");
    assert_eq!(kim.community_diag().failures.waited_for_busy, 1);
    assert!(round(&kim, &a.blob).await.is_empty(), "a didn't wait");

    // Dan's node is back; Bob's fetches a from it and tells Kim's.
    assert!(net.set_online(dans, true));
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &a.blob).await, "a didn't come to Bob's node");

    // The next round, with no time passed: a comes from Bob's node, and
    // Alice's, still in its delay, isn't asked.
    let asked = round(&kim, &a.blob).await;
    assert_eq!(asked, [bobs], "{asked:?}");
    assert!(held(&kim, &a.blob).await, "a didn't come from Bob's node");
    let n = kim.community_diag().announcements;
    assert_eq!((n.taken, n.busy_waits_ended), (3, 1), "{n:?}");
    osp_proto::clock::reset();
}
