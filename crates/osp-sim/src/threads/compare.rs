//! A world beside its control (`docs/testing/p12-threads.md`, world C):
//! the same seed and the same honest nodes, with and without Mallory's.
//!
//! Two runs of a world aren't the same records: each draws its nodes'
//! identities afresh, and what its witnesses and vouchers sign depends
//! on when each node's round came. So nothing here is compared record
//! by record. Each mark's verdict stands beside the control's, and each
//! day's figures over the subscribers' nodes: what the essential records
//! take, what discussion takes, what a round cost.

use std::{collections::BTreeMap, fmt::Write, path::Path};

use anyhow::{Context, Result};

use super::{
    NodeInfo, Role,
    marks::{self, Judged, Options, Verdict},
    seen::DayLine,
};
use crate::{
    hosting::{fails, growth::Saved, quantile},
    standing::read_lines,
};

/// A day over a run's subscribers' nodes.
#[derive(Default)]
struct Day {
    essential: Vec<f64>,
    discussion: Vec<f64>,
    rounds: u64,
    round_ms: u64,
    round_ms_max: u64,
    fetched: u64,
    stored: u64,
    pending_most: u64,
    /// Bytes the nodes' pulls received: discussion's lists and paths,
    /// and the answers that carry records.
    lists_bytes: u64,
    records_bytes: u64,
}

fn days_of(dir: &Path) -> Result<BTreeMap<i64, Day>> {
    let nodes: Vec<NodeInfo> = serde_json::from_slice(
        &std::fs::read(dir.join("nodes.json"))
            .with_context(|| dir.join("nodes.json").display().to_string())?,
    )?;
    let mut days: BTreeMap<i64, Day> = BTreeMap::new();
    for n in nodes.iter().filter(|n| n.role != Role::Visitor) {
        let path = dir
            .join("nodes")
            .join(n.name.to_lowercase())
            .join("days.jsonl");
        if !path.exists() {
            continue;
        }
        for line in read_lines::<DayLine>(&path)?
            .into_iter()
            .filter(|l| !l.start)
        {
            let d = days.entry(line.day).or_default();
            d.rounds += line.rounds;
            d.round_ms += line.round_ms;
            d.round_ms_max = d.round_ms_max.max(line.round_ms_max);
            d.fetched += line.pulled.fetched;
            d.stored += line.pulled.stored;
            d.pending_most = d.pending_most.max(line.pending_most.0);
            d.lists_bytes += line.received.discussion_list_bytes + line.received.path_bytes;
            d.records_bytes += line.received.get_bytes;
            for c in &line.communities {
                d.essential.push(c.essential_bytes as f64);
                d.discussion.push(c.discussion_bytes as f64);
            }
        }
    }
    Ok(days)
}

fn word(v: Verdict) -> &'static str {
    match v {
        Verdict::Met => "met",
        Verdict::Missed => "missed",
        Verdict::NotJudged => "not judged",
        Verdict::Inconclusive => "inconclusive",
    }
}

/// World D's files beside its control's: what the world under the talk
/// saved, a folder up from each. None for a world that is no layer.
fn files_beside(run: &Path, control: &Path) -> Result<Option<String>> {
    let saved = |dir: &Path| -> Result<Option<Saved>> {
        let path = match dir.canonicalize()?.parent() {
            Some(up) if dir.ends_with("threads") => up.join("saved.json"),
            _ => return Ok(None),
        };
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path)?;
        Ok(Some(
            serde_json::from_str(&text).with_context(|| path.display().to_string())?,
        ))
    };
    Ok(saved(run)?
        .zip(saved(control)?)
        .map(|(run, control)| fails::new_posts_beside(&run, &control)))
}

/// The run at `run` beside its control at `control`, as a report.
pub fn compare(run: &Path, control: &Path) -> Result<String> {
    let judge = |dir: &Path| -> Result<Judged> { marks::judge(dir, Options::default()) };
    let (with, without) = (judge(run)?, judge(control)?);
    let mut o = String::new();
    writeln!(o, "# A world beside its control")?;
    writeln!(o)?;
    writeln!(
        o,
        "The world at `{}`, the control at `{}`. The two are not the same records (each run draws its identities afresh), so each day's figures are compared over the subscribers' nodes, not record by record.",
        run.display(),
        control.display()
    )?;
    writeln!(o)?;
    writeln!(o, "## Marks")?;
    writeln!(o)?;
    writeln!(
        o,
        "| Mark | The world | Judged | Missed | The control | Judged | Missed |"
    )?;
    writeln!(o, "|---|---|---:|---:|---|---:|---:|")?;
    for m in &with.marks {
        let c = without.mark(&m.key);
        writeln!(
            o,
            "| {} | {} | {} | {} | {} | {} | {} |",
            m.key,
            word(m.verdict),
            m.judged,
            m.failed,
            c.map_or("", |c| word(c.verdict)),
            c.map_or(0, |c| c.judged),
            c.map_or(0, |c| c.failed)
        )?;
    }
    writeln!(o)?;
    if let Some(files) = files_beside(run, control)? {
        writeln!(o, "## New posts' files (world D)")?;
        writeln!(o)?;
        writeln!(o, "{files}")?;
    }
    writeln!(o, "## Records signed")?;
    writeln!(o)?;
    writeln!(o, "| | The world | The control |")?;
    writeln!(o, "|---|---:|---:|")?;
    for (key, what) in [
        ("did_replied", "Replies the owners wrote"),
        ("records_reply", "Reply records any node held"),
        ("records_placement", "Placements"),
        ("records_receipt", "Receipts"),
        ("records_membership_voucher", "Membership vouchers"),
        ("records_participation", "Declarations"),
        ("flood_records", "Reactions Mallory's nodes held"),
    ] {
        let n = |j: &Judged| j.counts.get(key).copied().unwrap_or(0);
        writeln!(o, "| {what} | {} | {} |", n(&with), n(&without))?;
    }
    writeln!(o)?;
    writeln!(o, "## Each day, over the subscribers' nodes")?;
    writeln!(o)?;
    writeln!(
        o,
        "Essential records and discussion: the median node's bytes at the day's end. A round: its mean and its longest, in wall time. Fetched and stored: records, over all nodes. Received: what the nodes' pulls received in discussion's lists and paths, and in the answers that carry records, in KiB over all nodes. The control's figure follows each after a slash."
    )?;
    writeln!(o)?;
    writeln!(
        o,
        "| Day | Essential | Discussion | A round, ms | Longest, ms | Fetched | Stored | Most waiting on a node | Received: discussion's lists and paths, KiB | Records, KiB |"
    )?;
    writeln!(o, "|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|")?;
    let (a, b) = (days_of(run)?, days_of(control)?);
    let none = Day::default();
    for (day, d) in &a {
        let c = b.get(day).unwrap_or(&none);
        let mid = |v: &[f64]| {
            let mut v = v.to_vec();
            v.sort_by(f64::total_cmp);
            quantile(&v, 0.5).unwrap_or(0.0) as u64
        };
        let mean = |d: &Day| d.round_ms.checked_div(d.rounds).unwrap_or(0);
        writeln!(
            o,
            "| {day} | {} / {} | {} / {} | {} / {} | {} / {} | {} / {} | {} / {} | {} / {} | {} / {} | {} / {} |",
            mid(&d.essential),
            mid(&c.essential),
            mid(&d.discussion),
            mid(&c.discussion),
            mean(d),
            mean(c),
            d.round_ms_max,
            c.round_ms_max,
            d.fetched,
            c.fetched,
            d.stored,
            c.stored,
            d.pending_most,
            c.pending_most,
            d.lists_bytes / 1024,
            c.lists_bytes / 1024,
            d.records_bytes / 1024,
            c.records_bytes / 1024
        )?;
    }
    writeln!(o)?;
    writeln!(
        o,
        "Not marked here: that essential bytes are the control's to the byte. The plan asks it of nodes that hold the same essential records, and two runs don't make the same ones. What the flood adds to them is read from the table: the flood's records are discussion, and a day on which the essential column leaves the control's by more than the calm days do is to be looked into."
    )?;
    Ok(o)
}
