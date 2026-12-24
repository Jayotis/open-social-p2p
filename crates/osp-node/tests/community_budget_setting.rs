//! The community budget and each subscription as the owner's requests give
//! them to the app (Doc 44, R2 to R4): the budget read and set, applied at
//! once, kept in config.toml and still in force after the node restarts;
//! the disk floor's state; the community's name; and the named conditions
//! for the disk floor and for a record of the owner's own finding no room.

use std::path::{Path, PathBuf};

use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::FixtureFounding,
    rpc::{
        ClientRequest, ClientResponse, CommunityBudgetInfo, CommunitySubscription,
        SubscriptionCondition,
    },
};

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn spawn(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

fn sign(by: &SecretKey, body: CommunityBody) -> SignedObject {
    let published = osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64);
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published,
        community: None,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

async fn budget(node: &Node, req: ClientRequest) -> CommunityBudgetInfo {
    match node.handle(req).await {
        ClientResponse::CommunityBudget(b) => b,
        other => panic!("{other:?}"),
    }
}

async fn shown(node: &Node, community: &CommunityId) -> CommunitySubscription {
    match node.handle(ClientRequest::CommunitySubscriptions).await {
        ClientResponse::Subscriptions { subscriptions, .. } => subscriptions
            .into_iter()
            .find(|s| s.community == *community)
            .expect("not subscribed"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_budget_applies_at_once_and_holds_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(73);
    let mut config = Config::local_test("Kim");
    config.endpoints.enabled = true;
    Node::init(&home(root, "Kim"), &config).unwrap();
    let kim = spawn(root, &net, "Kim").await;

    // A community Kim may write in, founded by someone else, written on her
    // node, which subscribes to it.
    let founder = SecretKey::generate();
    let founded = sign(
        &founder,
        CommunityBody::FixtureFounding(FixtureFounding {
            // What a terminal or a screen would act on isn't in her answer.
            name: "Gardeners\u{202e}\u{7}".into(),
            members: vec![founder.public(), kim.identity()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    );
    assert!(matches!(
        kim.receive_community(&founded, None).unwrap(),
        Received::Stored { .. }
    ));
    let gardeners = CommunityId::of_founding(founded.id());
    kim.subscribe_community(&gardeners, None).await.unwrap();

    // The node's own value, and what's counted: the records and files the
    // subscriptions hold, as the budget charges them.
    let first = budget(&kim, ClientRequest::CommunityBudget).await;
    assert_eq!(first.budget_mb, config.storage.community_quota_mb);
    assert!(!first.under_floor);
    let sub = shown(&kim, &gardeners).await;
    assert_eq!(sub.name.as_deref(), Some("Gardeners"), "{sub:?}");
    // She's one of the fixture's members, so leaving would be public.
    assert!(sub.recognized_member, "{sub:?}");
    assert!(sub.conditions.is_empty(), "{sub:?}");
    assert_eq!(first.counted_bytes, sub.records_bytes + sub.held_bytes);

    // Nothing isn't a budget.
    match kim
        .handle(ClientRequest::SetCommunityBudget { mb: 0 })
        .await
    {
        ClientResponse::Error { message } => assert!(message.contains("from 1 MB"), "{message}"),
        other => panic!("{other:?}"),
    }

    // Set: the answer, and config.toml.
    let set = budget(&kim, ClientRequest::SetCommunityBudget { mb: 64 }).await;
    assert_eq!(set.budget_mb, 64);
    let saved = Config::load(&home(root, "Kim").join("config.toml")).unwrap();
    assert_eq!(saved.storage.community_quota_mb, 64);

    // Her own record finds no room: the node names it, until room is found
    // for her again.
    let (_, essential) = kim.community_record_bytes(&gardeners).unwrap();
    kim.set_community_quota(essential + 200).await.unwrap();
    let long = "a".repeat(4000);
    assert!(
        kim.post_community_note(&gardeners, &long, Vec::new())
            .is_err(),
        "her note fitted in 200 bytes"
    );
    let sub = shown(&kim, &gardeners).await;
    assert!(
        sub.conditions
            .contains(&SubscriptionCondition::OwnPostNoRoom),
        "{sub:?}"
    );
    budget(&kim, ClientRequest::SetCommunityBudget { mb: 64 }).await;
    let sub = shown(&kim, &gardeners).await;
    assert!(
        !sub.conditions
            .contains(&SubscriptionCondition::OwnPostNoRoom),
        "{sub:?}"
    );
    kim.post_community_note(&gardeners, "hello", Vec::new())
        .unwrap();

    // The disk under its floor: said in the budget and on each subscription.
    kim.set_community_disk_floor(u64::MAX);
    let under = budget(&kim, ClientRequest::SetCommunityBudget { mb: 32 }).await;
    assert!(under.under_floor);
    let sub = shown(&kim, &gardeners).await;
    assert!(
        sub.conditions
            .contains(&SubscriptionCondition::DiskNearlyFull),
        "{sub:?}"
    );
    kim.set_community_disk_floor(0);
    let over = budget(&kim, ClientRequest::SetCommunityBudget { mb: 48 }).await;
    assert!(!over.under_floor);
    assert!(shown(&kim, &gardeners).await.conditions.is_empty());

    // Still 48 after a restart.
    kim.shutdown().await.unwrap();
    let kim = spawn(root, &net, "Kim").await;
    let again = budget(&kim, ClientRequest::CommunityBudget).await;
    assert_eq!(again.budget_mb, 48);
}

/// `osp community note`, in test builds only: a note posted with a file
/// from the node's machine, so a lab node's community has posts and files
/// for the device checks (Doc 44, R6). The file is held whole for the
/// community, and a path that isn't a file posts nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_test_note_from_the_command_line_carries_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(74);
    let mut config = Config::local_test("Kim");
    config.endpoints.enabled = true;
    Node::init(&home(root, "Kim"), &config).unwrap();
    let kim = spawn(root, &net, "Kim").await;
    let gardeners = match kim
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![kim.identity()],
        })
        .await
    {
        ClientResponse::Community { id } => id,
        other => panic!("{other:?}"),
    };
    let before = shown(&kim, &gardeners).await;

    let bytes = vec![7u8; 300_000];
    let file = root.join("photo.bin");
    std::fs::write(&file, &bytes).unwrap();
    match kim
        .handle(ClientRequest::CommunityFixtureNote {
            community: gardeners,
            text: "a photo".into(),
            attach: Some(file),
        })
        .await
    {
        ClientResponse::Posted { .. } => {}
        other => panic!("{other:?}"),
    }
    let blob = osp_proto::BlobHash::from_bytes(*iroh_blobs::Hash::new(&bytes).as_bytes());
    let (whole, held_for) = kim.community_file(&blob).await.unwrap();
    assert!(whole);
    assert_eq!(held_for, vec![gardeners]);
    let after = shown(&kim, &gardeners).await;
    assert!(after.records_bytes > before.records_bytes, "{after:?}");

    match kim
        .handle(ClientRequest::CommunityFixtureNote {
            community: gardeners,
            text: "nothing attached".into(),
            attach: Some(root.join("missing.bin")),
        })
        .await
    {
        ClientResponse::Error { .. } => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(
        shown(&kim, &gardeners).await.records_bytes,
        after.records_bytes
    );
}
