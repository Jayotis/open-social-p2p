//! Picking sources for a community's files on the simulated network (ADR
//! 0047 §4.4, amended 2026-12-07): Kim's node asks known holders first, and
//! a file whose only reachable peer said lately that it doesn't hold it
//! isn't picked again until new evidence comes. The peer that said no
//! loses nothing by it.

use std::path::{Path, PathBuf};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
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
        // What this file tests came before ADR 0047's 2026-12-13 amendment,
        // and its fixtures count on peers asked at random for new posts' files.
        community_announce: false,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

/// As `start`, with no file's own wait (ADR 0047, amended 2026-12-11),
/// which has its own test (`community_file_wait`): for what a source's
/// word does alone.
async fn start_without_file_waits(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_file_wait: std::time::Duration::ZERO,
        // What this file tests came before ADR 0047's 2026-12-13 amendment,
        // and its fixtures count on peers asked at random for new posts' files.
        community_announce: false,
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

fn attempts(a: &osp_node::community::AttemptsByOutcome) -> u64 {
    a.completed + a.busy + a.not_hosting + a.bad_data + a.unreachable + a.failed + a.handed_on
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

/// Bob subscribes through Alice with room for records but not the file.
/// Kim subscribes through Bob, so Bob is her only peer: asked for the file,
/// he says he doesn't hold it (ADR 0047, amended 2026-12-10: asking for the
/// file is the question), and she stops picking it, round after round,
/// without asking him again. Bob then fetches it, which Kim can't know yet:
/// she still doesn't pick it. Once he claims it, as a `have` answer would,
/// she fetches it from him at once, a holder she knows. He stays her
/// reachable peer throughout, his claims taken. Kim's node has no file's
/// own wait here: with one, the file would wait 15 minutes after Bob's no,
/// claim or not.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_no_peer_holds_waits_for_new_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(81);
    let (alice, id, one) = gardeners(root, &net).await;

    let bob = start(root, &net, "Bob").await;
    bob.set_community_quota(MB).await.unwrap();
    bob.subscribe_community(&id, Some(media(&alice).await))
        .await
        .unwrap();
    bob.pull_communities().await.unwrap();
    assert!(!held(&bob, &one.blob).await, "Bob had no room for it");
    let bobs = media(&bob).await;

    let kim = start_without_file_waits(root, &net, "Kim").await;
    kim.subscribe_community(&id, Some(bobs)).await.unwrap();
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &one.blob).await);
    let first = kim.community_diag();
    let said_no = first.selection.no_have + first.selection.no_fetch;
    assert!(said_no >= 1, "{:?}", first.selection);

    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
    }
    let later = kim.community_diag();
    assert_eq!(
        later.fetches.started, first.fetches.started,
        "Kim asked Bob again"
    );
    assert!(later.selection.no_source >= first.selection.no_source + 3);

    // Bob gets room and fetches it from Alice. Kim's last word from him is
    // still his no.
    bob.set_community_quota(64 * MB).await.unwrap();
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &one.blob).await, "Bob didn't fetch it");
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &one.blob).await);
    assert_eq!(kim.community_diag().fetches.started, first.fetches.started);

    // His claim comes: new evidence. She fetches from a holder she knows;
    // the one explored attempt is her first ask, which he said no to.
    kim.note_community_claim(&id, &one.blob, &bobs).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "Kim didn't fetch it");
    let done = kim.community_diag().selection;
    assert_eq!(
        (
            done.confirmed.completed + done.claimed.completed,
            attempts(&done.explored),
            done.explored.not_hosting
        ),
        (1, 1, 1),
        "{done:?}"
    );

    let (reachable, _) = kim.community_peers(&id).unwrap();
    assert!(reachable.contains(&bobs));
    assert!(kim.community_claimed(&id, &one.blob, &bobs).unwrap());
}
