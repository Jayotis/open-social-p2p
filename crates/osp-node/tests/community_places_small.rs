//! Kept and open places (ADR 0047, amended 2026-12-21, part 1) at real
//! nodes on the simulated network, in a community small enough that no
//! list is full: nothing is kept, nobody is let go, and the community
//! works as it does with the rule off.
//!
//! Five nodes that all know each other, for 6 days. A member's note is put
//! in one node each day, in turn, and Erin's node is off the network for
//! 6 hours of the third day. The same world runs with the rule on every
//! node and on none.
//!
//! What it shows of the rule's bookkeeping, which runs whatever the size
//! of the list: every pull that a peer answered to the end is counted for
//! it, with or without a record; the pulls Erin's node didn't answer are
//! counted as tried and not as answered; and a peer that sent a note this
//! node lacked is noted as useful. No place is kept under 64 peers.
//!
//! This file moves the test clock, so it holds one test.

use std::{collections::BTreeSet, path::Path, time::Duration};

use osp_node::{
    Config, Node, SimSettings,
    simnet::{Link, SimNet},
};
use osp_proto::{CommunityId, EndpointId, ObjectId, SecretKey, rpc::ClientRequest};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{found, note_at, ok, switch_off, switch_on};

const HOUR: i64 = 60 * 60 * 1000;
const NODES: usize = 5;
const DAYS: usize = 6;

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

async fn rounds(nodes: &[Node]) {
    for node in nodes {
        node.pull_communities().await.unwrap();
    }
}

/// A node on `net` whose full lists keep places, or with `rule` off don't.
async fn start(root: &Path, net: &SimNet, name: &str, rule: bool) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        kept_places: rule,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

fn peers(node: &Node, community: &CommunityId) -> BTreeSet<EndpointId> {
    node.community_peers(community)
        .unwrap()
        .0
        .into_iter()
        .collect()
}

/// What one world came to.
struct Outcome {
    /// Each node's peers at the end.
    lists: Vec<BTreeSet<EndpointId>>,
    /// How many of the 6 notes each node holds.
    notes: Vec<usize>,
    /// Each node's places, and the media endpoint of Erin's node.
    places: Vec<Vec<osp_node::PeerPlace>>,
    erin: EndpointId,
    /// Kept places given, and given up, and rounds a lead was held back,
    /// on all nodes together.
    kept: u64,
    gave_up: u64,
    leads_held: u64,
}

async fn world(rule: bool) -> Outcome {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(1223);
    let mut nodes = Vec::new();
    for name in ["Kim", "Bob", "Carol", "Dave", "Erin"] {
        nodes.push(start(dir.path(), &net, name, rule).await);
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
    for (i, node) in nodes.iter().enumerate() {
        for step in 1..NODES {
            let contact = ClientRequest::CommunityContact {
                community: gardeners,
                endpoint: ids[(i + step) % NODES],
            };
            ok(node, contact).await;
        }
    }
    let mut hours = 0;
    while nodes.iter().any(|n| peers(n, &gardeners).len() < NODES - 1) {
        hours += 1;
        assert!(hours < 72, "the five didn't come to know each other");
        pass(HOUR);
        rounds(&nodes).await;
    }

    let erin = ids[NODES - 1];
    let mut notes: Vec<ObjectId> = Vec::new();
    for day in 0..DAYS {
        // One note a day, at a different node each day but Erin's.
        let at = &nodes[day % (NODES - 1)];
        notes.push(note_at(at, &jimmy, gardeners, &format!("day {day}")));
        for hour in 0..24 {
            // A node that's off the network drops what's sent to it: each
            // pull of one would wait out its 10 seconds while the test
            // clock runs hours.
            if (day, hour) == (2, 6) {
                osp_node::community::set_network_wait(Duration::from_millis(500));
                switch_off(&net, erin, Duration::from_millis(500));
            }
            if (day, hour) == (2, 12) {
                switch_on(&net, erin);
                osp_node::community::set_network_wait(Duration::from_secs(10));
            }
            pass(HOUR);
            rounds(&nodes).await;
        }
    }

    let (mut kept, mut gave_up, mut leads_held) = (0, 0, 0);
    for node in &nodes {
        let of = node.community_diag().kept_places;
        kept += of.kept;
        gave_up += of.not_carrying
            + of.silent
            + of.drawn
            + of.nothing_new
            + of.unfinished
            + of.slow
            + of.drawn_of_two;
        leads_held += of.leads_held;
    }
    let outcome = Outcome {
        lists: nodes.iter().map(|n| peers(n, &gardeners)).collect(),
        notes: nodes
            .iter()
            .map(|n| {
                notes
                    .iter()
                    .filter(|id| n.community_record(id).unwrap().is_some())
                    .count()
            })
            .collect(),
        places: nodes
            .iter()
            .map(|n| n.community_places(&gardeners).unwrap())
            .collect(),
        erin,
        kept,
        gave_up,
        leads_held,
    };
    osp_proto::clock::reset();
    outcome
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_community_keeps_no_place_and_works_as_before() {
    let with = world(true).await;
    let without = world(false).await;

    for (name, of) in [("with the rule", &with), ("without", &without)] {
        // Everyone still pulls from everyone, and holds every note.
        for list in &of.lists {
            assert_eq!(list.len(), NODES - 1, "{name}");
        }
        assert_eq!(of.notes, [DAYS; NODES], "{name}");
        // No place was kept or given up, and no lead held back.
        assert_eq!((of.kept, of.gave_up, of.leads_held), (0, 0, 0), "{name}");
        assert!(of.places.iter().flatten().all(|p| !p.kept), "{name}");
    }

    // The bookkeeping, with the rule on.
    let (mut tried, mut answered, mut useful) = (0, 0, 0);
    for (i, places) in with.places.iter().enumerate() {
        assert_eq!(places.len(), NODES - 1);
        for p in places {
            assert!(p.answers >= 3, "node {i}: {p:?}");
            assert!(p.answers <= p.pulls, "node {i}: {p:?}");
            // Erin's node was off: its pulls of the others failed, and
            // theirs of it. Every other pull was answered.
            if i != NODES - 1 && p.peer != with.erin {
                assert_eq!(p.answers, p.pulls, "node {i}: {p:?}");
            }
            tried += p.pulls;
            answered += p.answers;
            useful += usize::from(p.useful_ms.is_some());
        }
        // Somebody sent this node each note it didn't get from its owner.
        assert!(places.iter().any(|p| p.useful_ms.is_some()), "node {i}");
    }
    // Erin's node was off for 6 hours: the others tried it and it didn't
    // answer, which counts as tried only.
    let of_erin: Vec<_> = with
        .places
        .iter()
        .flatten()
        .filter(|p| p.peer == with.erin)
        .collect();
    assert_eq!(of_erin.len(), NODES - 1);
    let missed: i64 = of_erin.iter().map(|p| p.pulls - p.answers).sum();
    assert!(missed >= 1, "no pull of Erin's node went unanswered");
    println!(
        "5 nodes, 6 days: {tried} pulls tried, {answered} answered, {missed} of Erin's node \
         unanswered, {useful} of 20 peers noted as having sent something new"
    );

    // With the rule off the same columns are written, and nothing reads them.
    assert!(without.places.iter().flatten().all(|p| !p.kept));
}
