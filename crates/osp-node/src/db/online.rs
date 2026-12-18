//! The node's online time: how long it has run, with the time it was
//! switched off left out. Deadlines that should count only time a node was
//! there to act read it, as a newcomer's first fill does (ADR 0047,
//! amended 2026-12-13).
//!
//! Each round adds the time since the last one, up to
//! `MAX_ONLINE_STEP_MS`: time the node was switched off isn't counted, and
//! a restart neither spends nor resets it.

use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use super::Db;

/// Most online time one round adds: more than a round's gap, so a node
/// that was off counts little of it.
pub(crate) const MAX_ONLINE_STEP_MS: i64 = 10 * 60 * 1000;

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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::carriers::DAY_MS;

    const T0: i64 = 1_000 * DAY_MS;
    const MIN: i64 = 60 * 1000;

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
}
