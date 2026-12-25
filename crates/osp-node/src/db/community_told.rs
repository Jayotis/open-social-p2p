//! What the owner is told of their communities in Activity (ADR 0048 §5.7):
//! which things get an entry, each once. What an entry says is read when
//! it's shown (`crate::community_told`), so nothing here keeps any words.
//!
//! Membership earned and a leaving given up are noted where they happen, in
//! the same transaction (`db::membership_outbox`).

use anyhow::Result;
use iroh::PublicKey;
use osp_proto::{
    community::CommunityId,
    standing::{DAY_MS, Level, Status},
    writer,
};
use rusqlite::params;

use super::{
    Db, activity,
    community_standing::{self, StandingAt},
};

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
