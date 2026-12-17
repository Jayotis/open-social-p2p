//! Part 5's copied worlds (`docs/testing/p12-standing.md`, part 5), from
//! the files each copy wrote: its `rounds.jsonl`, with each round's wall
//! time for every node and, of that, its time on `worker` questions, and
//! its `copy.json`. Reported, not marked: the part's mark on rounds is for
//! the whole run.

use std::{fmt::Write as _, path::Path};

use super::{CopyMeta, RoundLine, part1::Meta, read_lines};
use crate::hosting::{ROUND_MS, quantile, show};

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

/// One copy, as read: its meta and its rounds, or why it can't be read.
fn read(dir: &Path, day: i64, ask_workers: bool) -> Result<(CopyMeta, Rounds), String> {
    let at = copy_at(dir, day, ask_workers);
    let meta: CopyMeta = std::fs::read_to_string(at.join("copy.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(|| format!("{} has no copy.json: it didn't finish", at.display()))?;
    let lines: Vec<RoundLine> =
        read_lines(&at.join("rounds.jsonl")).map_err(|e| format!("{}: {e:#}", at.display()))?;
    Ok((meta, rounds(&lines)))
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
        "As days {} started, every node stopped in order. From copies of their homes, the world ran {} days apart, twice: with worker questions on and off, on a network of its own, while the world waited. Then every node started again from its own home, and the world went on where it was. A copy takes the same acts at the same rounds as the world did on those days, from the world's own draws: posts by the same authors, of the same sizes and files, and a newcomer joining through the same member, with an identity of its own. A post's text and signature carry its moment, which falls some milliseconds apart in a copy, so a copy's posts have IDs of their own. Round times are the wall time on this machine of every node's round, a node's round each. A node waits {} minutes after each round ends before it starts the next, so every round holds up the next by its own length, and one longer than that keeps the community it pulled first from being pulled again within twice that: a missed turn by the node's own schedule.\n",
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
        "| Copied as day starts | Questions | Node-rounds | Round, median ms | 95th percentile | Longest | Questions asked | On questions, s | Longest on questions, ms | Cut short at the budget | Rounds over 3 minutes | Over 6 minutes | Wall s |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let mut said = Vec::new();
    let mut failed = Vec::new();
    for &day in &meta.copies {
        let mut both = Vec::new();
        for ask_workers in [true, false] {
            match read(dir, day, ask_workers) {
                Ok((m, r)) => {
                    let _ = writeln!(
                        out,
                        "| {day} | {} | {} | {} | {} | {} | {} | {:.1} | {} | {} | {} | {} | {} |",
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
    use super::*;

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
