//! What a run of the small world came to, read from its files alone
//! (`super`), and two runs side by side.
//!
//! What's judged is ADR 0047's acceptance for parts 4 and 5 of its
//! amendment of 2026-12-22, as far as a world can show it:
//!
//! - a case with another way in has 3 peers other than its first contact
//!   within 24 hours, and the pair's second node within two days of the
//!   round in which the first reaches its contact;
//! - a case with no other way in has its owner told within 3 hours;
//! - no node with 4 usable peers takes an anchor. **Taking an anchor and
//!   trying it are told apart:** a node takes one as a lead while it has
//!   fewer than 4, and the lead's tries follow in later rounds, up to 3 of
//!   them a day apart. A try that falls after the node has reached 4 is an
//!   attempt still outstanding, counted on its own, and not an anchor
//!   taken with 4;
//! - after a node's first sign that a member has left, it asks them for the
//!   founding record at most 3 more times that count;
//! - the founding record is noted as work once by each node that
//!   subscribed without holding it, for a contact it named, and by no
//!   other.
//!
//! A peer is *usable* here as the amendment counts it: reachable,
//! carrying the community, and with no pull left unanswered. It's read the
//! same way on a build without the amendment's parts.

use std::{collections::BTreeMap, fmt::Write as _, path::Path};

use anyhow::{Context, Result};
use osp_node::community::StandingEvent;
use osp_proto::community::CommunityId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{
    Case, Counted, Did, Meta, NodeDay, NodeInfo, Objective, Way,
    watch::{ANCHORS, CONTACTS, Log, PEERS, usable_row},
};
use crate::hosting::{DAY_MS, HOUR_MS, ROUND_MS};
use crate::standing::{RunDay, ScheduleLine, read_events, read_lines};

/// Usable peers at which a node has enough, and takes no anchor.
const ENOUGH: u32 = 4;
/// Peers other than its first contact a case is held to.
const OTHERS: usize = 3;
/// How long an owner with no other way in may wait to be told.
const TOLD_WITHIN_H: f64 = 3.0;
/// Rechecks of a peer that has left that count, at most.
const RECHECKS: u64 = 3;
/// How far after an anchor was taken its lead's row may say it was added:
/// a turn adds its anchors a millisecond apart.
const SAME_TURN_MS: i64 = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Met,
    Missed,
    /// It couldn't be judged, and why.
    Inconclusive(String),
    NotJudged,
}

impl Verdict {
    fn words(&self) -> String {
        match self {
            Verdict::Met => "met".into(),
            Verdict::Missed => "**missed**".into(),
            Verdict::Inconclusive(why) => format!("inconclusive: {why}"),
            Verdict::NotJudged => "–".into(),
        }
    }
}

/// What the owner was told at one moment, in hours from the case's start:
/// how many nodes, and how many tried. No `nodes`: the notice went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToldAt {
    pub h: f64,
    pub nodes: Option<u64>,
    pub tried: Option<u64>,
    pub words: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseResult {
    pub id: String,
    pub node: String,
    pub what: String,
    pub way: Way,
    /// When it began, in hours from day 0's start.
    pub from_h: f64,
    /// Its subscription was active at some reading after that, and at the
    /// run's end.
    pub subscribed: bool,
    pub active_at_end: bool,
    /// Hours from its start to its first usable peer other than its first
    /// contact, and to 3 of them.
    pub first_other_h: Option<f64>,
    pub three_others_h: Option<f64>,
    pub others_at_end: usize,
    pub objective: String,
    pub verdict: Verdict,
    /// Where the objective is counted from, in hours after the case's
    /// start, and the hours from there to 3 other peers.
    pub counted_from_h: Option<f64>,
    pub recovered_h: Option<f64>,
    /// Each change of what its owner was told, and the first, in hours
    /// from the case's start.
    pub told: Vec<ToldAt>,
    pub told_first_h: Option<f64>,
    /// How a new subscription's check went, as its owner read it.
    pub check: Option<String>,
    /// Hours to the first day a founding member's node credited it with
    /// work, and whose.
    pub credited_h: Option<f64>,
    pub credited_by: Option<String>,
    /// Anchors its node took: its owner's contacts, and nodes it worked
    /// with.
    pub anchors: (u32, u32),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnchorTry {
    /// Hours from day 0's start.
    pub at_h: f64,
    /// Usable peers as the round of the try began.
    pub usable: u32,
    pub outcome: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnchorTaken {
    pub node: String,
    pub peer: String,
    /// "contact" or "worked with".
    pub kind: String,
    pub at_h: f64,
    /// Usable peers, and leads not tried yet, as the round that took it
    /// began.
    pub usable: u32,
    pub untried: u32,
    pub tries: Vec<AnchorTry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AnchorsResult {
    /// The node's build keeps anchors.
    pub built: bool,
    pub taken: Vec<AnchorTaken>,
    /// What the nodes' own counters say they took: contacts and nodes
    /// worked with.
    pub counted: (u64, u64),
}

impl AnchorsResult {
    fn of_kind(&self, kind: &str) -> usize {
        self.taken.iter().filter(|a| a.kind == kind).count()
    }

    /// Anchors taken by a node that had 4 usable peers: the mark.
    pub fn taken_with_enough(&self) -> Vec<&AnchorTaken> {
        self.taken.iter().filter(|a| a.usable >= ENOUGH).collect()
    }

    /// Tries of an anchor taken with fewer than 4, made once the node had
    /// 4: attempts still outstanding, each with the anchor it's of.
    pub fn outstanding(&self) -> Vec<(&AnchorTaken, &AnchorTry)> {
        self.taken
            .iter()
            .filter(|a| a.usable < ENOUGH)
            .flat_map(|a| a.tries.iter().map(move |t| (a, t)))
            .filter(|(_, t)| t.usable >= ENOUGH)
            .collect()
    }

    fn tries(&self) -> usize {
        self.taken.iter().map(|a| a.tries.len()).sum()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LeaverResult {
    pub name: String,
    /// When they unsubscribed and, if they did, subscribed again: hours
    /// from day 0's start.
    pub left_h: f64,
    pub back_h: Option<f64>,
    /// Nodes that asked them for the founding record while they were gone,
    /// and how often in all.
    pub askers: usize,
    pub asks: u64,
    /// Of the asks: of a peer before the asker had any sign; rechecks of a
    /// peer noted as not carrying, counted and not; and tries of them as a
    /// lead.
    pub before_sign: u64,
    pub rechecks: u64,
    pub rechecks_uncounted: u64,
    pub lead_tries: u64,
    /// The most rechecks that counted by one node, and the most tries as a
    /// lead by one node in a UTC day.
    pub most_rechecks: u64,
    pub most_lead_tries_a_day: u64,
    /// The most asks by one node in a UTC day, and the asks of each day
    /// from the day they left.
    pub most_a_node_a_day: u64,
    pub by_day: Vec<u64>,
    /// Nodes that still had them on their list at the end.
    pub listed_at_end: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FoundingResult {
    /// Nodes that subscribed without holding the founding record and came
    /// to an active subscription; those of them that noted it as work
    /// once, for a contact they named.
    pub expected: usize,
    pub once: usize,
    /// Everything else, in words: a node that noted it twice, or for a
    /// node it didn't name, or that held it already.
    pub exceptions: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StayingResult {
    pub nodes: usize,
    /// The fewest usable peers any of them had from day 1 on, and whose.
    pub least_usable: u32,
    pub least_usable_node: String,
    /// Those whose owner was told anything from day 1 on, with the hour.
    pub told: Vec<(String, f64)>,
    /// Those whose owner was told anything in day 0, as the community
    /// formed: its founder's node begins with nobody to pull from.
    #[serde(default)]
    pub told_forming: Vec<(String, f64)>,
    pub anchors: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListsDay {
    pub day: i64,
    /// Nodes with an active subscription at the day's end.
    pub active: usize,
    /// Usable peers a node: the fewest and the median.
    pub usable_least: usize,
    pub usable_median: usize,
    /// Lists a node is on, as a usable peer: the fewest and the median,
    /// and the nodes on 5 or fewer, and on none.
    pub listed_least: usize,
    pub listed_median: usize,
    pub on_five_or_fewer: usize,
    pub on_none: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RunFacts {
    pub nodes: usize,
    pub wall_secs: u64,
    pub cpu_secs: f64,
    pub peak_memory: u64,
    pub homes_bytes: u64,
    pub logs_bytes: u64,
    pub readings: u64,
    pub slowest_round_ms: u64,
    pub event_lines: usize,
    pub event_lines_unread: usize,
    /// What the harness couldn't do, in words.
    pub not_done: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub commit: Option<String>,
    pub seed: u64,
    pub days: i64,
    /// The plan is the world's own, and not one shortened to try the
    /// harness.
    pub plan_as_written: bool,
    pub cases: Vec<CaseResult>,
    pub anchors: AnchorsResult,
    pub leavers: Vec<LeaverResult>,
    pub founding: FoundingResult,
    pub staying: StayingResult,
    pub lists: Vec<ListsDay>,
    pub run: RunFacts,
}

/// What one node's event log holds that the marks read.
#[derive(Debug, Default)]
struct Events {
    /// Each request for the founding record: when, and of whom.
    asks: Vec<(i64, String)>,
    /// Each time the founding record was noted as work: when, and for
    /// which endpoint.
    founding_work: Vec<(i64, String)>,
    /// Each day credited: when, to whom, and the day.
    credited: Vec<(i64, String, i64)>,
    lines: usize,
    unread: usize,
}

struct Run {
    meta: Meta,
    nodes: Vec<NodeInfo>,
    cases: Vec<Case>,
    did: Vec<Did>,
    logs: BTreeMap<String, Log>,
    events: BTreeMap<String, Events>,
    days: BTreeMap<String, Vec<NodeDay>>,
    run_days: Vec<RunDay>,
    schedule: Vec<ScheduleLine>,
    /// The end of the last day.
    end_ms: i64,
    /// The last moment a reading of the run can carry: the last day's
    /// last round begins as the day ends, and is read after it.
    last_ms: i64,
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    serde_json::from_str(&text).with_context(|| path.display().to_string())
}

fn hours(ms: i64) -> f64 {
    ms as f64 / HOUR_MS as f64
}

impl Run {
    fn read(dir: &Path) -> Result<Self> {
        let meta: Meta = read_json(&dir.join("meta.json"))?;
        let nodes: Vec<NodeInfo> = read_json(&dir.join("nodes.json"))?;
        let cases: Vec<Case> = read_json(&dir.join("cases.json"))?;
        let did: Vec<Did> = read_lines(&dir.join("harness.jsonl"))?;
        let (founding, signer) = did
            .iter()
            .find_map(|d| match d {
                Did::Founded { id, signer, .. } => {
                    let id: CommunityId = id.parse().ok()?;
                    Some((id.founding().to_string(), signer.clone()))
                }
                _ => None,
            })
            .context("the harness's log has no founding")?;
        let (mut logs, mut events, mut days) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        for n in &nodes {
            let at = dir.join("nodes").join(n.name.to_lowercase());
            let watch = at.join("watch.jsonl");
            let log = if watch.exists() {
                Log::read(&watch)?
            } else {
                Log::default()
            };
            logs.insert(n.name.clone(), log);
            let (logged, unread) = read_events(&at.join("events.jsonl"))?;
            let mut e = Events {
                lines: logged.len(),
                unread,
                ..Events::default()
            };
            for l in logged {
                match l.event {
                    StandingEvent::Asked {
                        peer, ids, at_ms, ..
                    } if ids.iter().any(|i| i.to_string() == founding) => {
                        e.asks.push((at_ms, peer.to_string()));
                    }
                    StandingEvent::WorkNoted {
                        endpoint,
                        authors,
                        at_ms,
                        ..
                    } if authors.iter().any(|a| a.to_string() == signer) => {
                        e.founding_work.push((at_ms, endpoint.to_string()));
                    }
                    StandingEvent::Credited {
                        subject,
                        day,
                        at_ms,
                        ..
                    } => e.credited.push((at_ms, subject.to_string(), day)),
                    _ => {}
                }
            }
            events.insert(n.name.clone(), e);
            days.insert(n.name.clone(), read_lines(&at.join("days.jsonl"))?);
        }
        let end_ms = meta.t0_ms + meta.days * DAY_MS;
        Ok(Self {
            meta,
            nodes,
            cases,
            did,
            logs,
            events,
            days,
            run_days: read_lines(&dir.join("run.jsonl"))?,
            schedule: read_lines(&dir.join("schedule.jsonl"))?,
            end_ms,
            last_ms: end_ms + ROUND_MS - 1,
        })
    }

    fn node(&self, name: &str) -> Option<&NodeInfo> {
        self.nodes.iter().find(|n| n.name == name)
    }

    fn media(&self, name: &str) -> Option<&str> {
        self.node(name).map(|n| n.media.as_str())
    }

    /// The node whose media endpoint is `media`, by name, or the start of
    /// the endpoint if it's none of the run's.
    fn name_of(&self, media: &str) -> String {
        self.nodes
            .iter()
            .find(|n| n.media == media)
            .map_or_else(|| media.chars().take(8).collect(), |n| n.name.clone())
    }

    fn log(&self, name: &str) -> Option<&Log> {
        self.logs.get(name)
    }

    /// Hours from day 0's start.
    fn at_h(&self, ms: i64) -> f64 {
        hours(ms - self.meta.t0_ms)
    }

    /// When the round after the one at `t` begins. The test clock runs on
    /// between rounds, so what a node did in a round carries a time a
    /// little after the round began, and the reading of what it left a
    /// time a little after that: a reading before this moment has what the
    /// round at `t` did, and one before `t` what it found.
    fn round_end(&self, t: i64) -> i64 {
        self.meta.t0_ms + ((t - self.meta.t0_ms).div_euclid(ROUND_MS) + 1) * ROUND_MS
    }

    /// The usable peers of `log`'s node once its round at `t` had ended,
    /// other than `but`.
    fn others(log: &Log, t: i64, but: Option<&str>) -> usize {
        log.usable_at(t)
            .into_iter()
            .filter(|p| Some(*p) != but)
            .count()
    }

    /// The first moment from `from` on at which `log`'s node had `n`
    /// usable peers other than `but`.
    fn has_others(log: &Log, from: i64, but: Option<&str>, n: usize) -> Option<i64> {
        log.peer_times()
            .into_iter()
            .filter(|t| *t >= from)
            .find(|t| Self::others(log, *t, but) >= n)
    }

    fn case(&self, c: &Case, anchors: &AnchorsResult) -> CaseResult {
        let empty = Log::default();
        let log = self.log(&c.node).unwrap_or(&empty);
        let first = c.first_contact.as_deref().and_then(|n| self.media(n));
        let active = |t: i64| log.state_at(t) == Some("active");
        let subscribed = log
            .states
            .iter()
            .any(|(at, s)| *at >= c.from_ms && s.as_deref() == Some("active"));
        let since = |t: Option<i64>| t.map(|t| hours(t - c.from_ms));
        let three = Self::has_others(log, c.from_ms, first, OTHERS);

        // What its owner was told: the notice, and before a subscription
        // there is one, what the check said of its contacts.
        let told: Vec<ToldAt> = log
            .told
            .iter()
            .filter(|(at, ..)| *at >= c.from_ms)
            .map(|(at, seen, words)| ToldAt {
                h: hours(at - c.from_ms),
                nodes: seen.as_ref().and_then(|s| s.get("nodes")?.as_u64()),
                tried: seen.as_ref().and_then(|s| s.get("tried")?.as_u64()),
                words: words.clone(),
            })
            .collect();
        let noticed = told.iter().find(|t| t.nodes.is_some()).map(|t| t.h);
        let (check, check_h) = self.check(log, c.from_ms);
        // A check that ended with a subscription told her nothing she has
        // to act on.
        let refused_h = if subscribed { None } else { check_h };
        let told_first_h = match (noticed, refused_h) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };

        let (objective, verdict, counted_from, recovered) = match &c.objective {
            Objective::Reported => ("Reported only".to_string(), Verdict::NotJudged, None, None),
            Objective::Told => {
                let verdict = match told_first_h {
                    Some(h) if h <= TOLD_WITHIN_H => Verdict::Met,
                    _ => Verdict::Missed,
                };
                (
                    "No other way in: its owner is told within 3 hours".to_string(),
                    verdict,
                    None,
                    None,
                )
            }
            Objective::Recover {
                hours: within,
                from,
            } => {
                let (words, start) = match from {
                    Counted::Subscribed => ("subscribing".to_string(), Ok(c.from_ms)),
                    Counted::ContactGiven => (
                        "the second contact being given".to_string(),
                        c.second_contact
                            .as_ref()
                            .map(|(_, at)| *at)
                            .ok_or("the second contact wasn't given".to_string()),
                    ),
                    Counted::PeerReached { node } => (
                        format!("the round in which {node}'s node reaches its contact"),
                        self.reached(node)
                            .ok_or(format!("{node}'s node never reached its contact")),
                    ),
                };
                let objective = format!("3 other peers within {within} hours of {words}");
                match start {
                    Err(why) => (objective, Verdict::Inconclusive(why), None, None),
                    Ok(start) => {
                        let at = Self::has_others(log, start, first, OTHERS);
                        let took = at.map(|t| hours(t - start));
                        let verdict = match took {
                            Some(h) if h <= *within as f64 => Verdict::Met,
                            Some(_) => Verdict::Missed,
                            None if hours(self.end_ms - start) < *within as f64 => {
                                Verdict::Inconclusive(format!(
                                    "the run ended {:.0} hours after",
                                    hours(self.end_ms - start)
                                ))
                            }
                            None => Verdict::Missed,
                        };
                        (objective, verdict, Some(hours(start - c.from_ms)), took)
                    }
                }
            }
        };

        // The first day a founding member's node credited it with work.
        let identity = self.node(&c.node).map(|n| n.identity.as_str());
        let credited = self
            .nodes
            .iter()
            .filter(|n| n.role.founding() && n.name != c.node)
            .filter_map(|n| {
                let at = self
                    .events
                    .get(&n.name)?
                    .credited
                    .iter()
                    .filter(|(at, subject, day)| {
                        *at >= c.from_ms
                            && Some(subject.as_str()) == identity
                            && *day >= c.from_ms / DAY_MS
                    })
                    .map(|(at, ..)| *at)
                    .min()?;
                Some((at, n.name.clone()))
            })
            .min();

        let took = |kind: &str| {
            anchors
                .taken
                .iter()
                .filter(|a| a.node == c.node && a.kind == kind)
                .count() as u32
        };
        CaseResult {
            id: c.id.clone(),
            node: c.node.clone(),
            what: c.what.clone(),
            way: c.way,
            from_h: self.at_h(c.from_ms),
            subscribed,
            active_at_end: active(self.last_ms),
            first_other_h: since(Self::has_others(log, c.from_ms, first, 1)),
            three_others_h: since(three),
            others_at_end: Self::others(log, self.last_ms, first),
            objective,
            verdict,
            counted_from_h: counted_from,
            recovered_h: recovered,
            told,
            told_first_h,
            check,
            credited_h: credited.as_ref().map(|(at, _)| hours(at - c.from_ms)),
            credited_by: credited.map(|(_, by)| by),
            anchors: (took("contact"), took("worked with")),
        }
    }

    /// How the check of a new subscription went from `from` on, as its
    /// owner read it, and the hours until it first said what a contact
    /// did.
    fn check(&self, log: &Log, from: i64) -> (Option<String>, Option<f64>) {
        let mut said = None;
        let mut last = None;
        for (at, check) in log.checks.iter().filter(|(at, _)| *at >= from) {
            let Some(check) = check else { continue };
            let contacts: Vec<String> = check
                .get("contacts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|c| {
                    let name = c
                        .get("endpoint")
                        .and_then(Value::as_str)
                        .map_or_else(String::new, |e| self.name_of(e));
                    let answer = c.get("answer").and_then(Value::as_str).unwrap_or("?");
                    format!("{name} {}", answer.replace('_', " "))
                })
                .collect();
            let answered = contacts.iter().any(|c| !c.ends_with("not asked"));
            if answered && said.is_none() {
                said = Some(hours(at - from));
            }
            let ended = check
                .get("ended")
                .and_then(Value::as_str)
                .map_or_else(|| "open".to_string(), |e| e.replace('_', " "));
            last = Some(format!("{}; {ended}", contacts.join(", ")));
        }
        (last, said)
    }

    /// When `node`'s node first pulled from the second contact its owner
    /// gave.
    fn reached(&self, node: &str) -> Option<i64> {
        let case = self
            .cases
            .iter()
            .find(|c| c.node == node && c.second_contact.is_some())?;
        let (contact, given) = case.second_contact.as_ref()?;
        let media = self.media(contact)?;
        let log = self.log(node)?;
        log.history(PEERS, media)
            .iter()
            .filter(|(at, _)| *at >= *given)
            .find(|(_, row)| row.as_ref().is_some_and(usable_row))
            .map(|(at, _)| *at)
    }

    /// Every anchor taken, with the tries of it that followed.
    fn anchors(&self) -> AnchorsResult {
        let mut out = AnchorsResult {
            built: self.meta.anchors_built,
            ..AnchorsResult::default()
        };
        let int = |row: &Map<String, Value>, col: &str| row.get(col).and_then(Value::as_i64);
        for n in &self.nodes {
            let Some(log) = self.log(&n.name) else {
                continue;
            };
            let asks = self.events.get(&n.name).map_or(&[][..], |e| &e.asks[..]);
            let peers: Vec<&str> = log.keys(ANCHORS).collect();
            for peer in peers {
                // Each time it was taken: `taken_ms` set to a new time.
                let mut taken = Vec::new();
                let mut last = None;
                for (_, row) in log.history(ANCHORS, peer) {
                    let at = row.as_ref().and_then(|r| int(r, "taken_ms"));
                    if at.is_some() && at != last {
                        taken.extend(at);
                    }
                    last = at;
                }
                for (i, &t) in taken.iter().enumerate() {
                    let until = taken.get(i + 1).copied().unwrap_or(i64::MAX);
                    let before = log.counts_before(t);
                    let kind = if log.row_before(CONTACTS, peer, self.round_end(t)).is_some() {
                        "contact"
                    } else {
                        "worked with"
                    };
                    let mut tries = Vec::new();
                    for (at, _) in asks
                        .iter()
                        .filter(|(at, of)| of == peer && *at >= t && *at < until)
                    {
                        // A try is of the lead this turn made: on the list
                        // since the turn and not yet a peer, or taken and
                        // tried in one round.
                        let lead = match log.row_before(PEERS, peer, *at) {
                            Some(row) => {
                                row.get("kind").and_then(Value::as_str) == Some("potential")
                                    && int(row, "added_ms")
                                        .is_some_and(|a| (t..t + SAME_TURN_MS).contains(&a))
                            }
                            None => self.round_end(*at) == self.round_end(t),
                        };
                        if !lead {
                            break;
                        }
                        let read = self.round_end(*at);
                        let after = log.row_before(PEERS, peer, read);
                        let outcome = match after {
                            Some(row)
                                if row.get("kind").and_then(Value::as_str) == Some("reachable") =>
                            {
                                "served"
                            }
                            Some(row) => {
                                let busy = |r: &Map<String, Value>| int(r, "busy_tries");
                                let was = log.row_before(PEERS, peer, *at).and_then(busy);
                                if busy(row) > was.or(Some(0)) {
                                    "busy"
                                } else {
                                    "no answer"
                                }
                            }
                            None => {
                                let left = log
                                    .row_before(ANCHORS, peer, read)
                                    .and_then(|r| int(r, "left_ms"));
                                if left.is_some_and(|l| (*at..read).contains(&l)) {
                                    "doesn't carry it"
                                } else {
                                    "no answer, off the list"
                                }
                            }
                        };
                        tries.push(AnchorTry {
                            at_h: self.at_h(*at),
                            usable: log.counts_before(*at).usable,
                            outcome: outcome.into(),
                        });
                        if after.is_none() || outcome == "served" {
                            break;
                        }
                    }
                    out.taken.push(AnchorTaken {
                        node: n.name.clone(),
                        peer: self.name_of(peer),
                        kind: kind.into(),
                        at_h: self.at_h(t),
                        usable: before.usable,
                        untried: before.untried,
                        tries,
                    });
                }
            }
            // The node's own count of what it took.
            if let Some(a) = self
                .days
                .get(&n.name)
                .and_then(|d| d.last())
                .and_then(|d| d.diag.get("anchors"))
            {
                let n = |col: &str| a.get(col).and_then(Value::as_u64).unwrap_or(0);
                out.counted.0 += n("contacts");
                out.counted.1 += n("partners");
            }
        }
        out.taken
            .sort_by(|a, b| a.at_h.total_cmp(&b.at_h).then_with(|| a.node.cmp(&b.node)));
        out
    }

    /// The asks of each member who left, while they were gone.
    fn leavers(&self) -> Vec<LeaverResult> {
        let mut out = Vec::new();
        let int = |row: &Map<String, Value>, col: &str| row.get(col).and_then(Value::as_i64);
        for d in &self.did {
            let Did::Left { node, at_ms } = d else {
                continue;
            };
            let Some(media) = self.media(node) else {
                continue;
            };
            let back = self.did.iter().find_map(|d| match d {
                Did::Subscribed {
                    node: n, at_ms: at, ..
                } if n == node && at > at_ms => Some(*at),
                _ => None,
            });
            let until = back.unwrap_or(self.end_ms);
            let first_day = at_ms / DAY_MS;
            let mut r = LeaverResult {
                name: node.clone(),
                left_h: self.at_h(*at_ms),
                back_h: back.map(|t| self.at_h(t)),
                by_day: vec![0; ((until - 1) / DAY_MS - first_day + 1).max(0) as usize],
                ..LeaverResult::default()
            };
            for n in self.nodes.iter().filter(|n| &n.name != node) {
                let (Some(log), Some(events)) = (self.log(&n.name), self.events.get(&n.name))
                else {
                    continue;
                };
                let (mut rechecks, mut asked) = (0, false);
                let mut node_days: BTreeMap<i64, (u64, u64)> = BTreeMap::new();
                for (at, _) in events
                    .asks
                    .iter()
                    .filter(|(at, of)| of == media && at > at_ms && *at < until)
                {
                    asked = true;
                    r.asks += 1;
                    let day = at / DAY_MS;
                    if let Some(n) = r.by_day.get_mut((day - first_day) as usize) {
                        *n += 1;
                    }
                    let of_day = node_days.entry(day).or_default();
                    of_day.0 += 1;
                    let before = log.row_before(PEERS, media, *at);
                    let peer = before.is_some_and(|r| {
                        r.get("kind").and_then(Value::as_str) == Some("reachable")
                    });
                    let noted = before.is_some_and(|r| int(r, "recheck_ms").is_some());
                    if !peer {
                        r.lead_tries += 1;
                        of_day.1 += 1;
                    } else if !noted {
                        r.before_sign += 1;
                    } else {
                        // A recheck counts when the count beside the peer
                        // grew, or it left the list for it.
                        let after = log.row_before(PEERS, media, self.round_end(*at));
                        let counted = match (before, after) {
                            (_, None) => true,
                            (Some(b), Some(a)) => {
                                int(a, "rechecks").unwrap_or(0) > int(b, "rechecks").unwrap_or(0)
                            }
                            (None, Some(_)) => false,
                        };
                        if counted {
                            rechecks += 1;
                            r.rechecks += 1;
                        } else {
                            r.rechecks_uncounted += 1;
                        }
                    }
                }
                r.askers += usize::from(asked);
                r.most_rechecks = r.most_rechecks.max(rechecks);
                for (all, leads) in node_days.values() {
                    r.most_a_node_a_day = r.most_a_node_a_day.max(*all);
                    r.most_lead_tries_a_day = r.most_lead_tries_a_day.max(*leads);
                }
                let last = back.map_or(self.last_ms, |at| at - 1);
                if log.row_at(PEERS, media, last).is_some() {
                    r.listed_at_end += 1;
                }
            }
            out.push(r);
        }
        out
    }

    /// Whether the founding record was noted as work once by each node
    /// that subscribed without holding it, for a contact it named, and by
    /// no other node.
    fn founding(&self) -> FoundingResult {
        let mut r = FoundingResult::default();
        for n in &self.nodes {
            let noted = self
                .events
                .get(&n.name)
                .map_or(&[][..], |e| &e.founding_work[..]);
            let from: Vec<String> = noted.iter().map(|(_, e)| self.name_of(e)).collect();
            // Its subscriptions that began without the record.
            let named: Vec<&Vec<String>> = self
                .did
                .iter()
                .filter_map(|d| match d {
                    Did::Subscribed {
                        node,
                        contacts,
                        held_founding: false,
                        ..
                    } if node == &n.name => Some(contacts),
                    _ => None,
                })
                .collect();
            let active = self.log(&n.name).is_some_and(|log| {
                log.states
                    .iter()
                    .any(|(_, s)| s.as_deref() == Some("active"))
            });
            let expected = !named.is_empty() && active;
            r.expected += usize::from(expected);
            match (expected, from.as_slice()) {
                (true, [one]) if named.iter().any(|c| c.contains(one)) => r.once += 1,
                (true, []) => r.exceptions.push(format!(
                    "{} subscribed without it and noted nothing",
                    n.name
                )),
                (true, [one]) => r.exceptions.push(format!(
                    "{} noted it for {one}, which it didn't name",
                    n.name
                )),
                (false, []) => {}
                (true, many) => r.exceptions.push(format!(
                    "{} noted it {} times: for {}",
                    n.name,
                    many.len(),
                    many.join(", ")
                )),
                (false, some) => r.exceptions.push(format!(
                    "{} held it or never subscribed, and noted it for {}",
                    n.name,
                    some.join(", ")
                )),
            }
        }
        r
    }

    fn staying(&self, anchors: &AnchorsResult) -> StayingResult {
        let mut r = StayingResult {
            least_usable: u32::MAX,
            ..StayingResult::default()
        };
        let from = self.meta.t0_ms + DAY_MS;
        for n in self.nodes.iter().filter(|n| n.role == super::Role::Staying) {
            r.nodes += 1;
            let Some(log) = self.log(&n.name) else {
                continue;
            };
            let least = std::iter::once(log.counts_before(from + 1).usable)
                .chain(
                    log.counts
                        .iter()
                        .filter(|(at, _)| *at > from)
                        .map(|(_, c)| c.usable),
                )
                .min()
                .unwrap_or(0);
            if least < r.least_usable {
                r.least_usable = least;
                r.least_usable_node = n.name.clone();
            }
            let told = |later: bool| {
                log.told
                    .iter()
                    .find(|(at, seen, _)| seen.is_some() && (*at > from) == later)
                    .map(|(at, ..)| (n.name.clone(), self.at_h(*at)))
            };
            r.told.extend(told(true));
            r.told_forming.extend(told(false));
            r.anchors += anchors.taken.iter().filter(|a| a.node == n.name).count();
        }
        if r.least_usable == u32::MAX {
            r.least_usable = 0;
        }
        r
    }

    /// Who is on whose list at each day's end.
    fn lists(&self) -> Vec<ListsDay> {
        let mut out = Vec::new();
        for day in 0..self.meta.days {
            // As the next day's first round begins: the day's last round
            // is read a moment after the day ends.
            let t = self.meta.t0_ms + (day + 1) * DAY_MS + ROUND_MS - 1;
            let active: Vec<&NodeInfo> = self
                .nodes
                .iter()
                .filter(|n| {
                    self.log(&n.name)
                        .is_some_and(|l| l.state_at(t) == Some("active"))
                })
                .collect();
            let mut usable = Vec::new();
            let mut listed: BTreeMap<&str, usize> =
                active.iter().map(|n| (n.media.as_str(), 0)).collect();
            for n in &active {
                let peers = self
                    .log(&n.name)
                    .map(|l| l.usable_at(t))
                    .unwrap_or_default();
                usable.push(peers.len());
                for p in peers {
                    if let Some(on) = listed.get_mut(p) {
                        *on += 1;
                    }
                }
            }
            usable.sort_unstable();
            let mut on: Vec<usize> = listed.values().copied().collect();
            on.sort_unstable();
            let median = |v: &[usize]| v.get(v.len() / 2).copied().unwrap_or(0);
            out.push(ListsDay {
                day,
                active: active.len(),
                usable_least: usable.first().copied().unwrap_or(0),
                usable_median: median(&usable),
                listed_least: on.first().copied().unwrap_or(0),
                listed_median: median(&on),
                on_five_or_fewer: on.iter().filter(|&&n| n <= 5).count(),
                on_none: listed
                    .iter()
                    .filter(|(_, n)| **n == 0)
                    .map(|(m, _)| self.name_of(m))
                    .collect(),
            });
        }
        out
    }

    fn facts(&self) -> RunFacts {
        RunFacts {
            nodes: self.nodes.len(),
            wall_secs: self.meta.wall_secs,
            cpu_secs: self.run_days.iter().map(|d| d.cpu_secs).sum(),
            peak_memory: self
                .run_days
                .iter()
                .map(|d| d.peak_memory)
                .max()
                .unwrap_or(0),
            homes_bytes: self.meta.homes_bytes,
            logs_bytes: self.meta.logs_bytes,
            readings: self.meta.readings,
            slowest_round_ms: self.schedule.iter().map(|s| s.took_us).max().unwrap_or(0) / 1000,
            event_lines: self.events.values().map(|e| e.lines).sum(),
            event_lines_unread: self.events.values().map(|e| e.unread).sum(),
            not_done: self
                .did
                .iter()
                .filter_map(|d| match d {
                    Did::NotDone {
                        what, node, why, ..
                    } => Some(format!("{node} couldn't {what}: {why}")),
                    _ => None,
                })
                .collect(),
        }
    }

    fn summary(&self) -> Summary {
        let anchors = self.anchors();
        Summary {
            commit: self.meta.commit.clone(),
            seed: self.meta.seed,
            days: self.meta.days,
            plan_as_written: self.meta.plan == super::world::Plan::default()
                && self.meta.days == 10,
            cases: self.cases.iter().map(|c| self.case(c, &anchors)).collect(),
            leavers: self.leavers(),
            founding: self.founding(),
            staying: self.staying(&anchors),
            lists: self.lists(),
            run: self.facts(),
            anchors,
        }
    }
}

fn h(v: Option<f64>) -> String {
    v.map_or_else(|| "–".into(), |v| format!("{v:.1} h"))
}

/// A wall time, in seconds under two minutes and in minutes over.
fn wall(secs: f64) -> String {
    if secs < 120.0 {
        format!("{secs:.0} seconds")
    } else {
        format!("{:.0} minutes", secs / 60.0)
    }
}

/// Owners told, each with the hour of the run.
fn told_at(told: &[(String, f64)]) -> String {
    told.iter()
        .map(|(n, at)| format!("{n} at hour {at:.1}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn mb(bytes: u64) -> String {
    format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
}

fn build(s: &Summary) -> String {
    s.commit
        .clone()
        .unwrap_or_else(|| "a build not named".into())
}

/// What its owner was told, in a few words: when first, and what last.
fn told_words(c: &CaseResult) -> String {
    let Some(first) = c.told_first_h else {
        return "nothing".into();
    };
    let last = c.told.iter().rev().find(|t| t.nodes.is_some());
    let gone = c.told.last().is_some_and(|t| t.nodes.is_none());
    match last {
        Some(t) => format!(
            "after {first:.1} h; last: {} to pull from, {} tried{}",
            match t.nodes {
                Some(1) => "1 node".to_string(),
                Some(n) => format!("{n} nodes"),
                None => "–".into(),
            },
            t.tried.unwrap_or(0),
            if gone { "; then nothing" } else { "" }
        ),
        None => format!(
            "after {first:.1} h, by the check: {}",
            c.check.clone().unwrap_or_default()
        ),
    }
}

/// The run's report, from its summary.
fn render(s: &Summary) -> String {
    let mut o = String::new();
    let w = &mut o;
    let _ = writeln!(w, "# The small world of parts 4 and 5: {}\n", build(s));
    let _ = writeln!(
        w,
        "{} nodes for {} days of test clock, seed {}, a round each 3 minutes. Every node stayed \
         online from the moment it started; members who went did so by unsubscribing. {}\n",
        s.run.nodes,
        s.days,
        s.seed,
        if s.anchors.built {
            "The nodes of this build keep anchors: contacts that last, and the nodes they worked \
             with (ADR 0047, amended 2026-12-22, parts 4 and 5)."
        } else {
            "The nodes of this build keep no anchors: it is the build from before parts 4 and 5 \
             of ADR 0047's amendment of 2026-12-22."
        }
    );
    if !s.plan_as_written {
        let _ = writeln!(
            w,
            "**This run isn't the world as written:** its plan or its days were changed to try \
             the harness. Nothing here is a result.\n"
        );
    }
    let _ = writeln!(
        w,
        "A peer is counted as usable when it's reachable, carries the community, and has no \
         pull left unanswered. Times are hours from the moment the case began unless a column \
         says otherwise.\n"
    );

    let _ = writeln!(w, "## What each case came to\n");
    let _ = writeln!(
        w,
        "| Case | Node | What it was given | Subscribed | First other peer | 3 other peers | \
         Others at the end | First credited by a member's node |"
    );
    let _ = writeln!(w, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    for c in &s.cases {
        let _ = writeln!(
            w,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            c.id,
            c.node,
            c.what,
            match (c.subscribed, c.active_at_end) {
                (true, true) => "yes",
                (true, false) => "yes, not at the end",
                (false, _) => "no",
            },
            h(c.first_other_h),
            h(c.three_others_h),
            c.others_at_end,
            match (&c.credited_h, &c.credited_by) {
                (Some(at), Some(by)) => format!("{at:.1} h ({by}'s)"),
                _ => "–".into(),
            }
        );
    }

    let _ = writeln!(w, "\n## What each case is held to\n");
    let _ = writeln!(
        w,
        "| Case | Node | Held to | Counted from | Took | Result | What its owner was told | \
         Anchors its node took |"
    );
    let _ = writeln!(w, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    for c in &s.cases {
        let _ = writeln!(
            w,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            c.id,
            c.node,
            c.objective,
            c.counted_from_h
                .map_or_else(|| "its start".into(), |v| format!("{v:.1} h in")),
            match c.verdict {
                Verdict::NotJudged => "–".to_string(),
                _ if c.recovered_h.is_some() => h(c.recovered_h),
                _ if c.counted_from_h.is_some() => "not in the run".into(),
                Verdict::Inconclusive(_) => "–".to_string(),
                _ => h(c.told_first_h),
            },
            c.verdict.words(),
            told_words(c),
            match c.anchors {
                (0, 0) => "none".to_string(),
                (contacts, worked) => format!("{contacts} contacts, {worked} worked with"),
            }
        );
    }
    let _ = writeln!(
        w,
        "\nThe pair's second node (case 3b) is held to two days from the round in which the \
         first reaches its contact, as accepted on 2026-12-23. A return nobody announces can \
         take it a few hours longer; this world has none, since its nodes stay online.\n"
    );

    let a = &s.anchors;
    let _ = writeln!(w, "## Anchors: taken, and tried\n");
    if !a.built {
        let _ = writeln!(w, "This build keeps none, and none was taken.\n");
    } else {
        let with_enough = a.taken_with_enough();
        let outstanding = a.outstanding();
        let _ = writeln!(
            w,
            "- **Taken:** {} in all, {} of them the owner's contacts and {} nodes worked with. \
             The nodes' own counters say {} and {}.",
            a.taken.len(),
            a.of_kind("contact"),
            a.of_kind("worked with"),
            a.counted.0,
            a.counted.1
        );
        let _ = writeln!(
            w,
            "- **Taken by a node that had 4 usable peers: {}.** {}",
            with_enough.len(),
            if with_enough.is_empty() {
                "The mark is met.".to_string()
            } else {
                "**The mark is missed.**".to_string()
            }
        );
        let _ = writeln!(
            w,
            "- **Tried:** {} tries of them in all. **{} fell after the node had reached 4:** \
             attempts still outstanding of an anchor taken with fewer, and not anchors taken \
             with 4.\n",
            a.tries(),
            outstanding.len()
        );
        let _ = writeln!(
            w,
            "| Node | Anchor | Kind | Taken at (hour of the run) | Usable then | Tries: hour, \
             usable then, outcome |"
        );
        let _ = writeln!(w, "| --- | --- | --- | --- | --- | --- |");
        for t in &a.taken {
            let tries: Vec<String> = t
                .tries
                .iter()
                .map(|y| {
                    format!(
                        "{:.1}, {}{}, {}",
                        y.at_h,
                        y.usable,
                        if y.usable >= ENOUGH && t.usable < ENOUGH {
                            " (outstanding)"
                        } else {
                            ""
                        },
                        y.outcome
                    )
                })
                .collect();
            let _ = writeln!(
                w,
                "| {} | {} | {} | {:.1} | {} | {} |",
                t.node,
                t.peer,
                t.kind,
                t.at_h,
                t.usable,
                if tries.is_empty() {
                    "not tried in the run".to_string()
                } else {
                    tries.join("; ")
                }
            );
        }
        let _ = writeln!(w);
    }

    let _ = writeln!(w, "## Members who left: who went on asking them\n");
    let _ = writeln!(
        w,
        "Each request for the founding record made of a member's node while they were \
         unsubscribed, from the asking nodes' own logs.\n"
    );
    let _ = writeln!(
        w,
        "| Who | Left (hour) | Back (hour) | Nodes that asked | Asks | Before the asker's first \
         sign | Rechecks that counted | Rechecks that didn't | Tries as a lead | Most counted \
         rechecks by one node | Most asks by one node in a day | Asks each day | On lists at \
         the end |"
    );
    let _ = writeln!(
        w,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for l in &s.leavers {
        let _ = writeln!(
            w,
            "| {} | {:.0} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            l.name,
            l.left_h,
            l.back_h.map_or_else(|| "–".into(), |b| format!("{b:.0}")),
            l.askers,
            l.asks,
            l.before_sign,
            l.rechecks,
            l.rechecks_uncounted,
            l.lead_tries,
            l.most_rechecks,
            l.most_a_node_a_day,
            l.by_day
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(" "),
            l.listed_at_end
        );
    }
    let most = s.leavers.iter().map(|l| l.most_rechecks).max().unwrap_or(0);
    let _ = writeln!(
        w,
        "\n**At most 3 rechecks that count, after a node's first sign: {}.** The most by any \
         node was {most}. The rechecks come 1, 3 and 7 days after the sign, so a run of {} days \
         sees the third only of a member who left in its first days.\n",
        if most <= RECHECKS {
            "met"
        } else {
            "**missed**"
        },
        s.days
    );

    let f = &s.founding;
    let _ = writeln!(w, "## The founding record as work\n");
    let _ = writeln!(
        w,
        "{} nodes subscribed without holding it and came to an active subscription. {} of them \
         noted it as work once, for a contact they named. {}\n",
        f.expected,
        f.once,
        if f.exceptions.is_empty() {
            "No other node noted it: no daily check, recheck or try of an anchor did. The mark \
             is met."
                .to_string()
        } else {
            format!("**Otherwise:** {}.", f.exceptions.join("; "))
        }
    );

    let st = &s.staying;
    let _ = writeln!(w, "## The members who stay\n");
    let _ = writeln!(
        w,
        "{} nodes. From day 1 on, the fewest usable peers any of them had was {} ({}'s). They \
         took {} anchors. {}{}\n",
        st.nodes,
        st.least_usable,
        st.least_usable_node,
        st.anchors,
        if st.told.is_empty() {
            "None of their owners was told anything from then on.".to_string()
        } else {
            format!("Owners told something from then on: {}.", told_at(&st.told))
        },
        if st.told_forming.is_empty() {
            String::new()
        } else {
            format!(
                " In day 0, as the community formed: {}.",
                told_at(&st.told_forming)
            )
        }
    );

    let _ = writeln!(w, "## Who is on whose list, at each day's end\n");
    let _ = writeln!(
        w,
        "| Day | Active subscriptions | Usable peers a node: fewest, median | Lists a node is \
         on: fewest, median | On 5 lists or fewer | On none |"
    );
    let _ = writeln!(w, "| --- | --- | --- | --- | --- | --- |");
    for d in &s.lists {
        let _ = writeln!(
            w,
            "| {} | {} | {}, {} | {}, {} | {} | {} |",
            d.day,
            d.active,
            d.usable_least,
            d.usable_median,
            d.listed_least,
            d.listed_median,
            d.on_five_or_fewer,
            if d.on_none.is_empty() {
                "–".to_string()
            } else {
                d.on_none.join(", ")
            }
        );
    }

    let r = &s.run;
    let _ = writeln!(w, "\n## The run\n");
    let _ = writeln!(
        w,
        "- {} of wall time, {} of processor time, at most {} of memory.",
        wall(r.wall_secs as f64),
        wall(r.cpu_secs),
        mb(r.peak_memory)
    );
    let _ = writeln!(
        w,
        "- {} on disk: {} of nodes' homes and {} of logs. {} readings of the nodes' lists, {} \
         lines of their event logs{}.",
        mb(r.homes_bytes + r.logs_bytes),
        mb(r.homes_bytes),
        mb(r.logs_bytes),
        r.readings,
        r.event_lines,
        if r.event_lines_unread == 0 {
            String::new()
        } else {
            format!(", **{} of them unreadable**", r.event_lines_unread)
        }
    );
    let _ = writeln!(w, "- The slowest round took {} ms.", r.slowest_round_ms);
    if r.not_done.is_empty() {
        let _ = writeln!(w, "- The harness did everything its plan had.");
    } else {
        let _ = writeln!(w, "- **The harness couldn't do everything its plan had:**");
        for n in &r.not_done {
            let _ = writeln!(w, "  - {n}");
        }
    }
    o
}

/// The summary and the report of the run under `dir`, from its files.
pub fn report(dir: &Path) -> Result<(Summary, String)> {
    let summary = Run::read(dir)?.summary();
    let report = render(&summary);
    Ok((summary, report))
}

/// Two runs of the same world side by side: `before` on the build without
/// the change, `after` with it.
pub fn compare(before: &Path, after: &Path) -> Result<String> {
    let (b, _) = report(before)?;
    let (a, _) = report(after)?;
    let mut o = String::new();
    let w = &mut o;
    let _ = writeln!(w, "# The small world of parts 4 and 5, before and after\n");
    let _ = writeln!(
        w,
        "**Before:** {}. **After:** {}. The same world on both: {} nodes for {} days, seed {}.{}\n",
        build(&b),
        build(&a),
        a.run.nodes,
        a.days,
        a.seed,
        if (b.seed, b.days, b.run.nodes) == (a.seed, a.days, a.run.nodes) {
            ""
        } else {
            " **The two runs differ in seed, days or nodes, and aren't a pair.**"
        }
    );
    if !(a.plan_as_written && b.plan_as_written) {
        let _ = writeln!(
            w,
            "**Not the world as written:** a plan or the days were changed to try the harness. \
             Nothing here is a result.\n"
        );
    }
    let _ = writeln!(
        w,
        "Times to 3 other peers are counted from where the case is held to count them, and \
         from its start where it's held to none.\n"
    );
    let _ = writeln!(
        w,
        "| Case | Node | Held to | Before: 3 other peers | After: 3 other peers | Before: \
         result | After: result | Before: owner told | After: owner told |"
    );
    let _ = writeln!(w, "| --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    for c in &a.cases {
        let was = b.cases.iter().find(|x| x.id == c.id && x.node == c.node);
        let took = |c: &CaseResult| match c.recovered_h {
            Some(_) => h(c.recovered_h),
            None => h(c.three_others_h),
        };
        let _ = writeln!(
            w,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            c.id,
            c.node,
            c.objective,
            was.map_or_else(|| "–".into(), took),
            took(c),
            was.map_or_else(|| "–".into(), |x| x.verdict.words()),
            c.verdict.words(),
            was.map_or_else(|| "–".into(), told_words),
            told_words(c),
        );
    }
    let _ = writeln!(w, "\n| | Before | After |");
    let _ = writeln!(w, "| --- | --- | --- |");
    let mut row = |name: &str, of: &dyn Fn(&Summary) -> String| {
        let _ = writeln!(w, "| {name} | {} | {} |", of(&b), of(&a));
    };
    // A build that keeps no anchors has none to count.
    let kept = |s: &Summary, n: usize| {
        if s.anchors.built {
            n.to_string()
        } else {
            "keeps none".to_string()
        }
    };
    row("Anchors taken", &|s| kept(s, s.anchors.taken.len()));
    row("Taken by a node with 4 usable peers", &|s| {
        kept(s, s.anchors.taken_with_enough().len())
    });
    row("Tries of anchors", &|s| kept(s, s.anchors.tries()));
    row(
        "Of them, outstanding attempts made once the node had 4",
        &|s| kept(s, s.anchors.outstanding().len()),
    );
    row("Asks of members who had left", &|s| {
        s.leavers.iter().map(|l| l.asks).sum::<u64>().to_string()
    });
    row("Most counted rechecks of one by one node", &|s| {
        s.leavers
            .iter()
            .map(|l| l.most_rechecks)
            .max()
            .unwrap_or(0)
            .to_string()
    });
    row("Tries of them as a lead", &|s| {
        s.leavers
            .iter()
            .map(|l| l.lead_tries)
            .sum::<u64>()
            .to_string()
    });
    row("Founding record noted once, of those expected", &|s| {
        format!("{} of {}", s.founding.once, s.founding.expected)
    });
    row("Founding record noted otherwise", &|s| {
        s.founding.exceptions.len().to_string()
    });
    row("Fewest usable peers of a member who stays", &|s| {
        s.staying.least_usable.to_string()
    });
    row("Staying members' owners told anything", &|s| {
        s.staying.told.len().to_string()
    });
    row("Nodes on no list at the end", &|s| {
        s.lists
            .last()
            .map_or_else(|| "–".into(), |d| d.on_none.len().to_string())
    });
    row("Wall time", &|s| wall(s.run.wall_secs as f64));
    row("Disk", &|s| mb(s.run.homes_bytes + s.run.logs_bytes));
    row("What the harness couldn't do", &|s| {
        s.run.not_done.len().to_string()
    });
    Ok(o)
}
