//! Kept evidence for emerging groups (ADR 0046 §3.2a): one record per
//! counted act, whatever brought its reshare, which outlives the ordinary
//! copies of the reshare and its original.
//!
//! Jimmy, a stranger Kim's node found through a directory, reshares Alice's
//! `@-gold` post on Monday. The act (Jimmy, Alice, `gold`, Monday) is
//! recorded in `tag_acts`, pointing at the reshare and the post. On Tuesday
//! his listing moves on and the reshare leaves `objects`; a trigger first
//! copies it into `tag_act_copies`, so Monday still counts. Ten reshares of
//! Alice by Jimmy on Monday are one act: the first recorded backs it.
//!
//! Acts are recorded only from objects stored in `objects`, so they pass
//! every check an object does on the way in: a tombstone, a block, the hide
//! list, a revoked key, a withdrawal from listings. A delete, a block or the
//! hide list removes acts through triggers on the tables that record them;
//! a revoked key, a withdrawal and the hide list reaching a copy do it here.
//!
//! The store is shared out fairly ([`Db::trim_evidence`]): a cap per
//! resharer, then budgets in acts and bytes, shared evenly between tags and,
//! within a tag, dropped by relationship ([`order`]). Running totals kept by
//! triggers (`tag_act_totals`, `tag_act_resharers`, `tag_act_counts`) let a
//! trim read them instead of counting acts, and a large one goes in batches.
//! A pair that has had acts on 3 days is marked (`tag_pairs_marked`) while
//! it keeps any act; the mark only orders drops.

use std::collections::HashSet;

use anyhow::{Context, Result};
use osp_proto::SignedObject;
use rusqlite::{Connection, params};

use super::{Db, day_of, now_ms, tags::TAG_WINDOW_DAYS};

#[cfg(test)]
mod explore;
pub mod order;
#[cfg(test)]
mod parity;

/// For the measured run (P12 3.4): each tag a trim cuts for the budgets, as
/// it was just before and just after, so the harness can check the drops
/// against the order's rules at every trim rather than from daily
/// snapshots. Only in the simulator's build.
#[cfg(feature = "sim")]
pub mod audit {
    use std::sync::{Arc, Mutex};

    /// One tag cut by a trim.
    pub struct Cut {
        /// The database file, telling one node from another.
        pub db: String,
        pub tag: String,
        pub today: i64,
        /// The acts the tag was to keep.
        pub target: usize,
        /// Its marked pairs and its acts (resharer, author, day) as read
        /// for the cut, then read again once its drops were deleted.
        pub marked: Vec<(String, String)>,
        pub before: Vec<super::order::Act<String>>,
        pub after: Vec<super::order::Act<String>>,
    }

    pub type Hook = Arc<dyn Fn(Cut) + Send + Sync>;

    static HOOK: Mutex<Option<Hook>> = Mutex::new(None);

    /// Calls `hook` with every cut from now on, in every node of the
    /// process; `None` stops.
    pub fn set(hook: Option<Hook>) {
        *HOOK.lock().unwrap_or_else(|e| e.into_inner()) = hook;
    }

    pub(super) fn hook() -> Option<Hook> {
        HOOK.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// The kept evidence's limits (ADR 0046 choice 6). Starting values, to be
/// explored on home-node hardware and fixed before the measured run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvidenceLimits {
    /// Most acts one resharer keeps, across tags.
    pub per_identity: usize,
    /// Most acts in all.
    pub acts: usize,
    /// Most bytes the store takes, as [`store_bytes`] counts them.
    pub bytes: u64,
}

impl Default for EvidenceLimits {
    fn default() -> Self {
        Self {
            per_identity: 1_000,
            acts: 100_000,
            bytes: 256 * 1024 * 1024,
        }
    }
}

/// What one act's record costs on disk, its indexes and counts included,
/// as counted against the byte budget. Measured on the Pixel 3 XL and x86
/// (ADR 0046 choice 6): about 800 bytes as filled, about 950 once trims
/// have churned the pages.
pub const ACT_BYTES: u64 = 1_000;

/// What a copy costs on disk beyond its signed JSON: its id and author, in
/// the row and in both indexes, and the row's overhead. Measured at about
/// 440 bytes, whatever the JSON's size.
pub const COPY_BYTES: u64 = 450;

/// What a pair's mark costs on disk, counted against the byte budget: the
/// tag and two identities in a row without a rowid. Measured at about
/// 170 bytes on x86 (`db::evidence::explore`, 5,169 marks in 0.84 MiB).
pub const MARK_BYTES: u64 = 250;

/// The most acts one transaction of a trim drops. The lock is let go
/// between batches, so a large cleanup doesn't stop the node serving,
/// syncing or answering the app.
pub const TRIM_BATCH: usize = 100;

/// Records the acts a reshare just stored makes, if its original is tagged
/// and held.
pub(super) fn record_reshare(conn: &Connection, reshare: &str) -> Result<()> {
    conn.prepare_cached(
        "INSERT OR IGNORE INTO tag_acts (tag, resharer, author, day, reshare, post)
         SELECT t.tag, a.actor, t.actor, a.published_ms / 86400000, a.id, t.post
         FROM objects a JOIN refs r ON r.id = a.id JOIN post_tags t ON t.post = r.ref
         WHERE a.id = ?1 AND a.kind = 'Announce' AND a.actor <> t.actor",
    )?
    .execute(params![reshare])?;
    Ok(())
}

/// Records the acts the reshares held of a post just indexed make.
pub(super) fn record_post(conn: &Connection, post: &str) -> Result<()> {
    conn.prepare_cached(
        "INSERT OR IGNORE INTO tag_acts (tag, resharer, author, day, reshare, post)
         SELECT t.tag, a.actor, t.actor, a.published_ms / 86400000, a.id, t.post
         FROM post_tags t JOIN refs r ON r.ref = t.post JOIN objects a ON a.id = r.id
         WHERE t.post = ?1 AND a.kind = 'Announce' AND a.actor <> t.actor",
    )?
    .execute(params![post])?;
    Ok(())
}

/// Records every act the objects held make, on a database from before the
/// store. Run once, when the store is empty and the tag index isn't.
pub(super) fn backfill(conn: &Connection) -> Result<()> {
    let empty: bool = conn.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM tag_acts) AND EXISTS (SELECT 1 FROM post_tags)",
        [],
        |row| row.get(0),
    )?;
    if empty {
        conn.execute(
            "INSERT OR IGNORE INTO tag_acts (tag, resharer, author, day, reshare, post)
             SELECT t.tag, a.actor, t.actor, a.published_ms / 86400000, a.id, t.post
             FROM post_tags t JOIN refs r ON r.ref = t.post JOIN objects a ON a.id = r.id
             WHERE a.kind = 'Announce' AND a.actor <> t.actor",
            [],
        )?;
    }
    Ok(())
}

/// Removes the acts the objects `ids` back, and their copies, marking the
/// acts' tags: a revoked key's objects.
pub(super) fn remove_objects(conn: &Connection, ids: &[String]) -> Result<()> {
    for id in ids {
        remove_acts(
            conn,
            "SELECT rowid FROM tag_acts WHERE reshare = ?1 OR post = ?1",
            id,
        )?;
        conn.execute("DELETE FROM tag_act_copies WHERE id = ?1", params![id])?;
    }
    Ok(())
}

/// Removes every act `actor` made or was reshared in, and their copies: they
/// withdrew from being listed.
pub(super) fn remove_person(conn: &Connection, actor: &str) -> Result<()> {
    remove_acts(
        conn,
        "SELECT rowid FROM tag_acts WHERE resharer = ?1 OR author = ?1",
        actor,
    )?;
    conn.execute(
        "DELETE FROM tag_act_copies WHERE actor = ?1",
        params![actor],
    )?;
    Ok(())
}

/// Deletes the acts `select` picks with `arg`, marking their tags.
fn remove_acts(conn: &Connection, select: &str, arg: &str) -> Result<()> {
    conn.execute(
        &format!(
            "INSERT OR IGNORE INTO tags_due (tag)
             SELECT tag FROM tag_acts WHERE rowid IN ({select})"
        ),
        params![arg],
    )?;
    conn.execute(
        &format!("DELETE FROM tag_acts WHERE rowid IN ({select})"),
        params![arg],
    )?;
    Ok(())
}

/// The copies kept, as signed objects, for the checks that reach them: a
/// revoked key and the hide list.
pub(super) fn copies(conn: &Connection, actor: Option<&str>) -> Result<Vec<SignedObject>> {
    let mut stmt =
        conn.prepare("SELECT signed FROM tag_act_copies WHERE ?1 IS NULL OR actor = ?1")?;
    let rows = stmt.query_map(params![actor], |row| row.get::<_, String>(0))?;
    let mut out = Vec::new();
    for json in rows {
        out.push(serde_json::from_str(&json?).context("corrupt kept copy")?);
    }
    Ok(out)
}

/// What the store holds, from its running totals: acts, copies, and the
/// bytes counted against its budget, each act's record, each pair's mark
/// and each copy's signed JSON with what SQLite adds to them.
fn totals(conn: &Connection) -> Result<(u64, u64, u64)> {
    let (acts, copies, copy_bytes, marks): (i64, i64, i64, i64) = conn.query_row(
        "SELECT acts, copies, copy_bytes, marks FROM tag_act_totals",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let (acts, copies) = (acts.max(0) as u64, copies.max(0) as u64);
    let bytes = acts * ACT_BYTES
        + marks.max(0) as u64 * MARK_BYTES
        + copies * COPY_BYTES
        + copy_bytes.max(0) as u64;
    Ok((acts, copies, bytes))
}

/// What the store takes, as counted against its byte budget.
#[cfg(test)]
pub fn store_bytes(conn: &Connection) -> Result<u64> {
    Ok(totals(conn)?.2)
}

/// What a trim dropped.
#[derive(Debug, Default, PartialEq)]
pub struct Trimmed {
    /// Acts that left the window.
    pub old: usize,
    /// Acts past a resharer's cap.
    pub over_cap: usize,
    /// Acts dropped for the budgets.
    pub for_budget: usize,
    /// The transactions it took.
    pub batches: usize,
}

/// One batch of a trim's first steps, as of `today`, dropping at most
/// `batch` acts: acts outside the window go, then those past each
/// resharer's cap, oldest first. The copies and marks no act needs go with
/// them (`tag_acts_uncount`, `tag_pairs_unmark`), and every tag that lost
/// an act is marked due. With nothing to drop it reads only indexes and the
/// totals. Adds what it dropped to `trimmed`; true when it used the whole
/// batch, so there may be more.
pub(super) fn trim_batch(
    conn: &Connection,
    today: i64,
    limits: &EvidenceLimits,
    batch: usize,
    trimmed: &mut Trimmed,
) -> Result<bool> {
    let mut left = batch;
    let from = today - TAG_WINDOW_DAYS + 1;
    let old = "SELECT rowid FROM tag_acts WHERE day < ?1 ORDER BY day LIMIT ?2";
    conn.execute(
        &format!(
            "INSERT OR IGNORE INTO tags_due (tag)
             SELECT tag FROM tag_acts WHERE rowid IN ({old})"
        ),
        params![from, left as i64],
    )?;
    let n = conn.execute(
        &format!("DELETE FROM tag_acts WHERE rowid IN ({old})"),
        params![from, left as i64],
    )?;
    trimmed.old += n;
    left -= n;

    if left > 0 {
        let over: Vec<(String, i64)> = {
            let mut stmt = conn.prepare_cached(
                "SELECT resharer, acts FROM tag_act_resharers WHERE acts > ?1 ORDER BY resharer",
            )?;
            let rows = stmt.query_map(params![limits.per_identity as i64], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (resharer, n) in over {
            let excess = (n - limits.per_identity as i64).min(left as i64);
            let n = drop_oldest(conn, None, &resharer, excess)?;
            trimmed.over_cap += n;
            left -= n;
            if left == 0 {
                break;
            }
        }
    }
    Ok(left == 0)
}

/// The tags to cut for the budgets, each with the acts it keeps, or none
/// when the store is within them. Enough acts go to meet the act budget, or
/// the share of acts the bytes are over by, at least one; the trim checks
/// again once their copies and marks have gone.
fn budget_targets(conn: &Connection, limits: &EvidenceLimits) -> Result<Vec<(String, usize)>> {
    let (acts, _, bytes) = totals(conn)?;
    if acts <= limits.acts as u64 && bytes <= limits.bytes {
        return Ok(Vec::new());
    }
    let by_count = acts.saturating_sub(limits.acts as u64);
    let by_bytes = if bytes > limits.bytes {
        (acts * (bytes - limits.bytes)).div_ceil(bytes).max(1)
    } else {
        0
    };
    let keep = acts.saturating_sub(by_count.max(by_bytes)) as usize;
    let sizes: Vec<(String, usize)> = {
        let mut stmt = conn.prepare_cached(
            "SELECT tag, SUM(acts) FROM tag_act_counts GROUP BY tag ORDER BY tag",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?.max(0) as usize,
            ))
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    Ok(order::tag_targets(&sizes, keep))
}

/// A tag's marked pairs, `(a, b)` with `a < b`.
type Marked = HashSet<(String, String)>;

/// Rows of a tag's acts read in one go, so reading a large tag doesn't hold
/// the lock for long.
const READ_PAGE: usize = 1_000;

/// Drops `resharer`'s `k` oldest acts, under `tag` or under any, marking the
/// tags. Ties go to the lower tag, then author.
fn drop_oldest(conn: &Connection, tag: Option<&str>, resharer: &str, k: i64) -> Result<usize> {
    // Prepared once each: a trim can call this for hundreds of resharers.
    // Under one tag the primary key finds them.
    let pick = match tag {
        Some(_) => {
            "SELECT rowid FROM tag_acts WHERE tag = ?2 AND resharer = ?1
             ORDER BY day, author LIMIT ?3"
        }
        None => {
            "SELECT rowid FROM tag_acts WHERE resharer = ?1 AND ?2 IS NULL
             ORDER BY day, tag, author LIMIT ?3"
        }
    };
    conn.prepare_cached(&format!(
        "INSERT OR IGNORE INTO tags_due (tag) SELECT tag FROM tag_acts WHERE rowid IN ({pick})"
    ))?
    .execute(params![resharer, tag, k])?;
    Ok(conn
        .prepare_cached(&format!("DELETE FROM tag_acts WHERE rowid IN ({pick})"))?
        .execute(params![resharer, tag, k])?)
}

impl Db {
    /// Keeps the kept evidence within `limits` (§3.2a), as the pass does
    /// before evaluating tags.
    pub fn trim_evidence(&self, limits: &EvidenceLimits) -> Result<Trimmed> {
        self.trim_evidence_at(limits, day_of(now_ms()))
    }

    /// [`Db::trim_evidence`] as of the day `today`. Expiry and the caps go
    /// in batches of [`TRIM_BATCH`] acts, each its own transaction. Then, for
    /// the budgets, each tag to cut is read a page at a time, the acts to
    /// drop chosen with no lock held ([`order::within_tag`]), and those
    /// deleted [`TRIM_BATCH`] at a time, letting go of the lock between.
    pub(crate) fn trim_evidence_at(&self, limits: &EvidenceLimits, today: i64) -> Result<Trimmed> {
        let mut trimmed = Trimmed::default();
        let pause = || std::thread::sleep(std::time::Duration::from_millis(2));
        let mut first = true;
        loop {
            let more = {
                let conn = self.conn();
                let tx = conn.unchecked_transaction()?;
                if first {
                    tx.execute("UPDATE tag_act_totals SET today = ?1", params![today])?;
                }
                let more = trim_batch(&tx, today, limits, TRIM_BATCH, &mut trimmed)?;
                super::tags::stamp_due(&tx)?;
                tx.commit()?;
                more
            };
            first = false;
            trimmed.batches += 1;
            if !more {
                break;
            }
            // Long enough for a thread waiting on the lock to take it.
            pause();
        }
        loop {
            let targets = budget_targets(&self.conn(), limits)?;
            let mut dropped = 0;
            for (tag, target) in targets {
                let (acts, marked) = self.tag_store(&tag)?;
                let drops = order::within_tag(&acts, target, today, &marked, |p| order::rank(p));
                for chunk in drops.chunks(TRIM_BATCH) {
                    pause();
                    let conn = self.conn();
                    let tx = conn.unchecked_transaction()?;
                    let mut n = 0;
                    {
                        let mut stmt = tx.prepare_cached(
                            "DELETE FROM tag_acts
                             WHERE tag = ?1 AND resharer = ?2 AND author = ?3 AND day = ?4",
                        )?;
                        for &i in chunk {
                            let (r, a, d) = &acts[i];
                            n += stmt.execute(params![tag, r, a, d])?;
                        }
                    }
                    tx.execute(
                        "INSERT OR IGNORE INTO tags_due (tag) VALUES (?1)",
                        params![tag],
                    )?;
                    super::tags::stamp_due(&tx)?;
                    tx.commit()?;
                    trimmed.for_budget += n;
                    trimmed.batches += 1;
                    dropped += n;
                }
                #[cfg(feature = "sim")]
                if let Some(hook) = audit::hook() {
                    let (after, _) = self.tag_store(&tag)?;
                    let db = self.conn().path().unwrap_or_default().to_string();
                    hook(audit::Cut {
                        db,
                        tag: tag.clone(),
                        today,
                        target,
                        marked: marked.into_iter().collect(),
                        before: acts,
                        after,
                    });
                }
            }
            if dropped == 0 {
                return Ok(trimmed);
            }
        }
    }

    /// A tag's acts and marked pairs, read a page at a time.
    fn tag_store(&self, tag: &str) -> Result<(Vec<order::Act<String>>, Marked)> {
        let mut acts: Vec<order::Act<String>> = Vec::new();
        loop {
            let conn = self.conn();
            let mut stmt = conn.prepare_cached(
                "SELECT resharer, author, day FROM tag_acts
                 WHERE tag = ?1 AND (resharer, author, day) > (?2, ?3, ?4)
                 ORDER BY resharer, author, day LIMIT ?5",
            )?;
            let (r, a, d) =
                acts.last()
                    .cloned()
                    .unwrap_or((String::new(), String::new(), i64::MIN));
            let rows = stmt.query_map(params![tag, r, a, d, READ_PAGE as i64], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?;
            let page = rows.collect::<rusqlite::Result<Vec<_>>>()?;
            let full = page.len() == READ_PAGE;
            acts.extend(page);
            if !full {
                break;
            }
        }
        let conn = self.conn();
        let mut stmt = conn.prepare_cached("SELECT a, b FROM tag_pairs_marked WHERE tag = ?1")?;
        let rows = stmt.query_map(params![tag], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let marked = rows.collect::<rusqlite::Result<_>>()?;
        Ok((acts, marked))
    }

    /// How many pairs are marked.
    #[cfg(test)]
    pub fn evidence_marks(&self) -> Result<usize> {
        Ok(self
            .conn()
            .query_row("SELECT marks FROM tag_act_totals", [], |row| {
                row.get::<_, i64>(0)
            })? as usize)
    }

    /// How many acts and copies the store holds, and its bytes as counted.
    #[cfg_attr(not(test), allow(dead_code))] // Read by 3.4's exploring.
    pub fn evidence_size(&self) -> Result<(usize, usize, u64)> {
        let (acts, copies, bytes) = totals(&self.conn())?;
        Ok((acts as usize, copies as usize, bytes))
    }

    /// The ids of the copies kept, for tests.
    #[cfg(test)]
    pub fn evidence_copies(&self) -> Result<std::collections::HashSet<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id FROM tag_act_copies")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
