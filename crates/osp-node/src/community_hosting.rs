//! Hosting notifications and the holders a busy author names (ADR 0047,
//! as amended 2026-12-10, stage 4 part E).
//!
//! Kim's node downloads through throwaway viewing endpoints, so Alice's
//! node can't tell who took a copy, and doesn't need to. Once Kim's node
//! holds a complete, checked copy of one of Alice's files for the community,
//! it queues a hosting notification to her node, sent after a random wait
//! of up to an hour (`SimSettings::community_hosting_delay`) from its
//! community media endpoint with that endpoint's binding. Before each try
//! it checks the file is still held for the community, subscribed and not
//! paused. One whose author's profile hasn't come waits for it up to 7
//! days; one her node doesn't answer is tried again at most 3 times, an
//! hour apart. The queue holds at most 1,024.
//!
//! Alice's node keeps announcers of her own files only, at most 64 a file,
//! each for 7 days. It checks a piece of each announced copy before naming
//! it, at most `CHECKS_AN_HOUR`, the oldest first; one whose check failed
//! is dropped. When it answers busy for a file, Kim's node asks it
//! `who_hosts` once its wait ends, at most daily a file. Alice's node names
//! at most 3 of the checked announcers, drawn for the day from that file's
//! set of at most `NAMED_A_FILE_A_DAY`, and at most `NAMES_A_DAY` a day to
//! one asker. Kim's node takes them as sources of that file only, for a
//! day, after its peers and before the authors' nodes.
//!
//! The binding proves the asker holds that media endpoint's key and that a
//! public ID bound it, not that it subscribed: anyone can make one. The
//! bounds are what hold a scraper back. A hint, not a promise: nothing here
//! earns standing, and nothing in it is periodic. None of it runs while
//! copies are counted, and Kim's side doesn't with
//! `SimSettings::community_hosting_notes` off: the control.

use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
};

use anyhow::{Result, bail};
use iroh::{EndpointAddr, EndpointId, PublicKey};
use osp_proto::{
    BlobHash, EndpointBinding, EndpointKind, Payload,
    community::{COMMUNITY_ALPN, CommunityId, CommunityRequest, CommunityResponse, MAX_NAMED},
};
use tracing::debug;

use crate::{
    community_copies::CommunityDecision,
    community_diag::{BusyPath, ConnKind, FailureCount as F, HostingCount as C},
    db::{
        carriers::DAY_MS,
        community_hosting::{MAX_RETRIES, PROFILE_WAIT_MS, RETRY_AFTER_MS},
        now_ms,
    },
    node::Core,
    store::{Observed, Outcome, PieceFailure, Source},
};

/// Most piece checks of announced copies an author's node makes an hour.
pub(crate) const CHECKS_AN_HOUR: usize = 60;
/// Most names one asker gets a day, across all files.
pub(crate) const NAMES_A_DAY: u32 = 8;
/// Most announcers of one file named in a day, to everyone together.
pub(crate) const NAMED_A_FILE_A_DAY: usize = 16;
/// Most askers whose names given are counted in a day; past them, a new
/// asker gets none that day.
const MAX_ASKERS_A_DAY: usize = 4096;
/// Most notifications sent, and `who_hosts` asked, a community a round.
const SENDS_A_ROUND: usize = 8;
const WHO_HOSTS_A_ROUND: usize = 4;
/// Most piece checks of announced copies a round.
const CHECKS_A_ROUND: usize = 4;

/// What an author's node keeps in memory: its piece checks in the last
/// hour, and the names given each asker today.
#[derive(Debug, Default)]
pub(crate) struct HostingState {
    checks: Mutex<VecDeque<i64>>,
    given: Mutex<(i64, HashMap<EndpointId, u32>)>,
}

impl HostingState {
    /// Piece checks it may make at `now` within the hour's allowance.
    fn checks_left(&self, now: i64) -> usize {
        let mut c = self.checks.lock().unwrap_or_else(|e| e.into_inner());
        while c.front().is_some_and(|t| *t <= now - 60 * 60 * 1000) {
            c.pop_front();
        }
        CHECKS_AN_HOUR.saturating_sub(c.len())
    }

    fn checked(&self, now: i64) {
        self.checks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(now);
    }

    /// Takes up to `want` of `asker`'s names for `day`: how many it may
    /// have.
    fn take_names(&self, asker: &EndpointId, day: i64, want: usize) -> usize {
        let mut g = self.given.lock().unwrap_or_else(|e| e.into_inner());
        if g.0 != day {
            *g = (day, HashMap::new());
        }
        if !g.1.contains_key(asker) && g.1.len() >= MAX_ASKERS_A_DAY {
            return 0;
        }
        let given = g.1.entry(*asker).or_default();
        let n = (NAMES_A_DAY.saturating_sub(*given) as usize).min(want);
        *given += n as u32;
        n
    }
}

/// Whether `from` binds `asker` as some node's media endpoint: endpoint
/// authentication, not proof that it takes part in the community.
pub(crate) fn bound_media(from: &EndpointBinding, asker: &EndpointId) -> bool {
    from.kind == EndpointKind::Media && from.endpoint == *asker && from.verify().is_ok()
}

/// A draw that holds for `day`: `parts` hashed together.
fn draw(day: i64, parts: &[&[u8]]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    h.update(b"osp-who-hosts-v0:");
    h.update(&day.to_le_bytes());
    for p in parts {
        h.update(p);
    }
    *h.finalize().as_bytes()
}

/// The names `own`'s node may give `asker` about `blob` on `day`, at most
/// `MAX_NAMED`, from `announcers`: the file's set for the day, at most
/// `NAMED_A_FILE_A_DAY` and the same for every asker, then this asker's
/// draw from it, never the asker itself. With how many announcers the
/// file's set left out.
fn day_draw(
    own: &PublicKey,
    blob: &BlobHash,
    asker: &EndpointId,
    day: i64,
    mut announcers: Vec<EndpointId>,
) -> (Vec<EndpointId>, usize) {
    announcers.sort_by_key(|e| draw(day, &[own.as_bytes(), blob.as_bytes(), e.as_bytes()]));
    let left_out = announcers.len().saturating_sub(NAMED_A_FILE_A_DAY);
    announcers.truncate(NAMED_A_FILE_A_DAY);
    announcers.retain(|e| e != asker);
    announcers.sort_by_key(|e| {
        draw(
            day,
            &[
                own.as_bytes(),
                blob.as_bytes(),
                asker.as_bytes(),
                e.as_bytes(),
            ],
        )
    });
    announcers.truncate(MAX_NAMED);
    (announcers, left_out)
}

impl Core {
    /// Whether this node's owner wrote a live post of `community` using
    /// `blob`.
    fn owns_file(&self, community: &CommunityId, blob: &BlobHash) -> Result<bool> {
        Ok(self
            .db
            .blob_authors(community, blob)?
            .contains(&self.signer.identity()))
    }

    /// The answer to `hosting` from `asker`: kept as an announcer if `from`
    /// binds it as a media endpoint and `blob` is a file of the owner's
    /// post in `community`, which this node carries.
    pub(crate) fn answer_hosting(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        from: &EndpointBinding,
        asker: &EndpointId,
    ) -> Result<CommunityResponse> {
        let diag = &self.community_diag;
        diag.hosting(C::Received, 1);
        if !bound_media(from, asker) {
            diag.hosting(C::Unbound, 1);
            return Ok(CommunityResponse::Hosting { kept: false });
        }
        if self.sim.community_counting
            || !self.db.subscription_active(community)?
            || !self.owns_file(community, blob)?
        {
            diag.hosting(C::NotOwn, 1);
            return Ok(CommunityResponse::Hosting { kept: false });
        }
        let new = self.db.take_announcer(community, blob, asker, now_ms())?;
        diag.hosting(
            if new {
                C::AnnouncersNew
            } else {
                C::AnnouncersRenewed
            },
            1,
        );
        Ok(CommunityResponse::Hosting { kept: true })
    }

    /// The answer to `who_hosts` from `asker`: at most `MAX_NAMED` of the
    /// checked announcers of the owner's `blob`, drawn for the day from the
    /// file's set of at most `NAMED_A_FILE_A_DAY`, within the asker's
    /// `NAMES_A_DAY`. Never the asker itself.
    pub(crate) fn answer_who_hosts(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        from: &EndpointBinding,
        asker: &EndpointId,
    ) -> Result<CommunityResponse> {
        let diag = &self.community_diag;
        if !bound_media(from, asker)
            || self.sim.community_counting
            || !self.db.subscription_active(community)?
            || !self.owns_file(community, blob)?
        {
            diag.hosting(C::WhoHostsRefused, 1);
            return Ok(CommunityResponse::WhoHosts { hosts: Vec::new() });
        }
        let now = now_ms();
        let day = now.div_euclid(DAY_MS);
        let announcers = self.db.checked_announcers(community, blob, now)?;
        let (mut hosts, held_back) =
            day_draw(&self.signer.identity(), blob, asker, day, announcers);
        let want = hosts.len();
        let n = self.hosting.take_names(asker, day, want);
        hosts.truncate(n);
        diag.hosting(C::WhoHostsServed, 1);
        diag.hosting(C::NamesGiven, n as u64);
        diag.hosting(C::NamesHeldBack, (held_back + want - n) as u64);
        Ok(CommunityResponse::WhoHosts { hosts })
    }

    /// `blob` of `community` came to be held here for the community: queues
    /// a notification to the node of each other author of a post using it,
    /// due after a random wait.
    pub(crate) fn queue_hosting(&self, community: &CommunityId, blob: &BlobHash) -> Result<()> {
        if self.sim.community_counting || !self.sim.community_hosting_notes {
            return Ok(());
        }
        let own = self.signer.identity();
        let mut authors = self.db.blob_authors(community, blob)?;
        authors.retain(|a| *a != own);
        if authors.is_empty() {
            return Ok(());
        }
        let now = now_ms();
        let wait =
            crate::sync::random_fraction() * self.sim.community_hosting_delay.as_millis() as f64;
        let (queued, dropped) =
            self.db
                .queue_hosting(community, blob, &authors, now, now + wait as i64)?;
        self.community_diag.hosting(C::Queued, queued as u64);
        self.community_diag.hosting(C::QueueFull, dropped as u64);
        Ok(())
    }

    /// The media endpoints of `author`'s node, as the newest profile of
    /// theirs held names them.
    pub(crate) fn author_endpoints(&self, author: &PublicKey) -> Result<Vec<EndpointId>> {
        let Some((obj, _)) = self.db.newest_author_profile(author)? else {
            return Ok(Vec::new());
        };
        let Ok(Payload::Person(person)) = obj.verify() else {
            return Ok(Vec::new());
        };
        Ok(person.media_endpoints().map(|b| b.endpoint).collect())
    }

    /// One question to `to`'s media endpoint from this node's, with its
    /// binding.
    async fn ask_from_media(
        &self,
        to: EndpointId,
        req: &CommunityRequest,
    ) -> Result<CommunityResponse> {
        self.ask_from_media_as(ConnKind::Hosting, to, req).await
    }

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

    /// One round of part E for `community`, as a subscriber: the
    /// notifications due, then `who_hosts` due. Neither while copies are
    /// counted, nor with notifications off.
    pub(crate) async fn hosting_round(&self, community: &CommunityId) -> Result<()> {
        if self.sim.community_counting || !self.sim.community_hosting_notes {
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
        if self.db.catching_up(community)? {
            return Ok(());
        }
        for o in self.db.hosting_due(community, now, SENDS_A_ROUND)? {
            // Still held for the community, subscribed and not paused.
            if self
                .db
                .holds_for_community(community, &[o.blob])?
                .is_empty()
            {
                self.db.hosting_done(community, &o.blob, &o.author)?;
                diag.hosting(C::NotHeld, 1);
                continue;
            }
            let Some(to) = self.author_endpoints(&o.author)?.into_iter().next() else {
                if now - o.queued_ms >= PROFILE_WAIT_MS {
                    self.db.hosting_done(community, &o.blob, &o.author)?;
                    diag.hosting(C::NoProfile, 1);
                } else {
                    self.db.hosting_later(
                        community,
                        &o.blob,
                        &o.author,
                        now + RETRY_AFTER_MS,
                        o.tries,
                    )?;
                    diag.hosting(C::ProfileWaits, 1);
                }
                continue;
            };
            // Its wait for a busy answer first; it stays due.
            if self.busy.waiting(&to, now) {
                continue;
            }
            diag.hosting(C::Sent, 1);
            let req = CommunityRequest::Hosting {
                community: *community,
                blob: o.blob,
                from: binding.clone(),
            };
            self.store
                .traffic
                .hosting(serde_json::to_vec(&req).map_or(0, |v| v.len()));
            match self.ask_from_media(to, &req).await {
                Ok(CommunityResponse::Hosting { kept }) => {
                    self.note_not_busy(&to);
                    self.db.hosting_done(community, &o.blob, &o.author)?;
                    diag.hosting(C::Answered, 1);
                    diag.hosting(C::Kept, u64::from(kept));
                }
                answer => {
                    if let Err(e) = &answer {
                        debug!(to = %to.fmt_short(), "a hosting notification: {e:#}");
                    }
                    if o.tries >= MAX_RETRIES {
                        self.db.hosting_done(community, &o.blob, &o.author)?;
                        diag.hosting(C::OutOfTries, 1);
                    } else {
                        self.db.hosting_later(
                            community,
                            &o.blob,
                            &o.author,
                            now + RETRY_AFTER_MS,
                            o.tries + 1,
                        )?;
                        diag.hosting(C::Retried, 1);
                    }
                }
            }
        }
        for (blob, to) in self.db.who_hosts_due(community, WHO_HOSTS_A_ROUND)? {
            if self.busy.waiting(&to, now) {
                continue;
            }
            self.db.who_hosts_asked(community, &blob, &to, now)?;
            // Fetched meanwhile: nothing to ask.
            if !self.db.holds_for_community(community, &[blob])?.is_empty() {
                continue;
            }
            diag.hosting(C::WhoHostsAsked, 1);
            let req = CommunityRequest::WhoHosts {
                community: *community,
                blob,
                from: binding.clone(),
            };
            match self.ask_from_media(to, &req).await {
                Ok(CommunityResponse::WhoHosts { mut hosts }) => {
                    self.note_not_busy(&to);
                    hosts.retain(|h| *h != binding.endpoint);
                    hosts.truncate(MAX_NAMED);
                    diag.hosting(C::WhoHostsAnswered, 1);
                    diag.hosting(C::NamesReceived, hosts.len() as u64);
                    self.db.take_named(community, &blob, &hosts, now)?;
                    // Fresh word: the named hosts' waits for the file end,
                    // and the file, if it failed, is back in its place
                    // (part F).
                    if !hosts.is_empty() {
                        // A new source: the file's wait for a busy one ends
                        // (ADR 0047, amended 2026-12-13, item 8).
                        self.new_source(community, &blob, now)?;
                        let ended = self.db.end_unheld(community, &blob, &hosts, now)?;
                        diag.failures(F::EndedNamed, ended as u64);
                        if self.db.lift_failed(community, &blob)?.is_some() {
                            diag.failures(F::LiftedNamed, 1);
                        }
                    }
                    self.record(|| {
                        Ok(CommunityDecision::Named {
                            community: *community,
                            blob,
                            author: to,
                            hosts: hosts.clone(),
                            at_ms: now,
                        })
                    });
                }
                answer => {
                    if let Err(e) = &answer {
                        debug!(to = %to.fmt_short(), "who_hosts: {e:#}");
                    }
                    diag.hosting(C::WhoHostsFailed, 1);
                }
            }
        }
        self.db.prune_named(now)?;
        Ok(())
    }

    /// As an author, once a round: drops expired announcements, then
    /// checks a piece of announced copies not yet checked, within the
    /// hour's allowance, the oldest first. A copy that passes may be named;
    /// one that fails is dropped; one out of reach or busy is checked again
    /// an hour later. Nothing while copies are counted.
    pub(crate) async fn check_announcers(&self) -> Result<()> {
        if self.sim.community_counting {
            return Ok(());
        }
        let diag = &self.community_diag;
        let now = now_ms();
        let (expired, unchecked) = self.db.expire_announcers(now)?;
        diag.hosting(C::Expired, expired as u64);
        diag.hosting(C::ExpiredUnchecked, unchecked as u64);
        let n = self.hosting.checks_left(now).min(CHECKS_A_ROUND);
        if n == 0 {
            return Ok(());
        }
        for a in self.db.announcers_to_check(now, n)? {
            self.hosting.checked(now);
            let checked = self
                .store
                .check_hosting(&a.blob, Source::from(a.endpoint))
                .await;
            let passed = match &checked {
                Ok(()) => {
                    self.db.announcer_checked(&a, now_ms())?;
                    diag.hosting(C::ChecksPassed, 1);
                    Some(true)
                }
                Err(e) => match crate::store::piece_failure(e) {
                    PieceFailure::BadData | PieceFailure::NotHeld => {
                        self.db.drop_announcer(&a)?;
                        diag.hosting(C::ChecksFailed, 1);
                        Some(false)
                    }
                    PieceFailure::Busy | PieceFailure::Unreachable => {
                        self.db.announcer_tried(&a, now_ms())?;
                        diag.hosting(C::ChecksDeferred, 1);
                        None
                    }
                },
            };
            self.record(|| {
                Ok(CommunityDecision::AnnouncerChecked {
                    community: a.community,
                    blob: a.blob,
                    announcer: a.endpoint,
                    passed,
                    at_ms: now_ms(),
                })
            });
        }
        Ok(())
    }

    /// After a fetch of `blob` that failed: each author's node that
    /// answered busy, asked as a peer or as its author's, is asked
    /// `who_hosts` once its wait ends, at most daily a file.
    pub(crate) fn note_busy_authors(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        seen: &Observed,
    ) -> Result<()> {
        if self.sim.community_counting || !self.sim.community_hosting_notes {
            return Ok(());
        }
        let busy: Vec<EndpointId> = seen
            .per_source
            .iter()
            .filter(|(_, o)| *o == Outcome::Busy)
            .map(|(n, _)| *n)
            .collect();
        if busy.is_empty() {
            return Ok(());
        }
        let now = now_ms();
        let own = self.signer.identity();
        for author in self.db.blob_authors(community, blob)? {
            if author == own {
                continue;
            }
            for e in self.author_endpoints(&author)? {
                if busy.contains(&e) && self.db.note_who_hosts_due(community, blob, &e, now)? {
                    self.community_diag.hosting(C::WhoHostsDue, 1);
                }
            }
        }
        Ok(())
    }

    /// The hosts an author's node named for `blob` in the last day that
    /// may be a source of it at `now`: not this node's, not one of `peers`,
    /// none whose latest word on the file is against it, none waited for as
    /// busy. None while copies are counted.
    pub(crate) fn named_sources(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peers: &[EndpointId],
        now: i64,
    ) -> Result<Vec<EndpointId>> {
        if self.sim.community_counting {
            return Ok(Vec::new());
        }
        let own = self
            .endpoints
            .as_ref()
            .and_then(|e| e.media.as_ref())
            .map(|m| m.endpoint.id());
        let unheld = self.db.unheld_peers(community, blob, now)?;
        let mut named = self.db.named_hosts(community, blob, now)?;
        named.retain(|e| {
            Some(*e) != own
                && !peers.contains(e)
                && !unheld.contains(e)
                && !self.busy.waiting(e, now)
        });
        Ok(named)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(n: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
    }

    /// An asker gets at most 8 names a day; the day after, again; past the
    /// day's askers, a new one gets none.
    #[test]
    fn names_a_day_are_limited_by_asker() {
        let s = HostingState::default();
        let kim = endpoint(1);
        assert_eq!(s.take_names(&kim, 10, 3), 3);
        assert_eq!(s.take_names(&kim, 10, 3), 3);
        assert_eq!(s.take_names(&kim, 10, 3), 2);
        assert_eq!(s.take_names(&kim, 10, 3), 0);
        assert_eq!(s.take_names(&kim, 11, 3), 3);
        for i in 0..MAX_ASKERS_A_DAY {
            let mut b = [0u8; 32];
            b[..8].copy_from_slice(&(i as u64).to_le_bytes());
            s.take_names(&iroh::SecretKey::from_bytes(&b).public(), 12, 1);
        }
        assert_eq!(s.take_names(&kim, 12, 3), 0);
    }

    /// Each answer names at most 3, never the asker, the same all day to
    /// one asker; however many ask, at most 16 of a file's announcers are
    /// named in a day; another day draws again.
    #[test]
    fn a_files_names_come_from_its_set_for_the_day() {
        let own = endpoint(200);
        let blob = BlobHash::from_bytes([9; 32]);
        let announcers: Vec<EndpointId> = (0..40).map(endpoint).collect();
        let mut named = std::collections::HashSet::new();
        for a in 100..180 {
            let asker = endpoint(a);
            let (hosts, left_out) = day_draw(&own, &blob, &asker, 5, announcers.clone());
            assert_eq!(
                (hosts.len(), left_out),
                (MAX_NAMED, 40 - NAMED_A_FILE_A_DAY)
            );
            assert_eq!(
                day_draw(&own, &blob, &asker, 5, announcers.clone()).0,
                hosts
            );
            named.extend(hosts);
        }
        assert_eq!(named.len(), NAMED_A_FILE_A_DAY);
        let inside = endpoint(2);
        let (hosts, _) = day_draw(&own, &blob, &inside, 5, (0..3).map(endpoint).collect());
        assert_eq!(hosts.len(), 2);
        assert!(!hosts.contains(&inside));
        let other_day: std::collections::HashSet<_> = (100..180)
            .flat_map(|a| day_draw(&own, &blob, &endpoint(a), 6, announcers.clone()).0)
            .collect();
        assert_ne!(other_day, named);
    }

    /// At most 60 checks in any hour.
    #[test]
    fn checks_keep_to_the_hours_allowance() {
        let s = HostingState::default();
        let hour = 60 * 60 * 1000;
        for i in 0..CHECKS_AN_HOUR as i64 {
            assert!(s.checks_left(i) > 0);
            s.checked(i);
        }
        assert_eq!(s.checks_left(100), 0);
        assert_eq!(s.checks_left(hour), 1);
        assert_eq!(s.checks_left(2 * hour), CHECKS_AN_HOUR);
    }
}
