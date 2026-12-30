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
//! older one's place, and one that went finds no room while the others
//! stand, whichever peer offers it.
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

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    rc::Rc,
};

use anyhow::{Context, Result};
use osp_proto::{ObjectId, community::CommunityId, standing::Status};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{
    Db,
    community_discussion::{DiscussionRoom, Tips, drop_waiting, held, let_go_for_room},
    community_replies, community_standing,
};

/// The least a reply takes of a node's room, in bytes: its record alone,
/// as a node holds one its author took back. A list's entry gives no
/// size, so what a node decides from an entry it decides for a reply of
/// this size: any other takes as much or more.
pub(crate) const SMALLEST_REPLY: u64 = 803;

/// What a connection keeps for the level while it's open, and never on
/// disk: `salt`, the secret of this node that settles who gives among
/// identities with equal bytes ([`Db::set_level_salt`]); `changes`, which
/// moves on whenever what newcomers hold here does, what waits for its
/// evidence, or who is recognized, in any community; and
/// `newcomers_short`, how often each community was short of room for
/// newcomers' talk ([`note_newcomers_short`]). What was worked out from the rows
/// stands while `changes` does ([`KnownLevel`]).
///
/// A member's reply that was taken back (it has no `salt`) moves it on
/// too: a newcomer's reply above it isn't kept with the members' by it
/// (6.0d), and may go once it has gone.
pub(super) const LEVEL: &str = "
    CREATE TEMP TABLE newcomers_level (salt BLOB NOT NULL, changes INTEGER NOT NULL);
    INSERT INTO newcomers_level (salt, changes) VALUES (zeroblob(32), 0);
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

fn salt(conn: &Connection) -> Result<[u8; 32]> {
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

/// What one newcomer holds: the bytes of their stored replies in the
/// newcomers' part and of their records that wait, and how many wait.
#[derive(Debug, Clone, Copy, Default)]
struct Holds {
    bytes: u64,
    waiting: u64,
}

/// The newcomers of a community by what each holds here, what waits
/// counted with what's stored: whoever holds the most gives first, one
/// record at a time (the module's "Who gives").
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
/// Read once for each record that wants room of newcomers: one pass over
/// the replies in their part, and the community's waiting records, which
/// the pending table bounds.
pub(super) struct Level<'a> {
    tx: &'a Transaction<'a>,
    community: &'a str,
    /// Whose none goes, what isn't to go, and the half the entries for
    /// what goes are bounded by.
    tips: Tips<'a>,
    arriving: Option<Arriving<'a>>,
    salt: [u8; 32],
    holds: HashMap<Rc<str>, Holds>,
    /// The most bytes first, and at equal bytes this node's own order.
    /// Not the owner's or the arriving one's author's. An entry whose
    /// bytes aren't what `holds` has is out of date.
    most: BinaryHeap<(u64, Reverse<[u8; 32]>, Rc<str>)>,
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
    pub fn read(
        tx: &'a Transaction<'a>,
        community: &'a str,
        tips: Tips<'a>,
        arriving: Option<Arriving<'a>>,
    ) -> Result<Level<'a>> {
        let salt = salt(tx)?;
        let mut holds = HashMap::<Rc<str>, Holds>::new();
        for (author, bytes) in stored_by_newcomers(tx, community)? {
            holds.entry(author.into()).or_default().bytes += bytes;
        }
        for (author, bytes, records) in waiting_by_signer(tx, community)? {
            let theirs = holds.entry(author.into()).or_default();
            theirs.bytes += bytes;
            theirs.waiting += records;
        }
        let mut level = Level {
            tx,
            community,
            tips,
            arriving,
            salt,
            holds,
            most: BinaryHeap::new(),
        };
        level.most = level
            .holds
            .iter()
            .filter(|(author, _)| level.may_be_asked(author))
            .map(|(author, theirs)| level.entry(author, theirs.bytes))
            .collect();
        Ok(level)
    }

    fn may_be_asked(&self, author: &str) -> bool {
        self.tips.owner != Some(author) && self.arriving.is_none_or(|a| a.author != author)
    }

    fn entry(&self, author: &Rc<str>, bytes: u64) -> (u64, Reverse<[u8; 32]>, Rc<str>) {
        let order = blake3::keyed_hash(&self.salt, author.as_bytes());
        (bytes, Reverse(*order.as_bytes()), author.clone())
    }

    /// Lets go of what they have to give, by the level, until `need`
    /// bytes went or nobody who may give is left. Returns the bytes.
    pub fn give(&mut self, need: u64) -> Result<u64> {
        let mut gave = 0u64;
        while gave < need {
            let Some((author, gives)) = self.next()? else {
                break;
            };
            gave += self.goes(&author, gives)?;
        }
        Ok(gave)
    }

    /// Who gives next, and what.
    fn next(&mut self) -> Result<Option<(Rc<str>, Gives)>> {
        let with_it = self.arriving.map_or(0, |a| {
            self.holds.get(a.author).map_or(0, |theirs| theirs.bytes) + a.size
        });
        while let Some((bytes, ..)) = self.most.peek() {
            if *bytes <= with_it {
                break;
            }
            let Some((bytes, _, author)) = self.most.pop() else {
                break;
            };
            let theirs = self.holds.get(&author).copied().unwrap_or_default();
            if theirs.bytes != bytes {
                continue;
            }
            if theirs.waiting > 0
                && !community_standing::recognized(self.tx, self.community, &author)?
                && let Some((_, id, bytes)) = newest_waiting(self.tx, self.community, &author)?
            {
                return Ok(Some((author, Gives::Waiting(id, bytes))));
            }
            if let Some(tip) = self.oldest_tip(&author)? {
                return Ok(Some((author, Gives::Held(tip))));
            }
            // Nothing of theirs may go: passed, until one is a tip again.
        }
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
                "SELECT r.id, r.published_ms, r.bytes + r.text_bytes FROM community_replies r
                 WHERE r.community = ?1 AND r.part = 'newcomers' AND r.author = ?2
                   AND r.id IS NOT ?3 AND r.thread IS NOT ?4
                   AND NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id)
                 ORDER BY r.published_ms, r.id LIMIT 1",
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

    /// Lets go of what `author` gives. Returns the room it makes.
    fn goes(&mut self, author: &Rc<str>, gives: Gives) -> Result<u64> {
        let theirs = self.holds.entry(author.clone()).or_default();
        match gives {
            Gives::Waiting(id, bytes) => {
                theirs.bytes = theirs.bytes.saturating_sub(bytes);
                theirs.waiting = theirs.waiting.saturating_sub(1);
                drop_waiting(self.tx, &id)?;
                self.ask_again(author);
                Ok(bytes)
            }
            Gives::Held(tip) => {
                theirs.bytes = theirs.bytes.saturating_sub(tip.bytes);
                let Tips { half, now, .. } = self.tips;
                let gone = let_go_for_room(self.tx, self.community, &tip.id, half, now)?;
                self.ask_again(author);
                // The reply above it may be a tip now, and its author one
                // who was passed.
                if let Some(parent) = gone.parent {
                    let above: Option<String> = self
                        .tx
                        .prepare_cached(
                            "SELECT author FROM community_replies
                             WHERE id = ?1 AND part = 'newcomers'",
                        )?
                        .query_row(params![parent], |r| r.get(0))
                        .optional()?;
                    if let Some(above) = above {
                        self.ask_again(&above.into());
                    }
                }
                Ok(gone.bytes)
            }
        }
    }

    fn ask_again(&mut self, author: &Rc<str>) {
        let held = self.holds.get(author).map_or(0, |theirs| theirs.bytes);
        if held > 0 && self.may_be_asked(author) {
            let entry = self.entry(author, held);
            self.most.push(entry);
        }
    }
}

/// The level as the rows have it, for what's decided of a list's entries
/// before any is fetched ([`Db::discussion_would_refuse`]): worked out
/// once, and again only when newcomers hold something else. It's read and
/// written outside of transactions, so it's never of rows that were
/// undone.
#[derive(Debug)]
pub(super) struct KnownLevel {
    /// `newcomers_level.changes` when it was worked out.
    changes: i64,
    /// The two who hold the most of those with a record that may go, and
    /// their bytes. Two, as the author asked about may be the first.
    most: Vec<(String, u64)>,
    /// The bytes that wait, by who signed them.
    waiting: HashMap<String, u64>,
}

impl KnownLevel {
    fn read(
        conn: &Connection,
        community: &str,
        owner: Option<&str>,
        changes: i64,
    ) -> Result<KnownLevel> {
        let waiting: HashMap<String, u64> = waiting_by_signer(conn, community)?
            .into_iter()
            .map(|(author, bytes, _)| (author, bytes))
            .collect();
        let mut holds: HashMap<String, u64> =
            stored_by_newcomers(conn, community)?.into_iter().collect();
        for (author, bytes) in &waiting {
            *holds.entry(author.clone()).or_default() += bytes;
        }
        let mut by_bytes: BinaryHeap<(u64, String)> = holds
            .into_iter()
            .filter(|(author, _)| owner != Some(author))
            .map(|(author, bytes)| (bytes, author))
            .collect();
        let mut most = Vec::new();
        while most.len() < 2
            && let Some((bytes, author)) = by_bytes.pop()
        {
            let gives = waiting.contains_key(&author)
                && !community_standing::recognized(conn, community, &author)?
                || has_tip(conn, community, &author, None)?;
            if gives {
                most.push((author, bytes));
            }
        }
        Ok(KnownLevel {
            changes,
            most,
            waiting,
        })
    }
}

/// Whether `author` has a reply among the newcomers' that may go: with
/// `before`, one that is older by date and then by ID.
fn has_tip(
    conn: &Connection,
    community: &str,
    author: &str,
    before: Option<(i64, &str)>,
) -> Result<bool> {
    let (at, id) = before.unwrap_or((i64::MAX, ""));
    Ok(conn
        .prepare_cached(
            "SELECT 1 FROM community_replies r
             WHERE r.community = ?1 AND r.part = 'newcomers' AND r.author = ?2
               AND (r.published_ms, r.id) < (?3, ?4)
               AND NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id)
             LIMIT 1",
        )?
        .query_row(params![community, author, at, id], |_| Ok(()))
        .optional()?
        .is_some())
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

/// What each newcomer holds of `community`'s talk here, in bytes: one
/// pass over the replies in their part.
fn stored_by_newcomers(conn: &Connection, community: &str) -> Result<Vec<(String, u64)>> {
    Ok(conn
        .prepare_cached(
            "SELECT author, SUM(bytes + text_bytes) FROM community_replies
             WHERE community = ?1 AND part = 'newcomers' GROUP BY author",
        )?
        .query_map(params![community], |r| {
            Ok((r.get(0)?, r.get::<_, i64>(1)?.max(0) as u64))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// The records of `community`'s discussion that wait, by who signed them:
/// their bytes, and how many. The pending table's limit for a community
/// bounds them.
fn waiting_by_signer(conn: &Connection, community: &str) -> Result<Vec<(String, u64, u64)>> {
    Ok(conn
        .prepare_cached(
            "SELECT actor, SUM(bytes), COUNT(*) FROM community_pending
             WHERE community = ?1 AND room IS NOT NULL AND actor IS NOT NULL GROUP BY actor",
        )?
        .query_map(params![community], |r| {
            Ok((
                r.get(0)?,
                r.get::<_, i64>(1)?.max(0) as u64,
                r.get::<_, i64>(2)?.max(0) as u64,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?)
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
/// for them.
pub(super) fn newest_waiting_for(conn: &Connection, declaration: &str) -> Result<Option<Waits>> {
    newest_of(
        conn.prepare_cached(
            "SELECT p.id, p.bytes, p.arrived_ms, p.signed FROM community_waits w
             JOIN community_pending p ON p.id = w.waiting
             WHERE w.missing = ?1 AND p.room IS NOT NULL",
        )?
        .query(params![declaration])?,
    )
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
        self.conn()
            .execute("UPDATE newcomers_level SET salt = ?1", params![salt])?;
        Ok(())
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

    /// Whether what newcomers hold of `community`'s discussion is under
    /// pressure in `room` ([`DiscussionRoom::newcomers_pressed`]).
    pub(crate) fn newcomers_pressed(
        &self,
        community: &CommunityId,
        room: &DiscussionRoom,
    ) -> Result<bool> {
        let held = held(&self.conn(), &community.to_string())?;
        Ok(room.newcomers_pressed(held.newcomers_hold()))
    }

    /// Whether this node's store would refuse the reply `id` that
    /// `author` signed at `published_ms`, if it came from a list now: the
    /// node passes it by in that list without fetching it (6.0f, amended
    /// 2026-12-30). `room` is what the budget would give it, and `owner`
    /// whose node this is.
    ///
    /// The answer is the store's own rule run dry ([`Level`]): newcomers
    /// are under pressure, nobody who holds more than the author would
    /// with it has a record that may go, and the author has no older
    /// reply here whose place it could take. A list's entry gives no
    /// size, so it's asked for the smallest there is, and a larger one
    /// may be fetched and refused. It's never the other way round.
    /// Nothing about the reply is written down: the next time it's
    /// offered the question is asked again, of what the node holds then.
    ///
    /// Not asked of a reply that may be a member's by what this node
    /// knows of its author, nor of one by an author whose standing is
    /// about to be worked out again, as when the voucher that makes them
    /// a member came in this round. Nor of the owner's.
    pub(crate) fn discussion_would_refuse(
        &self,
        community: &CommunityId,
        author: &iroh::PublicKey,
        published_ms: i64,
        id: &ObjectId,
        room: &DiscussionRoom,
        owner: &iroh::PublicKey,
    ) -> Result<bool> {
        let conn = self.conn();
        let c = community.to_string();
        if author == owner || !room.newcomers_pressed(held(&conn, &c)?.newcomers_hold()) {
            return Ok(false);
        }
        let by = author.to_string();
        let unsettled: bool = conn
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM community_standing_dirty
                                WHERE community = ?1 AND identity IN (?2, '*'))",
            )?
            .query_row(params![c, by], |r| r.get(0))?;
        if unsettled || may_be_a_members(&conn, community, author, published_ms)? {
            return Ok(false);
        }
        let changes: i64 = conn
            .prepare_cached("SELECT changes FROM newcomers_level")?
            .query_row([], |r| r.get(0))?;
        let mut levels = self.levels.lock().unwrap_or_else(|e| e.into_inner());
        if levels
            .get(community)
            .is_none_or(|known| known.changes != changes)
        {
            let known = KnownLevel::read(&conn, &c, Some(&owner.to_string()), changes)?;
            levels.insert(*community, known);
        }
        let Some(level) = levels.get(community) else {
            return Ok(false);
        };
        let stored: i64 = conn
            .prepare_cached(
                "SELECT COALESCE(SUM(bytes + text_bytes), 0) FROM community_replies
                 WHERE community = ?1 AND author = ?2 AND part = 'newcomers'",
            )?
            .query_row(params![c, by], |r| r.get(0))?;
        let with_it =
            stored.max(0) as u64 + level.waiting.get(&by).copied().unwrap_or(0) + SMALLEST_REPLY;
        if level
            .most
            .iter()
            .any(|(other, bytes)| *other != by && *bytes > with_it)
        {
            return Ok(false);
        }
        Ok(!has_tip(
            &conn,
            &c,
            &by,
            Some((published_ms, &id.to_string())),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use iroh::{PublicKey, SecretKey};
    use osp_proto::{
        Payload, SignedObject,
        community::{CommunityBody, CommunityRecord},
        reply::{Reply, ReplyText, SALT_BYTES},
        standing::{DAY_MS, WALK_BATCH},
    };
    use tempfile::TempDir;

    use super::*;
    use crate::community::Received;
    use crate::db::community::{Came, Draw};
    use crate::db::community_budget::Admission;
    use crate::db::community_discussion::{
        Discussion, LEAST_AGAIN,
        tests::{ENTRY, admit, founding, frees, room, size, taken, waits},
    };
    use crate::db::community_placements::tests::{HOUR, at, held, take};
    use crate::db::community_replies::tests::{
        Said, Talk, declare, from_peer, hear, hear_with, listening, say, take_back, talk,
    };
    use crate::db::community_walk::tests::{key, voucher};

    /// How many of the emoji below a reply that names no basis may hold.
    const EMOJI: u64 = (osp_proto::emoji::MAX_EMOJI_BYTES / 4) as u64;

    /// Someone who isn't a member of Gardeners.
    struct Newcomer {
        key: SecretKey,
        declaration: SignedObject,
    }

    impl Newcomer {
        fn new(t: &Talk, n: u8) -> Newcomer {
            let key = key(n);
            let declaration = declare(&key, t, at(1));
            Newcomer { key, declaration }
        }

        fn is(&self) -> PublicKey {
            self.key.public()
        }

        fn says(&self, t: &Talk, under: Option<&Said>, text: &str, at: i64) -> Said {
            say(&self.key, t, under, &self.declaration, None, text, at)
        }
    }

    /// Whose node it is, where that's nobody who writes here.
    fn jo() -> PublicKey {
        key(90).public()
    }

    /// The author and the date a list's entry for `said` gives.
    fn entry(said: &Said) -> (PublicKey, i64) {
        let Payload::Community(record) = said.0.stored_payload().unwrap() else {
            panic!("not a community's record");
        };
        let dated = osp_proto::parse_rfc3339_ms(&record.published).unwrap();
        (record.actor, dated)
    }

    /// Whether `owner`'s node passes `said` by when a list offers it.
    fn passes(db: &Db, t: &Talk, said: &Said, room: &DiscussionRoom, owner: &PublicKey) -> bool {
        let (author, dated) = entry(said);
        db.discussion_would_refuse(&t.w.c, &author, dated, &said.0.id(), room, owner)
            .unwrap()
    }

    /// Everything of the talk that's held and that waits, by ID.
    fn holdings(db: &Db) -> BTreeSet<String> {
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

    /// The smallest reply a node can hold is a reaction to a post whose
    /// author took it back before it came, so that it's here without its
    /// text, and whose date has no milliseconds. A list's entry gives no
    /// size, and what a node decides from one it decides for a reply of
    /// that size: with a larger figure it would pass by replies its store
    /// takes.
    #[test]
    fn no_reply_takes_less_room_than_the_smallest() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let mallory = key(40);
        let declaration = declare(&mallory, &t, at(2));
        let text = ReplyText::new([7; SALT_BYTES], "👍");
        let date = osp_proto::rfc3339_from_ms(at(3) as u64);
        let reply = SignedObject::sign(
            &mallory,
            &Payload::Community(CommunityRecord {
                actor: mallory.public(),
                published: date.trim_end_matches(".000Z").into(),
                community: Some(t.w.c),
                body: CommunityBody::Reply(Reply {
                    thread: t.thread,
                    parent: None,
                    declaration: declaration.id(),
                    basis: None,
                    text: text.hash().unwrap(),
                }),
            }),
        )
        .unwrap();
        let back = take_back(&mallory, &t, &(reply.clone(), text), at(4));
        let now = at(5);
        from_peer(&db, &back, now).unwrap();
        from_peer(&db, &reply, now).unwrap();
        from_peer(&db, &declaration, now).unwrap();
        assert!(held(&db, &reply), "held with its delete, without its text");
        let bytes = db.discussion_bytes(&t.w.c).unwrap().newcomers;
        // The same reaction as most come, and one under a reply.
        let usual = say(&mallory, &t, None, &declaration, None, "👍", at(3));
        let under = say(&mallory, &t, Some(&usual), &declaration, None, "👍", at(3));
        eprintln!(
            "the smallest reply takes {bytes} bytes, a reaction to a post {}, one to a reply {}",
            size(&usual),
            size(&under)
        );
        assert_eq!(bytes, SMALLEST_REPLY);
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

    /// What a node passes by without fetching is what its store would
    /// refuse, over holdings made at random: newcomers with few and many
    /// replies of all sizes, replies on one date, chains, replies that
    /// wait for a declaration or for the reply above them, a member's
    /// that waits, the owner's own, and one that was taken back.
    ///
    /// The other way round isn't so, and the test says how often: a reply
    /// larger than the smallest, or one whose only older reply is the one
    /// it answers, may be fetched and refused.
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
        let (mut passed, mut came, mut fetched_and_refused) = (0, 0, 0);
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
                let got = offered(&db, &next, full);
                match (pass, &got) {
                    (true, Received::NoRoom { .. }) => {
                        assert_eq!(holdings(&db), before, "seed {seed}");
                        passed += 1;
                    }
                    (true, _) => panic!("seed {seed}: passed by, and the store says {got:?}"),
                    (false, Received::NoRoom { .. }) => fetched_and_refused += 1,
                    (false, _) => {
                        came += 1;
                        said.push(next);
                    }
                }
            }
        }
        eprintln!(
            "{passed} passed by, {came} fetched and taken, {fetched_and_refused} fetched and refused"
        );
        assert!(passed > 50 && came > 50 && fetched_and_refused > 5);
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
        assert!(db.newcomers_pressed(&t.w.c, &full).unwrap());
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
