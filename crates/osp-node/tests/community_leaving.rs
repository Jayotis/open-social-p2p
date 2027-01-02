//! Leaving recognized membership on the simulated network (ADR 0048,
//! "Delivering the withdrawal", part 5.3c). Kim, a founding member,
//! unsubscribes: her node signs a withdrawal and pushes it with `deliver`,
//! since nobody pulls from a node that left. Alice's node takes it through
//! its ordinary checks, and pull sync carries it on from there.
//!
//! Rejoining moves the clock, so it's in `community_rejoining`.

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
    community::{CommunityResponse, FixtureFounding, FixtureNote},
    rpc::{
        ClientRequest, ClientResponse, CommunityLeaving, CommunityMembership,
        CommunitySubscription, LeavingState, MembershipStatus,
    },
    standing::MembershipWithdrawal,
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

/// `community`'s subscription as the owner's request gives it.
async fn owner_view(node: &Node, community: &CommunityId) -> CommunitySubscription {
    match node.handle(ClientRequest::CommunitySubscriptions).await {
        ClientResponse::Subscriptions { subscriptions, .. } => subscriptions
            .into_iter()
            .find(|s| s.community == *community)
            .expect("not subscribed"),
        other => panic!("{other:?}"),
    }
}

/// The communities `node`'s owner left whose other members may not know
/// yet, as the owner's request gives them.
async fn leavings(node: &Node) -> Vec<CommunityLeaving> {
    match node.handle(ClientRequest::CommunitySubscriptions).await {
        ClientResponse::Subscriptions { leavings, .. } => leavings,
        other => panic!("{other:?}"),
    }
}

async fn unsubscribe(node: &Node, community: CommunityId) {
    let resp = node
        .handle(ClientRequest::CommunityUnsubscribe { community })
        .await;
    assert!(matches!(resp, ClientResponse::Ok), "{resp:?}");
}

/// Kim, a founding member, leaves with 4 nodes on her delivery list and all
/// but Alice's offline. Her withdrawal reaches Alice's, one peer tried a
/// round, the others kept for later; Bob's node, back online, gets it from
/// Alice's by pulling. Kim's node meanwhile pulls nothing of the community.
/// Jimmy, who never held standing, leaves privately: nothing is signed.
#[tokio::test(flavor = "multi_thread")]
async fn a_members_leaving_reaches_the_node_online_and_spreads_by_pull() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(61);
    let alice = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let carol = start(dir.path(), &net, "Carol").await;
    let dave = start(dir.path(), &net, "Dave").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let founder = SecretKey::generate();
    let gardeners = found(&alice, &founder, vec![founder.public(), kim.identity()]).await;
    let alices = media(&alice).await;
    for node in [&bob, &carol, &dave, &kim, &jimmy] {
        node.subscribe_community(&gardeners, Some(alices))
            .await
            .unwrap();
    }
    let others = [media(&bob).await, media(&carol).await, media(&dave).await];
    // Kim's node knows the others too, given as contacts.
    for peer in others {
        kim.subscribe_community(&gardeners, Some(peer))
            .await
            .unwrap();
    }

    // The owner's answers say whether leaving would be public (Doc 44, R2),
    // and name the community from its founding record.
    let shown = owner_view(&alice, &gardeners).await;
    assert_eq!(shown.name.as_deref(), Some("Gardeners"), "{shown:?}");
    let shown = owner_view(&jimmy, &gardeners).await;
    assert!(!shown.recognized_member, "{shown:?}");
    unsubscribe(&jimmy, gardeners).await;
    assert!(
        jimmy.membership_leaving().unwrap().is_empty(),
        "never a member"
    );
    assert!(leavings(&jimmy).await.is_empty());

    // Pausing signs nothing.
    for req in [
        ClientRequest::CommunityPause {
            community: gardeners,
        },
        ClientRequest::CommunityResume {
            community: gardeners,
        },
    ] {
        assert!(matches!(kim.handle(req).await, ClientResponse::Ok));
        assert!(kim.membership_leaving().unwrap().is_empty());
    }

    for peer in others {
        assert!(net.set_online(peer, false));
    }
    // Kim's node hasn't read anyone's membership list, so what she is there
    // isn't known yet (ADR 0048 §5.7): it doesn't say she's no member.
    let shown = owner_view(&kim, &gardeners).await;
    assert!(shown.recognized_member, "{shown:?}");
    assert_eq!(
        shown.membership,
        Some(CommunityMembership {
            status: MembershipStatus::Pending,
            role: None,
            vouching: true,
            offers: Vec::new(),
        })
    );
    // Asking signs nothing.
    assert!(kim.membership_leaving().unwrap().is_empty());
    unsubscribe(&kim, gardeners).await;
    let told = leavings(&kim).await;
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(
        (told[0].community, told[0].state, told[0].confirmed),
        (gardeners, LeavingState::Delivering, 0)
    );
    let leaving = kim.membership_leaving().unwrap();
    assert_eq!(leaving.len(), 1);
    assert_eq!((leaving[0].held, leaving[0].peers), (0, 4));
    // One peer a round: those offline keep their place, an hour on.
    for _ in 0..4 {
        kim.deliver_withdrawals_now().await.unwrap();
        if kim.membership_leaving().unwrap()[0].held == 1 {
            break;
        }
    }
    let leaving = &kim.membership_leaving().unwrap()[0];
    assert_eq!(
        (leaving.held, leaving.peers, leaving.state),
        (1, 3, Delivery::Delivering)
    );
    assert_eq!(withdrawals(&alice, &gardeners), [kim.identity()]);
    // She's told that it got to a node, and is still going out.
    let told = leavings(&kim).await;
    assert_eq!(
        (told[0].state, told[0].confirmed),
        (LeavingState::Delivering, 1)
    );
    // Nothing more is due this hour.
    kim.deliver_withdrawals_now().await.unwrap();
    assert_eq!(kim.membership_leaving().unwrap()[0].held, 1);

    // From Alice's, ordinary sync carries it.
    assert!(net.set_online(others[0], true));
    let pulled = bob.pull_communities().await.unwrap();
    assert_eq!(pulled.failed, 0, "{pulled:?}");
    assert_eq!(withdrawals(&bob, &gardeners), [kim.identity()]);

    // Kim's node, unsubscribed, pulls nothing of the community.
    assert!(kim.community_subscriptions().unwrap().is_empty());
    let pulled = kim.pull_communities().await.unwrap();
    assert_eq!((pulled.listed, pulled.stored), (0, 0));

    for node in [alice, bob, carol, dave, kim, jimmy] {
        node.shutdown().await.unwrap();
    }
}

/// `deliver` takes a membership withdrawal in a community the node carries,
/// through its ordinary checks, and nothing else; asking twice is held
/// twice. Taking one notes nothing about who pushed it: it isn't work.
#[tokio::test(flavor = "multi_thread")]
async fn deliver_takes_only_a_withdrawal_in_a_community_it_carries() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(62);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let founder = SecretKey::generate();
    let gardeners = found(&alice, &founder, vec![founder.public()]).await;
    let elsewhere = CommunityId::from_bytes([9; 32]);
    let alices = media(&alice).await;
    let peers_before = alice.community_peers(&gardeners).unwrap();
    let partners_before = alice.community_partners(&gardeners).unwrap();

    let push = |community: CommunityId, record: SignedObject| {
        let kim = &kim;
        async move {
            kim.deliver_community_record(alices, community, record)
                .await
                .unwrap()
        }
    };
    let refused = |answer: CommunityResponse, why: &str| match answer {
        CommunityResponse::Refused { reason } => assert!(reason.contains(why), "{reason}"),
        other => panic!("not refused: {other:?}"),
    };
    let note = sign(
        &founder,
        Some(gardeners),
        CommunityBody::FixtureNote(FixtureNote {
            content: "Beans".into(),
            media: Vec::new(),
        }),
    );
    refused(push(gardeners, note).await, "only a membership withdrawal");
    let leave = |c: CommunityId| {
        sign(
            &founder,
            Some(c),
            CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after: None }),
        )
    };
    refused(push(elsewhere, leave(elsewhere)).await, "doesn't carry");
    refused(push(gardeners, leave(elsewhere)).await, "another community");
    let ok = leave(gardeners);
    for _ in 0..2 {
        assert!(matches!(
            push(gardeners, ok.clone()).await,
            CommunityResponse::Held
        ));
    }
    assert_eq!(withdrawals(&alice, &gardeners), [founder.public()]);
    assert_eq!(alice.community_peers(&gardeners).unwrap(), peers_before);
    assert_eq!(
        alice.community_partners(&gardeners).unwrap(),
        partners_before
    );

    for node in [alice, kim] {
        node.shutdown().await.unwrap();
    }
}
