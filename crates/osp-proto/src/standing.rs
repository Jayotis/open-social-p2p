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
//! Kim leaves recognized membership with a public, signed **withdrawal** and
//! rejoins with a **reactivation** naming it (§5.3, "Leaving and
//! rejoining"). Her links form one chain, and the chain, not the clock,
//! gives their order. [`standing`] reads all of it, with founding standing
//! and her vouchers, into one answer: Visitor to Founder, and if she isn't a
//! member, why not (lapsed, withdrawn, restricted or pending).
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
/// A reactivation counts only this long after the withdrawal it names, so
/// leaving and rejoining over and over makes at most a pair of links a day.
/// Leaving never waits.
pub const REJOIN_AFTER_MS: i64 = DAY_MS;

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

/// Kim leaves recognized membership in the community: her own standing ends
/// from its `published`, never what she signed for others. It says nothing
/// else: no reason, subscription or node.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MembershipWithdrawal {
    /// None for Kim's first; otherwise the reactivation it ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<ObjectId>,
}

/// Kim rejoins: her unexpired vouchers and founding standing count again,
/// never a role she held.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MembershipReactivation {
    /// The withdrawal it ends.
    pub withdrawal: ObjectId,
}

/// Field checks that need only the record itself.
pub(crate) fn check_record(record: &CommunityRecord) -> Result<()> {
    if let CommunityBody::MembershipWithdrawal(_) | CommunityBody::MembershipReactivation(_) =
        &record.body
    {
        crate::governance::parse_time(&record.published, "`published`")?;
    }
    if let CommunityBody::MembershipVoucher(v) = &record.body {
        ensure!(v.policy == POLICY, "unknown voucher policy {}", v.policy);
        ensure!(v.subject != record.actor, "nobody vouches for themselves");
        crate::governance::parse_time(&record.published, "`published`")?;
        check_basis(&v.issuer_basis)?;
        ensure!(
            v.renews
                .is_none_or(|r| !v.issuer_basis.vouchers().contains(&r)),
            "a voucher can't renew one it rests on"
        );
    }
    Ok(())
}

/// Field checks of a membership basis, wherever it's named: 2 to 8
/// distinct vouchers, or founding.
pub(crate) fn check_basis(basis: &IssuerBasis) -> Result<()> {
    check_basis_naming(basis, MIN_ISSUERS)
}

/// [`check_basis`] for a basis that may name as few as `least` vouchers:
/// a reply's opens text at one (ADR 0049, 6.2).
pub(crate) fn check_basis_naming(basis: &IssuerBasis, least: usize) -> Result<()> {
    if let IssuerBasis::Vouchers { vouchers } = basis {
        ensure!(
            (least..=MAX_BASIS).contains(&vouchers.len()),
            "a basis names {least} to {MAX_BASIS} vouchers"
        );
        let distinct: BTreeSet<_> = vouchers.iter().collect();
        ensure!(
            distinct.len() == vouchers.len(),
            "a basis names a voucher twice"
        );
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
                if !fits(&bf, &top.facts.issuer, top.facts.published_ms, evidence) {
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

/// Whether a named basis voucher can show `identity` a member at `t`: for
/// it, admitted in its period, strictly earlier and valid then. Whether it
/// is itself valid is its walk's to say.
fn fits(named: &VoucherFacts, identity: &PublicKey, t: i64, evidence: &impl Evidence) -> bool {
    named.subject == *identity
        && named.published_ms < t
        && valid_at(named.published_ms, t)
        && evidence.admitted(named)
}

/// What a named membership basis shows ([`basis_check`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BasisCheck {
    /// It shows the identity a recognized member then.
    Holds,
    /// It doesn't, with everything it names known.
    Fails(String),
    /// It might, once these are held or walked: unknown, not invalid (aim
    /// 5).
    Unknown { undecided: Vec<ObjectId> },
}

/// Whether `basis` shows `identity` a recognized member at `t`, read from
/// what it names alone, as a voucher's issuer basis is: founding standing
/// then, or named vouchers for it, each fitting and found valid by its
/// walk, from [`MIN_ISSUERS`] distinct issuers. It never reads the
/// identity's own withdrawals, resignations or restrictions, so nothing it
/// signs later, whatever date it gives it, takes back what this granted
/// (ADR 0048: "a withdrawal ends what Kim holds, never what she gave"). A
/// named voucher not yet held or walked leaves it unknown; one that
/// doesn't fit or count is passed over.
pub fn basis_check(
    identity: &PublicKey,
    t: i64,
    basis: &IssuerBasis,
    evidence: &impl Evidence,
) -> BasisCheck {
    match basis_shows(identity, t, basis, evidence) {
        BasisShows::Member => BasisCheck::Holds,
        BasisShows::Nothing(why) if *basis == IssuerBasis::Founding => BasisCheck::Fails(why),
        BasisShows::Vouched | BasisShows::Nothing(_) => {
            BasisCheck::Fails("the vouchers it names don't show a member then".into())
        }
        BasisShows::Unknown { undecided } => BasisCheck::Unknown { undecided },
    }
}

/// What a named basis shows of an identity at a date ([`basis_shows`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BasisShows {
    /// A recognized member: founding standing, or valid vouchers from
    /// [`MIN_ISSUERS`] distinct issuers.
    Member,
    /// Vouched for by one member's node, and no more, with everything it
    /// names known: no standing, and what opens text in a reply (ADR
    /// 0049, 6.2).
    Vouched,
    /// Neither, with everything it names known.
    Nothing(String),
    /// It might show more once these are held or walked: unknown, not
    /// invalid.
    Unknown { undecided: Vec<ObjectId> },
}

/// [`basis_check`], asked for one issuer as well as two (ADR 0049, change
/// 13). The answer is the same on every node that knows everything the
/// basis names: while a named voucher is undecided and fewer than
/// [`MIN_ISSUERS`] issuers count, it's unknown, never the lesser answer
/// meanwhile.
pub fn basis_shows(
    identity: &PublicKey,
    t: i64,
    basis: &IssuerBasis,
    evidence: &impl Evidence,
) -> BasisShows {
    let named = match basis {
        IssuerBasis::Founding => {
            return match evidence.founding(identity) {
                Some((from, until)) if from <= t && t < until => BasisShows::Member,
                _ => BasisShows::Nothing("no founding standing then".into()),
            };
        }
        IssuerBasis::Vouchers { vouchers } => vouchers,
    };
    let mut issuers = BTreeSet::new();
    let mut undecided = Vec::new();
    for id in named {
        let Some(v) = evidence.voucher(id) else {
            undecided.push(*id);
            continue;
        };
        if !fits(&v, identity, t, evidence) {
            continue;
        }
        match evidence.kept(id) {
            Some(Verdict::Valid) => {
                issuers.insert(v.issuer);
            }
            Some(Verdict::Refused(_)) => {}
            Some(Verdict::Waiting { .. }) | None => undecided.push(*id),
        }
    }
    if issuers.len() >= MIN_ISSUERS {
        BasisShows::Member
    } else if !undecided.is_empty() {
        undecided.sort_unstable();
        BasisShows::Unknown { undecided }
    } else if issuers.len() == 1 {
        BasisShows::Vouched
    } else {
        BasisShows::Nothing("the vouchers it names show nobody vouched for then".into())
    }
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

/// Which of Kim's links a record is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    Withdrawal,
    Reactivation,
}

/// What the rules read of a withdrawal or reactivation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkFacts {
    pub id: ObjectId,
    pub author: PublicKey,
    /// From the signed record, as for vouchers.
    pub published_ms: i64,
    pub kind: LinkKind,
    /// The link it follows: none only for a withdrawal starting the chain.
    pub names: Option<ObjectId>,
}

impl LinkFacts {
    /// The facts of the link `record`, whose object ID is `id`, if it is
    /// one.
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let (kind, names) = match &record.body {
            CommunityBody::MembershipWithdrawal(w) => (LinkKind::Withdrawal, w.after),
            CommunityBody::MembershipReactivation(r) => {
                (LinkKind::Reactivation, Some(r.withdrawal))
            }
            _ => return None,
        };
        Some(Self {
            id,
            author: record.actor,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
            kind,
            names,
        })
    }
}

/// Whether `link` may follow `named`, the link it names: by the same
/// author, of the other kind, dated later, and a reactivation at least 24
/// hours after its withdrawal. A withdrawal never waits.
pub fn follows(link: &LinkFacts, named: &LinkFacts) -> bool {
    link.names == Some(named.id)
        && link.author == named.author
        && link.kind != named.kind
        && link.published_ms > named.published_ms
        && (link.kind == LinkKind::Withdrawal
            || link.published_ms - named.published_ms >= REJOIN_AFTER_MS)
}

/// `identity`'s chain of withdrawals and reactivations among `links`, in
/// order: a withdrawal naming nothing starts it, and each link follows the
/// one before. Where links fork, the lowest ID is taken at each step and the
/// others count for nothing. The same whatever order they came in.
pub fn chain(identity: &PublicKey, links: &[LinkFacts]) -> Vec<LinkFacts> {
    let mine: Vec<LinkFacts> = links
        .iter()
        .filter(|l| l.author == *identity)
        .cloned()
        .collect();
    chain_of(
        &mine,
        |l| l.id,
        |l| l.kind == LinkKind::Withdrawal && l.names.is_none(),
        follows,
        usize::MAX,
    )
}

/// A chain read from records alone (ADR 0048 §5.3; ADR 0049, 6.3 and
/// change 16): the link that `starts` it with the lowest ID, then at each
/// step the link with the lowest ID that `follows` the last, up to `most`
/// links. Where links fork, the others count for nothing, and so does
/// whatever names them. The answer is read from the set of links, so it's
/// the same whatever order they came in.
///
/// It serves one identity's leaving and rejoining ([`chain`]), a thread's
/// placements and withdrawals ([`crate::placement::thread_chain`]) and its
/// closures and reopenings ([`crate::closing::chain`]). `follows` must
/// hold only for a link that names the other: a record can't name one
/// that names it, since each is named by the hash of its bytes, so the
/// chain can't come round.
pub fn chain_of<L: Clone>(
    links: &[L],
    id: impl Fn(&L) -> ObjectId,
    starts: impl Fn(&L) -> bool,
    follows: impl Fn(&L, &L) -> bool,
    most: usize,
) -> Vec<L> {
    let first = links.iter().filter(|l| starts(l)).min_by_key(|l| id(l));
    let mut chain: Vec<L> = first.into_iter().cloned().collect();
    while chain.len() < most
        && let Some(last) = chain.last()
    {
        match links
            .iter()
            .filter(|l| follows(l, last))
            .min_by_key(|l| id(l))
        {
            Some(l) => chain.push(l.clone()),
            None => break,
        }
    }
    chain
}

/// Since when `identity` is withdrawn at `t` by its `chain`: the last link
/// dated at or before `t`, if it's a withdrawal.
pub fn withdrawn_since(chain: &[LinkFacts], t: i64) -> Option<i64> {
    chain
        .iter()
        .rev()
        .find(|l| l.published_ms <= t)
        .filter(|l| l.kind == LinkKind::Withdrawal)
        .map(|l| l.published_ms)
}

/// Standings, each including those below it (ADR 0048 §5.3). Bob, a
/// founder, is one identity with one vote, not four.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Visitor,
    /// Known only on the subscriber's own node.
    Subscriber,
    Reader,
    Writer,
    Moderator,
    Founder,
}

/// An office held. A holder whose Reader standing lapses keeps it and
/// can't exercise it until standing returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Office {
    Moderator,
    Founder,
}

/// Whether an identity is a recognized member at `t`, and if not, why not.
/// The app and stage 7's roster read the reason, not only the level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// A recognized member until `valid_until`, unless renewed.
    Member { valid_until: i64 },
    /// Fewer than 2 valid vouchers and no founding standing since `at`.
    Lapsed { at: i64 },
    /// Left by a membership withdrawal at `since`, not yet reactivated.
    Withdrawn { since: i64 },
    /// Under discipline: stage 10's records, a fixture's until then.
    Restricted,
    /// A voucher that would count is still being walked: unknown, not
    /// dishonest (aim 5).
    Pending,
    /// Never a recognized member, by the records held.
    Never,
}

/// What [`standing`] reads of one identity in one community.
#[derive(Clone, Debug, Default)]
pub struct Facts<'a> {
    /// Founding standing, `[from, until)`.
    pub founding: Option<(i64, i64)>,
    /// Vouchers for the identity whose walk found them valid and whose
    /// period admits them.
    pub vouchers: &'a [VoucherFacts],
    /// Vouchers for the identity still being walked.
    pub undecided: &'a [VoucherFacts],
    /// Its chain of withdrawals and reactivations ([`chain`]).
    pub chain: &'a [LinkFacts],
    /// A link of its own waits for the one it names: the chain held may
    /// not be the whole of it.
    pub link_pending: bool,
    /// Writer recognitions it accepted ([`crate::writer::writer_terms`]).
    pub writer: &'a [crate::writer::WriterTerm],
    /// An office, and since when.
    pub office: Option<(Office, i64)>,
    pub restricted: bool,
    /// An active subscription, known only on the subscriber's node.
    pub subscribed: bool,
}

/// An identity's standing at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing {
    /// What it may do now.
    pub level: Level,
    pub status: Status,
    /// An office it holds, exercised only while it's a member.
    pub office: Option<Office>,
}

/// `identity`'s standing at `t` from `facts` (ADR 0048 §5.3): a Reader with
/// founding standing or 2 valid vouchers from distinct issuers, and not
/// withdrawn; above that, a Writer recognition or an office, each ended for
/// good by a withdrawal after it. Rejoining brings back unexpired vouchers
/// and founding standing, never a role.
pub fn standing(identity: &PublicKey, t: i64, facts: &Facts) -> Standing {
    let withdrawn = withdrawn_since(facts.chain, t);
    let basis = valid_until(identity, t, facts.founding, facts.vouchers);

    // A link waiting for the one it names may change any of what the chain
    // held says, so nothing is known until it comes (aim 5).
    let status = if facts.link_pending {
        Status::Pending
    } else if let Some(since) = withdrawn {
        Status::Withdrawn { since }
    } else if facts.restricted {
        Status::Restricted
    } else if let Some(valid_until) = basis {
        Status::Member { valid_until }
    } else if facts
        .undecided
        .iter()
        .any(|v| v.subject == *identity && valid_at(v.published_ms, t))
    {
        Status::Pending
    } else {
        match lapsed_at(identity, t, facts) {
            Some(at) => Status::Lapsed { at },
            None => Status::Never,
        }
    };
    let level = match status {
        Status::Member { .. } => role(t, facts),
        _ if facts.subscribed => Level::Subscriber,
        _ => Level::Visitor,
    };
    Standing {
        level,
        status,
        office: office_held(t, facts),
    }
}

/// The level someone with `facts` has at `t` while they're a member: Reader,
/// or what an office or a Writer recognition not ended by leaving makes it.
/// While they aren't one it's what comes back with their membership, for
/// their node to tell them (ADR 0048 §5.7). It says nothing of whether they
/// are one: [`standing`] does.
pub fn role(t: i64, facts: &Facts) -> Level {
    match office_held(t, facts) {
        Some(Office::Founder) => Level::Founder,
        Some(Office::Moderator) => Level::Moderator,
        None if facts
            .writer
            .iter()
            .any(|term| term.covers(t) && !left_since(facts.chain, term.recognized, t)) =>
        {
            Level::Writer
        }
        None => Level::Reader,
    }
}

/// The office held at `t`, exercised only while its holder is a member.
fn office_held(t: i64, facts: &Facts) -> Option<Office> {
    facts
        .office
        .filter(|(_, since)| !left_since(facts.chain, *since, t))
        .map(|(o, _)| o)
}

/// Whether `chain` has a withdrawal dated from `since` to `t`: it ends a
/// role held from `since`, for good.
fn left_since(chain: &[LinkFacts], since: i64, t: i64) -> bool {
    chain
        .iter()
        .any(|l| l.kind == LinkKind::Withdrawal && since <= l.published_ms && l.published_ms <= t)
}

/// When `identity` last stopped being a member, at or before `t`: the
/// latest voucher expiry, founding end or withdrawal at which it was a
/// member just before and not at.
fn lapsed_at(identity: &PublicKey, t: i64, facts: &Facts) -> Option<i64> {
    let member = |x: i64| {
        withdrawn_since(facts.chain, x).is_none()
            && valid_until(identity, x, facts.founding, facts.vouchers).is_some()
    };
    let ends = facts
        .vouchers
        .iter()
        .map(|v| v.published_ms + VOUCHER_VALID_MS)
        .chain(facts.founding.map(|(_, until)| until))
        .chain(
            facts
                .chain
                .iter()
                .filter(|l| l.kind == LinkKind::Withdrawal)
                .map(|l| l.published_ms),
        );
    ends.filter(|e| *e <= t && member(*e - 1) && !member(*e))
        .max()
}

/// Whether `identity` has held recognized membership since its last
/// withdrawal, as of `t` (ADR 0048, "Signed by the node, on the owner's
/// word"): a member now, or lapsed since. Its node signs a public withdrawal
/// on unsubscribing only then; for anyone else unsubscribing stays private.
/// Read by its basis, founding or vouchers, whatever a restriction says. A
/// link of its own still waiting means its chain isn't known: false.
pub fn held_since_last_withdrawal(identity: &PublicKey, t: i64, facts: &Facts) -> bool {
    if facts.link_pending || withdrawn_since(facts.chain, t).is_some() {
        return false;
    }
    if valid_until(identity, t, facts.founding, facts.vouchers).is_some() {
        return true;
    }
    let last_left = facts
        .chain
        .iter()
        .rev()
        .find(|l| l.kind == LinkKind::Withdrawal && l.published_ms <= t)
        .map(|l| l.published_ms);
    lapsed_at(identity, t, facts).is_some_and(|at| last_left.is_none_or(|w| at > w))
}

/// The next time after `t` at which `identity`'s standing from `facts` can
/// change with no new record: a voucher coming into effect or expiring,
/// founding standing starting or ending, or a link coming into effect. A
/// node sets its timer here rather than scanning.
pub fn next_change(t: i64, facts: &Facts) -> Option<i64> {
    let vouchers = facts.vouchers.iter().chain(facts.undecided);
    vouchers
        .flat_map(|v| [v.published_ms, v.published_ms + VOUCHER_VALID_MS])
        .chain(
            facts
                .founding
                .into_iter()
                .flat_map(|(from, until)| [from, until]),
        )
        .chain(facts.chain.iter().map(|l| l.published_ms))
        .chain(
            facts
                .writer
                .iter()
                .flat_map(|term| std::iter::once(term.from).chain(term.until)),
        )
        .chain(facts.office.map(|(_, since)| since))
        .filter(|x| *x > t)
        .min()
}

#[cfg(test)]
mod tests {
    use iroh_base::SecretKey;

    use super::*;
    use crate::writer::WriterTerm;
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

    /// A basis named elsewhere (a recognition's, a sponsorship's) is read
    /// from what it names alone: unknown until its vouchers are held and
    /// walked, then holding while they're valid, and failing once they've
    /// run out or for someone they aren't about.
    #[test]
    fn a_named_basis_is_unknown_until_walked_then_holds_while_valid() {
        let (mut h, [a, b, _]) = gardeners();
        let kim = key(KIM).public();
        let basis = by(&[a, b]);
        assert_eq!(
            basis_check(&kim, 20 * DAY_MS, &basis, &h),
            BasisCheck::Unknown {
                undecided: {
                    let mut u = vec![a, b];
                    u.sort_unstable();
                    u
                }
            }
        );
        h.walk_all(a);
        h.walk_all(b);
        assert_eq!(
            basis_check(&kim, 20 * DAY_MS, &basis, &h),
            BasisCheck::Holds
        );
        // Not strictly earlier, and after both ran out on day 40.
        assert!(matches!(
            basis_check(&kim, 10 * DAY_MS, &basis, &h),
            BasisCheck::Fails(_)
        ));
        assert!(matches!(
            basis_check(&kim, 40 * DAY_MS, &basis, &h),
            BasisCheck::Fails(_)
        ));
        // They're about Kim, not Jimmy.
        let jimmy = key(JIMMY).public();
        assert!(matches!(
            basis_check(&jimmy, 20 * DAY_MS, &basis, &h),
            BasisCheck::Fails(_)
        ));
        // One not held yet leaves it unknown.
        let missing = id(99);
        assert_eq!(
            basis_check(&kim, 20 * DAY_MS, &by(&[a, missing]), &h),
            BasisCheck::Unknown {
                undecided: vec![missing]
            }
        );
        // Founding standing, at the time.
        let alice = key(ALICE).public();
        assert_eq!(
            basis_check(&alice, 5 * DAY_MS, &IssuerBasis::Founding, &h),
            BasisCheck::Holds
        );
        assert!(matches!(
            basis_check(&kim, 5 * DAY_MS, &IssuerBasis::Founding, &h),
            BasisCheck::Fails(_)
        ));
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

    const HOUR_MS: i64 = 60 * 60 * 1000;

    fn link(n: u32, author: u8, at: i64, kind: LinkKind, names: Option<u32>) -> LinkFacts {
        LinkFacts {
            id: id(n),
            author: key(author).public(),
            published_ms: at,
            kind,
            names: names.map(id),
        }
    }

    fn leave(n: u32, at: i64, after: Option<u32>) -> LinkFacts {
        link(n, KIM, at, LinkKind::Withdrawal, after)
    }

    fn rejoin(n: u32, at: i64, withdrawal: u32) -> LinkFacts {
        link(n, KIM, at, LinkKind::Reactivation, Some(withdrawal))
    }

    fn link_record(by: &SecretKey, body: CommunityBody) -> Payload {
        Payload::Community(CommunityRecord {
            actor: by.public(),
            published: "2026-12-01T12:00:00.000Z".into(),
            community: Some(community()),
            body,
        })
    }

    /// Every ordering of `items`, for small slices.
    fn orders<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
        if items.len() <= 1 {
            return vec![items.to_vec()];
        }
        let mut all = Vec::new();
        for i in 0..items.len() {
            let mut rest = items.to_vec();
            let first = rest.remove(i);
            for mut tail in orders(&rest) {
                tail.insert(0, first.clone());
                all.push(tail);
            }
        }
        all
    }

    #[test]
    fn withdrawals_and_reactivations_say_nothing_else_and_name_their_link() {
        let kim = key(KIM);
        let first = link_record(
            &kim,
            CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after: None }),
        );
        let obj = SignedObject::sign(&kim, &first).unwrap();
        let json: serde_json::Value = serde_json::from_slice(obj.payload_bytes()).unwrap();
        assert_eq!(
            json["body"],
            serde_json::json!({ "kind": "membership_withdrawal" })
        );
        let Payload::Community(r) = &first else {
            unreachable!()
        };
        assert_eq!(
            r.body.scope(),
            crate::community::KindScope::Is(crate::community::Scope::Membership)
        );
        assert_eq!(r.dependencies(), vec![community().founding()]);
        let facts = LinkFacts::of(obj.id(), r).unwrap();
        assert_eq!((facts.kind, facts.names), (LinkKind::Withdrawal, None));

        let again = link_record(
            &kim,
            CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after: Some(id(3)) }),
        );
        let Payload::Community(r) = &again else {
            unreachable!()
        };
        assert_eq!(r.dependencies(), vec![community().founding(), id(3)]);

        let back = link_record(
            &kim,
            CommunityBody::MembershipReactivation(MembershipReactivation { withdrawal: id(4) }),
        );
        let obj = SignedObject::sign(&kim, &back).unwrap();
        let json: serde_json::Value = serde_json::from_slice(obj.payload_bytes()).unwrap();
        let mut fields: Vec<&str> = json["body"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(fields, ["kind", "withdrawal"]);
        let Payload::Community(r) = &back else {
            unreachable!()
        };
        assert_eq!(r.dependencies(), vec![community().founding(), id(4)]);
        assert!(obj.payload_bytes().len() < 400, "about 300 bytes");
    }

    #[test]
    fn a_link_follows_only_its_author_s_other_kind_dated_after_and_a_rejoin_waits_a_day() {
        let w = leave(1, 10 * DAY_MS, None);
        let r = rejoin(2, 11 * DAY_MS, 1);
        assert!(follows(&r, &w));
        // Less than 24 hours after: doesn't count.
        assert!(!follows(&rejoin(3, 11 * DAY_MS - 1, 1), &w));
        // By someone else.
        assert!(!follows(
            &link(4, 21, 12 * DAY_MS, LinkKind::Reactivation, Some(1)),
            &w
        ));
        // A withdrawal naming a withdrawal.
        assert!(!follows(&leave(5, 12 * DAY_MS, Some(1)), &w));
        // Leaving never waits: 3 hours after rejoining counts.
        assert!(follows(&leave(6, 11 * DAY_MS + 3 * HOUR_MS, Some(2)), &r));
        // Not dated after the one it names.
        assert!(!follows(&leave(7, 11 * DAY_MS, Some(2)), &r));
        // Naming another.
        assert!(!follows(&leave(8, 12 * DAY_MS, Some(9)), &r));
    }

    #[test]
    fn a_chain_takes_the_lowest_id_at_each_fork_in_every_order() {
        let kim = key(KIM).public();
        let links = [
            leave(5, 10 * DAY_MS, None),
            // A second start: loses to 5.
            leave(9, 9 * DAY_MS, None),
            rejoin(7, 12 * DAY_MS, 5),
            // A fork: 6 beats 7.
            rejoin(6, 13 * DAY_MS, 5),
            // Follows 7, which lost: counts for nothing.
            leave(3, 14 * DAY_MS, Some(7)),
            leave(8, 15 * DAY_MS, Some(6)),
            // Too soon after 8.
            rejoin(2, 15 * DAY_MS + HOUR_MS, 8),
            // Someone else's.
            link(1, 21, 9 * DAY_MS, LinkKind::Withdrawal, None),
        ];
        let want: Vec<ObjectId> = [5, 6, 8].map(id).to_vec();
        for order in orders(&links[..6]) {
            let mut all = order;
            all.extend(links[6..].iter().cloned());
            let got: Vec<ObjectId> = chain(&kim, &all).iter().map(|l| l.id).collect();
            assert_eq!(got, want);
        }
        let c = chain(&kim, &links);
        assert_eq!(withdrawn_since(&c, 10 * DAY_MS - 1), None);
        assert_eq!(withdrawn_since(&c, 10 * DAY_MS), Some(10 * DAY_MS));
        assert_eq!(withdrawn_since(&c, 13 * DAY_MS), None);
        assert_eq!(withdrawn_since(&c, 20 * DAY_MS), Some(15 * DAY_MS));
    }

    /// Kim's vouchers, from Alice (1), Bob (2) and Sam (3), on these days.
    fn kims(days: &[(u8, i64)]) -> Vec<VoucherFacts> {
        days.iter()
            .enumerate()
            .map(|(i, (issuer, day))| {
                facts(100 + i as u32, *issuer, KIM, *day, IssuerBasis::Founding)
            })
            .collect()
    }

    #[test]
    fn standing_tells_each_row_and_reason_apart() {
        let kim = key(KIM).public();
        let at = |day: i64| day * DAY_MS;
        let two = kims(&[(1, 0), (2, 5)]);
        let reader = Facts {
            vouchers: &two,
            ..Facts::default()
        };
        assert_eq!(
            standing(&kim, at(10), &reader),
            Standing {
                level: Level::Reader,
                status: Status::Member {
                    valid_until: at(30)
                },
                office: None
            }
        );
        // Two from one issuer: not a Reader.
        let one = kims(&[(1, 0), (1, 5)]);
        let s = standing(
            &kim,
            at(10),
            &Facts {
                vouchers: &one,
                ..Facts::default()
            },
        );
        assert_eq!((s.level, s.status), (Level::Visitor, Status::Never));
        // Subscribed: known on her own node.
        let s = standing(
            &kim,
            at(10),
            &Facts {
                vouchers: &one,
                subscribed: true,
                ..Facts::default()
            },
        );
        assert_eq!(s.level, Level::Subscriber);
        // Three issuers, one lapsing: still a Reader.
        let three = kims(&[(1, 0), (2, 5), (3, 8)]);
        let f = Facts {
            vouchers: &three,
            ..Facts::default()
        };
        assert_eq!(
            standing(&kim, at(31), &f).status,
            Status::Member {
                valid_until: at(35)
            }
        );
        // Lapsed when the second-latest expires, with when.
        assert_eq!(
            standing(&kim, at(36), &f).status,
            Status::Lapsed { at: at(35) }
        );
        // Pending: a voucher that would count is being walked.
        let walking = kims(&[(3, 34)]);
        let f = Facts {
            vouchers: &three,
            undecided: &walking,
            ..Facts::default()
        };
        assert_eq!(standing(&kim, at(36), &f).status, Status::Pending);
        // Held since her last withdrawal: as a member, or lapsed since; not
        // if she never was, nor if she was only before she left, nor while
        // withdrawn or with a link of hers waiting.
        let held = |chain: &[LinkFacts], vouchers: &[VoucherFacts], t: i64| {
            let f = Facts {
                vouchers,
                chain,
                ..Facts::default()
            };
            held_since_last_withdrawal(&kim, t, &f)
        };
        assert!(held(&[], &two, at(10)));
        assert!(held(&[], &two, at(40)), "lapsed since");
        assert!(!held(&[], &[], at(10)), "never a member");
        let left = [leave(1, at(5), None)];
        assert!(!held(&left, &two, at(10)), "withdrawn");
        let back = [leave(1, at(5), None), rejoin(2, at(7), 1)];
        assert!(held(&back, &two, at(10)), "a member again");
        assert!(
            held(&back, &two, at(40)),
            "a member days 7 to 30, then lapsed"
        );
        // Back on day 35, after her vouchers ran out on day 30: the last
        // time she stopped being a member was her withdrawal, not since.
        let late = [leave(1, at(5), None), rejoin(2, at(35), 1)];
        assert!(!held(&late, &two, at(40)));
        let waiting = Facts {
            vouchers: &two,
            link_pending: true,
            ..Facts::default()
        };
        assert!(!held_since_last_withdrawal(&kim, at(10), &waiting));
        // Pending too, as a member or withdrawn, while a link of hers waits
        // for the one it names: the chain held may not be all of it.
        let gone = [leave(1, at(5), None)];
        for chain in [&[][..], &gone[..]] {
            let f = Facts {
                vouchers: &two,
                chain,
                link_pending: true,
                ..Facts::default()
            };
            assert_eq!(standing(&kim, at(10), &f).status, Status::Pending);
            assert_eq!(standing(&kim, at(10), &f).level, Level::Visitor);
        }
        // Restricted.
        let f = Facts {
            vouchers: &two,
            restricted: true,
            ..Facts::default()
        };
        assert_eq!(standing(&kim, at(10), &f).status, Status::Restricted);
        assert_eq!(standing(&kim, at(10), &f).level, Level::Visitor);
        // Writer, Moderator and Founder, each including the lower.
        let f = Facts {
            vouchers: &two,
            writer: &[WriterTerm::open(at(1))],
            ..Facts::default()
        };
        assert_eq!(standing(&kim, at(10), &f).level, Level::Writer);
        let f = Facts {
            vouchers: &two,
            writer: &[WriterTerm::open(at(1))],
            office: Some((Office::Founder, 0)),
            ..Facts::default()
        };
        assert_eq!(standing(&kim, at(10), &f).level, Level::Founder);
        // A lapsed founder holds the office and can't act.
        let s = standing(&kim, at(40), &f);
        assert_eq!((s.level, s.office), (Level::Visitor, Some(Office::Founder)));
        assert_eq!(s.status, Status::Lapsed { at: at(30) });
        // Her node can still tell her what comes back with her membership.
        assert_eq!(role(at(40), &f), Level::Founder);
        // A recognition with no standing grants nothing.
        let s = standing(
            &kim,
            at(40),
            &Facts {
                writer: &[WriterTerm::open(at(1))],
                ..Facts::default()
            },
        );
        assert_eq!(s.level, Level::Visitor);
    }

    #[test]
    fn founding_standing_ends_with_its_stagger() {
        let kim = key(KIM).public();
        let until = founding_until(&community(), &kim, 0);
        let f = Facts {
            founding: Some((0, until)),
            ..Facts::default()
        };
        assert_eq!(
            standing(&kim, 0, &f).status,
            Status::Member { valid_until: until }
        );
        assert_eq!(standing(&kim, until - 1, &f).level, Level::Reader);
        assert_eq!(
            standing(&kim, until, &f).status,
            Status::Lapsed { at: until }
        );
        assert_eq!(
            standing(&kim, -1, &f).status,
            Status::Never,
            "before activation"
        );
    }

    #[test]
    fn leaving_ends_standing_and_roles_and_rejoining_brings_back_only_vouchers() {
        let kim = key(KIM).public();
        let at = |day: i64| day * DAY_MS;
        let vouchers = kims(&[(1, 0), (2, 2)]);
        let chain = [leave(1, at(10), None), rejoin(2, at(12), 1)];
        let f = Facts {
            vouchers: &vouchers,
            chain: &chain,
            writer: &[WriterTerm::open(at(1))],
            office: Some((Office::Moderator, 0)),
            founding: None,
            ..Facts::default()
        };
        assert_eq!(standing(&kim, at(9), &f).level, Level::Moderator);
        let s = standing(&kim, at(10), &f);
        assert_eq!(
            (s.level, s.status, s.office),
            (Level::Visitor, Status::Withdrawn { since: at(10) }, None)
        );
        assert_eq!(role(at(10), &f), Level::Reader);
        // Back on day 12: her unexpired vouchers count again; Writer and
        // the office don't return.
        let s = standing(&kim, at(12), &f);
        assert_eq!(
            (s.level, s.status, s.office),
            (
                Level::Reader,
                Status::Member {
                    valid_until: at(30)
                },
                None
            )
        );
        // A recognition after she rejoined stands.
        let f = Facts {
            writer: &[WriterTerm::open(at(13))],
            ..f
        };
        assert_eq!(standing(&kim, at(14), &f).level, Level::Writer);
        // Recognized on day 9, before she left, and accepted on day 13,
        // after she came back: the withdrawal since the recognition ends it.
        let f = Facts {
            writer: &[WriterTerm {
                recognized: at(9),
                from: at(13),
                until: None,
            }],
            ..f
        };
        assert_eq!(standing(&kim, at(14), &f).level, Level::Reader);
        // Lapsed at the withdrawal, when vouchers ran out while she was away.
        let chain = [leave(1, at(10), None), rejoin(2, at(40), 1)];
        let f = Facts {
            vouchers: &vouchers,
            chain: &chain,
            ..Facts::default()
        };
        assert_eq!(
            standing(&kim, at(41), &f).status,
            Status::Lapsed { at: at(10) }
        );
        // A voucher signed while she was withdrawn counts once she's back.
        let late = kims(&[(1, 0), (2, 11)]);
        let chain = [leave(1, at(10), None), rejoin(2, at(12), 1)];
        let f = Facts {
            vouchers: &late,
            chain: &chain,
            ..Facts::default()
        };
        assert_eq!(
            standing(&kim, at(11), &f).status,
            Status::Withdrawn { since: at(10) }
        );
        assert_eq!(standing(&kim, at(12), &f).level, Level::Reader);
    }

    #[test]
    fn links_in_every_order_give_the_same_standing_at_every_time() {
        let kim = key(KIM).public();
        let at = |day: i64| day * DAY_MS;
        let vouchers = kims(&[(1, 0), (2, 1), (3, 20)]);
        let links = [
            leave(4, at(5), None),
            rejoin(3, at(7), 4),
            leave(2, at(7) + 3 * HOUR_MS, Some(3)),
            rejoin(1, at(9), 2),
        ];
        let want: Vec<Standing> = (0..60)
            .map(|d| {
                let c = chain(&kim, &links);
                standing(
                    &kim,
                    at(d) / 2,
                    &Facts {
                        vouchers: &vouchers,
                        chain: &c,
                        ..Facts::default()
                    },
                )
            })
            .collect();
        assert_eq!(want[10].status, Status::Withdrawn { since: at(5) }, "day 5");
        assert_eq!(
            want[15].status,
            Status::Withdrawn {
                since: at(7) + 3 * HOUR_MS
            },
            "day 7.5"
        );
        assert_eq!(want[18].level, Level::Reader, "day 9");
        for order in orders(&links) {
            let c = chain(&kim, &order);
            let got: Vec<Standing> = (0..60)
                .map(|d| {
                    standing(
                        &kim,
                        at(d) / 2,
                        &Facts {
                            vouchers: &vouchers,
                            chain: &c,
                            ..Facts::default()
                        },
                    )
                })
                .collect();
            assert_eq!(got, want);
        }
    }

    #[test]
    fn the_next_change_is_the_nearest_expiry_start_or_link() {
        let at = |day: i64| day * DAY_MS;
        let vouchers = kims(&[(1, 0), (2, 5)]);
        let chain = [leave(1, at(40), None)];
        let f = Facts {
            vouchers: &vouchers,
            chain: &chain,
            founding: Some((0, at(33))),
            ..Facts::default()
        };
        assert_eq!(next_change(at(1), &f), Some(at(5)));
        assert_eq!(next_change(at(5), &f), Some(at(30)));
        assert_eq!(next_change(at(30), &f), Some(at(33)));
        assert_eq!(next_change(at(34), &f), Some(at(35)));
        assert_eq!(next_change(at(35), &f), Some(at(40)));
        assert_eq!(next_change(at(40), &f), None);
    }

    /// Decision 28: a Writer whose standing lapses can't act as one, and is
    /// a Writer again when standing returns, with no new recognition. A
    /// resignation ends it for good.
    #[test]
    fn writer_comes_back_with_standing_and_ends_at_a_resignation() {
        let kim = key(KIM).public();
        let at = |day: i64| day * DAY_MS;
        // Vouchers on days 0 and 2 run out on day 30; two more on day 40.
        let vouchers = kims(&[(ALICE, 0), (BOB, 2), (ALICE, 40), (BOB, 41)]);
        let term = [WriterTerm::open(at(1))];
        let f = Facts {
            vouchers: &vouchers,
            writer: &term,
            ..Facts::default()
        };
        assert_eq!(standing(&kim, at(10), &f).level, Level::Writer);
        let s = standing(&kim, at(35), &f);
        assert_eq!(
            (s.level, s.status),
            (Level::Visitor, Status::Lapsed { at: at(30) })
        );
        assert_eq!(role(at(35), &f), Level::Writer);
        assert_eq!(standing(&kim, at(41), &f).level, Level::Writer);

        let term = [WriterTerm {
            until: Some(at(20)),
            ..WriterTerm::open(at(1))
        }];
        let f = Facts { writer: &term, ..f };
        assert_eq!(standing(&kim, at(19), &f).level, Level::Writer);
        assert_eq!(standing(&kim, at(20), &f).level, Level::Reader);
        assert_eq!(role(at(35), &f), Level::Reader);
        assert_eq!(standing(&kim, at(41), &f).level, Level::Reader);
        assert_eq!(next_change(at(10), &f), Some(at(20)));
    }

    /// The same numbers from the same seed, for the tests below that make
    /// their vouchers at random: a failure names its seed, and that seed
    /// makes the set again.
    struct Draw(u64);

    impl Draw {
        /// The next number below `n` (xorshift64*).
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) % n
        }

        fn one_in(&mut self, n: u64) -> bool {
            self.below(n) == 0
        }
    }

    /// 5 to 44 vouchers among `people`, the first `founders` of them with
    /// founding standing from day 100 for 30 days, signed over days 100 to
    /// 159, most in the order they were made. Their IDs are in no order of
    /// time. A founding member mostly
    /// signs on founding standing, also after it has run out. Anyone else
    /// mostly names 2 to 4 vouchers: usually ones for them, sometimes any,
    /// so some name vouchers for somebody else, later ones, ones in a
    /// period another holds, or their own. Some who never founded anything
    /// claim founding standing.
    fn drawn(draw: &mut Draw, people: u8, founders: u8) -> Held {
        let mut held = Held::default();
        for who in 1..=founders {
            held.found(who, 100);
        }
        let mut made: Vec<VoucherFacts> = Vec::new();
        let count = 5 + draw.below(40);
        let mut ids: Vec<u32> = (1..=count as u32).collect();
        for i in (1..ids.len()).rev() {
            ids.swap(i, draw.below(i as u64 + 1) as usize);
        }
        for (k, n) in ids.into_iter().enumerate() {
            // Half are a founding member's, so that chains start.
            let issuer = if founders > 0 && draw.one_in(2) {
                1 + draw.below(founders as u64) as u8
            } else {
                1 + draw.below(people as u64) as u8
            };
            let subject = 1 + (issuer + draw.below(people as u64 - 1) as u8) % people;
            // Mostly later than those made before it, so that what it
            // names is earlier; now and then at any time.
            let day = if draw.one_in(6) {
                draw.below(60)
            } else {
                k as u64 * 60 / count
            };
            let at = (100 + day) as i64 * DAY_MS + draw.below(DAY_MS as u64) as i64;
            let founding = if issuer <= founders {
                !draw.one_in(6)
            } else {
                draw.one_in(8)
            };
            let basis = if founding || made.len() < 2 {
                IssuerBasis::Founding
            } else {
                let theirs: Vec<ObjectId> = made
                    .iter()
                    .filter(|v| v.subject == key(issuer).public())
                    .map(|v| v.id)
                    .collect();
                let mut named = BTreeSet::new();
                while named.len() < 2 + draw.below(3) as usize {
                    if !theirs.is_empty() && !draw.one_in(5) {
                        named.insert(theirs[draw.below(theirs.len() as u64) as usize]);
                    } else {
                        named.insert(made[draw.below(made.len() as u64) as usize].id);
                    }
                    if named.len() == made.len() {
                        break;
                    }
                }
                by(&named.into_iter().collect::<Vec<_>>())
            };
            let v = VoucherFacts {
                id: id(n),
                issuer: key(issuer).public(),
                subject: key(subject).public(),
                published_ms: at,
                basis,
            };
            made.push(v.clone());
            held.add(v);
        }
        held
    }

    /// The rule a walk follows, written the plain way with nothing kept
    /// and no steps: a voucher is valid if its issuer had founding standing
    /// when it was signed and it says so, or if at least two issuers'
    /// vouchers among those it names were for its issuer, earlier, still
    /// running, admitted by their period, and valid by this same rule.
    fn valid_plainly(
        v: &VoucherFacts,
        held: &Held,
        admitted: &BTreeSet<ObjectId>,
        seen: &mut HashMap<ObjectId, bool>,
    ) -> bool {
        if let Some(valid) = seen.get(&v.id) {
            return *valid;
        }
        let valid = match &v.basis {
            IssuerBasis::Founding => held
                .founding
                .get(&v.issuer)
                .is_some_and(|(from, until)| *from <= v.published_ms && v.published_ms < *until),
            IssuerBasis::Vouchers { vouchers } => {
                let mut issuers = BTreeSet::new();
                for named in vouchers.iter().filter_map(|id| held.vouchers.get(id)) {
                    if named.subject == v.issuer
                        && named.published_ms < v.published_ms
                        && valid_at(named.published_ms, v.published_ms)
                        && admitted.contains(&named.id)
                        && valid_plainly(named, held, admitted, seen)
                    {
                        issuers.insert(named.issuer);
                    }
                }
                issuers.len() >= MIN_ISSUERS
            }
        };
        seen.insert(v.id, valid);
        valid
    }

    /// Property: over 2,000 sets of vouchers made at random, the walk gives
    /// every voucher the verdict the plain rule gives it, whether it walks
    /// each voucher in one step or in steps of 1 to 3 records, and whatever
    /// order the vouchers are walked in. Nothing is left waiting when every
    /// named voucher is held.
    #[test]
    fn a_walk_in_any_steps_and_order_gives_what_the_plain_rule_gives() {
        let (mut valid, mut refused) = (0, 0);
        for seed in 1..=2_000 {
            let mut draw = Draw(seed);
            let mut whole = drawn(&mut draw, 8, 2);
            let all: Vec<VoucherFacts> = whole.vouchers.values().cloned().collect();
            let admitted = admitted(&all);
            let mut seen = HashMap::new();

            // Another copy, walked in another order, a few records a step.
            let mut stepped = Held {
                vouchers: whole.vouchers.clone(),
                founding: whole.founding.clone(),
                kept: HashMap::new(),
            };
            let mut order: Vec<ObjectId> = all.iter().map(|v| v.id).collect();
            order.sort_unstable();
            let mut shuffled = order.clone();
            for i in (1..shuffled.len()).rev() {
                shuffled.swap(i, draw.below(i as u64 + 1) as usize);
            }
            for id in &shuffled {
                stepped.walk_in(*id, 1 + draw.below(3) as usize);
            }

            for id in &order {
                let v = &whole.vouchers[id].clone();
                let plain = valid_plainly(v, &whole, &admitted, &mut seen);
                let (at_once, _) = whole.walk_all(*id);
                let (in_steps, _) = stepped.walk_all(*id);
                for (how, verdict) in [("at once", &at_once), ("in steps", &in_steps)] {
                    match verdict {
                        Verdict::Valid => assert!(plain, "seed {seed}, {id}: valid {how}"),
                        Verdict::Refused(_) => assert!(!plain, "seed {seed}, {id}: refused {how}"),
                        Verdict::Waiting { missing } => {
                            panic!("seed {seed}, {id}: waiting {how} for {missing:?}")
                        }
                    }
                }
                if plain {
                    valid += 1;
                } else {
                    refused += 1;
                }
            }
        }
        println!("{valid} valid, {refused} refused");
        // The sets made both kinds, in number.
        assert!(
            valid > 10_000 && refused > 10_000,
            "{valid} valid, {refused} refused"
        );
    }

    /// Property (part 7's circle and Oscar, stage 5.6, as a rule): where
    /// nobody has founding standing, nothing anybody signs is valid.
    /// 2,000 sets among 6 people who vouch for each other on every kind of
    /// basis, false claims of founding among them.
    #[test]
    fn with_no_founding_member_no_voucher_is_ever_valid() {
        let mut walked = 0;
        for seed in 1..=2_000 {
            let mut draw = Draw(seed);
            let mut held = drawn(&mut draw, 6, 0);
            let ids: Vec<ObjectId> = held.vouchers.keys().copied().collect();
            for id in ids {
                let (verdict, _) = held.walk_in(id, 1 + draw.below(4) as usize);
                assert!(
                    matches!(verdict, Verdict::Refused(_)),
                    "seed {seed}, {id}: {verdict:?}"
                );
                walked += 1;
            }
        }
        println!("{walked} walked");
        assert!(walked > 40_000, "{walked}");
    }

    /// Property: a period's admitted voucher doesn't depend on the order
    /// the vouchers are read in, and is the lowest ID of each issuer,
    /// subject and period, one for each.
    #[test]
    fn what_a_period_admits_is_its_lowest_id_in_any_order() {
        let mut shared = 0;
        for seed in 1..=2_000 {
            let mut draw = Draw(seed);
            let held = drawn(&mut draw, 4, 1);
            let mut all: Vec<VoucherFacts> = held.vouchers.values().cloned().collect();
            all.sort_by_key(|v| v.id);
            let want = admitted(&all);
            for i in (1..all.len()).rev() {
                all.swap(i, draw.below(i as u64 + 1) as usize);
            }
            assert_eq!(admitted(&all), want, "seed {seed}");

            let mut groups: BTreeMap<(PublicKey, PublicKey, i64), Vec<ObjectId>> = BTreeMap::new();
            for v in &all {
                groups
                    .entry((v.issuer, v.subject, period(v.published_ms)))
                    .or_default()
                    .push(v.id);
            }
            assert_eq!(want.len(), groups.len(), "seed {seed}");
            for ids in groups.values() {
                assert!(want.contains(ids.iter().min().unwrap()), "seed {seed}");
                shared += usize::from(ids.len() > 1);
            }
        }
        println!("{shared} periods with more than one voucher");
        // Periods with more than one voucher did come up.
        assert!(shared > 1_000, "{shared}");
    }

    /// Property (part 8 of stage 5.6, as rules): over 3,000 people with
    /// vouchers, founding standing and a history of leaving and coming
    /// back made at random, read at 40 moments each.
    ///
    /// - **No early ends.** A member told she is one until a time stays one
    ///   up to it, unless she leaves.
    /// - **Leavers and rejoiners alike.** While she isn't withdrawn, whether
    ///   she is a member, and until when, is what it would be had she never
    ///   left. While she is withdrawn she is no member.
    /// - **Lapses come back.** Whoever isn't a member and hasn't left is one
    ///   again with vouchers from two issuers.
    /// - **The timer is right.** Her standing is the same from any moment
    ///   up to the next time [`next_change`] names, and for good if it
    ///   names none.
    #[test]
    fn standing_never_ends_early_and_leaving_changes_nothing_else() {
        let kim = key(KIM).public();
        let is_member = |s: &Standing| matches!(s.status, Status::Member { .. });
        let (mut members, mut withdrawn, mut lapsed, mut came_back) = (0, 0, 0, 0);
        for seed in 1..=3_000 {
            let mut draw = Draw(seed);
            let moment = |draw: &mut Draw| draw.below(150 * DAY_MS as u64) as i64;
            let vouchers: Vec<VoucherFacts> = (0..draw.below(9))
                .map(|n| VoucherFacts {
                    id: id(100 + n as u32),
                    issuer: key(1 + draw.below(5) as u8).public(),
                    subject: kim,
                    published_ms: moment(&mut draw),
                    basis: IssuerBasis::Founding,
                })
                .collect();
            let founding = draw.one_in(3).then(|| {
                let from = moment(&mut draw);
                (from, from + FOUNDING_MS)
            });
            // Leaving and coming back in turn, at times in order.
            let mut times: Vec<i64> = (0..draw.below(5)).map(|_| moment(&mut draw)).collect();
            times.sort_unstable();
            times.dedup();
            let chain: Vec<LinkFacts> = times
                .iter()
                .enumerate()
                .map(|(i, at)| {
                    let (n, before) = (500 + i as u32, i.checked_sub(1).map(|b| 500 + b as u32));
                    if i % 2 == 0 {
                        leave(n, *at, before)
                    } else {
                        rejoin(n, *at, before.expect("a withdrawal before it"))
                    }
                })
                .collect();
            let facts = Facts {
                founding,
                vouchers: &vouchers,
                chain: &chain,
                ..Facts::default()
            };
            let never_left = Facts {
                chain: &[],
                ..facts.clone()
            };

            for _ in 0..40 {
                let t = moment(&mut draw);
                let now = standing(&kim, t, &facts);
                let had_she_stayed = standing(&kim, t, &never_left);
                let left = withdrawn_since(&chain, t);

                // Leavers and rejoiners alike.
                match left {
                    Some(since) => {
                        assert_eq!(now.status, Status::Withdrawn { since }, "seed {seed}, {t}");
                        assert_eq!(now.level, Level::Visitor, "seed {seed}, {t}");
                        withdrawn += 1;
                    }
                    None => {
                        assert_eq!(
                            is_member(&now),
                            is_member(&had_she_stayed),
                            "seed {seed}, {t}"
                        );
                        if is_member(&now) {
                            assert_eq!(now.status, had_she_stayed.status, "seed {seed}, {t}");
                        }
                    }
                }

                // No early ends.
                if let Status::Member { valid_until } = now.status {
                    assert!(valid_until > t, "seed {seed}, {t}");
                    let later = t + draw.below((valid_until - t) as u64) as i64;
                    let leaves_between = chain
                        .iter()
                        .any(|l| t < l.published_ms && l.published_ms <= later);
                    if !leaves_between {
                        let then = standing(&kim, later, &facts);
                        assert!(
                            matches!(then.status, Status::Member { valid_until: until } if until >= valid_until),
                            "seed {seed}: a member at {t} until {valid_until}, at {later} {then:?}"
                        );
                    }
                    members += 1;
                }

                // Lapses come back.
                if left.is_none() && !is_member(&now) {
                    lapsed += 1;
                    let mut renewed = vouchers.clone();
                    for issuer in [6, 7] {
                        renewed.push(VoucherFacts {
                            id: id(900 + issuer as u32),
                            issuer: key(issuer).public(),
                            subject: kim,
                            published_ms: t,
                            basis: IssuerBasis::Founding,
                        });
                    }
                    let again = Facts {
                        vouchers: &renewed,
                        ..facts.clone()
                    };
                    assert_eq!(
                        standing(&kim, t, &again).status,
                        Status::Member {
                            valid_until: t + VOUCHER_VALID_MS
                        },
                        "seed {seed}, {t}"
                    );
                    came_back += 1;
                }

                // The timer.
                let between = match next_change(t, &facts) {
                    Some(next) => {
                        assert!(next > t, "seed {seed}, {t}");
                        t + draw.below((next - t) as u64) as i64
                    }
                    None => t + 400 * DAY_MS,
                };
                assert_eq!(
                    standing(&kim, between, &facts),
                    now,
                    "seed {seed}: from {t} to {between}, before the next change"
                );
            }
        }
        println!(
            "{members} members, {withdrawn} withdrawn, {lapsed} not members, {came_back} back"
        );
        assert!(members > 10_000 && withdrawn > 10_000 && came_back > 10_000);
    }
}
