//! Community standing (ADR 0048 §5.2): membership vouchers and the rules
//! every node reads them by.
//!
//! Alice's node signs a voucher for Kim once Kim's node has served it
//! something it needed on three days in 30. With two vouchers from distinct
//! issuers, Kim is a recognized member, a Reader. Each voucher names why its
//! issuer was a member when they signed it, its **issuer basis**: founding
//! standing, or the issuer's own vouchers. A node checks that by walking
//! back, strictly back in time, to founding. A circle of newcomers vouching
//! for each other never gets there.
//!
//! Everything here is a function of the records and a time, never of when
//! a node heard of them or what its clock says, so two nodes holding the
//! same vouchers reach the same verdicts (ADR 0048, aim 5). Signatures and
//! key validity are checked where every record's are, when it's received.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::{Result, ensure};
use iroh_base::PublicKey;
use serde::{Deserialize, Serialize};

use crate::community::{CommunityBody, CommunityId, CommunityRecord};
use crate::object::ObjectId;

pub const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// How long a voucher is valid, from its `published`. It has expired at
/// exactly this.
pub const VOUCHER_VALID_MS: i64 = 30 * DAY_MS;
/// An issuer's node renews its voucher once it's this old, while the work
/// goes on.
pub const RENEW_AFTER_MS: i64 = 20 * DAY_MS;
/// The fixed periods, from the Unix epoch, in which an issuer's vouchers
/// for one subject are admitted one at a time (ADR 0048, "One voucher a
/// period"). Honest renewals are 20 days apart, so never share one.
pub const PERIOD_MS: i64 = 10 * DAY_MS;
/// Founding standing lasts this long from activation, plus the stagger.
pub const FOUNDING_MS: i64 = 30 * DAY_MS;
/// Founding standing's end is spread over this many days, 0 to 14, so a
/// founding roster doesn't lose standing all on one day (choice 3).
pub const FOUNDING_STAGGER_DAYS: u64 = 15;
/// Distinct issuers whose valid vouchers make a recognized member.
pub const MIN_ISSUERS: usize = 2;
/// Qualifying days with the issuer, in the last [`WORK_WINDOW_DAYS`], before
/// its node vouches.
pub const MIN_WORK_DAYS: usize = 3;
pub const WORK_WINDOW_DAYS: i64 = 30;
/// Most vouchers one issuer basis names.
pub const MAX_BASIS: usize = 8;
/// Records one step of a walk looks at before it pauses (choice 6). The
/// walk resumes where it stopped; there's no depth it can't reach.
pub const WALK_BATCH: usize = 256;
/// The only policy version so far.
pub const POLICY: u32 = 0;

/// A membership voucher: its signer's node was served useful work by the
/// subject's node. That's all it says (choice 4): no days, files, sizes,
/// endpoints or addresses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MembershipVoucher {
    pub subject: PublicKey,
    /// The issuer's previous voucher for the subject, when this renews it.
    /// Informational: validity never reads it, and it's not a dependency,
    /// so a renewal doesn't keep every voucher before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renews: Option<ObjectId>,
    pub issuer_basis: IssuerBasis,
    pub policy: u32,
}

/// Why the issuer was a recognized member when they signed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "basis", rename_all = "snake_case")]
pub enum IssuerBasis {
    /// Founding standing at the voucher's `published`.
    Founding,
    /// These vouchers for the issuer, each valid at the voucher's
    /// `published` and strictly earlier, from at least [`MIN_ISSUERS`]
    /// distinct issuers once checked.
    Vouchers { vouchers: Vec<ObjectId> },
}

impl IssuerBasis {
    /// The vouchers it names, if any.
    pub fn vouchers(&self) -> &[ObjectId] {
        match self {
            IssuerBasis::Founding => &[],
            IssuerBasis::Vouchers { vouchers } => vouchers,
        }
    }
}

/// Field checks that need only the record itself.
pub(crate) fn check_record(record: &CommunityRecord) -> Result<()> {
    if let CommunityBody::MembershipVoucher(v) = &record.body {
        ensure!(v.policy == POLICY, "unknown voucher policy {}", v.policy);
        ensure!(v.subject != record.actor, "nobody vouches for themselves");
        crate::governance::parse_time(&record.published, "`published`")?;
        if let IssuerBasis::Vouchers { vouchers } = &v.issuer_basis {
            ensure!(
                (MIN_ISSUERS..=MAX_BASIS).contains(&vouchers.len()),
                "an issuer basis names {MIN_ISSUERS} to {MAX_BASIS} vouchers"
            );
            let distinct: BTreeSet<_> = vouchers.iter().collect();
            ensure!(
                distinct.len() == vouchers.len(),
                "an issuer basis names a voucher twice"
            );
            ensure!(
                v.renews.is_none_or(|r| !distinct.contains(&r)),
                "a voucher can't renew one it rests on"
            );
        }
    }
    Ok(())
}

/// Whether a voucher published at `published_ms` is valid at `t`:
/// `published ≤ t < published + 30 days`.
pub fn valid_at(published_ms: i64, t: i64) -> bool {
    published_ms <= t && t < published_ms + VOUCHER_VALID_MS
}

/// The period a voucher published at `published_ms` falls in.
pub fn period(published_ms: i64) -> i64 {
    published_ms.div_euclid(PERIOD_MS)
}

/// When founding standing ends for `identity` in `community`, activated at
/// `activation_ms`: 30 days plus 0–14 whole days, from the first 8 bytes of
/// `BLAKE3(community ID ‖ identity)`, big-endian.
pub fn founding_until(community: &CommunityId, identity: &PublicKey, activation_ms: i64) -> i64 {
    let mut h = blake3::Hasher::new();
    h.update(community.as_bytes());
    h.update(identity.as_bytes());
    let first: [u8; 8] = h.finalize().as_bytes()[..8].try_into().expect("8 bytes");
    let stagger = u64::from_be_bytes(first) % FOUNDING_STAGGER_DAYS;
    activation_ms + FOUNDING_MS + stagger as i64 * DAY_MS
}

/// What the rules read of a voucher, taken from its record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoucherFacts {
    pub id: ObjectId,
    pub issuer: PublicKey,
    pub subject: PublicKey,
    /// From the signed record, never clamped to when a node got it, so
    /// every node reads the same.
    pub published_ms: i64,
    pub basis: IssuerBasis,
}

impl VoucherFacts {
    /// The facts of the voucher `record`, whose object ID is `id`, if it is
    /// one.
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let CommunityBody::MembershipVoucher(v) = &record.body else {
            return None;
        };
        Some(Self {
            id,
            issuer: record.actor,
            subject: v.subject,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
            basis: v.issuer_basis.clone(),
        })
    }
}

/// The vouchers among `held` that their period admits: for each issuer,
/// subject and period, the lowest ID. The same whatever order they came in.
pub fn admitted<'a>(held: impl IntoIterator<Item = &'a VoucherFacts>) -> BTreeSet<ObjectId> {
    let mut lowest: BTreeMap<(PublicKey, PublicKey, i64), ObjectId> = BTreeMap::new();
    for v in held {
        lowest
            .entry((v.issuer, v.subject, period(v.published_ms)))
            .and_modify(|id| *id = (*id).min(v.id))
            .or_insert(v.id);
    }
    lowest.into_values().collect()
}

/// A verdict on a voucher's issuer basis. A node keeps these, so no part
/// of a walk is done twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Valid,
    Refused(String),
    /// It can't be decided until these vouchers are held. Pending, not
    /// invalid (aim 5). A kept one is dropped when any of them arrives.
    Waiting {
        missing: Vec<ObjectId>,
    },
}

/// What a walk can read: one community's vouchers as held, founding
/// standing, and verdicts kept from earlier walks.
pub trait Evidence {
    /// The voucher with this ID, if it's held.
    fn voucher(&self, id: &ObjectId) -> Option<VoucherFacts>;
    /// Whether its period admits it, among those held ([`admitted`]).
    fn admitted(&self, voucher: &VoucherFacts) -> bool;
    /// The identity's founding standing, `[from, until)`, if any.
    fn founding(&self, identity: &PublicKey) -> Option<(i64, i64)>;
    /// A verdict kept from an earlier walk.
    fn kept(&self, id: &ObjectId) -> Option<Verdict>;
}

/// Where one step of a walk got to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Walked {
    Done(Verdict),
    /// It looked at its budget of records without deciding the voucher.
    /// Walk `deeper`, the undecided voucher it was about to look at, next:
    /// each step decides the voucher it starts from or names one deeper,
    /// and bases go strictly back in time, so the walk always finishes.
    /// Then walk this voucher again.
    Paused {
        deeper: ObjectId,
    },
}

/// One voucher being decided, and how far through its basis.
struct Frame {
    facts: VoucherFacts,
    next: usize,
    issuers: BTreeSet<PublicKey>,
    missing: Vec<ObjectId>,
}

impl Frame {
    fn new(facts: VoucherFacts) -> Self {
        Self {
            facts,
            next: 0,
            issuers: BTreeSet::new(),
            missing: Vec::new(),
        }
    }
}

/// One step of walking the issuer basis of voucher `root` back towards
/// founding, looking at no more than `budget` vouchers not already decided.
/// Returns where it got to and every verdict it reached, for the caller to
/// keep: later steps read them through [`Evidence::kept`].
///
/// A named basis voucher counts if it's for the issuer, admitted, valid at
/// the voucher's `published`, strictly earlier, and itself valid. One that
/// doesn't is passed over, not held against the voucher: the voucher is
/// valid once [`MIN_ISSUERS`] distinct issuers' do.
pub fn walk(
    root: &ObjectId,
    evidence: &impl Evidence,
    budget: usize,
) -> (Walked, Vec<(ObjectId, Verdict)>) {
    let mut reached: Vec<(ObjectId, Verdict)> = Vec::new();
    let mut index: HashMap<ObjectId, usize> = HashMap::new();
    let known = |id: &ObjectId, reached: &Vec<(ObjectId, Verdict)>, index: &HashMap<_, usize>| {
        index
            .get(id)
            .map(|i| reached[*i].1.clone())
            .or_else(|| evidence.kept(id))
    };

    if let Some(v) = known(root, &reached, &index) {
        return (Walked::Done(v), reached);
    }
    let Some(facts) = evidence.voucher(root) else {
        let missing = vec![*root];
        return (Walked::Done(Verdict::Waiting { missing }), reached);
    };
    let mut looked = 1;
    let mut stack = vec![Frame::new(facts)];
    let mut on_stack: BTreeSet<ObjectId> = BTreeSet::from([*root]);

    while let Some(top) = stack.last_mut() {
        let named = match &top.facts.basis {
            IssuerBasis::Founding => Vec::new(),
            IssuerBasis::Vouchers { vouchers } => vouchers.clone(),
        };
        let verdict = if let IssuerBasis::Founding = top.facts.basis {
            // Decided at once.
            Some(match evidence.founding(&top.facts.issuer) {
                Some((from, until))
                    if from <= top.facts.published_ms && top.facts.published_ms < until =>
                {
                    Verdict::Valid
                }
                _ => Verdict::Refused("its issuer had no founding standing then".into()),
            })
        } else {
            // Go through the named vouchers, descending into the first one
            // not yet decided.
            let mut descend = None;
            while top.next < named.len() && top.issuers.len() < MIN_ISSUERS {
                let b = named[top.next];
                top.next += 1;
                if on_stack.contains(&b) {
                    // Can't happen while bases are strictly earlier;
                    // passed over if it ever does, never walked round.
                    continue;
                }
                let Some(bf) = evidence.voucher(&b) else {
                    top.missing.push(b);
                    continue;
                };
                let fits = bf.subject == top.facts.issuer
                    && bf.published_ms < top.facts.published_ms
                    && valid_at(bf.published_ms, top.facts.published_ms)
                    && evidence.admitted(&bf);
                if !fits {
                    continue;
                }
                match known(&b, &reached, &index) {
                    Some(Verdict::Valid) => {
                        top.issuers.insert(bf.issuer);
                    }
                    Some(Verdict::Refused(_)) => {}
                    Some(Verdict::Waiting { missing }) => top.missing.extend(missing),
                    None => {
                        top.next -= 1;
                        descend = Some(bf);
                        break;
                    }
                }
            }
            if let Some(bf) = descend {
                if looked >= budget {
                    let deeper = bf.id;
                    return (Walked::Paused { deeper }, reached);
                }
                looked += 1;
                on_stack.insert(bf.id);
                stack.push(Frame::new(bf));
                continue;
            }
            None
        };

        let frame = stack.pop().expect("the top frame");
        on_stack.remove(&frame.facts.id);
        let verdict = verdict.unwrap_or_else(|| {
            if frame.issuers.len() >= MIN_ISSUERS {
                Verdict::Valid
            } else if !frame.missing.is_empty() {
                let mut missing = frame.missing;
                missing.sort_unstable();
                missing.dedup();
                Verdict::Waiting { missing }
            } else {
                Verdict::Refused(
                    "its basis doesn't show its issuer was a member when they signed".into(),
                )
            }
        });
        index.insert(frame.facts.id, reached.len());
        reached.push((frame.facts.id, verdict));
    }

    let verdict = known(root, &reached, &index).expect("the root was decided");
    (Walked::Done(verdict), reached)
}

/// Whether `vouchers` and founding standing make `identity` a recognized
/// member at `t`. `vouchers` are those for `identity` whose basis is valid
/// and whose period admits them; others are ignored.
pub fn recognized_at(
    identity: &PublicKey,
    t: i64,
    founding: Option<(i64, i64)>,
    vouchers: &[VoucherFacts],
) -> bool {
    valid_until(identity, t, founding, vouchers).is_some()
}

/// When `identity`'s standing ends if nothing is renewed, as seen at `t`:
/// the later of founding standing's end and the second-latest expiry among
/// its issuers' counted vouchers. `None` if it isn't a recognized member at
/// `t`.
pub fn valid_until(
    identity: &PublicKey,
    t: i64,
    founding: Option<(i64, i64)>,
    vouchers: &[VoucherFacts],
) -> Option<i64> {
    let by_founding = founding
        .filter(|(from, until)| *from <= t && t < *until)
        .map(|(_, until)| until);
    // Each issuer's counted voucher: its latest valid at `t`.
    let mut latest: BTreeMap<PublicKey, i64> = BTreeMap::new();
    for v in vouchers {
        if v.subject == *identity && v.issuer != *identity && valid_at(v.published_ms, t) {
            let e = latest.entry(v.issuer).or_insert(v.published_ms);
            *e = (*e).max(v.published_ms);
        }
    }
    let mut ends: Vec<i64> = latest.into_values().map(|p| p + VOUCHER_VALID_MS).collect();
    ends.sort_unstable_by(|a, b| b.cmp(a));
    let by_vouchers = ends.get(MIN_ISSUERS - 1).copied();
    by_founding.max(by_vouchers)
}

/// Whether an issuer's node should sign a voucher for a subject at `now`:
/// enough qualifying days, and either no voucher of its own for the subject
/// still valid, or one old enough to renew. Whether the owner is a member
/// and the subject isn't withdrawn are the node's to check.
pub fn voucher_due(work_days: usize, own_latest_ms: Option<i64>, now: i64) -> bool {
    work_days >= MIN_WORK_DAYS
        && own_latest_ms.is_none_or(|p| !valid_at(p, now) || now - p >= RENEW_AFTER_MS)
}

#[cfg(test)]
mod tests {
    use iroh_base::SecretKey;

    use super::*;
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

    fn voucher_record(
        by: &SecretKey,
        subject: PublicKey,
        basis: IssuerBasis,
        renews: Option<ObjectId>,
    ) -> Payload {
        Payload::Community(CommunityRecord {
            actor: by.public(),
            published: "2026-12-01T12:00:00.000Z".into(),
            community: Some(community()),
            body: CommunityBody::MembershipVoucher(MembershipVoucher {
                subject,
                renews,
                issuer_basis: basis,
                policy: POLICY,
            }),
        })
    }

    #[test]
    fn a_voucher_round_trips_in_the_membership_scope_and_says_nothing_of_the_work() {
        let alice = key(1);
        let kim = key(2).public();
        let basis = IssuerBasis::Vouchers {
            vouchers: vec![id(1), id(2)],
        };
        let payload = voucher_record(&alice, kim, basis, Some(id(3)));
        let obj = SignedObject::sign(&alice, &payload).unwrap();
        assert_eq!(obj.verify().unwrap(), payload);

        let json: serde_json::Value = serde_json::from_slice(obj.payload_bytes()).unwrap();
        let body = &json["body"];
        assert_eq!(body["kind"], "membership_voucher");
        assert_eq!(body["issuer_basis"]["basis"], "vouchers");
        // Exactly these fields: nothing about days, sizes, files or machines.
        let mut fields: Vec<&str> = body
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(
            fields,
            ["issuer_basis", "kind", "policy", "renews", "subject"]
        );

        let Payload::Community(r) = payload else {
            unreachable!()
        };
        assert_eq!(
            r.body.scope(),
            crate::community::KindScope::Is(crate::community::Scope::Membership)
        );
        // The basis is what it depends on; what it renews isn't.
        assert_eq!(r.dependencies(), vec![community().founding(), id(1), id(2)]);

        let founding = voucher_record(&alice, kim, IssuerBasis::Founding, None);
        let obj = SignedObject::sign(&alice, &founding).unwrap();
        let json: serde_json::Value = serde_json::from_slice(obj.payload_bytes()).unwrap();
        assert_eq!(
            json["body"]["issuer_basis"],
            serde_json::json!({ "basis": "founding" })
        );
    }

    #[test]
    fn a_voucher_s_fields_are_checked() {
        let alice = key(1);
        let kim = key(2).public();
        let sign = |subject, basis, renews| {
            SignedObject::sign(&alice, &voucher_record(&alice, subject, basis, renews))
        };
        let two = IssuerBasis::Vouchers {
            vouchers: vec![id(1), id(2)],
        };
        assert!(sign(kim, two.clone(), None).is_ok());
        // Not for oneself.
        assert!(sign(alice.public(), IssuerBasis::Founding, None).is_err());
        // Two to eight distinct vouchers.
        for bad in [
            vec![id(1)],
            vec![id(1), id(1)],
            (0..9).map(id).collect::<Vec<_>>(),
        ] {
            let basis = IssuerBasis::Vouchers { vouchers: bad };
            assert!(sign(kim, basis, None).is_err());
        }
        // Renewing a voucher it rests on.
        assert!(sign(kim, two, Some(id(2))).is_err());
        // An unknown policy.
        let mut payload = voucher_record(&alice, kim, IssuerBasis::Founding, None);
        if let Payload::Community(CommunityRecord {
            body: CommunityBody::MembershipVoucher(v),
            ..
        }) = &mut payload
        {
            v.policy = 1;
        }
        assert!(SignedObject::sign(&alice, &payload).is_err());
    }

    #[test]
    fn a_voucher_counts_from_its_date_and_has_expired_at_exactly_thirty_days() {
        let p = 1_000 * DAY_MS;
        assert!(!valid_at(p, p - 1), "dated ahead: not yet");
        assert!(valid_at(p, p));
        assert!(valid_at(p, p + VOUCHER_VALID_MS - 1));
        assert!(!valid_at(p, p + VOUCHER_VALID_MS));
    }

    fn facts(n: u32, issuer: u8, subject: u8, day: i64, basis: IssuerBasis) -> VoucherFacts {
        VoucherFacts {
            id: id(n),
            issuer: key(issuer).public(),
            subject: key(subject).public(),
            published_ms: day * DAY_MS,
            basis,
        }
    }

    #[test]
    fn a_period_admits_the_lowest_id_whatever_the_order() {
        // Days 100 and 105 share a period (100..110); day 110 starts the next.
        let a = facts(9, 1, 2, 100, IssuerBasis::Founding);
        let b = facts(4, 1, 2, 105, IssuerBasis::Founding);
        let c = facts(7, 1, 2, 110, IssuerBasis::Founding);
        let other_subject = facts(8, 1, 3, 101, IssuerBasis::Founding);
        assert_eq!(period(100 * DAY_MS), period(109 * DAY_MS + DAY_MS - 1));
        assert_ne!(period(109 * DAY_MS), period(110 * DAY_MS));
        let want = BTreeSet::from([id(4), id(7), id(8)]);
        assert_eq!(admitted([&a, &b, &c, &other_subject]), want);
        assert_eq!(admitted([&other_subject, &c, &b, &a]), want);
        // An honest renewal, 20 days on, is in another period.
        assert_ne!(period(100 * DAY_MS), period(100 * DAY_MS + RENEW_AFTER_MS));
    }

    #[test]
    fn founding_standing_ends_thirty_to_forty_four_days_on_spread_by_identity() {
        let activation = 2_000 * DAY_MS;
        let mut days = BTreeSet::new();
        for b in 0..60u8 {
            let until = founding_until(&community(), &key(b).public(), activation);
            assert_eq!(
                until,
                founding_until(&community(), &key(b).public(), activation)
            );
            let extra = until - activation - FOUNDING_MS;
            assert!((0..15 * DAY_MS).contains(&extra) && extra % DAY_MS == 0);
            days.insert(extra / DAY_MS);
        }
        // Sixty founders don't all end on one day.
        assert!(days.len() > 5, "{days:?}");
        // Test vector: BLAKE3([7; 32] ‖ key(1)) gives this stagger.
        let until = founding_until(&community(), &key(1).public(), 0);
        let mut h = blake3::Hasher::new();
        h.update(&[7; 32]);
        h.update(key(1).public().as_bytes());
        let n = u64::from_be_bytes(h.finalize().as_bytes()[..8].try_into().unwrap());
        assert_eq!(until, FOUNDING_MS + (n % 15) as i64 * DAY_MS);
    }

    /// Vouchers held in memory, founding standing, and kept verdicts.
    #[derive(Default)]
    struct Held {
        vouchers: HashMap<ObjectId, VoucherFacts>,
        founding: HashMap<PublicKey, (i64, i64)>,
        kept: HashMap<ObjectId, Verdict>,
    }

    impl Held {
        /// As a node takes a voucher in: verdicts waiting on it go.
        fn add(&mut self, v: VoucherFacts) -> ObjectId {
            let id = v.id;
            self.vouchers.insert(id, v);
            self.kept
                .retain(|_, k| !matches!(k, Verdict::Waiting { missing } if missing.contains(&id)));
            id
        }

        fn found(&mut self, who: u8, from_day: i64) {
            self.founding.insert(
                key(who).public(),
                (from_day * DAY_MS, from_day * DAY_MS + FOUNDING_MS),
            );
        }

        /// Walks to the end in steps of `budget`, keeping verdicts and the
        /// vouchers still to decide between them, as a node does across
        /// background turns. Returns the verdict and the number of steps.
        fn walk_in(&mut self, root: ObjectId, budget: usize) -> (Verdict, usize) {
            let mut to_decide = vec![root];
            let mut steps = 0;
            while let Some(next) = to_decide.last().copied() {
                steps += 1;
                let (walked, kept) = walk(&next, self, budget);
                self.kept.extend(kept);
                match walked {
                    Walked::Paused { deeper } => to_decide.push(deeper),
                    Walked::Done(verdict) => {
                        to_decide.pop();
                        if to_decide.is_empty() {
                            return (verdict, steps);
                        }
                    }
                }
            }
            unreachable!()
        }

        fn walk_all(&mut self, root: ObjectId) -> (Verdict, usize) {
            self.walk_in(root, WALK_BATCH)
        }
    }

    impl Evidence for Held {
        fn voucher(&self, id: &ObjectId) -> Option<VoucherFacts> {
            self.vouchers.get(id).cloned()
        }
        fn admitted(&self, v: &VoucherFacts) -> bool {
            admitted(self.vouchers.values()).contains(&v.id)
        }
        fn founding(&self, identity: &PublicKey) -> Option<(i64, i64)> {
            self.founding.get(identity).copied()
        }
        fn kept(&self, id: &ObjectId) -> Option<Verdict> {
            self.kept.get(id).cloned()
        }
    }

    fn by(ids: &[ObjectId]) -> IssuerBasis {
        IssuerBasis::Vouchers {
            vouchers: ids.to_vec(),
        }
    }

    const ALICE: u8 = 1;
    const BOB: u8 = 2;
    const SAM: u8 = 3;
    const KIM: u8 = 4;
    const JIMMY: u8 = 5;

    /// Alice, Bob and Sam found the community on day 0. On day 10 Alice and
    /// Bob vouch for Kim; on day 20 Kim, a member by then, vouches for
    /// Jimmy, naming those two.
    fn gardeners() -> (Held, [ObjectId; 3]) {
        let mut h = Held::default();
        for who in [ALICE, BOB, SAM] {
            h.found(who, 0);
        }
        let a = h.add(facts(1, ALICE, KIM, 10, IssuerBasis::Founding));
        let b = h.add(facts(2, BOB, KIM, 10, IssuerBasis::Founding));
        let k = h.add(facts(3, KIM, JIMMY, 20, by(&[a, b])));
        (h, [a, b, k])
    }

    #[test]
    fn a_basis_back_to_founding_is_valid() {
        let (mut h, [a, b, k]) = gardeners();
        let (walked, _) = h.walk_all(k);
        assert_eq!(walked, Verdict::Valid);
        // Its basis was decided on the way, and kept.
        assert_eq!(h.kept.get(&a), Some(&Verdict::Valid));
        assert_eq!(h.kept.get(&b), Some(&Verdict::Valid));
        // Kept verdicts aren't walked again.
        let (again, kept) = walk(&k, &h, 0);
        assert_eq!(again, Walked::Done(Verdict::Valid));
        assert!(kept.is_empty());
    }

    #[test]
    fn a_founding_basis_needs_founding_standing_at_the_time() {
        let (mut h, _) = gardeners();
        // Kim never founded anything.
        let fake = h.add(facts(10, KIM, JIMMY, 20, IssuerBasis::Founding));
        // Alice's founding standing has ended by day 31.
        let late = h.add(facts(11, ALICE, JIMMY, 31, IssuerBasis::Founding));
        for v in [fake, late] {
            assert!(matches!(h.walk_all(v).0, Verdict::Refused(_)));
        }
    }

    #[test]
    fn a_circle_of_newcomers_never_reaches_a_root() {
        let mut h = Held::default();
        h.found(ALICE, 0);
        // Four newcomers vouch for each other, each naming earlier ones,
        // back to two that falsely claim founding.
        let x = h.add(facts(1, 6, 7, 10, IssuerBasis::Founding));
        let y = h.add(facts(2, 8, 7, 10, IssuerBasis::Founding));
        let z = h.add(facts(3, 7, 9, 12, by(&[x, y])));
        let w = h.add(facts(4, 7, 8, 13, by(&[x, y])));
        let top = h.add(facts(5, 8, 6, 15, by(&[w, z])));
        for v in [x, y, z, w, top] {
            assert!(matches!(h.walk_all(v).0, Verdict::Refused(_)), "{v}");
        }
    }

    #[test]
    fn a_basis_voucher_must_be_for_the_issuer_earlier_valid_then_and_admitted() {
        let (mut h, [a, b, _]) = gardeners();
        // For someone else: Alice's for Kim can't show Sam was a member.
        let not_for_issuer = h.add(facts(20, SAM, JIMMY, 20, by(&[a, b])));
        // Not strictly earlier: the same day as the voucher naming it.
        let c = h.add(facts(21, ALICE, KIM, 20, IssuerBasis::Founding));
        let d = h.add(facts(22, BOB, KIM, 20, IssuerBasis::Founding));
        let same_time = h.add(facts(23, KIM, JIMMY, 20, by(&[c, d])));
        // Expired by then: Kim's from day 10 are gone by day 40.
        let expired = h.add(facts(24, KIM, JIMMY, 40, by(&[a, b])));
        // Naming itself.
        let selfish = h.add(facts(25, KIM, JIMMY, 20, by(&[id(25), a])));
        for v in [not_for_issuer, same_time, expired, selfish] {
            assert!(matches!(h.walk_all(v).0, Verdict::Refused(_)), "{v}");
        }

        // Not admitted: Alice signed another for Kim, with a lower ID, in
        // the same period, so the one named counts for nothing.
        let (mut h, [a, b, k]) = gardeners();
        h.add(facts(0, ALICE, KIM, 11, IssuerBasis::Founding));
        let _ = (a, b);
        assert!(matches!(h.walk_all(k).0, Verdict::Refused(_)));
    }

    #[test]
    fn one_bad_voucher_in_a_basis_isn_t_held_against_it() {
        let (mut h, [a, b, _]) = gardeners();
        // Kim's newcomer friend vouched for her too, without standing.
        let bad = h.add(facts(30, 6, KIM, 10, IssuerBasis::Founding));
        let k = h.add(facts(31, KIM, JIMMY, 20, by(&[bad, a, b])));
        assert_eq!(h.walk_all(k).0, Verdict::Valid);
        assert!(matches!(h.kept.get(&bad), Some(Verdict::Refused(_))));
        // But two vouchers from one issuer are one issuer.
        let a2 = h.add(facts(32, ALICE, KIM, 15, IssuerBasis::Founding));
        let one_issuer = h.add(facts(33, KIM, JIMMY, 21, by(&[a, a2])));
        assert!(matches!(h.walk_all(one_issuer).0, Verdict::Refused(_)));
    }

    #[test]
    fn a_missing_voucher_leaves_it_waiting_not_refused() {
        let (mut h, [a, b, k]) = gardeners();
        h.vouchers.remove(&b);
        let waiting = Verdict::Waiting { missing: vec![b] };
        assert_eq!(h.walk_all(k).0, waiting);
        assert_eq!(h.kept.get(&k), Some(&waiting), "kept as waiting");
        // Once it comes, the waiting verdict goes and it's valid.
        h.add(facts(2, BOB, KIM, 10, IssuerBasis::Founding));
        assert_eq!(h.walk_all(k).0, Verdict::Valid);
        let _ = a;
        // The root itself missing.
        let (h, _) = gardeners();
        assert_eq!(
            walk(&id(99), &h, WALK_BATCH).0,
            Walked::Done(Verdict::Waiting {
                missing: vec![id(99)]
            })
        );
    }

    /// Three years of members, each vouched for by the two before, back to
    /// two founders: a chain far longer than one batch.
    #[test]
    fn a_three_year_chain_is_walked_in_batches_and_resumes() {
        let mut h = Held::default();
        for founder in [1, 2] {
            h.founding.insert(member_key(founder), (0, FOUNDING_MS));
        }
        // Member m (from 3) is vouched for on day 5·(m−2) by members m−1 and
        // m−2, so each voucher's basis is the two for its issuer, 5 days
        // earlier, well within 30.
        let mut for_member: HashMap<u32, [ObjectId; 2]> = HashMap::new();
        let mut n = 100;
        let members = 3..=220u32;
        for m in members.clone() {
            let day = 5 * (m as i64 - 2);
            let mut pair = [id(0); 2];
            for (slot, issuer) in [m - 1, m - 2].into_iter().enumerate() {
                let basis = match for_member.get(&issuer) {
                    None => IssuerBasis::Founding,
                    Some(ids) => by(ids),
                };
                // Founders' vouchers must fall within founding standing.
                let day = if matches!(basis, IssuerBasis::Founding) {
                    day.min(29)
                } else {
                    day
                };
                let v = VoucherFacts {
                    id: id(n),
                    issuer: member_key(issuer),
                    subject: member_key(m),
                    published_ms: day * DAY_MS,
                    basis,
                };
                n += 1;
                pair[slot] = h.add(v);
            }
            for_member.insert(m, pair);
        }
        let last = for_member[members.end()][0];
        let (walked, batches) = h.walk_all(last);
        assert_eq!(walked, Verdict::Valid);
        assert!(batches > 1, "paused at least once: {batches}");
        // Every voucher on the way was decided once and kept.
        assert!(h.kept.len() > WALK_BATCH);
        assert!(h.kept.values().all(|s| *s == Verdict::Valid));
        // However small the step, the walk finishes with the same verdict.
        let mut fresh = Held {
            vouchers: h.vouchers.clone(),
            founding: h.founding.clone(),
            kept: HashMap::new(),
        };
        assert_eq!(fresh.walk_in(last, 1).0, Verdict::Valid);
    }

    fn member_key(n: u32) -> PublicKey {
        let mut b = [0u8; 32];
        b[..4].copy_from_slice(&n.to_be_bytes());
        b[31] = 1;
        SecretKey::from_bytes(&b).public()
    }

    #[test]
    fn standing_needs_two_issuers_and_ends_at_the_second_latest_expiry() {
        let kim = key(KIM).public();
        let v = |n, issuer, day| facts(n, issuer, KIM, day, IssuerBasis::Founding);
        let t = 25 * DAY_MS;
        // Two from Alice are one issuer.
        let alice_twice = [v(1, ALICE, 10), v(2, ALICE, 20)];
        assert!(!recognized_at(&kim, t, None, &alice_twice));
        // Alice (day 20, counted over her day 10), Bob (day 15), Sam (day 5).
        let three = [
            v(1, ALICE, 10),
            v(2, ALICE, 20),
            v(3, BOB, 15),
            v(4, SAM, 5),
        ];
        assert!(recognized_at(&kim, t, None, &three));
        // Second-latest expiry: Bob's, day 45.
        assert_eq!(valid_until(&kim, t, None, &three), Some(45 * DAY_MS));
        // Sam's lapses on day 35; still a member with Alice and Bob.
        assert!(recognized_at(&kim, 36 * DAY_MS, None, &three));
        // Bob's on day 45: one issuer left.
        assert!(!recognized_at(&kim, 45 * DAY_MS, None, &three));
        // Founding standing alone is enough, and the later end wins.
        let founding = Some((0, 50 * DAY_MS));
        assert_eq!(valid_until(&kim, t, founding, &three), Some(50 * DAY_MS));
        assert_eq!(valid_until(&kim, t, founding, &[]), Some(50 * DAY_MS));
        assert!(!recognized_at(&kim, 50 * DAY_MS, founding, &[]));
        // A voucher dated ahead doesn't count yet.
        let ahead = [v(5, ALICE, 30), v(6, BOB, 30)];
        assert!(!recognized_at(&kim, t, None, &ahead));
        assert!(recognized_at(&kim, 30 * DAY_MS, None, &ahead));
    }

    #[test]
    fn a_node_vouches_on_the_third_day_and_renews_from_day_twenty() {
        let now = 100 * DAY_MS;
        assert!(!voucher_due(2, None, now));
        assert!(voucher_due(3, None, now));
        // Its own voucher from 10 days ago: not yet.
        assert!(!voucher_due(3, Some(now - 10 * DAY_MS), now));
        assert!(voucher_due(3, Some(now - RENEW_AFTER_MS), now));
        // The work stopped: no renewal.
        assert!(!voucher_due(2, Some(now - 25 * DAY_MS), now));
        // Expired, and the work back: a new one.
        assert!(voucher_due(3, Some(now - 40 * DAY_MS), now));
    }
}
