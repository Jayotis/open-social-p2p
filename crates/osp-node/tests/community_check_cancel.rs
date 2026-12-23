//! Cancelling a subscription's check, and only that (ADR 0047, amended
//! 2026-12-22, part 3, item 3), with real nodes on the simulated network.
//!
//! Kim's node founded the communities, and Bob's subscribes to them
//! through a stand-in that passes its requests on to hers. Bob's cancel
//! ends a check that is open, whatever its contact is doing, and nothing
//! is left of it. Once a contact's record has made the subscription active
//! the same cancel ends nothing: the answer says how the check ended, and
//! the subscription stays as it was, with nothing signed. Leaving it is
//! another request, which his app asks him to confirm.
//!
//! The two can come at the same moment. Then one of them is first and the
//! other finds it so: never a subscription he cancelled that is active
//! after all, never an active one that a cancel ended, and never a check
//! whose end the node can't tell him.

use std::time::{Duration, Instant};

use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId,
    rpc::{CheckEnd, ClientRequest, ContactAnswer, SubscriptionState},
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{
    Founding, Kind, StandIn, asks_for, cancel, check, did, found, nothing_left, ok, pause, resume,
    start, subscription,
};

/// How long a built node waits for a contact.
const ASK_WAIT: Duration = Duration::from_secs(10);

/// Kim's node, Bob's, and the one contact he has.
async fn world(root: &std::path::Path, seed: u64) -> (Node, Node, StandIn) {
    let net = SimNet::new(seed);
    let kim = start(root, &net, "Kim").await;
    let bob = start(root, &net, "Bob").await;
    bob.set_community_quota(256 << 20).await.unwrap();
    let kims = kim.media_addr().await.unwrap().id;
    let contact = StandIn::start(&net, kims).await;
    (kim, bob, contact)
}

/// All that Bob's node holds of `community` and of those it knows there.
fn all_of(node: &Node, community: &CommunityId) -> String {
    let sub = subscription(node, community).expect("a subscription");
    format!(
        "{:?} since {}, {:?}, {:?}, {:?}, {:?}, {:?}",
        sub.state,
        sub.since_ms,
        node.community_peers(community).unwrap(),
        node.community_partners(community).unwrap(),
        node.community_work_tables(community).unwrap(),
        node.community_live(community).unwrap(),
        node.community_record_bytes(community).unwrap(),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_ends_a_check_and_never_a_subscription() {
    let dir = tempfile::tempdir().unwrap();
    let (kim, bob, contact) = world(dir.path(), 379).await;
    let members = [bob.identity()];
    use ContactAnswer::{NotAsked, NotServing, Served};

    // A check that is open: it ends at once, nothing is left of it, and
    // Bob still reads what his contact did.
    let open = found(&kim, "Cancelled while open", &members).await;
    contact.answer_founding(Founding::Without);
    let sub = bob
        .subscribe_community_through(&open, &[contact.id()])
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Checking);
    let ended = cancel(&bob, open).await.expect("the check");
    assert_eq!(ended.ended, Some(CheckEnd::Cancelled));
    assert_eq!(ended.left_ms, None);
    assert_eq!(did(&ended), [(contact.id(), NotServing, 1)]);
    nothing_left(&bob, &open);
    // A second cancel, as from a second tap, finds it ended.
    let again = cancel(&bob, open).await.expect("the check");
    assert_eq!(again.ended, Some(CheckEnd::Cancelled));

    // Cancelled while the contact is being asked, before its answer: the
    // founding record comes after the cancel, and nothing is made of it.
    contact.answer_founding(Founding::PassOn);
    let asked = found(&kim, "Cancelled while asked", &members).await;
    let mut held = contact.hold_next(Kind::Founding);
    let through = [contact.id()];
    let (subscribed, ()) = tokio::join!(bob.subscribe_community_through(&asked, &through), async {
        held.reached().await;
        let ended = cancel(&bob, asked).await.expect("the check");
        assert_eq!(ended.ended, Some(CheckEnd::Cancelled));
        assert_eq!(did(&ended), [(contact.id(), NotAsked, 0)]);
        held.release();
    });
    let refused = format!("{:#}", subscribed.unwrap_err());
    assert_eq!(refused, "the check was cancelled");
    // None is under way once this returns. The answer came: the ask wasn't
    // cut at its wait.
    assert!(!bob.run_checks().await.unwrap());
    let asks = asks_for(&bob, &asked);
    assert_eq!(asks.len(), 1);
    assert!(asks[0].took < ASK_WAIT, "{asks:?}");
    nothing_left(&bob, &asked);
    assert_eq!(check(&bob, &asked).ended, Some(CheckEnd::Cancelled));
    // Nothing of it is in the way of subscribing again.
    let sub = bob
        .subscribe_community_through(&asked, &through)
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Active);

    // Cancelled when a contact has served it: Bob's app showed him a check
    // that had just ended. He's subscribed, and stays so: the answer says
    // it, and all that his node holds of the community is as it was.
    let served = found(&kim, "Cancelled too late", &members).await;
    let sub = bob
        .subscribe_community_through(&served, &through)
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Active);
    let before = all_of(&bob, &served);
    let ended = cancel(&bob, served).await.expect("the check");
    assert_eq!(ended.ended, Some(CheckEnd::Subscribed));
    assert_eq!(did(&ended), [(contact.id(), Served, 1)]);
    assert_eq!(all_of(&bob, &served), before);
    // So does one he paused, and one that never had a check: Kim's own.
    pause(&bob, served).await;
    let before = all_of(&bob, &served);
    cancel(&bob, served).await;
    assert_eq!(all_of(&bob, &served), before);
    assert_eq!(
        subscription(&bob, &served).unwrap().state,
        SubscriptionState::Paused
    );
    resume(&bob, served).await;
    let before = all_of(&kim, &served);
    assert_eq!(cancel(&kim, served).await, None);
    assert_eq!(all_of(&kim, &served), before);
    // Leaving is the other request, and it does.
    let community = served;
    ok(&bob, ClientRequest::CommunityUnsubscribe { community }).await;
    assert!(subscription(&bob, &served).is_none());

    // A community nobody here subscribed to.
    let unknown = found(&kim, "Never subscribed to", &members).await;
    assert_eq!(cancel(&bob, unknown).await, None);
    nothing_left(&bob, &unknown);
}

/// How often the cancel and the record meet.
const MEETINGS: usize = 60;

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_and_a_served_record_never_both_have_their_way() {
    let dir = tempfile::tempdir().unwrap();
    let (kim, bob, contact) = world(dir.path(), 383).await;
    let members = [bob.identity()];
    let through = [contact.id()];

    // The contact's answer is let go, and Bob cancels a moment later: a
    // little later than last time if the cancel came first then, and a
    // little sooner if the record did. So they come to meet, however fast
    // the machine is. Until he cancels his app reads the check over and
    // over, and the node knows of it each time.
    let mut moment = Duration::ZERO;
    let mut step = Duration::from_millis(4);
    let (mut cancelled, mut subscribed) = (0, 0);
    for n in 0..MEETINGS {
        let id = found(&kim, &format!("Meeting {n}"), &members).await;
        let mut held = contact.hold_next(Kind::Founding);
        let (made, ended) = tokio::join!(bob.subscribe_community_through(&id, &through), async {
            held.reached().await;
            held.release();
            let let_go = Instant::now();
            while let_go.elapsed() < moment {
                check(&bob, &id);
            }
            cancel(&bob, id).await.expect("how it ended was forgotten")
        });
        // None is under way once this returns.
        assert!(!bob.run_checks().await.unwrap());
        assert_eq!(check(&bob, &id).ended, ended.ended);
        match ended.ended {
            Some(CheckEnd::Cancelled) => {
                cancelled += 1;
                assert!(made.is_err(), "{n}: {made:?}");
                nothing_left(&bob, &id);
                moment += step;
            }
            Some(CheckEnd::Subscribed) => {
                subscribed += 1;
                assert_eq!(made.unwrap().state, SubscriptionState::Active);
                let sub = subscription(&bob, &id).expect("the cancel ended it");
                assert_eq!(sub.state, SubscriptionState::Active);
                // The founding record and his declaration.
                assert_eq!(bob.community_live(&id).unwrap().len(), 2);
                moment = moment.saturating_sub(step);
            }
            other => panic!("{n}: {other:?}"),
        }
        step = (step * 4 / 5).max(Duration::from_micros(50));
    }
    println!("cancelled first {cancelled} times, served first {subscribed} times");
}
