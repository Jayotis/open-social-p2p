//! Part 1 of the measured run (`docs/testing/p12-hosting.md`, "The
//! measured run: marks"): one community growing from 20 to 1,000
//! subscribers, with the settings as built.
//!
//! Alice founds Gardeners and posts 20 files of 256 KiB a day, one an hour
//! (another size with `Media`, ADR 0047, amended 2026-12-13, second, part
//! 6, which can cap every node's upload too).
//! Subscribers join in waves, each through a contact: the first 50th of
//! them through Alice at the start, then each through an earlier subscriber
//! picked at random, never Alice. A tenth have joined by day 1, three
//! tenths by day 2 and all by day 3, each day's newcomers spread over its
//! hours. Each subscriber's budget holds about 40 files. Every node stays
//! online from the time it joins (ADR 0047, amended 2026-12-13, second,
//! part 3): nodes are always on, and outages are faults, which only part
//! 8's cases bring. Runs before that sent 5% of the subscribers away each
//! day for 6 to 48 hours. A node is started when it joins, and every node
//! online runs a round each 3 minutes of test clock, each in its own task.
//!
//! The harness keeps, each hour, who's online and who holds each file
//! (a node away keeps what it held), and each day what every node sent, by
//! kind. A newcomer's reachable peers are read each hour of its first day.
//! Files posted from day 2 on are followed step by step at each subscriber
//! (`late`).
//! Each hour a node outside the community samples fetches from the
//! subscribers (`sample_fetches`). `report` turns that into the part's
//! marks.
//!
//! A trial (`Settings::trial_hours`) sizes the run first: every subscriber
//! joins in the first hour, Alice has posted three days of files, and the
//! harness runs a few hours and says how long the whole run would take.
//!
//! For stage 4 as amended (the marks accepted on 2026-12-10), owners open
//! files: each subscriber online opens 5 a day at random times, 3 posted in
//! the last 2 days and 2 older, picked at random (`Opens`). Their own seed
//! draws them, so a control run with one setting changed opens the same
//! files at the same times.
//!
//! Part 8 (`fails`) runs in this world, its subscribers all joined during
//! day 0, with 4 more authors and Tom, and the troll or Alice's outage
//! (`Settings::fails`).

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
    io::Write as _,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use iroh::EndpointId;
use osp_node::{
    SimSettings,
    community::{
        AskOutcomes, ByReferral, CommunityDecision, CommunityDiag, CommunityTraffic, FetchWhy,
        LackedSeen, Received, Refusals, RoomSplit, Scarcity, SourceTier,
    },
    simnet::SimNet,
};
use osp_proto::{BlobHash, CommunityId, ObjectId, standing::MIN_WORK_DAYS};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use super::diagnostic::{self, ExclusionSeen, PeerTables};
use super::estimates::{self, Allowance, Estimates};
use super::fails::{self, Case, Seen};
use super::founders;
use super::graph::{self, Graph};
use super::late::{self, Follow, Late};
use super::selection::{IntroDay, Introducer, Intros, Saturated, ServedSeen};
use super::{
    Bits, DAY_MS, HOUR_MS, Key, NETWORK_WAIT, Peer, ROUND_MS, clock_to, cpu_secs, dir_bytes,
    file_bytes, found_with, import, label, memory, pct, quantile, show,
};
use crate::month::rng::Rng;

pub(super) const ALICE: usize = 0;
const FILE_BYTES: usize = 256 * 1024;
pub const DAILY_FILES: i64 = 20;
/// About 40 files, and room for the records.
const QUOTA_MB: u64 = 11;
/// About how many files of 256 KiB `QUOTA_MB` holds with the records.
const ROOM_FILES: usize = 40;
/// Alice's community budget for files of 256 KiB, in MB.
const ALICE_QUOTA_MB: u64 = 1024;
const ROUNDS_AN_HOUR: i64 = HOUR_MS / ROUND_MS;
/// Files Alice has posted before a trial: three days' worth.
const TRIAL_FILES: i64 = 3 * DAILY_FILES;
/// Reachable peers other than Alice a newcomer should have.
const PEERS_WANTED: usize = 3;
/// A node's online time starts a moment after its join is recorded, while
/// it starts up, so a newcomer online all day measures just under 24 hours.
/// "Online for 24 hours" allows this much short of it.
pub(super) const FULL_DAY_H: f64 = 24.0 - 1.0 / 60.0;
/// Copies of a file, elsewhere than its holder, the nodes aim for.
pub(super) const TARGET: usize = 3;
/// A community's potential peers when full (ADR 0047 §4.2).
const POTENTIAL_FULL: usize = 32;
/// Distinct causes of unreachable checks of a peer online kept a day; the
/// rest are counted together.
const MAX_CAUSES: usize = 32;
/// Every this many subscribers, one node's home is measured on disk.
const DISK_SAMPLE_EVERY: usize = 100;
/// Sampled fetches an hour, holders tried for each, and the wait for each.
const SAMPLES: usize = 10;
const TRIES: usize = 5;
const TRY_WAIT: Duration = Duration::from_secs(10);
/// Mixed into the seed for the samples' own random choices, so sampling
/// leaves the run's joins and absences as they were.
const SAMPLE_SEED: u64 = 0x5a3b_1e5f;
/// Files each subscriber online opens a day (4.6, the maintainer,
/// 2026-12-10): posted in the last `RECENT_HOURS`, and older.
const OPENS_RECENT: usize = 3;
const OPENS_OLDER: usize = 2;
const RECENT_HOURS: i64 = 48;
/// Mixed into the seed for the opens' own draws, as `SAMPLE_SEED` is.
const OPEN_SEED: u64 = 0x09e7_f11e;
/// The failed asks a subscriber a day may average: the timed survey's
/// questions (4.6, part 1 and part 8).
pub const FAILED_ASKS_A_DAY: f64 = 1100.0;
/// A new post's file should be held within this many hours of posting
/// by `REACH_SHARE` of the subscribers online throughout, from this day.
const REACH_HOURS: i64 = 6;
const REACH_SHARE: f64 = 0.95;
const REACH_FROM_DAY: i64 = 3;

pub struct Settings {
    pub dir: PathBuf,
    pub seed: u64,
    pub subscribers: usize,
    pub days: i64,
    /// A trial of this many hours instead of the run.
    pub trial_hours: Option<i64>,
    /// The cap on every wait for a peer that doesn't answer.
    pub wait: Duration,
    /// Whether nodes record their community decisions for the report's
    /// counts of them. Off measures what recording costs.
    pub decision_record: bool,
    /// Hours to profile with `perf` (10 minutes of wall time from each
    /// hour's start).
    pub perf_hours: Vec<i64>,
    /// When the test clock starts, in Unix milliseconds: fixed, so each UTC
    /// day's allowances begin at the same hours of every run. None starts
    /// it at the time the run is launched.
    pub clock_start: Option<i64>,
    /// ADR 0051's variant the nodes run.
    pub scarcity: Scarcity,
    /// The day by whose start every subscriber has joined: 3 as built; 2
    /// ends the joining a day earlier (ADR 0051, the hour-72 transition).
    pub join_days: i64,
    /// Files a node's plan may hold room for at once, while copies are let
    /// go for them: the node's own (8) unless set.
    pub room_files: usize,
    /// Most whole copies of one file a node sends an hour: the node's own
    /// (none) unless set.
    pub file_copies: usize,
    /// Whether nodes count copies, as before ADR 0047's amendment of
    /// 2026-12-10 (stage 9b's counting): on for variants B to E whatever
    /// this says.
    pub counting: bool,
    /// Whether subscribers send hosting notifications and ask a busy
    /// author `who_hosts` (ADR 0047, part E): off for 4.6's control.
    pub notifications: bool,
    /// Whether owners open files (4.6 as amended): off when counting, as
    /// the runs before it had none.
    pub opens: bool,
    /// Part 8's world and case (`fails`): more authors, and the troll or
    /// Alice's outage.
    pub fails: Option<Case>,
    /// Part 3's world and the case run in it (`founders`): parts 3, 5 and
    /// 7. Not with `fails`.
    pub founders: Option<founders::Case>,
    /// Part 8: write each node's decisions on fetching to
    /// `decisions.jsonl`, with the wanted files it passed over and why
    /// (`SimSettings::record_passed`), to trace a slow post.
    pub trace: bool,
    /// The file's own wait, the source waits and the stalled part.
    pub waits: Waits,
    /// Holders announce, and its variants (ADR 0047, amended 2026-12-13).
    pub spread: Spread,
    /// The files' size and every node's upload (amended 2026-12-13,
    /// second, part 6).
    pub media: Media,
    /// The community's founding members, Alice and the first subscribers
    /// to join, `FOUNDING_MEMBERS` (ADR 0050's smallest roster) or 1, as
    /// before, for Alice alone. Stage 5's vouchers count only from members,
    /// traced back to the founding ones (ADR 0048 §5.2), and Alice, the
    /// only author, needs nothing from anyone: alone, no subscriber can
    /// become a member. Part 8's members are its authors and Tom.
    pub founding_members: usize,
}

/// The founding members of a world that measures membership: ADR 0050's
/// smallest roster.
pub const FOUNDING_MEMBERS: usize = 4;

/// The files' size and every node's upload (ADR 0047, amended 2026-12-13,
/// second, part 6): 256 KiB and no cap unless set. A capped run and its
/// control keep the same size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Media {
    /// Each file's size in bytes.
    pub file_bytes: usize,
    /// Every node's `serving.max_upload_mbps`, Alice's included: 0 for no
    /// cap, as every run before part 6.
    pub upload_mbps: u64,
}

impl Default for Media {
    fn default() -> Self {
        Media {
            file_bytes: FILE_BYTES,
            upload_mbps: 0,
        }
    }
}

impl Media {
    /// A subscriber's community budget, in MB: `QUOTA_MB`, which holds
    /// about `ROOM_FILES` files of 256 KiB with the records, and room for
    /// as many of this size.
    pub fn quota_mb(&self) -> u64 {
        let extra = ROOM_FILES * self.file_bytes.saturating_sub(FILE_BYTES);
        QUOTA_MB + (extra as u64).div_ceil(1 << 20)
    }

    /// Alice's community budget, in MB: 1,024 for files of 256 KiB, as
    /// much more as the files are larger.
    pub fn alice_quota_mb(&self) -> u64 {
        (ALICE_QUOTA_MB * self.file_bytes as u64).div_ceil(FILE_BYTES as u64)
    }

    /// How long the harness's sampling node waits for a copy: 10 seconds,
    /// or with a cap, 4 times a copy's time at it if that's longer.
    fn try_wait(&self) -> Duration {
        match self.upload_mbps {
            0 => TRY_WAIT,
            mbps => TRY_WAIT.max(Duration::from_secs_f64(
                4.0 * self.file_bytes as f64 * 8.0 / (mbps as f64 * 1e6),
            )),
        }
    }

    /// How a report names them.
    pub fn describe(&self) -> String {
        let size = if self.file_bytes.is_multiple_of(1 << 20) {
            format!("{} MiB", self.file_bytes >> 20)
        } else {
            format!("{} KiB", self.file_bytes >> 10)
        };
        match self.upload_mbps {
            0 => format!("files of {size}, no upload cap"),
            mbps => format!("files of {size}, every node's upload capped at {mbps} Mbit/s"),
        }
    }
}

/// Holders announce, and its variants (ADR 0047, amended 2026-12-13): the
/// node's own unless set, for the comparisons. The author's first spread
/// was one until the maintainer removed it (2026-12-15); runs saved before
/// say whether they had it, and it's left unread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spread {
    /// Holders announce new posts' files, and nodes recover missed
    /// announcements.
    pub announce: bool,
    /// A holder's own first spread, a variant.
    pub holder_spread: bool,
    /// Peer recovery (amended 2026-12-13, second, part 4): recovery's
    /// question brought forward once a file. On since the maintainer kept
    /// it (2026-12-15); off in runs before it was built.
    #[serde(default)]
    pub recover_early: bool,
    /// The author's help, a variant (amended 2026-12-13, second, part 5):
    /// for new posts' files, checks in order of need, `who_hosts` before
    /// the author's node, one name, and prompt notifications. Off in runs
    /// before it was built.
    #[serde(default)]
    pub author_assist: bool,
    /// Community files fetched from each node's media endpoint, as before
    /// the route's correction (ADR 0047, 2026-12-14): the control of its
    /// cost. Runs saved before it was built fetched so.
    #[serde(default = "fetched_from_media")]
    pub from_media: bool,
}

/// Runs saved before the route's correction fetched community files from
/// the media endpoint.
fn fetched_from_media() -> bool {
    true
}

impl Default for Spread {
    fn default() -> Self {
        let s = SimSettings::default();
        Spread {
            announce: s.community_announce,
            holder_spread: s.community_holder_first_spread,
            recover_early: s.community_recover_early,
            author_assist: s.community_author_assist,
            from_media: s.community_fetch_from_media,
        }
    }
}

impl Spread {
    /// As every run before the amendment was: none of it, on the route
    /// files are fetched by as corrected.
    pub fn before() -> Self {
        Spread {
            announce: false,
            holder_spread: false,
            recover_early: false,
            author_assist: false,
            from_media: SimSettings::default().community_fetch_from_media,
        }
    }

    /// `settings` with these.
    pub fn apply(&self, settings: SimSettings) -> SimSettings {
        SimSettings {
            community_announce: self.announce,
            community_holder_first_spread: self.holder_spread,
            community_recover_early: self.recover_early,
            community_author_assist: self.author_assist,
            community_fetch_from_media: self.from_media,
            ..settings
        }
    }

    /// How a report names them.
    pub fn describe(&self) -> String {
        let on = |b: bool| if b { "on" } else { "off" };
        format!(
            "holders announce {}, a holder's own first spread {}, peer recovery {}, the author's help {}; community files fetched from {}",
            on(self.announce),
            on(self.holder_spread),
            on(self.recover_early),
            on(self.author_assist),
            if self.from_media {
                "each node's media endpoint"
            } else {
                "viewing endpoints"
            }
        )
    }
}

/// What a fetch asks and how long a file and a part wait (ADR 0047, amended
/// 2026-12-11): the node's own numbers unless set, as the small worlds
/// choose them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waits {
    /// The most sources one fetch asks.
    pub cycle_sources: usize,
    /// A file's first wait after a fetch that brought nothing, and the
    /// longest, in minutes.
    pub file_wait_mins: u64,
    pub file_wait_cap_mins: u64,
    /// A source's short wait after "not held" for a new post's file known
    /// to exist, in minutes, and how many it gets for one file.
    pub short_wait_mins: u64,
    pub short_waits: u32,
    /// How long a part goes with no new bytes before it's stalled, in
    /// minutes.
    pub part_stall_mins: u64,
}

impl Default for Waits {
    fn default() -> Self {
        let s = SimSettings::default();
        let mins = |d: Duration| d.as_secs() / 60;
        Waits {
            cycle_sources: s.community_cycle_sources,
            file_wait_mins: mins(s.community_file_wait),
            file_wait_cap_mins: mins(s.community_file_wait_cap),
            short_wait_mins: mins(s.community_short_wait),
            short_waits: s.community_short_waits,
            part_stall_mins: mins(s.community_part_stall),
        }
    }
}

impl Waits {
    /// `settings` with these numbers.
    pub fn apply(&self, settings: SimSettings) -> SimSettings {
        let mins = |m: u64| Duration::from_secs(m * 60);
        SimSettings {
            community_cycle_sources: self.cycle_sources,
            community_file_wait: mins(self.file_wait_mins),
            community_file_wait_cap: mins(self.file_wait_cap_mins),
            community_short_wait: mins(self.short_wait_mins),
            community_short_waits: self.short_waits,
            community_part_stall: mins(self.part_stall_mins),
            ..settings
        }
    }
}

impl Settings {
    /// Whether owners open files.
    fn opens(&self) -> bool {
        self.opens && !self.counts()
    }

    /// Whether the nodes count copies.
    fn counts(&self) -> bool {
        self.counting || self.scarcity != Scarcity::A
    }

    /// Subscribers joined by the start of day `d`: a 50th at the start, a
    /// tenth by day 1, three tenths by day 2, all by day `join_days` (3,
    /// unless set otherwise).
    fn by_day(&self, d: i64) -> usize {
        let n = self.early();
        if d >= self.join_days {
            return n;
        }
        match d {
            ..=0 => (n / 50).max(1),
            1 => n / 10,
            _ => 3 * n / 10,
        }
    }

    /// Subscribers joined by the start of round `r` of hour `hour`: each
    /// hour's newcomers spread over its rounds. A trial's all join in its
    /// first hour.
    fn joined_at(&self, hour: i64, r: i64) -> usize {
        let first = self.by_day(0);
        let rounds = ROUNDS_AN_HOUR as usize;
        if self.trial_hours.is_some() {
            return if hour == 0 {
                first + (self.subscribers - first) * r as usize / (rounds - 1)
            } else {
                self.subscribers
            };
        }
        let before = if hour == 0 {
            first
        } else {
            self.joined_by(hour - 1)
        };
        before + (self.joined_by(hour) - before) * r as usize / (rounds - 1)
    }

    /// Subscribers joined by the end of hour `hour`.
    fn joined_by(&self, hour: i64) -> usize {
        if self.trial_hours.is_some() {
            return self.subscribers;
        }
        let late = match self.founders {
            Some(_) if hour >= founders::LATE_HOUR => self.subscribers - self.early(),
            _ => 0,
        };
        let (d, hh) = (hour / 24, hour % 24);
        let (from, to) = (self.by_day(d), self.by_day(d + 1));
        if d >= self.join_days {
            return self.early() + late;
        }
        from + (to - from) * (hh as usize + 1) / 24 + late
    }

    /// Subscribers who join from the start: in part 3's world, all but
    /// day 5's.
    fn early(&self) -> usize {
        match self.founders {
            Some(_) => self.subscribers.saturating_sub(founders::LATE),
            None => self.subscribers,
        }
    }
}

pub fn name(n: usize) -> String {
    if n == ALICE {
        "Alice".into()
    } else {
        format!("Sub-{n:04}")
    }
}

/// The end of one hour.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Hour {
    pub hour: i64,
    /// Nodes started so far: Alice and the subscribers joined.
    pub started: usize,
    pub online: Bits,
    /// For each file posted so far, the nodes holding it whole, a node
    /// away counted by what it held when it went.
    pub holders: Vec<Bits>,
    /// What every node sent this hour, together, and Alice's.
    pub sent: CommunityTraffic,
    pub alice_sent: CommunityTraffic,
    /// Wall time of the hour, and the process's CPU time in it.
    pub wall_secs: f64,
    pub cpu_secs: f64,
    pub rounds: usize,
    #[serde(default)]
    pub fetches: Fetches,
    /// What every node's community rounds did this hour, counted.
    #[serde(default)]
    pub diag: CommunityDiag,
    /// The peer tables of the nodes online at the hour's end.
    #[serde(default)]
    pub peer_tables: PeerTables,
    /// The estimating checks' allowance at the hour's end, and each node's
    /// estimate of the files it lacks against their holders online (run E).
    #[serde(default)]
    pub allowance: Allowance,
    #[serde(default)]
    pub estimates: Estimates,
    /// Subscribers online introducing themselves at the hour's end, and of
    /// them those past their first day (ADR 0047 §4.2, amended for run E).
    #[serde(default)]
    pub introducing: usize,
    #[serde(default)]
    pub introducing_settled: usize,
    /// Nodes whose subscription was behind on its records at the hour's
    /// end, online or not (ADR 0047, amended 2026-12-11, room in order).
    #[serde(default)]
    pub behind: usize,
    /// What the subscribers' room for the community held at the hour's
    /// end, each part the median of theirs (ADR 0047, amended 2026-12-12:
    /// a bound on the files the owner opened).
    #[serde(default)]
    pub room: RoomSplit,
}

/// One hour's sampled fetches: reachability, as a node outside the
/// community sees it, of files posted at least an hour before, from the
/// subscribers holding them online (never Alice).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Fetches {
    pub tried: usize,
    pub fetched: usize,
    /// No subscriber holding it was online: nothing to fetch from.
    pub no_copy_online: usize,
    /// Every holder tried (at most `TRIES`) failed.
    pub failed: usize,
}

/// One subscriber's first day, and its work.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Newcomer {
    pub joined_hour: i64,
    /// When it joined, on the test clock.
    pub joined_ms: i64,
    pub contact: usize,
    /// Hours online in its first 24.
    pub first_day_online_h: f64,
    /// Hours after joining when it first had `PEERS_WANTED` reachable peers
    /// other than Alice, online then; and the most it had in its first day.
    pub peers_at_hour: Option<i64>,
    pub most_peers: usize,
    /// Hours online from joining to the run's end.
    pub online_h: f64,
    /// Other subscribers that name it a reachable peer or a partner, at
    /// the end: it served them checked records or a file.
    pub named_by: usize,
    /// Its own community rounds in the hours of its first day, counted:
    /// its tries of potential peers (and those passed over with none
    /// left), the referrals it was sent, its exclusions, connections and
    /// fetches.
    #[serde(default)]
    pub first_day: CommunityDiag,
    /// The introductions it sent in its first day, by what the subscribers
    /// it introduced itself to made of them.
    #[serde(default)]
    pub introductions_sent: ByReferral,
    /// The same, by the subscriber it introduced itself to.
    #[serde(default)]
    pub introduced_to: BTreeMap<usize, ByReferral>,
}

/// What the nodes decided and checked, by day.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Decisions {
    pub haves: usize,
    pub checks: usize,
    pub checks_failed: usize,
    pub checks_timed_out_online: usize,
    pub fetches: usize,
    pub picks: usize,
    pub retired: usize,
    pub at_once: usize,
    /// Files picked to fetch, against who held them (P12 4.6 trace).
    #[serde(default)]
    pub picks_seen: Picks,
    /// Nodes that passed over a referral ask in the day as the node's
    /// retries were spent, and as a peer's were (ADR 0047 §4.2, amended
    /// 2026-12-07).
    #[serde(default)]
    pub nodes_out_of_retries: usize,
    #[serde(default)]
    pub nodes_spent_a_peer: usize,
    /// Unreachable piece checks by where they stopped ("out of time
    /// connecting", "failed later", ...), of a peer online then and of one
    /// away; and the innermost causes of those of a peer online.
    #[serde(default)]
    pub checks_online_stopped: BTreeMap<String, usize>,
    #[serde(default)]
    pub checks_away_stopped: BTreeMap<String, usize>,
    #[serde(default)]
    pub checks_online_causes: BTreeMap<String, usize>,
    /// Unreachable piece checks that failed after connecting, by how their
    /// connection had closed ("still open", "closed before handed over: by
    /// this node", ...), of a peer online then and of one away.
    #[serde(default)]
    pub checks_online_closed: BTreeMap<String, usize>,
    #[serde(default)]
    pub checks_away_closed: BTreeMap<String, usize>,
    /// Who turned others away as busy in the day (ADR 0047 §4.2, busy peers).
    #[serde(default)]
    pub refusers: Refusers,
    /// Whole files fetched by subscribers (ADR 0051): useful when fewer
    /// than the target of other nodes held the file online at the last
    /// hour's end, unneeded otherwise.
    #[serde(default)]
    pub downloads_useful: usize,
    #[serde(default)]
    pub downloads_unneeded: usize,
    /// Sources tried for fetches, and those that didn't send the file, by
    /// how they ended.
    #[serde(default)]
    pub attempts: usize,
    #[serde(default)]
    pub attempts_failed: BTreeMap<String, usize>,
    /// Whole files sent, by why the node that fetched them wanted them
    /// (ADR 0047, part F).
    #[serde(default)]
    pub sends: Sends,
    /// Copies turnover let go, by what last counted as their use.
    #[serde(default)]
    pub let_go: ByUse,
    /// Copies let go, by what they made room for, and those whose wanted
    /// file came whole in the day (ADR 0047, amended 2026-12-11).
    #[serde(default)]
    pub let_go_for: LetGoFor,
    /// Files the owners opened (4.6 as amended).
    #[serde(default)]
    pub opens: Opens,
    /// The subscriber with the most failed asks.
    #[serde(default)]
    pub most_failed: Option<MostFailed>,
}

/// Whole files sent, by why the fetching node wanted them (ADR 0047, part
/// F). The sending node isn't told why: the harness joins each fetching
/// node's `Fetch` decision with its `Attempt` that completed.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Sends {
    /// A new post's file, one the owner opened, one the first fill found;
    /// and those fetched for another reason, or picked before the run's
    /// records began.
    pub new: usize,
    pub opened: usize,
    pub fill: usize,
    pub other: usize,
    /// Of all those, the ones Alice's node sent.
    pub by_author: usize,
}

/// What last counted as a copy's use, as turnover orders copies by it
/// (ADR 0047, part F): its owner opened it; it came to the node; it was
/// sent to a node whose owner opened it; it was sent to a node that fetched
/// it on its own (a new post's, the fill's). Unknown: nothing the harness
/// saw.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct ByUse {
    #[serde(default)]
    pub opened: usize,
    pub came: usize,
    pub sent_viewing: usize,
    pub sent_automatic: usize,
    pub unknown: usize,
}

/// One copy's last use, as the harness saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    Opened,
    Came,
    SentViewing,
    SentAutomatic,
}

impl ByUse {
    fn note(&mut self, last: Option<Use>) {
        match last {
            Some(Use::Opened) => self.opened += 1,
            Some(Use::Came) => self.came += 1,
            Some(Use::SentViewing) => self.sent_viewing += 1,
            Some(Use::SentAutomatic) => self.sent_automatic += 1,
            None => self.unknown += 1,
        }
    }

    fn total(&self) -> usize {
        self.opened + self.came + self.sent_viewing + self.sent_automatic + self.unknown
    }
}

/// Copies let go, by what they made room for (ADR 0047, amended
/// 2026-12-11): a checked record, as records come before copies; or a
/// wanted file, by why the node wanted it (other: a reason the harness
/// didn't see). `came`: copies let go for files that came to the node
/// that day, fetched or here already.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct LetGoFor {
    pub record: usize,
    pub new: usize,
    pub opened: usize,
    pub fill: usize,
    pub other: usize,
    pub came: usize,
}

/// What the harness follows of each node's fetches, to count sends by why
/// they were wanted and each copy's last use (ADR 0047, part F).
#[derive(Default)]
struct Uses {
    /// Why each node last picked each file.
    wanted: HashMap<(usize, BlobHash), FetchWhy>,
    /// Each node's copies' last use.
    last: HashMap<(usize, BlobHash), Use>,
    /// Copies each node let go for each wanted file that hasn't come to it
    /// yet.
    making_room: HashMap<(usize, BlobHash), usize>,
}

impl Uses {
    /// What each node holds at an hour's end, by file: a file copies were
    /// let go for has come once its node holds it, whichever way. One here
    /// already whole, a copy let go but not yet collected, is held again
    /// with no source asked, so no attempt says it came.
    fn held(&mut self, held: &[Bits], by_blob: &HashMap<BlobHash, usize>, day: &mut Decisions) {
        self.making_room.retain(|&(n, b), copies| {
            let came = held
                .get(n)
                .zip(by_blob.get(&b))
                .is_some_and(|(h, &f)| h.contains(f));
            if came {
                day.let_go_for.came += *copies;
            }
            !came
        });
    }

    /// `by`'s decision `d`, before it's tallied.
    fn note(
        &mut self,
        d: &CommunityDecision,
        by: usize,
        index: &HashMap<EndpointId, usize>,
        day: &mut Decisions,
    ) {
        match d {
            CommunityDecision::Fetch { blob, why, .. } => {
                self.wanted.insert((by, *blob), *why);
                if *why == FetchWhy::Opened {
                    day.opens.fetches += 1;
                }
            }
            CommunityDecision::Attempt {
                blob,
                peer,
                outcome,
                ..
            } if outcome == "Completed" => {
                let why = self.wanted.get(&(by, *blob)).copied();
                day.let_go_for.came += self.making_room.remove(&(by, *blob)).unwrap_or(0);
                let s = &mut day.sends;
                match why {
                    Some(FetchWhy::New) => s.new += 1,
                    Some(FetchWhy::Opened) => s.opened += 1,
                    Some(FetchWhy::Fill) => s.fill += 1,
                    _ => s.other += 1,
                }
                let server = index.get(peer).copied();
                if server == Some(ALICE) {
                    s.by_author += 1;
                }
                if let Some(server) = server {
                    let used = if why == Some(FetchWhy::Opened) {
                        Use::SentViewing
                    } else {
                        Use::SentAutomatic
                    };
                    self.last.insert((server, *blob), used);
                }
                // A copy fetched as its owner opened it was used for that.
                let used = if why == Some(FetchWhy::Opened) {
                    Use::Opened
                } else {
                    Use::Came
                };
                self.last.insert((by, *blob), used);
            }
            CommunityDecision::TurnedOver {
                blob,
                for_record,
                wanted,
                ..
            } => {
                day.let_go.note(self.last.remove(&(by, *blob)));
                let g = &mut day.let_go_for;
                match wanted {
                    _ if *for_record => g.record += 1,
                    Some(w) => {
                        match self.wanted.get(&(by, *w)) {
                            Some(FetchWhy::New) => g.new += 1,
                            Some(FetchWhy::Opened) => g.opened += 1,
                            Some(FetchWhy::Fill) => g.fill += 1,
                            _ => g.other += 1,
                        }
                        *self.making_room.entry((by, *w)).or_default() += 1;
                    }
                    None => g.other += 1,
                }
            }
            _ => {}
        }
    }
}

/// One day's busy refusals, by the node refusing (ADR 0047 §4.2, busy peers).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Refusers {
    /// Nodes that refused a stranger's connection or a community request
    /// as busy, and nodes whose places for strangers were all taken.
    pub nodes_refusing: usize,
    pub nodes_full: usize,
    /// Alice's connections refused and the times hers were all taken.
    pub alice_refused: u64,
    pub alice_full: u64,
    /// The nodes that refused the most connections: name, connections
    /// refused, requests refused, times full.
    pub most: Vec<(String, u64, u64, u64)>,
}

/// Nodes listed as the day's most refusing.
const MOST_REFUSERS: usize = 5;

/// One day's files picked to fetch, by what the picking node had
/// confirmed and by who actually held them, and how often a node picked
/// the same file again.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Picks {
    /// By the copies the picking node had confirmed elsewhere: 0, 1, 2.
    pub by_confirmed: [usize; 3],
    /// By the nodes other than the picker that held the file online at the
    /// last hour's end: 0, 1 to 2, 3 to 9, 10 to 49, 50 or more.
    pub by_holders: [usize; 5],
    /// Of those, picks of a file the same node had picked before that day.
    pub again_by_holders: [usize; 5],
    /// Picks of a file posted since the last hour's end, which no count of
    /// holders has yet: in neither of the above.
    #[serde(default)]
    pub posted_since: usize,
    /// Node and file pairs picked in the day, the most picks of one pair,
    /// and the pairs picked 10 times or more.
    pub pairs: usize,
    pub most: usize,
    pub pairs_10: usize,
    /// By the file's age at the pick (`estimates::age_bucket`).
    #[serde(default)]
    pub by_age: [usize; 5],
    /// By the copies confirmed (0, 1, 2), then by the holders online as
    /// `by_holders`.
    #[serde(default)]
    pub confirmed_by_holders: [[usize; 5]; 3],
}

/// The bucket of `Picks::by_holders` for `n` holders.
pub fn holders_bucket(n: usize) -> usize {
    match n {
        0 => 0,
        1..=2 => 1,
        3..=9 => 2,
        10..=49 => 3,
        _ => 4,
    }
}

/// Notes the pick of file `f`, `age` hours old, by node `by`, with
/// `copies` confirmed elsewhere, against the holders and those online at
/// the last hour's end.
#[allow(clippy::too_many_arguments)]
fn note_pick(
    picks: &mut Picks,
    pairs: &mut HashMap<(usize, usize), usize>,
    by: usize,
    f: usize,
    age: i64,
    copies: usize,
    holders: &[Bits],
    online: &Bits,
) {
    picks.by_confirmed[copies.min(2)] += 1;
    picks.by_age[estimates::age_bucket(age)] += 1;
    let n = pairs.entry((by, f)).or_default();
    *n += 1;
    let Some(h) = holders.get(f) else {
        picks.posted_since += 1;
        return;
    };
    let held = h.and(online).iter().filter(|&n| n != by).count();
    let bucket = holders_bucket(held);
    picks.by_holders[bucket] += 1;
    picks.confirmed_by_holders[copies.min(2)][bucket] += 1;
    if *n > 1 {
        picks.again_by_holders[bucket] += 1;
    }
}

/// Closes a day's `Picks` with its pairs.
fn close_picks(picks: &mut Picks, pairs: &mut HashMap<(usize, usize), usize>) {
    picks.pairs = pairs.len();
    picks.most = pairs.values().copied().max().unwrap_or(0);
    picks.pairs_10 = pairs.values().filter(|&&n| n >= 10).count();
    pairs.clear();
}

/// One day's end: what each node sent that day, and the process.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Day {
    pub day: i64,
    pub sent: Vec<CommunityTraffic>,
    pub decisions: Decisions,
    pub peak_memory: u64,
    pub memory: u64,
    pub nodes: usize,
    /// Homes measured on disk: their mean bytes.
    pub disk_mean: u64,
    pub relayed_bytes: u64,
    pub net_bytes: u64,
    /// The sampled homes' database: mean rows in each community table,
    /// and the mean file size.
    #[serde(default)]
    pub db_rows: BTreeMap<String, u64>,
    #[serde(default)]
    pub db_bytes: u64,
    /// Whole files subscribers fetched, Alice's apart, with what else the
    /// fetchers could have asked.
    #[serde(default)]
    pub served: ServedSeen,
    /// Who reaches whom at the day's end (run E).
    #[serde(default)]
    pub graph: Graph,
    /// The network since the run began, at the day's end: packets, bytes,
    /// and those sent to a node away.
    #[serde(default)]
    pub net: NetSeen,
}

/// The network's counts at one moment, as `Day::net` keeps them.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct NetSeen {
    pub packets: u64,
    pub bytes: u64,
    pub to_away: u64,
    pub to_away_bytes: u64,
}

/// Files the owners opened in a day (4.6 as amended).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Opens {
    /// Opened: of files posted in the last 2 days, and older.
    pub recent: usize,
    pub older: usize,
    /// Not opened: the owner's node was away, or no file was old enough.
    pub away: usize,
    pub none: usize,
    /// Fetches the nodes picked as their owners opened the file.
    pub fetches: usize,
}

/// The subscriber that made the most failed asks in a day, and how they
/// ended, by why the file was wanted (part F).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MostFailed {
    pub node: usize,
    pub new: AskOutcomes,
    pub opened: AskOutcomes,
    pub fill: AskOutcomes,
}

/// A file posted: Alice's, or in part 8 another author's.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct File {
    pub blob: BlobHash,
    pub posted_hour: i64,
    /// Its author's node: Alice's (0) in every run before part 8.
    #[serde(default)]
    pub author: usize,
    /// When it was posted, in test-clock ms (0 in runs before part 8).
    #[serde(default)]
    pub posted_ms: i64,
    /// Posted in some of part 8's runs only, so owners don't open it.
    #[serde(default)]
    pub case_only: bool,
    /// Its post's record: none in runs before it was kept.
    #[serde(default)]
    pub record: Option<ObjectId>,
}

/// Everything a run saves, to be analyzed again.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Saved {
    pub seed: u64,
    pub subscribers: usize,
    pub days: i64,
    pub trial_hours: Option<i64>,
    pub files: Vec<File>,
    pub newcomers: BTreeMap<usize, Newcomer>,
    pub days_seen: Vec<Day>,
    pub wall_secs: u64,
    /// The test clock at hour 0, in Unix milliseconds; 0 in runs before
    /// it was kept.
    #[serde(default)]
    pub hour0_ms: i64,
    /// Whole files each subscriber served the sampling nodes: not work for
    /// another subscriber.
    #[serde(default)]
    pub probe_served: BTreeMap<usize, u64>,
    /// Potential peers excluded, each as the harness saw it then.
    #[serde(default)]
    pub exclusions: Vec<ExclusionSeen>,
    /// The run's settings for the diagnostic.
    #[serde(default)]
    pub wait_ms: u64,
    #[serde(default)]
    pub decision_record: bool,
    /// Introductions by UTC day and introducer, and the receivers that took
    /// their 8 in a UTC day, and when.
    #[serde(default)]
    pub intro_days: Vec<IntroDay>,
    #[serde(default)]
    pub saturated: Vec<Saturated>,
    /// ADR 0051's variant ("a" to "de"; empty in runs before it), and the
    /// day joining ended by.
    #[serde(default)]
    pub scarcity: String,
    #[serde(default = "three")]
    pub join_days: i64,
    /// Files a node's plan may hold room for at once (1 in runs before the
    /// setting).
    #[serde(default = "one")]
    pub room_files: usize,
    /// Most whole copies of one file a node sends an hour, 0 for no limit
    /// (none in runs before the setting).
    #[serde(default)]
    pub file_copies: usize,
    /// The late files, step by step (`late`).
    #[serde(default)]
    pub late: Late,
    /// Whether the nodes counted copies, as every run did before ADR 0047's
    /// amendment of 2026-12-10.
    #[serde(default = "yes")]
    pub counting: bool,
    /// Whether subscribers sent hosting notifications (part E): none did
    /// before it was built.
    #[serde(default)]
    pub notifications: bool,
    /// The subscribers' copies held at the run's end, by what last counted
    /// as their use (part F).
    #[serde(default)]
    pub kept_at_end: ByUse,
    /// For each file, whether its author's node still had it whole at the
    /// run's end. An author's copy of its own post is never among an hour's
    /// `holders`, which are the subscribers' copies; empty in runs before
    /// it was kept.
    #[serde(default)]
    pub author_holds_at_end: Vec<bool>,
    /// Whether owners opened files (4.6 as amended): none did before.
    #[serde(default)]
    pub opens: bool,
    /// Part 8's case and what it saw (`fails`).
    #[serde(default)]
    pub fails: Option<Seen>,
    /// Part 8's authors' and Tom's community budget, in MB: 0 in runs
    /// before it was kept, which gave them Alice's 1,024 MB; a
    /// subscriber's since the owner's own post takes room first (ADR 0047,
    /// amended 2026-12-11).
    #[serde(default)]
    pub author_quota_mb: u64,
    /// The file's own wait, the source waits and the stalled part: none in
    /// runs before they were built.
    #[serde(default)]
    pub waits: Option<Waits>,
    /// Copies let go for wanted files that hadn't come by the run's end.
    #[serde(default)]
    pub let_go_waiting: usize,
    /// Holders announce and its variants: none in runs before them.
    #[serde(default = "Spread::before")]
    pub spread: Spread,
    /// The files' size and every node's upload (part 6): 256 KiB and no
    /// cap in runs before it.
    #[serde(default)]
    pub media: Media,
    /// For each file, by its index, the whole copies its author's node
    /// sent subscribers in each half hour since it was posted, for
    /// `SPREAD_HALF_HOURS` (ADR 0047, amended 2026-12-13): none in runs
    /// before it was kept.
    #[serde(default)]
    pub author_copies: BTreeMap<usize, Vec<u32>>,
    /// For each new post and subscriber, the minutes from the post to the
    /// node's first fetch attempt at a known source other than the post's
    /// author's node, within `FIRST_KNOWN_HOURS`, and that source's tier
    /// (ADR 0047, amended 2026-12-13): none in runs before it was kept.
    #[serde(default)]
    pub first_known: Vec<(u32, String)>,
    /// Each post over its life, by its index (the second amendment of
    /// 2026-12-13, what's measured): none in runs before it was kept.
    #[serde(default)]
    pub post_life: BTreeMap<usize, PostLife>,
    /// Stage 5's work, vouchers and membership (ADR 0048): none in runs
    /// before they were kept.
    #[serde(default)]
    pub stage5: Option<Stage5>,
    /// The founding members, Alice included: 1 in runs before the setting,
    /// and in part 8's, whose other members are its authors and Tom.
    #[serde(default = "one")]
    pub founding_members: usize,
    /// Part 3's world's case and what it saw (`founders`).
    #[serde(default)]
    pub founders: Option<founders::Seen>,
}

/// Stage 5 as the nodes had it (ADR 0048), read from their tables, which
/// reading changes nothing. By node index, at the run's end:
/// - entry `d` of `credited[n]` is how many other nodes credit `n` with
///   work on `d` UTC days (§5.1), and of `member_credited[n]`, how many of
///   those whose own node derives them a recognized member, the issuers a
///   voucher can come from (§5.2);
/// - `vouchers[n]`, the issuers of `n`'s vouchers Alice's node found valid;
/// - `members_seen[n]`, how many other nodes derive `n` a recognized
///   member, a Reader or above.
///
/// And each hour, from `MEMBERSHIP_SAMPLE` nodes or so, Alice's among
/// them: the subscribers besides the founding members most of them derive
/// recognized members, the hour each first was, and the vouchers valid at
/// Alice's node.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stage5 {
    pub credited: Vec<Vec<u32>>,
    pub member_credited: Vec<Vec<u32>>,
    pub vouchers: Vec<u32>,
    pub members_seen: Vec<u32>,
    pub members_by_hour: Vec<u32>,
    pub vouchers_by_hour: Vec<u32>,
    pub member_from_hour: BTreeMap<usize, i64>,
}

/// About how many nodes' standing is read each hour for membership's
/// growth.
const MEMBERSHIP_SAMPLE: usize = 20;

/// The stages of a post's life its copies are counted in: the first half
/// hour, to 3 hours, to a day, and after.
const LIFE_STAGES: usize = 4;

/// The stage of a post's life a copy `age_ms` after it came in.
fn life_stage(age_ms: i64) -> usize {
    if age_ms < HOUR_MS / 2 {
        0
    } else if age_ms < 3 * HOUR_MS {
        1
    } else if age_ms < 24 * HOUR_MS {
        2
    } else {
        3
    }
}

/// Checked holders at the author's node, as counted: fewer than 3, then
/// fewer than 16 (the author's help's `FIRST_CHECKED` and the 16 it may
/// name a file a day), then 16 or more.
fn checked_class(checked: usize) -> usize {
    match checked {
        0..3 => 0,
        3..16 => 1,
        _ => 2,
    }
}

/// One post over its life (ADR 0047, the second amendment of 2026-12-13,
/// what's measured), as the harness saw it. Copies are whole copies to
/// the run's nodes, the sampling nodes' apart, counted at the end of the
/// round they came in.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PostLife {
    /// Its author's node's copies, and every node's, by stage of its life
    /// (`life_stage`).
    pub author: [u32; LIFE_STAGES],
    pub all: [u32; LIFE_STAGES],
    /// Of its author's node's, those to fetches that knew another holder.
    pub author_known_other: u32,
    /// Its author's node's copies, and every node's, by the checked holders
    /// the author's node had then (`checked_class`).
    pub author_by_checked: [u32; 3],
    pub all_by_checked: [u32; 3],
    /// Minutes from the post until its author's node had checked 3 holders'
    /// copies, and 16, if it did.
    pub checked_3_min: Option<u32>,
    pub checked_16_min: Option<u32>,
    /// Minutes from the post to the first round's end at which half, and
    /// 95%, of the subscribers online that had joined before it held it
    /// (its author apart), if one did: part 8's worlds only.
    pub half_min: Option<u32>,
    pub most_min: Option<u32>,
    /// Whether any subscriber online at a round's end had joined before it:
    /// a post none had is left out of its times.
    pub had_subscribers: bool,
}

/// Minutes from `from_ms` to `to_ms`.
fn minutes_between(from_ms: i64, to_ms: i64) -> u32 {
    u32::try_from((to_ms - from_ms).max(0) / (HOUR_MS / 60)).unwrap_or(u32::MAX)
}

/// How long after a post a first known source counts.
const FIRST_KNOWN_HOURS: i64 = 24;

/// Half hours of an author's copies kept for each file: 6 hours.
const SPREAD_HALF_HOURS: usize = 12;

fn yes() -> bool {
    true
}

fn three() -> i64 {
    3
}

fn one() -> usize {
    1
}

pub async fn run(s: &Settings) -> Result<String> {
    anyhow::ensure!(
        s.fails.is_none() || s.founders.is_none(),
        "part 8's world and part 3's are apart"
    );
    let started = Instant::now();
    osp_proto::clock::reset();
    if let Some(ms) = s.clock_start {
        osp_proto::clock::start_at(ms);
    }
    osp_node::community::set_network_wait(s.wait);
    let net = SimNet::new(s.seed);
    let mut rng = Rng::new(s.seed);
    let settings = SimSettings {
        community_disk_floor: 0,
        record_community_decisions: s.decision_record || s.trace,
        record_passed: s.trace,
        own_community_rounds: false,
        scarcity: s.scarcity,
        community_counting: s.counts(),
        community_room_files: s.room_files,
        community_file_copies_an_hour: s.file_copies,
        community_hosting_notes: s.notifications,
        ..s.spread.apply(s.waits.apply(SimSettings::default()))
    };
    let homes = s.dir.join("homes");
    let (quota_mb, upload) = (s.media.quota_mb(), s.media.upload_mbps);
    // Each subscriber's settings and budget: in part 3's world, its case's.
    let node_settings = |n: usize| match s.founders {
        Some(case) => founders::settings(case, n, &settings),
        None => settings.clone(),
    };
    let node_quota = |n: usize| match s.founders {
        Some(case) => founders::quota_mb(case, n, quota_mb, s.media.alice_quota_mb()),
        None => quota_mb,
    };
    let mut world = s.founders.map(|case| founders::World::new(case, s.seed));
    let mut peers: Vec<Peer> = vec![
        Peer::start_with(
            &homes,
            &net,
            &name(ALICE),
            s.media.alice_quota_mb(),
            upload,
            settings.clone(),
        )
        .await?,
    ];
    // Part 8's authors and Tom start first, to be members, so their owners
    // can post; each subscribes when its turn to join comes.
    let mut ready: BTreeMap<usize, Peer> = BTreeMap::new();
    // Part 3's founders and authors the same.
    let first_members = if s.fails.is_some() {
        fails::TOM
    } else if s.founders.is_some() {
        founders::MEMBERS
    } else {
        s.founding_members.saturating_sub(1)
    };
    for n in 1..=first_members {
        let peer = Peer::start_with(
            &homes,
            &net,
            &name(n),
            node_quota(n),
            upload,
            node_settings(n),
        )
        .await?;
        ready.insert(n, peer);
    }
    let members: Vec<_> = ready.values().map(|p| p.node.identity()).collect();
    let gardeners = found_with(&peers[ALICE].node, "Gardeners", &members).await?;
    let community = gardeners.id;
    let scratch = s.dir.join("files");
    std::fs::create_dir_all(&scratch)?;
    let mut saved = Saved {
        seed: s.seed,
        subscribers: s.subscribers,
        days: s.days,
        trial_hours: s.trial_hours,
        wait_ms: s.wait.as_millis() as u64,
        decision_record: s.decision_record,
        scarcity: s.scarcity.to_string(),
        join_days: s.join_days,
        room_files: s.room_files,
        file_copies: s.file_copies,
        counting: s.counts(),
        notifications: s.notifications && !s.counts(),
        opens: s.opens(),
        fails: s.fails.map(Seen::new),
        author_quota_mb: if s.fails.is_some() || s.founders.is_some() {
            quota_mb
        } else {
            0
        },
        waits: Some(s.waits),
        spread: s.spread,
        media: s.media,
        founding_members: if s.fails.is_some() {
            1
        } else if s.founders.is_some() {
            founders::MEMBERS + 1
        } else {
            s.founding_members.max(1)
        },
        ..Saved::default()
    };
    let mut by_blob: HashMap<BlobHash, usize> = HashMap::new();
    let mut index: HashMap<EndpointId, usize> = HashMap::new();
    index.insert(peers[ALICE].media, ALICE);
    // Part 3's world: Alice's catalogue, before anyone joins.
    let before_run = match (s.trial_hours, s.founders) {
        (Some(_), _) => TRIAL_FILES as usize,
        (None, Some(_)) => founders::CATALOGUE,
        (None, None) => 0,
    };
    {
        for _ in 0..before_run {
            let post = Post::alice(saved.files.len());
            post_one(
                &peers[ALICE],
                &community,
                &scratch,
                s.seed,
                -1,
                post,
                &mut saved,
                &mut by_blob,
            )
            .await?;
        }
    }
    let t0 = osp_proto::clock::now_ms();
    saved.hour0_ms = t0;
    let total_hours = s.trial_hours.unwrap_or(s.days * 24);

    let mut hours_out = std::io::BufWriter::new(std::fs::File::create(s.dir.join("hours.jsonl"))?);
    let mut trace_out = match s.trace {
        true => Some(std::io::BufWriter::new(std::fs::File::create(
            s.dir.join("decisions.jsonl"),
        )?)),
        false => None,
    };
    let mut held: Vec<Bits> = Vec::new();
    let mut away_until: BTreeMap<usize, i64> = BTreeMap::new();
    let mut traffic_day_start: Vec<CommunityTraffic> = vec![CommunityTraffic::default()];
    let mut traffic_hour_start: Vec<CommunityTraffic> = vec![CommunityTraffic::default()];
    let mut decisions = Decisions::default();
    let mut pair_picks: HashMap<(usize, usize), usize> = HashMap::new();
    let mut last_holders: Vec<Bits> = Vec::new();
    let mut last_online = Bits::default();
    let mut last_hours: Vec<f64> = Vec::new();
    let mut sample_rng = Rng::new(s.seed ^ SAMPLE_SEED);
    let mut diag_hour_start: Vec<CommunityDiag> = Vec::new();
    let mut diag_day_start: Vec<CommunityDiag> = Vec::new();
    let mut profiles = Vec::new();
    let mut served = ServedSeen::default();
    let mut intros = Intros::default();
    // Each node's reachable peers at the last hour's end, by number.
    let mut last_reachable: Vec<Vec<usize>> = Vec::new();
    let mut follow = Follow::new(s.scarcity != Scarcity::A);
    let mut first_known_seen: HashSet<(usize, usize)> = HashSet::new();
    // Each file's holders whose copies its author's node checked and
    // passed, as its decisions tell (`PostLife`).
    let mut checked: HashMap<usize, HashSet<EndpointId>> = HashMap::new();
    let mut uses = Uses::default();
    let mut open_rng = Rng::new(s.seed ^ OPEN_SEED);
    // The day's opens, by the round of the day they're due in: who opens,
    // the draw that picks the file, and whether it's a recent one.
    let mut opens_due: BTreeMap<i64, Vec<(usize, u64, bool)>> = BTreeMap::new();
    let author_hours = if s.fails.is_some() {
        fails::author_hours(s.seed, total_hours / 24 + 1)
    } else if s.founders.is_some() {
        founders::author_hours(s.seed, total_hours / 24 + 1)
    } else {
        BTreeMap::new()
    };
    let probe = founders::Probe {
        homes: &homes,
        net: &net,
        settings: &settings,
        wait: s.media.try_wait(),
        size: s.media.file_bytes as u64,
    };

    for hour in 0..total_hours {
        let (day, hh) = (hour / 24, hour % 24);
        if s.perf_hours.contains(&hour)
            && let Some(child) = diagnostic::start_perf(&s.dir, hour)
        {
            profiles.push((hour, child));
        }
        let hour_began = Instant::now();
        let cpu_began = cpu_secs();
        clock_to(t0 + hour * HOUR_MS);
        // Who comes back.
        for (&n, &until) in away_until.clone().iter() {
            if until <= hour {
                peers[n].set_online(true);
                away_until.remove(&n);
            }
        }
        // Part 3's world: who goes away, the founders' leaving, and the
        // case's events.
        if let Some(w) = world.as_mut() {
            let shared = w
                .hour_start(
                    hour,
                    &mut peers,
                    &mut away_until,
                    quota_mb << 20,
                    &community,
                    &saved.files,
                    &held,
                    &last_reachable,
                    &probe,
                )
                .await?;
            // Part 7: one file in both communities.
            if let Some(shared) = shared
                && let Some(birders) = shared.birders
            {
                let post = Post::part8(shared.author, hour, 7, false);
                post_one(
                    &peers[shared.author],
                    &community,
                    &scratch,
                    s.seed,
                    hour,
                    post,
                    &mut saved,
                    &mut by_blob,
                )
                .await?;
                follow.posted(saved.files.len() - 1, hour, peers.len());
                let f = saved.files.len() - 1;
                w.post_shared(
                    &peers,
                    &saved.files[f],
                    f,
                    s.media.file_bytes as u64,
                    birders,
                )?;
            }
        }
        // The day's opens, drawn for every subscriber, joined or not, so the
        // draws don't depend on what happens in the run.
        if hh == 0 && s.opens() {
            opens_due.clear();
            for n in 1..=s.subscribers {
                for k in 0..OPENS_RECENT + OPENS_OLDER {
                    let round = open_rng.below((24 * ROUNDS_AN_HOUR) as usize) as i64;
                    let pick = open_rng.next_u64();
                    opens_due
                        .entry(round)
                        .or_default()
                        .push((n, pick, k < OPENS_RECENT));
                }
            }
        }
        // Alice's file for the hour. In part 8 the files of her time away
        // and quiet are posted in some runs only, and in the outage not.
        let quiet = s.fails.is_some() && fails::alice_quiet(hour);
        if hh < DAILY_FILES
            && !(quiet && s.fails.is_some_and(Case::alice_away))
            && world.as_ref().is_none_or(|w| w.alice_posts(hour))
        {
            let post = match s.fails {
                Some(_) => Post::part8(ALICE, hour, 0, quiet),
                None => Post::alice(saved.files.len()),
            };
            post_one(
                &peers[ALICE],
                &community,
                &scratch,
                s.seed,
                hour,
                post,
                &mut saved,
                &mut by_blob,
            )
            .await?;
            follow.posted(saved.files.len() - 1, hour, peers.len());
        }
        // Part 3's world: its authors' files.
        if s.founders.is_some() {
            for n in author_hours.get(&hour).cloned().unwrap_or_default() {
                if n >= peers.len() || !peers[n].online() {
                    continue;
                }
                let post = Post::part8(n, hour, 0, false);
                post_one(
                    &peers[n],
                    &community,
                    &scratch,
                    s.seed,
                    hour,
                    post,
                    &mut saved,
                    &mut by_blob,
                )
                .await?;
                follow.posted(saved.files.len() - 1, hour, peers.len());
            }
        }
        // Part 8: the other authors' files, Tom's first, and the event.
        if let Some(case) = s.fails {
            let mut due: Vec<usize> = author_hours.get(&hour).cloned().unwrap_or_default();
            if hour == fails::TOM_FIRST_HOUR {
                due.push(fails::TOM);
            }
            for n in due {
                if n >= peers.len() || !peers[n].online() {
                    continue;
                }
                let post = Post::part8(n, hour, 0, false);
                post_one(
                    &peers[n],
                    &community,
                    &scratch,
                    s.seed,
                    hour,
                    post,
                    &mut saved,
                    &mut by_blob,
                )
                .await?;
                follow.posted(saved.files.len() - 1, hour, peers.len());
            }
            if hour == fails::EVENT_HOUR && case != Case::AsIs {
                let (n, count) = match case {
                    Case::Troll => (fails::TOM, fails::TROLL_FILES),
                    _ => (ALICE, fails::OUTAGE_FILES),
                };
                let online: Vec<usize> = (1..peers.len()).filter(|&m| peers[m].online()).collect();
                // After seeding nobody is handed the posts: Alice's node
                // stays online and the records go out as any.
                let takers = match case {
                    Case::Seeding => Vec::new(),
                    _ => fails::takers(s.seed, &online),
                };
                let mut posted = Vec::new();
                for k in 0..count {
                    let post = Post::part8(n, hour, 1 + k, true);
                    let id = post_one(
                        &peers[n],
                        &community,
                        &scratch,
                        s.seed,
                        hour,
                        post,
                        &mut saved,
                        &mut by_blob,
                    )
                    .await?;
                    follow.posted(saved.files.len() - 1, hour, peers.len());
                    posted.push((saved.files.len() - 1, id));
                }
                // The posts get out, as received from the author's node;
                // then the cable goes, before any round could fetch a file.
                for (_, id) in &posted {
                    let record = peers[n]
                        .node
                        .community_record(id)?
                        .context("the event's post wasn't stored")?;
                    for &t in &takers {
                        match peers[t]
                            .node
                            .receive_community(&record, Some(peers[n].media))?
                        {
                            Received::Stored { .. } => {}
                            other => warn!("{} didn't take a post: {other:?}", name(t)),
                        }
                    }
                }
                if case.alice_leaves_round() == 0 {
                    peers[n].set_online(false);
                }
                if case == Case::Outage {
                    away_until.insert(ALICE, fails::back_hour());
                }
                info!(%case, author = name(n), files = count, ?takers, "the event");
                if let Some(seen) = saved.fails.as_mut() {
                    seen.event_files = posted.iter().map(|(f, _)| *f).collect();
                    seen.takers = takers;
                }
            }
        }

        let mut rounds = 0;
        for r in 0..ROUNDS_AN_HOUR {
            // Newcomers join at the round's start, each through a contact:
            // the first wave through Alice, the rest through a subscriber
            // online that joined in an earlier round, so it has had a round
            // to fetch the records.
            clock_to(t0 + hour * HOUR_MS + r * ROUND_MS);
            let now = osp_proto::clock::now_ms();
            // After seeding, Alice's node goes once her minutes are up.
            if hour == fails::EVENT_HOUR
                && let Some(case) = s.fails
                && case.alice_leaves_round() > 0
                && r == case.alice_leaves_round()
            {
                peers[ALICE].set_online(false);
                away_until.insert(ALICE, fails::back_hour());
                info!(round = r, "Alice goes away after seeding");
            }
            let earlier: Vec<usize> = saved
                .newcomers
                .iter()
                .filter(|(n, c)| c.joined_ms < now && peers[**n].online())
                .map(|(&n, _)| n)
                .collect();
            let first_wave = s.by_day(0);
            let mut joined = 0;
            while peers.len() < s.joined_at(hour, r) + 1 {
                let n = peers.len();
                // Part 3's late subscribers join through one that isn't a
                // founder.
                let from: Vec<usize> = earlier
                    .iter()
                    .copied()
                    .filter(|&m| s.founders.is_none() || founders::World::contact_ok(n, m))
                    .collect();
                let contact = if n <= first_wave || from.is_empty() {
                    ALICE
                } else {
                    from[rng.below(from.len())]
                };
                let peer = match ready.remove(&n) {
                    Some(peer) => peer,
                    None => Peer::start_with(
                        &homes,
                        &net,
                        &name(n),
                        node_quota(n),
                        upload,
                        node_settings(n),
                    )
                    .await
                    .with_context(|| format!("starting {}", name(n)))?,
                };
                index.insert(peer.media, n);
                if let Err(e) = peer
                    .node
                    .subscribe_community(&community, Some(peers[contact].media))
                    .await
                {
                    warn!("{} didn't subscribe: {e:#}", name(n));
                }
                peers.push(peer);
                saved.newcomers.insert(
                    n,
                    Newcomer {
                        joined_hour: hour,
                        joined_ms: now,
                        contact,
                        ..Newcomer::default()
                    },
                );
                joined += 1;
            }
            if joined > 0 {
                debug!(
                    hour,
                    round = r,
                    joined,
                    subscribers = peers.len() - 1,
                    "newcomers"
                );
            }
            // Owners open files, before the round.
            for (n, pick, recent) in opens_due
                .remove(&(hh * ROUNDS_AN_HOUR + r))
                .unwrap_or_default()
            {
                if n >= peers.len() {
                    continue;
                }
                let o = &mut decisions.opens;
                if !peers[n].online() {
                    o.away += 1;
                    continue;
                }
                let from: Vec<usize> = (0..saved.files.len())
                    .filter(|&f| {
                        let posted = saved.files[f].posted_hour;
                        posted <= hour
                            && (posted > hour - RECENT_HOURS) == recent
                            && !saved.files[f].case_only
                    })
                    .collect();
                if from.is_empty() {
                    o.none += 1;
                    continue;
                }
                let f = from[(pick % from.len() as u64) as usize];
                let blob = saved.files[f].blob;
                if let Some(w) = world.as_mut() {
                    w.opened(n, f, now);
                }
                if recent {
                    o.recent += 1;
                } else {
                    o.older += 1;
                }
                if let Err(e) = peers[n].node.open_community_file(&community, &blob) {
                    warn!("{} didn't open a file: {e:#}", name(n));
                }
                uses.last.insert((n, blob), Use::Opened);
            }
            clock_to(t0 + hour * HOUR_MS + (r + 1) * ROUND_MS);
            let tasks: Vec<_> = peers
                .iter()
                .filter(|p| p.online())
                .map(|p| {
                    let node = p.node.clone();
                    let who = p.name.clone();
                    tokio::spawn(async move {
                        let began = Instant::now();
                        let done = node.pull_communities().await;
                        (who, done, began.elapsed())
                    })
                })
                .collect();
            rounds += tasks.len();
            for t in tasks {
                let (who, done, took) = t.await?;
                if let Err(e) = done {
                    debug!("{who}'s round: {e:#}");
                }
                if took > Duration::from_secs(10) {
                    warn!(hour, round = r, "{who}'s round took {took:?}");
                }
            }
            for (by, p) in peers.iter().enumerate() {
                for d in p.node.take_community_decisions() {
                    // A holder's copy checked by the file's author's node.
                    if let CommunityDecision::AnnouncerChecked {
                        blob,
                        announcer,
                        passed: Some(passed),
                        at_ms,
                        ..
                    } = &d
                        && let Some(&f) = by_blob.get(blob)
                        && by == saved.files[f].author
                    {
                        let set = checked.entry(f).or_default();
                        if *passed {
                            set.insert(*announcer);
                        } else {
                            set.remove(announcer);
                        }
                        let n = set.len();
                        let posted = saved.files[f].posted_ms;
                        let life = saved.post_life.entry(f).or_default();
                        if n >= 3 {
                            life.checked_3_min
                                .get_or_insert(minutes_between(posted, *at_ms));
                        }
                        if n >= 16 {
                            life.checked_16_min
                                .get_or_insert(minutes_between(posted, *at_ms));
                        }
                    }
                    if let CommunityDecision::Fetch { blob, copies, .. } = &d
                        && let Some(&f) = by_blob.get(blob)
                    {
                        note_pick(
                            &mut decisions.picks_seen,
                            &mut pair_picks,
                            by,
                            f,
                            hour - saved.files[f].posted_hour,
                            *copies,
                            &last_holders,
                            &last_online,
                        );
                    }
                    // A new post's first known source at this node: one
                    // ranked before the explored peers, not its author's.
                    if let CommunityDecision::Attempt {
                        blob, tier, at_ms, ..
                    } = &d
                        && !matches!(tier, SourceTier::Explored | SourceTier::Author)
                        && let Some(&f) = by_blob.get(blob)
                        && by != saved.files[f].author
                        && at_ms - saved.files[f].posted_ms < FIRST_KNOWN_HOURS * HOUR_MS
                        && first_known_seen.insert((by, f))
                    {
                        let minutes = (at_ms - saved.files[f].posted_ms).max(0) / (HOUR_MS / 60);
                        saved.first_known.push((
                            u32::try_from(minutes).unwrap_or(u32::MAX),
                            format!("{tier:?}"),
                        ));
                    }
                    follow.decision(by, hour, &d, &by_blob, &saved.files, || {
                        p.node.community_lacked(&community)
                    })?;
                    uses.note(&d, by, &index, &mut decisions);
                    if let Some(seen) = saved.fails.as_mut() {
                        seen.decision(by, &d, &by_blob, t0);
                    }
                    if let Some(w) = world.as_mut() {
                        w.decision(by, &d, &index, &by_blob, &saved.files);
                    }
                    if let Some(out) = trace_out.as_mut()
                        && let Some(l) = fails::traced(by, &d, t0, &by_blob, &index, &saved.files)
                    {
                        serde_json::to_writer(&mut *out, &l)?;
                        out.write_all(b"\n")?;
                    }
                    tally(&mut decisions, d, &index, &peers);
                }
                for (from, taken) in p.node.take_community_introductions() {
                    let newcomer = index
                        .get(&from)
                        .and_then(|m| saved.newcomers.get_mut(m))
                        .filter(|c| hour - c.joined_hour < 24);
                    let introducer = match &newcomer {
                        Some(c) if c.peers_at_hour.is_some() => Introducer::Had,
                        Some(_) => Introducer::Short,
                        None => Introducer::Settled,
                    };
                    if let Some(c) = newcomer {
                        c.introductions_sent = c.introductions_sent.plus(&taken);
                        let to = c.introduced_to.entry(by).or_default();
                        *to = to.plus(&taken);
                    }
                    intros.note(by, introducer, &taken, now, t0);
                }
                for s in p.node.take_community_served() {
                    let (Some(&n), Some(&f)) = (index.get(&s.server), by_blob.get(&s.blob)) else {
                        continue;
                    };
                    // Its author's copies, by half hour since posting.
                    let file = &saved.files[f];
                    let age_ms = osp_proto::clock::now_ms() - file.posted_ms;
                    {
                        let by_author = n == file.author;
                        let class = checked_class(checked.get(&f).map_or(0, HashSet::len));
                        let stage = life_stage(age_ms);
                        let life = saved.post_life.entry(f).or_default();
                        life.all[stage] += 1;
                        life.all_by_checked[class] += 1;
                        if by_author {
                            life.author[stage] += 1;
                            life.author_by_checked[class] += 1;
                            life.author_known_other += u32::from(s.known_others > 0);
                        }
                    }
                    let file = &saved.files[f];
                    let half = age_ms / (HOUR_MS / 2);
                    if n == file.author
                        && let Ok(half) = usize::try_from(half)
                        && half < SPREAD_HALF_HOURS
                    {
                        saved
                            .author_copies
                            .entry(f)
                            .or_insert_with(|| vec![0; SPREAD_HALF_HOURS])[half] += 1;
                    }
                    let theirs = last_reachable.get(by).map_or(&[][..], Vec::as_slice);
                    let other_holders = last_holders.get(f).map_or(0, |h| {
                        theirs
                            .iter()
                            .filter(|&&m| m != n && h.contains(m) && last_online.contains(m))
                            .count()
                    });
                    let newcomer = saved
                        .newcomers
                        .get(&by)
                        .is_some_and(|c| hour - c.joined_hour < 24);
                    served.note(n == ALICE, &s, theirs.len(), other_holders, newcomer);
                    let elsewhere = last_holders.get(f).map_or(0, |h| {
                        h.and(&last_online).iter().filter(|&m| m != by).count()
                    });
                    if elsewhere < TARGET {
                        decisions.downloads_useful += 1;
                    } else {
                        decisions.downloads_unneeded += 1;
                    }
                }
                for e in p.node.take_community_exclusions() {
                    let peer = index.get(&e.peer).copied();
                    if let Some(w) = world.as_mut() {
                        w.excluded(peer);
                    }
                    saved.exclusions.push(ExclusionSeen {
                        hour,
                        by,
                        peer,
                        online: peer.is_some_and(|m| peers[m].online()),
                        failures: e.failures,
                    });
                }
            }
            // Part 3's world: who tried only founders, and the leaver back.
            if let Some(w) = world.as_mut() {
                w.round_end(hour, &peers, &last_reachable, &saved.files, &community)?;
            }
            // Part 8 and part 3's world: which of the authors' files each
            // subscriber online holds at the round's end.
            if saved.fails.is_some() || s.founders.is_some() {
                let mut held_now: HashMap<usize, HashSet<usize>> = HashMap::new();
                for (n, p) in peers.iter().enumerate().skip(1) {
                    if p.online() && !founders::left_out_of_reach(s.founders, n) {
                        let files = p.node.community_held(&community)?;
                        let files = files.iter().filter_map(|b| by_blob.get(b).copied());
                        held_now.insert(n, files.collect());
                    }
                }
                let newcomers = &saved.newcomers;
                if let Some(seen) = saved.fails.as_mut() {
                    seen.round_end(now + ROUND_MS, &held_now, &saved.files, |n| {
                        newcomers.get(&n).map(|c| c.joined_ms)
                    });
                }
                // Each post's time to half, and to 95%, of the subscribers.
                let end = now + ROUND_MS;
                for (f, file) in saved.files.iter().enumerate() {
                    if file.posted_ms > end {
                        continue;
                    }
                    let life = saved.post_life.entry(f).or_default();
                    if life.most_min.is_some() {
                        continue;
                    }
                    let (mut eligible, mut holding) = (0usize, 0usize);
                    for (&n, has) in &held_now {
                        if n == file.author
                            || newcomers
                                .get(&n)
                                .is_none_or(|c| c.joined_ms >= file.posted_ms)
                        {
                            continue;
                        }
                        eligible += 1;
                        holding += usize::from(has.contains(&f));
                    }
                    if eligible == 0 {
                        continue;
                    }
                    life.had_subscribers = true;
                    let share = holding as f64 / eligible as f64;
                    if share >= 0.5 {
                        life.half_min
                            .get_or_insert(minutes_between(file.posted_ms, end));
                    }
                    if share >= 0.95 {
                        life.most_min = Some(minutes_between(file.posted_ms, end));
                    }
                }
            }
        }

        // The end of the hour.
        held.resize(peers.len(), Bits::default());
        let mut online = Bits::default();
        for (n, p) in peers.iter().enumerate() {
            if p.online() {
                online.insert(n);
                held[n] = p
                    .node
                    .community_held(&community)?
                    .iter()
                    .filter_map(|b| by_blob.get(b).copied())
                    .collect();
            }
        }
        let holders: Vec<Bits> = (0..saved.files.len())
            .map(|f| (0..peers.len()).filter(|&n| held[n].contains(f)).collect())
            .collect();
        last_holders.clone_from(&holders);
        last_online.clone_from(&online);
        uses.held(&held, &by_blob, &mut decisions);
        // The late files: what each subscriber online knows of the files it
        // lacks, read without moving anything on.
        let mut lacked: HashMap<usize, Vec<LackedSeen>> = HashMap::new();
        for (n, p) in peers.iter().enumerate().skip(ALICE + 1) {
            if p.online() {
                lacked.insert(n, p.node.community_lacked(&community)?);
            }
        }
        follow.hour_end(hour, &held, &lacked, &saved.files);
        // Newcomers in their first day: their reachable peers.
        for (&n, c) in saved.newcomers.iter_mut() {
            if hour - c.joined_hour >= 24 || !peers[n].online() {
                continue;
            }
            let (reachable, _) = peers[n].node.community_peers(&community)?;
            let count = reachable
                .iter()
                .filter_map(|e| index.get(e).copied())
                .filter(|&m| m != ALICE && peers[m].online())
                .count();
            c.most_peers = c.most_peers.max(count);
            if count >= PEERS_WANTED && c.peers_at_hour.is_none() {
                c.peers_at_hour = Some(hour - c.joined_hour);
            }
        }
        let fetches = sample_fetches(
            hour,
            &homes,
            &net,
            &settings,
            &s.media,
            &saved.files,
            &holders,
            &peers,
            &mut sample_rng,
            &mut saved.probe_served,
        )
        .await?;
        let mut peer_tables = PeerTables::default();
        last_reachable.resize(peers.len(), Vec::new());
        for (n, p) in peers.iter().enumerate().filter(|(_, p)| p.online()) {
            let (reachable, potential) = p.node.community_peers(&community)?;
            peer_tables.nodes += 1;
            peer_tables.reachable += reachable.len();
            peer_tables.potential += potential.len();
            peer_tables.potential_full += usize::from(potential.len() >= POTENTIAL_FULL);
            last_reachable[n] = reachable
                .iter()
                .filter_map(|e| index.get(e).copied())
                .collect();
            peer_tables.alice += usize::from(last_reachable[n].contains(&ALICE));
        }
        if let Some(w) = world.as_mut() {
            w.hour_end(
                hour,
                &peers,
                &held,
                &online,
                &last_reachable,
                &saved.files,
                &saved.newcomers,
                &community,
            )?;
        }
        // The midnight stall's diagnostics and the introductions (run E):
        // each node online's check allowance, its estimate of each file it
        // lacks against the file's holders online, and whether it
        // introduces itself. They change nothing a node does.
        let mut checks_today = Vec::new();
        let mut estimate = Estimates::default();
        let (mut introducing, mut introducing_settled) = (0, 0);
        for (n, p) in peers.iter().enumerate().filter(|(_, p)| p.online()) {
            checks_today.push(p.node.community_checks_today()?);
            let confirmed: HashMap<usize, usize> = p
                .node
                .community_confirmed_copies(&community)?
                .into_iter()
                .filter_map(|(b, k)| by_blob.get(&b).map(|&f| (f, k)))
                .collect();
            for (f, h) in holders.iter().enumerate() {
                if !h.contains(n) {
                    let others = h.and(&online).iter().filter(|&m| m != n).count();
                    estimate.note(confirmed.get(&f).copied().unwrap_or(0), others);
                }
            }
            if n != ALICE && p.node.community_introducing(&community) {
                introducing += 1;
                let first_day = saved
                    .newcomers
                    .get(&n)
                    .is_some_and(|c| hour - c.joined_hour < 24);
                introducing_settled += usize::from(!first_day);
            }
        }
        let mut behind = 0;
        for p in &peers {
            behind += usize::from(p.node.community_behind(&community)?);
        }
        let splits = peers
            .iter()
            .skip(1)
            .map(|p| p.node.community_room_split(&community))
            .collect::<Result<Vec<_>>>()?;
        let room = median_room(&splits);
        let diag_now: Vec<CommunityDiag> = peers.iter().map(|p| p.node.community_diag()).collect();
        diag_hour_start.resize(diag_now.len(), CommunityDiag::default());
        for (&n, c) in saved.newcomers.iter_mut() {
            if hour - c.joined_hour < 24 {
                c.first_day = c.first_day.plus(&diag_now[n].since(&diag_hour_start[n]));
            }
        }
        let diag = diag_now
            .iter()
            .zip(&diag_hour_start)
            .fold(CommunityDiag::default(), |sum, (a, b)| {
                sum.plus(&a.since(b))
            });
        diag_hour_start = diag_now;
        let now: Vec<CommunityTraffic> = peers.iter().map(|p| p.node.community_traffic()).collect();
        traffic_hour_start.resize(now.len(), CommunityTraffic::default());
        let mut sent = CommunityTraffic::default();
        for (n, t) in now.iter().enumerate() {
            sent = add(&sent, &t.since(&traffic_hour_start[n]));
        }
        let alice_sent = now[ALICE].since(&traffic_hour_start[ALICE]);
        traffic_hour_start = now.clone();
        let founders = founders_end(&saved);
        stage5_hour(
            saved.stage5.get_or_insert_with(Stage5::default),
            &peers,
            &community,
            hour,
            founders,
        )?;
        let h = Hour {
            hour,
            started: peers.len(),
            online,
            holders,
            sent,
            alice_sent,
            wall_secs: hour_began.elapsed().as_secs_f64(),
            cpu_secs: cpu_secs() - cpu_began,
            rounds,
            fetches,
            diag,
            peer_tables,
            allowance: Allowance::of(&checks_today),
            estimates: estimate,
            introducing,
            introducing_settled,
            behind,
            room,
        };
        serde_json::to_writer(&mut hours_out, &h)?;
        hours_out.write_all(b"\n")?;
        hours_out.flush()?;
        if let Some(out) = trace_out.as_mut() {
            out.flush()?;
        }
        last_hours.push(h.wall_secs);
        info!(
            hour,
            nodes = peers.len(),
            online = h.online.len(),
            files = saved.files.len(),
            rounds,
            secs = format!("{:.1}", h.wall_secs),
            cpu = format!("{:.1}", h.cpu_secs),
            "hour done"
        );

        if hh == 23 || hour + 1 == total_hours {
            diag_day_start.resize(diag_hour_start.len(), CommunityDiag::default());
            let mut refusing = Vec::new();
            for (n, (a, b)) in diag_hour_start.iter().zip(&diag_day_start).enumerate() {
                let day_diag = a.since(b);
                let f = day_diag.failures;
                let failed = asks_sum(&f.new) + asks_sum(&f.opened) + asks_sum(&f.fill);
                let most = decisions.most_failed.as_ref().map_or(0, |m| {
                    asks_sum(&m.new) + asks_sum(&m.opened) + asks_sum(&m.fill)
                });
                if n != ALICE && failed > most {
                    decisions.most_failed = Some(MostFailed {
                        node: n,
                        new: f.new,
                        opened: f.opened,
                        fill: f.fill,
                    });
                }
                let asks = day_diag.asks;
                decisions.nodes_out_of_retries += usize::from(asks.no_allowance > 0);
                decisions.nodes_spent_a_peer += usize::from(asks.spent > 0);
                let busy = day_diag.busy;
                let r = &mut decisions.refusers;
                r.nodes_refusing +=
                    usize::from(busy.refused_connections + busy.refused_requests > 0);
                r.nodes_full += usize::from(busy.times_full > 0);
                if n == ALICE {
                    r.alice_refused = busy.refused_connections;
                    r.alice_full = busy.times_full;
                }
                if busy.refused_connections + busy.refused_requests > 0 {
                    refusing.push((
                        name(n),
                        busy.refused_connections,
                        busy.refused_requests,
                        busy.times_full,
                    ));
                }
            }
            refusing.sort_by(|a, b| (b.1 + b.2).cmp(&(a.1 + a.2)).then(a.0.cmp(&b.0)));
            refusing.truncate(MOST_REFUSERS);
            decisions.refusers.most = refusing;
            diag_day_start.clone_from(&diag_hour_start);
            traffic_day_start.resize(now.len(), CommunityTraffic::default());
            let (peak, mem) = memory();
            let sample: Vec<u64> = (0..peers.len())
                .step_by(DISK_SAMPLE_EVERY)
                .map(|n| dir_bytes(&peers[n].home))
                .collect();
            let stats = net.stats();
            let sampled: Vec<&Peer> = peers.iter().step_by(DISK_SAMPLE_EVERY).collect();
            let mut db_rows: BTreeMap<String, u64> = BTreeMap::new();
            for p in &sampled {
                for (table, rows) in p.node.community_table_rows()? {
                    *db_rows.entry(table).or_default() += rows;
                }
            }
            for rows in db_rows.values_mut() {
                *rows /= sampled.len().max(1) as u64;
            }
            let db_bytes = sampled.iter().map(|p| db_file_bytes(&p.home)).sum::<u64>()
                / sampled.len().max(1) as u64;
            saved.days_seen.push(Day {
                day,
                sent: now
                    .iter()
                    .zip(&traffic_day_start)
                    .map(|(a, b)| a.since(b))
                    .collect(),
                decisions: {
                    close_picks(&mut decisions.picks_seen, &mut pair_picks);
                    std::mem::take(&mut decisions)
                },
                peak_memory: peak,
                memory: mem,
                nodes: peers.len(),
                disk_mean: sample.iter().sum::<u64>() / sample.len().max(1) as u64,
                relayed_bytes: stats.relayed_bytes,
                net_bytes: stats.bytes,
                db_rows,
                db_bytes,
                served: std::mem::take(&mut served),
                graph: graph::measure(&last_reachable, ALICE),
                net: NetSeen {
                    packets: stats.packets,
                    bytes: stats.bytes,
                    to_away: stats.to_away,
                    to_away_bytes: stats.to_away_bytes,
                },
            });
            traffic_day_start = now;
            saved.late.days.push(follow.day_end(day));
            info!(
                day,
                secs = started.elapsed().as_secs(),
                peak_gib = format!("{:.2}", peak as f64 / (1u64 << 30) as f64),
                "day done"
            );
        }
    }
    hours_out.flush()?;
    diagnostic::finish_perf(profiles);
    // What last kept each subscriber's copy that stayed (part F).
    for (n, bits) in held.iter().enumerate().skip(1) {
        for f in bits.iter() {
            let blob = saved.files[f].blob;
            saved.kept_at_end.note(uses.last.get(&(n, blob)).copied());
        }
    }
    // Whether each file's author's node still holds it, away or not.
    for f in &saved.files {
        let (whole, _) = peers[f.author].node.community_file(&f.blob).await?;
        saved.author_holds_at_end.push(whole);
    }
    saved.let_go_waiting = uses.making_room.values().sum();
    saved.late.pairs = follow.pairs();
    saved.late.let_go = follow.let_go();

    // Each subscriber's time online, and who names it.
    let end = t0 + total_hours * HOUR_MS;
    let mut named: HashMap<usize, usize> = HashMap::new();
    for (n, p) in peers.iter().enumerate().skip(1) {
        let (reachable, _) = p.node.community_peers(&community)?;
        let partners = p.node.community_partners(&community)?;
        let mut theirs: Vec<usize> = reachable
            .iter()
            .chain(&partners)
            .filter_map(|e| index.get(e).copied())
            .filter(|&m| m != n && m != ALICE)
            .collect();
        theirs.sort_unstable();
        theirs.dedup();
        for m in theirs {
            *named.entry(m).or_default() += 1;
        }
    }
    for (&n, c) in saved.newcomers.iter_mut() {
        let joined = c.joined_ms;
        c.first_day_online_h = peers[n].online_between(joined, joined + DAY_MS) as f64 / 3.6e6;
        c.online_h = peers[n].online_between(joined, end) as f64 / 3.6e6;
        c.named_by = named.get(&n).copied().unwrap_or(0);
    }
    stage5_at_end(&mut saved, &peers, &community)?;
    if let Some(mut w) = world {
        w.finish(&peers, &community)?;
        saved.founders = Some(w.seen);
    }
    saved.wall_secs = started.elapsed().as_secs();
    saved.intro_days = intros.days.into_values().collect();
    saved.saturated = intros.saturated;
    std::fs::write(s.dir.join("saved.json"), serde_json::to_string(&saved)?)?;
    std::fs::remove_dir_all(&scratch).ok();
    for p in peers {
        p.shutdown().await.ok();
    }
    let hours = read_hours(&s.dir)?;
    let text = report(&saved, &hours);
    std::fs::write(s.dir.join("report.md"), &text)?;
    key(&saved, &hours).write(&s.dir)?;
    Ok(text)
}

/// The nodes from Alice's to the last founding member's: Alice and the
/// first subscribers to join, or in part 8 its authors and Tom.
fn founders_end(saved: &Saved) -> usize {
    if saved.fails.is_some() {
        fails::TOM + 1
    } else {
        saved.founding_members.max(1)
    }
}

/// Each identity's node index.
fn identities(peers: &[Peer]) -> HashMap<String, usize> {
    peers
        .iter()
        .enumerate()
        .map(|(n, p)| (p.node.identity().to_string(), n))
        .collect()
}

/// Stage 5's hour: the subscribers besides the founding members that most
/// of the sampled nodes derive recognized members, and the vouchers valid
/// at Alice's node. One query of each sampled node's standing.
fn stage5_hour(
    stage5: &mut Stage5,
    peers: &[Peer],
    community: &CommunityId,
    hour: i64,
    founders: usize,
) -> Result<()> {
    let index = identities(peers);
    let step = (peers.len() / MEMBERSHIP_SAMPLE).max(1);
    let sample: Vec<usize> = (0..peers.len()).step_by(step).collect();
    let mut seen: HashMap<usize, usize> = HashMap::new();
    for &i in &sample {
        for (id, row) in peers[i].node.community_standing_rows(community)? {
            if let Some(&n) = index.get(&id)
                && crate::standing::is_member(&row)
            {
                *seen.entry(n).or_default() += 1;
            }
        }
    }
    let mut members = 0;
    for (&n, &k) in &seen {
        if n >= founders && 2 * k > sample.len() {
            members += 1;
            stage5.member_from_hour.entry(n).or_insert(hour);
        }
    }
    stage5.members_by_hour.push(members);
    let vouchers = peers[ALICE].node.community_valid_vouchers(community)?.len();
    stage5.vouchers_by_hour.push(vouchers as u32);
    Ok(())
}

/// Counts an issuer crediting a subject's work on `days` UTC days.
fn count_days(by_days: &mut Vec<u32>, days: usize) {
    if by_days.len() <= days {
        by_days.resize(days + 1, 0);
    }
    by_days[days] += 1;
}

/// Stage 5 as every node has it at the run's end (ADR 0048): one query of
/// each node's standing and one of its work table, grouped by subject, and
/// Alice's node's valid vouchers. The sampling nodes aren't among `peers`,
/// so work served them isn't counted.
fn stage5_at_end(saved: &mut Saved, peers: &[Peer], community: &CommunityId) -> Result<()> {
    let index = identities(peers);
    let nodes = peers.len();
    let mut stage5 = saved.stage5.take().unwrap_or_default();
    stage5.credited = vec![Vec::new(); nodes];
    stage5.member_credited = vec![Vec::new(); nodes];
    stage5.vouchers = vec![0; nodes];
    stage5.members_seen = vec![0; nodes];
    // Whether each node's own standing, as it derives it, is a member's:
    // the issuers whose vouchers count.
    let mut member_issuer = vec![false; nodes];
    for (i, node) in peers.iter().enumerate() {
        for (id, row) in node.node.community_standing_rows(community)? {
            let Some(&n) = index.get(&id) else { continue };
            if !crate::standing::is_member(&row) {
                continue;
            }
            if n == i {
                member_issuer[i] = true;
            } else {
                stage5.members_seen[n] += 1;
            }
        }
    }
    for (i, issuer) in peers.iter().enumerate() {
        for (subject, days) in issuer.node.community_work_days_by_subject(community)? {
            let Some(&n) = index.get(&subject) else {
                continue;
            };
            if n == i || days <= 0 {
                continue;
            }
            count_days(&mut stage5.credited[n], days as usize);
            if member_issuer[i] {
                count_days(&mut stage5.member_credited[n], days as usize);
            }
        }
    }
    let mut issuers: HashMap<usize, HashSet<String>> = HashMap::new();
    for (issuer, subject) in peers[ALICE].node.community_valid_vouchers(community)? {
        if let Some(&n) = index.get(&subject) {
            issuers.entry(n).or_default().insert(issuer);
        }
    }
    for (n, by) in issuers {
        stage5.vouchers[n] = by.len() as u32;
    }
    saved.stage5 = Some(stage5);
    Ok(())
}

/// The hour's sampled fetches. A node outside the community, new each hour
/// so nothing it fetched before helps it, fetches up to `SAMPLES` files
/// posted at least an hour before, at random, each from up to `TRIES` of
/// the subscribers holding it online, one at a time, as a viewer would.
/// Holders serve a community's file to anyone while subscribed.
#[allow(clippy::too_many_arguments)]
async fn sample_fetches(
    hour: i64,
    homes: &Path,
    net: &SimNet,
    settings: &SimSettings,
    media: &Media,
    files: &[File],
    holders: &[Bits],
    peers: &[Peer],
    rng: &mut Rng,
    probe_served: &mut BTreeMap<usize, u64>,
) -> Result<Fetches> {
    let mut due: Vec<usize> = (0..files.len())
        .filter(|&f| files[f].posted_hour < hour)
        .collect();
    rng.shuffle(&mut due);
    due.truncate(SAMPLES);
    let mut fetches = Fetches::default();
    if due.is_empty() {
        return Ok(fetches);
    }
    let name = format!("Probe-{hour:03}");
    let probe = Peer::start(homes, net, &name, 64, settings.clone()).await?;
    let mut tasks = Vec::new();
    for f in due {
        fetches.tried += 1;
        let mut from: Vec<usize> = holders[f]
            .iter()
            .filter(|&n| n != ALICE && peers[n].online())
            .collect();
        if from.is_empty() {
            fetches.no_copy_online += 1;
            continue;
        }
        rng.shuffle(&mut from);
        from.truncate(TRIES);
        let mut addrs = Vec::new();
        for &n in &from {
            let addr = peers[n]
                .node
                .media_addr()
                .await
                .context("no media endpoint")?;
            addrs.push((n, addr));
        }
        let node = probe.node.clone();
        let blob = files[f].blob;
        let (wait, size) = (media.try_wait(), media.file_bytes as u64);
        tasks.push(tokio::spawn(async move {
            for (n, addr) in addrs {
                let got =
                    tokio::time::timeout(wait, node.download_blob_from(&blob, size, &[addr])).await;
                match got {
                    Ok(Ok(_)) => return Some(n),
                    Ok(Err(e)) => debug!(file = f, from = n, "sampled fetch: {e:#}"),
                    Err(_) => debug!(file = f, from = n, "sampled fetch timed out"),
                }
            }
            None
        }));
    }
    for t in tasks {
        match t.await? {
            Some(n) => {
                fetches.fetched += 1;
                *probe_served.entry(n).or_default() += 1;
            }
            None => fetches.failed += 1,
        }
    }
    let home = probe.home.clone();
    probe.shutdown().await?;
    std::fs::remove_dir_all(&home).ok();
    Ok(fetches)
}

/// Who posts a file, the index its bytes are drawn by, and whether only
/// some of part 8's runs post it.
struct Post {
    author: usize,
    key: usize,
    case_only: bool,
}

impl Post {
    /// Alice's file, as in every run before part 8: its bytes by its
    /// number among the files.
    fn alice(index: usize) -> Self {
        Self {
            author: ALICE,
            key: index,
            case_only: false,
        }
    }

    /// Part 8: the `k`th file `author` posts in `hour`, its bytes the same
    /// in each run that posts it, whatever else was posted.
    fn part8(author: usize, hour: i64, k: usize, case_only: bool) -> Self {
        Self {
            author,
            key: (author * 1_000 + hour as usize) * 1_000 + k,
            case_only,
        }
    }
}

/// `author`'s node posts one new file in a note, as its owner, at `hour`
/// (-1 before the run).
#[allow(clippy::too_many_arguments)]
async fn post_one(
    author: &Peer,
    community: &CommunityId,
    scratch: &Path,
    seed: u64,
    hour: i64,
    post: Post,
    saved: &mut Saved,
    by_blob: &mut HashMap<BlobHash, usize>,
) -> Result<ObjectId> {
    let i = saved.files.len();
    let bytes = file_bytes(seed, post.key, saved.media.file_bytes);
    let media = import(&author.node, community, scratch, &format!("f{i}"), &bytes).await?;
    let id = author
        .node
        .post_community_note(community, &format!("file {i}"), vec![media])?;
    by_blob.insert(media.blob, i);
    saved.files.push(File {
        blob: media.blob,
        posted_hour: hour,
        author: post.author,
        posted_ms: osp_proto::clock::now_ms(),
        case_only: post.case_only,
        record: Some(id),
    });
    Ok(id)
}

/// Asks that didn't get the file, however they ended.
fn asks_sum(a: &AskOutcomes) -> u64 {
    a.not_held + a.unreachable + a.busy + a.failed
}

fn add(a: &CommunityTraffic, b: &CommunityTraffic) -> CommunityTraffic {
    a.plus(b)
}

/// A node's community upload: everything it sent for the community.
fn upload(t: &CommunityTraffic) -> u64 {
    t.record_bytes
        + t.have_bytes
        + t.media_bytes
        + t.check_bytes
        + t.profile_bytes
        + t.hosting_bytes
}

fn tally(
    d: &mut Decisions,
    decision: CommunityDecision,
    index: &HashMap<EndpointId, usize>,
    peers: &[Peer],
) {
    match decision {
        CommunityDecision::Have { .. } => d.haves += 1,
        CommunityDecision::Check {
            peer,
            failed,
            stopped,
            cause,
            closed,
            ..
        } => {
            d.checks += 1;
            if failed.is_some() {
                d.checks_failed += 1;
            }
            let online = index.get(&peer).is_some_and(|&n| peers[n].online());
            // Every unreachable check of a peer online, however it
            // stopped: by where, below. (Named `timed_out` when it was
            // thought to count timeouts.)
            if online && failed.as_deref() == Some("Unreachable") {
                d.checks_timed_out_online += 1;
            }
            if let Some(stopped) = stopped {
                let by = if online {
                    &mut d.checks_online_stopped
                } else {
                    &mut d.checks_away_stopped
                };
                *by.entry(stopped).or_default() += 1;
            }
            if let Some(closed) = closed {
                let by = if online {
                    &mut d.checks_online_closed
                } else {
                    &mut d.checks_away_closed
                };
                *by.entry(closed).or_default() += 1;
            }
            if let (true, Some(cause)) = (online, cause) {
                let cause: String = cause.chars().take(80).collect();
                let causes = &mut d.checks_online_causes;
                if causes.len() < MAX_CAUSES || causes.contains_key(&cause) {
                    *causes.entry(cause).or_default() += 1;
                } else {
                    *causes.entry("(others)".into()).or_default() += 1;
                }
            }
        }
        CommunityDecision::Fetch { .. } => d.fetches += 1,
        CommunityDecision::Pick { .. } => d.picks += 1,
        CommunityDecision::Retire { went: true, .. } => d.retired += 1,
        CommunityDecision::AtOnce { .. } => d.at_once += 1,
        CommunityDecision::Attempt { outcome, .. } => {
            d.attempts += 1;
            if outcome != "Completed" {
                *d.attempts_failed.entry(outcome).or_default() += 1;
            }
        }
        _ => {}
    }
}

pub fn read_hours(dir: &Path) -> Result<Vec<Hour>> {
    let text = std::fs::read_to_string(dir.join("hours.jsonl"))?;
    text.lines()
        .map(|l| serde_json::from_str(l).context("hours.jsonl"))
        .collect()
}

/// The report and key of a run saved in `dir`, made again; nothing in
/// `dir` is written.
pub fn table(dir: &Path) -> Result<(String, Key)> {
    let saved: Saved = serde_json::from_str(&std::fs::read_to_string(dir.join("saved.json"))?)?;
    let hours = read_hours(dir)?;
    Ok((report(&saved, &hours), key(&saved, &hours)))
}

/// Reachable copies of file `f` at `h` held by subscribers, and held
/// anywhere (a node away counted by what it held).
/// How soon each day's new files had holders other than Alice: for run D's
/// slow day 2, measured the same way in every run.
fn first_holders(out: &mut String, saved: &Saved, hours: &[Hour]) {
    let _ = writeln!(
        out,
        "\nNew files' first holders other than Alice, online or not, by the day they were posted: hours from posting until 1 and until 3 held them, at the hours' ends (median / 90th / most), and files that didn't get there before the run ended.\n"
    );
    let _ = writeln!(
        out,
        "| Day posted | Files | To 1 holder | To 3 holders | Not by the end: 1 / 3 |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    let last_day = saved.files.iter().map(|f| f.posted_hour / 24).max();
    for day in 0..=last_day.unwrap_or(-1) {
        let mut files = 0;
        let mut to: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        let mut never = [0; 2];
        for (f, file) in saved.files.iter().enumerate() {
            if file.posted_hour / 24 != day {
                continue;
            }
            files += 1;
            for (i, k) in [1, 3].into_iter().enumerate() {
                match hours
                    .iter()
                    .find(|h| h.hour >= file.posted_hour && copies(h, f).1 >= k)
                {
                    Some(h) => to[i].push((h.hour - file.posted_hour) as f64),
                    None => never[i] += 1,
                }
            }
        }
        let cell = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            format!(
                "{} / {} / {}",
                show(quantile(v, 0.5)),
                show(quantile(v, 0.9)),
                show(v.last().copied())
            )
        };
        let [one, three] = &mut to;
        let _ = writeln!(
            out,
            "| {day} | {files} | {} | {} | {} / {} |",
            cell(one),
            cell(three),
            never[0],
            never[1]
        );
    }
}

fn copies(h: &Hour, f: usize) -> (usize, usize) {
    let Some(holders) = h.holders.get(f) else {
        return (0, 0);
    };
    let mut held = holders.clone();
    if held.contains(ALICE) {
        held.0[0] &= !1;
    }
    (held.and(&h.online).len(), held.len())
}

fn mark(ok: bool) -> &'static str {
    if ok { "**met**" } else { "**missed**" }
}

/// A mark over `cases`: with none, nothing was judged, which isn't a pass.
fn mark_over(ok: bool, cases: usize) -> &'static str {
    if cases == 0 {
        "**inconclusive**: nothing to judge"
    } else {
        mark(ok)
    }
}

/// The part's marks and what's reported with them.
pub fn report(saved: &Saved, hours: &[Hour]) -> String {
    let mut out = String::new();
    let trial = saved.trial_hours.is_some();
    match &saved.fails {
        Some(seen) => {
            let _ = writeln!(
                out,
                "# Part 8, {}: {} subscribers\n\nOne of part 8's three runs (`fails`). Part 1's marks below are reported, not judged; part 8's are in the part's report, beside this directory.\n",
                seen.case, saved.subscribers
            );
        }
        None => {
            let _ = writeln!(
                out,
                "# Part 1: one community growing to {} subscribers{}\n",
                saved.subscribers,
                if trial { " (trial)" } else { "" }
            );
        }
    }
    let _ = writeln!(
        out,
        "Seed {}, {} hours of test clock, {} files, {} s of wall time.{} Files a node's plan may hold room for at once: {}. Whole copies of one file a node sends an hour: {}.\n",
        saved.seed,
        hours.len(),
        saved.files.len(),
        saved.wall_secs,
        if saved.hour0_ms > 0 {
            format!(
                " Hour 0 of the test clock: {} UTC.",
                osp_proto::rfc3339_from_ms(saved.hour0_ms as u64)
            )
        } else {
            String::new()
        },
        saved.room_files,
        if saved.file_copies == 0 {
            "no limit".to_string()
        } else {
            saved.file_copies.to_string()
        }
    );
    if !saved.counting {
        let _ = writeln!(
            out,
            "Hosting notifications: {}. Owners open files: {}.\n",
            if saved.notifications {
                "sent"
            } else {
                "none (the control)"
            },
            if saved.opens {
                format!(
                    "{OPENS_RECENT} posted in the last {RECENT_HOURS} hours and {OPENS_OLDER} older, a subscriber online a day"
                )
            } else {
                "none".to_string()
            }
        );
        let _ = writeln!(
            out,
            "ADR 0047's amendment of 2026-12-13: {}. Media: {}.\n",
            saved.spread.describe(),
            saved.media.describe()
        );
    }
    if trial {
        trial_report(&mut out, saved, hours);
    }

    // The founder isn't the source; her upload doesn't grow.
    let _ = writeln!(out, "## The founder's share\n");
    let _ = writeln!(
        out,
        "| Day | Subscribers | Records from Alice | File bytes from Alice | Alice's upload (MiB) |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    let mut share_ok = true;
    let mut share_days = 0;
    let mut alice_by_day = BTreeMap::new();
    for d in &saved.days_seen {
        let all = d
            .sent
            .iter()
            .fold(CommunityTraffic::default(), |a, b| add(&a, b));
        let alice = d.sent.first().copied().unwrap_or_default();
        let records = alice.records as f64 / all.records.max(1) as f64;
        let media = alice.media_bytes as f64 / all.media_bytes.max(1) as f64;
        if d.day >= 3 {
            share_days += 1;
            if records > 0.10 || media > 0.10 {
                share_ok = false;
            }
        }
        alice_by_day.insert(d.day, upload(&alice));
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {:.1} |",
            d.day,
            d.nodes - 1,
            pct(alice.records as usize, all.records as usize),
            pct(alice.media_bytes as usize, all.media_bytes as usize),
            upload(&alice) as f64 / (1 << 20) as f64
        );
    }
    let _ = writeln!(out);
    if !trial {
        let _ = writeln!(
            out,
            "- From day 3, at most 10% of records and of file bytes from Alice's node: {}",
            mark_over(share_ok, share_days)
        );
        match (alice_by_day.get(&1), alice_by_day.get(&5)) {
            (Some(&d1), Some(&d5)) => {
                let ratio = d5 as f64 / d1.max(1) as f64;
                let _ = writeln!(
                    out,
                    "- Alice's upload on day 5 at most 2× day 1's: {:.2}× ({})",
                    ratio,
                    mark(ratio <= 2.0)
                );
            }
            _ => {
                let _ = writeln!(out, "- Alice's upload on day 5: the run didn't reach day 5");
            }
        }
    }

    // Newcomers find peers, and get work.
    let _ = writeln!(out, "\n## Newcomers\n");
    let first_day: Vec<&Newcomer> = saved
        .newcomers
        .values()
        .filter(|c| c.first_day_online_h >= FULL_DAY_H)
        .collect();
    let found = first_day
        .iter()
        .filter(|c| c.peers_at_hour.is_some())
        .count();
    let mut at: Vec<f64> = first_day
        .iter()
        .filter_map(|c| c.peers_at_hour.map(|h| h as f64))
        .collect();
    at.sort_by(f64::total_cmp);
    let short: Vec<usize> = first_day
        .iter()
        .filter(|c| c.peers_at_hour.is_none())
        .map(|c| c.most_peers)
        .collect();
    let _ = writeln!(
        out,
        "- Online all of their first day: {}; with {PEERS_WANTED} reachable peers other than Alice within 24 hours: {} ({}). Hours to get them: median {}, 90th {}, max {}.{}",
        first_day.len(),
        found,
        mark_over(found == first_day.len(), first_day.len()),
        show(quantile(&at, 0.5)),
        show(quantile(&at, 0.9)),
        show(at.last().copied()),
        match short.iter().max() {
            Some(most) => format!(" Those short had at most {most} peers"),
            None => String::new(),
        }
    );
    let apart: Vec<f64> = saved
        .newcomers
        .values()
        .filter(|c| c.first_day_online_h < FULL_DAY_H)
        .map(|c| c.first_day_online_h)
        .collect();
    let _ = writeln!(
        out,
        "- Reported apart, away for part of their first day: {}, online {} hours of it at the median",
        apart.len(),
        show(quantile(
            &{
                let mut a = apart.clone();
                a.sort_by(f64::total_cmp);
                a
            },
            0.5
        ))
    );
    let sent_total = |n: usize| -> CommunityTraffic {
        saved
            .days_seen
            .iter()
            .filter_map(|d| d.sent.get(n))
            .fold(CommunityTraffic::default(), |a, b| add(&a, b))
    };
    let due: Vec<(usize, &Newcomer)> = saved
        .newcomers
        .iter()
        .filter(|(_, c)| c.joined_hour < 5 * 24 && c.online_h >= FULL_DAY_H)
        .map(|(&n, c)| (n, c))
        .collect();
    let worked = due
        .iter()
        .filter(|(n, _)| {
            let t = sent_total(*n);
            let to_probe = saved.probe_served.get(n).copied().unwrap_or(0);
            t.records > 0 || t.whole_files > to_probe
        })
        .count();
    let named = due.iter().filter(|(_, c)| c.named_by > 0).count();
    let _ = writeln!(
        out,
        "- Joined by day 4 and online at least 24 hours: {}; served a record or a whole file: {} ({}); named a reachable peer or partner by another subscriber at the end: {}",
        due.len(),
        worked,
        mark_over(worked == due.len(), due.len()),
        named
    );
    stage5_section(&mut out, saved, hours);

    if !saved.counting && !trial {
        reach_section(&mut out, saved, hours);
    }

    // Copies spread: the counting design's mark, reported otherwise.
    let _ = writeln!(out, "\n## Copies\n");
    let mut per_file: Vec<(usize, usize)> = vec![(0, 0); saved.files.len()];
    for h in hours.iter().filter(|h| (4 * 24..7 * 24).contains(&h.hour)) {
        for (f, file) in saved.files.iter().enumerate() {
            if file.posted_hour > h.hour - 24 {
                continue;
            }
            per_file[f].1 += 1;
            if copies(h, f).0 >= TARGET {
                per_file[f].0 += 1;
            }
        }
    }
    let counted: Vec<f64> = per_file
        .iter()
        .filter(|(_, n)| *n > 0)
        .map(|&(ok, n)| ok as f64 / n as f64)
        .collect();
    let spread_ok = counted.iter().all(|&share| share >= 0.95);
    let mut sorted = counted.clone();
    sorted.sort_by(f64::total_cmp);
    if counted.is_empty() {
        let _ = writeln!(out, "- Days 4 to 6: the run didn't reach them");
    } else {
        let _ = writeln!(
            out,
            "- Days 4 to 6, files posted a day before: {}; with {TARGET} reachable copies at 95% of hours: {}{}. The lowest file's share of hours: {:.1}%",
            counted.len(),
            counted.iter().filter(|&&s| s >= 0.95).count(),
            if saved.counting {
                format!(" ({})", mark(spread_ok))
            } else {
                " (reported: the counting design's mark)".to_string()
            },
            100.0 * sorted[0]
        );
    }
    let _ = writeln!(
        out,
        "\nThe whole catalogue, subscribers' copies: at each day's end, and the most files with no reachable copy at any hour's end in the day. An author's copy of its own post isn't one of them.\n"
    );
    let _ = writeln!(
        out,
        "| Day's end | Online | Files | With {TARGET} reachable | With none reachable | Held by no subscriber | Most with none reachable in an hour | Copies held (median) |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    let mut most_none: BTreeMap<i64, usize> = BTreeMap::new();
    for h in hours {
        let none = (0..h.holders.len())
            .filter(|&f| copies(h, f).0 == 0)
            .count();
        let most = most_none.entry(h.hour / 24).or_default();
        *most = (*most).max(none);
    }
    for h in hours
        .iter()
        .filter(|h| h.hour % 24 == 23 || h.hour + 1 == hours.len() as i64)
    {
        let c: Vec<(usize, usize)> = (0..h.holders.len()).map(|f| copies(h, f)).collect();
        let mut held: Vec<f64> = c.iter().map(|&(_, all)| all as f64).collect();
        held.sort_by(f64::total_cmp);
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            h.hour / 24,
            h.online.len(),
            c.len(),
            c.iter().filter(|&&(r, _)| r >= TARGET).count(),
            c.iter().filter(|&&(r, _)| r == 0).count(),
            c.iter().filter(|&&(_, a)| a == 0).count(),
            most_none.get(&(h.hour / 24)).copied().unwrap_or(0),
            show(quantile(&held, 0.5)),
        );
    }
    first_holders(&mut out, saved, hours);

    // Reachability: sampled fetches, reported and not marked.
    let _ = writeln!(out, "\n## Sampled fetches\n");
    let _ = writeln!(
        out,
        "Each hour a node outside the community fetches up to {SAMPLES} files posted at least an hour before, each from up to {TRIES} subscribers holding it online, never Alice. Its fetches are left out of \"Newcomers get work\".\n"
    );
    let _ = writeln!(
        out,
        "| Day | Tried | Fetched | No subscriber copy online | Failed |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    let mut by_day: BTreeMap<i64, Fetches> = BTreeMap::new();
    for h in hours {
        let d = by_day.entry(h.hour / 24).or_default();
        d.tried += h.fetches.tried;
        d.fetched += h.fetches.fetched;
        d.no_copy_online += h.fetches.no_copy_online;
        d.failed += h.fetches.failed;
    }
    for (day, f) in &by_day {
        let _ = writeln!(
            out,
            "| {day} | {} | {} ({}) | {} | {} |",
            f.tried,
            f.fetched,
            pct(f.fetched, f.tried),
            f.no_copy_online,
            f.failed
        );
    }

    // Shared fairly.
    let _ = writeln!(out, "\n## Shared fairly\n");
    for d in &saved.days_seen {
        let all: u64 = d.sent.iter().map(|t| t.media_bytes).sum();
        let mut subs: Vec<u64> = d.sent.iter().skip(1).map(|t| t.media_bytes).collect();
        subs.sort_unstable_by(|a, b| b.cmp(a));
        let top = (subs.len() as f64 / 100.0).ceil() as usize;
        let top_bytes: u64 = subs.iter().take(top).sum();
        let share = top_bytes as f64 / all.max(1) as f64;
        let marked = d.day == 5 && !trial;
        let _ = writeln!(
            out,
            "- Day {}: the top 1% of subscribers by upload ({top}) sent {} of the community's file bytes{}",
            d.day,
            pct(top_bytes as usize, all as usize),
            if marked {
                format!(" ({})", mark(share <= 0.10))
            } else {
                String::new()
            }
        );
    }

    if !saved.counting {
        asks_section(&mut out, saved, hours, trial);
        opens_section(&mut out, saved);
    }

    // Cost.
    let _ = writeln!(out, "\n## Cost\n");
    let _ = writeln!(
        out,
        "| Day | Nodes | Records (MiB) | Files (MiB) | `have` (MiB, answers) | Piece checks (MiB, requests) | Profiles (MiB) | Hosting notifications (MiB) | Relay (MiB) | Process peak memory (GiB) | Mean home on disk (MiB) |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let mib = |b: u64| b as f64 / (1 << 20) as f64;
    let mut relayed_before = 0;
    for d in &saved.days_seen {
        let all = d
            .sent
            .iter()
            .fold(CommunityTraffic::default(), |a, b| add(&a, b));
        let _ = writeln!(
            out,
            "| {} | {} | {:.1} | {:.1} | {:.2}, {} | {:.2}, {} | {:.2} | {:.2} | {:.1} | {:.2} | {:.1} |",
            d.day,
            d.nodes,
            mib(all.record_bytes),
            mib(all.media_bytes),
            mib(all.have_bytes),
            all.haves,
            mib(all.check_bytes),
            all.checks,
            mib(all.profile_bytes),
            mib(all.hosting_bytes),
            mib(d.relayed_bytes - relayed_before),
            d.peak_memory as f64 / (1u64 << 30) as f64,
            mib(d.disk_mean),
        );
        relayed_before = d.relayed_bytes;
    }
    let _ = writeln!(out);
    for d in &saved.days_seen {
        let x = &d.decisions;
        let _ = writeln!(
            out,
            "- Day {}: {} `have` questions, {} piece checks ({} failed, {} of them unreachable with the peer online: see \"Piece checks\"), {} fetches planned, {} picked to go, {} let go after a check, {} at once",
            d.day,
            x.haves,
            x.checks,
            x.checks_failed,
            x.checks_timed_out_online,
            x.fetches,
            x.picks,
            x.retired,
            x.at_once
        );
    }
    let rounds: usize = hours.iter().map(|h| h.rounds).sum();
    let cpu: f64 = hours.iter().map(|h| h.cpu_secs).sum();
    let _ = writeln!(
        out,
        "- CPU: {:.1} ms of the process a node's round, over {rounds} rounds",
        1000.0 * cpu / rounds.max(1) as f64
    );
    let _ = writeln!(
        out,
        "- Waits for a peer capped at {} ms; decisions recorded: {}",
        saved.wait_ms,
        if saved.decision_record {
            "yes"
        } else {
            "no (the decision counts above are empty)"
        }
    );
    scarcity_section(&mut out, saved, hours);
    out.push_str(&diagnostic::section(hours, saved));
    out
}

/// Subscribers online each day, in days: their hours online at the hours'
/// ends, over 24.
fn subscriber_days(hours: &[Hour]) -> BTreeMap<i64, f64> {
    let mut days: BTreeMap<i64, f64> = BTreeMap::new();
    for h in hours {
        let subs = h.online.len() - usize::from(h.online.contains(ALICE));
        *days.entry(h.hour / 24).or_default() += subs as f64 / 24.0;
    }
    days
}

/// New posts reach subscribers (4.6 as amended, part 1): each file posted
/// from day `REACH_FROM_DAY` is held, `REACH_HOURS` after it was posted, by
/// `REACH_SHARE` of the subscribers that had joined before it was posted
/// and were online at every hour's end since. Those away for part of it
/// are reported apart. A node goes away and comes back at an hour's start,
/// so online at an hour's end is online all of it.
/// Each part of the subscribers' rooms, the median of theirs.
fn median_room(splits: &[RoomSplit]) -> RoomSplit {
    let median = |part: fn(&RoomSplit) -> u64| {
        let mut v: Vec<u64> = splits.iter().map(part).collect();
        v.sort_unstable();
        v.get(v.len() / 2).copied().unwrap_or(0)
    };
    RoomSplit {
        share: median(|r| r.share),
        records: median(|r| r.records),
        vouchers: median(|r| r.vouchers),
        opened: median(|r| r.opened),
        opened_past: median(|r| r.opened_past),
        automatic: median(|r| r.automatic),
        parts: median(|r| r.parts),
    }
}

/// The hour node `n` joined: 0 for the first nodes.
fn joined_hour(saved: &Saved, n: usize) -> i64 {
    saved.newcomers.get(&n).map_or(0, |c| c.joined_hour)
}

/// The UTC days node `n` was subscribed on, part days counted: from the day
/// it joined (hour 0's for the first nodes) to the run's last.
fn utc_days_present(saved: &Saved, hours: &[Hour], n: usize) -> i64 {
    let end = saved.hour0_ms + hours.len() as i64 * HOUR_MS;
    let joined = saved
        .newcomers
        .get(&n)
        .map_or(saved.hour0_ms, |c| c.joined_ms);
    (end - 1).div_euclid(DAY_MS) - joined.div_euclid(DAY_MS) + 1
}

/// The hours node `n` was subscribed, every node online throughout.
fn hours_present(saved: &Saved, hours: &[Hour], n: usize) -> i64 {
    hours.len() as i64 - joined_hour(saved, n)
}

/// Issuers crediting a subject's work on at least `least` UTC days.
fn issuers_with(by_days: &[u32], least: usize) -> u32 {
    by_days.iter().skip(least).sum()
}

/// Stage 5's work and membership, reported (ADR 0048; the maintainer,
/// 2026-12-16: measured, not marked).
fn stage5_section(out: &mut String, saved: &Saved, hours: &[Hour]) {
    let _ = writeln!(out, "\n## Verified work and membership (stage 5)\n");
    let Some(st) = saved.stage5.as_ref().filter(|st| !st.credited.is_empty()) else {
        let _ = writeln!(out, "Not kept in this run.");
        return;
    };
    let _ = writeln!(
        out,
        "Read from the nodes' own tables, reported and not judged. Work one node credits another with is a record or a file it asked for, needed and checked, served by the other's media endpoint and not written by its owner (ADR 0048 §5.1). A membership voucher counts only from a recognized member, traced back to the founding members, and needs its issuer to credit the member's work on {MIN_WORK_DAYS} UTC days in 30; two from different members make a Reader (§5.2). So credit from any node is told apart from credit from members, the issuers whose own node derives them members at the end. Alice counts as an issuer; the sampling nodes don't.\n"
    );
    let nodes = st.credited.len();
    let founders = founders_end(saved).min(nodes);
    let _ = writeln!(
        out,
        "- Founding members, members from the start: {founders}, Alice and {} others.{}",
        founders - 1,
        if founders == 1 {
            " Alice, the only author, needs nothing from anyone, so no subscriber can become a member in this run."
        } else {
            ""
        }
    );
    let subscribers: Vec<usize> = (1..nodes).collect();
    let days_of = |n: usize| -> u64 {
        st.credited[n]
            .iter()
            .enumerate()
            .map(|(d, &k)| d as u64 * u64::from(k))
            .sum()
    };
    let total: u64 = subscribers.iter().map(|&n| days_of(n)).sum();
    let credited = subscribers
        .iter()
        .filter(|&&n| issuers_with(&st.credited[n], 1) > 0)
        .count();
    let mut days: Vec<f64> = subscribers.iter().map(|&n| days_of(n) as f64).collect();
    days.sort_by(f64::total_cmp);
    let mut by: Vec<f64> = subscribers
        .iter()
        .map(|&n| f64::from(issuers_with(&st.credited[n], 1)))
        .collect();
    by.sort_by(f64::total_cmp);
    let _ = writeln!(
        out,
        "- Work credited to subscribers: {total} days at all nodes together. Credited by at least one other node: {credited} of {} ({}). Days credited to a subscriber, 10th percentile, median, 90th and most: {}, {}, {}, {}. Nodes crediting a subscriber: {}, {}, {}, {}",
        subscribers.len(),
        pct(credited, subscribers.len()),
        show(quantile(&days, 0.1)),
        show(quantile(&days, 0.5)),
        show(quantile(&days, 0.9)),
        show(days.last().copied()),
        show(quantile(&by, 0.1)),
        show(quantile(&by, 0.5)),
        show(quantile(&by, 0.9)),
        show(by.last().copied()),
    );
    let _ = writeln!(
        out,
        "\nOf the subscribers besides the founding members: credited {MIN_WORK_DAYS} days by at least 2 nodes, and by at least 2 members; with valid vouchers from at least 2 members, as Alice's node walked them; recognized members at the end, by at least half the other nodes; and the hours from joining until most of the sampled nodes first derived them members.\n"
    );
    let _ = writeln!(
        out,
        "| Subscribed | Subscribers | {MIN_WORK_DAYS} days by 2+ nodes | {MIN_WORK_DAYS} days by 2+ members | 2+ valid vouchers | Members at the end | Hours to membership: median, 90th |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    let others: Vec<usize> = (founders..nodes).collect();
    // Who's in each row, by how long they were subscribed.
    type InRow = fn(&Saved, &[Hour], usize) -> bool;
    let groups: [(&str, InRow); 4] = [
        ("on 3 UTC days or more", |s, h, n| {
            utc_days_present(s, h, n) >= MIN_WORK_DAYS as i64
        }),
        ("on fewer than 3 UTC days", |s, h, n| {
            utc_days_present(s, h, n) < MIN_WORK_DAYS as i64
        }),
        ("72 hours or more", |s, h, n| hours_present(s, h, n) >= 72),
        ("less than 72 hours", |s, h, n| hours_present(s, h, n) < 72),
    ];
    for (label, keep) in &groups {
        let group: Vec<usize> = others
            .iter()
            .copied()
            .filter(|&n| keep(saved, hours, n))
            .collect();
        let count = |f: &dyn Fn(usize) -> bool| group.iter().filter(|&&n| f(n)).count();
        let by_nodes = count(&|n| issuers_with(&st.credited[n], MIN_WORK_DAYS) >= 2);
        let by_members = count(&|n| issuers_with(&st.member_credited[n], MIN_WORK_DAYS) >= 2);
        let vouched = count(&|n| st.vouchers[n] >= 2);
        let members = count(&|n| 2 * st.members_seen[n] as usize >= nodes - 1);
        let mut waits: Vec<f64> = group
            .iter()
            .filter_map(|&n| {
                st.member_from_hour
                    .get(&n)
                    .map(|&h| (h - joined_hour(saved, n)) as f64)
            })
            .collect();
        waits.sort_by(f64::total_cmp);
        let _ = writeln!(
            out,
            "| {label} | {} | {by_nodes} ({}) | {by_members} ({}) | {vouched} | {members} ({}) | {}, {} |",
            group.len(),
            pct(by_nodes, group.len()),
            pct(by_members, group.len()),
            pct(members, group.len()),
            show(quantile(&waits, 0.5)),
            show(quantile(&waits, 0.9)),
        );
    }
    let daily: Vec<String> = (0..)
        .map(|d: usize| 24 * d + 23)
        .take_while(|&h| h < st.members_by_hour.len())
        .chain(
            (st.members_by_hour.len() % 24 != 0)
                .then(|| st.members_by_hour.len().saturating_sub(1)),
        )
        .map(|h| {
            format!(
                "hour {h}: {} members, {} vouchers",
                st.members_by_hour[h],
                st.vouchers_by_hour.get(h).copied().unwrap_or(0)
            )
        })
        .collect();
    let _ = writeln!(
        out,
        "\nMembership as it grew: the subscribers besides the founding members most of about {MEMBERSHIP_SAMPLE} sampled nodes derive members, and the vouchers valid at Alice's node, at each day's last hour: {}.",
        daily.join("; ")
    );
}

fn reach_section(out: &mut String, saved: &Saved, hours: &[Hour]) {
    let _ = writeln!(out, "\n## New posts reach subscribers\n");
    let _ = writeln!(
        out,
        "Each file's holders {REACH_HOURS} hours after it was posted, among the subscribers that had joined before and were online all {REACH_HOURS} hours; those away for some of them are left out and counted apart. Beside it, the share that held it at the end of any of those hours: a file that came and went is in the second, not the first. Files posted too late for {REACH_HOURS} hours before the run ended aren't judged.\n"
    );
    let _ = writeln!(
        out,
        "| Day posted | Files judged | Share holding it: median | Lowest | Files at {:.0}% | Held at some hour's end: median / lowest | Subscribers judged a file (median) | Away some of the hours (median) |",
        100.0 * REACH_SHARE
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    let at = |hour: i64| {
        usize::try_from(hour)
            .ok()
            .and_then(|i| hours.get(i))
            .filter(|h| h.hour == hour)
    };
    let (mut judged, mut met) = (0, 0);
    let mut lowest: Option<(f64, usize)> = None;
    let last_day = saved
        .files
        .iter()
        .map(|f| f.posted_hour / 24)
        .max()
        .unwrap_or(-1);
    for day in 0..=last_day {
        let (mut shares, mut counted, mut apart) = (Vec::new(), Vec::new(), Vec::new());
        let mut came = Vec::new();
        for (f, file) in saved.files.iter().enumerate() {
            let p = file.posted_hour;
            if p < 0 || p / 24 != day {
                continue;
            }
            let window: Option<Vec<&Hour>> = (p..p + REACH_HOURS).map(at).collect();
            let Some(window) = window else {
                continue;
            };
            let end = window[window.len() - 1];
            let (mut of, mut held, mut away, mut once) = (0, 0, 0, 0);
            for (&n, c) in &saved.newcomers {
                if c.joined_hour >= p {
                    continue;
                }
                if window.iter().all(|h| h.online.contains(n)) {
                    of += 1;
                    held += usize::from(end.holders.get(f).is_some_and(|b| b.contains(n)));
                    once += usize::from(
                        window
                            .iter()
                            .any(|h| h.holders.get(f).is_some_and(|b| b.contains(n))),
                    );
                } else {
                    away += 1;
                }
            }
            if of == 0 {
                continue;
            }
            let share = held as f64 / of as f64;
            if day >= REACH_FROM_DAY {
                judged += 1;
                met += usize::from(share >= REACH_SHARE);
                if lowest.is_none_or(|(l, _)| share < l) {
                    lowest = Some((share, f));
                }
            }
            shares.push(share);
            came.push(once as f64 / of as f64);
            counted.push(of as f64);
            apart.push(away as f64);
        }
        if shares.is_empty() {
            continue;
        }
        for v in [&mut shares, &mut came, &mut counted, &mut apart] {
            v.sort_by(f64::total_cmp);
        }
        let _ = writeln!(
            out,
            "| {day} | {} | {:.1}% | {:.1}% | {} | {:.1}% / {:.1}% | {} | {} |",
            shares.len(),
            100.0 * quantile(&shares, 0.5).unwrap_or(0.0),
            100.0 * shares[0],
            shares.iter().filter(|&&x| x >= REACH_SHARE).count(),
            100.0 * quantile(&came, 0.5).unwrap_or(0.0),
            100.0 * came[0],
            show(quantile(&counted, 0.5)),
            show(quantile(&apart, 0.5)),
        );
    }
    let _ = writeln!(
        out,
        "\n- From day {REACH_FROM_DAY}, each new post's file held within {REACH_HOURS} hours by {:.0}% of the subscribers online for them: {met} of {judged} files ({}){}",
        100.0 * REACH_SHARE,
        mark_over(met == judged, judged),
        match lowest {
            Some((share, f)) => format!(
                ". The lowest: file {f}, posted at hour {}, {:.1}%",
                saved.files[f].posted_hour,
                100.0 * share
            ),
            None => String::new(),
        }
    );
}

/// Asks that fail stay under the old survey (4.6 as amended, part 1), and
/// what asking costs: failed asks a subscriber online a day against the
/// timed survey's questions, the subscriber with the most, and the day's
/// asks, connections, packets, bytes and CPU, a subscriber online.
fn asks_section(out: &mut String, saved: &Saved, hours: &[Hour], trial: bool) {
    let _ = writeln!(out, "\n## Asks that fail, and what asking costs\n");
    let _ = writeln!(
        out,
        "A failed ask: a source asked for a file that didn't send it, for whatever reason the file was wanted. Everything below is a day's, a subscriber online (subscriber-days online: their hours online over 24). Connections: those the downloads opened (a kept one isn't counted again), and attempts that couldn't connect; and the community protocol's (pulls, `have`, introductions, profiles, hosting, announcements). Connections, packets and bytes are every node's, Alice's and the sampling nodes' included; packets to a node away are what asking a node that isn't there costs. CPU is the harness process's, every node's together.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Subscriber-days online | Failed asks | Sources asked | Download connections: opened / couldn't connect | Community connections | Packets: all / to a node away | KiB: all / to a node away | CPU (s) |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let mut over = Vec::new();
    for c in day_costs(saved, hours) {
        let subs = c.subscriber_days.max(1.0);
        let each = |x: u64| x as f64 / subs;
        let failed = each(c.failed);
        if failed > FAILED_ASKS_A_DAY {
            over.push(c.day);
        }
        let _ = writeln!(
            out,
            "| {} | {:.0} | {:.0} | {:.0} | {:.1} / {:.1} | {:.1} | {:.0} / {:.0} | {:.0} / {:.1} | {:.2} |",
            c.day,
            subs,
            failed,
            each(c.sources_asked),
            each(c.connects),
            each(c.connects_failed),
            each(c.community_connections),
            each(c.packets),
            each(c.to_away),
            each(c.bytes) / 1024.0,
            each(c.to_away_bytes) / 1024.0,
            c.cpu_secs / subs,
        );
    }
    if !trial {
        let _ = writeln!(
            out,
            "\n- Each day, failed asks average at most {FAILED_ASKS_A_DAY:.0} a subscriber online: {}{}",
            mark_over(over.is_empty(), saved.days_seen.len()),
            if over.is_empty() {
                String::new()
            } else {
                format!(", over on day(s) {over:?}")
            }
        );
    }
    let cell = |a: &AskOutcomes| {
        format!(
            "{} / {} / {} / {}",
            a.not_held, a.unreachable, a.busy, a.failed
        )
    };
    for d in &saved.days_seen {
        if let Some(m) = &d.decisions.most_failed {
            let _ = writeln!(
                out,
                "- Day {}: the most failed asks, {} by {}: as not held / out of reach / busy / failed otherwise, for new posts' files {}, opened files {}, the first fill {}",
                d.day,
                asks_sum(&m.new) + asks_sum(&m.opened) + asks_sum(&m.fill),
                name(m.node),
                cell(&m.new),
                cell(&m.opened),
                cell(&m.fill)
            );
        }
    }
}

/// One day's asks and what they cost, every node together: part 1's "what
/// asking costs", and part 8's troll against the run as is.
#[derive(Debug, Clone, Copy, Default)]
pub struct DayCost {
    pub day: i64,
    /// Subscribers online, in days: their hours online over 24.
    pub subscriber_days: f64,
    /// Asks that didn't get the file, for whatever reason it was wanted.
    pub failed: u64,
    pub sources_asked: u64,
    /// Connections the downloads opened, attempts that couldn't connect,
    /// and the community protocol's.
    pub connects: u64,
    pub connects_failed: u64,
    pub community_connections: u64,
    /// The network's packets and bytes, all and to a node away.
    pub packets: u64,
    pub to_away: u64,
    pub bytes: u64,
    pub to_away_bytes: u64,
    /// The harness process's CPU time.
    pub cpu_secs: f64,
}

/// Each day's `DayCost`.
pub fn day_costs(saved: &Saved, hours: &[Hour]) -> Vec<DayCost> {
    let online = subscriber_days(hours);
    let diags = diag_by_day(hours);
    let mut cpu: BTreeMap<i64, f64> = BTreeMap::new();
    for h in hours {
        *cpu.entry(h.hour / 24).or_default() += h.cpu_secs;
    }
    let mut net_before = NetSeen::default();
    saved
        .days_seen
        .iter()
        .map(|d| {
            let diag = diags.get(&d.day).copied().unwrap_or_default();
            let f = diag.failures;
            let sent = d
                .sent
                .iter()
                .fold(CommunityTraffic::default(), |a, b| a.plus(b));
            let c = &diag.conns;
            let n = &d.net;
            let cost = DayCost {
                day: d.day,
                subscriber_days: online.get(&d.day).copied().unwrap_or(0.0),
                failed: asks_sum(&f.new) + asks_sum(&f.opened) + asks_sum(&f.fill),
                sources_asked: d.decisions.attempts as u64,
                connects: sent.connects,
                connects_failed: sent.connects_failed,
                community_connections: [
                    c.pull, c.have, c.referral, c.profile, c.hosting, c.announce,
                ]
                .iter()
                .map(|k| k.attempts)
                .sum(),
                packets: n.packets.saturating_sub(net_before.packets),
                to_away: n.to_away.saturating_sub(net_before.to_away),
                bytes: n.bytes.saturating_sub(net_before.bytes),
                to_away_bytes: n.to_away_bytes.saturating_sub(net_before.to_away_bytes),
                cpu_secs: cpu.get(&d.day).copied().unwrap_or(0.0),
            };
            net_before = *n;
            cost
        })
        .collect()
}

/// Viewing demand (4.6 as amended): files the owners opened, and what that
/// made the nodes fetch.
fn opens_section(out: &mut String, saved: &Saved) {
    if !saved.opens {
        return;
    }
    let _ = writeln!(out, "\n## Owners opening files\n");
    let _ = writeln!(
        out,
        "| Day | Opened: recent / older | Not opened: away / nothing old enough | Fetches started as opened (each try counted) | Whole files sent for it |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    for d in &saved.days_seen {
        let o = &d.decisions.opens;
        let _ = writeln!(
            out,
            "| {} | {} / {} | {} / {} | {} | {} |",
            d.day, o.recent, o.older, o.away, o.none, o.fetches, d.decisions.sends.opened
        );
    }
}

/// Each day's whole downloads, and what the nodes counted, together.
fn diag_by_day(hours: &[Hour]) -> BTreeMap<i64, CommunityDiag> {
    let mut days: BTreeMap<i64, CommunityDiag> = BTreeMap::new();
    for h in hours {
        let d = days.entry(h.hour / 24).or_default();
        *d = d.plus(&h.diag);
    }
    days
}

/// Each file's reachable copies other than Alice's, `after` hours after it
/// was posted; None if the run ended first.
fn copies_after(saved: &Saved, hours: &[Hour], after: i64) -> Vec<f64> {
    let mut v: Vec<f64> = saved
        .files
        .iter()
        .enumerate()
        .filter_map(|(f, file)| {
            let at = file.posted_hour + after;
            hours
                .iter()
                .find(|h| h.hour == at)
                .map(|h| copies(h, f).0 as f64)
        })
        .collect();
    v.sort_by(f64::total_cmp);
    v
}

/// ADR 0051's measures (`docs/decisions/0051-...`): what the downloads did,
/// the states and deferrals the nodes met, and how new files spread.
fn scarcity_section(out: &mut String, saved: &Saved, hours: &[Hour]) {
    if saved.counting {
        let _ = writeln!(
            out,
            "\n## Scarcity (ADR 0051), variant {}, joining ended by day {}\n",
            if saved.scarcity.is_empty() {
                "A".into()
            } else {
                saved.scarcity.to_uppercase()
            },
            saved.join_days
        );
    } else {
        let _ = writeln!(
            out,
            "\n## Ordinary distribution, nobody's copies counted (ADR 0047, amended 2026-12-10), joining ended by day {}\n",
            saved.join_days
        );
    }
    let _ = writeln!(
        out,
        "Downloads are useful when fewer than {TARGET} other nodes held the file online at the last hour's end. Picks are files planned to fetch, by the holders online other than the picker then.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Picks | Of files with < {TARGET} holders online | Picked again that day | Fetches started | Done | Failed | Downloads useful | Unneeded | Sources that didn't send |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let days = diag_by_day(hours);
    for d in &saved.days_seen {
        let x = &d.decisions;
        let p = &x.picks_seen;
        let few = p.by_holders[0] + p.by_holders[1];
        let again: usize = p.again_by_holders.iter().sum();
        let f = days.get(&d.day).map(|c| c.fetches).unwrap_or_default();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            d.day,
            x.fetches,
            few,
            again,
            f.started,
            f.done,
            f.failed,
            x.downloads_useful,
            x.downloads_unneeded,
            x.attempts_failed.values().sum::<usize>()
        );
    }
    if saved.counting {
        states_table(out, &days);
    } else {
        distribution_table(out, &days);
        failures_section(out, saved, hours, &days);
        room_section(out, saved, hours, &days);
        spread_section(out, saved, hours);
    }
    let at6 = copies_after(saved, hours, 6);
    let at24 = copies_after(saved, hours, 24);
    let _ = writeln!(
        out,
        "\n- New files' reachable copies other than Alice's, 6 hours after posting: median {}, 10th percentile {} ({} files); 24 hours after: median {}, 10th {} ({} files)",
        show(quantile(&at6, 0.5)),
        show(quantile(&at6, 0.1)),
        at6.len(),
        show(quantile(&at24, 0.5)),
        show(quantile(&at24, 0.1)),
        at24.len()
    );
    late::section(out, &saved.late, &saved.files, hours, states_kept(saved));
}

/// The states the nodes met, by day: kept while they count copies.
fn states_table(out: &mut String, days: &BTreeMap<i64, CommunityDiag>) {
    let _ = writeln!(
        out,
        "\nFiles the nodes lacked, by state, in file-rounds; deferrals and their ends; checks by what they were for (variant A keeps none of these).\n"
    );
    let _ = writeln!(
        out,
        "| Day | Enough | Investigate | To copy | Unknown | Eligible, no holder | Aged | Early | Deferrals begun | Eligible: to copy / waited | Closed: confirmed / held / gone | Checks: investigate / expiring / other | Not hosting (fresh) | Partial | Unreachable kept |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for (day, c) in days {
        let k = &c.scarcity;
        let _ = writeln!(
            out,
            "| {day} | {} | {} | {} | {} | {} | {} | {} | {} | {} / {} | {} / {} / {} | {} / {} / {} | {} ({}) | {} | {} |",
            k.enough,
            k.investigate,
            k.to_copy,
            k.unknown,
            k.eligible_no_holder,
            k.aged,
            k.early,
            k.deferrals_begun,
            k.eligible_to_copy,
            k.eligible_waited,
            k.closed_confirmed,
            k.closed_held,
            k.closed_gone,
            k.checks_investigate,
            k.checks_expiring,
            k.checks_other,
            k.not_hosting,
            k.not_hosting_fresh,
            k.partial,
            k.unreachable_kept
        );
    }
}

/// Ordinary distribution's transfers by cause, by day (ADR 0047, amended
/// 2026-12-10): files of new posts fetched before anyone looked, apart
/// from files their owners opened, and copies let go for room.
fn distribution_table(out: &mut String, days: &BTreeMap<i64, CommunityDiag>) {
    let _ = writeln!(
        out,
        "\nTransfers by cause: files of new posts, fetched before anyone looks at them; files newcomers' first fills found; and files owners opened. Picked, fetched from another node, and MB fetched. Copies let go at once for a wanted file's room, and wanted files no copy could go for.\n"
    );
    let _ = writeln!(
        out,
        "| Day | New: picked / fetched / MB | First fill: picked / fetched / MB | Opened: picked / fetched / MB | Let go for room (MB) | No room |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    let mb = |b: u64| b as f64 / (1u64 << 20) as f64;
    for (day, c) in days {
        let d = &c.distribution;
        let _ = writeln!(
            out,
            "| {day} | {} / {} / {:.0} | {} / {} / {:.0} | {} / {} / {:.0} | {} ({:.0}) | {} |",
            d.new_picked,
            d.new_done,
            mb(d.new_bytes),
            d.fill_picked,
            d.fill_done,
            mb(d.fill_bytes),
            d.opened_picked,
            d.opened_done,
            mb(d.opened_bytes),
            d.turned_over,
            mb(d.turned_over_bytes),
            d.no_room
        );
    }
    let all = days
        .values()
        .fold(CommunityDiag::default(), |a, c| a.plus(c));
    let f = all.fills;
    let ended = f.ended_full + f.ended_covered + f.ended_deadline;
    let _ = writeln!(
        out,
        "\n- First fills: {} begun, {} ended ({} full, {} every file asked about, {} out of time), after {:.1} hours online on average. {} `have` questions, {} answered, about {} files, {} said held. At their ends they knew {} files ({} held by none of the peers asked, {} by one) and left {} unknown.",
        f.begun,
        ended,
        f.ended_full,
        f.ended_covered,
        f.ended_deadline,
        f.online_ms as f64 / 3_600_000.0 / ended.max(1) as f64,
        f.asked,
        f.answered,
        f.files_asked,
        f.files_held,
        f.known,
        f.held_by_none,
        f.held_by_one,
        f.unknown
    );
    let p = all.profiles;
    let a = all.selection.author;
    let _ = writeln!(
        out,
        "- Authors' profiles (ADR 0047 item 5): {} `profiles` questions about {} authors, {} answered with {} profiles: {} kept, {} no newer than one held, {} refused. {} answered for others, {} profiles given, {} given none as not from a bound community media endpoint. Authors' nodes offered as sources {} times; {} attempts sent {} files, {} couldn't be reached, and {} authors' profiles went stale for it.",
        p.asked,
        p.authors_asked,
        p.answered,
        p.received,
        p.taken,
        p.not_newer,
        p.refused,
        p.served_asks,
        p.served,
        p.unbound,
        all.selection.offered_author,
        super::selection::attempts(&a),
        a.completed,
        a.unreachable,
        p.stale
    );
    let h = all.hosting;
    let n = all.selection.named;
    let _ = writeln!(
        out,
        "- Hosting notifications (ADR 0047, part E). Sent by subscribers: {} queued ({} dropped as the queue was full), {} sent, {} answered, {} kept by the author's node, {} tried again; dropped as no longer held {}, with no author's profile in time {}, after the last try {}; {} waits for a profile. At the author's node: {} received, {} given nothing as not from a bound media endpoint and {} as not the owner's file; {} announcers new and {} announced again; piece checks {} passed, {} failed, {} deferred; {} announcements expired, {} of them never checked. `who_hosts`: {} made due by a busy author, {} asked, {} answered with {} names, {} failed; the author's node answered {} with {} names, {} refused, {} names held back by the day's limits. Named hosts offered as sources {} times; {} attempts sent {} files, {} no longer held it, {} couldn't be reached, {} busy.",
        h.queued,
        h.queue_full,
        h.sent,
        h.answered,
        h.kept,
        h.retried,
        h.not_held,
        h.no_profile,
        h.out_of_tries,
        h.profile_waits,
        h.received,
        h.unbound,
        h.not_own,
        h.announcers_new,
        h.announcers_renewed,
        h.checks_passed,
        h.checks_failed,
        h.checks_deferred,
        h.expired,
        h.expired_unchecked,
        h.who_hosts_due,
        h.who_hosts_asked,
        h.who_hosts_answered,
        h.names_received,
        h.who_hosts_failed,
        h.who_hosts_served,
        h.names_given,
        h.who_hosts_refused,
        h.names_held_back,
        all.selection.offered_named,
        super::selection::attempts(&n),
        n.completed,
        n.not_hosting,
        n.unreachable,
        n.busy
    );
}

/// Holders announce and its variants (ADR 0047, amended 2026-12-13): what
/// every node counted, over the run.
fn spread_section(out: &mut String, saved: &Saved, hours: &[Hour]) {
    let all = hours
        .iter()
        .fold(CommunityDiag::default(), |a, h| a.plus(&h.diag));
    let a = all.announcements;
    let _ = writeln!(
        out,
        "\n- Holders announce ({}). As holders: {} files queued and {} of the author's ({} past the queue's bound); {} announced, {} with no peer to tell; {} messages naming {} files, {} failed; {} peers told first for a note. As receivers: {} messages naming {} files; dropped {} as unbound, {} as not subscribed, {} from a sender not an established peer (an introduction then); {} files past a sender's hour, {} past the community's, {} past the node's. Taken: {} new sources, {} again, {} of files held already, {} past the bounds on sources, {} not wanted. Posts not seen yet: {} kept, {} past the bound, {} matched later, {} expired; {} pulls brought forward ({} refused by the hour's limits), {} answered and {} failed. Busy waits ended by a new source {}, {} past the day's 4; waits after a no ended by an announcement {}.",
        saved.spread.describe(),
        a.queued,
        a.queued_author,
        a.queue_full,
        a.files_announced,
        a.no_peer,
        a.messages,
        a.files_named,
        a.messages_failed,
        a.noted_first,
        a.received,
        a.files_received,
        a.unbound,
        a.not_subscribed,
        a.unknown_sender,
        a.sender_limit,
        a.community_limit,
        a.node_limit,
        a.taken,
        a.renewed,
        a.already_held,
        a.sources_full,
        a.not_wanted,
        a.unseen,
        a.unseen_full,
        a.unseen_matched,
        a.unseen_expired,
        a.pulls_forward,
        a.pulls_forward_refused,
        a.pulls_forward_answered,
        a.pulls_forward_failed,
        a.busy_waits_ended,
        a.busy_wait_ends_spent,
        a.unheld_ended
    );
    let _ = writeln!(
        out,
        "- Recovery: {} questions, {} unanswered, naming {} files; {} said held (each taken as an announced source above), {} not; {} rounds with files due and no peer pulled to ask. Notes: {} files noted for askers, {} pushed out by the bounds.",
        a.recovery_questions,
        a.recovery_failed,
        a.recovery_files_asked,
        a.recovery_held,
        a.recovery_not_held,
        a.recovery_unasked,
        a.notes_kept,
        a.notes_dropped
    );
    let _ = writeln!(
        out,
        "- Files owners opened that only their authors' nodes were known to hold (amended 2026-12-17): {} questions from viewing endpoints for opened files, {} unanswered, naming {} files; {} said held (each a claimed source), {} not; {} rounds with such files and no peer that could be asked.",
        a.opened_questions,
        a.opened_failed,
        a.opened_files_asked,
        a.opened_held,
        a.opened_not_held,
        a.opened_unasked
    );
    if saved.spread.recover_early {
        let _ = writeln!(
            out,
            "- Peer recovery (amended 2026-12-13, second, part 4): {} of the questions named a file brought forward, {} such files in all; {} of them said held.",
            a.recovery_early, a.recovery_early_files, a.recovery_early_held
        );
    }
    if saved.spread.author_assist {
        let x = all.assist;
        let n = all.selection.named;
        let _ = writeln!(
            out,
            "- The author's help (amended 2026-12-13, second, part 5). At authors' nodes: piece checks of new posts' files' copies {} with fewer than 3 checked holders, {} with fewer than 16, {} of others; `who_hosts` about new posts' files answered {}: {} with no checked holder, {} naming one ({} another than the asker had been named that day), {} naming nobody as every one of the day's set had been named to the asker, {} as the day's record was full. At the nodes about to ask an author's node for a file: {} asked first, {} answered ({} naming nobody) with {} names, {} failed; not asked: {} as the file's 2 a day were used, {} as one went less than a round ago, {} past the round's 4, {} as recovery hadn't asked about the file yet. Named hosts offered as sources {} times (part E's names too); {} attempts sent {} files, {} no longer held it, {} couldn't be reached, {} busy. Notifications queued to go at once: {}.",
            x.checks_first,
            x.checks_more,
            x.checks_rest,
            x.served,
            x.none_checked,
            x.named,
            x.named_another,
            x.none_left,
            x.record_full,
            x.asked,
            x.answered,
            x.answered_empty,
            x.names_received,
            x.failed,
            x.day_used,
            x.same_round,
            x.round_full,
            x.waits_recovery,
            all.selection.offered_named,
            super::selection::attempts(&n),
            n.completed,
            n.not_hosting,
            n.unreachable,
            n.busy,
            x.prompt_notes
        );
    }
    let sent = |t: fn(&Hour) -> &CommunityTraffic| {
        hours
            .iter()
            .fold(CommunityTraffic::default(), |a, h| a.plus(t(h)))
    };
    let (every, alice) = (sent(|h| &h.sent), sent(|h| &h.alice_sent));
    let r = all.route;
    let _ = writeln!(
        out,
        "- The route community files are fetched by (ADR 0047, 2026-12-14): {}. Viewing endpoints leased for automatic distribution's fetches {}, for files opened {}; {} waited for one of a node's 4 to be free, {:.1} s in all, the longest {:.1} s; {} couldn't be made, {} gave up waiting at the download's deadline. Viewing endpoints made, for pulls and `have` too: {}. Connections the downloads opened {}, and couldn't make {}.",
        if saved.spread.from_media {
            "from each node's media endpoint, as before the correction"
        } else {
            "from viewing endpoints, automatic distribution's apart from opened files'"
        },
        r.leased_automatic,
        r.leased_opened,
        r.waited,
        r.wait_ms as f64 / 1000.0,
        r.most_wait_ms as f64 / 1000.0,
        r.failed,
        r.asked
            .saturating_sub(r.leased_automatic + r.leased_opened + r.failed),
        r.endpoints_made,
        every.connects,
        every.connects_failed
    );
    refusals_line(
        out,
        "Every node's server",
        &every.refusals,
        Some(all.busy.refused_connections),
    );
    refusals_line(out, "Alice's node's", &alice.refusals, None);
    let _ = writeln!(
        out,
        "- A holder's own first spread, every node's: {} strangers' requests taken in it, {} refused as past its copies.",
        every.holder_spread_taken, every.holder_spread_over_copies
    );
    let s = all.selection;
    let _ = writeln!(
        out,
        "- Announced sources offered {} times; {} attempts sent {} files.",
        s.offered_announced,
        super::selection::attempts(&s.announced),
        s.announced.completed
    );
    first_known(out, saved);
    spread_table(out, saved, hours);
    post_life_section(out, saved, hours);
}

/// Why a server refused files as busy, and what it had free then (ADR
/// 0047, 2026-12-14: the capped route's cost, a diagnostic); with the
/// connections strangers were refused at once, if given.
fn refusals_line(out: &mut String, whose: &str, r: &Refusals, connections: Option<u64>) {
    let waits = r.after_wait();
    let mean = |sum: u64, n: u64| {
        if n == 0 {
            "–".to_string()
        } else {
            format!("{:.1}", sum as f64 / n as f64)
        }
    };
    let upload = if r.wait_cap_bytes == 0 {
        String::new()
    } else {
        format!(
            " The upload cap let out {} of what it could during those waits, at least 90% of it in {} of them; {:.0} MiB in all.",
            pct(r.wait_sent_bytes as usize, r.wait_cap_bytes as usize),
            r.upload_full,
            r.paced_bytes as f64 / (1024.0 * 1024.0)
        )
    };
    let connections = connections.map_or(String::new(), |c| {
        format!(" Strangers' connections refused at once: {c}.")
    });
    let _ = writeln!(
        out,
        "- Busy refusals by cause, a diagnostic (2026-12-14). {whose}: {} at once as past the file's copies for the hour; {waits} after waiting for places, by the limit still full: the asker's own {}, small files' {}, the strangers' half {}, all the places {}. At those, on average {} places free of all, {} of the strangers', {} kept for a part's next request.{upload} Places kept for a part's next request: {} taken by it, {} given back unused. Requests that waited and got places: {}, {} s each on average. The peers table written for serving: {} times, {} for an endpoint it had no row for, {:.1} s in all.{connections}",
        r.file_copies,
        r.per_asker,
        r.small,
        r.strangers,
        r.all,
        mean(r.free_all, waits),
        mean(r.free_strangers, waits),
        mean(r.kept, waits),
        r.kept_taken,
        r.kept_unused,
        r.waited,
        mean(r.waited_ms, r.waited * 1000),
        r.peer_writes,
        r.peer_writes_new,
        r.peer_write_us as f64 / 1e6
    );
}

/// Each post over its life (ADR 0047, the second amendment of 2026-12-13,
/// what's measured): its author's node's part of its copies at each stage
/// of its life, and with the author's help by the holders it had checked;
/// the copies to fetches that knew another holder; and how soon it reached
/// half, and 95%, of the subscribers. Over the posts with a day left in
/// the run, Alice's apart from the other authors'.
fn post_life_section(out: &mut String, saved: &Saved, hours: &[Hour]) {
    if saved.post_life.is_empty() {
        return;
    }
    let last = hours.iter().map(|h| h.hour).max().unwrap_or(0);
    let groups: [(&str, Vec<usize>); 2] = [true, false].map(|alices| {
        let posts = saved
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                (f.author == ALICE) == alices
                    && !f.case_only
                    && f.posted_hour >= 0
                    && f.posted_hour + 24 <= last
            })
            .map(|(i, _)| i)
            .collect();
        (if alices { "Alice's" } else { "Other authors'" }, posts)
    });
    let lives = |posts: &[usize]| -> Vec<PostLife> {
        posts
            .iter()
            .map(|f| saved.post_life.get(f).cloned().unwrap_or_default())
            .collect()
    };
    let part = |author: u32, all: u32| {
        format!("{author} of {all} ({})", pct(author as usize, all as usize))
    };
    let _ = writeln!(
        out,
        "\nEach post over its life, the posts with a day left in the run: its author's node's whole copies of it to subscribers, of all the copies of it, by its age when they came in.\n"
    );
    let _ = writeln!(
        out,
        "| Posts | First half hour | To 3 hours | To a day | After | Copies to fetches that knew another holder |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    for (name, posts) in &groups {
        let lives = lives(posts);
        let mut author = [0u32; LIFE_STAGES];
        let mut all = [0u32; LIFE_STAGES];
        let mut known = 0;
        for l in &lives {
            for i in 0..LIFE_STAGES {
                author[i] += l.author[i];
                all[i] += l.all[i];
            }
            known += l.author_known_other;
        }
        let total: u32 = author.iter().sum();
        let _ = writeln!(
            out,
            "| {name}, {} | {} | {} | {} | {} | {} |",
            posts.len(),
            part(author[0], all[0]),
            part(author[1], all[1]),
            part(author[2], all[2]),
            part(author[3], all[3]),
            part(known, total)
        );
    }
    // With the author's help: by the holders its node had checked then.
    if saved
        .post_life
        .values()
        .any(|l| l.checked_3_min.is_some() || l.all_by_checked[1..].iter().any(|&c| c > 0))
    {
        let _ = writeln!(
            out,
            "\nWith the author's help, the same copies by the holders' copies its author's node had checked and passed when they came in; and the minutes from the post until it had 3, and 16, median and 90th percentile, with the posts that never had them.\n"
        );
        let _ = writeln!(
            out,
            "| Posts | Fewer than 3 checked | 3 to 15 | 16 or more | To 3 checked | To 16 checked |"
        );
        let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
        for (name, posts) in &groups {
            let lives = lives(posts);
            let mut author = [0u32; 3];
            let mut all = [0u32; 3];
            for l in &lives {
                for i in 0..3 {
                    author[i] += l.author_by_checked[i];
                    all[i] += l.all_by_checked[i];
                }
            }
            let _ = writeln!(
                out,
                "| {name}, {} | {} | {} | {} | {} | {} |",
                posts.len(),
                part(author[0], all[0]),
                part(author[1], all[1]),
                part(author[2], all[2]),
                minutes_quantiles(lives.iter().map(|l| l.checked_3_min)),
                minutes_quantiles(lives.iter().map(|l| l.checked_16_min))
            );
        }
    }
    // Part 8's worlds: how soon each post reached the subscribers.
    if saved.fails.is_some() {
        let _ = writeln!(
            out,
            "\nMinutes from each post until half, and 95%, of the subscribers online that had joined before it held it (its author apart), at a round's end: median and 90th percentile, with the posts that never got there. A post no subscriber had joined before is left out.\n"
        );
        let _ = writeln!(out, "| Posts | To half | To 95% |");
        let _ = writeln!(out, "| --- | --- | --- |");
        for (name, posts) in &groups {
            let lives: Vec<PostLife> = lives(posts)
                .into_iter()
                .filter(|l| l.had_subscribers)
                .collect();
            let _ = writeln!(
                out,
                "| {name}, {} | {} | {} |",
                lives.len(),
                minutes_quantiles(lives.iter().map(|l| l.half_min)),
                minutes_quantiles(lives.iter().map(|l| l.most_min))
            );
        }
    }
}

/// The median and 90th percentile of the minutes some posts took, and how
/// many never got there: "–" of none.
fn minutes_quantiles(minutes: impl Iterator<Item = Option<u32>>) -> String {
    let (mut got, mut never) = (Vec::new(), 0usize);
    for m in minutes {
        match m {
            Some(m) => got.push(f64::from(m)),
            None => never += 1,
        }
    }
    got.sort_by(f64::total_cmp);
    let q = |p: f64| quantile(&got, p).map_or("–".to_string(), |v| format!("{v:.0}"));
    let mut text = format!("{} and {}", q(0.5), q(0.9));
    if never > 0 {
        let _ = write!(text, "; {never} never");
    }
    text
}

/// How soon a subscriber first tried a known source for a new post, other
/// than its author's node.
fn first_known(out: &mut String, saved: &Saved) {
    if saved.first_known.is_empty() {
        return;
    }
    let mut minutes: Vec<f64> = saved
        .first_known
        .iter()
        .map(|(m, _)| f64::from(*m))
        .collect();
    minutes.sort_by(f64::total_cmp);
    let mut by_tier: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, t) in &saved.first_known {
        *by_tier.entry(t.as_str()).or_default() += 1;
    }
    let q = |p: f64| quantile(&minutes, p).map_or("-".to_string(), |v| format!("{v:.0}"));
    let _ = writeln!(
        out,
        "- First known sources: {} times a subscriber's node first tried a known source for a new post other than its author's node (confirmed, claimed, announced or named), within {FIRST_KNOWN_HOURS} hours of the post: {} minutes after it at the median, {} at the 90th percentile. That source was {}.",
        minutes.len(),
        q(0.5),
        q(0.9),
        by_tier
            .iter()
            .map(|(t, n)| format!("{} {n} times", t.to_lowercase()))
            .collect::<Vec<_>>()
            .join(", ")
    );
}

/// How each new post spread over its first hours: the whole copies its
/// author's node sent subscribers by half hour, over the posts with the
/// whole 6 hours in the run; and the share of subscribers online holding
/// it at each hour's end, the median and 10th percentile over those posts.
fn spread_table(out: &mut String, saved: &Saved, hours: &[Hour]) {
    let last = hours.iter().map(|h| h.hour).max().unwrap_or(0);
    let posts: Vec<usize> = saved
        .files
        .iter()
        .enumerate()
        .filter(|(_, f)| f.posted_hour >= 0 && f.posted_hour + 6 <= last)
        .map(|(i, _)| i)
        .collect();
    if posts.is_empty() || saved.author_copies.is_empty() {
        return;
    }
    let _ = writeln!(
        out,
        "\nThe first hours of the {} posts with 6 hours left in the run. The author's node's whole copies to subscribers by half hour since posting, together and the most for one post; then the share of subscribers online holding a post at the end of each hour after its own (its posting hour is hour 0), median and 10th percentile over the posts.\n",
        posts.len()
    );
    let _ = writeln!(
        out,
        "| Half hour | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let mut together = [0u64; SPREAD_HALF_HOURS];
    let mut most = [0u32; SPREAD_HALF_HOURS];
    for f in &posts {
        if let Some(v) = saved.author_copies.get(f) {
            for (i, c) in v.iter().take(SPREAD_HALF_HOURS).enumerate() {
                together[i] += u64::from(*c);
                most[i] = most[i].max(*c);
            }
        }
    }
    let row = |v: Vec<String>| v.join(" | ");
    let _ = writeln!(
        out,
        "| Copies, together | {} |",
        row(together.iter().map(u64::to_string).collect())
    );
    let _ = writeln!(
        out,
        "| Copies, most for one post | {} |",
        row(most.iter().map(u32::to_string).collect())
    );
    let _ = writeln!(out, "\n| Hour after | 0 | 1 | 2 | 3 | 4 | 5 | 6 |");
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    let mut medians = Vec::new();
    let mut tenths = Vec::new();
    for k in 0..=6 {
        let mut shares: Vec<f64> = posts
            .iter()
            .filter_map(|&f| {
                let h = hours
                    .iter()
                    .find(|h| h.hour == saved.files[f].posted_hour + k)?;
                let author = saved.files[f].author;
                let online = h.online.iter().filter(|&m| m != author).count();
                let held = h
                    .holders
                    .get(f)?
                    .and(&h.online)
                    .iter()
                    .filter(|&m| m != author)
                    .count();
                (online > 0).then(|| held as f64 / online as f64)
            })
            .collect();
        shares.sort_by(f64::total_cmp);
        let pct =
            |q: f64| quantile(&shares, q).map_or("-".to_string(), |v| format!("{:.0}%", v * 100.0));
        medians.push(pct(0.5));
        tenths.push(pct(0.1));
    }
    let _ = writeln!(out, "| Held, median | {} |", row(medians));
    let _ = writeln!(out, "| Held, 10th percentile | {} |", row(tenths));
}

/// Room, records and waits (ADR 0047, amended 2026-12-11), by day: what
/// copies were let go for, and whether the files they made room for came;
/// records passed over and the owner's own refused; subscriptions behind on
/// their records; stopped transfers' parts; and the file's own wait.
fn room_section(
    out: &mut String,
    saved: &Saved,
    hours: &[Hour],
    days: &BTreeMap<i64, CommunityDiag>,
) {
    let _ = writeln!(
        out,
        "\n### Room, records and waits (ADR 0047, amended 2026-12-11)\n"
    );
    match saved.waits {
        Some(w) => {
            let _ = writeln!(
                out,
                "A fetch asks at most {} sources. A file waits {} minutes after a fetch that brought nothing, doubled after each up to {} minutes. A new post's file known to exist gets {} short source waits of {} minutes. A part is stalled after {} minutes with no new bytes.{}\n",
                w.cycle_sources,
                w.file_wait_mins,
                w.file_wait_cap_mins,
                w.short_waits,
                w.short_wait_mins,
                w.part_stall_mins,
                match saved.author_quota_mb {
                    0 => String::new(),
                    mb => format!(" The authors' and Tom's community budget: {mb} MB."),
                }
            );
        }
        None => {
            let _ = writeln!(out, "A run from before the file's own wait.\n");
        }
    }
    let _ = writeln!(
        out,
        "Copies let go for a record's room, or for a wanted file's by why it was wanted, and those whose file came that day: fetched, or here already whole as a copy let go but not yet collected, held again with no source asked. Records passed over for room, and the owner's own refused. Subscriptions behind on their records at the day's last hour, and the most in any hour. Wanted files no copy could go for. Parts of stopped transfers kept, and let go with their MB. Fetches cut to the cycle's sources; fetches that brought nothing, those of them that waited for a known source's busy delay instead (amended 2026-12-12), and picks passed over as the file waited; sources first counted as evidence, and the waits they ended; short waits.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Let go for: record / new / opened / fill / other | Their file came | Records passed over (own refused) | Behind: day's end / most | No room | Parts kept / let go (MB) | Cycles cut | Files waited / for a busy source / picks passed over | Evidence / waits ended | Short waits |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let mut behind: BTreeMap<i64, (usize, usize)> = BTreeMap::new();
    for h in hours {
        let b = behind.entry(h.hour / 24).or_default();
        *b = (h.behind, b.1.max(h.behind));
    }
    let mb = |b: u64| b as f64 / (1u64 << 20) as f64;
    for d in &saved.days_seen {
        let c = days.get(&d.day).copied().unwrap_or_default();
        let (x, f) = (&c.distribution, &c.failures);
        let g = &d.decisions.let_go_for;
        let (end, most) = behind.get(&d.day).copied().unwrap_or_default();
        let _ = writeln!(
            out,
            "| {} | {} / {} / {} / {} / {} | {} | {} ({}) | {end} / {most} | {} | {} / {} ({:.0}) | {} | {} / {} / {} | {} / {} | {} |",
            d.day,
            g.record,
            g.new,
            g.opened,
            g.fill,
            g.other,
            g.came,
            x.records_passed_over,
            x.own_refused,
            x.no_room,
            x.parts_kept,
            x.parts_let_go,
            mb(x.parts_let_go_bytes),
            f.cycles_cut,
            f.file_waits_begun,
            f.waited_for_busy,
            f.files_waiting,
            f.evidence,
            f.file_waits_ended,
            f.short_waits
        );
    }
    let all = days
        .values()
        .fold(CommunityDiag::default(), |a, c| a.plus(c));
    let x = all.distribution;
    let hours_behind = hours.iter().filter(|h| h.behind > 0).count();
    let _ = writeln!(
        out,
        "\n- Copies let go for records: {} ({:.0} MB). Copies let go for wanted files that hadn't come by the run's end: {}. Hours with a subscription behind: {} of {}.",
        x.for_records,
        mb(x.for_records_bytes),
        saved.let_go_waiting,
        hours_behind,
        hours.len()
    );
    // Hours from before the room split was kept have none.
    if hours.iter().all(|h| h.room.share == 0) {
        return;
    }
    let _ = writeln!(
        out,
        "\nA subscriber's room for the community at each day's last hour, in MB, each part the median of the subscribers' (ADR 0047, amended 2026-12-12): the room; its records, and the vouchers among them; the files the owner opened that keep their place, within half the room left for media, and those past it, which go as ordinary copies; automatic copies; parts of stopped transfers.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Room | Records (vouchers) | Opened: in place / past it | Automatic | Parts |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    let mut last: BTreeMap<i64, &RoomSplit> = BTreeMap::new();
    for h in hours {
        last.insert(h.hour / 24, &h.room);
    }
    for (day, r) in last {
        let _ = writeln!(
            out,
            "| {day} | {:.1} | {:.1} ({:.1}) | {:.1} / {:.1} | {:.1} | {:.1} |",
            mb(r.share),
            mb(r.records),
            mb(r.vouchers),
            mb(r.opened),
            mb(r.opened_past),
            mb(r.automatic),
            mb(r.parts)
        );
    }
}

/// Part F's measures (ADR 0047, the second review): failed asks a node a
/// day, by why the file was wanted and how each ended, against the timed
/// survey's 1,100 or so questions; the growing wait and the files that
/// failed; sends by why the fetching node wanted them; and what last
/// counted as the use of the copies turnover let go and of those kept.
fn failures_section(
    out: &mut String,
    saved: &Saved,
    hours: &[Hour],
    days: &BTreeMap<i64, CommunityDiag>,
) {
    let _ = writeln!(
        out,
        "\n### Asks that fail, and what transfers are for (part F)\n\nFailed asks: sources asked for a file that didn't send it, by why the file was wanted, each as not held / out of reach / busy / failed otherwise, a subscriber online a day (the timed survey asked about 1,100 questions a node a day). Sends: whole files sent, by why the fetching node wanted them.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Failed asks a subscriber | New | Opened | First fill | Files failed (again) | Recovered (mean h) | Guard rounds / picks | Sends: new / opened / fill / other (Alice's) | Let go, last used: opened / came / sent for viewing / sent automatically / unknown |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let asks = |a: &AskOutcomes| {
        format!(
            "{} / {} / {} / {}",
            a.not_held, a.unreachable, a.busy, a.failed
        )
    };
    let sum = asks_sum;
    let online = subscriber_days(hours);
    for d in &saved.days_seen {
        let f = days.get(&d.day).map(|c| c.failures).unwrap_or_default();
        let all = sum(&f.new) + sum(&f.opened) + sum(&f.fill);
        let x = &d.decisions;
        let (s, g) = (&x.sends, &x.let_go);
        let _ = writeln!(
            out,
            "| {} | {:.0} | {} | {} | {} | {} ({}) | {} ({:.1}) | {} / {} | {} / {} / {} / {} ({}) | {} / {} / {} / {} / {} |",
            d.day,
            all as f64 / online.get(&d.day).copied().unwrap_or(0.0).max(1.0),
            asks(&f.new),
            asks(&f.opened),
            asks(&f.fill),
            f.files_failed,
            f.files_failed_again,
            f.recovered,
            f.recovered_ms as f64 / 3_600_000.0 / f.recovered.max(1) as f64,
            f.guard_rounds,
            f.guard_picks,
            s.new,
            s.opened,
            s.fill,
            s.other,
            s.by_author,
            g.opened,
            g.came,
            g.sent_viewing,
            g.sent_automatic,
            g.unknown
        );
    }
    let all = days
        .values()
        .fold(CommunityDiag::default(), |a, c| a.plus(c));
    let f = all.failures;
    let _ = writeln!(
        out,
        "\n- The growing wait: {} first waits (2 h), {} second (4 h), {} third or later (8 h), {} words while waiting. Waits ended early by a claim {}, a checked piece {}, the author's node naming the source {}, the author back {}. Failed files put back in place by a claim {}, by a name {}; {} rounds had failed files waiting, {} of them the guard's, {} with no failed file it could pick; {} failed files picked in their place. Recovered: {}, the longest {:.1} h after its first failure.",
        f.waits_first,
        f.waits_second,
        f.waits_longest,
        f.waits_again,
        f.ended_claim,
        f.ended_confirmed,
        f.ended_named,
        f.ended_author_back,
        f.lifted_claim,
        f.lifted_named,
        f.rounds_waiting,
        f.guard_rounds,
        f.guard_none,
        f.failed_picked,
        f.recovered,
        f.recovered_most_ms as f64 / 3_600_000.0
    );
    let k = &saved.kept_at_end;
    let automatic = k.came + k.sent_automatic;
    let _ = writeln!(
        out,
        "- What keeps a copy: of the {} subscribers' copies held at the end, last used as the owner opened it {}, as they came {}, sent for someone's viewing {}, sent for someone's automatic fetch {}, unknown {}; kept by automatic fetches alone: {} ({:.0}%).{}",
        k.total(),
        k.opened,
        k.came,
        k.sent_viewing,
        k.sent_automatic,
        k.unknown,
        automatic,
        100.0 * automatic as f64 / k.total().max(1) as f64,
        if saved.opens {
            ""
        } else {
            " This run's owners opened no files, so no copy is last used as its owner opened it, and none sent for viewing."
        }
    );
}

/// Whether the run's nodes kept ADR 0051's states: variants B to E.
fn states_kept(saved: &Saved) -> bool {
    !saved.scarcity.is_empty() && saved.scarcity != "a"
}

/// The headline numbers for `compare`.
fn key(saved: &Saved, hours: &[Hour]) -> Key {
    let variant: Scarcity = saved.scarcity.parse().unwrap_or_default();
    let mut label = label(variant, saved.seed);
    if saved.join_days != 3 {
        label.push_str(&format!(", joined by day {}", saved.join_days));
    }
    if saved.room_files != 1 {
        label.push_str(&format!(", room for {} files", saved.room_files));
    }
    if saved.file_copies != 0 {
        label.push_str(&format!(", {} copies of a file an hour", saved.file_copies));
    }
    if !saved.counting {
        label.push_str(", no counting");
        if !saved.notifications {
            label.push_str(", no hosting notifications");
        }
        let s = saved.spread;
        if s.announce {
            label.push_str(", announcing");
        }
        if s.holder_spread {
            label.push_str(", holders' first spread");
        }
    }
    let mut k = Key::new("growth", label);
    let all: CommunityDiag = hours
        .iter()
        .fold(CommunityDiag::default(), |a, h| a.plus(&h.diag));
    let sum = |f: fn(&Decisions) -> usize| -> usize {
        saved.days_seen.iter().map(|d| f(&d.decisions)).sum()
    };
    k.row("Subscribers", saved.subscribers);
    k.row("Picks", sum(|x| x.fetches));
    k.row(
        &format!("Picks of files with < {TARGET} holders online"),
        sum(|x| x.picks_seen.by_holders[0] + x.picks_seen.by_holders[1]),
    );
    k.row(
        "Picked again the same day",
        sum(|x| x.picks_seen.again_by_holders.iter().sum()),
    );
    k.row("Fetches started", all.fetches.started);
    k.row("Fetches done", all.fetches.done);
    k.row("Fetches failed", all.fetches.failed);
    k.row("Downloads useful", sum(|x| x.downloads_useful));
    k.row("Downloads unneeded", sum(|x| x.downloads_unneeded));
    k.row(
        "Sources that didn't send",
        sum(|x| x.attempts_failed.values().sum()),
    );
    for day in [2, 3, 4] {
        let done: u64 = hours
            .iter()
            .filter(|h| h.hour / 24 == day)
            .map(|h| h.diag.fetches.done)
            .sum();
        k.row(&format!("Fetches done, day {day}"), done);
    }
    let at6 = copies_after(saved, hours, 6);
    let at24 = copies_after(saved, hours, 24);
    k.row(
        "New file's copies at 6 h (median)",
        show(quantile(&at6, 0.5)),
    );
    k.row(
        "New file's copies at 24 h (median)",
        show(quantile(&at24, 0.5)),
    );
    k.row(
        "New file's copies at 24 h (10th)",
        show(quantile(&at24, 0.1)),
    );
    if let Some(h) = hours.last() {
        let n = h.holders.len();
        k.row(
            &format!("Files with {TARGET} reachable at the end"),
            format!(
                "{} of {n}",
                (0..n).filter(|&f| copies(h, f).0 >= TARGET).count()
            ),
        );
        k.row(
            "Files with none reachable at the end",
            (0..n).filter(|&f| copies(h, f).0 == 0).count(),
        );
    }
    let total = saved
        .days_seen
        .iter()
        .flat_map(|d| d.sent.iter())
        .fold(CommunityTraffic::default(), |a, b| add(&a, b));
    let alice = saved
        .days_seen
        .iter()
        .filter_map(|d| d.sent.first())
        .fold(CommunityTraffic::default(), |a, b| add(&a, b));
    k.row(
        "Alice's upload (MiB)",
        format!("{:.1}", upload(&alice) as f64 / (1 << 20) as f64),
    );
    k.row(
        "Alice's share of file bytes",
        pct(alice.media_bytes as usize, total.media_bytes as usize),
    );
    // Once every subscriber has joined: whole copies sent for each file
    // posted, by Alice's node and by all.
    let from = saved.join_days * 24;
    let posted = saved.files.iter().filter(|f| f.posted_hour >= from).count();
    let per_file = |whole: u64| {
        if posted == 0 {
            "–".to_string()
        } else {
            format!("{:.1}", whole as f64 / posted as f64)
        }
    };
    let joined: Vec<&Hour> = hours.iter().filter(|h| h.hour >= from).collect();
    k.row(
        "Whole copies sent a file posted, all joined: Alice's",
        per_file(joined.iter().map(|h| h.alice_sent.whole_files).sum()),
    );
    k.row(
        "Whole copies sent a file posted, all joined: all",
        per_file(joined.iter().map(|h| h.sent.whole_files).sum()),
    );
    let first_day: Vec<&Newcomer> = saved
        .newcomers
        .values()
        .filter(|c| c.first_day_online_h >= FULL_DAY_H)
        .collect();
    k.row(
        &format!("Newcomers with {PEERS_WANTED} peers in a day"),
        format!(
            "{} of {}",
            first_day
                .iter()
                .filter(|c| c.peers_at_hour.is_some())
                .count(),
            first_day.len()
        ),
    );
    k.row("`have` questions", sum(|x| x.haves));
    k.row("Piece checks", sum(|x| x.checks));
    let rounds: usize = hours.iter().map(|h| h.rounds).sum();
    let cpu: f64 = hours.iter().map(|h| h.cpu_secs).sum();
    k.row(
        "CPU a round (ms)",
        format!("{:.1}", 1000.0 * cpu / rounds.max(1) as f64),
    );
    let s = &all.scarcity;
    k.row("Eligible, no holder (file-rounds)", s.eligible_no_holder);
    k.row("Deferrals begun", s.deferrals_begun);
    k.row(
        "Eligible: to copy / waited",
        format!("{} / {}", s.eligible_to_copy, s.eligible_waited),
    );
    k.row("Early copies", s.early);
    k.row(
        "Not hosting (fresh) / partial",
        format!(
            "{} ({}) / {}",
            s.not_hosting, s.not_hosting_fresh, s.partial
        ),
    );
    late::key_rows(&mut k, &saved.late, hours, states_kept(saved));
    if let Some(st) = saved.stage5.as_ref().filter(|st| !st.credited.is_empty()) {
        let nodes = st.credited.len();
        let long: Vec<usize> = (founders_end(saved).min(nodes)..nodes)
            .filter(|&n| hours_present(saved, hours, n) >= 72)
            .collect();
        k.row(
            &format!("Subscribed 72 h+: credited {MIN_WORK_DAYS} days by 2+ members"),
            format!(
                "{} of {}",
                long.iter()
                    .filter(|&&n| issuers_with(&st.member_credited[n], MIN_WORK_DAYS) >= 2)
                    .count(),
                long.len()
            ),
        );
        k.row(
            "Subscribed 72 h+: members at the end",
            format!(
                "{} of {}",
                long.iter()
                    .filter(|&&n| 2 * st.members_seen[n] as usize >= nodes - 1)
                    .count(),
                long.len()
            ),
        );
        k.row(
            "Vouchers valid at Alice's node at the end",
            st.vouchers_by_hour.last().copied().unwrap_or(0),
        );
    }
    k
}

/// A home's database file, with its write-ahead log.
fn db_file_bytes(home: &Path) -> u64 {
    ["osp.db", "osp.db-wal"]
        .iter()
        .filter_map(|f| std::fs::metadata(home.join(f)).ok())
        .map(|m| m.len())
        .sum()
}

/// How long the whole run would take, from the trial's hours.
fn trial_report(out: &mut String, saved: &Saved, hours: &[Hour]) {
    let _ = writeln!(out, "## The trial\n");
    let _ = writeln!(
        out,
        "| Hour | Nodes | Online | Rounds | Wall (s) | CPU (s) |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    for h in hours {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {:.0} | {:.0} |",
            h.hour,
            h.started,
            h.online.len(),
            h.rounds,
            h.wall_secs,
            h.cpu_secs
        );
    }
    if let Some(d) = saved.days_seen.last() {
        let _ = writeln!(
            out,
            "\nPeak memory {:.2} GiB for {} nodes.",
            d.peak_memory as f64 / (1u64 << 30) as f64,
            d.nodes
        );
    }
    // The slowest hour, per node online, for every hour of the run with
    // the run's subscribers online then.
    let slowest = hours
        .iter()
        .map(|h| h.wall_secs / h.online.len().max(1) as f64)
        .fold(0.0, f64::max);
    let s = Settings {
        dir: PathBuf::new(),
        seed: saved.seed,
        subscribers: saved.subscribers,
        days: 6,
        trial_hours: None,
        wait: NETWORK_WAIT,
        decision_record: true,
        perf_hours: Vec::new(),
        clock_start: None,
        scarcity: Scarcity::A,
        join_days: saved.join_days,
        room_files: saved.room_files,
        file_copies: saved.file_copies,
        counting: saved.counting,
        notifications: saved.notifications,
        opens: saved.opens,
        fails: None,
        founders: None,
        trace: false,
        waits: saved.waits.unwrap_or_default(),
        spread: saved.spread,
        media: saved.media,
        founding_members: saved.founding_members,
    };
    // Every node counted online: an upper bound.
    let node_hours: f64 = (0..6 * 24).map(|h| (s.joined_by(h) + 1) as f64).sum();
    let est = slowest * node_hours / 3600.0;
    let _ = writeln!(
        out,
        "\nAt the slowest trial hour's {:.3} s a node online, the 6-day run would take at most about **{:.1} hours** ({:.0} node-hours, every node counted online). The maintainer's limit is about 24 hours.\n",
        slowest, est, node_hours
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(join_days: i64) -> Settings {
        Settings {
            dir: PathBuf::new(),
            seed: 1,
            subscribers: 60,
            days: 5,
            trial_hours: None,
            wait: NETWORK_WAIT,
            decision_record: true,
            perf_hours: Vec::new(),
            clock_start: None,
            scarcity: Scarcity::A,
            join_days,
            room_files: 1,
            file_copies: 0,
            counting: false,
            notifications: true,
            opens: true,
            fails: None,
            founders: None,
            trace: false,
            waits: Waits::default(),
            spread: Spread::default(),
            media: Media::default(),
            founding_members: 1,
        }
    }

    /// Each copy let go is counted by what it made room for: a record, or
    /// a wanted file by why it was wanted; and as come once its file comes
    /// whole to that node, not to another (ADR 0047, amended 2026-12-11).
    #[test]
    fn copies_let_go_are_counted_by_what_they_made_room_for() {
        let community = CommunityId::from_bytes([1; 32]);
        let blob = |n: u8| BlobHash::from_bytes([n; 32]);
        let peer = iroh::SecretKey::from_bytes(&[9; 32]).public();
        let fetch = |b: u8, why| CommunityDecision::Fetch {
            community,
            blob: blob(b),
            copies: 0,
            newest_ms: None,
            claimed: 0,
            why,
            at_ms: 0,
        };
        let let_go = |b: u8, for_record, wanted: Option<u8>| CommunityDecision::TurnedOver {
            community,
            blob: blob(b),
            used_ms: None,
            for_record,
            wanted: wanted.map(blob),
            at_ms: 0,
        };
        let came = |b: u8| CommunityDecision::Attempt {
            community,
            blob: blob(b),
            peer,
            tier: osp_node::community::SourceTier::Confirmed,
            outcome: "Completed".into(),
            partial: false,
            at_ms: 0,
        };
        let (mut uses, mut day) = (Uses::default(), Decisions::default());
        let index = HashMap::new();
        for (by, d) in [
            (1, fetch(10, FetchWhy::New)),
            (1, fetch(11, FetchWhy::Opened)),
            (1, let_go(1, true, None)),
            (1, let_go(2, false, Some(10))),
            (1, let_go(3, false, Some(10))),
            (1, let_go(4, false, Some(11))),
            (1, let_go(5, false, Some(12))),
            (2, came(10)),
            (1, came(10)),
        ] {
            uses.note(&d, by, &index, &mut day);
        }
        let g = day.let_go_for;
        assert_eq!(
            (g.record, g.new, g.opened, g.fill, g.other),
            (1, 2, 1, 0, 1)
        );
        assert_eq!(g.came, 2, "node 2's file isn't node 1's");
        assert_eq!(uses.making_room.values().sum::<usize>(), 2);
        // File 11 is held again with no attempt, as it was here already;
        // file 12 isn't held by node 1, only by node 2.
        let by_blob = HashMap::from([(blob(11), 0), (blob(12), 1)]);
        let held = vec![
            Bits::default(),
            [0].into_iter().collect(),
            [1].into_iter().collect(),
        ];
        uses.held(&held, &by_blob, &mut day);
        assert_eq!(day.let_go_for.came, 3);
        assert_eq!(uses.making_room.values().sum::<usize>(), 1);
    }

    #[test]
    fn joining_can_end_a_day_earlier() {
        let planned = settings(3);
        let by_day = |s: &Settings| (0..4).map(|d| s.by_day(d)).collect::<Vec<_>>();
        assert_eq!(by_day(&planned), [1, 6, 18, 60]);
        assert_eq!(planned.joined_by(47), 18);
        assert_eq!(planned.joined_by(71), 60);
        let earlier = settings(2);
        assert_eq!(by_day(&earlier), [1, 6, 60, 60]);
        assert_eq!(earlier.joined_by(23), 6);
        assert_eq!(earlier.joined_by(35), 33);
        assert_eq!(earlier.joined_by(47), 60);
        assert_eq!(earlier.joined_by(48), 60);
    }

    /// Part 3's world: the 50 during day 0, then 5 more in day 5's first
    /// hour.
    #[test]
    fn part3_joins_50_then_5_on_day_5() {
        let s = Settings {
            subscribers: founders::SUBSCRIBERS + founders::LATE,
            join_days: founders::JOIN_DAYS,
            founders: Some(founders::Case::Away),
            ..settings(1)
        };
        assert_eq!(s.by_day(0), 1);
        assert_eq!(s.joined_by(23), 50);
        assert_eq!(s.joined_by(founders::LATE_HOUR - 1), 50);
        assert_eq!(s.joined_at(founders::LATE_HOUR, 0), 50);
        assert_eq!(s.joined_at(founders::LATE_HOUR, ROUNDS_AN_HOUR - 1), 55);
        assert_eq!(s.joined_by(30 * 24), 55);
    }

    #[test]
    fn picks_are_counted_against_holders_and_again() {
        let (mut picks, mut pairs) = (Picks::default(), HashMap::new());
        // File 0 held by nodes 1 to 4, online but node 4; file 1 by no one;
        // file 2 posted since.
        let holders: Vec<Bits> = vec![(1..=4).collect(), Bits::default()];
        let online: Bits = (0..=3).collect();
        // Node 3 holds file 0 itself: it's left out of its holders.
        note_pick(&mut picks, &mut pairs, 3, 0, 0, 0, &holders, &online);
        note_pick(&mut picks, &mut pairs, 0, 0, 30, 2, &holders, &online);
        for _ in 0..10 {
            note_pick(&mut picks, &mut pairs, 0, 1, 80, 0, &holders, &online);
        }
        note_pick(&mut picks, &mut pairs, 0, 2, 0, 0, &holders, &online);
        close_picks(&mut picks, &mut pairs);
        assert_eq!(picks.posted_since, 1);
        assert_eq!(picks.by_confirmed, [12, 0, 1]);
        assert_eq!(picks.by_age, [2, 0, 0, 1, 10]);
        assert_eq!(picks.by_holders, [10, 1, 1, 0, 0]);
        assert_eq!(
            picks.confirmed_by_holders,
            [[10, 1, 0, 0, 0], [0; 5], [0, 0, 1, 0, 0]]
        );
        assert_eq!(picks.again_by_holders, [9, 0, 0, 0, 0]);
        assert_eq!((picks.pairs, picks.most, picks.pairs_10), (4, 10, 1));
        assert!(pairs.is_empty());
    }
}
