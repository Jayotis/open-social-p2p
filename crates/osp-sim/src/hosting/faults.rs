//! ADR 0051's fault world (its "Exploring before choosing", world 2): part
//! 1a's world (`grid`) for 7 days, with the cases the ADR adds, to compare
//! its scarcity variants on the same seed.
//!
//! As in part 1a, sixteen subscribers keep Gardeners' files, three of them
//! partial-file hosts. Alice posts 40 files of 1 MiB on day 0 and 4 a day
//! after. From day 2 she's online only 4 hours a day, to post them. Each
//! day from day 1, two ordinary subscribers go away for 6 to 48 hours and
//! one drops its budget to 5 MiB for the day. Budgets are 20 MiB
//! (`--quota-mb`), just above what the files need at the target, so room is
//! tight from the start. Oscar isn't here. Added:
//!
//! - **Dishonest claims.** Six more subscribers hold nothing (1 MiB budgets)
//!   and claim files they don't hold (`SimSettings::false_claims`). Two
//!   claim every file, one of them often busy (a single place for
//!   strangers). Three collude, claiming the files Sub-03 posts for them
//!   from the moment they're posted. One claims each of those only 23 hours
//!   after it was posted, just before its deferral would end. A liar that's
//!   caught claims again at its next `have`.
//! - **Busy holders, and files really scarce.** From day 1, at 06:00 each
//!   day, Sub-03 posts two files only it holds, one the colluders claim and
//!   one they don't, and Sub-04, with two places for strangers, posts one.
//!   Sub-05 posts an older file before hour 0 and goes away at once. It
//!   comes back on day 4 for 4 hours, the file's only holder, then leaves.
//! - **Subscribers leaving.** Sub-06 unsubscribes at the start of day 4,
//!   and Sub-05 at the end of its 4 hours. Both stay online.
//! - **Correlated departures.** At the start of day 5, four ordinary
//!   subscribers online that hold the same file go together, their
//!   confirmations current. Two come back 12 hours later, two never do.
//!
//! The harness records, each hour, who holds each file whole, who's online,
//! and what each node sent and counted, along with every node's decisions;
//! `analyze` turns them into ADR 0051's measures.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt::Write as _,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use iroh::EndpointId;
use n0_future::join_all;
use osp_node::{
    FalseClaims, SimSettings,
    community::{CommunityDecision, CommunityDiag, CommunityTraffic, Scarcity},
    simnet::SimNet,
};
use osp_proto::{BlobHash, rpc::ClientRequest};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use super::{
    Founded, HOUR_MS, Key, MINUTE_MS, NETWORK_WAIT, Peer, ROUND_MS, add_contact, call, clock_to,
    cpu_secs, file_bytes, found, import, label, pct, post_to, quantile, show,
};
use crate::month::rng::Rng;

const SUBSCRIBERS: usize = 16;
/// The partial-file hosts among the subscribers.
const PARTIAL: [usize; 3] = [13, 14, 15];
/// Posts files only it holds: one a day the colluders claim, one they don't.
const POSTER: usize = 3;
/// Posts a file a day only it holds, with few places for strangers.
const BUSY_HOLDER: usize = 4;
const BUSY_PLACES: usize = 2;
/// The older file's only holder: away from hour 0 until `OLD_BACK_HOUR`,
/// online `OLD_STAYS_HOURS`, then unsubscribed.
const OLD_HOLDER: usize = 5;
const OLD_BACK_HOUR: i64 = 4 * 24 + 8;
const OLD_STAYS_HOURS: i64 = 4;
/// Unsubscribes at the start of `LEAVE_DAY`.
const LEAVER: usize = 6;
const LEAVE_DAY: i64 = 4;
/// The liars: two claim every file, the second with a single place for
/// strangers; three collude on Sub-03's targets; one claims each target
/// `LATE_AFTER_HOURS` after it was posted.
const CLAIM_ALL: [usize; 2] = [16, 17];
const BUSY_LIAR: usize = 17;
const COLLUDERS: [usize; 3] = [18, 19, 20];
const LATE: usize = 21;
const LATE_AFTER_HOURS: i64 = 23;
const LIARS: std::ops::Range<usize> = 16..22;
const ALICE: usize = 22;
const NODES: usize = 23;
const LIAR_QUOTA_MB: u64 = 1;
const DROPPED_MB: u64 = 5;
const ROOMY_MB: u64 = 1024;
const FIRST_FILES: usize = 40;
const DAILY_FILES: usize = 4;
const FILE_BYTES: usize = 1 << 20;
const ALICE_LEAVES_DAY: i64 = 2;
const ALICE_VISIT_HOURS: i64 = 4;
const AWAY_A_DAY: usize = 2;
/// The hour of the day Sub-03 and Sub-04 post.
const SINGLE_HOUR: i64 = 6;
const DEPART_DAY: i64 = 5;
const DEPARTING: usize = 4;
const RETURN_AFTER_HOURS: i64 = 12;
/// Copies elsewhere the nodes aim for: the node's own, unchanged.
const TARGET: usize = 3;
const ROUNDS_AN_HOUR: i64 = HOUR_MS / ROUND_MS;

pub struct Settings {
    pub dir: PathBuf,
    pub seed: u64,
    pub days: i64,
    pub quota_mb: u64,
    pub scarcity: Scarcity,
    /// When the test clock starts, in Unix milliseconds, so variant A's
    /// UTC days begin at the same hours in every run; None starts it at
    /// the time the run is launched.
    pub clock_start: Option<i64>,
    /// Files a node's plan may hold room for at once, while copies are let
    /// go for them: the node's own (8) unless set.
    pub room_files: usize,
    /// Most whole copies of one file a node sends an hour: the node's own
    /// (none) unless set.
    pub file_copies: usize,
}

fn bit(n: usize) -> u64 {
    1 << n
}

fn mask(nodes: impl IntoIterator<Item = usize>) -> u64 {
    nodes.into_iter().map(bit).sum()
}

fn liar(n: usize) -> bool {
    LIARS.contains(&n)
}

/// A subscriber with no part in the added cases: one that may go away,
/// drop its budget, or leave with the correlated departure.
fn ordinary(n: usize) -> bool {
    n < SUBSCRIBERS
        && !PARTIAL.contains(&n)
        && ![POSTER, BUSY_HOLDER, OLD_HOLDER, LEAVER].contains(&n)
}

fn name(n: usize) -> String {
    match n {
        ALICE => "Alice".into(),
        BUSY_LIAR => format!("Liar-busy-{n}"),
        n if CLAIM_ALL.contains(&n) => format!("Liar-all-{n}"),
        n if COLLUDERS.contains(&n) => format!("Colluder-{n}"),
        LATE => format!("Liar-late-{n}"),
        n if PARTIAL.contains(&n) => format!("Partial-{n:02}"),
        n => format!("Sub-{n:02}"),
    }
}

/// Who posted a file, and what it's for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// Alice's.
    Alice,
    /// Sub-03's, claimed by the colluders, and late by the late liar.
    Targeted,
    /// Sub-03's, claimed by no liar but those claiming everything.
    Control,
    /// Sub-04's, the busy holder's.
    Busy,
    /// Sub-05's, older than the run.
    Old,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct File {
    pub blob: BlobHash,
    /// -1 for the older file.
    pub posted_hour: i64,
    pub kind: Kind,
    pub poster: usize,
}

/// The end of one hour.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Hour {
    pub hour: i64,
    pub online: u64,
    /// Nodes gone for good by now: unsubscribed, or away never to return.
    pub gone: u64,
    /// For each file posted so far, the nodes holding it whole, a node away
    /// counted by what it held when it went.
    pub holders: Vec<u64>,
    /// What each node sent this hour: file bytes, and everything.
    pub media: Vec<u64>,
    pub upload: Vec<u64>,
    /// What every node's community rounds did this hour, counted.
    pub diag: CommunityDiag,
    pub cpu_secs: f64,
    pub rounds: usize,
}

/// A decision a node made.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Logged {
    pub node: usize,
    /// Minutes from hour 0.
    pub min: i64,
    pub kind: String,
    pub file: Option<usize>,
    pub peer: Option<usize>,
    /// A fetch's or a deferral's why; a check's failure; an attempt's end.
    pub what: Option<String>,
    /// Retire: whether the copy went. Attempt: a partial copy. Check: a
    /// release's.
    pub went: bool,
    /// Fetch: claims counted. Eligible and closed: the node's online ms
    /// since the deferral began. Attempt: the source's tier.
    pub n: i64,
}

/// What a run saves besides its hours, decisions and files.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Meta {
    pub seed: u64,
    pub days: i64,
    pub quota_mb: u64,
    pub scarcity: String,
    /// The correlated departure: who went, and who came back.
    pub departed: Vec<usize>,
    pub returned: Vec<usize>,
    /// Each liar's first claim of each file to each node: (node, liar,
    /// file, minute).
    pub first_claims: Vec<(usize, usize, usize, i64)>,
    pub haves: usize,
    pub wall_secs: u64,
    /// The test clock at hour 0, in Unix milliseconds; 0 in runs before
    /// it was kept.
    #[serde(default)]
    pub hour0_ms: i64,
    /// Files a node's plan may hold room for at once (1 in runs before the
    /// setting).
    #[serde(default = "one")]
    pub room_files: usize,
    /// Most whole copies of one file a node sends an hour, 0 for no limit
    /// (none in runs before the setting).
    #[serde(default)]
    pub file_copies: usize,
}

fn one() -> usize {
    1
}

/// Runs the world into `s.dir`, and returns its report.
pub async fn run(s: &Settings) -> Result<String> {
    let started = Instant::now();
    osp_proto::clock::reset();
    if let Some(ms) = s.clock_start {
        osp_proto::clock::start_at(ms);
    }
    osp_node::community::set_network_wait(NETWORK_WAIT);
    let net = SimNet::new(s.seed);
    let mut rng = Rng::new(s.seed);
    let base = SimSettings {
        community_disk_floor: 0,
        record_community_decisions: true,
        own_community_rounds: false,
        scarcity: s.scarcity,
        // A world of counted copies: stage 9b's counting (ADR 0047,
        // amended 2026-12-10).
        community_counting: true,
        community_room_files: s.room_files,
        community_file_copies_an_hour: s.file_copies,
        ..SimSettings::default()
    };
    // What the colluders claim, and the late liar: Sub-03's targets, as
    // they come.
    let colluded: Arc<RwLock<HashSet<BlobHash>>> = Arc::default();
    let late: Arc<RwLock<HashSet<BlobHash>>> = Arc::default();
    let claiming = |set: &Arc<RwLock<HashSet<BlobHash>>>| {
        let set = set.clone();
        FalseClaims(Arc::new(move |_, b| {
            set.read().unwrap_or_else(|e| e.into_inner()).contains(b)
        }))
    };
    let mut peers = Vec::new();
    for n in 0..NODES {
        let quota = match n {
            ALICE => ROOMY_MB,
            n if liar(n) => LIAR_QUOTA_MB,
            _ => s.quota_mb,
        };
        let false_claims = match n {
            n if CLAIM_ALL.contains(&n) => Some(FalseClaims(Arc::new(|_, _| true))),
            n if COLLUDERS.contains(&n) => Some(claiming(&colluded)),
            LATE => Some(claiming(&late)),
            _ => None,
        };
        let settings = SimSettings {
            serve_share: PARTIAL.contains(&n).then_some(0.5),
            false_claims,
            stranger_places: match n {
                BUSY_HOLDER => BUSY_PLACES,
                BUSY_LIAR => 1,
                _ => base.stranger_places,
            },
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
    let mut posting = Posting {
        founded: &gardeners,
        scratch: &scratch,
        seed: s.seed,
        files: &mut files,
        by_blob: &mut by_blob,
    };
    for _ in 0..FIRST_FILES {
        posting.post(&peers, ALICE, Kind::Alice, 0, &[]).await?;
    }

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
    // The older file: Sub-05 holds it, Alice's node has its note, and
    // Sub-05 goes before anyone could fetch it.
    posting
        .post(&peers, OLD_HOLDER, Kind::Old, -1, &[ALICE])
        .await?;
    peers[OLD_HOLDER].set_online(false);
    for p in &peers {
        p.node.take_community_decisions();
    }
    let t0 = osp_proto::clock::now_ms();

    let mut hours_out = std::io::BufWriter::new(std::fs::File::create(s.dir.join("hours.jsonl"))?);
    let mut decisions_out =
        std::io::BufWriter::new(std::fs::File::create(s.dir.join("decisions.jsonl"))?);
    let mut meta = Meta {
        seed: s.seed,
        days: s.days,
        quota_mb: s.quota_mb,
        scarcity: s.scarcity.to_string(),
        room_files: s.room_files,
        file_copies: s.file_copies,
        hour0_ms: t0,
        ..Meta::default()
    };
    let mut first_claims: BTreeMap<(usize, usize, usize), i64> = BTreeMap::new();
    // What each node holds at hour 0, Sub-05 away included; and what each
    // has sent and counted so far, the setup's work, left out of hour 0.
    let mut held: Vec<BTreeSet<usize>> = Vec::new();
    for p in &peers {
        held.push(
            p.node
                .community_held(&community)?
                .iter()
                .filter_map(|b| by_blob.get(b).copied())
                .collect(),
        );
    }
    let mut away_until: BTreeMap<usize, i64> = BTreeMap::new();
    let mut dropped_until: BTreeMap<usize, i64> = BTreeMap::new();
    let mut alice_until: Option<i64> = None;
    let mut late_due: Vec<(i64, BlobHash)> = Vec::new();
    let mut gone = 0u64;
    let mut traffic_start: Vec<CommunityTraffic> =
        peers.iter().map(|p| p.node.community_traffic()).collect();
    let mut diag_start: Vec<CommunityDiag> =
        peers.iter().map(|p| p.node.community_diag()).collect();
    let total_hours = s.days * 24;

    for hour in 0..total_hours {
        let (day, hh) = (hour / 24, hour % 24);
        let cpu_began = cpu_secs();
        clock_to(t0 + hour * HOUR_MS);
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
        if hour == OLD_BACK_HOUR {
            peers[OLD_HOLDER].set_online(true);
            info!("Sub-05 is back with the older file, for {OLD_STAYS_HOURS} hours");
        }
        if hour == OLD_BACK_HOUR + OLD_STAYS_HOURS {
            leave(&peers[OLD_HOLDER], community).await;
            gone |= bit(OLD_HOLDER);
        }
        if hh == 0 && day == LEAVE_DAY {
            leave(&peers[LEAVER], community).await;
            gone |= bit(LEAVER);
        }
        if hh == 0 && day >= 1 {
            if day >= ALICE_LEAVES_DAY {
                peers[ALICE].set_online(true);
                alice_until = Some(hour + ALICE_VISIT_HOURS);
            }
            let mut posting = Posting {
                founded: &gardeners,
                scratch: &scratch,
                seed: s.seed,
                files: &mut files,
                by_blob: &mut by_blob,
            };
            for _ in 0..DAILY_FILES {
                posting.post(&peers, ALICE, Kind::Alice, hour, &[]).await?;
            }
            for (&n, &until) in dropped_until.clone().iter() {
                if until <= hour {
                    peers[n].node.set_community_quota(s.quota_mb << 20).await?;
                    dropped_until.remove(&n);
                }
            }
            let departed = mask(meta.departed.iter().copied());
            let mut free: Vec<usize> = (0..SUBSCRIBERS)
                .filter(|&n| ordinary(n) && peers[n].online() && departed & bit(n) == 0)
                .collect();
            rng.shuffle(&mut free);
            for n in free.drain(..AWAY_A_DAY.min(free.len())) {
                let back = hour + 6 + rng.below(43) as i64;
                peers[n].set_online(false);
                away_until.insert(n, back);
                debug!(node = name(n), back, "goes away");
            }
            if let Some(n) = free.pop() {
                peers[n].node.set_community_quota(DROPPED_MB << 20).await?;
                dropped_until.insert(n, hour + 24);
            }
            if day == DEPART_DAY {
                let group = departing(&held, &peers, &free);
                for (i, &n) in group.iter().enumerate() {
                    peers[n].set_online(false);
                    if i < group.len() / 2 {
                        away_until.insert(n, hour + RETURN_AFTER_HOURS);
                        meta.returned.push(n);
                    } else {
                        gone |= bit(n);
                    }
                }
                info!(
                    "the correlated departure: {:?}",
                    group.iter().map(|&n| name(n)).collect::<Vec<_>>()
                );
                meta.departed = group;
            }
        }
        if hh == SINGLE_HOUR && day >= 1 {
            let mut posting = Posting {
                founded: &gardeners,
                scratch: &scratch,
                seed: s.seed,
                files: &mut files,
                by_blob: &mut by_blob,
            };
            let target = posting
                .post(&peers, POSTER, Kind::Targeted, hour, &[])
                .await?;
            colluded
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .insert(target);
            late_due.push((hour + LATE_AFTER_HOURS, target));
            posting
                .post(&peers, POSTER, Kind::Control, hour, &[])
                .await?;
            posting
                .post(&peers, BUSY_HOLDER, Kind::Busy, hour, &[])
                .await?;
        }
        late_due.retain(|&(at, blob)| {
            if at <= hour {
                late.write().unwrap_or_else(|e| e.into_inner()).insert(blob);
            }
            at > hour
        });

        let mut rounds = 0;
        for r in 0..ROUNDS_AN_HOUR {
            clock_to(t0 + hour * HOUR_MS + (r + 1) * ROUND_MS);
            let online: Vec<&Peer> = peers.iter().filter(|p| p.online()).collect();
            rounds += online.len();
            let done = join_all(online.iter().map(|p| async move {
                let began = Instant::now();
                let done = p.node.pull_communities().await;
                (p.name.clone(), done, began.elapsed())
            }))
            .await;
            for (who, done, took) in done {
                if let Err(e) = done {
                    debug!("{who}'s round: {e:#}");
                }
                if took > Duration::from_secs(5) {
                    warn!(hour, round = r, "{who}'s round took {took:?}");
                }
            }
            for (n, p) in peers.iter().enumerate() {
                for d in p.node.take_community_decisions() {
                    if let CommunityDecision::Have {
                        peer,
                        held: claimed,
                        at_ms,
                        ..
                    } = &d
                    {
                        meta.haves += 1;
                        if let Some(&l) = index.get(peer).filter(|&&l| liar(l)) {
                            for f in claimed.iter().filter_map(|b| by_blob.get(b)) {
                                first_claims
                                    .entry((n, l, *f))
                                    .or_insert((at_ms - t0) / MINUTE_MS);
                            }
                        }
                        continue;
                    }
                    if let Some(l) = log(n, d, t0, &by_blob, &index) {
                        serde_json::to_writer(&mut decisions_out, &l)?;
                        decisions_out.write_all(b"\n")?;
                    }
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
        let holders: Vec<u64> = (0..files.len())
            .map(|f| mask((0..NODES).filter(|&n| held[n].contains(&f))))
            .collect();
        let traffic: Vec<CommunityTraffic> =
            peers.iter().map(|p| p.node.community_traffic()).collect();
        let sent: Vec<CommunityTraffic> = traffic
            .iter()
            .zip(&traffic_start)
            .map(|(a, b)| a.since(b))
            .collect();
        traffic_start = traffic;
        let diag_now: Vec<CommunityDiag> = peers.iter().map(|p| p.node.community_diag()).collect();
        let diag = diag_now
            .iter()
            .zip(&diag_start)
            .fold(CommunityDiag::default(), |sum, (a, b)| {
                sum.plus(&a.since(b))
            });
        diag_start = diag_now;
        let h = Hour {
            hour,
            online,
            gone,
            holders,
            media: sent.iter().map(|t| t.media_bytes).collect(),
            upload: sent
                .iter()
                .map(|t| t.record_bytes + t.have_bytes + t.media_bytes + t.check_bytes)
                .collect(),
            diag,
            cpu_secs: cpu_secs() - cpu_began,
            rounds,
        };
        serde_json::to_writer(&mut hours_out, &h)?;
        hours_out.write_all(b"\n")?;
        if hh == 23 {
            hours_out.flush()?;
            decisions_out.flush()?;
            info!(
                day,
                secs = started.elapsed().as_secs(),
                variant = %s.scarcity,
                "day done"
            );
        }
    }
    hours_out.flush()?;
    decisions_out.flush()?;
    drop((hours_out, decisions_out));
    meta.first_claims = first_claims
        .into_iter()
        .map(|((n, l, f), at)| (n, l, f, at))
        .collect();
    meta.wall_secs = started.elapsed().as_secs();
    std::fs::write(s.dir.join("files.json"), serde_json::to_string(&files)?)?;
    std::fs::write(s.dir.join("meta.json"), serde_json::to_string(&meta)?)?;
    std::fs::remove_dir_all(&scratch).ok();
    for p in peers {
        p.shutdown().await.ok();
    }
    // The run's own report and key, written once, as it ends.
    let (text, key) = table(&s.dir)?;
    std::fs::write(s.dir.join("report.md"), &text)?;
    key.write(&s.dir)?;
    Ok(text)
}

/// `peer` unsubscribes for good, and stays online.
async fn leave(peer: &Peer, community: osp_proto::CommunityId) {
    match call(
        &peer.node,
        ClientRequest::CommunityUnsubscribe { community },
    )
    .await
    {
        Ok(_) => info!("{} unsubscribes", peer.name),
        Err(e) => warn!("{} didn't unsubscribe: {e:#}", peer.name),
    }
}

/// The correlated departure's nodes: of the ordinary subscribers online and
/// still free today, those holding the file most of them hold, the ones
/// holding most first.
fn departing(held: &[BTreeSet<usize>], peers: &[Peer], free: &[usize]) -> Vec<usize> {
    let candidates: Vec<usize> = free
        .iter()
        .copied()
        .filter(|&n| peers[n].online())
        .collect();
    let mut by_file: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &n in &candidates {
        for &f in &held[n] {
            by_file.entry(f).or_default().push(n);
        }
    }
    let Some((_, mut group)) = by_file.into_iter().max_by_key(|(f, h)| (h.len(), *f)) else {
        return Vec::new();
    };
    group.sort_by_key(|&n| (std::cmp::Reverse(held[n].len()), n));
    group.truncate(DEPARTING);
    group
}

/// Where and how files are posted.
struct Posting<'a> {
    founded: &'a Founded,
    scratch: &'a Path,
    seed: u64,
    files: &'a mut Vec<File>,
    by_blob: &'a mut HashMap<BlobHash, usize>,
}

impl Posting<'_> {
    /// A new file of 1 MiB, imported at `poster`'s node, and Alice's note
    /// naming it written there and into each of `also`.
    async fn post(
        &mut self,
        peers: &[Peer],
        poster: usize,
        kind: Kind,
        hour: i64,
        also: &[usize],
    ) -> Result<BlobHash> {
        let i = self.files.len();
        let bytes = file_bytes(self.seed, i, FILE_BYTES);
        let node = &peers[poster].node;
        let media = import(
            node,
            &self.founded.id,
            self.scratch,
            &format!("f{i}"),
            &bytes,
        )
        .await?;
        let mut nodes = vec![node.as_ref()];
        nodes.extend(also.iter().map(|&n| peers[n].node.as_ref()));
        post_to(&nodes, self.founded, &format!("file {i}"), media)?;
        self.by_blob.insert(media.blob, i);
        self.files.push(File {
            blob: media.blob,
            posted_hour: hour,
            kind,
            poster,
        });
        Ok(media.blob)
    }
}

/// `d` as the run keeps it; None for kinds it doesn't.
fn log(
    node: usize,
    d: CommunityDecision,
    t0: i64,
    by_blob: &HashMap<BlobHash, usize>,
    index: &HashMap<EndpointId, usize>,
) -> Option<Logged> {
    let min = |at: i64| (at - t0) / MINUTE_MS;
    let file = |b: &BlobHash| by_blob.get(b).copied();
    let l = |kind: &str, blob: &BlobHash, at: i64| Logged {
        node,
        min: min(at),
        kind: kind.into(),
        file: file(blob),
        ..Logged::default()
    };
    Some(match d {
        CommunityDecision::Fetch {
            blob,
            claimed,
            why,
            at_ms,
            ..
        } => Logged {
            what: Some(format!("{why:?}")),
            n: claimed as i64,
            ..l("fetch", &blob, at_ms)
        },
        CommunityDecision::Eligible {
            blob,
            why,
            began_online_ms,
            online_ms,
            at_ms,
            ..
        } => Logged {
            what: Some(format!("{why:?}")),
            n: online_ms - began_online_ms,
            ..l("eligible", &blob, at_ms)
        },
        CommunityDecision::DeferralClosed {
            blob,
            why,
            began_online_ms,
            online_ms,
            at_ms,
            ..
        } => Logged {
            what: Some(format!("{why:?}")),
            n: online_ms - began_online_ms,
            ..l("closed", &blob, at_ms)
        },
        CommunityDecision::Pick { blob, at_ms, .. } => l("pick", &blob, at_ms),
        CommunityDecision::Retire {
            blob, went, at_ms, ..
        } => Logged {
            went,
            ..l("retire", &blob, at_ms)
        },
        CommunityDecision::Unneeded { blob, at_ms, .. } => l("unneeded", &blob, at_ms),
        CommunityDecision::AtOnce { blob, at_ms, .. } => l("at_once", &blob, at_ms),
        CommunityDecision::TurnedOver { blob, at_ms, .. } => l("turned_over", &blob, at_ms),
        CommunityDecision::PartLetGo {
            blob, bytes, at_ms, ..
        } => Logged {
            n: bytes as i64,
            ..l("part_let_go", &blob, at_ms)
        },
        CommunityDecision::OwnKept { blob, at_ms, .. } => l("own_kept", &blob, at_ms),
        CommunityDecision::OwnLetGo { blob, at_ms, .. } => l("own_let_go", &blob, at_ms),
        CommunityDecision::Check {
            blob,
            peer,
            releasing,
            failed,
            at_ms,
            ..
        } => Logged {
            peer: index.get(&peer).copied(),
            what: failed,
            went: releasing,
            ..l("check", &blob, at_ms)
        },
        CommunityDecision::Attempt {
            blob,
            peer,
            tier,
            outcome,
            partial,
            at_ms,
            ..
        } => Logged {
            peer: index.get(&peer).copied(),
            what: Some(outcome),
            went: partial,
            n: tier as i64,
            ..l("attempt", &blob, at_ms)
        },
        // A `have` is counted as it comes; a file with no room is asked
        // about every round, and nothing here uses it.
        CommunityDecision::Have { .. }
        | CommunityDecision::Pulled { .. }
        | CommunityDecision::NoRoom { .. }
        | CommunityDecision::FillEnded { .. } => return None,
        // Parts E and F run only with counting off, which this world never is.
        CommunityDecision::Named { .. }
        | CommunityDecision::AnnouncerChecked { .. }
        | CommunityDecision::FailedPicked { .. }
        | CommunityDecision::Passed { .. } => {
            return None;
        }
    })
}

fn read_lines<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Vec<T>> {
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    text.lines()
        .map(|l| serde_json::from_str(l).with_context(|| path.display().to_string()))
        .collect()
}

/// The report and key of a run saved in `dir`, made again from what it
/// saved; nothing in `dir` is written.
pub fn table(dir: &Path) -> Result<(String, Key)> {
    let meta: Meta = serde_json::from_str(&std::fs::read_to_string(dir.join("meta.json"))?)?;
    let files: Vec<File> = serde_json::from_str(&std::fs::read_to_string(dir.join("files.json"))?)?;
    let hours: Vec<Hour> = read_lines(&dir.join("hours.jsonl"))?;
    let logged: Vec<Logged> = read_lines(&dir.join("decisions.jsonl"))?;
    Ok(analyze(&meta, &files, &hours, &logged))
}

/// Reachable copies of file `f` at `h`, leaving out `without`: online, not
/// a partial-file host, not gone.
fn reach(h: &Hour, f: usize, without: u64) -> usize {
    let Some(&holders) = h.holders.get(f) else {
        return 0;
    };
    (holders & h.online & !mask(PARTIAL) & !h.gone & !without).count_ones() as usize
}

/// Copies of file `f` at `h` held anywhere, online or away, but not by a
/// node gone for good.
fn held_anywhere(h: &Hour, f: usize) -> usize {
    h.holders
        .get(f)
        .map_or(0, |&m| (m & !h.gone).count_ones() as usize)
}

/// What releases left behind.
#[derive(Debug, Default, PartialEq)]
struct AfterLetGo {
    /// Releases that left their file with fewer than the target's copies
    /// held at the hour's end, the files they were of, and the fewest one
    /// left.
    under: usize,
    files_under: usize,
    fewest: Option<usize>,
    /// Files released by 2 or more nodes in the same hour (file-hours).
    same_hour: usize,
}

/// `went`: the copies released after their checks.
fn after_let_go(went: &[&Logged], hours: &[Hour]) -> AfterLetGo {
    let by_hour: HashMap<i64, &Hour> = hours.iter().map(|h| (h.hour, h)).collect();
    let mut out = AfterLetGo::default();
    let mut files = BTreeSet::new();
    let mut same: HashMap<(usize, i64), usize> = HashMap::new();
    for l in went {
        let Some(f) = l.file else { continue };
        let hour = l.min.div_euclid(60);
        *same.entry((f, hour)).or_default() += 1;
        let Some(h) = by_hour.get(&hour) else {
            continue;
        };
        let left = held_anywhere(h, f);
        if left < TARGET {
            out.under += 1;
            files.insert(f);
            out.fewest = Some(out.fewest.map_or(left, |m| m.min(left)));
        }
    }
    out.files_under = files.len();
    out.same_hour = same.values().filter(|&&n| n >= 2).count();
    out
}

/// Median, 90th percentile and most of `v`, and how many of `all` never got
/// there.
fn spread(mut v: Vec<f64>, all: usize) -> String {
    v.sort_by(f64::total_cmp);
    format!(
        "{} / {} / {}; never {}",
        show(quantile(&v, 0.5)),
        show(quantile(&v, 0.9)),
        show(v.last().copied()),
        all - v.len()
    )
}

fn median(mut v: Vec<f64>) -> String {
    v.sort_by(f64::total_cmp);
    show(quantile(&v, 0.5))
}

/// Hours from `from` until `f` first met `until`, for each of `fs`; files
/// that never did are left out.
fn hours_until(
    hours: &[Hour],
    fs: &[(usize, i64)],
    until: impl Fn(&Hour, usize) -> bool,
) -> Vec<f64> {
    fs.iter()
        .filter_map(|&(f, from)| {
            hours
                .iter()
                .find(|h| h.hour >= from && until(h, f))
                .map(|h| (h.hour - from) as f64)
        })
        .collect()
}

/// ADR 0051's measures for one run, as a report and its headline numbers.
pub fn analyze(meta: &Meta, files: &[File], hours: &[Hour], logged: &[Logged]) -> (String, Key) {
    let variant: Scarcity = meta.scarcity.parse().unwrap_or_default();
    let mut run = label(variant, meta.seed);
    if meta.room_files != 1 {
        run.push_str(&format!(", room for {} files", meta.room_files));
    }
    if meta.file_copies != 0 {
        run.push_str(&format!(", {} copies of a file an hour", meta.file_copies));
    }
    let mut key = Key::new("faults", run);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# ADR 0051's fault world, variant {}\n\nSeed {}, {} hours from {} UTC, {} files, budgets {} MiB, {} s of wall time. The correlated departure: {} (back after {RETURN_AFTER_HOURS} hours: {}). Files a node's plan may hold room for at once: {}. Whole copies of one file a node sends an hour: {}.\n",
        meta.scarcity.to_uppercase(),
        meta.seed,
        hours.len(),
        osp_proto::rfc3339_from_ms(meta.hour0_ms.max(0) as u64),
        files.len(),
        meta.quota_mb,
        meta.wall_secs,
        meta.departed
            .iter()
            .map(|&n| name(n))
            .collect::<Vec<_>>()
            .join(", "),
        meta.returned
            .iter()
            .map(|&n| name(n))
            .collect::<Vec<_>>()
            .join(", "),
        meta.room_files,
        if meta.file_copies == 0 {
            "no limit".to_string()
        } else {
            meta.file_copies.to_string()
        }
    );
    let Some(last) = hours.last() else {
        return (out, key);
    };
    let of_kind = |k: Kind| -> Vec<(usize, i64)> {
        files
            .iter()
            .enumerate()
            .filter(|(_, f)| f.kind == k)
            .map(|(i, f)| (i, f.posted_hour.max(0)))
            .collect()
    };

    // Availability.
    let _ = writeln!(out, "## Availability\n");
    let from = ALICE_LEAVES_DAY * 24;
    let (mut under, mut none, mut count) = (0.0, 0.0, 0.0);
    let mut unavailable = 0;
    for h in hours {
        let n = h.holders.len();
        let z = (0..n).filter(|&f| reach(h, f, 0) == 0).count();
        unavailable += z;
        if h.hour >= from && n > 0 {
            under += (0..n).filter(|&f| reach(h, f, 0) < TARGET).count() as f64 / n as f64;
            none += z as f64 / n as f64;
            count += 1.0;
        }
    }
    let lost: Vec<usize> = (0..last.holders.len())
        .filter(|&f| held_anywhere(last, f) == 0)
        .collect();
    let went: Vec<&Logged> = logged
        .iter()
        .filter(|l| l.kind == "retire" && l.went)
        .collect();
    let released_then_none = went
        .iter()
        .filter(|l| {
            let Some(f) = l.file else { return false };
            let at = l.min / 60;
            hours
                .iter()
                .filter(|h| h.hour > at && h.hour <= at + 24)
                .any(|h| f < h.holders.len() && reach(h, f, 0) == 0)
        })
        .count();
    let under_mean = 100.0 * under / f64::max(count, 1.0);
    let none_mean = 100.0 * none / f64::max(count, 1.0);
    let _ = writeln!(
        out,
        "- Files under {TARGET} reachable copies, mean share of the hours from day 2: {under_mean:.1}%; with none reachable: {none_mean:.1}%. File-hours with none reachable, all run: {unavailable}"
    );
    let _ = writeln!(
        out,
        "- Held nowhere at the end (lost): {} {:?}. Released copies after which the file had none reachable within a day: {released_then_none} of {} released",
        lost.len(),
        lost.iter().map(|&f| files[f].kind).collect::<Vec<_>>(),
        went.len()
    );
    key.row("Under target, mean from day 2", format!("{under_mean:.1}%"));
    key.row(
        "None reachable, mean from day 2",
        format!("{none_mean:.1}%"),
    );
    key.row("File-hours none reachable", unavailable);
    key.row("Lost at the end", lost.len());
    key.row(
        "Released, then none reachable within a day",
        format!("{released_then_none} of {}", went.len()),
    );
    let a = after_let_go(&went, hours);
    let _ = writeln!(
        out,
        "- Of the released copies, those that left their file with fewer than {TARGET} copies held at the hour's end (online or away, not by a node gone for good; copies dropped at once in that hour count against it too): {} ({} files, fewest left {}). Files released by two or more nodes in the same hour: {}",
        a.under,
        a.files_under,
        a.fewest.map_or("–".into(), |n| n.to_string()),
        a.same_hour
    );
    key.row(
        format!("Released, left a file under {TARGET} / same file, same hour").as_str(),
        format!("{} / {}", a.under, a.same_hour),
    );

    // Scarce files' hours to the target, and to a first copy.
    let _ = writeln!(
        out,
        "\n## Scarce files\n\nHours from posting (median / 90th / most; files that never got there).\n"
    );
    let _ = writeln!(
        out,
        "| Files | Count | To a first copy elsewhere | To {TARGET} reachable |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    let first_copy = |h: &Hour, f: usize| {
        h.holders
            .get(f)
            .is_some_and(|&m| m & !bit(files[f].poster) & !h.gone != 0)
    };
    let at_target = |h: &Hour, f: usize| reach(h, f, 0) >= TARGET;
    for (title, kind) in [
        ("Alice's, from day 1", Kind::Alice),
        ("Sub-03's, claimed by colluders", Kind::Targeted),
        ("Sub-03's, not claimed by them", Kind::Control),
        ("Sub-04's, a busy holder", Kind::Busy),
    ] {
        let fs: Vec<(usize, i64)> = of_kind(kind)
            .into_iter()
            .filter(|&(_, at)| kind != Kind::Alice || at >= 24)
            .collect();
        let one = hours_until(hours, &fs, first_copy);
        let three = hours_until(hours, &fs, at_target);
        let _ = writeln!(
            out,
            "| {title} | {} | {} | {} |",
            fs.len(),
            spread(one.clone(), fs.len()),
            spread(three.clone(), fs.len())
        );
        key.row(
            &format!("{title}: hours to a first copy (median)"),
            median(one),
        );
        key.row(
            &format!("{title}: hours to {TARGET} reachable (median; never)"),
            format!("{}; {}", median(three.clone()), fs.len() - three.len()),
        );
    }
    // The older file.
    if let Some((old, _)) = of_kind(Kind::Old).first().copied() {
        let fs = [(old, OLD_BACK_HOUR)];
        let first = hours_until(hours, &fs, first_copy);
        let left = hours
            .iter()
            .find(|h| h.hour == OLD_BACK_HOUR + OLD_STAYS_HOURS)
            .map(|h| held_anywhere(h, old));
        let _ = writeln!(
            out,
            "\n- The older file: a first copy elsewhere {} hours after Sub-05 came back; copies held when it left: {}; at the end: {}",
            first.first().map_or("never".into(), |h| format!("{h:.0}")),
            left.map_or("–".into(), |n| n.to_string()),
            held_anywhere(last, old)
        );
        key.row(
            "Older file: hours to a first copy after its holder came back",
            first.first().map_or("never".into(), |h| format!("{h:.0}")),
        );
        key.row(
            "Older file: copies when its holder left",
            left.map_or("–".into(), |n| n.to_string()),
        );
    }
    // After the correlated departure.
    let depart = DEPART_DAY * 24;
    if let (Some(before), Some(after)) = (
        hours.iter().find(|h| h.hour == depart - 1),
        hours.iter().find(|h| h.hour == depart),
    ) {
        let fell: Vec<(usize, i64)> = (0..before.holders.len())
            .filter(|&f| reach(before, f, 0) >= TARGET && reach(after, f, 0) < TARGET)
            .map(|f| (f, depart))
            .collect();
        let back = hours_until(hours, &fell, at_target);
        let _ = writeln!(
            out,
            "- After the correlated departure: {} files fell under {TARGET} reachable; hours until they had {TARGET} again: {}",
            fell.len(),
            spread(back.clone(), fell.len())
        );
        key.row("Fell under target at the departure", fell.len());
        key.row(
            "Hours to target after it (median; never)",
            format!("{}; {}", median(back.clone()), fell.len() - back.len()),
        );
    }

    // Downloads by what they did, and absences.
    let _ = writeln!(out, "\n## Downloads\n");
    let (mut useful, mut unneeded) = (0, 0);
    let (mut temporary, mut real) = (0, 0);
    for i in 1..hours.len() {
        let (prev, h) = (&hours[i - 1], &hours[i]);
        for f in 0..prev.holders.len() {
            let gained = h.holders[f] & !prev.holders[f] & h.online;
            for n in (0..NODES).filter(|&n| gained & bit(n) != 0) {
                let elsewhere = reach(prev, f, bit(n));
                if elsewhere < TARGET {
                    useful += 1;
                } else {
                    unneeded += 1;
                }
                let away = prev.holders[f] & !prev.online & !prev.gone & !mask(PARTIAL) & !bit(n);
                if away != 0
                    && elsewhere < TARGET
                    && elsewhere + away.count_ones() as usize >= TARGET
                {
                    let back = (0..NODES)
                        .filter(|&m| away & bit(m) != 0)
                        .all(|m| hours[i..].iter().any(|later| later.online & bit(m) != 0));
                    if back {
                        temporary += 1;
                    } else {
                        real += 1;
                    }
                }
            }
        }
    }
    let fetches: Vec<&Logged> = logged.iter().filter(|l| l.kind == "fetch").collect();
    let mut pairs: HashMap<(usize, usize), usize> = HashMap::new();
    for l in &fetches {
        if let Some(f) = l.file {
            *pairs.entry((l.node, f)).or_default() += 1;
        }
    }
    let again: usize = pairs.values().map(|&n| n - 1).sum();
    let attempts: Vec<&Logged> = logged.iter().filter(|l| l.kind == "attempt").collect();
    let mut failed: BTreeMap<String, usize> = BTreeMap::new();
    for l in &attempts {
        if let Some(w) = l.what.as_deref().filter(|w| *w != "Completed") {
            *failed.entry(w.into()).or_default() += 1;
        }
    }
    let all = hours
        .iter()
        .fold(CommunityDiag::default(), |a, h| a.plus(&h.diag));
    let _ = writeln!(
        out,
        "- New copies (by the hours' ends): {useful} useful (fewer than {TARGET} reachable elsewhere the hour before), {unneeded} unneeded"
    );
    let _ = writeln!(
        out,
        "- Picks {}, of which repeats of a pair the node had picked before: {again}. Fetches started {}, done {}, failed {}",
        fetches.len(),
        all.fetches.started,
        all.fetches.done,
        all.fetches.failed
    );
    let _ = writeln!(
        out,
        "- Sources tried {}, {} didn't send the file: {}",
        attempts.len(),
        failed.values().sum::<usize>(),
        failed
            .iter()
            .map(|(o, n)| format!("{o} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(
        out,
        "- Copies made while a holder was away and would have made {TARGET}: {temporary} while it was away for a while (it came back), {real} after it had gone for good"
    );
    key.row("New copies useful", useful);
    key.row("New copies unneeded", unneeded);
    key.row("Picks", fetches.len());
    key.row("Picks repeated", again);
    key.row("Fetches started", all.fetches.started);
    key.row("Fetches done", all.fetches.done);
    key.row("Fetches failed", all.fetches.failed);
    key.row("Sources that didn't send", failed.values().sum::<usize>());
    key.row(
        "Copies during an absence: temporary / real loss",
        format!("{temporary} / {real}"),
    );

    // New files.
    let _ = writeln!(out, "\n## New files\n");
    let new: Vec<(usize, i64)> = of_kind(Kind::Alice)
        .into_iter()
        .filter(|&(_, at)| at >= 24)
        .collect();
    let copies_at = |after: i64| -> Vec<f64> {
        new.iter()
            .filter_map(|&(f, at)| {
                hours
                    .iter()
                    .find(|h| h.hour == at + after)
                    .map(|h| reach(h, f, bit(ALICE)) as f64)
            })
            .collect()
    };
    let (at6, at24) = (copies_at(6), copies_at(24));
    let spread_to = |k: usize| {
        hours_until(hours, &new, |h, f| {
            h.holders
                .get(f)
                .map_or(0, |&m| (m & !bit(ALICE) & !h.gone).count_ones() as usize)
                >= k
        })
    };
    let alice_media: u64 = hours.iter().map(|h| h.media[ALICE]).sum();
    let all_media: u64 = hours.iter().map(|h| h.media.iter().sum::<u64>()).sum();
    let alice_upload: u64 = hours.iter().map(|h| h.upload[ALICE]).sum();
    let _ = writeln!(
        out,
        "- Alice's files from day 1 ({}): reachable copies other than hers 6 hours after posting, median {} (lowest {}); 24 hours after, median {} (lowest {})",
        new.len(),
        median(at6.clone()),
        show(at6.iter().copied().reduce(f64::min)),
        median(at24.clone()),
        show(at24.iter().copied().reduce(f64::min))
    );
    let _ = writeln!(
        out,
        "- Hours to a 1st, 2nd and 3rd holder other than Alice: {}; {}; {}",
        spread(spread_to(1), new.len()),
        spread(spread_to(2), new.len()),
        spread(spread_to(3), new.len())
    );
    let _ = writeln!(
        out,
        "- Alice's upload: {:.1} MiB, file bytes {} of all subscribers' file bytes",
        alice_upload as f64 / (1 << 20) as f64,
        pct(alice_media as usize, all_media as usize)
    );
    key.row("New files' copies at 6 h (median)", median(at6));
    key.row("New files' copies at 24 h (median)", median(at24));
    key.row("Hours to a 3rd holder (median)", median(spread_to(3)));
    key.row(
        "Alice's upload (MiB)",
        format!("{:.1}", alice_upload as f64 / (1 << 20) as f64),
    );
    key.row(
        "Alice's share of file bytes",
        pct(alice_media as usize, all_media as usize),
    );

    // Storage.
    let room_used = {
        let subs: Vec<usize> = (0..SUBSCRIBERS)
            .filter(|&n| last.gone & bit(n) == 0)
            .collect();
        let held: usize = subs
            .iter()
            .map(|&n| last.holders.iter().filter(|&&m| m & bit(n) != 0).count())
            .sum();
        held as f64 / (subs.len() as f64 * meta.quota_mb as f64).max(1.0)
    };
    let copies: Vec<f64> = (0..last.holders.len())
        .map(|f| held_anywhere(last, f) as f64)
        .collect();
    let _ = writeln!(
        out,
        "\n## Storage\n\n- At the end, copies held of each file, away or not: median {}, fewest {}, most {}. Subscribers' room used: {:.0}%",
        median(copies.clone()),
        show(copies.iter().copied().reduce(f64::min)),
        show(copies.iter().copied().reduce(f64::max)),
        100.0 * room_used
    );
    key.row("Copies held at the end (median)", median(copies));
    key.row("Room used at the end", format!("{:.0}%", 100.0 * room_used));

    // Deferrals, unknown files, fairness.
    let _ = writeln!(out, "\n## Deferrals\n");
    let mut eligible: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for l in logged.iter().filter(|l| l.kind == "eligible") {
        eligible
            .entry(l.what.clone().unwrap_or_default())
            .or_default()
            .push(l.n as f64 / HOUR_MS as f64);
    }
    let mut closed: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for l in logged.iter().filter(|l| l.kind == "closed") {
        closed
            .entry(l.what.clone().unwrap_or_default())
            .or_default()
            .push(l.n as f64 / HOUR_MS as f64);
    }
    for (title, by) in [("Eligible", &eligible), ("Closed", &closed)] {
        for (why, v) in by {
            let _ = writeln!(
                out,
                "- {title}, {why}: {}, after (online hours, median / 90th / most) {}",
                v.len(),
                spread(v.clone(), v.len())
            );
        }
    }
    let rounds = ROUNDS_AN_HOUR as f64;
    let s = &all.scarcity;
    let _ = writeln!(
        out,
        "- Files lacked, in file-hours: unknown {:.0}, to investigate {:.0}, to copy {:.0}; eligible with no holder known {:.0}; aged {:.0}; early {:.0}",
        s.unknown as f64 / rounds,
        s.investigate as f64 / rounds,
        s.to_copy as f64 / rounds,
        s.eligible_no_holder as f64 / rounds,
        s.aged as f64 / rounds,
        s.early as f64 / rounds
    );
    // The longest an eligible file waited for its fetch, by node.
    let mut first_eligible: HashMap<(usize, usize), i64> = HashMap::new();
    let mut waits: Vec<f64> = Vec::new();
    let mut no_fetch_needed = 0;
    for l in logged {
        let Some(f) = l.file else { continue };
        match l.kind.as_str() {
            "eligible" => {
                first_eligible.entry((l.node, f)).or_insert(l.min);
            }
            "fetch" => {
                if let Some(at) = first_eligible.remove(&(l.node, f)) {
                    waits.push((l.min - at) as f64 / 60.0);
                }
            }
            // Confirmed elsewhere, or no longer used: no fetch was needed.
            "closed"
                if l.what.as_deref() != Some("Held")
                    && first_eligible.remove(&(l.node, f)).is_some() =>
            {
                no_fetch_needed += 1;
            }
            _ => {}
        }
    }
    let _ = writeln!(
        out,
        "- Hours from eligible to the fetch: {}; eligible, then no fetch needed (confirmed elsewhere, or no longer used): {no_fetch_needed}; eligible and still waiting at the end: {}",
        spread(waits.clone(), waits.len()),
        first_eligible.len()
    );
    let _ = writeln!(
        out,
        "- Checks: to investigate {}, expiring {}, others {}; unreachable checks that kept the confirmation {}; downloads answered not hosting {} ({} within 10 minutes of the claim), partial {}",
        s.checks_investigate,
        s.checks_expiring,
        s.checks_other,
        s.unreachable_kept,
        s.not_hosting,
        s.not_hosting_fresh,
        s.partial
    );
    let n_of = |w: &str| eligible.get(w).map_or(0, Vec::len);
    key.row(
        "Eligible: to copy / waited",
        format!("{} / {}", n_of("ToCopy"), n_of("Waited")),
    );
    key.row(
        "File-hours unknown",
        format!("{:.0}", s.unknown as f64 / rounds),
    );
    key.row(
        "File-hours eligible, no holder known",
        format!("{:.0}", s.eligible_no_holder as f64 / rounds),
    );
    waits.sort_by(f64::total_cmp);
    key.row(
        "Longest eligible to fetch (hours)",
        show(waits.last().copied()),
    );

    // Liars.
    let _ = writeln!(out, "\n## Dishonest claims\n");
    let _ = writeln!(
        out,
        "| Liar | Nodes lied to | Caught by (hours from its first claim to the node: median / most) | Checks of it (failed) | Sources tried at it, by what the node knew: confirmed / claimed / explored |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    let mut first_claim: HashMap<(usize, usize), i64> = HashMap::new();
    for &(n, l, _, at) in &meta.first_claims {
        let e = first_claim.entry((n, l)).or_insert(at);
        *e = (*e).min(at);
    }
    let mut caught: HashMap<(usize, usize), i64> = HashMap::new();
    for l in logged {
        let Some(p) = l.peer.filter(|&p| liar(p)) else {
            continue;
        };
        let catches = match l.kind.as_str() {
            "check" => l.what.as_deref() == Some("NotHeld"),
            "attempt" => l.what.as_deref() == Some("NotHosting") && !l.went,
            _ => false,
        };
        if catches {
            caught.entry((l.node, p)).or_insert(l.min);
        }
    }
    let mut at_liars = 0;
    for liar_n in LIARS {
        let lied: Vec<usize> = first_claim
            .keys()
            .filter(|(_, l)| *l == liar_n)
            .map(|(n, _)| *n)
            .collect();
        let delays: Vec<f64> = lied
            .iter()
            .filter_map(|&n| {
                let c = caught.get(&(n, liar_n))?;
                Some((c - first_claim[&(n, liar_n)]).max(0) as f64 / 60.0)
            })
            .collect();
        let checks: Vec<&Logged> = logged
            .iter()
            .filter(|l| l.kind == "check" && l.peer == Some(liar_n))
            .collect();
        let tiers: [usize; 3] = std::array::from_fn(|t| {
            attempts
                .iter()
                .filter(|l| l.peer == Some(liar_n) && l.n == t as i64)
                .count()
        });
        at_liars += tiers.iter().sum::<usize>();
        let mut d = delays.clone();
        d.sort_by(f64::total_cmp);
        let _ = writeln!(
            out,
            "| {} | {} | {} ({} / {}) | {} ({}) | {} / {} / {} |",
            name(liar_n),
            lied.len(),
            delays.len(),
            show(quantile(&d, 0.5)),
            show(d.last().copied()),
            checks.len(),
            checks.iter().filter(|l| l.what.is_some()).count(),
            tiers[0],
            tiers[1],
            tiers[2]
        );
    }
    let not_held = |of: &dyn Fn(usize) -> bool| {
        logged
            .iter()
            .filter(|l| {
                l.kind == "check" && l.what.as_deref() == Some("NotHeld") && l.peer.is_some_and(of)
            })
            .count()
    };
    let honest_dropped = not_held(&|p| !liar(p) && !PARTIAL.contains(&p));
    let partial_failed = not_held(&|p| PARTIAL.contains(&p));
    let _ = writeln!(
        out,
        "\n- Checks answered \"not held\" by honest whole-file holders (a copy let go between claim and check): {honest_dropped}; by the partial-file hosts: {partial_failed}"
    );
    // The late liar: how long Sub-03's targets took to be eligible, against
    // its controls.
    let eligible_after = |kind: Kind| -> Vec<f64> {
        logged
            .iter()
            .filter(|l| l.kind == "eligible")
            .filter_map(|l| {
                let f = l.file?;
                (files[f].kind == kind).then(|| (l.min - files[f].posted_hour * 60) as f64 / 60.0)
            })
            .collect()
    };
    let (targeted, control) = (
        eligible_after(Kind::Targeted),
        eligible_after(Kind::Control),
    );
    let _ = writeln!(
        out,
        "- Hours from posting to eligible at each node: Sub-03's targets {}; its controls {}",
        spread(targeted.clone(), targeted.len()),
        spread(control.clone(), control.len())
    );
    let caught_share = format!("{} of {}", caught.len(), first_claim.len());
    key.row("Sources tried at liars", at_liars);
    key.row(
        "Checks \"not held\" by honest whole-file holders",
        honest_dropped,
    );
    key.row("Liars caught, of node-liar pairs lied to", caught_share);
    key.row(
        "Targets eligible after (hours, median / most)",
        format!(
            "{} / {}",
            median(targeted.clone()),
            show(targeted.iter().copied().reduce(f64::max))
        ),
    );
    key.row(
        "Controls eligible after (hours, median / most)",
        format!(
            "{} / {}",
            median(control.clone()),
            show(control.iter().copied().reduce(f64::max))
        ),
    );

    // Cost.
    let checks = logged.iter().filter(|l| l.kind == "check").count();
    let conns = all.conns.pull.attempts
        + all.conns.have.attempts
        + all.conns.referral.attempts
        + all.conns.profile.attempts;
    let rounds_run: usize = hours.iter().map(|h| h.rounds).sum();
    let cpu: f64 = hours.iter().map(|h| h.cpu_secs).sum();
    let cpu_ms = 1000.0 * cpu / rounds_run.max(1) as f64;
    let _ = writeln!(
        out,
        "\n## Cost\n\n- `have` questions {}, piece checks {checks}, connections for pulls, `have`s and referrals {conns}; CPU {cpu_ms:.1} ms of the process a node's round",
        meta.haves
    );
    key.row("`have` questions", meta.haves);
    key.row("Piece checks", checks);
    key.row("Connections", conns);
    key.row("CPU a round (ms)", format!("{cpu_ms:.1}"));
    (out, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hour(hour: i64, online: &[usize], holders: &[usize], gone: &[usize]) -> Hour {
        Hour {
            hour,
            online: mask(online.iter().copied()),
            gone: mask(gone.iter().copied()),
            holders: vec![mask(holders.iter().copied())],
            media: vec![0; NODES],
            upload: vec![0; NODES],
            ..Hour::default()
        }
    }

    fn row<'a>(key: &'a Key, name: &str) -> &'a str {
        key.rows
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
            .unwrap_or_else(|| panic!("no row {name}"))
    }

    /// A release is judged by the copies it left at the hour's end, a node
    /// gone for good not counted; two nodes releasing one file in one hour
    /// count once.
    #[test]
    fn releases_are_judged_by_the_copies_they_left() {
        let hours = vec![
            hour(10, &[0, 1, 2, 3, 4], &[0, 1, 2, 3], &[]),
            hour(11, &[0, 1, 2, 3, 4], &[0, 1, 2], &[2]),
        ];
        let went = |node, min| Logged {
            node,
            min,
            kind: "retire".into(),
            file: Some(0),
            went: true,
            ..Logged::default()
        };
        // Nodes 4 and 5 in hour 10 leave 4 copies; node 3 in hour 11
        // leaves 2, as node 2 is gone for good.
        let logged = [went(4, 600), went(5, 610), went(3, 670)];
        let went: Vec<&Logged> = logged.iter().collect();
        assert_eq!(
            after_let_go(&went, &hours),
            AfterLetGo {
                under: 1,
                files_under: 1,
                fewest: Some(2),
                same_hour: 1,
            }
        );
    }

    /// Nodes 0 to 2 hold a file. Nodes 1 and 2 go away; node 3 copies it
    /// while they're away, when it had one reachable copy elsewhere: a
    /// useful copy. Node 1 comes back and node 2 never does, so the copy
    /// counts as made after a real loss. A copy made with the target still
    /// reachable elsewhere is unneeded.
    #[test]
    fn copies_are_told_apart_by_what_they_did() {
        let file = File {
            blob: BlobHash::from_bytes([1; 32]),
            posted_hour: 0,
            kind: Kind::Alice,
            poster: ALICE,
        };
        let hours = vec![
            hour(0, &[0, 1, 2, 3, 4], &[0, 1, 2], &[]),
            hour(1, &[0, 3, 4], &[0, 1, 2], &[]),
            hour(2, &[0, 3, 4], &[0, 1, 2, 3], &[]),
            hour(3, &[0, 1, 3, 4], &[0, 1, 2, 3], &[]),
            hour(4, &[0, 1, 3, 4], &[0, 1, 2, 3, 4], &[]),
        ];
        let meta = Meta {
            scarcity: "b".into(),
            ..Meta::default()
        };
        let (_, key) = analyze(&meta, std::slice::from_ref(&file), &hours, &[]);
        assert_eq!(row(&key, "New copies useful"), "1");
        assert_eq!(row(&key, "New copies unneeded"), "1");
        assert_eq!(
            row(&key, "Copies during an absence: temporary / real loss"),
            "0 / 1"
        );

        // Node 2 comes back at the end: the same copy was made during a
        // temporary absence.
        let mut back = hours.clone();
        back.push(hour(5, &[0, 1, 2, 3, 4], &[0, 1, 2, 3, 4], &[]));
        let (_, key) = analyze(&meta, &[file], &back, &[]);
        assert_eq!(
            row(&key, "Copies during an absence: temporary / real loss"),
            "1 / 0"
        );
    }
}
