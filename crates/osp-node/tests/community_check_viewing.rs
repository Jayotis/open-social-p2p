//! A check's ask gives way (ADR 0047, amended 2026-12-22, part 3, item 2),
//! with real nodes on the simulated network.
//!
//! A node has 4 viewing endpoints. An ask for a founding record starts
//! only when one is free and no pull, fetch or private view waits for one:
//! with all four in use by transfers it waits, and takes none from a
//! transfer. The reverse: a transfer that needs a fourth while an ask
//! holds one waits for that ask at most, one wait, and the next ask
//! doesn't start before the transfer has its endpoint.

use std::time::{Duration, Instant};

use osp_node::{community_checks::set_ask_wait, simnet::SimNet};
use osp_proto::rpc::{ContactAnswer, SubscriptionState};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{Founding, check, did, found, stand_ins, start};

/// What an ask of a contact that doesn't answer costs in this test. Any
/// other has a built node's 10 seconds.
const WAIT: Duration = Duration::from_secs(2);
/// Longer than the scheduler takes to look again for an endpoint.
const A_WHILE: Duration = Duration::from_millis(2500);

#[tokio::test(flavor = "multi_thread")]
async fn an_ask_gives_way_to_transfers_and_holds_one_up_for_one_wait_at_most() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(359);
    let erin = start(root, &net, "Erin").await;
    let kim = start(root, &net, "Kim").await;
    kim.set_community_quota(256 << 20).await.unwrap();
    let erins = erin.media_addr().await.unwrap().id;
    let contacts = stand_ins(&net, erins, 3).await;
    let s = |n: usize| contacts[n].id();

    // All four viewing endpoints are in use by transfers when Kim's owner
    // subscribes. The ask waits: the contact hears nothing, and no
    // endpoint is made or taken for it.
    let waiting = found(&erin, "All four in use", &[kim.identity()]).await;
    let mut transfers = Vec::new();
    for _ in 0..4 {
        transfers.push(kim.hold_viewing_endpoint().await.unwrap());
    }
    let made = kim.community_diag().route.endpoints_made;
    let through = [s(0)];
    let subscribe = kim.subscribe_community_through(&waiting, &through);
    let watch = async {
        tokio::time::sleep(A_WHILE).await;
        assert_eq!(contacts[0].founding_asks(), 0);
        assert!(kim.check_asks().is_empty());
        assert_eq!(kim.community_diag().route.endpoints_made, made);
        // One transfer ends: the ask has its endpoint.
        drop(transfers.pop());
    };
    let (sub, ()) = tokio::join!(subscribe, watch);
    let sub = sub.unwrap();
    assert_eq!(sub.state, SubscriptionState::Active);
    assert_eq!(contacts[0].founding_asks(), 1);
    assert_eq!(kim.community_diag().route.endpoints_made, made + 1);

    // The reverse. Three transfers go on, and an ask holds the fourth
    // endpoint: its contact has taken the connection and says nothing. A
    // transfer that needs an endpoint now waits for that ask to be cut,
    // and no longer. The check's next ask is due at once, and doesn't
    // start before the transfer has its endpoint, nor while it holds it.
    let held_up = found(&erin, "An ask holds one", &[kim.identity()]).await;
    contacts[1].answer_founding(Founding::Silent);
    set_ask_wait(s(1), Some(WAIT));
    let through = [s(1), s(2)];
    let subscribe = kim.subscribe_community_through(&held_up, &through);
    let transfer = async {
        while contacts[1].founding_asks() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let began = Instant::now();
        let fourth = kim.hold_viewing_endpoint().await.unwrap();
        let waited = began.elapsed();
        let asked_then = contacts[2].founding_asks();
        tokio::time::sleep(A_WHILE).await;
        let asked_later = contacts[2].founding_asks();
        drop(fourth);
        (waited, asked_then, asked_later)
    };
    let (sub, (waited, asked_then, asked_later)) = tokio::join!(subscribe, transfer);
    assert!(
        waited > Duration::from_millis(200) && waited <= WAIT + Duration::from_millis(500),
        "the transfer waited {waited:?}"
    );
    assert_eq!((asked_then, asked_later), (0, 0), "an ask went first");
    // Once the transfer ended, the second contact was asked, and served.
    let sub = sub.unwrap();
    assert_eq!(sub.state, SubscriptionState::Active);
    assert_eq!(
        did(&check(&kim, &held_up)),
        [
            (s(1), ContactAnswer::NoAnswer, 1),
            (s(2), ContactAnswer::Served, 1)
        ]
    );
    drop(transfers);
}
