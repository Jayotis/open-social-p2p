//! The first post in a new community (Doc 43; ADR 0047 §4.2, amended
//! 2026-12-26), with real nodes on the simulated network.
//!
//! Alice's node carries Walks, where nothing is published but its founding
//! record. Kim's node subscribes through hers, and the subscription's check
//! brings that record. So no pull of Kim's node brings one until the next
//! day, and an introduction goes only after a pull that did. Seen on a real
//! phone on 2026-12-26: it took 24 hours for the node she subscribed
//! through to know of hers, and nobody pulls from a node they don't know.
//! What she posted in that day reached nobody until somebody else posted.
//!
//! The founding record the check brought counts as served in the first pull
//! after it, as if that pull had brought it. What that sends, from which
//! endpoint and how often, is in `community_first_post_limits.rs`.

use std::path::Path;

use osp_node::{
    Config, Node, SimSettings,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityId,
    rpc::{ClientRequest, ClientResponse},
};

async fn spawn(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&root.join(name), sim).await.unwrap()
}

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&root.join(name), &config).unwrap();
    spawn(root, net, name).await
}

/// Walks, founded at `alice` with the owners of `others` in it. Nothing is
/// published there.
async fn walks(alice: &Node, others: &[&Node]) -> CommunityId {
    let mut members = vec![alice.identity()];
    members.extend(others.iter().map(|n| n.identity()));
    let found = ClientRequest::CommunityFixture {
        name: "Walks".into(),
        members,
    };
    match alice.handle(found).await {
        ClientResponse::Community { id } => id,
        other => panic!("no community: {other:?}"),
    }
}

async fn round(node: &Node) {
    node.pull_communities().await.unwrap();
}

/// Kim and Bob subscribe through Alice's node, one after the other, and
/// Kim posts before anyone else has. After one round of each node, Alice's
/// has the post, and Bob's has it from hers.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_post_in_a_new_community_arrives_in_a_round() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(631);
    let alice = start(root, &net, "alice").await;
    let kim = start(root, &net, "kim").await;
    let bob = start(root, &net, "bob").await;
    let id = walks(&alice, &[&kim, &bob]).await;
    let alices = alice.media_addr().await.unwrap().id;
    let kims = kim.media_addr().await.unwrap().id;
    for node in [&kim, &bob] {
        node.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    let note = kim
        .post_community_note(&id, "Who's for the ridge on Sunday?", vec![])
        .unwrap();
    for node in [&kim, &alice, &bob] {
        round(node).await;
    }
    assert!(
        alice.community_peers(&id).unwrap().0.contains(&kims),
        "Alice's node doesn't know Kim's"
    );
    for (name, node) in [("Alice", &alice), ("Bob", &bob)] {
        assert!(
            node.community_record(&note).unwrap().is_some(),
            "{name}'s node doesn't have it"
        );
    }
}

/// Kim's node restarts between the check and its first round. What the
/// check brought is still followed up.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_before_the_first_round_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(632);
    let alice = start(root, &net, "alice").await;
    let kim = start(root, &net, "kim").await;
    let id = walks(&alice, &[&kim]).await;
    let alices = alice.media_addr().await.unwrap().id;
    kim.subscribe_community(&id, Some(alices)).await.unwrap();
    let note = kim
        .post_community_note(&id, "Who's for the ridge on Sunday?", vec![])
        .unwrap();
    kim.shutdown().await.unwrap();
    let kim = spawn(root, &net, "kim").await;
    round(&kim).await;
    round(&alice).await;
    assert!(alice.community_record(&note).unwrap().is_some());
}
