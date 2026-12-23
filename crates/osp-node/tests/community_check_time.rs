//! The time a check may take, and what it costs the node's other
//! communities: nothing (ADR 0047, amended 2026-12-22, part 3, item 2),
//! with real nodes on the simulated network.
//!
//! Kim's node carries Birds, Bees and Trees, which Erin's node serves. So
//! does a twin of it, with the same three and nothing else. Kim's owner
//! then subscribes to Gardeners through eight nodes, none of which ever
//! answers.
//!
//! Before, her node asked every contact of a subscription being checked at
//! the head of each pull round, one wait after another, before any
//! community was pulled: eight silent contacts held every round up by
//! eight waits. Now the contacts are asked by the checks' own scheduler,
//! and the rounds of Kim's node take what the twin's take, while the eight
//! are being asked.
//!
//! The asks themselves are bounded: every contact asked once before any is
//! asked again, none more than 4 times or within 3 minutes of its last
//! ask, never two at once, each cut at the wait. The check ends at its 10
//! minutes with each contact reported as not having answered, and nothing
//! left.
//!
//! This file moves the test clock, so it holds one test.

use std::time::{Duration, Instant};

use iroh::EndpointId;
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, SecretKey,
    clock::now_ms,
    rpc::{CheckEnd, ContactAnswer, SubscriptionState},
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{
    asked_one_at_a_time, asks_for, check, did, found, note_at, nothing_left, stand_ins, start,
    subscription,
};

/// What an ask that isn't answered costs in this test. A built node waits
/// 10 seconds.
const WAIT: Duration = Duration::from_secs(1);
const MINUTE: i64 = 60 * 1000;
const CONTACTS: usize = 8;

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

/// One pull round of `node`, and how long it took.
async fn timed_round(node: &Node) -> Duration {
    let began = Instant::now();
    node.pull_communities().await.unwrap();
    began.elapsed()
}

#[tokio::test(flavor = "multi_thread")]
async fn eight_silent_contacts_hold_up_no_pull_round() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    osp_node::community::set_network_wait(WAIT);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(337);
    let erin = start(root, &net, "Erin").await;
    let kim = start(root, &net, "Kim").await;
    let twin = start(root, &net, "Twin").await;
    let erins = erin.media_addr().await.unwrap().id;
    let jimmy = SecretKey::generate();
    let mut carried: Vec<CommunityId> = Vec::new();
    for name in ["Birds", "Bees", "Trees"] {
        let id = found(&erin, name, &[jimmy.public()]).await;
        for node in [&kim, &twin] {
            let sub = node.subscribe_community(&id, Some(erins)).await.unwrap();
            assert_eq!(sub.state, SubscriptionState::Active);
        }
        carried.push(id);
    }
    for node in [&kim, &twin] {
        node.set_community_quota(256 << 20).await.unwrap();
        node.pull_communities().await.unwrap();
    }
    let gardeners = found(&erin, "Gardeners", &[jimmy.public()]).await;
    // Eight nodes that are off: nothing sent to them is answered.
    let contacts = stand_ins(&net, erins, CONTACTS).await;
    let silent: Vec<EndpointId> = contacts.iter().map(|c| c.id()).collect();
    for id in &silent {
        assert!(net.set_online(*id, false));
    }

    // Kim's owner subscribes through the eight. The request answers once
    // each has been asked once: eight waits, one after another.
    let began = Instant::now();
    let sub = kim
        .subscribe_community_through(&gardeners, &silent)
        .await
        .unwrap();
    let first_asks = began.elapsed();
    assert_eq!(sub.state, SubscriptionState::Checking);
    assert!(
        first_asks >= CONTACTS as u32 * WAIT / 2 && first_asks < (CONTACTS as u32 + 2) * WAIT,
        "{first_asks:?}"
    );
    let open = sub.check.unwrap();
    let ends = open.ends_ms.unwrap();
    assert_eq!(
        did(&open),
        silent
            .iter()
            .map(|c| (*c, ContactAnswer::NoAnswer, 1))
            .collect::<Vec<_>>()
    );

    // Through the check's 10 minutes, a round every 3 minutes on both
    // nodes. From the second on, the eight are due to be asked again as
    // the round begins, and are asked while it runs. Kim's rounds take
    // what the twin's take, and each brings what Erin published; at the
    // head of the round the eight asks took eight waits.
    let waited = kim.community_diag().route.waited;
    for round in 0..4 {
        let asks_before = kim.check_asks().len();
        if round > 0 {
            pass(3 * MINUTE);
        }
        let mut notes = Vec::new();
        for community in &carried {
            notes.push(note_at(&erin, &jimmy, *community, &format!("Seen {round}")));
        }
        let (kims, twins, open) =
            tokio::join!(timed_round(&kim), timed_round(&twin), kim.run_checks());
        assert!(open.unwrap());
        for note in &notes {
            assert!(kim.community_record(note).unwrap().is_some());
            assert!(twin.community_record(note).unwrap().is_some());
        }
        // Two waits are allowed here, for a machine running other tests
        // beside this one.
        assert!(
            kims < twins + 2 * WAIT,
            "round {round}: Kim's took {kims:?}, the twin's {twins:?}"
        );
        // The asks went on meanwhile: all eight again, except in the
        // first round, when none was due.
        let asks = kim.check_asks().len() - asks_before;
        assert_eq!(asks, if round == 0 { 0 } else { CONTACTS }, "round {round}");
        assert_eq!(
            subscription(&kim, &gardeners).unwrap().state,
            SubscriptionState::Checking
        );
    }
    // No pull or fetch waited for a viewing endpoint.
    assert_eq!(kim.community_diag().route.waited, waited);

    // The asks: every contact once before any again, in the order given;
    // none more than 4 times, or within 3 minutes of its last ask; never
    // two at once, and none longer than the wait. At a built node's 10
    // seconds an ask, 30 fit in the 10 minutes; at this test's wait, all
    // 32.
    let asks = asks_for(&kim, &gardeners);
    assert!(asks.len() <= 4 * CONTACTS, "{}", asks.len());
    let first: Vec<EndpointId> = asks[..CONTACTS].iter().map(|a| a.to).collect();
    assert_eq!(first, silent);
    for contact in &silent {
        let its: Vec<_> = asks.iter().filter(|a| a.to == *contact).collect();
        assert!(its.len() <= 4, "{}", its.len());
        for pair in its.windows(2) {
            assert!(pair[1].began_ms - pair[0].ended_ms >= 3 * MINUTE);
        }
    }
    asked_one_at_a_time(&kim, WAIT);
    assert!(asks.iter().all(|a| a.answer == ContactAnswer::NoAnswer));

    // It ends at its 10 minutes, and not a second before, with each
    // contact reported as not having answered, and nothing left.
    pass(ends - now_ms() - 1000);
    assert!(kim.run_checks().await.unwrap());
    pass(1000);
    assert!(!kim.run_checks().await.unwrap());
    let ended = check(&kim, &gardeners);
    assert_eq!(ended.ended, Some(CheckEnd::TimedOut));
    assert_eq!(
        did(&ended),
        silent
            .iter()
            .map(|c| (*c, ContactAnswer::NoAnswer, 4))
            .collect::<Vec<_>>()
    );
    nothing_left(&kim, &gardeners);
    // The contacts heard nothing: they were off. And the three
    // communities go on as before.
    for community in &carried {
        assert_eq!(
            subscription(&kim, community).unwrap().state,
            SubscriptionState::Active
        );
    }
    osp_proto::clock::reset();
}
