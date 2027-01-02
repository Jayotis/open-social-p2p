//! Sponsorship (ADR 0048 §5.5): whether one counts, by the evidence it
//! names, and what the owner's node checks before signing one.
//!
//! Two questions, read two ways. **Does a sponsorship count?** By what it
//! names alone: its Writer basis (the founding record, or a recognition and
//! its acceptance, which must count by what *it* names) and its member
//! basis at its `published`. Nothing the sponsor signs later is read, so a
//! withdrawal or resignation they backdate takes nothing back. A node
//! missing some of the evidence reads it as not yet known, never as not
//! counting. **May the owner's node sign one now?** Only with current
//! authority (a member, and a Writer, Moderator or Founder, their
//! membership settled here) and within the issuing limits: 10 live, 10 new
//! in 14 days. Withdrawals are never limited.

use anyhow::{Context, Result, ensure};
use iroh::PublicKey;
use osp_proto::{
    community::CommunityId,
    object::ObjectId,
    sponsorship::{
        self, Issued, NamedRecognition, SponsorshipFacts, SponsorshipWithdrawalFacts, WriterBasis,
    },
    standing::{BasisCheck, IssuerBasis},
    writer::{self, AnswerFacts, AnswerKind, RecognitionFacts},
};
use rusqlite::{OptionalExtension, Transaction, params};

use super::{
    Db, community_standing, community_vouching, community_walk,
    community_writer::{answers_by, owner_standing, parsed, recognitions_of},
};

const SPONSORSHIP: &str = "sponsorship";
const SPONSORSHIP_WITHDRAWAL: &str = "sponsorship_withdrawal";

/// Whether a sponsorship counts (`Db::sponsorship_counts`).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sponsored {
    /// What it names shows its sponsor a Writer, Moderator or Founder with
    /// standing then.
    Counts,
    /// It doesn't.
    DoesNot,
    /// Some of what it names isn't held here, or is still being walked.
    NotYetKnown,
}

/// The stored record `id` in `community`, read with `facts`, if it's here.
fn held<T>(
    tx: &Transaction,
    community: &CommunityId,
    id: &ObjectId,
    facts: impl Fn(ObjectId, &osp_proto::community::CommunityRecord) -> Option<T>,
) -> Result<Option<T>> {
    let signed: Option<String> = tx
        .query_row(
            "SELECT signed FROM community_records WHERE id = ?1 AND community = ?2",
            params![id.to_string(), community.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match signed {
        Some(signed) => facts(*id, &parsed(&signed)?),
        None => None,
    })
}

/// Whether the recognition `r` counts, by what it names
/// ([`writer::recognition_check`]).
pub(super) fn recognition_counts(
    tx: &Transaction,
    community: &CommunityId,
    r: &RecognitionFacts,
) -> Result<BasisCheck> {
    let office = community_standing::office_by_record(tx, community, &r.moderator)?;
    let evidence = community_walk::evidence(tx, community, &r.member_basis)?;
    Ok(writer::recognition_check(r, office, &evidence))
}

/// Whether `s` counts by what it names, as held in `community`.
pub(super) fn check(
    tx: &Transaction,
    community: &CommunityId,
    s: &SponsorshipFacts,
) -> Result<BasisCheck> {
    let by_record = community_standing::writer_by_record(tx, community, &s.sponsor)?;
    let (rec, acc) = match &s.writer_basis {
        WriterBasis::Recognition {
            recognition,
            acceptance,
        } => (
            held(tx, community, recognition, RecognitionFacts::of)?,
            held(tx, community, acceptance, AnswerFacts::of)?,
        ),
        WriterBasis::Founding | WriterBasis::Revision { .. } => (None, None),
    };
    let counted = match &rec {
        Some(r) => Some(recognition_counts(tx, community, r)?),
        None => None,
    };
    let writer = sponsorship::writer_basis_check(
        s,
        by_record,
        NamedRecognition {
            recognition: rec.as_ref(),
            acceptance: acc.as_ref(),
        },
        |_| counted.expect("read with the recognition"),
    );
    let evidence = community_walk::evidence(tx, community, &s.member_basis)?;
    Ok(sponsorship::sponsorship_check(s, writer, &evidence))
}

/// The owner's sponsorships in `community`, as the issuing limits read
/// them, and the IDs of those they withdrew.
pub(super) fn issued_by(
    tx: &Transaction,
    community: &CommunityId,
    owner: &PublicKey,
) -> Result<Vec<Issued>> {
    let rows: Vec<(String, String, String)> = tx
        .prepare(
            "SELECT id, kind, signed FROM community_records
             WHERE community = ?1 AND actor = ?2 AND kind IN (?3, ?4)",
        )?
        .query_map(
            params![
                community.to_string(),
                owner.to_string(),
                SPONSORSHIP,
                SPONSORSHIP_WITHDRAWAL
            ],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?
        .collect::<rusqlite::Result<_>>()?;
    let mut mine = Vec::new();
    let mut withdrawn = std::collections::BTreeSet::new();
    for (id, kind, signed) in rows {
        let record = parsed(&signed)?;
        if kind == SPONSORSHIP {
            mine.extend(SponsorshipFacts::of(id.parse()?, &record));
        } else if let Some(w) = SponsorshipWithdrawalFacts::of(id.parse()?, &record) {
            withdrawn.insert(w.sponsorship);
        }
    }
    Ok(mine
        .into_iter()
        .map(|s| Issued {
            published_ms: s.published_ms,
            withdrawn: withdrawn.contains(&s.id),
        })
        .collect())
}

/// The Writer basis the owner's sponsorship names now: the founding record,
/// or the latest recognition of them they accepted and haven't resigned
/// that counts by what it names.
pub(super) fn owner_writer_basis(
    tx: &Transaction,
    community: &CommunityId,
    owner: &PublicKey,
) -> Result<Option<WriterBasis>> {
    if community_standing::writer_by_record(tx, community, owner)? {
        return Ok(Some(WriterBasis::Founding));
    }
    let answers = answers_by(tx, community, owner)?;
    let mut recognitions = recognitions_of(tx, community, owner)?;
    recognitions.sort_by_key(|r| std::cmp::Reverse((r.published_ms, r.id)));
    for r in recognitions {
        let named = || answers.iter().filter(|a| writer::answers(a, &r));
        if named().any(|a| a.kind == AnswerKind::Resignation) {
            continue;
        }
        let Some(acc) = named()
            .filter(|a| a.kind == AnswerKind::Acceptance)
            .min_by_key(|a| (a.published_ms, a.id))
        else {
            continue;
        };
        if recognition_counts(tx, community, &r)? == BasisCheck::Holds {
            return Ok(Some(WriterBasis::Recognition {
                recognition: r.id,
                acceptance: acc.id,
            }));
        }
    }
    Ok(None)
}

impl Db {
    /// Whether the sponsorship `id`, held here, counts, by what it names
    /// (ADR 0048 §5.5): the same whenever it's read once that's all here
    /// and walked. A withdrawal doesn't change it: those are ordered against
    /// placements. For tests: a placement is checked by the same `check`
    /// (`Db::check_place`).
    #[cfg(test)]
    pub(crate) fn sponsorship_counts(&self, id: &ObjectId) -> Result<Sponsored> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (signed, community): (String, String) = tx
            .query_row(
                "SELECT signed, community FROM community_records WHERE id = ?1 AND kind = ?2",
                params![id.to_string(), SPONSORSHIP],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .context("no such sponsorship here")?;
        let s = SponsorshipFacts::of(*id, &parsed(&signed)?)
            .context("a stored sponsorship isn't one")?;
        Ok(match check(&tx, &community.parse()?, &s)? {
            BasisCheck::Holds => Sponsored::Counts,
            BasisCheck::Fails(_) => Sponsored::DoesNot,
            BasisCheck::Unknown { .. } => Sponsored::NotYetKnown,
        })
    }

    /// Before the owner sponsors a post by `author`: not their own; the
    /// owner a member and a Writer, Moderator or Founder now; within the
    /// issuing limits. Returns the bases it names: why they're a Writer or
    /// hold an office, and their membership now, as their vouchers would
    /// name it.
    #[cfg(test)]
    pub(crate) fn check_sponsor(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        author: &PublicKey,
        now: i64,
    ) -> Result<(WriterBasis, IssuerBasis)> {
        self.check_sponsor_within(community, owner, author, now, true)
    }

    /// `check_sponsor`, with the issuing limits checked only if `limits`:
    /// `osp-sim`'s dishonest Writer signs past them (ADR 0048 §5.6, part
    /// 12). Nodes don't enforce the limits on intake, so what that costs
    /// others is what the run measures.
    pub(crate) fn check_sponsor_within(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        author: &PublicKey,
        now: i64,
        limits: bool,
    ) -> Result<(WriterBasis, IssuerBasis)> {
        ensure!(
            author != owner,
            "you start your own threads: sponsoring is for others' posts"
        );
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let me = owner_standing(&tx, community, owner, now)?;
        ensure!(
            sponsorship::may_sponsor(&me),
            "only a Writer, moderator or founder with standing can sponsor a post there, \
             and you aren't one now"
        );
        if limits
            && let Some(why) = sponsorship::issue_limit(now, &issued_by(&tx, community, owner)?)
        {
            anyhow::bail!(why);
        }
        let writer_basis = owner_writer_basis(&tx, community, owner)?
            .context("the records that make you a Writer there aren't all checked here yet")?;
        let member_basis = community_vouching::owner_basis(&tx, community, owner, now)?.context(
            "the vouchers that make you a member there aren't all checked on this node yet",
        )?;
        tx.commit()?;
        Ok((writer_basis, member_basis))
    }

    /// Before the owner withdraws `id`: a sponsorship of theirs here, not
    /// already withdrawn. Never limited, and never waits on standing.
    pub(crate) fn check_withdraw_sponsorship(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        id: &ObjectId,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let s = held(&tx, community, id, SponsorshipFacts::of)?
            .context("there's no sponsorship with that ID here")?;
        ensure!(
            s.sponsor == *owner,
            "only its sponsor can withdraw a sponsorship"
        );
        let already: bool = tx
            .query_row(
                "SELECT 1 FROM community_records r
                 JOIN community_deps d ON d.record = r.id
                 WHERE r.community = ?1 AND r.actor = ?2 AND r.kind = ?3 AND d.needs = ?4",
                params![
                    community.to_string(),
                    owner.to_string(),
                    SPONSORSHIP_WITHDRAWAL,
                    id.to_string()
                ],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        ensure!(!already, "you've already withdrawn that sponsorship");
        Ok(())
    }
}

#[cfg(all(test, feature = "community-fixtures"))]
mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        SignedObject,
        community::{CommunityBody, CommunityDelete, FixtureFounding, Scope},
        sponsorship::{Sponsorship, SponsorshipWithdrawal},
        standing::{DAY_MS, MembershipWithdrawal},
        writer::{ModeratorBasis, WriterAcceptance, WriterRecognition, WriterResignation},
    };

    use super::*;
    use crate::community::Received;
    use crate::db::community_walk::tests::{T0, key, open, sign_at, subscribed, voucher, walk_all};

    fn at(day: i64) -> i64 {
        T0 + day * DAY_MS
    }

    fn post() -> ObjectId {
        ObjectId::from_bytes([5; 32])
    }

    /// Gardeners: Alice founds it with Bob and Kim; Alice is a founder and
    /// Bob a Writer by the founding record.
    fn gardeners(
        alice: &SecretKey,
        bob: &SecretKey,
        kim: &SecretKey,
    ) -> (SignedObject, CommunityId) {
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice.public(), bob.public(), kim.public()],
            rules: String::new(),
            founders: vec![alice.public()],
            writers: vec![bob.public()],
            restricted: Vec::new(),
        });
        let obj = sign_at(alice, None, body, T0);
        let c = CommunityId::of_founding(obj.id());
        (obj, c)
    }

    fn sponsor(
        by: &SecretKey,
        c: CommunityId,
        author: &SecretKey,
        writer_basis: WriterBasis,
        member_basis: IssuerBasis,
        t: i64,
    ) -> SignedObject {
        let body = CommunityBody::Sponsorship(Sponsorship {
            post: post(),
            author: author.public(),
            writer_basis,
            member_basis,
        });
        sign_at(by, Some(c), body, t)
    }

    fn by_founding(by: &SecretKey, c: CommunityId, author: &SecretKey, t: i64) -> SignedObject {
        sponsor(
            by,
            c,
            author,
            WriterBasis::Founding,
            IssuerBasis::Founding,
            t,
        )
    }

    fn withdraw(by: &SecretKey, c: CommunityId, s: &SignedObject, t: i64) -> SignedObject {
        let body = CommunityBody::SponsorshipWithdrawal(SponsorshipWithdrawal {
            sponsorship: s.id(),
        });
        sign_at(by, Some(c), body, t)
    }

    /// Bob, a Writer, and Alice, a founder, sponsor Jimmy's post by the
    /// founding record; Kim, a Reader, and Mallory, a stranger, can't.
    /// Jo, recognized by Alice and a member by Alice's and Bob's vouchers,
    /// sponsors naming them all: her sponsorship comes first and waits for
    /// what it names (late evidence is pending, never refused), is kept
    /// once it's here, isn't known while her vouchers are walked, and then
    /// counts. Dated before she accepted, it's refused. Then Jo resigns and
    /// leaves, both dated before her sponsorship: it still counts, and her
    /// node can't sponsor now.
    #[test]
    fn a_sponsorship_counts_by_the_evidence_it_names() {
        let (_dir, db) = open();
        let [alice, bob, kim, jimmy, jo, mallory] = [1, 2, 3, 4, 5, 6].map(key);
        let (found, c) = gardeners(&alice, &bob, &kim);
        subscribed(&db, &found, &c);
        let now = at(8);
        let take = |obj: &SignedObject| db.receive_community(obj, None, now, |o| o.verify());

        for by in [&bob, &alice] {
            let s = by_founding(by, c, &jimmy, at(1));
            assert_eq!(take(&s).unwrap(), Received::Stored { woke: 0 });
            assert_eq!(db.sponsorship_counts(&s.id()).unwrap(), Sponsored::Counts);
        }
        for by in [&kim, &mallory] {
            let err = take(&by_founding(by, c, &jimmy, at(1))).unwrap_err();
            assert!(err.to_string().contains("doesn't count"), "{err:#}");
        }

        let (va, vb) = (
            voucher(&alice, c, &jo, &[], 3),
            voucher(&bob, c, &jo, &[], 4),
        );
        let rec = sign_at(
            &alice,
            Some(c),
            CommunityBody::WriterRecognition(WriterRecognition {
                subject: jo.public(),
                moderator_basis: ModeratorBasis::Founding,
                member_basis: IssuerBasis::Founding,
            }),
            at(5),
        );
        let acc = sign_at(
            &jo,
            Some(c),
            CommunityBody::WriterAcceptance(WriterAcceptance {
                recognition: rec.id(),
            }),
            at(5),
        );
        let writer = WriterBasis::Recognition {
            recognition: rec.id(),
            acceptance: acc.id(),
        };
        let member = IssuerBasis::Vouchers {
            vouchers: vec![va.id(), vb.id()],
        };
        let by_jo = sponsor(&jo, c, &jimmy, writer.clone(), member.clone(), at(6));
        assert!(matches!(take(&by_jo).unwrap(), Received::Waiting { .. }));
        for r in [&va, &vb, &rec, &acc] {
            take(r).unwrap();
        }
        assert_eq!(
            db.sponsorship_counts(&by_jo.id()).unwrap(),
            Sponsored::NotYetKnown
        );
        walk_all(&db, &c);
        assert_eq!(
            db.sponsorship_counts(&by_jo.id()).unwrap(),
            Sponsored::Counts
        );
        // Dated before she accepted and before her vouchers, it's refused.
        let err = take(&sponsor(
            &jo,
            c,
            &jimmy,
            writer.clone(),
            member.clone(),
            at(2),
        ))
        .unwrap_err();
        assert!(err.to_string().contains("doesn't count"), "{err:#}");
        // Her node, now, names the same, the latest voucher first.
        assert_eq!(
            db.check_sponsor(&c, &jo.public(), &jimmy.public(), now)
                .unwrap(),
            (
                writer,
                IssuerBasis::Vouchers {
                    vouchers: vec![vb.id(), va.id()]
                }
            )
        );

        // Jo resigns and leaves, dating both before her sponsorship.
        let resign = sign_at(
            &jo,
            Some(c),
            CommunityBody::WriterResignation(WriterResignation {
                recognition: rec.id(),
            }),
            at(5) + 3_600_000,
        );
        let leave = sign_at(
            &jo,
            Some(c),
            CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after: None }),
            at(5) + 7_200_000,
        );
        for r in [&resign, &leave] {
            take(r).unwrap();
        }
        assert_eq!(
            db.sponsorship_counts(&by_jo.id()).unwrap(),
            Sponsored::Counts
        );
        let err = db
            .check_sponsor(&c, &jo.public(), &jimmy.public(), now)
            .unwrap_err();
        assert!(err.to_string().contains("aren't one now"), "{err:#}");
    }

    /// Only the sponsor withdraws, dated at or after the sponsorship, and
    /// once; a withdrawal that comes first waits for its sponsorship.
    /// Neither can be deleted; both are served. A withdrawal is kept for
    /// room with the sponsorship it names; an unwithdrawn one is ordinary.
    #[test]
    fn withdrawals_are_the_sponsor_s_and_kept() {
        let (_dir, db) = open();
        let [alice, bob, kim, jimmy] = [1, 2, 3, 4].map(key);
        let (found, c) = gardeners(&alice, &bob, &kim);
        subscribed(&db, &found, &c);
        let now = at(8);
        let take = |obj: &SignedObject| db.receive_community(obj, None, now, |o| o.verify());
        let first = by_founding(&bob, c, &jimmy, at(1));
        take(&first).unwrap();
        for (bad, why) in [
            (withdraw(&jimmy, c, &first, at(2)), "by the post's author"),
            (withdraw(&alice, c, &first, at(2)), "by another sponsor"),
            (withdraw(&bob, c, &first, at(0)), "dated before it"),
        ] {
            let err = take(&bad).unwrap_err();
            assert!(err.to_string().contains("by the sponsor"), "{why}: {err:#}");
        }
        let err = db
            .check_withdraw_sponsorship(&c, &alice.public(), &first.id())
            .unwrap_err();
        assert!(err.to_string().contains("only its sponsor"), "{err:#}");
        db.check_withdraw_sponsorship(&c, &bob.public(), &first.id())
            .unwrap();
        let w = withdraw(&bob, c, &first, at(2));
        assert_eq!(take(&w).unwrap(), Received::Stored { woke: 0 });
        let err = db
            .check_withdraw_sponsorship(&c, &bob.public(), &first.id())
            .unwrap_err();
        assert!(err.to_string().contains("already withdrawn"), "{err:#}");

        let again = by_founding(&bob, c, &kim, at(3));
        let again_w = withdraw(&bob, c, &again, at(4));
        assert!(matches!(take(&again_w).unwrap(), Received::Waiting { .. }));
        assert_eq!(take(&again).unwrap(), Received::Stored { woke: 1 });
        let open_one = by_founding(&alice, c, &jimmy, at(3));
        take(&open_one).unwrap();
        for r in [&first, &w, &again, &again_w, &open_one] {
            assert!(db.community_servable(&c, &r.id()).unwrap().is_some());
        }
        assert_eq!(
            db.community_ids(&c, Scope::Content, 0, 100).unwrap().len(),
            5
        );

        let take_back = |by: &SecretKey, target: &SignedObject| {
            let body = CommunityBody::Delete(CommunityDelete::own(target.id()));
            sign_at(by, Some(c), body, at(7))
        };
        for (by, target) in [(&alice, &open_one), (&bob, &w)] {
            let err = take(&take_back(by, target)).unwrap_err();
            assert!(err.to_string().contains("can't be deleted"), "{err:#}");
        }
        let views = db.community_views().unwrap();
        db.rebuild_community_views().unwrap();
        assert_eq!(db.community_views().unwrap(), views);

        let size = |o: &SignedObject| serde_json::to_string(o).unwrap().len() as u64;
        let bytes = db.community_record_bytes(&c).unwrap();
        assert_eq!(bytes.all - bytes.essential, size(&open_one), "{bytes:?}");
    }

    /// Bob's node signs 10 live and no more; withdrawing them frees no new
    /// place for 14 days, and then it signs again. A dishonest node's 11th,
    /// signed by hand, is still taken in: limits are for signing, never for
    /// intake, whose holdings depend on arrival order.
    #[test]
    fn an_honest_node_signs_within_the_limits_and_intake_never_counts_them() {
        let (_dir, db) = open();
        let [alice, bob, kim, jimmy] = [1, 2, 3, 4].map(key);
        let (found, c) = gardeners(&alice, &bob, &kim);
        subscribed(&db, &found, &c);
        let now = at(10);
        let take = |obj: &SignedObject, t| db.receive_community(obj, None, t, |o| o.verify());
        let mut signed = Vec::new();
        for i in 0..10 {
            let t = at(1) + i * 3_600_000;
            let bases = db
                .check_sponsor(&c, &bob.public(), &jimmy.public(), t)
                .unwrap();
            assert_eq!(bases, (WriterBasis::Founding, IssuerBasis::Founding));
            let s = by_founding(&bob, c, &jimmy, t);
            take(&s, t).unwrap();
            signed.push(s);
        }
        let err = db
            .check_sponsor(&c, &bob.public(), &jimmy.public(), now)
            .unwrap_err();
        assert!(err.to_string().contains("still open"), "{err:#}");
        // `osp-sim`'s dishonest Writer signs past them: every other check
        // still holds (ADR 0048 §5.6, part 12).
        assert_eq!(
            db.check_sponsor_within(&c, &bob.public(), &jimmy.public(), now, false)
                .unwrap(),
            (WriterBasis::Founding, IssuerBasis::Founding)
        );
        assert!(
            db.check_sponsor_within(&c, &bob.public(), &bob.public(), now, false)
                .is_err(),
            "not their own post, limits or not"
        );
        assert_eq!(
            take(&by_founding(&bob, c, &kim, now), now).unwrap(),
            Received::Stored { woke: 0 },
            "a dishonest 11th is taken in"
        );
        for s in &signed {
            take(&withdraw(&bob, c, s, now), now).unwrap();
        }
        let err = db
            .check_sponsor(&c, &bob.public(), &jimmy.public(), now)
            .unwrap_err();
        assert!(err.to_string().contains("last 14 days"), "{err:#}");
        // Founding standing has ended by day 30 for some; Bob's at least
        // runs past day 16.
        db.check_sponsor(&c, &bob.public(), &jimmy.public(), at(16))
            .unwrap();
    }
}
