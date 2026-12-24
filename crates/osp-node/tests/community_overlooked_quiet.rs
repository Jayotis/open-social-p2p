//! A quiet community never finds a node overlooked (ADR 0047, amended
//! 2026-12-21, part 2), with real nodes on the simulated network.
//!
//! Ten nodes carry Gardeners. Each owner gave eight of the others as
//! contacts, and nothing is ever posted. For 14 days of four rounds a day
//! the only record that moves is the founding record, at each peer's
//! daily check, and the only signs are the asks for referrals that follow
//! it: about one a peer a day, which is why a sign holds for 3 days.
//!
//! No node is ever found overlooked, and none sends an introduction for
//! it: every introduction sent is one today's rule sends. The test prints
//! how many nodes had signs enough to be judged at each day's end.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use osp_node::{
    Config, Node, SimSettings,
    simnet::{Link, SimNet},
};
use osp_proto::rpc::{ClientRequest, ClientResponse};

const NAMES: [&str; 10] = [
    "Alice", "Bob", "Carol", "Dave", "Erin", "Frank", "Grace", "Heidi", "Ivan", "Kim",
];
/// A node's owner gives at most 8 contacts a community.
const CONTACTS: usize = 8;

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

fn pass_hours(hours: u64) {
    osp_proto::clock::advance(Duration::from_secs(hours * 3600));
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_is_overlooked_in_a_community_where_nothing_is_posted() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(221);
    let size = NAMES.len();
    let mut nodes = Vec::new();
    for name in NAMES {
        nodes.push(start(dir.path(), &net, name).await);
    }
    let mut ids = Vec::new();
    for node in &nodes {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let ClientResponse::Community { id } = nodes[0]
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![nodes[0].identity()],
        })
        .await
    else {
        panic!("no community");
    };
    for node in &nodes[1..] {
        node.subscribe_community(&id, Some(ids[0])).await.unwrap();
        node.pull_communities().await.unwrap();
    }
    // Each owner gives eight of the other nine: not the node five places
    // on, which it may come to by a referral.
    for (i, node) in nodes.iter().enumerate() {
        for (j, endpoint) in ids.iter().enumerate() {
            if i != j && j != (i + size / 2) % size {
                let answer = node
                    .handle(ClientRequest::CommunityContact {
                        community: id,
                        endpoint: *endpoint,
                    })
                    .await;
                assert!(matches!(answer, ClientResponse::Ok), "{answer:?}");
            }
        }
    }
    let nobody_overlooked = |nodes: &[Node]| {
        let mut judged = 0;
        for (i, node) in nodes.iter().enumerate() {
            let of = node.community_counted_by(&id).unwrap();
            assert!(!of.overlooked, "{}: {of:?}", NAMES[i]);
            judged += usize::from(of.judged);
        }
        judged
    };
    let mut rounds = 0;
    while nodes
        .iter()
        .any(|n| n.community_peers(&id).unwrap().0.len() < CONTACTS)
    {
        rounds += 1;
        assert!(rounds < 40, "the nodes didn't come to know each other");
        pass_hours(1);
        for node in &nodes {
            node.pull_communities().await.unwrap();
        }
        nobody_overlooked(&nodes);
    }
    eprintln!("each node has its 8 contacts as peers after {rounds} rounds");

    // 14 days, four rounds a day, nothing posted.
    let mut by_day = Vec::new();
    for day in 0..14 {
        let mut judged = 0;
        for _ in 0..4 {
            pass_hours(6);
            for node in &nodes {
                node.pull_communities().await.unwrap();
            }
            judged = nobody_overlooked(&nodes);
        }
        by_day.push(judged);
        if day == 13 {
            // By then every node has signs from most of its peers.
            assert_eq!(judged, size, "{by_day:?}");
        }
    }
    eprintln!("nodes with signs enough to be judged, at each day's end: {by_day:?}");
    let mut sent = 0;
    for (i, node) in nodes.iter().enumerate() {
        let diag = node.community_diag();
        let of = node.community_counted_by(&id).unwrap();
        let (reachable, _) = node.community_peers(&id).unwrap();
        assert_eq!(
            (
                diag.overlooked.overlooked_rounds,
                diag.overlooked.turns,
                diag.overlooked.told
            ),
            (0, 0, 0),
            "{}: {:?}",
            NAMES[i],
            diag.overlooked
        );
        // Nobody left a list for having nothing new.
        assert!(reachable.len() >= CONTACTS, "{}", NAMES[i]);
        assert_eq!(of.not, 0, "{}: {of:?}", NAMES[i]);
        sent += diag.intros_sent.sent;
        eprintln!("{}: {} peers, {of:?}", NAMES[i], reachable.len());
    }
    eprintln!("introductions sent by today's rule, all ten nodes: {sent}");
}
