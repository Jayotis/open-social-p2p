//! Who vouched for a node's owner (ADR 0029). Alice reshares Kim's post, and
//! Alice's node tells Kim's, which keeps it as a record of who reshared. Once
//! the reshare has stood 10 minutes, Alice's node vouches for Kim: a signed
//! `Vouch`, valid 30 days and renewed while it stands. Once the post has 10
//! resharers, Kim's node credits the first 3 it heard of with finding it
//! early, and Alice's node holds her found-early vouch.
//!
//! Other resharers are peers made by hand, so a test can sign as any
//! identity. All nodes run in this process on loopback with relays and DNS
//! lookup off.

use std::{
    collections::HashSet,
    net::SocketAddr,
    path::Path,
    time::{Duration, Instant},
};

use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey,
    address_lookup::MemoryLookup,
    endpoint::{Connection, presets},
};
use osp_node::{Config, Node, SimSettings};
use osp_proto::{
    Announce, Note, ObjectId, Payload, Person, PublicKey, SOCIAL_ALPN, SignedObject, Vouch,
    VouchKind,
    connected::{self, Hop, How, SideFrom},
    framing::{read_frame, write_frame},
    rpc::{BlockTarget, ClientRequest, ClientResponse, ReplyInfo, SentStatus},
    social::{PlacedAt, ReplyState, SocialRequest, SocialResponse},
};

async fn start(root: &Path, name: &str) -> Node {
    start_with(root, name, false).await
}

/// Starts a node, with `vouchers` on or off (ADR 0029). It gathers its
/// owner's side only when asked: on its own, it would at a random moment
/// in its first 10 minutes, once within a test's first second.
async fn start_with(root: &Path, name: &str, vouchers: bool) -> Node {
    let home = root.join(name.to_lowercase());
    let mut config = Config::local_test(name);
    config.replies.vouchers = vouchers;
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        gather_side_daily: false,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn call(node: &Node, req: ClientRequest) -> ClientResponse {
    match node.handle(req).await {
        ClientResponse::Error { message } => panic!("request failed: {message}"),
        resp => resp,
    }
}

async fn follow(follower: &Node, followed: &Node) {
    let ClientResponse::Ticket { ticket } = call(followed, ClientRequest::Invite).await else {
        panic!("no ticket")
    };
    call(follower, ClientRequest::Follow { ticket }).await;
}

async fn post(node: &Node, text: &str) -> ObjectId {
    let req = ClientRequest::Post {
        content: text.into(),
        attachments: vec![],
        uploads: vec![],
        upload: None,
    };
    let ClientResponse::Posted { id } = call(node, req).await else {
        panic!("not posted")
    };
    id
}

/// Reshares `id`, and gives the reshare's ID.
async fn reshare(node: &Node, id: ObjectId) -> ObjectId {
    match call(node, ClientRequest::Reshare { id, host: false }).await {
        ClientResponse::Posted { id } => id,
        other => panic!("unexpected {other:?}"),
    }
}

/// How many resharers the author's node counts for its post.
async fn resharers(node: &Node, id: ObjectId) -> Option<u32> {
    match call(node, ClientRequest::Show { id }).await {
        ClientResponse::Item { item } => item.resharers,
        other => panic!("unexpected {other:?}"),
    }
}

/// Waits up to 20 seconds for `check` to hold.
async fn wait_for<F, Fut>(what: &str, mut check: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = Instant::now() + Duration::from_secs(20);
    while !check().await {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn profile_listing(identity: &SecretKey, nodes: Vec<EndpointId>) -> SignedObject {
    let person = Payload::Person(Person {
        actor: identity.public(),
        name: "Someone".into(),
        summary: None,
        discoverable: false,
        nodes,
        media_endpoints: vec![],
        published: osp_proto::now_rfc3339(),
        icon: None,
        attachment: Vec::new(),
    });
    SignedObject::sign(identity, &person).unwrap()
}

/// `identity`'s reshare of `author`'s `post`, claiming to be from `published`.
fn announce(
    identity: &SecretKey,
    post: ObjectId,
    author: PublicKey,
    published: &str,
) -> SignedObject {
    let a = Payload::Announce(Announce {
        actor: identity.public(),
        object: post,
        object_actor: author,
        published: published.into(),
        hosting: false,
    });
    SignedObject::sign(identity, &a).unwrap()
}

const MINUTE_MS: i64 = 60 * 1000;
const DAY_MS: i64 = 24 * 60 * MINUTE_MS;

fn now_ms() -> i64 {
    osp_proto::parse_rfc3339_ms(&osp_proto::now_rfc3339()).unwrap()
}

/// `voucher`'s vouch of `kind` for `of`, valid until `until`.
fn vouch_of(voucher: &SecretKey, of: PublicKey, kind: VouchKind, until: i64) -> SignedObject {
    let v = Payload::Vouch(Vouch {
        actor: voucher.public(),
        subject: of,
        kind,
        valid_until: osp_proto::rfc3339_from_ms(until as u64),
        published: osp_proto::now_rfc3339(),
    });
    SignedObject::sign(voucher, &v).unwrap()
}

/// A node made by hand, connected to another. Holds its endpoint, since
/// dropping that closes the connection.
struct Peer {
    endpoint: Endpoint,
    conn: Connection,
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
        Self { endpoint, conn }
    }

    async fn ask(&self, req: &SocialRequest) -> SocialResponse {
        let (mut send, mut recv) = self.conn.open_bi().await.unwrap();
        write_frame(&mut send, req).await.unwrap();
        send.finish().unwrap();
        read_frame(&mut recv).await.unwrap()
    }

    /// `identity`'s profile, listing this node.
    fn profile(&self, identity: &SecretKey) -> SignedObject {
        profile_listing(identity, vec![self.endpoint.id()])
    }

    /// Follows the node it's connected to.
    async fn subscribe(&self) {
        let req = SocialRequest::Subscribe {
            addr: self.endpoint.addr(),
            shares_prefetched: false,
            media: None,
            direct: None,
        };
        ok(self.ask(&req).await);
    }

    /// Sends `identity`'s reply to `post`, and gives it and the answer.
    async fn reply(
        &self,
        identity: &SecretKey,
        post: ObjectId,
        text: &str,
    ) -> (SignedObject, SocialResponse) {
        let note = Payload::Note(Note {
            actor: identity.public(),
            content: text.into(),
            published: osp_proto::now_rfc3339(),
            attachment: vec![],
            in_reply_to: Some(post),
        });
        let reply = SignedObject::sign(identity, &note).unwrap();
        let req = SocialRequest::SubmitReply {
            reply: reply.clone(),
            profile: self.profile(identity),
        };
        let resp = self.ask(&req).await;
        (reply, resp)
    }

    /// Shows who vouched for the replier of `reply`.
    async fn show(&self, reply: &SignedObject, side: Vec<SignedObject>) -> SocialResponse {
        let req = SocialRequest::ShowVouches {
            reply: reply.id(),
            side,
        };
        self.ask(&req).await
    }

    /// Sends `identity`'s vouch, with their profile listing this node.
    async fn vouched(&self, identity: &SecretKey, vouch: SignedObject) -> SocialResponse {
        let req = SocialRequest::Vouch {
            vouch,
            profile: self.profile(identity),
        };
        self.ask(&req).await
    }

    /// Tells of `identity`'s reshare of `author`'s `post`.
    async fn reshared(
        &self,
        identity: &SecretKey,
        post: ObjectId,
        author: PublicKey,
        published: &str,
    ) -> SocialResponse {
        let req = SocialRequest::Reshared {
            announce: announce(identity, post, author, published),
            profile: self.profile(identity),
        };
        self.ask(&req).await
    }
}

fn ok(resp: SocialResponse) {
    assert!(matches!(resp, SocialResponse::Ok), "unexpected {resp:?}");
}

fn refused(resp: SocialResponse) -> String {
    match resp {
        SocialResponse::Error { message } => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reshare_tells_its_authors_node_once_per_resharer() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start(dir.path(), "Kim").await;
    let alice = start(dir.path(), "Alice").await;
    let shared = post(&kim, "worth passing on").await;
    let other = post(&kim, "not reshared").await;
    assert_eq!(resharers(&kim, shared).await, Some(0));

    // Alice reshares it; her node tells Kim's.
    follow(&alice, &kim).await;
    call(&alice, ClientRequest::Sync).await;
    reshare(&alice, shared).await;
    wait_for("Kim's node to hear of Alice's reshare", || async {
        resharers(&kim, shared).await == Some(1)
    })
    .await;
    assert_eq!(resharers(&kim, other).await, Some(0));
    // Not Kim's post, not counted on Alice's node.
    assert_eq!(resharers(&alice, shared).await, None);

    // Bob tells of his twice: one vouch.
    let peer = Peer::new(&kim.addr().await).await;
    let bob = SecretKey::generate();
    let me = kim.identity();
    ok(peer
        .reshared(&bob, shared, me, &osp_proto::now_rfc3339())
        .await);
    ok(peer
        .reshared(&bob, shared, me, &osp_proto::now_rfc3339())
        .await);
    assert_eq!(resharers(&kim, shared).await, Some(2));

    // What doesn't check out is refused.
    let message = refused(
        peer.reshared(&bob, ObjectId::of(b"nothing"), me, "2026-01-01T00:00:00Z")
            .await,
    );
    assert!(
        message.contains("isn't one of this node's posts"),
        "{message}"
    );
    let message = refused(
        peer.reshared(&bob, shared, bob.public(), "2026-01-01T00:00:00Z")
            .await,
    );
    assert!(message.contains("isn't of this node's posts"), "{message}");
    let carol = SecretKey::generate();
    let req = SocialRequest::Reshared {
        announce: announce(&carol, shared, me, &osp_proto::now_rfc3339()),
        profile: profile_listing(&carol, vec![SecretKey::generate().public()]),
    };
    let message = refused(peer.ask(&req).await);
    assert!(message.contains("doesn't list your node"), "{message}");
    let req = SocialRequest::Reshared {
        announce: announce(&carol, shared, me, &osp_proto::now_rfc3339()),
        profile: peer.profile(&bob),
    };
    let message = refused(peer.ask(&req).await);
    assert!(message.contains("isn't the sender's owner's"), "{message}");
    assert_eq!(resharers(&kim, shared).await, Some(2));

    // A deleted post takes no more.
    call(&kim, ClientRequest::Delete { id: shared }).await;
    let message = refused(
        peer.reshared(&bob, shared, me, &osp_proto::now_rfc3339())
            .await,
    );
    assert!(
        message.contains("isn't one of this node's posts"),
        "{message}"
    );

    for node in [kim, alice] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_three_heard_of_are_credited_once_ten_reshare() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start(dir.path(), "Kim").await;
    let alice = start(dir.path(), "Alice").await;
    let took_off = post(&kim, "this one takes off").await;
    follow(&alice, &kim).await;
    // So Kim's node can reach Alice's.
    follow(&kim, &alice).await;
    call(&alice, ClientRequest::Sync).await;

    // Alice is heard of first.
    reshare(&alice, took_off).await;
    wait_for("Kim's node to hear of Alice's reshare", || async {
        resharers(&kim, took_off).await == Some(1)
    })
    .await;

    // Eight more, each claiming to have reshared it a year ago: the order is
    // the one Kim's node heard them in.
    let peer = Peer::new(&kim.addr().await).await;
    let me = kim.identity();
    let others: Vec<SecretKey> = (0..9).map(|_| SecretKey::generate()).collect();
    for other in &others[..8] {
        ok(peer
            .reshared(other, took_off, me, "2025-11-13T00:00:00Z")
            .await);
    }
    assert_eq!(resharers(&kim, took_off).await, Some(9));
    assert!(kim.credited_finders(&took_off).unwrap().is_empty());

    // The tenth: Alice and the next two are credited.
    ok(peer
        .reshared(&others[8], took_off, me, "2025-11-13T00:00:00Z")
        .await);
    assert_eq!(
        kim.credited_finders(&took_off).unwrap(),
        [alice.identity(), others[0].public(), others[1].public()]
    );
    // A credit needs no wait: Kim's node signs her vouch at once.
    wait_for("Alice's node to hold her credit", || async {
        alice.found_early_credits().unwrap() == [kim.identity()]
    })
    .await;

    // Credited once only.
    ok(peer
        .reshared(
            &SecretKey::generate(),
            took_off,
            me,
            &osp_proto::now_rfc3339(),
        )
        .await);
    assert_eq!(kim.credited_finders(&took_off).unwrap().len(), 3);

    // Kim's node renews it, until Kim blocks Alice. Nothing is sent then.
    let alices = |given: Vec<(PublicKey, VouchKind, i64, i64)>| {
        given
            .into_iter()
            .find(|g| g.0 == alice.identity() && g.1 == VouchKind::FoundEarly)
            .map(|g| g.2)
    };
    // Signed only: the other two finders' nodes are made by hand and
    // don't answer.
    let first = alices(kim.given_vouches().unwrap()).unwrap();
    kim.sign_vouches_at(now_ms() + 21 * DAY_MS).unwrap();
    let renewed = alices(kim.given_vouches().unwrap()).unwrap();
    assert!(renewed > first + 20 * DAY_MS);
    let block = ClientRequest::Block {
        target: BlockTarget::Account {
            actor: alice.identity(),
        },
    };
    call(&kim, block).await;
    kim.sign_vouches_at(now_ms() + 42 * DAY_MS).unwrap();
    assert_eq!(alices(kim.given_vouches().unwrap()), Some(renewed));

    for node in [kim, alice] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn vouches_that_dont_check_out_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let alice = start(dir.path(), "Alice").await;
    let peer = Peer::new(&alice.addr().await).await;
    let me = alice.identity();
    let dan = SecretKey::generate();
    let now = now_ms();

    // For someone else.
    let other = vouch_of(&dan, dan.public(), VouchKind::Reshare, now + DAY_MS);
    let message = refused(peer.vouched(&dan, other).await);
    assert!(message.contains("themselves"), "{message}");
    let other = vouch_of(
        &dan,
        SecretKey::generate().public(),
        VouchKind::Reshare,
        now + DAY_MS,
    );
    let message = refused(peer.vouched(&dan, other).await);
    assert!(message.contains("isn't for this node's owner"), "{message}");
    // Ran out, or valid longer than a vouch may be.
    let ran_out = vouch_of(&dan, me, VouchKind::Reshare, now - 1);
    let message = refused(peer.vouched(&dan, ran_out).await);
    assert!(message.contains("ran out"), "{message}");
    let too_long = vouch_of(&dan, me, VouchKind::FoundEarly, now + 40 * DAY_MS);
    let message = refused(peer.vouched(&dan, too_long).await);
    assert!(message.contains("30 days at most"), "{message}");
    // A reshare is no vouch.
    let bare = announce(&dan, ObjectId::of(b"a post"), me, &osp_proto::now_rfc3339());
    let message = refused(peer.vouched(&dan, bare).await);
    assert!(message.contains("isn't a vouch"), "{message}");
    // From a node the voucher's profile doesn't list.
    let req = SocialRequest::Vouch {
        vouch: vouch(&dan, me),
        profile: profile_listing(&dan, vec![SecretKey::generate().public()]),
    };
    let message = refused(peer.ask(&req).await);
    assert!(message.contains("doesn't list your node"), "{message}");
    assert!(alice.held_reshare_vouches().unwrap().is_empty());

    // A good one is held; an older one sent after it changes nothing.
    ok(peer.vouched(&dan, vouch(&dan, me)).await);
    ok(peer
        .vouched(&dan, vouch_of(&dan, me, VouchKind::Reshare, now + DAY_MS))
        .await);
    assert_eq!(alice.held_reshare_vouches().unwrap(), [dan.public()]);
    assert!(alice.found_early_credits().unwrap().is_empty());

    alice.shutdown().await.unwrap();
}

/// Has each of `nodes` vouch for `subject` for the reshares it made, as it
/// does once they've stood 10 minutes, and waits for `subject`'s node to
/// hold them.
async fn vouch_for_their_reshares(subject: &Node, nodes: &[&Node]) {
    let later = now_ms() + 11 * MINUTE_MS;
    for node in nodes {
        node.vouch_now(later).await.unwrap();
        holds_from(subject, node.identity()).await;
    }
}

/// Waits for `subject`'s node to hold a vouch for resharing from `voucher`.
async fn holds_from(subject: &Node, voucher: PublicKey) {
    wait_for("the subject's node to hold the vouch", || async {
        subject.held_reshare_vouches().unwrap().contains(&voucher)
    })
    .await;
}

/// Bob's vouches for resharing: each person, and when it runs out.
fn reshare_vouches(bob: &Node) -> Vec<(PublicKey, i64)> {
    bob.given_vouches()
        .unwrap()
        .into_iter()
        .filter(|g| g.1 == VouchKind::Reshare)
        .map(|g| (g.0, g.2))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reshare_vouches_once_it_has_stood_ten_minutes() {
    let dir = tempfile::tempdir().unwrap();
    let jimmy = start(dir.path(), "Jimmy").await;
    let carol = start(dir.path(), "Carol").await;
    let bob = start(dir.path(), "Bob").await;
    let jimmys = post(&jimmy, "by Jimmy").await;
    let carols = post(&carol, "by Carol").await;
    follow(&bob, &jimmy).await;
    follow(&bob, &carol).await;
    call(&bob, ClientRequest::Sync).await;

    // Bob reshares both; Carol's he takes back at once.
    reshare(&bob, jimmys).await;
    let mine = reshare(&bob, carols).await;
    wait_for("both authors' nodes to hear of the reshares", || async {
        resharers(&jimmy, jimmys).await == Some(1) && resharers(&carol, carols).await == Some(1)
    })
    .await;
    call(&bob, ClientRequest::Delete { id: mine }).await;

    // Not yet: the reshare is told at once, the vouch waits.
    assert_eq!(bob.vouch_now(now_ms()).await.unwrap(), 0);
    assert!(jimmy.held_reshare_vouches().unwrap().is_empty());

    // Ten minutes on: Jimmy's vouch, and none for Carol.
    let at = now_ms() + 11 * MINUTE_MS;
    assert_eq!(bob.vouch_now(at).await.unwrap(), 1);
    holds_from(&jimmy, bob.identity()).await;
    assert!(carol.held_reshare_vouches().unwrap().is_empty());
    assert_eq!(
        reshare_vouches(&bob),
        [(jimmy.identity(), at + 30 * DAY_MS)]
    );

    for node in [jimmy, carol, bob] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_vouch_is_renewed_while_it_stands_and_runs_out_once_it_doesnt() {
    let dir = tempfile::tempdir().unwrap();
    let jimmy = start(dir.path(), "Jimmy").await;
    let bob = start(dir.path(), "Bob").await;
    let jimmys = post(&jimmy, "by Jimmy").await;
    follow(&bob, &jimmy).await;
    call(&bob, ClientRequest::Sync).await;
    let mine = reshare(&bob, jimmys).await;
    let t0 = now_ms() + 11 * MINUTE_MS;
    bob.vouch_now(t0).await.unwrap();
    holds_from(&jimmy, bob.identity()).await;

    // Renewed between days 17 and 20: with the node off up to 10 days, it
    // still comes before day 30.
    let (_, _, until, renew) = bob.given_vouches().unwrap()[0];
    assert_eq!(until, t0 + 30 * DAY_MS);
    assert!(
        (t0 + 17 * DAY_MS..=t0 + 20 * DAY_MS).contains(&renew),
        "{renew}"
    );
    assert!(renew + 10 * DAY_MS < until);
    bob.vouch_now(t0 + 15 * DAY_MS).await.unwrap();
    assert_eq!(reshare_vouches(&bob), [(jimmy.identity(), until)]);

    // Unfollowing Jimmy isn't distrust: still renewed.
    call(
        &bob,
        ClientRequest::Unfollow {
            actor: jimmy.identity(),
        },
    )
    .await;
    let t1 = t0 + 21 * DAY_MS;
    bob.vouch_now(t1).await.unwrap();
    assert_eq!(
        reshare_vouches(&bob),
        [(jimmy.identity(), t1 + 30 * DAY_MS)]
    );

    // Deleted: kept until it runs out, not renewed, then forgotten.
    call(&bob, ClientRequest::Delete { id: mine }).await;
    bob.vouch_now(t1 + 21 * DAY_MS).await.unwrap();
    assert_eq!(
        reshare_vouches(&bob),
        [(jimmy.identity(), t1 + 30 * DAY_MS)]
    );
    bob.vouch_now(t1 + 30 * DAY_MS).await.unwrap();
    assert!(reshare_vouches(&bob).is_empty());

    for node in [jimmy, bob] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn blocking_stops_renewal_and_a_reshare_past_ninety_days_does_too() {
    let dir = tempfile::tempdir().unwrap();
    let jimmy = start(dir.path(), "Jimmy").await;
    let carol = start(dir.path(), "Carol").await;
    let bob = start(dir.path(), "Bob").await;
    let jimmys = post(&jimmy, "by Jimmy").await;
    let carols = post(&carol, "by Carol").await;
    follow(&bob, &jimmy).await;
    follow(&bob, &carol).await;
    call(&bob, ClientRequest::Sync).await;
    reshare(&bob, jimmys).await;
    reshare(&bob, carols).await;
    let t0 = now_ms() + 11 * MINUTE_MS;
    bob.vouch_now(t0).await.unwrap();
    holds_from(&jimmy, bob.identity()).await;
    holds_from(&carol, bob.identity()).await;

    // Bob blocks Jimmy: his vouch isn't renewed; Carol's is.
    let block = ClientRequest::Block {
        target: BlockTarget::Account {
            actor: jimmy.identity(),
        },
    };
    call(&bob, block).await;
    let t1 = t0 + 21 * DAY_MS;
    bob.vouch_now(t1).await.unwrap();
    let mut given = reshare_vouches(&bob);
    given.sort_by_key(|g| g.1);
    assert_eq!(
        given,
        [
            (jimmy.identity(), t0 + 30 * DAY_MS),
            (carol.identity(), t1 + 30 * DAY_MS)
        ]
    );

    // A reshare from more than 90 days ago renews nothing.
    bob.vouch_now(t0 + 91 * DAY_MS).await.unwrap();
    assert!(reshare_vouches(&bob).is_empty());

    for node in [jimmy, carol, bob] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_new_resharers_stops_at_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start(dir.path(), "Kim").await;
    let shared = post(&kim, "flooded").await;
    let peer = Peer::new(&kim.addr().await).await;
    let me = kim.identity();
    let now = osp_proto::now_rfc3339();
    let first = SecretKey::generate();
    ok(peer.reshared(&first, shared, me, &now).await);
    for _ in 1..200 {
        ok(peer
            .reshared(&SecretKey::generate(), shared, me, &now)
            .await);
    }
    let message = refused(
        peer.reshared(&SecretKey::generate(), shared, me, &now)
            .await,
    );
    assert!(
        message.contains("no more new resharers this hour"),
        "{message}"
    );
    // Someone known before isn't new.
    ok(peer.reshared(&first, shared, me, &now).await);
    assert_eq!(resharers(&kim, shared).await, Some(200));

    kim.shutdown().await.unwrap();
}

/// The vouchers in an answer to `WhoVouched`, checking each comes with its
/// voucher's profile.
fn vouchers(resp: SocialResponse) -> Vec<PublicKey> {
    let SocialResponse::Vouches { vouches } = resp else {
        panic!("unexpected {resp:?}")
    };
    vouches
        .iter()
        .map(|carried| {
            let voucher = carried.vouch.signer();
            assert_eq!(carried.profile.signer(), voucher);
            voucher
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn who_vouched_is_answered_newest_first_one_per_voucher() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start(dir.path(), "Kim").await;
    let first = post(&kim, "first").await;
    let second = post(&kim, "second").await;
    let peer = Peer::new(&kim.addr().await).await;
    let me = kim.identity();
    let now = osp_proto::now_rfc3339();
    let resharers: Vec<SecretKey> = (0..40).map(|_| SecretKey::generate()).collect();
    for resharer in &resharers {
        ok(peer.vouched(resharer, vouch(resharer, me)).await);
        // Heard of one after another, so the order is plain.
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    // The first resharer credits Kim too: newest, but once.
    let credit = vouch_of(&resharers[0], me, VouchKind::FoundEarly, now_ms() + DAY_MS);
    ok(peer.vouched(&resharers[0], credit).await);
    // A reshare, and a vouch that ran out, aren't answered.
    ok(peer.reshared(&resharers[1], first, me, &now).await);
    ok(peer.reshared(&resharers[1], second, me, &now).await);

    let answered = vouchers(peer.ask(&SocialRequest::WhoVouched).await);
    let mut expected = vec![resharers[0].public()];
    expected.extend(resharers[9..].iter().rev().map(|k| k.public()));
    assert_eq!(answered, expected);

    // Ten questions an hour from one node.
    for _ in 1..10 {
        vouchers(peer.ask(&SocialRequest::WhoVouched).await);
    }
    let message = refused(peer.ask(&SocialRequest::WhoVouched).await);
    assert!(message.contains("no more of your questions"), "{message}");

    kim.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_gathers_its_owners_side_three_steps_back() {
    let dir = tempfile::tempdir().unwrap();
    let jimmy = start(dir.path(), "Jimmy").await;
    let bob = start(dir.path(), "Bob").await;
    let carol = start(dir.path(), "Carol").await;

    // Nobody vouched for Jimmy yet: nothing to gather, nobody asked.
    let gathered = jimmy.gather_side_now().await.unwrap();
    assert_eq!((gathered.side, gathered.asked), (0, 0));

    // Bob reshares Jimmy's post; Carol reshares Bob's.
    let jimmys = post(&jimmy, "by Jimmy").await;
    follow(&bob, &jimmy).await;
    call(&bob, ClientRequest::Sync).await;
    reshare(&bob, jimmys).await;
    let bobs = post(&bob, "by Bob").await;
    follow(&carol, &bob).await;
    call(&carol, ClientRequest::Sync).await;
    reshare(&carol, bobs).await;
    wait_for(
        "Jimmy's and Bob's nodes to hear of the reshares",
        || async {
            resharers(&jimmy, jimmys).await == Some(1) && resharers(&bob, bobs).await == Some(1)
        },
    )
    .await;

    // Their reshares vouch once they've stood 10 minutes.
    let later = now_ms() + 11 * MINUTE_MS;
    bob.vouch_now(later).await.unwrap();
    carol.vouch_now(later).await.unwrap();
    holds_from(&jimmy, bob.identity()).await;
    holds_from(&bob, carol.identity()).await;

    // Dan, on a node made by hand, vouches for Carol.
    let peer = Peer::new(&carol.addr().await).await;
    let dan = SecretKey::generate();
    ok(peer.vouched(&dan, vouch(&dan, carol.identity())).await);

    // So Jimmy's node can reach Bob's and Carol's, with DNS lookup off.
    follow(&jimmy, &bob).await;
    follow(&jimmy, &carol).await;

    let gathered = jimmy.gather_side_now().await.unwrap();
    assert_eq!(
        jimmy.side().unwrap(),
        [
            (bob.identity(), 1),
            (carol.identity(), 2),
            (dan.public(), 3)
        ]
    );
    // Bob's node and Carol's: Dan's, 3 steps back, isn't asked.
    assert_eq!((gathered.side, gathered.asked), (3, 2));

    for node in [jimmy, bob, carol] {
        node.shutdown().await.unwrap();
    }
}

/// What `osp vouches` shows: who vouched, the side, when it was gathered, and
/// whether a gathering is under way.
async fn vouches(
    node: &Node,
    gather: bool,
) -> (
    Vec<osp_proto::rpc::VoucherInfo>,
    Vec<osp_proto::rpc::SideInfo>,
    Option<u64>,
    bool,
) {
    match call(node, ClientRequest::Vouches { gather }).await {
        ClientResponse::Vouches {
            vouchers,
            side,
            gathered_secs_ago,
            gathering,
        } => (vouchers, side, gathered_secs_ago, gathering),
        other => panic!("unexpected {other:?}"),
    }
}

/// Kim's owner sees who vouched for them, and gathers their side by asking
/// rather than waiting for its daily time.
#[tokio::test(flavor = "multi_thread")]
async fn the_owner_sees_who_vouched_and_gathers_their_side_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start(dir.path(), "Kim").await;
    let alice = start(dir.path(), "Alice").await;
    let (vouchers, side, gathered, gathering) = vouches(&kim, false).await;
    assert!(vouchers.is_empty() && side.is_empty());
    assert_eq!((gathered, gathering), (None, false));

    let shared = post(&kim, "worth passing on").await;
    follow(&alice, &kim).await;
    call(&alice, ClientRequest::Sync).await;
    reshare(&alice, shared).await;
    // Her name comes from her profile, which Kim's node gets apart from
    // the reshare: CI once saw the reshare first.
    wait_for(
        "Kim's node to hear of Alice's reshare and know her name",
        || async {
            resharers(&kim, shared).await == Some(1)
                && vouches(&kim, false)
                    .await
                    .0
                    .first()
                    .and_then(|v| v.name.clone())
                    .is_some()
        },
    )
    .await;
    let (vouchers, side, gathered, _) = vouches(&kim, false).await;
    assert_eq!(vouchers.len(), 1);
    let v = &vouchers[0];
    assert_eq!(v.actor, alice.identity());
    assert_eq!(v.name.as_deref(), Some("Alice"));
    assert_eq!((v.reshares, v.credits), (1, 0));
    // Not gathered: asking to see doesn't gather.
    assert!(side.is_empty());
    assert_eq!(gathered, None);
    // Her reshare vouches once it's stood 10 minutes.
    alice.vouch_now(now_ms() + 11 * MINUTE_MS).await.unwrap();
    holds_from(&kim, alice.identity()).await;

    let (_, _, _, gathering) = vouches(&kim, true).await;
    assert!(gathering);
    wait_for("Kim's side to be gathered", || async {
        let (_, side, gathered, gathering) = vouches(&kim, false).await;
        gathered.is_some()
            && !gathering
            && side
                .iter()
                .map(|s| (s.actor, s.step))
                .eq([(alice.identity(), 1)])
    })
    .await;

    for node in [kim, alice] {
        node.shutdown().await.unwrap();
    }
}

/// The answer to a reply: its state, and whether its side is asked for.
fn answered(resp: SocialResponse) -> (ReplyState, bool) {
    match resp {
        SocialResponse::Reply {
            state,
            show_vouches,
        } => (state, show_vouches),
        other => panic!("unexpected {other:?}"),
    }
}

async fn requests(node: &Node) -> Vec<ReplyInfo> {
    match call(node, ClientRequest::ReplyRequests).await {
        ClientResponse::ReplyRequests { requests } => requests,
        other => panic!("unexpected {other:?}"),
    }
}

/// `voucher`'s vouch for `of`, for resharing, valid 30 days.
fn vouch(voucher: &SecretKey, of: PublicKey) -> SignedObject {
    vouch_of(voucher, of, VouchKind::Reshare, now_ms() + 30 * DAY_MS)
}

/// Someone `kim`'s owner trusts, on a node made by hand that follows hers.
async fn trusted_follower(kim: &Node) -> (SecretKey, Peer) {
    let peer = Peer::new(&kim.addr().await).await;
    peer.subscribe().await;
    let who = SecretKey::generate();
    let req = SocialRequest::AskTrust {
        profile: peer.profile(&who),
        note: "a friend".into(),
    };
    ok(peer.ask(&req).await);
    let node = peer.endpoint.id();
    call(kim, ClientRequest::AnswerTrust { node, allow: true }).await;
    (who, peer)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_strangers_side_is_asked_for_and_each_vouch_checked() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start_with(dir.path(), "Kim", true).await;
    let open = post(&kim, "anyone may reply").await;
    let mut circle = Vec::new();
    for _ in 0..3 {
        circle.push(trusted_follower(&kim).await);
    }

    // Someone in Kim's circle is published without being asked.
    let (alice, alice_node) = &circle[0];
    let (_, resp) = alice_node.reply(alice, open, "from the circle").await;
    assert_eq!(answered(resp), (ReplyState::Published, false));

    // Jimmy, a stranger, waits, and is asked who vouched for him: again if
    // his node sends the reply again.
    let jimmy = SecretKey::generate();
    let jimmys_node = Peer::new(&kim.addr().await).await;
    let (first, resp) = jimmys_node.reply(&jimmy, open, "hello Kim").await;
    assert_eq!(answered(resp), (ReplyState::AwaitingApproval, true));
    let req = SocialRequest::SubmitReply {
        reply: first.clone(),
        profile: jimmys_node.profile(&jimmy),
    };
    assert_eq!(
        answered(jimmys_node.ask(&req).await),
        (ReplyState::AwaitingApproval, true)
    );

    // Another node can't show it for him.
    let other = Peer::new(&kim.addr().await).await;
    let message = refused(other.show(&first, vec![]).await);
    assert!(message.contains("from your node"), "{message}");

    // Two of Kim's circle vouched for him. A third vouch doesn't verify,
    // a fourth is for someone else, a fifth ran out, and a reshare is no
    // vouch: none of those counts.
    let mut tampered = serde_json::to_value(vouch(&circle[2].0, jimmy.public())).unwrap();
    tampered["signer"] = serde_json::to_value(circle[1].0.public()).unwrap();
    let side = vec![
        vouch(&circle[0].0, jimmy.public()),
        vouch(&circle[1].0, jimmy.public()),
        serde_json::from_value(tampered).unwrap(),
        vouch(&circle[2].0, SecretKey::generate().public()),
        vouch_of(
            &circle[2].0,
            jimmy.public(),
            VouchKind::Reshare,
            now_ms() - 1,
        ),
        announce(
            &circle[2].0,
            ObjectId::of(b"a post of his"),
            jimmy.public(),
            &osp_proto::now_rfc3339(),
        ),
    ];
    assert_eq!(
        answered(jimmys_node.show(&first, side).await),
        (ReplyState::AwaitingApproval, false)
    );
    // Shown once only.
    let message = refused(jimmys_node.show(&first, vec![]).await);
    assert!(message.contains("didn't ask"), "{message}");
    let waiting = requests(&kim).await;
    assert_eq!(waiting.len(), 1);
    assert_eq!(
        waiting[0].why.as_deref(),
        Some("2 steps away; 2 people in your circle's world vouched for them")
    );

    // Three of Kim's circle: published.
    let (second, resp) = jimmys_node.reply(&jimmy, open, "hello again").await;
    assert_eq!(answered(resp), (ReplyState::AwaitingApproval, true));
    let side = circle
        .iter()
        .map(|(who, _)| vouch(who, jimmy.public()))
        .collect();
    assert_eq!(
        answered(jimmys_node.show(&second, side).await),
        (ReplyState::Published, false)
    );

    kim.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn with_vouchers_off_no_side_is_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start(dir.path(), "Kim").await;
    let open = post(&kim, "anyone may reply").await;
    let alice = trusted_follower(&kim).await;
    let jimmy = SecretKey::generate();
    let jimmys_node = Peer::new(&kim.addr().await).await;
    let (reply, resp) = jimmys_node.reply(&jimmy, open, "hello Kim").await;
    assert_eq!(answered(resp), (ReplyState::AwaitingApproval, false));
    let side = vec![vouch(&alice.0, jimmy.public())];
    let message = refused(jimmys_node.show(&reply, side).await);
    assert!(message.contains("didn't ask"), "{message}");
    assert_eq!(
        requests(&kim).await[0].why.as_deref(),
        Some("you don't follow them")
    );

    kim.shutdown().await.unwrap();
}

/// Whom `peer` hears `identities` placed at, from the node it's connected to.
async fn placed(peer: &Peer, identities: &[PublicKey]) -> SocialResponse {
    let req = SocialRequest::PlaceWithin {
        identities: identities.to_vec(),
    };
    peer.ask(&req).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_places_for_its_followers_and_those_followed_within_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start(dir.path(), "Kim").await;
    let alice = start(dir.path(), "Alice").await;
    let bob = start(dir.path(), "Bob").await;
    // Kim follows Alice, who reshared Bob's post.
    let bobs = post(&bob, "by Bob").await;
    follow(&alice, &bob).await;
    call(&alice, ClientRequest::Sync).await;
    reshare(&alice, bobs).await;
    follow(&kim, &alice).await;
    call(&kim, ClientRequest::Sync).await;

    let asked = [
        kim.identity(),
        alice.identity(),
        bob.identity(),
        SecretKey::generate().public(),
    ];
    // A stranger isn't answered.
    let peer = Peer::new(&kim.addr().await).await;
    let message = refused(placed(&peer, &asked).await);
    assert!(message.contains("answers only the nodes"), "{message}");

    // A follower is, from what Kim's node holds, 60 times an hour.
    peer.subscribe().await;
    let SocialResponse::Placed { placed: answer } = placed(&peer, &asked).await else {
        panic!("not answered")
    };
    let at = |actor: PublicKey, steps: u8| PlacedAt { actor, steps };
    assert_eq!(
        answer,
        [
            at(kim.identity(), 0),
            at(alice.identity(), 1),
            at(bob.identity(), 2)
        ]
    );
    for _ in 1..60 {
        assert!(matches!(
            placed(&peer, &asked).await,
            SocialResponse::Placed { .. }
        ));
    }
    let message = refused(placed(&peer, &asked).await);
    assert!(message.contains("no more of your questions"), "{message}");

    for node in [kim, alice, bob] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_is_let_in_where_the_sides_meet_through_the_circle() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start_with(dir.path(), "Kim", true).await;
    let alice = start(dir.path(), "Alice").await;
    let bob = start(dir.path(), "Bob").await;
    let dan = start(dir.path(), "Dan").await;
    let jimmy = start(dir.path(), "Jimmy").await;

    // Kim follows Alice and Bob; Alice follows Dan. Syncing, Kim's node
    // subscribes to Alice's, which then answers its questions.
    follow(&kim, &alice).await;
    follow(&kim, &bob).await;
    follow(&alice, &dan).await;
    call(&kim, ClientRequest::Sync).await;

    // Alice, Bob and Dan reshare Jimmy's post, and Jimmy's node gathers
    // his side: those three, 1 step back.
    let jimmys = post(&jimmy, "by Jimmy").await;
    for node in [&alice, &bob, &dan] {
        follow(node, &jimmy).await;
        call(node, ClientRequest::Sync).await;
        reshare(node, jimmys).await;
        // So Jimmy's node can reach theirs, with DNS lookup off.
        follow(&jimmy, node).await;
    }
    wait_for("Jimmy's node to hear of the reshares", || async {
        resharers(&jimmy, jimmys).await == Some(3)
    })
    .await;
    vouch_for_their_reshares(&jimmy, &[&alice, &bob, &dan]).await;
    jimmy.gather_side_now().await.unwrap();
    assert_eq!(jimmy.side().unwrap().len(), 3);

    // Jimmy replies to Kim's post. Kim's node places Alice and Bob itself,
    // 2 steps from Kim through them: 2 meeting points of the 3 needed. Then
    // Alice's node places Dan, whom she follows: 3 steps. Published.
    let kims = post(&kim, "by Kim").await;
    follow(&jimmy, &kim).await;
    call(&jimmy, ClientRequest::Sync).await;
    let req = ClientRequest::Reply {
        post: kims,
        content: "hello Kim".into(),
    };
    let ClientResponse::ReplySent { reply } = call(&jimmy, req).await else {
        panic!("not sent")
    };
    assert_eq!(reply.status, SentStatus::Published, "{reply:?}");
    assert!(requests(&kim).await.is_empty());

    // How is Kim connected to Jimmy? The paths that let his reply in, kept
    // from it (ADR 0037): through Alice and Bob, whom she follows, and
    // through what Alice's node said of Dan, a gap. Nobody is asked.
    let asked_before = jimmy.who_vouched_askers().len();
    let ask = ClientRequest::HowConnected {
        actor: jimmy.identity(),
    };
    let ClientResponse::Connected { connection } = call(&kim, ask).await else {
        panic!("no connection")
    };
    assert_eq!(connection.side, SideFrom::Replied);
    let hop = |to: &Node, how| Hop {
        to: to.identity(),
        how,
    };
    let got: HashSet<connected::Path> = connection.paths.iter().cloned().collect();
    let want = HashSet::from([
        connected::Path {
            hops: vec![hop(&alice, How::Follows), hop(&jimmy, How::Reshared)],
        },
        connected::Path {
            hops: vec![hop(&bob, How::Follows), hop(&jimmy, How::Reshared)],
        },
        connected::Path {
            hops: vec![
                hop(&alice, How::Follows),
                hop(&dan, How::Gap { steps: 1 }),
                hop(&jimmy, How::Reshared),
            ],
        },
    ]);
    assert_eq!(got, want);
    assert_eq!(jimmy.who_vouched_askers().len(), asked_before);
    assert_eq!(kim.throwaways_made(), 0);

    for node in [kim, alice, bob, dan, jimmy] {
        node.shutdown().await.unwrap();
    }
}

/// Someone `kim`'s owner trusts, whose node takes her node's questions and
/// never answers: as a node over Tor can, for longer than the circle is
/// given. Keep it alive for the test.
async fn silent_trusted_follower(kim: &Node) -> (Peer, n0_future::task::JoinHandle<()>) {
    let lookup = MemoryLookup::new();
    lookup.add_endpoint_info(kim.addr().await);
    let endpoint = Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::generate())
        .address_lookup(lookup)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0".parse::<SocketAddr>().unwrap())
        .unwrap()
        .alpns(vec![SOCIAL_ALPN.to_vec()])
        .bind()
        .await
        .unwrap();
    // Takes connections and the streams on them, and answers none.
    let hold = |conn: Connection| async move {
        let mut streams = Vec::new();
        while let Ok(stream) = conn.accept_bi().await {
            streams.push(stream);
        }
    };
    let conn = endpoint
        .connect(kim.addr().await, SOCIAL_ALPN)
        .await
        .unwrap();
    let silent = {
        let endpoint = endpoint.clone();
        let conn = conn.clone();
        n0_future::task::spawn(async move {
            let on_ours = n0_future::task::spawn(hold(conn));
            while let Some(incoming) = endpoint.accept().await {
                if let Ok(conn) = incoming.await {
                    n0_future::task::spawn(hold(conn));
                }
            }
            on_ours.abort();
        })
    };
    let peer = Peer { endpoint, conn };
    peer.subscribe().await;
    let who = SecretKey::generate();
    let req = SocialRequest::AskTrust {
        profile: peer.profile(&who),
        note: "a friend".into(),
    };
    ok(peer.ask(&req).await);
    let node = peer.endpoint.id();
    call(kim, ClientRequest::AnswerTrust { node, allow: true }).await;
    (peer, silent)
}

/// As `a_reply_is_let_in_where_the_sides_meet_through_the_circle`, with one
/// more in Kim's circle whose node never answers. Alice's answer still counts.
#[tokio::test(flavor = "multi_thread")]
async fn a_circle_node_that_never_answers_loses_nobody_elses_answer() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("osp_node::admission=debug,osp_node::replying=debug,warn")
        .with_test_writer()
        .try_init();
    let dir = tempfile::tempdir().unwrap();
    let kim = start_with(dir.path(), "Kim", true).await;
    let alice = start(dir.path(), "Alice").await;
    let bob = start(dir.path(), "Bob").await;
    let dan = start(dir.path(), "Dan").await;
    let jimmy = start(dir.path(), "Jimmy").await;

    follow(&kim, &alice).await;
    follow(&kim, &bob).await;
    follow(&alice, &dan).await;
    call(&kim, ClientRequest::Sync).await;
    // Trusted followers are asked first.
    let (_silent, _held) = silent_trusted_follower(&kim).await;

    let jimmys = post(&jimmy, "by Jimmy").await;
    for node in [&alice, &bob, &dan] {
        follow(node, &jimmy).await;
        call(node, ClientRequest::Sync).await;
        reshare(node, jimmys).await;
        follow(&jimmy, node).await;
    }
    wait_for("Jimmy's node to hear of the reshares", || async {
        resharers(&jimmy, jimmys).await == Some(3)
    })
    .await;
    vouch_for_their_reshares(&jimmy, &[&alice, &bob, &dan]).await;
    jimmy.gather_side_now().await.unwrap();
    assert_eq!(jimmy.side().unwrap().len(), 3);

    let kims = post(&kim, "by Kim").await;
    follow(&jimmy, &kim).await;
    call(&jimmy, ClientRequest::Sync).await;
    let req = ClientRequest::Reply {
        post: kims,
        content: "hello Kim".into(),
    };
    let ClientResponse::ReplySent { reply } = call(&jimmy, req).await else {
        panic!("not sent")
    };
    assert_eq!(reply.status, SentStatus::Published, "{reply:?}");

    for node in [kim, alice, bob, dan, jimmy] {
        node.shutdown().await.unwrap();
    }
}

/// The case that showed Kim's node mustn't count as a place of its own. Kim
/// follows Alice; Alice follows X and reshared X's post, and trusts four
/// people. Jimmy's side holds X and those four, 2 steps back from him, each
/// through a different person who vouched for him. Kim's
/// node places X through Alice's reshare, and Alice's node places all five:
/// five meeting points at 4 steps, every one through Alice. That stays a
/// request. Once Dave, also followed by Kim, follows X, Dave's node places X
/// too: a second root, and the next reply is published.
#[tokio::test(flavor = "multi_thread")]
async fn four_steps_through_alice_alone_waits_and_a_second_root_lets_it_in() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start_with(dir.path(), "Kim", true).await;
    let alice = start(dir.path(), "Alice").await;
    let dave = start(dir.path(), "Dave").await;
    let x = start(dir.path(), "X").await;

    let xs = post(&x, "by X").await;
    follow(&alice, &x).await;
    call(&alice, ClientRequest::Sync).await;
    reshare(&alice, xs).await;
    let mut trusted = Vec::new();
    for _ in 0..4 {
        trusted.push(trusted_follower(&alice).await.0);
    }
    follow(&kim, &alice).await;
    follow(&kim, &dave).await;
    call(&kim, ClientRequest::Sync).await;

    // Jimmy's side: five people vouched for him; X vouched for the first,
    // and each of Alice's four for one of the others.
    let jimmy = SecretKey::generate();
    let between: Vec<SecretKey> = (0..5).map(|_| SecretKey::generate()).collect();
    let mut side: Vec<SignedObject> = between.iter().map(|s| vouch(s, jimmy.public())).collect();
    side.push(x.sign_vouch_for(between[0].public()).unwrap());
    side.extend(
        trusted
            .iter()
            .zip(&between[1..])
            .map(|(t, s)| vouch(t, s.public())),
    );

    let open = post(&kim, "anyone may reply").await;
    let jimmys_node = Peer::new(&kim.addr().await).await;
    let (first, resp) = jimmys_node.reply(&jimmy, open, "hello Kim").await;
    assert_eq!(answered(resp), (ReplyState::AwaitingApproval, true));
    assert_eq!(
        answered(jimmys_node.show(&first, side.clone()).await),
        (ReplyState::AwaitingApproval, false)
    );
    assert_eq!(
        requests(&kim).await[0].why.as_deref(),
        Some("4 steps away; 5 people in your circle's world vouched for them")
    );

    // Dave follows X: Dave's node places X, through Dave.
    follow(&dave, &x).await;
    let (second, resp) = jimmys_node.reply(&jimmy, open, "hello again").await;
    assert_eq!(answered(resp), (ReplyState::AwaitingApproval, true));
    assert_eq!(
        answered(jimmys_node.show(&second, side).await),
        (ReplyState::Published, false)
    );

    for node in [kim, alice, dave, x] {
        node.shutdown().await.unwrap();
    }
}
