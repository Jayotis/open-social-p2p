//! The files a node tried and failed to fetch for a community (ADR 0047,
//! part F). In ordinary distribution they wait behind the wanted files it
//! hasn't failed on, so files nobody can send, a troll's say, don't take
//! the places the rest need (`db::community_distribution`). Fresh word that
//! someone holds one (a peer's claim, a name from the author's node) puts
//! it back in its place, and one that comes is forgotten. A row goes a
//! week after its last failure, as long as a post's files count as new.

use anyhow::Result;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::{OptionalExtension, params};

use super::{Db, carriers::DAY_MS};

/// How long a failed file is remembered after its last failure.
pub(crate) const FAILED_KEPT_MS: i64 = 7 * DAY_MS;

/// What the node noted of a file it failed to fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Failed {
    /// Its first failure and its latest.
    pub first_ms: i64,
    pub last_ms: i64,
    /// How many fetches of it failed.
    pub fails: u32,
}

pub(super) fn failed(first_ms: i64, last_ms: i64, fails: i64) -> Failed {
    Failed {
        first_ms,
        last_ms,
        fails: u32::try_from(fails).unwrap_or(u32::MAX),
    }
}

impl Db {
    /// A fetch of `blob` for `community` failed at `now`. Returns how many
    /// have failed, this one with them.
    pub(crate) fn note_fetch_failed(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<u32> {
        let fails: i64 = self.conn().query_row(
            "INSERT INTO community_failed (community, blob, first_ms, last_ms, fails)
             VALUES (?1, ?2, ?3, ?3, 1)
             ON CONFLICT (community, blob)
             DO UPDATE SET last_ms = excluded.last_ms, fails = fails + 1
             RETURNING fails",
            params![community.to_string(), blob.to_string(), now],
            |r| r.get(0),
        )?;
        Ok(u32::try_from(fails).unwrap_or(u32::MAX))
    }

    /// What the node noted of `blob`'s failed fetches for `community`, if
    /// any failed since it last came or was lifted.
    #[cfg(test)]
    pub(crate) fn failed_file(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<Option<Failed>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT first_ms, last_ms, fails FROM community_failed
                 WHERE community = ?1 AND blob = ?2",
                params![community.to_string(), blob.to_string()],
                |r| Ok(failed(r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    }

    /// `blob` came for `community`, or fresh word came that someone holds
    /// it: it's no longer a failed file. Returns what was noted of it, if
    /// it was one.
    pub(crate) fn lift_failed(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<Option<Failed>> {
        Ok(self
            .conn()
            .query_row(
                "DELETE FROM community_failed WHERE community = ?1 AND blob = ?2
                 RETURNING first_ms, last_ms, fails",
                params![community.to_string(), blob.to_string()],
                |r| Ok(failed(r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    }

    /// Forgets the failed files whose last failure was a week before `now`.
    pub(crate) fn prune_failed(&self, now: i64) -> Result<()> {
        self.conn().execute(
            "DELETE FROM community_failed WHERE last_ms < ?1",
            params![now - FAILED_KEPT_MS],
        )?;
        Ok(())
    }

    /// Forgets `community`'s failed files, as on unsubscribing.
    pub(crate) fn forget_failed(&self, community: &CommunityId) -> Result<()> {
        self.conn().execute(
            "DELETE FROM community_failed WHERE community = ?1",
            params![community.to_string()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_000 * DAY_MS;

    /// Failures count up from the first; a lift says what was noted and
    /// forgets it; pruning takes a file a week after its last failure.
    #[test]
    fn failed_files_are_counted_lifted_and_pruned() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let c = CommunityId::from_bytes([1; 32]);
        let (f, g) = (BlobHash::from_bytes([1; 32]), BlobHash::from_bytes([2; 32]));
        assert_eq!(db.note_fetch_failed(&c, &f, T0).unwrap(), 1);
        assert_eq!(db.note_fetch_failed(&c, &f, T0 + 5).unwrap(), 2);
        assert_eq!(db.failed_file(&c, &f).unwrap(), Some(failed(T0, T0 + 5, 2)));
        assert_eq!(db.lift_failed(&c, &f).unwrap(), Some(failed(T0, T0 + 5, 2)));
        assert_eq!(db.lift_failed(&c, &f).unwrap(), None);
        assert_eq!(db.note_fetch_failed(&c, &f, T0 + 6).unwrap(), 1);
        db.note_fetch_failed(&c, &g, T0 + 7).unwrap();
        db.prune_failed(T0 + 6 + FAILED_KEPT_MS).unwrap();
        assert!(db.failed_file(&c, &f).unwrap().is_some());
        db.prune_failed(T0 + 7 + FAILED_KEPT_MS).unwrap();
        assert!(db.failed_file(&c, &f).unwrap().is_none());
        assert!(db.failed_file(&c, &g).unwrap().is_some());
        db.forget_failed(&c).unwrap();
        assert!(db.failed_file(&c, &g).unwrap().is_none());
    }
}
