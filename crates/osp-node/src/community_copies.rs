//! The community budget and where files come from (ADR 0047 §4.4 and
//! §4.5, as built: Doc 43).
//!
//! **The budget.** Every subscription has a share of the owner's community
//! budget, cut level by what each wants (`community_budget`, `shares_of`):
//! its records, the files it holds, and the new and opened files it lacks.
//! `Budget` is one round's room, taken as files are picked.
//!
//! **The owner's limits, at once** (`fit_community_room`): with the disk
//! under its floor, or more held than the budget or a community's cap
//! allows, copies go until the limit holds. Nothing waits and nothing is
//! checked first. Ordinary turnover, a copy let go for a wanted file, is
//! `community_distribution`'s.
//!
//! **Sources.** A fetch asks the peers known to hold the file first: those
//! that sent part of a checked download in the last 7 days, those that said
//! they hold it in a `have` answer, those that announced it; then a few
//! peers nothing is known of, except for a new post's file (`rank_sources`).
//! A peer whose latest word was against the file is left out for a while.
//!
//! **Decisions.** `CommunityDecision` is what a node records of all this for
//! the simulator and the tests.
//!
//! Nobody counts copies. The design tried first, every subscriber
//! estimating every file's copies and letting one go only after others
//! checked out, was removed after stage 4.6 (ADR 0047, amended 2026-12-10).

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityRequest, CommunityResponse},
    rpc::SubscriptionState,
};
use tracing::{debug, info};

use crate::{
    community_distribution::FetchWhy,
    config::StorageConfig,
    db::{
        community_announce::SOURCE_ANNOUNCED_FOR_MS,
        community_budget::{MAX_FORMER, OrdinaryRecords, RecordBytes},
        community_copies::{CLAIM_FRESH_MS, CONFIRMED_FOR_MS, Evidence},
        community_discussion::Discussion,
        community_walk::ExpiredVouchers,
        now_ms,
    },
    node::Core,
};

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
    /// Communities where a record of the owner's own found no room since
    /// the budget or their limit last changed (Doc 44, R2).
    pub(crate) own_refused: Mutex<BTreeSet<CommunityId>>,
    /// Communities whose lists were started over for room: the room for
    /// records each had then, or the least it has had since, in bytes.
    /// One that is behind starts its lists over again once there's a
    /// tenth of its room more than that (`Core::refresh_record_rooms`).
    /// Kept while the node runs: after a restart it tries once more.
    pub(crate) tried_room: Mutex<std::collections::BTreeMap<CommunityId, u64>>,
    /// Each community's horizon for discussion, if it has one (ADR 0049,
    /// 6.0c): the date its node lists discussion after. Where it starts
    /// and how room moves it come with replies (6.2); until then no
    /// community has one unless a test sets it.
    pub(crate) horizons: Mutex<std::collections::BTreeMap<CommunityId, i64>>,
    /// Where this node is in reading each community's lists again for the
    /// newcomers' talk it passed by (`community_room_again`).
    pub(crate) turns:
        Mutex<std::collections::BTreeMap<CommunityId, crate::community_room_again::Turn>>,
    /// For the simulator's log: how each community's newcomers stood to
    /// their room when it was last logged.
    #[cfg(feature = "sim")]
    pub(crate) newcomers_stood: Mutex<std::collections::BTreeMap<CommunityId, NewcomersStood>>,
    /// Community files being fetched now, and the most there have been at
    /// once.
    pub(crate) fetching: AtomicUsize,
    pub(crate) most_fetching: AtomicUsize,
}

/// How what newcomers hold of a community's discussion stands to their
/// room (`StandingEvent::NewcomersRoom`).
#[cfg(feature = "sim")]
#[derive(Debug, Clone, Copy)]
pub(crate) struct NewcomersStood {
    pub pressed: bool,
    /// The room for one more of their replies, in bytes.
    pub most: u64,
    /// The rows of what left the node's discussions by then.
    pub gone: Option<i64>,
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
            own_refused: Mutex::new(BTreeSet::new()),
            tried_room: Mutex::new(Default::default()),
            horizons: Mutex::new(Default::default()),
            turns: Mutex::new(Default::default()),
            #[cfg(feature = "sim")]
            newcomers_stood: Mutex::new(Default::default()),
            fetching: AtomicUsize::new(0),
            most_fetching: AtomicUsize::new(0),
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
/// known holders (ADR 0047 §4.4, amended 2026-12-07).
pub(crate) const EXPLORE_A_FETCH: usize = 3;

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
    /// 0047 item 5). Asked after the peers.
    Author = 3,
    /// It announced the file in the last 24 hours (ADR 0047, amended
    /// 2026-12-13). Asked after the confirmed and claimed, before any
    /// explored peer or author's node.
    Announced = 4,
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
/// `explore` of those nothing current is known of, at random. A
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

/// Why ordinary distribution passed over a wanted file in a round
/// (`CommunityDecision::Passed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassedWhy {
    /// Waiting out its own wait (ADR 0047, amended 2026-12-11).
    FileWaiting,
    /// Only peers waiting out a busy delay may send it (`Sourcing::Waiting`).
    SourcesBusy,
    /// No ready peer or author's node may (`Sourcing::None`).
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
    /// A file picked to be fetched, and why. For a first fill's file,
    /// `claimed` is the peers that said they hold it.
    Fetch {
        community: CommunityId,
        blob: BlobHash,
        copies: usize,
        newest_ms: Option<i64>,
        claimed: usize,
        why: FetchWhy,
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
    /// A wanted file with no room.
    NoRoom {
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
    /// Its records and files held, and the files it would fetch, within
    /// the owner's cap on it.
    pub want: u64,
    /// The share it would have if it wanted more: what its records may
    /// grow to.
    pub ceiling: u64,
    /// The files it would fetch and doesn't hold: what the files' side of
    /// the split with discussion wants (ADR 0049, 6.0d).
    pub lacks: u64,
    pub records: RecordBytes,
    /// Of `records`, what its discussion holds: replies with their texts,
    /// their deletes, declarations and tombstones, and what waits for
    /// it (ADR 0049, 6.0d).
    pub discussion: u64,
    /// What `discussion` is made of, as the store keeps it: what of it
    /// could go for another record is reckoned from this.
    pub talk: crate::db::community_discussion::DiscussionBytes,
    /// The owner's cap on it.
    pub limit: Option<u64>,
}

impl Share {
    /// Discussion's side of the split with files: half of what the share
    /// has left after the community's other records (ADR 0049, 6.0d). The
    /// share is this round's, so it's what discussion gives way down to
    /// when the community wants more than its share.
    pub(crate) fn discussion_half(&self) -> u64 {
        self.share
            .saturating_sub(self.records.all.saturating_sub(self.discussion))
            / 2
    }

    /// The same half of what the community may grow to, its ceiling: what
    /// a reply that comes is given room within, and what the tombstones'
    /// tenth is of. A share is no more than the community holds and would
    /// fetch, so a quiet community's is all in use.
    pub(crate) fn discussion_room(&self) -> u64 {
        self.ceiling
            .saturating_sub(self.records.all.saturating_sub(self.discussion))
            / 2
    }
}

/// The room left for fetching in one round.
#[derive(Debug, Default, Clone)]
pub(crate) struct Budget {
    pub shares: HashMap<CommunityId, Share>,
    /// The quota less everything held for communities and former ones.
    pub left: u64,
    /// The quota less former subscriptions' remains: what's shared out.
    pub quota: u64,
    /// The files on their way whose room it has counted: those it picked,
    /// and those picked beside it.
    pub picked: HashSet<BlobHash>,
    /// How many files the owner had opened when it was counted
    /// (`OnTheWay::opened`).
    pub opened: u64,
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

impl Core {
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
        // Before anything is counted: a file opened meanwhile has it
        // counted again.
        let opened = self.on_the_way.opened();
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
            // What it holds, and the new and opened files it lacks.
            let media = self.db.community_held_bytes(&sub.community)?;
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
            let media_want = media + wanted + found;
            let records = self.db.community_record_bytes(&sub.community)?;
            let talk = self.db.discussion_bytes(&sub.community)?;
            let discussion = talk.all();
            let limit = sub.limit_mb.map(|mb| mb.saturating_mul(1 << 20));
            // One resumed after a pause for room wants what its essential
            // records took, until they're back (ADR 0047, amended
            // 2026-12-17).
            let coming_back = match sub.state {
                SubscriptionState::Paused => 0,
                _ => sub.room_needed.unwrap_or(0),
            };
            // One that passed records over for room wants more than it
            // holds: as much as it may have.
            let want = if sub.behind {
                limit.unwrap_or(quota)
            } else {
                (records.all + media_want + parts).max(coming_back)
            }
            .min(limit.unwrap_or(u64::MAX));
            rows.push((
                sub.community,
                media + parts + records.all,
                want,
                records,
                limit,
                parts,
                discussion,
                talk,
                wanted + found,
            ));
        }
        let wants: Vec<(CommunityId, u64)> = rows.iter().map(|r| (r.0, r.2)).collect();
        let shares = shares_of(&wants, quota);
        let total: u64 = rows.iter().map(|r| r.1).sum();
        let mut out = HashMap::new();
        for (c, held, want, records, limit, parts, discussion, talk, lacks) in rows {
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
                    lacks,
                    records,
                    discussion,
                    talk,
                    limit,
                },
            );
        }
        Ok(Budget {
            shares: out,
            left: quota.saturating_sub(total),
            quota,
            picked: HashSet::new(),
            opened,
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
            // Discussion gives way to files down to half (ADR 0049,
            // 6.0d): when the community wants more than its share, which
            // is when a wanted file doesn't fit, and discussion holds more
            // than half of what's left after the records, its oldest tips
            // go, down to half.
            let half = s.discussion_half();
            let talk = Discussion {
                owner: Some(owner.as_str()),
                half,
                now,
            };
            let mut talked = 0;
            if s.want > s.share && s.discussion > half {
                let over = (s.discussion - half).min(s.want - s.share);
                talked = self
                    .db
                    .ask_for_room(&talk, c, over, false)?
                    .map_or(0, |given| given.removed);
                if talked > 0 {
                    debug!(
                        community = %c.fmt_short(),
                        bytes = talked,
                        "discussion past its half: its oldest replies let go for files"
                    );
                }
            }
            if s.held - talked.min(s.held) <= s.share {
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
            // Its records alone are past its share: discussion is asked
            // before the other records, which come before it in the order
            // of room (6.0d).
            let mut all = s.records.all.saturating_sub(talked);
            if all > s.share {
                let gone = self
                    .db
                    .ask_for_room(&talk, c, all - s.share, false)?
                    .map_or(0, |given| given.removed);
                all = all.saturating_sub(gone);
            }
            if all <= s.share {
                continue;
            }
            // The budget asks, each part of the records answers (ADR
            // 0049, 6.0d; `GivesRoom`). The ordinary records: others'
            // before the owner's.
            let ordinary = OrdinaryRecords {
                owner: Some(owner.as_str()),
                keep_owner: false,
            };
            // Over with its essential records alone: standing is asked
            // for its expired vouchers, all of what's over or nothing. The
            // oldest go first, chain links too, and the node is a partial
            // history carrier from then (ADR 0048, "Keeping the chain").
            // One a held record is kept with stays, as an ordinary record
            // (ADR 0049, 6.0a): it's among those removed next, after the
            // record that names it.
            let trimmed = if s.records.essential > s.share {
                let over = s.records.essential - s.share;
                self.db
                    .ask_for_room(&ExpiredVouchers { now }, c, over, true)?
            } else {
                None
            };
            if let Some(trimmed) = trimmed {
                let gone = trimmed.removed;
                let over = all.saturating_sub(gone).saturating_sub(s.share);
                let rest = self
                    .db
                    .ask_for_room(&ordinary, c, over, false)?
                    .map_or(0, |given| given.removed);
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
                self.db
                    .pause_for_room(c, keep, s.records.essential, now_ms())?;
                freed.extend(self.db.release_community(c)?);
                info!(
                    community = %c.fmt_short(),
                    "its essential records don't fit its share: paused, and its records removed"
                );
            } else {
                let gone = self
                    .db
                    .ask_for_room(&ordinary, c, all - s.share, false)?
                    .map_or(0, |given| given.removed);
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

    /// How many peers nothing current is known of a fetch of `blob` asks
    /// at `now` (`rank_sources`'s `explore`): none for a new post's file,
    /// which comes only from sources known to hold it, never from peers
    /// asked at random (ADR 0047, amended 2026-12-13); `EXPLORE_A_FETCH`
    /// for any other. The fetch and what
    /// picks its files (`sourcing`) both read it here, so they judge a
    /// file's sources alike (amended 2026-12-18).
    pub(crate) fn explore_for(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<usize> {
        let new_since = now - self.sim.community_new_for.as_millis() as i64;
        if self.db.file_is_new(community, blob, new_since)? {
            Ok(0)
        } else {
            Ok(EXPLORE_A_FETCH)
        }
    }

    /// Whether some peer in `ready` may be a source of `blob` at `now`: not
    /// every one said lately that it doesn't hold it, or couldn't be
    /// reached for it, without claiming it since. A peer nothing is known
    /// of counts, so this stands only for a file whose fetch asks such
    /// peers (`explore_for`).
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
    ///
    /// A peer counts as its fetch would offer it (amended 2026-12-18). The
    /// fetch of a new post's file asks only peers known to hold it, its
    /// authors' nodes apart (`explore_for`), so only those count for it
    /// here: a peer nothing is known of doesn't. Before, such a peer
    /// counted, the file was picked, its fetch found no source and began
    /// no wait, and the file took a place in every round until a source
    /// was known. Now it's passed over, at no cost to a peer, until a
    /// holder announces it, a question finds one, or its author's node may
    /// be asked again. For any other file a peer nothing is known of still
    /// counts, as its fetch asks a few of them.
    pub(crate) fn sourcing(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        free: &[EndpointId],
        waited: &[EndpointId],
        now: i64,
    ) -> Result<Sourcing> {
        let known_only = self.explore_for(community, blob, now)? == 0;
        let known = if known_only || !waited.is_empty() {
            self.db.source_evidence(community, blob, now)?
        } else {
            HashMap::new()
        };
        let holds = |p: &EndpointId| known.get(p).is_some_and(|e| known_holder(e, now));
        if !waited.is_empty() && !free.iter().any(holds) && waited.iter().any(holds) {
            return Ok(Sourcing::Waiting);
        }
        // The file's authors' nodes aren't offered as peers: they come
        // last, by `author_sources`, below.
        let authors_of = if known_only {
            self.blob_author_endpoints(community, blob)?
        } else {
            Vec::new()
        };
        let may = |peers: &[EndpointId]| -> Result<bool> {
            if known_only {
                Ok(peers.iter().any(|p| !authors_of.contains(p) && holds(p)))
            } else {
                self.has_source(community, blob, peers, now)
            }
        };
        if may(free)? {
            Ok(Sourcing::Now)
        } else if !waited.is_empty() && may(waited)? {
            Ok(Sourcing::Waiting)
        } else if !self.author_sources(community, blob, &[], now)?.is_empty() {
            // No peer, but an author's node (ADR 0047 item 5).
            Ok(Sourcing::Now)
        } else {
            Ok(Sourcing::None)
        }
    }

    /// Sets the community budget, as the owner lowering or raising it does,
    /// and fits it at once.
    pub(crate) async fn set_community_quota(&self, bytes: u64) -> Result<()> {
        let _one = self.pulling_communities.lock().await;
        self.community_room.quota.store(bytes, Ordering::Relaxed);
        self.community_room
            .own_refused
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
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

    /// A fetch takes from its community's share and the quota, and never
    /// past either.
    #[test]
    fn a_fetch_fits_its_share_and_the_quota() {
        let mut budget = Budget {
            picked: HashSet::new(),
            opened: 0,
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
