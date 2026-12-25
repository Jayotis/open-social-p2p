//! An owner whose node has no way into a community is told within 3 hours
//! (ADR 0047, amended 2026-12-22, part 5, as decided 2026-12-23). Kim's
//! node makes a round every 3 minutes, as a built node does, and after each
//! the test reads her subscriptions as her app reads them.
//!
//! Alice's node founded eight communities. Kim's node gets into Tulips
//! through Alice's node itself, and into the others through nodes the test
//! runs. None of those names it any other node:
//!
//! | Community | What Kim's node has | What she's told |
//! | --- | --- | --- |
//! | Gardeners | One contact, which serves, and puts off every introduction | 1 node, once that has lasted 2 hours |
//! | Tulips | Alice's node, and Alice's has only Kim's: a pair | The same, and so is Alice |
//! | Birds | One contact, and two nodes it worked with before, both gone | 1 node, once it has tried both after the 2 hours |
//! | Swifts | Four nodes, and three of them go at once | 1 node, 2 hours after that |
//! | Ferns | One contact, gone | No node, within minutes |
//! | Lichens | One contact, which no longer carries it | The same |
//! | Mosses | One contact, busy whenever it's asked | The same |
//! | Orchids | No contact, and one node it worked with before, gone | The same |
//!
//! She has left Birds and the last four before and subscribes again, so her
//! node holds their founding records and is active in them at once.
//!
//! - **Each is told within the 3 hours,** and those with a node only after
//!   the 2 hours: a newcomer in an ordinary first hour is told nothing.
//! - **Once told it stays told,** round after round, while nothing changes.
//! - **Her Activity has the four that don't arrive at all,** each once (ADR
//!   0048 §5.7), for an app that asks, and only once that has lasted 2
//!   hours: some minutes without a connection aren't worth telling her. One
//!   she still receives, from 1 node, is on its page alone.
//! - **Her node starts again an hour in,** as after an update. The 2 hours
//!   go on from when they began, but for Activity's, which begin again. It
//!   starts again a day later too, and she isn't told anew of the same stop.
//! - **Alice, who founded them,** is told nothing of a community nobody
//!   else carries, and nothing false when Kim's node first turns up: her
//!   node hasn't tried it yet.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, SecretKey,
    clock::now_ms,
    rpc::{
        ActivityWhat, ClientRequest, ClientResponse, ShortOfNodes, StoppedBy, SubscriptionState,
    },
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{Founding, StandIn, found, note_at, ok, start, start_again, subscription};

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
/// A built node's time between two rounds (`community::PULL_EVERY`).
const ROUND: i64 = 3 * MINUTE;

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

/// What `node`'s owner is told of how it reaches `community`: the words,
/// and what the node saw.
fn told(node: &Node, community: &CommunityId) -> Option<(String, ShortOfNodes)> {
    let sub = subscription(node, community).expect("subscribed");
    let words = sub
        .problems
        .iter()
        .find(|p| p.contains("eceiving this community"))
        .cloned();
    assert_eq!(words.is_some(), sub.short_of_nodes.is_some(), "{sub:?}");
    Some((words?, sub.short_of_nodes?))
}

/// The communities `node`'s owner is told in Activity stopped arriving
/// because it has no node to pull them from, by name: an unread entry for
/// each, and nothing else there.
async fn stopped(node: &Node) -> Vec<String> {
    let page = |communities| ClientRequest::Activity {
        before: None,
        limit: None,
        communities,
    };
    let ClientResponse::Activity { entries, .. } = node.handle(page(false)).await else {
        panic!("no Activity");
    };
    assert!(entries.is_empty(), "for an app from before: {entries:?}");
    let ClientResponse::Activity {
        entries, unread, ..
    } = node.handle(page(true)).await
    else {
        panic!("no Activity");
    };
    assert_eq!(unread as usize, entries.len());
    let mut names: Vec<String> = entries
        .into_iter()
        .map(|e| match e.what {
            ActivityWhat::SubscriptionStopped {
                community_name: Some(name),
                why: StoppedBy::NoNode,
                ..
            } => name,
            other => panic!("{other:?}"),
        })
        .collect();
    names.sort();
    names
}

/// One community, and what its owner is to be told of it.
struct Case {
    name: &'static str,
    community: CommunityId,
    /// How many nodes her node can pull it from.
    nodes: u32,
    /// How many it tried and can't pull from.
    tried: u32,
    /// When she was first told, counted from when she subscribed.
    told_ms: Option<i64>,
}

#[tokio::test(flavor = "multi_thread")]
async fn an_owner_with_no_way_in_is_told_within_3_hours() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(415);
    let alice = start(root, &net, "Alice").await;
    let mut kim = start(root, &net, "Kim").await;
    let alices = alice.media_addr().await.unwrap().id;
    let jimmy = SecretKey::generate();
    let mut communities = Vec::new();
    for name in [
        "Gardeners",
        "Tulips",
        "Birds",
        "Swifts",
        "Ferns",
        "Lichens",
        "Mosses",
        "Orchids",
    ] {
        communities.push(found(&alice, name, &[jimmy.public()]).await);
    }
    let [
        gardeners,
        tulips,
        birds,
        swifts,
        ferns,
        lichens,
        mosses,
        orchids,
    ] = communities[..]
    else {
        unreachable!()
    };

    // Before: Kim was subscribed to five of them, each through a node of
    // its own, and to Birds twice, through two. Each brought her a post, so
    // hers worked with all six.
    let [first, second, fern, lichen, moss, orchid] =
        &stand_in::stand_ins(&net, alices, 6).await[..]
    else {
        unreachable!()
    };
    for (community, through) in [
        (birds, first),
        (birds, second),
        (ferns, fern),
        (lichens, lichen),
        (mosses, moss),
        (orchids, orchid),
    ] {
        let sub = kim
            .subscribe_community(&community, Some(through.id()))
            .await
            .unwrap();
        assert_eq!(sub.state, SubscriptionState::Active, "{sub:?}");
        note_at(&alice, &jimmy, community, "A post");
        pass(ROUND);
        kim.pull_communities().await.unwrap();
        let worked_with = kim.community_worked_with(&community).unwrap();
        assert!(worked_with.contains(&through.id()), "{worked_with:?}");
        ok(&kim, ClientRequest::CommunityUnsubscribe { community }).await;
    }

    // And she's subscribed to Swifts, with four nodes to pull it from.
    let flock = stand_in::stand_ins(&net, alices, 4).await;
    kim.subscribe_community(&swifts, Some(flock[0].id()))
        .await
        .unwrap();
    for node in &flock[1..] {
        let contact = ClientRequest::CommunityContact {
            community: swifts,
            endpoint: node.id(),
        };
        ok(&kim, contact).await;
    }
    let mut rounds = 0;
    while kim.community_peers(&swifts).unwrap().0.len() < 4 {
        rounds += 1;
        assert!(rounds <= 10, "{:?}", kim.community_peers(&swifts));
        pass(ROUND);
        kim.pull_communities().await.unwrap();
    }
    // Alice's node, meanwhile, has made its rounds. Nobody else carries
    // Tulips: she's told nothing of it.
    note_at(&alice, &jimmy, tulips, "A post");
    alice.pull_communities().await.unwrap();
    for community in &communities {
        assert_eq!(told(&alice, community), None);
    }

    // Now: of the nodes she knew, all but one of Swifts' and two others are
    // gone, one no longer carries its community, and one is busy. She
    // subscribes to the other seven.
    for gone in [first, second, fern, orchid, &flock[1], &flock[2], &flock[3]] {
        gone.gone(true);
    }
    lichen.answer_founding(Founding::Without);
    moss.answer_founding(Founding::Busy);
    let (one, other) = (
        StandIn::start(&net, alices).await,
        StandIn::start(&net, alices).await,
    );
    let mut cases = vec![Case {
        name: "Swifts",
        community: swifts,
        nodes: 1,
        tried: 3,
        told_ms: None,
    }];
    let began = now_ms();
    for (name, community, contact, nodes, tried) in [
        ("Gardeners", gardeners, Some(one.id()), 1, 0),
        ("Tulips", tulips, Some(alices), 1, 0),
        ("Birds", birds, Some(other.id()), 1, 2),
        ("Ferns", ferns, Some(fern.id()), 0, 1),
        ("Lichens", lichens, Some(lichen.id()), 0, 1),
        ("Mosses", mosses, Some(moss.id()), 0, 1),
        ("Orchids", orchids, None, 0, 1),
    ] {
        let sub = kim.subscribe_community(&community, contact).await.unwrap();
        assert_eq!(sub.state, SubscriptionState::Active, "{name}: {sub:?}");
        assert!(sub.short_of_nodes.is_none(), "{name}: before its first try");
        cases.push(Case {
            name,
            community,
            nodes,
            tried,
            told_ms: None,
        });
    }

    // Three hours of rounds.
    let mut started_again = false;
    let mut up_since = began;
    let mut alice_told_ms = None;
    while now_ms() - began < 3 * HOUR {
        if !started_again && now_ms() - began >= HOUR {
            kim.shutdown().await.unwrap();
            up_since = now_ms();
            kim = start_again(root, &net, "Kim").await;
            started_again = true;
        }
        kim.pull_communities().await.unwrap();
        let in_activity = stopped(&kim).await;
        if now_ms() - up_since < 2 * HOUR {
            assert!(in_activity.is_empty(), "too soon: {in_activity:?}");
        }
        for case in &mut cases {
            let since = now_ms() - began;
            let said = told(&kim, &case.community);
            if let Some((words, seen)) = &said {
                assert_eq!(seen.nodes, case.nodes, "{}: {words}", case.name);
                let start = match case.nodes {
                    0 => "Not receiving this community. Your node has no node to pull it from.",
                    _ => "Receiving this community from 1 node only.",
                };
                assert!(words.starts_with(start), "{}: {words}", case.name);
                case.told_ms.get_or_insert(since);
            }
            assert_eq!(
                said.is_some(),
                case.told_ms.is_some(),
                "{}: the notice went after {} minutes, with nothing changed",
                case.name,
                since / MINUTE
            );
        }
        // Alice's, before her node's own round and after it.
        for round in [false, true] {
            if round {
                alice.pull_communities().await.unwrap();
            }
            for community in &communities {
                let said = told(&alice, community);
                let since = now_ms() - began;
                if *community != tulips {
                    assert_eq!(said, None, "nobody else carries it");
                } else if let Some((words, seen)) = said {
                    assert_eq!(seen.nodes, 1, "after {} minutes: {words}", since / MINUTE);
                    alice_told_ms.get_or_insert(since);
                }
            }
        }
        pass(ROUND);
    }
    assert!(started_again);

    for case in &cases {
        let at = case
            .told_ms
            .unwrap_or_else(|| panic!("{}: not told in 3 hours", case.name));
        println!("{}: told after {} minutes", case.name, at / MINUTE);
        match case.nodes {
            // Within a few rounds.
            0 => assert!(at <= 5 * ROUND, "{}: {} minutes", case.name, at / MINUTE),
            // After the 2 hours, and within a few rounds of them.
            _ => assert!(
                (2 * HOUR..=2 * HOUR + 5 * ROUND).contains(&at),
                "{}: {} minutes",
                case.name,
                at / MINUTE
            ),
        }
        let seen = told(&kim, &case.community).unwrap().1;
        assert_eq!(seen.tried, case.tried, "{}: {seen:?}", case.name);
    }
    // Birds' two nodes from before were tried first.
    let tried = kim.community_anchors(&birds).unwrap();
    let mut tried: Vec<_> = tried.into_iter().map(|(node, _)| node).collect();
    tried.sort();
    let mut before = [first.id(), second.id()];
    before.sort();
    assert_eq!(tried, before);
    // Alice is told of the pair as Kim is. Her 2 hours began with her
    // node's first round, before Kim subscribed.
    let at = alice_told_ms.expect("Alice is told of the pair in 3 hours");
    println!(
        "Tulips, at Alice's node: told after {} minutes",
        at / MINUTE
    );
    assert!(at <= 2 * HOUR + 5 * ROUND, "{} minutes", at / MINUTE);

    // Once her node has been up for 2 hours, her Activity has the four too.
    while now_ms() - up_since < 2 * HOUR + 2 * ROUND {
        kim.pull_communities().await.unwrap();
        pass(ROUND);
    }
    let gone = ["Ferns", "Lichens", "Mosses", "Orchids"];
    assert_eq!(stopped(&kim).await, gone);
    assert!(stopped(&alice).await.is_empty());
    // A day later her node starts again and waits its 2 hours anew. The
    // entries of the same stop stay meanwhile: gone, they'd be told again.
    pass(25 * HOUR);
    kim.shutdown().await.unwrap();
    kim = start_again(root, &net, "Kim").await;
    kim.pull_communities().await.unwrap();
    assert_eq!(stopped(&kim).await, gone);
    osp_proto::clock::reset();
}
