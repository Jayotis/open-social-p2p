//! Credited work in a world of threads, verified apart from the node's
//! word (`docs/testing/p12-threads.md`, "Before formal acceptance").
//!
//! The plan's mark is that no day's work is credited for a record no
//! recognized member's standing is behind (ADR 0049, 6.0i). The judge of
//! this stage read it from what each node logged of work noted and days
//! credited: the node's own account of what it decided. This follows
//! each credited day to its evidence instead, with stage 5.6's judge of
//! crediting (`standing::judge`), which never asks a node whether work
//! qualifies. What a node logs that it found of a record is one of the facts,
//! and no day is verified by that alone:
//!
//! - **The facts** are the receiver's, as there: what it asked for of
//!   which endpoint, what came and what became of it, and the signed
//!   assignment it kept, whose signature and binding are checked again
//!   here.
//! - **The world's description** is this harness's: its nodes and their
//!   endpoints, who signed each record (the register) and wrote each
//!   file, when each node was there, and what stands behind each record
//!   ([`read_register`]). Mallory's nodes are in no list of nodes, so a
//!   day credited through one of their endpoints names an identity the
//!   world doesn't.
//! - **The rule added** for this stage is the mark's: a day whose every
//!   record asked for, lacked and stored from its endpoint is one no
//!   member stands behind is wrongly credited.
//!
//! **A credited day gets one of three verdicts.** *Verified:* the rules
//! allow it, and something it rests on is a record or a file the
//! description establishes as work. *Wrongly credited:* a rule forbids
//! it. *Unverified:* no rule forbids it, and everything it rests on is
//! something the description can't establish: a record the register
//! never saw, one whose basis names a voucher it never saw, a file the
//! harness didn't have written. Such a day isn't called wrong and isn't
//! called verified.
//!
//! **The register holds every record a node stored,** those that were
//! gone again within the hour included (`SimSettings::stored_records`).
//! Until 2026-12-30 it held what some node still had at a day's end, and
//! a day that rested on a receipt which gave its place to a lower ID was
//! unverified for that alone (`tests/threads_short_lived.rs`). A run made
//! before that keeps those days unverified: nothing it left behind says
//! what the receipt was.
//!
//! **A copy's first day.** A copy's own logs begin as it starts, after
//! the last round its world ran before it was kept, which is on the
//! copy's first UTC day. With its world's folder (`Described::before`)
//! each node's log is read from the world's first line, the world's up
//! to where it was kept and then the copy's, so every credit and every
//! row of the copy is judged as a whole run's are. Without it, a credit
//! of the first day that the copy's log alone doesn't allow is
//! unverified, and the rows of that day and earlier are not reconciled.
//!
//! Then **each node's tables** of credited days and their sources are
//! read from its home and compared with what its log leaves, both ways,
//! for every node of the run: a day or a source in a table that no
//! logged credit put there fails the mark, and one the log leaves that
//! the table hasn't is a disagreement. A home that can't be read, or
//! isn't there, is counted and never passed over.
//!
//! What this doesn't establish, as in stage 5.6: that the endpoint served
//! the record. A serving node logs no asker, so the receiver's log is the
//! only account of an answer. And of a node's database it reads the days
//! and their sources: assignments, blocks and what waits are judged from
//! the log alone.

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use iroh::PublicKey;
use osp_node::community::{Logged, StandingEvent};
use osp_proto::{
    ObjectId,
    community::CommunityId,
    standing::{
        self as rules, BasisShows, Evidence, IssuerBasis, Verdict, VoucherFacts, Walked,
        founding_until, recognized_at,
    },
};
use rusqlite::{Connection, OpenFlags};

use super::{Did, NodeInfo, Role, seen::Rec};
use crate::standing::{
    self,
    judge::{self, Cause, Judged, Reason, Rule},
    read_events,
};

/// What the harness knows of a run, for the judge of crediting.
pub struct Described<'a> {
    pub dir: &'a Path,
    pub nodes: &'a [NodeInfo],
    pub did: &'a [Did],
    pub recs: &'a [Rec],
    /// What stands behind each record of the register.
    pub read: &'a Read,
    /// The run's first moment and its end, on the test clock: a copy's
    /// are its own.
    pub start_ms: i64,
    pub end_ms: i64,
    /// A copy of a world.
    pub copy: bool,
    /// For a copy: the folder of the world it copies, whose logs hold
    /// what each node did before the copy began. None, or a folder that
    /// hasn't a node's log: that node is judged from the copy's log
    /// alone.
    pub before: Option<&'a Path>,
    /// The rule the run's nodes credited records by.
    pub rule: Rule,
    /// For a copy: the rule the nodes of the world it copies did.
    pub rule_before: Option<Rule>,
}

/// A day credited that the judge doesn't allow.
#[derive(Debug, Clone)]
pub struct Wrong {
    pub cause: Cause,
    pub says: String,
}

/// What following every credited day to its evidence found.
#[derive(Debug, Default)]
pub struct Verified {
    /// Credits logged with an endpoint from the run's first moment on:
    /// each one judged.
    pub credits: u64,
    /// Days credited that the rules allow, each once for its receiver,
    /// community, identity and day: the verified and the unverified.
    pub allowed_days: u64,
    /// Of those, the days with a credit that rests on a record or a file
    /// the description establishes as work.
    pub verified_days: u64,
    /// The others: allowed, and resting only on what the description
    /// can't establish. With the first of them, for a reader.
    pub unverified_days: u64,
    pub unverified: Vec<String>,
    /// In a copy judged without its world's logs: days of its first UTC
    /// day whose credit the copy's log alone doesn't allow. Unverified,
    /// not wrong: the evidence may lie before the log.
    pub before_log: u64,
    /// Whether every node of a copy was judged from its world's first
    /// line. True for a run that isn't a copy.
    pub from_the_start: bool,
    /// Wrongly credited days, each once, with how many credits made it.
    pub wrong: Vec<Wrong>,
    pub wrong_credits: u64,
    /// Days the rules allow that a receiver never credited, by how the
    /// plan of stage 5.6 reads the reason: participation, reported and
    /// never added to the wrongly credited.
    pub missed: BTreeMap<&'static str, u64>,
    /// Correct refusals among them: answers with a refused record, the
    /// worker's own content, a blocked endpoint.
    pub refusals: u64,
    /// Days no credit was due for, for want of evidence: a voucher that no
    /// walk found valid in time, or what came in one answer with one (ADR
    /// 0048, 5.1b). Nothing says that anything of it was bad.
    pub unshown: u64,
    /// Days of records that came from an endpoint of no node of the run,
    /// and were rightly credited to nobody: Mallory's nodes pass members'
    /// records on, and name no worker.
    pub from_no_node: u64,
    /// Where a receiver's log and the world disagree, or its log and the
    /// judge's model of its table.
    pub disagreements: Vec<String>,
    /// Records served, each time one came: those the description
    /// establishes as work, those it rules out, those the register holds
    /// and can't establish, and those the register never saw.
    pub served_established: u64,
    pub served_ruled_out: u64,
    pub served_unestablished: u64,
    pub served_unknown: u64,
    /// Nodes whose tables were read from their home and compared, and the
    /// days (rows) compared.
    pub tables_read: usize,
    pub table_rows: u64,
    /// Rows of a copy's first day and earlier, in a copy judged without
    /// its world's logs: read, and compared with nothing.
    pub rows_before_log: u64,
    /// Homes left unread: a write-ahead log beside the database holds
    /// what the file doesn't yet, and reading it would write beside it.
    pub tables_unread: usize,
    /// Nodes of the run with no home under its folder.
    pub homes_absent: usize,
    /// A day, or a day's source, in a node's table that its log never
    /// credited.
    pub unlogged: Vec<String>,
    /// A day, or a day's source, its log credited and never removed that
    /// its table hasn't.
    pub absent: Vec<String>,
}

/// What the register establishes of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behind {
    /// A recognized member's standing is behind it: carrying it is work.
    Member,
    /// None is, by the rule's own list (ADR 0049, 6.0i): carrying it is
    /// never work.
    NoMember,
    /// The register can't say.
    Unestablished,
}

/// What stands behind the register's records, read from the records
/// themselves.
#[derive(Debug, Default)]
pub struct Read {
    /// Established as work, by ID: records, and the files the harness
    /// had written, by hash.
    pub work: HashSet<String>,
    /// Never work, by ID: the rule's own list, and everything Mallory's
    /// nodes held.
    pub not_work: HashSet<String>,
    /// The register's records in neither.
    pub unestablished: u64,
}

/// One community's vouchers and founding standing, for the protocol's
/// walk (`osp_proto::standing::walk`).
struct Vouchers {
    by_id: HashMap<ObjectId, VoucherFacts>,
    admitted: BTreeSet<ObjectId>,
    founding: HashMap<PublicKey, (i64, i64)>,
    kept: RefCell<HashMap<ObjectId, Verdict>>,
}

impl Evidence for Vouchers {
    fn voucher(&self, id: &ObjectId) -> Option<VoucherFacts> {
        self.by_id.get(id).cloned()
    }

    fn admitted(&self, voucher: &VoucherFacts) -> bool {
        self.admitted.contains(&voucher.id)
    }

    fn founding(&self, identity: &PublicKey) -> Option<(i64, i64)> {
        self.founding.get(identity).copied()
    }

    fn kept(&self, id: &ObjectId) -> Option<Verdict> {
        self.kept.borrow().get(id).cloned()
    }
}

impl Vouchers {
    /// Every voucher walked back to founding standing, the earliest
    /// first: a basis names vouchers strictly earlier, so each walk finds
    /// what it names decided.
    fn walk_all(&self) {
        let mut ids: Vec<(i64, ObjectId)> = self
            .by_id
            .values()
            .map(|v| (v.published_ms, v.id))
            .collect();
        ids.sort_unstable();
        for (_, id) in ids {
            let (walked, reached) = rules::walk(&id, self, usize::MAX);
            let mut kept = self.kept.borrow_mut();
            kept.extend(reached);
            if let Walked::Done(v) = walked {
                kept.insert(id, v);
            }
        }
    }

    /// Whether the register shows `identity` a recognized member at `t`:
    /// founding standing then, or vouchers for it from enough issuers,
    /// each admitted, valid then and found valid by its walk.
    fn member_at(&self, identity: &PublicKey, t: i64) -> bool {
        let kept = self.kept.borrow();
        let counted: Vec<VoucherFacts> = self
            .by_id
            .values()
            .filter(|v| {
                v.subject == *identity
                    && v.published_ms <= t
                    && self.admitted.contains(&v.id)
                    && kept.get(&v.id) == Some(&Verdict::Valid)
            })
            .cloned()
            .collect();
        recognized_at(identity, t, self.founding(identity), &counted)
    }
}

/// The basis a record of the register names.
fn basis_of(r: &Rec) -> Option<IssuerBasis> {
    if r.founding {
        return Some(IssuerBasis::Founding);
    }
    let vouchers = r
        .vouchers
        .iter()
        .map(|v| v.parse().ok())
        .collect::<Option<Vec<ObjectId>>>()?;
    Some(IssuerBasis::Vouchers { vouchers })
}

/// What stands behind each record of the register, read from the records
/// themselves by the protocol's own rules, and never from what a node
/// made of them (ADR 0049, 6.0i; ADR 0048).
///
/// `founding`: each community's founding members, by the community's ID,
/// as the harness had the founding record written. Founding standing
/// runs from that record's date, which the register holds, for 30 days
/// and each member's stagger. `flood`: everything Mallory's nodes held.
/// `files`: the files the harness had written.
///
/// - **A reply** is a member's when its own basis shows its author a
///   recognized member at its date: founding standing then, or vouchers
///   for the author from two issuers, each walked back to founding
///   standing through the register. It is no member's when the basis
///   shows less with everything it names known, or it has none. With a
///   voucher the register never saw among those it names, and not enough
///   without it, the register can't say.
/// - **A declaration of participation** is never work.
/// - **A delete** is never work where the reply it deletes isn't, nor is a
///   carried delete signed by another key than its object's. Any other is
///   work when what it deletes is and its signer is a recognized member at
///   its date; one whose object the register doesn't know can't be
///   established.
/// - **A voucher** is work when its walk finds it valid and its period
///   admits it; **a receipt, a sponsorship or a Writer recognition** when
///   its basis shows its signer a member. A register from before 2026-12-31
///   doesn't have the last two's bases: they're read by their signer.
/// - **A placement** is work when its signer, or the sponsor it names,
///   is a recognized member at its date. **Any other record** is when its
///   signer is: a nomination, leaving or coming back, what takes a record
///   back or answers it, a closure, a reopening and, in tests alone, a note.
///   **A founding record** is work when the harness founded its community.
/// - **A file** is work when the harness had it written.
///
/// Everything else is unestablished, a kind that isn't named here too: no
/// rule calls a day that rests on it wrong, and it verifies none.
pub fn read_register(
    recs: &[Rec],
    founding: &HashMap<String, Vec<String>>,
    flood: impl Iterator<Item = String>,
    files: impl Iterator<Item = String>,
) -> Read {
    let mut by_community: HashMap<&str, Vouchers> = HashMap::new();
    for community in recs.iter().map(|r| r.community.as_str()) {
        by_community.entry(community).or_insert_with(|| Vouchers {
            by_id: HashMap::new(),
            admitted: BTreeSet::new(),
            founding: HashMap::new(),
            kept: RefCell::new(HashMap::new()),
        });
    }
    for r in recs {
        let Some(v) = by_community.get_mut(r.community.as_str()) else {
            continue;
        };
        match r.kind.as_str() {
            "membership_voucher" => {
                let facts = (|| {
                    Some(VoucherFacts {
                        id: r.id.parse().ok()?,
                        issuer: r.author.parse().ok()?,
                        subject: r.subject.as_ref()?.parse().ok()?,
                        published_ms: r.published_ms,
                        basis: basis_of(r)?,
                    })
                })();
                if let Some(facts) = facts {
                    v.by_id.insert(facts.id, facts);
                }
            }
            // The founding record is its community's ID, and its date is
            // the activation.
            "fixture_founding" if r.id == r.community => {
                let Ok(community) = r.community.parse::<CommunityId>() else {
                    continue;
                };
                for member in founding.get(&r.community).into_iter().flatten() {
                    if let Ok(member) = member.parse::<PublicKey>() {
                        let until = founding_until(&community, &member, r.published_ms);
                        v.founding.insert(member, (r.published_ms, until));
                    }
                }
            }
            _ => {}
        }
    }
    for v in by_community.values_mut() {
        v.admitted = rules::admitted(v.by_id.values());
        v.walk_all();
    }

    let by_id: HashMap<&str, &Rec> = recs.iter().map(|r| (r.id.as_str(), r)).collect();
    let member = |r: &Rec, who: &str| {
        by_community
            .get(r.community.as_str())
            .zip(who.parse::<PublicKey>().ok())
            .is_some_and(|(v, who)| v.member_at(&who, r.published_ms))
    };
    let shows = |r: &Rec| -> Option<BasisShows> {
        let v = by_community.get(r.community.as_str())?;
        Some(rules::basis_shows(
            &r.author.parse().ok()?,
            r.published_ms,
            &basis_of(r)?,
            v,
        ))
    };
    let established = |yes: bool| {
        if yes {
            Behind::Member
        } else {
            Behind::Unestablished
        }
    };
    // Everything but the deletes, which are as what they delete.
    let behind = |r: &Rec| -> Behind {
        match r.kind.as_str() {
            "reply" if r.no_basis => Behind::NoMember,
            "reply" => match shows(r) {
                Some(BasisShows::Member) => Behind::Member,
                Some(BasisShows::Vouched | BasisShows::Nothing(_)) => Behind::NoMember,
                Some(BasisShows::Unknown { .. }) | None => Behind::Unestablished,
            },
            "participation" | "withdrawal" => Behind::NoMember,
            "membership_voucher" => established(
                by_community
                    .get(r.community.as_str())
                    .zip(r.id.parse::<ObjectId>().ok())
                    .is_some_and(|(v, id)| {
                        v.admitted.contains(&id) && v.kept(&id) == Some(Verdict::Valid)
                    }),
            ),
            "receipt" => established(shows(r) == Some(BasisShows::Member)),
            "sponsorship" | "writer_recognition" if r.founding || !r.vouchers.is_empty() => {
                established(shows(r) == Some(BasisShows::Member))
            }
            "placement" => established(
                member(r, &r.author) || r.subject.as_ref().is_some_and(|s| member(r, s)),
            ),
            // The founding record of a community the harness founded:
            // every member's standing begins with it, and a key made for
            // it signs it.
            "fixture_founding" if r.id == r.community && founding.contains_key(&r.community) => {
                Behind::Member
            }
            "nomination"
            | "membership_withdrawal"
            | "membership_reactivation"
            | "thread_closure"
            | "thread_reopening"
            | "sponsorship"
            | "sponsorship_withdrawal"
            | "placement_withdrawal"
            | "writer_recognition"
            | "writer_acceptance"
            | "writer_resignation"
            | "fixture_note"
            | "fixture_remark" => established(member(r, &r.author)),
            _ => Behind::Unestablished,
        }
    };
    let mut read = Read {
        work: files.collect(),
        not_work: flood.collect(),
        unestablished: 0,
    };
    for r in recs {
        let behind = match r.kind.as_str() {
            "delete" => match r.names.as_deref().and_then(|id| by_id.get(id)) {
                Some(of) if of.kind == "reply" && behind(of) != Behind::Member => behind(of),
                Some(of) if r.carried && of.author != r.author => Behind::NoMember,
                Some(of) if of.kind != "delete" && behind(of) == Behind::Member => {
                    established(member(r, &r.author))
                }
                _ => Behind::Unestablished,
            },
            _ => behind(r),
        };
        if read.not_work.contains(&r.id) {
            continue;
        }
        match behind {
            Behind::Member => {
                read.work.insert(r.id.clone());
            }
            Behind::NoMember => {
                read.not_work.insert(r.id.clone());
            }
            Behind::Unestablished => read.unestablished += 1,
        }
    }
    // Nothing Mallory's nodes held is work, whatever else is said of it.
    read.work.retain(|id| !read.not_work.contains(id));
    read
}

/// Each community's founding members, by the community's ID: the nodes
/// the harness started as founding members of the community each ID
/// names (`names`: a community's ID to its name).
pub fn founding_members(
    nodes: &[NodeInfo],
    names: &HashMap<String, String>,
) -> HashMap<String, Vec<String>> {
    names
        .iter()
        .map(|(id, name)| {
            let members = nodes
                .iter()
                .filter(|n| n.role.founding() && n.community == *name)
                .map(|n| n.identity.clone())
                .collect();
            (id.clone(), members)
        })
        .collect()
}

/// The files the harness had written, by hash, and the previews made of
/// them, each with the node whose owner wrote the post that names it.
fn files_by(did: &[Did]) -> impl Iterator<Item = (&str, &String)> {
    did.iter()
        .filter_map(|did| match did {
            Did::Wrote {
                node,
                blobs,
                previews,
                ..
            } => Some((node, blobs.as_slice(), previews.as_slice())),
            Did::Filed { node, blob, .. } => {
                Some((node, std::slice::from_ref(blob), [].as_slice()))
            }
            _ => None,
        })
        .flat_map(|(node, blobs, previews)| {
            blobs
                .iter()
                .chain(previews)
                .map(|blob| (node.as_str(), blob))
        })
}

/// The files the harness had written, by hash, and the previews made of
/// them: what a day of work may rest on. The previews were left out until
/// the end of 2026, and a day that rested on one alone was unverified
/// (`docs/testing/p12-threads.md`).
pub fn files_written(did: &[Did]) -> impl Iterator<Item = String> + '_ {
    files_by(did).map(|(_, blob)| blob.clone())
}

/// The UTC day of `at_ms`, as a node notes days of work.
fn day_of(at_ms: i64) -> i64 {
    osp_proto::work::day_of(at_ms)
}

/// Each node's spans online: from when it joined, less the spans the
/// harness had it off, to when it left for good or the run ended.
fn online(w: &Described) -> Vec<Vec<(i64, i64)>> {
    let index = |name: &str| w.nodes.iter().position(|n| n.name == name);
    let mut since: Vec<Option<i64>> = w.nodes.iter().map(|n| Some(n.joined_ms)).collect();
    let mut spans: Vec<Vec<(i64, i64)>> = vec![Vec::new(); w.nodes.len()];
    for did in w.did {
        match did {
            Did::Away { node, back, at_ms } => {
                let Some(x) = index(node) else { continue };
                if *back {
                    since[x] = since[x].or(Some(*at_ms));
                } else if let Some(from) = since[x].take() {
                    spans[x].push((from, *at_ms));
                }
            }
            Did::Left { node, at_ms, .. } => {
                if let Some(x) = index(node)
                    && let Some(from) = since[x].take()
                {
                    spans[x].push((from, *at_ms));
                }
            }
            _ => {}
        }
    }
    for (x, from) in since.into_iter().enumerate() {
        if let Some(from) = from {
            spans[x].push((from, w.end_ms));
        }
    }
    spans
}

/// The run's nodes as stage 5.6's judge lists them: no node here is
/// shared, and every profile binds its media endpoint.
fn nodes_of(w: &Described) -> Vec<standing::NodeInfo> {
    w.nodes
        .iter()
        .map(|n| standing::NodeInfo {
            name: n.name.clone(),
            community: n.community.clone(),
            identity: n.identity.clone(),
            media: n.media.clone(),
            founder: n.role == Role::Founder,
            joined_ms: n.joined_ms,
            unbound: false,
            household: Vec::new(),
        })
        .collect()
}

/// Who wrote what, as the harness knows it: each record's signer from
/// the register, and each file's author, and each preview's, from the post
/// the harness had written with it.
fn authors_of(w: &Described) -> HashMap<String, iroh::PublicKey> {
    let mut authors: HashMap<String, iroh::PublicKey> = w
        .recs
        .iter()
        .filter_map(|r| Some((r.id.clone(), r.author.parse().ok()?)))
        .collect();
    let whose: HashMap<&str, iroh::PublicKey> = w
        .nodes
        .iter()
        .filter_map(|n| Some((n.name.as_str(), n.identity.parse().ok()?)))
        .collect();
    authors
        .extend(files_by(w.did).filter_map(|(node, blob)| Some((blob.clone(), *whose.get(node)?))));
    authors
}

/// The database in the home the run at `dir` left of the node `name`. A
/// world of this stage keeps its homes beside its files; world D, which
/// lays talk over stage 4.6's, keeps its files in a folder `threads` beside
/// that world's homes.
pub(super) fn home_of(dir: &Path, name: &str) -> Option<PathBuf> {
    let home = Path::new("homes").join(name.to_lowercase()).join("osp.db");
    let over = dir.file_name().is_some_and(|name| name == "threads");
    let above = dir.parent().filter(|_| over);
    std::iter::once(dir)
        .chain(above)
        .map(|dir| dir.join(&home))
        .find(|db| db.exists())
}

/// Whether a write-ahead log beside the database at `db` holds what the
/// file doesn't yet: it's left unread then.
pub(super) fn waits_beside(db: &Path) -> bool {
    let wal = db.with_file_name("osp.db-wal");
    wal.metadata().is_ok_and(|m| m.len() > 0)
}

/// The database at `db` as a run left it, opened so that nothing is written
/// beside the file, a saved run's included: as a file nothing changes,
/// which holds for a stopped node's database with no write-ahead log
/// beside it ([`waits_beside`]).
pub(super) fn opened_as_left(db: &Path) -> Result<Connection> {
    let path = db.to_string_lossy();
    let uri = format!(
        "file:{}?immutable=1",
        path.replace('%', "%25")
            .replace('?', "%3f")
            .replace('#', "%23")
    );
    Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .with_context(|| db.display().to_string())
}

/// A node's table of credited days and their sources, read from the home
/// the run left: (community, subject, day) to its endpoints.
fn table_of(db: &Path) -> Result<judge::Table> {
    let conn = opened_as_left(db)?;
    let mut table = judge::Table::new();
    let mut days = conn.prepare("SELECT community, subject, day FROM community_work_days")?;
    for row in days.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
        table.entry(row?).or_default();
    }
    let mut sources =
        conn.prepare("SELECT community, subject, day, endpoint FROM community_work_sources")?;
    let rows = sources.query_map([], |r| {
        Ok(((r.get(0)?, r.get(1)?, r.get(2)?), r.get::<_, String>(3)?))
    })?;
    for row in rows {
        let (key, endpoint) = row?;
        table.entry(key).or_default().insert(endpoint);
    }
    Ok(table)
}

/// A node's log in the world a copy was made from, up to where that
/// world was kept as the copy's first day began: every line before the
/// session the world's node started after it was kept. None if the world
/// has no such log, or it shows no session begun at or after `start_ms`:
/// nothing then says where the copy took over.
pub(super) fn log_before(from: &Path, name: &str, start_ms: i64) -> Result<Option<Vec<Logged>>> {
    let path = from
        .join("nodes")
        .join(name.to_lowercase())
        .join("events.jsonl");
    if !path.exists() {
        return Ok(None);
    }
    let (mut log, _) = read_events(&path)?;
    let kept = log
        .iter()
        .position(|l| matches!(l.event, StandingEvent::Started { at_ms } if at_ms >= start_ms));
    Ok(kept.map(|at| {
        log.truncate(at);
        log
    }))
}

/// What a credit, a row or a judgment is about, for a reader.
fn key_of(receiver: usize, community: &str, subject: &str, day: i64) -> Key {
    (receiver, community.to_string(), subject.to_string(), day)
}

type Key = (usize, String, String, i64);

/// Follows every credited day of the run to its evidence, and compares
/// each node's tables with its log.
pub fn verify(w: &Described) -> Result<Verified> {
    let nodes = nodes_of(w);
    let beside: HashMap<String, String> = w
        .recs
        .iter()
        .filter(|r| r.kind == "delete")
        .filter_map(|r| Some((r.id.clone(), r.names.clone()?)))
        .collect();
    // What a receiver says of one of these rests on the walks of the
    // vouchers it names.
    let vouched: HashMap<String, Vec<String>> = w
        .recs
        .iter()
        .filter(|r| matches!(&*r.kind, "receipt" | "sponsorship" | "writer_recognition"))
        .filter(|r| !r.vouchers.is_empty())
        .map(|r| (r.id.clone(), r.vouchers.clone()))
        .collect();
    let first_day = day_of(w.start_ms);
    let known: HashSet<&str> = w.recs.iter().map(|r| r.id.as_str()).collect();
    let described = || {
        judge::World::described(&nodes, authors_of(w), online(w), w.end_ms)
            .with_rule(w.rule)
            .with_rule_before(w.rule_before.unwrap_or(w.rule))
            .with_named(vouched.clone())
            .without_work(w.read.not_work.clone())
            .with_established(w.read.work.clone())
            .with_beside(beside.clone())
            .with_tables()
    };
    // A node of a copy whose log begins with the copy: its table held
    // rows before its log did.
    let whole = described();
    let late = described().with_rows_until(first_day);
    let mut j = Judged::default();
    let mut out = Verified {
        from_the_start: true,
        ..Verified::default()
    };
    // The nodes judged from the copy's own log alone.
    let mut from_copy: HashSet<usize> = HashSet::new();
    for (x, n) in w.nodes.iter().enumerate() {
        let path = w
            .dir
            .join("nodes")
            .join(n.name.to_lowercase())
            .join("events.jsonl");
        if !path.exists() {
            continue;
        }
        let (own, _) = read_events(&path)?;
        let before = match w.before.filter(|_| w.copy) {
            Some(from) => log_before(from, &n.name, w.start_ms)?,
            None => None,
        };
        let covered = !w.copy || before.is_some();
        if !covered {
            from_copy.insert(x);
            out.from_the_start = false;
        }
        let its_worlds = before.as_ref().map_or(0, Vec::len);
        let log: Vec<Logged> = before.into_iter().flatten().chain(own).collect();
        out.credits += log
            .iter()
            .filter(|l| {
                matches!(
                    &l.event,
                    StandingEvent::Credited { endpoint, at_ms, .. }
                        if !endpoint.is_empty() && *at_ms >= w.start_ms
                )
            })
            .count() as u64;
        let first = j.items.len();
        let world = if covered { &whole } else { &late };
        judge::judge_node(world, x, &log, its_worlds, &mut j);
        for it in j.items[first..].iter().filter(|it| it.at_ms >= w.start_ms) {
            if it.established {
                out.served_established += 1;
            } else if !it.work {
                out.served_ruled_out += 1;
            } else if it.file || !known.contains(it.what.as_str()) {
                out.served_unknown += 1;
            } else {
                out.served_unestablished += 1;
            }
        }
        // Only the last node's items are looked at again.
        j.items.clear();
    }
    let world = &whole;
    let name_of = |identity: &str| world.name_of(identity);
    let node_of = |endpoint: &str| {
        endpoint
            .parse()
            .ok()
            .and_then(|e| world.node_of(&e))
            .map_or_else(
                || {
                    format!(
                        "an endpoint of no node ({})",
                        &endpoint[..endpoint.len().min(8)]
                    )
                },
                |x| format!("{}'s node", w.nodes[x].name),
            )
    };
    // What is judged: every credit from the run's first moment on. A
    // copy's logs read from its world's first line hold that world's
    // earlier credits too, which are that world's to judge.
    j.credits_allowed.retain(|a| a.at_ms >= w.start_ms);
    j.wrong.retain(|wrong| wrong.at_ms >= w.start_ms);
    j.missed.retain(|missed| missed.day >= first_day);

    // The allowed days, each once: verified if any credit of it rests on
    // something established.
    let mut days: BTreeMap<Key, (bool, &judge::Allowed)> = BTreeMap::new();
    for a in &j.credits_allowed {
        let day = days
            .entry(key_of(a.receiver, &a.community, &a.subject, a.day))
            .or_insert((false, a));
        day.0 |= a.established;
    }
    out.allowed_days = days.len() as u64;
    for (key, (established, a)) in &days {
        if *established {
            out.verified_days += 1;
            continue;
        }
        out.unverified_days += 1;
        out.unverified.push(format!(
            "{} credited {} a day (UTC day {}) from {}, and nothing it rests on is established: \
             records the register never saw or can't place, or files the harness didn't have written",
            w.nodes[key.0].name,
            name_of(&key.2),
            key.3,
            node_of(&a.endpoint)
        ));
    }

    // A copy's node judged from the copy's log alone: a credit of its
    // first day that the log doesn't allow may rest on what came before
    // the log. Unverified, each day once, unless the day is allowed by
    // another credit.
    let before_log =
        |wrong: &judge::Wrong| from_copy.contains(&wrong.receiver) && wrong.day <= first_day;
    let mut early: BTreeSet<Key> = BTreeSet::new();
    for wrong in j.wrong.iter().filter(|wrong| before_log(wrong)) {
        let key = key_of(wrong.receiver, &wrong.community, &wrong.subject, wrong.day);
        if !days.contains_key(&key) && early.insert(key) {
            out.unverified.push(format!(
                "{} credited {} a day (UTC day {}) from {} on the copy's first day, and its log, which begins with the copy, doesn't show why: {}",
                w.nodes[wrong.receiver].name,
                name_of(&wrong.subject),
                wrong.day,
                node_of(&wrong.endpoint),
                wrong.cause.text()
            ));
        }
    }
    out.before_log = early.len() as u64;
    j.wrong.retain(|wrong| !before_log(wrong));
    out.wrong_credits = j.wrong.len() as u64;
    for (wrong, credits) in judge::days_of(&j.wrong) {
        out.wrong.push(Wrong {
            cause: wrong.cause,
            says: format!(
                "{} credited {} a day (UTC day {}) from {}, {} time{}: {}",
                w.nodes[wrong.receiver].name,
                name_of(&wrong.subject),
                wrong.day,
                node_of(&wrong.endpoint),
                credits,
                if credits == 1 { "" } else { "s" },
                wrong.cause.text()
            ),
        });
    }
    for missed in &j.missed {
        if missed.reason == Reason::NotFoundValid {
            out.unshown += 1;
        } else if missed.reason.refusal() {
            out.refusals += 1;
        } else if missed.server.is_none() {
            out.from_no_node += 1;
        } else {
            *out.missed.entry(missed.reason.read_as()).or_insert(0) += 1;
        }
    }
    out.disagreements = std::mem::take(&mut j.disagreements);

    // Each node's tables, against what its log leaves: every node of the
    // run, both ways. A node with no log credited nothing, and is
    // compared with an empty table. A node that left its community keeps
    // the days it credited there until they age out, and its log says
    // so: it is compared as any other.
    let nothing = judge::Table::new();
    for (x, n) in w.nodes.iter().enumerate() {
        let Some(db) = home_of(w.dir, &n.name) else {
            out.homes_absent += 1;
            continue;
        };
        if waits_beside(&db) {
            out.tables_unread += 1;
            continue;
        }
        let logged = j.tables.get(&x).unwrap_or(&nothing);
        let table = table_of(&db)?;
        out.tables_read += 1;
        // In a copy's node judged from the copy's log alone, the rows of
        // its first day and earlier were credited before the log, or may
        // have been.
        let judged_from = if from_copy.contains(&x) {
            first_day + 1
        } else {
            i64::MIN
        };
        let says =
            |key: &(String, String, i64)| format!("{}'s day (UTC day {})", name_of(&key.1), key.2);
        for (key, sources) in &table {
            if key.2 < judged_from {
                out.rows_before_log += 1;
                continue;
            }
            out.table_rows += 1;
            match logged.get(key) {
                None => out.unlogged.push(format!(
                    "{}'s table holds {}, and its log never credited it",
                    n.name,
                    says(key)
                )),
                Some(credited) => {
                    for endpoint in sources.difference(credited) {
                        out.unlogged.push(format!(
                            "{}'s table holds {} from {}, and its log never credited that source",
                            n.name,
                            says(key),
                            node_of(endpoint)
                        ));
                    }
                    for endpoint in credited.difference(sources) {
                        out.absent.push(format!(
                            "{}'s log credited {} from {} and never removed that source, and its table hasn't it",
                            n.name,
                            says(key),
                            node_of(endpoint)
                        ));
                    }
                }
            }
        }
        for key in logged
            .keys()
            .filter(|key| key.2 >= judged_from && !table.contains_key(*key))
        {
            out.absent.push(format!(
                "{}'s log credited {} and never removed it, and its table hasn't it",
                n.name,
                says(key)
            ));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use iroh::{EndpointId, SecretKey};
    use osp_node::community::{CameAs, TakenAs};
    use osp_proto::{
        Payload, Person, SignedObject,
        standing::{DAY_MS, VOUCHER_VALID_MS},
        work::DayAssignment,
    };

    use super::*;
    use crate::standing::{Lines, write_events};

    const T0: i64 = 20_000 * DAY_MS;

    fn key(n: u8) -> String {
        SecretKey::from_bytes(&[n; 32]).public().to_string()
    }

    fn id(name: &str) -> String {
        ObjectId::of(name.as_bytes()).to_string()
    }

    /// The community, by its founding record's ID.
    fn community() -> String {
        id("the founding record")
    }

    fn rec(name: &str, kind: &str, author: &str, at_ms: i64) -> Rec {
        Rec {
            id: id(name),
            kind: kind.into(),
            community: community(),
            author: author.into(),
            published_ms: at_ms,
            ..Rec::default()
        }
    }

    fn founding(r: Rec) -> Rec {
        Rec {
            founding: true,
            ..r
        }
    }

    fn naming(r: Rec, vouchers: &[&str]) -> Rec {
        Rec {
            vouchers: vouchers.iter().map(|v| id(v)).collect(),
            ..r
        }
    }

    fn voucher(name: &str, issuer: &str, subject: &str, at_ms: i64) -> Rec {
        Rec {
            subject: Some(subject.into()),
            ..rec(name, "membership_voucher", issuer, at_ms)
        }
    }

    fn deletes(r: Rec, object: &str, carried: bool) -> Rec {
        Rec {
            names: Some(id(object)),
            carried,
            ..r
        }
    }

    /// What stands behind each record is read from the register by the
    /// protocol's own rules. Alice and Bob are founding members, Kim and
    /// Ned came later, and Mallory is nobody's.
    #[test]
    fn what_stands_behind_each_record_is_read_from_the_register() {
        let (alice, bob, kim, ned, mallory) = (key(1), key(2), key(3), key(4), key(9));
        let c: CommunityId = community().parse().unwrap();
        let alice_until = founding_until(&c, &alice.parse().unwrap(), T0);
        let day = DAY_MS;
        let recs = vec![
            // The founding record, signed by a key made for it.
            Rec {
                id: community(),
                ..rec("unused", "fixture_founding", &key(77), T0)
            },
            // Vouchers: two founding members' for Kim, her own for
            // herself, Mallory's for Ned, and, through Kim's standing,
            // Kim's for Ned beside Alice's.
            founding(voucher("v alice kim", &alice, &kim, T0 + day)),
            founding(voucher("v bob kim", &bob, &kim, T0 + day + 1)),
            founding(voucher("v kim kim", &kim, &kim, T0 + day)),
            founding(voucher("v mallory ned", &mallory, &ned, T0 + day)),
            naming(
                voucher("v kim ned", &kim, &ned, T0 + 3 * day),
                &["v alice kim", "v bob kim"],
            ),
            founding(voucher("v alice ned", &alice, &ned, T0 + 3 * day)),
            // Replies.
            founding(rec("alice's", "reply", &alice, T0 + 2 * day)),
            founding(rec(
                "alice's, her founding standing over",
                "reply",
                &alice,
                alice_until,
            )),
            founding(rec(
                "founding standing claimed",
                "reply",
                &mallory,
                T0 + 2 * day,
            )),
            Rec {
                no_basis: true,
                ..rec("a reaction", "reply", &kim, T0 + 2 * day)
            },
            naming(
                rec("one issuer", "reply", &kim, T0 + 2 * day),
                &["v alice kim"],
            ),
            naming(
                rec("one issuer and herself", "reply", &kim, T0 + 2 * day),
                &["v alice kim", "v kim kim"],
            ),
            naming(
                rec("two issuers", "reply", &kim, T0 + 2 * day),
                &["v alice kim", "v bob kim"],
            ),
            naming(
                rec(
                    "one issuer and a voucher unseen",
                    "reply",
                    &kim,
                    T0 + 2 * day,
                ),
                &["v alice kim", "never seen"],
            ),
            naming(
                rec("two issuers, one not yet", "reply", &kim, T0 + day + 1),
                &["v alice kim", "v bob kim"],
            ),
            naming(
                rec(
                    "two issuers, expired",
                    "reply",
                    &kim,
                    T0 + day + 1 + VOUCHER_VALID_MS,
                ),
                &["v alice kim", "v bob kim"],
            ),
            naming(
                rec("through kim's standing", "reply", &ned, T0 + 4 * day),
                &["v kim ned", "v alice ned"],
            ),
            naming(
                rec(
                    "mallory's voucher beside alice's",
                    "reply",
                    &ned,
                    T0 + 4 * day,
                ),
                &["v mallory ned", "v alice ned"],
            ),
            // Deletes.
            deletes(
                rec("a reaction's delete", "delete", &kim, T0 + 3 * day),
                "a reaction",
                false,
            ),
            deletes(
                rec("alice's delete", "delete", &alice, T0 + 3 * day),
                "alice's",
                false,
            ),
            deletes(
                rec("alice's late delete", "delete", &alice, alice_until),
                "alice's",
                false,
            ),
            deletes(
                rec("a delete of the unknown", "delete", &alice, T0 + 3 * day),
                "never seen",
                false,
            ),
            // Declarations, placements, receipts, another record.
            rec("a declaration", "participation", &kim, T0 + day),
            rec("alice's placement", "placement", &alice, T0 + 2 * day),
            Rec {
                subject: Some(alice.clone()),
                ..rec("sponsored by alice", "placement", &ned, T0 + 2 * day)
            },
            rec("mallory's placement", "placement", &mallory, T0 + 2 * day),
            deletes(
                rec("carried, her own", "delete", &alice, T0 + 3 * day),
                "alice's placement",
                true,
            ),
            deletes(
                rec("carried, by a made key", "delete", &mallory, T0 + 3 * day),
                "alice's placement",
                true,
            ),
            founding(rec("alice's receipt", "receipt", &alice, T0 + 2 * day)),
            founding(rec("mallory's receipt", "receipt", &mallory, T0 + 2 * day)),
            rec("alice's closure", "thread_closure", &alice, T0 + 2 * day),
            rec(
                "mallory's closure",
                "thread_closure",
                &mallory,
                T0 + 2 * day,
            ),
            // What names a basis for its signer goes by that. A register
            // from before 2026-12-31 hasn't the basis: by its signer then.
            naming(
                rec("kim's sponsorship", "sponsorship", &kim, T0 + 2 * day),
                &["v alice kim", "v bob kim"],
            ),
            naming(
                rec(
                    "alice's, by another's basis",
                    "sponsorship",
                    &alice,
                    T0 + 2 * day,
                ),
                &["v alice kim", "v bob kim"],
            ),
            naming(
                rec("kim takes ned", "writer_recognition", &kim, T0 + 2 * day),
                &["v alice kim", "v bob kim"],
            ),
            rec(
                "alice's, no basis kept",
                "writer_recognition",
                &alice,
                T0 + 2 * day,
            ),
            rec(
                "mallory's, no basis kept",
                "sponsorship",
                &mallory,
                T0 + 2 * day,
            ),
            // By their signer, whatever they answer or take back: Ned is no
            // member yet. And a kind that nobody has thought of here.
            rec("ned accepts", "writer_acceptance", &ned, T0 + 2 * day),
            rec("kim resigns", "writer_resignation", &kim, T0 + 2 * day),
            rec(
                "alice takes it back",
                "sponsorship_withdrawal",
                &alice,
                T0 + 2 * day,
            ),
            deletes(
                rec(
                    "ned takes it back",
                    "placement_withdrawal",
                    &ned,
                    T0 + 2 * day,
                ),
                "sponsored by alice",
                false,
            ),
            rec("alice nominates", "nomination", &alice, T0 + 2 * day),
            rec("ned nominates", "nomination", &ned, T0 + 2 * day),
            rec(
                "alice leaves",
                "membership_withdrawal",
                &alice,
                T0 + 2 * day,
            ),
            rec(
                "mallory leaves",
                "membership_withdrawal",
                &mallory,
                T0 + 2 * day,
            ),
            rec("alice's new thing", "something_new", &alice, T0 + 2 * day),
            rec("the flood's reaction", "reply", &mallory, T0 + 2 * day),
        ];
        let members = HashMap::from([(community(), vec![alice.clone(), bob.clone()])]);
        let read = read_register(
            &recs,
            &members,
            [id("the flood's reaction"), id("the flood's, never seen")].into_iter(),
            ["a file".to_string()].into_iter(),
        );
        let named = |ids: &HashSet<String>| -> Vec<&str> {
            let mut names: Vec<&str> = [
                "v alice kim",
                "v bob kim",
                "v kim kim",
                "v mallory ned",
                "v kim ned",
                "v alice ned",
                "alice's",
                "alice's, her founding standing over",
                "founding standing claimed",
                "a reaction",
                "one issuer",
                "one issuer and herself",
                "two issuers",
                "one issuer and a voucher unseen",
                "two issuers, one not yet",
                "two issuers, expired",
                "through kim's standing",
                "mallory's voucher beside alice's",
                "a reaction's delete",
                "alice's delete",
                "alice's late delete",
                "a delete of the unknown",
                "a declaration",
                "alice's placement",
                "sponsored by alice",
                "mallory's placement",
                "carried, her own",
                "carried, by a made key",
                "alice's receipt",
                "mallory's receipt",
                "alice's closure",
                "mallory's closure",
                "kim's sponsorship",
                "alice's, by another's basis",
                "kim takes ned",
                "alice's, no basis kept",
                "mallory's, no basis kept",
                "ned accepts",
                "kim resigns",
                "alice takes it back",
                "ned takes it back",
                "alice nominates",
                "ned nominates",
                "alice leaves",
                "mallory leaves",
                "alice's new thing",
                "the flood's reaction",
                "the flood's, never seen",
            ]
            .into_iter()
            .filter(|name| ids.contains(&id(name)))
            .collect();
            names.sort_unstable();
            names
        };
        assert_eq!(
            named(&read.work),
            [
                "alice leaves",
                "alice nominates",
                "alice takes it back",
                "alice's",
                "alice's closure",
                "alice's delete",
                "alice's placement",
                "alice's receipt",
                "alice's, no basis kept",
                "carried, her own",
                "kim resigns",
                "kim takes ned",
                "kim's sponsorship",
                "sponsored by alice",
                "through kim's standing",
                "two issuers",
                "v alice kim",
                "v alice ned",
                "v bob kim",
                "v kim ned",
            ]
        );
        assert!(read.work.contains("a file"));
        assert!(read.work.contains(&community()), "the founding record");
        assert_eq!(
            named(&read.not_work),
            [
                "a declaration",
                "a reaction",
                "a reaction's delete",
                "alice's, her founding standing over",
                "carried, by a made key",
                "founding standing claimed",
                "mallory's voucher beside alice's",
                "one issuer",
                "one issuer and herself",
                "the flood's reaction",
                "the flood's, never seen",
                "two issuers, expired",
                "two issuers, one not yet",
            ]
        );
        // Neither: what the register can't say.
        //   a delete of the unknown, alice's late one, mallory's closure, her
        //   placement, mallory's receipt, one issuer and a voucher
        //   unseen, v kim kim, v mallory ned, alice's by another's basis,
        //   mallory's with no basis kept, ned accepts, takes it back and
        //   nominates, mallory leaves, alice's new thing
        assert_eq!(read.unestablished, 15);
        assert_eq!(read.work.len() + read.not_work.len() + 15, recs.len() + 2);
    }

    /// A copy's node is judged from its world's first line: the world's
    /// log up to the session it began after it was kept. Without a log
    /// there, or with one that shows no session begun since, nothing
    /// says where the copy took over.
    #[test]
    fn a_copys_log_begins_with_its_worlds_up_to_where_it_was_kept() {
        let dir = tempfile::tempdir().unwrap();
        let start = T0 + DAY_MS;
        let log = |events: &[StandingEvent]| {
            let at = dir.path().join("nodes").join("kim");
            std::fs::create_dir_all(&at).unwrap();
            let mut out = Lines::create(&at.join("events.jsonl")).unwrap();
            let logged: Vec<Logged> = events
                .iter()
                .enumerate()
                .map(|(seq, event)| Logged {
                    seq: seq as u64,
                    event: event.clone(),
                })
                .collect();
            write_events(&mut out, &logged).unwrap();
            out.flush().unwrap();
        };
        let started = |at_ms| StandingEvent::Started { at_ms };
        let stopped = |at_ms| StandingEvent::Stopped { at_ms };
        // The world's last round before it was kept is on the copy's
        // first day, a moment after it began.
        log(&[
            started(T0),
            stopped(T0 + 1),
            started(T0 + 2),
            stopped(start + 5),
            started(start + 6),
            stopped(start + DAY_MS),
        ]);
        let before = log_before(dir.path(), "Kim", start).unwrap().unwrap();
        assert_eq!(before.len(), 4);
        assert_eq!(before.last().unwrap().event, stopped(start + 5));
        // No session began at the copy's start or after.
        log(&[started(T0), stopped(T0 + 1)]);
        assert!(log_before(dir.path(), "Kim", start).unwrap().is_none());
        // No log of that node.
        assert!(log_before(dir.path(), "Ned", start).unwrap().is_none());
    }

    // A run of three nodes on disk, for `verify`. Alice (key 1) is a
    // founding member, Bob (key 2, media endpoint key 12) serves, Kim
    // (key 3, endpoint 13) receives, and Lee is a visitor.

    const DAY: i64 = 20_000;
    /// The run's first moment: the UTC day's start.
    const START: i64 = DAY * DAY_MS;

    fn secret(n: u8) -> SecretKey {
        SecretKey::from_bytes(&[n; 32])
    }

    fn bob_media() -> EndpointId {
        secret(12).public()
    }

    fn run_nodes() -> Vec<NodeInfo> {
        [
            ("Alice", 1, 11, Role::Founder),
            ("Bob", 2, 12, Role::Newcomer),
            ("Kim", 3, 13, Role::Newcomer),
            ("Lee", 4, 14, Role::Visitor),
        ]
        .into_iter()
        .map(|(name, identity, media, role)| NodeInfo {
            name: name.into(),
            community: if role == Role::Visitor {
                String::new()
            } else {
                "Film".into()
            },
            identity: key(identity),
            media: key(media),
            endpoints: vec![key(media)],
            role,
            joined_ms: START - DAY_MS,
        })
        .collect()
    }

    /// The register: the founding record, Alice's reply by her founding
    /// standing, and Kim's declaration.
    fn run_recs() -> Vec<Rec> {
        vec![
            Rec {
                id: community(),
                ..rec("unused", "fixture_founding", &key(77), START - DAY_MS)
            },
            founding(rec("alice's reply", "reply", &key(1), START)),
            rec("a declaration", "participation", &key(3), START),
        ]
    }

    /// Kim asked Bob's endpoint for `what` and stored it.
    fn served(what: &str, at_ms: i64) -> Vec<StandingEvent> {
        let c: CommunityId = community().parse().unwrap();
        let what: ObjectId = id(what).parse().unwrap();
        vec![
            StandingEvent::Asked {
                request: 0,
                community: c,
                peer: bob_media(),
                ids: vec![what],
                at_ms,
                asked_as: None,
            },
            StandingEvent::Came {
                request: Some(0),
                peer: bob_media(),
                id: what,
                community: Some(c),
                kind: Some("reply".into()),
                author: secret(1).public(),
                came_as: CameAs::Stored { woke: 0 },
                at_ms,
            },
        ]
    }

    /// Bob's endpoint named Bob for the day, with his profile, which
    /// binds it.
    fn named(at_ms: i64) -> Vec<StandingEvent> {
        let c: CommunityId = community().parse().unwrap();
        let person = Person {
            actor: secret(2).public(),
            name: "Bob".into(),
            summary: None,
            discoverable: false,
            nodes: vec![bob_media()],
            media_endpoints: vec![],
            icon: None,
            attachment: Vec::new(),
            published: "2026-12-01T12:00:00.000Z".into(),
        };
        let profile = SignedObject::sign(&secret(2), &Payload::Person(person)).unwrap();
        vec![
            StandingEvent::Evidence {
                id: profile.id(),
                object: profile.clone(),
            },
            StandingEvent::WorkerTaken {
                community: c,
                endpoint: bob_media(),
                day: DAY,
                worker: secret(2).public(),
                taken_as: TakenAs::Kept { credited: true },
                limit: None,
                assignment: DayAssignment::sign(&secret(12), c, DAY, secret(2).public()),
                profile: profile.id(),
                at_ms,
            },
        ]
    }

    fn credit(subject: u8, at_ms: i64) -> StandingEvent {
        StandingEvent::Credited {
            community: community().parse().unwrap(),
            subject: secret(subject).public(),
            day: DAY,
            endpoint: bob_media().to_string(),
            new_day: true,
            source_kept: true,
            at_ms,
        }
    }

    fn write_log(dir: &Path, node: &str, events: Vec<StandingEvent>) {
        let at = dir.join("nodes").join(node);
        std::fs::create_dir_all(&at).unwrap();
        let mut out = Lines::create(&at.join("events.jsonl")).unwrap();
        let logged: Vec<Logged> = events
            .into_iter()
            .enumerate()
            .map(|(seq, event)| Logged {
                seq: seq as u64,
                event,
            })
            .collect();
        write_events(&mut out, &logged).unwrap();
        out.flush().unwrap();
    }

    /// A node's home with the two tables of credited days, holding
    /// `rows`: a subject's key and the endpoints kept as its day's
    /// sources.
    fn write_home(dir: &Path, node: &str, rows: &[(u8, &[String])]) -> PathBuf {
        let at = dir.join("homes").join(node);
        std::fs::create_dir_all(&at).unwrap();
        let db = at.join("osp.db");
        let _ = std::fs::remove_file(&db);
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE community_work_days (community TEXT NOT NULL, subject TEXT NOT NULL,
                 day INTEGER NOT NULL, PRIMARY KEY (community, subject, day));
             CREATE TABLE community_work_sources (community TEXT NOT NULL, subject TEXT NOT NULL,
                 day INTEGER NOT NULL, endpoint TEXT NOT NULL,
                 PRIMARY KEY (community, subject, day, endpoint));",
        )
        .unwrap();
        for (subject, sources) in rows {
            conn.execute(
                "INSERT INTO community_work_days VALUES (?1, ?2, ?3)",
                rusqlite::params![community(), key(*subject), DAY],
            )
            .unwrap();
            for endpoint in *sources {
                conn.execute(
                    "INSERT INTO community_work_sources VALUES (?1, ?2, ?3, ?4)",
                    rusqlite::params![community(), key(*subject), DAY, endpoint],
                )
                .unwrap();
            }
        }
        db
    }

    fn verified(dir: &Path, copy: bool, before: Option<&Path>) -> Verified {
        verified_with(&run_recs(), dir, copy, before, None)
    }

    /// The same with the register's records, and what the nodes of a copy's
    /// world credited by.
    fn verified_with(
        recs: &[Rec],
        dir: &Path,
        copy: bool,
        before: Option<&Path>,
        rule_before: Option<Rule>,
    ) -> Verified {
        let nodes = run_nodes();
        let members = HashMap::from([(community(), vec![key(1)])]);
        let read = read_register(recs, &members, std::iter::empty(), std::iter::empty());
        verify(&Described {
            dir,
            nodes: &nodes,
            did: &[],
            recs,
            read: &read,
            start_ms: START,
            end_ms: START + 2 * DAY_MS,
            copy,
            before,
            rule: Rule::Shown,
            rule_before,
        })
        .unwrap()
    }

    /// Kim's whole day: started, served `what`, the assignment, the
    /// credit to `subject`, stopped.
    fn a_day(what: &str, subject: u8) -> Vec<StandingEvent> {
        let mut e = vec![StandingEvent::Started { at_ms: START }];
        e.extend(served(what, START + 1_000));
        e.extend(named(START + 2_000));
        e.push(credit(subject, START + 3_000));
        e.push(StandingEvent::Stopped {
            at_ms: START + DAY_MS,
        });
        e
    }

    /// A credited day gets one of three verdicts: verified, when
    /// something it rests on is established as work; wrongly credited,
    /// when a rule forbids it; unverified, when no rule forbids it and
    /// all it rests on is a record the register never saw.
    #[test]
    fn a_credited_day_is_verified_wrongly_credited_or_unverified() {
        let dir = tempfile::tempdir().unwrap();
        let days = |v: &Verified| {
            (
                v.verified_days,
                v.wrong.len() as u64,
                v.unverified_days,
                v.allowed_days,
            )
        };
        // Alice's reply, a member's by the register's walk.
        write_log(dir.path(), "kim", a_day("alice's reply", 2));
        let v = verified(dir.path(), false, None);
        assert_eq!(days(&v), (1, 0, 0, 1), "{:?}", v.wrong);
        assert_eq!((v.credits, v.served_established), (1, 1));
        assert!(v.from_the_start);
        // A record the register never saw.
        write_log(dir.path(), "kim", a_day("never seen", 2));
        let v = verified(dir.path(), false, None);
        assert_eq!(days(&v), (0, 0, 1, 1), "{:?}", v.wrong);
        assert_eq!((v.served_established, v.served_unknown), (0, 1));
        assert!(
            v.unverified[0].contains("Kim credited Bob"),
            "{:?}",
            v.unverified
        );
        // A declaration: never work.
        write_log(dir.path(), "kim", a_day("a declaration", 2));
        let v = verified(dir.path(), false, None);
        assert_eq!(days(&v), (0, 1, 0, 0));
        assert_eq!(v.wrong[0].cause, Cause::NoMember);
        assert_eq!(v.served_ruled_out, 1);
        // Alice's reply again, in one answer with a record that waited for
        // the one it's under and was refused when that came, after the day
        // was credited.
        let mut e = a_day("alice's reply", 2);
        let (c, bad): (CommunityId, ObjectId) = (
            community().parse().unwrap(),
            id("a bad reply").parse().unwrap(),
        );
        if let StandingEvent::Asked { ids, .. } = &mut e[1] {
            ids.push(bad);
        }
        let waits = StandingEvent::Came {
            request: Some(0),
            peer: bob_media(),
            id: bad,
            community: Some(c),
            kind: Some("reply".into()),
            author: secret(1).public(),
            came_as: CameAs::Waiting,
            at_ms: START + 1_000,
        };
        let refused = StandingEvent::Woke {
            id: bad,
            community: Some(c),
            kind: Some("reply".into()),
            author: secret(1).public(),
            from: Some(bob_media()),
            arrived_ms: START + 1_000,
            came_as: CameAs::Refused("not of its thread".into()),
            at_ms: START + 4_000,
        };
        e.insert(3, waits);
        e.insert(e.len() - 1, refused);
        write_log(dir.path(), "kim", e);
        let v = verified(dir.path(), false, None);
        assert_eq!(days(&v), (0, 1, 0, 0));
        assert_eq!(v.wrong[0].cause, Cause::FailedCheck);
        // And in one with a voucher that a walk finds valid: before the
        // credit, and the day is verified, or after it or never, and it's
        // wrong, not for anything that was bad.
        let voucher: ObjectId = id("a voucher").parse().unwrap();
        let voucher_came = StandingEvent::Came {
            request: Some(0),
            peer: bob_media(),
            id: voucher,
            community: Some(c),
            kind: Some("membership_voucher".into()),
            author: secret(1).public(),
            came_as: CameAs::Stored { woke: 0 },
            at_ms: START + 1_000,
        };
        let walked = |at_ms| StandingEvent::Walked {
            community: c,
            verdicts: vec![(voucher, "valid".into(), None)],
            more: false,
            took_ms: 0,
            at_ms,
        };
        // Started, asked, the reply, the voucher, the assignment in two
        // lines, the credit, stopped.
        let mut day = a_day("alice's reply", 2);
        if let StandingEvent::Asked { ids, .. } = &mut day[1] {
            ids.push(voucher);
        }
        day.insert(3, voucher_came);
        for (at, cause) in [
            (Some(6), None),
            (Some(7), Some(Cause::NotFoundValid)),
            (None, Some(Cause::NotFoundValid)),
        ] {
            let mut e = day.clone();
            if let Some(at) = at {
                e.insert(at, walked(START + 3_000));
            }
            write_log(dir.path(), "kim", e);
            let v = verified(dir.path(), false, None);
            let right = u64::from(cause.is_none());
            assert_eq!(days(&v), (right, 1 - right, 0, right), "{at:?}");
            let causes: Vec<Cause> = v.wrong.iter().map(|w| w.cause).collect();
            assert_eq!(causes, Vec::from_iter(cause), "{at:?}");
        }
        // Never credited, and nothing came but the voucher: no credit was
        // due, for want of evidence.
        day.remove(6);
        day.remove(2);
        write_log(dir.path(), "kim", day);
        let v = verified(dir.path(), false, None);
        assert_eq!((v.unshown, v.refusals, v.missed.len()), (1, 0, 0));
        // Credited to Alice, whom Bob's endpoint didn't name.
        write_log(dir.path(), "kim", a_day("alice's reply", 1));
        let v = verified(dir.path(), false, None);
        assert_eq!(days(&v), (0, 1, 0, 0));
        assert_eq!(v.wrong[0].cause, Cause::WrongIdentity);
    }

    /// The same day with a record of `kind`, and `lines` after it came.
    fn a_day_with(what: &str, kind: &str, lines: Vec<StandingEvent>) -> Vec<StandingEvent> {
        let mut e = a_day(what, 2);
        if let StandingEvent::Came { kind: of, .. } = &mut e[2] {
            *of = Some(kind.into());
        }
        e.splice(3..3, lines);
        e
    }

    /// Kim's node finds that of the record `what`.
    fn behind(what: &str, found: &'static str) -> StandingEvent {
        StandingEvent::Behind {
            community: community().parse().unwrap(),
            id: id(what).parse().unwrap(),
            found: found.into(),
            why: None,
            at_ms: START + 1_500,
        }
    }

    /// What a receiver says that it found of a record is checked against
    /// what the register has of it. Zoe's receipt names Alice's voucher and
    /// Nora's, who is no founding member. Said to be valid with neither
    /// walked, the day is wrongly credited. With both walked and said to be
    /// valid, the day rests on the node's word alone, and that verifies
    /// none. Nor does it for a record that names no voucher.
    #[test]
    fn no_day_is_verified_by_the_receivers_word_alone() {
        let (alice, nora, zoe) = (key(1), key(8), key(9));
        let theirs = ["alice for zoe", "nora for zoe"];
        let mut recs = run_recs();
        recs.extend(theirs.map(|name| {
            let issuer = if name.starts_with("alice") {
                &alice
            } else {
                &nora
            };
            founding(voucher(name, issuer, &zoe, START))
        }));
        for kind in ["receipt", "sponsorship", "writer_recognition"] {
            recs.push(naming(rec(kind, kind, &zoe, START + 1), &theirs));
        }
        for kind in ["nomination", "placement", "thread_closure"] {
            recs.push(rec(kind, kind, &zoe, START + 1));
        }
        recs.push(founding(rec("alice's receipt", "receipt", &alice, START)));
        let walked = StandingEvent::Walked {
            community: community().parse().unwrap(),
            verdicts: theirs
                .map(|name| (id(name).parse().unwrap(), "valid".into(), None))
                .to_vec(),
            more: false,
            took_ms: 0,
            at_ms: START + 1_200,
        };
        let dir = tempfile::tempdir().unwrap();
        let days = |what: &str, kind: &str, lines: Vec<StandingEvent>| {
            write_log(dir.path(), "kim", a_day_with(what, kind, lines));
            let v = verified_with(&recs, dir.path(), false, None, None);
            let causes: Vec<Cause> = v.wrong.iter().map(|w| w.cause).collect();
            (v.verified_days, causes, v.unverified_days)
        };
        for kind in ["receipt", "sponsorship", "writer_recognition"] {
            let said = days(kind, kind, vec![behind(kind, "valid")]);
            assert_eq!(said, (0, vec![Cause::NotFoundValid], 0), "{kind}");
            let borne_out = vec![walked.clone(), behind(kind, "valid")];
            assert_eq!(days(kind, kind, borne_out), (0, vec![], 1), "{kind}");
        }
        for kind in ["nomination", "placement", "thread_closure", "something_new"] {
            let said = days(kind, kind, vec![behind(kind, "valid")]);
            assert_eq!(said, (0, vec![], 1), "{kind}");
        }
        // Alice's own names founding standing, which the register has.
        let hers = "alice's receipt";
        let said = days(hers, "receipt", vec![behind(hers, "valid")]);
        assert_eq!(said, (1, vec![], 0));
        // Said to be nobody's, and not credited: not missed, and counted.
        let mut e = a_day_with(hers, "receipt", vec![behind(hers, "nobody")]);
        e.retain(|e| !matches!(e, StandingEvent::Credited { .. }));
        write_log(dir.path(), "kim", e);
        let v = verified_with(&recs, dir.path(), false, None, None);
        assert_eq!((v.unshown, v.refusals, v.missed.len()), (1, 0, 0));
    }

    /// A copy made now of a world made before. That world's node credited a
    /// receipt as it was stored and wrote no line about it, so what came in
    /// its lines is judged by its rule. What came since goes by the copy's.
    #[test]
    fn a_copy_of_an_older_world_is_judged_by_both_rules() {
        let world = tempfile::tempdir().unwrap();
        let copy = tempfile::tempdir().unwrap();
        let mut recs = run_recs();
        recs.push(founding(rec("alice's receipt", "receipt", &key(1), START)));
        let came = a_day_with("alice's receipt", "receipt", vec![]);
        let (served, named) = (came[1..3].to_vec(), came[3..5].to_vec());
        let started = |at_ms| StandingEvent::Started { at_ms };
        let stopped = |at_ms| StandingEvent::Stopped { at_ms };
        let paid = credit(2, START + 10_000);
        // It came to the world's node on the copy's first day, before that
        // world was kept, and to the copy's node otherwise.
        for in_the_world in [true, false] {
            let its = |here: bool| here.then(|| served.clone()).into_iter().flatten();
            let mut before = vec![started(START - DAY_MS)];
            before.extend(its(in_the_world));
            before.extend([stopped(START + 5_000), started(START + 6_000)]);
            write_log(world.path(), "kim", before);
            let mut own = vec![started(START + 6_000)];
            own.extend(its(!in_the_world));
            own.extend(named.clone());
            own.extend([paid.clone(), stopped(START + DAY_MS)]);
            write_log(copy.path(), "kim", own);
            for (rule, right) in [
                (Some(Rule::Stored), in_the_world),
                (Some(Rule::Vouchers), in_the_world),
                (Some(Rule::Shown), false),
                (None, false),
            ] {
                let v = verified_with(&recs, copy.path(), true, Some(world.path()), rule);
                let what = format!("in the world: {in_the_world}, {rule:?}");
                assert_eq!(v.verified_days, u64::from(right), "{what}");
                let causes: Vec<Cause> = v.wrong.iter().map(|w| w.cause).collect();
                let early = (!right).then_some(Cause::NotFoundValid);
                assert_eq!(causes, Vec::from_iter(early), "{what}");
            }
        }
    }

    /// A day that rests on a file is verified for whoever carried it and
    /// wrong for its own author, and one that nothing wrote down verifies
    /// nothing. The files are those that the world under the talk had
    /// posted (world D), and the preview a node made of a picture: whose it
    /// is goes by the post that names it. Listed as the pictures alone were
    /// until the end of 2026, the same day is unverified.
    #[test]
    fn a_file_or_a_preview_is_work_for_all_but_its_author() {
        let dir = tempfile::tempdir().unwrap();
        let c: CommunityId = community().parse().unwrap();
        let blob = osp_proto::BlobHash::from_bytes([9; 32]);
        let mut e = vec![
            StandingEvent::Started { at_ms: START },
            StandingEvent::FileAsked {
                community: c,
                blob,
                held_before: false,
                peers: vec![bob_media()],
                at_ms: START + 500,
            },
            StandingEvent::FileDone {
                community: c,
                blob,
                sources: vec![(bob_media(), 4096)],
                authors: vec![],
                at_ms: START + 1_000,
            },
        ];
        e.extend(named(START + 2_000));
        e.push(credit(2, START + 3_000));
        e.push(StandingEvent::Stopped {
            at_ms: START + DAY_MS,
        });
        write_log(dir.path(), "kim", e);
        let nodes = run_nodes();
        let recs = run_recs();
        let members = HashMap::from([(community(), vec![key(1)])]);
        let filed = |node: &str| Did::Filed {
            node: node.into(),
            blob: blob.to_string(),
            at_ms: START,
        };
        let picture = osp_proto::BlobHash::from_bytes([8; 32]).to_string();
        let wrote = |node: &str, previews: Vec<String>| Did::Wrote {
            node: node.into(),
            post: "a post with a picture".into(),
            text_bytes: 10,
            file_bytes: 4096,
            blobs: vec![picture.clone()],
            previews,
            at_ms: START,
        };
        let judged = |did: Option<Did>| {
            let did: Vec<Did> = did.into_iter().collect();
            let read = read_register(&recs, &members, std::iter::empty(), files_written(&did));
            let v = verify(&Described {
                dir: dir.path(),
                nodes: &nodes,
                did: &did,
                recs: &recs,
                read: &read,
                start_ms: START,
                end_ms: START + 2 * DAY_MS,
                copy: false,
                before: None,
                rule: Rule::Shown,
                rule_before: None,
            })
            .unwrap();
            let causes: Vec<Cause> = v.wrong.iter().map(|w| w.cause).collect();
            (v.verified_days, v.unverified_days, causes)
        };
        let own = (0, 0, vec![Cause::OwnPosts]);
        assert_eq!(judged(Some(filed("Alice"))), (1, 0, vec![]));
        assert_eq!(judged(Some(filed("Bob"))), own);
        assert_eq!(judged(None), (0, 1, vec![]));
        let preview = vec![blob.to_string()];
        assert_eq!(
            judged(Some(wrote("Alice", preview.clone()))),
            (1, 0, vec![])
        );
        assert_eq!(judged(Some(wrote("Bob", preview))), own);
        assert_eq!(judged(Some(wrote("Alice", vec![]))), (0, 1, vec![]));
    }

    /// Every node's tables are compared with its log, both ways, and a
    /// home that can't be compared is counted: never passed over.
    #[test]
    fn every_nodes_tables_are_compared_with_its_log_both_ways() {
        let dir = tempfile::tempdir().unwrap();
        let bob = [bob_media().to_string()];
        let other = [key(11)];
        let both = [bob_media().to_string(), key(11)];
        write_log(dir.path(), "kim", a_day("alice's reply", 2));
        // The table as the log leaves it. The other three nodes have no
        // home under the run's folder.
        write_home(dir.path(), "kim", &[(2, &bob)]);
        let v = verified(dir.path(), false, None);
        assert_eq!((v.tables_read, v.table_rows, v.homes_absent), (1, 1, 3));
        assert!(v.unlogged.is_empty() && v.absent.is_empty(), "{v:?}");
        // A day the log never credited.
        write_home(dir.path(), "kim", &[(2, &bob), (1, &bob)]);
        let v = verified(dir.path(), false, None);
        assert_eq!((v.table_rows, v.unlogged.len(), v.absent.len()), (2, 1, 0));
        assert!(v.unlogged[0].contains("its log never credited it"));
        // A source the log never credited, beside the one it did.
        write_home(dir.path(), "kim", &[(2, &both)]);
        let v = verified(dir.path(), false, None);
        assert_eq!((v.unlogged.len(), v.absent.len()), (1, 0));
        assert!(v.unlogged[0].contains("never credited that source"));
        // The day is there and the source the log kept isn't.
        write_home(dir.path(), "kim", &[(2, &other)]);
        let v = verified(dir.path(), false, None);
        assert_eq!((v.unlogged.len(), v.absent.len()), (1, 1));
        assert!(v.absent[0].contains("never removed that source"));
        // The day the log credited isn't in the table.
        write_home(dir.path(), "kim", &[]);
        let v = verified(dir.path(), false, None);
        assert_eq!((v.table_rows, v.unlogged.len(), v.absent.len()), (0, 0, 1));
        assert!(v.absent[0].contains("its table hasn't it"));
        // A node with no log, a visitor's among them, credited nothing:
        // a row in its table is one its log never credited.
        write_home(dir.path(), "kim", &[(2, &bob)]);
        write_home(dir.path(), "lee", &[(2, &bob)]);
        write_home(dir.path(), "alice", &[]);
        let v = verified(dir.path(), false, None);
        assert_eq!((v.tables_read, v.table_rows, v.homes_absent), (3, 2, 1));
        assert_eq!(v.unlogged.len(), 1);
        assert!(
            v.unlogged[0].starts_with("Lee's table holds"),
            "{:?}",
            v.unlogged
        );
        // A write-ahead log beside a database: left unread, and counted.
        let db = write_home(dir.path(), "lee", &[]);
        std::fs::write(db.with_file_name("osp.db-wal"), b"not empty").unwrap();
        let v = verified(dir.path(), false, None);
        assert_eq!((v.tables_read, v.tables_unread, v.homes_absent), (2, 1, 1));
        assert!(v.unlogged.is_empty());
    }

    /// A copy's first day. Its world's last round before it was kept is
    /// on that day, and in that world's log: there Kim was served and
    /// took the assignment, and the copy's own log has only the credit.
    /// With the world's folder the day is verified and its row compared.
    /// Without it the day is unverified, not wrong, and the row is
    /// compared with nothing. And a credit of the first day that a rule
    /// forbids is wrongly credited with the world's folder, where it was
    /// left out before.
    #[test]
    fn a_copys_first_day_is_judged_from_its_worlds_log() {
        let world = tempfile::tempdir().unwrap();
        let copy = tempfile::tempdir().unwrap();
        let mut before = vec![StandingEvent::Started {
            at_ms: START - DAY_MS,
        }];
        before.extend(served("alice's reply", START + 1));
        before.extend(named(START + 2));
        before.push(StandingEvent::Stopped { at_ms: START + 5 });
        // The world went on after it was kept.
        before.push(StandingEvent::Started { at_ms: START + 6 });
        before.push(credit(1, START + 7));
        before.push(StandingEvent::Stopped {
            at_ms: START + DAY_MS,
        });
        write_log(world.path(), "kim", before);
        let own = |subject: u8| {
            vec![
                StandingEvent::Started { at_ms: START + 6 },
                credit(subject, START + 10),
                StandingEvent::Stopped {
                    at_ms: START + DAY_MS,
                },
            ]
        };
        let bob = [bob_media().to_string()];
        write_log(copy.path(), "kim", own(2));
        write_home(copy.path(), "kim", &[(2, &bob)]);

        let v = verified(copy.path(), true, Some(world.path()));
        assert!(v.from_the_start);
        assert_eq!(
            (v.credits, v.verified_days, v.wrong.len()),
            (1, 1, 0),
            "{:?}",
            v.wrong
        );
        assert_eq!((v.before_log, v.unverified_days), (0, 0));
        assert_eq!((v.table_rows, v.rows_before_log), (1, 0));
        assert!(v.unlogged.is_empty() && v.absent.is_empty(), "{v:?}");

        let v = verified(copy.path(), true, None);
        assert!(!v.from_the_start);
        assert_eq!((v.verified_days, v.wrong.len(), v.before_log), (0, 0, 1));
        assert_eq!((v.table_rows, v.rows_before_log), (0, 1));
        assert!(
            v.unverified[0].contains("on the copy's first day"),
            "{:?}",
            v.unverified
        );

        // Credited to Alice, whom Bob's endpoint didn't name.
        write_log(copy.path(), "kim", own(1));
        write_home(copy.path(), "kim", &[(1, &bob)]);
        let v = verified(copy.path(), true, Some(world.path()));
        assert_eq!((v.verified_days, v.wrong.len(), v.before_log), (0, 1, 0));
        assert_eq!(v.wrong[0].cause, Cause::WrongIdentity);
        let v = verified(copy.path(), true, None);
        assert_eq!((v.wrong.len(), v.before_log), (0, 1));

        // A world's folder that has no log of the node: as without it.
        let empty = tempfile::tempdir().unwrap();
        let v = verified(copy.path(), true, Some(empty.path()));
        assert!(!v.from_the_start);
        assert_eq!(v.before_log, 1);
    }
}
