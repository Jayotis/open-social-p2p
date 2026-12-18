//! Scarcity first (ADR 0047 §4.4): Kim's node keeps the copies of a
//! community's files that are scarce, not the popular ones, within the
//! community budget, and lets a copy go without many nodes letting the same
//! one go at once.
//!
//! **What it counts.** Each round it asks up to 3 of a community's reachable
//! peers, each at most once an hour, which of up to 256 of the community's
//! files they hold (`have`). An answer is a claim. Claims are checked a
//! random 1 KiB piece at a time, the files with the fewest confirmed copies
//! first, within the estimating budget: 2 checks a file and 600 on the node
//! a day. A passed check, or a peer sending part of a complete, checked
//! download, confirms a copy for 7 days (`db::community_copies`). A failed
//! check is judged by what it shows (`check_copy`): bad data costs the peer
//! its partner standing; a claim it can't back just after making it costs
//! it its claims for a while; a peer out of reach, busy, or that let its
//! copy go since it claimed it is never held to account.
//!
//! **What it fetches.** The files a community wants, fewest confirmed copies
//! elsewhere first, at random among equals, and none that already has the
//! target, within the community's share. A file that doesn't fit holds the
//! room for itself only while letting go of copies with the target could
//! make it fit; otherwise smaller files use the room, and it's first again
//! whenever room comes (`plan`).

//! **Letting a copy go**, three ways, kept apart:
//!
//! - *The node's own optimizing,* when a community's share is full and a
//!   scarcer file wants the room, or the share shrank as others grew: the
//!   held file with the most confirmed copies, if that's at least the
//!   target, waits a random delay of up to a day. Then it's let go only if
//!   the room is still needed, planned again now, and at least the target
//!   number of peers pass a fresh check, within the release budget of the
//!   target plus 2 checks. A copy whose room isn't needed any more simply
//!   stops waiting; one whose checks fall short is kept, and not picked
//!   again for 7 days. Checks from before the wait never count.
//! - *The owner's lower budget:* copies go at once until each community is
//!   within its share, the most confirmed copies first, the scarcest last.
//!   Scarcity decides the order, never whether the limit holds.
//! - *The disk under its floor:* copies go at once, the most confirmed
//!   first, until the disk would be back over it. Deletes and unsubscribing
//!   release at once too (§4.3).
//!
//! This mitigates many nodes letting the same file go together; it
//! guarantees no number of copies. A confirmed copy is an estimate of
//! availability: several endpoints may be one operator's, or serve one
//! disk.

use std::{
    collections::{BTreeSet, HashMap, hash_map::Entry},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};

use anyhow::Result;
use iroh::EndpointId;
use n0_future::{BufferedStreamExt, StreamExt, stream};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityRequest, CommunityResponse, MAX_HAVE_BLOBS},
    rpc::SubscriptionState,
};
use tracing::{debug, info};

use crate::{
    busy::is_busy,
    community_diag::{BusyPath, Heard, Noted, ScarcityCount},
    config::StorageConfig,
    db::{
        community_announce::SOURCE_ANNOUNCED_FOR_MS,
        community_budget::{MAX_FORMER, RecordBytes},
        community_copies::{
            CHECKS_PER_FILE_A_DAY, CLAIM_FRESH_MS, CONFIRMED_FOR_MS, Evidence, FRESH_CLAIM_MS,
            File, MAX_WAITING, Unheld,
        },
        now_ms,
        scarcity::{ClosedWhy, EligibleWhy},
    },
    node::Core,
    scarcity::{Check, CheckGroup, FetchWhy, Wanted},
    store::{CheckFailedAt, PieceFailure, Source},
};

/// Copies confirmed elsewhere a community's file is fetched up to, and
/// above which a copy may be let go (choice 2, from the exploratory run,
/// 2026-12-03).
pub(crate) const TARGET_COPIES: usize = 3;
/// Longest a copy picked to be let go waits before it's checked again
/// (choice 2, from the exploratory run, 2026-12-03).
pub(crate) const RELEASE_DELAY: Duration = Duration::from_secs(72 * 60 * 60);
/// Wanted files a community's plan holds room for at once, while copies
/// are let go for them: as many as copies may wait (`MAX_WAITING`), by ADR
/// 0047 §4.4 as amended 2026-12-09. Holding room for one file at a time had
/// freed room one file a node every 36 hours or so, too slow for a full
/// community's new files. Tests and the simulator may set fewer
/// (`community_room_files`).
pub(crate) const ROOM_FILES: usize = MAX_WAITING as usize;
/// Reachable peers asked `have` a community a round.
const HAVE_PEERS: usize = 3;
/// Estimating checks a community a round, within the day's budget.
const CHECKS_A_ROUND: usize = 16;
/// Releases being checked at once on the node.
const RELEASES_AT_ONCE: usize = 8;
/// Release checks beyond the target: up to the target plus 2.
const RELEASE_SPARE_CHECKS: usize = 2;
/// Wanted files of a community looked at a round, the scarcest first.
const WANTED_LOOKAHEAD: usize = 64;

/// The community budget, and what its owner is told of it.
pub(crate) struct Room {
    /// `storage.community_quota_mb`, in bytes.
    quota: AtomicU64,
    /// Communities whose share is full while a scarcer file wants the room,
    /// with no copy that can be let go for it.
    short: Mutex<BTreeSet<CommunityId>>,
    /// Whether the disk was under its floor in the last round, so copies
    /// were let go and nothing fetched.
    under_floor: AtomicBool,
    /// Below this much free disk, copies go at once.
    floor: AtomicU64,
    /// Each community's room for records this round (ADR 0047 §4.5).
    pub(crate) records: Mutex<crate::community_budget::RecordRooms>,
    /// Communities catching up none of whose peers answered last round.
    pub(crate) unanswered: Mutex<BTreeSet<CommunityId>>,
    /// Community files being fetched now, and the most there have been at
    /// once.
    pub(crate) fetching: AtomicUsize,
    pub(crate) most_fetching: AtomicUsize,
    /// When this node last told a peer it holds each community file, in a
    /// `have` answer, within the claim hold; and when the node started, as
    /// claims made before it stopped aren't kept.
    claimed: Mutex<HashMap<(CommunityId, BlobHash), i64>>,
    started_ms: i64,
}

impl Room {
    pub(crate) fn new(storage: &StorageConfig) -> Self {
        Self {
            quota: AtomicU64::new(storage.community_quota_mb << 20),
            short: Mutex::new(BTreeSet::new()),
            under_floor: AtomicBool::new(false),
            floor: AtomicU64::new(crate::health::LOW_DISK_BYTES),
            records: Mutex::new(Default::default()),
            unanswered: Mutex::new(BTreeSet::new()),
            fetching: AtomicUsize::new(0),
            most_fetching: AtomicUsize::new(0),
            claimed: Mutex::new(HashMap::new()),
            started_ms: now_ms(),
        }
    }

    /// Sets the disk floor: `SimSettings::community_disk_floor`, and tests.
    pub(crate) fn set_floor(&self, bytes: u64) {
        self.floor.store(bytes, Ordering::Relaxed);
    }

    pub(crate) fn quota(&self) -> u64 {
        self.quota.load(Ordering::Relaxed)
    }

    pub(crate) fn set_short(&self, community: &CommunityId, short: bool) {
        mark(&self.short, community, short);
    }

    /// Whether the disk was under its floor in the last round: nothing
    /// comes in.
    pub(crate) fn under_floor(&self) -> bool {
        self.under_floor.load(Ordering::Relaxed)
    }

    /// Whether `community` wants more room than its share for its files.
    pub(crate) fn is_short(&self, community: &CommunityId) -> bool {
        self.short
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(community)
    }

    /// What the owner should know, in plain words.
    pub(crate) fn problems(&self) -> Vec<String> {
        let mut problems: Vec<String> = self
            .short
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|c| {
                format!(
                    "community {} wants more room than its share of storage.community_quota_mb",
                    c.fmt_short()
                )
            })
            .collect();

        if self.under_floor.load(Ordering::Relaxed) {
            problems.push(
                "the disk is nearly full, so copies kept for communities are being let go".into(),
            );
        }
        problems
    }
}

/// Peers nothing current is known of that a fetch may try, after the
/// known holders (ADR 0047 §4.4, amended 2026-12-07): as many as a round
/// asks `have`.
pub(crate) const EXPLORE_A_FETCH: usize = HAVE_PEERS;

/// What a fetching node knew of a source it offered (ADR 0047 §4.4,
/// amended 2026-12-07).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceTier {
    /// Its copy confirmed in the last 7 days: a piece checked, or part of
    /// a checked download sent.
    Confirmed = 0,
    /// It claimed the file in a `have` answer in the last 2 hours.
    Claimed = 1,
    /// Nothing current known of its copy: tried to find out.
    Explored = 2,
    /// Not a peer: the media endpoint of the node of an author of a post
    /// using the file, as the newest profile of theirs held names it (ADR
    /// 0047 item 5). Asked after the peers and the named hosts.
    Author = 3,
    /// Not a peer: a host an author's node named when it was busy for the
    /// file (ADR 0047, part E), for that file only. Asked after the peers,
    /// before the authors' nodes.
    Named = 4,
    /// It announced the file in the last 24 hours (ADR 0047, amended
    /// 2026-12-13). Asked after the confirmed and claimed, before any
    /// explored peer, named host or author's node.
    Announced = 5,
}

/// Whether `e` makes its peer a known holder of the file at `now`: one
/// `rank_sources` puts before the peers it explores.
pub(crate) fn known_holder(e: &Evidence, now: i64) -> bool {
    !e.unheld
        && (e.confirmed_ms.is_some_and(|t| t >= now - CONFIRMED_FOR_MS)
            || e.claimed_ms.is_some_and(|t| t >= now - CLAIM_FRESH_MS)
            || e.announced_ms
                .is_some_and(|t| t >= now - SOURCE_ANNOUNCED_FOR_MS))
}

/// Where a file to fetch may come from just now (`Core::sourcing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sourcing {
    /// A ready peer may send it.
    Now,
    /// Only peers waiting out a busy delay may (§4.2, busy peers).
    Waiting,
    /// No ready peer may.
    None,
}

/// One fetch's sources in the order they're asked, and the peers ready
/// that it left out.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Ranked {
    pub sources: Vec<(EndpointId, SourceTier)>,
    /// Left out: each said lately it doesn't hold the file, or couldn't
    /// be reached for it, and hasn't claimed it since.
    pub avoided: usize,
    /// Peers nothing current is known of, past `EXPLORE_A_FETCH`.
    pub unexplored: usize,
}

/// Orders the reachable peers `ready` as sources of one file by what
/// `known` says of each one's copy at `now` (ADR 0047 §4.4, amended
/// 2026-12-07): those confirmed in the last 7 days, then those that claimed
/// it in the last 2 hours, then those that announced it in the last 24
/// (amended 2026-12-13), each at random among equals; then up to
/// `explore` of those nothing current is known of, at random:
/// `EXPLORE_A_FETCH` under variant A, none under ADR 0051's B to E. A
/// peer whose latest word is against the file (`Evidence::unheld`) is left
/// out, whatever it passed before; a claim or a confirmation after that
/// word brings it back. Nothing here is held against a peer.
pub(crate) fn rank_sources(
    ready: Vec<EndpointId>,
    known: &HashMap<EndpointId, Evidence>,
    now: i64,
    explore: usize,
) -> Ranked {
    let mut tiers: [Vec<EndpointId>; 4] = Default::default();
    let mut avoided = 0;
    for peer in ready {
        let e = known.get(&peer).copied().unwrap_or_default();
        if e.unheld {
            avoided += 1;
        } else if e.confirmed_ms.is_some_and(|t| t >= now - CONFIRMED_FOR_MS) {
            tiers[0].push(peer);
        } else if e.claimed_ms.is_some_and(|t| t >= now - CLAIM_FRESH_MS) {
            tiers[1].push(peer);
        } else if e
            .announced_ms
            .is_some_and(|t| t >= now - SOURCE_ANNOUNCED_FOR_MS)
        {
            tiers[2].push(peer);
        } else {
            tiers[3].push(peer);
        }
    }
    let [confirmed, claimed, announced, unknown] = tiers.map(crate::community::shuffled);
    let unexplored = unknown.len().saturating_sub(explore);
    let sources = confirmed
        .into_iter()
        .map(|p| (p, SourceTier::Confirmed))
        .chain(claimed.into_iter().map(|p| (p, SourceTier::Claimed)))
        .chain(announced.into_iter().map(|p| (p, SourceTier::Announced)))
        .chain(
            unknown
                .into_iter()
                .take(explore)
                .map(|p| (p, SourceTier::Explored)),
        )
        .collect();
    Ranked {
        sources,
        avoided,
        unexplored,
    }
}

/// A file, with the peers whose copies a node counts confirmed elsewhere
/// and when each was confirmed: the node's estimate of it, for `osp-sim`.
pub type FileEstimate = (BlobHash, Vec<(EndpointId, i64)>);

/// Why ordinary distribution passed over a wanted file in a round
/// (`CommunityDecision::Passed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassedWhy {
    /// Waiting out its own wait (ADR 0047, amended 2026-12-11).
    FileWaiting,
    /// Only peers waiting out a busy delay may send it (`Sourcing::Waiting`).
    SourcesBusy,
    /// No ready peer, named host or author's node may (`Sourcing::None`).
    NoSource,
    /// The round's fetches were all taken by files before it; its sources
    /// weren't looked at.
    Slots,
}

/// One of a node's community decisions, kept for `osp-sim` with
/// `SimSettings::record_community_decisions` (ADR 0047 §4.6). Times are the
/// test clock's; `newest_ms` is the newest confirmation counted in the
/// estimate the decision used, none if no copy was confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommunityDecision {
    /// A file planned to be fetched, with the copies counted elsewhere,
    /// and under ADR 0051's variants B to E the fresh claims of peers not
    /// confirmed, and why it was eligible.
    Fetch {
        community: CommunityId,
        blob: BlobHash,
        copies: usize,
        newest_ms: Option<i64>,
        claimed: usize,
        why: FetchWhy,
        at_ms: i64,
    },
    /// A file's deferral made it eligible to copy (ADR 0051, B to E): it
    /// was to copy, or waited 24 hours of the node online. Online times
    /// are the node's own running time.
    Eligible {
        community: CommunityId,
        blob: BlobHash,
        why: EligibleWhy,
        began_online_ms: i64,
        online_ms: i64,
        at_ms: i64,
    },
    /// A file's deferral closed (ADR 0051, B to E): its confirmed copies
    /// reached the target, the node held it, or no live record used it.
    DeferralClosed {
        community: CommunityId,
        blob: BlobHash,
        why: ClosedWhy,
        began_online_ms: i64,
        eligible_online_ms: Option<i64>,
        online_ms: i64,
        at_ms: i64,
    },
    /// One source tried for a fetch: what the node knew of it, and how
    /// the attempt ended ("Completed", "NotHosting", "Busy", ...); with
    /// "NotHosting", whether it sent part of the file first.
    Attempt {
        community: CommunityId,
        blob: BlobHash,
        peer: EndpointId,
        tier: SourceTier,
        outcome: String,
        partial: bool,
        at_ms: i64,
    },
    /// A wanted file with no room: the one the room is held for while
    /// copies wait to go, or one too large to fit.
    NoRoom {
        community: CommunityId,
        blob: BlobHash,
        at_ms: i64,
    },
    /// A held copy picked to be let go after its delay.
    Pick {
        community: CommunityId,
        blob: BlobHash,
        copies: usize,
        newest_ms: Option<i64>,
        at_ms: i64,
        due_ms: i64,
    },
    /// A picked copy checked again after its delay: the peers that passed
    /// a fresh check, how many were checked, and whether it went.
    Retire {
        community: CommunityId,
        blob: BlobHash,
        passed: Vec<EndpointId>,
        checked: usize,
        went: bool,
        at_ms: i64,
    },
    /// A copy that stopped waiting as its room wasn't needed any more.
    Unneeded {
        community: CommunityId,
        blob: BlobHash,
        at_ms: i64,
    },
    /// A copy let go at once: the owner's limits or the disk floor.
    AtOnce {
        community: CommunityId,
        blob: BlobHash,
        at_ms: i64,
    },
    /// A file of `post`, written through this node, held as its own: kept
    /// whatever turnover, the budget or the disk floor do (ADR 0047,
    /// amended 2026-12-10).
    OwnKept {
        community: CommunityId,
        blob: BlobHash,
        post: osp_proto::ObjectId,
        at_ms: i64,
    },
    /// A copy let go at once to make room for a wanted file, the least
    /// lately used (ADR 0047, amended 2026-12-10): when it was last used,
    /// served or opened, or came. `for_record` if it went for a checked
    /// record instead, as records come before copies (amended 2026-12-11).
    /// `wanted` is the file it made room for; none for a record.
    TurnedOver {
        community: CommunityId,
        blob: BlobHash,
        used_ms: Option<i64>,
        for_record: bool,
        wanted: Option<BlobHash>,
        at_ms: i64,
    },
    /// What a stopped fetch left of a file, let go (ADR 0047, amended
    /// 2026-12-11): stalled, for `wanted`'s room, or with none `wanted` as
    /// the community was left or fell behind on its records.
    PartLetGo {
        community: CommunityId,
        blob: BlobHash,
        bytes: u64,
        wanted: Option<BlobHash>,
        at_ms: i64,
    },
    /// Hosts an author's node named for a file it answered busy for (ADR
    /// 0047, part E), from `author`, its media endpoint.
    Named {
        community: CommunityId,
        blob: BlobHash,
        author: EndpointId,
        hosts: Vec<EndpointId>,
        at_ms: i64,
    },
    /// A piece check of an announced copy of one of the owner's files (ADR
    /// 0047, part E): passed, failed, or `None` when it couldn't reach the
    /// announcer or found it busy.
    AnnouncerChecked {
        community: CommunityId,
        blob: BlobHash,
        announcer: EndpointId,
        passed: Option<bool>,
        at_ms: i64,
    },
    /// A new post's file whose fetches failed, picked again (ADR 0047, part
    /// F): in its place behind the rest, or by the starvation guard
    /// (`guard`). Its failures so far, the first and the latest.
    FailedPicked {
        community: CommunityId,
        blob: BlobHash,
        fails: u32,
        first_ms: i64,
        last_ms: i64,
        guard: bool,
        at_ms: i64,
    },
    /// A wanted file ordinary distribution looked at this round and didn't
    /// fetch, and why; kept only with `SimSettings::record_passed`, to trace
    /// a slow file. A file with no room is `NoRoom`.
    Passed {
        community: CommunityId,
        blob: BlobHash,
        why: PassedWhy,
        at_ms: i64,
    },
    /// A newcomer's first fill ended (ADR 0047, amended 2026-12-10), with
    /// what it knew: files asked of enough peers, of those held by none and
    /// by one, files left unknown, and the online time it took.
    FillEnded {
        community: CommunityId,
        why: crate::db::community_fill::FillEnd,
        known: usize,
        held_by_none: usize,
        held_by_one: usize,
        unknown: usize,
        online_ms: i64,
        at_ms: i64,
    },
    /// The own hold on a file of `post` let go: its author deleted it.
    OwnLetGo {
        community: CommunityId,
        blob: BlobHash,
        post: osp_proto::ObjectId,
        at_ms: i64,
    },
    /// A pull of the community's records from a peer, in a round or as an
    /// announcement brought it: the records stored from it, and whether it
    /// served something (None if it failed: out of reach, busy or broken).
    Pulled {
        community: CommunityId,
        peer: EndpointId,
        records: usize,
        served: Option<bool>,
        at_ms: i64,
    },
    /// A `have` asked of a peer: the files asked about, and those it
    /// claimed. None claimed if it didn't answer.
    Have {
        community: CommunityId,
        peer: EndpointId,
        asked: Vec<BlobHash>,
        held: Vec<BlobHash>,
        at_ms: i64,
    },
    /// A piece check of a peer's copy, estimating or releasing, and how it
    /// failed if it did. An unreachable one also says where it stopped
    /// ("out of time connecting", "failed later", ...) and the innermost
    /// cause of its error; one that failed after connecting, how its
    /// connection had closed ("closed before handed over: by this node",
    /// ...).
    Check {
        community: CommunityId,
        blob: BlobHash,
        peer: EndpointId,
        releasing: bool,
        failed: Option<String>,
        stopped: Option<String>,
        cause: Option<String>,
        closed: Option<String>,
        at_ms: i64,
    },
}

/// Adds `community` to `set`, or takes it out.
pub(crate) fn mark(set: &Mutex<BTreeSet<CommunityId>>, community: &CommunityId, on: bool) {
    let mut set = set.lock().unwrap_or_else(|e| e.into_inner());
    if on {
        set.insert(*community);
    } else {
        set.remove(community);
    }
}

/// A community's place in the budget for one round, in bytes: what it
/// holds, records and files, and its share.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Share {
    pub held: u64,
    /// Of `held`, what stopped fetches left of files (ADR 0047, amended
    /// 2026-12-11): counted as copies are, but no record takes their room.
    pub parts: u64,
    pub share: u64,
    /// Its records and files held, and the files it would fetch, those
    /// under the target, within the owner's cap on it.
    pub want: u64,
    /// The share it would have if it wanted more: what its records may
    /// grow to.
    pub ceiling: u64,
    pub records: RecordBytes,
    /// The owner's cap on it.
    pub limit: Option<u64>,
}

/// The room left for fetching in one round.
#[derive(Debug, Default, Clone)]
pub(crate) struct Budget {
    pub shares: HashMap<CommunityId, Share>,
    /// The quota less everything held for communities and former ones.
    pub left: u64,
    /// The quota less former subscriptions' remains: what's shared out.
    pub quota: u64,
}

impl Budget {
    /// Room `community` has free now: within its share and the quota.
    pub(crate) fn free(&self, community: &CommunityId) -> u64 {
        self.shares
            .get(community)
            .map_or(0, |s| s.share.saturating_sub(s.held).min(self.left))
    }

    /// `community`'s room for media: its share less its records. The files
    /// the owner opened keep their place within their share of it (ADR
    /// 0047, amended 2026-12-12).
    pub(crate) fn media_room(&self, community: &CommunityId) -> u64 {
        self.shares
            .get(community)
            .map_or(0, |s| s.share.saturating_sub(s.records.all))
    }

    /// Bytes `community` holds past its share, as others grew.
    fn over(&self, community: &CommunityId) -> u64 {
        self.shares
            .get(community)
            .map_or(0, |s| s.held.saturating_sub(s.share))
    }

    /// Gives back `size` that `community` held, let go.
    pub(crate) fn give_back(&mut self, community: &CommunityId, size: u64) {
        if let Some(s) = self.shares.get_mut(community) {
            let size = size.min(s.held);
            s.held -= size;
            self.left += size;
        }
    }

    /// Takes `size` from `community`'s share and the quota if both have it.
    pub(crate) fn take(&mut self, community: &CommunityId, size: u64) -> bool {
        let Some(s) = self.shares.get_mut(community) else {
            return false;
        };
        if s.held + size > s.share || size > self.left {
            return false;
        }
        s.held += size;
        self.left -= size;
        true
    }
}

/// Each community's share of `quota` by what it wants: the level cut of
/// ADR 0046 §3.2a, so a community wanting less than an even share keeps all
/// of it, and the rest is shared among the larger ones.
pub(crate) fn shares_of(wants: &[(CommunityId, u64)], quota: u64) -> HashMap<CommunityId, u64> {
    let sizes: Vec<(CommunityId, usize)> = wants
        .iter()
        .map(|(c, w)| (*c, usize::try_from(*w).unwrap_or(usize::MAX)))
        .collect();
    let mut shares: HashMap<CommunityId, u64> = wants.iter().copied().collect();
    for (c, cut) in crate::db::evidence::order::tag_targets(&sizes, quota as usize) {
        shares.insert(c, cut as u64);
    }
    shares
}

/// What a community would do with its room, the scarcest files first.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    /// Files that fit, in order.
    pub fetch: Vec<File>,
    /// The files that don't fit now but can, once copies with the target
    /// are let go, in order. The free room is held for the first, and
    /// smaller files after it wait. Those after the first hold room to come
    /// from copies let go, up to the node's `community_room_files` in all
    /// (`ROOM_FILES`).
    pub waiting_for: Vec<File>,
    /// Bytes to let go: what the files in `waiting_for` lack, and anything
    /// held past the community's share.
    pub need: u64,
    /// The part of `need` for the first file in `waiting_for`, with
    /// anything held past the share: until copies waiting to go cover it,
    /// the scarcest file can't get room.
    pub first_need: u64,
    /// Whether a wanted file can't fit even with every copy that could go
    /// gone: smaller files go on past it, and it's first when room comes.
    pub too_large: bool,
    /// The files too large to fit, passed over for now.
    pub passed_over: Vec<BlobHash>,
}

/// Plans `wanted`, the scarcest first, in `budget`, taking room for each
/// that fits. One that doesn't fit holds the free room only while letting
/// go of `releasable` bytes could make it fit; otherwise it's passed over
/// for now, so an oversized file never leaves the room unused, and it's
/// still first whenever room comes. After the first that holds room, the
/// next ones in order hold room too, each while what's left of
/// `releasable` covers it, up to `holds` files in all; the first that
/// can't stops them.
fn plan(
    community: &CommunityId,
    wanted: Vec<File>,
    budget: &mut Budget,
    releasable: u64,
    holds: usize,
) -> Plan {
    let mut plan = Plan {
        need: budget.over(community),
        ..Plan::default()
    };
    let mut releasable = releasable;
    for f in wanted {
        if plan.waiting_for.is_empty() {
            if budget.take(community, f.size) {
                plan.fetch.push(f);
                continue;
            }
            let free = budget.free(community);
            if f.size <= free + releasable {
                let lack = f.size.saturating_sub(free);
                plan.need += lack;
                plan.first_need = plan.need;
                releasable -= lack;
                plan.waiting_for.push(f);
            } else {
                plan.too_large = true;
                plan.passed_over.push(f.blob);
            }
            continue;
        }
        if plan.waiting_for.len() >= holds || f.size > releasable {
            break;
        }
        plan.need += f.size;
        releasable -= f.size;
        plan.waiting_for.push(f);
    }
    plan
}

/// Until when a copy must stay, if past `now`: `hold` after the last time
/// the node told a peer it holds it (`claimed`), or after it started.
fn held_until(claimed: Option<i64>, started: i64, hold: Duration, now: i64) -> Option<i64> {
    let hold = hold.as_millis() as i64;
    if hold == 0 {
        return None;
    }
    let until = claimed.unwrap_or(started).max(started) + hold;
    (until > now).then_some(until)
}

/// A random time within `delay` of `now`.
fn due_within(now: i64, delay: Duration) -> i64 {
    now + (crate::sync::random_fraction() * delay.as_millis() as f64) as i64
}

impl Core {
    fn target_copies(&self) -> usize {
        self.sim.community_copies.max(1)
    }

    fn recording(&self) -> bool {
        self.sim.record_community_decisions
    }

    /// Keeps `decision` for the simulator, if it's recording.
    pub(crate) fn record(&self, decision: impl FnOnce() -> Result<CommunityDecision>) {
        if !self.recording() {
            return;
        }
        match decision() {
            Ok(d) => self
                .community_decisions
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(d),
            Err(e) => debug!("recording a community decision: {e:#}"),
        }
    }

    /// How `community`'s room is taken at `now`: its share, records and
    /// vouchers, the files its owner opened in and past their share, the
    /// automatic copies and the parts. Read only; for `osp-sim`.
    pub(crate) fn room_split(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<crate::db::community_distribution::RoomSplit> {
        let budget = self.community_budget(now)?;
        let Some(s) = budget.shares.get(community) else {
            return Ok(Default::default());
        };
        let mut split = self
            .db
            .room_split(community, budget.media_room(community))?;
        split.share = s.share;
        split.records = s.records.all;
        split.parts = s.parts;
        Ok(split)
    }

    /// The budget at `now` (ADR 0047 §4.5): every subscription's share,
    /// paused ones included, as what they hold counts against it. Each
    /// wants its records, the files it holds and those it would fetch,
    /// within the owner's cap on it, and the quota less former
    /// subscriptions' remains is cut level from the top. Its ceiling is the
    /// share it would have if it wanted more, never past its cap.
    pub(crate) fn community_budget(&self, now: i64) -> Result<Budget> {
        let target = self.target_copies();
        let former: u64 = self
            .db
            .former_subscriptions()?
            .iter()
            .map(|(_, bytes)| bytes)
            .sum();
        let quota = self.community_room.quota().saturating_sub(former);
        let mut rows = Vec::new();
        for sub in self.db.subscriptions()? {
            if sub.state == SubscriptionState::Checking {
                continue;
            }
            // What stopped fetches left counts as held.
            let parts = self.part_bytes(&sub.community);
            // Under ADR 0051's variants B to E, only eligible files with a
            // known holder are wanted.
            let (media, media_want) = if !self.sim.community_counting {
                // Ordinary distribution: what it holds, and the new and
                // opened files it lacks.
                let held = self.db.community_held_bytes(&sub.community)?;
                let since = now - self.sim.community_new_for.as_millis() as i64;
                // What they lack: their parts are counted as held.
                let wanted: u64 = self
                    .db
                    .distribution_wanted(&sub.community, since, usize::MAX, None)?
                    .iter()
                    .map(|w| w.size - self.part_bytes_of(&sub.community, &w.blob).min(w.size))
                    .sum();
                // A newcomer's first fill wants the files it found too.
                let found = self.fill_wanted_bytes(&sub.community)?;
                (held, held + wanted + found)
            } else if self.sim.scarcity.states() {
                let held = self.db.community_held_bytes(&sub.community)?;
                let wanted: u64 = self
                    .wanted(&sub.community, now, usize::MAX, false)?
                    .iter()
                    .map(|w| w.file.size)
                    .sum();
                (held, held + wanted)
            } else {
                self.db.community_wants(&sub.community, now, target)?
            };
            let records = self.db.community_record_bytes(&sub.community)?;
            let limit = sub.limit_mb.map(|mb| mb.saturating_mul(1 << 20));
            // One that passed records over for room wants more than it
            // holds: as much as it may have.
            let want = if sub.behind {
                limit.unwrap_or(quota)
            } else {
                records.all + media_want + parts
            }
            .min(limit.unwrap_or(u64::MAX));
            rows.push((
                sub.community,
                media + parts + records.all,
                want,
                records,
                limit,
                parts,
            ));
        }
        let wants: Vec<(CommunityId, u64)> = rows.iter().map(|r| (r.0, r.2)).collect();
        let shares = shares_of(&wants, quota);
        let total: u64 = rows.iter().map(|r| r.1).sum();
        let mut out = HashMap::new();
        for (c, held, want, records, limit, parts) in rows {
            let more: Vec<(CommunityId, u64)> = wants
                .iter()
                .map(|&(o, w)| (o, if o == c { limit.unwrap_or(quota) } else { w }))
                .collect();
            let ceiling = shares_of(&more, quota).get(&c).copied().unwrap_or(0);
            out.insert(
                c,
                Share {
                    held,
                    parts,
                    share: shares.get(&c).copied().unwrap_or(0),
                    want,
                    ceiling,
                    records,
                    limit,
                },
            );
        }
        Ok(Budget {
            shares: out,
            left: quota.saturating_sub(total),
            quota,
        })
    }

    /// The owner's limits, at once (ADR 0047 §4.4): with the disk under its
    /// floor, copies go, the most confirmed copies elsewhere first, until it
    /// would be back over; and with more held than the budget, as after the
    /// owner lowered it, each community over its share lets copies go, the
    /// scarcest last, until it's within it. Neither waits or checks.
    pub(crate) async fn fit_community_room(&self) -> Result<()> {
        let now = now_ms();
        self.db.prune_copies(now)?;
        self.db.prune_scarcity(now)?;
        self.db
            .prune_use(now, self.sim.community_new_for.as_millis() as i64)?;
        self.db.prune_failed(now)?;
        self.db.prune_file_waits(now)?;
        self.db
            .prune_announcements(now, self.sim.community_new_for.as_millis() as i64)?;
        self.fit_parts()?;
        let mut freed = Vec::new();
        let floor = self.community_room.floor.load(Ordering::Relaxed);
        let under = self.store.disk_free().is_some_and(|free| free < floor);
        self.community_room
            .under_floor
            .store(under, Ordering::Relaxed);
        if let Some(free) = self.store.disk_free()
            && free < floor
        {
            let mut need = floor - free;
            // What stopped fetches left goes first: no one can use it yet.
            need = need.saturating_sub(self.let_go_parts(None, need));
            let mut held = Vec::new();
            for sub in self.db.subscriptions()? {
                for f in self.db.held_for(&sub.community, now)? {
                    held.push((sub.community, f));
                }
            }
            held.sort_by_key(|(_, f)| std::cmp::Reverse(f.copies));
            for (c, f) in held {
                if need == 0 {
                    break;
                }
                // A copy something else keeps frees nothing: own posts,
                // replicas and distributions come before community holds.
                let kept_otherwise = self.db.holds(&f.blob)?.is_some_and(|(kinds, _)| {
                    kinds.iter().any(|k| *k != crate::db::BlobClass::Community)
                });
                if kept_otherwise {
                    continue;
                }
                if let Some(gone) = self.db.release_community_file(&c, &f.blob)? {
                    need = need.saturating_sub(f.size);
                    freed.push(gone);
                }
                self.record(|| {
                    Ok(CommunityDecision::AtOnce {
                        community: c,
                        blob: f.blob,
                        at_ms: now,
                    })
                });
            }
            info!(
                files = freed.len(),
                "the disk is under its floor: copies kept for communities let go"
            );
        }
        let mut budget = self.community_budget(now)?;
        if self.fit_former(&budget)? {
            budget = self.community_budget(now)?;
        }
        freed.extend(self.fit_shares(&budget, now)?);
        self.store.let_go(&freed).await;
        let budget = self.community_budget(now)?;
        self.refresh_record_rooms(&budget)?;
        Ok(())
    }

    /// Former subscriptions' remains go first, the oldest first: past 100
    /// of them, or while the subscriptions in `budget` want their room.
    /// True if any went.
    pub(crate) fn fit_former(&self, budget: &Budget) -> Result<bool> {
        let quota = self.community_room.quota();
        let wanted: u64 = budget.shares.values().map(|s| s.want.max(s.held)).sum();
        let former = self.db.former_subscriptions()?;
        let mut kept: u64 = former.iter().map(|(_, bytes)| bytes).sum();
        let mut count = former.len();
        let mut removed = false;
        for (c, bytes) in former {
            if count <= MAX_FORMER && kept + wanted <= quota {
                break;
            }
            self.db.remove_former(&c)?;
            kept = kept.saturating_sub(bytes);
            count -= 1;
            removed = true;
        }
        Ok(removed)
    }

    /// Each community within its share where it must be: with more held
    /// than the budget, as after the owner lowered it, or more than the
    /// owner's cap on it, files go at once, the scarcest last. Records go
    /// at once too when they alone are past the share and the room is
    /// wanted, by the budget or by a community short of its share; if even
    /// the essential ones don't fit, the community is paused with nothing
    /// over. Files past a share otherwise go by the staggered path.
    /// Returns the files nothing holds now.
    fn fit_shares(&self, budget: &Budget, now: i64) -> Result<Vec<BlobHash>> {
        let mut freed = Vec::new();
        // The owner's records are the last ordinary ones to go.
        let owner = self.signer.identity().to_string();
        let total: u64 = budget.shares.values().map(|s| s.held).sum();
        let short: u64 = budget
            .shares
            .values()
            .map(|s| s.share.saturating_sub(s.held))
            .sum();
        let wanted = short > budget.left;
        for (c, s) in &budget.shares {
            if s.held <= s.share {
                continue;
            }
            let must = total > budget.quota || s.limit.is_some_and(|l| s.held > l);
            if !must && !wanted {
                continue;
            }
            if must {
                // What stopped fetches left goes before any copy.
                let mut held = s
                    .held
                    .saturating_sub(self.let_go_parts(Some(c), s.held - s.share));
                for f in self.db.held_for(c, now)? {
                    if held <= s.share {
                        break;
                    }
                    if let Some(gone) = self.db.release_community_file(c, &f.blob)? {
                        freed.push(gone);
                    }
                    self.record(|| {
                        Ok(CommunityDecision::AtOnce {
                            community: *c,
                            blob: f.blob,
                            at_ms: now,
                        })
                    });
                    held = held.saturating_sub(f.size);
                }
                debug!(
                    community = %c.fmt_short(),
                    "over its share of a lowered budget: copies let go"
                );
            }
            if s.records.all <= s.share {
                continue;
            }
            // Over with its essential records alone: the oldest expired
            // vouchers go first, chain links too, and the node is a partial
            // history carrier from then (ADR 0048, "Keeping the chain").
            let trimmed = if s.records.essential > s.share {
                self.db
                    .trim_voucher_chain(c, s.records.essential - s.share, now)?
            } else {
                None
            };
            if let Some(gone) = trimmed {
                let rest = self.db.remove_ordinary_records(
                    c,
                    (s.records.all - gone).saturating_sub(s.share),
                    Some(owner.as_str()),
                )?;
                freed.extend(self.db.release_unused_community_files(c)?);
                info!(
                    community = %c.fmt_short(),
                    bytes = gone + rest,
                    "its records were past its share: other records and the oldest \
                     membership vouchers removed; it keeps only recent membership history"
                );
            } else if s.records.essential > s.share {
                // The founding record stays, with a tombstone for each
                // delete, if they fit: what was deleted can't show again.
                let keep = self
                    .db
                    .paused_remains_bytes(c)?
                    .is_some_and(|b| b <= s.share);
                self.db.pause_for_room(c, keep)?;
                freed.extend(self.db.release_community(c)?);
                info!(
                    community = %c.fmt_short(),
                    "its essential records don't fit its share: paused, and its records removed"
                );
            } else {
                let gone = self.db.remove_ordinary_records(
                    c,
                    s.records.all - s.share,
                    Some(owner.as_str()),
                )?;
                freed.extend(self.db.release_unused_community_files(c)?);
                info!(
                    community = %c.fmt_short(),
                    bytes = gone,
                    "its records were past its share: the oldest removed"
                );
            }
        }
        Ok(freed)
    }

    /// Asks up to 3 of `community`'s reachable peers, each at most once an
    /// hour, which of its files they hold, then checks a piece of the
    /// claims due a check, within the estimating budget.
    pub(crate) async fn survey_copies(&self, community: &CommunityId) -> Result<()> {
        let now = now_ms();
        let peers = crate::community::shuffled(self.db.reachable_ready(community, now)?);
        // Under ADR 0051's variants B to E, the files that need answers
        // are asked about first, within the same `have`s.
        let first = if self.sim.scarcity.states() {
            self.unresolved(community, now)?
        } else {
            Default::default()
        };
        let mut asked = 0;
        for peer in peers {
            if asked == HAVE_PEERS || !self.db.subscription_active(community)? {
                break;
            }
            // A peer that answered busy lately waits out its delay (§4.2, busy peers).
            if self.db.claims_doubted(community, &peer, now)?
                || self.waiting_for(&peer, BusyPath::Have)
                || !self.db.take_have_turn(community, &peer, now_ms())?
            {
                continue;
            }
            asked += 1;
            let files = self.db.files_to_ask(community, MAX_HAVE_BLOBS, &first)?;
            if files.is_empty() {
                return Ok(());
            }
            let answer = self.ask_have(community, peer, files.clone()).await;
            self.community_diag
                .have(&peer, &files, answer.as_ref().ok().map(Vec::as_slice));
            match answer {
                Ok(held) => {
                    self.note_not_busy(&peer);
                    self.community_diag
                        .noted(Noted::NoHave, (files.len() - held.len()) as u64);
                    if self.sim.record_community_decisions {
                        let at = now_ms();
                        for blob in &files {
                            let what = if held.contains(blob) {
                                Heard::Claimed
                            } else {
                                Heard::SaidNo
                            };
                            self.community_diag.heard(&peer, blob, what, at);
                        }
                    }
                    let superseded =
                        self.db
                            .note_claims(community, &peer, &files, &held, now_ms())?;
                    self.community_diag
                        .noted(Noted::Superseded, superseded as u64);
                }
                Err(e) => {
                    if is_busy(&e) {
                        self.note_busy(peer, BusyPath::Have);
                    }
                    debug!("`have` from {} didn't come: {e:#}", peer.fmt_short())
                }
            }
        }
        // The diagnostic (P12 4.6, run E): what the day's allowance leaves
        // out before any check is chosen. It changes nothing.
        let traced = self.sim.record_community_decisions;
        if traced {
            let (due, at_two, node_spent) = self.db.checks_left_out(community, now)?;
            self.community_diag.allowance_round(due, at_two, node_spent);
        }
        let checks: Vec<Check> = if self.sim.scarcity.checks_reallocated() {
            self.checks_reallocated(community, now, CHECKS_A_ROUND)?
        } else {
            self.db
                .claims_to_check(community, now, CHECKS_A_ROUND)?
                .into_iter()
                .map(|(blob, size, peer)| Check {
                    blob,
                    size,
                    peer,
                    group: None,
                    allowance: CHECKS_PER_FILE_A_DAY,
                })
                .collect()
        };
        for c in checks {
            if !self.db.subscription_active(community)? {
                break;
            }
            if self.waiting_for(&c.peer, BusyPath::Check) {
                continue;
            }
            // Variants C to E count a rolling 24 hours; A and B the UTC day.
            let refused = if c.group.is_some() {
                self.db.take_rolling_check(&c.blob, now_ms(), c.allowance)?
            } else {
                self.db.take_estimate_check_or_spent(&c.blob, now_ms())?
            };
            if traced {
                self.community_diag.allowance_take(refused);
            }
            if refused.is_some() {
                continue;
            }
            if let Some(group) = c.group {
                self.community_diag.scarcity(
                    match group {
                        CheckGroup::Investigate => ScarcityCount::ChecksInvestigate,
                        CheckGroup::Expiring => ScarcityCount::ChecksExpiring,
                        CheckGroup::Other => ScarcityCount::ChecksOther,
                    },
                    1,
                );
            }
            self.check_copy(community, &c.blob, c.size, c.peer, false)
                .await?;
        }
        Ok(())
    }

    /// Which of `blobs` `peer` holds for `community`.
    pub(crate) async fn ask_have(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        blobs: Vec<BlobHash>,
    ) -> Result<Vec<BlobHash>> {
        self.ask_have_from(community, peer, blobs, false).await
    }

    /// `ask_have`, from automatic distribution's viewing endpoint for
    /// `peer`, or with `opened` from the one for the files the owner opened
    /// (`Core::ask_community_from`).
    pub(crate) async fn ask_have_from(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        blobs: Vec<BlobHash>,
        opened: bool,
    ) -> Result<Vec<BlobHash>> {
        let req = CommunityRequest::Have {
            community: *community,
            blobs: blobs.clone(),
        };
        let answer = self.ask_community_from(peer, &req, opened).await;
        let held: Result<Vec<BlobHash>> = match answer {
            Ok(CommunityResponse::Have { blobs: held }) => {
                Ok(held.into_iter().filter(|b| blobs.contains(b)).collect())
            }
            Ok(_) => Err(anyhow::anyhow!("it answered `have` with something else")),
            Err(e) => Err(e),
        };
        self.note_reach(
            community,
            &peer,
            held.as_ref().map_or_else(is_busy, |_| true),
        );
        self.record(|| {
            Ok(CommunityDecision::Have {
                community: *community,
                peer,
                asked: blobs.clone(),
                held: held.as_ref().cloned().unwrap_or_default(),
                at_ms: now_ms(),
            })
        });
        held
    }

    /// One piece check of `peer`'s claim to `blob`. A pass confirms the
    /// copy. A failure is judged by what it shows (ADR 0047 §4.4, as built),
    /// so a poor connection is never taken for dishonesty:
    ///
    /// - **Bad data:** the claim goes, the peer isn't a partner of the
    ///   community for 30 days, and its claims aren't taken for 7.
    /// - **Not held, just after claiming it** (`FRESH_CLAIM_MS`): the claim
    ///   goes and its claims aren't taken for 7 days, as it said one thing
    ///   and did another. Its partner standing stays.
    /// - **Not held, an older claim:** the claim goes. It may have let the
    ///   copy go since, as it's free to.
    /// - **Unreachable:** the copy isn't confirmed any more; the claim stays
    ///   to be checked again, and nothing is held against the peer.
    /// - **Busy:** nothing changes but when it's asked again: a confirmed
    ///   copy stays confirmed until it expires as usual, and the peer waits
    ///   out its delay (§4.2, busy peers).
    async fn check_copy(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        size: u64,
        peer: EndpointId,
        releasing: bool,
    ) -> Result<bool> {
        let checked = self.store.check_piece(blob, size, Source::from(peer)).await;
        self.record(|| {
            let err = checked.as_ref().err();
            let unreachable =
                err.filter(|e| crate::store::piece_failure(e) == PieceFailure::Unreachable);
            Ok(CommunityDecision::Check {
                community: *community,
                blob: *blob,
                peer,
                releasing,
                failed: err.map(|e| format!("{:?}", crate::store::piece_failure(e))),
                stopped: unreachable.map(|e| {
                    e.downcast_ref::<CheckFailedAt>()
                        .map_or_else(|| "unknown".into(), CheckFailedAt::describe)
                }),
                cause: unreachable.and_then(|e| e.chain().last().map(ToString::to_string)),
                closed: unreachable
                    .and_then(|e| e.downcast_ref::<CheckFailedAt>())
                    .and_then(|at| at.closure)
                    .map(crate::busy::Closure::describe),
                at_ms: now_ms(),
            })
        });
        let trace = self.sim.record_community_decisions;
        self.note_reach(
            community,
            &peer,
            checked.as_ref().map_or_else(
                |e| crate::store::piece_failure(e) != PieceFailure::Unreachable,
                |_| true,
            ),
        );
        let Err(e) = checked else {
            self.note_not_busy(&peer);
            self.community_diag.piece_check(None, None);
            if trace {
                self.community_diag
                    .heard(&peer, blob, Heard::Confirmed, now_ms());
            }
            if self.db.note_confirmed(community, blob, &peer, now_ms())? {
                self.community_diag.noted(Noted::Superseded, 1);
            }
            return Ok(true);
        };
        let why = crate::store::piece_failure(&e);
        self.community_diag
            .piece_check(Some(why), e.downcast_ref::<CheckFailedAt>().copied());
        if trace {
            let heard = match why {
                PieceFailure::NotHeld => Some(Heard::SaidNo),
                PieceFailure::Unreachable => Some(Heard::Unanswered),
                PieceFailure::BadData | PieceFailure::Busy => None,
            };
            if let Some(heard) = heard {
                self.community_diag.heard(&peer, blob, heard, now_ms());
            }
        }
        debug!(
            ?why,
            "{}'s copy of {} failed its piece check: {e:#}",
            peer.fmt_short(),
            blob.fmt_short()
        );
        let now = now_ms();
        match why {
            PieceFailure::BadData => {
                self.db.bad_partner(community, &peer, &peer, now)?;
                self.db.doubt_claims(community, &peer, now)?;
                self.db.work_bad_data(community, &peer, now)?;
            }
            PieceFailure::NotHeld => {
                let fresh = self
                    .db
                    .claimed_at(community, blob, &peer)?
                    .is_some_and(|at| at >= now - FRESH_CLAIM_MS);
                if fresh {
                    self.db.doubt_claims(community, &peer, now)?;
                } else {
                    self.db.note_check_failed(community, blob, &peer)?;
                }
                self.db
                    .note_unheld(community, blob, &peer, Unheld::SaidNo, now)?;
                self.community_diag.noted(Noted::NoCheck, 1);
            }
            PieceFailure::Unreachable => {
                // Under ADR 0051's variants B to E the confirmation is kept,
                // and not counted for copying while the peer is out of
                // reach (`db::scarcity::AWAY_FOR_MS`).
                if !self.sim.scarcity.states() {
                    self.db.note_check_unanswered(community, blob, &peer)?;
                } else if self
                    .db
                    .confirmed_at(community, blob, &peer)?
                    .is_some_and(|t| t >= now - CONFIRMED_FOR_MS)
                {
                    self.community_diag
                        .scarcity(ScarcityCount::UnreachableKept, 1);
                }
                self.db
                    .note_unheld(community, blob, &peer, Unheld::Unreachable, now)?;
                self.community_diag.noted(Noted::UnreachableCheck, 1);
            }
            PieceFailure::Busy => {
                self.note_busy(peer, BusyPath::Check);
                let confirmed = self.db.confirmed_at(community, blob, &peer)?;
                if confirmed.is_some_and(|t| t >= now - CONFIRMED_FOR_MS) {
                    self.community_diag.confirmation_kept();
                }
            }
        }
        if why != PieceFailure::Busy && why != PieceFailure::Unreachable {
            self.note_not_busy(&peer);
        }
        Ok(false)
    }

    /// Whether some peer in `ready` may be a source of `blob` at `now`: not
    /// every one said lately that it doesn't hold it, or couldn't be
    /// reached for it, without claiming it since.
    fn has_source(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        ready: &[EndpointId],
        now: i64,
    ) -> Result<bool> {
        let unheld = self.db.unheld_peers(community, blob, now)?;
        Ok(ready.iter().any(|p| !unheld.contains(p)))
    }

    /// Whether `blob` may come now from the ready peers `free`, or waits
    /// for the ready peers `waited`, which answered busy lately (§4.2, busy peers): its
    /// known holders are all among them, or, with none known, every peer
    /// that may be a source is. Otherwise no ready peer may be one.
    pub(crate) fn sourcing(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        free: &[EndpointId],
        waited: &[EndpointId],
        now: i64,
    ) -> Result<Sourcing> {
        // ADR 0051's variants B to E: known holders only.
        if self.sim.scarcity.states() {
            let known = self.db.source_evidence(community, blob, now)?;
            let holds = |p: &EndpointId| known.get(p).is_some_and(|e| known_holder(e, now));
            return Ok(if free.iter().any(holds) {
                Sourcing::Now
            } else if waited.iter().any(holds) {
                Sourcing::Waiting
            } else {
                Sourcing::None
            });
        }
        if !waited.is_empty() {
            let known = self.db.source_evidence(community, blob, now)?;
            let holds = |p: &EndpointId| known.get(p).is_some_and(|e| known_holder(e, now));
            if !free.iter().any(holds) && waited.iter().any(holds) {
                return Ok(Sourcing::Waiting);
            }
        }
        if self.has_source(community, blob, free, now)? {
            Ok(Sourcing::Now)
        } else if !waited.is_empty() && self.has_source(community, blob, waited, now)? {
            Ok(Sourcing::Waiting)
        } else if !self.named_sources(community, blob, &[], now)?.is_empty()
            || !self.author_sources(community, blob, &[], now)?.is_empty()
        {
            // No peer, but a host a busy author's node named (part E), or
            // an author's node (ADR 0047 item 5).
            Ok(Sourcing::Now)
        } else {
            Ok(Sourcing::None)
        }
    }

    /// How `community` would use its room in `budget` at `now`, without
    /// taking it, and why each file it would fetch is wanted. With `tally`,
    /// the files' states are counted for the diagnostic.
    fn plan_room(
        &self,
        community: &CommunityId,
        budget: &Budget,
        now: i64,
        tally: bool,
    ) -> Result<(Plan, HashMap<BlobHash, Wanted>)> {
        let target = self.target_copies();
        let wanted = self.wanted(community, now, WANTED_LOOKAHEAD, tally)?;
        let why = wanted.iter().map(|w| (w.file.blob, *w)).collect();
        let files = wanted.into_iter().map(|w| w.file).collect();
        let releasable = self.db.releasable_bytes(community, now, target)?;
        let holds = self.sim.community_room_files.clamp(1, MAX_WAITING as usize);
        Ok((
            plan(community, files, &mut budget.clone(), releasable, holds),
            why,
        ))
    }

    /// The files `community` fetches now, at most `at_most`, the share taken
    /// for each, by its plan: the scarcest first, none with the target,
    /// none past one the room is held for. Copies with the target wait to
    /// be let go for the room the plan needs, up to 8. If a wanted file
    /// can't get room, the owner is told.
    pub(crate) async fn files_to_fetch(
        &self,
        community: &CommunityId,
        budget: &mut Budget,
        at_most: usize,
    ) -> Result<Vec<(File, Option<crate::community_distribution::RoomFor>)>> {
        // Ordinary distribution unless the node counts copies.
        if !self.sim.community_counting {
            return self.files_to_distribute(community, budget, at_most).await;
        }
        // Under the disk floor nothing comes in.
        if self.community_room.under_floor.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        let now = now_ms();
        let target = self.target_copies();
        let (plan, why) = self.plan_room(community, budget, now, true)?;
        // A file no reachable peer may be a source of isn't picked: each
        // said lately it doesn't hold it, or couldn't be reached for it
        // (ADR 0047 §4.4, amended 2026-12-07). It's picked again once a
        // claim or a confirmation comes, a new peer is ready, or their
        // word grows old. With no peer ready at all, the fetch says so. A
        // file already on disk, held for another community, needs no
        // source.
        //
        // A file whose sources all answered busy lately waits for them, and
        // is picked again once their delay ends (§4.2, busy peers): a known holder that
        // is busy isn't the same as no source.
        let mut ready = self.db.reachable_ready(community, now)?;
        // Under ADR 0051's variants B to E, a peer out of reach lately is no
        // source.
        if self.sim.scarcity.states() {
            let away = self.db.peers_away(community, now)?;
            ready.retain(|p| !away.contains(p));
        }
        let (waited, free): (Vec<EndpointId>, Vec<EndpointId>) =
            ready.iter().partition(|p| self.busy.waiting(p, now));
        let mut fetch: Vec<File> = Vec::new();
        for f in &plan.fetch {
            if fetch.len() == at_most {
                break;
            }
            if !ready.is_empty() {
                let sourcing = self.sourcing(community, &f.blob, &free, &waited, now)?;
                if sourcing != Sourcing::Now && self.store.stored_size(&f.blob).await?.is_none() {
                    match sourcing {
                        Sourcing::Waiting => self.community_diag.file_waiting(),
                        _ => self.community_diag.no_source(),
                    }
                    continue;
                }
            }
            fetch.push(*f);
        }
        for f in &fetch {
            budget.take(community, f.size);
            let w = why.get(&f.blob);
            self.record(|| {
                Ok(CommunityDecision::Fetch {
                    community: *community,
                    blob: f.blob,
                    copies: f.copies,
                    newest_ms: self.db.newest_confirmation(community, &f.blob, now)?,
                    claimed: w.map_or(0, |w| w.claimed),
                    why: w.map_or(FetchWhy::Scarce, |w| w.why),
                    at_ms: now,
                })
            });
        }
        for blob in plan
            .waiting_for
            .iter()
            .map(|f| f.blob)
            .chain(plan.passed_over.iter().copied())
        {
            self.record(|| {
                Ok(CommunityDecision::NoRoom {
                    community: *community,
                    blob,
                    at_ms: now,
                })
            });
        }
        let mut waiting = self.db.waiting_bytes(community)?;
        while waiting < plan.need {
            let Some(f) = self.db.release_candidate(community, now, target)? else {
                break;
            };
            let due = due_within(now, self.sim.community_release_delay);
            if !self.db.schedule_release(community, &f.blob, due)? {
                break;
            }
            self.record(|| {
                Ok(CommunityDecision::Pick {
                    community: *community,
                    blob: f.blob,
                    copies: f.copies,
                    newest_ms: self.db.newest_confirmation(community, &f.blob, now)?,
                    at_ms: now,
                    due_ms: due,
                })
            });
            waiting += f.size;
        }
        let stuck = !plan.waiting_for.is_empty() && waiting < plan.first_need;
        self.community_room
            .set_short(community, plan.too_large || stuck);
        Ok(fetch.into_iter().map(|f| (f, None)).collect())
    }

    /// Checks again each copy due to be let go, at most 8 at once on the
    /// node, and lets it go only if the room it would free is still needed
    /// and enough peers pass a fresh check. The need is planned again now:
    /// the owner may have raised the budget, the scarce file been deleted,
    /// other copies let go or the share grown meanwhile. Copies past what's
    /// needed no longer wait, and may be picked again later.
    pub(crate) async fn run_due_releases(&self) -> Result<()> {
        let now = now_ms();
        let hold = self.sim.community_claim_hold.as_millis() as i64;
        self.community_room
            .claimed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, at| *at > now - hold);
        let budget = self.community_budget(now)?;
        let mut need: HashMap<CommunityId, u64> = HashMap::new();
        let mut checked = Vec::new();
        for (c, blob) in self.db.due_releases(now)? {
            if !self.db.subscription_active(&c)? {
                continue;
            }
            if self.hold_after_claim(&c, &blob, now)? {
                continue;
            }
            let left = match need.entry(c) {
                Entry::Occupied(e) => e.into_mut(),
                Entry::Vacant(e) => e.insert(self.plan_room(&c, &budget, now, false)?.0.need),
            };
            if *left == 0 {
                self.db.unschedule_release(&c, &blob)?;
                self.record(|| {
                    Ok(CommunityDecision::Unneeded {
                        community: c,
                        blob,
                        at_ms: now,
                    })
                });
                debug!(
                    community = %c.fmt_short(),
                    blob = %blob.fmt_short(),
                    "the room isn't needed now: the copy stays"
                );
                continue;
            }
            let size = self.store.stored_size(&blob).await?.unwrap_or(0);
            *left = left.saturating_sub(size.max(1));
            checked.push((c, blob));
        }
        let checks = checked.into_iter().map(|(c, blob)| async move {
            if let Err(e) = self.release_checked(&c, &blob).await {
                debug!("letting a copy of {} go: {e:#}", blob.fmt_short());
            }
        });
        let _: Vec<()> = stream::iter(checks)
            .buffered_unordered(RELEASES_AT_ONCE)
            .collect()
            .await;
        Ok(())
    }

    /// Lets go of this node's copy of `blob` for `community` if at least the
    /// target number of other peers pass a check of it now: a new `have` to
    /// its reachable peers, then piece checks of their claims, up to the
    /// target plus 2. Anything less, for any reason, cancels it, and the
    /// copy is kept for 7 days. Waits while the subscription is paused.
    async fn release_checked(&self, community: &CommunityId, blob: &BlobHash) -> Result<()> {
        if !self.db.subscription_active(community)? {
            return Ok(());
        }
        let Some(size) = self.store.stored_size(blob).await? else {
            self.db.release_community_file(community, blob)?;
            return Ok(());
        };
        let target = self.target_copies();
        let budget = target + RELEASE_SPARE_CHECKS;
        let mut passed = 0;
        let mut checked = 0;
        let mut passed_by = Vec::new();
        for peer in crate::community::shuffled(self.db.reachable_ready(community, now_ms())?) {
            if checked == budget || passed >= target {
                break;
            }
            if self.db.claims_doubted(community, &peer, now_ms())?
                || self.waiting_for(&peer, BusyPath::Have)
            {
                continue;
            }
            let answer = self.ask_have(community, peer, vec![*blob]).await;
            let claims = match &answer {
                Ok(held) => {
                    self.note_not_busy(&peer);
                    held.contains(blob)
                }
                // Busy says nothing of its copy (§4.2, busy peers): nothing is noted,
                // and it waits out its delay.
                Err(e) if is_busy(e) => {
                    self.note_busy(peer, BusyPath::Have);
                    continue;
                }
                Err(e) => {
                    debug!("`have` from {} didn't come: {e:#}", peer.fmt_short());
                    false
                }
            };
            let held: &[BlobHash] = if claims {
                std::slice::from_ref(blob)
            } else {
                &[]
            };
            let superseded = self.db.note_claims(
                community,
                &peer,
                std::slice::from_ref(blob),
                held,
                now_ms(),
            )?;
            self.community_diag
                .noted(Noted::Superseded, superseded as u64);
            if answer.is_err() {
                // It didn't answer: out of reach, not a no.
                self.db
                    .note_unheld(community, blob, &peer, Unheld::Unreachable, now_ms())?;
            } else if !claims {
                self.community_diag.noted(Noted::NoHave, 1);
            }
            if !claims {
                continue;
            }
            checked += 1;
            if self.check_copy(community, blob, size, peer, true).await? {
                passed += 1;
                passed_by.push(peer);
            }
        }
        let went = passed >= target && self.db.subscription_active(community)?;
        // A peer was told this node holds the file while it was checked:
        // it stays a little longer, and is checked again then.
        if went && self.hold_after_claim(community, blob, now_ms())? {
            return Ok(());
        }
        self.record(|| {
            Ok(CommunityDecision::Retire {
                community: *community,
                blob: *blob,
                passed: passed_by.clone(),
                checked,
                went,
                at_ms: now_ms(),
            })
        });
        if went {
            if let Some(gone) = self.db.release_community_file(community, blob)? {
                self.store.let_go(&[gone]).await;
            }
            info!(
                community = %community.fmt_short(),
                blob = %blob.fmt_short(),
                passed,
                "a copy with enough others let go"
            );
        } else {
            self.db.keep_after_release(community, blob, now_ms())?;
            debug!(
                community = %community.fmt_short(),
                blob = %blob.fmt_short(),
                passed,
                checked,
                "too few copies checked out now: kept"
            );
        }
        Ok(())
    }

    /// Notes that this node just told a peer it holds `blobs` of
    /// `community`, in a `have` answer.
    pub(crate) fn note_claimed(&self, community: &CommunityId, blobs: &[BlobHash], now: i64) {
        if blobs.is_empty() || self.sim.community_claim_hold.is_zero() {
            return;
        }
        let mut claimed = self
            .community_room
            .claimed
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for b in blobs {
            claimed.insert((*community, *b), now);
        }
    }

    /// Whether `blob`, due to be let go from `community`, must stay a
    /// little longer, as this node told a peer lately that it holds it or
    /// started lately (`SimSettings::community_claim_hold`, off by
    /// default). If so, its release waits until the hold ends.
    fn hold_after_claim(&self, community: &CommunityId, blob: &BlobHash, now: i64) -> Result<bool> {
        let claimed = self
            .community_room
            .claimed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(*community, *blob))
            .copied();
        let Some(until) = held_until(
            claimed,
            self.community_room.started_ms,
            self.sim.community_claim_hold,
            now,
        ) else {
            return Ok(false);
        };
        self.db.postpone_release(community, blob, until)?;
        debug!(
            community = %community.fmt_short(),
            blob = %blob.fmt_short(),
            "a peer was told lately the copy is held: its release waits"
        );
        Ok(true)
    }

    /// Sets the community budget, as the owner lowering or raising it does,
    /// and fits it at once.
    pub(crate) async fn set_community_quota(&self, bytes: u64) -> Result<()> {
        let _one = self.pulling_communities.lock().await;
        self.community_room.quota.store(bytes, Ordering::Relaxed);
        self.fit_community_room().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(b: u8) -> CommunityId {
        CommunityId::from_bytes([b; 32])
    }

    fn ep(n: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
    }

    /// Sources go confirmed holders first, then fresh claims, then peers
    /// that announced the file in the last 24 hours, then at most 3 peers
    /// nothing current is known of; a peer whose latest word is against
    /// the file is left out, whatever it passed before.
    #[test]
    fn sources_are_ranked_by_what_is_known_of_each_copy() {
        use crate::db::{
            community_announce::SOURCE_ANNOUNCED_FOR_MS,
            community_copies::{CLAIM_FRESH_MS, CONFIRMED_FOR_MS, Evidence},
        };
        let now = 100 * CONFIRMED_FOR_MS;
        let known = HashMap::from([
            (
                ep(1),
                Evidence {
                    confirmed_ms: Some(now - 10),
                    claimed_ms: Some(now - 10),
                    ..Evidence::default()
                },
            ),
            (
                ep(2),
                Evidence {
                    confirmed_ms: Some(now - CONFIRMED_FOR_MS - 1),
                    claimed_ms: Some(now - 1),
                    ..Evidence::default()
                },
            ),
            (
                ep(3),
                Evidence {
                    claimed_ms: Some(now - CLAIM_FRESH_MS - 1),
                    ..Evidence::default()
                },
            ),
            (
                ep(4),
                Evidence {
                    confirmed_ms: Some(now - 10),
                    claimed_ms: Some(now - 10),
                    unheld: true,
                    ..Evidence::default()
                },
            ),
            (
                ep(5),
                Evidence {
                    announced_ms: Some(now - SOURCE_ANNOUNCED_FOR_MS + 1),
                    ..Evidence::default()
                },
            ),
            (
                ep(6),
                Evidence {
                    announced_ms: Some(now - SOURCE_ANNOUNCED_FOR_MS - 1),
                    ..Evidence::default()
                },
            ),
        ]);
        for _ in 0..20 {
            let ready: Vec<EndpointId> = (1..=8).map(ep).collect();
            let r = rank_sources(ready, &known, now, EXPLORE_A_FETCH);
            assert_eq!(r.sources[0], (ep(1), SourceTier::Confirmed));
            assert_eq!(r.sources[1], (ep(2), SourceTier::Claimed));
            assert_eq!(r.sources[2], (ep(5), SourceTier::Announced));
            assert_eq!(r.sources.len(), 3 + EXPLORE_A_FETCH);
            for (p, t) in &r.sources[3..] {
                assert_eq!(*t, SourceTier::Explored);
                assert!([3, 6, 7, 8].map(ep).contains(p), "{p}");
            }
            assert_eq!((r.avoided, r.unexplored), (1, 1));
        }
        // Among equals, at random: each unknown peer comes first sometimes.
        let firsts: BTreeSet<EndpointId> = (0..200)
            .map(|_| {
                rank_sources(
                    (5..=8).map(ep).collect(),
                    &HashMap::new(),
                    now,
                    EXPLORE_A_FETCH,
                )
                .sources[0]
                    .0
            })
            .collect();
        assert_eq!(firsts.len(), 4);
        // No one ready: no sources.
        assert_eq!(
            rank_sources(Vec::new(), &known, now, EXPLORE_A_FETCH),
            Ranked::default()
        );
        // ADR 0051's variants B to E explore nothing: known holders only.
        let ready: Vec<EndpointId> = (1..=8).map(ep).collect();
        let r = rank_sources(ready, &known, now, 0);
        assert!(r.sources.iter().all(|(_, t)| *t != SourceTier::Explored));
    }

    /// A small community gets all it wants; the large ones share the rest.
    #[test]
    fn the_level_cut_gives_a_small_community_all_it_wants() {
        let wants = [(c(1), 10), (c(2), 500), (c(3), 800)];
        let shares = shares_of(&wants, 610);
        assert_eq!(shares[&c(1)], 10);
        assert_eq!(shares[&c(2)] + shares[&c(3)], 600);
        assert!(shares[&c(2)].abs_diff(shares[&c(3)]) <= 1);
        let shares = shares_of(&wants, 2_000);
        assert_eq!(shares[&c(3)], 800);
    }

    fn file(b: u8, mb: u64, copies: usize) -> File {
        File {
            blob: BlobHash::from_bytes([b; 32]),
            size: mb << 20,
            copies,
        }
    }

    fn room(free_mb: u64) -> Budget {
        Budget {
            shares: [(
                c(1),
                Share {
                    held: 0,
                    share: free_mb << 20,
                    ..Share::default()
                },
            )]
            .into(),
            left: free_mb << 20,
            ..Budget::default()
        }
    }

    /// 500 MiB free, the scarcest file 800 MiB, and nothing that could be
    /// let go: the smaller files use the room, and the large one is first
    /// when room comes.
    #[test]
    fn an_oversized_file_doesnt_leave_the_room_unused() {
        let wanted = vec![
            file(1, 800, 0),
            file(2, 200, 0),
            file(3, 200, 1),
            file(4, 200, 1),
        ];
        let mut budget = room(500);
        let p = plan(&c(1), wanted.clone(), &mut budget, 0, 1);
        assert_eq!(p.fetch, [wanted[1], wanted[2]]);
        assert!(p.too_large && p.waiting_for.is_empty());
        assert_eq!(p.need, 0);
        let p = plan(&c(1), wanted.clone(), &mut room(1_000), 0, 1);
        assert_eq!(p.fetch[0], wanted[0]);
    }

    /// The same, but 300 MiB held could be let go: the room is held for
    /// the large file, and its lack is what's let go.
    #[test]
    fn room_that_can_come_is_held_for_the_scarcest_file() {
        let wanted = vec![file(1, 800, 0), file(2, 200, 0)];
        let p = plan(&c(1), wanted.clone(), &mut room(500), 300 << 20, 1);
        assert!(p.fetch.is_empty());
        assert_eq!(p.waiting_for, [wanted[0]]);
        assert_eq!(p.need, 300 << 20);
        assert_eq!(p.first_need, p.need);
        // A file that fits before it still comes first.
        let wanted = vec![file(3, 100, 0), file(1, 800, 0), file(2, 50, 0)];
        let p = plan(&c(1), wanted.clone(), &mut room(500), 1_000 << 20, 1);
        assert_eq!(p.fetch, [wanted[0]]);
        assert_eq!(p.need, 400 << 20);
    }

    /// Allowed to hold room for 3 files: the first takes the free room, and
    /// the next two hold room to come from copies let go, while they can.
    /// None of them is fetched until room comes.
    #[test]
    fn room_can_be_held_for_several_files_in_order() {
        let wanted = vec![
            file(1, 300, 0),
            file(2, 200, 0),
            file(3, 200, 1),
            file(4, 200, 1),
        ];
        let p = plan(&c(1), wanted.clone(), &mut room(100), 1_000 << 20, 3);
        assert!(p.fetch.is_empty());
        assert_eq!(p.waiting_for, wanted[..3]);
        assert_eq!(p.first_need, 200 << 20);
        assert_eq!(p.need, 600 << 20);
        // What could be let go covers the first two only: the third stops
        // them, and isn't counted too large.
        let p = plan(&c(1), wanted.clone(), &mut room(100), 450 << 20, 3);
        assert_eq!(p.waiting_for, wanted[..2]);
        assert_eq!(p.need, 400 << 20);
        assert!(!p.too_large && p.passed_over.is_empty());
        // Held past the share counts in the first file's need.
        let mut budget = room(100);
        budget.shares.get_mut(&c(1)).unwrap().held = 50 << 20;
        budget.shares.get_mut(&c(1)).unwrap().share = 0;
        budget.left = 0;
        let p = plan(&c(1), wanted.clone(), &mut budget, 1_000 << 20, 2);
        assert_eq!(p.waiting_for, wanted[..2]);
        assert_eq!(p.first_need, (50 + 300) << 20);
        assert_eq!(p.need, (50 + 300 + 200) << 20);
    }

    /// Allowed one file, as before the amendment of 2026-12-09: room is
    /// held for the scarcest file only.
    #[test]
    fn one_file_holds_room_when_set_to_one() {
        let wanted = vec![file(1, 300, 0), file(2, 200, 0)];
        let p = plan(&c(1), wanted.clone(), &mut room(100), 1_000 << 20, 1);
        assert_eq!(p.waiting_for, [wanted[0]]);
        assert_eq!(p.need, 200 << 20);
        assert_eq!(p.first_need, p.need);
    }

    /// A copy stays the claim hold after the node last told a peer it
    /// holds it, or after the node started, whichever is later; with no
    /// hold set, never.
    #[test]
    fn a_copy_is_held_a_while_after_a_claim_or_the_start() {
        let min = 60_000;
        let hold = Duration::from_secs(10 * 60);
        assert_eq!(held_until(None, 0, hold, 20 * min), None);
        assert_eq!(held_until(None, 5 * min, hold, 10 * min), Some(15 * min));
        assert_eq!(held_until(Some(8 * min), 0, hold, 10 * min), Some(18 * min));
        assert_eq!(held_until(Some(8 * min), 0, hold, 18 * min), None);
        // A claim from before the node started counts from the start.
        assert_eq!(
            held_until(Some(min), 5 * min, hold, 10 * min),
            Some(15 * min)
        );
        assert_eq!(held_until(Some(8 * min), 0, Duration::ZERO, 10 * min), None);
    }

    /// Held past its share, as others grew, is a need of its own.
    #[test]
    fn a_community_over_its_share_needs_room_let_go() {
        let mut budget = Budget {
            shares: [(
                c(1),
                Share {
                    held: 700,
                    share: 500,
                    ..Share::default()
                },
            )]
            .into(),
            left: 0,
            ..Budget::default()
        };
        let p = plan(&c(1), Vec::new(), &mut budget, 0, 1);
        assert_eq!(p.need, 200);
    }

    /// A fetch takes from its community's share and the quota, and never
    /// past either.
    #[test]
    fn a_fetch_fits_its_share_and_the_quota() {
        let mut budget = Budget {
            shares: [
                (
                    c(1),
                    Share {
                        held: 0,
                        share: 100,
                        ..Share::default()
                    },
                ),
                (
                    c(2),
                    Share {
                        held: 0,
                        share: 50,
                        ..Share::default()
                    },
                ),
            ]
            .into(),
            left: 120,
            ..Budget::default()
        };
        assert!(budget.take(&c(1), 80));
        assert!(!budget.take(&c(1), 30));
        assert!(!budget.take(&c(2), 50));
        assert!(budget.take(&c(2), 40));
        assert_eq!(budget.left, 0);
        assert!(!budget.take(&c(3), 0));
    }
}
