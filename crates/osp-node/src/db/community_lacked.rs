//! What a node knows of the files it lacks, as the simulator's late-files
//! follow reads it (`Node::community_lacked`). Nothing a node does reads
//! it: it's kept from the copy-counting design tried first (ADR 0051),
//! removed after stage 4.6.

use anyhow::Result;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::params;

use super::{
    Db,
    community_copies::{CLAIM_FRESH_MS, CONFIRMED_FOR_MS},
    community_peers::RETRY_AFTER_MS,
};

/// What Kim's node knows at one moment of a community file it lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Known {
    pub blob: BlobHash,
    pub size: u64,
    /// Peers whose copy was confirmed in the last 7 days.
    pub confirmed: usize,
    /// Peers that claimed it in the last 2 hours whose copy isn't confirmed.
    pub claimed: usize,
    /// Peers whose word on it, yes or no, is within the last 2 hours.
    pub heard: usize,
    /// A known holder is ready: confirmed, or claimed in the last 2 hours,
    /// and no word against it since.
    pub holder: bool,
    /// The file is on this node's disk already, held for something else.
    pub stored: bool,
    /// When its earliest live record was published.
    pub posted_ms: Option<i64>,
}

/// One of ADR 0051's four states of a file the node lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileState {
    /// Confirmed copies reach the target: not wanted.
    Enough,
    /// Confirmed under the target, confirmed and claimed together reach it.
    Investigate,
    /// Together short, and the node heard from enough peers to tell.
    Copy,
    /// Together short, too few peers heard from.
    Unknown,
}

impl Db {
    /// Every file a live record of `community` uses that this node doesn't
    /// hold for it, with what it knows of each at `now`; and how many
    /// reachable peers are ready.
    pub(crate) fn lacked_files(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<(usize, Vec<Known>)> {
        let conn = self.conn();
        let c = community.to_string();
        let ready_since = now - RETRY_AFTER_MS;
        let ready: i64 = conn.query_row(
            "SELECT COUNT(*) FROM community_peers
             WHERE community = ?1 AND kind = 'reachable' AND recheck_ms IS NULL
               AND (failed_ms IS NULL OR failed_ms <= ?2)",
            params![c, ready_since],
            |r| r.get(0),
        )?;
        let mut stmt = conn.prepare_cached(
            "WITH ready AS (
                 SELECT peer FROM community_peers
                 WHERE community = ?1 AND kind = 'reachable' AND recheck_ms IS NULL
                   AND (failed_ms IS NULL OR failed_ms <= ?2)),
             lacked AS (
                 SELECT m.blob, MAX(m.size) AS size, MIN(l.published_ms) AS posted
                 FROM community_media m LEFT JOIN community_live l ON l.id = m.record
                 WHERE m.community = ?1
                   AND NOT EXISTS (SELECT 1 FROM holds h
                                   WHERE h.hash = m.blob AND h.kind = 'community'
                                     AND h.post = ?1)
                 GROUP BY m.blob),
             copies AS (
                 SELECT k.blob,
                     SUM(k.confirmed_ms >= ?3) AS confirmed,
                     SUM((k.confirmed_ms IS NULL OR k.confirmed_ms < ?3)
                         AND k.claimed_ms >= ?4) AS claimed,
                     MAX((k.confirmed_ms >= ?3 OR k.claimed_ms >= ?4)
                         AND k.peer IN ready
                         AND NOT EXISTS (SELECT 1 FROM community_unheld u
                                         WHERE u.community = ?1 AND u.blob = k.blob
                                           AND u.peer = k.peer AND u.until_ms > ?5)) AS holder
                 FROM community_copies k WHERE k.community = ?1 GROUP BY k.blob),
             heard AS (
                 SELECT blob, COUNT(*) AS n FROM (
                     SELECT blob, peer FROM community_copies
                     WHERE community = ?1 AND claimed_ms >= ?4
                     UNION
                     SELECT blob, peer FROM community_unheld
                     WHERE community = ?1 AND at_ms >= ?4 AND unreachable = 0)
                 GROUP BY blob)
             SELECT lacked.blob, lacked.size, lacked.posted,
                    COALESCE(copies.confirmed, 0), COALESCE(copies.claimed, 0),
                    COALESCE(heard.n, 0), COALESCE(copies.holder, 0),
                    EXISTS (SELECT 1 FROM holds h WHERE h.hash = lacked.blob)
             FROM lacked
             LEFT JOIN copies ON copies.blob = lacked.blob
             LEFT JOIN heard ON heard.blob = lacked.blob",
        )?;
        let rows = stmt
            .query_map(
                params![
                    c,
                    ready_since,
                    now - CONFIRMED_FOR_MS,
                    now - CLAIM_FRESH_MS,
                    now
                ],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, bool>(6)?,
                        r.get::<_, bool>(7)?,
                    ))
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let n = |v: i64| v.max(0) as usize;
        let known = rows
            .into_iter()
            .map(
                |(blob, size, posted, confirmed, claimed, heard, holder, stored)| {
                    Ok(Known {
                        blob: blob.parse()?,
                        size: size.max(0) as u64,
                        confirmed: n(confirmed),
                        claimed: n(claimed),
                        heard: n(heard),
                        holder,
                        stored,
                        posted_ms: posted,
                    })
                },
            )
            .collect::<Result<_>>()?;
        Ok((n(ready), known))
    }
}

#[cfg(test)]
mod tests {
    use iroh::EndpointId;
    use tempfile::TempDir;

    use super::*;
    use crate::db::{BlobHold, carriers::DAY_MS, community_copies::Unheld};

    fn temp_db() -> (TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        (dir, db)
    }

    const T0: i64 = 1_000 * DAY_MS;
    const MIN: i64 = 60 * 1000;
    const HOUR: i64 = 60 * MIN;

    fn blob(b: u8) -> BlobHash {
        BlobHash::from_bytes([b; 32])
    }

    fn peer(b: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[b; 32]).public()
    }

    /// A live record of `c` published at `at` that uses `f`.
    fn add_media(db: &Db, c: &CommunityId, f: &BlobHash, size: i64, at: i64) {
        let record = format!("r{f}");
        db.conn()
            .execute(
                "INSERT INTO community_media (record, community, blob, size, published_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![record, c.to_string(), f.to_string(), size, at],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO community_live (id, community, kind, scope, actor, published_ms, seq)
                 VALUES (?1, ?2, 'note', 'members', 'a', ?3, 0)",
                params![record, c.to_string(), at],
            )
            .unwrap();
        crate::db::community::record_of_live_row(&db.conn(), &record);
    }

    fn add_reachable(db: &Db, c: &CommunityId, p: &EndpointId) {
        db.conn()
            .execute(
                "INSERT INTO community_peers (community, peer, added_ms, kind)
                 VALUES (?1, ?2, 0, 'reachable')",
                params![c.to_string(), p.to_string()],
            )
            .unwrap();
    }

    /// What the node knows of a file it lacks: confirmations count, claims
    /// only unconfirmed and fresh, both yes and no are heard, and a holder
    /// must be ready.
    #[test]
    fn known_counts_confirmations_and_claims_apart() {
        let (_dir, db) = temp_db();
        let c = CommunityId::from_bytes([1; 32]);
        let f = blob(1);
        add_media(&db, &c, &f, 100, T0 - DAY_MS);
        for p in 1..=6 {
            add_reachable(&db, &c, &peer(p));
        }
        // 1 and 2 confirmed; 2 didn't answer 10 minutes ago.
        db.note_confirmed(&c, &f, &peer(1), T0 - DAY_MS).unwrap();
        db.note_confirmed(&c, &f, &peer(2), T0 - DAY_MS).unwrap();
        db.note_unanswered(&c, &peer(2), T0 - 10 * MIN).unwrap();
        // 3 claims it now; 4 claimed it 3 hours ago; 5 says no.
        db.note_claims(&c, &peer(3), &[f], &[f], T0).unwrap();
        db.note_claims(&c, &peer(4), &[f], &[f], T0 - 3 * HOUR)
            .unwrap();
        db.note_claims(&c, &peer(5), &[f], &[], T0).unwrap();
        let (ready, known) = db.lacked_files(&c, T0).unwrap();
        assert_eq!(ready, 5, "peer 2 isn't ready");
        let k = known[0];
        assert_eq!((k.confirmed, k.claimed, k.heard), (2, 1, 2));
        assert!(k.holder && !k.stored);
        assert_eq!(k.posted_ms, Some(T0 - DAY_MS));
        // A word against the only claimer ends it as a holder.
        let g = blob(2);
        add_media(&db, &c, &g, 100, T0);
        db.note_claims(&c, &peer(3), &[g], &[g], T0).unwrap();
        db.note_unheld(&c, &g, &peer(3), Unheld::Unreachable, T0 + 1)
            .unwrap();
        let known = db.lacked_files(&c, T0 + 2).unwrap().1;
        let k = known.iter().find(|k| k.blob == g).unwrap();
        assert!(!k.holder);
        // A file held for the community isn't lacked.
        db.put_blob(&g, BlobHold::community(&c), 100).unwrap();
        let known = db.lacked_files(&c, T0 + 2).unwrap().1;
        assert!(known.iter().all(|k| k.blob != g));
    }
}
