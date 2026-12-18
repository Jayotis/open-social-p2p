//! Issuing membership vouchers (ADR 0048 §5.1, §5.2, part 5.2c): the days
//! each subject's node served this one, and which vouchers the owner's node
//! is due to sign.
//!
//! Once a day, at an hour picked at random when the table was made, the
//! node looks at each subject in its work table. Kim's node served Alice's
//! something it needed on 3 days in the last 30, Alice is a recognized
//! member now, and Alice's node holds no voucher of hers for Kim, or one 20
//! days old or more: Alice's node signs one, naming the one it renews. A
//! renewal whose work has stopped isn't signed, and is looked at again each
//! day until the old voucher expires.
//!
//! Part 5.1b records real work (`db::community_work`); `fixture_work`
//! fills the table in tests and `osp-sim`.

use std::collections::BTreeMap;

use anyhow::Result;
use iroh::PublicKey;
use osp_proto::{
    community::CommunityId,
    object::ObjectId,
    standing::{self, DAY_MS, IssuerBasis, MAX_BASIS, MIN_ISSUERS, WORK_WINDOW_DAYS},
};
use rusqlite::{OptionalExtension, params};

use super::{Db, community_standing, community_walk};

/// Most subjects a community's work table keeps (ADR 0048 §5.1).
pub(crate) const MAX_WORK_SUBJECTS: i64 = 1_000;

/// A voucher the owner's node is due to sign.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Due {
    pub subject: PublicKey,
    /// The owner's voucher for the subject it renews, while that's valid.
    pub renews: Option<ObjectId>,
}

/// What the owner's node signs in one community today.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Vouching {
    /// Why the owner is a recognized member now.
    pub basis: IssuerBasis,
    pub due: Vec<Due>,
}

/// The UTC day `ms` falls on, counted from the Unix epoch.
fn day_of(ms: i64) -> i64 {
    ms.div_euclid(DAY_MS)
}

impl Db {
    /// Notes a qualifying day of `subject`'s node's work for this one in
    /// `community`, the UTC day of `at`: one row a subject a day. Rows past
    /// the 30-day window go; past 1,000 subjects in the community, the one
    /// with the fewest days goes, then the one whose last day is earliest,
    /// then by key. For fixtures and tests: the node's own recording is
    /// part 5.1's.
    #[cfg(any(test, feature = "community-fixtures"))]
    pub(crate) fn note_work_day(
        &self,
        community: &CommunityId,
        subject: &PublicKey,
        at: i64,
    ) -> Result<()> {
        let mut log = self.standing_log().batch();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        super::community_work::credit(
            &tx,
            community,
            subject,
            day_of(at),
            super::community_work::FIXTURE_SOURCE,
            &mut log,
        )?;
        tx.commit()?;
        // Still holding the database: numbered in commit order.
        self.standing_log().keep(log);
        Ok(())
    }

    /// Qualifying days of `subject`'s node in `community` in the 30 days to
    /// `now`'s, inclusive.
    #[cfg(test)]
    pub(crate) fn work_days(
        &self,
        community: &CommunityId,
        subject: &PublicKey,
        now: i64,
    ) -> Result<usize> {
        let n: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM community_work_days
             WHERE community = ?1 AND subject = ?2 AND day > ?3 AND day <= ?4",
            params![
                community.to_string(),
                subject.to_string(),
                day_of(now) - WORK_WINDOW_DAYS,
                day_of(now)
            ],
            |r| r.get(0),
        )?;
        Ok(n.max(0) as usize)
    }

    /// Whether it's time for the node's vouching: its hour of the day has
    /// come on a day it hasn't vouched yet. If so, that day is noted as
    /// done.
    pub(crate) fn take_vouching_turn(&self, now: i64) -> Result<bool> {
        let today = day_of(now);
        let since_midnight = now.rem_euclid(DAY_MS);
        Ok(self.conn().execute(
            "UPDATE community_vouching SET last_day = ?1
             WHERE ?2 >= hour_ms AND (last_day IS NULL OR last_day < ?1)",
            params![today, since_midnight],
        )? > 0)
    }

    /// Turns the owner's vouching in `community` on or off. False if it
    /// isn't subscribed to.
    pub(crate) fn set_vouching(&self, community: &CommunityId, on: bool) -> Result<bool> {
        Ok(self.conn().execute(
            "UPDATE community_subscriptions SET vouching = ?2 WHERE community = ?1",
            params![community.to_string(), on],
        )? > 0)
    }

    /// The vouchers `owner`'s node is due to sign in `community` at `now`,
    /// and the basis they name. None if the owner isn't a recognized member
    /// now by the vouchers this node has walked, or by founding standing,
    /// or is withdrawn, restricted or of unknown standing. A subject who
    /// has withdrawn gets none, nor one with a membership link waiting for
    /// the link it names, until that's resolved.
    pub(crate) fn vouchers_due(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<Option<Vouching>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        // Standing as of now: the owner vouches only while a member, not
        // withdrawn, restricted or unknown, and for nobody withdrawn
        // (ADR 0048 §5.2, "Leaving and rejoining").
        community_standing::refresh(&tx, community, now)?;
        let owner_now = community_standing::read(&tx, community, owner)?;
        if !matches!(owner_now.status, standing::Status::Member { .. }) {
            return Ok(None);
        }
        let Some(basis) = owner_basis(&tx, community, owner, now)? else {
            return Ok(None);
        };
        let subjects: Vec<(String, i64)> = tx
            .prepare(
                "SELECT subject, COUNT(*) FROM community_work_days
                 WHERE community = ?1 AND day > ?2 AND day <= ?3 AND subject != ?4
                 GROUP BY subject ORDER BY subject",
            )?
            .query_map(
                params![
                    c,
                    day_of(now) - WORK_WINDOW_DAYS,
                    day_of(now),
                    owner.to_string()
                ],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
            .collect::<rusqlite::Result<_>>()?;
        let mut due = Vec::new();
        for (subject, days) in subjects {
            let key: PublicKey = subject.parse()?;
            // Withdrawn, or a link of theirs still waiting, which may be a
            // withdrawal: deferred until it's known. A newcomer whose
            // vouchers are being walked isn't held back.
            if let standing::Status::Withdrawn { .. } =
                community_standing::read(&tx, community, &key)?.status
            {
                continue;
            }
            if community_standing::link_pending(&tx, community, &key)? {
                continue;
            }
            // The owner's latest voucher for the subject that this node
            // keeps, walked or not.
            let own: Option<(String, i64)> = tx
                .query_row(
                    "SELECT id, published_ms FROM community_walk
                     WHERE community = ?1 AND issuer = ?2 AND subject = ?3
                       AND verdict NOT IN ('refused', 'displaced')
                     ORDER BY published_ms DESC, id LIMIT 1",
                    params![c, owner.to_string(), subject],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let own_ms = own.as_ref().map(|(_, p)| *p);
            if !standing::voucher_due(days.max(0) as usize, own_ms, now)
                // A second in the same period would lose to the lower ID.
                || own_ms.is_some_and(|p| standing::period(p) == standing::period(now))
            {
                continue;
            }
            let renews = match own {
                Some((id, p)) if standing::valid_at(p, now) => Some(id.parse()?),
                _ => None,
            };
            due.push(Due {
                subject: key,
                renews,
            });
        }
        tx.commit()?;
        Ok(Some(Vouching { basis, due }))
    }

    /// Why `identity`, anyone's and not only the owner's, is a recognized
    /// member of `community` at `now` by what this node holds, as a voucher
    /// signed then would name it (`owner_basis`). For `osp-sim`, which has
    /// a withdrawn member and her colluders sign vouchers their own rules
    /// wouldn't (ADR 0048 §5.6, part 8).
    #[cfg(feature = "sim")]
    pub(crate) fn issuer_basis(
        &self,
        community: &CommunityId,
        identity: &PublicKey,
        now: i64,
    ) -> Result<Option<IssuerBasis>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        owner_basis(&tx, community, identity, now)
    }
}

/// Why `owner` is a recognized member of `community` at `now`, as a voucher
/// signed then would name it: founding standing, or the counted vouchers
/// for it, valid then and strictly earlier, the latest of each issuer, from
/// at least 2 issuers, up to 8, the most recent first. None if neither.
pub(super) fn owner_basis(
    tx: &rusqlite::Transaction,
    community: &CommunityId,
    owner: &PublicKey,
    now: i64,
) -> Result<Option<IssuerBasis>> {
    if let Some((activation, members)) = community_walk::founding(tx, community)?
        && members.contains(owner)
    {
        let until = standing::founding_until(community, owner, activation);
        if activation <= now && now < until {
            return Ok(Some(IssuerBasis::Founding));
        }
    }
    let rows: Vec<(String, String, i64)> = tx
        .prepare(
            "SELECT id, issuer, published_ms FROM community_walk
             WHERE community = ?1 AND subject = ?2 AND verdict = 'valid'
               AND published_ms < ?3 AND published_ms > ?3 - ?4
             ORDER BY published_ms DESC, id",
        )?
        .query_map(
            params![
                community.to_string(),
                owner.to_string(),
                now,
                standing::VOUCHER_VALID_MS
            ],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?
        .collect::<rusqlite::Result<_>>()?;
    // The first row of each issuer is its counted voucher: the latest, the
    // lowest ID on a tie.
    let mut counted: BTreeMap<String, (i64, String)> = BTreeMap::new();
    for (id, issuer, published) in rows {
        counted.entry(issuer).or_insert((published, id));
    }
    if counted.len() < MIN_ISSUERS {
        return Ok(None);
    }
    let mut latest: Vec<(i64, String)> = counted.into_values().collect();
    latest.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let vouchers = latest
        .into_iter()
        .take(MAX_BASIS)
        .map(|(_, id)| id.parse())
        .collect::<Result<_>>()?;
    Ok(Some(IssuerBasis::Vouchers { vouchers }))
}

#[cfg(all(test, feature = "community-fixtures"))]
mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        SignedObject,
        community::{CommunityBody, FixtureFounding},
    };

    use super::*;
    use crate::db::community_walk::tests::{
        T0, gardeners, key, open, sign_at, subscribed, verdict, voucher,
    };

    /// An hour into day `day` of the test.
    fn at(day: i64) -> i64 {
        T0 + day * DAY_MS + 3_600_000
    }

    fn work(db: &Db, c: &CommunityId, who: &SecretKey, days: &[i64]) {
        for d in days {
            db.note_work_day(c, &who.public(), at(*d)).unwrap();
        }
    }

    /// Who `owner`'s node would vouch for at `now`, and for whom it renews.
    fn due(db: &Db, c: &CommunityId, owner: &SecretKey, now: i64) -> Option<Vec<Due>> {
        db.vouchers_due(c, &owner.public(), now)
            .unwrap()
            .map(|v| v.due)
    }

    /// Takes `v` in at `now` and walks it.
    fn take(db: &Db, c: &CommunityId, v: &SignedObject, now: i64) {
        db.receive_community(v, None, now, |o| o.verify()).unwrap();
        db.walk_vouchers(c, standing::WALK_BATCH, now).unwrap();
    }

    /// Gardeners, founded at T0, with Alice, Bob and Carol as members.
    fn three_members(
        alice: &SecretKey,
        bob: &SecretKey,
        carol: &SecretKey,
    ) -> (SignedObject, CommunityId) {
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice.public(), bob.public(), carol.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        });
        let obj = sign_at(alice, None, body, T0);
        let id = CommunityId::of_founding(obj.id());
        (obj, id)
    }

    /// Alice, a founding member, is a member from activation. Kim's node
    /// serves hers on days 1 and 2: nothing due. On day 3 a voucher is,
    /// on Alice's founding standing, renewing nothing. Alice is never due
    /// one for herself.
    #[test]
    fn a_voucher_is_due_on_the_third_day_and_not_before() {
        let (_dir, db) = open();
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        work(&db, &c, &alice, &[1, 2, 3]);
        work(&db, &c, &kim, &[1, 2]);
        assert_eq!(due(&db, &c, &alice, at(2)), Some(Vec::new()));
        work(&db, &c, &kim, &[3]);
        assert_eq!(db.work_days(&c, &kim.public(), at(3)).unwrap(), 3);
        let v = db
            .vouchers_due(&c, &alice.public(), at(3))
            .unwrap()
            .unwrap();
        assert_eq!(v.basis, IssuerBasis::Founding);
        assert_eq!(
            v.due,
            [Due {
                subject: kim.public(),
                renews: None
            }]
        );
    }

    /// Alice's node vouched for Kim on day 12, on work from days 1 to 3.
    /// On day 31 it's too soon to renew. On day 32 it's 20 days old, but
    /// only day 3's work is left in the window: not renewed. Kim's node
    /// works again from day 32; on day 34, with three days in the window,
    /// it's due again, naming the one it renews. Once renewed, nothing is
    /// due until the next.
    #[test]
    fn renewed_at_20_days_and_not_while_the_work_has_stopped() {
        let (_dir, db) = open();
        let (alice, bob, carol, kim) = (key(1), key(2), key(9), key(3));
        let (found, c) = three_members(&alice, &bob, &carol);
        subscribed(&db, &found, &c);
        // Alice's standing past founding: Bob's and Carol's vouchers.
        take(&db, &c, &voucher(&bob, c, &alice, &[], 25), at(25));
        take(&db, &c, &voucher(&carol, c, &alice, &[], 25), at(25));
        work(&db, &c, &kim, &[1, 2, 3]);
        let first = voucher(&alice, c, &kim, &[], 12);
        take(&db, &c, &first, at(12));
        assert_eq!(verdict(&db, &first).as_deref(), Some("valid"));

        assert_eq!(due(&db, &c, &alice, at(31)), Some(Vec::new()));
        assert_eq!(due(&db, &c, &alice, at(32)), Some(Vec::new()));
        work(&db, &c, &kim, &[32, 33, 34]);
        assert_eq!(due(&db, &c, &alice, at(33)), Some(Vec::new()));
        assert_eq!(
            due(&db, &c, &alice, at(34)),
            Some(vec![Due {
                subject: kim.public(),
                renews: Some(first.id())
            }])
        );
        let renewal = voucher(&alice, c, &kim, &[], 34);
        take(&db, &c, &renewal, at(34));
        assert_eq!(due(&db, &c, &alice, at(35)), Some(Vec::new()));
    }

    /// Jimmy isn't a member: nothing is due from his node, whatever work it
    /// got. Alice is a member by founding until it ends, then by Bob's and
    /// Carol's vouchers, the latest first, and not once they expire.
    #[test]
    fn not_issued_while_the_owner_isnt_a_member() {
        let (_dir, db) = open();
        let (alice, bob, carol, kim, jimmy) = (key(1), key(2), key(9), key(3), key(4));
        let (found, c) = three_members(&alice, &bob, &carol);
        subscribed(&db, &found, &c);
        work(&db, &c, &kim, &[1, 2, 3]);
        assert_eq!(due(&db, &c, &jimmy, at(3)), None);

        let from_bob = voucher(&bob, c, &alice, &[], 25);
        let from_carol = voucher(&carol, c, &alice, &[], 26);
        take(&db, &c, &from_bob, at(26));
        take(&db, &c, &from_carol, at(26));
        let founding_ends = standing::founding_until(&c, &alice.public(), T0);
        let v = db
            .vouchers_due(&c, &alice.public(), at(26))
            .unwrap()
            .unwrap();
        assert_eq!(v.basis, IssuerBasis::Founding);
        let v = db
            .vouchers_due(&c, &alice.public(), founding_ends)
            .unwrap()
            .unwrap();
        assert_eq!(
            v.basis,
            IssuerBasis::Vouchers {
                vouchers: vec![from_carol.id(), from_bob.id()]
            }
        );
        // Bob's expires at day 55: one issuer isn't enough.
        assert_eq!(due(&db, &c, &alice, T0 + 55 * DAY_MS), None);
    }

    /// Kim's node served Alice's on 3 days, but Kim has withdrawn: nothing
    /// is due for her until she rejoins. Alice withdrawn vouches for
    /// nobody; Rita, a founding member under discipline, neither.
    #[test]
    fn none_for_a_withdrawn_subject_nor_from_a_withdrawn_or_restricted_owner() {
        use osp_proto::standing::{MembershipReactivation, MembershipWithdrawal};
        let (_dir, db) = open();
        let (alice, bob, kim, rita) = (key(1), key(2), key(3), key(6));
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice.public(), bob.public(), rita.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: vec![rita.public()],
        });
        let found = sign_at(&alice, None, body, T0);
        let c = CommunityId::of_founding(found.id());
        subscribed(&db, &found, &c);
        work(&db, &c, &kim, &[1, 2, 3]);
        work(&db, &c, &bob, &[1, 2, 3]);
        let left = sign_at(
            &kim,
            Some(c),
            CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after: None }),
            at(2),
        );
        take(&db, &c, &left, at(3));
        let subjects = |d: Option<Vec<Due>>| {
            let mut s: Vec<_> = d.unwrap().into_iter().map(|d| d.subject).collect();
            s.sort();
            s
        };
        assert_eq!(subjects(due(&db, &c, &alice, at(3))), [bob.public()]);
        assert_eq!(due(&db, &c, &rita, at(3)), None, "restricted");

        let back = sign_at(
            &kim,
            Some(c),
            CommunityBody::MembershipReactivation(MembershipReactivation {
                withdrawal: left.id(),
            }),
            at(3) + DAY_MS,
        );
        take(&db, &c, &back, at(4));
        work(&db, &c, &kim, &[4]);
        let mut both = vec![bob.public(), kim.public()];
        both.sort();
        assert_eq!(subjects(due(&db, &c, &alice, at(4))), both);

        // Bob's reactivation comes before the withdrawal it names: his
        // standing is unknown, and his voucher waits until it's resolved.
        // Lee, a newcomer with a voucher still being walked, isn't held back.
        let lee = key(7);
        work(&db, &c, &lee, &[2, 3, 4]);
        let walking = voucher(&bob, c, &lee, &[], 4);
        db.receive_community(&walking, None, at(4), |o| o.verify())
            .unwrap();
        let bob_left = sign_at(
            &bob,
            Some(c),
            CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after: None }),
            at(1),
        );
        let bob_back = sign_at(
            &bob,
            Some(c),
            CommunityBody::MembershipReactivation(MembershipReactivation {
                withdrawal: bob_left.id(),
            }),
            at(2) + DAY_MS,
        );
        let peer = Some(key(9).public());
        db.receive_community(&bob_back, peer, at(4), |o| o.verify())
            .unwrap();
        let mut kim_lee = vec![kim.public(), lee.public()];
        kim_lee.sort();
        assert_eq!(subjects(due(&db, &c, &alice, at(4) + 1)), kim_lee);
        db.receive_community(&bob_left, peer, at(4), |o| o.verify())
            .unwrap();
        let mut all = vec![bob.public(), kim.public(), lee.public()];
        all.sort();
        assert_eq!(subjects(due(&db, &c, &alice, at(4) + 2)), all);

        let alice_left = sign_at(
            &alice,
            Some(c),
            CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after: None }),
            at(5),
        );
        take(&db, &c, &alice_left, at(5));
        assert_eq!(due(&db, &c, &alice, at(5) + 1), None);
    }

    /// The work table keeps 30 days, and 1,000 subjects a community: past
    /// that, the subject with the fewest days goes, the one whose last day
    /// is earliest among those.
    #[test]
    fn the_work_table_keeps_30_days_and_1000_subjects() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        work(&db, &c, &kim, &[8, 9, 10]);
        let others: Vec<PublicKey> = (0..999u16)
            .map(|i| {
                let mut b = [200u8; 32];
                b[..2].copy_from_slice(&i.to_be_bytes());
                SecretKey::from_bytes(&b).public()
            })
            .collect();
        for o in &others {
            db.note_work_day(&c, o, at(10)).unwrap();
        }
        let subjects = |db: &Db| -> i64 {
            db.conn()
                .query_row(
                    "SELECT COUNT(DISTINCT subject) FROM community_work_days",
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!(subjects(&db), 1_000);
        work(&db, &c, &jimmy, &[11]);
        assert_eq!(subjects(&db), 1_000);
        assert_eq!(db.work_days(&c, &kim.public(), at(11)).unwrap(), 3);
        assert_eq!(db.work_days(&c, &jimmy.public(), at(11)).unwrap(), 1);
        let gone = others
            .iter()
            .filter(|o| db.work_days(&c, o, at(11)).unwrap() == 0)
            .count();
        assert_eq!(gone, 1);
        // Day 40: days 10 and before are past the window, and gone.
        work(&db, &c, &jimmy, &[40]);
        assert_eq!(db.work_days(&c, &kim.public(), at(40)).unwrap(), 0);
        assert_eq!(subjects(&db), 1);
    }

    /// The node vouches once a day, at its hour or after.
    #[test]
    fn the_vouching_hour_comes_once_a_day() {
        let (_dir, db) = open();
        let hour = 3_600_000;
        db.conn()
            .execute("UPDATE community_vouching SET hour_ms = ?1", [10 * hour])
            .unwrap();
        let midnight = (T0 / DAY_MS + 1) * DAY_MS;
        assert!(!db.take_vouching_turn(midnight + 9 * hour).unwrap());
        assert!(db.take_vouching_turn(midnight + 10 * hour).unwrap());
        assert!(!db.take_vouching_turn(midnight + 11 * hour).unwrap());
        let next = midnight + DAY_MS;
        assert!(!db.take_vouching_turn(next + 9 * hour).unwrap());
        assert!(db.take_vouching_turn(next + 23 * hour).unwrap());
    }
}
