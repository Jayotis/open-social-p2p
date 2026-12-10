//! ADR 0051's variant B on the simulated network (accepted for
//! exploration, 2026-12-08): not knowing never causes a download. Kim's node
//! fetches a file only from a peer it has reason to think holds it, and a
//! file with no holder known waits, without a fetch, until one is.
//!
//! Counting copies is for the preservation stage since ADR 0047's
//! amendment of 2026-12-10 (stage 9b); these tests turn it on
//! (`SimSettings::community_counting`).

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use iroh::EndpointId;
use osp_node::{
    Config, FalseClaims, Node, SimSettings,
    community::{CommunityDecision, Received, Scarcity},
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
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        scarcity: Scarcity::B,
        community_counting: true,
        ..SimSettings::default()
    };
    start_with(root, name, sim).await
}

async fn start_with(root: &Path, name: &str, sim: SimSettings) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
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

/// The fault world's liar (`SimSettings::false_claims`): Mallory's node
/// claims every file in its `have` answers and, with no room, holds none.
/// Kim's node, under variant C, subscribes through her, its only peer. It
/// hears her claim, and catches it at once: a piece check she fails as "not
/// held", or a download she answers "not hosting", either within 10 minutes
/// of the claim. Her claim goes, and Kim's node doesn't try her for the
/// file again.
#[tokio::test(flavor = "multi_thread")]
async fn a_false_claim_is_answered_and_caught() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(83);
    let (alice, id, one) = gardeners(root, &net).await;
    let sim = |false_claims: Option<FalseClaims>| SimSettings {
        network: Some(net.link(Link::default())),
        scarcity: Scarcity::C,
        false_claims,
        record_community_decisions: true,
        community_counting: true,
        ..SimSettings::default()
    };
    let lies = FalseClaims(Arc::new(|_, _| true));
    let mallory = start_with(root, "Mallory", sim(Some(lies))).await;
    mallory.set_community_quota(MB).await.unwrap();
    mallory
        .subscribe_community(&id, Some(media(&alice).await))
        .await
        .unwrap();
    mallory.pull_communities().await.unwrap();
    assert!(
        !held(&mallory, &one.blob).await,
        "Mallory had no room for it"
    );
    let mallorys = media(&mallory).await;

    let kim = start_with(root, "Kim", sim(None)).await;
    kim.subscribe_community(&id, Some(mallorys)).await.unwrap();
    let mut decisions = Vec::new();
    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
        decisions.extend(kim.take_community_decisions());
    }
    let claimed = decisions.iter().any(|d| {
        matches!(d, CommunityDecision::Have { peer, held, .. }
            if *peer == mallorys && held.contains(&one.blob))
    });
    assert!(claimed, "Mallory's answer didn't claim it: {decisions:?}");
    let caught = |d: &CommunityDecision| match d {
        CommunityDecision::Check { peer, failed, .. } => {
            *peer == mallorys && failed.as_deref() == Some("NotHeld")
        }
        CommunityDecision::Attempt {
            peer,
            outcome,
            partial,
            ..
        } => *peer == mallorys && outcome == "NotHosting" && !partial,
        _ => false,
    };
    assert!(
        decisions.iter().any(caught),
        "Kim didn't catch it: {decisions:?}"
    );
    assert!(!held(&kim, &one.blob).await);

    // No more tries of her.
    let tries = |ds: &[CommunityDecision]| {
        ds.iter()
            .filter(|d| matches!(d, CommunityDecision::Attempt { peer, .. } if *peer == mallorys))
            .count()
    };
    let before = tries(&decisions);
    let mut later = Vec::new();
    for _ in 0..2 {
        kim.pull_communities().await.unwrap();
        later.extend(kim.take_community_decisions());
    }
    assert_eq!(tries(&later), 0, "tried her again ({before} before)");
}

/// Fetch attempts of peers nothing current was known of.
fn attempts_explored(node: &Node) -> u64 {
    let a = node.community_diag().selection.explored;
    a.completed + a.busy + a.not_hosting + a.bad_data + a.unreachable + a.failed + a.handed_on
}
