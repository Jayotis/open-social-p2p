//! Two nodes that know only each other, one of them holding one other
//! contact (ADR 0047, amended 2026-12-22, part 4), with real nodes on the
//! simulated network. No post is written anywhere in this test.
//!
//! Alice's node founded Gardeners, and Bob's, Carol's and Dave's carry it:
//! the four know each other. Lee subscribed through Bob's node, and Kim
//! through Lee's. Bob's node then went off the network for 15 days, before
//! it had named anyone to Lee's.
//!
//! What's shown:
//! - **While Bob's node is away** Lee's node pulls from Kim's, and Kim's
//!   from Lee's. Each has no anchor it can take, and each owner is told
//!   the community comes from 1 node only. After 14 days without an answer
//!   Bob's node goes from Lee's list of peers. It stays Lee's contact.
//! - **Bob's node comes back.** Nobody tells Lee's node. It tries its
//!   contact when its own schedule has it: within 24 hours and a fifth,
//!   the longest wait between two turns.
//! - **From that try both recover within two days.** Bob's node serves,
//!   takes Lee's introduction, and names nobody at first: it hasn't pulled
//!   from Lee's. Lee's node is short of leads and Bob's is new to it, so
//!   it repeats its ask an hour on, after a pull that brought nothing, and
//!   has 3 peers other than Kim's within hours. Kim's node asks Lee's for
//!   referrals once a day, as every node asks a peer of long standing, and
//!   has 3 other than Lee's within a day of that. Neither owner is told
//!   anything once its node pulls from 2.
//!
//! Counted from Bob's return, Lee's node is within the two days in every
//! case, and Kim's when the wait for Lee's turn and the wait for her own
//! daily ask don't both fall long: the first is up to 29 hours and the
//! second up to a day, neither of them new.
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
use stand_in::{found, ok, start, subscription, switch_off, switch_on};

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
            SubscriptionCondition::NoNodeToPullFrom | SubscriptionCondition::OneNodeToPullFrom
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

    // 15 days, a round every 6 hours, and nothing published. Kim's node
    // introduces itself to Lee's after a day's check of the founding
    // record, and Lee's comes to pull from it. Each has 1 node that
    // answers, and no anchor it can take: each owner is told so.
    for _ in 0..15 * 4 {
        pass(6 * HOUR);
        rounds(&pair).await;
    }
    for node in pair {
        assert_eq!(
            told(node, &gardeners),
            Some(SubscriptionCondition::OneNodeToPullFrom)
        );
    }
    // The two know only each other. Bob's node is Lee's contact still.
    assert_eq!(peers(&lee, &gardeners), [kims]);
    assert_eq!(peers(&kim, &gardeners), [lees]);
    assert_eq!(lee.community_contacts(&gardeners).unwrap(), [bobs]);
    assert_eq!(kim.community_contacts(&gardeners).unwrap(), [lees]);

    // Bob's node comes back. Nothing is published, and nobody tells Lee's
    // node.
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
    // A round an hour. `reached` is the hour Lee's node first pulled from
    // its contact again, and the other two the hours each node first had
    // 3 peers other than its partner in the pair.
    let (mut reached, mut lees_done, mut kims_done) = (None, None, None);
    let mut hours = 0;
    while lees_done.is_none() || kims_done.is_none() {
        hours += 1;
        pass(HOUR);
        rounds(&pair).await;
        rounds(&group).await;
        if peers(&lee, &gardeners).contains(&bobs) {
            reached.get_or_insert(hours);
        }
        if others(&lee, kims) >= 3 {
            lees_done.get_or_insert(hours);
        }
        if others(&kim, lees) >= 3 {
            kims_done.get_or_insert(hours);
        }
        // Lee's node tries its contact by its own schedule: its turns are
        // 24 hours apart by now, each varied by a fifth.
        assert!(
            reached.is_some() || hours <= 30,
            "Lee's node hasn't tried its contact in {hours} hours"
        );
        // From that try, two days for both.
        if let Some(reached) = reached {
            assert!(
                hours <= reached + 48,
                "Lee's has {} and Kim's {}, {} hours after Lee's node reached its contact",
                others(&lee, kims),
                others(&kim, lees),
                hours - reached
            );
        }
        // Lee's node is within two days of Bob's return in every case.
        assert!(
            lees_done.is_some() || hours <= 48,
            "Lee's has {}",
            others(&lee, kims)
        );
    }
    let (reached, lees_done, kims_done) =
        (reached.unwrap(), lees_done.unwrap(), kims_done.unwrap());
    // Lee's node had its names within hours of reaching its contact, by
    // the ask it repeated after a pull that brought nothing: without it
    // they'd have come with the next day's check.
    assert!(lees_done <= reached + 12, "{reached} {lees_done}");
    assert!(lee.community_diag().asks.quiet >= 1);
    println!(
        "hours after Bob's return: Lee's node reached it at {reached}, had its peers at \
         {lees_done}; Kim's at {kims_done}"
    );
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
