//! Holders of the files the owner opened (ADR 0047, amended 2026-12-17:
//! the authors' load, after the last run at 1,000 subscribers; accepted the
//! same day with the maintainer's five changes).
//!
//! Kim opens a post's file her node doesn't hold. A holder announces a new
//! post's file once, as it comes to hold it, and Kim's node keeps an
//! announced source for 24 hours, so for an older post often no peer but
//! the file's authors' nodes is known to hold it, and they'd send it. Before
//! that, her node asks some of its established peers in the community which
//! of such files they hold: the bounded `have` a newcomer's first fill asks.
//! A peer that says it holds one is a claimed source of it for 2 hours
//! (`CLAIM_FRESH_MS`), and the fetch asks it before the authors' nodes,
//! which stay the fallback. A peer that says it doesn't isn't asked about
//! that file again while its word holds (`UNHELD_FOR_MS`, longer with its
//! strikes).
//!
//! **What the peer sees.** The question goes from the viewing endpoint for
//! the files the owner opened that a fetch from that peer uses too (ADR
//! 0047, the route's correction), never from the media endpoint, whose
//! binding her public ID signed, nor from automatic distribution's. So the
//! endpoint doesn't tie the question, or the opening, to her node. That's
//! all it hides: a peer may still link them by their timing, as the
//! question comes in her node's round with its other requests, and the
//! relays that carry it see her node's IP address and which peer it asks.
//!
//! **Bounds.** After the round's pulls and before its fetches, so a peer
//! that says yes sends the file in that round, the authors' nodes after
//! it; with no yes, they send it, in that round too. Nothing is asked
//! unless the subscription is active and the disk isn't under its floor,
//! the safeguards its fetches keep, and both are checked again before each
//! question. A file is asked about only while no peer but its authors'
//! nodes is known to hold it and ready to send it, and it isn't waiting out
//! its own wait (a claim doesn't end one: it costs nothing to fake). At
//! most 3 questions a community a round, the peers that answered a pull
//! this round first, the files' authors' nodes never among those asked,
//! each peer at most once an hour, the turn the first fill's questions take
//! (`HAVE_EVERY_MS`), about up to 8 files each, those opened earliest
//! first. And at most `OPENED_TIME` a round on the whole node, for every
//! community together: leasing or making the endpoint, connecting and
//! waiting for the answer all count. A question still going when that
//! time is up is cut short and counts as unanswered, and the files left
//! wait for the next round, so the questions never hold up the fetches or
//! the other communities for long. Nothing else is sent or kept: no
//! announcement, notification or new request, and only the claims and
//! words against copies a `have` answer always leaves.

use std::{collections::HashSet, time::Duration};

use anyhow::{Result, anyhow};
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};
use tokio::time::Instant;
use tracing::debug;

use crate::{
    busy::is_busy,
    community_copies::known_holder,
    community_diag::{AnnounceCount as A, BusyPath, FailureCount},
    db::now_ms,
    node::Core,
};

/// Questions about the files the owner opened a community a round: as many
/// as a first fill asks.
const OPENED_QUESTIONS: usize = 3;
/// Files named in one question: as many as recovery names.
const OPENED_FILES: usize = 8;
/// The files the owner opened looked at a round, the earliest opened first.
const OPENED_LOOKAHEAD: usize = 64;
/// The longest a round spends on these questions, for every community
/// together (provisional): the endpoint, connecting and the answers
/// included.
pub(crate) const OPENED_TIME: Duration = Duration::from_secs(10);

/// A file the owner opened that only its authors' nodes are known to hold.
struct Due {
    blob: BlobHash,
    /// Its authors' nodes, never asked about it.
    authors: Vec<EndpointId>,
    /// The peers whose latest word is that they don't hold it, or that
    /// couldn't be reached for it, waiting that out.
    unheld: HashSet<EndpointId>,
}

impl Core {
    /// After `community`'s pulls: the files the owner opened that no peer
    /// but their authors' nodes is known to hold, asked about of up to 3
    /// of its established peers, `answered` first, the reachable peers
    /// that answered a pull this round, then the rest at random. `time` is
    /// what's left of the round's `OPENED_TIME`: this spends at most that,
    /// and leaves in it what it didn't.
    pub(crate) async fn opened_round(
        &self,
        community: &CommunityId,
        answered: &[EndpointId],
        time: &mut Duration,
    ) -> Result<()> {
        let until = Instant::now() + *time;
        let asked = self.ask_about_opened(community, answered, until).await;
        *time = until.saturating_duration_since(Instant::now());
        asked
    }

    /// Whether the node may ask about `community`'s opened files now: as
    /// for its fetches, the subscription is active and the disk isn't
    /// under its floor.
    fn may_ask_opened(&self, community: &CommunityId) -> Result<bool> {
        Ok(!self.community_room.under_floor() && self.db.subscription_active(community)?)
    }

    /// `opened_round`'s questions, none begun at or after `until`, and one
    /// still going then cut short.
    async fn ask_about_opened(
        &self,
        community: &CommunityId,
        answered: &[EndpointId],
        until: Instant,
    ) -> Result<()> {
        if !self.may_ask_opened(community)? {
            return Ok(());
        }
        let now = now_ms();
        let mut due = self.opened_due(community, now).await?;
        if due.is_empty() {
            return Ok(());
        }
        let ready = self.db.reachable_ready(community, now)?;
        let mut peers: Vec<EndpointId> = answered
            .iter()
            .filter(|p| ready.contains(p))
            .copied()
            .collect();
        let rest: Vec<EndpointId> = ready.into_iter().filter(|p| !peers.contains(p)).collect();
        peers.extend(crate::community::shuffled(rest));
        let diag = &self.community_diag;
        let mut asked = 0;
        let mut out_of_time = false;
        for peer in peers {
            if asked == OPENED_QUESTIONS || due.is_empty() {
                break;
            }
            // Not its own posts' files, nor those it said lately it
            // doesn't hold.
            let files: Vec<BlobHash> = due
                .iter()
                .filter(|d| !d.authors.contains(&peer) && !d.unheld.contains(&peer))
                .map(|d| d.blob)
                .collect();
            if files.is_empty()
                || self.db.claims_doubted(community, &peer, now)?
                || self.waiting_for(&peer, BusyPath::Have)
            {
                continue;
            }
            // The owner may have paused or left the community, or the disk
            // filled, while the last question went.
            if !self.may_ask_opened(community)? {
                break;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                out_of_time = true;
                break;
            }
            if !self.db.take_have_turn(community, &peer, now_ms())? {
                continue;
            }
            asked += 1;
            diag.announce(A::OpenedQuestions, 1);
            diag.announce(A::OpenedFilesAsked, files.len() as u64);
            let asking = self.ask_have_from(community, peer, files.clone(), true);
            let answer = match tokio::time::timeout(left, asking).await {
                Ok(answer) => answer,
                Err(_) => {
                    out_of_time = true;
                    Err(anyhow!("the round's time for these questions ran out"))
                }
            };
            diag.have(&peer, &files, answer.as_ref().ok().map(Vec::as_slice));
            let held = match answer {
                Ok(held) => held,
                Err(e) => {
                    diag.announce(A::OpenedFailed, 1);
                    if is_busy(&e) {
                        self.note_busy(peer, BusyPath::Have);
                    }
                    debug!(
                        "a `have` about opened files from {} didn't come: {e:#}",
                        peer.fmt_short()
                    );
                    if out_of_time {
                        break;
                    }
                    continue;
                }
            };
            self.note_not_busy(&peer);
            // A claim for each it holds, and for each it doesn't, a while
            // before it's asked for that file, as any `have` answer leaves.
            let ended = self
                .db
                .note_claims(community, &peer, &files, &held, now_ms())?;
            diag.failures(FailureCount::EndedClaim, ended as u64);
            let yes = files.iter().filter(|b| held.contains(b)).count();
            diag.announce(A::OpenedHeld, yes as u64);
            diag.announce(A::OpenedNotHeld, (files.len() - yes) as u64);
            due.retain(|d| !held.contains(&d.blob));
        }
        if out_of_time {
            diag.announce(A::OpenedOutOfTime, 1);
        } else if asked == 0 {
            diag.announce(A::OpenedUnasked, 1);
        }
        Ok(())
    }

    /// Up to 8 of the files the owner opened in `community` that the node
    /// lacks, the earliest opened first, that no peer but their authors'
    /// nodes is known at `now` to hold and ready to send, and not waiting
    /// out their own wait.
    async fn opened_due(&self, community: &CommunityId, now: i64) -> Result<Vec<Due>> {
        let opened = self.db.opened_wants(community, OPENED_LOOKAHEAD)?;
        if opened.is_empty() {
            return Ok(Vec::new());
        }
        let waiting = self.db.files_waiting(community, now)?;
        let ready = self.db.reachable_ready(community, now)?;
        let mut due = Vec::new();
        for w in opened {
            if due.len() == OPENED_FILES {
                break;
            }
            let blob = w.blob;
            // Here already for another reason, the fetch takes it as it is.
            if waiting.contains(&blob) || self.store.stored_size(&blob).await?.is_some() {
                continue;
            }
            let authors = self.blob_author_endpoints(community, &blob)?;
            let evidence = self.db.source_evidence(community, &blob, now)?;
            let usable = ready.iter().any(|p| {
                !authors.contains(p)
                    && !self.busy.waiting(p, now)
                    && evidence.get(p).is_some_and(|e| known_holder(e, now))
            });
            if usable {
                continue;
            }
            let unheld = evidence
                .iter()
                .filter(|(_, e)| e.unheld)
                .map(|(p, _)| *p)
                .collect();
            due.push(Due {
                blob,
                authors,
                unheld,
            });
        }
        Ok(due)
    }
}
