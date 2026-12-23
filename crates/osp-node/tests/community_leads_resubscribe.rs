//! A member who leaves a community and comes back through a node that
//! names nobody (ADR 0047, amended 2026-12-22, part 4), with real nodes on
//! the simulated network.
//!
//! Alice's node founded Gardeners, and Bob's, Carol's, Dave's, Erin's and
//! Frank's carry it: the six know each other. Kim is a member.
//!
//! What's shown, in the order it happens:
//! - **An ordinary newcomer is never short.** Kim subscribes through
//!   Alice's node. In her first hours her node tries no anchor and her
//!   owner is told nothing: referrals bring it leads, and a lead waiting
//!   for its first try isn't being short of them.
//! - **A node with its peers tries no anchor.** Posts reach Kim's node
//!   from each of the six, which makes them nodes it worked with. Then 14
//!   days pass in which nothing is published, and no anchor is tried.
//! - **Unsubscribing deletes the contacts and keeps the record of nodes
//!   worked with,** as before.
//! - **Back 15 days later, through a node that names nobody.** The
//!   founding record is still on her node, so the subscription is active
//!   at once. For 2 hours nothing is tried. Then her node takes 2 nodes it
//!   worked with before as leads, and tries them as any lead. Within a day
//!   it has 3 peers other than its contact, every one of them a node it
//!   worked with before or one those named. Her owner is told nothing on
//!   the way: an anchor was still to try.
//! - **A try of an anchor credits nothing.** Her node's work tables are
//!   the same after the tries as before. What an anchor serves later that
//!   her node lacked is credited as any peer's work.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use iroh::EndpointId;
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, SecretKey,
    rpc::{ClientRequest, SubscriptionCondition, SubscriptionState},
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{StandIn, found, note_at, ok, start, subscription};

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

async fn rounds(nodes: &[&Node]) {
    for node in nodes {
        node.pull_communities().await.unwrap();
    }
}

/// The nodes `node` can pull `community` from.
fn peers(node: &Node, community: &CommunityId) -> Vec<EndpointId> {
    node.community_peers(community).unwrap().0
}

/// Whether `node`'s owner is told it's short of nodes to pull
/// `community` from.
fn told(node: &Node, community: &CommunityId) -> bool {
    let sub = subscription(node, community).expect("subscribed");
    let told = sub.conditions.iter().any(|c| {
        matches!(
            c,
            SubscriptionCondition::NoNodeToPullFrom | SubscriptionCondition::FewNodesToPullFrom
        )
    });
    assert_eq!(told, sub.short_of_nodes.is_some(), "{sub:?}");
    told
}

#[tokio::test(flavor = "multi_thread")]
async fn back_through_a_node_that_names_nobody_it_reaches_nodes_it_worked_with() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(410);
    let alice = start(root, &net, "Alice").await;
    let bob = start(root, &net, "Bob").await;
    let carol = start(root, &net, "Carol").await;
    let dave = start(root, &net, "Dave").await;
    let erin = start(root, &net, "Erin").await;
    let frank = start(root, &net, "Frank").await;
    let kim = start(root, &net, "Kim").await;
    let group = [&alice, &bob, &carol, &dave, &erin, &frank];
    let everyone = [&alice, &bob, &carol, &dave, &erin, &frank, &kim];
    let mut ids = Vec::new();
    for node in group {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let alices = ids[0];
    let jimmy = SecretKey::generate();

    // Gardeners, on six nodes that all know each other. Kim is a member.
    let gardeners = found(&alice, "Gardeners", &[jimmy.public(), kim.identity()]).await;
    for node in &group[1..] {
        node.subscribe_community(&gardeners, Some(alices))
            .await
            .unwrap();
    }
    for (i, node) in group.iter().enumerate() {
        for (j, endpoint) in ids.iter().enumerate() {
            if i != j {
                let contact = ClientRequest::CommunityContact {
                    community: gardeners,
                    endpoint: *endpoint,
                };
                ok(node, contact).await;
            }
        }
    }
    let mut hours = 0;
    while group.iter().any(|n| peers(n, &gardeners).len() < 5) {
        hours += 1;
        assert!(hours < 30, "the six didn't come to know each other");
        pass(HOUR);
        rounds(&group).await;
    }

    // Kim subscribes through Alice's node, as any newcomer. For 4 hours,
    // a round every 20 minutes and a post an hour: her node is never
    // short, and tries no anchor.
    kim.subscribe_community(&gardeners, Some(alices))
        .await
        .unwrap();
    assert_eq!(kim.community_contacts(&gardeners).unwrap(), [alices]);
    for step in 0..12 {
        pass(20 * MINUTE);
        if step % 3 == 0 {
            note_at(&alice, &jimmy, gardeners, &format!("Newcomer {step}"));
        }
        rounds(&everyone).await;
        assert!(!told(&kim, &gardeners), "step {step}");
    }
    let anchors = kim.community_diag().anchors;
    assert_eq!((anchors.short_rounds, anchors.turns), (0, 0), "{anchors:?}");
    assert!(peers(&kim, &gardeners).len() >= 4, "after 4 hours");

    // A post published at each of the six in turn reaches Kim's node from
    // the node it was published at, before any other has it. Each is then
    // a node hers worked with.
    for (n, node) in group.iter().enumerate() {
        let mut tries = 0;
        while !kim
            .community_worked_with(&gardeners)
            .unwrap()
            .contains(&ids[n])
        {
            tries += 1;
            assert!(tries <= 60, "nothing came from node {n}");
            pass(20 * MINUTE);
            note_at(node, &jimmy, gardeners, &format!("From {n}, {tries}"));
            rounds(&[&kim]).await;
            rounds(&group).await;
        }
    }
    let mut worked_with = kim.community_worked_with(&gardeners).unwrap();
    worked_with.sort();
    let mut all = ids.clone();
    all.sort();
    assert_eq!(worked_with, all);

    // 14 days in which nothing is published, a round every 6 hours. Her
    // node has its peers, and tries no anchor.
    for _ in 0..14 * 4 {
        pass(6 * HOUR);
        rounds(&everyone).await;
    }
    assert!(peers(&kim, &gardeners).len() >= 4);
    assert!(!told(&kim, &gardeners));
    let anchors = kim.community_diag().anchors;
    assert_eq!((anchors.short_rounds, anchors.turns), (0, 0), "{anchors:?}");
    assert!(kim.community_anchors(&gardeners).unwrap().is_empty());

    // She unsubscribes. Her contacts go, and the record of the nodes her
    // node worked with stays.
    ok(
        &kim,
        ClientRequest::CommunityUnsubscribe {
            community: gardeners,
        },
    )
    .await;
    assert!(subscription(&kim, &gardeners).is_none());
    assert!(kim.community_contacts(&gardeners).unwrap().is_empty());
    assert!(peers(&kim, &gardeners).is_empty());
    let mut kept = kim.community_worked_with(&gardeners).unwrap();
    kept.sort();
    assert_eq!(kept, all);

    // 15 days later she subscribes again, through a node that serves the
    // community and names nobody: the test runs it, in front of Alice's
    // node. The founding record is still on her node, so the subscription
    // is active at once.
    pass(15 * DAY);
    rounds(&group).await;
    let quiet = StandIn::start(&net, alices).await;
    let back = kim
        .subscribe_community(&gardeners, Some(quiet.id()))
        .await
        .unwrap();
    assert_eq!(back.state, SubscriptionState::Active, "{back:?}");
    assert_eq!(kim.community_contacts(&gardeners).unwrap(), [quiet.id()]);
    let mut kept = kim.community_worked_with(&gardeners).unwrap();
    kept.sort();
    assert_eq!(kept, all, "15 days fade the record, and keep it");

    // For 2 hours her node pulls from that one node and tries nothing.
    let before = kim.community_diag().anchors;
    rounds(&[&kim]).await;
    for _ in 0..11 {
        pass(10 * MINUTE);
        rounds(&everyone).await;
        assert_eq!(peers(&kim, &gardeners), [quiet.id()]);
        assert!(!told(&kim, &gardeners));
    }
    assert_eq!(kim.community_diag().anchors.turns, before.turns);
    let tables = kim.community_work_tables(&gardeners).unwrap();

    // After them it's short, and takes 2 nodes it worked with as leads.
    // They're tried as any lead is, one in a round. Each that serves is a
    // peer. Still with fewer than 4, it takes 2 more at its next turn.
    // Within a day it has 3 peers other than its contact.
    let others = |kim: &Node| {
        peers(kim, &gardeners)
            .into_iter()
            .filter(|p| *p != quiet.id())
            .collect::<Vec<_>>()
    };
    let mut hours = 0;
    while others(&kim).len() < 3 {
        hours += 1;
        assert!(hours <= 24, "{:?} other than the contact", others(&kim));
        pass(HOUR);
        rounds(&everyone).await;
        // An anchor is still to try: her owner is told nothing yet.
        assert!(!told(&kim, &gardeners), "hour {hours}");
        if hours == 1 {
            let taken = kim.community_anchors(&gardeners).unwrap();
            assert_eq!(taken.len(), 2, "{taken:?}");
            let anchors = kim.community_diag().anchors;
            assert_eq!(
                (
                    anchors.turns - before.turns,
                    anchors.partners,
                    anchors.contacts
                ),
                (1, 2, 0),
                "{anchors:?}"
            );
        }
    }
    // Every anchor was a node it worked with, and its contact was none:
    // it was on the list of peers already.
    let taken = kim.community_anchors(&gardeners).unwrap();
    assert!(taken.len() >= 2 && taken.len() <= 6, "{taken:?}");
    for (anchor, _) in &taken {
        assert!(all.contains(anchor), "{anchor:?}");
    }
    assert_eq!(kim.community_diag().anchors.contacts, 0);
    // Nothing was published meanwhile, so no pull brought her node a
    // record it lacked: the tries of the anchors credited nothing, and
    // noted no day of work.
    assert_eq!(kim.community_work_tables(&gardeners).unwrap(), tables);

    // With 4 usable peers it isn't short. It takes no further anchor.
    let mut hours = 0;
    while peers(&kim, &gardeners).len() < 4 {
        hours += 1;
        assert!(hours <= 24, "{:?}", peers(&kim, &gardeners));
        pass(HOUR);
        rounds(&everyone).await;
    }
    let taken = kim.community_anchors(&gardeners).unwrap().len();
    for _ in 0..6 {
        pass(HOUR);
        rounds(&everyone).await;
    }
    assert_eq!(kim.community_anchors(&gardeners).unwrap().len(), taken);
    assert!(!told(&kim, &gardeners));

    // An anchor that became a peer serves a post her node lacked: that is
    // credited, as any peer's work is.
    let anchor = others(&kim)[0];
    let at = ids.iter().position(|id| *id == anchor).expect("one of six");
    let mut tries = 0;
    while kim.community_work_tables(&gardeners).unwrap() == tables {
        tries += 1;
        assert!(tries <= 60, "nothing credited");
        pass(20 * MINUTE);
        note_at(group[at], &jimmy, gardeners, &format!("Back {tries}"));
        rounds(&[&kim]).await;
        rounds(&group).await;
    }
    osp_proto::clock::reset();
}
