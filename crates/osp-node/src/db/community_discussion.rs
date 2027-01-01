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
//! that answer count with the members' while it's held: the answer can't
//! be kept without them. When it goes, or its author takes it back, they
//! are newcomers' again.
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
//!   if that's who floods, and lets nothing else go. Of its own author's
//!   it takes the place of an older reply and never of a newer one. And
//!   it takes nobody's place if it went for room itself, or a newer one of
//!   its author's did, and there was no room for it since
//!   (`community_horizon`).
//!
//! **What waits is a newcomer's.** A reply left waiting for its author's
//! declaration, the reply above it or a voucher takes room as a
//! newcomer's reply would, whatever basis it names, and so does a
//! declaration that comes for it: nothing has shown yet whose they are.
//! Once the reply is checked it's stored in that room, in the part its
//! basis put it in. While it waits its bytes count against the
//! newcomers' tenth (`waiting`), and past the tenth it's the first thing
//! to go when anything else wants the room: before a newcomer's reply
//! that was checked, the last to come first. A reply whose declaration
//! finds no room goes with it at once.
//!
//! **Who gives, among newcomers** (`community_level`): whatever their
//! room past the tenth is wanted for, a newcomer's reply, a member's or
//! any other record, whoever holds the most of those with a reply that
//! may go gives first.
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
//! reply isn't asked for again, and it goes back when room is given:
//! when what went for age, and what was refused or passed by for room
//! since, would fit again (`pushed_bytes`). A free tenth alone isn't
//! that: on a small room one reply's leaving frees a tenth, and the node
//! fetched what it had let go and let it go again, every round.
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
    community_horizon::{self, Comes},
    community_level::{self, Arriving, Level, SMALLEST_REPLY, may_be_a_members},
    community_reading, community_replies, community_standing,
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

/// The migration for the corrections of 2026-12-28 (ADR 0049, "Room,
/// clarified").
///
/// `community_discussion.waiting`: the bytes of the community's records
/// of discussion that wait in the pending table, kept as those rows
/// change. `own` and `community_replies.own`: the replies the node's
/// owner wrote, which never go, and their bytes. `kept` and
/// `community_replies.kept`: the replies above one of hers, which stay
/// as long as hers does, since a reply is held with the one it's under;
/// and their bytes, hers left out. No record counts on the room of
/// either. `pushed_bytes`: what went for age since the horizon was
/// pushed, in bytes: with what was refused or passed by for room, what
/// has to be free before the horizon goes back.
/// `community_cursors.tried_seq`: how far a peer's list was tried, when
/// its cursor waits behind a record that waits
/// (`Db::set_discussion_cursor`); `short_bytes`: the members' talk that
/// list offered and this node refused or passed by for room, in bytes.
/// Every peer's list offers the same replies, so the most any one of
/// them counted is what was passed by, and their sum isn't
/// (`Db::discussion_pushed`). `community_pending.actor`: who signed a
/// record that waits, for the level cut among newcomers, which counts
/// what waits with what's held. One that waited when the column came has
/// none, and isn't counted for the 20 minutes it has left.
pub(super) const DISCUSSION_ROOM_STEP: &str = "
    ALTER TABLE community_discussion ADD COLUMN waiting INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_discussion ADD COLUMN own INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_discussion ADD COLUMN pushed_bytes INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_replies ADD COLUMN own INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_discussion ADD COLUMN kept INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_replies ADD COLUMN kept INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_cursors ADD COLUMN tried_seq INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_cursors ADD COLUMN short_bytes INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_pending ADD COLUMN actor TEXT;

    INSERT OR IGNORE INTO community_discussion (community)
        SELECT DISTINCT community FROM community_pending WHERE room IS NOT NULL;
    UPDATE community_discussion SET waiting = (
        SELECT COALESCE(SUM(p.bytes), 0) FROM community_pending p
        WHERE p.community = community_discussion.community AND p.room IS NOT NULL);

    CREATE TRIGGER community_discussion_waiting_in AFTER INSERT ON community_pending
        WHEN NEW.room IS NOT NULL
    BEGIN
        INSERT OR IGNORE INTO community_discussion (community) VALUES (NEW.community);
        UPDATE community_discussion SET waiting = waiting + NEW.bytes
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_discussion_waiting_out AFTER DELETE ON community_pending
        WHEN OLD.room IS NOT NULL
    BEGIN
        UPDATE community_discussion SET waiting = waiting - OLD.bytes
         WHERE community = OLD.community;
    END;
    CREATE TRIGGER community_discussion_waiting_changed
        AFTER UPDATE OF bytes, room, community ON community_pending
        WHEN OLD.room IS NOT NULL OR NEW.room IS NOT NULL
    BEGIN
        INSERT OR IGNORE INTO community_discussion (community) VALUES (NEW.community);
        UPDATE community_discussion
           SET waiting = waiting - CASE WHEN OLD.room IS NOT NULL THEN OLD.bytes ELSE 0 END
         WHERE community = OLD.community;
        UPDATE community_discussion
           SET waiting = waiting + CASE WHEN NEW.room IS NOT NULL THEN NEW.bytes ELSE 0 END
         WHERE community = NEW.community;
    END;

    CREATE TRIGGER community_discussion_own_in AFTER INSERT ON community_replies
        WHEN NEW.own
    BEGIN
        UPDATE community_discussion SET own = own + NEW.bytes + NEW.text_bytes
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_discussion_own_out AFTER DELETE ON community_replies
        WHEN OLD.own
    BEGIN
        UPDATE community_discussion SET own = own - OLD.bytes - OLD.text_bytes
         WHERE community = OLD.community;
    END;
    CREATE TRIGGER community_discussion_own_changed
        AFTER UPDATE OF own, text_bytes ON community_replies
        WHEN OLD.own OR NEW.own
    BEGIN
        UPDATE community_discussion
           SET own = own
                   - CASE WHEN OLD.own THEN OLD.bytes + OLD.text_bytes ELSE 0 END
                   + CASE WHEN NEW.own THEN NEW.bytes + NEW.text_bytes ELSE 0 END
         WHERE community = NEW.community;
    END;

    CREATE TRIGGER community_discussion_kept_out AFTER DELETE ON community_replies
        WHEN OLD.kept AND NOT OLD.own
    BEGIN
        UPDATE community_discussion SET kept = kept - OLD.bytes - OLD.text_bytes
         WHERE community = OLD.community;
    END;
    CREATE TRIGGER community_discussion_kept_changed
        AFTER UPDATE OF own, kept, text_bytes ON community_replies
        WHEN (OLD.kept AND NOT OLD.own) OR (NEW.kept AND NOT NEW.own)
    BEGIN
        UPDATE community_discussion
           SET kept = kept
                   - CASE WHEN OLD.kept AND NOT OLD.own
                          THEN OLD.bytes + OLD.text_bytes ELSE 0 END
                   + CASE WHEN NEW.kept AND NOT NEW.own
                          THEN NEW.bytes + NEW.text_bytes ELSE 0 END
         WHERE community = NEW.community;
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
    /// Records of discussion that wait in the pending table: counted
    /// against the newcomers' tenth while they wait.
    pub waiting: u64,
    /// Of the replies, the owner's own, which never go: counted in
    /// `members` or `newcomers` too.
    pub own: u64,
    /// Of the replies, those above one of the owner's, hers left out:
    /// they stay as long as hers does. Counted in `members` or
    /// `newcomers` too.
    pub kept: u64,
    /// The entries for members' replies let go for room that aren't
    /// back, by count (6.0h, amended 2026-12-29).
    pub gone_members: u64,
    /// The same for newcomers' replies.
    pub gone_newcomers: u64,
    /// The peers the community's threads remember being read from, in
    /// bytes.
    pub peers_read: u64,
}

impl DiscussionBytes {
    /// Everything discussion holds, what waits included.
    pub(crate) fn all(&self) -> u64 {
        self.members
            + self.newcomers
            + self.deletes
            + self.evidence
            + self.tombstone_bytes()
            + self.known_bytes()
            + self.waiting
    }

    /// What counts against the newcomers' tenth: their replies, and what
    /// waits.
    pub(crate) fn newcomers_hold(&self) -> u64 {
        self.newcomers + self.waiting
    }

    /// The replies that could go for room: every one but the owner's and
    /// the ones above hers, which a reply of hers keeps.
    pub(crate) fn could_go(&self) -> u64 {
        (self.members + self.newcomers).saturating_sub(self.own + self.kept)
    }

    /// What waits past the newcomers' tenth, `sure`: what goes for
    /// another record before any reply does.
    pub(crate) fn waits_past(&self, sure: u64) -> u64 {
        self.waiting.min(self.newcomers_hold().saturating_sub(sure))
    }

    /// What discussion gives to no other record, of `all`: the owner's
    /// replies and the ones above them, the declarations held as
    /// evidence, the tombstones, and what waits inside the newcomers'
    /// tenth, `sure`. The deletes it holds are counted here too: one goes
    /// only with the reply it deletes, and which of them could isn't
    /// kept. So a node counts on no room that isn't there, and on up to
    /// its deletes' bytes less than there is.
    pub(crate) fn stays(&self, sure: u64) -> u64 {
        self.all()
            .saturating_sub(self.could_go() + self.waits_past(sure))
    }

    pub(crate) fn tombstone_bytes(&self) -> u64 {
        (self.tombstones + self.tombstones_newcomers) * TOMBSTONE_BYTES
    }

    /// What it keeps about replies it doesn't hold, beside the
    /// tombstones: the entries for replies let go, at
    /// [`community_reading::GONE_BYTES`] each, and the peers its threads
    /// remember. They go to no record: `stays` counts them.
    pub(crate) fn known_bytes(&self) -> u64 {
        (self.gone_members + self.gone_newcomers) * community_reading::GONE_BYTES + self.peers_read
    }

    /// What it holds that isn't a stored record's bytes: texts,
    /// tombstones, and what it keeps about replies it doesn't hold. The
    /// rest is counted among the community's records, stored or waiting.
    pub(crate) fn beside_records(&self) -> u64 {
        self.texts + self.tombstone_bytes() + self.known_bytes()
    }
}

/// `community`'s discussion as the database keeps it.
pub(super) fn held(conn: &Connection, community: &str) -> Result<DiscussionBytes> {
    let row = conn
        .prepare_cached(
            "SELECT members, newcomers, texts, deletes, evidence, tombstones,
                    tombstones_newcomers, opened, waiting, own, kept,
                    gone_members, gone_newcomers, peers_read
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
                waiting: n(8)?,
                own: n(9)?,
                kept: n(10)?,
                gone_members: n(11)?,
                gone_newcomers: n(12)?,
                peers_read: n(13)?,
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
        waiting: n(
            "/* check */ SELECT COALESCE(SUM(bytes), 0) FROM community_pending
             WHERE community = ?1 AND room IS NOT NULL",
        )?,
        own: n(
            "/* check */ SELECT COALESCE(SUM(bytes + text_bytes), 0) FROM community_replies
             WHERE community = ?1 AND own",
        )?,
        kept: n(
            "/* check */ SELECT COALESCE(SUM(bytes + text_bytes), 0) FROM community_replies
             WHERE community = ?1 AND kept AND NOT own",
        )?,
        gone_members: n("/* check */ SELECT COUNT(*) FROM community_replies_gone g
             JOIN community_threads_read t ON t.n = g.thread
             WHERE t.community = ?1 AND NOT g.newcomer")?,
        gone_newcomers: n("/* check */ SELECT COUNT(*) FROM community_replies_gone g
             JOIN community_threads_read t ON t.n = g.thread
             WHERE t.community = ?1 AND g.newcomer")?,
        peers_read: n(
            "/* check */ SELECT COALESCE(SUM(length(peers)), 0) FROM community_threads_read
             WHERE community = ?1",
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
    /// All of the community's room here, records and files.
    #[serde(default)]
    pub all: u64,
    /// The record waited in the pending table and is checked again: its
    /// room was made when it was left to wait, and none is made again.
    #[serde(default)]
    pub woken: bool,
    /// The node's owner opened the thread it's of, and it came by a page of
    /// that (6.4): it may take another's place though it went for room
    /// before (`community_horizon`).
    #[serde(default)]
    pub looked_for: bool,
    /// How many newcomers' replies had gone for room on this node as this was
    /// measured ([`Db::newcomers_gone`]): if more have by the time the store
    /// looks at the record, this room was there before they went
    /// (`community_horizon`). None: it's measured now.
    #[serde(default)]
    pub as_of: Option<i64>,
}

/// The least room that counts as room for newcomers' talk again, in
/// bytes, where a tenth is less: one more of them fits in it, their reply
/// with the declaration it waits for.
pub(super) const LEAST_AGAIN: u64 = 2048;

impl DiscussionRoom {
    /// Whether newcomers who hold `newcomers` bytes here, what waits with
    /// it, have no room for the smallest reply left inside their tenth of
    /// discussion's half. One that comes then takes what's free, or
    /// another newcomer's place.
    pub(crate) fn newcomers_full(&self, newcomers: u64) -> bool {
        newcomers + SMALLEST_REPLY > tenth(self.half)
    }

    /// Whether newcomers' talk is under pressure here when they hold
    /// `newcomers` bytes, what waits with it: not even the smallest reply
    /// fits inside their tenth of discussion's half, and nothing is free.
    /// One that comes now comes in another's place, or not at all.
    pub(crate) fn newcomers_pressed(&self, newcomers: u64) -> bool {
        self.newcomers_full(newcomers) && self.free < SMALLEST_REPLY
    }

    /// Whether there's room for newcomers' talk again where they hold
    /// `newcomers` bytes: a tenth of the community's room is free, which
    /// is what the horizon of members' talk goes back on, or they're a
    /// tenth of their part below it. Then what a node had none for is
    /// asked of its peers' lists again (`community_room_again`).
    pub(crate) fn room_again(&self, newcomers: u64) -> bool {
        let sure = tenth(self.half);
        self.free >= tenth(self.all).max(LEAST_AGAIN)
            || newcomers + tenth(sure).max(LEAST_AGAIN) <= sure
    }
}

/// What's kept beside a record of discussion while it waits, so that it's
/// stored by the same rules as one that didn't wait: the room the budget
/// gave it, and whose node this is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Parked {
    pub room: DiscussionRoom,
    pub owner: Option<String>,
    pub own: bool,
    /// Another reply here is under it: neither it nor the declaration
    /// that comes for it is held against its date.
    #[serde(default)]
    pub needed: bool,
}

/// A tenth: the newcomers' sure part of discussion's half, and
/// tombstones' part of it (both provisional).
pub(crate) fn tenth(of: u64) -> u64 {
    of / 10
}

/// What asks for room in a community's discussion: a reply, a delete, a
/// declaration, or a peer an opened thread remembers.
#[derive(Debug, Clone, Copy)]
pub(super) struct Wants<'a> {
    /// The part it's counted in.
    pub part: Part,
    pub author: &'a str,
    /// The room it takes, in bytes.
    pub size: u64,
    /// The node's owner wrote it.
    pub own: bool,
    /// Of a newcomer's reply, the date that was signed and its ID: it takes
    /// the place of no reply of its own author that is newer by the two
    /// (6.0d, amended 2026-12-30), and of nobody's if it's behind its author's
    /// horizon. None for what isn't held against them: a delete, and a reply
    /// that's needed above another.
    pub dated: Option<(i64, &'a str)>,
    /// The reply counts as opened, in this thread (6.4).
    pub older: Option<&'a str>,
    /// The reply it's under, which doesn't go for it: a reply is held
    /// only with its parent (6.0c), and with no answer here yet the
    /// parent is a tip like any other.
    pub under: Option<&'a str>,
    /// A thread none of whose replies goes for it.
    pub spared: Option<&'a str>,
    /// Of `size`, what isn't the reply itself but comes with it, its
    /// author's declaration or their delete: it has to have room too, and
    /// is more that its author would hold, but it doesn't count against
    /// the newcomers' tenth.
    pub beside: u64,
}

impl<'a> Wants<'a> {
    pub fn of(part: Part, author: &'a str, size: u64) -> Self {
        Wants {
            part,
            author,
            size,
            own: false,
            dated: None,
            older: None,
            under: None,
            spared: None,
            beside: 0,
        }
    }
}

/// Makes room in `community` for what `wants` asks (the module's rules).
/// What went for it, or none if it doesn't fit: then nothing went.
///
/// Newcomers' talk that went past their tenth is noted: no list offers it
/// a second time, so the lists are read again once there's room
/// (`community_room_again`). What found no room is noted by the caller
/// ([`newcomers_refused`]), who knows what goes with it.
pub(super) fn make_room(
    tx: &Transaction,
    community: &CommunityId,
    wants: &Wants,
    room: &DiscussionRoom,
    owner: Option<&str>,
    now: i64,
) -> Result<Option<Freed>> {
    if wants.size <= room.free {
        return Ok(Some(Freed::default()));
    }
    let c = community.to_string();
    let d = held(tx, &c)?;
    tx.execute_batch("SAVEPOINT room")?;
    let made = let_go_for(tx, community, wants, room, &d, owner, now)?;
    if made.is_none() {
        tx.execute_batch("ROLLBACK TO room")?;
    }
    tx.execute_batch("RELEASE room")?;
    if made.as_ref().is_some_and(|went| went.past_tenth) {
        community_level::note_newcomers_short(tx, &c)?;
    }
    Ok(made.map(|went| went.freed))
}

/// Whether newcomers would hold more than their tenth of `community`'s
/// discussion in `room` with `bytes` more: one that comes then takes only
/// another newcomer's place.
pub(super) fn past_their_tenth(
    conn: &Connection,
    community: &CommunityId,
    room: &DiscussionRoom,
    bytes: u64,
) -> Result<bool> {
    let held = held(conn, &community.to_string())?.newcomers_hold();
    Ok(held + bytes > tenth(room.half))
}

/// A newcomer's record found no room in `room`, and `with_it` bytes of
/// theirs that waited for it went with it: noted, as what goes for room is
/// ([`make_room`]). Unless what's left is room by the measure the lists
/// are read again by: then they'd bring it back, and it would be refused
/// again, each round.
pub(super) fn newcomers_refused(
    conn: &Connection,
    community: &CommunityId,
    room: &DiscussionRoom,
    with_it: u64,
) -> Result<()> {
    let c = community.to_string();
    let left = DiscussionRoom {
        free: room.free + with_it,
        ..*room
    };
    if !left.room_again(held(conn, &c)?.newcomers_hold()) {
        community_level::note_newcomers_short(conn, &c)?;
    }
    Ok(())
}

/// What [`make_room`] let go for a record.
struct Went {
    freed: Freed,
    /// Newcomers' talk past their tenth was among it.
    past_tenth: bool,
}

/// Lets go of what gives way to what `wants` asks, where `d` is what the
/// community holds. None if that isn't enough: the caller undoes it.
fn let_go_for(
    tx: &Transaction,
    community: &CommunityId,
    wants: &Wants,
    room: &DiscussionRoom,
    d: &DiscussionBytes,
    owner: Option<&str>,
    now: i64,
) -> Result<Option<Went>> {
    let Wants {
        part,
        author,
        size,
        own,
        dated,
        older,
        under,
        spared,
        beside,
    } = *wants;
    let mut freed = Freed::default();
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
    let sure = tenth(room.half);
    // Older replies the owner opened have half of discussion's half
    // (6.0d). One more of them that doesn't fit inside it takes only the
    // place of another opened thread's, the one opened least lately
    // first: what she read last month never lets today's talk go, nor a
    // copy.
    let theirs = opened_room(room.half);
    if let Some(thread) = older.filter(|_| !own)
        && d.opened + size - beside > theirs
    {
        let gave = give_opened(tx, &c, owner, Some(thread), under, need, room.half, now)?;
        if gave < need {
            return Ok(None);
        }
        freed.records.push((*community, gave));
        return Ok(Some(Went {
            freed,
            past_tenth: false,
        }));
    }
    // What they hold past it goes before anything else gives way. Not
    // for a newcomer's reply past the newcomers' tenth, which lets
    // nothing go but a newcomer's.
    // What waits counts with the newcomers' while it waits.
    let level = !own && part != Part::Members && d.newcomers_hold() + size - beside > sure;
    #[cfg(feature = "sim")]
    let _past =
        level.then(|| super::discussion_gone::because(super::discussion_gone::Why::NewcomersPast));
    if !level && d.opened > theirs {
        gave += give_opened(
            tx,
            &c,
            owner,
            None,
            under,
            need.min(d.opened - theirs),
            room.half,
            now,
        )?;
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
        under,
        spared,
        half: room.half,
    };
    // Of what goes, newcomers' talk past their tenth.
    let mut past = 0u64;
    if own {
        // The owner's own comes before copies and before others' talk:
        // what waits past the newcomers' tenth first, as for anything.
        past += give_waiting(tx, &c, past_tenth(d, sure, need.saturating_sub(gave)))?;
        gave += past;
        let mut left = need.saturating_sub(gave);
        copies(&mut left, &mut freed)?;
        need = left + gave;
        // Then what else newcomers hold past it, and the oldest of all.
        let more = give_past_tenth(tx, &c, sure, need.saturating_sub(gave), tips)?;
        past += more;
        gave += more;
        let all = Tips { only: None, ..tips };
        gave += all.give(tx, &c, need.saturating_sub(gave))?;
    } else if !level {
        if part == Part::Members {
            past = give_past_tenth(tx, &c, sure, need.saturating_sub(gave), tips)?;
            gave += past;
        }
        if d.all().saturating_sub(gave) + size <= room.half {
            let mut left = need.saturating_sub(gave);
            copies(&mut left, &mut freed)?;
            need = left + gave;
        }
        if gave < need {
            gave += tips.give(tx, &c, need - gave)?;
        }
    } else {
        // What went isn't taken back in another's place before there was
        // room for it.
        if !room.looked_for
            && let Some(dated) = dated
        {
            let comes = Comes {
                author,
                dated,
                bytes: size - beside,
            };
            if community_horizon::is_behind(tx, &c, &comes, now)? {
                return Ok(None);
            }
        }
        let arriving = Arriving {
            author,
            size,
            // Beside its author's others one dated ahead counts as said now.
            dated: dated.map(|(at, id)| (at.min(now), id)),
        };
        past = Level::give(tx, &c, tips, Some(arriving), need)?;
        gave += past;
    }
    if gave < need {
        return Ok(None);
    }
    if gave > 0 {
        freed.records.push((*community, gave));
    }
    Ok(Some(Went {
        freed,
        past_tenth: past > 0,
    }))
}

/// Of `need`, what newcomers hold past their tenth of discussion's half,
/// what waits counted with their replies: what may be asked of them.
fn past_tenth(d: &DiscussionBytes, sure: u64, need: u64) -> u64 {
    need.min(d.newcomers_hold().saturating_sub(sure))
}

/// Lets go of what newcomers hold past their tenth, until `need` bytes
/// went or they're back inside it: what waits first, then the oldest tip
/// of whoever holds the most ([`Level`]), whatever its date (the horizon
/// stays). Returns the bytes.
fn give_past_tenth(
    tx: &Transaction,
    community: &str,
    sure: u64,
    need: u64,
    tips: Tips,
) -> Result<u64> {
    if need == 0 {
        return Ok(0);
    }
    let over = past_tenth(&held(tx, community)?, sure, need);
    let mut gave = give_waiting(tx, community, over)?;
    if gave < over {
        gave += Level::give(tx, community, tips, None, over - gave)?;
    }
    Ok(gave)
}

/// Lets go of `community`'s records of discussion that wait in the
/// pending table, the last to come first, until `need` bytes went or
/// none is left. Nothing has shown whose they are, and each is offered
/// again by the list it came from. Returns the bytes.
///
/// Bounded by the pending table's limit for a community.
fn give_waiting(tx: &Transaction, community: &str, need: u64) -> Result<u64> {
    let mut gave = 0u64;
    while gave < need {
        let last: Option<(String, i64)> = tx
            .prepare_cached(
                "SELECT id, bytes FROM community_pending
                 WHERE community = ?1 AND room IS NOT NULL
                 ORDER BY arrived_ms DESC, id DESC LIMIT 1",
            )?
            .query_row(params![community], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((id, bytes)) = last else { break };
        drop_waiting(tx, &id)?;
        gave += bytes.max(0) as u64;
    }
    Ok(gave)
}

/// Takes the record `id` out of the pending table, with what it waited
/// for.
pub(super) fn drop_waiting(tx: &Transaction, id: &str) -> Result<()> {
    #[cfg(feature = "sim")]
    super::discussion_gone::waiting(tx, id)?;
    tx.prepare_cached("DELETE FROM community_waits WHERE waiting = ?1")?
        .execute(params![id])?;
    tx.prepare_cached("DELETE FROM community_pending WHERE id = ?1")?
        .execute(params![id])?;
    Ok(())
}

/// A declaration that came for waiting replies found no room: they go
/// at once, as a reply with no room for itself does, and their sender's
/// list moves on. Left waiting, each held that list for its 20 minutes,
/// and everything listed after it was fetched again every round.
/// Returns their bytes.
pub(super) fn drop_waiting_for(tx: &Transaction, declaration: &str) -> Result<u64> {
    #[cfg(feature = "sim")]
    let _why = super::discussion_gone::because(super::discussion_gone::Why::Waited);
    let waiting: Vec<(String, i64)> = tx
        .prepare_cached(
            "SELECT p.id, p.bytes FROM community_waits w
             JOIN community_pending p ON p.id = w.waiting
             WHERE w.missing = ?1 AND p.room IS NOT NULL",
        )?
        .query_map(params![declaration], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut gone = 0u64;
    for (id, bytes) in waiting {
        drop_waiting(tx, &id)?;
        gone += bytes.max(0) as u64;
    }
    Ok(gone)
}

/// A declaration that came for waiting replies found no room: the last
/// of them to come go for it, until `need` bytes went, as an identity
/// that asks for more than there is gives its own first. None, with
/// nothing gone, if that would leave none of them waiting: a declaration
/// is kept only as the evidence of a reply that waits here.
pub(super) fn give_waiting_for(
    tx: &Transaction,
    declaration: &str,
    need: u64,
) -> Result<Option<u64>> {
    let waiting: Vec<(String, i64)> = tx
        .prepare_cached(
            "SELECT p.id, p.bytes FROM community_waits w
             JOIN community_pending p ON p.id = w.waiting
             WHERE w.missing = ?1 AND p.room IS NOT NULL
             ORDER BY p.arrived_ms DESC, p.id DESC",
        )?
        .query_map(params![declaration], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let (mut gone, mut go) = (0u64, 0);
    for (_, bytes) in &waiting {
        if gone >= need {
            break;
        }
        gone += bytes.max(&0).unsigned_abs();
        go += 1;
    }
    if gone < need || go == waiting.len() {
        return Ok(None);
    }
    #[cfg(feature = "sim")]
    let _why = super::discussion_gone::because(super::discussion_gone::Why::Declaration);
    for (id, _) in &waiting[..go] {
        drop_waiting(tx, id)?;
    }
    Ok(Some(gone))
}

/// A reply in the members' part found no room, `bytes` of it, or
/// `bytes` of discussion that `from`'s list offered were refused or
/// passed by for want of room: the horizon stands where it is, and is
/// marked as held there by lack of room, so that the node lists
/// discussion again once that much is free (`Db::discussion_room_given`).
///
/// Counted against the list that offered them. Every peer's list offers
/// the same replies, and each is tried once from each: added up over
/// lists, three peers made a node wait for three times the room.
pub(super) fn note_short(
    conn: &Connection,
    community: &str,
    from: Option<&iroh::EndpointId>,
    bytes: u64,
) -> Result<()> {
    let marked = conn
        .prepare_cached(
            "UPDATE community_discussion
             SET pushed_from_ms = COALESCE(pushed_from_ms, COALESCE(since_ms, 0)),
                 pushed_bytes = pushed_bytes + ?2
             WHERE community = ?1 AND started",
        )?
        .execute(params![
            community,
            match from {
                Some(_) => 0,
                None => bytes as i64,
            }
        ])?;
    if let Some(from) = from.filter(|_| marked > 0 && bytes > 0) {
        // The list may have no cursor yet: one that reads from its start,
        // as none does.
        conn.prepare_cached(
            "INSERT INTO community_cursors (peer, community, scope, after_seq, epoch, short_bytes)
             SELECT ?1, ?2, 'discussion', 0, '', ?3
             WHERE EXISTS (SELECT 1 FROM community_subscriptions WHERE community = ?2)
             ON CONFLICT (peer, community, scope)
             DO UPDATE SET short_bytes = short_bytes + excluded.short_bytes",
        )?
        .execute(params![from.to_string(), community, bytes as i64])?;
    }
    Ok(())
}

/// Nothing `peer`'s list of `community`'s discussion offered counts any
/// more, nor what a reopening let in: the list is read from its start.
fn list_restarted(
    conn: &Connection,
    community: &CommunityId,
    peer: &iroh::EndpointId,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE community_cursors SET short_bytes = 0, reopened_ms = NULL,
             reopened_after = 0, reopened_tried = 0, reopened_until = 0,
             reopened_short = 0
         WHERE peer = ?1 AND community = ?2 AND scope = 'discussion'",
    )?
    .execute(params![peer.to_string(), community.to_string()])?;
    Ok(())
}

/// Half of discussion's half: the room of the older replies the owner
/// opened (6.0d, provisional).
pub(crate) fn opened_room(half: u64) -> u64 {
    half / 2
}

/// Lets older replies the owner opened go until `need` bytes went or none
/// is left that may: the thread opened least lately first, and in it the
/// oldest tips first, never `owner`'s own, none of `except`'s, and not
/// `under`. The horizon stays: they're dated before it. Returns the
/// bytes.
#[allow(clippy::too_many_arguments)]
fn give_opened(
    tx: &Transaction,
    community: &str,
    owner: Option<&str>,
    except: Option<&str>,
    under: Option<&str>,
    need: u64,
    half: u64,
    now: i64,
) -> Result<u64> {
    let owner = owner.unwrap_or_default();
    let mut gave = 0u64;
    for thread in community_reading::opened_least_lately(tx, community, except)? {
        while gave < need {
            let Some(tip) =
                community_reading::oldest_opened_tip(tx, community, &thread, owner, under)?
            else {
                break;
            };
            gave += let_go_for_room(tx, community, &tip, half, now)?.bytes;
        }
        if gave >= need {
            break;
        }
    }
    Ok(gave)
}

/// What letting one reply go freed, and what it leaves to look at.
pub(super) struct Gone {
    pub bytes: u64,
    pub parent: Option<String>,
    published_ms: i64,
    thread: String,
    author: String,
    part: Part,
    /// Its author had taken it back: it left a tombstone.
    taken_back: bool,
}

/// `let_go`, for room: the node remembers the reply as one it held and
/// let go, inside the entries' allocation of `half`, discussion's half
/// (6.0h, amended 2026-12-29). Not one its author had taken back: the
/// tombstone says so, and there's nothing to get back.
///
/// The bytes it gives are the room made: the reply's, less its entry's,
/// which is counted in the same room, and more by the entries of a
/// thread that fell back for it. A caller that lets replies go until a
/// record fits is then never short by the entries it made.
pub(super) fn let_go_for_room(
    tx: &Transaction,
    community: &str,
    id: &str,
    half: u64,
    now: i64,
) -> Result<Gone> {
    let mut gone = let_go(tx, community, id, now)?;
    if gone.part == Part::Newcomers {
        let dated = (gone.published_ms, id);
        community_horizon::goes(tx, community, &gone.author, dated, now)?;
    }
    if !gone.taken_back {
        let before = community_reading::entries(tx, community)?;
        community_reading::note_let_go(
            tx,
            community,
            &community_reading::WentForRoom {
                id,
                thread: &gone.thread,
                author: &gone.author,
                published_ms: gone.published_ms,
                part: gone.part,
            },
            half,
            now,
        )?;
        let after = community_reading::entries(tx, community)?;
        gone.bytes = (gone.bytes + before * community_reading::GONE_BYTES)
            .saturating_sub(after * community_reading::GONE_BYTES);
    } else if gone.part == Part::Newcomers {
        // No entry, but the time: after a start it's all that says when a
        // newcomer's last went.
        community_reading::note_went(tx, community, &gone.thread, gone.part, now)?;
    }
    Ok(gone)
}

/// Lets the reply `id` go with its delete, leaving a tombstone if its
/// author had taken it back (6.0g).
fn let_go(tx: &Transaction, community: &str, id: &str, now: i64) -> Result<Gone> {
    type Row = (i64, Option<String>, i64, String, String, String, bool);
    let (bytes, parent, published_ms, author, part, thread, own): Row = tx
        .prepare_cached(
            "SELECT bytes + text_bytes, parent, published_ms, author, part, thread, own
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
                r.get(6)?,
            ))
        })?;
    // By what it deletes: SQLite picks the index on the scope, and reads
    // every record of the community's discussion.
    let deletes: Vec<(String, i64, String)> = tx
        .prepare_cached(
            "SELECT id, bytes, actor FROM community_records INDEXED BY community_records_by_target
             WHERE kind = 'delete' AND target = ?1 AND community = ?2 AND scope IS 'discussion'",
        )?
        .query_map(params![id, community], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut bytes = bytes.max(0) as u64;
    let mut taken_back = false;
    for (delete, size, actor) in deletes {
        if actor == author {
            entomb(tx, community, id, &actor, part != "members", now)?;
            taken_back = true;
        }
        remove_record(tx, community, &delete)?;
        bytes += size.max(0) as u64;
    }
    remove_record(tx, community, id)?;
    #[cfg(feature = "sim")]
    super::discussion_gone::reply(tx, community, id, &part, &author, bytes, taken_back, now)?;
    if let Some(parent) = &parent {
        // One of the owner's kept the replies above it.
        if own {
            keep_no_more(tx, parent)?;
        }
        // And one in the members' part kept them there.
        if part == "members" {
            bring_down(tx, parent)?;
        }
    }
    Ok(Gone {
        bytes,
        parent,
        published_ms,
        thread,
        author,
        part: match part.as_str() {
            "members" => Part::Members,
            _ => Part::Newcomers,
        },
        taken_back,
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

pub(super) fn entomb(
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
pub(super) struct Tips<'a> {
    pub owner: Option<&'a str>,
    pub now: i64,
    pub only: Option<Part>,
    /// Whether the horizon moves to the newest that went: when they go by
    /// age for room. Not when newcomers' replies past their tenth go,
    /// whatever their dates: a flood mustn't move it to today.
    pub moves_horizon: bool,
    /// The reply the one room is made for is under: it doesn't go for
    /// its own answer.
    pub under: Option<&'a str>,
    /// A thread none of whose replies goes: the one a look is reading,
    /// for the peers it remembers.
    pub spared: Option<&'a str>,
    /// Discussion's half: what the entries for the replies that go are
    /// bounded by (`community_reading::note_let_go`).
    pub half: u64,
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
                   AND r.id IS NOT ?4 AND r.thread IS NOT ?5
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
                    .query_map(
                        params![community, owner, part, self.under, self.spared],
                        |r| r.get(0),
                    )?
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
                        let gone = let_go_for_room(tx, community, &id, self.half, self.now)?;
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
                     since_ms = MAX(COALESCE(since_ms, 0), ?2),
                     pushed_bytes = pushed_bytes + ?3
                 WHERE community = ?1",
            )?
            .execute(params![community, newest, freed as i64])?;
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
                   AND r.id IS NOT ?4
                   AND NOT EXISTS (SELECT 1 FROM community_replies u WHERE u.parent = r.id)",
            )?
            .query_row(params![id, owner, part, self.under], |_| Ok(()))
            .optional()?
            .is_some())
    }
}

/// A community's discussion, as a part the budget asks for room (6.0d:
/// "the budget asks, discussion answers"): the older replies the owner
/// opened past their half of `half` first, then what newcomers hold
/// past their tenth of it, what waits before their replies, then the
/// oldest tips, never the owner's.
pub(crate) struct Discussion<'a> {
    pub owner: Option<&'a str>,
    pub half: u64,
    pub now: i64,
}

impl GivesRoom for Discussion<'_> {
    /// Every reply but the owner's and the ones above hers, every
    /// delete, and what waits: an upper bound, as a delete goes only with
    /// the reply it deletes, and what waits only past the newcomers'
    /// tenth.
    fn would_give(&self, tx: &Transaction, community: &str, _need: u64) -> Result<u64> {
        let d = held(tx, community)?;
        Ok(d.could_go() + d.deletes + d.waiting)
    }

    fn give(&self, tx: &Transaction, community: &str, need: u64) -> Result<Given> {
        let d = held(tx, community)?;
        let sure = tenth(self.half);
        let tips = Tips {
            owner: self.owner,
            now: self.now,
            only: None,
            moves_horizon: true,
            under: None,
            spared: None,
            half: self.half,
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
                None,
                need.min(d.opened - theirs),
                self.half,
                self.now,
            )?;
        }
        let need_past = need.saturating_sub(removed);
        let past = give_past_tenth(tx, community, sure, need_past, tips)?;
        if past > 0 {
            community_level::note_newcomers_short(tx, community)?;
        }
        removed += past;
        removed += tips.give(tx, community, need.saturating_sub(removed))?;
        Ok(Given {
            removed,
            handed_over: 0,
        })
    }
}

/// A member's reply just stored under `parent`: the newcomers' replies
/// above it, up to the top or to one already in the members' part, count
/// with the members' for as long as it's held (6.0d). A member's that was
/// taken back is passed on the way: it's in the members' part and keeps
/// nothing there by itself.
pub(super) fn bring_up(tx: &Transaction, parent: &ObjectId) -> Result<()> {
    let mut next = Some(parent.to_string());
    while let Some(id) = next.take() {
        next = tx
            .prepare_cached(
                "UPDATE community_replies SET part = 'members'
                 WHERE id = ?1 AND (part <> 'members' OR (standing = 'member' AND salt IS NULL))
                 RETURNING parent",
            )?
            .query_row(params![id], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten();
    }
    Ok(())
}

/// A reply under `parent` that kept it with the members' went, or was
/// taken back: the newcomers' replies above it count with the newcomers'
/// again, up to the first that another reply still keeps there (6.0d), or
/// to a member's own. One of a member's that was taken back is passed on
/// the way, as in [`bring_up`]. It's called for a member's reply, and for
/// a newcomer's that was in the members' part.
pub(super) fn bring_down(tx: &Connection, parent: &str) -> Result<()> {
    let mut next = Some(parent.to_owned());
    while let Some(id) = next.take() {
        if kept_up(tx, &id)? {
            break;
        }
        next = tx
            .prepare_cached(
                "UPDATE community_replies
                 SET part = CASE standing WHEN 'member' THEN 'members' ELSE 'newcomers' END
                 WHERE id = ?1 AND part = 'members' AND (standing <> 'member' OR salt IS NULL)
                 RETURNING parent",
            )?
            .query_row(params![id], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten();
    }
    Ok(())
}

/// Whether a reply held under `id` keeps it with the members': a
/// member's, or a newcomer's that is there itself for one under it. A
/// member's that was taken back only passes on what is under it.
fn kept_up(tx: &Connection, id: &str) -> Result<bool> {
    let mut look = vec![id.to_owned()];
    while let Some(id) = look.pop() {
        let mut under = tx.prepare_cached(
            "SELECT id, standing = 'member' AND salt IS NULL FROM community_replies
             WHERE parent = ?1 AND part = 'members'",
        )?;
        let mut rows = under.query(params![id])?;
        while let Some(row) = rows.next()? {
            match row.get(1)? {
                true => look.push(row.get(0)?),
                false => return Ok(true),
            }
        }
    }
    Ok(false)
}

/// One of the owner's replies was just stored under `parent`: the
/// replies above it stay as long as it does, up to the top or to one
/// that's kept already, as everything above that one is. A walk up one
/// path, once for each reply she writes.
pub(super) fn keep_above(tx: &Transaction, parent: &str) -> Result<()> {
    let mut next = Some(parent.to_owned());
    while let Some(id) = next.take() {
        next = tx
            .prepare_cached(
                "UPDATE community_replies SET kept = 1
                 WHERE id = ?1 AND NOT kept RETURNING parent",
            )?
            .query_row(params![id], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten();
    }
    Ok(())
}

/// One of the owner's replies under `parent` went: the replies above it
/// are kept no more, up to the first that another reply of hers still
/// keeps.
fn keep_no_more(tx: &Transaction, parent: &str) -> Result<()> {
    let mut next = Some(parent.to_owned());
    while let Some(id) = next.take() {
        next = tx
            .prepare_cached(
                "UPDATE community_replies SET kept = 0
                 WHERE id = ?1 AND kept
                   AND NOT EXISTS (SELECT 1 FROM community_replies u
                                   WHERE u.parent = ?1 AND (u.own OR u.kept))
                 RETURNING parent",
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

    /// `community` has room again after its discussion's horizon was
    /// held forward for lack of it: the horizon goes back to where it was
    /// pushed from, no further than 30 days before `now`, and this node's
    /// cursors for discussion start again, so it's listed from there
    /// (6.0c). True if it went back. The caller has found the room
    /// (`discussion_pushed`).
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
            "UPDATE community_discussion
             SET since_ms = ?2, pushed_from_ms = NULL, pushed_bytes = 0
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

    /// Whether the horizon of `community` is held forward of where it
    /// would be for lack of room, and if so the bytes that have to be
    /// free before it goes back: what went for age since, and what was
    /// refused or passed by for room, which is the most any one peer's
    /// list counted (`note_short`), or one more reading of it after a
    /// reopening (`community_reopened`). A row for each peer this node
    /// pulls the community from.
    pub(crate) fn discussion_pushed(&self, community: &CommunityId) -> Result<Option<u64>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT pushed_bytes + COALESCE(
                     (SELECT MAX(MAX(short_bytes, reopened_short)) FROM community_cursors c
                      WHERE c.community = ?1 AND c.scope = 'discussion'), 0)
                 FROM community_discussion
                 WHERE community = ?1 AND pushed_from_ms IS NOT NULL",
            )?
            .query_row(params![community.to_string()], |r| r.get::<_, i64>(0))
            .optional()?
            .map(|bytes| bytes.max(0) as u64))
    }

    /// Takes the record of discussion `id` out of the pending table, if
    /// it waits there: what it waits for was fetched and refused, so it
    /// can't be completed from the list that offered it. Returns its
    /// bytes.
    pub(crate) fn discussion_let_waiting_go(&self, id: &ObjectId) -> Result<Option<u64>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let id = id.to_string();
        let bytes: Option<i64> = tx
            .prepare_cached(
                "SELECT bytes FROM community_pending WHERE id = ?1 AND room IS NOT NULL",
            )?
            .query_row(params![id], |r| r.get(0))
            .optional()?;
        if bytes.is_some() {
            #[cfg(feature = "sim")]
            let _why = super::discussion_gone::because(super::discussion_gone::Why::Waited);
            drop_waiting(&tx, &id)?;
            tx.commit()?;
        }
        Ok(bytes.map(|b| b.max(0) as u64))
    }

    /// Discussion of `community` that `from`'s list offered was passed
    /// by for want of room, about `bytes` of it (`note_short`).
    pub(crate) fn discussion_passed_for_room(
        &self,
        community: &CommunityId,
        from: &iroh::EndpointId,
        bytes: u64,
    ) -> Result<()> {
        // With nothing to count, a list of newcomers' talk alone, it's
        // marked all the same.
        note_short(&self.conn(), &community.to_string(), Some(from), bytes)
    }

    /// `peer`'s list of `community`'s discussion starts over, under a
    /// new epoch: what it offered before is offered again, and counted
    /// again if it's refused. So is what a reopening let in, and the
    /// reading for it is over (`community_reopened`).
    pub(crate) fn discussion_list_restarted(
        &self,
        community: &CommunityId,
        peer: &iroh::EndpointId,
    ) -> Result<()> {
        list_restarted(&self.conn(), community, peer)
    }

    /// `peer`'s list of `community`'s discussion is read again from its
    /// start at the next pull from it: there's room for what it offered
    /// that was passed by (`community_room_again`). As when the peer's
    /// list starts over ([`Db::discussion_list_restarted`]), but that the
    /// peer's epoch is the one it was.
    pub(crate) fn discussion_list_again(
        &self,
        community: &CommunityId,
        peer: &iroh::EndpointId,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        list_restarted(&tx, community, peer)?;
        tx.prepare_cached(
            "UPDATE community_cursors SET after_seq = 0, tried_seq = 0
             WHERE peer = ?1 AND community = ?2 AND scope = 'discussion'",
        )?
        .execute(params![peer.to_string(), community.to_string()])?;
        tx.commit()?;
        Ok(())
    }

    /// Whether `author` is a recognized member of `community` here, as a
    /// round last found it: one row by its key.
    pub(crate) fn discussion_member(
        &self,
        community: &CommunityId,
        author: &iroh::PublicKey,
    ) -> Result<bool> {
        Ok(matches!(
            community_standing::read(&self.conn(), community, author)?.status,
            Status::Member { .. }
        ))
    }

    /// Marks the replies `owner` wrote as the owner's own, which a
    /// database made before the mark was kept doesn't have. Once as a
    /// node starts: a pass over an author's replies, which a round never
    /// makes (ADR 0052, rule 5).
    ///
    /// And the replies above them as kept, when any was marked: every
    /// path up from one of hers, once.
    pub(crate) fn mark_own_replies(&self, owner: &iroh::PublicKey) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let marked = tx.execute(
            "UPDATE community_replies SET own = 1 WHERE author = ?1 AND NOT own",
            params![owner.to_string()],
        )?;
        if marked > 0 {
            tx.execute(
                "WITH RECURSIVE above(id) AS (
                     SELECT parent FROM community_replies WHERE own AND parent IS NOT NULL
                     UNION
                     SELECT r.parent FROM community_replies r JOIN above ON r.id = above.id
                     WHERE r.parent IS NOT NULL)
                 UPDATE community_replies SET kept = 1
                 WHERE NOT kept AND id IN (SELECT id FROM above)",
                [],
            )?;
        }
        tx.commit()?;
        Ok(marked)
    }

    /// A round's upkeep of `community`'s discussion: its tombstones kept
    /// inside their tenth of `half`, and what it keeps about replies it
    /// doesn't hold inside theirs, for a `half` that got smaller since
    /// they were written: the entries for replies let go, each part by
    /// itself, and the peers its threads remember. Returns how many
    /// tombstones went.
    ///
    /// With nothing over its room each is one read of the community's
    /// row.
    pub(crate) fn discussion_round(&self, community: &CommunityId, half: u64) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let gone = bound_tombstones(&tx, &c, half)?;
        let now = crate::db::now_ms();
        for part in [Part::Members, Part::Newcomers] {
            community_reading::bound_gone(&tx, &c, part, half, now)?;
        }
        community_reading::bound_peers(&tx, &c, half, 0, None)?;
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
        community_level::heard(&self.conn(), &community.to_string(), &author.to_string())
    }

    /// Whether a listed reply by `author` dated `published_ms` would find
    /// its author's day full here, so the node passes it by without
    /// fetching it (6.0f). Counted from the replies held, never from what
    /// lists say, and by the day's two counts (6.0e): a hundred in all,
    /// ten of them not a member's.
    ///
    /// A list's entry doesn't say what the reply stands on. With a
    /// hundred held nothing has a place. With fewer than ten held that
    /// aren't a member's, any reply may have one, and it's fetched. In
    /// between only a member's reply has a place, so it's fetched if its
    /// author could have signed one that day by what this node holds: a
    /// reply of that day held here stood on a member's basis, or they're
    /// a recognized member now, or were one until after that date. For
    /// anyone else it's passed by: Mallory's eleventh and her thousandth
    /// cost no request.
    pub(crate) fn discussion_day_full(
        &self,
        community: &CommunityId,
        author: &iroh::PublicKey,
        published_ms: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let day = published_ms.div_euclid(osp_proto::standing::DAY_MS);
        let held = community_replies::held_that_day(&conn, community, author, day)?;
        if held.full() {
            return Ok(true);
        }
        if !held.members_only() {
            return Ok(false);
        }
        let member =
            held.all > held.newcomers || may_be_a_members(&conn, community, author, published_ms)?;
        Ok(!member)
    }

    /// Whether a tombstone here says `author` took the reply `id` back.
    pub(crate) fn discussion_entombed(
        &self,
        id: &ObjectId,
        author: &iroh::PublicKey,
    ) -> Result<bool> {
        entombed(&self.conn(), &id.to_string(), &author.to_string())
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
        Said, Talk, declare, from_peer, hear, hear_with, key_of_peer, listening, say, take_back,
        talk,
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
            all: half.saturating_mul(2),
            ..DiscussionRoom::default()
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

    pub(in crate::db) fn part(db: &Db, said: &Said) -> String {
        db.conn()
            .query_row(
                "SELECT part FROM community_replies WHERE id = ?1",
                params![said.0.id().to_string()],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// What a node keeps for a reply it let go for room, counted in the
    /// same room (6.0h, amended 2026-12-29).
    pub(in crate::db) const ENTRY: u64 = community_reading::GONE_BYTES;

    /// The room letting a reply go makes: its bytes, less its entry's.
    pub(in crate::db) fn frees(said: &Said) -> u64 {
        size(said) - ENTRY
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
        // What a reply that goes for room makes is its bytes less its
        // entry's: the node remembers that it let it go.
        assert_eq!(give(&db, &t, None, 1, now), frees(&beside));
        assert_eq!(since(&db, &t), Some(at(2)));
        // The only tips now are Kim's of day 5 and day 6: the chain goes
        // from its last reply up, and then the newest.
        assert_eq!(
            give(&db, &t, None, frees(&d) + 1, now),
            frees(&d) + frees(&b)
        );
        assert!(held(&db, &a.0) && !held(&db, &b.0) && held(&db, &e.0));
        assert_eq!(
            give(&db, &t, None, u64::MAX, now),
            frees(&a) + frees(&e),
            "all of it can go"
        );
        assert_eq!(db.discussion_bytes(&c).unwrap().all(), {
            // The declarations stay for their 20 minutes, and an entry
            // for each of the five that went.
            db.discussion_bytes(&c).unwrap().evidence + 5 * ENTRY
        });
        assert_eq!(essential_bytes(&db, &c), before);
        assert_eq!(since(&db, &t), Some(at(6)));
        assert!(db.discussion_pushed(&c).unwrap().is_some());

        // Jo's node: his own never go, nor Kim's reply above his. The
        // thread he didn't write in gives way first, though its tip is
        // the newest.
        let (_d2, his) = listening(&t);
        fill(&his);
        assert_eq!(give(&his, &t, Some(jo), 1, now), frees(&e));
        assert_eq!(give(&his, &t, Some(jo), u64::MAX, now), frees(&d));
        for kept in [&beside, &a, &b] {
            assert!(held(&his, &kept.0));
        }
        assert_eq!(give(&his, &t, Some(jo), u64::MAX, now), 0);
    }

    /// "Room, clarified": what discussion could give to another record
    /// leaves out the owner's replies and the ones above them, which stay
    /// as long as hers do. It's what `give` gives, to the byte: the
    /// budget counted Kim's reply above Jo's as room, admitted a record
    /// on it, and found none.
    #[test]
    fn what_could_go_leaves_out_the_replies_above_the_owners() {
        let t = talk();
        let (c, kim, jo) = (t.w.c, &t.w.kim, &t.w.jo);
        let (kim_s, jo_s) = (declare(kim, &t, at(1)), declare(jo, &t, at(1)));
        // Kim, Jo under her, Kim under him, and Kim once more beside
        // them, which Jo answers later.
        let a = say(kim, &t, None, &kim_s, founding(), "Lovely tomatoes", at(3));
        let b = say(jo, &t, Some(&a), &jo_s, founding(), "Aren't they", at(4));
        let d = say(kim, &t, Some(&b), &kim_s, founding(), "Quite", at(5));
        let e = say(kim, &t, None, &kim_s, founding(), "And the beans", at(6));
        let f = say(jo, &t, Some(&e), &jo_s, founding(), "Those too", at(7));
        let now = at(8);
        let (_dir, his) = listening(&t);
        hear_with(&his, &a, &kim_s, now).unwrap();
        hear_with(&his, &b, &jo_s, now).unwrap();
        for said in [&d, &e] {
            hear(&his, said, now).unwrap();
        }
        let bytes = || his.discussion_bytes(&c).unwrap();
        // A database from before the marks were kept: made as the node
        // starts.
        assert_eq!((bytes().own, bytes().kept), (0, 0));
        assert_eq!(his.mark_own_replies(&jo.public()).unwrap(), 1);
        assert_eq!((bytes().own, bytes().kept), (size(&b), size(&a)));
        assert_eq!(bytes().could_go(), size(&d) + size(&e));
        assert_eq!(his.mark_own_replies(&jo.public()).unwrap(), 0);

        // Jo answers Kim's other reply, on his own node: it stays from
        // then.
        let admission = Admission {
            discussion: Some(room(u64::MAX, u64::MAX)),
            owner: Some(jo.public().to_string()),
            own: true,
            ..Admission::default()
        };
        let stored = his
            .receive_admitted_with(
                &f.0,
                Some(&Came::Text(f.1.clone())),
                None,
                now,
                |o| o.verify(),
                Some(&admission),
            )
            .unwrap();
        assert!(matches!(stored.received, Received::Stored { .. }));
        assert_eq!(bytes().own, size(&b) + size(&f));
        assert_eq!(bytes().kept, size(&a) + size(&e));
        assert_eq!(bytes().could_go(), size(&d));
        assert_eq!(bytes(), summed(&his.conn(), &c.to_string()).unwrap());

        // What could go is what goes, less the entry it leaves.
        assert_eq!(give(&his, &t, Some(jo), u64::MAX, now), frees(&d));
        assert_eq!(bytes().could_go(), 0);
        assert_eq!(give(&his, &t, Some(jo), u64::MAX, now), 0);
        for kept in [&a, &b, &e, &f] {
            assert!(held(&his, &kept.0));
        }

        // His reply under Kim's goes, as a thread's closure puts one out:
        // hers is kept no more, and could go.
        {
            let conn = his.conn();
            let tx = conn.unchecked_transaction().unwrap();
            let_go(&tx, &c.to_string(), &b.0.id().to_string(), now).unwrap();
            tx.commit().unwrap();
        }
        assert_eq!((bytes().own, bytes().kept), (size(&f), size(&e)));
        assert_eq!(bytes().could_go(), size(&a));
        assert_eq!(bytes(), summed(&his.conn(), &c.to_string()).unwrap());
        assert_eq!(give(&his, &t, Some(jo), u64::MAX, now), frees(&a));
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
        // fourth; nothing is free but the room of an entry, which a
        // reply that goes leaves.
        let full = DiscussionRoom {
            half: 4 * one,
            free: ENTRY,
            media_room: 10_000,
            all: 8 * one,
            woken: false,
            looked_for: false,
            as_of: None,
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
        assert_eq!(admitted.freed, vec![(c, one - ENTRY)]);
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
        // The tenth holds four emoji replies, and nothing is free but
        // the room of the entry a reply that goes leaves.
        let sure = size(&j1) + size(&j2) + size(&x1) + size(&x2) + 8;
        let empty = room(10 * sure, u64::MAX);
        let full = room(10 * sure, 16 + ENTRY);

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
        assert!(db.discussion_pushed(&c).unwrap().is_none());

        // Kim's third, with the newcomers inside their tenth: her own
        // oldest goes, and no newcomer's.
        assert!(taken(&db, &m3, full, now));
        assert!(!held(&db, &m1.0) && held(&db, &m2.0));
        for kept in [&j1, &j2, &x2, &x3] {
            assert!(held(&db, &kept.0));
        }

        // Mallory takes room that's free, past the tenth: held, and the
        // first to go when Kim's fourth wants room. Hers go, as she holds
        // the most, though Jimmy's first is older.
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
        assert!(!held(&db, &x2.0), "Mallory's oldest went first");
        assert!(held(&db, &j1.0) && held(&db, &j2.0));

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
        // The tenth holds two emoji replies, and nothing is free but the
        // room of the entry a reply that goes leaves.
        let sure = size(&x1) + size(&x2) + 8;
        let full = room(10 * sure, 16 + ENTRY);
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
            assert!(db.discussion_pushed(&c).unwrap().is_none());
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

    /// The bytes `community`'s records are counted as: those stored and
    /// those that wait.
    fn counted(db: &Db, t: &Talk) -> u64 {
        db.community_record_bytes(&t.w.c).unwrap().all
    }

    /// A reply by somebody nobody has heard of, whose declaration this
    /// node doesn't have: it waits.
    fn stranger(t: &Talk, n: u8, text: &str, at_ms: i64) -> Said {
        let who = key(n);
        say(&who, t, None, &declare(&who, t, at(1)), None, text, at_ms)
    }

    pub(in crate::db) fn waits(db: &Db, said: &Said) -> bool {
        db.community_pending(&said.0.id()).unwrap()
    }

    /// 6.0d, clarified 2026-12-28: what waits takes the room that was
    /// made for it, to the byte. The budget takes room for a reply's
    /// record and its text before the reply is checked, and a reply left
    /// waiting was counted by the text as it's written out to wait, a
    /// few bytes more: with many waiting, the community was over its
    /// room, and a round let a member's reply go to fit.
    #[test]
    fn what_waits_takes_the_bytes_its_room_was_made_for() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let x = stranger(&t, 50, "🌱", at(3));
        let before = counted(&db, &t);
        let got = admit(&db, &x, room(100_000, u64::MAX), at(9));
        assert!(matches!(got.received, Received::Waiting { .. }), "{got:?}");
        assert_eq!(counted(&db, &t) - before, size(&x));
        assert_eq!(db.discussion_bytes(&t.w.c).unwrap().waiting, size(&x));
    }

    /// 6.0d, clarified 2026-12-28: what waits counts against the
    /// newcomers' tenth. Held past it, in room that was free, it's the
    /// first to go when anything else wants the room: before a member's
    /// reply goes for a member's new one, and before the budget's round
    /// takes one.
    #[test]
    fn what_waits_past_the_newcomers_tenth_goes_before_a_members_reply() {
        let t = talk();
        let (c, kim) = (t.w.c, &t.w.kim);
        let kim_s = declare(kim, &t, at(1));
        let now = at(9);
        let word = |n: i64| {
            let text = format!("Row {n}");
            say(kim, &t, None, &kim_s, founding(), &text, at(2) + n)
        };
        let (m1, m2, m3) = (word(1), word(2), word(3));
        let waiting: Vec<Said> = (0..4).map(|n| stranger(&t, 50 + n, "🌱", at(3))).collect();
        // The tenth holds one of them.
        let sure = size(&waiting[0]) + 8;
        let fill = |db: &Db| {
            hear_with(db, &m1, &kim_s, now).unwrap();
            hear(db, &m2, now).unwrap();
            for (n, w) in waiting.iter().enumerate() {
                let got = admit(db, w, room(10 * sure, u64::MAX), now + n as i64);
                assert!(matches!(got.received, Received::Waiting { .. }), "{got:?}");
            }
        };
        let still = |db: &Db| waiting.iter().filter(|w| waits(db, w)).count();

        // The budget's round asks discussion for room.
        let (_d1, db) = listening(&t);
        fill(&db);
        let talk = Discussion {
            owner: None,
            half: 10 * sure,
            now,
        };
        let gave = db.ask_for_room(&talk, &c, 1, false).unwrap().unwrap();
        assert_eq!(gave.removed, size(&waiting[3]), "the last to come");
        assert!(held(&db, &m1.0) && held(&db, &m2.0));
        assert_eq!(still(&db), 3);
        db.discussion_bytes(&c).unwrap();

        // Kim's third, with nothing free.
        let (_d2, db) = listening(&t);
        fill(&db);
        assert!(taken(&db, &m3, room(10 * sure, 16), now + 9));
        assert!(
            held(&db, &m1.0) && held(&db, &m2.0),
            "no member's reply went"
        );
        assert!(still(&db) < 4);
        // Inside their tenth what waits stays, and her oldest goes.
        let m4 = word(4);
        let before = still(&db);
        let free = size(&m4) - 1;
        let inside = room(10 * (before as u64 * size(&waiting[0]) + 8), free);
        assert!(taken(&db, &m4, inside, now + 10));
        assert_eq!(still(&db), before);
        assert!(!held(&db, &m1.0));
        db.discussion_bytes(&c).unwrap();
    }

    /// 6.0c: a reply is held only with the one it's under. Kim's reply
    /// has no answer on Jo's node yet, so it's a tip, and the oldest, when
    /// Bob's answer to it comes to a room that's full. It went for its
    /// own answer, which was then held with nothing above it and offered
    /// to peers who could get no path for it. It stays: a later tip goes
    /// for the answer, and with no other tip, an answer finds no room.
    #[test]
    fn a_reply_never_takes_the_room_of_the_one_its_under() {
        let t = talk();
        let (kim, bob) = (&t.w.kim, &t.w.bob);
        let (kim_s, bob_s) = (declare(kim, &t, at(1)), declare(bob, &t, at(1)));
        let now = at(9);
        let a = say(kim, &t, None, &kim_s, founding(), "Lovely tomatoes", at(2));
        let b = say(bob, &t, Some(&a), &bob_s, founding(), "Aren't they", at(3));
        // Longer than his answer by more than the entry it leaves, so
        // that it makes the answer's room.
        let long = "And the beans did well, and the peas, and the squash. ".repeat(8);
        let beside = say(bob, &t, None, &bob_s, founding(), &long, at(4));
        assert!(frees(&beside) >= size(&b));
        let full = room(u64::MAX / 2, 0);

        // Kim's, and Bob's later remark beside it: the remark goes.
        let (_d1, db) = listening(&t);
        hear_with(&db, &a, &kim_s, now).unwrap();
        hear_with(&db, &beside, &bob_s, now).unwrap();
        assert!(taken(&db, &b, full, now + 1));
        assert!(held(&db, &a.0), "the reply it's under is still there");
        assert!(held(&db, &b.0) && !held(&db, &beside.0));
        db.discussion_bytes(&t.w.c).unwrap();

        // Kim answers him. His answer is the only tip now, and it's the
        // one hers is under: nothing may go, and hers finds no room.
        let d = say(kim, &t, Some(&b), &kim_s, founding(), "Quite", at(5));
        let got = admit(&db, &d, full, now + 2);
        assert!(
            !matches!(got.received, Received::Stored { .. }),
            "{:?}",
            got.received
        );
        assert!(held(&db, &a.0) && held(&db, &b.0) && !held(&db, &d.0));
        db.discussion_bytes(&t.w.c).unwrap();
    }

    /// 6.0d: past the tenth a newcomer's reply takes the place of the
    /// oldest tip of whichever newcomer holds the most. Mallory holds the
    /// most, three replies each under the last, and Jimmy answered the
    /// third, so nothing of hers can go: the cut used to stop there, and
    /// no newcomer's reply was taken while she held the most. It passes
    /// her, and the next goes: Ann's oldest.
    #[test]
    fn the_level_cut_passes_a_newcomer_whose_replies_cant_go() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, jimmy, mallory) = (t.w.c, &t.w.jimmy, &t.w.mallory);
        let ann = key(50);
        let [jimmy_s, mallory_s, ann_s] = [jimmy, mallory, &ann].map(|k| declare(k, &t, at(1)));
        let now = at(9);
        let empty = room(10, u64::MAX);
        let x1 = say(mallory, &t, None, &mallory_s, None, "🌱", at(3));
        let x2 = say(mallory, &t, Some(&x1), &mallory_s, None, "🌱", at(3) + 1);
        let x3 = say(mallory, &t, Some(&x2), &mallory_s, None, "🌱", at(3) + 2);
        let j = say(jimmy, &t, Some(&x3), &jimmy_s, None, "🌱", at(4));
        let a1 = say(&ann, &t, None, &ann_s, None, "🌱", at(5));
        let a2 = say(&ann, &t, None, &ann_s, None, "🌱🌱", at(5) + 1);
        for (said, declared) in [(&x1, &mallory_s), (&j, &jimmy_s), (&a1, &ann_s)] {
            // Under what's here already; `j` after the three it's under.
            if said.0.id() == j.0.id() {
                for more in [&x2, &x3] {
                    assert!(taken(&db, more, empty, now));
                }
            }
            let got = admit(&db, said, empty, now);
            assert!(matches!(got.received, Received::Waiting { .. }), "{got:?}");
            from_peer(&db, declared, now).unwrap();
            assert!(held(&db, &said.0));
        }
        assert!(taken(&db, &a2, empty, now));
        // Somebody new, with nothing free and the newcomers past their
        // tenth. Mallory holds the most and none of hers is a tip; Ann
        // holds more than the newcomer would, and her oldest can go.
        let b = stranger(&t, 51, "🌱", at(6));
        let got = admit(&db, &b, room(10, 16), now);
        assert!(matches!(got.received, Received::Waiting { .. }), "{got:?}");
        for kept in [&x1, &x2, &x3, &j, &a2] {
            assert!(held(&db, &kept.0));
        }
        assert!(!held(&db, &a1.0));
        db.discussion_bytes(&c).unwrap();
    }

    /// 6.0d, clarified 2026-12-28: a declaration that comes for a waiting
    /// reply and finds no room takes the reply with it. Left waiting, the
    /// reply held its sender's list for 20 minutes, and everything
    /// listed after it was fetched again every round.
    #[test]
    fn a_reply_goes_at_once_when_its_declaration_finds_no_room() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let who = key(50);
        let declared = declare(&who, &t, at(1));
        let x = say(&who, &t, None, &declared, None, "🌱", at(3));
        let now = at(9);
        // Room for the reply, and the tenth is its size: none for the
        // declaration, and nothing of a newcomer's to take the place of.
        let got = admit(&db, &x, room(10 * size(&x), size(&x)), now);
        assert!(matches!(got.received, Received::Waiting { .. }), "{got:?}");
        let admission = Admission {
            discussion: Some(room(10 * size(&x), 0)),
            ..Admission::default()
        };
        let before = counted(&db, &t);
        let got = db
            .receive_admitted(
                &declared,
                Some(key_of_peer()),
                now,
                |o| o.verify(),
                Some(&admission),
            )
            .unwrap();
        assert_eq!(got.received, Received::NoRoom { essential: false });
        assert!(!waits(&db, &x), "the reply doesn't wait on");
        assert_eq!(got.freed, vec![(t.w.c, size(&x))]);
        assert_eq!(before - counted(&db, &t), size(&x));
        db.discussion_bytes(&t.w.c).unwrap();
    }

    /// 6.0d, clarified 2026-12-28: the level cut among newcomers counts
    /// what waits with what's held. Ned's replies came first and wait,
    /// in all the room there is. Nora's first takes the place of his
    /// last to come; her second would leave her with more than him, and
    /// takes nothing. The cut counted only replies that were stored, so
    /// whoever's waited first kept everyone else's out.
    #[test]
    fn the_level_cut_counts_what_waits() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let ned = key(50);
        let declared = declare(&ned, &t, at(1));
        let neds: Vec<Said> = ["🌱", "🍅", "🔥"]
            .iter()
            .zip(3..)
            .map(|(text, n)| say(&ned, &t, None, &declared, None, text, at(n)))
            .collect();
        let now = at(9);
        let one = size(&neds[0]);
        for (n, x) in neds.iter().enumerate() {
            let got = admit(&db, x, room(100 * one, one), now + n as i64);
            assert!(matches!(got.received, Received::Waiting { .. }), "{got:?}");
        }
        // No room free, and the newcomers' tenth holds two.
        let full = room(10 * (2 * one + 8), 0);
        let nora = stranger(&t, 51, "🌻", at(6));
        let before = counted(&db, &t);
        let got = admit(&db, &nora, full, now + 3);
        assert!(matches!(got.received, Received::Waiting { .. }), "{got:?}");
        assert!(!waits(&db, &neds[2]), "Ned's last to come went for it");
        assert!(waits(&db, &neds[0]) && waits(&db, &neds[1]));
        assert_eq!(got.freed, vec![(t.w.c, size(&neds[2]))]);
        assert_eq!(counted(&db, &t) + size(&neds[2]), before + size(&nora));
        let more = stranger(&t, 51, "🍅", at(7));
        let got = admit(&db, &more, full, now + 4);
        assert_eq!(got.received, Received::NoRoom { essential: false });
        assert!(waits(&db, &neds[0]) && waits(&db, &neds[1]) && waits(&db, &nora));
        db.discussion_bytes(&t.w.c).unwrap();
    }

    /// 6.0d, as written: a newcomer's reply above a member's answer
    /// counts with the members' for as long as that answer is here. Kim
    /// answers Ned, under what Nora said, and both count with the
    /// members'. When Kim takes her answer back, or it goes for room,
    /// they're newcomers' again. They kept a member's place for as long
    /// as they were held.
    #[test]
    fn what_a_members_answer_brought_up_goes_back_with_it() {
        let t = talk();
        let (kim, ned, nora) = (&t.w.kim, key(50), key(51));
        let [kim_s, ned_s, nora_s] = [kim, &ned, &nora].map(|k| declare(k, &t, at(1)));
        let now = at(9);
        let noras = say(&nora, &t, None, &nora_s, None, "🌱", at(2));
        let neds = say(&ned, &t, Some(&noras), &ned_s, None, "🍅", at(3));
        let answer = say(kim, &t, Some(&neds), &kim_s, founding(), "Lovely", at(4));
        let fill = || {
            let (dir, db) = listening(&t);
            hear_with(&db, &noras, &nora_s, now).unwrap();
            hear_with(&db, &neds, &ned_s, now).unwrap();
            assert_eq!([&noras, &neds].map(|s| part(&db, s)), ["newcomers"; 2]);
            hear_with(&db, &answer, &kim_s, now).unwrap();
            assert_eq!([&noras, &neds].map(|s| part(&db, s)), ["members"; 2]);
            (dir, db)
        };

        // Kim takes it back: the record stays, with nothing in it.
        let (_d1, db) = fill();
        let gone = take_back(kim, &t, &answer, at(5));
        from_peer(&db, &gone, now).unwrap();
        assert!(held(&db, &answer.0));
        assert_eq!([&noras, &neds].map(|s| part(&db, s)), ["newcomers"; 2]);
        db.discussion_bytes(&t.w.c).unwrap();

        // It goes for room.
        let (_d2, db) = fill();
        assert!(give(&db, &t, None, 1, now) > 0);
        assert!(!held(&db, &answer.0) && held(&db, &neds.0));
        assert_eq!([&noras, &neds].map(|s| part(&db, s)), ["newcomers"; 2]);
        db.discussion_bytes(&t.w.c).unwrap();

        // Alice answered Nora too: what Nora wrote stays with the
        // members', and Ned's under it goes back alone.
        let alice = &t.w.alice;
        let alice_s = declare(alice, &t, at(1));
        let hers = say(
            alice,
            &t,
            Some(&noras),
            &alice_s,
            founding(),
            "Hello",
            at(4),
        );
        let (_d3, db) = fill();
        hear_with(&db, &hers, &alice_s, now).unwrap();
        from_peer(&db, &gone, now).unwrap();
        assert_eq!(
            [&noras, &neds].map(|s| part(&db, s)),
            ["members", "newcomers"]
        );

        // Alice answered under Kim's, which Kim took back: hers keeps the
        // whole line, whichever came first, until she takes it back too.
        let under = say(alice, &t, Some(&answer), &alice_s, founding(), "Yes", at(5));
        let gone = take_back(kim, &t, &answer, at(6));
        for alice_first in [true, false] {
            let (_d4, db) = fill();
            if alice_first {
                hear_with(&db, &under, &alice_s, now).unwrap();
            }
            from_peer(&db, &gone, now).unwrap();
            if !alice_first {
                assert_eq!([&noras, &neds].map(|s| part(&db, s)), ["newcomers"; 2]);
                hear_with(&db, &under, &alice_s, now).unwrap();
            }
            assert_eq!([&noras, &neds].map(|s| part(&db, s)), ["members"; 2]);
            from_peer(&db, &take_back(alice, &t, &under, at(7)), now).unwrap();
            assert_eq!([&noras, &neds].map(|s| part(&db, s)), ["newcomers"; 2]);
            db.discussion_bytes(&t.w.c).unwrap();
        }

        // Taken back before it came: it brings nobody's with it.
        let (_d5, db) = listening(&t);
        hear_with(&db, &noras, &nora_s, now).unwrap();
        hear_with(&db, &neds, &ned_s, now).unwrap();
        from_peer(&db, &gone, now).unwrap();
        hear_with(&db, &answer, &kim_s, now).unwrap();
        assert!(held(&db, &answer.0));
        assert_eq!([&noras, &neds].map(|s| part(&db, s)), ["newcomers"; 2]);
        db.discussion_bytes(&t.w.c).unwrap();
    }

    /// 6.0d, clarified 2026-12-28: a declaration that finds no room
    /// takes the place of the last reply to come that waits for it, and
    /// the others are stored with it. All of them went, and a newcomer
    /// whose replies came before another's in one list held nothing.
    #[test]
    fn a_declaration_takes_the_room_of_its_authors_last_waiting_reply() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let who = key(50);
        let declared = declare(&who, &t, at(1));
        let said: Vec<Said> = ["🌱", "🍅", "🔥"]
            .iter()
            .zip(3..)
            .map(|(text, n)| say(&who, &t, None, &declared, None, text, at(n)))
            .collect();
        let now = at(9);
        let one = size(&said[0]);
        for (n, x) in said.iter().enumerate() {
            let got = admit(&db, x, room(100 * one, one), now + n as i64);
            assert!(matches!(got.received, Received::Waiting { .. }), "{got:?}");
        }
        // No room free, and what waits is past the newcomers' tenth.
        let admission = Admission {
            discussion: Some(room(10 * one, 0)),
            ..Admission::default()
        };
        let before = counted(&db, &t);
        let got = db
            .receive_admitted(
                &declared,
                Some(key_of_peer()),
                now + 3,
                |o| o.verify(),
                Some(&admission),
            )
            .unwrap();
        assert_eq!(got.received, Received::Stored { woke: 2 }, "{got:?}");
        assert!(!waits(&db, &said[2]), "the last to come doesn't wait on");
        assert_eq!(got.freed, vec![(t.w.c, size(&said[2]))]);
        let declaration = serde_json::to_string(&declared).unwrap().len() as u64;
        assert!(declaration <= size(&said[2]));
        assert_eq!(
            counted(&db, &t) + size(&said[2]),
            before + declaration,
            "the reply went and the declaration came"
        );
        for x in &said[..2] {
            assert!(db.community_stored(&x.0.id()).unwrap(), "the first two");
        }
        db.discussion_bytes(&t.w.c).unwrap();
    }
}
