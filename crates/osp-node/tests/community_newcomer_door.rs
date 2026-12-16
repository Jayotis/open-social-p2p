//! A newcomer at a full door (ADR 0047 §4.2, amended 2026-12-16), on the
//! simulated network, over a UTC midnight of test clock.
//!
//! Alice's node takes 8 introductions a community a UTC day, and she posts
//! a note an hour, so a pull from her node brings something new, after
//! which a newcomer introduces itself and asks for referrals. Eight
//! subscribers join through her at midday and take them all. Kim joins
//! through her too: her introduction is turned away as too many, and so are
//! the 6 she sends again an hour apart, and her asks for referrals are
//! answered empty, as Alice's node hasn't reached her. Her node then stops
//! for the day. When the UTC day turns, Alice's day turns with it: Kim's
//! next introduction is taken, Alice's node reaches her, and her next ask
//! brings referrals. Within 3 more rounds she has 3 reachable peers other
//! than Alice.
//!
//! Before the amendment Kim counted her introductions and her asks in a
//! rolling 24 hours, so both stayed spent past midnight, until midday.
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
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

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

/// Alice posts note `n`.
fn post(node: &Node, alice: &SecretKey, community: CommunityId, n: usize) {
    let note = sign(
        alice,
        Some(community),
        CommunityBody::FixtureNote(FixtureNote {
            content: format!("Note {n}"),
            media: Vec::new(),
        }),
    );
    write(node, &note);
}

/// Kim's reachable peers other than Alice's node.
fn others(kim: &Node, community: &CommunityId, alice: EndpointId) -> usize {
    let (reachable, _) = kim.community_peers(community).unwrap();
    reachable.iter().filter(|&&p| p != alice).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newcomer_turned_away_at_a_full_door_gets_in_when_the_day_turns() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(52);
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
    post(&alices_node, &alice, gardeners, 0);
    let mut notes = 1;
    alices_node
        .subscribe_community(&gardeners, None)
        .await
        .unwrap();

    // Eight subscribers take the day's 8 introductions at Alice's node,
    // and her node reaches each, one a round.
    let mut early = Vec::new();
    for i in 0..8 {
        let node = start(dir.path(), &net, &format!("Early{i}")).await;
        node.subscribe_community(&gardeners, Some(alices_media))
            .await
            .unwrap();
        round(&node).await;
        early.push(node);
    }
    assert_eq!(alices_node.community_diag().introductions.taken, 8);
    for _ in 0..8 {
        round(&alices_node).await;
    }
    let (reachable, potential) = alices_node.community_peers(&gardeners).unwrap();
    assert_eq!(reachable.len(), 8, "{reachable:?}");
    assert!(potential.is_empty(), "{potential:?}");

    // Kim joins through Alice: turned away, and 6 times more an hour
    // apart, then her node stops for the day. Her asks are answered empty.
    let kim = start(dir.path(), &net, "Kim").await;
    let kims_media = media(&kim).await;
    kim.subscribe_community(&gardeners, Some(alices_media))
        .await
        .unwrap();
    round(&kim).await;
    for _ in 0..7 {
        osp_proto::clock::advance(HOUR + Duration::from_secs(60));
        post(&alices_node, &alice, gardeners, notes);
        notes += 1;
        round(&kim).await;
    }
    let sent = kim.community_diag().intros_sent;
    assert_eq!(sent.sent, 7, "{sent:?}");
    assert_eq!(sent.deferred, 7, "{sent:?}");
    assert!(sent.not_yet >= 1, "{sent:?}");
    assert_eq!(alices_node.community_diag().introductions.too_many, 7);
    let (_, potential) = alices_node.community_peers(&gardeners).unwrap();
    assert!(!potential.contains(&kims_media));
    let (reachable, potential) = kim.community_peers(&gardeners).unwrap();
    assert_eq!(reachable, [alices_media]);
    assert!(potential.is_empty(), "{potential:?}");

    // The UTC day turns: Kim's introduction is taken, and Alice's node,
    // trying her first, reaches her.
    let now = osp_proto::clock::now_ms();
    let midnight = now - now.rem_euclid(DAY_MS) + DAY_MS;
    osp_proto::clock::advance(Duration::from_millis((midnight - now) as u64 + 60_000));
    post(&alices_node, &alice, gardeners, notes);
    notes += 1;
    round(&kim).await;
    assert_eq!(kim.community_diag().intros_sent.accepted, 1);
    let (_, potential) = alices_node.community_peers(&gardeners).unwrap();
    assert_eq!(potential, [kims_media]);
    round(&alices_node).await;
    let (reachable, _) = alices_node.community_peers(&gardeners).unwrap();
    assert!(reachable.contains(&kims_media), "{reachable:?}");

    // Kim's next ask, an hour on, brings referrals, and she reaches 3 of
    // them within 3 rounds.
    osp_proto::clock::advance(HOUR + Duration::from_secs(60));
    post(&alices_node, &alice, gardeners, notes);
    round(&kim).await;
    let (_, potential) = kim.community_peers(&gardeners).unwrap();
    assert!(potential.len() >= 3, "{potential:?}");
    for _ in 0..3 {
        round(&kim).await;
    }
    assert!(others(&kim, &gardeners, alices_media) >= 3);
    osp_proto::clock::reset();
}
