//! Rejoining recognized membership on the simulated network (ADR 0048,
//! "Signed by the node, on the owner's word", part 5.3c). It moves the
//! clock 24 hours, so it's a test file of its own.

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
    CommunityBody, CommunityId, CommunityRecord, Payload, PublicKey, SecretKey, SignedObject,
    community::FixtureFounding,
    rpc::{ClientRequest, ClientResponse},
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

/// Kim leaves, and her withdrawal reaches Alice's node. She subscribes
/// again: nothing is signed until her node has caught up and read the
/// membership list, nor before 24 hours after her withdrawal. Then her
/// node signs the reactivation, and the outbox empties.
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
    unsubscribe(&kim, gardeners).await;
    kim.deliver_withdrawals_now().await.unwrap();
    assert_eq!(withdrawals(&alice, &gardeners), [kim.identity()]);
    assert_eq!(kim.membership_leaving().unwrap()[0].held, 1);

    // Back: caught up and its membership read, but not 24 hours yet.
    kim.subscribe_community(&gardeners, Some(alices))
        .await
        .unwrap();
    kim.rejoin_community_now(&gardeners).unwrap();
    assert!(reactivations(&kim, &gardeners).is_empty(), "not caught up");
    kim.pull_communities().await.unwrap();
    assert_eq!(withdrawals(&kim, &gardeners), [kim.identity()]);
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
    // Once is enough.
    kim.rejoin_community_now(&gardeners).unwrap();
    assert_eq!(reactivations(&kim, &gardeners).len(), 1);

    for node in [alice, kim] {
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
