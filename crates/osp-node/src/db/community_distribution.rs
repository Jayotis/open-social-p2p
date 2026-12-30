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
use iroh::PublicKey;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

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
    /// Who signed its post, for a new post's file not yet tried: the
    /// authors take turns (ADR 0047, amended 2026-12-12). Of a file in
    /// several posts, the signer whose key sorts first.
    pub author: Option<PublicKey>,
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
    /// The owner opened it, and it keeps its place within the opened
    /// files' share of the room: an automatic copy never takes its room
    /// (ADR 0047, amended 2026-12-11, room in order; and 2026-12-12, the
    /// bound). An opened file past that share is an ordinary copy here.
    pub opened: bool,
    /// When the owner last opened it, if it keeps its place. Only that
    /// protects a copy from a file wanted before it (amended 2026-12-11:
    /// what counts as use).
    pub opened_ms: Option<i64>,
    /// A part a stopped fetch left, not a whole copy: `size` is what came
    /// of it, and `used_ms` when bytes were last added (amended
    /// 2026-12-11).
    pub part: bool,
}

/// How a community's room is taken now, in bytes: for `osp-sim`'s hourly
/// room split (ADR 0047, amended 2026-12-12). Records and copies only; the
/// owner's own files sit outside the budget.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomSplit {
    /// The community's share of the budget.
    pub share: u64,
    /// Its records, of every kind.
    pub records: u64,
    /// Of `records`, membership vouchers.
    pub vouchers: u64,
    /// Files the owner opened that keep their place.
    pub opened: u64,
    /// Files the owner opened past the opened files' share: ordinary copies.
    pub opened_past: u64,
    /// Copies the node fetched on its own: new posts', the first fill's.
    pub automatic: u64,
    /// What stopped transfers left, kept for the next try.
    pub parts: u64,
}

/// A `holds` row `h`'s file is held for the community of `u`.
const HELD: &str = "EXISTS (SELECT 1 FROM holds h
                            WHERE h.hash = u.blob AND h.kind = 'community'
                              AND h.post = u.community)";

/// The files the owner opened keep their place within this share of a
/// community's room for media, in percent of its bytes (ADR 0047, amended
/// 2026-12-12: a bound on the files the owner opened).
pub(crate) const OPENED_SHARE_PERCENT: u64 = 50;

/// Of `community`'s copies the owner opened, those that keep their place:
/// the most lately opened first, while their bytes fit in
/// [`OPENED_SHARE_PERCENT`] of `media_room`, the community's room less its
/// records. The first that doesn't fit, and every one opened before it,
/// are ordinary copies, ranked by when they were last used. Nothing goes
/// for it here: a copy goes only when room is needed.
pub(super) fn opened_in_place(
    conn: &rusqlite::Connection,
    community: &str,
    media_room: u64,
) -> Result<std::collections::HashSet<String>> {
    let room = media_room.saturating_mul(OPENED_SHARE_PERCENT) / 100;
    let rows: Vec<(String, i64)> = conn
        .prepare(&format!(
            "SELECT h.hash, b.size FROM holds h JOIN blobs b ON b.hash = h.hash
             JOIN community_use u ON u.community = h.post AND u.blob = h.hash
             WHERE h.kind = 'community' AND h.post = ?1 AND u.why = 'opened' AND {NOT_OWN}
             ORDER BY u.wanted_ms DESC, h.hash"
        ))?
        .query_map(params![community], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut kept = std::collections::HashSet::new();
    let mut bytes = 0u64;
    for (hash, size) in rows {
        bytes = bytes.saturating_add(size.max(0) as u64);
        if bytes > room {
            break;
        }
        kept.insert(hash);
    }
    Ok(kept)
}

/// A community's new posts with their files, from the files of its
/// records published since `?2` (`NEW_SINCE`), by the files' index on that
/// date, to their live rows and records: the work is in proportion to the
/// new posts' files.
///
/// It was read two other ways before, and both gave these rows. From every
/// file the community ever posted, to find in most rounds that none was
/// new (`NEW_FILES_WHOLE`, before ADR 0052). Then from every record
/// published since `?2`, by the records' index on their date
/// (`NEW_FILES_BY_RECORDS`): in proportion to the new posts while a week's
/// records were a few posts, and to a week's talk once replies and
/// reactions were records too (stage 6.5's exploratory round: 40,000
/// engine steps a run at a node holding 2,400 of the last week, 235,000
/// after a flood, five runs a round).
///
/// The same rows: a file's row carries its record's date, written from the
/// record (`community::add_media`), as a live row is its record's
/// (`files_astray`, `live_rows_astray`), and a test reads all three ways
/// and compares.
pub(super) const NEW_FILES: &str = "community_media m INDEXED BY community_media_by_age
     CROSS JOIN community_live l ON l.id = m.record
     CROSS JOIN community_records r ON r.id = m.record";
pub(super) const NEW_SINCE: &str = "m.community = ?1 AND m.published_ms >= ?2
     AND l.published_ms >= ?2";

/// The views are made again with a date on each file's row and the index
/// on it (`COMMUNITY_VIEWS_SCHEMA`): `Db::open` builds them from the
/// records, once, as a database is migrated (ADR 0052, rule 5).
pub(super) const NEW_FILES_STEP: &str = "
    DROP TABLE IF EXISTS community_live; DROP TABLE IF EXISTS community_founding;
    DROP TABLE IF EXISTS community_members; DROP TABLE IF EXISTS community_media;";

/// The same rows read from the community's records published since `?2`,
/// as they were from ADR 0052 until stage 6.5: what the tests hold
/// `NEW_FILES` to.
#[cfg(test)]
pub(super) const NEW_FILES_BY_RECORDS: &str =
    "community_records r INDEXED BY community_records_by_age
     CROSS JOIN community_live l ON l.id = r.id
     CROSS JOIN community_media m ON m.record = l.id";
#[cfg(test)]
pub(super) const NEW_SINCE_BY_RECORDS: &str = "r.community = ?1 AND r.published_ms >= ?2
     AND m.community = ?1 AND l.published_ms >= ?2";

/// The same rows read from the community's files, as they were before
/// ADR 0052: what the tests hold `NEW_FILES` to.
#[cfg(test)]
pub(super) const NEW_FILES_WHOLE: &str = "community_media m
     JOIN community_live l ON l.id = m.record
     JOIN community_records r ON r.id = m.record";
#[cfg(test)]
pub(super) const NEW_SINCE_WHOLE: &str = "m.community = ?1 AND l.published_ms >= ?2";

/// The statements of `distribution_wanted`, for new posts' files never
/// tried and for those tried and failed, reading the posts as `files` and
/// `since` say.
fn wanted_sql(files: &str, since: &str) -> (String, String) {
    let lacked = format!(
        "FROM {files}
         LEFT JOIN community_failed x ON x.community = m.community AND x.blob = m.blob
         WHERE {since}
           AND NOT EXISTS (SELECT 1 FROM holds h
                           WHERE h.hash = m.blob AND h.kind = 'community'
                             AND h.post = m.community)
           AND NOT EXISTS (SELECT 1 FROM community_use u
                           WHERE u.community = m.community AND u.blob = m.blob)"
    );
    let untried = format!(
        "SELECT blob, size, published, author FROM (
             SELECT blob, size, published, author,
                    ROW_NUMBER() OVER (PARTITION BY author
                                       ORDER BY published DESC, blob) AS turn
             FROM (SELECT m.blob AS blob, MAX(m.size) AS size,
                          MAX(l.published_ms) AS published, MIN(l.actor) AS author
                   {lacked}
                     AND x.blob IS NULL
                   GROUP BY m.blob))
         ORDER BY turn, author <= ?4, author, blob LIMIT ?3"
    );
    let tried = format!(
        "SELECT m.blob, MAX(m.size), MAX(l.published_ms),
                MAX(x.first_ms), MAX(x.last_ms) AS last, MAX(x.fails) {lacked}
           AND x.blob IS NOT NULL
         GROUP BY m.blob ORDER BY last, m.blob LIMIT ?3"
    );
    (untried, tried)
}

impl Db {
    /// The files the owner opened in `community` since the node last had
    /// them, that it doesn't hold for it, the earliest opened first, at
    /// most `limit`: the first of the files it wants
    /// (`distribution_wanted`), and those it may ask its peers about
    /// (`community_opened`).
    pub(crate) fn opened_wants(&self, community: &CommunityId, limit: usize) -> Result<Vec<Want>> {
        let conn = self.conn();
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let opened = format!(
            "SELECT u.blob, MAX(m.size), u.wanted_ms
             FROM community_use u INDEXED BY community_use_opened
             CROSS JOIN community_media m ON m.community = u.community AND m.blob = u.blob
             WHERE u.community = ?1 AND u.why = 'opened'
               AND (u.fetched_ms IS NULL OR u.fetched_ms < u.wanted_ms)
               AND NOT {HELD}
             GROUP BY u.blob ORDER BY u.wanted_ms LIMIT ?2"
        );
        let rows: Vec<(String, i64, i64)> = conn
            .prepare_cached(&opened)?
            .query_map(params![community.to_string(), limit], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(blob, size, since)| {
                Ok(Want {
                    blob: blob.parse()?,
                    size: size.max(0) as u64,
                    why: Why::Opened,
                    since_ms: since,
                    failed: None,
                    author: None,
                })
            })
            .collect()
    }

    /// The files `community` wants: those its owner opened since the node
    /// last had them, the earliest opened first, failed or not; then those
    /// of live posts published since `new_since` that it never had, the
    /// newest first, those it tried and failed to fetch after them, the
    /// one tried longest ago first (ADR 0047, part F). None it holds. At
    /// most `limit` opened, and after those at most as many again untried
    /// and failed each as `limit` leaves.
    ///
    /// The untried come with their authors in turn (amended 2026-12-12):
    /// each author's newest, then each one's second newest, and so on, the
    /// authors whose keys sort after `after` first, then the rest from the
    /// first key, so the turns go on round after round. One author's many
    /// new files neither fill the `limit` nor come before the others'.
    pub(crate) fn distribution_wanted(
        &self,
        community: &CommunityId,
        new_since: i64,
        limit: usize,
        after: Option<&PublicKey>,
    ) -> Result<Vec<Want>> {
        let mut out = self.opened_wants(community, limit)?;
        let conn = self.conn();
        let c = community.to_string();
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let left = limit.saturating_sub(out.len() as i64);
        let (untried, tried) = wanted_sql(NEW_FILES, NEW_SINCE);
        let after = after.map(|a| a.to_string()).unwrap_or_default();
        let rows: Vec<(String, i64, i64, String)> = conn
            .prepare_cached(&untried)?
            .query_map(params![c, new_since, left, after], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        for (blob, size, since, author) in rows {
            out.push(Want {
                blob: blob.parse()?,
                size: size.max(0) as u64,
                why: Why::New,
                since_ms: since,
                failed: None,
                author: author.parse().ok(),
            });
        }
        type Row = (String, i64, i64, i64, i64, i64);
        let rows: Vec<Row> = conn
            .prepare_cached(&tried)?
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
                author: None,
            });
        }
        Ok(out)
    }

    /// `community`'s copies by kind, with `media_room` its room less its
    /// records, and its vouchers' bytes: the parts of a [`RoomSplit`] the
    /// database knows. Read only.
    pub(crate) fn room_split(&self, community: &CommunityId, media_room: u64) -> Result<RoomSplit> {
        let conn = self.conn();
        let c = community.to_string();
        let in_place = opened_in_place(&conn, &c, media_room)?;
        let rows: Vec<(String, i64, bool)> = conn
            .prepare(&format!(
                "SELECT h.hash, b.size, COALESCE(u.why = 'opened', 0)
                 FROM holds h JOIN blobs b ON b.hash = h.hash
                 LEFT JOIN community_use u ON u.community = h.post AND u.blob = h.hash
                 WHERE h.kind = 'community' AND h.post = ?1 AND {NOT_OWN}"
            ))?
            .query_map(params![c], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut split = RoomSplit::default();
        for (hash, size, opened) in rows {
            let size = size.max(0) as u64;
            if in_place.contains(&hash) {
                split.opened += size;
            } else if opened {
                split.opened_past += size;
            } else {
                split.automatic += size;
            }
        }
        split.vouchers = conn
            .query_row(
                "SELECT COALESCE(SUM(bytes), 0) FROM community_records
             WHERE community = ?1 AND kind = 'membership_voucher'",
                params![c],
                |r| r.get::<_, i64>(0),
            )?
            .max(0) as u64;
        Ok(split)
    }

    /// The files held for `community` that turnover may let go: the
    /// automatic copies before the files the owner opened that keep their
    /// place (ADR 0047, amended 2026-12-11), each the least lately used
    /// first, then the oldest to come, at random among equals. None of the
    /// author's own. Only the opened files within their share of
    /// `media_room`, the community's room less its records, keep their
    /// place; the rest rank with the automatic copies (amended 2026-12-12,
    /// [`opened_in_place`]).
    pub(crate) fn turnover_order(
        &self,
        community: &CommunityId,
        media_room: u64,
    ) -> Result<Vec<Kept>> {
        let conn = self.conn();
        let c = community.to_string();
        let in_place = opened_in_place(&conn, &c, media_room)?;
        let sql = format!(
            "SELECT b.hash, b.size, u.used_ms, u.wanted_ms
             FROM holds h JOIN blobs b ON b.hash = h.hash
             LEFT JOIN community_use u ON u.community = h.post AND u.blob = h.hash
             WHERE h.kind = 'community' AND h.post = ?1 AND {NOT_OWN}
             ORDER BY COALESCE(u.used_ms, 0), COALESCE(u.fetched_ms, 0), random()"
        );
        type Row = (String, i64, Option<i64>, Option<i64>);
        let rows: Vec<Row> = conn
            .prepare(&sql)?
            .query_map(params![c], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut kept = rows
            .into_iter()
            .map(|(blob, size, used_ms, wanted_ms)| {
                let opened = in_place.contains(&blob);
                Ok(Kept {
                    blob: blob.parse()?,
                    size: size.max(0) as u64,
                    used_ms,
                    opened,
                    opened_ms: wanted_ms.filter(|_| opened),
                    part: false,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        // Stable: each group keeps the least lately used first.
        kept.sort_by_key(|k| k.opened);
        Ok(kept)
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
    /// until it's here, and used now if it is. Opened here, it counts as
    /// had now, so once it goes it's wanted again only if she opens it
    /// again. Only tests and `osp-sim` open files until the app reads
    /// communities (stage 6, 6.4 and 6.6).
    #[cfg(any(test, feature = "community-fixtures"))]
    pub(crate) fn note_community_opened(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO community_use (community, blob, why, wanted_ms, fetched_ms, used_ms)
             VALUES (?1, ?2, 'opened', ?3,
                     CASE WHEN EXISTS (SELECT 1 FROM holds h
                                       WHERE h.hash = ?2 AND h.kind = 'community'
                                         AND h.post = ?1)
                          THEN ?3 END,
                     ?3)
             ON CONFLICT (community, blob)
             DO UPDATE SET why = 'opened', wanted_ms = excluded.wanted_ms,
                           fetched_ms = COALESCE(excluded.fetched_ms, fetched_ms),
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
            crate::db::community::record_of_live_row(&db.conn(), &record);
            db.conn()
                .execute(
                    "INSERT INTO community_media (record, community, blob, size, published_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        record,
                        c.to_string(),
                        blob(n).to_string(),
                        i64::from(n) * 1000,
                        now - age * DAY
                    ],
                )
                .unwrap();
        }
        c
    }

    /// New posts' files read from the files of the records published since
    /// then (`NEW_FILES`) are those read from every file the community
    /// posted (`NEW_FILES_WHOLE`, how it was before ADR 0052) and those
    /// read from every record published since then
    /// (`NEW_FILES_BY_RECORDS`, how it was until stage 6.5): the same rows
    /// in the same order, for the files never tried, those tried and
    /// failed, and those recovery may ask about. Over 20 sets of rows made at
    /// random: two communities' posts and vouchers of the last 20 days,
    /// some deleted, sharing files with each other and across the two,
    /// with files held, opened, failed and asked about among them.
    #[test]
    fn new_posts_files_read_from_their_records_are_those_read_from_all_the_files() {
        use crate::db::{
            community::{Draw, all_rows},
            community_announce::recovery_sql,
        };
        let now = 400 * DAY;
        let communities = ["c1", "c2"];
        for seed in 1..=20 {
            let (_dir, db) = temp_db();
            let conn = db.conn();
            let mut draw = Draw(seed);
            for n in 0..150 {
                let id = format!("r{n}");
                let c = communities[draw.below(2) as usize];
                let actor = format!("a{}", draw.below(5));
                let published = now - draw.below(20 * DAY as u64) as i64;
                let received = published + draw.below(2 * DAY as u64) as i64;
                let (kind, scope) = if draw.one_in(8) {
                    ("membership_voucher", "membership")
                } else {
                    ("fixture_note", "content")
                };
                conn.execute(
                    "INSERT INTO community_records
                         (id, seq, community, kind, scope, actor, published_ms, received_ms,
                          signed, bytes)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, '', ?9)",
                    params![id, n, c, kind, scope, actor, published, received, n],
                )
                .unwrap();
                // A record with no live row is a deleted one: it has no
                // files either.
                if draw.one_in(8) {
                    continue;
                }
                conn.execute(
                    "INSERT INTO community_live
                         (id, community, kind, scope, actor, published_ms, seq)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![id, c, kind, scope, actor, published, n],
                )
                .unwrap();
                for _ in 0..draw.below(4) {
                    conn.execute(
                        "INSERT OR IGNORE INTO community_media
                             (record, community, blob, size, published_ms)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            id,
                            c,
                            format!("b{}", draw.below(60)),
                            draw.below(5000) as i64,
                            published
                        ],
                    )
                    .unwrap();
                }
            }
            for c in communities {
                for b in 0..60 {
                    let blob = format!("b{b}");
                    if draw.one_in(5) {
                        conn.execute(
                            "INSERT INTO holds (hash, kind, post, added_ms)
                             VALUES (?1, 'community', ?2, 0)",
                            params![blob, c],
                        )
                        .unwrap();
                    }
                    if draw.one_in(6) {
                        conn.execute(
                            "INSERT INTO community_use (community, blob, why, wanted_ms)
                             VALUES (?1, ?2, ?3, ?4)",
                            params![c, blob, ["opened", "fill"][draw.below(2) as usize], b],
                        )
                        .unwrap();
                    }
                    if draw.one_in(4) {
                        conn.execute(
                            "INSERT INTO community_failed (community, blob, first_ms, last_ms, fails)
                             VALUES (?1, ?2, ?3, ?4, 1)",
                            params![c, blob, b, draw.below(1000) as i64],
                        )
                        .unwrap();
                    }
                    if draw.one_in(4) {
                        conn.execute(
                            "INSERT INTO community_recovery_asks
                                 (community, blob, peer, asks, last_ms)
                             VALUES (?1, ?2, 'p', 1, 0)",
                            params![c, blob],
                        )
                        .unwrap();
                    }
                }
            }
            let (untried, tried) = wanted_sql(NEW_FILES, NEW_SINCE);
            let recovery = recovery_sql(NEW_FILES, NEW_SINCE);
            // The two ways they were read before.
            let before = [
                (NEW_FILES_WHOLE, NEW_SINCE_WHOLE),
                (NEW_FILES_BY_RECORDS, NEW_SINCE_BY_RECORDS),
            ]
            .map(|(files, since)| (wanted_sql(files, since), recovery_sql(files, since)));
            let mut found = 0;
            for c in communities {
                for since in [now - 30 * DAY, now - 7 * DAY, now - 2 * DAY, now + 1] {
                    for limit in [4, 1000] {
                        for after in ["", "a2"] {
                            let rows = all_rows(&conn, &untried, params![c, since, limit, after]);
                            for (way, ((untried_before, _), _)) in before.iter().enumerate() {
                                assert_eq!(
                                    rows,
                                    all_rows(
                                        &conn,
                                        untried_before,
                                        params![c, since, limit, after]
                                    ),
                                    "untried, way {way}, seed {seed}, {c}, since {since}, {limit}, {after:?}"
                                );
                            }
                            found += rows.len();
                        }
                        let rows = all_rows(&conn, &tried, params![c, since, limit]);
                        for (way, ((_, tried_before), _)) in before.iter().enumerate() {
                            assert_eq!(
                                rows,
                                all_rows(&conn, tried_before, params![c, since, limit]),
                                "tried, way {way}, seed {seed}, {c}, since {since}, {limit}"
                            );
                        }
                        found += rows.len();
                        for by in [now - 19 * DAY, now - 5 * DAY, now + 3 * DAY] {
                            let rows = all_rows(&conn, &recovery, params![c, since, by, limit]);
                            for (way, (_, recovery_before)) in before.iter().enumerate() {
                                assert_eq!(
                                    rows,
                                    all_rows(&conn, recovery_before, params![c, since, by, limit]),
                                    "recovery, way {way}, seed {seed}, {c}, since {since}, by {by}, {limit}"
                                );
                            }
                            found += rows.len();
                        }
                    }
                }
            }
            // The comparison is of something: hundreds of rows a seed.
            assert!(found > 300, "seed {seed} gave {found} rows");
        }
    }

    /// A week's talk costs the statements for new posts' files nothing
    /// (ADR 0052, rule 2). A community's 40 posts of the last week with a
    /// file each, some held and some tried and failed, beside 200 replies
    /// of that week and beside 20,000: the statements give the same rows
    /// and take the same engine steps. The way they were read until stage
    /// 6.5, from the week's records, gives those rows too and takes over
    /// twenty times the steps on the larger (some 12 a reply): the count
    /// does measure what the exploratory round found.
    #[test]
    fn a_weeks_talk_costs_the_new_files_statements_nothing() {
        use crate::db::{community::all_rows, community_announce::recovery_sql};
        let now = 400 * DAY;
        let since = now - 7 * DAY;
        let c = "c1";
        // The statements as the node runs them, and as it ran them before.
        let ways = [
            (NEW_FILES, NEW_SINCE),
            (NEW_FILES_BY_RECORDS, NEW_SINCE_BY_RECORDS),
        ]
        .map(|(files, since)| {
            let (untried, tried) = wanted_sql(files, since);
            [untried, tried, recovery_sql(files, since)]
        });
        // What each statement gave and the steps it took, with `replies`
        // of the last week held.
        type Rows = Vec<Vec<rusqlite::types::Value>>;
        let measured = |replies: i64| -> Vec<(Rows, u64)> {
            let (_dir, db) = temp_db();
            {
                let conn = db.conn();
                let mut draw = crate::db::community::Draw(7);
                let record = |n: i64, kind: &str, scope: &str, actor: &str, at: i64| {
                    let id = format!("r{n}");
                    conn.execute(
                        "INSERT INTO community_records
                             (id, seq, community, kind, scope, actor, published_ms, received_ms,
                              signed, bytes)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, '', 300)",
                        params![id, n, c, kind, scope, actor, at],
                    )
                    .unwrap();
                    conn.execute(
                        "INSERT INTO community_live
                             (id, community, kind, scope, actor, published_ms, seq)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![id, c, kind, scope, actor, at, n],
                    )
                    .unwrap();
                    id
                };
                conn.execute_batch("BEGIN").unwrap();
                for n in 0..40 {
                    let at = since + draw.below(7 * DAY as u64) as i64;
                    let actor = format!("a{}", n % 5);
                    let id = record(n, "fixture_note", "content", &actor, at);
                    let blob = format!("b{n}");
                    conn.execute(
                        "INSERT INTO community_media (record, community, blob, size, published_ms)
                         VALUES (?1, ?2, ?3, 1000, ?4)",
                        params![id, c, blob, at],
                    )
                    .unwrap();
                    if n % 4 == 0 {
                        conn.execute(
                            "INSERT INTO holds (hash, kind, post, added_ms)
                             VALUES (?1, 'community', ?2, 0)",
                            params![blob, c],
                        )
                        .unwrap();
                    } else if n % 4 == 1 {
                        conn.execute(
                            "INSERT INTO community_failed (community, blob, first_ms, last_ms, fails)
                             VALUES (?1, ?2, ?3, ?3, 1)",
                            params![c, blob, at],
                        )
                        .unwrap();
                    }
                }
                for n in 0..replies {
                    let at = since + draw.below(7 * DAY as u64) as i64;
                    let actor = format!("a{}", draw.below(50));
                    record(40 + n, "fixture_reply", "discussion", &actor, at);
                }
                conn.execute_batch("COMMIT").unwrap();
            }
            db.count_statements(true).unwrap();
            let mut out = Vec::new();
            for way in &ways {
                for (sql, args) in [
                    (&way[0], params![c, since, 64, ""]),
                    (&way[1], params![c, since, 64]),
                    (&way[2], params![c, since, now, 64]),
                ] {
                    let rows = all_rows(&db.conn(), sql, args);
                    // The one statement run since the last was taken.
                    let cost = db.take_statements();
                    assert_eq!(cost.len(), 1, "{cost:?}");
                    out.push((rows, cost.values().map(|c| c.steps).sum()));
                }
            }
            db.count_statements(false).unwrap();
            out
        };
        let (few, many) = (measured(200), measured(20_000));
        for (n, name) in ["untried", "tried", "recovery"].iter().enumerate() {
            let (rows, steps) = &few[n];
            assert!(!rows.is_empty(), "{name} gave nothing to compare");
            // The same rows whatever the talk, and either way of reading.
            for other in [&many[n], &few[n + 3], &many[n + 3]] {
                assert_eq!(rows, &other.0, "{name}");
            }
            assert_eq!(
                *steps, many[n].1,
                "{name} took more steps beside 20,000 replies than beside 200"
            );
            // The earlier way reads each of the week's records.
            assert!(
                many[n + 3].1 > 20 * steps,
                "{name}, read from the week's records, took {} steps beside 20,000 replies, \
                 against {steps} from the files",
                many[n + 3].1
            );
        }
    }

    /// Not run with the suite: a measurement on a home a run left, asked
    /// for with `--ignored`.
    ///
    /// `OSP_SAVED_HOME` names a **copy** of a node's home: its database
    /// is opened here, which brings it up to this build, and that is
    /// timed. `OSP_SAVED_HOME_AT_MS` is the test time the home was left
    /// at. For each community the node subscribes to, the three
    /// statements are run as the node runs them and in the two forms
    /// they had before, over the dates and limits below: every form
    /// must give the same rows in the same order. Then each form's
    /// engine steps are counted for the week the node asks about, and
    /// printed.
    #[test]
    #[ignore = "a measurement on a copy of a saved home: OSP_SAVED_HOME, OSP_SAVED_HOME_AT_MS"]
    fn on_a_saved_home_the_new_files_statements_give_the_rows_they_gave_before() {
        use crate::db::{community::all_rows, community_announce::recovery_sql};
        let home = std::env::var("OSP_SAVED_HOME").expect("OSP_SAVED_HOME: a copy of a home");
        let now: i64 = std::env::var("OSP_SAVED_HOME_AT_MS")
            .expect("OSP_SAVED_HOME_AT_MS: the time the home was left at")
            .parse()
            .unwrap();
        let path = std::path::Path::new(&home).join("osp.db");
        let began = std::time::Instant::now();
        let db = Db::open(&path).unwrap();
        println!("opened in {:.1} s", began.elapsed().as_secs_f64());
        let names = [
            "as the node runs them",
            "from the week's records",
            "from every file",
        ];
        let ways = [
            (NEW_FILES, NEW_SINCE),
            (NEW_FILES_BY_RECORDS, NEW_SINCE_BY_RECORDS),
            (NEW_FILES_WHOLE, NEW_SINCE_WHOLE),
        ]
        .map(|(files, since)| {
            let (untried, tried) = wanted_sql(files, since);
            [untried, tried, recovery_sql(files, since)]
        });
        let text = |sql: &str, community: &str| -> Vec<String> {
            let conn = db.conn();
            let mut stmt = conn.prepare(sql).unwrap();
            stmt.query_map(params![community], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let communities = text(
            "SELECT community FROM community_subscriptions WHERE ?1 = ?1 ORDER BY community",
            "",
        );
        assert!(!communities.is_empty(), "the home subscribes to nothing");
        for c in &communities {
            // An author to take the turns from, as a round after the
            // first does.
            let authors = text(
                "SELECT DISTINCT actor FROM community_live WHERE community = ?1 ORDER BY actor",
                c,
            );
            let middle = authors.get(authors.len() / 2).cloned().unwrap_or_default();
            let mut compared = 0;
            let mut rows_given = 0;
            for since in [now - 30 * DAY, now - 7 * DAY, now - 2 * DAY, now + 1] {
                for limit in [4, 64, 1000] {
                    for after in ["", middle.as_str()] {
                        let rows =
                            all_rows(&db.conn(), &ways[0][0], params![c, since, limit, after]);
                        for (way, name) in names.iter().enumerate().skip(1) {
                            assert_eq!(
                                rows,
                                all_rows(
                                    &db.conn(),
                                    &ways[way][0],
                                    params![c, since, limit, after]
                                ),
                                "untried, {name}: {c}, since {since}, {limit}, {after:?}"
                            );
                        }
                        compared += 1;
                        rows_given += rows.len();
                    }
                    let rows = all_rows(&db.conn(), &ways[0][1], params![c, since, limit]);
                    for (way, name) in names.iter().enumerate().skip(1) {
                        assert_eq!(
                            rows,
                            all_rows(&db.conn(), &ways[way][1], params![c, since, limit]),
                            "tried, {name}: {c}, since {since}, {limit}"
                        );
                    }
                    compared += 1;
                    rows_given += rows.len();
                    for by in [now - 5 * DAY, now, now + 3 * DAY] {
                        let rows = all_rows(&db.conn(), &ways[0][2], params![c, since, by, limit]);
                        for (way, name) in names.iter().enumerate().skip(1) {
                            assert_eq!(
                                rows,
                                all_rows(&db.conn(), &ways[way][2], params![c, since, by, limit]),
                                "recovery, {name}: {c}, since {since}, by {by}, {limit}"
                            );
                        }
                        compared += 1;
                        rows_given += rows.len();
                    }
                }
            }
            let count = |sql: &str| -> i64 {
                db.conn()
                    .query_row(sql, params![c, now - 7 * DAY], |r| r.get(0))
                    .unwrap()
            };
            println!(
                "{c}: {} records of the last week, {} of them replies, {} files of the week's posts; \
                 {compared} comparisons, {rows_given} rows, every form the same",
                count(
                    "SELECT COUNT(*) FROM community_records WHERE community = ?1 AND published_ms >= ?2"
                ),
                count(
                    "SELECT COUNT(*) FROM community_records
                     WHERE community = ?1 AND published_ms >= ?2 AND scope IS 'discussion'"
                ),
                count(
                    "SELECT COUNT(*) FROM community_media WHERE community = ?1 AND published_ms >= ?2"
                ),
            );
            // The steps of each form, for the week the node asks about.
            let since = now - 7 * DAY;
            db.count_statements(true).unwrap();
            for (way, name) in names.iter().enumerate() {
                let mut steps = Vec::new();
                for (sql, args) in [
                    (&ways[way][0], params![c, since, 64, ""]),
                    (&ways[way][1], params![c, since, 64]),
                    (&ways[way][2], params![c, since, now, 64]),
                ] {
                    let rows = all_rows(&db.conn(), sql, args);
                    let cost = db.take_statements();
                    assert_eq!(cost.len(), 1, "{cost:?}");
                    let cost = cost.values().next().unwrap();
                    steps.push(format!("{} steps, {} rows", cost.steps, rows.len()));
                }
                println!(
                    "  {name}: untried {}; tried {}; recovery {}",
                    steps[0], steps[1], steps[2]
                );
            }
            db.count_statements(false).unwrap();
        }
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
        let wanted = db.distribution_wanted(&c, since, 64, None).unwrap();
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
            blobs(&db.distribution_wanted(&c, since, 64, None).unwrap()),
            vec![(blob(2), Why::New)]
        );
        db.release_community_file(&c, &blob(1)).unwrap();
        assert_eq!(
            blobs(&db.distribution_wanted(&c, since, 64, None).unwrap()),
            vec![(blob(2), Why::New)]
        );

        // The owner opens it, and the 10-day-old file: both wanted, first.
        db.note_community_opened(&c, &blob(1), now + 1).unwrap();
        db.note_community_opened(&c, &blob(3), now + 2).unwrap();
        assert_eq!(
            blobs(&db.distribution_wanted(&c, since, 64, None).unwrap()),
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
            blobs(&db.distribution_wanted(&c, since, 1, None).unwrap()),
            vec![(blob(3), Why::Opened)]
        );

        // Opened while it's here, then let go: not wanted until she opens
        // it again.
        db.put_blob(&blob(1), BlobHold::community(&c), 1000)
            .unwrap();
        db.note_community_fetched(&c, &blob(1), now + 4).unwrap();
        db.note_community_opened(&c, &blob(1), now + 5).unwrap();
        db.release_community_file(&c, &blob(1)).unwrap();
        assert_eq!(
            blobs(&db.distribution_wanted(&c, since, 64, None).unwrap()),
            vec![(blob(3), Why::Opened), (blob(2), Why::New)]
        );
        db.note_community_opened(&c, &blob(1), now + 6).unwrap();
        assert_eq!(
            blobs(&db.distribution_wanted(&c, since, 64, None).unwrap())[..2],
            [(blob(3), Why::Opened), (blob(1), Why::Opened)]
        );
    }

    /// `author`'s live note in `c` naming file `n`, published at
    /// `published_ms`.
    fn post_by(db: &Db, c: &CommunityId, n: u8, author: &PublicKey, published_ms: i64) -> BlobHash {
        let record = format!("r{n}");
        db.conn()
            .execute(
                "INSERT INTO community_live (id, community, kind, scope, actor, published_ms, seq)
                 VALUES (?1, ?2, 'fixture_note', 'public', ?3, ?4, ?5)",
                params![
                    record,
                    c.to_string(),
                    author.to_string(),
                    published_ms,
                    i64::from(n)
                ],
            )
            .unwrap();
        crate::db::community::record_of_live_row(&db.conn(), &record);
        db.conn()
            .execute(
                "INSERT INTO community_media (record, community, blob, size, published_ms)
                 VALUES (?1, ?2, ?3, 1000, ?4)",
                params![record, c.to_string(), blob(n).to_string(), published_ms],
            )
            .unwrap();
        blob(n)
    }

    /// Authors in turn (amended 2026-12-12): each author's newest new
    /// file, then each one's next, the authors whose keys sort after the
    /// last turn's first. Tom's ten files, the newest of all, neither come
    /// first nor fill a small limit.
    #[test]
    fn new_posts_come_with_their_authors_in_turn() {
        let (_dir, db) = temp_db();
        let now = now_ms();
        let c = CommunityId::from_bytes([1; 32]);
        let mut keys: Vec<PublicKey> = (1..=3u8)
            .map(|n| iroh::SecretKey::from_bytes(&[n; 32]).public())
            .collect();
        keys.sort_by_key(|k| k.to_string());
        let (a, b, tom) = (keys[0], keys[1], keys[2]);
        const MIN: i64 = 60 * 1000;
        let a1 = post_by(&db, &c, 1, &a, now - 50 * MIN);
        let a2 = post_by(&db, &c, 2, &a, now - 40 * MIN);
        let b1 = post_by(&db, &c, 3, &b, now - 45 * MIN);
        let b2 = post_by(&db, &c, 4, &b, now - 35 * MIN);
        let toms: Vec<BlobHash> = (0..10u8)
            .map(|i| post_by(&db, &c, 10 + i, &tom, now - 10 * MIN + i64::from(i)))
            .collect();
        let since = now - 7 * DAY;
        let order = |after: Option<&PublicKey>, limit: usize| -> Vec<BlobHash> {
            db.distribution_wanted(&c, since, limit, after)
                .unwrap()
                .iter()
                .map(|w| w.blob)
                .collect()
        };
        assert_eq!(
            order(None, 64)[..7],
            [a2, b2, toms[9], a1, b1, toms[8], toms[7]]
        );
        assert_eq!(order(None, 64).len(), 14);
        // The last turn was a's: b's comes next, then Tom's, then a's.
        assert_eq!(order(Some(&a), 64)[..3], [b2, toms[9], a2]);
        // Tom's turn last, the turns start again from the first key.
        assert_eq!(order(Some(&tom), 64)[..3], [a2, b2, toms[9]]);
        assert_eq!(order(None, 4), [a2, b2, toms[9], a1]);
        let first = db.distribution_wanted(&c, since, 1, None).unwrap();
        assert_eq!(first[0].author, Some(a));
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
        db.hold_own_post_files(&post, &c, &[blob(4)]).unwrap();
        let order: Vec<BlobHash> = db
            .turnover_order(&c, u64::MAX)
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
        db.hold_own_post_files(&post, &c, &[blob(4)]).unwrap();
        let order: Vec<(BlobHash, bool)> = db
            .turnover_order(&c, u64::MAX)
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
            let gone =
                crate::db::community_budget::release_copies_in(&tx, &c, need, u64::MAX, false)
                    .unwrap();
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
        assert!(db.turnover_order(&c, u64::MAX).unwrap().is_empty());
    }

    /// The bound on the files the owner opened (ADR 0047, amended
    /// 2026-12-12): the most lately opened keep their place while their
    /// bytes fit in half the room for media; the rest rank with the
    /// automatic copies, by when they were last used. Counted in bytes, not
    /// files; opening again gives a place back; the half shrinks with the
    /// room; losing a place deletes nothing.
    #[test]
    fn opened_files_keep_their_place_only_within_half_the_room() {
        let (_dir, db) = temp_db();
        let now = now_ms();
        // File n is n KB.
        let c = gardeners(&db, now, &[(1, 1), (2, 1), (3, 1), (4, 1), (5, 1), (6, 1)]);
        for n in 1..=6u8 {
            db.put_blob(&blob(n), BlobHold::community(&c), u64::from(n) * 1000)
                .unwrap();
            db.note_community_fetched(&c, &blob(n), now + i64::from(n))
                .unwrap();
        }
        // Kim opens files 1, 2 and 3, in that order.
        for (n, at) in [(1, 10), (2, 20), (3, 30)] {
            db.note_community_opened(&c, &blob(n), now + at).unwrap();
        }
        let order = |room: u64| -> Vec<(u8, bool, bool)> {
            db.turnover_order(&c, room)
                .unwrap()
                .iter()
                .map(|k| (k.blob.as_bytes()[0], k.opened, k.opened_ms.is_some()))
                .collect()
        };
        // Half of 10 KB: files 3 and 2, the most lately opened, are 5 KB;
        // file 1, opened first, is past it and goes with the automatic
        // copies, by its last use.
        assert_eq!(
            order(10_000),
            vec![
                (4, false, false),
                (5, false, false),
                (6, false, false),
                (1, false, false),
                (2, true, true),
                (3, true, true),
            ]
        );
        // Bytes, not files: in 4 KB, file 3 (3 KB) keeps its place, and
        // file 2 (2 KB) doesn't fit beside it.
        assert_eq!(
            order(8_000).iter().filter(|(_, opened, _)| *opened).count(),
            1
        );
        // Opened again, file 1 keeps its place, and file 2 loses its.
        db.note_community_opened(&c, &blob(1), now + 40).unwrap();
        assert_eq!(
            order(10_000),
            vec![
                (4, false, false),
                (5, false, false),
                (6, false, false),
                (2, false, false),
                (3, true, true),
                (1, true, true),
            ]
        );
        // As the records grow, the half shrinks: with 6 KB of room, only
        // file 1, the most lately opened, fits in its 3 KB.
        let in_place: Vec<u8> = order(6_000)
            .iter()
            .filter(|(_, opened, _)| *opened)
            .map(|(n, _, _)| *n)
            .collect();
        assert_eq!(in_place, vec![1]);
        // Losing a place deletes nothing.
        assert_eq!(db.community_held_bytes(&c).unwrap(), 21_000);

        // A record's copies go in the same order.
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        let gone =
            crate::db::community_budget::release_copies_in(&tx, &c, 16_000, 10_000, false).unwrap();
        tx.commit().unwrap();
        drop(conn);
        let released: Vec<u8> = gone.released.iter().map(|(b, _)| b.as_bytes()[0]).collect();
        assert_eq!(released, vec![4, 5, 6, 2]);
        assert_eq!(db.community_held_bytes(&c).unwrap(), 4_000);
    }
}
