//! What each statement a node runs costs, counted by SQLite itself. For
//! the tests that keep a round's database work from growing with the
//! history a node holds, and for `osp-sim`'s measurements. Off unless a
//! test or the harness turns it on, and only in builds with the `sim`
//! feature: a release build has none of it.
//!
//! The count is of steps of SQLite's engine (its virtual machine): one for
//! each row it visits, each comparison, each value it reads. For the same
//! query on the same rows it is the same number on any machine, which a
//! time never is, so a test can hold it to a bound.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};

use anyhow::Result;
use rusqlite::{
    StatementStatus,
    trace::{TraceEvent, TraceEventCodes},
};
use serde::{Deserialize, Serialize};

use super::Db;

/// One statement's cost while counting was on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatementCost {
    /// Times it ran.
    pub runs: u64,
    /// Steps of SQLite's engine, over those runs, with the triggers they
    /// fired.
    pub steps: u64,
    /// Of the rows it visited, those it came to by reading a table from
    /// its start to its end and not through an index.
    pub scanned: u64,
    /// The time SQLite gives for it: this machine's, for a report only.
    pub micros: u64,
    /// Times SQLite planned it again after it was prepared, because a
    /// value bound to it could have changed its plan. A statement kept
    /// prepared should never be: planning costs more than running most of
    /// them (ADR 0052).
    #[serde(default)]
    pub replanned: u64,
}

impl StatementCost {
    fn add(&mut self, steps: u64, scanned: u64, replanned: u64, micros: u64) {
        self.runs += 1;
        self.steps += steps;
        self.scanned += scanned;
        self.replanned += replanned;
        self.micros += micros;
    }
}

/// A statement's counters as SQLite last gave them. It keeps them from the
/// time the statement is prepared, so one kept and run again gives a
/// running total, and what a run cost is the difference.
#[derive(Clone, Copy)]
struct Seen {
    runs: i32,
    steps: i32,
    scanned: i32,
    replanned: i32,
}

#[derive(Default)]
struct Counting {
    by_sql: BTreeMap<String, StatementCost>,
    seen: HashMap<String, Seen>,
}

/// The counts, shared between the database and SQLite's callback.
#[derive(Clone, Default)]
pub(crate) struct Statements(Arc<Mutex<Counting>>);

impl Statements {
    fn note(&self, sql: &str, now: Seen, micros: u64) {
        // One line a statement, however its source is laid out.
        let sql = sql.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut counting = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // A statement on its first run since it was prepared starts from
        // nothing; one kept from an earlier run carries that run's totals.
        let before = counting
            .seen
            .get(&sql)
            .filter(|s| now.runs > 1 && s.runs < now.runs && s.steps <= now.steps)
            .copied()
            .unwrap_or(Seen {
                runs: 0,
                steps: 0,
                scanned: 0,
                replanned: 0,
            });
        counting.seen.insert(sql.clone(), now);
        counting.by_sql.entry(sql).or_default().add(
            (now.steps - before.steps).max(0) as u64,
            (now.scanned - before.scanned).max(0) as u64,
            (now.replanned - before.replanned).max(0) as u64,
            micros,
        );
    }

    fn take(&self) -> BTreeMap<String, StatementCost> {
        std::mem::take(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()).by_sql)
    }
}

impl Db {
    /// Starts or stops counting what each statement costs.
    pub(crate) fn count_statements(&self, on: bool) -> Result<()> {
        let counts = self.statements.clone();
        counts.take();
        counts
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .seen
            .clear();
        let mut conn = self.conn();
        // A statement kept prepared carries its totals from before the
        // counting: let go here, each starts from nothing when it next
        // runs.
        conn.flush_prepared_statement_cache();
        let each = move |event: TraceEvent<'_>| {
            if let TraceEvent::Profile(stmt, took) = event {
                let now = Seen {
                    runs: stmt.get_status(StatementStatus::Run),
                    steps: stmt.get_status(StatementStatus::VmStep),
                    scanned: stmt.get_status(StatementStatus::FullscanStep),
                    replanned: stmt.get_status(StatementStatus::RePrepare),
                };
                counts.note(&stmt.sql(), now, took.as_micros() as u64);
            }
        };
        conn.trace_v2(TraceEventCodes::SQLITE_TRACE_PROFILE, on.then_some(each))?;
        Ok(())
    }

    /// What each statement cost since counting started or was last taken,
    /// by its text.
    pub(crate) fn take_statements(&self) -> BTreeMap<String, StatementCost> {
        self.statements.take()
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::{config::DbConfig, params};

    use super::*;

    /// The counts are SQLite's own: a statement run twice is two runs, one
    /// kept and run again counts each run's steps once, and a read of a
    /// whole table shows as rows scanned.
    #[test]
    fn statements_are_counted_by_their_text_run_by_run() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        db.conn()
            .execute_batch(
                "CREATE TABLE counted (n INTEGER PRIMARY KEY, word TEXT);
                 WITH RECURSIVE s(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM s WHERE n < 500)
                 INSERT INTO counted SELECT n, 'w' || n FROM s;",
            )
            .unwrap();
        db.count_statements(true).unwrap();
        let by_key = "SELECT word FROM counted WHERE n = ?1";
        let through = "SELECT COUNT(*) FROM counted WHERE word = ?1";
        for n in [3, 400] {
            let conn = db.conn();
            // Kept and run again: SQLite's totals for it run on.
            let word: String = conn
                .prepare_cached(by_key)
                .unwrap()
                .query_row(params![n], |r| r.get(0))
                .unwrap();
            assert_eq!(word, format!("w{n}"));
            // Prepared afresh each time.
            let found: i64 = conn
                .query_row(through, params![word], |r| r.get(0))
                .unwrap();
            assert_eq!(found, 1);
        }
        let counts = db.take_statements();
        let (key, all) = (counts[by_key], counts[through]);
        assert_eq!((key.runs, all.runs), (2, 2));
        assert_eq!(key.scanned, 0);
        // Each read through the table steps from its first row to its last.
        assert_eq!(all.scanned, 2 * 499, "{all:?}");
        // The two lookups by key cost the same, and little.
        assert!(key.steps % 2 == 0 && key.steps < 40, "{key:?}");
        assert!(all.steps > 2 * 500, "{all:?}");

        // Neither was planned again for the values bound to it.
        assert_eq!((key.replanned, all.replanned), (0, 0));

        // Taken, they start again; off, nothing is counted.
        assert!(db.take_statements().is_empty());
        db.count_statements(false).unwrap();
        let _: i64 = db
            .conn()
            .query_row(through, params!["w1"], |r| r.get(0))
            .unwrap();
        assert!(db.take_statements().is_empty());
    }

    /// A statement's plan is made from its text and not from the values
    /// bound to it, so a bound limit doesn't have SQLite plan the statement
    /// again every time it runs. With the setting off, as SQLite comes, it
    /// does: the listings of a round were planned again on every run, kept
    /// prepared or not, which was most of a node's CPU time (ADR 0052).
    #[test]
    fn a_bound_limit_doesnt_have_a_statement_planned_again() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        db.conn()
            .execute_batch(
                "CREATE TABLE limited (n INTEGER PRIMARY KEY, word TEXT);
                 WITH RECURSIVE s(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM s WHERE n < 50)
                 INSERT INTO limited SELECT n, 'w' || n FROM s;",
            )
            .unwrap();
        let first = "SELECT n FROM limited WHERE n > ?1 ORDER BY n LIMIT ?2";
        let list = |db: &Db| {
            for (after, limit) in [(0, 5), (10, 7), (20, 3)] {
                let conn = db.conn();
                let rows: Vec<i64> = conn
                    .prepare_cached(first)
                    .unwrap()
                    .query_map(params![after, limit], |r| r.get(0))
                    .unwrap()
                    .collect::<rusqlite::Result<_>>()
                    .unwrap();
                assert_eq!(rows.len(), limit as usize);
                assert_eq!(rows[0], after + 1);
            }
        };
        db.count_statements(true).unwrap();
        list(&db);
        let as_opened = db.take_statements()[first];
        assert_eq!((as_opened.runs, as_opened.replanned), (3, 0));

        // The setting is what does it: without it, each run plans again.
        db.conn()
            .set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG, false)
            .unwrap();
        db.count_statements(true).unwrap();
        list(&db);
        let as_sqlite_comes = db.take_statements()[first];
        assert_eq!(as_sqlite_comes.runs, 3);
        assert!(as_sqlite_comes.replanned >= 2, "{as_sqlite_comes:?}");
    }
}
