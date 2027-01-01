//! Membership vouchers on the node (ADR 0048 §5.2, part 5.2b): taking them
//! in, one a period, and walking each one's issuer basis back to founding,
//! in paced batches whose progress survives a restart.
//!
//! A voucher is stored as soon as its founding record is here, without
//! waiting for the vouchers its basis names: a long chain would overflow
//! the pending table (ADR 0048, "Pending records"). It counts for nothing,
//! and isn't served, until its walk finds it valid. Ordinary pulls bring
//! the vouchers it names, since every peer lists the valid vouchers it
//! holds. A voucher found valid takes a new place at the end of this
//! node's list (`keep`): a peer's cursor may have passed the place it was
//! stored at while it wasn't served, and nothing else would offer it to
//! that peer again (ADR 0049, 6.0f).
//!
//! The walk takes undecided vouchers oldest first. A basis names only
//! strictly earlier vouchers, so by the time a voucher is walked those it
//! names are usually decided, and a step rarely goes further back. Each
//! verdict is kept in `community_walk`, waiting ones with what they wait
//! on, so nothing is walked twice and a restart loses nothing.
//!
//! **Keeping the chain** (part 5.2c). A voucher's proof reaches back through
//! the vouchers its basis names, so a voucher a held record names is kept
//! however old (`community_deps`), and a valid one is an essential record.
//! Before stage 7.3 the only anchor is founding, so a community's whole
//! chain is kept. Any other voucher goes 60 days after its `published`
//! (valid 30, then 30 more), and isn't taken in again after that unless a
//! held record names it. At a full budget the oldest expired vouchers go
//! before the community would be paused (`ExpiredVouchers`), and the
//! node is a partial history carrier from then: it doesn't take in vouchers
//! dated at or before the newest it dropped.
//!
//! **Handed over** (ADR 0049, 6.0a). A voucher that would go either way
//! stays while a held record is kept with it (`community_kept_with`), as
//! a reply will be with the vouchers it names: a record signed while the
//! voucher was valid stays checkable. Standing has let it go all the same.
//! Its row is marked `handed_over`, it isn't essential from then, its
//! verdict stays, and it goes once nothing is kept with it. No kind writes
//! such a link before stage 6.1.

use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap},
    time::Instant,
};

use anyhow::{Context, Result, bail};
use iroh::PublicKey;
use osp_proto::{
    Payload, SignedObject,
    community::CommunityId,
    object::ObjectId,
    standing::{self, Evidence, IssuerBasis, Verdict, VoucherFacts, Walked},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{
    Db,
    community_budget::{Given, GivesRoom, remove_record},
};
use crate::standing_events::StandingEvent;

/// The voucher kind's name, as stored.
pub(crate) const VOUCHER: &str = "membership_voucher";

/// How long a voucher nothing names is kept, from its `published`, and a
/// refused or displaced voucher's row (ADR 0048, "Keeping the chain":
/// valid for 30 days, then 30 more).
const KEPT_MS: i64 = 2 * standing::VOUCHER_VALID_MS;
/// Most rows of refused and displaced vouchers kept a community, the newest
/// by `published`, beyond those a held voucher names. Fresh keys are free,
/// so vouchers that will be refused are too; this keeps their rows to
/// about 2 MB.
const MAX_SETTLED: i64 = 10_000;

/// Where one batch of walking got to.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct WalkStep {
    /// Vouchers decided, waiting ones included.
    pub decided: usize,
    pub valid: usize,
    pub refused: usize,
    /// Undecided vouchers are left for the next batch.
    pub more: bool,
    /// Each verdict reached, in order: the voucher, `valid`, `waiting` or
    /// `refused`, and why if refused. For the standing event log.
    pub verdicts: Vec<(ObjectId, &'static str, Option<String>)>,
}

/// Whether `id` is a voucher this node refused or displaced. It isn't
/// taken in again: it would be refused again, or displaced again.
pub(super) fn settled(conn: &Connection, id: &ObjectId) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_walk
             WHERE id = ?1 AND verdict IN ('refused', 'displaced')",
            params![id.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Whether a voucher arriving at `now` is wanted: not dated at or before
/// the newest this node dropped for room, and either inside its 60 days or
/// named by a record held here or waited for by a walk. One that isn't
/// would only go again (ADR 0048, "Keeping the chain").
pub(super) fn wanted(
    tx: &Transaction,
    community: &CommunityId,
    v: &VoucherFacts,
    now: i64,
) -> Result<bool> {
    let history_from: Option<i64> = tx
        .query_row(
            "SELECT history_from_ms FROM community_subscriptions WHERE community = ?1",
            params![community.to_string()],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if history_from.is_some_and(|h| v.published_ms <= h) {
        return Ok(false);
    }
    if v.published_ms + KEPT_MS > now {
        return Ok(true);
    }
    Ok(tx
        .query_row(
            "SELECT 1 FROM community_deps WHERE needs = ?1
             UNION ALL SELECT 1 FROM community_walk_waits WHERE missing = ?1
             LIMIT 1",
            params![v.id.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Forgets the refused and displaced rows older than a voucher is kept
/// that no held record names, and every row of a community no longer
/// subscribed to.
fn forget_settled(tx: &Transaction, now: i64) -> Result<()> {
    // The same rows as one statement over the whole table removed,
    // found without reading it (ADR 0052): each subscription's refused
    // and displaced rows from before then, by the index on a
    // community's verdicts and their times; and the rows of communities
    // no longer subscribed, each such community found by one seek.
    tx.prepare_cached(
        "DELETE FROM community_walk WHERE id IN (
             SELECT w.id FROM community_subscriptions s
             CROSS JOIN community_walk w INDEXED BY community_walk_by_verdict
                 ON w.community = s.community
                AND w.verdict IN ('refused', 'displaced') AND w.published_ms < ?1
             WHERE w.id NOT IN (SELECT needs FROM community_deps))",
    )?
    .execute(params![now - KEPT_MS])?;
    tx.prepare_cached(
        "WITH RECURSIVE walked(community) AS (
             SELECT MIN(community) FROM community_walk
             UNION ALL
             SELECT (SELECT MIN(community) FROM community_walk
                     WHERE community > walked.community)
             FROM walked WHERE walked.community IS NOT NULL)
         DELETE FROM community_walk WHERE community IN (
             SELECT community FROM walked
             WHERE community IS NOT NULL
               AND community NOT IN (SELECT community FROM community_subscriptions))",
    )?
    .execute([])?;
    Ok(())
}

/// ADR 0052, for the walk's own clean-up and the files an owner opened:
/// what a round used to find by reading tables whole is kept as it changes.
///
/// - `community_sweep` has, for each community, the date up to which its
///   vouchers past their 60 days were looked at; `community_sweep_again`
///   has the vouchers to look at again whatever their date: one whose last
///   dependent went, or one that came already that old (`sweep_expired`).
/// - A voucher's walk row going takes what it waited for with it, where a
///   statement each round looked through every wait for rows left behind.
/// - `community_use_opened` lists the files an owner opened that haven't
///   come since, which is what `opened_wants` reads: few, among every file
///   ever opened.
pub(super) const IDLE_ROUNDS_STEP: &str = "
    CREATE TABLE community_sweep (
        community  TEXT PRIMARY KEY,
        through_ms INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE community_sweep_again (id TEXT PRIMARY KEY) WITHOUT ROWID;
    CREATE TRIGGER community_sweep_dep_out AFTER DELETE ON community_deps
    WHEN NOT EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = OLD.needs)
    BEGIN
        INSERT OR IGNORE INTO community_sweep_again (id)
        SELECT OLD.needs WHERE EXISTS (SELECT 1 FROM community_walk w WHERE w.id = OLD.needs);
    END;
    CREATE TRIGGER community_sweep_came_old AFTER INSERT ON community_walk
    WHEN NEW.published_ms <= (SELECT through_ms FROM community_sweep
                              WHERE community = NEW.community)
    BEGIN
        INSERT OR IGNORE INTO community_sweep_again (id) VALUES (NEW.id);
    END;
    DELETE FROM community_walk_waits WHERE voucher NOT IN (SELECT id FROM community_walk);
    CREATE TRIGGER community_walk_waits_gone AFTER DELETE ON community_walk
    BEGIN
        DELETE FROM community_walk_waits WHERE voucher = OLD.id;
    END;
    CREATE INDEX community_use_opened ON community_use(community, wanted_ms)
        WHERE why = 'opened' AND (fetched_ms IS NULL OR fetched_ms < wanted_ms);";

/// How far a community's sweep date may fall behind before it's written
/// again: a day's vouchers are looked at again each round at most, for one
/// small write a day.
const SWEEP_STEP_MS: i64 = 24 * 60 * 60 * 1000;

/// A voucher to sweep, `w` its walk row, `?2` the newest date to go: its
/// record is here, and either standing still keeps it and no held record
/// depends on it, or standing handed it over and no held record is kept
/// with it any more.
const SWEEPABLE: &str = "EXISTS (SELECT 1 FROM community_records r WHERE r.id = w.id)
    AND CASE WHEN w.handed_over
        THEN NOT EXISTS (SELECT 1 FROM community_kept_with k WHERE k.needs = w.id)
        ELSE w.published_ms <= ?2
             AND NOT EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = w.id) END";

/// Whether a held record is kept with `id` (ADR 0049, 6.0a).
fn kept_with(tx: &Transaction, id: &str) -> Result<bool> {
    Ok(tx
        .prepare_cached("SELECT 1 FROM community_kept_with WHERE needs = ?1 LIMIT 1")?
        .query_row(params![id], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Standing lets the voucher `id` go while a held record is kept with it:
/// it stays, not essential, until that record goes.
///
/// It keeps nothing behind it from then (ADR 0049, 6.0a: "what stage 6
/// doesn't keep: the chain behind a voucher"). The vouchers its basis
/// names were kept for it, as they are for any held voucher; had it gone
/// they'd have lost that, and they lose it now, so they go when standing's
/// own rules let them. Its verdict stays, which is all a reply reads of
/// it. Without this every voucher behind one a held reply names stayed
/// essential for as long as the reply did, back to founding.
fn hand_over(tx: &Transaction, id: &str) -> Result<()> {
    tx.prepare_cached("UPDATE community_walk SET handed_over = 1 WHERE id = ?1")?
        .execute(params![id])?;
    tx.prepare_cached("DELETE FROM community_deps WHERE record = ?1")?
        .execute(params![id])?;
    Ok(())
}

/// Removes `community`'s vouchers 60 days past their `published` that no
/// held record names, and then those only they named, and so on. Returns
/// how many went. No new epoch: a peer that pulls one again finds it
/// unneeded, as here.
///
/// One that a held record is kept with is handed over instead of removed
/// (ADR 0049, 6.0a), and goes in a later sweep, once that record has gone
/// (a trigger of `KEPT_WITH_STEP` notes it).
///
/// Which vouchers go is as it was when every round read all of the
/// community's old vouchers to find them (`swept_whole`, which debug builds
/// still run after this to check that nothing is left). A voucher can
/// become one to go in three ways, and each is looked at as it happens
/// (ADR 0052): its date passes 60 days, found by date since the last date
/// swept through; the last record naming it goes, noted by a trigger
/// (`IDLE_ROUNDS_STEP`); or it comes already that old, noted by another.
fn sweep_expired(tx: &Transaction, community: &CommunityId, now: i64) -> Result<usize> {
    let c = community.to_string();
    let cut = now - KEPT_MS;
    let through: Option<i64> = tx
        .prepare_cached("SELECT through_ms FROM community_sweep WHERE community = ?1")?
        .query_row(params![c], |r| r.get(0))
        .optional()?;
    // A voucher's record is here while its verdict is one of these three;
    // a refused or displaced one's has gone.
    let mut old: Vec<String> = tx
        .prepare_cached(&format!(
            "SELECT w.id FROM community_walk w INDEXED BY community_walk_by_verdict
             WHERE w.community = ?1 AND w.verdict IN ('todo', 'waiting', 'valid')
               AND w.published_ms > ?3 AND w.published_ms <= ?2 AND {SWEEPABLE}"
        ))?
        .query_map(params![c, cut, through.unwrap_or(i64::MIN)], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut gone = 0;
    loop {
        let again: Vec<String> = tx
            .prepare_cached(&format!(
                "SELECT w.id FROM community_sweep_again a
                 CROSS JOIN community_walk w ON w.id = a.id
                 WHERE w.community = ?1 AND {SWEEPABLE}"
            ))?
            .query_map(params![c, cut], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        // This community's are looked at now, and those of no community
        // have gone. One not old enough yet is found by its date later.
        tx.prepare_cached(
            "DELETE FROM community_sweep_again
             WHERE NOT EXISTS (SELECT 1 FROM community_walk w
                               WHERE w.id = community_sweep_again.id AND w.community <> ?1)",
        )?
        .execute(params![c])?;
        old.extend(again);
        old.sort_unstable();
        old.dedup();
        if old.is_empty() {
            break;
        }
        for id in old.drain(..) {
            if kept_with(tx, &id)? {
                hand_over(tx, &id)?;
            } else {
                remove_record(tx, &c, &id)?;
                gone += 1;
            }
        }
    }
    if through.is_none_or(|t| cut - t >= SWEEP_STEP_MS) {
        tx.prepare_cached(
            "INSERT INTO community_sweep (community, through_ms) VALUES (?1, ?2)
             ON CONFLICT (community) DO UPDATE SET through_ms = excluded.through_ms",
        )?
        .execute(params![c, cut])?;
    }
    #[cfg(debug_assertions)]
    {
        let left = swept_whole(tx, &c, cut)?;
        assert!(
            left.is_empty(),
            "the sweep left vouchers the whole read finds: {left:?}"
        );
    }
    Ok(gone)
}

/// The vouchers of `community` to sweep at `cut`, read whole: what
/// `sweep_expired` ran each round, kept to check it against.
#[cfg(debug_assertions)]
fn swept_whole(tx: &Transaction, community: &str, cut: i64) -> Result<Vec<String>> {
    Ok(tx
        .prepare_cached(
            "/* check */ SELECT w.id FROM community_walk w JOIN community_records r ON r.id = w.id
             WHERE w.community = ?1
               AND CASE WHEN w.handed_over
                   THEN NOT EXISTS (SELECT 1 FROM community_kept_with k WHERE k.needs = w.id)
                   ELSE w.published_ms <= ?2
                        AND NOT EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = w.id)
                   END",
        )?
        .query_map(params![community, cut], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Standing's expired vouchers, as a part the budget asks for room
/// (`GivesRoom`; ADR 0048, "Keeping the chain"). The budget asks when a
/// community's essential records don't fit its share, before it would
/// pause the community.
///
/// What standing gives is its vouchers past their 30 days at `now`, the
/// oldest first, chain links included. The node then takes in no voucher
/// dated at or before the newest that went: it's a partial history
/// carrier, and says so to its owner. It still knows the standing it
/// derived; it can't prove it to a newcomer. No new epoch (ADR 0049,
/// 6.0f), and this node's cursors stay.
///
/// One that a held record is kept with is passed over: it's handed over
/// instead (ADR 0049, 6.0a), which takes it from the essential records as
/// removing it would, and leaves its bytes with the ordinary ones, to go
/// after the record that names it. The node is a partial history carrier
/// from its date all the same.
///
/// The 60 days after which an unnamed voucher goes, a refused voucher and
/// a displaced one are standing's own rules, and nothing here: they
/// aren't for room, and the budget isn't asked (`sweep_expired`, `keep`,
/// `displace`).
pub(crate) struct ExpiredVouchers {
    pub now: i64,
}

impl ExpiredVouchers {
    /// The vouchers standing still keeps that have expired, the oldest
    /// first: each one's ID, bytes and date, and whether a held record is
    /// kept with it. One handed over before isn't standing's to give, and
    /// isn't essential.
    fn expired(&self, tx: &Transaction, community: &str) -> Result<Vec<(String, u64, i64, bool)>> {
        let rows = tx
            .prepare(
                "SELECT w.id, r.bytes, w.published_ms,
                        EXISTS (SELECT 1 FROM community_kept_with k WHERE k.needs = w.id)
                 FROM community_walk w JOIN community_records r ON r.id = w.id
                 WHERE w.community = ?1 AND w.published_ms <= ?2 AND NOT w.handed_over
                 ORDER BY w.published_ms, w.id",
            )?
            .query_map(
                params![community, self.now - standing::VOUCHER_VALID_MS],
                |r| {
                    let bytes: i64 = r.get(1)?;
                    Ok((r.get(0)?, bytes.max(0) as u64, r.get(2)?, r.get(3)?))
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
}

impl GivesRoom for ExpiredVouchers {
    fn would_give(&self, tx: &Transaction, community: &str, need: u64) -> Result<u64> {
        let mut would = 0u64;
        for (_, bytes, _, _) in self.expired(tx, community)? {
            if would >= need {
                break;
            }
            would += bytes;
        }
        Ok(would)
    }

    fn give(&self, tx: &Transaction, community: &str, need: u64) -> Result<Given> {
        let (mut given, mut newest) = (Given::default(), None);
        for (id, bytes, published, named) in self.expired(tx, community)? {
            if given.removed + given.handed_over >= need {
                break;
            }
            if named {
                hand_over(tx, &id)?;
                given.handed_over += bytes;
            } else {
                remove_record(tx, community, &id)?;
                given.removed += bytes;
            }
            newest = Some(published);
        }
        if let Some(newest) = newest {
            tx.execute(
                "UPDATE community_subscriptions
                 SET history_from_ms = max(COALESCE(history_from_ms, ?2), ?2)
                 WHERE community = ?1",
                params![community, newest],
            )?;
        }
        Ok(given)
    }
}

/// Step 4's admission for a voucher about to be stored (ADR 0048, "One
/// voucher a period"): of an issuer's vouchers for one subject published in
/// one 10-day period, the node keeps the lowest ID. One with a higher ID
/// already here is displaced by it. False if one with a lower ID is here:
/// then the caller keeps this one's row as displaced, as if it had come
/// first and been displaced, and refuses it. Either way every node ends
/// with the same rows, whatever order they came in.
pub(super) fn admit(tx: &Transaction, community: &CommunityId, v: &VoucherFacts) -> Result<bool> {
    // The period's rows that aren't displaced: the one that holds it. Rows
    // of displaced vouchers are kept beside it, so the period can have
    // several rows, and one picked from them all could be a displaced one
    // with a higher ID, which let a second voucher into the period.
    let held: Vec<String> = tx
        .prepare_cached(
            "SELECT id FROM community_walk
             WHERE community = ?1 AND issuer = ?2 AND subject = ?3 AND period = ?4
               AND verdict != 'displaced'",
        )?
        .query_map(
            params![
                community.to_string(),
                v.issuer.to_string(),
                v.subject.to_string(),
                standing::period(v.published_ms)
            ],
            |r| r.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    let held: Vec<ObjectId> = held.iter().map(|id| id.parse()).collect::<Result<_>>()?;
    if held.iter().any(|held| *held < v.id) {
        return Ok(false);
    }
    for held in held {
        displace(tx, community, &held)?;
    }
    Ok(true)
}

/// Keeps the row of `v`, refused at intake because its period admits a
/// lower ID: the same row it would have had if it had come first.
pub(super) fn keep_displaced(
    tx: &Transaction,
    community: &CommunityId,
    v: &VoucherFacts,
) -> Result<()> {
    insert_row(
        tx,
        community,
        v,
        "displaced",
        Some("its period admits a lower ID"),
    )?;
    // A voucher that came before it and waits for it is walked again, and
    // finds it displaced, as it would have had this one come first.
    walk_again_above(tx, &v.id)
}

fn insert_row(
    tx: &Transaction,
    community: &CommunityId,
    v: &VoucherFacts,
    verdict: &str,
    reason: Option<&str>,
) -> Result<()> {
    tx.execute(
        "INSERT INTO community_walk
         (id, community, issuer, subject, period, published_ms, basis, verdict, reason)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            v.id.to_string(),
            community.to_string(),
            v.issuer.to_string(),
            v.subject.to_string(),
            standing::period(v.published_ms),
            v.published_ms,
            serde_json::to_string(&v.basis)?,
            verdict,
            reason
        ],
    )?;
    Ok(())
}

/// `id` loses its period to a lower ID: its record goes, its row stays as
/// displaced, and every voucher whose verdict read it is walked again.
fn displace(tx: &Transaction, community: &CommunityId, id: &ObjectId) -> Result<()> {
    tx.execute(
        "UPDATE community_walk
         SET verdict = 'displaced', reason = 'its period admits a lower ID'
         WHERE id = ?1",
        params![id.to_string()],
    )?;
    tx.execute(
        "DELETE FROM community_walk_waits WHERE voucher = ?1",
        params![id.to_string()],
    )?;
    walk_again_above(tx, id)?;
    remove_record(tx, &community.to_string(), &id.to_string())
}

/// Every held voucher whose basis reaches `id`, directly or through others,
/// goes back to undecided. A refused one stays refused: a voucher that
/// wasn't shown valid with `id` counted isn't shown valid without it.
fn walk_again_above(tx: &Transaction, id: &ObjectId) -> Result<()> {
    let above: Vec<String> = tx
        .prepare(
            "WITH RECURSIVE above(id) AS (
                 SELECT record FROM community_deps WHERE needs = ?1
                 UNION
                 SELECT d.record FROM community_deps d JOIN above a ON d.needs = a.id
             )
             SELECT w.id FROM community_walk w JOIN above a ON a.id = w.id
             WHERE w.verdict IN ('valid', 'waiting')",
        )?
        .query_map(params![id.to_string()], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for v in above {
        undecide(tx, &v)?;
    }
    Ok(())
}

fn undecide(tx: &Transaction, id: &str) -> Result<()> {
    tx.execute(
        "UPDATE community_walk SET verdict = 'todo', reason = NULL WHERE id = ?1",
        params![id],
    )?;
    tx.execute(
        "DELETE FROM community_walk_waits WHERE voucher = ?1",
        params![id],
    )?;
    Ok(())
}

/// A voucher just stored: undecided until walked. Any voucher waiting for
/// it is walked again.
pub(super) fn stored(tx: &Transaction, community: &CommunityId, v: &VoucherFacts) -> Result<()> {
    insert_row(tx, community, v, "todo", None)?;
    let waiting: Vec<String> = tx
        .prepare("SELECT voucher FROM community_walk_waits WHERE missing = ?1")?
        .query_map(params![v.id.to_string()], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for w in waiting {
        undecide(tx, &w)?;
    }
    Ok(())
}

impl Db {
    /// Up to `limit` of the vouchers `community`'s walks wait for that
    /// aren't here: what to ask a peer for by ID (ADR 0048, "Issuer basis":
    /// a walk fetches what's missing with `get`). In ID order from `from`
    /// on, then round from the start, so a caller that starts somewhere
    /// else each time gets to every one of them, even while some can't be
    /// had from anyone. Each missing ID is read once, however many
    /// vouchers wait for it.
    pub(crate) fn walk_missing(
        &self,
        community: &CommunityId,
        from: &str,
        limit: usize,
    ) -> Result<Vec<ObjectId>> {
        let conn = self.conn();
        // `?2` the first ID to read, `?3` the one to stop before.
        let mut stmt = conn.prepare_cached(
            "WITH RECURSIVE m(id) AS (
                 SELECT MIN(missing) FROM community_walk_waits
                 WHERE missing >= ?2 AND missing < ?3
                 UNION ALL
                 SELECT (SELECT MIN(missing) FROM community_walk_waits
                         WHERE missing > m.id AND missing < ?3)
                 FROM m WHERE m.id IS NOT NULL
             )
             SELECT id FROM m
             WHERE id IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM community_records r WHERE r.id = m.id)
               AND NOT EXISTS (SELECT 1 FROM community_walk k WHERE k.id = m.id)
               AND EXISTS (SELECT 1 FROM community_walk_waits x
                           CROSS JOIN community_walk w ON w.id = x.voucher
                           WHERE x.missing = m.id AND w.community = ?1)
             LIMIT ?4",
        )?;
        let mut ids: Vec<ObjectId> = Vec::new();
        // Past every ID: they're written in hex.
        for (first, before) in [(from, "~"), ("", from)] {
            let more: Vec<String> = stmt
                .query_map(
                    params![
                        community.to_string(),
                        first,
                        before,
                        (limit - ids.len()) as i64
                    ],
                    |r| r.get(0),
                )?
                .collect::<rusqlite::Result<_>>()?;
            for id in more {
                ids.push(id.parse()?);
            }
            if ids.len() >= limit {
                break;
            }
        }
        Ok(ids)
    }

    /// `community`'s vouchers kept only as another's basis: past their own
    /// 60 days, and kept because a held record names them or a walk waits
    /// on them ("Keeping the chain"). For `osp-sim`'s reports (part 11).
    #[cfg(any(test, feature = "community-fixtures"))]
    pub(crate) fn vouchers_kept_as_basis(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<Vec<ObjectId>> {
        let ids: Vec<String> = self
            .conn()
            .prepare(
                "SELECT r.id FROM community_records r
                 WHERE r.community = ?1 AND r.kind = ?2 AND r.published_ms <= ?3
                   AND (EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = r.id)
                        OR EXISTS (SELECT 1 FROM community_walk_waits w WHERE w.missing = r.id))",
            )?
            .query_map(
                params![community.to_string(), VOUCHER, now - KEPT_MS],
                |r| r.get(0),
            )?
            .collect::<rusqlite::Result<_>>()?;
        ids.into_iter().map(|id| id.parse()).collect()
    }

    /// One batch of walking `community`'s undecided vouchers, oldest first,
    /// looking at no more than `budget` (ADR 0048, choice 6: 256). Verdicts
    /// are kept as they're reached; a voucher found refused is removed,
    /// its row kept. Rows of refused and displaced vouchers that nothing
    /// names go once they're 60 days old, or past the newest 10,000 a
    /// community, and rows of communities no longer subscribed go.
    ///
    /// The answers these vouchers came in wait for this (5.1b). It's logged
    /// before anyone can hear of it, so the log has no credit before the
    /// verdict it rests on.
    pub(crate) fn walk_vouchers(
        &self,
        community: &CommunityId,
        budget: usize,
        now: i64,
    ) -> Result<WalkStep> {
        let started = Instant::now();
        let step = {
            let conn = self.conn();
            let step = Self::walk_batch(&conn, community, budget, now)?;
            // Still holding the database: numbered in commit order.
            self.standing_log().push(|| StandingEvent::Walked {
                community: *community,
                verdicts: (step.verdicts.iter())
                    .map(|(id, verdict, why)| (*id, Cow::Borrowed(*verdict), why.clone()))
                    .collect(),
                more: step.more,
                took_ms: started.elapsed().as_millis() as u64,
                at_ms: now,
            });
            step
        };
        self.answers().walked(&step.verdicts, now);
        // And what names one of these may be decided now.
        self.find_behind_again(community, &step.verdicts, now)?;
        Ok(step)
    }

    /// The batch, in a transaction of its own.
    fn walk_batch(
        conn: &Connection,
        community: &CommunityId,
        budget: usize,
        now: i64,
    ) -> Result<WalkStep> {
        let tx = conn.unchecked_transaction()?;
        forget_settled(&tx, now)?;
        tx.execute(
            "DELETE FROM community_walk WHERE id IN (
                 SELECT id FROM community_walk
                 WHERE community = ?1 AND verdict IN ('refused', 'displaced')
                   AND id NOT IN (SELECT needs FROM community_deps)
                 ORDER BY published_ms DESC, id DESC
                 LIMIT -1 OFFSET ?2)",
            params![community.to_string(), MAX_SETTLED],
        )?;
        // A walk row going takes its waits with it (`IDLE_ROUNDS_STEP`),
        // where this looked through every wait each round for any left.
        #[cfg(debug_assertions)]
        {
            let left: i64 = tx.query_row(
                "/* check */ SELECT COUNT(*) FROM community_walk_waits
                 WHERE voucher NOT IN (SELECT id FROM community_walk)",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(left, 0, "waits were left behind by walk rows that went");
        }
        sweep_expired(&tx, community, now)?;
        let todo: Vec<ObjectId> = tx
            .prepare(
                "SELECT id FROM community_walk
                 WHERE community = ?1 AND verdict = 'todo'
                 ORDER BY published_ms, id",
            )?
            .query_map(params![community.to_string()], |r| r.get::<_, String>(0))?
            .map(|id| id?.parse())
            .collect::<Result<_>>()?;
        let mut step = WalkStep::default();
        // A round runs a batch whether or not anything waits, and most find
        // nothing: they read no voucher. Loading them all costs a batch as
        // much as the community holds (5.6's size trial).
        if todo.is_empty() {
            tx.commit()?;
            return Ok(step);
        }
        let mut held = Held::load(&tx, community)?;
        let mut looked = 0;
        for root in todo {
            if looked >= budget {
                step.more = true;
                break;
            }
            if held.kept(&root).is_some() {
                // Decided on the way to an earlier one.
                continue;
            }
            let (walked, reached) = standing::walk(&root, &held, budget - looked);
            looked += reached.len().max(1);
            for (id, verdict) in reached {
                keep(&tx, community, &id, &verdict, &mut step)?;
                held.decided.insert(id, verdict);
            }
            if let Walked::Paused { .. } = walked {
                step.more = true;
                break;
            }
        }
        tx.commit()?;
        Ok(step)
    }

    /// `ExpiredVouchers`, asked for `need` bytes or nothing, as the round's
    /// fit asks it (`Db::ask_for_room`), for the tests.
    #[cfg(test)]
    pub(crate) fn trim_voucher_chain(
        &self,
        community: &CommunityId,
        need: u64,
        now: i64,
    ) -> Result<Option<Given>> {
        self.ask_for_room(&ExpiredVouchers { now }, community, need, true)
    }

    /// A voucher's verdict as this node keeps it: `None` if it hasn't taken
    /// it in, `todo` if not yet walked.
    #[cfg(test)]
    pub(crate) fn voucher_verdict(&self, id: &ObjectId) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT verdict FROM community_walk WHERE id = ?1",
                params![id.to_string()],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Whether any of `community`'s vouchers is left to walk.
    #[cfg(test)]
    pub(crate) fn vouchers_to_walk(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM community_walk WHERE community = ?1 AND verdict = 'todo' LIMIT 1",
                params![community.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }
}

/// Keeps one verdict a walk reached.
fn keep(
    tx: &Transaction,
    community: &CommunityId,
    id: &ObjectId,
    verdict: &Verdict,
    step: &mut WalkStep,
) -> Result<()> {
    let id_s = id.to_string();
    step.decided += 1;
    step.verdicts.push(match verdict {
        Verdict::Valid => (*id, "valid", None),
        Verdict::Waiting { .. } => (*id, "waiting", None),
        Verdict::Refused(reason) => (*id, "refused", Some(reason.to_string())),
    });
    match verdict {
        Verdict::Valid => {
            step.valid += 1;
            tx.execute(
                "UPDATE community_walk SET verdict = 'valid' WHERE id = ?1",
                params![id_s],
            )?;
            // Served from now, so listed from now: after every cursor that
            // passed it while it wasn't (ADR 0049, 6.0f). An early delete
            // gets a new place the same way once its target is here.
            let seq = super::community::next_seq(tx)?;
            tx.execute(
                "UPDATE community_records SET seq = ?2 WHERE id = ?1",
                params![id_s, seq],
            )?;
            tx.execute(
                "UPDATE community_live SET seq = ?2 WHERE id = ?1",
                params![id_s, seq],
            )?;
        }
        Verdict::Waiting { missing } => {
            tx.execute(
                "UPDATE community_walk SET verdict = 'waiting' WHERE id = ?1",
                params![id_s],
            )?;
            for m in missing {
                tx.execute(
                    "INSERT OR IGNORE INTO community_walk_waits (missing, voucher)
                     VALUES (?1, ?2)",
                    params![m.to_string(), id_s],
                )?;
            }
        }
        Verdict::Refused(reason) => {
            step.refused += 1;
            // Set first, so the trigger keeps the row.
            tx.execute(
                "UPDATE community_walk SET verdict = 'refused', reason = ?2 WHERE id = ?1",
                params![id_s, reason],
            )?;
            remove_record(tx, &community.to_string(), &id_s)?;
        }
    }
    Ok(())
}

/// One community's vouchers as the walk reads them: every row, and the
/// founding members' standing.
struct Held {
    community: CommunityId,
    rows: HashMap<ObjectId, Row>,
    /// Activation, from the founding record's own `published`, and the
    /// founding members.
    founding: Option<(i64, BTreeSet<PublicKey>)>,
    /// Verdicts reached in this batch.
    decided: HashMap<ObjectId, Verdict>,
}

struct Row {
    facts: VoucherFacts,
    verdict: String,
    reason: Option<String>,
    missing: Vec<ObjectId>,
}

#[cfg(test)]
thread_local! {
    /// Times this thread loaded a community's vouchers for a walk.
    static LOADS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Held {
    fn load(tx: &Transaction, community: &CommunityId) -> Result<Self> {
        #[cfg(test)]
        LOADS.with(|n| n.set(n.get() + 1));
        let c = community.to_string();
        let mut rows = HashMap::new();
        let mut stmt = tx.prepare(
            "SELECT id, issuer, subject, published_ms, basis, verdict, reason
             FROM community_walk WHERE community = ?1",
        )?;
        let mut q = stmt.query(params![c])?;
        while let Some(r) = q.next()? {
            let id: ObjectId = r.get::<_, String>(0)?.parse()?;
            let basis: IssuerBasis = serde_json::from_str(&r.get::<_, String>(4)?)?;
            let facts = VoucherFacts {
                id,
                issuer: r.get::<_, String>(1)?.parse()?,
                subject: r.get::<_, String>(2)?.parse()?,
                published_ms: r.get(3)?,
                basis,
            };
            rows.insert(
                id,
                Row {
                    facts,
                    verdict: r.get(5)?,
                    reason: r.get(6)?,
                    missing: Vec::new(),
                },
            );
        }
        let mut stmt = tx.prepare(
            "SELECT x.voucher, x.missing FROM community_walk_waits x
             JOIN community_walk w ON w.id = x.voucher WHERE w.community = ?1",
        )?;
        let mut q = stmt.query(params![c])?;
        while let Some(r) = q.next()? {
            let voucher: ObjectId = r.get::<_, String>(0)?.parse()?;
            let missing: ObjectId = r.get::<_, String>(1)?.parse()?;
            if let Some(row) = rows.get_mut(&voucher) {
                row.missing.push(missing);
            }
        }
        for row in rows.values_mut() {
            row.missing.sort_unstable();
        }
        Ok(Self {
            community: *community,
            rows,
            founding: founding(tx, community)?,
            decided: HashMap::new(),
        })
    }
}

impl Held {
    /// Only the vouchers `ids`, with founding standing: enough to read a
    /// named basis ([`basis_check`]).
    fn load_only(tx: &Transaction, community: &CommunityId, ids: &[ObjectId]) -> Result<Self> {
        let mut rows = HashMap::new();
        let mut stmt = tx.prepare(
            "SELECT issuer, subject, published_ms, basis, verdict, reason
             FROM community_walk WHERE community = ?1 AND id = ?2",
        )?;
        for id in ids {
            let row = stmt
                .query_row(params![community.to_string(), id.to_string()], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, Option<String>>(5)?,
                    ))
                })
                .optional()?;
            let Some((issuer, subject, published_ms, basis, verdict, reason)) = row else {
                continue;
            };
            let facts = VoucherFacts {
                id: *id,
                issuer: issuer.parse()?,
                subject: subject.parse()?,
                published_ms,
                basis: serde_json::from_str(&basis)?,
            };
            rows.insert(
                *id,
                Row {
                    facts,
                    verdict,
                    reason,
                    missing: Vec::new(),
                },
            );
        }
        Ok(Self {
            community: *community,
            rows,
            founding: founding(tx, community)?,
            decided: HashMap::new(),
        })
    }
}

/// What a check of `basis` reads ([`standing::basis_check`]), for rules
/// that read it through another, such as [`writer::recognition_check`].
///
/// [`writer::recognition_check`]: osp_proto::writer::recognition_check
pub(super) fn evidence(
    tx: &Transaction,
    community: &CommunityId,
    basis: &IssuerBasis,
) -> Result<impl Evidence + use<>> {
    Held::load_only(tx, community, basis.vouchers())
}

/// Whether the voucher `id` is known here, as a record a basis names
/// needs: held, or its walk's row kept after its record went (refused,
/// displaced or dropped for room), which is all a basis reads of it.
pub(super) fn known(conn: &Connection, id: &ObjectId) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_walk WHERE id = ?1",
            params![id.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// When `community` was activated, from its founding record's own date,
/// and its founding members.
pub(super) fn founding(
    tx: &Transaction,
    community: &CommunityId,
) -> Result<Option<(i64, BTreeSet<PublicKey>)>> {
    let c = community.to_string();
    let signed: Option<String> = tx
        .query_row(
            "SELECT signed FROM community_records WHERE id = ?1",
            params![c],
            |r| r.get(0),
        )
        .optional()?;
    let Some(signed) = signed else {
        return Ok(None);
    };
    let obj: SignedObject = serde_json::from_str(&signed).context("corrupt community record")?;
    let Payload::Community(record) = obj.stored_payload()? else {
        bail!("a stored community record isn't one");
    };
    let activation = osp_proto::parse_rfc3339_ms(&record.published)
        .context("a founding record's date can't be read")?;
    let members = tx
        .prepare("SELECT member FROM community_members WHERE community = ?1")?
        .query_map(params![c], |r| r.get::<_, String>(0))?
        .map(|m| Ok(m?.parse()?))
        .collect::<Result<_>>()?;
    Ok(Some((activation, members)))
}

impl Evidence for Held {
    fn voucher(&self, id: &ObjectId) -> Option<VoucherFacts> {
        self.rows.get(id).map(|r| r.facts.clone())
    }

    fn admitted(&self, voucher: &VoucherFacts) -> bool {
        self.rows
            .get(&voucher.id)
            .is_some_and(|r| r.verdict != "displaced")
    }

    fn founding(&self, identity: &PublicKey) -> Option<(i64, i64)> {
        let (activation, members) = self.founding.as_ref()?;
        members.contains(identity).then(|| {
            (
                *activation,
                standing::founding_until(&self.community, identity, *activation),
            )
        })
    }

    fn kept(&self, id: &ObjectId) -> Option<Verdict> {
        if let Some(v) = self.decided.get(id) {
            return Some(v.clone());
        }
        let row = self.rows.get(id)?;
        match row.verdict.as_str() {
            "valid" => Some(Verdict::Valid),
            "refused" | "displaced" => {
                Some(Verdict::Refused(row.reason.clone().unwrap_or_default()))
            }
            "waiting" => Some(Verdict::Waiting {
                missing: row.missing.clone(),
            }),
            _ => None,
        }
    }
}

#[cfg(all(test, feature = "community-fixtures"))]
pub(super) mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        community::{CommunityBody, CommunityDelete, CommunityRecord, FixtureFounding, Scope},
        standing::{
            DAY_MS, MembershipReactivation, MembershipVoucher, MembershipWithdrawal, POLICY,
        },
    };
    use tempfile::TempDir;

    use super::*;
    use crate::community::Received;
    use crate::community_answers::GetAnswer;
    use crate::db::community::{SERVABLE, servable_ids_sql, servable_one_sql};
    use crate::db::community_behind::known;

    const WALK: usize = standing::WALK_BATCH;

    /// 2027-01-15, in Unix milliseconds.
    pub(in crate::db) const T0: i64 = 1_800_000_000_000;

    pub(in crate::db) fn key(byte: u8) -> SecretKey {
        SecretKey::from_bytes(&[byte; 32])
    }

    pub(in crate::db) fn sign_at(
        by: &SecretKey,
        community: Option<CommunityId>,
        body: CommunityBody,
        at: i64,
    ) -> SignedObject {
        let record = CommunityRecord {
            actor: by.public(),
            published: osp_proto::rfc3339_from_ms(at as u64),
            community,
            body,
        };
        SignedObject::sign(by, &Payload::Community(record)).unwrap()
    }

    /// Gardeners, founded at T0 by Alice with Alice and Bob as members.
    pub(in crate::db) fn gardeners(
        alice: &SecretKey,
        bob: &SecretKey,
    ) -> (SignedObject, CommunityId) {
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice.public(), bob.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        });
        let obj = sign_at(alice, None, body, T0);
        let id = CommunityId::of_founding(obj.id());
        (obj, id)
    }

    pub(in crate::db) fn voucher(
        by: &SecretKey,
        c: CommunityId,
        subject: &SecretKey,
        basis: &[&SignedObject],
        day: i64,
    ) -> SignedObject {
        let issuer_basis = if basis.is_empty() {
            IssuerBasis::Founding
        } else {
            IssuerBasis::Vouchers {
                vouchers: basis.iter().map(|b| b.id()).collect(),
            }
        };
        let body = CommunityBody::MembershipVoucher(MembershipVoucher {
            subject: subject.public(),
            renews: None,
            issuer_basis,
            policy: POLICY,
        });
        sign_at(by, Some(c), body, T0 + day * DAY_MS)
    }

    pub(in crate::db) fn open() -> (TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        (dir, db)
    }

    /// Inside every test voucher's 60 days, so no row ages out.
    pub(in crate::db) const NOW: i64 = T0 + 40 * DAY_MS;

    pub(in crate::db) fn receive(db: &Db, obj: &SignedObject) -> Result<Received> {
        db.receive_community(obj, None, NOW, |o| o.verify())
    }

    pub(in crate::db) fn subscribed(db: &Db, found: &SignedObject, c: &CommunityId) {
        receive(db, found).unwrap();
        assert!(db.activate_subscription(c, T0).unwrap());
    }

    pub(in crate::db) fn walk_all(db: &Db, c: &CommunityId) -> WalkStep {
        db.walk_vouchers(c, standing::WALK_BATCH, NOW).unwrap()
    }

    pub(in crate::db) fn verdict(db: &Db, v: &SignedObject) -> Option<String> {
        db.voucher_verdict(&v.id()).unwrap()
    }

    pub(in crate::db) fn served(db: &Db, c: &CommunityId, v: &SignedObject) -> bool {
        db.community_servable(c, &v.id()).unwrap().is_some()
    }

    /// Alice and Bob, founding members, vouch for Kim; Kim, a member now,
    /// vouches for Jimmy on her vouchers. Each is stored at once, counts
    /// for nothing until walked, and is served and listed once valid.
    #[test]
    fn a_voucher_is_stored_then_walked_to_founding_then_served() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 10);
        for v in [&a, &b, &k] {
            assert_eq!(receive(&db, v).unwrap(), Received::Stored { woke: 0 });
            assert_eq!(verdict(&db, v).as_deref(), Some("todo"));
            assert!(!served(&db, &c, v), "not served before it's walked");
        }
        assert!(db.vouchers_to_walk(&c).unwrap());
        let step = walk_all(&db, &c);
        assert_eq!((step.decided, step.valid, step.more), (3, 3, false));
        for v in [&a, &b, &k] {
            assert_eq!(verdict(&db, v).as_deref(), Some("valid"));
            assert!(served(&db, &c, v));
        }
        let listed = db.community_ids(&c, Scope::Membership, 0, 100).unwrap();
        assert_eq!(listed.len(), 3);
        // Walked once, never again.
        assert_eq!(walk_all(&db, &c), WalkStep::default());
    }

    /// Kim's voucher for Jimmy comes before those it rests on: it's
    /// stored, waits without being refused, and is walked again once they
    /// come. The pending table isn't used.
    #[test]
    fn a_voucher_waits_for_its_basis_and_is_walked_again_when_it_comes() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 10);
        assert_eq!(receive(&db, &k).unwrap(), Received::Stored { woke: 0 });
        assert!(!db.community_pending(&k.id()).unwrap());
        walk_all(&db, &c);
        assert_eq!(verdict(&db, &k).as_deref(), Some("waiting"));
        receive(&db, &a).unwrap();
        // One of two isn't enough to decide: it waits on.
        walk_all(&db, &c);
        assert_eq!(verdict(&db, &k).as_deref(), Some("waiting"));
        receive(&db, &b).unwrap();
        assert_eq!(verdict(&db, &k).as_deref(), Some("todo"));
        walk_all(&db, &c);
        assert_eq!(verdict(&db, &k).as_deref(), Some("valid"));
    }

    /// A voucher found valid takes a new place at the end of this node's
    /// list (ADR 0049, 6.0f). Kim's voucher for Jimmy is stored first and
    /// waits, unserved, for Alice's and Bob's for her. Alice's comes and is
    /// served: a peer that lists now reads past the place Kim's was stored
    /// at. When Bob's comes and Kim's is found valid, that peer's next
    /// list still offers it. No new epoch is picked for it, and the views
    /// keep the place the records have.
    #[test]
    fn a_voucher_found_valid_is_listed_after_the_cursors_that_passed_it() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 10);
        let epoch = db.community_epoch().unwrap();
        receive(&db, &k).unwrap();
        walk_all(&db, &c);
        receive(&db, &a).unwrap();
        walk_all(&db, &c);
        assert_eq!(verdict(&db, &k).as_deref(), Some("waiting"));
        // A peer lists the membership scope: Alice's voucher, stored after
        // Kim's, is all this node serves there.
        let listed = db.community_ids(&c, Scope::Membership, 0, 100).unwrap();
        let ids: Vec<ObjectId> = listed.iter().map(|h| h.id).collect();
        assert_eq!(ids, [a.id()]);
        let cursor = listed[0].seq;

        receive(&db, &b).unwrap();
        walk_all(&db, &c);
        assert_eq!(verdict(&db, &k).as_deref(), Some("valid"));
        let mut after: Vec<ObjectId> = db
            .community_ids(&c, Scope::Membership, cursor, 100)
            .unwrap()
            .iter()
            .map(|h| h.id)
            .collect();
        after.sort();
        let mut want = vec![b.id(), k.id()];
        want.sort();
        assert_eq!(
            after, want,
            "a voucher found valid stayed behind a peer's cursor"
        );
        assert_eq!(db.community_epoch().unwrap(), epoch);
        let views = db.community_views().unwrap();
        db.rebuild_community_views().unwrap();
        assert_eq!(db.community_views().unwrap(), views);
    }

    /// What a walk waits for is what to ask a peer for: each missing
    /// voucher once, whoever waits for it, none that's here, and from any
    /// place in their order round to the same place. A voucher past its 60
    /// days is taken once a walk waits for it, and not before.
    #[test]
    fn the_vouchers_walks_wait_for_are_listed_to_ask_for_once_each() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy, jo) = (key(1), key(2), key(3), key(4), key(5));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 10);
        let k2 = voucher(&kim, c, &jo, &[&a, &b], 11);
        assert!(db.walk_missing(&c, "", 10).unwrap().is_empty());
        // Long after: Alice's and Bob's are past their 60 days, and
        // nothing here names them, so offered first they aren't taken.
        let late = T0 + 65 * DAY_MS;
        let take = |v: &SignedObject| db.receive_community(v, None, late, |o| o.verify());
        assert_eq!(take(&a).unwrap(), Received::Unneeded);
        for v in [&k, &k2] {
            assert_eq!(take(v).unwrap(), Received::Stored { woke: 0 });
        }
        db.walk_vouchers(&c, standing::WALK_BATCH, late).unwrap();
        for v in [&k, &k2] {
            assert_eq!(verdict(&db, v).as_deref(), Some("waiting"));
        }
        // Two wait for the same two: each is asked for once.
        let mut both = vec![a.id(), b.id()];
        both.sort_unstable();
        assert_eq!(db.walk_missing(&c, "", 10).unwrap(), both);
        assert_eq!(db.walk_missing(&c, "", 1).unwrap(), both[..1]);
        // From between them: the later one, then round to the earlier.
        let between = both[1].to_string();
        assert_eq!(
            db.walk_missing(&c, &between, 10).unwrap(),
            vec![both[1], both[0]]
        );
        assert_eq!(db.walk_missing(&c, &between, 1).unwrap(), both[1..]);
        assert_eq!(db.walk_missing(&c, "~", 10).unwrap(), both);
        // Another community's walks wait for none of them.
        let (_, other) = gardeners(&bob, &alice);
        assert!(db.walk_missing(&other, "", 10).unwrap().is_empty());
        // One comes, and is taken now that a walk waits for it. Those
        // that waited are to walk again, and wait for nothing until they
        // are: then for the other, which is the one to ask for.
        assert_eq!(take(&a).unwrap(), Received::Stored { woke: 0 });
        assert!(db.walk_missing(&c, "", 10).unwrap().is_empty());
        db.walk_vouchers(&c, standing::WALK_BATCH, late).unwrap();
        assert_eq!(db.walk_missing(&c, "", 10).unwrap(), vec![b.id()]);
        assert!(matches!(take(&b).unwrap(), Received::Stored { .. }));
        assert!(db.walk_missing(&c, "", 10).unwrap().is_empty());
        db.walk_vouchers(&c, standing::WALK_BATCH, late).unwrap();
        for v in [&a, &b, &k, &k2] {
            assert_eq!(verdict(&db, v).as_deref(), Some("valid"));
        }
    }

    /// The clean-up before a walk forgets the rows that one statement over
    /// the whole table forgot, as it was before ADR 0052. Over 20 sets of
    /// rows made at random: four communities, two of them subscribed to,
    /// with rows of every verdict, old and new, some named by a record.
    #[test]
    fn the_clean_up_by_index_forgets_the_rows_a_read_of_the_whole_table_forgot() {
        use crate::db::community::{Draw, all_rows};
        let whole = "DELETE FROM community_walk
             WHERE (verdict IN ('refused', 'displaced') AND published_ms < ?1
                    AND id NOT IN (SELECT needs FROM community_deps))
                OR community NOT IN (SELECT community FROM community_subscriptions)";
        let left = "SELECT id FROM community_walk ORDER BY id";
        let now = T0 + 200 * DAY_MS;
        let mut forgotten = 0;
        for seed in 1..=20 {
            let (_dir, db) = open();
            let mut draw = Draw(seed);
            let communities: Vec<CommunityId> = (1..=4u8)
                .map(|n| CommunityId::from_bytes([n; 32]))
                .collect();
            for c in &communities[..2] {
                db.begin_subscription(c, T0).unwrap();
            }
            let conn = db.conn();
            for n in 0..300 {
                let verdict =
                    ["todo", "waiting", "valid", "refused", "displaced"][draw.below(5) as usize];
                conn.execute(
                    "INSERT INTO community_walk
                         (id, community, issuer, subject, period, published_ms, basis, verdict)
                     VALUES (?1, ?2, 'i', 's', ?3, ?4, '', ?5)",
                    params![
                        format!("v{n}"),
                        communities[draw.below(4) as usize].to_string(),
                        n as i64,
                        now - draw.below(120) as i64 * DAY_MS,
                        verdict
                    ],
                )
                .unwrap();
                if draw.one_in(4) {
                    conn.execute(
                        "INSERT INTO community_deps (record, needs) VALUES (?1, ?2)",
                        params![format!("x{n}"), format!("v{}", draw.below(n + 1))],
                    )
                    .unwrap();
                }
            }
            let before = all_rows(&conn, left, []).len();
            let was = {
                let tx = conn.unchecked_transaction().unwrap();
                tx.execute(whole, params![now - KEPT_MS]).unwrap();
                all_rows(&tx, left, [])
                // Dropped: undone.
            };
            assert_eq!(all_rows(&conn, left, []).len(), before);
            let tx = conn.unchecked_transaction().unwrap();
            forget_settled(&tx, now).unwrap();
            assert_eq!(all_rows(&tx, left, []), was, "seed {seed}");
            tx.commit().unwrap();
            forgotten += before - was.len();
        }
        // Most of two communities' rows and some of the other two's.
        assert!(forgotten > 20 * 150, "{forgotten} rows forgotten in all");
    }

    /// Mallory and Nick aren't members. Mallory vouches for Nick on no
    /// founding standing, and Nick for Mallory on that: refused once
    /// walked, the records go, the verdicts stay, and the same vouchers
    /// offered again are no news.
    #[test]
    fn newcomers_vouching_for_each_other_are_refused_and_not_taken_in_again() {
        let (_dir, db) = open();
        let (alice, bob, mallory, nick) = (key(1), key(2), key(5), key(6));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let m = voucher(&mallory, c, &nick, &[], 3);
        let n1 = voucher(&nick, c, &mallory, &[], 4);
        let n2 = voucher(&alice, c, &mallory, &[], 4);
        let m2 = voucher(&mallory, c, &nick, &[&n1, &n2], 13);
        for v in [&m, &n1, &n2, &m2] {
            receive(&db, v).unwrap();
        }
        let step = walk_all(&db, &c);
        assert_eq!((step.decided, step.valid, step.refused), (4, 1, 3));
        for v in [&m, &n1, &m2] {
            assert_eq!(verdict(&db, v).as_deref(), Some("refused"));
            assert!(!db.community_has(&v.id()).unwrap());
            assert_eq!(receive(&db, v).unwrap(), Received::Had);
        }
        // Alice's alone isn't two issuers.
        assert_eq!(verdict(&db, &n2).as_deref(), Some("valid"));
    }

    /// Two vouchers of Alice's for Kim in one 10-day period, delivered in
    /// both orders: each node keeps the lower ID, and a voucher that rested
    /// on the higher one is walked again without it.
    #[test]
    fn a_period_keeps_the_lower_id_in_either_order() {
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let (found, c) = gardeners(&alice, &bob);
        let x = voucher(&alice, c, &kim, &[], 3);
        let y = voucher(&alice, c, &kim, &[], 5);
        let (low, high) = if x.id() < y.id() { (x, y) } else { (y, x) };
        let b = voucher(&bob, c, &kim, &[], 4);
        let on_high = voucher(&kim, c, &jimmy, &[&high, &b], 10);

        let mut ends = Vec::new();
        for low_first in [true, false] {
            let (_dir, db) = open();
            subscribed(&db, &found, &c);
            receive(&db, &b).unwrap();
            if low_first {
                receive(&db, &low).unwrap();
                let err = receive(&db, &high).unwrap_err();
                assert!(err.to_string().contains("period"), "{err:#}");
                assert_eq!(verdict(&db, &high).as_deref(), Some("displaced"));
                assert_eq!(receive(&db, &high).unwrap(), Received::Had);
                receive(&db, &on_high).unwrap();
            } else {
                receive(&db, &high).unwrap();
                receive(&db, &on_high).unwrap();
                walk_all(&db, &c);
                assert_eq!(verdict(&db, &on_high).as_deref(), Some("valid"));
                receive(&db, &low).unwrap();
                assert_eq!(verdict(&db, &high).as_deref(), Some("displaced"));
                assert_eq!(verdict(&db, &on_high).as_deref(), Some("todo"));
                assert_eq!(receive(&db, &high).unwrap(), Received::Had);
            }
            walk_all(&db, &c);
            assert!(db.community_has(&low.id()).unwrap());
            assert!(!db.community_has(&high.id()).unwrap());
            ends.push([&low, &b, &on_high].map(|v| verdict(&db, v)));
        }
        assert_eq!(ends[0], ends[1]);
        // Without the higher one Kim had one issuer when she signed.
        assert_eq!(ends[0][2].as_deref(), Some("refused"));
    }

    /// Kim's voucher for Jimmy names one of Alice's that hasn't come, and
    /// waits for it. When it comes it is turned away at the door, displaced
    /// by the lower ID in its period. Kim's is walked again and refused, as
    /// it is at a node the displaced one reached first. Found by the
    /// generated sets below: it used to be left waiting, and Jimmy shown as
    /// pending, for as long as the voucher was kept.
    #[test]
    fn a_voucher_waiting_for_one_displaced_as_it_comes_is_walked_again() {
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let (found, c) = gardeners(&alice, &bob);
        let x = voucher(&alice, c, &kim, &[], 3);
        let y = voucher(&alice, c, &kim, &[], 5);
        let (low, high) = if x.id() < y.id() { (x, y) } else { (y, x) };
        let b = voucher(&bob, c, &kim, &[], 4);
        let on_high = voucher(&kim, c, &jimmy, &[&high, &b], 10);

        let (_dir, db) = open();
        subscribed(&db, &found, &c);
        for v in [&b, &low, &on_high] {
            receive(&db, v).unwrap();
        }
        walk_all(&db, &c);
        assert_eq!(verdict(&db, &on_high).as_deref(), Some("waiting"));

        let err = receive(&db, &high).unwrap_err();
        assert!(err.to_string().contains("period"), "{err:#}");
        assert_eq!(verdict(&db, &high).as_deref(), Some("displaced"));
        assert_eq!(verdict(&db, &on_high).as_deref(), Some("todo"));
        walk_all(&db, &c);
        assert_eq!(verdict(&db, &on_high).as_deref(), Some("refused"));
        assert!(!db.community_has(&on_high.id()).unwrap());
    }

    /// Three of Alice's vouchers for Kim in one period, in each of the six
    /// orders they can come in: the lowest ID is kept and valid, the other
    /// two are displaced. Found by the generated sets below: with a
    /// displaced row already kept for the period, the next arrival was
    /// compared with whichever of the period's rows was read first, and a
    /// second voucher could be let in.
    #[test]
    fn a_period_of_three_keeps_only_the_lowest_in_every_order() {
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let (found, c) = gardeners(&alice, &bob);
        let mut trio = [3, 4, 5].map(|day| voucher(&alice, c, &kim, &[], day));
        trio.sort_by_key(|v| v.id());
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let (_dir, db) = open();
            subscribed(&db, &found, &c);
            for i in order {
                // Stored, or turned away as displaced: the end says which.
                let _ = receive(&db, &trio[i]);
            }
            walk_all(&db, &c);
            let ends = [0, 1, 2].map(|i| verdict(&db, &trio[i]));
            assert_eq!(
                ends.each_ref().map(|v| v.as_deref()),
                [Some("valid"), Some("displaced"), Some("displaced")],
                "in the order {order:?}"
            );
            assert_eq!(
                [0, 1, 2].map(|i| db.community_has(&trio[i].id()).unwrap()),
                [true, false, false],
                "in the order {order:?}"
            );
        }
    }

    /// A voucher runs to its expiry: a delete of one is refused, and one
    /// its issuer sent first counts for nothing.
    #[test]
    fn a_voucher_cannot_be_deleted() {
        let (_dir, db) = open();
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let take_back = sign_at(
            &alice,
            Some(c),
            CommunityBody::Delete(CommunityDelete::own(a.id())),
            T0 + 4 * DAY_MS,
        );
        // First, before the voucher: kept, as any early delete is.
        receive(&db, &take_back).unwrap();
        receive(&db, &a).unwrap();
        walk_all(&db, &c);
        assert!(served(&db, &c, &a));
        // Rebuilt from scratch, the same.
        let views = db.community_views().unwrap();
        db.rebuild_community_views().unwrap();
        assert_eq!(db.community_views().unwrap(), views);
        // After it: refused.
        let again = sign_at(
            &alice,
            Some(c),
            CommunityBody::Delete(CommunityDelete::own(a.id())),
            T0 + 5 * DAY_MS,
        );
        let err = receive(&db, &again).unwrap_err();
        assert!(err.to_string().contains("can't be deleted"), "{err:#}");
    }

    fn leave(
        by: &SecretKey,
        c: CommunityId,
        after: Option<&SignedObject>,
        at: i64,
    ) -> SignedObject {
        let body = CommunityBody::MembershipWithdrawal(MembershipWithdrawal {
            after: after.map(|a| a.id()),
        });
        sign_at(by, Some(c), body, at)
    }

    fn rejoin(by: &SecretKey, c: CommunityId, withdrawal: &SignedObject, at: i64) -> SignedObject {
        let body = CommunityBody::MembershipReactivation(MembershipReactivation {
            withdrawal: withdrawal.id(),
        });
        sign_at(by, Some(c), body, at)
    }

    /// Kim leaves and rejoins Gardeners, as anyone may see. Her links are
    /// taken in from peers, served, essential and can't be deleted; a link
    /// that doesn't follow hers is refused, and one naming a link not here
    /// yet waits for it.
    #[test]
    fn kim_s_withdrawal_and_reactivation_are_public_and_checked_against_the_link_they_name() {
        let (_dir, db) = open();
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let peer = Some(key(9).public());
        let from_peer = |obj: &SignedObject| db.receive_community(obj, peer, NOW, |o| o.verify());

        let w = leave(&kim, c, None, T0 + 10 * DAY_MS);
        let r = rejoin(&kim, c, &w, T0 + 11 * DAY_MS);
        // The reactivation first: it waits for the withdrawal it names.
        assert_eq!(
            from_peer(&r).unwrap(),
            Received::Waiting {
                missing: vec![w.id()]
            }
        );
        assert_eq!(from_peer(&w).unwrap(), Received::Stored { woke: 1 });
        for link in [&w, &r] {
            assert!(served(&db, &c, link));
        }
        let listed = db.community_ids(&c, Scope::Membership, 0, 100).unwrap();
        assert_eq!(listed.len(), 2);
        let bytes = db.community_record_bytes(&c).unwrap();
        assert_eq!(
            bytes.essential, bytes.all,
            "a leaver must never count again for room"
        );

        // Too soon after the withdrawal, by someone else, or naming one of
        // the same kind: refused.
        let soon = rejoin(&kim, c, &w, T0 + 11 * DAY_MS - 1);
        let other = rejoin(&alice, c, &w, T0 + 12 * DAY_MS);
        let same_kind = leave(&kim, c, Some(&w), T0 + 12 * DAY_MS);
        for bad in [&soon, &other, &same_kind] {
            let err = from_peer(bad).unwrap_err();
            assert!(
                err.to_string().contains("must name its author's"),
                "{err:#}"
            );
        }
        // Leaving again three hours after rejoining: taken.
        let again = leave(&kim, c, Some(&r), T0 + 11 * DAY_MS + 3 * 60 * 60 * 1000);
        assert_eq!(from_peer(&again).unwrap(), Received::Stored { woke: 0 });
        // Not dated after the one it names.
        let early = leave(&kim, c, Some(&r), T0 + 11 * DAY_MS);
        assert!(from_peer(&early).is_err());

        // A delete of one is refused, and one Bob, a member, sent before
        // his withdrawal counts for nothing.
        let take_back = |by: &SecretKey, target: &SignedObject, at| {
            sign_at(
                by,
                Some(c),
                CommunityBody::Delete(CommunityDelete::own(target.id())),
                at,
            )
        };
        let err = from_peer(&take_back(&kim, &w, T0 + 20 * DAY_MS)).unwrap_err();
        assert!(err.to_string().contains("can't be deleted"), "{err:#}");
        let bob_leaves = leave(&bob, c, None, T0 + 21 * DAY_MS);
        from_peer(&take_back(&bob, &bob_leaves, T0 + 20 * DAY_MS)).unwrap();
        from_peer(&bob_leaves).unwrap();
        assert!(served(&db, &c, &bob_leaves));
        let views = db.community_views().unwrap();
        db.rebuild_community_views().unwrap();
        assert_eq!(db.community_views().unwrap(), views);

        // A link naming one in another community is refused.
        let (elsewhere, d) = {
            let body = CommunityBody::FixtureFounding(FixtureFounding {
                name: "Cooks".into(),
                members: vec![alice.public()],
                rules: String::new(),
                founders: Vec::new(),
                writers: Vec::new(),
                restricted: Vec::new(),
            });
            let obj = sign_at(&alice, None, body, T0);
            let id = CommunityId::of_founding(obj.id());
            (obj, id)
        };
        subscribed(&db, &elsewhere, &d);
        let crossed = rejoin(&kim, d, &w, T0 + 12 * DAY_MS);
        let err = from_peer(&crossed).unwrap_err();
        assert!(err.to_string().contains("another community"), "{err:#}");
    }

    /// ADR 0048 §5.4 at intake. Bob, a member, nominates Kim: once a
    /// subject in 30 days, and Kim, no member, can't nominate. Alice, a
    /// founder, recognizes Kim; Bob, who isn't, can't, and nobody can yet on
    /// a revision's appointment. Kim's acceptance waits for the recognition
    /// it names, and counts only within 14 days and only from her. None of
    /// the three can be deleted, and all are kept for room; a nomination
    /// is an ordinary record.
    #[test]
    fn writer_records_are_checked_against_what_they_name() {
        use osp_proto::writer::{
            ModeratorBasis, Nomination, WriterAcceptance, WriterRecognition, WriterResignation,
        };
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let found = sign_at(
            &alice,
            None,
            CommunityBody::FixtureFounding(FixtureFounding {
                name: "Gardeners".into(),
                members: vec![alice.public(), bob.public()],
                rules: String::new(),
                founders: vec![alice.public()],
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
            T0,
        );
        let c = CommunityId::of_founding(found.id());
        subscribed(&db, &found, &c);
        // Inside founding standing.
        let now = T0 + 5 * DAY_MS;
        db.refresh_standing(&c, now).unwrap();
        let peer = Some(key(9).public());
        let from_peer = |obj: &SignedObject| db.receive_community(obj, peer, now, |o| o.verify());
        let at = |day: i64| T0 + day * DAY_MS;

        let nominate = |by: &SecretKey, who: &SecretKey, day| {
            let body = CommunityBody::Nomination(Nomination {
                subject: who.public(),
            });
            sign_at(by, Some(c), body, at(day))
        };
        let n = nominate(&bob, &kim, 1);
        assert_eq!(from_peer(&n).unwrap(), Received::Stored { woke: 0 });
        let err = from_peer(&nominate(&bob, &kim, 2)).unwrap_err();
        assert!(
            err.to_string().contains("one live nomination per subject"),
            "{err:#}"
        );
        from_peer(&nominate(&bob, &jimmy, 2)).unwrap();
        let err = from_peer(&nominate(&kim, &jimmy, 2)).unwrap_err();
        assert!(err.to_string().contains("isn't a member here"), "{err:#}");

        let recognize = |by: &SecretKey, basis, day| {
            let body = CommunityBody::WriterRecognition(WriterRecognition {
                subject: kim.public(),
                moderator_basis: basis,
                member_basis: IssuerBasis::Founding,
            });
            sign_at(by, Some(c), body, at(day))
        };
        let r = recognize(&alice, ModeratorBasis::Founding, 2);
        let accept = |by: &SecretKey, day| {
            let body = CommunityBody::WriterAcceptance(WriterAcceptance {
                recognition: r.id(),
            });
            sign_at(by, Some(c), body, at(day))
        };
        // Kim's acceptance first: it waits for the recognition.
        let yes = accept(&kim, 3);
        assert_eq!(
            from_peer(&yes).unwrap(),
            Received::Waiting {
                missing: vec![r.id()]
            }
        );
        assert_eq!(from_peer(&r).unwrap(), Received::Stored { woke: 1 });
        assert!(served(&db, &c, &r) && served(&db, &c, &yes));

        let err = from_peer(&recognize(&bob, ModeratorBasis::Founding, 2)).unwrap_err();
        assert!(err.to_string().contains("isn't a founder"), "{err:#}");
        let appointed = ModeratorBasis::Revision {
            revision: found.id(),
        };
        let err = from_peer(&recognize(&alice, appointed, 2)).unwrap_err();
        assert!(err.to_string().contains("7.4"), "{err:#}");
        for (bad, why) in [
            (accept(&jimmy, 3), "by Jimmy"),
            (accept(&kim, 17), "after 14 days"),
        ] {
            let err = from_peer(&bad).unwrap_err();
            assert!(
                err.to_string().contains("recognition's subject"),
                "{why}: {err:#}"
            );
        }
        let resign = sign_at(
            &kim,
            Some(c),
            CommunityBody::WriterResignation(WriterResignation {
                recognition: r.id(),
            }),
            at(4),
        );
        from_peer(&resign).unwrap();

        // Recognitions and their answers can't be taken back; a nomination
        // can.
        let take_back = |by: &SecretKey, target: &SignedObject| {
            sign_at(
                by,
                Some(c),
                CommunityBody::Delete(CommunityDelete::own(target.id())),
                at(5),
            )
        };
        for (by, target) in [(&alice, &r), (&kim, &yes), (&kim, &resign)] {
            let err = from_peer(&take_back(by, target)).unwrap_err();
            assert!(err.to_string().contains("can't be deleted"), "{err:#}");
        }
        from_peer(&take_back(&bob, &n)).unwrap();
        assert!(!served(&db, &c, &n));
        // A delete that comes before its recognition counts for nothing.
        let r2 = recognize(&alice, ModeratorBasis::Founding, 6);
        from_peer(&take_back(&alice, &r2)).unwrap();
        from_peer(&r2).unwrap();
        assert!(served(&db, &c, &r2));
        let views = db.community_views().unwrap();
        db.rebuild_community_views().unwrap();
        assert_eq!(db.community_views().unwrap(), views);

        // Room: the nominations are ordinary; the rest is kept.
        let bytes = db.community_record_bytes(&c).unwrap();
        let nominations: u64 = [&n]
            .iter()
            .chain([&nominate(&bob, &jimmy, 2)].iter())
            .map(|o| serde_json::to_string(o).unwrap().len() as u64)
            .sum();
        assert!(bytes.essential < bytes.all);
        assert!(bytes.all - bytes.essential <= nominations, "{bytes:?}");
    }

    /// A round's batch with nothing waiting to be walked reads none of the
    /// vouchers held, and decides nothing; one with a voucher waiting reads
    /// them and walks it.
    #[test]
    fn a_batch_with_nothing_to_walk_reads_no_voucher() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let x = voucher(&alice, c, &kim, &[], 3);
        receive(&db, &x).unwrap();
        let loads = || LOADS.with(std::cell::Cell::get);
        let before = loads();
        assert_eq!(walk_all(&db, &c).decided, 1);
        assert_eq!(loads(), before + 1);
        assert_eq!(verdict(&db, &x).as_deref(), Some("valid"));
        let step = walk_all(&db, &c);
        assert_eq!((step.decided, step.more), (0, false));
        assert!(step.verdicts.is_empty());
        assert_eq!(loads(), before + 1, "nothing waited: nothing loaded");
        // A second voucher arrives: the next batch loads and walks it.
        let y = voucher(&bob, c, &kim, &[], 3);
        receive(&db, &y).unwrap();
        assert_eq!(walk_all(&db, &c).decided, 1);
        assert_eq!(loads(), before + 2);
        assert_eq!(verdict(&db, &y).as_deref(), Some("valid"));
    }

    /// A chain of 12 generations, each member vouched for by the two
    /// before, walked 2 records a batch: it pauses, resumes after the node
    /// restarts, and ends with every voucher valid, in no more batches than
    /// it needs.
    #[test]
    fn a_long_chain_is_walked_in_batches_across_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let keys: Vec<SecretKey> = (1..=14).map(key).collect();
        let (found, c) = gardeners(&keys[0], &keys[1]);
        // keys[n] is vouched for by keys[n-2] and keys[n-1], on day 3n.
        let mut by_subject: Vec<Vec<SignedObject>> = vec![Vec::new(), Vec::new()];
        for n in 2..keys.len() {
            let day = 3 * n as i64;
            let basis = |i: usize| -> Vec<&SignedObject> { by_subject[i].iter().collect() };
            let x = voucher(&keys[n - 2], c, &keys[n], &basis(n - 2), day);
            let y = voucher(&keys[n - 1], c, &keys[n], &basis(n - 1), day);
            by_subject.push(vec![x, y]);
        }
        let all: Vec<&SignedObject> = by_subject.iter().flatten().collect();
        {
            let db = Db::open(&path).unwrap();
            subscribed(&db, &found, &c);
            // Newest first, the worst order.
            for v in all.iter().rev() {
                receive(&db, v).unwrap();
            }
            let step = db.walk_vouchers(&c, 2, T0).unwrap();
            assert_eq!(step.decided, 2);
            assert!(step.more);
        }
        let db = Db::open(&path).unwrap();
        let mut batches = 1;
        while db.walk_vouchers(&c, 2, T0).unwrap().more {
            batches += 1;
        }
        assert!(batches <= all.len().div_ceil(2) + 1, "{batches} batches");
        for v in &all {
            assert_eq!(verdict(&db, v).as_deref(), Some("valid"));
        }
    }

    /// Part 9's "same view" and "pending grants nothing" (stage 5.6), as
    /// rules of one node, over 60 sets of vouchers made at random among 8
    /// people, 2 of them founding members: honest vouchers and ones the
    /// rules refuse, on proofs that hold, that name the wrong vouchers,
    /// that lie about founding, and two in one period.
    ///
    /// - **Same view.** One node takes a set in the order it was written
    ///   and walks it once. Another takes it in a different order and
    ///   walks a few vouchers at a time, some between arrivals. Both end
    ///   with the same verdict for every voucher, the same records kept,
    ///   and the same standing for everyone. (These sets found the two
    ///   cases the tests `a_period_of_three_keeps_only_the_lowest_in_every_order`
    ///   and `a_voucher_waiting_for_one_displaced_as_it_comes_is_walked_again`
    ///   now hold.)
    /// - **Pending grants nothing.** A third node is given two thirds of
    ///   the set. Every voucher it finds valid rests on founding standing
    ///   or on two vouchers it holds and found valid, from two issuers:
    ///   never on one it hasn't got.
    #[test]
    fn vouchers_in_any_order_and_batches_give_one_view_and_a_missing_one_grants_nothing() {
        use std::collections::{BTreeMap, BTreeSet};

        use crate::db::community::Draw;
        struct Made {
            voucher: SignedObject,
            by: usize,
            to: usize,
            day: i64,
            basis: Vec<usize>,
        }
        let keys: Vec<SecretKey> = (1..=8).map(key).collect();
        let (found, c) = gardeners(&keys[0], &keys[1]);
        let walk_out = |db: &Db, budget: usize| {
            while db.walk_vouchers(&c, budget, NOW).unwrap().more {}
        };
        let mut verdicts: BTreeMap<String, usize> = BTreeMap::new();
        let mut members = 0;
        for seed in 1..=60 {
            let mut draw = Draw(seed);
            let mut made: Vec<Made> = Vec::new();
            for _ in 0..10 + draw.below(30) {
                // Half are a founding member's, so that chains start.
                let by = if draw.one_in(2) {
                    draw.below(2) as usize
                } else {
                    draw.below(8) as usize
                };
                let to = (by + 1 + draw.below(7) as usize) % 8;
                let day = 1 + draw.below(38) as i64;
                let mut basis: BTreeSet<usize> = BTreeSet::new();
                // A founding member mostly signs on founding standing.
                // Anyone else names up to 3 earlier vouchers for them,
                // and now and then one that isn't.
                if by >= 2 || draw.one_in(5) {
                    let theirs: Vec<usize> = (0..made.len())
                        .filter(|&i| made[i].to == by && made[i].day < day)
                        .collect();
                    for _ in 0..1 + draw.below(4) {
                        if !theirs.is_empty() {
                            basis.insert(theirs[draw.below(theirs.len() as u64) as usize]);
                        }
                    }
                    if draw.one_in(6) && !made.is_empty() {
                        basis.insert(draw.below(made.len() as u64) as usize);
                    }
                    // A basis names 2 to 8: one alone can't be signed, so
                    // it gets a second, any voucher, or none at all.
                    while basis.len() == 1 && made.len() >= 2 {
                        basis.insert(draw.below(made.len() as u64) as usize);
                    }
                    if basis.len() == 1 {
                        basis.clear();
                    }
                }
                let basis: Vec<usize> = basis.into_iter().collect();
                let named: Vec<&SignedObject> = basis.iter().map(|&i| &made[i].voucher).collect();
                let voucher = voucher(&keys[by], c, &keys[to], &named, day);
                made.push(Made {
                    voucher,
                    by,
                    to,
                    day,
                    basis,
                });
            }
            let mut shuffled: Vec<usize> = (0..made.len()).collect();
            for i in (1..shuffled.len()).rev() {
                shuffled.swap(i, draw.below(i as u64 + 1) as usize);
            }

            // As written, walked once.
            let (_dir_a, a) = open();
            subscribed(&a, &found, &c);
            for m in &made {
                // One refused as it comes (its period admits a lower ID)
                // is refused in any order: the verdicts below say so.
                let _ = receive(&a, &m.voucher);
            }
            walk_out(&a, standing::WALK_BATCH);

            // In another order, a few at a time, some between arrivals.
            let (_dir_b, b) = open();
            subscribed(&b, &found, &c);
            for &i in &shuffled {
                let _ = receive(&b, &made[i].voucher);
                if draw.one_in(3) {
                    b.walk_vouchers(&c, 1 + draw.below(4) as usize, NOW)
                        .unwrap();
                }
            }
            walk_out(&b, 1 + draw.below(4) as usize);

            for (i, m) in made.iter().enumerate() {
                let verdict_a = verdict(&a, &m.voucher);
                assert_eq!(
                    verdict_a,
                    verdict(&b, &m.voucher),
                    "seed {seed}, voucher {i}"
                );
                assert_eq!(
                    a.community_has(&m.voucher.id()).unwrap(),
                    b.community_has(&m.voucher.id()).unwrap(),
                    "seed {seed}, voucher {i} kept"
                );
                assert!(
                    !matches!(verdict_a.as_deref(), Some("todo" | "waiting")),
                    "seed {seed}, voucher {i}: {verdict_a:?} with every voucher here"
                );
                *verdicts
                    .entry(verdict_a.unwrap_or_else(|| "none".into()))
                    .or_default() += 1;
            }
            a.rebuild_standing(&c, NOW).unwrap();
            b.rebuild_standing(&c, NOW).unwrap();
            let standing_a = a.standing_snapshot(&c).unwrap();
            assert_eq!(standing_a, b.standing_snapshot(&c).unwrap(), "seed {seed}");
            members += standing_a
                .values()
                .filter(|row| row.starts_with("reader"))
                .count();

            // Two thirds of them: nothing valid on a voucher not held.
            let (_dir_c, partial) = open();
            subscribed(&partial, &found, &c);
            let given: BTreeSet<usize> = shuffled
                .iter()
                .copied()
                .filter(|_| !draw.one_in(3))
                .collect();
            for &i in &shuffled {
                if given.contains(&i) {
                    let _ = receive(&partial, &made[i].voucher);
                }
            }
            walk_out(&partial, standing::WALK_BATCH);
            for &i in &given {
                let m = &made[i];
                if verdict(&partial, &m.voucher).as_deref() != Some("valid") {
                    continue;
                }
                if m.basis.is_empty() {
                    assert!(
                        m.by < 2,
                        "seed {seed}, voucher {i}: valid on no founding standing"
                    );
                    continue;
                }
                let issuers: BTreeSet<usize> = m
                    .basis
                    .iter()
                    .filter(|b| {
                        given.contains(b)
                            && verdict(&partial, &made[**b].voucher).as_deref() == Some("valid")
                    })
                    .map(|&b| made[b].by)
                    .collect();
                assert!(
                    issuers.len() >= 2,
                    "seed {seed}, voucher {i}: valid on {} held and valid issuers' vouchers",
                    issuers.len()
                );
            }
        }
        // The sets held every kind of outcome, and made members.
        for kind in ["valid", "refused", "displaced"] {
            assert!(
                verdicts.get(kind).copied().unwrap_or(0) > 20,
                "{verdicts:?}"
            );
        }
        assert!(members > 100, "{members} members over the 60 sets");
        println!("{verdicts:?}, {members} members");
    }

    /// Part 7's circle (stage 5.6), as a history fed to one node: six
    /// people who aren't members vouch for each other every 10 days for
    /// 120 days, two vouchers each a time, each naming the vouchers its
    /// signer was given the time before, and the first ones claiming
    /// founding standing nobody gave them. Beside them the two founding
    /// members vouch for each other. On every one of the 120 days, after
    /// the day's walks, none of the six is more than a visitor and none of
    /// their vouchers is valid: a circle reaches no founding member
    /// however long it goes on.
    #[test]
    fn a_circle_vouching_for_itself_for_120_days_makes_no_member_on_any_day() {
        use osp_proto::standing::Level;
        let (_dir, db) = open();
        let (alice, bob) = (key(1), key(2));
        let circle: Vec<SecretKey> = (10..16).map(key).collect();
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let take = |v: &SignedObject, now: i64| db.receive_community(v, None, now, |o| o.verify());
        let mut given: Vec<Vec<SignedObject>> = vec![Vec::new(); circle.len()];
        let (mut signed, mut honest_valid) = (0, 0);
        for day in 1..=120i64 {
            let now = T0 + day * DAY_MS + DAY_MS / 2;
            if day % 10 == 1 {
                for (by, to) in [(&alice, &bob), (&bob, &alice)] {
                    let _ = take(&voucher(by, c, to, &[], day), now);
                }
                let mut next = vec![Vec::new(); circle.len()];
                for (i, by) in circle.iter().enumerate() {
                    for step in [1, 2] {
                        let to = (i + step) % circle.len();
                        let basis: Vec<&SignedObject> = given[i].iter().collect();
                        let v = voucher(by, c, &circle[to], &basis, day);
                        // Refused as it comes or once walked: either way
                        // it's never valid, which is what's checked.
                        let _ = take(&v, now);
                        next[to].push(v);
                        signed += 1;
                    }
                }
                given = next;
            }
            while db
                .walk_vouchers(&c, standing::WALK_BATCH, now)
                .unwrap()
                .more
            {}
            db.refresh_standing(&c, now).unwrap();
            for (i, member) in circle.iter().enumerate() {
                let standing = db.community_standing(&c, &member.public()).unwrap();
                assert!(
                    matches!(standing.level, Level::Visitor | Level::Subscriber),
                    "day {day}: circle member {i} is {standing:?}"
                );
            }
            let conn = db.conn();
            let valid = |theirs: bool| -> i64 {
                let keys: Vec<String> = circle.iter().map(|k| k.public().to_string()).collect();
                conn.prepare("SELECT issuer FROM community_walk WHERE verdict = 'valid'")
                    .unwrap()
                    .query_map([], |r| r.get::<_, String>(0))
                    .unwrap()
                    .filter(|issuer| keys.contains(issuer.as_ref().unwrap()) == theirs)
                    .count() as i64
            };
            assert_eq!(
                valid(true),
                0,
                "day {day}: a circle member's voucher is valid"
            );
            honest_valid += valid(false);
        }
        // 12 times, 12 vouchers; and the walk does find vouchers valid:
        // the founding members' own, while their founding standing lasts.
        assert_eq!(signed, 144);
        assert!(honest_valid > 0);
    }

    /// The same vouchers, delivered in two orders, walked between
    /// deliveries or not: the same verdicts.
    #[test]
    fn verdicts_dont_depend_on_the_order_vouchers_come_in() {
        let (alice, bob, kim, jimmy, mallory) = (key(1), key(2), key(3), key(4), key(5));
        let (found, c) = gardeners(&alice, &bob);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 10);
        let m = voucher(&mallory, c, &jimmy, &[], 11);
        let j1 = voucher(&jimmy, c, &mallory, &[&k, &m], 15);
        let j2 = voucher(&alice, c, &jimmy, &[], 12);
        let j3 = voucher(&jimmy, c, &bob, &[&k, &j2], 16);
        let all = [&a, &b, &k, &m, &j1, &j2, &j3];
        let mut ends = Vec::new();
        for (order, walk_between) in [
            (vec![0, 1, 2, 3, 4, 5, 6], false),
            (vec![6, 5, 4, 3, 2, 1, 0], true),
            (vec![4, 0, 6, 2, 5, 1, 3], true),
        ] {
            let (_dir, db) = open();
            subscribed(&db, &found, &c);
            for i in order {
                receive(&db, all[i]).unwrap();
                if walk_between {
                    walk_all(&db, &c);
                }
            }
            walk_all(&db, &c);
            ends.push(all.map(|v| verdict(&db, v)));
        }
        assert_eq!(ends[0], ends[1]);
        assert_eq!(ends[0], ends[2]);
        let got: Vec<_> = ends[0].iter().map(|v| v.as_deref().unwrap()).collect();
        assert_eq!(
            got,
            [
                "valid", "valid", "valid", "refused", "refused", "valid", "valid"
            ]
        );
    }

    /// Mallory's voucher for Nick is refused, and so is Nick's for Kim on
    /// it. Kim's voucher for Jimmy names Alice's, Bob's and Nick's: valid
    /// on the first two, so Nick's refused row stays while Kim's voucher is
    /// held. Mallory's row, named by nothing held, goes once it's 60 days
    /// old, and a copy of it after that is taken in afresh (the stated
    /// limit).
    #[test]
    fn a_refused_row_goes_at_60_days_unless_a_held_voucher_names_it() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy, mallory, nick) =
            (key(1), key(2), key(3), key(4), key(5), key(6));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let m = voucher(&mallory, c, &nick, &[], 3);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let n = voucher(&nick, c, &kim, &[], 4);
        let k = voucher(&kim, c, &jimmy, &[&a, &b, &n], 10);
        for v in [&m, &a, &b, &n, &k] {
            receive(&db, v).unwrap();
        }
        let step = walk_all(&db, &c);
        assert_eq!((step.valid, step.refused), (3, 2));
        assert_eq!(verdict(&db, &k).as_deref(), Some("valid"));

        // Day 62: Mallory's and Nick's are under 60 days old.
        db.walk_vouchers(&c, standing::WALK_BATCH, T0 + 62 * DAY_MS)
            .unwrap();
        assert_eq!(verdict(&db, &m).as_deref(), Some("refused"));
        // Day 65: both are over; only Nick's is named by a held voucher.
        db.walk_vouchers(&c, standing::WALK_BATCH, T0 + 65 * DAY_MS)
            .unwrap();
        assert_eq!(verdict(&db, &m), None);
        assert_eq!(verdict(&db, &n).as_deref(), Some("refused"));
        assert_eq!(receive(&db, &n).unwrap(), Received::Had);
        assert_eq!(receive(&db, &m).unwrap(), Received::Stored { woke: 0 });
        assert_eq!(verdict(&db, &m).as_deref(), Some("todo"));
    }

    fn receive_at(db: &Db, obj: &SignedObject, now: i64) -> Result<Received> {
        db.receive_community(obj, None, now, |o| o.verify())
    }

    fn held(db: &Db, v: &SignedObject) -> bool {
        db.community_has(&v.id()).unwrap()
    }

    /// Kim's voucher for Jimmy names Alice's and Bob's for her. Past their
    /// 60 days they're kept while Kim's is; Alice's for Jo, named by
    /// nothing, goes at its 60 days and isn't taken in again. Once Kim's
    /// goes, those it named go with it.
    #[test]
    fn an_expired_voucher_is_kept_while_a_held_one_names_it() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy, jo) = (key(1), key(2), key(3), key(4), key(7));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let x = voucher(&alice, c, &jo, &[], 5);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 10);
        for v in [&a, &b, &x, &k] {
            receive(&db, v).unwrap();
        }
        let before = db.community_record_bytes(&c).unwrap();
        assert!(before.essential < before.all, "{before:?}");
        walk_all(&db, &c);
        // Valid now, every one is essential.
        let after = db.community_record_bytes(&c).unwrap();
        assert_eq!(after.essential, after.all);

        // Day 64: Alice's and Bob's for Kim are past 60 days, but named.
        db.walk_vouchers(&c, WALK, T0 + 64 * DAY_MS).unwrap();
        assert!([&a, &b, &x, &k].iter().all(|v| held(&db, v)));
        // Kept only as Kim's basis, as osp-sim's reports read it.
        let basis = |now: i64| {
            let mut ids = db.vouchers_kept_as_basis(&c, now).unwrap();
            ids.sort();
            ids
        };
        let mut named = vec![a.id(), b.id()];
        named.sort();
        assert_eq!(basis(T0 + 64 * DAY_MS), named);
        // Day 66: Alice's for Jo goes, and isn't wanted again.
        db.walk_vouchers(&c, WALK, T0 + 66 * DAY_MS).unwrap();
        assert!(!held(&db, &x));
        assert!([&a, &b, &k].iter().all(|v| held(&db, v)));
        assert_eq!(basis(T0 + 66 * DAY_MS), named);
        assert_eq!(
            receive_at(&db, &x, T0 + 66 * DAY_MS).unwrap(),
            Received::Unneeded
        );
        // Day 70: Kim's goes, and those it named with it.
        db.walk_vouchers(&c, WALK, T0 + 70 * DAY_MS).unwrap();
        assert!([&a, &b, &k].iter().all(|v| !held(&db, v)));
        assert!(basis(T0 + 70 * DAY_MS).is_empty());
        let left = db.community_record_bytes(&c).unwrap();
        assert_eq!(left.all, left.essential, "only the founding record is left");
    }

    /// A newcomer at day 70 gets from a carrier only what it still serves:
    /// Jimmy's current voucher for Sam, the ones it names, and the founding
    /// members' for Kim those name, which are past their 60 days. It takes
    /// them all in, whatever order they come in, and walks Jimmy's voucher
    /// to valid. Alice's for Jo, which nothing named, went from the carrier
    /// and isn't needed.
    #[test]
    fn a_newcomer_verifies_a_current_voucher_after_everything_else_has_gone() {
        let (alice, bob, kim, jimmy, sam, jo) = (key(1), key(2), key(3), key(4), key(8), key(7));
        let (found, c) = gardeners(&alice, &bob);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let x = voucher(&alice, c, &jo, &[], 5);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 25);
        let j = voucher(&alice, c, &jimmy, &[], 26);
        let s = voucher(&jimmy, c, &sam, &[&k, &j], 50);
        let day70 = T0 + 70 * DAY_MS;

        let (_carrier_dir, carrier) = open();
        subscribed(&carrier, &found, &c);
        for v in [&a, &b, &x, &k, &j, &s] {
            receive_at(&carrier, v, T0 + 55 * DAY_MS).unwrap();
        }
        carrier.walk_vouchers(&c, WALK, T0 + 55 * DAY_MS).unwrap();
        carrier.walk_vouchers(&c, WALK, day70).unwrap();
        let served: Vec<SignedObject> = carrier
            .community_ids(&c, Scope::Membership, 0, 100)
            .unwrap()
            .into_iter()
            .filter_map(|h| carrier.community_servable(&c, &h.id).unwrap())
            .collect();
        let mut ids: Vec<ObjectId> = served.iter().map(|o| o.id()).collect();
        ids.sort();
        let mut want = vec![a.id(), b.id(), k.id(), j.id(), s.id()];
        want.sort();
        assert_eq!(ids, want);

        let (_dir, newcomer) = open();
        subscribed(&newcomer, &found, &c);
        // The current one first, its deepest basis last.
        for v in [&s, &k, &j, &b, &a] {
            let got = receive_at(&newcomer, v, day70).unwrap();
            assert_eq!(got, Received::Stored { woke: 0 }, "{}", v.id());
        }
        assert_eq!(
            receive_at(&newcomer, &x, day70).unwrap(),
            Received::Unneeded
        );
        newcomer.walk_vouchers(&c, WALK, day70).unwrap();
        assert_eq!(verdict(&newcomer, &s).as_deref(), Some("valid"));
    }

    /// Fresh keys are free, so refused vouchers are too: past the newest
    /// 10,000 refused and displaced rows a community, the oldest go at the
    /// next walk, and one a held voucher names stays whatever its age.
    #[test]
    fn refused_rows_are_kept_to_the_newest_10000() {
        let (_dir, db) = open();
        let (alice, bob) = (key(1), key(2));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let row_id = |n: i64| {
            let mut b = [0u8; 32];
            b[..8].copy_from_slice(&n.to_be_bytes());
            ObjectId::from_bytes(b).to_string()
        };
        let extra = 5;
        {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            for n in 0..MAX_SETTLED + extra {
                let verdict = if n % 2 == 0 { "refused" } else { "displaced" };
                tx.execute(
                    "INSERT INTO community_walk
                     (id, community, issuer, subject, period, published_ms, basis, verdict, reason)
                     VALUES (?1, ?2, ?3, ?4, 0, ?5, '{\"basis\":\"founding\"}', ?6, 'test')",
                    params![
                        row_id(n),
                        c.to_string(),
                        alice.public().to_string(),
                        bob.public().to_string(),
                        T0 + n,
                        verdict
                    ],
                )
                .unwrap();
            }
            // The oldest is named by a held record.
            tx.execute(
                "INSERT INTO community_deps (record, needs) VALUES (?1, ?2)",
                params![row_id(-1), row_id(0)],
            )
            .unwrap();
            tx.commit().unwrap();
        }
        walk_all(&db, &c);
        let kept: Vec<i64> = db
            .conn()
            .prepare("SELECT published_ms - ?1 FROM community_walk ORDER BY published_ms")
            .unwrap()
            .query_map(params![T0], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(kept.len() as i64, MAX_SETTLED + 1);
        assert_eq!(kept[0], 0, "named by a held record: kept");
        assert_eq!(kept[1], extra, "the oldest others went");
        assert_eq!(*kept.last().unwrap(), MAX_SETTLED + extra - 1);
    }

    /// The clause serving used before 5.6's size trial: it read the whole
    /// walk table for every record served.
    const SCANNING_WALK: &str = "r.id IN (SELECT id FROM community_walk WHERE verdict = 'valid')";
    const LOOKED_UP_WALK: &str =
        "EXISTS (SELECT 1 FROM community_walk w WHERE w.id = r.id AND w.verdict = 'valid')";

    fn spaced(sql: &str) -> String {
        sql.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// `sql` as it was served before the trial.
    fn scanning(sql: &str) -> String {
        let now = spaced(sql);
        assert!(now.contains(LOOKED_UP_WALK), "the clause moved: {now}");
        now.replace(LOOKED_UP_WALK, SCANNING_WALK)
    }

    /// `n` vouchers' rows as a node holding many has them, with their
    /// walks, from `from` on: most valid, the rest of every other verdict,
    /// some never walked and some no longer live. Each verdict in turn.
    fn many_vouchers(db: &Db, c: &CommunityId, from: i64, n: i64) {
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        for k in from..from + n {
            let id = many_id(k);
            let seq = 1_000_000 + k;
            let actor = key(1).public().to_string();
            tx.execute(
                "INSERT INTO community_records
                 (id, seq, community, kind, scope, actor, target, published_ms, received_ms, signed)
                 VALUES (?1, ?2, ?3, 'membership_voucher', 'membership', ?4, NULL, ?5, ?5, '{}')",
                params![id, seq, c.to_string(), actor, T0 + k],
            )
            .unwrap();
            if k % 11 != 10 {
                tx.execute(
                    "INSERT INTO community_live (id, community, kind, scope, actor, published_ms, seq)
                     VALUES (?1, ?2, 'membership_voucher', 'membership', ?3, ?4, ?5)",
                    params![id, c.to_string(), actor, T0 + k, seq],
                )
                .unwrap();
            }
            let verdict = match k % 8 {
                0..=3 => "valid",
                4 => "waiting",
                5 => "todo",
                6 => "refused",
                _ => "displaced",
            };
            if k % 7 != 6 {
                tx.execute(
                    "INSERT INTO community_walk
                     (id, community, issuer, subject, period, published_ms, basis, verdict, reason)
                     VALUES (?1, ?2, ?3, ?3, 0, ?4, '{\"basis\":\"founding\"}', ?5, NULL)",
                    params![id, c.to_string(), actor, T0 + k, verdict],
                )
                .unwrap();
            }
        }
        tx.commit().unwrap();
    }

    fn many_id(k: i64) -> String {
        let mut b = [0u8; 32];
        b[0] = 0xee;
        b[8..16].copy_from_slice(&k.to_be_bytes());
        ObjectId::from_bytes(b).to_string()
    }

    /// Whether `sql` (`servable_one_sql`'s form) serves `id` in `c`, and the
    /// steps SQLite's machine took to answer: its work, the same on any
    /// machine.
    fn one(db: &Db, sql: &str, c: &CommunityId, id: &str) -> (bool, i32) {
        let conn = db.conn();
        let mut stmt = conn.prepare(sql).unwrap();
        let found = stmt
            .query_row(params![id, c.to_string()], |_| Ok(()))
            .optional()
            .unwrap()
            .is_some();
        (found, stmt.get_status(rusqlite::StatementStatus::VmStep))
    }

    /// The membership scope listed by `sql` (`servable_ids_sql(false)`'s
    /// form) from the start.
    fn listed(db: &Db, sql: &str, c: &CommunityId) -> Vec<String> {
        db.conn()
            .prepare(sql)
            .unwrap()
            .query_map(params![c.to_string(), "membership", 0, i64::MAX], |r| {
                r.get(1)
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// Every record of `c` that `servable` (`SERVABLE`'s form) lets a node
    /// serve, in one statement: the old clause read the walk table once
    /// for it, not once a record.
    fn all_served(db: &Db, servable: &str, c: &CommunityId) -> Vec<String> {
        db.conn()
            .prepare(&format!(
                "SELECT r.id FROM community_records r
                 WHERE r.community = ?1 AND {servable} ORDER BY r.id"
            ))
            .unwrap()
            .query_map(params![c.to_string()], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// The details of SQLite's plan for `sql`, its parameters unset.
    fn plan(db: &Db, sql: &str) -> Vec<String> {
        let conn = db.conn();
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let unset = vec![rusqlite::types::Value::Null; stmt.parameter_count()];
        stmt.query_map(rusqlite::params_from_iter(unset), |r| r.get(3))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// 5.6's size trial: a keeper holding 30,528 vouchers took seconds to
    /// serve a `get` of 100, as each record served read the whole walk
    /// table, and a newcomer could take none of them. Serving one now costs
    /// the same at 200 vouchers held as at 20,000, and the records served
    /// and listed are exactly those the old clause served, of every verdict
    /// and kind: which vouchers count, and who may have them, don't change.
    #[test]
    fn serving_a_voucher_costs_the_same_however_many_are_held() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        // Through the checking path: Alice's and Bob's vouchers for Kim,
        // valid; Kim's for Jimmy, waiting on one of Bob's that never comes.
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let unseen = voucher(&bob, c, &kim, &[], 5);
        let waits = voucher(&kim, c, &jimmy, &[&a, &unseen], 10);
        for v in [&a, &b, &waits] {
            receive(&db, v).unwrap();
        }
        walk_all(&db, &c);
        assert_eq!(verdict(&db, &a).as_deref(), Some("valid"));
        assert_eq!(verdict(&db, &waits).as_deref(), Some("waiting"));

        let now_one = servable_one_sql();
        let now_ids = servable_ids_sql(false);
        // A valid live voucher, a waiting one, one never walked, one no
        // longer live: served, and not, at any size.
        let probes = [many_id(0), many_id(4), many_id(6), many_id(10)];
        let cost = |db: &Db, sql: &str| -> Vec<(bool, i32)> {
            probes.iter().map(|id| one(db, sql, &c, id)).collect()
        };
        let answers = |v: &[(bool, i32)]| v.iter().map(|(f, _)| *f).collect::<Vec<_>>();

        many_vouchers(&db, &c, 0, 200);
        assert!(served(&db, &c, &a) && served(&db, &c, &b));
        assert!(!served(&db, &c, &waits));
        let small = cost(&db, &now_one);
        many_vouchers(&db, &c, 200, 19_800);
        let large = cost(&db, &now_one);
        assert_eq!(answers(&large), [true, false, false, false]);
        assert_eq!(answers(&small), answers(&large));
        for (i, (s, l)) in small.iter().zip(&large).enumerate() {
            // A lookup by key: a deeper tree adds a step or two at most.
            assert!(
                l.1 <= s.1 + 16,
                "probe {i}: {} steps at 200 vouchers, {} at 20,000",
                s.1,
                l.1
            );
        }
        // No query a node serves from reads the walk table through.
        for sql in [&now_one, &now_ids, &servable_ids_sql(true)] {
            let plan = plan(&db, sql);
            assert!(
                plan.iter().any(|d| d.starts_with("SEARCH w ")),
                "the walk isn't looked up by key: {plan:?}"
            );
            assert!(
                !plan.iter().any(|d| {
                    let words: Vec<&str> = d.split_whitespace().take(2).collect();
                    words == ["SCAN", "w"] || words == ["SCAN", "community_walk"]
                }),
                "{plan:?}"
            );
        }

        // Beside the clause used before the trial, at 20,000: the same
        // records served and listed, while its work had grown with the
        // table, as the trial found, which the check above catches.
        let valid_live = (0..20_000)
            .filter(|k| k % 8 <= 3 && k % 7 != 6 && k % 11 != 10)
            .count();
        let now = all_served(&db, SERVABLE, &c);
        // With the founding record and Alice's and Bob's vouchers.
        assert_eq!(now.len(), valid_live + 3);
        assert_eq!(now, all_served(&db, &scanning(SERVABLE), &c));
        assert_eq!(
            listed(&db, &now_ids, &c),
            listed(&db, &scanning(&now_ids), &c)
        );
        let was = cost(&db, &scanning(&now_one));
        assert_eq!(answers(&was), answers(&large));
        assert!(
            was[0].1 > 50 * large[0].1,
            "the old clause took {} steps at 20,000, now {}",
            was[0].1,
            large[0].1
        );
    }

    /// At a full budget, the oldest expired vouchers go first, chain links
    /// included, only as many as are needed, and none if they wouldn't be
    /// enough. The node then takes in no voucher dated at or before the
    /// newest it removed, and a valid one isn't removed.
    #[test]
    fn at_a_full_budget_the_oldest_links_go_first() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy, jo) = (key(1), key(2), key(3), key(4), key(7));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let x = voucher(&alice, c, &jo, &[], 5);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 25);
        for v in [&a, &b, &x, &k] {
            receive(&db, v).unwrap();
        }
        walk_all(&db, &c);
        let now = T0 + 50 * DAY_MS;
        let size = |v: &SignedObject| serde_json::to_string(v).unwrap().len() as u64;
        // Kim's is valid at day 50: the expired three aren't enough for more.
        let expired = size(&a) + size(&b) + size(&x);
        assert_eq!(db.trim_voucher_chain(&c, expired + 1, now).unwrap(), None);
        assert!([&a, &b, &x, &k].iter().all(|v| held(&db, v)));
        // Enough for one: Alice's for Kim, the oldest, though Kim's names it.
        let gone = db.trim_voucher_chain(&c, 1, now).unwrap();
        let removed = Given {
            removed: size(&a),
            handed_over: 0,
        };
        assert_eq!(gone, Some(removed));
        assert!(!held(&db, &a));
        assert!([&b, &x, &k].iter().all(|v| held(&db, v)));
        let sub = db.subscription(&c).unwrap().unwrap();
        assert_eq!(sub.history_from_ms, Some(T0 + 3 * DAY_MS));
        // Kim's was decided, and stays valid on this node.
        assert_eq!(verdict(&db, &k).as_deref(), Some("valid"));
        // It isn't taken in again, nor anything as old.
        assert_eq!(receive_at(&db, &a, now).unwrap(), Received::Unneeded);
        // Pausing for room takes the whole chain in again later.
        db.pause_for_room(&c, true, 1, T0).unwrap();
        let sub = db.subscription(&c).unwrap().unwrap();
        assert_eq!(sub.history_from_ms, None);
    }

    /// A note by Alice, standing in for a record of stage 6, which no build
    /// has yet.
    fn note(alice: &SecretKey, c: CommunityId, text: &str, day: i64) -> SignedObject {
        let body = CommunityBody::FixtureNote(osp_proto::community::FixtureNote {
            content: text.into(),
            media: Vec::new(),
        });
        sign_at(alice, Some(c), body, T0 + day * DAY_MS)
    }

    /// `record` is kept with `needs`, as a reply will be with a voucher it
    /// names: the row its kind would write when it's stored.
    fn keep_with(db: &Db, record: &SignedObject, needs: &SignedObject) {
        db.conn()
            .execute(
                "INSERT INTO community_kept_with (record, needs) VALUES (?1, ?2)",
                params![record.id().to_string(), needs.id().to_string()],
            )
            .unwrap();
    }

    fn handed_over(db: &Db, v: &SignedObject) -> bool {
        db.conn()
            .query_row(
                "SELECT handed_over FROM community_walk WHERE id = ?1",
                params![v.id().to_string()],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn size(record: &SignedObject) -> u64 {
        serde_json::to_string(record).unwrap().len() as u64
    }

    /// ADR 0049, 6.0a: the trimming of expired vouchers passes over one a
    /// held record is kept with. A reply names the voucher Alice gave Kim
    /// (a note stands in for the reply). At day 50 both of Kim's vouchers
    /// have expired and room is wanted from the essential records. Alice's,
    /// the oldest, is handed over: it stays for the reply, valid as the
    /// walk found it, and isn't essential, which gives the essential
    /// records the room its removal would have. The node is a partial
    /// history carrier from its date all the same. It isn't trimmed a
    /// second time: Bob's goes next. When room is wanted from the ordinary
    /// records the reply goes first, though the voucher is older, and then
    /// the voucher.
    #[test]
    fn the_trimming_passes_over_a_voucher_a_held_record_is_kept_with() {
        let (_dir, db) = open();
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let reply = note(&alice, c, "A reply", 20);
        for r in [&a, &b, &reply] {
            receive(&db, r).unwrap();
        }
        keep_with(&db, &reply, &a);
        walk_all(&db, &c);
        let before = db.community_record_bytes(&c).unwrap();
        // Founding and both vouchers are essential, and the reply isn't:
        // being kept with a voucher makes neither of them essential.
        assert_eq!(before.all - before.essential, size(&reply));

        let now = T0 + 50 * DAY_MS;
        let trimmed = db.trim_voucher_chain(&c, 1, now).unwrap();
        let handed = Given {
            removed: 0,
            handed_over: size(&a),
        };
        assert_eq!(trimmed, Some(handed));
        assert!(held(&db, &a) && held(&db, &b));
        assert!(handed_over(&db, &a) && !handed_over(&db, &b));
        assert_eq!(verdict(&db, &a).as_deref(), Some("valid"));
        let after = db.community_record_bytes(&c).unwrap();
        assert_eq!(after.all, before.all);
        assert_eq!(after.essential, before.essential - size(&a));
        let sub = db.subscription(&c).unwrap().unwrap();
        assert_eq!(sub.history_from_ms, Some(T0 + 3 * DAY_MS));

        // Standing has only Bob's left to trim.
        assert_eq!(db.trim_voucher_chain(&c, size(&b) + 1, now).unwrap(), None);
        let trimmed = db.trim_voucher_chain(&c, 1, now).unwrap();
        let removed = Given {
            removed: size(&b),
            handed_over: 0,
        };
        assert_eq!(trimmed, Some(removed));
        assert!(held(&db, &a) && !held(&db, &b));

        // One ordinary record at a time: the reply, then what it named.
        assert_eq!(
            db.remove_ordinary_records(&c, 1, None).unwrap(),
            size(&reply)
        );
        assert!(held(&db, &a) && !held(&db, &reply));
        assert_eq!(db.remove_ordinary_records(&c, 1, None).unwrap(), size(&a));
        assert!(!held(&db, &a));
        let left = db.community_record_bytes(&c).unwrap();
        assert_eq!(left.all, left.essential, "only the founding record is left");
    }

    /// ADR 0049, 6.0a: the same at a voucher's 60 days. Alice's voucher for
    /// Jo and hers for Kim are named by no other voucher. A reply names the
    /// one for Jo (a note stands in). At day 66 the one for Kim goes, as
    /// ever. The one for Jo is handed over: held, valid as the walk found
    /// it, not essential. Sweeps leave it while the reply is held. Once the
    /// reply has gone for room, the next sweep takes it.
    #[test]
    fn a_voucher_past_its_60_days_stays_for_the_record_kept_with_it_and_goes_after_it() {
        let (_dir, db) = open();
        let (alice, bob, kim, jo) = (key(1), key(2), key(3), key(7));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let x = voucher(&alice, c, &jo, &[], 5);
        let y = voucher(&alice, c, &kim, &[], 5);
        let reply = note(&alice, c, "A reply", 20);
        for r in [&x, &y, &reply] {
            receive(&db, r).unwrap();
        }
        keep_with(&db, &reply, &x);
        walk_all(&db, &c);
        let before = db.community_record_bytes(&c).unwrap();
        assert_eq!(before.all - before.essential, size(&reply));

        // Day 64: both inside their 60 days.
        db.walk_vouchers(&c, WALK, T0 + 64 * DAY_MS).unwrap();
        assert!(held(&db, &x) && held(&db, &y) && !handed_over(&db, &x));
        assert_eq!(db.community_record_bytes(&c).unwrap(), before);

        // Day 66: both past them.
        db.walk_vouchers(&c, WALK, T0 + 66 * DAY_MS).unwrap();
        assert!(held(&db, &x) && !held(&db, &y));
        assert!(handed_over(&db, &x));
        assert_eq!(verdict(&db, &x).as_deref(), Some("valid"));
        let after = db.community_record_bytes(&c).unwrap();
        assert_eq!(after.all, before.all - size(&y));
        assert_eq!(after.essential, before.essential - size(&x) - size(&y));

        // It stays while the reply does, and can't go for room before it.
        db.walk_vouchers(&c, WALK, T0 + 67 * DAY_MS).unwrap();
        assert!(held(&db, &x));
        assert_eq!(
            db.remove_ordinary_records(&c, 1, None).unwrap(),
            size(&reply)
        );
        assert!(held(&db, &x) && !held(&db, &reply));

        // Nothing is kept with it now: the next sweep takes it.
        db.walk_vouchers(&c, WALK, T0 + 67 * DAY_MS).unwrap();
        assert!(!held(&db, &x));
        let left = db.community_record_bytes(&c).unwrap();
        assert_eq!(left.all, left.essential, "only the founding record is left");
    }

    /// ADR 0049, 6.0a: stage 6 doesn't keep the chain behind a voucher.
    /// Kim's voucher for Jimmy names Alice's and Bob's for her, and a
    /// reply of Jimmy's names Kim's (a note stands in for the reply).
    /// Past its 60 days Kim's is handed over and stays for the reply.
    /// Alice's and Bob's go as they would have had Kim's gone: standing
    /// has let Kim's go, and what it named was kept only for it. The
    /// essential records are then those of a node with no reply at all.
    #[test]
    fn a_voucher_handed_over_keeps_nothing_behind_it() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 10);
        let reply = note(&alice, c, "A reply", 20);
        for r in [&a, &b, &k, &reply] {
            receive(&db, r).unwrap();
        }
        keep_with(&db, &reply, &k);
        walk_all(&db, &c);
        assert_eq!(verdict(&db, &k).as_deref(), Some("valid"));
        let founding =
            db.community_record_bytes(&c).unwrap().essential - size(&a) - size(&b) - size(&k);

        // Day 71: Kim's is past its 60 days, and so are those it names.
        db.walk_vouchers(&c, WALK, T0 + 71 * DAY_MS).unwrap();
        db.walk_vouchers(&c, WALK, T0 + 71 * DAY_MS).unwrap();
        assert!(held(&db, &k) && handed_over(&db, &k));
        assert_eq!(verdict(&db, &k).as_deref(), Some("valid"));
        assert!(
            !held(&db, &a) && !held(&db, &b),
            "the vouchers behind a handed-over voucher stayed"
        );
        let after = db.community_record_bytes(&c).unwrap();
        assert_eq!(after.essential, founding, "only the founding record");
        assert_eq!(after.all, founding + size(&k) + size(&reply));
    }

    /// ADR 0049, 6.0d: the budget asks, and each part of a community's
    /// records answers by its own rules. Gardeners holds Alice's and Bob's
    /// vouchers for Kim, both expired at day 50, and two notes of Alice's.
    ///
    /// Asked what it would give, standing names its oldest vouchers up to
    /// what's wanted, and all it has when that's short. The ordinary
    /// records name all they hold. Asking removes nothing.
    ///
    /// Asked for more than it has, with only the whole of it any use, a
    /// part gives nothing, as when the community would be paused anyway.
    /// Asked for what it can, it gives that: standing its oldest voucher
    /// first, the ordinary records their oldest. Hers are kept when the
    /// room is for a record of the owner's own.
    #[test]
    fn standing_and_the_ordinary_records_answer_before_anything_goes() {
        use crate::db::community_budget::OrdinaryRecords;

        let (_dir, db) = open();
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let first = note(&alice, c, "First", 20);
        let second = note(&alice, c, "Second", 21);
        for r in [&a, &b, &first, &second] {
            receive(&db, r).unwrap();
        }
        walk_all(&db, &c);
        let now = T0 + 50 * DAY_MS;
        let standing = ExpiredVouchers { now };
        let others = OrdinaryRecords {
            owner: None,
            keep_owner: false,
        };
        let alices_own = alice.public().to_string();
        let for_alices_own = OrdinaryRecords {
            owner: Some(alices_own.as_str()),
            keep_owner: true,
        };
        let would = |part: &dyn GivesRoom, need: u64| {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            part.would_give(&tx, &c.to_string(), need).unwrap()
        };
        let vouchers = size(&a) + size(&b);
        let notes = size(&first) + size(&second);

        assert_eq!(would(&standing, 1), size(&a));
        assert_eq!(would(&standing, size(&a) + 1), vouchers);
        assert_eq!(would(&standing, vouchers + 1), vouchers);
        assert_eq!(would(&others, 1), notes);
        assert_eq!(would(&for_alices_own, 1), 0);
        // Before their 30 days are over, standing has nothing to give.
        let early = ExpiredVouchers {
            now: T0 + 20 * DAY_MS,
        };
        assert_eq!(would(&early, 1), 0);
        let all = [&a, &b, &first, &second];
        assert!(all.iter().all(|r| held(&db, r)), "asking removed a record");

        // The whole of it or nothing.
        let ask = |part: &dyn GivesRoom, need: u64, whole: bool| {
            db.ask_for_room(part, &c, need, whole).unwrap()
        };
        assert_eq!(ask(&standing, vouchers + 1, true), None);
        assert_eq!(ask(&others, notes + 1, true), None);
        assert_eq!(ask(&early, 1, false), None);
        assert_eq!(ask(&for_alices_own, 1, false), None);
        assert_eq!(ask(&standing, 0, false), None);
        assert!(
            all.iter().all(|r| held(&db, r)),
            "a part gave what it lacked"
        );

        // What it can.
        let gave = |removed: u64| {
            Some(Given {
                removed,
                handed_over: 0,
            })
        };
        assert_eq!(ask(&standing, 1, true), gave(size(&a)));
        assert!(!held(&db, &a) && held(&db, &b));
        assert_eq!(ask(&others, 1, false), gave(size(&first)));
        assert!(!held(&db, &first) && held(&db, &second));
        // More than is left, and any of it will do: all that's left.
        assert_eq!(ask(&standing, vouchers, false), gave(size(&b)));
        assert_eq!(ask(&others, notes, false), gave(size(&second)));
        let left = db.community_record_bytes(&c).unwrap();
        assert_eq!(left.all, left.essential, "only the founding record is left");
    }

    const MINUTE: i64 = 60 * 1000;

    /// `objs` come to `db` in one answer of `peer`'s at `at`, as a pull
    /// takes them in.
    pub(in crate::db) fn answered(
        db: &Db,
        c: &CommunityId,
        peer: &SecretKey,
        objs: &[&SignedObject],
        at: i64,
    ) {
        let answer = GetAnswer::new(*c, peer.public(), at);
        for obj in objs {
            let look = || db.receive_community(obj, Some(peer.public()), at, |o| o.verify());
            let came = db.look_for(&answer, obj.id(), known(obj), look);
            if let Ok(Received::Stored { .. }) = came {
                db.carried(&answer, obj, at, || Ok(100)).unwrap();
            }
        }
        drop(answer);
        db.credit_answers(at).unwrap();
    }

    /// A round at `now` walks what's here, and credits what that decided.
    pub(in crate::db) fn round(db: &Db, c: &CommunityId, now: i64) {
        db.walk_vouchers(c, WALK, now).unwrap();
        db.credit_what_was_decided(now).unwrap();
    }

    /// A peer's work: whose record it was on each day noted, and in the
    /// partner record its days, and how many records its bytes are.
    pub(in crate::db) type Work = (Vec<(i64, String)>, Vec<i64>, i64);

    /// `peer`'s work at `db`.
    pub(in crate::db) fn work_of(db: &Db, peer: &SecretKey) -> Work {
        let conn = db.conn();
        let peer = peer.public().to_string();
        let noted = conn
            .prepare(
                "SELECT day, authors FROM community_work_pending WHERE endpoint = ?1
                 ORDER BY day, authors",
            )
            .unwrap()
            .query_map(params![peer], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let days = conn
            .prepare("SELECT day FROM partner_days WHERE node = ?1 ORDER BY day")
            .unwrap()
            .query_map(params![peer], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let sum = "SELECT COALESCE(SUM(served_me), 0.0) FROM partners WHERE node = ?1";
        let bytes: f64 = conn.query_row(sum, params![peer], |r| r.get(0)).unwrap();
        (noted, days, (bytes / 100.0).round() as i64)
    }

    /// Work on `day`, of a record each by `authors`.
    pub(in crate::db) fn on(day: i64, authors: &[&SecretKey]) -> Work {
        let mut noted: Vec<_> = (authors.iter())
            .map(|by| (day, by.public().to_string()))
            .collect();
        noted.sort();
        (noted, vec![day], authors.len() as i64)
    }

    pub(in crate::db) fn none() -> Work {
        Default::default()
    }

    /// A voucher is work once its walk finds it valid (5.1b): of the peer
    /// that served it and the day it came on, whoever brings what the walk
    /// lacked, and however much later. Kim's comes from Faye's node ten
    /// minutes before midnight, and the two it rests on come from Gail's
    /// ten minutes after. Each is credited once.
    ///
    /// Hal's node sends Kim's as well, before the walk has decided it. It's
    /// no work of that node's, and what came with it waits. What comes with
    /// it from Ivy's, once it's valid, doesn't.
    #[test]
    fn a_voucher_is_work_of_the_peer_and_the_day_it_came_from_and_on() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let [faye, gail, hal, ivy] = [61, 62, 63, 64].map(key);
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 10);
        let day = T0.div_euclid(DAY_MS) + 11;
        let midnight = (day + 1) * DAY_MS;
        let (before, after) = (midnight - 10 * MINUTE, midnight + 10 * MINUTE);
        answered(&db, &c, &faye, &[&k], before);
        round(&db, &c, before);
        assert_eq!(verdict(&db, &k).as_deref(), Some("waiting"));
        let [beans, peas] = ["Beans", "Peas"].map(|text| note(&bob, c, text, 3));
        answered(&db, &c, &hal, &[&beans, &k], before);
        round(&db, &c, before);
        for peer in [&faye, &hal] {
            assert_eq!(work_of(&db, peer), none());
        }
        answered(&db, &c, &gail, &[&a, &b], after);
        assert_eq!(work_of(&db, &gail), none(), "not walked yet");
        for at in [after, after + 3 * MINUTE] {
            round(&db, &c, at);
            assert_eq!(work_of(&db, &faye), on(day, &[&kim]));
            assert_eq!(work_of(&db, &hal), on(day, &[&bob]));
            assert_eq!(work_of(&db, &gail), on(day + 1, &[&alice, &bob]));
        }
        answered(&db, &c, &ivy, &[&peas, &k], after);
        assert_eq!(work_of(&db, &ivy), on(day + 1, &[&bob]));
    }

    /// An answer with a voucher in it that's refused is nobody's work,
    /// whatever else it brought (5.1b): refused by the first walk, or once
    /// what it rests on has come, or before, when another peer sent it.
    /// Another answer of the same peer's counts.
    #[test]
    fn an_answer_with_a_refused_voucher_is_no_work_and_another_is() {
        let (_dir, db) = open();
        let (alice, bob, kim, zoe) = (key(1), key(2), key(3), key(4));
        let [nora, olga, paul] = [51, 52, 53].map(key);
        let [faye, gail, mallory] = [61, 62, 63].map(key);
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let now = T0 + 20 * DAY_MS;
        let day = now.div_euclid(DAY_MS);
        let notes = ["Beans", "Peas", "Leeks", "Kale"].map(|text| note(&bob, c, text, 3));
        let good = voucher(&alice, c, &kim, &[], 3);
        let bad = voucher(&nora, c, &kim, &[], 3);
        answered(&db, &c, &mallory, &[&notes[0], &good, &bad], now);
        // Nora's for Zoe rests on two by nobody's members, not here yet.
        let theirs = [&olga, &paul].map(|by| voucher(by, c, &nora, &[], 4));
        let late = voucher(&nora, c, &zoe, &[&theirs[0], &theirs[1]], 10);
        answered(&db, &c, &mallory, &[&notes[1], &late], now);
        round(&db, &c, now);
        assert_eq!(verdict(&db, &good).as_deref(), Some("valid"));
        assert_eq!(verdict(&db, &bad).as_deref(), Some("refused"));
        assert_eq!(verdict(&db, &late).as_deref(), Some("waiting"));
        answered(&db, &c, &gail, &[&theirs[0], &theirs[1]], now);
        round(&db, &c, now);
        assert_eq!(verdict(&db, &late).as_deref(), Some("refused"));
        // Faye's node sends one that was refused.
        answered(&db, &c, &faye, &[&notes[2], &bad], now);
        // Then or later: it isn't waited for, as one that's undecided is.
        for at in [now, now + osp_proto::work::CHECK_WAIT_MS] {
            round(&db, &c, at);
            for peer in [&faye, &gail, &mallory] {
                assert_eq!(work_of(&db, peer), none());
            }
        }
        answered(&db, &c, &mallory, &[&notes[3]], now);
        assert_eq!(work_of(&db, &mallory), on(day, &[&bob]));
    }

    /// What can't be shown of a voucher is held against nobody (5.1b). Its
    /// answer waits half a day, and counts without it from then: one that
    /// rests on what never comes, and one that gave its period to a lower
    /// ID before a walk got to it. A voucher that was let go and is sent
    /// again is of the answer that brought it last, and credited once.
    #[test]
    fn an_answer_counts_without_a_voucher_that_was_never_decided() {
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let [faye, gail] = [61, 62].map(key);
        let (found, c) = gardeners(&alice, &bob);
        let now = T0 + 20 * DAY_MS;
        let day = now.div_euclid(DAY_MS);
        let beans = note(&bob, c, "Beans", 3);
        let listening = || {
            let (dir, db) = open();
            subscribed(&db, &found, &c);
            (dir, db)
        };
        let waits = osp_proto::work::CHECK_WAIT_MS;

        let (_dir, db) = listening();
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 10);
        answered(&db, &c, &faye, &[&beans, &k], now);
        round(&db, &c, now + waits - 1);
        assert_eq!(work_of(&db, &faye), none());
        round(&db, &c, now + waits);
        assert_eq!(work_of(&db, &faye), on(day, &[&bob]));
        answered(&db, &c, &gail, &[&a, &b], now + waits);
        round(&db, &c, now + waits);
        assert_eq!(verdict(&db, &k).as_deref(), Some("valid"));
        assert_eq!(work_of(&db, &faye), on(day, &[&bob]), "too late for it");

        // Two of Alice's for Kim in one period.
        let (_dir, db) = listening();
        let mut two = [3, 4].map(|n| voucher(&alice, c, &kim, &[], n));
        two.sort_by_key(|v| v.id());
        let [lower, higher] = &two;
        answered(&db, &c, &faye, &[&beans, higher], now);
        answered(&db, &c, &gail, &[lower], now);
        round(&db, &c, now);
        assert_eq!(verdict(&db, higher).as_deref(), Some("displaced"));
        assert_eq!(work_of(&db, &faye), none());
        assert_eq!(work_of(&db, &gail), on(day, &[&alice]));
        round(&db, &c, now + waits);
        assert_eq!(work_of(&db, &faye), on(day, &[&bob]));

        // One that this node has no use for isn't waited for.
        let (_dir, db) = listening();
        let late = T0 + 65 * DAY_MS;
        answered(&db, &c, &faye, &[&beans, &a], late);
        assert_eq!(verdict(&db, &a), None);
        let on_that_day = on(late.div_euclid(DAY_MS), &[&bob]);
        assert_eq!(work_of(&db, &faye), on_that_day);

        // Faye's copy goes before a walk, and Gail's node sends it again.
        let (_dir, db) = listening();
        answered(&db, &c, &faye, &[&beans, &a], now);
        {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            remove_record(&tx, &c.to_string(), &a.id().to_string()).unwrap();
            tx.commit().unwrap();
        }
        assert_eq!(verdict(&db, &a), None);
        answered(&db, &c, &gail, &[&a], now);
        round(&db, &c, now);
        assert_eq!(work_of(&db, &faye), on(day, &[&bob]));
        assert_eq!(work_of(&db, &gail), on(day, &[&alice]));
    }
}
