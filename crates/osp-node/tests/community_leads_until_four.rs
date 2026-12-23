//! An owner's notice goes once her node has 2 nodes to pull a community
//! from, and her node goes on looking for more until it has 4 (ADR 0047,
//! amended 2026-12-22, parts 4 and 5, as decided 2026-12-23).
//!
//! Alice's node founded Gardeners. Kim subscribed through one node, which
//! serves and names nobody, and gave five more as contacts, all of them
//! gone. The six are run by the test, so no node is ever named to hers and
//! nobody introduces itself: what her node finds, it finds by trying her
//! contacts.
//!
//! - **With 1 node** she's told so, after 2 hours. Three days on, each of
//!   the five has failed its three tries. All are still her contacts, and
//!   her node takes them again in its turns.
//! - **With 2** the notice goes, in the round that brings the second. Her
//!   node takes its next turn all the same.
//! - **With 3** nothing is told, and it takes another.
//! - **With 4** it stops. For three days it takes no turn, though it has
//!   two contacts left that it could try.
//! - **With 3 again** it looks once more, and she's told nothing.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use osp_node::{Node, simnet::SimNet};
use osp_proto::{CommunityId, SecretKey, rpc::ClientRequest};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{StandIn, found, ok, start, subscription};

const HOUR: Duration = Duration::from_secs(60 * 60);

/// How many nodes Kim is told her node can pull `community` from: 0 or 1,
/// or none if she's told nothing. The words and what the app reads agree.
fn told(kim: &Node, community: &CommunityId) -> Option<u32> {
    let sub = subscription(kim, community).expect("subscribed");
    let words = sub.problems.iter().any(|p| p.contains("this community"));
    assert_eq!(words, sub.short_of_nodes.is_some(), "{sub:?}");
    sub.short_of_nodes.map(|seen| seen.nodes)
}

/// The nodes Kim's node can pull `community` from, and its leads.
fn counts(kim: &Node, community: &CommunityId) -> (usize, usize) {
    let (peers, leads) = kim.community_peers(community).unwrap();
    (peers.len(), leads.len())
}

/// The turns Kim's node has taken at her contacts and the nodes it worked
/// with, and how many of each it took.
fn turns(kim: &Node) -> (u64, u64, u64) {
    let anchors = kim.community_diag().anchors;
    (anchors.turns, anchors.contacts, anchors.partners)
}

/// An hour passes, and Kim's node makes a round.
async fn hour(kim: &Node) {
    osp_proto::clock::advance(HOUR);
    kim.pull_communities().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_notice_goes_at_2_nodes_and_the_node_looks_on_until_4() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(416);
    let alice = start(root, &net, "Alice").await;
    let kim = start(root, &net, "Kim").await;
    let alices = alice.media_addr().await.unwrap().id;
    let jimmy = SecretKey::generate();
    let gardeners = found(&alice, "Gardeners", &[jimmy.public()]).await;

    // One node that serves, and five that are gone.
    let one = StandIn::start(&net, alices).await;
    kim.subscribe_community(&gardeners, Some(one.id()))
        .await
        .unwrap();
    let others = stand_in::stand_ins(&net, alices, 5).await;
    for other in &others {
        other.gone(true);
        let contact = ClientRequest::CommunityContact {
            community: gardeners,
            endpoint: other.id(),
        };
        ok(&kim, contact).await;
    }
    for hours in 1..=72 {
        hour(&kim).await;
        assert_eq!(counts(&kim, &gardeners).0, 1);
        // Told in the third hour, and in every one after it.
        let said = told(&kim, &gardeners);
        assert!(said == Some(1) || (hours <= 3 && said.is_none()), "{hours}");
    }
    assert_eq!(kim.community_contacts(&gardeners).unwrap().len(), 6);

    // At 1, 2 and 3 nodes: her node takes a turn. Then one more comes back,
    // and in a later try her node has it.
    for (nodes, back) in [(1, 0), (2, 1), (3, 2)] {
        let notice = (nodes == 1).then_some(1);
        let before = turns(&kim);
        let mut hours = 0;
        while turns(&kim).0 == before.0 {
            hours += 1;
            // A turn comes within 24 hours and a fifth.
            assert!(hours <= 30, "no turn in {hours} hours with {nodes} nodes");
            hour(&kim).await;
            assert_eq!(counts(&kim, &gardeners).0, nodes);
            assert_eq!(told(&kim, &gardeners), notice, "with {nodes} nodes");
        }
        others[back].gone(false);
        let mut tried = 0;
        while counts(&kim, &gardeners).0 == nodes {
            assert_eq!(told(&kim, &gardeners), notice, "with {nodes} nodes");
            tried += 1;
            // A contact with tries left has its next within a day. One
            // without waits for its turn: two are taken in each, the one
            // tried longest ago first.
            assert!(tried <= 100, "not reached in {tried} hours");
            hour(&kim).await;
        }
        let (now, _) = kim.community_peers(&gardeners).unwrap();
        assert_eq!(now.len(), nodes + 1);
        assert!(now.contains(&others[back].id()));
        // In that round: with 2 or more she's told nothing.
        assert_eq!(told(&kim, &gardeners), None, "with {} nodes", nodes + 1);
        println!(
            "with {nodes}: a turn after {hours} hours, and {} nodes {tried} hours later",
            nodes + 1
        );
    }

    // With 4 it stops. The two still gone use up the tries they had left
    // and are off the list, so it has contacts it could take. It takes
    // none.
    let four = turns(&kim);
    for _ in 0..72 {
        hour(&kim).await;
        assert_eq!(told(&kim, &gardeners), None);
    }
    assert_eq!(counts(&kim, &gardeners), (4, 0));
    assert_eq!(turns(&kim), four);

    // One of the four goes. A round asks three of them, so it's soon seen.
    // With 3 for 2 hours her node looks again, and finds one of the two.
    others[0].gone(true);
    others[3].gone(false);
    let mut hours = 0;
    while !kim
        .community_peers(&gardeners)
        .unwrap()
        .0
        .contains(&others[3].id())
    {
        hours += 1;
        assert!(hours <= 24, "{:?}, then {:?}", four, turns(&kim));
        hour(&kim).await;
        assert_eq!(told(&kim, &gardeners), None);
    }
    println!("with 3 again: another after {hours} hours");
    assert_eq!(turns(&kim).0, four.0 + 1);
    osp_proto::clock::reset();
}
