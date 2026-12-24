//! A subscriber whose node paused a community for room gets its posts out
//! again once the room is back (ADR 0047, amended 2026-12-22, part 2, item
//! 8), with real nodes on the simulated network.
//!
//! Five nodes carry Gardeners and each has the other four as peers. Bob's
//! node runs out of room for it and pauses it by itself. The others note at
//! his daily check that he isn't carrying it, and each asks him again a day
//! later: that recheck counts, and the next is 2 days off.
//!
//! A day on, the room is back. His node resumes the subscription by
//! itself, pulls from its peers, the founding record first, and introduces
//! itself to each. They still have him on their lists, so they answer
//! "known", as to any peer: what they noted of him isn't told. Each brings
//! his next recheck forward, to its next round.
//!
//! Every node then restarts, his own before it has reached all four. A
//! note published at his node is the test: after one round of every other node, those he
//! introduced himself to hold it, pulled at the recheck, and after a second
//! round all four do. Without item 8 the first would have asked him a day
//! later.
//!
//! The recheck credits nothing: the founding record is one each node holds.
//! The note a node pulls from him after it is work, as any record it lacked.
//!
//! Which three peers a round pulls from is drawn at random, so the test
//! asserts only what holds whichever they are. The waits before the return
//! run until what they wait for has happened.
//!
//! It runs twice: with today's rule for a node back from a pause (item 8,
//! rule c), and with the amendment of 2026-12-21's part 2, which replaces
//! that rule (correction G). There his node's restart tells nobody again:
//! its turn and the wait after it are in the database (correction E).
//! Every other assertion holds for both.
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
    community::{Received, StandingEvent},
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, SecretKey, SignedObject,
    clock::now_ms,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse, SubscriptionState},
};

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const MB: u64 = 1 << 20;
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
        record_standing_events: true,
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

fn state(node: &Node, community: &CommunityId) -> SubscriptionState {
    node.community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == *community)
        .expect("not subscribed")
        .state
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

/// The work `node` noted from `endpoint` since the last look.
fn work_noted(node: &Node, endpoint: EndpointId) -> usize {
    node.take_standing_events()
        .iter()
        .filter(|e| {
            matches!(&e.event, StandingEvent::WorkNoted { endpoint: from, .. } if *from == endpoint)
        })
        .count()
}

/// Restarts the node at `i`.
async fn restart(nodes: &mut Vec<Node>, i: usize, root: &Path, net: &SimNet) {
    let node = nodes.remove(i);
    node.shutdown().await.unwrap();
    nodes.insert(i, spawn(root, net, NAMES[i]).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_post_after_a_pause_for_room_reaches_every_node() {
    for reintroduce in [false, true] {
        REINTRODUCE.store(reintroduce, Ordering::Relaxed);
        back_after_a_pause_for_room(reintroduce).await;
    }
}

async fn back_after_a_pause_for_room(reintroduce: bool) {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(163);
    let mut nodes = Vec::new();
    for name in NAMES {
        nodes.push(start(root, &net, name).await);
    }
    let mut ids = Vec::new();
    for node in &nodes {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let bobs = ids[BOB];
    let others = [0, 2, 3, 4];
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
        assert!(rounds < 20, "the nodes didn't come to know each other");
        pass(HOUR);
        for node in &nodes {
            round(node).await;
        }
    }

    // Bob's node has no room for Gardeners' essential records: it pauses
    // the subscription by itself.
    let (_, essential) = nodes[BOB].community_record_bytes(&id).unwrap();
    nodes[BOB].set_community_quota(essential - 1).await.unwrap();
    assert_eq!(state(&nodes[BOB], &id), SubscriptionState::Paused);
    // Hourly, until each of the others has asked him a second time: the
    // sign at his daily check, and the first recheck a day after it.
    let counted = |nodes: &[Node]| {
        others
            .iter()
            .filter(|i| {
                let noted = nodes[**i].community_not_carrying(&id).unwrap();
                noted.first().is_some_and(|(_, counted, _)| *counted == 1)
            })
            .count()
    };
    let mut rounds = 0;
    while counted(&nodes) < 4 {
        rounds += 1;
        assert!(rounds < 150, "{} asked him twice", counted(&nodes));
        pass(HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    // The last of them asked him a moment ago: its next recheck is 2 days
    // off, and none of the others' is due within a day.
    let before: Vec<_> = others
        .iter()
        .map(|i| nodes[*i].community_not_carrying(&id).unwrap())
        .collect();
    for noted in &before {
        assert_eq!(noted.len(), 1);
        assert!(
            noted[0].0 == bobs && noted[0].2 > now_ms() + DAY,
            "{noted:?}"
        );
    }
    for i in others {
        work_noted(&nodes[i], bobs);
    }

    // The room is back. His node resumes Gardeners by itself in a round,
    // and pulls in the same round.
    let room_back = now_ms();
    // What his node sent while it found its peers isn't the return's.
    let earlier = nodes[BOB].community_diag().intros_sent;
    let since = |nodes: &[Node]| {
        let now = nodes[BOB].community_diag().intros_sent;
        (now.sent - earlier.sent, now.known - earlier.known)
    };
    nodes[BOB].set_community_quota(100 * MB).await.unwrap();
    let mut rounds = 0;
    while state(&nodes[BOB], &id) != SubscriptionState::Active || since(&nodes).0 < 3 {
        rounds += 1;
        assert!(rounds < 6, "{:?}", state(&nodes[BOB], &id));
        round(&nodes[BOB]).await;
    }
    // He has his four peers, and introduced himself all the same. Every
    // answer was "known": nobody told him what it had noted.
    let (sent, known) = since(&nodes);
    assert!(sent >= 3 && known == sent, "{sent} sent, {known} known");
    assert_eq!(nodes[BOB].community_peers(&id).unwrap().0.len(), 4);
    // Each node he reached brought his recheck forward to that moment, and
    // changed nothing else: the count stays, and he's still not picked.
    // `told` is each such node with the date it has now.
    let mut told: Vec<(usize, i64)> = Vec::new();
    for (i, was) in others.iter().zip(&before) {
        let now = nodes[*i].community_not_carrying(&id).unwrap();
        let forward = nodes[*i].community_diag().not_carrying.forward;
        if forward == 0 {
            assert_eq!(&now, was, "{}", NAMES[*i]);
            continue;
        }
        assert_eq!(forward, 1, "{}", NAMES[*i]);
        assert_eq!((now.len(), now[0].0, now[0].1), (1, bobs, 1));
        assert!((room_back..=now_ms()).contains(&now[0].2), "{now:?}");
        told.push((*i, now[0].2));
    }
    assert_eq!(told.len() as u64, sent);

    // His node restarts in the middle of it, and goes on: when the
    // subscription resumed is in its database. Whom it told is in memory
    // and gone, so each peer its next round pulls from is told once more,
    // one introduction a pull at most. Each answers "known" again, and one
    // that had his recheck due already changes nothing.
    restart(&mut nodes, BOB, root, &net).await;
    let back = note_at(&nodes[BOB], &jimmy, id, "Bob is back");
    round(&nodes[BOB]).await;
    let again = nodes[BOB].community_diag().intros_sent;
    if reintroduce {
        // With part 2 of 2026-12-21 the turn it took and the hour's wait
        // after it are in the database too (correction E): nobody is told
        // twice.
        assert_eq!(again.sent, 0, "{again:?}");
    } else {
        assert!(
            (1..=3).contains(&again.sent) && again.known == again.sent,
            "{again:?}"
        );
    }
    for (i, was) in others.iter().zip(&before) {
        let now = nodes[*i].community_not_carrying(&id).unwrap();
        assert_eq!((now.len(), now[0].0, now[0].1), (1, bobs, 1));
        match told.iter().find(|(t, _)| t == i) {
            Some((_, due)) => assert_eq!(now[0].2, *due, "{}: only once", NAMES[*i]),
            None if now != *was => told.push((*i, now[0].2)),
            None => {}
        }
    }
    assert!(told.len() >= 3);
    let told: Vec<usize> = told.into_iter().map(|(i, _)| i).collect();

    // The others restart too, and have what they noted. Each one he told
    // asks him in its next round: he serves the founding record, is an
    // ordinary peer again, and it pulls from him. The first of them can
    // have his note from nobody else, and it's work, as any record a node
    // lacked. One that had the note from another node by then is served the
    // founding record alone, and that is no work.
    for i in others {
        restart(&mut nodes, i, root, &net).await;
    }
    let mut first = true;
    for i in others {
        round(&nodes[i]).await;
        if !told.contains(&i) {
            continue;
        }
        let noted = nodes[i].community_not_carrying(&id).unwrap();
        assert!(noted.is_empty(), "{}: {noted:?}", NAMES[i]);
        assert_eq!(nodes[i].community_diag().not_carrying.returned, 1);
        assert!(
            nodes[i].community_record(&back).unwrap().is_some(),
            "{} asked him and has no note",
            NAMES[i]
        );
        let work = work_noted(&nodes[i], bobs);
        assert!(work == 1 || (work == 0 && !first), "{}: {work}", NAMES[i]);
        first = false;
    }
    // The one he hadn't reached, if any, has it from the others a round on.
    for i in others {
        round(&nodes[i]).await;
    }
    for i in others {
        assert!(
            nodes[i].community_record(&back).unwrap().is_some(),
            "{} lacks his note",
            NAMES[i]
        );
    }
    osp_proto::clock::reset();
}
