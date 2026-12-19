//! Part 5 (`docs/testing/p12-standing.md`, part 5). Its mark on rounds,
//! judged in parts 1 to 3: each node's `Round` events laid end to end on
//! the node's own schedule, from their wall times, and every gap between
//! two pulls of a community measured; the harness's own schedule
//! (`schedule.jsonl`) reported apart. And its copied worlds, from the
//! files each copy wrote: its `rounds.jsonl`, with each round's wall time
//! for every node and, of that, its time on `worker` questions, its nodes'
//! events and its `copy.json`, reported and not marked. And its mark on
//! what's displaced and declined, judged in parts 1 to 3, from every
//! node's events and the harness's readings of its work tables.

use std::{collections::BTreeMap, fmt::Write as _, path::Path};

use osp_node::community::{AtLimit, Logged, Noted, Removal, StandingEvent, TakenAs, WorkTables};
use osp_proto::community::CommunityId;

use super::{
    AtBound, CopyMeta, DayLine, NodeInfo, RoundLine, RunDay, ScheduleLine, judge, part1::Meta,
    part1_marks::Inputs, read_events, read_lines,
};
use crate::hosting::{DAY_MS, ROUND_MS, quantile, show};

/// The mark's limit: every community pulled at least once every 2 rounds.
const TURN_MS: f64 = 2.0 * ROUND_MS as f64;

/// A community's last pull at a node, on the node's own schedule.
#[derive(Debug, Clone, Copy)]
struct Last {
    /// When it began, in ms of the node's own time this session.
    at: f64,
    /// The node's time on worker questions since, ms.
    workers: f64,
    /// A miss counted since.
    missed: bool,
}

/// A community's turn missed at a node: more than 2 rounds from one pull to
/// the next, by the node's own schedule.
#[derive(Debug, Clone, PartialEq)]
pub struct Miss {
    /// The node's place in `nodes.json`.
    pub node: usize,
    pub community: CommunityId,
    /// When the round that showed it began, on the test clock.
    pub at_ms: i64,
    /// From the last pull's start to the next's, or to the end of the round
    /// that left it out, ms.
    pub gap_ms: f64,
    /// Of that, the node's time on `worker` questions, ms.
    pub workers_ms: f64,
    /// The round that was to pull it stopped on an error first.
    pub left_out: bool,
}

impl Miss {
    /// Made by the worker questions: without their time there'd be none.
    pub fn by_workers(&self) -> bool {
        self.gap_ms - self.workers_ms <= TURN_MS
    }
}

/// Nodes' turns at their communities, from their `Round` events.
#[derive(Debug, Default, PartialEq)]
pub struct Turns {
    pub rounds: usize,
    /// Rounds that stopped on an error.
    pub stopped: usize,
    pub pulls: usize,
    /// From one pull of a community to its next, ms, by the node's own
    /// schedule.
    pub gaps_ms: Vec<f64>,
    /// How far into its round each pull began, ms of wall time.
    pub after_ms: Vec<f64>,
    /// Each round's wall time, ms.
    pub round_ms: Vec<f64>,
    pub misses: Vec<Miss>,
}

impl Turns {
    /// Adds the turns of the node at `node`, from its events in order. A
    /// node's loop waits `ROUND_MS` after each round ends before it starts
    /// the next, so a round starts that long after the one before it ended,
    /// whatever the harness's clock did. A session starts the count again,
    /// and so does a subscription that stops being active.
    pub fn add(&mut self, node: usize, events: &[Logged]) {
        let mut last: BTreeMap<CommunityId, Last> = BTreeMap::new();
        let mut next = 0.0;
        for l in events {
            match &l.event {
                StandingEvent::Started { .. } | StandingEvent::Stopped { .. } => {
                    last.clear();
                    next = 0.0;
                }
                StandingEvent::Round {
                    began_ms,
                    took_us,
                    done,
                    workers_us,
                    pulls,
                    not_pulled,
                } => {
                    self.rounds += 1;
                    self.stopped += usize::from(!done);
                    let start = next;
                    let took = *took_us as f64 / 1000.0;
                    self.round_ms.push(took);
                    let end = start + took;
                    // A round that stopped before it listed its
                    // subscriptions pulled none of them.
                    let listed = *done || !pulls.is_empty() || !not_pulled.is_empty();
                    let mut left: Vec<CommunityId> = if listed {
                        last.retain(|c, _| {
                            pulls.iter().any(|p| p.community == *c) || not_pulled.contains(c)
                        });
                        not_pulled.clone()
                    } else {
                        last.keys().copied().collect()
                    };
                    for p in pulls {
                        let after = p.after_us as f64 / 1000.0;
                        self.after_ms.push(after);
                        if !p.done {
                            left.push(p.community);
                            continue;
                        }
                        self.pulls += 1;
                        let at = start + after;
                        if let Some(was) = last.get(&p.community) {
                            let gap = at - was.at;
                            self.gaps_ms.push(gap);
                            if gap > TURN_MS && !was.missed {
                                self.misses.push(Miss {
                                    node,
                                    community: p.community,
                                    at_ms: *began_ms,
                                    gap_ms: gap,
                                    workers_ms: was.workers,
                                    left_out: false,
                                });
                            }
                        }
                        last.insert(
                            p.community,
                            Last {
                                at,
                                workers: 0.0,
                                missed: false,
                            },
                        );
                    }
                    // Worker questions come after every pull of the round.
                    let workers = *workers_us as f64 / 1000.0;
                    for c in left {
                        if let Some(was) = last.get_mut(&c) {
                            let gap = end - was.at;
                            if gap > TURN_MS && !was.missed {
                                was.missed = true;
                                self.misses.push(Miss {
                                    node,
                                    community: c,
                                    at_ms: *began_ms,
                                    gap_ms: gap,
                                    workers_ms: was.workers + workers,
                                    left_out: true,
                                });
                            }
                        }
                    }
                    for was in last.values_mut() {
                        was.workers += workers;
                    }
                    next = end + ROUND_MS as f64;
                }
                _ => {}
            }
        }
    }

    /// Of the misses, those the worker questions made.
    pub fn by_workers(&self) -> usize {
        self.misses.iter().filter(|m| m.by_workers()).count()
    }
}

/// Sorted.
fn sorted(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    v
}

/// Seconds from ms, for a table: "–" if there's none.
fn secs(ms: Option<f64>) -> String {
    show(ms.map(|ms| ms / 1000.0))
}

/// Part 5's mark on rounds: every community pulled at least once every 2
/// rounds, judged in parts 1 to 3. Then the harness's own schedule, apart.
pub fn turns(out: &mut String, x: &Inputs, schedule: Option<&[ScheduleLine]>) {
    let _ = writeln!(out, "\n## Rounds not held up (part 5's mark)\n");
    let judged = (1..=3).contains(&x.meta.part);
    let _ = writeln!(
        out,
        "{} A node's own loop waits {} minutes after each round ends before it starts the next. So each node's rounds are laid end to end on that schedule, from what each took in wall time and how far into it each community's pull began, both logged by the node, and every gap from one pull of a community to the next is measured. A miss is a gap of more than 6 minutes, or a round that stopped on an error before the pull, once 6 minutes have passed since the last one; either is counted once until the community is pulled again. A restart starts the count again, and so does a subscription that stops being active. Worker questions come after every pull of a round, so the time on them in a gap is known, and a miss they made is one that 6 minutes would hold without them. Wall times are this machine's, with every node of the world running its round at once.\n",
        if judged {
            "**Judged here,** as in each of parts 1 to 3: every community is pulled at least once every 2 rounds, **0** misses in the whole run."
        } else {
            "**Read as a comparison:** the mark is judged in parts 1 to 3's runs."
        },
        ROUND_MS / 60_000
    );
    let mut t = Turns::default();
    for (i, events) in x.events.iter().enumerate() {
        t.add(i, events);
    }
    let mark = if t.rounds == 0 {
        "inconclusive: no node logged a round (a run from before rounds were logged)".to_string()
    } else if judged {
        x.integrity(t.misses.len())
    } else {
        "not judged here".to_string()
    };
    let gaps = sorted(t.gaps_ms.clone());
    let after = sorted(t.after_ms.clone());
    let round = sorted(t.round_ms.clone());
    let _ = writeln!(
        out,
        "| Measure | Count or median | 95th percentile | Most |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    let _ = writeln!(
        out,
        "| Rounds logged (stopped on an error) | {} ({}) | | |",
        t.rounds, t.stopped
    );
    let _ = writeln!(out, "| Pulls | {} | | |", t.pulls);
    let _ = writeln!(
        out,
        "| From one pull of a community to its next, by the node's own schedule, s | {} | {} | {} |",
        secs(quantile(&gaps, 0.5)),
        secs(quantile(&gaps, 0.95)),
        secs(gaps.last().copied())
    );
    let _ = writeln!(
        out,
        "| How far into its round a pull began, s | {} | {} | {} |",
        secs(quantile(&after, 0.5)),
        secs(quantile(&after, 0.95)),
        secs(after.last().copied())
    );
    let _ = writeln!(
        out,
        "| A round's wall time, s | {} | {} | {} |",
        secs(quantile(&round, 0.5)),
        secs(quantile(&round, 0.95)),
        secs(round.last().copied())
    );
    let _ = writeln!(
        out,
        "\nMark 0: {} missed turns, {mark}. Of them, {} made by worker questions, and {} at a round that stopped on an error first.\n",
        t.misses.len(),
        t.by_workers(),
        t.misses.iter().filter(|m| m.left_out).count()
    );
    let names: BTreeMap<CommunityId, &str> = x
        .communities
        .iter()
        .filter_map(|n| x.community(n).map(|id| (id, *n)))
        .collect();
    for m in t.misses.iter().take(20) {
        let day = (m.at_ms - x.meta.t0_ms).div_euclid(DAY_MS);
        let minute = (m.at_ms - x.meta.t0_ms).rem_euclid(DAY_MS) / 60_000;
        let _ = writeln!(
            out,
            "- {} in {} on day {day} at {:02}:{:02}: {:.1} s since its last pull, {:.1} s of it on worker questions{}{}",
            x.nodes.get(m.node).map_or("?", |n| n.name.as_str()),
            names.get(&m.community).copied().unwrap_or("a community"),
            minute / 60,
            minute % 60,
            m.gap_ms / 1000.0,
            m.workers_ms / 1000.0,
            if m.by_workers() {
                ", which made it"
            } else {
                ""
            },
            if m.left_out {
                "; the round to pull it stopped on an error first"
            } else {
                ""
            }
        );
    }
    if t.misses.len() > 20 {
        let _ = writeln!(out, "- and {} more", t.misses.len() - 20);
    }
    if !t.misses.is_empty() {
        out.push('\n');
    }
    let _ = writeln!(
        out,
        "**The harness's own schedule, apart (not judged).** The harness runs every node's round at once, due every {} minutes of test clock, and waits for them all before the next. So its rounds start late only when the acts before one, or the round before, ran past the {} minutes in wall time: the simulation's schedule, which the mark above never uses.",
        ROUND_MS / 60_000,
        ROUND_MS / 60_000
    );
    match schedule {
        Some(lines) if !lines.is_empty() => {
            let late: Vec<f64> = lines
                .iter()
                .map(|l| (l.began_ms - l.due_ms).max(0) as f64)
                .collect();
            let late = sorted(late);
            let after = late.iter().filter(|&&ms| ms > 1000.0).count();
            let past = late.iter().filter(|&&ms| ms > ROUND_MS as f64).count();
            let _ = writeln!(
                out,
                "Of its {} rounds, {after} began more than a second after they were due, {past} of them more than {} minutes after; the latest by {} s.\n",
                lines.len(),
                ROUND_MS / 60_000,
                secs(late.last().copied())
            );
        }
        _ => {
            let _ = writeln!(
                out,
                "This run has no `schedule.jsonl`: it's from before the harness kept one.\n"
            );
        }
    }
}

/// Authors kept in one waiting author set: an item with more is kept as
/// "anyone" (the node's `MAX_SET_AUTHORS`, ADR 0048 §5.1).
const SET_AUTHORS: usize = 4;

/// Work of one kind a table's bound turned away, by what the node logged
/// of the table as it did: at its bound, below it, or nothing, in logs from
/// before the nodes logged it (2026-12-19).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Turned {
    pub at_bound: usize,
    pub below: usize,
    pub unlogged: usize,
}

impl Turned {
    pub fn total(&self) -> usize {
        self.at_bound + self.below + self.unlogged
    }

    fn add(&mut self, limit: Option<AtLimit>) {
        match limit {
            Some(l) if l.reached() => self.at_bound += 1,
            Some(_) => self.below += 1,
            None => self.unlogged += 1,
        }
    }

    /// Of these, the mark's failures and the work a limit reached explains:
    /// at its bound as logged, explained; below it, a failure; with nothing
    /// logged, explained if `read_at_bound`, an hourly reading of the table
    /// found it at its bound, and a failure if not.
    fn split(&self, read_at_bound: bool) -> (usize, usize) {
        if read_at_bound {
            (self.below, self.at_bound + self.unlogged)
        } else {
            (self.below + self.unlogged, self.at_bound)
        }
    }
}

/// What part 5's mark on displaced and declined work counts, from the
/// nodes' events.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Pushed {
    /// Assignments declined at a full table.
    pub declined: Turned,
    /// Waiting items of more than 4 authors, their set kept as "anyone".
    pub truncated: usize,
    /// Items not kept: their endpoint-day held 8 author sets already.
    pub sets_full: Turned,
    /// Waiting endpoint-days pushed out by the bounds on waiting work.
    pub displaced: Turned,
    /// Sources of a credited day past 4 a row, not kept.
    pub sources: usize,
    /// Rows dropped at the 1,000-subject bound.
    pub bound: Turned,
}

impl Pushed {
    /// Everything turned away, of every kind (the tests' sum).
    #[cfg(test)]
    pub fn total(&self) -> usize {
        self.declined.total()
            + self.truncated
            + self.sets_full.total()
            + self.displaced.total()
            + self.sources
            + self.bound.total()
    }

    /// Of this work, what was turned away though no limit that explains it
    /// was reached, the mark's failures; and what a limit reached explains,
    /// for which the mark is inconclusive. A table's limit explains only
    /// its own kind: a full assignment table, assignments declined; an
    /// endpoint-day's 8 author sets, items not kept; the bound on waiting
    /// work, endpoint-days pushed out; 1,000 subjects, rows dropped. Each
    /// is set against its table as the node logged it at that moment;
    /// work logged with nothing, against the hourly readings (`reached`;
    /// with the tables not read, `None`, any limit may explain its kind).
    /// No table's limit explains a set kept as "anyone" or a source past 4.
    pub fn split(&self, reached: Option<Reached>) -> (usize, usize) {
        let r = reached.unwrap_or(Reached::ALL);
        let mut independent = self.truncated + self.sources;
        let mut explained = 0;
        for (turned, read_at_bound) in [
            (self.declined, r.assignments),
            (self.sets_full, r.sets),
            (self.displaced, r.waiting),
            (self.bound, r.subjects),
        ] {
            let (i, e) = turned.split(read_at_bound);
            independent += i;
            explained += e;
        }
        (independent, explained)
    }

    /// Counts `event`, if it's one of these, in its community.
    pub fn add(by: &mut BTreeMap<CommunityId, Pushed>, event: &StandingEvent) {
        if let Some(d) = Dropped::of(0, event) {
            let p = by.entry(d.community).or_default();
            match d.kind {
                DropKind::Declined => p.declined.add(d.limit),
                DropKind::Truncated => p.truncated += 1,
                DropKind::SetsFull => p.sets_full.add(d.limit),
                DropKind::Displaced => p.displaced.add(d.limit),
                DropKind::Sources => p.sources += 1,
                DropKind::Bound => p.bound.add(d.limit),
            }
        }
    }
}

/// The kinds of work turned away the mark counts, in the report's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DropKind {
    Declined,
    Truncated,
    SetsFull,
    Displaced,
    Sources,
    Bound,
}

impl DropKind {
    pub const ALL: [DropKind; 6] = [
        DropKind::Declined,
        DropKind::Truncated,
        DropKind::SetsFull,
        DropKind::Displaced,
        DropKind::Sources,
        DropKind::Bound,
    ];

    pub fn text(self) -> &'static str {
        match self {
            DropKind::Declined => "assignments declined at a full table",
            DropKind::Truncated => "items of more than 4 authors kept as \"anyone\"",
            DropKind::SetsFull => "items past an endpoint-day's 8 author sets",
            DropKind::Displaced => "waiting endpoint-days pushed out",
            DropKind::Sources => "sources of a credited day past 4",
            DropKind::Bound => "rows dropped at the 1,000-subject bound",
        }
    }
}

/// One piece of work turned away, at the node that turned it away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    pub node: usize,
    pub community: CommunityId,
    pub kind: DropKind,
    /// The endpoint whose work it was, but for rows dropped at the bound.
    pub endpoint: Option<String>,
    pub day: i64,
    /// Whose day it was, where the event names it: a source past 4, and a
    /// row dropped at the bound.
    pub subject: Option<String>,
    pub limit: Option<AtLimit>,
}

impl Dropped {
    /// `event`, at node `node`, if it turned work away.
    pub fn of(node: usize, event: &StandingEvent) -> Option<Self> {
        let d =
            |community: &CommunityId, kind, endpoint: Option<String>, day: i64, subject, limit| {
                Some(Self {
                    node,
                    community: *community,
                    kind,
                    endpoint,
                    day,
                    subject,
                    limit,
                })
            };
        match event {
            StandingEvent::WorkerTaken {
                community,
                endpoint,
                day,
                taken_as: TakenAs::Declined,
                limit,
                ..
            } => d(
                community,
                DropKind::Declined,
                Some(endpoint.to_string()),
                *day,
                None,
                *limit,
            ),
            StandingEvent::WorkNoted {
                community,
                endpoint,
                day,
                authors,
                noted: Noted::Waiting,
                ..
            } if authors.len() > SET_AUTHORS => d(
                community,
                DropKind::Truncated,
                Some(endpoint.to_string()),
                *day,
                None,
                None,
            ),
            StandingEvent::WorkNoted {
                community,
                endpoint,
                day,
                noted: Noted::SetsFull,
                limit,
                ..
            } => d(
                community,
                DropKind::SetsFull,
                Some(endpoint.to_string()),
                *day,
                None,
                *limit,
            ),
            StandingEvent::Displaced {
                community,
                endpoint,
                day,
                limit,
                ..
            } => d(
                community,
                DropKind::Displaced,
                Some(endpoint.clone()),
                *day,
                None,
                *limit,
            ),
            StandingEvent::Credited {
                community,
                subject,
                day,
                endpoint,
                source_kept: false,
                ..
            } => d(
                community,
                DropKind::Sources,
                Some(endpoint.clone()),
                *day,
                Some(subject.to_string()),
                None,
            ),
            StandingEvent::Removed {
                community,
                subject,
                day,
                removal: Removal::Bound,
                limit,
                ..
            } => d(
                community,
                DropKind::Bound,
                None,
                *day,
                Some(subject.to_string()),
                *limit,
            ),
            _ => None,
        }
    }
}

/// What became of the day a piece of work turned away could have earned,
/// by the judge's own reading of the receiver's log and the world, apart
/// from what the node decided.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fate {
    /// The worker's day was credited at the receiver, and the judge allows
    /// it: the credit came through some other item, or this one.
    Credited,
    /// Credited, then removed by the 1,000-subject bound.
    RemovedByBound,
    /// The rules allow the day and it was never credited, with the judge's
    /// reason.
    Lost(String),
    /// None was due: a correct refusal, with its reason, or no item of the
    /// endpoint-day that the rules allow.
    NoneDue(String),
    /// The judge can't say, and why.
    Unknown(String),
}

impl Fate {
    /// Of `d`, at the node that turned it away.
    pub fn of(d: &Dropped, world: &judge::World, judged: &judge::Judged) -> Self {
        let c = d.community.to_string();
        let allowed = |subject: &str| {
            judged
                .allowed
                .contains(&(d.node, c.clone(), subject.to_string(), d.day))
        };
        match d.kind {
            DropKind::Bound => {
                return Fate::RemovedByBound;
            }
            DropKind::Sources => {
                let subject = d.subject.clone().unwrap_or_default();
                return if allowed(&subject) {
                    Fate::Credited
                } else {
                    Fate::Unknown("a day credited that the judge doesn't allow".into())
                };
            }
            _ => {}
        }
        let Some(endpoint) = d.endpoint.as_deref().and_then(|e| e.parse().ok()) else {
            return Fate::Unknown("no endpoint".into());
        };
        let Some(server) = world.node_of(&endpoint) else {
            return Fate::Unknown("the world maps its endpoint to no node".into());
        };
        let Some(worker) = world.worker(server, &c, d.day) else {
            return Fate::Unknown("the day's worker isn't known".into());
        };
        if allowed(&worker.to_string()) {
            return Fate::Credited;
        }
        match judged.missed.iter().find(|m| {
            m.receiver == d.node && m.community == c && m.server == Some(server) && m.day == d.day
        }) {
            Some(m) if m.reason.refusal() => Fate::NoneDue(m.reason.text()),
            Some(m) => Fate::Lost(m.reason.text()),
            None => Fate::NoneDue("no item of the endpoint-day the rules allow".into()),
        }
    }

    fn column(&self) -> usize {
        match self {
            Fate::Credited => 0,
            Fate::RemovedByBound | Fate::Lost(_) => 1,
            Fate::NoneDue(_) => 2,
            Fate::Unknown(_) => 3,
        }
    }
}

/// Which of a community's work tables a node read at its bound in one
/// community (`WorkTables::BOUNDS`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Reached {
    pub subjects: bool,
    pub waiting: bool,
    pub sets: bool,
    pub assignments: bool,
    pub blocks: bool,
}

impl Reached {
    /// Every table: for tables not read, any may have been.
    const ALL: Self = Self {
        subjects: true,
        waiting: true,
        sets: true,
        assignments: true,
        blocks: true,
    };

    /// Those of `tables` at their bound.
    pub fn of(tables: &WorkTables) -> Self {
        let b = WorkTables::BOUNDS;
        Self {
            subjects: tables.subjects >= b.subjects,
            waiting: tables.waiting >= b.waiting,
            sets: tables.most_sets >= b.most_sets,
            assignments: tables.assignments >= b.assignments,
            blocks: tables.blocks >= b.blocks,
        }
    }

    /// The tables at their bound, by name (the tests' check: the report
    /// names them with their bounds itself).
    #[cfg(test)]
    pub fn names(&self) -> Vec<&'static str> {
        [
            (self.subjects, "subjects"),
            (self.waiting, "waiting endpoint-days"),
            (self.sets, "author sets of one endpoint-day"),
            (self.assignments, "assignments"),
            (self.blocks, "blocked endpoints"),
        ]
        .into_iter()
        .filter_map(|(at, name)| at.then_some(name))
        .collect()
    }
}

/// Part 5's mark on what's displaced and declined: 0 while every table is
/// below its bound, judged in parts 1 to 3. Work a limit reached may
/// explain makes the mark inconclusive; work turned away with no such
/// limit reached is a failure all the same. Reported: which limits were
/// reached and how often, the work turned away by kind, and how close each
/// table came to its bound, at its highest.
pub fn displaced(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "\n## Displaced and declined (part 5's mark)\n");
    let judged = (1..=3).contains(&x.meta.part);
    let b = WorkTables::BOUNDS;
    let _ = writeln!(
        out,
        "{} From every node's events: assignments declined at a full table, waiting items of more than {SET_AUTHORS} authors kept as \"anyone\", items not kept because their endpoint-day held {} author sets, waiting endpoint-days pushed out, sources of a credited day past 4 a row, and rows dropped at the {}-subject bound. A node logs each drop a table's bound makes with the table as it was at that moment: the rows it held in the bound's scope, and the bound. A drop logged at its bound makes the mark inconclusive for it; one logged below its bound counts against the mark. Logs from before the nodes recorded the table (2026-12-19) have no such reading: their drops are set against each node's tables as read every hour and at each day's end, counting against the mark where the table was never read at its bound in the community, though readings an hour apart can miss a table at its bound for less than an hour. No table's limit explains a set kept as \"anyone\" or a source past 4: those always count. Then each drop's day is followed in the judge's reading of the receiver's log and the world, apart from what the node decided: whether the worker's day was credited after all, lost, or none was due.\n",
        if judged {
            "**Judged here,** as in each of parts 1 to 3: **0** while every table is below its bound."
        } else {
            "**Read as a comparison:** the mark is judged in parts 1 to 3's runs."
        },
        b.most_sets,
        b.subjects
    );
    let mut by: BTreeMap<CommunityId, Pushed> = BTreeMap::new();
    for events in x.events {
        for l in events {
            Pushed::add(&mut by, &l.event);
        }
    }
    let _ = writeln!(
        out,
        "| Community | Declined at a full table | Kept as \"anyone\" | Past {} sets | Waiting work pushed out | Sources past 4 | Rows dropped at the bound | Subjects at most (bound {}) | Rows | Waiting endpoint-days (bound {}) | Sets of one (bound {}) | Assignments (bound {}) | Blocked (bound {}) |",
        b.most_sets, b.subjects, b.waiting, b.most_sets, b.assignments, b.blocks
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let (mut independent, mut explained, mut unread) = (0, 0, false);
    let mut limits: Vec<String> = Vec::new();
    for name in x.communities {
        let pushed = x
            .community(name)
            .and_then(|id| by.get(&id).copied())
            .unwrap_or_default();
        let mut most = WorkTables::default();
        let mut at = AtBound::default();
        // For each table: the nodes that read it at its bound, and the
        // first day one did.
        let mut nodes_at = [0usize; 5];
        let mut first_at: [Option<i64>; 5] = [None; 5];
        let mut read = false;
        for n in x.of(name) {
            let mut here = [false; 5];
            for l in x.days.get(&x.nodes[n].name).into_iter().flatten() {
                let Some(k) = &l.kept else {
                    continue;
                };
                read = true;
                let w = &k.work;
                most = WorkTables {
                    subjects: most.subjects.max(w.subjects),
                    rows: most.rows.max(w.rows),
                    waiting: most.waiting.max(w.waiting),
                    most_sets: most.most_sets.max(w.most_sets),
                    assignments: most.assignments.max(w.assignments),
                    blocks: most.blocks.max(w.blocks),
                };
                let a = &k.at_bound;
                at.readings += a.readings;
                let counts = [a.subjects, a.waiting, a.most_sets, a.assignments, a.blocks];
                for (i, c) in counts.into_iter().enumerate() {
                    if c > 0 {
                        here[i] = true;
                        first_at[i] = Some(first_at[i].map_or(l.day, |d| d.min(l.day)));
                    }
                }
                at.subjects += a.subjects;
                at.waiting += a.waiting;
                at.most_sets += a.most_sets;
                at.assignments += a.assignments;
                at.blocks += a.blocks;
            }
            for (count, at_bound) in nodes_at.iter_mut().zip(here) {
                *count += usize::from(at_bound);
            }
        }
        let (i, e) = pushed.split(read.then(|| Reached::of(&most)));
        independent += i;
        explained += e;
        unread |= !read && e > 0;
        let tables = [
            (at.subjects, "subjects", b.subjects),
            (at.waiting, "waiting endpoint-days", b.waiting),
            (at.most_sets, "author sets of one endpoint-day", b.most_sets),
            (at.assignments, "assignments", b.assignments),
            (at.blocks, "blocked endpoints", b.blocks),
        ];
        for (t, (count, table, bound)) in tables.into_iter().enumerate() {
            if count > 0 {
                limits.push(format!(
                    "- {name}'s {table} (bound {bound}): at it in {count} of {} readings, on {} nodes, first on day {}.",
                    at.readings,
                    nodes_at[t],
                    first_at[t].unwrap_or_default()
                ));
            }
        }
        let _ = writeln!(
            out,
            "| {name} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            pushed.declined.total(),
            pushed.truncated,
            pushed.sets_full.total(),
            pushed.displaced.total(),
            pushed.sources,
            pushed.bound.total(),
            most.subjects,
            most.rows,
            most.waiting,
            most.most_sets,
            most.assignments,
            most.blocks
        );
    }
    if limits.is_empty() {
        let _ = writeln!(
            out,
            "\nNo table was read at its bound in the hourly readings."
        );
    } else {
        let _ = writeln!(
            out,
            "\n**Limits reached, in the hourly readings:**\n\n{}",
            limits.join("\n")
        );
    }
    drops(out, x);
    let why = if unread {
        "where its table's limit was reached or the tables weren't read"
    } else {
        "where its table's limit was reached"
    };
    let mark = if !judged {
        "not judged here".to_string()
    } else if independent > 0 {
        let mark = x.integrity(independent);
        if explained > 0 {
            format!("{mark}; {explained} more turned away {why}, inconclusive")
        } else {
            mark
        }
    } else if explained > 0 {
        format!("inconclusive: {explained} turned away {why}")
    } else {
        x.integrity(0)
    };
    let _ = writeln!(out, "\nMark 0: {independent}, {mark}.\n");
}

/// Each kind of work turned away, by community: the table as the node
/// logged it at the drop, and what became of the day the work could have
/// earned, by the judge.
fn drops(out: &mut String, x: &Inputs) {
    let mut all: Vec<Dropped> = Vec::new();
    for (n, events) in x.events.iter().enumerate() {
        all.extend(events.iter().filter_map(|l| Dropped::of(n, &l.event)));
    }
    if all.is_empty() {
        let _ = writeln!(out, "\nNo work was turned away.");
        return;
    }
    let _ = writeln!(
        out,
        "\n**Each drop, as the node logged its table then, and what became of its day by the judge.** \"Credited\": the worker's day was credited at that receiver and the judge allows it, through this item or another. \"Lost\": the rules allow the day and it was never credited, or a credited day was removed by the bound. \"None due\": a correct refusal, or no item of the endpoint-day that the rules allow. \"Unknown\": the judge can't follow it, with why below.\n"
    );
    let _ = writeln!(
        out,
        "| Community | Work turned away | Drops | At its bound, as logged | Below its bound, as logged | No reading logged | Credited | Lost | None due | Unknown |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let mut reasons: BTreeMap<(String, DropKind, Fate), usize> = BTreeMap::new();
    for name in x.communities {
        let Some(id) = x.community(name) else {
            continue;
        };
        for kind in DropKind::ALL {
            let these: Vec<&Dropped> = all
                .iter()
                .filter(|d| d.community == id && d.kind == kind)
                .collect();
            if these.is_empty() {
                continue;
            }
            let mut logged = Turned::default();
            let mut fates = [0usize; 4];
            for d in &these {
                logged.add(d.limit);
                let fate = Fate::of(d, x.world, x.judged);
                fates[fate.column()] += 1;
                if !matches!(fate, Fate::Credited) {
                    *reasons.entry((name.to_string(), kind, fate)).or_default() += 1;
                }
            }
            // Kinds no table's bound explains have no reading to log.
            let (at, below, none) = match kind {
                DropKind::Truncated | DropKind::Sources => {
                    ("–".to_string(), "–".to_string(), "–".to_string())
                }
                _ => (
                    logged.at_bound.to_string(),
                    logged.below.to_string(),
                    logged.unlogged.to_string(),
                ),
            };
            let _ = writeln!(
                out,
                "| {name} | {} | {} | {at} | {below} | {none} | {} | {} | {} | {} |",
                kind.text(),
                these.len(),
                fates[0],
                fates[1],
                fates[2],
                fates[3]
            );
        }
    }
    if !reasons.is_empty() {
        let _ = writeln!(out, "\nNot credited, by why:\n");
        for ((name, kind, fate), n) in &reasons {
            let why = match fate {
                Fate::Credited => continue,
                Fate::RemovedByBound => "lost: credited, then removed by the bound".to_string(),
                Fate::Lost(r) => format!("lost: {r}"),
                Fate::NoneDue(r) => format!("none due: {r}"),
                Fate::Unknown(r) => format!("unknown: {r}"),
            };
            let _ = writeln!(out, "- {name}, {}: {n}, {why}.", kind.text());
        }
    }
}

/// A copy's directory under the run's.
pub fn copy_at(dir: &Path, day: i64, ask_workers: bool, log: bool) -> std::path::PathBuf {
    dir.join("copies").join(format!(
        "day-{day:03}-{}{}",
        if ask_workers { "on" } else { "off" },
        if log { "" } else { "-unlogged" }
    ))
}

/// What one copy's rounds came to, over every node's rounds in it.
#[derive(Debug, Default, PartialEq, Clone)]
struct Rounds {
    /// Node-rounds: a node's round each, for the nodes that ran it.
    count: usize,
    median_ms: Option<f64>,
    p95_ms: Option<f64>,
    max_ms: Option<f64>,
    asked: u64,
    /// Time on worker questions, over every node-round, and the most in
    /// one.
    workers_s: f64,
    workers_max_ms: Option<f64>,
    cut_short: u64,
    /// Node-rounds longer than the 3 minutes a node waits after each round
    /// before the next: by its own schedule, the community it pulled first
    /// went more than 6 minutes without a pull. And longer than 6 minutes.
    over_one: usize,
    over_two: usize,
}

fn rounds(lines: &[RoundLine]) -> Rounds {
    let mut ms: Vec<f64> = Vec::new();
    let mut r = Rounds::default();
    let mut workers_us = 0u64;
    let mut workers_max = 0u64;
    let interval_us = ROUND_MS as u64 * 1000;
    for l in lines {
        r.asked += l.asked;
        r.cut_short += l.cut_short;
        for (i, &us) in l.round_us.iter().enumerate() {
            if us == 0 {
                continue;
            }
            ms.push(us as f64 / 1000.0);
            r.over_one += usize::from(us > interval_us);
            r.over_two += usize::from(us > 2 * interval_us);
            let w = l.workers_us.get(i).copied().unwrap_or(0);
            workers_us += w;
            workers_max = workers_max.max(w);
        }
    }
    ms.sort_by(f64::total_cmp);
    r.count = ms.len();
    r.median_ms = quantile(&ms, 0.5);
    r.p95_ms = quantile(&ms, 0.95);
    r.max_ms = ms.last().copied();
    r.workers_s = workers_us as f64 / 1e6;
    r.workers_max_ms = (r.count > 0).then_some(workers_max as f64 / 1000.0);
    r
}

/// One copy, as read.
struct Copied {
    meta: CopyMeta,
    rounds: Rounds,
    /// Its nodes' turns, from their logs: none with the log off.
    turns: Turns,
    /// The process's wall and CPU time a test day, the copy's days' mean.
    wall_s: Option<f64>,
    cpu_s: Option<f64>,
    /// Events a node logged a day, and their KiB: medians over node-days.
    events: Option<f64>,
    kib: Option<f64>,
}

/// One copy, as read, or why it can't be.
fn read(dir: &Path, day: i64, ask_workers: bool, log: bool) -> Result<Copied, String> {
    let at = copy_at(dir, day, ask_workers, log);
    let meta: CopyMeta = std::fs::read_to_string(at.join("copy.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(|| format!("{} has no copy.json: it didn't finish", at.display()))?;
    let lines: Vec<RoundLine> =
        read_lines(&at.join("rounds.jsonl")).map_err(|e| format!("{}: {e:#}", at.display()))?;
    let nodes: Vec<NodeInfo> = std::fs::read_to_string(at.join("nodes.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(|| format!("{} has no nodes.json", at.display()))?;
    let mut turns = Turns::default();
    let (mut events, mut kib) = (Vec::new(), Vec::new());
    for (i, n) in nodes.iter().enumerate() {
        let home = at.join("nodes").join(n.name.to_lowercase());
        if log {
            let (logged, _) =
                read_events(&home.join("events.jsonl")).map_err(|e| format!("{e:#}"))?;
            turns.add(i, &logged);
        }
        let days: Vec<DayLine> = read_lines(&home.join("days.jsonl")).unwrap_or_default();
        for d in days.iter().filter(|d| d.online) {
            events.push(d.events as f64);
            kib.push(d.event_bytes as f64 / 1024.0);
        }
    }
    let run: Vec<RunDay> = read_lines(&at.join("run.jsonl")).unwrap_or_default();
    let mean = |f: fn(&RunDay) -> f64| {
        (!run.is_empty()).then(|| run.iter().map(f).sum::<f64>() / run.len() as f64)
    };
    Ok(Copied {
        meta,
        rounds: rounds(&lines),
        turns,
        wall_s: mean(|d| d.wall_secs),
        cpu_s: mean(|d| d.cpu_secs),
        events: quantile(&sorted(events), 0.5),
        kib: quantile(&sorted(kib), 0.5),
    })
}

/// The difference between two numbers in ms, as text: "+3.2" or "–".
fn more(on: Option<f64>, off: Option<f64>) -> String {
    match (on, off) {
        (Some(a), Some(b)) => format!("{:+.1}", a - b),
        _ => "–".into(),
    }
}

/// Part 5's section: each copy, with worker questions on and off, side by
/// side.
pub fn copies(out: &mut String, dir: &Path, meta: &Meta) {
    let _ = writeln!(out, "\n## Part 5: the copied worlds (reported)\n");
    if meta.copies.is_empty() {
        let _ = writeln!(
            out,
            "**The run copied nothing: none of the plan's days fit in its {} days.**",
            meta.days
        );
        return;
    }
    let _ = writeln!(
        out,
        "As days {} started, every node stopped in order. From copies of their homes, the world ran {} days apart, three times, on a network of its own, while the world waited: with worker questions on and off, and with them on and every node's standing event log off, which the last table here sets beside the copy with the log on. Then every node started again from its own home, and the world went on where it was. A copy takes the same acts at the same rounds as the world did on those days, from the world's own draws: posts by the same authors, of the same sizes and files, and a newcomer joining through the same member, with an identity of its own. A post's text and signature carry its moment, which falls some milliseconds apart in a copy, so a copy's posts have IDs of their own. Round times are the wall time on this machine of every node's round, a node's round each. A node waits {} minutes after each round ends before it starts the next, so every round holds up the next by its own length. Missed turns are counted as for the mark, from the copy's nodes' own rounds.\n",
        meta.copies
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        meta.copy_days,
        ROUND_MS / 60_000
    );
    let _ = writeln!(
        out,
        "| Copied as day starts | Questions | Node-rounds | Round, median ms | 95th percentile | Longest | Questions asked | On questions, s | Longest on questions, ms | Cut short at the budget | Rounds over 3 minutes | Over 6 minutes | Missed turns (by worker questions) | Wall s |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let mut said = Vec::new();
    let mut failed = Vec::new();
    let mut logged_on = Vec::new();
    for &day in &meta.copies {
        let mut both = Vec::new();
        for ask_workers in [true, false] {
            match read(dir, day, ask_workers, true) {
                Ok(c) => {
                    let (m, r, t) = (&c.meta, &c.rounds, &c.turns);
                    let missed = if t.rounds == 0 {
                        "–".to_string()
                    } else {
                        format!("{} ({})", t.misses.len(), t.by_workers())
                    };
                    let _ = writeln!(
                        out,
                        "| {day} | {} | {} | {} | {} | {} | {} | {:.1} | {} | {} | {} | {} | {missed} | {} |",
                        if ask_workers { "on" } else { "off" },
                        r.count,
                        show(r.median_ms),
                        show(r.p95_ms),
                        show(r.max_ms),
                        r.asked,
                        r.workers_s,
                        show(r.workers_max_ms),
                        r.cut_short,
                        r.over_one,
                        r.over_two,
                        m.wall_secs
                    );
                    both.push(c.rounds.clone());
                    if ask_workers {
                        logged_on.push((day, c));
                    }
                }
                Err(why) => failed.push(why),
            }
        }
        if let [on, off] = &both[..] {
            said.push(format!(
                "Copied as day {day} started, the questions' rounds took {} ms more at the median, {} at the 95th percentile and {} at the longest.",
                more(on.median_ms, off.median_ms),
                more(on.p95_ms, off.p95_ms),
                more(on.max_ms, off.max_ms)
            ));
        }
    }
    out.push('\n');
    for s in &said {
        let _ = writeln!(out, "{s}");
    }
    if !said.is_empty() {
        out.push('\n');
    }
    for f in &failed {
        let _ = writeln!(out, "- **Not read:** {f}");
    }
    if !failed.is_empty() {
        out.push('\n');
    }
    log_on_and_off(out, dir, logged_on);
}

/// The size trial's measure (the plan's "Size first"): each copy with
/// questions on, run again with the nodes' standing event log off, beside
/// the one with it on.
fn log_on_and_off(out: &mut String, dir: &Path, logged_on: Vec<(i64, Copied)>) {
    let _ = writeln!(
        out,
        "### The event log on and off (reported)\n\nThe copy with questions on, run a third time with every node's standing event log off: the same acts at the same rounds. Round times are the harness's own, taken around each node's round, log or not. CPU and wall time are the whole process's, a test day, the copy's days' mean. The log's events and KiB are a node's a day, the median over the copy's node-days online.\n"
    );
    if logged_on.is_empty() {
        let _ = writeln!(out, "No copy with questions on was read.\n");
        return;
    }
    let _ = writeln!(
        out,
        "| Copied as day starts | Log | Node-rounds | Round, median ms | 95th percentile | Longest | CPU s a test day | Wall s a test day | Events a node-day | KiB a node-day |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let row = |out: &mut String, day: i64, log: &str, c: &Copied| {
        let r = &c.rounds;
        let _ = writeln!(
            out,
            "| {day} | {log} | {} | {} | {} | {} | {} | {} | {} | {} |",
            r.count,
            show(r.median_ms),
            show(r.p95_ms),
            show(r.max_ms),
            show(c.cpu_s),
            show(c.wall_s),
            show(c.events),
            show(c.kib)
        );
    };
    let mut said = Vec::new();
    let mut missing = Vec::new();
    for (day, on) in &logged_on {
        row(out, *day, "on", on);
        if !copy_at(dir, *day, true, false).exists() {
            missing.push(*day);
            continue;
        }
        match read(dir, *day, true, false) {
            Ok(off) => {
                row(out, *day, "off", &off);
                let share = match (on.cpu_s, off.cpu_s) {
                    (Some(a), Some(b)) if b > 0.0 => format!(" ({:+.1}%)", (a - b) / b * 100.0),
                    _ => String::new(),
                };
                said.push(format!(
                    "Copied as day {day} started, the log on against off: a round {} ms at the median, {} at the 95th percentile and {} at the longest; {} CPU s a test day{share}.",
                    more(on.rounds.median_ms, off.rounds.median_ms),
                    more(on.rounds.p95_ms, off.rounds.p95_ms),
                    more(on.rounds.max_ms, off.rounds.max_ms),
                    more(on.cpu_s, off.cpu_s),
                ));
            }
            Err(why) => said.push(format!("- **Not read:** {why}")),
        }
    }
    out.push('\n');
    for s in &said {
        let _ = writeln!(out, "{s}");
    }
    if !missing.is_empty() {
        let _ = writeln!(
            out,
            "\nNo copy with the log off as days {} started: the run is from before the harness made them (2026-12-19).",
            missing
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use osp_node::community::CommunityPull;

    use super::*;

    const S: u64 = 1_000_000;

    fn id(n: u8) -> CommunityId {
        CommunityId::from_bytes([n; 32])
    }

    /// A round's event: its wall time and time on worker questions, in s,
    /// and each pull with how far into the round it began, in s.
    fn round(
        took: f64,
        workers: f64,
        pulls: &[(CommunityId, f64)],
        left: &[CommunityId],
    ) -> Logged {
        logged(StandingEvent::Round {
            began_ms: 0,
            took_us: (took * S as f64) as u64,
            done: left.is_empty(),
            workers_us: (workers * S as f64) as u64,
            pulls: pulls
                .iter()
                .map(|&(community, after)| CommunityPull {
                    community,
                    after_us: (after * S as f64) as u64,
                    took_us: S / 10,
                    done: true,
                })
                .collect(),
            not_pulled: left.to_vec(),
        })
    }

    fn logged(event: StandingEvent) -> Logged {
        Logged { seq: 0, event }
    }

    /// Each kind of work displaced or declined is counted in its community,
    /// and nothing else is.
    #[test]
    fn what_is_displaced_and_declined_is_counted_by_community() {
        let (a, b) = (id(1), id(2));
        let key = |n: u8| osp_proto::SecretKey::from_bytes(&[n; 32]).public();
        let noted = |community, authors: usize, noted, limit| StandingEvent::WorkNoted {
            community,
            endpoint: key(9),
            day: 1,
            authors: (0..authors as u8).map(key).collect(),
            noted,
            limit,
            at_ms: 0,
        };
        let at = |held, bound| {
            Some(AtLimit {
                held,
                bound,
                on_node: false,
            })
        };
        let credited = |community, source_kept| StandingEvent::Credited {
            community,
            subject: key(1),
            day: 1,
            endpoint: String::new(),
            new_day: true,
            source_kept,
            at_ms: 0,
        };
        let removed = |community, removal| StandingEvent::Removed {
            community,
            subject: key(1),
            day: 1,
            removal,
            limit: None,
            at_ms: 0,
        };
        let displaced = |limit| StandingEvent::Displaced {
            community: b,
            endpoint: String::new(),
            day: 1,
            limit,
            at_ms: 0,
        };
        let events = [
            noted(a, 5, Noted::Waiting, None),
            noted(a, 4, Noted::Waiting, None),
            noted(a, 5, Noted::Credited, None),
            // One from before the nodes logged their tables, one at its
            // bound as logged.
            noted(b, 1, Noted::SetsFull, None),
            noted(b, 1, Noted::SetsFull, at(8, 8)),
            // At the bound, and one logged below it.
            displaced(at(257, 256)),
            displaced(at(100, 256)),
            credited(a, false),
            credited(a, true),
            removed(b, Removal::Bound),
            removed(b, Removal::Age),
        ];
        let mut by = BTreeMap::new();
        for e in &events {
            Pushed::add(&mut by, e);
        }
        assert_eq!(
            by[&a],
            Pushed {
                truncated: 1,
                sources: 1,
                ..Pushed::default()
            }
        );
        assert_eq!(
            by[&b],
            Pushed {
                sets_full: Turned {
                    at_bound: 1,
                    unlogged: 1,
                    ..Turned::default()
                },
                displaced: Turned {
                    at_bound: 1,
                    below: 1,
                    ..Turned::default()
                },
                bound: Turned {
                    unlogged: 1,
                    ..Turned::default()
                },
                ..Pushed::default()
            }
        );
        assert_eq!(by[&a].total() + by[&b].total(), 7);
    }

    /// A table at its bound is named; one below isn't.
    #[test]
    fn a_table_at_its_bound_is_named() {
        let b = WorkTables::BOUNDS;
        assert!(Reached::of(&WorkTables::default()).names().is_empty());
        let full = WorkTables {
            subjects: b.subjects,
            waiting: b.waiting - 1,
            blocks: b.blocks,
            ..WorkTables::default()
        };
        assert_eq!(
            Reached::of(&full).names(),
            ["subjects", "blocked endpoints"]
        );
    }

    /// Work a limit reached explains is set apart, inconclusive; the rest
    /// counts against the mark, whatever other limit was reached.
    #[test]
    fn only_its_own_tables_limit_explains_work_turned_away() {
        let unlogged = |n| Turned {
            unlogged: n,
            ..Turned::default()
        };
        let pushed = Pushed {
            declined: unlogged(1),
            truncated: 2,
            sets_full: unlogged(4),
            displaced: unlogged(8),
            sources: 16,
            bound: unlogged(32),
        };
        // No limit reached: every one counts.
        assert_eq!(pushed.split(Some(Reached::default())), (63, 0));
        // The waiting work's limit explains only the endpoint-days pushed
        // out; the subjects' limit, only the rows dropped.
        let reached = Reached {
            waiting: true,
            subjects: true,
            ..Reached::default()
        };
        assert_eq!(pushed.split(Some(reached)), (23, 40));
        // Every limit: still not a set kept as "anyone" or a source past 4.
        assert_eq!(pushed.split(Some(Reached::ALL)), (18, 45));
        // Tables not read: any limit may explain its kind.
        assert_eq!(pushed.split(None), (18, 45));
    }

    /// A drop logged with its table is set against that, whatever the
    /// hourly readings found: at its bound, inconclusive; below it, a
    /// failure even where a reading found the table at its bound.
    #[test]
    fn a_drop_is_set_against_its_table_as_logged() {
        let pushed = Pushed {
            sets_full: Turned {
                at_bound: 942,
                below: 1,
                unlogged: 0,
            },
            displaced: Turned {
                at_bound: 2,
                below: 4,
                unlogged: 8,
            },
            ..Pushed::default()
        };
        // Never read at a bound: what's logged at its bound is still
        // explained; the unlogged count.
        assert_eq!(pushed.split(Some(Reached::default())), (13, 944));
        // Read at every bound: below its bound still counts.
        assert_eq!(pushed.split(Some(Reached::ALL)), (5, 952));
    }

    #[test]
    fn short_rounds_miss_no_turn() {
        let c = id(1);
        let events: Vec<Logged> = (0..10).map(|_| round(1.0, 0.2, &[(c, 0.5)], &[])).collect();
        let mut t = Turns::default();
        t.add(0, &events);
        assert_eq!((t.rounds, t.pulls, t.stopped), (10, 10, 0));
        // Each gap: the rest of the round, 3 minutes' wait, and as far
        // into the next.
        assert_eq!(t.gaps_ms, vec![181_000.0; 9]);
        assert!(t.misses.is_empty());
    }

    #[test]
    fn a_long_round_holds_up_the_community_it_pulled_first() {
        let c = id(1);
        let events = vec![
            round(1.0, 0.0, &[(c, 0.0)], &[]),
            // 250 s, 100 of them on worker questions: 430 s to the next
            // pull, which 330 s would have made.
            round(250.0, 100.0, &[(c, 0.0)], &[]),
            round(1.0, 0.0, &[(c, 0.0)], &[]),
            // 400 s, 10 on questions: missed whatever they took.
            round(400.0, 10.0, &[(c, 0.0)], &[]),
            round(1.0, 0.0, &[(c, 0.0)], &[]),
        ];
        let mut t = Turns::default();
        t.add(3, &events);
        assert_eq!(t.gaps_ms, vec![181_000.0, 430_000.0, 181_000.0, 580_000.0]);
        let missed: Vec<(usize, f64, f64, bool)> = t
            .misses
            .iter()
            .map(|m| (m.node, m.gap_ms, m.workers_ms, m.by_workers()))
            .collect();
        assert_eq!(
            missed,
            [
                (3, 430_000.0, 100_000.0, true),
                (3, 580_000.0, 10_000.0, false)
            ]
        );
        assert_eq!(t.by_workers(), 1);
    }

    #[test]
    fn a_community_pulled_last_after_a_round_pulled_it_first_can_miss() {
        let (a, b) = (id(1), id(2));
        // Rounds of 2 minutes, a first and then last: 2 + 3 + 1.9 minutes.
        let events = vec![
            round(120.0, 0.0, &[(a, 0.0), (b, 60.0)], &[]),
            round(120.0, 0.0, &[(b, 0.0), (a, 114.0)], &[]),
        ];
        let mut t = Turns::default();
        t.add(0, &events);
        let missed: Vec<(CommunityId, f64)> =
            t.misses.iter().map(|m| (m.community, m.gap_ms)).collect();
        assert_eq!(missed, [(a, 414_000.0)]);
    }

    #[test]
    fn a_round_that_stops_first_leaves_its_community_out_once() {
        let c = id(1);
        let events = vec![
            round(1.0, 0.0, &[(c, 0.0)], &[]),
            // Stopped on an error before its pull, at 381 s.
            round(200.0, 0.0, &[], &[c]),
            round(5.0, 0.0, &[], &[c]),
            // Stopped before it listed its subscriptions.
            logged(StandingEvent::Round {
                began_ms: 0,
                took_us: S,
                done: false,
                workers_us: 0,
                pulls: Vec::new(),
                not_pulled: Vec::new(),
            }),
            round(1.0, 0.0, &[(c, 0.0)], &[]),
            round(1.0, 0.0, &[(c, 0.0)], &[]),
        ];
        let mut t = Turns::default();
        t.add(0, &events);
        assert_eq!((t.rounds, t.stopped, t.pulls), (6, 3, 3));
        let missed: Vec<(f64, bool)> = t.misses.iter().map(|m| (m.gap_ms, m.left_out)).collect();
        assert_eq!(missed, [(381_000.0, true)]);
        // The pull that ended it: 1 + 180 + 200 + 180 + 5 + 180 + 1 + 180.
        assert_eq!(t.gaps_ms, vec![927_000.0, 181_000.0]);
    }

    #[test]
    fn a_restart_and_a_community_no_longer_active_start_the_count_again() {
        let (a, b) = (id(1), id(2));
        let events = vec![
            round(1.0, 0.0, &[(a, 0.0)], &[]),
            logged(StandingEvent::Stopped { at_ms: 0 }),
            logged(StandingEvent::Started { at_ms: 0 }),
            round(1.0, 0.0, &[(a, 0.0)], &[]),
            // Only b active: a's count ends.
            round(400.0, 0.0, &[(b, 0.0)], &[]),
            round(1.0, 0.0, &[(a, 0.0), (b, 0.5)], &[]),
        ];
        let mut t = Turns::default();
        t.add(0, &events);
        assert_eq!(t.gaps_ms, vec![580_500.0]);
        let missed: Vec<CommunityId> = t.misses.iter().map(|m| m.community).collect();
        assert_eq!(missed, [b]);
    }

    /// A copy as `run_copy` leaves it: one node, Kim, one round and one
    /// test day.
    fn write_copy(dir: &Path, day: i64, log: bool, round_us: u64, cpu_secs: f64, events: u64) {
        let at = copy_at(dir, day, true, log);
        let home = at.join("nodes").join("kim");
        std::fs::create_dir_all(&home).unwrap();
        let line = |v: String| v + "\n";
        let meta = CopyMeta {
            day,
            days: 1,
            ask_workers: true,
            log,
            t0_ms: 0,
            wall_secs: 60,
        };
        std::fs::write(at.join("copy.json"), serde_json::to_string(&meta).unwrap()).unwrap();
        std::fs::write(
            at.join("nodes.json"),
            r#"[{"name":"Kim","community":"c","identity":"i","media":"m","founder":false,"joined_ms":0}]"#,
        )
        .unwrap();
        let round = RoundLine {
            at_ms: 0,
            round_us: vec![round_us],
            workers_us: vec![0],
            asked: 0,
            cut_short: 0,
        };
        std::fs::write(
            at.join("rounds.jsonl"),
            line(serde_json::to_string(&round).unwrap()),
        )
        .unwrap();
        let run = RunDay {
            day,
            wall_secs: 50.0,
            cpu_secs,
            ..RunDay::default()
        };
        std::fs::write(
            at.join("run.jsonl"),
            line(serde_json::to_string(&run).unwrap()),
        )
        .unwrap();
        let today = DayLine {
            day,
            online: true,
            events,
            event_bytes: events * 512,
            ..DayLine::default()
        };
        std::fs::write(
            home.join("days.jsonl"),
            line(serde_json::to_string(&today).unwrap()),
        )
        .unwrap();
        // With the log off, the copy writes no events at all.
        if log {
            std::fs::write(home.join("events.jsonl"), "").unwrap();
        }
    }

    #[test]
    fn the_log_is_set_beside_the_same_copy_without_it() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        write_copy(dir, 10, true, 3_000, 120.0, 100);
        write_copy(dir, 10, false, 2_000, 100.0, 0);
        // A run from before the third copy: day 60 has none.
        write_copy(dir, 60, true, 4_000, 150.0, 200);
        let on = |day| (day, read(dir, day, true, true).unwrap());
        let off = read(dir, 10, true, false).unwrap();
        assert!(off.turns.misses.is_empty() && off.turns.rounds == 0);
        assert_eq!((off.cpu_s, off.events), (Some(100.0), Some(0.0)));
        let mut out = String::new();
        log_on_and_off(&mut out, dir, vec![on(10), on(60)]);
        assert!(
            out.contains("| 10 | on | 1 | 3.0 | 3.0 | 3.0 | 120.0 | 50.0 | 100.0 | 50.0 |"),
            "{out}"
        );
        assert!(
            out.contains("| 10 | off | 1 | 2.0 | 2.0 | 2.0 | 100.0 | 50.0 | 0.0 | 0.0 |"),
            "{out}"
        );
        assert!(out.contains("| 60 | on | 1 | 4.0 |"), "{out}");
        assert!(
            out.contains("Copied as day 10 started, the log on against off: a round +1.0 ms at the median, +1.0 at the 95th percentile and +1.0 at the longest; +20.0 CPU s a test day (+20.0%)."),
            "{out}"
        );
        assert!(
            out.contains("No copy with the log off as days 60 started"),
            "{out}"
        );
        let mut none = String::new();
        log_on_and_off(&mut none, dir, Vec::new());
        assert!(none.contains("No copy with questions on was read."));
    }

    #[test]
    fn a_copys_rounds_are_counted_per_node_and_away_nodes_left_out() {
        let interval = ROUND_MS as u64 * 1000;
        let lines = vec![
            RoundLine {
                at_ms: 0,
                round_us: vec![1_000, 0, 3_000],
                workers_us: vec![200, 0, 0],
                asked: 2,
                cut_short: 0,
            },
            RoundLine {
                at_ms: 1,
                round_us: vec![interval + 1, 2 * interval + 1, 2_000],
                workers_us: vec![500, 100, 0],
                asked: 1,
                cut_short: 1,
            },
        ];
        let r = rounds(&lines);
        assert_eq!(r.count, 5);
        assert_eq!(r.median_ms, Some(3.0));
        assert_eq!(r.asked, 3);
        assert_eq!(r.cut_short, 1);
        assert_eq!((r.over_one, r.over_two), (2, 1));
        assert_eq!(r.workers_max_ms, Some(0.5));
        assert!((r.workers_s - 0.0008).abs() < 1e-12);
        assert_eq!(rounds(&[]), Rounds::default());
        assert_eq!(more(Some(5.0), Some(3.5)), "+1.5");
        assert_eq!(more(None, Some(3.5)), "–");
    }
}
