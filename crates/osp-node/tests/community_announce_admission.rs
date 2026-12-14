//! Who may announce, and what's taken (ADR 0047, amended 2026-12-13, items
//! 6 and 7). Kim's node takes announcements only from its established
//! peers in the community, from a bound community media endpoint. One
//! from an endpoint it doesn't know is dropped, and spends none of the
//! introductions a newcomer needs (amended 2026-12-13, second, part 1);
//! one without a binding of the endpoint it came from, or for a community
//! Kim doesn't subscribe to, is dropped; and one of a post that isn't new
//! any more is dropped. Each is answered the same.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr, endpoint::presets};
use osp_node::{
    Config, Node, SimSettings,
    simnet::{self, Link, SimNet},
};
use osp_proto::{
    BlobHash, EndpointBinding, EndpointKind, SecretKey,
    community::{
        COMMUNITY_ALPN, CommunityId, CommunityMedia, CommunityRequest, CommunityResponse,
        IntroductionOutcome,
    },
    framing::{read_frame, write_frame},
    rpc::{ClientRequest, ClientResponse},
};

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

/// A stranger's question to `peer`'s media endpoint from the endpoint
/// with `key`, on a connection of its own.
async fn ask(
    net: &SimNet,
    key: &SecretKey,
    peer: EndpointId,
    req: &CommunityRequest,
) -> CommunityResponse {
    let endpoint = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .add_custom_transport(net.link(Link::default()).transport(key.public()))
        .secret_key(key.clone())
        .bind()
        .await
        .unwrap();
    let addr = EndpointAddr::from_parts(peer, [TransportAddr::Custom(simnet::addr(peer))]);
    let conn = endpoint.connect(addr, COMMUNITY_ALPN).await.unwrap();
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    write_frame(&mut send, req).await.unwrap();
    send.finish().unwrap();
    let answer = read_frame(&mut recv).await.unwrap();
    conn.close(0u32.into(), b"done");
    answer
}

/// Alice's node founds Gardeners; Kim's subscribes through it, and a post
/// counts as new for Kim's node for a second only. They become each
/// other's peers. Eight strangers' bound announcements, as many as the
/// introductions a node takes a day, are dropped: none is a potential peer
/// or a source, and a newcomer's introduction after them is still taken.
/// An unbound one,
/// and one for a community Kim doesn't subscribe to, are dropped. Alice
/// posts a and announces it; by the time Kim's node has the record, the
/// post isn't new to it, so the announcement is dropped as not wanted.
#[tokio::test(flavor = "multi_thread")]
async fn only_established_peers_announcements_are_taken() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(33);
    let alice = start(root, &net, "Alice", |_| {}).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let kim = start(root, &net, "Kim", |s| {
        s.community_new_for = Duration::from_secs(1);
    })
    .await;
    kim.subscribe_community(&id, Some(alices)).await.unwrap();
    let kims = media(&kim).await;
    for _ in 0..4 {
        alice.post_community_note(&id, "hello", Vec::new()).unwrap();
        kim.pull_communities().await.unwrap();
        alice.pull_communities().await.unwrap();
    }
    assert!(alice.community_peers(&id).unwrap().0.contains(&kims));

    // Strangers' bound announcements, as many as the introductions a node
    // takes a day: dropped, no potential peers, no sources.
    let x = BlobHash::from_bytes([9; 32]);
    let now = osp_proto::clock::now_ms() as u64;
    let announce = |community: CommunityId, from: EndpointBinding| CommunityRequest::Announce {
        community,
        blobs: vec![x],
        from,
    };
    let strangers: Vec<(SecretKey, EndpointBinding)> = (0..8)
        .map(|_| {
            let (node, endpoint) = (SecretKey::generate(), SecretKey::generate());
            let bound = EndpointBinding::new(&node, &endpoint, EndpointKind::Media, now);
            (endpoint, bound)
        })
        .collect();
    for (key, bound) in &strangers {
        let answer = ask(&net, key, kims, &announce(id, bound.clone())).await;
        assert!(matches!(answer, CommunityResponse::Announced));
    }
    let n = kim.community_diag().announcements;
    assert_eq!(
        (n.received, n.unknown_sender, n.taken, n.unseen),
        (8, 8, 0, 0)
    );
    let (reachable, potential) = kim.community_peers(&id).unwrap();
    for (key, _) in &strangers {
        assert!(!reachable.contains(&key.public()) && !potential.contains(&key.public()));
    }
    // A newcomer's introduction after them is taken.
    let newcomer = SecretKey::generate();
    let answer = ask(
        &net,
        &newcomer,
        kims,
        &CommunityRequest::Introduce { community: id },
    )
    .await;
    assert!(
        matches!(
            answer,
            CommunityResponse::Introduced {
                outcome: Some(IntroductionOutcome::Accepted)
            }
        ),
        "{answer:?}"
    );
    assert!(
        kim.community_peers(&id)
            .unwrap()
            .1
            .contains(&newcomer.public())
    );
    let (stranger, bound) = strangers[0].clone();
    let other = SecretKey::generate();
    let unbound = EndpointBinding::new(&SecretKey::generate(), &other, EndpointKind::Media, now);

    // Unbound, or for a community Kim doesn't subscribe to: dropped.
    let answer = ask(&net, &stranger, kims, &announce(id, unbound)).await;
    assert!(matches!(answer, CommunityResponse::Announced));
    let elsewhere = CommunityId::from_bytes([7; 32]);
    let answer = ask(&net, &stranger, kims, &announce(elsewhere, bound)).await;
    assert!(matches!(answer, CommunityResponse::Announced));
    let n = kim.community_diag().announcements;
    assert_eq!((n.received, n.unbound, n.not_subscribed), (10, 1, 1));
    assert_eq!(n.unknown_sender, 8);

    // Alice's announcement of a post that's old to Kim's node by the time
    // its record comes: not wanted.
    let a = post(&alice, &id, root, "a").await;
    alice.pull_communities().await.unwrap();
    let n = kim.community_diag().announcements;
    assert_eq!((n.received, n.unseen), (11, 1), "{n:?}");
    osp_proto::clock::advance(Duration::from_secs(2));
    kim.pull_communities().await.unwrap();
    let n = kim.community_diag().announcements;
    assert_eq!(
        (n.unseen_matched, n.not_wanted, n.taken),
        (1, 1, 0),
        "{n:?}"
    );
    assert!(!held(&kim, &a.blob).await);
    osp_proto::clock::reset();
}
