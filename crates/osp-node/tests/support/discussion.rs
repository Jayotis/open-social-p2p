//! What the tests of sync for discussion share (ADR 0049, 6.0f and 6.0g):
//! real nodes on the simulated network, a community with a note to say
//! things under, remarks, and a peer that lies in its lists.
//!
//! A remark (`fixture_remark`) stands in for stage 6.2's reply: a structure
//! record that sits under another in a thread and carries no text. Anyone
//! may write one, as anyone with a declaration may reply. The tests write
//! them on Alice's node with keys of their own, as if their authors' nodes
//! had sent them there.
//!
//! The lying peer (`Liar`) is an endpoint the test runs in front of a real
//! node. It passes lists and fetches on to that node and gives back its
//! answers, changed in one way: it ignores the horizon it's asked with, or
//! says another author wrote each remark, or dates each remark earlier or
//! later than it's signed. Records themselves it can't change: they're
//! signed. Or it stands for a node built before stage 6, which can't read
//! a request for discussion and ends the connection on one, or for a node
//! the connection to which is lost when it's asked for a path.

#![allow(dead_code)]

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr,
    endpoint::{Connection, presets},
    protocol::{AcceptError, ProtocolHandler, Router},
};
use osp_node::{
    Config, Node, SimSettings,
    community::{CameAs, Pulled, Received, StandingEvent},
    simnet::{self, Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, PublicKey, SecretKey,
    SignedObject,
    community::{
        COMMUNITY_ALPN, CommunityDelete, CommunityRequest, CommunityResponse, FixtureFounding,
        FixtureNote, FixtureRemark, IntroductionOutcome, Scope,
    },
    framing::{read_frame, write_frame},
};

pub const MINUTE: i64 = 60 * 1000;
pub const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * 60 * MINUTE;

/// A node on the simulated network that keeps the log of what came to it.
pub async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_standing_events: true,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

pub async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

pub fn now() -> i64 {
    osp_proto::clock::now_ms()
}

/// Moves the test clock forward, for every node in the process: a file
/// that calls it holds one test.
pub fn pass(ms: i64) {
    osp_proto::clock::advance(std::time::Duration::from_millis(ms as u64));
}

/// A record by `by`, dated `at`.
pub fn sign(
    by: &SecretKey,
    community: Option<CommunityId>,
    body: CommunityBody,
    at: i64,
) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(at as u64),
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

/// Puts `obj` in `node` as if its owner wrote it there.
pub fn write(node: &Node, obj: &SignedObject) {
    let received = node.receive_community(obj, None).unwrap();
    assert!(matches!(received, Received::Stored { .. }), "{received:?}");
}

/// Founds a community named `name` by `alice` on `node`, 60 days ago, with
/// her as its only member, and subscribes the node to it.
pub async fn found(node: &Node, alice: &SecretKey, name: &str) -> CommunityId {
    let founded = sign(
        alice,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: name.into(),
            members: vec![alice.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
        now() - 60 * DAY,
    );
    let id = CommunityId::of_founding(founded.id());
    write(node, &founded);
    node.subscribe_community(&id, None).await.unwrap();
    id
}

/// A note by `by`, dated `at`, not written anywhere yet.
pub fn note(by: &SecretKey, community: CommunityId, text: &str, at: i64) -> SignedObject {
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: text.into(),
        media: Vec::new(),
    });
    sign(by, Some(community), body, at)
}

/// A remark by `by` under `parent` in the thread under `top`, dated `at`,
/// not written anywhere yet.
pub fn remark(
    by: &SecretKey,
    community: CommunityId,
    top: &SignedObject,
    parent: &SignedObject,
    label: &str,
    at: i64,
) -> SignedObject {
    remark_with(by, community, top, parent, label, at, &[])
}

/// `remark`, naming `evidence`: records that must be here before it's
/// taken, as the vouchers a reply's basis names must be.
pub fn remark_with(
    by: &SecretKey,
    community: CommunityId,
    top: &SignedObject,
    parent: &SignedObject,
    label: &str,
    at: i64,
    evidence: &[ObjectId],
) -> SignedObject {
    let body = CommunityBody::FixtureRemark(FixtureRemark {
        thread: top.id(),
        parent: parent.id(),
        evidence: evidence.to_vec(),
        label: label.into(),
    });
    sign(by, Some(community), body, at)
}

/// `by`'s delete of `target`, dated now, not written anywhere yet.
pub fn delete(by: &SecretKey, community: CommunityId, target: &SignedObject) -> SignedObject {
    let body = CommunityBody::Delete(CommunityDelete::own(target.id()));
    sign(by, Some(community), body, now())
}

pub fn stored(node: &Node, obj: &SignedObject) -> bool {
    node.community_stored(&obj.id()).unwrap()
}

/// Whether `obj` shows on `node`: stored, and not deleted.
pub fn shown(node: &Node, community: &CommunityId, obj: &SignedObject) -> bool {
    node.community_live(community).unwrap().contains(&obj.id())
}

/// One round of pulls, none of which failed.
pub async fn pull(node: &Node) -> Pulled {
    let pulled = node.pull_communities().await.unwrap();
    assert_eq!(pulled.failed, 0, "{pulled:?}");
    pulled
}

/// How many rows `table` holds on `node`.
pub fn rows(node: &Node, table: &str) -> u64 {
    node.community_table_rows()
        .unwrap()
        .into_iter()
        .find(|(name, _)| name == table)
        .unwrap_or_else(|| panic!("no table {table}"))
        .1
}

/// What became of each record that came to `node` since the last look, in
/// the order they came: its ID, and whether it had to wait.
pub fn came(node: &Node) -> Vec<(ObjectId, bool)> {
    node.take_standing_events()
        .into_iter()
        .filter_map(|l| match l.event {
            StandingEvent::Came { id, came_as, .. } => {
                Some((id, matches!(came_as, CameAs::Waiting)))
            }
            _ => None,
        })
        .collect()
}

/// How a lying peer changes the lists of discussion it passes on.
#[derive(Debug, Clone, Copy)]
pub enum Lie {
    /// It lists the whole discussion, whatever horizon it's asked with.
    /// What it says of each record is true.
    IgnoresSince,
    /// It says this identity wrote every remark.
    Author(PublicKey),
    /// It dates every remark this long before the date it's signed with.
    Earlier(i64),
    /// It dates every remark this long after the date it's signed with.
    Later(i64),
    /// It says every delete is of this record, and gives neither the
    /// delete's author nor its date.
    Deletes(ObjectId),
    /// No lie: a node built before stage 6. It can't read a request for
    /// discussion, a path or a thread, and ends the connection on one, as
    /// a node does with any request it can't read.
    OldBuild,
    /// No lie: the connection to it is lost when it's asked for a path.
    /// Its lists and what it's asked to fetch come as the node behind it
    /// gives them.
    LosesPaths,
    /// No lie: everything comes as the node behind it gives it. A peer
    /// the test can watch (`Liar::asked`).
    Watches,
    /// No lie: it lists a community's content this many records to a
    /// page, as a node may, and says the list goes on.
    Pages(usize),
    /// Its list of any thread is empty, and it says the list ends there.
    NoThreads,
    /// It lists what the node behind it lists, and once it has been
    /// asked for a thread it sends no record it's asked for. (Before
    /// that it answers as the node behind it does, or no node would
    /// take it for a peer of the community.)
    Withholds,
}

/// A peer that lies in its lists, in front of a real node (module docs).
#[derive(Debug, Clone)]
pub struct Liar {
    endpoint: Endpoint,
    backing: EndpointId,
    lie: Lie,
    /// The records it was asked for in `get`s.
    fetched: Arc<Mutex<Vec<ObjectId>>>,
    /// The endpoint each request came from, and the request's kind.
    asked: Arc<Mutex<Vec<(EndpointId, &'static str)>>>,
    /// Whose profiles it was asked for.
    about: Arc<Mutex<Vec<PublicKey>>>,
    /// Replies it adds to every thread it lists, with the text it sends
    /// beside each: ones the node behind it doesn't hold.
    added: Arc<Mutex<Vec<(SignedObject, osp_proto::reply::ReplyText)>>>,
    /// The pages of discussion it was asked for since the last look
    /// (`Liar::pages`).
    pages: Arc<Mutex<Vec<Page>>>,
    /// The most records of discussion it lists to a page, if it lists
    /// fewer than the node behind it does.
    page: Arc<Mutex<Option<usize>>>,
    /// The answer it holds back, until it has (`Liar::holds`).
    held: Arc<Mutex<Option<Arc<Held>>>>,
}

/// An answer a peer holds back until the test lets it go.
#[derive(Debug)]
pub struct Held {
    record: ObjectId,
    asked: tokio::sync::Notify,
    go: tokio::sync::Notify,
}

impl Held {
    /// Returns once the peer was asked for the record.
    pub async fn asked(&self) {
        self.asked.notified().await;
    }

    pub fn let_go(&self) {
        self.go.notify_one();
    }
}

/// A page of a peer's list of discussion: what it was asked with, and
/// what it listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub after: u64,
    pub since_ms: Option<i64>,
    pub listed: Vec<ObjectId>,
}

impl ProtocolHandler for Liar {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        while let Ok((mut send, mut recv)) = conn.accept_bi().await {
            let Ok(mut req) = read_frame::<_, CommunityRequest>(&mut recv).await else {
                break;
            };
            let kind = match &req {
                CommunityRequest::Ids { .. } => "ids",
                CommunityRequest::Get { .. } => "get",
                CommunityRequest::Path { .. } => "path",
                CommunityRequest::Thread { .. } => "thread",
                CommunityRequest::Introduce { .. } => "introduce",
                CommunityRequest::Peers { .. } => "peers",
                CommunityRequest::Profiles { .. } => "profiles",
                _ => "other",
            };
            self.asked.lock().unwrap().push((conn.remote_id(), kind));
            if let CommunityRequest::Profiles { authors, .. } = &req {
                self.about.lock().unwrap().extend(authors);
            }
            let discussion = matches!(
                &req,
                CommunityRequest::Ids {
                    scope: Scope::Discussion,
                    ..
                }
            );
            let unread = discussion
                || matches!(
                    &req,
                    CommunityRequest::Path { .. } | CommunityRequest::Thread { .. }
                );
            if matches!(self.lie, Lie::OldBuild) && unread {
                break;
            }
            if matches!(self.lie, Lie::LosesPaths) && matches!(&req, CommunityRequest::Path { .. })
            {
                break;
            }
            if let (Lie::IgnoresSince, true, CommunityRequest::Ids { since_ms, .. }) =
                (self.lie, discussion, &mut req)
            {
                *since_ms = None;
            }
            let answer = match &req {
                CommunityRequest::Get { ids, .. } => {
                    self.fetched.lock().unwrap().extend(ids.iter().copied());
                    let mut answer = self.pass_on(&req).await;
                    let held = self
                        .held
                        .lock()
                        .unwrap()
                        .take_if(|held| ids.contains(&held.record));
                    if let Some(held) = held {
                        held.asked.notify_one();
                        held.go.notified().await;
                    }
                    let listed = self
                        .asked
                        .lock()
                        .unwrap()
                        .iter()
                        .any(|(_, k)| *k == "thread");
                    if let (Lie::Withholds, true, CommunityResponse::Records { records, beside }) =
                        (self.lie, listed, &mut answer)
                    {
                        records.clear();
                        beside.clear();
                    }
                    if let CommunityResponse::Records { records, beside } = &mut answer {
                        for (obj, text) in self.added.lock().unwrap().iter() {
                            if ids.contains(&obj.id()) {
                                records.push(obj.clone());
                                beside.push(osp_proto::community::Beside {
                                    record: obj.id(),
                                    delete: None,
                                    post: None,
                                    text: Some(text.clone()),
                                    withdrawal: None,
                                });
                            }
                        }
                    }
                    answer
                }
                CommunityRequest::Thread { .. } if matches!(self.lie, Lie::NoThreads) => {
                    let mut answer = self.pass_on(&req).await;
                    if let CommunityResponse::Ids { records, more, .. } = &mut answer {
                        records.clear();
                        *more = false;
                    }
                    answer
                }
                CommunityRequest::Thread { .. } if !self.added.lock().unwrap().is_empty() => {
                    let mut answer = self.pass_on(&req).await;
                    if let CommunityResponse::Ids { records, .. } = &mut answer {
                        let last = records.last().map_or(1_000_000, |r| r.seq);
                        let added = self.added.lock().unwrap();
                        for (seq, (obj, _)) in (last + 1..).zip(added.iter()) {
                            records.push(osp_proto::community::HeldRecord {
                                seq,
                                id: obj.id(),
                                kind: "reply".into(),
                                author: Some(obj.signer()),
                                published_ms: None,
                                target: None,
                            });
                        }
                    }
                    answer
                }
                CommunityRequest::Ids { .. }
                | CommunityRequest::Path { .. }
                | CommunityRequest::Thread { .. } => {
                    let mut answer = self.pass_on(&req).await;
                    if let (
                        Lie::Pages(page),
                        CommunityRequest::Ids {
                            scope: Scope::Content,
                            ..
                        },
                        CommunityResponse::Ids { records, more, .. },
                    ) = (self.lie, &req, &mut answer)
                        && records.len() > page
                    {
                        records.truncate(page);
                        *more = true;
                    }
                    if discussion && let CommunityResponse::Ids { records, more, .. } = &mut answer
                    {
                        if let Some(page) = *self.page.lock().unwrap()
                            && records.len() > page
                        {
                            records.truncate(page);
                            *more = true;
                        }
                        if let CommunityRequest::Ids {
                            after, since_ms, ..
                        } = &req
                        {
                            self.pages.lock().unwrap().push(Page {
                                after: *after,
                                since_ms: *since_ms,
                                listed: records.iter().map(|r| r.id).collect(),
                            });
                        }
                        for r in records.iter_mut() {
                            let delete = r.kind == "delete";
                            match self.lie {
                                Lie::Deletes(record) if delete => {
                                    (r.author, r.published_ms) = (None, None);
                                    r.target = Some(record);
                                }
                                _ if delete => {}
                                Lie::IgnoresSince
                                | Lie::OldBuild
                                | Lie::Deletes(_)
                                | Lie::LosesPaths
                                | Lie::Pages(_)
                                | Lie::NoThreads
                                | Lie::Withholds
                                | Lie::Watches => {}
                                Lie::Author(author) => r.author = Some(author),
                                Lie::Earlier(by) => {
                                    r.published_ms = r.published_ms.map(|at| at - by)
                                }
                                Lie::Later(by) => r.published_ms = r.published_ms.map(|at| at + by),
                            }
                        }
                    }
                    answer
                }
                // What a node asks from its own media endpoint: taken as a
                // peer, and it names nobody and holds no files.
                CommunityRequest::Introduce { .. } => CommunityResponse::Introduced {
                    outcome: Some(IntroductionOutcome::Accepted),
                },
                CommunityRequest::Peers { .. } => CommunityResponse::Peers { peers: Vec::new() },
                CommunityRequest::Have { .. } => CommunityResponse::Have { blobs: Vec::new() },
                CommunityRequest::Profiles { .. } => CommunityResponse::Profiles {
                    profiles: Vec::new(),
                },
                CommunityRequest::Announce { .. } => CommunityResponse::Announced,
                CommunityRequest::Deliver { .. } | CommunityRequest::Worker { .. } => {
                    error("not asked for here")
                }
            };
            let _ = write_frame(&mut send, &answer).await;
            let _ = send.finish();
        }
        Ok(())
    }
}

fn error(message: &str) -> CommunityResponse {
    CommunityResponse::Error {
        message: message.into(),
    }
}

impl Liar {
    /// A lying peer on `net` in front of the node whose media endpoint is
    /// `backing`, answering until the router is dropped.
    pub async fn spawn(net: &SimNet, backing: EndpointId, lie: Lie) -> (Router, Liar) {
        let key = SecretKey::generate();
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .add_custom_transport(net.link(Link::default()).transport(key.public()))
            .secret_key(key)
            .bind()
            .await
            .unwrap();
        let liar = Liar {
            endpoint: endpoint.clone(),
            backing,
            lie,
            fetched: Arc::default(),
            asked: Arc::default(),
            about: Arc::default(),
            added: Arc::default(),
            pages: Arc::default(),
            page: Arc::default(),
            held: Arc::default(),
        };
        let router = Router::builder(endpoint)
            .accept(COMMUNITY_ALPN, liar.clone())
            .spawn();
        (router, liar)
    }

    /// The endpoint a node reaches it at.
    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    /// The records it has been asked for in `get`s.
    pub fn fetched(&self) -> Vec<ObjectId> {
        self.fetched.lock().unwrap().clone()
    }

    /// From now on it lists `reply` in every thread, after what the node
    /// behind it lists, and sends it with `text` beside it.
    pub fn adds(&self, reply: SignedObject, text: osp_proto::reply::ReplyText) {
        self.added.lock().unwrap().push((reply, text));
    }

    /// The pages of discussion it was asked for since the last look, in
    /// order.
    pub fn pages(&self) -> Vec<Page> {
        std::mem::take(&mut *self.pages.lock().unwrap())
    }

    /// From now on it lists at most `page` records of discussion to a
    /// page, as a node may, and says when the list goes on.
    pub fn lists_at_most(&self, page: usize) {
        *self.page.lock().unwrap() = Some(page);
    }

    /// It holds back its answer the next time it's asked to send
    /// `record`, until the test lets it go.
    pub fn holds(&self, record: ObjectId) -> Arc<Held> {
        let held = Arc::new(Held {
            record,
            asked: tokio::sync::Notify::new(),
            go: tokio::sync::Notify::new(),
        });
        *self.held.lock().unwrap() = Some(held.clone());
        held
    }

    /// What it answers `req` with: what the node behind it does.
    pub async fn ask(&self, req: &CommunityRequest) -> CommunityResponse {
        self.pass_on(req).await
    }

    /// Every kind of request it was sent, each once.
    pub fn kinds_asked(&self) -> Vec<&'static str> {
        let mut kinds: Vec<&'static str> =
            self.asked.lock().unwrap().iter().map(|(_, k)| *k).collect();
        kinds.sort_unstable();
        kinds.dedup();
        kinds
    }

    /// Every endpoint that sent it a request.
    pub fn askers(&self) -> Vec<EndpointId> {
        let mut from: Vec<EndpointId> = self
            .asked
            .lock()
            .unwrap()
            .iter()
            .map(|(from, _)| *from)
            .collect();
        from.sort_unstable();
        from.dedup();
        from
    }

    /// Whose profiles it was asked for so far.
    pub fn asked_about(&self) -> Vec<PublicKey> {
        self.about.lock().unwrap().clone()
    }

    /// The endpoints that sent it a request of `kind`: `ids`, `get`,
    /// `path`, `thread`, `introduce`, `peers` or `profiles`.
    pub fn asked(&self, kind: &str) -> Vec<EndpointId> {
        let asked = self.asked.lock().unwrap();
        asked
            .iter()
            .filter(|(_, k)| *k == kind)
            .map(|(from, _)| *from)
            .collect()
    }

    /// The real node's answer to `req`.
    async fn pass_on(&self, req: &CommunityRequest) -> CommunityResponse {
        let to = self.backing;
        let addr = EndpointAddr::from_parts(to, [TransportAddr::Custom(simnet::addr(to))]);
        let Ok(conn) = self.endpoint.connect(addr, COMMUNITY_ALPN).await else {
            return error("the node behind it couldn't be reached");
        };
        let answer = async {
            let (mut send, mut recv) = conn.open_bi().await.ok()?;
            write_frame(&mut send, req).await.ok()?;
            send.finish().ok()?;
            read_frame(&mut recv).await.ok()
        }
        .await;
        conn.close(0u32.into(), b"done");
        answer.unwrap_or_else(|| error("the node behind it didn't answer"))
    }
}
