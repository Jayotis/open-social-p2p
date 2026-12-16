//! Parts 3, 5 and 7 of the measured run (`docs/testing/p12-hosting.md`,
//! "Stage 4 as amended"): part 3's world, one community of 50 subscribers,
//! with its faults. Part 3 is a fault scenario, not ordinary operation (the
//! maintainer, 2026-12-16), so this world keeps the churn its spec gives,
//! where ordinary worlds keep every node online.
//!
//! - **The founders:** Alice and subscribers 1 and 2. They start before the
//!   founding, to be members, and subscribe first.
//! - **The catalogue:** Alice posts 200 files before the first subscriber
//!   joins, then one an hour for the first 20 hours of each day while she's
//!   online.
//! - **The authors:** subscribers 3 to 6, members too. They post 4 files a
//!   day each at random hours through the whole run, as part 8's authors
//!   do, so posts go on after the founders leave.
//! - **Joining:** the 50 join during day 0, each through an earlier
//!   subscriber, as in part 8. On day 5, 5 more join, each through a
//!   subscriber online that isn't a founder. Kim is the first of them.
//! - **Churn:** each day from day 1, 5 subscribers online go away for 6 to
//!   48 hours, and 2 others have their budget lowered to a quarter for the
//!   day. The founders, the authors and subscribers 7 to 15 (the cases'
//!   special nodes) are spared in every case, so the draws are the same in
//!   each case and each case's faults stay its own.
//! - **Owners open files,** as in every 4.6 world.
//!
//! The cases, each from the same start, seed and posts:
//!
//! - **The founders leave** (part 3): at the start of day 3, Alice and
//!   subscribers 1 and 2 go offline for good. On day 6 Kim opens a file of
//!   Alice's that only 2 subscribers hold, neither among her peers.
//! - **Leaving and coming back** (part 7): part 3's world. From hour 30,
//!   subscriber 3 also founds Birders, which subscriber 14 subscribes to,
//!   and 4 hours before the leaving posts one file in both communities. An
//!   hour before day 6, subscriber 15 falls under the disk floor. At the
//!   start of day 6 both unsubscribe. On day 7 subscriber 3 deletes a post
//!   subscriber 14 held, and on day 8 subscriber 14 subscribes again.
//! - **Liars** (part 5): the founders stay. Subscribers 7 to 11 say in every
//!   `have` answer that they hold every file, and hold none: their disk
//!   floor is past any disk, so their copies go and they fetch nothing.
//!   Subscribers 12 and 13 have room for every file, and the harness
//!   damages about one piece in ten of their stored copies on disk each
//!   hour. iroh-blobs' store checks each piece against the file's hash as
//!   it serves, so they stop sending at a damaged piece rather than send
//!   it: a failing disk, not a dishonest sender. A stock node can't be
//!   made to send wrong bytes; `osp-node`'s store test
//!   `bad_data_of_a_community_file_marks_its_sender_in_the_community`
//!   shows one that does (a fake provider) stop being a partner.
//! - **Without liars** (part 5's comparison): the same world, the founders
//!   staying, nobody lying.
//!
//! What each mark reads is recorded here (`Seen`); growth's own report of
//! each run has the rest. `report_dir` sets the cases out by part.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt::{self, Write as _},
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result};
use iroh::EndpointId;
use osp_node::{FalseClaims, SimSettings, community::CommunityDecision, simnet::SimNet};
use osp_proto::{
    BlobHash, CommunityId, ObjectId,
    community::CommunityMedia,
    rpc::{ClientRequest, SubscriptionState},
};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use super::growth::{self, ALICE, File, Saved};
use super::{Bits, DAY_MS, HOUR_MS, Peer, call, found_with, quantile, show};
use crate::month::rng::Rng;

/// The world.
pub const SUBSCRIBERS: usize = 50;
pub const DAYS: i64 = 35;
/// Leaving and coming back: 2 days after the return.
pub const LEAVING_DAYS: i64 = 10;
/// The 50 join during day 0.
pub const JOIN_DAYS: i64 = 1;
/// Alice and subscribers 1 and 2.
pub const FOUNDERS: [usize; 3] = [ALICE, 1, 2];
/// Subscribers 3 to 6 post `AUTHOR_FILES` a day each.
pub const AUTHORS: [usize; 4] = [3, 4, 5, 6];
pub const AUTHOR_FILES: usize = 4;
/// Members besides Alice: the other founders and the authors, who start
/// before the founding.
pub const MEMBERS: usize = 6;
/// Alice's files before anyone joins.
pub const CATALOGUE: usize = 200;
/// The founders go for good at the start of day 3.
pub const LEAVE_HOUR: i64 = 3 * 24;
/// 5 more join on day 5, in its first hour.
pub const LATE_HOUR: i64 = 5 * 24;
pub const LATE: usize = 5;
/// Kim: the first of day 5's subscribers.
pub const KIM: usize = SUBSCRIBERS + 1;
pub const KIM_OPENS_HOUR: i64 = 6 * 24;
/// The churn: each day from day 1.
const AWAY_A_DAY: usize = 5;
const LOWERED_A_DAY: usize = 2;
/// Subscribers up to this one are spared the churn in every case.
const LAST_SPARED: usize = 15;
const CHURN_SEED: u64 = 0x0c4a_57e3;
/// Part 5: say they hold everything, and hold nothing.
pub const LIARS: [usize; 5] = [7, 8, 9, 10, 11];
/// Part 5: about one piece in `WRONG_ONE_IN` of their stored copies
/// damaged on disk.
pub const CORRUPT: [usize; 2] = [12, 13];
const WRONG_ONE_IN: u64 = 10;
/// A piece, as a fetch checks it: iroh-blobs' chunk group of 16 KiB.
const PIECE: u64 = 16 * 1024;
/// Part 7: leaves, and comes back; leaves under the disk floor.
pub const LEAVER: usize = 14;
pub const FLOOR_LEAVER: usize = 15;
pub const LEAVE7_HOUR: i64 = 6 * 24;
pub const BACK7_HOUR: i64 = 8 * 24;
/// Birders: founded by the first author at `BIRDERS_HOUR`; the file in
/// both communities is posted `SHARED_BEFORE` hours before the leaving.
const BIRDERS_HOUR: i64 = 30;
const SHARED_BEFORE: i64 = 4;
/// The post deleted while the leaver is away.
pub const DELETE_HOUR: i64 = 7 * 24;

/// Part 3's marks.
const CIRCULATION_HOURS: i64 = 7 * 24;
/// Content in circulation is judged at the start of day 10.
const KEPT_HOUR: i64 = 10 * 24;
const RECORDS_HOURS: f64 = 24.0;
const FILL_HOURS: f64 = 48.0;
const KIM_HOURS: f64 = 72.0;
/// The introductions, measured these many days after joining.
const INTRO_DAYS: [i64; 3] = [1, 7, 30];
const INTRO_MARK_DAY: i64 = 7;
const HOLDER_SHARE: f64 = 0.95;
/// Part 5's mark: within 10% or an hour of the run without liars.
const SLOWER_SHARE: f64 = 0.10;
const SLOWER_MINUTES: f64 = 60.0;
/// A bad-data peer stays out of the partners this long.
const BAD_PARTNER_DAYS: i64 = 30;
/// Posts this close to the run's end are left out of the reach times.
const LEFT_OUT_HOURS: i64 = 6;

/// One of the cases.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Case {
    #[default]
    Away,
    Leaving,
    Liars,
    Honest,
}

impl Case {
    pub const ALL: [Case; 4] = [Case::Away, Case::Leaving, Case::Liars, Case::Honest];

    /// Days it runs unless set: part 7's events are over by day 9.
    pub fn days(self) -> i64 {
        match self {
            Case::Leaving => LEAVING_DAYS,
            _ => DAYS,
        }
    }

    /// Whether the founders go for good at the start of day 3.
    pub fn founders_leave(self) -> bool {
        matches!(self, Case::Away | Case::Leaving)
    }
}

impl fmt::Display for Case {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Case::Away => "away",
            Case::Leaving => "leaving",
            Case::Liars => "liars",
            Case::Honest => "honest",
        })
    }
}

impl FromStr for Case {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        Case::ALL
            .into_iter()
            .find(|c| c.to_string() == s)
            .with_context(|| format!("no case {s}: away, leaving, liars or honest"))
    }
}

pub fn is_founder(n: usize) -> bool {
    FOUNDERS.contains(&n)
}

fn is_dishonest(case: Case, n: usize) -> bool {
    case == Case::Liars && (LIARS.contains(&n) || CORRUPT.contains(&n))
}

/// Node `n`'s settings in `case`.
pub fn settings(case: Case, n: usize, base: &SimSettings) -> SimSettings {
    let mut s = base.clone();
    if case == Case::Liars && LIARS.contains(&n) {
        s.false_claims = Some(FalseClaims(Arc::new(|_, _| true)));
        s.community_disk_floor = u64::MAX;
    }
    s
}

/// Node `n`'s community budget in `case`: room for every file for the
/// nodes with damaged disks.
pub fn quota_mb(case: Case, n: usize, ordinary: u64, roomy: u64) -> u64 {
    if case == Case::Liars && CORRUPT.contains(&n) {
        roomy
    } else {
        ordinary
    }
}

/// The authors' posting hours: part 8's draws, for subscribers 3 to 6.
pub fn author_hours(seed: u64, days: i64) -> BTreeMap<i64, Vec<usize>> {
    super::fails::author_hours(seed, days)
        .into_iter()
        .map(|(h, authors)| {
            let authors = authors.into_iter().map(|a| a + AUTHORS[0] - 1).collect();
            (h, authors)
        })
        .collect()
}

/// A copy a node let go, and why, from its decisions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LetGo {
    pub node: usize,
    pub file: usize,
    /// "turnover", "for records", "at once" (the owner's limits or the
    /// disk floor), "part", "retired", "unsubscribed", or "unknown" when
    /// no decision said.
    pub why: String,
    /// The file it made room for.
    pub wanted: Option<usize>,
    /// Whether its owner had opened it since that file was posted: a
    /// break of turnover's rule, unless it was past half the room.
    pub opened_since: bool,
}

/// When a file's last subscriber copy went.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LastCopy {
    pub file: usize,
    pub hour: i64,
    pub went: Vec<LetGo>,
}

/// A file's hours with no reachable copy, by cause.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Dark {
    /// Every holder away (or gone, as the founders).
    pub away: u32,
    /// Held by no node at all.
    pub none: u32,
}

/// The whole catalogue at a day's end.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct CatalogueDay {
    pub day: i64,
    pub files: usize,
    pub unreachable: usize,
    pub nowhere: usize,
    /// Held by the founders who left, and no subscriber.
    pub only_founders: usize,
}

/// Rounds after the founders left, of subscribers online with a reachable
/// peer online other than a founder, in a day.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Rounds {
    pub judged: u64,
    /// Nothing tried at all: nothing to do.
    pub nothing_tried: u64,
    /// Nothing tried but founders: the mark's misses.
    pub founders_only: u64,
    /// Rounds of subscribers online with no reachable peer online but
    /// founders: not judged.
    pub no_peer: u64,
    /// Tries of a founder: pulls, file asks and `have` questions.
    pub founder_pulls: u64,
    pub founder_asks: u64,
    pub founder_haves: u64,
}

impl Rounds {
    fn plus(&mut self, o: &Rounds) {
        self.judged += o.judged;
        self.nothing_tried += o.nothing_tried;
        self.founders_only += o.founders_only;
        self.no_peer += o.no_peer;
        self.founder_pulls += o.founder_pulls;
        self.founder_asks += o.founder_asks;
        self.founder_haves += o.founder_haves;
    }
}

/// One of day 5's subscribers.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Late {
    pub joined_ms: i64,
    /// Hours from joining until it held every record posted before it
    /// joined, at an hour's end.
    pub records_hours: Option<f64>,
    /// Its first fill's end: its hours online then, and how.
    pub fill_hours: Option<f64>,
    pub fill_end: Option<String>,
    /// Of the files opened in the 7 days before, those any subscriber
    /// online held, and those a holder of which was among its reachable
    /// peers, `INTRO_DAYS` after joining, with its hours online by then.
    pub intro: BTreeMap<i64, Intro>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Intro {
    pub files: usize,
    pub with_holder: usize,
    pub online_h: f64,
    /// Holders among its reachable peers, summed over the files.
    pub holders: usize,
}

/// Kim's file (part 3).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KimsFile {
    pub file: usize,
    pub opened_ms: i64,
    /// Its holders when she opened it, subscribers other than founders, and
    /// whether any was among her reachable peers.
    pub holders: Vec<usize>,
    pub among_peers: bool,
    /// Her hours online from the open until she held it.
    pub held_after_h: Option<f64>,
}

/// One node's leaving (part 7).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Left {
    pub node: usize,
    pub left_ms: i64,
    /// Files it held for the community just before, and those no other
    /// subscriber held then.
    pub held_before: Vec<usize>,
    pub only_copy: Vec<usize>,
    /// Files it still held for the community just after.
    pub held_after: usize,
    /// A file it held for the community alone, fetched from it just
    /// after: whether it came.
    pub probe_served: Option<bool>,
    /// While unsubscribed: pulls that stored records from it, files it
    /// sent whole, and `have` answers claiming a file.
    pub pulls_served: u64,
    pub files_sent: u64,
    pub haves_claimed: u64,
    /// The requests it was asked while unsubscribed.
    pub asked: u64,
    /// Files whose last subscriber copy went the hour it left, other than
    /// its own only copies.
    pub others_lost: Vec<usize>,
}

/// Part 7's record.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Leaving {
    pub left: Vec<Left>,
    /// The file in both communities: whether the leaver held it for both
    /// just before, and whether a fetch from it came just after.
    pub shared_file: Option<usize>,
    pub shared_held_for_both: bool,
    pub shared_served_after: Option<bool>,
    /// The post deleted while it was away.
    pub deleted: Option<ObjectId>,
    pub deleted_file: Option<usize>,
    pub back_ms: Option<i64>,
    /// After coming back: rounds it showed records while it said it was
    /// catching up, and when it first showed any, the records posted
    /// before it came back that it didn't show (the deleted one apart);
    /// rounds the deleted post showed, and when it said it had caught up.
    pub shown_early: u64,
    #[serde(default)]
    pub first_shown_ms: Option<i64>,
    #[serde(default)]
    pub first_shown_missing: Option<usize>,
    pub deleted_shown: u64,
    pub caught_up_ms: Option<i64>,
    pub rounds_watched: u64,
}

/// Part 5's record.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Lies {
    /// Files damaged on the nodes with damaged disks, and pieces damaged.
    pub damaged_files: u64,
    pub damaged_pieces: u64,
    /// Fetch attempts that ended in bad data, by the peer they named: a
    /// node with a damaged disk, or an honest one.
    pub bad_from_corrupt: u64,
    pub bad_from_honest: u64,
    /// Each honest node's first bad data from each corrupt one, in ms.
    pub first_bad: BTreeMap<String, i64>,
    /// Hour ends at which an honest node had a corrupt one among its
    /// partners after its first bad data from it, within 30 days.
    pub bad_partner_hours: u64,
    pub bad_partner_pairs: BTreeSet<String>,
    /// Copies of honest nodes read back and hashed, each day, and those
    /// whose bytes weren't the file's.
    pub checked_copies: u64,
    pub wrong_copies: u64,
    /// Liars' `have` answers to honest nodes, and files they claimed.
    pub liar_haves: u64,
    pub liar_claims: u64,
    /// Fetch attempts at liars, and how they ended.
    pub liar_attempts: BTreeMap<String, u64>,
    /// Fetch attempts at the nodes with damaged disks, and how they ended.
    #[serde(default)]
    pub corrupt_attempts: BTreeMap<String, u64>,
    /// Piece checks, an author's of an announced copy and a node's of a
    /// peer's, by the kind of node checked and how they ended.
    #[serde(default)]
    pub checks: BTreeMap<String, u64>,
    /// Honest nodes excluded from a node's potential peers after failed
    /// tries, and dishonest ones.
    pub honest_excluded: u64,
    pub dishonest_excluded: u64,
    /// Each dishonest node's standing row at the end, as Alice's node last
    /// derived it.
    pub standing_end: BTreeMap<String, String>,
}

/// What this world keeps besides growth's.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Seen {
    pub case: Case,
    pub left_ms: Option<i64>,
    pub rounds: BTreeMap<i64, Rounds>,
    /// Some rounds with nothing tried but founders: (node, hour).
    pub founders_only_seen: Vec<(usize, i64)>,
    /// Files in circulation when the founders left (or at that hour), and
    /// those of them held by no subscriber on day 10.
    pub circulation: Vec<usize>,
    pub circulation_lost: Vec<usize>,
    pub circulation_judged: bool,
    pub dark: BTreeMap<usize, Dark>,
    pub catalogue: Vec<CatalogueDay>,
    pub last_copies: Vec<LastCopy>,
    pub late: BTreeMap<usize, Late>,
    pub kim: Option<KimsFile>,
    pub leaving: Option<Leaving>,
    pub lies: Option<Lies>,
    /// Turnover decisions in all, and those that let go of a copy its
    /// owner had opened since the file it made room for was posted.
    pub turnovers: u64,
    pub turnovers_opened_since: u64,
}

/// The world's running state.
pub struct World {
    pub case: Case,
    seed: u64,
    churn: Rng,
    lowered_until: BTreeMap<usize, i64>,
    /// Each node's peers tried this round, by kind.
    tried: HashMap<usize, Vec<(usize, Kind)>>,
    /// This hour's copies let go.
    let_go: Vec<LetGo>,
    /// Every open: (node, file, ms).
    opens: Vec<(usize, usize, i64)>,
    /// Subscriber holders (not founders) of each file at the last hour's
    /// end.
    last_holders: Vec<Bits>,
    birders: Option<CommunityId>,
    damaged: HashSet<(usize, usize)>,
    /// When each node unsubscribed and came back, for part 7's requests.
    away_from: HashMap<usize, (i64, i64)>,
    pub seen: Seen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pull,
    Ask,
    Have,
}

impl World {
    pub fn new(case: Case, seed: u64) -> Self {
        Self {
            case,
            seed,
            churn: Rng::new(seed ^ CHURN_SEED),
            lowered_until: BTreeMap::new(),
            tried: HashMap::new(),
            let_go: Vec::new(),
            opens: Vec::new(),
            last_holders: Vec::new(),
            birders: None,
            damaged: HashSet::new(),
            away_from: HashMap::new(),
            seen: Seen {
                case,
                leaving: (case == Case::Leaving).then(Leaving::default),
                lies: (case == Case::Liars).then(Lies::default),
                ..Seen::default()
            },
        }
    }

    /// Whether Alice posts at `hour`.
    pub fn alice_posts(&self, hour: i64) -> bool {
        !(self.case.founders_leave() && hour >= LEAVE_HOUR)
    }

    /// A late subscriber's contact: any earlier one online but a founder.
    pub fn contact_ok(n: usize, contact: usize) -> bool {
        n <= SUBSCRIBERS || !is_founder(contact)
    }

    /// An owner opened `file`.
    pub fn opened(&mut self, n: usize, file: usize, ms: i64) {
        self.opens.push((n, file, ms));
    }

    /// The hour's events, before its rounds: the churn, the founders
    /// leaving, Kim's open and part 7's.
    #[allow(clippy::too_many_arguments)]
    pub async fn hour_start(
        &mut self,
        hour: i64,
        peers: &mut [Peer],
        away_until: &mut BTreeMap<usize, i64>,
        quota_bytes: u64,
        community: &CommunityId,
        files: &[File],
        held: &[Bits],
        last_reachable: &[Vec<usize>],
        probe: &Probe<'_>,
    ) -> Result<Option<Shared>> {
        let now = osp_proto::clock::now_ms();
        let (day, hh) = (hour / 24, hour % 24);
        // The churn.
        if hh == 0 && day >= 1 {
            for (&n, &until) in self.lowered_until.clone().iter() {
                if until <= hour && n < peers.len() {
                    peers[n].node.set_community_quota(quota_bytes).await?;
                    self.lowered_until.remove(&n);
                }
            }
            let mut free: Vec<usize> = (LAST_SPARED + 1..peers.len())
                .filter(|&n| peers[n].online() && !self.lowered_until.contains_key(&n))
                .filter(|&n| self.seen.leaving.is_none() || n != LEAVER)
                .collect();
            self.churn.shuffle(&mut free);
            for n in free.drain(..AWAY_A_DAY.min(free.len())) {
                let back = hour + 6 + self.churn.below(43) as i64;
                peers[n].set_online(false);
                away_until.insert(n, back);
                info!(node = growth::name(n), back, "goes away");
            }
            for n in free.drain(..LOWERED_A_DAY.min(free.len())) {
                peers[n].node.set_community_quota(quota_bytes / 4).await?;
                self.lowered_until.insert(n, hour + 24);
                info!(node = growth::name(n), "budget lowered for a day");
            }
        }
        // The founders go for good.
        if self.case.founders_leave() && hour == LEAVE_HOUR {
            for n in FOUNDERS {
                if n < peers.len() {
                    peers[n].set_online(false);
                    away_until.remove(&n);
                }
            }
            self.seen.left_ms = Some(now);
            info!("the founders go for good");
        }
        // Kim opens a file of Alice's only 2 subscribers hold, neither
        // among her peers.
        if self.case.founders_leave() && hour == KIM_OPENS_HOUR && KIM < peers.len() {
            let theirs: HashSet<usize> = last_reachable
                .get(KIM)
                .map(|r| r.iter().copied().collect())
                .unwrap_or_default();
            let holders_of = |f: usize| -> Vec<usize> {
                (0..peers.len())
                    .filter(|&n| {
                        n != KIM && !is_founder(n) && held.get(n).is_some_and(|h| h.contains(f))
                    })
                    .collect()
            };
            type Pick = (usize, Vec<usize>, (bool, usize, usize));
            let mut best: Option<Pick> = None;
            for (f, file) in files.iter().enumerate() {
                if file.author != ALICE || held.get(KIM).is_some_and(|h| h.contains(f)) {
                    continue;
                }
                let hs = holders_of(f);
                if hs.is_empty() || hs.iter().any(|m| theirs.contains(m)) {
                    continue;
                }
                let online = hs.iter().filter(|&&m| peers[m].online()).count();
                // Exactly 2 first, then fewest, then most of them online.
                let key = (hs.len() != 2, hs.len(), hs.len() - online);
                if best.as_ref().is_none_or(|(_, _, k)| key < *k) {
                    best = Some((f, hs, key));
                }
            }
            match best {
                Some((f, holders, _)) => {
                    peers[KIM]
                        .node
                        .open_community_file(community, &files[f].blob)?;
                    self.opened(KIM, f, now);
                    info!(file = f, ?holders, "Kim opens a file outside her peers");
                    self.seen.kim = Some(KimsFile {
                        file: f,
                        opened_ms: now,
                        holders,
                        among_peers: false,
                        held_after_h: None,
                    });
                }
                None => warn!("no file of Alice's outside Kim's peers"),
            }
        }
        // Part 7.
        let mut shared = None;
        if self.case == Case::Leaving {
            if hour == BIRDERS_HOUR {
                let founder = &peers[AUTHORS[0]];
                let birders = found_with(&founder.node, "Birders", &[]).await?.id;
                peers[LEAVER]
                    .node
                    .subscribe_community(&birders, Some(founder.media))
                    .await?;
                self.birders = Some(birders);
                info!("Birders founded");
            }
            if hour == LEAVE7_HOUR - SHARED_BEFORE {
                shared = Some(Shared {
                    author: AUTHORS[0],
                    birders: self.birders,
                });
            }
            if hour == LEAVE7_HOUR - 1 {
                peers[FLOOR_LEAVER].node.set_community_disk_floor(u64::MAX);
                info!("{} under the disk floor", growth::name(FLOOR_LEAVER));
            }
            if hour == LEAVE7_HOUR {
                self.leave(peers, community, files, held, probe).await?;
            }
            if hour == DELETE_HOUR {
                self.delete(peers, community, files)?;
            }
            if hour == BACK7_HOUR {
                let contact = (LAST_SPARED + 1..SUBSCRIBERS + 1)
                    .find(|&m| peers[m].online())
                    .unwrap_or(AUTHORS[1]);
                peers[LEAVER]
                    .node
                    .subscribe_community(community, Some(peers[contact].media))
                    .await?;
                if let Some((from, _)) = self.away_from.get(&LEAVER).copied() {
                    self.away_from.insert(LEAVER, (from, now));
                }
                if let Some(l) = self.seen.leaving.as_mut() {
                    l.back_ms = Some(now);
                }
                info!(
                    contact = growth::name(contact),
                    "the leaver subscribes again"
                );
            }
        }
        Ok(shared)
    }

    /// The file posted in both communities, once growth has posted it in
    /// Gardeners.
    pub fn post_shared(
        &mut self,
        peers: &[Peer],
        file: &File,
        index: usize,
        size: u64,
        birders: CommunityId,
    ) -> Result<()> {
        peers[AUTHORS[0]].node.post_community_note(
            &birders,
            "in both",
            vec![CommunityMedia {
                blob: file.blob,
                size,
            }],
        )?;
        let file = index;
        if let Some(l) = self.seen.leaving.as_mut() {
            l.shared_file = Some(file);
        }
        Ok(())
    }

    async fn leave(
        &mut self,
        peers: &mut [Peer],
        community: &CommunityId,
        files: &[File],
        held: &[Bits],
        probe: &Probe<'_>,
    ) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let by_blob: HashMap<BlobHash, usize> = files
            .iter()
            .enumerate()
            .map(|(f, file)| (file.blob, f))
            .collect();
        let birders = self.birders;
        for n in [LEAVER, FLOOR_LEAVER] {
            let before: Vec<usize> = peers[n]
                .node
                .community_held(community)?
                .iter()
                .filter_map(|b| by_blob.get(b).copied())
                .collect();
            let only_copy: Vec<usize> = before
                .iter()
                .copied()
                .filter(|&f| {
                    !(0..peers.len()).any(|m| {
                        m != n && !is_founder(m) && held.get(m).is_some_and(|h| h.contains(f))
                    })
                })
                .collect();
            if n == LEAVER
                && let Some(l) = self.seen.leaving.as_mut()
                && let Some(sf) = l.shared_file
            {
                let (_, holds) = peers[n].node.community_file(&files[sf].blob).await?;
                l.shared_held_for_both =
                    holds.contains(community) && birders.is_some_and(|b| holds.contains(&b));
            }
            call(
                &peers[n].node,
                ClientRequest::CommunityUnsubscribe {
                    community: *community,
                },
            )
            .await?;
            self.away_from.insert(n, (now, i64::MAX));
            let after = peers[n].node.community_held(community)?.len();
            // A file it held for the community alone, asked of it at once.
            let shared = self.seen.leaving.as_ref().and_then(|l| l.shared_file);
            let lone = before.iter().copied().find(|&f| Some(f) != shared);
            let probe_served = match lone {
                Some(f) => Some(probe.fetch(&peers[n], &files[f]).await?),
                None => None,
            };
            info!(
                node = growth::name(n),
                held = before.len(),
                after,
                ?probe_served,
                "unsubscribes"
            );
            if let Some(l) = self.seen.leaving.as_mut() {
                l.left.push(Left {
                    node: n,
                    left_ms: now,
                    held_before: before,
                    only_copy,
                    held_after: after,
                    probe_served,
                    ..Left::default()
                });
            }
        }
        // The file in both: still served for Birders.
        if let Some(l) = self.seen.leaving.as_mut()
            && let Some(sf) = l.shared_file
        {
            l.shared_served_after = Some(probe.fetch(&peers[LEAVER], &files[sf]).await?);
        }
        Ok(())
    }

    fn delete(&mut self, peers: &[Peer], community: &CommunityId, files: &[File]) -> Result<()> {
        let Some(l) = self.seen.leaving.as_mut() else {
            return Ok(());
        };
        let left = l.left.first().map_or(0, |x| x.left_ms);
        // The deleter's latest post the leaver held before it left.
        let before: HashSet<usize> = l
            .left
            .iter()
            .find(|x| x.node == LEAVER)
            .map(|x| x.held_before.iter().copied().collect())
            .unwrap_or_default();
        let pick = files
            .iter()
            .enumerate()
            .rev()
            .find(|(f, file)| {
                file.author == AUTHORS[0]
                    && file.posted_ms < left
                    && file.record.is_some()
                    && before.contains(f)
            })
            .or_else(|| {
                files.iter().enumerate().rev().find(|(_, file)| {
                    file.author == AUTHORS[0] && file.posted_ms < left && file.record.is_some()
                })
            });
        if let Some((f, file)) = pick
            && let Some(id) = file.record
        {
            peers[AUTHORS[0]]
                .node
                .delete_community_record(community, id)?;
            l.deleted = Some(id);
            l.deleted_file = Some(f);
            info!(file = f, "a post deleted while the leaver is away");
        }
        Ok(())
    }

    /// One of `by`'s decisions, as a round ends.
    pub fn decision(
        &mut self,
        by: usize,
        d: &CommunityDecision,
        index: &HashMap<EndpointId, usize>,
        by_blob: &HashMap<BlobHash, usize>,
        files: &[File],
    ) {
        let now = osp_proto::clock::now_ms();
        let peer_of = |e: &EndpointId| index.get(e).copied();
        match d {
            CommunityDecision::Pulled { peer, served, .. } => {
                if let Some(m) = peer_of(peer) {
                    self.tried.entry(by).or_default().push((m, Kind::Pull));
                    // Served: the puller stored records from it, or its
                    // founding record.
                    self.asked_leaver(m, now, |l| {
                        if *served == Some(true) {
                            l.pulls_served += 1;
                        }
                    });
                }
            }
            CommunityDecision::Attempt {
                blob,
                peer,
                outcome,
                ..
            } => {
                if let Some(m) = peer_of(peer) {
                    self.tried.entry(by).or_default().push((m, Kind::Ask));
                    let completed = outcome == "Completed";
                    let in_gardeners = by_blob.contains_key(blob);
                    self.asked_leaver(m, now, |l| {
                        if completed && in_gardeners {
                            l.files_sent += 1;
                        }
                    });
                    if let Some(lies) = self.seen.lies.as_mut() {
                        if outcome == "BadData" {
                            if CORRUPT.contains(&m) {
                                lies.bad_from_corrupt += 1;
                                lies.first_bad.entry(format!("{by}>{m}")).or_insert(now);
                            } else {
                                lies.bad_from_honest += 1;
                            }
                        }
                        if LIARS.contains(&m) {
                            *lies.liar_attempts.entry(outcome.clone()).or_default() += 1;
                        }
                        if CORRUPT.contains(&m) {
                            *lies.corrupt_attempts.entry(outcome.clone()).or_default() += 1;
                        }
                    }
                }
            }
            CommunityDecision::Have { peer, held, .. } => {
                if let Some(m) = peer_of(peer) {
                    self.tried.entry(by).or_default().push((m, Kind::Have));
                    let claimed = !held.is_empty();
                    self.asked_leaver(m, now, |l| {
                        if claimed {
                            l.haves_claimed += 1;
                        }
                    });
                    if let Some(lies) = self.seen.lies.as_mut()
                        && LIARS.contains(&m)
                    {
                        lies.liar_haves += 1;
                        lies.liar_claims += held.len() as u64;
                    }
                }
            }
            CommunityDecision::TurnedOver {
                blob,
                for_record,
                wanted,
                ..
            } => {
                if let Some(&f) = by_blob.get(blob) {
                    let wanted = wanted.as_ref().and_then(|w| by_blob.get(w).copied());
                    let opened_since = wanted.is_some_and(|w| {
                        let posted = files[w].posted_ms;
                        self.opens
                            .iter()
                            .any(|&(n, g, ms)| n == by && g == f && ms >= posted)
                    });
                    self.seen.turnovers += 1;
                    self.seen.turnovers_opened_since += u64::from(opened_since);
                    self.let_go.push(LetGo {
                        node: by,
                        file: f,
                        why: if *for_record {
                            "for records"
                        } else {
                            "turnover"
                        }
                        .into(),
                        wanted,
                        opened_since,
                    });
                }
            }
            CommunityDecision::AnnouncerChecked {
                announcer, passed, ..
            } => {
                let how = match passed {
                    Some(true) => "passed",
                    Some(false) => "failed",
                    None => "not reached or busy",
                };
                self.checked(peer_of(announcer), "an author's", how);
            }
            CommunityDecision::Check { peer, failed, .. } => {
                let how = failed.clone().unwrap_or_else(|| "passed".into());
                self.checked(peer_of(peer), "a node's", &how);
            }
            CommunityDecision::AtOnce { blob, .. } => self.went(by, blob, by_blob, "at once"),
            CommunityDecision::PartLetGo { blob, .. } => self.went(by, blob, by_blob, "part"),
            CommunityDecision::Retire {
                blob, went: true, ..
            } => self.went(by, blob, by_blob, "retired"),
            _ => {}
        }
    }

    /// A piece check of node `m` (part 5): counted by the kind of node.
    fn checked(&mut self, m: Option<usize>, whose: &str, how: &str) {
        let (Some(lies), Some(m)) = (self.seen.lies.as_mut(), m) else {
            return;
        };
        let kind = if CORRUPT.contains(&m) {
            "with a damaged disk"
        } else if LIARS.contains(&m) {
            "holding nothing"
        } else {
            "honest"
        };
        *lies
            .checks
            .entry(format!("{whose} check of a node {kind}: {how}"))
            .or_default() += 1;
    }

    fn went(&mut self, by: usize, blob: &BlobHash, by_blob: &HashMap<BlobHash, usize>, why: &str) {
        if let Some(&f) = by_blob.get(blob) {
            self.let_go.push(LetGo {
                node: by,
                file: f,
                why: why.into(),
                wanted: None,
                opened_since: false,
            });
        }
    }

    /// A request asked of node `m`: counted for part 7 if it had
    /// unsubscribed and not come back.
    fn asked_leaver(&mut self, m: usize, now: i64, f: impl FnOnce(&mut Left)) {
        let Some(&(from, to)) = self.away_from.get(&m) else {
            return;
        };
        if now < from || now >= to {
            return;
        }
        if let Some(l) = self.seen.leaving.as_mut()
            && let Some(left) = l.left.iter_mut().find(|x| x.node == m)
        {
            left.asked += 1;
            f(left);
        }
    }

    /// A round's end: who tried only founders (part 3), and the leaver
    /// coming back (part 7).
    pub fn round_end(
        &mut self,
        hour: i64,
        peers: &[Peer],
        last_reachable: &[Vec<usize>],
        files: &[File],
        community: &CommunityId,
    ) -> Result<()> {
        let tried = std::mem::take(&mut self.tried);
        if self.case.founders_leave() && hour >= LEAVE_HOUR {
            let mut r = Rounds::default();
            for (n, p) in peers.iter().enumerate() {
                if is_founder(n) || !p.online() {
                    continue;
                }
                let with_peer = last_reachable
                    .get(n)
                    .is_some_and(|rs| rs.iter().any(|&m| !is_founder(m) && peers[m].online()));
                let mine = tried.get(&n).map_or(&[][..], Vec::as_slice);
                for &(m, kind) in mine {
                    if is_founder(m) {
                        match kind {
                            Kind::Pull => r.founder_pulls += 1,
                            Kind::Ask => r.founder_asks += 1,
                            Kind::Have => r.founder_haves += 1,
                        }
                    }
                }
                if !with_peer {
                    r.no_peer += 1;
                    continue;
                }
                r.judged += 1;
                if mine.is_empty() {
                    r.nothing_tried += 1;
                } else if mine.iter().all(|&(m, _)| is_founder(m)) {
                    r.founders_only += 1;
                    if self.seen.founders_only_seen.len() < 50 {
                        self.seen.founders_only_seen.push((n, hour));
                    }
                }
            }
            self.seen.rounds.entry(hour / 24).or_default().plus(&r);
        }
        if let Some(l) = self.seen.leaving.as_mut()
            && l.back_ms.is_some()
        {
            let node = &peers[LEAVER].node;
            let sub = node
                .community_subscriptions()?
                .into_iter()
                .find(|s| s.community == *community);
            let caught = sub
                .as_ref()
                .is_some_and(|s| s.state == SubscriptionState::Active && s.catch_up.is_none());
            let live = node.community_live(community)?;
            l.rounds_watched += 1;
            if !caught && !live.is_empty() {
                l.shown_early += 1;
            }
            if !live.is_empty()
                && l.first_shown_ms.is_none()
                && let Some(back) = l.back_ms
            {
                let shown: HashSet<ObjectId> = live.iter().copied().collect();
                let missing = files
                    .iter()
                    .filter(|f| f.posted_ms < back)
                    .filter_map(|f| f.record)
                    .filter(|id| Some(*id) != l.deleted && !shown.contains(id))
                    .count();
                l.first_shown_ms = Some(osp_proto::clock::now_ms());
                l.first_shown_missing = Some(missing);
            }
            if let Some(d) = l.deleted
                && live.contains(&d)
            {
                l.deleted_shown += 1;
            }
            if caught && l.caught_up_ms.is_none() {
                l.caught_up_ms = Some(osp_proto::clock::now_ms());
            }
        }
        Ok(())
    }

    /// An hour's end: the catalogue, last copies, circulation, day 5's
    /// subscribers, Kim's file, and part 5's checks.
    #[allow(clippy::too_many_arguments)]
    pub fn hour_end(
        &mut self,
        hour: i64,
        peers: &[Peer],
        held: &[Bits],
        online: &Bits,
        last_reachable: &[Vec<usize>],
        files: &[File],
        newcomers: &BTreeMap<usize, growth::Newcomer>,
        community: &CommunityId,
    ) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let posted: Vec<usize> = (0..files.len())
            .filter(|&f| files[f].posted_ms <= now)
            .collect();
        // Holders anywhere (a node away counted by what it held), and
        // subscribers' copies apart from the founders'.
        let holders: Vec<Bits> = (0..files.len())
            .map(|f| {
                (0..peers.len())
                    .filter(|&n| held.get(n).is_some_and(|h| h.contains(f)))
                    .collect()
            })
            .collect();
        let subs: Vec<Bits> = holders
            .iter()
            .map(|h| h.iter().filter(|&n| !is_founder(n)).collect())
            .collect();
        // Copies whose last subscriber holder let them go this hour.
        let went = std::mem::take(&mut self.let_go);
        for &f in &posted {
            let had = self.last_holders.get(f).is_some_and(|h| !h.is_empty());
            if had && subs[f].is_empty() {
                let lost_by: Vec<usize> = self.last_holders[f].iter().collect();
                let mut why: Vec<LetGo> = went
                    .iter()
                    .filter(|g| g.file == f && lost_by.contains(&g.node))
                    .cloned()
                    .collect();
                for &n in &lost_by {
                    if !why.iter().any(|g| g.node == n) {
                        let unsubscribed = self
                            .away_from
                            .get(&n)
                            .is_some_and(|&(from, to)| from <= now && now < to);
                        why.push(LetGo {
                            node: n,
                            file: f,
                            why: if unsubscribed {
                                "unsubscribed"
                            } else {
                                "unknown"
                            }
                            .into(),
                            wanted: None,
                            opened_since: false,
                        });
                    }
                }
                self.seen.last_copies.push(LastCopy {
                    file: f,
                    hour,
                    went: why,
                });
            }
        }
        // Part 7: files lost the hour the leavers left, other than their
        // only copies.
        if let Some(l) = self.seen.leaving.as_mut() {
            for left in l.left.iter_mut() {
                if now - left.left_ms <= HOUR_MS && left.others_lost.is_empty() {
                    left.others_lost = left
                        .held_before
                        .iter()
                        .copied()
                        .filter(|&f| !left.only_copy.contains(&f) && subs[f].is_empty())
                        .collect();
                }
            }
        }
        self.last_holders = subs.clone();
        // Hours with no reachable copy.
        let mut day = CatalogueDay {
            day: hour / 24,
            files: posted.len(),
            ..CatalogueDay::default()
        };
        for &f in &posted {
            let reachable = holders[f].iter().any(|n| online.contains(n));
            if !reachable {
                let d = self.seen.dark.entry(f).or_default();
                if holders[f].is_empty() {
                    d.none += 1;
                } else {
                    d.away += 1;
                }
                day.unreachable += 1;
            }
            if holders[f].is_empty() {
                day.nowhere += 1;
            } else if subs[f].is_empty() {
                day.only_founders += 1;
            }
        }
        if hour % 24 == 23 {
            self.seen.catalogue.push(day);
        }
        // Content in circulation when the founders left: posted or opened
        // in the 7 days before, held by a subscriber then.
        if hour == LEAVE_HOUR - 1 {
            let from = now - CIRCULATION_HOURS * HOUR_MS;
            let opened: HashSet<usize> = self
                .opens
                .iter()
                .filter(|o| o.2 >= from)
                .map(|o| o.1)
                .collect();
            self.seen.circulation = posted
                .iter()
                .copied()
                .filter(|&f| {
                    (files[f].posted_ms >= from || opened.contains(&f)) && !subs[f].is_empty()
                })
                .collect();
        }
        if hour == KEPT_HOUR - 1 {
            self.seen.circulation_lost = self
                .seen
                .circulation
                .iter()
                .copied()
                .filter(|&f| subs[f].is_empty())
                .collect();
            self.seen.circulation_judged = true;
        }
        // Day 5's subscribers.
        for (&n, c) in newcomers.iter().filter(|(n, _)| **n > SUBSCRIBERS) {
            let late = self.seen.late.entry(n).or_insert_with(|| Late {
                joined_ms: c.joined_ms,
                ..Late::default()
            });
            let node = &peers[n].node;
            if late.records_hours.is_none() && peers[n].online() {
                let live: HashSet<ObjectId> = node.community_live(community)?.into_iter().collect();
                let deleted = self.seen.leaving.as_ref().and_then(|l| l.deleted);
                let all = files
                    .iter()
                    .filter(|f| f.posted_ms < c.joined_ms)
                    .filter_map(|f| f.record)
                    .filter(|id| Some(*id) != deleted)
                    .all(|id| live.contains(&id));
                if all {
                    late.records_hours = Some((now - c.joined_ms) as f64 / HOUR_MS as f64);
                }
            }
            if late.fill_end.is_none()
                && let Some(end) = node.community_fill_ended(community)?
            {
                late.fill_end = Some(format!("{end:?}"));
                late.fill_hours =
                    Some(peers[n].online_between(c.joined_ms, now) as f64 / HOUR_MS as f64);
            }
            for days in INTRO_DAYS {
                if now - c.joined_ms >= days * DAY_MS && !late.intro.contains_key(&days) {
                    let from = now - INTRO_DAYS[1] * DAY_MS;
                    let opened: BTreeSet<usize> = self
                        .opens
                        .iter()
                        .filter(|o| o.2 >= from)
                        .map(|o| o.1)
                        .collect();
                    let theirs: HashSet<usize> = last_reachable
                        .get(n)
                        .map(|r| r.iter().copied().collect())
                        .unwrap_or_default();
                    let mut intro = Intro {
                        online_h: peers[n].online_between(c.joined_ms, now) as f64 / HOUR_MS as f64,
                        ..Intro::default()
                    };
                    for f in opened {
                        let holding: Vec<usize> = holders[f]
                            .iter()
                            .filter(|&m| m != n && !is_founder(m) && online.contains(m))
                            .collect();
                        if holding.is_empty() {
                            continue;
                        }
                        intro.files += 1;
                        let among = holding.iter().filter(|m| theirs.contains(m)).count();
                        intro.holders += among;
                        intro.with_holder += usize::from(among > 0);
                    }
                    late.intro.insert(days, intro);
                }
            }
        }
        // Kim's file.
        if let Some(k) = self.seen.kim.as_mut()
            && k.held_after_h.is_none()
            && held.get(KIM).is_some_and(|h| h.contains(k.file))
        {
            k.held_after_h =
                Some(peers[KIM].online_between(k.opened_ms, now) as f64 / HOUR_MS as f64);
        }
        // Part 5.
        if self.case == Case::Liars {
            self.lies_hour(hour, peers, held, online, files, community)?;
        }
        Ok(())
    }

    fn lies_hour(
        &mut self,
        hour: i64,
        peers: &[Peer],
        held: &[Bits],
        online: &Bits,
        files: &[File],
        community: &CommunityId,
    ) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let index: HashMap<EndpointId, usize> = peers
            .iter()
            .enumerate()
            .map(|(n, p)| (p.media, n))
            .collect();
        let Some(lies) = self.seen.lies.as_mut() else {
            return Ok(());
        };
        // A bad-data peer among the partners within 30 days of its first
        // bad data.
        for (m, p) in peers.iter().enumerate() {
            if !online.contains(m) || is_dishonest(self.case, m) {
                continue;
            }
            let partners: HashSet<usize> = p
                .node
                .community_partners(community)?
                .iter()
                .filter_map(|e| index.get(e).copied())
                .collect();
            for c in CORRUPT {
                if let Some(&first) = lies.first_bad.get(&format!("{m}>{c}"))
                    && now - first < BAD_PARTNER_DAYS * DAY_MS
                    && partners.contains(&c)
                {
                    lies.bad_partner_hours += 1;
                    lies.bad_partner_pairs.insert(format!("{m}>{c}"));
                }
            }
        }
        // The copies the nodes with damaged disks hold, damaged.
        for c in CORRUPT {
            if c >= peers.len() || !online.contains(c) {
                continue;
            }
            // A copy let go and fetched again is whole again.
            let holding = held.get(c).cloned().unwrap_or_default();
            self.damaged.retain(|&(m, f)| m != c || holding.contains(f));
            for f in holding.iter() {
                if self.damaged.contains(&(c, f)) {
                    continue;
                }
                let pieces = damage(
                    &peers[c].home,
                    &files[f].blob,
                    self.seed ^ (c as u64) << 32 ^ f as u64,
                )?;
                if let Some(pieces) = pieces {
                    self.damaged.insert((c, f));
                    lies.damaged_files += 1;
                    lies.damaged_pieces += pieces;
                }
            }
        }
        // Once a day, every honest node's copies read back and hashed.
        if hour % 24 == 23 {
            for (m, p) in peers.iter().enumerate() {
                if is_dishonest(self.case, m) {
                    continue;
                }
                for f in held
                    .get(m)
                    .map(|h| h.iter().collect::<Vec<_>>())
                    .unwrap_or_default()
                {
                    if let Some(right) = bytes_right(&p.home, &files[f].blob)? {
                        lies.checked_copies += 1;
                        lies.wrong_copies += u64::from(!right);
                    }
                }
            }
        }
        Ok(())
    }

    /// Exclusions after failed tries (part 5: honest and dishonest apart).
    pub fn excluded(&mut self, peer: Option<usize>) {
        if let Some(lies) = self.seen.lies.as_mut()
            && let Some(m) = peer
        {
            if is_dishonest(Case::Liars, m) {
                lies.dishonest_excluded += 1;
            } else {
                lies.honest_excluded += 1;
            }
        }
    }

    /// The run's end: the dishonest nodes' standing.
    pub fn finish(&mut self, peers: &[Peer], community: &CommunityId) -> Result<()> {
        if let Some(lies) = self.seen.lies.as_mut() {
            let rows = peers[ALICE].node.community_standing_rows(community)?;
            for n in LIARS.into_iter().chain(CORRUPT) {
                if n >= peers.len() {
                    continue;
                }
                let id = peers[n].node.identity().to_string();
                let row = rows.get(&id).cloned().unwrap_or_else(|| "none".into());
                lies.standing_end.insert(growth::name(n), row);
            }
        }
        Ok(())
    }
}

/// The file growth posts for both communities, and who posts it.
pub struct Shared {
    pub author: usize,
    pub birders: Option<CommunityId>,
}

/// A node outside the community that fetches a file from one node.
pub struct Probe<'a> {
    pub homes: &'a Path,
    pub net: &'a SimNet,
    pub settings: &'a SimSettings,
    pub wait: Duration,
    /// The files' size.
    pub size: u64,
}

impl Probe<'_> {
    /// Whether `from` sends `file` whole to a new node.
    async fn fetch(&self, from: &Peer, file: &File) -> Result<bool> {
        let name = format!("Probe-7-{}", osp_proto::clock::now_ms());
        let probe = Peer::start(self.homes, self.net, &name, 64, self.settings.clone()).await?;
        let addr = from.node.media_addr().await.context("no media endpoint")?;
        let got = tokio::time::timeout(
            self.wait,
            probe
                .node
                .download_blob_from(&file.blob, self.size, &[addr]),
        )
        .await;
        let home: PathBuf = probe.home.clone();
        probe.shutdown().await?;
        std::fs::remove_dir_all(&home).ok();
        Ok(matches!(got, Ok(Ok(_))))
    }
}

/// The path of a whole file's bytes in a node's store.
fn data_path(home: &Path, blob: &BlobHash) -> PathBuf {
    let hex: String = blob.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
    home.join("blobs").join("data").join(format!("{hex}.data"))
}

/// Damages about one piece in `WRONG_ONE_IN` of the stored copy: its
/// first byte flipped. The number of pieces damaged, or None if the copy
/// isn't stored as a file of its own.
fn damage(home: &Path, blob: &BlobHash, salt: u64) -> Result<Option<u64>> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let path = data_path(home, blob);
    let Ok(mut file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
    else {
        return Ok(None);
    };
    let len = file.metadata()?.len();
    let pieces = len.div_ceil(PIECE);
    let mut rng = Rng::new(salt);
    let mut damaged = 0;
    for k in 0..pieces {
        // At least one piece in each file, the rest one in ten.
        let pick = rng.below(WRONG_ONE_IN as usize) == 0 || (damaged == 0 && k + 1 == pieces);
        if !pick {
            continue;
        }
        let at = k * PIECE;
        let mut byte = [0u8; 1];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut byte)?;
        byte[0] ^= 0xff;
        file.seek(SeekFrom::Start(at))?;
        file.write_all(&byte)?;
        damaged += 1;
    }
    file.sync_data()?;
    Ok(Some(damaged))
}

/// Whether a node's stored copy has the file's bytes: None if it isn't
/// stored as a file of its own (partial, or kept inline).
fn bytes_right(home: &Path, blob: &BlobHash) -> Result<Option<bool>> {
    let path = data_path(home, blob);
    let Ok(bytes) = std::fs::read(&path) else {
        return Ok(None);
    };
    Ok(Some(blake3::hash(&bytes).as_bytes() == blob.as_bytes()))
}

// ---------------------------------------------------------------------
// The report.

/// One run, read back.
struct Run {
    saved: Saved,
    seen: Seen,
}

fn read(dir: &Path) -> Result<BTreeMap<Case, Run>> {
    let mut runs = BTreeMap::new();
    for case in Case::ALL {
        let path = dir.join(case.to_string()).join("saved.json");
        if !path.exists() {
            continue;
        }
        let saved: Saved = serde_json::from_str(&std::fs::read_to_string(&path)?)
            .with_context(|| path.display().to_string())?;
        let seen = saved
            .founders
            .clone()
            .with_context(|| format!("{} isn't a run of part 3's world", path.display()))?;
        runs.insert(case, Run { saved, seen });
    }
    Ok(runs)
}

/// The parts' report from the runs under `dir`.
pub fn report_dir(dir: &Path) -> Result<String> {
    let runs = read(dir)?;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# 4.6 parts 3, 5 and 7: the founders offline, subscribers telling lies, leaving and coming back\n"
    );
    let Some(any) = runs.values().next() else {
        let _ = writeln!(out, "No runs.");
        return Ok(out);
    };
    let s = &any.saved;
    let _ = writeln!(
        out,
        "Seed {}, {} days, test clock from {}. Part 3's world: Alice and subscribers 1 and 2 found it; Alice posts {CATALOGUE} files before anyone joins, then {} a day while online; subscribers 3 to 6 post {AUTHOR_FILES} a day each. {SUBSCRIBERS} subscribers join during day 0 and {LATE} more on day 5. Each day from day 1, {AWAY_A_DAY} subscribers go away for 6 to 48 hours and {LOWERED_A_DAY} have their budget lowered to a quarter for the day. Owners open files. Most whole copies of one file a node sends an hour: {}. Media: {}. Runs here: {}. Each run's own report (`<case>/report.md`) has the rest: transfers by cause, asking's costs, newcomers.\n",
        s.seed,
        s.days,
        osp_proto::rfc3339_from_ms(s.hour0_ms.max(0) as u64),
        growth::DAILY_FILES,
        match s.file_copies {
            0 => "no limit".to_string(),
            n => n.to_string(),
        },
        s.media.describe(),
        runs.keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
    );
    if let Some(r) = runs.get(&Case::Away) {
        part3(&mut out, r);
    }
    part5(&mut out, runs.get(&Case::Liars), runs.get(&Case::Honest));
    if let Some(r) = runs.get(&Case::Leaving) {
        part7(&mut out, r);
    }
    Ok(out)
}

fn mark(ok: bool) -> &'static str {
    if ok { "**met**" } else { "**missed**" }
}

fn hours(v: Option<f64>) -> String {
    v.map_or_else(|| "–".into(), |h| format!("{h:.1}"))
}

fn part3(out: &mut String, r: &Run) {
    let seen = &r.seen;
    let files = &r.saved.files;
    let _ = writeln!(out, "## Part 3: the author and founders offline\n");
    // Content in circulation.
    let _ = writeln!(out, "### Content in circulation stays\n");
    if seen.circulation_judged {
        let lost = &seen.circulation_lost;
        let _ = writeln!(
            out,
            "Files posted or opened in the 7 days before the founders left that a subscriber held then: {}. Held by no subscriber at the start of day 10: {} ({}).",
            seen.circulation.len(),
            lost.len(),
            mark(lost.iter().all(|f| shortfall(seen, *f)))
        );
        for f in lost {
            let why = seen
                .last_copies
                .iter()
                .rev()
                .find(|c| c.file == *f)
                .map_or_else(|| "not seen going".into(), describe_last);
            let _ = writeln!(
                out,
                "- file {f} (posted at hour {}): {why}",
                files[*f].posted_hour
            );
        }
        let _ = writeln!(
            out,
            "\nA last copy turnover let go for a wanted file is a shortfall of room, unless its owner had opened it since that file was posted: that's turnover breaking its rule, a miss.\n"
        );
    } else {
        let _ = writeln!(out, "The run didn't reach day 10: not judged.\n");
    }
    // Founders not needed.
    let _ = writeln!(out, "### Founders not needed\n");
    let mut all = Rounds::default();
    for r in seen.rounds.values() {
        all.plus(r);
    }
    let _ = writeln!(
        out,
        "Rounds after the founders left, of subscribers online with a reachable peer online other than a founder: {}. Ended with nothing tried but founders: {} ({}). Nothing tried at all (nothing to do): {}. Not judged, with no such peer: {}.\n",
        all.judged,
        all.founders_only,
        mark(all.founders_only == 0),
        all.nothing_tried,
        all.no_peer
    );
    let _ = writeln!(
        out,
        "| Day | Rounds judged | Founders only | Tries of a founder: pulls / file asks / `have` |\n| --- | --- | --- | --- |"
    );
    for (d, r) in &seen.rounds {
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} / {} / {} |",
            r.judged, r.founders_only, r.founder_pulls, r.founder_asks, r.founder_haves
        );
    }
    if !seen.founders_only_seen.is_empty() {
        let _ = writeln!(
            out,
            "\nSome of them (node, hour): {:?}",
            seen.founders_only_seen
        );
    }
    // New subscribers.
    let _ = writeln!(out, "\n### New subscribers without founders\n");
    let _ = writeln!(
        out,
        "| Subscriber | Every record held (hours from joining) | First fill: hours online at its end, how | Marks |\n| --- | --- | --- | --- |"
    );
    let mut ok = true;
    for (n, l) in &seen.late {
        let records = l.records_hours.is_some_and(|h| h <= RECORDS_HOURS);
        let fill = l.fill_hours.is_some_and(|h| h <= FILL_HOURS)
            && l.fill_end.as_deref().is_some_and(|e| e != "Deadline");
        ok &= records && fill;
        let _ = writeln!(
            out,
            "| {} | {} | {}, {} | records {}, fill {} |",
            growth::name(*n),
            hours(l.records_hours),
            hours(l.fill_hours),
            l.fill_end.as_deref().unwrap_or("not ended"),
            mark(records),
            mark(fill)
        );
    }
    let _ = writeln!(
        out,
        "\nEvery record within {RECORDS_HOURS} hours, and the first fill ended full or with every file asked about within {FILL_HOURS} hours online: {}.\n",
        mark(ok)
    );
    // Kim's file.
    let _ = writeln!(out, "### A file outside Kim's peers\n");
    match &seen.kim {
        Some(k) => {
            let held = k.held_after_h.is_some_and(|h| h <= KIM_HOURS);
            let _ = writeln!(
                out,
                "Kim opened file {} (Alice's, posted at hour {}) at hour {}. Its subscriber holders then: {} ({}), none among her reachable peers. She held it after {} hours online: {}.{}\n",
                k.file,
                files[k.file].posted_hour,
                (k.opened_ms - r.saved.hour0_ms) / HOUR_MS,
                k.holders.len(),
                k.holders
                    .iter()
                    .map(|&n| growth::name(n))
                    .collect::<Vec<_>>()
                    .join(", "),
                hours(k.held_after_h),
                mark(held),
                if k.holders.len() == 2 {
                    ""
                } else {
                    " The world had no file of Alice's with exactly 2 holders outside her peers; this one is the nearest."
                }
            );
        }
        None => {
            let _ = writeln!(
                out,
                "Not set up: no file of Alice's was outside Kim's peers.\n"
            );
        }
    }
    // The introductions.
    let _ = writeln!(out, "### The introductions connect the community\n");
    let _ = writeln!(
        out,
        "Of the files opened in the last 7 days that a subscriber online held, the share with a holder among each newcomer's reachable peers, 1, 7 and 30 days after joining, with its hours online by then.\n"
    );
    let _ = writeln!(
        out,
        "| Subscriber | Day 1 | Day 7 | Day 30 | Mark at 7 days |\n| --- | --- | --- | --- | --- |"
    );
    let mut ok = true;
    let mut judged = 0;
    for (n, l) in &seen.late {
        let cell = |d: i64| {
            l.intro.get(&d).map_or_else(
                || "–".into(),
                |i| {
                    format!(
                        "{} of {} ({:.0} h online)",
                        i.with_holder, i.files, i.online_h
                    )
                },
            )
        };
        let at7 = l.intro.get(&INTRO_MARK_DAY);
        let m = match at7 {
            Some(i) if i.online_h >= (INTRO_MARK_DAY * 12) as f64 => {
                judged += 1;
                let met = i.files == 0 || i.with_holder as f64 >= HOLDER_SHARE * i.files as f64;
                ok &= met;
                mark(met).to_string()
            }
            Some(_) => "online less than half: reported apart".into(),
            None => "not reached".into(),
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {m} |",
            growth::name(*n),
            cell(1),
            cell(7),
            cell(30)
        );
    }
    let _ = writeln!(
        out,
        "\nEvery newcomer online at least half of its first 7 days has a holder of 95% of those files among its reachable peers: {} ({judged} judged).\n",
        if judged == 0 {
            "**inconclusive**"
        } else {
            mark(ok)
        }
    );
    // Hours with no copy and the catalogue.
    catalogue(out, seen, files);
}

/// Whether a lost file's last copy went for room (a shortfall), not by
/// turnover breaking its rule.
fn shortfall(seen: &Seen, f: usize) -> bool {
    seen.last_copies
        .iter()
        .rev()
        .find(|c| c.file == f)
        .is_none_or(|c| !c.went.iter().any(|g| g.opened_since))
}

fn describe_last(c: &LastCopy) -> String {
    let parts: Vec<String> = c
        .went
        .iter()
        .map(|g| {
            let mut s = format!("{} let it go ({})", growth::name(g.node), g.why);
            if let Some(w) = g.wanted {
                let _ = write!(s, " for file {w}");
            }
            if g.opened_since {
                s.push_str(", opened since that file was posted: turnover breaking its rule");
            }
            s
        })
        .collect();
    format!(
        "last subscriber copy went at hour {}: {}",
        c.hour,
        parts.join("; ")
    )
}

fn catalogue(out: &mut String, seen: &Seen, files: &[File]) {
    let _ = writeln!(out, "### Hours with no copy\n");
    let dark: Vec<(&usize, &Dark)> = seen.dark.iter().collect();
    let mut away: Vec<f64> = dark
        .iter()
        .filter(|(_, d)| d.away > 0)
        .map(|(_, d)| f64::from(d.away))
        .collect();
    let mut none: Vec<f64> = dark
        .iter()
        .filter(|(_, d)| d.none > 0)
        .map(|(_, d)| f64::from(d.none))
        .collect();
    away.sort_by(f64::total_cmp);
    none.sort_by(f64::total_cmp);
    let _ = writeln!(
        out,
        "Files with hours with no reachable copy: {} of {}. Every holder away (or a founder gone): {} files, hours median {} / most {}. Held by no node: {} files, hours median {} / most {}.\n",
        dark.len(),
        files.len(),
        away.len(),
        show(quantile(&away, 0.5)),
        show(away.last().copied()),
        none.len(),
        show(quantile(&none, 0.5)),
        show(none.last().copied()),
    );
    let _ = writeln!(out, "### The whole catalogue\n");
    let _ = writeln!(
        out,
        "At each day's end: files posted, with no reachable copy, with no copy held by any node, and held only by the founders who left.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Files | No reachable copy | No copy anywhere | Only the founders' |\n| --- | --- | --- | --- | --- |"
    );
    for d in &seen.catalogue {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            d.day, d.files, d.unreachable, d.nowhere, d.only_founders
        );
    }
    let mut why: BTreeMap<String, usize> = BTreeMap::new();
    for c in &seen.last_copies {
        for g in &c.went {
            *why.entry(g.why.clone()).or_default() += 1;
        }
    }
    let _ = writeln!(
        out,
        "\nLast subscriber copies that went: {} times, by why: {}. Turnover decisions in all: {}; of them, a copy its owner had opened since the wanted file was posted: {}.\n",
        seen.last_copies.len(),
        why.iter()
            .map(|(k, v)| format!("{k} {v}"))
            .collect::<Vec<_>>()
            .join(", "),
        seen.turnovers,
        seen.turnovers_opened_since
    );
}

/// Each new post's minutes to 95% of the honest subscribers online.
fn reach_minutes(r: &Run) -> (Vec<f64>, usize) {
    let s = &r.saved;
    let end_hour = s.days * 24 - LEFT_OUT_HOURS;
    let mut minutes = Vec::new();
    let mut never = 0;
    for (f, file) in s.files.iter().enumerate() {
        if file.posted_hour < 24 || file.posted_hour >= end_hour {
            continue;
        }
        let Some(life) = s.post_life.get(&f) else {
            continue;
        };
        if !life.had_subscribers {
            continue;
        }
        match life.most_min {
            Some(m) => minutes.push(f64::from(m)),
            None => never += 1,
        }
    }
    minutes.sort_by(f64::total_cmp);
    (minutes, never)
}

fn part5(out: &mut String, liars: Option<&Run>, honest: Option<&Run>) {
    let _ = writeln!(out, "## Part 5: subscribers telling lies\n");
    let Some(l) = liars else {
        let _ = writeln!(out, "No run with liars.\n");
        return;
    };
    let lies = l.seen.lies.clone().unwrap_or_default();
    // The spread.
    let _ = writeln!(out, "### Lies don't stop a spread\n");
    let _ = writeln!(
        out,
        "New posts from day 1 to 6 hours before the end: minutes from the post to the first round's end at which 95% of the subscribers online that had joined before it hold it, its author, the 5 liars and the 2 with damaged disks apart, in both runs. A post that never got there counts as slower than any.\n"
    );
    let _ = writeln!(
        out,
        "| Run | Posts | Never | Median | 90th |\n| --- | --- | --- | --- | --- |"
    );
    let row = |r: &Run| {
        let (m, never) = reach_minutes(r);
        let mut all = m.clone();
        all.extend(std::iter::repeat_n(f64::INFINITY, never));
        all.sort_by(f64::total_cmp);
        (
            m.len() + never,
            never,
            quantile(&all, 0.5),
            quantile(&all, 0.9),
        )
    };
    let (n, never, med, p90) = row(l);
    let _ = writeln!(
        out,
        "| with liars | {n} | {never} | {} | {} |",
        show(med),
        show(p90)
    );
    match honest {
        Some(h) => {
            let (hn, hnever, hmed, hp90) = row(h);
            let _ = writeln!(
                out,
                "| without | {hn} | {hnever} | {} | {} |",
                show(hmed),
                show(hp90)
            );
            let allowed = |v: Option<f64>| v.map(|v| v + (v * SLOWER_SHARE).max(SLOWER_MINUTES));
            let ok = med.zip(allowed(hmed)).is_some_and(|(a, b)| a <= b)
                && p90.zip(allowed(hp90)).is_some_and(|(a, b)| a <= b);
            let _ = writeln!(
                out,
                "\nWithin 10% or {SLOWER_MINUTES} minutes of the run without liars, whichever is larger (allowed {} / {}): {}.\n",
                show(allowed(hmed)),
                show(allowed(hp90)),
                mark(ok)
            );
        }
        None => {
            let _ = writeln!(out, "\nNo run without liars to compare with.\n");
        }
    }
    // Bad bytes.
    let _ = writeln!(out, "### Bad bytes never kept\n");
    let _ = writeln!(
        out,
        "The 2 nodes with damaged disks had {} files damaged, {} pieces. iroh-blobs' store checks each piece as it serves, so they stop sending at a damaged piece rather than send it: a failing disk, not a dishonest sender, and its failed sends count as failures, not bad data. Fetch attempts ending in bad data: {} naming them, {} naming an honest node. Honest nodes' copies read back and hashed, once a day: {} checks, {} not the file's bytes ({}). A node that does send wrong bytes (a fake provider) stops being a partner in `osp-node`'s store test `bad_data_of_a_community_file_marks_its_sender_in_the_community`; this world can't make a stock node send them.\n",
        lies.damaged_files,
        lies.damaged_pieces,
        lies.bad_from_corrupt,
        lies.bad_from_honest,
        lies.checked_copies,
        lies.wrong_copies,
        mark(lies.wrong_copies == 0)
    );
    let _ = writeln!(
        out,
        "Fetch attempts at them by outcome: {}. Piece checks by whose, of which node, and how they ended: {}.\n",
        lies.corrupt_attempts
            .iter()
            .map(|(k, v)| format!("{k} {v}"))
            .collect::<Vec<_>>()
            .join(", "),
        lies.checks
            .iter()
            .map(|(k, v)| format!("{k} {v}"))
            .collect::<Vec<_>>()
            .join("; ")
    );
    let _ = writeln!(
        out,
        "Pairs where an honest node got bad data from one of them: {}. Hour ends at which one was still among that node's partners within 30 days: {} ({}){}.\n",
        lies.first_bad.len(),
        lies.bad_partner_hours,
        mark(lies.bad_partner_hours == 0),
        if lies.bad_partner_pairs.is_empty() {
            String::new()
        } else {
            format!(", pairs {:?}", lies.bad_partner_pairs)
        }
    );
    let _ = writeln!(out, "### No penalty without dishonesty\n");
    let _ = writeln!(
        out,
        "Bad data counted against an honest node: {} ({}). Exclusions after failed tries, from a node's potential peers: {} of honest nodes, {} of dishonest ones (out of reach or busy, as the churn makes them; an exclusion isn't partner standing).\n",
        lies.bad_from_honest,
        mark(lies.bad_from_honest == 0),
        lies.honest_excluded,
        lies.dishonest_excluded
    );
    let _ = writeln!(
        out,
        "The 5 who hold nothing: {} `have` answers to honest nodes, claiming {} files; fetch attempts at them by outcome: {}.\n",
        lies.liar_haves,
        lies.liar_claims,
        lies.liar_attempts
            .iter()
            .map(|(k, v)| format!("{k} {v}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(out, "### Work grants nothing\n");
    let _ = writeln!(
        out,
        "The dishonest nodes' standing at the end, as Alice's node derives it (level, status):\n"
    );
    for (n, row) in &lies.standing_end {
        let _ = writeln!(out, "- {n}: {row}");
    }
    let _ = writeln!(
        out,
        "\nMembership and vouchers, in each run's own report (the stage 5 measure), are member-issued; none of the above is.\n"
    );
}

fn part7(out: &mut String, r: &Run) {
    let _ = writeln!(out, "## Part 7: unsubscribing, and coming back\n");
    let Some(l) = &r.seen.leaving else {
        return;
    };
    let _ = writeln!(out, "### At once\n");
    let _ = writeln!(
        out,
        "| Who | Held before | Held for the community just after | A file held for it alone, fetched from it just after | While unsubscribed: requests asked / pulls that stored records from it / files sent / `have` claiming a file |\n| --- | --- | --- | --- | --- |"
    );
    let mut ok = true;
    for x in &l.left {
        let quiet = x.pulls_served == 0 && x.files_sent == 0 && x.haves_claimed == 0;
        ok &= quiet && x.held_after == 0 && x.probe_served != Some(true);
        let _ = writeln!(
            out,
            "| {}{} | {} | {} | {} | {} / {} / {} / {} |",
            growth::name(x.node),
            if x.node == FLOOR_LEAVER {
                " (under the disk floor from the hour before)"
            } else {
                ""
            },
            x.held_before.len(),
            x.held_after,
            match x.probe_served {
                Some(true) => "came",
                Some(false) => "refused",
                None => "none held",
            },
            x.asked,
            x.pulls_served,
            x.files_sent,
            x.haves_claimed
        );
    }
    let _ = writeln!(
        out,
        "\nNothing answered and the holds released: {}.\n",
        mark(ok)
    );
    let _ = writeln!(out, "### Other holds still serve\n");
    let _ = writeln!(
        out,
        "The file in both communities{}: held for both just before: {}; fetched from the leaver just after: {}. A file held for an ordinary reshare isn't set up in this world (the reshare path is social, not a community's): `db/community.rs` `community_holds_follow_live_records_and_leave_other_holds` shows a reshare's hold kept as a community's goes.\n",
        l.shared_file
            .map_or_else(String::new, |f| format!(" (file {f})")),
        l.shared_held_for_both,
        match l.shared_served_after {
            Some(true) => "**came**",
            Some(false) => "**refused**",
            None => "not tried",
        }
    );
    let _ = writeln!(out, "### Nothing is lost here\n");
    for x in &l.left {
        let _ = writeln!(
            out,
            "- {}: {} files only it held among subscribers (a replication shortfall: they go with it); files with copies elsewhere that lost every subscriber copy the hour it left: {} ({}).",
            growth::name(x.node),
            x.only_copy.len(),
            x.others_lost.len(),
            mark(x.others_lost.is_empty())
        );
    }
    let _ = writeln!(out, "\n### Coming back\n");
    let caught = l
        .caught_up_ms
        .zip(l.back_ms)
        .map(|(c, b)| (c - b) as f64 / 60_000.0);
    let _ = writeln!(
        out,
        "{} subscribed again {}; it said it had caught up after {} minutes, and first showed the community's records after {} minutes. Records posted before it came back that it didn't show then: {} ({}). Rounds it showed records while it said it was catching up: {}. The post deleted while it was away{}: shown in {} rounds of {} watched ({}).\n",
        growth::name(LEAVER),
        l.back_ms.map_or_else(
            || "never".into(),
            |b| format!("at hour {}", (b - r.saved.hour0_ms) / HOUR_MS)
        ),
        show(caught),
        show(
            l.first_shown_ms
                .zip(l.back_ms)
                .map(|(c, b)| (c - b) as f64 / 60_000.0)
        ),
        l.first_shown_missing
            .map_or_else(|| "never shown".into(), |m| m.to_string()),
        mark(l.first_shown_missing == Some(0) && l.shown_early == 0),
        l.shown_early,
        l.deleted_file
            .map_or_else(String::new, |f| format!(" (file {f})")),
        l.deleted_shown,
        l.rounds_watched,
        mark(l.deleted.is_some() && l.deleted_shown == 0)
    );
}

/// Whether node `n` is left out of part 5's spread: the dishonest nodes,
/// left out in the run without liars too, so both count the same
/// subscribers.
pub fn left_out_of_reach(case: Option<Case>, n: usize) -> bool {
    matches!(case, Some(Case::Liars | Case::Honest)) && (LIARS.contains(&n) || CORRUPT.contains(&n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cases_read_as_they_print() {
        for case in Case::ALL {
            assert_eq!(case.to_string().parse::<Case>().unwrap(), case);
        }
        assert!("as-is".parse::<Case>().is_err());
    }

    /// Subscribers 3 to 6 post 4 files a day each, at part 8's hours.
    #[test]
    fn authors_post_four_a_day() {
        let hours = author_hours(7, 3);
        for day in 0..3 {
            for a in AUTHORS {
                let n: usize = hours
                    .iter()
                    .filter(|(h, _)| **h / 24 == day)
                    .map(|(_, v)| v.iter().filter(|&&x| x == a).count())
                    .sum();
                assert_eq!(n, AUTHOR_FILES);
            }
        }
        assert!(hours.values().flatten().all(|a| AUTHORS.contains(a)));
    }

    /// A damaged copy no longer has the file's bytes, and is seen not to.
    #[test]
    fn damaged_copies_are_wrong() {
        let home = tempfile::tempdir().unwrap();
        let bytes: Vec<u8> = (0..256 * 1024).map(|i| (i % 251) as u8).collect();
        let blob = BlobHash::from_bytes(*blake3::hash(&bytes).as_bytes());
        let path = data_path(home.path(), &blob);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(bytes_right(home.path(), &blob).unwrap(), Some(true));
        let pieces = damage(home.path(), &blob, 1).unwrap().unwrap();
        assert!((1..=16).contains(&pieces));
        assert_eq!(bytes_right(home.path(), &blob).unwrap(), Some(false));
        // Not stored as a file of its own: neither damaged nor checked.
        let other = BlobHash::from_bytes([9; 32]);
        assert_eq!(damage(home.path(), &other, 1).unwrap(), None);
        assert_eq!(bytes_right(home.path(), &other).unwrap(), None);
    }
}
