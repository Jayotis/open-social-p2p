//! How many nodes take a subscriber back from a pause, with more than four
//! peers and restarts on the way (ADR 0047, amended 2026-12-22, part 2, item
//! 8), with real nodes on the simulated network.
//!
//! Seven nodes carry Gardeners and each has the other six as peers. Bob's
//! owner pauses it for 16 days, and he's on nobody's list. He resumes.
//!
//! - **Without a restart, 4 nodes take him and no more.** His node pulls
//!   from all six, and stops introducing itself at the fourth that took
//!   it.
//! - **A restart starts the count again.** How many took him is in his
//!   node's memory. After a restart it tells each peer it pulls from once
//!   more. Those that took him answer "known", which uses none of their 8
//!   a day. The two that hadn't take him: one of their 8 each. So 6 nodes
//!   took him where 4 would have.
//! - **No node takes him twice,** however often he restarts, so it's never
//!   more than his peers. A second restart has him tell each once more,
//!   and every answer is "known".
//! - **One introduction a pull at most,** so a restart never has him send
//!   more than he pulls.
//!
//! Which three peers a round pulls from is drawn at random, so the test
//! asserts only what holds whichever they are.
//!
//! That is today's rule (item 8, rule c). The test runs a second time
//! with the amendment of 2026-12-21's part 2, which replaces it
//! (correction G), and there the count of 4 doesn't exist:
//!
//! - **His node tells the three peers its first round pulled from, and
//!   the other three a turn later,** about an hour on. All six take him.
//!   The others run no round meanwhile, so nothing tells his node that
//!   anyone counts it.
//! - **A restart tells nobody again.** Its turns and the wait after the
//!   last are in its database (correction E).
//! - **No node takes him twice,** as before.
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
const NAMES: [&str; 7] = ["Alice", "Bob", "Carol", "Dave", "Erin", "Frank", "Kim"];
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

/// Stops Bob's node and starts it again as it was.
async fn restart_bob(nodes: &mut Vec<Node>, root: &Path, net: &SimNet) {
    let bob = nodes.remove(BOB);
    bob.shutdown().await.unwrap();
    nodes.insert(BOB, spawn(root, net, NAMES[BOB]).await);
}

/// Adds to `took` and `knew` what each node made of Bob's introductions
/// since the last look.
fn tally(nodes: &[Node], bob: EndpointId, took: &mut [u64; 7], knew: &mut [u64; 7]) {
    for (i, node) in nodes.iter().enumerate() {
        for (from, by) in node.take_community_introductions() {
            if i != BOB && from == bob {
                assert_eq!(by.taken + by.known, by_all(&by), "{}: {by:?}", NAMES[i]);
                took[i] += by.taken;
                knew[i] += by.known;
            }
        }
    }
}

/// Every answer counted in `by`.
fn by_all(by: &osp_node::community::ByReferral) -> u64 {
    by.taken + by.known + by.excluded + by.too_many + by.full + by.not_subscribed
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_starts_the_count_of_4_again_and_no_node_takes_him_twice() {
    for reintroduce in [false, true] {
        REINTRODUCE.store(reintroduce, Ordering::Relaxed);
        back_with_restarts(reintroduce).await;
    }
}

async fn back_with_restarts(reintroduce: bool) {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(167);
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
        assert!(rounds < 30, "the nodes didn't come to know each other");
        pass(HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    assert_eq!(lists(&nodes, &id, bobs), 6);

    // Bob's owner pauses Gardeners for 16 days. The others let him go, and
    // his own six peers stay.
    ok(&nodes[BOB], ClientRequest::CommunityPause { community: id }).await;
    let paused_at = now_ms();
    while now_ms() < paused_at + 16 * DAY {
        pass(6 * HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    assert_eq!(lists(&nodes, &id, bobs), 0, "he's on nobody's list");
    assert_eq!(nodes[BOB].community_peers(&id).unwrap().0.len(), 6);
    for node in &nodes {
        node.take_community_introductions();
    }
    let (mut took, mut knew) = ([0; 7], [0; 7]);

    // He resumes, and his node isn't restarted. Its rounds pull from all
    // six peers, and it introduces itself until four have taken it. The
    // other two are pulled from and told nothing. The others run no round
    // meanwhile, so none of them hears of him from another.
    ok(
        &nodes[BOB],
        ClientRequest::CommunityResume { community: id },
    )
    .await;
    let back = note_at(&nodes[BOB], &jimmy, id, "Bob is back");
    let before = nodes[BOB].community_diag().intros_sent;
    for _ in 0..40 {
        round(&nodes[BOB]).await;
        pass(3 * MINUTE);
    }
    let sent = nodes[BOB].community_diag().intros_sent;
    if reintroduce {
        let sent = sent.sent - before.sent;
        back_with_restarts_and_turns(nodes, (id, bobs), sent, &back, root, &net).await;
        return;
    }
    assert_eq!(
        (sent.sent - before.sent, sent.accepted - before.accepted),
        (4, 4),
        "{sent:?}"
    );
    tally(&nodes, bobs, &mut took, &mut knew);
    assert_eq!(took.iter().sum::<u64>(), 4, "{took:?}");
    assert_eq!(knew.iter().sum::<u64>(), 0, "{knew:?}");
    assert!(took.iter().all(|n| *n <= 1), "{took:?}");

    // His node restarts, and has forgotten that four took it. It tells
    // each peer it pulls from once more, one introduction a pull at most.
    // The four answer "known". The two that hadn't taken him do, and with
    // them six nodes have spent one of their day's 8 on him.
    restart_bob(&mut nodes, root, &net).await;
    let mut rounds = 0;
    while nodes[BOB].community_diag().intros_sent.sent < 6 {
        rounds += 1;
        assert!(
            rounds < 100,
            "{:?}",
            nodes[BOB].community_diag().intros_sent
        );
        round(&nodes[BOB]).await;
        pass(3 * MINUTE);
    }
    for _ in 0..10 {
        round(&nodes[BOB]).await;
        pass(3 * MINUTE);
    }
    let sent = nodes[BOB].community_diag().intros_sent;
    assert_eq!((sent.accepted, sent.known), (2, 4), "{sent:?}");
    assert_eq!(sent.sent, 6, "one for each peer, and no more: {sent:?}");
    tally(&nodes, bobs, &mut took, &mut knew);
    for (i, name) in NAMES.iter().enumerate() {
        if i != BOB {
            assert_eq!(took[i], 1, "{name} took him once: {took:?}");
        }
    }
    assert_eq!(knew.iter().sum::<u64>(), 4, "{knew:?}");

    // Each of the six tries him ahead of any other lead, and has his note.
    assert_eq!(holders(&nodes, &back), 0);
    others_round(&nodes).await;
    assert_eq!(holders(&nodes, &back), 6, "his note reached every node");
    assert_eq!(lists(&nodes, &id, bobs), 6, "and he's on every list again");

    // A second restart. Every node has him by now, so each answers
    // "known" when it's told again: nobody takes him twice.
    restart_bob(&mut nodes, root, &net).await;
    let mut rounds = 0;
    while nodes[BOB].community_diag().intros_sent.sent < 6 {
        rounds += 1;
        assert!(
            rounds < 100,
            "{:?}",
            nodes[BOB].community_diag().intros_sent
        );
        round(&nodes[BOB]).await;
        pass(3 * MINUTE);
    }
    for _ in 0..10 {
        round(&nodes[BOB]).await;
        pass(3 * MINUTE);
    }
    let sent = nodes[BOB].community_diag().intros_sent;
    assert_eq!(
        (sent.sent, sent.accepted, sent.known),
        (6, 0, 6),
        "{sent:?}"
    );
    tally(&nodes, bobs, &mut took, &mut knew);
    assert_eq!(took.iter().sum::<u64>(), 6, "{took:?}");
    assert!(took.iter().all(|n| *n <= 1), "{took:?}");
    osp_proto::clock::reset();
}

/// The rest of it with part 2 of 2026-12-21: `sent` introductions went in
/// the two hours since Bob resumed, in two turns.
async fn back_with_restarts_and_turns(
    mut nodes: Vec<Node>,
    (id, bobs): (CommunityId, EndpointId),
    sent: u64,
    back: &ObjectId,
    root: &Path,
    net: &SimNet,
) {
    let (mut took, mut knew) = ([0; 7], [0; 7]);
    let overlooked = nodes[BOB].community_diag().overlooked;
    assert_eq!(sent, 6, "{overlooked:?}");
    assert_eq!(
        (overlooked.turns, overlooked.told, overlooked.accepted),
        (2, 6, 6),
        "{overlooked:?}"
    );
    tally(&nodes, bobs, &mut took, &mut knew);
    assert_eq!(took.iter().sum::<u64>(), 6, "{took:?}");
    assert_eq!(knew.iter().sum::<u64>(), 0, "{knew:?}");
    assert!(took.iter().all(|n| *n <= 1), "{took:?}");

    // His node restarts twice. Nobody is told again: a third turn falls
    // due in these hours, and every peer took him within the last day.
    for _ in 0..2 {
        restart_bob(&mut nodes, root, net).await;
        for _ in 0..40 {
            round(&nodes[BOB]).await;
            pass(3 * MINUTE);
        }
        let sent = nodes[BOB].community_diag().intros_sent;
        assert_eq!(sent.sent, 0, "{sent:?}");
    }
    tally(&nodes, bobs, &mut took, &mut knew);
    assert_eq!(took.iter().sum::<u64>(), 6, "{took:?}");
    assert_eq!(knew.iter().sum::<u64>(), 0, "{knew:?}");

    // Each of the six tries him ahead of any other lead, and has his note.
    assert_eq!(holders(&nodes, back), 0);
    others_round(&nodes).await;
    assert_eq!(holders(&nodes, back), 6, "his note reached every node");
    assert_eq!(lists(&nodes, &id, bobs), 6, "and he's on every list again");

    // They pull from him and ask him for referrals: his node finds itself
    // counted, and sends nothing more through the next day.
    for _ in 0..26 {
        pass(HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    let of = nodes[BOB].community_counted_by(&id).unwrap();
    assert!(of.judged && !of.overlooked, "{of:?}");
    assert_eq!(nodes[BOB].community_diag().intros_sent.sent, 0);
    osp_proto::clock::reset();
}
