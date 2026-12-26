//! A node that others pull from, and that has nobody to pull from, takes a
//! node that asks it for referrals as a lead (ADR 0047, amended
//! 2026-12-23), with real nodes on the simulated network. The
//! same world is run again without the rule.
//!
//! Alice's node founded Gardeners, and Bob's, Carol's, Dave's and Erin's
//! carry it: the five know each other, so each has its 4 peers. Iris
//! subscribed through Zed's node, which then left the community. Her node
//! holds the community and has nobody to pull it from, and she is told so.
//!
//! Vera subscribes through Alice's node, and is given three more of the
//! five as contacts. Once her node has its 4 peers, she is given Iris's
//! too. Subscribing through Iris's would end what this test is about: a
//! new subscriber's node introduces itself to the node it starts from
//! (amended 2026-12-26). Hers has its peers by now, so it doesn't, and it
//! names Iris's to the five, as a peer that serves it.
//! Each of them tries it, lists it, and goes on pulling from it, from a
//! viewing endpoint. None introduces itself: each has its peers. Right
//! after it lists Iris's node, each asks it for referrals, from its
//! community media endpoint.
//!
//! What's shown, with the rule:
//! - **Iris's node takes the first that asks as a lead,** tries it in its
//!   next round, and holds a note written while it was cut off. Within a
//!   day it has 4 peers.
//! - **A note put in Iris's node** reaches the five and Vera's.
//! - **No node that has its peers takes anyone:** the five are asked for
//!   referrals all along.
//! - **No introduction reached Iris's node.** What it has came of the
//!   ask.
//!
//! Without the rule, 72 hours on: at least four nodes pull from Iris's
//! node, it has no peer and no note, and no introduction reached it.
//!
//! **A pair.** The same world again, with Ida's node subscribed through
//! Iris's before Zed's left: the two know only each other, and each owner
//! is told the community comes from 1 node. Iris's node has had too few
//! peers for more than 2 hours, so it is short of leads and takes the
//! first that asks. Ida's then has its names from Iris's, by the
//! referrals it asks for as any node does. Without the rule the two have
//! each other and no note, 72 hours on.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    simnet::{Link, SimNet},
};
use osp_proto::{CommunityId, ObjectId, SecretKey, rpc::ClientRequest};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{found, note_at, ok, subscription};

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

/// A node on `net` that takes askers as leads, or with `rule` off doesn't.
async fn start(root: &Path, net: &SimNet, name: &str, rule: bool) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        take_askers: rule,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

/// The nodes `node` can pull `community` from.
fn peers(node: &Node, community: &CommunityId) -> Vec<EndpointId> {
    node.community_peers(community).unwrap().0
}

/// Those of `peers(node)` that carry the community.
fn carrying(node: &Node, community: &CommunityId) -> usize {
    let left = node.community_not_carrying(community).unwrap();
    peers(node, community)
        .iter()
        .filter(|p| !left.iter().any(|(gone, ..)| gone == *p))
        .count()
}

fn holds(node: &Node, id: &ObjectId) -> bool {
    node.community_record(id).unwrap().is_some()
}

/// How many nodes `node`'s owner is told it can pull `community` from: 0
/// or 1, or none if she's told nothing.
fn told(node: &Node, community: &CommunityId) -> Option<u32> {
    let sub = subscription(node, community).expect("subscribed");
    sub.short_of_nodes.map(|seen| seen.nodes)
}

/// What became of Iris's node in one world.
#[derive(Debug)]
struct Outcome {
    /// Hours from Vera's being given Iris's node to the first of the five
    /// listing it.
    listed: i64,
    /// Hours from then to Iris's node holding the note written while it
    /// was cut off, and to its having 4 peers.
    held: Option<i64>,
    four: Option<i64>,
    /// Nodes that pull from Iris's at the end.
    listed_by: usize,
    /// Peers of Iris's node that carry the community, at the end.
    peers: usize,
    askers: u64,
    introductions: u64,
    /// Askers taken by the five, all together.
    askers_of_five: u64,
    /// Hours until a note put in Iris's node was held by the five and
    /// Vera's, if it came to be.
    heard: Option<i64>,
    /// In the pair: whether Ida's node holds the first note at the end,
    /// and how many peers it has that carry the community.
    ida: Option<(bool, usize)>,
}

/// The world, with the rule on every node or on none, and with `pair` Ida's
/// node beside Iris's. With the rule, the world runs until Iris's node has
/// its peers, and Ida's too, and its note is heard. Without, for 72 hours
/// from the first of the five listing it.
async fn world(rule: bool, pair: bool) -> Outcome {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(1223);
    let mut five = Vec::new();
    for name in ["Alice", "Bob", "Carol", "Dave", "Erin"] {
        five.push(start(root, &net, name, rule).await);
    }
    let zed = start(root, &net, "Zed", rule).await;
    let iris = start(root, &net, "Iris", rule).await;
    let ida = start(root, &net, "Ida", rule).await;
    let vera = start(root, &net, "Vera", rule).await;
    let group: Vec<&Node> = five.iter().collect();
    let mut ids = Vec::new();
    for node in &group {
        ids.push(node.media_addr().await.unwrap().id);
    }
    let alices = ids[0];
    let zeds = zed.media_addr().await.unwrap().id;
    let iriss = iris.media_addr().await.unwrap().id;
    let jimmy = SecretKey::generate();

    // Gardeners, on five nodes that all know each other.
    let gardeners = found(group[0], "Gardeners", &[jimmy.public()]).await;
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
        assert!(hours < 24, "the five didn't come to know each other");
        pass(HOUR);
        rounds(&group).await;
    }

    // Iris subscribes through Zed's node, which then leaves. Her node is
    // on nobody's list. After the next day's check of the founding record
    // it has nobody to pull from, and she is told. In the pair, Ida
    // subscribed through Iris's node: after that day's check each pulls
    // from the other, and each owner is told it's from 1 node only.
    zed.subscribe_community(&gardeners, Some(alices))
        .await
        .unwrap();
    iris.subscribe_community(&gardeners, Some(zeds))
        .await
        .unwrap();
    let idas = ida.media_addr().await.unwrap().id;
    if pair {
        ida.subscribe_community(&gardeners, Some(iriss))
            .await
            .unwrap();
    }
    ok(
        &zed,
        ClientRequest::CommunityUnsubscribe {
            community: gardeners,
        },
    )
    .await;
    let cut_off: Vec<&Node> = if pair { vec![&iris, &ida] } else { vec![&iris] };
    for _ in 0..30 {
        pass(HOUR);
        rounds(&cut_off).await;
        rounds(&group).await;
    }
    if pair {
        assert_eq!(peers(&ida, &gardeners), [iriss]);
        assert_eq!(carrying(&iris, &gardeners), 1);
        assert!(peers(&iris, &gardeners).contains(&idas));
        for node in &cut_off {
            assert_eq!(told(node, &gardeners), Some(1));
        }
    } else {
        assert_eq!(carrying(&iris, &gardeners), 0);
        assert_eq!(told(&iris, &gardeners), Some(0));
    }
    for node in &group {
        assert!(!peers(node, &gardeners).contains(&iriss));
        assert!(!peers(node, &gardeners).contains(&idas));
    }

    // A note is written while Iris's node is cut off, and the five hold it.
    let note = note_at(
        group[0],
        &jimmy,
        gardeners,
        "written while Iris's node was cut off",
    );
    pass(HOUR);
    rounds(&group).await;
    rounds(&group).await;
    assert!(group.iter().all(|n| holds(n, &note)));
    assert!(!holds(&iris, &note) && !holds(&ida, &note));

    // Vera subscribes through Alice's node, and is given three more of the
    // five. Once her node has its 4 peers, it's given Iris's.
    vera.subscribe_community(&gardeners, Some(alices))
        .await
        .unwrap();
    for endpoint in &ids[1..4] {
        let contact = ClientRequest::CommunityContact {
            community: gardeners,
            endpoint: *endpoint,
        };
        ok(&vera, contact).await;
    }
    let mut hours = 0;
    while peers(&vera, &gardeners).len() < 4 {
        hours += 1;
        assert!(hours < 24, "Vera's node didn't get its peers");
        pass(HOUR);
        rounds(&[&vera]).await;
        rounds(&group).await;
        rounds(&cut_off).await;
    }
    let contact = ClientRequest::CommunityContact {
        community: gardeners,
        endpoint: iriss,
    };
    ok(&vera, contact).await;

    let listing = |nodes: &[&Node]| {
        nodes
            .iter()
            .filter(|n| peers(n, &gardeners).contains(&iriss))
            .count()
    };
    // A round an hour for every node. `listed` is the hour the first of
    // the five came to pull from Iris's node.
    let (mut listed, mut held, mut four) = (None, None, None);
    let mut hours = 0;
    loop {
        hours += 1;
        pass(HOUR);
        rounds(&[&vera]).await;
        rounds(&group).await;
        rounds(&cut_off).await;
        if listing(&group) > 0 {
            listed.get_or_insert(hours);
        }
        assert!(
            listed.is_some() || hours <= 48,
            "none of the five lists Iris's node after {hours} hours"
        );
        let Some(listed) = listed else { continue };
        let since = hours - listed;
        if holds(&iris, &note) {
            held.get_or_insert(since);
        }
        // In the pair, Ida's node is one of Iris's four from the start,
        // so both must have theirs.
        let idas_four = !pair || carrying(&ida, &gardeners) >= 4;
        if carrying(&iris, &gardeners) >= 4 && idas_four {
            four.get_or_insert(since);
        }
        if rule {
            // The ask comes in the round that lists it, and its try in
            // its own next round.
            assert!(
                held.is_some() || since < 3,
                "Iris's node holds no note {since} hours after it was listed"
            );
            assert!(
                four.is_some() || since < 24,
                "Iris's node has {} peers and Ida's {}, {since} hours after it was listed",
                carrying(&iris, &gardeners),
                carrying(&ida, &gardeners)
            );
            if four.is_some() {
                break;
            }
        } else if since == 72 {
            break;
        }
    }

    // A note put in Iris's node: heard by the five and Vera's, if anyone
    // pulls from it and it has what they lack.
    let mut heard = None;
    if rule {
        let own = note_at(&iris, &jimmy, gardeners, "from Iris's node");
        let all: Vec<&Node> = group.iter().copied().chain([&vera]).collect();
        for hour in 1..=6 {
            pass(HOUR);
            rounds(&all).await;
            rounds(&cut_off).await;
            if all.iter().all(|n| holds(n, &own)) {
                heard = Some(hour);
                break;
            }
        }
    }

    let all: Vec<&Node> = group.iter().copied().chain([&vera]).collect();
    let outcome = Outcome {
        listed: listed.unwrap(),
        held,
        four,
        listed_by: listing(&all),
        peers: carrying(&iris, &gardeners),
        askers: iris.community_diag().anchors.askers,
        introductions: iris.community_diag().introductions.taken,
        askers_of_five: group
            .iter()
            .map(|n| {
                let anchors = n.community_diag().anchors;
                anchors.askers + anchors.askers_turned_away
            })
            .sum(),
        heard,
        ida: pair.then(|| (holds(&ida, &note), carrying(&ida, &gardeners))),
    };
    osp_proto::clock::reset();
    outcome
}

#[tokio::test(flavor = "multi_thread")]
async fn an_isolated_contact_takes_an_asker_and_receives_posts() {
    let with = world(true, false).await;
    println!("with the rule: {with:?}");
    assert!(with.listed <= 48, "{with:?}");
    // The first that asked was taken, and it was enough: the others came
    // by its referrals.
    assert!(with.askers >= 1, "{with:?}");
    assert!(with.held.is_some() && with.four.is_some(), "{with:?}");
    assert!(with.peers >= 4, "{with:?}");
    // Nobody introduced itself to it: each had its peers.
    assert_eq!(with.introductions, 0, "{with:?}");
    // The five, with their peers, took nobody and turned nobody away:
    // they weren't short, so no ask was looked at.
    assert_eq!(with.askers_of_five, 0, "{with:?}");
    assert!(with.heard.is_some(), "{with:?}");

    let without = world(false, false).await;
    println!("without it: {without:?}");
    assert!(without.listed <= 48, "{without:?}");
    // The same world as far as the listing. Then nothing: others pull
    // from Iris's node, and it has nobody.
    assert!(without.listed_by >= 4, "{without:?}");
    assert_eq!(without.peers, 0, "{without:?}");
    assert_eq!(without.held, None, "{without:?}");
    assert_eq!(without.introductions, 0, "{without:?}");
    assert_eq!(without.askers, 0, "{without:?}");

    // The pair. Iris's node, with one peer for more than 2 hours, takes
    // the first that asks. Ida's gets its names from Iris's.
    let with = world(true, true).await;
    println!("the pair, with the rule: {with:?}");
    assert!(with.askers >= 1, "{with:?}");
    assert!(with.held.is_some() && with.four.is_some(), "{with:?}");
    // The one introduction it took was Ida's, which made the pair.
    assert_eq!(with.introductions, 1, "{with:?}");
    assert_eq!(with.askers_of_five, 0, "{with:?}");
    assert!(with.heard.is_some(), "{with:?}");
    let (ida_holds, idas_peers) = with.ida.unwrap();
    assert!(ida_holds && idas_peers >= 4, "{with:?}");

    let without = world(false, true).await;
    println!("the pair, without it: {without:?}");
    assert!(without.listed_by >= 4, "{without:?}");
    // Each other, and nothing else.
    assert_eq!(without.peers, 1, "{without:?}");
    assert_eq!(without.held, None, "{without:?}");
    assert_eq!(without.ida, Some((false, 1)), "{without:?}");
    assert_eq!(without.introductions, 1, "{without:?}");
    assert_eq!(without.askers, 0, "{without:?}");
}
