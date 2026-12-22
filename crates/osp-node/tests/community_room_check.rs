//! A subscription paused for room down to its founding record, resumed
//! while the peers it kept don't answer: what its check costs the node's
//! other communities (ADR 0047 §4.5, and the amendment of 2026-12-22, part
//! 2, item 8), with real nodes on the simulated network.
//!
//! Kim's node carries Gardeners, with Alice, Bob, Carol and Dave as peers,
//! and Birds, with Erin. Her owner limits Gardeners to nothing: the node
//! pauses it and removes its records, the founding record too. It keeps
//! the four peers. While it's paused, their four machines go off, and her
//! owner gives it Frank's node as a contact, which is off too.
//!
//! The limit is lifted, and the node resumes Gardeners by itself. Its
//! founding record went, so it's checked again: at the head of each round,
//! before any active community is pulled, the node asks its peers for it,
//! one after another, each time waiting for the answer. Birds waits for
//! that. A note Erin publishes reaches Kim's node only once the asks of
//! Gardeners' silent peers are over.
//!
//! Two things are shown. What the node does today: every silent peer of a
//! subscription being checked costs every round one wait, every round
//! again. That loop is the one built before the amendment, and it's the
//! contact scheduler's to replace (part 3): when it does, the waits
//! asserted here go, and this test says so. And what item 8 must not make
//! worse: the four it kept through the pause are let go once they've
//! served nothing for 14 days of the check, as they would be in an active
//! subscription, and stop costing anything. The contact, which never
//! served, stays and still costs its wait.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use osp_node::{
    Config, Node, SimSettings,
    community::Received,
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
const NAMES: [&str; 7] = ["Alice", "Bob", "Carol", "Dave", "Erin", "Kim", "Frank"];
const ERIN: usize = 4;
const KIM: usize = 5;
const FRANK: usize = 6;
/// What a peer that doesn't answer costs in this test. A built node waits
/// 20 seconds.
const WAIT: Duration = Duration::from_secs(1);

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// Starts the node called `name`, new or as it stopped.
async fn spawn(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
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

/// A community founded at `node`, with `jimmy` as a member who posts.
async fn found(node: &Node, name: &str, jimmy: &SecretKey) -> CommunityId {
    let ClientResponse::Community { id } = node
        .handle(ClientRequest::CommunityFixture {
            name: name.into(),
            members: vec![node.identity(), jimmy.public()],
        })
        .await
    else {
        panic!("no community");
    };
    id
}

fn state(node: &Node, community: &CommunityId) -> SubscriptionState {
    node.community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == *community)
        .expect("not subscribed")
        .state
}

/// One round of Kim's node: how long its head took, where subscriptions
/// being checked ask for their founding records, and how many connections
/// for a pull it gave up waiting for.
async fn timed_round(kim: &Node) -> (Duration, u64) {
    let before = kim.community_diag();
    round(kim).await;
    let after = kim.community_diag();
    (
        Duration::from_micros(after.phases.expire.micros - before.phases.expire.micros),
        after.conns.pull.timed_out - before.conns.pull.timed_out,
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn silent_peers_of_a_resumed_subscription_hold_up_the_other_communities() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    osp_node::community::set_network_wait(WAIT);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(173);
    let mut nodes = Vec::new();
    for name in NAMES {
        nodes.push(start(root, &net, name).await);
    }
    let mut ids = Vec::new();
    for node in &nodes {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let jimmy = SecretKey::generate();
    let gardeners = found(&nodes[0], "Gardeners", &jimmy).await;
    let birds = found(&nodes[ERIN], "Birds", &jimmy).await;
    for i in [1, 2, 3, KIM] {
        nodes[i]
            .subscribe_community(&gardeners, Some(ids[0]))
            .await
            .unwrap();
        round(&nodes[i]).await;
    }
    nodes[KIM]
        .subscribe_community(&birds, Some(ids[ERIN]))
        .await
        .unwrap();
    // Kim's owner gives Bob, Carol and Dave as contacts too, and her node
    // pulls until all four have served it.
    for i in [1, 2, 3] {
        let (community, endpoint) = (gardeners, ids[i]);
        ok(
            &nodes[KIM],
            ClientRequest::CommunityContact {
                community,
                endpoint,
            },
        )
        .await;
    }
    let mut rounds = 0;
    while nodes[KIM].community_peers(&gardeners).unwrap().0.len() < 4 {
        rounds += 1;
        assert!(rounds < 20, "Kim's node didn't come to know the four");
        pass(HOUR);
        for i in [1, 2, 3, KIM] {
            round(&nodes[i]).await;
        }
    }
    let first = note_at(&nodes[ERIN], &jimmy, birds, "A wren");
    let (head, gave_up) = timed_round(&nodes[KIM]).await;
    assert!(nodes[KIM].community_record(&first).unwrap().is_some());
    assert!(head < WAIT && gave_up == 0, "{head:?}, {gave_up}");

    // Her owner limits Gardeners to nothing. The node pauses it and
    // removes its records, the founding record too. Its four peers stay.
    nodes[KIM]
        .set_community_limit(&gardeners, Some(0))
        .await
        .unwrap();
    assert_eq!(state(&nodes[KIM], &gardeners), SubscriptionState::Paused);
    assert_eq!(nodes[KIM].community_record_bytes(&gardeners).unwrap().0, 0);
    assert_eq!(nodes[KIM].community_peers(&gardeners).unwrap().0.len(), 4);
    // While it's paused, the four machines go off: nothing sent to them
    // is answered. Nor does Frank's answer, which her owner gives as a
    // contact now.
    for id in ids[..4].iter().chain([&ids[FRANK]]) {
        assert!(net.set_online(*id, false));
    }
    let (erin, kim) = (&nodes[ERIN], &nodes[KIM]);
    let (community, endpoint) = (gardeners, ids[FRANK]);
    ok(
        kim,
        ClientRequest::CommunityContact {
            community,
            endpoint,
        },
    )
    .await;
    pass(2 * DAY);
    let (head, gave_up) = timed_round(kim).await;
    assert!(head < WAIT && gave_up == 0, "paused: {head:?}, {gave_up}");

    // The limit is lifted. The node resumes Gardeners by itself in its
    // next round, and since the founding record went, checks it again.
    kim.set_community_limit(&gardeners, None).await.unwrap();
    round(kim).await;
    assert_eq!(state(kim, &gardeners), SubscriptionState::Checking);
    let (reachable, leads) = kim.community_peers(&gardeners).unwrap();
    assert_eq!((reachable.len(), leads.len()), (4, 1));

    // Erin publishes in Birds. In each round of Kim's node, Birds waits
    // for the asks of Gardeners' five peers, each given up after the wait.
    for n in 0..2 {
        let note = note_at(erin, &jimmy, birds, &format!("A robin, {n}"));
        let (head, gave_up) = timed_round(kim).await;
        assert!(kim.community_record(&note).unwrap().is_some());
        assert_eq!(state(kim, &gardeners), SubscriptionState::Checking);
        assert!(
            head >= 5 * WAIT && gave_up == 5,
            "round {n}: {head:?}, {gave_up}"
        );
    }

    // 14 days of the check on, the four have served nothing since before
    // the pause, whose 2 days didn't count. The round that finds it so
    // asks them a last time and lets them go. (A round on the day before
    // keeps Erin's node, which serves Birds, from going the same way.)
    pass(13 * DAY);
    let (_, gave_up) = timed_round(kim).await;
    assert_eq!(gave_up, 5);
    assert_eq!(kim.community_peers(&gardeners).unwrap().0.len(), 4);
    pass(DAY);
    let (_, gave_up) = timed_round(kim).await;
    assert_eq!(gave_up, 5);
    let (reachable, leads) = kim.community_peers(&gardeners).unwrap();
    assert_eq!((reachable.len(), leads.len()), (0, 1), "the four went");
    // From then on Birds waits for Frank's node alone, every round.
    for n in 0..2 {
        let note = note_at(erin, &jimmy, birds, &format!("A lark, {n}"));
        let (head, gave_up) = timed_round(kim).await;
        assert!(kim.community_record(&note).unwrap().is_some());
        assert_eq!(state(kim, &gardeners), SubscriptionState::Checking);
        assert!(
            head >= WAIT && head < 2 * WAIT && gave_up == 1,
            "later round {n}: {head:?}, {gave_up}"
        );
    }
    osp_proto::clock::reset();
}
