//! Notes (ADR 0047, amended 2026-12-13, item 9). Bob's node asks
//! Charlie's about a new post's file Charlie's lacks: Charlie's notes the
//! question, as Bob's is an established peer. Charlie's node fetches
//! nothing for the note; when it comes to hold the file by its ordinary
//! distribution, it tells Bob's node first, and the file comes to Bob's
//! from it.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{Announcements, CommunityDiag},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const HOUR: Duration = Duration::from_secs(60 * 60);

async fn start(root: &Path, net: &SimNet, name: &str, tweak: fn(&mut SimSettings)) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let mut sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_hosting_delay: Duration::ZERO,
        community_announce: true,
        ..SimSettings::default()
    };
    tweak(&mut sim);
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `node` posts a note with a 1 MB file no other file shares.
async fn post(node: &Node, id: &CommunityId, root: &Path, name: &str) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; 1 << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    let file = node.import_community_file(id, &path).await.unwrap();
    node.post_community_note(id, name, vec![file]).unwrap();
    file
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

/// Rounds an hour apart until every node has each other as a reachable
/// peer. The first posts a note without files each round, so each pull
/// brings a record and the nodes introduce themselves and ask for
/// referrals.
async fn mesh(id: &CommunityId, nodes: &[&Node]) {
    let mut all = Vec::new();
    for n in nodes {
        all.push(media(n).await);
    }
    for _ in 0..40 {
        nodes[0]
            .post_community_note(id, "hello", Vec::new())
            .unwrap();
        osp_proto::clock::advance(HOUR);
        for n in nodes {
            n.pull_communities().await.unwrap();
        }
        let mut full = true;
        for (i, n) in nodes.iter().enumerate() {
            let (reachable, _) = n.community_peers(id).unwrap();
            if all
                .iter()
                .enumerate()
                .any(|(j, e)| j != i && !reachable.contains(e))
            {
                full = false;
            }
        }
        if full {
            // The hour's copies and any busy delays start afresh.
            osp_proto::clock::advance(HOUR);
            return;
        }
    }
    panic!("the nodes didn't all become each other's peers");
}

/// What `node` counted since `before`.
fn since(node: &Node, before: &CommunityDiag) -> CommunityDiag {
    node.community_diag().since(before)
}

fn announced(d: &CommunityDiag) -> Announcements {
    d.announcements
}

/// Alice's, Bob's and Charlie's nodes are each other's peers. Charlie's
/// has room for no file. Bob's is out of reach while Alice posts a.
/// Charlie's takes Alice's announcement but has no room for a. Alice goes
/// away, and Bob's node is back: after 30 minutes it asks Charlie's, which
/// says no and notes the question. Alice is back and Charlie's room is
/// raised: Charlie's node fetches a and tells Bob's, first. a comes to
/// Bob's node from Charlie's once a's own wait ends: Bob's node tried
/// Alice's while she was away.
#[tokio::test(flavor = "multi_thread")]
async fn a_noted_question_is_answered_by_an_announcement() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(37);
    let alice = start(root, &net, "Alice", |_| {}).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let bob = start(root, &net, "Bob", |_| {}).await;
    let charlie = start(root, &net, "Charlie", |_| {}).await;
    for n in [&bob, &charlie] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &charlie]).await;
    let bobs = media(&bob).await;
    let (b0, c0) = (bob.community_diag(), charlie.community_diag());

    // Charlie's node has no room for a; Bob's is out of reach.
    charlie.set_community_limit(&id, Some(1)).await.unwrap();
    assert!(net.set_online(bobs, false));
    let a = post(&alice, &id, root, "a").await;
    alice.pull_communities().await.unwrap();
    charlie.pull_communities().await.unwrap();
    assert!(!held(&charlie, &a.blob).await, "a came to Charlie's node");
    assert_eq!(announced(&since(&charlie, &c0)).unseen_matched, 1);

    // Alice goes away; Bob's node is back, and asks after 30 minutes.
    assert!(net.set_online(alices, false));
    assert!(net.set_online(bobs, true));
    bob.pull_communities().await.unwrap();
    osp_proto::clock::advance(Duration::from_secs(31 * 60));
    bob.pull_communities().await.unwrap();
    let n = announced(&since(&bob, &b0));
    assert_eq!((n.recovery_questions, n.recovery_not_held), (1, 1), "{n:?}");
    let n = announced(&since(&charlie, &c0));
    assert_eq!(n.notes_kept, 1, "{n:?}");
    assert!(
        !held(&charlie, &a.blob).await,
        "a note made Charlie's node fetch"
    );

    // Alice is back, and Charlie's room raised: its node fetches a and
    // tells Bob's first.
    assert!(net.set_online(alices, true));
    charlie.set_community_limit(&id, None).await.unwrap();
    charlie.pull_communities().await.unwrap();
    assert!(
        held(&charlie, &a.blob).await,
        "a didn't come to Charlie's node"
    );
    let n = announced(&since(&charlie, &c0));
    assert_eq!((n.noted_first, n.messages), (1, 1), "{n:?}");
    let n = announced(&since(&bob, &b0));
    assert_eq!((n.received, n.taken), (1, 1), "{n:?}");

    // a's own wait, begun as Alice's node was out of reach, ends; a comes
    // from Charlie's node.
    osp_proto::clock::advance(HOUR);
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &a.blob).await, "a didn't come to Bob's node");
    let d = since(&bob, &b0);
    assert_eq!(d.selection.announced.completed, 1);
    osp_proto::clock::reset();
}
