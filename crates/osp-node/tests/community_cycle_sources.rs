//! A fetch asks at most 8 sources (ADR 0047, amended 2026-12-11: a file's
//! own wait), at the number as built, against a control that asks them
//! all. The small worlds never had more than 8 sources for a file; this
//! world is built to have 10.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::CommunityDecision,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{CommunityId, CommunityMedia, FixtureFounding, FixtureNote},
    rpc::{ClientRequest, ClientResponse},
};

const MB: u64 = 1 << 20;
const MINUTE: Duration = Duration::from_secs(60);
/// The peers that claim the file and don't hold it.
const LIARS: usize = 9;

async fn start(root: &Path, net: &SimNet, name: &str, cycle_sources: usize) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_community_decisions: true,
        community_cycle_sources: cycle_sources,
        // What this file tests came before ADR 0047's 2026-12-13 amendment,
        // and its fixtures count on peers asked at random for new posts' files.
        community_announce: false,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `by`'s record, published now.
fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

fn write(node: &Node, obj: &SignedObject) {
    node.receive_community(obj, None).unwrap();
}

/// A file of `kb` KB no other file shares, which `node` holds for `id`.
async fn import(
    node: &Node,
    id: &CommunityId,
    root: &Path,
    name: &str,
    kb: usize,
) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; kb << 10];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    node.import_community_file(id, &path).await.unwrap()
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

/// The sources `node` asked for `blob` since it was last asked, in order.
fn asked(node: &Node, blob: &BlobHash) -> Vec<EndpointId> {
    node.take_community_decisions()
        .into_iter()
        .filter_map(|d| match d {
            CommunityDecision::Attempt { blob: b, peer, .. } if b == *blob => Some(peer),
            _ => None,
        })
        .collect()
}

/// `node` subscribes through `via` and takes each of `peers` as a contact,
/// pulling until it reaches all of them: one more a round.
async fn meet(node: &Node, id: &CommunityId, via: EndpointId, peers: &[EndpointId]) {
    node.subscribe_community(id, Some(via)).await.unwrap();
    for p in peers {
        let contact = ClientRequest::CommunityContact {
            community: *id,
            endpoint: *p,
        };
        assert!(matches!(node.handle(contact).await, ClientResponse::Ok));
    }
    for _ in 0..2 * peers.len() {
        node.pull_communities().await.unwrap();
        let reached = node.community_peers(id).unwrap().0;
        if peers.iter().all(|p| reached.contains(p)) {
            return;
        }
    }
    panic!("not every peer was reached");
}

/// Moves the test clock on `by`. A node's pool closes a connection unused
/// for 5 seconds, as it would have in that time: that takes real time.
async fn time_passes(by: Duration) {
    osp_proto::clock::advance(by);
    tokio::time::sleep(Duration::from_secs(6)).await;
}

/// Alice's node founds Gardeners. Nine nodes with room for records only
/// subscribe through hers; Kim's node, with the 8 sources a fetch as
/// built, and Lee's, the control, with no such limit, subscribe and meet
/// all nine. Alice posts file a, and each of the nine claims it at both
/// nodes, without holding it: ten sources each, the nine claims first,
/// then Alice's node.
///
/// Kim's node asks 8 of the nine, which say no, and not Alice's: the fetch
/// was cut, brought nothing, and a waits 15 minutes. Lee's asks all ten,
/// and a comes from Alice's. Once a's wait is over, Kim's node asks the
/// ninth peer and Alice's, and a comes.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_asks_at_most_8_sources() {
    osp_proto::clock::reset();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(131);
    let alice = start(root, &net, "Alice", 8).await;
    let alice_key = SecretKey::generate();
    let founded = sign(
        &alice_key,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice_key.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    );
    let id = CommunityId::of_founding(founded.id());
    write(&alice, &founded);
    alice.subscribe_community(&id, None).await.unwrap();
    let mut liars = Vec::new();
    for n in 0..LIARS {
        liars.push(start(root, &net, &format!("Liar{n}"), 8).await);
    }
    let alices = media(&alice).await;
    let mut liars_media = Vec::new();
    for liar in &liars {
        liar.set_community_quota(MB).await.unwrap();
        liar.subscribe_community(&id, Some(alices)).await.unwrap();
        liar.pull_communities().await.unwrap();
        liars_media.push(media(liar).await);
    }
    let kim = start(root, &net, "Kim", 8).await;
    let lee = start(root, &net, "Lee", usize::MAX).await;
    meet(&kim, &id, alices, &liars_media).await;
    meet(&lee, &id, alices, &liars_media).await;

    // Alice posts a; both nodes have the post before the claims come, as
    // a claim of a file no post names is forgotten.
    let a = import(&alice, &id, root, "a", 2048).await;
    let note = sign(
        &alice_key,
        Some(id),
        CommunityBody::FixtureNote(FixtureNote {
            content: "a".into(),
            media: vec![a],
        }),
    );
    for node in std::iter::once(&alice).chain(&liars).chain([&kim, &lee]) {
        write(node, &note);
    }
    for liar in &liars {
        liar.pull_communities().await.unwrap();
        assert!(
            !held(liar, &a.blob).await,
            "a fit a node with room for records only"
        );
    }
    for node in [&kim, &lee] {
        node.take_community_decisions();
        for l in &liars_media {
            node.note_community_claim(&id, &a.blob, l).unwrap();
        }
    }
    let (k, l) = tokio::join!(kim.pull_communities(), lee.pull_communities());
    k.unwrap();
    l.unwrap();

    // Kim's node: 8 of the nine, not Alice's; a waits.
    let kims = asked(&kim, &a.blob);
    assert_eq!(kims.len(), 8, "{kims:?}");
    assert!(kims.iter().all(|p| liars_media.contains(p)), "{kims:?}");
    assert!(!held(&kim, &a.blob).await, "a came past the 8");
    let f = kim.community_diag().failures;
    assert_eq!((f.cycles_cut, f.file_waits_begun), (1, 1), "{f:?}");

    // Lee's: all ten, Alice's last, and a comes.
    let lees = asked(&lee, &a.blob);
    assert_eq!(lees.len(), LIARS + 1, "{lees:?}");
    assert_eq!(lees.last(), Some(&alices));
    assert!(held(&lee, &a.blob).await, "a didn't come to Lee's node");
    assert_eq!(lee.community_diag().failures.cycles_cut, 0);

    // A's wait over, Kim's node asks the ninth and Alice's.
    time_passes(16 * MINUTE).await;
    kim.pull_communities().await.unwrap();
    let rest = asked(&kim, &a.blob);
    assert_eq!(rest.last(), Some(&alices), "{rest:?}");
    assert!(
        rest.iter().all(|p| *p == alices || !kims.contains(p)),
        "a source that said no was asked again: {rest:?}"
    );
    assert!(held(&kim, &a.blob).await, "a didn't come");
    osp_proto::clock::reset();
}
