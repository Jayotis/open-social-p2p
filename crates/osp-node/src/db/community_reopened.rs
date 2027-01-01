//! After a thread is reopened: one more reading of each peer's list of
//! discussion, for the replies the reopening lets in (ADR 0049, amended
//! 2026-12-29).
//!
//! While a thread is closed a node passes by the replies dated from the
//! closure on, and lets go of those it had. Its cursor in each peer's list
//! moves past them. A reopening lets in the ones dated from it on, so the
//! node has to be offered those again, and nothing else: until this it
//! began every list again from its horizon.
//!
//! So a reopening leaves the cursors where they are, and each list that
//! was read before it is read once more, beside its cursor: from its
//! start to where the cursor was, asking only for what's dated after
//! [`dated_after`]. What a peer stored later than that place is the
//! cursor's own. The reading is four columns of the cursor's row, so it
//! goes with the cursor when a list starts over for another reason (more
//! room, a new epoch), and with the community.
//!
//! **A page counts as read only if no thread was reopened while it was
//! being read** ([`Before`]). What it passed by was judged by the closure
//! alone. Its cursor stays, and it's read again.
//!
//! **What a list offers again is counted once.** A node short of room
//! counts what each list offered and it couldn't take, and lists
//! discussion again once that much is free (`Db::discussion_pushed`). The
//! reading is offered the newest of that again, so it counts for itself,
//! and the larger of the two counts stands.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{community::CommunityId, reply};
use rusqlite::{OptionalExtension, Transaction, params};

use super::Db;

/// The migration for the amendment of 2026-12-29.
///
/// `community_cursors`, for discussion's lists only: `reopened_ms`, the
/// date a list is read once more from, null while it isn't;
/// `reopened_after`, the last place that reading got to; `reopened_tried`,
/// how far it was tried, as `tried_seq` is for the cursor;
/// `reopened_until`, where it ends; and `reopened_short`, the bytes it
/// found no room for, as `short_bytes` is for the list.
/// `community_discussion.reopenings`: how many of the community's
/// reopenings this node has stored. It only grows.
pub(super) const REOPENED_STEP: &str = "
    ALTER TABLE community_discussion ADD COLUMN reopenings INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_cursors ADD COLUMN reopened_ms INTEGER;
    ALTER TABLE community_cursors ADD COLUMN reopened_after INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_cursors ADD COLUMN reopened_tried INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_cursors ADD COLUMN reopened_until INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_cursors ADD COLUMN reopened_short INTEGER NOT NULL DEFAULT 0;";

/// The date to ask a peer with, for every reply that a reopening dated
/// `reopened_ms` lets in: a list gives what's dated after it.
///
/// A reply is in from the reopening's own date on, by the date it's
/// signed with. A peer dates it by its own clock where that's earlier,
/// and takes one signed at most [`reply::AHEAD_MS`] ahead of that clock.
/// So the earliest date a peer can have given one is that long before the
/// reopening, to the millisecond, and the millisecond before that is the
/// latest date to ask with.
fn dated_after(reopened_ms: i64) -> i64 {
    reopened_ms
        .saturating_sub(reply::AHEAD_MS)
        .saturating_sub(1)
}

/// A reopening of a thread of `community`, dated `reopened_ms`, was just
/// stored: every peer's list of discussion read so far is due to be read
/// once more. One that's being read once more already begins again, from
/// the earlier of the two dates.
///
/// It ends where the list was last tried, which is past its cursor while
/// that waits behind a record that waits: what was passed by in between
/// isn't fetched again for the cursor (`Db::community_tried`).
pub(super) fn read_again(tx: &Transaction, community: &str, reopened_ms: i64) -> Result<()> {
    tx.prepare_cached(
        "INSERT INTO community_discussion (community, reopenings) VALUES (?1, 1)
         ON CONFLICT (community) DO UPDATE SET reopenings = reopenings + 1",
    )?
    .execute(params![community])?;
    tx.prepare_cached(
        "UPDATE community_cursors
         SET reopened_ms = MIN(COALESCE(reopened_ms, ?2), ?2),
             reopened_after = 0, reopened_tried = 0, reopened_short = 0,
             reopened_until = MAX(after_seq, tried_seq)
         WHERE community = ?1 AND scope = 'discussion' AND MAX(after_seq, tried_seq) > 0",
    )?
    .execute(params![community, dated_after(reopened_ms)])?;
    Ok(())
}

/// What stood as a page of a peer's list of discussion was taken up. It's
/// given back with what the page came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Before {
    /// How many reopenings of the community's threads this node had
    /// stored. If there's one more by the end of the page, the page
    /// counts for nothing.
    pub reopenings: u64,
    /// The bytes this list had offered that found no room.
    pub short: u64,
}

/// How far a peer's list of discussion has been read once more
/// ([`Db::discussion_again`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Again {
    /// The date to ask with, if the horizon isn't later.
    pub since_ms: i64,
    /// The peer's epoch the places are in, which is its cursor's.
    pub epoch: String,
    /// The last place read.
    pub after: u64,
    /// How far it was tried: further than `after` while a record waits.
    pub tried: u64,
    /// The last place to read.
    pub until: u64,
}

/// A place in a list, as its column keeps it.
fn place(seq: u64) -> i64 {
    i64::try_from(seq).unwrap_or(i64::MAX)
}

/// The same, read.
fn seq(place: i64) -> u64 {
    place.max(0) as u64
}

impl Db {
    /// What stands as a page of `peer`'s list of `community`'s discussion
    /// is taken up, before anything on it is judged.
    pub(crate) fn discussion_before(
        &self,
        peer: &EndpointId,
        community: &CommunityId,
    ) -> Result<Before> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT COALESCE((SELECT reopenings FROM community_discussion
                                  WHERE community = ?2), 0),
                        COALESCE((SELECT short_bytes FROM community_cursors
                                  WHERE peer = ?1 AND community = ?2
                                    AND scope = 'discussion'), 0)",
            )?
            .query_row(params![peer.to_string(), community.to_string()], |r| {
                Ok(Before {
                    reopenings: seq(r.get(0)?),
                    short: seq(r.get(1)?),
                })
            })?)
    }

    /// Notes where this node's cursor in `peer`'s list of `community`'s
    /// discussion got to, in the peer's `epoch`, and that the list was
    /// tried as far as `tried`: every record up to there was fetched and
    /// settled, or waits. A cursor stays behind a record that waits, for
    /// its 20 minutes at most, and the list is read from there again each
    /// round. What was settled in between and isn't here, let go or
    /// refused for room, isn't fetched again (ADR 0049, 6.0f). `tried`
    /// goes with the cursor when the lists start again.
    ///
    /// False, and nothing is noted, if a thread was reopened since
    /// `before`: what the page found no room for isn't counted either,
    /// since it's read again. Nor is anything if the community isn't
    /// subscribed to any more: a pull that ends after an unsubscription
    /// leaves no cursor behind.
    pub(crate) fn set_discussion_cursor(
        &self,
        peer: &EndpointId,
        community: &CommunityId,
        after: u64,
        tried: u64,
        epoch: &str,
        before: Before,
    ) -> Result<bool> {
        let conn = self.conn();
        let noted = conn
            .prepare_cached(
                "INSERT INTO community_cursors
                     (peer, community, scope, after_seq, tried_seq, epoch)
                 SELECT ?1, ?2, 'discussion', ?3, ?4, ?5
                 WHERE EXISTS (SELECT 1 FROM community_subscriptions WHERE community = ?2)
                   AND COALESCE((SELECT reopenings FROM community_discussion
                                 WHERE community = ?2), 0) = ?6
                 ON CONFLICT (peer, community, scope)
                 DO UPDATE SET after_seq = excluded.after_seq, tried_seq = excluded.tried_seq,
                               epoch = excluded.epoch",
            )?
            .execute(params![
                peer.to_string(),
                community.to_string(),
                place(after),
                place(tried),
                epoch,
                place(before.reopenings)
            ])?;
        if noted == 0 {
            conn.prepare_cached(
                "UPDATE community_cursors SET short_bytes = MIN(short_bytes, ?3)
                 WHERE peer = ?1 AND community = ?2 AND scope = 'discussion'",
            )?
            .execute(params![
                peer.to_string(),
                community.to_string(),
                place(before.short)
            ])?;
        }
        Ok(noted > 0)
    }

    /// Where the one more reading of `peer`'s list of `community`'s
    /// discussion is, if one is due or under way, with what stands as its
    /// next page is asked for.
    pub(crate) fn discussion_again(
        &self,
        peer: &EndpointId,
        community: &CommunityId,
    ) -> Result<Option<(Again, Before)>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT reopened_ms, epoch, reopened_after, reopened_tried, reopened_until,
                        COALESCE((SELECT reopenings FROM community_discussion
                                  WHERE community = ?2), 0),
                        short_bytes
                 FROM community_cursors
                 WHERE peer = ?1 AND community = ?2 AND scope = 'discussion'
                   AND reopened_ms IS NOT NULL",
            )?
            .query_row(params![peer.to_string(), community.to_string()], |r| {
                Ok((
                    Again {
                        since_ms: r.get(0)?,
                        epoch: r.get(1)?,
                        after: seq(r.get(2)?),
                        tried: seq(r.get(3)?),
                        until: seq(r.get(4)?),
                    },
                    Before {
                        reopenings: seq(r.get(5)?),
                        short: seq(r.get(6)?),
                    },
                ))
            })
            .optional()?)
    }

    /// Notes how far that reading got: to its last place read and how far
    /// it was tried, or, with none, to its end. What the page found no
    /// room for since `before` is taken off the list's count, which has it
    /// already, and put to the reading's own. At the end the larger of the
    /// two is the list's.
    ///
    /// Nothing is noted if a thread was reopened since `before`: the
    /// reading began again then, and its count with it.
    pub(crate) fn set_discussion_again(
        &self,
        peer: &EndpointId,
        community: &CommunityId,
        to: Option<(u64, u64)>,
        before: Before,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (peer, community) = (peer.to_string(), community.to_string());
        let page: i64 = tx
            .prepare_cached(
                "SELECT MAX(short_bytes - ?3, 0) FROM community_cursors
                 WHERE peer = ?1 AND community = ?2 AND scope = 'discussion'",
            )?
            .query_row(params![peer, community, place(before.short)], |r| r.get(0))
            .optional()?
            .unwrap_or(0);
        tx.prepare_cached(
            "UPDATE community_cursors SET short_bytes = short_bytes - ?3
             WHERE peer = ?1 AND community = ?2 AND scope = 'discussion'",
        )?
        .execute(params![peer, community, page])?;
        let (after, tried) = to.unwrap_or_default();
        tx.prepare_cached(
            "UPDATE community_cursors
             SET reopened_ms = CASE WHEN ?3 THEN NULL ELSE reopened_ms END,
                 reopened_after = ?4, reopened_tried = ?5,
                 reopened_until = CASE WHEN ?3 THEN 0 ELSE reopened_until END,
                 short_bytes = CASE WHEN ?3 THEN MAX(short_bytes, reopened_short + ?7)
                                    ELSE short_bytes END,
                 reopened_short = CASE WHEN ?3 THEN 0 ELSE reopened_short + ?7 END
             WHERE peer = ?1 AND community = ?2 AND scope = 'discussion'
               AND reopened_ms IS NOT NULL
               AND COALESCE((SELECT reopenings FROM community_discussion
                             WHERE community = ?2), 0) = ?6",
        )?
        .execute(params![
            peer,
            community,
            to.is_none(),
            place(after),
            place(tried),
            place(before.reopenings),
            page
        ])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use iroh::EndpointId;
    use osp_proto::{ObjectId, community::Scope, reply::AHEAD_MS};
    use tempfile::TempDir;

    use super::*;
    use crate::{
        community::Received,
        db::{
            community::{Draw, all_rows, discussion_from, discussion_ids_sql},
            community_placements::tests::{HOUR, at},
            community_reading::tests::another,
            community_replies::tests::{Talk, from_peer, listening, talk},
            community_threads::tests::{closure, reopening},
            community_walk::tests::key,
        },
    };

    /// Jo's node, which subscribes to Gardeners and shows Bob's thread,
    /// and two peers it pulls from: Kim's node and Jimmy's.
    struct Jos {
        t: Talk,
        _dir: TempDir,
        db: Db,
        kim: EndpointId,
        jimmy: EndpointId,
    }

    fn jos() -> Jos {
        let t = talk();
        let (_dir, db) = listening(&t);
        Jos {
            t,
            _dir,
            db,
            kim: key(71).public(),
            jimmy: key(72).public(),
        }
    }

    impl Jos {
        /// A page of `peer`'s discussion was read to `after`, and tried
        /// to `tried`, with no reopening since it was asked for.
        fn read(&self, peer: &EndpointId, after: u64, tried: u64) {
            let before = self.before(peer);
            let noted = self
                .db
                .set_discussion_cursor(peer, &self.t.w.c, after, tried, "e", before);
            assert!(noted.unwrap());
        }

        /// What stands as a page of `peer`'s list is taken up now.
        fn before(&self, peer: &EndpointId) -> Before {
            self.db.discussion_before(peer, &self.t.w.c).unwrap()
        }

        fn reopenings(&self) -> u64 {
            self.before(&self.kim).reopenings
        }

        /// A page of the reading of Kim's list got as far as `to`, with
        /// `refused` bytes on it that found no room.
        fn read_again(&self, to: Option<(u64, u64)>, refused: u64) {
            let before = self.before(&self.kim);
            self.refused(refused);
            self.db
                .set_discussion_again(&self.kim, &self.t.w.c, to, before)
                .unwrap();
        }

        /// Kim's list offered `bytes` that find no room here.
        fn refused(&self, bytes: u64) {
            self.db
                .discussion_passed_for_room(&self.t.w.c, &self.kim, bytes)
                .unwrap();
        }

        /// What has to be free before discussion is listed again.
        fn short(&self) -> Option<u64> {
            self.db.discussion_pushed(&self.t.w.c).unwrap()
        }

        /// Where the cursor in `peer`'s discussion is, and how far the
        /// list was tried.
        fn cursor(&self, peer: &EndpointId) -> Option<(u64, u64)> {
            let (after, epoch) = self
                .db
                .community_cursor(peer, &self.t.w.c, Scope::Discussion)
                .unwrap()?;
            assert_eq!(epoch, "e");
            let tried = self
                .db
                .community_tried(peer, &self.t.w.c, Scope::Discussion);
            Some((after, tried.unwrap()))
        }

        fn again(&self, peer: &EndpointId) -> Option<Again> {
            let again = self.db.discussion_again(peer, &self.t.w.c).unwrap();
            again.map(|(again, _)| again)
        }

        /// Alice closes `thread` and opens it again on the dates given,
        /// and this node hears of both on day 9.
        fn reopened(&self, thread: &Talk, closed: i64, opened: i64) {
            let closed = closure(&thread.w.alice, thread, None, closed);
            self.hears(&closed);
            self.hears(&reopening(&thread.w.alice, thread, &closed, opened));
        }

        fn hears(&self, link: &osp_proto::SignedObject) {
            assert_eq!(
                from_peer(&self.db, link, at(9)).unwrap(),
                Received::Stored { woke: 0 }
            );
        }
    }

    /// The reading a list is due after a reopening dated `opened`, up to
    /// `until`.
    fn due(opened: i64, until: u64) -> Option<Again> {
        Some(Again {
            since_ms: opened - AHEAD_MS - 1,
            epoch: "e".into(),
            after: 0,
            tried: 0,
            until,
        })
    }

    /// The amendment's first rows: a closure changes no cursor and has
    /// nothing read again. A reopening changes no cursor either, and each
    /// list of discussion read before it is due to be read once more,
    /// with the date of the reopening less ten minutes and a millisecond,
    /// to where it was last tried. A list this node never read isn't due,
    /// nor is one it only noted a refusal of, nor another scope's.
    #[test]
    fn a_reopening_leaves_the_cursors_and_has_each_list_read_once_more_to_where_it_was() {
        let jo = jos();
        let c = jo.t.w.c;
        jo.read(&jo.kim, 7, 9);
        jo.read(&jo.jimmy, 3, 3);
        jo.db
            .set_community_cursor(&jo.kim, &c, Scope::Content, 5, "e")
            .unwrap();
        // Of this list only a refusal for want of room was noted.
        let refused_only = key(73).public();
        jo.db
            .discussion_since(&c, &jo.t.w.jo.public(), at(1))
            .unwrap();
        crate::db::community_discussion::note_short(
            &jo.db.conn(),
            &c.to_string(),
            Some(&refused_only),
            100,
        )
        .unwrap();

        let closed = closure(&jo.t.w.alice, &jo.t, None, at(2));
        jo.hears(&closed);
        assert_eq!(jo.reopenings(), 0);
        assert_eq!((jo.again(&jo.kim), jo.again(&jo.jimmy)), (None, None));

        jo.hears(&reopening(&jo.t.w.alice, &jo.t, &closed, at(3)));
        assert_eq!(jo.reopenings(), 1);
        assert_eq!(jo.cursor(&jo.kim), Some((7, 9)));
        assert_eq!(jo.cursor(&jo.jimmy), Some((3, 3)));
        assert_eq!(
            jo.db.community_cursor(&jo.kim, &c, Scope::Content).unwrap(),
            Some((5, "e".into()))
        );
        assert_eq!(jo.again(&jo.kim), due(at(3), 9));
        assert_eq!(jo.again(&jo.jimmy), due(at(3), 3));
        assert_eq!(jo.again(&refused_only), None);
        assert_eq!(jo.again(&key(74).public()), None);

        // Kim's list is read further by its cursor, which has nothing to
        // do with where the other reading ends.
        jo.read(&jo.kim, 20, 20);
        assert_eq!(jo.again(&jo.kim), due(at(3), 9));
        // The reading gets to 4, past a record at 6 tried already, and
        // then to its end. The cursor stays where it is.
        let read = |to| {
            jo.read_again(to, 0);
            jo.again(&jo.kim)
        };
        let part = Again {
            after: 4,
            tried: 6,
            ..due(at(3), 9).unwrap()
        };
        assert_eq!(read(Some((4, 6))), Some(part));
        assert_eq!(read(None), None);
        assert_eq!(jo.cursor(&jo.kim), Some((20, 20)));
        assert_eq!(jo.again(&jo.jimmy), due(at(3), 3), "each list by itself");
        // One that ended has no place left to go back to.
        assert_eq!(read(Some((4, 6))), None);
    }

    /// Two threads reopened one after the other, the second dated
    /// earlier, or later: a list being read once more for the first is
    /// read once more for both, from its start and from the earlier of
    /// the two dates, to where its cursor is by then.
    #[test]
    fn two_reopenings_are_read_for_together_from_the_earlier_date() {
        for (first, second) in [(at(4), at(3)), (at(3), at(4))] {
            let jo = jos();
            let beans = another(&jo.t, &jo.db, "Beans");
            jo.read(&jo.kim, 7, 9);
            jo.reopened(&jo.t, at(2), first);
            jo.read_again(Some((4, 6)), 0);
            jo.read(&jo.kim, 12, 12);
            jo.reopened(&beans, at(2), second);
            assert_eq!(jo.reopenings(), 2);
            assert_eq!(jo.again(&jo.kim), due(at(3), 12));
            assert_eq!(jo.cursor(&jo.kim), Some((12, 12)));
        }
    }

    /// A page of a list is asked for, and before what it came to is noted
    /// a thread is reopened: what the page passed by was judged by the
    /// closure alone. It counts for nothing, by the cursor or by the
    /// reading: neither moves, and a list read for the first time has no
    /// cursor yet.
    #[test]
    fn a_page_read_while_a_thread_was_reopened_counts_for_nothing() {
        let jo = jos();
        let c = jo.t.w.c;
        let beans = another(&jo.t, &jo.db, "Beans");
        jo.read(&jo.kim, 7, 7);
        let (kims, jimmys) = (jo.before(&jo.kim), jo.before(&jo.jimmy));
        jo.reopened(&jo.t, at(2), at(3));
        let note = |peer: &EndpointId, before: Before| {
            jo.db
                .set_discussion_cursor(peer, &c, 20, 20, "e", before)
                .unwrap()
        };
        assert!(!note(&jo.kim, kims));
        assert_eq!(jo.cursor(&jo.kim), Some((7, 7)));
        assert!(!note(&jo.jimmy, jimmys));
        assert_eq!(jo.cursor(&jo.jimmy), None);
        // Taken up after it, a page counts.
        assert!(note(&jo.kim, jo.before(&jo.kim)) && note(&jo.jimmy, jo.before(&jo.jimmy)));
        assert_eq!(jo.cursor(&jo.kim), Some((20, 20)));
        assert_eq!(jo.cursor(&jo.jimmy), Some((20, 20)));
        assert_eq!(jo.again(&jo.kim), due(at(3), 7));

        // The same for a page of the reading: it isn't over, and it
        // begins again.
        let (_, before) = jo.db.discussion_again(&jo.kim, &c).unwrap().unwrap();
        jo.reopened(&beans, at(2), at(4));
        jo.db
            .set_discussion_again(&jo.kim, &c, None, before)
            .unwrap();
        assert_eq!(jo.again(&jo.kim), due(at(3), 20));
        jo.read_again(None, 0);
        assert_eq!(jo.again(&jo.kim), None);
    }

    /// The reading is part of the cursor's row. Whatever has a list read
    /// from its start for all of it ends the reading: a new epoch of the
    /// peer's, room given back to discussion, a pause that ends, and an
    /// unsubscription, after which nothing is noted.
    #[test]
    fn whatever_starts_a_list_over_ends_its_reading() {
        type StartsOver = fn(&Jos);
        let over: [(&str, StartsOver); 4] = [
            ("a new epoch", |jo| {
                jo.db.discussion_list_restarted(&jo.t.w.c, &jo.kim).unwrap();
            }),
            ("room given back", |jo| {
                jo.db
                    .conn()
                    .execute(
                        "UPDATE community_discussion SET started = 1, pushed_from_ms = 1",
                        [],
                    )
                    .unwrap();
                assert!(jo.db.discussion_room_given(&jo.t.w.c, at(9)).unwrap());
            }),
            ("the end of a pause", |jo| {
                let conn = jo.db.conn();
                let tx = conn.unchecked_transaction().unwrap();
                crate::db::community_budget::reset_cursors(&tx, &jo.t.w.c.to_string()).unwrap();
                tx.commit().unwrap();
            }),
            ("an unsubscription", |jo| {
                jo.db.end_subscription(&jo.t.w.c).unwrap();
            }),
        ];
        for (what, over) in over {
            let jo = jos();
            jo.read(&jo.kim, 7, 9);
            jo.reopened(&jo.t, at(2), at(3));
            assert_eq!(jo.again(&jo.kim), due(at(3), 9));
            over(&jo);
            assert_eq!(jo.again(&jo.kim), None, "{what}");
        }
        let jo = jos();
        jo.db.end_subscription(&jo.t.w.c).unwrap();
        let noted = jo
            .db
            .set_discussion_cursor(&jo.kim, &jo.t.w.c, 7, 7, "e", Before::default());
        assert!(!noted.unwrap());
        assert_eq!(jo.cursor(&jo.kim), None);
    }

    /// Gives Jo's node a record of `community`'s discussion by Kim, dated
    /// `at`, at the place `seq` in its lists: a reply, or a delete of
    /// `target`. `live` as a record nobody deleted is. Written by hand,
    /// with nothing signed: only what a list is made from.
    fn talk_at(
        jo: &Jos,
        community: &CommunityId,
        seq: i64,
        at: i64,
        target: Option<ObjectId>,
        live: bool,
    ) -> ObjectId {
        let id = ObjectId::from_bytes(*blake3::hash(&seq.to_le_bytes()).as_bytes());
        let conn = jo.db.conn();
        let kind = target.map_or("reply", |_| "delete");
        let (id_text, c) = (id.to_string(), community.to_string());
        let kim = jo.t.w.kim.public().to_string();
        conn.prepare_cached(
            "INSERT INTO community_records
                 (id, seq, community, kind, scope, actor, published_ms, received_ms, signed,
                  bytes, target)
             VALUES (?1, ?2, ?3, ?4, 'discussion', ?5, ?6, ?6, '', 300, ?7)",
        )
        .unwrap()
        .execute(params![
            id_text,
            seq,
            c,
            kind,
            kim,
            at,
            target.map(|t| t.to_string())
        ])
        .unwrap();
        if live {
            conn.prepare_cached(
                "INSERT INTO community_live
                     (id, community, kind, scope, actor, published_ms, seq)
                 VALUES (?1, ?2, ?3, 'discussion', ?4, ?5, ?6)",
            )
            .unwrap()
            .execute(params![id_text, c, kind, kim, at, seq])
            .unwrap();
        }
        id
    }

    /// Jo's node with its lists read, so that it serves its own, and the
    /// next free place in them.
    fn serving() -> (Jos, i64) {
        let jo = jos();
        let next = {
            let conn = jo.db.conn();
            conn.execute("DELETE FROM community_catch_up", []).unwrap();
            conn.query_row("SELECT MAX(seq) + 1 FROM community_records", [], |r| {
                r.get(0)
            })
            .unwrap()
        };
        (jo, next)
    }

    /// A peer asked for its list from the start, for what's dated after a
    /// date, begins reading it further on (`discussion_from`), and lists
    /// what it lists read from its first record: the same records in the
    /// same order, a page of them or all. On rows made at random: replies
    /// and deletes of two communities, their places not in the order of
    /// their dates, with deletes dated before what they delete and listed
    /// before it. In short lists, in longer ones, and in ones as a real
    /// list is, whose dates go up along it and whose deletes are near what
    /// they delete: so that where to begin is found by the dates, from the
    /// list's start, and by each only when it looks further.
    #[test]
    fn a_dated_list_begins_further_on_and_gives_the_same_records() {
        let (jo, first) = serving();
        let c = jo.t.w.c;
        let elsewhere = CommunityId::from_bytes([9; 32]);
        let whole = discussion_ids_sql();
        let mut draw = Draw(6305);
        let (mut listed, mut further) = (0, 0);
        let mut ways = [0; 4];
        for round in 0..60 {
            // How many records, and by how much each is dated later than
            // the one before it, give or take 100.
            let (records, later) = [(40, 0), (400, 0), (1_200, 1)][round % 3];
            jo.db
                .conn()
                .execute_batch(
                    "BEGIN;
                     DELETE FROM community_records WHERE scope = 'discussion';
                     DELETE FROM community_live WHERE scope = 'discussion';",
                )
                .unwrap();
            let id_of =
                |seq: i64| ObjectId::from_bytes(*blake3::hash(&seq.to_le_bytes()).as_bytes());
            // Every fourth record is the other community's, and a delete
            // is of a record of its own: the store takes no other.
            for n in 0..records {
                let at = at(3) + n * later + draw.below(100) as i64;
                let fours = records / 4;
                let four = 4 * match later {
                    0 => draw.below(fours as u64) as i64,
                    _ => (n / 4 + draw.below(20) as i64 - 10).clamp(0, fours - 1),
                };
                let (community, target) = match n % 4 {
                    3 => (elsewhere, four + 3),
                    _ => (c, four + draw.below(3) as i64),
                };
                let target = draw.one_in(3).then(|| id_of(first + target));
                let live = target.is_none() && !draw.one_in(6);
                talk_at(&jo, &community, first + n, at, target, live);
            }
            jo.db.conn().execute_batch("COMMIT").unwrap();
            for _ in 0..12 {
                let dates = (records * later + 110) as u64;
                let since = at(3) + draw.below(dates) as i64 - 5;
                let limit = [1000, 3][draw.below(2) as usize];
                let rows = all_rows(
                    &jo.db.conn(),
                    &whole,
                    params![c.to_string(), "discussion", 0, limit, None::<String>, since],
                );
                let expected: Vec<ObjectId> = rows
                    .iter()
                    .map(|row| match &row[1] {
                        rusqlite::types::Value::Text(id) => id.parse().unwrap(),
                        other => panic!("{other:?}"),
                    })
                    .collect();
                let got: Vec<ObjectId> = jo
                    .db
                    .community_ids_by(&c, Scope::Discussion, 0, limit as usize, None, Some(since))
                    .unwrap()
                    .iter()
                    .map(|r| r.id)
                    .collect();
                assert_eq!(got, expected, "after {since}");
                listed += got.len();
                let from = discussion_from(&jo.db.conn(), &c.to_string(), since).unwrap();
                further += usize::from(from >= first && !got.is_empty());
                // The way it was found: among the first 100 by the dates or
                // from the start, or by one of them when it looked further.
                let dated: i64 = jo
                    .db
                    .conn()
                    .query_row(
                        "SELECT COUNT(*) FROM community_records
                         WHERE community = ?1 AND published_ms > ?2",
                        params![c.to_string(), since],
                        |r| r.get(0),
                    )
                    .unwrap();
                let way = if dated < 100 {
                    0
                } else if from + 1 < first + 100 {
                    1
                } else if dated < 400 {
                    2
                } else {
                    3
                };
                ways[way] += 1;
            }
        }
        assert!(listed > 1000, "{listed} records were listed in all");
        assert!(further > 100, "{further} lists began further on");
        assert!(ways.iter().all(|&n| n > 10), "{ways:?}");
    }

    /// What a list asked for from its start costs the peer that gives it,
    /// in steps of SQLite's engine, with `older` replies before the date
    /// and `dated` after it: that request, and an ordinary pull's from
    /// near the list's end. With each, how many it lists.
    fn cost_of_a_list(older: i64, dated: i64) -> [(usize, u64); 2] {
        const DAY: i64 = 24 * HOUR;
        let (jo, first) = serving();
        let c = jo.t.w.c;
        let opened = at(40);
        jo.db.conn().execute_batch("BEGIN").unwrap();
        for n in 0..older {
            let at = opened - 20 * DAY + n * (19 * DAY / older);
            talk_at(&jo, &c, first + n, at, None, true);
        }
        for n in 0..dated {
            talk_at(&jo, &c, first + older + n, opened + n, None, true);
        }
        jo.db.conn().execute_batch("COMMIT").unwrap();
        let end = u64::try_from(first + older + dated - 3).unwrap();
        [(0, opened - AHEAD_MS - 1), (end, opened - 30 * DAY)].map(|(after, since)| {
            jo.db.count_statements(true).unwrap();
            let listed = jo
                .db
                .community_ids_by(&c, Scope::Discussion, after, 1000, None, Some(since))
                .unwrap();
            let steps = jo.db.take_statements().values().map(|c| c.steps).sum();
            jo.db.count_statements(false).unwrap();
            (listed.len(), steps)
        })
    }

    /// What a request after a reopening costs the peer it's sent to: the
    /// same, step for step of SQLite's engine, behind 200 older replies
    /// and behind 20,000 (ADR 0052). So does an ordinary pull's, from near
    /// the list's end for what's inside its horizon.
    #[test]
    fn a_dated_list_costs_its_peer_the_same_behind_a_long_history() {
        let few = cost_of_a_list(200, 5);
        assert_eq!(few.map(|(listed, _)| listed), [5, 2]);
        assert_eq!(few, cost_of_a_list(20_000, 5));
    }

    /// Nor does the first page of a long list cost more the longer the
    /// list goes on: a newcomer's node asks a peer whose list begins a
    /// little before its horizon, and gets its thousand for the same
    /// steps with 2,000 to list and with 20,000.
    #[test]
    fn a_dated_lists_first_page_costs_its_peer_the_same_before_a_long_list() {
        let short = cost_of_a_list(100, 2_000);
        assert_eq!(short.map(|(listed, _)| listed), [1_000, 2]);
        assert_eq!(short, cost_of_a_list(100, 20_000));
    }

    /// A node short of room counts what a peer's list offered and it
    /// passed by or refused for want of room: that much has to be free
    /// before discussion is listed again (`Db::discussion_pushed`). Read
    /// once more after a reopening, the list offers the newest of it
    /// again, and it's refused again. That's the same talk: it isn't
    /// added to what the list counted, however often threads are
    /// reopened. What the reading refused beyond that is counted.
    #[test]
    fn what_a_list_offers_again_after_a_reopening_is_counted_once() {
        let jo = jos();
        let me = jo.t.w.jo.public();
        jo.db.discussion_since(&jo.t.w.c, &me, at(1)).unwrap();
        // Of Kim's list 1,000 bytes found no room.
        jo.refused(1_000);
        jo.read(&jo.kim, 7, 7);
        assert_eq!(jo.short(), Some(1_000));
        let mut thread = another(&jo.t, &jo.db, "Beans");
        for title in ["Peas", "Kale", "Leeks"] {
            jo.reopened(&thread, at(2), at(3));
            assert_eq!(jo.short(), Some(1_000), "that alone frees nothing");
            // The reading, in two pages: 300 of them are offered again,
            // and find no room again.
            jo.read_again(Some((4, 4)), 200);
            jo.read_again(None, 100);
            assert_eq!(jo.again(&jo.kim), None);
            assert_eq!(jo.short(), Some(1_000));
            thread = another(&jo.t, &jo.db, title);
        }
        // What the list offers after that is counted with it, before the
        // next reading and while one is under way.
        jo.refused(50);
        assert_eq!(jo.short(), Some(1_050));
        jo.reopened(&thread, at(2), at(3));
        jo.read_again(Some((4, 4)), 300);
        jo.refused(5);
        assert_eq!(jo.short(), Some(1_055));
        // And a reading that finds more without room than the list had:
        // some of it was passed by for the closure the first time.
        jo.read_again(Some((5, 5)), 1_700);
        assert_eq!(jo.short(), Some(2_000));
        jo.read_again(None, 0);
        assert_eq!(jo.short(), Some(2_000));
        // A thread reopened in the middle of a reading starts it over, and
        // what it had refused by then is offered and refused again.
        jo.reopened(&another(&jo.t, &jo.db, "Onions"), at(2), at(3));
        jo.read_again(Some((4, 4)), 1_500);
        jo.reopened(&another(&jo.t, &jo.db, "Garlic"), at(2), at(3));
        jo.read_again(None, 1_500);
        assert_eq!(jo.short(), Some(2_000));
    }

    /// The same for a page that counts for nothing, since a thread was
    /// reopened while it was read. What it found no room for is counted
    /// as the page is read again: for a list read before, for one read
    /// for the first time, and for the reading's own page.
    #[test]
    fn what_a_page_read_again_refuses_is_counted_once() {
        for read_before in [true, false] {
            let jo = jos();
            let (c, me) = (jo.t.w.c, jo.t.w.jo.public());
            jo.db.discussion_since(&c, &me, at(1)).unwrap();
            let had = if read_before { 1_000 } else { 0 };
            if read_before {
                jo.refused(had);
                jo.read(&jo.kim, 7, 7);
            }
            // A page: 200 bytes find no room, a thread is reopened, and
            // 300 more find none.
            let before = jo.before(&jo.kim);
            jo.refused(200);
            jo.reopened(&jo.t, at(2), at(3));
            jo.refused(300);
            let noted = jo
                .db
                .set_discussion_cursor(&jo.kim, &c, 20, 20, "e", before);
            assert!(!noted.unwrap());
            assert_eq!(jo.short(), Some(had));
            // Read again, the same find none.
            let before = jo.before(&jo.kim);
            jo.refused(500);
            let noted = jo
                .db
                .set_discussion_cursor(&jo.kim, &c, 20, 20, "e", before);
            assert!(noted.unwrap());
            assert_eq!(jo.short(), Some(had + 500));

            // A page of the reading, the same way. A list read for the
            // first time has none, so another thread is reopened.
            let beans = another(&jo.t, &jo.db, "Beans");
            jo.reopened(&beans, at(2), at(3));
            let (_, before) = jo.db.discussion_again(&jo.kim, &c).unwrap().unwrap();
            jo.refused(900);
            jo.reopened(&another(&jo.t, &jo.db, "Peas"), at(2), at(3));
            jo.refused(900);
            jo.db
                .set_discussion_again(&jo.kim, &c, Some((4, 4)), before)
                .unwrap();
            assert_eq!(jo.short(), Some(had + 500));
            assert_eq!(jo.again(&jo.kim), due(at(3), 20));
            jo.read_again(None, 400);
            assert_eq!(jo.short(), Some(had + 500));
        }
    }
}
