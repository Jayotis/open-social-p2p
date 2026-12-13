//! Authors' profiles passed on within a community (ADR 0047 item 5, stage 4
//! part D). Alice's node gives her profile to the community's nodes that
//! ask from a bound community media endpoint, and they pass it on to
//! others that ask them. A node none of whose peers holds a post's file
//! fetches it from Alice's node, as her profile names it, after its peers.
//! When her node can't be reached there, the node's peers are asked for a
//! newer profile, and again no sooner than an hour later.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr, endpoint::presets};
use osp_node::{
    Config, Node, SimSettings,
    simnet::{self, Link, SimNet},
};
use osp_proto::{
    BlobHash, EndpointBinding, EndpointKind, SecretKey,
    community::{COMMUNITY_ALPN, CommunityId, CommunityMedia, CommunityRequest, CommunityResponse},
    framing::{read_frame, write_frame},
    rpc::{ClientRequest, ClientResponse},
};

const MB: u64 = 1 << 20;

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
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

/// `mb` megabytes no other file shares.
fn some_file(dir: &Path, name: &str, mb: usize) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0; mb << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Alice's node posts a note with a 2 MB file, signed by her.
async fn post(alice: &Node, id: &CommunityId, root: &Path, name: &str) -> CommunityMedia {
    let file = alice
        .import_community_file(id, &some_file(root, name, 2))
        .await
        .unwrap();
    alice.post_community_note(id, name, vec![file]).unwrap();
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

/// Alice's node founds Gardeners and posts file a. Bob's node, with room
/// for no file, subscribes through hers and gets her profile from her
/// node. Kim's node subscribes through Bob's only: it gets Alice's profile
/// from Bob's, and file a, which Bob's lacks, from Alice's node, offered
/// after Bob's. A stranger's question gets nothing without a binding of
/// its own endpoint, and Alice's profile with one, never a non-author's.
/// Alice's node posts file c and goes offline: Kim's fetch gets no answer
/// from it, so her profile is stale and Bob's node is asked about her at once,
/// with nothing newer, and then not again within the hour.
#[tokio::test(flavor = "multi_thread")]
async fn an_authors_profile_spreads_with_her_posts_and_her_node_sends_what_no_peer_holds() {
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(93);
    let alice = start(root, &net, "Alice").await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let a = post(&alice, &id, root, "a").await;
    let alices = media(&alice).await;

    let bob = start(root, &net, "Bob").await;
    bob.set_community_quota(MB).await.unwrap();
    bob.subscribe_community(&id, Some(alices)).await.unwrap();
    bob.pull_communities().await.unwrap();
    assert!(!held(&bob, &a.blob).await, "file a came past Bob's room");
    let p = bob.community_diag().profiles;
    assert_eq!(
        (p.asked, p.authors_asked, p.received, p.taken),
        (1, 1, 1, 1)
    );
    let p = alice.community_diag().profiles;
    assert_eq!((p.served_asks, p.served, p.unbound), (1, 1, 0));

    let kim = start(root, &net, "Kim").await;
    kim.subscribe_community(&id, Some(media(&bob).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    assert!(
        held(&kim, &a.blob).await,
        "file a didn't come from Alice's node"
    );
    let diag = kim.community_diag();
    let p = diag.profiles;
    assert_eq!((p.asked, p.received, p.taken, p.refused), (1, 1, 1, 0));
    let s = diag.selection;
    assert_eq!((s.offered_author, s.author.completed), (1, 1));
    assert_eq!(s.explored.not_hosting, 1, "Bob's node wasn't asked first");
    assert_eq!(diag.distribution.new_done, 1);
    assert_eq!(diag.conns.profile.done, 1);
    let p = bob.community_diag().profiles;
    assert_eq!((p.served_asks, p.served), (1, 1));

    // Only within the community: a question from an endpoint its binding
    // doesn't name gets nothing; one that does gets Alice's profile, and
    // none of someone who never posted there.
    let stranger = SecretKey::generate();
    let (node, other) = (SecretKey::generate(), SecretKey::generate());
    let nobody = SecretKey::generate().public();
    let question = |from: EndpointBinding| CommunityRequest::Profiles {
        community: id,
        authors: vec![alice.identity(), nobody],
        from,
    };
    let now = osp_proto::clock::now_ms() as u64;
    let unbound = EndpointBinding::new(&node, &other, EndpointKind::Media, now);
    let CommunityResponse::Profiles { profiles } =
        ask(&net, &stranger, alices, &question(unbound)).await
    else {
        panic!("not an answer to `profiles`");
    };
    assert!(profiles.is_empty(), "an unbound endpoint got a profile");
    assert_eq!(alice.community_diag().profiles.unbound, 1);
    let bound = EndpointBinding::new(&node, &stranger, EndpointKind::Media, now);
    let CommunityResponse::Profiles { profiles } =
        ask(&net, &stranger, alices, &question(bound)).await
    else {
        panic!("not an answer to `profiles`");
    };
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].signer(), alice.identity());

    // Alice's node offline: Kim's node gets no answer from it for file c.
    let c = post(&alice, &id, root, "c").await;
    bob.pull_communities().await.unwrap();
    assert!(net.set_online(alices, false));
    kim.pull_communities().await.unwrap();
    assert!(!held(&kim, &c.blob).await);
    // A connection kept from file a's fetch no longer answers.
    let diag = kim.community_diag();
    let author = diag.selection.author;
    assert_eq!(author.unreachable + author.failed, 1);
    assert_eq!(diag.profiles.stale, 1);
    kim.pull_communities().await.unwrap();
    let p = kim.community_diag().profiles;
    assert_eq!(
        (p.asked, p.not_newer),
        (2, 1),
        "Bob's node wasn't asked about her"
    );
    kim.pull_communities().await.unwrap();
    assert_eq!(
        kim.community_diag().profiles.asked,
        2,
        "asked again within the hour"
    );
    osp_proto::clock::advance(Duration::from_secs(61 * 60));
    kim.pull_communities().await.unwrap();
    assert_eq!(kim.community_diag().profiles.asked, 3);
    osp_proto::clock::reset();
}
