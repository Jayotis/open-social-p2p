//! Holders announce (ADR 0047, amended 2026-12-13).
//!
//! When Kim's node comes to hold a new post's file for a community, whole
//! and checked, it announces it once to up to `FANOUT` of its reachable
//! peers there, leaving out those it knows hold the file: those that
//! noted asking about it first, then peers known to take its
//! announcements, then at random (`community_listeners`, step 1 of
//! newcomer-assisted distribution, proposed 2026-12-20). When
//! Alice posts, her node announces her post's files once to up to
//! `AUTHOR_FANOUT`. Files due in the same round go in one message a peer,
//! from the node's community media endpoint with its binding. Nothing else
//! makes a node announce: not receiving an announcement, not serving the
//! file, not a pull. Only new posts' files are announced, which every
//! subscriber's node fetches on its own, so holding one doesn't tell what
//! Kim opened; an announcement does say who sent it.
//!
//! Kim's node takes announcements only from its established peers in the
//! community, the reachable peers, partners among them. One from an
//! endpoint it doesn't know is dropped: it spends none of the
//! introductions newcomers need (amended 2026-12-13, second, part 1).
//! Taking one:
//!
//! - the file wanted and not held: the sender becomes an announced source
//!   of it for 24 hours, or until it says it doesn't hold it;
//! - the file held: the sender is kept as a source the same way, and
//!   nothing else happens;
//! - the post not seen: the announcement waits for the record, an hour at
//!   most, and the sender's records are pulled in the next round;
//! - not a new post's file, or the subscription paused or ended: dropped.
//!
//! A new source (not one known before, nor one waiting out a no for the
//! file, nor one of its authors' nodes) ends the file's wait for a busy
//! source, at most 4 times a day for
//! a file (item 8). Past any limit, an announcement is dropped and counted;
//! nothing kept is pushed out.
//!
//! **Recovery** (item 9). A node can miss every announcement of a file.
//! When a wanted new post's file has no known source but its authors'
//! nodes, the node asks one of the peers it just pulled which of up to 8
//! such files it holds: a `have`, from its community media endpoint, one
//! question a community a round. A file is due the question as soon as
//! it's wanted, the first time (amended 2026-12-13, second, part 4);
//! once a peer was asked about it, only when 30 minutes have passed since
//! its record came. The question goes after the round's pulls and before
//! its fetches, so a peer that says yes is asked for the file in the same
//! round, the author's node after it. A peer that holds one becomes an
//! announced source of it. A peer is asked about a file again only 2
//! hours later, 3 times at most. The authors' nodes don't count as
//! sources here, whatever they announced, and aren't asked: the community
//! carries the file (amended 2026-12-13, second, part 2). The peer asked,
//! if it lacks a file, notes the question for 2 hours when it comes from
//! an established peer; if it comes to hold the file meanwhile, by its
//! ordinary distribution, the asker is among the 8 it announces to, ahead
//! of those picked at random. A note never makes it fetch.

use std::{collections::HashMap, sync::Mutex};

use anyhow::{Result, bail};
use iroh::{EndpointAddr, EndpointId};
use n0_future::{BufferedStreamExt, StreamExt, stream};
use osp_proto::{
    BlobHash, EndpointBinding, EndpointKind,
    community::{COMMUNITY_ALPN, CommunityId, CommunityRequest, CommunityResponse, MAX_ANNOUNCED},
};
use tracing::debug;

use crate::{
    community_copies::known_holder,
    community_diag::{AnnounceCount as A, BusyPath, ConnKind},
    community_listeners::{Listeners, Sign, targets},
    db::{
        community_announce::{RECOVERY_FILES, Taken, Unseen},
        now_ms,
    },
    node::Core,
};

/// Peers a holder announces a file to; the author's node, for her own
/// post's files.
pub(crate) const FANOUT: usize = 8;
pub(crate) const AUTHOR_FANOUT: usize = 64;
/// Files taken an hour: from one sender in one community, in one
/// community, on the node.
pub(crate) const FILES_A_SENDER: u32 = 32;
pub(crate) const FILES_A_COMMUNITY: u32 = 512;
pub(crate) const FILES_ON_NODE: u32 = 2_048;
/// Pulls brought forward an hour, for unseen posts: of one sender in one
/// community, in one community, on the node.
pub(crate) const PULLS_A_SENDER: u32 = 1;
pub(crate) const PULLS_A_COMMUNITY: u32 = 4;
pub(crate) const PULLS_ON_NODE: u32 = 16;
/// Announcements sent at once.
const SENDS_AT_ONCE: usize = 8;
/// The candidates a round looks at for recovery's question, the newest
/// first.
const RECOVERY_LOOKAHEAD: usize = 64;
const HOUR_MS: i64 = 60 * 60 * 1000;

/// What one hour took: by sender in a community, by community, and on the
/// node. It starts again each hour.
#[derive(Debug, Default)]
struct Hourly {
    hour: i64,
    senders: HashMap<(CommunityId, EndpointId), u32>,
    communities: HashMap<CommunityId, u32>,
    node: u32,
}

/// Which of the three limits refused one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Limit {
    Sender,
    Community,
    Node,
}

impl Hourly {
    /// Takes one at `now` within `limits` (a sender's, a community's, the
    /// node's), or says which refused it.
    fn take(
        &mut self,
        now: i64,
        community: &CommunityId,
        sender: &EndpointId,
        limits: (u32, u32, u32),
    ) -> Result<(), Limit> {
        let hour = now.div_euclid(HOUR_MS);
        if self.hour != hour {
            *self = Hourly {
                hour,
                ..Hourly::default()
            };
        }
        let key = (*community, *sender);
        let by_sender = self.senders.get(&key).copied().unwrap_or(0);
        let by_community = self.communities.get(community).copied().unwrap_or(0);
        if by_sender >= limits.0 {
            return Err(Limit::Sender);
        }
        if by_community >= limits.1 {
            return Err(Limit::Community);
        }
        if self.node >= limits.2 {
            return Err(Limit::Node);
        }
        *self.senders.entry(key).or_default() += 1;
        *self.communities.entry(*community).or_default() += 1;
        self.node += 1;
        Ok(())
    }
}

/// What a node keeps in memory of the announcements it takes.
#[derive(Debug, Default)]
pub(crate) struct AnnounceState {
    files: Mutex<Hourly>,
    pulls: Mutex<Hourly>,
    /// Senders of announcements of unseen posts, whose records are pulled
    /// in the community's next round. At most `PULLS_ON_NODE` an hour come
    /// in, and each round takes its community's.
    pull_soon: Mutex<HashMap<CommunityId, Vec<EndpointId>>>,
    /// The peers known to take this node's announcements.
    listeners: Listeners,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl AnnounceState {
    /// Senders whose records `community`'s round pulls first, taken.
    pub(crate) fn pulls_due(&self, community: &CommunityId) -> Vec<EndpointId> {
        lock(&self.pull_soon).remove(community).unwrap_or_default()
    }
}

/// Whether `from` binds `asker` as some node's media endpoint: endpoint
/// authentication, not proof that it takes part in the community.
pub(crate) fn bound_media(from: &EndpointBinding, asker: &EndpointId) -> bool {
    from.kind == EndpointKind::Media && from.endpoint == *asker && from.verify().is_ok()
}

impl Core {
    /// One question to `to`'s media endpoint from this node's, counted as
    /// `kind`.
    pub(crate) async fn ask_from_media_as(
        &self,
        kind: ConnKind,
        to: EndpointId,
        req: &CommunityRequest,
    ) -> Result<CommunityResponse> {
        let Some(media) = self.endpoints.as_ref().and_then(|e| e.media.as_ref()) else {
            bail!("no media endpoint");
        };
        let conn = self
            .measured_connect(
                kind,
                media
                    .endpoint
                    .connect(EndpointAddr::new(to), COMMUNITY_ALPN),
            )
            .await?;
        let answer = crate::community::ask(&conn, req).await;
        conn.close(0u32.into(), b"done");
        if let Err(e) = &answer
            && crate::busy::is_busy(e)
        {
            self.note_busy(to, BusyPath::Referral);
        }
        answer
    }

    /// How long a post's files count as new, in ms.
    fn new_for_ms(&self) -> i64 {
        self.sim.community_new_for.as_millis() as i64
    }

    /// `blob` of `community` came to be held here for the community, whole
    /// and checked: queued to be announced once, if it's a new post's file.
    pub(crate) fn queue_announce(&self, community: &CommunityId, blob: &BlobHash) -> Result<()> {
        self.queue_announce_as(community, blob, false)
    }

    /// The owner posted `blob` in `community`: queued for the author's
    /// announcements.
    pub(crate) fn queue_own_announce(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<()> {
        self.queue_announce_as(community, blob, true)
    }

    fn queue_announce_as(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        author: bool,
    ) -> Result<()> {
        let now = now_ms();
        if !self
            .db
            .file_is_new(community, blob, now - self.new_for_ms())?
        {
            return Ok(());
        }
        let diag = &self.community_diag;
        match self.db.queue_announce(community, blob, author, now)? {
            Some(true) if author => diag.announce(A::QueuedAuthor, 1),
            Some(true) => diag.announce(A::Queued, 1),
            Some(false) => {}
            None => diag.announce(A::QueueFull, 1),
        }
        Ok(())
    }

    /// A sign at `now` that `peer` counts this node as its own peer in
    /// `community` (`community_listeners`). The caller has checked that
    /// this node has `peer` as a peer of either kind.
    pub(crate) fn note_listening(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        sign: Sign,
        now: i64,
    ) {
        let diag = &self.community_diag;
        let let_go = self.announce.listeners.note(community, peer, now);
        diag.announce(A::SignsLetGo, let_go as u64);
        diag.announce(
            match sign {
                Sign::Announced => A::SignsAnnounced,
                Sign::Introduced => A::SignsIntroduced,
                Sign::Referred => A::SignsReferred,
            },
            1,
        );
    }

    /// Announces `community`'s files due, each once: to up to `FANOUT` of
    /// the reachable peers not known to hold it, `AUTHOR_FANOUT` for the
    /// owner's own posts' files, one message a peer. Those whose question
    /// about it was noted come first; then, for a file not the owner's own
    /// post's, peers known to take this node's announcements, leaving 2
    /// places; the rest at random (`community_listeners::targets`).
    pub(crate) async fn announce_round(&self, community: &CommunityId) -> Result<()> {
        let due = self.db.announce_due(community)?;
        if due.is_empty() {
            return Ok(());
        }
        let Some(binding) = self
            .endpoints
            .as_ref()
            .and_then(|e| e.media.as_ref())
            .map(|m| m.binding.clone())
        else {
            return Ok(());
        };
        let diag = &self.community_diag;
        let now = now_ms();
        let mut peers = self.db.reachable_peers(community)?;
        peers.retain(|p| *p != binding.endpoint && !self.busy.waiting(p, now));
        let listening = self.announce.listeners.listening(community, &peers, now);
        let mut plan: HashMap<EndpointId, Vec<BlobHash>> = HashMap::new();
        let mut done = Vec::with_capacity(due.len());
        for (blob, author) in due {
            done.push(blob);
            // A holder's copy may have gone meanwhile; the author's is her
            // own.
            if !author && self.db.holds_for_community(community, &[blob])?.is_empty() {
                continue;
            }
            let evidence = self.db.source_evidence(community, &blob, now)?;
            let tell = |p: &EndpointId| {
                peers.contains(p) && !evidence.get(p).is_some_and(|e| known_holder(e, now))
            };
            let fanout = if author { AUTHOR_FANOUT } else { FANOUT };
            // The peers that asked about it lately first, the latest of
            // them if more did (item 9), within the fan-out.
            let noted: Vec<EndpointId> = self
                .db
                .noted_askers(community, &blob, now)?
                .into_iter()
                .filter(|p| tell(p))
                .take(fanout)
                .collect();
            let rest: Vec<EndpointId> = peers
                .iter()
                .filter(|p| tell(p) && !noted.contains(p))
                .copied()
                .collect();
            // The owner's own post's: as before, whatever the signs, as
            // more of those heard would mean more fetches from her.
            let picked = targets(noted, rest, &listening, fanout, !author);
            diag.announce(A::NotedFirst, picked.noted as u64);
            diag.announce(A::ToListeners, picked.listeners as u64);
            diag.announce(A::AtRandom, picked.random as u64);
            diag.announce(A::ListenersKnown, picked.listening as u64);
            let to = picked.to;
            if to.is_empty() {
                diag.announce(A::NoPeer, 1);
                continue;
            }
            diag.announce(A::FilesAnnounced, 1);
            for p in to {
                plan.entry(p).or_default().push(blob);
            }
        }
        // Never again while new, whatever becomes of the sends.
        self.db.announce_sent(community, &done, now)?;
        let sends: Vec<(EndpointId, Vec<BlobHash>)> = plan
            .into_iter()
            .flat_map(|(peer, blobs)| {
                blobs
                    .chunks(MAX_ANNOUNCED)
                    .map(|c| (peer, c.to_vec()))
                    .collect::<Vec<_>>()
            })
            .collect();
        stream::iter(sends)
            .map(|(peer, blobs)| self.send_announcement(community, peer, blobs, &binding))
            .buffered_unordered(SENDS_AT_ONCE)
            .collect::<Vec<()>>()
            .await;
        Ok(())
    }

    /// One announcement of `blobs` to `peer`.
    async fn send_announcement(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        blobs: Vec<BlobHash>,
        from: &EndpointBinding,
    ) {
        let diag = &self.community_diag;
        diag.announce(A::Messages, 1);
        diag.announce(A::FilesNamed, blobs.len() as u64);
        let req = CommunityRequest::Announce {
            community: *community,
            blobs,
            from: from.clone(),
        };
        match self.ask_from_media_as(ConnKind::Announce, peer, &req).await {
            Ok(CommunityResponse::Announced) => self.note_not_busy(&peer),
            answer => {
                diag.announce(A::MessagesFailed, 1);
                if let Err(e) = answer {
                    debug!(to = %peer.fmt_short(), "an announcement: {e:#}");
                }
            }
        }
    }

    /// The answer to `announce` from `asker`, the same whatever became of
    /// it.
    pub(crate) fn answer_announce(
        &self,
        community: &CommunityId,
        blobs: &[BlobHash],
        from: &EndpointBinding,
        asker: &EndpointId,
    ) -> Result<CommunityResponse> {
        let diag = &self.community_diag;
        diag.announce(A::Received, 1);
        diag.announce(A::FilesReceived, blobs.len() as u64);
        if !bound_media(from, asker) {
            diag.announce(A::Unbound, 1);
            return Ok(CommunityResponse::Announced);
        }
        if !self.db.subscription_active(community)? {
            diag.announce(A::NotSubscribed, 1);
            return Ok(CommunityResponse::Announced);
        }
        let now = now_ms();
        // Only an established peer's. Anyone else's is dropped, and spends
        // none of the introductions' 8 a day, which newcomers need (ADR
        // 0047, amended 2026-12-13, second, part 1): a node that wants to
        // be a peer introduces itself.
        if !self.db.reachable_peers(community)?.contains(asker) {
            diag.announce(A::UnknownSender, 1);
            return Ok(CommunityResponse::Announced);
        }
        // It announces only to its own reachable peers: this node is one.
        self.note_listening(community, asker, Sign::Announced, now);
        let mut unseen = false;
        let mut taken = Vec::new();
        for blob in blobs.iter().take(MAX_ANNOUNCED) {
            if taken.contains(blob) {
                continue;
            }
            taken.push(*blob);
            let limit = lock(&self.announce.files).take(
                now,
                community,
                asker,
                (FILES_A_SENDER, FILES_A_COMMUNITY, FILES_ON_NODE),
            );
            if let Err(l) = limit {
                diag.announce(
                    match l {
                        Limit::Sender => A::SenderLimit,
                        Limit::Community => A::CommunityLimit,
                        Limit::Node => A::NodeLimit,
                    },
                    1,
                );
                continue;
            }
            if !self.db.file_seen(community, blob)? {
                match self.db.keep_unseen(community, blob, asker, now)? {
                    Unseen::Kept => {
                        diag.announce(A::Unseen, 1);
                        unseen = true;
                    }
                    Unseen::Again => {}
                    Unseen::Full => diag.announce(A::UnseenFull, 1),
                }
                continue;
            }
            self.take_announced(community, blob, asker, now)?;
        }
        if unseen {
            self.pull_forward(community, asker, now);
        }
        Ok(CommunityResponse::Announced)
    }

    /// `peer`'s records of `community` pulled in the next round, within the
    /// hour's limits.
    fn pull_forward(&self, community: &CommunityId, peer: &EndpointId, now: i64) {
        let diag = &self.community_diag;
        let taken = lock(&self.announce.pulls).take(
            now,
            community,
            peer,
            (PULLS_A_SENDER, PULLS_A_COMMUNITY, PULLS_ON_NODE),
        );
        if taken.is_err() {
            diag.announce(A::PullsForwardRefused, 1);
            return;
        }
        diag.announce(A::PullsForward, 1);
        let mut soon = lock(&self.announce.pull_soon);
        let peers = soon.entry(*community).or_default();
        if !peers.contains(peer) {
            peers.push(*peer);
        }
    }

    /// `peer` announced `blob` of `community`, whose post this node has
    /// seen.
    fn take_announced(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
        now: i64,
    ) -> Result<()> {
        let diag = &self.community_diag;
        let held = !self.db.holds_for_community(community, &[*blob])?.is_empty();
        if !held
            && !self
                .db
                .file_is_new(community, blob, now - self.new_for_ms())?
        {
            diag.announce(A::NotWanted, 1);
            return Ok(());
        }
        let known = self
            .db
            .source_evidence(community, blob, now)?
            .get(peer)
            .copied()
            .unwrap_or_default();
        match self.db.take_announced(community, blob, peer, now)? {
            Taken::Full => {
                diag.announce(A::SourcesFull, 1);
                return Ok(());
            }
            Taken::Renewed => diag.announce(A::Renewed, 1),
            Taken::New if held => diag.announce(A::AlreadyHeld, 1),
            Taken::New => diag.announce(A::Taken, 1),
        }
        if held {
            return Ok(());
        }
        // It says it holds the file now: a wait after its no ends, so it's
        // asked, but its strikes stay. It isn't a new source.
        if known.unheld {
            if self.db.end_unheld_on_announce(community, blob, peer, now)? {
                diag.announce(A::UnheldEnded, 1);
            }
            return Ok(());
        }
        // An author's node is no new source: it's the file's fallback
        // (amended 2026-12-13, second, part 2).
        if !known_holder(&known, now)
            && !self.blob_author_endpoints(community, blob)?.contains(peer)
        {
            self.new_source(community, blob, now)?;
        }
        Ok(())
    }

    /// A new source of `blob` of `community` became known at `now`: the
    /// file's wait for a busy source ends, within the day's 4 (item 8).
    pub(crate) fn new_source(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<()> {
        match self.db.end_busy_wait(community, blob, now)? {
            Some(true) => self.community_diag.announce(A::BusyWaitsEnded, 1),
            Some(false) => {}
            None => self.community_diag.announce(A::BusyWaitEndsSpent, 1),
        }
        Ok(())
    }

    /// `community`'s files due a recovery question at `now` (item 9):
    /// wanted new posts' files with no peer but their authors' nodes known
    /// to hold them, whose records came 30 minutes ago or more, or that no
    /// peer was asked about yet (amended 2026-12-13, second, part 4):
    /// brought forward once. The newest first, each with whether it's
    /// brought forward.
    fn recovery_due(&self, community: &CommunityId, now: i64) -> Result<Vec<(BlobHash, bool)>> {
        let candidates = self.db.recovery_candidates(
            community,
            now,
            now - self.new_for_ms(),
            RECOVERY_LOOKAHEAD,
        )?;
        let mut due = Vec::new();
        for (blob, early) in candidates {
            let evidence = self.db.source_evidence(community, &blob, now)?;
            // No author's node counts, whatever it announced (ADR 0047,
            // amended 2026-12-13, second, part 2).
            let authors_of = self.blob_author_endpoints(community, &blob)?;
            if evidence
                .iter()
                .any(|(p, e)| !authors_of.contains(p) && known_holder(e, now))
            {
                continue;
            }
            due.push((blob, early));
        }
        Ok(due)
    }

    /// After `community`'s pulls: one recovery question, to the first of
    /// `pulled`, the reachable peers that answered a pull this round in
    /// turn, that may be asked about a file due and isn't its author's
    /// node, naming up to 8 of them.
    pub(crate) async fn recovery_round(
        &self,
        community: &CommunityId,
        pulled: &[EndpointId],
    ) -> Result<()> {
        if pulled.is_empty() {
            return Ok(());
        }
        let now = now_ms();
        let due = self.recovery_due(community, now)?;
        if due.is_empty() {
            return Ok(());
        }
        // An author's node isn't asked about its own files: it's their
        // fallback, not a holder to find (amended 2026-12-13, second, part
        // 2).
        let mut authors_of = HashMap::new();
        for (blob, _) in &due {
            authors_of.insert(*blob, self.blob_author_endpoints(community, blob)?);
        }
        let early: Vec<BlobHash> = due.iter().filter(|(_, e)| *e).map(|(b, _)| *b).collect();
        let due: Vec<BlobHash> = due.into_iter().map(|(b, _)| b).collect();
        for peer in pulled {
            let mut files = self.db.recovery_askable(community, peer, &due, now)?;
            files.retain(|b| !authors_of.get(b).is_some_and(|a| a.contains(peer)));
            if files.is_empty() {
                continue;
            }
            files.truncate(RECOVERY_FILES);
            return self
                .ask_recovery(community, *peer, files, &early, now)
                .await;
        }
        self.community_diag.announce(A::RecoveryUnasked, 1);
        Ok(())
    }

    /// Asks `peer`, from the media endpoint, which of `files` it holds for
    /// `community`: those it does become announced sources of theirs. Those
    /// in `early` are brought forward (part 4), counted apart.
    async fn ask_recovery(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        files: Vec<BlobHash>,
        early: &[BlobHash],
        now: i64,
    ) -> Result<()> {
        let diag = &self.community_diag;
        diag.announce(A::RecoveryQuestions, 1);
        diag.announce(A::RecoveryFilesAsked, files.len() as u64);
        let brought = files.iter().filter(|b| early.contains(b)).count() as u64;
        if brought > 0 {
            diag.announce(A::RecoveryEarly, 1);
            diag.announce(A::RecoveryEarlyFiles, brought);
        }
        self.db.note_recovery_asked(community, &peer, &files, now)?;
        let req = CommunityRequest::Have {
            community: *community,
            blobs: files.clone(),
        };
        let held = match self.ask_from_media_as(ConnKind::Announce, peer, &req).await {
            Ok(CommunityResponse::Have { blobs }) => blobs,
            answer => {
                diag.announce(A::RecoveryFailed, 1);
                if let Err(e) = answer {
                    debug!(to = %peer.fmt_short(), "a recovery question: {e:#}");
                }
                return Ok(());
            }
        };
        self.note_not_busy(&peer);
        let now = now_ms();
        for blob in &files {
            if held.contains(blob) {
                diag.announce(A::RecoveryHeld, 1);
                if early.contains(blob) {
                    diag.announce(A::RecoveryEarlyHeld, 1);
                }
                self.take_announced(community, blob, &peer, now)?;
            } else {
                diag.announce(A::RecoveryNotHeld, 1);
            }
        }
        Ok(())
    }

    /// `asker` asked which of `blobs` this node holds for `community`, and
    /// it holds `held`. If `asker` is an established peer there, the new
    /// posts' files it lacks are noted, 8 at most, so it's told first if
    /// they come (item 9). Nothing is fetched for a note.
    pub(crate) fn note_question(
        &self,
        community: &CommunityId,
        blobs: &[BlobHash],
        held: &[BlobHash],
        asker: &EndpointId,
    ) -> Result<()> {
        if !self.db.reachable_peers(community)?.contains(asker) {
            return Ok(());
        }
        let now = now_ms();
        let since = now - self.new_for_ms();
        let mut lacked = Vec::new();
        for blob in blobs.iter().filter(|b| !held.contains(b)) {
            if lacked.len() == RECOVERY_FILES {
                break;
            }
            if !lacked.contains(blob) && self.db.file_is_new(community, blob, since)? {
                lacked.push(*blob);
            }
        }
        if lacked.is_empty() {
            return Ok(());
        }
        let gone = self.db.keep_notes(community, asker, &lacked, now)?;
        let diag = &self.community_diag;
        diag.announce(A::NotesKept, lacked.len() as u64);
        diag.announce(A::NotesDropped, gone as u64);
        Ok(())
    }

    /// The announcements of `community` that waited for their posts:
    /// taken now the records have come, or counted as expired.
    pub(crate) fn take_unseen_now_seen(&self, community: &CommunityId) -> Result<()> {
        let now = now_ms();
        let (seen, expired) = self.db.unseen_now_seen(community, now)?;
        let diag = &self.community_diag;
        diag.announce(A::UnseenExpired, expired as u64);
        diag.announce(A::UnseenMatched, seen.len() as u64);
        for (blob, peer) in seen {
            self.take_announced(community, &blob, &peer, now)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(n: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
    }

    /// Each sender, each community and the node have their own hourly
    /// limit, and the next hour starts again.
    #[test]
    fn hourly_limits_hold_for_each_sender_community_and_the_node() {
        let c1 = CommunityId::from_bytes([1; 32]);
        let c2 = CommunityId::from_bytes([2; 32]);
        let mut h = Hourly::default();
        let limits = (2, 3, 4);
        assert_eq!(h.take(0, &c1, &ep(1), limits), Ok(()));
        assert_eq!(h.take(1, &c1, &ep(1), limits), Ok(()));
        assert_eq!(h.take(2, &c1, &ep(1), limits), Err(Limit::Sender));
        assert_eq!(h.take(3, &c1, &ep(2), limits), Ok(()));
        assert_eq!(h.take(4, &c1, &ep(3), limits), Err(Limit::Community));
        assert_eq!(h.take(5, &c2, &ep(3), limits), Ok(()));
        assert_eq!(h.take(6, &c2, &ep(4), limits), Err(Limit::Node));
        assert_eq!(h.take(HOUR_MS, &c1, &ep(1), limits), Ok(()));
    }
}
