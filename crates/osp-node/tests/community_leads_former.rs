//! A former subscriber who subscribes again with no contact (ADR 0047,
//! amended 2026-12-22, part 3 item 7 and part 4), with real nodes on the
//! simulated network.
//!
//! Alice's node founded Gardeners, and Bob's and Carol's carry it. Kim
//! subscribed through Alice's node, and posts came to her node from
//! Alice's and from Bob's. She unsubscribed.
//!
//! Three days later she subscribes again and names no node. Her node
//! still holds the founding record, so the subscription is active at
//! once, with no peer, no lead and no contact. In its first round it's
//! short of leads at once: it takes the two nodes it worked with as
//! leads, and tries one in that round, which serves and is a peer. The
//! other is tried in the next.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use iroh::EndpointId;
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, SecretKey,
    rpc::{ClientRequest, SubscriptionState},
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{found, note_at, ok, start, subscription};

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

/// The nodes `node` can pull `community` from, and its leads.
fn peers(node: &Node, community: &CommunityId) -> (Vec<EndpointId>, Vec<EndpointId>) {
    node.community_peers(community).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_former_subscriber_with_no_contact_is_short_in_its_first_round() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(414);
    let alice = start(root, &net, "Alice").await;
    let bob = start(root, &net, "Bob").await;
    let carol = start(root, &net, "Carol").await;
    let kim = start(root, &net, "Kim").await;
    let group = [&alice, &bob, &carol];
    let alices = alice.media_addr().await.unwrap().id;
    let bobs = bob.media_addr().await.unwrap().id;
    let jimmy = SecretKey::generate();

    let gardeners = found(&alice, "Gardeners", &[jimmy.public()]).await;
    for node in &group[1..] {
        node.subscribe_community(&gardeners, Some(alices))
            .await
            .unwrap();
    }
    rounds(&group).await;

    // Kim subscribes through Alice's node and gives Bob's as a contact. A
    // post published at each reaches her node from it before any other
    // has it: both are nodes hers worked with.
    kim.subscribe_community(&gardeners, Some(alices))
        .await
        .unwrap();
    let second = ClientRequest::CommunityContact {
        community: gardeners,
        endpoint: bobs,
    };
    ok(&kim, second).await;
    for (node, id) in [(&alice, alices), (&bob, bobs)] {
        let mut tries = 0;
        while !kim.community_worked_with(&gardeners).unwrap().contains(&id) {
            tries += 1;
            assert!(tries <= 60, "nothing came from {id:?}");
            pass(20 * MINUTE);
            note_at(node, &jimmy, gardeners, &format!("Post {tries}"));
            rounds(&[&kim]).await;
            rounds(&group).await;
        }
    }
    let mut worked_with = kim.community_worked_with(&gardeners).unwrap();
    worked_with.sort();
    let mut both = vec![alices, bobs];
    both.sort();
    assert_eq!(worked_with, both);
    assert_eq!(kim.community_diag().anchors.turns, 0);

    // She unsubscribes: the contacts go, and that record stays.
    ok(
        &kim,
        ClientRequest::CommunityUnsubscribe {
            community: gardeners,
        },
    )
    .await;
    assert!(kim.community_contacts(&gardeners).unwrap().is_empty());

    // Three days later she subscribes again and names no node. Active at
    // once, with nothing to pull from and nobody to ask.
    pass(3 * DAY);
    let back = kim.subscribe_community(&gardeners, None).await.unwrap();
    assert_eq!(back.state, SubscriptionState::Active, "{back:?}");
    assert!(back.contacts.is_empty(), "{back:?}");
    assert_eq!(peers(&kim, &gardeners), (vec![], vec![]));
    let sub = subscription(&kim, &gardeners).expect("subscribed");
    assert!(
        sub.short_of_nodes.is_none(),
        "before its first turn: {sub:?}"
    );

    // Its first round: short at once. It takes both nodes it worked with
    // as leads and tries one, which serves.
    rounds(&[&kim]).await;
    let anchors = kim.community_diag().anchors;
    assert_eq!(
        (anchors.turns, anchors.partners, anchors.contacts),
        (1, 2, 0),
        "{anchors:?}"
    );
    let mut taken: Vec<EndpointId> = kim
        .community_anchors(&gardeners)
        .unwrap()
        .into_iter()
        .map(|(peer, _)| peer)
        .collect();
    taken.sort();
    assert_eq!(taken, both);
    let (reachable, leads) = peers(&kim, &gardeners);
    assert_eq!((reachable.len(), leads.len()), (1, 1));
    // A lead waits for its try: her owner is told nothing.
    let sub = subscription(&kim, &gardeners).expect("subscribed");
    assert!(sub.short_of_nodes.is_none(), "{sub:?}");

    // The next round tries the other.
    pass(3 * MINUTE);
    rounds(&[&kim]).await;
    let (mut reachable, leads) = peers(&kim, &gardeners);
    reachable.sort();
    assert_eq!((reachable, leads), (both, vec![]));
    assert_eq!(kim.community_diag().anchors.turns, 1);
    osp_proto::clock::reset();
}
