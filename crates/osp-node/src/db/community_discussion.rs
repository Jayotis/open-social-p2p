//! Discussion's room on a node (ADR 0049, 6.0c, 6.0d and 6.0g; changes 9
//! and 10): what a community's talk takes, who gives way when room is
//! wanted, and what's remembered of a reply its author took back.
//!
//! **What counts as discussion:** replies with their texts, their deletes,
//! the declarations held as their evidence, and tombstones. None of it is
//! essential. The store keeps the bytes of each for every community as the
//! rows change (`community_discussion`), so a round reads one row.
//!
//! **Two parts.** A reply whose basis showed a recognized member is in the
//! members' part, and any other in the newcomers', for as long as it's
//! held. When a member answers a newcomer, the newcomers' replies above
//! that answer count with the members' from then on: the answer can't be
//! kept without them.
//!
//! **Who gives way** ([`make_room`]). Discussion and files share what a
//! community has left after its records, split at half. Room that nothing
//! is using is used by whoever wants it. When a reply doesn't fit:
//!
//! - a member's reply first takes the room newcomers' replies hold past
//!   their tenth of the half; then, while discussion holds less than half,
//!   copies the node fetched on its own, never a file the owner opened
//!   that's inside its share; and past half, discussion's own oldest tips;
//! - a newcomer's reply inside the newcomers' tenth does the same, and
//!   never lets another newcomer's reply go;
//! - a newcomer's reply past the tenth takes the place of the oldest tip
//!   of whichever newcomer holds the most there, which is its own author
//!   if that's who floods, and lets nothing else go.
//!
//! **What waits is a newcomer's.** A reply left waiting for its author's
//! declaration, the reply above it or a voucher takes room as a
//! newcomer's reply would, whatever basis it names, and so does a
//! declaration that comes for it: nothing has shown yet whose they are.
//! Once the reply is checked it's stored in that room, in the part its
//! basis put it in.
//!
//! **Tips first.** A reply goes only when the node holds no reply to it
//! ([`Discussion`]), the oldest first, in threads the owner opened or
//! wrote in last, and never one of the owner's own. A chain is let go
//! from its last reply up, one read for each.
//!
//! **Older replies the owner opened** (6.4, `community_reading`) take at
//! most half of discussion's half. What's past it goes before anything
//! else when room is wanted, and one more of them comes in past it only
//! in the place of another opened thread's.
//!
//! **The horizon** is the date a node lists discussion after. It's 30
//! days before the day it subscribes, and none on a founder's node. When
//! tips go for room it moves forward to the newest one let go, so that
//! reply isn't asked for again, and it goes back when room is given.
//!
//! **Tombstones** (`community_reply_tombstones`): the ID and the author
//! of a reply that was taken back, kept when the node lets the reply go
//! or never held it, so its text isn't taken from a peer that hasn't
//! heard. One is only ever made from a delete this node checked the
//! signature of, and applies only to a record by the identity that signed
//! it: what a peer's list says of a delete makes none. They have no end
//! date, and are bounded by a tenth of discussion's half, the oldest
//! going first. The newcomers' are bounded by a tenth of that, by
//! itself: they don't use room the members' leave free.

use anyhow::{Result, bail};
use osp_proto::{
    ObjectId, Payload, SignedObject,
    community::CommunityId,
    reply::{HORIZON_MS, Standing},
    standing::Status,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{
    Db,
    community_budget::{
        Freed, Given, GivesRoom, TOMBSTONE_BYTES, release_copies_in, remove_record,
    },
    community_reading, community_standing,
};

/// Whether `community_records r` is discussion's: a reply, a delete of
/// one, or a declaration held as a reply's evidence.
pub(super) const DISCUSSION: &str =
    "(r.kind = 'reply' OR r.evidence OR (r.kind = 'delete' AND r.scope IS 'discussion'))";

/// The migration for discussion's room (changes 9 and 10).
///
/// `community_discussion`: one row a community. `members` and `newcomers`
/// are the bytes of the replies in each part, records and texts together;
/// `texts` the texts and salts among those, which no record's bytes count;
/// `deletes` and `evidence` the records of those kinds; and the two counts
/// of tombstones. `since_ms` is the horizon, null for none, and
/// `pushed_from_ms` where lack of room pushed it from, 0 for "from the
/// start", null when it wasn't pushed.
///
/// `community_pending.room`: for a record of discussion that waits, the
/// room it was given when it came ([`Parked`]), as JSON.
pub(super) const DISCUSSION_STEP: &str = "
    ALTER TABLE community_pending ADD COLUMN room TEXT;
    CREATE TABLE community_discussion (
        community            TEXT PRIMARY KEY,
        members              INTEGER NOT NULL DEFAULT 0,
        newcomers            INTEGER NOT NULL DEFAULT 0,
        texts                INTEGER NOT NULL DEFAULT 0,
        deletes              INTEGER NOT NULL DEFAULT 0,
        evidence             INTEGER NOT NULL DEFAULT 0,
        tombstones           INTEGER NOT NULL DEFAULT 0,
        tombstones_newcomers INTEGER NOT NULL DEFAULT 0,
        started              INTEGER NOT NULL DEFAULT 0,
        since_ms             INTEGER,
        pushed_from_ms       INTEGER
    ) WITHOUT ROWID;
    CREATE TABLE community_reply_tombstones (
        community TEXT NOT NULL,
        target    TEXT NOT NULL,
        actor     TEXT NOT NULL,
        newcomer  INTEGER NOT NULL,
        made_ms   INTEGER NOT NULL,
        PRIMARY KEY (target, actor)
    ) WITHOUT ROWID;
    CREATE INDEX community_reply_tombstones_by_age
        ON community_reply_tombstones (community, newcomer, made_ms);

    CREATE TRIGGER community_discussion_reply_in AFTER INSERT ON community_replies
    BEGIN
        INSERT OR IGNORE INTO community_discussion (community) VALUES (NEW.community);
        UPDATE community_discussion
           SET members = members
                   + CASE WHEN NEW.part = 'members' THEN NEW.bytes + NEW.text_bytes ELSE 0 END,
               newcomers = newcomers
                   + CASE WHEN NEW.part = 'members' THEN 0 ELSE NEW.bytes + NEW.text_bytes END,
               texts = texts + NEW.text_bytes
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_discussion_reply_out AFTER DELETE ON community_replies
    BEGIN
        UPDATE community_discussion
           SET members = members
                   - CASE WHEN OLD.part = 'members' THEN OLD.bytes + OLD.text_bytes ELSE 0 END,
               newcomers = newcomers
                   - CASE WHEN OLD.part = 'members' THEN 0 ELSE OLD.bytes + OLD.text_bytes END,
               texts = texts - OLD.text_bytes
         WHERE community = OLD.community;
    END;
    CREATE TRIGGER community_discussion_reply_changed
        AFTER UPDATE OF text_bytes, part ON community_replies
    BEGIN
        UPDATE community_discussion
           SET members = members
                   - CASE WHEN OLD.part = 'members' THEN OLD.bytes + OLD.text_bytes ELSE 0 END
                   + CASE WHEN NEW.part = 'members' THEN NEW.bytes + NEW.text_bytes ELSE 0 END,
               newcomers = newcomers
                   - CASE WHEN OLD.part = 'members' THEN 0 ELSE OLD.bytes + OLD.text_bytes END
                   + CASE WHEN NEW.part = 'members' THEN 0 ELSE NEW.bytes + NEW.text_bytes END,
               texts = texts - OLD.text_bytes + NEW.text_bytes
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_discussion_reply_fixed
        BEFORE UPDATE OF id, community, bytes ON community_replies
    BEGIN
        SELECT RAISE(ABORT, 'a held reply keeps its record');
    END;

    CREATE TRIGGER community_discussion_record_in AFTER INSERT ON community_records
        WHEN NEW.evidence OR (NEW.kind = 'delete' AND NEW.scope IS 'discussion')
    BEGIN
        INSERT OR IGNORE INTO community_discussion (community) VALUES (NEW.community);
        UPDATE community_discussion
           SET evidence = evidence + CASE WHEN NEW.evidence THEN NEW.bytes ELSE 0 END,
               deletes = deletes + CASE WHEN NEW.evidence THEN 0 ELSE NEW.bytes END
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_discussion_record_out AFTER DELETE ON community_records
        WHEN OLD.evidence OR (OLD.kind = 'delete' AND OLD.scope IS 'discussion')
    BEGIN
        UPDATE community_discussion
           SET evidence = evidence - CASE WHEN OLD.evidence THEN OLD.bytes ELSE 0 END,
               deletes = deletes - CASE WHEN OLD.evidence THEN 0 ELSE OLD.bytes END
         WHERE community = OLD.community;
    END;
    CREATE TRIGGER community_discussion_record_scope AFTER UPDATE OF scope ON community_records
        WHEN NEW.kind = 'delete'
         AND (OLD.scope IS 'discussion') <> (NEW.scope IS 'discussion')
    BEGIN
        INSERT OR IGNORE INTO community_discussion (community) VALUES (NEW.community);
        UPDATE community_discussion
           SET deletes = deletes
               + CASE WHEN NEW.scope IS 'discussion' THEN NEW.bytes ELSE -NEW.bytes END
         WHERE community = NEW.community;
    END;

    CREATE TRIGGER community_discussion_tombstone_in
        AFTER INSERT ON community_reply_tombstones
    BEGIN
        INSERT OR IGNORE INTO community_discussion (community) VALUES (NEW.community);
        UPDATE community_discussion
           SET tombstones = tombstones + (NOT NEW.newcomer),
               tombstones_newcomers = tombstones_newcomers + (NEW.newcomer <> 0)
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_discussion_tombstone_out
        AFTER DELETE ON community_reply_tombstones
    BEGIN
        UPDATE community_discussion
           SET tombstones = tombstones - (NOT OLD.newcomer),
               tombstones_newcomers = tombstones_newcomers - (OLD.newcomer <> 0)
         WHERE community = OLD.community;
    END;
    CREATE TRIGGER community_discussion_tombstone_fixed
        BEFORE UPDATE ON community_reply_tombstones
    BEGIN
        SELECT RAISE(ABORT, 'a tombstone is made and removed, never changed');
    END;";

/// What a community's discussion holds on this node, in bytes, and its
/// tombstones by count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DiscussionBytes {
    /// Replies in the members' part, records and texts.
    pub members: u64,
    /// Replies in the newcomers' part, the same.
    pub newcomers: u64,
    /// Of both, the texts and salts: what no record's bytes count.
    pub texts: u64,
    pub deletes: u64,
    pub evidence: u64,
    pub tombstones: u64,
    pub tombstones_newcomers: u64,
    /// Of the replies, those that came because the owner opened their
    /// thread (6.4): counted in `members` or `newcomers` too.
    pub opened: u64,
}

impl DiscussionBytes {
    /// Everything discussion holds.
    pub(crate) fn all(&self) -> u64 {
        self.members + self.newcomers + self.deletes + self.evidence + self.tombstone_bytes()
    }

    pub(crate) fn tombstone_bytes(&self) -> u64 {
        (self.tombstones + self.tombstones_newcomers) * TOMBSTONE_BYTES
    }

    /// What it holds that isn't a stored record's bytes: texts and
    /// tombstones. The rest is counted among the community's records.
    pub(crate) fn beside_records(&self) -> u64 {
        self.texts + self.tombstone_bytes()
    }
}

/// `community`'s discussion as the database keeps it.
pub(super) fn held(conn: &Connection, community: &str) -> Result<DiscussionBytes> {
    let row = conn
        .prepare_cached(
            "SELECT members, newcomers, texts, deletes, evidence, tombstones,
                    tombstones_newcomers, opened
             FROM community_discussion WHERE community = ?1",
        )?
        .query_row(params![community], |r| {
            let n = |i: usize| -> rusqlite::Result<u64> { Ok(r.get::<_, i64>(i)?.max(0) as u64) };
            Ok(DiscussionBytes {
                members: n(0)?,
                newcomers: n(1)?,
                texts: n(2)?,
                deletes: n(3)?,
                evidence: n(4)?,
                tombstones: n(5)?,
                tombstones_newcomers: n(6)?,
                opened: n(7)?,
            })
        })
        .optional()?;
    Ok(row.unwrap_or_default())
}

/// The same added up from the rows: what the kept row must equal. It
/// visits every reply the community holds, so only tests and debug
/// builds call it.
#[cfg(any(test, debug_assertions))]
pub(super) fn summed(conn: &Connection, community: &str) -> Result<DiscussionBytes> {
    let n = |sql: &str| -> Result<u64> {
        let v: i64 = conn.query_row(sql, params![community], |r| r.get(0))?;
        Ok(v.max(0) as u64)
    };
    Ok(DiscussionBytes {
        members: n(
            "/* check */ SELECT COALESCE(SUM(bytes + text_bytes), 0) FROM community_replies
             WHERE community = ?1 AND part = 'members'",
        )?,
        newcomers: n(
            "/* check */ SELECT COALESCE(SUM(bytes + text_bytes), 0) FROM community_replies
             WHERE community = ?1 AND part <> 'members'",
        )?,
        texts: n("/* check */ SELECT COALESCE(SUM(
                 COALESCE(length(CAST(salt AS BLOB)), 0)
                 + COALESCE(length(CAST(text AS BLOB)), 0)), 0)
             FROM community_replies WHERE community = ?1")?,
        deletes: n(
            "/* check */ SELECT COALESCE(SUM(bytes), 0) FROM community_records
             WHERE community = ?1 AND kind = 'delete' AND scope IS 'discussion'",
        )?,
        evidence: n(
            "/* check */ SELECT COALESCE(SUM(bytes), 0) FROM community_records
             WHERE community = ?1 AND evidence",
        )?,
        tombstones: n("/* check */ SELECT COUNT(*) FROM community_reply_tombstones
             WHERE community = ?1 AND NOT newcomer")?,
        tombstones_newcomers: n("/* check */ SELECT COUNT(*) FROM community_reply_tombstones
             WHERE community = ?1 AND newcomer")?,
        opened: n(
            "/* check */ SELECT COALESCE(SUM(bytes + text_bytes), 0) FROM community_replies
             WHERE community = ?1 AND opened",
        )?,
    })
}

/// The part of discussion's room a reply is counted in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Members,
    Newcomers,
}

impl Part {
    pub(super) fn of(standing: Standing) -> Self {
        match standing.member() {
            true => Part::Members,
            false => Part::Newcomers,
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Part::Members => "members",
            Part::Newcomers => "newcomers",
        }
    }
}

/// A community's room for discussion in one round, as the budget gives it
/// to a record of discussion before it's checked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct DiscussionRoom {
    /// Half of what the community has left after its other records:
    /// discussion's side of the split with files.
    pub half: u64,
    /// Room nothing is using: inside the community's share and the
    /// budget.
    pub free: u64,
    /// The community's room for media, for the files the owner opened to
    /// keep their place in.
    pub media_room: u64,
    /// The record waited in the pending table and is checked again: its
    /// room was made when it was left to wait, and none is made again.
    #[serde(default)]
    pub woken: bool,
}

/// What's kept beside a record of discussion while it waits, so that it's
/// stored by the same rules as one that didn't wait: the room the budget
/// gave it, and whose node this is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Parked {
    pub room: DiscussionRoom,
    pub owner: Option<String>,
    pub own: bool,
}

/// A tenth: the newcomers' sure part of discussion's half, and
/// tombstones' part of it (both provisional).
pub(crate) fn tenth(of: u64) -> u64 {
    of / 10
}

/// Makes room for `size` bytes of discussion in `community`: a reply in
/// `part` by `author`, a delete, or a declaration (the module's rules).
/// `older`: the reply counts as opened, in this thread (6.4).
/// What went for it, or none if it doesn't fit: then the caller stores
/// nothing, and dropping its transaction undoes what went here.
#[allow(clippy::too_many_arguments)]
pub(super) fn make_room(
    tx: &Transaction,
    community: &CommunityId,
    part: Part,
    author: &str,
    size: u64,
    room: &DiscussionRoom,
    owner: Option<&str>,
    own: bool,
    older: Option<&str>,
    now: i64,
) -> Result<Option<Freed>> {
    let mut freed = Freed::default();
    if size <= room.free {
        return Ok(Some(freed));
    }
    #[cfg(feature = "sim")]
    let _why = {
        use super::discussion_gone::{Why, because};
        because(match (own, older.is_some(), part) {
            (true, _, _) => Why::Own,
            (false, true, _) => Why::Opened,
            (false, false, Part::Members) => Why::Members,
            (false, false, Part::Newcomers) => Why::Newcomers,
        })
    };
    let c = community.to_string();
    let mut need = size - room.free;
    let mut gave = 0u64;
    let d = held(tx, &c)?;
    let sure = tenth(room.half);
    // What waits counts with the newcomers' while it waits.
    let waiting = waiting_talk(tx, &c)?;
    // Older replies the owner opened have half of discussion's half
    // (6.0d). One more of them that doesn't fit inside it takes only the
    // place of another opened thread's, the one opened least lately
    // first: what she read last month never lets today's talk go, nor a
    // copy.
    let theirs = opened_room(room.half);
    if let Some(thread) = older.filter(|_| !own)
        && d.opened + size > theirs
    {
        let gave = give_opened(tx, &c, owner, Some(thread), need, now)?;
        if gave < need {
            return Ok(None);
        }
        freed.records.push((*community, gave));
        return Ok(Some(freed));
    }
    // What they hold past it goes before anything else gives way. Not
    // for a newcomer's reply past the newcomers' tenth, which lets
    // nothing go but a newcomer's.
    let level = !own && part != Part::Members && d.newcomers + waiting + size > sure;
    #[cfg(feature = "sim")]
    let _past =
        level.then(|| super::discussion_gone::because(super::discussion_gone::Why::NewcomersPast));
    if !level && d.opened > theirs {
        gave += give_opened(tx, &c, owner, None, need.min(d.opened - theirs), now)?;
    }
    let copies = |need: &mut u64, freed: &mut Freed| -> Result<()> {
        if *need > 0 {
            let gone = release_copies_in(tx, community, *need, room.media_room, true)?;
            #[cfg(feature = "sim")]
            super::discussion_gone::copies(
                tx,
                &community.to_string(),
                gone.count as u64,
                gone.bytes,
                now,
            )?;
            *need = need.saturating_sub(gone.bytes);
            if gone.count > 0 {
                freed.copies.push(gone);
            }
        }
        Ok(())
    };
    let tips = Tips {
        owner,
        now,
        only: Some(Part::Members),
        moves_horizon: true,
    };
    if own {
        // The owner's own comes before copies and before others' talk.
        let mut left = need.saturating_sub(gave);
        copies(&mut left, &mut freed)?;
        need = left + gave;
        let all = Tips { only: None, ..tips };
        gave += all.give(tx, &c, need.saturating_sub(gave))?;
    } else if !level {
        if part == Part::Members && d.newcomers > sure {
            let over = Tips {
                only: Some(Part::Newcomers),
                moves_horizon: false,
                ..tips
            };
            gave += over.give(tx, &c, need.saturating_sub(gave).min(d.newcomers - sure))?;
        }
        if d.all().saturating_sub(gave) + size <= room.half {
            let mut left = need.saturating_sub(gave);
            copies(&mut left, &mut freed)?;
            need = left + gave;
        }
        gave += tips.give(tx, &c, need.saturating_sub(gave))?;
    } else {
        gave += level_cut(tx, &c, author, size, need, owner, now)?;
    }
    if gave < need {
        return Ok(None);
    }
    if gave > 0 {
        freed.records.push((*community, gave));
    }
    Ok(Some(freed))
}

/// The bytes of `community`'s discussion that wait in the pending table:
/// replies whose declaration, parent or vouchers haven't come. Until one
/// is checked nothing shows whose it is, so it takes room as a newcomer's
/// reply would, whatever basis it names (`make_room`'s callers).
pub(super) fn waiting_talk(conn: &Connection, community: &str) -> Result<u64> {
    let bytes: i64 = conn
        .prepare_cached(
            "SELECT COALESCE(SUM(bytes), 0) FROM community_pending
             WHERE community = ?1 AND room IS NOT NULL",
        )?
        .query_row(params![community], |r| r.get(0))?;
    Ok(bytes.max(0) as u64)
}

/// Room for a newcomer's reply once the newcomers' tenth is full: the
/// oldest tip of whichever newcomer holds the most there goes, `author`
/// with this reply counted, until `need` bytes went. One identity that
/// floods loses its own replies first, and takes nobody's place. Returns
/// the bytes that went, which is less than `need` when whoever holds the
/// most has no reply that can go.
fn level_cut(
    tx: &Transaction,
    community: &str,
    author: &str,
    size: u64,
    need: u64,
    owner: Option<&str>,
    now: i64,
) -> Result<u64> {
    let mut gave = 0u64;
    while gave < need {
        let most: Option<String> = tx
            .prepare_cached(
                "SELECT author FROM (
                     SELECT author, SUM(bytes + text_bytes) AS held FROM community_replies
                     WHERE community = ?1 AND part = 'newcomers' GROUP BY author
                     UNION ALL SELECT ?2, ?3)
                 GROUP BY author ORDER BY SUM(held) DESC, author = ?2 DESC LIMIT 1",
            )?
            .query_row(params![community, author, size as i64], |r| r.get(0))
            .optional()?;
        let Some(most) = most else { break };
        if owner == Some(most.as_str()) {
            break;
        }
        let tip: Option<String> = tx
            .prepare_cached(
                "SELECT r.id FROM community_replies r
                 WHERE r.community = ?1 AND r.part = 'newcomers' AND r.author = ?2
                   AND NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id)
                 ORDER BY r.published_ms, r.id LIMIT 1",
            )?
            .query_row(params![community, most], |r| r.get(0))
            .optional()?;
        let Some(tip) = tip else { break };
        gave += let_go_for_room(tx, community, &tip, now)?.bytes;
    }
    Ok(gave)
}

/// Half of discussion's half: the room of the older replies the owner
/// opened (6.0d, provisional).
pub(crate) fn opened_room(half: u64) -> u64 {
    half / 2
}

/// Lets older replies the owner opened go until `need` bytes went or none
/// is left that may: the thread opened least lately first, and in it the
/// oldest tips first, never `owner`'s own, and none of `except`'s. The
/// horizon stays: they're dated before it. Returns the bytes.
fn give_opened(
    tx: &Transaction,
    community: &str,
    owner: Option<&str>,
    except: Option<&str>,
    need: u64,
    now: i64,
) -> Result<u64> {
    let owner = owner.unwrap_or_default();
    let mut gave = 0u64;
    for thread in community_reading::opened_least_lately(tx, community, except)? {
        while gave < need {
            let Some(tip) = community_reading::oldest_opened_tip(tx, community, &thread, owner)?
            else {
                break;
            };
            gave += let_go_for_room(tx, community, &tip, now)?.bytes;
        }
        if gave >= need {
            break;
        }
    }
    Ok(gave)
}

/// What letting one reply go freed, and what it leaves to look at.
struct Gone {
    bytes: u64,
    parent: Option<String>,
    published_ms: i64,
    thread: String,
}

/// `let_go`, for room: the reply's thread is noted as not kept whole
/// here (6.0h).
fn let_go_for_room(tx: &Transaction, community: &str, id: &str, now: i64) -> Result<Gone> {
    let gone = let_go(tx, community, id, now)?;
    community_reading::note_let_go(tx, community, &gone.thread, now)?;
    Ok(gone)
}

/// Lets the reply `id` go with its delete, leaving a tombstone if its
/// author had taken it back (6.0g).
fn let_go(tx: &Transaction, community: &str, id: &str, now: i64) -> Result<Gone> {
    type Row = (i64, Option<String>, i64, String, String, String);
    let (bytes, parent, published_ms, author, part, thread): Row = tx
        .prepare_cached(
            "SELECT bytes + text_bytes, parent, published_ms, author, part, thread
             FROM community_replies WHERE id = ?1",
        )?
        .query_row(params![id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?;
    let deletes: Vec<(String, i64, String)> = tx
        .prepare_cached(
            "SELECT id, bytes, actor FROM community_records
             WHERE kind = 'delete' AND target = ?1 AND community = ?2 AND scope IS 'discussion'",
        )?
        .query_map(params![id, community], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut bytes = bytes.max(0) as u64;
    for (delete, size, actor) in deletes {
        if actor == author {
            entomb(tx, community, id, &actor, part != "members", now)?;
        }
        remove_record(tx, community, &delete)?;
        bytes += size.max(0) as u64;
    }
    remove_record(tx, community, id)?;
    #[cfg(feature = "sim")]
    super::discussion_gone::reply(tx, community, id, &part, &author, bytes, now)?;
    Ok(Gone {
        bytes,
        parent,
        published_ms,
        thread,
    })
}

/// Lets the reply `id` go with every reply held under it, the lowest
/// first: a thread's closure puts it out, and no reply is held without
/// its parent (ADR 0049, 6.3 and 6.0c). Returns how many went.
pub(super) fn let_go_with_answers(
    tx: &Transaction,
    community: &str,
    id: &str,
    now: i64,
) -> Result<usize> {
    // Gone already, under one that went before it.
    let here: bool = tx
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM community_replies WHERE id = ?1)")?
        .query_row(params![id], |r| r.get(0))?;
    if !here {
        return Ok(0);
    }
    let mut gone = 0;
    let answers: Vec<String> = tx
        .prepare_cached("SELECT id FROM community_replies WHERE parent = ?1")?
        .query_map(params![id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for answer in answers {
        gone += let_go_with_answers(tx, community, &answer, now)?;
    }
    let_go(tx, community, id, now)?;
    Ok(gone + 1)
}

fn entomb(
    tx: &Transaction,
    community: &str,
    target: &str,
    actor: &str,
    newcomer: bool,
    now: i64,
) -> Result<()> {
    tx.prepare_cached(
        "INSERT OR IGNORE INTO community_reply_tombstones
         (community, target, actor, newcomer, made_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![community, target, actor, newcomer, now])?;
    Ok(())
}

/// Tips to let go: replies the node holds no reply to, the oldest first,
/// those in threads the owner opened or wrote in after the others (6.0c),
/// never the owner's own. `only`: of one part alone.
#[derive(Clone, Copy)]
struct Tips<'a> {
    owner: Option<&'a str>,
    now: i64,
    only: Option<Part>,
    /// Whether the horizon moves to the newest that went: when they go by
    /// age for room. Not when newcomers' replies past their tenth go,
    /// whatever their dates: a flood mustn't move it to today.
    moves_horizon: bool,
}

impl Tips<'_> {
    /// Lets tips go until `need` bytes went or none is left that may.
    /// Returns the bytes.
    fn give(&self, tx: &Transaction, community: &str, need: u64) -> Result<u64> {
        if need == 0 {
            return Ok(0);
        }
        let owner = self.owner.unwrap_or_default();
        let part = self.only.map(Part::as_str);
        let mut freed = 0u64;
        let mut newest = None::<i64>;
        for hers in [false, true] {
            let sql = format!(
                "SELECT r.id FROM community_replies r INDEXED BY community_replies_by_age
                 WHERE r.community = ?1 AND r.author <> ?2 AND (?3 IS NULL OR r.part = ?3)
                   AND NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id)
                   AND {} (EXISTS (SELECT 1 FROM community_replies mine
                                   WHERE mine.community = r.community AND mine.thread = r.thread
                                     AND mine.author = ?2)
                           OR EXISTS (SELECT 1 FROM community_threads_read o
                                      WHERE o.community = r.community AND o.thread = r.thread
                                        AND o.opened_ms IS NOT NULL))
                 ORDER BY r.published_ms, r.id LIMIT 64",
                if hers { "" } else { "NOT" }
            );
            'tips: loop {
                let batch: Vec<String> = tx
                    .prepare_cached(&sql)?
                    .query_map(params![community, owner, part], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                if batch.is_empty() {
                    break;
                }
                for tip in batch {
                    // The reply above the one that went is the oldest tip
                    // now, if nothing else answers it: it's no younger
                    // than the tip it was answered by.
                    let mut next = Some(tip);
                    while let Some(id) = next.take() {
                        if freed >= need {
                            break 'tips;
                        }
                        if !self.may_go(tx, &id, owner)? {
                            break;
                        }
                        let gone = let_go_for_room(tx, community, &id, self.now)?;
                        freed += gone.bytes;
                        newest = newest.max(Some(gone.published_ms));
                        next = gone.parent;
                    }
                }
            }
            if freed >= need {
                break;
            }
        }
        if let Some(newest) = newest.filter(|_| self.moves_horizon) {
            tx.prepare_cached(
                "UPDATE community_discussion
                 SET pushed_from_ms = COALESCE(pushed_from_ms, COALESCE(since_ms, 0)),
                     since_ms = MAX(COALESCE(since_ms, 0), ?2)
                 WHERE community = ?1",
            )?
            .execute(params![community, newest])?;
        }
        Ok(freed)
    }

    /// Whether the held reply `id` is a tip that may go now.
    fn may_go(&self, tx: &Transaction, id: &str, owner: &str) -> Result<bool> {
        let part = self.only.map(Part::as_str);
        Ok(tx
            .prepare_cached(
                "SELECT 1 FROM community_replies r
                 WHERE r.id = ?1 AND r.author <> ?2 AND (?3 IS NULL OR r.part = ?3)
                   AND NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id)",
            )?
            .query_row(params![id, owner, part], |_| Ok(()))
            .optional()?
            .is_some())
    }
}

/// A community's discussion, as a part the budget asks for room (6.0d:
/// "the budget asks, discussion answers"): the older replies the owner
/// opened past their half of `half` first, then the newcomers' replies
/// past their tenth of it, then the oldest tips, never the owner's.
pub(crate) struct Discussion<'a> {
    pub owner: Option<&'a str>,
    pub half: u64,
    pub now: i64,
}

impl GivesRoom for Discussion<'_> {
    /// Every reply but the owner's, and every delete: an upper bound, as
    /// a reply of hers keeps the ones above it.
    fn would_give(&self, tx: &Transaction, community: &str, _need: u64) -> Result<u64> {
        let d = held(tx, community)?;
        let hers: i64 = match self.owner {
            Some(owner) => tx.query_row(
                "SELECT COALESCE(SUM(bytes + text_bytes), 0) FROM community_replies
                 WHERE community = ?1 AND author = ?2",
                params![community, owner],
                |r| r.get(0),
            )?,
            None => 0,
        };
        Ok((d.members + d.newcomers + d.deletes).saturating_sub(hers.max(0) as u64))
    }

    fn give(&self, tx: &Transaction, community: &str, need: u64) -> Result<Given> {
        let d = held(tx, community)?;
        let sure = tenth(self.half);
        let tips = Tips {
            owner: self.owner,
            now: self.now,
            only: None,
            moves_horizon: true,
        };
        let mut removed = 0;
        // Older replies the owner opened, past their half of discussion's
        // half (6.0d), before anything else.
        let theirs = opened_room(self.half);
        if d.opened > theirs {
            removed += give_opened(
                tx,
                community,
                self.owner,
                None,
                need.min(d.opened - theirs),
                self.now,
            )?;
        }
        if d.newcomers > sure {
            let over = Tips {
                only: Some(Part::Newcomers),
                moves_horizon: false,
                ..tips
            };
            removed += over.give(
                tx,
                community,
                need.saturating_sub(removed).min(d.newcomers - sure),
            )?;
        }
        removed += tips.give(tx, community, need.saturating_sub(removed))?;
        Ok(Given {
            removed,
            handed_over: 0,
        })
    }
}

/// A member's reply just stored under `parent`: the newcomers' replies
/// above it, up to the top or to one already in the members' part, count
/// with the members' from now on (6.0d).
pub(super) fn bring_up(tx: &Transaction, parent: &ObjectId) -> Result<()> {
    let mut next = Some(parent.to_string());
    while let Some(id) = next.take() {
        next = tx
            .prepare_cached(
                "UPDATE community_replies SET part = 'members'
                 WHERE id = ?1 AND part <> 'members' RETURNING parent",
            )?
            .query_row(params![id], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten();
    }
    Ok(())
}

/// Whether a tombstone here says the reply `target` by `author` was taken
/// back.
pub(super) fn entombed(conn: &Connection, target: &str, author: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT 1 FROM community_reply_tombstones WHERE target = ?1 AND actor = ?2",
        )?
        .query_row(params![target, author], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Its author's delete of `target` is held with it again: the tombstone
/// isn't needed.
pub(super) fn disentomb(conn: &Connection, target: &str, author: &str) -> Result<()> {
    conn.prepare_cached("DELETE FROM community_reply_tombstones WHERE target = ?1 AND actor = ?2")?
        .execute(params![target, author])?;
    Ok(())
}

/// Removes `community`'s tombstones past their room, the oldest first,
/// and those of deleted posts after the replies' (6.3): a post is what a
/// thread is about, and its files, where a reply is a line.
/// Two limits, each kept by itself (6.0g):
///
/// - the newcomers' have a tenth of the tombstones' room and no more,
///   whether or not the rest of it is in use: identities are free, and
///   any of them can sign deletes of replies nobody holds;
/// - all of them together have a tenth of `half`.
fn bound_tombstones(tx: &Transaction, community: &str, half: u64) -> Result<usize> {
    let room = tenth(half) / TOMBSTONE_BYTES;
    let d = held(tx, community)?;
    let newcomers_over = d.tombstones_newcomers.saturating_sub(tenth(room));
    let mut gone = 0;
    if newcomers_over > 0 {
        gone += tx
            .prepare_cached(
                "DELETE FROM community_reply_tombstones WHERE (target, actor) IN (
                     SELECT target, actor FROM community_reply_tombstones
                     WHERE community = ?1 AND newcomer
                     ORDER BY post, made_ms, target LIMIT ?2)",
            )?
            .execute(params![community, newcomers_over as i64])?;
    }
    let left = d.tombstones + d.tombstones_newcomers - newcomers_over;
    let over = left.saturating_sub(room);
    if over > 0 {
        gone += tx
            .prepare_cached(
                "DELETE FROM community_reply_tombstones WHERE (target, actor) IN (
                     SELECT target, actor FROM community_reply_tombstones
                     WHERE community = ?1 ORDER BY post, made_ms, target LIMIT ?2)",
            )?
            .execute(params![community, over as i64])?;
    }
    #[cfg(feature = "sim")]
    super::discussion_gone::tombstones(tx, community, gone as u64, crate::db::now_ms())?;
    Ok(gone)
}

impl Db {
    /// What `community`'s discussion holds. A test build also adds the
    /// rows up and stops at any difference.
    pub(crate) fn discussion_bytes(&self, community: &CommunityId) -> Result<DiscussionBytes> {
        let conn = self.conn();
        let c = community.to_string();
        let kept = held(&conn, &c)?;
        #[cfg(debug_assertions)]
        assert_eq!(
            kept,
            summed(&conn, &c)?,
            "the totals kept for {community}'s discussion differ from their sum"
        );
        Ok(kept)
    }

    /// The date `community`'s discussion is listed after on this node,
    /// its horizon: none on a founder's node, which lists from the start
    /// while it has room (6.0c). Set when first asked for, 30 days before
    /// `now`.
    pub(crate) fn discussion_since(
        &self,
        community: &CommunityId,
        owner: &iroh::PublicKey,
        now: i64,
    ) -> Result<Option<i64>> {
        let conn = self.conn();
        let c = community.to_string();
        let row: Option<(bool, Option<i64>)> = conn
            .prepare_cached(
                "SELECT started, since_ms FROM community_discussion WHERE community = ?1",
            )?
            .query_row(params![c], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if let Some((true, since)) = row {
            return Ok(since);
        }
        let founder: bool = conn
            .prepare_cached("SELECT 1 FROM community_founding WHERE community = ?1 AND actor = ?2")?
            .query_row(params![c, owner.to_string()], |_| Ok(()))
            .optional()?
            .is_some();
        let since = (!founder).then_some(now - HORIZON_MS);
        conn.prepare_cached(
            "INSERT INTO community_discussion (community, started, since_ms) VALUES (?1, 1, ?2)
             ON CONFLICT (community) DO UPDATE SET started = 1, since_ms = excluded.since_ms",
        )?
        .execute(params![c, since])?;
        Ok(since)
    }

    /// The owner gave `community` room again after its discussion's
    /// horizon was pushed forward for lack of it: the horizon goes back to
    /// where it was pushed from, no further than 30 days before `now`, and
    /// this node's cursors for discussion start again, so it's listed
    /// from there (6.0c). True if it went back.
    pub(crate) fn discussion_room_given(&self, community: &CommunityId, now: i64) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let pushed: Option<i64> = tx
            .prepare_cached("SELECT pushed_from_ms FROM community_discussion WHERE community = ?1")?
            .query_row(params![c], |r| r.get(0))
            .optional()?
            .flatten();
        let Some(from) = pushed else {
            return Ok(false);
        };
        // 0: it listed from the start, as a founder's node does.
        let since = (from > 0).then(|| from.max(now - HORIZON_MS));
        tx.execute(
            "UPDATE community_discussion SET since_ms = ?2, pushed_from_ms = NULL
             WHERE community = ?1",
            params![c, since],
        )?;
        tx.execute(
            "DELETE FROM community_cursors WHERE community = ?1 AND scope = 'discussion'",
            params![c],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Whether the horizon of `community` stands forward of where it
    /// would be for lack of room.
    pub(crate) fn discussion_pushed(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT 1 FROM community_discussion
                 WHERE community = ?1 AND pushed_from_ms IS NOT NULL",
            )?
            .query_row(params![community.to_string()], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// A round's upkeep of `community`'s discussion: its tombstones kept
    /// inside their tenth of `half`. Returns how many went.
    pub(crate) fn discussion_round(&self, community: &CommunityId, half: u64) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let gone = bound_tombstones(&tx, &community.to_string(), half)?;
        tx.commit()?;
        Ok(gone)
    }

    /// Whether this node holds a reply by `author` in `community`, and so
    /// their declaration with it.
    pub(crate) fn discussion_heard(
        &self,
        community: &CommunityId,
        author: &iroh::PublicKey,
    ) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT 1 FROM community_replies WHERE community = ?1 AND author = ?2 LIMIT 1",
            )?
            .query_row(params![community.to_string(), author.to_string()], |_| {
                Ok(())
            })
            .optional()?
            .is_some())
    }

    /// Whether a listed reply by `author` dated `published_ms` would find
    /// its author's day full here, so the node passes it by without
    /// fetching it (6.0f). Counted from the replies held, never from what
    /// lists say. A hundred for an author who is a recognized member here
    /// now, or whose held replies of that day stood on a member's basis;
    /// ten for anyone else.
    pub(crate) fn discussion_day_full(
        &self,
        community: &CommunityId,
        author: &iroh::PublicKey,
        published_ms: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let day = published_ms.div_euclid(osp_proto::standing::DAY_MS);
        let (held, members): (i64, i64) = conn
            .prepare_cached(
                "SELECT COUNT(*), COALESCE(SUM(standing = 'member'), 0) FROM community_replies
                 WHERE community = ?1 AND author = ?2 AND day = ?3",
            )?
            .query_row(
                params![community.to_string(), author.to_string(), day],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
        if held < Standing::Newcomer.a_day() as i64 {
            return Ok(false);
        }
        if held >= Standing::Member.a_day() as i64 {
            return Ok(true);
        }
        let member = members > 0
            || matches!(
                community_standing::read(&conn, community, author)?.status,
                Status::Member { .. } | Status::Pending
            );
        Ok(!member)
    }

    /// Keeps a tombstone from a signed delete of a reply this node
    /// doesn't hold (6.0g: "or never wanted it"), which a peer listed and
    /// this node fetched for the purpose. The delete itself isn't kept:
    /// there's no record here to hold it with.
    ///
    /// The signature is checked, and nothing else can be: the node has no
    /// record to hold the signer against. So the tombstone is under the
    /// signer's identity and applies only to a record that identity
    /// wrote. Mallory's delete of Kim's reply makes a tombstone that
    /// never matches anything.
    ///
    /// False if the record it deletes is here, stored or in the pending
    /// table, where the checking path takes its delete; or the community
    /// isn't subscribed to. A record that waits for the one it deletes
    /// doesn't make it false: a newer reply under it, fetched from the
    /// page that listed the delete, waits for it, and the reply may then
    /// come from a peer that hasn't heard, with its text.
    pub(crate) fn entomb_unheld(
        &self,
        delete: &SignedObject,
        now: i64,
        verify: impl Fn(&SignedObject) -> Result<Payload>,
    ) -> Result<bool> {
        let Payload::Community(record) = verify(delete)? else {
            bail!("not a community record");
        };
        let (Some(target), Some(community)) = (record.deletes(), record.community) else {
            bail!("not a community delete");
        };
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, t) = (community.to_string(), target.to_string());
        let here: bool = tx
            .query_row(
                "SELECT 1 FROM community_records WHERE id = ?1
                 UNION ALL SELECT 1 FROM community_pending WHERE id = ?1 LIMIT 1",
                params![t],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        let subscribed: bool = tx
            .query_row(
                "SELECT 1 FROM community_records WHERE id = ?1",
                params![c],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if here || !subscribed {
            return Ok(false);
        }
        let member = matches!(
            community_standing::read(&tx, &community, &record.actor)?.status,
            Status::Member { .. }
        );
        entomb(&tx, &c, &t, &record.actor.to_string(), !member, now)?;
        tx.commit()?;
        Ok(true)
    }
}

#[cfg(test)]
pub(in crate::db) mod tests {
    use iroh::SecretKey;
    use osp_proto::{BlobHash, community::thread_id, standing::IssuerBasis};

    use super::*;
    use crate::community::Received;
    use crate::db::BlobHold;
    use crate::db::community::Came;
    use crate::db::community_budget::{Admission, Admitted};
    use crate::db::community_placements::tests::{
        HOUR, at, essential_bytes, held, place, post, served, take_placed, writer,
    };
    use crate::db::community_replies::tests::{
        Said, Talk, declare, from_peer, hear, hear_with, listening, say, take_back, talk,
    };
    use crate::db::community_walk::tests::{key, voucher};

    const WALK: usize = osp_proto::standing::WALK_BATCH;

    pub(in crate::db) fn founding() -> Option<IssuerBasis> {
        Some(IssuerBasis::Founding)
    }

    /// The bytes a reply takes: its record and its text.
    pub(in crate::db) fn size(said: &Said) -> u64 {
        (serde_json::to_string(&said.0).unwrap().len() + said.1.bytes()) as u64
    }

    pub(in crate::db) fn room(half: u64, free: u64) -> DiscussionRoom {
        DiscussionRoom {
            half,
            free,
            media_room: 0,
            woken: false,
        }
    }

    /// The reply comes through the budget's gate, which gave it `room`.
    pub(in crate::db) fn admit(db: &Db, said: &Said, room: DiscussionRoom, now: i64) -> Admitted {
        let admission = Admission {
            discussion: Some(room),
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
    }

    pub(in crate::db) fn taken(db: &Db, said: &Said, room: DiscussionRoom, now: i64) -> bool {
        matches!(admit(db, said, room, now).received, Received::Stored { .. })
    }

    fn part(db: &Db, said: &Said) -> String {
        db.conn()
            .query_row(
                "SELECT part FROM community_replies WHERE id = ?1",
                params![said.0.id().to_string()],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn give(db: &Db, t: &Talk, owner: Option<&SecretKey>, need: u64, now: i64) -> u64 {
        let owner = owner.map(|k| k.public().to_string());
        let talk = Discussion {
            owner: owner.as_deref(),
            half: u64::MAX,
            now,
        };
        db.ask_for_room(&talk, &t.w.c, need, false)
            .unwrap()
            .map_or(0, |g| g.removed)
    }

    pub(in crate::db) fn since(db: &Db, t: &Talk) -> Option<i64> {
        db.conn()
            .query_row(
                "SELECT since_ms FROM community_discussion WHERE community = ?1",
                params![t.w.c.to_string()],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// 6.0c: a thread shrinks from its tips, the oldest tip first, and a
    /// chain from its last reply up. Tips in a thread the owner wrote in
    /// go after the others, and her own replies never go, nor what's above
    /// them. The horizon moves to the newest reply that went. Nothing of
    /// it was ever essential (6.0a).
    #[test]
    fn a_thread_shrinks_from_its_tips_and_the_owners_replies_never_go() {
        let t = talk();
        let (c, kim, jo) = (t.w.c, &t.w.kim, &t.w.jo);
        let (kim_s, jo_s) = (declare(kim, &t, at(1)), declare(jo, &t, at(1)));
        // Under Bob's tomatoes: Kim, Jo under her, Kim under him; and
        // Jo's older remark beside them.
        let beside = say(jo, &t, None, &jo_s, founding(), "Nice", at(2));
        let a = say(kim, &t, None, &kim_s, founding(), "Lovely tomatoes", at(3));
        let b = say(jo, &t, Some(&a), &jo_s, founding(), "Aren't they", at(4));
        let d = say(kim, &t, Some(&b), &kim_s, founding(), "Quite", at(5));
        // Under Bob's beans: Kim alone, on day 6.
        let beans = post(&t.w.bob, "Beans", at(2));
        let beans_placed = place(&t.w.bob, c, &beans, writer(), None, at(2));
        let other = Talk {
            w: crate::db::community_placements::tests::world(),
            post: beans.clone(),
            placed: beans_placed.clone(),
            thread: thread_id(&c, &beans.id()),
        };
        let e = say(kim, &other, None, &kim_s, founding(), "And beans", at(6));
        let now = at(7);
        let fill = |db: &Db| {
            take_placed(db, &beans_placed, &beans, at(2) + HOUR).unwrap();
            hear_with(db, &beside, &jo_s, now).unwrap();
            hear_with(db, &a, &kim_s, now).unwrap();
            for said in [&b, &d, &e] {
                hear(db, said, now).unwrap();
            }
        };

        // Nobody's node in particular: by age, tips first.
        let (_d1, db) = listening(&t);
        let before = essential_bytes(&db, &c);
        fill(&db);
        assert_eq!(essential_bytes(&db, &c), before);
        assert_eq!(db.discussion_bytes(&c).unwrap().texts, {
            [&beside, &a, &b, &d, &e]
                .iter()
                .map(|s| s.1.bytes() as u64)
                .sum::<u64>()
        });
        assert_eq!(give(&db, &t, None, 1, now), size(&beside));
        assert_eq!(since(&db, &t), Some(at(2)));
        // The only tips now are Kim's of day 5 and day 6: the chain goes
        // from its last reply up, and then the newest.
        assert_eq!(give(&db, &t, None, size(&d) + 1, now), size(&d) + size(&b));
        assert!(held(&db, &a.0) && !held(&db, &b.0) && held(&db, &e.0));
        assert_eq!(
            give(&db, &t, None, u64::MAX, now),
            size(&a) + size(&e),
            "all of it can go"
        );
        assert_eq!(db.discussion_bytes(&c).unwrap().all(), {
            // The declarations stay for their 20 minutes.
            db.discussion_bytes(&c).unwrap().evidence
        });
        assert_eq!(essential_bytes(&db, &c), before);
        assert_eq!(since(&db, &t), Some(at(6)));
        assert!(db.discussion_pushed(&c).unwrap());

        // Jo's node: his own never go, nor Kim's reply above his. The
        // thread he didn't write in gives way first, though its tip is
        // the newest.
        let (_d2, his) = listening(&t);
        fill(&his);
        assert_eq!(give(&his, &t, Some(jo), 1, now), size(&e));
        assert_eq!(give(&his, &t, Some(jo), u64::MAX, now), size(&d));
        for kept in [&beside, &a, &b] {
            assert!(held(&his, &kept.0));
        }
        assert_eq!(give(&his, &t, Some(jo), u64::MAX, now), 0);
    }

    /// 6.0d: a reply that doesn't fit lets copies go while discussion
    /// holds less than half, and never a file the owner opened that's
    /// inside its share; past half it lets discussion's own oldest tip
    /// go. With room nobody is using, discussion holds more than half
    /// and nothing goes.
    #[test]
    fn discussion_takes_copies_room_to_half_and_never_an_opened_files_place() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim) = (t.w.c, &t.w.kim);
        let kim_s = declare(kim, &t, at(1));
        let now = at(9);
        let blob = |n: u8| BlobHash::from_bytes([n; 32]);
        for n in 1..=3u8 {
            db.put_blob(&blob(n), BlobHold::community(&c), 1000)
                .unwrap();
            db.note_community_fetched(&c, &blob(n), now + i64::from(n))
                .unwrap();
        }
        // Kim opened file 3: inside half of the 10 KB for media.
        db.note_community_opened(&c, &blob(3), now).unwrap();
        let words = |n: i64| {
            say(
                kim,
                &t,
                None,
                &kim_s,
                founding(),
                &format!("Row {n}"),
                at(2) + n,
            )
        };
        let said: Vec<Said> = (1..=6).map(words).collect();
        let one = size(&said[0]);
        hear_with(&db, &said[0], &kim_s, now).unwrap();
        // Half holds three replies and Kim's declaration, and not a
        // fourth; nothing is free.
        let full = DiscussionRoom {
            half: 4 * one,
            free: 0,
            media_room: 10_000,
            woken: false,
        };

        // Two more, under half: a copy goes for each, the least lately
        // used first.
        for (n, s) in said[1..3].iter().enumerate() {
            let admitted = admit(&db, s, full, now);
            assert!(matches!(admitted.received, Received::Stored { .. }));
            assert_eq!(admitted.copies.len(), 1);
            assert_eq!(admitted.copies[0].released[0].0, blob(n as u8 + 1));
            assert!(admitted.freed.is_empty());
        }
        assert_eq!(db.community_held_bytes(&c).unwrap(), 1000);

        // A fourth would pass half: the oldest reply goes for it, and the
        // opened file keeps its place.
        let admitted = admit(&db, &said[3], full, now);
        assert!(matches!(admitted.received, Received::Stored { .. }));
        assert!(admitted.copies.is_empty());
        assert_eq!(admitted.freed, vec![(c, one)]);
        assert!(!held(&db, &said[0].0) && held(&db, &said[3].0));
        assert_eq!(db.community_held_bytes(&c).unwrap(), 1000);

        // Under half again, with only the opened file left: it isn't
        // taken, and the oldest reply goes instead.
        let roomy = DiscussionRoom {
            half: 100 * one,
            ..full
        };
        let admitted = admit(&db, &said[4], roomy, now);
        assert!(matches!(admitted.received, Received::Stored { .. }));
        assert!(admitted.copies.is_empty());
        assert!(!held(&db, &said[1].0));
        assert_eq!(db.community_held_bytes(&c).unwrap(), 1000);

        // Room nobody is using: taken past half, and nothing goes.
        let free = DiscussionRoom {
            free: 10 * one,
            ..full
        };
        let admitted = admit(&db, &said[5], free, now);
        assert!(matches!(admitted.received, Received::Stored { .. }));
        assert!(admitted.copies.is_empty() && admitted.freed.is_empty());
        assert!(db.discussion_bytes(&c).unwrap().all() > full.half);
    }

    /// 6.0d: the newcomers' part. Jimmy and Mallory are newcomers, sure
    /// of a tenth of discussion's half between them and of no more.
    ///
    /// - Past the tenth, Mallory's next reply takes the place of her own
    ///   oldest, as she holds the most there: Jimmy loses nothing.
    /// - A member's reply never gives way to a newcomer's: inside their
    ///   tenth the newcomers' replies stay and the members' oldest tip
    ///   goes; held past their tenth, in room that was free, they're the
    ///   first to go.
    /// - Kim, a member, answers Jimmy: his replies above her answer count
    ///   with the members' from then on.
    /// - Jimmy becomes a member: his earlier replies stay where they are.
    #[test]
    fn newcomers_are_sure_of_a_tenth_and_one_who_floods_loses_its_own_first() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, jimmy, mallory) = (t.w.c, &t.w.kim, &t.w.jimmy, &t.w.mallory);
        let [kim_s, jimmy_s, mallory_s] = [kim, jimmy, mallory].map(|k| declare(k, &t, at(1)));
        let now = at(9);
        let emoji = |by: &SecretKey, d: &SignedObject, n: usize, under: Option<&Said>| {
            say(by, &t, under, d, None, &"🌱".repeat(n), at(3) + n as i64)
        };
        let word = |n: i64| {
            say(
                kim,
                &t,
                None,
                &kim_s,
                founding(),
                &format!("Row {n}"),
                at(2) + n,
            )
        };
        let (j1, j2) = (
            emoji(jimmy, &jimmy_s, 1, None),
            emoji(jimmy, &jimmy_s, 2, None),
        );
        let (x1, x2, x3) = (
            emoji(mallory, &mallory_s, 1, None),
            emoji(mallory, &mallory_s, 2, None),
            emoji(mallory, &mallory_s, 3, None),
        );
        let (m1, m2, m3, m4) = (word(1), word(2), word(3), word(4));
        // The tenth holds four emoji replies, and nothing is free.
        let sure = size(&j1) + size(&j2) + size(&x1) + size(&x2) + 8;
        let empty = room(10 * sure, u64::MAX);
        let full = room(10 * sure, 16);

        hear_with(&db, &m1, &kim_s, now).unwrap();
        hear(&db, &m2, now).unwrap();
        hear_with(&db, &j1, &jimmy_s, now).unwrap();
        hear(&db, &j2, now).unwrap();
        hear_with(&db, &x1, &mallory_s, now).unwrap();
        hear(&db, &x2, now).unwrap();
        assert_eq!(part(&db, &j1), "newcomers");
        assert_eq!(part(&db, &m1), "members");

        // Mallory's third: her own oldest goes.
        assert!(taken(&db, &x3, full, now));
        assert!(!held(&db, &x1.0) && held(&db, &x2.0) && held(&db, &x3.0));
        assert!(held(&db, &j1.0) && held(&db, &j2.0));
        assert!(held(&db, &m1.0) && held(&db, &m2.0));
        assert!(!db.discussion_pushed(&c).unwrap());

        // Kim's third, with the newcomers inside their tenth: her own
        // oldest goes, and no newcomer's.
        assert!(taken(&db, &m3, full, now));
        assert!(!held(&db, &m1.0) && held(&db, &m2.0));
        for kept in [&j1, &j2, &x2, &x3] {
            assert!(held(&db, &kept.0));
        }

        // Mallory takes room that's free, past the tenth: held, and the
        // first to go when Kim's fourth wants room.
        let (x4, x5) = (
            emoji(mallory, &mallory_s, 4, None),
            emoji(mallory, &mallory_s, 5, None),
        );
        assert!(taken(&db, &x4, empty, now) && taken(&db, &x5, empty, now));
        assert!(taken(&db, &m4, full, now));
        assert!(
            held(&db, &m2.0) && held(&db, &m3.0),
            "no member's reply went"
        );
        let d = db.discussion_bytes(&c).unwrap();
        assert!(d.newcomers <= sure + size(&x5), "{d:?}");
        assert!(!held(&db, &j1.0), "the oldest newcomer's tip went first");

        // Kim answers Mallory's last: it counts with the members' now.
        // Jimmy's reply under Kim's answer is a newcomer's again.
        assert_eq!(part(&db, &x5), "newcomers");
        let answer = say(kim, &t, Some(&x5), &kim_s, founding(), "Welcome", at(3) + 5);
        hear(&db, &answer, now).unwrap();
        assert_eq!(part(&db, &x5), "members");
        let j3 = emoji(jimmy, &jimmy_s, 6, Some(&answer));
        assert!(taken(&db, &j3, empty, now));
        assert_eq!(part(&db, &j3), "newcomers");

        // Jimmy becomes a member: what he wrote before stays where it is.
        for (issuer, day) in [(&t.w.alice, 2), (&t.w.bob, 2)] {
            let v = voucher(issuer, c, jimmy, &[], day);
            crate::db::community_placements::tests::take(&db, &v, now).unwrap();
        }
        db.walk_vouchers(&c, WALK, now).unwrap();
        assert_eq!(part(&db, &j3), "newcomers");
        db.discussion_bytes(&c).unwrap();
    }

    /// For the simulator (`sim`, `discussion_gone`): a reply that goes for
    /// room is noted with whose room it went for, and what a dropped
    /// transaction let go is noted nowhere, since it didn't go.
    #[cfg(feature = "sim")]
    #[test]
    fn what_goes_for_room_is_noted_with_why_and_what_stays_isnt() {
        use crate::db::discussion_gone::Why;

        let t = talk();
        let (_dir, db) = listening(&t);
        let (kim, mallory) = (&t.w.kim, &t.w.mallory);
        let [kim_s, mallory_s] = [kim, mallory].map(|k| declare(k, &t, at(1)));
        let now = at(9);
        let emoji = |n: usize| {
            say(
                mallory,
                &t,
                None,
                &mallory_s,
                None,
                &"🌱".repeat(n),
                at(3) + n as i64,
            )
        };
        let word = |n: i64, text: &str| say(kim, &t, None, &kim_s, founding(), text, at(2) + n);
        let (x1, x2, x3) = (emoji(1), emoji(2), emoji(3));
        let (m1, m2, m3) = (word(1, "Row 1"), word(2, "Row 2"), word(3, "Row 3"));
        // The tenth holds two emoji replies, and nothing is free.
        let sure = size(&x1) + size(&x2) + 8;
        let full = room(10 * sure, 16);
        hear_with(&db, &m1, &kim_s, now).unwrap();
        hear(&db, &m2, now).unwrap();
        hear_with(&db, &x1, &mallory_s, now).unwrap();
        hear(&db, &x2, now).unwrap();

        // Nothing is noted before the node is told to.
        assert!(db.take_gone().unwrap().is_empty());
        db.record_gone().unwrap();

        // Mallory's third, past the newcomers' tenth, lets her own oldest
        // go; Kim's third, Kim's.
        assert!(taken(&db, &x3, full, now));
        assert!(taken(&db, &m3, full, now));
        let gone = db.take_gone().unwrap();
        let noted: Vec<_> = gone
            .iter()
            .map(|g| {
                (
                    g.kind.as_str(),
                    g.id.clone().unwrap(),
                    g.part.clone().unwrap(),
                    g.why,
                )
            })
            .collect();
        assert_eq!(
            noted,
            [
                (
                    "reply",
                    x1.0.id().to_string(),
                    "newcomers".to_string(),
                    Why::NewcomersPast
                ),
                (
                    "reply",
                    m1.0.id().to_string(),
                    "members".to_string(),
                    Why::Members
                ),
            ]
        );
        assert_eq!(
            gone[0].author.as_deref(),
            Some(mallory.public().to_string().as_str())
        );
        assert_eq!((gone[0].bytes, gone[0].at_ms), (size(&x1), now));
        // Taken once.
        assert!(db.take_gone().unwrap().is_empty());

        // A reply larger than everything that may go: tips went for it
        // inside the transaction, it didn't fit, and the transaction was
        // dropped. They're all held, and none is noted.
        let long = word(4, &"a long row ".repeat(300));
        assert!(!taken(&db, &long, room(10 * sure, 0), now));
        for kept in [&m2, &m3, &x2, &x3] {
            assert!(held(&db, &kept.0));
        }
        assert!(db.take_gone().unwrap().is_empty());

        // Inside their tenth a newcomer's reply takes room as a member's
        // does (6.0d): Mallory's second, which the tenth still holds, lets
        // Kim's oldest go, and the note says whose room it went for.
        let (_dir, db) = listening(&t);
        hear_with(&db, &m1, &kim_s, now).unwrap();
        hear(&db, &m2, now).unwrap();
        hear_with(&db, &x1, &mallory_s, now).unwrap();
        db.record_gone().unwrap();
        assert!(taken(&db, &x2, full, now));
        let gone = db.take_gone().unwrap();
        let noted: Vec<_> = gone
            .iter()
            .map(|g| (g.id.clone().unwrap(), g.part.clone().unwrap(), g.why))
            .collect();
        assert_eq!(
            noted,
            [(m1.0.id().to_string(), "members".to_string(), Why::Newcomers)]
        );
    }

    /// 6.0c: the horizon. A node lists discussion from 30 days before it
    /// first does; a founder's node from the start. Tips that go for room
    /// move it forward to the newest that went, and when the owner gives
    /// the community room it goes back to where it was pushed from, no
    /// further than 30 days, and the node's cursors for discussion start
    /// again, those and no others.
    #[test]
    fn the_horizon_moves_forward_under_pressure_and_back_when_room_is_given() {
        let t = talk();
        let (c, kim, jo) = (t.w.c, &t.w.kim, &t.w.jo);
        let kim_s = declare(kim, &t, at(1));
        let said = say(kim, &t, None, &kim_s, founding(), "Lovely tomatoes", at(3));
        let now = at(9);
        let cursors = |db: &Db| -> Vec<String> {
            let conn = db.conn();
            let mut stmt = conn
                .prepare("SELECT scope FROM community_cursors ORDER BY scope")
                .unwrap();
            let scopes = stmt.query_map([], |r| r.get(0)).unwrap();
            scopes.collect::<rusqlite::Result<_>>().unwrap()
        };

        for (owner, starts) in [(jo, Some(now - HORIZON_MS)), (&t.w.alice, None)] {
            let (_dir, db) = listening(&t);
            let owner = owner.public();
            assert_eq!(db.discussion_since(&c, &owner, now).unwrap(), starts);
            // Asked again a day later, it's where it was.
            assert_eq!(
                db.discussion_since(&c, &owner, now + 86_400_000).unwrap(),
                starts
            );
            hear_with(&db, &said, &kim_s, now).unwrap();
            for scope in ["content", "discussion"] {
                db.conn()
                    .execute(
                        "INSERT INTO community_cursors (peer, community, scope, after_seq, epoch)
                         VALUES ('p', ?1, ?2, 7, 'e')",
                        params![c.to_string(), scope],
                    )
                    .unwrap();
            }
            assert!(!db.discussion_room_given(&c, now).unwrap());

            assert!(give(&db, &t, None, 1, now) > 0);
            assert_eq!(db.discussion_since(&c, &owner, now).unwrap(), Some(at(3)));
            assert_eq!(cursors(&db), ["content", "discussion"]);

            assert!(db.discussion_room_given(&c, now).unwrap());
            assert_eq!(db.discussion_since(&c, &owner, now).unwrap(), starts);
            assert_eq!(cursors(&db), ["content"]);
            assert!(!db.discussion_pushed(&c).unwrap());
        }
    }

    /// The tombstones a node keeps, the oldest first: the reply each is
    /// of, and whether it's a newcomer's.
    fn tombstones(db: &Db) -> Vec<(String, bool)> {
        let conn = db.conn();
        let mut stmt = conn
            .prepare(
                "SELECT target, newcomer FROM community_reply_tombstones
                 ORDER BY made_ms, target",
            )
            .unwrap();
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.collect::<rusqlite::Result<_>>().unwrap()
    }

    /// 6.0g, change 10: tombstones, and the rule they keep: only a delete
    /// this node checked keeps a reply's text out, and only its author's.
    ///
    /// Kim took back a reply this node never held. It keeps a tombstone
    /// from her signed delete. When the reply comes later from a peer
    /// that hasn't heard, with its text, the record is stored and the
    /// text never is, 60 days on as on the first day. It isn't shown or
    /// served until her delete is here with it, and then the tombstone
    /// has done its work and goes.
    ///
    /// Mallory's delete of Jo's reply makes a tombstone under her name,
    /// which applies to nothing: Jo's reply comes with its text. A delete
    /// whose signature doesn't hold makes nothing.
    ///
    /// A reply its author took back leaves a tombstone when the node lets
    /// it go for room. The newcomers' are kept inside a tenth of the
    /// tombstones' room, whether or not the rest of it is free. Past the
    /// whole room, a tenth of discussion's half, the oldest go first.
    #[test]
    fn a_tombstone_keeps_text_out_only_under_the_identity_that_signed_the_delete() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, jo, jimmy) = (t.w.c, &t.w.kim, &t.w.jo, &t.w.jimmy);
        let [kim_s, jo_s, jimmy_s] = [kim, jo, jimmy].map(|k| declare(k, &t, at(1)));
        let hers = say(kim, &t, None, &kim_s, founding(), "Lovely tomatoes", at(2));
        let his = say(jo, &t, None, &jo_s, founding(), "Aren't they", at(2));
        let gone = take_back(kim, &t, &hers, at(3));
        let forged = take_back(&t.w.mallory, &t, &his, at(3));
        let verify = |o: &SignedObject| o.verify();

        let unsigned =
            |_: &SignedObject| -> Result<Payload> { bail!("the signature doesn't hold") };
        assert!(db.entomb_unheld(&gone, at(3), unsigned).is_err());
        assert!(tombstones(&db).is_empty());
        assert!(db.entomb_unheld(&gone, at(3), verify).unwrap());
        assert!(db.entomb_unheld(&forged, at(3), verify).unwrap());
        assert_eq!(tombstones(&db).len(), 2);
        assert!(!held(&db, &gone));

        let later = at(3) + 61 * 86_400_000;
        assert!(matches!(
            hear_with(&db, &hers, &kim_s, later).unwrap(),
            Received::Stored { .. }
        ));
        assert!(matches!(
            hear_with(&db, &his, &jo_s, later).unwrap(),
            Received::Stored { .. }
        ));
        let text = |said: &Said| {
            db.community_text_beside(&said.0.id())
                .unwrap()
                .map(|t| t.text)
        };
        assert_eq!(text(&hers), None);
        assert_eq!(text(&his).as_deref(), Some("Aren't they"));
        assert!(!served(&db, &c, &hers.0) && served(&db, &c, &his.0));
        assert!(!db.community_live(&c).unwrap().contains(&hers.0.id()));

        // Her delete comes: held with the record, which is served as a
        // deleted reply, and the tombstone goes.
        from_peer(&db, &gone, later).unwrap();
        assert!(held(&db, &gone) && served(&db, &c, &hers.0));
        assert_eq!(tombstones(&db), vec![(his.0.id().to_string(), true)]);

        // Let go for room, it leaves one again, in the members' part.
        assert!(give(&db, &t, None, u64::MAX, later) > 0);
        assert!(!held(&db, &hers.0) && !held(&db, &gone));
        assert_eq!(
            tombstones(&db),
            vec![
                (his.0.id().to_string(), true),
                (hers.0.id().to_string(), false)
            ]
        );
        hear_with(&db, &hers, &kim_s, later).unwrap();
        assert_eq!(text(&hers), None);

        // Jimmy's two, taken back and never held: newcomers' tombstones.
        for n in 1..=2 {
            let said = say(jimmy, &t, None, &jimmy_s, None, &"🌱".repeat(n), at(2));
            let unsaid = take_back(jimmy, &t, &said, at(3));
            assert!(db.entomb_unheld(&unsaid, later + n as i64, verify).unwrap());
        }
        assert_eq!(tombstones(&db).len(), 4);
        // Room for 30, so for three of newcomers': nothing goes. For 20,
        // so for two of theirs: the oldest of the newcomers' goes, with
        // 16 places free. For 2, so for none of theirs: Jimmy's go and
        // Kim's stays. For none: hers too.
        let half = |n: u64| n * TOMBSTONE_BYTES * 10;
        assert_eq!(db.discussion_round(&c, half(30)).unwrap(), 0);
        assert_eq!(db.discussion_round(&c, half(20)).unwrap(), 1);
        let left = tombstones(&db);
        assert_eq!(left.len(), 3);
        assert!(!left.contains(&(his.0.id().to_string(), true)));
        assert_eq!(db.discussion_round(&c, half(2)).unwrap(), 2);
        assert_eq!(tombstones(&db), vec![(hers.0.id().to_string(), false)]);
        assert_eq!(db.discussion_round(&c, 0).unwrap(), 1);
        db.discussion_bytes(&c).unwrap();
    }

    /// The tombstones' two limits, each kept by itself (6.0g, made exact
    /// on review). Jimmy, a newcomer, and Kim, a member, each took back
    /// three replies this node never held. The newcomers' are kept to a
    /// tenth of the tombstones' room though the rest of it is free, and
    /// the members' don't give way to them. Past the whole room the
    /// oldest go first.
    #[test]
    fn newcomers_tombstones_keep_to_their_tenth_with_room_free() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, jimmy) = (t.w.c, &t.w.kim, &t.w.jimmy);
        let [kim_s, jimmy_s] = [kim, jimmy].map(|k| declare(k, &t, at(1)));
        let verify = |o: &SignedObject| o.verify();
        // A tombstone for a reply never held is a member's if its signer
        // is a recognized member here now: as a round last found it.
        db.refresh_standing(&c, at(3)).unwrap();
        // In the order made: Jimmy's, Kim's, Jimmy's, Kim's, and again.
        let mut made = Vec::new();
        for n in 1..=3 {
            for (by, declared, basis, newcomer) in [
                (jimmy, &jimmy_s, None, true),
                (kim, &kim_s, founding(), false),
            ] {
                let said = say(by, &t, None, declared, basis, &"🌱".repeat(n), at(2));
                let unsaid = take_back(by, &t, &said, at(3));
                let now = at(3) + made.len() as i64;
                assert!(db.entomb_unheld(&unsaid, now, verify).unwrap());
                made.push((said.0.id().to_string(), newcomer));
            }
        }
        assert_eq!(tombstones(&db), made);

        // Room for 30, so for three of newcomers': nothing goes.
        let half = |n: u64| n * TOMBSTONE_BYTES * 10;
        assert_eq!(db.discussion_round(&c, half(30)).unwrap(), 0);
        // Room for 20, so for two of newcomers': Jimmy's oldest goes,
        // with 14 places free.
        assert_eq!(db.discussion_round(&c, half(20)).unwrap(), 1);
        made.remove(0);
        assert_eq!(tombstones(&db), made);
        // Room for 4, so for none of newcomers': Jimmy's other two go,
        // and Kim's three fit.
        assert_eq!(db.discussion_round(&c, half(4)).unwrap(), 2);
        made.retain(|(_, newcomer)| !newcomer);
        assert_eq!(tombstones(&db), made);
        // Room for 2: the oldest of hers goes.
        assert_eq!(db.discussion_round(&c, half(2)).unwrap(), 1);
        assert_eq!(tombstones(&db), made[1..]);
        db.discussion_bytes(&c).unwrap();
    }

    /// A delete listed beside a reply under what it deletes (6.2,
    /// corrected on review). Jo's answer to Kim's reply is here first and
    /// waits for it. Kim's signed delete still makes a tombstone: a
    /// record that waits for her reply isn't her reply. When the reply
    /// comes with its text, from a peer that hasn't heard, the record is
    /// kept and the text never, and Jo's answer has its place.
    #[test]
    fn a_tombstone_is_kept_while_a_reply_waits_for_what_it_deletes() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (kim, jo) = (&t.w.kim, &t.w.jo);
        let [kim_s, jo_s] = [kim, jo].map(|k| declare(k, &t, at(1)));
        let hers = say(kim, &t, None, &kim_s, founding(), "Lovely tomatoes", at(2));
        let answer = say(jo, &t, Some(&hers), &jo_s, founding(), "Aren't they", at(2));
        let gone = take_back(kim, &t, &hers, at(3));
        let verify = |o: &SignedObject| o.verify();
        let text = |said: &Said| {
            db.community_text_beside(&said.0.id())
                .unwrap()
                .map(|t| t.text)
        };

        assert!(matches!(
            hear_with(&db, &answer, &jo_s, at(3)).unwrap(),
            Received::Waiting { .. }
        ));
        assert!(db.entomb_unheld(&gone, at(3), verify).unwrap());
        assert!(matches!(
            hear_with(&db, &hers, &kim_s, at(3) + 1).unwrap(),
            Received::Stored { .. }
        ));
        assert_eq!(text(&hers), None);
        assert!(held(&db, &answer.0));
        assert_eq!(text(&answer).as_deref(), Some("Aren't they"));
        // With the reply here its delete goes through the checking path,
        // not this one.
        assert!(!db.entomb_unheld(&gone, at(3) + 2, verify).unwrap());
        db.discussion_bytes(&t.w.c).unwrap();
    }
}
