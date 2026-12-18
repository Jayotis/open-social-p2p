//! A newcomer's first fill (ADR 0047, amended 2026-12-10, stage 4 item 6):
//! when Kim's node subscribes, it asks its peers once which of the
//! community's files they hold, and fills its room with those fewest of
//! them hold.
//!
//! **Asking.** A round asks at most 3 peers, each at most hourly (the
//! `have` turns the timed survey had), about up to 256 files each: files
//! not yet asked of that peer, those already asked of the most peers
//! first, so files become known a few at a time. A file counts once
//! `SimSettings::community_fill_peers` peers were asked about it; before
//! that it's unknown, not scarce, and isn't fetched for the fill. A node
//! with fewer peers asks each of them, each hourly, and its files stay
//! unknown until new peers join its circle and are asked in turn. The
//! answers are hints: kept as the claims sources are picked by, and never
//! doubted when a peer later says otherwise.
//!
//! **Fetching.** After the new posts and the files the owner opened, a
//! round fetches the files the fill found, those fewest peers hold first,
//! within the community's free room: the fill takes no room from other
//! copies.
//!
//! **Ending.** It ends, once, when a file it found doesn't fit the share;
//! when every file was asked about and nothing it found is left, once a
//! peer's whole list of posts has been read; or when
//! `SimSettings::community_fill_for` of the node's online time has passed
//! since it began. It never starts again for the subscription. Its
//! progress is in the database, so it goes on after a restart.

use std::time::Duration;

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::community::{CommunityId, MAX_HAVE_BLOBS};
use tracing::{debug, info};

use crate::{
    busy::is_busy,
    community_copies::{Budget, CommunityDecision, Sourcing},
    community_diag::{BusyPath, FailureCount},
    community_distribution::FetchWhy,
    db::{
        community_copies::File,
        community_distribution::Why,
        community_fill::{FillEnd, FillWant},
        now_ms,
    },
    node::Core,
};

/// Peers a file is asked of before what they said counts (provisional;
/// 4.6's spec sets it).
pub(crate) const FILL_PEERS: usize = 3;
/// Most online time a first fill takes (provisional; 4.6's spec sets it).
pub(crate) const FILL_FOR: Duration = Duration::from_secs(48 * 60 * 60);
/// Most `have` questions a round of a fill asks, as the timed survey did.
const FILL_QUESTIONS: usize = 3;
/// Files the fill found looked at a round.
const FILL_LOOKAHEAD: usize = 64;

impl Core {
    /// Begins `community`'s first fill as its subscription becomes active,
    /// unless this subscription had one. Nodes that count copies survey on
    /// a timer instead.
    pub(crate) fn begin_fill(&self, community: &CommunityId) -> Result<()> {
        if self.sim.community_counting {
            return Ok(());
        }
        if self
            .db
            .begin_fill(community, now_ms(), self.db.online_ms()?)?
        {
            self.community_diag.fill_begun();
            debug!(%community, "a first fill began");
        }
        Ok(())
    }

    /// The fill's need, and the earliest publishing time of a new post.
    fn fill_bounds(&self) -> (usize, i64) {
        (
            self.sim.community_fill_peers.max(1),
            now_ms() - self.sim.community_new_for.as_millis() as i64,
        )
    }

    /// One round of `community`'s first fill's questions, if it's open:
    /// ended at its deadline, or once every file was asked about and
    /// nothing it found is left.
    pub(crate) async fn fill_survey(&self, community: &CommunityId) -> Result<()> {
        let Some(began) = self.db.open_fill(community)? else {
            return Ok(());
        };
        let for_ms = self.sim.community_fill_for.as_millis() as i64;
        if self.db.online_ms()? - began >= for_ms {
            return self.end_fill(community, FillEnd::Deadline);
        }
        let (need, new_since) = self.fill_bounds();
        if !self.db.fill_needs_answers(community, need, new_since)? {
            // Covered only once a peer's whole list of posts was read: a
            // large community's records come over several rounds.
            if self.db.fill_listed(community)?
                && self
                    .db
                    .fill_wanted(community, need, new_since, 1)?
                    .is_empty()
            {
                self.end_fill(community, FillEnd::Covered)?;
            }
            return Ok(());
        }
        let now = now_ms();
        let peers = crate::community::shuffled(self.db.reachable_ready(community, now)?);
        let mut asked = 0;
        for peer in peers {
            if asked == FILL_QUESTIONS || !self.db.subscription_active(community)? {
                break;
            }
            if self.waiting_for(&peer, BusyPath::Have) {
                continue;
            }
            let files =
                self.db
                    .fill_files_to_ask(community, &peer, need, new_since, MAX_HAVE_BLOBS)?;
            // Its hourly turn goes only on a question.
            if files.is_empty() || !self.db.take_have_turn(community, &peer, now_ms())? {
                continue;
            }
            asked += 1;
            self.fill_ask(community, peer, files).await?;
        }
        Ok(())
    }

    /// Asks `peer` which of `files` it holds, for the fill.
    async fn fill_ask(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        files: Vec<osp_proto::BlobHash>,
    ) -> Result<()> {
        let answer = self.ask_have(community, peer, files.clone()).await;
        let diag = &self.community_diag;
        diag.have(&peer, &files, answer.as_ref().ok().map(Vec::as_slice));
        diag.fill_asked(files.len(), answer.as_ref().ok().map(Vec::len));
        match answer {
            Ok(held) => {
                self.note_not_busy(&peer);
                let now = now_ms();
                // What sources are picked by: a claim for each it holds,
                // and for each it doesn't, a while before it's asked for
                // the file (ADR 0047 §4.4, amended 2026-12-07).
                let ended = self.db.note_claims(community, &peer, &files, &held, now)?;
                self.community_diag
                    .failures(FailureCount::EndedClaim, ended as u64);
                // A claim is fresh word: a file that failed is back in
                // its place (part F).
                for b in &held {
                    if self.db.lift_failed(community, b)?.is_some() {
                        self.community_diag.failures(FailureCount::LiftedClaim, 1);
                    }
                }
                self.db
                    .note_fill_answers(community, &peer, &files, &held, now)?;
            }
            Err(e) => {
                if is_busy(&e) {
                    self.note_busy(peer, BusyPath::Have);
                }
                debug!(
                    "a first fill's `have` from {} didn't come: {e:#}",
                    peer.fmt_short()
                );
            }
        }
        Ok(())
    }

    /// Ends `community`'s first fill, `why`, if it's open, counting what it
    /// knew.
    pub(crate) fn end_fill(&self, community: &CommunityId, why: FillEnd) -> Result<()> {
        let began = self.db.open_fill(community)?;
        let now = now_ms();
        if !self.db.end_fill(community, why, now)? {
            return Ok(());
        }
        let (need, new_since) = self.fill_bounds();
        let seen = self.db.fill_coverage(community, need, new_since)?;
        let online_ms = self.db.online_ms()? - began.unwrap_or(0);
        self.community_diag.fill_ended(why, &seen, online_ms);
        self.record(|| {
            Ok(CommunityDecision::FillEnded {
                community: *community,
                why,
                known: seen.known,
                held_by_none: seen.held_by_none,
                held_by_one: seen.held_by_one,
                unknown: seen.unknown,
                online_ms,
                at_ms: now,
            })
        });
        info!(
            %community,
            ?why,
            known = seen.known,
            unknown = seen.unknown,
            "a first fill ended"
        );
        Ok(())
    }

    /// The bytes of the files `community`'s open fill found that it lacks:
    /// part of what it wants, so its share makes room for them.
    pub(crate) fn fill_wanted_bytes(&self, community: &CommunityId) -> Result<u64> {
        if self.db.open_fill(community)?.is_none() {
            return Ok(0);
        }
        let (need, new_since) = self.fill_bounds();
        Ok(self
            .db
            .fill_wanted(community, need, new_since, usize::MAX)?
            .iter()
            .map(|w| w.size)
            .sum())
    }

    /// Up to `at_most` of the files `community`'s open fill found, to fetch
    /// now within its free room in `budget`, those fewest peers hold first,
    /// those that failed after the rest (part F); `ready` and `free` are its ready peers and those not waited for, and
    /// `waited` those waited for. The first that doesn't fit ends the fill.
    pub(crate) async fn fill_picks(
        &self,
        community: &CommunityId,
        budget: &mut Budget,
        at_most: usize,
        (ready, free, waited): (&[EndpointId], &[EndpointId], &[EndpointId]),
    ) -> Result<Vec<File>> {
        if at_most == 0 || self.db.open_fill(community)?.is_none() {
            return Ok(Vec::new());
        }
        let (need, new_since) = self.fill_bounds();
        let now = now_ms();
        let mut picks = Vec::new();
        for FillWant {
            blob,
            size,
            holders,
        } in self
            .db
            .fill_wanted(community, need, new_since, FILL_LOOKAHEAD)?
        {
            if picks.len() == at_most {
                break;
            }
            if !ready.is_empty() {
                let sourcing = self.sourcing(community, &blob, free, waited, now)?;
                if sourcing != Sourcing::Now && self.store.stored_size(&blob).await?.is_none() {
                    match sourcing {
                        Sourcing::Waiting => self.community_diag.file_waiting(),
                        _ => self.community_diag.no_source(),
                    }
                    continue;
                }
            }
            if !budget.take(community, size) {
                self.end_fill(community, FillEnd::Full)?;
                break;
            }
            self.db.note_fill_picked(community, &blob, now)?;
            self.community_diag.distribution_picked(Why::Fill);
            self.record(|| {
                Ok(CommunityDecision::Fetch {
                    community: *community,
                    blob,
                    copies: 0,
                    newest_ms: None,
                    claimed: holders,
                    why: FetchWhy::Fill,
                    at_ms: now,
                })
            });
            picks.push(File {
                blob,
                size,
                copies: 0,
            });
        }
        Ok(picks)
    }
}
