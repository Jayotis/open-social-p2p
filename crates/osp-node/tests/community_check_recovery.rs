//! A check after a pause for room (ADR 0047, amended 2026-12-22, part 3,
//! item 9), with real nodes on the simulated network.
//!
//! Kim's node carries Gardeners, which it reaches through thirteen peers,
//! and Birds, Bees and Trees, which Erin's node serves. A twin of it
//! carries the same three and nothing else. Kim's owner limits Gardeners
//! to nothing: the node pauses it and removes its records, the founding
//! record too, and keeps its peers. While it's paused twelve of them go
//! off, and her owner adds a contact that is off as well.
//!
//! The limit is lifted and the node resumes Gardeners by itself. Its
//! founding record went, so it's checked again, with the peers it kept.
//! Before, the node asked every one of them at the head of each pull
//! round, every round, one wait after another, before any community was
//! pulled. Now they're asked by the checks' own scheduler:
//!
//! - the pull rounds of Kim's node take what the twin's take, while the
//!   peers are being asked;
//! - each silent peer is asked once at first, and then no sooner than an
//!   hour after its last ask;
//! - a peer that answers without the record is noted as not carrying the
//!   community, and isn't asked again by the check until its recheck is
//!   due a day later;
//! - a lead that doesn't answer uses a try, a day apart, and is gone
//!   after its third;
//! - the reachable peers go after 14 quiet days of the check, and then,
//!   with nobody left to ask, the owner is told so and offered to add a
//!   contact;
//! - the subscription is active again at the first record served.
//!
//! This file moves the test clock, so it holds one test.

use std::time::{Duration, Instant};

use iroh::EndpointId;
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, SecretKey,
    clock::now_ms,
    rpc::{
        CatchUp, CheckEnd, ClientRequest, ContactAnswer, SubscriptionCondition, SubscriptionState,
    },
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{
    Founding, asked_one_at_a_time, asks_for, cancel, check, found, note_at, ok, stand_ins, start,
    subscription,
};

/// What an ask that isn't answered costs in this test. A built node waits
/// 10 seconds.
const WAIT: Duration = Duration::from_millis(300);
const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// Peers that served Gardeners and go off while it's paused.
const SILENT: usize = 12;
/// One that stays on, and answers without the community once it's back.
const REFUSES: usize = 12;
/// The contact added during the pause, which is off: a lead.
const LEAD: usize = 13;

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

async fn timed_round(node: &Node) -> Duration {
    let began = Instant::now();
    node.pull_communities().await.unwrap();
    began.elapsed()
}

async fn contact(node: &Node, community: CommunityId, endpoint: EndpointId) {
    ok(
        node,
        ClientRequest::CommunityContact {
            community,
            endpoint,
        },
    )
    .await;
}

/// How many times `node`'s check of `community` asked `peer`.
fn times(node: &Node, community: &CommunityId, peer: EndpointId) -> usize {
    asks_for(node, community)
        .iter()
        .filter(|a| a.to == peer)
        .count()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_after_a_pause_for_room_asks_its_peers_apart_from_the_rounds() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    osp_node::community::set_network_wait(WAIT);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(367);
    let alice = start(root, &net, "Alice").await;
    let erin = start(root, &net, "Erin").await;
    let kim = start(root, &net, "Kim").await;
    let twin = start(root, &net, "Twin").await;
    let (alices, erins) = (
        alice.media_addr().await.unwrap().id,
        erin.media_addr().await.unwrap().id,
    );
    let jimmy = SecretKey::generate();
    let mut carried = Vec::new();
    for name in ["Birds", "Bees", "Trees"] {
        let id = found(&erin, name, &[jimmy.public()]).await;
        for node in [&kim, &twin] {
            node.subscribe_community(&id, Some(erins)).await.unwrap();
        }
        carried.push(id);
    }
    for node in [&kim, &twin] {
        node.set_community_quota(256 << 20).await.unwrap();
    }
    let gardeners = found(&alice, "Gardeners", &[jimmy.public()]).await;
    let peers = stand_ins(&net, alices, 14).await;
    let p = |n: usize| peers[n].id();
    // Kim's node subscribes through the first, her owner gives twelve more
    // as contacts, and it pulls until all thirteen have served it.
    kim.subscribe_community(&gardeners, Some(p(0)))
        .await
        .unwrap();
    for n in 1..=REFUSES {
        contact(&kim, gardeners, p(n)).await;
    }
    let mut rounds = 0;
    while kim.community_peers(&gardeners).unwrap().0.len() <= REFUSES {
        rounds += 1;
        assert!(rounds < 48, "Kim's node didn't come to know the thirteen");
        pass(HOUR);
        kim.pull_communities().await.unwrap();
        twin.pull_communities().await.unwrap();
    }
    assert!(
        kim.check_asks()
            .iter()
            .all(|a| a.community != gardeners || a.to == p(0))
    );

    // Her owner limits Gardeners to nothing. The node pauses it and
    // removes its records, the founding record too. Its peers stay.
    kim.set_community_limit(&gardeners, Some(0)).await.unwrap();
    assert_eq!(
        subscription(&kim, &gardeners).unwrap().state,
        SubscriptionState::Paused
    );
    assert_eq!(kim.community_record_bytes(&gardeners).unwrap().0, 0);
    assert_eq!(kim.community_peers(&gardeners).unwrap().0.len(), 13);
    // While it's paused twelve of them go off, and the contact her owner
    // adds is off too. The thirteenth stops carrying the community.
    for n in (0..SILENT).chain([LEAD]) {
        assert!(net.set_online(p(n), false));
    }
    peers[REFUSES].answer_founding(Founding::Without);
    contact(&kim, gardeners, p(LEAD)).await;
    pass(2 * DAY);
    kim.pull_communities().await.unwrap();
    twin.pull_communities().await.unwrap();
    let asks_before = asks_for(&kim, &gardeners).len();

    // The limit is lifted. The node resumes Gardeners by itself in its
    // next round, and checks it again: its founding record went.
    kim.set_community_limit(&gardeners, None).await.unwrap();
    kim.pull_communities().await.unwrap();
    let resumed = now_ms();
    assert_eq!(
        subscription(&kim, &gardeners).unwrap().state,
        SubscriptionState::Checking
    );
    // A round on both nodes while the fourteen are asked: Kim's takes
    // what the twin's takes, and brings what Erin published. At its head,
    // the asks took thirteen waits.
    let mut notes = Vec::new();
    for community in &carried {
        notes.push(note_at(&erin, &jimmy, *community, "Seen"));
    }
    let (kims, twins, open) = tokio::join!(timed_round(&kim), timed_round(&twin), kim.run_checks());
    assert!(open.unwrap());
    for note in &notes {
        assert!(kim.community_record(note).unwrap().is_some());
        assert!(twin.community_record(note).unwrap().is_some());
    }
    assert!(
        kims < twins + 4 * WAIT,
        "Kim's round took {kims:?}, the twin's {twins:?}"
    );
    // Each of the fourteen was asked once, within fourteen waits and a
    // little, where a built node has 120 seconds for twelve.
    let first = asks_for(&kim, &gardeners).split_off(asks_before);
    assert_eq!(first.len(), 14, "{first:?}");
    for n in 0..14 {
        assert_eq!(first.iter().filter(|a| a.to == p(n)).count(), 1, "peer {n}");
    }
    let took = first.last().unwrap().ended_ms - first[0].began_ms;
    assert!(took < 14 * WAIT.as_millis() as i64 + 3000, "{took} ms");
    for ask in &first {
        let answer = match ask.to {
            to if to == p(REFUSES) => ContactAnswer::NotServing,
            _ => ContactAnswer::NoAnswer,
        };
        assert_eq!(ask.answer, answer, "{ask:?}");
    }
    // The one that answered without the record is noted as not carrying
    // the community, and stays on the list. The check has no 10 minutes.
    let noted: Vec<EndpointId> = kim
        .community_not_carrying(&gardeners)
        .unwrap()
        .iter()
        .map(|(peer, _, _)| *peer)
        .collect();
    assert_eq!(noted, [p(REFUSES)]);
    let open = check(&kim, &gardeners);
    assert_eq!((open.ends_ms, open.ended, open.asked), (None, None, 14));
    assert_eq!(open.left_ms, None);
    assert!(open.contacts.is_empty());
    // It isn't a new subscription's, so a cancel leaves it as it is. Her
    // owner leaves the community by unsubscribing.
    let still = cancel(&kim, gardeners).await.unwrap();
    assert_eq!((still.ended, still.asked), (None, 14));
    let sub = subscription(&kim, &gardeners).unwrap();
    assert_eq!(sub.catch_up, Some(CatchUp::Unavailable));
    assert!(!sub.conditions.contains(&SubscriptionCondition::NoNodeToAsk));

    // Half an hour on, nobody is asked. An hour after their last ask, the
    // twelve silent ones are, and only they: the one that isn't carrying
    // it waits for its recheck, and the lead for its next try, a day on.
    let asks = asks_for(&kim, &gardeners).len();
    pass(30 * MINUTE);
    kim.run_checks().await.unwrap();
    assert_eq!(asks_for(&kim, &gardeners).len(), asks);
    pass(31 * MINUTE);
    let (kims, twins, _) = tokio::join!(timed_round(&kim), timed_round(&twin), kim.run_checks());
    assert!(
        kims < twins + 4 * WAIT,
        "an hour on: Kim's round took {kims:?}, the twin's {twins:?}"
    );
    assert_eq!(asks_for(&kim, &gardeners).len(), asks + SILENT);
    assert_eq!(times(&kim, &gardeners, p(REFUSES)), 1);
    assert_eq!(times(&kim, &gardeners, p(LEAD)), 1);

    // A day after the first asks: the lead's second try, and the first
    // recheck of the one that isn't carrying it, which counts.
    pass(23 * HOUR);
    kim.run_checks().await.unwrap();
    assert_eq!(times(&kim, &gardeners, p(LEAD)), 2);
    assert_eq!(times(&kim, &gardeners, p(REFUSES)), 2);
    let rechecks = kim.community_not_carrying(&gardeners).unwrap();
    assert_eq!((rechecks[0].0, rechecks[0].1), (p(REFUSES), 1));
    assert_eq!(kim.community_peers(&gardeners).unwrap().1, [p(LEAD)]);
    // A day later the lead's third try, and it's gone.
    pass(DAY + MINUTE);
    kim.run_checks().await.unwrap();
    assert_eq!(times(&kim, &gardeners, p(LEAD)), 3);
    assert!(kim.community_peers(&gardeners).unwrap().1.is_empty());
    // No peer was ever asked within an hour of its last ask, never two at
    // once, and none longer than the wait.
    for n in 0..14 {
        let its: Vec<_> = asks_for(&kim, &gardeners)
            .into_iter()
            .filter(|a| a.to == p(n))
            .collect();
        for pair in its.windows(2) {
            assert!(pair[1].began_ms - pair[0].began_ms >= HOUR, "{pair:?}");
        }
    }
    asked_one_at_a_time(&kim, WAIT);

    // 11 days of the check on, the thirteen are still its peers. After 14
    // they've served nothing for 14 days, the pause not counted, and the
    // round that finds it so lets them go.
    pass(resumed + 11 * DAY - now_ms());
    kim.run_checks().await.unwrap();
    kim.pull_communities().await.unwrap();
    assert_eq!(kim.community_peers(&gardeners).unwrap().0.len(), 13);
    pass(3 * DAY + HOUR);
    kim.run_checks().await.unwrap();
    kim.pull_communities().await.unwrap();
    let (reachable, leads) = kim.community_peers(&gardeners).unwrap();
    assert!(reachable.is_empty() && leads.is_empty(), "{reachable:?}");
    // Nobody is left to ask. The subscription stays as it is, and its
    // owner is told, with how many nodes were tried.
    let asks = asks_for(&kim, &gardeners).len();
    kim.run_checks().await.unwrap();
    assert_eq!(asks_for(&kim, &gardeners).len(), asks);
    let sub = subscription(&kim, &gardeners).unwrap();
    assert_eq!(sub.state, SubscriptionState::Checking);
    assert!(sub.conditions.contains(&SubscriptionCondition::NoNodeToAsk));
    assert!(
        sub.problems.iter().any(|p| p
            == "Not receiving this community. Your node has no node to pull it from. \
                The 14 it tried didn't answer, or aren't serving it. Add a contact."),
        "{:?}",
        sub.problems
    );
    for community in &carried {
        let sub = subscription(&kim, community).unwrap();
        assert!(!sub.conditions.contains(&SubscriptionCondition::NoNodeToAsk));
    }

    // Her owner adds a contact that serves the community: it's asked at
    // once, and the subscription is active again at the first record
    // served.
    assert!(net.set_online(p(0), true));
    contact(&kim, gardeners, p(0)).await;
    kim.run_checks().await.unwrap();
    let sub = subscription(&kim, &gardeners).unwrap();
    assert_eq!(
        sub.state,
        SubscriptionState::Active,
        "{sub:?}, last asked: {:?}",
        asks_for(&kim, &gardeners).last()
    );
    assert!(!sub.conditions.contains(&SubscriptionCondition::NoNodeToAsk));
    assert!(sub.check.is_none());
    assert_eq!(check(&kim, &gardeners).ended, Some(CheckEnd::Subscribed));
    assert!(
        kim.community_record(&gardeners.founding())
            .unwrap()
            .is_some()
    );
    assert_eq!(kim.community_peers(&gardeners).unwrap().0, [p(0)]);
    osp_proto::clock::reset();
}
