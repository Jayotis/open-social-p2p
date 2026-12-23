//! Communities where nothing is published (ADR 0047, amended 2026-12-22,
//! parts 4 and 5), with real nodes on the simulated network. No post is
//! written anywhere in this test.
//!
//! **A second contact.** Alice's node founded Gardeners, and Bob's,
//! Carol's and Dave's carry it: the four know each other. Kim subscribes
//! through a node that serves the community and names nobody, and gives
//! Bob's node as a second contact at once. Bob's node names nobody the
//! first time it's asked: it hasn't pulled from hers yet. No pull brings
//! her node a record, so the ask it left unanswered would wait for the
//! next day's check of the founding record. Two hours on her node is
//! short of leads, and repeats the ask after a pull that brought nothing.
//! She has 3 peers other than her first contact within a day.
//!
//! **A community of three.** Erin's node founded Birds. Before anyone
//! subscribes it has nobody to pull from, and its owner is told nothing:
//! it founded the community. Frank's and Kim's nodes then subscribe
//! through hers. Each of the three has the 2 others to pull from, so each
//! is short of leads for good. Over six days:
//! - once each pulls from 2, which in a community that holds nothing but
//!   its founding record takes until the second day, no owner is told
//!   anything;
//! - each node's turns come, and take nothing: its contact is its peer;
//! - no ask is repeated after a pull that brought nothing once a peer is
//!   over a day old. What a node asks in its sixth day is what it asked
//!   before this was built: each peer once, after the day's check.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use iroh::EndpointId;
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, SecretKey,
    rpc::{ClientRequest, SubscriptionCondition},
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{StandIn, found, ok, start, subscription};

const HOUR: i64 = 60 * 60 * 1000;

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

/// Whether `node`'s owner is told anything of how it reaches `community`.
fn told(node: &Node, community: &CommunityId) -> bool {
    let sub = subscription(node, community).expect("subscribed");
    sub.short_of_nodes.is_some()
        || sub.conditions.iter().any(|c| {
            matches!(
                c,
                SubscriptionCondition::NoNodeToPullFrom | SubscriptionCondition::OneNodeToPullFrom
            )
        })
}

#[tokio::test(flavor = "multi_thread")]
async fn with_nothing_published_a_second_contact_brings_peers_and_three_nodes_ask_no_more() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(413);
    let alice = start(root, &net, "Alice").await;
    let bob = start(root, &net, "Bob").await;
    let carol = start(root, &net, "Carol").await;
    let dave = start(root, &net, "Dave").await;
    let erin = start(root, &net, "Erin").await;
    let frank = start(root, &net, "Frank").await;
    let kim = start(root, &net, "Kim").await;
    let group = [&alice, &bob, &carol, &dave];
    let everyone = [&alice, &bob, &carol, &dave, &kim];
    let mut ids = Vec::new();
    for node in group {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let (alices, bobs) = (ids[0], ids[1]);
    let erins = erin.media_addr().await.unwrap().id;
    let jimmy = SecretKey::generate();

    // Gardeners, on four nodes that all know each other.
    let gardeners = found(&alice, "Gardeners", &[jimmy.public()]).await;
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
    while group.iter().any(|n| peers(n, &gardeners).len() < 3) {
        hours += 1;
        assert!(hours < 20, "the four didn't come to know each other");
        pass(HOUR);
        rounds(&group).await;
    }

    // Kim subscribes through a node that names nobody, and gives Bob's
    // node as a second contact. It's tried in her node's next round.
    let quiet = StandIn::start(&net, alices).await;
    kim.subscribe_community(&gardeners, Some(quiet.id()))
        .await
        .unwrap();
    let second = ClientRequest::CommunityContact {
        community: gardeners,
        endpoint: bobs,
    };
    ok(&kim, second).await;
    rounds(&[&kim]).await;
    assert_eq!(peers(&kim, &gardeners).len(), 2);

    // Nothing is published. A round an hour, for every node. She has 3
    // peers other than her first contact within a day, and her owner is
    // told nothing: her node pulls from 2 from the start.
    let others = |kim: &Node| {
        peers(kim, &gardeners)
            .into_iter()
            .filter(|p| *p != quiet.id())
            .count()
    };
    let mut hours = 0;
    while others(&kim) < 3 {
        hours += 1;
        assert!(hours <= 24, "{} peers other than the first", others(&kim));
        pass(HOUR);
        rounds(&everyone).await;
        assert!(!told(&kim, &gardeners));
    }
    // The names came by an ask repeated after a pull that brought nothing,
    // and no anchor was tried: the second contact was the owner's to give.
    let asks = kim.community_diag().asks;
    assert!(asks.quiet >= 1, "{asks:?}");
    println!("3 peers other than the first contact {hours} hours after subscribing");
    let anchors = kim.community_diag().anchors;
    assert_eq!((anchors.contacts, anchors.partners), (0, 0), "{anchors:?}");

    // Birds. Erin's node founded it and nobody else carries it: it has no
    // node to pull from, its rounds find it short with nothing to take,
    // and its owner is told nothing.
    let birds = found(&erin, "Birds", &[jimmy.public()]).await;
    for _ in 0..3 {
        pass(HOUR);
        rounds(&[&erin]).await;
        assert!(!told(&erin, &birds));
    }
    assert!(erin.community_diag().anchors.turns_empty >= 1);
    // Frank's and Kim's nodes subscribe through hers.
    let three = [&erin, &frank, &kim];
    for node in &three[1..] {
        node.subscribe_community(&birds, Some(erins)).await.unwrap();
    }
    // Six days, a round an hour. Each node's asks are counted at the end
    // of each day: `asked` of every community, and those repeated after a
    // pull that brought nothing.
    let mut by_day = Vec::new();
    for day in 0..6 {
        for _hour in 0..24 {
            pass(HOUR);
            rounds(&three).await;
            // From the third day each pulls from 2, and no owner is told
            // anything, at any hour.
            for node in three {
                assert!(day < 2 || !told(node, &birds));
            }
        }
        by_day.push(three.map(|node| {
            let asks = node.community_diag().asks;
            (asks.asked, asks.quiet)
        }));
    }
    for node in three {
        assert_eq!(peers(node, &birds).len(), 2, "each pulls from the 2 others");
        assert!(!told(node, &birds));
    }
    // Erin's and Frank's nodes carry Birds alone. Each is short of leads
    // for good: its turns came, and took nothing.
    for node in [&erin, &frank] {
        let anchors = node.community_diag().anchors;
        assert!(anchors.turns >= 4, "{anchors:?}");
        assert_eq!((anchors.contacts, anchors.partners), (0, 0), "{anchors:?}");
    }
    // After the fourth day, when every peer is over a day old, nothing is
    // asked after a pull that brought nothing: not on the fifth day, and
    // not on the sixth.
    for (node, name) in [(0, "Erin"), (1, "Frank"), (2, "Kim")] {
        let quiet_by_day: Vec<u64> = by_day.iter().map(|day| day[node].1).collect();
        assert_eq!(
            quiet_by_day[3], quiet_by_day[5],
            "{name}'s node: {quiet_by_day:?}"
        );
    }
    // What Erin's and Frank's nodes ask on the sixth day is each of
    // their 2 peers once, after the day's check of the founding record.
    for (node, name) in [(0, "Erin"), (1, "Frank")] {
        let asked = by_day[5][node].0 - by_day[4][node].0;
        assert_eq!(asked, 2, "{name}'s node on the sixth day: {by_day:?}");
    }
    osp_proto::clock::reset();
}
