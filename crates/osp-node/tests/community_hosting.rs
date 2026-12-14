//! Hosting notifications and the holders a busy author names (ADR 0047, as
//! amended 2026-12-10, stage 4 part E). A subscriber's node that holds one
//! of Alice's files for the community tells her node so, from its bound
//! community media endpoint. Her node checks a piece of the copy before it
//! names it, and names it to a node it answered busy for that file. Only a
//! bound media endpoint's notification or question gets anything, only
//! about the owner's own files; a notification whose file went before it
//! was sent is dropped.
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
    community::{COMMUNITY_ALPN, CommunityId, CommunityMedia, CommunityRequest, CommunityResponse},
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
        // What this file tests came before ADR 0047's 2026-12-13 amendment,
        // and its fixtures count on peers asked at random for new posts' files.
        community_announce: false,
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

/// Alice's node posts a note with a 1 MB file no other file shares.
async fn post(alice: &Node, id: &CommunityId, root: &Path, name: &str) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; 1 << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    let file = alice.import_community_file(id, &path).await.unwrap();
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

/// Alice's node founds Gardeners and posts file a, and sends one whole
/// copy of a file an hour. Bob's node fetches it from hers and tells her
/// node so; her node checks a piece of Bob's copy. Kim's node, subscribed
/// through Alice's only, finds her node busy for file a, as it sent its
/// copy this hour: once its wait ends, it asks who hosts the file, is named
/// Bob's node, and fetches the file from it. A stranger's notification and
/// question without a binding of their endpoint get nothing, and Bob's
/// node, not the author's, names nobody. Jimmy's node, with an hour's
/// random wait before its notification, lets its copy go first: the
/// notification is dropped, never sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_busy_author_names_a_subscriber_that_announced_its_copy() {
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(94);
    let alice = start(root, &net, "Alice", |s| s.community_file_copies_an_hour = 1).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let a = post(&alice, &id, root, "a").await;
    let alices = media(&alice).await;

    // Bob's node fetches file a from Alice's, then tells it so.
    let bob = start(root, &net, "Bob", |_| {}).await;
    bob.subscribe_community(&id, Some(alices)).await.unwrap();
    bob.pull_communities().await.unwrap();
    assert!(
        held(&bob, &a.blob).await,
        "file a didn't come to Bob's node"
    );
    assert_eq!(bob.community_diag().hosting.queued, 1);
    bob.pull_communities().await.unwrap();
    let h = bob.community_diag().hosting;
    assert_eq!((h.sent, h.answered, h.kept), (1, 1, 1));
    assert_eq!(bob.community_diag().conns.hosting.done, 1);
    let h = alice.community_diag().hosting;
    assert_eq!(
        (h.received, h.announcers_new, h.unbound, h.not_own),
        (1, 1, 0, 0)
    );

    // Alice's node checks a piece of Bob's copy before naming it.
    alice.pull_communities().await.unwrap();
    let h = alice.community_diag().hosting;
    assert_eq!((h.checks_passed, h.checks_failed), (1, 0));

    // Kim's node finds Alice's busy for file a.
    let kim = start(root, &net, "Kim", |_| {}).await;
    kim.subscribe_community(&id, Some(alices)).await.unwrap();
    kim.pull_communities().await.unwrap();
    assert!(
        !held(&kim, &a.blob).await,
        "Alice's node sent a second copy"
    );
    // Her node, Kim's only peer, is asked as the file's author's, whatever
    // is known of it (amended 2026-12-13, second, part 2).
    let d = kim.community_diag();
    assert_eq!((d.selection.explored.busy, d.selection.author.busy), (0, 1));
    assert_eq!((d.hosting.who_hosts_due, d.hosting.who_hosts_asked), (1, 0));

    // Once its wait ends, it asks who hosts the file, and gets it from Bob's.
    osp_proto::clock::advance(Duration::from_secs(4 * 60));
    kim.pull_communities().await.unwrap();
    let d = kim.community_diag();
    let h = d.hosting;
    assert_eq!(
        (h.who_hosts_asked, h.who_hosts_answered, h.names_received),
        (1, 1, 1)
    );
    assert!(
        held(&kim, &a.blob).await,
        "file a didn't come from Bob's node"
    );
    assert_eq!(
        (d.selection.offered_named, d.selection.named.completed),
        (1, 1)
    );
    assert_eq!(d.hosting.queued, 1, "Kim's node didn't announce its copy");
    let h = alice.community_diag().hosting;
    assert_eq!((h.who_hosts_served, h.names_given), (1, 1));

    // Only a bound media endpoint gets anything, only of the owner's files.
    let stranger = SecretKey::generate();
    let (node, other) = (SecretKey::generate(), SecretKey::generate());
    let now = osp_proto::clock::now_ms() as u64;
    let unbound = EndpointBinding::new(&node, &other, EndpointKind::Media, now);
    let bound = EndpointBinding::new(&node, &stranger, EndpointKind::Media, now);
    let hosting = |from: EndpointBinding| CommunityRequest::Hosting {
        community: id,
        blob: a.blob,
        from,
    };
    let who_hosts = |from: EndpointBinding| CommunityRequest::WhoHosts {
        community: id,
        blob: a.blob,
        from,
    };
    let answer = ask(&net, &stranger, alices, &hosting(unbound.clone())).await;
    assert!(matches!(answer, CommunityResponse::Hosting { kept: false }));
    let answer = ask(&net, &stranger, alices, &who_hosts(unbound)).await;
    assert!(matches!(answer, CommunityResponse::WhoHosts { hosts } if hosts.is_empty()));
    let h = alice.community_diag().hosting;
    assert_eq!((h.unbound, h.who_hosts_refused), (1, 1));
    let answer = ask(&net, &stranger, media(&bob).await, &hosting(bound.clone())).await;
    assert!(matches!(answer, CommunityResponse::Hosting { kept: false }));
    let answer = ask(
        &net,
        &stranger,
        media(&bob).await,
        &who_hosts(bound.clone()),
    )
    .await;
    assert!(matches!(answer, CommunityResponse::WhoHosts { hosts } if hosts.is_empty()));
    assert_eq!(bob.community_diag().hosting.not_own, 1);
    // A bound endpoint anyone could make is named Bob's node: the binding
    // proves the endpoint, not that it subscribed (ADR 0047, part E).
    let CommunityResponse::WhoHosts { hosts } =
        ask(&net, &stranger, alices, &who_hosts(bound)).await
    else {
        panic!("not an answer to `who_hosts`");
    };
    assert_eq!(hosts, [media(&bob).await]);

    // Jimmy's node lets its copy go before its notification is due.
    let jimmy = start(root, &net, "Jimmy", |s| {
        s.community_hosting_delay = Duration::from_secs(60 * 60);
    })
    .await;
    jimmy
        .subscribe_community(&id, Some(media(&bob).await))
        .await
        .unwrap();
    jimmy.pull_communities().await.unwrap();
    assert!(held(&jimmy, &a.blob).await);
    assert_eq!(jimmy.community_diag().hosting.queued, 1);
    // Room for the records, not the file.
    jimmy.set_community_quota(512 << 10).await.unwrap();
    osp_proto::clock::advance(Duration::from_secs(61 * 60));
    jimmy.pull_communities().await.unwrap();
    assert!(!held(&jimmy, &a.blob).await);
    let h = jimmy.community_diag().hosting;
    assert_eq!((h.not_held, h.sent), (1, 0));
    osp_proto::clock::reset();
}
