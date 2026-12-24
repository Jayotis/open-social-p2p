//! Rejoining recognized membership on the simulated network (ADR 0048,
//! "Signed by the node, on the owner's word", part 5.3c). It moves the
//! clock 24 hours, so it's a test file of its own.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Delivery, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, PublicKey, SecretKey, SignedObject,
    community::FixtureFounding,
    rpc::{
        ClientRequest, ClientResponse, CommunityMembership, LeavingState, MemberRole,
        MembershipStatus,
    },
    standing::{Level, REJOIN_AFTER_MS, Status},
};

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

/// A test community founded by `founder`, with these founding members,
/// written on `node`, which subscribes to it.
async fn found(node: &Node, founder: &SecretKey, members: Vec<PublicKey>) -> CommunityId {
    let founded = sign(
        founder,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members,
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    );
    assert!(matches!(
        node.receive_community(&founded, None).unwrap(),
        Received::Stored { .. }
    ));
    let id = CommunityId::of_founding(founded.id());
    node.subscribe_community(&id, None).await.unwrap();
    id
}

/// The membership withdrawals `node` holds in `community`, by their author.
fn withdrawals(node: &Node, community: &CommunityId) -> Vec<PublicKey> {
    node.community_live(community)
        .unwrap()
        .iter()
        .filter_map(|id| {
            let obj = node.community_record(id).unwrap()?;
            match obj.verify().unwrap() {
                Payload::Community(r) if r.body.kind() == "membership_withdrawal" => Some(r.actor),
                _ => None,
            }
        })
        .collect()
}

async fn unsubscribe(node: &Node, community: CommunityId) {
    let resp = node
        .handle(ClientRequest::CommunityUnsubscribe { community })
        .await;
    assert!(matches!(resp, ClientResponse::Ok), "{resp:?}");
}

/// Where `node`'s owner is told they stand in `community` (ADR 0048 §5.7),
/// if subscribed, and the leavings they're told of, with how many nodes
/// confirmed each.
async fn told(
    node: &Node,
    community: &CommunityId,
) -> (Option<CommunityMembership>, Vec<(LeavingState, u32)>) {
    match node.handle(ClientRequest::CommunitySubscriptions).await {
        ClientResponse::Subscriptions {
            subscriptions,
            leavings,
        } => (
            subscriptions
                .iter()
                .find(|s| s.community == *community)
                .and_then(|s| s.membership.clone()),
            leavings.iter().map(|l| (l.state, l.confirmed)).collect(),
        ),
        other => panic!("{other:?}"),
    }
}

fn stands(status: MembershipStatus, role: Option<MemberRole>) -> Option<CommunityMembership> {
    Some(CommunityMembership {
        status,
        role,
        vouching: true,
        offers: Vec::new(),
    })
}

/// Kim leaves, and her withdrawal reaches Alice's node. She subscribes
/// again: nothing is signed until her node has caught up and read the
/// membership list, nor before 24 hours after her withdrawal. Then her
/// node signs the reactivation, and the outbox empties. All along she's told
/// where she stands, with the hour she'll be a member again.
#[tokio::test(flavor = "multi_thread")]
async fn rejoining_signs_the_reactivation_after_catch_up_and_24_hours() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(63);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let founder = SecretKey::generate();
    let gardeners = found(&alice, &founder, vec![founder.public(), kim.identity()]).await;
    let alices = media(&alice).await;
    kim.subscribe_community(&gardeners, Some(alices))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    let reader = Some(MemberRole::Reader);
    let member = (stands(MembershipStatus::Member, reader), Vec::new());
    assert_eq!(told(&kim, &gardeners).await, member);
    unsubscribe(&kim, gardeners).await;
    kim.deliver_withdrawals_now().await.unwrap();
    assert_eq!(withdrawals(&alice, &gardeners), [kim.identity()]);
    assert_eq!(kim.membership_leaving().unwrap()[0].held, 1);
    assert_eq!(
        told(&kim, &gardeners).await,
        (None, vec![(LeavingState::Delivering, 1)])
    );

    // Back: caught up and its membership read, but not 24 hours yet.
    kim.subscribe_community(&gardeners, Some(alices))
        .await
        .unwrap();
    let pending = (stands(MembershipStatus::Pending, None), Vec::new());
    assert_eq!(told(&kim, &gardeners).await, pending);
    kim.rejoin_community_now(&gardeners).unwrap();
    assert!(reactivations(&kim, &gardeners).is_empty(), "not caught up");
    kim.pull_communities().await.unwrap();
    assert_eq!(withdrawals(&kim, &gardeners), [kim.identity()]);
    let (now, leaving) = told(&kim, &gardeners).await;
    let Some(CommunityMembership {
        status:
            MembershipStatus::Withdrawn {
                since_ms,
                again_ms: Some(again),
            },
        role,
        ..
    }) = now
    else {
        panic!("{now:?}");
    };
    assert_eq!((again - since_ms, role), (REJOIN_AFTER_MS, reader));
    assert!(leaving.is_empty(), "her page says where she stands");
    kim.rejoin_community_now(&gardeners).unwrap();
    assert!(
        reactivations(&kim, &gardeners).is_empty(),
        "within 24 hours"
    );
    assert_eq!(kim.membership_leaving().unwrap().len(), 1);

    osp_proto::clock::advance(Duration::from_secs(24 * 60 * 60 + 60));
    kim.rejoin_community_now(&gardeners).unwrap();
    assert_eq!(reactivations(&kim, &gardeners), [kim.identity()]);
    assert!(kim.membership_leaving().unwrap().is_empty(), "emptied");
    assert_eq!(told(&kim, &gardeners).await, member);
    // Once is enough.
    kim.rejoin_community_now(&gardeners).unwrap();
    assert_eq!(reactivations(&kim, &gardeners).len(), 1);

    for node in [alice, kim] {
        node.shutdown().await.unwrap();
    }
}

/// Kim, a founding member and a Writer, leaves while Bob's node is
/// offline. Her withdrawal reaches Alice's, Carol's and Dave's, so its
/// delivery is done, and later her node's remains of the community go too.
/// She subscribes again through Bob's node alone, which never got it: her
/// node stores her withdrawal again from its own copy, so she stays
/// withdrawn, vouching for no one and signing nothing for 24 hours. Then
/// her reactivation names it, and she's a Reader again, not a Writer.
#[tokio::test(flavor = "multi_thread")]
async fn rejoining_through_a_peer_without_her_withdrawal_still_waits_and_ends_roles() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(64);
    let alice = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let carol = start(dir.path(), &net, "Carol").await;
    let dave = start(dir.path(), &net, "Dave").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let founder = SecretKey::generate();
    let founded = sign(
        &founder,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![founder.public(), kim.identity()],
            rules: String::new(),
            founders: Vec::new(),
            writers: vec![kim.identity()],
            restricted: Vec::new(),
        }),
    );
    alice.receive_community(&founded, None).unwrap();
    let gardeners = CommunityId::of_founding(founded.id());
    alice.subscribe_community(&gardeners, None).await.unwrap();
    let alices = media(&alice).await;
    for node in [&bob, &carol, &dave, &kim] {
        node.subscribe_community(&gardeners, Some(alices))
            .await
            .unwrap();
    }
    let (bobs, carols, daves) = (media(&bob).await, media(&carol).await, media(&dave).await);
    for peer in [carols, daves] {
        kim.subscribe_community(&gardeners, Some(peer))
            .await
            .unwrap();
    }
    kim.pull_communities().await.unwrap();
    let writer = kim
        .community_standing_now(&gardeners, &kim.identity())
        .unwrap();
    assert_eq!(writer.level, Level::Writer);

    assert!(net.set_online(bobs, false));
    unsubscribe(&kim, gardeners).await;
    for _ in 0..3 {
        kim.deliver_withdrawals_now().await.unwrap();
    }
    let left = &kim.membership_leaving().unwrap()[0];
    assert_eq!((left.held, left.state), (3, Delivery::Delivered));
    kim.remove_former_now(&gardeners).unwrap();

    // Back through Bob's node alone, which never got her withdrawal.
    assert!(net.set_online(bobs, true));
    for peer in [alices, carols, daves] {
        assert!(net.set_online(peer, false));
    }
    kim.subscribe_community(&gardeners, Some(bobs))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    assert!(withdrawals(&bob, &gardeners).is_empty(), "Bob's is stale");
    kim.rejoin_community_now(&gardeners).unwrap();
    assert_eq!(withdrawals(&kim, &gardeners), [kim.identity()]);
    let back = kim
        .community_standing_now(&gardeners, &kim.identity())
        .unwrap();
    assert!(matches!(back.status, Status::Withdrawn { .. }), "{back:?}");
    assert_eq!(back.level, Level::Visitor);
    assert!(
        reactivations(&kim, &gardeners).is_empty(),
        "within 24 hours"
    );

    osp_proto::clock::advance(Duration::from_secs(24 * 60 * 60 + 60));
    kim.rejoin_community_now(&gardeners).unwrap();
    assert_eq!(reactivations(&kim, &gardeners), [kim.identity()]);
    let again = kim
        .community_standing_now(&gardeners, &kim.identity())
        .unwrap();
    assert_eq!(again.level, Level::Reader, "her role ended for good");

    for node in [alice, bob, carol, dave, kim] {
        node.shutdown().await.unwrap();
    }
}

/// The membership reactivations `node` holds in `community`, by author.
fn reactivations(node: &Node, community: &CommunityId) -> Vec<PublicKey> {
    node.community_live(community)
        .unwrap()
        .iter()
        .filter_map(|id| {
            let obj = node.community_record(id).unwrap()?;
            match obj.verify().unwrap() {
                Payload::Community(r) if r.body.kind() == "membership_reactivation" => {
                    Some(r.actor)
                }
                _ => None,
            }
        })
        .collect()
}
