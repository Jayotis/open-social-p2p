//! Subscribing through several contacts (ADR 0047, amended 2026-12-22,
//! part 3), with real nodes on the simulated network.
//!
//! Kim's node founded the communities. Bob's subscribes to them, each
//! time through contacts the test runs: stand-ins that pass a request for
//! records on to Kim's node, and that the test tells what to do when asked
//! for a founding record: serve it, answer without it, send one that
//! fails, say they're busy, or not answer at all.
//!
//! What's shown: a contact's no never ends the check, and never drops the
//! subscription as it did before; the contacts are asked one at a time in
//! the order given; one that said no isn't asked again, and one that was
//! busy or silent is, 3 minutes apart and 4 times at most; the check ends
//! by a record served, by its 10 minutes or by the owner, and then leaves
//! nothing; the owner reads what each contact did; and only the contact
//! whose record was stored is credited.
//!
//! This file moves the test clock, so it holds one test.

use std::time::{Duration, Instant};

use iroh::EndpointId;
use osp_node::simnet::SimNet;
use osp_proto::{
    clock::now_ms,
    rpc::{
        CheckEnd, ClientRequest, ClientResponse, CommunityCheck, ContactAnswer, SubscriptionState,
    },
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{
    Founding, StandIn, asked, asks_for, check, did, found, nothing_left, ok, stand_ins, start,
    subscription, switch_off, switch_on,
};

/// What an ask of a contact that doesn't answer costs in this test. Any
/// other has a built node's 10 seconds.
const WAIT: Duration = Duration::from_millis(500);
const MINUTE: i64 = 60 * 1000;

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subscription_is_checked_through_its_contacts_one_at_a_time() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(331);
    let kim = start(root, &net, "Kim").await;
    let bob = start(root, &net, "Bob").await;
    let carol = start(root, &net, "Carol").await;
    bob.set_community_quota(256 << 20).await.unwrap();
    carol.set_community_quota(256 << 20).await.unwrap();
    let kims = kim.media_addr().await.unwrap().id;
    let contacts = stand_ins(&net, kims, 9).await;
    let s = |n: usize| contacts[n].id();
    let tell = |how: &[Founding]| {
        for (contact, how) in contacts.iter().zip(how) {
            contact.answer_founding(*how);
        }
    };
    let members = [bob.identity(), carol.identity()];
    use ContactAnswer::{BadRecord, Busy, NoAnswer, NotServing, Served};

    // Two contacts, and the first answers that it isn't serving the
    // community. Before, that answer dropped the subscription. Now the
    // second is asked, and Bob is subscribed through it.
    let first = found(&kim, "First refuses", &members).await;
    tell(&[Founding::Without, Founding::PassOn]);
    let sub = bob
        .subscribe_community_through(&first, &[s(0), s(1)])
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Active);
    assert!(sub.check.is_none());
    let ended = check(&bob, &first);
    assert_eq!(ended.ended, Some(CheckEnd::Subscribed));
    assert_eq!(did(&ended), [(s(0), NotServing, 1), (s(1), Served, 1)]);
    assert_eq!(asked(&bob, &first), [s(0), s(1)]);
    // Only the contact whose record was stored is credited, once.
    assert_eq!(bob.community_partners(&first).unwrap(), [s(1)]);
    // Both are kept as its contacts.
    let (reachable, leads) = bob.community_peers(&first).unwrap();
    assert_eq!((reachable, leads), (vec![s(1)], vec![s(0)]));

    // With one contact that serves, the same is credited: three contacts
    // or one, the record is stored once.
    tell(&[Founding::Without, Founding::Without, Founding::PassOn]);
    let three = found(&kim, "Three contacts", &members).await;
    bob.subscribe_community_through(&three, &[s(0), s(1), s(2)])
        .await
        .unwrap();
    carol
        .subscribe_community_through(&three, &[s(2)])
        .await
        .unwrap();
    assert_eq!(bob.community_partners(&three).unwrap(), [s(2)]);
    assert_eq!(carol.community_partners(&three).unwrap(), [s(2)]);
    assert_eq!(
        format!("{:?}", bob.community_work_tables(&three).unwrap()),
        format!("{:?}", carol.community_work_tables(&three).unwrap())
    );

    // Two contacts, and the first sends a founding record that fails its
    // checks: the same.
    let bad = found(&kim, "First sends a bad record", &members).await;
    tell(&[Founding::Bad, Founding::PassOn]);
    let sub = bob
        .subscribe_community_through(&bad, &[s(0), s(1)])
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Active);
    assert_eq!(
        did(&check(&bob, &bad)),
        [(s(0), BadRecord, 1), (s(1), Served, 1)]
    );
    assert_eq!(bob.community_partners(&bad).unwrap(), [s(1)]);

    // Two contacts, and the first is off: it doesn't answer, the second is
    // asked once the wait for it is over, and Bob is subscribed through it
    // in the same request.
    let off = found(&kim, "First is off", &members).await;
    tell(&[Founding::PassOn, Founding::PassOn]);
    switch_off(&net, s(0), WAIT);
    let sub = bob
        .subscribe_community_through(&off, &[s(0), s(1)])
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Active);
    assert_eq!(
        did(&check(&bob, &off)),
        [(s(0), NoAnswer, 1), (s(1), Served, 1)]
    );
    assert_eq!(bob.community_partners(&off).unwrap(), [s(1)]);
    switch_on(&net, s(0));

    // One contact, which refuses within a second. The check stays open,
    // asks nobody further and reports the answer.
    let refused = found(&kim, "One contact refuses", &members).await;
    tell(&[Founding::Without, Founding::PassOn]);
    let began = Instant::now();
    let sub = bob
        .subscribe_community_through(&refused, &[s(0)])
        .await
        .unwrap();
    assert!(began.elapsed() < Duration::from_secs(5));
    assert_eq!(sub.state, SubscriptionState::Checking);
    let open = sub.check.expect("a check being read");
    assert_eq!(open.ended, None);
    assert_eq!(open.ends_ms, Some(open.began_ms + 10 * MINUTE));
    // The time left is the node's own reckoning: a phone's clock may be
    // minutes off it.
    let left = |check: &CommunityCheck| check.left_ms.expect("time left") / MINUTE;
    assert_eq!(left(&open), 9);
    assert_eq!(did(&open), [(s(0), NotServing, 1)]);
    assert!(bob.community_rejoining(&refused).unwrap());
    let asks = contacts[0].founding_asks();
    pass(MINUTE);
    assert!(bob.run_checks().await.unwrap());
    assert_eq!(left(&check(&bob, &refused)), 8);
    assert_eq!(contacts[0].founding_asks(), asks, "it was asked again");
    // A contact added a minute later is asked at once, and Bob is
    // subscribed through it.
    let (community, endpoint) = (refused, s(1));
    ok(
        &bob,
        ClientRequest::CommunityContact {
            community,
            endpoint,
        },
    )
    .await;
    bob.run_checks().await.unwrap();
    let sub = subscription(&bob, &refused).unwrap();
    assert_eq!(sub.state, SubscriptionState::Active);
    assert_eq!(
        did(&check(&bob, &refused)),
        [(s(0), NotServing, 1), (s(1), Served, 1)]
    );
    assert_eq!(bob.community_partners(&refused).unwrap(), [s(1)]);

    // Every contact says no, and none is added. The check ends at its 10
    // minutes and not before, nothing is left, and the owner reads what
    // each answered.
    let all_no = found(&kim, "Every contact refuses", &members).await;
    tell(&[Founding::Without, Founding::Bad, Founding::Without]);
    let asks_before: Vec<usize> = contacts.iter().map(StandIn::founding_asks).collect();
    let sub = bob
        .subscribe_community_through(&all_no, &[s(0), s(1), s(2)])
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Checking);
    let ends = sub.check.unwrap().ends_ms.unwrap();
    pass(ends - now_ms() - 1000);
    assert!(bob.run_checks().await.unwrap());
    assert_eq!(
        subscription(&bob, &all_no).unwrap().state,
        SubscriptionState::Checking
    );
    pass(1000);
    assert!(!bob.run_checks().await.unwrap());
    let ended = check(&bob, &all_no);
    assert_eq!(ended.ended, Some(CheckEnd::TimedOut));
    assert_eq!(ended.left_ms, None);
    assert_eq!(
        did(&ended),
        [
            (s(0), NotServing, 1),
            (s(1), BadRecord, 1),
            (s(2), NotServing, 1)
        ]
    );
    // None was asked a second time in those 10 minutes.
    for n in 0..3 {
        assert_eq!(contacts[n].founding_asks(), asks_before[n] + 1);
    }
    nothing_left(&bob, &all_no);

    // A contact that is off when it's first asked, and back 3 minutes
    // later: it's asked again then, and Bob is subscribed through it.
    let back = found(&kim, "A contact comes back", &members).await;
    tell(&[Founding::PassOn]);
    switch_off(&net, s(0), WAIT);
    let sub = bob
        .subscribe_community_through(&back, &[s(0)])
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Checking);
    assert_eq!(did(&sub.check.unwrap()), [(s(0), NoAnswer, 1)]);
    switch_on(&net, s(0));
    bob.run_checks().await.unwrap();
    assert_eq!(asked(&bob, &back).len(), 1, "asked again within 3 minutes");
    pass(3 * MINUTE);
    bob.run_checks().await.unwrap();
    assert_eq!(
        subscription(&bob, &back).unwrap().state,
        SubscriptionState::Active
    );
    assert_eq!(did(&check(&bob, &back)), [(s(0), Served, 2)]);
    assert_eq!(bob.community_partners(&back).unwrap(), [s(0)]);

    // No contact answers: one is off, and one says it's busy each time.
    // Each is asked again 3 minutes on, 4 times at most, and the check
    // ends at its 10 minutes. Neither is credited anything.
    let silent = found(&kim, "No contact answers", &members).await;
    tell(&[Founding::PassOn, Founding::Busy]);
    switch_off(&net, s(0), WAIT);
    let sub = bob
        .subscribe_community_through(&silent, &[s(0), s(1)])
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Checking);
    assert_eq!(
        did(&sub.check.unwrap()),
        [(s(0), NoAnswer, 1), (s(1), Busy, 1)]
    );
    // Not again before 3 minutes have passed.
    pass(3 * MINUTE - 5000);
    bob.run_checks().await.unwrap();
    assert_eq!(asked(&bob, &silent).len(), 2);
    pass(5000);
    for asks in 2..=4 {
        bob.run_checks().await.unwrap();
        assert_eq!(
            did(&check(&bob, &silent)),
            [(s(0), NoAnswer, asks), (s(1), Busy, asks)]
        );
        pass(3 * MINUTE);
    }
    // 12 minutes on: it ended at 10, and a fifth ask was never made.
    assert!(!bob.run_checks().await.unwrap());
    let ended = check(&bob, &silent);
    assert_eq!(ended.ended, Some(CheckEnd::TimedOut));
    assert_eq!(did(&ended), [(s(0), NoAnswer, 4), (s(1), Busy, 4)]);
    let asks = asks_for(&bob, &silent);
    assert_eq!(asks.len(), 8);
    for (n, ask) in asks.iter().enumerate() {
        // One at a time, each contact's asks 3 minutes apart at least, and
        // those of the one that is off cut at the wait.
        assert!(
            ask.to != s(0) || ask.took <= WAIT + Duration::from_millis(400),
            "{ask:?}"
        );
        if let Some(next) = asks.get(n + 1) {
            assert!(next.began_ms >= ask.ended_ms, "two asks at once");
        }
        if let Some(again) = asks[n + 1..].iter().find(|a| a.to == ask.to) {
            assert!(again.began_ms - ask.ended_ms >= 3 * MINUTE);
        }
    }
    nothing_left(&bob, &silent);
    switch_on(&net, s(0));

    // The owner cancels with the request of an app from before there was
    // one for it: the check ends at once, and nothing is left.
    let cancelled = found(&kim, "The owner cancels", &members).await;
    tell(&[Founding::Without]);
    let sub = bob
        .subscribe_community_through(&cancelled, &[s(0)])
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Checking);
    let community = cancelled;
    ok(&bob, ClientRequest::CommunityUnsubscribe { community }).await;
    let ended = check(&bob, &cancelled);
    assert_eq!(ended.ended, Some(CheckEnd::Cancelled));
    assert_eq!(did(&ended), [(s(0), NotServing, 1)]);
    nothing_left(&bob, &cancelled);
    assert!(!bob.run_checks().await.unwrap());

    // A code with 3 nodes and 2 more added before subscribing: the request
    // carries 5, asked in that order, and a node named twice is asked as
    // one. As a request of before names one node, the first is that one.
    let five = found(&kim, "Five contacts", &members).await;
    tell(&[Founding::Without; 9]);
    let request = ClientRequest::CommunitySubscribe {
        community: five,
        contact: Some(s(0)),
        contacts: vec![s(1), s(2), s(1), s(3), s(4), s(0)],
    };
    let ClientResponse::Subscription(sub) = bob.handle(request).await else {
        panic!("no subscription");
    };
    assert_eq!(sub.state, SubscriptionState::Checking);
    let order = [s(0), s(1), s(2), s(3), s(4)];
    assert_eq!(asked(&bob, &five), order);
    assert_eq!(
        did(&sub.check.unwrap()),
        order.map(|contact| (contact, NotServing, 1))
    );
    // It takes 8 contacts in its life: a ninth is refused, and so is one
    // it had already, without being asked again.
    for n in 5..8 {
        let (community, endpoint) = (five, s(n));
        ok(
            &bob,
            ClientRequest::CommunityContact {
                community,
                endpoint,
            },
        )
        .await;
    }
    bob.run_checks().await.unwrap();
    assert_eq!(asked(&bob, &five).len(), 8);
    for (endpoint, refused) in [(s(8), true), (s(3), false)] {
        let community = five;
        let answer = bob
            .handle(ClientRequest::CommunityContact {
                community,
                endpoint,
            })
            .await;
        match answer {
            ClientResponse::Error { message } if refused => {
                assert!(message.contains("8 of its 8 nodes"), "{message}")
            }
            ClientResponse::Ok if !refused => {}
            other => panic!("{other:?}"),
        }
    }
    bob.run_checks().await.unwrap();
    assert_eq!(asked(&bob, &five).len(), 8);
    assert_eq!(check(&bob, &five).contacts.len(), 8);
    // Nor does a request carry more than 8.
    let nine = found(&kim, "Nine contacts", &members).await;
    let all: Vec<EndpointId> = (0..9).map(s).collect();
    let refused = bob.subscribe_community_through(&nine, &all).await;
    assert!(
        format!("{:#}", refused.unwrap_err()).contains("8 nodes at most"),
        "nine were taken"
    );
    nothing_left(&bob, &nine);
    let community = five;
    ok(&bob, ClientRequest::CommunityUnsubscribe { community }).await;
    nothing_left(&bob, &five);

    // A former subscriber's node still holds the founding record: it's
    // active at once with no contact, nobody is asked, and nobody is
    // credited.
    let community = first;
    ok(&bob, ClientRequest::CommunityUnsubscribe { community }).await;
    assert!(subscription(&bob, &first).is_none());
    let partners = bob.community_partners(&first).unwrap();
    let work = format!("{:?}", bob.community_work_tables(&first).unwrap());
    let asks = bob.check_asks().len();
    let sub = bob.subscribe_community(&first, None).await.unwrap();
    assert_eq!(sub.state, SubscriptionState::Active);
    assert_eq!(bob.check_asks().len(), asks);
    assert_eq!(bob.community_partners(&first).unwrap(), partners);
    assert_eq!(
        format!("{:?}", bob.community_work_tables(&first).unwrap()),
        work
    );
    // With a contact given, it's kept as its contact, and still nobody is
    // asked for the record.
    let community = first;
    ok(&bob, ClientRequest::CommunityUnsubscribe { community }).await;
    let sub = bob.subscribe_community(&first, Some(s(5))).await.unwrap();
    assert_eq!(sub.state, SubscriptionState::Active);
    assert_eq!(bob.check_asks().len(), asks);
    assert_eq!(bob.community_peers(&first).unwrap().1, [s(5)]);
    osp_proto::clock::reset();
}
