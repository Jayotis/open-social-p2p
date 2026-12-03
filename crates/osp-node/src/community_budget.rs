//! One budget (ADR 0047 §4.5): a community's records take their room in
//! the community budget with its files, and what comes in is bounded until
//! stage 12 can trim records by age.
//!
//! Each round, after the owner's limits are met (`fit_community_room`),
//! every community gets its room for records: the share it would have if it
//! wanted more (its ceiling), with a fifth of that as its essential
//! reserve. A record from a peer then comes in only if it fits:
//!
//! - **An ordinary record** while the community's records and it fit the
//!   room, and the budget has it. Otherwise it's passed over, and the
//!   community is behind: once room comes, its cursors start again, so its
//!   pulls fetch, by the have/want comparison, what was passed over.
//! - **An essential record** (the founding record, a delete) the same way,
//!   or, if the reserve has room for it, by removing ordinary records to
//!   make it. Otherwise nothing more comes in for the community, and the
//!   owner is told it needs more room to stay up to date. It never goes
//!   over.
//!
//! The owner's own records always come in, and count: one that leaves too
//! little room is met by the next round's fit.

use std::{collections::HashMap, sync::atomic::Ordering};

use anyhow::{Result, ensure};
use osp_proto::{
    Payload, SignedObject,
    community::{CommunityId, MAX_RECORD_BYTES},
    rpc::{CatchUp, CommunitySubscription, SubscriptionState},
};
use tracing::{debug, info};

use crate::{
    community::Received,
    community_copies::{Budget, mark},
    db::{now_ms, subscriptions::Subscription},
    node::Core,
};

/// A community's room for records in one round, in bytes.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RecordRoom {
    /// What its records may take: its ceiling.
    pub room: u64,
    /// A fifth of it, which essential records may take back from ordinary
    /// ones.
    pub reserve: u64,
    pub records: u64,
    pub essential: u64,
}

/// Every community's room for records, and the budget left.
#[derive(Debug, Default)]
pub(crate) struct RecordRooms {
    pub by: HashMap<CommunityId, RecordRoom>,
    pub left: u64,
}

/// Whether a record from a peer comes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Admit {
    Yes,
    /// If this many bytes of ordinary records are removed first.
    MakeRoom(u64),
    No,
}

impl RecordRooms {
    fn admit(&self, community: &CommunityId, size: u64, essential: bool) -> Admit {
        // Not yet given room, as a subscription still checking: the next
        // round's fit meets the limits.
        let Some(r) = self.by.get(community) else {
            return Admit::Yes;
        };
        if r.records + size <= r.room && size <= self.left {
            return Admit::Yes;
        }
        if essential && r.essential + size <= r.reserve {
            let need = (r.records + size)
                .saturating_sub(r.room)
                .max(size.saturating_sub(self.left));
            return Admit::MakeRoom(need);
        }
        Admit::No
    }

    fn note(&mut self, community: &CommunityId, size: u64, essential: bool) {
        if let Some(r) = self.by.get_mut(community) {
            r.records += size;
            if essential {
                r.essential += size;
            }
        }
        self.left = self.left.saturating_sub(size);
    }

    fn freed(&mut self, community: &CommunityId, bytes: u64) {
        if let Some(r) = self.by.get_mut(community) {
            r.records = r.records.saturating_sub(bytes);
        }
        self.left += bytes;
    }

    /// Whether an ordinary record of the largest size couldn't come in.
    pub(crate) fn ordinary_full(&self, community: &CommunityId) -> bool {
        self.by.get(community).is_some_and(|r| {
            r.records + MAX_RECORD_BYTES as u64 > r.room || (MAX_RECORD_BYTES as u64) > self.left
        })
    }
}

/// Whether a listed record of `kind` is essential on arrival: a delete, or
/// the community's founding record. Records others depend on come as what
/// a waiting record needs, and are let in as essential too.
pub(crate) fn essential_on_arrival(
    community: &CommunityId,
    id: &osp_proto::ObjectId,
    kind: &str,
) -> bool {
    kind == "delete" || *id == community.founding()
}

impl Core {
    /// Each community's room for records from `budget`. A community behind
    /// with room again starts its cursors over; one told it needs more
    /// room isn't once it has some.
    pub(crate) fn refresh_record_rooms(&self, budget: &Budget) -> Result<()> {
        let mut by = HashMap::new();
        for (c, s) in &budget.shares {
            let room = RecordRoom {
                room: s.ceiling,
                reserve: s.ceiling / 5,
                records: s.records.all,
                essential: s.records.essential,
            };
            let free = room.room.saturating_sub(room.records).min(budget.left);
            let largest = MAX_RECORD_BYTES as u64;
            if free >= largest.max(room.room / 10) && self.db.behind(c)? {
                self.db.catch_up_passed_over(c)?;
                debug!(community = %c.fmt_short(), "room again: what was passed over is fetched");
            }
            if free >= largest || room.essential + largest <= room.reserve {
                mark(&self.community_room.stale, c, false);
            }
            by.insert(*c, room);
        }
        *self
            .community_room
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = RecordRooms {
            by,
            left: budget.left,
        };
        Ok(())
    }

    /// Lets `obj`, from a peer, into `community` if it fits (module docs),
    /// removing ordinary records for an essential one if it must. None if
    /// it may go through the checking path; otherwise why it didn't.
    pub(crate) fn admit_record(&self, obj: &SignedObject) -> Result<Option<Received>> {
        let Ok(Payload::Community(record)) = obj.stored_payload() else {
            return Ok(None);
        };
        let id = obj.id();
        if self.db.community_has(&id)? {
            return Ok(None);
        }
        let community = record.community_of(id);
        let essential = record.deletes().is_some() || record.body.is_founding();
        let size = serde_json::to_string(obj)?.len() as u64;
        let admit = self
            .community_room
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .admit(&community, size, essential);
        match admit {
            Admit::Yes => Ok(None),
            Admit::MakeRoom(need) => {
                let freed = self.db.remove_ordinary_records(&community, need)?;
                let files = self.db.release_unused_community_files(&community)?;
                self.letting_go
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .extend(files);
                self.community_room
                    .records
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .freed(&community, freed);
                if freed >= need {
                    debug!(
                        community = %community.fmt_short(),
                        freed,
                        "ordinary records removed to make room for an essential one"
                    );
                    return Ok(None);
                }
                self.no_room(&community, essential)
            }
            Admit::No => self.no_room(&community, essential),
        }
    }

    /// A record didn't fit `community`: an ordinary one is passed over, and
    /// the community is behind; for an essential one, nothing more comes in
    /// and the owner is told.
    fn no_room(&self, community: &CommunityId, essential: bool) -> Result<Option<Received>> {
        if essential {
            mark(&self.community_room.stale, community, true);
            info!(
                community = %community.fmt_short(),
                "its essential records fill its reserve: it needs more room to stay up to date"
            );
        } else {
            self.db.set_behind(community, true)?;
        }
        Ok(Some(Received::NoRoom { essential }))
    }

    /// Counts a record just stored from a peer in its community's room.
    pub(crate) fn note_record(&self, obj: &SignedObject) {
        let Ok(Payload::Community(record)) = obj.stored_payload() else {
            return;
        };
        let size = serde_json::to_string(obj).map_or(0, |s| s.len() as u64);
        let essential = record.deletes().is_some() || record.body.is_founding();
        self.community_room
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .note(&record.community_of(obj.id()), size, essential);
    }

    /// Whether an ordinary record of `community` couldn't come in now.
    pub(crate) fn ordinary_full(&self, community: &CommunityId) -> bool {
        self.community_room
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ordinary_full(community)
    }

    /// The owner's cap on `community`, in megabytes, or none; what's over
    /// it goes at once.
    pub(crate) async fn set_community_limit(
        &self,
        community: &CommunityId,
        mb: Option<u64>,
    ) -> Result<()> {
        let _one = self.pulling_communities.lock().await;
        ensure!(
            self.db.set_community_limit(community, mb)?,
            "not subscribed to that community"
        );
        self.fit_community_room().await
    }

    /// A subscription as the owner's requests show it, with its place in
    /// `budget` (ADR 0047 §4.7).
    pub(crate) fn show_subscription(
        &self,
        sub: Subscription,
        budget: &Budget,
    ) -> Result<CommunitySubscription> {
        let c = sub.community;
        let share = budget.shares.get(&c).copied().unwrap_or_default();
        let (files, under) =
            self.db
                .community_files(&c, now_ms(), self.sim.community_copies.max(1))?;
        let catch_up = match self.db.catching_up(&c)? {
            false => None,
            true if self
                .community_room
                .unanswered
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(&c) =>
            {
                Some(CatchUp::Unavailable)
            }
            true => Some(CatchUp::Synchronizing),
        };
        let mut problems = Vec::new();
        if sub.room_paused {
            problems.push("paused: its records need more room than its share".to_string());
        }
        if self
            .community_room
            .stale
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&c)
        {
            problems.push("needs more room than its share to stay up to date".to_string());
        }
        if self.community_room.is_short(&c) {
            problems.push("wants more room than its share".to_string());
        }
        Ok(CommunitySubscription {
            community: c,
            state: sub.state,
            since_ms: sub.since_ms,
            catch_up,
            held_bytes: share.held.saturating_sub(share.records.all),
            records_bytes: share.records.all,
            share_bytes: share.share,
            limit_mb: sub.limit_mb,
            files,
            files_under_target: under,
            problems,
        })
    }

    /// Every subscription as the owner's requests show it.
    pub(crate) fn community_subscriptions(&self) -> Result<Vec<CommunitySubscription>> {
        let budget = self.community_budget(now_ms())?;
        self.db
            .subscriptions()?
            .into_iter()
            .map(|sub| self.show_subscription(sub, &budget))
            .collect()
    }

    /// What the owner should know about communities, for the node's status.
    pub(crate) fn community_problems(&self) -> Result<Vec<String>> {
        let mut problems = self.community_room.problems();
        for sub in self.db.subscriptions()? {
            if sub.room_paused && sub.state == SubscriptionState::Paused {
                problems.push(format!(
                    "community {} is paused: its records need more room than its share",
                    sub.community.fmt_short()
                ));
            }
        }
        Ok(problems)
    }

    /// The most community files fetched at once since the node started.
    pub(crate) fn most_community_fetches(&self) -> usize {
        self.community_room.most_fetching.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rooms(room: u64, records: u64, essential: u64, left: u64) -> (CommunityId, RecordRooms) {
        let c = CommunityId::from_bytes([1; 32]);
        let r = RecordRoom {
            room,
            reserve: room / 5,
            records,
            essential,
        };
        (
            c,
            RecordRooms {
                by: [(c, r)].into(),
                left,
            },
        )
    }

    /// The reserve is a fifth of the room, inside it: ordinary records use
    /// all of the room, and an essential one takes back from them only up
    /// to the reserve. A room of 0 has no reserve.
    #[test]
    fn the_reserve_is_a_fifth_of_the_room_and_inside_it() {
        let (c, r) = rooms(1_000, 900, 0, 100);
        assert_eq!(r.admit(&c, 100, false), Admit::Yes);
        assert_eq!(r.admit(&c, 101, false), Admit::No);
        // Full of ordinary records: an essential one makes room.
        let (c, r) = rooms(1_000, 1_000, 100, 0);
        assert_eq!(r.admit(&c, 100, true), Admit::MakeRoom(100));
        assert_eq!(r.admit(&c, 101, true), Admit::No);
        // The reserve all essential: nothing more.
        let (c, r) = rooms(1_000, 1_000, 200, 0);
        assert_eq!(r.admit(&c, 1, true), Admit::No);
        // A room of 0: nothing at all.
        let (c, r) = rooms(0, 0, 0, 1_000);
        assert_eq!(r.admit(&c, 1, true), Admit::No);
        assert_eq!(r.admit(&c, 1, false), Admit::No);
        // The budget left counts too, though the room has it.
        let (c, r) = rooms(1_000, 0, 0, 50);
        assert_eq!(r.admit(&c, 60, false), Admit::No);
        assert_eq!(r.admit(&c, 60, true), Admit::MakeRoom(10));
    }
}
