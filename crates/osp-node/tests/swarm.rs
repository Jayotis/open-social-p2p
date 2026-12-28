//! The follower swarm (doc 13): what a follower's node fetched ahead of time
//! is served to anyone only if its owner chose to share it; the author's
//! node, and a resharer's that hosts the media, names followers holding a
//! copy, to its followers only; and a node in the swarm spreads out its
//! fetches and tries other followers first.
//!
//! All nodes run in this process on loopback with relays and DNS lookup off.
//! Requires ffmpeg.

use std::{
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    time::{Duration, Instant},
};

use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, SecretKey, TransportAddr,
    address_lookup::MemoryLookup,
    endpoint::{Connection, presets},
    protocol::Router,
};
use iroh_blobs::{BlobsProtocol, Hash, store::mem::MemStore};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use osp_node::{BlobClass, Config, Home, Node, RelayChoice, SimSettings};
use osp_proto::{
    Attachment, BlobHash, SOCIAL_ALPN,
    framing::{read_frame, write_frame},
    rpc::{ClientRequest, ClientResponse, PeerRecord},
    social::{SocialRequest, SocialResponse},
};

/// Matches `MAX_SWARM_SAMPLES_PER_HOUR` in `social.rs`.
const SWARM_SAMPLES_PER_HOUR: usize = 60;
/// Matches `MAX_HOSTING_CHECKS_PER_HOUR` in `social.rs`.
const HOSTING_CHECKS_PER_HOUR: usize = 60;
/// Long enough for anything on loopback.
const PROMPTLY: Duration = Duration::from_secs(30);

/// Starts a node. One that shares fetches large files at once, not spread
/// out over minutes.
async fn start(root: &Path, name: &str, share_prefetched: bool) -> Node {
    start_spread(root, name, share_prefetched, Duration::ZERO).await
}

async fn start_spread(root: &Path, name: &str, share_prefetched: bool, spread: Duration) -> Node {
    let mut config = Config::local_test(name);
    config.swarm.share_prefetched = share_prefetched;
    let sim = SimSettings {
        prefetch_spread: spread,
        ..SimSettings::default()
    };
    start_with(root, &config, sim).await
}

async fn start_with(root: &Path, config: &Config, sim: SimSettings) -> Node {
    let home = root.join(config.name.to_lowercase());
    Node::init(&home, config).unwrap();
    Node::spawn_sim(&home, sim).await.unwrap()
}

/// A plain-http relay on loopback. Keep the server; dropping it stops it.
async fn local_relay() -> (Server, RelayUrl) {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let server = Server::spawn(config).await.unwrap();
    let url = format!("http://{}", server.http_addr().unwrap())
        .parse()
        .unwrap();
    (server, url)
}

/// Stops a node, changes whether it shares, and starts it again.
async fn restart_sharing(node: Node, root: &Path, name: &str, share_prefetched: bool) -> Node {
    node.shutdown().await.unwrap();
    let home = Home::new(root.join(name.to_lowercase()));
    let mut config = Config::load(&home.config()).unwrap();
    config.swarm.share_prefetched = share_prefetched;
    config.save(&home.config()).unwrap();
    let sim = SimSettings {
        prefetch_spread: Duration::ZERO,
        ..SimSettings::default()
    };
    Node::spawn_sim(home.root(), sim).await.unwrap()
}

async fn call(node: &Node, req: ClientRequest) -> ClientResponse {
    match node.handle(req).await {
        ClientResponse::Error { message } => panic!("request failed: {message}"),
        resp => resp,
    }
}

async fn follow(node: &Node, author: &Node) {
    let ClientResponse::Ticket { ticket } = call(author, ClientRequest::Invite).await else {
        panic!("no ticket");
    };
    call(node, ClientRequest::Follow { ticket }).await;
    call(node, ClientRequest::Sync).await;
}

/// Posts a photo. A `small` one is under 1 MiB; otherwise it's noise, which
/// compresses badly, about 3 MB. Returns its attachment.
async fn post_photo(node: &Node, dir: &Path, small: bool) -> Attachment {
    let photo = dir.join("photo.png");
    let source = if small {
        "testsrc=size=640x360"
    } else {
        "nullsrc=s=2048x2048,geq=random(1)*255:random(1)*255:random(1)*255"
    };
    let status = tokio::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", source])
        .args(["-frames:v", "1"])
        .arg(&photo)
        .status()
        .await
        .expect("ffmpeg must be installed");
    assert!(status.success());
    let post = ClientRequest::Post {
        content: "a photo".into(),
        attachments: vec![photo],
        uploads: vec![],
        upload: None,
    };
    call(node, post).await;
    let ClientResponse::Feed { items } = call(node, ClientRequest::Feed { limit: 1 }).await else {
        panic!("no feed");
    };
    let photo = items[0].attachments[0].attachment.clone();
    assert_eq!(photo.size <= 1 << 20, small, "{} bytes", photo.size);
    photo
}

/// Waits until `node` holds `blob` as a prefetched copy.
async fn prefetched(node: &Node, blob: &BlobHash) {
    let started = Instant::now();
    while node.blob_class(blob).unwrap() != Some(BlobClass::Prefetch) {
        assert!(started.elapsed() < PROMPTLY, "not prefetched");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// A peer node made by hand, connected to a node over `osp/social/1`.
/// Holds its endpoint, since dropping that closes the connection.
struct Peer {
    endpoint: Endpoint,
    conn: Connection,
    /// Serves blobs, for a peer that does.
    _serving: Option<Router>,
}

impl Peer {
    async fn new(node: &EndpointAddr) -> Self {
        let lookup = MemoryLookup::new();
        lookup.add_endpoint_info(node.clone());
        let endpoint = Endpoint::builder(presets::Minimal)
            .secret_key(SecretKey::generate())
            .address_lookup(lookup)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0".parse::<SocketAddr>().unwrap())
            .unwrap()
            .bind()
            .await
            .unwrap();
        let conn = endpoint.connect(node.clone(), SOCIAL_ALPN).await.unwrap();
        Self {
            endpoint,
            conn,
            _serving: None,
        }
    }

    /// A peer that follows the node, sharing or not.
    async fn follower(node: &EndpointAddr, shares_prefetched: bool) -> Self {
        let peer = Self::new(node).await;
        let req = SocialRequest::Subscribe {
            addr: peer.endpoint.addr(),
            shares_prefetched,
            media: None,
            direct: None,
        };
        assert!(matches!(peer.ask(&req).await, SocialResponse::Ok));
        peer
    }

    /// A follower that shares, serving what is in `media` to anyone.
    async fn follower_serving(node: &EndpointAddr, media: &MemStore) -> Self {
        let mut peer = Self::follower(node, true).await;
        let router = Router::builder(peer.endpoint.clone())
            .accept(iroh_blobs::ALPN, BlobsProtocol::new(media, None))
            .spawn();
        peer._serving = Some(router);
        peer
    }

    /// Downloads `blob` from `node` into `media`.
    async fn fetch(&self, node: &EndpointAddr, blob: BlobHash, media: &MemStore) {
        let conn = self
            .endpoint
            .connect(node.clone(), iroh_blobs::ALPN)
            .await
            .unwrap();
        let hash = Hash::from_bytes(*blob.as_bytes());
        media.remote().fetch(conn, hash).await.unwrap();
    }

    async fn ask(&self, req: &SocialRequest) -> SocialResponse {
        let (mut send, mut recv) = self.conn.open_bi().await.unwrap();
        write_frame(&mut send, req).await.unwrap();
        send.finish().unwrap();
        read_frame(&mut recv).await.unwrap()
    }

    /// The nodes the node names as hosts of `blob`.
    async fn who_hosts(&self, blob: BlobHash) -> Vec<EndpointId> {
        match self.ask(&SocialRequest::WhoHosts { blob }).await {
            SocialResponse::Hosts { nodes } => nodes.into_iter().map(|a| a.id).collect(),
            other => panic!("unexpected {other:?}"),
        }
    }

    /// Waits until the node names `host` as a host of `blob`. Slowly
    /// enough to stay within the samples a follower gets an hour.
    async fn wait_for_host(&self, blob: BlobHash, host: EndpointId) {
        let started = Instant::now();
        while !self.who_hosts(blob).await.contains(&host) {
            assert!(started.elapsed() < PROMPTLY, "{host} was never named");
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    async fn hosting(&self, blob: BlobHash) -> SocialResponse {
        self.ask(&SocialRequest::Hosting {
            blob,
            reshare: None,
        })
        .await
    }
}

/// The path `node` uses to reach `peer` now: "direct", "relay", or "" with
/// no connection.
async fn path_to(node: &Node, peer: &Node) -> String {
    let ClientResponse::Status(status) = call(node, ClientRequest::Status).await else {
        panic!("no status");
    };
    let info = status.peers.into_iter().find(|p| p.node == peer.node_id());
    info.map(|p| p.path).unwrap_or_default()
}

/// What `node` measured about `other` (ADR 0011).
async fn peer(node: &Node, other: EndpointId) -> Option<PeerRecord> {
    match call(node, ClientRequest::Peers).await {
        ClientResponse::Peers { peers } => peers.into_iter().find(|p| p.node == other),
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_followers_that_share_serve_what_they_prefetched() {
    let dir = tempfile::tempdir().unwrap();
    let alice = start(dir.path(), "Alice", false).await;
    let bob = start(dir.path(), "Bob", true).await;
    let carol = start(dir.path(), "Carol", false).await;
    let photo = post_photo(&alice, dir.path(), true).await;

    // Bob and Carol follow Alice and fetch her photo ahead of time.
    for node in [&bob, &carol] {
        follow(node, &alice).await;
        assert_eq!(
            node.blob_class(&photo.blob).unwrap(),
            Some(BlobClass::Prefetch)
        );
    }

    // A stranger may download Bob's copy, but not Carol's.
    let dave = start(dir.path(), "Dave", false).await;
    let from = async |node: &Node| {
        dave.download_blob_from(&photo.blob, photo.size, &[node.addr().await])
            .await
    };
    assert!(from(&carol).await.is_err(), "Carol doesn't share");
    from(&bob).await.expect("Bob shares");

    // Each names itself as a host only if it serves the photo to anyone.
    let hosts = Peer::new(&bob.addr().await)
        .await
        .who_hosts(photo.blob)
        .await;
    assert!(hosts.contains(&bob.node_id()), "{hosts:?}");
    assert!(hosts.contains(&alice.node_id()), "{hosts:?}");
    let hosts = Peer::new(&carol.addr().await)
        .await
        .who_hosts(photo.blob)
        .await;
    assert!(!hosts.contains(&carol.node_id()), "{hosts:?}");
    assert!(hosts.contains(&alice.node_id()), "{hosts:?}");

    // Sharing can be turned off: the copy stays, served only to Bob's devices.
    let bob = restart_sharing(bob, dir.path(), "Bob", false).await;
    assert_eq!(
        bob.blob_class(&photo.blob).unwrap(),
        Some(BlobClass::Prefetch)
    );
    let erin = start(dir.path(), "Erin", false).await;
    let got = erin
        .download_blob_from(&photo.blob, photo.size, &[bob.addr().await])
        .await;
    assert!(got.is_err(), "Bob stopped sharing");
    let hosts = Peer::new(&bob.addr().await)
        .await
        .who_hosts(photo.blob)
        .await;
    assert!(!hosts.contains(&bob.node_id()), "{hosts:?}");

    for node in [alice, bob, carol, dave, erin] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_author_names_followers_with_a_copy_only_to_followers() {
    let dir = tempfile::tempdir().unwrap();
    let alice = start(dir.path(), "Alice", false).await;
    let addr = alice.addr().await;
    let photo = post_photo(&alice, dir.path(), false).await;

    // Bob shares, and tells Alice's node once he holds a copy. Carol doesn't.
    let bob = start(dir.path(), "Bob", true).await;
    let carol = start(dir.path(), "Carol", false).await;
    follow(&bob, &alice).await;
    follow(&carol, &alice).await;
    prefetched(&bob, &photo.blob).await;
    prefetched(&carol, &photo.blob).await;
    let watcher = Peer::follower(&addr, false).await;
    watcher.wait_for_host(photo.blob, bob.node_id()).await;
    let follower = Peer::follower(&addr, false).await;
    let hosts = follower.who_hosts(photo.blob).await;
    assert_eq!(hosts[0], alice.node_id(), "{hosts:?}");
    assert!(hosts.contains(&bob.node_id()), "{hosts:?}");
    assert!(!hosts.contains(&carol.node_id()), "{hosts:?}");

    // A stranger hears only of Alice's node.
    let stranger = Peer::new(&addr).await;
    assert_eq!(stranger.who_hosts(photo.blob).await, [alice.node_id()]);

    // Only a follower that shares may say it holds a copy, only of Alice's
    // own media, and only one it sends a piece of when Alice's node asks.
    let media = MemStore::new();
    let sharing = Peer::follower_serving(&addr, &media).await;
    let other = BlobHash::from_bytes([7; 32]);
    for (peer, blob) in [
        (&stranger, photo.blob),
        (&follower, photo.blob),
        (&sharing, other),
        (&sharing, photo.blob),
    ] {
        let resp = peer.hosting(blob).await;
        assert!(matches!(resp, SocialResponse::Error { .. }), "{resp:?}");
    }
    sharing.fetch(&addr, photo.blob, &media).await;
    assert!(matches!(
        sharing.hosting(photo.blob).await,
        SocialResponse::Ok
    ));
    let hosts = follower.who_hosts(photo.blob).await;
    assert!(hosts.contains(&sharing.endpoint.id()), "{hosts:?}");
    let hosts = sharing.who_hosts(photo.blob).await;
    assert!(!hosts.contains(&sharing.endpoint.id()), "{hosts:?}");

    // A follower gets only so many samples an hour; it has had two.
    for _ in 2..SWARM_SAMPLES_PER_HOUR {
        assert!(follower.who_hosts(photo.blob).await.len() > 1);
    }
    assert_eq!(follower.who_hosts(photo.blob).await, [alice.node_id()]);

    // A follower that stops sharing isn't named any more. Once it has
    // synced, its node has subscribed again, saying so.
    let bob = restart_sharing(bob, dir.path(), "Bob", false).await;
    call(&bob, ClientRequest::Sync).await;
    let hosts = Peer::follower(&addr, false)
        .await
        .who_hosts(photo.blob)
        .await;
    assert!(!hosts.contains(&bob.node_id()), "{hosts:?}");
    assert!(hosts.contains(&sharing.endpoint.id()), "{hosts:?}");

    for node in [alice, bob, carol] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_follower_that_says_it_holds_a_copy_is_checked_once() {
    let dir = tempfile::tempdir().unwrap();
    let alice = start(dir.path(), "Alice", false).await;
    let addr = alice.addr().await;
    let photo = post_photo(&alice, dir.path(), false).await;
    let follower = Peer::follower(&addr, false).await;
    let media = MemStore::new();
    let sharing = Peer::follower_serving(&addr, &media).await;
    let named = async || follower.who_hosts(photo.blob).await;

    // Without a copy, it isn't named.
    let resp = sharing.hosting(photo.blob).await;
    assert!(
        matches!(&resp, SocialResponse::Error { message } if message.contains("piece")),
        "{resp:?}"
    );
    assert!(!named().await.contains(&sharing.endpoint.id()));
    // With one, it is.
    sharing.fetch(&addr, photo.blob, &media).await;
    assert!(matches!(
        sharing.hosting(photo.blob).await,
        SocialResponse::Ok
    ));
    assert!(named().await.contains(&sharing.endpoint.id()));

    // Saying so again isn't checked: it isn't counted against the checks
    // it may have an hour.
    for _ in 0..HOSTING_CHECKS_PER_HOUR {
        assert!(matches!(
            sharing.hosting(photo.blob).await,
            SocialResponse::Ok
        ));
    }
    // Its other claims are, until it has had all of them.
    let thumb = photo.thumbnail.expect("a thumbnail").blob;
    for _ in 2..HOSTING_CHECKS_PER_HOUR {
        let resp = sharing.hosting(thumb).await;
        assert!(
            matches!(&resp, SocialResponse::Error { message } if message.contains("piece")),
            "{resp:?}"
        );
    }
    let resp = sharing.hosting(thumb).await;
    assert!(
        matches!(&resp, SocialResponse::Error { message } if message.contains("this hour")),
        "{resp:?}"
    );

    alice.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn followers_heard_from_lately_are_named_first() {
    let dir = tempfile::tempdir().unwrap();
    let lately = Duration::from_secs(2);
    let sim = SimSettings {
        heard_lately: lately,
        ..SimSettings::default()
    };
    let alice = start_with(dir.path(), &Config::local_test("Alice"), sim).await;
    let addr = alice.addr().await;
    let photo = post_photo(&alice, dir.path(), false).await;
    // More followers with a copy than one answer names.
    let mut sharing = Vec::new();
    for _ in 0..8 {
        let media = MemStore::new();
        let peer = Peer::follower_serving(&addr, &media).await;
        peer.fetch(&addr, photo.blob, &media).await;
        assert!(matches!(peer.hosting(photo.blob).await, SocialResponse::Ok));
        sharing.push((peer, media));
    }

    // Once none has been heard from lately, one asks for something.
    tokio::time::sleep(lately).await;
    let live = &sharing[3].0;
    let resp = live.ask(&SocialRequest::GetProfile).await;
    assert!(matches!(resp, SocialResponse::Profile { .. }), "{resp:?}");
    let follower = Peer::follower(&addr, false).await;
    for _ in 0..5 {
        let hosts = follower.who_hosts(photo.blob).await;
        assert_eq!(hosts.len(), 7, "Alice's node and six followers: {hosts:?}");
        assert_eq!(hosts[1], live.endpoint.id(), "{hosts:?}");
    }

    alice.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn followers_reached_directly_are_named_before_those_through_a_relay() {
    let dir = tempfile::tempdir().unwrap();
    let (_relay, url) = local_relay().await;
    // Nodes that use the relay: their follow codes name only the relay.
    let start_on_relay = async |name: &str, share_prefetched: bool, relay_only: bool| {
        let mut config = Config::local_test(name);
        config.network.relay = RelayChoice::Custom(vec![url.to_string()]);
        if relay_only {
            config.network.relay_only = true;
            config.network.bind = None;
        }
        config.swarm.share_prefetched = share_prefetched;
        let sim = SimSettings {
            prefetch_spread: Duration::ZERO,
            ..SimSettings::default()
        };
        start_with(dir.path(), &config, sim).await
    };
    let alice = start_on_relay("Alice", false, false).await;
    let photo = post_photo(&alice, dir.path(), false).await;
    // Peers made here don't use the relay: they're given her IP addresses.
    let ClientResponse::Status(status) = call(&alice, ClientRequest::Status).await else {
        panic!("no status");
    };
    let ips = status
        .local_addrs
        .iter()
        .map(|a| TransportAddr::Ip(a.parse().unwrap()));
    let addr = EndpointAddr::from_parts(alice.node_id(), ips);
    // Bob's node reaches Alice's only through the relay; Carol's finds a
    // direct path once they're connected.
    let bob = start_on_relay("Bob", true, true).await;
    let carol = start_on_relay("Carol", true, false).await;
    for node in [&bob, &carol] {
        follow(node, &alice).await;
        prefetched(node, &photo.blob).await;
    }
    let follower = Peer::follower(&addr, false).await;
    for node in [&bob, &carol] {
        follower.wait_for_host(photo.blob, node.node_id()).await;
    }
    let started = Instant::now();
    while path_to(&alice, &carol).await != "direct" {
        assert!(started.elapsed() < PROMPTLY, "no direct path to Carol");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(path_to(&alice, &bob).await, "relay");
    // Heard from since.
    call(&carol, ClientRequest::Sync).await;

    for ask in 0..10 {
        let hosts = follower.who_hosts(photo.blob).await;
        let place = |node: &Node| hosts.iter().position(|h| *h == node.node_id()).unwrap();
        // What Alice's node says of each path at this ask. The test saw
        // Carol's as direct above; a failure here says whether it still
        // was (it failed on main on 2026-11-27 and twice on 2026-12-28,
        // and nowhere else: the cause isn't known).
        let (to_carol, to_bob) = (path_to(&alice, &carol).await, path_to(&alice, &bob).await);
        assert!(
            place(&carol) < place(&bob),
            "ask {ask}: Carol ({}), reached by {to_carol:?}, is named at {} and Bob ({}), reached by {to_bob:?}, at {}, of {hosts:?}",
            carol.node_id().fmt_short(),
            place(&carol),
            bob.node_id().fmt_short(),
            place(&bob),
        );
    }

    for node in [alice, bob, carol] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_in_the_swarm_fetches_from_other_followers_first() {
    let dir = tempfile::tempdir().unwrap();
    let alice = start(dir.path(), "Alice", false).await;
    let photo = post_photo(&alice, dir.path(), false).await;
    let bob = start(dir.path(), "Bob", true).await;
    follow(&bob, &alice).await;
    prefetched(&bob, &photo.blob).await;
    let follower = Peer::follower(&alice.addr().await, false).await;
    follower.wait_for_host(photo.blob, bob.node_id()).await;

    // Dave gets the photo from Bob, not from Alice.
    let dave = start(dir.path(), "Dave", true).await;
    follow(&dave, &alice).await;
    prefetched(&dave, &photo.blob).await;
    let from_bob = peer(&dave, bob.node_id()).await.expect("Bob's node");
    assert!(
        from_bob.counts.received_bytes >= 0.999 * photo.size as f64,
        "{from_bob:?}"
    );
    let from_alice = peer(&dave, alice.node_id()).await.expect("Alice's node");
    assert!(
        from_alice.counts.received_bytes < photo.size as f64,
        "{from_alice:?}"
    );
    // And tells Alice's node it holds a copy too. It doesn't name Bob to
    // others: Alice's node named him to followers only.
    follower.wait_for_host(photo.blob, dave.node_id()).await;
    let hosts = Peer::new(&dave.addr().await)
        .await
        .who_hosts(photo.blob)
        .await;
    assert!(!hosts.contains(&bob.node_id()), "{hosts:?}");

    for node in [alice, bob, dave] {
        node.shutdown().await.unwrap();
    }
}

/// ADR 0023: once Dave's node fetched Alice's photo from Bob's, each keeps
/// the other as a partner for Alice's swarm, from its own side: Dave's
/// because Bob served him, Bob's because he served Dave. Neither is a
/// partner for anyone else's posts, and Alice's own node is no one's.
#[tokio::test(flavor = "multi_thread")]
async fn followers_that_swapped_a_creators_media_become_partners_for_her_posts() {
    let dir = tempfile::tempdir().unwrap();
    let alice = start(dir.path(), "Alice", false).await;
    let photo = post_photo(&alice, dir.path(), false).await;
    let bob = start(dir.path(), "Bob", true).await;
    follow(&bob, &alice).await;
    prefetched(&bob, &photo.blob).await;
    let follower = Peer::follower(&alice.addr().await, false).await;
    follower.wait_for_host(photo.blob, bob.node_id()).await;

    let dave = start(dir.path(), "Dave", true).await;
    follow(&dave, &alice).await;
    prefetched(&dave, &photo.blob).await;
    let alice_key = alice.identity();
    // Each side is noted just after its end of the transfer: Dave's once
    // the photo is stored, Bob's once the transfer has ended there.
    let started = Instant::now();
    while dave.partners_of(&alice_key).unwrap() != vec![bob.node_id()]
        || bob.partners_of(&alice_key).unwrap() != vec![dave.node_id()]
    {
        assert!(
            started.elapsed() < PROMPTLY,
            "Dave and Bob never noted each other"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let someone_else = SecretKey::generate().public();
    assert!(dave.partners_of(&someone_else).unwrap().is_empty());

    for node in [alice, bob, dave] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resharer_that_hosts_names_its_followers_with_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let alice = start(dir.path(), "Alice", false).await;
    let photo = post_photo(&alice, dir.path(), false).await;
    let received = async |node: &Node, from: &Node| {
        let record = peer(node, from.node_id()).await;
        record.map_or(0.0, |r| r.counts.received_bytes.round())
    };

    // Bob follows Alice and reshares her photo, hosting it.
    let bob = start(dir.path(), "Bob", false).await;
    follow(&bob, &alice).await;
    let ClientResponse::Feed { items } = call(&bob, ClientRequest::Feed { limit: 1 }).await else {
        panic!("no feed");
    };
    let reshare = ClientRequest::Reshare {
        id: items[0].id,
        host: true,
    };
    call(&bob, reshare).await;
    let addr = bob.addr().await;

    // Carol follows only Bob. Bob's node names Alice's as a host too, but
    // hers comes last: Carol gets the photo from Bob.
    let carol = start(dir.path(), "Carol", true).await;
    follow(&carol, &bob).await;
    prefetched(&carol, &photo.blob).await;
    assert!(received(&carol, &bob).await >= photo.size as f64);
    assert!(received(&carol, &alice).await < photo.size as f64);

    // Carol told Bob's node she holds a copy. It names her to its followers,
    // not to strangers.
    let follower = Peer::follower(&addr, false).await;
    follower.wait_for_host(photo.blob, carol.node_id()).await;
    let stranger = Peer::new(&addr).await;
    let hosts = stranger.who_hosts(photo.blob).await;
    assert!(!hosts.contains(&carol.node_id()), "{hosts:?}");

    // Dave, following only Bob too, gets it from Carol.
    let dave = start(dir.path(), "Dave", true).await;
    follow(&dave, &bob).await;
    prefetched(&dave, &photo.blob).await;
    assert!(received(&dave, &carol).await >= photo.size as f64);
    assert!(received(&dave, &bob).await < photo.size as f64);
    assert!(received(&dave, &alice).await < photo.size as f64);

    // Bob's node keeps track only of media it hosts, not of what it just
    // fetched ahead of time.
    let other = post_photo(&alice, dir.path(), true).await;
    call(&bob, ClientRequest::Sync).await;
    prefetched(&bob, &other.blob).await;
    let media = MemStore::new();
    let sharing = Peer::follower_serving(&addr, &media).await;
    sharing.fetch(&addr, photo.blob, &media).await;
    sharing.fetch(&alice.addr().await, other.blob, &media).await;
    let resp = sharing.hosting(other.blob).await;
    assert!(matches!(resp, SocialResponse::Error { .. }), "{resp:?}");
    assert!(matches!(
        sharing.hosting(photo.blob).await,
        SocialResponse::Ok
    ));

    for node in [alice, bob, carol, dave] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_comes_in_parts_from_several_followers_with_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let alice = start(dir.path(), "Alice", false).await;
    let photo = post_photo(&alice, dir.path(), false).await;
    assert!(
        photo.size >= 2 << 20,
        "{} bytes: too small for parts",
        photo.size
    );
    let received = async |node: &Node, from: &Node| {
        let record = peer(node, from.node_id()).await;
        record.map_or(0.0, |r| r.counts.received_bytes.round())
    };

    // Bob reshares Alice's photo, hosting it. Carol and Dave follow him,
    // and fetch it one after the other, so Dave can get it from Carol.
    let bob = start(dir.path(), "Bob", false).await;
    follow(&bob, &alice).await;
    let ClientResponse::Feed { items } = call(&bob, ClientRequest::Feed { limit: 1 }).await else {
        panic!("no feed");
    };
    let reshare = ClientRequest::Reshare {
        id: items[0].id,
        host: true,
    };
    call(&bob, reshare).await;
    let watcher = Peer::follower(&bob.addr().await, false).await;
    let mut copies = Vec::new();
    for name in ["Carol", "Dave"] {
        let node = start(dir.path(), name, true).await;
        follow(&node, &bob).await;
        prefetched(&node, &photo.blob).await;
        watcher.wait_for_host(photo.blob, node.node_id()).await;
        copies.push(node);
    }

    // Erin's node doesn't fetch ahead of time. When she opens the post, it
    // gets the photo from both at once. Bob's node names Alice's too, but
    // the author's node is the one to spare: it isn't asked.
    let home = dir.path().join("erin");
    let mut config = Config::local_test("Erin");
    config.sync.prefetch = false;
    Node::init(&home, &config).unwrap();
    let erin = Node::spawn_sim(&home, SimSettings::default())
        .await
        .unwrap();
    follow(&erin, &bob).await;
    let ClientResponse::Feed { items } = call(&erin, ClientRequest::Feed { limit: 1 }).await else {
        panic!("no feed");
    };
    let open = ClientRequest::Fetch {
        id: items[0].id,
        out_dir: None,
    };
    call(&erin, open).await;
    for copy in &copies {
        let got = received(&erin, copy).await;
        assert!(got >= 1_000_000.0, "{got} bytes from one copy");
    }
    assert_eq!(received(&erin, &alice).await, 0.0);
    assert!(received(&erin, &bob).await < photo.size as f64);

    // So does Frank's, fetching it ahead of time.
    let frank = start(dir.path(), "Frank", true).await;
    follow(&frank, &bob).await;
    prefetched(&frank, &photo.blob).await;
    for copy in &copies {
        let got = received(&frank, copy).await;
        assert!(got >= 1_000_000.0, "{got} bytes from one copy");
    }
    assert_eq!(received(&frank, &alice).await, 0.0);

    for node in copies.into_iter().chain([alice, bob, erin, frank]) {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn media_opened_before_it_was_prefetched_comes_from_a_follower_with_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let alice = start(dir.path(), "Alice", false).await;
    let photo = post_photo(&alice, dir.path(), false).await;
    let bob = start(dir.path(), "Bob", true).await;
    follow(&bob, &alice).await;
    prefetched(&bob, &photo.blob).await;
    let follower = Peer::follower(&alice.addr().await, false).await;
    follower.wait_for_host(photo.blob, bob.node_id()).await;
    let received = async |node: &Node, from: &Node| {
        let record = peer(node, from.node_id()).await;
        record.map_or(0.0, |r| r.counts.received_bytes.round())
    };

    // Carol's node doesn't fetch ahead of time. When she opens the post,
    // it asks Alice's node who has a copy, and gets it from Bob.
    let home = dir.path().join("carol");
    let mut config = Config::local_test("Carol");
    config.sync.prefetch = false;
    Node::init(&home, &config).unwrap();
    let carol = Node::spawn_sim(&home, SimSettings::default())
        .await
        .unwrap();
    follow(&carol, &alice).await;
    let ClientResponse::Feed { items } = call(&carol, ClientRequest::Feed { limit: 1 }).await
    else {
        panic!("no feed");
    };
    let open = ClientRequest::Fetch {
        id: items[0].id,
        out_dir: None,
    };
    call(&carol, open).await;
    assert_eq!(
        carol.blob_class(&photo.blob).unwrap(),
        Some(BlobClass::Cache)
    );
    assert!(received(&carol, &bob).await >= photo.size as f64);
    assert!(received(&carol, &alice).await < photo.size as f64);

    // Fetching ahead of time without sharing still goes to Alice's node.
    let dave = start(dir.path(), "Dave", false).await;
    follow(&dave, &alice).await;
    prefetched(&dave, &photo.blob).await;
    assert!(received(&dave, &alice).await >= photo.size as f64);
    assert!(received(&dave, &bob).await < photo.size as f64);

    for node in [alice, bob, carol, dave] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_in_the_swarm_spreads_out_large_fetches() {
    let dir = tempfile::tempdir().unwrap();
    let alice = start(dir.path(), "Alice", false).await;
    let photo = post_photo(&alice, dir.path(), false).await;

    // With an hour to spread over, the thumbnail comes at once and the
    // photo later. A sync doesn't wait for it.
    let hour = Duration::from_secs(60 * 60);
    let bob = start_spread(dir.path(), "Bob", true, hour).await;
    let started = Instant::now();
    follow(&bob, &alice).await;
    assert!(started.elapsed() < PROMPTLY, "{:?}", started.elapsed());
    let thumb = photo.thumbnail.as_ref().expect("a thumbnail");
    assert_eq!(
        bob.blob_class(&thumb.blob).unwrap(),
        Some(BlobClass::Prefetch)
    );
    // Long enough to fetch it, had it not waited.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(bob.blob_class(&photo.blob).unwrap(), None);

    // A node that doesn't share fetches it at once, as before.
    let carol = start_spread(dir.path(), "Carol", false, hour).await;
    follow(&carol, &alice).await;
    assert_eq!(
        carol.blob_class(&photo.blob).unwrap(),
        Some(BlobClass::Prefetch)
    );

    // So does one that shares, for a post reshared without hosting by a
    // node it follows, whose author's node it doesn't follow: there's no
    // node to ask who holds a copy.
    let ClientResponse::Feed { items } = call(&alice, ClientRequest::Feed { limit: 1 }).await
    else {
        panic!("no feed");
    };
    let reshare = |host| ClientRequest::Reshare {
        id: items[0].id,
        host,
    };
    call(&carol, reshare(false)).await;
    let dave = start_spread(dir.path(), "Dave", true, hour).await;
    follow(&dave, &carol).await;
    assert_eq!(
        dave.blob_class(&photo.blob).unwrap(),
        Some(BlobClass::Prefetch)
    );

    // Reshared with hosting, the resharer's node knows, so the fetch waits.
    let erin = start(dir.path(), "Erin", false).await;
    follow(&erin, &alice).await;
    call(&erin, reshare(true)).await;
    let frank = start_spread(dir.path(), "Frank", true, hour).await;
    follow(&frank, &erin).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(frank.blob_class(&photo.blob).unwrap(), None);
    // Dave already has it, so he tells Erin's node at once.
    follow(&dave, &erin).await;
    Peer::follower(&erin.addr().await, false)
        .await
        .wait_for_host(photo.blob, dave.node_id())
        .await;

    for node in [alice, bob, carol, dave, erin, frank] {
        node.shutdown().await.unwrap();
    }
}
