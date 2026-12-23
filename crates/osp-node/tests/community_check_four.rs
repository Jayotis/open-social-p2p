//! Four checks at once (ADR 0047, amended 2026-12-22, part 3, item 2),
//! with real nodes on the simulated network.
//!
//! Kim's owner subscribes to four communities in the same moment, each
//! through eight nodes that never answer. Her node makes one ask at a
//! time for all four together, each check in its turn, and every contact
//! of every check is asked once before any is asked again. A fifth
//! subscription is refused while the four are checked, with a message to
//! try again in a few minutes. A pull round that runs while the 32 are
//! being asked takes what a twin node's takes. Each check ends at its own
//! 10 minutes, and nothing is left of any.
//!
//! This file moves the test clock, so it holds one test.

use std::time::{Duration, Instant};

use iroh::EndpointId;
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, SecretKey,
    clock::now_ms,
    rpc::{CheckEnd, ContactAnswer, SubscriptionState},
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{
    asked_one_at_a_time, asks_for, check, found, note_at, nothing_left, stand_ins, start,
    subscription,
};

/// What an ask that isn't answered costs in this test. A built node waits
/// 10 seconds.
const WAIT: Duration = Duration::from_millis(300);
const MINUTE: i64 = 60 * 1000;
const CHECKS: usize = 4;
const CONTACTS: usize = 8;

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

async fn timed_round(node: &Node) -> Duration {
    let began = Instant::now();
    node.pull_communities().await.unwrap();
    began.elapsed()
}

#[tokio::test(flavor = "multi_thread")]
async fn four_checks_share_one_ask_at_a_time_and_a_fifth_is_refused() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    osp_node::community::set_network_wait(WAIT);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(349);
    let erin = start(root, &net, "Erin").await;
    let kim = start(root, &net, "Kim").await;
    let twin = start(root, &net, "Twin").await;
    let erins = erin.media_addr().await.unwrap().id;
    let jimmy = SecretKey::generate();
    let birds = found(&erin, "Birds", &[jimmy.public()]).await;
    for node in [&kim, &twin] {
        node.set_community_quota(256 << 20).await.unwrap();
        node.subscribe_community(&birds, Some(erins)).await.unwrap();
        node.pull_communities().await.unwrap();
    }
    // Five communities Kim's node holds nothing of, and 8 nodes for each
    // that are off.
    let mut wanted: Vec<(CommunityId, Vec<EndpointId>)> = Vec::new();
    let mut all = Vec::new();
    for n in 0..CHECKS + 1 {
        let id = found(&erin, &format!("Wanted {n}"), &[jimmy.public()]).await;
        let contacts = stand_ins(&net, erins, CONTACTS).await;
        let ids: Vec<EndpointId> = contacts.iter().map(|c| c.id()).collect();
        for id in &ids {
            assert!(net.set_online(*id, false));
        }
        wanted.push((id, ids));
        all.push(contacts);
    }
    let (fifth, fifths) = wanted.pop().unwrap();

    // Four requests in the same moment. While they're checked, a fifth is
    // refused, and leaves nothing.
    let four = async {
        let (a, b, c, d) = tokio::join!(
            kim.subscribe_community_through(&wanted[0].0, &wanted[0].1),
            kim.subscribe_community_through(&wanted[1].0, &wanted[1].1),
            kim.subscribe_community_through(&wanted[2].0, &wanted[2].1),
            kim.subscribe_community_through(&wanted[3].0, &wanted[3].1),
        );
        [a.unwrap(), b.unwrap(), c.unwrap(), d.unwrap()]
    };
    let refused = async {
        while kim.community_subscriptions().unwrap().len() < 1 + CHECKS {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        kim.subscribe_community_through(&fifth, &fifths).await
    };
    let (subs, refused) = tokio::join!(four, refused);
    let message = format!("{:#}", refused.unwrap_err());
    assert!(
        message.contains("already checking 4") && message.contains("try again in a few minutes"),
        "{message}"
    );
    nothing_left(&kim, &fifth);
    // Each request answered once its eight had been asked once, or at 20
    // seconds: by then all 32 had been, each once, and none twice.
    let mut ends = Vec::new();
    for sub in &subs {
        assert_eq!(sub.state, SubscriptionState::Checking);
        ends.push(sub.check.as_ref().unwrap().ends_ms.unwrap());
    }
    // (Its first ask of all was of Erin's node, for Birds.)
    let asks = kim.check_asks().split_off(1);
    let first: Vec<EndpointId> = asks.iter().map(|a| a.to).collect();
    assert_eq!(first.len(), CHECKS * CONTACTS);
    let mut distinct = first.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), CHECKS * CONTACTS, "one was asked twice");
    // The checks took turns: no check had two asks in a row while another
    // had a contact not asked yet.
    for pair in asks.windows(2) {
        assert_ne!(pair[0].community, pair[1].community, "{pair:?}");
    }
    for (community, contacts) in &wanted {
        // And each in the order its owner gave.
        let its: Vec<EndpointId> = asks_for(&kim, community).iter().map(|a| a.to).collect();
        assert_eq!(its, *contacts);
    }

    // 3 minutes on, all 32 are due again. A pull round runs while they're
    // asked: it takes what the twin's takes, where 32 asks at its head
    // took 32 waits.
    pass(3 * MINUTE);
    let note = note_at(&erin, &jimmy, birds, "A wren");
    let (kims, twins, open) = tokio::join!(timed_round(&kim), timed_round(&twin), kim.run_checks());
    assert!(open.unwrap());
    assert!(kim.community_record(&note).unwrap().is_some());
    assert!(twin.community_record(&note).unwrap().is_some());
    // A quarter of that is allowed here, for a machine running other
    // tests beside this one.
    assert!(
        kims < twins + 8 * WAIT,
        "Kim's round took {kims:?}, the twin's {twins:?}"
    );
    assert_eq!(kim.check_asks().len(), 1 + 2 * CHECKS * CONTACTS);
    asked_one_at_a_time(&kim, WAIT);

    // Each check ends at its own 10 minutes: none before the first of
    // them, and all after the last.
    let first_end = *ends.iter().min().unwrap();
    let last_end = *ends.iter().max().unwrap();
    // (A minute before it: the asks due by then take some seconds.)
    pass(first_end - now_ms() - 60_000);
    assert!(kim.run_checks().await.unwrap());
    assert!(now_ms() < first_end);
    for (community, _) in &wanted {
        assert_eq!(
            subscription(&kim, community).unwrap().state,
            SubscriptionState::Checking
        );
    }
    pass(last_end - now_ms());
    assert!(!kim.run_checks().await.unwrap());
    for (community, contacts) in &wanted {
        let ended = check(&kim, community);
        assert_eq!(ended.ended, Some(CheckEnd::TimedOut));
        assert_eq!(ended.contacts.len(), CONTACTS);
        for contact in &ended.contacts {
            assert!(contacts.contains(&contact.endpoint));
            assert_eq!(contact.answer, ContactAnswer::NoAnswer);
            assert!((1..=4).contains(&contact.asks), "{contact:?}");
        }
        nothing_left(&kim, community);
    }
    asked_one_at_a_time(&kim, WAIT);
    // With none open, a fifth is taken.
    assert!(net.set_online(fifths[0], true));
    let sub = kim
        .subscribe_community_through(&fifth, &fifths[..1])
        .await
        .unwrap();
    assert_eq!(sub.state, SubscriptionState::Active);
    osp_proto::clock::reset();
}
