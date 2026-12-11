//! A newcomer's first fill in a community with a large catalogue (ADR
//! 0047, amended 2026-12-10, stage 4 item 6; the second review's point 3,
//! part F): far more files than its room holds, and than one question
//! covers. Kim's node asks each peer once an hour, at most 3 a round, about
//! at most 256 files; the files asked of 3 peers are known, the rest stay
//! unknown, not scarce; its room fills with known files and the fill ends.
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
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{FixtureFounding, FixtureNote, MAX_HAVE_BLOBS},
    rpc::{ClientRequest, ClientResponse},
};

const KB: u64 = 1 << 10;
const MB: u64 = 1 << 20;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// The catalogue: files, each of `FILE_KB`.
const FILES: usize = 600;
const FILE_KB: usize = 64;

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// A new node, with a community budget of `quota_mb` if given.
async fn start(root: &Path, net: &SimNet, name: &str, quota_mb: Option<u64>) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    if let Some(mb) = quota_mb {
        config.storage.community_quota_mb = mb;
    }
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_community_decisions: true,
        ..SimSettings::default()
    };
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

/// Alice's node founds Gardeners and posts `FILES` notes 10 days old,
/// older than the first spread fetches, each with a file no other shares.
async fn catalogue(root: &Path, net: &SimNet) -> (Node, CommunityId) {
    let node = start(root, net, "Alice", None).await;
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
    let files = root.join("files");
    std::fs::create_dir_all(&files).unwrap();
    for n in 0..FILES {
        let path = files.join(n.to_string());
        let mut bytes = vec![0; FILE_KB << 10];
        blake3::Hasher::new()
            .update(&(n as u64).to_le_bytes())
            .finalize_xof()
            .fill(&mut bytes);
        std::fs::write(&path, bytes).unwrap();
        let file = node.import_community_file(&id, &path).await.unwrap();
        let note = CommunityBody::FixtureNote(FixtureNote {
            content: n.to_string(),
            media: vec![file],
        });
        write(&node, &sign_at(&alice, Some(id), note, ago + n as i64));
    }
    (node, id)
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

/// Alice's node holds the catalogue; Bob's and Carol's have room for its
/// records only. Kim's node, with room for about a dozen of its files,
/// asks each of the three once: about the same 256 files, the most already
/// asked of others first, so those 256 are known, each held by one, and
/// the other 344 stay unknown. Its room fills with known files, 2 a
/// round, and the fill ends, full; then it asks nobody again.
#[tokio::test(flavor = "multi_thread")]
async fn a_newcomer_to_a_large_catalogue_asks_within_its_allowance_and_fills_its_room() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(96);
    let (alice, id) = catalogue(root, &net).await;
    let alices = media(&alice).await;
    let mut others = Vec::new();
    for name in ["Bob", "Carol"] {
        let node = start(root, &net, name, Some(1)).await;
        node.subscribe_community(&id, Some(alices)).await.unwrap();
        for _ in 0..4 {
            node.pull_communities().await.unwrap();
        }
        others.push(node);
    }

    let kim = start(root, &net, "Kim", Some(1)).await;
    kim.subscribe_community(&id, Some(alices)).await.unwrap();
    meet(&kim, &id, media(&others[0]).await, 2).await;
    meet(&kim, &id, media(&others[1]).await, 3).await;
    let mut rounds = 0;
    while kim.community_fill_ended(&id).unwrap().is_none() {
        assert!(rounds < 12, "the fill didn't end in 12 rounds");
        kim.pull_communities().await.unwrap();
        rounds += 1;
    }
    assert_eq!(kim.community_fill_ended(&id).unwrap(), Some(FillEnd::Full));
    let diag = kim.community_diag();
    let fills = diag.fills;
    // Each peer once, about at most 256 files each.
    assert_eq!(diag.haves.asked, 3);
    assert_eq!((fills.asked, fills.answered), (3, 3));
    assert_eq!(fills.files_asked, 3 * MAX_HAVE_BLOBS as u64);
    assert_eq!(fills.files_held, MAX_HAVE_BLOBS as u64, "Alice's node");
    assert_eq!(
        (fills.known, fills.held_by_one, fills.unknown),
        (
            MAX_HAVE_BLOBS as u64,
            MAX_HAVE_BLOBS as u64,
            (FILES - MAX_HAVE_BLOBS) as u64
        )
    );
    assert_eq!(fills.held_by_none, 0);
    // The room filled with known files, and nothing else came.
    let d = diag.distribution;
    assert!(d.fill_done >= 4, "{d:?}");
    assert_eq!(d.fill_done, d.fill_picked);
    assert_eq!(d.fill_bytes, d.fill_done * FILE_KB as u64 * KB);
    assert!(d.fill_bytes <= MB);
    assert_eq!((d.new_picked, d.turned_over), (0, 0));
    let fetched: Vec<FetchWhy> = kim
        .take_community_decisions()
        .into_iter()
        .filter_map(|d| match d {
            CommunityDecision::Fetch { why, claimed, .. } => {
                assert_eq!(claimed, 1);
                Some(why)
            }
            _ => None,
        })
        .collect();
    assert!(fetched.iter().all(|w| *w == FetchWhy::Fill));

    // Ended, it asks nobody again.
    osp_proto::clock::advance(Duration::from_secs(2 * 60 * 60));
    kim.pull_communities().await.unwrap();
    assert_eq!(kim.community_diag().haves.asked, 3);
    osp_proto::clock::reset();
}
