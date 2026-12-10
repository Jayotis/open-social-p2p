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

use osp_node::community::{AttemptsByOutcome, ByReferral, CommunityDiag, Phase, Place, TryFailure};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use super::growth::{Day, FULL_DAY_H, Hour, Newcomer, Saved};
use super::{estimates, graph, selection};

/// The peer tables of the nodes online at an hour's end, summed.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct PeerTables {
    pub nodes: usize,
    pub reachable: usize,
    pub potential: usize,
    /// Nodes whose potential peers for the community were full (32).
    pub potential_full: usize,
    /// Nodes with Alice among their reachable peers.
    #[serde(default)]
    pub alice: usize,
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
pub fn section(hours: &[Hour], saved: &Saved) -> String {
    let (days, exclusions, newcomers) = (&saved.days_seen, &saved.exclusions, &saved.newcomers);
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
        "\n### Introductions and referrals\n\nCounted where they were received: taken, or dropped by reason. Asks are a node's asks of its reachable peers for referrals, retries among them: after an unsuccessful ask (empty, failed or out of time), at least an hour apart, up to 6 a peer in a rolling day and 64 on the node. Not asked: an ask that was due but passed over as those were spent.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Introductions: taken / known / excluded / too many / full / not subscribed | Referrals: taken / known / excluded / too many / full / not subscribed | Asks | Answered | Empty | Failed | Referrals a answer | Retries / with a referral | Not asked: peer's retries / node's spent |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(10));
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
            "| {d} | {} | {} | {} | {} | {} | {} | {:.1} | {} / {} | {} / {} |",
            r(&x.introductions),
            r(&x.referrals),
            a.asked,
            a.answered,
            a.empty,
            a.failed,
            per(a.referrals, a.answered),
            a.retries,
            a.retries_referred,
            a.spent,
            a.no_allowance
        );
    }

    referral_retries(&mut out, &by_day, days, newcomers);
    let diag_by_day: Vec<(i64, CommunityDiag)> =
        by_day.iter().map(|(d, x, _, _)| (*d, *x)).collect();
    graph::introductions_sent(&mut out, &diag_by_day, hours);
    graph::graph_section(&mut out, days);

    let _ = writeln!(
        out,
        "\n### Tries of potential peers\n\nEach try's outcome. \"None left\": a try passed over as the node's tries for the day were used up. Busy: it answered busy, which spends a try but never counts toward an exclusion (ADR 0047 §4.2, busy peers). An exclusion is the failure that spent the last of 3 tries, none of them busy; dropped: the last of 3 with a busy one among them, let go with no exclusion.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Tried | None left | Served | Connect timeout | Connect error | Request failed | Answered, nothing new | Busy | Excluded | Of them online | Dropped, not excluded |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(12));
    for (d, x, _, _) in &by_day {
        let t = &x.tries;
        let online = exclusions
            .iter()
            .filter(|e| e.hour / 24 == *d && e.online)
            .count();
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {online} | {} |",
            t.attempted,
            t.none_left,
            t.served,
            t.connect_timeout,
            t.connect_error,
            t.request_failed,
            t.unserved,
            t.busy,
            t.excluded,
            x.busy.dropped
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

    fetch_failures(&mut out, &by_day);
    fetch_sources(&mut out, &by_day);
    selection::sources_section(&mut out, &diag_by_day);
    picks(&mut out, days);
    estimates::picks_by_age(&mut out, days);
    piece_checks(&mut out, &by_day, days);
    estimates::allowance_by_day(&mut out, &diag_by_day);
    estimates::by_hour(&mut out, hours, saved.hour0_ms);
    busy_peers(&mut out, &by_day, days);
    newcomers_first_day(&mut out, newcomers, exclusions);
    selection::alice_section(&mut out, days, hours);
    selection::introductions_section(&mut out, &saved.intro_days, &saved.saturated, newcomers);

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
            ("profile", &x.conns.profile),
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

type ByDay = [(i64, CommunityDiag, usize, f64)];

/// One measure of a group of newcomers: from their counters, the
/// introductions they sent, and others' exclusions of them.
type Measure = fn(&CommunityDiag, &ByReferral, u64) -> u64;

/// Why fetches failed, a fetch at a time, and how each endpoint asked in
/// a fetch answered.
fn fetch_failures(out: &mut String, by_day: &ByDay) {
    let _ = writeln!(
        out,
        "\n### Why fetches failed\n\nA fetch is one file asked of the reachable peers offered, one after another; it fails once each was asked and none sent it, or for a reason before any is asked. Refused: the owner blocked it or the hide list holds it.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Failed | Refused | No sources | No room | Busy | None sent | Timed out | Oversized | Other |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(10));
    for (d, x, _, _) in by_day {
        let f = &x.fetch_failures;
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            x.fetches.failed,
            f.refused,
            f.no_sources,
            f.no_room,
            f.busy,
            f.none_sent,
            f.timed_out,
            f.oversized,
            f.other
        );
    }
    let _ = writeln!(
        out,
        "\n### Endpoint attempts of fetches\n\nEach endpoint asked within a fetch, by how it answered, apart for fetches done and fetches failed. Not hosting: it said it doesn't have the file. Failed: a dropped connection, an error, nothing sent for a while, or out of time. Not tried: this node's own connection limits.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Fetch | Attempts | A fetch | Completed | Not hosting | Unreachable | Busy | Failed | Handed on | Bad data | Stopped | Not tried |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(13));
    for (d, x, _, _) in by_day {
        for (kind, a, fetches) in [
            ("done", &x.fetch_attempts.of_done, x.fetches.done),
            ("failed", &x.fetch_attempts.of_failed, x.fetches.failed),
        ] {
            let n = attempts(a);
            let _ = writeln!(
                out,
                "| {d} | {kind} | {n} | {:.1} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                per(n, fetches),
                a.completed,
                a.not_hosting,
                a.unreachable,
                a.busy,
                a.failed,
                a.handed_on,
                a.bad_data,
                a.stopped,
                a.not_tried
            );
        }
    }
}

/// Fetch attempts by what the fetching node knew of each source, failed
/// fetches by their best source and by the sources offered (P12 4.6
/// trace).
fn fetch_sources(out: &mut String, by_day: &ByDay) {
    if by_day
        .iter()
        .all(|(_, x, _, _)| x.fetch_sources == Default::default())
    {
        return;
    }
    let _ = writeln!(
        out,
        "\n### Sources of fetches, by what the node knew\n\nEach endpoint asked within a fetch, by the latest the fetching node had heard of its copy of the file as the fetch started: confirmed in the last 7 days (a piece checked, or part of a checked download sent), claimed in a `have` answer in the last hour, claimed earlier, said it doesn't hold it (a `have` answer without it, a piece check or a fetch attempt), or nothing heard. A cell is attempts / completed / not hosting.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Fetch | Confirmed | Claimed, last hour | Claimed earlier | Said no | Nothing heard |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(7));
    let cell =
        |a: &AttemptsByOutcome| format!("{} / {} / {}", attempts(a), a.completed, a.not_hosting);
    for (d, x, _, _) in by_day {
        let f = &x.fetch_sources;
        for (kind, b) in [("done", &f.of_done), ("failed", &f.of_failed)] {
            let _ = writeln!(
                out,
                "| {d} | {kind} | {} | {} | {} | {} | {} |",
                cell(&b.confirmed),
                cell(&b.claimed_lately),
                cell(&b.claimed_earlier),
                cell(&b.said_no),
                cell(&b.unknown)
            );
        }
    }
    let _ = writeln!(
        out,
        "\nFailed fetches by the best of the sources they were offered, and by how many they were offered.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Failed | Best confirmed | Claimed, last hour | Claimed earlier | Said no | Nothing heard | Offered 1 / 2–3 / 4–7 / 8–15 / 16+ | Evidence not kept |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(9));
    for (d, x, _, _) in by_day {
        let (b, n) = (
            &x.fetch_sources.failed_best,
            &x.fetch_sources.failed_by_sources,
        );
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} | {} | {} | {} | {} / {} / {} / {} / {} | {} |",
            x.fetches.failed,
            b.confirmed,
            b.claimed_lately,
            b.claimed_earlier,
            b.said_no,
            b.unknown,
            n.one,
            n.two_or_three,
            n.four_to_seven,
            n.eight_to_fifteen,
            n.more,
            x.fetch_sources.evidence_dropped
        );
    }
}

/// Files picked to fetch, against the copies the picker had confirmed and
/// who actually held them, and picks of the same file again.
fn picks(out: &mut String, days: &[Day]) {
    if days.iter().all(|d| d.decisions.picks_seen.pairs == 0) {
        return;
    }
    let _ = writeln!(
        out,
        "\n### Files picked to fetch\n\nEach pick of a file to fetch, by the copies the picking node had confirmed elsewhere (it fetches those under 3), and by the nodes other than it holding the file online at the last hour's end. Posted since: a file posted after the last hour's end, not yet counted. Again: picks of a file the same node had already picked that day, by its holders. Pairs: node and file pairs picked in the day.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Picks | Confirmed 0 / 1 / 2 | Held online by 0 / 1–2 / 3–9 / 10–49 / 50+ | Posted since | Again, by the same | Pairs | Most picks of a pair | Pairs picked 10+ times |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(9));
    for d in days {
        let p = &d.decisions.picks_seen;
        let join = |a: &[usize]| {
            a.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" / ")
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            d.day,
            p.by_confirmed.iter().sum::<usize>(),
            join(&p.by_confirmed),
            join(&p.by_holders),
            p.posted_since,
            join(&p.again_by_holders),
            p.pairs,
            p.most,
            p.pairs_10
        );
    }
}

/// Piece checks of community copies, and where the unreachable ones
/// stopped.
fn piece_checks(out: &mut String, by_day: &ByDay, days: &[Day]) {
    if by_day
        .iter()
        .all(|(_, x, _, _)| x.piece_checks == Default::default())
    {
        return;
    }
    let _ = writeln!(
        out,
        "\n### Piece checks\n\nEstimating and releasing checks of community copies, by how they ended. Unreachable ones by where they stopped: connecting, asking (opening a stream and sending the request), or waiting for the answer and reading it; out of time there, or failed otherwise. Unreachable, peer online: the harness's count of unreachable checks of a peer online then, however they stopped (the Cost section's \"unreachable with the peer online\"; reports before 2026-12-07 called it \"timed out against a peer online\", though it counts every unreachable check, timed out or not).\n"
    );
    let _ = writeln!(
        out,
        "| Day | Checks | Passed | Bad data | Not held | Busy | Out of time connecting / asking / answering | Failed connecting / later | Unreachable, peer online |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(9));
    for (d, x, _, _) in by_day {
        let c = &x.piece_checks;
        let all = c.passed
            + c.bad_data
            + c.not_held
            + c.busy
            + c.timed_out_connecting
            + c.timed_out_asking
            + c.timed_out_answering
            + c.failed_connecting
            + c.failed_later;
        let online = days
            .iter()
            .find(|day| day.day == *d)
            .map_or(0, |day| day.decisions.checks_timed_out_online);
        let _ = writeln!(
            out,
            "| {d} | {all} | {} | {} | {} | {} | {} / {} / {} | {} / {} | {online} |",
            c.passed,
            c.bad_data,
            c.not_held,
            c.busy,
            c.timed_out_connecting,
            c.timed_out_asking,
            c.timed_out_answering,
            c.failed_connecting,
            c.failed_later
        );
    }
    if days.iter().all(|d| {
        d.decisions.checks_online_stopped.is_empty() && d.decisions.checks_away_stopped.is_empty()
    }) {
        return;
    }
    let _ = writeln!(
        out,
        "\nUnreachable checks by where they stopped, of a peer online then / of one away (from the checks' own records), and the innermost causes of those of a peer online, the commonest first.\n"
    );
    let stops = [
        "out of time connecting",
        "out of time asking",
        "out of time answering",
        "failed connecting",
        "failed later",
    ];
    let _ = writeln!(
        out,
        "| Day | Out of time connecting | Asking | Answering | Failed connecting | Failed later | Causes, peer online |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(7));
    for d in days {
        let x = &d.decisions;
        let cells: Vec<String> = stops
            .iter()
            .map(|k| {
                format!(
                    "{} / {}",
                    x.checks_online_stopped.get(*k).copied().unwrap_or(0),
                    x.checks_away_stopped.get(*k).copied().unwrap_or(0)
                )
            })
            .collect();
        let mut causes: Vec<(&String, &usize)> = x.checks_online_causes.iter().collect();
        causes.sort_by(|a, b| b.1.cmp(a.1));
        let causes: Vec<String> = causes
            .iter()
            .take(3)
            .map(|(c, n)| format!("{n}: {}", c.replace('|', "/")))
            .collect();
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            d.day,
            cells.join(" | "),
            causes.join("; ")
        );
    }
    check_closures(out, days);
}

/// Unreachable checks that failed after connecting, by how their
/// connection had closed: whether a busy close can still be missed (run
/// D's checks that ended "closed" with the peer online).
fn check_closures(out: &mut String, days: &[Day]) {
    if days.iter().all(|d| {
        d.decisions.checks_online_closed.is_empty() && d.decisions.checks_away_closed.is_empty()
    }) {
        return;
    }
    let _ = writeln!(
        out,
        "\nUnreachable checks that failed after connecting, by how their connection had closed, of a peer online then / of one away: still open when the check failed; closed already when the connection pool handed it over, by the reason showing then (a connection keeps only its last); or closed during the check, by the first reason heard. A reason is the peer's busy close (heard as busy, so a count here is one missed), another close by the peer, one by this node, or otherwise (out of time, reset).\n"
    );
    let kinds = ["busy", "by the peer", "by this node", "otherwise"];
    let _ = writeln!(
        out,
        "| Day | Still open | Closed before handed over: busy; by the peer; by this node; otherwise | Closed during: busy; by the peer; by this node; otherwise |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(4));
    for d in days {
        let x = &d.decisions;
        let n = |k: &str| {
            format!(
                "{} / {}",
                x.checks_online_closed.get(k).copied().unwrap_or(0),
                x.checks_away_closed.get(k).copied().unwrap_or(0)
            )
        };
        let of = |when: &str| {
            kinds
                .iter()
                .map(|k| n(&format!("closed {when}: {k}")))
                .collect::<Vec<_>>()
                .join("; ")
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            d.day,
            n("still open"),
            of("before handed over"),
            of("during")
        );
    }
}

/// Referral retries (ADR 0047 §4.2, amended 2026-12-07): whether the
/// node's 64 a day are enough.
fn referral_retries(
    out: &mut String,
    by_day: &ByDay,
    days: &[Day],
    newcomers: &BTreeMap<usize, Newcomer>,
) {
    if by_day
        .iter()
        .all(|(_, x, _, _)| x.asks.retries == 0 && x.asks.spent == 0)
    {
        return;
    }
    let _ = writeln!(
        out,
        "\n### Referral retries\n\nRetries by number (1 to 6) and those answered with a referral; the first referral after unsuccessful asks, by how long after the first of them; retries and asks passed over as the node's 64 were spent, for a community subscribed less than a day before (new) and in all; and the nodes that passed over an ask in the day as the node's retries, or a peer's 6, were spent.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Retries 1 / 2 / 3 / 4 / 5 / 6 | With a referral 1 / 2 / 3 / 4 / 5 / 6 | Referral within 1 h / 2 h / 6 h / 24 h | Mean wait (h) | Retries: new / all | Not asked, node's spent: new / all | Nodes out of the node's | Nodes that spent a peer's |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(9));
    let join = |a: &[u64]| {
        a.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" / ")
    };
    for (d, x, _, _) in by_day {
        let (a, b) = (&x.asks, &x.asks.by_retry);
        let waited: u64 = b.waited.iter().sum();
        let day = days.iter().find(|day| day.day == *d);
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} | {:.1} | {} / {} | {} / {} | {} | {} |",
            join(&b.asked),
            join(&b.referred),
            join(&b.waited),
            per(b.waited_ms, waited) / 3.6e6,
            b.retries_new,
            a.retries,
            b.no_allowance_new,
            a.no_allowance,
            day.map_or(0, |d| d.decisions.nodes_out_of_retries),
            day.map_or(0, |d| d.decisions.nodes_spent_a_peer)
        );
    }
    let full: Vec<&Newcomer> = newcomers
        .values()
        .filter(|c| c.first_day_online_h >= FULL_DAY_H)
        .collect();
    let spent = full.iter().filter(|c| c.first_day.asks.spent > 0).count();
    let out_of = full
        .iter()
        .filter(|c| c.first_day.asks.no_allowance > 0)
        .count();
    let _ = writeln!(
        out,
        "\nNewcomers online all of their first day: {}; in it, {spent} spent a peer's retries and {out_of} ran out of the node's.",
        full.len()
    );
}

fn attempts(a: &AttemptsByOutcome) -> u64 {
    a.completed
        + a.busy
        + a.not_hosting
        + a.bad_data
        + a.unreachable
        + a.failed
        + a.handed_on
        + a.stopped
        + a.not_tried
}

/// The newcomers online all of their first day, apart by whether they had
/// their reachable peers within it: what their own rounds did in it.
fn newcomers_first_day(
    out: &mut String,
    newcomers: &BTreeMap<usize, Newcomer>,
    exclusions: &[ExclusionSeen],
) {
    let all_day: Vec<(usize, &Newcomer)> = newcomers
        .iter()
        .map(|(&n, c)| (n, c))
        .filter(|(_, c)| c.first_day_online_h >= FULL_DAY_H)
        .collect();
    if all_day
        .iter()
        .all(|(_, c)| c.first_day == CommunityDiag::default())
    {
        let _ = writeln!(
            out,
            "\n### Newcomers' first day\n\nNo newcomer counters in this run."
        );
        return;
    }
    let groups: [(&str, Vec<(usize, &Newcomer)>); 2] = [
        (
            "Had their peers",
            all_day
                .iter()
                .copied()
                .filter(|(_, c)| c.peers_at_hour.is_some())
                .collect(),
        ),
        (
            "Short",
            all_day
                .iter()
                .copied()
                .filter(|(_, c)| c.peers_at_hour.is_none())
                .collect(),
        ),
    ];
    let _ = writeln!(
        out,
        "\n### Newcomers' first day\n\nThe newcomers online all of their first day, apart by whether they had their reachable peers within it: what their own rounds did in the hours of that day, in all and a newcomer's mean. Introductions sent are counted where they were received. Excluded by others: other nodes' exclusions of a newcomer then.\n"
    );
    let _ = writeln!(
        out,
        "| | {} ({}) | {} ({}) |\n| --- | --- | --- |",
        groups[0].0,
        groups[0].1.len(),
        groups[1].0,
        groups[1].1.len()
    );
    let sum = |g: &[(usize, &Newcomer)]| {
        g.iter()
            .fold(CommunityDiag::default(), |s, (_, c)| s.plus(&c.first_day))
    };
    let sent = |g: &[(usize, &Newcomer)]| {
        g.iter().fold(ByReferral::default(), |s, (_, c)| {
            s.plus(&c.introductions_sent)
        })
    };
    let excluded_by_others = |g: &[(usize, &Newcomer)]| {
        exclusions
            .iter()
            .filter(|e| {
                g.iter().any(|(n, c)| {
                    e.peer == Some(*n) && e.hour >= c.joined_hour && e.hour - c.joined_hour < 24
                })
            })
            .count() as u64
    };
    let sums: Vec<(CommunityDiag, ByReferral, u64, usize)> = groups
        .iter()
        .map(|(_, g)| (sum(g), sent(g), excluded_by_others(g), g.len()))
        .collect();
    let rows: [(&str, Measure); 25] = [
        ("Tries of potential peers", |d, _, _| d.tries.attempted),
        ("Tries passed over, none left", |d, _, _| d.tries.none_left),
        ("Tries served", |d, _, _| d.tries.served),
        ("Tries: connect timeout", |d, _, _| d.tries.connect_timeout),
        ("Tries: connect error", |d, _, _| d.tries.connect_error),
        ("Tries: request failed", |d, _, _| d.tries.request_failed),
        ("Tries: answered, nothing new", |d, _, _| d.tries.unserved),
        ("Potential peers it excluded", |d, _, _| d.tries.excluded),
        ("Excluded by others", |_, _, x| x),
        ("Referral asks", |d, _, _| d.asks.asked),
        ("Referral asks answered empty", |d, _, _| d.asks.empty),
        ("Referral asks failed", |d, _, _| d.asks.failed),
        ("Referral asks: retries", |d, _, _| d.asks.retries),
        ("Referral retries answered with a referral", |d, _, _| {
            d.asks.retries_referred
        }),
        ("Referral asks not made: retries spent", |d, _, _| {
            d.asks.spent + d.asks.no_allowance
        }),
        ("Referrals received: taken", |d, _, _| d.referrals.taken),
        ("Referrals received: known", |d, _, _| d.referrals.known),
        ("Referrals received: too many / full", |d, _, _| {
            d.referrals.too_many + d.referrals.full
        }),
        ("Introductions sent: taken", |_, s, _| s.taken),
        ("Introductions sent: known", |_, s, _| s.known),
        ("Introductions sent: too many / full", |_, s, _| {
            s.too_many + s.full
        }),
        (
            "Introductions sent: excluded / not subscribed",
            |_, s, _| s.excluded + s.not_subscribed,
        ),
        ("Introductions received: taken", |d, _, _| {
            d.introductions.taken
        }),
        ("Connections timed out", |d, _, _| {
            d.conns.pull.timed_out
                + d.conns.have.timed_out
                + d.conns.referral.timed_out
                + d.conns.profile.timed_out
        }),
        ("Fetches failed", |d, _, _| d.fetches.failed),
    ];
    for (name, f) in rows {
        let cell = |(d, s, x, n): &(CommunityDiag, ByReferral, u64, usize)| {
            let v = f(d, s, *x);
            format!("{v} ({:.1})", v as f64 / (*n).max(1) as f64)
        };
        let _ = writeln!(out, "| {name} | {} | {} |", cell(&sums[0]), cell(&sums[1]));
    }
    let conn = |(d, _, _, n): &(CommunityDiag, ByReferral, u64, usize)| {
        let all = d.conns.pull.attempts
            + d.conns.have.attempts
            + d.conns.referral.attempts
            + d.conns.profile.attempts;
        format!("{all} ({:.1})", all as f64 / (*n).max(1) as f64)
    };
    let _ = writeln!(
        out,
        "| Connections made (pull, `have`, referral) | {} | {} |",
        conn(&sums[0]),
        conn(&sums[1])
    );
}

/// Busy answers and the waits after them (ADR 0047 §4.2, busy peers, run D), on the
/// asking side; refusals on the serving side, by who refused.
fn busy_peers(out: &mut String, by_day: &[(i64, CommunityDiag, usize, f64)], days: &[Day]) {
    let _ = writeln!(
        out,
        "\n### Busy peers\n\nA busy answer: a node with all its 32 places for strangers taken closed the connection as busy, or one serving all the community requests it takes at once answered busy. It says nothing of what the node holds, or of whether it can be reached: the asking node waits 3 minutes before asking that endpoint anything again, twice as long after a busy answer at the end of a wait, up to 30 minutes, ended early by any answer that isn't busy. Answers by what was asked: a pull of a reachable peer, a try of a potential one, a `have`, an introduction with its ask for referrals, a piece check, an endpoint of a fetch. During a wait: busy answers to asks made before the wait began (the wait stands). Passed over: asks not made as the peer was waited for; for a fetch, a known holder left out of its sources. Files waiting: files not picked as their known holders (or, none known, every possible source) were waited for. Confirmations kept: busy piece checks of a copy confirmed then, which stays confirmed.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Busy answers: pull / try / have / referral / check / fetch | During a wait | Waits: first / longer / at 30 min / ended early | Passed over: pull / try / have / referral / check / source | Files waiting | Confirmations kept | Dropped, not excluded |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(8));
    for (d, x, _, _) in by_day {
        let b = &x.busy;
        let _ = writeln!(
            out,
            "| {d} | {} / {} / {} / {} / {} / {} | {} | {} / {} / {} / {} | {} / {} / {} / {} / {} / {} | {} | {} | {} |",
            b.pull,
            b.tried,
            b.have,
            b.referral,
            b.check,
            b.fetch,
            b.during_wait,
            b.waits_first,
            b.waits_longer,
            b.waits_most,
            b.waits_ended,
            b.skipped_pull,
            b.skipped_try,
            b.skipped_have,
            b.skipped_referral,
            b.skipped_check,
            b.skipped_source,
            b.files_waiting,
            b.confirmations_kept,
            b.dropped
        );
    }
    let _ = writeln!(
        out,
        "\nServing side: strangers' connections refused as all 32 places were taken, community requests answered busy, and the times a node's last place was taken; the nodes that refused any, the nodes whose places were all taken, Alice's refused connections and times full, and the most strangers' connections one node held at once since the start. Refusals include those of the harness's sampling node.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Connections refused | Requests refused | Times full | Nodes refusing | Nodes full | Alice: refused / full | Most at once | Most refusing: connections / requests / times full |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(9));
    for (d, x, _, _) in by_day {
        let b = &x.busy;
        let r = days
            .iter()
            .find(|day| day.day == *d)
            .map(|day| day.decisions.refusers.clone())
            .unwrap_or_default();
        let most = r
            .most
            .iter()
            .map(|(n, c, q, f)| format!("{n} {c} / {q} / {f}"))
            .collect::<Vec<_>>()
            .join("; ");
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} | {} | {} | {} / {} | {} | {most} |",
            b.refused_connections,
            b.refused_requests,
            b.times_full,
            r.nodes_refusing,
            r.nodes_full,
            r.alice_refused,
            r.alice_full,
            b.most_strangers
        );
    }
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
