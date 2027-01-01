//! When a node that is short of peers introduces itself (ADR 0047 §4.2,
//! as amended 2026-12-07 and 2026-12-22, part 2, item 8), with real nodes
//! on the simulated network.
//!
//! Kim's node is new in Gardeners and has one peer, Alice's node, which
//! has taken its 8 introductions of the day and puts hers off. Kim's node
//! is short of peers, so it goes on introducing itself, an hour apart. But
//! only after a pull that served it a checked record: a pull that brought
//! nothing new is followed by no introduction. That exception is for a
//! node back from a pause alone, for its 24 hours
//! (`community_back_quiet.rs`), and this test keeps it there.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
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

const HOUR: i64 = 60 * 60 * 1000;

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
                    beside: Vec::new(),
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
async fn a_node_short_of_peers_introduces_itself_only_after_a_pull_that_served() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(181);
    let alice = start(root, &net, "Alice").await;
    let kim = start(root, &net, "Kim").await;
    let alices = alice.media_addr().await.unwrap().id;
    let kims = kim.media_addr().await.unwrap().id;
    let jimmy = SecretKey::generate();
    let ClientResponse::Community { id } = alice
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alice.identity(), jimmy.public()],
        })
        .await
    else {
        panic!("no community");
    };
    // Eight endpoints introduce themselves to Alice's node, which takes
    // each: its 8 of the day. A ninth is put off.
    let mut passersby = Vec::new();
    for n in 0..9 {
        let from = passerby(&net).await;
        let said = introduce(from.endpoint(), alices, id).await;
        let expected = match n {
            8 => IntroductionOutcome::Deferred,
            _ => IntroductionOutcome::Accepted,
        };
        assert_eq!(said, Some(expected), "{n}");
        passersby.push(from);
    }
    alice.take_community_introductions();

    // Kim's node subscribes with Alice's as its contact, and its first
    // round brings a note. It's short of peers, so it introduces itself,
    // and is put off.
    kim.subscribe_community(&id, Some(alices)).await.unwrap();
    let first = note_at(&alice, &jimmy, id, "A rose");
    let sent = |kim: &Node| {
        let s = kim.community_diag().intros_sent;
        (s.sent, s.deferred)
    };
    round(&kim).await;
    assert!(kim.community_record(&first).unwrap().is_some());
    assert_eq!(sent(&kim), (1, 1));
    assert!(kim.community_introducing(&id), "it has one peer");

    // Six hours, a round each hour, and nothing is published. Each pull is
    // answered with nothing new. Kim's node is still short of peers, and
    // an hour has passed each time, but it says nothing.
    for hour in 1..=6 {
        pass(HOUR);
        round(&kim).await;
        assert_eq!(sent(&kim), (1, 1), "hour {hour}");
    }
    assert!(kim.community_introducing(&id));

    // A second note. The pull that brings it is followed by the next
    // introduction, put off as well.
    let second = note_at(&alice, &jimmy, id, "A tulip");
    pass(HOUR);
    round(&kim).await;
    assert!(kim.community_record(&second).unwrap().is_some());
    assert_eq!(sent(&kim), (2, 2));
    let from_kim: Vec<_> = alice
        .take_community_introductions()
        .into_iter()
        .filter(|(from, _)| *from == kims)
        .collect();
    assert_eq!(from_kim.len(), 1);
    assert_eq!(
        (from_kim[0].1.too_many, from_kim[0].1.taken),
        (2, 0),
        "{from_kim:?}"
    );
    drop(passersby);
    osp_proto::clock::reset();
}
