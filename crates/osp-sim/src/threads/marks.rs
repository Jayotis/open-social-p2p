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
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use osp_node::{
    DiscussionGone, GoneWhy,
    community::{CameAs, Logged, StandingEvent},
};
use osp_proto::community::{CommunityId, thread_id};
use serde::{Deserialize, Serialize};

use super::{
    DAY_MS, Did, HOUR_MS, MINUTE_MS, Meta, NodeInfo, ROUND_MS, Role,
    hostile::{A_DAY, Asked, FloodRec},
    seen::{DELETED, DayLine, HourLine, LIVE, MOVED, Rec, SHOWN, TEXT, ThreadSeen},
};
use crate::{
    hosting::{quantile, show},
    standing::{RunDay, check_stream, read_lines},
};

/// A reply offered must be held, or its reason logged, within this.
const TAKEN_WITHIN_MS: i64 = 2 * ROUND_MS;
/// A record waits for what it names for this long at most.
const WAITS_MS: i64 = 20 * MINUTE_MS;
/// A delivery mark's share.
const SHARE: f64 = 0.95;
/// A day on which more than this share of a node's rounds had a pull
/// that failed has its time marks read as inconclusive.
const FAILED_PULLS: f64 = 0.02;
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
    #[serde(skip)]
    pub report: String,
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

/// What the plan marks and this doesn't judge, with why.
const NOT_JUDGED: &[&str] = &[
    "Aim 2: agreement leaves out how a node says a reply's author stands (member, vouched, newcomer): that \
     answer rests on every voucher the node holds, which the lines don't list. Where two nodes with the same \
     evidence differ on it, it is counted above.",
    "Aim 5: that Ken's node asks for no reply dated before its horizon but as context. A node's asks don't say \
     which were for context.",
    "Aim 5: a page of an opened thread is at most 100 records and a request at most 60 seconds. The node \
     tests hold both; the harness's log has what each opening brought.",
    "Aim 6: that a witness's node had read its peers' lists to their end before it signed. A receipt doesn't \
     say, and the node test holds it; witnesses are judged here on who they are and when they signed.",
    "Aim 7: stage 4.6's marks for files and stage 5.6's for credited work, which their own worlds' judges \
     read (`osp-hosting`, `osp-standing`).",
    "Aim 8: that every request served for an opened thread came from a viewing endpoint. The serving node \
     logs no asker's endpoint, by design, so a run's files have nothing to read it from: the node tests hold it.",
    "Every world: the bytes a node receives for a reply, lists included. The record's signed bytes are \
     reported; what its lists cost on the wire is in the node's traffic counters, which these worlds don't \
     take yet.",
];

struct Run {
    dir: PathBuf,
    meta: Meta,
    nodes: Vec<NodeInfo>,
    did: Vec<Did>,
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
}

impl Run {
    fn load(dir: &Path) -> Result<Run> {
        let read = |name: &str| -> Result<Vec<u8>> {
            std::fs::read(dir.join(name)).with_context(|| dir.join(name).display().to_string())
        };
        let meta: Meta = serde_json::from_slice(&read("meta.json")?)?;
        let nodes: Vec<NodeInfo> = serde_json::from_slice(&read("nodes.json")?)?;
        let did: Vec<Did> = read_lines(&dir.join("harness.jsonl"))?;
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
        Ok(Run {
            dir: dir.to_path_buf(),
            meta,
            nodes,
            did,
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
        let n = &self.nodes[x];
        n.role != Role::Visitor
            && self.community.get(community) == Some(&n.community)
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

    /// The identity of each Writer who resigned, and when.
    fn resigned(&self) -> HashMap<&str, i64> {
        self.did
            .iter()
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
    /// When each node was first offered each record: asked for it, passed
    /// it by, or had it come.
    offered: Vec<HashMap<u32, i64>>,
    /// Why a node didn't take a record, the last time it said.
    reason: Vec<HashMap<u32, String>>,
    /// Replies offered: what became of each, by what the node logged.
    became: BTreeMap<String, u64>,
    /// People vouched for, as the issuers' nodes logged it: the first
    /// time each.
    vouched: HashMap<String, i64>,
    bad_lines: usize,
    /// World C: work noted and days credited, each judged for whether
    /// it's the flood's; and how many items of work came from Mallory's
    /// nodes (the honest records they pass on).
    flood_work: Tally,
    work_from_mallory: u64,
}

/// The reason a record wasn't stored, as the node's log names it.
fn why_not(came_as: &CameAs) -> Option<String> {
    Some(match came_as {
        CameAs::Stored { .. } | CameAs::Had | CameAs::Waiting => return None,
        CameAs::Dropped => "too many waiting".into(),
        CameAs::NoRoom { essential: true } => "no room (essential)".into(),
        CameAs::NoRoom { essential: false } => "no room".into(),
        CameAs::Unneeded => "not needed".into(),
        CameAs::NotHeld => "not held: past its author's day, or dated ahead".into(),
        CameAs::Refused(why) => format!("refused: {}", why.split(':').next().unwrap_or(why)),
    })
}

/// A reason the node gave when it passed a record by, in the report's
/// words.
fn passed_why(why: &str) -> String {
    match why {
        "waited_out" => "passed by: waited out its 20 minutes before".into(),
        "before_horizon" => "passed by: older than the node keeps".into(),
        "day_full" => "passed by: its author's day is full".into(),
        "no_room" => "passed by: no room".into(),
        "unheld" => "passed by: let go here before".into(),
        other => format!("passed by: {other}"),
    }
}

fn read_events(run: &Run, gone: &Gone, taken: &mut Tally, whole: &mut Tally) -> Result<Events> {
    let mut ev = Events::default();
    for x in 0..run.nodes.len() {
        let path = run.node_dir(x).join("events.jsonl");
        let mut arrived: HashMap<u32, i64> = HashMap::new();
        let mut offered: HashMap<u32, i64> = HashMap::new();
        let mut reason: HashMap<u32, String> = HashMap::new();
        if !path.exists() {
            whole.fail(|| format!("{} has no event log", run.name(x)));
            ev.arrived.push(arrived);
            ev.offered.push(offered);
            ev.reason.push(reason);
            continue;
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
        let mut asked: HashMap<String, (i64, Option<usize>)> = HashMap::new();
        let mut waiting: HashMap<String, i64> = HashMap::new();
        let file = File::open(&path).with_context(|| path.display().to_string())?;
        for line in BufReader::new(file).lines() {
            let Ok(Logged { event, .. }) = serde_json::from_str::<Logged>(&line?) else {
                ev.bad_lines += 1;
                continue;
            };
            match event {
                StandingEvent::Started { .. } => {
                    // A restart cut the round: what it asked for is asked
                    // for again by the next.
                    for (id, _) in asked.drain() {
                        if is_reply(&id, None) == Some(true) {
                            became("asked, and the node restarted");
                        }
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
                                arrived.entry(n).or_insert(at_ms);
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
                        (CameAs::Waiting, _) => {
                            if reply {
                                waiting.insert(id, at_ms);
                            }
                        }
                        (_, Some(why)) => {
                            if let Some(n) = n {
                                reason.insert(n, why.clone());
                            }
                            if reply {
                                became(&why);
                                taken.ok();
                            }
                        }
                        (_, None) => {}
                    }
                }
                StandingEvent::Woke {
                    id, came_as, at_ms, ..
                } => {
                    let id = id.to_string();
                    let reply = waiting.remove(&id).is_some();
                    let n = run.rec_n.get(&id).copied();
                    match why_not(&came_as) {
                        None => {
                            if let (Some(n), CameAs::Stored { .. }) = (n, &came_as) {
                                arrived.entry(n).or_insert(at_ms);
                            }
                            if reply {
                                became("taken, after waiting for what it names");
                                taken.ok();
                            }
                        }
                        Some(why) => {
                            if let Some(n) = n {
                                reason.insert(n, why.clone());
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
        for (id, at) in waiting {
            if at + WAITS_MS + TAKEN_WITHIN_MS < run.end_ms {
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
        ev.offered.push(offered);
        ev.reason.push(reason);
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
    /// Each hour a node called its community behind while what it held
    /// could give way for a small record, with what it held.
    behind: Vec<(usize, i64, String)>,
    /// Hours a node called its community behind with no room to give:
    /// its records other than others' replies left less than a small
    /// record's room of what the community may grow to.
    behind_full: u64,
    hours: u64,
    most_pending: u64,
}

fn read_hours(run: &Run) -> Result<Hours> {
    let mut h = Hours {
        lists: vec![BTreeMap::new(); run.nodes.len()],
        on: BTreeMap::new(),
        behind: Vec::new(),
        behind_full: 0,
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
                    let fixed = c.records_bytes.saturating_sub(c.discussion_bytes) + c.own_bytes;
                    if c.room_bytes > 0 && fixed + SMALL_RECORD > c.room_bytes {
                        h.behind_full += 1;
                    } else {
                        h.behind.push((
                            x,
                            line.at_ms,
                            format!(
                                "records {} B, of them discussion {} B, of that the owner's own {} B; room {} B",
                                c.records_bytes, c.discussion_bytes, c.own_bytes, c.room_bytes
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
    rows: Vec<(usize, DiscussionGone)>,
}

fn read_gone(run: &Run) -> Result<Gone> {
    let mut gone = Gone {
        reply: vec![HashMap::new(); run.nodes.len()],
        times: vec![HashMap::new(); run.nodes.len()],
        rows: Vec::new(),
    };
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
            }
            gone.rows.push((x, row));
        }
    }
    Ok(gone)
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
    /// The median node's share of rounds with a pull that failed.
    rounds_failed_share: f64,
    listed: u64,
    fetched: u64,
    stored: u64,
    passed_by: u64,
    failed: u64,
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
    /// Node-threads that say earlier replies aren't kept.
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
    moved: u64,
    /// Replies whose author two nodes with the same evidence described
    /// differently.
    standing_differs: u64,
}

fn read_days(run: &Run, gone: &Gone) -> Result<Days> {
    let mut d = Days::default();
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
    let taken_back: HashSet<u32> = run
        .did
        .iter()
        .filter_map(|did| match did {
            Did::TookBack { reply, .. } => run.rec_n.get(reply).copied(),
            _ => None,
        })
        .collect();
    let posts_gone: HashSet<&str> = run
        .did
        .iter()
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
    let mut now: Vec<HashMap<String, ThreadSeen>> = vec![HashMap::new(); run.nodes.len()];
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
        let mut rounds_failed = Vec::new();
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
            cost.listed += line.pulled.listed;
            cost.fetched += line.pulled.fetched;
            cost.stored += line.pulled.stored;
            cost.passed_by += line.pulled.passed_by;
            cost.failed += line.pulled.failed;
            if line.rounds > 0 {
                rounds_failed.push(line.pulled.failed as f64 / line.rounds as f64);
            }
            cost.db.push(line.db_bytes as f64);
            cost.home.push(line.home_bytes as f64);
            cost.events_bytes += line.event_bytes;
            cost.gone += line.gone;
            d.horizon_on += line.horizon_on;
            d.horizon_back += line.horizon_back;
            cost.pending = cost.pending.max(line.pending);
            let has_left = run.left.get(&x).is_some_and(|&at| at <= day_end);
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
                        day,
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
        }
        // A reply that went for room: the node says part of its thread
        // isn't kept.
        for (x, row) in &gone.rows {
            let for_room = !matches!(row.why, GoneWhy::Closed | GoneWhy::Tombstones);
            if row.kind != "reply" || !for_room || run.day_of(row.at_ms) != day {
                continue;
            }
            let post = row
                .id
                .as_ref()
                .and_then(|id| run.rec_by_id(id))
                .and_then(|r| r.thread.as_ref())
                .and_then(|t| run.post_of_thread.get(t));
            if let Some(t) = post.and_then(|p| now[*x].get(p)) {
                d.says_unkept.check(t.part_unkept, || {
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
                let mut a_day: HashMap<(&str, i64), u64> = HashMap::new();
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
            let could = (0..run.nodes.len())
                .filter(|&x| x == author || run.there(x, community, day_end, day_end))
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
            .filter(|t| t.part_unkept)
            .count() as u64;
        rounds_failed.sort_by(f64::total_cmp);
        cost.rounds_failed_share = quantile(&rounds_failed, 0.5).unwrap_or(0.0);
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

/// The marks one node's line for a thread is judged by on its own.
#[allow(clippy::too_many_arguments)]
fn judge_line(
    run: &Run,
    gone: &Gone,
    resigned: &HashMap<&str, i64>,
    d: &mut Days,
    x: usize,
    day: i64,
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
        d.stays_shown
            .check(t.state.as_deref() == Some("shown") || by_author, || {
                format!(
                    "{} on day {day}: thread {} went from shown to {:?} with no withdrawal or delete",
                    run.name(x),
                    Run::short(&t.post),
                    t.state
                )
            });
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
        d.confirmed_two.check(witnesses.len() >= 2, || {
            format!(
                "{} on day {day}: placement {} confirmed with {} eligible witnesses among the {} receipts it holds",
                run.name(x),
                Run::short(&p.placement),
                witnesses.len(),
                t.receipts.len()
            )
        });
    }
}

/// The marks a thread is judged by across the nodes that hold it.
fn agree(run: &Run, d: &mut Days, day: i64, post: &str, now: &[HashMap<String, ThreadSeen>]) {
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
    /// One of stage 4.6's records: world D's, and its control's notes.
    Note,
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
            Class::Note => "a note (stage 4.6's record)",
        }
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
    /// The same for stage 4.6's records: world D's and its control's.
    notes_by_bucket: [Spread; 4],
    marks: BTreeMap<Class, Tally>,
    delete_day: Tally,
    causes: Causes,
    /// Deletes of records from before a copy began: not judged.
    before_copy: u64,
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
            "fixture_note" => Class::Note,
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
        let (no_room, could): (Vec<usize>, Vec<usize>) = there.into_iter().partition(|&x| {
            run.held_at(ev, x, r).is_none()
                && ev.reason[x]
                    .get(&r.n)
                    .is_some_and(|w| w.contains("no room"))
        });
        let mut times: Vec<i64> = could
            .iter()
            .filter_map(|&x| run.held_at(ev, x, r))
            .map(|at| (at - made).max(0))
            .collect();
        times.sort_unstable();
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
        if !class.marked() || could.is_empty() {
            continue;
        }
        let tally = out.marks.entry(class).or_default();
        if made + HOUR_MS > run.end_ms || bad_days.contains(&run.day_of(made)) {
            tally.inconclusive += 1;
            continue;
        }
        let reached = times.partition_point(|&t| t <= HOUR_MS);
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
                        .filter(|&&x| {
                            run.held_at(ev, x, r)
                                .is_none_or(|at| at > made + 24 * HOUR_MS)
                        })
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
            if run.held_at(ev, x, r).is_some_and(|at| at <= deadline) {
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
    /// Placements with fewer than two eligible witnesses in the run.
    few_witnesses: Vec<String>,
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
        if witnesses.len() < 2 {
            out.few_witnesses.push(format!(
                "{} by {} at {}: {} eligible witnesses",
                Run::short(&p.id),
                run.name(author),
                run.when(made),
                witnesses.len()
            ));
            out.delivery.inconclusive += 1;
            continue;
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
                "placement {} by {} at {}: with two receipts on {} of {} nodes within 24 hours",
                Run::short(&p.id),
                run.name(author),
                run.when(made),
                within,
                could.len()
            )
        });
    }
    out
}

/// Words need standing, read from every reply's basis; and the days from
/// subscribing to the first voucher, with how many newcomers never got
/// one, of how many.
fn words(run: &Run) -> (Tally, Vec<f64>, usize, usize) {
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
    let mut first: HashMap<&str, i64> = HashMap::new();
    for v in run.recs.iter().filter(|r| r.kind == "membership_voucher") {
        if let Some(subject) = &v.subject {
            let at = first.entry(subject.as_str()).or_insert(v.published_ms);
            *at = (*at).min(v.published_ms);
        }
    }
    let newcomers: Vec<&NodeInfo> = run
        .nodes
        .iter()
        .filter(|n| n.role == Role::Newcomer)
        .collect();
    let mut days: Vec<f64> = newcomers
        .iter()
        .filter_map(|n| {
            Some((first.get(n.identity.as_str())? - n.joined_ms).max(0) as f64 / DAY_MS as f64)
        })
        .collect();
    days.sort_by(f64::total_cmp);
    let never = newcomers.len() - days.len();
    (tally, days, never, newcomers.len())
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
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Search every subscriber's home for the visitors: reads every byte
    /// of every home.
    pub search_homes: bool,
}

/// Judges the run under `dir`.
pub fn judge(dir: &Path, options: Options) -> Result<Judged> {
    let run = Run::load(dir)?;
    let mut taken = Tally::default();
    let mut whole = Tally::default();
    let gone = read_gone(&run)?;
    let mut ev = read_events(&run, &gone, &mut taken, &mut whole)?;
    let hours = read_hours(&run)?;
    let days = read_days(&run, &gone)?;
    let bad_days: BTreeSet<i64> = days
        .costs
        .iter()
        .filter(|c| c.rounds_failed_share > FAILED_PULLS)
        .map(|c| c.day)
        .collect();
    let mut round = get_round(&run, &ev, &hours, &bad_days);
    let placed = placed(&run, &ev, &days, &bad_days);
    let (words, voucher_days, never_vouched, newcomers) = words(&run);

    // What went, by the rows.
    let mut room = Tally::default();
    let mut closed_let_go = Tally::default();
    let mut gone_table: BTreeMap<(String, &str), (u64, u64)> = BTreeMap::new();
    for (x, row) in &gone.rows {
        let what = match (row.kind.as_str(), row.part.as_deref()) {
            ("reply", Some("members")) => "a member's reply".to_string(),
            ("reply", _) => "a newcomer's reply".to_string(),
            ("copy", _) => "copies of files".to_string(),
            ("tombstone", _) => "deleted marks".to_string(),
            (other, _) => other.to_string(),
        };
        let cell = gone_table.entry((what, why_word(row.why))).or_default();
        cell.0 += row.count.max(1);
        cell.1 += row.bytes;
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
        left_why,
        deletes_unplaced,
        confirmed_kept,
        placements_unheld,
        horizon_on,
        horizon_back,
        moved,
        standing_differs,
        ..
    } = days;
    let days_horizon = (horizon_on, horizon_back);
    let Placed {
        delivery: confirmed_in_time,
        few_witnesses,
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
            format!("{late} {before_copy} deletes of records from before a copy began aren't judged."),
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
        behind.mark(
            "never_behind",
            5,
            Sort::Integrity,
            "No node calls its community behind while what it holds could give way for a record.",
            format!(
                "Judged each hour for each node. Behind: the node passed ordinary records over for lack of room. Not counted: {} node-hours behind with no room to give, the records other than others' replies leaving under 1 KiB of the community's room. The owner's own posts' files aren't told apart from other copies: each miss is to be read.",
                behind_full
            ),
        ),
        says_unkept.mark(
            "says_part_unkept",
            5,
            Sort::Integrity,
            "A node that let a reply go for room says earlier replies of that thread aren't kept.",
            "",
        ),
        confirmed_two.mark(
            "confirmed_needs_two",
            6,
            Sort::Integrity,
            "No node comes to say a placement confirmed while it holds fewer than two receipts by eligible, independent witnesses.",
            format!(
                "Eligible: a founding member or one whose receipt names vouchers, signed from 10 minutes before the placement to 24 hours after. Independent: neither the author nor the sponsor, and two different people. Judged the day a node first says so: it goes on saying so after it lets receipts go, which happened at {confirmed_kept} node-days' ends here."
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
            "A placement with two eligible witnesses is confirmed on 95% of the nodes within 24 hours.",
            format!(
                "Not judged: placements of the last 24 hours, and {} with fewer than two eligible witnesses in the run.",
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
            "A post a node shows doesn't stop being shown but by its author's withdrawal or delete.",
            format!(
                "Judged while the node holds a placement of the post. A node that holds none any more, and still holds something of the thread, let the record go: {placements_unheld} times here, each to be read."
            ),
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
                "World C: judged on every item of work and every credited day in the subscribers' logs, and every voucher any node held. {} items of work were noted from Mallory's nodes: members' records they passed on, which wait for a worker they never name. Stage 5.6's own judge, which follows each credited day to its evidence, isn't run on these worlds.",
                ev.work_from_mallory
            ),
        ),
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
    count("deletes_unplaced".into(), deletes_unplaced);
    count("gone_rows".into(), gone.rows.len() as u64);
    count("behind_no_room_hours".into(), behind_full);
    count("confirmed_kept_without_two".into(), confirmed_kept);
    count("placements_no_longer_held".into(), placements_unheld);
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
    count("horizon_on".into(), days_horizon.0);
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
        voucher_days: &voucher_days,
        never_vouched,
        newcomers,
        costs: &costs,
        hours: &hours,
        bad_days: &bad_days,
        flood_days: &flood_days,
    }
    .write()?;
    Ok(Judged {
        marks,
        counts,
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
    voucher_days: &'a [f64],
    never_vouched: usize,
    newcomers: usize,
    costs: &'a [DayCost],
    hours: &'a Hours,
    bad_days: &'a BTreeSet<i64>,
    flood_days: &'a [FloodDay],
}

impl Report<'_> {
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
                "**The machine didn't keep up on days {:?}:** more than {:.0}% of a node's rounds had a pull that failed. The time marks leave those days' records out.",
                self.bad_days,
                100.0 * FAILED_PULLS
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
                "Placements with fewer than two eligible witnesses, which stay unconfirmed by the rule and aren't a miss:"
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
            "For each record, among the subscribers who were there when it was signed, its author's node aside and those that said they had no room for it left out. A delete is for the nodes that held what it deletes."
        )?;
        writeln!(o)?;
        let head = "Records | Minutes to half (median) | Minutes to 95% (median) | Share after 1 h | 6 h | 24 h | Reached nobody in 1 h | No room |";
        writeln!(o, "| | {head}")?;
        writeln!(o, "|---|---:|---:|---:|---:|---:|---:|---:|---:|")?;
        let line = |o: &mut String, name: &str, sp: &Spread| -> std::fmt::Result {
            let share = |w: usize| {
                if sp.judged[w] == 0 {
                    "–".to_string()
                } else {
                    format!("{:.1}%", 100.0 * sp.share[w] / sp.judged[w] as f64)
                }
            };
            writeln!(
                o,
                "| {name} | {} | {} | {} | {} | {} | {} | {} | {} |",
                sp.records,
                show(mid(&sp.to_half).0),
                show(mid(&sp.to_most).0),
                share(0),
                share(1),
                share(2),
                sp.nobody[0],
                sp.no_room,
            )
        };
        for (class, sp) in &round.by_class {
            line(&mut o, class.word(), sp)?;
        }
        writeln!(o)?;
        writeln!(
            o,
            "**Replies and reactions, by how many other nodes listed their author's node** when they were signed (the known problem of peer retention: a record leaves a node only when a node that lists it pulls):"
        )?;
        writeln!(o)?;
        writeln!(o, "| Author's node | {head}")?;
        writeln!(o, "|---|---:|---:|---:|---:|---:|---:|---:|---:|")?;
        for (b, sp) in round.by_bucket.iter().enumerate() {
            line(&mut o, BUCKETS[b], sp)?;
        }
        writeln!(o)?;
        if round.by_class.contains_key(&Class::Note) {
            writeln!(
                o,
                "**Notes, stage 4.6's records, by the same** (world D and its control: what the lists do to a record with no stage 6 in it):"
            )?;
            writeln!(o)?;
            writeln!(o, "| Author's node | {head}")?;
            writeln!(o, "|---|---:|---:|---:|---:|---:|---:|---:|---:|")?;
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
        let (m, p90, most) = mid(self.voucher_days);
        writeln!(
            o,
            "Of {} newcomers, {} got a voucher: {} days after subscribing at the median, {} at the 90th percentile, {} at the most. {} never did. The nodes' own logs show {} people vouched for.",
            self.newcomers,
            self.voucher_days.len(),
            show(m),
            show(p90),
            show(most),
            self.never_vouched,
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
            "A reply no node holds is counted, and isn't called lost here: replies taken back and those under a deleted post aren't among them."
        )?;
        writeln!(o)?;
        let run_days: Vec<RunDay> = read_lines(&run.dir.join("run.jsonl")).unwrap_or_default();
        writeln!(
            o,
            "| Day | Rounds a node | Mean round, ms | Longest, ms | Listed | Fetched | Stored | Passed by | Pulls failed | Left for room | Most waiting | Log, MiB | Wall, s | Processor, s | Memory, MiB |"
        )?;
        writeln!(
            o,
            "|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
        )?;
        for c in &shown {
            let rd = run_days.iter().find(|r| r.day == c.day);
            writeln!(
                o,
                "| {} | {} | {:.1} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                c.day,
                c.rounds / c.nodes.max(1) as u64,
                c.round_ms as f64 / c.rounds.max(1) as f64,
                c.round_ms_max,
                c.listed,
                c.fetched,
                c.stored,
                c.passed_by,
                c.failed,
                c.gone,
                c.pending,
                mib(c.events_bytes as f64),
                rd.map_or("–".into(), |r| format!("{:.0}", r.wall_secs)),
                rd.map_or("–".into(), |r| format!("{:.0}", r.cpu_secs)),
                rd.map_or("–".into(), |r| mib(r.peak_memory as f64)),
            )?;
        }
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

        writeln!(o, "## Not judged here")?;
        writeln!(o)?;
        for line in NOT_JUDGED {
            writeln!(o, "- {line}")?;
        }
        Ok(o)
    }
}
