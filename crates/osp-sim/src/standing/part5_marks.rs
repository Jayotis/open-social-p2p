//! Part 5 (`docs/testing/p12-standing.md`, part 5). Its mark on rounds,
//! judged in parts 1 to 3: each node's `Round` events laid end to end on
//! the node's own schedule, from their wall times, and every gap between
//! two pulls of a community measured; the harness's own schedule
//! (`schedule.jsonl`) reported apart. And its copied worlds, from the
//! files each copy wrote: its `rounds.jsonl`, with each round's wall time
//! for every node and, of that, its time on `worker` questions, its nodes'
//! events and its `copy.json`, reported and not marked.

use std::{collections::BTreeMap, fmt::Write as _, path::Path};

use osp_node::community::{Logged, StandingEvent};
use osp_proto::community::CommunityId;

use super::{
    CopyMeta, NodeInfo, RoundLine, ScheduleLine, part1::Meta, part1_marks::Inputs, read_events,
    read_lines,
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

/// A copy's directory under the run's.
pub fn copy_at(dir: &Path, day: i64, ask_workers: bool) -> std::path::PathBuf {
    dir.join("copies").join(format!(
        "day-{day:03}-{}",
        if ask_workers { "on" } else { "off" }
    ))
}

/// What one copy's rounds came to, over every node's rounds in it.
#[derive(Debug, Default, PartialEq)]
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

/// One copy, as read: its meta, its rounds and its nodes' turns, or why it
/// can't be read.
fn read(dir: &Path, day: i64, ask_workers: bool) -> Result<(CopyMeta, Rounds, Turns), String> {
    let at = copy_at(dir, day, ask_workers);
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
    for (i, n) in nodes.iter().enumerate() {
        let path = at
            .join("nodes")
            .join(n.name.to_lowercase())
            .join("events.jsonl");
        let (events, _) = read_events(&path).map_err(|e| format!("{e:#}"))?;
        turns.add(i, &events);
    }
    Ok((meta, rounds(&lines), turns))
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
        "As days {} started, every node stopped in order. From copies of their homes, the world ran {} days apart, twice: with worker questions on and off, on a network of its own, while the world waited. Then every node started again from its own home, and the world went on where it was. A copy takes the same acts at the same rounds as the world did on those days, from the world's own draws: posts by the same authors, of the same sizes and files, and a newcomer joining through the same member, with an identity of its own. A post's text and signature carry its moment, which falls some milliseconds apart in a copy, so a copy's posts have IDs of their own. Round times are the wall time on this machine of every node's round, a node's round each. A node waits {} minutes after each round ends before it starts the next, so every round holds up the next by its own length. Missed turns are counted as for the mark, from the copy's nodes' own rounds.\n",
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
    for &day in &meta.copies {
        let mut both = Vec::new();
        for ask_workers in [true, false] {
            match read(dir, day, ask_workers) {
                Ok((m, r, t)) => {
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
                    both.push(r);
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
