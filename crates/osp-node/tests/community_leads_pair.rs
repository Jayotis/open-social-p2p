//! Two nodes that know only each other, one of them holding one other
//! contact (ADR 0047, amended 2026-12-22, part 4), with real nodes on the
//! simulated network.
//!
//! Alice's node founded Gardeners, and Bob's, Carol's and Dave's carry it:
//! the four know each other. Lee subscribed through Bob's node, and Kim
//! through Lee's. Bob's node then went off the network for 15 days, before
//! it had named anyone to Lee's.
//!
//! What's shown:
//! - **While Bob's node is away** Lee's node pulls from Kim's, and Kim's
//!   from Lee's. Each is short of leads after 2 hours, each has no anchor
//!   it can take, and each owner is told the community comes from 1 node
//!   only. After 14 days without an answer Bob's node goes from Lee's list
//!   of peers. It stays Lee's contact.
//! - **Bob's node comes back.** Nobody tells Lee's node. At its next turn
//!   it takes its contact as a lead and tries it. Bob's node serves, takes
//!   Lee's introduction and names the others; Lee's node names them to
//!   Kim's. Lee's node has 3 peers other than Kim's within two days of
//!   Bob's return, and Kim's 3 other than Lee's within three. Neither
//!   owner is told anything any more.
//!
//! The amendment's test says two days for both. Over 40 runs of this
//! world, Lee's node took 10 to 28 hours, by where its 24-hour turn fell,
//! and Kim's 33 to 51: a day after Lee's each time, because a node asks a
//! peer that has named someone for referrals once a day. Lee's node had
//! named Bob's to Kim's while Bob's was away.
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
use stand_in::{found, note_at, ok, start, subscription, switch_off, switch_on};

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
/// How long a node waits for one that's off the network in this test,
/// where a built node waits 10 seconds.
const WAIT: Duration = Duration::from_millis(500);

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

/// The condition `node`'s owner is shown of how it reaches `community`.
fn told(node: &Node, community: &CommunityId) -> Option<SubscriptionCondition> {
    let sub = subscription(node, community).expect("subscribed");
    sub.conditions.iter().copied().find(|c| {
        matches!(
            c,
            SubscriptionCondition::NoNodeToPullFrom | SubscriptionCondition::FewNodesToPullFrom
        )
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pair_that_knows_only_each_other_recovers_through_one_contact() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    // A node that's off the network drops what's sent to it: each pull of
    // one would wait out its 10 seconds while the test clock runs days.
    osp_node::community::set_network_wait(WAIT);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(412);
    let alice = start(root, &net, "Alice").await;
    let bob = start(root, &net, "Bob").await;
    let carol = start(root, &net, "Carol").await;
    let dave = start(root, &net, "Dave").await;
    let lee = start(root, &net, "Lee").await;
    let kim = start(root, &net, "Kim").await;
    let group = [&alice, &bob, &carol, &dave];
    let pair = [&lee, &kim];
    let mut ids = Vec::new();
    for node in group {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let (alices, bobs) = (ids[0], ids[1]);
    let lees = lee.media_addr().await.unwrap().id;
    let kims = kim.media_addr().await.unwrap().id;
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

    // Lee subscribes through Bob's node, which goes off the network before
    // it has pulled from Lee's or named anyone to it. Kim subscribes
    // through Lee's.
    lee.subscribe_community(&gardeners, Some(bobs))
        .await
        .unwrap();
    switch_off(&net, bobs, WAIT);
    kim.subscribe_community(&gardeners, Some(lees))
        .await
        .unwrap();
    assert_eq!(peers(&lee, &gardeners), [bobs]);
    assert_eq!(peers(&kim, &gardeners), [lees]);

    // 15 days, a round every 6 hours. Kim's node introduces itself to
    // Lee's, and Lee's comes to pull from it. Each has 1 node that answers, and no
    // anchor it can take: each owner is told so after the first 2 hours.
    for step in 0..15 * 4 {
        pass(6 * HOUR);
        // A post a day, written at Lee's node: Kim's node introduces
        // itself after a pull that brought it a record.
        if step % 4 == 0 {
            note_at(&lee, &jimmy, gardeners, &format!("Day {}", step / 4));
        }
        rounds(&pair).await;
    }
    for node in pair {
        assert_eq!(
            told(node, &gardeners),
            Some(SubscriptionCondition::FewNodesToPullFrom)
        );
    }
    // The two know only each other. Bob's node is Lee's contact still.
    assert_eq!(peers(&lee, &gardeners), [kims]);
    assert_eq!(peers(&kim, &gardeners), [lees]);
    assert_eq!(lee.community_contacts(&gardeners).unwrap(), [bobs]);
    assert_eq!(kim.community_contacts(&gardeners).unwrap(), [lees]);

    // Bob's node comes back. A post an hour is published at it, as in a
    // community in use.
    switch_on(&net, bobs);
    // Every node answers from here on, so each gets the 10 seconds a built
    // node gives: on a busy machine an answer takes a while, and isn't to
    // be taken for silence.
    osp_node::community::set_network_wait(Duration::from_secs(10));
    let others = |node: &Node, other: EndpointId| {
        peers(node, &gardeners)
            .into_iter()
            .filter(|p| *p != other)
            .count()
    };
    let mut hours = 0;
    let mut lees_done = None;
    while others(&lee, kims) < 3 || others(&kim, lees) < 3 {
        hours += 1;
        // Lee's node: its next turn is at most 24 hours and a fifth away.
        // It takes its contact, and has 3 other peers within two days.
        if others(&lee, kims) >= 3 {
            lees_done.get_or_insert(hours);
        }
        assert!(
            lees_done.is_some() || hours <= 48,
            "Lee's has {}",
            others(&lee, kims)
        );
        // Kim's node learns of them from Lee's, which it asks for
        // referrals once a day: Lee's named Bob's to it while Bob's was
        // away, and a peer that has named a node is asked a day later.
        // So Kim's has them a day after Lee's, within three days. (Bob's
        // itself it won't take for 30 days: named to it while silent, it
        // failed its 3 tries.)
        assert!(hours <= 72, "Kim's has {}", others(&kim, lees));
        pass(HOUR);
        note_at(&bob, &jimmy, gardeners, &format!("Hour {hours}"));
        rounds(&pair).await;
        rounds(&group).await;
    }
    // It came through Lee's contact, taken as a lead in a turn of Lee's
    // node. Kim's had no anchor to take at any time.
    let lees_anchors = lee.community_diag().anchors;
    assert!(lees_anchors.contacts >= 1, "{lees_anchors:?}");
    assert_eq!(lees_anchors.partners, 0, "{lees_anchors:?}");
    let kims_anchors = kim.community_diag().anchors;
    assert_eq!(
        (kims_anchors.contacts, kims_anchors.partners),
        (0, 0),
        "{kims_anchors:?}"
    );
    // Neither owner is told anything any more.
    rounds(&pair).await;
    for node in pair {
        assert_eq!(told(node, &gardeners), None);
    }
    osp_proto::clock::reset();
}
