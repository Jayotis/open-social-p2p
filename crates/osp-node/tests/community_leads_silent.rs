//! A node whose peers all stop answering, and one whose clock moves 30
//! days on (ADR 0047, amended 2026-12-22, parts 4 and 5), with real nodes
//! on the simulated network.
//!
//! Alice's node founded Gardeners, and Bob's, Carol's, Dave's and Erin's
//! carry it: the five know each other. Kim subscribed through Alice's
//! node, and her node pulls from all five.
//!
//! What's shown:
//! - **All five go off the network.** Within a few rounds Kim's node has
//!   no node that answered its last pull. It's short at once, and takes
//!   its turn. Its contact and the nodes it worked with are the same five,
//!   on its list of peers already, so there's no anchor to take, and her
//!   owner is told at once: it isn't receiving the community, and the 5
//!   nodes it tried didn't answer or aren't serving it. The words name
//!   none of them.
//! - **The notice stays while they're silent.** An hour on, each is due to
//!   be pulled again. That doesn't make one a node to pull from: the
//!   notice is the same before that round as after it.
//! - **Bob's node comes back.** Her node has had fewer than 4 nodes to
//!   pull from for over 2 hours by then and has nothing else to try, so
//!   her owner is told it receives the community from 1 node only.
//! - **They all come back,** and the notice goes for good.
//! - **Her node's clock moves 30 days on.** Every peer is 14 quiet days
//!   old and goes from the list. In its first round her node is short,
//!   takes her contact and a node it worked with as leads, and tries the
//!   contact in that round. The record of nodes worked with has faded to
//!   a quarter in 30 days, and is kept for 90.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use iroh::EndpointId;
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, SecretKey,
    rpc::{ClientRequest, ShortOfNodes, SubscriptionCondition},
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{found, note_at, ok, start, subscription, switch_off, switch_on};

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// How long an ask of a node that's off the network takes in this test.
const WAIT: Duration = Duration::from_millis(200);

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

/// What `node`'s owner is told of how it reaches `community`: the
/// condition, its words, and what the node saw.
fn told(
    node: &Node,
    community: &CommunityId,
) -> Option<(SubscriptionCondition, String, ShortOfNodes)> {
    let sub = subscription(node, community).expect("subscribed");
    let condition = sub.conditions.iter().copied().find(|c| {
        matches!(
            c,
            SubscriptionCondition::NoNodeToPullFrom | SubscriptionCondition::OneNodeToPullFrom
        )
    });
    assert_eq!(condition.is_some(), sub.short_of_nodes.is_some(), "{sub:?}");
    let words = sub
        .problems
        .iter()
        .find(|p| p.contains("eceiving this community"))
        .cloned();
    assert_eq!(condition.is_some(), words.is_some(), "{sub:?}");
    Some((condition?, words?, sub.short_of_nodes?))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_whose_peers_all_go_silent_tells_its_owner_at_once() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    // A node that's off the network drops what's sent to it: each pull of
    // one would wait out its 10 seconds while the test clock runs days.
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(411);
    let alice = start(root, &net, "Alice").await;
    let bob = start(root, &net, "Bob").await;
    let carol = start(root, &net, "Carol").await;
    let dave = start(root, &net, "Dave").await;
    let erin = start(root, &net, "Erin").await;
    let kim = start(root, &net, "Kim").await;
    let group = [&alice, &bob, &carol, &dave, &erin];
    let everyone = [&alice, &bob, &carol, &dave, &erin, &kim];
    let mut ids = Vec::new();
    for node in group {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let (alices, bobs) = (ids[0], ids[1]);
    let jimmy = SecretKey::generate();

    // Gardeners, on five nodes that all know each other.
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
    while group.iter().any(|n| peers(n, &gardeners).len() < 4) {
        hours += 1;
        assert!(hours < 30, "the five didn't come to know each other");
        pass(HOUR);
        rounds(&group).await;
    }

    // Kim subscribes through Alice's node, and comes to pull from all
    // five. A post an hour, as in a community in use.
    kim.subscribe_community(&gardeners, Some(alices))
        .await
        .unwrap();
    let mut hours = 0;
    while peers(&kim, &gardeners).len() < 5 {
        hours += 1;
        assert!(hours < 30, "{:?}", peers(&kim, &gardeners));
        pass(HOUR);
        note_at(&alice, &jimmy, gardeners, &format!("Hour {hours}"));
        rounds(&everyone).await;
    }
    // A post published at Bob's node reaches hers from his before any
    // other has it: his is then a node hers worked with.
    let mut tries = 0;
    while !kim
        .community_worked_with(&gardeners)
        .unwrap()
        .contains(&bobs)
    {
        tries += 1;
        assert!(tries <= 60, "nothing came from Bob's node");
        pass(20 * MINUTE);
        note_at(&bob, &jimmy, gardeners, &format!("From Bob {tries}"));
        rounds(&[&kim]).await;
        rounds(&group).await;
    }
    assert_eq!(told(&kim, &gardeners), None);
    let anchors = kim.community_diag().anchors;
    assert_eq!((anchors.short_rounds, anchors.turns), (0, 0), "{anchors:?}");

    // All five go off the network. A round every 3 minutes, as a node
    // makes them: within 5 her node has asked each, and none answered.
    // It's short at once, and with no anchor to take its owner is told.
    for id in &ids {
        switch_off(&net, *id, WAIT);
    }
    let mut made = 0;
    while told(&kim, &gardeners).is_none() {
        made += 1;
        assert!(made <= 5, "{:?}", kim.community_diag().anchors);
        pass(3 * MINUTE);
        rounds(&[&kim]).await;
    }
    let (condition, words, seen) = told(&kim, &gardeners).unwrap();
    assert_eq!(condition, SubscriptionCondition::NoNodeToPullFrom);
    assert_eq!(
        words,
        "Not receiving this community. Your node has no node to pull it from. The 5 it tried \
         didn't answer, or aren't serving it. Add a contact."
    );
    assert_eq!((seen.nodes, seen.tried), (0, 5), "{seen:?}");
    for id in &ids {
        assert!(!words.contains(&id.to_string()));
        assert!(!words.contains(&id.fmt_short().to_string()));
    }
    let anchors = kim.community_diag().anchors;
    assert_eq!(
        (
            anchors.turns,
            anchors.turns_empty,
            anchors.contacts,
            anchors.partners
        ),
        (1, 1, 0, 0),
        "{anchors:?}"
    );
    // The five stay on her list: they're asked again each hour.
    assert_eq!(peers(&kim, &gardeners).len(), 5);

    // An hour on each is due to be pulled again. That alone doesn't make
    // one a node to pull from: the notice is there before the round that
    // asks them, and after it.
    pass(HOUR + MINUTE);
    assert_eq!(
        told(&kim, &gardeners).map(|t| t.0),
        Some(SubscriptionCondition::NoNodeToPullFrom)
    );
    for _ in 0..3 {
        rounds(&[&kim]).await;
        assert_eq!(
            told(&kim, &gardeners).map(|t| t.0),
            Some(SubscriptionCondition::NoNodeToPullFrom)
        );
        pass(3 * MINUTE);
    }

    // Bob's node comes back, and answers when it's next asked, an hour
    // after it last didn't. Once her node has had 1 node or none for 2
    // hours, her owner is told it receives the community from 1 node
    // only.
    switch_on(&net, bobs);
    let mut made = 0;
    while told(&kim, &gardeners).map(|t| t.0) != Some(SubscriptionCondition::OneNodeToPullFrom) {
        made += 1;
        assert!(made <= 30, "Bob's node wasn't asked again in 90 minutes");
        pass(3 * MINUTE);
        rounds(&[&kim]).await;
    }
    let (condition, words, seen) = told(&kim, &gardeners).unwrap();
    assert_eq!(condition, SubscriptionCondition::OneNodeToPullFrom);
    assert_eq!(seen.nodes, 1);
    assert!(
        words.starts_with(
            "Receiving this community from 1 node only. Your node has found no other for "
        ),
        "{words}"
    );

    // They all come back. Within 3 hours her node pulls from 4 of them
    // again, and the notice is gone.
    for id in &ids {
        if *id != bobs {
            switch_on(&net, *id);
        }
    }
    // Every node answers from here on, so each gets the 10 seconds a built
    // node gives: on a busy machine an answer takes a while, and isn't to
    // be taken for silence.
    osp_node::community::set_network_wait(Duration::from_secs(10));
    let mut made = 0;
    while told(&kim, &gardeners).is_some() {
        made += 1;
        assert!(made <= 9, "{:?}", told(&kim, &gardeners));
        pass(20 * MINUTE);
        rounds(&everyone).await;
    }
    // Three hours more of rounds: each of the five is asked again an hour
    // after it last didn't answer, and her node's rounds find it with its
    // peers. What it kept of being short is over.
    for _ in 0..9 {
        pass(20 * MINUTE);
        rounds(&everyone).await;
    }

    // Her node's clock moves 30 days on. Its peers are 14 quiet days old
    // and go from the list, and its contact stays her contact. In its
    // first round it's short, takes its contact and a node it worked with
    // as leads, and tries the contact, which serves.
    let before = kim.community_diag().anchors;
    assert!(kim.community_anchors(&gardeners).unwrap().is_empty());
    let worked_with = kim.community_worked_with(&gardeners).unwrap();
    assert!(worked_with.contains(&bobs));
    pass(30 * DAY);
    rounds(&[&kim]).await;
    let anchors = kim.community_diag().anchors;
    assert_eq!(
        (
            anchors.turns - before.turns,
            anchors.contacts - before.contacts,
            anchors.partners - before.partners
        ),
        (1, 1, 1),
        "{anchors:?}"
    );
    let taken: Vec<EndpointId> = kim
        .community_anchors(&gardeners)
        .unwrap()
        .into_iter()
        .map(|(peer, _)| peer)
        .collect();
    assert_eq!(taken.len(), 2);
    assert!(taken.contains(&alices), "her contact: {taken:?}");
    assert!(
        taken
            .iter()
            .any(|t| *t != alices && worked_with.contains(t)),
        "a node it worked with: {taken:?}"
    );
    assert_eq!(kim.community_contacts(&gardeners).unwrap(), [alices]);
    assert_eq!(peers(&kim, &gardeners), [alices]);
    assert_eq!(told(&kim, &gardeners), None, "a lead waits to be tried");
    osp_proto::clock::reset();
}
