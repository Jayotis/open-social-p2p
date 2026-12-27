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
                            WHERE target = ?2 AND actor = ?3 AND community = ?1)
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
/// it, each with when it came: those that name it, and those that name a
/// withdrawal of it that waits here too (6.3).
pub(super) fn later_waiting(
    conn: &Connection,
    community: &CommunityId,
    p: &PlacementFacts,
) -> Result<Vec<(PlacementFacts, i64)>> {
    let c = community.to_string();
    let arrived = |id: &ObjectId| -> Result<i64> {
        Ok(conn
            .prepare_cached("SELECT arrived_ms FROM community_pending WHERE id = ?1")?
            .query_row(params![id.to_string()], |r| r.get(0))?)
    };
    let mut later = Vec::new();
    for (id, record) in waiting_for(conn, &c, &p.id)? {
        if let Some(q) = PlacementFacts::of(id, &record) {
            if q.follows(p) {
                later.push((q, arrived(&id)?));
            }
        } else if let Some(w) = WithdrawalFacts::of(id, &record).filter(|w| w.withdraws(p)) {
            for (rid, back) in waiting_for(conn, &c, &w.id)? {
                if let Some(q) = PlacementFacts::of(rid, &back).filter(|q| q.returns_after(&w, p)) {
                    later.push((q, arrived(&rid)?));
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
