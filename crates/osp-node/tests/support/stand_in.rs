//! A stand-in for a community peer, for tests that need to say when a
//! peer answers (ADR 0047 §4.1: a pause stops a community's network work
//! at once).
//!
//! Bob's node has one peer in a community: the stand-in, an endpoint the
//! test runs. It notes every connection and every request that reaches it,
//! with the endpoint it came from, in the order they came. Requests for
//! records it passes on to Kim's node, which founded the community, and
//! gives Bob's node her answer. Kim's node never hears of Bob's. Everything
//! a node asks from its own media endpoint the stand-in answers itself: an
//! introduction is put off, and it names no peers, holds no files, has no
//! profiles.
//!
//! A test can also say what it does when asked for a community's founding
//! record alone (`Founding`): answer without it, send one that fails, say
//! it's busy, say nothing, or send its answer a byte at a time. That is
//! what a contact does to a node subscribing through it (ADR 0047, amended
//! 2026-12-22, part 3). Or it can have it end every connection with no
//! answer (`gone`): what a machine that's off comes to for a node that asks
//! it, with nothing to wait out.
//!
//! A test can have it hold a connection before its handshake, or hold the
//! answer to a request, until the test lets it go. While one is held Bob's
//! node waits for it, and a round does one thing at a time. So whatever
//! reaches the stand-in after the test's mark was begun after it.

#![allow(dead_code)]

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr,
    endpoint::{Connection, Incoming, presets},
};
use osp_node::{
    Config, Node, SimSettings,
    community::{Pulled, Received},
    community_checks::set_ask_wait,
    simnet::{self, Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, PublicKey, SecretKey,
    SignedObject,
    clock::now_ms,
    community::CommunityMedia,
    community::{
        COMMUNITY_ALPN, CommunityRequest, CommunityResponse, FixtureNote, IntroductionOutcome,
        Scope,
    },
    framing::{read_frame, write_frame},
    rpc::{ClientRequest, ClientResponse, ContactAnswer},
};
use tokio::sync::oneshot;

/// Longest a test waits for something that's sure to come.
pub const SURE: Duration = Duration::from_secs(60);

/// What reached the stand-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A connection, before its handshake.
    Connect,
    Ids,
    /// A `get` of the community's founding record alone: the check that
    /// the peer carries the community.
    Founding,
    /// Any other `get`.
    Get,
    Peers,
    Introduce,
    Have,
    Deliver,
    Worker,
    Profiles,
    Announce,
    /// Set by the test: what comes after it came after.
    Mark,
}

/// One thing that reached the stand-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub kind: Kind,
    /// The endpoint it came from. A connection's isn't known before its
    /// handshake.
    pub from: Option<EndpointId>,
    pub community: Option<CommunityId>,
    /// For a list of records, the scope listed.
    pub scope: Option<Scope>,
}

/// What the stand-in does when asked for a community's founding record
/// alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Founding {
    /// Passes the request on to the node behind it, as for any record.
    PassOn,
    /// Answers without the record: it isn't serving the community.
    Without,
    /// Sends the founding record with a signature that isn't its signer's.
    Bad,
    /// Closes the connection as a node with no place free does.
    Busy,
    /// Takes the connection and the request, and sends nothing.
    Silent,
    /// Sends the true answer a byte at a time, this long apart.
    Trickle(Duration),
}

type Matches = Box<dyn Fn(&Seen, &[Seen]) -> bool + Send>;

struct Hold {
    matches: Matches,
    reached: Option<oneshot::Sender<Seen>>,
    release: Option<oneshot::Receiver<()>>,
}

/// Something the stand-in holds until the test lets it go.
pub struct Held {
    reached: Option<oneshot::Receiver<Seen>>,
    release: oneshot::Sender<()>,
}

impl Held {
    /// Waits until it has reached the stand-in, which now holds it.
    pub async fn reached(&mut self) -> Seen {
        let reached = self.reached.take().expect("waited for once");
        tokio::time::timeout(SURE, reached)
            .await
            .expect("what was to be held never reached the stand-in")
            .expect("the stand-in stopped")
    }

    /// Lets it go: the connection is taken, or the request answered.
    pub fn release(self) {
        let _ = self.release.send(());
    }
}

struct State {
    endpoint: Endpoint,
    backing: EndpointId,
    seen: Mutex<Vec<Seen>>,
    holds: Mutex<Vec<Hold>>,
    introduced: Mutex<IntroductionOutcome>,
    founding: Mutex<Founding>,
    gone: AtomicBool,
}

/// The stand-in peer.
pub struct StandIn {
    state: Arc<State>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl StandIn {
    /// A stand-in on `net` that passes requests for records to `backing`,
    /// a node's media endpoint.
    pub async fn start(net: &SimNet, backing: EndpointId) -> StandIn {
        let key = SecretKey::generate();
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .add_custom_transport(net.link(Link::default()).transport(key.public()))
            .alpns(vec![COMMUNITY_ALPN.to_vec()])
            .secret_key(key)
            .bind()
            .await
            .unwrap();
        let state = Arc::new(State {
            endpoint: endpoint.clone(),
            backing,
            seen: Mutex::new(Vec::new()),
            holds: Mutex::new(Vec::new()),
            introduced: Mutex::new(IntroductionOutcome::Deferred),
            founding: Mutex::new(Founding::PassOn),
            gone: AtomicBool::new(false),
        });
        let accepting = state.clone();
        let task = tokio::spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                tokio::spawn(accepting.clone().connection(incoming));
            }
        });
        StandIn { state, task }
    }

    pub fn id(&self) -> EndpointId {
        self.state.endpoint.id()
    }

    /// What it answers an introduction with from now on.
    pub fn answer_introductions(&self, outcome: IntroductionOutcome) {
        *lock(&self.state.introduced) = outcome;
    }

    /// What it does from now on when asked for a founding record alone.
    pub fn answer_founding(&self, how: Founding) {
        *lock(&self.state.founding) = how;
    }

    /// Whether it ends every connection from now on without an answer. An
    /// ask of it then fails as one of a machine that's off does, and at
    /// once: a test with nodes that answer beside it needn't shorten what
    /// every ask is given (`set_network_wait`).
    pub fn gone(&self, gone: bool) {
        self.state.gone.store(gone, Ordering::Relaxed);
    }

    /// How many requests for a founding record alone have reached it.
    pub fn founding_asks(&self) -> usize {
        self.seen()
            .iter()
            .filter(|s| s.kind == Kind::Founding)
            .count()
    }

    /// Everything that has reached it, in order.
    pub fn seen(&self) -> Vec<Seen> {
        lock(&self.state.seen).clone()
    }

    /// Notes the test's mark.
    pub fn mark(&self) {
        lock(&self.state.seen).push(Seen {
            kind: Kind::Mark,
            from: None,
            community: None,
            scope: None,
        });
    }

    /// What reached it after the test's last mark, connections left out.
    pub fn after_mark(&self) -> Vec<Seen> {
        let seen = self.seen();
        let from = seen
            .iter()
            .rposition(|s| s.kind == Kind::Mark)
            .map_or(0, |at| at + 1);
        seen[from..]
            .iter()
            .filter(|s| s.kind != Kind::Connect)
            .copied()
            .collect()
    }

    /// Holds the next connection or request that `matches`, given it and
    /// everything that came before it.
    pub fn hold(&self, matches: impl Fn(&Seen, &[Seen]) -> bool + Send + 'static) -> Held {
        let (reached_tx, reached_rx) = oneshot::channel();
        let (release_tx, release_rx) = oneshot::channel();
        lock(&self.state.holds).push(Hold {
            matches: Box::new(matches),
            reached: Some(reached_tx),
            release: Some(release_rx),
        });
        Held {
            reached: Some(reached_rx),
            release: release_tx,
        }
    }

    /// Holds the next request of `kind`.
    pub fn hold_next(&self, kind: Kind) -> Held {
        self.hold(move |seen, _| seen.kind == kind)
    }
}

impl State {
    /// Notes `seen`, and waits if the test holds it.
    async fn note(&self, seen: Seen) {
        let release = {
            let mut log = lock(&self.seen);
            let mut holds = lock(&self.holds);
            let held = holds
                .iter_mut()
                .find(|h| h.release.is_some() && (h.matches)(&seen, &log));
            let release = held.and_then(|h| {
                if let Some(reached) = h.reached.take() {
                    let _ = reached.send(seen);
                }
                h.release.take()
            });
            log.push(seen);
            release
        };
        if let Some(release) = release {
            let _ = release.await;
        }
    }

    async fn connection(self: Arc<Self>, incoming: Incoming) {
        self.note(Seen {
            kind: Kind::Connect,
            from: None,
            community: None,
            scope: None,
        })
        .await;
        let Ok(accepting) = incoming.accept() else {
            return;
        };
        let Ok(conn) = accepting.await else {
            return;
        };
        let from = conn.remote_id();
        while let Ok((mut send, mut recv)) = conn.accept_bi().await {
            if self.gone.load(Ordering::Relaxed) {
                conn.close(0u32.into(), b"gone");
                return;
            }
            let Ok(req) = read_frame::<_, CommunityRequest>(&mut recv).await else {
                break;
            };
            let (mut kind, community) = kind_of(&req);
            if matches!(&req, CommunityRequest::Get { ids, .. } if *ids == [community.founding()]) {
                kind = Kind::Founding;
            }
            let scope = match &req {
                CommunityRequest::Ids { scope, .. } => Some(*scope),
                _ => None,
            };
            self.note(Seen {
                kind,
                from: Some(from),
                community: Some(community),
                scope,
            })
            .await;
            let founding = match kind {
                Kind::Founding => *lock(&self.founding),
                _ => Founding::PassOn,
            };
            let answer = match founding {
                Founding::PassOn => self.answer(req).await,
                Founding::Without => CommunityResponse::Records {
                    records: Vec::new(),
                    beside: Vec::new(),
                },
                Founding::Bad => badly_signed(self.answer(req).await),
                Founding::Busy => {
                    conn.close(BUSY.into(), b"busy");
                    return;
                }
                Founding::Silent => {
                    conn.closed().await;
                    return;
                }
                Founding::Trickle(apart) => {
                    let answer = serde_json::to_vec(&self.answer(req).await).unwrap();
                    let mut frame = (answer.len() as u32).to_be_bytes().to_vec();
                    frame.extend(answer);
                    for byte in frame {
                        if send.write_all(&[byte]).await.is_err() {
                            return;
                        }
                        tokio::time::sleep(apart).await;
                    }
                    let _ = send.finish();
                    continue;
                }
            };
            let _ = write_frame(&mut send, &answer).await;
            let _ = send.finish();
        }
    }

    async fn answer(&self, req: CommunityRequest) -> CommunityResponse {
        match req {
            CommunityRequest::Ids { .. }
            | CommunityRequest::Get { .. }
            | CommunityRequest::Path { .. }
            | CommunityRequest::Thread { .. } => {
                self.pass_on(&req)
                    .await
                    .unwrap_or_else(|| CommunityResponse::Error {
                        message: "the node behind the stand-in didn't answer".into(),
                    })
            }
            CommunityRequest::Introduce { .. } => CommunityResponse::Introduced {
                outcome: Some(*lock(&self.introduced)),
            },
            CommunityRequest::Peers { .. } => CommunityResponse::Peers { peers: Vec::new() },
            CommunityRequest::Have { .. } => CommunityResponse::Have { blobs: Vec::new() },
            CommunityRequest::Profiles { .. } => CommunityResponse::Profiles {
                profiles: Vec::new(),
            },
            CommunityRequest::Announce { .. } => CommunityResponse::Announced,
            CommunityRequest::Deliver { .. } | CommunityRequest::Worker { .. } => {
                CommunityResponse::Error {
                    message: "not asked for here".into(),
                }
            }
        }
    }

    /// Kim's node's answer to `req`.
    async fn pass_on(&self, req: &CommunityRequest) -> Option<CommunityResponse> {
        let to = self.backing;
        let addr = EndpointAddr::from_parts(to, [TransportAddr::Custom(simnet::addr(to))]);
        let conn = self.endpoint.connect(addr, COMMUNITY_ALPN).await.ok()?;
        let answer = ask(&conn, req).await;
        conn.close(0u32.into(), b"done");
        answer
    }
}

/// The code a node with no place free closes a connection with.
const BUSY: u32 = 503;

/// `answer`, with each record's signature changed: its ID is the same, and
/// it no longer verifies.
fn badly_signed(answer: CommunityResponse) -> CommunityResponse {
    let CommunityResponse::Records { records, beside } = answer else {
        return answer;
    };
    let records = records
        .into_iter()
        .map(|record| {
            let id = record.id();
            let mut json = serde_json::to_value(&record).unwrap();
            let sig = json["sig"].as_str().unwrap().to_string();
            let first = if sig.starts_with('A') { "B" } else { "A" };
            json["sig"] = format!("{first}{}", &sig[1..]).into();
            let bad: SignedObject = serde_json::from_value(json).unwrap();
            assert_eq!(bad.id(), id);
            bad
        })
        .collect();
    CommunityResponse::Records { records, beside }
}

async fn ask(conn: &Connection, req: &CommunityRequest) -> Option<CommunityResponse> {
    let (mut send, mut recv) = conn.open_bi().await.ok()?;
    write_frame(&mut send, req).await.ok()?;
    send.finish().ok()?;
    read_frame(&mut recv).await.ok()
}

fn kind_of(req: &CommunityRequest) -> (Kind, CommunityId) {
    match req {
        CommunityRequest::Ids { community, .. } => (Kind::Ids, *community),
        CommunityRequest::Get { community, .. } => (Kind::Get, *community),
        // Lists as `ids` is, in a pull's connection.
        CommunityRequest::Path { community, .. } | CommunityRequest::Thread { community, .. } => {
            (Kind::Ids, *community)
        }
        CommunityRequest::Peers { community } => (Kind::Peers, *community),
        CommunityRequest::Introduce { community } => (Kind::Introduce, *community),
        CommunityRequest::Have { community, .. } => (Kind::Have, *community),
        CommunityRequest::Deliver { community, .. } => (Kind::Deliver, *community),
        CommunityRequest::Worker { community, .. } => (Kind::Worker, *community),
        CommunityRequest::Profiles { community, .. } => (Kind::Profiles, *community),
        CommunityRequest::Announce { community, .. } => (Kind::Announce, *community),
    }
}

/// A node with media and direct endpoints on `net`.
pub async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

pub async fn ok(node: &Node, req: ClientRequest) {
    let answer = node.handle(req).await;
    assert!(matches!(answer, ClientResponse::Ok), "{answer:?}");
}

/// Kim founds a community named `name` with her and `members` in it.
pub async fn found(kim: &Node, name: &str, members: &[PublicKey]) -> CommunityId {
    let mut all = vec![kim.identity()];
    all.extend(members.iter().copied());
    let found = ClientRequest::CommunityFixture {
        name: name.into(),
        members: all,
    };
    match kim.handle(found).await {
        ClientResponse::Community { id } => id,
        other => panic!("no community: {other:?}"),
    }
}

/// A note by `by`, put in `node` as if its owner wrote it there.
pub fn note_at(node: &Node, by: &SecretKey, community: CommunityId, text: &str) -> ObjectId {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(now_ms() as u64),
        community: Some(community),
        body: CommunityBody::FixtureNote(FixtureNote {
            content: text.into(),
            media: Vec::new(),
        }),
    });
    let note = SignedObject::sign(by, &payload).unwrap();
    assert!(matches!(
        node.receive_community(&note, None).unwrap(),
        Received::Stored { .. }
    ));
    note.id()
}

/// The kinds of `seen`, with whether each came from `media`, the node's
/// own media endpoint, or from another endpoint of its, made for the
/// asking.
pub fn kinds(seen: &[Seen], media: EndpointId) -> Vec<(Kind, From)> {
    seen.iter()
        .map(|s| {
            let from = match s.from {
                Some(from) if from == media => From::Media,
                _ => From::Viewing,
            };
            (s.kind, from)
        })
        .collect()
}

/// Where a request came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// The node's community media endpoint, which its profile names.
    Media,
    /// A viewing endpoint: a key made for the asking.
    Viewing,
}

/// What reached the stand-in, by where it came from, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    /// From the node's media endpoint: what names the node.
    pub media: Vec<Kind>,
    /// From viewing endpoints.
    pub viewing: Vec<Kind>,
}

/// `seen`, by where it came from, for the node whose media endpoint is
/// `media`.
pub fn sent(seen: &[Seen], media: EndpointId) -> Sent {
    let of = |from: From| {
        kinds(seen, media)
            .into_iter()
            .filter(|(_, f)| *f == from)
            .map(|(kind, _)| kind)
            .collect()
    };
    Sent {
        media: of(From::Media),
        viewing: of(From::Viewing),
    }
}

/// An hour and a minute: the next round in which a peer is pulled from
/// and asked again.
pub const NEXT_ROUND: Duration = Duration::from_secs(61 * 60);

/// What a test does once the stand-in holds what it was told to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    /// Nothing: the control.
    GoOn,
    /// The owner pauses the subscription.
    Pause,
    /// The owner pauses the subscription, and resumes it a minute later.
    PauseAndResume,
}

/// Kim's node, which founded Gardeners with Bob in it, and Bob's, whose
/// one peer there is the stand-in.
pub struct World {
    _dir: tempfile::TempDir,
    pub root: std::path::PathBuf,
    pub kim: Node,
    pub bob: Node,
    pub stand_in: StandIn,
    pub id: CommunityId,
    /// Bob's media endpoint.
    pub media: EndpointId,
}

/// A new world, at midday on the test clock.
pub async fn world(seed: u64) -> World {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let net = SimNet::new(seed);
    let kim = start(&root, &net, "Kim").await;
    let bob = start(&root, &net, "Bob").await;
    let id = found(&kim, "Gardeners", &[bob.identity()]).await;
    let stand_in = StandIn::start(&net, kim.media_addr().await.unwrap().id).await;
    bob.set_community_quota(64 << 20).await.unwrap();
    bob.subscribe_community(&id, Some(stand_in.id()))
        .await
        .unwrap();
    let media = bob.media_addr().await.unwrap().id;
    World {
        _dir: dir,
        root,
        kim,
        bob,
        stand_in,
        id,
        media,
    }
}

impl World {
    /// One round of Bob's node. Once `held` has reached the stand-in, which
    /// holds it, the test does `then`, sets its mark and lets `held` go.
    /// Bob's node was waiting for it, so what the stand-in notes after the
    /// mark was begun after it.
    pub async fn round(&self, mut held: Held, then: Then) -> Pulled {
        let (pulled, ()) = tokio::join!(self.bob.pull_communities(), async {
            held.reached().await;
            if then != Then::GoOn {
                pause(&self.bob, self.id).await;
            }
            if then == Then::PauseAndResume {
                osp_proto::clock::advance(Duration::from_secs(60));
                resume(&self.bob, self.id).await;
            }
            self.stand_in.mark();
            held.release();
        });
        pulled.expect("the round")
    }

    /// What reached the stand-in after the test's last mark.
    pub fn after(&self) -> Sent {
        sent(&self.stand_in.after_mark(), self.media)
    }

    /// What reached the stand-in in a round of Bob's node `wait` on.
    pub async fn later_round(&self, wait: Duration) -> (Pulled, Sent) {
        self.stand_in.mark();
        osp_proto::clock::advance(wait);
        let pulled = self.bob.pull_communities().await.expect("the round");
        (pulled, self.after())
    }
}

pub async fn pause(node: &Node, community: CommunityId) {
    ok(node, ClientRequest::CommunityPause { community }).await;
}

pub async fn resume(node: &Node, community: CommunityId) {
    ok(node, ClientRequest::CommunityResume { community }).await;
}

/// A post of `node`'s owner in `community` with a file of 1 MB, named and
/// filled after `name`.
pub async fn post(node: &Node, community: &CommunityId, root: &Path, name: &str) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; 1 << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    let file = node.import_community_file(community, &path).await.unwrap();
    node.post_community_note(community, name, vec![file])
        .unwrap();
    file
}

/// `node`'s subscription to `community`, as its owner's requests show it.
pub fn subscription(
    node: &Node,
    community: &CommunityId,
) -> Option<osp_proto::rpc::CommunitySubscription> {
    node.community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == *community)
}

/// `node`'s check of `community`'s founding record, open or lately ended.
pub fn check(node: &Node, community: &CommunityId) -> osp_proto::rpc::CommunityCheck {
    node.community_check(community)
        .unwrap()
        .expect("the node knows of no check")
}

/// `node`'s owner cancels the check of `community`, as her app does:
/// the check as it is then, if the node knows of one.
pub async fn cancel(node: &Node, community: CommunityId) -> Option<osp_proto::rpc::CommunityCheck> {
    let cancel = ClientRequest::CommunityCancelCheck { community };
    match node.handle(cancel).await {
        ClientResponse::CommunityCheck { check } => check,
        other => panic!("{other:?}"),
    }
}

/// What each contact of `check` did, in the order they're asked.
pub fn did(
    check: &osp_proto::rpc::CommunityCheck,
) -> Vec<(EndpointId, osp_proto::rpc::ContactAnswer, u8)> {
    check
        .contacts
        .iter()
        .map(|c| (c.endpoint, c.answer, c.asks))
        .collect()
}

/// The asks `node`'s checks made for `community`, in order.
pub fn asks_for(node: &Node, community: &CommunityId) -> Vec<osp_node::community_checks::CheckAsk> {
    node.check_asks()
        .into_iter()
        .filter(|a| a.community == *community)
        .collect()
}

/// The nodes `node`'s checks asked for `community`, in order.
pub fn asked(node: &Node, community: &CommunityId) -> Vec<EndpointId> {
    asks_for(node, community).iter().map(|a| a.to).collect()
}

/// Takes `contact` off `net`: nothing sent to it arrives, and an ask of it
/// takes `wait`, where a built node gives it 10 seconds. Contacts that
/// answer keep those 10 seconds: on a busy machine an answer takes a while,
/// and isn't to be taken for silence.
pub fn switch_off(net: &SimNet, contact: EndpointId, wait: Duration) {
    set_ask_wait(contact, Some(wait));
    assert!(net.set_online(contact, false));
}

/// Puts `contact` back on `net`.
pub fn switch_on(net: &SimNet, contact: EndpointId) {
    assert!(net.set_online(contact, true));
    set_ask_wait(contact, None);
}

/// Every ask `node`'s checks made was made alone, one ending before the
/// next began, and none that went unanswered took longer than `wait`, with
/// a little for the machine.
pub fn asked_one_at_a_time(node: &Node, wait: Duration) {
    let asks = node.check_asks();
    for pair in asks.windows(2) {
        assert!(
            pair[1].began_ms >= pair[0].ended_ms,
            "two asks at once: {pair:?}"
        );
    }
    for ask in asks.iter().filter(|a| a.answer == ContactAnswer::NoAnswer) {
        assert!(ask.took <= wait + Duration::from_millis(500), "{ask:?}");
    }
}

/// Nothing of `community` is on `node`: no subscription, no peer, no
/// partner, no record, no note that its owner is rejoining, and it isn't a
/// former subscription.
pub fn nothing_left(node: &Node, community: &CommunityId) {
    assert!(subscription(node, community).is_none());
    let (reachable, leads) = node.community_peers(community).unwrap();
    assert!(reachable.is_empty() && leads.is_empty());
    assert!(node.community_partners(community).unwrap().is_empty());
    assert!(
        node.community_record(&community.founding())
            .unwrap()
            .is_none()
    );
    assert_eq!(node.community_record_bytes(community).unwrap().0, 0);
    assert!(!node.community_rejoining(community).unwrap());
    assert!(!node.former_communities().unwrap().contains(community));
}

/// `n` stand-ins on `net` that pass requests on to `backing`.
pub async fn stand_ins(net: &SimNet, backing: EndpointId, n: usize) -> Vec<StandIn> {
    let mut all = Vec::new();
    for _ in 0..n {
        all.push(StandIn::start(net, backing).await);
    }
    all
}

/// Starts the node called `name` again, as it stopped.
pub async fn start_again(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&root.join(name.to_lowercase()), sim)
        .await
        .unwrap()
}
