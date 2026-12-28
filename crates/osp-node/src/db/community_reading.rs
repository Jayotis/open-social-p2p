//! Reading a community's older discussion (ADR 0049, 6.4, with 6.0c, 6.0d
//! and 6.0h): what a node keeps about a thread its owner opened, and what
//! it tells her of a thread it doesn't hold whole.
//!
//! **Opening.** Jo's node lists replies dated after its horizon. When he
//! opens a thread, it asks a peer for the thread's records whatever their
//! date, a page at a time. `community_threads_read` keeps when he last
//! opened it, and whose list its pages are read from, and how far.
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
//! **What the owner is told** (6.0h). A node can't know of replies no
//! peer listed to it, so it never says a thread is complete. It says
//! since when it keeps replies, and whether part of this thread isn't
//! kept here: the thread began at or before the horizon, or the node let
//! one of its replies go for room, and it hasn't since read a peer's
//! list of the thread to its end with everything listed there held.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::community::{CommunityId, ThreadId};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::Db;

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

/// This node let a reply of `thread` go for room at `now`: part of the
/// thread isn't kept here, until a peer's list of it is read to its end
/// again.
pub(super) fn note_let_go(tx: &Transaction, community: &str, thread: &str, now: i64) -> Result<()> {
    tx.prepare_cached(
        "INSERT INTO community_threads_read (community, thread, let_go_ms) VALUES (?1, ?2, ?3)
         ON CONFLICT (community, thread) DO UPDATE SET let_go_ms = excluded.let_go_ms",
    )?
    .execute(params![community, thread, now])?;
    Ok(())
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
    /// When this node last let a reply of it go for room.
    pub let_go_ms: Option<i64>,
    /// When a peer's list of it was last read to its end, with all it
    /// listed held here.
    pub whole_ms: Option<i64>,
    /// Whose list its pages are read from.
    pub peer: Option<EndpointId>,
    /// The last place read in that list.
    pub after: u64,
    /// That list goes on.
    pub more: bool,
}

impl ThreadRead {
    /// Whether part of the thread isn't kept on this node, as far as it
    /// can know (6.0h): `began_ms` is the date of the thread's first
    /// placement held here, and `since_ms` the node's horizon.
    pub(crate) fn part_unkept(&self, began_ms: Option<i64>, since_ms: Option<i64>) -> bool {
        let before_horizon =
            matches!((began_ms, since_ms), (Some(began), Some(since)) if began <= since);
        let since_whole = match (self.whole_ms, self.let_go_ms) {
            (Some(whole), Some(let_go)) => whole >= let_go,
            (Some(_), None) => true,
            (None, _) => false,
        };
        (before_horizon || self.let_go_ms.is_some()) && !since_whole
    }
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
        type Row = (
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<String>,
            i64,
            bool,
        );
        let row: Option<Row> = self
            .conn()
            .prepare_cached(
                "SELECT opened_ms, let_go_ms, whole_ms, peer, after, more
                 FROM community_threads_read WHERE community = ?1 AND thread = ?2",
            )?
            .query_row(params![community.to_string(), thread.to_string()], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .optional()?;
        let Some((opened_ms, let_go_ms, whole_ms, peer, after, more)) = row else {
            return Ok(ThreadRead::default());
        };
        Ok(ThreadRead {
            opened_ms,
            let_go_ms,
            whole_ms,
            peer: peer.map(|p| p.parse()).transpose()?,
            after: after.max(0) as u64,
            more,
        })
    }

    /// `peer`'s list of `thread` was read up to `after`, and goes on or
    /// not. `from_start`: this reading began at the list's start.
    /// `all_held`: every record it named in this reading is held here.
    /// When a list ends with everything it named since its start held,
    /// the thread is whole here as far as that peer knows.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn thread_page_read(
        &self,
        community: &CommunityId,
        thread: &ThreadId,
        peer: &EndpointId,
        after: u64,
        more: bool,
        from_start: bool,
        all_held: bool,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let key = params![community.to_string(), thread.to_string()];
        let was: Option<(Option<String>, bool)> = tx
            .prepare_cached(
                "SELECT peer, clean FROM community_threads_read
                 WHERE community = ?1 AND thread = ?2",
            )?
            .query_row(key, |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((was_peer, was_clean)) = was else {
            return Ok(());
        };
        let same = was_peer.as_deref() == Some(peer.to_string().as_str());
        let clean = all_held && (from_start || (same && was_clean));
        tx.prepare_cached(
            "UPDATE community_threads_read
             SET peer = ?3, after = ?4, more = ?5, clean = ?6,
                 whole_ms = CASE WHEN ?7 THEN ?8 ELSE whole_ms END
             WHERE community = ?1 AND thread = ?2",
        )?
        .execute(params![
            community.to_string(),
            thread.to_string(),
            peer.to_string(),
            i64::try_from(after).unwrap_or(i64::MAX),
            more,
            clean,
            clean && !more,
            now
        ])?;
        tx.commit()?;
        Ok(())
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
mod tests {
    use osp_proto::community::thread_id;

    use super::*;
    use crate::db::community_discussion::Discussion;
    use crate::db::community_discussion::tests::{founding, room, since, size, taken};
    use crate::db::community_placements::tests::{
        HOUR, at, held, place, post, take_placed, world, writer,
    };
    use crate::db::community_replies::tests::{
        Said, Talk, declare, hear, hear_with, key_of_peer, listening, say, take_back, talk,
    };

    /// A second thread in Gardeners: Bob's `title`, placed on day 2.
    fn another(t: &Talk, db: &Db, title: &str) -> Talk {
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
        assert_eq!(db.thread_read(&c, &t.thread).unwrap().let_go_ms, None);

        // Nothing free, and the opened have room for three. A fourth,
        // under the beans, takes the place of the oldest under the
        // tomatoes, and a fifth of the next. Today's talk stays, and so
        // does the horizon.
        let three = room(2 * (3 * one + 8), 0);
        assert!(taken(&db, &b1, three, now));
        assert!(!held(&db, &a1.0) && held(&db, &a2.0) && held(&db, &a3.0));
        assert!(taken(&db, &b2, three, now));
        assert!(!held(&db, &a2.0) && held(&db, &a3.0));
        assert!(held(&db, &b1.0) && held(&db, &b2.0));
        assert!(held(&db, &a9.0) && held(&db, &c1.0) && held(&db, &c2.0));
        assert_eq!(since(&db, &t), Some(at(4)));
        assert!(db.discussion_pushed(&c).unwrap().is_none());
        assert_eq!(opened(&db, &t), 3 * one);
        let read = db.thread_read(&c, &t.thread).unwrap();
        assert_eq!(
            (read.opened_ms, read.let_go_ms),
            (Some(now - 2 * HOUR), Some(now))
        );
        assert!(read.part_unkept(Some(at(1)), Some(at(4))));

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
        let two = room(2 * (2 * one + 8), 0);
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
        assert_eq!(gave.removed, one);
        assert!(!held(&db, &b2.0) && held(&db, &b3.0) && held(&db, &c2.0));
    }

    /// 6.0h: what a node says of a thread. It never says one is complete:
    /// only whether part of it isn't kept here, as far as it knows.
    #[test]
    fn part_of_a_thread_is_unkept_until_a_peers_list_of_it_is_read_whole() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let c = t.w.c;
        let (lee, sam) = (
            key_of_peer(),
            iroh::SecretKey::from_bytes(&[98; 32]).public(),
        );
        let began = db.thread_began(&c, &t.thread).unwrap();
        assert_eq!(began, Some(at(1)));
        let read = |db: &Db| db.thread_read(&c, &t.thread).unwrap();

        // A thread that began after the horizon, with nothing let go.
        assert!(!read(&db).part_unkept(began, Some(at(0))));
        // No horizon: a founder's node.
        assert!(!read(&db).part_unkept(began, None));
        // It began at or before the horizon.
        assert!(read(&db).part_unkept(began, Some(at(1))));
        assert!(read(&db).part_unkept(began, Some(at(30))));

        // A page that isn't asked for by an owner's opening keeps nothing.
        db.thread_page_read(&c, &t.thread, &lee, 100, true, true, true, at(50))
            .unwrap();
        assert_eq!(read(&db), ThreadRead::default());

        // Opened: Lee's list read from its start, one page, more to come.
        db.thread_opened(&c, &t.thread, at(50)).unwrap();
        db.thread_page_read(&c, &t.thread, &lee, 100, true, true, true, at(50))
            .unwrap();
        let r = read(&db);
        assert_eq!((r.peer, r.after, r.more), (Some(lee), 100, true));
        assert!(r.part_unkept(began, Some(at(30))), "the list goes on");
        // Its end, with everything held.
        db.thread_page_read(&c, &t.thread, &lee, 150, false, false, true, at(51))
            .unwrap();
        let r = read(&db);
        assert_eq!(r.whole_ms, Some(at(51)));
        assert!(!r.part_unkept(began, Some(at(30))));

        // A reply of it goes for room: unkept again, until read again.
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        note_let_go(&tx, &c.to_string(), &t.thread.to_string(), at(52)).unwrap();
        tx.commit().unwrap();
        drop(conn);
        assert!(read(&db).part_unkept(began, Some(at(30))));
        assert!(
            read(&db).part_unkept(began, None),
            "on a founder's node too"
        );

        // Sam's list read from its middle to its end proves nothing: the
        // place was Lee's.
        db.thread_page_read(&c, &t.thread, &sam, 40, false, false, true, at(53))
            .unwrap();
        assert!(read(&db).part_unkept(began, Some(at(30))));
        // From its start with a record that found no room: not whole.
        db.thread_page_read(&c, &t.thread, &sam, 40, false, true, false, at(54))
            .unwrap();
        assert!(read(&db).part_unkept(began, Some(at(30))));
        // From its start to its end, all held.
        db.thread_page_read(&c, &t.thread, &sam, 40, false, true, true, at(55))
            .unwrap();
        assert!(!read(&db).part_unkept(began, Some(at(30))));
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
}
