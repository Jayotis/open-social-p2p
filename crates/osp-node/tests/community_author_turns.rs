//! Authors in turn (ADR 0047, amended 2026-12-12): among the new posts'
//! files a node hasn't tried yet, the authors take turns, each one's newest
//! first, the turns going on from round to round. An author posting file
//! after file nobody can send takes one turn in as many as there are
//! authors with files waiting, however new their files; an author alone
//! takes every fetch a round has; and an author whose files can't be
//! fetched gives up the turn without spending a fetch.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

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
const MINUTE_MS: i64 = 60 * 1000;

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

/// `kb` KB no other file shares.
fn some_file(dir: &Path, name: &str, kb: usize) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0; kb << 10];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Alice's node founds Gardeners for `authors`, whose keys sign their
/// posts; it holds every file that can be fetched, and is the only peer
/// Kim's node has.
struct Gardeners {
    node: Node,
    id: CommunityId,
    authors: HashMap<&'static str, SecretKey>,
    /// Each file's author.
    by: HashMap<BlobHash, &'static str>,
    /// The posts in order, each with its file.
    posted: Vec<(SignedObject, BlobHash)>,
}

impl Gardeners {
    async fn found(root: &Path, net: &SimNet, names: &[&'static str]) -> Self {
        let node = start(root, net, "Alice").await;
        let authors: HashMap<&'static str, SecretKey> =
            names.iter().map(|n| (*n, SecretKey::generate())).collect();
        let founder = &authors[names[0]];
        let founding = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: names.iter().map(|n| authors[n].public()).collect(),
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        });
        let founded = sign_at(founder, None, founding, osp_proto::clock::now_ms());
        let id = CommunityId::of_founding(founded.id());
        write(&node, &founded);
        node.subscribe_community(&id, None).await.unwrap();
        Self {
            node,
            id,
            authors,
            by: HashMap::new(),
            posted: Vec::new(),
        }
    }

    /// `author`'s note with `file`, published at `published_ms`.
    fn note(&mut self, author: &'static str, file: CommunityMedia, published_ms: i64) {
        let note = CommunityBody::FixtureNote(FixtureNote {
            content: format!("{author}'s post"),
            media: vec![file],
        });
        let n = sign_at(&self.authors[author], Some(self.id), note, published_ms);
        write(&self.node, &n);
        self.by.insert(file.blob, author);
        self.posted.push((n, file.blob));
    }

    /// `author` posts a file of 64 KB that Alice's node holds.
    async fn post(&mut self, root: &Path, author: &'static str, name: &str, published_ms: i64) {
        let file = self
            .node
            .import_community_file(&self.id, &some_file(root, name, 64))
            .await
            .unwrap();
        self.note(author, file, published_ms);
    }

    /// `author` posts a file of `size` bytes nobody holds.
    fn post_unavailable(&mut self, author: &'static str, name: &str, size: u64, published_ms: i64) {
        let blob = BlobHash::from_bytes(*blake3::hash(name.as_bytes()).as_bytes());
        self.note(author, CommunityMedia { blob, size }, published_ms);
    }
}

/// Gives `node` the posts it hasn't been given yet, as a pull would
/// bring them, and Alice's node's claim to each one's file, as an answer
/// to `have` would: a new post's file is asked only of sources known to
/// hold it (ADR 0047, amended 2026-12-13). Her claim to a file nobody
/// holds isn't true, and the fetch finds that out.
async fn tell(node: &Node, g: &Gardeners, told: &mut usize) {
    let alices = media(&g.node).await;
    for (post, blob) in &g.posted[*told..] {
        write(node, post);
        node.note_community_claim(&g.id, blob, &alices).unwrap();
    }
    *told = g.posted.len();
}

/// The authors of the new posts' files `node` picked since it was last
/// asked, in order.
fn turns(node: &Node, g: &Gardeners) -> Vec<&'static str> {
    node.take_community_decisions()
        .into_iter()
        .filter_map(|d| match d {
            CommunityDecision::Fetch {
                blob,
                why: FetchWhy::New,
                ..
            } => Some(g.by[&blob]),
            _ => None,
        })
        .collect()
}

/// Alice, Bob and Carol post three files each, which Alice's node holds;
/// Tom posts eight files nobody holds after them, so his are the newest,
/// and two more before each of Kim's rounds. Kim's node has every post
/// and Alice's node's claim to its file, and fetches 2 files a round: Tom
/// takes one turn in four, the turns going on from round to
/// round, and the honest authors' nine files come in 6 rounds. Newest
/// first, as before the amendment, Tom's would have taken every fetch of
/// those 6 rounds.
#[tokio::test(flavor = "multi_thread")]
async fn an_author_posting_files_nobody_holds_takes_only_his_turns() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(121);
    let mut g = Gardeners::found(root, &net, &["alice", "bob", "carol", "tom"]).await;
    // Kim's node subscribes before anything is posted.
    let kim = start(root, &net, "Kim").await;
    kim.subscribe_community(&g.id, Some(media(&g.node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    let t0 = osp_proto::clock::now_ms() - 30 * MINUTE_MS;
    let mut minute = 0;
    for author in ["alice", "bob", "carol"] {
        for n in 0..3 {
            minute += 1;
            g.post(
                root,
                author,
                &format!("{author}{n}"),
                t0 + minute * MINUTE_MS,
            )
            .await;
        }
    }
    let mut toms = 0;
    for _ in 0..8 {
        minute += 1;
        g.post_unavailable(
            "tom",
            &format!("tom{toms}"),
            64 << 10,
            t0 + minute * MINUTE_MS,
        );
        toms += 1;
    }

    let mut told = 0;
    let mut served = Vec::new();
    for round in 0..6 {
        // Tom keeps posting: two more files, the newest of all.
        for _ in 0..2 {
            g.post_unavailable(
                "tom",
                &format!("tom{toms}"),
                64 << 10,
                osp_proto::clock::now_ms(),
            );
            toms += 1;
        }
        tell(&kim, &g, &mut told).await;
        kim.pull_communities().await.unwrap();
        let this = turns(&kim, &g);
        assert_eq!(
            this.len(),
            2,
            "round {round} didn't use both fetches: {this:?}"
        );
        assert!(
            this.iter().filter(|a| **a == "tom").count() <= 1,
            "Tom took both fetches of round {round}: {this:?}"
        );
        served.extend(this);
    }
    // Every four turns in a row, each author once: the turns went on
    // across rounds, none restarting.
    for (n, four) in served.chunks(4).enumerate() {
        let mut authors = four.to_vec();
        authors.sort_unstable();
        assert_eq!(
            authors,
            ["alice", "bob", "carol", "tom"],
            "turns {n}: {served:?}"
        );
    }
    for (blob, author) in &g.by {
        if *author != "tom" {
            assert!(
                !kim.community_file(blob).await.unwrap().1.is_empty(),
                "{author}'s file didn't come in 6 rounds"
            );
        }
    }
}

/// Bob alone has new files that fit: Kim's node takes two of them a round,
/// both fetches. Tom's newer files are too large for Kim's room, so his
/// turns pass to Bob without spending a fetch.
#[tokio::test(flavor = "multi_thread")]
async fn an_author_alone_takes_every_fetch() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(122);
    let mut g = Gardeners::found(root, &net, &["alice", "bob", "tom"]).await;
    let t0 = osp_proto::clock::now_ms() - 30 * MINUTE_MS;
    for n in 0..4 {
        g.post(root, "bob", &format!("bob{n}"), t0 + n * MINUTE_MS)
            .await;
    }
    for n in 0..4 {
        g.post_unavailable(
            "tom",
            &format!("tom{n}"),
            64 * MB,
            t0 + (10 + n) * MINUTE_MS,
        );
    }
    let kim = start(root, &net, "Kim").await;
    kim.set_community_quota(8 * MB).await.unwrap();
    kim.subscribe_community(&g.id, Some(media(&g.node).await))
        .await
        .unwrap();
    for round in 0..2 {
        kim.pull_communities().await.unwrap();
        assert_eq!(turns(&kim, &g), ["bob", "bob"], "round {round}");
    }
}
