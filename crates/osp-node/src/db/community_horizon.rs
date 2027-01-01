//! Each newcomer's horizon (ADR 0049, 6.0d, amended 2026-12-31): what of a
//! newcomer's talk went for room on this node isn't taken back in another
//! newcomer's place before there was room for it.
//!
//! Members' talk has one horizon: it moves forward to the newest reply that
//! went, and nothing at or before it is asked for again (6.0c). Newcomers
//! each have their own. Once a reply of Quin's went for room, one of his
//! that's no newer comes in another's place only once there was room for a
//! reply of its size. What's free is for whichever comes, as before.
//!
//! **So none that went comes back before there was room for it,** whatever
//! sizes the replies have and whatever anybody says meanwhile. Who holds how
//! much says who gives (`community_level`), and can't say this. Quin holds
//! the most, gives a short reply and then a long one, and holds less than
//! the others by more than the short one takes: by what they hold it has its
//! place again.
//!
//! **Once there was room for it it may come,** in another's place by the
//! order if others took that room first ([`room_since`]). It's the room for
//! that reply and not for any: a flood that took each small piece of room as
//! it came would keep out for good what went of people's talk.
//!
//! **Whose it isn't held against.** A reply that another one needs above
//! itself is taken whatever its date (6.0d). So is what the node's owner
//! asked for by opening its thread (6.4), if the order gives it a place.
//!
//! **Held in memory, and bounded.** It's in the database of the connection's
//! own that has what newcomers hold (`community_level`), and part of every
//! transaction: what's undone is undone here too. Identities are free, so
//! [`MOST_KEPT`] newcomers are kept for a community at most. Past that those
//! whose dates are the oldest are forgotten, and the newest of these dates
//! holds for everyone. Not for what was dated in the last ten minutes: a
//! flood of thousands would hold back what people have just said.
//!
//! **After a start** whose replies went isn't known. When one last went is:
//! its thread's row has it on disk (`community_threads_read`). That date
//! holds for everyone then.

use anyhow::Result;
use osp_proto::{community::CommunityId, reply::AHEAD_MS};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{
    community_discussion::{DiscussionRoom, tenth},
    community_level::SMALLEST_REPLY,
};

/// The most that a reply takes of a node's room with its author's
/// declaration, in bytes, as nodes write them: 4,000 bytes of words, a
/// record of the largest size there is, and both records signed by a device's
/// key, with the key's certificate in each. Once that much was free, nothing
/// that went is held back any more, and nothing of it is kept.
pub(crate) const LARGEST_REPLY: u64 = 10 * 1024;

/// Room is noted in steps of so many bytes, rounded down. So a community's
/// takes some 590 rows at most, each with less than the one before.
const STEP: u64 = 16;

/// How many newcomers are kept for a community at most: some half a megabyte
/// of memory.
const MOST_KEPT: usize = 4096;

/// How many are left of them once one more came.
const LEFT_OF_THEM: usize = MOST_KEPT / 4 * 3;

/// The date from which nobody's reply is held back: before any.
const NONE: i64 = i64::MIN;

/// `memory.newcomers_horizon`: for each newcomer, the newest of their
/// replies that went for room here, by the date that was signed and then by
/// ID. `at`: which of all that went there, counted from one, was the last of
/// theirs. The row whose `author` is empty is the community's: the same for
/// everyone, with no ID; how many went in all, `goings`; and how many
/// newcomers are `kept`. It's there once the community was looked at since
/// the node started ([`begin`]).
///
/// `memory.newcomers_rooms`: the most room there was for one more newcomer's
/// reply after the `at`th went, and before the next row's. A row goes once
/// there's as much room or more later on, so each has less than the one
/// before it, and the first at or after the `at`th has the most there was
/// since.
const HORIZON: &str = "
    CREATE TABLE memory.newcomers_horizon (
        community BLOB NOT NULL,
        author    BLOB NOT NULL,
        went_ms   INTEGER NOT NULL,
        went      BLOB NOT NULL DEFAULT x'',
        at        INTEGER NOT NULL DEFAULT 0,
        goings    INTEGER NOT NULL DEFAULT 0,
        kept      INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (community, author)
    ) WITHOUT ROWID;
    CREATE TABLE memory.newcomers_rooms (
        community BLOB NOT NULL,
        at        INTEGER NOT NULL,
        room      INTEGER NOT NULL,
        PRIMARY KEY (community, at)
    ) WITHOUT ROWID;";

/// Sets up what `conn` keeps of it, in the database in memory that
/// `community_level` attached.
pub(super) fn keep(conn: &Connection) -> Result<()> {
    conn.execute_batch(HORIZON)?;
    Ok(())
}

/// What holds for everyone in a community, and what's counted there
/// ([`HORIZON`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OfAll {
    went_ms: i64,
    at: i64,
    goings: i64,
    kept: usize,
}

impl OfAll {
    /// Nobody's reply is held back.
    fn nothing(&self) -> bool {
        self.went_ms == NONE && self.kept == 0
    }
}

/// None if the community wasn't looked at since the node started.
fn of_all(conn: &Connection, community: &str) -> Result<Option<OfAll>> {
    Ok(conn
        .prepare_cached(
            "SELECT went_ms, at, goings, kept FROM newcomers_horizon
             WHERE community = unhex(?1) AND author = x''",
        )?
        .query_row(params![community], |r| {
            Ok(OfAll {
                went_ms: r.get(0)?,
                at: r.get(1)?,
                goings: r.get(2)?,
                kept: r.get::<_, i64>(3)?.max(0) as usize,
            })
        })
        .optional()?)
}

/// What holds for everyone in `community`. Looked at for the first time
/// since the node started, that's the date a newcomer's reply last went for
/// room there, or `now` if this node's clock was ahead then. So it's called
/// before one goes, which writes that down.
fn begin(conn: &Connection, community: &str, now: i64) -> Result<OfAll> {
    if let Some(of_all) = of_all(conn, community)? {
        return Ok(of_all);
    }
    let went_ms = conn
        .prepare_cached(
            "INSERT INTO newcomers_horizon (community, author, went_ms)
             SELECT unhex(?1), x'', MIN(COALESCE(MAX(newcomers_went_ms), ?2), ?3)
             FROM community_threads_read WHERE community = ?1
             RETURNING went_ms",
        )?
        .query_row(params![community, NONE, now], |r| r.get(0))?;
    Ok(OfAll {
        went_ms,
        at: 0,
        goings: 0,
        kept: 0,
    })
}

/// The held reply `id` is about to go for room. If it's a newcomer's, its
/// author's horizon moves forward to it, and the room there was until now
/// counts for none of theirs any more.
///
/// By the date that was signed, which is what a held reply has. One that
/// comes is held against it with the date it comes at, if it came before
/// its own: so a reply dated ahead isn't newer than itself when it comes
/// again.
pub(super) fn goes(tx: &Transaction, community: &str, id: &str, now: i64) -> Result<()> {
    let row: Option<(String, i64)> = tx
        .prepare_cached(
            "SELECT author, published_ms FROM community_replies
             WHERE id = ?1 AND part = 'newcomers'",
        )?
        .query_row(params![id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    match row {
        Some((author, dated)) => moves_forward(tx, community, &author, (dated, id), now),
        None => Ok(()),
    }
}

/// The reply `id` of `author`'s, dated `dated`, goes at `now`.
fn moves_forward(
    tx: &Transaction,
    community: &str,
    author: &str,
    (dated, id): (i64, &str),
    now: i64,
) -> Result<()> {
    begin(tx, community, now)?;
    let at: i64 = tx
        .prepare_cached(
            "UPDATE newcomers_horizon SET goings = goings + 1
             WHERE community = unhex(?1) AND author = x'' RETURNING goings",
        )?
        .query_row(params![community], |r| r.get(0))?;
    let moved = tx
        .prepare_cached(
            "UPDATE newcomers_horizon
             SET at = ?5,
                 went_ms = MAX(went_ms, ?3),
                 went = CASE WHEN (went_ms, went) < (?3, unhex(?4)) THEN unhex(?4) ELSE went END
             WHERE community = unhex(?1) AND author = unhex(?2)",
        )?
        .execute(params![community, author, dated, id, at])?;
    if moved > 0 {
        return Ok(());
    }
    tx.prepare_cached(
        "INSERT INTO newcomers_horizon (community, author, went_ms, went, at)
         VALUES (unhex(?1), unhex(?2), ?3, unhex(?4), ?5)",
    )?
    .execute(params![community, author, dated, id, at])?;
    let kept: i64 = tx
        .prepare_cached(
            "UPDATE newcomers_horizon SET kept = kept + 1
             WHERE community = unhex(?1) AND author = x'' RETURNING kept",
        )?
        .query_row(params![community], |r| r.get(0))?;
    if kept as usize > MOST_KEPT {
        forget_the_oldest(tx, community, now)?;
    }
    Ok(())
}

/// Keeps the [`LEFT_OF_THEM`] of a community's newcomers whose dates are the
/// newest, or fewer where some have one date. The newest date of the others
/// holds for everyone from now on, as one that went when the last of theirs
/// did: it's no later than any that's kept, nor than ten minutes ago.
fn forget_the_oldest(tx: &Transaction, community: &str, now: i64) -> Result<()> {
    let mut kept: Vec<(i64, i64)> = tx
        .prepare_cached(
            "SELECT went_ms, at FROM newcomers_horizon
             WHERE community = unhex(?1) AND author <> x''",
        )?
        .query_map(params![community], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let forgotten = kept.len().saturating_sub(LEFT_OF_THEM);
    if forgotten == 0 {
        return Ok(());
    }
    let (_, (newest, _), _) = kept.select_nth_unstable(forgotten - 1);
    let newest = *newest;
    let gone = kept.iter().filter(|(went_ms, _)| *went_ms <= newest);
    let (count, at) = gone.fold((0, 0), |(count, last), (_, at)| (count + 1, last.max(*at)));
    tx.prepare_cached(
        "DELETE FROM newcomers_horizon
         WHERE community = unhex(?1) AND author <> x'' AND went_ms <= ?2",
    )?
    .execute(params![community, newest])?;
    tx.prepare_cached(
        "UPDATE newcomers_horizon
         SET went_ms = MAX(went_ms, ?2), at = MAX(at, ?3), kept = kept - ?4
         WHERE community = unhex(?1) AND author = x''",
    )?
    .execute(params![community, newest.min(now - AHEAD_MS), at, count])?;
    Ok(())
}

/// The most room there was for one more newcomer's reply in `community` since
/// the `at`th went, as this node saw it.
fn room_since(conn: &Connection, community: &str, at: i64) -> Result<u64> {
    let room: Option<i64> = conn
        .prepare_cached(
            "SELECT room FROM newcomers_rooms WHERE community = unhex(?1) AND at >= ?2
             ORDER BY at LIMIT 1",
        )?
        .query_row(params![community, at], |r| r.get(0))
        .optional()?;
    Ok(room.unwrap_or(0).max(0) as u64)
}

/// A reply that comes, as it's held against its author's horizon.
#[derive(Debug, Clone, Copy)]
pub(super) struct Comes<'a> {
    pub author: &'a str,
    /// Its date, no later than it came, and its ID.
    pub dated: (i64, &'a str),
    /// What it takes of the room by itself, or what it's taken for.
    pub bytes: u64,
}

/// Whether `comes` is behind its author's horizon in `community`: it, or a
/// newer one of theirs, went for room, and since one of theirs last did there
/// was never room for a reply of its size. Then it takes nobody's place.
pub(super) fn is_behind(
    conn: &Connection,
    community: &str,
    comes: &Comes,
    now: i64,
) -> Result<bool> {
    let (dated, id) = comes.dated;
    let all = begin(conn, community, now)?;
    let theirs: Option<i64> = conn
        .prepare_cached(
            "SELECT at FROM newcomers_horizon
             WHERE community = unhex(?1) AND author = unhex(?2)
               AND (?3, unhex(?4)) <= (went_ms, went)",
        )?
        .query_row(params![community, comes.author, dated, id], |r| r.get(0))
        .optional()?;
    let everyones = (dated <= all.went_ms).then_some(all.at);
    match theirs.max(everyones) {
        Some(at) => Ok(room_since(conn, community, at)? < comes.bytes),
        None => Ok(false),
    }
}

/// `community` has `room` at `now`, where newcomers hold `newcomers` bytes:
/// how much of it there is for one more reply of theirs is noted. Called
/// ahead of the transaction of each record of discussion, so that what's
/// undone with the record doesn't undo this.
///
/// Not for a record that waited and is looked at again: its `room` is the one
/// there was when it came.
pub(super) fn there_is_room(
    conn: &Connection,
    community: &CommunityId,
    room: &DiscussionRoom,
    newcomers: u64,
    now: i64,
) -> Result<()> {
    if room.woken {
        return Ok(());
    }
    let (c, sure) = (community.to_string(), tenth(room.half));
    let most = room.free.max(sure.saturating_sub(newcomers));
    if most >= LARGEST_REPLY {
        return nothing_is_held_back(conn, &c);
    }
    // Once newcomers may soon be asked for room, or that's undone with each
    // record that finds none, and read from the disk again for the next.
    let all = match 2 * newcomers > sure {
        true => begin(conn, &c, now)?,
        false => match of_all(conn, &c)? {
            Some(all) => all,
            None => return Ok(()),
        },
    };
    if all.nothing() || most < SMALLEST_REPLY {
        return Ok(());
    }
    let most = (most / STEP * STEP) as i64;
    let last: Option<(i64, i64)> = conn
        .prepare_cached(
            "SELECT at, room FROM newcomers_rooms WHERE community = unhex(?1)
             ORDER BY at DESC LIMIT 1",
        )?
        .query_row(params![c], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    if last.is_some_and(|(at, room)| at == all.goings && room >= most) {
        return Ok(());
    }
    conn.prepare_cached("DELETE FROM newcomers_rooms WHERE community = unhex(?1) AND room <= ?2")?
        .execute(params![c, most])?;
    conn.prepare_cached(
        "INSERT INTO newcomers_rooms (community, at, room) VALUES (unhex(?1), ?2, ?3)",
    )?
    .execute(params![c, all.goings, most])?;
    Ok(())
}

/// There's room for any reply in `community`: whatever went could come now.
fn nothing_is_held_back(conn: &Connection, community: &str) -> Result<()> {
    if of_all(conn, community)?.is_some_and(|all| all.nothing()) {
        return Ok(());
    }
    for table in ["newcomers_rooms", "newcomers_horizon"] {
        let sql = format!("DELETE FROM {table} WHERE community = unhex(?1)");
        conn.prepare_cached(&sql)?.execute(params![community])?;
    }
    conn.prepare_cached(
        "INSERT INTO newcomers_horizon (community, author, went_ms) VALUES (unhex(?1), x'', ?2)",
    )?
    .execute(params![community, NONE])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use osp_proto::{
        CertifiedKey, SignedObject,
        reply::{MAX_REPLY_RECORD_BYTES, MAX_TEXT_BYTES, SALT_BYTES},
        standing::{DAY_MS, IssuerBasis, WALK_BATCH},
        types::EarlierKeys,
    };
    use tempfile::TempDir;

    use super::*;
    use crate::community::Received;
    use crate::db::{
        Db,
        community::{Came, Draw},
        community_budget::{Admission, Needed},
        community_discussion::{
            Discussion, Part, Wants, make_room,
            tests::{admit, founding, room, size, taken},
        },
        community_level::tests::{Newcomer, entry, jo, offered_with, passes, vouched_by_alice},
        community_line::{Above, LineCame, LineFor},
        community_placements::tests::{at, held, take},
        community_replies::tests::{
            Said, Talk, declare, from_peer, hear_with, key_of_peer, listening, say, take_back, talk,
        },
        community_walk::tests::{key, voucher},
    };

    const MINUTE: i64 = 60 * 1000;
    const NO_ROOM: Received = Received::NoRoom { essential: false };
    const STORED: Received = Received::Stored { woke: 0 };

    /// Room for whatever comes.
    fn wide() -> DiscussionRoom {
        room(1 << 30, 1 << 30)
    }

    /// The same room, for what the node's owner looks for: only the order
    /// says what has a place.
    fn looks(room: DiscussionRoom) -> DiscussionRoom {
        DiscussionRoom {
            looked_for: true,
            ..room
        }
    }

    /// Every newcomer's horizon there is, by whose it is: the date, and which
    /// of all that went was the last of theirs. And what holds for everyone.
    fn horizons(db: &Db, t: &Talk) -> (Option<OfAll>, BTreeMap<String, (i64, i64)>) {
        let conn = db.conn();
        let theirs = conn
            .prepare(
                "SELECT lower(hex(author)), went_ms, at FROM newcomers_horizon
                 WHERE author <> x''",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        (of_all(&conn, &t.w.c.to_string()).unwrap(), theirs)
    }

    fn hex(who: &Newcomer) -> String {
        who.is().to_string()
    }

    /// `n` reactions of `who`'s, a minute apart from `from` on.
    fn reactions(t: &Talk, who: &Newcomer, n: i64, from: i64) -> Vec<Said> {
        (0..n)
            .map(|n| who.says(t, None, "🔥", from + n * MINUTE))
            .collect()
    }

    /// Words of `who`'s on `basis`, `bytes` of them with their record.
    fn words(
        t: &Talk,
        who: &Newcomer,
        basis: &Option<IssuerBasis>,
        bytes: u64,
        dated: i64,
    ) -> Said {
        let of = |text: &str| {
            let (key, declared) = (&who.key, &who.declaration);
            say(key, t, None, declared, basis.clone(), text, dated)
        };
        let said = of(&"a".repeat((bytes - size(&of(""))) as usize));
        assert_eq!(size(&said), bytes);
        said
    }

    /// A record comes by itself and not with what it lacks, as one that's
    /// fetched for what waits does.
    fn alone(
        db: &Db,
        obj: &SignedObject,
        beside: Option<Came>,
        room: DiscussionRoom,
        now: i64,
    ) -> Received {
        let admission = Admission {
            discussion: Some(room),
            in_hand: true,
            ..Admission::default()
        };
        db.receive_admitted_with(
            obj,
            beside.as_ref(),
            Some(key_of_peer()),
            now,
            |o| o.verify(),
            Some(&admission),
        )
        .unwrap()
        .received
    }

    /// Jo's node, full of newcomers' talk: Ned's three reactions, dated
    /// before the four of each of two identities of Mallory's. Their tenth
    /// holds six, and nothing is free.
    struct Full {
        t: Talk,
        dir: TempDir,
        db: Db,
        ned: Newcomer,
        neds: Vec<Said>,
        hers: Vec<(Newcomer, Vec<Said>)>,
        room: DiscussionRoom,
        now: i64,
    }

    impl Full {
        fn new() -> Full {
            let t = talk();
            let (dir, db) = listening(&t);
            let now = at(9);
            let ned = Newcomer::new(&t, 50);
            let neds = reactions(&t, &ned, 3, at(3));
            let hers: Vec<_> = [60, 61]
                .map(|n| Newcomer::new(&t, n))
                .map(|who| {
                    let said = reactions(&t, &who, 4, at(4));
                    (who, said)
                })
                .into();
            for (who, said) in hers
                .iter()
                .map(|(who, said)| (who, said))
                .chain([(&ned, &neds)])
            {
                for said in said {
                    offered_with(&db, said, who, wide(), now);
                }
            }
            db.refresh_standing(&t.w.c, now).unwrap();
            let room = room(10 * 6 * size(&neds[0]), 0);
            Full {
                t,
                dir,
                db,
                ned,
                neds,
                hers,
                room,
                now,
            }
        }

        /// A member writes, and needs a byte more than is free: the oldest
        /// of whoever holds the most goes.
        fn a_member_writes(&self) {
            let c = self.t.w.c;
            let talk = Discussion {
                owner: None,
                half: self.room.half,
                now: self.now,
            };
            let gave = self.db.ask_for_room(&talk, &c, 1, false).unwrap().unwrap();
            assert!(gave.removed > 0);
        }

        /// One of each of Mallory's went, and the first of the two reacts
        /// five times more, in room that just does for each. By the order
        /// what went of the second has a place among those.
        fn two_went() -> Full {
            let f = Full::new();
            f.a_member_writes();
            f.a_member_writes();
            assert!(f.hers.iter().all(|(_, said)| !f.holds(&said[0])));
            let (who, more) = (&f.hers[0].0, reactions(&f.t, &f.hers[0].0, 5, at(5)));
            for said in &more {
                let fits = DiscussionRoom {
                    free: size(said),
                    ..f.room
                };
                offered_with(&f.db, said, who, fits, f.now);
            }
            f
        }

        /// The same as it starts again.
        fn starts_again(self) -> Full {
            let path = self.dir.path().join("t.db");
            drop(self.db);
            Full {
                db: Db::open(&path).unwrap(),
                ..self
            }
        }

        fn holds(&self, said: &Said) -> bool {
            held(&self.db, &said.0)
        }

        /// Whether a list's entry for `said` is passed by with `room`, and
        /// what the store says to it.
        fn offered(&self, said: &Said, room: DiscussionRoom) -> (bool, Received) {
            let passed = passes(&self.db, &self.t, said, &room, &jo());
            (passed, admit(&self.db, said, room, self.now).received)
        }

        /// A record of talk comes, which the store has already, where so much
        /// is free: the node looks at its room.
        fn had(&self, free: u64) {
            let said = self.neds.iter().find(|said| self.holds(said)).unwrap();
            let room = DiscussionRoom { free, ..self.room };
            assert_eq!(
                admit(&self.db, said, room, self.now).received,
                Received::Had
            );
        }
    }

    /// What went may take another's place once there was room for a reply of
    /// its size, and no sooner: free, or inside the newcomers' tenth. The
    /// second of Mallory's identities has three here and the first eight, so
    /// by the order what went of the second's has a place.
    ///
    /// Once another of somebody's went, the room there was before that counts
    /// for none of theirs, and counts on for the others'.
    #[test]
    fn what_went_may_come_once_there_was_room_for_a_reply_of_its_size() {
        let f = Full::two_went();
        let went = &f.hers[1].1[0];
        let bytes = size(went);
        let c = f.t.w.c;
        assert!(!passes(&f.db, &f.t, went, &looks(f.room), &jo()));
        assert_eq!(f.offered(went, f.room), (true, NO_ROOM));
        // Almost enough, a byte less than is counted, and then enough.
        for free in [bytes - 1, bytes / STEP * STEP] {
            f.had(free);
            assert_eq!(f.offered(went, f.room), (true, NO_ROOM), "{free} were free");
        }
        let newcomers = || f.db.discussion_bytes(&c).unwrap().newcomers_hold();
        let note = |room: DiscussionRoom| {
            let held = newcomers();
            there_is_room(&f.db.conn(), &c, &room, held, f.now).unwrap();
        };
        let behind = |who: &Newcomer, said: &Said, bytes: u64| {
            let (by, id) = (hex(who), said.0.id().to_string());
            let comes = Comes {
                author: &by,
                dated: (entry(said).1, &id),
                bytes,
            };
            is_behind(&f.db.conn(), &c.to_string(), &comes, f.now).unwrap()
        };
        // Inside what newcomers are sure of it's room as well.
        let inside = |bytes: u64| room(10 * (newcomers() + bytes), 0);
        let enough = bytes.next_multiple_of(STEP);
        note(inside(enough - 1));
        assert!(behind(&f.hers[1].0, went, bytes));
        note(inside(enough));
        assert!(!behind(&f.hers[1].0, went, bytes));
        assert!(behind(&f.hers[1].0, went, enough + 1), "a larger one");
        assert!(!behind(&f.hers[0].0, &f.hers[0].1[0], bytes));

        // Another of the first's goes. Less room than before since then.
        f.a_member_writes();
        assert!(!f.holds(&f.hers[0].1[1]));
        f.had(bytes - 1);
        assert!(behind(&f.hers[0].0, &f.hers[0].1[0], bytes));
        assert!(!behind(&f.hers[1].0, went, bytes));
        // As a list's entry is asked about, it has to have been more.
        f.had(crate::db::community_level::ASKED_AS + STEP);
        assert_eq!(f.offered(went, f.room), (false, STORED));

        // With room for any reply nothing is kept of it.
        note(room(f.room.half, LARGEST_REPLY - 1));
        assert_eq!(horizons(&f.db, &f.t).1.len(), 2);
        note(room(f.room.half, LARGEST_REPLY));
        let (all, theirs) = horizons(&f.db, &f.t);
        assert!(all.unwrap().nothing() && theirs.is_empty());
        let rooms: i64 =
            f.db.conn()
                .query_row("SELECT COUNT(*) FROM newcomers_rooms", [], |r| r.get(0))
                .unwrap();
        assert_eq!(rooms, 0);
    }

    /// The room that was noted is bounded, and what there was most of since
    /// any of them went is what's looked up. Held against all of it written
    /// down, over rooms and goings drawn at random.
    #[test]
    fn the_most_room_since_any_of_them_went_is_known_from_a_few_rows() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let c = t.w.c.to_string();
        let mut draw = Draw(11);
        // Of each that went, the most room since.
        let mut since: Vec<u64> = Vec::new();
        let id = format!("{:064x}", 1);
        let mut rows = 0;
        for n in 0..3_000i64 {
            if since.is_empty() || draw.one_in(3) {
                let conn = db.conn();
                let tx = conn.unchecked_transaction().unwrap();
                let who = format!("{:064x}", 100 + since.len());
                moves_forward(&tx, &c, &who, (at(3) + n, &id), at(9)).unwrap();
                match draw.one_in(4) {
                    // Undone: it didn't go.
                    true => drop(tx),
                    false => {
                        tx.commit().unwrap();
                        since.push(0);
                    }
                }
            } else {
                let free = draw.below(LARGEST_REPLY + 1_000) * draw.below(2_000) / 2_000;
                if free >= LARGEST_REPLY {
                    continue;
                }
                there_is_room(&db.conn(), &t.w.c, &room(0, free), 1, at(9)).unwrap();
                if free >= SMALLEST_REPLY {
                    let free = free / STEP * STEP;
                    since.iter_mut().for_each(|most| *most = free.max(*most));
                }
            }
            let conn = db.conn();
            for at in [1, since.len() / 2, since.len()] {
                let most = at.checked_sub(1).map(|n| since[n]);
                let Some(most) = most else { continue };
                assert_eq!(
                    room_since(&conn, &c, at as i64).unwrap(),
                    most,
                    "{at} at {n}"
                );
            }
            let now: i64 = conn
                .query_row("SELECT COUNT(*) FROM newcomers_rooms", [], |r| r.get(0))
                .unwrap();
            rows = rows.max(now);
        }
        eprintln!("{} went, and {rows} rows at most", since.len());
        assert!(rows > 3 && rows as u64 <= LARGEST_REPLY / STEP);
    }

    /// The most a reply takes is the largest record there may be of one,
    /// 4,000 bytes of words with their salt, and its author's declaration,
    /// where a device's key signed both records.
    #[test]
    fn the_room_for_any_reply_takes_the_largest_there_is() {
        let t = talk();
        let quin = Newcomer::new(&t, 50);
        let words = "a".repeat(MAX_TEXT_BYTES);
        // A newcomer's names one issuer's voucher, a member's two.
        let vouchers = vec![t.post.id()];
        let basis = Some(IssuerBasis::Vouchers { vouchers });
        let said = say(&quin.key, &t, None, &quin.declaration, basis, &words, at(3));
        let phone = CertifiedKey::certify(
            &quin.key,
            key(51),
            osp_proto::rfc3339_from_ms(at(1) as u64),
            EarlierKeys::Retired,
        )
        .unwrap();
        let record = |obj: &SignedObject| {
            let signed = obj.signed_again(&phone).unwrap();
            serde_json::to_string(&signed).unwrap().len() as u64
        };
        // What a node keeps of a record is its payload in base64, with who
        // signed it, the signature and the certificate around it.
        let usual = record(&said.0);
        let largest = MAX_REPLY_RECORD_BYTES - said.0.payload_bytes().len();
        let most = usual + (largest as u64).div_ceil(3) * 4;
        let declared = record(&quin.declaration);
        let all = most + (MAX_TEXT_BYTES + SALT_BYTES) as u64 + declared;
        eprintln!("usual {usual}, the largest {most}, declared {declared}: {all} bytes in all");
        assert!(all <= LARGEST_REPLY, "{all}");
        assert!(size(&said) < all - declared);
    }

    /// What went before the node started isn't taken back either, though
    /// nobody's own date is known any more: when one last went is on disk.
    /// What's said since comes. What was said before does once there was room
    /// for it.
    ///
    /// The disk is asked once. It was for every reply that the store refused,
    /// where that's undone with the reply.
    #[test]
    fn what_went_before_a_start_isnt_taken_back_after_it() {
        let mut f = Full::two_went();
        let went = f.hers[1].1[0].clone();
        let last_went = f.now;
        f = f.starts_again();
        f.now += 10 * MINUTE;
        assert_eq!(horizons(&f.db, &f.t), (None, BTreeMap::new()));
        // By the store, before any list asked.
        assert_eq!(admit(&f.db, &went, f.room, f.now).received, NO_ROOM);
        let (all, theirs) = horizons(&f.db, &f.t);
        assert_eq!((all.unwrap().went_ms, theirs.len()), (last_went, 0));
        assert_eq!(f.offered(&went, f.room), (true, NO_ROOM));
        // Ned's next, said before it started, doesn't come in another's
        // place. What he says after does, in one of Mallory's.
        let before = f.ned.says(&f.t, None, "🌱", last_went);
        assert_eq!(f.offered(&before, f.room), (true, NO_ROOM));
        assert!(!passes(&f.db, &f.t, &before, &looks(f.room), &jo()));
        let after = f.ned.says(&f.t, None, "🌱", last_went + 1);
        assert_eq!(f.offered(&after, f.room), (false, STORED));
        f.had(crate::db::community_level::ASKED_AS + STEP);
        assert_eq!(f.offered(&went, f.room), (false, STORED));
    }

    /// This node's clock was an hour ahead once, as one of Mallory's went. It
    /// was set right, and the node starts again: the time on disk is an hour
    /// from now. What people say since isn't held back for that hour.
    #[test]
    fn a_clock_that_was_ahead_as_one_went_holds_back_nothing_thats_said_since() {
        let mut f = Full::two_went();
        let right = f.now;
        f.now += 60 * MINUTE;
        f.a_member_writes();
        f = f.starts_again();
        f.now = right + MINUTE;
        let next = f.ned.says(&f.t, None, "🌱", f.now);
        let (by, id) = (hex(&f.ned), next.0.id().to_string());
        let comes = |dated: i64| Comes {
            author: &by,
            dated: (dated, &id),
            bytes: size(&next),
        };
        let c = f.t.w.c.to_string();
        assert!(is_behind(&f.db.conn(), &c, &comes(f.now), f.now).unwrap());
        assert!(!is_behind(&f.db.conn(), &c, &comes(f.now + 1), f.now).unwrap());
    }

    /// A reply dated ahead of the node's clock comes with the date it came
    /// at. Let go and offered again, it comes at a later one. It's held
    /// against the date that was signed, and is no newer than itself.
    #[test]
    fn a_reply_dated_ahead_isnt_newer_when_it_comes_again() {
        let f = Full::new();
        let (mallory, signed) = (&f.hers[0].0, f.now + 5 * MINUTE);
        let ahead = mallory.says(&f.t, None, "🔥", signed);
        assert!(taken(&f.db, &ahead, wide(), f.now));
        let (c, by) = (f.t.w.c.to_string(), hex(mallory));
        let mut went = 0;
        while f.holds(&ahead) {
            f.a_member_writes();
            went += 1;
        }
        assert!(went >= 10, "all but the last of each went before it");
        assert_eq!(horizons(&f.db, &f.t).1[&by].0, signed);
        let id = ahead.0.id().to_string();
        let behind = |dated: i64| {
            let comes = Comes {
                author: &by,
                dated: (dated, &id),
                bytes: size(&ahead),
            };
            is_behind(&f.db.conn(), &c, &comes, f.now).unwrap()
        };
        // As it comes after so many minutes more.
        for minutes in [0, 1, 4, 5, 6, 60] {
            assert!(behind(signed.min(f.now + minutes * MINUTE)));
        }
        assert!(!behind(signed + 1));
    }

    /// What's undone is undone here too. Somebody's words are larger than
    /// what others have to give: theirs went for it one after the other,
    /// it wasn't enough, and all are back. Nobody's horizon has moved.
    #[test]
    fn what_didnt_go_after_all_moves_no_horizon() {
        let f = Full::new();
        f.a_member_writes();
        let before = horizons(&f.db, &f.t);
        let conn = f.db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        let (nora, c) = (Newcomer::new(&f.t, 70), f.t.w.c);
        let by = nora.is().to_string();
        let wants = Wants {
            dated: Some((f.now, "")),
            ..Wants::of(Part::Newcomers, &by, 8_000)
        };
        let made = make_room(&tx, &c, &wants, &f.room, None, f.now).unwrap();
        assert!(made.is_none());
        tx.commit().unwrap();
        drop(conn);
        assert_eq!(horizons(&f.db, &f.t), before);
    }

    /// What the owner asks for isn't held back: she opened the thread, and
    /// it has the place that the order gives it.
    #[test]
    fn what_the_owner_looks_for_has_its_place_by_the_order() {
        let f = Full::two_went();
        let went = &f.hers[1].1[0];
        assert_eq!(f.offered(went, f.room), (true, NO_ROOM));
        assert_eq!(f.offered(went, looks(f.room)), (false, STORED));
    }

    /// What another reply needs above itself is taken whatever its date:
    /// Nora answers what went of Mallory's, and both come, though nothing is
    /// free.
    #[test]
    fn what_an_answer_needs_above_itself_isnt_held_back() {
        let f = Full::new();
        f.a_member_writes();
        f.a_member_writes();
        let (mallory, hers) = (&f.hers[0].0, &f.hers[0].1);
        assert_eq!(f.offered(&hers[0], f.room), (true, NO_ROOM));
        let nora = Newcomer::new(&f.t, 70);
        let answer = nora.says(&f.t, Some(&hers[0]), "🌱", f.now);
        let came = line(
            &f.db,
            &f.t,
            &[(&answer, &nora), (&hers[0], mallory)],
            f.room,
            f.now,
        );
        assert!(matches!(came, LineCame::Stored { .. }), "{came:?}");
        assert!(f.holds(&hers[0]) && f.holds(&answer));
    }

    /// A reply another one here waits for is stored by itself, whatever
    /// went of its author's since.
    #[test]
    fn a_reply_that_one_here_waits_for_isnt_held_back() {
        let f = Full::two_went();
        let hers = &f.hers[1].1[0];
        let came = |needed: Needed| {
            let admission = Admission {
                discussion: Some(f.room),
                needed,
                ..Admission::default()
            };
            f.db.receive_admitted_with(
                &hers.0,
                Some(&Came::Text(hers.1.clone())),
                Some(key_of_peer()),
                f.now,
                |o| o.verify(),
                Some(&admission),
            )
            .unwrap()
            .received
        };
        assert_eq!(came(Needed::No), NO_ROOM);
        assert_eq!(came(Needed::Context), STORED);
    }

    /// The room a record found when it came says nothing of the room there is
    /// once it's looked at again. Nora's reaction came while much was free,
    /// and waits for her declaration. Zoe's words did, and wait for a round
    /// to walk her voucher. Then the room fills, and two of Mallory's go.
    /// Nora's declaration comes, and the round. What went stays out.
    #[test]
    fn what_waited_says_nothing_of_the_room_there_is_when_its_looked_at_again() {
        let f = Full::new();
        let (c, now) = (f.t.w.c, f.now);
        let [nora, zoe] = [70, 71].map(|n| Newcomer::new(&f.t, n));
        let much = room(f.room.half, 2 * LARGEST_REPLY);
        let noras = nora.says(&f.t, None, "🌱", at(5));
        let text = Some(Came::Text(noras.1.clone()));
        let got = alone(&f.db, &noras.0, text, much, now);
        assert!(matches!(got, Received::Waiting { .. }), "{got:?}");
        let vouched = voucher(&f.t.w.alice, c, &zoe.key, &[], 2);
        take(&f.db, &vouched, now).unwrap();
        let basis = Some(IssuerBasis::Vouchers {
            vouchers: vec![vouched.id()],
        });
        let zoes = words(&f.t, &zoe, &basis, 1_500, at(5));
        let text = Some(Came::Text(zoes.1.clone()));
        let got = alone(&f.db, &zoes.0, text, much, now);
        assert!(matches!(got, Received::Waiting { .. }), "{got:?}");
        alone(&f.db, &zoe.declaration, None, much, now);

        // Somebody new comes, in the place of some of Mallory's. What waits
        // would go first for anything but a newcomer's.
        let oz = Newcomer::new(&f.t, 72);
        let basis = vouched_by_alice(&f.db, &f.t, &oz, now);
        let ozs = words(&f.t, &oz, &basis, 1_337, at(6));
        assert_eq!(offered_with(&f.db, &ozs, &oz, f.room, now), STORED);
        let stays_out = |when: &str| {
            for (_, said) in &f.hers {
                assert_eq!(f.offered(&said[0], f.room), (true, NO_ROOM), "{when}");
            }
            let (_, theirs) = horizons(&f.db, &f.t);
            assert!(f.hers.iter().all(|(who, _)| theirs.contains_key(&hex(who))));
        };
        stays_out("as they went");
        let fits = DiscussionRoom {
            free: serde_json::to_string(&nora.declaration).unwrap().len() as u64,
            ..f.room
        };
        alone(&f.db, &nora.declaration, None, fits, now);
        assert!(f.holds(&noras), "her reaction waited for that");
        stays_out("after what waited for a declaration");
        f.db.walk_vouchers(&c, WALK_BATCH, now).unwrap();
        assert_eq!(f.db.retry_replies(&c, now, |o| o.verify()).unwrap(), 1);
        assert!(f.holds(&zoes), "her words waited for that");
        stays_out("after what waited for a walk");
    }

    /// Room that comes in small pieces doesn't go to a flood for good. Six of
    /// Quin's went, and each of Mallory's four identities has as much as he
    /// has left. A member takes long replies back one after the other, never
    /// 5,000 bytes at a time, and Mallory's list is read first each time: her
    /// identities went on reacting. Once there was room for a reply of their
    /// size Quin's take the place of some of theirs, by the order, and he has
    /// as much as each of them in the end. Held back until there was room for
    /// any reply he kept what he had, and each of hers had two and a half
    /// times as much.
    #[test]
    fn room_that_comes_in_pieces_gives_people_their_part_again() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, now) = (t.w.c, at(9));
        let quin = Newcomer::new(&t, 50);
        let basis = vouched_by_alice(&db, &t, &quin, now);
        let quins: Vec<Said> = [1_337, 1_733, 1_584, 1_776, 1_483, 2_428]
            .into_iter()
            .chain([1_900, 1_873, 1_873, 1_873])
            .zip(0..)
            .map(|(bytes, n)| words(&t, &quin, &basis, bytes, at(3) + n))
            .collect();
        for said in &quins {
            offered_with(&db, said, &quin, wide(), now);
        }
        let hers: Vec<Newcomer> = (60..64).map(|n| Newcomer::new(&t, n)).collect();
        // Ten a day each, for four days.
        let mut flood = (0..160i64).map(|n| {
            let who = &hers[n as usize % 4];
            let dated = at(4) + n / 40 * DAY_MS + n;
            (who, who.says(&t, None, "🔥", dated))
        });
        for (who, said) in flood.by_ref().take(40) {
            offered_with(&db, &said, who, wide(), now);
        }
        let kim_s = declare(&t.w.kim, &t, at(1));
        let long = "a".repeat(4_000);
        let longs: Vec<Said> = (0..12)
            .map(|n| say(&t.w.kim, &t, None, &kim_s, founding(), &long, at(4) + n))
            .collect();
        for said in &longs {
            hear_with(&db, said, &kim_s, now).unwrap();
        }
        db.refresh_standing(&c, now).unwrap();
        let half = 10 * 5_000;
        let talk_ = Discussion {
            owner: None,
            half,
            now,
        };
        while held(&db, &quins[5].0) {
            db.ask_for_room(&talk_, &c, 1, false).unwrap().unwrap();
        }
        let cap = db.discussion_bytes(&c).unwrap().all();
        let free = || cap - db.discussion_bytes(&c).unwrap().all().min(cap);
        let holds = |who: &Newcomer| -> i64 {
            let sql = "SELECT SUM(bytes + text_bytes) FROM community_replies WHERE author = ?1";
            db.conn()
                .query_row(sql, params![hex(who)], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(holds(&quin), 7_519);
        let mut most = 0;
        for said in &longs {
            from_peer(&db, &take_back(&t.w.kim, &t, said, now), now).unwrap();
            most = most.max(free());
            while free() >= 900
                && let Some((who, said)) = flood.next()
            {
                offered_with(&db, &said, who, room(half, free()), now);
            }
            for said in &quins {
                let now_free = room(half, free());
                if !held(&db, &said.0) && !passes(&db, &t, said, &now_free, &jo()) {
                    admit(&db, said, now_free, now);
                }
            }
        }
        let each: Vec<i64> = hers.iter().map(holds).collect();
        eprintln!(
            "Quin has {} bytes, each of hers {each:?}; at most {most} were free at a time",
            holds(&quin)
        );
        assert!(most < 5_000);
        assert!(each.iter().all(|hers| holds(&quin) > hers - 1_000));
    }

    /// The newcomers that are kept are bounded, and of those past the bound
    /// none that went is let in for it. Five thousand identities' replies
    /// went, a second apart. Of somebody else's, what's dated in the last
    /// three thousand seconds and more isn't held back.
    ///
    /// Nor is what anybody said in the last ten minutes, however many of a
    /// flood's replies went in that time or are dated ahead.
    #[test]
    fn those_kept_are_bounded_and_past_that_what_was_just_said_isnt_held_back() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let c = t.w.c.to_string();
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        let (people, second, now) = (5_000i64, 1_000, at(9));
        let who = |n: i64| format!("{n:064x}");
        let id = who(0);
        let mut most = 0;
        // In no order of their dates.
        for n in (0..people).map(|n| n * 2_003 % people) {
            moves_forward(&tx, &c, &who(n), (at(3) + n * second, &id), now).unwrap();
            most = most.max(of_all(&tx, &c).unwrap().unwrap().kept);
        }
        assert_eq!(most, MOST_KEPT);
        let count: i64 = tx
            .query_row("SELECT COUNT(*) FROM newcomers_horizon", [], |r| r.get(0))
            .unwrap();
        let all = of_all(&tx, &c).unwrap().unwrap();
        assert_eq!(count, all.kept as i64 + 1);
        assert!(all.at > people / 2 && all.at <= people);
        let behind = |who: &str, dated: i64| {
            let comes = Comes {
                author: who,
                dated: (dated, &id),
                bytes: SMALLEST_REPLY,
            };
            is_behind(&tx, &c, &comes, now).unwrap()
        };
        for n in 0..people {
            assert!(behind(&who(n), at(3) + n * second), "{n}");
            assert!(!behind(&who(n), at(3) + people * second));
        }
        let stranger = who(people + 1);
        assert!(behind(&stranger, all.went_ms) && !behind(&stranger, all.went_ms + 1));
        assert!(all.went_ms < at(3) + 2_000 * second);
        // All of one date: they're forgotten together, and none comes.
        for n in 0..people {
            moves_forward(&tx, &c, &who(10_000 + n), (at(4), &id), now).unwrap();
        }
        let all = of_all(&tx, &c).unwrap().unwrap();
        assert!(all.kept <= MOST_KEPT);
        assert_eq!(all.went_ms, at(4));
        assert!(behind(&who(10_000), at(4)) && !behind(&who(10_000), at(4) + 1));
        // Half of them dated in the last minute, and half ten minutes ahead,
        // as nodes take them.
        for n in 0..2 * people {
            let dated = match n % 2 {
                0 => now - MINUTE + n,
                _ => now + AHEAD_MS,
            };
            moves_forward(&tx, &c, &who(20_000 + n), (dated, &id), now).unwrap();
        }
        let all = of_all(&tx, &c).unwrap().unwrap();
        assert_eq!(all.went_ms, now - AHEAD_MS);
        assert!(!behind(&stranger, now - AHEAD_MS + 1));
    }

    /// Somebody who writes: reactions, or on Alice's voucher words.
    struct Writes {
        who: Newcomer,
        basis: Option<IssuerBasis>,
        /// The voucher, if it hasn't come yet.
        comes: Option<SignedObject>,
    }

    /// The first of `line` and what it needs above it, which a peer sent,
    /// with what of their authors' declarations isn't here.
    fn line(
        db: &Db,
        t: &Talk,
        line: &[(&Said, &Newcomer)],
        room: DiscussionRoom,
        now: i64,
    ) -> LineCame {
        let admission = Admission {
            discussion: Some(room),
            ..Admission::default()
        };
        let mut evidence: BTreeMap<_, _> = BTreeMap::new();
        for (_, who) in line {
            if !held(db, &who.declaration) {
                evidence.insert(hex(who), who.declaration.clone());
            }
        }
        let evidence: Vec<_> = evidence.into_values().collect();
        let declared = evidence.iter().map(|e| serde_json::to_string(e).unwrap());
        let bytes = line.iter().map(|(said, _)| size(said)).sum::<u64>()
            + declared.map(|e| e.len() as u64).sum::<u64>();
        let sent = line.iter().map(|((obj, text), _)| {
            let above = Above {
                obj: obj.clone(),
                beside: Some(Came::Text(text.clone())),
                delete: None,
            };
            (obj.id(), above)
        });
        db.receive_line(
            &t.w.c,
            &line[0].0.0.id(),
            LineFor::Itself,
            sent.collect(),
            &evidence,
            bytes,
            key_of_peer(),
            now,
            |o| o.verify(),
            &admission,
        )
        .unwrap()
        .0
    }

    /// What was said, by whom, and under which of it.
    type Spoken = (Said, usize, Option<usize>);

    /// A node of a history made at random, and what the test knows of it.
    struct History {
        t: Talk,
        dir: TempDir,
        db: Db,
        now: i64,
        cap: u64,
        kim_s: SignedObject,
        people: Vec<Writes>,
        said: Vec<Spoken>,
        /// Of what was stored and went: the most room there was for one more
        /// newcomer's since, as the node saw it, and whether the node
        /// started again.
        went: BTreeMap<usize, (u64, bool)>,
        taken_back: BTreeSet<usize>,
        counts: Counts,
    }

    /// Of what was said, what's stored on the node and what waits there.
    type Here = (BTreeSet<usize>, BTreeSet<usize>);

    /// What newcomers are sure of on it.
    const SURE: u64 = 3_000;

    impl History {
        fn new(draw: &mut Draw) -> History {
            let t = talk();
            let (dir, db) = listening(&t);
            let now = at(9);
            let kim_s = declare(&t.w.kim, &t, at(1));
            let kims = say(&t.w.kim, &t, None, &kim_s, founding(), "Ripe", at(2));
            hear_with(&db, &kims, &kim_s, now).unwrap();
            // Three with words, two whose voucher hasn't come, and five who
            // react.
            let people = (50..60)
                .map(|n| {
                    let who = Newcomer::new(&t, n);
                    let vouched = voucher(&t.w.alice, t.w.c, &who.key, &[], 2);
                    let basis = Some(IssuerBasis::Vouchers {
                        vouchers: vec![vouched.id()],
                    });
                    match n {
                        50..53 => Writes {
                            basis: vouched_by_alice(&db, &t, &who, now),
                            who,
                            comes: None,
                        },
                        53..55 => Writes {
                            who,
                            basis,
                            comes: Some(vouched),
                        },
                        _ => Writes {
                            who,
                            basis: None,
                            comes: None,
                        },
                    }
                })
                .collect();
            History {
                t,
                dir,
                db,
                now,
                cap: 20_000 + draw.below(20_000),
                kim_s,
                people,
                said: Vec::new(),
                went: BTreeMap::new(),
                taken_back: BTreeSet::new(),
                counts: Counts::default(),
            }
        }

        /// The room the node has now, as it looks at it when a record of talk
        /// comes: what there is for one more newcomer's is noted.
        fn looks_at_its_room(&mut self) -> DiscussionRoom {
            let d = self.db.discussion_bytes(&self.t.w.c).unwrap();
            let free = self.cap.saturating_sub(d.all());
            let most = free.max(SURE.saturating_sub(d.newcomers_hold()));
            for (since, _) in self.went.values_mut() {
                *since = most.max(*since);
            }
            room(10 * SURE, free)
        }

        fn here(&self) -> Here {
            let waits = |n: &usize| {
                let id = self.said[*n].0.0.id();
                self.db.community_pending(&id).unwrap()
            };
            let all = 0..self.said.len();
            (
                all.clone().filter(|n| self.holds(*n)).collect(),
                all.filter(waits).collect(),
            )
        }

        fn holds(&self, n: usize) -> bool {
            held(&self.db, &self.said[n].0.0)
        }

        /// What came and went since `before`, but `comes`: notes what went,
        /// and says how many others' did, stored or waiting.
        fn since(&mut self, before: &Here, comes: Option<usize>) -> usize {
            let after = self.here();
            let stored = before.0.difference(&after.0);
            let gone: Vec<usize> = stored.copied().filter(|n| comes != Some(*n)).collect();
            let waited = before.1.iter().filter(|n| comes != Some(**n));
            let waited = waited.filter(|n| !after.0.contains(n) && !after.1.contains(n));
            let others = gone.len() + waited.count();
            self.went.extend(gone.into_iter().map(|n| (n, (0, false))));
            for n in after.0.difference(&before.0) {
                if self.went.remove(n).is_some() {
                    self.counts.again += 1;
                }
            }
            others
        }

        /// Somebody says something, now or as if it were a little later.
        fn says(&mut self, draw: &mut Draw, ahead: bool) -> usize {
            let by = draw.below(self.people.len() as u64) as usize;
            let Writes { who, basis, .. } = &self.people[by];
            let lately = self.said.len().min(12) as u64;
            let under = (lately > 0 && draw.one_in(3))
                .then(|| self.said.len() - 1 - draw.below(lately) as usize)
                .filter(|n| self.holds(*n));
            let above = under.map(|n| &self.said[n].0);
            let mut dated = self.now;
            if ahead && draw.one_in(4) {
                dated += draw.below(AHEAD_MS as u64) as i64;
            }
            // No earlier than the one it's under.
            dated = above.map_or(dated, |above| dated.max(entry(above).1));
            let next = match basis {
                Some(_) if !draw.one_in(4) => {
                    let text = "a".repeat(1 + draw.below(3_500) as usize);
                    let (key, declared) = (&who.key, &who.declaration);
                    say(key, &self.t, above, declared, basis.clone(), &text, dated)
                }
                _ => {
                    let text = "🌱".repeat(1 + draw.below(32) as usize);
                    who.says(&self.t, above, &text, dated)
                }
            };
            self.said.push((next, by, under));
            self.said.len() - 1
        }

        /// A member writes, or answers what's here.
        fn a_member_writes(&mut self, draw: &mut Draw) {
            let full = self.looks_at_its_room();
            let before = self.here();
            let held: Vec<usize> = before.0.iter().copied().collect();
            let under = (!held.is_empty() && draw.one_in(3))
                .then(|| &self.said[held[draw.below(held.len() as u64) as usize]].0);
            let text = "a".repeat(1 + draw.below(2_000) as usize);
            let (kim, t) = (&self.t.w.kim, &self.t);
            // No earlier than the one it's under, which may be dated ahead.
            let dated = under.map_or(self.now, |above| self.now.max(entry(above).1));
            let members = say(kim, t, under, &self.kim_s, founding(), &text, dated);
            admit(&self.db, &members, full, self.now);
            self.since(&before, None);
        }

        fn takes_one_back(&mut self, draw: &mut Draw) {
            let Some(n) = self.any(draw).filter(|n| self.holds(*n)) else {
                return;
            };
            if self.taken_back.insert(n) {
                let (said, by, _) = &self.said[n];
                let by = &self.people[*by].who.key;
                let sorry = take_back(by, &self.t, said, self.now);
                from_peer(&self.db, &sorry, self.now).unwrap();
            }
        }

        fn any(&self, draw: &mut Draw) -> Option<usize> {
            let n = self.said.len() as u64;
            (n > 0).then(|| draw.below(n) as usize)
        }

        /// The declaration of somebody comes, for what waits for it.
        fn a_declaration_comes(&mut self, draw: &mut Draw) {
            let by = draw.below(self.people.len() as u64) as usize;
            let declared = self.people[by].who.declaration.clone();
            if !self.db.community_awaited(&declared.id()).unwrap() {
                return;
            }
            let full = self.looks_at_its_room();
            let before = self.here();
            alone(&self.db, &declared, None, full, self.now);
            let after = self.here();
            self.counts.woke += after.0.difference(&before.0).count();
            self.since(&before, None);
        }

        /// A round: a voucher comes, all are walked, and what waited for that
        /// is looked at again.
        fn a_round(&mut self, draw: &mut Draw) {
            let by = draw.below(self.people.len() as u64) as usize;
            if let Some(vouched) = self.people[by].comes.take() {
                take(&self.db, &vouched, self.now).unwrap();
            }
            let before = self.here();
            let c = self.t.w.c;
            self.db.walk_vouchers(&c, WALK_BATCH, self.now).unwrap();
            let retried = self.db.retry_replies(&c, self.now, |o| o.verify());
            self.counts.woke += retried.unwrap();
            self.db.refresh_standing(&c, self.now).unwrap();
            self.since(&before, None);
        }

        /// A list offers `n`, as a pull has it: looked at by itself, and then,
        /// if it lacks its author's declaration or what it's under, stored
        /// with that. `by_itself`: what it lacks doesn't come with it, so it
        /// waits if it may.
        fn offers(&mut self, n: usize, by_itself: bool) {
            let waits = |n: usize| {
                let id = self.said[n].0.0.id();
                self.db.community_pending(&id).unwrap()
            };
            if self.holds(n) || waits(n) || self.taken_back.contains(&n) {
                return;
            }
            let mut above = Vec::new();
            let mut next = self.said[n].2;
            while let Some(up) = next.filter(|up| !self.holds(*up)) {
                above.push(up);
                next = self.said[up].2;
            }
            let unheard = |up: &usize| self.taken_back.contains(up) || waits(*up);
            if above.iter().any(unheard) || (by_itself && !above.is_empty()) {
                return;
            }
            let full = self.looks_at_its_room();
            self.counts.offered += 1;
            let (said, by, _) = &self.said[n];
            let passed = passes(&self.db, &self.t, said, &full, &jo());
            if let Some((_, started)) = self.went.get(&n)
                && passed
                && !passes(&self.db, &self.t, said, &looks(full), &jo())
            {
                self.counts.by_the_order += 1;
                self.counts.by_the_order_after_a_start += usize::from(*started);
            }
            let (author, dated) = (self.people[*by].who.is(), entry(said).1);
            let c = self.t.w.c;
            if self.db.discussion_day_full(&c, &author, dated).unwrap() {
                return;
            }
            let before = self.here();
            let text = Some(Came::Text(said.1.clone()));
            let first = alone(&self.db, &said.0, text, full, self.now);
            if matches!(first, Received::NoRoomToWait { .. }) && !by_itself {
                let of = |n: &usize| (&self.said[*n].0, &self.people[self.said[*n].1].who);
                let all: Vec<_> = [n].iter().chain(&above).map(of).collect();
                line(&self.db, &self.t, &all, full, self.now);
            }
            let after = self.here();
            let came = after.0.contains(&n) || after.1.contains(&n);
            let had = self.went.get(&n).copied();
            let bytes = size(&self.said[n].0);
            let others = self.since(&before, Some(n));
            // What went for what's above it is for the answer's sake.
            if came && others > 0 && above.is_empty() {
                self.counts.in_places += 1;
                if let Some((since, _)) = had {
                    assert!(
                        since >= bytes,
                        "reply {n}, {bytes} bytes, went and came back in the place of {others}, \
                         with at most {since} bytes of room since ({first:?})"
                    );
                    self.counts.after_room += 1;
                }
            }
        }
    }

    /// The rule, over histories made at random. Five identities react, some
    /// to each other's, and five people write words of every length on one
    /// voucher, which for two of them comes late. They go on writing while
    /// lists offer what was said, a stretch at a time, in order or not. Some
    /// of it waits for a declaration or for a voucher's walk. Members write
    /// and answer them, some take theirs back, and the room grows and
    /// shrinks. In every other history the node starts again now and then.
    /// In the others some replies are dated up to ten minutes ahead.
    ///
    /// **No reply that went comes back in another's place before there was
    /// room for a reply of its size.** What's above an answer that comes is
    /// no such case: it's taken for the answer's sake. And by who holds how
    /// much alone many would have come back: the test says how many.
    ///
    /// Each history is the same every time. `OSP_HISTORIES` makes more of
    /// them than the eight it takes as a rule.
    #[test]
    fn what_went_isnt_taken_in_anothers_place_before_there_was_room_for_it() {
        let histories = std::env::var("OSP_HISTORIES").ok();
        let histories: u64 = histories.map_or(8, |n| n.parse().unwrap());
        let next = std::sync::atomic::AtomicU64::new(1);
        let some = || {
            let mut some = Vec::new();
            loop {
                let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                match seed <= histories {
                    true => some.push(history(seed)),
                    false => return some,
                }
            }
        };
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let each: Vec<Counts> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..threads).map(|_| scope.spawn(some)).collect();
            let done = threads.into_iter().map(|thread| thread.join().unwrap());
            done.flatten().collect()
        });
        let sum = |f: fn(&Counts) -> usize| each.iter().map(f).sum::<usize>();
        let all = Counts {
            offered: sum(|c| c.offered),
            again: sum(|c| c.again),
            in_places: sum(|c| c.in_places),
            after_room: sum(|c| c.after_room),
            woke: sum(|c| c.woke),
            by_the_order: sum(|c| c.by_the_order),
            by_the_order_after_a_start: sum(|c| c.by_the_order_after_a_start),
        };
        let some_would = each.iter().filter(|c| c.by_the_order > 0).count();
        eprintln!(
            "{} histories: {all:?}; in {some_would} some would have",
            each.len()
        );
        assert!(all.again > 40 && all.in_places > 100, "{all:?}");
        assert!(all.after_room > 10 && all.woke > 3, "{all:?}");
        assert!(
            all.by_the_order > 10 && 2 * some_would >= each.len(),
            "{all:?}"
        );
        assert!(all.by_the_order_after_a_start > 3, "{all:?}");
    }

    #[derive(Debug, Default)]
    struct Counts {
        /// Replies that lists offered and the node didn't have.
        offered: usize,
        /// Of those that had gone, stored again, for whatever reason.
        again: usize,
        /// Replies that came in another's place, to be stored or to wait.
        in_places: usize,
        /// Of those, ones that had gone, with room for them since.
        after_room: usize,
        /// Replies that waited and were stored once they were looked at again.
        woke: usize,
        /// That had gone and were passed by, where who holds how much alone
        /// would have let them in. And those of them the node let go before
        /// it last started.
        by_the_order: usize,
        by_the_order_after_a_start: usize,
    }

    fn history(seed: u64) -> Counts {
        let mut draw = Draw(seed * 7_919);
        let mut h = History::new(&mut draw);
        let starts = seed.is_multiple_of(2);
        for _ in 0..240 {
            h.now += MINUTE / 6 + draw.below(12 * MINUTE as u64) as i64;
            h.db.expire_community_pending(h.now).unwrap();
            match draw.below(100) {
                0..30 => {
                    let n = h.says(&mut draw, !starts);
                    let by_itself = draw.one_in(2);
                    h.offers(n, by_itself);
                }
                30..74 => {
                    // A list offers a stretch of what was said.
                    let from = h.any(&mut draw).unwrap_or(0);
                    let stretch = 1 + draw.below(8) as usize;
                    let mut offers: Vec<usize> = (from..h.said.len()).take(stretch).collect();
                    if draw.one_in(2) {
                        offers.reverse();
                    }
                    let by_itself = draw.one_in(3);
                    for n in offers {
                        h.offers(n, by_itself);
                    }
                }
                74..82 => h.a_member_writes(&mut draw),
                82..85 => h.takes_one_back(&mut draw),
                // A copy goes or comes, a small one as a rule.
                85..87 => h.cap += draw.below(1_500) * (1 + 11 * u64::from(draw.one_in(8))),
                87..91 => h.cap = h.cap.saturating_sub(draw.below(1_500)).max(12_000),
                91..94 => h.a_declaration_comes(&mut draw),
                94..98 => h.a_round(&mut draw),
                _ if starts => {
                    let path = h.dir.path().join("t.db");
                    // What's open is closed before it's opened again.
                    drop(std::mem::replace(&mut h.db, nobodys()));
                    h.db = Db::open(&path).unwrap();
                    h.went.values_mut().for_each(|(_, started)| *started = true);
                }
                _ => {}
            }
        }
        h.counts
    }

    /// A database that's nobody's, while another is opened again.
    fn nobodys() -> Db {
        let dir = tempfile::tempdir().unwrap();
        Db::open(&dir.path().join("t.db")).unwrap()
    }
}
