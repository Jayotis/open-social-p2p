//! For the simulator only (`sim`): what left a community's discussion,
//! and why, and the receipts that left the node. A measured run of ADR 0049's stage 6.5 judges "no member's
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
    cell::{Cell, RefCell},
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::Result;
use osp_proto::ObjectId;
use rusqlite::{OptionalExtension, Transaction, params};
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
    /// waiting ones among them, inside the newcomers' tenth: there it
    /// takes room as a member's does.
    Newcomers,
    /// Room for a newcomer's reply once the newcomers' tenth is full:
    /// only a newcomer's reply may go for it.
    NewcomersPast,
    /// Room for the owner's own.
    Own,
    /// Room for an older reply of a thread the owner opened, or for a
    /// peer such a thread remembers having been read from.
    Opened,
    /// Its thread was closed at its date.
    Closed,
    /// Tombstones past their room.
    Tombstones,
    /// A reply that waited: what it waited for came and found no room.
    Waited,
    /// A reply that waited: room for its author's declaration, which the
    /// author's other waiting replies stand on.
    Declaration,
}

impl Why {
    fn as_str(self) -> &'static str {
        match self {
            Why::Fit => "fit",
            Why::Members => "members",
            Why::Newcomers => "newcomers",
            Why::NewcomersPast => "newcomers_past",
            Why::Own => "own",
            Why::Opened => "opened",
            Why::Closed => "closed",
            Why::Tombstones => "tombstones",
            Why::Waited => "waited",
            Why::Declaration => "declaration",
        }
    }

    fn of(text: &str) -> Why {
        match text {
            "members" => Why::Members,
            "newcomers" => Why::Newcomers,
            "newcomers_past" => Why::NewcomersPast,
            "own" => Why::Own,
            "opened" => Why::Opened,
            "closed" => Why::Closed,
            "tombstones" => Why::Tombstones,
            "waited" => Why::Waited,
            "declaration" => Why::Declaration,
            _ => Why::Fit,
        }
    }
}

/// Something that went: a reply (`id`, with its `author` and whether a
/// member's or a newcomer's), a record of discussion that waited (`id`,
/// with who signed it), a receipt (`id`, with its witness), or `count`
/// copies of files or tombstones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gone {
    pub community: String,
    /// `reply`, `waiting`, `receipt`, `copy` or `tombstone`.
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
    /// A reply that went with its author's delete held: the node keeps a
    /// tombstone for it and no entry among the replies it knows are
    /// missing (ADR 0049, 6.0h, amended 2026-12-29).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub taken_back: bool,
    /// The record that was being taken in when it went: the one it made
    /// room for, the closure that put it out. None when a round fitted
    /// the community to its room. Not in rows from before 2026-12-30.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_for: Option<String>,
}

/// Whether any node of this process keeps the rows.
static ON: AtomicBool = AtomicBool::new(false);

thread_local! {
    static WHY: Cell<Why> = const { Cell::new(Why::Fit) };
    static MADE_FOR: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The record set by `taking_in`, until it's dropped.
pub(super) struct TakingIn(Option<String>);

/// What goes on this thread from now until the answer is dropped goes as
/// the record `id` is taken in.
pub(super) fn taking_in(id: &ObjectId) -> TakingIn {
    let id = ON.load(Ordering::Relaxed).then(|| id.to_string());
    TakingIn(MADE_FOR.with(|m| m.replace(id)))
}

impl Drop for TakingIn {
    fn drop(&mut self) {
        MADE_FOR.with(|m| m.replace(self.0.take()));
    }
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

/// Notes that a reply went, and whether its author had taken it back.
#[allow(clippy::too_many_arguments)]
pub(super) fn reply(
    tx: &Transaction,
    community: &str,
    id: &str,
    part: &str,
    author: &str,
    bytes: u64,
    taken_back: bool,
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
    )?;
    if taken_back && ON.load(Ordering::Relaxed) {
        // The row just written, if this node keeps them.
        if let Ok(mut mark) = tx.prepare_cached(
            "UPDATE temp.discussion_gone SET taken_back = 1
             WHERE n = (SELECT MAX(n) FROM temp.discussion_gone) AND id = ?1",
        ) {
            mark.execute(params![id])?;
        }
    }
    Ok(())
}

/// Notes that the record of discussion `id`, which waits in the pending
/// table, is let go from it: called before its row goes. A reply that
/// waits and is let go for room, or with a declaration that found none,
/// is neither woken nor waited out, and without a row here nothing
/// would say what became of it.
pub(super) fn waiting(tx: &Transaction, id: &str) -> Result<()> {
    if !ON.load(Ordering::Relaxed) {
        return Ok(());
    }
    let row: Option<(String, Option<String>, i64)> = tx
        .prepare_cached(
            "SELECT community, actor, bytes FROM community_pending
             WHERE id = ?1 AND room IS NOT NULL",
        )?
        .query_row(params![id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let Some((community, actor, bytes)) = row else {
        return Ok(());
    };
    note(
        tx,
        &community,
        "waiting",
        Some(id),
        None,
        actor.as_deref(),
        1,
        bytes.max(0) as u64,
        super::now_ms(),
    )
}

/// Notes that the receipt `id` leaves the node, whatever for: called
/// before its row goes. A node goes on calling a placement confirmed
/// after it lets a receipt go, and a line a day can't tell a receipt
/// that went since from one the node never held.
pub(super) fn receipt(tx: &Transaction, community: &str, id: &str) -> Result<()> {
    if !ON.load(Ordering::Relaxed) {
        return Ok(());
    }
    let row: Option<(String, i64)> = tx
        .prepare_cached(
            "SELECT actor, bytes FROM community_records WHERE id = ?1 AND kind = 'receipt'",
        )?
        .query_row(params![id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((actor, bytes)) = row else {
        return Ok(());
    };
    note(
        tx,
        community,
        "receipt",
        Some(id),
        None,
        Some(&actor),
        1,
        bytes.max(0) as u64,
        super::now_ms(),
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
         (community, kind, id, part, author, why, count, bytes, at_ms, made_for)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    ) else {
        return Ok(());
    };
    let why = WHY.with(Cell::get).as_str();
    let made_for = MADE_FOR.with(|m| m.borrow().clone());
    insert.execute(params![
        community,
        kind,
        id,
        part,
        author,
        why,
        count as i64,
        bytes as i64,
        now,
        made_for
    ])?;
    Ok(())
}

impl Db {
    /// Keeps what leaves this node's discussions from now on, for
    /// `take_gone`.
    pub(crate) fn record_gone(&self) -> Result<()> {
        self.conn().execute_batch(
            "CREATE TEMP TABLE IF NOT EXISTS discussion_gone (
                 n         INTEGER PRIMARY KEY AUTOINCREMENT,
                 community TEXT NOT NULL,
                 kind      TEXT NOT NULL,
                 id        TEXT,
                 part      TEXT,
                 author    TEXT,
                 why       TEXT NOT NULL,
                 count     INTEGER NOT NULL,
                 bytes     INTEGER NOT NULL,
                 at_ms     INTEGER NOT NULL,
                 taken_back INTEGER NOT NULL DEFAULT 0,
                 made_for  TEXT
             );",
        )?;
        ON.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// What this node knows deleted in `community`: the target of each
    /// delete it holds, with the delete's ID; each reply it keeps only a
    /// mark for, its delete let go; and with true, by the thread's name,
    /// each thread whose post it knows deleted. Read for the worlds'
    /// marks: two nodes are compared on a reply only where they know the
    /// same deletes, and a deleted reply's words must show on no node
    /// that knows its delete.
    pub(crate) fn deletes_known(
        &self,
        community: &str,
    ) -> Result<Vec<(String, bool, Option<String>)>> {
        let conn = self.conn();
        let mut rows = conn.prepare_cached(
            "SELECT target, 0, id FROM community_records
              WHERE community = ?1 AND kind = 'delete' AND target IS NOT NULL
             UNION
             SELECT target, post, NULL FROM community_reply_tombstones WHERE community = ?1
             UNION
             SELECT thread, 1, NULL FROM community_placements
              WHERE community = ?1 AND gone_ms IS NOT NULL
             UNION
             SELECT target, 0, NULL FROM community_tombstones WHERE community = ?1
             ORDER BY 1, 3",
        )?;
        let known = rows
            .query_map(params![community], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(known)
    }

    /// How `community`'s discussion stands here, read without setting
    /// anything: its horizon once the node has started one (none inside:
    /// it lists from the start), the bytes of `owner`'s own replies,
    /// which give way to nothing, and the bytes of the replies that could
    /// give way to another record: all but hers and the ones above hers,
    /// which stay with them.
    ///
    /// The last is added up from the replies and who wrote them, every
    /// path up from one of hers walked. It reads none of the marks or
    /// totals the node's budget goes by, so the judge's "behind with
    /// something to give" doesn't rest on the figure it checks.
    pub(crate) fn discussion_stands(
        &self,
        community: &str,
        owner: &str,
    ) -> Result<(Option<Option<i64>>, u64, u64)> {
        let conn = self.conn();
        let horizon = conn
            .prepare_cached(
                "SELECT since_ms FROM community_discussion WHERE community = ?1 AND started",
            )?
            .query_row(params![community], |r| r.get::<_, Option<i64>>(0))
            .optional()?;
        let own: i64 = conn
            .prepare_cached(
                "SELECT COALESCE(SUM(bytes + text_bytes), 0) FROM community_replies
                 WHERE community = ?1 AND author = ?2",
            )?
            .query_row(params![community, owner], |r| r.get(0))?;
        let gives: i64 = conn
            .prepare_cached(
                "WITH RECURSIVE above(id) AS (
                     SELECT parent FROM community_replies
                     WHERE community = ?1 AND author = ?2 AND parent IS NOT NULL
                     UNION
                     SELECT r.parent FROM community_replies r JOIN above ON r.id = above.id
                     WHERE r.parent IS NOT NULL)
                 SELECT COALESCE(SUM(bytes + text_bytes), 0) FROM community_replies
                 WHERE community = ?1 AND author <> ?2
                   AND id NOT IN (SELECT id FROM above)",
            )?
            .query_row(params![community, owner], |r| r.get(0))?;
        Ok((horizon, own.max(0) as u64, gives.max(0) as u64))
    }

    /// The records that wait in the pending table: on the node, and in
    /// the community with the most.
    pub(crate) fn pending_stands(&self) -> Result<(u64, u64)> {
        let conn = self.conn();
        let (all, most): (i64, i64) = conn
            .prepare_cached(
                "SELECT COALESCE(SUM(n), 0), COALESCE(MAX(n), 0) FROM
                 (SELECT COUNT(*) AS n FROM community_pending GROUP BY community)",
            )?
            .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok((all.max(0) as u64, most.max(0) as u64))
    }

    /// How many rows this node has written of what left its discussions
    /// since it started, those taken since among them: more than before,
    /// and something went. None on a node that doesn't keep them.
    pub(crate) fn gone_so_far(&self) -> Option<i64> {
        self.conn()
            .prepare_cached("SELECT seq FROM temp.sqlite_sequence WHERE name = 'discussion_gone'")
            .ok()?
            .query_row([], |r| r.get(0))
            .ok()
    }

    /// What newcomers hold of `community`'s discussion, what waits with
    /// it, as the node's own total has it.
    pub(crate) fn newcomers_hold(&self, community: &str) -> Result<u64> {
        Ok(super::community_discussion::held(&self.conn(), community)?.newcomers_hold())
    }

    /// What went since the last call, in the order it went. Nothing from
    /// a node that doesn't keep it.
    pub(crate) fn take_gone(&self) -> Result<Vec<Gone>> {
        let conn = self.conn();
        let Ok(mut rows) = conn.prepare_cached(
            "SELECT community, kind, id, part, author, why, count, bytes, at_ms, taken_back,
                    made_for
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
                    taken_back: r.get(9)?,
                    made_for: r.get(10)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(rows);
        conn.execute("DELETE FROM temp.discussion_gone", [])?;
        Ok(gone)
    }
}
