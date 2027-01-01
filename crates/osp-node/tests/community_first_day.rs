//! Many subscribe on a community's first day (Doc 43; ADR 0047 §4.2,
//! amended 2026-12-26), with real nodes on the simulated network.
//!
//! Alice's node carries Walks, where nothing is published, and twelve
//! subscribe through hers. Each introduces itself in its first round. A
//! node takes 8 strangers a community a UTC day, and that holds here as
//! anywhere: hers takes the first eight and puts off the other four. It
//! names nobody to a node it hasn't pulled from, so those four find no way
//! round it. They are heard the next day, after the founding record is
//! asked for again. Before the amendment nobody was heard on the first
//! day, and those four only on the third.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use osp_node::{
    Config, Node, SimSettings,
    simnet::{Link, SimNet},
};
use osp_proto::rpc::{ClientRequest, ClientResponse};

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name);
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

/// All twelve post, each in its own node. A round an hour for every node:
/// Alice's tries one of those it took in each.
#[tokio::test(flavor = "multi_thread")]
async fn eight_are_heard_on_the_first_day_and_the_rest_on_the_next() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(633);
    let alice = start(root, &net, "Alice").await;
    let mut twelve = Vec::new();
    for name in [
        "Bob", "Carol", "Dave", "Erin", "Frank", "Grace", "Heidi", "Ivan", "Judy", "Ken", "Lee",
        "Kim",
    ] {
        twelve.push(start(root, &net, name).await);
    }
    let mut members = vec![alice.identity()];
    members.extend(twelve.iter().map(Node::identity));
    let found = ClientRequest::CommunityFixture {
        name: "Walks".into(),
        members,
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = alice.media_addr().await.unwrap().id;
    let mut notes = Vec::new();
    for node in &twelve {
        node.subscribe_community(&id, Some(alices)).await.unwrap();
        node.pull_communities().await.unwrap();
        notes.push(
            node.post_community_note(&id, "Who's for the ridge?", vec![])
                .unwrap(),
        );
    }
    let taken = alice.community_diag().introductions;
    assert_eq!((taken.taken, taken.too_many), (8, 4), "{taken:?}");

    // Hours until Alice's node had each one's note.
    let mut heard = vec![None; twelve.len()];
    for hour in 1..=48 {
        osp_proto::clock::advance(Duration::from_secs(60 * 60));
        alice.pull_communities().await.unwrap();
        for node in &twelve {
            node.pull_communities().await.unwrap();
        }
        for (at, note) in heard.iter_mut().zip(&notes) {
            if at.is_none() && alice.community_record(note).unwrap().is_some() {
                *at = Some(hour);
            }
        }
        // Midday to midnight: the UTC day the eight were taken in. The
        // four go on trying, as what the eight posted comes to them.
        if hour == 11 {
            let taken = alice.community_diag().introductions;
            assert_eq!(taken.taken, 8, "{taken:?}");
        }
        if heard.iter().all(Option::is_some) {
            break;
        }
    }
    println!("heard after hours: {heard:?}");
    assert!(
        heard[..8].iter().all(|h| h.is_some_and(|h| h <= 11)),
        "{heard:?}"
    );
    assert!(
        heard[8..].iter().all(|h| h.is_some_and(|h| h > 11)),
        "{heard:?}"
    );
    osp_proto::clock::reset();
}
