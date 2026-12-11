//! What ADR 0051's exploratory variants keep (accepted for exploration,
//! 2026-12-08): the node's own running time, a deferral clock for each
//! community file Kim's node lacks and can't yet tell is scarce, when each
//! peer was last out of reach, and the estimating checks of the last 24
//! hours. Variant A, as built, reads none of it; `scarcity.rs` in the node
//! puts it to use.
//!
//! **Online time.** Each round adds the time since the last one, up to
//! `MAX_ONLINE_STEP_MS`: time the node was switched off isn't counted, and
//! a restart neither spends nor resets it.
//!
//! **Deferral clocks.** At most one for each file a live record of a
//! subscription uses that Kim's node doesn't hold. It starts, in online
//! time, the first time the file is under the target and not enough
//! (`FileState`), and becomes eligible to copy when the file is to copy or
//! after `DEFER_FOR_MS` online, whichever is first; once eligible it stays
//! so. Nothing else changes it: not new claims, not moving between to
//! investigate and unknown, not a restart. It closes when confirmed copies
//! reach the target or the node holds the file, and goes with the file's
//! last live record or the subscription.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::{OptionalExtension, params};

use super::{
    Db,
    community_copies::{CHECKS_A_DAY, CLAIM_FRESH_MS, CONFIRMED_FOR_MS, Spent},
    community_peers::RETRY_AFTER_MS,
};
use crate::db::carriers::DAY_MS;

/// Most online time one round adds: more than a round's gap, so a node
/// that was off counts little of it.
pub(crate) const MAX_ONLINE_STEP_MS: i64 = 10 * 60 * 1000;
/// Longest a file under the target is put off, in the node's online time.
pub(crate) const DEFER_FOR_MS: i64 = DAY_MS;
/// A peer a pull, `have`, check or download couldn't reach, not as busy,
/// in this long: its confirmations aren't counted for copying meanwhile.
pub(crate) const AWAY_FOR_MS: i64 = 60 * 60 * 1000;
/// The window of the rolling allowances (variants C to E).
pub(crate) const CHECK_WINDOW_MS: i64 = DAY_MS;
/// A confirmation within this of expiring is due a check again (variants
/// C to E), not a day after it was made.
pub(crate) const EXPIRING_WITHIN_MS: i64 = DAY_MS;

/// What Kim's node knows at one moment of a community file it lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Known {
    pub blob: BlobHash,
    pub size: u64,
    /// Peers whose copy was confirmed in the last 7 days, less those out
    /// of reach lately (`AWAY_FOR_MS`).
    pub confirmed: usize,
    /// Peers that claimed it in the last 2 hours whose copy isn't confirmed.
    pub claimed: usize,
    /// Peers whose word on it, yes or no, is within the last 2 hours.
    pub heard: usize,
    /// A known holder is ready: confirmed, or claimed in the last 2 hours,
    /// not out of reach lately, and no word against it since.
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

/// A file's deferral clock, in the node's online time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Clock {
    pub since_ms: i64,
    pub eligible_ms: Option<i64>,
}

/// Why a deferral clock became eligible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EligibleWhy {
    /// The file was to copy.
    ToCopy,
    /// It was put off for `DEFER_FOR_MS` online.
    Waited,
}

/// Why a deferral clock closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosedWhy {
    /// Confirmed copies reached the target.
    Confirmed,
    /// The node holds the file.
    Held,
    /// No live record uses it any more, or the subscription ended.
    Gone,
}

/// The clock `clock` of a file in `state` at online time `online`: none
/// once it's enough; otherwise begun now if it hadn't, and eligible once
/// the file is to copy or it has waited `DEFER_FOR_MS`. Nothing else moves
/// it.
pub(crate) fn next_clock(clock: Option<Clock>, state: FileState, online: i64) -> Option<Clock> {
    if state == FileState::Enough {
        return None;
    }
    let mut c = clock.unwrap_or(Clock {
        since_ms: online,
        eligible_ms: None,
    });
    if c.eligible_ms.is_none() {
        if state == FileState::Copy {
            c.eligible_ms = Some(online);
        } else if online - c.since_ms >= DEFER_FOR_MS {
            c.eligible_ms = Some(c.since_ms + DEFER_FOR_MS);
        }
    }
    Some(c)
}

/// What one `Db::update_deferrals` changed.
#[derive(Debug, Default)]
pub(crate) struct Deferrals {
    /// Every open clock of the files given, after the change.
    pub clocks: HashMap<BlobHash, Clock>,
    pub began: Vec<BlobHash>,
    pub eligible: Vec<(BlobHash, Clock, EligibleWhy)>,
    pub closed: Vec<(BlobHash, Clock, ClosedWhy)>,
}

/// Community `community`'s open deferral clocks, as they stand.
fn clocks_of(conn: &rusqlite::Connection, community: &str) -> Result<HashMap<BlobHash, Clock>> {
    let mut stmt = conn.prepare_cached(
        "SELECT blob, since_ms, eligible_ms FROM community_deferrals WHERE community = ?1",
    )?;
    let rows = stmt
        .query_map(params![community], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<i64>>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(b, since_ms, eligible_ms)| {
            Ok((
                b.parse()?,
                Clock {
                    since_ms,
                    eligible_ms,
                },
            ))
        })
        .collect()
}

/// A claim due an estimating check under variants C to E, with what the
/// checks' order needs of its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DueClaim {
    pub blob: BlobHash,
    pub size: u64,
    pub peer: EndpointId,
    /// The claim's confirmation, if it has one: expired, or expiring
    /// within `EXPIRING_WITHIN_MS`.
    pub confirmed_ms: Option<i64>,
    /// The file's confirmed copies in the last 7 days, and those of them
    /// expiring within `EXPIRING_WITHIN_MS`.
    pub file_confirmed: usize,
    pub file_expiring: usize,
}

impl Db {
    /// Adds the time since the last round to the node's online time, up to
    /// `MAX_ONLINE_STEP_MS`, and returns it.
    pub(crate) fn advance_online(&self, now: i64) -> Result<i64> {
        Ok(self.conn().query_row(
            "INSERT INTO node_online (id, online_ms, last_ms) VALUES (0, 0, ?1)
             ON CONFLICT(id) DO UPDATE SET
                 online_ms = online_ms + MAX(0, MIN(?1 - last_ms, ?2)), last_ms = ?1
             RETURNING online_ms",
            params![now, MAX_ONLINE_STEP_MS],
            |r| r.get(0),
        )?)
    }

    /// The node's online time so far.
    pub(crate) fn online_ms(&self) -> Result<i64> {
        Ok(self
            .conn()
            .query_row("SELECT online_ms FROM node_online WHERE id = 0", [], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or(0))
    }

    /// `peer` answered something for `community`, busy or not: it isn't
    /// out of reach.
    pub(crate) fn note_reached(&self, community: &CommunityId, peer: &EndpointId) -> Result<()> {
        self.conn().execute(
            "UPDATE community_peers SET unreached_ms = NULL
             WHERE community = ?1 AND peer = ?2 AND unreached_ms IS NOT NULL",
            params![community.to_string(), peer.to_string()],
        )?;
        Ok(())
    }

    /// A pull, `have`, check or download for `community` couldn't reach
    /// `peer` at `now`, not as busy.
    pub(crate) fn note_unreached(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE community_peers SET unreached_ms = ?3 WHERE community = ?1 AND peer = ?2",
            params![community.to_string(), peer.to_string(), now],
        )?;
        Ok(())
    }

    /// `community`'s peers out of reach lately at `now` (`AWAY_FOR_MS`).
    pub(crate) fn peers_away(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<HashSet<EndpointId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT peer FROM community_peers WHERE community = ?1 AND unreached_ms >= ?2",
        )?;
        let rows = stmt
            .query_map(params![community.to_string(), now - AWAY_FOR_MS], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|p| Ok(p.parse()?)).collect()
    }

    /// Every file a live record of `community` uses that this node doesn't
    /// hold for it, with what it knows of each at `now`; and how many
    /// reachable peers are ready, not out of reach lately.
    pub(crate) fn lacked_files(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<(usize, Vec<Known>)> {
        let conn = self.conn();
        let c = community.to_string();
        let ready_since = now - RETRY_AFTER_MS;
        let away_since = now - AWAY_FOR_MS;
        let ready: i64 = conn.query_row(
            "SELECT COUNT(*) FROM community_peers
             WHERE community = ?1 AND kind = 'reachable'
               AND (failed_ms IS NULL OR failed_ms <= ?2)
               AND (unreached_ms IS NULL OR unreached_ms < ?3)",
            params![c, ready_since, away_since],
            |r| r.get(0),
        )?;
        let mut stmt = conn.prepare_cached(
            "WITH ready AS (
                 SELECT peer FROM community_peers
                 WHERE community = ?1 AND kind = 'reachable'
                   AND (failed_ms IS NULL OR failed_ms <= ?2)
                   AND (unreached_ms IS NULL OR unreached_ms < ?3)),
             away AS (
                 SELECT peer FROM community_peers WHERE community = ?1 AND unreached_ms >= ?3),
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
                     SUM(k.confirmed_ms >= ?4 AND k.peer NOT IN away) AS confirmed,
                     SUM((k.confirmed_ms IS NULL OR k.confirmed_ms < ?4)
                         AND k.claimed_ms >= ?5) AS claimed,
                     MAX((k.confirmed_ms >= ?4 OR k.claimed_ms >= ?5)
                         AND k.peer IN ready
                         AND NOT EXISTS (SELECT 1 FROM community_unheld u
                                         WHERE u.community = ?1 AND u.blob = k.blob
                                           AND u.peer = k.peer AND u.until_ms > ?6)) AS holder
                 FROM community_copies k WHERE k.community = ?1 GROUP BY k.blob),
             heard AS (
                 SELECT blob, COUNT(*) AS n FROM (
                     SELECT blob, peer FROM community_copies
                     WHERE community = ?1 AND claimed_ms >= ?5
                     UNION
                     SELECT blob, peer FROM community_unheld
                     WHERE community = ?1 AND at_ms >= ?5 AND unreachable = 0)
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
                    away_since,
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

    /// Moves `community`'s deferral clocks on to online time `online`, by
    /// `states`, the state of every file it lacks now (`next_clock`). The
    /// clocks of files not among them close: the node holds the file, or no
    /// live record uses it.
    pub(crate) fn update_deferrals(
        &self,
        community: &CommunityId,
        states: &[(BlobHash, FileState)],
        online: i64,
    ) -> Result<Deferrals> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let mut open = clocks_of(&tx, &c)?;
        let mut out = Deferrals::default();
        {
            let mut put = tx.prepare_cached(
                "INSERT INTO community_deferrals (community, blob, since_ms, eligible_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(community, blob) DO UPDATE SET
                     since_ms = excluded.since_ms, eligible_ms = excluded.eligible_ms",
            )?;
            let mut close = tx.prepare_cached(
                "DELETE FROM community_deferrals WHERE community = ?1 AND blob = ?2",
            )?;
            for &(blob, state) in states {
                let before = open.remove(&blob);
                let after = next_clock(before, state, online);
                match (before, after) {
                    (Some(b), None) => {
                        close.execute(params![c, blob.to_string()])?;
                        out.closed.push((blob, b, ClosedWhy::Confirmed));
                    }
                    (b, Some(a)) => {
                        if b != Some(a) {
                            put.execute(params![c, blob.to_string(), a.since_ms, a.eligible_ms])?;
                        }
                        if b.is_none() {
                            out.began.push(blob);
                        }
                        if a.eligible_ms.is_some() && b.and_then(|b| b.eligible_ms).is_none() {
                            let why = if state == FileState::Copy && a.eligible_ms == Some(online) {
                                EligibleWhy::ToCopy
                            } else {
                                EligibleWhy::Waited
                            };
                            out.eligible.push((blob, a, why));
                        }
                        out.clocks.insert(blob, a);
                    }
                    (None, None) => {}
                }
            }
            // What's left isn't lacked: held now, or no longer used.
            let mut held = tx.prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM holds
                                WHERE hash = ?2 AND kind = 'community' AND post = ?1)",
            )?;
            for (blob, clock) in open {
                close.execute(params![c, blob.to_string()])?;
                let why = if held.query_row(params![c, blob.to_string()], |r| r.get(0))? {
                    ClosedWhy::Held
                } else {
                    ClosedWhy::Gone
                };
                out.closed.push((blob, clock, why));
            }
        }
        tx.commit()?;
        Ok(out)
    }

    /// `community`'s open deferral clocks, read without moving them on: for
    /// `osp-sim`.
    pub(crate) fn deferral_clocks(
        &self,
        community: &CommunityId,
    ) -> Result<HashMap<BlobHash, Clock>> {
        clocks_of(&self.conn(), &community.to_string())
    }

    /// Deferral clocks of all communities, for `osp-sim` and tests.
    pub(crate) fn deferral_count(&self) -> Result<usize> {
        let n: i64 =
            self.conn()
                .query_row("SELECT COUNT(*) FROM community_deferrals", [], |r| r.get(0))?;
        Ok(n.max(0) as usize)
    }

    /// The estimating checks taken in the 24 hours before `now`: on the
    /// node, and of each file.
    pub(crate) fn checks_in_window(&self, now: i64) -> Result<(i64, HashMap<BlobHash, i64>)> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT blob, COUNT(*) FROM community_check_times WHERE at_ms > ?1 GROUP BY blob",
        )?;
        let rows = stmt
            .query_map(params![now - CHECK_WINDOW_MS], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut node = 0;
        let mut files = HashMap::new();
        for (blob, n) in rows {
            node += n;
            files.insert(blob.parse()?, n);
        }
        Ok((node, files))
    }

    /// Takes one estimating check of `blob` at `now` from the rolling
    /// allowances: the node's 600 and the file's `file_allowance` in any 24
    /// hours. Says which was spent if refused: the node's first.
    pub(crate) fn take_rolling_check(
        &self,
        blob: &BlobHash,
        now: i64,
        file_allowance: i64,
    ) -> Result<Option<Spent>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (node, file): (i64, i64) = tx.query_row(
            "SELECT COUNT(*), COALESCE(SUM(blob = ?2), 0)
             FROM community_check_times WHERE at_ms > ?1",
            params![now - CHECK_WINDOW_MS, blob.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if node >= CHECKS_A_DAY {
            return Ok(Some(Spent::Node));
        }
        if file >= file_allowance {
            return Ok(Some(Spent::File));
        }
        tx.execute(
            "INSERT INTO community_check_times (at_ms, blob) VALUES (?1, ?2)",
            params![now, blob.to_string()],
        )?;
        tx.commit()?;
        Ok(None)
    }

    /// `community`'s claims due an estimating check at `now` under variants
    /// C to E: never confirmed, expired, or expiring within
    /// `EXPIRING_WITHIN_MS`. Each with the size to check it by, as
    /// `claims_to_check` gives it.
    pub(crate) fn due_claims(&self, community: &CommunityId, now: i64) -> Result<Vec<DueClaim>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "WITH due AS (
                 SELECT blob, peer, confirmed_ms FROM community_copies
                 WHERE community = ?1 AND (confirmed_ms IS NULL OR confirmed_ms < ?2)),
             files AS MATERIALIZED (
                 SELECT f.blob,
                     COALESCE((SELECT size FROM blobs WHERE hash = f.blob),
                              (SELECT MAX(size) FROM community_media m
                               WHERE m.community = ?1 AND m.blob = f.blob)) AS size,
                     (SELECT COUNT(*) FROM community_copies c
                      WHERE c.community = ?1 AND c.blob = f.blob AND c.confirmed_ms >= ?3)
                         AS confirmed,
                     (SELECT COUNT(*) FROM community_copies c
                      WHERE c.community = ?1 AND c.blob = f.blob
                        AND c.confirmed_ms >= ?3 AND c.confirmed_ms < ?2) AS expiring
                 FROM (SELECT DISTINCT blob FROM due) f)
             SELECT due.blob, files.size, due.peer, due.confirmed_ms, files.confirmed,
                    files.expiring
             FROM due JOIN files ON files.blob = due.blob
             WHERE files.size IS NOT NULL",
        )?;
        let rows = stmt
            .query_map(
                params![
                    community.to_string(),
                    now - CONFIRMED_FOR_MS + EXPIRING_WITHIN_MS,
                    now - CONFIRMED_FOR_MS
                ],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(blob, size, peer, confirmed_ms, confirmed, expiring)| {
                Ok(DueClaim {
                    blob: blob.parse()?,
                    size: size.max(0) as u64,
                    peer: peer.parse()?,
                    confirmed_ms,
                    file_confirmed: confirmed.max(0) as usize,
                    file_expiring: expiring.max(0) as usize,
                })
            })
            .collect()
    }

    /// Forgets the rolling allowances' checks past their window, and the
    /// deferral clocks of files no live record uses or of communities no
    /// longer subscribed to.
    pub(crate) fn prune_scarcity(&self, now: i64) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM community_check_times WHERE at_ms <= ?1",
            params![now - CHECK_WINDOW_MS],
        )?;
        tx.execute(
            "DELETE FROM community_deferrals
             WHERE NOT EXISTS (SELECT 1 FROM community_subscriptions s
                               WHERE s.community = community_deferrals.community)
                OR NOT EXISTS (SELECT 1 FROM community_media m
                               WHERE m.community = community_deferrals.community
                                 AND m.blob = community_deferrals.blob)",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The `community_copies` row of `peer`'s copy of `blob` goes: a
    /// download it answered "not hosting", from the endpoint that claimed
    /// it (ADR 0051, variants B to E). True if it had claimed the file at
    /// or after `fresh_since`.
    pub(crate) fn note_not_hosting(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
        fresh_since: i64,
    ) -> Result<bool> {
        let claimed = self.claimed_at(community, blob, peer)?;
        self.note_check_failed(community, blob, peer)?;
        Ok(claimed.is_some_and(|t| t >= fresh_since))
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::db::{BlobHold, community_copies::Unheld};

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
                "INSERT INTO community_media (record, community, blob, size)
                 VALUES (?1, ?2, ?3, ?4)",
                params![record, c.to_string(), f.to_string(), size],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO community_live (id, community, kind, scope, actor, published_ms, seq)
                 VALUES (?1, ?2, 'note', 'members', 'a', ?3, 0)",
                params![record, c.to_string(), at],
            )
            .unwrap();
    }

    fn remove_media(db: &Db, c: &CommunityId, f: &BlobHash) {
        db.conn()
            .execute(
                "DELETE FROM community_media WHERE community = ?1 AND blob = ?2",
                params![c.to_string(), f.to_string()],
            )
            .unwrap();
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

    fn subscribe(db: &Db, c: &CommunityId, on: bool) {
        let sql = if on {
            "INSERT INTO community_subscriptions (community, state, since_ms) VALUES (?1, 'active', 0)"
        } else {
            "DELETE FROM community_subscriptions WHERE community = ?1"
        };
        db.conn().execute(sql, params![c.to_string()]).unwrap();
    }

    /// Online time counts rounds' gaps up to `MAX_ONLINE_STEP_MS`, so time
    /// switched off is nearly all left out, and it survives a restart.
    #[test]
    fn online_time_leaves_out_time_off_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Db::open(&path).unwrap();
        assert_eq!(db.online_ms().unwrap(), 0);
        assert_eq!(db.advance_online(T0).unwrap(), 0);
        assert_eq!(db.advance_online(T0 + 3 * MIN).unwrap(), 3 * MIN);
        // Off for a day.
        assert_eq!(
            db.advance_online(T0 + DAY_MS).unwrap(),
            3 * MIN + MAX_ONLINE_STEP_MS
        );
        // A clock set back changes nothing.
        assert_eq!(db.advance_online(T0).unwrap(), 3 * MIN + MAX_ONLINE_STEP_MS);
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(db.online_ms().unwrap(), 3 * MIN + MAX_ONLINE_STEP_MS);
    }

    /// The deferral's safeguards (ADR 0051): only the target or holding the
    /// file closes it; nothing restarts or extends it; it's eligible at once
    /// when the file is to copy, or after 24 hours online whatever the file
    /// is then, and stays so.
    #[test]
    fn a_deferral_is_bounded_and_nothing_resets_it() {
        use FileState::*;
        let day = DEFER_FOR_MS;
        // Begun under investigation; claims come and go, it stays put.
        let c = next_clock(None, Investigate, 0).unwrap();
        assert_eq!(
            c,
            Clock {
                since_ms: 0,
                eligible_ms: None
            }
        );
        let c = next_clock(Some(c), Unknown, day / 2).unwrap();
        let c = next_clock(Some(c), Investigate, day - 1).unwrap();
        assert_eq!(c.eligible_ms, None);
        // At 24 hours online, eligible, though claims still make the target.
        let c = next_clock(Some(c), Investigate, day + 5).unwrap();
        assert_eq!(
            c,
            Clock {
                since_ms: 0,
                eligible_ms: Some(day)
            }
        );
        // Claims afterwards don't take it back.
        assert_eq!(next_clock(Some(c), Unknown, 2 * day), Some(c));
        // To copy: eligible at once.
        let d = next_clock(None, Copy, 7).unwrap();
        assert_eq!(d.eligible_ms, Some(7));
        let d = next_clock(Some(d), Investigate, 9).unwrap();
        assert_eq!(d.eligible_ms, Some(7));
        // Enough closes it; falling short again begins a new one.
        assert_eq!(next_clock(Some(d), Enough, 10), None);
        assert_eq!(
            next_clock(None, Unknown, 11),
            Some(Clock {
                since_ms: 11,
                eligible_ms: None
            })
        );
    }

    /// What the node knows of a file it lacks: confirmations of peers out
    /// of reach lately aren't counted, claims count only unconfirmed and
    /// fresh, both yes and no are heard, and a holder must be ready.
    #[test]
    fn known_counts_confirmations_now_and_claims_apart() {
        let (_dir, db) = temp_db();
        let c = CommunityId::from_bytes([1; 32]);
        let f = blob(1);
        add_media(&db, &c, &f, 100, T0 - DAY_MS);
        for p in 1..=6 {
            add_reachable(&db, &c, &peer(p));
        }
        // 1 and 2 confirmed; 2 is out of reach lately.
        db.note_confirmed(&c, &f, &peer(1), T0 - DAY_MS).unwrap();
        db.note_confirmed(&c, &f, &peer(2), T0 - DAY_MS).unwrap();
        db.note_unreached(&c, &peer(2), T0 - 10 * MIN).unwrap();
        // 3 claims it now; 4 claimed it 3 hours ago; 5 says no.
        db.note_claims(&c, &peer(3), &[f], &[f], T0).unwrap();
        db.note_claims(&c, &peer(4), &[f], &[f], T0 - 3 * HOUR)
            .unwrap();
        db.note_claims(&c, &peer(5), &[f], &[], T0).unwrap();
        let (ready, known) = db.lacked_files(&c, T0).unwrap();
        assert_eq!(ready, 5, "peer 2 is out of reach");
        let k = known[0];
        assert_eq!((k.confirmed, k.claimed, k.heard), (1, 1, 2));
        assert!(k.holder && !k.stored);
        assert_eq!(k.posted_ms, Some(T0 - DAY_MS));
        // Reached again, 2 counts.
        db.note_reached(&c, &peer(2)).unwrap();
        assert_eq!(db.lacked_files(&c, T0).unwrap().1[0].confirmed, 2);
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

    /// Clocks close when the target is reached or the file is held, and go
    /// with the file's last record or the subscription: deleted files leave
    /// nothing behind.
    #[test]
    fn clocks_are_bounded_by_the_files_lacked() {
        let (_dir, db) = temp_db();
        let c = CommunityId::from_bytes([1; 32]);
        subscribe(&db, &c, true);
        for b in 1..=3 {
            add_media(&db, &c, &blob(b), 10, T0);
        }
        let states: Vec<_> = (1..=3).map(|b| (blob(b), FileState::Unknown)).collect();
        let d = db.update_deferrals(&c, &states, 0).unwrap();
        assert_eq!(d.began.len(), 3);
        assert_eq!(db.deferral_count().unwrap(), 3);
        // Read as they stand, for osp-sim, without moving them.
        assert_eq!(db.deferral_clocks(&c).unwrap(), d.clocks);
        // Again, nothing changes.
        let d = db.update_deferrals(&c, &states, 5).unwrap();
        assert!(d.began.is_empty() && d.closed.is_empty());
        // 1 reaches the target; 2 is held now.
        db.put_blob(&blob(2), BlobHold::community(&c), 10).unwrap();
        let d = db
            .update_deferrals(
                &c,
                &[(blob(1), FileState::Enough), (blob(3), FileState::Unknown)],
                6,
            )
            .unwrap();
        let mut closed: Vec<_> = d.closed.iter().map(|(b, _, w)| (*b, *w)).collect();
        closed.sort_by_key(|(b, _)| *b);
        assert_eq!(
            closed,
            vec![(blob(1), ClosedWhy::Confirmed), (blob(2), ClosedWhy::Held)]
        );
        assert_eq!(db.deferral_count().unwrap(), 1);
        // 3's record is deleted: its clock goes.
        remove_media(&db, &c, &blob(3));
        db.prune_scarcity(T0).unwrap();
        assert_eq!(db.deferral_count().unwrap(), 0);
        // And all of a community's go when it's unsubscribed.
        add_media(&db, &c, &blob(4), 10, T0);
        db.update_deferrals(&c, &[(blob(4), FileState::Unknown)], 7)
            .unwrap();
        subscribe(&db, &c, false);
        db.prune_scarcity(T0).unwrap();
        assert_eq!(db.deferral_count().unwrap(), 0);
    }

    /// The rolling allowances: a file's checks in any 24 hours, and the
    /// node's 600, with no burst at a UTC midnight.
    #[test]
    fn the_rolling_allowance_counts_the_last_24_hours() {
        let (_dir, db) = temp_db();
        let f = blob(1);
        assert_eq!(db.take_rolling_check(&f, T0, 2).unwrap(), None);
        assert_eq!(db.take_rolling_check(&f, T0 + HOUR, 2).unwrap(), None);
        assert_eq!(
            db.take_rolling_check(&f, T0 + 2 * HOUR, 2).unwrap(),
            Some(Spent::File)
        );
        // A third is allowed where the file has 3.
        assert_eq!(db.take_rolling_check(&f, T0 + 2 * HOUR, 3).unwrap(), None);
        // The first leaves the window 24 hours after it was taken.
        assert_eq!(
            db.take_rolling_check(&f, T0 + DAY_MS - 1, 3).unwrap(),
            Some(Spent::File)
        );
        assert_eq!(db.take_rolling_check(&f, T0 + DAY_MS, 3).unwrap(), None);
        let (node, files) = db.checks_in_window(T0 + DAY_MS + 1).unwrap();
        assert_eq!((node, files[&f]), (3, 3));
        // The node's 600.
        for i in 0..CHECKS_A_DAY - 3 {
            let b = BlobHash::from_bytes([(i % 200) as u8 + 10; 32]);
            assert_eq!(
                db.take_rolling_check(&b, T0 + DAY_MS + 2, 100).unwrap(),
                None
            );
        }
        assert_eq!(
            db.take_rolling_check(&blob(2), T0 + DAY_MS + 3, 2).unwrap(),
            Some(Spent::Node)
        );
        db.prune_scarcity(T0 + 3 * DAY_MS).unwrap();
        assert_eq!(db.checks_in_window(T0 + 3 * DAY_MS).unwrap().0, 0);
    }
}
