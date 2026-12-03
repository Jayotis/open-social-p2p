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
//! check ends the claim and the peer's standing as a partner of the
//! community for 30 days, as bad data does (ADR 0023, ADR 0025).
//!
//! **What it fetches.** The files a community wants, fewest confirmed copies
//! elsewhere first, at random among equals, and none that already has the
//! target, within the community's share of the budget.
//!
//! **Letting a copy go**, three ways, kept apart:
//!
//! - *The node's own optimizing,* when a community's share is full and a
//!   scarcer file wants the room, or the share shrank as others grew: the
//!   held file with the most confirmed copies, if that's at least the
//!   target, waits a random delay of up to a day, then is let go only if at
//!   least the target number of peers pass a fresh check now, within the
//!   release budget of the target plus 2 checks. Otherwise it's kept, and
//!   not picked again for 7 days. Checks from before the wait never count.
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
    collections::{BTreeSet, HashMap},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Result, bail};
use iroh::EndpointId;
use n0_future::{BufferedStreamExt, StreamExt, stream};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityRequest, CommunityResponse, MAX_HAVE_BLOBS},
    rpc::SubscriptionState,
};
use tracing::{debug, info};

use crate::{
    config::StorageConfig,
    db::{community_copies::File, now_ms},
    node::Core,
    store::Source,
};

/// Copies confirmed elsewhere a community's file is fetched up to, and
/// above which a copy may be let go (choice 2: the exploratory run starts
/// here).
pub(crate) const TARGET_COPIES: usize = 5;
/// Longest a copy picked to be let go waits before it's checked again
/// (choice 2).
pub(crate) const RELEASE_DELAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Reachable peers asked `have` a community a round.
const HAVE_PEERS: usize = 3;
/// Estimating checks a community a round, within the day's budget.
const CHECKS_A_ROUND: usize = 16;
/// Releases being checked at once on the node.
const RELEASES_AT_ONCE: usize = 8;
/// Release checks beyond the target: up to the target plus 2.
const RELEASE_SPARE_CHECKS: usize = 2;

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
}

impl Room {
    pub(crate) fn new(storage: &StorageConfig) -> Self {
        Self {
            quota: AtomicU64::new(storage.community_quota_mb << 20),
            short: Mutex::new(BTreeSet::new()),
            under_floor: AtomicBool::new(false),
            floor: AtomicU64::new(crate::health::LOW_DISK_BYTES),
        }
    }

    /// Sets the disk floor: `SimSettings::community_disk_floor`, and tests.
    pub(crate) fn set_floor(&self, bytes: u64) {
        self.floor.store(bytes, Ordering::Relaxed);
    }

    pub(crate) fn quota(&self) -> u64 {
        self.quota.load(Ordering::Relaxed)
    }

    fn set_short(&self, community: &CommunityId, short: bool) {
        let mut set = self.short.lock().unwrap_or_else(|e| e.into_inner());
        if short {
            set.insert(*community);
        } else {
            set.remove(community);
        }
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

/// A community's place in the budget for one round: what it holds and its
/// share, both in bytes.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Share {
    pub held: u64,
    pub share: u64,
}

/// The room left for fetching in one round.
#[derive(Debug, Default)]
pub(crate) struct Budget {
    pub shares: HashMap<CommunityId, Share>,
    /// The quota less everything held for communities.
    pub left: u64,
}

impl Budget {
    /// Takes `size` from `community`'s share and the quota if both have it.
    fn take(&mut self, community: &CommunityId, size: u64) -> bool {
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
fn shares_of(wants: &[(CommunityId, u64)], quota: u64) -> HashMap<CommunityId, u64> {
    let sizes: Vec<(CommunityId, usize)> = wants.iter().map(|(c, w)| (*c, *w as usize)).collect();
    let mut shares: HashMap<CommunityId, u64> = wants.iter().copied().collect();
    for (c, cut) in crate::db::evidence::order::tag_targets(&sizes, quota as usize) {
        shares.insert(c, cut as u64);
    }
    shares
}

/// A random time within `delay` of `now`.
fn due_within(now: i64, delay: Duration) -> i64 {
    now + (crate::sync::random_fraction() * delay.as_millis() as f64) as i64
}

impl Core {
    fn target_copies(&self) -> usize {
        self.sim.community_copies.max(1)
    }

    /// The budget at `now`: every subscription's share, paused ones
    /// included, as what they hold counts against it.
    pub(crate) fn community_budget(&self, now: i64) -> Result<Budget> {
        let target = self.target_copies();
        let mut wants = Vec::new();
        let mut held = HashMap::new();
        for sub in self.db.subscriptions()? {
            if sub.state == SubscriptionState::Checking {
                continue;
            }
            let (h, w) = self.db.community_wants(&sub.community, now, target)?;
            wants.push((sub.community, w));
            held.insert(sub.community, h);
        }
        let quota = self.community_room.quota();
        let shares = shares_of(&wants, quota);
        let total: u64 = held.values().sum();
        Ok(Budget {
            shares: held
                .into_iter()
                .map(|(c, held)| {
                    let share = shares.get(&c).copied().unwrap_or(0);
                    (c, Share { held, share })
                })
                .collect(),
            left: quota.saturating_sub(total),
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
            }
            info!(
                files = freed.len(),
                "the disk is under its floor: copies kept for communities let go"
            );
        }
        let budget = self.community_budget(now)?;
        if budget.shares.values().map(|s| s.held).sum::<u64>() > self.community_room.quota() {
            for (c, s) in &budget.shares {
                let mut held = s.held;
                for f in self.db.held_for(c, now)? {
                    if held <= s.share {
                        break;
                    }
                    if let Some(gone) = self.db.release_community_file(c, &f.blob)? {
                        freed.push(gone);
                    }
                    held = held.saturating_sub(f.size);
                }
                debug!(
                    community = %c.fmt_short(),
                    "over its share of a lowered budget: copies let go"
                );
            }
        }
        self.store.let_go(&freed).await;
        Ok(())
    }

    /// Asks up to 3 of `community`'s reachable peers, each at most once an
    /// hour, which of its files they hold, then checks a piece of the
    /// claims due a check, within the estimating budget.
    pub(crate) async fn survey_copies(&self, community: &CommunityId) -> Result<()> {
        let now = now_ms();
        let peers = crate::community::shuffled(self.db.reachable_ready(community, now)?);
        let mut asked = 0;
        for peer in peers {
            if asked == HAVE_PEERS || !self.db.subscription_active(community)? {
                break;
            }
            if !self.db.take_have_turn(community, &peer, now_ms())? {
                continue;
            }
            asked += 1;
            let files = self.db.files_to_ask(community, MAX_HAVE_BLOBS)?;
            if files.is_empty() {
                return Ok(());
            }
            match self.ask_have(community, peer, files.clone()).await {
                Ok(held) => self
                    .db
                    .note_claims(community, &peer, &files, &held, now_ms())?,
                Err(e) => debug!("`have` from {} didn't come: {e:#}", peer.fmt_short()),
            }
        }
        for (blob, size, peer) in self.db.claims_to_check(community, now, CHECKS_A_ROUND)? {
            if !self.db.subscription_active(community)? {
                break;
            }
            if !self.db.take_estimate_check(&blob, now_ms())? {
                continue;
            }
            self.check_copy(community, &blob, size, peer).await?;
        }
        Ok(())
    }

    /// Which of `blobs` `peer` holds for `community`.
    async fn ask_have(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        blobs: Vec<BlobHash>,
    ) -> Result<Vec<BlobHash>> {
        let req = CommunityRequest::Have {
            community: *community,
            blobs: blobs.clone(),
        };
        let CommunityResponse::Have { blobs: held } = self.ask_community(peer, &req).await? else {
            bail!("it answered `have` with something else");
        };
        Ok(held.into_iter().filter(|b| blobs.contains(b)).collect())
    }

    /// One piece check of `peer`'s claim to `blob`: a pass confirms the
    /// copy; a failure ends the claim, and the peer's standing as a partner.
    async fn check_copy(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        size: u64,
        peer: EndpointId,
    ) -> Result<bool> {
        match self.store.check_piece(blob, size, Source::from(peer)).await {
            Ok(()) => {
                self.db.note_confirmed(community, blob, &peer, now_ms())?;
                Ok(true)
            }
            Err(e) => {
                debug!(
                    "{}'s copy of {} failed its piece check: {e:#}",
                    peer.fmt_short(),
                    blob.fmt_short()
                );
                self.db.note_check_failed(community, blob, &peer)?;
                self.db.bad_partner(community, &peer, &peer, now_ms())?;
                Ok(false)
            }
        }
    }

    /// The files `community` wants, in the order to fetch them, the share
    /// taken for each: fewest confirmed copies elsewhere first, none with
    /// the target. Stops at the first that doesn't fit, as a scarcer file
    /// is never passed over for a smaller one: then a copy with the target
    /// waits to be let go for it, and if none can, the owner is told. A
    /// community over its share, as others grew, has a copy wait too.
    pub(crate) fn files_to_fetch(
        &self,
        community: &CommunityId,
        budget: &mut Budget,
        at_most: usize,
    ) -> Result<Vec<File>> {
        // Under the disk floor nothing comes in.
        if self.community_room.under_floor.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        let now = now_ms();
        let target = self.target_copies();
        let mut fetch = Vec::new();
        let mut short = false;
        for f in self
            .db
            .wanted_by_scarcity(community, now, target, at_most)?
        {
            if !budget.take(community, f.size) {
                short = true;
                break;
            }
            fetch.push(f);
        }
        let over = budget
            .shares
            .get(community)
            .is_some_and(|s| s.held > s.share);
        let mut waiting = self.db.releases_waiting(community)? > 0;
        if (short || over)
            && let Some(f) = self.db.release_candidate(community, now, target)?
        {
            let due = due_within(now, self.sim.community_release_delay);
            waiting |= self.db.schedule_release(community, &f.blob, due)?;
        }
        self.community_room.set_short(community, short && !waiting);
        Ok(fetch)
    }

    /// Checks again each copy due to be let go, at most 8 at once on the
    /// node, and lets it go only if enough peers pass a fresh check.
    pub(crate) async fn run_due_releases(&self) -> Result<()> {
        let due = self.db.due_releases(now_ms())?;
        let checks = due.into_iter().map(|(c, blob)| async move {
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
        for peer in crate::community::shuffled(self.db.reachable_ready(community, now_ms())?) {
            if checked == budget || passed >= target {
                break;
            }
            let claims = match self.ask_have(community, peer, vec![*blob]).await {
                Ok(held) => held.contains(blob),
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
            self.db
                .note_claims(community, &peer, std::slice::from_ref(blob), held, now_ms())?;
            if !claims {
                continue;
            }
            checked += 1;
            if self.check_copy(community, blob, size, peer).await? {
                passed += 1;
            }
        }
        if passed >= target && self.db.subscription_active(community)? {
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
            shares: [
                (
                    c(1),
                    Share {
                        held: 0,
                        share: 100,
                    },
                ),
                (c(2), Share { held: 0, share: 50 }),
            ]
            .into(),
            left: 120,
        };
        assert!(budget.take(&c(1), 80));
        assert!(!budget.take(&c(1), 30));
        assert!(!budget.take(&c(2), 50));
        assert!(budget.take(&c(2), 40));
        assert_eq!(budget.left, 0);
        assert!(!budget.take(&c(3), 0));
    }
}
