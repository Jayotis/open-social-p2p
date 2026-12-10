//! Ordinary distribution on the simulated network (ADR 0047, amended
//! 2026-12-10): Kim's node fetches the files of the last week's posts once,
//! and older ones when Kim opens them; when a wanted file doesn't fit, it
//! lets go at once of the copy used least lately. It counts nobody's
//! copies: the only `have` it asks is a newcomer's first fill's
//! (`community_first_fill`).

use std::path::{Path, PathBuf};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDecision, FetchWhy, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
};

const MB: u64 = 1 << 20;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_community_decisions: true,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `by`'s record, published at `published_ms`.
fn sign_at(
    by: &SecretKey,
    community: Option<CommunityId>,
    body: CommunityBody,
    published_ms: i64,
) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(published_ms as u64),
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

/// Alice's node founds Gardeners; she posts notes, each with a file.
struct Gardeners {
    alice: SecretKey,
    node: Node,
    id: CommunityId,
}

impl Gardeners {
    async fn found(root: &Path, net: &SimNet) -> Self {
        let node = start(root, net, "Alice").await;
        let alice = SecretKey::generate();
        let founding = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        });
        let founded = sign_at(&alice, None, founding, osp_proto::clock::now_ms());
        let id = CommunityId::of_founding(founded.id());
        write(&node, &founded);
        node.subscribe_community(&id, None).await.unwrap();
        Self { alice, node, id }
    }

    /// A note with `name`, a file of `mb` megabytes, published now.
    async fn post(&self, root: &Path, name: &str, mb: usize) -> CommunityMedia {
        self.post_at(root, name, mb, osp_proto::clock::now_ms())
            .await
    }

    /// As `post`, published at `published_ms`.
    async fn post_at(
        &self,
        root: &Path,
        name: &str,
        mb: usize,
        published_ms: i64,
    ) -> CommunityMedia {
        let file = self
            .node
            .import_community_file(&self.id, &some_file(root, name, mb))
            .await
            .unwrap();
        let note = CommunityBody::FixtureNote(FixtureNote {
            content: name.into(),
            media: vec![file],
        });
        write(
            &self.node,
            &sign_at(&self.alice, Some(self.id), note, published_ms),
        );
        file
    }
}

fn fetched(decisions: &[CommunityDecision]) -> Vec<(BlobHash, FetchWhy)> {
    decisions
        .iter()
        .filter_map(|d| match d {
            CommunityDecision::Fetch { blob, why, .. } => Some((*blob, *why)),
            _ => None,
        })
        .collect()
}

fn turned_over(decisions: &[CommunityDecision]) -> Vec<BlobHash> {
    decisions
        .iter()
        .filter_map(|d| match d {
            CommunityDecision::TurnedOver { blob, .. } => Some(*blob),
            _ => None,
        })
        .collect()
}

/// Alice posted a note 10 days ago and one now. Kim's node, subscribing,
/// fetches the new note's file and not the old one's: its first fill asks
/// Alice's node, its only peer, which leaves the old file unknown, as 3
/// peers must be asked. Once Kim opens the old note, its file comes too.
/// The diagnostic keeps the two causes apart.
#[tokio::test(flavor = "multi_thread")]
async fn a_subscriber_fetches_the_last_weeks_files_and_older_ones_once_opened() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(81);
    let gardeners = Gardeners::found(dir.path(), &net).await;
    let ten_days_ago = osp_proto::clock::now_ms() - 10 * DAY_MS;
    let old = gardeners.post_at(dir.path(), "old", 1, ten_days_ago).await;
    let new = gardeners.post(dir.path(), "new", 1).await;

    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&gardeners.id, Some(media(&gardeners.node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    assert!(
        held(&kim, &new.blob).await,
        "the new note's file didn't come"
    );
    assert!(
        !held(&kim, &old.blob).await,
        "the old note's file came unasked"
    );
    let diag = kim.community_diag();
    assert_eq!(diag.haves.asked, 1, "Kim's node asked beyond its fill");
    assert_eq!((diag.fills.begun, diag.fills.asked), (1, 1));
    let d = diag.distribution;
    assert_eq!((d.new_picked, d.new_done, d.new_bytes), (1, 1, MB));
    assert_eq!(d.fill_picked, 0, "the fill took an unknown file for scarce");

    kim.open_community_file(&gardeners.id, &old.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &old.blob).await, "the opened file didn't come");
    let d = kim.community_diag().distribution;
    assert_eq!((d.opened_picked, d.opened_done, d.opened_bytes), (1, 1, MB));
    assert_eq!(
        fetched(&kim.take_community_decisions()),
        vec![(new.blob, FetchWhy::New), (old.blob, FetchWhy::Opened)]
    );
    // Alice's node isn't asked again within the hour.
    assert_eq!(kim.community_diag().haves.asked, 1);
}

/// Kim's share holds two 2 MB files, 1 and 2, fetched in that order. Bob
/// joins through Kim's node while Alice's is offline and opens file 1:
/// Kim's node sends it, so file 2 becomes the copy used least lately. When
/// Alice posts file 3, file 2 goes at once for it, with nobody asked. File
/// 2 doesn't come back by itself; once Kim opens it, it comes, and file 1,
/// used least lately now, goes for it.
#[tokio::test(flavor = "multi_thread")]
async fn turnover_lets_go_of_the_copy_used_least_lately() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(83);
    let gardeners = Gardeners::found(dir.path(), &net).await;
    let alices = media(&gardeners.node).await;
    let kim = start(dir.path(), &net, "Kim").await;
    kim.set_community_quota(5 * MB).await.unwrap();
    kim.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    let one = gardeners.post(dir.path(), "one", 2).await;
    kim.pull_communities().await.unwrap();
    let two = gardeners.post(dir.path(), "two", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &one.blob).await, "file 1 didn't come");
    assert!(held(&kim, &two.blob).await, "file 2 didn't come");

    // Bob's share holds one file: the one he opened, which Kim's node
    // sends, as Alice's is offline. File 2 can't take its room: it was
    // used after file 2 was posted.
    assert!(net.set_online(alices, false));
    let bob = start(dir.path(), &net, "Bob").await;
    bob.set_community_quota(3 * MB).await.unwrap();
    bob.open_community_file(&gardeners.id, &one.blob).unwrap();
    bob.subscribe_community(&gardeners.id, Some(media(&kim).await))
        .await
        .unwrap();
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &one.blob).await, "Bob didn't get file 1");
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &one.blob).await, "file 1 went for file 2");
    assert!(!held(&bob, &two.blob).await);
    assert!(net.set_online(alices, true));

    let three = gardeners.post(dir.path(), "three", 2).await;
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &three.blob).await, "file 3 didn't come");
    assert!(held(&kim, &one.blob).await, "file 1, sent to Bob, went");
    assert!(
        !held(&kim, &two.blob).await,
        "file 2, used least lately, stayed"
    );

    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &two.blob).await, "file 2 came back unasked");
    kim.open_community_file(&gardeners.id, &two.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &two.blob).await, "the opened file 2 didn't come");
    assert!(held(&kim, &three.blob).await, "file 3 went for it");
    assert!(
        !held(&kim, &one.blob).await,
        "file 1, used least lately, stayed"
    );

    let decisions = kim.take_community_decisions();
    assert_eq!(turned_over(&decisions), vec![two.blob, one.blob]);
    assert_eq!(
        fetched(&decisions),
        vec![
            (one.blob, FetchWhy::New),
            (two.blob, FetchWhy::New),
            (three.blob, FetchWhy::New),
            (two.blob, FetchWhy::Opened),
        ]
    );
    let diag = kim.community_diag();
    let d = diag.distribution;
    assert_eq!(
        (d.turned_over, d.turned_over_bytes, d.no_room),
        (2, 4 * MB, 0)
    );
    assert_eq!(diag.haves.asked, 0, "Kim's node asked who holds what");
}
