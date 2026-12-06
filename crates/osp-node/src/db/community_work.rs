//! Real community work (ADR 0048 §5.1, part 5.1b): what this node was
//! served, by which endpoint, on which day, and whose work that was.
//!
//! Jo's node pulls Alice's founding record of Gardeners from Bob's node,
//! which it lacked, and the record passes the checking path. That's an
//! item of work, noted with Bob's endpoint and today's UTC day by Jo's
//! clock (`note_work`). Jo's node doesn't yet know whose work Bob's
//! endpoint does today, so the item waits (`community_work_pending`). After
//! the round's pulls Jo's node asks Bob's endpoint `worker`, on a new
//! connection, and gets a day assignment, signed by that endpoint, naming
//! Bob, with Bob's profile binding the endpoint. Once it checks out
//! (`take_assignment`), the day goes to Bob, because the record's author is
//! Alice, not Bob (choice 2). Later items from Bob's endpoint that day are
//! credited at once, with no question.
//!
//! A second, different assignment for the same endpoint, community and day,
//! or bad data from the endpoint in the community, costs that endpoint:
//! the days its work credited go, and its work there doesn't count for 30
//! days. Only that endpoint's: a day Bob also earned through another of his
//! endpoints stays. A missing or late answer costs nothing.
//!
//! Every table is bounded per community and on the node, and none of them
//! is ever sent.

use std::collections::BTreeSet;

use anyhow::Result;
use iroh::{EndpointId, PublicKey};
use osp_proto::{
    BlobHash,
    community::CommunityId,
    standing::{DAY_MS, WORK_WINDOW_DAYS},
    work::{Candidate, KEPT_MS, day_of, day_worker},
};
use rusqlite::{OptionalExtension, Transaction, params};

use super::{Db, community_vouching::MAX_WORK_SUBJECTS};

/// Author sets kept for one waiting endpoint, community and day. More can
/// only miss a day, never credit a wrong one.
pub(crate) const MAX_AUTHOR_SETS: i64 = 8;
/// Endpoint-days waiting for an assignment, in one community and on the
/// node. The oldest day goes first.
pub(crate) const MAX_PENDING: i64 = 256;
pub(crate) const MAX_PENDING_ON_NODE: i64 = 4_096;
/// A waiting endpoint-day is asked again at most this often.
pub(crate) const ASK_EVERY_MS: i64 = 60 * 60 * 1000;
/// Questions a round, every community together.
pub(crate) const MAX_ASKS_A_ROUND: usize = 32;
/// Assignments kept, in one community and on the node, within the 30 days.
/// The oldest day goes first.
pub(crate) const MAX_ASSIGNMENTS: i64 = 4_096;
pub(crate) const MAX_ASSIGNMENTS_ON_NODE: i64 = 65_536;
/// Endpoints recorded as the source of one work row. A day is already
/// credited by then; past this, a penalty may miss one, never add one.
pub(crate) const MAX_SOURCES_A_ROW: i64 = 4;
/// Blocked endpoints kept, in one community and on the node. Past it the
/// one ending soonest goes, which only lets its work count sooner.
pub(crate) const MAX_BLOCKS: i64 = 256;
pub(crate) const MAX_BLOCKS_ON_NODE: i64 = 4_096;
/// The endpoint a fixture's work is recorded from, so a penalty never
/// touches it.
pub(crate) const FIXTURE_SOURCE: &str = "";

/// What became of a day assignment that checked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Taken {
    /// Kept; `credited` if a waiting item made the day the worker's.
    Kept { credited: bool },
    /// The same as one already kept.
    Same,
    /// Different from one already kept: the endpoint's penalty.
    Conflict,
}

/// One endpoint-day waiting for its assignment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Waiting {
    pub community: CommunityId,
    pub endpoint: EndpointId,
    pub day: i64,
}

fn authors_key(authors: &BTreeSet<PublicKey>) -> String {
    authors
        .iter()
        .map(|a| a.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn blocked(tx: &Transaction, community: &str, endpoint: &str, now: i64) -> Result<bool> {
    Ok(tx
        .query_row(
            "SELECT 1 FROM community_work_blocks
             WHERE community = ?1 AND endpoint = ?2 AND until_ms > ?3",
            params![community, endpoint, now],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Credits `subject` with `day` from `endpoint`: one work row a subject a
/// day, and the endpoint as one of its sources. The 30-day window and the
/// 1,000-subject bound as `note_work_day` (§5.1).
pub(super) fn credit(
    tx: &Transaction,
    community: &CommunityId,
    subject: &PublicKey,
    day: i64,
    endpoint: &str,
) -> Result<()> {
    let c = community.to_string();
    let s = subject.to_string();
    tx.execute(
        "INSERT OR IGNORE INTO community_work_days (community, subject, day)
         VALUES (?1, ?2, ?3)",
        params![c, s, day],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO community_work_sources (community, subject, day, endpoint)
         SELECT ?1, ?2, ?3, ?4
         WHERE (SELECT COUNT(*) FROM community_work_sources
                WHERE community = ?1 AND subject = ?2 AND day = ?3) < ?5",
        params![c, s, day, endpoint, MAX_SOURCES_A_ROW],
    )?;
    tx.execute(
        "DELETE FROM community_work_days WHERE day <= ?1",
        params![day - WORK_WINDOW_DAYS],
    )?;
    tx.execute(
        "DELETE FROM community_work_days WHERE community = ?1 AND subject IN (
             SELECT subject FROM community_work_days WHERE community = ?1
             GROUP BY subject
             ORDER BY COUNT(*) DESC, MAX(day) DESC, subject
             LIMIT -1 OFFSET ?2)",
        params![c, MAX_WORK_SUBJECTS],
    )?;
    Ok(())
}

/// Takes away what `endpoint`'s work credited in `community`, on `day` or,
/// with None, on every day: its sources go, and each work row left with no
/// source goes with them. Rows other endpoints also earned stay.
fn uncredit(tx: &Transaction, community: &str, endpoint: &str, day: Option<i64>) -> Result<()> {
    // Rows only this endpoint is a source of go, and their sources with
    // them (a trigger); then the endpoint's other sources.
    tx.execute(
        "DELETE FROM community_work_days
         WHERE community = ?1 AND (?3 IS NULL OR day = ?3)
           AND EXISTS (SELECT 1 FROM community_work_sources s
                       WHERE s.community = community_work_days.community
                         AND s.subject = community_work_days.subject
                         AND s.day = community_work_days.day AND s.endpoint = ?2)
           AND NOT EXISTS (SELECT 1 FROM community_work_sources s
                           WHERE s.community = community_work_days.community
                             AND s.subject = community_work_days.subject
                             AND s.day = community_work_days.day AND s.endpoint != ?2)",
        params![community, endpoint, day],
    )?;
    tx.execute(
        "DELETE FROM community_work_sources
         WHERE community = ?1 AND endpoint = ?2 AND (?3 IS NULL OR day = ?3)",
        params![community, endpoint, day],
    )?;
    Ok(())
}

/// `endpoint`'s work in `community` doesn't count until 30 days from `now`,
/// and its waiting items go. Within the bounds on blocks.
fn block(tx: &Transaction, community: &str, endpoint: &str, now: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO community_work_blocks (community, endpoint, until_ms)
         VALUES (?1, ?2, ?3)
         ON CONFLICT (community, endpoint) DO UPDATE
             SET until_ms = max(until_ms, excluded.until_ms)",
        params![community, endpoint, now + KEPT_MS],
    )?;
    tx.execute(
        "DELETE FROM community_work_pending WHERE community = ?1 AND endpoint = ?2",
        params![community, endpoint],
    )?;
    tx.execute(
        "DELETE FROM community_work_blocks WHERE until_ms <= ?1",
        params![now],
    )?;
    tx.execute(
        "DELETE FROM community_work_blocks WHERE community = ?1 AND rowid IN (
             SELECT rowid FROM community_work_blocks WHERE community = ?1
             ORDER BY until_ms DESC, endpoint LIMIT -1 OFFSET ?2)",
        params![community, MAX_BLOCKS],
    )?;
    tx.execute(
        "DELETE FROM community_work_blocks WHERE rowid IN (
             SELECT rowid FROM community_work_blocks
             ORDER BY until_ms DESC, community, endpoint LIMIT -1 OFFSET ?1)",
        params![MAX_BLOCKS_ON_NODE],
    )?;
    Ok(())
}

/// Credits the day if some waiting item of the endpoint-day has no author
/// who is `worker`, then lets the endpoint-day's items go. True if it did.
fn settle(tx: &Transaction, w: &Waiting, worker: &PublicKey) -> Result<bool> {
    let c = w.community.to_string();
    let e = w.endpoint.to_string();
    let sets: Vec<String> = tx
        .prepare(
            "SELECT authors FROM community_work_pending
             WHERE community = ?1 AND endpoint = ?2 AND day = ?3",
        )?
        .query_map(params![c, e, w.day], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let me = worker.to_string();
    let credited = sets.iter().any(|set| !set.split(',').any(|a| a == me));
    if credited {
        credit(tx, &w.community, worker, w.day, &e)?;
    }
    tx.execute(
        "DELETE FROM community_work_pending
         WHERE community = ?1 AND endpoint = ?2 AND day = ?3",
        params![c, e, w.day],
    )?;
    Ok(credited)
}

impl Db {
    /// Notes an item of qualifying work `endpoint` served this node in
    /// `community` on `day` (UTC, by this node's clock, when it came), with
    /// the authors of what it served. Credited at once if the endpoint's
    /// assignment for the day is held; otherwise it waits. Nothing from an
    /// endpoint whose work doesn't count here now, or with no authors.
    pub(crate) fn note_work(
        &self,
        community: &CommunityId,
        endpoint: &EndpointId,
        day: i64,
        authors: &BTreeSet<PublicKey>,
        now: i64,
    ) -> Result<()> {
        if authors.is_empty() {
            return Ok(());
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let e = endpoint.to_string();
        if blocked(&tx, &c, &e, now)? {
            return Ok(());
        }
        let held: Option<(String, bool)> = tx
            .query_row(
                "SELECT identity, conflicted FROM community_work_assignments
                 WHERE community = ?1 AND endpoint = ?2 AND day = ?3",
                params![c, e, day],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match held {
            Some((_, true)) => {}
            Some((worker, false)) => {
                if !authors.iter().any(|a| a.to_string() == worker) {
                    credit(&tx, community, &worker.parse()?, day, &e)?;
                }
            }
            None => {
                tx.execute(
                    "INSERT OR IGNORE INTO community_work_pending
                         (community, endpoint, day, authors, noted_ms)
                     SELECT ?1, ?2, ?3, ?4, ?5
                     WHERE (SELECT COUNT(*) FROM community_work_pending
                            WHERE community = ?1 AND endpoint = ?2 AND day = ?3) < ?6",
                    params![c, e, day, authors_key(authors), now, MAX_AUTHOR_SETS],
                )?;
                // The bounds, on endpoint-days: the oldest day goes first.
                for (limit, scope) in [(MAX_PENDING, Some(&c)), (MAX_PENDING_ON_NODE, None)] {
                    tx.execute(
                        "DELETE FROM community_work_pending
                         WHERE (community, endpoint, day) IN (
                             SELECT community, endpoint, day FROM community_work_pending
                             WHERE ?1 IS NULL OR community = ?1
                             GROUP BY community, endpoint, day
                             ORDER BY day DESC, MIN(noted_ms) DESC, community, endpoint
                             LIMIT -1 OFFSET ?2)",
                        params![scope, limit],
                    )?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Endpoint-days waiting for their assignment that are due a question
    /// at `now`: not asked in the last hour, at most `limit`, the oldest
    /// first. Those whose day is 2 days past go first, uncredited.
    pub(crate) fn work_to_ask(&self, now: i64, limit: usize) -> Result<Vec<Waiting>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM community_work_pending WHERE day < ?1",
            params![day_of(now) - 1],
        )?;
        tx.execute(
            "DELETE FROM community_work_asks WHERE NOT EXISTS (
                 SELECT 1 FROM community_work_pending p
                 WHERE p.community = community_work_asks.community
                   AND p.endpoint = community_work_asks.endpoint
                   AND p.day = community_work_asks.day)",
            [],
        )?;
        let rows: Vec<(String, String, i64)> = tx
            .prepare(
                "SELECT p.community, p.endpoint, p.day FROM community_work_pending p
                 LEFT JOIN community_work_asks a
                     ON a.community = p.community AND a.endpoint = p.endpoint
                    AND a.day = p.day
                 WHERE a.asked_ms IS NULL OR a.asked_ms <= ?1
                 GROUP BY p.community, p.endpoint, p.day
                 ORDER BY p.day, MIN(p.noted_ms), p.community, p.endpoint
                 LIMIT ?2",
            )?
            .query_map(params![now - ASK_EVERY_MS, limit as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        tx.commit()?;
        rows.into_iter()
            .map(|(c, e, day)| {
                Ok(Waiting {
                    community: c.parse()?,
                    endpoint: e.parse()?,
                    day,
                })
            })
            .collect()
    }

    /// Notes that `w` was asked at `now`, so it isn't asked again for an
    /// hour, whatever the answer.
    pub(crate) fn work_asked(&self, w: &Waiting, now: i64) -> Result<()> {
        self.conn().execute(
            "INSERT INTO community_work_asks (community, endpoint, day, asked_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (community, endpoint, day) DO UPDATE SET asked_ms = excluded.asked_ms",
            params![w.community.to_string(), w.endpoint.to_string(), w.day, now],
        )?;
        Ok(())
    }

    /// Takes the day assignment of `w`'s endpoint, community and day, naming
    /// `worker`: its caller checked it names exactly those, is signed by
    /// that endpoint, and is bound by the worker's latest profile. The
    /// first kept for the three holds for 30 days; a different one later is
    /// the endpoint's penalty: nothing it credited that day stays, and its
    /// work there doesn't count for 30 days.
    pub(crate) fn take_assignment(
        &self,
        w: &Waiting,
        worker: &PublicKey,
        now: i64,
    ) -> Result<Taken> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = w.community.to_string();
        let e = w.endpoint.to_string();
        let held: Option<(String, bool)> = tx
            .query_row(
                "SELECT identity, conflicted FROM community_work_assignments
                 WHERE community = ?1 AND endpoint = ?2 AND day = ?3",
                params![c, e, w.day],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let taken = match held {
            Some((_, true)) => Taken::Conflict,
            Some((held, false)) if held != worker.to_string() => {
                tx.execute(
                    "UPDATE community_work_assignments SET conflicted = 1
                     WHERE community = ?1 AND endpoint = ?2 AND day = ?3",
                    params![c, e, w.day],
                )?;
                uncredit(&tx, &c, &e, Some(w.day))?;
                block(&tx, &c, &e, now)?;
                Taken::Conflict
            }
            Some(_) => {
                if !blocked(&tx, &c, &e, now)? {
                    settle(&tx, w, worker)?;
                }
                Taken::Same
            }
            None => {
                tx.execute(
                    "INSERT INTO community_work_assignments
                         (community, endpoint, day, identity, conflicted)
                     VALUES (?1, ?2, ?3, ?4, 0)",
                    params![c, e, w.day, worker.to_string()],
                )?;
                prune_assignments(&tx, &c, now)?;
                let credited = !blocked(&tx, &c, &e, now)? && settle(&tx, w, worker)?;
                Taken::Kept { credited }
            }
        };
        tx.commit()?;
        Ok(taken)
    }

    /// `endpoint` sent bytes not matching their hash in `community` (ADR
    /// 0047, rule 12): every day its work credited here goes, and its work
    /// doesn't count for 30 days. Days other endpoints earned stay.
    pub(crate) fn work_bad_data(
        &self,
        community: &CommunityId,
        endpoint: &EndpointId,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let e = endpoint.to_string();
        uncredit(&tx, &c, &e, None)?;
        block(&tx, &c, &e, now)?;
        tx.commit()?;
        Ok(())
    }

    /// The day's worker this node gives `community` on `day`, fixed the
    /// first time it's read and never changed (ADR 0048, "A shared node").
    /// A node carries one identity, its owner, so for now that's who it
    /// is; the rule is `day_worker`'s, with the days given lately.
    pub(crate) fn day_worker(
        &self,
        community: &CommunityId,
        day: i64,
        owner: &PublicKey,
        now: i64,
    ) -> Result<PublicKey> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let fixed: Option<String> = tx
            .query_row(
                "SELECT identity FROM community_day_workers WHERE community = ?1 AND day = ?2",
                params![c, day],
                |r| r.get(0),
            )
            .optional()?;
        let worker = match fixed {
            Some(w) => w.parse()?,
            None => {
                let recent: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM community_day_workers
                     WHERE community = ?1 AND identity = ?2 AND day < ?3 AND day >= ?3 - 30",
                    params![c, owner.to_string(), day],
                    |r| r.get(0),
                )?;
                let standing = super::community_standing::read(&tx, community, owner)?;
                let standing_until = match standing.status {
                    osp_proto::standing::Status::Member { valid_until } => Some(valid_until),
                    _ => None,
                };
                let worker = day_worker(&[Candidate {
                    identity: *owner,
                    standing_until,
                    recent_days: recent.clamp(0, 30) as u32,
                }])
                .unwrap_or(*owner);
                tx.execute(
                    "INSERT INTO community_day_workers (community, day, identity)
                     VALUES (?1, ?2, ?3)",
                    params![c, day, worker.to_string()],
                )?;
                worker
            }
        };
        // Kept 30 days, for "fewest days lately".
        tx.execute(
            "DELETE FROM community_day_workers WHERE day < ?1",
            params![day_of(now) - 30],
        )?;
        tx.commit()?;
        Ok(worker)
    }

    /// Fixes today's and tomorrow's day workers of every active
    /// subscription, so each is set before its day starts.
    pub(crate) fn fix_day_workers(&self, owner: &PublicKey, now: i64) -> Result<()> {
        let active: Vec<CommunityId> = self
            .subscriptions()?
            .into_iter()
            .filter(|s| s.state == osp_proto::rpc::SubscriptionState::Active)
            .map(|s| s.community)
            .collect();
        for c in active {
            for day in [day_of(now), day_of(now) + 1] {
                self.day_worker(&c, day, owner, now)?;
            }
        }
        Ok(())
    }

    /// The authors of the records in `community` naming `blob`: whose file
    /// it is, for choice 2.
    pub(crate) fn file_authors(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<BTreeSet<PublicKey>> {
        let rows: Vec<String> = self
            .conn()
            .prepare(
                "SELECT DISTINCT r.actor FROM community_media m
                 JOIN community_records r ON r.id = m.record
                 WHERE m.community = ?1 AND m.blob = ?2",
            )?
            .query_map(params![community.to_string(), blob.to_string()], |r| {
                r.get(0)
            })?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter().map(|a| Ok(a.parse()?)).collect()
    }

    /// The UTC days `subject` has in this node's work table for
    /// `community`, and from how many sources, for tests.
    #[cfg(any(test, feature = "community-fixtures"))]
    pub(crate) fn work_rows(
        &self,
        community: &CommunityId,
        subject: &PublicKey,
    ) -> Result<Vec<(i64, i64)>> {
        Ok(self
            .conn()
            .prepare(
                "SELECT w.day, (SELECT COUNT(*) FROM community_work_sources s
                                WHERE s.community = w.community AND s.subject = w.subject
                                  AND s.day = w.day)
                 FROM community_work_days w
                 WHERE w.community = ?1 AND w.subject = ?2 ORDER BY w.day",
            )?
            .query_map(params![community.to_string(), subject.to_string()], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
}

/// Assignments past the 30 days go, then past the bounds the oldest days.
fn prune_assignments(tx: &Transaction, community: &str, now: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM community_work_assignments WHERE day <= ?1",
        params![day_of(now) - KEPT_MS / DAY_MS],
    )?;
    tx.execute(
        "DELETE FROM community_work_assignments WHERE community = ?1 AND rowid IN (
             SELECT rowid FROM community_work_assignments WHERE community = ?1
             ORDER BY day DESC, endpoint LIMIT -1 OFFSET ?2)",
        params![community, MAX_ASSIGNMENTS],
    )?;
    tx.execute(
        "DELETE FROM community_work_assignments WHERE rowid IN (
             SELECT rowid FROM community_work_assignments
             ORDER BY day DESC, community, endpoint LIMIT -1 OFFSET ?1)",
        params![MAX_ASSIGNMENTS_ON_NODE],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::*;

    const T: i64 = 20_000 * DAY_MS + 12 * 60 * 60 * 1000;

    fn key(byte: u8) -> SecretKey {
        SecretKey::from_bytes(&[byte; 32])
    }

    fn open(dir: &tempfile::TempDir) -> Db {
        Db::open(&dir.path().join("node.db")).unwrap()
    }

    fn gardeners() -> CommunityId {
        CommunityId::from_bytes([7; 32])
    }

    fn by(keys: &[u8]) -> BTreeSet<PublicKey> {
        keys.iter().map(|k| key(*k).public()).collect()
    }

    fn waiting(endpoint: u8, day: i64) -> Waiting {
        Waiting {
            community: gardeners(),
            endpoint: key(endpoint).public(),
            day,
        }
    }

    fn rows(db: &Db, subject: u8) -> Vec<(i64, i64)> {
        db.work_rows(&gardeners(), &key(subject).public()).unwrap()
    }

    fn pending(db: &Db) -> i64 {
        db.conn()
            .query_row(
                "SELECT COUNT(DISTINCT community || endpoint || day) FROM community_work_pending",
                [],
                |r| r.get(0),
            )
            .unwrap()
    }

    // Bob = 2, his endpoints 20 and 21; Alice = 1; Sam = 4; Kim = 5.

    #[test]
    fn work_waits_for_its_assignment_then_goes_to_the_worker_unless_it_was_theirs() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        let c = gardeners();
        let day = day_of(T);
        // Bob's endpoint served Alice's record: it waits, credits nobody.
        db.note_work(&c, &key(20).public(), day, &by(&[1]), T)
            .unwrap();
        assert_eq!(rows(&db, 2), []);
        assert_eq!(db.work_to_ask(T, 32).unwrap(), [waiting(20, day)]);
        assert_eq!(
            db.take_assignment(&waiting(20, day), &key(2).public(), T)
                .unwrap(),
            Taken::Kept { credited: true }
        );
        assert_eq!(rows(&db, 2), [(day, 1)]);
        assert_eq!(pending(&db), 0);
        // Later that day, held: at once, no question.
        db.note_work(&c, &key(20).public(), day, &by(&[4]), T + 1)
            .unwrap();
        assert_eq!(pending(&db), 0);
        assert_eq!(rows(&db, 2), [(day, 1)]);
        // Only Bob's own records, from another endpoint: nothing (choice 2).
        db.note_work(&c, &key(21).public(), day + 1, &by(&[2]), T + DAY_MS)
            .unwrap();
        db.take_assignment(&waiting(21, day + 1), &key(2).public(), T + DAY_MS)
            .unwrap();
        assert_eq!(rows(&db, 2), [(day, 1)]);
        // A file Bob and Sam both named is still Bob's.
        db.note_work(&c, &key(21).public(), day + 1, &by(&[2, 4]), T + DAY_MS)
            .unwrap();
        assert_eq!(rows(&db, 2), [(day, 1)]);
        // Nothing with no authors.
        db.note_work(&c, &key(22).public(), day, &by(&[]), T)
            .unwrap();
        assert_eq!(pending(&db), 0);
    }

    #[test]
    fn work_counts_on_the_day_it_came_not_when_the_answer_did() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        let day = day_of(T);
        let before_midnight = (day + 1) * DAY_MS - 1;
        db.note_work(
            &gardeners(),
            &key(20).public(),
            day,
            &by(&[1]),
            before_midnight,
        )
        .unwrap();
        // Answered after midnight.
        let after = (day + 1) * DAY_MS + 5;
        assert_eq!(db.work_to_ask(after, 32).unwrap(), [waiting(20, day)]);
        db.take_assignment(&waiting(20, day), &key(2).public(), after)
            .unwrap();
        assert_eq!(rows(&db, 2), [(day, 1)]);
    }

    #[test]
    fn a_missing_answer_costs_nothing_and_waits_two_days_asked_hourly() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        let day = day_of(T);
        db.note_work(&gardeners(), &key(20).public(), day, &by(&[1]), T)
            .unwrap();
        let w = db.work_to_ask(T, 32).unwrap();
        db.work_asked(&w[0], T).unwrap();
        // No answer: not asked again within the hour, then asked.
        assert_eq!(db.work_to_ask(T + ASK_EVERY_MS - 1, 32).unwrap(), []);
        assert_eq!(db.work_to_ask(T + ASK_EVERY_MS, 32).unwrap(), w);
        // Not blocked: work from it still waits to be credited.
        db.note_work(&gardeners(), &key(20).public(), day, &by(&[4]), T + 1)
            .unwrap();
        assert_eq!(pending(&db), 1);
        // Two days past, it goes, uncredited, and nobody is blocked.
        assert_eq!(db.work_to_ask(T + 2 * DAY_MS, 32).unwrap(), []);
        assert_eq!(pending(&db), 0);
        db.note_work(
            &gardeners(),
            &key(20).public(),
            day + 2,
            &by(&[1]),
            T + 2 * DAY_MS,
        )
        .unwrap();
        db.take_assignment(&waiting(20, day + 2), &key(2).public(), T + 2 * DAY_MS)
            .unwrap();
        assert_eq!(rows(&db, 2), [(day + 2, 1)]);
    }

    #[test]
    fn a_changed_assignment_costs_only_that_endpoints_day_and_30_days_of_its_work() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        let c = gardeners();
        let day = day_of(T);
        // Bob earns yesterday from endpoint 20, and today from both 20
        // and 21.
        for (e, d) in [(20, day - 1), (20, day), (21, day)] {
            db.note_work(&c, &key(e).public(), d, &by(&[1]), T).unwrap();
            db.take_assignment(&waiting(e, d), &key(2).public(), T)
                .unwrap();
        }
        assert_eq!(rows(&db, 2), [(day - 1, 1), (day, 2)]);
        // Endpoint 20 now says today was Sam's.
        assert_eq!(
            db.take_assignment(&waiting(20, day), &key(4).public(), T)
                .unwrap(),
            Taken::Conflict
        );
        // Today stays Bob's through 21; yesterday through 20 stays too.
        assert_eq!(rows(&db, 2), [(day - 1, 1), (day, 1)]);
        assert_eq!(rows(&db, 4), []);
        // Its work doesn't count here for 30 days, then does.
        db.note_work(&c, &key(20).public(), day + 1, &by(&[1]), T + DAY_MS)
            .unwrap();
        assert_eq!(pending(&db), 0);
        let later = T + KEPT_MS;
        db.note_work(&c, &key(20).public(), day_of(later), &by(&[1]), later)
            .unwrap();
        assert_eq!(pending(&db), 1);
        // Asking the same again is still the conflict, never credit.
        assert_eq!(
            db.take_assignment(&waiting(20, day), &key(2).public(), T)
                .unwrap(),
            Taken::Conflict
        );
    }

    #[test]
    fn bad_data_takes_only_what_that_endpoint_earned() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        let c = gardeners();
        let day = day_of(T);
        for (e, d) in [(20, day - 2), (20, day - 1), (21, day - 1)] {
            db.note_work(&c, &key(e).public(), d, &by(&[1]), T).unwrap();
            db.take_assignment(&waiting(e, d), &key(2).public(), T)
                .unwrap();
        }
        // A fixture's day is never touched.
        db.note_work_day(&c, &key(2).public(), (day - 3) * DAY_MS)
            .unwrap();
        db.note_work(&c, &key(20).public(), day, &by(&[1]), T)
            .unwrap();
        db.work_bad_data(&c, &key(20).public(), T).unwrap();
        assert_eq!(rows(&db, 2), [(day - 3, 1), (day - 1, 1)]);
        assert_eq!(pending(&db), 0, "its waiting work goes");
        db.note_work(&c, &key(20).public(), day, &by(&[1]), T + 1)
            .unwrap();
        assert_eq!(pending(&db), 0, "and none counts for 30 days");
        // Another community isn't touched.
        let other = CommunityId::from_bytes([8; 32]);
        db.note_work(&other, &key(20).public(), day, &by(&[1]), T + 1)
            .unwrap();
        assert_eq!(pending(&db), 1);
    }

    #[test]
    fn assignments_conflicts_and_blocks_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let day = day_of(T);
        {
            let db = open(&dir);
            for e in [20, 21] {
                db.note_work(&gardeners(), &key(e).public(), day, &by(&[1]), T)
                    .unwrap();
                db.take_assignment(&waiting(e, day), &key(2).public(), T)
                    .unwrap();
            }
            db.take_assignment(&waiting(21, day), &key(4).public(), T)
                .unwrap();
        }
        let db = open(&dir);
        // Kept: credited at once, no question.
        db.note_work(&gardeners(), &key(20).public(), day, &by(&[4]), T + 1)
            .unwrap();
        assert_eq!(pending(&db), 0);
        // Still a conflict, still blocked.
        assert_eq!(
            db.take_assignment(&waiting(21, day), &key(2).public(), T + 1)
                .unwrap(),
            Taken::Conflict
        );
        db.note_work(&gardeners(), &key(21).public(), day, &by(&[1]), T + 1)
            .unwrap();
        assert_eq!(pending(&db), 0);
        assert_eq!(rows(&db, 2), [(day, 1)]);
    }

    #[test]
    fn every_table_is_bounded_whatever_the_number_of_endpoints() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        let c = gardeners();
        let day = day_of(T);
        let endpoint = |i: u32| {
            let mut b = [100u8; 32];
            b[..4].copy_from_slice(&i.to_be_bytes());
            SecretKey::from_bytes(&b).public()
        };
        // Author sets: 8 for one endpoint-day.
        for a in 1..=12u8 {
            db.note_work(&c, &key(20).public(), day, &by(&[a]), T)
                .unwrap();
        }
        let sets: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM community_work_pending", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(sets, MAX_AUTHOR_SETS);
        // Endpoint-days: 256 a community, the oldest day going first.
        for i in 0..300 {
            db.note_work(&c, &endpoint(i), day, &by(&[1]), T + i64::from(i))
                .unwrap();
        }
        assert_eq!(pending(&db), MAX_PENDING);
        // And 4,096 on the node.
        for k in 0..20u8 {
            let other = CommunityId::from_bytes([k + 10; 32]);
            for i in 0..256 {
                db.note_work(&other, &endpoint(i), day, &by(&[1]), T)
                    .unwrap();
            }
        }
        assert_eq!(pending(&db), MAX_PENDING_ON_NODE);
        // Blocks: 256 a community.
        for i in 0..300 {
            db.work_bad_data(&c, &endpoint(i), T + i64::from(i))
                .unwrap();
        }
        let blocks: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM community_work_blocks", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(blocks, MAX_BLOCKS);
        // Sources: at most 4 a work row.
        for i in 1000..1010 {
            db.note_work(&c, &endpoint(i), day - 1, &by(&[1]), T)
                .unwrap();
            db.take_assignment(
                &Waiting {
                    community: c,
                    endpoint: endpoint(i),
                    day: day - 1,
                },
                &key(2).public(),
                T,
            )
            .unwrap();
        }
        assert_eq!(rows(&db, 2), [(day - 1, MAX_SOURCES_A_ROW)]);
    }

    #[test]
    fn the_days_worker_is_fixed_once_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (kim, sam) = (key(5).public(), key(4).public());
        let day = day_of(T);
        {
            let db = open(&dir);
            assert_eq!(db.day_worker(&gardeners(), day, &kim, T).unwrap(), kim);
        }
        let db = open(&dir);
        // Fixed: whoever asks, and even were the owner someone else now.
        assert_eq!(db.day_worker(&gardeners(), day, &sam, T).unwrap(), kim);
        assert_eq!(db.day_worker(&gardeners(), day + 1, &sam, T).unwrap(), sam);
        // Kept 30 days.
        let later = T + 31 * DAY_MS;
        db.day_worker(&gardeners(), day_of(later), &sam, later)
            .unwrap();
        assert_eq!(db.day_worker(&gardeners(), day, &sam, later).unwrap(), sam);
    }
}
