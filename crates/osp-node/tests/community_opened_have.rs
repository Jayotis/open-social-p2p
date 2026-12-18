//! Holders of the files the owner opened (ADR 0047, amended 2026-12-17).
//! When Kim opens a post's file her node lacks, and no peer but its
//! authors' nodes is known to hold it, her node asks some of its
//! established peers which of such files they hold, after the round's
//! pulls and before its fetches. It asks from the viewing endpoint for the
//! files she opened, never from its media endpoint: no peer can tie the
//! question to her node. A peer that says yes sends the file in that
//! round, and Alice's node isn't asked; with no yes, Alice's node sends it,
//! in that round too. The authors' nodes are never asked, a peer that said
//! no isn't asked about that file again while its word holds, and each
//! peer is asked at most once an hour, the turn the first fill's questions
//! take.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::CommunityDiag,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const HOUR: Duration = Duration::from_secs(60 * 60);
const MINUTE: Duration = Duration::from_secs(60);

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `node` posts a note with a file of 64 KiB no other file shares.
async fn post(node: &Node, id: &CommunityId, root: &Path, name: &str) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; 64 << 10];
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

/// Rounds of `node` until it holds every one of `files`, at most 4.
async fn fetch_all(node: &Node, files: &[&CommunityMedia]) {
    for _ in 0..4 {
        node.pull_communities().await.unwrap();
        let mut all = true;
        for f in files {
            all &= held(node, &f.blob).await;
        }
        if all {
            return;
        }
    }
    panic!("the files didn't all come");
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
            // The hour's turns and any busy delays start afresh.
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

/// The `have` answers `node` sent since `before`.
fn haves(node: &Node, before: &osp_node::community::CommunityTraffic) -> u64 {
    node.community_traffic().since(before).haves
}

/// Alice's, Bob's, Dan's and Kim's nodes are each other's peers. Alice
/// posts a, b and c, and Kim's node fetches them from hers. Out of reach,
/// Kim's node hears nothing of the copies Bob's and Dan's nodes fetch, and
/// those two let c go. Back, Kim's node lets the three go, as turnover
/// would, so it knows no holder of them but Alice's node.
///
/// 1. Kim opens a and c. Her node asks Bob's or Dan's node about both:
///    a is held, c isn't, so the other is asked about c, which it lacks
///    too. a comes from the one that said yes, c from Alice's node, in
///    the same round. Alice's node is asked nothing. Neither Bob's nor
///    Dan's node notes the question as Kim's node's, as they would an
///    established peer's question about a new post's file they lack.
/// 2. Within the hour Kim opens a, c and b again. a comes from the peer
///    that sent it, known to hold it now, nothing asked. Bob's and Dan's
///    nodes said no of c, and their turns for the hour are taken, so
///    nobody is asked about c or b, and Alice's node sends both.
/// 3. An hour on, Kim opens b again: their turns are back, and the first
///    asked sends it.
#[tokio::test(flavor = "multi_thread")]
async fn kims_node_asks_its_peers_about_a_file_she_opened_before_its_authors_node() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(49);
    let alice = start(root, &net, "Alice").await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let bob = start(root, &net, "Bob").await;
    let dan = start(root, &net, "Dan").await;
    let kim = start(root, &net, "Kim").await;
    for n in [&bob, &dan, &kim] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &dan, &kim]).await;
    let kims = media(&kim).await;
    // Kim's first fill asks no peer anything any more.
    assert!(kim.community_fill_ended(&id).unwrap().is_some());

    let a = post(&alice, &id, root, "a").await;
    let b = post(&alice, &id, root, "b").await;
    let c = post(&alice, &id, root, "c").await;
    alice.pull_communities().await.unwrap();
    fetch_all(&kim, &[&a, &b, &c]).await;
    assert!(net.set_online(kims, false));
    fetch_all(&bob, &[&a, &b, &c]).await;
    fetch_all(&dan, &[&a, &b, &c]).await;
    for n in [&bob, &dan] {
        n.drop_community_file(&id, &c.blob).await.unwrap();
        assert!(!held(n, &c.blob).await);
    }
    assert!(net.set_online(kims, true));
    for f in [&a, &b, &c] {
        kim.drop_community_file(&id, &f.blob).await.unwrap();
        assert!(!held(&kim, &f.blob).await);
    }
    osp_proto::clock::advance(HOUR);

    // 1. One yes: a from a peer, c from Alice's node.
    let k0 = kim.community_diag();
    let t0 = [&alice, &bob, &dan].map(|n| n.community_traffic());
    let n0 = [&bob, &dan].map(|n| n.community_diag());
    kim.open_community_file(&id, &a.blob).unwrap();
    kim.open_community_file(&id, &c.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &a.blob).await, "a didn't come");
    assert!(held(&kim, &c.blob).await, "c didn't come");
    let d = since(&kim, &k0);
    let n = d.announcements;
    assert_eq!(
        (
            n.opened_questions,
            n.opened_files_asked,
            n.opened_held,
            n.opened_not_held,
            n.opened_failed,
            n.opened_unasked
        ),
        (2, 3, 1, 2, 0, 0),
        "{n:?}"
    );
    assert_eq!(
        (d.selection.claimed.completed, d.selection.author.completed),
        (1, 1),
        "{:?}",
        d.selection
    );
    assert_eq!(
        (
            haves(&alice, &t0[0]),
            haves(&bob, &t0[1]),
            haves(&dan, &t0[2])
        ),
        (0, 1, 1),
        "Alice's node was asked, or Bob's and Dan's weren't asked once each"
    );
    for (node, before) in [(&bob, &n0[0]), (&dan, &n0[1])] {
        assert_eq!(
            since(node, before).announcements.notes_kept,
            0,
            "a peer took the question as Kim's node's"
        );
    }

    // 2. Within the hour: nobody asked.
    osp_proto::clock::advance(10 * MINUTE);
    for f in [&a, &c] {
        kim.drop_community_file(&id, &f.blob).await.unwrap();
    }
    osp_proto::clock::advance(MINUTE);
    let k1 = kim.community_diag();
    let t1 = [&alice, &bob, &dan].map(|n| n.community_traffic());
    for f in [&a, &c, &b] {
        kim.open_community_file(&id, &f.blob).unwrap();
    }
    fetch_all(&kim, &[&a, &b, &c]).await;
    let d = since(&kim, &k1);
    let n = d.announcements;
    assert_eq!((n.opened_questions, n.opened_files_asked), (0, 0), "{n:?}");
    assert!(n.opened_unasked >= 1, "{n:?}");
    // a from the peer that sent it before, its copy confirmed or claimed.
    let s = d.selection;
    assert_eq!(
        (
            s.author.completed,
            s.confirmed.completed + s.claimed.completed
        ),
        (2, 1),
        "{s:?}"
    );
    assert_eq!(
        (
            haves(&alice, &t1[0]),
            haves(&bob, &t1[1]),
            haves(&dan, &t1[2])
        ),
        (0, 0, 0)
    );

    // 3. An hour on, b from a peer again.
    osp_proto::clock::advance(HOUR);
    kim.drop_community_file(&id, &b.blob).await.unwrap();
    osp_proto::clock::advance(MINUTE);
    let k2 = kim.community_diag();
    let t2 = [&alice, &bob, &dan].map(|n| n.community_traffic());
    kim.open_community_file(&id, &b.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &b.blob).await, "b didn't come");
    let d = since(&kim, &k2);
    let n = d.announcements;
    assert_eq!(
        (n.opened_questions, n.opened_files_asked, n.opened_held),
        (1, 1, 1),
        "{n:?}"
    );
    assert_eq!(
        (d.selection.claimed.completed, d.selection.author.completed),
        (1, 0),
        "{:?}",
        d.selection
    );
    assert_eq!(
        haves(&alice, &t2[0]) + haves(&bob, &t2[1]) + haves(&dan, &t2[2]),
        1
    );
    assert_eq!(haves(&alice, &t2[0]), 0, "Alice's node was asked");
    osp_proto::clock::reset();
}
