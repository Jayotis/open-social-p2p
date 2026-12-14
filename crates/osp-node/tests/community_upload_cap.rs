//! Finite upload, checked before the simulator trusts it (ADR 0047, amended
//! 2026-12-13, second, part 6). A node with `serving.max_upload_mbps` set
//! paces the files it sends to that rate. The simulator caps every node's
//! wait for a peer at 1 second, piece checks and `have` included, so a
//! holder busy pacing copies must still answer both within it, or the
//! runs' timeouts would count it out of reach.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr, endpoint::presets};
use osp_node::{
    Config, Node, SimSettings,
    simnet::{self, Link, SimNet},
};
use osp_proto::{
    BlobHash, SecretKey,
    community::{COMMUNITY_ALPN, CommunityId, CommunityMedia, CommunityRequest, CommunityResponse},
    framing::{read_frame, write_frame},
    rpc::{ClientRequest, ClientResponse},
};

const HOUR: Duration = Duration::from_secs(60 * 60);
/// The simulator's wait for a peer (`osp_sim::hosting::NETWORK_WAIT`).
const SIM_WAIT: Duration = Duration::from_secs(1);
/// Bob's cap: a home connection's upload, as the runs set it.
const CAP_MBPS: u64 = 20;
/// A photo's size, as the runs set it.
const FILE_BYTES: usize = 4 << 20;

async fn start(root: &Path, net: &SimNet, name: &str, cap_mbps: u64) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    config.serving.max_upload_mbps = cap_mbps;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_hosting_delay: Duration::ZERO,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `node` posts a note with a file of `FILE_BYTES` no other file shares.
async fn post(node: &Node, id: &CommunityId, root: &Path, name: &str) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; FILE_BYTES];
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
            osp_proto::clock::advance(HOUR);
            return;
        }
    }
    panic!("the nodes didn't all become each other's peers");
}

/// A stranger's `have` about `blob` to `peer`'s media endpoint, on a
/// connection of its own: the answer, and how long it took, connecting
/// included.
async fn have(net: &SimNet, peer: EndpointId, id: CommunityId, blob: BlobHash) -> (bool, Duration) {
    let key = SecretKey::generate();
    let endpoint = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .add_custom_transport(net.link(Link::default()).transport(key.public()))
        .secret_key(key)
        .bind()
        .await
        .unwrap();
    let addr = EndpointAddr::from_parts(peer, [TransportAddr::Custom(simnet::addr(peer))]);
    let began = Instant::now();
    let conn = endpoint.connect(addr, COMMUNITY_ALPN).await.unwrap();
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    let req = CommunityRequest::Have {
        community: id,
        blobs: vec![blob],
    };
    write_frame(&mut send, &req).await.unwrap();
    send.finish().unwrap();
    let answer: CommunityResponse = read_frame(&mut recv).await.unwrap();
    let took = began.elapsed();
    conn.close(0u32.into(), b"done");
    let CommunityResponse::Have { blobs } = answer else {
        panic!("not an answer to `have`: {answer:?}");
    };
    (blobs.contains(&blob), took)
}

/// Bob's node sends at most 20 Mbit/s; the others have no cap. Alice posts
/// a file of 4 MiB, and Bob's node fetches it from hers, announces it to
/// its peers and tells her node it holds it. Dan's, Jimmy's and Kim's nodes
/// then fetch it together, Bob's node first, each a copy of 4 MiB, about
/// 1.7 seconds at the cap. While Bob's node sends them, Alice's node checks
/// a piece of Bob's copy, and a stranger asks Bob's node `have`: both are
/// answered within the simulator's wait of 1 second. What Bob's node sent
/// over the fetches' time stays within its cap.
#[tokio::test(flavor = "multi_thread")]
async fn a_holder_at_its_cap_still_answers_checks_and_have_in_time() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(SIM_WAIT);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(20);
    let alice = start(root, &net, "Alice", 0).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let bob = start(root, &net, "Bob", CAP_MBPS).await;
    let dan = start(root, &net, "Dan", 0).await;
    let jimmy = start(root, &net, "Jimmy", 0).await;
    let kim = start(root, &net, "Kim", 0).await;
    for n in [&bob, &dan, &jimmy, &kim] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &dan, &jimmy, &kim]).await;
    let bobs = media(&bob).await;

    // Bob's node gets a, announces it and tells Alice's node.
    let a = post(&alice, &id, root, "a").await;
    alice.pull_communities().await.unwrap();
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &a.blob).await, "a didn't come to Bob's node");
    bob.pull_communities().await.unwrap();
    assert_eq!(bob.community_diag().hosting.sent, 1);

    // The three fetch together; meanwhile Alice's node checks Bob's copy
    // and a stranger asks Bob's node `have`.
    let a0 = alice.community_diag();
    let sent_before = bob.community_traffic().media_bytes;
    let began = Instant::now();
    let fetches = async {
        tokio::join!(
            dan.pull_communities(),
            jimmy.pull_communities(),
            kim.pull_communities()
        )
    };
    let meanwhile = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let asked = have(&net, bobs, id, a.blob).await;
        alice.pull_communities().await.unwrap();
        asked
    };
    let ((d, j, k), (bob_has, took)) = tokio::join!(fetches, meanwhile);
    let elapsed = began.elapsed();
    d.unwrap();
    j.unwrap();
    k.unwrap();
    let sent = bob.community_traffic().media_bytes - sent_before;
    for n in [&dan, &jimmy, &kim] {
        assert!(held(n, &a.blob).await, "a didn't come");
    }

    assert!(bob_has, "Bob's node said it doesn't hold a");
    assert!(took < SIM_WAIT, "`have` took {took:?}");
    let h = alice.community_diag().since(&a0).hosting;
    assert_eq!(
        (h.checks_passed, h.checks_deferred, h.checks_failed),
        (1, 0, 0),
        "{h:?}"
    );
    // Bob's node sent at least one copy, at no more than its cap.
    assert!(sent >= FILE_BYTES as u64, "Bob's node sent {sent} bytes");
    let mbps = sent as f64 * 8.0 / 1e6 / elapsed.as_secs_f64();
    assert!(
        mbps <= CAP_MBPS as f64 * 1.1,
        "{sent} bytes in {elapsed:?}: {mbps:.1} Mbit/s"
    );
    println!("Bob's node sent {sent} bytes in {elapsed:?}: {mbps:.1} Mbit/s; `have` in {took:?}");
    osp_proto::clock::reset();
}
