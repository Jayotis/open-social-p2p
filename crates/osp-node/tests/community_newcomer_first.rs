//! Newcomers tried first (ADR 0047 §4.2, amended 2026-12-16), on the
//! simulated network.
//!
//! Jimmy's node holds four referrals from Alice's, none tried yet. Kim
//! subscribes through Jimmy and introduces herself: Jimmy's next round
//! tries her before any of them. Then Bob, one of the four, adds Jimmy as a
//! contact and introduces himself too: he was waiting as a referral, and is
//! now an introduction, so Jimmy's next round tries him before the other
//! three. Before the amendment the node tried its waiting peers in a random
//! order, and a referral that introduced itself stayed a referral.
//!
//! It moves the clock, so it's a test file of its own.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{FixtureFounding, FixtureNote},
};

const HOUR: Duration = Duration::from_secs(60 * 60);

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
    let published = osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64);
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published,
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

fn write(node: &Node, obj: &SignedObject) {
    assert!(matches!(
        node.receive_community(obj, None).unwrap(),
        Received::Stored { .. }
    ));
}

async fn round(node: &Node) {
    node.pull_communities().await.unwrap();
}

fn sorted(mut peers: Vec<EndpointId>) -> Vec<EndpointId> {
    peers.sort();
    peers
}

#[tokio::test(flavor = "multi_thread")]
async fn introductions_are_tried_before_waiting_referrals() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(53);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let alices_media = media(&alices_node).await;

    let alice = SecretKey::generate();
    let founded = sign(
        &alice,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    );
    let gardeners = CommunityId::of_founding(founded.id());
    write(&alices_node, &founded);
    let note = sign(
        &alice,
        Some(gardeners),
        CommunityBody::FixtureNote(FixtureNote {
            content: "Tomatoes are in".into(),
            media: Vec::new(),
        }),
    );
    write(&alices_node, &note);
    alices_node
        .subscribe_community(&gardeners, None)
        .await
        .unwrap();

    // Bob, Carol, Dave and Erin join through Alice, and her node reaches
    // each.
    let mut four = Vec::new();
    let mut four_media = Vec::new();
    for name in ["Bob", "Carol", "Dave", "Erin"] {
        let node = start(dir.path(), &net, name).await;
        four_media.push(media(&node).await);
        node.subscribe_community(&gardeners, Some(alices_media))
            .await
            .unwrap();
        round(&node).await;
        four.push(node);
    }
    for _ in 0..4 {
        round(&alices_node).await;
    }

    // Jimmy joins through Alice; once her node reaches him, his next ask
    // brings the four as referrals, none tried yet.
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jimmys_media = media(&jimmy).await;
    jimmy
        .subscribe_community(&gardeners, Some(alices_media))
        .await
        .unwrap();
    round(&jimmy).await;
    round(&alices_node).await;
    osp_proto::clock::advance(HOUR + Duration::from_secs(60));
    // Something new for Jimmy's pull, after which he asks again.
    write(
        &alices_node,
        &sign(
            &alice,
            Some(gardeners),
            CommunityBody::FixtureNote(FixtureNote {
                content: "Squash next week".into(),
                media: Vec::new(),
            }),
        ),
    );
    round(&jimmy).await;
    let (reachable, potential) = jimmy.community_peers(&gardeners).unwrap();
    assert_eq!(reachable, [alices_media]);
    assert_eq!(sorted(potential), sorted(four_media.clone()));

    // Kim joins through Jimmy and introduces herself: his next round tries
    // her, before any of the four.
    let kim = start(dir.path(), &net, "Kim").await;
    let kims_media = media(&kim).await;
    kim.subscribe_community(&gardeners, Some(jimmys_media))
        .await
        .unwrap();
    round(&kim).await;
    assert_eq!(jimmy.community_diag().introductions.taken, 1);
    round(&jimmy).await;
    let (reachable, potential) = jimmy.community_peers(&gardeners).unwrap();
    assert!(reachable.contains(&kims_media), "{reachable:?}");
    assert_eq!(sorted(potential), sorted(four_media.clone()));

    // Bob, one of the four, adds Jimmy as a contact, reaches him and
    // introduces himself: he's an introduction now, tried next.
    let (bob, bobs_media) = (&four[0], four_media[0]);
    bob.subscribe_community(&gardeners, Some(jimmys_media))
        .await
        .unwrap();
    round(bob).await;
    assert_eq!(jimmy.community_diag().introductions.taken, 2);
    round(&jimmy).await;
    let (reachable, potential) = jimmy.community_peers(&gardeners).unwrap();
    assert!(reachable.contains(&bobs_media), "{reachable:?}");
    assert_eq!(sorted(potential), sorted(four_media[1..].to_vec()));
    osp_proto::clock::reset();
}
