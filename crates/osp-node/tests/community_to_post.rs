//! A file imported to post (ADR 0047, amended 2026-12-17) is its owner's
//! from the import, so nothing that makes room takes it before its post is
//! written, and it isn't kept for good if the post never comes: after a day
//! it's let go, with the hold of the community it was to be posted in.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use osp_node::{
    BlobClass, Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
};

const HOUR: Duration = Duration::from_secs(60 * 60);
const MB: u64 = 1 << 20;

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

/// 2 MB no other file shares.
fn some_file(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0; 2 << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// What `node` holds `blob` as, and the communities it's held for.
async fn state(node: &Node, blob: &BlobHash) -> (Option<BlobClass>, Vec<CommunityId>) {
    (
        node.blob_class(blob).unwrap(),
        node.community_file(blob).await.unwrap().1,
    )
}

/// Alice imports three files to post in Gardeners. She posts B at once,
/// and never posts A or C.
///
/// 1. From the import, A and C are hers, waiting for their posts, and held
///    for Gardeners as B is.
/// 2. With no room for copies, the budget at 1 MB and the disk under its
///    floor, a round lets none of the three go.
/// 3. 23 hours on, A and C are still waiting. Alice imports C once more,
///    which starts its day again.
/// 4. 25 hours after its import, A is let go, with Gardeners' hold on it:
///    no record names it. C, imported 2 hours ago, waits on.
/// 5. A day after C's second import, C is let go too. B, posted, stays
///    Alice's own throughout.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_imported_to_post_is_its_owners_for_a_day_and_her_own_once_posted() {
    osp_proto::clock::reset();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(63);
    let mut config = Config::local_test("Alice");
    config.endpoints.enabled = true;
    let home = dir.path().join("alice");
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    let alices_node = Node::spawn_sim(&home, sim).await.unwrap();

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

    let mut files: Vec<CommunityMedia> = Vec::new();
    for name in ["a", "b", "c"] {
        files.push(
            alices_node
                .import_community_file(&gardeners, &some_file(dir.path(), name))
                .await
                .unwrap(),
        );
    }
    let (a, b, c) = (files[0].blob, files[1].blob, files[2].blob);
    let note = CommunityBody::FixtureNote(FixtureNote {
        content: "Beans".into(),
        media: vec![files[1]],
    });
    write(&alices_node, &sign(&alice, Some(gardeners), note));

    // 1. Hers from the import, and held for the community.
    let waiting = (Some(BlobClass::ToPost), vec![gardeners]);
    let own = (Some(BlobClass::Own), vec![gardeners]);
    assert_eq!(state(&alices_node, &a).await, waiting, "A, just imported");
    assert_eq!(state(&alices_node, &c).await, waiting, "C, just imported");
    assert_eq!(state(&alices_node, &b).await, own, "B, posted");

    // 2. No room for copies: none of the three is a copy to let go.
    alices_node.set_community_disk_floor(u64::MAX);
    alices_node.set_community_quota(MB).await.unwrap();
    alices_node.pull_communities().await.unwrap();
    assert_eq!(state(&alices_node, &a).await, waiting, "A, with no room");
    assert_eq!(state(&alices_node, &c).await, waiting, "C, with no room");
    assert_eq!(state(&alices_node, &b).await, own, "B, with no room");
    // Room again, so what goes from here goes for its age alone.
    alices_node.set_community_disk_floor(0);
    alices_node.set_community_quota(64 * MB).await.unwrap();

    // 3. Within the day, both wait. C is imported once more.
    osp_proto::clock::advance(23 * HOUR);
    alices_node.pull_communities().await.unwrap();
    assert_eq!(state(&alices_node, &a).await, waiting, "A, 23 hours on");
    assert_eq!(state(&alices_node, &c).await, waiting, "C, 23 hours on");
    let again = alices_node
        .import_community_file(&gardeners, &some_file(dir.path(), "c"))
        .await
        .unwrap();
    assert_eq!(again.blob, c);

    // 4. A day after A's import: A goes, whole; C's day began 2 hours ago.
    osp_proto::clock::advance(2 * HOUR);
    alices_node.pull_communities().await.unwrap();
    assert_eq!(
        state(&alices_node, &a).await,
        (None, Vec::new()),
        "A, never posted, a day after its import"
    );
    assert_eq!(
        state(&alices_node, &c).await,
        waiting,
        "C, imported again 2 hours ago"
    );

    // 5. A day after C's second import, C goes. B is Alice's own still.
    osp_proto::clock::advance(23 * HOUR);
    alices_node.pull_communities().await.unwrap();
    assert_eq!(
        state(&alices_node, &c).await,
        (None, Vec::new()),
        "C, never posted, a day after its second import"
    );
    assert_eq!(state(&alices_node, &b).await, own, "B, two days on");
    osp_proto::clock::reset();
}
