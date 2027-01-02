//! What the owner is told of their communities in Activity (ADR 0048 §5.7;
//! Doc 46, R8): which things get an entry, each once. What an entry says is
//! read when it's shown (`crate::community_told`), so nothing here keeps any
//! words.
//!
//! Membership earned and a leaving given up are noted where they happen, in
//! the same transaction (`db::membership_outbox`). So is what becomes of a
//! request for a sponsor (`db::community_asking`).
//!
//! **A reply to the owner** is noted as it's stored ([`note_answer`]), which
//! every reply is once, whichever way it came and however long it waited.
//! There's one entry for each thing answered, so a crowd of new identities
//! makes one line. What was here before and comes again isn't told again:
//! - a reply this node let go for room, by the list it keeps of those, and
//!   where that list fell back, every reply dated before it did;
//! - what it reads once more after it paused the community for room, which
//!   takes all its records: nothing dated before that pause;
//! - an old one its owner looked for.

use anyhow::Result;
use iroh::PublicKey;
use osp_proto::{
    ObjectId,
    community::{CommunityId, Scope, thread_id},
    placement::{UNCONFIRMED_FOR_MS, WITNESS_WITHIN_MS},
    reply::ReplyFacts,
    sponsorship::SponsorshipFacts,
    standing::{DAY_MS, Level, Status},
    writer,
};
use rusqlite::{OptionalExtension, Transaction, params};

use super::{
    Db, activity, blocks, community_asking, community_lists,
    community_standing::{self, StandingAt},
    community_threads::PostState,
    hide,
};

/// The migration for the last part of stage 6.6.
///
/// `community_subscriptions.tell_replies`: whether the owner is told of
/// replies to them there. `news_from_ms`: when the node last paused the
/// community for room, and let go of all its records. What's dated before
/// was here then, or might have been.
///
/// `activity.latest`: of an entry of who answered the owner, the last answer
/// noted.
///
/// The index finds the owner's own posts that wait for members' nodes among
/// all those never confirmed.
pub(super) const TELLING_STEP: &str = "
    ALTER TABLE community_subscriptions ADD COLUMN tell_replies INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE community_subscriptions ADD COLUMN news_from_ms INTEGER;
    ALTER TABLE activity ADD COLUMN latest TEXT;
    CREATE INDEX community_placements_unconfirmed
        ON community_placements (community, author, published_ms) WHERE confirmed = 0;
";

/// How long after a post's first day its author is told that too few
/// members' nodes saw it: what they signed in time may still be on its way.
const RECEIPTS_ON_THEIR_WAY_MS: i64 = 60 * 60 * 1000;

/// The reply `r`, which says `text` and isn't the owner's, passed its checks
/// at `now` and is about to be stored: they're told if it answers a post
/// published here or a reply of theirs, they want to know of that in this
/// community, and it's news (the module's notes). Nobody they blocked is
/// told of, and nothing the project's hide list holds.
///
/// It looks up what the reply is under and the subscription, each by its
/// key.
pub(super) fn note_answer(tx: &Transaction, r: &ReplyFacts, text: &str, now: i64) -> Result<()> {
    let community = r.community.to_string();
    let to: Option<(String, Option<String>)> = match &r.parent {
        Some(parent) => tx
            .prepare_cached(
                "SELECT p.post, q.id FROM community_replies q
                 JOIN community_placements p
                     ON p.community = q.community AND p.thread = q.thread
                 WHERE q.id = ?1 AND q.own LIMIT 1",
            )?
            .query_row(params![parent.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?,
        None => tx
            .prepare_cached(
                "SELECT p.post FROM community_placements p JOIN outbox o ON o.id = p.post
                 WHERE p.community = ?1 AND p.thread = ?2 LIMIT 1",
            )?
            .query_row(params![community, r.thread.to_string()], |r| {
                Ok((r.get(0)?, None))
            })
            .optional()?,
    };
    let Some((post, reply)) = to else {
        return Ok(());
    };
    let news: bool = tx
        .prepare_cached(
            "SELECT EXISTS (
                 SELECT 1 FROM community_subscriptions s
                 WHERE s.community = ?1 AND s.tell_replies
                   AND ?2 > MAX(s.since_ms, COALESCE(s.news_from_ms, 0)))
               AND NOT EXISTS (SELECT 1 FROM community_replies_gone g
                               WHERE g.reply = unhex(?3))
               AND NOT EXISTS (
                 SELECT 1 FROM community_threads_read t
                 WHERE t.community = ?1 AND t.thread = ?4
                   AND ?2 <= MAX(COALESCE(t.members_fell_ms, 0),
                                 COALESCE(t.newcomers_fell_ms, 0)))",
        )?
        .query_row(
            params![
                community,
                r.published_ms,
                r.id.to_string(),
                r.thread.to_string()
            ],
            |r| r.get(0),
        )?;
    if !news
        || blocks::blocks_account(tx, &r.author.to_string())?
        || hide::hides_reply(tx, &r.id, &r.author)?
    {
        return Ok(());
    }
    let key = activity::answered_key(
        &r.community,
        &post.parse()?,
        reply.map(|id| id.parse()).transpose()?.as_ref(),
        community_lists::reacts(text),
    );
    activity::note_answer(tx, &key, &r.id, now)
}

/// The sponsorship `s` was just stored: if it's of a post published here that
/// isn't there yet, and doesn't place it by itself, its author is told that
/// it waits for their word. Not of one dated before the node let go of all
/// it had of the community: they were told of that then.
pub(super) fn note_sponsored(tx: &Transaction, s: &SponsorshipFacts, now: i64) -> Result<()> {
    let waits: bool = tx
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM outbox WHERE id = ?1)
                AND NOT EXISTS (SELECT 1 FROM community_subscriptions
                                WHERE community = ?2 AND news_from_ms >= ?3)
                AND NOT EXISTS (SELECT 1 FROM community_placements
                                WHERE community = ?2 AND thread = ?4 AND author = ?5
                                  AND gone_ms IS NULL AND (confirmed OR shown))",
        )?
        .query_row(
            params![
                s.post.to_string(),
                s.community.to_string(),
                s.published_ms,
                thread_id(&s.community, &s.post).to_string(),
                s.author.to_string()
            ],
            |r| r.get(0),
        )?;
    if !waits || community_asking::goes_sponsored(tx, &s.community, &s.post, &s.id, now)? {
        return Ok(());
    }
    let key = activity::sponsor_key(&s.community, &s.post, &s.sponsor);
    activity::note(tx, &key, true, false, now)
}

impl Db {
    /// Notes each Writer offer to `owner` in `community` that's open at
    /// `now` and that they weren't told of. Not one to someone who's a
    /// Writer already: there's nothing in it for them, and the community's
    /// page still has it.
    ///
    /// Read every round. It looks up the recognitions naming the owner in
    /// the last 14 days, by their index, and an entry for each by its key:
    /// nearly always there are none, and the rest is read only for a new
    /// one.
    pub(crate) fn note_writer_offers(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<()> {
        let new: bool = self
            .conn()
            .prepare_cached(
                "SELECT EXISTS (
                     SELECT 1 FROM community_recognitions g
                     WHERE g.community = ?1 AND g.subject = ?2 AND g.published_ms >= ?3
                       AND NOT EXISTS (SELECT 1 FROM activity a WHERE a.key = ?4 || g.id))",
            )?
            .query_row(
                params![
                    community.to_string(),
                    owner.to_string(),
                    now - writer::ACCEPT_WITHIN_MS,
                    activity::offer_key_start(community)
                ],
                |r| r.get(0),
            )?;
        if !new || community_standing::read(&self.conn(), community, owner)?.level > Level::Reader {
            return Ok(());
        }
        for offer in self.writer_offers(community, owner, now)? {
            let key = activity::offer_key(community, &offer.recognition);
            self.note_activity(&key, false, false, now)?;
        }
        Ok(())
    }

    /// Whether `owner` is a member of `community` at `now`, as its page has
    /// it (`Db::owner_view`). That they became one is said only while it's
    /// so: not once it has lapsed, nor after they left. Read from their own
    /// records: the table stands still while a community is paused.
    pub(crate) fn owner_is_member(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let standing = StandingAt::load(&tx, community)?.of(&tx, owner, now)?;
        Ok(matches!(standing.status, Status::Member { .. }))
    }

    /// `subject` was suggested as a Writer in `community`, by a nomination
    /// just stored: `owner` is told if they hold an office there, once for
    /// the 30 days a nomination lasts. Whoever else suggests them meanwhile
    /// is counted in the list the entry opens.
    pub(crate) fn note_writer_suggested(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        subject: &PublicKey,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        if subject == owner
            || community_standing::read(&tx, community, owner)?
                .office
                .is_none()
        {
            return Ok(());
        }
        let key = activity::suggested_key(community, subject);
        tx.execute(
            "DELETE FROM activity WHERE key = ?1 AND last_ms <= ?2",
            params![key, now - writer::NOMINATION_VALID_MS],
        )?;
        activity::note(&tx, &key, false, false, now)?;
        tx.commit()?;
        Ok(())
    }

    /// Whether the owner is told of replies to them in `community`.
    pub(crate) fn tells_replies(&self, community: &CommunityId) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT tell_replies FROM community_subscriptions WHERE community = ?1",
            params![community.to_string()],
            |r| r.get(0),
        )?)
    }

    /// The owner wants to be told of replies to them in `community`, or not.
    /// What came meanwhile isn't told later.
    pub(crate) fn set_tells_replies(&self, community: &CommunityId, on: bool) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET tell_replies = ?2 WHERE community = ?1",
            params![community.to_string(), on],
        )?;
        Ok(())
    }

    /// Notes each post of `owner`'s in `community` whose first day is over
    /// at `now` without two members' nodes having said that they saw it, by
    /// what this node read since. Each placement once: the same post posted
    /// there again is another.
    ///
    /// Read every round, by an index of its own: as much in a long history as
    /// in a short one (ADR 0052).
    pub(crate) fn note_not_confirmed(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<()> {
        let over: Vec<String> = self
            .conn()
            .prepare_cached(
                "SELECT p.id FROM community_placements p
                     INDEXED BY community_placements_unconfirmed
                 WHERE p.community = ?1 AND p.confirmed = 0 AND p.author = ?2
                   AND p.gone_ms IS NULL AND p.published_ms <= ?3 AND p.published_ms > ?4",
            )?
            .query_map(
                params![
                    community.to_string(),
                    owner.to_string(),
                    now - WITNESS_WITHIN_MS - RECEIPTS_ON_THEIR_WAY_MS,
                    now - UNCONFIRMED_FOR_MS
                ],
                |r| r.get(0),
            )?
            .collect::<rusqlite::Result<_>>()?;
        for id in over {
            let id: ObjectId = id.parse()?;
            if self.not_confirmed(community, owner, &id, now)?.is_some() {
                let key = activity::not_confirmed_key(community, &id);
                self.note_activity(&key, false, false, now)?;
            }
        }
        Ok(())
    }

    /// The post of `owner`'s that their `placement` put in `community`, and
    /// until when it's shown, if it stands there unconfirmed past its day,
    /// and not by a later placement. Nothing until a peer's list of posts was
    /// read to its end after that day: what members' nodes said of it in time
    /// may be there, as when this node had no connection meanwhile.
    pub(crate) fn not_confirmed(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        placement: &ObjectId,
        now: i64,
    ) -> Result<Option<(ObjectId, i64)>> {
        let row: Option<(String, i64)> = self
            .conn()
            .prepare_cached(
                "SELECT post, published_ms FROM community_placements
                 WHERE id = ?1 AND community = ?2 AND author = ?3",
            )?
            .query_row(
                params![
                    placement.to_string(),
                    community.to_string(),
                    owner.to_string()
                ],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((post, placed_ms)) = row else {
            return Ok(None);
        };
        let post: ObjectId = post.parse()?;
        let unconfirmed = self.stands_in(community, &post, owner)?.is_some_and(|s| {
            matches!(s.state, PostState::Shown | PostState::NotShown)
                && !s.confirmed
                && s.placed_ms == placed_ms
        });
        let over = placed_ms + WITNESS_WITHIN_MS;
        let read_since: bool = self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM community_lists_read
                            WHERE community = ?1 AND scope = ?2 AND at_ms > ?3)",
            params![community.to_string(), Scope::Content.as_str(), over],
            |r| r.get(0),
        )?;
        Ok((unconfirmed && read_since && now > over)
            .then_some((post, placed_ms + UNCONFIRMED_FOR_MS)))
    }

    /// Notes whether `community` has `stopped` arriving with no word from its
    /// owner, at each round that can say (`Core::tell_owner`). They're told
    /// once for as long as it lasts. When it's over the entry says nothing,
    /// and it goes once it's a day old: a community that comes and goes is
    /// told of once a day at most.
    pub(crate) fn note_stopped(
        &self,
        community: &CommunityId,
        stopped: bool,
        now: i64,
    ) -> Result<()> {
        let key = activity::stopped_key(community);
        if stopped {
            return self.note_activity(&key, false, false, now);
        }
        self.conn()
            .prepare_cached("DELETE FROM activity WHERE key = ?1 AND last_ms <= ?2")?
            .execute(params![key, now - DAY_MS])?;
        Ok(())
    }
}

#[cfg(all(test, feature = "community-fixtures"))]
mod tests {
    use iroh::SecretKey;
    use osp_proto::SignedObject;
    use tempfile::TempDir;

    use super::*;
    use crate::db::{
        community_standing::tests::{accept, gardeners, leave, recognize, rejoin},
        community_walk::tests::{T0, key, open, receive, subscribed, voucher, walk_all},
    };

    fn day(d: i64) -> i64 {
        T0 + d * DAY_MS
    }

    /// Alice, a founder, Bob, a Writer, and Kim, a Reader by their vouchers
    /// from day 4 to day 33, in Gardeners, on one of their nodes.
    fn with_a_reader() -> (TempDir, Db, CommunityId, [SecretKey; 3]) {
        let (dir, db) = open();
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let (found, c) = gardeners(&alice, &bob, &key(6));
        subscribed(&db, &found, &c);
        for v in [
            voucher(&alice, c, &kim, &[], 3),
            voucher(&bob, c, &kim, &[], 4),
        ] {
            receive(&db, &v).unwrap();
        }
        walk_all(&db, &c);
        (dir, db, c, [alice, bob, kim])
    }

    fn unread(db: &Db) -> Vec<String> {
        let rows = db.unread_activity().unwrap();
        rows.into_iter().map(|r| r.key).collect()
    }

    fn read_all(db: &Db) {
        db.mark_activity_read(&[], Some(u64::MAX), true).unwrap();
    }

    /// Kim's node tells her of Alice's offer at the round after it comes,
    /// once. It says so while she can accept it, then that she did, and
    /// nothing once she can't. A second offer, to a Writer, isn't told.
    #[test]
    fn a_writer_offer_is_told_once_and_only_while_theres_something_in_it() {
        let (_dir, db, c, [alice, _, kim]) = with_a_reader();
        let round = |t: i64| {
            db.refresh_standing(&c, t).unwrap();
            db.note_writer_offers(&c, &kim.public(), t).unwrap();
            unread(&db)
        };
        let told = |offer: &SignedObject, t: i64| {
            db.writer_offer_told(&c, &kim.public(), &offer.id(), t)
                .unwrap()
                .map(|(o, accepted)| (o.moderator, o.open_until_ms, accepted))
        };
        assert!(round(day(5)).is_empty());
        let offer = recognize(&alice, c, &kim, day(5));
        receive(&db, &offer).unwrap();
        assert_eq!(round(day(6)), [activity::offer_key(&c, &offer.id())]);
        assert_eq!(told(&offer, day(6)), Some((alice.public(), day(19), false)));
        read_all(&db);
        assert!(round(day(7)).is_empty(), "told once");
        assert_eq!(told(&offer, day(19) + 1), None, "it ran out");

        receive(&db, &accept(&kim, c, &offer, day(8))).unwrap();
        let again = recognize(&alice, c, &kim, day(9));
        receive(&db, &again).unwrap();
        assert!(round(day(10)).is_empty(), "she's a Writer already");
        assert_eq!(told(&offer, day(25)), Some((alice.public(), day(19), true)));
        assert_eq!(told(&again, day(10)), None);
    }

    /// Alice offers Kim Writer on day 5, and Kim leaves on day 6. That ended
    /// the offer (ADR 0048 §5.4). Back on day 8, a Reader again by the same
    /// vouchers, she has nothing to accept and isn't told of any, and Alice
    /// can offer again at once.
    #[test]
    fn an_offer_ends_when_the_one_it_was_made_to_leaves() {
        let (_dir, db, c, [alice, _, kim]) = with_a_reader();
        let offers = |t: i64| {
            db.refresh_standing(&c, t).unwrap();
            let open = db.writer_offers(&c, &kim.public(), t).unwrap();
            open.into_iter().map(|o| o.recognition).collect::<Vec<_>>()
        };
        let can_offer = |t: i64| db.check_recognize(&c, &alice.public(), &kim.public(), t);
        let first = recognize(&alice, c, &kim, day(5));
        receive(&db, &first).unwrap();
        assert_eq!(offers(day(5)), [first.id()]);
        let why = can_offer(day(5)).unwrap_err().to_string();
        assert!(why.contains("already offered"), "{why}");

        let left = leave(&kim, c, None, day(6));
        receive(&db, &left).unwrap();
        receive(&db, &rejoin(&kim, c, &left, day(8))).unwrap();
        assert!(offers(day(8)).is_empty());
        let me = kim.public();
        assert!(db.check_accept(&c, &me, &first.id(), day(8)).is_err());
        assert_eq!(
            db.writer_offer_told(&c, &me, &first.id(), day(8)).unwrap(),
            None
        );
        can_offer(day(8)).unwrap();
        let again = recognize(&alice, c, &kim, day(9));
        receive(&db, &again).unwrap();
        assert_eq!(offers(day(9)), [again.id()]);
        assert!(db.check_accept(&c, &me, &again.id(), day(9)).is_ok());
    }

    /// Alice, who holds an office, is told that Kim was suggested as a
    /// Writer: once for 30 days, whoever else suggests her meanwhile, and
    /// that it's done once Kim has an offer. She isn't told of herself, and
    /// Bob, a Writer with no office, isn't told of Kim.
    #[test]
    fn a_moderator_is_told_of_someone_suggested_once_for_30_days() {
        let (_dir, db, c, [alice, bob, kim]) = with_a_reader();
        db.refresh_standing(&c, day(6)).unwrap();
        let suggested = |owner: &SecretKey, subject: &SecretKey, t: i64| {
            db.note_writer_suggested(&c, &owner.public(), &subject.public(), t)
                .unwrap();
            unread(&db)
        };
        let told = |owner: &SecretKey, subject: &SecretKey, t: i64| {
            db.writer_suggested_told(&c, &owner.public(), &subject.public(), t)
                .unwrap()
        };
        assert!(suggested(&bob, &kim, day(6)).is_empty());
        assert!(suggested(&alice, &alice, day(6)).is_empty());
        let entry = activity::suggested_key(&c, &kim.public());
        assert_eq!(suggested(&alice, &kim, day(6)), [entry.as_str()]);
        assert_eq!(told(&alice, &kim, day(6)), Some(false));
        assert_eq!(told(&bob, &kim, day(6)), None, "no office");
        assert_eq!(told(&alice, &key(9), day(6)), None, "not a member");

        read_all(&db);
        assert!(suggested(&alice, &kim, day(36) - 1).is_empty());
        assert_eq!(suggested(&alice, &kim, day(36)), [entry]);

        receive(&db, &recognize(&alice, c, &kim, day(7))).unwrap();
        db.refresh_standing(&c, day(8)).unwrap();
        assert_eq!(told(&alice, &kim, day(8)), Some(true));
    }

    /// Gardeners stops arriving: told once for as long as it lasts. It
    /// comes back and stops again within the day: not told anew. Once it's
    /// back and the entry a day old, the entry goes, and the next time is
    /// told.
    #[test]
    fn a_community_that_stopped_is_told_once_a_day_at_most() {
        let (_dir, db) = open();
        let c = CommunityId::from_bytes([1; 32]);
        let hour = 60 * 60 * 1000;
        let round = |stopped: bool, t: i64| {
            db.note_stopped(&c, stopped, t).unwrap();
            let rows = db.activity_rows(None, 10).unwrap();
            rows.into_iter().map(|r| r.seq).collect::<Vec<_>>()
        };
        assert!(round(false, T0).is_empty());
        let first = round(true, T0);
        assert_eq!(unread(&db), [activity::stopped_key(&c)]);
        for (stopped, hours) in [(true, 1), (false, 2), (true, 3), (true, 30), (true, 60)] {
            assert_eq!(round(stopped, T0 + hours * hour), first, "{hours} hours on");
        }
        assert!(round(false, T0 + 61 * hour).is_empty());
        let next = round(true, T0 + 62 * hour);
        assert_eq!(next.len(), 1);
        assert_ne!(next, first);
    }
}

/// What's told of the owner's posts and replies (Doc 46, R8).
#[cfg(test)]
mod answers {
    use iroh::SecretKey;
    use osp_proto::{
        rpc::{BlockTarget, SubscriptionState},
        standing::IssuerBasis,
    };
    use tempfile::TempDir;

    use super::*;
    use crate::community::Received;
    use crate::db::{
        community::Came,
        community_asking::{Ask, AskState, Asked, BOUNDS, OPEN_FOR_MS, Took},
        community_budget::{self, Admission},
        community_discussion::Part,
        community_lists::Under,
        community_placements::tests::{HOUR, at, post, sponsor, take, take_placed},
        community_reading::{self, WentForRoom},
        community_replies::tests::{Said, Talk, declare, key_of_peer, listening, say, talk},
        community_threads::tests::withdrawal,
        community_walk::tests::key,
    };

    const MINUTE: i64 = 60 * 1000;

    /// Bob's node, with his "Tomatoes" in Gardeners, and what the others say
    /// there.
    struct Room {
        t: Talk,
        _dir: TempDir,
        db: Db,
        now: i64,
    }

    impl Room {
        fn new() -> Self {
            let t = talk();
            let (_dir, db) = listening(&t);
            db.append_outbox(&t.post.id()).unwrap();
            Room {
                t,
                _dir,
                db,
                now: at(1) + 2 * HOUR,
            }
        }

        /// What `by` says a minute after whatever was said last: signed, and
        /// not here yet. The declaration it names is.
        fn says(&mut self, by: &SecretKey, under: Option<&Said>, text: &str) -> Said {
            self.now += MINUTE;
            let declared = declare(by, &self.t, at(0) + HOUR);
            take(&self.db, &declared, self.now).unwrap();
            let basis = Some(IssuerBasis::Founding);
            say(by, &self.t, under, &declared, basis, text, self.now)
        }

        /// It comes to Bob's node, as the node takes what a round brings.
        fn hears(&self, said: &Said) {
            let admission = Admission {
                owner: Some(self.t.w.bob.public().to_string()),
                ..Admission::default()
            };
            let came = Came::Text(said.1.clone());
            let got = self
                .db
                .receive_admitted_with(
                    &said.0,
                    Some(&came),
                    Some(key_of_peer()),
                    self.now,
                    |o| o.verify(),
                    Some(&admission),
                )
                .unwrap();
            assert_eq!(got.received, Received::Stored { woke: 0 });
        }

        fn said(&mut self, by: &SecretKey, under: Option<&Said>, text: &str) -> Said {
            let said = self.says(by, under, text);
            self.hears(&said);
            said
        }

        /// What Bob hasn't read, the latest change first. Then he has.
        fn told(&self) -> Vec<String> {
            let rows = self.db.unread_activity().unwrap();
            self.db
                .mark_activity_read(&[], Some(u64::MAX), true)
                .unwrap();
            rows.into_iter().map(|r| r.key).collect()
        }

        fn key(&self, reply: Option<&Said>, reacted: bool) -> String {
            let reply = reply.map(|(r, _)| r.id());
            activity::answered_key(&self.t.w.c, &self.t.post.id(), reply.as_ref(), reacted)
        }

        fn who(
            &self,
            reply: Option<&Said>,
            reacted: bool,
        ) -> Option<(usize, Vec<PublicKey>, String)> {
            let id = reply.map(|(r, _)| r.id());
            let under = match &id {
                Some(id) => Under::Reply(id),
                None => Under::Post(&self.t.w.c, &self.t.thread),
            };
            self.db
                .answerers(under, reacted, None)
                .unwrap()
                .map(|a| (a.count, a.latest, a.text))
        }
    }

    /// Bob is told of what answers his post and his own replies: one entry
    /// for each thing answered, whoever else answers it, and reactions
    /// apart. What others say to each other, and what he says, isn't told.
    #[test]
    fn one_entry_for_each_thing_of_the_owners_that_was_answered() {
        let mut room = Room::new();
        let (alice, bob, kim, jo) = (
            room.t.w.alice.clone(),
            room.t.w.bob.clone(),
            room.t.w.kim.clone(),
            room.t.w.jo.clone(),
        );
        let first = room.said(&alice, None, "When do you water?");
        assert_eq!(room.told(), [room.key(None, false)]);
        let his = room.said(&bob, Some(&first), "In the evening");
        room.said(&jo, Some(&first), "Not at noon");
        assert!(room.told().is_empty(), "his own, or said to Alice");

        room.said(&kim, Some(&his), "So do I");
        assert_eq!(room.told(), [room.key(Some(&his), false)]);
        room.said(&kim, Some(&his), "\u{1f44d}");
        room.said(&kim, None, "\u{1f345}");
        assert_eq!(
            room.told(),
            [room.key(None, true), room.key(Some(&his), true)]
        );

        // Somebody answers the post again: the same entry, unread again.
        room.said(&jo, None, "Mine are red already");
        room.said(&alice, None, "Lucky you");
        assert_eq!(room.told(), [room.key(None, false)]);
        let (alice, jo, kim) = (alice.public(), jo.public(), kim.public());
        assert_eq!(
            room.who(None, false),
            Some((2, vec![alice, jo], "Lucky you".into())),
            "each person once, the latest first"
        );
        assert_eq!(
            room.who(Some(&his), false),
            Some((1, vec![kim], "So do I".into()))
        );
        assert_eq!(
            room.who(None, true),
            Some((1, vec![kim], "\u{1f345}".into()))
        );
        assert_eq!(room.db.activity_rows(None, 20).unwrap().len(), 4);
    }

    /// Bob turned it off for Gardeners: nothing is told, nor what came
    /// meanwhile once it's on again. Somebody he blocked isn't told of, nor
    /// counted among those who answered.
    #[test]
    fn nothing_is_told_while_its_off_nor_of_somebody_blocked() {
        let mut room = Room::new();
        let (alice, kim, c) = (room.t.w.alice.clone(), room.t.w.kim.clone(), room.t.w.c);
        assert!(room.db.tells_replies(&c).unwrap(), "on at first");
        room.db.set_tells_replies(&c, false).unwrap();
        room.said(&alice, None, "One");
        assert!(room.told().is_empty());
        room.db.set_tells_replies(&c, true).unwrap();
        assert!(room.told().is_empty());
        room.said(&alice, None, "Two");
        assert_eq!(room.told(), [room.key(None, false)]);

        let (him, her) = (room.t.w.bob.public(), kim.public());
        room.said(&kim, None, "Three");
        assert_eq!(room.told().len(), 1);
        let block = BlockTarget::Account { actor: her };
        room.db.block(&block, &him).unwrap();
        room.said(&kim, None, "Four");
        room.said(&kim, None, "\u{1f44e}");
        assert!(room.told().is_empty());
        assert_eq!(
            room.who(None, false),
            Some((1, vec![alice.public()], "Two".into()))
        );
        assert_eq!(room.who(None, true), None);
    }

    /// `said` goes for room. `half` is discussion's half, and with none of it
    /// the thread's list of what went falls back.
    fn goes(room: &Room, said: &Said, half: u64) {
        let (c, id) = (room.t.w.c.to_string(), said.0.id().to_string());
        let conn = room.db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        community_budget::remove_record(&tx, &c, &id).unwrap();
        community_reading::note_let_go(
            &tx,
            &c,
            &WentForRoom {
                id: &id,
                thread: &room.t.thread.to_string(),
                author: &said.0.signer().to_string(),
                published_ms: room.now,
                part: Part::Members,
            },
            half,
            room.now,
        )
        .unwrap();
        tx.commit().unwrap();
    }

    /// What was here before and comes again is no news: dated before Bob
    /// subscribed; let go for room and back, also where the list of what went
    /// fell back; or here before the node paused Gardeners for room, which
    /// takes all it has, and read once more after. What was said in that
    /// pause is news.
    #[test]
    fn what_was_here_before_isnt_told_again() {
        let mut room = Room::new();
        let (alice, kim, c) = (room.t.w.alice.clone(), room.t.w.kim.clone(), room.t.w.c);
        let old = room.says(&alice, None, "Before he came back");
        room.db
            .conn()
            .execute(
                "UPDATE community_subscriptions SET since_ms = ?1",
                params![room.now],
            )
            .unwrap();
        room.hears(&old);
        assert!(room.told().is_empty());

        for half in [1 << 20, 0] {
            let gone = room.said(&alice, None, "It goes for room");
            assert_eq!(room.told(), [room.key(None, false)]);
            goes(&room, &gone, half);
            room.hears(&gone);
            assert!(room.told().is_empty(), "told again, with {half} bytes");
        }
        room.said(&alice, None, "And one after that");
        assert_eq!(room.told(), [room.key(None, false)]);

        let before = room.said(&alice, None, "Before the pause");
        assert_eq!(room.told().len(), 1);
        room.db.pause_for_room(&c, true, 1, room.now).unwrap();
        assert_eq!(room.who(None, false), None, "all of it went");
        let during = room.says(&kim, None, "While it was paused");
        let resumed = room.db.move_subscription(
            &c,
            SubscriptionState::Paused,
            SubscriptionState::Active,
            room.now + HOUR,
        );
        assert!(resumed.unwrap());
        take_placed(&room.db, &room.t.placed, &room.t.post, room.now).unwrap();
        let declared = declare(&alice, &room.t, at(0) + HOUR);
        take(&room.db, &declared, room.now).unwrap();
        room.hears(&before);
        assert!(room.told().is_empty());
        room.hears(&during);
        assert_eq!(room.told(), [room.key(None, false)]);
        // It takes its time, and comes long after the pause.
        let late = room.says(&alice, None, "Late");
        room.now += 5 * HOUR;
        room.hears(&late);
        assert_eq!(room.told(), [room.key(None, false)]);
    }

    /// Bob's post has been in Gardeners for a day and an hour, and no
    /// member's node has said that it saw it: he's told once. Not before
    /// that, nor once he has taken it out.
    #[test]
    fn a_post_too_few_saw_in_its_day_is_told_once() {
        let room = Room::new();
        let (c, bob) = (room.t.w.c, room.t.w.bob.public());
        let placed = room.t.placed.id();
        let round = |t: i64| {
            room.db.note_not_confirmed(&c, &bob, t).unwrap();
            room.told()
        };
        let what = |t: i64| room.db.not_confirmed(&c, &bob, &placed, t).unwrap();
        // Bob's node has had no connection since he posted it: what the
        // others' nodes said of it may be waiting for him.
        let read = |t: i64| room.db.list_read(&c, Scope::Content, t).unwrap();
        read(at(1) + HOUR);
        assert!(round(at(2) + 2 * HOUR).is_empty());
        read(at(2) + 1);
        assert!(round(at(2) + HOUR - 1).is_empty());
        assert_eq!(
            round(at(2) + HOUR),
            [activity::not_confirmed_key(&c, &placed)]
        );
        assert!(round(at(2) + 2 * HOUR).is_empty(), "told once");
        assert_eq!(what(at(2) + 2 * HOUR), Some((room.t.post.id(), at(4))));
        assert_eq!(what(at(2)), None, "its day isn't over");
        let other = room.t.w.alice.public();
        assert_eq!(
            room.db.not_confirmed(&c, &other, &placed, at(3)).unwrap(),
            None
        );

        let out = withdrawal(&room.t.w.bob, &room.t, &room.t.placed, at(2) + 3 * HOUR);
        take(&room.db, &out, at(2) + 3 * HOUR).unwrap();
        assert_eq!(what(at(2) + 4 * HOUR), None);
    }

    fn ask(c: CommunityId, post: ObjectId, sponsor: u8, now: i64) -> Ask {
        Ask {
            community: c,
            post,
            sponsor: key(sponsor).public(),
            node: key(sponsor + 100).public(),
            note: String::new(),
            asked_ms: now,
            state: AskState::Open,
            heard: false,
            tries: 0,
            next_try_ms: None,
        }
    }

    /// What came of a request for a sponsor is told to whoever asked, unless
    /// they ended it. The one who's asked is told of it once, however often
    /// it comes.
    #[test]
    fn the_end_of_a_request_is_told_and_that_one_came() {
        let room = Room::new();
        let (c, now) = (room.t.w.c, at(1));
        let p = ObjectId::from_bytes([4; 32]);
        let ends = [
            (AskState::Done, true),
            (AskState::No, true),
            (AskState::Cant, true),
            (AskState::Out, true),
            (AskState::Back, false),
        ];
        for (n, (end, told)) in ends.into_iter().enumerate() {
            let a = ask(c, p, n as u8 + 10, now + n as i64);
            room.db.open_ask(&a).unwrap();
            assert!(room.told().is_empty());
            room.db.end_ask(&c, &p, end, now).unwrap().unwrap();
            let key = activity::sponsor_key(&c, &p, &a.sponsor);
            assert_eq!(room.told(), told.then_some(key).as_slice(), "{end:?}");
        }

        let signed = post(&room.t.w.kim, "Could you?", now);
        let asked = Asked {
            community: c,
            author: room.t.w.kim.public(),
            post: signed.id(),
            node: key(103).public(),
            profile: signed.clone(),
            signed: Some(signed),
            note: String::new(),
            known: true,
            asked_ms: now,
            until_ms: now + OPEN_FOR_MS,
            tries: 0,
            next_try_ms: None,
        };
        for told in [true, false] {
            assert_eq!(room.db.take_asked(&asked, BOUNDS).unwrap(), Took::Kept);
            let key = activity::asked_key(&c, &asked.post);
            assert_eq!(room.told(), told.then_some(key).as_slice());
        }
    }

    /// Alice sponsors a post of this node's owner's, and no request of theirs
    /// is open: they're told, since it waits for their word. Not while one is
    /// open, as it goes by itself then, nor of a post of somebody else's.
    #[test]
    fn a_sponsorship_that_waits_for_the_owners_word_is_told() {
        let room = Room::new();
        let (c, now) = (room.t.w.c, at(3));
        let (bob, kim) = (room.t.w.bob.clone(), room.t.w.kim.clone());
        let [asked, unasked, others] = [
            post(&bob, "With a request", at(2)),
            post(&bob, "Without one", at(2)),
            post(&kim, "Hers", at(2)),
        ];
        for own in [&asked, &unasked] {
            room.db.append_outbox(&own.id()).unwrap();
        }
        room.db
            .open_ask(&ask(c, asked.id(), 1, now - HOUR))
            .unwrap();
        for of in [&asked, &unasked, &others] {
            take(&room.db, &sponsor(&room.t.w.alice, c, of, now), now).unwrap();
        }
        let by = room.t.w.alice.public();
        assert_eq!(room.told(), [activity::sponsor_key(&c, &unasked.id(), &by)]);
    }
}
