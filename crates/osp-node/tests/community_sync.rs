//! Community records pulled between nodes over `osp/community/0` (ADR 0045
//! §2.4), on the simulated network. Alice writes on her node; Bob carries
//! the community, pulling from Alice's; Kim carries it, pulling from Bob's.
//!
//! Each pull goes from a viewing endpoint to a media endpoint, as for any
//! found post's media. Which records Bob may serve, and Kim's cursor, are
//! tested in `db::community` and `community`.

use std::path::{Path, PathBuf};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{Pulled, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, SecretKey, SignedObject,
    community::{CommunityDelete, FixtureFounding, FixtureNote},
    rpc::{ClientRequest, ClientResponse},
};

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// Someone with media and direct endpoints, on `net`.
async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    restart(root, net, name).await
}

async fn restart(root: &Path, net: &SimNet, name: &str) -> Node {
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

fn founding(by: &SecretKey, name: &str, members: &[&SecretKey]) -> (SignedObject, CommunityId) {
    let founded = sign(
        by,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: name.into(),
            members: members.iter().map(|m| m.public()).collect(),
            rules: String::new(),
        }),
    );
    let id = CommunityId::of_founding(founded.id());
    (founded, id)
}

fn note(by: &SecretKey, community: CommunityId, text: &str) -> SignedObject {
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: text.into(),
    });
    sign(by, Some(community), body)
}

fn delete(by: &SecretKey, community: CommunityId, target: &SignedObject) -> SignedObject {
    let body = CommunityBody::Delete(CommunityDelete {
        object: target.id(),
    });
    sign(by, Some(community), body)
}

/// Written on the owner's own node.
fn write(node: &Node, obj: &SignedObject) {
    assert!(matches!(
        node.receive_community(obj, None).unwrap(),
        Received::Stored { .. }
    ));
}

/// A node's live records, sorted: each node stores them in its own order.
fn live(node: &Node, community: &CommunityId) -> Vec<ObjectId> {
    let mut ids = node.community_live(community).unwrap();
    ids.sort();
    ids
}

async fn pull(node: &Node) -> Pulled {
    let pulled = node.pull_communities().await.unwrap();
    assert_eq!(pulled.failed, 0, "{pulled:?}");
    pulled
}

/// Doc 42's exit for stage 2: a record from Alice reaches Kim through Bob,
/// out of order, duplicated and across restarts, and all three derive the
/// same view. Kim never shows the note Alice took back, though her delete
/// reached Kim first, and a new epoch on Bob costs Kim a list, not records.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_from_alice_reaches_kim_through_bob() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(45);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let kim = start(dir.path(), &net, "Kim").await;

    let (alice, jimmy) = (SecretKey::generate(), SecretKey::generate());
    let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice, &jimmy]);
    let oops = note(&alice, gardeners, "Oops");
    let tomatoes = note(&alice, gardeners, "Tomatoes are in");
    let beans = note(&jimmy, gardeners, "Beans too");
    let taken_back = delete(&alice, gardeners, &oops);
    for obj in [&founded, &oops, &tomatoes, &beans, &taken_back] {
        write(&alices_node, obj);
    }

    // Out of order: Alice's delete and Jimmy's note reach Kim by another
    // way first, Jimmy's before the community's founding record.
    assert_eq!(
        kim.receive_community(&beans, None).unwrap(),
        Received::Waiting {
            missing: vec![founded.id()]
        }
    );

    bob.carry_community(&gardeners, Some(media(&alices_node).await))
        .unwrap();
    let pulled = pull(&bob).await;
    assert_eq!(pulled.stored, 4, "{pulled:?}");
    assert_eq!(live(&bob, &gardeners), live(&alices_node, &gardeners));

    // Both restart before Kim pulls; the media endpoint keeps its ID.
    let bobs_media = media(&bob).await;
    bob.shutdown().await.unwrap();
    let bob = restart(dir.path(), &net, "Bob").await;
    assert_eq!(media(&bob).await, bobs_media);
    kim.shutdown().await.unwrap();
    let kim = restart(dir.path(), &net, "Kim").await;
    assert_eq!(
        kim.receive_community(&founded, None).unwrap(),
        Received::Stored { woke: 1 }
    );
    write(&kim, &taken_back);

    kim.carry_community(&gardeners, Some(bobs_media)).unwrap();
    let pulled = pull(&kim).await;
    // Bob lists the founding record and both notes. Duplicated: what Kim
    // had already isn't fetched again. Not Alice's delete: it reached Bob
    // before its target, which Alice no longer serves, so he can't place
    // it. A delete travels the way its target did.
    assert_eq!(pulled.listed, 3, "{pulled:?}");
    assert_eq!(pulled.fetched, 1, "{pulled:?}");
    let want = live(&alices_node, &gardeners);
    assert_eq!(want, {
        let mut ids = vec![founded.id(), tomatoes.id(), beans.id()];
        ids.sort();
        ids
    });
    assert_eq!(live(&kim, &gardeners), want);
    assert_eq!(live(&bob, &gardeners), want);
    assert!(kim.community_record(&oops.id()).unwrap().is_none());

    // Alice writes again; it comes through after Kim restarts, and nothing
    // she has comes again.
    let more = note(&alice, gardeners, "Squash next week");
    write(&alices_node, &more);
    kim.shutdown().await.unwrap();
    let kim = restart(dir.path(), &net, "Kim").await;
    pull(&bob).await;
    let pulled = pull(&kim).await;
    assert_eq!((pulled.listed, pulled.fetched), (1, 1), "{pulled:?}");
    assert_eq!(live(&kim, &gardeners), live(&alices_node, &gardeners));

    // A new epoch on Bob: Kim lists from the start, and fetches nothing.
    bob.new_community_epoch().unwrap();
    let pulled = pull(&kim).await;
    assert_eq!(pulled.new_epochs, 5, "a cursor per scope: {pulled:?}");
    assert_eq!(pulled.listed, 4, "{pulled:?}");
    assert_eq!(pulled.fetched, 0, "{pulled:?}");
    // And then carries on from where that left it.
    let pulled = pull(&kim).await;
    assert_eq!((pulled.new_epochs, pulled.listed), (0, 0), "{pulled:?}");
}

/// ADR 0045 §2.5, as `osp community fixture` and `osp community carry` do
/// it: Alice's node makes a test community signed by her identity, Kim's
/// carries it from Alice's, and Jimmy's note in it comes through with the
/// founding record. Both nodes say in their status that they're built for
/// testing.
#[tokio::test(flavor = "multi_thread")]
async fn a_fixture_community_syncs_between_nodes() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(52);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = SecretKey::generate();

    let ClientResponse::Community { id: gardeners } = alices_node
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alices_node.identity(), jimmy.public()],
        })
        .await
    else {
        panic!("no community made");
    };
    let founded = alices_node
        .community_record(&gardeners.founding())
        .unwrap()
        .expect("the founding record is stored");
    assert_eq!(founded.signer(), alices_node.identity());
    let beans = note(&jimmy, gardeners, "Beans are in");
    write(&alices_node, &beans);

    let carried = kim
        .handle(ClientRequest::CarryCommunity {
            community: gardeners,
            peer: Some(media(&alices_node).await),
        })
        .await;
    assert!(matches!(carried, ClientResponse::Ok), "{carried:?}");
    let pulled = pull(&kim).await;
    assert_eq!(pulled.stored, 2, "{pulled:?}");
    assert_eq!(live(&kim, &gardeners), live(&alices_node, &gardeners));

    for node in [&alices_node, &kim] {
        let ClientResponse::Status(status) = node.handle(ClientRequest::Status).await else {
            panic!("no status");
        };
        assert!(status.community_fixtures);
    }
}

/// A community of 1,050 notes crosses the `ids` page of 1,000 and many
/// `get` pages of 100, and comes whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_community_bigger_than_a_page_comes_whole() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(46);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;

    let alice = SecretKey::generate();
    let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
    write(&alices_node, &founded);
    for i in 0..1_050 {
        write(&alices_node, &note(&alice, gardeners, &format!("Note {i}")));
    }

    bob.carry_community(&gardeners, Some(media(&alices_node).await))
        .unwrap();
    let pulled = pull(&bob).await;
    assert_eq!(
        (pulled.listed, pulled.fetched, pulled.stored),
        (1_051, 1_051, 1_051),
        "{pulled:?}"
    );
    assert_eq!(live(&bob, &gardeners), live(&alices_node, &gardeners));
    let pulled = pull(&bob).await;
    assert_eq!(pulled.listed, 0, "{pulled:?}");
}
