//! Ordinary distribution (ADR 0047, amended 2026-12-10): what Kim's node
//! fetches of a community and what it lets go, with nobody's copies
//! counted.
//!
//! **What it fetches.** First the files Kim opened that it doesn't hold,
//! then the files of posts published in the last 7 days
//! (`SimSettings::community_new_for`), the newest first, each once: the
//! first spread. A file of a new post let go later comes back only if Kim
//! opens it. Older files come when opened, or in a newcomer's first fill
//! (`community_fill`), after these and in the room left.
//!
//! **Authors in turn** (amended 2026-12-12). Among the new posts' files
//! not yet tried, the authors take turns, each one's newest first, the
//! turns going on from round to round: one author posting many files at
//! once, or file after file nobody can send, takes one turn in as many as
//! there are authors with files waiting, not every fetch. An author alone
//! takes every fetch, and one whose files can't be fetched just now gives
//! up the turn to the next. Turns go by who signed the post, however many
//! nodes they have.
//!
//! **Files that failed** (part F). A new post's file the node tried and
//! failed to fetch waits behind the new posts' files it hasn't failed on,
//! the one tried longest ago first, so files nobody can send don't take the
//! places the rest need. The files Kim opened come first, failed or not.
//! Fresh word that someone holds a failed file (a peer's claim, a name from
//! the author's node) puts it back in its place. And in every 4th round
//! with failed files waiting, the first place after the opened files goes
//! to the failed file tried longest ago that a source may send: new posts
//! arriving all the time don't starve it.
//!
//! **What it lets go.** When a wanted file doesn't fit the community's
//! share, the node picks the copies used least lately, served to another
//! node or opened, the oldest to come first, until it would fit. They go
//! only as the file's checked bytes come, the first only once its bytes
//! outgrow the free room (amended 2026-12-11, when copies go): a fetch
//! nobody sends lets nothing go, and one that stops frees no more room than
//! what came needed. With none left to go, the fetch stops. What a fetch
//! that stopped left of its file is kept for the next try, and counts in
//! the budget like a copy; a part nothing came to for `PART_STALL` goes
//! before any whole copy (`Part`).
//!
//! It never lets go of a copy the owner opened since the wanted file was
//! opened or posted, nor of the author's own (`db::community_holds`). A
//! send to another node orders the copies but protects none (amended
//! 2026-12-11, what counts as use), so a file wanted before every copy was
//! last sent still gets room. Room goes in order (amended 2026-12-11): the
//! copies fetched automatically go before the files Kim opened, and only a
//! file she opened takes the room of another she opened. Records come
//! before all copies: a checked record that doesn't fit lets copies go too
//! (`community_budget`). No wait and no check: the node counts nobody's
//! copies. The owner's limits, the disk floor, deletes and unsubscribing
//! let copies go as before (`fit_community_room`).

use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::Duration,
};

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};
use tracing::debug;

use crate::{
    community_copies::{Budget, CommunityDecision, PassedWhy, Sourcing},
    community_diag::FailureCount,
    db::{
        community_copies::File,
        community_distribution::{Kept, Want, Why},
        now_ms,
    },
    node::Core,
};

/// Why a file was planned to be fetched, recorded with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FetchWhy {
    /// Ordinary distribution (ADR 0047, amended 2026-12-10): a post
    /// published lately, fetched as its record arrives.
    New,
    /// The owner opened it.
    Opened,
    /// A newcomer's first fill found few peers hold it; `claimed` is how
    /// many of those asked said they do.
    Fill,
}

/// How long after it's published a post's files count as new (ADR 0047,
/// amended 2026-12-10): a week, so a post stays in circulation while its
/// author is away for a few days. 4.6's runs may change it.
pub(crate) const NEW_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Wanted files of a community looked at a round.
const WANTED_LOOKAHEAD: usize = 64;
/// Every how many rounds with failed files waiting the first place goes to
/// one of them (ADR 0047, part F): a starting value 4.6's spec may change.
pub(crate) const GUARD_EVERY: u64 = 4;
/// How long a part a stopped fetch left may go without new bytes before
/// it's the first to go for room (ADR 0047, amended 2026-12-11): a
/// starting value the small worlds choose. 6 hours outlast a failed
/// file's first two waits, 2 and 4 hours (part F).
pub(crate) const PART_STALL: Duration = Duration::from_secs(6 * 60 * 60);

/// What a community fetch that stopped left of its file, kept for the next
/// try (ADR 0047, amended 2026-12-11: a transfer that stops keeps what
/// came). Its bytes count in the community's budget, as a copy's do.
pub(crate) struct Part {
    pub community: CommunityId,
    /// The checked bytes here.
    pub bytes: u64,
    /// When bytes were last added to it.
    pub added_ms: i64,
    /// Keeps the store's collector off it.
    _kept: crate::store::KeptPartial,
}

/// The room a picked file's fetch may make as its checked bytes come (ADR
/// 0047, amended 2026-12-11: when copies go).
#[derive(Debug)]
pub(crate) struct RoomFor {
    /// The file it's for.
    pub wanted: BlobHash,
    /// When its copies were chosen: one the owner opened since stays.
    pub picked_ms: i64,
    /// New bytes it takes before a copy goes: the free room it was given.
    pub free: u64,
    /// The copies that may go for it, in order.
    pub copies: VecDeque<Kept>,
    /// New checked bytes so far.
    pub arrived: u64,
    /// Bytes of the copies that went for it.
    pub made: u64,
}

/// Communities' files on their way, each with its community and its size:
/// picked, and their fetch not over. A round fetches, and beside it a file
/// the owner waits for, so nothing on its way is picked again, and its room
/// is counted in every budget that didn't pick it.
#[derive(Default)]
pub(crate) struct OnTheWay {
    files: std::sync::Mutex<std::collections::HashMap<BlobHash, (CommunityId, u64)>>,
    /// Files the owner waited for, ever: a round that counted its budget
    /// before the last of them counts it again.
    opened: std::sync::atomic::AtomicU64,
}

impl OnTheWay {
    fn lock(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<BlobHash, (CommunityId, u64)>> {
        self.files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn opened(&self) -> u64 {
        self.opened.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub(crate) fn has(&self, blob: &BlobHash) -> bool {
        self.lock().contains_key(blob)
    }

    fn all(&self) -> Vec<(BlobHash, CommunityId, u64)> {
        self.lock().iter().map(|(b, (c, s))| (*b, *c, *s)).collect()
    }

    /// Notes `blob`, until what's returned is dropped.
    pub(crate) fn begins(&self, community: &CommunityId, blob: &BlobHash, size: u64) -> Coming<'_> {
        self.lock().insert(*blob, (*community, size));
        Coming(self, *blob)
    }
}

/// A file on its way, as long as this is held.
pub(crate) struct Coming<'a>(&'a OnTheWay, BlobHash);

impl Drop for Coming<'_> {
    fn drop(&mut self) {
        self.0.lock().remove(&self.1);
    }
}

/// One the owner waits for, counted when it's over.
pub(crate) struct ForTheOwner<'a>(pub(crate) &'a OnTheWay);

impl Drop for ForTheOwner<'_> {
    fn drop(&mut self) {
        self.0
            .opened
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Core {
    /// The files `community` fetches now, at most `at_most`, the share taken
    /// for each, with the copies that may go for it as its bytes come, used
    /// least lately first. A wanted file that can't get room is passed over,
    /// and the owner told. With `only`, that file the owner opened and no
    /// other. One on its way already is never among them.
    pub(crate) async fn files_to_distribute(
        &self,
        community: &CommunityId,
        budget: &mut Budget,
        at_most: usize,
        only: Option<&BlobHash>,
    ) -> Result<Vec<(File, Option<RoomFor>)>> {
        if self.community_room.under_floor() {
            return Ok(Vec::new());
        }
        // What came for the owner since the budget was counted, and what's
        // on its way for another pick, have their room first.
        if only.is_none() && self.on_the_way.opened() != budget.opened {
            *budget = self.community_budget(now_ms())?;
        }
        for (blob, c, size) in self.on_the_way.all() {
            if budget.picked.insert(blob) {
                budget.take(&c, size);
            }
        }
        let now = now_ms();
        let since = now - self.sim.community_new_for.as_millis() as i64;
        let after = self
            .author_turns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(community)
            .copied();
        let mut wanted = match only {
            Some(_) => self.db.opened_wants(community, usize::MAX >> 1)?,
            None => {
                self.db
                    .distribution_wanted(community, since, WANTED_LOOKAHEAD, after.as_ref())?
            }
        };
        wanted.retain(|w| only.is_none_or(|b| *b == w.blob) && !self.on_the_way.has(&w.blob));
        let ready = self.db.reachable_ready(community, now)?;
        let (waited, free): (Vec<EndpointId>, Vec<EndpointId>) =
            ready.iter().partition(|p| self.busy.waiting(p, now));
        // Files waiting out their own wait: none of their sources is
        // asked (amended 2026-12-11).
        let waiting = self.db.files_waiting(community, now)?;
        // A stalled part whose file may be tried now stays: the try may
        // bring the rest. A file waiting out its own wait may not be.
        let mut stalled = Vec::new();
        for k in self.stalled_parts(community) {
            if waiting.contains(&k.blob)
                || self.sourcing(community, &k.blob, &free, &waited, now)? != Sourcing::Now
            {
                stalled.push(k);
            }
        }
        let mut kept: Option<Vec<Kept>> = None;
        let mut fetch = Vec::new();
        let mut short = false;
        let (order, guard) = self.guard_order(community, wanted);
        let mut guarded = false;
        let mut seen_by_guard: HashSet<BlobHash> = HashSet::new();
        // Whose new post took the last turn this round.
        let mut last_turn = None;
        let passed = |blob: BlobHash, why: PassedWhy| {
            if self.sim.record_passed {
                self.record(|| {
                    Ok(CommunityDecision::Passed {
                        community: *community,
                        blob,
                        why,
                        at_ms: now,
                    })
                });
            }
        };
        let mut order = order.into_iter();
        while let Some((w, by_guard)) = order.next() {
            if fetch.len() == at_most {
                // The files after the round's fetches, each once.
                for (w, by_guard) in std::iter::once((w, by_guard)).chain(order.by_ref()) {
                    if !by_guard && !seen_by_guard.contains(&w.blob) {
                        passed(
                            w.blob,
                            match waiting.contains(&w.blob) {
                                true => PassedWhy::FileWaiting,
                                false => PassedWhy::Slots,
                            },
                        );
                    }
                }
                break;
            }
            // The guard's place goes to one file; the others wait in
            // their own places, and none is looked at twice.
            if by_guard {
                if guarded {
                    continue;
                }
                seen_by_guard.insert(w.blob);
            } else if seen_by_guard.contains(&w.blob) {
                continue;
            }
            if waiting.contains(&w.blob) {
                self.community_diag.failures(FailureCount::FilesWaiting, 1);
                passed(w.blob, PassedWhy::FileWaiting);
                continue;
            }
            // As when counting: a file no ready peer may be a source of
            // waits (ADR 0047 §4.4, amended 2026-12-07), unless it's here.
            if !ready.is_empty() {
                let sourcing = self.sourcing(community, &w.blob, &free, &waited, now)?;
                if sourcing != Sourcing::Now && self.store.stored_size(&w.blob).await?.is_none() {
                    match sourcing {
                        Sourcing::Waiting => {
                            self.community_diag.file_waiting();
                            passed(w.blob, PassedWhy::SourcesBusy);
                        }
                        _ => {
                            self.community_diag.no_source();
                            passed(w.blob, PassedWhy::NoSource);
                        }
                    }
                    continue;
                }
            }
            let mut room_for = None;
            // What a stopped fetch left of it is counted already.
            let size = w
                .size
                .saturating_sub(self.part_bytes_of(community, &w.blob));
            if !budget.take(community, size) {
                let free = budget.free(community);
                let need = size.saturating_sub(free);
                let order = match &mut kept {
                    Some(k) => k,
                    // Stalled parts go before any whole copy.
                    None => kept.insert(
                        stalled
                            .iter()
                            .copied()
                            .chain(
                                self.db
                                    .turnover_order(community, budget.media_room(community))?,
                            )
                            .collect(),
                    ),
                };
                // Never its own part.
                order.retain(|k| !(k.part && k.blob == w.blob));
                // The least lately used first, none the owner opened since
                // this file was wanted (only opening protects: amended
                // 2026-12-11, what counts as use); a file she opened only
                // for another she opened (room in order).
                let mut picked = 0;
                let mut room = 0;
                while room < need
                    && picked < order.len()
                    && order[picked].opened_ms.is_none_or(|o| o < w.since_ms)
                    && (w.why == Why::Opened || !order[picked].opened)
                {
                    room += order[picked].size;
                    picked += 1;
                }
                if room < need {
                    short = true;
                    self.community_diag.no_room();
                    self.record(|| {
                        Ok(CommunityDecision::NoRoom {
                            community: *community,
                            blob: w.blob,
                            at_ms: now,
                        })
                    });
                    continue;
                }
                // They go only as its bytes come: in this round's plan,
                // their room is its, and no other file counts on them.
                let copies: VecDeque<Kept> = order.drain(..picked).collect();
                for k in &copies {
                    budget.give_back(community, k.size);
                }
                if !budget.take(community, size) {
                    short = true;
                    continue;
                }
                room_for = Some(RoomFor {
                    wanted: w.blob,
                    picked_ms: now,
                    free,
                    copies,
                    arrived: 0,
                    made: 0,
                });
            }
            self.community_diag.distribution_picked(w.why);
            if let Some(f) = w.failed {
                guarded |= by_guard;
                self.community_diag.failures(
                    if by_guard {
                        FailureCount::GuardPicks
                    } else {
                        FailureCount::FailedPicked
                    },
                    1,
                );
                self.record(|| {
                    Ok(CommunityDecision::FailedPicked {
                        community: *community,
                        blob: w.blob,
                        fails: f.fails,
                        first_ms: f.first_ms,
                        last_ms: f.last_ms,
                        guard: by_guard,
                        at_ms: now,
                    })
                });
            }
            self.record(|| {
                Ok(CommunityDecision::Fetch {
                    community: *community,
                    blob: w.blob,
                    copies: 0,
                    newest_ms: None,
                    claimed: 0,
                    why: match w.why {
                        Why::New => FetchWhy::New,
                        Why::Opened => FetchWhy::Opened,
                        Why::Fill => FetchWhy::Fill,
                    },
                    at_ms: now,
                })
            });
            if w.author.is_some() {
                last_turn = w.author;
            }
            budget.picked.insert(w.blob);
            fetch.push((
                File {
                    blob: w.blob,
                    size: w.size,
                    copies: 0,
                },
                room_for,
            ));
        }
        if let Some(author) = last_turn {
            self.author_turns
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(*community, author);
        }
        if guard && !guarded {
            self.community_diag.failures(FailureCount::GuardNone, 1);
        }
        if only.is_some() {
            return Ok(fetch);
        }
        // Then a newcomer's first fill, in the room left.
        let left = at_most - fetch.len();
        let found = self
            .fill_picks(community, budget, left, (&ready, &free, &waited))
            .await?;
        fetch.extend(found.into_iter().map(|f| (f, None)));
        self.community_room.set_short(community, short);
        Ok(fetch)
    }

    /// Takes room for `added` new checked bytes of a picked file: from the
    /// free room it was given, then by letting go of its copies in turn
    /// (ADR 0047, amended 2026-12-11: when copies go). A copy the owner
    /// opened since it was picked stays, and so does one gone already. False
    /// if none is left to go: the fetch stops.
    pub(crate) fn make_room(
        &self,
        community: &CommunityId,
        room: &mut RoomFor,
        added: u64,
    ) -> bool {
        room.arrived += added;
        while room.arrived > room.free + room.made {
            let Some(k) = room.copies.pop_front() else {
                return false;
            };
            if k.part {
                if let Some(bytes) = self.drop_part(&k.blob) {
                    room.made += bytes;
                    self.part_went(*community, k.blob, bytes, Some(room.wanted));
                }
                continue;
            }
            match self.db.community_opened_ms(community, &k.blob) {
                Ok(Some(opened)) if opened >= room.picked_ms => continue,
                Ok(_) => {}
                Err(e) => {
                    debug!("reading when a copy was opened: {e:#}");
                    continue;
                }
            }
            let (held, freed) = match self.db.release_community_copy(community, &k.blob) {
                Ok(released) => released,
                Err(e) => {
                    debug!("letting go of a copy for a file's room: {e:#}");
                    continue;
                }
            };
            if !held {
                continue;
            }
            if let Some(blob) = freed {
                self.letting_go
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(blob);
            }
            room.made += k.size;
            self.community_diag.turned_over(k.size);
            self.record(|| {
                Ok(CommunityDecision::TurnedOver {
                    community: *community,
                    blob: k.blob,
                    used_ms: k.used_ms,
                    for_record: false,
                    wanted: Some(room.wanted),
                    at_ms: now_ms(),
                })
            });
        }
        true
    }

    /// The order `wanted` is looked at this round, each marked if it's
    /// there for the starvation guard, and whether this round is the
    /// guard's (ADR 0047, part F): the opened files first; then, in every
    /// `GUARD_EVERY`th round with failed files waiting, the failed files,
    /// the one tried longest ago first, for the first place; then the rest
    /// in their order, the untried before the failed.
    fn guard_order(&self, community: &CommunityId, wanted: Vec<Want>) -> (Vec<(Want, bool)>, bool) {
        let waiting = wanted.iter().any(|w| w.failed.is_some());
        let guard = waiting && {
            let mut rounds = self
                .failed_rounds
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let n = rounds.entry(*community).or_default();
            *n += 1;
            n.is_multiple_of(GUARD_EVERY)
        };
        if waiting {
            self.community_diag.failures(FailureCount::RoundsWaiting, 1);
        }
        if guard {
            self.community_diag.failures(FailureCount::GuardRounds, 1);
        }
        let (opened, rest): (Vec<Want>, Vec<Want>) =
            wanted.into_iter().partition(|w| w.why == Why::Opened);
        let failed: Vec<Want> = if guard {
            rest.iter()
                .filter(|w| w.failed.is_some())
                .copied()
                .collect()
        } else {
            Vec::new()
        };
        let order = opened
            .into_iter()
            .map(|w| (w, false))
            .chain(failed.into_iter().map(|w| (w, true)))
            .chain(rest.into_iter().map(|w| (w, false)))
            .collect();
        (order, guard)
    }

    /// The bytes stopped fetches left of `community`'s files.
    pub(crate) fn part_bytes(&self, community: &CommunityId) -> u64 {
        self.parts()
            .values()
            .filter(|p| p.community == *community)
            .map(|p| p.bytes)
            .sum()
    }

    /// The bytes a stopped fetch left of `blob` for `community`.
    pub(crate) fn part_bytes_of(&self, community: &CommunityId, blob: &BlobHash) -> u64 {
        self.parts()
            .get(blob)
            .filter(|p| p.community == *community)
            .map_or(0, |p| p.bytes)
    }

    /// `community`'s parts nothing came to for `community_part_stall`, the
    /// stalled longest first, as turnover's candidates.
    fn stalled_parts(&self, community: &CommunityId) -> Vec<Kept> {
        let before = now_ms() - self.sim.community_part_stall.as_millis() as i64;
        let mut stalled: Vec<Kept> = self
            .parts()
            .iter()
            .filter(|(_, p)| p.community == *community && p.added_ms <= before)
            .map(|(blob, p)| Kept {
                blob: *blob,
                size: p.bytes,
                used_ms: Some(p.added_ms),
                opened: false,
                opened_ms: None,
                part: true,
            })
            .collect();
        stalled.sort_by_key(|k| (k.used_ms, k.blob));
        stalled
    }

    /// Keeps what a stopped fetch of `blob` for `community` left, if any of
    /// it came and not all: for the next try, counted in the budget.
    pub(crate) async fn keep_part(&self, community: &CommunityId, blob: &BlobHash, size: u64) {
        let bytes = match self.store.present_bytes(blob).await {
            Ok(bytes) if bytes > 0 && bytes < size => bytes,
            Ok(_) => {
                self.drop_part(blob);
                return;
            }
            Err(e) => {
                debug!("reading what a stopped fetch left: {e:#}");
                return;
            }
        };
        let kept = match self.store.keep_partial(blob).await {
            Ok(kept) => kept,
            Err(e) => {
                debug!("keeping what a stopped fetch left: {e:#}");
                return;
            }
        };
        let now = now_ms();
        let mut parts = self.parts();
        let added_ms = match parts.get(blob) {
            Some(p) if p.bytes >= bytes => p.added_ms,
            _ => now,
        };
        parts.insert(
            *blob,
            Part {
                community: *community,
                bytes,
                added_ms,
                _kept: kept,
            },
        );
        self.community_diag.part_kept();
    }

    /// Forgets the part of `blob`, if one was kept: the store may collect
    /// it. Returns its bytes.
    pub(crate) fn drop_part(&self, blob: &BlobHash) -> Option<u64> {
        self.parts().remove(blob).map(|p| p.bytes)
    }

    /// Lets go of parts, `community`'s or any, the longest without new
    /// bytes first, until `need` bytes went: for the owner's limits or the
    /// disk floor, at once. Returns the bytes that went.
    pub(crate) fn let_go_parts(&self, community: Option<&CommunityId>, need: u64) -> u64 {
        let gone: Vec<(BlobHash, Part)> = {
            let mut parts = self.parts();
            let mut order: Vec<(i64, BlobHash)> = parts
                .iter()
                .filter(|(_, p)| community.is_none_or(|c| p.community == *c))
                .map(|(b, p)| (p.added_ms, *b))
                .collect();
            order.sort();
            let mut went = 0;
            let mut gone = Vec::new();
            for (_, blob) in order {
                if went >= need {
                    break;
                }
                if let Some(p) = parts.remove(&blob) {
                    went += p.bytes;
                    gone.push((blob, p));
                }
            }
            gone
        };
        let mut went = 0;
        for (blob, p) in gone {
            went += p.bytes;
            self.part_went(p.community, blob, p.bytes, None);
        }
        went
    }

    /// Lets go of the parts of communities no longer subscribed, and the
    /// stalled parts of those behind: their records come first (amended
    /// 2026-12-11, room in order).
    pub(crate) fn fit_parts(&self) -> Result<()> {
        let before = now_ms() - self.sim.community_part_stall.as_millis() as i64;
        let communities: HashSet<CommunityId> =
            self.parts().values().map(|p| p.community).collect();
        for c in communities {
            let active = self.db.subscription_active(&c)?;
            let behind = active && self.db.behind(&c)?;
            let gone: Vec<(BlobHash, u64)> = {
                let mut parts = self.parts();
                let blobs: Vec<BlobHash> = parts
                    .iter()
                    .filter(|(_, p)| {
                        p.community == c && (!active || (behind && p.added_ms <= before))
                    })
                    .map(|(b, _)| *b)
                    .collect();
                blobs
                    .into_iter()
                    .filter_map(|b| parts.remove(&b).map(|p| (b, p.bytes)))
                    .collect()
            };
            for (blob, bytes) in gone {
                self.part_went(c, blob, bytes, None);
            }
        }
        Ok(())
    }

    /// Counts and records a part let go, for `wanted`'s room if any.
    fn part_went(
        &self,
        community: CommunityId,
        blob: BlobHash,
        bytes: u64,
        wanted: Option<BlobHash>,
    ) {
        self.community_diag.part_let_go(bytes);
        self.record(|| {
            Ok(CommunityDecision::PartLetGo {
                community,
                blob,
                bytes,
                wanted,
                at_ms: now_ms(),
            })
        });
    }

    fn parts(&self) -> std::sync::MutexGuard<'_, HashMap<BlobHash, Part>> {
        self.community_parts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
