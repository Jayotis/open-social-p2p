//! Recovery (ADR 0047, amended 2026-12-13, item 9). Kim's node misses
//! every announcement of a new post's file: it was out of reach when they
//! went. A file with no known source is asked about once in the round
//! it's wanted, of one of the peers Kim's node just pulled, from its
//! community media endpoint; after that, no sooner than 30 minutes since
//! its record came. A yes makes that peer an announced source, and the
//! file comes from it. The author's node, away now, doesn't count as a
//! source, and nothing is asked once the file is held.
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
/// A budget with room for records but not for a post's file, and one with
/// room for both.
const SMALL: u64 = 1 << 19;
const ROOMY: u64 = 64 << 20;

async fn start(root: &Path, net: &SimNet, name: &str, tweak: fn(&mut SimSettings)) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let mut sim = SimSettings {
        network: Some(net.link(Link::default())),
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

/// Alice's, Bob's, Dan's and Kim's nodes are each other's peers. Alice
/// posts a while Bob's and Dan's nodes have no room for it, and goes
/// away. Kim's node gets the post's record from Bob's or Dan's and asks
/// the first peer it pulls about a at once: a no. While Kim's node is out
/// of reach, Alice is back, Bob's and Dan's nodes get room and fetch a,
/// and their announcements to Kim's fail. Alice goes away again and
/// Kim's node is back: it asks nobody about a until 30 minutes have
/// passed since a's record came, and a doesn't come from Alice's node,
/// out of reach. Then it asks the first peer it pulls, which holds a,
/// and a comes from it. Once a is held, nothing more is asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_missed_announcement_is_recovered() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(35);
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
    let dan = start(root, &net, "Dan", |_| {}).await;
    let kim = start(root, &net, "Kim", |_| {}).await;
    for n in [&bob, &dan, &kim] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &dan, &kim]).await;
    let kims = media(&kim).await;
    let k0 = kim.community_diag();

    // Alice posts a, which Bob's and Dan's nodes have no room for, and
    // goes away. Kim's node gets the record and asks a peer at once: no.
    for n in [&bob, &dan] {
        n.set_community_quota(SMALL).await.unwrap();
    }
    let a = post(&alice, &id, root, "a").await;
    alice.pull_communities().await.unwrap();
    bob.pull_communities().await.unwrap();
    dan.pull_communities().await.unwrap();
    assert!(!held(&bob, &a.blob).await, "Bob's node had room for a");
    assert!(!held(&dan, &a.blob).await, "Dan's node had room for a");
    assert!(net.set_online(alices, false));
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &a.blob).await);
    let n = announced(&since(&kim, &k0));
    assert_eq!(
        (n.recovery_questions, n.recovery_early, n.recovery_not_held),
        (1, 1, 1),
        "{n:?}"
    );

    // Kim's node is out of reach while a goes round.
    let k1 = kim.community_diag();
    assert!(net.set_online(kims, false));
    assert!(net.set_online(alices, true));
    for n in [&bob, &dan] {
        n.set_community_quota(ROOMY).await.unwrap();
        n.pull_communities().await.unwrap();
    }
    assert!(held(&bob, &a.blob).await, "a didn't come to Bob's node");
    assert!(held(&dan, &a.blob).await, "a didn't come to Dan's node");

    // Alice goes away; Kim's node is back, with no announcement, and a
    // can't come from Alice's node. Not before 30 minutes.
    assert!(net.set_online(alices, false));
    assert!(net.set_online(kims, true));
    osp_proto::clock::advance(Duration::from_secs(20 * 60));
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &a.blob).await);
    let n = announced(&since(&kim, &k1));
    assert_eq!((n.received, n.recovery_questions), (0, 0), "{n:?}");

    // Then one question, to a peer just pulled, which holds a.
    osp_proto::clock::advance(Duration::from_secs(11 * 60));
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &a.blob).await, "a didn't come to Kim's node");
    // Taken as sources: Alice's node by her own announcement, at the
    // start, and the peer by its yes.
    let d = since(&kim, &k0);
    let n = announced(&d);
    assert_eq!(
        (
            n.recovery_questions,
            n.recovery_early,
            n.recovery_files_asked,
            n.recovery_held,
            n.taken
        ),
        (2, 1, 2, 1, 2),
        "{n:?}"
    );
    assert_eq!(
        (
            d.selection.announced.completed,
            d.selection.offered_explored
        ),
        (1, 0)
    );

    // Held: nothing more to ask.
    osp_proto::clock::advance(HOUR);
    kim.pull_communities().await.unwrap();
    assert_eq!(announced(&since(&kim, &k0)).recovery_questions, 2);
    osp_proto::clock::reset();
}
