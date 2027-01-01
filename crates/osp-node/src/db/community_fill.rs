//! A newcomer's first fill (ADR 0047, amended 2026-12-10, stage 4 item 6):
//! what Kim's node asked its peers about a community's files once, as it
//! subscribed, and how the fill ended.
//!
//! `community_fill` has a row a subscription, from its first activation
//! until it ends; a fill that ended stays, so it never starts again for
//! that subscription. Unsubscribing removes it, so subscribing again later
//! starts a new one. `community_fill_answers` keeps what each peer asked
//! said of each file: hints, not counts. Both outlast restarts.
//!
//! The files a fill is about are those of the community's live records
//! that the node doesn't hold for it, never had and wasn't asked for by its
//! owner (no `community_use` row, but a fill's pick that hasn't come), and
//! that aren't a new post's: the first spread fetches those anyway.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::Db;

/// How a first fill ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillEnd {
    /// A file it found didn't fit the community's share.
    Full,
    /// Every file was asked about of enough peers, and nothing it found
    /// is left to fetch.
    Covered,
    /// Its time online ran out.
    Deadline,
}

impl FillEnd {
    fn as_str(self) -> &'static str {
        match self {
            FillEnd::Full => "full",
            FillEnd::Covered => "covered",
            FillEnd::Deadline => "deadline",
        }
    }
}

/// A file the fill found, to fetch: those fewest peers hold first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FillWant {
    pub blob: BlobHash,
    pub size: u64,
    /// The peers asked that said they hold it.
    pub holders: usize,
}

/// What a fill knew of its files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Coverage {
    /// Files asked of enough peers, and of those, the ones none of them
    /// held and the ones one held.
    pub known: usize,
    pub held_by_none: usize,
    pub held_by_one: usize,
    /// Files of the fill asked of too few peers, or of none.
    pub unknown: usize,
}

/// The fill's condition on a file `f` (columns `community` and `blob`),
/// with `?{new}` the earliest publishing time of a new post.
fn eligible(new: usize) -> String {
    format!(
        "NOT EXISTS (SELECT 1 FROM holds h
                     WHERE h.hash = f.blob AND h.kind = 'community' AND h.post = f.community)
         AND NOT EXISTS (SELECT 1 FROM community_use u
                         WHERE u.community = f.community AND u.blob = f.blob
                           AND NOT (u.why = 'fill' AND u.fetched_ms IS NULL))
         AND NOT EXISTS (SELECT 1 FROM community_media m
                         JOIN community_live l ON l.id = m.record
                         WHERE m.community = f.community AND m.blob = f.blob
                           AND l.published_ms >= ?{new})"
    )
}

/// The answers about `f`'s file.
const ANSWERS: &str = "(SELECT COUNT(*) FROM community_fill_answers a
                        WHERE a.community = f.community AND a.blob = f.blob)";

impl Db {
    /// Begins `community`'s first fill at `now`, with the node's online
    /// time `online_ms`, unless this subscription had one. True if it
    /// began.
    pub(crate) fn begin_fill(
        &self,
        community: &CommunityId,
        now: i64,
        online_ms: i64,
    ) -> Result<bool> {
        Ok(self.conn().execute(
            "INSERT OR IGNORE INTO community_fill (community, began_ms, online_ms)
             VALUES (?1, ?2, ?3)",
            params![community.to_string(), now, online_ms],
        )? > 0)
    }

    /// The node's online time as `community`'s fill began, if it hasn't
    /// ended.
    pub(crate) fn open_fill(&self, community: &CommunityId) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT online_ms FROM community_fill
                 WHERE community = ?1 AND ended_ms IS NULL",
                params![community.to_string()],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Notes that a peer's list of `community`'s posts was read to its end
    /// at `now`, if no list was before during its open fill: until then,
    /// files may be missing that the fill hasn't seen.
    pub(crate) fn fill_posts_listed(&self, community: &CommunityId, now: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE community_fill SET listed_ms = ?2
             WHERE community = ?1 AND listed_ms IS NULL AND ended_ms IS NULL",
            params![community.to_string(), now],
        )?;
        Ok(())
    }

    /// Whether a peer's list of `community`'s posts was read to its end
    /// during its fill.
    pub(crate) fn fill_listed(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT listed_ms IS NOT NULL FROM community_fill WHERE community = ?1",
                params![community.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    /// Ends `community`'s fill at `now`, `why`. True if it was open.
    pub(crate) fn end_fill(&self, community: &CommunityId, why: FillEnd, now: i64) -> Result<bool> {
        Ok(self.conn().execute(
            "UPDATE community_fill SET ended_ms = ?2, ended = ?3
             WHERE community = ?1 AND ended_ms IS NULL",
            params![community.to_string(), now, why.as_str()],
        )? > 0)
    }

    /// How `community`'s fill ended, if it has.
    pub(crate) fn fill_ended(&self, community: &CommunityId) -> Result<Option<FillEnd>> {
        let ended: Option<Option<String>> = self
            .conn()
            .query_row(
                "SELECT ended FROM community_fill WHERE community = ?1",
                params![community.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match ended.flatten().as_deref() {
            Some("full") => Some(FillEnd::Full),
            Some("covered") => Some(FillEnd::Covered),
            Some("deadline") => Some(FillEnd::Deadline),
            _ => None,
        })
    }

    /// Forgets `community`'s fill and its answers, as on unsubscribing.
    pub(crate) fn forget_fill(&self, community: &CommunityId) -> Result<()> {
        let c = community.to_string();
        let conn = self.conn();
        conn.execute(
            "DELETE FROM community_fill WHERE community = ?1",
            params![c],
        )?;
        conn.execute(
            "DELETE FROM community_fill_answers WHERE community = ?1",
            params![c],
        )?;
        Ok(())
    }

    /// Up to `limit` of the fill's files to ask `peer` about: those it
    /// wasn't asked about, asked of fewer than `need` peers, those asked of
    /// the most first, so files become known a few at a time, at random
    /// among equals.
    pub(crate) fn fill_files_to_ask(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        need: usize,
        new_since: i64,
        limit: usize,
    ) -> Result<Vec<BlobHash>> {
        let sql = format!(
            "SELECT blob FROM (
                 SELECT f.blob, {ANSWERS} AS n
                 FROM (SELECT DISTINCT community, blob FROM community_media
                       WHERE community = ?1) f
                 WHERE {} AND NOT EXISTS (
                     SELECT 1 FROM community_fill_answers p
                     WHERE p.community = f.community AND p.blob = f.blob AND p.peer = ?2))
             WHERE n < ?3 ORDER BY n DESC, random() LIMIT ?5",
            eligible(4)
        );
        let conn = self.conn();
        let rows: Vec<String> = conn
            .prepare(&sql)?
            .query_map(
                params![
                    community.to_string(),
                    peer.to_string(),
                    need as i64,
                    new_since,
                    i64::try_from(limit).unwrap_or(i64::MAX)
                ],
                |r| r.get(0),
            )?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter().map(|b| b.parse()).collect()
    }

    /// Whether any of the fill's files was asked of fewer than `need` peers.
    pub(crate) fn fill_needs_answers(
        &self,
        community: &CommunityId,
        need: usize,
        new_since: i64,
    ) -> Result<bool> {
        let sql = format!(
            "SELECT EXISTS (
                 SELECT 1 FROM (SELECT DISTINCT community, blob FROM community_media
                                WHERE community = ?1) f
                 WHERE {} AND {ANSWERS} < ?2)",
            eligible(3)
        );
        Ok(self.conn().query_row(
            &sql,
            params![community.to_string(), need as i64, new_since],
            |r| r.get(0),
        )?)
    }

    /// Notes what `peer` said of `asked` at `now`: it holds `held`.
    pub(crate) fn note_fill_answers(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        asked: &[BlobHash],
        held: &[BlobHash],
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        {
            let mut answer = tx.prepare_cached(
                "INSERT INTO community_fill_answers (community, blob, peer, held, at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (community, blob, peer)
                 DO UPDATE SET held = excluded.held, at_ms = excluded.at_ms",
            )?;
            let (c, p) = (community.to_string(), peer.to_string());
            for blob in asked {
                answer.execute(params![c, blob.to_string(), p, held.contains(blob), now])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Up to `limit` of the files the fill found, to fetch: asked of at
    /// least `need` peers, those the fewest of them hold first, at random
    /// among equals; those it tried and failed to fetch after the rest
    /// (ADR 0047, part F).
    pub(crate) fn fill_wanted(
        &self,
        community: &CommunityId,
        need: usize,
        new_since: i64,
        limit: usize,
    ) -> Result<Vec<FillWant>> {
        let sql = format!(
            "SELECT f.blob, f.size, f.holders FROM (
                 SELECT a.community, a.blob, SUM(a.held) AS holders, COUNT(*) AS asked,
                        (SELECT MAX(m.size) FROM community_media m
                         WHERE m.community = a.community AND m.blob = a.blob) AS size
                 FROM community_fill_answers a WHERE a.community = ?1
                 GROUP BY a.blob) f
             WHERE f.asked >= ?2 AND f.size IS NOT NULL AND {}
             ORDER BY EXISTS (SELECT 1 FROM community_failed x
                              WHERE x.community = f.community AND x.blob = f.blob),
                      f.holders, random() LIMIT ?4",
            eligible(3)
        );
        let conn = self.conn();
        let rows: Vec<(String, i64, i64)> = conn
            .prepare(&sql)?
            .query_map(
                params![
                    community.to_string(),
                    need as i64,
                    new_since,
                    i64::try_from(limit).unwrap_or(i64::MAX)
                ],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(blob, size, holders)| {
                Ok(FillWant {
                    blob: blob.parse()?,
                    size: size.max(0) as u64,
                    holders: holders.max(0) as usize,
                })
            })
            .collect()
    }

    /// What the fill knew of its files, asked of `need` peers or not.
    pub(crate) fn fill_coverage(
        &self,
        community: &CommunityId,
        need: usize,
        new_since: i64,
    ) -> Result<Coverage> {
        let conn = self.conn();
        let (known, none, one): (i64, i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(holders = 0), 0), COALESCE(SUM(holders = 1), 0)
             FROM (SELECT SUM(held) AS holders, COUNT(*) AS asked
                   FROM community_fill_answers WHERE community = ?1 GROUP BY blob)
             WHERE asked >= ?2",
            params![community.to_string(), need as i64],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let sql = format!(
            "SELECT COUNT(*) FROM (SELECT DISTINCT community, blob FROM community_media
                                   WHERE community = ?1) f
             WHERE {} AND {ANSWERS} < ?2",
            eligible(3)
        );
        let unknown: i64 = conn.query_row(
            &sql,
            params![community.to_string(), need as i64, new_since],
            |r| r.get(0),
        )?;
        Ok(Coverage {
            known: known as usize,
            held_by_none: none as usize,
            held_by_one: one as usize,
            unknown: unknown as usize,
        })
    }

    /// Notes that the fill picked `blob` of `community` to fetch at `now`,
    /// so it's counted as the fill's when it comes.
    pub(crate) fn note_fill_picked(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO community_use (community, blob, why, wanted_ms)
             VALUES (?1, ?2, 'fill', ?3)
             ON CONFLICT (community, blob) DO NOTHING",
            params![community.to_string(), blob.to_string(), now],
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

    fn peer(n: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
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

    fn sorted(mut v: Vec<BlobHash>) -> Vec<BlobHash> {
        v.sort();
        v
    }

    #[test]
    fn a_fill_asks_each_file_of_enough_peers_then_ranks_by_fewest_holders() {
        let (_dir, db) = temp_db();
        let now = now_ms();
        let since = now - 7 * DAY;
        // Files 1 to 3 are old; file 4 is a new post's, which the first
        // spread fetches: never asked about.
        let c = gardeners(&db, now, &[(1, 30), (2, 20), (3, 10), (4, 1)]);
        assert!(db.begin_fill(&c, now, 5).unwrap());
        assert!(!db.begin_fill(&c, now + 1, 6).unwrap());
        assert_eq!(db.open_fill(&c).unwrap(), Some(5));
        assert!(!db.fill_listed(&c).unwrap());
        db.fill_posts_listed(&c, now).unwrap();
        assert!(db.fill_listed(&c).unwrap());

        let old = vec![blob(1), blob(2), blob(3)];
        assert_eq!(
            sorted(db.fill_files_to_ask(&c, &peer(1), 2, since, 256).unwrap()),
            old
        );
        db.note_fill_answers(&c, &peer(1), &old, &[blob(1), blob(2)], now)
            .unwrap();
        // Asked of one peer of the 2 needed: unknown, none found.
        assert!(db.fill_wanted(&c, 2, since, 64).unwrap().is_empty());
        assert!(db.fill_needs_answers(&c, 2, since).unwrap());
        // Peer 1 isn't asked again. With 3 needed, a limit takes those
        // asked of the most first.
        assert!(
            db.fill_files_to_ask(&c, &peer(1), 2, since, 256)
                .unwrap()
                .is_empty()
        );
        db.note_fill_answers(&c, &peer(3), &[blob(3)], &[], now)
            .unwrap();
        assert_eq!(
            db.fill_files_to_ask(&c, &peer(2), 3, since, 1).unwrap(),
            [blob(3)]
        );
        db.note_fill_answers(&c, &peer(2), &[blob(1), blob(2)], &[blob(1)], now)
            .unwrap();
        assert!(!db.fill_needs_answers(&c, 2, since).unwrap());

        // File 3 none held, file 2 one, file 1 both.
        let wanted = db.fill_wanted(&c, 2, since, 64).unwrap();
        let ranked: Vec<(BlobHash, usize)> = wanted.iter().map(|w| (w.blob, w.holders)).collect();
        assert_eq!(ranked, [(blob(3), 0), (blob(2), 1), (blob(1), 2)]);
        assert_eq!(wanted[0].size, 3000);

        // Picked, file 3 stays wanted until it comes; held, it's not.
        db.note_fill_picked(&c, &blob(3), now).unwrap();
        assert_eq!(db.fill_wanted(&c, 2, since, 1).unwrap()[0].blob, blob(3));
        db.put_blob(&blob(3), BlobHold::community(&c), 3000)
            .unwrap();
        assert_eq!(
            db.note_community_fetched(&c, &blob(3), now).unwrap(),
            crate::db::community_distribution::Why::Fill
        );
        assert_eq!(db.fill_wanted(&c, 2, since, 1).unwrap()[0].blob, blob(2));
        // Let go later, it isn't the fill's again.
        db.release_community_file(&c, &blob(3)).unwrap();
        assert_eq!(db.fill_wanted(&c, 2, since, 64).unwrap().len(), 2);
        let seen = db.fill_coverage(&c, 2, since).unwrap();
        assert_eq!(
            seen,
            Coverage {
                known: 3,
                held_by_none: 1,
                held_by_one: 1,
                unknown: 0
            }
        );

        // Ended, it stays ended, and no fill begins again until it's
        // forgotten.
        assert!(db.end_fill(&c, FillEnd::Full, now).unwrap());
        assert!(!db.end_fill(&c, FillEnd::Deadline, now).unwrap());
        assert_eq!(db.open_fill(&c).unwrap(), None);
        assert_eq!(db.fill_ended(&c).unwrap(), Some(FillEnd::Full));
        assert!(!db.begin_fill(&c, now, 7).unwrap());
        db.forget_fill(&c).unwrap();
        assert_eq!(db.fill_ended(&c).unwrap(), None);
        assert!(db.begin_fill(&c, now, 7).unwrap());
        assert!(db.fill_wanted(&c, 2, since, 64).unwrap().is_empty());
    }
}
