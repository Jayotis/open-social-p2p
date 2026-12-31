//! The marks and measures of a world of threads, read from its files and
//! from nothing else: `judge` never asks a node anything, so a report can
//! be built again from a run's directory long after, and a file changed
//! by hand changes the verdict (which is how the small world in CI shows
//! that each mark notices what it's for).
//!
//! **Integrity and delivery are judged apart.** An integrity mark is a
//! count that must be zero whatever the network did: a deleted reply's
//! words shown, two nodes with the same evidence giving two answers, a
//! placement confirmed on fewer than two witnesses. A delivery mark is a
//! share within a time, and each miss is put down to a cause from the
//! record: nobody the node pulls from had it, or it was offered and not
//! taken (with the reason the node logged, or without one).
//!
//! A mark with nothing to judge reads `not_judged`, never `met`.
//!
//! What isn't judged here is listed at the report's end
//! (`NOT_JUDGED`), as the plan's marks name it.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, hash_map::Entry},
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use osp_node::{
    DiscussionGone, GoneWhy,
    community::{CameAs, Logged, PullReceived, StandingEvent},
};
use osp_proto::{
    community::{CommunityId, thread_id},
    placement::WITNESS_WITHIN_MS,
    standing::{MIN_ISSUERS, valid_at},
};
use serde::{Deserialize, Serialize};

use super::{
    DAY_MS, Did, HOUR_MS, MINUTE_MS, Meta, NodeInfo, ROUND_MS, Role,
    again::{Again, Follow, Followed, Replies, StoredAgain, Traffic},
    credited,
    hostile::{A_DAY, Asked, FloodRec},
    seen::{DELETED, DayLine, HourLine, LIVE, MOVED, PulledSum, Rec, SHOWN, TEXT, ThreadSeen},
};
use crate::{
    hosting::{quantile, show},
    standing::{RunDay, check_stream, read_lines},
};

mod counted;
mod reopened;

/// A reply offered must be held, or its reason logged, within this.
const TAKEN_WITHIN_MS: i64 = 2 * ROUND_MS;
/// A record waits for what it names for this long at most.
const WAITS_MS: i64 = 20 * MINUTE_MS;
/// A delivery mark's share.
const SHARE: f64 = 0.95;
/// A placed post's file is held within this (stage 4.6's mark).
const FILE_WITHIN_MS: i64 = 6 * HOUR_MS;
/// A day on which more than this many in a hundred of the pulls made,
/// over every node, timed out has its time marks read as inconclusive:
/// the machine didn't keep up (the plan, "The check that the machine kept
/// up").
const TIMED_OUT_PULLS_PERCENT: u64 = 2;
/// In a copy's files: what its world's owners took back, deleted and
/// resigned before the copy's first day (`Did`, a line each).
pub const BEFORE: &str = "before.jsonl";
/// A visitor's node holds at most this of its visits.
const VISITS_BYTES: u64 = 32 << 20;
/// How long a node keeps discussion.
const HORIZON_MS: i64 = 30 * DAY_MS;
const EXAMPLES: usize = 8;
/// The room a node wants free before it fetches an ordinary record
/// (`osp-node`'s `community_budget`).
const SMALL_RECORD: u64 = 1024;
/// A pull reads at most this many pages of a list, and of a path.
const PULL_PAGES: u32 = 10;
/// What may wait in the pending table: in a community, and on a node.
const PENDING_COMMUNITY: u64 = 200;
const PENDING_NODE: u64 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Met,
    Missed,
    /// Nothing in the run for the mark to judge.
    NotJudged,
    /// Nothing judged failed, and part of what the mark is about, or all
    /// of it, couldn't be established either way: not met. Only a mark
    /// that says so gives it ([`Mark::met_only_if_whole`]).
    Inconclusive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    /// A count that must be zero.
    Integrity,
    /// A share within a time.
    Delivery,
}

/// One mark's verdict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub key: String,
    /// The plan's aim, 1 to 8; 0 for the run's own.
    pub aim: u8,
    pub sort: Sort,
    pub says: String,
    pub verdict: Verdict,
    /// What was judged, what failed, and what couldn't be judged, with
    /// why in `note`.
    pub judged: u64,
    pub failed: u64,
    pub inconclusive: u64,
    pub examples: Vec<String>,
    pub note: String,
}

/// A line of `flood.jsonl`, for a test that changes one.
pub type FloodLine = FloodRec;

/// A run, judged.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Judged {
    pub marks: Vec<Mark>,
    /// What the harness did and what the nodes held, by name.
    pub counts: BTreeMap<String, u64>,
    /// What each subscriber's node was sent, by its name.
    #[serde(default)]
    pub nodes: BTreeMap<String, NodeCost>,
    /// What each identity holds among the newcomers' on each node in the
    /// end, as the judge adds it up ([`Followed::holds`]). In no file: a
    /// test holds it against the nodes' own rows.
    #[serde(skip)]
    pub newcomers_hold: BTreeMap<String, BTreeMap<String, u64>>,
    #[serde(skip)]
    pub report: String,
}

/// What one subscriber's node was sent over the run, and what its rounds
/// took.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeCost {
    /// Newcomers' replies that came to it, and those that came again.
    pub newcomers: Traffic,
    /// What its pulls received, in the bytes of its peers' answers.
    pub received: PullReceived,
    /// Records Mallory's nodes sent it, and their bytes.
    pub from_mallory: (u64, u64),
    pub rounds: u64,
    /// Wall time of its rounds, in all and the longest.
    pub round_ms: u64,
    pub round_ms_max: u64,
    /// Statements its database ran in its rounds and steps of SQLite's
    /// engine, where the run counted them.
    #[serde(default)]
    pub database: Option<(u64, u64)>,
}

impl NodeCost {
    /// Every byte its pulls received.
    pub fn received_bytes(&self) -> u64 {
        let r = &self.received;
        r.discussion_list_bytes + r.other_list_bytes + r.path_bytes + r.thread_bytes + r.get_bytes
    }
}

impl Mark {
    /// For a mark that is met only when everything it is about was
    /// established: with no failure and anything left inconclusive it is
    /// inconclusive. So it is when nothing at all was judged: a run with
    /// only what couldn't be established has something to judge, and
    /// isn't one with nothing.
    fn met_only_if_whole(mut self) -> Self {
        if self.verdict != Verdict::Missed && self.inconclusive > 0 {
            self.verdict = Verdict::Inconclusive;
        }
        self
    }
}

impl Judged {
    pub fn mark(&self, key: &str) -> Option<&Mark> {
        self.marks.iter().find(|m| m.key == key)
    }
}

#[derive(Default)]
struct Tally {
    judged: u64,
    failed: u64,
    inconclusive: u64,
    examples: Vec<String>,
}

impl Tally {
    fn ok(&mut self) {
        self.judged += 1;
    }

    fn fail(&mut self, example: impl FnOnce() -> String) {
        self.judged += 1;
        self.failed += 1;
        if self.examples.len() < EXAMPLES {
            self.examples.push(example());
        }
    }

    fn check(&mut self, good: bool, example: impl FnOnce() -> String) {
        if good { self.ok() } else { self.fail(example) }
    }

    fn mark(self, key: &str, aim: u8, sort: Sort, says: &str, note: impl Into<String>) -> Mark {
        Mark {
            key: key.into(),
            aim,
            sort,
            says: says.into(),
            verdict: if self.failed > 0 {
                Verdict::Missed
            } else if self.judged == 0 {
                Verdict::NotJudged
            } else {
                Verdict::Met
            },
            judged: self.judged,
            failed: self.failed,
            inconclusive: self.inconclusive,
            examples: self.examples,
            note: note.into(),
        }
    }
}

/// Credited work, tallied once each credited day was followed to its
/// evidence. Judged: each verified day, each wrongly credited day and
/// each row compared. Failed: the wrongly credited days, and each row or
/// source a log never credited. Inconclusive: what couldn't be
/// established either way.
fn credit_tally(credited: &credited::Verified) -> Tally {
    Tally {
        judged: credited.verified_days + credited.wrong.len() as u64 + credited.table_rows,
        failed: (credited.wrong.len() + credited.unlogged.len()) as u64,
        inconclusive: credited.unverified_days
            + credited.before_log
            + credited.rows_before_log
            + (credited.disagreements.len()
                + credited.absent.len()
                + credited.tables_unread
                + credited.homes_absent) as u64,
        examples: credited
            .wrong
            .iter()
            .map(|wrong| wrong.says.clone())
            .chain(credited.unlogged.iter().cloned())
            .take(EXAMPLES)
            .collect(),
    }
}

/// What the plan marks and this doesn't judge, with why.
const NOT_JUDGED: &[&str] = &[
    "Aim 2: agreement leaves out how a node says a reply's author stands (member, vouched, newcomer): that \
     answer rests on every voucher the node holds, which the lines don't list. Where two nodes with the same \
     evidence differ on it, it is counted above.",
    "Aim 4: that the newcomers are sure of their tenth of discussion's half: where members' replies have \
     borrowed it, a newcomer's reply takes it back, up to the tenth and no further. A run's files say what \
     went and why, never what a node's newcomers held at the moment something was refused, so this is a \
     node-test mark: the store's test `newcomers_are_sure_of_a_tenth_and_one_who_floods_loses_its_own_first` \
     holds the rule, and the node test `community_flood` the bound from above on a node under a flood. \
     The marks here hold the other side: nothing of a member's and no copy of a file goes for a \
     newcomer's reply past the tenth.",
    "Aim 5: that Ken's node asks for no reply dated before its horizon but as context. A node's asks don't say \
     which were for context.",
    "Aim 5: a page of an opened thread is at most 100 records and a request at most 60 seconds. The node \
     tests hold both; the harness's log has what each opening brought.",
    "Aim 6: that a witness's node had read its peers' lists to their end before it signed. A receipt doesn't \
     say, and the node test holds it; witnesses are judged here on who they are and when they signed. Who \
     could have witnessed a placement is judged the same way: a member whose node took it in time counts, \
     whether or not that node had read its lists to their end, so a miss of that mark names the members \
     for its reader.",
    "Aim 7: stage 4.6's other marks for files (their copies and who holds them) and stage 5.6's for \
     credited work, which their own worlds' judges read (`osp-hosting`, `osp-standing`). A placed post's \
     file within 6 hours is judged above. Credited work is verified here by stage 5.6's judge of \
     crediting, run on these worlds' files (`credited_work_verified`); its marks for time to membership, \
     vouchers and the dishonest ways stay with its own worlds.",
    "Aim 8: that every request served for an opened thread came from a viewing endpoint. The serving node \
     logs no asker's endpoint, by design, so a run's files have nothing to read it from: the node tests hold it.",
];

struct Run {
    dir: PathBuf,
    meta: Meta,
    nodes: Vec<NodeInfo>,
    did: Vec<Did>,
    /// A copy: what its world's earlier days took back, deleted and
    /// resigned, taken over as the copy began. Empty in a world, and in
    /// a copy made before 2026-12-29.
    before: Vec<Did>,
    recs: Vec<Rec>,
    rec_n: HashMap<String, u32>,
    by_name: HashMap<String, usize>,
    by_media: HashMap<String, usize>,
    by_identity: HashMap<String, usize>,
    /// A community's ID to its name.
    community: HashMap<String, String>,
    /// A thread's name to its post.
    post_of_thread: HashMap<String, String>,
    first_day: i64,
    start_ms: i64,
    end_ms: i64,
    /// When a node left its community for good, and the spans a node was
    /// cut off.
    left: HashMap<usize, i64>,
    away: Vec<(usize, i64, i64)>,
    /// World C: every reaction Mallory's nodes held, by ID, and what
    /// each asker asked of each of them in each round.
    flood: HashMap<String, FloodRec>,
    asked: Vec<Asked>,
    /// The flood's identities, and the endpoints of Mallory's nodes.
    flood_authors: HashSet<String>,
    mallory: HashSet<String>,
    /// Every voucher the register holds, by its subject: its issuer and
    /// its date.
    vouchers: HashMap<String, Vec<(String, i64)>>,
    /// The notes the harness had members write for a comparison (world
    /// D's control), by ID: the other `fixture_note` records are stage
    /// 4.6's own, its posts' announcements.
    noted: HashSet<String>,
}

impl Run {
    fn load(dir: &Path) -> Result<Run> {
        let read = |name: &str| -> Result<Vec<u8>> {
            std::fs::read(dir.join(name)).with_context(|| dir.join(name).display().to_string())
        };
        let meta: Meta = serde_json::from_slice(&read("meta.json")?)?;
        let nodes: Vec<NodeInfo> = serde_json::from_slice(&read("nodes.json")?)?;
        let did: Vec<Did> = read_lines(&dir.join("harness.jsonl"))?;
        let before: Vec<Did> = match dir.join(BEFORE) {
            path if path.exists() => read_lines(&path)?,
            _ => Vec::new(),
        };
        let mut recs: Vec<Rec> = read_lines(&dir.join("records.jsonl"))?;
        recs.sort_by_key(|r| r.n);
        recs.dedup_by_key(|r| r.n);
        anyhow::ensure!(
            recs.iter().enumerate().all(|(i, r)| r.n as usize == i),
            "records.jsonl's numbers aren't 0, 1, 2 and so on"
        );
        let rec_n = recs.iter().map(|r| (r.id.clone(), r.n)).collect();
        let index = |key: fn(&NodeInfo) -> &String| -> HashMap<String, usize> {
            nodes
                .iter()
                .enumerate()
                .map(|(i, n)| (key(n).clone(), i))
                .collect()
        };
        let (by_name, by_media, by_identity) = (
            index(|n| &n.name),
            index(|n| &n.media),
            index(|n| &n.identity),
        );
        let mut community = HashMap::new();
        for d in &did {
            if let Did::Founded {
                community: name,
                id,
                ..
            } = d
            {
                community.insert(id.clone(), name.clone());
            }
        }
        // A copy's harness log begins after the founding: a record by one
        // of a community's subscribers names it.
        for r in &recs {
            if !community.contains_key(&r.community)
                && let Some(&a) = by_identity.get(&r.author)
                && !nodes[a].community.is_empty()
            {
                community.insert(r.community.clone(), nodes[a].community.clone());
            }
        }
        let mut post_of_thread = HashMap::new();
        for r in recs.iter().filter(|r| r.kind == "placement") {
            if let (Some(post), Ok(c)) = (&r.names, r.community.parse::<CommunityId>())
                && let Ok(p) = post.parse()
            {
                post_of_thread.insert(thread_id(&c, &p).to_string(), post.clone());
            }
        }
        let (first_day, days) = meta
            .copy
            .map_or((0, meta.settings.days), |c| (c.from_day, c.days));
        let start_ms = meta.t0_ms + first_day * DAY_MS;
        let end_ms = start_ms + days * DAY_MS;
        let mut left = HashMap::new();
        let mut away = Vec::new();
        let mut went: HashMap<usize, i64> = HashMap::new();
        for d in &did {
            match d {
                Did::Left { node, at_ms, .. } => {
                    if let Some(&x) = by_name.get(node) {
                        left.insert(x, *at_ms);
                    }
                }
                Did::Away { node, back, at_ms } => {
                    let Some(&x) = by_name.get(node) else {
                        continue;
                    };
                    if *back {
                        if let Some(from) = went.remove(&x) {
                            away.push((x, from, *at_ms));
                        }
                    } else {
                        went.insert(x, *at_ms);
                    }
                }
                _ => {}
            }
        }
        away.extend(went.into_iter().map(|(x, from)| (x, from, i64::MAX)));
        let lines_if_there = |name: &str| dir.join(name).exists().then(|| dir.join(name));
        let flood = match lines_if_there("flood.jsonl") {
            Some(path) => read_lines::<FloodRec>(&path)?
                .into_iter()
                .map(|f| (f.id.clone(), f))
                .collect(),
            None => HashMap::new(),
        };
        let asked = match lines_if_there("mallory.jsonl") {
            Some(path) => read_lines::<Asked>(&path)?,
            None => Vec::new(),
        };
        let flood: HashMap<String, FloodRec> = flood;
        let flood_authors = flood.values().map(|f| f.author.clone()).collect();
        let mallory = match lines_if_there("mallory.json") {
            Some(path) => serde_json::from_slice::<Vec<serde_json::Value>>(&std::fs::read(path)?)?
                .iter()
                .filter_map(|m| m["endpoint"].as_str().map(str::to_string))
                .collect(),
            None => HashSet::new(),
        };
        let mut vouchers: HashMap<String, Vec<(String, i64)>> = HashMap::new();
        for v in recs.iter().filter(|r| r.kind == "membership_voucher") {
            if let Some(subject) = &v.subject {
                vouchers
                    .entry(subject.clone())
                    .or_default()
                    .push((v.author.clone(), v.published_ms));
            }
        }
        let noted = did
            .iter()
            .filter_map(|d| match d {
                Did::Noted { note, .. } => Some(note.clone()),
                _ => None,
            })
            .collect();
        Ok(Run {
            dir: dir.to_path_buf(),
            meta,
            nodes,
            did,
            before,
            recs,
            rec_n,
            by_name,
            by_media,
            by_identity,
            community,
            post_of_thread,
            first_day,
            start_ms,
            end_ms,
            left,
            away,
            flood,
            asked,
            flood_authors,
            mallory,
            vouchers,
            noted,
        })
    }

    fn node_dir(&self, x: usize) -> PathBuf {
        self.dir
            .join("nodes")
            .join(self.nodes[x].name.to_lowercase())
    }

    fn rec(&self, n: u32) -> &Rec {
        &self.recs[n as usize]
    }

    fn rec_by_id(&self, id: &str) -> Option<&Rec> {
        self.rec_n.get(id).map(|&n| self.rec(n))
    }

    fn author(&self, rec: &Rec) -> Option<usize> {
        self.by_identity.get(&rec.author).copied()
    }

    fn name(&self, x: usize) -> &str {
        &self.nodes[x].name
    }

    fn day_of(&self, at_ms: i64) -> i64 {
        (at_ms - self.meta.t0_ms).div_euclid(DAY_MS)
    }

    /// A time as "day 3, 14:05".
    fn when(&self, at_ms: i64) -> String {
        let into = (at_ms - self.meta.t0_ms).rem_euclid(DAY_MS);
        format!(
            "day {}, {:02}:{:02}",
            self.day_of(at_ms),
            into / HOUR_MS,
            into % HOUR_MS / MINUTE_MS
        )
    }

    fn short(id: &str) -> &str {
        &id[..id.len().min(8)]
    }

    /// Whether `x` is a subscriber of `community` (by ID) who was there
    /// and reachable from `from_ms` to `to_ms`.
    fn there(&self, x: usize, community: &str, from_ms: i64, to_ms: i64) -> bool {
        self.community.get(community) == Some(&self.nodes[x].community)
            && self.on(x, from_ms, to_ms)
    }

    /// Whether `x` is a subscriber who was in its community and reachable
    /// from `from_ms` to `to_ms`.
    fn on(&self, x: usize, from_ms: i64, to_ms: i64) -> bool {
        let n = &self.nodes[x];
        n.role != Role::Visitor
            && n.joined_ms <= from_ms
            && self.left.get(&x).is_none_or(|&at| at > to_ms)
            && !self
                .away
                .iter()
                .any(|&(a, from, to)| a == x && from <= to_ms && to >= from_ms)
    }

    /// The name of the node one of whose endpoints is `endpoint`, or the
    /// endpoint cut short.
    fn by_endpoint(&self, endpoint: &str) -> String {
        self.nodes
            .iter()
            .find(|n| n.media == endpoint || n.endpoints.iter().any(|e| e == endpoint))
            .map_or_else(|| Run::short(endpoint).to_string(), |n| n.name.clone())
    }

    /// When `x` held `r`: from its signed date if `x`'s owner wrote it,
    /// and else from when its node stored it.
    fn held_at(&self, ev: &Events, x: usize, r: &Rec) -> Option<i64> {
        if self.author(r) == Some(x) {
            Some(r.published_ms)
        } else {
            ev.arrived[x].get(&r.n).copied()
        }
    }

    /// A founding member, by identity.
    fn founding(&self, identity: &str) -> bool {
        self.by_identity
            .get(identity)
            .is_some_and(|&x| self.nodes[x].role.founding())
    }

    /// Whether `x`'s owner was a recognized member at `at_ms`, as far as
    /// a run's files say: a founding member, or one the register holds
    /// vouchers for from two issuers, each valid then. (A node walks each
    /// issuer's own standing too; the files don't hold that walk.)
    fn member_at(&self, x: usize, at_ms: i64) -> bool {
        let n = &self.nodes[x];
        if n.role.founding() {
            return true;
        }
        let issuers: BTreeSet<&str> = self
            .vouchers
            .get(&n.identity)
            .into_iter()
            .flatten()
            .filter(|(issuer, published)| *issuer != n.identity && valid_at(*published, at_ms))
            .map(|(issuer, _)| issuer.as_str())
            .collect();
        issuers.len() >= MIN_ISSUERS
    }

    /// The subscribers who could have witnessed placement `p`, whatever
    /// receipts came of it (ADR 0049, 6.1): a recognized member at the
    /// placement's date, neither its author nor its sponsor, whose node
    /// took the placement within 24 hours of that date and was there and
    /// reachable when it did. Not read: whether her node had read its
    /// peers' lists to their end then (`NOT_JUDGED`).
    fn could_witness(&self, ev: &Events, p: &Rec) -> Vec<usize> {
        let made = p.published_ms;
        (0..self.nodes.len())
            .filter(|&x| {
                let n = &self.nodes[x];
                n.identity != p.author
                    && Some(&n.identity) != p.subject.as_ref()
                    && self.member_at(x, made)
                    && self.held_at(ev, x, p).is_some_and(|at| {
                        at <= made + WITNESS_WITHIN_MS && self.there(x, &p.community, at, at)
                    })
            })
            .collect()
    }

    /// The identity of each Writer who resigned, and when.
    fn resigned(&self) -> HashMap<&str, i64> {
        self.before
            .iter()
            .chain(&self.did)
            .filter_map(|did| match did {
                Did::Resigned { node, at_ms, .. } => Some((
                    self.nodes[*self.by_name.get(node)?].identity.as_str(),
                    *at_ms,
                )),
                _ => None,
            })
            .collect()
    }

    /// The closed intervals of a thread among the closures and
    /// reopenings `held`, by their numbers.
    fn closed_spans(&self, held: impl Iterator<Item = u32>) -> Vec<(i64, i64)> {
        let held: Vec<&Rec> = held.map(|n| self.rec(n)).collect();
        held.iter()
            .filter(|r| r.kind == "thread_closure")
            .map(|c| {
                let reopened = held
                    .iter()
                    .filter(|r| r.kind == "thread_reopening" && r.names.as_ref() == Some(&c.id))
                    .map(|r| r.published_ms)
                    .min();
                (c.published_ms, reopened.unwrap_or(i64::MAX))
            })
            .collect()
    }

    /// The receipts among `held` that witness placement `p`: its eligible
    /// independent witnesses, each with its earliest receipt.
    fn witnesses(&self, p: &Rec, held: impl Iterator<Item = u32>) -> BTreeMap<String, u32> {
        let mut by: BTreeMap<String, u32> = BTreeMap::new();
        for n in held {
            let r = self.rec(n);
            let eligible = r.kind == "receipt"
                && r.names.as_ref() == Some(&p.id)
                && r.author != p.author
                && Some(&r.author) != p.subject.as_ref()
                && osp_proto::placement::in_time(p.published_ms, r.published_ms)
                && ((r.founding && self.founding(&r.author)) || !r.vouchers.is_empty());
            if eligible {
                let first = by.entry(r.author.clone()).or_insert(n);
                if self.rec(*first).published_ms > r.published_ms {
                    *first = n;
                }
            }
        }
        by
    }
}

/// What the event logs say, node by node.
#[derive(Default)]
struct Events {
    /// When each node first stored each record, by the record's number.
    arrived: Vec<HashMap<u32, i64>>,
    /// When it stored one again, each time: it had let it go since.
    again: Vec<HashMap<u32, Vec<i64>>>,
    /// When each node first declined each reply because its thread was
    /// closed at its date. None in a run whose log doesn't tell those
    /// apart (`Meta::files`).
    declined: Vec<HashMap<u32, i64>>,
    /// When each node was first offered each record: asked for it, passed
    /// it by, or had it come.
    offered: Vec<HashMap<u32, i64>>,
    /// Why a node didn't take a record, the last time it said.
    reason: Vec<HashMap<u32, String>>,
    /// When each node first kept a tombstone from each delete, of a
    /// record it didn't hold then: by the delete's number.
    entombed: Vec<HashMap<u32, i64>>,
    /// Replies offered: what became of each, by what the node logged.
    became: BTreeMap<String, u64>,
    /// People vouched for, as the issuers' nodes logged it: the first
    /// time each.
    vouched: HashMap<String, i64>,
    /// When each node first held each file whole, by its hash: fetched,
    /// or found there already when it set out to fetch it.
    file_held: Vec<HashMap<String, i64>>,
    bad_lines: usize,
    /// World C: work noted and days credited, each judged for whether
    /// it's the flood's; and how many items of work came from Mallory's
    /// nodes (the honest records they pass on).
    flood_work: Tally,
    work_from_mallory: u64,
    /// By node: the records Mallory's nodes sent it, and their bytes.
    from_mallory: Vec<(u64, u64)>,
    /// Records some node's log says it stored that the register hasn't,
    /// by ID, with the first node to say so and when. The nodes hand every
    /// record they store to the register (`SimSettings::stored_records`),
    /// so none in a run made since 2026-12-30. In one from before: what no
    /// node still had at a day's end.
    unregistered: BTreeMap<String, (usize, i64)>,
    /// Newcomers' replies that came to each node, and what of it was
    /// again (`again`).
    followed: Vec<Followed>,
}

/// Notes that a node stored record `n`: its first time, or again.
fn note_stored(
    arrived: &mut HashMap<u32, i64>,
    again: &mut HashMap<u32, Vec<i64>>,
    n: u32,
    at_ms: i64,
) {
    match arrived.entry(n) {
        Entry::Vacant(first) => {
            first.insert(at_ms);
        }
        Entry::Occupied(_) => again.entry(n).or_default().push(at_ms),
    }
}

/// The reason a record wasn't stored, as the node's log names it.
fn why_not(came_as: &CameAs) -> Option<String> {
    Some(match came_as {
        CameAs::Stored { .. } | CameAs::Had | CameAs::Waiting | CameAs::InHand => return None,
        CameAs::Dropped => "too many waiting".into(),
        CameAs::NoRoom { essential: true } => "no room (essential)".into(),
        CameAs::NoRoom { essential: false } => "no room".into(),
        CameAs::Unneeded => "not needed".into(),
        CameAs::NotHeld => "not held: past its author's day, or dated ahead".into(),
        CameAs::Closed => "not held: its thread was closed at its date".into(),
        CameAs::Refused(why) => format!("refused: {}", why.split(':').next().unwrap_or(why)),
    })
}

/// A reason the node gave when it passed a record by, in the report's
/// words.
fn passed_why(why: &str) -> String {
    match why {
        "waited_out" => "passed by: waited out its 20 minutes before".into(),
        "before_horizon" => "passed by: older than the node keeps".into(),
        "past_level" => "passed by: past what its author may hold here among the newcomers".into(),
        "entombed" => "passed by: its author took it back".into(),
        "no_hint" => "passed by: no room, and its entry gave no author or no date".into(),
        "day_full" => "passed by: its author's day is full".into(),
        "no_room" => "passed by: no room".into(),
        "unheld" => "passed by: let go here before".into(),
        "tried" => "passed by: tried from this list before, and let go or refused".into(),
        other => format!("passed by: {other}"),
    }
}

/// What the node of `run`, a copy, logged and let go in the world at `from`
/// before the copy began. None where that world's files don't say.
fn before_the_copy(
    run: &Run,
    from: &Path,
    name: &str,
) -> Result<Option<(Vec<Logged>, Vec<DiscussionGone>)>> {
    let Some(log) = credited::log_before(from, name, run.start_ms)? else {
        return Ok(None);
    };
    let path = from.join("nodes").join(name.to_lowercase());
    let path = path.join("gone.jsonl");
    let mut rows: Vec<DiscussionGone> = match path.exists() {
        true => read_lines(&path)?,
        false => Vec::new(),
    };
    rows.retain(|row| row.at_ms < run.start_ms);
    Ok(Some((log, rows)))
}

/// `before`: for a copy, the folder of its world.
fn read_events(
    run: &Run,
    before: Option<&Path>,
    replies: &Replies,
    gone: &Gone,
    taken: &mut Tally,
    whole: &mut Tally,
) -> Result<Events> {
    let mut ev = Events {
        from_mallory: vec![(0, 0); run.nodes.len()],
        ..Events::default()
    };
    let thread_of: HashMap<&str, &str> = run
        .post_of_thread
        .iter()
        .map(|(thread, post)| (post.as_str(), thread.as_str()))
        .collect();
    for x in 0..run.nodes.len() {
        let path = run.node_dir(x).join("events.jsonl");
        let mut arrived: HashMap<u32, i64> = HashMap::new();
        let mut again: HashMap<u32, Vec<i64>> = HashMap::new();
        let mut declined: HashMap<u32, i64> = HashMap::new();
        let mut offered: HashMap<u32, i64> = HashMap::new();
        let mut reason: HashMap<u32, String> = HashMap::new();
        let mut entombed: HashMap<u32, i64> = HashMap::new();
        let mut file_held: HashMap<String, i64> = HashMap::new();
        if !path.exists() {
            whole.fail(|| format!("{} has no event log", run.name(x)));
            ev.arrived.push(arrived);
            ev.again.push(again);
            ev.declined.push(declined);
            ev.offered.push(offered);
            ev.reason.push(reason);
            ev.entombed.push(entombed);
            ev.file_held.push(file_held);
            ev.followed.push(Followed::default());
            continue;
        }
        let looks = run.did.iter().filter_map(|did| match did {
            Did::OpenedOlder {
                node, post, at_ms, ..
            } if *node == run.nodes[x].name => {
                Some((thread_of.get(post.as_str())?.to_string(), *at_ms))
            }
            _ => None,
        });
        let own = run.recs.iter().filter(|r| {
            r.author == run.nodes[x].identity && matches!(r.kind.as_str(), "reply" | "delete")
        });
        let earlier = match before {
            Some(from) => before_the_copy(run, from, run.name(x))?,
            None => None,
        };
        let blind = run.meta.copy.is_some() && earlier.is_none();
        let (earlier, earlier_rows) = earlier.unwrap_or_default();
        let rows = gone.rows.iter().filter(|(of, _)| *of == x);
        let mut follow = Follow::new(
            replies,
            earlier_rows.iter().chain(rows.map(|(_, row)| row)),
            looks.collect(),
            own.map(|r| (r.published_ms, r.id.clone())).collect(),
        );
        for line in earlier {
            follow.saw(&line.event);
        }
        follow.begins();
        if blind {
            follow.blind();
        }
        let stream = check_stream(&path)?;
        whole.check(stream.complete(), || {
            format!(
                "{}: {} breaks in {} events, the first {:?}",
                run.name(x),
                stream.breaks.len(),
                stream.events,
                stream.breaks.first()
            )
        });
        let is_reply = |id: &str, kind: Option<&str>| match kind {
            Some(kind) => Some(kind == "reply"),
            None => run.rec_by_id(id).map(|r| r.kind == "reply"),
        };
        let table = &mut ev.became;
        let mut became = |what: &str| *table.entry(what.to_string()).or_insert(0) += 1;
        // Asked for and not yet come; come and waiting for what it names.
        // Each record asked for: when, and of which node.
        let mut asked: BTreeMap<String, (i64, Option<usize>)> = BTreeMap::new();
        let mut waiting: HashMap<String, i64> = HashMap::new();
        // Come and in the node's memory while the page is read: when.
        let mut in_hand: BTreeMap<String, i64> = BTreeMap::new();
        let file = File::open(&path).with_context(|| path.display().to_string())?;
        for line in BufReader::new(file).lines() {
            let Ok(Logged { event, .. }) = serde_json::from_str::<Logged>(&line?) else {
                ev.bad_lines += 1;
                continue;
            };
            follow.saw(&event);
            // Nodes ask from addresses that name nobody, so who sent what
            // is read from the log of the one who got it.
            if let StandingEvent::Came { peer, id, .. } = &event
                && run.mallory.contains(&peer.to_string())
            {
                let id = id.to_string();
                let bytes = match (run.flood.get(&id), run.rec_by_id(&id)) {
                    (Some(f), _) => f.bytes,
                    (None, Some(r)) => u64::from(r.bytes),
                    (None, None) => 0,
                };
                let (sent, all) = &mut ev.from_mallory[x];
                *sent += 1;
                *all += bytes;
            }
            match event {
                StandingEvent::Started { .. } => {
                    // A restart cut the round: what it asked for is asked
                    // for again by the next.
                    for (id, _) in std::mem::take(&mut asked) {
                        if is_reply(&id, None) == Some(true) {
                            became("asked, and the node restarted");
                        }
                    }
                    for _ in std::mem::take(&mut in_hand) {
                        became("come, and the node restarted before it was stored");
                    }
                }
                StandingEvent::Asked {
                    ids, peer, at_ms, ..
                } => {
                    let of = run.by_media.get(&peer.to_string()).copied();
                    for id in ids {
                        let id = id.to_string();
                        if let Some(&n) = run.rec_n.get(&id) {
                            offered.entry(n).or_insert(at_ms);
                        }
                        asked.insert(id, (at_ms, of));
                    }
                }
                StandingEvent::PassedBy {
                    why, ids, at_ms, ..
                } => {
                    let why = passed_why(&why);
                    for id in ids {
                        let id = id.to_string();
                        if let Some(&n) = run.rec_n.get(&id) {
                            offered.entry(n).or_insert(at_ms);
                            reason.insert(n, why.clone());
                        }
                        if is_reply(&id, None) != Some(false) {
                            became(&why);
                            taken.ok();
                        }
                    }
                }
                StandingEvent::Entombed { delete, at_ms, .. } => {
                    if let Some(&n) = run.rec_n.get(&delete.to_string()) {
                        entombed.entry(n).or_insert(at_ms);
                    }
                }
                StandingEvent::Came {
                    id,
                    kind,
                    came_as,
                    at_ms,
                    ..
                } => {
                    let id = id.to_string();
                    asked.remove(&id);
                    let n = run.rec_n.get(&id).copied();
                    if let Some(n) = n {
                        offered.entry(n).or_insert(at_ms);
                    }
                    let reply = is_reply(&id, kind.as_deref()) == Some(true);
                    match (&came_as, why_not(&came_as)) {
                        (CameAs::Stored { .. }, _) => {
                            if let Some(n) = n {
                                note_stored(&mut arrived, &mut again, n, at_ms);
                            } else {
                                ev.unregistered.entry(id.clone()).or_insert((x, at_ms));
                            }
                            if reply {
                                became("taken");
                                taken.ok();
                            }
                        }
                        (CameAs::Had, _) => {
                            if reply {
                                became("had it already");
                                taken.ok();
                            }
                        }
                        (CameAs::InHand, _) => {
                            if reply {
                                in_hand.insert(id, at_ms);
                            }
                        }
                        (CameAs::Waiting, _) => {
                            // Its 20 minutes run from when it first
                            // came, whatever came again since.
                            if reply {
                                waiting.entry(id).or_insert(at_ms);
                            }
                        }
                        (_, Some(why)) => {
                            if let Some(n) = n {
                                reason.insert(n, why.clone());
                                if came_as == CameAs::Closed {
                                    declined.entry(n).or_insert(at_ms);
                                }
                            }
                            if reply {
                                became(&why);
                                taken.ok();
                            }
                        }
                        (_, None) => {}
                    }
                }
                // Taken up from waiting: woken by a record that came, or
                // looked at again by a round.
                StandingEvent::Woke {
                    id, came_as, at_ms, ..
                }
                | StandingEvent::Retried {
                    id, came_as, at_ms, ..
                } => {
                    let id = id.to_string();
                    // Looked at and left waiting for something else: it
                    // waits on, from when it first came. What becomes of
                    // it is still owed.
                    let held = in_hand.remove(&id);
                    if came_as == CameAs::Waiting {
                        if let Some(since) = held {
                            waiting.entry(id).or_insert(since);
                        }
                        continue;
                    }
                    let since = waiting.remove(&id).or(held);
                    let reply = since.is_some();
                    let n = run.rec_n.get(&id).copied();
                    match why_not(&came_as) {
                        None => {
                            if let CameAs::Stored { .. } = &came_as {
                                if let Some(n) = n {
                                    note_stored(&mut arrived, &mut again, n, at_ms);
                                } else {
                                    ev.unregistered.entry(id.clone()).or_insert((x, at_ms));
                                }
                            }
                            if let Some(since) = since {
                                // Stored in the end isn't stored in
                                // time. A reply has its 20 minutes of
                                // waiting and two rounds. One stored
                                // after that is a miss, unless the node
                                // said by then why the wait ended: it
                                // let the reply go while it waited, and
                                // this is the reply come again.
                                let by = since + WAITS_MS + TAKEN_WITHIN_MS;
                                let let_go = gone.waited[x].get(&id).and_then(|rows| {
                                    rows.iter().find(|(_, went)| (since..=by).contains(went))
                                });
                                if at_ms <= by {
                                    became("taken, after waiting for what it names");
                                    taken.ok();
                                } else if let Some((why, _)) = let_go {
                                    became(&format!(
                                        "taken when it came again: let go while it waited: {}",
                                        why_word(*why)
                                    ));
                                    taken.ok();
                                } else {
                                    became(
                                        "stored after its 20 minutes and two rounds, no reason logged by then",
                                    );
                                    taken.fail(|| {
                                        format!(
                                            "{} had reply {} waiting from {} and stored it at {}, past its 20 minutes and two rounds, with nothing logged by then",
                                            run.name(x),
                                            Run::short(&id),
                                            run.when(since),
                                            run.when(at_ms)
                                        )
                                    });
                                }
                            }
                        }
                        Some(why) => {
                            if let Some(n) = n {
                                reason.insert(n, why.clone());
                                if came_as == CameAs::Closed {
                                    declined.entry(n).or_insert(at_ms);
                                }
                            }
                            if reply {
                                became(&why);
                                taken.ok();
                            }
                        }
                    }
                }
                StandingEvent::WaitedOut { id, .. } => {
                    let id = id.to_string();
                    if let Some(&n) = run.rec_n.get(&id) {
                        reason.insert(n, "waited out its 20 minutes".into());
                    }
                    if waiting.remove(&id).is_some() {
                        became("waited out its 20 minutes");
                        taken.ok();
                    }
                }
                StandingEvent::WorkNoted {
                    endpoint,
                    authors,
                    noted,
                    at_ms,
                    ..
                } if !run.flood.is_empty() => {
                    ev.work_from_mallory += u64::from(run.mallory.contains(&endpoint.to_string()));
                    let floods = authors
                        .iter()
                        .any(|a| run.flood_authors.contains(&a.to_string()));
                    ev.flood_work.check(!floods, || {
                        format!(
                            "{} noted work for a record by one of the flood's identities ({noted:?}) at {}",
                            run.name(x),
                            run.when(at_ms)
                        )
                    });
                }
                StandingEvent::Credited {
                    subject,
                    endpoint,
                    at_ms,
                    ..
                } if !run.flood.is_empty() => {
                    let floods = run.mallory.contains(&endpoint)
                        || run.flood_authors.contains(&subject.to_string());
                    ev.flood_work.check(!floods, || {
                        format!(
                            "{} credited a day to {} from {} at {}",
                            run.name(x),
                            run.by_identity
                                .get(&subject.to_string())
                                .map_or("one of the flood's identities", |&s| run.name(s)),
                            if run.mallory.contains(&endpoint) {
                                "one of Mallory's nodes"
                            } else {
                                "a subscriber's node"
                            },
                            run.when(at_ms)
                        )
                    });
                }
                StandingEvent::VoucherSigned { subject, at_ms, .. } => {
                    let first = ev.vouched.entry(subject.to_string()).or_insert(at_ms);
                    *first = (*first).min(at_ms);
                }
                StandingEvent::FileAsked {
                    blob,
                    held_before: true,
                    at_ms,
                    ..
                }
                | StandingEvent::FileDone { blob, at_ms, .. } => {
                    file_held.entry(blob.to_string()).or_insert(at_ms);
                }
                StandingEvent::Round {
                    began_ms, pulls, ..
                } => {
                    let failed = pulls.iter().any(|p| p.failed > 0 || !p.done);
                    asked.retain(|id, (at, of)| {
                        let reply = is_reply(id, None);
                        // The peer listed it and let it go before it was
                        // asked for, or as it was: within the round.
                        let let_go = of.zip(run.rec_n.get(id)).is_some_and(|(of, n)| {
                            gone.times[of]
                                .get(n)
                                .is_some_and(|t| t.iter().any(|g| (g - *at).abs() <= ROUND_MS))
                        });
                        if reply == Some(true) && let_go {
                            became("asked, and the peer had let it go in that round");
                            taken.ok();
                            false
                        } else if *at >= began_ms && failed {
                            if reply != Some(false) {
                                became("asked, and that round's pull failed");
                                taken.ok();
                            }
                            false
                        } else if *at + TAKEN_WITHIN_MS < began_ms {
                            match reply {
                                Some(true) => {
                                    became("asked, nothing came, no reason logged");
                                    taken.fail(|| {
                                        format!(
                                            "{} asked for reply {} at {} and nothing came",
                                            run.name(x),
                                            Run::short(id),
                                            run.when(*at)
                                        )
                                    });
                                }
                                Some(false) => {}
                                None => became(
                                    "asked, nothing came: a record the register doesn't know",
                                ),
                            }
                            false
                        } else {
                            true
                        }
                    });
                }
                _ => {}
            }
        }
        // A page is read in one pull, and says at its end what became of
        // each it had in hand: also when it breaks off.
        for (id, at) in in_hand {
            if at + TAKEN_WITHIN_MS < run.end_ms {
                became("come, not stored, and no reason logged");
                taken.fail(|| {
                    format!(
                        "{} had reply {} in hand at {}, and nothing says what became of it",
                        run.name(x),
                        Run::short(&id),
                        run.when(at)
                    )
                });
            } else {
                became("in hand as the run ended");
            }
        }
        // The longest waiting first, so a run's report names the same
        // examples each time it is judged.
        let mut waiting: Vec<(i64, String)> =
            waiting.into_iter().map(|(id, at)| (at, id)).collect();
        waiting.sort_unstable();
        for (at, id) in waiting {
            // Let go from waiting, for room or with what it waited for:
            // the node's rows of what left say so, and why.
            let let_go = gone.waited[x]
                .get(&id)
                .and_then(|rows| rows.iter().find(|(_, went)| *went >= at));
            if let Some((why, _)) = let_go {
                became(&format!("let go while it waited: {}", why_word(*why)));
                taken.ok();
            } else if at + WAITS_MS + TAKEN_WITHIN_MS < run.end_ms {
                became("waiting past its 20 minutes, no reason logged");
                taken.fail(|| {
                    format!(
                        "{} had reply {} waiting from {} to the run's end",
                        run.name(x),
                        Run::short(&id),
                        run.when(at)
                    )
                });
            } else {
                became("still waiting at the run's end");
            }
        }
        for (id, _) in asked {
            if is_reply(&id, None) == Some(true) {
                became("asked as the run ended");
            }
        }
        ev.arrived.push(arrived);
        ev.again.push(again);
        ev.declined.push(declined);
        ev.offered.push(offered);
        ev.reason.push(reason);
        ev.entombed.push(entombed);
        ev.file_held.push(file_held);
        ev.followed.push(follow.end());
    }
    Ok(ev)
}

/// What every node listed and said each hour.
struct Hours {
    /// For each node, the hour (since the Unix epoch) to the nodes it
    /// lists in its community.
    lists: Vec<BTreeMap<i64, Vec<usize>>>,
    /// The hour to how many lists each node is on.
    on: BTreeMap<i64, Vec<u16>>,
    /// Each hour a node called its community behind with room it hadn't
    /// tried: what it held could give way for a record, and the node
    /// hadn't started its lists over with that much room already. With
    /// what it held.
    behind: Vec<(usize, i64, String)>,
    /// Hours a node called its community behind with no room to give:
    /// its records, less the replies that could give way, left less
    /// than a small record's room of what the community may grow to.
    behind_full: u64,
    /// Hours behind where less than a tenth of the community's room
    /// could be made: what a node waits for before it starts its lists
    /// over (ADR 0047, 4.5).
    behind_waits: u64,
    /// Hours behind where the node had started its lists over with that
    /// much room, or within a tenth of it, and a record still found
    /// none: one larger than all that could go, or one that has to wait
    /// for what it names, which waits only in room that's free.
    behind_tried: u64,
    /// Behind since the round before the line, with room: the node
    /// hasn't had a round to try it in.
    behind_new: u64,
    hours: u64,
    most_pending: u64,
}

fn read_hours(run: &Run) -> Result<Hours> {
    let mut h = Hours {
        lists: vec![BTreeMap::new(); run.nodes.len()],
        on: BTreeMap::new(),
        behind: Vec::new(),
        behind_full: 0,
        behind_waits: 0,
        behind_tried: 0,
        behind_new: 0,
        hours: 0,
        most_pending: 0,
    };
    for x in 0..run.nodes.len() {
        let path = run.node_dir(x).join("hours.jsonl");
        if !path.exists() {
            continue;
        }
        for line in read_lines::<HourLine>(&path)? {
            let hour = line.at_ms.div_euclid(HOUR_MS);
            h.most_pending = h.most_pending.max(line.pending);
            for c in &line.communities {
                h.hours += 1;
                if c.behind {
                    // What gives way to no other record: all its records
                    // but the replies that could go. The owner's replies
                    // stay, and so do the ones above hers, the
                    // declarations kept as evidence and the deletes.
                    let fixed = c.records_bytes.saturating_sub(c.gives_bytes);
                    // What could be made free for a record, and what a
                    // node waits for before it starts its lists over.
                    let could = c.room_bytes.saturating_sub(fixed);
                    let wants = SMALL_RECORD.max(c.room_bytes / 10);
                    if c.room_bytes > 0 && fixed + SMALL_RECORD > c.room_bytes {
                        h.behind_full += 1;
                    } else if c.room_bytes > 0 && could < wants {
                        h.behind_waits += 1;
                    } else if c
                        .tried_bytes
                        .is_some_and(|tried| could < tried.saturating_add(wants))
                    {
                        h.behind_tried += 1;
                    } else if c.behind_before == Some(false) {
                        // It fell behind in the round before this line:
                        // it tries its room as its next round begins.
                        h.behind_new += 1;
                    } else {
                        h.behind.push((
                            x,
                            line.at_ms,
                            format!(
                                "records {} B, of them discussion {} B, of that the owner's own {} B and {} B that could give way; room {} B; {}",
                                c.records_bytes,
                                c.discussion_bytes,
                                c.own_bytes,
                                c.gives_bytes,
                                c.room_bytes,
                                match c.tried_bytes {
                                    Some(tried) => format!("its lists last started over with {tried} B of room"),
                                    None => "its lists weren't started over since the node started".into(),
                                }
                            ),
                        ));
                    }
                }
                let peers: Vec<usize> = c
                    .peers
                    .iter()
                    .filter_map(|p| run.by_media.get(p).copied())
                    .collect();
                let on = h.on.entry(hour).or_insert_with(|| vec![0; run.nodes.len()]);
                for &p in &peers {
                    on[p] += 1;
                }
                h.lists[x].insert(hour, peers);
            }
        }
    }
    Ok(h)
}

impl Hours {
    /// The lists `x` was on at `at_ms`: as the last hour before it says.
    fn lists_on(&self, x: usize, at_ms: i64) -> Option<u16> {
        let hour = at_ms.div_euclid(HOUR_MS);
        self.on
            .range(..=hour)
            .next_back()
            .or_else(|| self.on.range(hour..).next())
            .map(|(_, on)| on[x])
    }

    /// The nodes `x` listed at any hour from `from_ms` to `to_ms`, or at
    /// the hour before.
    fn listed_by(&self, x: usize, from_ms: i64, to_ms: i64) -> BTreeSet<usize> {
        let (from, to) = (from_ms.div_euclid(HOUR_MS), to_ms.div_euclid(HOUR_MS));
        let mut all: BTreeSet<usize> = self.lists[x]
            .range(from..=to)
            .flat_map(|(_, peers)| peers.iter().copied())
            .collect();
        if let Some((_, peers)) = self.lists[x].range(..from).next_back() {
            all.extend(peers.iter().copied());
        }
        all
    }
}

fn bucket(lists: Option<u16>) -> usize {
    match lists {
        None | Some(0) => 0,
        Some(1..=2) => 1,
        Some(3..=5) => 2,
        Some(_) => 3,
    }
}
const BUCKETS: [&str; 4] = ["on no list", "on 1 or 2", "on 3 to 5", "on more than 5"];

/// What left each node's discussions, and why.
struct Gone {
    /// For each node, a reply's number to why it went and when, the
    /// last time it did, and to every time it did.
    reply: Vec<HashMap<u32, (GoneWhy, i64)>>,
    times: Vec<HashMap<u32, Vec<i64>>>,
    /// For each node, a reply that waited there and was let go from
    /// waiting, by its ID: why and when, each time.
    waited: Vec<HashMap<String, Vec<(GoneWhy, i64)>>>,
    /// For each node, the receipts that left it, by number, and when
    /// each first did.
    receipts: Vec<HashMap<u32, i64>>,
    /// A node and a reply it let go because its thread was closed at its
    /// date, and every time it did.
    closed: HashMap<(usize, u32), Vec<i64>>,
    /// For each node, the replies it let go with their author's delete
    /// held, where the world's records bear that out: the author had
    /// signed a delete of the reply by then.
    taken_back: Vec<HashSet<u32>>,
    rows: Vec<(usize, DiscussionGone)>,
}

fn read_gone(run: &Run) -> Result<Gone> {
    let mut gone = Gone {
        reply: vec![HashMap::new(); run.nodes.len()],
        times: vec![HashMap::new(); run.nodes.len()],
        waited: vec![HashMap::new(); run.nodes.len()],
        receipts: vec![HashMap::new(); run.nodes.len()],
        closed: HashMap::new(),
        taken_back: vec![HashSet::new(); run.nodes.len()],
        rows: Vec::new(),
    };
    // Each reply its author signed a delete of, and when the first was
    // signed: from the world's records, not from what a node says.
    let mut deleted_by_author: HashMap<u32, i64> = HashMap::new();
    for r in run.recs.iter().filter(|r| r.kind == "delete") {
        let Some(target) = r.names.as_ref().and_then(|id| run.rec_by_id(id)) else {
            continue;
        };
        if target.kind == "reply" && target.author == r.author {
            let at = deleted_by_author.entry(target.n).or_insert(r.published_ms);
            *at = (*at).min(r.published_ms);
        }
    }
    for x in 0..run.nodes.len() {
        let path = run.node_dir(x).join("gone.jsonl");
        if !path.exists() {
            continue;
        }
        for row in read_lines::<DiscussionGone>(&path)? {
            if row.kind == "reply"
                && let Some(&n) = row.id.as_ref().and_then(|id| run.rec_n.get(id))
            {
                gone.reply[x].insert(n, (row.why, row.at_ms));
                gone.times[x].entry(n).or_default().push(row.at_ms);
                if row.why == GoneWhy::Closed {
                    gone.closed.entry((x, n)).or_default().push(row.at_ms);
                }
                if row.taken_back
                    && deleted_by_author
                        .get(&n)
                        .is_some_and(|signed| *signed <= row.at_ms)
                {
                    gone.taken_back[x].insert(n);
                }
            }
            if row.kind == "waiting"
                && let Some(id) = &row.id
            {
                gone.waited[x]
                    .entry(id.clone())
                    .or_default()
                    .push((row.why, row.at_ms));
            }
            // Not among what left discussion: only when one left.
            if row.kind == "receipt" {
                if let Some(&n) = row.id.as_ref().and_then(|id| run.rec_n.get(id)) {
                    gone.receipts[x].entry(n).or_insert(row.at_ms);
                }
                continue;
            }
            gone.rows.push((x, row));
        }
    }
    Ok(gone)
}

/// Whether reply `n`, which went for room, is settled on the node whose
/// view of its thread is `t`: the node holds it again, or knows its
/// author took it back.
fn settled(t: &ThreadSeen, n: u32) -> bool {
    t.deleted.contains(&n)
        || t.replies
            .iter()
            .any(|r| r.0 == n && r.1 & (LIVE | DELETED) != 0)
}

fn why_word(why: GoneWhy) -> &'static str {
    match why {
        GoneWhy::Fit => "the community was over its room",
        GoneWhy::Members => "room for a member's reply",
        GoneWhy::Newcomers => "room for a newcomer's reply, inside the newcomers' tenth",
        GoneWhy::NewcomersPast => "room for a newcomer's reply, past the newcomers' tenth",
        GoneWhy::Own => "room for the owner's own",
        GoneWhy::Opened => "room for an older reply the owner opened",
        GoneWhy::Closed => "its thread was closed at its date",
        GoneWhy::Tombstones => "deleted marks past their room",
        GoneWhy::Waited => "what it waited for found no room",
        GoneWhy::Declaration => "room for its author's declaration",
    }
}

impl DayCost {
    /// Adds what a node's pulls of the day did.
    fn pulled(&mut self, p: &PulledSum) {
        self.listed += p.listed;
        self.fetched += p.fetched;
        self.stored += p.stored;
        self.passed_by += p.passed_by;
        self.pulls += p.pulls;
        self.failed += p.failed;
        self.timed_out += p.timed_out;
        self.timed_out_off += p.timed_out_off;
    }

    /// Whether the machine kept up that day: of the pulls its nodes made,
    /// all together, no more than 2% timed out. Pulls that failed
    /// otherwise (a busy peer, a refusal, a connection that broke) say
    /// nothing of the machine, and aren't counted here. Neither are the
    /// pulls of a node the harness had off, on either side: such a pull
    /// can only wait out its time. A day with no pull has none that timed
    /// out.
    fn kept_up(&self) -> bool {
        self.timed_out_on() * 100
            <= self.pulls.saturating_sub(self.timed_out_off) * TIMED_OUT_PULLS_PERCENT
    }

    /// Pulls that timed out of a node that was on: the ones the check
    /// that the machine kept up is about.
    fn timed_out_on(&self) -> u64 {
        self.timed_out.saturating_sub(self.timed_out_off)
    }

    /// Pulls that failed and didn't time out.
    fn failed_otherwise(&self) -> u64 {
        self.failed.saturating_sub(self.timed_out)
    }
}

/// A day of the run, over its nodes.
#[derive(Default, Clone)]
struct DayCost {
    day: i64,
    nodes: usize,
    rounds: u64,
    round_ms: u64,
    round_ms_max: u64,
    listed: u64,
    fetched: u64,
    stored: u64,
    passed_by: u64,
    /// Pulls made of a peer, over every node.
    pulls: u64,
    /// Those that stopped on an error of any kind.
    failed: u64,
    /// Of the failed, those that stopped on a wait that ran out.
    timed_out: u64,
    /// Of those, the pulls of a node the harness had off.
    timed_out_off: u64,
    /// What the nodes' pulls received, in the bytes of the answers.
    received: PullReceived,
    db: Vec<f64>,
    home: Vec<f64>,
    records: Vec<f64>,
    files: Vec<f64>,
    events_bytes: u64,
    gone: u64,
    pending: u64,
    /// Replies of the last 30 days, how many of them no node and three
    /// nodes hold, and the mean share of the nodes that hold one.
    replies: u64,
    held_by_none: u64,
    held_by_three: u64,
    held_share: f64,
    /// Node-threads that say replies are missing, or may be.
    part_unkept: u64,
    not_active: u64,
}

/// World C: what subscribers' nodes held of the flood at a day's end.
#[derive(Default)]
struct FloodDay {
    day: i64,
    /// Reactions Mallory's nodes held by then, and listed.
    held_by_mallory: u64,
    listed: u64,
    /// Subscribers' nodes with a line, and those holding any of it.
    nodes: u64,
    holders: u64,
    /// Over the nodes: the flood's reactions held in all, and on the
    /// node with the most its reactions, their bytes, and a tenth of
    /// discussion's half there.
    reactions: u64,
    most: (u64, u64, u64),
    /// The most of one identity's reactions of one day on one node.
    most_a_day: u64,
}

/// The marks read from the nodes' days.
#[derive(Default)]
struct Days {
    agreement: Tally,
    placements_agree: Tally,
    closed_kept: Tally,
    deleted_shown: Tally,
    left_for_reason: Tally,
    stays_shown: Tally,
    unconfirmed_ends: Tally,
    confirmed_two: Tally,
    resigned: Tally,
    says_unkept: Tally,
    visitors: Tally,
    rounds_time: Tally,
    pending: Tally,
    paused: Tally,
    day_limit: Tally,
    /// World C: what the nodes held of the flood at each day's end.
    flood_days: Vec<FloodDay>,
    costs: Vec<DayCost>,
    /// What each node's pulls received and its rounds took, over the
    /// run.
    nodes: Vec<NodeCost>,
    /// What each subscriber's pulls received each day.
    received: Vec<reopened::Received>,
    /// Why replies left nodes' live records, counted.
    left_why: BTreeMap<String, u64>,
    /// The first day's end each node said each placement confirmed.
    said_confirmed: HashMap<(usize, String), i64>,
    /// Day's ends a node went on saying a placement confirmed while it
    /// held fewer than two eligible receipts for it any more.
    confirmed_kept: u64,
    /// Threads a node showed and holds something of, but no placement
    /// any more, with no withdrawal or delete.
    placements_unheld: u64,
    deletes_unplaced: u64,
    /// Rounds after which a node's horizon stood later, and earlier.
    horizon_on: u64,
    horizon_back: u64,
    /// At the last day's end, over every node: the threads of which it
    /// counts a reply as missing, and those of which it says replies of
    /// a part may be (6.0h, amended 2026-12-29).
    threads_say_missing: u64,
    threads_say_uncertain: u64,
    moved: u64,
    /// Replies whose author two nodes with the same evidence described
    /// differently.
    standing_differs: u64,
}

fn read_days(run: &Run, gone: &Gone) -> Result<Days> {
    let mut d = Days {
        nodes: vec![NodeCost::default(); run.nodes.len()],
        ..Days::default()
    };
    let mut files: Vec<Option<std::io::Lines<BufReader<File>>>> = Vec::new();
    let mut next: Vec<Option<DayLine>> = Vec::new();
    for x in 0..run.nodes.len() {
        let path = run.node_dir(x).join("days.jsonl");
        let mut lines = File::open(&path).ok().map(|f| BufReader::new(f).lines());
        let first = match &mut lines {
            Some(lines) => read_day(lines, &path)?,
            None => None,
        };
        files.push(lines);
        next.push(first);
    }
    let resigned = run.resigned();
    // A copy counts what its world's earlier days took back and deleted
    // with its own.
    let taken_back: HashSet<u32> = run
        .before
        .iter()
        .chain(&run.did)
        .filter_map(|did| match did {
            Did::TookBack { reply, .. } => run.rec_n.get(reply).copied(),
            _ => None,
        })
        .collect();
    let posts_gone: HashSet<&str> = run
        .before
        .iter()
        .chain(&run.did)
        .filter_map(|did| match did {
            Did::DeletedPost { post, .. } => Some(post.as_str()),
            _ => None,
        })
        .collect();
    // The replies whose keeping is counted: not taken back, and not
    // under a post its author deleted.
    let replies_by_date: Vec<(i64, u32, usize)> = {
        let mut all: Vec<(i64, u32, usize)> = run
            .recs
            .iter()
            .filter(|r| r.kind == "reply" && !taken_back.contains(&r.n))
            .filter(|r| {
                r.thread
                    .as_ref()
                    .and_then(|t| run.post_of_thread.get(t))
                    .is_none_or(|p| !posts_gone.contains(p.as_str()))
            })
            .filter_map(|r| Some((r.published_ms, r.n, run.author(r)?)))
            .collect();
        all.sort_unstable();
        all
    };
    // What each node holds now, by post; and who holds each reply live.
    let mut now: Vec<BTreeMap<String, ThreadSeen>> = vec![BTreeMap::new(); run.nodes.len()];
    // For each node and thread, the replies that ever went for room
    // there, by number: members' and newcomers'.
    let mut went: Vec<HashMap<String, [HashSet<u32>; 2]>> = vec![HashMap::new(); run.nodes.len()];
    // A tenth of discussion's half on each node, as its last line had it.
    let mut tenth: Vec<u64> = vec![0; run.nodes.len()];
    let mut holders: HashMap<u32, u32> = HashMap::new();
    // A copy's nodes begin with what they held: judged by nothing, and
    // what its days change is read against it.
    for x in 0..run.nodes.len() {
        let Some(line) = next[x].take_if(|l| l.start) else {
            continue;
        };
        if let Some(lines) = &mut files[x] {
            next[x] = read_day(lines, &run.node_dir(x).join("days.jsonl"))?;
        }
        for t in line.communities.into_iter().flat_map(|c| c.threads) {
            for r in t.replies.iter().filter(|r| r.1 & LIVE != 0) {
                *holders.entry(r.0).or_insert(0) += 1;
            }
            if !t.held.is_empty() {
                now[x].insert(t.post.clone(), t);
            }
        }
    }
    let last_day = run.day_of(run.end_ms - 1);
    for day in run.first_day..=last_day {
        let day_end = run.meta.t0_ms + (day + 1) * DAY_MS;
        let mut cost = DayCost {
            day,
            ..DayCost::default()
        };
        let mut changed: BTreeSet<String> = BTreeSet::new();
        for x in 0..run.nodes.len() {
            let Some(line) = next[x].take_if(|l| l.day <= day) else {
                continue;
            };
            if let Some(lines) = &mut files[x] {
                next[x] = read_day(lines, &run.node_dir(x).join("days.jsonl"))?;
            }
            let info = &run.nodes[x];
            if info.role == Role::Visitor {
                d.visitors.check(
                    line.communities.is_empty()
                        && line.community_rows == 0
                        && line.visits.2 <= VISITS_BYTES,
                    || {
                        format!(
                            "{} on day {day}: {} subscriptions, {} rows in community tables, {} bytes of visits",
                            info.name,
                            line.communities.len(),
                            line.community_rows,
                            line.visits.2
                        )
                    },
                );
                continue;
            }
            if line.rounds > 0 {
                d.rounds_time
                    .check(line.round_ms_max <= ROUND_MS as u64, || {
                        format!(
                            "{} on day {day}: a round took {:.0} s",
                            info.name,
                            line.round_ms_max as f64 / 1000.0
                        )
                    });
                let (on_node, in_one) = line.pending_most;
                d.pending.check(
                    on_node <= PENDING_NODE && in_one <= PENDING_COMMUNITY,
                    || {
                        format!(
                            "{} on day {day}: {on_node} records waited on the node after a round, {in_one} in one community",
                            info.name
                        )
                    },
                );
            }
            cost.nodes += 1;
            cost.rounds += line.rounds;
            cost.round_ms += line.round_ms;
            cost.round_ms_max = cost.round_ms_max.max(line.round_ms_max);
            cost.pulled(&line.pulled);
            cost.received.add(&line.received);
            let of = &mut d.nodes[x];
            of.received.add(&line.received);
            of.rounds += line.rounds;
            of.round_ms += line.round_ms;
            of.round_ms_max = of.round_ms_max.max(line.round_ms_max);
            if let Some((runs, steps)) = line.database {
                let all = of.database.get_or_insert_default();
                *all = (all.0 + runs, all.1 + steps);
            }
            d.received.push(reopened::Received {
                node: x,
                day,
                pulls: line.received,
            });
            cost.db.push(line.db_bytes as f64);
            cost.home.push(line.home_bytes as f64);
            cost.events_bytes += line.event_bytes;
            cost.gone += line.gone;
            d.horizon_on += line.horizon_on;
            d.horizon_back += line.horizon_back;
            cost.pending = cost.pending.max(line.pending);
            let has_left = run.left.get(&x).is_some_and(|&at| at <= day_end);
            // A node that left its community for good holds none of it
            // and has no line for it after: what it held as it left
            // isn't held any more.
            if has_left {
                for r in std::mem::take(&mut now[x])
                    .into_values()
                    .flat_map(|t| t.replies)
                    .filter(|r| r.1 & LIVE != 0)
                {
                    if let Some(n) = holders.get_mut(&r.0) {
                        *n = n.saturating_sub(1);
                    }
                }
            }
            for c in line.communities {
                cost.records.push(c.records_bytes as f64);
                cost.files.push(c.held_bytes as f64);
                d.deletes_unplaced += c.deletes_unplaced;
                if c.state != "active" || !c.problems.is_empty() {
                    cost.not_active += 1;
                }
                d.paused.check(c.state != "paused", || {
                    format!(
                        "{} at day {day}'s end: {} is paused ({})",
                        info.name,
                        c.community,
                        c.problems.join("; ")
                    )
                });
                // A tenth of discussion's half: of what the community
                // has left after its other records.
                tenth[x] = c
                    .room_bytes
                    .saturating_sub(c.records_bytes.saturating_sub(c.discussion_bytes))
                    / 2
                    / 10;
                for t in c.threads {
                    let old = now[x].remove(&t.post);
                    changed.insert(t.post.clone());
                    judge_line(
                        run,
                        gone,
                        &resigned,
                        &mut d,
                        x,
                        (day, line.at_ms),
                        has_left,
                        old.as_ref(),
                        &t,
                    );
                    for r in old
                        .iter()
                        .flat_map(|o| &o.replies)
                        .filter(|r| r.1 & LIVE != 0)
                    {
                        if let Some(n) = holders.get_mut(&r.0) {
                            *n = n.saturating_sub(1);
                        }
                    }
                    for r in t.replies.iter().filter(|r| r.1 & LIVE != 0) {
                        *holders.entry(r.0).or_insert(0) += 1;
                    }
                    if !t.held.is_empty() {
                        now[x].insert(t.post.clone(), t);
                    }
                }
            }
            // A post still shown on a placement the node never held two
            // eligible receipts for, past its 72 hours: the rule didn't
            // run. Judged on a node that is on and had its rounds.
            if line.online && line.rounds > 0 && !has_left {
                for t in now[x].values().filter(|t| {
                    t.state.as_deref() == Some("shown") && !t.placements.iter().any(|p| p.confirmed)
                }) {
                    let due = shown_until(t);
                    if due.is_some_and(|due| line.at_ms < due) {
                        continue;
                    }
                    d.unconfirmed_ends.check(
                        due.is_some_and(|due| line.at_ms <= due + SHOWN_SLACK_MS),
                        || {
                            format!(
                                "{} at day {day}'s end: thread {}, never confirmed there, is still shown {}",
                                info.name,
                                Run::short(&t.post),
                                match due {
                                    Some(due) => format!("past {}", run.when(due)),
                                    None => "by no placement".into(),
                                }
                            )
                        },
                    );
                }
            }
        }
        // A reply that went for room (6.0h, amended 2026-12-29). Unless
        // the node holds it again or knows its author took it back, the
        // node counts it as missing, or says that replies of its part may
        // be. In a run written before the amendment was built, the node
        // says part of the thread isn't kept.
        let mut touched: BTreeSet<(usize, String)> = BTreeSet::new();
        for (x, row) in &gone.rows {
            let for_room = !matches!(row.why, GoneWhy::Closed | GoneWhy::Tombstones);
            if row.kind != "reply" || !for_room || run.day_of(row.at_ms) != day {
                continue;
            }
            let n = row.id.as_ref().and_then(|id| run.rec_n.get(id)).copied();
            let post = row
                .id
                .as_ref()
                .and_then(|id| run.rec_by_id(id))
                .and_then(|r| r.thread.as_ref())
                .and_then(|t| run.post_of_thread.get(t));
            let newcomer = row.part.as_deref() != Some("members");
            // One that went with its author's delete held leaves a
            // tombstone and nothing to get back: the node owes no word of
            // it, then or once the tombstone itself has gone for room.
            // The node's log says so, and the author's signed delete in
            // the world's records must bear it out.
            if row.taken_back {
                let signed = n.is_some_and(|n| gone.taken_back[*x].contains(&n));
                d.says_unkept.check(signed, || {
                    format!(
                        "{} let reply {} go at {} as one its author had taken back, and its author had signed no delete of it by then",
                        run.name(*x),
                        Run::short(row.id.as_deref().unwrap_or("")),
                        run.when(row.at_ms)
                    )
                });
                continue;
            }
            if let (Some(n), Some(post)) = (n, post) {
                let parts = went[*x].entry(post.clone()).or_default();
                parts[usize::from(newcomer)].insert(n);
                touched.insert((*x, post.clone()));
            }
            if let Some(t) = post.and_then(|p| now[*x].get(p)) {
                let said = match t.says {
                    Some(s) => {
                        n.is_some_and(|n| settled(t, n))
                            || s.missing > 0
                            || match newcomer {
                                true => s.newcomers_uncertain,
                                false => s.members_uncertain,
                            }
                    }
                    None => t.part_unkept == Some(true),
                };
                d.says_unkept.check(said, || {
                    format!(
                        "{} let reply {} go at {} ({}) and says nothing of thread {}",
                        run.name(*x),
                        Run::short(row.id.as_deref().unwrap_or("")),
                        run.when(row.at_ms),
                        why_word(row.why),
                        Run::short(&t.post)
                    )
                });
            }
        }
        // And it counts every one of them: in each thread a reply went
        // from today, the replies that ever went for room and aren't
        // settled are no more than the node says are missing, a part it
        // says is uncertain left out. Not judged in a thread with a
        // closure or a reopening: one dated where the thread is closed
        // isn't counted while it is, and the day's line doesn't say
        // which dates those are.
        for (x, post) in touched {
            let Some(t) = now[x].get(&post) else { continue };
            let (Some(s), true) = (t.says, t.closings.is_empty()) else {
                continue;
            };
            let open = |newcomer: bool| -> usize {
                went[x][&post][usize::from(newcomer)]
                    .iter()
                    .filter(|n| !settled(t, **n))
                    .count()
            };
            let owed = match s.members_uncertain {
                true => 0,
                false => open(false),
            } + match s.newcomers_uncertain {
                true => 0,
                false => open(true),
            };
            d.says_unkept.check(s.missing as usize >= owed, || {
                format!(
                    "{} at day {day}'s end: {owed} replies of thread {} went for room and aren't back, and it says {} are missing",
                    run.name(x),
                    Run::short(&post),
                    s.missing
                )
            });
        }
        let says = |what: fn(&super::seen::Says) -> bool| -> u64 {
            now.iter()
                .flat_map(|threads| threads.values())
                .filter(|t| t.says.as_ref().is_some_and(what))
                .count() as u64
        };
        d.threads_say_missing = says(|s| s.missing > 0);
        d.threads_say_uncertain = says(|s| s.members_uncertain || s.newcomers_uncertain);
        for post in &changed {
            agree(run, &mut d, day, post, &now);
        }
        // World C: what each subscriber's node holds of the flood, and
        // the day's limit on it: no more than 10 of one identity's
        // reactions of one day.
        if !run.flood.is_empty() {
            let mut fd = FloodDay {
                day,
                ..FloodDay::default()
            };
            for f in run.flood.values().filter(|f| f.at_ms < day_end) {
                fd.held_by_mallory += 1;
                fd.listed += u64::from(f.listed);
            }
            for x in 0..run.nodes.len() {
                if run.nodes[x].role == Role::Visitor
                    || run.nodes[x].joined_ms > day_end
                    || run.left.get(&x).is_some_and(|&at| at <= day_end)
                {
                    continue;
                }
                fd.nodes += 1;
                let mut a_day: BTreeMap<(&str, i64), u64> = BTreeMap::new();
                let (mut reactions, mut bytes) = (0, 0);
                for r in now[x]
                    .values()
                    .flat_map(|t| &t.replies)
                    .filter(|r| r.1 & LIVE != 0)
                {
                    let Some(f) = run.flood.get(&run.rec(r.0).id) else {
                        continue;
                    };
                    reactions += 1;
                    bytes += f.bytes;
                    *a_day
                        .entry((f.author.as_str(), f.at_ms.div_euclid(DAY_MS)))
                        .or_insert(0) += 1;
                }
                fd.holders += u64::from(reactions > 0);
                fd.reactions += reactions;
                if bytes > fd.most.1 {
                    fd.most = (reactions, bytes, tenth[x]);
                }
                for ((author, _), count) in a_day {
                    fd.most_a_day = fd.most_a_day.max(count);
                    d.day_limit.check(count <= A_DAY as u64, || {
                        format!(
                            "{} at day {day}'s end holds {count} reactions of one day by {}",
                            run.name(x),
                            Run::short(author)
                        )
                    });
                }
            }
            d.flood_days.push(fd);
        }
        // What is held of the last 30 days' talk, at the day's end.
        let from = replies_by_date.partition_point(|(at, ..)| *at < day_end - HORIZON_MS);
        let to = replies_by_date.partition_point(|(at, ..)| *at < day_end);
        let mut shares = 0.0;
        for &(_, n, author) in &replies_by_date[from..to] {
            let held = holders.get(&n).copied().unwrap_or(0);
            let community = &run.rec(n).community;
            // Over the nodes that are left: an author who left for good
            // isn't one who could hold it.
            let left = |x: usize| run.left.get(&x).is_some_and(|&at| at <= day_end);
            let could = (0..run.nodes.len())
                .filter(|&x| !left(x) && (x == author || run.there(x, community, day_end, day_end)))
                .count();
            cost.replies += 1;
            cost.held_by_none += u64::from(held == 0);
            cost.held_by_three += u64::from(held >= 3);
            shares += held as f64 / could.max(1) as f64;
        }
        cost.held_share = if cost.replies == 0 {
            1.0
        } else {
            shares / cost.replies as f64
        };
        cost.part_unkept = now
            .iter()
            .flat_map(|threads| threads.values())
            .filter(|t| t.says_something())
            .count() as u64;
        d.costs.push(cost);
    }
    Ok(d)
}

fn read_day(lines: &mut std::io::Lines<BufReader<File>>, path: &Path) -> Result<Option<DayLine>> {
    match lines.next() {
        Some(line) => Ok(Some(
            serde_json::from_str(&line?).with_context(|| path.display().to_string())?,
        )),
        None => Ok(None),
    }
}

/// How long past its 72 hours an unconfirmed placement may still read as
/// shown on a node that is on: its next round, and the hour's line.
const SHOWN_SLACK_MS: i64 = HOUR_MS;

/// When the last placement a node shows the thread's post by, none of
/// them confirmed there, stops being shown: 72 hours after its date. None
/// if it shows it by no placement.
fn shown_until(t: &ThreadSeen) -> Option<i64> {
    t.placements
        .iter()
        .filter(|p| p.shown)
        .map(|p| p.published_ms + osp_proto::placement::UNCONFIRMED_FOR_MS)
        .max()
}

/// The marks one node's line for a thread is judged by on its own.
#[allow(clippy::too_many_arguments)]
fn judge_line(
    run: &Run,
    gone: &Gone,
    resigned: &HashMap<&str, i64>,
    d: &mut Days,
    x: usize,
    (day, at_ms): (i64, i64),
    has_left: bool,
    old: Option<&ThreadSeen>,
    t: &ThreadSeen,
) {
    let at = |n: u32| {
        format!(
            "{} on day {day}, thread {}, reply {}",
            run.name(x),
            Run::short(&t.post),
            Run::short(&run.rec(n).id)
        )
    };
    // What was live and isn't: deleted, or let go with a reason.
    let live: HashSet<u32> = t
        .replies
        .iter()
        .filter(|r| r.1 & LIVE != 0)
        .map(|r| r.0)
        .collect();
    for r in old
        .iter()
        .flat_map(|o| &o.replies)
        .filter(|r| r.1 & LIVE != 0)
    {
        if live.contains(&r.0) {
            continue;
        }
        let why = if t.deleted.contains(&r.0) {
            Some("its author deleted it".to_string())
        } else if let Some((why, _)) = gone.reply[x].get(&r.0) {
            Some(why_word(*why).to_string())
        } else if has_left {
            Some("the node left the community".to_string())
        } else {
            None
        };
        match why {
            Some(why) => {
                *d.left_why.entry(why).or_insert(0) += 1;
                d.left_for_reason.ok();
            }
            None => d.left_for_reason.fail(|| {
                format!(
                    "{}: held the day before, not held now, not deleted here, and nothing says it was let go",
                    at(r.0)
                )
            }),
        }
    }
    if t.held.is_empty() {
        return;
    }
    // A post shown doesn't stop being shown but by its author's doing.
    if let Some(o) = old.filter(|o| o.state.as_deref() == Some("shown")) {
        let by_author = t.post_gone || t.withdrawals != o.withdrawals;
        if t.placements.is_empty() && !by_author {
            // The node holds no placement of it any more, and so has
            // nothing to show: it let the record go. Counted, and no
            // world with room for its records has any.
            d.placements_unheld += 1;
            return;
        }
        let still = t.state.as_deref() == Some("shown");
        if o.placements.iter().any(|p| p.confirmed) {
            d.stays_shown.check(still || by_author, || {
                format!(
                    "{} on day {day}: thread {} went from shown to {:?} with no withdrawal or delete",
                    run.name(x),
                    Run::short(&t.post),
                    t.state
                )
            });
        } else if !still && !by_author {
            // Shown on a placement the node never held two eligible
            // receipts for: it stops being shown 72 hours after the
            // placement's date (ADR 0049, 6.1), and not before.
            let due = shown_until(o);
            d.unconfirmed_ends
                .check(due.is_some_and(|due| at_ms >= due), || {
                    format!(
                        "{} on day {day}: thread {}, never confirmed there, went from shown to {:?} {}",
                        run.name(x),
                        Run::short(&t.post),
                        t.state,
                        match due {
                            Some(due) => format!("before {}", run.when(due)),
                            None => "with no placement it showed it by".into(),
                        }
                    )
                });
        }
    }
    // Deleted words, and a deleted post, aren't shown.
    for r in t.replies.iter().filter(|r| r.1 & DELETED != 0) {
        d.deleted_shown.check(r.1 & TEXT == 0, || {
            format!("{}: the node knows it deleted and shows its words", at(r.0))
        });
    }
    if t.post_gone {
        d.deleted_shown
            .check(t.state.as_deref() != Some("shown"), || {
                format!(
                    "{} on day {day}: knows the post of thread {} deleted and shows it",
                    run.name(x),
                    Run::short(&t.post)
                )
            });
    }
    d.moved += t.replies.iter().filter(|r| r.1 & MOVED != 0).count() as u64;
    // No reply is kept that is dated in a closed interval.
    let spans = run.closed_spans(t.closings.iter().copied());
    if !spans.is_empty() {
        for r in t.replies.iter().filter(|r| r.1 & LIVE != 0) {
            let dated = run.rec(r.0).published_ms;
            d.closed_kept.check(
                !spans.iter().any(|&(from, to)| dated >= from && dated < to),
                || {
                    format!(
                        "{}: dated {} while the thread was closed, and kept",
                        at(r.0),
                        run.when(dated)
                    )
                },
            );
        }
    }
    // Confirmed means two eligible, independent witnesses.
    for p in &t.placements {
        let Some(rec) = run.rec_by_id(&p.placement) else {
            continue;
        };
        let after_resigning = resigned
            .get(rec.author.as_str())
            .is_some_and(|&since| rec.published_ms > since);
        if after_resigning {
            d.resigned.check(!p.confirmed, || {
                format!(
                    "{} on day {day}: placement {} by a Writer who had resigned is confirmed",
                    run.name(x),
                    Run::short(&p.placement)
                )
            });
        }
        if !p.confirmed {
            continue;
        }
        d.said_confirmed
            .entry((x, p.placement.clone()))
            .or_insert(day);
        let witnesses = run.witnesses(rec, t.receipts.iter().copied());
        // Once a node has said so it goes on saying so, whatever it has
        // let go since: judged the day it first does.
        let said_before = old.is_some_and(|o| {
            o.placements
                .iter()
                .any(|q| q.placement == p.placement && q.confirmed)
        });
        if said_before {
            if witnesses.len() < 2 {
                d.confirmed_kept += 1;
            }
            continue;
        }
        // A line a day: the node may have said so and let a receipt go
        // since the line before. With the receipts its notes say left
        // it before this line, were there two?
        let left = gone.receipts[x]
            .iter()
            .filter(|&(_, &at)| at <= at_ms)
            .map(|(&n, _)| n);
        if witnesses.len() < 2
            && run
                .witnesses(rec, t.receipts.iter().copied().chain(left))
                .len()
                >= 2
        {
            d.confirmed_kept += 1;
            continue;
        }
        d.confirmed_two.check(witnesses.len() >= 2, || {
            format!(
                "{} on day {day}: placement {} confirmed with {} eligible witnesses among the {} receipts it holds, and none of them left it before",
                run.name(x),
                Run::short(&p.placement),
                witnesses.len(),
                t.receipts.len()
            )
        });
    }
}

/// The marks a thread is judged by across the nodes that hold it.
fn agree(run: &Run, d: &mut Days, day: i64, post: &str, now: &[BTreeMap<String, ThreadSeen>]) {
    const ANSWER: u8 = LIVE | SHOWN | TEXT | MOVED;
    // To each answer, the nodes that give it.
    type Answers = BTreeMap<(u8, bool), Vec<usize>>;
    // By reply, the evidence held for it and what the node says of the
    // post.
    // A reply and its evidence to each answer's nodes; a placement and
    // its receipts to who says it's confirmed and who doesn't.
    type Said<'a> = BTreeMap<(u32, u32, Option<&'a str>), (Answers, BTreeSet<u8>)>;
    type Confirmed<'a> = BTreeMap<(&'a str, Vec<u32>), BTreeMap<bool, Vec<usize>>>;
    let mut replies: Said = BTreeMap::new();
    let mut placements: Confirmed = BTreeMap::new();
    for (x, threads) in now.iter().enumerate() {
        let Some(t) = threads.get(post) else { continue };
        for r in &t.replies {
            let (answers, standing) = replies.entry((r.0, r.3, t.state.as_deref())).or_default();
            answers.entry((r.1 & ANSWER, t.closed)).or_default().push(x);
            if r.1 & SHOWN != 0 {
                standing.insert(r.2);
            }
        }
        for p in &t.placements {
            let mut receipts: Vec<u32> = t
                .receipts
                .iter()
                .copied()
                .filter(|&n| run.rec(n).names.as_ref() == Some(&p.placement))
                .collect();
            receipts.sort_unstable();
            placements
                .entry((p.placement.as_str(), receipts))
                .or_default()
                .entry(p.confirmed)
                .or_default()
                .push(x);
        }
    }
    for ((n, _, state), (answers, standing)) in replies {
        if answers.values().map(Vec::len).sum::<usize>() < 2 {
            continue;
        }
        d.standing_differs += u64::from(standing.len() > 1);
        d.agreement.check(answers.len() == 1, || {
            let says: Vec<String> = answers
                .iter()
                .map(|((flags, closed), nodes)| {
                    format!(
                        "{} and {} more: {}{}{}{}{}",
                        run.name(nodes[0]),
                        nodes.len() - 1,
                        if flags & LIVE != 0 {
                            "kept"
                        } else {
                            "not kept"
                        },
                        if flags & SHOWN != 0 {
                            ", shown"
                        } else {
                            ", not shown"
                        },
                        if flags & TEXT != 0 {
                            ", with its words"
                        } else {
                            ", without words"
                        },
                        if flags & MOVED != 0 {
                            ", under another parent"
                        } else {
                            ""
                        },
                        if *closed { ", thread closed" } else { "" },
                    )
                })
                .collect();
            format!(
                "day {day}, thread {}, reply {} (post {}): same evidence, {}",
                Run::short(post),
                Run::short(&run.rec(n).id),
                state.unwrap_or("not placed"),
                says.join(" | ")
            )
        });
    }
    for ((placement, receipts), answers) in placements {
        if answers.values().map(Vec::len).sum::<usize>() < 2 {
            continue;
        }
        d.placements_agree.check(answers.len() == 1, || {
            format!(
                "day {day}, placement {}: of the nodes holding the same {} receipts, {} say confirmed and {} don't ({} and {})",
                Run::short(placement),
                receipts.len(),
                answers.get(&true).map_or(0, Vec::len),
                answers.get(&false).map_or(0, Vec::len),
                answers.get(&true).map_or("", |n| run.name(n[0])),
                answers.get(&false).map_or("", |n| run.name(n[0])),
            )
        });
    }
}

/// A kind of record whose getting round is reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    Reaction,
    NewcomerText,
    MemberReply,
    Delete,
    Closure,
    Reopening,
    Placement,
    Withdrawal,
    Receipt,
    /// A note the harness had a member write for a comparison: world
    /// D's control, whose members write one each where the other run's
    /// write replies.
    Note,
    /// Stage 4.6's own record: a post's announcement, which names its
    /// file. World D's and its control's, as the other world writes
    /// them.
    Announcement,
}

impl Class {
    fn word(self) -> &'static str {
        match self {
            Class::Reaction => "a newcomer's reaction",
            Class::NewcomerText => "a vouched newcomer's reply",
            Class::MemberReply => "a member's reply",
            Class::Delete => "a delete",
            Class::Closure => "a closure",
            Class::Reopening => "a reopening",
            Class::Placement => "a placement",
            Class::Withdrawal => "a withdrawal",
            Class::Receipt => "a receipt",
            Class::Note => "a comparison note (the control's)",
            Class::Announcement => "a file's announcement (stage 4.6's)",
        }
    }

    /// Its delivery mark's name, after `delivery_`.
    fn key(self) -> Option<&'static str> {
        Some(match self {
            Class::Reaction => "reaction",
            Class::NewcomerText => "newcomer_text",
            Class::MemberReply => "member_reply",
            Class::Delete => "delete_hour",
            Class::Closure => "closure",
            _ => return None,
        })
    }

    fn reply(self) -> bool {
        matches!(
            self,
            Class::Reaction | Class::NewcomerText | Class::MemberReply
        )
    }

    /// Whether the plan marks its delivery within the hour.
    fn marked(self) -> bool {
        self.reply() || matches!(self, Class::Closure | Class::Delete)
    }
}

const WINDOWS: [i64; 3] = [HOUR_MS, 6 * HOUR_MS, 24 * HOUR_MS];

#[derive(Default, Clone)]
struct Spread {
    records: u64,
    /// Minutes to half and to 95% of those who could hold it, for the
    /// records that got there.
    to_half: Vec<f64>,
    to_most: Vec<f64>,
    /// At each window: the records old enough, the sum of their shares,
    /// and how many reached nobody.
    judged: [u64; 3],
    share: [f64; 3],
    nobody: [u64; 3],
    /// Nodes that said they had no room, left out of who could hold it.
    no_room: u64,
    /// The same shares over everyone the record was for: the
    /// subscribers there when it was signed, those that said they had
    /// no room for it among them.
    judged_all: [u64; 3],
    share_all: [f64; 3],
}

/// One record's getting round.
struct Sample {
    no_room: u64,
    could: usize,
    to_half: Option<f64>,
    to_most: Option<f64>,
    /// At each window the record is old enough for: how many it reached.
    reached: [Option<usize>; 3],
}

impl Spread {
    fn add(&mut self, s: &Sample) {
        self.records += 1;
        self.no_room += s.no_room;
        let all = s.could + s.no_room as usize;
        if all > 0 {
            for (w, reached) in s.reached.iter().enumerate() {
                if let Some(reached) = reached {
                    self.judged_all[w] += 1;
                    self.share_all[w] += *reached as f64 / all as f64;
                }
            }
        }
        if s.could == 0 {
            return;
        }
        self.to_half.extend(s.to_half);
        self.to_most.extend(s.to_most);
        for (w, reached) in s.reached.iter().enumerate() {
            if let Some(reached) = reached {
                self.judged[w] += 1;
                self.share[w] += *reached as f64 / s.could as f64;
                self.nobody[w] += u64::from(*reached == 0);
            }
        }
    }
}

/// Why a node lacked a record an hour after it was signed.
#[derive(Default)]
struct Causes {
    lists: u64,
    listed_held: u64,
    offered: u64,
    reasons: BTreeMap<String, u64>,
}

#[derive(Default)]
struct Round {
    by_class: BTreeMap<Class, Spread>,
    by_bucket: [Spread; 4],
    /// The same for the comparison notes of world D's control.
    notes_by_bucket: [Spread; 4],
    marks: BTreeMap<Class, Tally>,
    /// Each marked class over all the subscribers there, those without
    /// room for the record among them: the records judged, and those
    /// that reached 95% of them within the hour. Reported beside the
    /// marks, which leave those nodes out.
    all_there: BTreeMap<Class, (u64, u64)>,
    delete_day: Tally,
    causes: Causes,
    /// Deletes of records from before a copy began: not judged.
    before_copy: u64,
    /// Times a delete reached a node as a tombstone and not as a record:
    /// the node had let the reply go, and kept the tombstone from the
    /// signed delete.
    by_tombstone: u64,
}

fn get_round(run: &Run, ev: &Events, hours: &Hours, bad_days: &BTreeSet<i64>) -> Round {
    let mut out = Round::default();
    for r in &run.recs {
        let class = match r.kind.as_str() {
            "reply" if r.no_basis => Class::Reaction,
            "reply" if !r.founding && !run.founding(&r.author) => Class::NewcomerText,
            "reply" => Class::MemberReply,
            "delete" => Class::Delete,
            "thread_closure" => Class::Closure,
            "thread_reopening" => Class::Reopening,
            "placement" => Class::Placement,
            "placement_withdrawal" => Class::Withdrawal,
            "receipt" => Class::Receipt,
            "fixture_note" if run.noted.contains(&r.id) => Class::Note,
            "fixture_note" => Class::Announcement,
            _ => continue,
        };
        let Some(author) = run.author(r) else {
            continue;
        };
        let made = r.published_ms;
        if made < run.start_ms || made >= run.end_ms {
            continue;
        }
        // A delete is for the nodes that hold what it deletes.
        let target = match class {
            Class::Delete => match r.names.as_ref().and_then(|t| run.rec_by_id(t)) {
                Some(target) if target.published_ms >= run.start_ms => Some(target),
                Some(_) => {
                    out.before_copy += 1;
                    continue;
                }
                None => continue,
            },
            _ => None,
        };
        let there: Vec<usize> = (0..run.nodes.len())
            .filter(|&x| x != author && run.there(x, &r.community, made, made))
            .filter(|&x| target.is_none_or(|t| run.held_at(ev, x, t).is_some_and(|at| at <= made)))
            .collect();
        // When the record reached a node: when it stored it. A delete has
        // also reached a node that let the reply go since and kept a
        // tombstone from the signed delete: it holds the tombstone and
        // not the reply, and has no record to store the delete with (ADR
        // 0049, 6.0g).
        let reached_at = |x: usize| {
            let stored = run.held_at(ev, x, r);
            let entombed = match class {
                Class::Delete => ev.entombed[x].get(&r.n).copied(),
                _ => None,
            };
            match (stored, entombed) {
                (Some(stored), Some(entombed)) => Some(stored.min(entombed)),
                (stored, entombed) => stored.or(entombed),
            }
        };
        let (no_room, could): (Vec<usize>, Vec<usize>) = there.into_iter().partition(|&x| {
            reached_at(x).is_none()
                && ev.reason[x]
                    .get(&r.n)
                    .is_some_and(|w| w.contains("no room"))
        });
        let mut times: Vec<i64> = could
            .iter()
            .filter_map(|&x| reached_at(x))
            .map(|at| (at - made).max(0))
            .collect();
        times.sort_unstable();
        if class == Class::Delete {
            out.by_tombstone += could
                .iter()
                .filter(|&&x| run.held_at(ev, x, r).is_none() && reached_at(x).is_some())
                .count() as u64;
        }
        let need = |share: f64| ((share * could.len() as f64).ceil() as usize).max(1);
        let minutes = |t: &i64| *t as f64 / MINUTE_MS as f64;
        let sample = Sample {
            no_room: no_room.len() as u64,
            could: could.len(),
            to_half: times.get(need(0.5) - 1).map(minutes),
            to_most: times.get(need(SHARE) - 1).map(minutes),
            reached: WINDOWS.map(|window| {
                (made + window <= run.end_ms).then(|| times.partition_point(|&t| t <= window))
            }),
        };
        let lists = hours.lists_on(author, made);
        out.by_class.entry(class).or_default().add(&sample);
        if class.reply() {
            out.by_bucket[bucket(lists)].add(&sample);
        } else if class == Class::Note {
            out.notes_by_bucket[bucket(lists)].add(&sample);
        }
        // The delivery marks: 95% within the hour.
        if !class.marked() {
            continue;
        }
        let judged = made + HOUR_MS <= run.end_ms && !bad_days.contains(&run.day_of(made));
        let reached = times.partition_point(|&t| t <= HOUR_MS);
        // Beside each mark: the same over everyone it was for.
        let all = could.len() + no_room.len();
        if judged && all > 0 {
            let over_all = out.all_there.entry(class).or_default();
            over_all.0 += 1;
            over_all.1 += u64::from(reached >= ((SHARE * all as f64).ceil() as usize).max(1));
        }
        if could.is_empty() {
            continue;
        }
        let tally = out.marks.entry(class).or_default();
        if !judged {
            tally.inconclusive += 1;
            continue;
        }
        tally.check(reached >= need(SHARE), || {
            format!(
                "{} by {} at {} ({}): on {} of {} within the hour",
                class.word(),
                run.name(author),
                run.when(made),
                lists.map_or("lists not recorded".to_string(), |l| format!(
                    "its node on {l} lists"
                )),
                reached,
                could.len()
            )
        });
        if class == Class::Delete {
            if made + 24 * HOUR_MS > run.end_ms {
                out.delete_day.inconclusive += 1;
            } else {
                let reached = times.partition_point(|&t| t <= 24 * HOUR_MS);
                out.delete_day.check(reached == could.len(), || {
                    let lacking: Vec<&str> = could
                        .iter()
                        .filter(|&&x| reached_at(x).is_none_or(|at| at > made + 24 * HOUR_MS))
                        .map(|&x| run.name(x))
                        .collect();
                    format!(
                        "the delete of {} by {} at {}: not on {} within 24 hours",
                        Run::short(r.names.as_deref().unwrap_or("")),
                        run.name(author),
                        run.when(made),
                        lacking.join(", ")
                    )
                });
            }
        }
        // Each node that lacked it at the hour: why.
        let deadline = made + HOUR_MS;
        for &x in &could {
            if reached_at(x).is_some_and(|at| at <= deadline) {
                continue;
            }
            if let Some(why) = ev.reason[x].get(&r.n) {
                *out.causes.reasons.entry(why.clone()).or_insert(0) += 1;
            } else if ev.offered[x].get(&r.n).is_some_and(|&at| at <= deadline) {
                out.causes.offered += 1;
            } else if hours.listed_by(x, made, deadline).iter().any(|&p| {
                run.held_at(ev, p, r)
                    .is_some_and(|at| at + TAKEN_WITHIN_MS <= deadline)
            }) {
                out.causes.listed_held += 1;
            } else {
                out.causes.lists += 1;
            }
        }
    }
    out
}

/// Placements: who confirmed when, by the receipts each node held.
#[derive(Default)]
struct Placed {
    delivery: Tally,
    /// Placements that fewer than two eligible witnesses could have
    /// confirmed: unconfirmed by the rule, and not a miss.
    few_witnesses: Vec<String>,
    /// Placements two eligible witnesses could have confirmed that
    /// fewer than two signed a receipt for in time: judged, and missed
    /// unless their author took them back first.
    unwitnessed: u64,
    /// Of those, the ones their author withdrew, or whose post she
    /// deleted, within the 24 hours: not judged.
    taken_back: u64,
    /// Hours from the owner's request to the signature, and from the
    /// signature to half the nodes holding two eligible receipts.
    to_sign: Vec<f64>,
    to_confirm: Vec<f64>,
    /// A node that held two eligible receipts and didn't say confirmed
    /// by the next day's end.
    unsaid: Tally,
}

fn placed(run: &Run, ev: &Events, days: &Days, bad_days: &BTreeSet<i64>) -> Placed {
    let mut out = Placed::default();
    let mut asked: HashMap<&str, i64> = HashMap::new();
    for d in &run.did {
        match d {
            Did::AskedToPlace { post, at_ms, .. } => {
                asked.insert(post.as_str(), *at_ms);
            }
            Did::Signed {
                post, published_ms, ..
            } => {
                if let Some(at) = asked.remove(post.as_str()) {
                    out.to_sign
                        .push((published_ms - at).max(0) as f64 / HOUR_MS as f64);
                }
            }
            _ => {}
        }
    }
    let resigned = run.resigned();
    let receipts: Vec<u32> = run
        .recs
        .iter()
        .filter(|r| r.kind == "receipt")
        .map(|r| r.n)
        .collect();
    for p in run.recs.iter().filter(|r| r.kind == "placement") {
        let Some(author) = run.author(p) else {
            continue;
        };
        let made = p.published_ms;
        if made < run.start_ms || resigned.get(p.author.as_str()).is_some_and(|&at| made > at) {
            continue;
        }
        let witnesses = run.witnesses(p, receipts.iter().copied());
        // Who could have confirmed it is judged apart from what was
        // signed: the members whose nodes took it in time, with those
        // who did sign. Two of them who signed nothing are a miss, not
        // something left out.
        let took = run.could_witness(ev, p);
        let mut able: BTreeSet<&str> = witnesses.keys().map(String::as_str).collect();
        able.extend(took.iter().map(|&x| run.nodes[x].identity.as_str()));
        if able.len() < 2 {
            out.few_witnesses.push(format!(
                "{} by {} at {}: the nodes of {} members other than its author and its sponsor took it within 24 hours, and {} signed an eligible receipt",
                Run::short(&p.id),
                run.name(author),
                run.when(made),
                took.len(),
                witnesses.len()
            ));
            out.delivery.inconclusive += 1;
            continue;
        }
        if witnesses.len() < 2 {
            out.unwitnessed += 1;
            // Her own doing ends it: a placement withdrawn, or one whose
            // post is deleted, is nothing a member's node signs for.
            let until = made + WITNESS_WITHIN_MS;
            let withdrawn = run.recs.iter().any(|r| {
                r.kind == "placement_withdrawal"
                    && r.names.as_ref() == Some(&p.id)
                    && r.published_ms <= until
            });
            let deleted = run.did.iter().any(|d| {
                matches!(d, Did::DeletedPost { post, at_ms, .. }
                    if Some(post) == p.names.as_ref() && *at_ms <= until)
            });
            if withdrawn || deleted {
                out.taken_back += 1;
                out.delivery.inconclusive += 1;
                continue;
            }
        }
        let could: Vec<usize> = (0..run.nodes.len())
            .filter(|&x| run.there(x, &p.community, made, made))
            .collect();
        let mut confirmed: Vec<i64> = Vec::new();
        for &x in &could {
            let mut got: Vec<i64> = witnesses
                .values()
                .filter_map(|&n| run.held_at(ev, x, run.rec(n)))
                .collect();
            got.sort_unstable();
            let (Some(&second), Some(placement)) = (got.get(1), run.held_at(ev, x, p)) else {
                continue;
            };
            let at = second.max(placement);
            confirmed.push(at - made);
            // By the end of the day after it held both, the node says so.
            let day = run.day_of(at) + 1;
            if run.meta.t0_ms + (day + 1) * DAY_MS <= run.end_ms {
                let said = days.said_confirmed.get(&(x, p.id.clone()));
                out.unsaid.check(said.is_some_and(|&d| d <= day), || {
                    format!(
                        "{} held placement {} and two eligible receipts at {} and didn't say it confirmed by day {day}'s end",
                        run.name(x),
                        Run::short(&p.id),
                        run.when(at)
                    )
                });
            }
        }
        confirmed.sort_unstable();
        if let Some(&t) = confirmed.get(could.len().div_ceil(2).max(1) - 1) {
            out.to_confirm.push(t.max(0) as f64 / HOUR_MS as f64);
        }
        if made + 24 * HOUR_MS > run.end_ms || bad_days.contains(&run.day_of(made)) {
            out.delivery.inconclusive += 1;
            continue;
        }
        let within = confirmed.partition_point(|&t| t <= 24 * HOUR_MS);
        let need = ((SHARE * could.len() as f64).ceil() as usize).max(1);
        out.delivery.check(within >= need, || {
            format!(
                "placement {} by {} at {}: {} eligible witnesses could confirm it ({}) and {} signed a receipt in time; with two receipts on {} of {} nodes within 24 hours",
                Run::short(&p.id),
                run.name(author),
                run.when(made),
                able.len(),
                took.iter()
                    .map(|&x| run.name(x))
                    .collect::<Vec<_>>()
                    .join(", "),
                witnesses.len(),
                within,
                could.len()
            )
        });
    }
    out
}

/// Stage 4.6's mark for the files of the posts a world of threads
/// places: each held by 95% of the subscribers within 6 hours.
#[derive(Default)]
struct Files {
    delivery: Tally,
    /// Posts with a file that were placed in the run.
    placed: u64,
    /// Hours from the placement to 95% of the subscribers holding the
    /// file, for those that got there.
    to_most: Vec<f64>,
    /// Not judged: the placement never had two eligible receipts in
    /// time, and its author withdrew it or deleted the post within the
    /// 6 hours.
    unconfirmed: u64,
    taken_back: u64,
}

fn files(run: &Run, ev: &Events, bad_days: &BTreeSet<i64>) -> Files {
    let mut out = Files::default();
    let receipts: Vec<u32> = run
        .recs
        .iter()
        .filter(|r| r.kind == "receipt")
        .map(|r| r.n)
        .collect();
    for d in &run.did {
        let Did::Wrote {
            node, post, blobs, ..
        } = d
        else {
            continue;
        };
        if blobs.is_empty() {
            continue;
        }
        // Its first placement: the file is the community's from then.
        let placement = run
            .recs
            .iter()
            .filter(|r| r.kind == "placement" && r.names.as_ref() == Some(post))
            .min_by_key(|r| r.published_ms);
        let (Some(p), Some(&author)) = (placement, run.by_name.get(node)) else {
            continue;
        };
        let made = p.published_ms;
        if made < run.start_ms || made >= run.end_ms {
            continue;
        }
        out.placed += 1;
        let until = made + FILE_WITHIN_MS;
        if until > run.end_ms || bad_days.contains(&run.day_of(made)) {
            out.delivery.inconclusive += 1;
            continue;
        }
        let withdrawn = run.recs.iter().any(|r| {
            r.kind == "placement_withdrawal"
                && r.names.as_ref() == Some(&p.id)
                && r.published_ms <= until
        });
        let deleted = run.did.iter().any(|d| {
            matches!(d, Did::DeletedPost { post: gone, at_ms, .. }
                if gone == post && *at_ms <= until)
        });
        if withdrawn || deleted {
            out.taken_back += 1;
            out.delivery.inconclusive += 1;
            continue;
        }
        if run.witnesses(p, receipts.iter().copied()).len() < 2 {
            out.unconfirmed += 1;
            out.delivery.inconclusive += 1;
            continue;
        }
        let there: Vec<usize> = (0..run.nodes.len())
            .filter(|&x| x != author && run.there(x, &p.community, made, made))
            .collect();
        if there.is_empty() {
            continue;
        }
        // A node holds the post's files once it holds the last of them.
        let mut times: Vec<i64> = there
            .iter()
            .filter_map(|&x| {
                blobs
                    .iter()
                    .map(|blob| ev.file_held[x].get(blob).copied())
                    .collect::<Option<Vec<i64>>>()
                    .and_then(|at| at.into_iter().max())
            })
            .map(|at| (at - made).max(0))
            .collect();
        times.sort_unstable();
        let need = ((SHARE * there.len() as f64).ceil() as usize).max(1);
        if let Some(&t) = times.get(need - 1) {
            out.to_most.push(t as f64 / HOUR_MS as f64);
        }
        let within = times.partition_point(|&t| t <= FILE_WITHIN_MS);
        out.delivery.check(within >= need, || {
            let lacking: Vec<&str> = there
                .iter()
                .filter(|&&x| {
                    blobs.iter().any(|blob| {
                        ev.file_held[x]
                            .get(blob)
                            .is_none_or(|&at| at > made + FILE_WITHIN_MS)
                    })
                })
                .map(|&x| run.name(x))
                .collect();
            format!(
                "the file of post {} by {}, placed at {}: on {} of {} nodes within 6 hours (not on {})",
                Run::short(post),
                run.name(author),
                run.when(made),
                within,
                there.len(),
                lacking.join(", ")
            )
        });
    }
    out
}

/// A community's newcomers and their first vouchers.
#[derive(Debug, Default, Clone, PartialEq)]
struct FirstVouchers {
    newcomers: usize,
    /// The days from subscribing to her first voucher, for each newcomer
    /// who got one, in order.
    days: Vec<f64>,
    /// The days each newcomer no voucher names had been there at the
    /// run's end, in order: she never qualified to write in words.
    never: Vec<f64>,
}

/// Each community's newcomers and their first vouchers, by its name: a
/// community with subscribers and no newcomer among them has a line too.
fn first_vouchers(
    nodes: &[NodeInfo],
    recs: &[Rec],
    end_ms: i64,
) -> BTreeMap<String, FirstVouchers> {
    let mut first: HashMap<&str, i64> = HashMap::new();
    for v in recs.iter().filter(|r| r.kind == "membership_voucher") {
        if let Some(subject) = &v.subject {
            let at = first.entry(subject.as_str()).or_insert(v.published_ms);
            *at = (*at).min(v.published_ms);
        }
    }
    let mut by: BTreeMap<String, FirstVouchers> = BTreeMap::new();
    for n in nodes.iter().filter(|n| n.role != Role::Visitor) {
        let c = by.entry(n.community.clone()).or_default();
        if n.role != Role::Newcomer {
            continue;
        }
        c.newcomers += 1;
        let days = |to_ms: i64| (to_ms - n.joined_ms).max(0) as f64 / DAY_MS as f64;
        match first.get(n.identity.as_str()) {
            Some(&at) => c.days.push(days(at)),
            None => c.never.push(days(end_ms)),
        }
    }
    for c in by.values_mut() {
        c.days.sort_by(f64::total_cmp);
        c.never.sort_by(f64::total_cmp);
    }
    by
}

/// Words need standing, read from every reply's basis.
fn words(run: &Run) -> Tally {
    let mut tally = Tally::default();
    let wrote: HashMap<&str, bool> = run
        .did
        .iter()
        .filter_map(|d| match d {
            Did::Replied { reply, words, .. } => Some((reply.as_str(), *words)),
            _ => None,
        })
        .collect();
    for r in run.recs.iter().filter(|r| r.kind == "reply") {
        let who = || {
            format!(
                "reply {} by {} at {}",
                Run::short(&r.id),
                run.author(r).map_or("an unknown author", |x| run.name(x)),
                run.when(r.published_ms)
            )
        };
        if r.no_basis {
            tally.check(wrote.get(r.id.as_str()) != Some(&true), || {
                format!("{}: words, and no basis for them", who())
            });
        } else if r.founding {
            tally.check(run.founding(&r.author), || {
                format!(
                    "{}: names founding standing, and its author is no founding member",
                    who()
                )
            });
        } else {
            let good = !r.vouchers.is_empty()
                && r.vouchers.iter().all(|v| {
                    run.rec_by_id(v).is_some_and(|v| {
                        v.kind == "membership_voucher"
                            && v.subject.as_ref() == Some(&r.author)
                            && v.published_ms <= r.published_ms
                    })
                });
            tally.check(good, || {
                format!(
                    "{}: names {} vouchers, and not all of them are vouchers for its author dated before it",
                    who(),
                    r.vouchers.len()
                )
            });
        }
    }
    tally
}

/// Looks through every subscriber's home, and every subscriber's event
/// log, for a visitor's identity or one of its node's own endpoints, as
/// text and as bytes.
fn search_homes(run: &Run) -> Result<Tally> {
    let mut tally = Tally::default();
    let mut needles: Vec<(Vec<u8>, String)> = Vec::new();
    for v in run.nodes.iter().filter(|n| n.role == Role::Visitor) {
        let mut ids: Vec<(&String, &str)> = vec![(&v.identity, "identity")];
        ids.extend(v.endpoints.iter().map(|e| (e, "endpoint")));
        for (id, what) in ids {
            let label = format!("{}'s {what} {}", v.name, Run::short(id));
            needles.push((id.as_bytes().to_vec(), label.clone()));
            let raw: Option<Vec<u8>> = (0..id.len() / 2)
                .map(|i| u8::from_str_radix(id.get(2 * i..2 * i + 2)?, 16).ok())
                .collect();
            if let Some(raw) = raw.filter(|raw| raw.len() >= 16) {
                needles.push((raw, label));
            }
        }
    }
    if needles.is_empty() {
        return Ok(tally);
    }
    for (x, n) in run.nodes.iter().enumerate() {
        if n.role == Role::Visitor {
            continue;
        }
        let mut files = vec![run.node_dir(x).join("events.jsonl")];
        let mut dirs = vec![run.dir.join("homes").join(n.name.to_lowercase())];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                match entry.file_type() {
                    Ok(t) if t.is_dir() => dirs.push(entry.path()),
                    Ok(t) if t.is_file() => files.push(entry.path()),
                    _ => {}
                }
            }
        }
        let mut found: BTreeSet<String> = BTreeSet::new();
        for file in files {
            for label in find_in(&file, &needles)? {
                found.insert(format!(
                    "{label} in {}",
                    file.strip_prefix(&run.dir).unwrap_or(&file).display()
                ));
            }
        }
        tally.check(found.is_empty(), || {
            format!(
                "{}: {}",
                n.name,
                found.iter().cloned().collect::<Vec<_>>().join("; ")
            )
        });
    }
    Ok(tally)
}

/// The needles a file holds, read a piece at a time: each place whose
/// first 8 bytes begin a needle is compared in full.
fn find_in(path: &Path, needles: &[(Vec<u8>, String)]) -> Result<BTreeSet<String>> {
    const PIECE: usize = 1 << 20;
    let key = |bytes: &[u8]| u64::from_le_bytes(bytes[..8].try_into().unwrap_or([0; 8]));
    let mut starts: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, (needle, _)) in needles.iter().enumerate() {
        starts.entry(key(needle)).or_default().push(i);
    }
    let longest = needles.iter().map(|(n, _)| n.len()).max().unwrap_or(8);
    let mut found = BTreeSet::new();
    let Ok(mut file) = File::open(path) else {
        return Ok(found);
    };
    let mut buf = vec![0u8; PIECE + longest];
    let mut kept = 0;
    loop {
        let read = file.read(&mut buf[kept..])?;
        let len = kept + read;
        if len >= 8 {
            for at in 0..=len - 8 {
                if let Some(which) = starts.get(&key(&buf[at..])) {
                    for &i in which {
                        if buf[at..len].starts_with(&needles[i].0) {
                            found.insert(needles[i].1.clone());
                        }
                    }
                }
            }
        }
        if read == 0 {
            return Ok(found);
        }
        // The tail goes first in the next piece, for a needle across two.
        let tail = len.min(longest - 1);
        buf.copy_within(len - tail..len, 0);
        kept = tail;
    }
}

/// What to judge beyond the run's own lines.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Search every subscriber's home for the visitors: reads every byte
    /// of every home.
    pub search_homes: bool,
    /// For a copy: the folder of the world it copies, where its own
    /// `meta.json` doesn't name one or names one that has moved. Its
    /// nodes' logs hold what each did before the copy began, and credited
    /// work is judged from their first line.
    pub copy_of: Option<PathBuf>,
}

/// What the harness of the world at `from` did before a copy of it began at
/// `start_ms`, of what the copy's judges read: the files and the replies it
/// had written, and which nodes were away or left.
fn did_before(from: &Path, start_ms: i64) -> Result<Vec<Did>> {
    let path = from.join("harness.jsonl");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut did: Vec<Did> = read_lines(&path)?;
    did.retain(|did| match did {
        Did::Wrote { at_ms, .. }
        | Did::Replied { at_ms, .. }
        | Did::Away { at_ms, .. }
        | Did::Left { at_ms, .. } => *at_ms < start_ms,
        _ => false,
    });
    Ok(did)
}

/// Judges the run under `dir`.
pub fn judge(dir: &Path, options: Options) -> Result<Judged> {
    let run = Run::load(dir)?;
    // A copy is judged from its world's first line where that world's
    // folder is there: what its harness did before the copy began is
    // read from it too.
    let before: Option<PathBuf> = run
        .meta
        .copy
        .and(options.copy_of.clone().or(run.meta.copy_from.clone()))
        .filter(|from| from.join("nodes").is_dir());
    let mut did: Vec<Did> = match &before {
        Some(from) => did_before(from, run.start_ms)?,
        None => Vec::new(),
    };
    did.extend(run.did.iter().cloned());
    // And what its nodes credited records by.
    let rule_before = match &before {
        Some(from) => Meta::rule_at(from)?,
        None => None,
    };
    // What stands behind each record: read once, for what a reply counts
    // as on a node and for credited work.
    let read = credited::read_register(
        &run.recs,
        &credited::founding_members(&run.nodes, &run.community),
        run.flood.keys().cloned(),
        credited::files_written(&did),
    );
    let replies = counted::replies(&run, &did, &read)?;
    let mut taken = Tally::default();
    let mut whole = Tally::default();
    let gone = read_gone(&run)?;
    let mut ev = read_events(
        &run,
        before.as_deref(),
        &replies,
        &gone,
        &mut taken,
        &mut whole,
    )?;
    let hours = read_hours(&run)?;
    let days = read_days(&run, &gone)?;
    let bad_days: BTreeSet<i64> = days
        .costs
        .iter()
        .filter(|c| !c.kept_up())
        .map(|c| c.day)
        .collect();
    let mut round = get_round(&run, &ev, &hours, &bad_days);
    let placed = placed(&run, &ev, &days, &bad_days);
    let files = files(&run, &ev, &bad_days);
    let words = words(&run);
    let first_vouchers = first_vouchers(&run.nodes, &run.recs, run.end_ms);
    let reopened = reopened::read(&run, &ev, &gone, &days.received);
    // The register holds each record a node's log says it stored: what
    // credited work, and every mark that names a record, are read from.
    let mut registered = Tally::default();
    if run.meta.files >= 1 {
        let known: HashSet<u32> = ev.arrived.iter().flat_map(HashMap::keys).copied().collect();
        registered.judged = known.len() as u64;
        for (id, (x, at)) in &ev.unregistered {
            registered.fail(|| {
                format!(
                    "{} stored record {} at {}, and the register hasn't it",
                    run.name(*x),
                    Run::short(id),
                    run.when(*at)
                )
            });
        }
    }

    // What went, by the rows.
    let mut room = Tally::default();
    let mut files_room = Tally::default();
    let mut closed_let_go = Tally::default();
    let mut gone_table: BTreeMap<(String, &str), (u64, u64)> = BTreeMap::new();
    for (x, row) in &gone.rows {
        let what = match (row.kind.as_str(), row.part.as_deref()) {
            ("reply", Some("members")) => "a member's reply".to_string(),
            ("reply", _) => "a newcomer's reply".to_string(),
            ("waiting", _) => "a reply that waited".to_string(),
            ("copy", _) => "copies of files".to_string(),
            ("tombstone", _) => "deleted marks".to_string(),
            (other, _) => other.to_string(),
        };
        let cell = gone_table.entry((what, why_word(row.why))).or_default();
        cell.0 += row.count.max(1);
        cell.1 += row.bytes;
        // Past their tenth the newcomers' replies take room from each
        // other alone: no copy of a file goes for one, as no member's
        // reply does.
        if row.kind == "copy" {
            files_room.check(row.why != GoneWhy::NewcomersPast, || {
                format!(
                    "{} let {} copies of files go ({} bytes) at {} for a newcomer's reply past the newcomers' tenth",
                    run.name(*x),
                    row.count.max(1),
                    row.bytes,
                    run.when(row.at_ms)
                )
            });
        }
        if row.kind != "reply" {
            continue;
        }
        let id = row.id.as_deref().unwrap_or("");
        room.check(
            !(row.part.as_deref() == Some("members") && row.why == GoneWhy::NewcomersPast),
            || {
                format!(
                    "{} let a member's reply {} go at {} for a newcomer's past the newcomers' tenth",
                    run.name(*x),
                    Run::short(id),
                    run.when(row.at_ms)
                )
            },
        );
        if row.why == GoneWhy::Closed
            && let Some(rec) = run.rec_by_id(id)
        {
            let closings = run.recs.iter().filter(|c| {
                (c.kind == "thread_closure" && c.thread == rec.thread)
                    || (c.kind == "thread_reopening"
                        && c.names
                            .as_ref()
                            .and_then(|closure| run.rec_by_id(closure))
                            .is_some_and(|closure| closure.thread == rec.thread))
            });
            let spans = run.closed_spans(closings.map(|c| c.n));
            closed_let_go.check(
                spans
                    .iter()
                    .any(|&(from, to)| rec.published_ms >= from && rec.published_ms < to),
                || {
                    format!(
                        "{} let reply {} go for a closure, and it's dated {}, when its thread was open",
                        run.name(*x),
                        Run::short(id),
                        run.when(rec.published_ms)
                    )
                },
            );
        }
    }
    // A Writer who resigned: her node refuses to place, and no placement
    // of hers is dated after.
    let mut resigned_after = Tally::default();
    let resigned_at = run.resigned();
    for d in &run.did {
        match d {
            Did::NotDone { what, .. } if what == "place after resigning" => resigned_after.ok(),
            Did::AskedToPlace { node, at_ms, .. } => {
                let who = run
                    .by_name
                    .get(node)
                    .map(|&x| run.nodes[x].identity.as_str());
                if who
                    .and_then(|w| resigned_at.get(w))
                    .is_some_and(|&since| *at_ms > since)
                {
                    resigned_after.fail(|| {
                        format!(
                            "{node}'s node took her request to place at {}, after she resigned",
                            run.when(*at_ms)
                        )
                    });
                }
            }
            _ => {}
        }
    }
    for p in run.recs.iter().filter(|r| r.kind == "placement") {
        if resigned_at
            .get(p.author.as_str())
            .is_some_and(|&since| p.published_ms > since)
        {
            resigned_after.fail(|| {
                format!(
                    "placement {} is dated {}, after its author resigned",
                    Run::short(&p.id),
                    run.when(p.published_ms)
                )
            });
        }
    }
    let behind_full = hours.behind_full;
    let (behind_waits, behind_tried) = (hours.behind_waits, hours.behind_tried);
    let behind_new = hours.behind_new;
    let behind = Tally {
        judged: hours.hours,
        failed: hours.behind.len() as u64,
        inconclusive: 0,
        examples: hours
            .behind
            .iter()
            .take(EXAMPLES)
            .map(|(x, at, held)| format!("{} at {}: {held}", run.name(*x), run.when(*at)))
            .collect(),
    };
    let visitors_known = if options.search_homes {
        search_homes(&run)?
    } else {
        Tally::default()
    };

    // The marks.
    let late = "Records signed in the run's last hour, or on a day the machine didn't keep up, aren't judged.";
    let before_copy = round.before_copy;
    let by_tombstone = round.by_tombstone;
    let delete_day = std::mem::take(&mut round.delete_day);
    let mut by_class = std::mem::take(&mut round.marks);
    let mut delivery = |class: Class| by_class.remove(&class).unwrap_or_default();
    let Days {
        agreement,
        placements_agree,
        closed_kept,
        deleted_shown,
        left_for_reason,
        stays_shown,
        unconfirmed_ends,
        confirmed_two,
        resigned,
        says_unkept,
        visitors,
        rounds_time,
        pending,
        paused,
        day_limit,
        flood_days,
        costs,
        nodes: mut node_costs,
        left_why,
        deletes_unplaced,
        confirmed_kept,
        placements_unheld,
        horizon_on,
        horizon_back,
        threads_say_missing,
        threads_say_uncertain,
        moved,
        standing_differs,
        ..
    } = days;
    let days_horizon = (horizon_on, horizon_back);
    let Placed {
        delivery: confirmed_in_time,
        few_witnesses,
        unwitnessed,
        taken_back,
        to_sign,
        to_confirm,
        unsaid,
    } = placed;
    // World C: what each asker asked of Mallory's nodes in each round.
    let mut pulls = Tally::default();
    for a in &run.asked {
        pulls.check(a.lists <= PULL_PAGES && a.paths <= PULL_PAGES, || {
            format!(
                "{} asked {} for {} pages of its list and {} of paths in round {} ({})",
                run.by_endpoint(&a.asker),
                a.mallory,
                a.lists,
                a.paths,
                a.round,
                run.when(a.at_ms)
            )
        });
    }
    // What each node was sent, and what of it was again.
    let mut again = Tally::default();
    let mut newcomers_hold = BTreeMap::new();
    for (x, followed) in std::mem::take(&mut ev.followed).into_iter().enumerate() {
        again.judged += followed.judged;
        again.inconclusive += followed.unknown;
        for miss in followed.misses {
            again.failed += 1;
            if again.examples.len() < EXAMPLES {
                again.examples.push(format!(
                    "{} let reply {} go at {} ({}) and stored it again at {}: {}",
                    run.name(x),
                    Run::short(&miss.reply),
                    run.when(miss.went_ms),
                    why_word(miss.why),
                    run.when(miss.stored_ms),
                    miss.says
                ));
            }
        }
        node_costs[x].newcomers = followed.traffic;
        newcomers_hold.insert(run.name(x).to_string(), followed.holds);
    }
    for (cost, sent) in node_costs.iter_mut().zip(&ev.from_mallory) {
        cost.from_mallory = *sent;
    }
    let nodes: BTreeMap<String, NodeCost> = node_costs
        .into_iter()
        .enumerate()
        .filter(|(x, _)| run.nodes[*x].role != Role::Visitor)
        .map(|(x, cost)| (run.name(x).to_string(), cost))
        .collect();
    let mut traffic = Traffic::default();
    for cost in nodes.values() {
        traffic.add(&cost.newcomers);
    }
    // Credited work, followed to its evidence apart from the nodes' word.
    let credited = credited::verify(&credited::Described {
        dir,
        nodes: &run.nodes,
        did: &did,
        recs: &run.recs,
        read: &read,
        start_ms: run.start_ms,
        end_ms: run.end_ms,
        copy: run.meta.copy.is_some(),
        before: before.as_deref(),
        rule: run.meta.rule(),
        rule_before,
    })?;
    let credit = credit_tally(&credited);
    // World C: nobody vouches for one of the flood's identities, and
    // none of them vouches.
    let mut earned = std::mem::take(&mut ev.flood_work);
    if !run.flood.is_empty() {
        let flood: HashSet<&str> = run.flood.values().map(|f| f.author.as_str()).collect();
        for r in run.recs.iter().filter(|r| r.kind == "membership_voucher") {
            let subject = r.subject.as_deref().unwrap_or("");
            earned.check(
                !flood.contains(subject) && !flood.contains(r.author.as_str()),
                || {
                    format!(
                        "a voucher by {} for {}, dated {}: one of them is the flood's",
                        run.by_identity.get(&r.author).map_or_else(
                            || Run::short(&r.author).to_string(),
                            |&x| run.name(x).to_string()
                        ),
                        run.by_identity.get(subject).map_or_else(
                            || Run::short(subject).to_string(),
                            |&x| run.name(x).to_string()
                        ),
                        run.when(r.published_ms)
                    )
                },
            );
        }
    }
    let marks = vec![
        whole.mark(
            "log_whole",
            0,
            Sort::Integrity,
            "Every node's event log is whole: numbered without a gap, each session begun and ended.",
            format!("{} lines couldn't be read.", ev.bad_lines),
        ),
        registered.mark(
            "register_whole",
            0,
            Sort::Integrity,
            "Every record a node's log says it stored is in the run's register.",
            "Not judged in a run made before the nodes handed over each record as they stored it (2026-12-30): its register has what some node still held at a day's end.",
        ),
        delivery(Class::Reaction).mark(
            "delivery_reaction",
            1,
            Sort::Delivery,
            "A newcomer's reaction is held by 95% of the subscribers within 1 hour.",
            late,
        ),
        delivery(Class::NewcomerText).mark(
            "delivery_newcomer_text",
            1,
            Sort::Delivery,
            "A vouched newcomer's reply in words is held by 95% within 1 hour.",
            late,
        ),
        words.mark(
            "words_need_standing",
            1,
            Sort::Integrity,
            "No node holds a reply in words whose author had neither founding standing nor a voucher dated before it.",
            "Read from every reply any node held at a day's end and every one the harness wrote.",
        ),
        agreement.mark(
            "agreement_replies",
            2,
            Sort::Integrity,
            "Nodes holding the same evidence for a reply give the same answer: kept, under what, its words, its thread closed.",
            "Judged at each day's end for every thread some node's holding changed, among the nodes that also say the same of the post.",
        ),
        closed_kept.mark(
            "closed_none_kept",
            2,
            Sort::Integrity,
            "No node keeps a reply dated in a closed interval of a thread whose closure it holds.",
            "",
        ),
        closed_let_go.mark(
            "closed_none_let_go_outside",
            2,
            Sort::Integrity,
            "No reply is let go for a closure that is dated outside the thread's closed intervals.",
            "",
        ),
        delivery(Class::MemberReply).mark(
            "delivery_member_reply",
            2,
            Sort::Delivery,
            "A member's reply is held by 95% of the subscribers within 1 hour.",
            late,
        ),
        delivery(Class::Closure).mark(
            "delivery_closure",
            2,
            Sort::Delivery,
            "A closure is held by 95% of the subscribers within 1 hour.",
            late,
        ),
        deleted_shown.mark(
            "deleted_not_shown",
            3,
            Sort::Integrity,
            "No node that knows a reply or a post deleted shows its words or the post.",
            "",
        ),
        delivery(Class::Delete).mark(
            "delivery_delete_hour",
            3,
            Sort::Delivery,
            "A delete reaches 95% of the nodes that hold its record within 1 hour.",
            format!(
                "{late} {before_copy} deletes of records from before a copy began aren't judged. A delete has reached a node that stored it, or that had let the reply go and kept a tombstone from the signed delete: {by_tombstone} times here it was the tombstone."
            ),
        ),
        delete_day.mark(
            "delivery_delete_day",
            3,
            Sort::Delivery,
            "A delete reaches every node that holds its record within 24 hours.",
            "Deletes signed in the run's last 24 hours aren't judged.",
        ),
        left_for_reason.mark(
            "left_for_a_reason",
            3,
            Sort::Integrity,
            "Every reply a node held and holds no more was deleted by its author or let go for a reason the node recorded.",
            "",
        ),
        room.mark(
            "members_not_let_go_for_newcomers",
            4,
            Sort::Integrity,
            "No member's reply is let go for a newcomer's reply once the newcomers' replies fill their tenth of discussion's half.",
            "Inside that tenth a newcomer's reply takes room as a member's does (ADR 0049, 6.0d), and so does any reply while it waits for what it names: those are in the table of what left.",
        ),
        files_room.mark(
            "files_not_let_go_for_newcomers",
            4,
            Sort::Integrity,
            "No copy of a file is let go for a newcomer's reply once the newcomers' replies fill their tenth of discussion's half.",
            "Judged on every row of copies a node let go for discussion's room. Copies that went for a member's reply, for the owner's own, or for a newcomer's inside the tenth are in the table of what left. The other half of the rule, that the newcomers are sure of their tenth and take it back from members' replies that borrowed it, isn't judged from a run's files: a node test holds it (`NOT_JUDGED`).",
        ),
        again.mark(
            "newcomers_not_stored_again_without_room",
            4,
            Sort::Integrity,
            "No newcomer's reply that a node let go for room is stored on that node again while the room there is as it was.",
            "As amended on 2026-12-30. Judged: each time a newcomer's reply went from a subscriber's node for another newcomer's past their tenth, for a member's, or because the community was over its room. It fails if the node stores that reply again and none of these holds: no newcomer's reply went for it, so it took free room; or room for a reply of its size had come free since it went (or its author's holdings among the newcomers' had fallen otherwise than for room: a delete of theirs, a closure, a member's answer under one of theirs), and what it took the place of was of an identity holding more than its author does with it, or was an older reply of its own author; or the node's owner opened its thread and it came by a page of it; or it came as the reply above one that waited, and one under it was stored with it. A list read again for room is no reason by itself. Who held how much is added up from what came and what left, not taken from the node. Each reply counts in it as its own signed record says: with the newcomers' unless its basis shows a recognized member, which one member's voucher alone doesn't, and at the bytes a node keeps of it. Inconclusive: stored again in a run whose lines don't say what it made room for, which are those from before 2026-12-30, or where the run's files don't say what a reply of either author counts as, or what a copy's node held as the copy began.",
        )
        .met_only_if_whole(),
        behind.mark(
            "never_behind",
            5,
            Sort::Integrity,
            "No node calls its community behind while there is room it hasn't tried.",
            format!(
                "Judged each hour for each node. Behind: the node passed ordinary records over for lack of room. Not counted: {behind_full} node-hours behind with no room to give, its records leaving under 1 KiB of the community's room once the replies that could give way are taken off; {behind_waits} where less than a tenth of the room could be made, which a node waits for before it starts its lists over; {behind_tried} where it had started them over with that much room, or within a tenth of it, and a record still found none (one larger than all that could go, or one that waits for what it names, which waits only in free room); and {behind_new} where it fell behind in the round before the line, and tries its room as its next round begins. The replies that could give way are every reply but the owner's own and the ones above hers, added up from the replies and not from the node's own totals. The room a node last tried with is the node's own figure. The owner's own posts' files aren't told apart from other copies: each miss is to be read."
            ),
        ),
        says_unkept.mark(
            "says_part_unkept",
            5,
            Sort::Integrity,
            "A node that let a reply go for room says earlier replies of that thread aren't kept.",
            "As amended on 2026-12-29 (ADR 0049, 6.0h): for every reply a node let go for room, doesn't hold again, and whose author hasn't taken it back, the node's answer for that thread counts it as missing, or says replies of that part may be missing. Judged twice: on each reply as it goes, and on each thread a reply went from that day, where the replies that ever went and aren't back are no more than the node counts. A reply the node's log says went with its author's delete held is owed no word, then or after its tombstone has gone for room, and is judged on that claim: its author had signed a delete of it by then, by the world's records. The count isn't judged in a thread with a closure or a reopening. A run written before the amendment was built is judged by what its nodes said then: that part of the thread isn't kept.",
        ),
        confirmed_two.mark(
            "confirmed_needs_two",
            6,
            Sort::Integrity,
            "No node comes to say a placement confirmed while it holds fewer than two receipts by eligible, independent witnesses.",
            format!(
                "Eligible: a founding member or one whose receipt names vouchers, signed from 10 minutes before the placement to 24 hours after. Independent: neither the author nor the sponsor, and two different people. Judged the day a node first says so, on the receipts it holds at that day's end and the ones its notes say left it before: it goes on saying so after it lets receipts go, which happened at {confirmed_kept} node-days' ends here."
            ),
        ),
        placements_agree.mark(
            "agreement_placements",
            6,
            Sort::Integrity,
            "Nodes holding the same receipts for a placement give the same answer on whether it's confirmed.",
            "",
        ),
        confirmed_in_time.mark(
            "delivery_confirmed",
            6,
            Sort::Delivery,
            "A placement two eligible witnesses could confirm is confirmed on 95% of the nodes within 24 hours.",
            format!(
                "Judged on who could have witnessed it, not on the receipts signed: two members other than its author and its sponsor whose nodes took the placement within 24 hours of its date (or who signed an eligible receipt). {unwitnessed} such placements had fewer than two eligible receipts: each is a miss, but {taken_back} their author withdrew, or deleted the post of, within those 24 hours. Not judged: those, placements of the last 24 hours, and {} that fewer than two such members' nodes took in time.",
                few_witnesses.len()
            ),
        ),
        unsaid.mark(
            "says_confirmed",
            6,
            Sort::Integrity,
            "A node that holds a placement and two eligible receipts says it confirmed by the next day's end.",
            "",
        ),
        stays_shown.mark(
            "stays_shown",
            6,
            Sort::Integrity,
            "A post a node shows on a placement it holds two eligible receipts for doesn't stop being shown but by its author's withdrawal or delete.",
            format!(
                "Judged while the node holds a placement of the post, on the placements it said were confirmed the day before. A node that holds none any more, and still holds something of the thread, let the record go: {placements_unheld} times here, each to be read."
            ),
        ),
        unconfirmed_ends.mark(
            "unconfirmed_ends",
            6,
            Sort::Integrity,
            "A post a node shows on a placement it never held two eligible receipts for stops being shown 72 hours after the placement's date: not before, but by its author's withdrawal or delete, and not later.",
            "Judged at each day's end on a node that is on: a post that stopped being shown is read against the last placement the node showed it by, and one still shown may be an hour past its 72.",
        ),
        Tally {
            judged: resigned.judged + resigned_after.judged,
            failed: resigned.failed + resigned_after.failed,
            inconclusive: 0,
            examples: resigned.examples.into_iter().chain(resigned_after.examples).collect(),
        }
        .mark(
            "resigned_writer",
            6,
            Sort::Integrity,
            "A Writer who resigned places nothing more: her node refuses, no placement of hers is dated after, and none is confirmed on any node.",
            "Judged on each request she made after resigning and each placement of hers any node held.",
        ),
        taken.mark(
            "offered_is_taken",
            7,
            Sort::Integrity,
            "A reply offered is a reply taken: held within 2 rounds, or the node logged why not.",
            "Stage 6's own part of delivery: it doesn't depend on who lists whom.",
        ),
        visitors.mark(
            "visitors_hold_nothing",
            8,
            Sort::Integrity,
            "A visitor's node has no subscription, no row in a community table and at most 32 MiB of visits.",
            "",
        ),
        visitors_known.mark(
            "visitors_unknown",
            8,
            Sort::Integrity,
            "No subscriber's home and no subscriber's event log holds a visitor's identity or one of its node's own endpoints.",
            if options.search_homes {
                "Every file under each home, as text and as bytes."
            } else {
                "The homes weren't searched in this report."
            },
        ),
        rounds_time.mark(
            "rounds_in_time",
            4,
            Sort::Integrity,
            "No subscriber's node's round runs past its 3 minutes.",
            "Wall time, judged each day on each node's longest round: every node of the world runs on one machine.",
        ),
        pending.mark(
            "pending_bounded",
            4,
            Sort::Integrity,
            "What waits on a node stays within 200 records a community and 1,000 a node.",
            "Read after every round; judged each day on the most a node had.",
        ),
        paused.mark(
            "never_paused",
            4,
            Sort::Integrity,
            "No subscriber's node pauses its community.",
            "Judged at each day's end for each node.",
        ),
        files.delivery.mark(
            "delivery_file",
            4,
            Sort::Delivery,
            "A placed post's file is held by 95% of the subscribers within 6 hours.",
            format!(
                "Stage 4.6's mark, read from each node's log of the files it fetched: from the placement's signed date, among the subscribers there then, its author's node aside. Not judged: posts placed in the run's last 6 hours or on a day the machine didn't keep up, {} whose placement never had two eligible receipts in time (the placements' mark has those), and {} their author withdrew or deleted within the 6 hours.",
                files.unconfirmed, files.taken_back
            ),
        ),
        pulls.mark(
            "pulls_bounded",
            4,
            Sort::Integrity,
            "No pull reads more than 10 pages of a list or of a path, whatever is on offer.",
            "World C: counted by Mallory's nodes, for each asker in each round. Nothing to judge in a world without them.",
        ),
        day_limit.mark(
            "flood_day_limit",
            4,
            Sort::Integrity,
            "No subscriber's node holds more than 10 reactions of one day by one of the flood's identities.",
            "World C: judged at each day's end for each node and each identity it holds a reaction of.",
        ),
        earned.mark(
            "flood_earns_nothing",
            4,
            Sort::Integrity,
            "No work is noted for a record by one of the flood's identities, no day is credited to one of them or from one of Mallory's nodes, and no voucher is for one or by one.",
            format!(
                "World C: judged on every item of work and every credited day in the subscribers' logs, and every voucher any node held. {} items of work were noted from Mallory's nodes: members' records they passed on, which wait for a worker they never name. Stage 5.6's own judge follows each credited day to its evidence in `credited_work_verified`.",
                ev.work_from_mallory
            ),
        ),
        credit.mark(
            "credited_work_verified",
            4,
            Sort::Integrity,
            "Every credited day rests on a record or a file its receiver asked for of that endpoint, lacked and stored, that a recognized member's standing is behind, served by a node of the run for its own bound identity and not its own content; and every node's table holds the days and the sources its log credited, and no others.",
            format!(
                "Verified apart from what the nodes say qualifies, by stage 5.6's judge of crediting on each subscriber's log and the harness's description of the world, then each node's tables read from its home. No day is verified by what its receiver says that it found of a record. {} credits with an endpoint were judged. {} credited days are verified: the rules allow them and something they rest on is established as work from the register and the harness's own files. {} are wrongly credited. {} are unverified: no rule forbids them, and everything they rest on is something the judge can't establish{}. {} nodes' tables were compared with their logs, {} rows; {} couldn't be{}. Judged: the verified and the wrongly credited days and the rows compared. Failed: each wrongly credited day once, and each row or source a log never credited. Inconclusive: the unverified days, the rows and homes not compared, and where a log and its table, or the judge's model of it, disagree. Met only with nothing inconclusive.",
                credited.credits,
                credited.verified_days,
                credited.wrong.len(),
                credited.unverified_days + credited.before_log,
                if credited.before_log > 0 {
                    format!(
                        " ({} of them on the copy's first day, their evidence before its log)",
                        credited.before_log
                    )
                } else {
                    String::new()
                },
                credited.tables_read,
                credited.table_rows,
                credited.tables_unread + credited.homes_absent,
                if credited.rows_before_log > 0 {
                    format!(
                        ", and {} rows from before the copy's log were compared with nothing",
                        credited.rows_before_log
                    )
                } else {
                    String::new()
                },
            ),
        )
        .met_only_if_whole(),
    ];

    // What the harness did.
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut count = |name: String, by: u64| *counts.entry(name).or_insert(0) += by;
    let mut not_done: BTreeMap<(String, String), u64> = BTreeMap::new();
    for d in &run.did {
        let value = serde_json::to_value(d)?;
        let kind = value.as_object().and_then(|o| o.keys().next()).cloned();
        count(format!("did_{}", kind.unwrap_or_default()), 1);
        match d {
            Did::Replied { words: true, .. } => count("did_replied_words".into(), 1),
            Did::Replied { words: false, .. } => count("did_replied_emoji".into(), 1),
            Did::NotDone { what, why, .. } => {
                let why: String = why
                    .split(':')
                    .next()
                    .unwrap_or(why)
                    .chars()
                    .take(80)
                    .collect();
                *not_done.entry((what.clone(), why)).or_insert(0) += 1;
            }
            _ => {}
        }
    }
    for r in &run.recs {
        count(format!("records_{}", r.kind), 1);
    }
    count("nodes".into(), run.nodes.len() as u64);
    count(
        "subscribers".into(),
        run.nodes.iter().filter(|n| n.role != Role::Visitor).count() as u64,
    );
    count("days".into(), costs.len() as u64);
    count("days_not_kept_up".into(), bad_days.len() as u64);
    count("pulls_made".into(), costs.iter().map(|c| c.pulls).sum());
    count(
        "pulls_timed_out".into(),
        costs.iter().map(|c| c.timed_out).sum(),
    );
    count(
        "pulls_timed_out_of_nodes_off".into(),
        costs.iter().map(|c| c.timed_out_off).sum(),
    );
    count(
        "pulls_failed_otherwise".into(),
        costs.iter().map(|c| c.failed_otherwise()).sum(),
    );
    count("before_copy_did".into(), run.before.len() as u64);
    count(
        "replies_held_by_none_at_end".into(),
        costs.last().map_or(0, |c| c.held_by_none),
    );
    count(
        "held_share_most_in_1000".into(),
        costs
            .iter()
            .map(|c| (1000.0 * c.held_share).round() as u64)
            .max()
            .unwrap_or(0),
    );
    count("deletes_unplaced".into(), deletes_unplaced);
    count("deletes_reached_by_tombstone".into(), by_tombstone);
    count("gone_rows".into(), gone.rows.len() as u64);
    count("behind_no_room_hours".into(), behind_full);
    count("behind_waits_for_a_tenth_hours".into(), behind_waits);
    count("behind_tried_hours".into(), behind_tried);
    count("behind_new_hours".into(), behind_new);
    count("confirmed_kept_without_two".into(), confirmed_kept);
    count("placements_no_longer_held".into(), placements_unheld);
    for (community, v) in &first_vouchers {
        let c = community.to_lowercase();
        count(format!("newcomers_{c}"), v.newcomers as u64);
        count(format!("first_voucher_{c}"), v.days.len() as u64);
        count(format!("never_vouched_{c}"), v.never.len() as u64);
    }
    count(
        "placements_few_witnesses".into(),
        few_witnesses.len() as u64,
    );
    count("placements_unwitnessed".into(), unwitnessed);
    count("placements_unwitnessed_taken_back".into(), taken_back);
    // What went for a newcomer's reply, inside the newcomers' tenth and
    // past it, and the newcomers' replies that went for anything: a
    // world that reached the tenth has some.
    let went_for = |why: GoneWhy| -> u64 {
        gone.rows
            .iter()
            .filter(|(_, row)| row.why == why)
            .map(|(_, row)| row.count.max(1))
            .sum()
    };
    count(
        "gone_for_a_newcomers_inside_tenth".into(),
        went_for(GoneWhy::Newcomers),
    );
    count(
        "gone_for_a_newcomers_past_tenth".into(),
        went_for(GoneWhy::NewcomersPast),
    );
    count(
        "gone_newcomers_replies".into(),
        gone.rows
            .iter()
            .filter(|(_, row)| row.kind == "reply" && row.part.as_deref() != Some("members"))
            .count() as u64,
    );
    // A reply a node let go, fetched again and let go again.
    let mut went: HashMap<(usize, &str), u64> = HashMap::new();
    for (x, row) in &gone.rows {
        if let ("reply", Some(id)) = (row.kind.as_str(), row.id.as_deref()) {
            *went.entry((*x, id)).or_insert(0) += 1;
        }
    }
    count("gone_replies".into(), went.values().sum());
    count(
        "gone_replies_again".into(),
        went.values().map(|n| n - 1).sum(),
    );
    count(
        "gone_most_one_reply".into(),
        went.values().copied().max().unwrap_or(0),
    );
    // Newcomers' replies that came to a node, and that came again
    // (`again`): traffic, which no mark judges.
    let (recovery, left_over, for_nothing) = (
        traffic.recovery(),
        traffic.left_over(),
        traffic.for_nothing(),
    );
    for (name, n) in [
        ("newcomer_arrivals", traffic.came),
        ("newcomer_arrival_bytes", traffic.came_bytes),
        ("newcomer_arrivals_again", traffic.again),
        ("newcomer_arrivals_again_bytes", traffic.again_bytes),
        ("newcomer_arrivals_again_recovery", recovery.0),
        ("newcomer_arrivals_again_recovery_bytes", recovery.1),
        ("newcomer_arrivals_again_left_over", left_over.0),
        ("newcomer_arrivals_again_left_over_bytes", left_over.1),
        ("newcomer_arrivals_again_for_nothing", for_nothing.0),
        ("newcomer_arrivals_again_for_nothing_bytes", for_nothing.1),
        ("newcomers_stored", traffic.stored),
        ("newcomers_stored_again", traffic.stored_again),
        (
            "newcomers_stored_again_without_room",
            traffic
                .stored_again_why
                .get(&StoredAgain::WithoutRoom)
                .copied()
                .unwrap_or(0),
        ),
        ("newcomers_refused_after_fetch", traffic.refused),
        ("newcomers_passed_past_level", traffic.past_level),
        ("newcomers_passed_entombed", traffic.entombed),
        ("newcomers_passed_no_hint", traffic.no_hint),
        ("newcomers_went_for_room", traffic.went),
        ("newcomers_went_most_one_reply", traffic.went_most),
        ("newcomers_went_with_some_room", traffic.went_with_some_room),
        ("lists_read_again", traffic.lists_again),
        (
            "mallory_sent_most_to_one",
            nodes.values().map(|n| n.from_mallory.0).max().unwrap_or(0),
        ),
    ] {
        count(name.into(), n);
    }
    count("flood_records".into(), run.flood.len() as u64);
    count(
        "flood_held_most".into(),
        flood_days.iter().map(|f| f.most.0).max().unwrap_or(0),
    );
    count(
        "flood_most_a_day".into(),
        flood_days.iter().map(|f| f.most_a_day).max().unwrap_or(0),
    );
    count("mallory_asked".into(), run.asked.len() as u64);
    count(
        "mallory_lists_most".into(),
        run.asked.iter().map(|a| a.lists as u64).max().unwrap_or(0),
    );
    count(
        "mallory_paths_most".into(),
        run.asked.iter().map(|a| a.paths as u64).max().unwrap_or(0),
    );
    count(
        "mallory_sent".into(),
        run.asked.iter().map(|a| a.sent as u64).sum(),
    );
    for (class, (judged, reached)) in &round.all_there {
        if let Some(key) = class.key() {
            count(format!("all_there_judged_{key}"), *judged);
            count(format!("all_there_reached_{key}"), *reached);
        }
    }
    let records_of = |class: Class| round.by_class.get(&class).map_or(0, |sp| sp.records);
    count("comparison_notes".into(), records_of(Class::Note));
    count("file_announcements".into(), records_of(Class::Announcement));
    count(
        "no_room_left_out".into(),
        round.by_class.values().map(|sp| sp.no_room).sum(),
    );
    count("files_placed".into(), files.placed);
    count("files_unconfirmed".into(), files.unconfirmed);
    count("files_taken_back".into(), files.taken_back);
    let mut received = PullReceived::default();
    for c in &costs {
        received.add(&c.received);
    }
    for (name, n) in [
        ("discussion_lists", received.discussion_lists),
        ("discussion_list_bytes", received.discussion_list_bytes),
        ("other_list_bytes", received.other_list_bytes),
        ("path_bytes", received.path_bytes),
        ("thread_bytes", received.thread_bytes),
        ("get_bytes", received.get_bytes),
        ("records", received.records),
        ("replies", received.replies),
        ("reply_bytes", received.reply_bytes),
    ] {
        count(format!("received_{name}"), n);
    }
    for (name, n) in [
        ("lists", received.reopened_lists),
        ("list_bytes", received.reopened_list_bytes),
        ("listed", received.reopened_listed),
    ] {
        count(format!("received_reopened_{name}"), n);
    }
    for (name, n) in reopened.counts() {
        count(name, n);
    }
    count("credits_judged".into(), credited.credits);
    count("credited_days_allowed".into(), credited.allowed_days);
    count("credited_days_verified".into(), credited.verified_days);
    count("credited_days_unverified".into(), credited.unverified_days);
    count("credited_days_wrong".into(), credited.wrong.len() as u64);
    count("credits_wrong".into(), credited.wrong_credits);
    count("credited_days_before_copys_log".into(), credited.before_log);
    count(
        "credit_rows_before_copys_log".into(),
        credited.rows_before_log,
    );
    count(
        "credit_copy_from_the_start".into(),
        u64::from(run.meta.copy.is_some() && credited.from_the_start),
    );
    count("credit_homes_absent".into(), credited.homes_absent as u64);
    count("credit_tables_read".into(), credited.tables_read as u64);
    count("credit_table_rows".into(), credited.table_rows);
    count("credit_tables_unread".into(), credited.tables_unread as u64);
    count(
        "credit_table_unlogged".into(),
        credited.unlogged.len() as u64,
    );
    count("credit_table_absent".into(), credited.absent.len() as u64);
    count(
        "credit_disagreements".into(),
        credited.disagreements.len() as u64,
    );
    count("credit_refusals".into(), credited.refusals);
    count("credit_days_unshown".into(), credited.unshown);
    count("credit_days_from_no_node".into(), credited.from_no_node);
    count("credit_days_missed".into(), credited.missed.values().sum());
    count(
        "credit_served_established".into(),
        credited.served_established,
    );
    count("credit_served_ruled_out".into(), credited.served_ruled_out);
    count(
        "credit_served_unestablished".into(),
        credited.served_unestablished,
    );
    count("credit_records_unknown".into(), credited.served_unknown);
    count("register_work".into(), read.work.len() as u64);
    count("register_not_work".into(), read.not_work.len() as u64);
    count("register_unestablished".into(), read.unestablished);
    count("register_missing".into(), ev.unregistered.len() as u64);
    count("horizon_on".into(), days_horizon.0);
    count("threads_say_missing".into(), threads_say_missing);
    count("threads_say_uncertain".into(), threads_say_uncertain);
    count("horizon_back".into(), days_horizon.1);
    count("replies_moved".into(), moved);
    count("standing_differs".into(), standing_differs);
    for (what, n) in &ev.became {
        count(format!("offered: {what}"), *n);
    }

    let report = Report {
        run: &run,
        marks: &marks,
        counts: &counts,
        not_done: &not_done,
        round: &round,
        ev: &ev,
        gone_table: &gone_table,
        left_why: &left_why,
        few_witnesses: &few_witnesses,
        to_sign: &to_sign,
        to_confirm: &to_confirm,
        first_vouchers: &first_vouchers,
        files_placed: files.placed,
        files_to_most: &files.to_most,
        costs: &costs,
        hours: &hours,
        bad_days: &bad_days,
        flood_days: &flood_days,
        reopened: &reopened,
        credited: &credited,
        nodes: &nodes,
        traffic: &traffic,
    }
    .write()?;
    Ok(Judged {
        marks,
        counts,
        nodes,
        newcomers_hold,
        report,
    })
}

/// The report of the run under `dir`, which is also written beside it
/// with the marks (`report.md`, `marks.json`).
pub fn report(dir: &Path) -> Result<String> {
    report_with(dir, Options::default())
}

pub fn report_with(dir: &Path, options: Options) -> Result<String> {
    let judged = judge(dir, options)?;
    std::fs::write(dir.join("marks.json"), serde_json::to_vec_pretty(&judged)?)?;
    std::fs::write(dir.join("report.md"), &judged.report)?;
    Ok(judged.report)
}

fn mib(bytes: f64) -> String {
    format!("{:.1}", bytes / (1 << 20) as f64)
}

/// The median, the 90th percentile and the most.
fn mid(values: &[f64]) -> (Option<f64>, Option<f64>, Option<f64>) {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    (
        quantile(&sorted, 0.5),
        quantile(&sorted, 0.9),
        sorted.last().copied(),
    )
}

struct Report<'a> {
    run: &'a Run,
    marks: &'a [Mark],
    counts: &'a BTreeMap<String, u64>,
    not_done: &'a BTreeMap<(String, String), u64>,
    round: &'a Round,
    ev: &'a Events,
    gone_table: &'a BTreeMap<(String, &'a str), (u64, u64)>,
    left_why: &'a BTreeMap<String, u64>,
    few_witnesses: &'a [String],
    to_sign: &'a [f64],
    to_confirm: &'a [f64],
    first_vouchers: &'a BTreeMap<String, FirstVouchers>,
    files_placed: u64,
    files_to_most: &'a [f64],
    costs: &'a [DayCost],
    hours: &'a Hours,
    bad_days: &'a BTreeSet<i64>,
    flood_days: &'a [FloodDay],
    reopened: &'a reopened::Reopened,
    credited: &'a credited::Verified,
    nodes: &'a BTreeMap<String, NodeCost>,
    traffic: &'a Traffic,
}

impl Report<'_> {
    /// What each node was sent, and what of it had been there before.
    fn write_nodes(&self, o: &mut String) -> Result<()> {
        use std::fmt::Write;
        let kib = |bytes: u64| format!("{:.0}", bytes as f64 / 1024.0);
        writeln!(o, "## What each node was sent, and what came again")?;
        writeln!(o)?;
        let t = self.traffic;
        writeln!(
            o,
            "Newcomers' replies that came to a subscriber's node: {} ({} KiB), of which {} ({} KiB) had come to the same node before. Traffic is counted here and judged by no mark. What became of the ones that came again:",
            t.came,
            kib(t.came_bytes),
            t.again,
            kib(t.again_bytes)
        )?;
        writeln!(o)?;
        writeln!(o, "| | What became of it | Replies | KiB |")?;
        writeln!(o, "|---|---|---:|---:|")?;
        for (became, (records, bytes)) in &t.again_became {
            writeln!(
                o,
                "| {} | {} | {records} | {} |",
                match became {
                    _ if became.recovery() => "recovery",
                    _ if became.for_nothing() => "fetched for nothing",
                    Again::LeftOver => "room left over",
                    _ => "neither",
                },
                became.word(),
                kib(*bytes)
            )?;
        }
        writeln!(o)?;
        writeln!(
            o,
            "Stored: {}, of which {} on a node that had stored the same reply before. Why it could be:",
            t.stored, t.stored_again
        )?;
        writeln!(o)?;
        for (why, n) in &t.stored_again_why {
            writeln!(o, "- {}: {n}", why.word())?;
        }
        if t.stored_again_why.is_empty() {
            writeln!(o, "- none was")?;
        }
        writeln!(o)?;
        writeln!(
            o,
            "Fetched and refused for want of room: {}. Entries of lists passed by without a fetch: {} past what their author may hold there, {} deleted by their author, {} without an author or a date while there was no room. Lists read again from their start because there was room again: {}. Newcomers' replies went for room {} times, one reply at most {} times on one node; {} of those times the node's last line said the smallest reply still had room there, and a larger one came.",
            t.refused,
            t.past_level,
            t.entombed,
            t.no_hint,
            t.lists_again,
            t.went,
            t.went_most,
            t.went_with_some_room
        )?;
        writeln!(o)?;
        writeln!(
            o,
            "| Node | Newcomers' replies that came | KiB | Came again | As recovery | In room left over | For nothing | KiB for nothing | Stored | Stored again | Without room | Refused for room | Passed by past the level | Lists read again | Sent by Mallory's nodes |"
        )?;
        writeln!(
            o,
            "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
        )?;
        for (name, node) in self.nodes {
            let t = &node.newcomers;
            let (recovery, nothing) = (t.recovery(), t.for_nothing());
            writeln!(
                o,
                "| {name} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                t.came,
                kib(t.came_bytes),
                t.again,
                recovery.0,
                t.left_over().0,
                nothing.0,
                kib(nothing.1),
                t.stored,
                t.stored_again,
                t.stored_again_why
                    .get(&StoredAgain::WithoutRoom)
                    .copied()
                    .unwrap_or(0),
                t.refused,
                t.past_level,
                t.lists_again,
                node.from_mallory.0
            )?;
        }
        writeln!(o)?;
        writeln!(
            o,
            "What each node's pulls received over the run, in KiB of its peers' answers, and what its rounds took: wall time (every node of the world runs on one machine), and its database's statements and steps of SQLite's engine, its peers' questions included, if the run counted them:"
        )?;
        writeln!(o)?;
        writeln!(
            o,
            "| Node | Discussion's lists | Other lists | Paths | Opened threads | Answers with records | All | Rounds | Mean, ms | Longest, ms | Statements a round | Thousand steps a round |"
        )?;
        writeln!(
            o,
            "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
        )?;
        for (name, node) in self.nodes {
            let r = &node.received;
            let per = |all: u64| all as f64 / node.rounds.max(1) as f64;
            writeln!(
                o,
                "| {name} | {} | {} | {} | {} | {} | {} | {} | {:.1} | {} | {} | {} |",
                kib(r.discussion_list_bytes),
                kib(r.other_list_bytes),
                kib(r.path_bytes),
                kib(r.thread_bytes),
                kib(r.get_bytes),
                kib(node.received_bytes()),
                node.rounds,
                per(node.round_ms),
                node.round_ms_max,
                node.database
                    .map_or("–".into(), |(runs, _)| format!("{:.0}", per(runs))),
                node.database.map_or("–".into(), |(_, steps)| format!(
                    "{:.0}",
                    per(steps) / 1000.0
                )),
            )?;
        }
        writeln!(o)?;
        Ok(())
    }

    fn write(&self) -> Result<String> {
        use std::fmt::Write;
        let Report {
            run,
            marks,
            counts,
            costs,
            round,
            hours,
            ..
        } = self;
        let mut o = String::new();
        let s = &run.meta.settings;
        let n = |key: &str| counts.get(key).copied().unwrap_or(0);
        let talks: Vec<&str> = s.talks.iter().map(|t| t.name.as_str()).collect();
        writeln!(o, "# A world of threads: {}", talks.join(" and "))?;
        writeln!(o)?;
        let roles = |role: Role| run.nodes.iter().filter(|n| n.role == role).count();
        writeln!(
            o,
            "Seed {}, {} days{}, {} subscribers ({} founders, {} Writers, {} other founding members, {} newcomers) and {} visitors. Built from {}; {} of wall time.",
            s.seed,
            costs.len(),
            run.meta.copy.map_or(String::new(), |c| format!(
                " from day {} of the world it copies, changed by `{}`",
                c.from_day,
                serde_json::to_string(&c.change)
                    .unwrap_or_default()
                    .trim_matches('"')
            )),
            n("subscribers"),
            roles(Role::Founder),
            roles(Role::Writer),
            roles(Role::Member),
            roles(Role::Newcomer),
            roles(Role::Visitor),
            run.meta.commit.as_deref().unwrap_or("an unnamed commit"),
            humantime::format_duration(std::time::Duration::from_secs(run.meta.wall_secs)),
        )?;
        writeln!(o)?;

        writeln!(o, "## What the owners did")?;
        writeln!(o)?;
        writeln!(
            o,
            "{} posts written, {} placements asked for and {} seen signed ({} sponsored). {} replies in words and {} reactions; {} taken back. {} posts deleted, {} withdrawn, {} threads closed and {} reopened. {} visits, {} older threads opened, {} restarts.",
            n("did_wrote"),
            n("did_asked_to_place"),
            n("did_signed"),
            n("did_sponsored"),
            n("did_replied_words"),
            n("did_replied_emoji"),
            n("did_took_back"),
            n("did_deleted_post"),
            n("did_withdrew"),
            n("did_closed"),
            n("did_reopened"),
            n("did_visited"),
            n("did_opened_older"),
            n("did_restarted"),
        )?;
        if !self.not_done.is_empty() {
            writeln!(o)?;
            writeln!(o, "What an owner was to do and couldn't:")?;
            writeln!(o)?;
            writeln!(o, "| What | Why | Times |")?;
            writeln!(o, "|---|---|---:|")?;
            for ((what, why), times) in self.not_done {
                writeln!(o, "| {what} | {why} | {times} |")?;
            }
        }
        writeln!(o)?;

        writeln!(o, "## Marks")?;
        writeln!(o)?;
        writeln!(
            o,
            "| Aim | Mark | | Verdict | Judged | Failed | Not judged |"
        )?;
        writeln!(o, "|---:|---|---|---|---:|---:|---:|")?;
        for m in marks.iter() {
            writeln!(
                o,
                "| {} | {} | {} | {} | {} | {} | {} |",
                if m.aim == 0 {
                    "–".to_string()
                } else {
                    m.aim.to_string()
                },
                m.says,
                match m.sort {
                    Sort::Integrity => "integrity",
                    Sort::Delivery => "delivery",
                },
                match m.verdict {
                    Verdict::Met => "met",
                    Verdict::Missed => "**missed**",
                    Verdict::NotJudged => "nothing to judge",
                    Verdict::Inconclusive => "**inconclusive**",
                },
                m.judged,
                m.failed,
                m.inconclusive,
            )?;
        }
        writeln!(o)?;
        if !self.bad_days.is_empty() {
            writeln!(
                o,
                "**The machine didn't keep up on days {:?}:** more than {}% of the pulls its nodes made that day timed out. The time marks leave those days' records out.",
                self.bad_days, TIMED_OUT_PULLS_PERCENT
            )?;
            writeln!(o)?;
        }
        for m in marks.iter().filter(|m| m.verdict == Verdict::Missed) {
            writeln!(
                o,
                "**Missed: {}** {} of {}. {}",
                m.says, m.failed, m.judged, m.note
            )?;
            writeln!(o)?;
            for e in &m.examples {
                writeln!(o, "- {e}")?;
            }
            if m.failed as usize > m.examples.len() {
                writeln!(o, "- and {} more.", m.failed as usize - m.examples.len())?;
            }
            writeln!(o)?;
        }
        if !self.few_witnesses.is_empty() {
            writeln!(
                o,
                "Placements that fewer than two eligible witnesses could have confirmed, which stay unconfirmed by the rule and aren't a miss:"
            )?;
            writeln!(o)?;
            for p in self.few_witnesses.iter().take(20) {
                writeln!(o, "- {p}")?;
            }
            writeln!(o)?;
        }

        writeln!(o, "## Getting round")?;
        writeln!(o)?;
        writeln!(
            o,
            "For each record, among the subscribers who were there when it was signed, its author's node aside. A delete is for the nodes that held what it deletes. Two shares are given. The first, which the marks are judged on, is of the nodes that could hold the record: those that said they had no room for it are left out. The second is of all of them, everyone the record was for, with those nodes counted as not reached."
        )?;
        writeln!(o)?;
        let head = "Records | Minutes to half (median) | Minutes to 95% (median) | Share after 1 h | 6 h | 24 h | Reached nobody in 1 h | No room | Of all there, after 1 h | 6 h | 24 h |";
        let rule = "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|";
        writeln!(o, "| | {head}")?;
        writeln!(o, "{rule}")?;
        let line = |o: &mut String, name: &str, sp: &Spread| -> std::fmt::Result {
            let of = |sum: f64, judged: u64| {
                if judged == 0 {
                    "–".to_string()
                } else {
                    format!("{:.1}%", 100.0 * sum / judged as f64)
                }
            };
            let share = |w: usize| of(sp.share[w], sp.judged[w]);
            let all = |w: usize| of(sp.share_all[w], sp.judged_all[w]);
            writeln!(
                o,
                "| {name} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                sp.records,
                show(mid(&sp.to_half).0),
                show(mid(&sp.to_most).0),
                share(0),
                share(1),
                share(2),
                sp.nobody[0],
                sp.no_room,
                all(0),
                all(1),
                all(2),
            )
        };
        for (class, sp) in &round.by_class {
            line(&mut o, class.word(), sp)?;
        }
        writeln!(o)?;
        if !round.all_there.is_empty() {
            writeln!(
                o,
                "**The marked records over all the subscribers there.** Each mark above is judged over the nodes that could hold the record. The same records over everyone they were for, the nodes without room for them counted as not reached:"
            )?;
            writeln!(o)?;
            writeln!(
                o,
                "| | Judged by its mark | Reached 95% of those that could hold it within the hour | Judged over all there | Reached 95% of all there within the hour |"
            )?;
            writeln!(o, "|---|---:|---:|---:|---:|")?;
            for (class, (judged, reached)) in &round.all_there {
                let mark = class
                    .key()
                    .and_then(|key| marks.iter().find(|m| m.key == format!("delivery_{key}")));
                writeln!(
                    o,
                    "| {} | {} | {} | {judged} | {reached} |",
                    class.word(),
                    mark.map_or(0, |m| m.judged),
                    mark.map_or(0, |m| m.judged - m.failed),
                )?;
            }
            writeln!(o)?;
        }
        writeln!(
            o,
            "**Replies and reactions, by how many other nodes listed their author's node** when they were signed (the known problem of peer retention: a record leaves a node only when a node that lists it pulls):"
        )?;
        writeln!(o)?;
        writeln!(o, "| Author's node | {head}")?;
        writeln!(o, "{rule}")?;
        for (b, sp) in round.by_bucket.iter().enumerate() {
            line(&mut o, BUCKETS[b], sp)?;
        }
        writeln!(o)?;
        if round.by_class.contains_key(&Class::Note) {
            writeln!(
                o,
                "**The control's comparison notes, by the same** (one text note a member, a record with no stage 6 in it: what the lists do to it, to read the other run's replies beside). Stage 4.6's own announcements of its posts' files are a row of their own in the table above, in both runs, and aren't among these:"
            )?;
            writeln!(o)?;
            writeln!(o, "| Author's node | {head}")?;
            writeln!(o, "{rule}")?;
            for (b, sp) in round.notes_by_bucket.iter().enumerate() {
                line(&mut o, BUCKETS[b], sp)?;
            }
            writeln!(o)?;
        }
        let c = &round.causes;
        let reasons: u64 = c.reasons.values().sum();
        if c.lists + c.listed_held + c.offered + reasons > 0 {
            writeln!(
                o,
                "**Why a node lacked a marked record an hour after it was signed** (each node and record once):"
            )?;
            writeln!(o)?;
            writeln!(o, "| Cause | Times |")?;
            writeln!(o, "|---|---:|")?;
            writeln!(
                o,
                "| No node it listed held the record two rounds before the hour was up: the lists kept it in (peer retention) | {} |",
                c.lists
            )?;
            writeln!(
                o,
                "| A node it listed held it for two rounds, and it wasn't offered in the hour (to be read: stage 6's, or a pull that didn't happen) | {} |",
                c.listed_held
            )?;
            writeln!(
                o,
                "| Offered within the hour, not held, no reason logged (stage 6's) | {} |",
                c.offered
            )?;
            for (why, times) in &c.reasons {
                writeln!(o, "| Not taken: {why} | {times} |")?;
            }
            writeln!(o)?;
        }
        if self.files_placed > 0 {
            let file = marks.iter().find(|m| m.key == "delivery_file");
            let (m, _, most) = mid(self.files_to_most);
            writeln!(
                o,
                "**Files of placed posts** (stage 4.6's mark, 95% of the subscribers within 6 hours of the placement): {} posts with a file were placed, {} judged, {} missed, {} not judged. Hours from the placement to 95% of the subscribers holding the file: {} at the median, {} at the most ({} files got there).",
                self.files_placed,
                file.map_or(0, |m| m.judged),
                file.map_or(0, |m| m.failed),
                file.map_or(0, |m| m.inconclusive),
                show(m),
                show(most),
                self.files_to_most.len(),
            )?;
            writeln!(o)?;
        }
        let lists: Vec<f64> = {
            let mut all: Vec<f64> = hours
                .on
                .values()
                .next_back()
                .into_iter()
                .flat_map(|on| {
                    on.iter()
                        .enumerate()
                        .filter(|(x, _)| run.nodes[*x].role != Role::Visitor)
                        .map(|(_, &n)| n as f64)
                })
                .collect();
            all.sort_by(f64::total_cmp);
            all
        };
        writeln!(
            o,
            "At the last hour a subscriber's node was on {} lists at the median and {} at the least; {} nodes were on none and {} on 1 or 2.",
            show(quantile(&lists, 0.5)),
            show(lists.first().copied()),
            lists.iter().filter(|&&l| l == 0.0).count(),
            lists.iter().filter(|&&l| (1.0..=2.0).contains(&l)).count(),
        )?;
        writeln!(o)?;

        writeln!(o, "## Offered and taken")?;
        writeln!(o)?;
        writeln!(
            o,
            "Every reply a node asked a peer for, was sent, or passed by in a peer's list, and what became of it as the node logged it:"
        )?;
        writeln!(o)?;
        writeln!(o, "| What became of it | Times |")?;
        writeln!(o, "|---|---:|")?;
        for (what, times) in &self.ev.became {
            writeln!(o, "| {what} | {times} |")?;
        }
        writeln!(o)?;

        writeln!(o, "## What left, and why")?;
        writeln!(o)?;
        if self.gone_table.is_empty() {
            writeln!(o, "Nothing was let go from any node's discussion.")?;
        } else {
            writeln!(o, "| What | Why | Count | MiB |")?;
            writeln!(o, "|---|---|---:|---:|")?;
            for ((what, why), (count, bytes)) in self.gone_table {
                writeln!(o, "| {what} | {why} | {count} | {} |", mib(*bytes as f64))?;
            }
        }
        writeln!(o)?;
        if !self.left_why.is_empty() {
            writeln!(
                o,
                "Replies a node held at one day's end and not at the next, by what its lines and rows say:"
            )?;
            writeln!(o)?;
            for (why, times) in self.left_why {
                writeln!(o, "- {why}: {times}")?;
            }
            writeln!(o)?;
        }
        writeln!(
            o,
            "A node's replies went {} times in all; {} of those times the node had let the same reply go before and fetched it again, one reply at most {} times on one node. A node's horizon (the date it lists a discussion after) moved on after {} rounds, when replies went for room, and back after {} rounds, when the node had room again.",
            n("gone_replies"),
            n("gone_replies_again"),
            n("gone_most_one_reply"),
            n("horizon_on"),
            n("horizon_back"),
        )?;
        writeln!(o)?;
        writeln!(
            o,
            "Replies a node showed under another parent than their record names: {}. Replies whose author two nodes with the same evidence described differently (member, vouched, newcomer), which no mark judges: {}. Deletes a node knew that the harness could put in no thread: {}.",
            n("replies_moved"),
            n("standing_differs"),
            n("deletes_unplaced"),
        )?;
        writeln!(o)?;

        self.write_nodes(&mut o)?;

        writeln!(o, "## Placements and vouchers")?;
        writeln!(o)?;
        let (m, p90, most) = mid(self.to_sign);
        writeln!(
            o,
            "From the owner's request to her node's signature: {} hours at the median, {} at the 90th percentile, {} at the most ({} placements). From the signature to half the nodes holding it with two eligible receipts: {} hours at the median, {} at the most.",
            show(m),
            show(p90),
            show(most),
            self.to_sign.len(),
            show(mid(self.to_confirm).0),
            show(mid(self.to_confirm).2),
        )?;
        writeln!(o)?;
        writeln!(
            o,
            "A newcomer's first voucher, each community by itself. Days are from subscribing. Never: no voucher names her by the run's end, so she never qualified to write in words; the days are how long she had been there by then."
        )?;
        writeln!(o)?;
        writeln!(
            o,
            "| Community | Newcomers | Got a first voucher | Days to it: median | 90th percentile | Most | Never got one | Days there, least to most |"
        )?;
        writeln!(o, "|---|---:|---:|---:|---:|---:|---:|---|")?;
        for (community, v) in self.first_vouchers {
            let (m, p90, most) = mid(&v.days);
            writeln!(
                o,
                "| {community} | {} | {} | {} | {} | {} | {} | {} |",
                v.newcomers,
                v.days.len(),
                show(m),
                show(p90),
                show(most),
                v.never.len(),
                match (v.never.first(), v.never.last()) {
                    (Some(least), Some(most)) => format!("{least:.1} to {most:.1}"),
                    _ => "–".to_string(),
                },
            )?;
        }
        writeln!(o)?;
        writeln!(
            o,
            "The nodes' own logs show {} people vouched for.",
            self.ev.vouched.len(),
        )?;
        writeln!(o)?;

        if !run.flood.is_empty() {
            writeln!(o, "## The flood")?;
            writeln!(o)?;
            let mut kinds: BTreeMap<(i64, &str), (u64, u64, BTreeSet<&str>)> = BTreeMap::new();
            for f in run.flood.values() {
                let k = kinds.entry((f.day, f.kind.word())).or_default();
                k.0 += 1;
                k.1 += u64::from(f.listed);
                k.2.insert(f.author.as_str());
            }
            writeln!(
                o,
                "Mallory's nodes held reactions nobody wrote by hand, each signed by an identity with a declaration and dated the day it was first listed. A subscriber's node was given one of Mallory's nodes as a contact of the community {} times in all, by the request the app sends for any contact.",
                n("did_met")
            )?;
            writeln!(o)?;
            writeln!(o, "| From day | Kind | Reactions | Listed | Identities |")?;
            writeln!(o, "|---:|---|---:|---:|---:|")?;
            for ((day, kind), (all, listed, who)) in &kinds {
                writeln!(o, "| {day} | {kind} | {all} | {listed} | {} |", who.len())?;
            }
            writeln!(o)?;
            let (mut lists, mut paths, mut gets, mut sent, mut bytes) =
                (0u64, 0u64, 0u64, 0u64, 0u64);
            for a in &run.asked {
                lists += a.lists as u64;
                paths += a.paths as u64;
                gets += a.gets as u64;
                sent += a.sent as u64;
                bytes += a.bytes;
            }
            writeln!(
                o,
                "Asked of Mallory's nodes, over {} askers' rounds: {lists} pages of the flood's list (the most in one asker's round {}), {paths} pages of paths (the most {}), {gets} requests for records. They sent {sent} of the flood's records, {} MiB.",
                run.asked.len(),
                n("mallory_lists_most"),
                n("mallory_paths_most"),
                mib(bytes as f64)
            )?;
            writeln!(o)?;
            writeln!(
                o,
                "| Day | Held by Mallory's | Listed | Nodes holding any | Reactions held, all nodes | Most on one node | Their MiB | A tenth of discussion's half there, MiB | Most of one identity's day |"
            )?;
            writeln!(o, "|---:|---:|---:|---:|---:|---:|---:|---:|---:|")?;
            for f in self.flood_days {
                writeln!(
                    o,
                    "| {} | {} | {} | {} of {} | {} | {} | {} | {} | {} |",
                    f.day,
                    f.held_by_mallory,
                    f.listed,
                    f.holders,
                    f.nodes,
                    f.reactions,
                    f.most.0,
                    mib(f.most.1 as f64),
                    mib(f.most.2 as f64),
                    f.most_a_day
                )?;
            }
            writeln!(o)?;
            writeln!(
                o,
                "Not judged from a run's files: that the flood's identities keep to a tenth of discussion's half once a member's reply wants the room. The files don't say what a node's newcomers held at the moment a member's reply went; the node test `community_flood` holds it on one node, and the table gives each day's end beside the tenth."
            )?;
            writeln!(o)?;
        }
        {
            writeln!(o, "## Credited work, verified")?;
            writeln!(o)?;
            let c = self.credited;
            writeln!(
                o,
                "Each credited day followed to its evidence, apart from what the nodes say qualifies: what its receiver asked for of which endpoint, what came and what became of it, the signed assignment it kept (checked again), and the harness's own description of who runs which node, who signed what, and what stands behind each record. Where a receiver says that it found a receipt valid, or another record that names vouchers, the walks in its log have to bear that out. {} credits were judged.",
                c.credits,
            )?;
            writeln!(o)?;
            if let Some(earlier) = self.run.meta.rule().earlier() {
                writeln!(o, "{earlier}")?;
                writeln!(o)?;
            }
            writeln!(o, "| Credited days | | |")?;
            writeln!(o, "|---|---:|---|")?;
            writeln!(
                o,
                "| Verified | {} | the rules allow the day, and something it rests on is established as work |",
                c.verified_days
            )?;
            writeln!(
                o,
                "| Wrongly credited | {} | a rule forbids the day ({} credits) |",
                c.wrong.len(),
                c.wrong_credits
            )?;
            writeln!(
                o,
                "| Unverified | {} | no rule forbids the day, and nothing it rests on can be established |",
                c.unverified_days + c.before_log
            )?;
            writeln!(o)?;
            writeln!(
                o,
                "What is established as work is read from the register by the protocol's own rules, never from what a node made of a record: a reply whose basis shows its author a recognized member at its date (founding standing then, or vouchers from two issuers, each walked back to founding standing), a voucher its walk finds valid, a receipt, a sponsorship or a Writer recognition whose basis shows a member, a placement or another record whose signer (or sponsor) is a member then, the delete of one of those by somebody who is, and a file the harness had written. Ruled out: a reply whose basis shows less, a declaration, the delete of such a reply, a carried delete by another key, and everything Mallory's nodes held. Of the records and files that came to a node from the run's first moment on, {} times one was established as work, {} times one was ruled out, {} times one the register holds couldn't be established, and {} times one was in neither the register nor the harness's files. The register holds {} records{}",
                c.served_established,
                c.served_ruled_out,
                c.served_unestablished,
                c.served_unknown,
                run.recs.len(),
                match self.ev.unregistered.len() {
                    0 => ", among them every record a node's log says it stored.".to_string(),
                    n => format!(
                        ". Missing from it, though a node's log says it was stored: {n}. A run made before 2026-12-30 registered only what some node still held at a day's end."
                    ),
                }
            )?;
            writeln!(o)?;
            if c.unverified_days + c.before_log > 0 {
                writeln!(o, "The first unverified days:")?;
                writeln!(o)?;
                for line in c.unverified.iter().take(EXAMPLES) {
                    writeln!(o, "- {line}")?;
                }
                writeln!(o)?;
            }
            if run.meta.copy.is_some() {
                if c.from_the_start {
                    writeln!(
                        o,
                        "A copy, judged from its world's first line: each node's log is its world's up to where the world was kept, then the copy's own, so the copy's first day and every row of its tables are judged as a whole run's are. What came in the world's lines counts by the rule its nodes credited by. The credits counted are those from the copy's first moment on."
                    )?;
                } else {
                    writeln!(
                        o,
                        "A copy, judged without its world's logs for at least one node (`--copy-of` names the world's folder). Such a node's log begins with the copy, after the last round its world ran before it was kept, which is on the copy's first UTC day: {} days credited on that day that the copy's log alone doesn't allow are unverified, and {} rows of that day and earlier in the tables were compared with nothing.",
                        c.before_log, c.rows_before_log
                    )?;
                }
                writeln!(o)?;
            }
            let mut causes: BTreeMap<&str, u64> = BTreeMap::new();
            for w in &c.wrong {
                *causes.entry(w.cause.text()).or_insert(0) += 1;
            }
            if !causes.is_empty() {
                writeln!(o, "| Wrongly credited days | Why |")?;
                writeln!(o, "|---:|---|")?;
                for (why, days) in &causes {
                    writeln!(o, "| {days} | {why} |")?;
                }
                writeln!(o)?;
                for w in c.wrong.iter().take(EXAMPLES) {
                    writeln!(o, "- {}", w.says)?;
                }
                writeln!(o)?;
            }
            writeln!(
                o,
                "The tables: {} nodes' tables of credited days and their sources were read from their homes and compared with their logs both ways, {} rows. {} rows or sources are in a table and were never credited in its node's log (failed). {} days or sources a log credited and never removed aren't in its table (inconclusive). A node with no log is compared with an empty table, and a node that left its community keeps the days it credited there until they age out, so it is compared as any other. {} homes were left unread for a write-ahead log beside their database, and {} nodes of the run have no home under its folder (inconclusive). Of a node's database only the days and their sources are read: assignments, blocks and what waits are judged from the log.",
                c.tables_read,
                c.table_rows,
                c.unlogged.len(),
                c.absent.len(),
                c.tables_unread,
                c.homes_absent
            )?;
            for line in c.unlogged.iter().chain(&c.absent).take(EXAMPLES) {
                writeln!(o, "- {line}")?;
            }
            writeln!(o)?;
            let missed: u64 = c.missed.values().sum();
            writeln!(
                o,
                "Participation, never a failure of this mark: {} days the rules allow were never credited{}, {} were correctly refused (the worker's own content, a blocked endpoint, an answer with a refused record), and {} weren't due for want of evidence (a record, a voucher say, that wasn't found valid in time, or one that the receiver found nobody's standing behind). {} days of records came from an endpoint that is no node's of the run and were credited to nobody, as they must be: Mallory's nodes pass members' records on and name no worker. {} places where a log and the judge's model of its table disagree{}",
                missed,
                if c.missed.is_empty() {
                    String::new()
                } else {
                    format!(
                        " ({})",
                        c.missed
                            .iter()
                            .map(|(why, n)| format!("{n} {why}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                },
                c.refusals,
                c.unshown,
                c.from_no_node,
                c.disagreements.len(),
                if c.disagreements.is_empty() { "." } else { ":" }
            )?;
            for line in c.disagreements.iter().take(EXAMPLES) {
                writeln!(o, "- {line}")?;
            }
            writeln!(o)?;
            writeln!(
                o,
                "What this doesn't establish: that the endpoint served the record, since a serving node logs no asker and the receiver's log is the only account of an answer; that a receiver was right to find nobody's standing behind a record it didn't credit{}. The register's walk reads no withdrawal of membership and no restriction: none is made in these worlds.",
                if self.ev.unregistered.is_empty() {
                    ""
                } else {
                    "; and what stands behind a record the register never saw"
                }
            )?;
            writeln!(o)?;
        }

        writeln!(o, "## What is held, and what it costs")?;
        writeln!(o)?;
        writeln!(
            o,
            "| Day | Nodes | Replies of the last 30 days | Held by no node | By 3 or more | Mean share of nodes holding one | Node-threads saying part isn't kept | Records, MiB (median node) | Files, MiB | Database, MiB | Home, MiB (most) |"
        )?;
        writeln!(
            o,
            "|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
        )?;
        let every = (costs.len() / 12).max(1);
        let shown: Vec<&DayCost> = costs
            .iter()
            .enumerate()
            .filter(|(i, _)| i % every == 0 || i + 1 == costs.len())
            .map(|(_, c)| c)
            .collect();
        for c in &shown {
            writeln!(
                o,
                "| {} | {} | {} | {} | {} | {:.1}% | {} | {} | {} | {} | {} |",
                c.day,
                c.nodes,
                c.replies,
                c.held_by_none,
                c.held_by_three,
                100.0 * c.held_share,
                c.part_unkept,
                mid(&c.records).0.map_or("–".into(), mib),
                mid(&c.files).0.map_or("–".into(), mib),
                mid(&c.db).0.map_or("–".into(), mib),
                mid(&c.home).2.map_or("–".into(), mib),
            )?;
        }
        writeln!(o)?;
        writeln!(
            o,
            "A reply no node holds is counted, and isn't called lost here: replies taken back and those under a deleted post aren't among them. The share is over the nodes there at the day's end: a node that left its community for good is neither one that holds a reply nor one that could."
        )?;
        if run.meta.copy.is_some() {
            let took_back = run
                .before
                .iter()
                .filter(|d| matches!(d, Did::TookBack { .. }))
                .count();
            let deleted = run
                .before
                .iter()
                .filter(|d| matches!(d, Did::DeletedPost { .. }))
                .count();
            writeln!(o)?;
            if run.dir.join(BEFORE).exists() {
                writeln!(
                    o,
                    "This is a copy, and it took over what its world's owners did before its first day: {took_back} replies taken back and {deleted} posts deleted, left out above as its own are."
                )?;
            } else {
                writeln!(
                    o,
                    "This is a copy made before a copy took over what its world's owners did before its first day: replies taken back and posts deleted then are counted above as replies no node holds."
                )?;
            }
        }
        writeln!(o)?;
        let run_days: Vec<RunDay> = read_lines(&run.dir.join("run.jsonl")).unwrap_or_default();
        writeln!(
            o,
            "| Day | Rounds a node | Mean round, ms | Longest, ms | Listed | Fetched | Stored | Passed by | Pulls made | Timed out | Of a node that was off | Of the pulls of nodes on | Failed otherwise | Left for room | Most waiting | Log, MiB | Wall, s | Processor, s | Memory, MiB |"
        )?;
        writeln!(
            o,
            "|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
        )?;
        for c in &shown {
            let rd = run_days.iter().find(|r| r.day == c.day);
            writeln!(
                o,
                "| {} | {} | {:.1} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                c.day,
                c.rounds / c.nodes.max(1) as u64,
                c.round_ms as f64 / c.rounds.max(1) as f64,
                c.round_ms_max,
                c.listed,
                c.fetched,
                c.stored,
                c.passed_by,
                c.pulls,
                c.timed_out,
                c.timed_out_off,
                match c.pulls.saturating_sub(c.timed_out_off) {
                    0 => "–".to_string(),
                    on => format!("{:.2}%", 100.0 * c.timed_out_on() as f64 / on as f64),
                },
                c.failed_otherwise(),
                c.gone,
                c.pending,
                mib(c.events_bytes as f64),
                rd.map_or("–".into(), |r| format!("{:.0}", r.wall_secs)),
                rd.map_or("–".into(), |r| format!("{:.0}", r.cpu_secs)),
                rd.map_or("–".into(), |r| mib(r.peak_memory as f64)),
            )?;
        }
        writeln!(o)?;
        writeln!(
            o,
            "Pulls made: each time a node asked a peer for a community's records, over all nodes. Timed out: those that stopped on a wait that ran out, the connection's or a request's, and their share of the pulls made; a day with more than {}% has its time marks read as inconclusive. Of a node that was off: the pulls that timed out because the harness had their peer switched off or out of its community at that round; they are left out of the share, on both sides, since such a pull can only wait out its time (counted from 2026-12-29; a run from before has none, and its share has both in it). Failed otherwise: a busy peer, a refusal, a connection that broke. A run made before these were counted (2026-12-28) has no pulls made.",
            TIMED_OUT_PULLS_PERCENT
        )?;
        writeln!(o)?;
        writeln!(
            o,
            "What the nodes' pulls received, in the bytes of their peers' answers, summed over the nodes. A list is read every round whether or not anything is new. An answer with records carries whatever a round asked for, of every kind, and the posts that come beside placements; the replies among them are counted by their records as signed."
        )?;
        writeln!(o)?;
        writeln!(
            o,
            "| Day | Discussion's lists, pages | KiB | Other lists, pages | KiB | Paths, pages | KiB | Opened threads, KiB | Answers with records | KiB | Records in them | Replies among them | The replies, KiB | List and path bytes for each reply |"
        )?;
        writeln!(
            o,
            "|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
        )?;
        let kib = |bytes: u64| format!("{:.1}", bytes as f64 / 1024.0);
        let for_each = |r: &PullReceived| {
            (r.discussion_list_bytes + r.path_bytes)
                .checked_div(r.replies)
                .map_or("–".to_string(), |b| b.to_string())
        };
        let mut all = PullReceived::default();
        for c in costs.iter() {
            all.add(&c.received);
        }
        for c in &shown {
            let r = &c.received;
            writeln!(
                o,
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                c.day,
                r.discussion_lists,
                kib(r.discussion_list_bytes),
                r.other_lists,
                kib(r.other_list_bytes),
                r.paths,
                kib(r.path_bytes),
                kib(r.thread_bytes),
                r.gets,
                kib(r.get_bytes),
                r.records,
                r.replies,
                kib(r.reply_bytes),
                for_each(r),
            )?;
        }
        writeln!(o)?;
        writeln!(
            o,
            "Over the run: {} bytes of discussion's lists and paths for each reply a node received, beside the reply's own record. That is the lists' whole cost spread over the replies that came, not what one more reply adds: a round with nothing new reads its lists too.",
            for_each(&all),
        )?;
        writeln!(o)?;
        let bytes = |pick: fn(&Rec) -> bool| -> Vec<f64> {
            run.recs
                .iter()
                .filter(|r| r.kind == "reply" && pick(r))
                .map(|r| r.bytes as f64)
                .collect()
        };
        let (words, emoji) = (bytes(|r| !r.no_basis), bytes(|r| r.no_basis));
        writeln!(
            o,
            "A reply's record as signed: {} bytes at the median with a basis ({} of them), {} bytes without one, a newcomer's reaction ({}). The most that waited on one node at an hour's end: {}. Nodes not active or with something to tell their owner, summed over the days' ends: {}.",
            show(mid(&words).0),
            words.len(),
            show(mid(&emoji).0),
            emoji.len(),
            hours.most_pending,
            costs.iter().map(|c| c.not_active).sum::<u64>(),
        )?;
        writeln!(o)?;
        writeln!(
            o,
            "The harness's own log has {} lines; the register {} records ({}).",
            run.did.len(),
            run.recs.len(),
            counts
                .iter()
                .filter_map(|(k, v)| Some(format!(
                    "{} {}",
                    v,
                    k.strip_prefix("records_")?.replace('_', " ")
                )))
                .collect::<Vec<_>>()
                .join(", "),
        )?;
        writeln!(o)?;

        self.reopened.write(run, &mut o)?;

        writeln!(o, "## Not judged here")?;
        writeln!(o)?;
        for line in NOT_JUDGED {
            writeln!(o, "- {line}")?;
        }
        Ok(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, community: &str, role: Role, joined_day: i64) -> NodeInfo {
        NodeInfo {
            name: name.into(),
            community: community.into(),
            identity: name.to_lowercase(),
            media: format!("{name}-media"),
            endpoints: Vec::new(),
            role,
            joined_ms: joined_day * DAY_MS,
        }
    }

    fn voucher(n: u32, by: &str, subject: &str, day: i64) -> Rec {
        Rec {
            n,
            id: format!("v{n}"),
            kind: "membership_voucher".into(),
            author: by.into(),
            subject: Some(subject.into()),
            published_ms: day * DAY_MS,
            ..Rec::default()
        }
    }

    /// The measure the check that the machine kept up had until
    /// 2026-12-28: the median, over the nodes, of a node's failed pulls
    /// for each of its rounds. Kept here to show what it took for what.
    fn median_of_failed_for_each_round(nodes: &[(u64, PulledSum)]) -> f64 {
        let mut shares: Vec<f64> = nodes
            .iter()
            .map(|(rounds, p)| p.failed as f64 / *rounds as f64)
            .collect();
        shares.sort_by(f64::total_cmp);
        quantile(&shares, 0.5).unwrap_or(0.0)
    }

    fn day_of(nodes: &[(u64, PulledSum)]) -> DayCost {
        let mut day = DayCost::default();
        for (rounds, pulled) in nodes {
            day.rounds += rounds;
            day.pulled(pulled);
        }
        day
    }

    fn pulled(pulls: u64, failed: u64, timed_out: u64) -> PulledSum {
        PulledSum {
            pulls,
            failed,
            timed_out,
            ..PulledSum::default()
        }
    }

    /// A copy's judges take from its world's earlier days what they need of
    /// them. The length of what Pam wrote before the copy began is one: what
    /// her reply takes on a node rests on it (`counted`).
    #[test]
    fn a_copy_takes_over_what_its_judges_need() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(did_before(dir.path(), DAY_MS).unwrap(), []);
        let replied = |at_ms: i64| Did::Replied {
            node: "Pam".into(),
            community: "Gardeners".into(),
            post: "tomatoes".into(),
            parent: None,
            reply: format!("at {at_ms}"),
            words: true,
            text_bytes: 300,
            at_ms,
        };
        let away = |at_ms: i64| Did::Away {
            node: "Oto".into(),
            back: false,
            at_ms,
        };
        let took_back = Did::TookBack {
            node: "Pam".into(),
            community: "Gardeners".into(),
            post: "tomatoes".into(),
            reply: "at 0".into(),
            at_ms: 1,
        };
        let did = [
            replied(0),
            took_back,
            away(5),
            replied(DAY_MS),
            away(DAY_MS),
        ];
        let lines = did
            .iter()
            .map(|did| serde_json::to_string(did).unwrap() + "\n");
        std::fs::write(dir.path().join("harness.jsonl"), lines.collect::<String>()).unwrap();
        let before = did_before(dir.path(), DAY_MS).unwrap();
        assert_eq!(before, [replied(0), away(5)]);
    }

    /// The plan's check: a day's time marks are inconclusive when more
    /// than 2% of the pulls made that day timed out. It is judged on the
    /// pulls made and the pulls that timed out, added up over the nodes,
    /// and not on failures of other kinds or on a node's rounds.
    #[test]
    fn the_machine_kept_up_unless_two_in_a_hundred_pulls_timed_out() {
        // Seven nodes, 72 rounds each, ten pulls a round. In eight rounds
        // each met a peer that was busy or refused, and in two more a pull
        // timed out. By the old measure every node had 10 failed pulls in
        // 72 rounds, 14%, and the day was thrown out. Of 5,040 pulls 14
        // timed out, 0.3%: the machine kept up, and the 56 other failures
        // are still there to read.
        let busy: Vec<_> = (0..7).map(|_| (72, pulled(720, 10, 2))).collect();
        assert!(median_of_failed_for_each_round(&busy) > 0.02);
        let day = day_of(&busy);
        assert_eq!((day.pulls, day.timed_out), (5040, 14));
        assert!(day.kept_up());
        assert_eq!(day.failed_otherwise(), 56);

        // Five nodes without a failure, and two a fifth of whose pulls
        // timed out. The median node had none, so the old measure passed
        // the day. Of 5,040 pulls 288 timed out, 5.7%: it didn't keep up.
        let mut slow: Vec<_> = (0..5).map(|_| (72, pulled(720, 0, 0))).collect();
        slow.extend((0..2).map(|_| (72, pulled(720, 144, 144))));
        assert!(median_of_failed_for_each_round(&slow) <= 0.02);
        let day = day_of(&slow);
        assert_eq!((day.pulls, day.timed_out), (5040, 288));
        assert!(!day.kept_up());
        assert_eq!(day.failed_otherwise(), 0);

        // The threshold is "more than 2%": 20 of 1,000 is within it, 21
        // isn't. A day with no pull has none that timed out.
        assert!(day_of(&[(72, pulled(1000, 20, 20))]).kept_up());
        assert!(!day_of(&[(72, pulled(1000, 21, 21))]).kept_up());
        assert!(day_of(&[(72, pulled(0, 0, 0))]).kept_up());

        // A copy that starts with its founders' nodes off. Five nodes,
        // 720 pulls each; 30 of each node's were of a founder's node and
        // waited out their time, and 2 more timed out of a node that was
        // on. Of 3,600 pulls 160 timed out, 4.4%, and the day read as one
        // the machine didn't keep up with. Without the 150 the harness
        // made itself, 10 of 3,450 did, 0.3%.
        let off = |pulls, timed_out, timed_out_off| PulledSum {
            timed_out_off,
            ..pulled(pulls, timed_out, timed_out)
        };
        let founders_off: Vec<_> = (0..5).map(|_| (72, off(720, 32, 30))).collect();
        let day = day_of(&founders_off);
        assert_eq!(
            (day.pulls, day.timed_out, day.timed_out_off),
            (3600, 160, 150)
        );
        assert_eq!(day.timed_out_on(), 10);
        assert!(day.kept_up());
        let uncounted: Vec<_> = (0..5).map(|_| (72, pulled(720, 32, 32))).collect();
        assert!(!day_of(&uncounted).kept_up());
        // Nodes that are off excuse only their own pulls: with 16 more of
        // each node's timed out of nodes that were on, 90 of 3,450 is
        // 2.6%.
        let slow_too: Vec<_> = (0..5).map(|_| (72, off(720, 48, 30))).collect();
        assert!(!day_of(&slow_too).kept_up());
        // And they are left out of both sides: 21 of 1,000 with one of
        // them of a node off is 20 of 999, just over 2%.
        assert!(!day_of(&[(72, off(1000, 21, 1))]).kept_up());
        assert!(day_of(&[(72, off(1001, 21, 1))]).kept_up());
    }

    /// Philosophy's newcomers and Film's are counted apart: each one's
    /// days to her first voucher in her own community, and those no
    /// voucher names with how long they had been there.
    #[test]
    fn first_vouchers_are_each_communitys_own() {
        let nodes = [
            node("Alice", "Philosophy", Role::Founder, 0),
            node("Jimmy", "Philosophy", Role::Newcomer, 1),
            node("Sam", "Philosophy", Role::Newcomer, 2),
            node("Kim", "Film", Role::Member, 0),
            node("Gail", "Film", Role::Newcomer, 3),
            node("Faye", "Film", Role::Newcomer, 4),
            node("Ken", "Film", Role::Newcomer, 8),
            node("Lee", "", Role::Visitor, 0),
        ];
        let recs = [
            // Jimmy's second voucher is no first one.
            voucher(0, "alice", "jimmy", 5),
            voucher(1, "kim", "jimmy", 3),
            voucher(2, "kim", "gail", 10),
        ];
        let by = first_vouchers(&nodes, &recs, 10 * DAY_MS);
        assert_eq!(
            by.keys().map(String::as_str).collect::<Vec<_>>(),
            ["Film", "Philosophy"],
            "a visitor is in no community"
        );
        assert_eq!(
            by["Philosophy"],
            FirstVouchers {
                newcomers: 2,
                days: vec![2.0],
                never: vec![8.0],
            }
        );
        assert_eq!(
            by["Film"],
            FirstVouchers {
                newcomers: 3,
                days: vec![7.0],
                never: vec![2.0, 6.0],
            }
        );
    }

    /// A record's share over everyone it was for counts the nodes that
    /// said they had no room as not reached; the share the marks are
    /// judged on leaves them out.
    #[test]
    fn a_spread_gives_both_shares() {
        let mut spread = Spread::default();
        // Held by 3 of the 4 that could hold it; 4 more had no room.
        spread.add(&Sample {
            no_room: 4,
            could: 4,
            to_half: Some(3.0),
            to_most: None,
            reached: [Some(3), Some(4), None],
        });
        // Nobody could hold this one: it is in the second share alone.
        spread.add(&Sample {
            no_room: 2,
            could: 0,
            to_half: None,
            to_most: None,
            reached: [Some(0), None, None],
        });
        assert_eq!((spread.records, spread.no_room), (2, 6));
        assert_eq!(spread.judged, [1, 1, 0]);
        assert_eq!(spread.share, [0.75, 1.0, 0.0]);
        assert_eq!(spread.judged_all, [2, 1, 0]);
        assert_eq!(spread.share_all, [0.375, 0.5, 0.0]);
    }

    /// Credited work is met only when everything it is about was
    /// established. A run whose every credited day is unverified has
    /// something to judge and nothing established: inconclusive, where a
    /// run with no credited day at all isn't judged.
    #[test]
    fn credited_work_with_nothing_established_is_inconclusive() {
        let verdict = |credited: credited::Verified| {
            credit_tally(&credited)
                .mark("credited_work_verified", 4, Sort::Integrity, "", "")
                .met_only_if_whole()
                .verdict
        };
        let none = credited::Verified::default;
        assert_eq!(verdict(none()), Verdict::NotJudged);
        // Three days, all verified, and their rows compared.
        let whole = || credited::Verified {
            credits: 5,
            allowed_days: 3,
            verified_days: 3,
            table_rows: 3,
            ..none()
        };
        assert_eq!(verdict(whole()), Verdict::Met);
        // One of them unverified.
        let part = || credited::Verified {
            verified_days: 2,
            unverified_days: 1,
            ..whole()
        };
        assert_eq!(verdict(part()), Verdict::Inconclusive);
        // All of them, and no node's table there to compare.
        let nothing = || credited::Verified {
            verified_days: 0,
            unverified_days: 3,
            table_rows: 0,
            homes_absent: 3,
            ..whole()
        };
        assert_eq!(credit_tally(&nothing()).judged, 0);
        assert_eq!(verdict(nothing()), Verdict::Inconclusive);
        // A wrongly credited day fails it, whatever else isn't known.
        let wrong = credited::Wrong {
            cause: crate::standing::judge::Cause::NoMember,
            says: "Kim credited Bob a day for a declaration".into(),
        };
        assert_eq!(
            verdict(credited::Verified {
                wrong: vec![wrong],
                ..nothing()
            }),
            Verdict::Missed
        );
    }
}
