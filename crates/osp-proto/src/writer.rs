//! Writer (ADR 0048 §5.4): nominations, recognitions, acceptances and
//! resignations, and the rules every node reads them by.
//!
//! Any recognized member, Alice, can **nominate** Kim: a suggestion to the
//! moderators that grants nothing. Bob, a moderator, **recognizes** Kim as a
//! Writer; until Kim **accepts**, within 14 days, it's only an offer. Kim
//! stays a Writer while she's a Reader: if her standing lapses she can't act
//! as one, and when it comes back so does Writer, with no new recognition.
//! She can **resign**, naming the recognition she gives up, and a membership
//! withdrawal ends it for good; either way only a new recognition she
//! accepts makes her a Writer again.
//!
//! As in [`crate::standing`], everything here is a function of the records
//! and a time. Whether Bob was a moderator with standing when he signed is
//! read from what his recognition names: the basis of his office, and the
//! vouchers or founding standing that made him a member then
//! ([`recognition_check`]). Nothing Bob signs later, a withdrawal or
//! resignation dated however he likes, takes back what he granted. Whether
//! his node may sign one now is another question, read from his current
//! standing ([`moderator_counts`]).

use anyhow::{Result, ensure};
use iroh_base::PublicKey;
use serde::{Deserialize, Serialize};

use crate::community::{CommunityBody, CommunityRecord};
use crate::object::ObjectId;
use crate::standing::{self, BasisCheck, DAY_MS, Evidence, IssuerBasis, Office, Standing, Status};

/// An acceptance counts if signed within this long of its recognition.
pub const ACCEPT_WITHIN_MS: i64 = 14 * DAY_MS;
/// A nomination is live this long from its `published`.
pub const NOMINATION_VALID_MS: i64 = 30 * DAY_MS;
/// Most nominations one nominator has live at once in a community.
pub const MAX_LIVE_NOMINATIONS: usize = 10;

/// A recognized member suggests `subject` to the moderators. It grants
/// nothing (ADR 0048, aim 6).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Nomination {
    pub subject: PublicKey,
}

/// Why the recognizing moderator is one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "basis", rename_all = "snake_case")]
pub enum ModeratorBasis {
    /// A founder, who inherits Moderator from the founding record (in stage
    /// 5, a fixture's `founders`).
    Founding,
    /// The certified revision that appointed them (ADR 0050, 7.4). Nodes
    /// take these from 7.4.
    Revision { revision: ObjectId },
}

/// A moderator recognizes `subject` as a Writer. An offer until the subject
/// accepts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WriterRecognition {
    pub subject: PublicKey,
    /// Why the moderator holds the office.
    pub moderator_basis: ModeratorBasis,
    /// Why the moderator was a recognized member when they signed, as a
    /// voucher's issuer basis names it: founding standing, or 2 to 8 of
    /// the vouchers for them, valid then.
    pub member_basis: IssuerBasis,
}

/// The subject accepts a recognition, within 14 days of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WriterAcceptance {
    pub recognition: ObjectId,
}

/// The Writer gives up the recognition it names, and only that one, so it
/// can't be replayed against a later one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WriterResignation {
    pub recognition: ObjectId,
}

/// Field checks that need only the record itself.
pub(crate) fn check_record(record: &CommunityRecord) -> Result<()> {
    let subject = match &record.body {
        CommunityBody::Nomination(n) => Some(n.subject),
        CommunityBody::WriterRecognition(r) => Some(r.subject),
        CommunityBody::WriterAcceptance(_) | CommunityBody::WriterResignation(_) => None,
        _ => return Ok(()),
    };
    crate::governance::parse_time(&record.published, "`published`")?;
    if let CommunityBody::WriterRecognition(r) = &record.body {
        standing::check_basis(&r.member_basis)?;
    }
    if let Some(subject) = subject {
        ensure!(
            subject != record.actor,
            "nobody nominates or recognizes themselves"
        );
    }
    Ok(())
}

/// What the rules read of a recognition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecognitionFacts {
    pub id: ObjectId,
    pub moderator: PublicKey,
    pub subject: PublicKey,
    /// From the signed record, never clamped to when a node got it.
    pub published_ms: i64,
    pub basis: ModeratorBasis,
    pub member_basis: IssuerBasis,
}

impl RecognitionFacts {
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let CommunityBody::WriterRecognition(r) = &record.body else {
            return None;
        };
        Some(Self {
            id,
            moderator: record.actor,
            subject: r.subject,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
            basis: r.moderator_basis.clone(),
            member_basis: r.member_basis.clone(),
        })
    }
}

/// Which answer to a recognition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerKind {
    Acceptance,
    Resignation,
}

/// What the rules read of an acceptance or resignation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnswerFacts {
    pub id: ObjectId,
    pub author: PublicKey,
    pub published_ms: i64,
    pub kind: AnswerKind,
    pub recognition: ObjectId,
}

impl AnswerFacts {
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let (kind, recognition) = match &record.body {
            CommunityBody::WriterAcceptance(a) => (AnswerKind::Acceptance, a.recognition),
            CommunityBody::WriterResignation(r) => (AnswerKind::Resignation, r.recognition),
            _ => return None,
        };
        Some(Self {
            id,
            author: record.actor,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
            kind,
            recognition,
        })
    }
}

/// Whether `answer` may answer `recognition`: by its subject, dated at or
/// after it, and an acceptance within 14 days of it. Reads only the two
/// records, so a node checks it when the answer arrives.
pub fn answers(answer: &AnswerFacts, recognition: &RecognitionFacts) -> bool {
    answer.recognition == recognition.id
        && answer.author == recognition.subject
        && answer.published_ms >= recognition.published_ms
        && (answer.kind == AnswerKind::Resignation
            || answer.published_ms - recognition.published_ms <= ACCEPT_WITHIN_MS)
}

/// Whether a moderator's standing lets their node sign a recognition now:
/// a member, holding an office, with no link of their own waiting. This is
/// current authority, read when signing. Whether a recognition counts once
/// signed is read from what it names ([`recognition_check`]).
pub fn moderator_counts(now: &Standing) -> bool {
    matches!(now.status, Status::Member { .. })
        && matches!(now.office, Some(Office::Moderator | Office::Founder))
}

/// Whether `r` counts, read from what it names alone, the same whenever
/// it's read once those are held and walked. `office_by_record` says
/// whether the founding record makes its moderator a founder who isn't
/// restricted by it, for a founding basis; a revision basis waits for 7.4.
/// Then its member basis must show the moderator a member at its
/// `published` ([`standing::basis_check`]). The moderator's own later
/// withdrawals, resignations and lapses aren't read: a grant made with
/// standing stays made. **Stated limit:** the records can't show when a
/// dishonest former moderator really signed, so one who left can still
/// date a recognition inside the time its basis covers, as a withdrawn
/// issuer can a voucher, until stage 7.3's certified leaves.
pub fn recognition_check(
    r: &RecognitionFacts,
    office_by_record: bool,
    evidence: &impl Evidence,
) -> BasisCheck {
    match r.basis {
        ModeratorBasis::Founding if office_by_record => {}
        ModeratorBasis::Founding => {
            return BasisCheck::Fails(
                "its moderator isn't a founder by the founding record".into(),
            );
        }
        ModeratorBasis::Revision { .. } => {
            return BasisCheck::Fails("moderators by revision come with 7.4".into());
        }
    }
    standing::basis_check(&r.moderator, r.published_ms, &r.member_basis, evidence)
}

/// One recognition the subject accepted: Writer from `from`, the
/// acceptance, until `until`, a resignation, if any. A membership
/// withdrawal dated at or after `recognized` also ends it for good
/// ([`crate::standing::standing`] reads that from the chain).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriterTerm {
    pub recognized: i64,
    pub from: i64,
    pub until: Option<i64>,
}

impl WriterTerm {
    /// A term recognized and accepted at `since`, never resigned: a
    /// fixture's writers.
    pub fn open(since: i64) -> Self {
        Self {
            recognized: since,
            from: since,
            until: None,
        }
    }

    /// Whether it makes its subject a Writer at `t`, as far as resignation
    /// goes; standing and withdrawals are read with it.
    pub fn covers(&self, t: i64) -> bool {
        self.from <= t && self.until.is_none_or(|u| t < u)
    }
}

/// `subject`'s Writer terms from the recognitions and answers held. A
/// recognition gives one only if `counts` says its moderator was one with
/// standing then ([`moderator_counts`]), and its subject accepted it: from
/// the earliest acceptance (lowest ID on a tie), until the earliest
/// resignation naming it. A resignation dated before the acceptance means it
/// never began. The same whatever order the records came in.
pub fn writer_terms(
    subject: &PublicKey,
    recognitions: &[RecognitionFacts],
    held_answers: &[AnswerFacts],
    counts: impl Fn(&RecognitionFacts) -> bool,
) -> Vec<WriterTerm> {
    let mut terms: Vec<WriterTerm> = recognitions
        .iter()
        .filter(|r| r.subject == *subject && counts(r))
        .filter_map(|r| {
            let named = || held_answers.iter().filter(|a| answers(a, r));
            let from = named()
                .filter(|a| a.kind == AnswerKind::Acceptance)
                .min_by_key(|a| (a.published_ms, a.id))?
                .published_ms;
            let until = named()
                .filter(|a| a.kind == AnswerKind::Resignation)
                .map(|a| a.published_ms)
                .min();
            if until.is_some_and(|u| u <= from) {
                return None;
            }
            Some(WriterTerm {
                recognized: r.published_ms,
                from,
                until,
            })
        })
        .collect();
    terms.sort_unstable_by_key(|t| (t.from, t.recognized, t.until));
    terms
}

/// What the rules read of a nomination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NominationFacts {
    pub id: ObjectId,
    pub nominator: PublicKey,
    pub subject: PublicKey,
    pub published_ms: i64,
}

impl NominationFacts {
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let CommunityBody::Nomination(n) = &record.body else {
            return None;
        };
        Some(Self {
            id,
            nominator: record.actor,
            subject: n.subject,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
        })
    }

    /// Live at `t`: `published ≤ t < published + 30 days`.
    pub fn live_at(&self, t: i64) -> bool {
        self.published_ms <= t && t < self.published_ms + NOMINATION_VALID_MS
    }
}

/// Whether `new` keeps its nominator within the limits, with `held`, the
/// nominations of theirs already admitted in the community: at no time one
/// live for the same subject, nor more than [`MAX_LIVE_NOMINATIONS`]. A node
/// that signs only within them has every one admitted, in any arrival order;
/// only a nominator signing past them makes what nodes admit differ.
pub fn nomination_admits(new: &NominationFacts, held: &[NominationFacts]) -> bool {
    let mine = || {
        held.iter()
            .filter(|h| h.nominator == new.nominator && h.id != new.id)
    };
    let overlaps =
        |h: &NominationFacts| (h.published_ms - new.published_ms).abs() < NOMINATION_VALID_MS;
    if mine().any(|h| h.subject == new.subject && overlaps(h)) {
        return false;
    }
    // The number live only rises when one starts, so checking at each start
    // inside `new`'s window covers all of it.
    let starts = std::iter::once(new.published_ms)
        .chain(mine().map(|h| h.published_ms).filter(|p| new.live_at(*p)));
    starts
        .map(|t| 1 + mine().filter(|h| h.live_at(t)).count())
        .all(|n| n <= MAX_LIVE_NOMINATIONS)
}

#[cfg(test)]
mod tests {
    use iroh_base::SecretKey;

    use super::*;
    use crate::community::{CommunityId, KindScope, Scope};
    use crate::standing::Level;
    use crate::{Payload, SignedObject};

    fn key(byte: u8) -> SecretKey {
        SecretKey::from_bytes(&[byte; 32])
    }

    fn id(n: u32) -> ObjectId {
        let mut b = [0u8; 32];
        b[..4].copy_from_slice(&n.to_be_bytes());
        ObjectId::from_bytes(b)
    }

    fn community() -> CommunityId {
        CommunityId::from_bytes([7; 32])
    }

    const T0: i64 = 1_800_000_000_000;

    fn record(by: &SecretKey, body: CommunityBody) -> Payload {
        Payload::Community(CommunityRecord {
            actor: by.public(),
            published: "2026-12-01T12:00:00.000Z".into(),
            community: Some(community()),
            body,
        })
    }

    #[test]
    fn the_four_kinds_round_trip_in_the_membership_scope_with_their_dependencies() {
        let bob = key(1);
        let kim = key(2);
        let alice = key(3);
        let rec = id(9);
        let cases = [
            (
                &alice,
                CommunityBody::Nomination(Nomination {
                    subject: kim.public(),
                }),
                "nomination",
                vec![community().founding()],
            ),
            (
                &bob,
                CommunityBody::WriterRecognition(WriterRecognition {
                    subject: kim.public(),
                    moderator_basis: ModeratorBasis::Founding,
                    member_basis: IssuerBasis::Founding,
                }),
                "writer_recognition",
                vec![community().founding()],
            ),
            (
                &bob,
                CommunityBody::WriterRecognition(WriterRecognition {
                    subject: kim.public(),
                    moderator_basis: ModeratorBasis::Revision { revision: id(4) },
                    member_basis: IssuerBasis::Vouchers {
                        vouchers: vec![id(5), id(6)],
                    },
                }),
                "writer_recognition",
                vec![community().founding(), id(4), id(5), id(6)],
            ),
            (
                &kim,
                CommunityBody::WriterAcceptance(WriterAcceptance { recognition: rec }),
                "writer_acceptance",
                vec![community().founding(), rec],
            ),
            (
                &kim,
                CommunityBody::WriterResignation(WriterResignation { recognition: rec }),
                "writer_resignation",
                vec![community().founding(), rec],
            ),
        ];
        for (by, body, kind, deps) in cases {
            let payload = record(by, body);
            let obj = SignedObject::sign(by, &payload).unwrap();
            let back: SignedObject =
                serde_json::from_str(&serde_json::to_string(&obj).unwrap()).unwrap();
            assert_eq!(back.verify().unwrap(), payload);
            let json: serde_json::Value = serde_json::from_slice(obj.payload_bytes()).unwrap();
            assert_eq!(json["body"]["kind"], kind);
            let Payload::Community(r) = payload else {
                unreachable!()
            };
            assert_eq!(r.body.kind(), kind);
            assert_eq!(r.body.scope(), KindScope::Is(Scope::Membership));
            assert_eq!(r.dependencies(), deps, "{kind}");
            assert!(!r.body.is_founding());
        }
    }

    #[test]
    fn nobody_nominates_or_recognizes_themselves() {
        let kim = key(2);
        for body in [
            CommunityBody::Nomination(Nomination {
                subject: kim.public(),
            }),
            CommunityBody::WriterRecognition(WriterRecognition {
                subject: kim.public(),
                moderator_basis: ModeratorBasis::Founding,
                member_basis: IssuerBasis::Founding,
            }),
        ] {
            let err = SignedObject::sign(&kim, &record(&kim, body)).unwrap_err();
            assert!(err.to_string().contains("themselves"), "{err}");
        }
    }

    fn recognition(n: u32, moderator: u8, subject: u8, at: i64) -> RecognitionFacts {
        RecognitionFacts {
            id: id(n),
            moderator: key(moderator).public(),
            subject: key(subject).public(),
            published_ms: at,
            basis: ModeratorBasis::Founding,
            member_basis: IssuerBasis::Founding,
        }
    }

    fn answer(n: u32, by: u8, kind: AnswerKind, rec: u32, at: i64) -> AnswerFacts {
        AnswerFacts {
            id: id(n),
            author: key(by).public(),
            published_ms: at,
            kind,
            recognition: id(rec),
        }
    }

    #[test]
    fn only_the_subject_answers_and_acceptance_is_within_14_days() {
        let r = recognition(1, 1, 2, T0);
        let accept = |by, at| answer(10, by, AnswerKind::Acceptance, 1, at);
        assert!(answers(&accept(2, T0), &r));
        assert!(answers(&accept(2, T0 + ACCEPT_WITHIN_MS), &r));
        assert!(!answers(&accept(2, T0 + ACCEPT_WITHIN_MS + 1), &r));
        assert!(!answers(&accept(2, T0 - 1), &r), "dated before it");
        assert!(!answers(&accept(3, T0 + DAY_MS), &r), "by someone else");
        assert!(
            !answers(&answer(10, 2, AnswerKind::Acceptance, 5, T0), &r),
            "naming another"
        );
        // A resignation has no deadline.
        assert!(answers(
            &answer(11, 2, AnswerKind::Resignation, 1, T0 + 400 * DAY_MS),
            &r
        ));
    }

    #[test]
    fn a_recognition_grants_nothing_until_accepted_and_ends_at_a_resignation() {
        let kim = key(2).public();
        let r = recognition(1, 1, 2, T0);
        let yes = |_: &RecognitionFacts| true;
        assert!(writer_terms(&kim, std::slice::from_ref(&r), &[], yes).is_empty());

        let acc = answer(10, 2, AnswerKind::Acceptance, 1, T0 + DAY_MS);
        let terms = writer_terms(
            &kim,
            std::slice::from_ref(&r),
            std::slice::from_ref(&acc),
            yes,
        );
        assert_eq!(
            terms,
            vec![WriterTerm {
                recognized: T0,
                from: T0 + DAY_MS,
                until: None
            }]
        );
        assert!(!terms[0].covers(T0));
        assert!(terms[0].covers(T0 + DAY_MS));

        // Late acceptance: an offer that lapsed.
        let late = answer(10, 2, AnswerKind::Acceptance, 1, T0 + 15 * DAY_MS);
        assert!(writer_terms(&kim, std::slice::from_ref(&r), &[late], yes).is_empty());

        // Resigned on day 5.
        let res = answer(11, 2, AnswerKind::Resignation, 1, T0 + 5 * DAY_MS);
        let terms = writer_terms(
            &kim,
            std::slice::from_ref(&r),
            &[res.clone(), acc.clone()],
            yes,
        );
        assert_eq!(terms[0].until, Some(T0 + 5 * DAY_MS));
        assert!(terms[0].covers(T0 + 4 * DAY_MS));
        assert!(!terms[0].covers(T0 + 5 * DAY_MS));

        // A resignation naming an older recognition does nothing to a new one.
        let r2 = recognition(2, 1, 2, T0 + 10 * DAY_MS);
        let acc2 = answer(12, 2, AnswerKind::Acceptance, 2, T0 + 10 * DAY_MS);
        let terms = writer_terms(&kim, &[r.clone(), r2], &[acc, res, acc2], yes);
        assert_eq!(terms.len(), 2);
        assert!(terms[1].covers(T0 + 20 * DAY_MS));

        // A resignation dated before the acceptance: it never began.
        let early = answer(13, 2, AnswerKind::Resignation, 1, T0);
        let acc = answer(10, 2, AnswerKind::Acceptance, 1, T0 + DAY_MS);
        assert!(writer_terms(&kim, std::slice::from_ref(&r), &[acc, early], yes).is_empty());
    }

    #[test]
    fn a_recognition_counts_only_if_its_moderator_did_then() {
        let kim = key(2).public();
        let r = recognition(1, 1, 2, T0);
        let acc = answer(10, 2, AnswerKind::Acceptance, 1, T0);
        assert!(writer_terms(&kim, &[r], &[acc], |_| false).is_empty());

        let member = Status::Member { valid_until: T0 };
        let st = |status, office| Standing {
            level: Level::Visitor,
            status,
            office,
        };
        assert!(moderator_counts(&st(member, Some(Office::Founder))));
        assert!(moderator_counts(&st(member, Some(Office::Moderator))));
        assert!(!moderator_counts(&st(member, None)), "a Reader");
        assert!(
            !moderator_counts(&st(Status::Lapsed { at: T0 }, Some(Office::Founder))),
            "a lapsed founder keeps the office and can't act on it"
        );
        assert!(!moderator_counts(&st(
            Status::Pending,
            Some(Office::Founder)
        )));
    }

    #[test]
    fn writer_terms_are_the_same_in_any_order() {
        let kim = key(2).public();
        let recs = [recognition(1, 1, 2, T0), recognition(2, 3, 2, T0 + DAY_MS)];
        let ans = [
            answer(10, 2, AnswerKind::Acceptance, 1, T0 + 2 * DAY_MS),
            answer(11, 2, AnswerKind::Acceptance, 1, T0 + DAY_MS),
            answer(12, 2, AnswerKind::Resignation, 1, T0 + 9 * DAY_MS),
            answer(13, 2, AnswerKind::Resignation, 1, T0 + 8 * DAY_MS),
            answer(14, 2, AnswerKind::Acceptance, 2, T0 + 3 * DAY_MS),
        ];
        let want = writer_terms(&kim, &recs, &ans, |_| true);
        assert_eq!(want.len(), 2);
        assert_eq!(want[0].from, T0 + DAY_MS);
        assert_eq!(want[0].until, Some(T0 + 8 * DAY_MS));
        let mut a = ans.to_vec();
        let mut r = recs.to_vec();
        for i in 0..20 {
            a.rotate_left(1);
            if i % 3 == 0 {
                r.reverse();
            }
            assert_eq!(writer_terms(&kim, &r, &a, |_| true), want);
        }
    }

    fn nomination(n: u32, by: u8, subject: u8, at: i64) -> NominationFacts {
        NominationFacts {
            id: id(n),
            nominator: key(by).public(),
            subject: key(subject).public(),
            published_ms: at,
        }
    }

    #[test]
    fn one_live_nomination_per_subject_and_ten_at_once() {
        let first = nomination(1, 1, 2, T0);
        // The same subject again inside 30 days, on either side.
        assert!(!nomination_admits(
            &nomination(2, 1, 2, T0 + 29 * DAY_MS),
            std::slice::from_ref(&first)
        ));
        assert!(!nomination_admits(
            &nomination(2, 1, 2, T0 - 29 * DAY_MS),
            std::slice::from_ref(&first)
        ));
        assert!(nomination_admits(
            &nomination(2, 1, 2, T0 + 30 * DAY_MS),
            std::slice::from_ref(&first)
        ));
        // Someone else's nomination of the same subject is theirs.
        assert!(nomination_admits(
            &nomination(2, 3, 2, T0),
            std::slice::from_ref(&first)
        ));

        // Ten subjects over ten days; an eleventh while all are live isn't.
        let ten: Vec<_> = (0..10)
            .map(|i| nomination(10 + i, 1, 20 + i as u8, T0 + i as i64 * DAY_MS))
            .collect();
        assert!(!nomination_admits(
            &nomination(50, 1, 99, T0 + 10 * DAY_MS),
            &ten
        ));
        // Once the first has run out, there's room.
        assert!(nomination_admits(
            &nomination(50, 1, 99, T0 + 30 * DAY_MS),
            &ten
        ));
        // Dated before them all, it would make eleven live on day 9.
        assert!(!nomination_admits(
            &nomination(50, 1, 99, T0 - DAY_MS),
            &ten
        ));
        // Dated well before, its window ends before the tenth starts.
        assert!(nomination_admits(
            &nomination(50, 1, 99, T0 - 22 * DAY_MS),
            &ten
        ));
    }

    #[test]
    fn a_nominator_within_the_limits_has_every_one_admitted_in_any_order() {
        // An honest node's nominations over 90 days: never 2 live for one
        // subject, never 11 live.
        let honest: Vec<_> = (0..30u32)
            .map(|i| nomination(i, 1, (i % 12) as u8 + 20, T0 + i as i64 * 3 * DAY_MS))
            .collect();
        for start in 0..honest.len() {
            let mut order = honest.clone();
            order.rotate_left(start);
            if start % 2 == 1 {
                order.reverse();
            }
            let mut held = Vec::new();
            for n in order {
                assert!(nomination_admits(&n, &held), "{n:?}");
                held.push(n);
            }
        }
    }
}
