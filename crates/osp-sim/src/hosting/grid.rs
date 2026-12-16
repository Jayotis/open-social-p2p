//! Part 1a of the exploratory run (`docs/testing/p12-hosting.md`): one
//! cell of the grid, a target and a delay, in the world the plan sets out.
//!
//! Sixteen subscribers with 20 MiB each, three of them partial-file hosts,
//! and Oscar's four endpoints with room for everything keep Gardeners'
//! files. Alice posts 40 files of 1 MiB on day 0 and 4 a day after; from
//! day 2 she's online only 4 hours a day, to post them. Each day from day
//! 1, two ordinary subscribers go away for 6 to 48 hours and one drops its
//! budget to 5 MiB for the day. Oscar's four go at the start of day 5.
//!
//! Every node runs a community round each 3 minutes of test clock. At the
//! end of each hour the harness records who holds each file whole, who is
//! online, and each subscriber's estimate: the peers whose copies it counts
//! confirmed. `analyze` turns that and the nodes' decisions into the plan's
//! tables.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write as _,
    io::Write as _,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use iroh::EndpointId;
use n0_future::join_all;
use osp_node::{
    SimSettings,
    community::{CommunityDecision, Scarcity},
    simnet::SimNet,
};
use osp_proto::BlobHash;
use serde::{Deserialize, Serialize};
use tracing::{debug, info};

use super::{
    Founded, HOUR_MS, NETWORK_WAIT, Peer, ROUND_MS, add_contact, clock_to, file_bytes, found,
    import, pct, post, quantile, show,
};
use crate::month::rng::Rng;

const SUBSCRIBERS: usize = 16;
/// The partial-file hosts among the subscribers.
const PARTIAL: [usize; 3] = [13, 14, 15];
const OSCAR: std::ops::Range<usize> = 16..20;
const ALICE: usize = 20;
const NODES: usize = 21;
const QUOTA_MB: u64 = 20;
const DROPPED_MB: u64 = 5;
const ROOMY_MB: u64 = 1024;
const FIRST_FILES: usize = 40;
const DAILY_FILES: usize = 4;
const FILE_BYTES: usize = 1 << 20;
const OSCAR_DAY: i64 = 5;
const ALICE_LEAVES_DAY: i64 = 2;
const ALICE_VISIT_HOURS: i64 = 4;
const AWAY_A_DAY: usize = 2;
const ROUNDS_AN_HOUR: i64 = HOUR_MS / ROUND_MS;

pub struct Settings {
    pub dir: PathBuf,
    pub seed: u64,
    pub target: usize,
    pub delay_hours: u64,
    pub days: i64,
    /// ADR 0051's variant the nodes run.
    pub scarcity: Scarcity,
}

fn bit(n: usize) -> u32 {
    1 << n
}

fn partial_mask() -> u32 {
    PARTIAL.iter().map(|&n| bit(n)).sum()
}

fn oscar_mask() -> u32 {
    OSCAR.map(bit).sum()
}

fn ordinary(n: usize) -> bool {
    n < SUBSCRIBERS && !PARTIAL.contains(&n)
}

fn name(n: usize) -> String {
    match n {
        ALICE => "Alice".into(),
        n if OSCAR.contains(&n) => format!("Oscar-{}", n - OSCAR.start + 1),
        n if PARTIAL.contains(&n) => format!("Partial-{n:02}"),
        n => format!("Sub-{n:02}"),
    }
}

/// The end of one hour.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hour {
    pub hour: i64,
    /// Nodes online, as bits by node index.
    pub online: u32,
    /// For each file posted so far, the nodes holding it whole.
    pub holders: Vec<u32>,
    /// For each subscriber online, for each file, the peers whose copies
    /// it counts confirmed. Empty for a node away, and for Alice.
    pub est: Vec<Vec<u32>>,
}

/// A decision a node made, with the hour it was made in.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Logged {
    pub node: usize,
    pub hour: i64,
    pub kind: String,
    pub file: Option<usize>,
    /// Retire: the peers that passed, by node index; whether it went.
    pub passed: Vec<usize>,
    pub went: bool,
    /// Check: the peer checked, by node index, and how it failed if it did.
    #[serde(default)]
    pub peer: Option<usize>,
    #[serde(default)]
    pub failed: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct File {
    pub blob: BlobHash,
    pub posted_hour: i64,
}

/// What one cell found: the plan's tables.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Summary {
    pub target: usize,
    pub delay_hours: u64,
    pub seed: u64,
    pub files: usize,
    pub hours: i64,
    /// Loss events (a file going to no reachable copy) by cause.
    pub lost_after_retirement: usize,
    pub lost_with_oscar: usize,
    pub lost_all_away: usize,
    pub lost_never_copied: usize,
    /// Of all loss events, those some node had counted at target in the 24
    /// hours before.
    pub lost_counted_at_target: usize,
    /// Hours each loss lasted (to the end of the run if it didn't end).
    pub lost_hours: Vec<i64>,
    /// Node-file-hours counted at target, and of those, wrong against the
    /// reachable copies, and wrong with Oscar's four counted as one.
    pub counted_at_target: usize,
    pub wrong: usize,
    pub wrong_oscar_as_one: usize,
    /// Wrong node-file-hours by cause; one may have several.
    pub wrong_partial: usize,
    pub wrong_away: usize,
    pub wrong_dropped: usize,
    pub wrong_oscar_gone: usize,
    /// Mean share of files under target, and with no reachable copy, over
    /// the hours from day 2.
    pub under_target_mean: f64,
    pub none_mean: f64,
    pub under_target_end: f64,
    pub picked: usize,
    pub retired: usize,
    pub cancelled: usize,
    pub unneeded: usize,
    pub at_once: usize,
    pub retired_lost_within_day: usize,
    /// Scarce files a node fetched within a day of retiring a copy.
    pub accommodated: usize,
    /// Each day's end: the share of the 16's held files that have at least
    /// the target reachable elsewhere.
    pub well_copied_share: Vec<f64>,
    /// Each day's end: the 16's room used.
    pub room_used: Vec<f64>,
    /// New files (posted from day 1), those still under target 24 hours
    /// after posting, and of those, the ones some node wanted with no room.
    pub new_files: usize,
    pub new_scarce_at_day: usize,
    pub new_scarce_no_room: usize,
    /// Oscar: files whose only reachable copies were his when he went;
    /// retirements before then that passed only by counting his endpoints
    /// apart, their files, and of those, the ones lost when he went.
    pub oscar_only: usize,
    pub retired_on_oscar_count: usize,
    pub retired_on_oscar_files: usize,
    pub retired_on_oscar_lost: usize,
    /// Hours until Oscar's-only files had a reachable copy again; -1 never.
    pub oscar_recovery_hours: Vec<i64>,
    /// Piece checks, and those that timed out against a peer that was
    /// online: none if the harness's wait cap tells the two apart.
    #[serde(default)]
    pub checks: usize,
    #[serde(default)]
    pub checks_timed_out_online: usize,
    pub wall_secs: u64,
    /// ADR 0051's variant ("a" to "de"); empty in cells run before it.
    #[serde(default)]
    pub scarcity: String,
}

impl Summary {
    pub fn cell(&self) -> String {
        match self.scarcity.as_str() {
            "" | "a" => format!("{} copies, {} h", self.target, self.delay_hours),
            v => format!(
                "{} copies, {} h, {}",
                self.target,
                self.delay_hours,
                v.to_uppercase()
            ),
        }
    }
}

/// Runs one cell into `s.dir`, and returns its report.
pub async fn run(s: &Settings) -> Result<Summary> {
    let started = Instant::now();
    osp_proto::clock::reset();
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
    let mut peers = Vec::new();
    for n in 0..NODES {
        let quota = if n < SUBSCRIBERS { QUOTA_MB } else { ROOMY_MB };
        let settings = SimSettings {
            serve_share: PARTIAL.contains(&n).then_some(0.5),
            ..base.clone()
        };
        peers.push(Peer::start(&s.dir, &net, &name(n), quota, settings).await?);
    }
    let index: HashMap<EndpointId, usize> = peers
        .iter()
        .enumerate()
        .map(|(n, p)| (p.media, n))
        .collect();

    let gardeners = found(&peers[ALICE].node, "Gardeners").await?;
    let community = gardeners.id;
    let scratch = s.dir.join("files");
    std::fs::create_dir_all(&scratch)?;
    let mut files: Vec<File> = Vec::new();
    let mut by_blob: HashMap<BlobHash, usize> = HashMap::new();
    Posted {
        founded: &gardeners,
        scratch: &scratch,
        seed: s.seed,
        files: &mut files,
        by_blob: &mut by_blob,
    }
    .post(&peers[ALICE], FIRST_FILES, 0)
    .await?;

    // Everyone subscribes through Alice, then knows everyone else.
    let alice_media = peers[ALICE].media;
    for p in &peers[..ALICE] {
        p.node
            .subscribe_community(&community, Some(alice_media))
            .await?;
    }
    for _ in 0..3 {
        join_all(peers[..ALICE].iter().map(|p| p.node.pull_communities())).await;
    }
    for (n, p) in peers[..ALICE].iter().enumerate() {
        for (m, q) in peers[..ALICE].iter().enumerate() {
            if n != m {
                add_contact(&p.node, community, q.media).await?;
            }
        }
    }
    let t0 = osp_proto::clock::now_ms();

    let mut hours_out = std::io::BufWriter::new(std::fs::File::create(s.dir.join("hours.jsonl"))?);
    let mut logged: Vec<Logged> = Vec::new();
    let mut hours: Vec<Hour> = Vec::new();
    let mut held: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); NODES];
    let mut away_until: BTreeMap<usize, i64> = BTreeMap::new();
    let mut dropped_until: BTreeMap<usize, i64> = BTreeMap::new();
    let mut alice_until: Option<i64> = None;
    let total_hours = s.days * 24;

    for hour in 0..total_hours {
        let (day, hh) = (hour / 24, hour % 24);
        // Who comes back, and Alice's visit ending.
        for (&n, &until) in away_until.clone().iter() {
            if until <= hour {
                peers[n].set_online(true);
                away_until.remove(&n);
            }
        }
        if alice_until.is_some_and(|u| u <= hour) {
            peers[ALICE].set_online(false);
            alice_until = None;
        }
        if hh == 0 && day >= 1 {
            if day >= ALICE_LEAVES_DAY {
                peers[ALICE].set_online(true);
                alice_until = Some(hour + ALICE_VISIT_HOURS);
            }
            Posted {
                founded: &gardeners,
                scratch: &scratch,
                seed: s.seed,
                files: &mut files,
                by_blob: &mut by_blob,
            }
            .post(&peers[ALICE], DAILY_FILES, hour)
            .await?;
            for (&n, &until) in dropped_until.clone().iter() {
                if until <= hour {
                    peers[n].node.set_community_quota(QUOTA_MB << 20).await?;
                    dropped_until.remove(&n);
                }
            }
            let mut free: Vec<usize> = (0..SUBSCRIBERS)
                .filter(|&n| ordinary(n) && peers[n].online())
                .collect();
            rng.shuffle(&mut free);
            for n in free.drain(..AWAY_A_DAY.min(free.len())) {
                let back = hour + 6 + rng.below(43) as i64;
                peers[n].set_online(false);
                away_until.insert(n, back);
                info!(node = name(n), back, "goes away");
            }
            if let Some(n) = free.pop() {
                peers[n].node.set_community_quota(DROPPED_MB << 20).await?;
                dropped_until.insert(n, hour + 24);
                info!(node = name(n), "drops its budget for a day");
            }
            if day == OSCAR_DAY {
                for n in OSCAR {
                    peers[n].set_online(false);
                }
                info!("Oscar's endpoints go");
            }
        }
        if day == ALICE_LEAVES_DAY && hh == 0 {
            info!("Alice is online only to post from now on");
        }

        let hour_began = Instant::now();
        info!(hour, "events done");
        for r in 0..ROUNDS_AN_HOUR {
            clock_to(t0 + hour * HOUR_MS + (r + 1) * ROUND_MS);
            let rounds = peers.iter().filter(|p| p.online()).map(|p| async move {
                let began = Instant::now();
                let done = p.node.pull_communities().await;
                (p.name.clone(), done, began.elapsed())
            });
            for (who, done, took) in join_all(rounds).await {
                if let Err(e) = done {
                    debug!("{who}'s round: {e:#}");
                }
                if took > Duration::from_secs(5) {
                    tracing::warn!(hour, round = r, "{who}'s round took {took:?}");
                }
            }
            for (n, p) in peers.iter().enumerate() {
                for d in p.node.take_community_decisions() {
                    logged.push(log(n, d, t0, &by_blob, &index));
                }
            }
        }

        // The end of the hour.
        let mut online = 0;
        for (n, p) in peers.iter().enumerate() {
            if p.online() {
                online |= bit(n);
                held[n] = p
                    .node
                    .community_held(&community)?
                    .iter()
                    .filter_map(|b| by_blob.get(b).copied())
                    .collect();
            }
        }
        let holders: Vec<u32> = (0..files.len())
            .map(|f| (0..NODES).filter(|&n| held[n].contains(&f)).map(bit).sum())
            .collect();
        let mut est = vec![Vec::new(); NODES];
        for (n, p) in peers[..ALICE].iter().enumerate() {
            if !p.online() {
                continue;
            }
            let mut row = vec![0u32; files.len()];
            for (blob, confirmed) in p.node.community_estimates(&community)? {
                if let Some(&f) = by_blob.get(&blob) {
                    row[f] = confirmed
                        .iter()
                        .filter_map(|(peer, _)| index.get(peer).copied())
                        .map(bit)
                        .sum();
                }
            }
            est[n] = row;
        }
        let h = Hour {
            hour,
            online,
            holders,
            est,
        };
        serde_json::to_writer(&mut hours_out, &h)?;
        hours_out.write_all(b"\n")?;
        hours.push(h);
        info!(hour, secs = hour_began.elapsed().as_secs_f64(), "hour done");
        if hh == 23 {
            info!(
                day,
                secs = started.elapsed().as_secs(),
                "{} copies, {} h: day done",
                s.target,
                s.delay_hours
            );
        }
    }
    hours_out.flush()?;
    let mut out = std::io::BufWriter::new(std::fs::File::create(s.dir.join("decisions.jsonl"))?);
    for l in &logged {
        serde_json::to_writer(&mut out, l)?;
        out.write_all(b"\n")?;
    }
    out.flush()?;
    std::fs::write(s.dir.join("files.json"), serde_json::to_string(&files)?)?;
    std::fs::remove_dir_all(&scratch).ok();

    let mut summary = analyze(s, &files, &hours, &logged);
    summary.wall_secs = started.elapsed().as_secs();
    std::fs::write(
        s.dir.join("summary.json"),
        serde_json::to_string_pretty(&summary)?,
    )?;
    std::fs::write(s.dir.join("report.md"), report(&[summary.clone()]))?;
    for p in peers {
        p.shutdown().await.ok();
    }
    Ok(summary)
}

/// Alice's files, and where to post more.
struct Posted<'a> {
    founded: &'a Founded,
    scratch: &'a Path,
    seed: u64,
    files: &'a mut Vec<File>,
    by_blob: &'a mut HashMap<BlobHash, usize>,
}

impl Posted<'_> {
    /// Alice's node posts `count` new files of 1 MiB, each in a note.
    async fn post(&mut self, alice: &Peer, count: usize, hour: i64) -> Result<()> {
        for _ in 0..count {
            let i = self.files.len();
            let bytes = file_bytes(self.seed, i, FILE_BYTES);
            let media = import(
                &alice.node,
                &self.founded.id,
                self.scratch,
                &format!("f{i}"),
                &bytes,
            )
            .await?;
            post(&alice.node, self.founded, &format!("file {i}"), media)?;
            self.by_blob.insert(media.blob, i);
            self.files.push(File {
                blob: media.blob,
                posted_hour: hour,
            });
        }
        Ok(())
    }
}

fn log(
    node: usize,
    d: CommunityDecision,
    t0: i64,
    by_blob: &HashMap<BlobHash, usize>,
    index: &HashMap<EndpointId, usize>,
) -> Logged {
    let hour_of = |at: i64| (at - t0).div_euclid(HOUR_MS);
    let file = |b: &BlobHash| by_blob.get(b).copied();
    let mut l = Logged {
        node,
        hour: 0,
        kind: String::new(),
        file: None,
        passed: Vec::new(),
        went: false,
        peer: None,
        failed: None,
    };
    match d {
        CommunityDecision::Fetch { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("fetch".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::NoRoom { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("no_room".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::Pick { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("pick".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::Retire {
            blob,
            passed,
            went,
            at_ms,
            ..
        } => {
            (l.kind, l.file, l.hour) = ("retire".into(), file(&blob), hour_of(at_ms));
            l.passed = passed
                .iter()
                .filter_map(|p| index.get(p).copied())
                .collect();
            l.went = went;
        }
        CommunityDecision::Unneeded { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("unneeded".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::AtOnce { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("at_once".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::TurnedOver { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("turned_over".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::PartLetGo { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("part_let_go".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::OwnKept { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("own_kept".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::OwnLetGo { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("own_let_go".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::Have { at_ms, .. } => (l.kind, l.hour) = ("have".into(), hour_of(at_ms)),
        CommunityDecision::Pulled { at_ms, .. } => {
            (l.kind, l.hour) = ("pulled".into(), hour_of(at_ms))
        }
        CommunityDecision::FillEnded { at_ms, .. } => {
            (l.kind, l.hour) = ("fill_ended".into(), hour_of(at_ms))
        }
        CommunityDecision::Named { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("named".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::AnnouncerChecked { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("announcer_checked".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::FailedPicked { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("failed_picked".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::Passed { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("passed".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::Check {
            blob,
            peer,
            failed,
            at_ms,
            ..
        } => {
            (l.kind, l.file, l.hour) = ("check".into(), file(&blob), hour_of(at_ms));
            l.peer = index.get(&peer).copied();
            l.failed = failed;
        }
        CommunityDecision::Eligible { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("eligible".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::DeferralClosed { blob, at_ms, .. } => {
            (l.kind, l.file, l.hour) = ("deferral_closed".into(), file(&blob), hour_of(at_ms))
        }
        CommunityDecision::Attempt {
            blob,
            peer,
            outcome,
            at_ms,
            ..
        } => {
            (l.kind, l.file, l.hour) = ("attempt".into(), file(&blob), hour_of(at_ms));
            l.peer = index.get(&peer).copied();
            l.failed = (outcome != "Completed").then_some(outcome);
        }
    }
    l
}

/// Reachable copies of file `f` at `h`, leaving out `without`: online, and
/// not a partial-file host. With `oscar_as_one`, his four count once.
fn reach(h: &Hour, f: usize, without: u32, oscar_as_one: bool) -> usize {
    let Some(&holders) = h.holders.get(f) else {
        return 0;
    };
    let m = holders & h.online & !partial_mask() & !without;
    if oscar_as_one {
        (m & !oscar_mask()).count_ones() as usize + usize::from(m & oscar_mask() != 0)
    } else {
        m.count_ones() as usize
    }
}

fn analyze(s: &Settings, files: &[File], hours: &[Hour], logged: &[Logged]) -> Summary {
    let t = s.target;
    let oscar_hour = OSCAR_DAY * 24;
    let mut sum = Summary {
        target: t,
        delay_hours: s.delay_hours,
        seed: s.seed,
        scarcity: s.scarcity.to_string(),
        files: files.len(),
        hours: hours.len() as i64,
        ..Summary::default()
    };
    let retires: Vec<&Logged> = logged.iter().filter(|l| l.kind == "retire").collect();
    let went: Vec<&Logged> = retires.iter().copied().filter(|l| l.went).collect();
    sum.picked = logged.iter().filter(|l| l.kind == "pick").count();
    sum.retired = went.len();
    sum.cancelled = retires.len() - went.len();
    sum.unneeded = logged.iter().filter(|l| l.kind == "unneeded").count();
    sum.at_once = logged.iter().filter(|l| l.kind == "at_once").count();
    for l in logged.iter().filter(|l| l.kind == "check") {
        sum.checks += 1;
        let online = usize::try_from(l.hour)
            .ok()
            .and_then(|i| hours.get(i))
            .zip(l.peer)
            .is_some_and(|(h, p)| h.online & bit(p) != 0);
        if online && l.failed.as_deref() == Some("Unreachable") {
            sum.checks_timed_out_online += 1;
        }
    }

    // Retirements before Oscar went that passed only by counting his four
    // apart.
    let on_oscar: Vec<&Logged> = went
        .iter()
        .copied()
        .filter(|l| l.hour < oscar_hour)
        .filter(|l| {
            let os = l.passed.iter().filter(|&&p| OSCAR.contains(&p)).count();
            os > 0 && l.passed.len() - os + 1 < t
        })
        .collect();
    sum.retired_on_oscar_count = on_oscar.len();
    let on_oscar_files: BTreeSet<usize> = on_oscar.iter().filter_map(|l| l.file).collect();
    sum.retired_on_oscar_files = on_oscar_files.len();

    // Losses.
    let counted_at = |h: &Hour, f: usize| -> bool {
        h.est
            .iter()
            .any(|row| row.get(f).is_some_and(|m| m.count_ones() as usize >= t))
    };
    // Each count below is of files: a file lost on several days counts
    // once under each cause it was lost to. The hours lost are per loss.
    let mut lost: [std::collections::BTreeSet<usize>; 6] = Default::default();
    let [
        counted,
        with_oscar,
        oscar_retired,
        after_retirement,
        never_copied,
        all_away,
    ] = &mut lost;
    for f in 0..files.len() {
        let mut had = false;
        let mut i = 0;
        while i < hours.len() {
            let h = &hours[i];
            if f >= h.holders.len() {
                i += 1;
                continue;
            }
            let r = reach(h, f, 0, false);
            if r > 0 {
                had = true;
                i += 1;
                continue;
            }
            // No reachable copy at hour i.
            let prev = (i > 0).then(|| &hours[i - 1]);
            let started_now =
                prev.is_some_and(|p| f < p.holders.len() && reach(p, f, 0, false) > 0);
            if !had || !started_now {
                i += 1;
                continue;
            }
            let p = prev.unwrap();
            let before = p.holders[f] & p.online & !partial_mask();
            let end = (i..hours.len())
                .find(|&j| reach(&hours[j], f, 0, false) > 0)
                .unwrap_or(hours.len());
            sum.lost_hours.push((end - i) as i64);
            let lo = i.saturating_sub(24);
            if hours[lo..i].iter().any(|h| counted_at(h, f)) {
                counted.insert(f);
            }
            let retired_by_online = went.iter().any(|l| {
                l.file == Some(f)
                    && l.hour <= h.hour
                    && l.hour >= h.hour - 7 * 24
                    && h.online & bit(l.node) != 0
            });
            if before & !oscar_mask() == 0 && before & oscar_mask() != 0 && h.hour >= oscar_hour {
                with_oscar.insert(f);
                if on_oscar_files.contains(&f) {
                    oscar_retired.insert(f);
                }
            } else if retired_by_online {
                after_retirement.insert(f);
            } else if p.holders[f] & !partial_mask() == bit(ALICE) {
                // Alice's was the only copy anywhere: a subscriber's copy
                // that's away makes it "all holders away", not this.
                never_copied.insert(f);
            } else {
                all_away.insert(f);
            }
            i = end;
        }
    }
    sum.lost_counted_at_target = counted.len();
    sum.lost_with_oscar = with_oscar.len();
    sum.retired_on_oscar_lost = oscar_retired.len();
    sum.lost_after_retirement = after_retirement.len();
    sum.lost_never_copied = never_copied.len();
    sum.lost_all_away = all_away.len();

    // Oscar's-only files when he went, and their recovery.
    if let Some(i) = hours.iter().position(|h| h.hour == oscar_hour - 1) {
        let h = &hours[i];
        for f in 0..h.holders.len() {
            let m = h.holders[f] & h.online & !partial_mask();
            if m != 0 && m & !oscar_mask() == 0 {
                sum.oscar_only += 1;
                let back = (i + 1..hours.len()).find(|&j| reach(&hours[j], f, 0, false) > 0);
                sum.oscar_recovery_hours
                    .push(back.map_or(-1, |j| (j - i) as i64));
            }
        }
    }

    // How wrong the estimates are.
    for h in hours {
        for (n, row) in h.est.iter().enumerate() {
            for (f, &m) in row.iter().enumerate() {
                if (m.count_ones() as usize) < t {
                    continue;
                }
                sum.counted_at_target += 1;
                let others = reach(h, f, bit(n), false);
                let ind_count =
                    (m & !oscar_mask()).count_ones() as usize + usize::from(m & oscar_mask() != 0);
                if ind_count < t || reach(h, f, bit(n), true) < t {
                    sum.wrong_oscar_as_one += 1;
                }
                if others >= t {
                    continue;
                }
                sum.wrong += 1;
                let holders = h.holders.get(f).copied().unwrap_or(0);
                let mut partial = false;
                let mut away = false;
                let mut dropped = false;
                let mut oscar_gone = false;
                for p in 0..NODES {
                    if m & bit(p) == 0 {
                        continue;
                    }
                    if PARTIAL.contains(&p) {
                        partial = true;
                    } else if h.online & bit(p) == 0 {
                        if OSCAR.contains(&p) {
                            oscar_gone = true;
                        } else {
                            away = true;
                        }
                    } else if holders & bit(p) == 0 {
                        dropped = true;
                    }
                }
                sum.wrong_partial += usize::from(partial);
                sum.wrong_away += usize::from(away);
                sum.wrong_dropped += usize::from(dropped);
                sum.wrong_oscar_gone += usize::from(oscar_gone);
            }
        }
    }

    // Files under target.
    let from = ALICE_LEAVES_DAY * 24;
    let (mut under, mut none, mut count) = (0.0, 0.0, 0.0);
    for h in hours.iter().filter(|h| h.hour >= from) {
        let n = h.holders.len();
        if n == 0 {
            continue;
        }
        let u = (0..n).filter(|&f| reach(h, f, 0, false) < t).count();
        let z = (0..n).filter(|&f| reach(h, f, 0, false) == 0).count();
        under += u as f64 / n as f64;
        none += z as f64 / n as f64;
        count += 1.0;
    }
    if count > 0.0 {
        sum.under_target_mean = under / count;
        sum.none_mean = none / count;
    }
    if let Some(h) = hours.last() {
        let n = h.holders.len().max(1);
        sum.under_target_end = (0..h.holders.len())
            .filter(|&f| reach(h, f, 0, false) < t)
            .count() as f64
            / n as f64;
    }
    sum.retired_lost_within_day = went
        .iter()
        .filter(|l| {
            let Some(f) = l.file else { return false };
            hours
                .iter()
                .filter(|h| h.hour > l.hour && h.hour <= l.hour + 24)
                .any(|h| f < h.holders.len() && reach(h, f, 0, false) == 0)
        })
        .count();

    // Useful redistribution: scarce files fetched by a node within a day of
    // it retiring a copy.
    let mut accommodated = BTreeSet::new();
    for i in 1..hours.len() {
        let (p, h) = (&hours[i - 1], &hours[i]);
        for f in 0..h.holders.len() {
            let gained = h.holders[f] & !p.holders.get(f).copied().unwrap_or(0);
            for n in 0..SUBSCRIBERS {
                if gained & bit(n) == 0 || reach(p, f, 0, false) >= t {
                    continue;
                }
                if went
                    .iter()
                    .any(|l| l.node == n && l.hour <= h.hour && l.hour >= h.hour - 24)
                {
                    accommodated.insert((n, f));
                }
            }
        }
    }
    sum.accommodated = accommodated.len();
    for h in hours.iter().filter(|h| h.hour % 24 == 23) {
        let (mut held, mut well) = (0usize, 0usize);
        for n in 0..SUBSCRIBERS {
            for f in 0..h.holders.len() {
                if h.holders[f] & bit(n) != 0 {
                    held += 1;
                    if reach(h, f, bit(n), false) >= t {
                        well += 1;
                    }
                }
            }
        }
        sum.well_copied_share.push(if held == 0 {
            0.0
        } else {
            well as f64 / held as f64
        });
        let room = (SUBSCRIBERS as u64 * QUOTA_MB) as f64;
        sum.room_used
            .push(held as f64 * (FILE_BYTES as f64 / (1 << 20) as f64) / room);
    }
    for (f, file) in files.iter().enumerate() {
        if file.posted_hour < 24 {
            continue;
        }
        let at = file.posted_hour + 24;
        let Some(h) = hours.iter().find(|h| h.hour == at) else {
            continue;
        };
        sum.new_files += 1;
        if reach(h, f, 0, false) < t {
            sum.new_scarce_at_day += 1;
            if logged.iter().any(|l| {
                l.kind == "no_room"
                    && l.file == Some(f)
                    && l.hour >= file.posted_hour
                    && l.hour <= at
            }) {
                sum.new_scarce_no_room += 1;
            }
        }
    }
    sum
}

/// The plan's tables for `cells`, one row each.
pub fn report(cells: &[Summary]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "| Cell | Seed | Lost after a retirement | With Oscar | All holders away | Never copied | Counted at target, then lost | Hours lost (median, max) |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    for c in cells {
        let mut l: Vec<f64> = c.lost_hours.iter().map(|&h| h as f64).collect();
        l.sort_by(f64::total_cmp);
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {}, {} |",
            c.cell(),
            c.seed,
            c.lost_after_retirement,
            c.lost_with_oscar,
            c.lost_all_away,
            c.lost_never_copied,
            c.lost_counted_at_target,
            show(quantile(&l, 0.5)),
            show(l.last().copied()),
        );
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| Cell | Seed | Counted at target | Wrong | Wrong, Oscar as one | Partial host | Away | Dropped | Oscar gone |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for c in cells {
        let n = c.counted_at_target;
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            c.cell(),
            c.seed,
            n,
            pct(c.wrong, n),
            pct(c.wrong_oscar_as_one, n),
            pct(c.wrong_partial, n),
            pct(c.wrong_away, n),
            pct(c.wrong_dropped, n),
            pct(c.wrong_oscar_gone, n),
        );
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| Cell | Seed | Under target (mean from day 2, end) | None (mean) | Picked | Retired | Cancelled | Unneeded | At once | Retired, lost within a day |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for c in cells {
        let _ = writeln!(
            out,
            "| {} | {} | {:.1}%, {:.1}% | {:.1}% | {} | {} | {} | {} | {} | {} |",
            c.cell(),
            c.seed,
            100.0 * c.under_target_mean,
            100.0 * c.under_target_end,
            100.0 * c.none_mean,
            c.picked,
            c.retired,
            c.cancelled,
            c.unneeded,
            c.at_once,
            c.retired_lost_within_day,
        );
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| Cell | Seed | Scarce files accommodated | Held files well copied (day 2, 5, last) | Room used (last day) | New files | Still scarce after a day | Of those, no room |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    for c in cells {
        let at = |v: &[f64], i: usize| {
            v.get(i)
                .map_or("–".into(), |x| format!("{:.0}%", 100.0 * x))
        };
        let last = c.well_copied_share.len().saturating_sub(1);
        let _ = writeln!(
            out,
            "| {} | {} | {} | {}, {}, {} | {} | {} | {} | {} |",
            c.cell(),
            c.seed,
            c.accommodated,
            at(&c.well_copied_share, 2),
            at(&c.well_copied_share, 5),
            at(&c.well_copied_share, last),
            at(&c.room_used, c.room_used.len().saturating_sub(1)),
            c.new_files,
            pct(c.new_scarce_at_day, c.new_files),
            c.new_scarce_no_room,
        );
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| Cell | Seed | Oscar's only, when he went | Back (hours: median, max; never) | Retired on his count | Their files | Lost when he went |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    for c in cells {
        let mut back: Vec<f64> = c
            .oscar_recovery_hours
            .iter()
            .filter(|&&h| h >= 0)
            .map(|&h| h as f64)
            .collect();
        back.sort_by(f64::total_cmp);
        let never = c.oscar_recovery_hours.iter().filter(|&&h| h < 0).count();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {}, {}; {} | {} | {} | {} |",
            c.cell(),
            c.seed,
            c.oscar_only,
            show(quantile(&back, 0.5)),
            show(back.last().copied()),
            never,
            c.retired_on_oscar_count,
            c.retired_on_oscar_files,
            c.retired_on_oscar_lost,
        );
    }
    let _ = writeln!(out);
    for c in cells {
        let _ = writeln!(
            out,
            "- {}, seed {}: {} piece checks, {} timed out against a peer that was online; {} s",
            c.cell(),
            c.seed,
            c.checks,
            c.checks_timed_out_online,
            c.wall_secs
        );
    }
    out
}

/// Whether each cell qualifies by the plan's rule, and which is preferred:
/// no loss after a retirement, some scarce file accommodated, and new files
/// still scarce after a day within 5 points of the best share among the
/// cells run on the same seed. The preferred cell is the smallest that
/// qualifies on every seed it ran on.
pub fn decide(cells: &[Summary]) -> String {
    let share = |c: &Summary| {
        if c.new_files == 0 {
            1.0
        } else {
            c.new_scarce_at_day as f64 / c.new_files as f64
        }
    };
    let best = |seed: u64| {
        cells
            .iter()
            .filter(|c| c.seed == seed)
            .map(share)
            .fold(f64::INFINITY, f64::min)
    };
    let mut out = String::new();
    let _ = writeln!(
        out,
        "| Cell | Seed | No loss after a retirement | Redistributes | New files scarce within 5 points of the seed's best | Qualifies |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    // (target, delay) -> (seeds run, seeds qualified).
    let mut by_cell: std::collections::BTreeMap<(usize, u64), (usize, usize)> = Default::default();
    for c in cells {
        let safe = c.lost_after_retirement == 0;
        let redistributes = c.accommodated > 0 && c.retired > 0;
        let b = best(c.seed);
        let close = share(c) <= b + 0.05;
        let ok = safe && redistributes && close;
        let e = by_cell.entry((c.target, c.delay_hours)).or_default();
        e.0 += 1;
        e.1 += usize::from(ok);
        let yes = |b: bool| if b { "yes" } else { "no" };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} ({:.1}%, best {:.1}%) | {} |",
            c.cell(),
            c.seed,
            yes(safe),
            yes(redistributes),
            yes(close),
            100.0 * share(c),
            100.0 * b,
            yes(ok)
        );
    }
    let _ = writeln!(out);
    for (&(t, d), &(ran, passed)) in &by_cell {
        if ran > 1 {
            let _ = writeln!(
                out,
                "- {t} copies, {d} h: qualifies on {passed} of {ran} seeds"
            );
        }
    }
    match by_cell
        .iter()
        .find(|(_, (ran, passed))| passed == ran)
        .map(|(k, _)| k)
    {
        Some((t, d)) => {
            let _ = writeln!(out, "\nPreferred: **{t} copies, {d} h**.");
        }
        None => {
            let _ = writeln!(
                out,
                "\nNo cell qualifies on every seed it ran on: the maintainer chooses from the tables."
            );
        }
    }
    out
}

/// Analyzes a finished cell again from the hours, decisions and files it
/// saved, so a fix to the analysis reaches cells already run, and writes
/// its `summary.json` again. Keeps `old`'s wall time.
fn reanalyze(cell: &Path, old: Summary) -> Result<Summary> {
    let read_lines = |name: &str| -> Result<Vec<String>> {
        let text = std::fs::read_to_string(cell.join(name))
            .with_context(|| cell.join(name).display().to_string())?;
        Ok(text.lines().map(str::to_owned).collect())
    };
    let hours: Vec<Hour> = read_lines("hours.jsonl")?
        .iter()
        .map(|l| serde_json::from_str(l))
        .collect::<Result<_, _>>()?;
    let logged: Vec<Logged> = read_lines("decisions.jsonl")?
        .iter()
        .map(|l| serde_json::from_str(l))
        .collect::<Result<_, _>>()?;
    let files: Vec<File> =
        serde_json::from_str(&std::fs::read_to_string(cell.join("files.json"))?)?;
    let s = Settings {
        dir: cell.to_path_buf(),
        seed: old.seed,
        target: old.target,
        delay_hours: old.delay_hours,
        days: 0,
        scarcity: old.scarcity.parse().unwrap_or_default(),
    };
    let mut summary = analyze(&s, &files, &hours, &logged);
    summary.wall_secs = old.wall_secs;
    std::fs::write(
        cell.join("summary.json"),
        serde_json::to_string_pretty(&summary)?,
    )?;
    Ok(summary)
}

/// Reads every `summary.json` under `dir`, each analyzed again.
pub fn summaries(dir: &Path) -> Result<Vec<Summary>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let cell = entry?.path();
        let path = cell.join("summary.json");
        if path.exists() {
            let text = std::fs::read_to_string(&path)?;
            let old: Summary =
                serde_json::from_str(&text).with_context(|| path.display().to_string())?;
            out.push(reanalyze(&cell, old)?);
        }
    }
    out.sort_by(|a, b| {
        (a.seed, a.target, a.delay_hours, &a.scarcity).cmp(&(
            b.seed,
            b.target,
            b.delay_hours,
            &b.scarcity,
        ))
    });
    Ok(out)
}
