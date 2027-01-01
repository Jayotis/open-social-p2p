//! Authors' profiles passed on within communities, and authors' nodes as
//! the last sources of their files (ADR 0047 item 5, as built in stage 4
//! part D).
//!
//! A post's signature names Alice, and her signed profile names her node's
//! media endpoint. Kim's node gets the profile from its peers: after a
//! round's pulls of a community it asks one of its reachable peers about
//! the authors of posts it holds there whose profile it lacks, at most
//! `MAX_PROFILES` at once, each again an hour after the last ask, then
//! twice as long each time, up to a day (`db::community_authors`). A peer
//! answers with the newest profile it holds of each one who has a post in
//! the community there; Alice's node answers with her own. The question
//! comes from Kim's community media endpoint, with that endpoint's binding
//! (ADR 0024): posting in a community lets an author's profile go to the
//! community's participating nodes, and to nobody else (the maintainer,
//! 2026-12-10). `discoverable` still governs only directories and lists.
//!
//! Kim's node checks each profile as a follower checks an author who moved
//! (ADRs 0009, 0010): asked for, of an author of a post it holds there,
//! signed by them with a key they haven't revoked, not dated ahead of its
//! clock, and newer than any it holds. A fetch offers the authors' media
//! endpoints after its peers (`SourceTier::Author`), under the same words
//! against a source any peer is under. If an author's node can't be
//! reached there, the peers are asked for a newer profile, once due.
//!
//! The peer it asks is the one that handed over what the first of those due
//! wrote, if there's one (`ProfileLeads`): that one asked the node it had it
//! from in its turn, back to the author's own, so as a rule it has the
//! profile. One picked at random seldom does while a profile is new, and
//! after an ask in vain the next is an hour away.

use std::collections::HashMap;

use anyhow::{Result, bail, ensure};
use iroh::{EndpointAddr, EndpointId, PublicKey};
use osp_proto::{
    BlobHash, CommunityBody, CommunityRecord, EndpointBinding, EndpointKind, Payload, SignedObject,
    community::{
        COMMUNITY_ALPN, CommunityId, CommunityRequest, CommunityResponse, MAX_GET_PAGE_BYTES,
        MAX_PROFILES,
    },
    rpc::{BlockTarget, ShowsProfile},
};
use tracing::debug;

use crate::{
    community_diag::{ConnKind, FailureCount, ProfileTaken},
    db::now_ms,
    node::Core,
    store::{Observed, Outcome},
};

/// Largest profile a node keeps for being passed on (provisional). One with
/// all its links, nodes and endpoints takes a few thousand bytes. An object
/// may be 128 KB, filled with what nobody reads, and identities are free.
const MAX_PASSED_BYTES: usize = 16 * 1024;

/// People whose hand-over is remembered at once, in all communities. Past
/// it somebody is asked about at random, as without one.
const MAX_LEADS: usize = 4_096;

/// Which peer handed over what somebody wrote that lets their profile go,
/// for those whose profile this node lacks. Kept until they're asked about,
/// and in memory: after a restart a peer is picked at random.
#[derive(Default)]
pub(crate) struct ProfileLeads(std::sync::Mutex<HashMap<(CommunityId, PublicKey), EndpointId>>);

impl ProfileLeads {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(CommunityId, PublicKey), EndpointId>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Of `who`, those somebody handed over in `community`, and who did.
    fn of(&self, community: &CommunityId, who: &[PublicKey]) -> HashMap<PublicKey, EndpointId> {
        let leads = self.lock();
        who.iter()
            .filter_map(|a| Some((*a, *leads.get(&(*community, *a))?)))
            .collect()
    }

    fn forget(&self, community: &CommunityId, who: &[PublicKey]) {
        let mut leads = self.lock();
        for a in who {
            leads.remove(&(*community, *a));
        }
    }
}

/// Whether what `record` says lets its author's profile go: a post, or a
/// reply that says yes.
fn lets_a_profile_go(record: &CommunityRecord) -> bool {
    match &record.body {
        CommunityBody::Placement(_) => true,
        CommunityBody::Reply(reply) => reply.profile,
        #[cfg(feature = "community-fixtures")]
        CommunityBody::FixtureNote(_) => true,
        _ => false,
    }
}

/// Which of `ready` to ask about `who`, who are in the order they matter:
/// the one that handed over the first of them, or the first of `ready` if
/// that isn't known or can't be reached. Not the one that handed over most:
/// identities are free, and a node that brings new ones every round would
/// be asked every time, and nobody ever about an author.
fn whom_to_ask(
    ready: &[EndpointId],
    who: &[PublicKey],
    leads: &HashMap<PublicKey, EndpointId>,
) -> Option<EndpointId> {
    who.first()
        .and_then(|first| leads.get(first))
        .filter(|lead| ready.contains(lead))
        .or(ready.first())
        .copied()
}

impl Core {
    /// `from` handed over `record`, which is stored: if it lets its
    /// author's profile go and this node has none of them, `from` is whom
    /// to ask about them.
    pub(crate) fn note_profile_lead(
        &self,
        community: &CommunityId,
        record: &CommunityRecord,
        from: EndpointId,
    ) -> Result<()> {
        if !lets_a_profile_go(record)
            || record.actor == self.signer.identity()
            || self.db.newest_author_profile(&record.actor)?.is_some()
        {
            return Ok(());
        }
        let key = (*community, record.actor);
        {
            let mut leads = self.profile_leads.lock();
            if leads.len() >= MAX_LEADS && !leads.contains_key(&key) {
                return Ok(());
            }
            leads.insert(key, from);
        }
        // An ask in vain was of somebody else, or before this came.
        self.db.author_due_again(&record.actor)
    }

    /// The answer to `profiles` from `asker`: the newest profile held of
    /// each of `authors` with a post in `community` here, this node's owner
    /// included, up to `MAX_GET_PAGE_BYTES`. None unless `from` binds
    /// `asker` as a node's community media endpoint, and none for a
    /// community this node doesn't carry.
    pub(crate) fn answer_profiles(
        &self,
        community: &CommunityId,
        authors: &[PublicKey],
        from: &EndpointBinding,
        asker: &EndpointId,
    ) -> Result<CommunityResponse> {
        ensure!(
            authors.len() <= MAX_PROFILES,
            "ask about at most {MAX_PROFILES} authors at once"
        );
        let bound =
            from.kind == EndpointKind::Media && from.endpoint == *asker && from.verify().is_ok();
        if !bound {
            self.community_diag.profiles_served(None);
            return Ok(CommunityResponse::Profiles {
                profiles: Vec::new(),
            });
        }
        let mut profiles = Vec::new();
        if self.db.subscription_active(community)? {
            let own = self.signer.identity();
            let mut bytes = 0;
            let mut seen = Vec::new();
            for author in authors {
                if seen.contains(author) || !self.db.profile_may_go(community, author)? {
                    continue;
                }
                // The owner's own goes by what they say now, whatever a
                // reply of theirs still says: after they turned it off, or
                // left and came back and haven't been asked again.
                if *author == own
                    && !matches!(
                        self.db.shows_profile(community, &own)?,
                        ShowsProfile::Yes | ShowsProfile::Posted
                    )
                {
                    continue;
                }
                seen.push(*author);
                let obj = if *author == own {
                    Some(self.profile())
                } else {
                    self.db.newest_author_profile(author)?.map(|(obj, _)| obj)
                };
                let Some(obj) = obj else {
                    continue;
                };
                let size = serde_json::to_vec(&obj)?.len();
                if !profiles.is_empty() && bytes + size > MAX_GET_PAGE_BYTES {
                    break;
                }
                bytes += size;
                profiles.push(obj);
            }
        }
        self.community_diag.profiles_served(Some(profiles.len()));
        Ok(CommunityResponse::Profiles { profiles })
    }

    /// After a round's pulls of `community`: asks one of its reachable
    /// peers not waited for as busy about the authors due, from this node's
    /// community media endpoint, and keeps the profiles that check out. The
    /// peer is the one that handed over what the first of them wrote, or one
    /// at random. Nothing without a media endpoint.
    pub(crate) async fn ask_profiles(&self, community: &CommunityId) -> Result<()> {
        let Some(media) = self.endpoints.as_ref().and_then(|e| e.media.as_ref()) else {
            return Ok(());
        };
        // Paused or ended since the round listed it: nobody is asked, and
        // no author is noted as asked about (ADR 0047 §4.1).
        if !self.db.subscription_active(community)? {
            return Ok(());
        }
        let now = now_ms();
        let own = self.signer.identity();
        let mut authors = self.db.authors_to_ask(community, &own, now, MAX_PROFILES)?;
        // Authors first, whose nodes files are fetched from; then people who
        // replied and said yes (ADR 0047, amended 2027-01-01).
        for who in self
            .db
            .repliers_to_ask(community, &own, now, MAX_PROFILES - authors.len())?
        {
            if !authors.contains(&who) {
                authors.push(who);
            }
        }
        if authors.is_empty() {
            return Ok(());
        }
        let mut ready = self.db.reachable_ready(community, now)?;
        ready.retain(|p| !self.busy.waiting(p, now));
        let ready = crate::community::shuffled(ready);
        let leads = self.profile_leads.of(community, &authors);
        let Some(peer) = whom_to_ask(&ready, &authors, &leads) else {
            return Ok(());
        };
        // Those another ready peer handed over are asked about there, in a
        // later round.
        authors.retain(|a| {
            leads
                .get(a)
                .is_none_or(|lead| *lead == peer || !ready.contains(lead))
        });
        self.db.note_authors_asked(&authors, now)?;
        self.profile_leads.forget(community, &authors);
        let diag = &self.community_diag;
        diag.profiles_asked(authors.len());
        let req = CommunityRequest::Profiles {
            community: *community,
            authors: authors.clone(),
            from: media.binding.clone(),
        };
        let answer = async {
            let conn = self
                .measured_connect(
                    ConnKind::Profile,
                    media
                        .endpoint
                        .connect(EndpointAddr::new(peer), COMMUNITY_ALPN),
                )
                .await?;
            // Paused or ended while the connection was made.
            if !self.db.subscription_active(community)? {
                conn.close(0u32.into(), b"done");
                bail!(crate::community::STOPPED);
            }
            let answer = crate::community::ask(&conn, &req).await;
            conn.close(0u32.into(), b"done");
            answer
        }
        .await;
        let profiles = match answer {
            Ok(CommunityResponse::Profiles { profiles }) => profiles,
            Ok(_) => {
                diag.profiles_answered(None);
                bail!("it answered `profiles` with something else");
            }
            Err(e) => {
                diag.profiles_answered(None);
                return Err(e);
            }
        };
        diag.profiles_answered(Some(profiles.len()));
        for obj in profiles.iter().take(MAX_PROFILES) {
            let taken = match self.check_author_profile(community, &authors, obj) {
                Ok(true) => ProfileTaken::Taken,
                Ok(false) => ProfileTaken::NotNewer,
                Err(e) => {
                    debug!(
                        "an author's profile from {} refused: {e:#}",
                        peer.fmt_short()
                    );
                    ProfileTaken::Refused
                }
            };
            diag.profile_taken(taken);
        }
        Ok(())
    }

    /// Checks `obj`, a profile a peer gave for one of `asked` in
    /// `community`, as a follower checks an author who moved (ADRs 0009,
    /// 0010), and keeps it if it's newer than any held: true if kept.
    fn check_author_profile(
        &self,
        community: &CommunityId,
        asked: &[PublicKey],
        obj: &SignedObject,
    ) -> Result<bool> {
        // Who it claims to be, checked by `verify_received` below.
        let actor = obj.signer();
        ensure!(asked.contains(&actor), "not asked for");
        let bytes = serde_json::to_vec(obj)?.len();
        ensure!(
            bytes <= MAX_PASSED_BYTES,
            "it's {bytes} bytes, and {MAX_PASSED_BYTES} at most are kept"
        );
        ensure!(
            self.db.profile_may_go(community, &actor)?,
            "neither an author of a post here nor somebody who said yes in a reply"
        );
        let Payload::Person(person) = self.verify_received(obj)? else {
            bail!("not a profile");
        };
        ensure!(person.actor == actor, "signed by someone else");
        ensure!(
            !self.db.signed_by_revoked_key(obj)?,
            "signed by a key they revoked"
        );
        let published = crate::social::profile_date(&person)?;
        ensure!(
            !self.db.is_blocked(&BlockTarget::Account { actor })?,
            "the owner blocked them"
        );
        if let Some((_, held)) = self.db.newest_author_profile(&actor)?
            && published <= held
        {
            return Ok(false);
        }
        self.db
            .take_author_profile(&actor, obj, published, now_ms())?;
        self.author_back(&actor, published)?;
        Ok(true)
    }

    /// A post or profile of `actor`'s published at `back_ms` came: she's
    /// back. What this node noted against her node's media endpoints before
    /// then, as her newest profile held names them, goes for every file:
    /// their waits end (ADR 0047, part F).
    pub(crate) fn author_back(&self, actor: &PublicKey, back_ms: i64) -> Result<()> {
        let Some((obj, _)) = self.db.newest_author_profile(actor)? else {
            return Ok(());
        };
        // Checked as it came.
        let Ok(Payload::Person(person)) = obj.stored_payload() else {
            return Ok(());
        };
        let endpoints: Vec<EndpointId> = person.media_endpoints().map(|b| b.endpoint).collect();
        if endpoints.is_empty() {
            return Ok(());
        }
        let ended = self.db.end_unheld_of(&endpoints, back_ms, now_ms())?;
        self.community_diag
            .failures(FailureCount::EndedAuthorBack, ended as u64);
        Ok(())
    }

    /// The media endpoints of the nodes of the authors of `community`'s
    /// posts that use `blob`, as their newest profiles held name them, that
    /// may be a source of it at `now`, each with its author: not this
    /// node's, not one of `peers`, none whose latest word on the file is
    /// against it (as for any peer, ADR 0047 §4.4, amended 2026-12-07),
    /// none waited for as busy.
    pub(crate) fn author_sources(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peers: &[EndpointId],
        now: i64,
    ) -> Result<Vec<(EndpointId, PublicKey)>> {
        let authors = self.db.blob_authors(community, blob)?;
        if authors.is_empty() {
            return Ok(Vec::new());
        }
        let own = self
            .endpoints
            .as_ref()
            .and_then(|e| e.media.as_ref())
            .map(|m| m.endpoint.id());
        let unheld = self.db.unheld_peers(community, blob, now)?;
        let mut sources: Vec<(EndpointId, PublicKey)> = Vec::new();
        for actor in authors {
            let Some((obj, _)) = self.db.newest_author_profile(&actor)? else {
                continue;
            };
            let Ok(Payload::Person(person)) = obj.verify() else {
                continue;
            };
            for e in person.media_endpoints().map(|b| b.endpoint) {
                if Some(e) == own
                    || peers.contains(&e)
                    || unheld.contains(&e)
                    || self.busy.waiting(&e, now)
                    || sources.iter().any(|(s, _)| *s == e)
                {
                    continue;
                }
                sources.push((e, actor));
            }
        }
        Ok(sources)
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

    /// The media endpoints of the nodes of the authors of `community`'s
    /// posts that use `blob`, as their newest profiles held name them,
    /// whatever is known of them: the file's fallback. A fetch offers them
    /// after every other source, and recovery counts none of them a known
    /// holder, whether it announced, claimed or had its copy confirmed
    /// (ADR 0047, amended 2026-12-13, second, part 2).
    pub(crate) fn blob_author_endpoints(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<Vec<EndpointId>> {
        let mut out = Vec::new();
        for author in self.db.blob_authors(community, blob)? {
            for e in self.author_endpoints(&author)? {
                if !out.contains(&e) {
                    out.push(e);
                }
            }
        }
        Ok(out)
    }

    /// What a fetch showed of the authors' nodes it offered, `authors`: one
    /// that couldn't be reached, or whose attempt failed otherwise (a
    /// connection kept from before that no longer answers, say), makes its
    /// author's profile stale, so the peers are asked for a newer one; one
    /// that answered isn't.
    pub(crate) fn note_author_sources(
        &self,
        authors: &[(EndpointId, PublicKey)],
        seen: &Observed,
    ) -> Result<()> {
        let now = now_ms();
        for (e, actor) in authors {
            match seen
                .per_source
                .iter()
                .find(|(n, _)| n == e)
                .map(|(_, o)| *o)
            {
                Some(Outcome::Unreachable | Outcome::Failed) => {
                    if self.db.mark_author_stale(actor, now)? {
                        self.community_diag.author_stale();
                    }
                }
                Some(
                    Outcome::Completed
                    | Outcome::NotHosting
                    | Outcome::BadData
                    | Outcome::Busy
                    | Outcome::Stopped
                    | Outcome::NoRoom,
                ) => self.db.author_reached(actor)?,
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use osp_proto::SecretKey;

    use super::*;

    /// The peer that handed over what the first of them wrote is asked, one
    /// that isn't ready never, and without any the first of those picked at
    /// random. One that brings a crowd every round isn't asked before.
    #[test]
    fn whoever_handed_over_what_the_first_wrote_is_asked() {
        let key = |n: u8| SecretKey::from_bytes(&[n; 32]).public();
        let [a, b, c, away] = [1, 2, 3, 4].map(key);
        let gave = |of: &[(u8, PublicKey)]| of.iter().map(|(n, p)| (key(*n), *p)).collect();
        let who = [10, 11, 12].map(key);
        let ready = [a, b, c];
        let asked = |of: &[(u8, PublicKey)]| whom_to_ask(&ready, &who, &gave(of));
        assert_eq!(asked(&[]), Some(a));
        assert_eq!(asked(&[(10, b), (11, c), (12, c)]), Some(b));
        assert_eq!(asked(&[(11, c), (12, c)]), Some(a));
        assert_eq!(asked(&[(10, away), (11, c)]), Some(a));
        assert_eq!(whom_to_ask(&ready, &[], &gave(&[(10, b)])), Some(a));
        assert_eq!(whom_to_ask(&[], &who, &gave(&[(10, a)])), None);
    }
}
