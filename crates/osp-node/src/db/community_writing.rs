//! What stands behind a reply the owner writes from the app (Doc 46, R3):
//! whether their profile goes with it, and whether any other node has read
//! it yet.
//!
//! **Whether somebody's profile may be passed on for what they reply** (ADR
//! 0047, amended 2027-01-01) is read from what they signed. The newest
//! reply of theirs this node knows of says yes, or it doesn't, and one that
//! says yes still stands. So every node that holds them answers alike, and a
//! node that has the profile for another reason, as their follower, never
//! takes that as leave. A live post of theirs is a yes of its own, as before
//! (`community_authors`).
//!
//! **A no stays a no.** Somebody who turned it off and then takes back the
//! reply that said so hasn't said yes again: a reply taken back keeps its
//! record, and what its author said of their profile with it. And where one
//! that said no is let go for room while an older yes stays, its date is
//! kept (`community_said_no`).
//!
//! **How many.** A node keeps the profiles of at most [`MAX_REPLIERS`]
//! people for what they replied in one community: recognized members'
//! first, then those of people a member's node vouched for, then anyone's,
//! and among each the ones who wrote last. Identities are free, and a
//! thousand of them may each say yes; they push out no member's name, and
//! no author's.
//!
//! **Read by another node** is one place a community: how far any has read
//! this node's list of replies. Nothing of who it was, or when.

use anyhow::{Context, Result};
use data_encoding::HEXLOWER;
use iroh::PublicKey;
use osp_proto::{
    ObjectId, community::CommunityId, reply::SALT_BYTES, rpc::ShowsProfile, standing::Level,
    work::day_of,
};
use rusqlite::{Connection, OptionalExtension, params};

use super::{Db, community_lists::Under, now_ms};

/// The migration for stage 6.6's writing.
///
/// `community_subscriptions.show_profile`: the owner's answer, null until
/// they give one. `community_replies.profile`: whether its author said yes.
/// The index holds only those, for finding who did by seeks.
///
/// `community_talk_read`: the place in this node's list of a community's
/// replies up to which some node was given it.
///
/// `community_said_no`: for somebody of whom a yes is held, the date of
/// their newest reply that didn't say it and isn't held any more.
pub(super) const WRITING_STEP: &str = "
    ALTER TABLE community_subscriptions ADD COLUMN show_profile INTEGER;
    ALTER TABLE community_replies ADD COLUMN profile INTEGER NOT NULL DEFAULT 0;
    CREATE INDEX community_replies_agreed ON community_replies (community, author)
        WHERE profile;
    CREATE TABLE community_talk_read (
        community TEXT PRIMARY KEY,
        seq       INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TRIGGER community_talk_read_forget AFTER DELETE ON community_subscriptions
    BEGIN
        DELETE FROM community_talk_read WHERE community = OLD.community;
    END;
    CREATE TABLE community_said_no (
        community    TEXT NOT NULL,
        author       TEXT NOT NULL,
        published_ms INTEGER NOT NULL,
        PRIMARY KEY (community, author)
    ) WITHOUT ROWID;
    CREATE TRIGGER community_said_no_gone AFTER DELETE ON community_replies
        WHEN NOT OLD.profile
         AND EXISTS (SELECT 1 FROM community_replies y
                     WHERE y.community = OLD.community AND y.author = OLD.author AND y.profile)
    BEGIN
        INSERT INTO community_said_no (community, author, published_ms)
        VALUES (OLD.community, OLD.author, OLD.published_ms)
        ON CONFLICT (community, author) DO UPDATE SET published_ms = excluded.published_ms
        WHERE excluded.published_ms > published_ms;
    END;
    CREATE TRIGGER community_said_no_over AFTER DELETE ON community_replies
        WHEN OLD.profile
         AND NOT EXISTS (SELECT 1 FROM community_replies y
                         WHERE y.community = OLD.community AND y.author = OLD.author
                           AND y.profile)
    BEGIN
        DELETE FROM community_said_no
        WHERE community = OLD.community AND author = OLD.author;
    END;
";

/// Most people whose profiles a node keeps for what they replied in one
/// community (provisional).
pub(crate) const MAX_REPLIERS: usize = 500;

/// A reply is stored this soon after its date at the latest where it was
/// signed: it's dated as it's written, or ahead if what it answers is.
const SIGNED_HERE_WITHIN_MS: i64 = 30 * 1000;

/// The newest reply held of the author `{who}` in `?1`, taken back or not.
/// Of two with one date the one that says no.
const NEWEST: &str = "
    SELECT m.id FROM community_replies m
    WHERE m.community = ?1 AND m.author = {who}
    ORDER BY m.day DESC, m.published_ms DESC, m.profile, m.id DESC LIMIT 1";

/// Whether `n`, the newest reply held of its author, says yes, nothing newer
/// that said no was let go, and one that says yes still stands.
const SAYS_YES: &str = "n.profile
    AND n.published_ms > COALESCE((SELECT g.published_ms FROM community_said_no g
                                   WHERE g.community = n.community AND g.author = n.author), -1)
    AND EXISTS (SELECT 1 FROM community_replies y
                WHERE y.community = n.community AND y.author = n.author
                  AND y.profile AND y.text IS NOT NULL)";

/// Whether `actor`'s profile may be passed on in `community` for what they
/// replied there.
pub(super) fn agreed(conn: &Connection, community: &str, actor: &str) -> Result<bool> {
    let newest = NEWEST.replace("{who}", "?2");
    Ok(conn
        .prepare_cached(&format!(
            "SELECT COALESCE((SELECT {SAYS_YES} FROM community_replies n
                              WHERE n.id = ({newest})), 0)"
        ))?
        .query_row(params![community, actor], |r| r.get(0))?)
}

/// The people whose profiles this node keeps for what they replied in
/// `community`, in the order they're asked about: at most `MAX_REPLIERS`.
pub(super) fn repliers(conn: &Connection, community: &str) -> Result<Vec<String>> {
    // Who ever said yes here, each found by one seek, then how they stand
    // by their newest reply, which must say it still.
    let newest = NEWEST.replace("{who}", "said.author");
    let mut stmt = conn.prepare_cached(&format!(
        "WITH RECURSIVE said(author) AS (
             SELECT MIN(author) FROM community_replies INDEXED BY community_replies_agreed
             WHERE community = ?1 AND profile
             UNION ALL
             SELECT (SELECT MIN(r.author) FROM community_replies r
                         INDEXED BY community_replies_agreed
                     WHERE r.community = ?1 AND r.profile AND r.author > said.author)
             FROM said WHERE said.author IS NOT NULL)
         SELECT said.author FROM said
         JOIN community_replies n ON n.id = ({newest})
         WHERE said.author IS NOT NULL AND {SAYS_YES}
         ORDER BY CASE n.standing WHEN 'member' THEN 0 WHEN 'vouched' THEN 1 ELSE 2 END,
                  n.published_ms DESC, said.author
         LIMIT ?2"
    ))?;
    Ok(stmt
        .query_map(params![community, MAX_REPLIERS as i64], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

impl Db {
    /// The owner's answer to whether their profile goes with what they
    /// write in `community`.
    pub(crate) fn shows_profile(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
    ) -> Result<ShowsProfile> {
        if self.is_community_author(community, owner)? {
            return Ok(ShowsProfile::Posted);
        }
        Ok(match self.profile_answer(community)? {
            None => ShowsProfile::NotAsked,
            Some(true) => ShowsProfile::Yes,
            Some(false) => ShowsProfile::No,
        })
    }

    /// What the owner answered when they were asked, which is what their
    /// replies there say, whether or not they have a post there as well.
    pub(crate) fn profile_answer(&self, community: &CommunityId) -> Result<Option<bool>> {
        let answer: Option<Option<bool>> = self
            .conn()
            .query_row(
                "SELECT show_profile FROM community_subscriptions WHERE community = ?1",
                params![community.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(answer.flatten())
    }

    /// The owner's answer, kept until they give another or leave.
    pub(crate) fn set_shows_profile(&self, community: &CommunityId, show: bool) -> Result<()> {
        let set = self.conn().execute(
            "UPDATE community_subscriptions SET show_profile = ?2 WHERE community = ?1",
            params![community.to_string(), show],
        )?;
        anyhow::ensure!(set == 1, "you aren't subscribed to that community");
        Ok(())
    }

    /// Whether this node may pass `actor`'s profile on in `community`: they
    /// have a live post there, or the newest reply of theirs it knows of
    /// says yes.
    pub(crate) fn profile_may_go(
        &self,
        community: &CommunityId,
        actor: &PublicKey,
    ) -> Result<bool> {
        Ok(self.is_community_author(community, actor)?
            || agreed(&self.conn(), &community.to_string(), &actor.to_string())?)
    }

    /// People who replied in `community` and said yes, whose profile this
    /// node lacks or couldn't use, due to be asked about at `now`: at most
    /// `limit`, and never anyone its owner blocked. Nor anyone whose yes is
    /// here only because the owner opened an older thread: asking about them
    /// would tell a peer so (`community_authors`).
    pub(crate) fn repliers_to_ask(
        &self,
        community: &CommunityId,
        own: &PublicKey,
        now: i64,
        limit: usize,
    ) -> Result<Vec<PublicKey>> {
        let conn = self.conn();
        let mut ask = conn.prepare_cached(
            "SELECT NOT EXISTS (SELECT 1 FROM blocks b
                                WHERE b.kind = 'account' AND b.target = ?1)
                AND NOT EXISTS (SELECT 1 FROM community_author_asks a
                                WHERE a.actor = ?1 AND a.due_ms > ?2)
                AND EXISTS (SELECT 1 FROM community_replies r
                                INDEXED BY community_replies_agreed
                            WHERE r.community = ?3 AND r.author = ?1 AND r.profile
                              AND NOT r.opened)
                AND (EXISTS (SELECT 1 FROM community_author_asks a
                             WHERE a.actor = ?1 AND a.stale)
                     OR (NOT EXISTS (SELECT 1 FROM community_authors c WHERE c.actor = ?1)
                         AND NOT EXISTS (SELECT 1 FROM profiles f WHERE f.actor = ?1)))",
        )?;
        let mut due = Vec::new();
        for actor in repliers(&conn, &community.to_string())? {
            if due.len() == limit {
                break;
            }
            let key = params![actor, now, community.to_string()];
            if actor != own.to_string() && ask.query_row(key, |r| r.get(0))? {
                due.push(actor.parse().context("a stored author")?);
            }
        }
        Ok(due)
    }

    /// The reply `me` signed in `community` under `under` with this `salt`
    /// and `text`, today or yesterday: an app that lost the answer asks for
    /// the same again.
    pub(crate) fn said_with(
        &self,
        community: &CommunityId,
        me: &PublicKey,
        under: Under<'_>,
        salt: &[u8; SALT_BYTES],
        text: &str,
    ) -> Result<Option<ObjectId>> {
        let (a, b) = under.params();
        let id: Option<String> = self
            .conn()
            .prepare_cached(&format!(
                "SELECT r.id FROM community_replies r
                 WHERE {} AND r.community = ?3 AND r.author = ?4 AND r.day >= ?5
                   AND r.salt = ?6 AND r.text = ?7",
                under.sql()
            ))?
            .query_row(
                params![
                    a,
                    b,
                    community.to_string(),
                    me.to_string(),
                    day_of(now_ms()) - 1,
                    HEXLOWER.encode(salt),
                    text
                ],
                |r| r.get(0),
            )
            .optional()?;
        id.map(|id| id.parse().context("a stored reply"))
            .transpose()
    }

    /// Whether `me` signed something in `community` with this `salt` today
    /// or yesterday.
    pub(crate) fn salt_used(
        &self,
        community: &CommunityId,
        me: &PublicKey,
        salt: &[u8; SALT_BYTES],
    ) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM community_replies
                                WHERE community = ?1 AND author = ?2 AND day >= ?3 AND salt = ?4)",
            )?
            .query_row(
                params![
                    community.to_string(),
                    me.to_string(),
                    day_of(now_ms()) - 1,
                    HEXLOWER.encode(salt)
                ],
                |r| r.get(0),
            )?)
    }

    /// The date of the newest reply `author` has in `community` here, taken
    /// back or not.
    pub(crate) fn newest_reply_ms(
        &self,
        community: &CommunityId,
        author: &PublicKey,
    ) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT published_ms FROM community_replies
                 WHERE community = ?1 AND author = ?2
                 ORDER BY day DESC, published_ms DESC LIMIT 1",
            )?
            .query_row(params![community.to_string(), author.to_string()], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Some node was given this node's list of `community`'s replies up to
    /// the record at `seq`.
    pub(crate) fn talk_read(&self, community: &CommunityId, seq: u64) -> Result<()> {
        self.conn()
            .prepare_cached(
                "INSERT INTO community_talk_read (community, seq)
                 SELECT ?1, ?2
                 WHERE EXISTS (SELECT 1 FROM community_subscriptions WHERE community = ?1)
                 ON CONFLICT (community) DO UPDATE SET seq = excluded.seq
                 WHERE excluded.seq > seq",
            )?
            .execute(params![community.to_string(), seq as i64])?;
        Ok(())
    }

    /// Whether the reply `id`, the owner's, was written here and no other
    /// node was given it yet. One of theirs that came from a peer, as after
    /// subscribing again, is on that peer's node at least.
    pub(crate) fn nobody_read(&self, community: &CommunityId, id: &ObjectId) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT COALESCE((
                     SELECT r.received_ms <= r.published_ms + ?3
                        AND r.seq > COALESCE((SELECT seq FROM community_talk_read
                                              WHERE community = ?1), 0)
                     FROM community_records r WHERE r.id = ?2), 0)",
            )?
            .query_row(
                params![community.to_string(), id.to_string(), SIGNED_HERE_WITHIN_MS],
                |r| r.get(0),
            )?)
    }

    /// Whether `owner` may close and reopen threads of `community` at
    /// `now`: a moderator or founder who is a member.
    pub(crate) fn may_close(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let me = super::community_writer::owner_standing(&tx, community, owner, now)?;
        tx.commit()?;
        Ok(
            matches!(me.status, osp_proto::standing::Status::Member { .. })
                && me.level >= Level::Moderator,
        )
    }
}

#[cfg(test)]
mod tests {
    use osp_proto::{
        CommunityBody, Payload, Person, SecretKey, SignedObject, reply::Reply,
        standing::IssuerBasis,
    };

    use super::*;
    use crate::db::{
        community_placements::tests::{HOUR, at, take},
        community_replies::tests::{
            Said, Talk, declare, hear_with, listening, say, take_back, talk,
        },
        community_walk::tests::{key, sign_at},
    };

    /// `said` again, with its author's yes in it.
    fn with_yes(by: &SecretKey, t: &Talk, said: &Said) -> Said {
        let Ok(Payload::Community(record)) = said.0.stored_payload() else {
            panic!("not a record");
        };
        let CommunityBody::Reply(reply) = record.body else {
            panic!("not a reply");
        };
        let ms = osp_proto::parse_rfc3339_ms(&record.published).unwrap();
        let body = CommunityBody::Reply(Reply {
            profile: true,
            ..reply
        });
        (sign_at(by, Some(t.w.c), body, ms), said.1.clone())
    }

    /// A reply of `by`'s, taken by the node: with their yes, or without.
    fn replied(db: &Db, t: &Talk, by: &SecretKey, yes: bool, at_ms: i64) -> Said {
        let declared = declare(by, t, at(0) + HOUR);
        let member = [&t.w.alice, &t.w.bob, &t.w.kim, &t.w.jo]
            .iter()
            .any(|k| k.public() == by.public());
        let (basis, text) = match member {
            true => (Some(IssuerBasis::Founding), "Well said"),
            false => (None, "👍"),
        };
        let mut said = say(by, t, None, &declared, basis, text, at_ms);
        if yes {
            said = with_yes(by, t, &said);
        }
        hear_with(db, &said, &declared, at_ms).unwrap();
        assert!(db.held_reply(&said.0.id()).unwrap().is_some());
        said
    }

    fn profile(by: &SecretKey, name: &str, ms: i64) -> SignedObject {
        SignedObject::sign(
            by,
            &Payload::Person(Person {
                actor: by.public(),
                name: name.into(),
                summary: None,
                discoverable: false,
                nodes: Vec::new(),
                media_endpoints: Vec::new(),
                icon: None,
                attachment: Vec::new(),
                published: osp_proto::rfc3339_from_ms(ms as u64),
            }),
        )
        .unwrap()
    }

    /// ADR 0047, amended 2027-01-01. Somebody who reacts or replies without
    /// having said yes isn't asked about, and their profile isn't passed on,
    /// though this node has it because its owner follows them. Their newest
    /// reply decides, both ways. One that said no goes on saying it once it's
    /// taken back: that isn't a yes.
    #[test]
    fn a_profile_goes_by_the_newest_reply_and_by_nothing_else() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, own) = (t.w.c, t.w.kim.clone(), key(77).public());
        let start = at(1) + HOUR;
        let asked = |now| db.repliers_to_ask(&c, &own, now, 16).unwrap();

        replied(&db, &t, &t.w.jimmy, false, start);
        replied(&db, &t, &kim, false, start);
        assert!(!db.profile_may_go(&c, &t.w.jimmy.public()).unwrap());
        assert!(!db.profile_may_go(&c, &kim.public()).unwrap());
        assert!(asked(start).is_empty());

        let yes = replied(&db, &t, &kim, true, start + 1_000);
        assert!(db.profile_may_go(&c, &kim.public()).unwrap());
        assert_eq!(asked(start + 1_000), [kim.public()]);
        // She turned it off: the next one she writes says nothing.
        let no = replied(&db, &t, &kim, false, start + 2_000);
        assert!(!db.profile_may_go(&c, &kim.public()).unwrap());
        assert!(asked(start + 2_000).is_empty());
        // That one is taken back. She hasn't said yes again.
        take(&db, &take_back(&kim, &t, &no, start + 3_000), start + 3_000).unwrap();
        assert!(!db.profile_may_go(&c, &kim.public()).unwrap());
        assert!(asked(start + 3_000).is_empty());
        // She turns it on again, and it's her newest that says so.
        let again = replied(&db, &t, &kim, true, start + 4_000);
        assert!(db.profile_may_go(&c, &kim.public()).unwrap());
        assert_eq!(asked(start + 4_000), [kim.public()]);
        // With nothing left standing that says yes, it's over.
        for said in [&again, &yes] {
            assert!(db.profile_may_go(&c, &kim.public()).unwrap());
            take(
                &db,
                &take_back(&kim, &t, said, start + 5_000),
                start + 5_000,
            )
            .unwrap();
        }
        assert!(!db.profile_may_go(&c, &kim.public()).unwrap());
    }

    /// A node short of room lets go of the reply that said no, and an older
    /// one that said yes stays. Her no is remembered, until she says yes
    /// again, or nothing of hers that did is held.
    #[test]
    fn a_no_that_is_let_go_for_room_is_still_a_no() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim) = (t.w.c, t.w.kim.clone());
        let start = at(1) + HOUR;
        let let_go = |said: &Said| {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            let id = said.0.id().to_string();
            super::super::community_budget::remove_record(&tx, &c.to_string(), &id).unwrap();
            tx.commit().unwrap();
        };
        let remembered = || -> i64 {
            db.conn()
                .query_row("SELECT COUNT(*) FROM community_said_no", [], |r| r.get(0))
                .unwrap()
        };
        let yes = replied(&db, &t, &kim, true, start);
        let no = replied(&db, &t, &kim, false, start + 1_000);
        let_go(&no);
        assert!(!db.profile_may_go(&c, &kim.public()).unwrap());
        assert!(
            db.repliers_to_ask(&c, &key(77).public(), start + 1_000, 16)
                .unwrap()
                .is_empty()
        );
        let again = replied(&db, &t, &kim, true, start + 2_000);
        assert!(db.profile_may_go(&c, &kim.public()).unwrap());
        // Somebody of whom no yes is held leaves nothing behind.
        let jimmys = replied(&db, &t, &t.w.jimmy, false, start + 3_000);
        let_go(&jimmys);
        assert_eq!(remembered(), 1);
        let_go(&again);
        let_go(&yes);
        assert_eq!(remembered(), 0);
    }

    /// The profile is dropped with its last reason: here, when Kim writes
    /// something that no longer says yes. One of somebody with a post stays.
    #[test]
    fn a_profile_kept_for_a_reply_goes_with_the_yes() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let start = at(1) + HOUR;
        replied(&db, &t, &t.w.kim, true, start);
        for (who, name) in [(&t.w.kim, "Kim"), (&t.w.bob, "Bob")] {
            db.take_author_profile(&who.public(), &profile(who, name, start), start, start)
                .unwrap();
        }
        assert_eq!(db.prune_community_authors().unwrap(), 0);
        replied(&db, &t, &t.w.kim, false, start + 1_000);
        assert_eq!(db.prune_community_authors().unwrap(), 1);
        let kept = |who: &SecretKey| db.newest_author_profile(&who.public()).unwrap().is_some();
        assert!(!kept(&t.w.kim));
        assert!(kept(&t.w.bob), "Bob posted there");
    }

    /// A crowd of new identities that all say yes takes no member's place:
    /// Kim wrote before any of them and is asked about first.
    #[test]
    fn a_crowd_that_says_yes_pushes_out_no_member() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let start = at(1) + HOUR;
        replied(&db, &t, &t.w.kim, true, start);
        for n in 0..20u8 {
            replied(
                &db,
                &t,
                &key(100 + n),
                true,
                start + 1_000 * (i64::from(n) + 1),
            );
        }
        let first = db
            .repliers_to_ask(&t.w.c, &key(77).public(), start + 60_000, 5)
            .unwrap();
        assert_eq!(first[0], t.w.kim.public());
        // Then who wrote last.
        assert_eq!(first[1], key(119).public());
        assert_eq!(first.len(), 5);
    }

    /// The owner's answer: nobody asked them, then what they said, and a
    /// post of theirs there settles it.
    #[test]
    fn the_owners_answer_is_kept_and_a_post_settles_it() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, kim, bob) = (t.w.c, t.w.kim.public(), t.w.bob.public());
        let shows = |who| db.shows_profile(&c, who).unwrap();
        assert_eq!(shows(&kim), ShowsProfile::NotAsked);
        db.set_shows_profile(&c, true).unwrap();
        assert_eq!(shows(&kim), ShowsProfile::Yes);
        db.set_shows_profile(&c, false).unwrap();
        assert_eq!(shows(&kim), ShowsProfile::No);
        assert_eq!(shows(&bob), ShowsProfile::Posted);
        assert!(
            db.set_shows_profile(&CommunityId::from_bytes([8; 32]), true)
                .is_err()
        );
    }

    /// A reply waits until another node was given the list as far as it. One
    /// of hers that came from a peer, as after she left and came back,
    /// doesn't: it's on that node.
    #[test]
    fn a_reply_waits_until_a_node_was_given_it() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let start = at(1) + HOUR;
        let listed = || {
            db.community_ids(&t.w.c, osp_proto::Scope::Discussion, 0, 100)
                .unwrap()
                .last()
                .unwrap()
                .seq
        };
        let waits = |said: &Said| db.nobody_read(&t.w.c, &said.0.id()).unwrap();
        let first = replied(&db, &t, &t.w.kim, false, start);
        assert!(waits(&first));
        let given = listed();
        // One written while a node reads isn't in what it was given.
        let second = replied(&db, &t, &t.w.kim, false, start + 1_000);
        db.talk_read(&t.w.c, given).unwrap();
        assert!(!waits(&first));
        assert!(waits(&second));
        // A node that begins at the start again takes nothing back.
        db.talk_read(&t.w.c, listed()).unwrap();
        db.talk_read(&t.w.c, given).unwrap();
        assert!(!waits(&second));

        let old = {
            let declared = declare(&t.w.kim, &t, at(0) + HOUR);
            let said = say(
                &t.w.kim,
                &t,
                None,
                &declared,
                Some(IssuerBasis::Founding),
                "From before",
                start,
            );
            hear_with(&db, &said, &declared, start + 2 * HOUR).unwrap();
            said
        };
        assert!(!waits(&old));
    }
}
