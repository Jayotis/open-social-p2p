//! ADR 0051's variant B on the simulated network (accepted for
//! exploration, 2026-12-08): not knowing never causes a download. Kim's node
//! fetches a file only from a peer it has reason to think holds it, and a
//! file with no holder known waits, without a fetch, until one is.

use std::path::{Path, PathBuf};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{Received, Scarcity},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
};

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
        scarcity: Scarcity::B,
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

/// `mb` megabytes no other file shares.
fn some_file(dir: &Path, name: &str, mb: usize) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0; mb << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    path
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

/// Alice's node founds Gardeners and posts a note with a 4 MB file.
async fn gardeners(root: &Path, net: &SimNet) -> (Node, CommunityId, CommunityMedia) {
    let node = start(root, net, "Alice").await;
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
    let id = CommunityId::of_founding(founded.id());
    write(&node, &founded);
    node.subscribe_community(&id, None).await.unwrap();
    let file = node
        .import_community_file(&id, &some_file(root, "one", 4))
        .await
        .unwrap();
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: "one".into(),
        media: vec![file],
    });
    write(&node, &sign(&alice, Some(id), body));
    (node, id, file)
}

/// Bob subscribes through Alice with no room for the file. Kim subscribes
/// through Bob, her only peer. His `have` answer says he doesn't hold it:
/// she has heard from every ready peer, so the file is to copy, but no
/// holder is known, and she never fetches it, where variant A asks him
/// anyway. Bob then fetches it from Alice, whose claim he holds, without
/// asking her again. Kim still knows only his no, and waits. Once his claim
/// comes she fetches it from him, a known holder, and its deferral closes
/// as she holds it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_with_no_holder_known_is_never_fetched() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(82);
    let (alice, id, one) = gardeners(root, &net).await;

    let bob = start(root, &net, "Bob").await;
    bob.set_community_quota(MB).await.unwrap();
    bob.subscribe_community(&id, Some(media(&alice).await))
        .await
        .unwrap();
    bob.pull_communities().await.unwrap();
    assert!(!held(&bob, &one.blob).await, "Bob had no room for it");
    let bobs = media(&bob).await;

    let kim = start(root, &net, "Kim").await;
    kim.subscribe_community(&id, Some(bobs)).await.unwrap();
    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
    }
    assert!(!held(&kim, &one.blob).await);
    let first = kim.community_diag();
    assert_eq!(first.fetches.started, 0, "Kim fetched with no holder known");
    assert!(first.scarcity.to_copy >= 3, "{:?}", first.scarcity);
    assert!(
        first.scarcity.eligible_no_holder >= 3,
        "{:?}",
        first.scarcity
    );
    assert_eq!(first.scarcity.eligible_to_copy, 1, "{:?}", first.scarcity);
    assert_eq!(kim.community_deferrals().unwrap(), 1);

    // Bob gets room and fetches it from Alice, a holder he knows.
    bob.set_community_quota(64 * MB).await.unwrap();
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &one.blob).await, "Bob didn't fetch it");
    assert_eq!(attempts_explored(&bob), 0);

    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &one.blob).await);
    assert_eq!(kim.community_diag().fetches.started, 0);

    // His claim: a holder she knows.
    kim.note_community_claim(&id, &one.blob, &bobs).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "Kim didn't fetch it");
    assert_eq!(attempts_explored(&kim), 0);
    kim.pull_communities().await.unwrap();
    let last = kim.community_diag().scarcity;
    assert_eq!(last.closed_held, 1, "{last:?}");
    assert_eq!(kim.community_deferrals().unwrap(), 0);
    let (reachable, _) = kim.community_peers(&id).unwrap();
    assert!(reachable.contains(&bobs));
}

/// Fetch attempts of peers nothing current was known of.
fn attempts_explored(node: &Node) -> u64 {
    let a = node.community_diag().selection.explored;
    a.completed + a.busy + a.not_hosting + a.bad_data + a.unreachable + a.failed + a.handed_on
}
