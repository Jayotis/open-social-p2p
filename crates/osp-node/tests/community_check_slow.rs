//! Contacts that take their time (ADR 0047, amended 2026-12-22, part 3,
//! item 2), with real nodes on the simulated network.
//!
//! An ask gets one wait for connecting and answering together. A contact
//! that takes the connection and sends nothing is cut at it, and so is one
//! that sends its answer a byte at a time: before, each had one wait to
//! connect and another to answer. And with seven contacts that never
//! answer and an eighth that serves, Kim is subscribed within eight waits
//! of her request.

use std::time::{Duration, Instant};

use iroh::EndpointId;
use osp_node::{community_checks::set_ask_wait, simnet::SimNet};
use osp_proto::rpc::{CheckEnd, ContactAnswer, SubscriptionState};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{
    Founding, asked, asked_one_at_a_time, asks_for, check, did, found, stand_ins, start, switch_off,
};

/// What an ask of a contact that doesn't answer costs in this test. Any
/// other has a built node's 10 seconds.
const WAIT: Duration = Duration::from_secs(1);

#[tokio::test(flavor = "multi_thread")]
async fn an_ask_is_cut_at_its_wait_and_the_eighth_contact_serves() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(347);
    let erin = start(root, &net, "Erin").await;
    let kim = start(root, &net, "Kim").await;
    kim.set_community_quota(256 << 20).await.unwrap();
    let erins = erin.media_addr().await.unwrap().id;
    let contacts = stand_ins(&net, erins, 8).await;
    let ids: Vec<EndpointId> = contacts.iter().map(|c| c.id()).collect();

    // One that connects and sends nothing, then one that sends its answer
    // a byte at a time: each is cut at the wait, and counts as no answer.
    let slow = found(&erin, "Slow contacts", &[kim.identity()]).await;
    contacts[0].answer_founding(Founding::Silent);
    contacts[1].answer_founding(Founding::Trickle(WAIT / 10));
    for id in &ids[..2] {
        set_ask_wait(*id, Some(WAIT));
    }
    let sub = kim
        .subscribe_community_through(&slow, &ids[..2])
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Checking);
    assert_eq!(
        did(&sub.check.unwrap()),
        [
            (ids[0], ContactAnswer::NoAnswer, 1),
            (ids[1], ContactAnswer::NoAnswer, 1)
        ]
    );
    // Both were reached, and each ask took the wait and no more.
    assert_eq!(contacts[0].founding_asks(), 1);
    assert_eq!(contacts[1].founding_asks(), 1);
    for ask in asks_for(&kim, &slow) {
        assert!(ask.took >= WAIT - Duration::from_millis(100), "{ask:?}");
    }
    asked_one_at_a_time(&kim, WAIT);
    assert!(kim.community_record(&slow.founding()).unwrap().is_none());
    let community = slow;
    stand_in::ok(
        &kim,
        osp_proto::rpc::ClientRequest::CommunityUnsubscribe { community },
    )
    .await;

    // Seven that never answer and an eighth that serves: subscribed
    // within eight waits of the request, where a built node has 80
    // seconds.
    let eighth = found(&erin, "The eighth serves", &[kim.identity()]).await;
    for contact in &contacts[..7] {
        contact.answer_founding(Founding::PassOn);
        switch_off(&net, contact.id(), WAIT);
    }
    let began = Instant::now();
    let sub = kim
        .subscribe_community_through(&eighth, &ids)
        .await
        .unwrap();
    let took = began.elapsed();
    assert_eq!(sub.state, SubscriptionState::Active);
    assert!(took < 8 * WAIT, "{took:?}");
    assert_eq!(asked(&kim, &eighth), ids);
    let ended = check(&kim, &eighth);
    assert_eq!(ended.ended, Some(CheckEnd::Subscribed));
    let mut answers = vec![ContactAnswer::NoAnswer; 7];
    answers.push(ContactAnswer::Served);
    assert_eq!(
        did(&ended),
        ids.iter()
            .zip(answers)
            .map(|(id, answer)| (*id, answer, 1))
            .collect::<Vec<_>>()
    );
    // Only the eighth is credited.
    assert_eq!(kim.community_partners(&eighth).unwrap(), [ids[7]]);
    asked_one_at_a_time(&kim, WAIT);
}
