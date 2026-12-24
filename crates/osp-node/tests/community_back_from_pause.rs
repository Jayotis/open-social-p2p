//! A subscriber back from a long pause gets its posts out again (ADR 0047,
//! amended 2026-12-22, part 2, item 8), with real nodes on the simulated
//! network.
//!
//! Five nodes carry Gardeners and each has the other four as peers. Bob's
//! owner pauses it for 16 days. His node stays on. The others note at his
//! daily check that he isn't carrying it, ask three more times in a week,
//! and let him go: he's on nobody's list. His own four peers stay: the days
//! of his pause don't count against them.
//!
//! He resumes it, and his node restarts before its next round. It has 4
//! usable peers, so by the rule for a node short of peers it would
//! introduce itself to nobody, and nobody would pull from it. A note
//! published at his node then is the test: after his node's first round and
//! two rounds of every other node, all four hold it.
//!
//! Before item 8 his own list was empty too after 14 days, he asked nobody,
//! and nobody had the note 12 days later.
//!
//! Which three peers a round pulls from is drawn at random, so the test
//! asserts only what holds whichever they are. The waits before the return
//! run until what they wait for has happened.
//!
//! It runs twice: with today's rule for a node back from a pause (item 8,
//! rule c), and with the amendment of 2026-12-21's part 2, which replaces
//! that rule (correction G). Every assertion holds for both.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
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

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const NAMES: [&str; 5] = ["Alice", "Bob", "Carol", "Dave", "Kim"];
const BOB: usize = 1;
/// Whether the nodes run the amendment of 2026-12-21's part 2
/// (`SimSettings::reintroduce`).
static REINTRODUCE: AtomicBool = AtomicBool::new(true);

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// Starts the node called `name`, new or as it stopped.
async fn spawn(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        reintroduce: REINTRODUCE.load(Ordering::Relaxed),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    spawn(root, net, name).await
}

async fn ok(node: &Node, req: ClientRequest) {
    let answer = node.handle(req).await;
    assert!(matches!(answer, ClientResponse::Ok), "{answer:?}");
}

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

async fn round(node: &Node) {
    node.pull_communities().await.unwrap();
}

/// A note by `by`, put in `node` as if its owner wrote it there: no other
/// node has it.
fn note_at(node: &Node, by: &SecretKey, community: CommunityId, text: &str) -> ObjectId {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(now_ms() as u64),
        community: Some(community),
        body: CommunityBody::FixtureNote(FixtureNote {
            content: text.into(),
            media: Vec::new(),
        }),
    });
    let note = SignedObject::sign(by, &payload).unwrap();
    assert!(matches!(
        node.receive_community(&note, None).unwrap(),
        Received::Stored { .. }
    ));
    note.id()
}

/// The nodes other than Bob's that hold the record `id`.
fn holders(nodes: &[Node], id: &ObjectId) -> usize {
    (0..nodes.len())
        .filter(|i| *i != BOB && nodes[*i].community_record(id).unwrap().is_some())
        .count()
}

/// The nodes other than Bob's that have him as a peer of any kind.
fn lists(nodes: &[Node], id: &CommunityId, bob: EndpointId) -> usize {
    (0..nodes.len())
        .filter(|i| {
            let (reachable, potential) = nodes[*i].community_peers(id).unwrap();
            *i != BOB && (reachable.contains(&bob) || potential.contains(&bob))
        })
        .count()
}

/// One round of every node but Bob's, in turn.
async fn others_round(nodes: &[Node]) {
    for (i, node) in nodes.iter().enumerate() {
        if i != BOB {
            round(node).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_post_after_a_16_day_pause_reaches_every_node() {
    for reintroduce in [false, true] {
        REINTRODUCE.store(reintroduce, Ordering::Relaxed);
        back_after_16_days(reintroduce).await;
    }
}

async fn back_after_16_days(reintroduce: bool) {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(157);
    let mut nodes = Vec::new();
    for name in NAMES {
        nodes.push(start(root, &net, name).await);
    }
    let mut ids = Vec::new();
    for node in &nodes {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let bobs = ids[BOB];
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
        round(node).await;
    }
    // Every owner gives the other four as contacts, and each node pulls
    // until all four have served it.
    for (i, node) in nodes.iter().enumerate() {
        for (j, endpoint) in ids.iter().enumerate() {
            if i != j {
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
    let mut rounds = 0;
    while nodes
        .iter()
        .any(|n| n.community_peers(&id).unwrap().0.len() < NAMES.len() - 1)
    {
        rounds += 1;
        assert!(rounds < 20, "the nodes didn't come to know each other");
        pass(HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    // A note a node lacked makes its sender a working partner, as in use.
    note_at(&nodes[BOB], &jimmy, id, "The beans are up");
    pass(HOUR);
    others_round(&nodes).await;
    round(&nodes[BOB]).await;
    assert_eq!(lists(&nodes, &id, bobs), 4);
    assert!(!nodes[BOB].community_introducing(&id), "he has his peers");

    // Bob's owner pauses Gardeners. His node stays on and runs its rounds.
    ok(&nodes[BOB], ClientRequest::CommunityPause { community: id }).await;
    let paused_at = now_ms();
    // Hourly, until each of the others has had his answer without the
    // founding record: it falls due a day after his last checked record.
    let noted = |nodes: &[Node]| {
        (0..nodes.len())
            .filter(|i| *i != BOB && !nodes[*i].community_not_carrying(&id).unwrap().is_empty())
            .count()
    };
    let mut rounds = 0;
    while noted(&nodes) < 4 {
        rounds += 1;
        assert!(rounds < 100, "{} noted that he stopped", noted(&nodes));
        pass(HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    // Then 4 rounds a day. Each asks him again 1, 3 and 7 days after its
    // sign, and lets him go.
    while now_ms() < paused_at + 16 * DAY {
        pass(6 * HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    assert_eq!(lists(&nodes, &id, bobs), 0, "he's on nobody's list");
    let (own, leads) = nodes[BOB].community_peers(&id).unwrap();
    assert_eq!((own.len(), leads.len()), (4, 0), "his own peers stayed");
    for node in &nodes {
        // What the pause left in the counters isn't the return's.
        node.take_community_introductions();
    }

    // He resumes it, and his node restarts before its next round.
    ok(
        &nodes[BOB],
        ClientRequest::CommunityResume { community: id },
    )
    .await;
    let bob = nodes.remove(BOB);
    bob.shutdown().await.unwrap();
    nodes.insert(BOB, spawn(root, &net, NAMES[BOB]).await);
    let back = note_at(&nodes[BOB], &jimmy, id, "Bob is back");
    assert_eq!(holders(&nodes, &back), 0);

    // His first round pulls from three of his four peers, the founding
    // record first, and introduces him to each. None knew him any more:
    // each takes him as a lead.
    round(&nodes[BOB]).await;
    let sent = nodes[BOB].community_diag().intros_sent;
    assert_eq!((sent.sent, sent.accepted), (3, 3), "{sent:?}");
    // With part 2 of 2026-12-21 they are an overlooked node's first turn:
    // from the resume every peer is taken as not counting it, and it
    // tells those that have served the founding record since (correction
    // G). Without it, the day after a resume and its count of 4.
    let overlooked = nodes[BOB].community_diag().overlooked;
    let turn = if reintroduce { (1, 3, 3) } else { (0, 0, 0) };
    assert_eq!(
        (overlooked.turns, overlooked.told, overlooked.accepted),
        turn,
        "{overlooked:?}"
    );
    assert!(
        !nodes[BOB].community_introducing(&id),
        "not for being short of peers: he has 4"
    );
    assert_eq!(holders(&nodes, &back), 0, "nobody was sent anything");
    // Each of the three tries him in its next round, ahead of any other
    // lead, and pulls the note. The fourth pulls from all three of the
    // others in its round after that.
    others_round(&nodes).await;
    assert!(holders(&nodes, &back) >= 3, "{}", holders(&nodes, &back));
    others_round(&nodes).await;
    assert_eq!(holders(&nodes, &back), 4, "his note reached every node");
    assert!(lists(&nodes, &id, bobs) >= 3);

    // The introductions stay within their bounds. Through the rest of the
    // day he introduces himself to the fourth peer at most, and never
    // twice to one: 4 sent, and each node took one from him.
    for _ in 0..20 {
        pass(HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    let sent = nodes[BOB].community_diag().intros_sent;
    assert!(sent.sent <= 4 && sent.accepted == sent.sent, "{sent:?}");
    let mut took = 0;
    for (i, node) in nodes.iter().enumerate() {
        for (from, by) in node.take_community_introductions() {
            if i != BOB && from == bobs {
                assert_eq!((by.taken, by.known), (1, 0), "{}: {by:?}", NAMES[i]);
                took += 1;
            }
        }
    }
    assert_eq!(took, sent.sent);

    // It ends with the day. His node restarts and forgets whom it told:
    // were it still introducing itself, it would tell every peer again.
    pass(5 * HOUR);
    let bob = nodes.remove(BOB);
    bob.shutdown().await.unwrap();
    nodes.insert(BOB, spawn(root, &net, NAMES[BOB]).await);
    for _ in 0..4 {
        pass(HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    let sent = nodes[BOB].community_diag().intros_sent;
    assert_eq!(sent.sent, 0, "{sent:?}");
    assert!(sent.not_needed > 0, "{sent:?}");
    // And what he posts still gets out.
    let later = note_at(&nodes[BOB], &jimmy, id, "The squash is in");
    let mut rounds = 0;
    while holders(&nodes, &later) < 4 {
        rounds += 1;
        assert!(
            rounds < 50,
            "{} hold his later note",
            holders(&nodes, &later)
        );
        pass(HOUR);
        others_round(&nodes).await;
    }
    osp_proto::clock::reset();
}
