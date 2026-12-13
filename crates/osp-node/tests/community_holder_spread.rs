//! A holder's own first spread (ADR 0047, amended 2026-12-13, item 5), a
//! variant the small worlds try. With a per-file limit of one copy an
//! hour, a node in its first hour holding a new post's file sends it to
//! more than one node that asks; with the variant off, to one.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const HOUR: Duration = Duration::from_secs(60 * 60);

/// Each node sends one whole copy of a file an hour, ordinarily; Alice's
/// has no first spread, so she's busy after one; the holders have one of
/// their own if `holders` says so.
async fn start(root: &Path, net: &SimNet, name: &str, holders: bool) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_hosting_delay: Duration::ZERO,
        community_file_copies_an_hour: 1,
        community_first_spread: false,
        community_holder_first_spread: holders,
        ..SimSettings::default()
    };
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

/// Alice's, Bob's, Dan's and Kim's nodes are each other's peers. Alice
/// posts a; Bob's node takes her one copy for the hour and tells Dan's and
/// Kim's. Dan's gets a from Bob's and goes away. Kim's finds Alice's busy
/// and Dan's away, and gets a from Bob's, a second copy within his first
/// hour holding it. With the variant off, Bob's node is busy for Kim's.
#[tokio::test(flavor = "multi_thread")]
async fn a_holder_sends_more_than_the_limit_in_its_first_hour() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    for holders in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let net = SimNet::new(41);
        let alice = start(root, &net, "Alice", holders).await;
        let found = ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alice.identity()],
        };
        let ClientResponse::Community { id } = alice.handle(found).await else {
            panic!("no community");
        };
        let alices = media(&alice).await;
        let bob = start(root, &net, "Bob", holders).await;
        let dan = start(root, &net, "Dan", holders).await;
        let kim = start(root, &net, "Kim", holders).await;
        for n in [&bob, &dan, &kim] {
            n.subscribe_community(&id, Some(alices)).await.unwrap();
        }
        mesh(&id, &[&alice, &bob, &dan, &kim]).await;
        let before = bob.community_traffic();

        let a = post(&alice, &id, root, "a").await;
        alice.pull_communities().await.unwrap();
        bob.pull_communities().await.unwrap();
        assert!(held(&bob, &a.blob).await, "a didn't come to Bob's node");
        dan.pull_communities().await.unwrap();
        assert!(held(&dan, &a.blob).await, "a didn't come to Dan's node");
        assert!(net.set_online(media(&dan).await, false));
        kim.pull_communities().await.unwrap();
        let sent = bob.community_traffic().since(&before);
        if holders {
            assert!(held(&kim, &a.blob).await, "a didn't come to Kim's node");
            assert_eq!(
                (sent.whole_files, sent.holder_spread_taken),
                (2, 2),
                "{sent:?}"
            );
        } else {
            assert!(!held(&kim, &a.blob).await, "Bob's node sent past its limit");
            assert_eq!(
                (sent.whole_files, sent.holder_spread_taken),
                (1, 0),
                "{sent:?}"
            );
        }
        for n in [alice, bob, dan, kim] {
            n.shutdown().await.unwrap();
        }
        osp_proto::clock::reset();
    }
}
