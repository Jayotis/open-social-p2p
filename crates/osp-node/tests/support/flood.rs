//! A discussion nobody wrote by hand, and the peer that lists it (ADR
//! 0049): what `community_flood` and `community_newcomer_level` share.
//!
//! `Flood` holds replies the test signed with keys of its own, in the
//! order the peer lists them. `Mallory` is an endpoint the test runs in
//! front of a real node. It lists the flood with its true authors and
//! dates, sends each reply with its text when asked, answers for the
//! path above one, and passes every other request on to the node behind
//! it, so to a subscriber's node it's a peer that holds more than the
//! others. A test may have it start its list over (`starts_over`), say
//! of a reply what isn't so, or nothing (`says_of`), keep one back
//! (`withholds`), or end a connection (`ends_on`).

#![allow(dead_code)]

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr,
    endpoint::{Connection, presets},
    protocol::{AcceptError, ProtocolHandler, Router},
};
use osp_node::simnet::{self, Link, SimNet};
use osp_proto::{
    CommunityBody, CommunityId, ObjectId, Payload, PublicKey, SecretKey, SignedObject,
    community::{
        Beside, COMMUNITY_ALPN, CommunityRequest, CommunityResponse, HeldRecord,
        IntroductionOutcome, MAX_GET_PAGE_BYTES, MAX_IDS_PAGE, MAX_THREAD_PAGE, Participation,
        Scope, ThreadId,
    },
    framing::{read_frame, write_frame},
    reply::{Reply, ReplyText, SALT_BYTES},
    standing::IssuerBasis,
};

use super::discussion::sign;

const REACTIONS: [&str; 6] = [
    "\u{1F331}",
    "\u{1F345}",
    "\u{1F525}",
    "\u{1F33B}",
    "\u{1F44D}",
    "\u{1F44B}",
];

/// One reaction of the flood.
#[derive(Clone)]
pub struct Drop {
    pub reply: SignedObject,
    pub text: ReplyText,
    pub parent: Option<ObjectId>,
    pub published_ms: i64,
}

/// The discussion Mallory's peer holds, in the order it lists it, and
/// what its replies name: their authors' declarations, and vouchers, if a
/// test puts them there.
#[derive(Clone, Default)]
pub struct Flood {
    pub all: Vec<Drop>,
    pub place: HashMap<ObjectId, usize>,
    pub declarations: HashMap<ObjectId, SignedObject>,
    /// What each identity signs with.
    pub keys: HashMap<PublicKey, SecretKey>,
    /// The places in `all` it holds and doesn't list: the chain, but for
    /// its deep end.
    pub unlisted: std::ops::Range<usize>,
    /// The identity that signs 1,000 by itself.
    pub one: Option<PublicKey>,
    /// The delete it sends beside a reply, by the reply's ID.
    pub deletes: HashMap<ObjectId, SignedObject>,
    /// The withdrawal it puts beside a placement that the node behind it
    /// sends, by the placement's ID.
    pub withdrawals: HashMap<ObjectId, SignedObject>,
    /// What it lists itself beside discussion, in this order. Of a scope
    /// that has some, it lists nothing of the node behind it.
    pub others: Vec<(Scope, SignedObject)>,
    /// Those it sends in an answer of their own.
    pub alone: Vec<ObjectId>,
}

/// An identity nobody has heard of, with its declaration.
pub struct Stranger {
    pub key: SecretKey,
    pub declaration: ObjectId,
}

impl Flood {
    pub fn stranger(&mut self, community: CommunityId, at: i64) -> Stranger {
        self.person(SecretKey::generate(), community, at)
    }

    /// Whoever signs with `key`, with their declaration.
    pub fn person(&mut self, key: SecretKey, community: CommunityId, at: i64) -> Stranger {
        let declared = sign(
            &key,
            Some(community),
            CommunityBody::Participation(Participation {}),
            at,
        );
        let declaration = declared.id();
        self.declarations.insert(declaration, declared);
        self.keys.insert(key.public(), key.clone());
        Stranger { key, declaration }
    }

    /// This flood with `other`'s replies after its own.
    pub fn and(mut self, other: &Flood) -> Flood {
        for drop in &other.all {
            self.place.insert(drop.reply.id(), self.all.len());
            self.all.push(drop.clone());
        }
        let (declared, keys) = (other.declarations.clone(), other.keys.clone());
        self.declarations.extend(declared);
        self.keys.extend(keys);
        self
    }

    /// `by` reacts under `parent`, or under the post, at `at`.
    pub fn reacts(
        &mut self,
        by: &Stranger,
        community: CommunityId,
        thread: ThreadId,
        parent: Option<ObjectId>,
        at: i64,
    ) -> ObjectId {
        let text = REACTIONS[self.all.len() % REACTIONS.len()];
        self.says(by, community, thread, parent, None, text, at)
    }

    /// `by` says `text` under `parent`, or under the post, at `at`,
    /// standing on `basis`.
    #[allow(clippy::too_many_arguments)]
    pub fn says(
        &mut self,
        by: &Stranger,
        community: CommunityId,
        thread: ThreadId,
        parent: Option<ObjectId>,
        basis: Option<IssuerBasis>,
        text: &str,
        at: i64,
    ) -> ObjectId {
        let n = self.all.len();
        let mut salt = [0; SALT_BYTES];
        salt[..8].copy_from_slice(&(n as u64).to_le_bytes());
        let text = ReplyText::new(salt, text);
        let body = CommunityBody::Reply(Reply {
            thread,
            parent,
            declaration: by.declaration,
            basis,
            text: text.hash().unwrap(),
            profile: false,
        });
        let reply = sign(&by.key, Some(community), body, at);
        let id = reply.id();
        self.place.insert(id, n);
        self.all.push(Drop {
            reply,
            text,
            parent,
            published_ms: at,
        });
        id
    }

    /// The list names `delete`, a delete of a reply dated `at`, as well.
    pub fn lists(&mut self, delete: &SignedObject, at: i64) {
        self.place.insert(delete.id(), self.all.len());
        self.all.push(Drop {
            reply: delete.clone(),
            text: ReplyText::new([0; SALT_BYTES], ""),
            parent: None,
            published_ms: at,
        });
    }

    /// What a node counts a held reply as: its record and its text.
    pub fn bytes(drop: &Drop) -> u64 {
        (serde_json::to_string(&drop.reply).unwrap().len() + drop.text.bytes()) as u64
    }
}

/// The record that `obj` deletes, if it's a delete.
fn deletes(obj: &SignedObject) -> Option<ObjectId> {
    match obj.stored_payload() {
        Ok(Payload::Community(record)) => record.deletes(),
        _ => None,
    }
}

/// `record` with the signature of `other`: it has the same ID, and no key
/// signed it.
pub fn forged(record: &SignedObject, other: &SignedObject) -> SignedObject {
    let mut forged = serde_json::to_value(record).unwrap();
    forged["sig"] = serde_json::to_value(other).unwrap()["sig"].clone();
    let forged: SignedObject = serde_json::from_value(forged).unwrap();
    assert!(forged.id() == record.id() && forged.verify().is_err());
    forged
}

/// The author and the date a list's entry gives of a reply: hints, which
/// aren't signed (6.0f).
#[derive(Debug, Clone, Copy, Default)]
pub struct Hints {
    pub author: Option<PublicKey>,
    pub published_ms: Option<i64>,
}

/// Mallory's peer: an endpoint in front of Alice's node (module docs).
/// Until it's opened it lists no discussion at all.
#[derive(Clone)]
pub struct Mallory {
    pub endpoint: Endpoint,
    pub backing: EndpointId,
    pub flood: Arc<Flood>,
    pub open: Arc<AtomicBool>,
    /// The kind of each request it was sent, since last taken.
    pub asked: Arc<Mutex<Vec<&'static str>>>,
    /// How often its list was started over: each time under a new epoch,
    /// which a node reads from the start.
    over: Arc<AtomicU64>,
    /// What its list says of a reply in place of what's true.
    says: Arc<Mutex<HashMap<ObjectId, Hints>>>,
    /// The kind of request it ends the connection on, once.
    ends_on: Arc<Mutex<Option<&'static str>>>,
    /// The replies it lists and doesn't send.
    withholds: Arc<Mutex<Vec<ObjectId>>>,
}

impl Mallory {
    pub async fn spawn(net: &SimNet, backing: EndpointId, flood: Flood) -> (Router, Mallory) {
        let key = SecretKey::generate();
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .add_custom_transport(net.link(Link::default()).transport(key.public()))
            .secret_key(key)
            .bind()
            .await
            .unwrap();
        let mallory = Mallory {
            endpoint: endpoint.clone(),
            backing,
            flood: Arc::new(flood),
            open: Arc::default(),
            asked: Arc::default(),
            over: Arc::default(),
            says: Arc::default(),
            ends_on: Arc::default(),
            withholds: Arc::default(),
        };
        let router = Router::builder(endpoint)
            .accept(COMMUNITY_ALPN, mallory.clone())
            .spawn();
        (router, mallory)
    }

    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    /// How many requests of `kind` it was sent since the last look at
    /// that kind.
    pub fn asked(&self, kind: &str) -> usize {
        let mut asked = self.asked.lock().unwrap();
        let before = asked.len();
        asked.retain(|k| *k != kind);
        before - asked.len()
    }

    /// From now on it lists the flood.
    pub fn opens(&self) {
        self.open.store(true, Ordering::SeqCst);
    }

    /// Its list starts over, under a new epoch: whoever reads on in it
    /// reads it from the start.
    pub fn starts_over(&self) {
        self.over.fetch_add(1, Ordering::SeqCst);
    }

    fn epoch(&self) -> String {
        match self.over.load(Ordering::SeqCst) {
            0 => "flood".into(),
            n => format!("flood-{n}"),
        }
    }

    /// From now on its list gives `hints` of `reply`, true or not.
    pub fn says_of(&self, reply: ObjectId, hints: Hints) {
        self.says.lock().unwrap().insert(reply, hints);
    }

    /// The next request of `kind` ends the connection it comes by.
    pub fn ends_on(&self, kind: &'static str) {
        *self.ends_on.lock().unwrap() = Some(kind);
    }

    /// From now on it lists `reply`, in its list and in paths, and doesn't
    /// send it.
    pub fn withholds(&self, reply: ObjectId) {
        self.withholds.lock().unwrap().push(reply);
    }

    fn entry(&self, n: usize) -> HeldRecord {
        let drop = &self.flood.all[n];
        let id = drop.reply.id();
        let deletes = deletes(&drop.reply);
        let hints = self.says.lock().unwrap().get(&id).copied();
        let hints = hints.unwrap_or(Hints {
            author: Some(drop.reply.signer()),
            published_ms: Some(drop.published_ms),
        });
        HeldRecord {
            seq: n as u64 + 1,
            id,
            kind: if deletes.is_some() { "delete" } else { "reply" }.into(),
            author: hints.author,
            published_ms: hints.published_ms,
            target: deletes,
        }
    }

    /// How many reactions it lists.
    pub fn offered(&self) -> usize {
        self.flood.all.len() - self.flood.unlisted.len()
    }

    /// Its discussion after `after`, a page of it.
    fn list(&self, after: u64) -> CommunityResponse {
        let flood = &self.flood;
        let all = match self.open.load(Ordering::SeqCst) {
            true => flood.all.len(),
            false => 0,
        };
        let mut rest = (after as usize..all).filter(|n| !flood.unlisted.contains(n));
        let records: Vec<HeldRecord> = rest
            .by_ref()
            .take(MAX_IDS_PAGE)
            .map(|n| self.entry(n))
            .collect();
        CommunityResponse::Ids {
            epoch: self.epoch(),
            records,
            more: rest.next().is_some(),
        }
    }

    /// What it lists itself of `scope` after `after`, if it has any there.
    fn list_of(&self, scope: Scope, after: u64) -> Option<CommunityResponse> {
        let all = self.flood.others.iter().zip(1u64..);
        let of_it: Vec<_> = all.filter(|((of, _), _)| *of == scope).collect();
        let entry = |((_, obj), seq): &(&(Scope, SignedObject), u64)| HeldRecord {
            seq: *seq,
            id: obj.id(),
            kind: match obj.stored_payload() {
                Ok(Payload::Community(record)) => record.body.kind().into(),
                other => panic!("{other:?}"),
            },
            author: None,
            published_ms: None,
            target: None,
        };
        (!of_it.is_empty()).then(|| CommunityResponse::Ids {
            epoch: self.epoch(),
            records: (of_it.iter().filter(|(_, seq)| *seq > after))
                .map(entry)
                .collect(),
            more: false,
        })
    }

    /// The reactions above `record`, nearest first, a page of them.
    fn path(&self, record: &ObjectId) -> CommunityResponse {
        let flood = &self.flood;
        let mut records = Vec::new();
        let mut more = false;
        let mut at = flood.place.get(record).copied();
        while let Some(above) = at
            .and_then(|n| flood.all[n].parent)
            .and_then(|p| flood.place.get(&p).copied())
        {
            if records.len() == MAX_THREAD_PAGE {
                more = true;
                break;
            }
            records.push(self.entry(above));
            at = Some(above);
        }
        CommunityResponse::Ids {
            epoch: self.epoch(),
            records,
            more,
        }
    }

    /// Those of `ids` that are the flood's, each reply with its text
    /// beside it, up to a page's bytes; and the others as Alice's node
    /// answers for them.
    async fn get(&self, community: CommunityId, ids: &[ObjectId]) -> CommunityResponse {
        let flood = &self.flood;
        let (mut records, mut beside) = (Vec::new(), Vec::new());
        let mut others = Vec::new();
        let mut bytes = 0;
        let withheld = self.withholds.lock().unwrap().clone();
        for id in ids.iter().filter(|id| !withheld.contains(id)) {
            if let Some((_, obj)) = flood.others.iter().find(|(_, obj)| obj.id() == *id) {
                let alone = |obj: &SignedObject| flood.alone.contains(&obj.id());
                if !records.is_empty() && records.iter().chain([obj]).any(alone) {
                    break;
                }
                records.push(obj.clone());
                continue;
            }
            let found = match (flood.place.get(id), flood.declarations.get(id)) {
                (Some(n), _) => {
                    let drop = &flood.all[*n];
                    let text = deletes(&drop.reply).is_none().then_some(&drop.text);
                    Some((&drop.reply, text))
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
            bytes += serde_json::to_string(record).unwrap().len();
            records.push(record.clone());
            if let Some(text) = text {
                bytes += text.bytes();
                beside.push(Beside {
                    record: *id,
                    delete: flood.deletes.get(id).cloned(),
                    post: None,
                    text: Some(text.clone()),
                    withdrawal: None,
                });
            }
        }
        if !others.is_empty() {
            let req = CommunityRequest::Get {
                community,
                ids: others,
            };
            if let CommunityResponse::Records {
                records: theirs,
                beside: mut with,
            } = self.pass_on(&req).await
            {
                for b in &mut with {
                    if let Some(withdrawal) = flood.withdrawals.get(&b.record) {
                        b.withdrawal = Some(withdrawal.clone());
                    }
                }
                records.extend(theirs);
                beside.extend(with);
            }
        }
        CommunityResponse::Records { records, beside }
    }

    /// Alice's node's answer to `req`.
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
        write!(f, "Mallory's peer")
    }
}

impl ProtocolHandler for Mallory {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        while let Ok((mut send, mut recv)) = conn.accept_bi().await {
            let Ok(req) = read_frame::<_, CommunityRequest>(&mut recv).await else {
                break;
            };
            let kind = match &req {
                CommunityRequest::Ids { .. } => "ids",
                CommunityRequest::Get { .. } => "get",
                CommunityRequest::Path { .. } => "path",
                _ => "other",
            };
            self.asked.lock().unwrap().push(kind);
            if self
                .ends_on
                .lock()
                .unwrap()
                .take_if(|k| *k == kind)
                .is_some()
            {
                conn.close(0u32.into(), b"not today");
                break;
            }
            let answer = match &req {
                CommunityRequest::Ids {
                    scope: Scope::Discussion,
                    after,
                    epoch,
                    ..
                } => self.list(if *epoch == self.epoch() { *after } else { 0 }),
                CommunityRequest::Path { record, .. } if self.flood.place.contains_key(record) => {
                    self.path(record)
                }
                CommunityRequest::Get { community, ids } => self.get(*community, ids).await,
                CommunityRequest::Ids {
                    scope,
                    after,
                    epoch,
                    ..
                } => {
                    let after = if *epoch == self.epoch() { *after } else { 0 };
                    match self.list_of(*scope, after) {
                        Some(list) => list,
                        None => self.pass_on(&req).await,
                    }
                }
                CommunityRequest::Path { .. } | CommunityRequest::Thread { .. } => {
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
