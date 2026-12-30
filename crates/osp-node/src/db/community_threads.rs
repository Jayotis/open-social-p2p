//! Taking a post out, deleting it, and closing a thread, in the store
//! (ADR 0049, 6.3; changes 14 and 16).
//!
//! **The conversation survives all of these.** A reply names its thread,
//! not a placement, so nothing here moves or removes a reply, except a
//! closure, which is about replies.
//!
//! **One author's links in a thread.** Alice's placements and withdrawals
//! of one post are a chain (`placement::thread_chain`), read from the
//! records this node holds, so nodes that hold the same records agree.
//! The post is there when the chain ends in placements after its last
//! withdrawal, and one of them is confirmed, or shown on its authority
//! (6.1). Everything is kept by thread **and author**: a placement that
//! comes without its post can't be held against the post, so another
//! Writer's placement of Alice's post is a chain of its own, and touches
//! nothing of hers.
//!
//! **Withdrawn.** When the chain ends in a withdrawal, the node drops the
//! post it kept beside those placements and stops wanting their files.
//! The records stay. Alice puts the post back with a new placement that
//! names the withdrawal, and that one brings the post beside it again.
//!
//! **Deleted.** A community delete of any placement of the post, Alice's
//! own or one that carries her signed delete of the post, deletes the
//! post from the thread: every placement of it she has here is marked
//! (`gone_ms`), the post beside them goes, and none of them is live. So
//! does her ordinary delete (ADR 0019) on a node that holds it. The mark
//! is kept and never taken off: a placement of that post that comes
//! later, with its post, is stored marked and without it. **Nothing
//! brings a deleted post back** (decision 40).
//!
//! **What a node remembers when the records go.** A marked placement that
//! is removed leaves a tombstone under the thread and its author, in
//! discussion's table of tombstones, by a trigger, so that no way of
//! removing a record can leave it out. A placement of that thread that
//! comes later from a peer that hasn't heard is stored marked. The
//! tombstone is bounded by room as a reply's is, and goes after the
//! replies' (`post`), and with everything else when a community is paused
//! for room: the limit ADR 0049 states for all its tombstones, to be
//! closed by stage 12.
//!
//! **A delete the node has checked against a placement it can't take
//! yet** leaves the same tombstone at once. A node that joins late may be
//! offered a deleted placement it can't confirm: the records wait their 20
//! minutes and go, and without the tombstone a peer that hasn't heard
//! could then bring the post.
//!
//! **A placement that comes without its post** is taken only when this
//! node can tell why from records it has checked: the post is deleted, or
//! a withdrawal of that placement or a later placement that names it
//! waits here for it. Otherwise it's passed by, with nothing held against
//! the peer: an honest peer may hold one whose reason hasn't reached it.
//!
//! **Closing.** `community_closings` holds each closure and reopening
//! with its thread, which a reopening doesn't say itself. A thread's
//! chain is read from them (`closing::chain`); a reply dated inside a
//! closed span isn't held, and one held when the closure comes is let go
//! with what's under it. A reopening has the node list the community's
//! discussion again.

use anyhow::{Context, Result, ensure};
use iroh::PublicKey;
use osp_proto::{
    ObjectId, Payload, SignedObject,
    closing::{self, ClosingKind, ClosingLink},
    community::{CommunityBody, CommunityId, CommunityRecord, ThreadId},
    placement::{self, PlacementFacts, ThreadLink, ThreadLinkKind, WithdrawalFacts},
    standing::Status,
};
use rusqlite::{Connection, OptionalExtension, params};

use super::{Db, community_discussion, community_standing, community_writer::parsed};

pub(super) const WITHDRAWAL: &str = "placement_withdrawal";
pub(super) const CLOSURE: &str = "thread_closure";
pub(super) const REOPENING: &str = "thread_reopening";

/// What a placement that came without its post, for no reason this node
/// can check, is passed by with.
pub(super) const NO_POST: &str = "it came without its post, and nothing this node holds says why";
/// What a reply dated while its thread was closed isn't held for.
pub(super) const CLOSED: &str = "its thread was closed at its date";

/// The migration for stage 6.3.
///
/// `community_records.with_target` marks a delete of a placement that was
/// stored with it: held with the placement, an ordinary record, and not
/// essential (change 2). The triggers that keep each community's record
/// bytes are made again to read it, as `REPLIES_STEP` made them, and say
/// what `ESSENTIAL` says. No stored record is marked, so the totals stand.
///
/// `community_placements.gone_ms`: when this node learned that the post
/// was deleted; null while it isn't. `gone_newcomer`: whether its author
/// was no recognized member then, which says in which part its tombstone
/// is counted.
///
/// `community_reply_tombstones.post`: the tombstone of a deleted post,
/// under its thread's ID. Those go after the replies'.
///
/// `community_closings`: a row for each held closure and reopening.
pub(super) const THREADS_STEP: &str = "
    ALTER TABLE community_records ADD COLUMN with_target INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_placements ADD COLUMN gone_ms INTEGER;
    ALTER TABLE community_placements ADD COLUMN gone_newcomer INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_reply_tombstones ADD COLUMN post INTEGER NOT NULL DEFAULT 0;
    CREATE TRIGGER community_placements_entomb BEFORE DELETE ON community_placements
        WHEN OLD.gone_ms IS NOT NULL
    BEGIN
        INSERT OR IGNORE INTO community_reply_tombstones
            (community, target, actor, newcomer, made_ms, post)
        VALUES (OLD.community, OLD.thread, OLD.author, OLD.gone_newcomer, OLD.gone_ms, 1);
    END;
    CREATE TABLE community_closings (
        id           TEXT PRIMARY KEY,
        community    TEXT NOT NULL,
        thread       TEXT NOT NULL,
        kind         TEXT NOT NULL,
        names        TEXT,
        author       TEXT NOT NULL,
        published_ms INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX community_closings_by_thread ON community_closings (community, thread);
    CREATE TRIGGER community_closings_forget AFTER DELETE ON community_records
        WHEN OLD.kind IN ('thread_closure', 'thread_reopening')
    BEGIN
        DELETE FROM community_closings WHERE id = OLD.id;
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
             OR (NEW.kind = 'delete' AND NEW.scope IS NOT 'discussion'
                 AND NOT NEW.with_target)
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
             OR (OLD.kind = 'delete' AND OLD.scope IS NOT 'discussion'
                 AND NOT OLD.with_target)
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
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion'
                 AND NOT x.with_target)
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
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion'
                 AND NOT x.with_target)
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
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion'
                 AND NOT x.with_target)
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
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion'
                 AND NOT x.with_target)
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
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion'
                 AND NOT x.with_target)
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
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion'
                 AND NOT x.with_target)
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
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion'
                 AND NOT x.with_target)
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
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion'
                 AND NOT x.with_target)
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
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion'
                 AND NOT x.with_target)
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
             OR (x.kind = 'delete' AND x.scope IS NOT 'discussion'
                 AND NOT x.with_target)
             OR (x.kind = 'participation' AND NOT x.evidence)))
                         AND (EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)
                              OR (x.kind = 'membership_voucher' AND 0)));
    END;

    CREATE TRIGGER community_totals_record_fixed
        BEFORE UPDATE OF id, community, kind, bytes, evidence, with_target ON community_records
    BEGIN
        SELECT RAISE(ABORT, 'a stored community record keeps its size, kind and community');
    END;";

/// Where one author's post stands in a community, by what this node
/// holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PostState {
    /// The chain ends in placements, and one is confirmed or shown.
    Shown,
    /// The chain ends in placements, none confirmed or shown yet.
    NotShown,
    /// The chain ends in a withdrawal.
    Withdrawn,
    /// Its author deleted it. Nothing puts it back.
    Deleted,
}

/// One author's placements of a post in a community, as this node keeps
/// them, and her links there as signed.
struct Held {
    rows: Vec<Row>,
    links: Vec<ThreadLink>,
    records: Vec<(ObjectId, CommunityRecord)>,
}

struct Row {
    id: ObjectId,
    shown: bool,
    confirmed: bool,
    gone: bool,
}

impl Held {
    fn load(conn: &Connection, community: &str, thread: &str, author: &str) -> Result<Self> {
        let rows: Vec<(String, bool, bool, bool)> = conn
            .prepare_cached(
                "SELECT id, shown, confirmed, gone_ms IS NOT NULL FROM community_placements
                 WHERE community = ?1 AND thread = ?2 AND author = ?3",
            )?
            .query_map(params![community, thread, author], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let signed: Vec<(String, String)> = conn
            .prepare_cached(
                "SELECT r.id, r.signed FROM community_placements p
                 JOIN community_records r ON r.id = p.id
                 WHERE p.community = ?1 AND p.thread = ?2 AND p.author = ?3
                 UNION ALL
                 SELECT w.id, w.signed FROM community_placements p
                 JOIN community_kept_with k ON k.needs = p.id
                 JOIN community_records w ON w.id = k.record
                 WHERE p.community = ?1 AND p.thread = ?2 AND p.author = ?3
                   AND w.kind = 'placement_withdrawal' AND w.actor = ?3",
            )?
            .query_map(params![community, thread, author], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut held = Held {
            rows: Vec::new(),
            links: Vec::new(),
            records: Vec::new(),
        };
        for (id, shown, confirmed, gone) in rows {
            held.rows.push(Row {
                id: id.parse()?,
                shown,
                confirmed,
                gone,
            });
        }
        for (id, signed) in signed {
            let id: ObjectId = id.parse()?;
            let record = parsed(&signed)?;
            held.links.extend(ThreadLink::of(id, &record));
            held.records.push((id, record));
        }
        Ok(held)
    }

    fn deleted(&self) -> bool {
        self.rows.iter().any(|r| r.gone)
    }

    /// The chain her links make, and the placements it ends in.
    fn chain(&self) -> Vec<ThreadLink> {
        placement::thread_chain(&self.links)
    }

    fn state(&self) -> Option<PostState> {
        if self.rows.is_empty() {
            return None;
        }
        if self.deleted() {
            return Some(PostState::Deleted);
        }
        let chain = self.chain();
        let run = placement::standing_run(&chain);
        if run.is_empty() {
            return Some(PostState::Withdrawn);
        }
        let stands = run.iter().any(|l| {
            self.rows
                .iter()
                .any(|r| r.id == l.id && (r.shown || r.confirmed))
        });
        Some(match stands {
            true => PostState::Shown,
            false => PostState::NotShown,
        })
    }
}

/// Brings what the node keeps beside one author's placements of a post
/// in line with her chain: the post is kept, and its files wanted, only
/// for the placements the chain ends in, and for none once the post is
/// deleted. The same whatever order the records came in, since it's read
/// from all of them each time.
pub(super) fn settle(
    conn: &Connection,
    community: &CommunityId,
    thread: &str,
    author: &str,
) -> Result<()> {
    let held = Held::load(conn, &community.to_string(), thread, author)?;
    let chain = held.chain();
    let run: Vec<ObjectId> = match held.deleted() {
        true => Vec::new(),
        false => placement::standing_run(&chain)
            .iter()
            .map(|l| l.id)
            .collect(),
    };
    for row in &held.rows {
        let id = row.id.to_string();
        if run.contains(&row.id) {
            if (row.shown || row.confirmed)
                && let Some((_, record)) = held.records.iter().find(|(r, _)| *r == row.id)
            {
                super::community::add_media(conn, &row.id, record, community)?;
            }
        } else {
            conn.prepare_cached("DELETE FROM community_content WHERE record = ?1")?
                .execute(params![id])?;
            conn.prepare_cached("DELETE FROM community_media WHERE record = ?1")?
                .execute(params![id])?;
        }
    }
    Ok(())
}

/// Settles every author's placements in every thread of every community:
/// for the views, when they're derived from scratch.
pub(super) fn settle_all(conn: &Connection) -> Result<()> {
    let threads: Vec<(String, String, String)> = conn
        .prepare("SELECT DISTINCT community, thread, author FROM community_placements")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (community, thread, author) in threads {
        settle(conn, &community.parse()?, &thread, &author)?;
    }
    Ok(())
}

/// The thread and author of the held placement `id`.
pub(super) fn thread_of(conn: &Connection, id: &ObjectId) -> Result<Option<(String, String)>> {
    Ok(conn
        .prepare_cached("SELECT thread, author FROM community_placements WHERE id = ?1")?
        .query_row(params![id.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?)
}

fn newcomer(conn: &Connection, community: &CommunityId, author: &PublicKey) -> Result<bool> {
    Ok(!matches!(
        community_standing::read(conn, community, author)?.status,
        Status::Member { .. }
    ))
}

/// The post of `thread` by `author` is deleted, as this node has checked:
/// every placement of it she has here is marked and none is live, the
/// post beside them goes, and their files are no longer wanted for them.
/// The mark is never taken off. A tombstone kept for the thread isn't
/// needed while a marked placement is here: removing one makes it again.
pub(super) fn mark_deleted(
    conn: &Connection,
    community: &CommunityId,
    thread: &str,
    author: &PublicKey,
    now: i64,
) -> Result<()> {
    let (c, a) = (community.to_string(), author.to_string());
    let marked = conn
        .prepare_cached(
            "UPDATE community_placements SET gone_ms = ?4, gone_newcomer = ?5
             WHERE community = ?1 AND thread = ?2 AND author = ?3 AND gone_ms IS NULL",
        )?
        .execute(params![
            c,
            thread,
            a,
            now,
            newcomer(conn, community, author)?
        ])?;
    conn.prepare_cached(
        "DELETE FROM community_live WHERE id IN (
             SELECT id FROM community_placements
             WHERE community = ?1 AND thread = ?2 AND author = ?3)",
    )?
    .execute(params![c, thread, a])?;
    if marked > 0 {
        community_discussion::disentomb(conn, thread, &a)?;
    }
    settle(conn, community, thread, &a)
}

/// Whether this node has checked that `p`'s post was deleted by its
/// author, by anything it holds:
///
/// - a placement of that post by that author here is marked;
/// - a tombstone for the thread under that author;
/// - her ordinary delete of the post (ADR 0019);
/// - her community delete of `p` itself, stored before it came;
/// - a delete of `p` that waits for it in the pending table, her own or
///   one that carries her signed delete. Its signature, and its proof's,
///   were checked when it came.
pub(super) fn post_deleted(
    conn: &Connection,
    community: &CommunityId,
    p: &PlacementFacts,
) -> Result<bool> {
    let (c, thread, author) = (
        community.to_string(),
        p.thread().to_string(),
        p.author.to_string(),
    );
    let known: bool = conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM community_placements
                            WHERE community = ?1 AND thread = ?2 AND author = ?3
                              AND gone_ms IS NOT NULL)
                 OR EXISTS (SELECT 1 FROM community_reply_tombstones
                            WHERE target = ?2 AND actor = ?3 AND community = ?1 AND post)
                 OR EXISTS (SELECT 1 FROM tombstones WHERE id = ?4 AND actor = ?3)
                 OR EXISTS (SELECT 1 FROM community_records
                            WHERE kind = 'delete' AND target = ?5 AND actor = ?3
                              AND community = ?1)",
        )?
        .query_row(
            params![c, thread, author, p.post.to_string(), p.id.to_string()],
            |r| r.get(0),
        )?;
    if known {
        return Ok(true);
    }
    Ok(waiting_for(conn, &c, &p.id)?
        .iter()
        .any(|(_, record)| placement::deletes_placement(record, p)))
}

/// The records that wait in the pending table for `id`.
fn waiting_for(
    conn: &Connection,
    community: &str,
    id: &ObjectId,
) -> Result<Vec<(ObjectId, CommunityRecord)>> {
    let waiting: Vec<(String, String)> = conn
        .prepare_cached(
            "SELECT p.id, p.signed FROM community_waits w
             JOIN community_pending p ON p.id = w.waiting
             WHERE w.missing = ?1 AND p.community = ?2",
        )?
        .query_map(params![id.to_string(), community], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut records = Vec::new();
    for (id, signed) in waiting {
        records.push((id.parse()?, parsed(&signed)?));
    }
    Ok(records)
}

/// Whether records that wait here for `p` say why it came without its
/// post: its author's withdrawal of it, or her later placement that
/// names it (6.1: one that's only named is held, never shown).
pub(super) fn explained(
    conn: &Connection,
    community: &CommunityId,
    p: &PlacementFacts,
) -> Result<bool> {
    Ok(waiting_for(conn, &community.to_string(), &p.id)?
        .iter()
        .any(|(id, record)| {
            WithdrawalFacts::of(*id, record).is_some_and(|w| w.withdraws(p))
                || PlacementFacts::of(*id, record).is_some_and(|q| q.follows(p))
        }))
}

/// The placements that wait in the pending table for `p` and may follow
/// it, each with when it came and whether its post waits with it: those
/// that name it, and those that name a withdrawal of it that waits here
/// too (6.3).
pub(super) fn later_waiting(
    conn: &Connection,
    community: &CommunityId,
    p: &PlacementFacts,
) -> Result<Vec<(PlacementFacts, i64, bool)>> {
    let c = community.to_string();
    let arrived = |id: &ObjectId| -> Result<(i64, bool)> {
        Ok(conn
            .prepare_cached(
                "SELECT arrived_ms, beside IS NOT NULL FROM community_pending WHERE id = ?1",
            )?
            .query_row(params![id.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))?)
    };
    let mut later = Vec::new();
    for (id, record) in waiting_for(conn, &c, &p.id)? {
        if let Some(q) = PlacementFacts::of(id, &record) {
            if q.follows(p) {
                let (came, with_post) = arrived(&id)?;
                later.push((q, came, with_post));
            }
        } else if let Some(w) = WithdrawalFacts::of(id, &record).filter(|w| w.withdraws(p)) {
            for (rid, back) in waiting_for(conn, &c, &w.id)? {
                if let Some(q) = PlacementFacts::of(rid, &back).filter(|q| q.returns_after(&w, p)) {
                    let (came, with_post) = arrived(&rid)?;
                    later.push((q, came, with_post));
                }
            }
        }
    }
    Ok(later)
}

/// Whether a delete of the placement `id` that counts is held: its
/// author's own, or one stored with it, which was checked against its
/// proof then. A node keeps the first it takes and passes any other by:
/// they all say the same thing (6.0g).
pub(super) fn delete_held(conn: &Connection, id: &ObjectId) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM community_records d
                            JOIN community_placements p ON p.id = d.target
                            WHERE d.target = ?1 AND d.kind = 'delete'
                              AND (d.actor = p.author OR d.with_target))",
        )?
        .query_row(params![id.to_string()], |r| r.get(0))?)
}

/// Keeps a tombstone for `p`'s thread under its author, from a delete of
/// `p` this node has checked against it while it can't take `p` yet.
pub(super) fn entomb(
    conn: &Connection,
    community: &CommunityId,
    p: &PlacementFacts,
    now: i64,
) -> Result<()> {
    conn.prepare_cached(
        "INSERT OR IGNORE INTO community_reply_tombstones
             (community, target, actor, newcomer, made_ms, post)
         VALUES (?1, ?2, ?3, ?4, ?5, 1)",
    )?
    .execute(params![
        community.to_string(),
        p.thread().to_string(),
        p.author.to_string(),
        newcomer(conn, community, &p.author)?,
        now
    ])?;
    Ok(())
}

/// Her ordinary delete of `post` reached this node (ADR 0019): the post
/// is deleted in every community where she placed it, at once, whether
/// or not a community delete has come (6.0g). True if a placement of it
/// is held, which is reason to keep the delete.
pub(crate) fn post_deleted_ordinarily(
    conn: &Connection,
    post: &ObjectId,
    author: &PublicKey,
    now: i64,
) -> Result<bool> {
    let placed: Vec<(String, String)> = conn
        .prepare_cached(
            "SELECT DISTINCT community, thread FROM community_placements
             WHERE post = ?1 AND author = ?2",
        )?
        .query_map(params![post.to_string(), author.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for (community, thread) in &placed {
        mark_deleted(conn, &community.parse()?, thread, author, now)?;
    }
    Ok(!placed.is_empty())
}

/// Whether a placement of `post` by `author` is held in any community.
pub(crate) fn placed_anywhere(conn: &Connection, post: &str, author: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM community_placements WHERE post = ?1 AND author = ?2)",
        )?
        .query_row(params![post, author], |r| r.get(0))?)
}

/// The thread a closure or a reopening is about: a closure says, and a
/// reopening's is its closure's, which is here (it waited for it).
pub(super) fn closing_thread(
    conn: &Connection,
    community: &CommunityId,
    link: &ClosingLink,
) -> Result<String> {
    if let Some(thread) = link.thread {
        return Ok(thread.to_string());
    }
    let named = link.names.context("a reopening names its closure")?;
    conn.prepare_cached(
        "SELECT thread FROM community_closings WHERE id = ?1 AND community = ?2 AND kind = ?3",
    )?
    .query_row(
        params![named.to_string(), community.to_string(), CLOSURE],
        |r| r.get(0),
    )
    .optional()?
    .context("a reopening names a closure of a thread in its community")
}

/// A thread's closures and reopenings held here, as the chain reads them.
fn closings(conn: &Connection, community: &str, thread: &str) -> Result<Vec<ClosingLink>> {
    let rows: Vec<(String, String, Option<String>, String, i64)> = conn
        .prepare_cached(
            "SELECT id, kind, names, author, published_ms FROM community_closings
             WHERE community = ?1 AND thread = ?2",
        )?
        .query_map(params![community, thread], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut links = Vec::new();
    for (id, kind, names, author, published_ms) in rows {
        links.push(ClosingLink {
            id: id.parse()?,
            author: author.parse()?,
            published_ms,
            kind: match kind.as_str() {
                CLOSURE => ClosingKind::Closure,
                _ => ClosingKind::Reopening,
            },
            names: names.map(|n| n.parse()).transpose()?,
            thread: None,
        });
    }
    Ok(links)
}

/// Whether a reply dated `t` in `thread` is out: the last link of the
/// thread's chain dated at or before it is a closure (6.3).
pub(super) fn closed_at(
    conn: &Connection,
    community: &CommunityId,
    thread: &ThreadId,
    t: i64,
) -> Result<bool> {
    let links = closings(conn, &community.to_string(), &thread.to_string())?;
    Ok(!links.is_empty() && closing::closed_at(&closing::chain(&links), t))
}

/// How many of `dates` in `thread` aren't out: the chain read once for
/// all of them. For the entries of replies a node let go (6.0h, amended
/// 2026-12-29): one dated where the thread was closed isn't counted as
/// missing while the chain says so.
pub(super) fn not_closed_out(
    conn: &Connection,
    community: &CommunityId,
    thread: &ThreadId,
    dates: &[i64],
) -> Result<u64> {
    let links = closings(conn, &community.to_string(), &thread.to_string())?;
    if links.is_empty() {
        return Ok(dates.len() as u64);
    }
    let chain = closing::chain(&links);
    Ok(dates
        .iter()
        .filter(|t| !closing::closed_at(&chain, **t))
        .count() as u64)
}

/// Checks a closure or a reopening against the link it names, which is
/// here: of the other kind, dated before it, and of the same thread.
pub(super) fn check_closing(
    conn: &Connection,
    community: &CommunityId,
    link: &ClosingLink,
) -> Result<()> {
    let Some(named) = link.names else {
        return Ok(());
    };
    let thread = closing_thread(conn, community, link)?;
    let found = closings(conn, &community.to_string(), &thread)?
        .into_iter()
        .find(|l| l.id == named);
    let named = found.context(match link.kind {
        ClosingKind::Closure => "a closure names a reopening of its own thread",
        ClosingKind::Reopening => "a reopening names a closure",
    })?;
    ensure!(
        link.follows(&named),
        "a closure follows a reopening, and a reopening a closure, dated after it"
    );
    Ok(())
}

/// Notes a closure or reopening just stored, reads its thread's chain
/// again, and lets go of the replies held there that are out now, each
/// with what's under it: no reply is held without its parent (6.0c).
/// Returns how many replies went. With a reopening, the node's own
/// cursors for the community's discussion start again, so replies it
/// passed by while the thread was closed are offered again.
pub(super) fn closing_stored(
    tx: &rusqlite::Transaction,
    community: &CommunityId,
    link: &ClosingLink,
    now: i64,
) -> Result<usize> {
    let (c, thread) = (community.to_string(), closing_thread(tx, community, link)?);
    tx.prepare_cached(
        "INSERT OR IGNORE INTO community_closings
             (id, community, thread, kind, names, author, published_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?
    .execute(params![
        link.id.to_string(),
        c,
        thread,
        match link.kind {
            ClosingKind::Closure => CLOSURE,
            ClosingKind::Reopening => REOPENING,
        },
        link.names.map(|n| n.to_string()),
        link.author.to_string(),
        link.published_ms
    ])?;
    let chain = closing::chain(&closings(tx, &c, &thread)?);
    let mut gone = 0;
    #[cfg(feature = "sim")]
    let _why = super::discussion_gone::because(super::discussion_gone::Why::Closed);
    for (from, until) in closing::closed_spans(&chain) {
        let out: Vec<String> = tx
            .prepare_cached(
                "SELECT id FROM community_replies
                 WHERE community = ?1 AND thread = ?2 AND published_ms >= ?3
                   AND (?4 IS NULL OR published_ms < ?4)",
            )?
            .query_map(params![c, thread, from, until], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in out {
            gone += community_discussion::let_go_with_answers(tx, &c, &id, now)?;
        }
    }
    if link.kind == ClosingKind::Reopening {
        tx.prepare_cached(
            "DELETE FROM community_cursors WHERE community = ?1 AND scope = 'discussion'",
        )?
        .execute(params![c])?;
    }
    Ok(gone)
}

/// The placement a waiting record sits over in the pending table, on the
/// way down to the one that waits only for its receipts: what a placement
/// names in `after`, or the placement a withdrawal takes out.
pub(super) fn under(record: &CommunityRecord) -> Option<ObjectId> {
    match &record.body {
        CommunityBody::Placement(p) => p.after,
        CommunityBody::PlacementWithdrawal(w) => Some(w.placement),
        _ => None,
    }
}

/// A placement whose post is deleted and that has no delete of its own
/// here, with what a delete of it can carry.
#[derive(Clone, Debug)]
pub(crate) struct Uncarried {
    pub placement: ObjectId,
    pub author: PublicKey,
    /// The post's own signed delete.
    pub proof: SignedObject,
}

impl Db {
    /// Where `author`'s post stands in `community`, by what this node
    /// holds. None if it holds no placement of it by her.
    pub(crate) fn post_state(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        author: &PublicKey,
    ) -> Result<Option<PostState>> {
        let thread = osp_proto::community::thread_id(community, post);
        Ok(Held::load(
            &self.conn(),
            &community.to_string(),
            &thread.to_string(),
            &author.to_string(),
        )?
        .state())
    }

    /// The last link of `author`'s chain for `post` in `community`: what
    /// a withdrawal takes out, or a new placement names.
    pub(crate) fn thread_end(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        author: &PublicKey,
    ) -> Result<Option<ThreadLink>> {
        let thread = osp_proto::community::thread_id(community, post);
        Ok(Held::load(
            &self.conn(),
            &community.to_string(),
            &thread.to_string(),
            &author.to_string(),
        )?
        .chain()
        .pop())
    }

    /// The placement the owner's withdrawal of `post` from `community`
    /// names (6.3), or why there's nothing to withdraw, in plain words.
    pub(crate) fn check_withdraw(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        post: &ObjectId,
    ) -> Result<ObjectId> {
        match self.post_state(community, post, owner)? {
            None => anyhow::bail!("that post isn't placed there"),
            Some(PostState::Deleted) => {
                anyhow::bail!("you deleted that post: there's nothing left to withdraw")
            }
            Some(PostState::Withdrawn) => {
                anyhow::bail!("that post is withdrawn from there already")
            }
            Some(PostState::Shown | PostState::NotShown) => {}
        }
        let end = self
            .thread_end(community, post, owner)?
            .filter(|l| l.kind == ThreadLinkKind::Placement)
            .context("that post isn't placed there")?;
        Ok(end.id)
    }

    /// The placements of `community` whose post this node knows to be
    /// deleted and that have no delete of their own here, each with the
    /// post's own signed delete to carry (6.0g): the ordinary delete this
    /// node holds, or the proof of a carried delete it holds for another
    /// placement of the same post.
    pub(crate) fn placements_to_delete(&self, community: &CommunityId) -> Result<Vec<Uncarried>> {
        let conn = self.conn();
        let rows: Vec<(String, String, Option<String>, Option<String>)> = conn
            .prepare_cached(
                "SELECT p.id, p.author,
                        (SELECT t.signed FROM tombstones t
                         WHERE t.id = p.post AND t.actor = p.author),
                        (SELECT d.signed FROM community_records d
                         JOIN community_placements q ON q.id = d.target
                         WHERE q.community = p.community AND q.thread = p.thread
                           AND q.author = p.author AND d.kind = 'delete' AND d.with_target
                           AND d.actor <> p.author
                         ORDER BY d.seq LIMIT 1)
                 FROM community_placements p
                 WHERE p.community = ?1
                   AND NOT EXISTS (SELECT 1 FROM community_records d
                                   WHERE d.target = p.id AND d.kind = 'delete'
                                     AND (d.actor = p.author OR d.with_target))",
            )?
            .query_map(params![community.to_string()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut due = Vec::new();
        for (id, author, ordinary, carried) in rows {
            let proof = match (ordinary, carried) {
                (Some(signed), _) => serde_json::from_str(&signed).context("corrupt tombstone")?,
                (None, Some(signed)) => {
                    let Some(CommunityBody::Delete(d)) = Some(parsed(&signed)?.body) else {
                        continue;
                    };
                    match d.proof {
                        Some(proof) => *proof,
                        None => continue,
                    }
                }
                (None, None) => continue,
            };
            due.push(Uncarried {
                placement: id.parse()?,
                author: author.parse()?,
                proof,
            });
        }
        Ok(due)
    }

    /// The withdrawal that travels beside the placement `id` in a `get`
    /// answer (6.3): its author's, the lowest ID if there are several, as
    /// the chain takes it. The asking node takes both together, so a
    /// placement that comes without its post says why.
    pub(crate) fn community_withdrawal_beside(
        &self,
        community: &CommunityId,
        id: &ObjectId,
    ) -> Result<Option<SignedObject>> {
        let json: Option<String> = self
            .conn()
            .prepare_cached(
                "SELECT w.signed FROM community_kept_with k
                 JOIN community_records w ON w.id = k.record
                 JOIN community_records r ON r.id = k.needs
                 WHERE k.needs = ?1 AND r.community = ?2 AND r.kind = 'placement'
                   AND w.kind = 'placement_withdrawal' AND w.actor = r.actor
                 ORDER BY w.id LIMIT 1",
            )?
            .query_row(params![id.to_string(), community.to_string()], |r| r.get(0))
            .optional()?;
        json.map(|j| serde_json::from_str(&j).context("corrupt community record"))
            .transpose()
    }

    /// Whether `thread` of `community` is closed to a reply dated `t`.
    pub(crate) fn thread_closed_at(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
        t: i64,
    ) -> Result<bool> {
        closed_at(&self.conn(), community, thread, t)
    }

    /// The last link of `thread`'s chain of closures and reopenings: what
    /// a moderator's next one names.
    pub(crate) fn closing_end(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
    ) -> Result<Option<ClosingLink>> {
        let links = closings(&self.conn(), &community.to_string(), &thread.to_string())?;
        Ok(closing::chain(&links).pop())
    }

    /// How many tombstones of deleted posts `community` keeps.
    #[cfg(test)]
    pub(crate) fn post_tombstones(&self, community: &CommunityId) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT COUNT(*) FROM community_reply_tombstones WHERE community = ?1 AND post",
            params![community.to_string()],
            |r| r.get(0),
        )?)
    }
}

/// Whether `payload` is a community delete whose proof `verify` passes,
/// or one with none: the post's own signed delete is checked as the
/// record that carries it is (6.0g).
pub(super) fn verify_proof(
    payload: &Payload,
    verify: &impl Fn(&SignedObject) -> Result<Payload>,
) -> Result<()> {
    if let Payload::Community(record) = payload
        && let CommunityBody::Delete(d) = &record.body
        && let Some(proof) = &d.proof
    {
        verify(proof).context("the post's own delete, carried as a proof, doesn't check")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        Attachment, BlobHash, MediaKind,
        closing::{ThreadClosure, ThreadReopening},
        community::{CommunityDelete, Scope},
        placement::PlacementWithdrawal,
        types::Delete,
    };

    use super::*;
    use crate::community::Received;
    use crate::db::community::Draw;
    use crate::db::community_placements::tests::{
        HOUR, at, essential_bytes, held, node, place, post_with, receipt, refused, served, take,
        take_placed, waiting, writer,
    };
    use crate::db::community_replies::HeldReply;
    use crate::db::community_replies::tests::{
        Said, Talk, declare, from_peer, hear, hear_with, say, take_back, talk,
    };
    use crate::db::community_walk::tests::{key, sign_at};
    use tempfile::TempDir;

    const MINUTE: i64 = 60 * 1000;

    fn photo(byte: u8) -> Attachment {
        Attachment {
            kind: MediaKind::Image,
            media_type: "image/webp".into(),
            blob: BlobHash::from_bytes([byte; 32]),
            size: 4_000,
            width: 4,
            height: 3,
            duration_ms: None,
            name: None,
            thumbnail: None,
            profile: "v1".into(),
        }
    }

    /// Gardeners, with Bob's post "Tomatoes" and its photo, placed by him
    /// on day 1.
    fn pictured() -> Talk {
        let mut t = talk();
        t.post = post_with(&t.w.bob, "Tomatoes", at(1), vec![photo(40)]);
        t.placed = place(&t.w.bob, t.w.c, &t.post, writer(), None, at(1));
        t.thread = osp_proto::community::thread_id(&t.w.c, &t.post.id());
        t
    }

    fn withdrawal(by: &SecretKey, t: &Talk, placed: &SignedObject, at: i64) -> SignedObject {
        let body = CommunityBody::PlacementWithdrawal(PlacementWithdrawal {
            placement: placed.id(),
        });
        sign_at(by, Some(t.w.c), body, at)
    }

    fn own_delete(by: &SecretKey, t: &Talk, placed: &SignedObject, at: i64) -> SignedObject {
        let body = CommunityBody::Delete(CommunityDelete::own(placed.id()));
        sign_at(by, Some(t.w.c), body, at)
    }

    /// The post's own signed delete (ADR 0019), as its author's node
    /// sends it to her followers.
    fn ordinary_delete(by: &SecretKey, post: &SignedObject, at: i64) -> SignedObject {
        SignedObject::sign(
            by,
            &Payload::Delete(Delete {
                actor: by.public(),
                object: post.id(),
                published: osp_proto::rfc3339_from_ms(at as u64),
            }),
        )
        .unwrap()
    }

    /// A carried delete of `placed`, signed with a key made for it.
    fn carried(
        n: u8,
        t: &Talk,
        placed: &SignedObject,
        proof: &SignedObject,
        at: i64,
    ) -> SignedObject {
        let body = CommunityBody::Delete(CommunityDelete {
            object: placed.id(),
            proof: Some(Box::new(proof.clone())),
        });
        sign_at(&key(200 + n), Some(t.w.c), body, at)
    }

    fn state(db: &Db, t: &Talk, author: &SecretKey) -> Option<PostState> {
        db.post_state(&t.w.c, &t.post.id(), &author.public())
            .unwrap()
    }

    fn post_here(db: &Db, placed: &SignedObject) -> bool {
        db.community_post_beside(&placed.id()).unwrap().is_some()
    }

    fn files_wanted(db: &Db, placed: &SignedObject) -> i64 {
        db.conn()
            .query_row(
                "SELECT COUNT(*) FROM community_media WHERE record = ?1",
                params![placed.id().to_string()],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn live(db: &Db, obj: &SignedObject) -> bool {
        db.conn()
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM community_live WHERE id = ?1)",
                params![obj.id().to_string()],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn confirm(db: &Db, t: &Talk, placed: &SignedObject, now: i64) {
        for witness in [&t.w.kim, &t.w.jo] {
            let r = receipt(witness, t.w.c, placed, now);
            take(db, &r, now).unwrap();
        }
        assert!(db.placement_state(&placed.id()).unwrap().unwrap().confirmed);
    }

    /// Jimmy, a subscriber, answers the post with an emoji, dated `at`.
    fn jimmy_says(t: &Talk, text: &str, at: i64) -> (Said, SignedObject) {
        let declaration = declare(&t.w.jimmy, t, at - HOUR);
        let said = say(&t.w.jimmy, t, None, &declaration, None, text, at);
        (said, declaration)
    }

    fn replies(db: &Db, t: &Talk) -> Vec<ObjectId> {
        db.thread_replies(&t.w.c, &t.thread)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect()
    }

    /// Bob takes his post out of the community and puts it back. While
    /// it's out, the node keeps the placement and none of the post; the
    /// thread and what Jimmy said stay, and a new reply is still taken.
    /// The second placement is the same thread, with the post again.
    #[test]
    fn a_post_taken_out_leaves_its_thread_and_is_put_back_by_a_new_placement() {
        let t = pictured();
        let (_dir, db) = node(&t.w);
        let now = at(1) + HOUR;
        take_placed(&db, &t.placed, &t.post, now).unwrap();
        confirm(&db, &t, &t.placed, now);
        let (first, declaration) = jimmy_says(&t, "\u{1F345}", now);
        hear_with(&db, &first, &declaration, now).unwrap();
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Shown));
        assert!(post_here(&db, &t.placed));
        assert_eq!(files_wanted(&db, &t.placed), 1);

        // Mallory can't take Bob's post out, nor Bob with a date before
        // the placement's.
        let out = withdrawal(&t.w.mallory, &t, &t.placed, at(1) + 2 * HOUR);
        refused(take(&db, &out, at(1) + 2 * HOUR), "by its author");
        let early = withdrawal(&t.w.bob, &t, &t.placed, at(1) - HOUR);
        refused(take(&db, &early, at(1) + 2 * HOUR), "dated after it");

        let out = withdrawal(&t.w.bob, &t, &t.placed, at(1) + 2 * HOUR);
        let now = at(1) + 2 * HOUR;
        assert_eq!(take(&db, &out, now).unwrap(), Received::Stored { woke: 0 });
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Withdrawn));
        // The post and its files are gone; the records aren't, and a
        // node that asks is sent the placement with the withdrawal.
        assert!(!post_here(&db, &t.placed));
        assert_eq!(files_wanted(&db, &t.placed), 0);
        assert!(held(&db, &t.placed) && served(&db, &t.w.c, &t.placed));
        assert!(served(&db, &t.w.c, &out));
        assert_eq!(
            db.community_withdrawal_beside(&t.w.c, &t.placed.id())
                .unwrap()
                .map(|w| w.id()),
            Some(out.id())
        );
        // Nothing of it is essential.
        let essential = essential_bytes(&db, &t.w.c);
        // The conversation survives: Jimmy's reply is here, and Kim's
        // answer to the withdrawn post is taken.
        assert_eq!(replies(&db, &t), [first.0.id()]);
        let kims = declare(&t.w.kim, &t, now);
        let answer = say(
            &t.w.kim,
            &t,
            None,
            &kims,
            Some(osp_proto::standing::IssuerBasis::Founding),
            "They were lovely.",
            now + MINUTE,
        );
        hear_with(&db, &answer, &kims, now + MINUTE).unwrap();
        assert_eq!(replies(&db, &t).len(), 2);
        // A witness signs nothing for a post that isn't here.
        assert!(
            db.placements_to_witness(&t.w.c, &t.w.alice.public(), now)
                .unwrap()
                .is_empty()
        );

        // He puts it back: a placement that names the withdrawal, with
        // the post beside it. One that names the first placement instead
        // is a fork, and the lower ID of the two would count.
        let now = at(1) + 4 * HOUR;
        let back = place(&t.w.bob, t.w.c, &t.post, writer(), Some(&out), now);
        assert_eq!(
            take_placed(&db, &back, &t.post, now).unwrap(),
            Received::Stored { woke: 0 }
        );
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Shown));
        assert!(post_here(&db, &back) && !post_here(&db, &t.placed));
        assert_eq!(files_wanted(&db, &back), 1);
        assert_eq!(files_wanted(&db, &t.placed), 0);
        assert_eq!(
            db.placements_of(&t.w.c, &t.post.id()).unwrap().len(),
            2,
            "one thread"
        );
        assert_eq!(replies(&db, &t).len(), 2);
        assert_eq!(essential_bytes(&db, &t.w.c), essential);
        // The owner's node names the right record for each step.
        assert_eq!(
            db.thread_end(&t.w.c, &t.post.id(), &t.w.bob.public())
                .unwrap()
                .map(|l| l.id),
            Some(back.id())
        );
        assert_eq!(
            db.check_withdraw(&t.w.c, &t.w.bob.public(), &t.post.id())
                .unwrap(),
            back.id()
        );
    }

    /// Bob deletes his post. Every placement of it he has here is marked,
    /// the post goes and the thread stays. A placement of the same post
    /// that comes later, with the post beside it, is stored without it
    /// and never shown: nothing puts a deleted post back.
    #[test]
    fn a_deleted_post_is_never_put_back_by_a_later_placement() {
        let t = pictured();
        let (_dir, db) = node(&t.w);
        let now = at(1) + HOUR;
        take_placed(&db, &t.placed, &t.post, now).unwrap();
        confirm(&db, &t, &t.placed, now);
        let (first, declaration) = jimmy_says(&t, "\u{1F345}", now);
        hear_with(&db, &first, &declaration, now).unwrap();
        let essential = essential_bytes(&db, &t.w.c);

        // Mallory's delete of Bob's placement is refused.
        let hers = own_delete(&t.w.mallory, &t, &t.placed, at(1) + 2 * HOUR);
        refused(take(&db, &hers, at(1) + 2 * HOUR), "by its author");

        let now = at(1) + 2 * HOUR;
        let gone = own_delete(&t.w.bob, &t, &t.placed, now);
        assert_eq!(take(&db, &gone, now).unwrap(), Received::Stored { woke: 0 });
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Deleted));
        assert!(!post_here(&db, &t.placed) && !live(&db, &t.placed));
        assert_eq!(files_wanted(&db, &t.placed), 0);
        // The record is still served, with its delete beside it, so a
        // node that joins later gets the thread's top as a deleted one.
        assert!(served(&db, &t.w.c, &t.placed) && served(&db, &t.w.c, &gone));
        assert_eq!(
            db.community_delete_beside(&t.w.c, &t.placed.id())
                .unwrap()
                .map(|d| d.id()),
            Some(gone.id())
        );
        // A placement's delete is held with it and isn't essential.
        assert_eq!(essential_bytes(&db, &t.w.c), essential);
        // The discussion goes on.
        assert_eq!(replies(&db, &t), [first.0.id()]);
        let second = say(
            &t.w.jimmy,
            &t,
            None,
            &declaration,
            None,
            "\u{1F622}",
            now + MINUTE,
        );
        assert_eq!(
            hear(&db, &second, now + MINUTE).unwrap(),
            Received::Stored { woke: 0 }
        );

        // The same post placed again, from a node of Bob's that hadn't
        // heard, or from a peer that hasn't: stored, marked, no post.
        let now = at(1) + 5 * HOUR;
        let again = place(&t.w.bob, t.w.c, &t.post, writer(), None, now);
        assert_eq!(
            take_placed(&db, &again, &t.post, now).unwrap(),
            Received::Stored { woke: 0 }
        );
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Deleted));
        assert!(!post_here(&db, &again) && !live(&db, &again));
        assert_eq!(files_wanted(&db, &again), 0);
        // Receipts change nothing.
        confirm(&db, &t, &again, now);
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Deleted));
        assert!(!post_here(&db, &again));
        assert_eq!(files_wanted(&db, &again), 0);
        // No witness signs for it, and Bob's own node won't place it.
        assert!(
            db.placements_to_witness(&t.w.c, &t.w.alice.public(), now)
                .unwrap()
                .is_empty()
        );
        let err = db
            .check_place(&t.w.c, &t.w.bob.public(), &t.post.id(), at(3))
            .unwrap_err();
        assert!(format!("{err:#}").contains("nothing puts a deleted post back"));
        assert_eq!(replies(&db, &t).len(), 2);
    }

    /// Kim's node holds Bob's ordinary delete of his post, and carries it
    /// into the community under a key made for that record. It counts as
    /// Bob's own. A second one is passed by, one whose proof someone else
    /// signed is refused, and one that comes before the placement waits
    /// for it and is taken with it.
    #[test]
    fn a_carried_delete_counts_by_the_posts_own_signed_delete() {
        let t = pictured();
        let (_dir, db) = node(&t.w);
        let now = at(1) + HOUR;
        take_placed(&db, &t.placed, &t.post, now).unwrap();
        let essential = essential_bytes(&db, &t.w.c);
        let bobs = ordinary_delete(&t.w.bob, &t.post, at(2));
        let now = at(2) + HOUR;

        // Mallory's own delete of Bob's post proves nothing, nor Bob's
        // delete of another post, nor a proof whose signature is broken.
        let hers = ordinary_delete(&t.w.mallory, &t.post, at(2));
        refused(
            from_peer(&db, &carried(1, &t, &t.placed, &hers, now), now),
            "the post's own signed",
        );
        let other = post_with(&t.w.bob, "Beans", at(1), Vec::new());
        let of_other = ordinary_delete(&t.w.bob, &other, at(2));
        refused(
            from_peer(&db, &carried(2, &t, &t.placed, &of_other, now), now),
            "the post's own signed",
        );
        // Bob's delete of this post, under the signature of his other.
        let mut forged = serde_json::to_value(&bobs).unwrap();
        forged["sig"] = serde_json::to_value(&of_other).unwrap()["sig"].clone();
        let forged: SignedObject = serde_json::from_value(forged).unwrap();
        assert!(forged.verify().is_err());
        refused(
            from_peer(&db, &carried(3, &t, &t.placed, &forged, now), now),
            "doesn't check",
        );
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Shown));

        let first = carried(4, &t, &t.placed, &bobs, now);
        assert_eq!(
            from_peer(&db, &first, now).unwrap(),
            Received::Stored { woke: 0 }
        );
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Deleted));
        assert!(!post_here(&db, &t.placed) && !live(&db, &t.placed));
        assert_eq!(essential_bytes(&db, &t.w.c), essential);
        assert!(served(&db, &t.w.c, &first));
        assert_eq!(
            db.community_delete_beside(&t.w.c, &t.placed.id())
                .unwrap()
                .map(|d| d.id()),
            Some(first.id())
        );
        // Carrying it is no work for anyone (6.0i). Carrying Bob's own
        // delete of a placement would be, as carrying the placement is.
        assert!(!db.community_work_to_carry(&first.id()).unwrap());
        assert!(db.community_work_to_carry(&t.placed.id()).unwrap());
        // The first is kept: another, and Bob's own, are passed by.
        let second = carried(5, &t, &t.placed, &bobs, now + MINUTE);
        assert_eq!(
            from_peer(&db, &second, now + MINUTE).unwrap(),
            Received::Unneeded
        );
        let own = own_delete(&t.w.bob, &t, &t.placed, now + MINUTE);
        assert_eq!(
            from_peer(&db, &own, now + MINUTE).unwrap(),
            Received::Unneeded
        );
        assert!(!held(&db, &second) && !held(&db, &own));

        // On a node that has neither: the carried delete comes first and
        // waits; the placement comes with its post and is stored without.
        let (_dir, jo) = node(&t.w);
        assert!(matches!(
            from_peer(&jo, &first, now).unwrap(),
            Received::Waiting { .. }
        ));
        // Five minutes later the placement comes, a day old: it goes by
        // its receipts, and the post beside it is never kept.
        let later = now + 5 * MINUTE;
        assert_eq!(
            db_take(&jo, &t.placed, &t.post, later),
            Received::Waiting {
                missing: Vec::new()
            }
        );
        assert_eq!(jo.post_tombstones(&t.w.c).unwrap(), 1);
        for witness in [&t.w.kim, &t.w.jo] {
            let r = receipt(witness, t.w.c, &t.placed, at(1) + HOUR);
            from_peer(&jo, &r, later).unwrap();
        }
        assert!(held(&jo, &t.placed) && held(&jo, &first));
        assert_eq!(state(&jo, &t, &t.w.bob), Some(PostState::Deleted));
        assert!(!post_here(&jo, &t.placed) && !live(&jo, &t.placed));
        assert_eq!(waiting(&jo), 0);
    }

    fn db_take(db: &Db, placed: &SignedObject, post: &SignedObject, now: i64) -> Received {
        db.receive_placement(placed, post, Some(key(99).public()), now, |o| o.verify())
            .unwrap()
    }

    /// A node that holds Bob's ordinary delete stops keeping the post at
    /// once, in every community where he placed it, and has what it needs
    /// to carry the delete there. One that holds the delete before the
    /// placement comes never keeps the post.
    #[test]
    fn the_posts_own_delete_takes_the_post_out_of_its_communities_at_once() {
        let t = pictured();
        let (_dir, db) = node(&t.w);
        let now = at(1) + HOUR;
        take_placed(&db, &t.placed, &t.post, now).unwrap();
        assert!(db.placements_to_delete(&t.w.c).unwrap().is_empty());
        let bobs = ordinary_delete(&t.w.bob, &t.post, at(2));
        let Ok(Payload::Delete(d)) = bobs.verify() else {
            panic!("not a delete");
        };
        // Not in an outbox this node syncs, and the post isn't among its
        // followed posts: it's kept all the same, for the placement.
        let kept = db
            .apply_delete(&bobs, &d, false, &t.w.kim.public())
            .unwrap();
        assert!(kept.is_some());
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Deleted));
        assert!(!post_here(&db, &t.placed) && !live(&db, &t.placed));
        assert_eq!(files_wanted(&db, &t.placed), 0);
        let due = db.placements_to_delete(&t.w.c).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].placement, t.placed.id());
        assert_eq!(due[0].proof.id(), bobs.id());
        // Once the carried delete is written there's nothing left to do.
        let now = at(2) + HOUR;
        take(&db, &carried(1, &t, &t.placed, &due[0].proof, now), now).unwrap();
        assert!(db.placements_to_delete(&t.w.c).unwrap().is_empty());

        // Jo's node follows Bob and has his delete first.
        let (_dir, jo) = node(&t.w);
        jo.apply_delete(&bobs, &d, true, &t.w.jo.public()).unwrap();
        assert_eq!(
            db_take(&jo, &t.placed, &t.post, at(1) + 2 * HOUR),
            Received::Stored { woke: 0 }
        );
        assert_eq!(state(&jo, &t, &t.w.bob), Some(PostState::Deleted));
        assert!(!post_here(&jo, &t.placed) && !live(&jo, &t.placed));
        assert_eq!(files_wanted(&jo, &t.placed), 0);
        assert_eq!(jo.placements_to_delete(&t.w.c).unwrap().len(), 1);

        // Lee's node follows Mallory, who signed a delete of Bob's post
        // before he did. It deletes nothing of his: the post in Gardeners
        // stays. Bob's own delete, when it comes, still takes it out,
        // though the node already keeps a tombstone under that ID.
        let (_dir, lee) = node(&t.w);
        take_placed(&lee, &t.placed, &t.post, at(1) + HOUR).unwrap();
        let hers = ordinary_delete(&t.w.mallory, &t.post, at(1) + 2 * HOUR);
        let Ok(Payload::Delete(m)) = hers.verify() else {
            panic!("not a delete");
        };
        lee.apply_delete(&hers, &m, true, &t.w.jo.public()).unwrap();
        assert_eq!(state(&lee, &t, &t.w.bob), Some(PostState::Shown));
        assert!(post_here(&lee, &t.placed));
        lee.apply_delete(&bobs, &d, true, &t.w.jo.public()).unwrap();
        assert_eq!(state(&lee, &t, &t.w.bob), Some(PostState::Deleted));
        assert!(!post_here(&lee, &t.placed) && !live(&lee, &t.placed));
    }

    /// What a node may be given, in the tests of arrival order.
    #[derive(Clone)]
    enum Item {
        Placed(SignedObject, SignedObject),
        Record(SignedObject),
    }

    fn give(db: &Db, item: &Item, now: i64) {
        match item {
            Item::Placed(placed, post) => {
                db_take(db, placed, post, now);
            }
            Item::Record(obj) => {
                from_peer(db, obj, now).unwrap();
            }
        }
    }

    /// What a node holds of Bob's post, to compare between nodes.
    fn picture(db: &Db, t: &Talk, placements: &[&SignedObject]) -> String {
        let each: Vec<String> = placements
            .iter()
            .map(|p| {
                let s = db.placement_state(&p.id()).unwrap();
                format!(
                    "{}:{:?}/post={}/live={}/files={}",
                    p.id().fmt_short(),
                    s.map(|s| s.confirmed),
                    post_here(db, p),
                    live(db, p),
                    files_wanted(db, p)
                )
            })
            .collect();
        format!(
            "{:?} {each:?} waiting={} tombstones={} replies={}",
            state(db, t, &t.w.bob),
            waiting(db),
            db.post_tombstones(&t.w.c).unwrap(),
            replies(db, t).len()
        )
    }

    /// Bob places his post, takes it out, puts it back, and then deletes
    /// it. A node that joins a week later is given the records in some
    /// order, each once, and goes by the receipts alone. Whatever the
    /// order, it ends with the same thread: before the delete the post
    /// stands by the second placement only, and after it nothing shows.
    #[test]
    fn nodes_given_the_same_records_in_any_order_hold_the_same_thread() {
        let t = pictured();
        let c = t.w.c;
        let first = t.placed.clone();
        let out = withdrawal(&t.w.bob, &t, &first, at(1) + 2 * HOUR);
        let back = place(&t.w.bob, c, &t.post, writer(), Some(&out), at(1) + 3 * HOUR);
        let mut items = vec![
            Item::Placed(first.clone(), t.post.clone()),
            Item::Record(receipt(&t.w.kim, c, &first, at(1) + HOUR)),
            Item::Record(receipt(&t.w.jo, c, &first, at(1) + HOUR)),
            Item::Record(out.clone()),
            Item::Placed(back.clone(), t.post.clone()),
            Item::Record(receipt(&t.w.kim, c, &back, at(1) + 4 * HOUR)),
            Item::Record(receipt(&t.w.jo, c, &back, at(1) + 4 * HOUR)),
        ];
        let now = at(8);
        let both = [&first, &back];
        let run = |items: &[Item], seed: u64| -> Vec<String> {
            let mut pictures = Vec::new();
            let mut draw = Draw(seed);
            for round in 0..24 {
                let mut order: Vec<Item> = items.to_vec();
                match round {
                    // As signed, and backwards.
                    0 => {}
                    1 => order.reverse(),
                    _ => {
                        for i in (1..order.len()).rev() {
                            order.swap(i, draw.below(i as u64 + 1) as usize);
                        }
                    }
                }
                let (_dir, db) = node(&t.w);
                for item in &order {
                    give(&db, item, now);
                }
                pictures.push(picture(&db, &t, &both));
            }
            pictures
        };

        let withdrawn_and_back = run(&items, 6301);
        for p in &withdrawn_and_back {
            assert_eq!(p, &withdrawn_and_back[0]);
        }
        assert!(
            withdrawn_and_back[0].starts_with("Some(Shown)"),
            "{}",
            withdrawn_and_back[0]
        );
        // The post is beside the second placement and not the first.
        let (_dir, db) = node(&t.w);
        for item in &items {
            give(&db, item, now);
        }
        assert!(post_here(&db, &back) && !post_here(&db, &first));
        assert_eq!(files_wanted(&db, &back), 1);
        assert_eq!(files_wanted(&db, &first), 0);

        // With Bob's delete of the post, carried by Kim's node.
        let bobs = ordinary_delete(&t.w.bob, &t.post, at(2));
        items.push(Item::Record(carried(1, &t, &back, &bobs, at(2) + HOUR)));
        let deleted = run(&items, 6302);
        for p in &deleted {
            assert_eq!(p, &deleted[0]);
        }
        assert!(deleted[0].starts_with("Some(Deleted)"), "{}", deleted[0]);
        assert!(!deleted[0].contains("post=true"), "{}", deleted[0]);
        assert!(deleted[0].contains("tombstones=0"), "{}", deleted[0]);
    }

    /// Jo's node joins late. An honest peer offers it Bob's placement
    /// without the post, and Kim's carried delete beside it; the node
    /// can't confirm the placement yet, and both wait out their 20
    /// minutes. Then a peer that hasn't heard of the delete offers the
    /// placement with its post and its receipts. The node takes the
    /// placement and never the post. On a node that was never offered the
    /// delete, the same records show the post: the control.
    #[test]
    fn a_node_that_joins_late_never_restores_a_post_it_checked_was_deleted() {
        let t = pictured();
        let c = t.w.c;
        let bobs = ordinary_delete(&t.w.bob, &t.post, at(2));
        let gone = carried(1, &t, &t.placed, &bobs, at(2) + HOUR);
        let receipts = [
            receipt(&t.w.kim, c, &t.placed, at(1) + HOUR),
            receipt(&t.w.jo, c, &t.placed, at(1) + HOUR),
        ];
        let (_dir, jo) = node(&t.w);
        let (_dir, control) = node(&t.w);

        let now = at(9);
        // The delete beside the placement goes through the checking path
        // first, as a pull hands them over.
        assert!(matches!(
            from_peer(&jo, &gone, now).unwrap(),
            Received::Waiting { .. }
        ));
        let came = jo.receive_community(&t.placed, Some(key(99).public()), now, |o| o.verify());
        assert!(matches!(came.unwrap(), Received::Waiting { .. }));
        assert_eq!(jo.post_tombstones(&c).unwrap(), 1);
        // On the control, the placement without its post and with no
        // reason is passed by, and nothing is kept of it.
        let came =
            control.receive_community(&t.placed, Some(key(99).public()), now, |o| o.verify());
        assert_eq!(came.unwrap(), Received::NotHeld { why: NO_POST });
        assert_eq!(control.post_tombstones(&c).unwrap(), 0);

        // Both waited out their 20 minutes.
        let now = now + 21 * MINUTE;
        jo.expire_community_pending(now).unwrap();
        assert_eq!(waiting(&jo), 0);
        assert!(!held(&jo, &t.placed) && !held(&jo, &gone));

        // The peer that hasn't heard.
        for db in [&jo, &control] {
            for r in &receipts {
                from_peer(db, r, now).unwrap();
            }
            db_take(db, &t.placed, &t.post, now);
            assert!(held(db, &t.placed));
        }
        assert_eq!(state(&control, &t, &t.w.bob), Some(PostState::Shown));
        assert!(post_here(&control, &t.placed));
        assert_eq!(files_wanted(&control, &t.placed), 1);

        assert_eq!(state(&jo, &t, &t.w.bob), Some(PostState::Deleted));
        assert!(!post_here(&jo, &t.placed) && !live(&jo, &t.placed));
        assert_eq!(files_wanted(&jo, &t.placed), 0);
        // The mark is on the placement now, and the tombstone isn't
        // needed while it's here.
        assert_eq!(jo.post_tombstones(&c).unwrap(), 0);

        // The placement's records are removed, and it comes again from
        // that peer: the tombstone the placement left keeps the post out.
        // (Today only a pause removes a placement, and a pause drops the
        // tombstones with everything else, 6.0a. This is the rule for
        // any other removal.)
        let conn = jo.conn();
        let tx = conn.unchecked_transaction().unwrap();
        for r in &receipts {
            crate::db::community_budget::remove_record(&tx, &c.to_string(), &r.id().to_string())
                .unwrap();
        }
        crate::db::community_budget::remove_record(&tx, &c.to_string(), &t.placed.id().to_string())
            .unwrap();
        tx.commit().unwrap();
        drop(conn);
        assert!(!held(&jo, &t.placed));
        assert_eq!(jo.post_tombstones(&c).unwrap(), 1);
        for r in &receipts {
            from_peer(&jo, r, now).unwrap();
        }
        db_take(&jo, &t.placed, &t.post, now);
        assert!(held(&jo, &t.placed));
        assert_eq!(state(&jo, &t, &t.w.bob), Some(PostState::Deleted));
        assert!(!post_here(&jo, &t.placed));
        assert_eq!(files_wanted(&jo, &t.placed), 0);
    }

    /// A placement that comes without its post is taken when a record
    /// that waits here says why: its withdrawal, or a later placement
    /// that names it. The thread comes out as on the node that sent it.
    #[test]
    fn a_placement_without_its_post_is_taken_when_what_waits_here_says_why() {
        let t = pictured();
        let c = t.w.c;
        let first = t.placed.clone();
        let out = withdrawal(&t.w.bob, &t, &first, at(1) + 2 * HOUR);
        let back = place(&t.w.bob, c, &t.post, writer(), Some(&out), at(1) + 3 * HOUR);
        let (_dir, jo) = node(&t.w);
        let now = at(9);
        let peer = Some(key(99).public());
        // As a pull takes a withdrawn placement: its withdrawal first,
        // then the placement, with no post.
        assert!(matches!(
            from_peer(&jo, &out, now).unwrap(),
            Received::Waiting { .. }
        ));
        let came = jo.receive_community(&first, peer, now, |o| o.verify());
        assert!(matches!(came.unwrap(), Received::Waiting { .. }));
        // The first placement was never confirmed. The second is, and
        // brings the first and the withdrawal in with it.
        db_take(&jo, &back, &t.post, now);
        for witness in [&t.w.kim, &t.w.jo] {
            from_peer(&jo, &receipt(witness, c, &back, at(1) + 4 * HOUR), now).unwrap();
        }
        assert!(held(&jo, &first) && held(&jo, &out) && held(&jo, &back));
        assert_eq!(waiting(&jo), 0);
        assert_eq!(state(&jo, &t, &t.w.bob), Some(PostState::Shown));
        assert!(post_here(&jo, &back) && !post_here(&jo, &first));
        // And each is served on, the first without a post.
        for obj in [&first, &out, &back] {
            assert!(served(&jo, &c, obj));
        }
    }

    /// A placement that comes without its post is never taken on its
    /// authority alone, however fresh (found on review). Bob, a Writer,
    /// placed his post three hours ago and has withdrawn it, or deleted
    /// it, since. A node is offered the placement without the post, with
    /// no receipts and no later placement. It can tell why the post is
    /// missing, so the placement may wait; it can't check whose post the
    /// placement names, so it isn't taken, and shows no thread. With two
    /// receipts it's taken, as withdrawn or deleted. The same placement
    /// with its post, on a node that knows of no withdrawal or delete, is
    /// taken on Bob's authority: the control.
    #[test]
    fn a_fresh_placement_without_its_post_is_not_taken_on_its_authority() {
        let t = pictured();
        let c = t.w.c;
        let now = at(1) + 3 * HOUR;
        let peer = Some(key(99).public());
        let receipts = [
            receipt(&t.w.kim, c, &t.placed, at(1) + HOUR),
            receipt(&t.w.jo, c, &t.placed, at(1) + HOUR),
        ];
        // The control: with its post, taken at once and shown.
        let (_dir, control) = node(&t.w);
        assert_eq!(
            db_take(&control, &t.placed, &t.post, now),
            Received::Stored { woke: 0 }
        );
        assert_eq!(state(&control, &t, &t.w.bob), Some(PostState::Shown));
        assert!(control.thread_shown(&c, &t.thread).unwrap());

        let out = withdrawal(&t.w.bob, &t, &t.placed, at(1) + 2 * HOUR);
        let own = own_delete(&t.w.bob, &t, &t.placed, at(1) + 2 * HOUR);
        let bobs = ordinary_delete(&t.w.bob, &t.post, at(1) + 2 * HOUR);
        let carried = carried(1, &t, &t.placed, &bobs, at(1) + 2 * HOUR);
        for (why, after) in [
            (&out, PostState::Withdrawn),
            (&own, PostState::Deleted),
            (&carried, PostState::Deleted),
        ] {
            let (_dir, db) = node(&t.w);
            // What says why comes first, as a pull hands it over.
            from_peer(&db, why, now).unwrap();
            let came = db
                .receive_community(&t.placed, peer, now, |o| o.verify())
                .unwrap();
            assert!(
                matches!(came, Received::Waiting { .. }),
                "{after:?}: {came:?}"
            );
            assert!(!held(&db, &t.placed), "{after:?}");
            assert!(!db.thread_shown(&c, &t.thread).unwrap(), "{after:?}");
            assert_eq!(state(&db, &t, &t.w.bob), None, "{after:?}");
            // Two members' receipts, and it's taken: without the post.
            for r in &receipts {
                from_peer(&db, r, now).unwrap();
            }
            assert!(held(&db, &t.placed), "{after:?}");
            assert_eq!(state(&db, &t, &t.w.bob), Some(after));
            assert!(!post_here(&db, &t.placed));
            assert_eq!(files_wanted(&db, &t.placed), 0);
        }

        // With nothing more, it waits out its 20 minutes and is gone.
        let (_dir, db) = node(&t.w);
        from_peer(&db, &out, now).unwrap();
        db.receive_community(&t.placed, peer, now, |o| o.verify())
            .unwrap();
        db.expire_community_pending(now + 21 * MINUTE).unwrap();
        assert_eq!(waiting(&db), 0);
        assert!(!held(&db, &t.placed) && !held(&db, &out));
    }

    /// Alice, who may place posts, signs a placement of Bob's post and
    /// takes it out. With the post beside it, it's refused. Without, the
    /// node can't hold it against the post's author, and doesn't take it
    /// on her authority: she opens no thread on his post that way. Two
    /// members who sign receipts for it could have it taken, which is
    /// the limit ADR 0049 states for any two who collude. Even then it's
    /// a chain of its own: Bob's post stands as it did, and her delete
    /// of hers deletes nothing of his.
    #[test]
    fn another_authors_placement_of_the_post_touches_nothing_of_its_authors() {
        let t = pictured();
        let c = t.w.c;
        let (_dir, db) = node(&t.w);
        let now = at(1) + HOUR;
        take_placed(&db, &t.placed, &t.post, now).unwrap();
        confirm(&db, &t, &t.placed, now);

        // With the post beside it, hers is refused: it isn't her post.
        let hers = place(&t.w.alice, c, &t.post, writer(), None, now);
        refused(
            take_placed(&db, &hers, &t.post, now),
            "by different identities",
        );
        // Without it, and with her withdrawal waiting to say why: fresh,
        // and she's a founder, and still it only waits.
        let out = withdrawal(&t.w.alice, &t, &hers, now + MINUTE);
        assert!(matches!(
            from_peer(&db, &out, now + MINUTE).unwrap(),
            Received::Waiting { .. }
        ));
        assert!(matches!(
            from_peer(&db, &hers, now + MINUTE).unwrap(),
            Received::Waiting { .. }
        ));
        assert!(!held(&db, &hers) && !held(&db, &out));
        assert_eq!(state(&db, &t, &t.w.alice), None);
        // On a node that holds nothing of Bob's, she has opened no thread.
        let (_dir, bare) = node(&t.w);
        from_peer(&bare, &out, now + MINUTE).unwrap();
        from_peer(&bare, &hers, now + MINUTE).unwrap();
        assert!(!bare.thread_shown(&c, &t.thread).unwrap());

        // Kim and Jo sign for it all the same.
        for witness in [&t.w.kim, &t.w.jo] {
            from_peer(&db, &receipt(witness, c, &hers, now + MINUTE), now + MINUTE).unwrap();
        }
        assert!(held(&db, &hers) && held(&db, &out));
        assert_eq!(state(&db, &t, &t.w.alice), Some(PostState::Withdrawn));
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Shown));
        assert!(post_here(&db, &t.placed));
        assert_eq!(files_wanted(&db, &t.placed), 1);

        let gone = own_delete(&t.w.alice, &t, &hers, now + 2 * MINUTE);
        from_peer(&db, &gone, now + 2 * MINUTE).unwrap();
        assert_eq!(state(&db, &t, &t.w.alice), Some(PostState::Deleted));
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Shown));
        assert!(post_here(&db, &t.placed) && live(&db, &t.placed));
        assert_eq!(files_wanted(&db, &t.placed), 1);
    }

    /// A placement's delete is kept with the placement and goes with it:
    /// it isn't essential, and when the placement's records are removed
    /// for room, what's left is a tombstone of the thread and its author.
    /// Under the bound on tombstones, replies' go before posts'.
    #[test]
    fn a_placements_delete_goes_with_it_and_its_tombstone_outlasts_replies() {
        let t = pictured();
        let c = t.w.c;
        let (_dir, db) = node(&t.w);
        let now = at(1) + HOUR;
        db.refresh_standing(&c, now).unwrap();
        take_placed(&db, &t.placed, &t.post, now).unwrap();
        let essential = essential_bytes(&db, &c);
        let gone = own_delete(&t.w.bob, &t, &t.placed, now + MINUTE);
        take(&db, &gone, now + MINUTE).unwrap();
        assert_eq!(essential_bytes(&db, &c), essential);
        // Bob's own delete of his placement is work to carry, as the
        // placement is.
        assert!(db.community_work_to_carry(&gone.id()).unwrap());
        assert_eq!(db.post_tombstones(&c).unwrap(), 0);

        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        // Neither is essential, so both go when the community's records
        // do. Today that's only at a pause, which drops the tombstones
        // too (6.0a); the tombstone here is what any other removal of a
        // deleted post's placement leaves behind.
        for id in [t.placed.id(), gone.id()] {
            crate::db::community_budget::remove_record(&tx, &c.to_string(), &id.to_string())
                .unwrap();
        }
        // Tombstones of replies, made before and after the post's.
        for (n, made) in [(1u8, 5), (2, 50_000_000_000_000i64)] {
            tx.execute(
                "INSERT INTO community_reply_tombstones
                     (community, target, actor, made_ms, newcomer)
                 VALUES (?1, ?2, ?3, ?4, 0)",
                params![
                    c.to_string(),
                    ObjectId::from_bytes([n; 32]).to_string(),
                    t.w.jimmy.public().to_string(),
                    made
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();
        drop(conn);
        assert!(!held(&db, &t.placed) && !held(&db, &gone));
        assert_eq!(db.post_tombstones(&c).unwrap(), 1);
        let left = |db: &Db| -> Vec<bool> {
            db.conn()
                .prepare(
                    "SELECT post FROM community_reply_tombstones WHERE community = ?1
                     ORDER BY made_ms",
                )
                .unwrap()
                .query_map(params![c.to_string()], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        assert_eq!(left(&db), [false, true, false]);
        // Room for one: both replies' go, the older and the newer, and
        // the post's stays.
        let half = crate::db::community_budget::TOMBSTONE_BYTES * 10;
        assert_eq!(db.discussion_round(&c, half).unwrap(), 2);
        assert_eq!(left(&db), [true]);
        db.discussion_bytes(&c).unwrap();
        // And a copy from a peer that hasn't heard is stored without the
        // post.
        db_take(&db, &t.placed, &t.post, now + 2 * MINUTE);
        assert!(held(&db, &t.placed) && !post_here(&db, &t.placed));
        assert_eq!(state(&db, &t, &t.w.bob), Some(PostState::Deleted));
    }

    /// The limit stated for 6.3: Mallory, nobody in the community, signs
    /// a placement of a post of hers and a delete of it. The node can't
    /// take the placement, and keeps a tombstone for it as it would for
    /// an honest author's: in the newcomers' part, where enough of them
    /// push out the oldest.
    #[test]
    fn a_strangers_placement_and_its_delete_leave_a_tombstone_in_the_newcomers_part() {
        let t = pictured();
        let c = t.w.c;
        let (_dir, db) = node(&t.w);
        let now = at(1) + HOUR;
        db.refresh_standing(&c, now).unwrap();
        let hers = post_with(&t.w.mallory, "Buy seeds", at(1), Vec::new());
        let placed = place(&t.w.mallory, c, &hers, writer(), None, at(1));
        let gone = own_delete(&t.w.mallory, &t, &placed, now);
        // Her delete first: it waits for what it deletes, as any delete
        // does from someone who is neither founder nor member.
        assert!(matches!(
            from_peer(&db, &gone, now).unwrap(),
            Received::Waiting { .. }
        ));
        assert_eq!(db.post_tombstones(&c).unwrap(), 0);
        // Then the placement, which nothing here lets the node take.
        assert!(matches!(
            db_take(&db, &placed, &hers, now),
            Received::Waiting { .. }
        ));
        assert!(!held(&db, &placed));
        let newcomers: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM community_reply_tombstones
                 WHERE community = ?1 AND post AND newcomer",
                params![c.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(newcomers, 1);
        db.discussion_bytes(&c).unwrap();
    }

    fn closure(by: &SecretKey, t: &Talk, after: Option<&SignedObject>, at: i64) -> SignedObject {
        let body = CommunityBody::ThreadClosure(ThreadClosure {
            thread: t.thread,
            after: after.map(|a| a.id()),
        });
        sign_at(by, Some(t.w.c), body, at)
    }

    fn reopening(by: &SecretKey, t: &Talk, closure: &SignedObject, at: i64) -> SignedObject {
        let body = CommunityBody::ThreadReopening(ThreadReopening {
            closure: closure.id(),
        });
        sign_at(by, Some(t.w.c), body, at)
    }

    /// Alice, the founder, closes Bob's thread and reopens it. Replies
    /// dated before the closure are in, whenever they come; those dated
    /// from it to the reopening are out, on a node that had taken one
    /// too, with what was said under it; those dated from the reopening
    /// are in again. Only a moderator closes.
    #[test]
    fn a_closed_thread_takes_the_replies_dated_before_the_closure_and_no_others() {
        let t = pictured();
        let c = t.w.c;
        let (_dir, db) = node(&t.w);
        let now = at(1) + HOUR;
        take_placed(&db, &t.placed, &t.post, now).unwrap();
        let declaration = declare(&t.w.jimmy, &t, at(1));
        from_peer(&db, &declaration, now).ok();
        let said = |text: &str, under: Option<&Said>, at: i64| {
            say(&t.w.jimmy, &t, under, &declaration, None, text, at)
        };
        let before = said("\u{1F331}", None, at(1) + 2 * HOUR);
        let late = said("\u{1F345}", None, at(1) + 3 * HOUR);
        let during = said("\u{1F525}", None, at(2) + HOUR);
        let under_it = said("\u{1F44D}", Some(&during), at(2) + 2 * HOUR);
        let after = said("\u{1F33B}", None, at(3) + HOUR);
        let under_after = said("\u{1F44B}", Some(&during), at(3) + 2 * HOUR);

        hear_with(&db, &before, &declaration, at(1) + 2 * HOUR).unwrap();
        // This node took two replies before it heard of the closure.
        assert_eq!(
            hear(&db, &during, at(2) + HOUR).unwrap(),
            Received::Stored { woke: 0 }
        );
        assert_eq!(
            hear(&db, &under_it, at(2) + 2 * HOUR).unwrap(),
            Received::Stored { woke: 0 }
        );
        assert_eq!(replies(&db, &t).len(), 3);

        // Kim is a member and no moderator.
        let kims = closure(&t.w.kim, &t, None, at(2));
        refused(from_peer(&db, &kims, at(2) + 3 * HOUR), "isn't a moderator");

        let closed = closure(&t.w.alice, &t, None, at(2));
        let now = at(2) + 3 * HOUR;
        assert_eq!(
            from_peer(&db, &closed, now).unwrap(),
            Received::Stored { woke: 0 }
        );
        assert!(served(&db, &c, &closed));
        assert_eq!(
            replies(&db, &t),
            [before.0.id()],
            "the two dated after it went"
        );
        assert!(db.thread_closed_at(&c, &t.thread, now).unwrap());
        assert!(!db.thread_closed_at(&c, &t.thread, at(2) - 1).unwrap());
        // Offered again, they're not held, and not refused.
        assert_eq!(
            hear(&db, &during, now).unwrap(),
            Received::NotHeld { why: CLOSED }
        );
        // One dated before the closure is taken a week later.
        assert_eq!(
            hear(&db, &late, at(9)).unwrap(),
            Received::Stored { woke: 0 }
        );
        assert_eq!(replies(&db, &t).len(), 2);
        // Nothing here is essential.
        let essential = essential_bytes(&db, &c);

        // Reopened on day 3: the node lists discussion again, and what's
        // dated from then on is in. What was said while it was closed
        // stays out, and so does an answer to it, whatever its date.
        db.conn()
            .execute(
                "INSERT INTO community_cursors (peer, community, scope, after_seq, epoch)
                 VALUES ('p', ?1, 'discussion', 7, 'e'), ('p', ?1, 'content', 7, 'e')",
                params![c.to_string()],
            )
            .unwrap();
        let open = reopening(&t.w.alice, &t, &closed, at(3));
        refused(
            from_peer(
                &db,
                &reopening(&t.w.alice, &t, &closed, at(2) - HOUR),
                at(9),
            ),
            "dated after it",
        );
        assert_eq!(
            from_peer(&db, &open, at(9)).unwrap(),
            Received::Stored { woke: 0 }
        );
        let cursors: Vec<String> = db
            .conn()
            .prepare("SELECT scope FROM community_cursors WHERE community = ?1")
            .unwrap()
            .query_map(params![c.to_string()], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(cursors, ["content"]);
        assert!(!db.thread_closed_at(&c, &t.thread, at(9)).unwrap());
        assert_eq!(
            hear(&db, &after, at(9)).unwrap(),
            Received::Stored { woke: 0 }
        );
        assert_eq!(
            hear(&db, &during, at(9)).unwrap(),
            Received::NotHeld { why: CLOSED }
        );
        assert!(matches!(
            hear(&db, &under_after, at(9)).unwrap(),
            Received::Waiting { .. }
        ));
        assert_eq!(replies(&db, &t).len(), 3);
        assert_eq!(essential_bytes(&db, &c), essential);

        // A second closure names the reopening, and the owner's node
        // reads the chain's end for the next link.
        let again = closure(&t.w.alice, &t, Some(&open), at(4));
        refused(
            from_peer(&db, &closure(&t.w.alice, &t, Some(&closed), at(4)), at(9)),
            "follows a reopening",
        );
        assert_eq!(
            from_peer(&db, &again, at(9)).unwrap(),
            Received::Stored { woke: 0 }
        );
        assert_eq!(
            db.closing_end(&c, &t.thread).unwrap().map(|l| l.id),
            Some(again.id())
        );
        assert!(db.thread_closed_at(&c, &t.thread, at(9)).unwrap());
        // `after`, dated on day 3, was said while it was open: it stays.
        assert_eq!(replies(&db, &t).len(), 3);
    }

    /// A closure, a reopening and a second closure, and the replies
    /// around them, reach three nodes in different orders. All three
    /// hold the same replies.
    #[test]
    fn closures_and_replies_in_any_order_leave_the_same_replies() {
        let t = pictured();
        let declaration = declare(&t.w.jimmy, &t, at(1));
        let said = |text: &str, at: i64| say(&t.w.jimmy, &t, None, &declaration, None, text, at);
        let closed = closure(&t.w.alice, &t, None, at(2));
        let open = reopening(&t.w.alice, &t, &closed, at(3));
        let again = closure(&t.w.alice, &t, Some(&open), at(4));
        let all = [
            said("\u{1F331}", at(1) + 2 * HOUR),
            said("\u{1F525}", at(2) + HOUR),
            said("\u{1F33B}", at(3) + HOUR),
            said("\u{1F342}", at(4) + HOUR),
        ];
        let links = [&closed, &open, &again];
        let mut expected = vec![all[0].0.id(), all[2].0.id()];
        expected.sort();
        let mut held_by = Vec::new();
        let mut draw = Draw(6303);
        for round in 0..12 {
            let (_dir, db) = node(&t.w);
            take_placed(&db, &t.placed, &t.post, at(1) + HOUR).unwrap();
            from_peer(&db, &declaration, at(1) + HOUR).ok();
            // Links and replies, interleaved by the draw; a link that
            // comes before the one it names waits for it.
            let mut order: Vec<usize> = (0..7).collect();
            if round == 1 {
                order.reverse();
            } else if round > 1 {
                for i in (1..order.len()).rev() {
                    order.swap(i, draw.below(i as u64 + 1) as usize);
                }
            }
            for i in order {
                match i {
                    0..=2 => {
                        from_peer(&db, links[i], at(9)).unwrap();
                    }
                    _ => {
                        hear_with(&db, &all[i - 3], &declaration, at(9)).unwrap();
                    }
                }
            }
            assert_eq!(waiting(&db), 0, "round {round}");
            // Never a reply that's out. One that's in may have gone while
            // the node knew of the closure and not yet of the reopening.
            let here = replies(&db, &t);
            assert!(here.iter().all(|id| expected.contains(id)), "round {round}");
            // The reopening made the node list the discussion again, and
            // its peers offer what they hold.
            for reply in &all {
                hear(&db, reply, at(9)).unwrap();
            }
            let mut here = replies(&db, &t);
            here.sort();
            held_by.push(here);
        }
        for (round, here) in held_by.iter().enumerate() {
            assert_eq!(here, &expected, "round {round}");
        }
    }

    /// One record of a generated thread, as a peer offers it.
    #[derive(Clone)]
    enum Offer {
        Placed(SignedObject, SignedObject),
        Record(SignedObject),
        /// A reply with its text beside it, and its author's declaration.
        Said(Said, SignedObject),
    }

    /// A reply of a generated thread, and what its dates say becomes of
    /// it.
    struct Line {
        said: Said,
        author: usize,
        /// Signed while the thread was open, under nothing that's out.
        stays: bool,
        /// Its author's delete, where there is one.
        gone: Option<SignedObject>,
    }

    /// A thread somebody drew: what was signed, in the order it was
    /// signed, and what a node that holds all of it should show.
    struct Generated {
        t: Talk,
        offers: Vec<Offer>,
        lines: Vec<Line>,
        placements: Vec<SignedObject>,
        /// The record that deletes Bob's post, where he deleted it.
        deleted: Option<SignedObject>,
        post: PostState,
        closed: bool,
        /// When the nodes are offered it.
        end: i64,
    }

    const REACTIONS: [&str; 6] = [
        "\u{1F331}",
        "\u{1F345}",
        "\u{1F525}",
        "\u{1F33B}",
        "\u{1F44D}",
        "\u{1F44B}",
    ];

    /// Bob's post in Gardeners and about a week of what follows, drawn
    /// from `seed`: Kim, Jo and Bob, founding members, write replies, and
    /// Jimmy, a subscriber, reacts; each under the post or under any
    /// earlier reply. Some take a reply back. Alice closes the thread and
    /// reopens it, and people whose nodes haven't heard go on answering.
    /// Bob takes the post out and puts it back. In two seeds of three he
    /// deletes it at the end: with his own delete of the placement, or by
    /// the post's own delete, which Kim's node carries in.
    fn generated(seed: u64) -> Generated {
        let t = pictured();
        let c = t.w.c;
        let mut draw = Draw(seed);
        let people = [&t.w.kim, &t.w.jo, &t.w.bob, &t.w.jimmy];
        let declarations = people.map(|k| declare(k, &t, at(1)));
        let witnessed = |offers: &mut Vec<Offer>, placed: &SignedObject, at: i64| {
            for witness in [&t.w.kim, &t.w.jo] {
                offers.push(Offer::Record(receipt(witness, c, placed, at)));
            }
        };
        let mut offers = vec![Offer::Placed(t.placed.clone(), t.post.clone())];
        witnessed(&mut offers, &t.placed, at(1) + HOUR);
        let mut lines: Vec<Line> = Vec::new();
        let mut placements = vec![t.placed.clone()];
        // Closures and reopenings in turn: an odd number is a closed
        // thread.
        let mut links: Vec<SignedObject> = Vec::new();
        let mut out: Option<SignedObject> = None;
        let mut jimmys = (0, 0);
        let mut now = at(1) + 2 * HOUR;
        for step in 0..48 {
            now += (1 + draw.below(3) as i64) * HOUR + draw.below(50) as i64 * MINUTE;
            let closed = links.len() % 2 == 1;
            match draw.below(100) {
                0..=14 if lines.iter().any(|l| l.gone.is_none()) => {
                    let kept: Vec<usize> = (0..lines.len())
                        .filter(|i| lines[*i].gone.is_none())
                        .collect();
                    let line = &mut lines[kept[draw.below(kept.len() as u64) as usize]];
                    let gone = take_back(people[line.author], &t, &line.said, now);
                    offers.push(Offer::Record(gone.clone()));
                    line.gone = Some(gone);
                }
                15..=26 => {
                    let link = match links.last() {
                        Some(last) if closed => reopening(&t.w.alice, &t, last, now),
                        last => closure(&t.w.alice, &t, last, now),
                    };
                    offers.push(Offer::Record(link.clone()));
                    links.push(link);
                }
                27..=34 => match out.take() {
                    Some(withdrawn) => {
                        let back = place(&t.w.bob, c, &t.post, writer(), Some(&withdrawn), now);
                        offers.push(Offer::Placed(back.clone(), t.post.clone()));
                        witnessed(&mut offers, &back, now + 10 * MINUTE);
                        placements.push(back);
                    }
                    None => {
                        let last = placements.last().unwrap();
                        let withdrawn = withdrawal(&t.w.bob, &t, last, now);
                        offers.push(Offer::Record(withdrawn.clone()));
                        out = Some(withdrawn);
                    }
                },
                _ => {
                    let mut author = draw.below(4) as usize;
                    // A subscriber's ten a day (6.0e) aren't what this
                    // test is about: Jimmy stays under them.
                    let day = now.div_euclid(24 * HOUR);
                    if author == 3 {
                        if jimmys.0 != day {
                            jimmys = (day, 0);
                        }
                        if jimmys.1 == 8 {
                            author = 0;
                        } else {
                            jimmys.1 += 1;
                        }
                    }
                    let under = (!lines.is_empty() && !draw.one_in(3))
                        .then(|| draw.below(lines.len() as u64) as usize);
                    let (basis, text) = if author == 3 {
                        let emoji = REACTIONS[draw.below(REACTIONS.len() as u64) as usize];
                        (None, emoji.to_string())
                    } else {
                        (
                            Some(osp_proto::standing::IssuerBasis::Founding),
                            format!("Line {step}"),
                        )
                    };
                    let said = say(
                        people[author],
                        &t,
                        under.map(|i| &lines[i].said),
                        &declarations[author],
                        basis,
                        &text,
                        now,
                    );
                    offers.push(Offer::Said(said.clone(), declarations[author].clone()));
                    lines.push(Line {
                        said,
                        author,
                        stays: !closed && under.is_none_or(|i| lines[i].stays),
                        gone: None,
                    });
                }
            }
        }
        let last = placements.last().unwrap();
        let deleted = match seed % 3 {
            0 => None,
            1 => Some(own_delete(&t.w.bob, &t, last, now + HOUR)),
            _ => {
                let bobs = ordinary_delete(&t.w.bob, &t.post, now + HOUR);
                Some(carried(1, &t, last, &bobs, now + 2 * HOUR))
            }
        };
        offers.extend(deleted.iter().cloned().map(Offer::Record));
        let post = match (&deleted, &out) {
            (Some(_), _) => PostState::Deleted,
            (None, Some(_)) => PostState::Withdrawn,
            (None, None) => PostState::Shown,
        };
        Generated {
            closed: links.len() % 2 == 1,
            t,
            offers,
            lines,
            placements,
            deleted,
            post,
            end: now + 3 * HOUR,
        }
    }

    /// Whether the node has the record, stored or waiting.
    fn has(db: &Db, obj: &SignedObject) -> bool {
        held(db, obj) || db.community_pending(&obj.id()).unwrap()
    }

    /// Whether the node has the reply's text where a reader or a peer
    /// could be given it: beside the stored reply.
    fn text_shown(db: &Db, said: &Said) -> bool {
        db.conn()
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM community_replies
                                WHERE id = ?1 AND (salt IS NOT NULL OR text IS NOT NULL))",
                params![said.0.id().to_string()],
                |r| r.get(0),
            )
            .unwrap()
    }

    impl Generated {
        fn offer(&self, db: &Db, i: usize, now: i64) {
            match &self.offers[i] {
                Offer::Placed(placed, post) => {
                    db_take(db, placed, post, now);
                }
                Offer::Record(obj) => {
                    from_peer(db, obj, now).unwrap();
                }
                // The node asks for a declaration only as what a reply
                // waits for, and is sent it then.
                Offer::Said(said, declaration) => {
                    if let Received::Waiting { missing } = hear(db, said, now).unwrap()
                        && missing.contains(&declaration.id())
                    {
                        from_peer(db, declaration, now).unwrap();
                    }
                }
            }
        }

        /// A node never shows or serves what it knows was deleted. For a
        /// reply: from the moment it has its author's delete, stored or
        /// waiting, the text isn't beside the reply. For Bob's post: from
        /// the moment it holds the delete and the placement the delete
        /// names, no placement of the post has the post beside it, is
        /// live, or wants its files.
        ///
        /// Two things this doesn't say, both as built. A delete a member
        /// signed is kept ahead of the placement it names, and until that
        /// placement comes the node can't tell which post it is of: an
        /// earlier placement of the same post that comes in between is
        /// shown until then. And a reply that waits here, for its thread
        /// or the reply above it, waits with the text that came beside
        /// it, though its delete is here: up to its 20 minutes, where no
        /// reader and no peer is given it, and never once it's stored.
        fn nothing_deleted_shows(&self, db: &Db, when: &str) {
            for line in &self.lines {
                if line.gone.as_ref().is_some_and(|gone| has(db, gone)) {
                    assert!(!text_shown(db, &line.said), "{when}");
                }
            }
            let named = self.placements.last().unwrap();
            if self.deleted.as_ref().is_some_and(|d| held(db, d)) && held(db, named) {
                for placed in &self.placements {
                    assert!(!post_here(db, placed) && !live(db, placed), "{when}");
                    assert_eq!(files_wanted(db, placed), 0, "{when}");
                }
            }
        }

        /// What a node's round does for the records that wait
        /// (`placements_round` in `community_placements.rs`).
        fn round(&self, db: &Db, now: i64) {
            let c = &self.t.w.c;
            db.retry_unproved(c, now, |o| o.verify()).unwrap();
            db.placements_round(c, now).unwrap();
            db.retry_replies(c, now, |o| o.verify()).unwrap();
            db.expire_community_pending(now).unwrap();
        }

        /// A node that's offered the records in `order`, with a round
        /// after every seventh, two minutes on, so the feed takes about
        /// as long as a record may wait. Half way it's shut down and
        /// started again, where `restart`.
        ///
        /// Then its peers offer all of it twice more, as its later pulls
        /// would, since by then some records have waited out their 20
        /// minutes. Once isn't enough: a round lets a declaration go that
        /// no held reply names, and a reply that still waited for
        /// something else then waits for the declaration, which it's sent
        /// when it's offered again. After that nothing waits.
        fn fed(&self, order: &[usize], restart: bool, name: &str) -> (TempDir, Db) {
            let (dir, mut db) = node(&self.t.w);
            let mut now = self.end;
            for (n, i) in order.iter().enumerate() {
                self.offer(&db, *i, now);
                self.nothing_deleted_shows(&db, &format!("{name}, offer {n}"));
                if n % 7 == 6 {
                    now += 2 * MINUTE;
                    self.round(&db, now);
                }
                if restart && n == order.len() / 2 {
                    drop(db);
                    db = Db::open(&dir.path().join("t.db")).unwrap();
                }
            }
            for pass in 0..2 {
                now += 2 * MINUTE;
                for i in order {
                    self.offer(&db, *i, now);
                    self.nothing_deleted_shows(&db, &format!("{name}, pass {pass}"));
                }
                self.round(&db, now);
            }
            self.round(&db, now + 21 * MINUTE);
            assert_eq!(waiting(&db), 0, "{name}");
            (dir, db)
        }

        /// What the node shows of the thread, and what it serves of the
        /// community's posts and discussion.
        fn picture(&self, db: &Db) -> Picture {
            let t = &self.t;
            let mut served = Vec::new();
            for scope in [Scope::Content, Scope::Discussion] {
                let listed = db.community_ids(&t.w.c, scope, 0, 10_000).unwrap();
                let mut ids: Vec<ObjectId> = listed.into_iter().map(|r| r.id).collect();
                ids.sort();
                served.push(ids);
            }
            Picture {
                post: state(db, t, &t.w.bob),
                posts_here: self.placements.iter().map(|p| post_here(db, p)).collect(),
                closed: db.thread_closed_at(&t.w.c, &t.thread, self.end).unwrap(),
                replies: db.thread_replies(&t.w.c, &t.thread).unwrap(),
                served,
            }
        }
    }

    #[derive(Debug, PartialEq)]
    struct Picture {
        post: Option<PostState>,
        /// For each placement, whether the post is kept beside it.
        posts_here: Vec<bool>,
        closed: bool,
        replies: Vec<HeldReply>,
        /// The IDs a peer is listed of posts, and of discussion.
        served: Vec<Vec<ObjectId>>,
    }

    /// Twelve generated threads, each offered to five nodes: as it was
    /// signed, backwards, and three times shuffled with one record in
    /// four offered twice; all but the first are restarted half way.
    ///
    /// The five end with the same thread and serve the same records. The
    /// thread is the one the records' dates say: the replies signed while
    /// it was open and under nothing that's out, in the order of their
    /// dates, each with its text unless its author took it back; and the
    /// post shown, withdrawn or deleted as Bob left it.
    ///
    /// And at no moment on the way does a node show what it knows was
    /// deleted, whatever came first (`nothing_deleted_shows`).
    #[test]
    fn generated_threads_in_any_order_twice_over_and_across_a_restart_are_the_same_thread() {
        for seed in 6400..6412 {
            let g = generated(seed);
            let n = g.offers.len();
            let mut draw = Draw(seed * 31 + 7);
            let mut pictures = Vec::new();
            for node in 0..5 {
                let mut order: Vec<usize> = (0..n).collect();
                match node {
                    0 => {}
                    1 => order.reverse(),
                    _ => {
                        for i in 0..n {
                            if draw.one_in(4) {
                                order.push(i);
                            }
                        }
                        for i in (1..order.len()).rev() {
                            order.swap(i, draw.below(i as u64 + 1) as usize);
                        }
                    }
                }
                let name = format!("seed {seed}, node {node}");
                let (_dir, db) = g.fed(&order, node > 0, &name);
                pictures.push((name, g.picture(&db)));
            }

            let first = &pictures[0].1;
            assert_eq!(first.post, Some(g.post), "seed {seed}");
            let last = g.placements.len() - 1;
            for (i, here) in first.posts_here.iter().enumerate() {
                let expected = g.post == PostState::Shown && i == last;
                assert_eq!(*here, expected, "seed {seed}, placement {i}");
            }
            assert_eq!(first.closed, g.closed, "seed {seed}");
            let expected: Vec<(ObjectId, Option<String>)> = g
                .lines
                .iter()
                .filter(|l| l.stays)
                .map(|l| {
                    let text = l.gone.is_none().then(|| l.said.1.text.clone());
                    (l.said.0.id(), text)
                })
                .collect();
            let held: Vec<(ObjectId, Option<String>)> = first
                .replies
                .iter()
                .map(|r| (r.id, r.text.clone()))
                .collect();
            assert_eq!(held, expected, "seed {seed}");
            for (name, picture) in &pictures[1..] {
                assert_eq!(picture, first, "{name}");
            }
        }
    }
}
