//! Leaving and rejoining recognized membership on the node (ADR 0048 §5.3,
//! "Delivering the withdrawal", part 5.3c).
//!
//! Kim unsubscribes as a recognized member: her node signs a withdrawal,
//! and its first and only write is here, with a delivery list copied from
//! the community's peers before they're forgotten. Unsubscribed, nobody
//! would pull it from her node, so it's pushed, one peer at a time, each at
//! most once an hour and backing off to once a day, until 3 nodes hold it.
//! A peer that refuses it goes from the list; one that doesn't answer stays
//! (dishonesty, not connectivity). After 30 days it gives up, and keeps the
//! withdrawal to go out again if she subscribes again. Her reactivation
//! empties it.
//!
//! A subscription starts out "rejoining": it signs no reactivation until it
//! has read a peer's membership list to its end, so a node whose remains
//! went learns her chain before extending it.

use anyhow::{Context, Result};
use iroh::EndpointId;
use osp_proto::{SignedObject, community::CommunityId, standing::DAY_MS};
use rusqlite::{OptionalExtension, params};

use super::{Db, community_standing};

/// Peers copied into a delivery list, beyond the contact.
pub(crate) const DELIVERY_PEERS: i64 = 16;
/// Distinct nodes holding it before delivery is done.
pub(crate) const HELD_ENOUGH: i64 = 3;
/// The wait after a peer's first temporary failure, doubling to a day.
const FIRST_WAIT_MS: i64 = 60 * 60 * 1000;
/// How long delivery goes on before it gives up.
pub(crate) const GIVE_UP_MS: i64 = 30 * DAY_MS;

/// How one try went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Held,
    Refused,
    /// Busy, out of reach, or not yet able to take it: tried again later.
    NotNow,
}

/// The owner's withdrawal from one community, as delivery stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaving {
    pub community: CommunityId,
    /// Nodes that answered held.
    pub held: usize,
    /// Peers left to try.
    pub peers: usize,
    /// 30 days passed without 3 holding it. It goes out again if the owner
    /// subscribes again.
    pub gave_up: bool,
}

/// One try due now.
#[derive(Debug, Clone)]
pub(crate) struct Due {
    pub community: CommunityId,
    pub peer: EndpointId,
    pub record: SignedObject,
}

impl Db {
    /// Whether the owner's leaving of `community` at `now` is public: their
    /// withdrawal's `after` if it is (none to start the chain), with
    /// standing brought up to `now` first.
    pub(crate) fn withdrawal_due(
        &self,
        community: &CommunityId,
        owner: &iroh::PublicKey,
        now: i64,
    ) -> Result<Option<Option<osp_proto::object::ObjectId>>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        community_standing::refresh(&tx, community, now)?;
        let due = community_standing::withdrawal_due(&tx, community, owner, now)?;
        tx.commit()?;
        Ok(due)
    }

    /// Puts the owner's signed withdrawal from `community` in the outbox,
    /// with up to 16 of its peers, the most recently reachable first, and
    /// its contact: one transaction, before the peers are forgotten. One
    /// already there (an earlier leaving, undelivered) is replaced.
    pub(crate) fn queue_withdrawal(
        &self,
        community: &CommunityId,
        record: &SignedObject,
        now: i64,
    ) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        tx.execute(
            "DELETE FROM membership_outbox_peers WHERE community = ?1",
            params![c],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO membership_outbox (community, record, signed, queued_ms)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                c,
                record.id().to_string(),
                serde_json::to_string(record)?,
                now
            ],
        )?;
        let copied = tx.execute(
            "INSERT OR IGNORE INTO membership_outbox_peers (community, peer, next_ms)
             SELECT community, peer, ?2 FROM (
                 SELECT community, peer FROM community_peers
                 WHERE community = ?1 AND kind = 'reachable'
                 ORDER BY served_ms DESC, peer LIMIT ?3)
             UNION
             SELECT community, peer, ?2 FROM community_peers
             WHERE community = ?1 AND source = 'contact'",
            params![c, now, DELIVERY_PEERS],
        )?;
        tx.commit()?;
        Ok(copied)
    }

    /// For each withdrawal still being delivered, the one peer whose turn
    /// has come, if any: the earliest due, then by key.
    pub(crate) fn deliveries_due(&self, now: i64) -> Result<Vec<Due>> {
        let rows: Vec<(String, String, String)> = self
            .conn()
            .prepare(
                "SELECT o.community, p.peer, o.signed FROM membership_outbox o
                 JOIN membership_outbox_peers p ON p.community = o.community
                 WHERE o.gave_up = 0 AND p.held = 0 AND p.next_ms <= ?1
                   AND p.peer = (
                       SELECT q.peer FROM membership_outbox_peers q
                       WHERE q.community = o.community AND q.held = 0 AND q.next_ms <= ?1
                       ORDER BY q.next_ms, q.peer LIMIT 1)",
            )?
            .query_map(params![now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(c, p, signed)| {
                Ok(Due {
                    community: c.parse()?,
                    peer: p.parse()?,
                    record: serde_json::from_str(&signed).context("corrupt outbox entry")?,
                })
            })
            .collect()
    }

    /// Notes how a try went. Held by 3: delivery is done, and the entry
    /// goes. Returns whether it's done.
    pub(crate) fn delivered(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        outcome: Outcome,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        match outcome {
            Outcome::Held => {
                tx.execute(
                    "UPDATE membership_outbox_peers SET held = 1
                     WHERE community = ?1 AND peer = ?2",
                    params![c, p],
                )?;
            }
            Outcome::Refused => {
                tx.execute(
                    "DELETE FROM membership_outbox_peers WHERE community = ?1 AND peer = ?2",
                    params![c, p],
                )?;
            }
            Outcome::NotNow => {
                // An hour, then 2, 4, ... up to a day.
                tx.execute(
                    "UPDATE membership_outbox_peers
                     SET tries = tries + 1,
                         next_ms = ?3 + min(?4, ?5 << min(tries, 5))
                     WHERE community = ?1 AND peer = ?2",
                    params![c, p, now, DAY_MS, FIRST_WAIT_MS],
                )?;
            }
        }
        let held: i64 = tx.query_row(
            "SELECT COUNT(*) FROM membership_outbox_peers WHERE community = ?1 AND held = 1",
            params![c],
            |r| r.get(0),
        )?;
        let done = held >= HELD_ENOUGH;
        if done {
            forget(&tx, &c)?;
        }
        tx.commit()?;
        Ok(done)
    }

    /// Gives up delivering withdrawals queued 30 days ago, and returns
    /// their communities, for the owner to be told. Each is kept, to go out
    /// again if the owner subscribes again.
    pub(crate) fn give_up_deliveries(&self, now: i64) -> Result<Vec<CommunityId>> {
        let gone: Vec<String> = self
            .conn()
            .prepare(
                "UPDATE membership_outbox SET gave_up = 1
                 WHERE gave_up = 0 AND queued_ms <= ?1 RETURNING community",
            )?
            .query_map(params![now - GIVE_UP_MS], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        gone.into_iter().map(|c| c.parse()).collect()
    }

    /// The owner's withdrawal from `community` still in the outbox, if any.
    pub(crate) fn queued_withdrawal(
        &self,
        community: &CommunityId,
    ) -> Result<Option<SignedObject>> {
        let signed: Option<String> = self
            .conn()
            .query_row(
                "SELECT signed FROM membership_outbox WHERE community = ?1",
                params![community.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        signed
            .map(|s| serde_json::from_str(&s).context("corrupt outbox entry"))
            .transpose()
    }

    /// Every withdrawal of the owner's still in the outbox, as delivery
    /// stands: the owner is told while it's undelivered, and if it gave up.
    pub(crate) fn leaving(&self) -> Result<Vec<Leaving>> {
        let rows: Vec<(String, i64, i64, bool)> = self
            .conn()
            .prepare(
                "SELECT o.community,
                        (SELECT COUNT(*) FROM membership_outbox_peers p
                         WHERE p.community = o.community AND p.held = 1),
                        (SELECT COUNT(*) FROM membership_outbox_peers p
                         WHERE p.community = o.community AND p.held = 0),
                        o.gave_up
                 FROM membership_outbox o ORDER BY o.community",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(c, held, peers, gave_up)| {
                Ok(Leaving {
                    community: c.parse()?,
                    held: held.max(0) as usize,
                    peers: peers.max(0) as usize,
                    gave_up,
                })
            })
            .collect()
    }

    /// A reactivation was signed: the outbox for `community` empties. The
    /// withdrawal stays wherever it reached.
    pub(crate) fn empty_outbox(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        forget(&tx, &community.to_string())?;
        tx.commit()?;
        Ok(())
    }

    /// A new subscription to `community` signs no reactivation until it has
    /// read a peer's membership list to its end.
    pub(crate) fn begin_rejoining(&self, community: &CommunityId) -> Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO membership_rejoining (community) VALUES (?1)",
            params![community.to_string()],
        )?;
        Ok(())
    }

    /// A peer's membership list of `community` was read to its end.
    pub(crate) fn membership_read(&self, community: &CommunityId) -> Result<()> {
        self.conn().execute(
            "DELETE FROM membership_rejoining WHERE community = ?1",
            params![community.to_string()],
        )?;
        Ok(())
    }

    /// The withdrawal of the owner's that a reactivation would name in
    /// `community` at `now`, if one may be signed: the subscription is
    /// active and has caught up and read its membership, the owner's chain
    /// ends with that withdrawal, and 24 hours have passed since it. With
    /// when it may be, if that's later.
    pub(crate) fn reactivation_due(
        &self,
        community: &CommunityId,
        owner: &iroh::PublicKey,
        now: i64,
    ) -> Result<Option<(osp_proto::object::ObjectId, i64)>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let ready = tx
            .query_row(
                "SELECT 1 FROM community_subscriptions WHERE community = ?1 AND state = 'active'
                   AND community NOT IN (SELECT community FROM community_catch_up)
                   AND community NOT IN (SELECT community FROM membership_rejoining)",
                params![c],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !ready {
            return Ok(None);
        }
        community_standing::refresh(&tx, community, now)?;
        let due = community_standing::reactivation_due(&tx, community, owner)?;
        tx.commit()?;
        Ok(due)
    }
}

fn forget(tx: &rusqlite::Transaction, community: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM membership_outbox WHERE community = ?1",
        params![community],
    )?;
    tx.execute(
        "DELETE FROM membership_outbox_peers WHERE community = ?1",
        params![community],
    )?;
    Ok(())
}

#[cfg(all(test, feature = "community-fixtures"))]
mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        community::CommunityBody,
        standing::{MembershipReactivation, MembershipWithdrawal},
    };

    use super::*;
    use crate::db::community_walk::tests::{
        T0, gardeners, key, open, receive, sign_at, subscribed, voucher, walk_all,
    };

    fn leave(
        by: &SecretKey,
        c: CommunityId,
        after: Option<&SignedObject>,
        at: i64,
    ) -> SignedObject {
        let body = CommunityBody::MembershipWithdrawal(MembershipWithdrawal {
            after: after.map(|a| a.id()),
        });
        sign_at(by, Some(c), body, at)
    }

    fn rejoin(by: &SecretKey, c: CommunityId, w: &SignedObject, at: i64) -> SignedObject {
        let body =
            CommunityBody::MembershipReactivation(MembershipReactivation { withdrawal: w.id() });
        sign_at(by, Some(c), body, at)
    }

    fn day(d: i64) -> i64 {
        T0 + d * DAY_MS
    }

    /// `n` reachable peers, served `n` ms apart, and a contact.
    fn peers(db: &Db, c: &CommunityId, n: u8) -> (Vec<EndpointId>, EndpointId) {
        let conn = db.conn();
        let reachable: Vec<EndpointId> = (0..n).map(|i| key(100 + i).public()).collect();
        for (i, p) in reachable.iter().enumerate() {
            conn.execute(
                "INSERT INTO community_peers (community, peer, added_ms, kind, source, served_ms)
                 VALUES (?1, ?2, 0, 'reachable', 'referral', ?3)",
                params![c.to_string(), p.to_string(), i as i64],
            )
            .unwrap();
        }
        let contact = key(99).public();
        conn.execute(
            "INSERT INTO community_peers (community, peer, added_ms, kind, source)
             VALUES (?1, ?2, 0, 'potential', 'contact')",
            params![c.to_string(), contact.to_string()],
        )
        .unwrap();
        (reachable, contact)
    }

    /// Alice, a founding member, has held standing: her leaving is public,
    /// starting the chain. Kim never held it: hers is private. Kim with two
    /// vouchers is a Reader; withdrawn, she has nothing to withdraw again;
    /// back, her next one names her reactivation.
    #[test]
    fn a_withdrawal_is_due_only_for_someone_who_held_standing_since_their_last() {
        let (_dir, db) = open();
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        assert_eq!(
            db.withdrawal_due(&c, &alice.public(), day(5)).unwrap(),
            Some(None)
        );
        assert_eq!(db.withdrawal_due(&c, &kim.public(), day(5)).unwrap(), None);

        for v in [
            voucher(&alice, c, &kim, &[], 3),
            voucher(&bob, c, &kim, &[], 4),
        ] {
            receive(&db, &v).unwrap();
        }
        walk_all(&db, &c);
        assert_eq!(
            db.withdrawal_due(&c, &kim.public(), day(6)).unwrap(),
            Some(None)
        );
        let w = leave(&kim, c, None, day(7));
        receive(&db, &w).unwrap();
        assert_eq!(db.withdrawal_due(&c, &kim.public(), day(8)).unwrap(), None);
        let r = rejoin(&kim, c, &w, day(8));
        receive(&db, &r).unwrap();
        assert_eq!(
            db.withdrawal_due(&c, &kim.public(), day(9)).unwrap(),
            Some(Some(r.id()))
        );
        // Her standing lapsed on day 33: she held standing after
        // rejoining, so leaving on day 40 is still public.
        assert_eq!(
            db.withdrawal_due(&c, &kim.public(), day(40)).unwrap(),
            Some(Some(r.id()))
        );
    }

    /// The outbox takes the withdrawal with 16 peers, the most recently
    /// served first, and the contact. One peer a round is tried; a refusal
    /// drops it, a timeout keeps it for an hour, then 2; 3 held ends it.
    /// It survives a restart.
    #[test]
    fn the_outbox_delivers_to_3_drops_refusals_and_backs_off() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let (alice, bob) = (key(1), key(2));
        let (found, c) = gardeners(&alice, &bob);
        let w = leave(&alice, c, None, day(5));
        let (reachable, contact) = {
            let db = Db::open(&path).unwrap();
            subscribed(&db, &found, &c);
            let p = peers(&db, &c, 20);
            assert_eq!(db.queue_withdrawal(&c, &w, day(5)).unwrap(), 17);
            p
        };
        let db = Db::open(&path).unwrap();
        // The newest-served 16, and the contact; the 4 oldest left out.
        let listed: Vec<String> = db
            .conn()
            .prepare("SELECT peer FROM membership_outbox_peers ORDER BY peer")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(listed.contains(&contact.to_string()));
        for old in &reachable[..4] {
            assert!(!listed.contains(&old.to_string()));
        }
        assert_eq!(db.queued_withdrawal(&c).unwrap().unwrap().id(), w.id());

        let mut t = day(5);
        let one = |t: i64| {
            let due = db.deliveries_due(t).unwrap();
            assert!(due.len() <= 1, "one peer at a time");
            due.into_iter().next()
        };
        let first = one(t).unwrap();
        assert_eq!(first.record.id(), w.id());
        assert!(!db.delivered(&c, &first.peer, Outcome::Refused, t).unwrap());
        let timed_out = one(t).unwrap().peer;
        db.delivered(&c, &timed_out, Outcome::NotNow, t).unwrap();
        let tries = |p: &EndpointId| -> (i64, i64) {
            db.conn()
                .query_row(
                    "SELECT tries, next_ms FROM membership_outbox_peers WHERE peer = ?1",
                    params![p.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap()
        };
        assert_eq!(
            tries(&timed_out),
            (1, t + FIRST_WAIT_MS),
            "kept, an hour on"
        );
        t += 1;
        db.delivered(&c, &timed_out, Outcome::NotNow, t).unwrap();
        assert_eq!(tries(&timed_out), (2, t + 2 * FIRST_WAIT_MS));
        for _ in 0..10 {
            db.delivered(&c, &timed_out, Outcome::NotNow, t).unwrap();
        }
        assert_eq!(tries(&timed_out).1, t + DAY_MS, "backing off to a day");
        let refused_gone: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM membership_outbox_peers WHERE peer = ?1",
                params![first.peer.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(refused_gone, 0, "a refusal drops the peer");

        let left = &db.leaving().unwrap()[0];
        assert_eq!((left.held, left.peers, left.gave_up), (0, 16, false));
        for n in 1..=3 {
            let p = one(t).unwrap().peer;
            let done = db.delivered(&c, &p, Outcome::Held, t).unwrap();
            assert_eq!(done, n == 3);
        }
        assert!(db.leaving().unwrap().is_empty(), "3 held: done");
        assert!(one(t).is_none());
    }

    /// Undelivered for 30 days: given up, the owner told, and kept to go
    /// out on subscribing again. A reactivation empties it.
    #[test]
    fn after_30_days_it_gives_up_and_keeps_the_withdrawal() {
        let (_dir, db) = open();
        let (alice, bob) = (key(1), key(2));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        peers(&db, &c, 2);
        let w = leave(&alice, c, None, day(5));
        db.queue_withdrawal(&c, &w, day(5)).unwrap();
        assert!(db.give_up_deliveries(day(35) - 1).unwrap().is_empty());
        assert_eq!(db.give_up_deliveries(day(35)).unwrap(), [c]);
        assert!(
            db.give_up_deliveries(day(36)).unwrap().is_empty(),
            "told once"
        );
        assert!(db.leaving().unwrap()[0].gave_up);
        assert!(db.deliveries_due(day(36)).unwrap().is_empty());
        assert!(db.queued_withdrawal(&c).unwrap().is_some());
        db.empty_outbox(&c).unwrap();
        assert!(db.leaving().unwrap().is_empty());
    }

    /// A reactivation is due only once the subscription is active, caught
    /// up and has read a peer's membership list, the owner's chain ends
    /// with a withdrawal, and from 24 hours after it.
    #[test]
    fn a_reactivation_waits_for_the_membership_list_and_24_hours() {
        let (_dir, db) = open();
        let (alice, bob) = (key(1), key(2));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(1)).unwrap(),
            None
        );
        let w = leave(&alice, c, None, day(2));
        receive(&db, &w).unwrap();
        db.begin_rejoining(&c).unwrap();
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(4)).unwrap(),
            None,
            "its membership list not read yet"
        );
        db.membership_read(&c).unwrap();
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(4)).unwrap(),
            Some((w.id(), day(3)))
        );
        let r = rejoin(&alice, c, &w, day(4));
        receive(&db, &r).unwrap();
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(5)).unwrap(),
            None
        );
    }
}
