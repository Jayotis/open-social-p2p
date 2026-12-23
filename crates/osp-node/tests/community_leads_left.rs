//! What a node keeps of one that has left a community, and for how long
//! (ADR 0047, amended 2026-12-22, parts 2 and 4), with real nodes on the
//! simulated network and nothing but ordinary rounds.
//!
//! Kim's node pulls Gardeners from Alice's, Bob's, Carol's, Dave's and
//! Erin's. Lee's pulls Birds from Alice's and Bob's, which are all that
//! carry it. Both came in through Bob's node, so it's their contact, and
//! a node theirs worked with too. Bob unsubscribes from both communities,
//! and his node stays on. Each of the two asks it three times more, the
//! last 7 days after its first answer without the community, and drops it.
//! From that answer on it's left alone for 30 days.
//!
//! What's shown:
//! - **Lee's node is short of leads all that time,** with only Alice's to
//!   pull from. Lee takes Bob's off the contacts, and for the rest of the
//!   30 days nothing is asked of it, though it's among the nodes Lee's
//!   worked with and those are taken when a turn comes. Once they're over
//!   it's taken as one of them, asked once, and left alone again.
//! - **Kim's node has four others and never needs an anchor.** What it
//!   kept of Bob's answer goes in its first round after the 30 days.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::CommunityDecision,
    simnet::{Link, SimNet},
};
use osp_proto::{CommunityId, clock::now_ms, rpc::ClientRequest};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{found, ok};

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// A node whose asks are recorded.
async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_community_decisions: true,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

/// `ms` pass, and each of `nodes` makes a round.
async fn round_after(ms: i64, nodes: &[&Node]) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
    for node in nodes {
        node.pull_communities().await.unwrap();
    }
}

/// The nodes `node` can pull `community` from.
fn peers(node: &Node, community: &CommunityId) -> Vec<EndpointId> {
    node.community_peers(community).unwrap().0
}

/// When `node` asked `peer` for anything since the last look: a pull, a
/// recheck, or a try.
fn asks(node: &Node, peer: EndpointId) -> Vec<i64> {
    node.take_community_decisions()
        .into_iter()
        .filter_map(|d| match d {
            CommunityDecision::Pulled { peer: p, at_ms, .. } if p == peer => Some(at_ms),
            _ => None,
        })
        .collect()
}

/// How many nodes `node` keeps an anchor's record of.
fn kept(node: &Node) -> u64 {
    let rows = node.community_table_rows().unwrap();
    let anchors = rows.into_iter().find(|(t, _)| t == "community_anchors");
    anchors.expect("the table of anchors").1
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_left_is_left_alone_for_30_days_and_then_forgotten() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(417);
    let alice = start(root, &net, "Alice").await;
    let bob = start(root, &net, "Bob").await;
    let carol = start(root, &net, "Carol").await;
    let dave = start(root, &net, "Dave").await;
    let erin = start(root, &net, "Erin").await;
    let kim = start(root, &net, "Kim").await;
    let lee = start(root, &net, "Lee").await;
    let mut ids = Vec::new();
    for node in [&alice, &bob, &carol, &dave, &erin] {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let (alices, bobs) = (ids[0], ids[1]);

    let gardeners = found(&alice, "Gardeners", &[]).await;
    let birds = found(&alice, "Birds", &[]).await;
    for (node, community) in [
        (&bob, gardeners),
        (&bob, birds),
        (&carol, gardeners),
        (&dave, gardeners),
        (&erin, gardeners),
    ] {
        node.subscribe_community(&community, Some(alices))
            .await
            .unwrap();
    }
    // Kim and Lee come in through Bob's node, and give the others.
    for (node, community, others) in [
        (&kim, gardeners, [&[alices], &ids[2..]].concat()),
        (&lee, birds, vec![alices]),
    ] {
        node.subscribe_community(&community, Some(bobs))
            .await
            .unwrap();
        for endpoint in others {
            let give = ClientRequest::CommunityContact {
                community,
                endpoint,
            };
            ok(node, give).await;
        }
    }
    for _ in 0..5 {
        round_after(3 * MINUTE, &[&kim, &lee]).await;
    }
    assert_eq!(peers(&kim, &gardeners).len(), 5);
    assert_eq!(peers(&lee, &birds).len(), 2);
    for (node, community) in [(&kim, gardeners), (&lee, birds)] {
        assert_eq!(node.community_contacts(&community).unwrap()[0], bobs);
        let worked_with = node.community_worked_with(&community).unwrap();
        assert!(worked_with.contains(&bobs), "{worked_with:?}");
    }

    // Bob leaves both. Four rounds a day: his answers without the
    // community take him off their lists within 9 days.
    for community in [gardeners, birds] {
        ok(&bob, ClientRequest::CommunityUnsubscribe { community }).await;
    }
    let mut left = [0; 2];
    let mut made = 0;
    while peers(&kim, &gardeners).contains(&bobs) || peers(&lee, &birds).contains(&bobs) {
        made += 1;
        assert!(made <= 9 * 4, "Bob's node is still on a list");
        round_after(6 * HOUR, &[&kim, &lee]).await;
        for (last, node) in left.iter_mut().zip([&kim, &lee]) {
            *last = asks(node, bobs).last().copied().unwrap_or(*last);
        }
    }
    let [kims_last, lees_last] = left;
    assert_eq!((kept(&kim), kept(&lee)), (1, 1));

    // Lee takes Bob's node off the contacts. Kim leaves it on hers.
    let remove = ClientRequest::CommunityContactRemove {
        community: birds,
        endpoint: bobs,
    };
    ok(&lee, remove).await;
    assert_eq!(lee.community_contacts(&birds).unwrap(), [alices]);
    assert!(lee.community_worked_with(&birds).unwrap().contains(&bobs));

    // For 30 days nobody asks Bob's node for anything, and what's kept of
    // it is kept.
    while now_ms() + 6 * HOUR < kims_last.min(lees_last) + 30 * DAY {
        round_after(6 * HOUR, &[&kim, &lee]).await;
        assert_eq!(asks(&kim, bobs), [0; 0]);
        assert_eq!(asks(&lee, bobs), [0; 0], "asked before its 30 days");
    }
    assert_eq!((kept(&kim), kept(&lee)), (1, 1));
    let turns = lee.community_diag().anchors;
    assert!(turns.turns >= 30, "Lee's node took its turns: {turns:?}");
    assert_eq!(turns.turns_empty, turns.turns, "{turns:?}");

    // They're over. Kim's node forgets Bob's in its next round. It had its
    // peers all along, and never took a turn.
    round_after(6 * HOUR + MINUTE, &[&kim]).await;
    assert_eq!(kept(&kim), 0, "cleared by an ordinary round");
    assert_eq!(asks(&kim, bobs), [0; 0]);
    let turns = kim.community_diag().anchors;
    assert_eq!((turns.short_rounds, turns.turns), (0, 0), "{turns:?}");
    assert_eq!(peers(&kim, &gardeners).len(), 4);

    // Lee's takes Bob's in its next turn, as a node it worked with. It
    // doesn't carry Birds, and is left alone again.
    let mut asked = Vec::new();
    for _ in 0..3 * 4 {
        round_after(6 * HOUR, &[&lee]).await;
        asked.extend(asks(&lee, bobs));
    }
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0] >= lees_last + 30 * DAY);
    let turns = lee.community_diag().anchors;
    assert_eq!((turns.contacts, turns.partners), (0, 1), "{turns:?}");
    assert_eq!(kept(&lee), 1);
    osp_proto::clock::reset();
}
