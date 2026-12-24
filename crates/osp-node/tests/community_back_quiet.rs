//! A subscriber back from a pause in a quiet community, when every node
//! puts its introduction off (ADR 0047, amended 2026-12-22, part 2, item
//! 8), with real nodes on the simulated network.
//!
//! Five nodes carry Gardeners and each has the other four as peers. Bob's
//! owner pauses it for 16 days, and he's on nobody's list. On the day he
//! resumes, each of the other four has already taken its 8 introductions
//! of the day, from eight endpoints that came and went. So each puts Bob's
//! off. Nobody publishes anything: the community is quiet.
//!
//! Bob has 4 usable peers, and each has just served him the founding
//! record. No pull of his brings a checked record again until that daily
//! check falls due, 24 hours on, which is when his 24 hours end. An
//! introduction that went only after a pull that served a record would
//! never go again, and a note he publishes would reach nobody.
//!
//! So while he's back, an introduction also goes after a pull that the
//! peer answered with nothing new, within the limits for one peer: an hour
//! apart, 7 a UTC day. Once the UTC day turns and the others take
//! introductions again, the first he pulls from takes him, and his note is
//! held by all four within 3 hours. By the end of his 24 hours each has
//! him on its list again, and he told each once more and no more.
//!
//! Which three peers a round pulls from is drawn at random, so the test
//! asserts only what holds whichever they are.
//!
//! That is today's rule (item 8, rule c). The test runs a second time
//! with the amendment of 2026-12-21's part 2, which replaces it
//! (correction G). There his node's turns don't follow its pulls, so a
//! quiet community needs no exception: it tells the three peers its first
//! round pulled from, and again after 1, 2, 4 and 8 hours, 12 times in
//! the UTC day at most. Each is put off until the day turns. The turn
//! after that is taken, and his note is held by all four within 8 hours
//! of midnight, where today's rule takes 3: the price of waits that grow.
//! A day later every node has him on its list, and his node sends nothing
//! more.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr,
    endpoint::{Connection, presets},
    protocol::{AcceptError, ProtocolHandler, Router},
};
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{self, Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, SecretKey, SignedObject,
    clock::now_ms,
    community::{
        COMMUNITY_ALPN, CommunityRequest, CommunityResponse, FixtureNote, IntroductionOutcome,
    },
    framing::{read_frame, write_frame},
    rpc::{ClientRequest, ClientResponse},
};

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const NAMES: [&str; 5] = ["Alice", "Bob", "Carol", "Dave", "Kim"];
const BOB: usize = 1;
/// How long after the UTC day turns his note may take.
const WATCH_HOURS: usize = 3;
/// And with part 2 of 2026-12-21: his fifth turn is due 8 hours after the
/// fourth, give or take a fifth, and the fourth can't come before 17:00.
const WATCH_HOURS_BY_TURNS: usize = 8;
/// Whether the nodes run the amendment of 2026-12-21's part 2
/// (`SimSettings::reintroduce`).
static REINTRODUCE: AtomicBool = AtomicBool::new(true);

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        reintroduce: REINTRODUCE.load(Ordering::Relaxed),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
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

/// The UTC day `ms` falls in.
fn day_of(ms: i64) -> i64 {
    ms.div_euclid(DAY)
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

/// An endpoint that came, introduced itself, and doesn't carry the
/// community: it answers every request for records with none.
#[derive(Debug, Clone)]
struct Passerby;

impl ProtocolHandler for Passerby {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        while let Ok((mut send, mut recv)) = conn.accept_bi().await {
            let Ok(req) = read_frame::<_, CommunityRequest>(&mut recv).await else {
                break;
            };
            let answer = match req {
                CommunityRequest::Get { .. } => CommunityResponse::Records {
                    records: Vec::new(),
                },
                _ => CommunityResponse::Error {
                    message: "not asked for here".into(),
                },
            };
            let _ = write_frame(&mut send, &answer).await;
            let _ = send.finish();
        }
        Ok(())
    }
}

/// A passer-by's endpoint on `net`, answering until its router is dropped.
async fn passerby(net: &SimNet) -> Router {
    let key = SecretKey::generate();
    let endpoint = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .add_custom_transport(net.link(Link::default()).transport(key.public()))
        .secret_key(key)
        .bind()
        .await
        .unwrap();
    Router::builder(endpoint)
        .accept(COMMUNITY_ALPN, Passerby)
        .spawn()
}

/// The node with `endpoint` introduces itself to `to`: what it was told.
async fn introduce(
    endpoint: &Endpoint,
    to: EndpointId,
    community: CommunityId,
) -> Option<IntroductionOutcome> {
    let addr = EndpointAddr::from_parts(to, [TransportAddr::Custom(simnet::addr(to))]);
    let conn = endpoint.connect(addr, COMMUNITY_ALPN).await.unwrap();
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    write_frame(&mut send, &CommunityRequest::Introduce { community })
        .await
        .unwrap();
    send.finish().unwrap();
    let answer = read_frame(&mut recv).await.unwrap();
    conn.close(0u32.into(), b"done");
    let CommunityResponse::Introduced { outcome } = answer else {
        panic!("{answer:?}");
    };
    outcome
}

#[tokio::test(flavor = "multi_thread")]
async fn a_post_reaches_a_quiet_community_once_the_introductions_are_taken() {
    for reintroduce in [false, true] {
        REINTRODUCE.store(reintroduce, Ordering::Relaxed);
        back_in_a_quiet_community(reintroduce).await;
    }
}

async fn back_in_a_quiet_community(reintroduce: bool) {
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
    assert_eq!(lists(&nodes, &id, bobs), 4);

    // Bob's owner pauses Gardeners for 16 days. Each of the others notes
    // that he isn't carrying it, asks three more times in a week, and lets
    // him go. His own four peers stay.
    ok(&nodes[BOB], ClientRequest::CommunityPause { community: id }).await;
    let paused_at = now_ms();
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
    while now_ms() < paused_at + 16 * DAY {
        pass(6 * HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    assert_eq!(lists(&nodes, &id, bobs), 0, "he's on nobody's list");
    assert_eq!(nodes[BOB].community_peers(&id).unwrap().0.len(), 4);

    // 10:00 UTC on the day he comes back. Eight endpoints introduce
    // themselves to each of the other four, which takes each: its 8 of the
    // day. A ninth is put off.
    pass(DAY - now_ms().rem_euclid(DAY) + 10 * HOUR);
    let today = day_of(now_ms());
    let mut passersby = Vec::new();
    for _ in 0..9 {
        passersby.push(passerby(&net).await);
    }
    for (i, to) in ids.iter().enumerate() {
        if i == BOB {
            continue;
        }
        for (n, from) in passersby.iter().enumerate() {
            let said = introduce(from.endpoint(), *to, id).await;
            let expected = match n {
                8 => IntroductionOutcome::Deferred,
                _ => IntroductionOutcome::Accepted,
            };
            assert_eq!(said, Some(expected), "{} to {}", n, NAMES[i]);
        }
    }
    // Each is tried, answers without the founding record and is dropped,
    // one a round. What they used of the day's 8 stays used.
    let leads = |nodes: &[Node]| {
        (0..nodes.len())
            .filter(|i| *i != BOB)
            .map(|i| nodes[i].community_peers(&id).unwrap().1.len())
            .sum::<usize>()
    };
    let mut rounds = 0;
    while leads(&nodes) > 0 {
        rounds += 1;
        assert!(rounds < 30, "{} leads are left", leads(&nodes));
        others_round(&nodes).await;
    }
    for node in &nodes {
        node.take_community_introductions();
    }

    // Bob's owner resumes Gardeners, and a note is published at his node.
    // His rounds pull from each of his four peers, the founding record
    // first, and introduce him to each. Each puts him off.
    ok(
        &nodes[BOB],
        ClientRequest::CommunityResume { community: id },
    )
    .await;
    let resumed_at = now_ms();
    let back = note_at(&nodes[BOB], &jimmy, id, "Bob is back");
    // What he sent since he resumed: sent, taken or known already, put
    // off.
    let before = nodes[BOB].community_diag().intros_sent;
    let sent = |nodes: &[Node]| {
        let now = nodes[BOB].community_diag().intros_sent;
        (
            now.sent - before.sent,
            now.accepted + now.known - before.accepted - before.known,
            now.deferred - before.deferred,
        )
    };
    // With part 2 of 2026-12-21 the three his first round pulled from
    // are his first turn, and the next is an hour off.
    let first = if reintroduce { 3 } else { 4 };
    let mut rounds = 0;
    while sent(&nodes).0 < first {
        rounds += 1;
        assert!(rounds < 10, "{:?}", sent(&nodes));
        round(&nodes[BOB]).await;
        pass(3 * MINUTE);
    }
    assert_eq!(sent(&nodes), (first, 0, first));
    assert!(
        !nodes[BOB].community_introducing(&id),
        "not for being short of peers: he has 4"
    );
    for _ in 0..2 {
        others_round(&nodes).await;
    }
    assert_eq!(lists(&nodes, &id, bobs), 0, "nobody took him");
    assert_eq!(holders(&nodes, &back), 0, "and nobody has his note");

    // The rest of that UTC day, every node's round each hour. Nobody
    // publishes anything, so no pull of Bob's brings a record. He tells
    // each peer again an hour apart, 7 times in the UTC day at most, and
    // each puts him off again.
    while day_of(now_ms() + HOUR) == today {
        pass(HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    assert_eq!(day_of(now_ms()), today);
    assert_eq!(holders(&nodes, &back), 0, "{:?}", sent(&nodes));
    let (told, taken, put_off) = sent(&nodes);
    assert_eq!((taken, told), (0, put_off));
    if reintroduce {
        // Four turns, within the day's 12.
        let overlooked = nodes[BOB].community_diag().overlooked;
        assert_eq!(overlooked.told, told, "{overlooked:?}");
        assert!((3..=4).contains(&overlooked.turns), "{overlooked:?}");
        assert!(told <= 12, "{overlooked:?}");
    }
    for (i, node) in nodes.iter().enumerate() {
        for (from, by) in node.take_community_introductions() {
            if i != BOB && from == bobs {
                assert_eq!(by.taken + by.known, 0, "{}: {by:?}", NAMES[i]);
                assert!((1..=7).contains(&by.too_many), "{}: {by:?}", NAMES[i]);
            }
        }
    }

    // The UTC day turns, and each node takes introductions again. Still
    // nobody publishes. Bob's next rounds pull from his peers as before,
    // nothing comes, and he tells each one he pulls from. It takes him as
    // a lead, tries him ahead of any other and pulls the note; the others
    // pull it from that one, or from him.
    pass(DAY - now_ms().rem_euclid(DAY) + MINUTE);
    assert!(now_ms() < resumed_at + DAY, "within his 24 hours");
    let mut hours = 0;
    while holders(&nodes, &back) < 4 {
        hours += 1;
        assert!(
            hours
                <= if reintroduce {
                    WATCH_HOURS_BY_TURNS
                } else {
                    WATCH_HOURS
                },
            "{} hold his note {hours} hours into the day; he sent {:?}",
            holders(&nodes, &back),
            sent(&nodes)
        );
        round(&nodes[BOB]).await;
        others_round(&nodes).await;
        others_round(&nodes).await;
        pass(HOUR);
    }
    assert!(lists(&nodes, &id, bobs) >= 1);

    // By the end of his 24 hours each of the four has him on its list
    // again, and he told each once more, no more: one that took him, or
    // knew him by then through another's referral, isn't told again.
    // With part 2 there are no 24 hours: a day after the note got out
    // each has him on its list, through him or another's referral, and
    // those he told since midnight took him or knew him, none twice.
    let until = if reintroduce {
        now_ms() + DAY
    } else {
        resumed_at + DAY
    };
    while now_ms() < until {
        pass(HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    assert_eq!(lists(&nodes, &id, bobs), 4);
    let by_then = sent(&nodes);
    if reintroduce {
        let since = (by_then.0 - put_off, by_then.1);
        assert!(
            (1..=4).contains(&since.0) && since.0 == since.1,
            "{by_then:?}"
        );
        let of = nodes[BOB].community_counted_by(&id).unwrap();
        assert!(of.judged && !of.overlooked, "{of:?}");
    } else {
        assert_eq!((by_then.0, by_then.1), (put_off + 4, 4), "{by_then:?}");
    }
    for (i, node) in nodes.iter().enumerate() {
        for (from, by) in node.take_community_introductions() {
            if i != BOB && from == bobs {
                let taken = by.taken + by.known;
                assert!(
                    taken == 1 || (reintroduce && taken == 0),
                    "{}: {by:?}",
                    NAMES[i]
                );
                assert_eq!(by.too_many, 0, "{}: {by:?}", NAMES[i]);
            }
        }
    }

    // Once his 24 hours end he tells nobody, through the day after. Nor
    // does a node that is counted again.
    for _ in 0..26 {
        pass(HOUR);
        for node in &nodes {
            round(node).await;
        }
    }
    assert_eq!(sent(&nodes), by_then);
    drop(passersby);
    osp_proto::clock::reset();
}
