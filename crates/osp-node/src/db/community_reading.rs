//! Reading a community's older discussion (ADR 0049, 6.4, with 6.0c, 6.0d
//! and 6.0h, as amended on 2026-12-29): what a node keeps about a thread
//! its owner opened, what it remembers of the replies it let go, and what
//! it tells her of a thread it doesn't hold whole.
//!
//! **Opening.** Jo's node lists replies dated after its horizon. When he
//! opens a thread, it asks a peer for the thread's records whatever their
//! date, a page at a time. `community_threads_read` keeps when he last
//! opened it, whose list its pages are read from and how far, and the
//! peers whose list of it was read to its end.
//!
//! **What counts as opened.** A reply dated at or before the horizon, in
//! a thread the owner opened: it's here only because he asked for it, by
//! the page or as the context of a newer reply. It's marked as it's
//! stored (`community_replies.opened`), and the mark stays while the
//! reply is held. A node with no horizon, a founder's, marks none.
//!
//! **Their room** (6.0d). Such replies take at most half of discussion's
//! side of the split. While room is free they may hold more. When room is
//! wanted, what's past that half goes first, the thread opened least
//! lately first and its oldest tips first, and never the owner's own. One
//! more of them that doesn't fit inside the half takes only the place of
//! another thread's: it never lets today's talk go, nor a copy. Tips in a
//! thread the owner opened go after those in threads he never opened, as
//! those in a thread he wrote in do (`community_discussion`).
//!
//! **What a node knows it let go** (the amendment, points 1 to 3). A node
//! can't know of replies no peer listed to it. It does know which replies
//! it held and let go for room, so it keeps an entry for each
//! (`community_replies_gone`): the reply's ID, its author, its thread, its
//! signed date and its part, all of which it checked while it held the
//! reply. An entry ends when the reply is held again or when a tombstone
//! is made for it under its author's identity, which only a delete that
//! identity signed makes. Triggers on the two tables do both, so no path
//! that stores a reply or makes a tombstone can leave one behind. Nothing
//! a peer says ends one, and no reading of a peer's list does.
//!
//! **Their bound.** Entries are counted in discussion's room at
//! [`GONE_BYTES`] each and take at most a tenth of discussion's half, in
//! two allocations kept apart: nine tenths of it for members' replies, a
//! tenth for newcomers'. The bound is kept in the transaction that writes
//! an entry. Past an allocation, threads fall back for that part one at a
//! time: the thread loses its entries of that part and is marked, and
//! takes no entry of that part afterwards. A flood of free identities'
//! reactions can fill the newcomers' allocation and touches nothing the
//! node knows of members' replies, in any thread.
//!
//! **What the owner is told** (6.0h, amended). Known missing replies: the
//! entries of a thread, less those a closure puts out at their date, which
//! stay and aren't counted while it does. Uncertain earlier history: the
//! thread began at or before the horizon. Uncertain for a part: that part
//! fell back. Nothing says a thread is complete.
//!
//! **The peers a thread remembers** (point 5): the last
//! [`PEERS_A_THREAD`] whose list of it was read to its end, 32 bytes
//! each in the thread's row, the one read longest ago first. Counted in
//! discussion's room, at most a hundredth of the half for a community,
//! past which the thread opened least lately forgets its peers. A peer
//! takes its bytes as an older reply of the thread takes its own, in the
//! transaction that writes it, so a full node stays inside its budget;
//! but no reply of the thread goes for one: looking for more of a thread
//! never costs it a reply. Where nothing else may go, the peer read
//! longest ago gives its place, and with none before it the new one isn't
//! remembered.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{
    ObjectId,
    community::{CommunityId, ThreadId},
    reply::ReplyFacts,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{
    Db,
    community_budget::{Admission, Admitted},
    community_discussion::{Part, Wants, held, make_room, tenth},
    community_threads,
};
use crate::community::Received;

/// The migration for stage 6.4.
///
/// `community_replies.opened`: the reply came because the owner opened
/// its thread (the module's "What counts as opened").
/// `community_discussion.opened`: the bytes of those, records and texts,
/// kept as the rows change. They're counted in `members` or `newcomers`
/// too.
///
/// `community_threads_read`: one row for a thread the owner opened, or
/// one this node let a reply of go for room. `opened_ms` is when she last
/// opened it, `let_go_ms` when a reply of it last went, `whole_ms` when a
/// peer's list of it was last read to its end with all it listed held
/// here. `peer`, `after` and `more`: whose list the pages are read from,
/// the last place read in it, and whether it goes on. `clean`: every
/// record that list named so far, from its start, is held here.
/// ([`MISSING_STEP`] makes the table again.)
pub(super) const READING_STEP: &str = "
    ALTER TABLE community_replies ADD COLUMN opened INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_discussion ADD COLUMN opened INTEGER NOT NULL DEFAULT 0;
    CREATE INDEX community_replies_opened
        ON community_replies (community, thread, published_ms, id) WHERE opened;
    CREATE TABLE community_threads_read (
        community TEXT NOT NULL,
        thread    TEXT NOT NULL,
        opened_ms INTEGER,
        let_go_ms INTEGER,
        whole_ms  INTEGER,
        peer      TEXT,
        after     INTEGER NOT NULL DEFAULT 0,
        more      INTEGER NOT NULL DEFAULT 0,
        clean     INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (community, thread)
    ) WITHOUT ROWID;
    CREATE INDEX community_threads_read_by_opened
        ON community_threads_read (community, opened_ms) WHERE opened_ms IS NOT NULL;

    CREATE TRIGGER community_discussion_opened_in AFTER INSERT ON community_replies
        WHEN NEW.opened
    BEGIN
        UPDATE community_discussion SET opened = opened + NEW.bytes + NEW.text_bytes
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_discussion_opened_out AFTER DELETE ON community_replies
        WHEN OLD.opened
    BEGIN
        UPDATE community_discussion SET opened = opened - OLD.bytes - OLD.text_bytes
         WHERE community = OLD.community;
    END;
    CREATE TRIGGER community_discussion_opened_changed
        AFTER UPDATE OF opened, text_bytes ON community_replies
        WHEN OLD.opened OR NEW.opened
    BEGIN
        UPDATE community_discussion
           SET opened = opened
                   - CASE WHEN OLD.opened THEN OLD.bytes + OLD.text_bytes ELSE 0 END
                   + CASE WHEN NEW.opened THEN NEW.bytes + NEW.text_bytes ELSE 0 END
         WHERE community = NEW.community;
    END;";

/// The migration for the amendment of 2026-12-29 (ADR 0049, "what a node
/// says of a thread it holds part of").
///
/// `community_threads_read` is made again with a number, `n`, for entries
/// to name: one row for a thread the owner opened, or one this node let a
/// reply of go for room. For each part, members' and newcomers':
/// `gone_*`, the entries the thread has; `*_went_ms`, when a reply of
/// that part last went for room; `*_fell_ms`, when the part fell back,
/// null while it hasn't. `back`: how many replies that went have been
/// held again, which only ever grows, so a look can say how many it
/// brought. `peers`: the peers whose list of the thread was read to its
/// end, 32 bytes each, the one read longest ago first.
///
/// **What a database from before carries over** (point 6). A thread of
/// which a reply went for room is carried over as fallen back for both
/// parts, whatever its row said of a list read whole since: the node
/// never kept which replies went. When the owner last opened it is kept,
/// and so is the place reached in a list left partway. `whole_ms` and
/// `clean` aren't. No entry is made and no peer remembered.
///
/// `community_replies_gone`: an entry for a reply let go for room. IDs as
/// their 32 bytes, the thread by its row's number: 146 bytes an entry on
/// disk, measured, where text IDs keyed by community took 584.
/// `community_discussion.gone_members` and `gone_newcomers`: the
/// community's entries of each part, by count; `peers_read`: the bytes of
/// the peers its threads remember. All three kept as the rows change.
///
/// The triggers on `community_replies` and `community_reply_tombstones`
/// end an entry: the reply is held again, or a tombstone is made for it
/// under its author's identity.
pub(super) const MISSING_STEP: &str = "
    ALTER TABLE community_threads_read RENAME TO community_threads_read_before;
    CREATE TABLE community_threads_read (
        n                 INTEGER PRIMARY KEY,
        community         TEXT NOT NULL,
        thread            TEXT NOT NULL,
        opened_ms         INTEGER,
        peer              TEXT,
        after             INTEGER NOT NULL DEFAULT 0,
        more              INTEGER NOT NULL DEFAULT 0,
        gone_members      INTEGER NOT NULL DEFAULT 0,
        gone_newcomers    INTEGER NOT NULL DEFAULT 0,
        members_went_ms   INTEGER,
        newcomers_went_ms INTEGER,
        members_fell_ms   INTEGER,
        newcomers_fell_ms INTEGER,
        back              INTEGER NOT NULL DEFAULT 0,
        peers             BLOB,
        UNIQUE (community, thread)
    );
    INSERT INTO community_threads_read
        (community, thread, opened_ms, peer, after, more,
         members_went_ms, newcomers_went_ms, members_fell_ms, newcomers_fell_ms)
    SELECT community, thread, opened_ms,
           CASE WHEN more THEN peer END, CASE WHEN more THEN after ELSE 0 END, more,
           let_go_ms, let_go_ms, let_go_ms, let_go_ms
    FROM community_threads_read_before ORDER BY community, thread;
    DROP TABLE community_threads_read_before;
    CREATE INDEX community_threads_read_by_opened
        ON community_threads_read (community, opened_ms) WHERE opened_ms IS NOT NULL;

    CREATE TABLE community_replies_gone (
        reply        BLOB NOT NULL PRIMARY KEY,
        thread       INTEGER NOT NULL,
        author       BLOB NOT NULL,
        published_ms INTEGER NOT NULL,
        gone_ms      INTEGER NOT NULL,
        newcomer     INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX community_replies_gone_by_thread ON community_replies_gone (thread);

    ALTER TABLE community_discussion ADD COLUMN gone_members INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_discussion ADD COLUMN gone_newcomers INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_discussion ADD COLUMN peers_read INTEGER NOT NULL DEFAULT 0;

    CREATE TRIGGER community_replies_gone_in AFTER INSERT ON community_replies_gone
    BEGIN
        INSERT OR IGNORE INTO community_discussion (community)
            SELECT community FROM community_threads_read WHERE n = NEW.thread;
        UPDATE community_threads_read
           SET gone_members = gone_members + (NOT NEW.newcomer),
               gone_newcomers = gone_newcomers + (NEW.newcomer <> 0)
         WHERE n = NEW.thread;
        UPDATE community_discussion
           SET gone_members = gone_members + (NOT NEW.newcomer),
               gone_newcomers = gone_newcomers + (NEW.newcomer <> 0)
         WHERE community = (SELECT community FROM community_threads_read WHERE n = NEW.thread);
    END;
    CREATE TRIGGER community_replies_gone_out AFTER DELETE ON community_replies_gone
    BEGIN
        UPDATE community_threads_read
           SET gone_members = gone_members - (NOT OLD.newcomer),
               gone_newcomers = gone_newcomers - (OLD.newcomer <> 0)
         WHERE n = OLD.thread;
        UPDATE community_discussion
           SET gone_members = gone_members - (NOT OLD.newcomer),
               gone_newcomers = gone_newcomers - (OLD.newcomer <> 0)
         WHERE community = (SELECT community FROM community_threads_read WHERE n = OLD.thread);
    END;
    CREATE TRIGGER community_replies_gone_fixed BEFORE UPDATE ON community_replies_gone
    BEGIN
        SELECT RAISE(ABORT, 'an entry for a reply let go is made and removed, never changed');
    END;

    CREATE TRIGGER community_replies_gone_back AFTER INSERT ON community_replies
    BEGIN
        UPDATE community_threads_read SET back = back + 1
         WHERE n = (SELECT thread FROM community_replies_gone WHERE reply = unhex(NEW.id));
        DELETE FROM community_replies_gone WHERE reply = unhex(NEW.id);
    END;
    CREATE TRIGGER community_replies_gone_taken_back
        AFTER INSERT ON community_reply_tombstones
    BEGIN
        DELETE FROM community_replies_gone
         WHERE reply = unhex(NEW.target) AND author = unhex(NEW.actor);
    END;

    CREATE TRIGGER community_threads_read_peers AFTER UPDATE OF peers ON community_threads_read
    BEGIN
        INSERT OR IGNORE INTO community_discussion (community) VALUES (NEW.community);
        UPDATE community_discussion
           SET peers_read = peers_read - COALESCE(length(OLD.peers), 0)
                          + COALESCE(length(NEW.peers), 0)
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_threads_read_out AFTER DELETE ON community_threads_read
    BEGIN
        UPDATE community_discussion
           SET peers_read = peers_read - COALESCE(length(OLD.peers), 0)
         WHERE community = OLD.community;
    END;
    CREATE TRIGGER community_threads_read_fixed
        BEFORE UPDATE OF n, community, thread ON community_threads_read
    BEGIN
        SELECT RAISE(ABORT, 'a thread keeps its number');
    END;";

/// What an entry for a reply let go is counted at in discussion's room,
/// in bytes: 146 on disk, measured (ADR 0049, the amendment's costs).
pub(crate) const GONE_BYTES: u64 = 160;

/// What a remembered peer takes: its endpoint's 32 bytes.
pub(crate) const PEER_BYTES: usize = 32;

/// The peers one thread remembers at most.
pub(crate) const PEERS_A_THREAD: usize = 16;

/// How many entries of `part` a community keeps at most, with `half`
/// discussion's half: all of them a tenth of the half, the newcomers' a
/// tenth of that and the members' the rest, each by itself (provisional).
pub(crate) fn gone_room(half: u64, part: Part) -> u64 {
    let all = tenth(half) / GONE_BYTES;
    match part {
        Part::Newcomers => tenth(all),
        Part::Members => all - tenth(all),
    }
}

/// What a community's remembered peers take at most, in bytes: a
/// hundredth of discussion's half (provisional).
pub(crate) fn peers_room(half: u64) -> u64 {
    half / 100
}

/// The columns of `community_threads_read` for `part`: its entries, when
/// one of its replies last went, when it fell back; and the same count in
/// `community_discussion`.
fn columns(part: Part) -> (&'static str, &'static str, &'static str) {
    match part {
        Part::Members => ("gone_members", "members_went_ms", "members_fell_ms"),
        Part::Newcomers => ("gone_newcomers", "newcomers_went_ms", "newcomers_fell_ms"),
    }
}

/// Whether a reply dated `published_ms` in `thread` counts as opened if
/// it's stored now: its thread is one the owner opened, and this node's
/// horizon is at or after its date.
pub(super) fn counts_as_opened(
    conn: &Connection,
    community: &str,
    thread: &str,
    published_ms: i64,
) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT 1 FROM community_threads_read t
             JOIN community_discussion d ON d.community = t.community
             WHERE t.community = ?1 AND t.thread = ?2 AND t.opened_ms IS NOT NULL
               AND d.since_ms IS NOT NULL AND ?3 <= d.since_ms",
        )?
        .query_row(params![community, thread, published_ms], |_| Ok(()))
        .optional()?
        .is_some())
}

/// The thread of the reply `r`, if `r` counts as opened there.
pub(super) fn opened_in(conn: &Connection, r: &ReplyFacts) -> Result<Option<String>> {
    let (community, thread) = (r.community.to_string(), r.thread.to_string());
    let opened = counts_as_opened(conn, &community, &thread, r.published_ms)?;
    Ok(opened.then_some(thread))
}

/// A reply this node held and let go for room, as it's remembered.
pub(super) struct WentForRoom<'a> {
    pub id: &'a str,
    pub thread: &'a str,
    pub author: &'a str,
    pub published_ms: i64,
    pub part: Part,
}

/// A reply of `part` in `thread` went for room at `now`: the thread's row
/// says so, and never an earlier time than it had, if this node's clock was
/// set back. Its number, and when that part of it fell back.
pub(super) fn note_went(
    tx: &Transaction,
    community: &str,
    thread: &str,
    part: Part,
    now: i64,
) -> Result<(i64, Option<i64>)> {
    let (_, went_ms, fell_ms) = columns(part);
    Ok(tx
        .prepare_cached(&format!(
            "INSERT INTO community_threads_read (community, thread, {went_ms})
             VALUES (?1, ?2, ?3)
             ON CONFLICT (community, thread) DO UPDATE
             SET {went_ms} = MAX(COALESCE({went_ms}, excluded.{went_ms}), excluded.{went_ms})
             RETURNING n, {fell_ms}"
        ))?
        .query_row(params![community, thread, now], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?)
}

/// This node let the reply `went` go for room at `now`: it keeps an entry
/// for it, in the caller's transaction, and keeps the entries of its part
/// inside their allocation of `half`, discussion's half. A reply of a
/// part that fell back in its thread leaves none. Whether an entry for it
/// is there afterwards.
///
/// What it costs is bounded by the entry, and past the allocation by the
/// community's threads that have entries of that part, which the
/// allocation bounds: one read of their rows for each thread that falls
/// back, and one fallen-back thread makes room for as many more replies
/// as it had entries.
pub(super) fn note_let_go(
    tx: &Transaction,
    community: &str,
    went: &WentForRoom,
    half: u64,
    now: i64,
) -> Result<bool> {
    let (n, fell) = note_went(tx, community, went.thread, went.part, now)?;
    if fell.is_some() {
        return Ok(false);
    }
    tx.prepare_cached(
        "INSERT OR IGNORE INTO community_replies_gone
             (reply, thread, author, published_ms, gone_ms, newcomer)
         VALUES (unhex(?1), ?2, unhex(?3), ?4, ?5, ?6)",
    )?
    .execute(params![
        went.id,
        n,
        went.author,
        went.published_ms,
        now,
        went.part == Part::Newcomers
    ])?;
    bound_gone(tx, community, went.part, half, now)?;
    Ok(tx
        .prepare_cached("SELECT 1 FROM community_replies_gone WHERE reply = unhex(?1)")?
        .query_row(params![went.id], |_| Ok(()))
        .optional()?
        .is_some())
}

/// How many entries `community` holds, of both parts: the count its
/// discussion's row keeps.
pub(super) fn entries(tx: &Transaction, community: &str) -> Result<u64> {
    let held: Option<i64> = tx
        .prepare_cached(
            "SELECT gone_members + gone_newcomers FROM community_discussion WHERE community = ?1",
        )?
        .query_row(params![community], |r| r.get(0))
        .optional()?;
    Ok(held.unwrap_or(0).max(0) as u64)
}

/// Keeps `community`'s entries of `part` inside their allocation of
/// `half`: past it, threads fall back for that part one at a time until
/// they fit (point 3). The threads the owner neither opened nor wrote in
/// first, then those she wrote in, then those she opened, the one opened
/// least lately first; inside each, the thread whose last reply of that
/// part went longest ago. Returns how many fell back.
pub(super) fn bound_gone(
    tx: &Transaction,
    community: &str,
    part: Part,
    half: u64,
    now: i64,
) -> Result<usize> {
    let (gone, went_ms, fell_ms) = columns(part);
    let room = gone_room(half, part);
    let mut fell = 0;
    loop {
        let held: i64 = tx
            .prepare_cached(&format!(
                "SELECT {gone} FROM community_discussion WHERE community = ?1"
            ))?
            .query_row(params![community], |r| r.get(0))
            .optional()?
            .unwrap_or(0);
        if held.max(0) as u64 <= room {
            break;
        }
        let next: Option<i64> = tx
            .prepare_cached(&format!(
                "SELECT t.n FROM community_threads_read t
                 WHERE t.community = ?1 AND t.{gone} > 0
                 ORDER BY CASE
                            WHEN t.opened_ms IS NOT NULL THEN 2
                            WHEN EXISTS (SELECT 1 FROM community_replies mine
                                             INDEXED BY community_replies_by_thread
                                         WHERE mine.community = t.community
                                           AND mine.thread = t.thread AND mine.own) THEN 1
                            ELSE 0
                          END,
                          t.opened_ms, t.{went_ms}, t.n
                 LIMIT 1"
            ))?
            .query_row(params![community], |r| r.get(0))
            .optional()?;
        let Some(n) = next else {
            break;
        };
        tx.prepare_cached(
            "DELETE FROM community_replies_gone WHERE thread = ?1 AND newcomer = ?2",
        )?
        .execute(params![n, part == Part::Newcomers])?;
        tx.prepare_cached(&format!(
            "UPDATE community_threads_read SET {fell_ms} = ?2 WHERE n = ?1"
        ))?
        .execute(params![n, now])?;
        fell += 1;
    }
    Ok(fell)
}

/// Keeps what `community`'s threads remember of the peers they were read
/// from inside a hundredth of `half`, with `coming` bytes more: past it,
/// the thread opened least lately forgets its peers first (point 5), and
/// `spared` none. Returns how many threads forgot.
pub(super) fn bound_peers(
    tx: &Transaction,
    community: &str,
    half: u64,
    coming: u64,
    spared: Option<&str>,
) -> Result<usize> {
    let room = peers_room(half);
    let mut forgot = 0;
    while held(tx, community)?.peers_read + coming > room {
        let changed = tx
            .prepare_cached(
                "UPDATE community_threads_read SET peers = NULL
                 WHERE n = (SELECT n FROM community_threads_read
                            WHERE community = ?1 AND peers IS NOT NULL AND thread IS NOT ?2
                            ORDER BY opened_ms, n LIMIT 1)",
            )?
            .execute(params![community, spared])?;
        if changed == 0 {
            break;
        }
        forgot += 1;
    }
    Ok(forgot)
}

/// Everything kept about reading `community`'s threads goes, with its
/// records: the entries first, while their threads' rows are there to
/// say whose they are.
pub(super) fn forget(tx: &Transaction, community: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM community_replies_gone
         WHERE thread IN (SELECT n FROM community_threads_read WHERE community = ?1)",
        params![community],
    )?;
    tx.execute(
        "DELETE FROM community_threads_read WHERE community = ?1",
        params![community],
    )?;
    super::community_lists::forget(tx, community)
}

/// The threads of `community` that hold replies counted as opened, the
/// one opened least lately first, without `except`.
pub(super) fn opened_least_lately(
    tx: &Transaction,
    community: &str,
    except: Option<&str>,
) -> Result<Vec<String>> {
    let threads = tx
        .prepare_cached(
            "SELECT t.thread FROM community_threads_read t
             WHERE t.community = ?1 AND t.opened_ms IS NOT NULL AND t.thread IS NOT ?2
               AND EXISTS (SELECT 1 FROM community_replies r INDEXED BY community_replies_opened
                           WHERE r.community = t.community AND r.thread = t.thread AND r.opened)
             ORDER BY t.opened_ms, t.thread",
        )?
        .query_map(params![community, except], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(threads)
}

/// The oldest reply counted as opened in `thread` that the node holds no
/// reply to, and that isn't `owner`'s, nor `under`: the reply that one
/// coming in is under.
pub(super) fn oldest_opened_tip(
    tx: &Transaction,
    community: &str,
    thread: &str,
    owner: &str,
    under: Option<&str>,
) -> Result<Option<String>> {
    Ok(tx
        .prepare_cached(
            "SELECT r.id FROM community_replies r INDEXED BY community_replies_opened
             WHERE r.community = ?1 AND r.thread = ?2 AND r.opened AND r.author <> ?3
               AND r.id IS NOT ?4
               AND NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id)
             ORDER BY r.published_ms, r.id LIMIT 1",
        )?
        .query_row(params![community, thread, owner, under], |r| r.get(0))
        .optional()?)
}

/// What a node keeps about a thread its owner opened, or let part of go.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ThreadRead {
    /// When the owner last opened it.
    pub opened_ms: Option<i64>,
    /// Whose list its pages are read from.
    pub peer: Option<EndpointId>,
    /// The last place read in that list.
    pub after: u64,
    /// That list goes on.
    pub more: bool,
    /// The entries it has: members' replies that went for room and
    /// aren't back, whether or not a closure hides them now.
    pub gone_members: u64,
    /// The same of newcomers' replies.
    pub gone_newcomers: u64,
    /// When members' replies of it fell back: some went for room, and
    /// the node no longer knows which.
    pub members_fell_ms: Option<i64>,
    /// The same of newcomers' replies.
    pub newcomers_fell_ms: Option<i64>,
    /// How many replies that went for room have been held again. It only
    /// grows.
    pub back: u64,
    /// The peers whose list of it was read to its end, the one read
    /// longest ago first.
    pub peers: Vec<EndpointId>,
}

/// The peers a thread's row remembers.
fn peers_of(blob: Option<Vec<u8>>) -> Vec<EndpointId> {
    blob.unwrap_or_default()
        .as_chunks::<PEER_BYTES>()
        .0
        .iter()
        .filter_map(|c| EndpointId::from_bytes(c).ok())
        .collect()
}

impl Db {
    /// The owner opened `thread` of `community` at `now`.
    pub(crate) fn thread_opened(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
        now: i64,
    ) -> Result<()> {
        self.conn()
            .prepare_cached(
                "INSERT INTO community_threads_read (community, thread, opened_ms)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT (community, thread) DO UPDATE SET opened_ms = excluded.opened_ms",
            )?
            .execute(params![community.to_string(), thread.to_string(), now])?;
        Ok(())
    }

    /// What this node keeps about reading `thread` of `community`.
    pub(crate) fn thread_read(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
    ) -> Result<ThreadRead> {
        let row = self
            .conn()
            .prepare_cached(
                "SELECT opened_ms, peer, after, more, gone_members, gone_newcomers,
                        members_fell_ms, newcomers_fell_ms, back, peers
                 FROM community_threads_read WHERE community = ?1 AND thread = ?2",
            )?
            .query_row(params![community.to_string(), thread.to_string()], |r| {
                let n =
                    |i: usize| -> rusqlite::Result<u64> { Ok(r.get::<_, i64>(i)?.max(0) as u64) };
                Ok((
                    ThreadRead {
                        opened_ms: r.get(0)?,
                        peer: None,
                        after: n(2)?,
                        more: r.get(3)?,
                        gone_members: n(4)?,
                        gone_newcomers: n(5)?,
                        members_fell_ms: r.get(6)?,
                        newcomers_fell_ms: r.get(7)?,
                        back: n(8)?,
                        peers: peers_of(r.get(9)?),
                    },
                    r.get::<_, Option<String>>(1)?,
                ))
            })
            .optional()?;
        let Some((mut read, peer)) = row else {
            return Ok(ThreadRead::default());
        };
        read.peer = peer.map(|p| p.parse()).transpose()?;
        Ok(read)
    }

    /// How many replies of `thread` this node knows are missing: those it
    /// let go for room that aren't back and that their authors didn't
    /// take back, less the ones the thread's closures put out at their
    /// date, as the node holds the chain now (point 2). Such an entry
    /// stays, and counts again if the chain comes to let its date in.
    ///
    /// Read as the thread is shown: the thread's entries and its chain,
    /// nothing of the community's.
    pub(crate) fn thread_missing(&self, community: &CommunityId, thread: &ThreadId) -> Result<u64> {
        let conn = self.conn();
        let dates: Vec<i64> = conn
            .prepare_cached(
                "SELECT g.published_ms FROM community_threads_read t
                 CROSS JOIN community_replies_gone g ON g.thread = t.n
                 WHERE t.community = ?1 AND t.thread = ?2",
            )?
            .query_map(params![community.to_string(), thread.to_string()], |r| {
                r.get(0)
            })?
            .collect::<rusqlite::Result<_>>()?;
        if dates.is_empty() {
            return Ok(0);
        }
        community_threads::not_closed_out(&conn, community, thread, &dates)
    }

    /// How many replies of `thread` are here because the owner asked for
    /// them: the older replies her looks found, as far as they're still
    /// held.
    pub(crate) fn thread_found(&self, community: &CommunityId, thread: &ThreadId) -> Result<u64> {
        let found: i64 = self
            .conn()
            .prepare_cached(
                "SELECT COUNT(*) FROM community_replies INDEXED BY community_replies_opened
                 WHERE community = ?1 AND thread = ?2 AND opened",
            )?
            .query_row(params![community.to_string(), thread.to_string()], |r| {
                r.get(0)
            })?;
        Ok(found.max(0) as u64)
    }

    /// How many replies of `thread` this node holds.
    pub(crate) fn thread_replies_held(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
    ) -> Result<u64> {
        let held: i64 = self
            .conn()
            .prepare_cached(
                "SELECT COUNT(*) FROM community_replies INDEXED BY community_replies_by_thread
                 WHERE community = ?1 AND thread = ?2",
            )?
            .query_row(params![community.to_string(), thread.to_string()], |r| {
                r.get(0)
            })?;
        Ok(held.max(0) as u64)
    }

    /// `peer`'s list of `thread` was read up to a place, and goes on or
    /// not (`read`). A list read to its end is remembered: the thread
    /// keeps the last [`PEERS_A_THREAD`] such peers, this one now the
    /// latest, inside the community's hundredth of discussion's half.
    ///
    /// A peer more takes [`PEER_BYTES`], in the room `admission` has for
    /// discussion, as an older reply of the thread takes its own and
    /// never in place of a reply of the thread (the module's "The peers a
    /// thread remembers"). `Stored` with what went
    /// for it, or `Had` if the thread takes no more than before. Without
    /// `admission` no room is known, and it isn't remembered.
    ///
    /// Nothing here says what the list held: no reading of a peer's list
    /// ends an entry, or says a thread is whole (the amendment, point 2).
    pub(crate) fn thread_page_read(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
        peer: &EndpointId,
        (after, more): (u64, bool),
        admission: Option<&Admission>,
        now: i64,
    ) -> Result<Admitted> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, t) = (community.to_string(), thread.to_string());
        let mut read = Admitted {
            received: Received::Had,
            freed: Vec::new(),
            talk: Vec::new(),
            copies: Vec::new(),
        };
        let was: Option<Option<Vec<u8>>> = tx
            .prepare_cached(
                "SELECT peers FROM community_threads_read
                 WHERE community = ?1 AND thread = ?2 AND opened_ms IS NOT NULL",
            )?
            .query_row(params![c, t], |r| r.get(0))
            .optional()?;
        let Some(was) = was else {
            return Ok(read);
        };
        tx.prepare_cached(
            "UPDATE community_threads_read SET peer = ?3, after = ?4, more = ?5
             WHERE community = ?1 AND thread = ?2",
        )?
        .execute(params![
            c,
            t,
            peer.to_string(),
            i64::try_from(after).unwrap_or(i64::MAX),
            more
        ])?;
        if !more
            && let Some(admission) = admission
            && let Some(room) = &admission.discussion
        {
            const ONE: u64 = PEER_BYTES as u64;
            let mut peers = peers_of(was);
            let had = peers.len();
            peers.retain(|p| p != peer);
            peers.push(*peer);
            peers.drain(..peers.len().saturating_sub(PEERS_A_THREAD));
            // Inside the hundredth first: the other threads forget theirs,
            // and then this one has what they leave.
            let coming = (peers.len() - had) as u64 * ONE;
            let forgot = bound_peers(&tx, &c, room.half, coming, Some(&t))?;
            let others = held(&tx, &c)?.peers_read - had as u64 * ONE;
            let most = peers_room(room.half).saturating_sub(others) / ONE;
            peers.drain(..peers.len().saturating_sub(most as usize));
            // One more than before, and no other thread's in its place.
            if peers.len() > had && forgot == 0 {
                let wants = Wants {
                    older: Some(&t),
                    spared: Some(&t),
                    ..Wants::of(Part::Members, "", ONE)
                };
                match make_room(
                    &tx,
                    community,
                    &wants,
                    room,
                    admission.owner.as_deref(),
                    now,
                )? {
                    Some(went) => {
                        read.received = Received::Stored { woke: 0 };
                        read.freed = went.records;
                        read.copies = went.copies;
                    }
                    None => {
                        peers.remove(0);
                    }
                }
            }
            let blob: Vec<u8> = peers.iter().flat_map(|p| *p.as_bytes()).collect();
            tx.prepare_cached(
                "UPDATE community_threads_read SET peers = ?3
                 WHERE community = ?1 AND thread = ?2",
            )?
            .execute(params![c, t, (!blob.is_empty()).then_some(blob)])?;
        }
        tx.commit()?;
        Ok(read)
    }

    /// The date of the first placement this node holds of `thread` in
    /// `community`: when the thread began, as far as it knows.
    pub(crate) fn thread_began(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
    ) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT MIN(published_ms) FROM community_placements
                 WHERE community = ?1 AND thread = ?2",
            )?
            .query_row(params![community.to_string(), thread.to_string()], |r| {
                r.get(0)
            })?)
    }

    /// Whether this node holds `reply` in `thread`, taken back by its author
    /// or not.
    pub(crate) fn reply_in(&self, thread: &ThreadId, reply: &ObjectId) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM community_replies WHERE id = ?1 AND thread = ?2)",
            )?
            .query_row(params![reply.to_string(), thread.to_string()], |r| r.get(0))?)
    }

    /// Whether `reply`, one of `thread`, came and waits for what it names to
    /// be checked.
    pub(crate) fn reply_waits_in(&self, thread: &ThreadId, reply: &ObjectId) -> Result<bool> {
        Ok(self
            .waiting_reply(reply)?
            .is_some_and(|facts| facts.thread == *thread))
    }

    /// Who wrote `reply`, if it's stored here or waits.
    pub(crate) fn community_author_of(&self, reply: &ObjectId) -> Result<Option<iroh::PublicKey>> {
        Ok(match self.community_record_actor(reply)? {
            Some(author) => Some(author),
            None => self.waiting_reply(reply)?.map(|facts| facts.author),
        })
    }

    fn waiting_reply(&self, reply: &ObjectId) -> Result<Option<ReplyFacts>> {
        let signed: Option<String> = self
            .conn()
            .prepare_cached("SELECT signed FROM community_pending WHERE id = ?1")?
            .query_row(params![reply.to_string()], |r| r.get(0))
            .optional()?;
        let Some(signed) = signed else {
            return Ok(None);
        };
        let record = super::community_writer::parsed(&signed)?;
        Ok(ReplyFacts::of(*reply, &record))
    }

    /// `community`'s horizon, if this node has listed its discussion:
    /// the date it keeps replies after, or none inside for a node that
    /// lists from the start. Unlike `discussion_since`, sets nothing.
    pub(crate) fn discussion_started(
        &self,
        community: &CommunityId,
    ) -> Result<Option<Option<i64>>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT since_ms FROM community_discussion WHERE community = ?1 AND started",
            )?
            .query_row(params![community.to_string()], |r| r.get(0))
            .optional()?)
    }

    /// Makes `since_ms` `community`'s horizon, as a node that first
    /// listed its discussion 30 days after that date has it. For tests.
    #[cfg(any(test, feature = "community-fixtures"))]
    pub(crate) fn set_discussion_since(
        &self,
        community: &CommunityId,
        since_ms: i64,
    ) -> Result<()> {
        self.conn()
            .prepare_cached(
                "INSERT INTO community_discussion (community, started, since_ms)
                 VALUES (?1, 1, ?2)
                 ON CONFLICT (community) DO UPDATE SET started = 1, since_ms = excluded.since_ms",
            )?
            .execute(params![community.to_string(), since_ms])?;
        Ok(())
    }

    /// Whether this node listed `community`'s discussion from the start,
    /// as a founder's does, and lack of room has since given it a
    /// horizon (6.0h: "it no longer fits").
    pub(crate) fn discussion_no_longer_fits(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT 1 FROM community_discussion
                 WHERE community = ?1 AND pushed_from_ms = 0 AND since_ms IS NOT NULL",
            )?
            .query_row(params![community.to_string()], |_| Ok(()))
            .optional()?
            .is_some())
    }
}

#[cfg(test)]
pub(in crate::db) mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        BlobHash, ObjectId, SignedObject,
        closing::ThreadClosure,
        community::{CommunityBody, thread_id},
    };

    use super::*;
    use crate::db::BlobHold;
    use crate::db::community_discussion::tests::{founding, room, since, size, taken};
    use crate::db::community_discussion::{Discussion, DiscussionRoom, opened_room};
    use crate::db::community_placements::tests::{
        HOUR, at, held, place, post, take_placed, world, writer,
    };
    use crate::db::community_replies::tests::{
        Said, Talk, declare, from_peer, hear, hear_with, key_of_peer, listening, say, take_back,
        talk,
    };
    use crate::db::community_walk::tests::sign_at;

    /// A second thread in Gardeners: Bob's `title`, placed on day 2.
    pub(in crate::db) fn another(t: &Talk, db: &Db, title: &str) -> Talk {
        let post = post(&t.w.bob, title, at(2));
        let placed = place(&t.w.bob, t.w.c, &post, writer(), None, at(2));
        take_placed(db, &placed, &post, at(2) + HOUR).unwrap();
        Talk {
            w: world(),
            thread: thread_id(&t.w.c, &post.id()),
            post,
            placed,
        }
    }

    fn opened(db: &Db, t: &Talk) -> u64 {
        db.discussion_bytes(&t.w.c).unwrap().opened
    }

    /// 6.4: what counts as opened. Jo's node keeps replies since day 4.
    /// He opened the thread under Bob's tomatoes and not the one under
    /// his beans.
    ///
    /// - A reply of day 3 under the tomatoes counts as opened, and its
    ///   bytes with it. One of day 6 there doesn't: his node lists it
    ///   anyway.
    /// - A reply of day 3 under the beans doesn't: it came as the context
    ///   of a newer one.
    /// - Kim takes her old reply back: its text goes, and its bytes among
    ///   the opened with it.
    /// - A founder's node has no horizon, and marks none.
    #[test]
    fn an_older_reply_counts_as_opened_only_in_a_thread_the_owner_opened() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let beans = another(&t, &db, "Beans");
        let (c, kim, jo) = (t.w.c, &t.w.kim, &t.w.jo);
        let (kim_s, jo_s) = (declare(kim, &t, at(1)), declare(jo, &t, at(1)));
        let now = at(34);
        assert_eq!(db.discussion_started(&c).unwrap(), None);
        assert_eq!(
            db.discussion_since(&c, &jo.public(), now).unwrap(),
            Some(at(4))
        );
        assert_eq!(db.discussion_started(&c).unwrap(), Some(Some(at(4))));
        db.thread_opened(&c, &t.thread, now).unwrap();

        let old = say(kim, &t, None, &kim_s, founding(), "Lovely tomatoes", at(3));
        let new = say(jo, &t, Some(&old), &jo_s, founding(), "Still are", at(6));
        let context = say(kim, &beans, None, &kim_s, founding(), "And beans", at(3));
        hear_with(&db, &old, &kim_s, now).unwrap();
        hear_with(&db, &new, &jo_s, now).unwrap();
        hear(&db, &context, now).unwrap();
        let marked = |db: &Db, said: &Said| -> bool {
            db.conn()
                .query_row(
                    "SELECT opened FROM community_replies WHERE id = ?1",
                    params![said.0.id().to_string()],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert!(marked(&db, &old) && !marked(&db, &new) && !marked(&db, &context));
        assert_eq!(opened(&db, &t), size(&old));

        // Taken back: the text goes from the count too.
        let back = take_back(kim, &t, &old, at(7));
        db.receive_community(&back, Some(key_of_peer()), now, |o| o.verify())
            .unwrap();
        assert_eq!(opened(&db, &t), size(&old) - old.1.bytes() as u64);

        // A founder's node: no horizon, nothing marked.
        let (_dir2, alices) = listening(&t);
        assert_eq!(
            alices
                .discussion_since(&c, &t.w.alice.public(), now)
                .unwrap(),
            None
        );
        alices.thread_opened(&c, &t.thread, now).unwrap();
        hear_with(&alices, &old, &kim_s, now).unwrap();
        assert!(!marked(&alices, &old));
        assert_eq!(opened(&alices, &t), 0);
    }

    /// 6.0d: older replies the owner opened take at most half of
    /// discussion's room, the thread opened least lately going first.
    /// Jo's node keeps replies since day 4. He opened the thread under
    /// the tomatoes first and the one under the beans after it, and never
    /// the one under the carrots.
    #[test]
    fn opened_replies_keep_to_their_half_and_the_thread_opened_least_lately_goes_first() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let beans = another(&t, &db, "Beans");
        let carrots = another(&t, &db, "Carrots");
        let (c, kim, jo) = (t.w.c, &t.w.kim, &t.w.jo);
        let (kim_s, jo_s) = (declare(kim, &t, at(1)), declare(jo, &t, at(1)));
        let now = at(34);
        assert_eq!(
            db.discussion_since(&c, &t.w.jimmy.public(), now).unwrap(),
            Some(at(4))
        );
        db.thread_opened(&c, &t.thread, now - 2 * HOUR).unwrap();
        db.thread_opened(&c, &beans.thread, now - HOUR).unwrap();
        // Every text is as long as the others, so every reply is.
        let word = |by, s, of: &Talk, n: i64, at_ms: i64| {
            say(by, of, None, s, founding(), &format!("Row {n}"), at_ms)
        };
        let a1 = word(kim, &kim_s, &t, 1, at(3));
        let a2 = word(kim, &kim_s, &t, 2, at(3) + HOUR);
        let a3 = word(kim, &kim_s, &t, 3, at(3) + 2 * HOUR);
        let a9 = word(jo, &jo_s, &t, 9, at(7));
        let b1 = word(kim, &kim_s, &beans, 4, at(3) + 3 * HOUR);
        let b2 = word(kim, &kim_s, &beans, 5, at(3) + 4 * HOUR);
        let b3 = word(kim, &kim_s, &beans, 6, at(3) + 5 * HOUR);
        let b4 = word(kim, &kim_s, &beans, 7, at(3) + 6 * HOUR);
        let c1 = word(jo, &jo_s, &carrots, 1, at(6));
        let c2 = word(jo, &jo_s, &carrots, 2, at(6) + HOUR);
        let c3 = word(jo, &jo_s, &carrots, 3, at(8));
        let c4 = word(jo, &jo_s, &carrots, 4, at(8) + HOUR);
        let one = size(&a1);
        for said in [&a2, &a3, &a9, &b1, &b2, &b3, &b4, &c1, &c2, &c3, &c4] {
            assert_eq!(size(said), one);
        }

        // With room free, all of them come.
        hear_with(&db, &a1, &kim_s, now).unwrap();
        hear_with(&db, &c1, &jo_s, now).unwrap();
        for said in [&a2, &a3, &a9, &c2] {
            hear(&db, said, now).unwrap();
        }
        for said in [&a1, &a2, &a3, &a9, &c1, &c2] {
            assert!(held(&db, &said.0));
        }
        assert_eq!(opened(&db, &t), 3 * one);
        assert_eq!(db.thread_read(&c, &t.thread).unwrap().gone_members, 0);

        // Nothing free, and the opened have room for three. A fourth,
        // under the beans, takes the place of the oldest under the
        // tomatoes, and a fifth of the next. Today's talk stays, and so
        // does the horizon.
        // (Nothing but the room of the entry a reply that goes leaves.)
        let three = room(2 * (3 * one + 8), GONE_BYTES);
        assert!(taken(&db, &b1, three, now));
        assert!(!held(&db, &a1.0) && held(&db, &a2.0) && held(&db, &a3.0));
        assert!(taken(&db, &b2, three, now));
        assert!(!held(&db, &a2.0) && held(&db, &a3.0));
        assert!(held(&db, &b1.0) && held(&db, &b2.0));
        assert!(held(&db, &a9.0) && held(&db, &c1.0) && held(&db, &c2.0));
        assert_eq!(since(&db, &t), Some(at(4)));
        assert!(db.discussion_pushed(&c).unwrap().is_none());
        assert_eq!(opened(&db, &t), 3 * one);
        // The two that went are known missing under the tomatoes.
        let read = db.thread_read(&c, &t.thread).unwrap();
        assert_eq!(
            (read.opened_ms, read.gone_members),
            (Some(now - 2 * HOUR), 2)
        );
        assert_eq!(db.thread_missing(&c, &t.thread).unwrap(), 2);

        // A sixth takes the last under the tomatoes. A seventh finds none
        // but the beans' own, and isn't taken: it lets nothing of today's
        // talk go.
        assert!(taken(&db, &b3, three, now));
        assert!(!held(&db, &a3.0));
        assert!(!taken(&db, &b4, three, now));
        assert!(held(&db, &b1.0) && held(&db, &b2.0) && held(&db, &b3.0));
        assert!(held(&db, &a9.0) && held(&db, &c1.0) && held(&db, &c2.0));
        assert_eq!(since(&db, &t), Some(at(4)));

        // The owner gives the community less: the opened have room for
        // two. A new reply under the carrots takes the place of the
        // oldest opened, and not of a newer reply.
        let two = room(2 * (2 * one + 8), GONE_BYTES);
        assert!(taken(&db, &c3, two, now));
        assert!(!held(&db, &b1.0) && held(&db, &b2.0) && held(&db, &b3.0));
        assert!(held(&db, &c1.0) && held(&db, &c2.0) && held(&db, &a9.0));
        assert_eq!(since(&db, &t), Some(at(4)));

        // Inside their half they stay. The next new reply takes the place
        // of the oldest tip in a thread Jo never opened, the carrots' of
        // day 6, though the beans' are days older. The horizon moves to
        // it.
        assert!(taken(&db, &c4, two, now));
        assert!(!held(&db, &c1.0) && held(&db, &c2.0));
        assert!(held(&db, &b2.0) && held(&db, &b3.0) && held(&db, &a9.0));
        assert_eq!(since(&db, &t), Some(at(6)));
        assert!(db.discussion_pushed(&c).unwrap().is_some());

        // The budget asks discussion for room (6.0d): the opened past
        // their half first.
        let asked = Discussion {
            owner: None,
            half: 2 * one,
            now,
        };
        let gave = db.ask_for_room(&asked, &c, 1, false).unwrap().unwrap();
        // Its bytes less its entry's, and more by the entries of the
        // threads that fall back in so small a half.
        assert!(gave.removed >= one - GONE_BYTES, "{}", gave.removed);
        assert!(!held(&db, &b2.0) && held(&db, &b3.0) && held(&db, &c2.0));
    }

    const MINUTE: i64 = 60 * 1000;

    /// `n` replies by `by` at the top of `of`, a minute apart from `from`.
    fn rows(by: &SecretKey, d: &SignedObject, of: &Talk, n: usize, from: i64) -> Vec<Said> {
        (0..n)
            .map(|i| {
                let text = format!("Row {i}");
                say(by, of, None, d, founding(), &text, from + i as i64 * MINUTE)
            })
            .collect()
    }

    /// Discussion gives up `need` bytes on a node whose half is `half`
    /// and whose owner is `owner`.
    fn gives(db: &Db, t: &Talk, owner: Option<&SecretKey>, half: u64, need: u64, now: i64) -> u64 {
        let owner = owner.map(|k| k.public().to_string());
        let asked = Discussion {
            owner: owner.as_deref(),
            half,
            now,
        };
        db.ask_for_room(&asked, &t.w.c, need, false)
            .unwrap()
            .map_or(0, |g| g.removed)
    }

    /// What the budget's gate gives a peer: `room`, on `owner`'s node.
    fn given(room: DiscussionRoom, owner: Option<&SecretKey>) -> Admission {
        Admission {
            discussion: Some(room),
            owner: owner.map(|k| k.public().to_string()),
            ..Admission::default()
        }
    }

    /// `peer`'s list of the thread was read to its end, on a node with
    /// room to spare.
    fn read_whole(db: &Db, t: &Talk, peer: &EndpointId, now: i64) {
        let spare = given(room(u64::MAX, u64::MAX), None);
        let read = db
            .thread_page_read(&t.w.c, &t.thread, peer, (40, false), Some(&spare), now)
            .unwrap();
        assert!(read.freed.is_empty() && read.copies.is_empty(), "{read:?}");
    }

    /// A half whose tenth holds 100 entries: 90 of members' replies and
    /// 10 of newcomers'.
    const HALF_OF_100: u64 = 100 * 10 * GONE_BYTES;

    /// The entries this node keeps: each reply's ID, its author, its
    /// thread and whether it was a newcomer's, sorted.
    fn entries(db: &Db) -> Vec<(String, String, String, bool)> {
        let conn = db.conn();
        let mut stmt = conn
            .prepare(
                "SELECT lower(hex(g.reply)), lower(hex(g.author)), t.thread, g.newcomer
                 FROM community_replies_gone g JOIN community_threads_read t ON t.n = g.thread
                 ORDER BY 1",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn missing(db: &Db, t: &Talk) -> u64 {
        // The kept totals are checked against the rows on the way.
        db.discussion_bytes(&t.w.c).unwrap();
        db.thread_missing(&t.w.c, &t.thread).unwrap()
    }

    /// The amendment's regression (ADR 0049, 6.0h, amended 2026-12-29):
    /// Jan's thread in the exploratory round's little-room copy. Her node
    /// held all 48 replies of a thread and let 31 go for room. She opened
    /// it, and her node read to its end the list of a peer that held 17:
    /// everything that list named was held, and the node stopped saying
    /// anything was missing.
    ///
    /// A node knows what it let go itself. The 31 are known missing
    /// after the list is read, whatever it held, and after a second
    /// peer's.
    #[test]
    fn replies_a_node_let_go_stay_known_missing_whatever_a_peers_list_held() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim) = (t.w.c, &t.w.kim);
        let kim_s = declare(kim, &t, at(1));
        let said = rows(kim, &kim_s, &t, 48, at(3));
        let now = at(9);
        hear_with(&db, &said[0], &kim_s, now).unwrap();
        for r in &said[1..] {
            hear(&db, r, now).unwrap();
        }
        assert_eq!(db.thread_replies_held(&c, &t.thread).unwrap(), 48);
        assert_eq!(missing(&db, &t), 0);

        // The 31 oldest go for room: each makes its bytes, less its
        // entry's.
        let need: u64 = said[..31].iter().map(|r| size(r) - GONE_BYTES).sum();
        assert_eq!(gives(&db, &t, None, HALF_OF_100, need, now), need);
        assert_eq!(db.thread_replies_held(&c, &t.thread).unwrap(), 17);
        assert_eq!(missing(&db, &t), 31);
        let read = db.thread_read(&c, &t.thread).unwrap();
        assert_eq!((read.gone_members, read.gone_newcomers), (31, 0));
        assert_eq!((read.members_fell_ms, read.newcomers_fell_ms), (None, None));

        // Jan opens the thread. Lee's list of it names the 17 her node
        // holds, and ends.
        let (lee, sam) = (
            key_of_peer(),
            iroh::SecretKey::from_bytes(&[98; 32]).public(),
        );
        db.thread_opened(&c, &t.thread, now).unwrap();
        read_whole(&db, &t, &lee, now);
        assert_eq!(missing(&db, &t), 31, "a list read to its end ends nothing");
        // And Sam's, the same.
        read_whole(&db, &t, &sam, now);
        assert_eq!(missing(&db, &t), 31);
        let read = db.thread_read(&c, &t.thread).unwrap();
        assert_eq!(read.peers, vec![lee, sam], "both are remembered as read");
        assert_eq!((read.back, read.gone_members), (0, 31));
    }

    /// An entry is counted in the room its reply left, so the room a
    /// reply makes by going is its bytes less its entry's: what the store
    /// says went is what its total fell by, to the byte. A node asked for
    /// a reply's room when nothing is free lets two go, and never stands
    /// over its room by the entries it made. Before this, it said a
    /// reply's whole bytes went, and a community stood over its room by
    /// 160 bytes for every reply it had let go.
    ///
    /// Past the allocation the thread falls back and its entries go: the
    /// reply that tipped it makes its bytes and theirs.
    #[test]
    fn a_reply_that_goes_makes_its_room_less_its_entrys() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim) = (t.w.c, &t.w.kim);
        let kim_s = declare(kim, &t, at(1));
        let said = rows(kim, &kim_s, &t, 6, at(3));
        let now = at(9);
        hear_with(&db, &said[0], &kim_s, now).unwrap();
        for r in &said[1..] {
            hear(&db, r, now).unwrap();
        }
        let one = size(&said[0]);
        assert!(said.iter().all(|r| size(r) == one) && one > 2 * GONE_BYTES);
        let all = |db: &Db| db.discussion_bytes(&c).unwrap().all();

        // One reply's room: the oldest makes less than that, and the
        // next goes too.
        let before = all(&db);
        let gave = gives(&db, &t, None, HALF_OF_100, one, now);
        assert_eq!(gave, 2 * (one - GONE_BYTES));
        assert_eq!(
            before - all(&db),
            gave,
            "what went is what the total fell by"
        );
        assert_eq!(db.thread_replies_held(&c, &t.thread).unwrap(), 4);
        assert_eq!(missing(&db, &t), 2);

        // A half whose tenth holds one entry: the two there are past it
        // as soon as the round counts, and the thread falls back.
        let small = 10 * GONE_BYTES;
        assert_eq!(gone_room(small, Part::Members), 1);
        let before = all(&db);
        let gave = gives(&db, &t, None, small, 1, now);
        // The third reply's bytes, and the two entries that went with
        // the thread's fall: its own was never kept.
        assert_eq!(gave, one + 2 * GONE_BYTES);
        assert_eq!(before - all(&db), gave);
        let read = db.thread_read(&c, &t.thread).unwrap();
        assert_eq!(read.gone_members, 0);
        assert!(read.members_fell_ms.is_some());
        assert_eq!(db.discussion_bytes(&c).unwrap().known_bytes(), 0);
        // Fallen back, a reply that goes leaves no entry and makes all
        // of its bytes.
        let before = all(&db);
        assert_eq!(gives(&db, &t, None, small, 1, now), one);
        assert_eq!(before - all(&db), one);
    }

    /// What's remembered of a reply that goes (the amendment, point 1).
    ///
    /// - Each reply let go for room leaves one entry: its ID, its author,
    ///   its thread and its part.
    /// - One its author had taken back leaves the tombstone it leaves
    ///   today, and no entry: there's nothing to get back.
    /// - One that goes because its thread is closed at its date leaves
    ///   none: it's out on every node.
    /// - The owner's own never go.
    #[test]
    fn a_reply_let_go_for_room_leaves_an_entry_and_one_taken_back_or_closed_out_leaves_none() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, jo, jimmy) = (t.w.c, &t.w.kim, &t.w.jo, &t.w.jimmy);
        let [kim_s, jo_s, jimmy_s] = [kim, jo, jimmy].map(|k| declare(k, &t, at(1)));
        let now = at(9);
        let kept = say(kim, &t, None, &kim_s, founding(), "Lovely tomatoes", at(3));
        let back = say(kim, &t, None, &kim_s, founding(), "Too many", at(3) + HOUR);
        let emoji = say(jimmy, &t, None, &jimmy_s, None, "🌱", at(3) + 2 * HOUR);
        let own = say(
            jo,
            &t,
            None,
            &jo_s,
            founding(),
            "Mine did well",
            at(3) + 3 * HOUR,
        );
        let late = say(kim, &t, None, &kim_s, founding(), "Frost soon", at(6));
        hear_with(&db, &kept, &kim_s, now).unwrap();
        hear(&db, &back, now).unwrap();
        hear_with(&db, &emoji, &jimmy_s, now).unwrap();
        hear_with(&db, &own, &jo_s, now).unwrap();
        hear(&db, &late, now).unwrap();
        db.mark_own_replies(&jo.public()).unwrap();
        // Kim takes one back: her node keeps its record and her delete.
        from_peer(&db, &take_back(kim, &t, &back, at(4)), now).unwrap();
        assert!(entries(&db).is_empty());

        // Alice closes the thread on day 5: Kim's reply of day 6 is out.
        let closed = sign_at(
            &t.w.alice,
            Some(c),
            CommunityBody::ThreadClosure(ThreadClosure {
                thread: t.thread,
                after: None,
            }),
            at(5),
        );
        from_peer(&db, &closed, now).unwrap();
        assert!(!held(&db, &late.0));
        assert!(
            entries(&db).is_empty(),
            "out with the closure, not for room"
        );

        // Everything that may go for room goes.
        gives(&db, &t, Some(jo), HALF_OF_100, u64::MAX, now);
        assert!(held(&db, &own.0), "the owner's own never goes");
        assert!(!held(&db, &kept.0) && !held(&db, &back.0) && !held(&db, &emoji.0));
        let hex = |k: &SecretKey| k.public().to_string();
        let mut expected = vec![
            (
                kept.0.id().to_string(),
                hex(kim),
                t.thread.to_string(),
                false,
            ),
            (
                emoji.0.id().to_string(),
                hex(jimmy),
                t.thread.to_string(),
                true,
            ),
        ];
        expected.sort();
        assert_eq!(entries(&db), expected);
        // The one taken back left its tombstone, under Kim's identity.
        let tombstone: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM community_reply_tombstones WHERE target = ?1 AND actor = ?2",
                params![back.0.id().to_string(), hex(kim)],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tombstone, 1);
        assert_eq!(missing(&db, &t), 2);
        // What they take is counted in discussion's room.
        let d = db.discussion_bytes(&c).unwrap();
        assert_eq!((d.gone_members, d.gone_newcomers), (1, 1));
        assert_eq!(d.known_bytes(), 2 * GONE_BYTES);
        assert!(d.all() >= d.known_bytes() && d.beside_records() >= d.known_bytes());
    }

    /// An entry ends when its reply is held again, however it comes
    /// (point 2): as a page of the thread its owner opened, as the
    /// context of a newer reply, or in an ordinary pull once the
    /// community has room. The count falls by one with each, and nothing
    /// is said once none is left.
    #[test]
    fn a_missing_reply_held_again_is_missing_no_more_however_it_came() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, jo) = (t.w.c, &t.w.kim, &t.w.jo);
        let (kim_s, jo_s) = (declare(kim, &t, at(1)), declare(jo, &t, at(1)));
        let now = at(40);
        let said = rows(kim, &kim_s, &t, 3, at(3));
        hear_with(&db, &said[0], &kim_s, now).unwrap();
        for r in &said[1..] {
            hear(&db, r, now).unwrap();
        }
        gives(&db, &t, None, HALF_OF_100, u64::MAX, now);
        assert_eq!(missing(&db, &t), 3);
        assert_eq!(db.thread_replies_held(&c, &t.thread).unwrap(), 0);

        // The context of a newer reply: Jo answers the first, and the
        // node fetches what the answer is under.
        let answer = say(jo, &t, Some(&said[0]), &jo_s, founding(), "Agreed", at(39));
        hear(&db, &said[0], now).unwrap();
        hear_with(&db, &answer, &jo_s, now).unwrap();
        assert!(held(&db, &said[0].0) && held(&db, &answer.0));
        assert_eq!(missing(&db, &t), 2);

        // A page of the opened thread: the node keeps replies since day
        // 10, the owner opens the thread, and the second comes as an
        // older reply she asked for.
        db.set_discussion_since(&c, at(10)).unwrap();
        db.thread_opened(&c, &t.thread, now).unwrap();
        hear(&db, &said[1], now).unwrap();
        assert_eq!(missing(&db, &t), 1);
        assert_eq!(db.thread_found(&c, &t.thread).unwrap(), 1);

        // An ordinary pull, with room given and the horizon back.
        db.set_discussion_since(&c, at(2)).unwrap();
        hear(&db, &said[2], now).unwrap();
        assert_eq!(missing(&db, &t), 0);
        assert!(entries(&db).is_empty());
        let read = db.thread_read(&c, &t.thread).unwrap();
        assert_eq!((read.back, read.gone_members), (3, 0));
        assert_eq!(db.discussion_bytes(&c).unwrap().known_bytes(), 0);
    }

    /// An entry ends when its author's delete is established, and by
    /// nobody else's (point 2). Kim's reply went for room.
    ///
    /// - Mallory signs a delete of it. The node makes the tombstone it
    ///   makes today, under Mallory's identity, which matches no reply of
    ///   Kim's: the reply is still missing.
    /// - Kim signs one. The tombstone under her identity ends the entry.
    /// - That tombstone later goes for room. No entry comes back.
    #[test]
    fn only_its_authors_signed_delete_ends_what_a_node_knows_is_missing() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, mallory) = (t.w.c, &t.w.kim, &t.w.mallory);
        let kim_s = declare(kim, &t, at(1));
        let now = at(9);
        let said = rows(kim, &kim_s, &t, 2, at(3));
        hear_with(&db, &said[0], &kim_s, now).unwrap();
        hear(&db, &said[1], now).unwrap();
        gives(&db, &t, None, HALF_OF_100, u64::MAX, now);
        assert_eq!(missing(&db, &t), 2);

        let hers = take_back(mallory, &t, &said[0], at(4));
        assert!(db.entomb_unheld(&hers, now, |o| o.verify()).unwrap());
        assert_eq!(missing(&db, &t), 2, "another signer's delete ends nothing");
        assert_eq!(entries(&db).len(), 2);

        let kims = take_back(kim, &t, &said[0], at(4));
        assert!(db.entomb_unheld(&kims, now, |o| o.verify()).unwrap());
        assert_eq!(missing(&db, &t), 1);
        assert_eq!(entries(&db)[0].0, said[1].0.id().to_string());

        // The tombstones go for room: a half too small for one.
        assert_eq!(db.discussion_round(&c, 100).unwrap(), 2);
        // That half has no room for an entry either, so the other
        // reply's thread falls back; Kim's deleted one has no entry to
        // lose and none comes back.
        assert!(entries(&db).is_empty());
        let read = db.thread_read(&c, &t.thread).unwrap();
        assert!(read.members_fell_ms.is_some());
        assert_eq!(read.gone_members, 0);
    }

    /// Nothing here says a thread is complete (6.0h). Jo's node keeps
    /// replies since day 10, and the thread under the tomatoes began on
    /// day 2: it never held a reply of it, so it has no entry and nothing
    /// known missing.
    ///
    /// - A list of 17 is read to its end: 17 earlier replies were found.
    ///   Nothing was let go, so nothing is known missing, and nothing the
    ///   list did clears what the horizon says.
    /// - A second list brings 31 more: 48 found.
    ///
    /// The line "earlier replies may not be here" comes from the horizon
    /// and the thread's first placement alone (`thread_began`), which no
    /// list changes: the node's answer is tested with real nodes
    /// (`tests/community_thread_missing.rs`).
    #[test]
    fn earlier_replies_found_are_counted_and_no_list_read_whole_settles_a_thread() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim) = (t.w.c, &t.w.kim);
        let kim_s = declare(kim, &t, at(1));
        let now = at(40);
        let said = rows(kim, &kim_s, &t, 48, at(3));
        db.set_discussion_since(&c, at(10)).unwrap();
        let began = db.thread_began(&c, &t.thread).unwrap().unwrap();
        assert!(began <= at(10));
        db.thread_opened(&c, &t.thread, now).unwrap();
        assert_eq!(db.thread_found(&c, &t.thread).unwrap(), 0);

        hear_with(&db, &said[0], &kim_s, now).unwrap();
        for r in &said[1..17] {
            hear(&db, r, now).unwrap();
        }
        let (lee, sam) = (
            key_of_peer(),
            iroh::SecretKey::from_bytes(&[98; 32]).public(),
        );
        read_whole(&db, &t, &lee, now);
        assert_eq!(db.thread_found(&c, &t.thread).unwrap(), 17);
        assert_eq!(missing(&db, &t), 0);
        assert!(db.thread_began(&c, &t.thread).unwrap().unwrap() <= at(10));

        for r in &said[17..] {
            hear(&db, r, now).unwrap();
        }
        read_whole(&db, &t, &sam, now);
        assert_eq!(db.thread_found(&c, &t.thread).unwrap(), 48);
        let read = db.thread_read(&c, &t.thread).unwrap();
        assert_eq!((read.back, read.peers.len()), (0, 2));
        assert_eq!((read.members_fell_ms, read.newcomers_fell_ms), (None, None));
    }

    /// A closure hides an entry and doesn't end it (point 2, as the
    /// maintainer modified it). Kim's reply of day 6 went for room.
    ///
    /// - Alice's closure of day 5 arrives: no node may hold a reply dated
    ///   where the thread is closed, so it isn't counted as missing. Its
    ///   entry is still there, and still counted in the allocation.
    /// - A second closure arrives, of day 7 and with the lower ID, which
    ///   the chain takes in the first one's place: day 6 is in again, and
    ///   the reply counts as missing again.
    /// - Held again, its entry ends as any does.
    #[test]
    fn a_closure_hides_a_missing_reply_without_ending_what_the_node_knows() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, alice) = (t.w.c, &t.w.kim, &t.w.alice);
        let kim_s = declare(kim, &t, at(1));
        let now = at(9);
        let said = say(kim, &t, None, &kim_s, founding(), "Frost soon", at(6));
        hear_with(&db, &said, &kim_s, now).unwrap();
        gives(&db, &t, None, HALF_OF_100, u64::MAX, now);
        assert_eq!(missing(&db, &t), 1);

        let closure = |at_ms: i64| {
            let body = CommunityBody::ThreadClosure(ThreadClosure {
                thread: t.thread,
                after: None,
            });
            sign_at(alice, Some(c), body, at_ms)
        };
        let first = closure(at(5));
        from_peer(&db, &first, now).unwrap();
        assert_eq!(missing(&db, &t), 0, "closed at its date: not counted");
        assert_eq!(entries(&db).len(), 1, "and not ended");
        let d = db.discussion_bytes(&c).unwrap();
        assert_eq!(d.gone_members, 1, "it keeps its place in the allocation");

        // Another first closure, dated after the reply, whose ID sorts
        // before the first's: the chain begins with it.
        let second = (0..)
            .map(|n| closure(at(7) + n))
            .find(|o| o.id() < first.id())
            .unwrap();
        from_peer(&db, &second, now).unwrap();
        assert!(!db.thread_closed_at(&c, &t.thread, at(6)).unwrap());
        assert_eq!(missing(&db, &t), 1, "its date is in again: counted again");

        hear(&db, &said, now).unwrap();
        assert_eq!(missing(&db, &t), 0);
        assert!(entries(&db).is_empty());
    }

    /// A reply that goes for room, as `note_let_go` is told of it: the
    /// `n`th made-up reply by a made-up author, a member's or a
    /// newcomer's.
    fn goes(db: &Db, of: &Talk, n: u64, part: Part, half: u64, now: i64) -> bool {
        let id = blake3::hash(&n.to_le_bytes()).to_hex().to_string();
        let author = blake3::hash(&(n % 7).to_be_bytes()).to_hex().to_string();
        let kept = {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            let kept = note_let_go(
                &tx,
                &of.w.c.to_string(),
                &WentForRoom {
                    id: &id,
                    thread: &of.thread.to_string(),
                    author: &author,
                    published_ms: at(3) + n as i64,
                    part,
                },
                half,
                now,
            )
            .unwrap();
            tx.commit().unwrap();
            kept
        };
        // Inside both allocations after every single reply.
        let d = db.discussion_bytes(&of.w.c).unwrap();
        assert!(d.gone_members <= gone_room(half, Part::Members), "{d:?}");
        assert!(
            d.gone_newcomers <= gone_room(half, Part::Newcomers),
            "{d:?}"
        );
        kept
    }

    fn gone(db: &Db, of: &Talk) -> (u64, u64, bool, bool) {
        let r = db.thread_read(&of.w.c, &of.thread).unwrap();
        (
            r.gone_members,
            r.gone_newcomers,
            r.members_fell_ms.is_some(),
            r.newcomers_fell_ms.is_some(),
        )
    }

    /// The bound (point 3). Members' entries have room for 9 here. Jo's
    /// node holds four threads: the tomatoes he opened, the beans he
    /// wrote in, and the carrots and the dill he did neither with.
    ///
    /// - Past the allocation threads fall back one at a time: the ones
    ///   he neither opened nor wrote in first, the one whose last reply
    ///   went longest ago before the other; then the one he wrote in;
    ///   and the one he opened last of all.
    /// - A thread that fell back takes no entry afterwards, and says so
    ///   after a peer's list is read to its end.
    /// - The entries are inside the allocation after every single reply,
    ///   with 8,000 going in one go over 300 threads.
    #[test]
    fn past_their_allocation_threads_fall_back_in_order_and_stay_fallen_back() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, jo) = (t.w.c, &t.w.jo);
        let beans = another(&t, &db, "Beans");
        let carrots = another(&t, &db, "Carrots");
        let dill = another(&t, &db, "Dill");
        let jo_s = declare(jo, &t, at(1));
        let now = at(9);
        // Room for 10 entries: 9 of members' replies, 1 of newcomers'.
        let half = 10 * 10 * GONE_BYTES;
        assert_eq!(gone_room(half, Part::Members), 9);
        assert_eq!(gone_room(half, Part::Newcomers), 1);
        db.thread_opened(&c, &t.thread, now - HOUR).unwrap();
        let mine = say(jo, &beans, None, &jo_s, founding(), "Mine", at(3));
        hear_with(&db, &mine, &jo_s, now).unwrap();
        db.mark_own_replies(&jo.public()).unwrap();

        // Three each under the tomatoes, the beans and the carrots.
        let mut n = 0u64;
        let mut go = |of: &Talk, now: i64| {
            n += 1;
            goes(&db, of, n, Part::Members, half, now)
        };
        for (i, of) in [&t, &beans, &carrots].into_iter().enumerate() {
            for _ in 0..3 {
                assert!(go(of, now + i as i64));
            }
        }
        for of in [&t, &beans, &carrots] {
            assert_eq!(gone(&db, of), (3, 0, false, false));
        }
        // A tenth under the dill: the carrots, of the two he did nothing
        // with, went longest ago, and fall back.
        assert!(go(&dill, now + 10));
        assert_eq!(gone(&db, &carrots), (0, 0, true, false));
        assert_eq!(gone(&db, &dill), (1, 0, false, false));
        // The carrots take no entry now.
        assert!(!go(&carrots, now + 11));
        assert_eq!(gone(&db, &carrots), (0, 0, true, false));
        // Two more under the dill fit; the next doesn't, and the dill
        // itself falls back: its own new entry with it.
        assert!(go(&dill, now + 12) && go(&dill, now + 12));
        assert!(!go(&dill, now + 13));
        assert_eq!(gone(&db, &dill), (0, 0, true, false));
        assert_eq!(gone(&db, &beans), (3, 0, false, false));
        // Under the tomatoes until they don't fit: the beans, which he
        // wrote in, before the tomatoes, which he opened.
        for _ in 0..3 {
            assert!(go(&t, now + 14));
        }
        assert_eq!(gone(&db, &t), (6, 0, false, false));
        assert!(go(&t, now + 15));
        assert_eq!(gone(&db, &beans), (0, 0, true, false));
        assert_eq!(gone(&db, &t), (7, 0, false, false));
        // The opened thread last of all, when it alone is too much.
        assert!(go(&t, now + 16) && go(&t, now + 16));
        assert!(!go(&t, now + 17));
        assert_eq!(gone(&db, &t), (0, 0, true, false));
        assert!(entries(&db).is_empty());

        // Fallen back stays fallen back: after a list read to its end.
        let lee = key_of_peer();
        read_whole(&db, &t, &lee, now + 17);
        assert_eq!(gone(&db, &t), (0, 0, true, false));
        // Newcomers' replies of those threads were never touched.
        assert!(goes(&db, &t, 9_000, Part::Newcomers, half, now + 18));
        assert_eq!(gone(&db, &t), (0, 1, true, false));

        // 8,000 at once over 300 threads, on a fresh node with room for
        // 90: never over, checked after each.
        let (_dir, db) = listening(&t);
        let threads: Vec<Talk> = (0..300u16)
            .map(|i| {
                let mut id = [0u8; 32];
                id[..2].copy_from_slice(&i.to_le_bytes());
                Talk {
                    w: world(),
                    thread: thread_id(&t.w.c, &ObjectId::from_bytes(id)),
                    post: t.post.clone(),
                    placed: t.placed.clone(),
                }
            })
            .collect();
        let mut kept = 0;
        for n in 0..8_000u64 {
            let of = &threads[(n * 7 % 300) as usize];
            kept += u64::from(goes(&db, of, n, Part::Members, HALF_OF_100, now + n as i64));
        }
        let d = db.discussion_bytes(&c).unwrap();
        assert!(d.gone_members > 0 && d.gone_members <= 90, "{d:?}");
        assert!(kept > 90, "entries were kept and gave way: {kept}");
        let fell = threads.iter().filter(|of| gone(&db, of).2).count();
        assert!(
            fell > 0 && fell < 300,
            "one at a time, not all at once: {fell}"
        );
    }

    /// A flood erases nothing of members' (point 3, as the maintainer
    /// decided it): the two allocations are independent both ways.
    ///
    /// - 5,000 reactions by free identities, spread over every thread, go
    ///   for room. Newcomers' entries keep to their allocation while the
    ///   members' has room to spare, and every member's entry is as it
    ///   was, in every thread.
    /// - A member's reply that then goes from a thread whose newcomers'
    ///   part fell back leaves its entry.
    /// - The other way round: members' entries pass their allocation and
    ///   threads fall back for members' replies. The newcomers' entries
    ///   are as they were, and a newcomer's reply that goes from such a
    ///   thread leaves its entry.
    #[test]
    fn a_flood_of_newcomers_entries_erases_nothing_known_of_members_replies() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let c = t.w.c;
        let threads: Vec<Talk> = ["Beans", "Carrots", "Dill", "Endive", "Fennel"]
            .iter()
            .map(|title| another(&t, &db, title))
            .collect();
        let now = at(9);
        let half = HALF_OF_100;
        // Four members' replies went from each of the five threads.
        let mut n = 0u64;
        for of in &threads {
            for _ in 0..4 {
                n += 1;
                assert!(goes(&db, of, n, Part::Members, half, now));
            }
        }
        let members = entries(&db);
        assert_eq!(members.len(), 20);

        // The flood: 5,000 reactions, every thread in turn.
        let mut kept = 0u64;
        for i in 0..5_000u64 {
            let of = &threads[(i % 5) as usize];
            let at_ms = now + 1 + i as i64;
            kept += u64::from(goes(&db, of, 10_000 + i, Part::Newcomers, half, at_ms));
        }
        assert!(kept > 0);
        let d = db.discussion_bytes(&c).unwrap();
        assert_eq!(d.gone_members, 20);
        assert!(d.gone_newcomers <= 10);
        let still: Vec<_> = entries(&db).into_iter().filter(|e| !e.3).collect();
        assert_eq!(still, members, "every member's entry is as it was");
        for of in &threads {
            let (m, _, m_fell, n_fell) = gone(&db, of);
            assert_eq!((m, m_fell), (4, false));
            assert!(
                n_fell,
                "the flood made every thread uncertain of newcomers'"
            );
        }
        // A member's reply goes from such a thread: it's tracked.
        assert!(goes(
            &db,
            &threads[0],
            20_000,
            Part::Members,
            half,
            now + 6_000
        ));
        assert_eq!(gone(&db, &threads[0]).0, 5);

        // The other way round, on a node of its own.
        let (_dir, db) = listening(&t);
        let threads: Vec<Talk> = ["Beans", "Carrots", "Dill"]
            .iter()
            .map(|title| another(&t, &db, title))
            .collect();
        for (i, of) in threads.iter().enumerate() {
            assert!(goes(&db, of, 30_000 + i as u64, Part::Newcomers, half, now));
        }
        let newcomers = entries(&db);
        for i in 0..400u64 {
            let of = &threads[(i % 3) as usize];
            goes(&db, of, 40_000 + i, Part::Members, half, now + 1 + i as i64);
        }
        let d = db.discussion_bytes(&c).unwrap();
        assert!(d.gone_members <= 90);
        assert_eq!(d.gone_newcomers, 3);
        let still: Vec<_> = entries(&db).into_iter().filter(|e| e.3).collect();
        assert_eq!(still, newcomers);
        let fell: Vec<&Talk> = threads.iter().filter(|of| gone(&db, of).2).collect();
        assert!(!fell.is_empty(), "members' replies fell back somewhere");
        assert!(goes(&db, fell[0], 50_000, Part::Newcomers, half, now + 500));
        assert_eq!(gone(&db, fell[0]).1, 2);
    }

    /// The peers a thread remembers (point 5) are bounded and counted.
    ///
    /// - A thread keeps the last 16 peers whose list of it was read to
    ///   its end, the one read longest ago first; one read again moves
    ///   to the end. A list left partway isn't one of them.
    /// - Each is 32 bytes in discussion's room.
    /// - Past a hundredth of discussion's half the thread opened least
    ///   lately forgets its peers, and one opened today keeps them. One
    ///   that has the hundredth to itself keeps the last that fit.
    #[test]
    fn the_peers_a_thread_remembers_are_counted_and_the_oldest_opened_forgets_first() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let c = t.w.c;
        let beans = another(&t, &db, "Beans");
        let now = at(9);
        let peer = |n: u8| iroh::SecretKey::from_bytes(&[n; 32]).public();
        // The `n`th peer's list of a thread was read to its end, with room
        // free and this half.
        let whole = |of: &Talk, n: u8, half: u64| {
            let spare = given(room(half, u64::MAX), None);
            let read = db
                .thread_page_read(&c, &of.thread, &peer(n), (120, false), Some(&spare), now)
                .unwrap();
            assert!(read.freed.is_empty() && read.copies.is_empty(), "{read:?}");
            read.received
        };
        // Not opened: a page read keeps nothing.
        assert!(matches!(whole(&t, 1, u64::MAX), Received::Had));
        assert_eq!(
            db.thread_read(&c, &t.thread).unwrap(),
            ThreadRead::default()
        );

        db.thread_opened(&c, &t.thread, now).unwrap();
        // Partway through the first peer's list.
        db.thread_page_read(&c, &t.thread, &peer(1), (100, true), None, now)
            .unwrap();
        let r = db.thread_read(&c, &t.thread).unwrap();
        assert_eq!((r.peer, r.after, r.more), (Some(peer(1)), 100, true));
        assert!(r.peers.is_empty());
        // Seventeen lists read to their ends.
        for n in 1..=16 {
            assert!(matches!(
                whole(&t, n, u64::MAX),
                Received::Stored { woke: 0 }
            ));
        }
        // The seventeenth takes the first one's place, and no more room.
        assert!(matches!(whole(&t, 17, u64::MAX), Received::Had));
        let r = db.thread_read(&c, &t.thread).unwrap();
        assert_eq!(r.peers, (2..=17).map(peer).collect::<Vec<_>>());
        // The third read again: the latest now.
        assert!(matches!(whole(&t, 3, u64::MAX), Received::Had));
        let r = db.thread_read(&c, &t.thread).unwrap();
        assert_eq!(r.peers.len(), PEERS_A_THREAD);
        assert_eq!((r.peers[0], r.peers[15]), (peer(2), peer(3)));
        let d = db.discussion_bytes(&c).unwrap();
        assert_eq!(d.peers_read, (PEERS_A_THREAD * PEER_BYTES) as u64);
        assert_eq!(d.known_bytes(), d.peers_read);

        // The beans, opened an hour later, read from two peers. A half
        // whose hundredth holds 16 peers and not 17.
        db.thread_opened(&c, &beans.thread, now + HOUR).unwrap();
        let half = 100 * 16 * PEER_BYTES as u64;
        whole(&beans, 1, half);
        assert!(db.thread_read(&c, &t.thread).unwrap().peers.is_empty());
        assert_eq!(
            db.thread_read(&c, &beans.thread).unwrap().peers,
            vec![peer(1)]
        );
        whole(&beans, 2, half);
        assert_eq!(
            db.discussion_bytes(&c).unwrap().peers_read,
            2 * PEER_BYTES as u64
        );
        // The community's hundredth holds three now, and only the beans
        // have any: the fourth and the fifth take the oldest two's place.
        for n in 3..=5 {
            whole(&beans, n, 100 * 3 * PEER_BYTES as u64);
        }
        assert_eq!(
            db.thread_read(&c, &beans.thread).unwrap().peers,
            (3..=5).map(peer).collect::<Vec<_>>()
        );
        // A round with less room: none fits.
        db.discussion_round(&c, 100).unwrap();
        assert_eq!(db.discussion_bytes(&c).unwrap().peers_read, 0);
    }

    /// A peer takes its 32 bytes where they're written, as an older reply
    /// of the thread takes its own (point 5; 6.0d and 6.4). Not a byte is
    /// free on Jo's node, which holds replies of Kim's under Bob's
    /// tomatoes and under his beans, and two copies of files. Jo opened
    /// the tomatoes.
    ///
    /// - Discussion past its half: the oldest reply under the beans goes,
    ///   which Jo never opened, and no copy.
    /// - Only the tomatoes' replies are left: none of them goes for it,
    ///   and the peer read longest ago gives its place.
    /// - Under its half: a copy goes, as for a reply, and no reply.
    /// - No room is known: the peer isn't remembered.
    /// - No copy is left either, and the thread remembers no peer: it
    ///   goes on remembering none.
    ///
    /// So what discussion holds grows by no more than what was free and
    /// what went. Before this it grew past the room, and the node was over
    /// its budget until its next round.
    #[test]
    fn a_peer_remembered_on_a_full_node_takes_its_room_as_an_older_reply_does() {
        const ONE: u64 = PEER_BYTES as u64;
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, jo) = (t.w.c, &t.w.kim, &t.w.jo);
        let beans = another(&t, &db, "Beans");
        let now = at(9);
        let peer = |n: u8| iroh::SecretKey::from_bytes(&[n; 32]).public();
        let kim_s = declare(kim, &t, at(1));
        let tomatoes_said = rows(kim, &kim_s, &t, 30, at(3));
        let beans_said = rows(kim, &kim_s, &beans, 2, at(4));
        hear_with(&db, &tomatoes_said[0], &kim_s, now).unwrap();
        for r in tomatoes_said[1..].iter().chain(&beans_said) {
            hear(&db, r, now).unwrap();
        }
        for n in 1..=2 {
            let blob = BlobHash::from_bytes([n; 32]);
            db.put_blob(&blob, BlobHold::community(&c), 1000).unwrap();
            db.note_community_fetched(&c, &blob, now).unwrap();
        }
        db.thread_opened(&c, &t.thread, now).unwrap();
        let read = |db: &Db, n: u8, gate: Option<DiscussionRoom>| {
            let gate = gate.map(|room| given(room, Some(jo)));
            db.thread_page_read(&c, &t.thread, &peer(n), (15, false), gate.as_ref(), now)
                .unwrap()
        };
        let all = |db: &Db| db.discussion_bytes(&c).unwrap().all();
        let peers = |db: &Db| db.thread_read(&c, &t.thread).unwrap().peers;

        // A half whose hundredth holds four peers.
        let half = 4 * 100 * ONE;
        let before = all(&db);
        assert!(before > half);
        let got = read(&db, 1, Some(room(half, 0)));
        assert!(matches!(got.received, Received::Stored { .. }));
        let went = size(&beans_said[0]) - GONE_BYTES;
        assert_eq!((got.freed, got.copies.len()), (vec![(c, went)], 0));
        assert!(!held(&db, &beans_said[0].0));
        assert_eq!(all(&db), before + ONE - went);
        assert_eq!(db.community_held_bytes(&c).unwrap(), 2000);

        // A byte short of its room is short: the next goes. With its room
        // free, nothing does.
        let got = read(&db, 2, Some(room(half, ONE - 1)));
        assert_eq!(got.freed, vec![(c, size(&beans_said[1]) - GONE_BYTES)]);
        let got = read(&db, 3, Some(room(half, ONE)));
        assert!(got.freed.is_empty() && got.copies.is_empty());
        assert_eq!(peers(&db), (1..=3).map(peer).collect::<Vec<_>>());

        // Nothing but the thread's own replies is left to go.
        let before = all(&db);
        assert!(before > half);
        let got = read(&db, 4, Some(room(half, 0)));
        assert!(matches!(got.received, Received::Had));
        assert!(got.freed.is_empty() && got.copies.is_empty());
        assert_eq!(peers(&db), (2..=4).map(peer).collect::<Vec<_>>());
        assert_eq!(all(&db), before);

        // Under its half.
        let got = read(&db, 5, Some(room(100 * before, 0)));
        assert!(matches!(got.received, Received::Stored { .. }));
        assert_eq!((got.freed.len(), got.copies.len()), (0, 1));
        assert_eq!(all(&db), before + ONE);
        assert_eq!(db.community_held_bytes(&c).unwrap(), 1000);

        // No room is known.
        let got = read(&db, 6, None);
        assert!(matches!(got.received, Received::Had));
        assert_eq!(peers(&db), (2..=5).map(peer).collect::<Vec<_>>());
        assert_eq!(all(&db), before + ONE);
        assert!(tomatoes_said.iter().all(|r| held(&db, &r.0)));

        // On another node of Jo's, with one reply under the tomatoes and
        // no file.
        let (_dir, db) = listening(&t);
        hear_with(&db, &tomatoes_said[0], &kim_s, now).unwrap();
        db.thread_opened(&c, &t.thread, now).unwrap();
        let before = all(&db);
        for half in [half, 100 * before] {
            let got = read(&db, 1, Some(room(half, 0)));
            assert!(matches!(got.received, Received::Had) && got.freed.is_empty());
            assert!(peers(&db).is_empty());
            assert_eq!(all(&db), before);
        }
        assert!(held(&db, &tomatoes_said[0].0));
    }

    /// The same once the older replies Jo opened hold their half of
    /// discussion's half (6.4): a peer takes only the place of another
    /// opened thread's older reply, never that of talk since the horizon.
    /// With no other thread opened, the peer this one was read from
    /// longest ago gives its place.
    #[test]
    fn a_peer_never_lets_todays_talk_go_past_the_opened_replies_half() {
        const ONE: u64 = PEER_BYTES as u64;
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, jo) = (t.w.c, &t.w.kim, &t.w.jo);
        let beans = another(&t, &db, "Beans");
        let carrots = another(&t, &db, "Carrots");
        let now = at(9);
        let peer = |n: u8| iroh::SecretKey::from_bytes(&[n; 32]).public();
        let kim_s = declare(kim, &t, at(1));
        // Jo's node keeps replies since day 5. He opened the beans, then
        // the tomatoes.
        db.set_discussion_since(&c, at(5)).unwrap();
        db.thread_opened(&c, &beans.thread, now - HOUR).unwrap();
        db.thread_opened(&c, &t.thread, now).unwrap();
        let older = rows(kim, &kim_s, &t, 15, at(3));
        let other = rows(kim, &kim_s, &beans, 1, at(4));
        let today = rows(kim, &kim_s, &carrots, 5, at(6));
        hear_with(&db, &older[0], &kim_s, now).unwrap();
        for r in older[1..].iter().chain(&other).chain(&today) {
            hear(&db, r, now).unwrap();
        }
        let half = 4 * 100 * ONE;
        assert!(opened(&db, &t) > opened_room(half));

        let full = given(room(half, 0), Some(jo));
        let read = |n: u8| {
            db.thread_page_read(&c, &t.thread, &peer(n), (15, false), Some(&full), now)
                .unwrap()
        };
        let got = read(1);
        assert_eq!(got.freed, vec![(c, size(&other[0]) - GONE_BYTES)]);
        assert!(!held(&db, &other[0].0));
        let before = db.discussion_bytes(&c).unwrap().all();
        let got = read(2);
        assert!(matches!(got.received, Received::Had) && got.freed.is_empty());
        assert_eq!(db.thread_read(&c, &t.thread).unwrap().peers, vec![peer(2)]);
        assert_eq!(db.discussion_bytes(&c).unwrap().all(), before);
        assert!(older.iter().chain(&today).all(|r| held(&db, &r.0)));
    }

    /// A pause for room takes what's kept about reading the community's
    /// threads with its records (6.0a: stage 6 keeps nothing that
    /// outlasts a pause): entries, marks and remembered peers, and the
    /// budget's count of discussion matches the rows.
    #[test]
    fn a_pause_forgets_what_was_let_go_with_everything_else() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim) = (t.w.c, &t.w.kim);
        let kim_s = declare(kim, &t, at(1));
        let now = at(9);
        let said = rows(kim, &kim_s, &t, 4, at(3));
        hear_with(&db, &said[0], &kim_s, now).unwrap();
        for r in &said[1..] {
            hear(&db, r, now).unwrap();
        }
        gives(&db, &t, None, HALF_OF_100, size(&said[0]) - GONE_BYTES, now);
        db.thread_opened(&c, &t.thread, now).unwrap();
        read_whole(&db, &t, &key_of_peer(), now);
        let d = db.discussion_bytes(&c).unwrap();
        assert_eq!((d.gone_members, d.peers_read), (1, PEER_BYTES as u64));

        db.pause_for_room(&c, true, 1, now).unwrap();
        let d = db.discussion_bytes(&c).unwrap();
        assert_eq!(d.known_bytes(), 0);
        assert!(entries(&db).is_empty());
        assert_eq!(
            db.thread_read(&c, &t.thread).unwrap(),
            ThreadRead::default()
        );
        let rows: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM community_threads_read", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(rows, 0);
    }

    /// What a node keeps about replies it doesn't hold costs a round
    /// nothing (ADR 0052): the round's upkeep of discussion and its read
    /// of what the community holds take the same engine steps with no
    /// entry and with both allocations full.
    #[test]
    fn a_rounds_upkeep_costs_the_same_with_no_entries_and_with_both_allocations_full() {
        let t = talk();
        let now = at(9);
        let half = HALF_OF_100;
        let steps = |full: bool| -> Vec<(String, u64)> {
            let (_dir, db) = listening(&t);
            let threads: Vec<Talk> = ["Beans", "Carrots", "Dill"]
                .iter()
                .map(|title| another(&t, &db, title))
                .collect();
            // Both allocations filled to the last entry: 90 and 10.
            for n in 0..90 {
                let of = &threads[(n % 3) as usize];
                assert!(goes(&db, of, n, Part::Members, half, now));
            }
            for n in 0..10 {
                let of = &threads[(n % 3) as usize];
                assert!(goes(&db, of, 100_000 + n, Part::Newcomers, half, now));
            }
            if !full {
                // Every one of them ended.
                db.conn()
                    .execute("DELETE FROM community_replies_gone", [])
                    .unwrap();
            }
            let d = db.discussion_bytes(&t.w.c).unwrap();
            let expected = if full { (90, 10) } else { (0, 0) };
            assert_eq!((d.gone_members, d.gone_newcomers), expected);
            db.count_statements(true).unwrap();
            db.discussion_round(&t.w.c, half).unwrap();
            db.community_record_bytes(&t.w.c).unwrap();
            let cost = db.take_statements();
            db.count_statements(false).unwrap();
            cost.iter()
                // The test build's own check of the totals reads the rows.
                .filter(|(sql, _)| !sql.starts_with("/* check */"))
                .map(|(sql, c)| (sql.clone(), c.steps))
                .collect()
        };
        let (none, full) = (steps(false), steps(true));
        assert!(none.iter().map(|(_, n)| n).sum::<u64>() > 0);
        assert_eq!(none, full);
    }

    /// A reply counts as opened if it's dated at or before the horizon
    /// and its thread is one the owner opened: neither alone.
    #[test]
    fn a_reply_counts_as_opened_from_the_horizon_back_once_the_thread_is_opened() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let c = t.w.c.to_string();
        let thread = t.thread.to_string();
        let conn = db.conn();
        // No horizon yet, and not opened.
        assert!(!counts_as_opened(&conn, &c, &thread, at(3)).unwrap());
        drop(conn);
        db.discussion_since(&t.w.c, &t.w.jimmy.public(), at(60))
            .unwrap();
        assert!(!counts_as_opened(&db.conn(), &c, &thread, at(3)).unwrap());
        db.thread_opened(&t.w.c, &t.thread, at(60)).unwrap();
        assert!(counts_as_opened(&db.conn(), &c, &thread, at(3)).unwrap());
        assert!(counts_as_opened(&db.conn(), &c, &thread, at(30)).unwrap());
        assert!(!counts_as_opened(&db.conn(), &c, &thread, at(30) + 1).unwrap());
    }

    /// A reply that came and waits, here for its author's declaration: it's
    /// told apart from one that isn't here, in its own thread only, and its
    /// author is known. Once what it waits for comes, it's held.
    #[test]
    fn a_reply_that_waits_is_told_from_one_that_is_not_here() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let beans = another(&t, &db, "Beans");
        let now = at(5);
        let declared = declare(&t.w.kim, &t, at(1));
        let basis = Some(osp_proto::standing::IssuerBasis::Founding);
        let said = say(&t.w.kim, &t, None, &declared, basis, "Mine too", now);
        let id = said.0.id();
        let (waits, whose) = (
            |thread| db.reply_waits_in(thread, &id).unwrap(),
            || db.community_author_of(&id).unwrap(),
        );
        assert!(!waits(&t.thread) && whose().is_none());
        hear(&db, &said, now).unwrap();
        assert!(!held(&db, &said.0));
        assert!(waits(&t.thread) && !waits(&beans.thread));
        assert!(!db.reply_in(&t.thread, &id).unwrap());
        assert_eq!(whose(), Some(t.w.kim.public()));
        from_peer(&db, &declared, now).unwrap();
        assert!(!waits(&t.thread));
        assert!(db.reply_in(&t.thread, &id).unwrap());
        assert!(!db.reply_in(&beans.thread, &id).unwrap());
        assert_eq!(whose(), Some(t.w.kim.public()));
    }
}
