//! Who gives, among newcomers (ADR 0049, 6.0d, amended 2026-12-30): the
//! one order by which newcomers' talk past their tenth of a community's
//! discussion goes for room on a node and comes in, and the same order
//! asked before a record is fetched.
//!
//! **Who gives** ([`Level`]). Whatever their room past the tenth is
//! wanted for, a newcomer's reply, a member's or any other record,
//! whoever holds the most *of those with a reply that may go* gives
//! first. One whose replies were all answered, as in a chain, or the
//! owner, is passed: the cut used to stop there, and nobody's reply was
//! taken while such a one held the most. So each exchange leaves the most
//! that anyone holds smaller, or a newer reply of the same author in an
//! older one's place. That keeps out what went while the others stand only
//! where replies have one size: one who gives a short reply and then a long
//! one may hold little enough for the short one to have its place again.
//! What keeps it out is its author's horizon (`community_horizon`), which
//! is asked first, in the store and before a fetch.
//!
//! **Every order is total,** and none is the order rows come in. One
//! author's replies: by date, then by ID. Identities with equal bytes:
//! the author of the reply that comes gives, and among others the one
//! whose key comes first under a hash keyed with a secret of this node's,
//! so that nobody makes keys that others' replies go before.
//!
//! **Asked before a fetch** ([`Db::discussion_would_refuse`]). A list's
//! entry gives a reply's author and date, and the node holds what it
//! holds of that author and of the others. That says what its store would
//! do with the reply, so one it would refuse isn't fetched. Nothing is
//! remembered about a reply that was passed by: the question is asked of
//! what the node holds each time the reply is offered, so the answer
//! follows the room.

use std::collections::HashSet;

use anyhow::{Context, Result};
use osp_proto::{
    ObjectId,
    community::CommunityId,
    standing::{DAY_MS, Status},
};
use rusqlite::{Connection, OptionalExtension, Transaction, functions::FunctionFlags, params};

#[cfg(test)]
#[path = "community_level_before.rs"]
pub(in crate::db) mod before;

use super::{
    Db,
    community_discussion::{
        DiscussionRoom, Parked, Tips, drop_waiting, held, let_go_for_room, newcomers_refused, tenth,
    },
    community_horizon::{self, Comes},
    community_reading::GONE_BYTES,
    community_replies, community_standing,
};

/// The least a reply that a list offers takes of a node's room, in bytes:
/// a reaction of one character to a post. One its author took back is
/// held without its text, and takes more with the delete it comes with.
/// Any other takes as much or more: with less free than this, nothing is.
pub(crate) const SMALLEST_REPLY: u64 = 837;

/// What a reply that a list offers is taken for when the store is asked
/// about it before a fetch, in bytes: a little more than the largest
/// reaction there is takes. A list's entry gives no size. Asked about the
/// smallest there is, a node where what others have to give is a hundred
/// bytes short of a usual reaction fetches it and then refuses it: every
/// one a list has, from every list, as often as it's listed. Asked about
/// this, a reaction that's fetched for another's place is taken.
///
/// The price: one that would just have fitted is passed by. That leaves
/// less room unused than a reply takes, or the last of those who hold more
/// than the others with a reply more than they'd have had.
pub(crate) const ASKED_AS: u64 = 1_100;

/// The least an author's declaration takes, in bytes. The first of their
/// replies that a node takes brings it, and the two are counted together
/// (`community_line`).
pub(crate) const SMALLEST_DECLARATION: u64 = 505;

/// What a connection keeps for the level while it's open, and never on
/// disk: `salt`, the secret of this node that settles who gives among
/// identities with equal bytes ([`Db::set_level_salt`]); `changes`, which
/// moves on whenever what newcomers hold here does, what waits for its
/// evidence, or who is recognized, in any community; `gone`, how many
/// newcomers' replies went for room, in any community too
/// ([`Db::newcomers_gone`]); and `newcomers_short`, how often each community
/// was short of room for newcomers' talk ([`note_newcomers_short`]). What was
/// worked out from the rows stands while `changes` does ([`KnownLevel`]).
///
/// A member's reply that was taken back (it has no `salt`) moves it on
/// too: a newcomer's reply above it isn't kept with the members' by it
/// (6.0d), and may go once it has gone.
const LEVEL: &str = "
    CREATE TEMP TABLE newcomers_level
        (salt BLOB NOT NULL, changes INTEGER NOT NULL, gone INTEGER NOT NULL);
    INSERT INTO newcomers_level (salt, changes, gone) VALUES (zeroblob(32), 0, 0);
    CREATE TEMP TABLE newcomers_short (community TEXT PRIMARY KEY, times INTEGER NOT NULL)
        WITHOUT ROWID;
    CREATE TEMP TRIGGER newcomers_level_reply_in AFTER INSERT ON community_replies
        WHEN NEW.part <> 'members' OR NEW.salt IS NULL
    BEGIN UPDATE newcomers_level SET changes = changes + 1; END;
    CREATE TEMP TRIGGER newcomers_level_reply_out AFTER DELETE ON community_replies
        WHEN OLD.part <> 'members' OR OLD.salt IS NULL
    BEGIN UPDATE newcomers_level SET changes = changes + 1; END;
    CREATE TEMP TRIGGER newcomers_level_reply_changed
        AFTER UPDATE OF part, text_bytes ON community_replies
        WHEN OLD.part <> 'members' OR NEW.part <> 'members'
    BEGIN UPDATE newcomers_level SET changes = changes + 1; END;
    CREATE TEMP TRIGGER newcomers_level_waiting_in AFTER INSERT ON community_pending
        WHEN NEW.room IS NOT NULL
    BEGIN UPDATE newcomers_level SET changes = changes + 1; END;
    CREATE TEMP TRIGGER newcomers_level_waiting_out AFTER DELETE ON community_pending
        WHEN OLD.room IS NOT NULL
    BEGIN UPDATE newcomers_level SET changes = changes + 1; END;
    CREATE TEMP TRIGGER newcomers_level_standing_in AFTER INSERT ON community_standing
    BEGIN UPDATE newcomers_level SET changes = changes + 1; END;
    CREATE TEMP TRIGGER newcomers_level_standing_changed
        AFTER UPDATE OF status ON community_standing WHEN OLD.status <> NEW.status
    BEGIN UPDATE newcomers_level SET changes = changes + 1; END;
    CREATE TEMP TRIGGER newcomers_level_standing_out AFTER DELETE ON community_standing
    BEGIN UPDATE newcomers_level SET changes = changes + 1; END;";

/// What each newcomer holds here (`newcomers_hold`), kept as the rows
/// change (2026-12-31). It was added up from every newcomer's reply each
/// time one gave way or came: 5,000 reactions of a flood on nodes whose
/// room was gone took a round past its three minutes.
///
/// `bytes`: their stored replies in the newcomers' part, and their records
/// that wait. `waiting`: how many wait. `tips`: how many of the stored ones
/// have no reply under them, which are those that may go, so that whoever
/// has nothing to give isn't looked at. `turn`: this node's own order among
/// those with equal bytes ([`turn`]). Two indexes, as two questions are
/// asked: who gives ([`Level`]), and who could ([`KnownLevel`]), which goes
/// by the key where bytes are equal.
///
/// **Only where it's asked for.** A community's newcomers are added up from
/// its rows the first time somebody is asked for room there ([`add_up`]),
/// and kept from then on until the database closes. `newcomers_added_up`
/// has which communities those are. One whose newcomers never fill what
/// they're sure of costs nothing: the pass reads all its replies, members'
/// too, and each newcomer takes some 360 bytes.
///
/// **In memory, and never on disk.** A database of the connection's own.
/// Not a `TEMP` table: SQLite moves those to files once they grow, and then
/// a node with no room for such files can't go on, every reply that goes is
/// a write to its disk, and `turn`, which rests on the node's secret, is
/// there to be read. Keys are kept as bytes.
///
/// The triggers run in the transaction of whatever changed the rows, and
/// this database is part of it: what's undone, all of it or back to a
/// savepoint, is undone here too.
///
/// A reply that's the only one under another takes that one from the tips,
/// whichever part it's in itself, and gives it back as it goes.
const HOLDINGS: &str = "
    ATTACH ':memory:' AS memory;
    CREATE TABLE memory.newcomers_added_up (community BLOB PRIMARY KEY) WITHOUT ROWID;
    CREATE TABLE memory.newcomers_hold (
        community BLOB NOT NULL,
        author    BLOB NOT NULL,
        bytes     INTEGER NOT NULL,
        waiting   INTEGER NOT NULL,
        tips      INTEGER NOT NULL,
        turn      BLOB NOT NULL,
        PRIMARY KEY (community, author)
    ) WITHOUT ROWID;
    CREATE INDEX memory.newcomers_hold_gives ON newcomers_hold (community, bytes DESC, turn)
        WHERE tips > 0 OR waiting > 0;
    CREATE INDEX memory.newcomers_hold_could ON newcomers_hold (community, bytes DESC, author DESC)
        WHERE tips > 0 OR waiting > 0;

    CREATE TEMP TRIGGER newcomers_hold_reply_in AFTER INSERT ON community_replies
        WHEN NEW.part = 'newcomers'
         AND EXISTS (SELECT 1 FROM newcomers_added_up WHERE community = unhex(NEW.community))
    BEGIN
        INSERT INTO newcomers_hold (community, author, bytes, waiting, tips, turn)
        VALUES (unhex(NEW.community), unhex(NEW.author), NEW.bytes + NEW.text_bytes, 0,
                NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = NEW.id),
                newcomers_turn((SELECT salt FROM newcomers_level), NEW.author))
        ON CONFLICT (community, author)
        DO UPDATE SET bytes = bytes + excluded.bytes, tips = tips + excluded.tips;
    END;
    CREATE TEMP TRIGGER newcomers_hold_reply_out AFTER DELETE ON community_replies
        WHEN OLD.part = 'newcomers'
         AND EXISTS (SELECT 1 FROM newcomers_added_up WHERE community = unhex(OLD.community))
    BEGIN
        UPDATE newcomers_hold
           SET bytes = bytes - OLD.bytes - OLD.text_bytes,
               tips = tips - NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = OLD.id)
         WHERE community = unhex(OLD.community) AND author = unhex(OLD.author);
        DELETE FROM newcomers_hold
         WHERE community = unhex(OLD.community) AND author = unhex(OLD.author)
           AND bytes = 0 AND waiting = 0;
    END;
    CREATE TEMP TRIGGER newcomers_hold_reply_changed
        AFTER UPDATE OF part, text_bytes ON community_replies
        WHEN (OLD.part = 'newcomers' OR NEW.part = 'newcomers')
         AND EXISTS (SELECT 1 FROM newcomers_added_up WHERE community = unhex(NEW.community))
    BEGIN
        INSERT INTO newcomers_hold (community, author, bytes, waiting, tips, turn)
        SELECT unhex(NEW.community), unhex(NEW.author), NEW.bytes + NEW.text_bytes, 0,
               NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = NEW.id),
               newcomers_turn((SELECT salt FROM newcomers_level), NEW.author)
         WHERE NEW.part = 'newcomers'
        ON CONFLICT (community, author)
        DO UPDATE SET bytes = bytes + excluded.bytes, tips = tips + excluded.tips;
        UPDATE newcomers_hold
           SET bytes = bytes - OLD.bytes - OLD.text_bytes,
               tips = tips - NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = OLD.id)
         WHERE OLD.part = 'newcomers'
           AND community = unhex(OLD.community) AND author = unhex(OLD.author);
        DELETE FROM newcomers_hold
         WHERE community = unhex(OLD.community) AND author = unhex(OLD.author)
           AND bytes = 0 AND waiting = 0;
    END;
    CREATE TEMP TRIGGER newcomers_hold_under_in AFTER INSERT ON community_replies
        WHEN NEW.parent IS NOT NULL
         AND EXISTS (SELECT 1 FROM newcomers_added_up WHERE community = unhex(NEW.community))
         AND NOT EXISTS (SELECT 1 FROM community_replies u
                         WHERE u.parent = NEW.parent AND u.id <> NEW.id)
    BEGIN
        UPDATE newcomers_hold SET tips = tips - 1
         WHERE community = unhex(NEW.community)
           AND author = (SELECT unhex(p.author) FROM community_replies p
                         WHERE p.id = NEW.parent AND p.part = 'newcomers');
    END;
    CREATE TEMP TRIGGER newcomers_hold_under_out AFTER DELETE ON community_replies
        WHEN OLD.parent IS NOT NULL
         AND EXISTS (SELECT 1 FROM newcomers_added_up WHERE community = unhex(OLD.community))
         AND NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = OLD.parent)
    BEGIN
        UPDATE newcomers_hold SET tips = tips + 1
         WHERE community = unhex(OLD.community)
           AND author = (SELECT unhex(p.author) FROM community_replies p
                         WHERE p.id = OLD.parent AND p.part = 'newcomers');
    END;

    CREATE TEMP TRIGGER newcomers_hold_waiting_in AFTER INSERT ON community_pending
        WHEN NEW.room IS NOT NULL AND NEW.actor IS NOT NULL
         AND EXISTS (SELECT 1 FROM newcomers_added_up WHERE community = unhex(NEW.community))
    BEGIN
        INSERT INTO newcomers_hold (community, author, bytes, waiting, tips, turn)
        VALUES (unhex(NEW.community), unhex(NEW.actor), NEW.bytes, 1, 0,
                newcomers_turn((SELECT salt FROM newcomers_level), NEW.actor))
        ON CONFLICT (community, author)
        DO UPDATE SET bytes = bytes + excluded.bytes, waiting = waiting + 1;
    END;
    CREATE TEMP TRIGGER newcomers_hold_waiting_out AFTER DELETE ON community_pending
        WHEN OLD.room IS NOT NULL AND OLD.actor IS NOT NULL
         AND EXISTS (SELECT 1 FROM newcomers_added_up WHERE community = unhex(OLD.community))
    BEGIN
        UPDATE newcomers_hold SET bytes = bytes - OLD.bytes, waiting = waiting - 1
         WHERE community = unhex(OLD.community) AND author = unhex(OLD.actor);
        DELETE FROM newcomers_hold
         WHERE community = unhex(OLD.community) AND author = unhex(OLD.actor)
           AND bytes = 0 AND waiting = 0;
    END;";

/// Fills [`HOLDINGS`]' tables for the community `?1` from the rows there are:
/// one pass over its replies, by the index on their authors, in whose order
/// they are. So nothing is sorted: SQLite sorts much in a file.
const ADD_UP: [&str; 3] = [
    "INSERT INTO newcomers_added_up (community) VALUES (unhex(?1))",
    "INSERT INTO newcomers_hold (community, author, bytes, waiting, tips, turn)
     SELECT unhex(?1), unhex(r.author), SUM(r.bytes + r.text_bytes), 0,
            SUM(NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id)),
            newcomers_turn((SELECT salt FROM newcomers_level), r.author)
     FROM community_replies r INDEXED BY community_replies_by_day
     WHERE r.community = ?1 AND r.part = 'newcomers' GROUP BY r.author",
    "INSERT INTO newcomers_hold (community, author, bytes, waiting, tips, turn)
     SELECT unhex(?1), unhex(p.actor), p.bytes, 1, 0,
            newcomers_turn((SELECT salt FROM newcomers_level), p.actor)
     FROM community_pending p
     WHERE p.community = ?1 AND p.room IS NOT NULL AND p.actor IS NOT NULL
     ON CONFLICT (community, author)
     DO UPDATE SET bytes = bytes + excluded.bytes, waiting = waiting + 1",
];

/// The rows of [`HOLDINGS`]' table as the replies and what waits add up to
/// them where they've been added up, by another way than [`ADD_UP`]'s and
/// the triggers'.
#[cfg(any(test, debug_assertions))]
const SUMMED: &str = "SELECT unhex(community), unhex(author), SUM(bytes), SUM(waiting), SUM(tips),
           newcomers_turn((SELECT salt FROM newcomers_level), author)
    FROM (SELECT r.community, r.author, r.bytes + r.text_bytes AS bytes, 0 AS waiting,
                 NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id) AS tips
          FROM community_replies r WHERE r.part = 'newcomers'
          UNION ALL
          SELECT p.community, p.actor, p.bytes, 1, 0
          FROM community_pending p WHERE p.room IS NOT NULL AND p.actor IS NOT NULL)
    WHERE unhex(community) IN (SELECT community FROM newcomers_added_up)
    GROUP BY community, author";

/// The order this node keeps among newcomers who hold as much as each
/// other: whoever's key comes first under a hash keyed with its secret. Its
/// first half, which nobody shares with another.
fn turn(salt: &[u8; 32], author: &str) -> [u8; 16] {
    let mut first = [0; 16];
    blake3::Hasher::new_keyed(salt)
        .update(author.as_bytes())
        .finalize_xof()
        .fill(&mut first);
    first
}

/// Sets up what `conn` keeps of newcomers' talk. Nothing is added up yet
/// ([`add_up`]).
pub(super) fn keep(conn: &Connection) -> Result<()> {
    // The triggers put an author's turn beside what they hold.
    conn.create_scalar_function(
        "newcomers_turn",
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |of| Ok(turn(&of.get(0)?, &of.get::<String>(1)?).to_vec()),
    )?;
    conn.execute_batch(LEVEL)?;
    conn.execute_batch(HOLDINGS)?;
    Ok(())
}

/// Adds up what newcomers hold of `community`'s talk, if nobody was asked
/// for room there since the database was opened. From here on the triggers
/// keep it. In a transaction that's undone, this is too, and it's added up
/// again when it's asked for next ([`add_up_ahead`]).
pub(super) fn add_up(conn: &Connection, community: &str) -> Result<()> {
    let is: bool = conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM newcomers_added_up WHERE community = unhex(?1))",
        )?
        .query_row(params![community], |r| r.get(0))?;
    if is {
        return Ok(());
    }
    // All of it or nothing, in whatever transaction this is, or in none.
    conn.execute_batch("SAVEPOINT adding_up")?;
    let added = ADD_UP
        .iter()
        .try_for_each(|sql| conn.execute(sql, params![community]).map(drop));
    if added.is_err() {
        conn.execute_batch("ROLLBACK TO adding_up")?;
    }
    conn.execute_batch("RELEASE adding_up")?;
    added.context("adding up what newcomers hold")
}

/// [`add_up`], ahead of the transaction of a record that may have somebody
/// asked for room in `room`. One that finds none is undone, and what was
/// added up inside with it: each of a flood's would add it all up again.
/// It's once newcomers hold over half of what they're sure of. Below that
/// only a reply as large as the other half has anybody asked.
pub(super) fn add_up_ahead(
    conn: &Connection,
    community: &CommunityId,
    room: &DiscussionRoom,
    now: i64,
) -> Result<()> {
    let c = community.to_string();
    let newcomers = held(conn, &c)?.newcomers_hold();
    community_horizon::there_is_room(conn, community, room, newcomers, now)?;
    if 2 * newcomers > tenth(room.half) {
        add_up(conn, &c)?;
    }
    Ok(())
}

/// How many rows of `newcomers_hold` aren't what the rows of the replies
/// and of what waits add up to, or are missing: what a debug build checks
/// as a database closes.
#[cfg(any(test, debug_assertions))]
pub(super) fn holdings_astray(conn: &Connection) -> Result<i64> {
    let kept = "SELECT community, author, bytes, waiting, tips, turn FROM newcomers_hold";
    let sql = format!(
        "/* check */ SELECT (SELECT COUNT(*) FROM ({kept} EXCEPT {SUMMED}))
             + (SELECT COUNT(*) FROM ({SUMMED} EXCEPT {kept}))"
    );
    Ok(conn.query_row(&sql, [], |r| r.get(0))?)
}

/// `community` was short of room for newcomers' talk: some of it went, or
/// found none, or was passed by in a peer's list. Nothing says which: a
/// peer's list isn't read a second time, so once there's room they all
/// are (`community_room_again`). Counted in the transaction it's called
/// in.
pub(super) fn note_newcomers_short(conn: &Connection, community: &str) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO newcomers_short (community, times) VALUES (?1, 1)
         ON CONFLICT (community) DO UPDATE SET times = times + 1",
    )?
    .execute(params![community])?;
    Ok(())
}

/// How many newcomers' replies went for room here since the database was
/// opened, in any community.
pub(super) fn gone(conn: &Connection) -> Result<i64> {
    Ok(conn
        .prepare_cached("SELECT gone FROM newcomers_level")?
        .query_row([], |r| r.get(0))?)
}

pub(super) fn salt(conn: &Connection) -> Result<[u8; 32]> {
    Ok(conn
        .prepare_cached("SELECT salt FROM newcomers_level")?
        .query_row([], |r| r.get(0))?)
}

/// A newcomer's record that wants room, as the level holds it against
/// what they and the others have (`community_discussion::Wants`).
#[derive(Debug, Clone, Copy)]
pub(super) struct Arriving<'a> {
    pub author: &'a str,
    pub size: u64,
    pub dated: Option<(i64, &'a str)>,
}

/// What `author` holds of the newcomers' talk here, what waits counted with
/// what's stored. Asked once it's added up ([`add_up`]).
fn held_by(conn: &Connection, community: &str, author: &str) -> Result<u64> {
    let held: Option<i64> = conn
        .prepare_cached(
            "SELECT bytes FROM newcomers_hold WHERE community = unhex(?1) AND author = unhex(?2)",
        )?
        .query_row(params![community, author], |r| r.get(0))
        .optional()?;
    Ok(held.unwrap_or(0).max(0) as u64)
}

/// The newcomers of a community by what each holds here ([`HOLDINGS`]):
/// whoever holds the most gives first, one record at a time (the module's
/// "Who gives").
///
/// With a newcomer's reply that comes, its author is counted with it, and
/// at equal bytes gives before the others: one identity that floods loses
/// its own replies first, and takes nobody's place.
///
/// Of those with a reply that can go: a newcomer whose replies were all
/// answered, or the owner, is passed, and the next is asked. So is a
/// recognized member with a reply that waits, which is a newcomer's only
/// until it's checked. Of the arriving one's author's own, only a stored
/// reply goes for another: one waiting record of theirs for another
/// changes nothing, and a declaration doesn't take the last reply that
/// waits for it.
///
/// What one author has is read by the index on the author and the day,
/// which the statements name: left to itself SQLite reads the community's
/// replies by their dates, all of them for each author. The day comes
/// first in their order for the same reason: it's the date's, and the days
/// after the first that has one aren't read.
pub(super) struct Level<'a> {
    tx: &'a Transaction<'a>,
    community: &'a str,
    /// Whose none goes, what isn't to go, and the half the entries for
    /// what goes are bounded by.
    tips: Tips<'a>,
    arriving: Option<Arriving<'a>>,
    /// Those who had nothing that may go for this one, but the reply it's
    /// under, or one in the thread that's spared.
    passed: HashSet<String>,
    /// What went, in its order.
    #[cfg(test)]
    went: Vec<String>,
}

/// Who wrote the held reply `id`, if it's in the newcomers' part.
fn newcomers_reply_by(conn: &Connection, id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached(
            "SELECT author FROM community_replies WHERE id = ?1 AND part = 'newcomers'",
        )?
        .query_row(params![id], |r| r.get(0))
        .optional()?)
}

/// A newcomer's stored reply that may go: a tip.
struct Tip {
    id: String,
    published_ms: i64,
    bytes: u64,
}

/// What a newcomer gives for another's.
enum Gives {
    /// A record of theirs that waits, and its bytes.
    Waiting(String, u64),
    Held(Tip),
}

impl<'a> Level<'a> {
    /// Lets go of what newcomers have to give of `community`'s talk, by the
    /// level, until `need` bytes went or nobody who may give is left.
    /// Returns the bytes.
    pub fn give(
        tx: &'a Transaction<'a>,
        community: &'a str,
        tips: Tips<'a>,
        arriving: Option<Arriving<'a>>,
        need: u64,
    ) -> Result<u64> {
        add_up(tx, community)?;
        #[cfg(test)]
        let before = before::gives(tx, community, tips, arriving, need)?;
        let mut level = Level {
            tx,
            community,
            tips,
            arriving,
            passed: HashSet::new(),
            #[cfg(test)]
            went: Vec::new(),
        };
        let mut gave = 0u64;
        while gave < need {
            let Some((author, gives)) = level.next()? else {
                break;
            };
            gave += level.goes(&author, gives)?;
        }
        #[cfg(test)]
        if let Some(before) = before {
            assert_eq!((gave, level.went), before, "as when it was added up");
            assert_eq!(holdings_astray(tx)?, 0);
        }
        Ok(gave)
    }

    fn may_be_asked(&self, author: &str) -> bool {
        self.tips.owner != Some(author) && self.arriving.is_none_or(|a| a.author != author)
    }

    /// Who gives next, and what.
    fn next(&mut self) -> Result<Option<(String, Gives)>> {
        let with_it = match self.arriving {
            Some(a) => held_by(self.tx, self.community, a.author)? + a.size,
            None => 0,
        };
        let mut most = self.tx.prepare_cached(
            "SELECT lower(hex(author)), waiting
             FROM newcomers_hold INDEXED BY newcomers_hold_gives
             WHERE community = unhex(?1) AND (tips > 0 OR waiting > 0) AND bytes > ?2
             ORDER BY bytes DESC, turn",
        )?;
        let mut most = most.query(params![self.community, with_it as i64])?;
        while let Some(row) = most.next()? {
            let (author, waiting): (String, i64) = (row.get(0)?, row.get(1)?);
            if !self.may_be_asked(&author) || self.passed.contains(&author) {
                continue;
            }
            if waiting > 0
                && !community_standing::recognized(self.tx, self.community, &author)?
                && let Some((_, id, bytes)) = newest_waiting(self.tx, self.community, &author)?
            {
                return Ok(Some((author, Gives::Waiting(id, bytes))));
            }
            if let Some(tip) = self.oldest_tip(&author)? {
                return Ok(Some((author, Gives::Held(tip))));
            }
            // Nothing of theirs may go for this one: passed, until one of
            // theirs is a tip again.
            self.passed.insert(author);
        }
        drop(most);
        // Nobody else holds more than the author of what comes: theirs
        // goes for it, the oldest, if it's older.
        let Some(arriving) = self.arriving else {
            return Ok(None);
        };
        if self.tips.owner == Some(arriving.author) {
            return Ok(None);
        }
        Ok(self
            .oldest_tip(arriving.author)?
            .filter(|tip| {
                arriving
                    .dated
                    .is_none_or(|dated| (tip.published_ms, tip.id.as_str()) < dated)
            })
            .map(|tip| (arriving.author.into(), Gives::Held(tip))))
    }

    /// The oldest of `author`'s replies here that may go.
    fn oldest_tip(&self, author: &str) -> Result<Option<Tip>> {
        Ok(self
            .tx
            .prepare_cached(
                "SELECT r.id, r.published_ms, r.bytes + r.text_bytes
                 FROM community_replies r INDEXED BY community_replies_by_day
                 WHERE r.community = ?1 AND r.part = 'newcomers' AND r.author = ?2
                   AND r.id IS NOT ?3 AND r.thread IS NOT ?4
                   AND NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id)
                 ORDER BY r.day, r.published_ms, r.id LIMIT 1",
            )?
            .query_row(
                params![self.community, author, self.tips.under, self.tips.spared],
                |r| {
                    Ok(Tip {
                        id: r.get(0)?,
                        published_ms: r.get(1)?,
                        bytes: r.get::<_, i64>(2)?.max(0) as u64,
                    })
                },
            )
            .optional()?)
    }

    /// Lets go of what `author` gives. Returns the room it makes. What they
    /// hold follows by the triggers ([`HOLDINGS`]).
    fn goes(&mut self, author: &str, gives: Gives) -> Result<u64> {
        debug_assert!(!self.passed.contains(author));
        match gives {
            Gives::Waiting(id, bytes) => {
                drop_waiting(self.tx, &id)?;
                #[cfg(test)]
                self.went.push(id);
                Ok(bytes)
            }
            Gives::Held(tip) => {
                let Tips { half, now, .. } = self.tips;
                let gone = let_go_for_room(self.tx, self.community, &tip.id, half, now)?;
                // The reply above it may be a tip now, and its author one
                // who was passed.
                if !self.passed.is_empty()
                    && let Some(parent) = gone.parent
                    && let Some(above) = newcomers_reply_by(self.tx, &parent)?
                {
                    self.passed.remove(&above);
                }
                #[cfg(test)]
                self.went.push(tip.id);
                // No more than its own: the entries of a thread that falls
                // back with it are room for what comes next, and not what
                // decides whether this one does ([`KnownLevel`]).
                Ok(gone.bytes.min(tip.bytes))
            }
        }
    }
}

/// The level as the rows have it, for what's decided of a list's entries
/// before any is fetched ([`Db::discussion_would_refuse`]): who would be
/// asked for the room, and what they have to give. Worked out once, and
/// again only when newcomers hold something else. It's read and
/// written outside of transactions, so it's never of rows that were
/// undone.
#[derive(Debug)]
pub(super) struct KnownLevel {
    /// `newcomers_level.changes` when it was worked out.
    changes: i64,
    /// Those who hold the most, of those with a record that may go, as
    /// many as could be asked for one reply ([`Holder`]).
    most: Vec<Holder>,
    /// Whose declarations are here with no reply held that names them:
    /// their last one went. Read when it's first asked for.
    unnamed: Option<HashSet<String>>,
}

/// One who holds much of a community's newcomers' talk here, and what of
/// it would go for another's.
#[derive(Debug, PartialEq, Eq)]
struct Holder {
    author: String,
    bytes: u64,
    /// The bytes of their oldest replies that may go, in that order.
    gives: Vec<u64>,
    /// Whether they may have more to give than these: another reply that
    /// may go, one that may once one of these went, or a record that
    /// waits.
    more: bool,
}

/// How many are asked for one reply at most: three give more than the
/// largest reply takes with its author's declaration, and its author may
/// be one of the four who hold the most. And how many replies each gives
/// for it at most.
const ASKED: usize = 4;
const GIVES: usize = 3;

impl Holder {
    /// None if nothing of theirs may go.
    fn read(
        conn: &Connection,
        community: &str,
        author: &str,
        bytes: u64,
        waits: bool,
    ) -> Result<Option<Holder>> {
        let tips: Vec<(u64, bool)> = conn
            .prepare_cached(
                "SELECT r.bytes + r.text_bytes, r.parent IS NOT NULL
                 FROM community_replies r INDEXED BY community_replies_by_day
                 WHERE r.community = ?1 AND r.part = 'newcomers' AND r.author = ?2
                   AND NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id)
                 ORDER BY r.day, r.published_ms, r.id LIMIT ?3",
            )?
            .query_map(params![community, author, GIVES as i64 + 1], |r| {
                Ok((r.get::<_, i64>(0)?.max(0) as u64, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        if tips.is_empty() && !waits {
            return Ok(None);
        }
        // Once one that's under another goes, that one may go too.
        let mut more = waits || tips.len() > GIVES;
        let mut gives = Vec::new();
        for (bytes, under) in tips.into_iter().take(GIVES) {
            gives.push(bytes);
            if under {
                more = true;
                break;
            }
        }
        Ok(Some(Holder {
            author: author.to_owned(),
            bytes,
            gives,
            more,
        }))
    }
}

impl KnownLevel {
    fn read(
        conn: &Connection,
        community: &str,
        owner: Option<&str>,
        changes: i64,
    ) -> Result<KnownLevel> {
        let mut by_bytes = conn.prepare_cached(
            "SELECT lower(hex(author)), bytes, waiting
             FROM newcomers_hold INDEXED BY newcomers_hold_could
             WHERE community = unhex(?1) AND (tips > 0 OR waiting > 0)
             ORDER BY bytes DESC, author DESC",
        )?;
        let mut by_bytes = by_bytes.query(params![community])?;
        let mut most = Vec::new();
        while most.len() < ASKED
            && let Some(row) = by_bytes.next()?
        {
            let author: String = row.get(0)?;
            if owner == Some(author.as_str()) {
                continue;
            }
            let (bytes, waiting): (i64, i64) = (row.get(1)?, row.get(2)?);
            let waits = waiting > 0 && !community_standing::recognized(conn, community, &author)?;
            most.extend(Holder::read(
                conn,
                community,
                &author,
                bytes.max(0) as u64,
                waits,
            )?);
        }
        #[cfg(test)]
        before::could(conn, community, owner, &most)?;
        Ok(KnownLevel {
            changes,
            most,
            unnamed: None,
        })
    }

    /// Whether those who hold more than `with_it`, but `author`, could give
    /// `need` bytes, each until they hold no more than that. Each reply
    /// gives its bytes less `entry`, those of the entry the node may keep
    /// for it. It's yes where it isn't known what one has besides.
    fn could_give(&self, author: &str, with_it: u64, need: u64, entry: u64) -> bool {
        if need == 0 {
            return true;
        }
        let mut gave = 0;
        for holder in self.most.iter().filter(|h| h.author != author) {
            let mut left = holder.bytes;
            for bytes in &holder.gives {
                if left <= with_it {
                    break;
                }
                gave += bytes.saturating_sub(entry);
                left = left.saturating_sub(*bytes);
            }
            if gave >= need || (left > with_it && holder.more) {
                return true;
            }
        }
        false
    }

    /// Whether `author`, of whom no reply is held, has a declaration here
    /// all the same.
    fn declared(&mut self, conn: &Connection, community: &str, author: &str) -> Result<bool> {
        if self.unnamed.is_none() {
            let unnamed = conn
                .prepare_cached(
                    "SELECT r.actor FROM community_records r INDEXED BY community_records_evidence
                     WHERE r.community = ?1 AND r.evidence
                       AND NOT EXISTS (SELECT 1 FROM community_kept_with k WHERE k.needs = r.id)",
                )?
                .query_map(params![community], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            self.unnamed = Some(unnamed);
        }
        Ok(self.unnamed.iter().any(|unnamed| unnamed.contains(author)))
    }
}

/// Whether `author` has a reply among the newcomers' that may go and is
/// older than one dated `at` with this `id`: by date, and then by ID.
fn has_older_tip(
    conn: &Connection,
    community: &str,
    author: &str,
    (at, id): (i64, &str),
) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT 1 FROM community_replies r INDEXED BY community_replies_by_day
             WHERE r.community = ?1 AND r.part = 'newcomers' AND r.author = ?2
               AND r.day <= ?5 AND (r.published_ms, r.id) < (?3, ?4)
               AND NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id)
             LIMIT 1",
        )?
        .query_row(
            params![community, author, at, id, at.div_euclid(DAY_MS)],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Whether a reply by `author` is held here, whichever part it's in, and
/// so their declaration with it.
pub(super) fn heard(conn: &Connection, community: &str, author: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT 1 FROM community_replies WHERE community = ?1 AND author = ?2 LIMIT 1",
        )?
        .query_row(params![community, author], |_| Ok(()))
        .optional()?
        .is_some())
}

/// A newcomer's reply that the store is asked about before anything is
/// fetched for it: one that a list's entry names, or one in hand that
/// lacks something.
pub(super) struct Asked<'a> {
    pub community: &'a CommunityId,
    pub author: &'a iroh::PublicKey,
    /// The date that was signed, or that a list's entry says was.
    pub published_ms: i64,
    pub id: &'a ObjectId,
    /// What it takes, or what it's taken for if that isn't known.
    pub bytes: u64,
    /// How much less than its bytes each reply gives that goes for it, for
    /// the entry the node may keep of it. None, where it's refused only if
    /// that's certain: the node may keep no entry.
    pub entry: u64,
    /// Whether the declaration it names is here, if it's known which.
    pub declared: Option<bool>,
    /// This node's clock.
    pub now: i64,
}

/// Whether a reply `author` signed in `community` at `published_ms` may
/// stand on a member's basis, by what this node knows of them: they're a
/// recognized member or on the way to it, or were one until after that
/// date.
pub(super) fn may_be_a_members(
    conn: &Connection,
    community: &CommunityId,
    author: &iroh::PublicKey,
    published_ms: i64,
) -> Result<bool> {
    Ok(
        match community_standing::read(conn, community, author)?.status {
            Status::Member { .. } | Status::Pending => true,
            Status::Lapsed { at } | Status::Withdrawn { since: at } => published_ms < at,
            Status::Restricted | Status::Never => false,
        },
    )
}

/// A record that waits: its date, its ID and its bytes.
type Waits = (i64, String, u64);

/// Of the records of `community`'s discussion by `author` that wait, the
/// newest by date and then by ID.
fn newest_waiting(conn: &Connection, community: &str, author: &str) -> Result<Option<Waits>> {
    newest_of(
        conn.prepare_cached(
            "SELECT id, bytes, arrived_ms, signed FROM community_pending
             WHERE community = ?1 AND actor = ?2 AND room IS NOT NULL",
        )?
        .query(params![community, author])?,
    )
}

/// Of the replies that wait for `declaration`, the newest by date and
/// then by ID: what the declaration is held against, as it's kept only
/// for them. None if one of them is needed whatever its date, as another
/// reply here is under it.
pub(super) fn newest_waiting_for(
    conn: &Connection,
    declaration: &str,
) -> Result<Option<(i64, String)>> {
    let mut waiting = conn.prepare_cached(
        "SELECT p.id, p.bytes, p.arrived_ms, p.signed, p.room FROM community_waits w
         JOIN community_pending p ON p.id = w.waiting
         WHERE w.missing = ?1 AND p.room IS NOT NULL",
    )?;
    let mut rows = waiting.query(params![declaration])?;
    while let Some(row) = rows.next()? {
        let parked: Parked = serde_json::from_str(&row.get::<_, String>(4)?)
            .context("corrupt room beside a pending record")?;
        if parked.needed {
            return Ok(None);
        }
    }
    drop(rows);
    let newest = newest_of(waiting.query(params![declaration])?)?;
    Ok(newest.map(|(at, reply, _)| (at, reply)))
}

/// A waiting record's date is read from what was signed, never later than
/// it came, as a stored one's is.
fn newest_of(mut rows: rusqlite::Rows) -> Result<Option<Waits>> {
    let mut newest = None::<Waits>;
    while let Some(row) = rows.next()? {
        let (id, bytes, arrived): (String, i64, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let record = community_replies::parsed(&row.get::<_, String>(3)?)?;
        let dated = osp_proto::parse_rfc3339_ms(&record.published)
            .context("a waiting record's date can't be read")?
            .min(arrived);
        if newest
            .as_ref()
            .is_none_or(|(at, than, _)| (*at, than.as_str()) < (dated, id.as_str()))
        {
            newest = Some((dated, id, bytes.max(0) as u64));
        }
    }
    Ok(newest)
}

impl Db {
    /// Sets the secret that settles who gives among newcomers who hold as
    /// much as each other ([`Level`]): the node's own, the same at every
    /// start, and never on disk with its records.
    pub(crate) fn set_level_salt(&self, salt: &[u8; 32]) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute("UPDATE newcomers_level SET salt = ?1", params![salt])?;
        // Whose turn it is among equals is another's now.
        tx.execute(
            "UPDATE newcomers_hold SET turn = newcomers_turn(?1, lower(hex(author)))",
            params![salt],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// How many newcomers' replies went for room here since this node
    /// started. More of them later on says that some went since.
    pub(crate) fn newcomers_gone(&self) -> Result<i64> {
        gone(&self.conn())
    }

    /// The secret set by [`Db::set_level_salt`].
    pub(crate) fn level_salt(&self) -> Result<[u8; 32]> {
        salt(&self.conn())
    }

    /// Something in a peer's list of `community`'s discussion was passed
    /// by because newcomers' talk is under pressure here ([`note_newcomers_short`]).
    pub(crate) fn newcomers_passed_by(&self, community: &CommunityId) -> Result<()> {
        note_newcomers_short(&self.conn(), &community.to_string())
    }

    /// Newcomers' replies in a peer's list of `community`'s discussion came,
    /// and couldn't be stored since what they lack didn't, with no room in
    /// `room` to wait in (`community_discussion::newcomers_refused`).
    pub(crate) fn newcomers_left_out(
        &self,
        community: &CommunityId,
        room: &DiscussionRoom,
    ) -> Result<()> {
        newcomers_refused(&self.conn(), community, room, 0)
    }

    /// How often `community` was short of room for newcomers' talk since
    /// this node started ([`note_newcomers_short`]).
    pub(crate) fn newcomers_short(&self, community: &CommunityId) -> Result<i64> {
        Ok(self
            .conn()
            .prepare_cached("SELECT times FROM newcomers_short WHERE community = ?1")?
            .query_row(params![community.to_string()], |r| r.get(0))
            .optional()?
            .unwrap_or(0))
    }

    /// Whether newcomers hold their tenth of `community`'s discussion in
    /// `room` ([`DiscussionRoom::newcomers_full`]), and if so whether
    /// they're under pressure there ([`DiscussionRoom::newcomers_pressed`]).
    pub(crate) fn newcomers_full(
        &self,
        community: &CommunityId,
        room: &DiscussionRoom,
    ) -> Result<Option<bool>> {
        let held = held(&self.conn(), &community.to_string())?.newcomers_hold();
        Ok(room
            .newcomers_full(held)
            .then(|| room.newcomers_pressed(held)))
    }

    /// Whether this node's store would refuse the reply `id` that
    /// `author` signed at `published_ms`, if it came from a list now: the
    /// node passes it by in that list without fetching it (6.0f, amended
    /// 2026-12-30). `room` is what the budget would give it, and `owner`
    /// whose node this is.
    ///
    /// The answer is the store's own rule run dry ([`Level`]): newcomers
    /// hold their tenth, what's free is less than it takes, those who hold
    /// more than the author would with it haven't enough to give that may
    /// go, and the author has no older reply here whose place it could
    /// take. One of whom nothing is here brings their declaration, which
    /// is counted with it: so it's asked of each entry, and not once of
    /// the room. A list's entry gives no size, so it's asked about as the
    /// largest reaction there is ([`ASKED_AS`]): only a larger reply, which
    /// takes words, may be fetched and refused for its size. Nothing about
    /// the reply is written down: the next time it's offered the question
    /// is asked again, of what the node holds then.
    ///
    /// Not asked of a reply that may be a member's by what this node
    /// knows of its author, nor of one by an author whose standing is
    /// about to be worked out again, as when the voucher that makes them
    /// a member came in this round. Nor of the owner's.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn discussion_would_refuse(
        &self,
        community: &CommunityId,
        author: &iroh::PublicKey,
        published_ms: i64,
        id: &ObjectId,
        room: &DiscussionRoom,
        owner: &iroh::PublicKey,
        now: i64,
    ) -> Result<bool> {
        let asked = Asked {
            community,
            author,
            published_ms,
            id,
            bytes: ASKED_AS,
            entry: GONE_BYTES,
            declared: None,
            now,
        };
        self.would_refuse(&asked, room, owner)
    }

    /// [`Db::discussion_would_refuse`], of a reply that takes `asked.bytes`.
    fn would_refuse(
        &self,
        asked: &Asked,
        room: &DiscussionRoom,
        owner: &iroh::PublicKey,
    ) -> Result<bool> {
        let Asked {
            community, author, ..
        } = *asked;
        let conn = self.conn();
        let c = community.to_string();
        if author == owner || !room.newcomers_full(held(&conn, &c)?.newcomers_hold()) {
            return Ok(false);
        }
        let by = author.to_string();
        let unsettled: bool = conn
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM community_standing_dirty
                                WHERE community = ?1 AND identity IN (?2, '*'))",
            )?
            .query_row(params![c, by], |r| r.get(0))?;
        if unsettled || may_be_a_members(&conn, community, author, asked.published_ms)? {
            return Ok(false);
        }
        self.level_refuses(&conn, asked, room, Some(&owner.to_string()))
    }

    /// Whether the level refuses the reply `asked` past the newcomers'
    /// tenth: those who hold more than its author would with it haven't
    /// enough to give that may go, and its author has no older reply whose
    /// place it could take ([`Level`]). `room` is what the budget would
    /// give it.
    ///
    /// By what `conn` holds, which mustn't have been changed in a
    /// transaction that's still open: the level is worked out once for all
    /// that's asked while nothing changes.
    pub(super) fn level_refuses(
        &self,
        conn: &Connection,
        asked: &Asked,
        room: &DiscussionRoom,
        owner: Option<&str>,
    ) -> Result<bool> {
        let (c, by) = (asked.community.to_string(), asked.author.to_string());
        add_up(conn, &c)?;
        let changes: i64 = conn
            .prepare_cached("SELECT changes FROM newcomers_level")?
            .query_row([], |r| r.get(0))?;
        let mut levels = self.levels.lock().unwrap_or_else(|e| e.into_inner());
        if levels
            .get(asked.community)
            .is_none_or(|known| known.changes != changes)
        {
            let known = KnownLevel::read(conn, &c, owner, changes)?;
            levels.insert(*asked.community, known);
        }
        let Some(level) = levels.get_mut(asked.community) else {
            return Ok(false);
        };
        let holds = held_by(conn, &c, &by)?;
        // One that went takes nobody's place, its own author's neither,
        // before there was room for it. By the date that was signed, and
        // beside its author's others as said now if that's ahead: as the
        // store has it.
        let id = asked.id.to_string();
        let dated = (asked.published_ms, id.as_str());
        let comes = Comes {
            author: &by,
            dated,
            bytes: asked.bytes,
        };
        let behind = !room.looked_for && community_horizon::is_behind(conn, &c, &comes, asked.now)?;
        let fits = |level: &KnownLevel, bytes: u64| {
            let need = bytes.saturating_sub(room.free);
            need == 0 || (!behind && level.could_give(&by, holds + bytes, need, asked.entry))
        };
        if fits(level, asked.bytes) {
            let brings_none = match asked.declared {
                Some(declared) => declared,
                None => heard(conn, &c, &by)? || level.declared(conn, &c, &by)?,
            };
            if brings_none || fits(level, asked.bytes + SMALLEST_DECLARATION) {
                return Ok(false);
            }
        }
        let as_it_comes = (asked.published_ms.min(asked.now), id.as_str());
        Ok(behind || !has_older_tip(conn, &c, &by, as_it_comes)?)
    }
}

#[cfg(test)]
pub(in crate::db) mod tests {
    use std::collections::{BTreeSet, HashMap};

    use iroh::{PublicKey, SecretKey};
    use osp_proto::{
        Payload, SignedObject,
        community::{CommunityBody, CommunityDelete, CommunityRecord, Participation},
        reply::{Reply, ReplyText, SALT_BYTES},
        standing::{IssuerBasis, WALK_BATCH},
    };
    use tempfile::TempDir;

    use super::*;
    use crate::community::Received;
    use crate::db::community::{Came, Draw};
    use crate::db::community_budget::Admission;
    use crate::db::community_discussion::{
        Discussion, LEAST_AGAIN, Part,
        tests::{ENTRY, admit, founding, frees, room, size, taken, waits},
    };
    use crate::db::community_line::{Above, LineCame, LineFor};
    use crate::db::community_placements::tests::{HOUR, at, held, take};
    use crate::db::community_reading::{WentForRoom, gone_room, note_let_go};
    use crate::db::community_replies::tests::{
        Said, Talk, declare, from_peer, hear, hear_with, listening, say, take_back, talk,
    };
    use crate::db::community_walk::tests::{key, voucher};

    /// How many of the emoji below a reply that names no basis may hold.
    const EMOJI: u64 = (osp_proto::emoji::MAX_EMOJI_BYTES / 4) as u64;

    /// Someone who isn't a member of Gardeners.
    pub(in crate::db) struct Newcomer {
        pub(in crate::db) key: SecretKey,
        pub(in crate::db) declaration: SignedObject,
    }

    impl Newcomer {
        pub(in crate::db) fn new(t: &Talk, n: u8) -> Newcomer {
            let key = key(n);
            let declaration = declare(&key, t, at(1));
            Newcomer { key, declaration }
        }

        pub(in crate::db) fn is(&self) -> PublicKey {
            self.key.public()
        }

        pub(in crate::db) fn says(
            &self,
            t: &Talk,
            under: Option<&Said>,
            text: &str,
            at: i64,
        ) -> Said {
            say(&self.key, t, under, &self.declaration, None, text, at)
        }
    }

    /// The basis of someone Alice alone vouched for, which `db` has and has
    /// walked: what they write on it may be words, and is a newcomer's.
    pub(in crate::db) fn vouched_by_alice(
        db: &Db,
        t: &Talk,
        who: &Newcomer,
        now: i64,
    ) -> Option<IssuerBasis> {
        let voucher = voucher(&t.w.alice, t.w.c, &who.key, &[], 2);
        take(db, &voucher, now).unwrap();
        db.walk_vouchers(&t.w.c, WALK_BATCH, now).unwrap();
        db.refresh_standing(&t.w.c, now).unwrap();
        Some(IssuerBasis::Vouchers {
            vouchers: vec![voucher.id()],
        })
    }

    /// Whose node it is, where that's nobody who writes here.
    pub(in crate::db) fn jo() -> PublicKey {
        key(90).public()
    }

    /// The author and the date a list's entry for `said` gives.
    pub(in crate::db) fn entry(said: &Said) -> (PublicKey, i64) {
        let Payload::Community(record) = said.0.stored_payload().unwrap() else {
            panic!("not a community's record");
        };
        let dated = osp_proto::parse_rfc3339_ms(&record.published).unwrap();
        (record.actor, dated)
    }

    /// Whether `owner`'s node passes `said` by when a list offers it.
    pub(in crate::db) fn passes(
        db: &Db,
        t: &Talk,
        said: &Said,
        room: &DiscussionRoom,
        owner: &PublicKey,
    ) -> bool {
        let (author, dated) = entry(said);
        let id = said.0.id();
        db.discussion_would_refuse(&t.w.c, &author, dated, &id, room, owner, i64::MAX)
            .unwrap()
    }

    /// Whether the store of `owner`'s node is certain to refuse `said`,
    /// whatever it takes: the same question, of the smallest reply there
    /// is.
    fn surely_refused(
        db: &Db,
        t: &Talk,
        said: &Said,
        room: &DiscussionRoom,
        owner: &PublicKey,
    ) -> bool {
        let (author, published_ms) = entry(said);
        let asked = Asked {
            community: &t.w.c,
            author: &author,
            published_ms,
            id: &said.0.id(),
            bytes: SMALLEST_REPLY,
            entry: 0,
            declared: None,
            now: i64::MAX,
        };
        db.would_refuse(&asked, room, owner).unwrap()
    }

    /// Whether `said` is under a newcomer's reply that's held, which
    /// doesn't go for it.
    fn under_a_newcomers(conn: &Connection, said: &Said) -> bool {
        let said = serde_json::to_string(&said.0).unwrap();
        match community_replies::parsed(&said).unwrap().body {
            CommunityBody::Reply(Reply {
                parent: Some(above),
                ..
            }) => newcomers_reply_by(conn, &above.to_string())
                .unwrap()
                .is_some(),
            _ => false,
        }
    }

    /// Taken with its author's declaration or not at all, as one that a
    /// pull has in hand is, on `owner`'s node.
    fn with_declaration(
        db: &Db,
        said: &Said,
        by: &Newcomer,
        owner: &PublicKey,
        room: DiscussionRoom,
        now: i64,
    ) -> Received {
        let admission = Admission {
            discussion: Some(room),
            owner: Some(owner.to_string()),
            ..Admission::default()
        };
        let reply = Above {
            obj: said.0.clone(),
            beside: Some(Came::Text(said.1.clone())),
            delete: None,
        };
        let bytes = size(said) + serde_json::to_string(&by.declaration).unwrap().len() as u64;
        let Payload::Community(record) = said.0.stored_payload().unwrap() else {
            panic!("not a community's record");
        };
        let (came, _) = db
            .receive_line(
                &record.community.unwrap(),
                &said.0.id(),
                LineFor::Itself,
                HashMap::from([(said.0.id(), reply)]),
                std::slice::from_ref(&by.declaration),
                bytes,
                key(99).public(),
                now,
                |o| o.verify(),
                &admission,
            )
            .unwrap();
        match came {
            LineCame::Stored { woke } => Received::Stored { woke },
            LineCame::Refused(_, why) => why.unwrap(),
            other => panic!("{other:?}"),
        }
    }

    /// What comes of `said` when a pull brings it to Jo's node: looked at,
    /// and then, if that's what it lacks, with its author's declaration.
    pub(in crate::db) fn offered_with(
        db: &Db,
        said: &Said,
        by: &Newcomer,
        room: DiscussionRoom,
        now: i64,
    ) -> Received {
        let admission = Admission {
            discussion: Some(room),
            in_hand: true,
            ..Admission::default()
        };
        let got = db
            .receive_admitted_with(
                &said.0,
                Some(&Came::Text(said.1.clone())),
                Some(key(99).public()),
                now,
                |o| o.verify(),
                Some(&admission),
            )
            .unwrap()
            .received;
        match got {
            Received::NoRoomToWait { .. } | Received::Waiting { .. } => {
                with_declaration(db, said, by, &jo(), room, now)
            }
            // What the store says before any fetch, it says with the
            // declaration here too.
            Received::NoRoom { .. } => {
                let too = with_declaration(db, said, by, &jo(), room, now);
                assert_eq!(too, got);
                got
            }
            _ => got,
        }
    }

    /// The thread has as many entries of newcomers' replies that went as
    /// fit in `half`: once one more goes it keeps none. They're of others by
    /// the author of `like`.
    fn entries_full(db: &Db, t: &Talk, like: &Said, half: u64, now: i64) {
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        let id = like.0.id().to_string();
        for n in 0..gone_room(half, Part::Newcomers) {
            let went = WentForRoom {
                id: &format!("{n:02x}{}", &id[2..]),
                thread: &t.thread.to_string(),
                author: &entry(like).0.to_string(),
                published_ms: at(2),
                part: Part::Newcomers,
            };
            assert!(note_let_go(&tx, &t.w.c.to_string(), &went, half, now).unwrap());
        }
        tx.commit().unwrap();
    }

    /// Everything of the talk that's held and that waits, by ID.
    pub(in crate::db) fn holdings(db: &Db) -> BTreeSet<String> {
        db.conn()
            .prepare("SELECT id FROM community_replies UNION ALL SELECT id FROM community_pending")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// When this node let `said` go for room, by the entry it keeps.
    fn went(db: &Db, said: &Said) -> Option<i64> {
        db.conn()
            .query_row(
                "SELECT gone_ms FROM community_replies_gone WHERE reply = unhex(?1)",
                params![said.0.id().to_string()],
                |r| r.get(0),
            )
            .optional()
            .unwrap()
    }

    fn by_id(said: &[Said]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..said.len()).collect();
        order.sort_by_key(|n| said[*n].0.id().to_string());
        order
    }

    /// The `n`th of 64 emoji that all take as many bytes.
    fn animal(n: u32) -> String {
        char::from_u32(0x1f400 + n % 64).unwrap().into()
    }

    /// A node that heard `said` in its order, the first of each author
    /// with their declaration: in room that's free for the first `fit`,
    /// and in `full` from there on. It has worked out who is a member, as
    /// a node does each round.
    fn flooded(
        t: &Talk,
        said: &[(&Newcomer, Said)],
        fit: usize,
        full: DiscussionRoom,
        now: i64,
    ) -> (TempDir, Db) {
        let (dir, db) = listening(t);
        let free = DiscussionRoom {
            free: u64::MAX,
            ..full
        };
        for (n, (who, said)) in said.iter().enumerate() {
            let room = if n < fit { free } else { full };
            admit(&db, said, room, now);
            if !held(&db, &who.declaration) && waits(&db, said) {
                from_peer(&db, &who.declaration, now).unwrap();
            }
        }
        db.refresh_standing(&t.w.c, now).unwrap();
        (dir, db)
    }

    /// Three identities of Mallory's with eight reactions each, Ned with
    /// one reply and Nora with two, as they're dated; and the room whose
    /// newcomers' tenth holds nine of them, with nothing free but what
    /// the entry of one that goes takes.
    fn a_flood(t: &Talk, people: &[Newcomer; 5]) -> (Vec<Said>, DiscussionRoom) {
        let [a, b, c, ned, nora] = people;
        let mut said = vec![
            (at(2), ned.says(t, None, "🌱", at(2))),
            (at(3) + 45, nora.says(t, None, "🍅", at(3) + 45)),
            (at(3) + 46, nora.says(t, None, "🥕", at(3) + 46)),
        ];
        for n in 0..8 {
            for (i, hers) in [a, b, c].into_iter().enumerate() {
                let dated = at(3) + 10 * n + i as i64;
                said.push((dated, hers.says(t, None, "🔥", dated)));
            }
        }
        said.sort_by_key(|(dated, _)| *dated);
        let said: Vec<Said> = said.into_iter().map(|(_, said)| said).collect();
        let full = room(10 * (9 * size(&said[0]) + 8), ENTRY);
        (said, full)
    }

    fn with_writers<'a>(people: &'a [Newcomer], said: &[Said]) -> Vec<(&'a Newcomer, Said)> {
        said.iter()
            .map(|s| {
                let (author, _) = entry(s);
                let who = people.iter().find(|p| p.is() == author).unwrap();
                (who, s.clone())
            })
            .collect()
    }

    /// What a list's entry is decided for: the smallest reply there is to
    /// offer, by one whose declaration is the smallest. Everything in it is
    /// as short as it can be: the date to the second, one character of two
    /// bytes, no parent and no basis. A reply that was taken back is held
    /// in less, and comes with its delete, which takes more than the text.
    #[test]
    fn no_reply_takes_less_room_than_the_smallest() {
        let t = talk();
        let mallory = key(40);
        let shortest = |at: i64, body: CommunityBody| {
            let date = osp_proto::rfc3339_from_ms(at as u64);
            let record = CommunityRecord {
                actor: mallory.public(),
                published: date.trim_end_matches(".000Z").into(),
                community: Some(t.w.c),
                body,
            };
            SignedObject::sign(&mallory, &Payload::Community(record)).unwrap()
        };
        let declaration = shortest(at(2), CommunityBody::Participation(Participation {}));
        let declared = serde_json::to_string(&declaration).unwrap().len() as u64;
        assert_eq!(declared, SMALLEST_DECLARATION);
        let text = ReplyText::new([7; SALT_BYTES], "©");
        assert!(osp_proto::emoji::emoji_only("©") && !osp_proto::emoji::emoji_only("7"));
        let reply = shortest(
            at(3),
            CommunityBody::Reply(Reply {
                thread: t.thread,
                parent: None,
                declaration: declaration.id(),
                basis: None,
                text: text.hash().unwrap(),
                profile: false,
            }),
        );
        let smallest = (reply.clone(), text);
        let back = shortest(
            at(4),
            CommunityBody::Delete(CommunityDelete::own(reply.id())),
        );
        let now = at(5);
        let takes = |taken_back: bool| {
            let (_dir, db) = listening(&t);
            match taken_back {
                true => _ = from_peer(&db, &back, now).unwrap(),
                false => _ = hear(&db, &smallest, now).unwrap(),
            }
            from_peer(&db, &reply, now).unwrap();
            from_peer(&db, &declaration, now).unwrap();
            assert!(held(&db, &reply));
            let holds = db.discussion_bytes(&t.w.c).unwrap();
            (holds.newcomers, holds.deletes)
        };
        assert_eq!(takes(false), (SMALLEST_REPLY, 0));
        let (record, delete) = takes(true);
        assert!(record < SMALLEST_REPLY && record + delete > SMALLEST_REPLY);
        // The same reaction as most come, and one under a reply.
        let usual = say(&mallory, &t, None, &declaration, None, "👍", at(3));
        let under = say(&mallory, &t, Some(&usual), &declaration, None, "👍", at(3));
        eprintln!(
            "the smallest reply takes {SMALLEST_REPLY} bytes, a reaction to a post {}, one to a \
             reply {}; one taken back {record}, with {delete} for its delete",
            size(&usual),
            size(&under)
        );
        assert!(size(&usual) > SMALLEST_REPLY && size(&under) > size(&usual));
    }

    /// 6.0d, amended 2026-12-30: what newcomers hold past their tenth
    /// gives way from whoever holds the most, whatever wants the room.
    /// Mallory's identity holds ten reactions, and Ned one reply older
    /// than any of them. Kim's reply wants a little room: Mallory's
    /// oldest goes for it, and Ned keeps his only one. The same when a
    /// round fits the community to its room. Both took the oldest tip of
    /// any newcomer, which was Ned's; the next peer's list offered it
    /// again, and it came back in the place of one of Mallory's.
    #[test]
    fn what_newcomers_hold_past_their_tenth_gives_way_from_whoever_holds_the_most() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, mallory, ned) = (t.w.c, &t.w.kim, &t.w.mallory, key(50));
        let [kim_s, mallory_s, ned_s] = [kim, mallory, &ned].map(|k| declare(k, &t, at(1)));
        let now = at(9);
        let word = |n: i64| {
            let text = format!("Row {n}");
            say(kim, &t, None, &kim_s, founding(), &text, at(4) + n)
        };
        let neds = say(&ned, &t, None, &ned_s, None, "🌱", at(2));
        let hers: Vec<Said> = (0..10)
            .map(|n| say(mallory, &t, None, &mallory_s, None, "🔥", at(3) + n))
            .collect();
        hear_with(&db, &word(1), &kim_s, now).unwrap();
        hear_with(&db, &neds, &ned_s, now).unwrap();
        hear_with(&db, &hers[0], &mallory_s, now).unwrap();
        for x in &hers[1..] {
            hear(&db, x, now).unwrap();
        }
        // The newcomers' tenth holds three reactions.
        let half = 10 * 3 * size(&hers[0]);

        // Kim's second, short of a byte.
        let m = word(2);
        assert!(taken(&db, &m, room(half, size(&m) - 1), now));
        assert!(held(&db, &neds.0), "Ned's only reply stays");
        assert!(!held(&db, &hers[0].0), "Mallory's oldest went");

        // A round fits the community to its room, short of a byte.
        let talk = Discussion {
            owner: None,
            half,
            now,
        };
        let gave = db.ask_for_room(&talk, &c, 1, false).unwrap().unwrap();
        assert!(gave.removed >= frees(&hers[1]));
        assert!(held(&db, &neds.0), "Ned's only reply stays");
        assert!(!held(&db, &hers[1].0), "Mallory's next oldest went");
        for x in &hers[2..] {
            assert!(held(&db, &x.0));
        }
        db.discussion_bytes(&c).unwrap();
    }

    /// 6.0d, amended 2026-12-30: a newcomer's reply never takes the place
    /// of a newer one of its own author. Mallory's identity holds the
    /// most, and her oldest went for her fourth. The next peer's list
    /// offers it again: it finds no room. It took the place of her next
    /// oldest, which the list after that offered, and so on for as many
    /// lists as there were. Her newest still comes, in the place of the
    /// oldest she has here.
    #[test]
    fn a_newcomers_reply_never_takes_the_place_of_a_newer_one_of_its_own_author() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let mallory = &t.w.mallory;
        let mallory_s = declare(mallory, &t, at(1));
        let now = at(9);
        let hers: Vec<Said> = (0..5)
            .map(|n| say(mallory, &t, None, &mallory_s, None, "🔥", at(3) + n))
            .collect();
        hear_with(&db, &hers[0], &mallory_s, now).unwrap();
        for x in &hers[1..3] {
            hear(&db, x, now).unwrap();
        }
        // The newcomers' tenth holds two, and nothing is free but the
        // room of the entry a reply that goes leaves.
        let full = room(10 * (2 * size(&hers[0]) + 8), ENTRY);
        let holds =
            || -> Vec<usize> { (0..hers.len()).filter(|n| held(&db, &hers[*n].0)).collect() };
        assert!(taken(&db, &hers[3], full, now));
        assert_eq!(holds(), [1, 2, 3], "her oldest went for her fourth");

        let got = admit(&db, &hers[0], full, now);
        assert_eq!(got.received, Received::NoRoom { essential: false });
        assert_eq!(holds(), [1, 2, 3], "it takes no newer one's place");

        assert!(taken(&db, &hers[4], full, now));
        assert_eq!(holds(), [2, 3, 4], "her newest came in the oldest's");
        db.discussion_bytes(&t.w.c).unwrap();
    }

    /// 6.0c, for newcomers from 2026-12-30: a reply let go isn't taken
    /// again while the room is as it was. Mallory floods Gardeners under
    /// three identities, and Ned and Nora write. Then every peer's list
    /// offers each reply that went once more, in whatever order it stored
    /// them: the node would pass each by, and its store takes none. Ned
    /// and Nora kept theirs. Once there's room, every one comes.
    #[test]
    fn a_reply_that_went_past_the_level_comes_back_only_when_there_is_room() {
        let t = talk();
        let now = at(9);
        let people = [60, 61, 62, 63, 64].map(|n| Newcomer::new(&t, n));
        let (said, full) = a_flood(&t, &people);
        let (_dir, db) = flooded(&t, &with_writers(&people, &said), 9, full, now);

        let here = |s: &Said| held(&db, &s.0);
        for s in &said {
            let (author, _) = entry(s);
            if author == people[3].is() || author == people[4].is() {
                assert!(here(s), "Ned's and Nora's stay");
            }
        }
        let gone: Vec<Said> = said.iter().filter(|s| !here(s)).cloned().collect();
        assert_eq!(gone.len(), said.len() - 9);
        let before = holdings(&db);
        let mut orders = vec![by_id(&gone), (0..gone.len()).collect::<Vec<_>>()];
        orders.push((0..gone.len()).rev().collect());
        for order in orders {
            for n in order {
                assert!(passes(&db, &t, &gone[n], &full, &jo()));
                let got = admit(&db, &gone[n], full, now);
                assert_eq!(got.received, Received::NoRoom { essential: false });
                assert_eq!(holdings(&db), before, "nothing went for it");
            }
        }

        let given = DiscussionRoom {
            free: u64::MAX,
            ..full
        };
        for s in &gone {
            assert!(!passes(&db, &t, s, &given, &jo()));
            assert!(taken(&db, s, given, now));
        }
        assert!(said.iter().all(here));
        db.discussion_bytes(&t.w.c).unwrap();
    }

    /// What gave way isn't taken back since its author gave more than was
    /// needed, with the sizes of the node this was found on (Nia's, in the
    /// formal round of 2026-12-31). Quin has words of many lengths there,
    /// 21,292 bytes of them, and Mallory's identities ten reactions each,
    /// 9,470 bytes. Members write, and eight of Quin's go one after the
    /// other, the oldest first. The last was long: he's left with 7,519.
    ///
    /// Then lists offer the eight again, with 1,063 bytes free. By who holds
    /// how much, the first of them had its place: with its 1,337 bytes he'd
    /// have less than each of Mallory's. It took one of theirs, and each of
    /// the next took the one before's. What he says next still comes in
    /// another's place, and the eight come once there's room.
    #[test]
    fn what_went_isnt_taken_back_for_its_author_gave_more_than_was_needed() {
        let t = talk();
        let now = at(9);
        let (_dir, db) = listening(&t);
        let wide = room(1 << 30, 1 << 30);
        let kim_s = declare(&t.w.kim, &t, at(1));
        let kims = |n: i64| {
            let text = format!("Row {n}");
            say(&t.w.kim, &t, None, &kim_s, founding(), &text, at(2) + n)
        };
        let top = kims(0);
        hear_with(&db, &top, &kim_s, now).unwrap();
        let quin = Newcomer::new(&t, 50);
        let basis = vouched_by_alice(&db, &t, &quin, now);
        let words = |n: i64, bytes: u64| {
            let of = |text: &str| {
                let (key, declared) = (&quin.key, &quin.declaration);
                say(key, &t, None, declared, basis.clone(), text, at(3) + n)
            };
            let said = of(&"a".repeat((bytes - size(&of(""))) as usize));
            assert_eq!(size(&said), bytes);
            said
        };
        let went = [1_337, 1_733, 1_584, 1_776, 1_848, 1_483, 1_584, 2_428];
        let went: Vec<Said> = (0..).zip(went).map(|(n, bytes)| words(n, bytes)).collect();
        // Said the day after: nobody new says more than ten things a day.
        let stay = [1_900, 1_873, 1_873, 1_873];
        let stay: Vec<Said> = (DAY_MS..)
            .zip(stay)
            .map(|(n, bytes)| words(n, bytes))
            .collect();
        for said in stay.iter().chain(&went) {
            offered_with(&db, said, &quin, wide, now);
        }
        let hers: Vec<Newcomer> = (60..64).map(|n| Newcomer::new(&t, n)).collect();
        for n in 0..10 {
            for who in &hers {
                let said = who.says(&t, Some(&top), "🔥", at(5) + n);
                offered_with(&db, &said, who, wide, now);
            }
        }
        db.refresh_standing(&t.w.c, now).unwrap();
        let c = t.w.c.to_string();
        let holds = |who: &Newcomer| {
            let conn = db.conn();
            add_up(&conn, &c).unwrap();
            held_by(&conn, &c, &who.is().to_string()).unwrap()
        };
        assert_eq!((holds(&quin), holds(&hers[0])), (21_292, 9_470));

        // Members write, each a byte more than is free.
        let half = 100_000;
        for (n, said) in (1..).zip(&went) {
            let members = kims(n);
            assert!(taken(&db, &members, room(half, size(&members) - 1), now));
            assert!(!held(&db, &said.0), "reply {n} of Quin's goes for it");
        }
        assert_eq!((holds(&quin), holds(&hers[3])), (7_519, 9_470));

        let full = room(half, 1_063);
        let before = holdings(&db);
        for list in 0..3 {
            for (n, said) in went.iter().enumerate() {
                let passed = passes(&db, &t, said, &full, &jo());
                let got = admit(&db, said, full, now);
                assert_eq!(
                    got.received,
                    Received::NoRoom { essential: false },
                    "reply {n} of Quin's, {} bytes, from list {list}",
                    size(said)
                );
                assert!(passed, "and it isn't fetched");
                assert_eq!(holdings(&db), before, "nothing went for it");
            }
        }

        let next = words(2 * DAY_MS, 1_500);
        assert!(!passes(&db, &t, &next, &full, &jo()));
        assert!(taken(&db, &next, full, now), "what he says next comes");
        assert!(stay.iter().all(|said| held(&db, &said.0)));
        assert_eq!(holds(&quin), 9_019);
        for said in &went {
            assert!(taken(&db, said, wide, now), "and the rest with room");
        }
        db.discussion_bytes(&t.w.c).unwrap();
    }

    /// A flood written as chains takes no more from people than any other.
    /// Mallory's twenty identities write two hundred reactions a day, each
    /// under the last, so only the last of them may go: the newest one of
    /// whoever wrote it. Three people react beside it. On the third day, in
    /// room for a hundred and forty, each of them has as much here as one of
    /// hers does.
    ///
    /// By who has the most *newer* talk beside what may go, which was
    /// approved on 2026-12-31 and isn't the rule, her chain stays and people
    /// keep one reaction each.
    #[test]
    fn a_flood_in_chains_leaves_people_their_part() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let [people, hers] = [50..53, 60..80]
            .map(|who| who.map(|n| Newcomer::new(&t, n)).collect::<Vec<Newcomer>>());
        db.refresh_standing(&t.w.c, at(9)).unwrap();
        let says = |who: &Newcomer, under: Option<&Said>, now: i64| {
            let said = who.says(&t, under, "🔥", now);
            let held = db.discussion_bytes(&t.w.c).unwrap().all();
            let full = room(200_000, 120_000u64.saturating_sub(held));
            offered_with(&db, &said, who, full, now);
            said
        };
        let mut last = None;
        for minute in 1..=3 * 200i64 {
            let now = at(3 + (minute - 1) / 200) + (1 + (minute - 1) % 200) * 60_000;
            // If the end of her chain went, she begins another.
            last = last.filter(|last: &Said| held(&db, &last.0));
            let who = &hers[minute as usize % hers.len()];
            last = Some(says(who, last.as_ref(), now));
            if minute % 25 == 0 {
                let who = &people[minute as usize / 25 % people.len()];
                says(who, None, now + 1);
            }
        }
        let each = |who: &[Newcomer]| -> u64 {
            let (conn, c) = (db.conn(), t.w.c.to_string());
            let held = who
                .iter()
                .map(|who| held_by(&conn, &c, &who.is().to_string()));
            held.map(Result::unwrap).sum::<u64>() / who.len() as u64
        };
        let (person, identity) = (each(&people), each(&hers));
        eprintln!("a person has {person} bytes here, and one of Mallory's {identity}");
        assert!(person > 4_000 && 10 * person > 9 * identity);
    }

    /// The question before a fetch is the store's own rule, over holdings
    /// made at random: newcomers with few and many replies of all sizes,
    /// replies on one date, chains, replies that wait for a declaration or
    /// for the reply above them, a member's that waits, the owner's own,
    /// and one that was taken back.
    ///
    /// Asked about the smallest reply there is, what it refuses is what
    /// the store refuses, whatever the reply takes. Asked about the largest
    /// reaction, as a list's entries are, it refuses that and more, and a
    /// reaction it doesn't refuse is taken. There are two exceptions, which
    /// a list can't tell: the reply that would go for it is the one it's
    /// under, or is an older one of its own author's and too small. The
    /// test says how often each comes out.
    #[test]
    fn the_store_refuses_before_a_fetch_only_what_it_would_refuse_after() {
        let t = talk();
        let now = at(9);
        let kim = &t.w.kim;
        let kim_s = declare(kim, &t, at(1));
        let people: Vec<Newcomer> = (60..68).map(|n| Newcomer::new(&t, n)).collect();
        // The node is the first one's, and nobody has heard of the last
        // before the lists offer what they wrote.
        let owner = people[0].is();
        let offered = |db: &Db, said: &Said, room: DiscussionRoom| {
            let admission = Admission {
                discussion: Some(room),
                owner: Some(owner.to_string()),
                in_hand: true,
                ..Admission::default()
            };
            db.receive_admitted_with(
                &said.0,
                Some(&Came::Text(said.1.clone())),
                Some(key(99).public()),
                now,
                |o| o.verify(),
                Some(&admission),
            )
            .unwrap()
            .received
        };
        let (mut passed, mut just_fits, mut came, mut in_vain, mut unheard) = (0, 0, 0, 0, 0);
        for seed in 1..=30u64 {
            let mut draw = Draw(seed * 7919);
            let (_dir, db) = listening(&t);
            db.set_level_salt(&[seed as u8; 32]).unwrap();
            let free = room(1 << 30, 1 << 30);
            // Under one that's held, or at the top: never dated before
            // the one it answers.
            let write = |db: &Db, said: &[Said], draw: &mut Draw, who: usize| -> Said {
                let mut dated = at(3) + draw.below(3) as i64 * DAY_MS + draw.below(6) as i64;
                let under = said
                    .get(draw.below(2 * said.len() as u64 + 1) as usize)
                    .filter(|above| held(db, &above.0));
                if let Some(above) = under {
                    dated = dated.max(entry(above).1);
                }
                match people.get(who) {
                    // Emoji alone, as a reply on no basis is.
                    Some(newcomer) => {
                        let text = "🌱".repeat(1 + draw.below(EMOJI) as usize);
                        newcomer.says(&t, under, &text, dated)
                    }
                    None => {
                        let text = "Tomatoes ".repeat(1 + draw.below(60) as usize);
                        say(kim, &t, under, &kim_s, founding(), &text, dated)
                    }
                }
            };
            let mut said: Vec<Said> = Vec::new();
            for (n, who) in people[..5].iter().enumerate() {
                let first = write(&db, &said, &mut draw, n);
                offered(&db, &first, free);
                from_peer(&db, &who.declaration, now).unwrap();
                said.push(first);
            }
            // In every other world Kim's declaration is here too, and
            // her answers bring what's above them into the members' part.
            if seed % 2 == 0 {
                let first = write(&db, &said, &mut draw, people.len());
                offered(&db, &first, free);
                from_peer(&db, &kim_s, now).unwrap();
                said.push(first);
            }
            for _ in 0..8 + draw.below(20) {
                let who = match draw.one_in(6) {
                    true => people.len(),
                    // More of one than of the others.
                    false => (draw.below(4) * draw.below(3)) as usize,
                };
                let next = write(&db, &said, &mut draw, who);
                offered(&db, &next, free);
                said.push(next);
            }
            // In every third, more of one than anybody holds waits for a
            // declaration that hasn't come.
            if seed % 3 == 0 {
                for _ in 0..8 {
                    let next = write(&db, &said, &mut draw, people.len() - 1);
                    offered(&db, &next, free);
                }
            }
            let back = &said[draw.below(5) as usize];
            let (author, _) = entry(back);
            let by = people.iter().find(|p| p.is() == author).unwrap();
            from_peer(&db, &take_back(&by.key, &t, back, at(6)), now).unwrap();
            db.mark_own_replies(&owner).unwrap();
            db.refresh_standing(&t.w.c, now).unwrap();

            for _ in 0..30 {
                let holds = db.discussion_bytes(&t.w.c).unwrap().newcomers_hold();
                let half = 10 * holds * (40 + draw.below(60)) / 100;
                let full = room(half, draw.below(SMALLEST_REPLY));
                let who = 1 + draw.below(people.len() as u64 - 1) as usize;
                let next = write(&db, &said, &mut draw, who);
                let (author, dated) = entry(&next);
                // As a pull does, it's asked of no record that is here,
                // nor of one whose author's day is full.
                if db.community_has(&next.0.id()).unwrap()
                    || db.discussion_day_full(&t.w.c, &author, dated).unwrap()
                {
                    continue;
                }
                let before = holdings(&db);
                let pass = passes(&db, &t, &next, &full, &owner);
                let certain = surely_refused(&db, &t, &next, &full, &owner);
                let mut got = offered(&db, &next, full);
                if let Received::NoRoomToWait { .. } = got {
                    let by = people.iter().find(|p| p.is() == author).unwrap();
                    assert_eq!(holdings(&db), before, "it takes no place to wait");
                    got = with_declaration(&db, &next, by, &owner, full, now);
                    unheard += 1;
                }
                let refused = matches!(got, Received::NoRoom { .. });
                assert!(refused || !certain, "seed {seed}: the store says {got:?}");
                assert!(pass || !certain, "seed {seed}");
                match (pass, refused) {
                    (true, true) => passed += 1,
                    (true, false) => just_fits += 1,
                    (false, false) => came += 1,
                    (false, true) => {
                        let dated = (dated, &*next.0.id().to_string());
                        let conn = db.conn();
                        let (c, by) = (t.w.c.to_string(), author.to_string());
                        assert!(
                            under_a_newcomers(&conn, &next)
                                || has_older_tip(&conn, &c, &by, dated).unwrap(),
                            "seed {seed}"
                        );
                        in_vain += 1;
                    }
                }
                match refused {
                    true => assert_eq!(holdings(&db), before, "seed {seed}"),
                    false => said.push(next),
                }
            }
        }
        eprintln!(
            "{passed} passed by, and {just_fits} that would just have fitted; {came} fetched and \
             taken, {in_vain} fetched and refused; {unheard} came with their author's declaration"
        );
        assert!(passed > 50 && just_fits > 5 && came > 50 && in_vain > 0 && unheard > 5);
    }

    /// Asking the store before a fetch writes nothing: the database is
    /// closed to writing while it's asked, and answers the same.
    #[test]
    fn asking_before_a_fetch_writes_nothing() {
        let t = talk();
        let now = at(9);
        let people = [60, 61, 62, 63, 64].map(|n| Newcomer::new(&t, n));
        let (said, full) = a_flood(&t, &people);
        let (_dir, db) = flooded(&t, &with_writers(&people, &said), 9, full, now);
        let before = holdings(&db);
        let written = db.conn().total_changes();
        db.conn().pragma_update(None, "query_only", true).unwrap();
        let mut passed = 0;
        for s in &said {
            let pass = passes(&db, &t, s, &full, &jo());
            assert!(pass || held(&db, &s.0));
            passed += usize::from(pass);
        }
        assert!(passed >= said.len() - 9);
        assert_eq!(db.newcomers_full(&t.w.c, &full).unwrap(), Some(true));
        assert_eq!(db.conn().total_changes(), written);
        db.conn().pragma_update(None, "query_only", false).unwrap();
        assert_eq!(holdings(&db), before);
    }

    /// With the entries of 2026-12-29: a reply that went has one entry,
    /// from when it went. Offered again it isn't taken, so its entry is
    /// neither ended nor made anew. It ends when the reply is here again.
    #[test]
    fn a_reply_that_goes_once_has_one_entry_and_it_isnt_made_again() {
        let t = talk();
        let now = at(9);
        let mallory = Newcomer::new(&t, 60);
        let said: Vec<Said> = (0..16)
            .map(|n| mallory.says(&t, None, "🔥", at(3) + n * 6 * HOUR))
            .collect();
        let full = room(10 * (12 * size(&said[0]) + 8), ENTRY);
        let hers: Vec<(&Newcomer, Said)> = said.iter().map(|s| (&mallory, s.clone())).collect();
        let (_dir, db) = flooded(&t, &hers, 12, full, now);
        let gone = &said[..4];
        for s in gone {
            assert_eq!(went(&db, s), Some(now));
        }
        for s in gone.iter().chain(gone) {
            assert!(!taken(&db, s, full, now + HOUR));
        }
        assert!(gone.iter().all(|s| went(&db, s) == Some(now)));
        assert!(said[4..].iter().all(|s| held(&db, &s.0)));
        assert!(said[4..].iter().all(|s| went(&db, s).is_none()));

        let given = DiscussionRoom {
            free: u64::MAX,
            ..full
        };
        assert!(taken(&db, &gone[0], given, now + 2 * HOUR));
        assert_eq!(went(&db, &gone[0]), None);
        db.discussion_bytes(&t.w.c).unwrap();
    }

    /// Replies with one date are told apart by their IDs, by the node
    /// before it fetches as by its store after. Mallory's eight all carry
    /// one date, and her identity has room for four: the four whose IDs
    /// come last stay, whichever order they came in, and of any other on
    /// that date only one with a later ID than the first of those comes.
    #[test]
    fn replies_with_one_date_are_told_apart_by_id_before_the_fetch_as_after() {
        let t = talk();
        let now = at(9);
        let mallory = Newcomer::new(&t, 60);
        let said: Vec<Said> = (10..18)
            .map(|n| mallory.says(&t, None, &animal(n), at(3)))
            .collect();
        let full = room(10 * (4 * size(&said[0]) + 8), ENTRY);
        let sorted = by_id(&said);
        let kept: Vec<usize> = sorted[4..].to_vec();
        let mut orders = vec![sorted.clone(), sorted.iter().rev().copied().collect()];
        orders.push((0..said.len()).collect());
        for order in orders {
            let hers: Vec<(&Newcomer, Said)> =
                order.iter().map(|n| (&mallory, said[*n].clone())).collect();
            let (_dir, db) = flooded(&t, &hers, 4, full, now);
            for (n, s) in said.iter().enumerate() {
                assert_eq!(held(&db, &s.0), kept.contains(&n), "{order:?}");
                if !kept.contains(&n) {
                    assert!(passes(&db, &t, s, &full, &jo()));
                }
            }
            let first = said[kept[0]].0.id().to_string();
            let (mut earlier, mut later) = (0, 0);
            for n in 20..60 {
                let other = mallory.says(&t, None, &animal(n), at(3));
                let before = other.0.id().to_string() < first;
                assert_eq!(passes(&db, &t, &other, &full, &jo()), before);
                if before {
                    assert!(!taken(&db, &other, full, now));
                    earlier += 1;
                } else if later == 0 {
                    // Taken in the first one's place, once: the next is
                    // held against another.
                    assert!(taken(&db, &other, full, now));
                    assert!(!held(&db, &said[kept[0]].0));
                    later += 1;
                    break;
                }
            }
            assert_eq!(later, 1);
            assert!(earlier < 40);
        }
    }

    /// Of identities that hold the same, the one that gives is settled by
    /// this node's secret. Ann, Ben and Cal hold two replies each, of the
    /// same size, and Kim's wants a little room. With one secret the same
    /// one gives at every start and whatever order they came in. With
    /// other secrets others do, so nobody can make a key that others
    /// always give before.
    #[test]
    fn at_equal_holdings_the_identity_that_gives_is_fixed_by_the_nodes_salt_and_not_by_its_key() {
        let t = talk();
        let now = at(9);
        let people = [60, 61, 62].map(|n| Newcomer::new(&t, n));
        let kim = &t.w.kim;
        let kim_s = declare(kim, &t, at(1));
        let kims = [1, 2].map(|n| {
            let text = format!("Row {n}");
            say(kim, &t, None, &kim_s, founding(), &text, at(4) + n)
        });
        let theirs: Vec<(&Newcomer, Said)> = (0..2)
            .flat_map(|n| {
                people
                    .iter()
                    .map(move |who| (who, at(3) + n))
                    .collect::<Vec<_>>()
            })
            .map(|(who, dated)| (who, who.says(&t, None, "🌱", dated)))
            .collect();
        let one = size(&theirs[0].1);
        assert!(theirs.iter().all(|(_, s)| size(s) == one));
        let half = 10 * 3 * one;
        let gives = |salt: u8, back: bool| -> usize {
            let mut in_order: Vec<(&Newcomer, Said)> = theirs.clone();
            if back {
                in_order.reverse();
            }
            let (_dir, db) = flooded(&t, &in_order, 6, room(half, 0), now);
            db.set_level_salt(&[salt; 32]).unwrap();
            hear_with(&db, &kims[0], &kim_s, now).unwrap();
            assert!(taken(&db, &kims[1], room(half, size(&kims[1]) - 1), now));
            let lost: Vec<usize> = (0..3).filter(|n| !held(&db, &theirs[*n].1.0)).collect();
            assert_eq!(lost.len(), 1, "one reply went, the oldest of one of them");
            lost[0]
        };
        let by_key = (0..3).min_by_key(|n| people[*n].is().to_string()).unwrap();
        let given: Vec<usize> = (1..9)
            .map(|salt| {
                let first = gives(salt, false);
                assert_eq!(gives(salt, true), first, "the same at every start");
                first
            })
            .collect();
        assert!(given.iter().any(|n| *n != given[0]), "{given:?}");
        assert!(given.iter().any(|n| *n != by_key), "{given:?}");
    }

    /// 6.0f, amended 2026-12-30: how often the node was short of room for
    /// newcomers' talk is counted, as the lists that offered it are read
    /// again once there's room. Mallory's oldest goes for her newest; it's
    /// offered again and refused; the next goes for Kim's, and one more in
    /// a round's fit. What comes into free room counts for nothing, nor
    /// does Kim's reply where newcomers hold no more than their tenth.
    #[test]
    fn newcomers_talk_that_went_or_found_no_room_is_counted() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, now) = (t.w.c, &t.w.kim, at(9));
        let kim_s = declare(kim, &t, at(1));
        let word = |n: i64| {
            let text = format!("Row {n}");
            say(kim, &t, None, &kim_s, founding(), &text, at(4) + n)
        };
        let mallory = Newcomer::new(&t, 60);
        let hers: Vec<Said> = (0..5)
            .map(|n| mallory.says(&t, None, "🔥", at(3) + n))
            .collect();
        let short = || db.newcomers_short(&c).unwrap();
        hear_with(&db, &word(0), &kim_s, now).unwrap();
        hear_with(&db, &hers[0], &mallory.declaration, now).unwrap();
        for x in &hers[1..4] {
            hear(&db, x, now).unwrap();
        }
        assert_eq!(short(), 0, "there was room for all of it");

        // Their tenth holds three, and nothing is free but the room of
        // the entry a reply that goes leaves.
        let half = 10 * (3 * size(&hers[0]) + 8);
        let full = room(half, ENTRY);
        assert!(taken(&db, &hers[4], full, now));
        assert_eq!(short(), 1, "her oldest went");
        assert!(!taken(&db, &hers[0], full, now));
        assert_eq!(short(), 2, "it was refused");
        assert!(taken(&db, &word(1), room(half, size(&word(1)) - 1), now));
        assert_eq!(short(), 3, "one went for Kim's");
        let talk = Discussion {
            owner: None,
            half: half / 3,
            now,
        };
        assert!(db.ask_for_room(&talk, &c, 1, false).unwrap().is_some());
        assert_eq!(short(), 4, "one went in a round's fit");

        // The tenth holds the two that are left: Kim's oldest goes.
        assert!(taken(&db, &word(2), room(half, size(&word(2)) - 1), now));
        assert_eq!(short(), 4);
        db.discussion_bytes(&c).unwrap();
    }

    /// Nothing is counted for a reply that would be refused again as
    /// soon as the lists are read again: a turn would have no end. Jo's
    /// node is full of what never goes, and newcomers hold next to
    /// nothing of their tenth: by the measure there's room for them. Ned
    /// writes for the first time. His reply waits for his declaration in
    /// the last room there is, the declaration finds none, and both go.
    #[test]
    fn what_goes_with_a_refused_declaration_counts_only_if_theres_no_room_after() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, now) = (t.w.c, at(9));
        let ned = Newcomer::new(&t, 50);
        let says = |n: i64| ned.says(&t, None, "🌱", at(3) + n);
        let one = size(&says(0));
        let short = || db.newcomers_short(&c).unwrap();
        let comes_and_goes = |said: &Said, room: DiscussionRoom| {
            admit(&db, said, room, now);
            assert!(waits(&db, said));
            let admission = Admission {
                discussion: Some(DiscussionRoom {
                    free: room.free - one,
                    ..room
                }),
                ..Admission::default()
            };
            let got = db
                .receive_admitted_with(
                    &ned.declaration,
                    None,
                    Some(key(99).public()),
                    now,
                    |o| o.verify(),
                    Some(&admission),
                )
                .unwrap();
            assert_eq!(got.received, Received::NoRoom { essential: false });
            assert!(!waits(&db, said) && !held(&db, &said.0));
        };
        // Their tenth is three times what a reading again asks for.
        comes_and_goes(&says(1), room(10 * 3 * LEAST_AGAIN, one));
        assert_eq!(short(), 0, "there's room inside their tenth");
        // It holds less than the two of them.
        comes_and_goes(&says(2), room(10 * LEAST_AGAIN / 2, one));
        assert_eq!(short(), 1, "nothing is free, and their tenth is small");

        // The same of those a list brought and that couldn't be stored for
        // what they lack.
        let left_out = |half: u64| db.newcomers_left_out(&c, &room(half, 0)).unwrap();
        left_out(10 * 3 * LEAST_AGAIN);
        assert_eq!(short(), 1);
        left_out(10 * LEAST_AGAIN / 2);
        assert_eq!(short(), 2);
    }

    /// Somebody who holds more isn't room enough. Everyone has one reply
    /// here but Olga, who has two, and Ned writes for the first time.
    /// Olga's older one could go for his, and she'd have no more than he
    /// would with it then. That's his reply's room, and not his
    /// declaration's. So his is passed by in a list before it's fetched,
    /// and refused if it comes: also where the thread keeps no more
    /// entries once hers goes, as what those leave is room for the next.
    #[test]
    fn one_who_holds_more_than_the_others_isnt_room_enough_for_someone_new() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (now, olga, ned) = (at(9), Newcomer::new(&t, 60), Newcomer::new(&t, 50));
        let mut said = vec![
            (olga.says(&t, None, "🌻", at(3)), &olga),
            (olga.says(&t, None, "🌻", at(4)), &olga),
        ];
        let others: Vec<Newcomer> = (61..67).map(|n| Newcomer::new(&t, n)).collect();
        for (n, who) in others.iter().enumerate() {
            said.push((who.says(&t, None, "🌱", at(5) + n as i64), who));
        }
        for (said, by) in &said {
            offered_with(&db, said, by, room(1 << 30, 1 << 30), now);
        }
        let full = room(10 * said.iter().map(|(s, _)| size(s)).sum::<u64>(), 0);
        assert_eq!(gone_room(full.half, Part::Newcomers), 4);
        db.refresh_standing(&t.w.c, now).unwrap();
        let neds = ned.says(&t, None, "🍅", at(8));
        for keeps_entries in [true, false] {
            if !keeps_entries {
                entries_full(&db, &t, &said[2].0, full.half, now);
            }
            let before = holdings(&db);
            assert!(passes(&db, &t, &neds, &full, &jo()));
            let came = offered_with(&db, &neds, &ned, full, now);
            assert_eq!(came, Received::NoRoom { essential: false });
            assert_eq!(holdings(&db), before);
        }
        // With one more of Olga's, the two that could go for it would just
        // do. That's for a reaction as small as his, and a list doesn't
        // say that it is. With another it's fetched, and taken.
        let mut full = full;
        for (day, fetched) in [(5, false), (6, true)] {
            let more = olga.says(&t, None, "🌻", at(day));
            offered_with(&db, &more, &olga, room(1 << 30, 1 << 30), now);
            full = room(full.half + 10 * size(&more), 0);
            assert!(!surely_refused(&db, &t, &neds, &full, &jo()));
            assert_eq!(!passes(&db, &t, &neds, &full, &jo()), fetched);
        }
        let came = offered_with(&db, &neds, &ned, full, now);
        assert_eq!(came, Received::Stored { woke: 0 });
        db.discussion_bytes(&t.w.c).unwrap();
    }

    /// The least room by which newcomers' talk is asked for again takes
    /// one more newcomer: the largest reply without a basis, with the
    /// declaration that comes with it.
    #[test]
    fn the_least_room_again_takes_a_newcomers_largest_reply() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let ned = Newcomer::new(&t, 50);
        let above = ned.says(&t, None, "🌱", at(3));
        let largest = ned.says(&t, Some(&above), &"🌱".repeat(EMOJI as usize), at(3));
        assert_eq!(largest.1.text.len(), osp_proto::emoji::MAX_EMOJI_BYTES);
        hear_with(&db, &above, &ned.declaration, at(9)).unwrap();
        let held = db.discussion_bytes(&t.w.c).unwrap();
        let most = size(&largest) + held.evidence;
        eprintln!("a newcomer's largest reply and their declaration take {most} bytes");
        assert!(most <= LEAST_AGAIN);
    }

    /// What an entry is asked about as covers every reaction there is. And
    /// it leaves someone new heard, with their declaration, where others
    /// hold two.
    ///
    /// Ned holds one reply fewer than Olga. With an older one he'd hold as
    /// much as she does, a few bytes more than by the smallest reply there
    /// is: asked about that, it was fetched from each list and refused each
    /// time. Now it's passed by. A newer one comes, in the place of his
    /// oldest.
    #[test]
    fn an_author_just_below_those_who_hold_the_most_isnt_asked_for() {
        let t = talk();
        let now = at(9);
        let [ned, olga] = [50, 60].map(|n| Newcomer::new(&t, n));
        let above = ned.says(&t, None, "🌱", at(3));
        let largest = ned.says(&t, Some(&above), &"🌱".repeat(EMOJI as usize), at(3));
        assert!(size(&largest) <= ASKED_AS);
        let declared = serde_json::to_string(&ned.declaration).unwrap().len() as u64;
        assert!(ASKED_AS + declared < 2 * SMALLEST_REPLY);

        let (_dir, db) = listening(&t);
        let wide = room(1 << 30, 1 << 30);
        for n in [4, 5, 6] {
            offered_with(&db, &olga.says(&t, None, "🌻", at(n)), &olga, wide, now);
        }
        let neds = [5, 6].map(|n| ned.says(&t, None, "🌱", at(n)));
        for said in &neds {
            offered_with(&db, said, &ned, wide, now);
        }
        db.refresh_standing(&t.w.c, now).unwrap();
        // What an entry of the one that goes takes is free.
        let full = room(10 * 5 * size(&neds[0]), ENTRY);
        let before = holdings(&db);
        assert!(!surely_refused(&db, &t, &above, &full, &jo()));
        assert!(passes(&db, &t, &above, &full, &jo()));
        let no_room = Received::NoRoom { essential: false };
        assert_eq!(offered_with(&db, &above, &ned, full, now), no_room);
        assert_eq!(holdings(&db), before);

        let newer = ned.says(&t, None, "🍅", at(7));
        assert!(!passes(&db, &t, &newer, &full, &jo()));
        assert!(taken(&db, &newer, full, now) && !held(&db, &neds[0].0));
        db.discussion_bytes(&t.w.c).unwrap();
    }

    /// A reaction that's fetched for another's place is taken, however
    /// little is free. Olga holds three replies and Ned one. For a reaction
    /// of his to a reply of Kim's she can give one of hers, which is less
    /// than it takes. For the first thing Nora says she can give two, which
    /// is less than that takes with Nora's declaration.
    ///
    /// With nothing free the store refuses each, though the smallest reply
    /// there is would have fitted. Asked about that one, the node fetched
    /// every reaction like these that a list had, from every list, for as
    /// long as nothing changed. Now they're passed by, up to the first byte
    /// free with which any reaction would be taken. With that much these
    /// are asked for, and taken.
    #[test]
    fn a_reaction_that_is_fetched_for_anothers_place_is_taken_however_little_is_free() {
        let t = talk();
        let (now, wide) = (at(9), room(1 << 30, 1 << 30));
        let [ned, nora, olga] = [50, 51, 60].map(|n| Newcomer::new(&t, n));
        let kim_s = declare(&t.w.kim, &t, at(1));
        let kims = say(&t.w.kim, &t, None, &kim_s, founding(), "Ripe", at(2));
        let many = "🌱".repeat(EMOJI as usize);
        for (by, text) in [(&ned, "🌱"), (&ned, &*many), (&nora, "🔥")] {
            let comes = by.says(&t, Some(&kims), text, at(4));
            let (_dir, db) = listening(&t);
            hear_with(&db, &kims, &kim_s, now).unwrap();
            for n in [4, 5, 6] {
                offered_with(&db, &olga.says(&t, None, "🌻", at(n)), &olga, wide, now);
            }
            offered_with(&db, &ned.says(&t, None, "🌱", at(5)), &ned, wide, now);
            db.refresh_standing(&t.w.c, now).unwrap();
            let half = 10 * db.discussion_bytes(&t.w.c).unwrap().newcomers_hold();
            let before = holdings(&db);
            assert!(!surely_refused(&db, &t, &comes, &room(half, 0), &jo()));
            let got = offered_with(&db, &comes, by, room(half, 0), now);
            assert_eq!(got, Received::NoRoom { essential: false });
            assert_eq!(holdings(&db), before);
            let enough = (0..=ASKED_AS)
                .find(|free| !passes(&db, &t, &comes, &room(half, *free), &jo()))
                .unwrap();
            let got = offered_with(&db, &comes, by, room(half, enough), now);
            assert_eq!(got, Received::Stored { woke: 0 }, "with {enough} free");
            db.discussion_bytes(&t.w.c).unwrap();
        }
    }

    /// A first reply that's here and lacks its author's declaration is
    /// refused only if that's certain. Olga's two older ones would go for
    /// Nora's, and they're room enough only where the node keeps no entry
    /// of them. While the thread keeps entries it's refused, once the
    /// declaration is here. When it keeps no more it's taken. A list's
    /// entry is passed by in both, as a node doesn't look which it is.
    #[test]
    fn a_first_reply_that_is_here_is_refused_only_if_that_is_certain() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (now, wide) = (at(9), room(1 << 30, 1 << 30));
        let [nora, olga] = [50, 60].map(|n| Newcomer::new(&t, n));
        let kim_s = declare(&t.w.kim, &t, at(1));
        let kims = say(&t.w.kim, &t, None, &kim_s, founding(), "Ripe", at(2));
        hear_with(&db, &kims, &kim_s, now).unwrap();
        let olgas = [4, 5, 6].map(|n| olga.says(&t, None, "🌻", at(n)));
        for said in &olgas {
            offered_with(&db, said, &olga, wide, now);
        }
        for other in (61..67).map(|n| Newcomer::new(&t, n)) {
            offered_with(&db, &other.says(&t, None, "🌱", at(5)), &other, wide, now);
        }
        db.refresh_standing(&t.w.c, now).unwrap();
        let full = room(
            10 * db.discussion_bytes(&t.w.c).unwrap().newcomers_hold(),
            0,
        );
        assert!(gone_room(full.half, Part::Newcomers) > 2);
        let first = nora.says(&t, Some(&kims), "🔥", at(4));
        let before = holdings(&db);
        assert!(passes(&db, &t, &first, &full, &jo()));
        let no_room = Received::NoRoom { essential: false };
        assert_eq!(offered_with(&db, &first, &nora, full, now), no_room);
        assert_eq!(holdings(&db), before);

        entries_full(&db, &t, &olgas[0], full.half, now);
        assert!(passes(&db, &t, &first, &full, &jo()));
        let came = offered_with(&db, &first, &nora, full, now);
        assert_eq!(came, Received::Stored { woke: 0 });
        assert!(olgas[..2].iter().all(|said| !held(&db, &said.0)));
        db.discussion_bytes(&t.w.c).unwrap();
    }

    /// One who has just become a member is asked for as a member. Jimmy
    /// holds more than anyone, and an older reply of his would be passed
    /// by as a newcomer's. The vouchers that make him a member come in
    /// the same pull: from then on what he wrote is fetched, before the
    /// node has walked them, and after.
    #[test]
    fn a_reply_by_one_who_has_just_been_vouched_for_is_fetched() {
        let t = talk();
        let now = at(9);
        let jimmy = &t.w.jimmy;
        let jimmy_s = declare(jimmy, &t, at(1));
        let said: Vec<Said> = (0..5)
            .map(|n| say(jimmy, &t, None, &jimmy_s, None, "🌱", at(3) + n))
            .collect();
        let (_dir, db) = listening(&t);
        hear_with(&db, &said[1], &jimmy_s, now).unwrap();
        for s in &said[2..] {
            hear(&db, s, now).unwrap();
        }
        db.refresh_standing(&t.w.c, now).unwrap();
        let full = room(10 * 2 * size(&said[0]), 0);
        let pass = || passes(&db, &t, &said[0], &full, &jo());
        assert!(pass(), "a newcomer's, older than all he has here");
        for issuer in [&t.w.alice, &t.w.bob] {
            take(&db, &voucher(issuer, t.w.c, jimmy, &[], 2), now).unwrap();
        }
        assert!(!pass(), "the vouchers are here");
        db.walk_vouchers(&t.w.c, WALK_BATCH, now).unwrap();
        assert!(!pass(), "they're walked");
        db.refresh_standing(&t.w.c, now).unwrap();
        assert!(!pass(), "he's a member");
    }
}
