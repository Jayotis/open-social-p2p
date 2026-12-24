//! A contact that is busy all the time doesn't keep an owner from knowing
//! that nothing arrives (ADR 0047, amended 2026-12-22, part 5).
//!
//! Alice's node founded nine communities. Kim has left them all, and
//! subscribes to them again through the one contact she has, a node the
//! test runs. It's busy whenever it's asked. A busy answer keeps her node
//! from asking it for anything for 3 minutes, then 6, 12, 24 and 30, for
//! every community at once, and when that ends one community gets its first
//! try. The ninth's comes only after some 2 hours and 50 minutes.
//!
//! - **She's told of all nine within 40 minutes:** of each once its try has
//!   failed, or once it has waited half an hour for one.
//! - **Her node asks no more for it.** The contact is asked only when its
//!   wait is over, as a busy node is.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use osp_node::simnet::SimNet;
use osp_proto::{
    SecretKey,
    rpc::{ClientRequest, SubscriptionState},
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{Founding, StandIn, found, ok, start, subscription};

/// A built node's time between two rounds (`community::PULL_EVERY`).
const ROUND: Duration = Duration::from_secs(3 * 60);

#[tokio::test(flavor = "multi_thread")]
async fn a_busy_contact_of_many_communities_holds_no_notice_back_for_long() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(417);
    let alice = start(root, &net, "Alice").await;
    let kim = start(root, &net, "Kim").await;
    let alices = alice.media_addr().await.unwrap().id;
    let jimmy = SecretKey::generate();
    let contact = StandIn::start(&net, alices).await;

    // She was subscribed to all nine through it, so her node holds their
    // founding records and is active in each at once when she's back.
    let mut communities = Vec::new();
    for n in 1..=9 {
        let community = found(&alice, &format!("Circle {n}"), &[jimmy.public()]).await;
        kim.subscribe_community(&community, Some(contact.id()))
            .await
            .unwrap();
        ok(&kim, ClientRequest::CommunityUnsubscribe { community }).await;
        communities.push(community);
    }
    contact.answer_founding(Founding::Busy);
    for community in &communities {
        let sub = kim
            .subscribe_community(community, Some(contact.id()))
            .await
            .unwrap();
        assert_eq!(sub.state, SubscriptionState::Active, "{sub:?}");
        assert!(sub.short_of_nodes.is_none(), "before its first try");
    }

    let before = contact.founding_asks();
    let mut told = vec![None; communities.len()];
    let mut minutes = 0;
    while told.contains(&None) {
        assert!(minutes <= 40, "told after, in minutes: {told:?}");
        kim.pull_communities().await.unwrap();
        for (community, told) in communities.iter().zip(&mut told) {
            let seen = subscription(&kim, community).unwrap().short_of_nodes;
            assert!(seen.is_none_or(|seen| seen.nodes == 0));
            assert!(seen.is_some() || told.is_none(), "the notice went");
            if seen.is_some() {
                told.get_or_insert(minutes);
            }
        }
        osp_proto::clock::advance(ROUND);
        minutes += 3;
    }
    let asks = contact.founding_asks() - before;
    println!("told after, in minutes: {told:?}; the contact was asked {asks} times");
    // Its tries went on being one at a time, each after a longer wait.
    assert!((2..=5).contains(&asks), "{asks}");
    osp_proto::clock::reset();
}
