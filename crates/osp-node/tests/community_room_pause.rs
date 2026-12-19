//! A subscription the node paused for room is resumed by the node once its
//! room has returned (ADR 0047, amended 2026-12-17): never one the owner
//! paused, only into a quarter more room than it needed, and once a day at
//! most.
//!
//! This file moves the test clock, so it holds one test.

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
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, SecretKey, SignedObject,
    community::{CommunityDelete, FixtureFounding, FixtureNote},
    rpc::{
        ClientRequest, ClientResponse, CommunitySubscription, SubscriptionCondition,
        SubscriptionState,
    },
};

const HOUR: Duration = Duration::from_secs(60 * 60);
const MB: u64 = 1 << 20;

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

async fn ok(node: &Node, req: ClientRequest) {
    let answer = node.handle(req).await;
    assert!(matches!(answer, ClientResponse::Ok), "{answer:?}");
}

fn subscription(node: &Node, community: &CommunityId) -> CommunitySubscription {
    node.community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == *community)
        .expect("not subscribed")
}

/// `community`'s live records on `node` but its own declarations, which
/// are never served: what it shows.
fn content(node: &Node, community: &CommunityId) -> Vec<ObjectId> {
    let mut shown: Vec<ObjectId> = node
        .community_live(community)
        .unwrap()
        .into_iter()
        .filter(|id| {
            let obj = node.community_record(id).unwrap().unwrap();
            let Ok(Payload::Community(r)) = obj.stored_payload() else {
                return false;
            };
            !matches!(
                r.body,
                CommunityBody::Participation(_) | CommunityBody::Withdrawal(_)
            )
        })
        .collect();
    shown.sort();
    shown
}

/// Kim's budget falls under what `community`'s essential records take, as
/// when the owner lowers it or other communities take the room: her node
/// pauses the community and removes its records.
async fn no_room(kim: &Node, community: &CommunityId, when: &str) {
    let (_, essential) = kim.community_record_bytes(community).unwrap();
    kim.set_community_quota(essential - 1).await.unwrap();
    let shown = subscription(kim, community);
    assert_eq!(shown.state, SubscriptionState::Paused, "{when}: {shown:?}");
    assert!(
        shown
            .problems
            .iter()
            .any(|p| p.contains("paused: its records need more room than its share")),
        "{when}: {shown:?}"
    );
    assert!(
        shown
            .conditions
            .contains(&SubscriptionCondition::RecordsNeedRoom),
        "{when}: {shown:?}"
    );
}

/// A few of Kim's node's rounds, and what it shows of `community` after.
async fn rounds(kim: &Node, community: &CommunityId) -> CommunitySubscription {
    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
    }
    subscription(kim, community)
}

/// Alice's node founds Gardeners; she posts 10 notes and takes 3 back. Kim
/// subscribes. Nobody presses Resume until step 6.
///
/// 1. Kim's budget falls under Gardeners' essential records: her node
///    pauses it and removes its records. Rounds with the budget still low
///    leave it paused.
/// 2. Room comes back, but an eighth more than it needed and not a quarter:
///    still paused.
/// 3. The budget is restored. Kim's node resumes Gardeners in its next
///    round, and it catches up: all of Alice's notes, and none she took
///    back.
/// 4. The budget falls and is restored again at once. Her node resumed
///    Gardeners less than a day ago, so it stays paused, 23 hours on too.
///    A day after the first time, it's resumed.
/// 5. The budget falls again, and this time Kim pauses Gardeners herself.
///    With the budget restored and more than a day gone, her node leaves
///    it paused.
/// 6. She resumes it, and it catches up.
/// 7. She pauses it while it's active. Rounds with room, a day on too,
///    leave it paused.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_for_room_ends_when_room_returns_and_the_owners_pause_never_does() {
    osp_proto::clock::reset();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(97);
    let alices_node = start(dir.path(), &net, "Alice").await;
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
    alices_node
        .subscribe_community(&gardeners, None)
        .await
        .unwrap();
    let notes: Vec<SignedObject> = (0..10)
        .map(|i| {
            let body = CommunityBody::FixtureNote(FixtureNote {
                content: format!("Note {i}"),
                media: Vec::new(),
            });
            let note = sign(&alice, Some(gardeners), body);
            write(&alices_node, &note);
            note
        })
        .collect();
    for taken_back in &notes[..3] {
        let body = CommunityBody::Delete(CommunityDelete {
            object: taken_back.id(),
        });
        write(&alices_node, &sign(&alice, Some(gardeners), body));
    }
    let alices = content(&alices_node, &gardeners);
    assert!(!alices.is_empty());

    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    let shown = rounds(&kim, &gardeners).await;
    assert_eq!(shown.catch_up, None, "{shown:?}");
    assert_eq!(content(&kim, &gardeners), alices);
    let (_, needed) = kim.community_record_bytes(&gardeners).unwrap();

    // 1. No room for its essential records: paused, and it stays so.
    no_room(&kim, &gardeners, "1").await;
    let shown = rounds(&kim, &gardeners).await;
    assert_eq!(shown.state, SubscriptionState::Paused, "1: {shown:?}");
    assert!(content(&kim, &gardeners).is_empty(), "1: it shows records");

    // 2. An eighth more than it needed isn't room enough to try again.
    kim.set_community_quota(needed + needed / 8).await.unwrap();
    let shown = rounds(&kim, &gardeners).await;
    assert_eq!(shown.state, SubscriptionState::Paused, "2: {shown:?}");

    // 3. Room again: resumed by the node, and caught up.
    kim.set_community_quota(100 * MB).await.unwrap();
    let shown = rounds(&kim, &gardeners).await;
    assert_eq!(shown.state, SubscriptionState::Active, "3: {shown:?}");
    assert_eq!(shown.catch_up, None, "3: {shown:?}");
    assert_eq!(content(&kim, &gardeners), alices, "3");
    for taken_back in &notes[..3] {
        assert!(
            !content(&kim, &gardeners).contains(&taken_back.id()),
            "3: a note Alice took back shows"
        );
    }

    // 4. Paused again within the day: not resumed again until a day after.
    no_room(&kim, &gardeners, "4").await;
    kim.set_community_quota(100 * MB).await.unwrap();
    let shown = rounds(&kim, &gardeners).await;
    assert_eq!(
        shown.state,
        SubscriptionState::Paused,
        "4, at once: {shown:?}"
    );
    osp_proto::clock::advance(23 * HOUR);
    let shown = rounds(&kim, &gardeners).await;
    assert_eq!(
        shown.state,
        SubscriptionState::Paused,
        "4, 23 hours on: {shown:?}"
    );
    osp_proto::clock::advance(2 * HOUR);
    let shown = rounds(&kim, &gardeners).await;
    assert_eq!(
        shown.state,
        SubscriptionState::Active,
        "4, a day on: {shown:?}"
    );
    assert_eq!(shown.catch_up, None, "4: {shown:?}");
    assert_eq!(content(&kim, &gardeners), alices, "4");

    // 5. Paused for room, then by Kim herself: the node leaves it paused.
    no_room(&kim, &gardeners, "5").await;
    let pause = || ClientRequest::CommunityPause {
        community: gardeners,
    };
    ok(&kim, pause()).await;
    kim.set_community_quota(100 * MB).await.unwrap();
    osp_proto::clock::advance(25 * HOUR);
    let shown = rounds(&kim, &gardeners).await;
    assert_eq!(shown.state, SubscriptionState::Paused, "5: {shown:?}");

    // 6. Her resume brings it back, caught up.
    let resume = ClientRequest::CommunityResume {
        community: gardeners,
    };
    ok(&kim, resume).await;
    let shown = rounds(&kim, &gardeners).await;
    assert_eq!(shown.state, SubscriptionState::Active, "6: {shown:?}");
    assert_eq!(shown.catch_up, None, "6: {shown:?}");
    assert_eq!(content(&kim, &gardeners), alices, "6");

    // 7. Her pause of an active community is hers too.
    ok(&kim, pause()).await;
    let shown = rounds(&kim, &gardeners).await;
    assert_eq!(
        shown.state,
        SubscriptionState::Paused,
        "7, at once: {shown:?}"
    );
    osp_proto::clock::advance(25 * HOUR);
    let shown = rounds(&kim, &gardeners).await;
    assert_eq!(
        shown.state,
        SubscriptionState::Paused,
        "7, a day on: {shown:?}"
    );
    osp_proto::clock::reset();
}
