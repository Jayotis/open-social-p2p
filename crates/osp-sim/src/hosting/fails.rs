//! Part 8 of the measured run (`docs/testing/p12-hosting.md`, "Stage 4 as
//! amended"): asks that fail. Growth's world at 50 subscribers, all joined
//! during day 0, owners opening files, 7 days. Besides Alice, subscribers 1
//! to 4 are authors who post 4 files a day each at random hours through the
//! whole run, and Tom (subscriber 5) posts one ordinary file on day 1, so
//! his signed profile and his node are known as an author's are. The 5 of
//! them never go away, and have a subscriber's budget.
//!
//! It runs three ways from the same start, with the same seed and posts:
//!
//! - **as is**;
//! - **the troll**: at hour 50 (day 2) Tom posts 20 files at once and pulls
//!   his cable for good;
//! - **the honest outage**: at hour 50 Alice posts 5 files at once and goes
//!   away for 24 hours; back, she posts nothing for 12 hours, then posts as
//!   before. In the other two runs she posts every hour as usual.
//!
//! A fourth run, **Alice goes away after seeding** (ADR 0047, amended
//! 2026-12-13), is made only when asked for (`--case seeding`): at hour 50
//! Alice posts the same 5 files, nobody is handed them, and her node stays
//! online `SEED_MINUTES` before going away as in the outage. Her files can
//! then spread only from the copies she sent in those minutes. It has no
//! marks; its table shows how far they spread.
//!
//! The posts get out, the files don't: before the cable is pulled the
//! harness writes the signed records into 3 subscribers' nodes, as received
//! from the author's node, as part F's test has Bob's node take the troll's
//! posts. In the simulator a node that pulled the records itself would
//! fetch the files in the same round, so pulling the cable could never come
//! "before anyone fetched one".
//!
//! Owners open only files posted in all three runs, so the three open the
//! same files at the same times: never Tom's 20, Alice's 5, or the files
//! she posts in the other runs during her 36 hours away and quiet.
//!
//! Each round's end, the harness reads which of the authors' files each
//! subscriber online holds, so how soon a post reaches 95% of them is known
//! to the round (3 minutes), as the mark's 15 minutes needs. The rest is
//! growth's: each run's own report has the whole catalogue, transfers by
//! cause and what asking costs. `report` sets the three side by side for
//! the part's marks.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::{self, Write as _},
    path::Path,
    str::FromStr,
};

use anyhow::{Context, Result};
use iroh::EndpointId;
use osp_node::community::CommunityDecision;
use osp_proto::BlobHash;
use serde::{Deserialize, Serialize};

use super::growth::{self, DayCost, File, Hour, REACH_FROM_DAY, Saved};
use super::{HOUR_MS, ROUND_MS, quantile};
use crate::month::rng::Rng;

/// The part's world.
pub const SUBSCRIBERS: usize = 50;
pub const DAYS: i64 = 7;
/// Every subscriber has joined by the start of day 1.
pub const JOIN_DAYS: i64 = 1;
/// Subscribers 1 to `AUTHORS` post `AUTHOR_FILES` files a day each.
pub const AUTHORS: usize = 4;
pub const AUTHOR_FILES: usize = 4;
/// Tom, the troll: a subscriber who posts one ordinary file at
/// `TOM_FIRST_HOUR` in every run.
pub const TOM: usize = AUTHORS + 1;
pub const TOM_FIRST_HOUR: i64 = 30;
/// The hour the troll posts, or Alice goes away.
pub const EVENT_HOUR: i64 = 50;
pub const TROLL_FILES: usize = 20;
pub const OUTAGE_FILES: usize = 5;
/// After seeding, how long Alice's node stays online: half an hour, the
/// author's first spread's time with no copy counted while it was built.
pub const SEED_MINUTES: i64 = 30;
/// Alice is away this long, then posts nothing for `QUIET_HOURS`.
pub const AWAY_HOURS: i64 = 24;
pub const QUIET_HOURS: i64 = 12;
/// Subscribers whose nodes take the event's posts before the cable goes.
pub const TAKERS: usize = 3;
const AUTHOR_SEED: u64 = 0x0a07_4e85;
const TAKER_SEED: u64 = 0x7a6e_5e1d;

/// The marks.
const REACH_SHARE: f64 = 0.95;
const SLOWER_SHARE: f64 = 0.10;
const SLOWER_MINUTES: f64 = 15.0;
/// Alice's files back within the longest wait and an hour.
const BACK_HOURS: i64 = 9;
const STARVED_HOURS: i64 = 24;
/// A trace keeps the files passed over only this long after their post:
/// each failed file is passed over every round at every node.
const TRACE_PASSED_HOURS: i64 = 12;
/// Posts this close to the run's end are left out of the reach times:
/// they couldn't show a delay (part 1's 6 hours).
const LEFT_OUT_HOURS: i64 = 6;

/// One of the runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Case {
    #[default]
    AsIs,
    Troll,
    Outage,
    /// Alice goes away after seeding: made only when asked for.
    Seeding,
}

impl Case {
    pub const ALL: [Case; 4] = [Case::AsIs, Case::Troll, Case::Outage, Case::Seeding];
    /// The runs made unless one is asked for.
    pub const RUN: [Case; 3] = [Case::AsIs, Case::Troll, Case::Outage];

    /// Whether Alice goes away at the event, and posts nothing while away
    /// and quiet.
    pub fn alice_away(self) -> bool {
        matches!(self, Case::Outage | Case::Seeding)
    }

    /// The round of the event's hour Alice's node goes away at.
    pub fn alice_leaves_round(self) -> i64 {
        match self {
            Case::Seeding => SEED_MINUTES * 60_000 / ROUND_MS,
            _ => 0,
        }
    }
}

impl fmt::Display for Case {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Case::AsIs => "as-is",
            Case::Troll => "troll",
            Case::Outage => "outage",
            Case::Seeding => "seeding",
        })
    }
}

impl FromStr for Case {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.to_string() == s.to_ascii_lowercase())
            .ok_or_else(|| anyhow::anyhow!("no case {s:?}: as-is, troll, outage or seeding"))
    }
}

/// The hour Alice is back, in the outage.
pub fn back_hour() -> i64 {
    EVENT_HOUR + AWAY_HOURS
}

/// Whether Alice's file for `hour` is posted in some runs only: from the
/// event through her time away and quiet. In the outage she posts none.
pub fn alice_quiet(hour: i64) -> bool {
    (EVENT_HOUR..back_hour() + QUIET_HOURS).contains(&hour)
}

/// The hour of Alice's next post after the outage: her first hour posting
/// again.
pub fn next_post_hour() -> i64 {
    let mut h = back_hour() + QUIET_HOURS;
    while h % 24 >= growth::DAILY_FILES {
        h += 1;
    }
    h
}

/// When each author posts: 4 distinct hours of each day, drawn for every
/// author and day from their own seed, whatever the case.
pub fn author_hours(seed: u64, days: i64) -> BTreeMap<i64, Vec<usize>> {
    let mut rng = Rng::new(seed ^ AUTHOR_SEED);
    let mut out: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for day in 0..days {
        for author in 1..=AUTHORS {
            let mut hours: Vec<i64> = (0..24).collect();
            rng.shuffle(&mut hours);
            for h in hours.into_iter().take(AUTHOR_FILES) {
                out.entry(day * 24 + h).or_default().push(author);
            }
        }
    }
    out
}

/// The subscribers whose nodes take the event's posts: `TAKERS` of those
/// online that aren't authors, from their own seed.
pub fn takers(seed: u64, online: &[usize]) -> Vec<usize> {
    let mut free: Vec<usize> = online.iter().copied().filter(|&n| n > TOM).collect();
    Rng::new(seed ^ TAKER_SEED).shuffle(&mut free);
    free.truncate(TAKERS);
    free
}

/// What a part 8 run keeps besides growth's, for the part's report.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Seen {
    pub case: Case,
    /// The subscribers whose nodes took the event's posts.
    pub takers: Vec<usize>,
    /// The event's files: Tom's 20 or Alice's 5.
    pub event_files: Vec<usize>,
    /// The authors' files, and Alice's 5 after seeding: when each was first
    /// held by 95% of the subscribers online at a round's end that had
    /// joined before it was posted, its author apart.
    pub reached_ms: BTreeMap<usize, i64>,
    /// The event's files at each subscriber, from the event (the troll) or
    /// Alice's return (the outage).
    pub picks: Vec<EventPick>,
    #[serde(skip)]
    pick_index: HashMap<(usize, usize), usize>,
}

/// One of the event's files at one subscriber: when it was first picked to
/// fetch, and how often and how it was picked again after failing.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EventPick {
    pub node: usize,
    pub file: usize,
    pub first_fetch_ms: Option<i64>,
    pub failed_picked: u32,
    pub by_guard: u32,
    /// When it first held the file at a round's end: none in runs before
    /// it was kept, which are read from the hours' ends.
    #[serde(default)]
    pub first_held_ms: Option<i64>,
}

impl Seen {
    pub fn new(case: Case) -> Self {
        Self {
            case,
            ..Self::default()
        }
    }

    /// When the event's picks count from.
    fn picks_from_ms(&self, hour0_ms: i64) -> i64 {
        let hour = match self.case {
            Case::Outage => back_hour(),
            _ => EVENT_HOUR,
        };
        hour0_ms + hour * HOUR_MS
    }

    /// One of node `by`'s decisions.
    pub fn decision(
        &mut self,
        by: usize,
        d: &CommunityDecision,
        by_blob: &HashMap<BlobHash, usize>,
        hour0_ms: i64,
    ) {
        let (blob, at_ms, fetch, guard) = match d {
            CommunityDecision::Fetch { blob, at_ms, .. } => (blob, *at_ms, true, false),
            CommunityDecision::FailedPicked {
                blob, at_ms, guard, ..
            } => (blob, *at_ms, false, *guard),
            _ => return,
        };
        let Some(&file) = by_blob.get(blob) else {
            return;
        };
        if !self.event_files.contains(&file) || at_ms < self.picks_from_ms(hour0_ms) {
            return;
        }
        let i = *self.pick_index.entry((by, file)).or_insert_with(|| {
            self.picks.push(EventPick {
                node: by,
                file,
                ..EventPick::default()
            });
            self.picks.len() - 1
        });
        let p = &mut self.picks[i];
        if fetch {
            p.first_fetch_ms.get_or_insert(at_ms);
        } else {
            p.failed_picked += 1;
            p.by_guard += u32::from(guard);
        }
    }

    /// A round's end at `now`: `held` is what each subscriber online holds,
    /// and `joined_ms` when each joined.
    pub fn round_end(
        &mut self,
        now: i64,
        held: &HashMap<usize, HashSet<usize>>,
        files: &[File],
        joined_ms: impl Fn(usize) -> Option<i64>,
    ) {
        for (f, file) in files.iter().enumerate() {
            let followed = ((1..=AUTHORS).contains(&file.author) && !file.case_only)
                || (self.case == Case::Seeding && self.event_files.contains(&f));
            if !followed || self.reached_ms.contains_key(&f) {
                continue;
            }
            let (mut eligible, mut holding) = (0, 0);
            for (&n, has) in held {
                if n == file.author || joined_ms(n).is_none_or(|j| j >= file.posted_ms) {
                    continue;
                }
                eligible += 1;
                holding += usize::from(has.contains(&f));
            }
            if eligible > 0 && holding as f64 >= REACH_SHARE * eligible as f64 {
                self.reached_ms.insert(f, now);
            }
        }
        // When each subscriber first held each of the event's files, so a
        // copy received and let go is told from one never received.
        for &f in &self.event_files {
            for (&n, has) in held {
                if !has.contains(&f) {
                    continue;
                }
                let i = *self.pick_index.entry((n, f)).or_insert_with(|| {
                    self.picks.push(EventPick {
                        node: n,
                        file: f,
                        ..EventPick::default()
                    });
                    self.picks.len() - 1
                });
                self.picks[i].first_held_ms.get_or_insert(now);
            }
        }
    }
}

/// One node's decision on fetching, for a trace (`osp-hosting fails
/// --trace`): `decisions.jsonl`, a line each.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Traced {
    pub node: usize,
    /// Test-clock ms from hour 0: a round's decisions at a node share it.
    pub ms: i64,
    pub kind: String,
    pub file: Option<usize>,
    /// Attempt: the source asked.
    pub peer: Option<usize>,
    /// Fetch: why it was wanted. Attempt: how it ended. Passed: why.
    /// Failed picked: `guard` or `place`.
    pub what: Option<String>,
    /// Attempt: the source's tier.
    pub tier: Option<String>,
    /// Attempt: part of the file came. Failed picked: its failures so far.
    pub partial: bool,
    pub fails: u32,
    /// Turned over and part let go: the file it made room for.
    pub wanted: Option<usize>,
}

/// Node `node`'s decision `d` as a trace's line, if a trace keeps it: what
/// it fetched, who it asked and how each ended, failed files picked again,
/// what it passed over (files posted in the last `TRACE_PASSED_HOURS`),
/// and what it let go and for what.
pub fn traced(
    node: usize,
    d: &CommunityDecision,
    t0: i64,
    by_blob: &HashMap<BlobHash, usize>,
    index: &HashMap<EndpointId, usize>,
    files: &[File],
) -> Option<Traced> {
    let file = |b: &BlobHash| by_blob.get(b).copied();
    let l = |kind: &str, blob: &BlobHash, at: i64| Traced {
        node,
        ms: at - t0,
        kind: kind.into(),
        file: file(blob),
        ..Traced::default()
    };
    Some(match d {
        CommunityDecision::Fetch {
            blob, why, at_ms, ..
        } => Traced {
            what: Some(format!("{why:?}")),
            ..l("fetch", blob, *at_ms)
        },
        CommunityDecision::Attempt {
            blob,
            peer,
            tier,
            outcome,
            partial,
            at_ms,
            ..
        } => Traced {
            peer: index.get(peer).copied(),
            what: Some(outcome.clone()),
            tier: Some(format!("{tier:?}")),
            partial: *partial,
            ..l("attempt", blob, *at_ms)
        },
        CommunityDecision::FailedPicked {
            blob,
            fails,
            guard,
            at_ms,
            ..
        } => Traced {
            what: Some(if *guard { "guard" } else { "place" }.into()),
            fails: *fails,
            ..l("failed_picked", blob, *at_ms)
        },
        CommunityDecision::Passed {
            blob, why, at_ms, ..
        } => {
            let f = file(blob)?;
            if *at_ms - files[f].posted_ms > TRACE_PASSED_HOURS * HOUR_MS {
                return None;
            }
            Traced {
                what: Some(format!("{why:?}")),
                ..l("passed", blob, *at_ms)
            }
        }
        CommunityDecision::NoRoom { blob, at_ms, .. } => {
            let f = file(blob)?;
            if *at_ms - files[f].posted_ms > TRACE_PASSED_HOURS * HOUR_MS {
                return None;
            }
            l("no_room", blob, *at_ms)
        }
        CommunityDecision::TurnedOver {
            blob,
            wanted,
            at_ms,
            ..
        } => Traced {
            wanted: wanted.as_ref().and_then(file),
            ..l("turned_over", blob, *at_ms)
        },
        CommunityDecision::PartLetGo {
            blob,
            wanted,
            at_ms,
            ..
        } => Traced {
            wanted: wanted.as_ref().and_then(file),
            ..l("part_let_go", blob, *at_ms)
        },
        _ => return None,
    })
}

/// One run, read back.
struct Run {
    saved: Saved,
    seen: Seen,
    hours: Vec<Hour>,
}

/// The cases run under `dir`, each in its own directory, read back.
fn read(dir: &Path) -> Result<BTreeMap<Case, Run>> {
    let mut runs = BTreeMap::new();
    for case in Case::ALL {
        let d = dir.join(case.to_string());
        let path = d.join("saved.json");
        if !path.exists() {
            continue;
        }
        let saved: Saved = serde_json::from_str(&std::fs::read_to_string(&path)?)
            .with_context(|| path.display().to_string())?;
        let seen = saved
            .fails
            .clone()
            .with_context(|| format!("{} isn't a part 8 run", d.display()))?;
        let hours = growth::read_hours(&d)?;
        runs.insert(case, Run { saved, seen, hours });
    }
    Ok(runs)
}

/// The part's report from the runs under `dir`.
pub fn report_dir(dir: &Path) -> Result<String> {
    Ok(report(&read(dir)?))
}

fn report(runs: &BTreeMap<Case, Run>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# 4.6 part 8: asks that fail\n");
    let Some(any) = runs.values().next() else {
        let _ = writeln!(out, "No runs.");
        return out;
    };
    let s = &any.saved;
    let _ = writeln!(
        out,
        "Seed {}, {} subscribers all joined during day 0, {} days, test clock from {}. Alice posts {} files a day, one an hour; subscribers 1 to {AUTHORS} post {AUTHOR_FILES} a day each at random hours; Tom (subscriber {TOM}) posts one file at hour {TOM_FIRST_HOUR}. Most whole copies of one file a node sends an hour: {}. ADR 0047's amendment of 2026-12-13: {}. Media: {}. Runs here: {}. Each run's own report (`<case>/report.md`) has the whole catalogue, transfers by cause and what asking costs; part 1's marks in it aren't this part's.\n",
        s.seed,
        s.subscribers,
        s.days,
        osp_proto::rfc3339_from_ms(s.hour0_ms.max(0) as u64),
        growth::DAILY_FILES,
        match s.file_copies {
            0 => "no limit".to_string(),
            n => n.to_string(),
        },
        s.spread.describe(),
        s.media.describe(),
        runs.keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
    );
    for r in runs.values() {
        if r.seen.case == Case::Seeding {
            let _ = writeln!(
                out,
                "- seeding: nobody was handed the posts; Alice's node stayed online {SEED_MINUTES} minutes after posting, then went away."
            );
        } else if r.seen.case != Case::AsIs {
            let _ = writeln!(
                out,
                "- {}: the posts were taken by {} before the cable was pulled.",
                r.seen.case,
                r.seen
                    .takers
                    .iter()
                    .map(|&n| growth::name(n))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    troll_cost(&mut out, runs);
    other_authors(&mut out, runs);
    if let Some(r) = runs.get(&Case::Outage) {
        alice_back(&mut out, r);
        not_starved(&mut out, r);
    }
    if let Some(r) = runs.get(&Case::Seeding) {
        seeded(&mut out, r);
    }
    catalogue(&mut out, runs);
    room(&mut out, runs);
    out
}

fn mark(ok: bool) -> &'static str {
    if ok { "**met**" } else { "**missed**" }
}

/// A run's reach time against the run as is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Met,
    Missed,
    /// The run as is didn't reach 95% at this statistic, so the comparison
    /// shows nothing either way: inconclusive, never met (the maintainer,
    /// 2026-12-03). A run that reached it where the run as is didn't is
    /// faster, but against a control that didn't work.
    Inconclusive,
}

/// `v` against the run as is, `base`: within 10% or 15 minutes of it,
/// whichever is larger. Never reached is infinite.
fn against_base(base: Option<f64>, v: Option<f64>) -> Verdict {
    match (base, v) {
        (Some(b), Some(v)) if b.is_finite() => {
            if v <= b + (SLOWER_SHARE * b).max(SLOWER_MINUTES) {
                Verdict::Met
            } else {
                Verdict::Missed
            }
        }
        _ => Verdict::Inconclusive,
    }
}

/// A run's verdict from its statistics': missed if any is, else
/// inconclusive if any is, else met.
fn overall(verdicts: &[Verdict]) -> Verdict {
    if verdicts.contains(&Verdict::Missed) {
        Verdict::Missed
    } else if verdicts.contains(&Verdict::Inconclusive) {
        Verdict::Inconclusive
    } else {
        Verdict::Met
    }
}

/// The troll costs little: failed asks a subscriber online a day, and every
/// node's asks and what they cost, against the run as is.
fn troll_cost(out: &mut String, runs: &BTreeMap<Case, Run>) {
    let _ = writeln!(out, "\n## The troll costs little\n");
    let Some(troll) = runs.get(&Case::Troll) else {
        let _ = writeln!(out, "No troll run.");
        return;
    };
    let costs = |r: &Run| growth::day_costs(&r.saved, &r.hours);
    let with = costs(troll);
    let without: BTreeMap<i64, DayCost> = runs
        .get(&Case::AsIs)
        .map(|r| costs(r).into_iter().map(|c| (c.day, c)).collect())
        .unwrap_or_default();
    let _ = writeln!(
        out,
        "Every node's, Alice's and the sampling nodes' included, each day: as is → with the troll. Failed asks a subscriber online is the mark's measure (subscriber-days online from the hours online). Connections: the downloads' opened and couldn't connect, and the community protocol's. CPU is the harness process's.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Failed asks a subscriber online | Failed asks, all nodes | Sources asked | Connections | Packets | MiB | CPU (s) |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    let mut over = Vec::new();
    for c in &with {
        let per = c.failed as f64 / c.subscriber_days.max(1.0);
        if per > growth::FAILED_ASKS_A_DAY {
            over.push(c.day);
        }
        let b = without.get(&c.day);
        let pair = |f: &dyn Fn(&DayCost) -> f64, digits: usize| {
            let x = f(c);
            match b {
                Some(b) => format!("{:.digits$} → {x:.digits$}", f(b)),
                None => format!("{x:.digits$}"),
            }
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            c.day,
            pair(&|d| d.failed as f64 / d.subscriber_days.max(1.0), 0),
            pair(&|d| d.failed as f64, 0),
            pair(&|d| d.sources_asked as f64, 0),
            pair(
                &|d| (d.connects + d.connects_failed + d.community_connections) as f64,
                0
            ),
            pair(&|d| d.packets as f64, 0),
            pair(&|d| d.bytes as f64 / f64::from(1 << 20), 1),
            pair(&|d| d.cpu_secs, 0),
        );
    }
    let _ = writeln!(
        out,
        "\n- Each day, with the troll, failed asks average at most {:.0} a subscriber online: {}{}",
        growth::FAILED_ASKS_A_DAY,
        mark(over.is_empty()),
        if over.is_empty() {
            String::new()
        } else {
            format!(", over on day(s) {over:?}")
        }
    );
    let picks = &troll.seen.picks;
    let failed: u32 = picks.iter().map(|p| p.failed_picked).sum();
    let guard: u32 = picks.iter().map(|p| p.by_guard).sum();
    let _ = writeln!(
        out,
        "- Tom's {} files after his cable went: picked again after failing {failed} times at {} subscribers, {guard} of them by the guard.",
        troll.seen.event_files.len(),
        picks.iter().map(|p| p.node).collect::<HashSet<_>>().len(),
    );
}

/// The authors' files posted from the event on: minutes to reach 95% of
/// the subscribers online, sorted; never reached counts as infinite.
fn reach_minutes(r: &Run) -> Vec<f64> {
    let from_ms = r.saved.hour0_ms + EVENT_HOUR * HOUR_MS;
    let to_ms = r.saved.hour0_ms + (r.hours.len() as i64 - LEFT_OUT_HOURS) * HOUR_MS;
    let mut out: Vec<f64> = r
        .saved
        .files
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            (1..=AUTHORS).contains(&f.author) && f.posted_ms >= from_ms && f.posted_ms < to_ms
        })
        .map(|(i, f)| {
            r.seen
                .reached_ms
                .get(&i)
                .map_or(f64::INFINITY, |&at| (at - f.posted_ms) as f64 / 60_000.0)
        })
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

fn minutes(v: Option<f64>) -> String {
    match v {
        None => "–".into(),
        Some(v) if v.is_infinite() => "not reached".into(),
        Some(v) => format!("{v:.0}"),
    }
}

/// Failures don't delay other authors: their posts' median and 90th
/// percentile against the run as is.
fn other_authors(out: &mut String, runs: &BTreeMap<Case, Run>) {
    let _ = writeln!(out, "\n## Failures don't delay other authors\n");
    let _ = writeln!(
        out,
        "The {AUTHORS} other authors' files posted from hour {EVENT_HOUR} to {LEFT_OUT_HOURS} hours before the run's end: minutes from the post to the first round's end at which 95% of the subscribers online that had joined before it hold it (its author apart). A file that never got there counts as slower than any.\n"
    );
    let _ = writeln!(
        out,
        "| Run | Files | Not reached | Median | 90th percentile | Allowed: median / 90th |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    let base = runs.get(&Case::AsIs).map(|r| {
        let m = reach_minutes(r);
        (quantile(&m, 0.5), quantile(&m, 0.9))
    });
    // Only what the run as is reached gives an allowed time.
    let allowed = |v: Option<f64>| {
        v.filter(|v| v.is_finite())
            .map(|v| v + (SLOWER_SHARE * v).max(SLOWER_MINUTES))
    };
    let mut verdicts = Vec::new();
    for (case, r) in runs {
        let m = reach_minutes(r);
        let (med, p90) = (quantile(&m, 0.5), quantile(&m, 0.9));
        let limits = base.map(|(bm, b9)| (allowed(bm), allowed(b9)));
        let _ = writeln!(
            out,
            "| {case} | {} | {} | {} | {} | {} |",
            m.len(),
            m.iter().filter(|v| v.is_infinite()).count(),
            minutes(med),
            minutes(p90),
            match (case, limits) {
                (Case::AsIs, _) | (_, None) => "–".into(),
                (_, Some((a, b))) => format!("{} / {}", minutes(a), minutes(b)),
            }
        );
        if *case != Case::AsIs
            && let Some((bm, b9)) = base
        {
            let v = overall(&[against_base(bm, med), against_base(b9, p90)]);
            let unreached: Vec<&str> = [(bm, "median"), (b9, "90th percentile")]
                .into_iter()
                .filter(|(b, _)| !b.is_some_and(f64::is_finite))
                .map(|(_, what)| what)
                .collect();
            verdicts.push(match v {
                Verdict::Met => format!("{case} **met**"),
                Verdict::Missed => format!("{case} **missed**"),
                Verdict::Inconclusive => format!(
                    "{case} **inconclusive**: the run as is didn't reach 95% at its {}",
                    unreached.join(" or its ")
                ),
            });
        }
    }
    if verdicts.is_empty() {
        let _ = writeln!(out, "\nNo run as is to compare with.");
    } else {
        let _ = writeln!(
            out,
            "\n- Median and 90th percentile within 10% or 15 minutes of the run as is, whichever is larger: {}",
            verdicts.join("; ")
        );
    }
}

/// Minutes from each new post to 95% of the subscribers online that had
/// joined before it (its author apart), sorted; never reached counts as
/// infinite. The posts that growth's mark for new posts reads: from its
/// first day judged to `LEFT_OUT_HOURS` before the run's end. A post that
/// no subscriber had joined before is left out.
fn new_posts_minutes(saved: &Saved) -> Vec<f64> {
    let from = REACH_FROM_DAY * 24;
    let to = saved.days * 24 - LEFT_OUT_HOURS;
    let mut out: Vec<f64> = saved
        .files
        .iter()
        .enumerate()
        .filter(|(_, f)| f.posted_hour >= from && f.posted_hour < to)
        .filter_map(|(i, _)| saved.post_life.get(&i))
        .filter(|life| life.had_subscribers)
        .map(|life| life.most_min.map_or(f64::INFINITY, f64::from))
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

/// Stage 6.5's world D at 100 beside its control, aim 7: talk doesn't
/// slow new posts' files. The measure and the allowance are the ones part
/// 8's cases are compared by.
pub fn new_posts_beside(run: &Saved, control: &Saved) -> String {
    let mut out = format!(
        "New posts' files from day {REACH_FROM_DAY} to {LEFT_OUT_HOURS} hours before the end: minutes from the post to the first round's end at which 95% of the subscribers online that had joined before it hold it, its author apart. A file that never got there counts as slower than any.\n\n| | Files | Not reached | Median | 90th percentile |\n|---|---:|---:|---:|---:|\n"
    );
    let (with, without) = (new_posts_minutes(run), new_posts_minutes(control));
    for (name, m) in [("The world", &with), ("The control", &without)] {
        let _ = writeln!(
            out,
            "| {name} | {} | {} | {} | {} |",
            m.len(),
            m.iter().filter(|v| v.is_infinite()).count(),
            minutes(quantile(m, 0.5)),
            minutes(quantile(m, 0.9))
        );
    }
    let at = |q: f64| against_base(quantile(&without, q), quantile(&with, q));
    let _ = writeln!(
        out,
        "\nMedian and 90th percentile within 10% or 15 minutes of the control's, whichever is larger: **{}**.",
        match overall(&[at(0.5), at(0.9)]) {
            // Nothing of the world's own to read is no better than nothing
            // of the control's.
            _ if with.is_empty() => "inconclusive",
            Verdict::Met => "met",
            Verdict::Missed => "missed",
            Verdict::Inconclusive => "inconclusive",
        }
    );
    out
}

/// The subscribers online at every hour's end of `hours` (a node goes away
/// and comes back at an hour's start, so online at an hour's end is online
/// all of it), and those online at some but not all.
fn online_through(r: &Run, hours: std::ops::RangeInclusive<i64>) -> (Vec<usize>, Vec<usize>) {
    let mut all = Vec::new();
    let mut part = Vec::new();
    let joined = r
        .hours
        .get(*hours.start() as usize)
        .map_or(0, |h| h.started);
    for n in 1..joined {
        let on = hours
            .clone()
            .filter(|&h| {
                r.hours
                    .get(h as usize)
                    .is_some_and(|x| x.online.contains(n))
            })
            .count();
        if on == hours.clone().count() {
            all.push(n);
        } else if on > 0 {
            part.push(n);
        }
    }
    (all, part)
}

/// Of `nodes`, those holding file `f` at hour `h`'s end.
fn holding(r: &Run, h: i64, f: usize, nodes: &[usize]) -> usize {
    r.hours
        .get(h as usize)
        .and_then(|x| x.holders.get(f))
        .map_or(0, |b| nodes.iter().filter(|&&n| b.contains(n)).count())
}

/// An honest author's files come back: 95% within 9 hours of her return,
/// all within an hour of her next post.
fn alice_back(out: &mut String, r: &Run) {
    let _ = writeln!(out, "\n## An honest author's files come back\n");
    let back = back_hour();
    let by = back + BACK_HOURS - 1;
    let next = next_post_hour();
    let (all, part) = online_through(r, back..=by);
    let (all_next, _) = online_through(r, next..=next);
    let _ = writeln!(
        out,
        "Alice was away from hour {EVENT_HOUR} to {back}, and posted again at hour {next}. Her {} files, held by the subscribers online through hours {back} to {by} ({} of them; {} more online for part of it, reported apart), and by those online through hour {next} ({}):\n",
        r.seen.event_files.len(),
        all.len(),
        part.len(),
        all_next.len()
    );
    let _ = writeln!(
        out,
        "| File | 9 hours after her return | Online for part of it | An hour after her next post |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    let (mut ok9, mut ok_next) = (true, true);
    for &f in &r.seen.event_files {
        let a = holding(r, by, f, &all);
        let p = holding(r, by, f, &part);
        let n = holding(r, next, f, &all_next);
        ok9 &= a as f64 >= REACH_SHARE * all.len() as f64;
        ok_next &= n == all_next.len();
        let _ = writeln!(
            out,
            "| {f} | {a} of {} | {p} of {} | {n} of {} |",
            all.len(),
            part.len(),
            all_next.len()
        );
    }
    let _ = writeln!(
        out,
        "\n- Within {BACK_HOURS} hours of her return, 95% of the subscribers online then hold each: {}",
        mark(ok9)
    );
    let _ = writeln!(
        out,
        "- Within an hour of her next post, all of them online hold each: {}",
        mark(ok_next)
    );
}

/// Alice goes away after seeding: how far her 5 files spread from the
/// copies she sent before going, while she was away and after her return.
fn seeded(out: &mut String, r: &Run) {
    let _ = writeln!(out, "\n## Alice goes away after seeding\n");
    let back = back_hour();
    // The hours' ends to read, after the posts at hour EVENT_HOUR's start.
    let at = [
        ("1 hour", EVENT_HOUR),
        ("3 hours", EVENT_HOUR + 2),
        ("6 hours", EVENT_HOUR + 5),
        ("12 hours", EVENT_HOUR + 11),
        ("24 hours, as she's back", back - 1),
        ("9 hours after her return", back + BACK_HOURS - 1),
    ];
    let online = |h: i64| -> Vec<usize> {
        r.hours.get(h as usize).map_or_else(Vec::new, |x| {
            x.online.iter().filter(|&n| n != growth::ALICE).collect()
        })
    };
    let _ = writeln!(
        out,
        "Alice posted her {} files at hour {EVENT_HOUR}, nobody handed them; her node stayed online {SEED_MINUTES} minutes, then was away until hour {back}. Her whole copies of each to other nodes before she went; then, at each hour's end, the subscribers online holding it, of those online; and the minutes from her post to the first round's end at which 95% of the subscribers online held it. No marks are set for this world.\n",
        r.seen.event_files.len()
    );
    let mut head = String::from("| File | Her copies |");
    let mut rule = String::from("| --- | --- |");
    for (label, _) in &at {
        let _ = write!(head, " {label} |");
        rule.push_str(" --- |");
    }
    let _ = writeln!(out, "{head} To 95% (minutes) |\n{rule} --- |");
    for &f in &r.seen.event_files {
        let copies: u32 = r.saved.author_copies.get(&f).map_or(0, |v| v.iter().sum());
        let mut row = format!("| {f} | {copies} |");
        for (_, h) in &at {
            let on = online(*h);
            let _ = write!(row, " {} of {} |", holding(r, *h, f, &on), on.len());
        }
        let to = r
            .seen
            .reached_ms
            .get(&f)
            .map(|&ms| (ms - r.saved.files[f].posted_ms) as f64 / 60_000.0);
        let _ = writeln!(
            out,
            "{row} {} |",
            minutes(Some(to.unwrap_or(f64::INFINITY)))
        );
    }
}

/// No failed file is starved: none of the subscribers online through the
/// 24 hours after Alice's return has never received one of her files by
/// then (amended 2026-12-12: a copy received and let go since, for other
/// files' room, is delivery followed by turnover, and is counted apart),
/// with each file's picks.
fn not_starved(out: &mut String, r: &Run) {
    let _ = writeln!(out, "\n## No failed file is starved\n");
    let back = back_hour();
    let end = back + STARVED_HOURS - 1;
    let (all, _) = online_through(r, back..=end);
    let back_ms = r.saved.hour0_ms + back * HOUR_MS;
    let end_ms = r.saved.hour0_ms + (end + 1) * HOUR_MS;
    let _ = writeln!(
        out,
        "The {} subscribers online through hours {back} to {end}. Of those that don't hold a file at hour {end}'s end: never received it, and received it (held at a round's end since her return) then let it go. Rounds from her return to the first pick of each file, at each subscriber that picked it; picks after failing, and by the guard (`FailedPicked`).\n",
        all.len()
    );
    let _ = writeln!(
        out,
        "| File | Lacking at hour {end}'s end: never received / received, then let go | Picked at | Rounds to pick: median / most | Picked after failing / by the guard |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    let (mut never, mut let_go) = (0, 0);
    for &f in &r.seen.event_files {
        let picks: Vec<&EventPick> = r.seen.picks.iter().filter(|p| p.file == f).collect();
        let received = |n: usize| {
            picks
                .iter()
                .any(|p| p.node == n && p.first_held_ms.is_some_and(|at| at <= end_ms))
                || (back..=end).any(|h| holding(r, h, f, &[n]) == 1)
        };
        let lacking: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&n| holding(r, end, f, &[n]) == 0)
            .collect();
        let gone = lacking.iter().filter(|&&n| received(n)).count();
        never += lacking.len() - gone;
        let_go += gone;
        let mut rounds: Vec<f64> = picks
            .iter()
            .filter_map(|p| p.first_fetch_ms)
            .map(|at| ((at - back_ms) / ROUND_MS) as f64)
            .collect();
        rounds.sort_by(f64::total_cmp);
        let _ = writeln!(
            out,
            "| {f} | {} / {gone} | {} | {} / {} | {} / {} |",
            lacking.len() - gone,
            rounds.len(),
            super::show(quantile(&rounds, 0.5)),
            super::show(rounds.last().copied()),
            picks.iter().map(|p| p.failed_picked).sum::<u32>(),
            picks.iter().map(|p| p.by_guard).sum::<u32>(),
        );
    }
    let guard = r.hours[back as usize..=(end as usize).min(r.hours.len() - 1)]
        .iter()
        .fold((0, 0, 0), |(a, b, c), h| {
            let f = &h.diag.failures;
            (a + f.guard_rounds, b + f.guard_picks, c + f.guard_none)
        });
    let _ = writeln!(
        out,
        "\nThe guard's rounds in those hours, every node: {}, with {} picks; {} with nothing to pick.\n",
        guard.0, guard.1, guard.2
    );
    let _ = writeln!(
        out,
        "- No subscriber online for the {STARVED_HOURS} hours after her return has never received one of her files then: {} ({let_go} received and let go since, counted apart)",
        mark(never == 0)
    );
}

/// Room, records and waits over the whole run, by case (ADR 0047, amended
/// 2026-12-11); each run's own report has them by day.
fn room(out: &mut String, runs: &BTreeMap<Case, Run>) {
    let _ = writeln!(
        out,
        "\n## Room, records and waits (ADR 0047, amended 2026-12-11)\n\nOver the whole run; each run's own report has them by day, with the numbers it ran with. Copies let go for records; for wanted files, and of those whose file hadn't come by the end. Records passed over (the owner's own refused). Subscriptions behind: the most in an hour, and the hours with any. Wanted files no copy could go for. Parts let go. Fetches cut to the cycle's sources; files waited; evidence; short waits.\n"
    );
    let _ = writeln!(
        out,
        "| Run | For records | For wanted files (not come) | Records passed over (own refused) | Behind: most / hours | No room | Parts let go | Cycles cut | Files waited (for a busy source) | Evidence | Short waits |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for (case, r) in runs {
        let all = r
            .hours
            .iter()
            .fold(osp_node::community::CommunityDiag::default(), |a, h| {
                a.plus(&h.diag)
            });
        let (x, f) = (all.distribution, all.failures);
        let wanted: usize = r
            .saved
            .days_seen
            .iter()
            .map(|d| {
                let g = &d.decisions.let_go_for;
                g.new + g.opened + g.fill + g.other
            })
            .sum();
        let most = r.hours.iter().map(|h| h.behind).max().unwrap_or(0);
        let hours = r.hours.iter().filter(|h| h.behind > 0).count();
        let _ = writeln!(
            out,
            "| {case} | {} | {wanted} ({}) | {} ({}) | {most} / {hours} | {} | {} | {} | {} ({}) | {} | {} |",
            x.for_records,
            r.saved.let_go_waiting,
            x.records_passed_over,
            x.own_refused,
            x.no_room,
            x.parts_let_go,
            f.cycles_cut,
            f.file_waits_begun,
            f.waited_for_busy,
            f.evidence,
            f.short_waits
        );
    }
}

/// The whole catalogue: the subscribers' copies, never an author's of its
/// own post. The most files with no reachable copy at any hour's end; at
/// the run's end, files with no reachable copy and files held by no
/// subscriber, and of those, the ones still whole at their author's node.
fn catalogue(out: &mut String, runs: &BTreeMap<Case, Run>) {
    let _ = writeln!(out, "\n## The whole catalogue\n");
    let _ = writeln!(
        out,
        "The subscribers' copies: an author's copy of its own post isn't one of them. Of the files held by no subscriber at the end, those still whole at their author's node, online or away.\n"
    );
    let _ = writeln!(
        out,
        "| Run | Files | Most with no reachable copy at an hour's end | At the end: no reachable copy / held by no subscriber | Of those, at the author's node |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    for (case, r) in runs {
        let unreachable = |h: &Hour| {
            h.holders
                .iter()
                .filter(|b| b.and(&h.online).is_empty())
                .count()
        };
        let most = r.hours.iter().map(unreachable).max().unwrap_or(0);
        let (end_u, end_l, at_author) = r.hours.last().map_or((0, 0, None), |h| {
            let unheld: Vec<usize> = (0..h.holders.len())
                .filter(|&f| h.holders[f].is_empty())
                .collect();
            let kept = &r.saved.author_holds_at_end;
            let at_author = (!kept.is_empty()).then(|| {
                unheld
                    .iter()
                    .filter(|&&f| kept.get(f) == Some(&true))
                    .count()
            });
            (unreachable(h), unheld.len(), at_author)
        });
        let _ = writeln!(
            out,
            "| {case} | {} | {most} | {end_u} / {end_l} | {} |",
            r.saved.files.len(),
            at_author.map_or_else(|| "–".to_owned(), |n| n.to_string())
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosting::growth::PostLife;

    #[test]
    fn each_author_posts_four_distinct_hours_a_day() {
        let hours = author_hours(7, DAYS);
        for day in 0..DAYS {
            for author in 1..=AUTHORS {
                let mine: Vec<i64> = hours
                    .range(day * 24..(day + 1) * 24)
                    .filter(|(_, a)| a.contains(&author))
                    .map(|(&h, _)| h)
                    .collect();
                assert_eq!(mine.len(), AUTHOR_FILES, "day {day}, author {author}");
            }
        }
        assert_eq!(
            author_hours(7, DAYS),
            hours,
            "the same seed, the same hours"
        );
    }

    #[test]
    fn alice_is_quiet_from_the_event_to_her_next_post() {
        assert!(!alice_quiet(EVENT_HOUR - 1));
        assert!(alice_quiet(EVENT_HOUR));
        assert!(alice_quiet(back_hour() + QUIET_HOURS - 1));
        assert!(!alice_quiet(next_post_hour()));
        // Hour 86 is 14:00 on day 3, an hour she posts in.
        assert_eq!(next_post_hour(), 86);
    }

    #[test]
    fn takers_are_never_authors_and_the_same_for_the_same_world() {
        let online: Vec<usize> = (1..=SUBSCRIBERS).collect();
        let t = takers(3, &online);
        assert_eq!(t.len(), TAKERS);
        assert!(t.iter().all(|&n| n > TOM));
        assert_eq!(takers(3, &online), t);
    }

    #[test]
    fn a_control_that_never_reached_95_percent_proves_nothing() {
        let inf = Some(f64::INFINITY);
        // Within 15 minutes, or 10% of a longer time.
        assert_eq!(against_base(Some(30.0), Some(45.0)), Verdict::Met);
        assert_eq!(against_base(Some(30.0), Some(46.0)), Verdict::Missed);
        assert_eq!(against_base(Some(300.0), Some(330.0)), Verdict::Met);
        // Reached as is, not with the troll: missed.
        assert_eq!(against_base(Some(30.0), inf), Verdict::Missed);
        // Never reached as is: inconclusive, whether the other run reached
        // it or not, and never met.
        assert_eq!(against_base(inf, inf), Verdict::Inconclusive);
        assert_eq!(against_base(inf, Some(10.0)), Verdict::Inconclusive);
        assert_eq!(against_base(None, Some(10.0)), Verdict::Inconclusive);
        // A miss outweighs an inconclusive statistic; one inconclusive
        // statistic keeps a run from being met.
        assert_eq!(
            overall(&[Verdict::Inconclusive, Verdict::Missed]),
            Verdict::Missed
        );
        assert_eq!(
            overall(&[Verdict::Met, Verdict::Inconclusive]),
            Verdict::Inconclusive
        );
        assert_eq!(overall(&[Verdict::Met, Verdict::Met]), Verdict::Met);
    }

    /// World D's files beside its control's: the median and the 90th
    /// percentile each within 15 minutes or 10%, over the posts judged and
    /// no others.
    #[test]
    fn a_worlds_new_posts_are_read_beside_its_controls() {
        // A five-day run with a post an hour, each at 95% after `min`.
        let world = |min: &dyn Fn(i64) -> Option<u32>| {
            let mut s = Saved {
                days: 5,
                ..Saved::default()
            };
            for hour in 0..5 * 24 {
                s.files.push(File {
                    blob: BlobHash::from_bytes([hour as u8; 32]),
                    posted_hour: hour,
                    author: 0,
                    posted_ms: hour * HOUR_MS,
                    case_only: false,
                    record: None,
                });
                s.post_life.insert(
                    hour as usize,
                    PostLife {
                        had_subscribers: true,
                        most_min: min(hour),
                        ..PostLife::default()
                    },
                );
            }
            s
        };
        let says = |run: &Saved, control: &Saved| {
            let text = new_posts_beside(run, control);
            ["met", "missed", "inconclusive"]
                .into_iter()
                .find(|v| text.contains(&format!("**{v}**")))
                .unwrap()
        };
        let control = world(&|_| Some(12));
        // Hours 72 to 113: 42 posts.
        assert_eq!(new_posts_minutes(&control).len(), 42);
        assert_eq!(says(&control, &control), "met");
        assert_eq!(says(&world(&|_| Some(27)), &control), "met");
        assert_eq!(says(&world(&|_| Some(28)), &control), "missed");
        // One post in seven slow moves the 90th percentile alone.
        let slow = |h: i64| Some(if h % 7 == 0 { 40 } else { 12 });
        assert_eq!(says(&world(&slow), &control), "missed");
        // One that never got there is slower than any.
        let never = |h: i64| (h % 7 != 0).then_some(12);
        assert_eq!(says(&world(&never), &control), "missed");
        // Before day 3 and in the last six hours nothing is judged.
        let outside = |h: i64| Some(if (72..114).contains(&h) { 12 } else { 900 });
        assert_eq!(says(&world(&outside), &control), "met");
        // A control that didn't get there, a run that kept no times and
        // one with no post to read show nothing.
        assert_eq!(says(&control, &world(&|_| None)), "inconclusive");
        let mut unread = control.clone();
        unread.post_life.clear();
        assert_eq!(says(&unread, &control), "inconclusive");
        assert_eq!(says(&control, &unread), "inconclusive");
    }

    #[test]
    fn a_case_reads_back_as_written() {
        for c in Case::ALL {
            assert_eq!(c.to_string().parse::<Case>().unwrap(), c);
        }
        assert!(Case::RUN.iter().all(|c| *c != Case::Seeding));
        assert_eq!(Case::Seeding.alice_leaves_round(), 10);
        assert!("tom".parse::<Case>().is_err());
    }
}
