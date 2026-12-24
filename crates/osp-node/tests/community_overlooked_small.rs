//! Who counts a node, in small communities (ADR 0047, amended 2026-12-21,
//! part 2, with the corrections of 2026-12-22), with real nodes on the
//! simulated network.
//!
//! Communities of 2, 3, 5 and 10 nodes that all list each other, one
//! after another. A note is posted every round, at each node in turn.
//! For a day of hourly rounds and four days of four rounds a day, no node
//! is ever found overlooked, and none sends an introduction for it. In
//! the 2 and the 3 no node is judged at all: under 4 peers the rule does
//! nothing.
//!
//! Then, in the 5 and the 10, every other node takes Bob off its list, as
//! a full list lets a peer go, and Bob's node is given a note nobody else
//! holds. His own peers stay, so he isn't short of peers and introduces
//! himself to nobody by today's rule.
//!
//! - **In the 10,** his node first runs 48 hours with the rule off: he is
//!   on nobody's list, and nobody has his note. Then it restarts with the
//!   rule on. Its asks for referrals come back empty, twice from each
//!   peer and 4 hours apart, and it finds itself overlooked. It
//!   introduces itself to peers confirmed not to count it, 4 a turn, they
//!   try it as a lead, and his note reaches every node.
//! - **In the 5,** the others have 3 peers each once he is gone, so they
//!   are short of peers themselves and take him back as an anchor (part 4
//!   of 2026-12-22), whatever his node does. The test asserts that his
//!   note reaches every node, and prints which came first.
//!
//! Which three peers a round pulls from is drawn at random, so the test
//! asserts only what holds whichever they are, and prints the hours it
//! took.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, SecretKey, SignedObject,
    clock::now_ms,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse},
};

const NAMES: [&str; 10] = [
    "Alice", "Bob", "Carol", "Dave", "Erin", "Frank", "Grace", "Heidi", "Ivan", "Kim",
];
const BOB: usize = 1;
/// A node's owner gives at most 8 contacts a community.
const CONTACTS: usize = 8;

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// Starts the node called `name`, new or as it stopped, with part 2's
/// rule on or off.
async fn spawn(root: &Path, net: &SimNet, name: &str, reintroduce: bool) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        reintroduce,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

async fn ok(node: &Node, req: ClientRequest) {
    let answer = node.handle(req).await;
    assert!(matches!(answer, ClientResponse::Ok), "{answer:?}");
}

fn pass_hours(hours: u64) {
    osp_proto::clock::advance(Duration::from_secs(hours * 3600));
}

/// A community of `size` nodes.
struct World {
    dir: tempfile::TempDir,
    net: SimNet,
    nodes: Vec<Node>,
    ids: Vec<EndpointId>,
    id: CommunityId,
    jimmy: SecretKey,
    notes: usize,
}

impl World {
    fn size(&self) -> usize {
        self.nodes.len()
    }

    /// A note by Jimmy, put in the node `at` as if its owner wrote it
    /// there: no other node has it.
    fn note_at(&mut self, at: usize) -> ObjectId {
        self.notes += 1;
        let payload = Payload::Community(CommunityRecord {
            actor: self.jimmy.public(),
            published: osp_proto::rfc3339_from_ms(now_ms() as u64),
            community: Some(self.id),
            body: CommunityBody::FixtureNote(FixtureNote {
                content: format!("Note {}", self.notes),
                media: Vec::new(),
            }),
        });
        let note = SignedObject::sign(&self.jimmy, &payload).unwrap();
        assert!(matches!(
            self.nodes[at].receive_community(&note, None).unwrap(),
            Received::Stored { .. }
        ));
        note.id()
    }

    /// `hours` pass, a note is posted at the next node in turn, Bob's
    /// among them or not, and every node runs a round.
    async fn round(&mut self, hours: u64, bob_posts: bool) {
        pass_hours(hours);
        let mut at = self.notes % self.size();
        if at == BOB && !bob_posts {
            at = (at + 1) % self.size();
            self.notes += 1;
        }
        self.note_at(at);
        for node in &self.nodes {
            node.pull_communities().await.unwrap();
        }
    }

    /// The nodes other than Bob's that hold the record `id`.
    fn holders(&self, id: &ObjectId) -> usize {
        (0..self.size())
            .filter(|i| *i != BOB && self.nodes[*i].community_record(id).unwrap().is_some())
            .count()
    }

    /// The nodes other than Bob's that have him as a reachable peer.
    fn lists(&self) -> usize {
        (0..self.size())
            .filter(|i| {
                let (reachable, _) = self.nodes[*i].community_peers(&self.id).unwrap();
                *i != BOB && reachable.contains(&self.ids[BOB])
            })
            .count()
    }

    /// No node finds itself overlooked, as of now.
    fn nobody_overlooked(&self) {
        for (i, node) in self.nodes.iter().enumerate() {
            let of = node.community_counted_by(&self.id).unwrap();
            assert!(!of.overlooked, "{} of {}: {of:?}", NAMES[i], self.size());
            if self.size() < 5 {
                assert!(!of.judged, "{} of {}: {of:?}", NAMES[i], self.size());
            }
        }
    }

    /// Bob's node stops and starts again, with the rule on or off.
    async fn restart_bob(&mut self, reintroduce: bool) {
        let bob = self.nodes.remove(BOB);
        bob.shutdown().await.unwrap();
        let bob = spawn(self.dir.path(), &self.net, NAMES[BOB], reintroduce).await;
        self.nodes.insert(BOB, bob);
    }
}

/// `size` nodes that carry Gardeners and all list each other.
async fn world(size: usize, seed: u64) -> World {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(seed);
    let mut nodes = Vec::new();
    for name in &NAMES[..size] {
        let mut config = Config::local_test(name);
        config.endpoints.enabled = true;
        Node::init(&home(dir.path(), name), &config).unwrap();
        nodes.push(spawn(dir.path(), &net, name, true).await);
    }
    let mut ids = Vec::new();
    for node in &nodes {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let jimmy = SecretKey::generate();
    let ClientResponse::Community { id } = nodes[0]
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![nodes[0].identity(), jimmy.public()],
        })
        .await
    else {
        panic!("no community");
    };
    for node in &nodes[1..] {
        node.subscribe_community(&id, Some(ids[0])).await.unwrap();
        node.pull_communities().await.unwrap();
    }
    // Every owner gives the others as contacts, up to the 8 a community
    // may have: in the 10, each leaves out the node five places on, and
    // comes to it by a referral.
    for (i, node) in nodes.iter().enumerate() {
        for (j, endpoint) in ids.iter().enumerate() {
            let left_out = size > CONTACTS + 1 && j == (i + size / 2) % size;
            if i != j && !left_out {
                let (community, endpoint) = (id, *endpoint);
                ok(
                    node,
                    ClientRequest::CommunityContact {
                        community,
                        endpoint,
                    },
                )
                .await;
            }
        }
    }
    let mut world = World {
        dir,
        net,
        nodes,
        ids,
        id,
        jimmy,
        notes: 0,
    };
    let mut rounds = 0;
    while world
        .nodes
        .iter()
        .any(|n| n.community_peers(&id).unwrap().0.len() < size - 1)
    {
        rounds += 1;
        assert!(rounds < 80, "{size} nodes didn't come to know each other");
        world.round(1, true).await;
        world.nobody_overlooked();
    }
    eprintln!("{size} nodes: all list each other after {rounds} rounds");
    world
}

/// What became of Bob once every other node had let him go.
#[derive(Debug, Default)]
struct Back {
    /// The hour his node first found itself overlooked, first introduced
    /// itself for it, a first node held his note, and all did.
    found_out: Option<u64>,
    told: Option<u64>,
    first: Option<u64>,
    all: Option<u64>,
}

/// Hourly rounds, up to `hours`, until every other node holds `note`.
async fn watch(world: &mut World, note: &ObjectId, hours: u64) -> Back {
    let mut back = Back::default();
    for hour in 1..=hours {
        world.round(1, false).await;
        // By his node's own counters: within the round in which it
        // introduces itself, those it told may try it and count it again.
        let diag = world.nodes[BOB].community_diag().overlooked;
        if diag.overlooked_rounds > 0 {
            back.found_out.get_or_insert(hour);
        }
        if diag.told > 0 {
            back.told.get_or_insert(hour);
        }
        let holders = world.holders(note);
        if holders > 0 {
            back.first.get_or_insert(hour);
        }
        if holders == world.size() - 1 {
            back.all = Some(hour);
            break;
        }
    }
    back
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_taken_off_every_list_finds_out_and_its_post_gets_out() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    for (size, seed) in [(2, 211), (3, 212), (5, 213), (10, 214)] {
        let mut world = world(size, seed).await;
        let id = world.id;

        // A day of hourly rounds, then four days of four rounds a day.
        for round in 0..40 {
            world.round(if round < 24 { 1 } else { 6 }, true).await;
            world.nobody_overlooked();
        }
        for (i, node) in world.nodes.iter().enumerate() {
            let diag = node.community_diag().overlooked;
            let of = node.community_counted_by(&id).unwrap();
            assert_eq!(
                (diag.overlooked_rounds, diag.turns, diag.told),
                (0, 0, 0),
                "{} of {size}: {diag:?}",
                NAMES[i]
            );
            if size < 5 {
                assert_eq!(diag.judged_rounds, 0, "{} of {size}", NAMES[i]);
            } else {
                // Signs enough to judge on, and it's counted.
                assert!(of.judged, "{} of {size}: {of:?}", NAMES[i]);
                assert!(diag.judged_rounds > 0, "{} of {size}: {diag:?}", NAMES[i]);
            }
        }
        if size < 5 {
            continue;
        }

        // Every other node lets Bob go. In the 10 his node runs the first
        // 48 hours with the rule off.
        if size == 10 {
            world.restart_bob(false).await;
        }
        let bobs = world.ids[BOB];
        for (i, node) in world.nodes.iter().enumerate() {
            if i != BOB {
                assert!(node.let_community_peer_go(&id, &bobs).unwrap());
            }
        }
        assert_eq!(world.lists(), 0);
        let note = world.note_at(BOB);
        let (own, _) = world.nodes[BOB].community_peers(&id).unwrap();
        assert_eq!(own.len(), size - 1, "his own peers stay");

        if size == 10 {
            let off = watch(&mut world, &note, 48).await;
            eprintln!("10 nodes, the rule off for 48 hours: {off:?}");
            assert_eq!(world.holders(&note), 0, "nobody pulls from him");
            assert_eq!(world.lists(), 0);
            assert!(
                !world.nodes[BOB].community_introducing(&id),
                "he has his peers"
            );
            world.restart_bob(true).await;
        }

        let back = watch(&mut world, &note, 72).await;
        let diag = world.nodes[BOB].community_diag().overlooked;
        eprintln!(
            "{size} nodes, the rule on: {back:?}, on {} lists, {diag:?}",
            world.lists()
        );
        assert!(back.all.is_some(), "{size}: his note reached {back:?}");
        if size == 10 {
            // Nothing else brings him back: his node found out and
            // introduced itself, within the day's 12.
            let (found_out, told) = (back.found_out.unwrap(), back.told.unwrap());
            assert!(found_out <= told && told <= back.first.unwrap(), "{back:?}");
            assert!(diag.told >= 1 && diag.accepted >= 1, "{diag:?}");
            assert!(diag.told <= 12 * 3, "{diag:?}");
            assert!(world.lists() >= 3, "{}", world.lists());
        }

        // Once enough count him again, his node stops: a day of rounds
        // later it has sent nothing more for being overlooked.
        for _ in 0..8 {
            world.round(1, true).await;
        }
        let before = world.nodes[BOB].community_diag().overlooked.told;
        for _ in 0..24 {
            world.round(1, true).await;
        }
        let of = world.nodes[BOB].community_counted_by(&id).unwrap();
        let diag = world.nodes[BOB].community_diag().overlooked;
        eprintln!(
            "{size} nodes, a day later: {of:?}, on {} lists",
            world.lists()
        );
        assert!(!of.overlooked, "{of:?}");
        assert_eq!(diag.told, before, "{diag:?}");
        for node in world.nodes.drain(..) {
            node.shutdown().await.unwrap();
        }
    }
}
