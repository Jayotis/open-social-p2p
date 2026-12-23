//! A check's 10 minutes are its first 10 minutes (ADR 0047, amended
//! 2026-12-22, part 3, item 3), with real nodes on the simulated network.
//!
//! A contact added 5 seconds before they end is asked once, and the check
//! ends within one wait after them: adding a contact doesn't extend it.
//! And a node restarted during a check goes on with the check's first
//! deadline and the contacts its owner gave, and ends it then.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use osp_node::simnet::SimNet;
use osp_proto::{
    clock::now_ms,
    rpc::{CheckEnd, ClientRequest, ContactAnswer, SubscriptionState},
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{
    Founding, asked, check, did, found, nothing_left, ok, stand_ins, start, start_again,
    subscription, switch_off,
};

/// What an ask of a contact that doesn't answer costs in this test. Any
/// other has a built node's 10 seconds.
const WAIT: Duration = Duration::from_millis(500);
const MINUTE: i64 = 60 * 1000;

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_keeps_its_first_deadline() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(353);
    let erin = start(root, &net, "Erin").await;
    let kim = start(root, &net, "Kim").await;
    kim.set_community_quota(256 << 20).await.unwrap();
    let erins = erin.media_addr().await.unwrap().id;
    let contacts = stand_ins(&net, erins, 3).await;
    let s = |n: usize| contacts[n].id();
    contacts[0].answer_founding(Founding::Without);
    switch_off(&net, s(1), WAIT);
    use ContactAnswer::{NoAnswer, NotAsked, NotServing};

    // A contact added 5 seconds before the 10 minutes is asked once. It
    // doesn't answer, and the check ends at its 10 minutes all the same.
    let late = found(&erin, "A late contact", &[kim.identity()]).await;
    let sub = kim
        .subscribe_community_through(&late, &[s(0)])
        .await
        .unwrap();
    let open = sub.check.unwrap();
    let ends = open.ends_ms.unwrap();
    assert_eq!(ends, open.began_ms + 10 * MINUTE);
    pass(ends - now_ms() - 5000);
    let (community, endpoint) = (late, s(1));
    ok(
        &kim,
        ClientRequest::CommunityContact {
            community,
            endpoint,
        },
    )
    .await;
    assert!(kim.run_checks().await.unwrap());
    let open = check(&kim, &late);
    assert_eq!(open.ends_ms, Some(ends), "the contact extended it");
    assert_eq!(did(&open), [(s(0), NotServing, 1), (s(1), NoAnswer, 1)]);
    pass(ends - now_ms());
    assert!(!kim.run_checks().await.unwrap());
    let ended = check(&kim, &late);
    assert_eq!(ended.ended, Some(CheckEnd::TimedOut));
    assert_eq!(did(&ended), [(s(0), NotServing, 1), (s(1), NoAnswer, 1)]);
    assert_eq!(asked(&kim, &late), [s(0), s(1)]);
    nothing_left(&kim, &late);

    // A restart during a check. Kim's node is stopped 4 minutes in, and
    // started again: the check is there, with its first deadline and its
    // contacts in the order given, none asked yet as far as it remembers.
    let restarted = found(&erin, "A restart", &[kim.identity()]).await;
    let sub = kim
        .subscribe_community_through(&restarted, &[s(1), s(0)])
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Checking);
    let ends = sub.check.unwrap().ends_ms.unwrap();
    pass(4 * MINUTE);
    kim.shutdown().await.unwrap();
    let kim = start_again(root, &net, "Kim").await;
    // Her list tells of it from the first, so her app can go on showing it.
    let listed = subscription(&kim, &restarted).unwrap();
    let open = listed.check.expect("a subscription being checked");
    assert_eq!(open.ended, None);
    assert_eq!(open.ends_ms, Some(ends));
    assert_eq!(open.began_ms, ends - 10 * MINUTE);
    assert_eq!(
        open.contacts.iter().map(|c| c.endpoint).collect::<Vec<_>>(),
        [s(1), s(0)]
    );
    // It asks them afresh, in that order, and still has what's left of
    // its 10 minutes and no more.
    assert!(kim.run_checks().await.unwrap());
    let open = check(&kim, &restarted);
    assert!(open.contacts.iter().all(|c| c.answer != NotAsked));
    assert_eq!(asked(&kim, &restarted), [s(1), s(0)]);
    pass(ends - now_ms() - 1000);
    assert!(kim.run_checks().await.unwrap());
    assert_eq!(
        subscription(&kim, &restarted).unwrap().state,
        SubscriptionState::Checking
    );
    pass(1000);
    assert!(!kim.run_checks().await.unwrap());
    assert_eq!(check(&kim, &restarted).ended, Some(CheckEnd::TimedOut));
    nothing_left(&kim, &restarted);
    osp_proto::clock::reset();
}
