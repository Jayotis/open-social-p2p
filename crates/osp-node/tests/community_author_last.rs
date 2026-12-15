//! The authors' nodes last (ADR 0047, amended 2026-12-13, second, part 2).
//! An author's node is the fallback for her own files, whatever Kim's node
//! heard of it: her announcement doesn't put it among the peers, so a
//! holder that announced the file is asked first and hers after it. And
//! recovery counts no author's node as a known source, so Kim's node asks
//! a peer about a file only her node is known to hold, and doesn't ask
//! her node.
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
const FILES: usize = 8;

async fn start(root: &Path, net: &SimNet, name: &str, tweak: fn(&mut SimSettings)) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let mut sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_hosting_delay: Duration::ZERO,
        community_announce: true,
        // No hosts named by a busy author's node (part E): what's tested
        // is what the fetch and recovery do on their own.
        community_hosting_notes: false,
        // Recovery at 30 minutes, as part 2 has it: peer recovery, on by
        // default since 2026-12-15, has its own test
        // (`community_recover_early`).
        community_recover_early: false,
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

/// Rounds of `node` until it holds every one of `files`, a few at most.
async fn until_held(node: &Node, files: &[CommunityMedia], who: &str) {
    for _ in 0..FILES {
        let mut all = true;
        for f in files {
            all &= held(node, &f.blob).await;
        }
        if all {
            return;
        }
        node.pull_communities().await.unwrap();
    }
    panic!("{who}'s node didn't get every file");
}

/// Alice's node sends one whole copy of a file an hour. Bob's and Kim's
/// nodes subscribe, and the three are each other's peers.
///
/// Alice posts 8 files; her node announces them to both. Bob's node
/// fetches them from hers and announces them to Kim's. So Kim's node has
/// two announcements of each, Alice's and Bob's: it asks Bob's node for
/// each first and offers Alice's after it, as her files' author, and
/// Alice's node isn't asked.
///
/// Then Alice posts c. Kim's node is out of reach while Bob's fetches c
/// and announces it, so it has only Alice's announcement, and Alice's node
/// is busy for c. Recovery doesn't count her node as a source: 30 minutes
/// after c's record came, Kim's node asks Bob's, not Alice's, whether it
/// holds c, and c comes from Bob's.
#[tokio::test(flavor = "multi_thread")]
async fn the_authors_node_is_the_fallback() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(37);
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
    let kim = start(root, &net, "Kim", |_| {}).await;
    for n in [&bob, &kim] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &kim]).await;
    let kims = media(&kim).await;

    // Alice posts 8 files; Bob's node fetches them and announces them.
    let mut files = Vec::new();
    for i in 0..FILES {
        files.push(post(&alice, &id, root, &format!("a{i}")).await);
    }
    alice.pull_communities().await.unwrap();
    until_held(&bob, &files, "Bob").await;

    // Kim's node asks Bob's for each first; Alice's is offered after it,
    // as the author's, and never asked.
    let k0 = kim.community_diag();
    let sent0 = alice.community_traffic();
    until_held(&kim, &files, "Kim").await;
    let d = since(&kim, &k0);
    let n = announced(&d);
    assert_eq!(n.taken, 2 * FILES as u64, "{n:?}");
    let s = d.selection;
    assert_eq!(
        (s.offered_announced, s.announced.completed, s.offered_author),
        (FILES as u64, FILES as u64, FILES as u64),
        "{s:?}"
    );
    assert_eq!(
        (
            s.author.completed,
            s.author.busy,
            s.announced.busy,
            s.offered_explored
        ),
        (0, 0, 0, 0),
        "{s:?}"
    );
    assert_eq!(alice.community_traffic().since(&sent0).whole_files, 0);

    // c: Kim's node hears only Alice's announcement, and her node is busy
    // for c once Bob's has it.
    osp_proto::clock::advance(HOUR);
    let k0 = kim.community_diag();
    let c = post(&alice, &id, root, "c").await;
    alice.pull_communities().await.unwrap();
    assert!(net.set_online(kims, false));
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &c.blob).await, "c didn't come to Bob's node");
    assert!(net.set_online(kims, true));
    kim.pull_communities().await.unwrap();
    assert!(
        !held(&kim, &c.blob).await,
        "Alice's node sent past its limit"
    );
    let d = since(&kim, &k0);
    let n = announced(&d);
    assert_eq!((n.received, n.taken), (1, 1), "{n:?}");
    assert_eq!(d.selection.author.busy, 1, "{:?}", d.selection);

    // Not before 30 minutes.
    osp_proto::clock::advance(Duration::from_secs(20 * 60));
    kim.pull_communities().await.unwrap();
    assert_eq!(announced(&since(&kim, &k0)).recovery_questions, 0);

    // Then one question, to Bob's node, though Alice's is pulled too and
    // announced c; c comes from Bob's.
    osp_proto::clock::advance(Duration::from_secs(11 * 60));
    kim.pull_communities().await.unwrap();
    let n = announced(&since(&kim, &k0));
    assert_eq!(
        (
            n.recovery_questions,
            n.recovery_files_asked,
            n.recovery_held
        ),
        (1, 1, 1),
        "{n:?}"
    );
    assert!(held(&kim, &c.blob).await, "c didn't come to Kim's node");
    for n in [alice, bob, kim] {
        n.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
