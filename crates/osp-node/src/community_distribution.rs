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
//! what came needed. With none left to go, the fetch stops. Never
//! one the owner opened since the wanted file was opened or posted, and
//! never the author's own (`db::community_holds`). A send to another node
//! orders the copies but protects none (amended 2026-12-11, what counts as
//! use), so a file wanted before every copy was last sent still gets room. Room goes in order (amended
//! 2026-12-11): the copies fetched automatically go before the files Kim
//! opened, and only a file she opened takes the room of another she
//! opened. Records come before all copies: a checked record that doesn't
//! fit lets copies go too (`community_budget`). No wait and no check: the
//! node counts nobody's copies. The owner's limits, the disk floor,
//! deletes and unsubscribing let copies go as before
//! (`fit_community_room`).

use std::{
    collections::{HashSet, VecDeque},
    time::Duration,
};

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};
use tracing::debug;

use crate::{
    community_copies::{Budget, CommunityDecision, Sourcing},
    community_diag::FailureCount,
    db::{
        community_copies::File,
        community_distribution::{Kept, Want, Why},
        now_ms,
    },
    node::Core,
    scarcity::FetchWhy,
};

/// How long after it's published a post's files count as new (ADR 0047,
/// amended 2026-12-10): a week, so a post stays in circulation while its
/// author is away for a few days. 4.6's runs may change it.
pub(crate) const NEW_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Wanted files of a community looked at a round.
const WANTED_LOOKAHEAD: usize = 64;
/// Every how many rounds with failed files waiting the first place goes to
/// one of them (ADR 0047, part F): a starting value 4.6's spec may change.
pub(crate) const GUARD_EVERY: u64 = 4;

/// The room a picked file's fetch may make as its checked bytes come (ADR
/// 0047, amended 2026-12-11: when copies go).
#[derive(Debug)]
pub(crate) struct RoomFor {
    /// The file it's for.
    pub wanted: BlobHash,
    pub since_ms: i64,
    pub why: Why,
    /// New bytes it takes before a copy goes: the free room it was given.
    pub free: u64,
    /// The copies that may go for it, in order.
    pub copies: VecDeque<Kept>,
    /// New checked bytes so far.
    pub arrived: u64,
    /// Bytes of the copies that went for it.
    pub made: u64,
}

impl Core {
    /// The files `community` fetches now, at most `at_most`, the share taken
    /// for each, with the copies that may go for it as its bytes come, used
    /// least lately first. A wanted file that can't get room is passed over,
    /// and the owner told.
    pub(crate) async fn files_to_distribute(
        &self,
        community: &CommunityId,
        budget: &mut Budget,
        at_most: usize,
    ) -> Result<Vec<(File, Option<RoomFor>)>> {
        if self.community_room.under_floor() {
            return Ok(Vec::new());
        }
        let now = now_ms();
        let since = now - self.sim.community_new_for.as_millis() as i64;
        let wanted = self
            .db
            .distribution_wanted(community, since, WANTED_LOOKAHEAD)?;
        let ready = self.db.reachable_ready(community, now)?;
        let (waited, free): (Vec<EndpointId>, Vec<EndpointId>) =
            ready.iter().partition(|p| self.busy.waiting(p, now));
        let mut kept: Option<Vec<Kept>> = None;
        let mut fetch = Vec::new();
        let mut short = false;
        let (order, guard) = self.guard_order(community, wanted);
        let mut guarded = false;
        let mut seen_by_guard: HashSet<BlobHash> = HashSet::new();
        for (w, by_guard) in order {
            if fetch.len() == at_most {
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
            // As when counting: a file no ready peer may be a source of
            // waits (ADR 0047 §4.4, amended 2026-12-07), unless it's here.
            if !ready.is_empty() {
                let sourcing = self.sourcing(community, &w.blob, &free, &waited, now)?;
                if sourcing != Sourcing::Now && self.store.stored_size(&w.blob).await?.is_none() {
                    match sourcing {
                        Sourcing::Waiting => self.community_diag.file_waiting(),
                        _ => self.community_diag.no_source(),
                    }
                    continue;
                }
            }
            let mut room_for = None;
            if !budget.take(community, w.size) {
                let free = budget.free(community);
                let need = w.size.saturating_sub(free);
                let order = match &mut kept {
                    Some(k) => k,
                    None => kept.insert(self.db.turnover_order(community)?),
                };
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
                if !budget.take(community, w.size) {
                    short = true;
                    continue;
                }
                room_for = Some(RoomFor {
                    wanted: w.blob,
                    since_ms: w.since_ms,
                    why: w.why,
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
            fetch.push((
                File {
                    blob: w.blob,
                    size: w.size,
                    copies: 0,
                },
                room_for,
            ));
        }
        if guard && !guarded {
            self.community_diag.failures(FailureCount::GuardNone, 1);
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
            match self.db.community_opened_ms(community, &k.blob) {
                Ok(Some(opened)) if room.why != Why::Opened || opened >= room.since_ms => continue,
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
}
