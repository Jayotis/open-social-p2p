//! A node whose one contact serves a community and names nobody (ADR 0047,
//! amended 2026-12-22, parts 4 and 5), with real nodes on the simulated
//! network.
//!
//! Alice's node founded Gardeners, and Bob's, Carol's and Dave's carry it:
//! the four know each other. Erin's node founded Birds, and no other node
//! carries it.
//!
//! Kim subscribes to both, each through one contact:
//! - **Gardeners through a node that has peers and names none.** The test
//!   runs it: a stand-in that passes a request for records on to Alice's
//!   node, puts every introduction off and answers a request for referrals
//!   with an empty list.
//! - **Birds through Erin's node,** which has no other peer to name.
//!
//! Kim's node can't tell the two apart, and isn't to guess. What's shown:
//! - for 2 hours it isn't short of leads, tries nothing, and its owner is
//!   told nothing;
//! - after them it is, in both communities, and with no other contact or
//!   partner to try its owner is told the same of both: it receives the
//!   community from 1 node only, and has found no other for 2 hours. The
//!   words name no node;
//! - Kim then gives Bob's node as a second contact for Gardeners. It's
//!   tried in the next round, and the notice goes with it: her node pulls
//!   from 2. Within a day it has 3 peers other than its first contact,
//!   with nothing published to help: a node short of leads repeats the ask
//!   a new peer left unanswered after a pull that brought nothing. Birds
//!   keeps its notice;
//! - no anchor is tried once Gardeners has 4 usable peers;
//! - her contacts are listed for her, and she can take one off: a node the
//!   community is pulled from stays a peer.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use iroh::EndpointId;
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, SecretKey,
    clock::now_ms,
    rpc::{ClientRequest, ClientResponse, ShortOfNodes, SubscriptionCondition},
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{StandIn, found, ok, start, subscription};

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;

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
async fn a_contact_that_names_nobody_leaves_its_node_short_after_2_hours() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(409);
    let alice = start(root, &net, "Alice").await;
    let bob = start(root, &net, "Bob").await;
    let carol = start(root, &net, "Carol").await;
    let dave = start(root, &net, "Dave").await;
    let erin = start(root, &net, "Erin").await;
    let kim = start(root, &net, "Kim").await;
    let group = [&alice, &bob, &carol, &dave];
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
    // Birds, on Erin's node alone.
    let birds = found(&erin, "Birds", &[jimmy.public()]).await;

    // Kim subscribes to each through one node.
    let quiet = StandIn::start(&net, alices).await;
    kim.subscribe_community(&gardeners, Some(quiet.id()))
        .await
        .unwrap();
    kim.subscribe_community(&birds, Some(erins)).await.unwrap();
    assert_eq!(peers(&kim, &gardeners), [quiet.id()]);
    assert_eq!(peers(&kim, &birds), [erins]);
    assert_eq!(kim.community_contacts(&gardeners).unwrap(), [quiet.id()]);
    assert_eq!(
        subscription(&kim, &birds).expect("Birds").contacts,
        [erins],
        "her contacts are listed for her"
    );

    // Two hours of rounds, 10 minutes apart. Each contact serves, and
    // names nobody. Kim's node isn't short of leads: it tries nothing, and
    // its owner is told nothing.
    let everyone = [&alice, &bob, &carol, &dave, &erin, &kim];
    let began = now_ms();
    rounds(&everyone).await;
    while now_ms() < began + 100 * MINUTE {
        pass(10 * MINUTE);
        rounds(&everyone).await;
        for community in [&gardeners, &birds] {
            assert_eq!(peers(&kim, community).len(), 1);
            assert_eq!(told(&kim, community), None);
        }
        let anchors = kim.community_diag().anchors;
        assert_eq!((anchors.short_rounds, anchors.turns), (0, 0), "{anchors:?}");
    }

    // Past the 2 hours it is short, in both. It has no other contact, and
    // the only node it worked with is the one it pulls from: nothing to
    // try. Its owner is told what it saw, the same of both.
    pass(began + 2 * HOUR + MINUTE - now_ms());
    rounds(&[&kim]).await;
    let anchors = kim.community_diag().anchors;
    assert_eq!(
        (
            anchors.turns,
            anchors.turns_empty,
            anchors.contacts,
            anchors.partners
        ),
        (2, 2, 0, 0),
        "{anchors:?}"
    );
    let of_gardeners = told(&kim, &gardeners).expect("a notice for Gardeners");
    let of_birds = told(&kim, &birds).expect("a notice for Birds");
    assert_eq!(of_gardeners.0, SubscriptionCondition::OneNodeToPullFrom);
    assert_eq!(
        of_gardeners.1,
        "Receiving this community from 1 node only. Your node has found no other for 2 hours. \
         Add a contact."
    );
    assert_eq!((of_gardeners.2.nodes, of_gardeners.2.tried), (1, 0));
    assert!((2 * HOUR..2 * HOUR + 10 * MINUTE).contains(&of_gardeners.2.for_ms));
    // The same state and the same words, whatever the contact's reason.
    assert_eq!((of_birds.0, &of_birds.1), (of_gardeners.0, &of_gardeners.1));
    assert_eq!(
        (of_birds.2.nodes, of_birds.2.tried),
        (of_gardeners.2.nodes, of_gardeners.2.tried)
    );
    // They name no node, and say nothing of any.
    for node in [quiet.id(), erins, alices] {
        for words in [&of_gardeners.1, &of_birds.1] {
            assert!(!words.contains(&node.to_string()));
            assert!(!words.contains(&node.fmt_short().to_string()));
        }
    }
    for never in ["knows", "cut off", "isolated"] {
        assert!(!of_gardeners.1.contains(never));
    }

    // Kim gives Bob's node as a second contact for Gardeners. It's tried
    // in her node's next round, and serves.
    let second = ClientRequest::CommunityContact {
        community: gardeners,
        endpoint: bobs,
    };
    ok(&kim, second).await;
    assert_eq!(
        kim.community_contacts(&gardeners).unwrap(),
        [quiet.id(), bobs]
    );
    // Until it has served, her node still has 1 node, and says so.
    assert_eq!(
        told(&kim, &gardeners).map(|t| t.0),
        Some(SubscriptionCondition::OneNodeToPullFrom)
    );
    rounds(&[&kim]).await;
    assert_eq!(peers(&kim, &gardeners).len(), 2);
    assert!(peers(&kim, &gardeners).contains(&bobs));
    // With 2 nodes her owner is told nothing. Her node is still short of
    // leads, and goes on.
    assert_eq!(told(&kim, &gardeners), None);
    // Within a day she has 3 peers other than her first contact. Bob's
    // node named nobody when hers first asked: it hadn't pulled from hers.
    // It takes her introduction and pulls from hers. Nothing is published,
    // so no pull of hers brings a record. Her node is short of leads and
    // Bob's is new to it, so it repeats its ask an hour on, after a pull
    // that brought nothing, and gets the names.
    let others = |kim: &Node| {
        peers(kim, &gardeners)
            .into_iter()
            .filter(|p| *p != quiet.id())
            .count()
    };
    let quietly = kim.community_diag().asks.quiet;
    let mut hours = 0;
    while others(&kim) < 3 {
        hours += 1;
        assert!(hours <= 24, "{} peers other than the first", others(&kim));
        pass(HOUR);
        rounds(&[&kim]).await;
        rounds(&group).await;
        assert_eq!(told(&kim, &gardeners), None);
    }
    assert!(
        kim.community_diag().asks.quiet > quietly,
        "the names came by a repeated ask"
    );
    println!("3 peers other than the first contact {hours} hours after the second was given");
    // No anchor was taken for Gardeners at any time: the second contact
    // was hers to give.
    rounds(&[&kim]).await;
    assert_eq!(told(&kim, &gardeners), None);
    assert!(kim.community_anchors(&gardeners).unwrap().is_empty());
    let anchors = kim.community_diag().anchors;
    assert_eq!((anchors.contacts, anchors.partners), (0, 0), "{anchors:?}");

    // Birds still comes from 1 node only, and its notice says for how
    // long.
    let of_birds = told(&kim, &birds).expect("a notice for Birds");
    assert_eq!(of_birds.0, SubscriptionCondition::OneNodeToPullFrom);
    assert_eq!(of_birds.2.nodes, 1);
    assert!(of_birds.2.for_ms >= 3 * HOUR, "{of_birds:?}");
    assert!(of_birds.1.starts_with(
        "Receiving this community from 1 node only. Your node has found no other for "
    ));

    // She takes her first contact off Gardeners' contacts. Her node still
    // pulls from it: it's on that list by what it served.
    let off = ClientRequest::CommunityContactRemove {
        community: gardeners,
        endpoint: quiet.id(),
    };
    ok(&kim, off.clone()).await;
    assert_eq!(kim.community_contacts(&gardeners).unwrap(), [bobs]);
    assert!(peers(&kim, &gardeners).contains(&quiet.id()));
    let again = kim.handle(off).await;
    assert!(
        matches!(&again, ClientResponse::Error { message } if message.contains("isn't one of")),
        "{again:?}"
    );
    osp_proto::clock::reset();
}
