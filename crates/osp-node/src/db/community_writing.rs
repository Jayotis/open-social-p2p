//! What stands behind a reply the owner writes from the app (Doc 46, R3):
//! whether their profile goes with it, and whether any other node has read
//! it yet.
//!
//! **Whether somebody's profile may be passed on for what they reply** (ADR
//! 0047, amended 2027-01-01) is read from what they signed. Their newest
//! live reply here says yes, or it doesn't. So every node that holds it
//! answers alike, and a node that has the profile for another reason, as
//! their follower, never takes that as leave. A live post of theirs is a
//! yes of its own, as before (`community_authors`).
//!
//! **How many.** A node keeps the profiles of at most [`MAX_REPLIERS`]
//! people for what they replied in one community: recognized members'
//! first, then those of people a member's node vouched for, then anyone's,
//! and among each the ones who wrote last. Identities are free, and a
//! thousand of them may each say yes; they push out no member's name, and
//! no author's.
//!
//! **Read by another node** is one time a community: when one last read
//! this node's list of replies to its end. Nothing of who it was.

use anyhow::{Context, Result};
use iroh::PublicKey;
use osp_proto::{ObjectId, community::CommunityId, rpc::ShowsProfile, standing::Level};
use rusqlite::{Connection, OptionalExtension, params};

use super::Db;

/// The migration for stage 6.6's writing.
///
/// `community_subscriptions.show_profile`: the owner's answer, null until
/// they give one. `community_replies.profile`: whether its author said yes.
/// The index holds only those, for finding who did by seeks.
pub(super) const WRITING_STEP: &str = "
    ALTER TABLE community_subscriptions ADD COLUMN show_profile INTEGER;
    ALTER TABLE community_replies ADD COLUMN profile INTEGER NOT NULL DEFAULT 0;
    CREATE INDEX community_replies_agreed ON community_replies (community, author)
        WHERE profile;
    CREATE TABLE community_talk_read (
        community TEXT PRIMARY KEY,
        at_ms     INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TRIGGER community_talk_read_forget AFTER DELETE ON community_subscriptions
    BEGIN
        DELETE FROM community_talk_read WHERE community = OLD.community;
    END;
";

/// Most people whose profiles a node keeps for what they replied in one
/// community (provisional).
pub(crate) const MAX_REPLIERS: usize = 500;

/// How often at most the time in `community_talk_read` is written.
const TALK_READ_EVERY_MS: i64 = 30 * 1000;

/// Whether the newest live reply by `?2` in `?1` says yes.
const NEWEST_SAYS_YES: &str = "COALESCE((
    SELECT n.profile FROM community_replies n
    WHERE n.community = ?1 AND n.author = ?2 AND n.text IS NOT NULL
    ORDER BY n.day DESC, n.published_ms DESC, n.id DESC LIMIT 1), 0)";

/// Whether `actor`'s profile may be passed on in `community` for what they
/// replied there.
pub(super) fn agreed(conn: &Connection, community: &str, actor: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached(&format!("SELECT {NEWEST_SAYS_YES}"))?
        .query_row(params![community, actor], |r| r.get(0))?)
}

/// The people whose profiles this node keeps for what they replied in
/// `community`, in the order they're asked about: at most `MAX_REPLIERS`.
pub(super) fn repliers(conn: &Connection, community: &str) -> Result<Vec<String>> {
    // Who ever said yes here, each found by one seek, then how they stand
    // by their newest live reply, which must say it still.
    let mut stmt = conn.prepare_cached(
        "WITH RECURSIVE said(author) AS (
             SELECT MIN(author) FROM community_replies INDEXED BY community_replies_agreed
             WHERE community = ?1 AND profile
             UNION ALL
             SELECT (SELECT MIN(r.author) FROM community_replies r
                         INDEXED BY community_replies_agreed
                     WHERE r.community = ?1 AND r.profile AND r.author > said.author)
             FROM said WHERE said.author IS NOT NULL)
         SELECT said.author FROM said
         JOIN community_replies n ON n.id = (
             SELECT m.id FROM community_replies m
             WHERE m.community = ?1 AND m.author = said.author AND m.text IS NOT NULL
             ORDER BY m.day DESC, m.published_ms DESC, m.id DESC LIMIT 1)
         WHERE said.author IS NOT NULL AND n.profile
         ORDER BY CASE n.standing WHEN 'member' THEN 0 WHEN 'vouched' THEN 1 ELSE 2 END,
                  n.published_ms DESC, said.author
         LIMIT ?2",
    )?;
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
        let answer: Option<Option<bool>> = self
            .conn()
            .query_row(
                "SELECT show_profile FROM community_subscriptions WHERE community = ?1",
                params![community.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match answer.flatten() {
            None => ShowsProfile::NotAsked,
            Some(true) => ShowsProfile::Yes,
            Some(false) => ShowsProfile::No,
        })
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
    /// have a live post there, or said yes in the newest live reply of
    /// theirs it holds.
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
    /// `limit`, and never anyone its owner blocked.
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
            if actor != own.to_string() && ask.query_row(params![actor, now], |r| r.get(0))? {
                due.push(actor.parse().context("a stored author")?);
            }
        }
        Ok(due)
    }

    /// Some node read this node's list of `community`'s replies to its end
    /// at `now`.
    pub(crate) fn talk_read(&self, community: &CommunityId, now: i64) -> Result<()> {
        self.conn()
            .prepare_cached(
                "INSERT INTO community_talk_read (community, at_ms)
                 SELECT ?1, ?2
                 WHERE EXISTS (SELECT 1 FROM community_subscriptions WHERE community = ?1)
                 ON CONFLICT (community) DO UPDATE SET at_ms = excluded.at_ms
                 WHERE excluded.at_ms >= at_ms + ?3",
            )?
            .execute(params![community.to_string(), now, TALK_READ_EVERY_MS])?;
        Ok(())
    }

    /// Whether the reply `id` came here after any other node last read this
    /// node's list of `community`'s replies to its end.
    pub(crate) fn nobody_read(&self, community: &CommunityId, id: &ObjectId) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT COALESCE((SELECT received_ms FROM community_records WHERE id = ?2), 0)
                        > COALESCE((SELECT at_ms FROM community_talk_read WHERE community = ?1), 0)",
            )?
            .query_row(params![community.to_string(), id.to_string()], |r| r.get(0))?)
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
    /// reply decides, both ways, and a reply taken back decides nothing.
    #[test]
    fn a_profile_goes_by_the_newest_live_reply_and_by_nothing_else() {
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
        // That one is taken back, so the one before it is her newest again;
        // and with that gone too, nothing here says yes.
        for said in [&no, &yes] {
            let now = start + 3_000;
            take(&db, &take_back(&kim, &t, said, now), now).unwrap();
            let left = said.0.id() == no.0.id();
            assert_eq!(db.profile_may_go(&c, &kim.public()).unwrap(), left);
        }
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

    /// A reply waits until another node has read the list it's on.
    #[test]
    fn a_reply_waits_until_a_node_has_read_this_ones_list() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let start = at(1) + HOUR;
        let first = replied(&db, &t, &t.w.kim, false, start);
        assert!(db.nobody_read(&t.w.c, &first.0.id()).unwrap());
        db.talk_read(&t.w.c, start + 60_000).unwrap();
        assert!(!db.nobody_read(&t.w.c, &first.0.id()).unwrap());
        let second = replied(&db, &t, &t.w.kim, false, start + 120_000);
        assert!(db.nobody_read(&t.w.c, &second.0.id()).unwrap());
    }
}
