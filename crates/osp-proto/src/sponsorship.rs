//! Sponsorship (ADR 0048 §5.5): the record and the rules every node reads
//! it by.
//!
//! Kim isn't a Writer, so she can't start a thread. Alice, a Writer, reads
//! Kim's post and **sponsors** it: a record naming that exact post and its
//! author, in this community. It lets Kim place that one post here as a
//! thread, within 14 days, and nothing else: not another post, not an edit
//! (which is another post), not another community, and no standing. If
//! Alice changes her mind she signs a **withdrawal**; she can't delete the
//! sponsorship.
//!
//! A post is placed with a sponsorship by its author ([`crate::placement`],
//! ADR 0049, 6.1), and how a placement and a withdrawal are ordered is
//! decided there: by whether two members' nodes saw the placement first.
//! A withdrawal never undoes a thread already legitimately placed; it only
//! stops later placements.
//!
//! As in [`crate::standing`], everything here is a function of the records
//! and a time. **A sponsorship counts** by the evidence it names, alone
//! ([`sponsorship_check`]): why Alice was a Writer or held an office
//! ([`WriterBasis`]), and why she was a recognized member then (her
//! founding standing or vouchers, as a voucher's issuer basis names them).
//! Nothing Alice signs later, a membership withdrawal or a resignation
//! dated however she likes, takes back a sponsorship she gave. **Her node
//! may sign one now** only with current authority ([`may_sponsor`]) and
//! within the issuing limits ([`issue_limit`]). Those are two questions,
//! read two ways.
//!
//! **Stated limit:** a basis shows Alice could sponsor at the date the
//! sponsorship gives, not when she really signed. A dishonest former
//! Writer can date one inside the time her basis covers. A placement
//! under it gets no honest receipt: a witness signs only if, by its own
//! records, she could still sponsor now ([`crate::placement`]).

use anyhow::{Result, ensure};
use iroh_base::PublicKey;
use serde::{Deserialize, Serialize};

use crate::community::{CommunityBody, CommunityId, CommunityRecord};
use crate::object::ObjectId;
use crate::standing::{self, BasisCheck, DAY_MS, Evidence, IssuerBasis, Level, Standing, Status};
use crate::writer::{self, AnswerFacts, AnswerKind, RecognitionFacts};

/// A placement must be published within this long of its sponsorship
/// (ADR 0048, choice 8).
pub const PLACE_WITHIN_MS: i64 = 14 * DAY_MS;
/// Most live sponsorships (placeable, not withdrawn) an honest node signs
/// for its owner in one community.
pub const MAX_LIVE_SPONSORSHIPS: usize = 10;
/// Most new sponsorships an honest node signs for its owner in one
/// community in any [`ISSUE_WINDOW_MS`]. Withdrawing and replacing would
/// otherwise get round the live limit. Withdrawals aren't limited.
pub const MAX_NEW_SPONSORSHIPS: usize = 10;
pub const ISSUE_WINDOW_MS: i64 = 14 * DAY_MS;

/// A Writer, Moderator or Founder read `post`, by `author`, and lets its
/// author place it in this community as a thread.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sponsorship {
    /// The exact signed post's object ID.
    pub post: ObjectId,
    /// Its author.
    pub author: PublicKey,
    /// Why the sponsor is a Writer, Moderator or Founder.
    pub writer_basis: WriterBasis,
    /// Why the sponsor was a recognized member when they signed: founding
    /// standing, or 2 to 8 vouchers for them valid then.
    pub member_basis: IssuerBasis,
}

/// Why a sponsor may sponsor, as the sponsorship names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "basis", rename_all = "snake_case")]
pub enum WriterBasis {
    /// The founding record makes them a founder or a Writer (in stage 5, a
    /// fixture's `founders` or `writers`).
    Founding,
    /// A Writer recognition of them, and their acceptance of it.
    Recognition {
        recognition: ObjectId,
        acceptance: ObjectId,
    },
    /// The certified revision that appointed them moderator (ADR 0050,
    /// 7.4). Nodes take these from 7.4.
    Revision { revision: ObjectId },
}

impl WriterBasis {
    /// The records it names.
    pub fn named(&self) -> Vec<ObjectId> {
        match self {
            WriterBasis::Founding => Vec::new(),
            WriterBasis::Recognition {
                recognition,
                acceptance,
            } => vec![*recognition, *acceptance],
            WriterBasis::Revision { revision } => vec![*revision],
        }
    }
}

/// The sponsor stops later placements under the sponsorship it names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SponsorshipWithdrawal {
    pub sponsorship: ObjectId,
}

/// Field checks that need only the record itself.
pub(crate) fn check_record(record: &CommunityRecord) -> Result<()> {
    match &record.body {
        CommunityBody::Sponsorship(s) => {
            crate::governance::parse_time(&record.published, "`published`")?;
            // A Writer starts their own threads; sponsoring is for others.
            ensure!(s.author != record.actor, "nobody sponsors their own post");
            standing::check_basis(&s.member_basis)?;
        }
        CommunityBody::SponsorshipWithdrawal(_) => {
            crate::governance::parse_time(&record.published, "`published`")?;
        }
        _ => {}
    }
    Ok(())
}

/// What the rules read of a sponsorship.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SponsorshipFacts {
    pub id: ObjectId,
    pub community: CommunityId,
    pub sponsor: PublicKey,
    pub post: ObjectId,
    pub author: PublicKey,
    /// From the signed record, never clamped to when a node got it.
    pub published_ms: i64,
    pub writer_basis: WriterBasis,
    pub member_basis: IssuerBasis,
}

impl SponsorshipFacts {
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let CommunityBody::Sponsorship(s) = &record.body else {
            return None;
        };
        Some(Self {
            id,
            community: record.community?,
            sponsor: record.actor,
            post: s.post,
            author: s.author,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
            writer_basis: s.writer_basis.clone(),
            member_basis: s.member_basis.clone(),
        })
    }

    /// Whether it lets `author` place `post` in `community` at `placed_ms`:
    /// the same post, author and community, and no earlier than the
    /// sponsorship nor more than 14 days after it. Stage 6 adds the order
    /// against a withdrawal.
    pub fn covers(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        author: &PublicKey,
        placed_ms: i64,
    ) -> bool {
        self.community == *community
            && self.post == *post
            && self.author == *author
            && self.published_ms <= placed_ms
            && placed_ms - self.published_ms <= PLACE_WITHIN_MS
    }
}

/// What the rules read of a sponsorship withdrawal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SponsorshipWithdrawalFacts {
    pub id: ObjectId,
    pub author: PublicKey,
    pub sponsorship: ObjectId,
    pub published_ms: i64,
}

impl SponsorshipWithdrawalFacts {
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let CommunityBody::SponsorshipWithdrawal(w) = &record.body else {
            return None;
        };
        Some(Self {
            id,
            author: record.actor,
            sponsorship: w.sponsorship,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
        })
    }
}

/// Whether `withdrawal` may withdraw `sponsorship`: by its sponsor, naming
/// it, dated at or after it. Reads only the two records, so a node checks
/// it when the withdrawal arrives (both are in the same community, which
/// the node checks as it reads the named record).
pub fn withdraws(withdrawal: &SponsorshipWithdrawalFacts, sponsorship: &SponsorshipFacts) -> bool {
    withdrawal.sponsorship == sponsorship.id
        && withdrawal.author == sponsorship.sponsor
        && withdrawal.published_ms >= sponsorship.published_ms
}

/// Whether the owner's standing lets their node sign a sponsorship now: a
/// member, and a Writer, Moderator or Founder. Current authority, read when
/// signing; whether a sponsorship counts once signed is read from what it
/// names ([`sponsorship_check`]).
pub fn may_sponsor(now: &Standing) -> bool {
    matches!(now.status, Status::Member { .. }) && now.level >= Level::Writer
}

/// What [`writer_basis_check`] reads of the records a recognition basis
/// names, as held.
pub struct NamedRecognition<'a> {
    pub recognition: Option<&'a RecognitionFacts>,
    pub acceptance: Option<&'a AnswerFacts>,
}

/// Whether `s`'s Writer basis shows its sponsor a Writer, Moderator or
/// Founder at its `published`. `by_record`: the founding record makes the
/// sponsor a founder or Writer it doesn't restrict. For a recognition: it's
/// of the sponsor, the acceptance is theirs, answers it (within 14 days)
/// and is dated no later than the sponsorship, and the recognition itself
/// counts by what it names (`recognition_counts`,
/// [`writer::recognition_check`]). A resignation or membership withdrawal
/// the sponsor signs later isn't read: it takes back nothing given.
pub fn writer_basis_check(
    s: &SponsorshipFacts,
    by_record: bool,
    named: NamedRecognition,
    recognition_counts: impl FnOnce(&RecognitionFacts) -> BasisCheck,
) -> BasisCheck {
    let (rec_id, acc_id) = match &s.writer_basis {
        WriterBasis::Founding if by_record => return BasisCheck::Holds,
        WriterBasis::Founding => {
            return BasisCheck::Fails(
                "the founding record doesn't make its sponsor a founder or Writer".into(),
            );
        }
        WriterBasis::Revision { .. } => {
            return BasisCheck::Fails("moderators by revision come with 7.4".into());
        }
        WriterBasis::Recognition {
            recognition,
            acceptance,
        } => (*recognition, *acceptance),
    };
    let (Some(rec), Some(acc)) = (named.recognition, named.acceptance) else {
        let mut undecided = Vec::new();
        if named.recognition.is_none() {
            undecided.push(rec_id);
        }
        if named.acceptance.is_none() {
            undecided.push(acc_id);
        }
        undecided.sort_unstable();
        return BasisCheck::Unknown { undecided };
    };
    let fits = rec.id == rec_id
        && acc.id == acc_id
        && rec.subject == s.sponsor
        && acc.kind == AnswerKind::Acceptance
        && writer::answers(acc, rec)
        && acc.published_ms <= s.published_ms;
    if !fits {
        return BasisCheck::Fails(
            "its Writer basis isn't a recognition of its sponsor that they accepted before it"
                .into(),
        );
    }
    recognition_counts(rec)
}

/// Both of two checks: failing if either fails, holding if both hold,
/// otherwise unknown until what's undecided in either is.
pub fn both(a: BasisCheck, b: BasisCheck) -> BasisCheck {
    match (a, b) {
        (BasisCheck::Fails(why), _) | (_, BasisCheck::Fails(why)) => BasisCheck::Fails(why),
        (BasisCheck::Holds, BasisCheck::Holds) => BasisCheck::Holds,
        (a, b) => {
            let mut undecided: Vec<ObjectId> = [a, b]
                .into_iter()
                .flat_map(|c| match c {
                    BasisCheck::Unknown { undecided } => undecided,
                    _ => Vec::new(),
                })
                .collect();
            undecided.sort_unstable();
            undecided.dedup();
            BasisCheck::Unknown { undecided }
        }
    }
}

/// Whether `s` counts, by what it names alone: its Writer basis (`writer`,
/// from [`writer_basis_check`]) and its member basis at its `published`
/// ([`standing::basis_check`]). The same whenever it's read, once what it
/// names is held and walked; a node missing some of it reads it as unknown,
/// never as failed.
pub fn sponsorship_check(
    s: &SponsorshipFacts,
    writer: BasisCheck,
    evidence: &impl Evidence,
) -> BasisCheck {
    both(
        writer,
        standing::basis_check(&s.sponsor, s.published_ms, &s.member_basis, evidence),
    )
}

/// One sponsorship the owner signed, as the issuing limits read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Issued {
    pub published_ms: i64,
    pub withdrawn: bool,
}

/// Why an honest node won't sign another sponsorship for its owner at
/// `now`, given those it signed in the community, if it won't: 10 live
/// (placeable and not withdrawn), or 10 signed in the last 14 days. Only
/// for signing: nodes taking a sponsorship in never count, since what they
/// hold depends on what arrived when.
pub fn issue_limit(now: i64, issued: &[Issued]) -> Option<String> {
    let live = issued
        .iter()
        .filter(|i| !i.withdrawn && now - i.published_ms <= PLACE_WITHIN_MS)
        .count();
    if live >= MAX_LIVE_SPONSORSHIPS {
        return Some(format!(
            "you have {MAX_LIVE_SPONSORSHIPS} sponsorships still open there: withdraw one, \
             or wait until one is 14 days old"
        ));
    }
    let recent = issued
        .iter()
        .filter(|i| now - i.published_ms < ISSUE_WINDOW_MS)
        .count();
    if recent >= MAX_NEW_SPONSORSHIPS {
        return Some(format!(
            "you've sponsored {MAX_NEW_SPONSORSHIPS} posts there in the last 14 days"
        ));
    }
    None
}

/// When [`issue_limit`] lets the owner sign one again by itself, if it
/// doesn't at `now`. Withdrawing one may let them earlier.
pub fn issue_again_at(now: i64, issued: &[Issued]) -> Option<i64> {
    issue_limit(now, issued)?;
    let mut ends: Vec<i64> = issued
        .iter()
        .map(|i| i.published_ms + PLACE_WITHIN_MS + 1)
        .filter(|t| *t > now)
        .collect();
    ends.sort_unstable();
    ends.into_iter().find(|t| issue_limit(*t, issued).is_none())
}

#[cfg(test)]
mod tests {
    use iroh_base::SecretKey;

    use super::*;
    use crate::community::{KindScope, Scope};
    use crate::standing::Office;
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
            published: crate::rfc3339_from_ms(T0 as u64),
            community: Some(community()),
            body,
        })
    }

    #[test]
    fn both_kinds_round_trip_in_the_content_scope_with_their_dependencies() {
        let alice = key(1);
        let kim = key(2);
        let cases = [
            (
                CommunityBody::Sponsorship(Sponsorship {
                    post: id(5),
                    author: kim.public(),
                    writer_basis: WriterBasis::Founding,
                    member_basis: IssuerBasis::Founding,
                }),
                "sponsorship",
                vec![community().founding()],
            ),
            (
                CommunityBody::Sponsorship(Sponsorship {
                    post: id(5),
                    author: kim.public(),
                    writer_basis: WriterBasis::Recognition {
                        recognition: id(20),
                        acceptance: id(21),
                    },
                    member_basis: IssuerBasis::Vouchers {
                        vouchers: vec![id(30), id(31)],
                    },
                }),
                "sponsorship",
                vec![community().founding(), id(30), id(31), id(20), id(21)],
            ),
            (
                CommunityBody::SponsorshipWithdrawal(SponsorshipWithdrawal { sponsorship: id(9) }),
                "sponsorship_withdrawal",
                vec![community().founding(), id(9)],
            ),
        ];
        for (body, kind, deps) in cases {
            let payload = record(&alice, body);
            let obj = SignedObject::sign(&alice, &payload).unwrap();
            let back: SignedObject =
                serde_json::from_str(&serde_json::to_string(&obj).unwrap()).unwrap();
            assert_eq!(back.verify().unwrap(), payload);
            let json: serde_json::Value = serde_json::from_slice(obj.payload_bytes()).unwrap();
            assert_eq!(json["body"]["kind"], kind);
            let Payload::Community(r) = payload else {
                unreachable!()
            };
            assert_eq!(r.body.kind(), kind);
            assert_eq!(r.body.scope(), KindScope::Is(Scope::Content));
            assert_eq!(r.dependencies(), deps, "{kind}");
            assert!(!r.body.is_founding());
        }
    }

    #[test]
    fn nobody_sponsors_their_own_post() {
        let kim = key(2);
        let body = CommunityBody::Sponsorship(Sponsorship {
            post: id(5),
            author: kim.public(),
            writer_basis: WriterBasis::Founding,
            member_basis: IssuerBasis::Founding,
        });
        let err = SignedObject::sign(&kim, &record(&kim, body)).unwrap_err();
        assert!(err.to_string().contains("their own post"), "{err}");
    }

    fn sponsorship(n: u32, sponsor: u8, post: u32, author: u8, at: i64) -> SponsorshipFacts {
        SponsorshipFacts {
            id: id(n),
            community: community(),
            sponsor: key(sponsor).public(),
            post: id(post),
            author: key(author).public(),
            published_ms: at,
            writer_basis: WriterBasis::Recognition {
                recognition: id(20),
                acceptance: id(21),
            },
            member_basis: IssuerBasis::Founding,
        }
    }

    /// Bound to its post, author and community, and a placement within 14
    /// days of it.
    #[test]
    fn a_sponsorship_covers_only_its_post_author_and_community_for_14_days() {
        let s = sponsorship(1, 1, 5, 2, T0);
        let (c, post, kim) = (community(), id(5), key(2).public());
        assert!(s.covers(&c, &post, &kim, T0));
        assert!(s.covers(&c, &post, &kim, T0 + PLACE_WITHIN_MS));
        assert!(!s.covers(&c, &post, &kim, T0 + PLACE_WITHIN_MS + 1));
        assert!(!s.covers(&c, &post, &kim, T0 - 1), "placed before it");
        assert!(!s.covers(&c, &id(6), &kim, T0), "another post, or an edit");
        assert!(!s.covers(&c, &post, &key(3).public(), T0), "another author");
        assert!(
            !s.covers(&CommunityId::from_bytes([8; 32]), &post, &kim, T0),
            "another community"
        );
    }

    #[test]
    fn only_the_sponsor_withdraws_and_not_before_it() {
        let s = sponsorship(1, 1, 5, 2, T0);
        let w = |by: u8, names: u32, at: i64| SponsorshipWithdrawalFacts {
            id: id(10),
            author: key(by).public(),
            sponsorship: id(names),
            published_ms: at,
        };
        assert!(withdraws(&w(1, 1, T0), &s));
        assert!(withdraws(&w(1, 1, T0 + 400 * DAY_MS), &s), "no deadline");
        assert!(!withdraws(&w(2, 1, T0 + DAY_MS), &s), "by the author");
        assert!(!withdraws(&w(3, 1, T0 + DAY_MS), &s), "by someone else");
        assert!(!withdraws(&w(1, 1, T0 - 1), &s), "dated before it");
        assert!(!withdraws(&w(1, 4, T0 + DAY_MS), &s), "naming another");
    }

    #[test]
    fn a_writer_moderator_or_founder_with_standing_may_sponsor_now_and_a_reader_may_not() {
        let member = Status::Member { valid_until: T0 };
        let st = |level, status, office| Standing {
            level,
            status,
            office,
        };
        assert!(may_sponsor(&st(Level::Writer, member, None)));
        assert!(may_sponsor(&st(
            Level::Moderator,
            member,
            Some(Office::Moderator)
        )));
        assert!(may_sponsor(&st(
            Level::Founder,
            member,
            Some(Office::Founder)
        )));
        assert!(!may_sponsor(&st(Level::Reader, member, None)), "a Reader");
        assert!(
            !may_sponsor(&st(
                Level::Visitor,
                Status::Lapsed { at: T0 },
                Some(Office::Founder)
            )),
            "a lapsed founder keeps the office and can't act on it"
        );
        assert!(!may_sponsor(&st(Level::Visitor, Status::Pending, None)));
        assert!(!may_sponsor(&st(
            Level::Visitor,
            Status::Withdrawn { since: T0 },
            None
        )));
    }

    fn recognition(n: u32, subject: u8, at: i64) -> RecognitionFacts {
        RecognitionFacts {
            id: id(n),
            moderator: key(9).public(),
            subject: key(subject).public(),
            published_ms: at,
            basis: writer::ModeratorBasis::Founding,
            member_basis: IssuerBasis::Founding,
        }
    }

    fn acceptance(n: u32, by: u8, rec: u32, at: i64) -> AnswerFacts {
        AnswerFacts {
            id: id(n),
            author: key(by).public(),
            published_ms: at,
            kind: AnswerKind::Acceptance,
            recognition: id(rec),
        }
    }

    /// Alice (1) sponsors on day 3, naming the recognition (20) she
    /// accepted (21). It holds as far as its recognition does; it fails if
    /// the recognition is of someone else or the acceptance isn't hers or
    /// came after; it's unknown while either is missing.
    #[test]
    fn a_writer_basis_reads_the_recognition_and_acceptance_it_names() {
        let s = sponsorship(1, 1, 5, 2, T0 + 3 * DAY_MS);
        let rec = recognition(20, 1, T0);
        let acc = acceptance(21, 1, 20, T0 + DAY_MS);
        fn named<'a>(
            recognition: Option<&'a RecognitionFacts>,
            acceptance: Option<&'a AnswerFacts>,
        ) -> NamedRecognition<'a> {
            NamedRecognition {
                recognition,
                acceptance,
            }
        }
        let holds = |_: &RecognitionFacts| BasisCheck::Holds;
        assert_eq!(
            writer_basis_check(&s, false, named(Some(&rec), Some(&acc)), holds),
            BasisCheck::Holds
        );
        let waiting = BasisCheck::Unknown {
            undecided: vec![id(40)],
        };
        assert_eq!(
            writer_basis_check(&s, false, named(Some(&rec), Some(&acc)), |_| waiting
                .clone()),
            waiting,
            "as far as the recognition does"
        );
        let fails = |r: &RecognitionFacts, a: &AnswerFacts| {
            matches!(
                writer_basis_check(&s, false, named(Some(r), Some(a)), holds),
                BasisCheck::Fails(_)
            )
        };
        assert!(fails(&recognition(20, 3, T0), &acc), "of someone else");
        assert!(fails(&rec, &acceptance(21, 3, 20, T0 + DAY_MS)), "not hers");
        assert!(
            fails(&rec, &acceptance(21, 1, 20, T0 + 4 * DAY_MS)),
            "accepted after"
        );
        assert!(
            fails(&rec, &acceptance(21, 1, 20, T0 + 15 * DAY_MS)),
            "accepted too late"
        );
        assert_eq!(
            writer_basis_check(&s, false, named(Some(&rec), None), holds),
            BasisCheck::Unknown {
                undecided: vec![id(21)]
            }
        );
        // By the founding record, or not.
        let by_founding = SponsorshipFacts {
            writer_basis: WriterBasis::Founding,
            ..s.clone()
        };
        let none = || named(None, None);
        assert_eq!(
            writer_basis_check(&by_founding, true, none(), holds),
            BasisCheck::Holds
        );
        assert!(matches!(
            writer_basis_check(&by_founding, false, none(), holds),
            BasisCheck::Fails(_)
        ));
    }

    #[test]
    fn both_fails_if_either_fails_and_holds_only_if_both_do() {
        let u = |n| BasisCheck::Unknown {
            undecided: vec![id(n)],
        };
        let f = || BasisCheck::Fails("no".into());
        assert_eq!(
            both(BasisCheck::Holds, BasisCheck::Holds),
            BasisCheck::Holds
        );
        assert_eq!(both(u(1), f()), f());
        assert_eq!(both(BasisCheck::Holds, f()), f());
        assert_eq!(both(BasisCheck::Holds, u(1)), u(1));
        assert_eq!(
            both(u(2), u(1)),
            BasisCheck::Unknown {
                undecided: vec![id(1), id(2)]
            }
        );
    }

    /// An honest node signs at most 10 live and 10 new in 14 days; a
    /// withdrawal frees a live place but not a new one.
    #[test]
    fn an_honest_node_signs_within_both_limits() {
        let now = T0 + 20 * DAY_MS;
        let at = |day: i64, withdrawn| Issued {
            published_ms: T0 + day * DAY_MS,
            withdrawn,
        };
        let mut issued: Vec<Issued> = (0..9).map(|d| at(10 + d, false)).collect();
        assert_eq!(issue_limit(now, &issued), None);
        issued.push(at(19, false));
        assert!(issue_limit(now, &issued).unwrap().contains("still open"));
        // Withdrawing and replacing: no longer live, still new.
        for i in issued.iter_mut() {
            i.withdrawn = true;
        }
        assert!(issue_limit(now, &issued).unwrap().contains("last 14 days"));
        // Older than 14 days: neither.
        let old: Vec<Issued> = (0..20).map(|d| at(d / 4 - 1, false)).collect();
        assert_eq!(issue_limit(now, &old), None);
        // Withdrawals aren't limited, and an old live one still counts live.
        assert_eq!(issue_limit(now, &[at(6, false)]), None);
    }
}
