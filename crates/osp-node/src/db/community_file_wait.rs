//! A community file's own wait, and what this node checked of the file's
//! existence (ADR 0047, amended 2026-12-11: a file's own wait). After a
//! fetch that no source sent anything for and none was busy, the file
//! waits before any source is asked again, longer after each such fetch.
//! Credible evidence that the file exists, a piece this node checked
//! against its hash, ends the wait early, once for each source it came
//! from. Neither a claim nor a name from the author's node does: they
//! cost nothing to fake. The waits stay within the community, as a
//! source's do (`db::community_copies`).

use std::collections::HashSet;

use anyhow::Result;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::{OptionalExtension, params};

use super::{Db, community_failed::FAILED_KEPT_MS};

/// A file's wait, as a fetch that brought nothing left it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileWait {
    /// Fetches in a row that brought nothing, this one with them.
    pub empty: u32,
    pub until_ms: i64,
}

impl Db {
    /// A fetch of `blob` for `community` ended at `now` with no source
    /// sending anything and none busy: the file waits `first_ms`, doubled
    /// for each such fetch before it, up to `cap_ms`. A fetch whose early
    /// try failed doesn't undo the waiting built up so far.
    pub(crate) fn note_empty_fetch(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
        first_ms: i64,
        cap_ms: i64,
    ) -> Result<FileWait> {
        let empty: i64 = self.conn().query_row(
            "INSERT INTO community_file_waits
                 (community, blob, empty, at_ms, until_ms, own_until_ms)
             VALUES (?1, ?2, 1, ?3, ?3 + MIN(?4, ?5), ?3 + MIN(?4, ?5))
             ON CONFLICT (community, blob) DO UPDATE SET
                 empty = empty + 1,
                 at_ms = excluded.at_ms,
                 until_ms = excluded.at_ms + MIN(?4 << MIN(empty, 30), ?5),
                 own_until_ms = excluded.at_ms + MIN(?4 << MIN(empty, 30), ?5)
             RETURNING empty",
            params![
                community.to_string(),
                blob.to_string(),
                now,
                first_ms,
                cap_ms
            ],
            |r| r.get(0),
        )?;
        let until_ms = self.conn().query_row(
            "SELECT until_ms FROM community_file_waits WHERE community = ?1 AND blob = ?2",
            params![community.to_string(), blob.to_string()],
            |r| r.get(0),
        )?;
        Ok(FileWait {
            empty: u32::try_from(empty).unwrap_or(u32::MAX),
            until_ms,
        })
    }

    /// A fetch of `blob` for `community` brought nothing at `now` while a
    /// known source of it waited out a busy delay to `until_ms` (amended
    /// 2026-12-12): it counts as busy, so the file's own wait isn't begun
    /// or lengthened; the file waits only until that delay ends, so asking
    /// others isn't all the node does for it meanwhile. A longer wait going
    /// on stands.
    pub(crate) fn note_busy_source_wait(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
        until_ms: i64,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO community_file_waits (community, blob, empty, at_ms, until_ms)
             VALUES (?1, ?2, 0, ?3, ?4)
             ON CONFLICT (community, blob) DO UPDATE SET
                 at_ms = excluded.at_ms,
                 until_ms = MAX(until_ms, excluded.until_ms)",
            params![community.to_string(), blob.to_string(), now, until_ms],
        )?;
        Ok(())
    }

    /// A new source of `blob` of `community` became known at `now` (ADR
    /// 0047, amended 2026-12-13, item 8): if the file waits only for a busy
    /// source's delay, past its own wait, that wait ends, at most
    /// `BUSY_WAIT_ENDS` times in 24 hours whatever the sources. The busy
    /// source's own delay doesn't change, and neither does the file's own
    /// wait. Returns whether it ended one, or `None` if it would have but
    /// the day's early ends were spent.
    pub(crate) fn end_busy_wait(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<Option<bool>> {
        use super::community_announce::BUSY_WAIT_ENDS;
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, b) = (community.to_string(), blob.to_string());
        let busy: bool = tx
            .query_row(
                "SELECT until_ms > MAX(own_until_ms, ?3) FROM community_file_waits
                 WHERE community = ?1 AND blob = ?2",
                params![c, b, now],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false);
        if !busy {
            return Ok(Some(false));
        }
        let ends: i64 = tx.query_row(
            "SELECT COUNT(*) FROM community_busy_wait_ends
             WHERE community = ?1 AND blob = ?2 AND at_ms > ?3",
            params![c, b, now - crate::db::carriers::DAY_MS],
            |r| r.get(0),
        )?;
        if ends >= BUSY_WAIT_ENDS {
            return Ok(None);
        }
        tx.execute(
            "UPDATE community_file_waits SET until_ms = MAX(own_until_ms, ?3)
             WHERE community = ?1 AND blob = ?2",
            params![c, b, now],
        )?;
        tx.execute(
            "INSERT INTO community_busy_wait_ends (community, blob, at_ms) VALUES (?1, ?2, ?3)",
            params![c, b, now],
        )?;
        tx.commit()?;
        Ok(Some(true))
    }

    /// The files of `community` waiting at `now`: none of their sources is
    /// asked.
    pub(crate) fn files_waiting(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<HashSet<BlobHash>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT blob FROM community_file_waits WHERE community = ?1 AND until_ms > ?2",
        )?;
        let rows = stmt
            .query_map(params![community.to_string(), now], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|b| b.parse()).collect()
    }

    /// `peer` sent this node checked bytes of `blob` for `community` at
    /// `now`: credible evidence that the file exists. Evidence from a
    /// source already counted is old word: only a new source's ends the
    /// file's wait, at once. Returns whether it was new, and whether it
    /// ended a wait.
    pub(crate) fn note_file_evidence(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &iroh::EndpointId,
        now: i64,
    ) -> Result<(bool, bool)> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, b) = (community.to_string(), blob.to_string());
        let new = tx.execute(
            "INSERT INTO community_file_evidence (community, blob, peer, at_ms)
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
            params![c, b, peer.to_string(), now],
        )? > 0;
        let ended = new
            && tx.execute(
                "UPDATE community_file_waits SET until_ms = ?3
                 WHERE community = ?1 AND blob = ?2 AND until_ms > ?3",
                params![c, b, now],
            )? > 0;
        tx.commit()?;
        Ok((new, ended))
    }

    /// Whether this node holds credible evidence that `blob` of
    /// `community` exists.
    pub(crate) fn file_evidence(&self, community: &CommunityId, blob: &BlobHash) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM community_file_evidence
                            WHERE community = ?1 AND blob = ?2)",
            params![community.to_string(), blob.to_string()],
            |r| r.get(0),
        )?)
    }

    /// Whether a post of `community` published at `since` or later names
    /// `blob`: a new post's file.
    pub(crate) fn file_is_new(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        since: i64,
    ) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM community_media m
                            JOIN community_live l ON l.id = m.record
                            WHERE m.community = ?1 AND m.blob = ?2
                              AND l.published_ms >= ?3)",
            params![community.to_string(), blob.to_string(), since],
            |r| r.get(0),
        )?)
    }

    /// `blob` came for `community`: its wait and evidence go.
    pub(crate) fn file_came(&self, community: &CommunityId, blob: &BlobHash) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, b) = (community.to_string(), blob.to_string());
        for table in ["community_file_waits", "community_file_evidence"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE community = ?1 AND blob = ?2"),
                params![c, b],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Forgets waits and evidence a week old at `now`, as failed files are.
    pub(crate) fn prune_file_waits(&self, now: i64) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        for table in ["community_file_waits", "community_file_evidence"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE at_ms < ?1"),
                params![now - FAILED_KEPT_MS],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Forgets `community`'s waits and evidence, as on unsubscribing.
    pub(crate) fn forget_file_waits(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        for table in ["community_file_waits", "community_file_evidence"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE community = ?1"),
                params![community.to_string()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::carriers::DAY_MS;

    const T0: i64 = 1_000 * DAY_MS;
    const MIN: i64 = 60 * 1000;

    fn peer(n: u8) -> iroh::EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
    }

    /// A file's wait doubles with each fetch that brought nothing, up to
    /// the cap, and holds back only that file of that community.
    #[test]
    fn a_files_wait_doubles_up_to_its_cap() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (c, d) = (
            CommunityId::from_bytes([1; 32]),
            CommunityId::from_bytes([2; 32]),
        );
        let (f, g) = (BlobHash::from_bytes([1; 32]), BlobHash::from_bytes([2; 32]));
        let waits: Vec<FileWait> = (0..5)
            .map(|i| {
                db.note_empty_fetch(&c, &f, T0 + i, 15 * MIN, 60 * MIN)
                    .unwrap()
            })
            .collect();
        let until: Vec<i64> = waits.iter().map(|w| w.until_ms - T0).collect();
        assert_eq!(
            until,
            [
                15 * MIN,
                1 + 30 * MIN,
                2 + 60 * MIN,
                3 + 60 * MIN,
                4 + 60 * MIN
            ]
        );
        assert_eq!(waits[4].empty, 5);
        assert_eq!(
            db.files_waiting(&c, T0 + 30 * MIN).unwrap(),
            HashSet::from([f])
        );
        assert!(db.files_waiting(&c, T0 + 61 * MIN).unwrap().is_empty());
        assert!(db.files_waiting(&d, T0).unwrap().is_empty());
        db.note_empty_fetch(&c, &g, T0, 15 * MIN, 60 * MIN).unwrap();
        db.file_came(&c, &f).unwrap();
        assert_eq!(db.files_waiting(&c, T0 + MIN).unwrap(), HashSet::from([g]));
        // Its next wait after coming and going starts again.
        let w = db.note_empty_fetch(&c, &f, T0, 15 * MIN, 60 * MIN).unwrap();
        assert_eq!((w.empty, w.until_ms), (1, T0 + 15 * MIN));
    }

    /// A fetch that brought nothing while a known source waited out its
    /// busy delay makes the file wait only until that delay ends, and adds
    /// nothing to its own wait: the next fetch that brings nothing waits as
    /// the first would. A longer wait going on stands.
    #[test]
    fn a_busy_sources_delay_is_waited_without_lengthening_the_files_wait() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let c = CommunityId::from_bytes([1; 32]);
        let f = BlobHash::from_bytes([1; 32]);
        db.note_busy_source_wait(&c, &f, T0, T0 + 3 * MIN).unwrap();
        assert_eq!(
            db.files_waiting(&c, T0 + 2 * MIN).unwrap(),
            HashSet::from([f])
        );
        assert!(db.files_waiting(&c, T0 + 3 * MIN).unwrap().is_empty());
        let w = db
            .note_empty_fetch(&c, &f, T0 + 3 * MIN, 15 * MIN, 60 * MIN)
            .unwrap();
        assert_eq!((w.empty, w.until_ms), (1, T0 + 18 * MIN));
        // A busy delay ending sooner shortens nothing.
        db.note_busy_source_wait(&c, &f, T0 + 4 * MIN, T0 + 7 * MIN)
            .unwrap();
        assert_eq!(
            db.files_waiting(&c, T0 + 17 * MIN).unwrap(),
            HashSet::from([f])
        );
        let w = db
            .note_empty_fetch(&c, &f, T0 + 18 * MIN, 15 * MIN, 60 * MIN)
            .unwrap();
        assert_eq!((w.empty, w.until_ms), (2, T0 + 48 * MIN));
    }

    /// A new source ends a wait for a busy source's delay, never the
    /// file's own wait, and at most 4 times in 24 hours (ADR 0047, amended
    /// 2026-12-13, item 8): sources coming and going can't make the node
    /// ask without limit.
    #[test]
    fn a_new_source_ends_only_a_busy_wait_and_only_four_times_a_day() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let c = CommunityId::from_bytes([1; 32]);
        let f = BlobHash::from_bytes([1; 32]);
        // No wait: nothing to end.
        assert_eq!(db.end_busy_wait(&c, &f, T0).unwrap(), Some(false));
        // A busy source's 30 minutes: ended at once.
        db.note_busy_source_wait(&c, &f, T0, T0 + 30 * MIN).unwrap();
        assert_eq!(db.end_busy_wait(&c, &f, T0 + MIN).unwrap(), Some(true));
        assert!(db.files_waiting(&c, T0 + MIN).unwrap().is_empty());
        // The file's own wait stands, and so does its part of a longer busy
        // wait.
        db.note_empty_fetch(&c, &f, T0 + 2 * MIN, 15 * MIN, 60 * MIN)
            .unwrap();
        assert_eq!(db.end_busy_wait(&c, &f, T0 + 3 * MIN).unwrap(), Some(false));
        db.note_busy_source_wait(&c, &f, T0 + 3 * MIN, T0 + 33 * MIN)
            .unwrap();
        assert_eq!(db.end_busy_wait(&c, &f, T0 + 4 * MIN).unwrap(), Some(true));
        assert_eq!(
            db.files_waiting(&c, T0 + 16 * MIN).unwrap(),
            HashSet::from([f])
        );
        assert!(db.files_waiting(&c, T0 + 17 * MIN).unwrap().is_empty());
        // Two more ends, then the day's 4 are spent.
        for k in 0..2 {
            let at = T0 + (20 + 10 * k) * MIN;
            db.note_busy_source_wait(&c, &f, at, at + 30 * MIN).unwrap();
            assert_eq!(db.end_busy_wait(&c, &f, at + MIN).unwrap(), Some(true));
        }
        let at = T0 + 60 * MIN;
        db.note_busy_source_wait(&c, &f, at, at + 30 * MIN).unwrap();
        assert_eq!(db.end_busy_wait(&c, &f, at + MIN).unwrap(), None);
        assert_eq!(
            db.files_waiting(&c, at + 29 * MIN).unwrap(),
            HashSet::from([f])
        );
        // A day after the first, one more.
        let day = T0 + crate::db::carriers::DAY_MS + MIN;
        db.note_busy_source_wait(&c, &f, day, day + 30 * MIN)
            .unwrap();
        assert_eq!(db.end_busy_wait(&c, &f, day + MIN).unwrap(), Some(true));
    }

    /// A new source's checked piece ends the file's wait at once; the
    /// same source's again is old word and ends nothing, and the waiting
    /// built up stays: the next fetch that brings nothing waits longer.
    #[test]
    fn evidence_ends_a_wait_once_for_each_source() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let c = CommunityId::from_bytes([1; 32]);
        let f = BlobHash::from_bytes([1; 32]);
        assert!(!db.file_evidence(&c, &f).unwrap());
        // Evidence with no wait to end.
        assert_eq!(
            db.note_file_evidence(&c, &f, &peer(1), T0).unwrap(),
            (true, false)
        );
        assert!(db.file_evidence(&c, &f).unwrap());
        db.note_empty_fetch(&c, &f, T0 + 1, 15 * MIN, DAY_MS)
            .unwrap();
        assert_eq!(
            db.note_file_evidence(&c, &f, &peer(1), T0 + 2).unwrap(),
            (false, false)
        );
        assert!(!db.files_waiting(&c, T0 + 3).unwrap().is_empty());
        assert_eq!(
            db.note_file_evidence(&c, &f, &peer(2), T0 + 3).unwrap(),
            (true, true)
        );
        assert!(db.files_waiting(&c, T0 + 3).unwrap().is_empty());
        let w = db
            .note_empty_fetch(&c, &f, T0 + 4, 15 * MIN, DAY_MS)
            .unwrap();
        assert_eq!((w.empty, w.until_ms), (2, T0 + 4 + 30 * MIN));
        assert_eq!(
            db.note_file_evidence(&c, &f, &peer(2), T0 + 5).unwrap(),
            (false, false)
        );
        // A week on, all of it is forgotten; unsubscribing forgets it too.
        db.prune_file_waits(T0 + 5 + FAILED_KEPT_MS).unwrap();
        assert!(!db.file_evidence(&c, &f).unwrap());
        assert!(db.files_waiting(&c, T0 + 5).unwrap().is_empty());
        db.note_file_evidence(&c, &f, &peer(1), T0).unwrap();
        db.note_empty_fetch(&c, &f, T0, 15 * MIN, DAY_MS).unwrap();
        db.forget_file_waits(&c).unwrap();
        assert!(!db.file_evidence(&c, &f).unwrap());
        assert!(db.files_waiting(&c, T0 + 1).unwrap().is_empty());
    }
}
