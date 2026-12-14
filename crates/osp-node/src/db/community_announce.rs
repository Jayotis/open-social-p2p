//! Holders announce (ADR 0047, amended 2026-12-13): what this node
//! announces, and what's announced to it.
//!
//! - **Sending.** `community_announce_out` holds each new post's file this
//!   node came to hold for a community, or posted, to announce once. A row
//!   stays while the post is new, so the same file is never announced
//!   twice, a repost's included. At most `MAX_QUEUED` wait to go.
//! - **Receiving.** `community_announced` keeps the peers that announced a
//!   file, each for `SOURCE_ANNOUNCED_FOR_MS` or until it says it doesn't
//!   hold it. `community_announce_unseen` keeps, for an hour, those whose
//!   post this node hadn't seen. Both are bounded for each file or sender,
//!   for the community and for the node; past a bound a new one is dropped
//!   and nothing kept is pushed out.
//!
//! - **Recovery** (item 9). `community_recovery_asks` keeps whom this node
//!   asked about which new post's file it had no source for, and how many
//!   times: again only after `ASK_AGAIN_AFTER_MS`, `MAX_ASKS` in all.
//!   `community_announce_notes` keeps, for `NOTE_FOR_MS`, the established
//!   peers that asked it about a file it lacked, so it tells them first if
//!   it comes to hold the file; the oldest go first past the bounds.
//!
//! Times are passed in, so tests can run days in a moment.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::{OptionalExtension, params};

use super::Db;
use crate::db::carriers::DAY_MS;

const HOUR_MS: i64 = 60 * 60 * 1000;
/// How long an announced source is kept.
pub(crate) const SOURCE_ANNOUNCED_FOR_MS: i64 = DAY_MS;
/// Announced sources kept at once: of one file, of one community, on the
/// node. A limit at one time, not on how many come in a day.
pub(crate) const SOURCES_A_FILE: i64 = 16;
pub(crate) const SOURCES_A_COMMUNITY: i64 = 2_048;
pub(crate) const SOURCES_ON_NODE: i64 = 8_192;
/// Announcements of posts not seen yet, kept at once: of one sender, of one
/// community, on the node; each for an hour at most.
pub(crate) const UNSEEN_A_SENDER: i64 = 8;
pub(crate) const UNSEEN_A_COMMUNITY: i64 = 64;
pub(crate) const UNSEEN_ON_NODE: i64 = 256;
pub(crate) const UNSEEN_FOR_MS: i64 = HOUR_MS;
/// Files waiting to be announced, the node's whole queue.
pub(crate) const MAX_QUEUED: i64 = 1_024;
/// Early ends of one file's wait for a busy source, in 24 hours (amended
/// 2026-12-13, clarified): whichever sources bring them.
pub(crate) const BUSY_WAIT_ENDS: i64 = 4;

/// How long a wanted new post's file goes with no source but the authors'
/// nodes, since its record came, before a peer is asked about it.
pub(crate) const RECOVER_AFTER_MS: i64 = 30 * 60 * 1000;
/// Files named in one recovery question, and noted from one.
pub(crate) const RECOVERY_FILES: usize = 8;
/// How long a peer that said no about a file isn't asked again, and how
/// many times it's asked in all.
pub(crate) const ASK_AGAIN_AFTER_MS: i64 = 2 * HOUR_MS;
pub(crate) const MAX_ASKS: i64 = 3;
/// How long a note of a peer's question is kept, and the files of how many
/// notes: in one community, on the node.
pub(crate) const NOTE_FOR_MS: i64 = 2 * HOUR_MS;
pub(crate) const NOTED_A_COMMUNITY: i64 = 256 * RECOVERY_FILES as i64;
pub(crate) const NOTED_ON_NODE: i64 = 1_024 * RECOVERY_FILES as i64;

/// What became of an announced source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Taken {
    /// Kept: a source of the file it wasn't already.
    New,
    /// Kept already: its time starts again.
    Renewed,
    /// A table of sources is full.
    Full,
}

/// What became of an announcement of a post not seen yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unseen {
    Kept,
    /// Kept already.
    Again,
    Full,
}

impl Db {
    /// Queues `blob` of `community` to be announced, as its post's author's
    /// node (`author`) or as any holder's, unless it was queued before
    /// while new: whether it was queued now, or `None` if the queue is
    /// full.
    pub(crate) fn queue_announce(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        author: bool,
        now: i64,
    ) -> Result<Option<bool>> {
        let conn = self.conn();
        let (c, b) = (community.to_string(), blob.to_string());
        let before: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM community_announce_out
                            WHERE community = ?1 AND blob = ?2)",
            params![c, b],
            |r| r.get(0),
        )?;
        if before {
            return Ok(Some(false));
        }
        let waiting: i64 = conn.query_row(
            "SELECT COUNT(*) FROM community_announce_out WHERE sent_ms IS NULL",
            [],
            |r| r.get(0),
        )?;
        if waiting >= MAX_QUEUED {
            return Ok(None);
        }
        conn.execute(
            "INSERT INTO community_announce_out (community, blob, author, queued_ms)
             VALUES (?1, ?2, ?3, ?4)",
            params![c, b, author, now],
        )?;
        Ok(Some(true))
    }

    /// The files of `community` waiting to be announced, the oldest first,
    /// each with whether this node is its post's author's.
    pub(crate) fn announce_due(&self, community: &CommunityId) -> Result<Vec<(BlobHash, bool)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT blob, author FROM community_announce_out
             WHERE community = ?1 AND sent_ms IS NULL ORDER BY queued_ms, blob",
        )?;
        let rows = stmt
            .query_map(params![community.to_string()], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|(b, a)| Ok((b.parse()?, a))).collect()
    }

    /// `blobs` of `community` were announced at `now`, or had no one to
    /// tell: never again while they're new, and their notes are done.
    pub(crate) fn announce_sent(
        &self,
        community: &CommunityId,
        blobs: &[BlobHash],
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "UPDATE community_announce_out SET sent_ms = ?3
                 WHERE community = ?1 AND blob = ?2",
            )?;
            // Its notes are done: it's never announced again.
            let mut notes = tx.prepare_cached(
                "DELETE FROM community_announce_notes WHERE community = ?1 AND blob = ?2",
            )?;
            for b in blobs {
                stmt.execute(params![community.to_string(), b.to_string(), now])?;
                notes.execute(params![community.to_string(), b.to_string()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Keeps `peer` as an announced source of `blob` in `community` from
    /// `now`, within the bounds.
    pub(crate) fn take_announced(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
        now: i64,
    ) -> Result<Taken> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, b, p) = (community.to_string(), blob.to_string(), peer.to_string());
        let since = now - SOURCE_ANNOUNCED_FOR_MS;
        let kept = tx
            .query_row(
                "SELECT at_ms > ?4 FROM community_announced
                 WHERE community = ?1 AND blob = ?2 AND peer = ?3",
                params![c, b, p, since],
                |r| r.get::<_, bool>(0),
            )
            .optional()?;
        if kept != Some(true) {
            let count = |filter: &str, args: &[&dyn rusqlite::ToSql]| -> Result<i64> {
                Ok(tx.query_row(
                    &format!("SELECT COUNT(*) FROM community_announced WHERE {filter}"),
                    args,
                    |r| r.get(0),
                )?)
            };
            if count(
                "community = ?1 AND blob = ?2 AND at_ms > ?3",
                &[&c, &b, &since],
            )? >= SOURCES_A_FILE
                || count("community = ?1 AND at_ms > ?2", &[&c, &since])? >= SOURCES_A_COMMUNITY
                || count("at_ms > ?1", &[&since])? >= SOURCES_ON_NODE
            {
                return Ok(Taken::Full);
            }
        }
        tx.execute(
            "INSERT INTO community_announced (community, blob, peer, at_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (community, blob, peer) DO UPDATE SET at_ms = excluded.at_ms",
            params![c, b, p, now],
        )?;
        tx.commit()?;
        Ok(if kept == Some(true) {
            Taken::Renewed
        } else {
            Taken::New
        })
    }

    /// The peers that announced `blob` of `community` in the 24 hours to
    /// `now`, each with when.
    pub(crate) fn announced_sources(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<Vec<(EndpointId, i64)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT peer, at_ms FROM community_announced
             WHERE community = ?1 AND blob = ?2 AND at_ms > ?3",
        )?;
        let rows = stmt
            .query_map(
                params![
                    community.to_string(),
                    blob.to_string(),
                    now - SOURCE_ANNOUNCED_FOR_MS
                ],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|(p, t)| Ok((p.parse()?, t))).collect()
    }

    /// Whether a live record of `community` names `blob`: whether this node
    /// has seen its post.
    pub(crate) fn file_seen(&self, community: &CommunityId, blob: &BlobHash) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM community_media WHERE community = ?1 AND blob = ?2)",
            params![community.to_string(), blob.to_string()],
            |r| r.get(0),
        )?)
    }

    /// Keeps `peer`'s announcement of `blob`, whose post this node hasn't
    /// seen, until the record comes or an hour passes, within the bounds.
    pub(crate) fn keep_unseen(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
        now: i64,
    ) -> Result<Unseen> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, b, p) = (community.to_string(), blob.to_string(), peer.to_string());
        let since = now - UNSEEN_FOR_MS;
        let count = |filter: &str, args: &[&dyn rusqlite::ToSql]| -> Result<i64> {
            Ok(tx.query_row(
                &format!(
                    "SELECT COUNT(*) FROM community_announce_unseen WHERE at_ms > ?1 AND {filter}"
                ),
                args,
                |r| r.get(0),
            )?)
        };
        if count(
            "community = ?2 AND blob = ?3 AND peer = ?4",
            &[&since, &c, &b, &p],
        )? > 0
        {
            return Ok(Unseen::Again);
        }
        if count("community = ?2 AND peer = ?3", &[&since, &c, &p])? >= UNSEEN_A_SENDER
            || count("community = ?2", &[&since, &c])? >= UNSEEN_A_COMMUNITY
            || count("1", &[&since])? >= UNSEEN_ON_NODE
        {
            return Ok(Unseen::Full);
        }
        tx.execute(
            "INSERT INTO community_announce_unseen (community, blob, peer, at_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (community, blob, peer) DO UPDATE SET at_ms = excluded.at_ms",
            params![c, b, p, now],
        )?;
        tx.commit()?;
        Ok(Unseen::Kept)
    }

    /// The announcements of `community` kept while their posts were unseen
    /// whose records have come by `now`, taken out of the table, and how
    /// many expired with none.
    pub(crate) fn unseen_now_seen(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<(Vec<(BlobHash, EndpointId)>, usize)> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let expired = tx.execute(
            "DELETE FROM community_announce_unseen WHERE community = ?1 AND at_ms <= ?2",
            params![c, now - UNSEEN_FOR_MS],
        )?;
        let seen: Vec<(String, String)> = {
            let mut stmt = tx.prepare_cached(
                "SELECT u.blob, u.peer FROM community_announce_unseen u
                 WHERE u.community = ?1 AND EXISTS
                     (SELECT 1 FROM community_media m WHERE m.community = ?1 AND m.blob = u.blob)
                 ORDER BY u.at_ms",
            )?;
            stmt.query_map(params![c], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        {
            let mut del = tx.prepare_cached(
                "DELETE FROM community_announce_unseen
                 WHERE community = ?1 AND blob = ?2 AND peer = ?3",
            )?;
            for (b, p) in &seen {
                del.execute(params![c, b, p])?;
            }
        }
        tx.commit()?;
        let seen = seen
            .into_iter()
            .map(|(b, p)| Ok((b.parse()?, p.parse()?)))
            .collect::<Result<_>>()?;
        Ok((seen, expired))
    }

    /// `community`'s new posts' files (published since `new_since`) that
    /// this node doesn't hold for it, whose first record came by `now -
    /// RECOVER_AFTER_MS`, and that the owner didn't open or ask for: the
    /// files recovery may ask about, if no source of theirs is known. With
    /// `early` (amended 2026-12-13, second, part 4), also those whose first
    /// record came since, if no peer was asked about them yet: brought
    /// forward once. At most `limit`, the newest first, each with whether
    /// it's brought forward.
    pub(crate) fn recovery_candidates(
        &self,
        community: &CommunityId,
        now: i64,
        new_since: i64,
        early: bool,
        limit: usize,
    ) -> Result<Vec<(BlobHash, bool)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT m.blob, MIN(r.received_ms) > ?3 FROM community_media m
             JOIN community_live l ON l.id = m.record
             JOIN community_records r ON r.id = m.record
             WHERE m.community = ?1 AND l.published_ms >= ?2
               AND NOT EXISTS (SELECT 1 FROM holds h
                               WHERE h.kind = 'community' AND h.post = ?1 AND h.hash = m.blob)
               AND NOT EXISTS (SELECT 1 FROM community_use u
                               WHERE u.community = ?1 AND u.blob = m.blob)
             GROUP BY m.blob
             HAVING MIN(r.received_ms) <= ?3
                 OR (?5 AND NOT EXISTS (SELECT 1 FROM community_recovery_asks a
                                        WHERE a.community = ?1 AND a.blob = m.blob))
             ORDER BY MAX(l.published_ms) DESC, m.blob
             LIMIT ?4",
        )?;
        let rows = stmt
            .query_map(
                params![
                    community.to_string(),
                    new_since,
                    now - RECOVER_AFTER_MS,
                    limit as i64,
                    early
                ],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(b, early)| Ok((b.parse()?, early)))
            .collect()
    }

    /// Of `files`, those `peer` may be asked about at `now`: never asked,
    /// or asked fewer than `MAX_ASKS` times and not in the last
    /// `ASK_AGAIN_AFTER_MS`.
    pub(crate) fn recovery_askable(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        files: &[BlobHash],
        now: i64,
    ) -> Result<Vec<BlobHash>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT asks, last_ms FROM community_recovery_asks
             WHERE community = ?1 AND blob = ?2 AND peer = ?3",
        )?;
        let mut out = Vec::new();
        for b in files {
            let asked: Option<(i64, i64)> = stmt
                .query_row(
                    params![community.to_string(), b.to_string(), peer.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if asked.is_none_or(|(asks, last)| asks < MAX_ASKS && last <= now - ASK_AGAIN_AFTER_MS)
            {
                out.push(*b);
            }
        }
        Ok(out)
    }

    /// `peer` was asked about `files` at `now`.
    pub(crate) fn note_recovery_asked(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        files: &[BlobHash],
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO community_recovery_asks (community, blob, peer, asks, last_ms)
                 VALUES (?1, ?2, ?3, 1, ?4)
                 ON CONFLICT (community, blob, peer) DO UPDATE SET
                     asks = asks + 1, last_ms = excluded.last_ms",
            )?;
            for b in files {
                stmt.execute(params![
                    community.to_string(),
                    b.to_string(),
                    peer.to_string(),
                    now
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Whether recovery's question has asked a peer about `blob` of
    /// `community`, as it's kept: the author's help asks the author's node
    /// who holds a file only then, with peer recovery on (amended
    /// 2026-12-13, second, part 5).
    pub(crate) fn recovery_asked(&self, community: &CommunityId, blob: &BlobHash) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM community_recovery_asks
                            WHERE community = ?1 AND blob = ?2)",
            params![community.to_string(), blob.to_string()],
            |r| r.get(0),
        )?)
    }

    /// `peer` asked at `now` about `files`, which this node lacks: noted,
    /// at most `RECOVERY_FILES`, the oldest notes going first past the
    /// bounds. Returns how many old ones went.
    pub(crate) fn keep_notes(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        files: &[BlobHash],
        now: i64,
    ) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        tx.execute(
            "DELETE FROM community_announce_notes WHERE at_ms <= ?1",
            params![now - NOTE_FOR_MS],
        )?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO community_announce_notes (community, blob, peer, at_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (community, blob, peer) DO UPDATE SET at_ms = excluded.at_ms",
            )?;
            for b in files.iter().take(RECOVERY_FILES) {
                stmt.execute(params![c, b.to_string(), p, now])?;
            }
        }
        let mut gone = tx.execute(
            "DELETE FROM community_announce_notes WHERE rowid IN
                 (SELECT rowid FROM community_announce_notes WHERE community = ?1
                  ORDER BY at_ms DESC, rowid DESC LIMIT -1 OFFSET ?2)",
            params![c, NOTED_A_COMMUNITY],
        )?;
        gone += tx.execute(
            "DELETE FROM community_announce_notes WHERE rowid IN
                 (SELECT rowid FROM community_announce_notes
                  ORDER BY at_ms DESC, rowid DESC LIMIT -1 OFFSET ?1)",
            params![NOTED_ON_NODE],
        )?;
        tx.commit()?;
        Ok(gone)
    }

    /// The peers whose questions about `blob` of `community` are noted at
    /// `now`, the latest first.
    pub(crate) fn noted_askers(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<Vec<EndpointId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT peer FROM community_announce_notes
             WHERE community = ?1 AND blob = ?2 AND at_ms > ?3
             ORDER BY at_ms DESC, peer",
        )?;
        let rows = stmt
            .query_map(
                params![community.to_string(), blob.to_string(), now - NOTE_FOR_MS],
                |r| r.get::<_, String>(0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|p| Ok(p.parse()?)).collect()
    }

    /// Forgets announcements a day old at `now`, and files announced while
    /// new once `new_for_ms` passed.
    pub(crate) fn prune_announcements(&self, now: i64, new_for_ms: i64) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM community_announce_out WHERE queued_ms <= ?1",
            params![now - new_for_ms],
        )?;
        tx.execute(
            "DELETE FROM community_announced WHERE at_ms <= ?1",
            params![now - SOURCE_ANNOUNCED_FOR_MS],
        )?;
        tx.execute(
            "DELETE FROM community_announce_unseen WHERE at_ms <= ?1",
            params![now - UNSEEN_FOR_MS],
        )?;
        tx.execute(
            "DELETE FROM community_busy_wait_ends WHERE at_ms <= ?1",
            params![now - DAY_MS],
        )?;
        tx.execute(
            "DELETE FROM community_recovery_asks WHERE last_ms <= ?1",
            params![now - new_for_ms],
        )?;
        tx.execute(
            "DELETE FROM community_announce_notes WHERE at_ms <= ?1",
            params![now - NOTE_FOR_MS],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Forgets everything announced in `community`, as on unsubscribing.
    pub(crate) fn forget_announcements(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        for table in [
            "community_announce_out",
            "community_announced",
            "community_announce_unseen",
            "community_busy_wait_ends",
            "community_recovery_asks",
            "community_announce_notes",
        ] {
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
    use crate::db::community_copies::Unheld;

    const T0: i64 = 1_000 * DAY_MS;

    fn open() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("node.db")).unwrap();
        (dir, db)
    }

    fn node(n: u32) -> EndpointId {
        let mut b = [0u8; 32];
        b[..4].copy_from_slice(&n.to_le_bytes());
        iroh::SecretKey::from_bytes(&b).public()
    }

    fn blob(n: u32) -> BlobHash {
        let mut b = [0u8; 32];
        b[..4].copy_from_slice(&n.to_le_bytes());
        BlobHash::from_bytes(b)
    }

    fn community(n: u8) -> CommunityId {
        CommunityId::from_bytes([n; 32])
    }

    /// A file is announced once while new, a repost's too, and the queue
    /// waiting to go is bounded.
    #[test]
    fn a_file_is_queued_once_while_new() {
        let (_dir, db) = open();
        let c = community(1);
        assert_eq!(
            db.queue_announce(&c, &blob(1), true, T0).unwrap(),
            Some(true)
        );
        assert_eq!(
            db.queue_announce(&c, &blob(1), false, T0 + 1).unwrap(),
            Some(false)
        );
        assert_eq!(db.announce_due(&c).unwrap(), [(blob(1), true)]);
        db.announce_sent(&c, &[blob(1)], T0 + 2).unwrap();
        assert!(db.announce_due(&c).unwrap().is_empty());
        assert_eq!(
            db.queue_announce(&c, &blob(1), true, T0 + 3).unwrap(),
            Some(false)
        );
        // Once its post is old, it's forgotten.
        let later = T0 + 7 * DAY_MS;
        db.prune_announcements(later, 7 * DAY_MS).unwrap();
        assert_eq!(
            db.queue_announce(&c, &blob(1), true, later).unwrap(),
            Some(true)
        );
        for n in 2..=MAX_QUEUED as u32 {
            assert_eq!(
                db.queue_announce(&c, &blob(n), false, later).unwrap(),
                Some(true)
            );
        }
        let one_more = blob(1 + MAX_QUEUED as u32);
        assert_eq!(
            db.queue_announce(&c, &one_more, false, later).unwrap(),
            None
        );
    }

    /// Announced sources are kept 24 hours, at most 16 a file at once; a
    /// full table pushes nothing out, and room comes back as they expire.
    #[test]
    fn announced_sources_are_bounded_at_one_time() {
        let (_dir, db) = open();
        let c = community(1);
        for n in 0..SOURCES_A_FILE as u32 {
            assert_eq!(
                db.take_announced(&c, &blob(1), &node(n), T0).unwrap(),
                Taken::New
            );
        }
        assert_eq!(
            db.take_announced(&c, &blob(1), &node(99), T0).unwrap(),
            Taken::Full
        );
        assert_eq!(
            db.take_announced(&c, &blob(1), &node(0), T0 + 1).unwrap(),
            Taken::Renewed
        );
        assert_eq!(
            db.announced_sources(&c, &blob(1), T0 + 1).unwrap().len(),
            16
        );
        // One that says no isn't a source any more.
        db.note_unheld(&c, &blob(1), &node(1), Unheld::SaidNo, T0 + 2)
            .unwrap();
        assert_eq!(
            db.take_announced(&c, &blob(1), &node(99), T0 + 2).unwrap(),
            Taken::New
        );
        // A day on, all but the renewed one have gone.
        let later = T0 + SOURCE_ANNOUNCED_FOR_MS;
        let left: Vec<EndpointId> = db
            .announced_sources(&c, &blob(1), later)
            .unwrap()
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(left.contains(&node(0)) && left.contains(&node(99)));
        assert_eq!(
            db.take_announced(&c, &blob(1), &node(50), later).unwrap(),
            Taken::New
        );
    }

    /// A peer is asked about a file again only 2 hours after it was last,
    /// and 3 times in all.
    #[test]
    fn a_peer_is_asked_again_after_two_hours_three_times_at_most() {
        let (_dir, db) = open();
        let c = community(1);
        let files = [blob(1), blob(2)];
        assert_eq!(
            db.recovery_askable(&c, &node(1), &files, T0).unwrap(),
            files
        );
        db.note_recovery_asked(&c, &node(1), &files[..1], T0)
            .unwrap();
        assert_eq!(
            db.recovery_askable(&c, &node(1), &files, T0 + 1).unwrap(),
            [blob(2)]
        );
        assert_eq!(
            db.recovery_askable(&c, &node(2), &files, T0 + 1).unwrap(),
            files
        );
        let mut at = T0;
        for _ in 1..MAX_ASKS {
            at += ASK_AGAIN_AFTER_MS;
            assert_eq!(
                db.recovery_askable(&c, &node(1), &files[..1], at).unwrap(),
                [blob(1)]
            );
            db.note_recovery_asked(&c, &node(1), &files[..1], at)
                .unwrap();
        }
        assert!(
            db.recovery_askable(&c, &node(1), &files[..1], at + 10 * ASK_AGAIN_AFTER_MS)
                .unwrap()
                .is_empty()
        );
    }

    /// Notes: 8 files a question at most, kept 2 hours, the latest asker
    /// first; past a community's bound the oldest go.
    #[test]
    fn notes_last_two_hours_and_the_oldest_go_first() {
        let (_dir, db) = open();
        let c = community(1);
        let files: Vec<BlobHash> = (0..10).map(blob).collect();
        db.keep_notes(&c, &node(1), &files, T0).unwrap();
        db.keep_notes(&c, &node(2), &files[..1], T0 + 1).unwrap();
        assert_eq!(
            db.noted_askers(&c, &blob(0), T0 + 2).unwrap(),
            [node(2), node(1)]
        );
        assert!(db.noted_askers(&c, &blob(8), T0 + 2).unwrap().is_empty());
        assert_eq!(
            db.noted_askers(&c, &blob(0), T0 + NOTE_FOR_MS).unwrap(),
            [node(2)]
        );
        db.announce_sent(&c, &[blob(0)], T0 + 2).unwrap();
        assert!(db.noted_askers(&c, &blob(0), T0 + 2).unwrap().is_empty());
        // The community's bound: the oldest go.
        let per = RECOVERY_FILES as u32;
        let mut gone = 0;
        for n in 0..(NOTED_A_COMMUNITY as u32 / per + 1) {
            let fs: Vec<BlobHash> = (0..per).map(|f| blob(1000 + n * per + f)).collect();
            gone += db
                .keep_notes(&c, &node(3), &fs, T0 + 10 + i64::from(n))
                .unwrap();
        }
        assert_eq!(
            gone,
            7 + RECOVERY_FILES,
            "the first notes' files and one question's"
        );
        assert!(
            db.noted_askers(&c, &blob(1000), T0 + 2000)
                .unwrap()
                .is_empty()
        );
    }

    /// Announcements of unseen posts: at most 8 a sender and 64 a
    /// community at once; matched when the record comes, gone after an
    /// hour.
    #[test]
    fn unseen_posts_announcements_wait_an_hour_at_most() {
        let (_dir, db) = open();
        let c = community(1);
        for n in 0..UNSEEN_A_SENDER as u32 {
            assert_eq!(
                db.keep_unseen(&c, &blob(n), &node(1), T0).unwrap(),
                Unseen::Kept
            );
        }
        assert_eq!(
            db.keep_unseen(&c, &blob(0), &node(1), T0).unwrap(),
            Unseen::Again
        );
        assert_eq!(
            db.keep_unseen(&c, &blob(99), &node(1), T0).unwrap(),
            Unseen::Full
        );
        for n in 2..9u32 {
            for f in 0..UNSEEN_A_SENDER as u32 {
                db.keep_unseen(&c, &blob(100 * n + f), &node(n), T0)
                    .unwrap();
            }
        }
        assert_eq!(
            db.keep_unseen(&c, &blob(9999), &node(50), T0).unwrap(),
            Unseen::Full
        );
        // Nothing matched yet; an hour on, all expire.
        let (seen, expired) = db.unseen_now_seen(&c, T0 + 1).unwrap();
        assert!(seen.is_empty());
        assert_eq!(expired, 0);
        let (_, expired) = db.unseen_now_seen(&c, T0 + UNSEEN_FOR_MS).unwrap();
        assert_eq!(expired, UNSEEN_A_COMMUNITY as usize);
    }
}
