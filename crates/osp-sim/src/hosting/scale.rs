//! Part 1b of the exploratory run (`docs/testing/p12-hosting.md`): Kim's
//! estimates with 3,000 files and the node's daily check budget.
//!
//! Alice's node posts 3,000 files of 4 KiB, then leaves. Six subscribers
//! each hold a random 60% of them, with budgets that hold no more. Kim's
//! node holds room for 600. Days 0 to 2 settle; on day 3 one subscriber
//! drops 900 files, on day 4 another leaves for good, and on day 5, of the
//! files Kim doesn't hold and counts at target, 100 are left with one copy
//! elsewhere and 100 with none.
//!
//! Every hour the harness sets Kim's estimate of each file against the
//! copies there are, and her node's record of `have` questions, piece
//! checks, fetches and picks says when each file was looked at again and
//! how old the estimate behind each decision was.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write as _,
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::{Result, ensure};
use iroh::EndpointId;
use n0_future::join_all;
use osp_node::{
    SimSettings,
    community::{CommunityDecision, Scarcity, ScarcityCounts},
    simnet::SimNet,
};
use osp_proto::BlobHash;
use serde::{Deserialize, Serialize};
use tracing::{debug, info};

use super::{
    DAY_MS, HOUR_MS, Key, NETWORK_WAIT, Peer, ROUND_MS, add_contact, clock_to, file_bytes, found,
    import, label, pct, post, quantile, show,
};
use crate::month::rng::Rng;

const FILES: usize = 3_000;
const FILE_BYTES: usize = 4 * 1024;
const PEERS: usize = 6;
const PEER_SHARE: f64 = 0.6;
const KIM_FILES: u64 = 600;
const DROPPED: usize = 900;
const CHANGED: usize = 100;
const ROUNDS_AN_HOUR: i64 = HOUR_MS / ROUND_MS;

pub struct Settings {
    pub dir: PathBuf,
    pub seed: u64,
    pub target: usize,
    pub delay_hours: u64,
    pub days: i64,
    /// ADR 0051's variant the nodes run.
    pub scarcity: Scarcity,
    /// When the test clock starts, in Unix milliseconds, so variant A's
    /// UTC days begin at the same hours in every run; None starts it at
    /// the time the run is launched.
    pub clock_start: Option<i64>,
}

/// What part 1b found.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Summary {
    pub target: usize,
    pub seed: u64,
    /// Each day's end: files with no confirmation counted, and with the
    /// newest older than 1 and 3 days, as shares of all.
    pub none_confirmed: Vec<f64>,
    pub older_than_1d: Vec<f64>,
    pub older_than_3d: Vec<f64>,
    /// Hours until Kim's estimate matched the reachable copies again, for
    /// the files changed on days 3, 4 and 5; -1 if it never did. And how
    /// many of them she never looked at again (no `have` or check naming
    /// them).
    pub matched_hours: BTreeMap<String, Vec<i64>>,
    pub never_looked: BTreeMap<String, usize>,
    /// Day 5's files, recoverable and unrecoverable: hours until Kim
    /// dropped the first stale confirmation, until she counted them under
    /// target, and (recoverable) until a new copy was made; -1 never.
    pub first_dropped_hours: BTreeMap<String, Vec<i64>>,
    pub under_target_hours: BTreeMap<String, Vec<i64>>,
    pub copied_hours: Vec<i64>,
    pub still_at_target_end: BTreeMap<String, usize>,
    /// Fetch and pick decisions, and those made on a newest confirmation
    /// older than a day, or none.
    pub decisions: usize,
    pub decisions_old: usize,
    pub decisions_unconfirmed: usize,
    pub checks: usize,
    /// Checks that couldn't reach their peer, and of those, the ones whose
    /// peer was online: none if the harness's wait cap tells them apart.
    pub checks_unreachable: usize,
    pub checks_timed_out_online: usize,
    pub haves: usize,
    pub wall_secs: u64,
    /// ADR 0051's variant ("a" to "de"), and Kim's counts of its states
    /// and decisions over the run.
    #[serde(default)]
    pub scarcity: String,
    #[serde(default)]
    pub kim: ScarcityCounts,
    /// Kim's fetches: started, done, failed; and the sources she tried,
    /// those that didn't send the file, by how they ended.
    #[serde(default)]
    pub fetches: (u64, u64, u64),
    #[serde(default)]
    pub attempts: usize,
    #[serde(default)]
    pub attempts_failed: BTreeMap<String, usize>,
    /// For each file, the hour Kim first asked a peer about it in a
    /// `have`; -1 if she never did.
    #[serde(default)]
    pub first_asked: Vec<i64>,
}

/// One hour's view of every file.
struct Hour {
    /// Kim's confirmed peers and newest confirmation, per file.
    est: Vec<(u32, Option<i64>)>,
    /// Reachable copies elsewhere than Kim, per file.
    reach: Vec<usize>,
    /// Whether Kim holds it.
    kim: Vec<bool>,
}

pub async fn run(s: &Settings) -> Result<Summary> {
    let started = Instant::now();
    osp_proto::clock::reset();
    if let Some(ms) = s.clock_start {
        osp_proto::clock::start_at(ms);
    }
    osp_node::community::set_network_wait(NETWORK_WAIT);
    let net = SimNet::new(s.seed);
    let mut rng = Rng::new(s.seed);
    let base = SimSettings {
        community_copies: s.target,
        community_release_delay: Duration::from_secs(s.delay_hours * 3600),
        community_disk_floor: 0,
        record_community_decisions: true,
        scarcity: s.scarcity,
        // A world of counted copies: stage 9b's counting (ADR 0047,
        // amended 2026-12-10).
        community_counting: true,
        ..SimSettings::default()
    };
    // 0: Kim; 1..=6 the others; 7: Alice.
    let alice_ix = PEERS + 1;
    let mut nodes = Vec::new();
    for n in 0..=alice_ix {
        let name = match n {
            0 => "Kim".to_string(),
            n if n == alice_ix => "Alice".into(),
            n => format!("Peer-{n}"),
        };
        nodes.push(Peer::start(&s.dir, &net, &name, 1024, base.clone()).await?);
    }
    let index: HashMap<EndpointId, usize> = nodes
        .iter()
        .enumerate()
        .map(|(n, p)| (p.media, n))
        .collect();
    let alice = &nodes[alice_ix];
    let gardeners = found(&alice.node, "Gardeners").await?;
    let community = gardeners.id;
    let scratch = s.dir.join("files");
    std::fs::create_dir_all(&scratch)?;
    let mut blobs = Vec::new();
    for i in 0..FILES {
        let bytes = file_bytes(s.seed, i, FILE_BYTES);
        let media = import(&alice.node, &community, &scratch, &format!("f{i}"), &bytes).await?;
        post(&alice.node, &gardeners, &format!("file {i}"), media)?;
        blobs.push(media.blob);
    }
    let by_blob: HashMap<BlobHash, usize> =
        blobs.iter().enumerate().map(|(i, b)| (*b, i)).collect();
    info!("Alice posted {FILES} files");

    // Everyone subscribes through Alice and reads every record.
    for p in &nodes[..alice_ix] {
        p.node
            .subscribe_community(&community, Some(alice.media))
            .await?;
    }
    for (n, p) in nodes[..alice_ix].iter().enumerate() {
        for (m, q) in nodes[..alice_ix].iter().enumerate() {
            if n != m {
                add_contact(&p.node, community, q.media).await?;
            }
        }
    }
    let wanted = FILES + 1;
    for round in 0.. {
        clock_to(osp_proto::clock::now_ms() + ROUND_MS);
        join_all(nodes[..alice_ix].iter().map(|p| p.node.pull_communities())).await;
        let mut behind = 0;
        for p in &nodes[..alice_ix] {
            behind += wanted.saturating_sub(p.node.community_live(&community)?.len());
        }
        if behind == 0 {
            break;
        }
        ensure!(round < 2_000, "records still {behind} behind");
    }
    info!("every subscriber has the records");
    // The others take their 60%, with budgets that hold no more; Kim gets
    // room for 600.
    let mut holders: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); alice_ix];
    for (n, p) in nodes.iter().enumerate().take(alice_ix).skip(1) {
        let mut picks: Vec<usize> = (0..FILES).collect();
        rng.shuffle(&mut picks);
        picks.truncate((FILES as f64 * PEER_SHARE) as usize);
        for &i in &picks {
            let bytes = file_bytes(s.seed, i, FILE_BYTES);
            import(&p.node, &community, &scratch, &format!("p{n}-{i}"), &bytes).await?;
        }
        holders[n] = picks.into_iter().collect();
        let (records, _) = p.node.community_record_bytes(&community)?;
        p.node
            .set_community_quota(records + (holders[n].len() * FILE_BYTES) as u64 + 1024)
            .await?;
    }
    let (records, _) = nodes[0].node.community_record_bytes(&community)?;
    nodes[0]
        .node
        .set_community_quota(records + KIM_FILES * FILE_BYTES as u64 + 1024)
        .await?;
    nodes[alice_ix].set_online(false);
    std::fs::remove_dir_all(&scratch).ok();
    for p in &nodes {
        p.node.take_community_decisions();
    }
    let t0 = osp_proto::clock::now_ms();
    info!("settled the world; Alice has gone");

    let mut hours: Vec<Hour> = Vec::new();
    // When Kim last asked or checked about each file.
    let mut looked: Vec<Vec<i64>> = vec![Vec::new(); FILES];
    let mut sum = Summary {
        target: s.target,
        seed: s.seed,
        scarcity: s.scarcity.to_string(),
        first_asked: vec![-1; FILES],
        ..Summary::default()
    };
    // Files changed, with the hour they changed.
    let mut changed: BTreeMap<String, (i64, Vec<usize>)> = BTreeMap::new();
    let mut gone_from: HashMap<usize, BTreeSet<usize>> = HashMap::new();
    let total_hours = s.days * 24;
    let mut held: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); alice_ix];

    for hour in 0..total_hours {
        let (day, hh) = (hour / 24, hour % 24);
        if hh == 0 && day == 3 {
            let p = &nodes[1];
            let now_held = p.node.community_held(&community)?;
            let (records, _) = p.node.community_record_bytes(&community)?;
            let keep = now_held.len().saturating_sub(DROPPED);
            p.node
                .set_community_quota(records + (keep * FILE_BYTES) as u64 + 1024)
                .await?;
            let after: BTreeSet<usize> = p
                .node
                .community_held(&community)?
                .iter()
                .filter_map(|b| by_blob.get(b).copied())
                .collect();
            let dropped: Vec<usize> = now_held
                .iter()
                .filter_map(|b| by_blob.get(b).copied())
                .filter(|f| !after.contains(f))
                .collect();
            for &f in &dropped {
                gone_from.entry(f).or_default().insert(1);
            }
            info!("Peer-1 dropped {} files", dropped.len());
            changed.insert("day 3: dropped".into(), (hour, dropped));
        }
        if hh == 0 && day == 4 {
            nodes[2].set_online(false);
            let theirs: Vec<usize> = held[2].iter().copied().collect();
            for &f in &theirs {
                gone_from.entry(f).or_default().insert(2);
            }
            info!("Peer-2 left with {} files", theirs.len());
            changed.insert("day 4: left".into(), (hour, theirs));
        }
        if hh == 0 && day == 5 {
            let last = hours.last().expect("hours before day 5");
            let mut at_target: Vec<usize> = (0..FILES)
                .filter(|&f| !last.kim[f] && last.reach[f] >= 1)
                .collect();
            rng.shuffle(&mut at_target);
            at_target.sort_by_key(|&f| std::cmp::Reverse(last.est[f].0.count_ones()));
            let counted = at_target
                .iter()
                .filter(|&&f| last.est[f].0.count_ones() as usize >= s.target)
                .count();
            info!("{counted} files Kim doesn't hold are counted at target");
            let recoverable: Vec<usize> = at_target.iter().copied().take(CHANGED).collect();
            let gone: Vec<usize> = at_target
                .iter()
                .copied()
                .skip(CHANGED)
                .take(CHANGED)
                .collect();
            for (files, keep_one) in [(&recoverable, true), (&gone, false)] {
                for &f in files {
                    let mut online_holders: Vec<usize> = (1..alice_ix)
                        .filter(|&n| nodes[n].online() && held[n].contains(&f))
                        .collect();
                    if keep_one {
                        online_holders.remove(rng.below(online_holders.len()));
                    }
                    for n in online_holders {
                        nodes[n]
                            .node
                            .drop_community_file(&community, &blobs[f])
                            .await?;
                        gone_from.entry(f).or_default().insert(n);
                    }
                }
            }
            changed.insert("day 5: recoverable".into(), (hour, recoverable));
            changed.insert("day 5: unrecoverable".into(), (hour, gone));
        }

        let hour_began = Instant::now();
        let mut slowest: (Duration, String) = (Duration::ZERO, String::new());
        for r in 0..ROUNDS_AN_HOUR {
            clock_to(t0 + hour * HOUR_MS + (r + 1) * ROUND_MS);
            let rounds = nodes[..alice_ix]
                .iter()
                .filter(|p| p.online())
                .map(|p| async move {
                    let began = Instant::now();
                    let done = p.node.pull_communities().await;
                    (p.name.clone(), done, began.elapsed())
                });
            for (who, done, took) in join_all(rounds).await {
                if let Err(e) = done {
                    debug!("{who}'s round: {e:#}");
                }
                if took > slowest.0 {
                    slowest = (took, who);
                }
            }
            for p in &nodes[1..] {
                p.node.take_community_decisions();
            }
            for d in nodes[0].node.take_community_decisions() {
                match d {
                    CommunityDecision::Have { asked, at_ms, .. } => {
                        sum.haves += 1;
                        for b in asked {
                            if let Some(&f) = by_blob.get(&b) {
                                looked[f].push(at_ms);
                                if sum.first_asked[f] < 0 {
                                    sum.first_asked[f] = (at_ms - t0).div_euclid(HOUR_MS);
                                }
                            }
                        }
                    }
                    CommunityDecision::Attempt { outcome, .. } => {
                        sum.attempts += 1;
                        if outcome != "Completed" {
                            *sum.attempts_failed.entry(outcome).or_default() += 1;
                        }
                    }
                    CommunityDecision::Check {
                        blob,
                        peer,
                        failed,
                        at_ms,
                        ..
                    } => {
                        sum.checks += 1;
                        let online = index.get(&peer).is_some_and(|&n| nodes[n].online());
                        if online && failed.as_deref() == Some("Unreachable") {
                            sum.checks_timed_out_online += 1;
                        }
                        if failed.as_deref() == Some("Unreachable") {
                            sum.checks_unreachable += 1;
                        }
                        if let Some(&f) = by_blob.get(&blob) {
                            looked[f].push(at_ms);
                        }
                    }
                    CommunityDecision::Fetch {
                        newest_ms, at_ms, ..
                    }
                    | CommunityDecision::Pick {
                        newest_ms, at_ms, ..
                    } => {
                        sum.decisions += 1;
                        match newest_ms {
                            None => sum.decisions_unconfirmed += 1,
                            Some(n) if n < at_ms - DAY_MS => sum.decisions_old += 1,
                            Some(_) => {}
                        }
                    }
                    _ => {}
                }
            }
        }

        for (n, p) in nodes.iter().enumerate().take(alice_ix) {
            if p.online() {
                held[n] = p
                    .node
                    .community_held(&community)?
                    .iter()
                    .filter_map(|b| by_blob.get(b).copied())
                    .collect();
            }
        }
        let mut est = vec![(0u32, None); FILES];
        for (blob, confirmed) in nodes[0].node.community_estimates(&community)? {
            if let Some(&f) = by_blob.get(&blob) {
                let mask = confirmed
                    .iter()
                    .filter_map(|(p, _)| index.get(p).copied())
                    .map(|n| 1u32 << n)
                    .sum();
                est[f] = (mask, confirmed.iter().map(|(_, at)| *at).max());
            }
        }
        let reach = (0..FILES)
            .map(|f| {
                (1..alice_ix)
                    .filter(|&n| nodes[n].online() && held[n].contains(&f))
                    .count()
            })
            .collect();
        let kim = (0..FILES).map(|f| held[0].contains(&f)).collect();
        hours.push(Hour { est, reach, kim });
        info!(
            hour,
            secs = hour_began.elapsed().as_secs_f64(),
            slowest = ?slowest.0,
            who = slowest.1,
            "hour done"
        );
        if hh == 23 {
            let now = t0 + (hour + 1) * HOUR_MS;
            let h = hours.last().expect("just pushed");
            let n = FILES as f64;
            let none = h.est.iter().filter(|e| e.1.is_none()).count() as f64;
            let older = |age: i64| {
                h.est
                    .iter()
                    .filter(|e| e.1.is_some_and(|at| at < now - age))
                    .count() as f64
            };
            sum.none_confirmed.push(none / n);
            sum.older_than_1d.push(older(DAY_MS) / n);
            sum.older_than_3d.push(older(3 * DAY_MS) / n);
            info!(day, secs = started.elapsed().as_secs(), "day done");
        }
    }

    // After each change.
    let hour_of = |ms: i64| (ms - t0).div_euclid(HOUR_MS);
    for (label, (at, files)) in &changed {
        let at = *at as usize;
        let mut matched = Vec::new();
        let mut never = 0;
        for &f in files {
            let when = (at..hours.len())
                .find(|&i| hours[i].est[f].0.count_ones() as usize == hours[i].reach[f]);
            matched.push(when.map_or(-1, |i| (i - at) as i64));
            if !looked[f].iter().any(|&ms| hour_of(ms) >= at as i64) {
                never += 1;
            }
        }
        sum.matched_hours.insert(label.clone(), matched);
        sum.never_looked.insert(label.clone(), never);
        if label.starts_with("day 5") {
            let mut first = Vec::new();
            let mut under = Vec::new();
            for &f in files {
                let stale = gone_from.get(&f).cloned().unwrap_or_default();
                let mask: u32 = stale.iter().map(|n| 1u32 << n).sum();
                let start = hours[at.saturating_sub(1)].est[f].0 & mask;
                let when = (at..hours.len()).find(|&i| hours[i].est[f].0 & start != start);
                first.push(when.map_or(-1, |i| (i - at) as i64));
                let when = (at..hours.len())
                    .find(|&i| (hours[i].est[f].0.count_ones() as usize) < s.target);
                under.push(when.map_or(-1, |i| (i - at) as i64));
            }
            sum.first_dropped_hours.insert(label.clone(), first);
            sum.under_target_hours.insert(label.clone(), under);
            let end = hours.last().expect("hours");
            sum.still_at_target_end.insert(
                label.clone(),
                files
                    .iter()
                    .filter(|&&f| end.est[f].0.count_ones() as usize >= s.target)
                    .count(),
            );
            if label.ends_with("recoverable") && !label.contains("un") {
                for &f in files {
                    let when = (at..hours.len())
                        .find(|&i| hours[i].reach[f] + usize::from(hours[i].kim[f]) >= 2);
                    sum.copied_hours.push(when.map_or(-1, |i| (i - at) as i64));
                }
            }
        }
    }
    let diag = nodes[0].node.community_diag();
    sum.kim = diag.scarcity;
    sum.fetches = (diag.fetches.started, diag.fetches.done, diag.fetches.failed);
    sum.wall_secs = started.elapsed().as_secs();
    std::fs::write(
        s.dir.join("summary.json"),
        serde_json::to_string_pretty(&sum)?,
    )?;
    std::fs::write(s.dir.join("report.md"), report(&sum))?;
    key(&sum).write(&s.dir)?;
    for p in nodes {
        p.shutdown().await.ok();
    }
    Ok(sum)
}

/// Median, 90th percentile and maximum of `hours`, leaving out -1 (never),
/// which is counted apart.
fn times(hours: &[i64]) -> String {
    let mut v: Vec<f64> = hours
        .iter()
        .filter(|&&h| h >= 0)
        .map(|&h| h as f64)
        .collect();
    v.sort_by(f64::total_cmp);
    let never = hours.len() - v.len();
    format!(
        "{} | {} | {} | {never} of {}",
        show(quantile(&v, 0.5)),
        show(quantile(&v, 0.9)),
        show(v.last().copied()),
        hours.len()
    )
}

pub fn report(s: &Summary) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Part 1b: estimates at scale\n");
    let _ = writeln!(
        out,
        "Target {}, seed {}, {} s.\n",
        s.target, s.seed, s.wall_secs
    );
    let _ = writeln!(
        out,
        "| Day | No confirmation | Newest older than 1 day | Older than 3 days |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    for d in 0..s.none_confirmed.len() {
        let _ = writeln!(
            out,
            "| {d} | {:.1}% | {:.1}% | {:.1}% |",
            100.0 * s.none_confirmed[d],
            100.0 * s.older_than_1d[d],
            100.0 * s.older_than_3d[d]
        );
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| Hours until | Files | Median | 90th | Max | Never (by day 10) | Never looked at again |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    for (label, hours) in &s.matched_hours {
        let _ = writeln!(
            out,
            "| Estimate matches, {label} | {} | {} | {} |",
            hours.len(),
            times(hours),
            s.never_looked.get(label).copied().unwrap_or(0)
        );
    }
    for (label, hours) in &s.first_dropped_hours {
        let _ = writeln!(
            out,
            "| First stale confirmation dropped, {label} | {} | {} | |",
            hours.len(),
            times(hours)
        );
    }
    for (label, hours) in &s.under_target_hours {
        let _ = writeln!(
            out,
            "| Counted under target, {label} | {} | {} | |",
            hours.len(),
            times(hours)
        );
    }
    let _ = writeln!(
        out,
        "| A new copy, day 5: recoverable | {} | {} | |",
        s.copied_hours.len(),
        times(&s.copied_hours)
    );
    let _ = writeln!(out);
    for (label, n) in &s.still_at_target_end {
        let _ = writeln!(out, "- Still counted at target at the end, {label}: {n}");
    }
    let _ = writeln!(
        out,
        "- Fetch and pick decisions: {}; on a newest confirmation older than a day: {}; with none: {}",
        s.decisions,
        pct(s.decisions_old, s.decisions),
        pct(s.decisions_unconfirmed, s.decisions)
    );
    let _ = writeln!(
        out,
        "- `have` questions: {}; piece checks: {}, {} of them to a peer out of reach ({} of those online, which should be none)",
        s.haves, s.checks, s.checks_unreachable, s.checks_timed_out_online
    );
    scarcity_section(&mut out, s);
    out
}

/// ADR 0051's measures at scale: how long files stay unknown, and how
/// Kim's survey covers them.
fn scarcity_section(out: &mut String, s: &Summary) {
    let _ = writeln!(
        out,
        "\n## Scarcity (ADR 0051), variant {}\n",
        s.scarcity.to_uppercase()
    );
    let k = &s.kim;
    let rounds = ROUNDS_AN_HOUR as f64;
    let _ = writeln!(
        out,
        "- Files Kim lacked, by state, in file-hours (each counted once a round, {ROUNDS_AN_HOUR} rounds an hour; variant A keeps no states): enough {:.0}, to investigate {:.0}, to copy {:.0}, unknown {:.0}",
        k.enough as f64 / rounds,
        k.investigate as f64 / rounds,
        k.to_copy as f64 / rounds,
        k.unknown as f64 / rounds
    );
    let _ = writeln!(
        out,
        "- Deferrals begun {}; eligible as to copy {}, after waiting {}; closed: confirmed {}, held {}, gone {}. Eligible with no holder known, file-rounds: {}",
        k.deferrals_begun,
        k.eligible_to_copy,
        k.eligible_waited,
        k.closed_confirmed,
        k.closed_held,
        k.closed_gone,
        k.eligible_no_holder
    );
    let mut asked: Vec<f64> = s
        .first_asked
        .iter()
        .filter(|&&h| h >= 0)
        .map(|&h| h as f64)
        .collect();
    asked.sort_by(f64::total_cmp);
    let _ = writeln!(
        out,
        "- Survey: hours until Kim first asked about a file in a `have`: median {}, 90th {}, max {}; never asked: {} of {}",
        show(quantile(&asked, 0.5)),
        show(quantile(&asked, 0.9)),
        show(asked.last().copied()),
        s.first_asked.len() - asked.len(),
        s.first_asked.len()
    );
    let failed: usize = s.attempts_failed.values().sum();
    let _ = writeln!(
        out,
        "- Fetches started {}, done {}, failed {}; sources tried {}, {} didn't send the file ({})",
        s.fetches.0,
        s.fetches.1,
        s.fetches.2,
        s.attempts,
        failed,
        s.attempts_failed
            .iter()
            .map(|(o, n)| format!("{o} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(
        out,
        "- Checks: to investigate {}, expiring {}, others {}; kept on an unreachable check {}",
        k.checks_investigate, k.checks_expiring, k.checks_other, k.unreachable_kept
    );
}

/// The headline numbers for `compare`.
fn key(s: &Summary) -> Key {
    let mut k = Key::new(
        "scale",
        label(s.scarcity.parse().unwrap_or_default(), s.seed),
    );
    let rounds = ROUNDS_AN_HOUR as f64;
    let c = &s.kim;
    k.row(
        "File-hours unknown",
        format!("{:.0}", c.unknown as f64 / rounds),
    );
    k.row(
        "File-hours to investigate",
        format!("{:.0}", c.investigate as f64 / rounds),
    );
    k.row(
        "File-hours to copy",
        format!("{:.0}", c.to_copy as f64 / rounds),
    );
    let mut asked: Vec<f64> = s
        .first_asked
        .iter()
        .filter(|&&h| h >= 0)
        .map(|&h| h as f64)
        .collect();
    asked.sort_by(f64::total_cmp);
    k.row("First asked, hours (90th)", show(quantile(&asked, 0.9)));
    k.row("Never asked", s.first_asked.len() - asked.len());
    k.row("Fetches started", s.fetches.0);
    k.row("Fetches done", s.fetches.1);
    k.row(
        "Sources that didn't send",
        s.attempts_failed.values().sum::<usize>(),
    );
    k.row("`have` questions", s.haves);
    k.row("Piece checks", s.checks);
    k.row("Fetch/pick on no confirmation", s.decisions_unconfirmed);
    for (label, n) in &s.still_at_target_end {
        k.row(&format!("Still counted at target, {label}"), n);
    }
    k.row("A new copy, day 5 (hours: median)", {
        let mut v: Vec<f64> = s
            .copied_hours
            .iter()
            .filter(|&&h| h >= 0)
            .map(|&h| h as f64)
            .collect();
        v.sort_by(f64::total_cmp);
        show(quantile(&v, 0.5))
    });
    k
}
