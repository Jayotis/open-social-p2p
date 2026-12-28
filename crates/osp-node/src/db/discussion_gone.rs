//! For the simulator only (`sim`): what left a community's discussion,
//! and why. A measured run of ADR 0049's stage 6.5 judges "no member's
//! reply goes for a newcomer's" from these, not from what a node holds
//! before and after (`docs/testing/p12-threads.md`).
//!
//! The rows are kept in a temporary table of the node's one connection,
//! written in the transaction that lets the record go: a transaction
//! that is dropped takes its rows with it, so a row is something that
//! went. No migration knows the table, no node without the feature has
//! the code, and nothing reads the rows but `Db::take_gone`.
//!
//! Why something went is the reason of whoever asked for the room, which
//! the functions that let go aren't told. It is kept for the thread while
//! the asking function runs (`because`); with none, the community is
//! being fitted to its room (`Why::Fit`).

use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::Result;
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};

use super::Db;

/// Why a record of discussion went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// The community was over its room: a round fitted it.
    Fit,
    /// Room for a member's reply, or its delete.
    Members,
    /// Room for a newcomer's reply, its delete or its declaration,
    /// waiting ones among them.
    Newcomers,
    /// Room for the owner's own.
    Own,
    /// Room for an older reply of a thread the owner opened.
    Opened,
    /// Its thread was closed at its date.
    Closed,
    /// Tombstones past their room.
    Tombstones,
}

impl Why {
    fn as_str(self) -> &'static str {
        match self {
            Why::Fit => "fit",
            Why::Members => "members",
            Why::Newcomers => "newcomers",
            Why::Own => "own",
            Why::Opened => "opened",
            Why::Closed => "closed",
            Why::Tombstones => "tombstones",
        }
    }

    fn of(text: &str) -> Why {
        match text {
            "members" => Why::Members,
            "newcomers" => Why::Newcomers,
            "own" => Why::Own,
            "opened" => Why::Opened,
            "closed" => Why::Closed,
            "tombstones" => Why::Tombstones,
            _ => Why::Fit,
        }
    }
}

/// Something that went: a reply (`id`, with its `author` and whether a
/// member's or a newcomer's), or `count` copies of files or tombstones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gone {
    pub community: String,
    /// `reply`, `copy` or `tombstone`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// `members` or `newcomers`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub why: Why,
    pub count: u64,
    pub bytes: u64,
    pub at_ms: i64,
}

/// Whether any node of this process keeps the rows.
static ON: AtomicBool = AtomicBool::new(false);

thread_local! {
    static WHY: Cell<Why> = const { Cell::new(Why::Fit) };
}

/// The reason set by `because`, until it's dropped.
pub(super) struct Because(Why);

/// What goes on this thread from now until the answer is dropped goes
/// for `why`.
pub(super) fn because(why: Why) -> Because {
    Because(WHY.with(|w| w.replace(why)))
}

impl Drop for Because {
    fn drop(&mut self) {
        WHY.with(|w| w.set(self.0));
    }
}

/// Notes that a reply went.
pub(super) fn reply(
    tx: &Transaction,
    community: &str,
    id: &str,
    part: &str,
    author: &str,
    bytes: u64,
    now: i64,
) -> Result<()> {
    note(
        tx,
        community,
        "reply",
        Some(id),
        Some(part),
        Some(author),
        1,
        bytes,
        now,
    )
}

/// Notes that `count` copies of files went for discussion.
pub(super) fn copies(
    tx: &Transaction,
    community: &str,
    count: u64,
    bytes: u64,
    now: i64,
) -> Result<()> {
    note(tx, community, "copy", None, None, None, count, bytes, now)
}

/// Notes that `count` tombstones went, past their room.
pub(super) fn tombstones(tx: &Transaction, community: &str, count: u64, now: i64) -> Result<()> {
    let _why = because(Why::Tombstones);
    note(tx, community, "tombstone", None, None, None, count, 0, now)
}

#[allow(clippy::too_many_arguments)]
fn note(
    tx: &Transaction,
    community: &str,
    kind: &str,
    id: Option<&str>,
    part: Option<&str>,
    author: Option<&str>,
    count: u64,
    bytes: u64,
    now: i64,
) -> Result<()> {
    if count == 0 || !ON.load(Ordering::Relaxed) {
        return Ok(());
    }
    // A node of this process that doesn't keep them has no table.
    let Ok(mut insert) = tx.prepare_cached(
        "INSERT INTO temp.discussion_gone
         (community, kind, id, part, author, why, count, bytes, at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    ) else {
        return Ok(());
    };
    let why = WHY.with(Cell::get).as_str();
    insert.execute(params![
        community,
        kind,
        id,
        part,
        author,
        why,
        count as i64,
        bytes as i64,
        now
    ])?;
    Ok(())
}

impl Db {
    /// Keeps what leaves this node's discussions from now on, for
    /// `take_gone`.
    pub(crate) fn record_gone(&self) -> Result<()> {
        self.conn().execute_batch(
            "CREATE TEMP TABLE IF NOT EXISTS discussion_gone (
                 n         INTEGER PRIMARY KEY,
                 community TEXT NOT NULL,
                 kind      TEXT NOT NULL,
                 id        TEXT,
                 part      TEXT,
                 author    TEXT,
                 why       TEXT NOT NULL,
                 count     INTEGER NOT NULL,
                 bytes     INTEGER NOT NULL,
                 at_ms     INTEGER NOT NULL
             );",
        )?;
        ON.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// What went since the last call, in the order it went. Nothing from
    /// a node that doesn't keep it.
    pub(crate) fn take_gone(&self) -> Result<Vec<Gone>> {
        let conn = self.conn();
        let Ok(mut rows) = conn.prepare_cached(
            "SELECT community, kind, id, part, author, why, count, bytes, at_ms
             FROM temp.discussion_gone ORDER BY n",
        ) else {
            return Ok(Vec::new());
        };
        let gone = rows
            .query_map([], |r| {
                Ok(Gone {
                    community: r.get(0)?,
                    kind: r.get(1)?,
                    id: r.get(2)?,
                    part: r.get(3)?,
                    author: r.get(4)?,
                    why: Why::of(&r.get::<_, String>(5)?),
                    count: r.get::<_, i64>(6)?.max(0) as u64,
                    bytes: r.get::<_, i64>(7)?.max(0) as u64,
                    at_ms: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(rows);
        conn.execute("DELETE FROM temp.discussion_gone", [])?;
        Ok(gone)
    }
}
