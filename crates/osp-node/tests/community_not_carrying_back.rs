//! A peer that pauses a community for a while and comes back (ADR 0047,
//! amended 2026-12-22, part 2), with real nodes on the simulated network.
//!
//! Bob's node served Kim's a note it lacked, and was credited for that day.
//! Then he's away three times: his owner pauses Gardeners for 2 days, his
//! node pauses it for room, and his owner pauses it for 6 days. Each time
//! Kim's node notes at his daily check that he isn't carrying it, and he's
//! an ordinary peer again at the next recheck once he's back: the second,
//! the first and the third. Her node is restarted after each answer, and
//! has what it noted. What it knows of his work is as it was all through:
//! none of those asks credits anything, and the next note he serves does.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDecision, Received, StandingEvent},
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    clock::now_ms,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse, SubscriptionState},
    work::day_of,
};

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const MB: u64 = 1 << 20;

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// Starts the node called `name`, new or as it stopped.
async fn spawn(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_community_decisions: true,
        record_standing_events: true,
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

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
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
fn note_at(node: &Node, by: &SecretKey, community: CommunityId, text: &str) {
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
}

fn state(node: &Node, community: &CommunityId) -> SubscriptionState {
    node.community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == *community)
        .expect("not subscribed")
        .state
}

/// How many times `kim`'s node pulled from `peer`, or asked it for the
/// founding record, since the last look.
fn pulls(kim: &Node, peer: EndpointId) -> usize {
    kim.take_community_decisions()
        .iter()
        .filter(|d| matches!(d, CommunityDecision::Pulled { peer: p, .. } if *p == peer))
        .count()
}

/// The work `kim`'s node noted from `endpoint` since the last look.
fn work_noted(kim: &Node, endpoint: EndpointId) -> usize {
    kim.take_standing_events()
        .iter()
        .filter(|e| {
            matches!(&e.event, StandingEvent::WorkNoted { endpoint: from, .. } if *from == endpoint)
        })
        .count()
}

/// How Bob's node stops carrying Gardeners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pause {
    ByOwner,
    ForRoom,
}

impl Pause {
    async fn begins(self, bob: &Node, id: CommunityId) {
        match self {
            Self::ByOwner => ok(bob, ClientRequest::CommunityPause { community: id }).await,
            Self::ForRoom => {
                let (_, essential) = bob.community_record_bytes(&id).unwrap();
                bob.set_community_quota(essential - 1).await.unwrap();
            }
        }
        assert_eq!(state(bob, &id), SubscriptionState::Paused, "{self:?}");
    }

    async fn ends(self, bob: &Node, id: CommunityId) {
        match self {
            Self::ByOwner => ok(bob, ClientRequest::CommunityResume { community: id }).await,
            // His node resumes it by itself, and gets its records again.
            Self::ForRoom => {
                bob.set_community_quota(100 * MB).await.unwrap();
                for _ in 0..3 {
                    round(bob).await;
                }
            }
        }
        assert_eq!(state(bob, &id), SubscriptionState::Active, "{self:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_back_from_a_pause_is_an_ordinary_peer_at_the_next_recheck() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(113);
    let alice = start(root, &net, "Alice").await;
    let bob = start(root, &net, "Bob").await;
    let mut kim = start(root, &net, "Kim").await;
    let (alices, bobs) = (media(&alice).await, media(&bob).await);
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
    for node in [&bob, &kim] {
        node.subscribe_community(&id, Some(alices)).await.unwrap();
        round(node).await;
    }
    ok(
        &kim,
        ClientRequest::CommunityContact {
            community: id,
            endpoint: bobs,
        },
    )
    .await;

    // Only Bob's node has Jimmy's note: Kim's gets it from there, and
    // credits Bob for the day.
    note_at(&bob, &jimmy, id, "The beans are up");
    let first_day = day_of(now_ms());
    round(&kim).await;
    let work = |kim: &Node| {
        (
            kim.community_work_rows(&id, &bob.identity()).unwrap(),
            kim.community_partners(&id).unwrap().contains(&bobs),
            kim.community_standing_now(&id, &bob.identity()).unwrap(),
        )
    };
    let known = work(&kim);
    assert_eq!((&known.0[..], known.1), (&[(first_day, 1)][..], true));
    assert_eq!(work_noted(&kim, bobs), 1);
    pulls(&kim, bobs);

    let mut returned = 0;
    for (pause, away, found_at) in [
        (Pause::ByOwner, 2 * DAY, 2),
        (Pause::ForRoom, 18 * HOUR, 1),
        (Pause::ByOwner, 6 * DAY, 3),
    ] {
        let when = format!("{pause:?}, {} h", away / HOUR);
        // He stops half a day after his last checked record. Kim's node
        // pulls 4 times a day.
        pass(12 * HOUR);
        pause.begins(&bob, id).await;
        let back_at = now_ms() + away;
        let mut back = false;
        let mut asked = 0;
        let mut rounds = 0;
        // The answers he gave to the question alone: the sign, then the
        // rechecks up to the one that finds him.
        while asked < 1 + found_at {
            rounds += 1;
            assert!(rounds < 50, "{when}: not found");
            pass(6 * HOUR + MINUTE);
            if !back && now_ms() >= back_at {
                pause.ends(&bob, id).await;
                back = true;
            }
            let noted = kim.community_not_carrying(&id).unwrap();
            round(&kim).await;
            let now = kim.community_not_carrying(&id).unwrap();
            let pulled = pulls(&kim, bobs);
            assert!(pulled <= 1, "{when}");
            // Pulled from as before, up to his daily check.
            if noted.is_empty() && now.is_empty() {
                continue;
            }
            assert_eq!(pulled == 1, noted != now, "{when}: {noted:?} {now:?}");
            if noted == now {
                continue;
            }
            asked += 1;
            if asked <= found_at {
                assert_eq!(now, [(bobs, asked - 1, now[0].2)], "{when}");
                assert!(!back, "{when}: he was back, and wasn't found");
            } else {
                assert!(back && now.is_empty(), "{when}: {now:?}");
                returned += 1;
            }
            // None of it is work, and what's known of his stays.
            assert_eq!(work_noted(&kim, bobs), 0, "{when}");
            assert_eq!(work(&kim), known, "{when}");
            assert!(kim.community_peers(&id).unwrap().0.contains(&bobs));
            let n = kim.community_diag().not_carrying;
            // Kim's node restarts, and has what it noted.
            kim.shutdown().await.unwrap();
            kim = spawn(root, &net, "Kim").await;
            assert_eq!(kim.community_not_carrying(&id).unwrap(), now, "{when}");
            assert_eq!((n.left, n.leads), (0, 0), "{when}");
            assert_eq!(n.returned, u64::from(now.is_empty()), "{when}");
        }
        // An ordinary peer: pulled from in the next round, and no more asked
        // for the founding record alone.
        round(&kim).await;
        assert_eq!(pulls(&kim, bobs), 1, "{when}");
        assert!(kim.community_not_carrying(&id).unwrap().is_empty());
    }
    assert_eq!(returned, 3);

    // The next note he serves is work as any peer's is.
    note_at(&bob, &jimmy, id, "The squash is in");
    let last_day = day_of(now_ms());
    round(&kim).await;
    assert_eq!(work_noted(&kim, bobs), 1);
    assert_eq!(
        kim.community_work_rows(&id, &bob.identity()).unwrap(),
        [(first_day, 1), (last_day, 1)]
    );
    osp_proto::clock::reset();
}
