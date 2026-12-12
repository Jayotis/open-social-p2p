//! A community file's own wait (ADR 0047, amended 2026-12-11), above each
//! source's (part F, `db::community_copies`):
//!
//! - One fetch, a cycle, asks at most `community_cycle_sources` sources,
//!   however large the community.
//! - After a fetch that no source sent anything for and none was busy, the
//!   file waits before any source is asked again, a source not yet asked
//!   with the rest: `community_file_wait`, doubled after each such fetch,
//!   up to `community_file_wait_cap`. Busy isn't a no: a fetch with a
//!   source busy makes the file wait no longer.
//! - Credible evidence that the file exists ends its wait early, once for
//!   each source it came from: checked bytes of it this node received. A
//!   busy answer, a claim or a hosting notification not checked, holders
//!   the author's node names and the post itself don't count: they cost
//!   nothing to fake. In ordinary distribution no piece check of a claim
//!   runs, and a waiting file isn't fetched, so for now evidence comes only
//!   from a fetch before the wait, and serves the short waits.
//! - Short waits: while a new post's file is known to exist, a peer's "not
//!   held" makes it wait `community_short_wait` instead of the 2 hours,
//!   `community_short_waits` times at most for the file. A peer that
//!   hasn't fetched the file yet is asked again soon.
//!
//! The numbers are starting values the small worlds choose.

use std::time::Duration;

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};

use crate::{
    community_diag::FailureCount,
    db::now_ms,
    node::Core,
    store::{Observed, Outcome},
};

/// How many sources one fetch of a community file asks at most.
pub(crate) const CYCLE_SOURCES: usize = 8;
/// A file's first wait after a fetch that brought nothing, doubled after
/// each such fetch, and the longest.
pub(crate) const FILE_WAIT: Duration = Duration::from_secs(15 * 60);
pub(crate) const FILE_WAIT_CAP: Duration = Duration::from_secs(8 * 60 * 60);
/// A source's short wait after "not held" for a new post's file known to
/// exist, and how many it gets for one file.
pub(crate) const SHORT_WAIT: Duration = Duration::from_secs(15 * 60);
pub(crate) const SHORT_WAITS: u32 = 3;

/// Whether a fetch was a cycle that brought nothing: some source was
/// asked, none sent a checked byte, and none was busy.
pub(crate) fn brought_nothing(seen: &Observed) -> bool {
    let asked = seen.per_source.iter().any(|(_, o)| *o != Outcome::NotTried);
    let busy = seen.per_source.iter().any(|(_, o)| *o == Outcome::Busy);
    let sent = seen.sent.iter().any(|(_, bytes)| *bytes > 0);
    asked && !busy && !sent
}

impl Core {
    /// What `seen`, a failed fetch of `blob` for `community`, says of the
    /// file: each source that sent checked bytes is credible evidence it
    /// exists; one that brought nothing makes the file wait.
    pub(crate) fn note_file_wait(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        seen: &Observed,
    ) -> Result<()> {
        let now = now_ms();
        let diag = &self.community_diag;
        for (peer, bytes) in &seen.sent {
            if *bytes == 0 {
                continue;
            }
            let (new, ended) = self.db.note_file_evidence(community, blob, peer, now)?;
            diag.failures(FailureCount::Evidence, u64::from(new));
            diag.failures(FailureCount::FileWaitsEnded, u64::from(ended));
        }
        if brought_nothing(seen) {
            let ms = |d: Duration| i64::try_from(d.as_millis()).unwrap_or(i64::MAX);
            self.db.note_empty_fetch(
                community,
                blob,
                now,
                ms(self.sim.community_file_wait),
                ms(self.sim.community_file_wait_cap),
            )?;
            diag.failures(FailureCount::FileWaitsBegun, 1);
        }
        Ok(())
    }

    /// `peer` said at `now` that it doesn't hold `blob` of `community`:
    /// true if it gets a short wait, as the file is a new post's and known
    /// to exist, and it has short waits left for it.
    pub(crate) fn short_wait(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        let new_since = now - self.sim.community_new_for.as_millis() as i64;
        if !self.db.file_evidence(community, blob)?
            || !self.db.file_is_new(community, blob, new_since)?
        {
            return Ok(false);
        }
        let short_ms = i64::try_from(self.sim.community_short_wait.as_millis()).unwrap_or(i64::MAX);
        let began = self
            .db
            .note_short_wait(
                community,
                blob,
                peer,
                now,
                short_ms,
                self.sim.community_short_waits,
            )?
            .is_some();
        if began {
            self.community_diag.failures(FailureCount::ShortWaits, 1);
        }
        Ok(began)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(per_source: &[(u8, Outcome)], sent: &[(u8, u64)]) -> Observed {
        let peer = |n: u8| iroh::SecretKey::from_bytes(&[n; 32]).public();
        Observed {
            result: Err(anyhow::anyhow!("it didn't come")),
            failure: None,
            attempts: crate::store::AttemptCounts::default(),
            per_source: per_source.iter().map(|(n, o)| (peer(*n), *o)).collect(),
            partial: Vec::new(),
            sent: sent.iter().map(|(n, b)| (peer(*n), *b)).collect(),
        }
    }

    /// A fetch brought nothing when some source was asked and none sent a
    /// byte or was busy: busy isn't a no, and a source that sent part of
    /// the file before it stopped brought something.
    #[test]
    fn a_fetch_brought_nothing_only_when_nobody_sent_or_was_busy() {
        use Outcome::*;
        assert!(brought_nothing(&seen(
            &[(1, NotHosting), (2, Unreachable)],
            &[]
        )));
        assert!(brought_nothing(&seen(&[(1, Failed)], &[(1, 0)])));
        assert!(!brought_nothing(&seen(&[(1, NotHosting), (2, Busy)], &[])));
        assert!(!brought_nothing(&seen(&[(1, Failed)], &[(1, 16 << 10)])));
        assert!(!brought_nothing(&seen(&[(1, NotTried)], &[])));
        assert!(!brought_nothing(&seen(&[], &[])));
    }
}
