//! Peer recovery, a variant (ADR 0047, amended 2026-12-13, second, part 4).
//! When a wanted new post's file has no known source but its author's
//! node, Kim's node asks a peer about it in the round it's wanted, rather
//! than 30 minutes after its record came. The question goes after the
//! round's pulls and before its fetches: a peer that says yes sends the
//! file in that round and Alice's node isn't asked; with no yes, Alice's
//! node sends it, in that round too. The question is brought forward once a
//! file; after that, the 30 minutes apply as before.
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
const MINUTE: Duration = Duration::from_secs(60);

async fn start(root: &Path, net: &SimNet, name: &str, early: bool) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_hosting_delay: Duration::ZERO,
        community_announce: true,
        community_recover_early: early,
        ..SimSettings::default()
    };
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

/// Alice's, Bob's, Dan's and Kim's nodes are each other's peers, and only
/// Kim's runs peer recovery. Each of Kim's rounds pulls all three of its
/// peers, so recovery has Bob's or Dan's node to ask.
///
/// 1. Kim's node is out of reach while Alice posts a and Bob's and Dan's
///    nodes fetch it, so it misses their announcements. Back, its first
///    round brings a's record, asks Bob or Dan about a, and fetches it from
///    the one that said yes. Alice's node, online, isn't asked.
/// 2. Alice posts b, which nobody else holds. Kim's round brings its record
///    and asks a peer, which says no; Alice's node sends b in that round.
/// 3. Bob's and Dan's nodes let c go after fetching it while Kim's was out
///    of reach, and Alice's node goes away. Kim's round asks about c at
///    once, and nobody has it. Ten minutes later it isn't asked about
///    again; once 30 minutes have passed since its record came, it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_only_its_author_holds_is_asked_about_at_once() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(36);
    let alice = start(root, &net, "Alice", false).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let bob = start(root, &net, "Bob", false).await;
    let dan = start(root, &net, "Dan", false).await;
    let kim = start(root, &net, "Kim", true).await;
    for n in [&bob, &dan, &kim] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &dan, &kim]).await;
    let kims = media(&kim).await;

    // 1. A yes: the file comes from the peer, not from Alice's node.
    assert!(net.set_online(kims, false));
    let a = post(&alice, &id, root, "a").await;
    alice.pull_communities().await.unwrap();
    bob.pull_communities().await.unwrap();
    dan.pull_communities().await.unwrap();
    assert!(held(&bob, &a.blob).await, "a didn't come to Bob's node");
    assert!(held(&dan, &a.blob).await, "a didn't come to Dan's node");
    assert!(net.set_online(kims, true));
    let k0 = kim.community_diag();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &a.blob).await, "a didn't come to Kim's node");
    let d = since(&kim, &k0);
    let n = announced(&d);
    assert_eq!(
        (
            n.recovery_questions,
            n.recovery_early,
            n.recovery_early_files,
            n.recovery_early_held
        ),
        (1, 1, 1, 1),
        "{n:?}"
    );
    assert_eq!(d.selection.announced.completed, 1, "{:?}", d.selection);
    assert_eq!(
        d.selection.author,
        Default::default(),
        "Alice's node was asked for a: {:?}",
        d.selection
    );

    // 2. No yes: Alice's node sends the file in the same round.
    osp_proto::clock::advance(HOUR);
    let b = post(&alice, &id, root, "b").await;
    let k1 = kim.community_diag();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &b.blob).await, "b didn't come to Kim's node");
    let d = since(&kim, &k1);
    let n = announced(&d);
    assert_eq!(
        (
            n.recovery_questions,
            n.recovery_early,
            n.recovery_early_files,
            n.recovery_early_held,
            n.recovery_not_held
        ),
        (1, 1, 1, 0, 1),
        "{n:?}"
    );
    assert_eq!(d.selection.author.completed, 1, "{:?}", d.selection);

    // 3. Brought forward once.
    osp_proto::clock::advance(HOUR);
    assert!(net.set_online(kims, false));
    let c = post(&alice, &id, root, "c").await;
    alice.pull_communities().await.unwrap();
    bob.pull_communities().await.unwrap();
    dan.pull_communities().await.unwrap();
    for n in [&bob, &dan] {
        assert!(held(n, &c.blob).await, "c didn't come to a peer");
        n.drop_community_file(&id, &c.blob).await.unwrap();
        assert!(!held(n, &c.blob).await);
    }
    assert!(net.set_online(alices, false));
    assert!(net.set_online(kims, true));
    let k2 = kim.community_diag();
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &c.blob).await);
    let n = announced(&since(&kim, &k2));
    assert_eq!(
        (
            n.recovery_questions,
            n.recovery_early,
            n.recovery_early_files,
            n.recovery_early_held
        ),
        (1, 1, 1, 0),
        "{n:?}"
    );

    osp_proto::clock::advance(10 * MINUTE);
    kim.pull_communities().await.unwrap();
    let n = announced(&since(&kim, &k2));
    assert_eq!((n.recovery_questions, n.recovery_early), (1, 1), "{n:?}");

    osp_proto::clock::advance(21 * MINUTE);
    kim.pull_communities().await.unwrap();
    let n = announced(&since(&kim, &k2));
    assert_eq!(
        (n.recovery_questions, n.recovery_early, n.recovery_not_held),
        (2, 1, 2),
        "{n:?}"
    );
    osp_proto::clock::reset();
}
