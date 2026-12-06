//! Part 1's diagnostic (`notes/p12-4.6-diagnostic-plan.md`): what the
//! nodes' community rounds did, from the counters each node keeps
//! (`Node::community_diag`), summed by hour into `hours.jsonl`; the
//! potential peers excluded, each with the causes of its failed tries, in
//! `exclusions.jsonl`; the peer tables and the database by day; and CPU
//! profiles of chosen hours with `perf`. `section` reports them by day.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    path::{Path, PathBuf},
    process::{Child, Command},
};

use osp_node::community::{ByReferral, CommunityDiag, Phase, Place, TryFailure};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use super::growth::{Day, Hour};

/// The peer tables of the nodes online at an hour's end, summed.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct PeerTables {
    pub nodes: usize,
    pub reachable: usize,
    pub potential: usize,
    /// Nodes whose potential peers for the community were full (32).
    pub potential_full: usize,
}

/// A potential peer one node excluded, as the harness saw it then.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExclusionSeen {
    pub hour: i64,
    /// The node that excluded it, and the excluded node, by number (`None`:
    /// not one of the run's nodes, such as a sampling node).
    pub by: usize,
    pub peer: Option<usize>,
    /// Whether the excluded node was online when its last try failed.
    /// Every node in this run is honest.
    pub online: bool,
    pub failures: Vec<TryFailure>,
}

/// Seconds of each hour profiled: 10 minutes of wall time from its start.
const PERF_SECS: u32 = 600;

/// Starts `perf record` on this process for `PERF_SECS`, into
/// `dir/perf-h<hour>.data`. If perf can't start, says so and the run goes
/// on without the profile.
pub fn start_perf(dir: &Path, hour: i64) -> Option<Child> {
    let out: PathBuf = dir.join(format!("perf-h{hour}.data"));
    let log = match std::fs::File::create(dir.join(format!("perf-h{hour}.log"))) {
        Ok(f) => std::process::Stdio::from(f),
        Err(_) => std::process::Stdio::null(),
    };
    // User space only, call chains by frame pointer (the binary is built
    // with them): with `perf_event_paranoid` 2, kernel samples and kernel
    // call chains are refused, and `-g` alone asks for both.
    let started = Command::new("perf")
        .args(["record", "-e", "cycles:u", "-F", "99"])
        .args(["--call-graph", "fp", "--user-callchains", "-p"])
        .arg(std::process::id().to_string())
        .arg("-o")
        .arg(&out)
        .args(["--", "sleep", &PERF_SECS.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(log)
        .spawn();
    match started {
        Ok(child) => {
            info!(hour, out = %out.display(), "perf profile started");
            Some(child)
        }
        Err(e) => {
            warn!(hour, "perf didn't start, no profile for this hour: {e}");
            None
        }
    }
}

/// Stops the profiles still being written at the run's end (perf writes
/// what it has on an interrupt), waits for each, and says how it ended.
pub fn finish_perf(children: Vec<(i64, Child)>) {
    for (hour, mut child) in children {
        if matches!(child.try_wait(), Ok(None)) {
            let _ = Command::new("kill")
                .args(["-INT", &child.id().to_string()])
                .status();
        }
        match child.wait() {
            Ok(status) if status.success() => info!(hour, "perf profile written"),
            Ok(status) => warn!(hour, %status, "perf ended with a failure"),
            Err(e) => warn!(hour, "perf: {e}"),
        }
    }
}

/// The diagnostic counters of one day's hours, summed.
fn day_diag(hours: &[Hour], day: i64) -> (CommunityDiag, usize, f64) {
    let mut d = CommunityDiag::default();
    let (mut rounds, mut cpu) = (0, 0.0);
    for h in hours.iter().filter(|h| h.hour / 24 == day) {
        d = d.plus(&h.diag);
        rounds += h.rounds;
        cpu += h.cpu_secs;
    }
    (d, rounds, cpu)
}

fn per(a: u64, b: u64) -> f64 {
    a as f64 / b.max(1) as f64
}

/// The "Diagnostic" section of part 1's report.
pub fn section(hours: &[Hour], days: &[Day], exclusions: &[ExclusionSeen]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "\n## Diagnostic\n");
    if hours.iter().all(|h| h.diag == CommunityDiag::default()) {
        let _ = writeln!(out, "No diagnostic counters in this run's hours.");
        return out;
    }
    let last_day = hours.last().map_or(0, |h| h.hour / 24);
    let all_days: Vec<i64> = (0..=last_day).collect();
    let by_day: Vec<(i64, CommunityDiag, usize, f64)> = all_days
        .iter()
        .map(|&d| {
            let (x, r, c) = day_diag(hours, d);
            (d, x, r, c)
        })
        .collect();

    let _ = writeln!(
        out,
        "### Round cost\n\nCPU is the process's, over the day's node rounds. Phase times are wall time inside a node's round, while every node online runs its round at once, so they include waiting for the others: read them for growth by day and for each phase's share, not as CPU.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Rounds | CPU a round (ms) | Round (ms) | Max round (s) | Expire | Fit room | Forget quiet | Pull places | Survey copies | Standing | Owner | Fetch files | Releases |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(14));
    for (d, x, rounds, cpu) in &by_day {
        let p = &x.phases;
        let n = p.round.count;
        let a = |q: &Phase| format!("{:.1}", q.micros as f64 / 1000.0 / n.max(1) as f64);
        let _ = writeln!(
            out,
            "| {d} | {rounds} | {:.1} | {} | {:.1} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            1000.0 * cpu / (*rounds).max(1) as f64,
            a(&p.round),
            p.round.max_micros as f64 / 1e6,
            a(&p.expire),
            a(&p.fit_room),
            a(&p.forget_quiet),
            a(&p.pull_places),
            a(&p.survey_copies),
            a(&p.standing),
            a(&p.owner),
            a(&p.fetch_files),
            a(&p.releases),
        );
    }

    let _ = writeln!(
        out,
        "\n### Introductions and referrals\n\nCounted where they were received: taken, or dropped by reason. Asks are a node's asks of its reachable peers for referrals.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Introductions: taken / known / excluded / too many / full / not subscribed | Referrals: taken / known / excluded / too many / full / not subscribed | Asks | Answered | Empty | Failed | Referrals a answer |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(8));
    for (d, x, _, _) in &by_day {
        let r = |b: &ByReferral| {
            format!(
                "{} / {} / {} / {} / {} / {}",
                b.taken, b.known, b.excluded, b.too_many, b.full, b.not_subscribed
            )
        };
        let a = &x.asks;
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} | {} | {} | {} | {:.1} |",
            r(&x.introductions),
            r(&x.referrals),
            a.asked,
            a.answered,
            a.empty,
            a.failed,
            per(a.referrals, a.answered)
        );
    }

    let _ = writeln!(
        out,
        "\n### Tries of potential peers\n\nEach try's outcome. \"None left\": a try passed over as the node's tries for the day were used up. An exclusion is the failure that spent the last of 3 tries.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Tried | None left | Served | Connect timeout | Connect error | Request failed | Answered, nothing new | Excluded | Of them online |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(10));
    for (d, x, _, _) in &by_day {
        let t = &x.tries;
        let online = exclusions
            .iter()
            .filter(|e| e.hour / 24 == *d && e.online)
            .count();
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} | {} | {} | {} | {} | {} | {online} |",
            t.attempted,
            t.none_left,
            t.served,
            t.connect_timeout,
            t.connect_error,
            t.request_failed,
            t.unserved,
            t.excluded
        );
    }
    exclusion_causes(&mut out, exclusions);

    let _ = writeln!(
        out,
        "\n### Places\n\nEach pull at a round's places (ADR 0047 §4.2): attempts, answers, answers with a record stored, and records stored. A fallback is a place whose kind had no one, given to a reachable peer.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Partner | Reachable, not worked with | Potential | Fallback |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(5));
    for (d, x, _, _) in &by_day {
        let p = |q: &Place| {
            format!(
                "{} / {} / {} / {}",
                q.attempts, q.answered, q.served, q.records
            )
        };
        let pl = &x.places;
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} | {} |",
            p(&pl.partner),
            p(&pl.unworked),
            p(&pl.potential),
            p(&pl.fallback)
        );
    }

    let _ = writeln!(
        out,
        "\n### Fetches and `have`\n\nA repeat is a `have` answer the same as that peer's last answer to the same files.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Picked | Already held | No peers | Started | Done | Failed | Stopped | Sources a download | `have` asked | Answered | Failed | Files asked | Files held | Repeats |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(15));
    for (d, x, _, _) in &by_day {
        let (f, h) = (&x.fetches, &x.haves);
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} | {} | {} | {} | {} | {:.1} | {} | {} | {} | {} | {} | {} |",
            f.picked,
            f.already_held,
            f.no_peers,
            f.started,
            f.done,
            f.failed,
            f.stopped,
            per(f.sources, f.started),
            h.asked,
            h.answered,
            h.failed,
            h.files_asked,
            h.files_held,
            h.repeats
        );
    }

    let _ = writeln!(
        out,
        "\n### Connections\n\nBy kind: attempts, done, timed out, errored; then those done by time to connect (under 10 ms / 100 ms / 1 s / over), the mean, and the most since the start.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Kind | Attempts | Done | Timed out | Errored | <10 ms / <100 ms / <1 s / more | Mean (ms) | Max (ms) |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(9));
    for (d, x, _, _) in &by_day {
        for (kind, c) in [
            ("pull", &x.conns.pull),
            ("have", &x.conns.have),
            ("referral", &x.conns.referral),
        ] {
            let _ = writeln!(
                out,
                "| {d} | {kind} | {} | {} | {} | {} | {} / {} / {} / {} | {:.1} | {} |",
                c.attempts,
                c.done,
                c.timed_out,
                c.errored,
                c.under_10ms,
                c.under_100ms,
                c.under_1s,
                c.over_1s,
                per(c.connect_ms, c.done),
                c.max_connect_ms
            );
        }
    }

    let _ = writeln!(
        out,
        "\n### Peer tables and the database\n\nPeer tables: the nodes online at the day's last hour, a node's mean. Database: the sampled homes' mean rows in the largest community tables, and the database file.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Reachable | Potential | Nodes with potential full | Database (MiB) | Largest tables (rows) |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(6));
    for day in days {
        let t = hours
            .iter()
            .rfind(|h| h.hour / 24 == day.day)
            .map(|h| h.peer_tables)
            .unwrap_or_default();
        let mut largest: Vec<(&String, &u64)> = day.db_rows.iter().collect();
        largest.sort_by(|a, b| b.1.cmp(a.1));
        let largest: Vec<String> = largest
            .iter()
            .take(5)
            .map(|(n, r)| format!("{n} {r}"))
            .collect();
        let _ = writeln!(
            out,
            "| {} | {:.1} | {:.1} | {} | {:.1} | {} |",
            day.day,
            t.reachable as f64 / t.nodes.max(1) as f64,
            t.potential as f64 / t.nodes.max(1) as f64,
            t.potential_full,
            day.db_bytes as f64 / (1 << 20) as f64,
            largest.join(", ")
        );
    }
    out
}

/// Exclusions by the causes of their failed tries.
fn exclusion_causes(out: &mut String, exclusions: &[ExclusionSeen]) {
    if exclusions.is_empty() {
        let _ = writeln!(out, "\nNo potential peer was excluded.");
        return;
    }
    let mut by: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for e in exclusions {
        let key = e
            .failures
            .iter()
            .map(|f| format!("{f:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        let v = by.entry(key).or_default();
        v.0 += 1;
        v.1 += usize::from(e.online);
    }
    let _ = writeln!(
        out,
        "\nExclusions by their tries' failures, as the excluding node saw them (every node is honest):\n\n| Failures | Exclusions | Of them online |\n| --- | --- | --- |"
    );
    let mut rows: Vec<_> = by.into_iter().collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1.0));
    for (k, (n, online)) in rows {
        let _ = writeln!(out, "| {k} | {n} | {online} |");
    }
}
