//! The measured run of community standing (ADR 0048 §5.6), as
//! `docs/testing/p12-standing.md` sets it out: real nodes on the simulated
//! network, on the test clock, a round each 3 minutes as the node's own
//! loop does. `osp-standing` runs it.
//!
//! **Every mark is judged from files.** A run writes, under its directory:
//!
//! - `nodes.json`: each node's name, community, identity and endpoint, so
//!   the judge can map endpoints and identities to nodes, whether the
//!   harness had its profile bind no media endpoint (part 6), and for a
//!   shared node the identities sharing it (part 2);
//! - `nodes/<name>/events.jsonl`: the node's standing event log
//!   (`osp_node::community::Logged`), one event a line, taken each hour and
//!   at shutdown;
//! - `nodes/<name>/days.jsonl`: one line at the end of each test day, the
//!   standing the node derives for every identity, a hash of its
//!   membership-scope records and one of those nodes pass on, its
//!   `CommunityDiag` for the day, its rounds and what its log cost, the
//!   membership withdrawals and returns it holds, and in part 12 what its
//!   subscription says of its room and the sponsorships it keeps, and in
//!   part 2 the shared node's rows for the identities sharing it, in each
//!   community it carries;
//! - `harness.jsonl`: what the harness did (foundings, joins, posts,
//!   outages, returns, restarts, shutdowns, part 10's recognitions,
//!   acceptances, nominations, leaving and return, part 12's
//!   sponsorships and their withdrawals, and part 2's changes of who a
//!   shared node carries a community for and the day's workers it had
//!   fixed), each with its test time;
//! - `run.jsonl`: each test day's wall time and the process's CPU and
//!   memory;
//! - `schedule.jsonl`: each round of the world as the harness ran it, when
//!   it was due and when it began on the test clock, and its wall time
//!   until every node's round had ended: the simulation's schedule, kept
//!   apart from each node's own, which its `Round` events give.
//!
//! `report.md` is built from these only (`table`), so every mark can be
//! rechecked from them.
//!
//! - `part1`: a quiet community and a busy one; `part1_marks`, its marks
//!   on standing; `cost`, the measures of parts 5 and 11 its files hold;
//!   `part5_marks`, part 5's mark on rounds, judged in parts 1 to 3, and
//!   the report of its copied worlds, part 1's world copied as three days
//!   start, run from `part1` too.
//!   Part 9's world is part 1's with restarts and a late joiner, run from
//!   `part1` too; `part9_marks`, its marks. Part 10's is part 1's
//!   Philosophy with Writers recognized and nominated, one away and one
//!   leaving, run from `part1` too; `part10_marks`, its marks. Part 8's is
//!   part 1's Philosophy with nodes going away and members leaving, some
//!   to come back, run from `part1` too; `part8_marks`, its marks. Part
//!   6's is part 1's with three of Film's members serving through an
//!   endpoint no profile binds, run from `part1` too; `part6_marks`, its
//!   report. Part 12's is part 1's Film with a Writer signing sponsorships
//!   past the issuing limits, run from `part1` too; `part12_marks`, its
//!   report. Part 2's is three quiet communities and one node shared by
//!   three identities, run from `part1` too; `part2_marks`, its marks.
//!   Part 7's third case is part 1's Philosophy and one node binding five
//!   identities, read beside the same Philosophy with five nodes of their
//!   own, both run from `part1`; `part7_marks`, its mark and report.
//!   Part 3's is part 1's Philosophy with Kim, Sam and Jo carried one of
//!   six ways, a run each, from `part1`; `part3_marks`, its report, with
//!   the other ways' runs beside it. Part 4's is part 3's honest shared
//!   world with Kim's second endpoint, and one answer changed for one
//!   receiver, run from `part1` too; `part4_marks`, its marks.
//! - `judge`: the crediting, judged; `earned`: standing earned by the
//!   signed records, and recognized by each node.
//! - `derive`: part 11's last measure, run apart from the worlds: a
//!   generated chain of vouchers, one node that keeps up with it and one
//!   that derives it from the first's records.

mod cost;
pub mod derive;
pub mod earned;
pub mod judge;
pub mod part1;
mod part10_marks;
mod part12_marks;
mod part1_marks;
mod part2_marks;
mod part3_marks;
mod part4_marks;
mod part5_marks;
mod part6_marks;
mod part7_marks;
mod part8_marks;
mod part9_marks;
pub mod scale;

use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    path::Path,
};

use anyhow::{Context, Result};
use osp_node::{
    Node,
    community::{CommunityDiag, Logged, WorkDbTime, WorkTables},
};
use osp_proto::{
    ObjectId, Payload,
    community::{CommunityBody, CommunityId, KindScope, Scope},
};
use serde::{Deserialize, Serialize};

/// A node of the run, as `nodes.json` lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeInfo {
    pub name: String,
    pub community: String,
    pub identity: String,
    /// The media endpoint: others reach it by this, and its work is noted
    /// from it.
    pub media: String,
    pub founder: bool,
    /// When it subscribed, on the test clock.
    pub joined_ms: i64,
    /// The harness had its profile bind no media endpoint (part 6): its
    /// work can be credited to nobody.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unbound: bool,
    /// For a shared node (part 2): the identities sharing it, its owner
    /// first. Empty for a node with its owner alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub household: Vec<Housemate>,
}

/// One of the identities sharing a node (part 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Housemate {
    pub name: String,
    pub identity: String,
}

/// Something the harness did, as `harness.jsonl` lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Happened {
    Founded {
        community: String,
        id: String,
        by: String,
        founders: Vec<String>,
        /// The signed founding record, read from its founder's node: the
        /// judge takes activation and the founding members from it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        record: Option<osp_proto::SignedObject>,
        at_ms: i64,
    },
    Joined {
        node: String,
        community: String,
        contact: String,
        founder: bool,
        at_ms: i64,
    },
    Posted {
        node: String,
        community: String,
        id: String,
        text_bytes: usize,
        /// The file the post names, and its bytes.
        file: Option<(String, usize)>,
        at_ms: i64,
    },
    /// A post the harness meant to make and couldn't.
    NotPosted {
        node: String,
        community: String,
        why: String,
        at_ms: i64,
    },
    Away {
        node: String,
        until_ms: i64,
        at_ms: i64,
    },
    Back {
        node: String,
        at_ms: i64,
    },
    Stopped {
        node: String,
        at_ms: i64,
    },
    /// Part 5: as `day` starts, every node stopped in order and the world
    /// was copied from their homes, the copies run apart while it waited;
    /// then each node started again from its own home (each node's
    /// `Restarted` follows), at the same moment on the test clock.
    Copied {
        day: i64,
        at_ms: i64,
    },
    /// A node stopped in order and started again from its home (part 9):
    /// whether a round of its own was cut short by it, and whether its
    /// last batch of walking vouchers had left more to walk.
    Restarted {
        node: String,
        cut_round: bool,
        walk_open: bool,
        at_ms: i64,
    },
    /// A founder's node offered `subject` Writer (part 10).
    Recognized {
        by: String,
        subject: String,
        at_ms: i64,
    },
    /// `node`'s owner accepted the Writer offer `recognition`.
    Accepted {
        node: String,
        recognition: String,
        at_ms: i64,
    },
    /// `by`'s owner nominated `subject` as a Writer.
    Nominated {
        by: String,
        subject: String,
        at_ms: i64,
    },
    /// `node`'s owner unsubscribed.
    Left {
        node: String,
        at_ms: i64,
    },
    /// `node`'s owner subscribed again, through `contact`.
    Rejoined {
        node: String,
        contact: String,
        at_ms: i64,
    },
    /// `by`'s node signed a sponsorship (part 12), of this many bytes as
    /// signed.
    Sponsored {
        by: String,
        sponsorship: String,
        bytes: usize,
        at_ms: i64,
    },
    /// `by`'s node signed a withdrawal of its sponsorship.
    SponsorshipWithdrawn {
        by: String,
        sponsorship: String,
        at_ms: i64,
    },
    /// The harness set who the shared node `node` carries `community` for
    /// (part 2): the identities by name, in force from the first UTC day
    /// whose worker the node hadn't fixed yet, `from_day`.
    Carried {
        node: String,
        community: String,
        identities: Vec<String>,
        from_day: i64,
        at_ms: i64,
    },
    /// The day's worker the shared node `node` had fixed for `community`
    /// on the UTC day `day`, as the harness read it at a day's end (part
    /// 2): the identity, as a key.
    DayWorker {
        node: String,
        community: String,
        day: i64,
        worker: String,
        at_ms: i64,
    },
    /// Part 4: the harness signed `identity`'s profile again, binding the
    /// nodes named, and each of them keeps it.
    Bound {
        identity: String,
        nodes: Vec<String>,
        at_ms: i64,
    },
    /// Part 4: the harness had `receiver`'s node ask `node`'s endpoint again
    /// whose UTC day `day` it was, though it holds the assignment.
    AskedAgain {
        receiver: String,
        node: String,
        day: i64,
        at_ms: i64,
    },
    /// Part 4: `node`'s endpoint answered `receiver`'s question about the
    /// UTC day `day` naming `named`, as a key, where the day's worker it had
    /// fixed is `fixed`: at `at_ms`, in the receiver's round alone, which
    /// ended at `round_end_ms`.
    ChangedAnswer {
        node: String,
        receiver: String,
        day: i64,
        fixed: String,
        named: String,
        at_ms: i64,
        round_end_ms: i64,
    },
    /// A membership voucher `by`'s node signed though its own rules
    /// wouldn't (part 8): a withdrawn member's (Mallory's) once she has
    /// left, or a colluder's for her. `subject` is a member's node name, or
    /// a key; `renews`, the signer's last voucher for them while it was
    /// valid. `carried_to`: the nodes the harness gave it to, as if pulled
    /// from `by`'s node, which no longer carries the community; empty when
    /// `by`'s node stored it itself.
    VouchedAnyway {
        by: String,
        subject: String,
        voucher: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        renews: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        carried_to: Vec<String>,
        at_ms: i64,
    },
    /// Something a part's plan had `node` do to `about`, that it couldn't.
    NotDone {
        what: String,
        node: String,
        about: String,
        why: String,
        at_ms: i64,
    },
}

/// One node's end of a test day, as `days.jsonl` lists it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DayLine {
    pub day: i64,
    pub at_ms: i64,
    pub online: bool,
    /// Its time online that day, on the test clock.
    pub online_ms: i64,
    /// Every identity's row, as the node last derived it: `level status
    /// status_ms office link_pending next_change_ms`.
    pub standing: BTreeMap<String, String>,
    /// The membership-scope records it holds, and the founding record:
    /// how many, and a hash of their sorted IDs. Two nodes with the same
    /// hash hold the same records.
    pub scope_records: usize,
    pub scope_hash: String,
    /// Of those, the records nodes pass on: all but a subscriber's
    /// declaration and its withdrawal, which a node keeps only from its own
    /// owner and serves to nobody, so no two nodes hold the same. Counted
    /// and hashed the same way. Two nodes with the same hash hold the same
    /// evidence.
    pub shared_records: usize,
    pub shared_hash: String,
    /// The community's live records it holds, by kind.
    #[serde(default)]
    pub kinds: BTreeMap<String, Held>,
    /// The membership withdrawals and returns among them, each with whose
    /// it is and when it was signed (part 8).
    #[serde(default)]
    pub links: Vec<Link>,
    /// What its community rounds did that day.
    pub diag: CommunityDiag,
    /// Its rounds that day, and their wall time, together and the longest.
    pub rounds: u64,
    pub round_ms: u64,
    pub round_ms_max: u64,
    /// Its log that day: events and their bytes as written.
    pub events: u64,
    pub event_bytes: u64,
    /// Its home on disk at the day's end.
    pub disk_bytes: u64,
    /// Times the harness restarted it that day (part 9). Its `diag` counts
    /// from its last start.
    #[serde(default)]
    pub restarts: u32,
    /// What its subscription says of its room, and the sponsorships it
    /// keeps (part 12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<Room>,
    /// For a shared node (part 2): in each community it carries, by name,
    /// the rows it derives for the identities sharing it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub carried: BTreeMap<String, BTreeMap<String, String>>,
    /// Part 11: the community's work table, the vouchers kept only as
    /// another's basis, and the node's database. Not in files from before
    /// the harness recorded them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<Kept>,
    /// Part 5's database time: what the node's writes to its work tables
    /// took that day, in wall time, taken at the day's end and before the
    /// node stops. Not in files from before the harness recorded it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_db: Option<WorkDbTime>,
}

/// What a node keeps beside its live records' bytes (part 11), and its
/// work tables against their bounds (part 5).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    /// The community's work tables at their highest that day, each read
    /// every hour and at the day's end; and how many of those readings
    /// found each at its bound.
    pub work: WorkTables,
    pub at_bound: AtBound,
    /// At the day's end: the vouchers it keeps only because a held record
    /// names them or a walk waits on them, past their own 60 days, with
    /// their bytes.
    pub basis_only: Held,
    /// Its database, every table and index, in bytes; and of it the tables
    /// a voucher's walk and chain keep (`VOUCHER_TABLES`) with their
    /// indexes.
    pub db_bytes: u64,
    pub voucher_db_bytes: u64,
}

/// How many of a day's readings of a node's work tables found each at its
/// bound in one community (`WorkTables::BOUNDS`), of how many readings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtBound {
    pub readings: u64,
    pub subjects: u64,
    pub waiting: u64,
    pub most_sets: u64,
    pub assignments: u64,
    pub blocks: u64,
}

impl AtBound {
    /// Counts one reading, `tables`.
    pub fn count(&mut self, tables: &WorkTables) {
        let b = WorkTables::BOUNDS;
        self.readings += 1;
        self.subjects += u64::from(tables.subjects >= b.subjects);
        self.waiting += u64::from(tables.waiting >= b.waiting);
        self.most_sets += u64::from(tables.most_sets >= b.most_sets);
        self.assignments += u64::from(tables.assignments >= b.assignments);
        self.blocks += u64::from(tables.blocks >= b.blocks);
    }
}

/// The tables a node keeps for vouchers' walks and chains: each voucher's
/// verdict, the vouchers walks wait on, and what each record needs, which
/// is mostly vouchers' bases.
pub const VOUCHER_TABLES: &[&str] = &["community_walk", "community_walk_waits", "community_deps"];

/// A node's room for its community at a day's end, as its subscription
/// says it, and the sponsorships it keeps (part 12).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    /// The subscription's state: `Active`, `Paused`, `Checking`, or `none`.
    pub state: String,
    /// It shows nothing until it has caught up again.
    pub catching_up: bool,
    /// What the node tells its owner about the subscription.
    pub problems: Vec<String>,
    /// Bytes of the community's files it holds, and how many files.
    pub files_bytes: u64,
    pub files: u64,
    /// Bytes of the community's records it keeps, and of the essential
    /// ones among them: those it never lets go for room.
    pub records_bytes: u64,
    pub essential_bytes: u64,
    /// The community's share of the owner's budget.
    pub share_bytes: u64,
    /// Sponsorships and sponsorship withdrawals among its live records.
    pub sponsorships: usize,
    pub withdrawals: usize,
    /// Withdrawals it holds whose sponsorship it doesn't: the
    /// sponsorships' IDs.
    pub unkept: Vec<String>,
    /// Withdrawals it held at an earlier day's end and doesn't now.
    pub lost: Vec<String>,
}

/// A membership withdrawal or a return from one, as a node holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub id: String,
    /// `membership_withdrawal` or `membership_reactivation`.
    pub kind: String,
    /// Whose it is.
    pub actor: String,
    pub published_ms: i64,
}

/// A node's live records of one kind: how many, and their signed bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub records: usize,
    pub bytes: u64,
}

/// A test day of the run, as `run.jsonl` lists it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RunDay {
    pub day: i64,
    pub wall_secs: f64,
    pub cpu_secs: f64,
    pub peak_memory: u64,
    pub nodes: usize,
    pub online: usize,
}

/// One round of the world as the harness ran it, as `schedule.jsonl` lists
/// it: when it was due on the test clock, when it began on it, and its wall
/// time until every node online had ended its round. Every node's round
/// runs at once, and the next waits for them all, so a round begins late
/// only by as much as the acts before it or the round before ran past the
/// 3 minutes between rounds: the simulation's schedule, not a node's own.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScheduleLine {
    pub due_ms: i64,
    pub began_ms: i64,
    pub took_us: u64,
}

/// One round of a copied world (part 5), as its `rounds.jsonl` lists it:
/// each node's wall time on the round and, of that, on its `worker`
/// questions, in microseconds, by its place in the copy's `nodes.json` (0
/// for a node away); the questions asked in it; and the nodes whose
/// questions stopped at the time budget.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RoundLine {
    pub at_ms: i64,
    pub round_us: Vec<u64>,
    pub workers_us: Vec<u64>,
    pub asked: u64,
    pub cut_short: u64,
}

/// How a copied world ran (part 5), as its `copy.json` says: the day of
/// the world it was copied from, the days it ran from then, whether its
/// nodes asked `worker` questions, and whether they kept the standing event
/// log (copies from before 2026-12-19 all did).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopyMeta {
    pub day: i64,
    pub days: i64,
    pub ask_workers: bool,
    #[serde(default = "logged")]
    pub log: bool,
    pub t0_ms: i64,
    pub wall_secs: u64,
}

fn logged() -> bool {
    true
}

/// Appends JSON lines to a file.
pub struct Lines(BufWriter<File>);

impl Lines {
    pub fn create(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Ok(Self(BufWriter::new(
            File::create(path).with_context(|| path.display().to_string())?,
        )))
    }

    /// Opens `path` to add lines to what it holds, making it if it isn't
    /// there.
    pub fn append(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Ok(Self(BufWriter::new(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .with_context(|| path.display().to_string())?,
        )))
    }

    /// Writes `value` as one line, and returns its bytes.
    pub fn put(&mut self, value: &impl Serialize) -> Result<u64> {
        let mut line = serde_json::to_vec(value)?;
        line.push(b'\n');
        self.0.write_all(&line)?;
        Ok(line.len() as u64)
    }

    pub fn flush(&mut self) -> Result<()> {
        Ok(self.0.flush()?)
    }
}

/// Reads a JSON-lines file.
pub fn read_lines<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Vec<T>> {
    let file = File::open(path).with_context(|| path.display().to_string())?;
    BufReader::new(file)
        .lines()
        .enumerate()
        .map(|(i, l)| {
            serde_json::from_str(&l?).with_context(|| format!("{}:{}", path.display(), i + 1))
        })
        .collect()
}

/// What a node holds of a community at one moment.
#[derive(Debug, Clone, Default)]
pub struct Records {
    /// The membership-scope records, with the founding record: how many,
    /// and a hash of their sorted IDs.
    pub scope_records: usize,
    pub scope_hash: String,
    /// Of those, the records nodes pass on (all but a subscriber's
    /// declaration and its withdrawal), counted and hashed the same way.
    pub shared_records: usize,
    pub shared_hash: String,
    /// Every live record, by kind.
    pub kinds: BTreeMap<String, Held>,
    /// The membership withdrawals and returns among them.
    pub links: Vec<Link>,
    /// The sponsorships among them, and each sponsorship withdrawal with
    /// the sponsorship it names.
    pub sponsorships: Vec<ObjectId>,
    pub sponsorship_withdrawals: Vec<(ObjectId, ObjectId)>,
    /// The vouchers among them kept only as another's basis (part 11).
    pub basis_only: Held,
}

/// One hash of `ids`, sorted.
fn hash_of(ids: &mut [ObjectId]) -> String {
    ids.sort_unstable();
    let mut all = Vec::with_capacity(ids.len() * 32);
    for id in ids.iter() {
        all.extend_from_slice(id.as_bytes());
    }
    ObjectId::of(&all).to_string()
}

/// The live records `node` holds in `community`: its membership-scope
/// records with the founding record, counted and hashed, those of them
/// nodes pass on, all of them by kind, and the vouchers kept only as
/// another's basis.
pub fn records_of(node: &Node, community: &CommunityId) -> Result<Records> {
    let basis: std::collections::BTreeSet<ObjectId> = node
        .community_vouchers_kept_as_basis(community)?
        .into_iter()
        .collect();
    let mut basis_only = Held::default();
    let mut ids: Vec<ObjectId> = Vec::new();
    let mut shared: Vec<ObjectId> = Vec::new();
    let mut kinds: BTreeMap<String, Held> = BTreeMap::new();
    let mut links: Vec<Link> = Vec::new();
    let mut sponsorships: Vec<ObjectId> = Vec::new();
    let mut sponsorship_withdrawals: Vec<(ObjectId, ObjectId)> = Vec::new();
    for id in node.community_live(community)? {
        let Some(obj) = node.community_record(&id)? else {
            continue;
        };
        let Ok(Payload::Community(record)) = obj.stored_payload() else {
            continue;
        };
        let held = kinds.entry(record.body.kind().to_string()).or_default();
        held.records += 1;
        held.bytes += obj.payload_bytes().len() as u64;
        if basis.contains(&id) {
            basis_only.records += 1;
            basis_only.bytes += obj.payload_bytes().len() as u64;
        }
        if matches!(
            record.body,
            CommunityBody::MembershipWithdrawal(_) | CommunityBody::MembershipReactivation(_)
        ) {
            links.push(Link {
                id: id.to_string(),
                kind: record.body.kind().to_string(),
                actor: record.actor.to_string(),
                published_ms: osp_proto::parse_rfc3339_ms(&record.published).unwrap_or(0),
            });
        }
        match &record.body {
            CommunityBody::Sponsorship(_) => sponsorships.push(id),
            CommunityBody::SponsorshipWithdrawal(w) => {
                sponsorship_withdrawals.push((id, w.sponsorship));
            }
            _ => {}
        }
        let founding = record.community.is_none();
        let membership = matches!(record.body.scope(), KindScope::Is(Scope::Membership));
        if founding || membership {
            ids.push(id);
            // A declaration and its withdrawal stay on their owner's node
            // (`OWN_ONLY` in the node's store).
            let own_only = matches!(
                record.body,
                CommunityBody::Participation(_) | CommunityBody::Withdrawal(_)
            );
            if !own_only {
                shared.push(id);
            }
        }
    }
    Ok(Records {
        scope_records: ids.len(),
        scope_hash: hash_of(&mut ids),
        shared_records: shared.len(),
        shared_hash: hash_of(&mut shared),
        kinds,
        links,
        sponsorships,
        sponsorship_withdrawals,
        basis_only,
    })
}

/// Whether a standing row is a member's: a Reader or above, recognized.
pub fn is_member(row: &str) -> bool {
    let mut words = row.split(' ');
    let level = words.next().unwrap_or("");
    let status = words.next().unwrap_or("");
    status == "member" && matches!(level, "reader" | "writer" | "moderator" | "founder")
}

/// One node's event stream, checked for completeness: sessions numbered
/// from 0 with no gap, each opened by `Started` and closed by `Stopped`.
#[derive(Debug, Clone, Default)]
pub struct Stream {
    pub events: u64,
    pub sessions: usize,
    /// Each break: the line, and what was wrong.
    pub breaks: Vec<(usize, String)>,
}

impl Stream {
    pub fn complete(&self) -> bool {
        self.breaks.is_empty() && self.sessions > 0
    }
}

/// Checks the event stream in `path`. Events are read as plain JSON, so
/// the check depends only on `seq` and each event's name.
pub fn check_stream(path: &Path) -> Result<Stream> {
    let mut s = Stream::default();
    let file = File::open(path).with_context(|| path.display().to_string())?;
    // The next number due, and whether the open session has stopped.
    let mut next: Option<u64> = None;
    let mut stopped = true;
    for (i, line) in BufReader::new(file).lines().enumerate() {
        let n = i + 1;
        let v: serde_json::Value =
            serde_json::from_str(&line?).with_context(|| format!("{}:{n}", path.display()))?;
        let seq = v["seq"].as_u64();
        let name = v["event"]
            .as_object()
            .and_then(|o| o.keys().next().cloned())
            .unwrap_or_default();
        s.events += 1;
        let Some(seq) = seq else {
            s.breaks.push((n, "no sequence number".into()));
            continue;
        };
        if name == "Started" {
            if !stopped {
                s.breaks
                    .push((n, "a session began before the last one stopped".into()));
            }
            if seq != 0 {
                s.breaks
                    .push((n, format!("a session began at {seq}, not 0")));
            }
            s.sessions += 1;
            stopped = false;
            next = Some(seq + 1);
            continue;
        }
        match next {
            None => s.breaks.push((n, "an event before any session".into())),
            Some(_) if stopped => s.breaks.push((n, format!("{name} after `Stopped`"))),
            Some(due) if seq != due => {
                s.breaks.push((n, format!("{seq} where {due} was due")));
            }
            Some(_) => {}
        }
        next = Some(seq + 1);
        if name == "Stopped" {
            stopped = true;
        }
    }
    if !stopped {
        s.breaks.push((
            s.events as usize,
            "the last session has no `Stopped`".into(),
        ));
    }
    Ok(s)
}

/// Reads a node's events, leaving out any line that doesn't parse: the
/// stream check already counts it as a break, so the node's integrity marks
/// are inconclusive either way. Returns the events and the lines left out.
pub fn read_events(path: &Path) -> Result<(Vec<Logged>, usize)> {
    let file = File::open(path).with_context(|| path.display().to_string())?;
    let (mut events, mut bad) = (Vec::new(), 0);
    for line in BufReader::new(file).lines() {
        match serde_json::from_str(&line?) {
            Ok(e) => events.push(e),
            Err(_) => bad += 1,
        }
    }
    Ok((events, bad))
}

/// Writes `events` to `out`, returning how many and their bytes.
pub fn write_events(out: &mut Lines, events: &[Logged]) -> Result<(u64, u64)> {
    let mut bytes = 0;
    for e in events {
        bytes += out.put(e)?;
    }
    Ok((events.len() as u64, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stream of `(seq, event name)` lines, checked.
    fn check(lines: &[(u64, &str)]) -> Stream {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.jsonl");
        let text: String = lines
            .iter()
            .map(|(seq, name)| {
                format!("{{\"seq\":{seq},\"event\":{{\"{name}\":{{\"at_ms\":0}}}}}}\n")
            })
            .collect();
        std::fs::write(&path, text).unwrap();
        check_stream(&path).unwrap()
    }

    #[test]
    fn two_whole_sessions_are_complete() {
        let s = check(&[
            (0, "Started"),
            (1, "Asked"),
            (2, "Stopped"),
            (0, "Started"),
            (1, "Stopped"),
        ]);
        assert!(s.complete(), "{:?}", s.breaks);
        assert_eq!((s.sessions, s.events), (2, 5));
    }

    #[test]
    fn a_gap_a_lost_stop_and_an_unended_session_are_each_breaks() {
        let gap = check(&[(0, "Started"), (2, "Asked"), (3, "Stopped")]);
        assert_eq!(gap.breaks, [(2, "2 where 1 was due".to_string())]);
        let restarted = check(&[(0, "Started"), (1, "Asked"), (0, "Started"), (1, "Stopped")]);
        assert_eq!(
            restarted.breaks,
            [(3, "a session began before the last one stopped".to_string())]
        );
        let unended = check(&[(0, "Started"), (1, "Asked")]);
        assert_eq!(
            unended.breaks,
            [(2, "the last session has no `Stopped`".to_string())]
        );
        let nothing = check(&[]);
        assert!(!nothing.complete(), "no session isn't a complete stream");
        let late = check(&[(0, "Started"), (1, "Stopped"), (2, "Asked")]);
        assert_eq!(late.breaks, [(3, "Asked after `Stopped`".to_string())]);
    }
}
