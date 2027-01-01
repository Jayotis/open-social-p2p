//! What a node holds and shows at a day's end, read through the node's
//! own answers and its list of live records, and the register of every
//! record a node of the run stored (`records.jsonl`).
//!
//! **Agreement is judged between nodes that hold the same relevant
//! evidence** (the plan's aim 2). So a node's line carries, for each
//! reply it holds, a short hash of that evidence as the node holds it:
//! the replies above it up to the post and whether the node knows each
//! deleted, whether it knows the reply itself deleted, the vouchers it
//! names, and the thread's placements, withdrawals, closures and
//! reopenings and whether the node knows the post deleted.
//!
//! A node keeps no delete among its live records: it keeps a mark that
//! the thing is deleted (`Node::community_deletes_known`), which is what
//! a line lists.
//! Two nodes with the same hash for a reply must give the same answer for
//! it; two with different hashes aren't compared.
//!
//! A thread's lines are written when what the node holds of it, or says
//! of it, changed since its last line: the judge carries a thread
//! forward from the last line it has.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::Arc,
};

use anyhow::Result;
use iroh::EndpointId;
use osp_node::{Node, StoredRecords};
use osp_proto::{
    ObjectId, Payload, SignedObject,
    community::{CommunityBody, CommunityId, thread_id},
    placement::Authority,
    rpc::{ClientRequest, ClientResponse, PostState},
    standing::IssuerBasis,
};
use serde::{Deserialize, Serialize};

use crate::standing::Lines;

/// A community record, as `records.jsonl` lists it, by its number `n` in
/// the order the harness first saw them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rec {
    pub n: u32,
    pub id: String,
    pub kind: String,
    pub community: String,
    pub author: String,
    pub published_ms: i64,
    /// The thread it's in, as a reply or a closure names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// A reply's parent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// What it names: a placement's or a sponsorship's post, a delete's
    /// object, a receipt's or a withdrawal's placement, a reopening's
    /// closure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<String>,
    /// A voucher's subject, a sponsorship's author, a sponsored
    /// placement's sponsor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// The vouchers its basis names: a reply's, a receipt's, a voucher's,
    /// and since 2026-12-31 a sponsorship's and a Writer recognition's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vouchers: Vec<String>,
    /// Its basis is founding standing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub founding: bool,
    /// A reply with no basis: emoji only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_basis: bool,
    /// A delete that carries its proof: another's node carried it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub carried: bool,
    /// The record's signed bytes.
    pub bytes: u32,
    /// What it takes of a node's room by itself, without a text or a post
    /// beside it ([`room_bytes`]). None in a register from before
    /// 2026-12-31.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_bytes: Option<u32>,
}

/// What the record `obj` takes of a node's room by itself: all of it
/// written out as it's kept and sent, with its signature and the
/// certificate of the key that signed it. Measured from the record, and
/// never asked of a node.
pub(super) fn room_bytes(obj: &SignedObject) -> Result<u32> {
    Ok(serde_json::to_string(obj)?.len() as u32)
}

/// Every record a node of the run stored, by ID, and the post each
/// thread starts from.
///
/// A record is entered as a line first names it, read from the node that
/// holds it ([`Register::of`]), or else from what the nodes hand over as
/// they store it ([`Register::stored`], entered with every
/// [`Register::flush`]). Without the second a record that came and went
/// between two day's ends was never entered: a receipt that gave its
/// place to one with a lower ID, on every node that had it. A credited
/// day may rest on that receipt alone, and the judge of credited work
/// (`credited`) then has nothing to say what stood behind it.
pub struct Register {
    out: Lines,
    by_id: HashMap<ObjectId, Rec>,
    /// A thread's name to its post.
    posts: HashMap<String, ObjectId>,
    stored: Arc<StoredRecords>,
}

impl Register {
    pub fn create(path: &std::path::Path) -> Result<Self> {
        Self::fed_by(path, Arc::default())
    }

    /// The same, for nodes that were given `stored` before the register
    /// was made (`SimSettings::stored_records`).
    pub fn fed_by(path: &std::path::Path, stored: Arc<StoredRecords>) -> Result<Self> {
        Ok(Self {
            out: Lines::create(path)?,
            by_id: HashMap::new(),
            posts: HashMap::new(),
            stored,
        })
    }

    /// Where the run's nodes hand over each record they store: the
    /// `SimSettings::stored_records` of every one of them.
    pub fn stored(&self) -> Arc<StoredRecords> {
        self.stored.clone()
    }

    /// A register that begins with what `records.jsonl` at `from` holds,
    /// writing to `path`: a copy's.
    pub fn continued(from: &std::path::Path, path: &std::path::Path) -> Result<Self> {
        let mut register = Self::create(path)?;
        for rec in crate::standing::read_lines::<Rec>(from)? {
            let id: ObjectId = rec.id.parse()?;
            register.out.put(&rec)?;
            register.note_thread(&rec);
            register.by_id.insert(id, rec);
        }
        Ok(register)
    }

    fn note_thread(&mut self, rec: &Rec) {
        if rec.kind == "placement"
            && let (Some(post), Ok(community)) = (&rec.names, rec.community.parse::<CommunityId>())
            && let Ok(post) = post.parse::<ObjectId>()
        {
            self.posts
                .insert(thread_id(&community, &post).to_string(), post);
        }
    }

    pub fn get(&self, id: &ObjectId) -> Option<&Rec> {
        self.by_id.get(id)
    }

    /// Enters what the nodes stored since the last call and isn't here
    /// yet, and writes everything out.
    pub fn flush(&mut self) -> Result<()> {
        for obj in self.stored.take() {
            self.enter(&obj.id(), &obj)?;
        }
        self.out.flush()
    }

    /// The record `id`, which `node` holds: read from it and written to
    /// the register if it's new there.
    pub fn of(&mut self, node: &Node, id: &ObjectId) -> Result<Option<&Rec>> {
        if !self.by_id.contains_key(id) {
            let Some(obj) = node.community_record(id)? else {
                return Ok(None);
            };
            self.enter(id, &obj)?;
        }
        Ok(self.by_id.get(id))
    }

    /// Writes the community record `obj` to the register, if it's new
    /// there.
    pub(super) fn enter(&mut self, id: &ObjectId, obj: &SignedObject) -> Result<()> {
        if !self.by_id.contains_key(id) {
            let Ok(Payload::Community(record)) = obj.stored_payload() else {
                return Ok(());
            };
            let mut rec = Rec {
                n: self.by_id.len() as u32,
                id: id.to_string(),
                kind: record.body.kind().to_string(),
                community: record.community.map_or_else(
                    || CommunityId::of_founding(*id).to_string(),
                    |c| c.to_string(),
                ),
                author: record.actor.to_string(),
                published_ms: osp_proto::parse_rfc3339_ms(&record.published).unwrap_or(0),
                bytes: obj.payload_bytes().len() as u32,
                room_bytes: Some(room_bytes(obj)?),
                ..Rec::default()
            };
            let basis = |rec: &mut Rec, basis: &IssuerBasis| {
                rec.founding = matches!(basis, IssuerBasis::Founding);
                rec.vouchers = basis.vouchers().iter().map(|v| v.to_string()).collect();
            };
            match &record.body {
                CommunityBody::Reply(r) => {
                    rec.thread = Some(r.thread.to_string());
                    rec.parent = r.parent.map(|p| p.to_string());
                    match &r.basis {
                        Some(b) => basis(&mut rec, b),
                        None => rec.no_basis = true,
                    }
                }
                CommunityBody::Delete(d) => {
                    rec.names = Some(d.object.to_string());
                    rec.carried = d.proof.is_some();
                }
                CommunityBody::Placement(p) => {
                    rec.names = Some(p.post.to_string());
                    if let Authority::Sponsorship { sponsor, .. } = &p.authority {
                        rec.subject = Some(sponsor.to_string());
                    }
                }
                CommunityBody::Receipt(r) => {
                    rec.names = Some(r.placement.to_string());
                    basis(&mut rec, &r.member_basis);
                }
                CommunityBody::PlacementWithdrawal(w) => {
                    rec.names = Some(w.placement.to_string());
                }
                CommunityBody::ThreadClosure(c) => rec.thread = Some(c.thread.to_string()),
                CommunityBody::ThreadReopening(r) => rec.names = Some(r.closure.to_string()),
                CommunityBody::MembershipVoucher(v) => {
                    rec.subject = Some(v.subject.to_string());
                    basis(&mut rec, &v.issuer_basis);
                }
                CommunityBody::Sponsorship(s) => {
                    rec.names = Some(s.post.to_string());
                    rec.subject = Some(s.author.to_string());
                    basis(&mut rec, &s.member_basis);
                }
                CommunityBody::WriterRecognition(r) => {
                    rec.subject = Some(r.subject.to_string());
                    basis(&mut rec, &r.member_basis);
                }
                _ => {}
            }
            self.out.put(&rec)?;
            self.note_thread(&rec);
            self.by_id.insert(*id, rec);
        }
        Ok(())
    }

    /// The post whose thread `rec` belongs to, if the register can tell:
    /// through the thread a reply or a closure names, the placement a
    /// receipt or a withdrawal names, the closure a reopening names, or
    /// what a delete deletes.
    pub fn post_of(&self, rec: &Rec) -> Option<ObjectId> {
        self.post_within(rec, 4)
    }

    fn post_within(&self, rec: &Rec, steps: usize) -> Option<ObjectId> {
        if let Some(thread) = &rec.thread {
            return self.posts.get(thread).copied();
        }
        let named: ObjectId = rec.names.as_ref()?.parse().ok()?;
        match rec.kind.as_str() {
            "placement" => Some(named),
            "receipt" | "placement_withdrawal" | "thread_reopening" | "delete" if steps > 0 => {
                match self.by_id.get(&named) {
                    Some(target) => self.post_within(target, steps - 1),
                    // A delete of the post itself, carried in.
                    None if rec.kind == "delete" => {
                        self.posts.values().any(|p| *p == named).then_some(named)
                    }
                    None => None,
                }
            }
            _ => None,
        }
    }
}

/// One placement of a thread's post, as the node says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementSeen {
    pub placement: String,
    pub published_ms: i64,
    pub confirmed: bool,
    pub shown: bool,
    pub receipts: u32,
}

/// A reply the node holds or shows: its number in the register; what the
/// node shows of it (`SHOWN`, `TEXT`), whether it's among its live records
/// (`LIVE`), whether it holds its author's delete
/// (`DELETED`: the node knows it deleted) and whether the node's answer puts it under another parent
/// than its record names (`MOVED`); how the node says its author stood (0
/// newcomer, 1 vouched, 2 member, 9 not said); and the hash of the
/// evidence the node holds for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplySeen(pub u32, pub u8, pub u8, pub u32);

pub const SHOWN: u8 = 1;
pub const TEXT: u8 = 2;
pub const DELETED: u8 = 4;
pub const MOVED: u8 = 8;
pub const LIVE: u8 = 16;

/// A thread as a node holds and shows it at a day's end.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSeen {
    pub post: String,
    /// A hash of every record of the thread the node holds and of what it
    /// says of the thread: a line is written when it changes.
    pub held: String,
    /// A hash of the thread's own evidence: its placements, withdrawals,
    /// closures, reopenings and deletes of the post, as held.
    pub evidence: String,
    pub placements: Vec<PlacementSeen>,
    /// The register's numbers of the receipts, closures, reopenings and
    /// withdrawals it holds.
    pub receipts: Vec<u32>,
    pub closings: Vec<u32>,
    pub withdrawals: Vec<u32>,
    /// The node knows the post deleted.
    pub post_gone: bool,
    /// The replies of the thread the node knows deleted, by their
    /// numbers, held or not.
    pub deleted: Vec<u32>,
    /// Where the node says the post stands: `shown`, `not_shown`,
    /// `withdrawn`, `deleted`; none if it holds no placement of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    pub closed: bool,
    /// What the node says of the thread's missing parts (6.0h, amended
    /// 2026-12-29); none in a run written before the amendment was
    /// built, which has `part_unkept`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub says: Option<Says>,
    /// In a run written before the amendment was built: the node said
    /// earlier replies of it aren't kept here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_unkept: Option<bool>,
    pub replies: Vec<ReplySeen>,
}

/// What a node says of a thread's missing parts: how many replies it
/// knows are missing, and what it can't know.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Says {
    /// Replies it held, let go for room and doesn't hold again.
    pub missing: u32,
    /// The thread began at or before the date it keeps replies since.
    pub earlier: bool,
    /// Members' replies of it went, and it no longer knows which.
    pub members_uncertain: bool,
    /// The same of newcomers'.
    pub newcomers_uncertain: bool,
}

impl ThreadSeen {
    /// Whether the node says anything of the thread's missing parts.
    pub fn says_something(&self) -> bool {
        self.part_unkept == Some(true)
            || self.says.is_some_and(|s| {
                s.missing > 0 || s.earlier || s.members_uncertain || s.newcomers_uncertain
            })
    }
}

fn short(parts: impl IntoIterator<Item = impl AsRef<[u8]>>) -> blake3::Hash {
    let mut h = blake3::Hasher::new();
    for p in parts {
        h.update(p.as_ref());
        h.update(b"|");
    }
    h.finalize()
}

fn hex8(h: &blake3::Hash) -> String {
    h.to_hex()[..16].to_string()
}

fn word(h: &blake3::Hash) -> u32 {
    u32::from_le_bytes(h.as_bytes()[..4].try_into().unwrap_or([0; 4]))
}

/// The records of one thread a node holds, by kind.
#[derive(Default)]
struct Held {
    placements: BTreeSet<ObjectId>,
    receipts: BTreeSet<ObjectId>,
    withdrawals: BTreeSet<ObjectId>,
    closings: BTreeSet<ObjectId>,
    replies: BTreeSet<ObjectId>,
    /// The node knows the post deleted, and these replies.
    post_gone: bool,
    deleted: BTreeSet<ObjectId>,
}

/// A node's threads with what it holds of each, the vouchers it holds,
/// its live records, and the deletes no thread could be found for.
type HeldHere = (BTreeMap<ObjectId, Held>, BTreeSet<ObjectId>, usize, u64);

/// What `node` holds of `community`, by thread, its live vouchers, its
/// live records, and the deletes it knows that the register can put in
/// no thread. Every live record is in the register after it.
fn held_by_thread(
    node: &Node,
    community: &CommunityId,
    register: &mut Register,
) -> Result<HeldHere> {
    let live = node.community_live(community)?;
    for id in &live {
        register.of(node, id)?;
    }
    let mut threads: BTreeMap<ObjectId, Held> = BTreeMap::new();
    let mut vouchers = BTreeSet::new();
    for id in &live {
        let Some(rec) = register.get(id) else {
            continue;
        };
        if rec.kind == "membership_voucher" {
            vouchers.insert(*id);
            continue;
        }
        let Some(post) = register.post_of(rec) else {
            continue;
        };
        let held = threads.entry(post).or_default();
        match rec.kind.as_str() {
            "placement" => held.placements.insert(*id),
            "receipt" => held.receipts.insert(*id),
            "placement_withdrawal" => held.withdrawals.insert(*id),
            "thread_closure" | "thread_reopening" => held.closings.insert(*id),
            "reply" => held.replies.insert(*id),
            _ => false,
        };
    }
    let mut unplaced = 0;
    for (target, post, delete) in node.community_deletes_known(community)? {
        // The delete itself, for when it reached each node.
        if let Some(delete) = delete.and_then(|d| d.parse::<ObjectId>().ok()) {
            register.of(node, &delete)?;
        }
        if post {
            match register.posts.get(&target).copied() {
                Some(of) => threads.entry(of).or_default().post_gone = true,
                None => unplaced += 1,
            }
            continue;
        }
        let known = target
            .parse::<ObjectId>()
            .ok()
            .and_then(|id| Some((id, register.get(&id)?)))
            .and_then(|(id, rec)| Some((id, rec.kind == "reply", register.post_of(rec)?)));
        match known {
            Some((id, true, of)) => {
                threads.entry(of).or_default().deleted.insert(id);
            }
            // A delete of a placement: the post's author deleted the post.
            Some((_, false, of)) => threads.entry(of).or_default().post_gone = true,
            None => unplaced += 1,
        }
    }
    Ok((threads, vouchers, live.len(), unplaced))
}

/// The lines a node's day takes for `community`: each thread that changed
/// since `last`, which is brought up to date. `posts` are the posts the
/// harness placed there, read whether or not the node holds anything of
/// them yet: a thread the node holds nothing of has no line.
pub async fn threads_of(
    node: &Node,
    community: &CommunityId,
    register: &mut Register,
    last: &mut HashMap<ObjectId, String>,
) -> Result<(Vec<ThreadSeen>, usize, u64)> {
    let (threads, vouchers, live, unplaced) = held_by_thread(node, community, register)?;
    let mut lines = Vec::new();
    for (post, held) in &threads {
        let ids = |set: &BTreeSet<ObjectId>| set.iter().map(|i| i.to_string()).collect::<Vec<_>>();
        let numbers = |set: &BTreeSet<ObjectId>| -> Vec<u32> {
            set.iter()
                .filter_map(|i| register.get(i).map(|r| r.n))
                .collect()
        };
        // What the node says of the thread.
        let (placements, state, closed) = match node
            .handle(ClientRequest::CommunityPlacements {
                community: *community,
                post: *post,
            })
            .await
        {
            ClientResponse::Placements {
                placements,
                post,
                closed,
                ..
            } => (
                placements
                    .into_iter()
                    .map(|p| PlacementSeen {
                        placement: p.placement.to_string(),
                        published_ms: p.published_ms,
                        confirmed: p.confirmed,
                        shown: p.shown,
                        receipts: p.receipts,
                    })
                    .collect::<Vec<_>>(),
                post.map(|s| {
                    match s {
                        PostState::Shown => "shown",
                        PostState::NotShown => "not_shown",
                        PostState::Withdrawn => "withdrawn",
                        PostState::Deleted => "deleted",
                    }
                    .to_string()
                }),
                closed,
            ),
            _ => (Vec::new(), None, false),
        };
        let said = format!("{placements:?}{state:?}{closed}");
        let all = short(
            [
                ids(&held.placements),
                ids(&held.receipts),
                ids(&held.withdrawals),
                ids(&held.closings),
                ids(&held.replies),
                ids(&held.deleted),
                vec![format!("{}{said}", held.post_gone)],
            ]
            .concat(),
        );
        let all = hex8(&all);
        // What the node shows of the thread's replies, and whether it
        // says earlier ones aren't kept. Asked before the thread is
        // found unchanged: a reply that came and went for room within
        // the day leaves what the node holds as it was, and what it says
        // of the thread isn't. Left out, the judge read the day before's
        // answer for it.
        let (shown, says) = match node
            .handle(ClientRequest::CommunityThread {
                community: *community,
                post: *post,
            })
            .await
        {
            ClientResponse::CommunityThread { replies, reading } => (
                replies
                    .into_iter()
                    .map(|r| (r.reply, (r.parent, r.standing, r.text.is_some())))
                    .collect::<HashMap<_, _>>(),
                Says {
                    missing: reading.missing,
                    earlier: reading.earlier,
                    members_uncertain: reading.members_uncertain,
                    newcomers_uncertain: reading.newcomers_uncertain,
                },
            ),
            _ => (HashMap::new(), Says::default()),
        };
        let seen = format!("{all}{says:?}");
        if last.get(post) == Some(&seen) {
            continue;
        }
        let evidence = short(
            [
                ids(&held.placements),
                ids(&held.withdrawals),
                ids(&held.closings),
                vec![held.post_gone.to_string()],
            ]
            .concat(),
        );
        let mut replies = Vec::new();
        // What it holds live, and what it shows that isn't: a deleted
        // reply's place, kept for what answered it.
        let mut listed: BTreeSet<ObjectId> = held.replies.clone();
        listed.extend(shown.keys().copied());
        for id in &listed {
            let Some(rec) = register.get(id) else {
                continue;
            };
            // The evidence for this reply: what's above it, with the
            // deletes held of each, its own, and the vouchers it names.
            let mut parts = vec![evidence.to_hex().to_string()];
            let mut above = rec.parent.clone();
            let mut steps = 0;
            while let Some(parent) = above.take() {
                let Ok(pid) = parent.parse::<ObjectId>() else {
                    break;
                };
                let deleted = held.deleted.contains(&pid);
                let here = held.replies.contains(&pid);
                parts.push(format!("{parent}{here}{deleted}"));
                above = register.get(&pid).and_then(|r| r.parent.clone());
                steps += 1;
                if steps > 100_000 {
                    break;
                }
            }
            let deleted = held.deleted.contains(id);
            parts.push(format!("own{deleted}"));
            for v in &rec.vouchers {
                let here = v.parse::<ObjectId>().is_ok_and(|v| vouchers.contains(&v));
                parts.push(format!("{v}{here}"));
            }
            let mut flags = if held.replies.contains(id) { LIVE } else { 0 };
            let mut standing = 9;
            if let Some((parent, stood, text)) = shown.get(id) {
                flags |= SHOWN;
                if *text {
                    flags |= TEXT;
                }
                if parent.map(|p| p.to_string()) != rec.parent {
                    flags |= MOVED;
                }
                standing = match stood.as_str() {
                    "newcomer" => 0,
                    "vouched" => 1,
                    "member" => 2,
                    _ => 9,
                };
            }
            if deleted {
                flags |= DELETED;
            }
            replies.push(ReplySeen(rec.n, flags, standing, word(&short(parts))));
        }
        lines.push(ThreadSeen {
            post: post.to_string(),
            held: all.clone(),
            evidence: hex8(&evidence),
            placements,
            receipts: numbers(&held.receipts),
            closings: numbers(&held.closings),
            withdrawals: numbers(&held.withdrawals),
            post_gone: held.post_gone,
            deleted: numbers(&held.deleted),
            state,
            closed,
            says: Some(says),
            part_unkept: None,
            replies,
        });
        last.insert(*post, seen);
    }
    // A thread the node held and holds nothing of any more.
    let gone: Vec<ObjectId> = last
        .keys()
        .filter(|p| !threads.contains_key(p))
        .copied()
        .collect();
    for post in gone {
        last.remove(&post);
        lines.push(ThreadSeen {
            post: post.to_string(),
            ..ThreadSeen::default()
        });
    }
    Ok((lines, live, unplaced))
}

/// What a round's pulls did, summed (`osp_node::community::Pulled`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulledSum {
    pub listed: u64,
    pub fetched: u64,
    pub stored: u64,
    pub passed_by: u64,
    /// Pulls made of a peer. Not in runs from before 2026-12-28.
    #[serde(default)]
    pub pulls: u64,
    /// Those that stopped on an error of any kind.
    pub failed: u64,
    /// Of the failed, those that stopped on a wait that ran out. Not in
    /// runs from before 2026-12-28.
    #[serde(default)]
    pub timed_out: u64,
    /// Of those that timed out, the pulls of a node the harness had
    /// switched off or taken out as the round ran: they say nothing of
    /// the machine. Not in runs from before 2026-12-29.
    #[serde(default)]
    pub timed_out_off: u64,
    pub path_pages: u64,
    pub false_hints: u64,
    pub tombstones: u64,
}

impl PulledSum {
    /// `off` is the media endpoints of the nodes the harness had off
    /// while the round ran.
    pub fn add(&mut self, p: &osp_node::community::Pulled, off: &HashSet<EndpointId>) {
        self.listed += p.listed as u64;
        self.fetched += p.fetched as u64;
        self.stored += p.stored as u64;
        self.passed_by += p.passed_by as u64;
        self.pulls += p.pulls as u64;
        self.failed += p.failed as u64;
        self.timed_out += p.timed_out as u64;
        self.timed_out_off += p.timed_out_of.iter().filter(|e| off.contains(*e)).count() as u64;
        self.path_pages += p.path_pages as u64;
        self.false_hints += p.false_hints as u64;
        self.tombstones += p.tombstones as u64;
    }
}

/// A community as a node holds it at a day's end.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunitySeen {
    pub community: String,
    /// Its subscription: `active`, `paused` and so on, and what the node
    /// tells its owner is wrong.
    pub state: String,
    pub problems: Vec<String>,
    pub behind: bool,
    /// Bytes of its records, and of the essential ones among them.
    pub records_bytes: u64,
    pub essential_bytes: u64,
    /// Of `records_bytes`, what its discussion holds.
    pub discussion_bytes: u64,
    /// Bytes of files held, the community's share of the node's room, and
    /// the files.
    pub held_bytes: u64,
    pub share_bytes: u64,
    pub files: u64,
    /// What the community may grow to on the node as its budget stands,
    /// records and files together.
    #[serde(default)]
    pub room_bytes: u64,
    /// Live records.
    pub live: usize,
    /// Deletes the node knows whose reply the harness never saw: none,
    /// in a world where the harness writes every reply.
    pub deletes_unplaced: u64,
    /// Identities the node's walk finds a valid voucher for, with how
    /// many issuers each.
    pub vouched: BTreeMap<String, usize>,
    /// The threads that changed since the last line.
    pub threads: Vec<ThreadSeen>,
}

/// A node's day, as `days.jsonl` lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayLine {
    /// A copy's first line: what the node held as the copy began, the
    /// day before its first. Nothing in it is judged or counted; what
    /// the copy's days change is read against it.
    #[serde(default)]
    pub start: bool,
    pub day: i64,
    pub at_ms: i64,
    pub online: bool,
    pub rounds: u64,
    /// Wall time of its rounds, in all and the longest.
    pub round_ms: u64,
    pub round_ms_max: u64,
    pub restarts: u64,
    pub pulled: PulledSum,
    /// What its pulls received, in the bytes of its peers' answers:
    /// lists, paths and the answers that carry records.
    #[serde(default)]
    pub received: osp_node::community::PullReceived,
    /// What its database did in the day's rounds, for its own pulls and
    /// for the peers that asked it: statements run, and steps of SQLite's
    /// engine. None where the run didn't count them
    /// (`Settings::count_statements`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<(u64, u64)>,
    pub events: u64,
    pub event_bytes: u64,
    pub gone: u64,
    /// Rounds after which the date it lists its community's discussion
    /// after (its horizon) stood later than before the round, and rounds
    /// after which it stood earlier: it moves on when replies go for
    /// room and back when the node has room again.
    #[serde(default)]
    pub horizon_on: u64,
    #[serde(default)]
    pub horizon_back: u64,
    /// Rows of its tables for replies, tombstones and what waits, over
    /// every community.
    pub replies: u64,
    pub tombstones: u64,
    pub pending: u64,
    /// The most that waited after any round of the day: on the node, and
    /// in the community with the most.
    #[serde(default)]
    pub pending_most: (u64, u64),
    /// Rows in all its community tables together, the node's own two
    /// settings rows aside (`community_state`, `community_vouching`):
    /// none on a visitor's node. And what its visits hold: communities,
    /// records, bytes.
    pub community_rows: u64,
    pub visits: (u64, u64, u64),
    /// Its database, and its home.
    pub db_bytes: u64,
    pub home_bytes: u64,
    pub communities: Vec<CommunitySeen>,
}

/// A node's hour, as `hours.jsonl` lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HourLine {
    pub at_ms: i64,
    pub online: bool,
    /// What waits on the node, over every community.
    pub pending: u64,
    pub communities: Vec<HourSeen>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HourSeen {
    pub community: String,
    /// The media endpoints of the peers it can reach there.
    pub peers: Vec<String>,
    pub behind: bool,
    pub active: bool,
    /// The date the node lists the community's discussion after, its
    /// horizon: none on a founder's node, or before its first pull.
    #[serde(default)]
    pub horizon_ms: Option<i64>,
    /// Bytes of the community's records here, of its discussion among
    /// them, of the owner's own replies among those (which give way to
    /// nothing), and what the community may grow to on the node as its
    /// budget stands, records and files together.
    #[serde(default)]
    pub records_bytes: u64,
    #[serde(default)]
    pub discussion_bytes: u64,
    #[serde(default)]
    pub own_bytes: u64,
    /// Of its discussion, the replies that could give way to another
    /// record: all but the owner's own and the ones above hers, which
    /// stay with them. Added up from the replies themselves, not read
    /// from the totals the node's budget goes by.
    #[serde(default)]
    pub gives_bytes: u64,
    /// The room for records it had when its lists were last started
    /// over for room, or the least it has had since. None if they
    /// weren't since the node started. The node's own figure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tried_bytes: Option<u64>,
    /// Whether it was behind before the node's last round began. A node
    /// that fell behind in that round's pulls hasn't had a round to try
    /// its room in. None in a run's files from before this was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind_before: Option<bool>,
    #[serde(default)]
    pub room_bytes: u64,
}

/// Rows of `table` on `node`.
pub fn rows(node: &Node, table: &str) -> u64 {
    node.community_table_rows()
        .ok()
        .and_then(|rows| rows.into_iter().find(|(name, _)| name == table))
        .map_or(0, |(_, n)| n)
}

#[cfg(test)]
mod tests {
    use osp_proto::{
        PublicKey, SecretKey,
        community::CommunityRecord,
        sponsorship::{Sponsorship, WriterBasis},
        writer::{ModeratorBasis, WriterRecognition},
    };

    use super::*;

    /// The register has the basis that a sponsorship or a recognition names
    /// for its signer. The judge reads that from here, and never from what a
    /// node made of it.
    #[test]
    fn a_record_is_entered_with_the_basis_it_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("records.jsonl");
        let mut register = Register::create(&path).unwrap();
        let key = |n: u8| SecretKey::from_bytes(&[n; 32]);
        let (kim, ned) = (key(3), key(4));
        let id = |name: &str| ObjectId::of(name.as_bytes());
        let mut enter = |by: &SecretKey, body: CommunityBody| -> Rec {
            let record = CommunityRecord {
                actor: by.public(),
                published: "2026-12-30T12:00:00.000Z".into(),
                community: Some(CommunityId::of_founding(id("the founding record"))),
                body,
            };
            let obj = SignedObject::sign(by, &Payload::Community(record)).unwrap();
            register.enter(&obj.id(), &obj).unwrap();
            register.get(&obj.id()).unwrap().clone()
        };
        let theirs = vec![id("alice's for kim"), id("bob's for kim")];
        let vouched = || IssuerBasis::Vouchers {
            vouchers: theirs.clone(),
        };
        let says = |ids: &[ObjectId]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        let who = |key: PublicKey| Some(key.to_string());

        let sponsorship = enter(
            &kim,
            CommunityBody::Sponsorship(Sponsorship {
                post: id("a post"),
                author: ned.public(),
                writer_basis: WriterBasis::Founding,
                member_basis: vouched(),
            }),
        );
        assert_eq!(sponsorship.vouchers, says(&theirs));
        assert!(!sponsorship.founding);
        assert_eq!(sponsorship.names, Some(id("a post").to_string()));
        assert_eq!(sponsorship.subject, who(ned.public()));
        let mut recognized = |member_basis| {
            let moderator_basis = ModeratorBasis::Founding;
            let subject = ned.public();
            enter(
                &kim,
                CommunityBody::WriterRecognition(WriterRecognition {
                    subject,
                    moderator_basis,
                    member_basis,
                }),
            )
        };
        let recognition = recognized(vouched());
        assert_eq!(recognition.vouchers, says(&theirs));
        assert_eq!(recognition.subject, who(ned.public()));
        let by_founding = recognized(IssuerBasis::Founding);
        assert!(by_founding.founding && by_founding.vouchers.is_empty());

        // And its file says the same.
        register.flush().unwrap();
        let read = crate::standing::read_lines::<Rec>(&path).unwrap();
        assert_eq!(read, [sponsorship, recognition, by_founding]);
    }
}
