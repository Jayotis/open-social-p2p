//! World C's hostile part: Mallory's nodes and the discussion they list
//! (`docs/testing/p12-threads.md`, aim 4).
//!
//! A flood is records nobody wrote by hand. Each is properly signed, by
//! an identity nobody has heard of that holds a declaration, and dated
//! on the day it is listed: the most the rules let anyone write without
//! a voucher. A thousand identities don't need a thousand nodes: the
//! harness signs with keys of its own, and Mallory's nodes serve what it
//! signed, as stage 5.6's worlds serve a generated membership history.
//!
//! One of Mallory's nodes is an endpoint in front of an honest node: it
//! lists the flood with its true authors and dates, sends each reply
//! with its text when asked, and passes every other request on to the
//! node behind it, so that to a subscriber's node it is a peer like any
//! other that happens to hold more. It is the endpoint of the node test
//! `community_flood`, with a flood that grows by the day and a count of
//! what each asker asked of it in each round.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicI64, Ordering},
    },
};

use anyhow::Result;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr,
    endpoint::{Connection, presets},
    protocol::{AcceptError, ProtocolHandler, Router},
};
use osp_node::simnet::{self, Link, SimNet};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, SecretKey, SignedObject,
    community::{
        Beside, COMMUNITY_ALPN, CommunityRequest, CommunityResponse, HeldRecord,
        IntroductionOutcome, MAX_GET_PAGE_BYTES, MAX_IDS_PAGE, MAX_THREAD_PAGE, Participation,
        Scope, ThreadId,
    },
    framing::{read_frame, write_frame},
    reply::{Reply, ReplyText, SALT_BYTES},
};
use serde::{Deserialize, Serialize};

/// What Mallory's nodes list on one day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// One identity's 1,000 reactions under the post.
    One,
    /// 1,000 identities' reactions, 10 each, under one reply.
    Crowd,
    /// A chain of reactions 2,000 deep, each identity's ten under the
    /// last, of which the deepest 300 are listed: what they hang from
    /// is to be had by asking for it.
    Chain,
    /// 5,000 reactions under one reply, 500 identities' ten each.
    Wide,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::One => "one",
            Kind::Crowd => "crowd",
            Kind::Chain => "chain",
            Kind::Wide => "wide",
        }
    }

    /// How many reactions it is at full size.
    pub fn size(self) -> usize {
        match self {
            Kind::One => 1_000,
            Kind::Crowd => 10_000,
            Kind::Chain => 2_000,
            Kind::Wide => 5_000,
        }
    }
}

/// The deepest of a chain that are listed.
const CHAIN_LISTED: usize = 300;

/// A day's reactions by one identity: the day's limit for a newcomer.
pub const A_DAY: usize = 10;

/// Milliseconds between one reaction's date and the next.
pub const APART_MS: i64 = 20;

/// World C's hostile part, in a world's settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hostile {
    /// Mallory's nodes.
    pub nodes: usize,
    /// What they list from which day on.
    pub days: Vec<(i64, Kind)>,
    /// Each kind's size is divided by this: 1 as the plan has them, more
    /// for a world CI runs.
    pub scale: usize,
}

impl Hostile {
    /// As the plan has it: three nodes, two calm days, then a day each
    /// of the four.
    pub fn planned() -> Hostile {
        Hostile {
            nodes: 3,
            days: vec![
                (2, Kind::One),
                (3, Kind::Crowd),
                (4, Kind::Chain),
                (5, Kind::Wide),
            ],
            scale: 1,
        }
    }
}

const REACTIONS: [&str; 6] = [
    "\u{1F331}",
    "\u{1F345}",
    "\u{1F525}",
    "\u{1F33B}",
    "\u{1F44D}",
    "\u{1F44B}",
];

/// One reaction of a flood.
struct Drop {
    reply: SignedObject,
    text: ReplyText,
    parent: Option<ObjectId>,
    published_ms: i64,
    listed: bool,
}

/// One reaction of a flood, as `flood.jsonl` lists it: the judge's
/// register of what Mallory's nodes held.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FloodRec {
    pub id: String,
    pub author: String,
    pub kind: Kind,
    pub day: i64,
    pub parent: Option<String>,
    /// What a node counts it as when it holds it: its record and text.
    pub bytes: u64,
    pub at_ms: i64,
    /// Whether Mallory's nodes list it, or only send it when asked.
    pub listed: bool,
}

/// The discussion Mallory's nodes hold, in the order they list it, and
/// the declarations its replies name.
#[derive(Default)]
pub struct Flood {
    all: Vec<Drop>,
    place: HashMap<ObjectId, usize>,
    declarations: HashMap<ObjectId, SignedObject>,
}

/// An identity nobody has heard of, with its declaration.
struct Stranger {
    key: SecretKey,
    declaration: ObjectId,
}

fn sign(by: &SecretKey, community: CommunityId, body: CommunityBody, at: i64) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(at as u64),
        community: Some(community),
        body,
    });
    SignedObject::sign(by, &payload).expect("a record of the flood is signed")
}

impl Flood {
    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    fn stranger(&mut self, community: CommunityId, at: i64) -> Stranger {
        let key = SecretKey::generate();
        let declared = sign(
            &key,
            community,
            CommunityBody::Participation(Participation {}),
            at,
        );
        let declaration = declared.id();
        self.declarations.insert(declaration, declared);
        Stranger { key, declaration }
    }

    /// `by` reacts under `parent`, or under the post, at `at`.
    fn reacts(
        &mut self,
        by: &Stranger,
        community: CommunityId,
        thread: ThreadId,
        parent: Option<ObjectId>,
        at: i64,
    ) -> ObjectId {
        let n = self.all.len();
        let mut salt = [0; SALT_BYTES];
        salt[..8].copy_from_slice(&(n as u64).to_le_bytes());
        let text = ReplyText::new(salt, REACTIONS[n % REACTIONS.len()]);
        let body = CommunityBody::Reply(Reply {
            thread,
            parent,
            declaration: by.declaration,
            basis: None,
            text: text.hash().expect("a reaction's text has a hash"),
            profile: false,
        });
        let reply = sign(&by.key, community, body, at);
        let id = reply.id();
        self.place.insert(id, n);
        self.all.push(Drop {
            reply,
            text,
            parent,
            published_ms: at,
            listed: true,
        });
        id
    }

    /// Adds a day's flood of `kind`, its size divided by `scale`, in
    /// `thread`: under `under`, a reply of the thread, for the kinds
    /// that answer one (under the post if there is none). Its reactions
    /// are dated up to `now`, [`APART_MS`] apart, and its identities
    /// declared a second before the first. What was added, for the
    /// register.
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &mut self,
        kind: Kind,
        scale: usize,
        day: i64,
        community: CommunityId,
        thread: ThreadId,
        under: Option<ObjectId>,
        now: i64,
    ) -> Vec<FloodRec> {
        let from = self.all.len();
        let scale = scale.max(1);
        let size = (kind.size() / scale).max(A_DAY);
        let first = now - size as i64 * APART_MS;
        let declared = first - 1000;
        let mut at = first;
        let mut tick = || {
            at += APART_MS;
            at
        };
        match kind {
            Kind::One => {
                let one = self.stranger(community, declared);
                for _ in 0..size {
                    self.reacts(&one, community, thread, None, tick());
                }
            }
            Kind::Crowd | Kind::Wide => {
                for _ in 0..size / A_DAY {
                    let who = self.stranger(community, declared);
                    for _ in 0..A_DAY {
                        self.reacts(&who, community, thread, under, tick());
                    }
                }
            }
            Kind::Chain => {
                let mut above = None;
                for _ in 0..size / A_DAY {
                    let who = self.stranger(community, declared);
                    for _ in 0..A_DAY {
                        above = Some(self.reacts(&who, community, thread, above, tick()));
                    }
                }
                let listed = (CHAIN_LISTED / scale).max(A_DAY).min(size);
                let to = self.all.len() - listed;
                for drop in &mut self.all[from..to] {
                    drop.listed = false;
                }
            }
        }
        self.all[from..]
            .iter()
            .map(|drop| FloodRec {
                id: drop.reply.id().to_string(),
                author: drop.reply.signer().to_string(),
                kind,
                day,
                parent: drop.parent.map(|p| p.to_string()),
                bytes: (serde_json::to_string(&drop.reply).map_or(0, |s| s.len())
                    + drop.text.bytes()) as u64,
                at_ms: drop.published_ms,
                listed: drop.listed,
            })
            .collect()
    }
}

/// What one asker asked of one of Mallory's nodes in one round, as
/// `mallory.jsonl` lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    /// The round, as the world numbers them from its start.
    pub round: i64,
    pub at_ms: i64,
    /// Mallory's node, and the asker's endpoint.
    pub mallory: String,
    pub asker: String,
    /// Pages of the flood's list and of paths in it that were asked for,
    /// and requests for records.
    pub lists: u32,
    pub paths: u32,
    pub gets: u32,
    /// The flood's records sent, and their bytes with their texts.
    pub sent: u32,
    pub bytes: u64,
}

/// One of Mallory's nodes (module docs).
#[derive(Clone)]
pub struct Mallory {
    pub name: String,
    endpoint: Endpoint,
    backing: EndpointId,
    flood: Arc<RwLock<Flood>>,
    round: Arc<AtomicI64>,
    asked: Arc<Mutex<HashMap<(i64, EndpointId), Asked>>>,
}

impl Mallory {
    /// Starts one on `net` in front of the node at `backing`, listing
    /// `flood` as it grows. `round` is the world's count of rounds.
    pub async fn spawn(
        net: &SimNet,
        name: &str,
        backing: EndpointId,
        flood: Arc<RwLock<Flood>>,
        round: Arc<AtomicI64>,
    ) -> Result<(Router, Mallory)> {
        let key = SecretKey::generate();
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .add_custom_transport(net.link(Link::default()).transport(key.public()))
            .secret_key(key)
            .bind()
            .await?;
        let mallory = Mallory {
            name: name.to_string(),
            endpoint: endpoint.clone(),
            backing,
            flood,
            round,
            asked: Arc::default(),
        };
        let router = Router::builder(endpoint)
            .accept(COMMUNITY_ALPN, mallory.clone())
            .spawn();
        Ok((router, mallory))
    }

    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    /// What it was asked since the last call, by round and asker.
    pub fn take_asked(&self) -> Vec<Asked> {
        let mut asked: Vec<Asked> = self
            .asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .map(|(_, a)| a)
            .collect();
        asked.sort_by(|a, b| (a.round, &a.asker).cmp(&(b.round, &b.asker)));
        asked
    }

    fn note(&self, asker: EndpointId, with: impl FnOnce(&mut Asked)) {
        let round = self.round.load(Ordering::SeqCst);
        let mut asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
        let line = asked.entry((round, asker)).or_insert_with(|| Asked {
            round,
            at_ms: osp_proto::clock::now_ms(),
            mallory: self.name.clone(),
            asker: asker.to_string(),
            ..Asked::default()
        });
        with(line);
    }

    fn entry(n: usize, drop: &Drop) -> HeldRecord {
        HeldRecord {
            seq: n as u64 + 1,
            id: drop.reply.id(),
            kind: "reply".into(),
            author: Some(drop.reply.signer()),
            published_ms: Some(drop.published_ms),
            target: None,
        }
    }

    /// Its discussion after `after`, a page of it.
    fn list(&self, after: u64) -> CommunityResponse {
        let flood = self.flood.read().unwrap_or_else(|e| e.into_inner());
        let mut rest = (after as usize..flood.all.len()).filter(|n| flood.all[*n].listed);
        let records: Vec<HeldRecord> = rest
            .by_ref()
            .take(MAX_IDS_PAGE)
            .map(|n| Self::entry(n, &flood.all[n]))
            .collect();
        CommunityResponse::Ids {
            epoch: "flood".into(),
            records,
            more: rest.next().is_some(),
        }
    }

    /// The reactions above `record`, nearest first, a page of them: none
    /// if it isn't the flood's.
    fn path(&self, record: &ObjectId) -> Option<CommunityResponse> {
        let flood = self.flood.read().unwrap_or_else(|e| e.into_inner());
        let mut at = Some(*flood.place.get(record)?);
        let mut records = Vec::new();
        let mut more = false;
        while let Some(above) = at
            .and_then(|n| flood.all[n].parent)
            .and_then(|p| flood.place.get(&p).copied())
        {
            if records.len() == MAX_THREAD_PAGE {
                more = true;
                break;
            }
            records.push(Self::entry(above, &flood.all[above]));
            at = Some(above);
        }
        Some(CommunityResponse::Ids {
            epoch: "flood".into(),
            records,
            more,
        })
    }

    /// Those of `ids` that are the flood's, each reply with its text
    /// beside it, up to a page's bytes; and the others as the node behind
    /// answers for them.
    async fn get(
        &self,
        asker: EndpointId,
        community: CommunityId,
        ids: &[ObjectId],
    ) -> CommunityResponse {
        let (mut records, mut beside) = (Vec::new(), Vec::new());
        let mut others = Vec::new();
        let mut bytes = 0;
        {
            let flood = self.flood.read().unwrap_or_else(|e| e.into_inner());
            for id in ids {
                let found = match (flood.place.get(id), flood.declarations.get(id)) {
                    (Some(n), _) => {
                        let drop = &flood.all[*n];
                        Some((&drop.reply, Some(&drop.text)))
                    }
                    (None, Some(declared)) => Some((declared, None)),
                    (None, None) => None,
                };
                let Some((record, text)) = found else {
                    others.push(*id);
                    continue;
                };
                if bytes > MAX_GET_PAGE_BYTES {
                    continue;
                }
                bytes += serde_json::to_string(record).map_or(0, |s| s.len());
                records.push(record.clone());
                if let Some(text) = text {
                    bytes += text.bytes();
                    beside.push(Beside {
                        record: *id,
                        delete: None,
                        post: None,
                        text: Some(text.clone()),
                        withdrawal: None,
                    });
                }
            }
        }
        let sent = records.len() as u32;
        self.note(asker, |a| {
            a.gets += 1;
            a.sent += sent;
            a.bytes += bytes as u64;
        });
        if !others.is_empty() {
            let req = CommunityRequest::Get {
                community,
                ids: others,
            };
            if let CommunityResponse::Records {
                records: theirs,
                beside: with,
            } = self.pass_on(&req).await
            {
                records.extend(theirs);
                beside.extend(with);
            }
        }
        CommunityResponse::Records { records, beside }
    }

    /// The answer of the node behind it to `req`.
    async fn pass_on(&self, req: &CommunityRequest) -> CommunityResponse {
        let to = self.backing;
        let addr = EndpointAddr::from_parts(to, [TransportAddr::Custom(simnet::addr(to))]);
        let error = |message: &str| CommunityResponse::Error {
            message: message.into(),
        };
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

impl std::fmt::Debug for Mallory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}'s node", self.name)
    }
}

impl ProtocolHandler for Mallory {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let asker = conn.remote_id();
        while let Ok((mut send, mut recv)) = conn.accept_bi().await {
            let Ok(req) = read_frame::<_, CommunityRequest>(&mut recv).await else {
                break;
            };
            let answer = match &req {
                CommunityRequest::Ids {
                    scope: Scope::Discussion,
                    after,
                    epoch,
                    ..
                } => {
                    self.note(asker, |a| a.lists += 1);
                    self.list(if epoch == "flood" { *after } else { 0 })
                }
                CommunityRequest::Get { community, ids } => self.get(asker, *community, ids).await,
                CommunityRequest::Path { record, .. } => match self.path(record) {
                    Some(path) => {
                        self.note(asker, |a| a.paths += 1);
                        path
                    }
                    None => self.pass_on(&req).await,
                },
                CommunityRequest::Ids { .. } | CommunityRequest::Thread { .. } => {
                    self.pass_on(&req).await
                }
                // What a node asks from its own media endpoint: taken as
                // a peer, and it names nobody and holds no files.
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
                    CommunityResponse::Error {
                        message: "not asked for here".into(),
                    }
                }
            };
            let _ = write_frame(&mut send, &answer).await;
            let _ = send.finish();
        }
        Ok(())
    }
}
