//! Placements and receipts on the simulated network (ADR 0049, 6.1).
//! Alice's node is a founder of Gardeners; Kim, Jimmy and Jo are founding
//! members, so Readers.
//!
//! Alice writes the community's first post and places it before any
//! other node has subscribed. Her node holds the placement, unsigned,
//! until Kim's and Jimmy's nodes have read its list of posts, and signs
//! it in its next round. Kim's and Jimmy's nodes pull it from hers, with
//! the post beside the placement, and each signs a receipt by itself in
//! the same round. Alice's node pulls the receipts,
//! and the placement is confirmed there and then on every node. Kim, a
//! Reader with no sponsorship, can't place a post of hers, and nobody
//! places someone else's.
//!
//! Jo's node subscribes eight days later. It never saw the placement's
//! first day, so it goes by the receipts: it takes the placement once
//! both have come, confirmed, and signs nothing.
//!
//! Then a post nobody's node sees for three days: its placement isn't
//! confirmed and stops being shown. Alice places it again, naming the
//! first: signed once a node has read her list again. Kim's and Jimmy's nodes take both, the first with the second,
//! sign for the second, and it's confirmed: one thread.
//!
//! The clock is moved here, so this file holds one test.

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
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, PublicKey, SecretKey,
    SignedObject,
    community::FixtureFounding,
    rpc::{ClientRequest, ClientResponse},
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

/// Gardeners, founded now by a key of its own, with `founders` and these
/// founding members, written on `node`, which subscribes to it.
async fn found(node: &Node, founders: Vec<PublicKey>, members: Vec<PublicKey>) -> CommunityId {
    let key = SecretKey::generate();
    let published = osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64);
    let founded = SignedObject::sign(
        &key,
        &Payload::Community(CommunityRecord {
            actor: key.public(),
            published,
            community: None,
            body: CommunityBody::FixtureFounding(FixtureFounding {
                name: "Gardeners".into(),
                members,
                rules: String::new(),
                founders,
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
        }),
    )
    .unwrap();
    assert!(matches!(
        node.receive_community(&founded, None).unwrap(),
        Received::Stored { .. }
    ));
    let id = CommunityId::of_founding(founded.id());
    node.subscribe_community(&id, None).await.unwrap();
    id
}

async fn ok(node: &Node, req: ClientRequest) {
    let resp = node.handle(req).await;
    assert!(matches!(resp, ClientResponse::Ok), "{resp:?}");
}

async fn refused(node: &Node, req: ClientRequest, why: &str) {
    match node.handle(req).await {
        ClientResponse::Error { message } => assert!(message.contains(why), "{message}"),
        other => panic!("expected an error with {why:?}, got {other:?}"),
    }
}

async fn pull(nodes: &[&Node]) {
    for node in nodes {
        node.pull_communities().await.unwrap();
    }
}

async fn post(node: &Node, text: &str) -> ObjectId {
    let req = ClientRequest::Post {
        content: text.into(),
        attachments: vec![],
        uploads: vec![],
        upload: None,
    };
    match node.handle(req).await {
        ClientResponse::Posted { id } => id,
        other => panic!("{other:?}"),
    }
}

/// Asks for a placement the node signs at once.
async fn place(node: &Node, community: CommunityId, post: ObjectId) -> ObjectId {
    match node
        .handle(ClientRequest::CommunityPlace { community, post })
        .await
    {
        ClientResponse::Placed { placement } => placement,
        other => panic!("{other:?}"),
    }
}

/// Asks for a placement the node holds unsigned: why it waits.
async fn place_waits(node: &Node, community: CommunityId, post: ObjectId) -> String {
    match node
        .handle(ClientRequest::CommunityPlace { community, post })
        .await
    {
        ClientResponse::PlacementWaits { waiting } => waiting.why,
        other => panic!("{other:?}"),
    }
}

/// A placement as a node holds it: its ID, whether it's confirmed,
/// whether it's shown meanwhile, and the receipts held for it.
type Held = (ObjectId, bool, bool, u32);

/// The placements of `post` a node holds, and whether one waits to be
/// signed.
async fn stands(node: &Node, community: CommunityId, post: ObjectId) -> (Vec<Held>, bool) {
    match node
        .handle(ClientRequest::CommunityPlacements { community, post })
        .await
    {
        ClientResponse::Placements {
            placements,
            waiting,
            ..
        } => (
            placements
                .into_iter()
                .map(|p| (p.placement, p.confirmed, p.shown, p.receipts))
                .collect(),
            waiting.is_some(),
        ),
        other => panic!("{other:?}"),
    }
}

async fn placements(node: &Node, community: CommunityId, post: ObjectId) -> Vec<Held> {
    stands(node, community, post).await.0
}

#[tokio::test(flavor = "multi_thread")]
async fn a_post_is_placed_witnessed_and_confirmed() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(613);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let (a, k, j, o) = (
        alice.identity(),
        kim.identity(),
        jimmy.identity(),
        jo.identity(),
    );
    let community = found(&alice, vec![a], vec![a, k, j, o]).await;

    // Alice places the community's first post before any other node has
    // subscribed. No node could see it in its first day, so hers holds
    // it, unsigned, through its own rounds. Alone, her node hasn't read
    // a membership list from anyone either, and says that first.
    let tomatoes = post(&alice, "Tomatoes").await;
    let why = place_waits(&alice, community, tomatoes).await;
    assert!(why.contains("isn't settled"), "{why}");
    pull(&[&alice]).await;
    assert_eq!(stands(&alice, community, tomatoes).await, (vec![], true));
    // She takes it back, and asks again.
    let cancel = ClientRequest::CommunityPlaceCancel {
        community,
        post: tomatoes,
    };
    ok(&alice, cancel.clone()).await;
    assert_eq!(stands(&alice, community, tomatoes).await, (vec![], false));
    refused(&alice, cancel, "no placement of that post is waiting").await;
    place_waits(&alice, community, tomatoes).await;

    let alices = media(&alice).await;
    for node in [&kim, &jimmy] {
        node.subscribe_community(&community, Some(alices))
            .await
            .unwrap();
        // Alice's node reaches theirs to pull what they sign.
        ok(
            &alice,
            ClientRequest::CommunityContact {
                community,
                endpoint: media(node).await,
            },
        )
        .await;
    }
    // Kim's and Jimmy's nodes read Alice's lists, the posts' among them.
    // In its next round Alice's node signs the placement: not confirmed
    // yet, shown on her node meanwhile.
    pull(&[&kim, &jimmy]).await;
    assert_eq!(stands(&alice, community, tomatoes).await, (vec![], true));
    pull(&[&alice]).await;
    let (held, waits) = stands(&alice, community, tomatoes).await;
    let [(placement, false, true, 0)] = held[..] else {
        panic!("{held:?}");
    };
    assert!(!waits);

    // Kim, a Reader with no sponsorship, can't place her post, and Alice
    // can't place it for her.
    let peas = post(&kim, "Peas").await;
    refused(
        &kim,
        ClientRequest::CommunityPlace {
            community,
            post: peas,
        },
        "only a Writer",
    )
    .await;
    refused(
        &alice,
        ClientRequest::CommunityPlace {
            community,
            post: peas,
        },
        "doesn't hold that post",
    )
    .await;

    // Nor her own again within a day.
    refused(
        &alice,
        ClientRequest::CommunityPlace {
            community,
            post: tomatoes,
        },
        "less than 24 hours ago",
    )
    .await;

    // Kim's node pulls it, with the post, and signs by itself.
    pull(&[&kim]).await;
    assert_eq!(
        placements(&kim, community, tomatoes).await,
        vec![(placement, false, true, 1)]
    );
    pull(&[&alice]).await;
    assert_eq!(
        placements(&alice, community, tomatoes).await,
        vec![(placement, false, true, 1)]
    );
    // Jimmy's node takes it with Kim's receipt and adds its own: two
    // members' nodes saw it.
    pull(&[&jimmy]).await;
    assert_eq!(
        placements(&jimmy, community, tomatoes).await,
        vec![(placement, true, false, 2)]
    );
    pull(&[&alice, &kim]).await;
    for node in [&alice, &kim, &jimmy] {
        assert_eq!(
            placements(node, community, tomatoes).await,
            vec![(placement, true, false, 2)]
        );
    }
    refused(
        &alice,
        ClientRequest::CommunityPlace {
            community,
            post: tomatoes,
        },
        "already placed",
    )
    .await;

    // Jo's node subscribes eight days later: it goes by the receipts,
    // and signs nothing.
    osp_proto::clock::advance(8 * 24 * HOUR);
    jo.subscribe_community(&community, Some(alices))
        .await
        .unwrap();
    pull(&[&jo, &jo]).await;
    assert_eq!(
        placements(&jo, community, tomatoes).await,
        vec![(placement, true, false, 2)]
    );

    // A post nobody's node sees for three days: unconfirmed, it stops
    // being shown on Alice's.
    let beans = post(&alice, "Beans").await;
    let first = place(&alice, community, beans).await;
    osp_proto::clock::advance(73 * HOUR);
    pull(&[&alice]).await;
    assert_eq!(
        placements(&alice, community, beans).await,
        vec![(first, false, false, 0)]
    );
    // She places it again. No node has read her list for three days, so
    // the second waits until Kim's node does, and is signed in the round
    // after: the same thread, the second naming the first.
    place_waits(&alice, community, beans).await;
    assert_eq!(
        stands(&alice, community, beans).await,
        (vec![(first, false, false, 0)], true)
    );
    pull(&[&kim, &alice]).await;
    let (held, waits) = stands(&alice, community, beans).await;
    let [(_, false, false, 0), (second, false, true, 0)] = held[..] else {
        panic!("{held:?}");
    };
    assert!(held[0].0 == first && second != first && !waits);
    // Kim's and Jimmy's nodes take both, and sign for the second.
    pull(&[&kim, &jimmy, &alice, &kim, &jimmy]).await;
    for node in [&alice, &kim, &jimmy] {
        let held = placements(node, community, beans).await;
        assert_eq!(held.len(), 2, "{held:?}");
        assert_eq!(held[0], (first, false, false, 0));
        let (id, confirmed, _, receipts) = held[1];
        assert!(id == second && confirmed && receipts >= 2, "{held:?}");
    }

    for node in [alice, kim, jimmy, jo] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
