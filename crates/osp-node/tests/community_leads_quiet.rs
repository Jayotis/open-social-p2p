//! A second contact in a community where nothing is published (ADR 0047,
//! amended 2026-12-22, part 4), with real nodes on the simulated network.
//!
//! Alice's node founded Gardeners, and Bob's, Carol's and Dave's carry it:
//! the four know each other. Kim subscribed through a node that serves the
//! community and names nobody, and gives Bob's node as a second contact.
//!
//! `community_leads_contact` shows the same in a community in use: Kim's
//! node has 3 peers other than her first contact within 4 hours. This is
//! the slowest case of it. A node asks a peer for referrals after a pull
//! that brought it a record. Bob's node names nobody the first time: it
//! hasn't pulled from Kim's yet. With nothing published, no pull brings a
//! record until the next day's check of the founding record, so the names
//! come a day after the contact was given, and the peers after them: 3
//! peers other than the first within 30 hours, where the amendment's test
//! says a day. Nothing is tried as an anchor meanwhile: the second contact
//! was the owner's to give.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use iroh::EndpointId;
use osp_node::{Node, simnet::SimNet};
use osp_proto::{CommunityId, SecretKey, rpc::ClientRequest};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{StandIn, found, ok, start};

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

#[tokio::test(flavor = "multi_thread")]
async fn with_nothing_published_a_second_contacts_names_come_the_next_day() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(413);
    let alice = start(root, &net, "Alice").await;
    let bob = start(root, &net, "Bob").await;
    let carol = start(root, &net, "Carol").await;
    let dave = start(root, &net, "Dave").await;
    let kim = start(root, &net, "Kim").await;
    let group = [&alice, &bob, &carol, &dave];
    let everyone = [&alice, &bob, &carol, &dave, &kim];
    let mut ids = Vec::new();
    for node in group {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let (alices, bobs) = (ids[0], ids[1]);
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

    // Nothing is published. A round an hour, for every node.
    let others = |kim: &Node| {
        peers(kim, &gardeners)
            .into_iter()
            .filter(|p| *p != quiet.id())
            .count()
    };
    let mut hours = 0;
    while others(&kim) < 3 {
        hours += 1;
        assert!(hours <= 30, "{} peers other than the first", others(&kim));
        pass(HOUR);
        rounds(&everyone).await;
    }
    let anchors = kim.community_diag().anchors;
    assert_eq!((anchors.contacts, anchors.partners), (0, 0), "{anchors:?}");
    osp_proto::clock::reset();
}
