//! Replies on the node (ADR 0049, 6.2): what a node keeps of each, and
//! what it decides from that.
//!
//! Kim answers Alice's post in Gardeners. Her reply is a small record in
//! the discussion scope; its text and salt came beside it and are kept
//! here, apart from the record, so her delete takes them and leaves the
//! record (6.0b). `community_replies` has a row for each reply held:
//! where it sits, whose it is and on which UTC day it's dated, what its
//! basis showed when it was checked, and its text while it has one.
//!
//! **What it stood on is kept, not read again.** The basis is checked
//! once, at the reply's own signed date, against the vouchers it names.
//! Those may expire or go later, and the verdict stays with the reply.
//!
//! **A reply is checked in this order** ([`check`]), after its signature,
//! its fields and what it's kept with are here: it isn't dated more than
//! 10 minutes ahead; its declaration is its author's; the reply it
//! answers is in its thread and not dated after it; the thread has a
//! placement this node shows or counts; its basis holds; its text is the
//! text it commits to and fits what it stands on; and its author's day
//! isn't full. A reply that fails one of these is refused, except three:
//! proof that's missing leaves it waiting, and a date ahead or a full day
//! leave it not held, which is no fault of whoever sent it (6.0e).

use anyhow::{Context, Result, bail, ensure};
use osp_proto::{
    ObjectId,
    community::{CommunityId, CommunityRecord},
    reply::{self, ReplyFacts, ReplyText, Shown, Standing},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{Db, community_discussion, community_discussion::Part, community_walk};

pub(super) const REPLY: &str = "reply";

/// The migration for replies (ADR 0049, 6.2; changes 2 and 8).
///
/// `community_replies`: a row for each reply held, which comes and goes
/// with its record. `salt` and `text` are null once its author took it
/// back, or if it came already deleted. `bytes` is its record's size and
/// `text_bytes` its salt's and text's, and `part` the part of discussion's
/// room it's counted in (`community_discussion`).
///
/// `community_records.evidence` marks a participation declaration taken
/// from a peer because a reply names it (change 8). Until now a node
/// held only its owner's own declarations, and every one was essential.
/// Another subscriber's is kept with her replies and goes with the last.
///
/// What's essential changes in two places (change 2), so the triggers
/// that keep each community's record bytes are made again, as
/// `KEPT_WITH_STEP` made them, and say what `ESSENTIAL` says:
///
/// - a declaration is essential only when it's the owner's own, which is
///   one that isn't marked as evidence;
/// - a delete in the discussion scope, which is a delete of a reply, isn't
///   essential. A founder's or member's delete that comes before its
///   record has no scope yet and is essential until the record comes; the
///   new trigger on `scope` takes its bytes out then.
///
/// No stored record is marked and none sits in the discussion scope
/// outside the tests' builds, so the totals stand as they are.
pub(super) const REPLIES_STEP: &str = "
    ALTER TABLE community_records ADD COLUMN evidence INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE community_replies (
        id           TEXT PRIMARY KEY,
        community    TEXT NOT NULL,
        thread       TEXT NOT NULL,
        parent       TEXT,
        author       TEXT NOT NULL,
        day          INTEGER NOT NULL,
        published_ms INTEGER NOT NULL,
        standing     TEXT NOT NULL,
        part         TEXT NOT NULL,
        bytes        INTEGER NOT NULL,
        text_bytes   INTEGER NOT NULL,
        salt         TEXT,
        text         TEXT
    ) WITHOUT ROWID;
    CREATE INDEX community_replies_by_age ON community_replies (community, published_ms, id);
    CREATE INDEX community_replies_by_day ON community_replies (community, author, day);
    CREATE INDEX community_replies_by_thread ON community_replies (community, thread);
    CREATE INDEX community_replies_by_parent ON community_replies (parent)
        WHERE parent IS NOT NULL;
    CREATE INDEX community_records_evidence ON community_records (community) WHERE evidence;
    CREATE TRIGGER community_replies_gone AFTER DELETE ON community_records
        WHEN OLD.kind = 'reply'
    BEGIN
        DELETE FROM community_replies WHERE id = OLD.id;
    END;

    DROP TRIGGER community_totals_record_in;
    DROP TRIGGER community_totals_record_out;
    DROP TRIGGER community_totals_dep_in;
    DROP TRIGGER community_totals_dep_out;
    DROP TRIGGER community_totals_walk_in;
    DROP TRIGGER community_totals_walk_valid;
    DROP TRIGGER community_totals_walk_not_valid;
    DROP TRIGGER community_totals_walk_out;
    DROP TRIGGER community_totals_walk_handed;
    DROP TRIGGER community_totals_walk_not_handed;
    DROP TRIGGER community_totals_walk_in_handed;
    DROP TRIGGER community_totals_walk_out_handed;
    DROP TRIGGER community_totals_record_fixed;

    CREATE TRIGGER community_totals_record_in AFTER INSERT ON community_records
    BEGIN
        INSERT OR IGNORE INTO community_record_totals (community) VALUES (NEW.community);
        UPDATE community_record_totals
           SET records = records + NEW.bytes,
               essential = essential + CASE WHEN (NEW.id = NEW.community
            OR (NEW.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (NEW.kind = 'delete' AND NEW.scope IS NOT 'discussion')
             OR (NEW.kind = 'participation' AND NOT NEW.evidence))
            OR ((EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = NEW.id)
                 OR (NEW.kind = 'membership_voucher'
                     AND EXISTS (SELECT 1 FROM community_walk w
                                 WHERE w.id = NEW.id AND w.verdict = 'valid')))
                AND NOT EXISTS (SELECT 1 FROM community_walk w
                                WHERE w.id = NEW.id AND w.handed_over)))
                   THEN NEW.bytes ELSE 0 END
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_totals_record_out BEFORE DELETE ON community_records
    BEGIN
        UPDATE community_record_totals
           SET records = records - OLD.bytes,
               essential = essential - CASE WHEN (OLD.id = OLD.community
            OR (OLD.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (OLD.kind = 'delete' AND OLD.scope IS NOT 'discussion')
             OR (OLD.kind = 'participation' AND NOT OLD.evidence))
            OR ((EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = OLD.id)
                 OR (OLD.kind = 'membership_voucher'
                     AND EXISTS (SELECT 1 FROM community_walk w
                                 WHERE w.id = OLD.id AND w.verdict = 'valid')))
                AND NOT EXISTS (SELECT 1 FROM community_walk w
                                WHERE w.id = OLD.id AND w.handed_over)))
                   THEN OLD.bytes ELSE 0 END
         WHERE community = OLD.community;
    END;

    CREATE TRIGGER community_totals_dep_in AFTER INSERT ON community_deps
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.needs)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = NEW.needs)
           AND NOT EXISTS (SELECT 1 FROM community_deps d
                           WHERE d.needs = NEW.needs AND d.record <> NEW.record)
           AND NOT EXISTS (SELECT 1 FROM community_walk w
                           WHERE w.id = NEW.needs AND w.handed_over)
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.needs AND (x.id = x.community
                 OR (x.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion')
             OR (x.kind = 'participation' AND NOT x.evidence))
                 OR (x.kind = 'membership_voucher'
                     AND EXISTS (SELECT 1 FROM community_walk w
                                 WHERE w.id = x.id AND w.verdict = 'valid'))));
    END;
    CREATE TRIGGER community_totals_dep_out AFTER DELETE ON community_deps
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = OLD.needs)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = OLD.needs)
           AND NOT EXISTS (SELECT 1 FROM community_deps d
                           WHERE d.needs = OLD.needs)
           AND NOT EXISTS (SELECT 1 FROM community_walk w
                           WHERE w.id = OLD.needs AND w.handed_over)
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = OLD.needs AND (x.id = x.community
                 OR (x.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion')
             OR (x.kind = 'participation' AND NOT x.evidence))
                 OR (x.kind = 'membership_voucher'
                     AND EXISTS (SELECT 1 FROM community_walk w
                                 WHERE w.id = x.id AND w.verdict = 'valid'))));
    END;

    CREATE TRIGGER community_totals_walk_in AFTER INSERT ON community_walk
        WHEN NEW.verdict = 'valid' AND NOT NEW.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = NEW.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.id AND (x.id = x.community
                 OR (x.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion')
             OR (x.kind = 'participation' AND NOT x.evidence))
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;
    CREATE TRIGGER community_totals_walk_valid AFTER UPDATE OF verdict ON community_walk
        WHEN NEW.verdict = 'valid' AND OLD.verdict <> 'valid' AND NOT NEW.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = NEW.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.id AND (x.id = x.community
                 OR (x.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion')
             OR (x.kind = 'participation' AND NOT x.evidence))
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;
    CREATE TRIGGER community_totals_walk_not_valid AFTER UPDATE OF verdict ON community_walk
        WHEN OLD.verdict = 'valid' AND NEW.verdict <> 'valid' AND NOT NEW.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = NEW.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.id AND (x.id = x.community
                 OR (x.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion')
             OR (x.kind = 'participation' AND NOT x.evidence))
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;
    CREATE TRIGGER community_totals_walk_out AFTER DELETE ON community_walk
        WHEN OLD.verdict = 'valid' AND NOT OLD.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = OLD.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = OLD.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = OLD.id AND (x.id = x.community
                 OR (x.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion')
             OR (x.kind = 'participation' AND NOT x.evidence))
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;

    CREATE TRIGGER community_totals_walk_handed AFTER UPDATE OF handed_over ON community_walk
        WHEN NEW.handed_over AND NOT OLD.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = NEW.id)
           AND EXISTS (SELECT 1 FROM community_records x
                       WHERE x.id = NEW.id AND NOT (x.id = x.community
                 OR (x.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion')
             OR (x.kind = 'participation' AND NOT x.evidence)))
                         AND (EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)
                              OR (x.kind = 'membership_voucher' AND OLD.verdict = 'valid')));
    END;
    CREATE TRIGGER community_totals_walk_not_handed AFTER UPDATE OF handed_over ON community_walk
        WHEN OLD.handed_over AND NOT NEW.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = NEW.id)
           AND EXISTS (SELECT 1 FROM community_records x
                       WHERE x.id = NEW.id AND NOT (x.id = x.community
                 OR (x.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion')
             OR (x.kind = 'participation' AND NOT x.evidence)))
                         AND (EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)
                              OR (x.kind = 'membership_voucher' AND OLD.verdict = 'valid')));
    END;
    CREATE TRIGGER community_totals_walk_in_handed AFTER INSERT ON community_walk
        WHEN NEW.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = NEW.id)
           AND EXISTS (SELECT 1 FROM community_records x
                       WHERE x.id = NEW.id AND NOT (x.id = x.community
                 OR (x.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion')
             OR (x.kind = 'participation' AND NOT x.evidence)))
                         AND (EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)
                              OR (x.kind = 'membership_voucher' AND 0)));
    END;
    CREATE TRIGGER community_totals_walk_out_handed AFTER DELETE ON community_walk
        WHEN OLD.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = OLD.id)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = OLD.id)
           AND EXISTS (SELECT 1 FROM community_records x
                       WHERE x.id = OLD.id AND NOT (x.id = x.community
                 OR (x.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship_withdrawal')
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion')
             OR (x.kind = 'participation' AND NOT x.evidence)))
                         AND (EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)
                              OR (x.kind = 'membership_voucher' AND 0)));
    END;

    CREATE TRIGGER community_totals_record_fixed
        BEFORE UPDATE OF id, community, kind, bytes, evidence ON community_records
    BEGIN
        SELECT RAISE(ABORT, 'a stored community record keeps its size, kind and community');
    END;
    CREATE TRIGGER community_totals_record_scope AFTER UPDATE OF scope ON community_records
        WHEN NEW.kind = 'delete'
         AND (OLD.scope IS 'discussion') <> (NEW.scope IS 'discussion')
    BEGIN
        UPDATE community_record_totals
           SET essential = essential
               + CASE WHEN NEW.scope IS 'discussion' THEN -NEW.bytes ELSE NEW.bytes END
         WHERE community = NEW.community
           AND NOT EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = NEW.id);
    END;";

/// What a node does with a reply that passed its signature and has what
/// it's kept with ([`check`]).
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Checked {
    /// It's taken, standing on this, with this text: none if its author
    /// took it back.
    Take {
        standing: Standing,
        text: Option<ReplyText>,
    },
    /// Proof is missing: it waits for these vouchers to be here and
    /// walked, or, with none named, for its thread to be shown.
    Wait(Vec<ObjectId>),
    /// Not held, and not refused: nothing is wrong with it (6.0e).
    NotHeld(&'static str),
}

/// What a reply not held for its date says.
pub(super) const DATED_AHEAD: &str = "it's dated more than 10 minutes ahead of this node's clock";
/// What a reply not held for its author's limit says.
pub(super) const DAY_FULL: &str = "this node holds its author's replies for that day already";

/// The thread's place in the pending table's waits, for a reply whose
/// thread this node doesn't show: no record has this ID, so nothing that's
/// stored wakes the reply, and a round looks at it again.
pub(super) fn thread_wait(r: &ReplyFacts) -> ObjectId {
    ObjectId::from_bytes(*r.thread.as_bytes())
}

/// Whether this node shows the thread a reply names, or counts it:
/// it holds a placement of it that's confirmed or shown meanwhile,
/// whether or not it was withdrawn or deleted since.
fn thread_stands(tx: &Transaction, r: &ReplyFacts) -> Result<bool> {
    Ok(tx
        .prepare_cached(
            "SELECT 1 FROM community_placements
             WHERE community = ?1 AND thread = ?2 AND (confirmed OR shown) LIMIT 1",
        )?
        .query_row(
            params![r.community.to_string(), r.thread.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// The stored record `id`, as signed.
fn signed(tx: &Transaction, id: &ObjectId) -> Result<Option<String>> {
    Ok(tx
        .prepare_cached("SELECT signed FROM community_records WHERE id = ?1")?
        .query_row(params![id.to_string()], |r| r.get(0))
        .optional()?)
}

pub(super) fn parsed(signed: &str) -> Result<CommunityRecord> {
    let obj: osp_proto::SignedObject =
        serde_json::from_str(signed).context("corrupt community record")?;
    match obj.stored_payload()? {
        osp_proto::Payload::Community(record) => Ok(record),
        other => bail!("a {} isn't a community record", other.kind()),
    }
}

/// Whether `r`'s author took it back, by anything this node holds: their
/// delete of it stored, or waiting in the pending table for it to come
/// (6.0g), or a tombstone of theirs for it. Then its text is never kept,
/// whatever came beside it.
pub(super) fn taken_back(tx: &Transaction, r: &ReplyFacts) -> Result<bool> {
    let (id, author, community) = (
        r.id.to_string(),
        r.author.to_string(),
        r.community.to_string(),
    );
    if tx
        .prepare_cached(
            "SELECT 1 FROM community_records
             WHERE kind = 'delete' AND target = ?1 AND actor = ?2 AND community = ?3",
        )?
        .query_row(params![id, author, community], |_| Ok(()))
        .optional()?
        .is_some()
        || community_discussion::entombed(tx, &id, &author)?
    {
        return Ok(true);
    }
    let waiting: Vec<String> = tx
        .prepare_cached(
            "SELECT p.signed FROM community_waits w
             JOIN community_pending p ON p.id = w.waiting
             WHERE w.missing = ?1 AND p.community = ?2",
        )?
        .query_map(params![id, community], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for signed in waiting {
        let record = parsed(&signed)?;
        if record.deletes() == Some(r.id) && record.actor == r.author {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What this node holds from `author` in `community` for the UTC day
/// `day` of their signed dates, deleted ones among them: a reply and its
/// delete still took one of the day's places. All of them, and those that
/// don't stand on a member's basis, each as it was judged when it was
/// taken (6.0e).
pub(super) fn held_that_day(
    conn: &rusqlite::Connection,
    community: &CommunityId,
    author: &iroh::PublicKey,
    day: i64,
) -> Result<reply::DayHeld> {
    let (all, newcomers): (i64, i64) = conn
        .prepare_cached(
            "SELECT COUNT(*), COALESCE(SUM(standing <> 'member'), 0) FROM community_replies
             WHERE community = ?1 AND author = ?2 AND day = ?3",
        )?
        .query_row(
            params![community.to_string(), author.to_string(), day],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
    Ok(reply::DayHeld {
        all: all as usize,
        newcomers: newcomers as usize,
    })
}

/// Whether this node may take the reply `r`, with `beside` the text that
/// came with it, at `now` (the module's list). An error refuses it.
pub(super) fn check(
    tx: &Transaction,
    community: &CommunityId,
    r: &ReplyFacts,
    beside: Option<&ReplyText>,
    now: i64,
) -> Result<Checked> {
    if r.published_ms > now + reply::AHEAD_MS {
        return Ok(Checked::NotHeld(DATED_AHEAD));
    }
    // Both were here when the reply came. One that went since, while the
    // reply waited for something else, is waited for again.
    let Some(declaration) = signed(tx, &r.declaration)? else {
        return Ok(Checked::Wait(vec![r.declaration]));
    };
    ensure!(
        r.declared_by(&parsed(&declaration)?, r.declaration),
        "a reply names its author's participation in the community, dated at or before it"
    );
    if let Some(parent) = r.parent {
        let Some(above) = signed(tx, &parent)? else {
            return Ok(Checked::Wait(vec![parent]));
        };
        let above = ReplyFacts::of(parent, &parsed(&above)?)
            .context("the record it answers isn't a reply")?;
        ensure!(
            r.sits_under(&above),
            "a reply answers a reply of its own thread, dated no later than it"
        );
    }
    // A closed thread takes the replies dated before the closure, and no
    // others (6.3): read from the reply's signed date and the thread's
    // closures and reopenings, so every node holds the same ones.
    if super::community_threads::closed_at(tx, community, &r.thread, r.published_ms)? {
        return Ok(Checked::NotHeld(super::community_threads::CLOSED));
    }
    if !thread_stands(tx, r)? {
        return Ok(Checked::Wait(vec![thread_wait(r)]));
    }
    let evidence = match &r.basis {
        Some(basis) => Some(community_walk::evidence(tx, community, basis)?),
        None => None,
    };
    let standing = match &evidence {
        Some(evidence) => r.standing(evidence),
        None => Shown::As(Standing::Newcomer),
    };
    let standing = match standing {
        Shown::As(standing) => standing,
        Shown::Fails(why) => bail!("a reply's basis doesn't hold: {why}"),
        Shown::Unknown { undecided } => return Ok(Checked::Wait(undecided)),
    };
    let text = match (taken_back(tx, r)?, beside) {
        (true, _) => None,
        (false, Some(text)) => {
            r.carries(text, standing)?;
            Some(text.clone())
        }
        (false, None) => bail!("a reply came without its text"),
    };
    // The day's two counts (6.0e): by what this reply stands on, never
    // by what its author stands on now or stood on in the replies that
    // came first.
    if !held_that_day(tx, community, &r.author, r.day())?.has_place(standing) {
        return Ok(Checked::NotHeld(DAY_FULL));
    }
    Ok(Checked::Take { standing, text })
}

/// Keeps what the node decided of the stored reply `r`, whose record is
/// `bytes` long. A member's reply brings the newcomers' replies above it
/// into the members' part with it (6.0d), unless its author took it back
/// before it came. So does one `in_line`, which is stored with a member's
/// answer under it, and is in the members' part itself from the start,
/// whoever wrote it and whether or not they took it back.
#[allow(clippy::too_many_arguments)]
pub(super) fn stored(
    tx: &Transaction,
    r: &ReplyFacts,
    standing: Standing,
    text: Option<&ReplyText>,
    bytes: usize,
    opened: bool,
    own: bool,
    in_line: bool,
) -> Result<()> {
    let part = match in_line {
        true => Part::Members,
        false => Part::of(standing),
    };
    tx.prepare_cached(
        "INSERT INTO community_replies
         (id, community, thread, parent, author, day, published_ms, standing, salt, text,
          part, bytes, text_bytes, opened, own)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
    )?
    .execute(params![
        r.id.to_string(),
        r.community.to_string(),
        r.thread.to_string(),
        r.parent.map(|p| p.to_string()),
        r.author.to_string(),
        r.day(),
        r.published_ms,
        standing.as_str(),
        text.map(|t| t.salt.as_str()),
        text.map(|t| t.text.as_str()),
        part.as_str(),
        bytes as i64,
        text.map_or(0, ReplyText::bytes) as i64,
        opened,
        own,
    ])?;
    if let Some(parent) = &r.parent
        && part == Part::Members
        && (text.is_some() || in_line)
    {
        community_discussion::bring_up(tx, parent)?;
    }
    // Hers never goes, so what it answers doesn't either.
    if let (true, Some(parent)) = (own, &r.parent) {
        community_discussion::keep_above(tx, &parent.to_string())?;
    }
    Ok(())
}

/// Lets go of `community`'s declarations held as evidence that no held
/// reply names any more (6.2: "a declaration is kept while a reply naming
/// it is, and goes with the last"). Returns how many went.
///
/// A declaration comes in for a reply that's still waiting, so for its
/// first 20 minutes, the longest a record waits, nothing may name it yet
/// and it's left alone. One that goes while a later reply still waits for
/// something else is asked for again when that reply is checked.
pub(super) fn drop_unnamed_evidence(tx: &Transaction, community: &str, now: i64) -> Result<usize> {
    let unnamed: Vec<String> = tx
        .prepare_cached(
            "SELECT r.id FROM community_records r INDEXED BY community_records_evidence
             WHERE r.community = ?1 AND r.evidence AND r.received_ms <= ?2
               AND NOT EXISTS (SELECT 1 FROM community_kept_with k WHERE k.needs = r.id)",
        )?
        .query_map(
            params![community, now - super::community::PENDING_FOR_MS],
            |r| r.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    for id in &unnamed {
        super::community_budget::remove_record(tx, community, id)?;
    }
    Ok(unnamed.len())
}

/// Its author took the reply `id` back: the text and the salt go, and the
/// record stays (6.0b). A member's keeps no newcomer's reply above it with
/// the members' any more (6.0d).
pub(super) fn take_back(tx: &Connection, id: &ObjectId, author: &str) -> Result<()> {
    let above: Option<(bool, Option<String>)> = tx
        .prepare_cached(
            "UPDATE community_replies SET salt = NULL, text = NULL, text_bytes = 0
             WHERE id = ?1 AND author = ?2 RETURNING standing = 'member', parent",
        )?
        .query_row(params![id.to_string(), author], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    if let Some((true, Some(parent))) = above {
        community_discussion::bring_down(tx, &parent)?;
    }
    Ok(())
}

/// The part the held reply `id` is counted in, and the bytes its text and
/// salt take, which its author's delete frees.
pub(super) fn part_and_text(conn: &Connection, id: &ObjectId) -> Result<(Part, u64)> {
    let row: Option<(String, i64)> = conn
        .prepare_cached("SELECT part, text_bytes FROM community_replies WHERE id = ?1")?
        .query_row(params![id.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(match row {
        Some((part, text)) if part == "members" => (Part::Members, text.max(0) as u64),
        Some((_, text)) => (Part::Newcomers, text.max(0) as u64),
        None => (Part::Newcomers, 0),
    })
}

/// The text of the reply `id`, if this node holds it live.
pub(super) fn text(conn: &Connection, id: &ObjectId) -> Result<Option<ReplyText>> {
    Ok(conn
        .prepare_cached(
            "SELECT salt, text FROM community_replies
             WHERE id = ?1 AND salt IS NOT NULL AND text IS NOT NULL",
        )?
        .query_row(params![id.to_string()], |r| {
            Ok(ReplyText {
                salt: r.get(0)?,
                text: r.get(1)?,
            })
        })
        .optional()?)
}

/// A held reply, as its thread lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HeldReply {
    pub id: ObjectId,
    pub thread: String,
    pub parent: Option<ObjectId>,
    pub author: iroh::PublicKey,
    pub published_ms: i64,
    pub standing: String,
    pub text: Option<String>,
}

/// A row of `HELD_REPLY`, as the database gives it.
type HeldRow = (
    String,
    String,
    Option<String>,
    String,
    i64,
    String,
    Option<String>,
);

fn held_reply(r: &rusqlite::Row) -> rusqlite::Result<HeldRow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
    ))
}

const HELD_REPLY: &str = "id, thread, parent, author, published_ms, standing, text";

fn into_held(row: HeldRow) -> Result<HeldReply> {
    let (id, thread, parent, author, published_ms, standing, text) = row;
    Ok(HeldReply {
        id: id.parse()?,
        thread,
        parent: parent.map(|p| p.parse()).transpose()?,
        author: author.parse()?,
        published_ms,
        standing,
        text,
    })
}

impl Db {
    /// The replies this node holds in `thread` of `community`, oldest
    /// first by signed date, then by ID (6.2, "Order").
    pub(crate) fn thread_replies(
        &self,
        community: &CommunityId,
        thread: &osp_proto::community::ThreadId,
    ) -> Result<Vec<HeldReply>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {HELD_REPLY} FROM community_replies
             WHERE community = ?1 AND thread = ?2 ORDER BY published_ms, id"
        ))?;
        let rows = stmt
            .query_map(
                params![community.to_string(), thread.to_string()],
                held_reply,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(into_held).collect()
    }

    /// The held reply `id`.
    pub(crate) fn held_reply(&self, id: &ObjectId) -> Result<Option<HeldReply>> {
        let row = self
            .conn()
            .prepare_cached(&format!(
                "SELECT {HELD_REPLY} FROM community_replies WHERE id = ?1"
            ))?
            .query_row(params![id.to_string()], held_reply)
            .optional()?;
        row.map(into_held).transpose()
    }

    /// Whether this node shows `thread` of `community`, or counts it: what
    /// a reply to it needs here.
    pub(crate) fn thread_shown(
        &self,
        community: &CommunityId,
        thread: &osp_proto::community::ThreadId,
    ) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT 1 FROM community_placements
                 WHERE community = ?1 AND thread = ?2 AND (confirmed OR shown) LIMIT 1",
            )?
            .query_row(params![community.to_string(), thread.to_string()], |_| {
                Ok(())
            })
            .optional()?
            .is_some())
    }

    /// What a reply of `owner`'s signed at `now` names as its basis: as a
    /// voucher would name it if they're a recognized member, founding
    /// standing or their counted vouchers; otherwise the latest valid
    /// voucher for them; otherwise nothing, and the reply is emoji (6.2).
    /// With it, what a reply naming it stands on: a member's, a vouched
    /// newcomer's or a newcomer's, as every node will read it.
    pub(crate) fn reply_basis(
        &self,
        community: &CommunityId,
        owner: &iroh::PublicKey,
        now: i64,
    ) -> Result<(Option<osp_proto::standing::IssuerBasis>, Standing)> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        if let Some(basis) = super::community_vouching::owner_basis(&tx, community, owner, now)? {
            return Ok((Some(basis), Standing::Member));
        }
        let one: Option<String> = tx
            .prepare_cached(
                "SELECT id FROM community_walk
                 WHERE community = ?1 AND subject = ?2 AND verdict = 'valid'
                   AND published_ms < ?3 AND published_ms > ?3 - ?4
                 ORDER BY published_ms DESC, id LIMIT 1",
            )?
            .query_row(
                params![
                    community.to_string(),
                    owner.to_string(),
                    now,
                    osp_proto::standing::VOUCHER_VALID_MS
                ],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match one {
            Some(id) => (
                Some(osp_proto::standing::IssuerBasis::Vouchers {
                    vouchers: vec![id.parse()?],
                }),
                Standing::Vouched,
            ),
            None => (None, Standing::Newcomer),
        })
    }

    /// Whether `author`'s day of `published_ms` in `community` has a place
    /// here for one more reply standing on `standing` (6.0e): what the
    /// owner's node asks before it signs, with the answer the checking
    /// path gives every node.
    pub(crate) fn reply_day_has_place(
        &self,
        community: &CommunityId,
        author: &iroh::PublicKey,
        published_ms: i64,
        standing: Standing,
    ) -> Result<bool> {
        let day = published_ms.div_euclid(osp_proto::standing::DAY_MS);
        Ok(held_that_day(&self.conn(), community, author, day)?.has_place(standing))
    }

    /// Whether this node holds `id` as a reply.
    pub(crate) fn community_is_reply(&self, id: &ObjectId) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached("SELECT 1 FROM community_replies WHERE id = ?1")?
            .query_row(params![id.to_string()], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// The text of the reply `id`, to send beside it, if this node holds
    /// it live (6.0b).
    pub(crate) fn community_text_beside(&self, id: &ObjectId) -> Result<Option<ReplyText>> {
        text(&self.conn(), id)
    }

    /// Whether carrying the stored record `id` to a node that lacked it is
    /// work (ADR 0049, 6.0i; change 12). Carrying a record that no
    /// recognized member's standing is behind never is: a reply whose own
    /// basis didn't show a member, the delete of one, a declaration
    /// held as a reply's evidence, or a carried delete of a placement,
    /// which a key made for it signed (6.0g). Free identities can make
    /// any number of those, and a need made for nothing isn't a need the
    /// community has.
    /// Read from the reply's own basis, as this node judged it, never
    /// from the part of the room it's counted in.
    pub(crate) fn community_work_to_carry(&self, id: &ObjectId) -> Result<bool> {
        let work: Option<bool> = self
            .conn()
            .prepare_cached(
                "SELECT CASE
                     WHEN r.kind = 'reply' THEN COALESCE(
                         (SELECT q.standing = 'member' FROM community_replies q
                          WHERE q.id = r.id), 0)
                     WHEN r.kind = 'delete' AND r.scope IS 'discussion' THEN COALESCE(
                         (SELECT q.standing = 'member' FROM community_replies q
                          WHERE q.id = r.target), 1)
                     WHEN r.kind = 'participation' THEN 0
                     WHEN r.kind = 'delete' AND r.with_target THEN COALESCE(
                         (SELECT t.actor = r.actor FROM community_records t
                          WHERE t.id = r.target), 1)
                     ELSE 1 END
                 FROM community_records r WHERE r.id = ?1",
            )?
            .query_row(params![id.to_string()], |r| r.get(0))
            .optional()?;
        Ok(work.unwrap_or(true))
    }
}

#[cfg(test)]
pub(in crate::db) mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        SignedObject,
        community::{CommunityBody, CommunityDelete, Participation, Scope, ThreadId, thread_id},
        reply::Reply,
        standing::{IssuerBasis, MembershipVoucher, POLICY, Status},
    };
    use tempfile::TempDir;

    use super::*;
    use crate::community::Received;
    use crate::community_answers::{Carried, GetAnswer};
    use crate::db::community_placements::tests::{
        HOUR, World, at, essential_bytes, held, node, place, post, receipt, refused, served, take,
        take_placed, waiting, world, writer,
    };
    use crate::db::community_walk::tests::{key, sign_at, voucher};

    const MINUTE: i64 = 60 * 1000;
    const WALK: usize = osp_proto::standing::WALK_BATCH;

    /// Gardeners (`world`), with Bob's post "Tomatoes" placed on day 1.
    pub(in crate::db) struct Talk {
        pub(in crate::db) w: World,
        pub(in crate::db) post: SignedObject,
        pub(in crate::db) placed: SignedObject,
        pub(in crate::db) thread: ThreadId,
    }

    pub(in crate::db) fn talk() -> Talk {
        let w = world();
        let post = post(&w.bob, "Tomatoes", at(1));
        let placed = place(&w.bob, w.c, &post, writer(), None, at(1));
        let thread = thread_id(&w.c, &post.id());
        Talk {
            w,
            post,
            placed,
            thread,
        }
    }

    /// A node that subscribes to Gardeners and took Bob's placement in
    /// its first hour, so it shows the thread.
    pub(in crate::db) fn listening(t: &Talk) -> (TempDir, Db) {
        let (dir, db) = node(&t.w);
        take_placed(&db, &t.placed, &t.post, at(1) + HOUR).unwrap();
        (dir, db)
    }

    /// The node some peer's records come from.
    fn peer() -> Option<iroh::EndpointId> {
        Some(key_of_peer())
    }

    pub(in crate::db) fn key_of_peer() -> iroh::EndpointId {
        key(99).public()
    }

    pub(in crate::db) fn declare(by: &SecretKey, t: &Talk, at: i64) -> SignedObject {
        sign_at(
            by,
            Some(t.w.c),
            CommunityBody::Participation(Participation {}),
            at,
        )
    }

    /// A reply and the text that travels beside it.
    pub(in crate::db) type Said = (SignedObject, ReplyText);

    pub(in crate::db) fn say(
        by: &SecretKey,
        t: &Talk,
        under: Option<&Said>,
        declaration: &SignedObject,
        basis: Option<IssuerBasis>,
        text: &str,
        at: i64,
    ) -> Said {
        say_in(by, t, t.thread, under, declaration, basis, text, at)
    }

    #[allow(clippy::too_many_arguments)]
    fn say_in(
        by: &SecretKey,
        t: &Talk,
        thread: ThreadId,
        under: Option<&Said>,
        declaration: &SignedObject,
        basis: Option<IssuerBasis>,
        text: &str,
        at: i64,
    ) -> Said {
        let text = ReplyText::new([7; reply::SALT_BYTES], text);
        let body = CommunityBody::Reply(Reply {
            thread,
            parent: under.map(|(r, _)| r.id()),
            declaration: declaration.id(),
            basis,
            text: text.hash().unwrap(),
        });
        (sign_at(by, Some(t.w.c), body, at), text)
    }

    fn on(vouchers: &[&SignedObject]) -> Option<IssuerBasis> {
        Some(IssuerBasis::Vouchers {
            vouchers: vouchers.iter().map(|v| v.id()).collect(),
        })
    }

    fn founding() -> Option<IssuerBasis> {
        Some(IssuerBasis::Founding)
    }

    pub(in crate::db) fn take_back(by: &SecretKey, t: &Talk, said: &Said, at: i64) -> SignedObject {
        let body = CommunityBody::Delete(CommunityDelete::own(said.0.id()));
        sign_at(by, Some(t.w.c), body, at)
    }

    /// The reply comes from a peer with its text beside it.
    pub(in crate::db) fn hear(db: &Db, said: &Said, now: i64) -> Result<Received> {
        db.receive_reply(&said.0, &said.1, peer(), now, |o| o.verify())
    }

    /// Any other record comes from a peer.
    pub(in crate::db) fn from_peer(db: &Db, obj: &SignedObject, now: i64) -> Result<Received> {
        db.receive_community(obj, peer(), now, |o| o.verify())
    }

    /// A reply with its declaration, which is asked for as what it waits
    /// for.
    pub(in crate::db) fn hear_with(
        db: &Db,
        said: &Said,
        declaration: &SignedObject,
        now: i64,
    ) -> Result<Received> {
        let got = hear(db, said, now)?;
        if !held(db, declaration) && db.community_pending(&said.0.id())? {
            from_peer(db, declaration, now)?;
            if held(db, &said.0) {
                return Ok(Received::Stored { woke: 0 });
            }
        }
        Ok(got)
    }

    fn size(record: &SignedObject) -> i64 {
        serde_json::to_string(record).unwrap().len() as i64
    }

    fn stored() -> Received {
        Received::Stored { woke: 0 }
    }

    /// What the node judged the held reply to stand on.
    fn stands(db: &Db, said: &Said) -> Option<String> {
        db.conn()
            .query_row(
                "SELECT standing FROM community_replies WHERE id = ?1",
                params![said.0.id().to_string()],
                |r| r.get(0),
            )
            .optional()
            .unwrap()
    }

    fn text_of(db: &Db, said: &Said) -> Option<String> {
        db.community_text_beside(&said.0.id())
            .unwrap()
            .map(|t| t.text)
    }

    /// The IDs a peer is listed of the community's discussion, in order.
    fn discussion(db: &Db, c: &CommunityId) -> Vec<ObjectId> {
        db.community_ids(c, Scope::Discussion, 0, 10_000)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect()
    }

    const SCOPES: [Scope; 6] = [
        Scope::Discovery,
        Scope::Content,
        Scope::Discussion,
        Scope::Membership,
        Scope::Moderation,
        Scope::Administration,
    ];

    fn retry(db: &Db, c: &CommunityId, now: i64) -> usize {
        db.retry_replies(c, now, |o| o.verify()).unwrap()
    }

    /// A voucher for `subject` on its issuer's founding standing, dated
    /// `at`: one that starts or runs out in the middle of a day.
    fn voucher_at(by: &SecretKey, c: CommunityId, subject: &SecretKey, at: i64) -> SignedObject {
        let body = CommunityBody::MembershipVoucher(MembershipVoucher {
            subject: subject.public(),
            renews: None,
            issuer_basis: IssuerBasis::Founding,
            policy: POLICY,
        });
        sign_at(by, Some(c), body, at)
    }

    /// A node that shows the thread, holds `vouchers` and has walked
    /// them, with everyone's standing read at `now`.
    fn listening_with(t: &Talk, vouchers: &[&SignedObject], now: i64) -> (TempDir, Db) {
        let (dir, db) = listening(t);
        for voucher in vouchers {
            take(&db, voucher, now).unwrap();
        }
        db.walk_vouchers(&t.w.c, WALK, now).unwrap();
        db.refresh_standing(&t.w.c, now).unwrap();
        (dir, db)
    }

    /// A peer's list has the reply. As a pull does (6.0f), the node asks
    /// for it unless its author's day is full here, and puts what comes
    /// through the checking path. None if it wasn't asked for.
    fn listed(db: &Db, said: &Said, declaration: &SignedObject, now: i64) -> Option<Received> {
        let record = parsed(&serde_json::to_string(&said.0).unwrap()).unwrap();
        let r = ReplyFacts::of(said.0.id(), &record).unwrap();
        if db
            .discussion_day_full(&r.community, &r.author, r.published_ms)
            .unwrap()
        {
            return None;
        }
        Some(hear_with(db, said, declaration, now).unwrap())
    }

    /// The discussion a node lists, in an order that doesn't depend on
    /// when each reply came.
    fn sorted(db: &Db, c: &CommunityId) -> Vec<ObjectId> {
        let mut ids = discussion(db, c);
        ids.sort();
        ids
    }

    /// A round's pull and an owner's look at a thread bring a reply at
    /// once: the one's waits, and the other's is here already in that very
    /// moment. It's of both answers (`community_answers`).
    ///
    /// It's out of the pending table while it's checked again. A round that
    /// ends a pull just then doesn't take it for settled, and credits
    /// neither answer, then or once it's refused. One of Ned's is as the
    /// reply it's under comes, being dated before it. The other is once the
    /// vouchers it names are walked: Zoe and Olga are no members.
    #[test]
    fn a_reply_isnt_settled_while_its_looked_at_again() {
        let (t, now) = (talk(), at(9));
        let [ned, zoe, olga] = [50, 51, 52].map(key);
        let [ned_s, zoe_s] = [&ned, &zoe].map(|k| declare(k, &t, at(1)));
        let first = say(&zoe, &t, None, &zoe_s, None, "🔥", at(3));
        let zoes = say(&zoe, &t, None, &zoe_s, None, "🍅", at(5));
        let under = say(&ned, &t, Some(&zoes), &ned_s, None, "🌱", at(4));
        let vouchers = [&zoe, &olga].map(|by| voucher(by, t.w.c, &ned, &[], 2));
        let basis = on(&vouchers.each_ref());
        let named = say(&ned, &t, None, &ned_s, basis, "Mine too", at(4));
        for (reply, walked) in [(&under, false), (&named, true)] {
            let (_dir, db) = listening(&t);
            for voucher in &vouchers {
                take(&db, voucher, now).unwrap();
            }
            hear_with(&db, &first, &zoe_s, now).unwrap();
            let [rounds, owners] = [(); 2].map(|()| GetAnswer::new(t.w.c, key_of_peer(), now));
            let id = reply.0.id();
            let both_hear = || {
                let came = hear_with(&db, reply, &ned_s, now)?;
                let owners = db.look_for(&owners, id, false, || hear(&db, reply, now))?;
                assert_eq!(owners, Received::Had);
                Ok(came)
            };
            let came = db.look_for(&rounds, id, false, both_hear).unwrap();
            assert!(matches!(came, Received::Waiting { .. }), "{came:?}");
            for answer in [rounds, owners] {
                let carried = Carried {
                    bytes: 1,
                    author: key(1).public(),
                    at_ms: now,
                };
                db.answers().carried(&answer, &first.0.id(), carried);
            }

            let round_ends = || {
                let waits = |id: &ObjectId| db.community_pending(id);
                db.answers().look_again(waits).unwrap();
                db.answers().settled(now)
            };
            let looked = std::cell::Cell::new(false);
            let verify = |o: &SignedObject| {
                if o.id() == reply.0.id() {
                    assert!(!db.community_pending(&o.id()).unwrap());
                    assert_eq!(round_ends(), [], "walked: {walked}");
                    looked.set(true);
                }
                o.verify()
            };
            if walked {
                db.walk_vouchers(&t.w.c, WALK, now).unwrap();
                db.retry_replies(&t.w.c, now, verify).unwrap();
            } else {
                db.receive_reply(&zoes.0, &zoes.1, peer(), now, verify)
                    .unwrap();
            }
            assert!(looked.get() && !held(&db, &reply.0), "walked: {walked}");
            assert!(!db.community_pending(&reply.0.id()).unwrap());
            assert_eq!(round_ends(), [], "refused, walked: {walked}");
        }
    }

    /// Kim, a founding member, answers Bob's post. Her reply names her
    /// declaration, which a node takes from a peer only as what a reply
    /// waiting here names: nobody's declaration comes in otherwise. The
    /// reply is held with its text and served; the declaration is served
    /// by its ID and listed in no scope; and nothing of it is essential.
    /// Text that isn't what the reply commits to is refused, and so is a
    /// reply with no text, one that names another's declaration, and one
    /// dated before its declaration.
    #[test]
    fn a_reply_is_taken_with_its_text_and_its_authors_declaration() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let c = t.w.c;
        let before = essential_bytes(&db, &c);
        let declared = declare(&t.w.kim, &t, at(1));
        let said = say(
            &t.w.kim,
            &t,
            None,
            &declared,
            founding(),
            "Lovely tomatoes",
            at(1) + 2 * HOUR,
        );
        let now = at(1) + 3 * HOUR;

        refused(
            from_peer(&db, &declared, now),
            "kept only from its node's owner",
        );
        refused(take(&db, &said.0, now), "came without its text");
        assert_eq!(
            hear(&db, &said, now).unwrap(),
            Received::Waiting {
                missing: vec![declared.id()]
            }
        );
        assert_eq!(
            from_peer(&db, &declared, now).unwrap(),
            Received::Stored { woke: 1 }
        );
        assert!(held(&db, &said.0) && held(&db, &declared));
        assert_eq!(text_of(&db, &said).as_deref(), Some("Lovely tomatoes"));
        assert_eq!(stands(&db, &said).as_deref(), Some("member"));

        assert!(served(&db, &c, &said.0) && served(&db, &c, &declared));
        assert_eq!(discussion(&db, &c), vec![said.0.id()]);
        for scope in SCOPES {
            let listed = db.community_ids(&c, scope, 0, 10_000).unwrap();
            assert!(listed.iter().all(|r| r.id != declared.id()), "{scope:?}");
        }
        assert_eq!(essential_bytes(&db, &c), before);
        assert_eq!(waiting(&db), 0);

        let later = at(1) + 4 * HOUR;
        let (second, _) = say(
            &t.w.kim,
            &t,
            None,
            &declared,
            founding(),
            "Beans too",
            later,
        );
        let other = ReplyText::new([7; reply::SALT_BYTES], "Buy my seeds");
        refused(
            db.receive_reply(&second, &other, peer(), later, |o| o.verify()),
            "isn't the text it commits to",
        );
        let jo_s = declare(&t.w.jo, &t, at(1));
        let borrowed = say(&t.w.jo, &t, None, &declared, founding(), "Me too", later);
        refused(
            hear(&db, &borrowed, later),
            "names its author's participation",
        );
        let early = say(&t.w.jo, &t, None, &jo_s, founding(), "First!", at(1) - HOUR);
        hear(&db, &early, later).unwrap();
        from_peer(&db, &jo_s, later).unwrap();
        assert!(!held(&db, &early.0) && waiting(&db) == 0);
        refused(hear(&db, &early, later), "names its author's participation");
    }

    /// Jimmy only subscribes. With no basis his reply carries emoji and
    /// nothing else. A voucher from Alice's node opens text for him, ten
    /// a day in the newcomers' part; Alice's and Bob's together show a
    /// member. The reply waits while a voucher it names isn't here, and
    /// while it's here and not yet walked, and is taken when the walk has
    /// decided. A basis that fails with everything known is refused: a
    /// voucher for someone else, or one dated after the reply.
    #[test]
    fn what_a_reply_may_carry_is_read_from_its_basis() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, jimmy) = (t.w.c, &t.w.jimmy);
        let declared = declare(jimmy, &t, at(1));
        let day = at(3);

        let sprout = say(jimmy, &t, None, &declared, None, "🌱 👍🏽", day);
        assert_eq!(hear_with(&db, &sprout, &declared, day).unwrap(), stored());
        assert_eq!(stands(&db, &sprout).as_deref(), Some("newcomer"));
        let word = say(jimmy, &t, None, &declared, None, "🌱 nice", day);
        refused(hear(&db, &word, day), "carries emoji and nothing else");
        let spaces = say(jimmy, &t, None, &declared, None, " \n ", day);
        refused(hear(&db, &spaces, day), "carries emoji and nothing else");

        // One voucher: the reply waits for it, then for its walk.
        let by_alice = voucher(&t.w.alice, c, jimmy, &[], 2);
        let text = say(
            jimmy,
            &t,
            None,
            &declared,
            on(&[&by_alice]),
            "Mine are late",
            day,
        );
        assert_eq!(
            hear(&db, &text, day).unwrap(),
            Received::Waiting {
                missing: vec![by_alice.id()]
            }
        );
        take(&db, &by_alice, day).unwrap();
        assert!(held(&db, &by_alice) && !held(&db, &text.0));
        assert!(db.community_pending(&text.0.id()).unwrap());
        assert_eq!(retry(&db, &c, day), 0, "not walked yet");
        db.walk_vouchers(&c, WALK, day).unwrap();
        assert_eq!(retry(&db, &c, day), 1);
        assert_eq!(stands(&db, &text).as_deref(), Some("vouched"));
        assert_eq!(text_of(&db, &text).as_deref(), Some("Mine are late"));

        // Two issuers: a recognized member.
        let by_bob = voucher(&t.w.bob, c, jimmy, &[], 2);
        take(&db, &by_bob, day).unwrap();
        db.walk_vouchers(&c, WALK, day).unwrap();
        let both = say(
            jimmy,
            &t,
            None,
            &declared,
            on(&[&by_alice, &by_bob]),
            "Thanks, both",
            day,
        );
        assert_eq!(hear(&db, &both, day).unwrap(), stored());
        assert_eq!(stands(&db, &both).as_deref(), Some("member"));

        // What fails with everything known.
        let for_kim = voucher(&t.w.alice, c, &t.w.kim, &[], 2);
        take(&db, &for_kim, day).unwrap();
        db.walk_vouchers(&c, WALK, day).unwrap();
        let hers = say(jimmy, &t, None, &declared, on(&[&for_kim]), "Not mine", day);
        refused(hear(&db, &hers, day), "basis doesn't hold");
        let before = say(
            jimmy,
            &t,
            None,
            &declared,
            on(&[&by_alice]),
            "Too soon",
            at(2) - HOUR,
        );
        refused(hear(&db, &before, day), "basis doesn't hold");
        assert_eq!(waiting(&db), 0);
    }

    /// A reply is judged at its own signed date, and stays judged (6.2).
    /// Jimmy's reply of day 10 names Alice's voucher of day 2, which runs
    /// out on day 32. A node that holds the voucher takes the reply on
    /// day 50 as it would have on day 10. Past its 60 days the voucher
    /// stays for the reply, handed over and not essential, and the reply
    /// and what it stood on are as they were.
    #[test]
    fn a_reply_signed_while_its_voucher_was_valid_is_taken_after_it_expired() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, jimmy) = (t.w.c, &t.w.jimmy);
        let declared = declare(jimmy, &t, at(1));
        let by_alice = voucher(&t.w.alice, c, jimmy, &[], 2);
        take(&db, &by_alice, at(2)).unwrap();
        db.walk_vouchers(&c, WALK, at(2)).unwrap();
        let founding_only = essential_bytes(&db, &c) - size(&by_alice);

        let said = say(
            jimmy,
            &t,
            None,
            &declared,
            on(&[&by_alice]),
            "Mine are late",
            at(10),
        );
        assert_eq!(hear_with(&db, &said, &declared, at(50)).unwrap(), stored());
        assert_eq!(stands(&db, &said).as_deref(), Some("vouched"));

        db.walk_vouchers(&c, WALK, at(70)).unwrap();
        assert!(held(&db, &by_alice) && held(&db, &said.0));
        assert!(served(&db, &c, &by_alice) && served(&db, &c, &said.0));
        assert_eq!(essential_bytes(&db, &c), founding_only);
        assert_eq!(text_of(&db, &said).as_deref(), Some("Mine are late"));

        // And a new reply that names it now is judged at its own date:
        // the voucher ran out on day 32.
        let stale = say(
            jimmy,
            &t,
            None,
            &declared,
            on(&[&by_alice]),
            "Still here",
            at(69),
        );
        refused(hear(&db, &stale, at(70)), "basis doesn't hold");
    }
    /// The maintainer's second question for 6.2 (2026-12-26): a reply
    /// that names a voucher past its 60 days.
    ///
    /// Jimmy's reply of day 10 names Alice's voucher of day 2. Kim's node
    /// has held both since then: on day 70 the voucher is handed over,
    /// the reply is as it was, and Jo's new reaction under it is taken.
    ///
    /// Another node subscribes on day 70. It's offered Jo's reaction,
    /// asks for Jimmy's reply above it, and for the voucher that names.
    /// The voucher is past the 60 days a node takes vouchers in for, and
    /// what would prove it is no longer kept anywhere, so it isn't taken
    /// in. Jimmy's reply is unknown there: it waits its 20 minutes and is
    /// passed, not refused, and Jo's reaction under it with it. Nothing
    /// stays behind, and the same reply offered again is looked at again.
    /// A reaction on the post itself is taken there as anywhere.
    #[test]
    fn a_reply_naming_a_voucher_past_its_60_days_is_unknown_where_the_voucher_isnt_held() {
        let t = talk();
        let (c, jimmy, jo) = (t.w.c, &t.w.jimmy, &t.w.jo);
        let declared = declare(jimmy, &t, at(1));
        let by_alice = voucher(&t.w.alice, c, jimmy, &[], 2);
        let old = say(
            jimmy,
            &t,
            None,
            &declared,
            on(&[&by_alice]),
            "Mine are late",
            at(10),
        );
        let jo_s = declare(jo, &t, at(1));
        let under = say(jo, &t, Some(&old), &jo_s, None, "👍", at(69));
        let beside = say(jo, &t, None, &jo_s, None, "🍅", at(69));
        let now = at(70);

        let (_d1, early) = listening(&t);
        take(&early, &by_alice, at(2)).unwrap();
        early.walk_vouchers(&c, WALK, at(2)).unwrap();
        assert_eq!(
            hear_with(&early, &old, &declared, at(10)).unwrap(),
            stored()
        );
        early.walk_vouchers(&c, WALK, now).unwrap();
        assert_eq!(hear_with(&early, &under, &jo_s, now).unwrap(), stored());
        for r in [&by_alice, &old.0, &under.0] {
            assert!(held(&early, r) && served(&early, &c, r));
        }

        // The node that subscribes on day 70 goes by the placement's
        // receipts, and shows the thread.
        let (_d2, late) = node(&t.w);
        take_placed(&late, &t.placed, &t.post, now).unwrap();
        for witness in [&t.w.kim, jo] {
            take(
                &late,
                &receipt(witness, c, &t.placed, at(1) + 2 * HOUR),
                now,
            )
            .unwrap();
        }
        assert!(held(&late, &t.placed));

        assert_eq!(
            hear(&late, &under, now).unwrap(),
            Received::Waiting {
                missing: vec![old.0.id(), jo_s.id()]
            }
        );
        from_peer(&late, &jo_s, now).unwrap();
        assert_eq!(
            hear(&late, &old, now).unwrap(),
            Received::Waiting {
                missing: vec![declared.id(), by_alice.id()]
            }
        );
        from_peer(&late, &declared, now).unwrap();
        assert_eq!(
            from_peer(&late, &by_alice, now).unwrap(),
            Received::Unneeded
        );
        assert_eq!(retry(&late, &c, now), 0);
        assert!(!held(&late, &old.0) && !held(&late, &under.0));
        assert_eq!(hear(&late, &beside, now).unwrap(), stored());

        // Passed after 20 minutes, with nothing refused and nothing left.
        let after = now + 21 * MINUTE;
        assert_eq!(late.expire_community_pending(after).unwrap(), 2);
        assert_eq!(retry(&late, &c, after), 0);
        assert!(held(&late, &jo_s) && !held(&late, &declared));
        assert_eq!(discussion(&late, &c), vec![beside.0.id()]);
        assert!(matches!(
            hear(&late, &old, after).unwrap(),
            Received::Waiting { .. }
        ));
    }

    /// Kim takes her reply back. Every node that holds it drops the text
    /// and the salt and keeps the record, which is still served, with her
    /// delete as what travels beside it. The delete is discussion's, and
    /// nothing essential. A node that's given the delete and the record,
    /// in that order and with no text, holds the same thread (6.0b). And
    /// a node that had the delete first, a member's kept at once or a
    /// newcomer's waiting for its record, never keeps the text a peer
    /// that's out of date sends beside the record (6.0g).
    #[test]
    fn a_deleted_reply_keeps_its_record_and_none_of_its_text() {
        let t = talk();
        let (c, kim, jimmy) = (t.w.c, &t.w.kim, &t.w.jimmy);
        let (kim_s, jimmy_s) = (declare(kim, &t, at(1)), declare(jimmy, &t, at(1)));
        let said = say(kim, &t, None, &kim_s, founding(), "Lovely tomatoes", at(2));
        let sprout = say(jimmy, &t, Some(&said), &jimmy_s, None, "🌱", at(2) + HOUR);
        let gone = take_back(kim, &t, &said, at(3));
        let unsprouted = take_back(jimmy, &t, &sprout, at(3));
        let now = at(3) + HOUR;
        let texts_left = |db: &Db| -> i64 {
            db.conn()
                .query_row(
                    "SELECT (SELECT COUNT(*) FROM community_replies
                             WHERE salt IS NOT NULL OR text IS NOT NULL)
                          + (SELECT COUNT(*) FROM community_pending WHERE beside IS NOT NULL)",
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };

        // The node that held them live.
        let (_d1, db) = listening(&t);
        let before = essential_bytes(&db, &c);
        hear_with(&db, &said, &kim_s, at(2) + 2 * HOUR).unwrap();
        hear_with(&db, &sprout, &jimmy_s, at(2) + 2 * HOUR).unwrap();
        assert_eq!(texts_left(&db), 2);
        refused(
            from_peer(&db, &take_back(&t.w.mallory, &t, &said, at(3)), now),
            "",
        );
        assert_eq!(text_of(&db, &said).as_deref(), Some("Lovely tomatoes"));
        for delete in [&gone, &unsprouted] {
            assert_eq!(from_peer(&db, delete, now).unwrap(), stored());
        }
        assert_eq!(texts_left(&db), 0);
        assert_eq!(essential_bytes(&db, &c), before);
        let beside = db.community_delete_beside(&c, &said.0.id()).unwrap();
        assert_eq!(beside.map(|d| d.id()), Some(gone.id()));

        // A node that's given each delete, then its record with no text.
        let (_d2, new) = listening(&t);
        let before = essential_bytes(&new, &c);
        assert_eq!(from_peer(&new, &gone, now).unwrap(), stored());
        assert_eq!(
            from_peer(&new, &said.0, now).unwrap(),
            Received::Waiting {
                missing: vec![kim_s.id()]
            }
        );
        from_peer(&new, &kim_s, now).unwrap();
        assert!(matches!(
            from_peer(&new, &unsprouted, now).unwrap(),
            Received::Waiting { .. }
        ));
        from_peer(&new, &sprout.0, now).unwrap();
        from_peer(&new, &jimmy_s, now).unwrap();

        // A node that had the deletes first, and a peer that sends the
        // text all the same.
        let (_d3, behind) = listening(&t);
        from_peer(&behind, &gone, now).unwrap();
        from_peer(&behind, &unsprouted, now).unwrap();
        hear_with(&behind, &said, &kim_s, now).unwrap();
        hear_with(&behind, &sprout, &jimmy_s, now).unwrap();

        let thread = discussion(&db, &c);
        assert_eq!(thread.len(), 4);
        for node in [&db, &new, &behind] {
            let mut theirs = discussion(node, &c);
            theirs.sort();
            let mut ours = thread.clone();
            ours.sort();
            assert_eq!(theirs, ours);
            assert!(held(node, &said.0) && held(node, &sprout.0));
            assert!(served(node, &c, &said.0) && served(node, &c, &sprout.0));
            assert_eq!(text_of(node, &said), None);
            assert_eq!(text_of(node, &sprout), None);
            assert_eq!(texts_left(node), 0);
            assert_eq!(waiting(node), 0);
        }
        assert_eq!(essential_bytes(&new, &c), before);
    }

    /// 6.0e: ten replies a day from anyone but a recognized member, a
    /// hundred from a member, by the reply's signed date and counted from
    /// the replies the node holds. The next isn't held and isn't refused:
    /// offered again it's looked at again, and it waits nowhere. Taking
    /// one back frees no place. A reply dated more than 10 minutes ahead
    /// of the node's clock isn't taken either, so tomorrow's allowance
    /// isn't spent today.
    #[test]
    fn a_days_limit_is_counted_from_the_replies_a_node_holds() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, jimmy) = (t.w.c, &t.w.kim, &t.w.jimmy);
        let (kim_s, jimmy_s) = (declare(kim, &t, at(1)), declare(jimmy, &t, at(1)));
        let now = at(3) + 12 * HOUR;
        let emoji = |n: usize, at: i64| say(jimmy, &t, None, &jimmy_s, None, &"🌱".repeat(n), at);

        let ten: Vec<Said> = (1..=10).map(|n| emoji(n, at(3) + n as i64)).collect();
        for said in &ten {
            assert_eq!(hear_with(&db, said, &jimmy_s, now).unwrap(), stored());
        }
        let eleventh = emoji(11, at(3) + 11);
        for _ in 0..2 {
            assert_eq!(
                hear(&db, &eleventh, now).unwrap(),
                Received::NotHeld { why: DAY_FULL }
            );
        }
        from_peer(&db, &take_back(jimmy, &t, &ten[0], now), now).unwrap();
        assert_eq!(
            hear(&db, &eleventh, now).unwrap(),
            Received::NotHeld { why: DAY_FULL }
        );
        assert_eq!(hear(&db, &emoji(12, at(2)), now).unwrap(), stored());

        let next = at(4) + 12 * HOUR;
        let ahead = emoji(13, next + 11 * MINUTE);
        assert_eq!(
            hear(&db, &ahead, next).unwrap(),
            Received::NotHeld { why: DATED_AHEAD }
        );
        assert_eq!(
            hear(&db, &emoji(14, next + 9 * MINUTE), next).unwrap(),
            stored()
        );
        assert_eq!(hear(&db, &ahead, next + 2 * MINUTE).unwrap(), stored());
        assert_eq!(waiting(&db), 0);

        let word = |n: usize| {
            say(
                kim,
                &t,
                None,
                &kim_s,
                founding(),
                &format!("Row {n}"),
                at(3) + n as i64,
            )
        };
        for n in 1..=100 {
            assert_eq!(hear_with(&db, &word(n), &kim_s, now).unwrap(), stored());
        }
        assert_eq!(
            hear(&db, &word(101), now).unwrap(),
            Received::NotHeld { why: DAY_FULL }
        );
        assert_eq!(discussion(&db, &c).len(), 10 + 1 + 1 + 2 + 100);
    }

    /// What becomes of a reply a round looks at again is in the node's
    /// log, as what becomes of one a new record wakes is (found by the
    /// exploratory round of stage 6.5: the judge of "a reply offered is a
    /// reply taken" reads the log, and a joining node's said "waiting"
    /// of 1,787 replies and nothing after).
    ///
    /// The node shows the thread and holds Alice's voucher for Jimmy,
    /// not walked yet. Two replies of his come and wait for its verdict,
    /// and nine emoji of his day are stored as they come. The round has
    /// nothing to look at until the walk decides; then it stores one
    /// reply, and the other is the day's eleventh, not held.
    ///
    /// Two days on a third reply of his comes, naming Bob's voucher too,
    /// which isn't walked yet. The placement was never confirmed here and
    /// its 72 hours run out. The walk decides, the round looks, and the
    /// reply waits on, for its thread: logged as still waiting, with when
    /// it first came.
    #[test]
    fn a_round_logs_what_becomes_of_each_reply_it_looks_at_again() {
        use crate::standing_events::{CameAs, StandingEvent};
        use osp_proto::standing::{MembershipVoucher, POLICY};
        let t = talk();
        let (_dir, db) = node(&t.w);
        db.standing_log().set(true);
        let (c, jimmy) = (t.w.c, &t.w.jimmy);
        let declared = declare(jimmy, &t, at(1));
        let vouch = |by: &SecretKey, at: i64| {
            let body = CommunityBody::MembershipVoucher(MembershipVoucher {
                subject: jimmy.public(),
                renews: None,
                issuer_basis: IssuerBasis::Founding,
                policy: POLICY,
            });
            sign_at(by, Some(c), body, at)
        };
        let by_alice = vouch(&t.w.alice, at(1));
        let day = at(1) + 2 * HOUR;
        let first = say(jimmy, &t, None, &declared, on(&[&by_alice]), "One", day);
        let second = say(jimmy, &t, None, &declared, on(&[&by_alice]), "Two", day + 1);
        let retried = |db: &Db| -> Vec<(ObjectId, CameAs, i64, i64)> {
            db.standing_log()
                .take()
                .into_iter()
                .filter_map(|l| match l.event {
                    StandingEvent::Retried {
                        id,
                        from,
                        arrived_ms,
                        came_as,
                        at_ms,
                        ..
                    } => {
                        assert_eq!(from, peer());
                        Some((id, came_as, arrived_ms, at_ms))
                    }
                    _ => None,
                })
                .collect()
        };

        // The thread is shown and the voucher is here, not walked: both
        // replies wait for its verdict, and his emoji are stored.
        let came = day + MINUTE;
        take_placed(&db, &t.placed, &t.post, came).unwrap();
        take(&db, &by_alice, came).unwrap();
        hear_with(&db, &first, &declared, came).unwrap();
        hear(&db, &second, came + 1).unwrap();
        for said in [&first, &second] {
            assert!(db.community_pending(&said.0.id()).unwrap());
        }
        for n in 1..=9 {
            let emoji = say(jimmy, &t, None, &declared, None, &"🌱".repeat(n), day + 2);
            assert_eq!(hear(&db, &emoji, came).unwrap(), stored());
        }
        assert_eq!(retry(&db, &c, came), 0);
        assert_eq!(retried(&db), [], "nothing to look at yet");

        // The walk decides. The round looks at both: one is stored, the
        // day's tenth; the other is its eleventh.
        db.walk_vouchers(&c, WALK, came).unwrap();
        let looked = came + 3 * MINUTE;
        assert_eq!(retry(&db, &c, looked), 1);
        let mut lines = retried(&db);
        lines.sort_by_key(|(_, came_as, ..)| !matches!(came_as, CameAs::Stored { .. }));
        assert_eq!(lines.len(), 2, "{lines:?}");
        let (kept, not_held) = (&lines[0], &lines[1]);
        assert_eq!((&kept.1, kept.3), (&CameAs::Stored { woke: 0 }, looked));
        assert_eq!((&not_held.1, not_held.3), (&CameAs::NotHeld, looked));
        let whose = |id: &ObjectId| {
            [(&first, came), (&second, came + 1)]
                .into_iter()
                .find(|(said, _)| said.0.id() == *id)
                .map(|(_, arrived)| arrived)
        };
        assert_eq!(whose(&kept.0), Some(kept.2));
        assert_eq!(whose(&not_held.0), Some(not_held.2));
        assert_ne!(kept.0, not_held.0);
        assert_eq!(waiting(&db), 0);

        // Two days on: a third names Bob's voucher too, here and not
        // walked. It waits for that verdict.
        let by_bob = vouch(&t.w.bob, at(3));
        let later = at(3) + 2 * HOUR;
        let both = on(&[&by_alice, &by_bob]);
        let third = say(jimmy, &t, None, &declared, both, "Three", later);
        take(&db, &by_bob, later).unwrap();
        hear(&db, &third, later + MINUTE).unwrap();
        assert!(db.community_pending(&third.0.id()).unwrap());
        assert_eq!(retried(&db), []);

        // The placement's 72 hours run out, unconfirmed: the thread isn't
        // shown. The walk decides, the round looks, and the reply waits
        // on: a line that says so, and it is still in the table.
        let over = at(4) + MINUTE;
        assert_eq!(db.placements_round(&c, over).unwrap().unshown, 1);
        db.walk_vouchers(&c, WALK, over).unwrap();
        assert_eq!(retry(&db, &c, over), 0);
        assert_eq!(
            retried(&db),
            [(third.0.id(), CameAs::Waiting, later + MINUTE, over)]
        );
        assert!(db.community_pending(&third.0.id()).unwrap());
    }

    /// 6.0e as decided on 2026-12-29, after the exploratory round found
    /// two nodes that joined late without four replies every other node
    /// held. A day has two counts: a hundred replies in all, and of them
    /// ten that don't stand on a member's basis. Each reply is counted by
    /// its own basis at its own date, so a day signed within both is
    /// held whole whatever order it comes in.
    ///
    /// Jimmy has Alice's voucher from day 2. On day 3 he writes ten
    /// replies in the morning as a vouched newcomer; Bob's node vouches
    /// for him at noon, and he writes twelve more as a member. Kim
    /// answers the last of the morning's, and he answers her. Four nodes
    /// are listed the day in four orders, and asked as a pull asks: the
    /// order it was signed in; the afternoon first, then the answers,
    /// which wait for what they're under, then the morning backwards;
    /// the deepest first; and all of it mixed. Each holds all 24 replies,
    /// judged the same, with nothing left waiting.
    #[test]
    fn a_day_in_which_its_author_becomes_a_member_is_held_whole_in_any_order() {
        let t = talk();
        let (c, jimmy, kim) = (t.w.c, &t.w.jimmy, &t.w.kim);
        let (jimmy_s, kim_s) = (declare(jimmy, &t, at(1)), declare(kim, &t, at(1)));
        let by_alice = voucher(&t.w.alice, c, jimmy, &[], 2);
        let noon = at(3) + 12 * HOUR;
        let by_bob = voucher_at(&t.w.bob, c, jimmy, noon);
        let morning: Vec<Said> = (1..=10)
            .map(|n| {
                let (text, at) = (format!("Morning {n}"), at(3) + n * MINUTE);
                say(jimmy, &t, None, &jimmy_s, on(&[&by_alice]), &text, at)
            })
            .collect();
        let member = on(&[&by_alice, &by_bob]);
        let afternoon: Vec<Said> = (1..=12)
            .map(|n| {
                let (text, at) = (format!("Afternoon {n}"), noon + n * MINUTE);
                say(jimmy, &t, None, &jimmy_s, member.clone(), &text, at)
            })
            .collect();
        let hers = say(
            kim,
            &t,
            Some(&morning[9]),
            &kim_s,
            founding(),
            "Mine too",
            noon + HOUR,
        );
        let back = say(
            jimmy,
            &t,
            Some(&hers),
            &jimmy_s,
            member.clone(),
            "Good",
            noon + 2 * HOUR,
        );
        let now = at(4);

        /// Replies as a list offers them, each with its author's
        /// declaration.
        type Offer<'a> = (&'a Said, &'a SignedObject);
        fn offers<'a>(said: &'a [Said], declaration: &'a SignedObject) -> Vec<Offer<'a>> {
            said.iter().map(|s| (s, declaration)).collect()
        }
        fn backwards<'a>(said: &'a [Said], declaration: &'a SignedObject) -> Vec<Offer<'a>> {
            said.iter().rev().map(|s| (s, declaration)).collect()
        }
        let (hers_, back_): (Offer, Offer) = ((&hers, &kim_s), (&back, &jimmy_s));
        let as_signed = [
            offers(&morning, &jimmy_s),
            offers(&afternoon, &jimmy_s),
            vec![hers_, back_],
        ]
        .concat();
        let members_first = [
            offers(&afternoon, &jimmy_s),
            vec![back_, hers_],
            backwards(&morning, &jimmy_s),
        ]
        .concat();
        let deepest_first = [
            vec![back_, hers_],
            backwards(&morning, &jimmy_s),
            backwards(&afternoon, &jimmy_s),
        ]
        .concat();
        let mixed = [
            offers(&afternoon[..6], &jimmy_s),
            offers(&morning[..5], &jimmy_s),
            vec![back_],
            backwards(&afternoon[6..], &jimmy_s),
            vec![hers_],
            backwards(&morning[5..], &jimmy_s),
        ]
        .concat();

        let mut nodes = Vec::new();
        for order in [as_signed, members_first, deepest_first, mixed] {
            assert_eq!(order.len(), 24);
            let (dir, db) = listening_with(&t, &[&by_alice, &by_bob], now);
            for (said, declaration) in order {
                let got = listed(&db, said, declaration, now);
                assert!(got.is_some(), "passed by in a list: {:?}", said.1.text);
            }
            for said in &morning {
                assert_eq!(stands(&db, said).as_deref(), Some("vouched"));
            }
            for said in afternoon.iter().chain([&hers, &back]) {
                assert_eq!(stands(&db, said).as_deref(), Some("member"));
            }
            assert_eq!(text_of(&db, &back).as_deref(), Some("Good"));
            assert_eq!(waiting(&db), 0);
            assert!(!db.discussion_day_full(&c, &jimmy.public(), noon).unwrap());
            nodes.push((dir, db));
        }
        let whole = sorted(&nodes[0].1, &c);
        assert_eq!(whole.len(), 24);
        for (_, db) in &nodes[1..] {
            assert_eq!(sorted(db, &c), whole);
        }
    }

    /// Becoming a member starts neither of the day's counts over (6.0e).
    /// Jimmy writes ten replies as a vouched newcomer in the morning and
    /// ninety as a member from noon: a hundred, held by a node that's
    /// given the morning first and by one that's given the afternoon
    /// first. On both, an eleventh of the morning's has no place, nor an
    /// emoji with no basis, nor a ninety-first of the afternoon's; each
    /// is not held and not refused, offered again it's looked at again,
    /// and nothing waits.
    ///
    /// A node that holds the morning's ten and fifty of the afternoon's
    /// still has no place for an eleventh that isn't a member's, with
    /// forty places free, and takes the fifty-first. The next day both
    /// counts start again.
    #[test]
    fn becoming_a_member_starts_neither_of_a_days_counts_over() {
        let t = talk();
        let (c, jimmy) = (t.w.c, &t.w.jimmy);
        let jimmy_s = declare(jimmy, &t, at(1));
        let by_alice = voucher(&t.w.alice, c, jimmy, &[], 2);
        let noon = at(3) + 12 * HOUR;
        let by_bob = voucher_at(&t.w.bob, c, jimmy, noon);
        let vouched =
            |text: &str, at: i64| say(jimmy, &t, None, &jimmy_s, on(&[&by_alice]), text, at);
        let member = |text: &str, at: i64| {
            let basis = on(&[&by_alice, &by_bob]);
            say(jimmy, &t, None, &jimmy_s, basis, text, at)
        };
        let morning: Vec<Said> = (1..=10)
            .map(|n| vouched(&format!("Morning {n}"), at(3) + n * MINUTE))
            .collect();
        let afternoon: Vec<Said> = (1..=90)
            .map(|n| member(&format!("Afternoon {n}"), noon + n * MINUTE))
            .collect();
        let eleventh = vouched("Morning 11", at(3) + 11 * MINUTE);
        let emoji = say(jimmy, &t, None, &jimmy_s, None, "🌱", noon + 3 * HOUR);
        let ninety_first = member("Afternoon 91", noon + 91 * MINUTE);
        let now = at(4) - HOUR;
        let not_held = |db: &Db, said: &Said| {
            for _ in 0..2 {
                assert_eq!(
                    hear(db, said, now).unwrap(),
                    Received::NotHeld { why: DAY_FULL },
                    "{:?}",
                    said.1.text
                );
            }
        };

        let (_d1, first) = listening_with(&t, &[&by_alice, &by_bob], now);
        for said in morning.iter().chain(&afternoon) {
            assert_eq!(hear_with(&first, said, &jimmy_s, now).unwrap(), stored());
        }
        let (_d2, second) = listening_with(&t, &[&by_alice, &by_bob], now);
        for said in afternoon.iter().chain(&morning) {
            assert_eq!(hear_with(&second, said, &jimmy_s, now).unwrap(), stored());
        }
        for db in [&first, &second] {
            for over in [&eleventh, &emoji, &ninety_first] {
                not_held(db, over);
                assert_eq!(listed(db, over, &jimmy_s, now), None);
            }
            assert!(db.discussion_day_full(&c, &jimmy.public(), noon).unwrap());
            assert_eq!(discussion(db, &c).len(), 100);
            assert_eq!(waiting(db), 0);
        }
        assert_eq!(sorted(&first, &c), sorted(&second, &c));

        let (_d3, part) = listening_with(&t, &[&by_alice, &by_bob], now);
        for said in morning.iter().chain(&afternoon[..50]) {
            assert_eq!(hear_with(&part, said, &jimmy_s, now).unwrap(), stored());
        }
        not_held(&part, &eleventh);
        not_held(&part, &emoji);
        // A list's entry doesn't say what a reply stands on, and a
        // member's still has a place: it's asked for.
        assert!(!part.discussion_day_full(&c, &jimmy.public(), noon).unwrap());
        assert_eq!(listed(&part, &afternoon[50], &jimmy_s, now), Some(stored()));
        assert_eq!(discussion(&part, &c).len(), 61);

        let tomorrow = at(4) + HOUR;
        for db in [&first, &part] {
            let said = vouched("Tomorrow", at(4) + MINUTE);
            assert_eq!(listed(db, &said, &jimmy_s, tomorrow), Some(stored()));
            assert_eq!(waiting(db), 0);
        }
    }

    /// A member who lapses during a day has one day, not two (6.0e).
    /// Alice's voucher for Jimmy runs out at noon of day 32 and Bob's
    /// runs on: Jimmy writes ninety replies that morning as a member and
    /// ten in the afternoon on Bob's voucher alone. A node that's given
    /// them as signed and one given the afternoon first hold the same
    /// hundred. An eleventh of the afternoon's has no place on either,
    /// and nor has a ninety-first of the morning's.
    ///
    /// A node that subscribes on day 45, after Bob's voucher ran out as
    /// well, reads Jimmy as lapsed since that noon. It's listed the
    /// afternoon's ten first. The morning's ninety are still asked for,
    /// since he was a member until after their date, and held; what a
    /// list says he wrote after that noon is passed by without a
    /// request.
    #[test]
    fn a_member_who_lapses_during_a_day_has_one_day_and_not_two() {
        let t = talk();
        let (c, jimmy) = (t.w.c, &t.w.jimmy);
        let jimmy_s = declare(jimmy, &t, at(1));
        let noon = at(32) + 12 * HOUR;
        let by_alice = voucher_at(&t.w.alice, c, jimmy, at(2) + 12 * HOUR);
        let by_bob = voucher(&t.w.bob, c, jimmy, &[], 10);
        let member = |text: &str, at: i64| {
            let basis = on(&[&by_alice, &by_bob]);
            say(jimmy, &t, None, &jimmy_s, basis, text, at)
        };
        let vouched =
            |text: &str, at: i64| say(jimmy, &t, None, &jimmy_s, on(&[&by_bob]), text, at);
        let morning: Vec<Said> = (1..=90)
            .map(|n| member(&format!("Morning {n}"), at(32) + n * MINUTE))
            .collect();
        let afternoon: Vec<Said> = (1..=10)
            .map(|n| vouched(&format!("Afternoon {n}"), noon + n * MINUTE))
            .collect();
        let eleventh = vouched("Afternoon 11", noon + 11 * MINUTE);
        let ninety_first = member("Morning 91", at(32) + 91 * MINUTE);
        let now = at(33);

        let (_d1, first) = listening_with(&t, &[&by_alice, &by_bob], now);
        for said in morning.iter().chain(&afternoon) {
            assert_eq!(listed(&first, said, &jimmy_s, now), Some(stored()));
        }
        let (_d2, second) = listening_with(&t, &[&by_alice, &by_bob], now);
        for said in afternoon.iter().chain(&morning) {
            assert_eq!(listed(&second, said, &jimmy_s, now), Some(stored()));
        }
        for db in [&first, &second] {
            for said in &morning {
                assert_eq!(stands(db, said).as_deref(), Some("member"));
            }
            for said in &afternoon {
                assert_eq!(stands(db, said).as_deref(), Some("vouched"));
            }
            for over in [&eleventh, &ninety_first] {
                assert_eq!(
                    hear(db, over, now).unwrap(),
                    Received::NotHeld { why: DAY_FULL }
                );
                assert_eq!(listed(db, over, &jimmy_s, now), None);
            }
            assert_eq!(waiting(db), 0);
        }
        assert_eq!(sorted(&first, &c), sorted(&second, &c));

        let later = at(45);
        let (_d3, late) = listening_with(&t, &[&by_alice, &by_bob], later);
        let status = late.community_standing(&c, &jimmy.public()).unwrap().status;
        assert_eq!(status, Status::Lapsed { at: noon });
        for said in &afternoon {
            assert_eq!(listed(&late, said, &jimmy_s, later), Some(stored()));
        }
        // Ten that aren't a member's are here, and nothing of a
        // member's: what he signed after that noon has no place, and a
        // list that says so costs no request. The morning's is asked for.
        assert!(
            late.discussion_day_full(&c, &jimmy.public(), noon + HOUR)
                .unwrap()
        );
        assert_eq!(listed(&late, &eleventh, &jimmy_s, later), None);
        assert!(
            !late
                .discussion_day_full(&c, &jimmy.public(), noon - HOUR)
                .unwrap()
        );
        for said in morning.iter().rev() {
            assert_eq!(listed(&late, said, &jimmy_s, later), Some(stored()));
        }
        assert_eq!(sorted(&late, &c), sorted(&first, &c));
        assert_eq!(waiting(&late), 0);
    }

    /// The limits still stop a flood, and before it costs a request
    /// (6.0e, 6.0f). Mallory, who is nobody in Gardeners, signs forty
    /// emoji replies in a day. A node holds ten. The rest are passed by
    /// in a list without being asked for, and one sent all the same is
    /// not held. A member's day stops at a hundred the same way. Neither
    /// takes a place from the other, or from the next day.
    #[test]
    fn a_flood_is_held_to_the_days_counts_and_passed_by_in_lists() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, mallory, kim) = (t.w.c, &t.w.mallory, &t.w.kim);
        let (mallory_s, kim_s) = (declare(mallory, &t, at(1)), declare(kim, &t, at(1)));
        let now = at(3) + 12 * HOUR;
        db.refresh_standing(&c, now).unwrap();
        let flood: Vec<Said> = (1..=40)
            .map(|n| {
                let text = "🌱".repeat(1 + n % 7);
                say(mallory, &t, None, &mallory_s, None, &text, at(3) + n as i64)
            })
            .collect();
        for said in &flood[..10] {
            assert_eq!(listed(&db, said, &mallory_s, now), Some(stored()));
        }
        for said in &flood[10..] {
            assert_eq!(listed(&db, said, &mallory_s, now), None);
            assert_eq!(
                hear(&db, said, now).unwrap(),
                Received::NotHeld { why: DAY_FULL }
            );
        }
        let word = |n: i64| {
            let (text, at) = (format!("Row {n}"), at(3) + n);
            say(kim, &t, None, &kim_s, founding(), &text, at)
        };
        for n in 1..=100 {
            assert_eq!(listed(&db, &word(n), &kim_s, now), Some(stored()));
        }
        assert_eq!(listed(&db, &word(101), &kim_s, now), None);
        assert_eq!(
            hear(&db, &word(101), now).unwrap(),
            Received::NotHeld { why: DAY_FULL }
        );
        assert_eq!(discussion(&db, &c).len(), 110);
        assert_eq!(waiting(&db), 0);
        // The day before is its own.
        let before = say(mallory, &t, None, &mallory_s, None, "🌱", at(2) + HOUR);
        assert_eq!(listed(&db, &before, &mallory_s, now), Some(stored()));
    }

    /// A reply is held under the reply it answers (6.0c): it waits for
    /// one that isn't here, and is refused under one dated after it, one
    /// of another thread, or a record that isn't a reply. A reply to a
    /// thread the node doesn't show waits, is looked at again each round,
    /// and is taken once the node shows the thread; if it never does,
    /// the reply is passed after its 20 minutes.
    #[test]
    fn a_reply_sits_in_a_thread_the_node_shows_under_a_reply_dated_no_later() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, jo) = (t.w.c, &t.w.kim, &t.w.jo);
        let (kim_s, jo_s) = (declare(kim, &t, at(1)), declare(jo, &t, at(1)));
        let now = at(2) + 6 * HOUR;
        let top = say(kim, &t, None, &kim_s, founding(), "Lovely tomatoes", at(2));
        let under = say(
            jo,
            &t,
            Some(&top),
            &jo_s,
            founding(),
            "Aren't they",
            at(2) + HOUR,
        );

        assert_eq!(
            hear(&db, &under, now).unwrap(),
            Received::Waiting {
                missing: vec![top.0.id(), jo_s.id()]
            }
        );
        from_peer(&db, &jo_s, now).unwrap();
        assert_eq!(hear_with(&db, &top, &kim_s, now).unwrap(), stored());
        assert!(held(&db, &under.0));

        let sooner = say(
            jo,
            &t,
            Some(&top),
            &jo_s,
            founding(),
            "Before you",
            at(2) - HOUR,
        );
        refused(hear(&db, &sooner, now), "dated no later than it");
        let placed = (t.placed.clone(), top.1.clone());
        let on_post = say(
            jo,
            &t,
            Some(&placed),
            &jo_s,
            founding(),
            "On the post",
            at(2) + HOUR,
        );
        refused(hear(&db, &on_post, now), "isn't a reply");

        // Bob's second post, placed on day 2: another thread.
        let beans = post(&t.w.bob, "Beans", at(2));
        let beans_placed = place(&t.w.bob, c, &beans, writer(), None, at(2));
        let other = thread_id(&c, &beans.id());
        let said = say_in(
            kim,
            &t,
            other,
            None,
            &kim_s,
            founding(),
            "And beans",
            at(2) + HOUR,
        );
        let across = say_in(
            jo,
            &t,
            other,
            Some(&top),
            &jo_s,
            founding(),
            "Wrong thread",
            at(2) + HOUR,
        );
        assert_eq!(
            hear(&db, &said, now).unwrap(),
            Received::Waiting {
                missing: vec![ObjectId::from_bytes(*other.as_bytes())]
            }
        );
        refused(hear(&db, &across, now), "of its own thread");
        assert_eq!(retry(&db, &c, now), 0);
        take_placed(&db, &beans_placed, &beans, now).unwrap();
        assert_eq!(retry(&db, &c, now), 1);
        assert!(held(&db, &said.0));

        // A thread nobody placed here.
        let peas = post(&t.w.bob, "Peas", at(2));
        let nowhere = say_in(
            kim,
            &t,
            thread_id(&c, &peas.id()),
            None,
            &kim_s,
            founding(),
            "And peas",
            at(2) + HOUR,
        );
        assert!(matches!(
            hear(&db, &nowhere, now).unwrap(),
            Received::Waiting { .. }
        ));
        assert_eq!(db.expire_community_pending(now + 21 * MINUTE).unwrap(), 1);
        assert!(!held(&db, &nowhere.0));
        assert_eq!(waiting(&db), 0);
    }

    /// 6.0i, change 12: carrying a record that no recognized member's
    /// standing is behind is never a day's work. Read from each reply's
    /// own basis as the node judged it: Jimmy's reactions and his text on
    /// one voucher aren't, nor their deletes, nor anyone's declaration,
    /// and Kim's answer under Jimmy's doesn't make his one. Kim's reply
    /// and its delete are, and so is the placement.
    #[test]
    fn carrying_a_record_no_member_stands_behind_is_no_work() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, jimmy) = (t.w.c, &t.w.kim, &t.w.jimmy);
        let (kim_s, jimmy_s) = (declare(kim, &t, at(1)), declare(jimmy, &t, at(1)));
        let by_alice = voucher(&t.w.alice, c, jimmy, &[], 2);
        take(&db, &by_alice, at(2)).unwrap();
        db.walk_vouchers(&c, WALK, at(2)).unwrap();
        let now = at(3);

        let sprout = say(jimmy, &t, None, &jimmy_s, None, "🌱", at(2));
        let text = say(
            jimmy,
            &t,
            None,
            &jimmy_s,
            on(&[&by_alice]),
            "Mine are late",
            at(2) + HOUR,
        );
        let answer = say(
            kim,
            &t,
            Some(&text),
            &kim_s,
            founding(),
            "Give them time",
            at(2) + HOUR,
        );
        let hers = say(kim, &t, None, &kim_s, founding(), "Lovely tomatoes", at(2));
        hear_with(&db, &sprout, &jimmy_s, now).unwrap();
        hear(&db, &text, now).unwrap();
        hear_with(&db, &answer, &kim_s, now).unwrap();
        hear(&db, &hers, now).unwrap();
        let unsprouted = take_back(jimmy, &t, &sprout, now);
        let unsaid = take_back(kim, &t, &hers, now);
        from_peer(&db, &unsprouted, now).unwrap();
        from_peer(&db, &unsaid, now).unwrap();

        let work = |obj: &SignedObject| db.community_work_to_carry(&obj.id()).unwrap();
        for none in [&sprout.0, &text.0, &unsprouted, &jimmy_s, &kim_s] {
            assert!(held(&db, none) && !work(none));
        }
        for some in [&answer.0, &hers.0, &unsaid, &t.placed, &by_alice] {
            assert!(held(&db, some) && work(some));
        }
    }
}
