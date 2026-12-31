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

use super::{Db, community_vouching::MAX_WORK_SUBJECTS, now_ms};
use crate::standing_events::{AtLimit, Batch, Noted, Removal, StandingEvent, WorkCall};

/// Author sets kept for one waiting endpoint, community and day. More can
/// only miss a day, never credit a wrong one.
pub(crate) const MAX_AUTHOR_SETS: i64 = 8;
/// Authors kept in one set. An item with more is kept as [`ANY_AUTHOR`],
/// which counts as including the worker: truncating can only miss a day,
/// never credit someone's own content. So a set is at most about 260
/// bytes, and the table at most about 8.5 MB on the node.
pub(crate) const MAX_SET_AUTHORS: usize = 4;
pub(crate) const ANY_AUTHOR: &str = "*";
/// Endpoint-days waiting for an assignment, in one community and on the
/// node. The oldest day goes first.
pub(crate) const MAX_PENDING: i64 = 256;
pub(crate) const MAX_PENDING_ON_NODE: i64 = 4_096;
/// A waiting endpoint-day is asked again at most this often.
pub(crate) const ASK_EVERY_MS: i64 = 60 * 60 * 1000;
/// Questions a round, every community together.
pub(crate) const MAX_ASKS_A_ROUND: usize = 32;
/// Assignments kept, in one community and on the node, within the 30 days.
/// Past it the oldest day goes, but never today's or yesterday's: only
/// those can still be answered, so keeping them is what stops one endpoint,
/// community and day crediting two identities here. With the table full of
/// those, a new assignment is declined, and its work credits nobody.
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
#[cfg(any(test, feature = "community-fixtures"))]
pub(crate) const FIXTURE_SOURCE: &str = "";

/// The sizes of a community's work tables at a node, each against its
/// bound in one community (`WorkTables::BOUNDS`). For `osp-sim`'s reports.
#[cfg(feature = "community-fixtures")]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkTables {
    /// Subjects with credited days, and their rows: a subject's UTC day
    /// each. Rows have no bound of their own.
    pub subjects: u64,
    pub rows: u64,
    /// Endpoint-days waiting for an assignment, and the most author sets
    /// one of them holds.
    pub waiting: u64,
    pub most_sets: u64,
    /// Assignments kept, and endpoints blocked.
    pub assignments: u64,
    pub blocks: u64,
}

#[cfg(feature = "community-fixtures")]
impl WorkTables {
    /// Each table's bound in one community; 0 for rows, which have none.
    pub const BOUNDS: Self = Self {
        subjects: MAX_WORK_SUBJECTS as u64,
        rows: 0,
        waiting: MAX_PENDING as u64,
        most_sets: MAX_AUTHOR_SETS as u64,
        assignments: MAX_ASSIGNMENTS as u64,
        blocks: MAX_BLOCKS as u64,
    };
}

/// What became of a day assignment that checked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Taken {
    /// Kept; `credited` if a waiting item made the day the worker's.
    Kept { credited: bool },
    /// The same as one already kept.
    Same,
    /// Different from one already kept: the endpoint's penalty.
    Conflict,
    /// Not kept: the table was full of assignments that mustn't go, as
    /// it held then. No credit.
    Declined(AtLimit),
    /// The same as one kept but no longer used: no credit.
    Stopped,
}

/// A kept assignment's state.
const KEPT: i64 = 0;
const CONFLICTED: i64 = 1;
const STOPPED: i64 = 2;

/// A day assignment that checked out, as taken: the worker, when the
/// profile that bound the endpoint was published, and when the key that
/// signed that profile was certified (None for the identity key itself).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Answered {
    pub worker: PublicKey,
    pub profile_ms: i64,
    pub key_ms: Option<i64>,
}

/// A kept assignment, as read back.
struct Held {
    identity: String,
    state: i64,
    profile_ms: i64,
    key_ms: Option<i64>,
}

/// One endpoint-day waiting for its assignment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Waiting {
    pub community: CommunityId,
    pub endpoint: EndpointId,
    pub day: i64,
}

fn authors_key(authors: &BTreeSet<PublicKey>) -> String {
    if authors.len() > MAX_SET_AUTHORS {
        return ANY_AUTHOR.to_string();
    }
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
    log: &mut Batch,
) -> Result<()> {
    let c = community.to_string();
    let s = subject.to_string();
    let new_day = tx.execute(
        "INSERT OR IGNORE INTO community_work_days (community, subject, day)
         VALUES (?1, ?2, ?3)",
        params![c, s, day],
    )? > 0;
    tx.execute(
        "INSERT OR IGNORE INTO community_work_sources (community, subject, day, endpoint)
         SELECT ?1, ?2, ?3, ?4
         WHERE (SELECT COUNT(*) FROM community_work_sources
                WHERE community = ?1 AND subject = ?2 AND day = ?3) < ?5",
        params![c, s, day, endpoint, MAX_SOURCES_A_ROW],
    )?;
    if log.on {
        let source_kept = tx
            .query_row(
                "SELECT 1 FROM community_work_sources
                 WHERE community = ?1 AND subject = ?2 AND day = ?3 AND endpoint = ?4",
                params![c, s, day, endpoint],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        log.push(|| StandingEvent::Credited {
            community: *community,
            subject: *subject,
            day,
            endpoint: endpoint.to_string(),
            new_day,
            source_kept,
            at_ms: now_ms(),
        });
        log_removed(
            tx,
            "SELECT community, subject, day FROM community_work_days WHERE day <= ?1",
            params![day - WORK_WINDOW_DAYS],
            Removal::Age,
            None,
            log,
        )?;
    }
    tx.execute(
        "DELETE FROM community_work_days WHERE day <= ?1",
        params![day - WORK_WINDOW_DAYS],
    )?;
    const OVER_BOUND: &str = "SELECT subject FROM community_work_days WHERE community = ?1
             GROUP BY subject
             ORDER BY COUNT(*) DESC, MAX(day) DESC, subject
             LIMIT -1 OFFSET ?2";
    if log.on {
        let subjects: i64 = tx.query_row(
            "SELECT COUNT(DISTINCT subject) FROM community_work_days WHERE community = ?1",
            params![c],
            |r| r.get(0),
        )?;
        log_removed(
            tx,
            &format!(
                "SELECT community, subject, day FROM community_work_days
                 WHERE community = ?1 AND subject IN ({OVER_BOUND})"
            ),
            params![c, MAX_WORK_SUBJECTS],
            Removal::Bound,
            Some(AtLimit {
                held: subjects.max(0) as u64,
                bound: MAX_WORK_SUBJECTS as u64,
                on_node: false,
            }),
            log,
        )?;
    }
    tx.execute(
        &format!(
            "DELETE FROM community_work_days WHERE community = ?1 AND subject IN ({OVER_BOUND})"
        ),
        params![c, MAX_WORK_SUBJECTS],
    )?;
    Ok(())
}

/// Logs, as gone for `removal`, the work rows `query` reads: `community,
/// subject, day`, with the table at its bound if a bound removed them.
/// Called just before the same rows are deleted.
fn log_removed(
    tx: &Transaction,
    query: &str,
    args: impl rusqlite::Params,
    removal: Removal,
    limit: Option<AtLimit>,
    log: &mut Batch,
) -> Result<()> {
    let rows: Vec<(String, String, i64)> = tx
        .prepare(query)?
        .query_map(args, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let at_ms = now_ms();
    for (c, s, day) in rows {
        let (Ok(community), Ok(subject)) = (c.parse(), s.parse()) else {
            continue;
        };
        log.push(|| StandingEvent::Removed {
            community,
            subject,
            day,
            removal,
            limit,
            at_ms,
        });
    }
    Ok(())
}

/// Takes away what `endpoint`'s work credited in `community`, on `day` or,
/// with None, on every day: its sources go, and each work row left with no
/// source goes with them. Rows other endpoints also earned stay.
fn uncredit(
    tx: &Transaction,
    community: &str,
    endpoint: &str,
    day: Option<i64>,
    removal: Removal,
    log: &mut Batch,
) -> Result<()> {
    // Rows only this endpoint is a source of go, and their sources with
    // them (a trigger); then the endpoint's other sources.
    const ONLY_THIS: &str = "community = ?1 AND (?3 IS NULL OR day = ?3)
           AND EXISTS (SELECT 1 FROM community_work_sources s
                       WHERE s.community = community_work_days.community
                         AND s.subject = community_work_days.subject
                         AND s.day = community_work_days.day AND s.endpoint = ?2)
           AND NOT EXISTS (SELECT 1 FROM community_work_sources s
                           WHERE s.community = community_work_days.community
                             AND s.subject = community_work_days.subject
                             AND s.day = community_work_days.day AND s.endpoint != ?2)";
    if log.on {
        let sources: Vec<(String, i64)> = tx
            .prepare(
                "SELECT subject, day FROM community_work_sources
                 WHERE community = ?1 AND endpoint = ?2 AND (?3 IS NULL OR day = ?3)",
            )?
            .query_map(params![community, endpoint, day], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let at_ms = now_ms();
        for (subject, d) in sources {
            if let (Ok(c), Ok(subject)) = (community.parse(), subject.parse()) {
                log.push(|| StandingEvent::SourceRemoved {
                    community: c,
                    subject,
                    day: d,
                    endpoint: endpoint.to_string(),
                    removal,
                    at_ms,
                });
            }
        }
        log_removed(
            tx,
            &format!("SELECT community, subject, day FROM community_work_days WHERE {ONLY_THIS}"),
            params![community, endpoint, day],
            removal,
            None,
            log,
        )?;
    }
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
fn block(
    tx: &Transaction,
    community: &str,
    endpoint: &str,
    now: i64,
    removal: Removal,
    log: &mut Batch,
) -> Result<()> {
    tx.execute(
        "INSERT INTO community_work_blocks (community, endpoint, until_ms)
         VALUES (?1, ?2, ?3)
         ON CONFLICT (community, endpoint) DO UPDATE
             SET until_ms = max(until_ms, excluded.until_ms)",
        params![community, endpoint, now + KEPT_MS],
    )?;
    if log.on
        && let (Ok(c), Ok(e)) = (community.parse(), endpoint.parse())
    {
        let until_ms: i64 = tx.query_row(
            "SELECT until_ms FROM community_work_blocks WHERE community = ?1 AND endpoint = ?2",
            params![community, endpoint],
            |r| r.get(0),
        )?;
        log.push(|| StandingEvent::Blocked {
            community: c,
            endpoint: e,
            until_ms,
            removal,
            at_ms: now,
        });
    }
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
fn settle(tx: &Transaction, w: &Waiting, worker: &PublicKey, log: &mut Batch) -> Result<bool> {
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
    let credited = sets
        .iter()
        .any(|set| set != ANY_AUTHOR && !set.split(',').any(|a| a == me));
    if credited {
        credit(tx, &w.community, worker, w.day, &e, log)?;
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
    /// assignment for the day is held and still bound; otherwise it waits.
    /// Nothing from an endpoint whose work doesn't count here now, or with
    /// no authors.
    pub(crate) fn note_work(
        &self,
        community: &CommunityId,
        endpoint: &EndpointId,
        day: i64,
        authors: &BTreeSet<PublicKey>,
        now: i64,
    ) -> Result<()> {
        self.note_work_since(community, endpoint, day, authors, now, now)
    }

    /// The same for work done at `at` that counts only `now`, once all that
    /// came with it has been checked (`community_answers`). None is noted
    /// from an endpoint whose work didn't count then either.
    pub(crate) fn note_work_since(
        &self,
        community: &CommunityId,
        endpoint: &EndpointId,
        day: i64,
        authors: &BTreeSet<PublicKey>,
        at: i64,
        now: i64,
    ) -> Result<()> {
        if authors.is_empty() {
            return Ok(());
        }
        let _timer = self.standing_log().time_work(WorkCall::Noting);
        let held = self.held_assignment(community, endpoint, day)?;
        let mut log = self.standing_log().batch();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let e = endpoint.to_string();
        // With `SetsFull`: the author sets the endpoint-day held then.
        let mut sets_held = None;
        // A block lasts far longer than work waits to count, so one that
        // began since `at` still runs, and is found by this too.
        let noted = if blocked(&tx, &c, &e, at)? {
            Noted::Blocked
        } else {
            match held {
                Some(h) if h.state != KEPT => Noted::Stopped,
                // The whole set is here: checked exactly, never truncated.
                Some(h) => {
                    if !authors.iter().any(|a| a.to_string() == h.identity) {
                        credit(&tx, community, &h.identity.parse()?, day, &e, &mut log)?;
                        Noted::Credited
                    } else {
                        Noted::OwnWork
                    }
                }
                None => {
                    let key = authors_key(authors);
                    let added = tx.execute(
                        "INSERT OR IGNORE INTO community_work_pending
                             (community, endpoint, day, authors, noted_ms)
                         SELECT ?1, ?2, ?3, ?4, ?5
                         WHERE (SELECT COUNT(*) FROM community_work_pending
                                WHERE community = ?1 AND endpoint = ?2 AND day = ?3) < ?6",
                        params![c, e, day, key, now, MAX_AUTHOR_SETS],
                    )? > 0;
                    let had = added
                        || tx
                            .query_row(
                                "SELECT 1 FROM community_work_pending
                                 WHERE community = ?1 AND endpoint = ?2 AND day = ?3
                                   AND authors = ?4",
                                params![c, e, day, key],
                                |_| Ok(()),
                            )
                            .optional()?
                            .is_some();
                    if !had && log.on {
                        let held: i64 = tx.query_row(
                            "SELECT COUNT(*) FROM community_work_pending
                             WHERE community = ?1 AND endpoint = ?2 AND day = ?3",
                            params![c, e, day],
                            |r| r.get(0),
                        )?;
                        sets_held = Some(AtLimit {
                            held: held.max(0) as u64,
                            bound: MAX_AUTHOR_SETS as u64,
                            on_node: false,
                        });
                    }
                    // The bounds, on endpoint-days: the oldest day goes first.
                    for (limit, scope) in [(MAX_PENDING, Some(&c)), (MAX_PENDING_ON_NODE, None)] {
                        const OVER: &str = "SELECT community, endpoint, day
                             FROM community_work_pending
                             WHERE ?1 IS NULL OR community = ?1
                             GROUP BY community, endpoint, day
                             ORDER BY day DESC, MIN(noted_ms) DESC, community, endpoint
                             LIMIT -1 OFFSET ?2";
                        if log.on {
                            let gone: Vec<(String, String, i64)> = tx
                                .prepare(OVER)?
                                .query_map(params![scope, limit], |r| {
                                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                                })?
                                .collect::<rusqlite::Result<_>>()?;
                            // The endpoint-days waiting in the bound's
                            // scope as it pushed these out.
                            let waiting = if gone.is_empty() {
                                0
                            } else {
                                tx.query_row(
                                    "SELECT COUNT(*) FROM (SELECT 1 FROM community_work_pending
                                     WHERE ?1 IS NULL OR community = ?1
                                     GROUP BY community, endpoint, day)",
                                    params![scope],
                                    |r| r.get::<_, i64>(0),
                                )?
                            };
                            let at = AtLimit {
                                held: waiting.max(0) as u64,
                                bound: limit as u64,
                                on_node: scope.is_none(),
                            };
                            for (gc, ge, gday) in gone {
                                if let Ok(gc) = gc.parse() {
                                    log.push(|| StandingEvent::Displaced {
                                        community: gc,
                                        endpoint: ge,
                                        day: gday,
                                        limit: Some(at),
                                        at_ms: now,
                                    });
                                }
                            }
                        }
                        tx.execute(
                            &format!(
                                "DELETE FROM community_work_pending
                                 WHERE (community, endpoint, day) IN ({OVER})"
                            ),
                            params![scope, limit],
                        )?;
                    }
                    if had { Noted::Waiting } else { Noted::SetsFull }
                }
            }
        };
        log.push(|| StandingEvent::WorkNoted {
            community: *community,
            endpoint: *endpoint,
            day,
            authors: authors.iter().copied().collect(),
            noted,
            limit: sets_held,
            at_ms: now,
        });
        tx.commit()?;
        // Still holding the database: numbered in commit order.
        self.standing_log().keep(log);
        Ok(())
    }

    /// The assignment kept for `endpoint` in `community` on `day`. One
    /// still in use is stopped first if what this node has learned since
    /// it was taken shows the binding gone: a later profile of the worker
    /// that doesn't bind the endpoint, or a revocation of the key that
    /// signed the profile it came with. What it credited before stays,
    /// as an honest voucher does; it credits nothing more.
    fn held_assignment(
        &self,
        community: &CommunityId,
        endpoint: &EndpointId,
        day: i64,
    ) -> Result<Option<Held>> {
        let (c, e) = (community.to_string(), endpoint.to_string());
        let held = self
            .conn()
            .query_row(
                "SELECT identity, state, profile_ms, key_ms FROM community_work_assignments
                 WHERE community = ?1 AND endpoint = ?2 AND day = ?3",
                params![c, e, day],
                |r| {
                    Ok(Held {
                        identity: r.get(0)?,
                        state: r.get(1)?,
                        profile_ms: r.get(2)?,
                        key_ms: r.get(3)?,
                    })
                },
            )
            .optional()?;
        let Some(mut h) = held else {
            return Ok(None);
        };
        if h.state == KEPT && self.binding_gone(&h, endpoint)? {
            self.conn().execute(
                "UPDATE community_work_assignments SET state = ?4
                 WHERE community = ?1 AND endpoint = ?2 AND day = ?3",
                params![c, e, day, STOPPED],
            )?;
            h.state = STOPPED;
        }
        Ok(Some(h))
    }

    /// Whether this node now knows the binding behind `h` is gone.
    fn binding_gone(&self, h: &Held, endpoint: &EndpointId) -> Result<bool> {
        let worker: PublicKey = h.identity.parse()?;
        let revoked_before: Option<i64> = self
            .conn()
            .query_row(
                "SELECT revoked_before_ms FROM identity_keys WHERE actor = ?1",
                params![h.identity],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if let (Some(key_ms), Some(before)) = (h.key_ms, revoked_before)
            && key_ms < before
        {
            return Ok(true);
        }
        if let Some(obj) = self.profile(&worker)?
            && let Ok(osp_proto::Payload::Person(later)) = obj.verify()
            && osp_proto::parse_rfc3339_ms(&later.published).is_some_and(|ms| ms > h.profile_ms)
            && !osp_proto::work::binds(&later, endpoint)
        {
            return Ok(true);
        }
        Ok(false)
    }

    /// Endpoint-days waiting for their assignment that are due a question
    /// at `now`: not asked in the last hour, at most `limit`, the oldest
    /// first. Those whose day is 2 days past go first, uncredited, and how
    /// many did is returned with them.
    pub(crate) fn work_to_ask(&self, now: i64, limit: usize) -> Result<(Vec<Waiting>, usize)> {
        let _timer = self.standing_log().time_work(WorkCall::Settling);
        let mut log = self.standing_log().batch();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        if log.on {
            let gone: Vec<(String, String, i64)> = tx
                .prepare(
                    "SELECT DISTINCT community, endpoint, day FROM community_work_pending
                     WHERE day < ?1",
                )?
                .query_map(params![day_of(now) - 1], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            for (c, e, day) in gone {
                if let Ok(c) = c.parse() {
                    log.push(|| StandingEvent::Expired {
                        community: c,
                        endpoint: e,
                        day,
                        at_ms: now,
                    });
                }
            }
        }
        let expired: i64 = tx.query_row(
            "SELECT COUNT(*) FROM (SELECT DISTINCT community, endpoint, day
                                   FROM community_work_pending WHERE day < ?1)",
            params![day_of(now) - 1],
            |r| r.get(0),
        )?;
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
        // Still holding the database: numbered in commit order.
        self.standing_log().keep(log);
        let due = rows
            .into_iter()
            .map(|(c, e, day)| {
                Ok(Waiting {
                    community: c.parse()?,
                    endpoint: e.parse()?,
                    day,
                })
            })
            .collect::<Result<_>>()?;
        Ok((due, expired.max(0) as usize))
    }

    /// Puts `endpoint`'s day `day` in `community` back among those waiting,
    /// due a question now, though its assignment is kept: for `osp-sim`'s
    /// changed answer (ADR 0048 §5.6, part 4). Its item is [`ANY_AUTHOR`],
    /// which never credits a day.
    #[cfg(feature = "sim")]
    pub(crate) fn ask_again(
        &self,
        community: &CommunityId,
        endpoint: &EndpointId,
        day: i64,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, e) = (community.to_string(), endpoint.to_string());
        tx.execute(
            "INSERT OR IGNORE INTO community_work_pending
                 (community, endpoint, day, authors, noted_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![c, e, day, ANY_AUTHOR, now],
        )?;
        tx.execute(
            "DELETE FROM community_work_asks WHERE community = ?1 AND endpoint = ?2 AND day = ?3",
            params![c, e, day],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Notes that `w` was asked at `now`, so it isn't asked again for an
    /// hour, whatever the answer.
    pub(crate) fn work_asked(&self, w: &Waiting, now: i64) -> Result<()> {
        let _timer = self.standing_log().time_work(WorkCall::Settling);
        self.conn().execute(
            "INSERT INTO community_work_asks (community, endpoint, day, asked_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (community, endpoint, day) DO UPDATE SET asked_ms = excluded.asked_ms",
            params![w.community.to_string(), w.endpoint.to_string(), w.day, now],
        )?;
        Ok(())
    }

    /// Takes the day assignment of `w`'s endpoint, community and day, as
    /// `answered`: its caller checked it names exactly those, is signed by
    /// that endpoint, and is bound by the worker's latest profile, signed
    /// by a key not revoked. The first kept for the three holds for 30
    /// days. A different one later is the endpoint's penalty, as for bad
    /// data: every day its work credited here goes, and its work doesn't
    /// count here for 30 days. Days other endpoints earned stay.
    pub(crate) fn take_assignment(
        &self,
        w: &Waiting,
        answered: &Answered,
        now: i64,
    ) -> Result<Taken> {
        let _timer = self.standing_log().time_work(WorkCall::Settling);
        let held = self.held_assignment(&w.community, &w.endpoint, w.day)?;
        let mut log = self.standing_log().batch();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = w.community.to_string();
        let e = w.endpoint.to_string();
        let worker = &answered.worker;
        let drop_waiting = |tx: &Transaction| {
            tx.execute(
                "DELETE FROM community_work_pending
                 WHERE community = ?1 AND endpoint = ?2 AND day = ?3",
                params![c, e, w.day],
            )
        };
        let taken = match held {
            Some(h) if h.state == CONFLICTED => {
                drop_waiting(&tx)?;
                Taken::Conflict
            }
            Some(h) if h.identity != worker.to_string() => {
                tx.execute(
                    "UPDATE community_work_assignments SET state = ?4
                     WHERE community = ?1 AND endpoint = ?2 AND day = ?3",
                    params![c, e, w.day, CONFLICTED],
                )?;
                uncredit(&tx, &c, &e, None, Removal::Conflict, &mut log)?;
                block(&tx, &c, &e, now, Removal::Conflict, &mut log)?;
                Taken::Conflict
            }
            Some(h) if h.state == STOPPED => {
                drop_waiting(&tx)?;
                Taken::Stopped
            }
            Some(_) => {
                if blocked(&tx, &c, &e, now)? {
                    drop_waiting(&tx)?;
                } else {
                    settle(&tx, w, worker, &mut log)?;
                }
                Taken::Same
            }
            None => {
                if let Some(full) = prune_assignments(&tx, &c, now)? {
                    drop_waiting(&tx)?;
                    Taken::Declined(full)
                } else {
                    tx.execute(
                        "INSERT INTO community_work_assignments
                             (community, endpoint, day, identity, state, profile_ms, key_ms)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![
                            c,
                            e,
                            w.day,
                            worker.to_string(),
                            KEPT,
                            answered.profile_ms,
                            answered.key_ms
                        ],
                    )?;
                    let credited = if blocked(&tx, &c, &e, now)? {
                        drop_waiting(&tx)?;
                        false
                    } else {
                        settle(&tx, w, worker, &mut log)?
                    };
                    Taken::Kept { credited }
                }
            }
        };
        tx.commit()?;
        // Still holding the database: numbered in commit order.
        self.standing_log().keep(log);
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
        let _timer = self.standing_log().time_work(WorkCall::Settling);
        let mut log = self.standing_log().batch();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let e = endpoint.to_string();
        uncredit(&tx, &c, &e, None, Removal::BadData, &mut log)?;
        block(&tx, &c, &e, now, Removal::BadData, &mut log)?;
        tx.commit()?;
        // Still holding the database: numbered in commit order.
        self.standing_log().keep(log);
        Ok(())
    }

    /// The day's worker this node gives `community` on `day`, fixed the
    /// first time it's read and never changed (ADR 0048, "A shared node"):
    /// the rule is `day_worker`'s among `candidates`, the identities the
    /// node carries the community for, with the days given lately. Who the
    /// candidates are is read only when a day is fixed, so a change of
    /// allocation applies from the first day not yet fixed, and a fixed day
    /// stays as it is. A node carries one identity, its owner, outside
    /// `osp-sim`.
    pub(crate) fn day_worker(
        &self,
        community: &CommunityId,
        day: i64,
        candidates: &[PublicKey],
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
                anyhow::ensure!(!candidates.is_empty(), "no identity to give the day to");
                let mut each = Vec::with_capacity(candidates.len());
                for who in candidates {
                    let recent: i64 = tx.query_row(
                        "SELECT COUNT(*) FROM community_day_workers
                         WHERE community = ?1 AND identity = ?2 AND day < ?3 AND day >= ?3 - 30",
                        params![c, who.to_string(), day],
                        |r| r.get(0),
                    )?;
                    let standing = super::community_standing::read(&tx, community, who)?;
                    let standing_until = match standing.status {
                        osp_proto::standing::Status::Member { valid_until } => Some(valid_until),
                        _ => None,
                    };
                    each.push(Candidate {
                        identity: *who,
                        standing_until,
                        recent_days: recent.clamp(0, 30) as u32,
                    });
                }
                let worker = day_worker(&each).unwrap_or(candidates[0]);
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
    /// subscription, so each is set before its day starts, among the
    /// candidates `candidates` gives for each community.
    pub(crate) fn fix_day_workers(
        &self,
        candidates: impl Fn(&CommunityId) -> Vec<PublicKey>,
        now: i64,
    ) -> Result<()> {
        let active: Vec<CommunityId> = self
            .subscriptions()?
            .into_iter()
            .filter(|s| s.state == osp_proto::rpc::SubscriptionState::Active)
            .map(|s| s.community)
            .collect();
        for c in active {
            for day in [day_of(now), day_of(now) + 1] {
                self.day_worker(&c, day, &candidates(&c), now)?;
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

    /// The sizes of `community`'s work tables, for `osp-sim` (part 5's
    /// mark on what's displaced and declined, part 11's work table).
    #[cfg(feature = "community-fixtures")]
    pub(crate) fn work_tables(&self, community: &CommunityId) -> Result<WorkTables> {
        let conn = self.conn();
        let c = community.to_string();
        let count = |sql: &str| -> Result<u64> {
            Ok(conn
                .query_row(sql, params![c], |r| r.get::<_, i64>(0))?
                .max(0) as u64)
        };
        Ok(WorkTables {
            subjects: count(
                "SELECT COUNT(DISTINCT subject) FROM community_work_days WHERE community = ?1",
            )?,
            rows: count("SELECT COUNT(*) FROM community_work_days WHERE community = ?1")?,
            waiting: count(
                "SELECT COUNT(*) FROM (SELECT DISTINCT endpoint, day FROM community_work_pending
                 WHERE community = ?1)",
            )?,
            most_sets: count(
                "SELECT COALESCE(MAX(n), 0) FROM (SELECT COUNT(*) AS n FROM community_work_pending
                 WHERE community = ?1 GROUP BY endpoint, day)",
            )?,
            assignments: count(
                "SELECT COUNT(*) FROM community_work_assignments WHERE community = ?1",
            )?,
            blocks: count("SELECT COUNT(*) FROM community_work_blocks WHERE community = ?1")?,
        })
    }

    /// Every subject in this node's work table for `community`, with its
    /// number of UTC days, for `osp-sim`.
    #[cfg(feature = "community-fixtures")]
    pub(crate) fn work_days_by_subject(
        &self,
        community: &CommunityId,
    ) -> Result<Vec<(String, i64)>> {
        Ok(self
            .conn()
            .prepare(
                "SELECT subject, COUNT(*) FROM community_work_days
                 WHERE community = ?1 GROUP BY subject",
            )?
            .query_map(params![community.to_string()], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// The vouchers of `community` the walk found valid, as `(issuer,
    /// subject)`, for `osp-sim`.
    #[cfg(feature = "community-fixtures")]
    pub(crate) fn valid_vouchers(&self, community: &CommunityId) -> Result<Vec<(String, String)>> {
        Ok(self
            .conn()
            .prepare(
                "SELECT issuer, subject FROM community_walk
                 WHERE community = ?1 AND verdict = 'valid'",
            )?
            .query_map(params![community.to_string()], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?)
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

/// Assignments past the 30 days go, then past the bounds the oldest days,
/// never today's or yesterday's (by `now`), which can still be answered.
/// The full table, the community's or the node's, as it held then, if one
/// still is: a new one isn't kept.
fn prune_assignments(tx: &Transaction, community: &str, now: i64) -> Result<Option<AtLimit>> {
    let yesterday = day_of(now) - 1;
    tx.execute(
        "DELETE FROM community_work_assignments WHERE day <= ?1",
        params![day_of(now) - KEPT_MS / DAY_MS],
    )?;
    // One place for the one about to be kept.
    tx.execute(
        "DELETE FROM community_work_assignments WHERE rowid IN (
             SELECT rowid FROM community_work_assignments
             WHERE community = ?1 AND day < ?3
             ORDER BY day, endpoint
             LIMIT max(0, (SELECT COUNT(*) FROM community_work_assignments
                           WHERE community = ?1) - ?2 + 1))",
        params![community, MAX_ASSIGNMENTS, yesterday],
    )?;
    tx.execute(
        "DELETE FROM community_work_assignments WHERE rowid IN (
             SELECT rowid FROM community_work_assignments
             WHERE day < ?2
             ORDER BY day, community, endpoint
             LIMIT max(0, (SELECT COUNT(*) FROM community_work_assignments) - ?1 + 1))",
        params![MAX_ASSIGNMENTS_ON_NODE, yesterday],
    )?;
    let (here, all): (i64, i64) = tx.query_row(
        "SELECT (SELECT COUNT(*) FROM community_work_assignments WHERE community = ?1),
                (SELECT COUNT(*) FROM community_work_assignments)",
        params![community],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let at = |held: i64, bound: i64, on_node| AtLimit {
        held: held.max(0) as u64,
        bound: bound as u64,
        on_node,
    };
    Ok(if here >= MAX_ASSIGNMENTS {
        Some(at(here, MAX_ASSIGNMENTS, false))
    } else if all >= MAX_ASSIGNMENTS_ON_NODE {
        Some(at(all, MAX_ASSIGNMENTS_ON_NODE, true))
    } else {
        None
    })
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

    /// An answer naming `worker`, from a profile at the epoch signed by
    /// their identity key.
    fn ans(worker: u8) -> Answered {
        Answered {
            worker: key(worker).public(),
            profile_ms: 0,
            key_ms: None,
        }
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
        assert_eq!(db.work_to_ask(T, 32).unwrap().0, [waiting(20, day)]);
        assert_eq!(
            db.take_assignment(&waiting(20, day), &ans(2), T).unwrap(),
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
        db.take_assignment(&waiting(21, day + 1), &ans(2), T + DAY_MS)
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
        assert_eq!(db.work_to_ask(after, 32).unwrap().0, [waiting(20, day)]);
        db.take_assignment(&waiting(20, day), &ans(2), after)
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
        let w = db.work_to_ask(T, 32).unwrap().0;
        db.work_asked(&w[0], T).unwrap();
        // No answer: not asked again within the hour, then asked.
        assert_eq!(db.work_to_ask(T + ASK_EVERY_MS - 1, 32).unwrap().0, []);
        assert_eq!(db.work_to_ask(T + ASK_EVERY_MS, 32).unwrap().0, w);
        // Not blocked: work from it still waits to be credited.
        db.note_work(&gardeners(), &key(20).public(), day, &by(&[4]), T + 1)
            .unwrap();
        assert_eq!(pending(&db), 1);
        // Two days past, it goes, uncredited, and nobody is blocked.
        assert_eq!(db.work_to_ask(T + 2 * DAY_MS, 32).unwrap(), (vec![], 1));
        assert_eq!(pending(&db), 0);
        db.note_work(
            &gardeners(),
            &key(20).public(),
            day + 2,
            &by(&[1]),
            T + 2 * DAY_MS,
        )
        .unwrap();
        db.take_assignment(&waiting(20, day + 2), &ans(2), T + 2 * DAY_MS)
            .unwrap();
        assert_eq!(rows(&db, 2), [(day + 2, 1)]);
    }

    #[test]
    fn a_changed_assignment_costs_every_day_that_endpoint_earned_and_30_days_of_its_work() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        let c = gardeners();
        let day = day_of(T);
        // Bob earns two days ago and yesterday from endpoint 20, and
        // yesterday and today from 21.
        for (e, d) in [(20, day - 2), (20, day - 1), (21, day - 1), (21, day)] {
            db.note_work(&c, &key(e).public(), d, &by(&[1]), T).unwrap();
            db.take_assignment(&waiting(e, d), &ans(2), T).unwrap();
        }
        db.note_work(&c, &key(20).public(), day, &by(&[1]), T)
            .unwrap();
        assert_eq!(rows(&db, 2), [(day - 2, 1), (day - 1, 2), (day, 1)]);
        // Endpoint 20 now says today was Sam's: as for bad data, every day
        // its work credited goes; what 21 earned stays.
        assert_eq!(
            db.take_assignment(&waiting(20, day), &ans(4), T).unwrap(),
            Taken::Kept { credited: true },
            "the first answer for today"
        );
        assert_eq!(
            db.take_assignment(&waiting(20, day), &ans(2), T).unwrap(),
            Taken::Conflict
        );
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
            db.take_assignment(&waiting(20, day), &ans(4), T).unwrap(),
            Taken::Conflict
        );
    }

    /// With the standing event log on (ADR 0048 §5.6), every day credited
    /// and every one taken away is logged with why, exactly the rows that
    /// changed, and only once the write is committed.
    #[test]
    fn the_event_log_names_each_day_credited_and_taken_away_and_why() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        db.standing_log().set(true);
        let c = gardeners();
        let day = day_of(T);
        let removed_in = |log: &[StandingEvent], why: Removal| -> BTreeSet<(PublicKey, i64)> {
            log.iter()
                .filter_map(|e| match *e {
                    StandingEvent::Removed {
                        subject,
                        day,
                        removal,
                        ..
                    } if removal == why => Some((subject, day)),
                    _ => None,
                })
                .collect()
        };
        // The conflict test's world: Bob earns from endpoints 20 and 21.
        for (e, d) in [(20, day - 2), (20, day - 1), (21, day - 1), (21, day)] {
            db.note_work(&c, &key(e).public(), d, &by(&[1]), T).unwrap();
            db.take_assignment(&waiting(e, d), &ans(2), T).unwrap();
        }
        db.note_work(&c, &key(20).public(), day, &by(&[1]), T)
            .unwrap();
        db.take_assignment(&waiting(20, day), &ans(4), T).unwrap();
        let log = db
            .standing_log()
            .take()
            .into_iter()
            .map(|l| l.event)
            .collect::<Vec<_>>();
        let credited: Vec<_> = log
            .iter()
            .filter_map(|e| match e {
                StandingEvent::Credited {
                    subject,
                    day,
                    endpoint,
                    ..
                } => Some((*subject, *day, endpoint.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            credited,
            [
                (key(2).public(), day - 2, key(20).public().to_string()),
                (key(2).public(), day - 1, key(20).public().to_string()),
                (key(2).public(), day - 1, key(21).public().to_string()),
                (key(2).public(), day, key(21).public().to_string()),
                (key(4).public(), day, key(20).public().to_string()),
            ]
        );
        assert!(log.iter().any(|e| matches!(e, StandingEvent::Credited { day: d, new_day: false, .. } if *d == day - 1)),
            "Bob's day before yesterday from a second endpoint isn't a new day");
        // The conflict: the days only endpoint 20 earned go, as Conflict.
        assert_eq!(
            db.take_assignment(&waiting(20, day), &ans(2), T + 5)
                .unwrap(),
            Taken::Conflict
        );
        let log = db
            .standing_log()
            .take()
            .into_iter()
            .map(|l| l.event)
            .collect::<Vec<_>>();
        assert!(log.iter().any(|e| matches!(e, StandingEvent::Blocked { endpoint, until_ms, removal: Removal::Conflict, at_ms, .. }
            if *endpoint == key(20).public() && *until_ms == T + 5 + KEPT_MS && *at_ms == T + 5)),
            "blocked from the moment it was found: {log:?}");
        // Every source endpoint 20 was of goes, the day before yesterday's
        // too, which stays through 21.
        let sources: BTreeSet<_> = log
            .iter()
            .filter_map(|e| match e {
                StandingEvent::SourceRemoved {
                    subject,
                    day,
                    endpoint,
                    removal: Removal::Conflict,
                    ..
                } => Some((*subject, *day, endpoint.clone())),
                _ => None,
            })
            .collect();
        let twenty = key(20).public().to_string();
        assert_eq!(
            sources,
            BTreeSet::from([
                (key(2).public(), day - 2, twenty.clone()),
                (key(2).public(), day - 1, twenty.clone()),
                (key(4).public(), day, twenty),
            ])
        );
        assert_eq!(
            removed_in(&log, Removal::Conflict),
            BTreeSet::from([(key(2).public(), day - 2), (key(4).public(), day)])
        );
        assert_eq!(rows(&db, 2), [(day - 1, 1), (day, 1)], "as logged");
        // Bad data from 21: Bob's days it alone earned go, as BadData.
        db.work_bad_data(&c, &key(21).public(), T + 6).unwrap();
        assert_eq!(
            removed_in(
                &db.standing_log()
                    .take()
                    .into_iter()
                    .map(|l| l.event)
                    .collect::<Vec<_>>(),
                Removal::BadData
            ),
            BTreeSet::from([(key(2).public(), day - 1), (key(2).public(), day)])
        );
        assert_eq!(rows(&db, 2), []);

        // Work from endpoint 22 that waits two days unanswered: expired.
        db.note_work(&c, &key(22).public(), day, &by(&[1]), T)
            .unwrap();
        let (_, expired) = db.work_to_ask(T + 2 * DAY_MS, MAX_ASKS_A_ROUND).unwrap();
        assert_eq!(expired, 1);
        let log = db
            .standing_log()
            .take()
            .into_iter()
            .map(|l| l.event)
            .collect::<Vec<_>>();
        assert!(
            log.iter().any(
                |e| matches!(e, StandingEvent::Expired { endpoint, day: d, .. }
            if *endpoint == key(22).public().to_string() && *d == day)
            ),
            "{log:?}"
        );

        // Age: a day 30 days before a newer one goes.
        db.note_work_day(&c, &key(5).public(), T).unwrap();
        db.note_work_day(&c, &key(5).public(), T + WORK_WINDOW_DAYS * DAY_MS)
            .unwrap();
        assert_eq!(
            removed_in(
                &db.standing_log()
                    .take()
                    .into_iter()
                    .map(|l| l.event)
                    .collect::<Vec<_>>(),
                Removal::Age
            ),
            BTreeSet::from([(key(5).public(), day)])
        );

        // The bound: with Kim's row, 1,000 more is one subject past it,
        // which goes, as Bound, and only it.
        let subject = |i: u16| {
            let mut b = [9u8; 32];
            b[..2].copy_from_slice(&i.to_be_bytes());
            SecretKey::from_bytes(&b).public()
        };
        for i in 0..MAX_WORK_SUBJECTS as u16 {
            db.note_work_day(&c, &subject(i), T + WORK_WINDOW_DAYS * DAY_MS)
                .unwrap();
        }
        let log = db
            .standing_log()
            .take()
            .into_iter()
            .map(|l| l.event)
            .collect::<Vec<_>>();
        let gone = removed_in(&log, Removal::Bound);
        assert_eq!(gone.len(), 1, "{gone:?}");
        let (who, _) = gone.first().unwrap();
        assert_eq!(db.work_rows(&c, who).unwrap(), [], "as logged");
        // With the table as it was: 1,001 subjects, against 1,000.
        let limits: Vec<_> = log
            .iter()
            .filter_map(|e| match e {
                StandingEvent::Removed {
                    removal: Removal::Bound,
                    limit,
                    ..
                } => Some(*limit),
                StandingEvent::Removed { limit, .. } => {
                    assert_eq!(*limit, None, "only a bound's removal has one");
                    None
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            limits,
            [Some(AtLimit {
                held: MAX_WORK_SUBJECTS as u64 + 1,
                bound: MAX_WORK_SUBJECTS as u64,
                on_node: false
            })]
        );

        // Displaced: past 256 endpoint-days waiting, the oldest noted goes.
        let later = T + 40 * DAY_MS;
        for i in 0..MAX_PENDING as u16 + 1 {
            db.note_work(
                &c,
                &subject(1000 + i),
                day_of(later),
                &by(&[1]),
                later + i64::from(i),
            )
            .unwrap();
        }
        let displaced: Vec<_> = db
            .standing_log()
            .take()
            .into_iter()
            .filter_map(|l| match l.event {
                StandingEvent::Displaced {
                    endpoint, limit, ..
                } => Some((endpoint, limit)),
                _ => None,
            })
            .collect();
        // With the waiting work as it was: 257 endpoint-days, against 256.
        assert_eq!(
            displaced,
            [(
                subject(1000).to_string(),
                Some(AtLimit {
                    held: MAX_PENDING as u64 + 1,
                    bound: MAX_PENDING as u64,
                    on_node: false
                })
            )]
        );

        // Sets full: an endpoint-day waiting with 8 author sets keeps no
        // ninth, logged with the 8 it held; those kept have no limit. Noted
        // after the 256 waiting, so the bound on them pushes out another.
        let e = key(23).public();
        for author in 1..=MAX_AUTHOR_SETS as u8 + 1 {
            db.note_work(&c, &e, day_of(later), &by(&[author]), later + 1_000)
                .unwrap();
        }
        let noted: Vec<_> = db
            .standing_log()
            .take()
            .into_iter()
            .filter_map(|l| match l.event {
                StandingEvent::WorkNoted {
                    endpoint,
                    noted,
                    limit,
                    ..
                } if endpoint == e => Some((noted, limit)),
                _ => None,
            })
            .collect();
        let mut expected = vec![(Noted::Waiting, None); MAX_AUTHOR_SETS as usize];
        expected.push((
            Noted::SetsFull,
            Some(AtLimit {
                held: MAX_AUTHOR_SETS as u64,
                bound: MAX_AUTHOR_SETS as u64,
                on_node: false,
            }),
        ));
        assert_eq!(noted, expected);
    }

    /// The assignment table full: older days go, today's and yesterday's
    /// never do, so one endpoint, community and day can't be credited to
    /// two identities here; a new one is declined instead.
    #[test]
    fn eviction_never_lets_one_endpoint_day_credit_two_identities() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        let c = gardeners();
        let day = day_of(T);
        let endpoint = |i: u32| {
            let mut b = [100u8; 32];
            b[..4].copy_from_slice(&i.to_be_bytes());
            SecretKey::from_bytes(&b).public()
        };
        let take = |i: u32, d: i64, worker: u8| {
            let w = Waiting {
                community: c,
                endpoint: endpoint(i),
                day: d,
            };
            db.note_work(&c, &endpoint(i), d, &by(&[1]), T).unwrap();
            db.take_assignment(&w, &ans(worker), T).unwrap()
        };
        let kept = |db: &Db| -> i64 {
            db.conn()
                .query_row("SELECT COUNT(*) FROM community_work_assignments", [], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        // Ten from three days ago, then the rest today: the old ones go.
        for i in 0..10 {
            take(i, day - 3, 2);
        }
        for i in 10..MAX_ASSIGNMENTS as u32 + 10 {
            assert!(matches!(take(i, day, 2), Taken::Kept { .. }));
        }
        assert_eq!(kept(&db), MAX_ASSIGNMENTS);
        let old: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM community_work_assignments WHERE day < ?1",
                params![day],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(old, 0);
        // Full of today's: a new endpoint's is declined, uncredited.
        let n = MAX_ASSIGNMENTS as u32 + 20;
        assert_eq!(
            take(n, day, 4),
            Taken::Declined(AtLimit {
                held: MAX_ASSIGNMENTS as u64,
                bound: MAX_ASSIGNMENTS as u64,
                on_node: false
            })
        );
        assert_eq!(rows(&db, 4), []);
        // Today's first, still kept: a different identity is the conflict,
        // never a second credit.
        assert_eq!(take(10, day, 4), Taken::Conflict);
        assert_eq!(rows(&db, 4), []);
        // Yesterday's too, the day after.
        let tomorrow = T + DAY_MS;
        let w = Waiting {
            community: c,
            endpoint: endpoint(11),
            day,
        };
        db.note_work(&c, &endpoint(11), day, &by(&[1]), tomorrow)
            .unwrap();
        assert_eq!(
            db.take_assignment(&w, &ans(4), tomorrow).unwrap(),
            Taken::Conflict
        );
        assert_eq!(rows(&db, 4), []);
    }

    /// A file named by more authors than a set keeps can't be credited to
    /// any of them from a waiting set; held, the whole set is checked.
    #[test]
    fn truncated_author_sets_never_credit_someones_own_content() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        let c = gardeners();
        let day = day_of(T);
        // Bob among 6 authors: kept as "anyone", so not credited.
        db.note_work(&c, &key(20).public(), day, &by(&[1, 2, 3, 4, 5, 6]), T)
            .unwrap();
        let set: String = db
            .conn()
            .query_row("SELECT authors FROM community_work_pending", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(set, ANY_AUTHOR);
        assert_eq!(
            db.take_assignment(&waiting(20, day), &ans(2), T).unwrap(),
            Taken::Kept { credited: false }
        );
        // Held: 6 authors without Bob credit him; with him, not.
        db.note_work(&c, &key(20).public(), day, &by(&[1, 3, 4, 5, 6, 7]), T)
            .unwrap();
        assert_eq!(rows(&db, 2), [(day, 1)]);
        let (d2, e2) = (day - 1, 21);
        db.note_work(&c, &key(e2).public(), d2, &by(&[1]), T)
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO community_work_assignments
                     (community, endpoint, day, identity, state, profile_ms)
                 VALUES (?1, ?2, ?3, ?4, 0, 0)",
                params![
                    c.to_string(),
                    key(e2).public().to_string(),
                    d2,
                    key(2).public().to_string()
                ],
            )
            .unwrap();
        db.note_work(&c, &key(e2).public(), d2, &by(&[1, 2, 3, 4, 5, 6]), T)
            .unwrap();
        assert_eq!(rows(&db, 2), [(day, 1)]);
    }

    /// A kept assignment stops crediting once this node learns a later
    /// profile of the worker without the binding, or a revocation of the
    /// key that signed the one it came with. What it credited stays.
    #[test]
    fn a_kept_assignment_stops_when_the_binding_is_known_gone() {
        use osp_proto::{Payload, SignedObject, types::Person};
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        let c = gardeners();
        let day = day_of(T);
        let bob = key(2);
        for e in [20, 21] {
            db.note_work(&c, &key(e).public(), day, &by(&[1]), T)
                .unwrap();
            let answered = Answered {
                worker: bob.public(),
                profile_ms: 1_000,
                key_ms: Some(500),
            };
            db.take_assignment(&waiting(e, day), &answered, T).unwrap();
        }
        assert_eq!(rows(&db, 2), [(day, 2)]);
        // Bob's later profile binds endpoint 21 only.
        let later = Person {
            actor: bob.public(),
            name: "Bob".into(),
            summary: None,
            discoverable: false,
            nodes: vec![key(21).public()],
            media_endpoints: Vec::new(),
            icon: None,
            attachment: Vec::new(),
            published: osp_proto::rfc3339_from_ms(2_000),
        };
        let obj = SignedObject::sign(&bob, &Payload::Person(later.clone())).unwrap();
        db.upsert_profile(&later, &obj).unwrap();
        db.note_work(&c, &key(20).public(), day, &by(&[4]), T)
            .unwrap();
        db.note_work(&c, &key(21).public(), day, &by(&[4]), T)
            .unwrap();
        assert_eq!(rows(&db, 2), [(day, 2)], "credited before, it stays");
        assert_eq!(
            db.take_assignment(&waiting(20, day), &ans(2), T).unwrap(),
            Taken::Stopped
        );
        // A revocation of keys certified before 600 stops 21's too.
        db.conn()
            .execute(
                "INSERT INTO identity_keys (actor, cert, cert_ms, revoked_before_ms)
                 VALUES (?1, '{}', 600, 600)",
                params![bob.public().to_string()],
            )
            .unwrap();
        db.note_work(&c, &key(21).public(), day, &by(&[4]), T)
            .unwrap();
        assert_eq!(
            db.take_assignment(&waiting(21, day), &ans(2), T).unwrap(),
            Taken::Stopped
        );
        // Stopped isn't changed: a different answer is still the conflict.
        assert_eq!(
            db.take_assignment(&waiting(21, day), &ans(4), T).unwrap(),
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
            db.take_assignment(&waiting(e, d), &ans(2), T).unwrap();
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

    /// Work may count only later than it was done, once all that came with it
    /// has been checked. It doesn't if its endpoint was blocked when it was
    /// done, though that's over by then, nor if bad data came in between.
    #[test]
    fn work_that_counts_later_is_none_of_an_endpoint_blocked_then_or_since() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir);
        let (c, endpoint) = (gardeners(), key(20).public());
        let hour = 60 * 60 * 1000;
        let over = T + KEPT_MS;
        db.work_bad_data(&c, &endpoint, T).unwrap();
        let waits_after = |done: i64| {
            let (day, now) = (day_of(done), done + 2 * hour);
            db.note_work_since(&c, &endpoint, day, &by(&[1]), done, now)
                .unwrap();
            pending(&db)
        };
        assert_eq!(waits_after(T - hour), 0, "bad data came since");
        assert_eq!(waits_after(over - hour), 0, "it was blocked then");
        assert_eq!(waits_after(over), 1);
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
                db.take_assignment(&waiting(e, day), &ans(2), T).unwrap();
            }
            db.take_assignment(&waiting(21, day), &ans(4), T).unwrap();
        }
        let db = open(&dir);
        // Kept: credited at once, no question.
        db.note_work(&gardeners(), &key(20).public(), day, &by(&[4]), T + 1)
            .unwrap();
        assert_eq!(pending(&db), 0);
        // Still a conflict, still blocked.
        assert_eq!(
            db.take_assignment(&waiting(21, day), &ans(2), T + 1)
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
                &ans(2),
                T,
            )
            .unwrap();
        }
        assert_eq!(rows(&db, 2), [(day - 1, MAX_SOURCES_A_ROW)]);
    }

    /// An allocation change applies from the first UTC day whose worker
    /// isn't fixed yet, and a fixed day stays (ADR 0048, "A shared node"):
    /// made before tomorrow is fixed, from tomorrow; made after, from the
    /// day after; and the same once the database is opened again.
    #[test]
    fn an_allocation_change_applies_from_the_first_day_not_yet_fixed() {
        let dir = tempfile::tempdir().unwrap();
        let (kim, sam) = (key(5).public(), key(4).public());
        let day = day_of(T);
        let (before, after) = (gardeners(), CommunityId::from_bytes([8; 32]));
        {
            let db = open(&dir);
            // Before: only today is fixed when the change comes.
            assert_eq!(db.day_worker(&before, day, &[kim], T).unwrap(), kim);
            assert_eq!(db.day_worker(&before, day + 1, &[sam], T).unwrap(), sam);
            // After: today and tomorrow are fixed, as a round leaves them.
            assert_eq!(db.day_worker(&after, day, &[kim], T).unwrap(), kim);
            assert_eq!(db.day_worker(&after, day + 1, &[kim], T).unwrap(), kim);
            assert_eq!(db.day_worker(&after, day + 1, &[sam], T).unwrap(), kim);
            assert_eq!(db.day_worker(&after, day + 2, &[sam], T).unwrap(), sam);
        }
        // Opened again with the allocation changed back: the fixed days stay.
        let db = open(&dir);
        for (c, d, worker) in [
            (before, day, kim),
            (before, day + 1, sam),
            (after, day, kim),
            (after, day + 1, kim),
            (after, day + 2, sam),
        ] {
            assert_eq!(db.day_worker(&c, d, &[kim], T).unwrap(), worker, "day {d}");
        }
        assert_eq!(db.day_worker(&after, day + 3, &[kim], T).unwrap(), kim);
        // Among several, the rule's choice is fixed the same way.
        let shared = CommunityId::from_bytes([9; 32]);
        let first = db.day_worker(&shared, day, &[kim, sam], T).unwrap();
        assert_eq!(db.day_worker(&shared, day, &[sam], T).unwrap(), first);
        assert!(
            db.day_worker(&shared, day, &[], T).is_ok(),
            "a fixed day needs no candidates"
        );
    }

    #[test]
    fn the_days_worker_is_fixed_once_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (kim, sam) = (key(5).public(), key(4).public());
        let day = day_of(T);
        {
            let db = open(&dir);
            assert_eq!(db.day_worker(&gardeners(), day, &[kim], T).unwrap(), kim);
        }
        let db = open(&dir);
        // Fixed: whoever asks, and even were the owner someone else now.
        assert_eq!(db.day_worker(&gardeners(), day, &[sam], T).unwrap(), kim);
        assert_eq!(
            db.day_worker(&gardeners(), day + 1, &[sam], T).unwrap(),
            sam
        );
        // Kept 30 days.
        let later = T + 31 * DAY_MS;
        db.day_worker(&gardeners(), day_of(later), &[sam], later)
            .unwrap();
        assert_eq!(
            db.day_worker(&gardeners(), day, &[sam], later).unwrap(),
            sam
        );
    }
}
