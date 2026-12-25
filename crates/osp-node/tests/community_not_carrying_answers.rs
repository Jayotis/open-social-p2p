//! What a peer's answer to the daily check says, and what it doesn't (ADR
//! 0047, amended 2026-12-22, part 2), on the simulated network.
//!
//! Kim's node pulls Gardeners from Bob and Carol. Once Bob's last checked
//! record is a day old it asks him first for the founding record. Bob here
//! is an endpoint that answers as the test tells it and notes all it's
//! asked, so each kind of answer is one Kim's node really got:
//!
//! - no connection, no answer in time, an answer cut off before its end, an
//!   error, a busy answer and a founding record that fails its checks are
//!   none of them the sign that he doesn't carry the community;
//! - an answer that ends without the founding record is.
//!
//! From that sign nothing reaches him but the same question again: 1 day
//! later, 2 days after the first that counted and 4 after the second. The
//! answers that aren't the sign don't count there either.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr,
    endpoint::{Connection, presets},
    protocol::{AcceptError, ProtocolHandler, Router},
};
use osp_node::{
    Config, Node, SimSettings,
    simnet::{self, Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    clock::now_ms,
    community::{
        COMMUNITY_ALPN, CommunityRequest, CommunityResponse, FixtureFounding, FixtureNote,
        IntroductionOutcome,
    },
    framing::{read_frame, write_frame},
    rpc::{ClientRequest, ClientResponse},
};
use tokio::io::AsyncWriteExt;

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// How an endpoint of the test answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Says {
    /// As a node that carries the community: its founding record.
    Record,
    /// As one that doesn't: an answer that ends, with nothing in it.
    Nothing,
    /// An answer that ends, with a record that isn't the founding one.
    Another,
    /// Busy.
    Busy,
    /// An error that isn't busy.
    Error,
    /// Half of the answer with the founding record, then the stream ends.
    CutOff,
    /// No answer.
    Silent,
    /// The founding record, its signature altered.
    Bad,
}

/// An endpoint that answers as it's told and notes what it's asked.
#[derive(Debug, Clone)]
struct Scripted {
    says: Arc<Mutex<Says>>,
    asked: Arc<Mutex<Vec<CommunityRequest>>>,
    founding: SignedObject,
    bad: SignedObject,
    note: SignedObject,
}

impl Scripted {
    fn answer(&self, says: Says, req: &CommunityRequest) -> CommunityResponse {
        let error = |message: &str| CommunityResponse::Error {
            message: message.into(),
        };
        match (says, req) {
            // The words a node answers with when it's busy.
            (Says::Busy, _) => error("this node is busy; try again later"),
            (Says::Error, _) => error("something went wrong here"),
            (_, CommunityRequest::Get { ids, .. }) => {
                let founding = ids.contains(&self.founding.id());
                let record = match says {
                    Says::Record | Says::CutOff if founding => Some(&self.founding),
                    Says::Bad if founding => Some(&self.bad),
                    Says::Another => Some(&self.note),
                    _ => None,
                };
                CommunityResponse::Records {
                    records: record.into_iter().cloned().collect(),
                    beside: Vec::new(),
                }
            }
            (_, CommunityRequest::Ids { .. }) => CommunityResponse::Ids {
                epoch: "one".into(),
                records: Vec::new(),
                more: false,
            },
            (_, CommunityRequest::Peers { .. }) => CommunityResponse::Peers { peers: Vec::new() },
            (_, CommunityRequest::Introduce { .. }) => CommunityResponse::Introduced {
                outcome: Some(IntroductionOutcome::Accepted),
            },
            (_, CommunityRequest::Have { .. }) => CommunityResponse::Have { blobs: Vec::new() },
            (_, CommunityRequest::Announce { .. }) => CommunityResponse::Announced,
            _ => error("not asked for here"),
        }
    }

    fn say(&self, says: Says) {
        *self.says.lock().unwrap() = says;
    }

    /// What it was asked since the last look, by name.
    fn asked(&self) -> Vec<&'static str> {
        let founding = [self.founding.id()];
        std::mem::take(&mut *self.asked.lock().unwrap())
            .iter()
            .map(|req| match req {
                CommunityRequest::Get { ids, .. } if ids[..] == founding => "founding",
                CommunityRequest::Get { .. } => "get",
                CommunityRequest::Ids { .. } => "ids",
                CommunityRequest::Peers { .. } => "peers",
                CommunityRequest::Introduce { .. } => "introduce",
                CommunityRequest::Have { .. } => "have",
                CommunityRequest::Announce { .. } => "announce",
                _ => "another",
            })
            .collect()
    }
}

impl ProtocolHandler for Scripted {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        while let Ok((mut send, mut recv)) = conn.accept_bi().await {
            let Ok(req) = read_frame::<_, CommunityRequest>(&mut recv).await else {
                break;
            };
            let says = *self.says.lock().unwrap();
            let answer = self.answer(says, &req);
            self.asked.lock().unwrap().push(req);
            match says {
                Says::Silent => {
                    conn.closed().await;
                }
                Says::CutOff => {
                    let whole = serde_json::to_vec(&answer).unwrap();
                    let _ = send.write_u32(whole.len() as u32).await;
                    let _ = send.write_all(&whole[..whole.len() / 2]).await;
                }
                _ => {
                    let _ = write_frame(&mut send, &answer).await;
                }
            }
            let _ = send.finish();
        }
        Ok(())
    }
}

/// An endpoint of `net` with `key`.
async fn endpoint(net: &SimNet, key: &SecretKey) -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .add_custom_transport(net.link(Link::default()).transport(key.public()))
        .secret_key(key.clone())
        .bind()
        .await
        .unwrap()
}

/// The peer with `endpoint` introduces itself to `kim`: what her node said.
async fn introduce(
    endpoint: &Endpoint,
    kim: EndpointId,
    community: CommunityId,
) -> Option<IntroductionOutcome> {
    let addr = EndpointAddr::from_parts(kim, [TransportAddr::Custom(simnet::addr(kim))]);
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

fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(now_ms() as u64),
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

/// `obj` with another signature: the same record by its ID, which is of
/// what's signed, but one that fails its checks.
fn altered(obj: &SignedObject, other: &SignedObject) -> SignedObject {
    let mut json = serde_json::to_value(obj).unwrap();
    json["sig"] = serde_json::to_value(other).unwrap()["sig"].clone();
    let bad: SignedObject = serde_json::from_value(json).unwrap();
    assert_eq!(bad.id(), obj.id());
    assert!(bad.verify().is_err());
    bad
}

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

/// Moves the clock to `ms`.
fn to(ms: i64) {
    let by = ms - now_ms();
    assert!(by >= 0, "the clock is past it already by {} ms", -by);
    osp_proto::clock::advance(Duration::from_millis(by as u64));
}

/// Whether `ms` is `after` now, give or take the test's own time.
fn about(ms: i64, after: i64) -> bool {
    (now_ms() + after - ms).abs() < MINUTE
}

/// `kim` posts a note with a file no other file shares: her node announces
/// it to her peers at the end of its next round.
async fn post(kim: &Node, id: &CommunityId, root: &Path, name: &str) {
    let path = root.join(name);
    std::fs::write(&path, name.repeat(1000)).unwrap();
    let file = kim.import_community_file(id, &path).await.unwrap();
    kim.post_community_note(id, name, vec![file]).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_answer_that_ends_without_the_founding_record_is_the_sign() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(107);
    let kim = start(root, &net, "Kim").await;
    let kims = kim.media_addr().await.unwrap().id;

    let alice = SecretKey::generate();
    let founding = sign(
        &alice,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice.public(), kim.identity()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    );
    let gardeners = CommunityId::of_founding(founding.id());
    let note = sign(
        &alice,
        Some(gardeners),
        CommunityBody::FixtureNote(FixtureNote {
            content: "Not what was asked for".into(),
            media: Vec::new(),
        }),
    );
    let scripted = || Scripted {
        says: Arc::new(Mutex::new(Says::Record)),
        asked: Arc::default(),
        founding: founding.clone(),
        bad: altered(&founding, &note),
        note: note.clone(),
    };
    let (bob, carol) = (scripted(), scripted());
    let (bobs, carols) = (SecretKey::generate(), SecretKey::generate());
    let bobs_endpoint = endpoint(&net, &bobs).await;
    let _served: Vec<Router> = [
        (bobs_endpoint.clone(), &bob),
        (endpoint(&net, &carols).await, &carol),
    ]
    .into_iter()
    .map(|(ep, peer)| {
        Router::builder(ep)
            .accept(COMMUNITY_ALPN, peer.clone())
            .spawn()
    })
    .collect();
    let (bobs, carols) = (bobs.public(), carols.public());

    // Kim subscribes through Carol, so Bob has no work noted, and nothing
    // but what this test is about has Kim's node ask him anything.
    kim.subscribe_community(&gardeners, Some(carols))
        .await
        .unwrap();
    let added = kim
        .handle(ClientRequest::CommunityContact {
            community: gardeners,
            endpoint: bobs,
        })
        .await;
    assert!(matches!(added, ClientResponse::Ok), "{added:?}");
    let round = || async {
        kim.pull_communities().await.unwrap();
        // Carol carries the community all through, and is asked all through.
        let carols_were = carol.asked();
        assert!(!carols_were.is_empty(), "Carol wasn't pulled from");
        (bob.asked(), carols_were)
    };
    let reachable = || kim.community_peers(&gardeners).unwrap().0;
    let noted = || kim.community_not_carrying(&gardeners).unwrap();
    let count = || kim.community_diag().not_carrying;
    round().await;
    post(&kim, &gardeners, root, "tomatoes").await;
    let (bobs_were, carols_were) = round().await;
    assert_eq!(reachable().len(), 2);
    for (who, asked) in [("Bob", &bobs_were), ("Carol", &carols_were)] {
        assert!(asked.contains(&"ids"), "{who} is pulled from: {asked:?}");
        assert!(asked.contains(&"announce"), "{who} is told: {asked:?}");
    }

    // A day at a time, the answers that aren't the sign. Bob stays on the
    // list, and isn't noted as not carrying the community.
    for says in [
        None,
        Some(Says::Silent),
        Some(Says::CutOff),
        Some(Says::Error),
        Some(Says::Busy),
        Some(Says::Bad),
    ] {
        osp_proto::clock::advance(Duration::from_millis((DAY + MINUTE) as u64));
        // None: he's out of reach.
        net.set_online(bobs, says.is_some());
        if let Some(says) = says {
            bob.say(says);
        }
        let (asked, _) = round().await;
        match says {
            None => assert_eq!(asked, [""; 0]),
            // Bad data: noted as such, and he's pulled from, as before.
            Some(Says::Bad) => {
                assert_eq!(asked[0], "founding", "{asked:?}");
                assert!(asked[1..].contains(&"ids"), "{asked:?}");
            }
            Some(_) => assert_eq!(asked, ["founding"], "{says:?}"),
        }
        assert!(noted().is_empty(), "{says:?} isn't the sign");
        assert!(reachable().contains(&bobs), "{says:?}");
        // He isn't asked again for an hour, or while his busy wait lasts.
        if says != Some(Says::Bad) {
            let (asked, _) = round().await;
            assert_eq!(asked, [""; 0], "{says:?}: asked again at once");
        }
    }
    assert_eq!(count(), Default::default());
    bob.say(Says::Record);
    let (asked, _) = round().await;
    assert_eq!(asked[0], "founding", "{asked:?}");
    let (asked, _) = round().await;
    assert!(!asked.contains(&"founding"), "renewed: {asked:?}");

    // An answer that ends without the record is the sign. The pull ends
    // there, and nothing reaches Bob for a day, though Kim's node goes on
    // pulling and has a file to tell of.
    osp_proto::clock::advance(Duration::from_millis((DAY + MINUTE) as u64));
    bob.say(Says::Nothing);
    let (asked, _) = round().await;
    assert_eq!(asked, ["founding"]);
    let due = noted()[0].2;
    assert_eq!(noted(), [(bobs, 0, due)]);
    assert!(about(due, DAY));
    assert!(reachable().contains(&bobs), "still on the list");
    post(&kim, &gardeners, root, "beans").await;
    let (asked, carols_were) = round().await;
    assert_eq!(asked, [""; 0]);
    assert!(carols_were.contains(&"announce"), "{carols_were:?}");
    for at in [due - 12 * HOUR, due - MINUTE] {
        to(at);
        assert_eq!(round().await.0, [""; 0]);
    }

    // The first recheck. What isn't the sign doesn't count: the date stays,
    // he's asked again after his busy wait or an hour, 3 times a day.
    let midnight = (due / DAY + 1) * DAY;
    let next_midnight = midnight + DAY;
    for (at, says) in [
        (due, Some(Says::Busy)),
        (due + 5 * MINUTE, Some(Says::Silent)),
        (due + HOUR + 6 * MINUTE, Some(Says::CutOff)),
        (midnight, Some(Says::Bad)),
        (midnight + HOUR + MINUTE, Some(Says::Error)),
        (midnight + 2 * HOUR + 2 * MINUTE, None),
    ] {
        to(at);
        net.set_online(bobs, says.is_some());
        if let Some(says) = says {
            bob.say(says);
        }
        let (asked, _) = round().await;
        let want: &[&str] = if says.is_some() { &["founding"] } else { &[] };
        assert_eq!(asked, want, "{says:?}: asked for that record alone");
        assert_eq!(noted(), [(bobs, 0, due)], "{says:?} doesn't count");
        // Not again at once, though a node that would answer is there.
        net.set_online(bobs, true);
        bob.say(Says::Record);
        assert_eq!(round().await.0, [""; 0], "{says:?}: asked again at once");
        if at == due + HOUR + 6 * MINUTE || says.is_none() {
            // The day's 3 are spent.
            to(at + 2 * HOUR);
            assert_eq!(round().await.0, [""; 0], "a fourth in a day");
        }
    }
    let n = count();
    assert_eq!((n.signs, n.rechecks, n.counted), (1, 6, 0));

    // The one that brings the sign counts, days late, and the second is due
    // 2 days from it. An answer with some other record is the sign too.
    to(next_midnight);
    bob.say(Says::Nothing);
    assert_eq!(round().await.0, ["founding"]);
    let second = noted()[0].2;
    assert_eq!(noted(), [(bobs, 1, second)]);
    assert!(about(second, 2 * DAY));
    bob.say(Says::Another);
    to(second - MINUTE);
    assert_eq!(round().await.0, [""; 0]);
    to(second);
    assert_eq!(round().await.0, ["founding"]);
    let third = noted()[0].2;
    assert_eq!(noted(), [(bobs, 2, third)]);
    assert!(about(third, 4 * DAY));

    // The third brings the record: an ordinary peer from that moment, pulled
    // from in the same round and told of files again.
    bob.say(Says::Record);
    to(third - MINUTE);
    assert_eq!(round().await.0, [""; 0]);
    post(&kim, &gardeners, root, "squash").await;
    // Announced to Carol alone just before, so Bob hears of the next.
    assert_eq!(round().await.0, [""; 0]);
    to(third);
    let (asked, _) = round().await;
    assert_eq!(asked[0], "founding", "{asked:?}");
    assert!(asked.contains(&"ids"), "{asked:?}");
    assert!(noted().is_empty());
    post(&kim, &gardeners, root, "peas").await;
    let (asked, _) = round().await;
    assert!(asked.contains(&"announce"), "{asked:?}");
    let n = count();
    assert_eq!((n.signs, n.rechecks, n.counted, n.returned), (1, 9, 2, 1));

    // He stops for good: the sign, then exactly 3 more asks, 1, 3 and 7 days
    // after it, whenever else Kim's node pulls. He leaves on the third.
    osp_proto::clock::advance(Duration::from_millis((DAY + MINUTE) as u64));
    bob.say(Says::Nothing);
    assert_eq!(round().await.0, ["founding"]);
    let sign_ms = now_ms();
    let mut asks = Vec::new();
    while now_ms() < sign_ms + 10 * DAY {
        osp_proto::clock::advance(Duration::from_millis((3 * HOUR + MINUTE) as u64));
        let (asked, _) = round().await;
        if !asked.is_empty() {
            assert_eq!(asked, ["founding"]);
            asks.push(now_ms() - sign_ms);
        }
        assert_eq!(reachable().contains(&bobs), asks.len() < 3);
    }
    // Each at the first round once it's due, so up to 3 hours after.
    assert_eq!(asks.len(), 3, "{asks:?}");
    let (first, second, third) = (asks[0], asks[1], asks[2]);
    let within = |ms: i64, due: i64| (due..due + 4 * HOUR).contains(&ms);
    assert!(within(first, DAY), "{asks:?}");
    assert!(within(second, first + 2 * DAY - MINUTE), "{asks:?}");
    assert!(within(third, second + 4 * DAY - MINUTE), "{asks:?}");
    let n = count();
    assert_eq!((n.signs, n.counted, n.left, n.leads), (2, 5, 1, 0));
    assert_eq!(reachable(), [carols]);

    // He isn't shut out: he introduces himself, and is tried as a lead. One
    // that answers without the record is dropped at once and not taken
    // again that day. The next day he is.
    to((now_ms() / DAY + 1) * DAY + HOUR);
    let leads = || kim.community_peers(&gardeners).unwrap().1;
    let accepted = Some(IntroductionOutcome::Accepted);
    assert_eq!(
        introduce(&bobs_endpoint, kims, gardeners).await,
        accepted,
        "a referral or an introduction can bring him back"
    );
    assert_eq!(leads(), [bobs]);
    assert_eq!(round().await.0, ["founding"]);
    assert!(leads().is_empty(), "dropped at his first try");
    assert_eq!(count().leads, 1);
    bob.say(Says::Record);
    assert_eq!(
        introduce(&bobs_endpoint, kims, gardeners).await,
        Some(IntroductionOutcome::Deferred),
        "not the same day"
    );
    assert_eq!(round().await.0, [""; 0]);
    to((now_ms() / DAY + 1) * DAY);
    assert_eq!(introduce(&bobs_endpoint, kims, gardeners).await, accepted);
    let (asked, _) = round().await;
    assert_eq!(asked[0], "founding", "{asked:?}");
    assert!(reachable().contains(&bobs));

    // The 14 days bound a peer not carrying the community that then stops
    // answering: they run from its last checked record.
    let served = now_ms();
    osp_proto::clock::advance(Duration::from_millis((DAY + MINUTE) as u64));
    bob.say(Says::Nothing);
    assert_eq!(round().await.0, ["founding"]);
    let due = noted()[0].2;
    net.set_online(bobs, false);
    for at in [due, served + 14 * DAY - HOUR] {
        to(at);
        round().await;
        assert_eq!(noted(), [(bobs, 0, due)], "it waits for an answer");
    }
    to(served + 14 * DAY + MINUTE);
    round().await;
    assert!(noted().is_empty());
    assert_eq!(reachable(), [carols]);
    let n = count();
    assert_eq!((n.signs, n.left), (3, 1), "forgotten, not counted out");
    osp_proto::clock::reset();
}
