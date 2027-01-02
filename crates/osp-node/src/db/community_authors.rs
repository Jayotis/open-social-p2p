//! Authors' profiles passed on within communities (ADR 0047 item 5, as
//! built in stage 4 part D): how Kim's node reaches the author of a post
//! for its files.
//!
//! `community_authors` keeps the newest checked profile of each author of
//! posts in communities the node carries, as its peers gave it: apart from
//! `profiles`, so it shows in no list, search or people screen. A profile
//! in `profiles` (someone the owner follows, say) counts too: the newer of
//! the two is the one used and given. Posting in a community is what lets
//! an author's profile go to its participating nodes (the maintainer,
//! 2026-12-10), so a profile is given only for someone with a live post
//! there, and one whose posts have all gone is dropped. What counts as one
//! is [`POST`]: nothing that a node signs by itself does. Somebody with no
//! post there has their profile passed on only if their newest reply says
//! yes to it (`community_writing`).
//!
//! `community_author_asks` says when each author lacking a profile, or
//! whose node didn't answer where the profile said (stale), is due to be
//! asked about: an hour after the first ask, then twice as long after each
//! one, up to a day, until a newer profile comes. Both outlast restarts.

use anyhow::{Context, Result};
use iroh::PublicKey;
use osp_proto::{BlobHash, Payload, SignedObject, community::CommunityId};
use rusqlite::{Connection, OptionalExtension, params};

use super::Db;

/// The wait after the first ask about an author, doubled after each later
/// one, up to `MAX_ASK_WAIT_MS`.
pub(crate) const ASK_WAIT_MS: i64 = 60 * 60 * 1000;
pub(crate) const MAX_ASK_WAIT_MS: i64 = 24 * ASK_WAIT_MS;

/// Of `community_live`'s rows, as `l`, the posts that stand in their
/// community: placed there and kept beside the placement, as a post is
/// until it's deleted or taken out (ADR 0049, 6.3), or a test-only note.
///
/// The same part of a community's records, `content`, has more that isn't a
/// post of whoever signed it. A receipt says that a member's node saw
/// somebody else's post, and the node signs it by itself. A sponsorship is
/// for somebody else's post. Until 2027-01-01 those counted, so a member's
/// profile was passed on though they had never posted.
const POST: &str = "l.kind IN ('placement', 'fixture_note')
    AND (l.kind = 'fixture_note'
         OR EXISTS (SELECT 1 FROM community_content k WHERE k.record = l.id))";

/// The name in the profile of `actor` that was passed on in a community, if
/// one is held and has any.
pub(super) fn passed_on_name(conn: &Connection, actor: &PublicKey) -> Result<Option<String>> {
    let signed: Option<String> = conn
        .query_row(
            "SELECT signed FROM community_authors WHERE actor = ?1",
            params![actor.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    let Some(signed) = signed else {
        return Ok(None);
    };
    let profile: SignedObject =
        serde_json::from_str(&signed).context("corrupt stored author's profile")?;
    Ok(match profile.stored_payload()? {
        Payload::Person(person) => Some(crate::trust::plain(&person.name)),
        _ => None,
    }
    .filter(|name| !name.trim().is_empty()))
}

impl Db {
    /// Authors of `community`'s live posts to ask its peers about at
    /// `now`, at most `limit`, the newest posts' first: those with no
    /// profile held, or whose profile is stale, once due. Never `own`, and
    /// nobody the owner blocked.
    pub(crate) fn authors_to_ask(
        &self,
        community: &CommunityId,
        own: &PublicKey,
        now: i64,
        limit: usize,
    ) -> Result<Vec<PublicKey>> {
        let actors: Vec<String> = {
            let conn = self.conn();
            // The community's authors, each found by one seek in the index
            // of its posts by author (`community_live_posts`): the first
            // author, then the first after that one, and so on. Reading
            // the posts themselves visited every post the community holds
            // to learn, nearly always, that every author's profile was
            // here (ADR 0052). Then each author's newest post that stands,
            // the newest first until one does. Two whose newest posts have
            // the same time come by their keys.
            let mut stmt = conn.prepare_cached(&format!(
                "WITH RECURSIVE poster(actor) AS (
                     SELECT MIN(actor) FROM community_live INDEXED BY community_live_posts
                     WHERE community = ?1 AND kind IN ('placement', 'fixture_note')
                     UNION ALL
                     SELECT (SELECT MIN(actor) FROM community_live
                                 INDEXED BY community_live_posts
                             WHERE community = ?1 AND kind IN ('placement', 'fixture_note')
                               AND actor > poster.actor)
                     FROM poster WHERE poster.actor IS NOT NULL),
                 author(actor, newest_ms) AS (
                     SELECT p.actor,
                            (SELECT l.published_ms FROM community_live l
                                 INDEXED BY community_live_posts
                             WHERE l.community = ?1 AND l.actor = p.actor AND {POST}
                             ORDER BY l.published_ms DESC LIMIT 1)
                     FROM poster p
                     LEFT JOIN community_author_asks a ON a.actor = p.actor
                     WHERE p.actor IS NOT NULL AND p.actor != ?2
                       AND (a.actor IS NULL OR a.due_ms <= ?3)
                       AND (COALESCE(a.stale, 0) = 1
                            OR (NOT EXISTS (SELECT 1 FROM community_authors c
                                            WHERE c.actor = p.actor)
                                AND NOT EXISTS (SELECT 1 FROM profiles f
                                                WHERE f.actor = p.actor)))
                       AND NOT EXISTS (SELECT 1 FROM blocks b
                                       WHERE b.kind = 'account' AND b.target = p.actor))
                 SELECT actor FROM author WHERE newest_ms IS NOT NULL
                 ORDER BY newest_ms DESC, actor
                 LIMIT ?4"
            ))?;
            stmt.query_map(
                params![community.to_string(), own.to_string(), now, limit as i64],
                |r| r.get(0),
            )?
            .collect::<rusqlite::Result<_>>()?
        };
        actors
            .into_iter()
            .map(|a| a.parse().context("a stored author"))
            .collect()
    }

    /// Notes that `authors` were asked about at `now`: each is due again
    /// after its wait, twice the last one, up to a day.
    pub(crate) fn note_authors_asked(&self, authors: &[PublicKey], now: i64) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO community_author_asks (actor, due_ms, tries, stale)
                 VALUES (?1, ?2 + ?3, 1, 0)
                 ON CONFLICT(actor) DO UPDATE SET
                     due_ms = ?2 + MIN(?3 << MIN(tries, 5), ?4),
                     tries = tries + 1",
            )?;
            for a in authors {
                stmt.execute(params![a.to_string(), now, ASK_WAIT_MS, MAX_ASK_WAIT_MS])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Marks `actor`'s profile stale at `now`: their node didn't answer
    /// where it said. They're asked about once due, at once if they weren't
    /// lately. True if it wasn't stale already.
    pub(crate) fn mark_author_stale(&self, actor: &PublicKey, now: i64) -> Result<bool> {
        let changed = self.conn().execute(
            "INSERT INTO community_author_asks (actor, due_ms, tries, stale)
             VALUES (?1, ?2, 0, 1)
             ON CONFLICT(actor) DO UPDATE SET stale = 1 WHERE stale = 0",
            params![actor.to_string(), now],
        )?;
        Ok(changed > 0)
    }

    /// Somebody handed over something new of `actor`'s, whose profile this
    /// node lacks: they're asked about in the next round, whatever wait an
    /// ask in vain left.
    pub(crate) fn author_due_again(&self, actor: &PublicKey) -> Result<()> {
        self.conn().execute(
            "DELETE FROM community_author_asks WHERE actor = ?1 AND stale = 0",
            params![actor.to_string()],
        )?;
        Ok(())
    }

    /// `actor`'s node answered where their profile said: it isn't stale.
    pub(crate) fn author_reached(&self, actor: &PublicKey) -> Result<()> {
        self.conn().execute(
            "DELETE FROM community_author_asks WHERE actor = ?1 AND stale = 1",
            params![actor.to_string()],
        )?;
        Ok(())
    }

    /// Whether `actor` has a live post in `community` here.
    pub(crate) fn is_community_author(
        &self,
        community: &CommunityId,
        actor: &PublicKey,
    ) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(&format!(
                "SELECT 1 FROM community_live l INDEXED BY community_live_posts_by_actor
                 WHERE l.actor = ?1 AND l.community = ?2 AND {POST} LIMIT 1"
            ))?
            .query_row(
                params![actor.to_string(), community.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// The newest profile held of `actor`, from `community_authors` or
    /// `profiles`, with its date in Unix milliseconds.
    pub(crate) fn newest_author_profile(
        &self,
        actor: &PublicKey,
    ) -> Result<Option<(SignedObject, i64)>> {
        let passed_on: Option<(String, i64)> = self
            .conn()
            .query_row(
                "SELECT signed, published_ms FROM community_authors WHERE actor = ?1",
                params![actor.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let passed_on = passed_on
            .map(|(signed, ms)| {
                serde_json::from_str::<SignedObject>(&signed)
                    .context("corrupt stored author's profile")
                    .map(|obj| (obj, ms))
            })
            .transpose()?;
        let followed = self.profile(actor)?.and_then(|obj| match obj.verify() {
            Ok(Payload::Person(p)) if p.actor == *actor => {
                osp_proto::parse_rfc3339_ms(&p.published).map(|ms| (obj, ms))
            }
            _ => None,
        });
        Ok(match (passed_on, followed) {
            (Some(a), Some(b)) => Some(if b.1 > a.1 { b } else { a }),
            (a, b) => a.or(b),
        })
    }

    /// Keeps `obj`, `actor`'s profile dated `published_ms`, which the
    /// caller checked and found newer than any held, and ends the asking
    /// about them.
    pub(crate) fn take_author_profile(
        &self,
        actor: &PublicKey,
        obj: &SignedObject,
        published_ms: i64,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO community_authors (actor, published_ms, signed, at_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(actor) DO UPDATE SET
                 published_ms = excluded.published_ms, signed = excluded.signed,
                 at_ms = excluded.at_ms",
            params![
                actor.to_string(),
                published_ms,
                serde_json::to_string(obj)?,
                now
            ],
        )?;
        tx.execute(
            "DELETE FROM community_author_asks WHERE actor = ?1",
            params![actor.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The authors of `community`'s live records that use `blob`.
    pub(crate) fn blob_authors(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<Vec<PublicKey>> {
        let actors: Vec<String> = {
            let conn = self.conn();
            let mut stmt = conn.prepare_cached(
                "SELECT DISTINCT l.actor FROM community_media m
                 JOIN community_live l ON l.id = m.record
                 WHERE m.community = ?1 AND m.blob = ?2",
            )?;
            stmt.query_map(params![community.to_string(), blob.to_string()], |r| {
                r.get(0)
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        actors
            .into_iter()
            .map(|a| a.parse().context("a stored author"))
            .collect()
    }

    /// Drops the profiles passed on, and the asks, of people with no live
    /// post here any more, and none of whose newest replies says yes (ADR
    /// 0047, amended 2027-01-01: `community_writing`). Returns how many
    /// profiles went.
    pub(crate) fn prune_community_authors(&self) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let mut gone = 0;
        // Who replied matters only where somebody has no post.
        let mut repliers: Option<std::collections::HashSet<String>> = None;
        for table in ["community_authors", "community_author_asks"] {
            let without: Vec<String> = tx
                .prepare_cached(&format!(
                    "SELECT t.actor FROM {table} t WHERE NOT EXISTS (
                         SELECT 1 FROM community_live l INDEXED BY community_live_posts_by_actor
                         WHERE l.actor = t.actor AND {POST})"
                ))?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            if without.is_empty() {
                continue;
            }
            let repliers = match &repliers {
                Some(known) => known,
                None => {
                    let communities: Vec<String> = tx
                        .prepare_cached("SELECT community FROM community_subscriptions")?
                        .query_map([], |r| r.get(0))?
                        .collect::<rusqlite::Result<_>>()?;
                    let mut all = std::collections::HashSet::new();
                    for c in communities {
                        all.extend(super::community_writing::repliers(&tx, &c)?);
                    }
                    repliers.insert(all)
                }
            };
            for actor in without.iter().filter(|a| !repliers.contains(*a)) {
                let went = tx.execute(
                    &format!("DELETE FROM {table} WHERE actor = ?1"),
                    params![actor],
                )?;
                if table == "community_authors" {
                    gone += went;
                }
            }
        }
        tx.commit()?;
        Ok(gone)
    }
}

#[cfg(test)]
mod tests {
    use osp_proto::{Person, SecretKey};

    use super::*;

    const HOUR: i64 = ASK_WAIT_MS;

    fn row(
        db: &Db,
        c: &CommunityId,
        id: &str,
        (kind, scope): (&str, &str),
        actor: &PublicKey,
        published_ms: i64,
    ) {
        db.conn()
            .execute(
                "INSERT INTO community_live (id, community, kind, scope, actor, published_ms, seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
                params![
                    id,
                    c.to_string(),
                    kind,
                    scope,
                    actor.to_string(),
                    published_ms
                ],
            )
            .unwrap();
        crate::db::community::record_of_live_row(&db.conn(), id);
    }

    fn post(db: &Db, c: &CommunityId, id: &str, actor: &PublicKey, published_ms: i64) {
        row(db, c, id, ("fixture_note", "content"), actor, published_ms);
    }

    /// Whose profile goes to a community's nodes: somebody's who has a post
    /// standing there. Bob does, once he has placed one. Jo's node says by
    /// a receipt, which it signs by itself, that it saw Bob's post, and
    /// Alice sponsors a post of Jimmy's. Neither of them posted anything,
    /// so nobody is asked about them, no profile of theirs is given or
    /// taken, and one of Jo's that an earlier build took goes. Then Bob
    /// takes his post out, and his goes as well.
    #[test]
    fn only_a_post_that_stands_lets_its_authors_profile_go() {
        use crate::community::Received;
        use crate::db::{
            community_placements::tests::{
                at, node, place, post, receipt, sponsor, take, take_placed, world, writer,
            },
            community_walk::tests::sign_at,
        };
        use osp_proto::{community::CommunityBody, placement::PlacementWithdrawal};
        let w = world();
        let (_dir, db) = node(&w);
        let [alice, bob, kim, jo, jimmy] =
            [&w.alice, &w.bob, &w.kim, &w.jo, &w.jimmy].map(|k| k.public());
        let (t, now) = (at(1), at(1) + 2 * HOUR);
        let tomatoes = post(&w.bob, "Tomatoes", t);
        let placed = place(&w.bob, w.c, &tomatoes, writer(), None, t);
        let got = take_placed(&db, &placed, &tomatoes, now).unwrap();
        assert!(matches!(got, Received::Stored { .. }), "{got:?}");
        for more in [
            receipt(&w.jo, w.c, &placed, t + HOUR),
            sponsor(&w.alice, w.c, &post(&w.jimmy, "Beans", t), t),
        ] {
            take(&db, &more, now).unwrap();
        }
        let posted = |who: &PublicKey| db.is_community_author(&w.c, who).unwrap();
        assert!(posted(&bob));
        assert!(![alice, kim, jo, jimmy].iter().any(posted));
        assert_eq!(db.authors_to_ask(&w.c, &kim, now, 16).unwrap(), [bob]);

        for key in [&w.bob, &w.jo] {
            db.take_author_profile(&key.public(), &profile(key, t), t, now)
                .unwrap();
        }
        assert_eq!(db.prune_community_authors().unwrap(), 1);
        assert!(db.newest_author_profile(&jo).unwrap().is_none());
        assert!(db.newest_author_profile(&bob).unwrap().is_some());

        let out = CommunityBody::PlacementWithdrawal(PlacementWithdrawal {
            placement: placed.id(),
        });
        take(&db, &sign_at(&w.bob, Some(w.c), out, now), now).unwrap();
        assert!(!posted(&bob));
        assert_eq!(db.prune_community_authors().unwrap(), 1);
        assert!(db.newest_author_profile(&bob).unwrap().is_none());
    }

    /// The authors to ask about, found by a seek for each author
    /// (`authors_to_ask`), are those found by reading every post, as it
    /// was before ADR 0052: the same authors in the same order, at any
    /// limit. Over 20 sets of rows made at random: posts, posts that were
    /// taken out, receipts and vouchers by 12 authors in two communities,
    /// no two at the same moment, with authors asked about and due or not,
    /// stale or not, known, and blocked among them.
    #[test]
    fn the_authors_found_by_a_seek_each_are_those_found_by_reading_every_post() {
        use crate::db::community::{Draw, all_rows};
        let whole = "SELECT l.actor FROM community_live l
             LEFT JOIN community_author_asks a ON a.actor = l.actor
             WHERE l.community = ?1 AND l.actor != ?2
               AND (l.kind = 'fixture_note'
                    OR (l.kind = 'placement'
                        AND l.id IN (SELECT record FROM community_content)))
               AND (a.actor IS NULL OR a.due_ms <= ?3)
               AND (COALESCE(a.stale, 0) = 1
                    OR (NOT EXISTS (SELECT 1 FROM community_authors c WHERE c.actor = l.actor)
                        AND NOT EXISTS (SELECT 1 FROM profiles p WHERE p.actor = l.actor)))
               AND NOT EXISTS (SELECT 1 FROM blocks b
                               WHERE b.kind = 'account' AND b.target = l.actor)
             GROUP BY l.actor
             ORDER BY MAX(l.published_ms) DESC
             LIMIT ?4";
        let now = 1_000 * HOUR;
        let mut found = 0;
        for seed in 1..=20 {
            let (_dir, db) = crate::db::community_walk::tests::open();
            let mut draw = Draw(seed);
            let authors: Vec<PublicKey> = (1..=12u8)
                .map(|n| SecretKey::from_bytes(&[n; 32]).public())
                .collect();
            let communities = [
                CommunityId::from_bytes([1; 32]),
                CommunityId::from_bytes([2; 32]),
            ];
            for n in 0..200 {
                let c = &communities[draw.below(2) as usize];
                // Two of three authors post much, the others seldom.
                let actor = &authors[(draw.below(12) * draw.below(3) / 2) as usize];
                let id = format!("r{n}");
                // No two at the same moment.
                let at = draw.below(1000) as i64 * 1000 + n;
                let (kind, scope) = match draw.below(8) {
                    0 => ("membership_voucher", "membership"),
                    1 | 2 => ("receipt", "content"),
                    3..=5 => ("placement", "content"),
                    _ => ("fixture_note", "content"),
                };
                row(&db, c, &id, (kind, scope), actor, at);
                // Two of three placed posts still stand.
                if kind == "placement" && !draw.one_in(3) {
                    db.conn()
                        .execute(
                            "INSERT INTO community_content (record, post) VALUES (?1, '')",
                            params![id],
                        )
                        .unwrap();
                }
            }
            for actor in &authors {
                let conn = db.conn();
                if draw.one_in(3) {
                    conn.execute(
                        "INSERT INTO community_author_asks (actor, due_ms, tries, stale)
                         VALUES (?1, ?2, 1, ?3)",
                        params![
                            actor.to_string(),
                            now + draw.below(3) as i64 - 1,
                            draw.below(2) as i64
                        ],
                    )
                    .unwrap();
                }
                if draw.one_in(3) {
                    conn.execute(
                        "INSERT INTO community_authors (actor, published_ms, signed, at_ms)
                         VALUES (?1, 0, '', 0)",
                        params![actor.to_string()],
                    )
                    .unwrap();
                }
                if draw.one_in(6) {
                    conn.execute(
                        "INSERT INTO blocks (kind, target, at_ms) VALUES ('account', ?1, 0)",
                        params![actor.to_string()],
                    )
                    .unwrap();
                }
            }
            for c in &communities {
                for own in [&authors[0], &authors[7]] {
                    for limit in [1, 3, 100] {
                        let was: Vec<String> = all_rows(
                            &db.conn(),
                            whole,
                            params![c.to_string(), own.to_string(), now, limit as i64],
                        )
                        .into_iter()
                        .map(|row| match &row[0] {
                            rusqlite::types::Value::Text(actor) => actor.clone(),
                            other => panic!("an author that isn't text: {other:?}"),
                        })
                        .collect();
                        let is: Vec<String> = db
                            .authors_to_ask(c, own, now, limit)
                            .unwrap()
                            .iter()
                            .map(ToString::to_string)
                            .collect();
                        assert_eq!(is, was, "seed {seed}, limit {limit}");
                        found += is.len();
                    }
                }
            }
        }
        assert!(found > 200, "{found} authors in all");
    }

    fn profile(key: &SecretKey, published_ms: i64) -> SignedObject {
        let person = Person {
            actor: key.public(),
            name: "Alice".into(),
            summary: None,
            discoverable: false,
            nodes: Vec::new(),
            media_endpoints: Vec::new(),
            icon: None,
            attachment: Vec::new(),
            published: osp_proto::rfc3339_from_ms(published_ms as u64),
        };
        SignedObject::sign(key, &Payload::Person(person)).unwrap()
    }

    /// Somebody the owner blocks in a community is listed by the name they
    /// were shown by there. Where that says nothing, none is kept, and the
    /// app shows the start of their ID.
    #[test]
    fn a_block_keeps_the_name_somebody_was_shown_by() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let me = SecretKey::generate().public();
        let blocked = |name: Option<&str>| {
            let who = SecretKey::generate();
            if let Some(name) = name {
                let person = Person {
                    actor: who.public(),
                    name: name.into(),
                    summary: None,
                    discoverable: false,
                    nodes: Vec::new(),
                    media_endpoints: Vec::new(),
                    icon: None,
                    attachment: Vec::new(),
                    published: osp_proto::rfc3339_from_ms(1000),
                };
                let profile = SignedObject::sign(&who, &Payload::Person(person)).unwrap();
                db.take_author_profile(&who.public(), &profile, 1000, 1000)
                    .unwrap();
            }
            let actor = who.public();
            let target = osp_proto::rpc::BlockTarget::Account { actor };
            db.block(&target, &me).unwrap();
            db.blocks().unwrap().remove(0).name
        };
        assert_eq!(blocked(Some("Bob")).as_deref(), Some("Bob"));
        assert_eq!(blocked(Some("  ")), None);
        assert_eq!(blocked(None), None);
    }

    /// Alice and Bob posted; Kim's own posts are never asked about. Alice,
    /// asked about, waits an hour, then 2, then 4; her profile ends the
    /// asking; her node not answering asks about her again at once, once;
    /// her last post gone drops her profile.
    #[test]
    fn authors_are_asked_about_with_longer_waits_until_a_profile_comes() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let c = CommunityId::from_bytes([1; 32]);
        let (alice, bob, kim) = (
            SecretKey::generate(),
            SecretKey::generate(),
            SecretKey::generate(),
        );
        let t = 1_800_000_000_000;
        post(&db, &c, "a", &alice.public(), t - 10);
        post(&db, &c, "b", &bob.public(), t - 20);
        post(&db, &c, "k", &kim.public(), t);
        let due = |at: i64| db.authors_to_ask(&c, &kim.public(), at, 16).unwrap();
        assert_eq!(due(t), [alice.public(), bob.public()]);
        assert_eq!(
            db.authors_to_ask(&c, &kim.public(), t, 1).unwrap(),
            [alice.public()]
        );

        let a = [alice.public()];
        db.note_authors_asked(&a, t).unwrap();
        assert_eq!(due(t + HOUR - 1), [bob.public()]);
        assert_eq!(due(t + HOUR), [alice.public(), bob.public()]);
        db.note_authors_asked(&a, t + HOUR).unwrap();
        assert!(!due(t + 3 * HOUR - 1).contains(&alice.public()));
        db.note_authors_asked(&a, t + 3 * HOUR).unwrap();
        assert!(!due(t + 7 * HOUR - 1).contains(&alice.public()));
        assert!(due(t + 7 * HOUR).contains(&alice.public()));

        let hers = profile(&alice, t - 5);
        db.take_author_profile(&alice.public(), &hers, t - 5, t + 7 * HOUR)
            .unwrap();
        assert_eq!(due(t + 8 * HOUR), [bob.public()]);
        assert_eq!(
            db.newest_author_profile(&alice.public())
                .unwrap()
                .map(|(_, ms)| ms),
            Some(t - 5)
        );
        assert!(db.mark_author_stale(&alice.public(), t + 8 * HOUR).unwrap());
        assert!(!db.mark_author_stale(&alice.public(), t + 8 * HOUR).unwrap());
        assert_eq!(due(t + 8 * HOUR), [alice.public(), bob.public()]);
        db.author_reached(&alice.public()).unwrap();
        assert_eq!(due(t + 8 * HOUR), [bob.public()]);

        assert!(db.is_community_author(&c, &alice.public()).unwrap());
        db.conn()
            .execute("DELETE FROM community_live WHERE id = 'a'", [])
            .unwrap();
        assert!(!db.is_community_author(&c, &alice.public()).unwrap());
        assert_eq!(db.prune_community_authors().unwrap(), 1);
        assert!(db.newest_author_profile(&alice.public()).unwrap().is_none());
    }
}
