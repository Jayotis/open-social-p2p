//! Ordinary distribution (ADR 0047, amended 2026-12-10): which of a
//! community's files the node wants, and which of those it holds it lets go
//! first. It counts no one's copies.
//!
//! `community_use` keeps, for each file the node fetched or its owner
//! opened, why it was wanted, when it came, and when it was last used:
//! served to another node, or opened. A file of a new post is fetched once:
//! let go by turnover, it comes back only if the owner opens it. Rows go
//! once their file is neither held nor new any more.

use anyhow::Result;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::{OptionalExtension, params};

use super::{
    Db,
    community_failed::{Failed, failed},
    community_holds::NOT_OWN,
};

/// Why the node wants a file it lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Why {
    /// A post published lately: the first spread.
    New,
    /// The owner opened it.
    Opened,
    /// A newcomer's first fill found few peers hold it (`db::community_fill`).
    Fill,
}

/// A file the node lacks and wants.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Want {
    pub blob: BlobHash,
    pub size: u64,
    pub why: Why,
    /// When it became wanted: when the owner opened it, or when its newest
    /// post was published. A file the owner opened since then isn't let go
    /// for it (ADR 0047, amended 2026-12-11: only opening protects).
    pub since_ms: i64,
    /// What was noted of its failed fetches, if any failed since it was
    /// wanted (ADR 0047, part F); only for a new post's file.
    pub failed: Option<Failed>,
}

/// A file held for a community that turnover may let go.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Kept {
    pub blob: BlobHash,
    pub size: u64,
    /// When it was last used, or came; none if the node never noted either.
    /// It orders turnover, the least lately used first, and protects
    /// nothing by itself.
    pub used_ms: Option<i64>,
    /// The owner opened it: an automatic copy never takes its room (ADR
    /// 0047, amended 2026-12-11, room in order).
    pub opened: bool,
    /// When the owner last opened it. Only that protects a copy from a file
    /// wanted before it (amended 2026-12-11: what counts as use).
    pub opened_ms: Option<i64>,
    /// A part a stopped fetch left, not a whole copy: `size` is what came
    /// of it, and `used_ms` when bytes were last added (amended
    /// 2026-12-11).
    pub part: bool,
}

/// A `holds` row `h`'s file is held for the community of `u`.
const HELD: &str = "EXISTS (SELECT 1 FROM holds h
                            WHERE h.hash = u.blob AND h.kind = 'community'
                              AND h.post = u.community)";

impl Db {
    /// The files `community` wants: those its owner opened since the node
    /// last had them, the earliest opened first, failed or not; then those
    /// of live posts published since `new_since` that it never had, the
    /// newest first, those it tried and failed to fetch after them, the
    /// one tried longest ago first (ADR 0047, part F). None it holds. At
    /// most `limit` opened, and after those at most as many again untried
    /// and failed each as `limit` leaves.
    pub(crate) fn distribution_wanted(
        &self,
        community: &CommunityId,
        new_since: i64,
        limit: usize,
    ) -> Result<Vec<Want>> {
        let conn = self.conn();
        let c = community.to_string();
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut out = Vec::new();
        let opened = format!(
            "SELECT u.blob, MAX(m.size), u.wanted_ms
             FROM community_use u
             JOIN community_media m ON m.community = u.community AND m.blob = u.blob
             WHERE u.community = ?1 AND u.why = 'opened'
               AND (u.fetched_ms IS NULL OR u.fetched_ms < u.wanted_ms)
               AND NOT {HELD}
             GROUP BY u.blob ORDER BY u.wanted_ms LIMIT ?2"
        );
        let rows: Vec<(String, i64, i64)> = conn
            .prepare(&opened)?
            .query_map(params![c, limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (blob, size, since) in rows {
            out.push(Want {
                blob: blob.parse()?,
                size: size.max(0) as u64,
                why: Why::Opened,
                since_ms: since,
                failed: None,
            });
        }
        let left = limit.saturating_sub(out.len() as i64);
        let lacked = "FROM community_media m JOIN community_live l ON l.id = m.record
             LEFT JOIN community_failed x ON x.community = m.community AND x.blob = m.blob
             WHERE m.community = ?1 AND l.published_ms >= ?2
               AND NOT EXISTS (SELECT 1 FROM holds h
                               WHERE h.hash = m.blob AND h.kind = 'community'
                                 AND h.post = m.community)
               AND NOT EXISTS (SELECT 1 FROM community_use u
                               WHERE u.community = m.community AND u.blob = m.blob)";
        let untried = format!(
            "SELECT m.blob, MAX(m.size), MAX(l.published_ms) AS published {lacked}
               AND x.blob IS NULL
             GROUP BY m.blob ORDER BY published DESC, m.blob LIMIT ?3"
        );
        let rows: Vec<(String, i64, i64)> = conn
            .prepare(&untried)?
            .query_map(params![c, new_since, left], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        for (blob, size, since) in rows {
            out.push(Want {
                blob: blob.parse()?,
                size: size.max(0) as u64,
                why: Why::New,
                since_ms: since,
                failed: None,
            });
        }
        let tried = format!(
            "SELECT m.blob, MAX(m.size), MAX(l.published_ms),
                    MAX(x.first_ms), MAX(x.last_ms) AS last, MAX(x.fails) {lacked}
               AND x.blob IS NOT NULL
             GROUP BY m.blob ORDER BY last, m.blob LIMIT ?3"
        );
        type Row = (String, i64, i64, i64, i64, i64);
        let rows: Vec<Row> = conn
            .prepare(&tried)?
            .query_map(params![c, new_since, left], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        for (blob, size, since, first, last, fails) in rows {
            out.push(Want {
                blob: blob.parse()?,
                size: size.max(0) as u64,
                why: Why::New,
                since_ms: since,
                failed: Some(failed(first, last, fails)),
            });
        }
        Ok(out)
    }

    /// The files held for `community` that turnover may let go: the
    /// automatic copies before the files the owner opened (ADR 0047,
    /// amended 2026-12-11), each the least lately used first, then the
    /// oldest to come, at random among equals.
    /// None of the author's own.
    pub(crate) fn turnover_order(&self, community: &CommunityId) -> Result<Vec<Kept>> {
        let conn = self.conn();
        let sql = format!(
            "SELECT b.hash, b.size, u.used_ms, COALESCE(u.why = 'opened', 0),
                    CASE WHEN u.why = 'opened' THEN u.wanted_ms END
             FROM holds h JOIN blobs b ON b.hash = h.hash
             LEFT JOIN community_use u ON u.community = h.post AND u.blob = h.hash
             WHERE h.kind = 'community' AND h.post = ?1 AND {NOT_OWN}
             ORDER BY COALESCE(u.why = 'opened', 0), COALESCE(u.used_ms, 0),
                      COALESCE(u.fetched_ms, 0), random()"
        );
        type Row = (String, i64, Option<i64>, bool, Option<i64>);
        let rows: Vec<Row> = conn
            .prepare(&sql)?
            .query_map(params![community.to_string()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(blob, size, used_ms, opened, opened_ms)| {
                Ok(Kept {
                    blob: blob.parse()?,
                    size: size.max(0) as u64,
                    used_ms,
                    opened,
                    opened_ms,
                    part: false,
                })
            })
            .collect()
    }

    /// Notes that this node holds `blob` for `community` at `now`, fetched or
    /// found already here: it came, and counts as used now. Returns why it
    /// was wanted: opened, if the owner opened it; the fill's, if its first
    /// fill picked it; or else new.
    pub(crate) fn note_community_fetched(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<Why> {
        let why: String = self.conn().query_row(
            "INSERT INTO community_use (community, blob, why, wanted_ms, fetched_ms, used_ms)
             VALUES (?1, ?2, 'new', ?3, ?3, ?3)
             ON CONFLICT (community, blob)
             DO UPDATE SET fetched_ms = excluded.fetched_ms, used_ms = excluded.used_ms
             RETURNING why",
            params![community.to_string(), blob.to_string(), now],
            |r| r.get(0),
        )?;
        Ok(match why.as_str() {
            "opened" => Why::Opened,
            "fill" => Why::Fill,
            _ => Why::New,
        })
    }

    /// When the owner last opened `blob` of `community`, if she did.
    pub(crate) fn community_opened_ms(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT wanted_ms FROM community_use
                 WHERE community = ?1 AND blob = ?2 AND why = 'opened'",
                params![community.to_string(), blob.to_string()],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Why `community` wants `blob`, which it lacks: the owner opened it,
    /// the first fill picked it, or else it's a new post's.
    pub(crate) fn wanted_why(&self, community: &CommunityId, blob: &BlobHash) -> Result<Why> {
        let why: Option<String> = self
            .conn()
            .query_row(
                "SELECT why FROM community_use WHERE community = ?1 AND blob = ?2",
                params![community.to_string(), blob.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match why.as_deref() {
            Some("opened") => Why::Opened,
            Some("fill") => Why::Fill,
            _ => Why::New,
        })
    }

    /// Notes that the owner opened `blob` of `community` at `now`: wanted
    /// until it's here, and used now if it is. Only tests and `osp-sim`
    /// open files until the app reads communities (stage 6, 6.4 and 6.6).
    #[cfg(any(test, feature = "community-fixtures"))]
    pub(crate) fn note_community_opened(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO community_use (community, blob, why, wanted_ms, fetched_ms, used_ms)
             VALUES (?1, ?2, 'opened', ?3, NULL, ?3)
             ON CONFLICT (community, blob)
             DO UPDATE SET why = 'opened', wanted_ms = excluded.wanted_ms,
                           used_ms = excluded.used_ms",
            params![community.to_string(), blob.to_string(), now],
        )?;
        Ok(())
    }

    /// Notes that this node sent `blob` to another node at `now`: used, for
    /// every community it's held for.
    pub(crate) fn note_community_served(&self, blob: &BlobHash, now: i64) -> Result<()> {
        self.conn().execute(
            "INSERT INTO community_use (community, blob, why, wanted_ms, fetched_ms, used_ms)
             SELECT h.post, h.hash, 'new', ?2, ?2, ?2 FROM holds h
             WHERE h.hash = ?1 AND h.kind = 'community'
             ON CONFLICT (community, blob) DO UPDATE SET used_ms = excluded.used_ms",
            params![blob.to_string(), now],
        )?;
        Ok(())
    }

    /// Forgets what the node noted of files neither held nor new any more:
    /// those it had or was asked for before `now - new_for_ms`.
    pub(crate) fn prune_use(&self, now: i64, new_for_ms: i64) -> Result<()> {
        self.conn().execute(
            &format!(
                "DELETE FROM community_use AS u
                 WHERE NOT {HELD} AND wanted_ms < ?1 AND COALESCE(fetched_ms, 0) < ?1"
            ),
            params![now - new_for_ms],
        )?;
        Ok(())
    }

    /// Forgets what the node noted of `community`'s files, as on
    /// unsubscribing.
    pub(crate) fn forget_use(&self, community: &CommunityId) -> Result<()> {
        self.conn().execute(
            "DELETE FROM community_use WHERE community = ?1",
            params![community.to_string()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::db::{BlobHold, now_ms};

    const DAY: i64 = 24 * 60 * 60 * 1000;

    fn temp_db() -> (TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        (dir, db)
    }

    fn blob(n: u8) -> BlobHash {
        BlobHash::from_bytes([n; 32])
    }

    /// Gardeners, with a live note naming file `n` of `n` KB for each
    /// `(n, age)`, published `age` days before `now`.
    fn gardeners(db: &Db, now: i64, files: &[(u8, i64)]) -> CommunityId {
        let c = CommunityId::from_bytes([1; 32]);
        for &(n, age) in files {
            let record = format!("r{n}");
            db.conn()
                .execute(
                    "INSERT INTO community_live (id, community, kind, scope, actor, published_ms, seq)
                     VALUES (?1, ?2, 'fixture_note', 'public', 'alice', ?3, ?4)",
                    params![record, c.to_string(), now - age * DAY, i64::from(n)],
                )
                .unwrap();
            db.conn()
                .execute(
                    "INSERT INTO community_media (record, community, blob, size)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![
                        record,
                        c.to_string(),
                        blob(n).to_string(),
                        i64::from(n) * 1000
                    ],
                )
                .unwrap();
        }
        c
    }

    fn blobs(wanted: &[Want]) -> Vec<(BlobHash, Why)> {
        wanted.iter().map(|w| (w.blob, w.why)).collect()
    }

    #[test]
    fn new_posts_are_wanted_once_and_opened_files_again() {
        let (_dir, db) = temp_db();
        let now = now_ms();
        let c = gardeners(&db, now, &[(1, 1), (2, 3), (3, 10)]);
        let since = now - 7 * DAY;
        // The two of the last week, the newest first; not the 10-day-old.
        let wanted = db.distribution_wanted(&c, since, 64).unwrap();
        assert_eq!(
            blobs(&wanted),
            vec![(blob(1), Why::New), (blob(2), Why::New)]
        );

        // File 1 comes, and later goes: it isn't wanted again.
        db.put_blob(&blob(1), BlobHold::community(&c), 1000)
            .unwrap();
        assert_eq!(
            db.note_community_fetched(&c, &blob(1), now).unwrap(),
            Why::New
        );
        assert_eq!(
            blobs(&db.distribution_wanted(&c, since, 64).unwrap()),
            vec![(blob(2), Why::New)]
        );
        db.release_community_file(&c, &blob(1)).unwrap();
        assert_eq!(
            blobs(&db.distribution_wanted(&c, since, 64).unwrap()),
            vec![(blob(2), Why::New)]
        );

        // The owner opens it, and the 10-day-old file: both wanted, first.
        db.note_community_opened(&c, &blob(1), now + 1).unwrap();
        db.note_community_opened(&c, &blob(3), now + 2).unwrap();
        assert_eq!(
            blobs(&db.distribution_wanted(&c, since, 64).unwrap()),
            vec![
                (blob(1), Why::Opened),
                (blob(3), Why::Opened),
                (blob(2), Why::New)
            ]
        );
        // Fetched again, it's not.
        db.put_blob(&blob(1), BlobHold::community(&c), 1000)
            .unwrap();
        assert_eq!(
            db.note_community_fetched(&c, &blob(1), now + 3).unwrap(),
            Why::Opened
        );
        db.release_community_file(&c, &blob(1)).unwrap();
        assert_eq!(
            blobs(&db.distribution_wanted(&c, since, 1).unwrap()),
            vec![(blob(3), Why::Opened)]
        );
    }

    #[test]
    fn turnover_lets_go_of_the_least_lately_used_first_and_never_the_authors() {
        let (_dir, db) = temp_db();
        let now = now_ms();
        let c = gardeners(&db, now, &[(1, 1), (2, 1), (3, 1), (4, 1)]);
        for (n, at) in [(1, now), (2, now + 1), (3, now + 2), (4, now + 3)] {
            db.put_blob(&blob(n), BlobHold::community(&c), 1000)
                .unwrap();
            db.note_community_fetched(&c, &blob(n), at).unwrap();
        }
        // File 1 is served, so 2 is now the least lately used; 4 is the
        // author's own.
        db.note_community_served(&blob(1), now + 10).unwrap();
        let post = osp_proto::ObjectId::from_bytes([9; 32]);
        db.hold_own_post_files(&post, &[blob(4)]).unwrap();
        let order: Vec<BlobHash> = db
            .turnover_order(&c)
            .unwrap()
            .iter()
            .map(|k| k.blob)
            .collect();
        assert_eq!(order, vec![blob(2), blob(3), blob(1)]);

        // What's neither held nor new goes; what's held stays.
        db.release_community_file(&c, &blob(2)).unwrap();
        db.prune_use(now + 8 * DAY, 7 * DAY).unwrap();
        let left: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM community_use", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 3);
    }

    /// Room in order (ADR 0047, amended 2026-12-11): the automatic copies
    /// go before the files the owner opened, each the least lately used
    /// first, and never the author's own: for a wanted file and for a
    /// record. A record's copies go whole, until it has its room.
    #[test]
    fn opened_files_go_after_the_automatic_copies() {
        let (_dir, db) = temp_db();
        let now = now_ms();
        let c = gardeners(&db, now, &[(1, 1), (2, 1), (3, 1), (4, 1)]);
        for (n, at) in [(1, now), (2, now + 1), (3, now + 2), (4, now + 3)] {
            db.put_blob(&blob(n), BlobHold::community(&c), 1000)
                .unwrap();
            db.note_community_fetched(&c, &blob(n), at).unwrap();
        }
        // The owner opened file 1 before the others came: the least
        // lately used, it still goes last. File 4 is the author's own.
        db.note_community_opened(&c, &blob(1), now - 10).unwrap();
        let post = osp_proto::ObjectId::from_bytes([9; 32]);
        db.hold_own_post_files(&post, &[blob(4)]).unwrap();
        let order: Vec<(BlobHash, bool)> = db
            .turnover_order(&c)
            .unwrap()
            .iter()
            .map(|k| (k.blob, k.opened))
            .collect();
        assert_eq!(
            order,
            vec![(blob(2), false), (blob(3), false), (blob(1), true)]
        );

        let release = |need| {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            let gone = crate::db::community_budget::release_copies_in(&tx, &c, need).unwrap();
            tx.commit().unwrap();
            gone
        };
        let gone = release(1500);
        assert_eq!((gone.bytes, gone.count), (2000, 2));
        assert_eq!(
            gone.released,
            vec![(blob(2), Some(now + 1)), (blob(3), Some(now + 2))]
        );
        assert_eq!(gone.files, vec![blob(2), blob(3)]);
        // Then the opened one; the author's own stays.
        let gone = release(5000);
        assert_eq!((gone.bytes, gone.released.len()), (1000, 1));
        assert_eq!(gone.released[0].0, blob(1));
        assert_eq!(db.community_held_bytes(&c).unwrap(), 0);
        assert!(db.turnover_order(&c).unwrap().is_empty());
    }
}
