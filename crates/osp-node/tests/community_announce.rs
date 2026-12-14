//! Holders announce (ADR 0047, amended 2026-12-13). Alice's node announces
//! her new post's file to her reachable peers; each subscriber's node that
//! comes to hold it announces it once to its peers not known to hold it.
//! A node that hasn't seen the post keeps the announcement and pulls that
//! sender's records in its next round. A new post's file comes from the
//! announced sources and the authors' nodes, never from a peer asked at
//! random, and nothing is announced because an announcement came.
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
        // Alice's node busy at its per-file limit for a file she has just
        // posted is what this file tests: her first spread off (ADR 0047,
        // amended 2026-12-13, item 4).
        community_first_spread: false,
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

/// Alice's node sends one whole copy of a file an hour. Bob's, Dan's and
/// Kim's nodes subscribe and become each other's peers. Alice posts file
/// a: her node announces it to all three, which haven't seen the post, so
/// each keeps the announcement and pulls her records first in its next
/// round. Bob's node fetches a from hers, the author's and its only
/// source, and tells Dan's and Kim's, not hers. Dan's node asks Bob's
/// before hers, the author's, gets a from it, and tells only Kim's. Kim's
/// node gets a from Bob's or Dan's, and tells nobody: it knows all three
/// to hold it. No peer is
/// asked at random for a, and nobody announces a again.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_posts_file_spreads_by_announcements() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(31);
    let alice = start(root, &net, "Alice", |s| s.community_file_copies_an_hour = 1).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let bob = start(root, &net, "Bob", |_| {}).await;
    let dan = start(root, &net, "Dan", |_| {}).await;
    let kim = start(root, &net, "Kim", |_| {}).await;
    for n in [&bob, &dan, &kim] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &dan, &kim]).await;
    let [a0, b0, d0, k0] = [&alice, &bob, &dan, &kim].map(|n| n.community_diag());

    // Alice posts a; her node announces it to all three.
    let a = post(&alice, &id, root, "a").await;
    alice.pull_communities().await.unwrap();
    let n = announced(&since(&alice, &a0));
    assert_eq!(
        (
            n.queued_author,
            n.files_announced,
            n.messages,
            n.files_named
        ),
        (1, 1, 3, 3),
        "{n:?}"
    );
    for (node, before) in [(&bob, &b0), (&dan, &d0), (&kim, &k0)] {
        let n = announced(&since(node, before));
        assert_eq!((n.received, n.unseen, n.pulls_forward), (1, 1, 1), "{n:?}");
        assert!(!held(node, &a.blob).await);
    }

    // Bob's node pulls Alice's records first, takes her announcement and
    // fetches a from her node; then tells Dan's and Kim's.
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &a.blob).await, "a didn't come to Bob's node");
    let d = since(&bob, &b0);
    let n = announced(&d);
    assert_eq!(
        (n.pulls_forward_answered, n.unseen_matched, n.taken),
        (1, 1, 1),
        "{n:?}"
    );
    assert_eq!(
        (n.queued, n.files_announced, n.messages),
        (1, 1, 2),
        "{n:?}"
    );
    // Her node is a's author's: offered as that, whatever it announced
    // (amended 2026-12-13, second, part 2).
    assert_eq!(
        (
            d.selection.offered_announced,
            d.selection.offered_author,
            d.selection.author.completed,
            d.selection.offered_explored
        ),
        (0, 1, 1, 0)
    );

    // Dan's node has two announcements of a: it asks Bob's, which sends
    // it, before Alice's, the author's. It tells only Kim's.
    dan.pull_communities().await.unwrap();
    assert!(held(&dan, &a.blob).await, "a didn't come to Dan's node");
    let d = since(&dan, &d0);
    let n = announced(&d);
    assert_eq!((n.received, n.unseen_matched, n.taken), (2, 2, 2), "{n:?}");
    assert_eq!(
        (
            d.selection.offered_explored,
            d.selection.announced.completed
        ),
        (0, 1)
    );
    assert_eq!((n.files_announced, n.messages), (1, 1), "{n:?}");

    // Kim's node has three; it tells nobody, as all three hold a.
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &a.blob).await, "a didn't come to Kim's node");
    let d = since(&kim, &k0);
    let n = announced(&d);
    assert_eq!((n.received, n.taken), (3, 3), "{n:?}");
    assert_eq!(d.selection.offered_explored, 0);
    assert_eq!(d.selection.announced.completed, 1);
    assert_eq!((n.queued, n.no_peer, n.messages), (1, 1, 0), "{n:?}");

    // Nobody announces a again, whatever came to it.
    for n in [&alice, &bob, &dan, &kim] {
        n.pull_communities().await.unwrap();
    }
    assert_eq!(announced(&since(&alice, &a0)).messages, 3);
    assert_eq!(announced(&since(&bob, &b0)).messages, 2);
    assert_eq!(announced(&since(&dan, &d0)).messages, 1);
    assert_eq!(announced(&since(&kim, &k0)).messages, 0);
    osp_proto::clock::reset();
}
