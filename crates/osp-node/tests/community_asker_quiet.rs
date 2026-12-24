//! In a community whose nodes all know each other, no node that asks for
//! referrals is ever taken as a lead (ADR 0047, amended 2026-12-23,
//! proposed), with real nodes on the simulated network.
//!
//! Communities of 3, 4 and 10 nodes, each node on every other's list, and
//! nothing published for 14 days. With 3 or 4 nodes every node is short of
//! leads for good: it has fewer than 4 peers. Each is asked for referrals
//! by its peers about once a day, after the day's check of the founding
//! record. Every asker is on the list already, so none is taken and none
//! turned away. The rule's one effect is a lead, so with none taken a node
//! does and sends exactly what it did without it.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use osp_node::{Node, simnet::SimNet};
use osp_proto::{CommunityId, SecretKey, rpc::ClientRequest};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{found, ok, start};

const HOUR: i64 = 60 * 60 * 1000;

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

async fn rounds(nodes: &[Node]) {
    for node in nodes {
        node.pull_communities().await.unwrap();
    }
}

fn peers(node: &Node, community: &CommunityId) -> usize {
    node.community_peers(community).unwrap().0.len()
}

/// A community of `n` nodes that all know each other, quiet for 14 days:
/// the askers taken and turned away in those days, on all nodes together,
/// and the requests for referrals that were answered.
async fn quiet(n: usize) -> (u64, u64, u64) {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(1224 + n as u64);
    let mut nodes = Vec::new();
    for i in 0..n {
        nodes.push(start(dir.path(), &net, &format!("Node{i}")).await);
    }
    let mut ids = Vec::new();
    for node in &nodes {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let jimmy = SecretKey::generate();
    let gardeners = found(&nodes[0], "Gardeners", &[jimmy.public()]).await;
    for node in &nodes[1..] {
        node.subscribe_community(&gardeners, Some(ids[0]))
            .await
            .unwrap();
    }
    // Each is given up to 8 of the others, the most an owner's contacts
    // hold, and learns of the rest by referrals.
    for (i, node) in nodes.iter().enumerate() {
        for step in 1..n.min(9) {
            let contact = ClientRequest::CommunityContact {
                community: gardeners,
                endpoint: ids[(i + step) % n],
            };
            ok(node, contact).await;
        }
    }
    let mut hours = 0;
    while nodes.iter().any(|node| peers(node, &gardeners) < n - 1) {
        hours += 1;
        assert!(hours < 72, "the {n} didn't come to know each other");
        pass(HOUR);
        rounds(&nodes).await;
    }

    let before: Vec<_> = nodes.iter().map(|node| node.community_diag()).collect();
    for _ in 0..14 * 4 {
        pass(6 * HOUR);
        rounds(&nodes).await;
    }
    let (mut taken, mut turned_away, mut asks) = (0, 0, 0);
    for (node, before) in nodes.iter().zip(&before) {
        let since = node.community_diag().since(before);
        taken += since.anchors.askers;
        turned_away += since.anchors.askers_turned_away;
        asks += since.asks.answered;
        // Nobody is waiting to be tried, and everyone is still listed.
        let (reachable, leads) = node.community_peers(&gardeners).unwrap();
        assert_eq!((reachable.len(), leads.len()), (n - 1, 0), "of {n}");
    }
    osp_proto::clock::reset();
    (taken, turned_away, asks)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_community_whose_nodes_know_each_other_takes_no_asker() {
    for n in [3, 4, 10] {
        let (taken, turned_away, asks) = quiet(n).await;
        println!("{n} nodes, 14 quiet days: {asks} asks answered, {taken} askers taken");
        // They did ask each other, all along.
        assert!(asks as usize >= n, "{n} nodes: {asks} asks");
        assert_eq!((taken, turned_away), (0, 0), "{n} nodes");
    }
}
