//! A newcomer's first fill on the simulated network (ADR 0047, amended
//! 2026-12-10, stage 4 item 6): Kim's node asks its peers once which of a
//! community's older files they hold, a file at a time of 3 peers, each
//! peer at most hourly, and fills its room with the files fewest hold. Its
//! progress outlasts a restart; it ends once and never starts again for
//! the subscription; a node with too few peers leaves its files unknown,
//! not scarce, until its time online runs out.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDecision, FetchWhy, FillEnd, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
    rpc::{ClientRequest, ClientResponse},
};

const MB: u64 = 1 << 20;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// A new node home, with a community budget of `quota_mb` if given,
/// started with `tweak` made to its settings.
async fn start(
    root: &Path,
    net: &SimNet,
    name: &str,
    quota_mb: Option<u64>,
    tweak: fn(&mut SimSettings),
) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    if let Some(mb) = quota_mb {
        config.storage.community_quota_mb = mb;
    }
    Node::init(&home(root, name), &config).unwrap();
    spawn(root, net, name, tweak).await
}

/// The node of `name`'s home, started again.
async fn spawn(root: &Path, net: &SimNet, name: &str, tweak: fn(&mut SimSettings)) -> Node {
    let mut sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_community_decisions: true,
        ..SimSettings::default()
    };
    tweak(&mut sim);
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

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

/// Alice's node founds Gardeners and posts three notes 10 days old, each
/// with a 2 MB file: older than the first spread fetches.
async fn gardeners(root: &Path, net: &SimNet) -> (Node, CommunityId, Vec<CommunityMedia>) {
    let node = start(root, net, "Alice", None, |_| {}).await;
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
    let ago = osp_proto::clock::now_ms() - 10 * DAY_MS;
    let mut files = Vec::new();
    for name in ["a", "b", "c"] {
        let file = node
            .import_community_file(&id, &some_file(root, name, 2))
            .await
            .unwrap();
        let note = CommunityBody::FixtureNote(FixtureNote {
            content: name.into(),
            media: vec![file],
        });
        write(&node, &sign_at(&alice, Some(id), note, ago));
        files.push(file);
    }
    (node, id, files)
}

/// `node` subscribes through Alice's node and opens `files`, which come.
async fn holder(node: &Node, id: &CommunityId, alices: EndpointId, files: &[&CommunityMedia]) {
    node.subscribe_community(id, Some(alices)).await.unwrap();
    for f in files {
        node.open_community_file(id, &f.blob).unwrap();
    }
    node.pull_communities().await.unwrap();
    for f in files {
        assert!(held(node, &f.blob).await, "an opened file didn't come");
    }
}

/// Kim's node takes `peer` as a contact, and pulls until it has `n`
/// reachable peers.
async fn meet(kim: &Node, id: &CommunityId, peer: EndpointId, n: usize) {
    let contact = ClientRequest::CommunityContact {
        community: *id,
        endpoint: peer,
    };
    assert!(matches!(kim.handle(contact).await, ClientResponse::Ok));
    for _ in 0..6 {
        kim.pull_communities().await.unwrap();
        if kim.community_peers(id).unwrap().0.len() == n {
            return;
        }
    }
    panic!("Kim's node didn't reach {n} peers");
}

/// Alice's node holds files a, b and c; Bob's a and b; Carol's a. Kim's
/// node, with room for two of them, first knows Alice's and Bob's: it
/// asks both, and with 2 of 3 answers each file is still unknown, so it
/// fetches nothing. It restarts, meets Carol's node and asks it, the others
/// waiting out their hour: each file is now known, c held by one, b by
/// two, a by three, so c and b come and a doesn't fit, which ends the fill.
/// Two hours later it asks nobody; unsubscribing and subscribing again
/// begins a new fill. Dan's node knows only Alice's: its files stay
/// unknown, nothing comes for its fill, and its time online runs out.
#[tokio::test(flavor = "multi_thread")]
async fn a_newcomer_fills_its_room_once_with_the_files_fewest_peers_hold() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(91);
    let (alice, id, files) = gardeners(root, &net).await;
    let (a, b, c) = (&files[0], &files[1], &files[2]);
    let alices = media(&alice).await;
    let bob = start(root, &net, "Bob", None, |_| {}).await;
    holder(&bob, &id, alices, &[a, b]).await;
    let carol = start(root, &net, "Carol", None, |_| {}).await;
    holder(&carol, &id, alices, &[a]).await;

    let kim = start(root, &net, "Kim", Some(5), |_| {}).await;
    kim.subscribe_community(&id, Some(alices)).await.unwrap();
    meet(&kim, &id, media(&bob).await, 2).await;
    let fills = kim.community_diag().fills;
    assert_eq!((fills.begun, fills.asked, fills.answered), (1, 2, 2));
    for f in [a, b, c] {
        assert!(!held(&kim, &f.blob).await, "an unknown file came");
    }
    assert_eq!(kim.community_fill_ended(&id).unwrap(), None);

    kim.shutdown().await.unwrap();
    let kim = spawn(root, &net, "Kim", |_| {}).await;
    meet(&kim, &id, media(&carol).await, 3).await;
    for _ in 0..3 {
        if kim.community_fill_ended(&id).unwrap().is_some() {
            break;
        }
        kim.pull_communities().await.unwrap();
    }
    assert_eq!(kim.community_fill_ended(&id).unwrap(), Some(FillEnd::Full));
    assert!(held(&kim, &c.blob).await, "c, held by one, didn't come");
    assert!(held(&kim, &b.blob).await, "b, held by two, didn't come");
    assert!(!held(&kim, &a.blob).await, "a came past the room");
    let diag = kim.community_diag();
    assert_eq!(diag.fills.asked, 1, "Alice's or Bob's node asked again");
    let d = diag.distribution;
    assert_eq!((d.fill_picked, d.fill_done, d.fill_bytes), (2, 2, 4 * MB));
    assert_eq!((d.new_picked, d.turned_over), (0, 0));
    let decisions = kim.take_community_decisions();
    let picked: Vec<(BlobHash, FetchWhy, usize)> = decisions
        .iter()
        .filter_map(|d| match d {
            CommunityDecision::Fetch {
                blob, why, claimed, ..
            } => Some((*blob, *why, *claimed)),
            _ => None,
        })
        .collect();
    assert_eq!(
        picked,
        [(c.blob, FetchWhy::Fill, 1), (b.blob, FetchWhy::Fill, 2)]
    );
    assert!(
        decisions.iter().any(|d| matches!(
            d,
            CommunityDecision::FillEnded {
                why: FillEnd::Full,
                known: 3,
                held_by_none: 0,
                held_by_one: 1,
                unknown: 0,
                ..
            }
        )),
        "{decisions:?}"
    );

    // Ended, it asks nobody again.
    osp_proto::clock::advance(Duration::from_secs(2 * 60 * 60));
    kim.pull_communities().await.unwrap();
    assert_eq!(kim.community_diag().haves.asked, 1);
    // A new subscription has a fill of its own.
    let leave = ClientRequest::CommunityUnsubscribe { community: id };
    assert!(matches!(kim.handle(leave).await, ClientResponse::Ok));
    kim.subscribe_community(&id, Some(alices)).await.unwrap();
    assert_eq!(kim.community_fill_ended(&id).unwrap(), None);
    assert_eq!(kim.community_diag().fills.begun, 1);

    // Dan's fill may take 20 minutes of his node's time online.
    let dan = start(root, &net, "Dan", None, |s| {
        s.community_fill_for = Duration::from_secs(20 * 60);
    })
    .await;
    dan.subscribe_community(&id, Some(alices)).await.unwrap();
    for _ in 0..3 {
        dan.pull_communities().await.unwrap();
        osp_proto::clock::advance(Duration::from_secs(10 * 60));
    }
    dan.pull_communities().await.unwrap();
    assert_eq!(
        dan.community_fill_ended(&id).unwrap(),
        Some(FillEnd::Deadline)
    );
    let diag = dan.community_diag();
    assert_eq!(diag.fills.asked, 1, "Alice's node asked within the hour");
    assert_eq!(diag.fills.ended_deadline, 1);
    assert_eq!((diag.fills.known, diag.fills.unknown), (0, 3));
    assert_eq!(diag.distribution.fill_picked, 0);
    for f in [a, b, c] {
        assert!(!held(&dan, &f.blob).await, "an unknown file came");
    }
    osp_proto::clock::reset();
}
