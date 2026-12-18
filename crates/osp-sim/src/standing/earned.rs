//! Earned, recognized and propagated standing, judged by the harness
//! (`docs/testing/p12-standing.md`, "Words used here").
//!
//! - **Earned** comes from the signed records alone, with no node's view:
//!   the founding record the harness kept when it founded each community,
//!   and every voucher a node of the run signed, logged as `Evidence` just
//!   before its `VoucherSigned`. The rules of ADR 0048 §5.2 and §5.3 are
//!   applied here, written apart from the node's own derivation
//!   (`osp_proto::standing`), so a defect there can't hide its own
//!   failures: a voucher counts at `t` if its signature checks, it's dated
//!   at or before `t` and less than 30 days before, its issuer isn't its
//!   subject, its period admits it (the lowest ID of its issuer, subject and
//!   10-day period), and its issuer basis shows the issuer a member when
//!   they signed it, walked back to founding. An identity is a Reader at
//!   `t` with founding standing then, or vouchers counting then from 2
//!   distinct issuers.
//! - **Recognized** at a node is when that node's derived row for the
//!   identity turns to a member's (`StandingChanged`).
//! - **Propagated** to a node is the same, at a node that isn't the
//!   identity's own: a node can only recognize standing whose evidence it
//!   holds.
//!
//! Not judged here, since part 1 makes none: membership withdrawals and
//! reactivations (part 8), restrictions, and revoked signing keys.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use iroh::PublicKey;
use osp_node::community::{Logged, StandingEvent};
use osp_proto::{
    ObjectId, Payload, SignedObject,
    community::{CommunityBody, CommunityId},
    standing::IssuerBasis,
};

use super::{Happened, NodeInfo, is_member};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// ADR 0048's settings, as written there.
pub(super) const VALID_MS: i64 = 30 * DAY_MS;
const PERIOD_MS: i64 = 10 * DAY_MS;
const FOUNDING_MS: i64 = 30 * DAY_MS;
const STAGGER_DAYS: u64 = 15;
const ISSUERS: usize = 2;

/// A voucher, as its signed record says.
#[derive(Debug, Clone)]
pub struct Voucher {
    pub id: ObjectId,
    pub community: CommunityId,
    pub issuer: PublicKey,
    pub subject: PublicKey,
    pub published_ms: i64,
    pub basis: IssuerBasis,
    /// The signed record's bytes.
    pub bytes: usize,
}

/// A community's founding, as its signed record says.
#[derive(Debug, Clone)]
pub struct Founding {
    pub activation_ms: i64,
    pub members: BTreeSet<PublicKey>,
}

/// Why an identity is a Reader at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Founding,
    Vouchers,
    /// Both at once.
    Both,
}

impl By {
    pub fn vouchers(self) -> bool {
        matches!(self, By::Vouchers | By::Both)
    }
}

/// The rules applied to every signed record of the run.
#[derive(Debug, Default)]
pub struct Rules {
    pub foundings: HashMap<CommunityId, Founding>,
    pub vouchers: HashMap<ObjectId, Voucher>,
    /// Each community's vouchers for each subject.
    by_subject: HashMap<(CommunityId, PublicKey), Vec<ObjectId>>,
    /// The vouchers their period admits.
    admitted: BTreeSet<ObjectId>,
    /// Each voucher's issuer basis: held, or why not.
    basis: HashMap<ObjectId, Result<(), String>>,
    /// Records that didn't check out, and `VoucherSigned` events whose
    /// node's account differs from the record or has no record: each told
    /// as a line.
    pub problems: Vec<String>,
}

/// When founding standing ends for `identity`: activation plus 30 days plus
/// 0 to 14 whole days, from the first 8 bytes of `BLAKE3(community ID ‖
/// identity)`, big-endian (ADR 0048, "Founding standing").
pub fn founding_until(community: &CommunityId, identity: &PublicKey, activation_ms: i64) -> i64 {
    let mut h = blake3::Hasher::new();
    h.update(community.as_bytes());
    h.update(identity.as_bytes());
    let mut first = [0u8; 8];
    first.copy_from_slice(&h.finalize().as_bytes()[..8]);
    let stagger = u64::from_be_bytes(first) % STAGGER_DAYS;
    activation_ms + FOUNDING_MS + stagger as i64 * DAY_MS
}

fn parse_ms(s: &str) -> Option<i64> {
    osp_proto::parse_rfc3339_ms(s)
}

impl Rules {
    /// The rules over every founding record the harness kept and every
    /// voucher the nodes logged signing.
    pub fn new(nodes: &[NodeInfo], harness: &[Happened], events: &[Vec<Logged>]) -> Self {
        let mut r = Rules::default();
        for h in harness {
            let Happened::Founded {
                community, record, ..
            } = h
            else {
                continue;
            };
            let Some(obj) = record else {
                r.problems
                    .push(format!("{community}'s founding record wasn't kept"));
                continue;
            };
            match obj.verify() {
                Ok(Payload::Community(rec)) => match (&rec.body, parse_ms(&rec.published)) {
                    (CommunityBody::FixtureFounding(f), Some(at)) => {
                        r.foundings.insert(
                            CommunityId::of_founding(obj.id()),
                            Founding {
                                activation_ms: at,
                                members: f.members.iter().copied().collect(),
                            },
                        );
                    }
                    _ => r.problems.push(format!(
                        "{community}'s founding record isn't a dated fixture"
                    )),
                },
                Ok(_) => r
                    .problems
                    .push(format!("{community}'s founding record isn't a community's")),
                Err(e) => r
                    .problems
                    .push(format!("{community}'s founding record: {e:#}")),
            }
        }
        for (n, log) in events.iter().enumerate() {
            let name = &nodes[n].name;
            let mut objects: HashMap<ObjectId, &SignedObject> = HashMap::new();
            for l in log {
                match &l.event {
                    StandingEvent::Evidence { id, object } => {
                        objects.insert(*id, object);
                    }
                    StandingEvent::VoucherSigned {
                        id,
                        subject,
                        issuer_basis,
                        ..
                    } => match objects.get(id) {
                        None => r
                            .problems
                            .push(format!("{name} signed {} with no record logged", short(id))),
                        Some(obj) => match r.add(obj) {
                            Err(e) => r
                                .problems
                                .push(format!("{name}'s voucher {}: {e}", short(id))),
                            Ok(v) => {
                                if v.subject != *subject || v.basis != *issuer_basis {
                                    r.problems.push(format!(
                                        "{name}'s account of voucher {} differs from the record",
                                        short(id)
                                    ));
                                }
                                if nodes[n].identity != v.issuer.to_string() {
                                    r.problems.push(format!(
                                        "{name} logged signing voucher {}, signed by another identity",
                                        short(id)
                                    ));
                                }
                            }
                        },
                    },
                    _ => {}
                }
            }
        }
        r.admit();
        let ids: Vec<ObjectId> = r.vouchers.keys().copied().collect();
        for id in ids {
            let _ = r.basis_of(&id, &mut BTreeSet::new());
        }
        r
    }

    /// Takes in a signed voucher, checked; returns its facts.
    fn add(&mut self, obj: &SignedObject) -> Result<Voucher, String> {
        let id = obj.id();
        if let Some(v) = self.vouchers.get(&id) {
            return Ok(v.clone());
        }
        let Payload::Community(rec) = obj.verify().map_err(|e| format!("{e:#}"))? else {
            return Err("not a community record".into());
        };
        let CommunityBody::MembershipVoucher(body) = &rec.body else {
            return Err("not a voucher".into());
        };
        let community = rec.community.ok_or("no community")?;
        let published_ms = parse_ms(&rec.published).ok_or("its date can't be read")?;
        let v = Voucher {
            id,
            community,
            issuer: rec.actor,
            subject: body.subject,
            published_ms,
            basis: body.issuer_basis.clone(),
            bytes: obj.payload_bytes().len(),
        };
        self.by_subject
            .entry((community, v.subject))
            .or_default()
            .push(id);
        self.vouchers.insert(id, v.clone());
        Ok(v)
    }

    /// For each community, issuer, subject and period, the lowest ID.
    fn admit(&mut self) {
        let mut lowest: BTreeMap<(CommunityId, PublicKey, PublicKey, i64), ObjectId> =
            BTreeMap::new();
        for v in self.vouchers.values() {
            let key = (
                v.community,
                v.issuer,
                v.subject,
                v.published_ms.div_euclid(PERIOD_MS),
            );
            let e = lowest.entry(key).or_insert(v.id);
            *e = (*e).min(v.id);
        }
        self.admitted = lowest.into_values().collect();
    }

    /// Founding standing, `[from, until)`, if `identity` is a founding
    /// member of `community`.
    pub fn founding(&self, community: &CommunityId, identity: &PublicKey) -> Option<(i64, i64)> {
        let f = self.foundings.get(community)?;
        f.members.contains(identity).then(|| {
            (
                f.activation_ms,
                founding_until(community, identity, f.activation_ms),
            )
        })
    }

    /// Whether voucher `id`'s issuer basis holds, walked back to founding.
    /// Each voucher a basis names is for the issuer, admitted, dated
    /// strictly earlier and valid at the outer voucher's date, and itself
    /// holds; those that aren't are passed over, and the basis holds once 2
    /// distinct issuers' do.
    fn basis_of(&mut self, id: &ObjectId, walking: &mut BTreeSet<ObjectId>) -> Result<(), String> {
        if let Some(done) = self.basis.get(id) {
            return done.clone();
        }
        let Some(v) = self.vouchers.get(id).cloned() else {
            return Err("not a voucher signed in the run".into());
        };
        if !walking.insert(*id) {
            return Err("its basis reaches itself".into());
        }
        let verdict = match &v.basis {
            IssuerBasis::Founding => match self.founding(&v.community, &v.issuer) {
                Some((from, until)) if from <= v.published_ms && v.published_ms < until => Ok(()),
                _ => Err("its issuer had no founding standing then".into()),
            },
            IssuerBasis::Vouchers { vouchers } => {
                let mut issuers = BTreeSet::new();
                for b in vouchers {
                    let Some(bv) = self.vouchers.get(b).cloned() else {
                        continue;
                    };
                    let fits = bv.community == v.community
                        && bv.subject == v.issuer
                        && bv.issuer != bv.subject
                        && bv.published_ms < v.published_ms
                        && v.published_ms < bv.published_ms + VALID_MS
                        && self.admitted.contains(b);
                    if fits && self.basis_of(b, walking).is_ok() {
                        issuers.insert(bv.issuer);
                    }
                }
                if issuers.len() >= ISSUERS {
                    Ok(())
                } else {
                    Err("its basis doesn't show its issuer a member then".into())
                }
            }
        };
        walking.remove(id);
        self.basis.insert(*id, verdict.clone());
        verdict
    }

    /// Whether voucher `v` counts at `t`.
    pub fn counts(&self, v: &Voucher, t: i64) -> bool {
        v.published_ms <= t
            && t < v.published_ms + VALID_MS
            && v.issuer != v.subject
            && self.admitted.contains(&v.id)
            && self.basis.get(&v.id).is_some_and(Result::is_ok)
    }

    /// The vouchers for `identity` in `community`.
    fn for_subject(&self, community: &CommunityId, identity: &PublicKey) -> Vec<&Voucher> {
        self.by_subject
            .get(&(*community, *identity))
            .map(|ids| ids.iter().filter_map(|id| self.vouchers.get(id)).collect())
            .unwrap_or_default()
    }

    /// Whether `identity` is a Reader in `community` at `t`, and by what.
    pub fn reader_at(&self, community: &CommunityId, identity: &PublicKey, t: i64) -> Option<By> {
        let founding = self
            .founding(community, identity)
            .is_some_and(|(from, until)| from <= t && t < until);
        let issuers: BTreeSet<PublicKey> = self
            .for_subject(community, identity)
            .into_iter()
            .filter(|v| self.counts(v, t))
            .map(|v| v.issuer)
            .collect();
        match (founding, issuers.len() >= ISSUERS) {
            (true, true) => Some(By::Both),
            (true, false) => Some(By::Founding),
            (false, true) => Some(By::Vouchers),
            (false, false) => None,
        }
    }

    /// The times `identity` is a Reader in `community`, as `[from, to)`
    /// intervals, in order. Every standing ends unless renewed, so each
    /// ends at a voucher's expiry or founding's end; `i64::MAX` would mark
    /// one that didn't, and never should.
    pub fn intervals(&self, community: &CommunityId, identity: &PublicKey) -> Vec<(i64, i64)> {
        let mut points: BTreeSet<i64> = BTreeSet::new();
        if let Some((from, until)) = self.founding(community, identity) {
            points.insert(from);
            points.insert(until);
        }
        for v in self.for_subject(community, identity) {
            points.insert(v.published_ms);
            points.insert(v.published_ms + VALID_MS);
        }
        let mut out: Vec<(i64, i64)> = Vec::new();
        let mut open: Option<i64> = None;
        for &t in &points {
            let reader = self.reader_at(community, identity, t).is_some();
            match (reader, open) {
                (true, None) => open = Some(t),
                (false, Some(from)) => {
                    out.push((from, t));
                    open = None;
                }
                _ => {}
            }
        }
        if let Some(from) = open {
            out.push((from, i64::MAX));
        }
        out
    }

    /// When `identity` first earned standing in `community` by vouchers.
    pub fn earned_by_vouchers(&self, community: &CommunityId, identity: &PublicKey) -> Option<i64> {
        let mut points: Vec<i64> = self
            .for_subject(community, identity)
            .iter()
            .map(|v| v.published_ms)
            .collect();
        points.sort_unstable();
        points.into_iter().find(|&t| {
            self.reader_at(community, identity, t)
                .is_some_and(By::vouchers)
        })
    }

    /// The vouchers whose basis doesn't hold, with why.
    pub fn refused(&self) -> Vec<(&Voucher, &str)> {
        let mut out: Vec<(&Voucher, &str)> = self
            .basis
            .iter()
            .filter_map(|(id, b)| Some((self.vouchers.get(id)?, b.as_ref().err()?.as_str())))
            .collect();
        out.sort_by_key(|(v, _)| (v.published_ms, v.id));
        out
    }

    /// Vouchers their period doesn't admit.
    pub fn not_admitted(&self) -> usize {
        self.vouchers.len() - self.admitted.len()
    }
}

fn short(id: &ObjectId) -> String {
    id.to_string().chars().take(10).collect()
}

/// One node's rows: (community, identity) → [(at, member)].
type Rows = HashMap<(CommunityId, String), Vec<(i64, bool)>>;

/// What each node derived, from its `StandingChanged` events: for each
/// community and identity, the times its row turned to a member's or from
/// one, in order.
#[derive(Debug, Default)]
pub struct Views {
    pub changes: Vec<Rows>,
}

impl Views {
    pub fn new(events: &[Vec<Logged>]) -> Self {
        let changes = events
            .iter()
            .map(|log| {
                let mut m = Rows::new();
                for l in log {
                    if let StandingEvent::StandingChanged {
                        community,
                        identity,
                        after,
                        at_ms,
                        ..
                    } = &l.event
                    {
                        let member = after.as_deref().is_some_and(is_member);
                        let row = m.entry((*community, identity.clone())).or_default();
                        if row.last().map(|(_, was)| *was) != Some(member) {
                            row.push((*at_ms, member));
                        }
                    }
                }
                m
            })
            .collect();
        Self { changes }
    }

    fn row(&self, node: usize, community: &CommunityId, identity: &str) -> &[(i64, bool)] {
        self.changes[node]
            .get(&(*community, identity.to_string()))
            .map_or(&[], Vec::as_slice)
    }

    /// Whether `node` recognized `identity` as a member at `t`.
    pub fn member_at(&self, node: usize, community: &CommunityId, identity: &str, t: i64) -> bool {
        self.row(node, community, identity)
            .iter()
            .take_while(|(at, _)| *at <= t)
            .last()
            .is_some_and(|(_, m)| *m)
    }

    /// The first time at or after `from` that `node` recognized `identity`
    /// as a member.
    pub fn recognized_from(
        &self,
        node: usize,
        community: &CommunityId,
        identity: &str,
        from: i64,
    ) -> Option<i64> {
        if self.member_at(node, community, identity, from) {
            return Some(from);
        }
        self.row(node, community, identity)
            .iter()
            .find(|(at, m)| *at >= from && *m)
            .map(|(at, _)| *at)
    }

    /// Every time a node turned an identity's row to a member's: node,
    /// community, identity, when.
    pub fn turned_member(&self) -> Vec<(usize, CommunityId, String, i64)> {
        let mut out = Vec::new();
        for (n, m) in self.changes.iter().enumerate() {
            for ((c, id), row) in m {
                for (at, member) in row {
                    if *member {
                        out.push((n, *c, id.clone(), *at));
                    }
                }
            }
        }
        out.sort_by_key(|a| (a.3, a.0));
        out
    }
}

#[cfg(test)]
mod tests {
    use osp_proto::{
        community::{CommunityRecord, FixtureFounding},
        standing::{MembershipVoucher, POLICY},
    };

    use super::*;

    const T0: i64 = 20_000 * DAY_MS;

    fn key(byte: u8) -> osp_proto::SecretKey {
        osp_proto::SecretKey::from_bytes(&[byte; 32])
    }

    fn sign(
        by: u8,
        published_ms: i64,
        community: Option<CommunityId>,
        body: CommunityBody,
    ) -> SignedObject {
        let k = key(by);
        let record = CommunityRecord {
            actor: k.public(),
            published: osp_proto::rfc3339_from_ms(published_ms as u64),
            community,
            body,
        };
        SignedObject::sign(&k, &Payload::Community(record)).unwrap()
    }

    /// Founders 1, 2 and 3; returns the founding record.
    fn founding() -> SignedObject {
        sign(
            1,
            T0,
            None,
            CommunityBody::FixtureFounding(FixtureFounding {
                name: "Gardeners".into(),
                members: [1, 2, 3].map(|b| key(b).public()).to_vec(),
                founders: Vec::new(),
                writers: Vec::new(),
                restricted: Vec::new(),
                rules: String::new(),
            }),
        )
    }

    fn voucher(c: CommunityId, by: u8, subject: u8, at: i64, basis: IssuerBasis) -> SignedObject {
        sign(
            by,
            at,
            Some(c),
            CommunityBody::MembershipVoucher(MembershipVoucher {
                subject: key(subject).public(),
                renews: None,
                issuer_basis: basis,
                policy: POLICY,
            }),
        )
    }

    fn nodes() -> Vec<NodeInfo> {
        (1..=5)
            .map(|b| NodeInfo {
                name: format!("n{b}"),
                community: "Gardeners".into(),
                identity: key(b).public().to_string(),
                media: key(b + 100).public().to_string(),
                founder: b <= 3,
                joined_ms: T0,
                unbound: false,
                household: Vec::new(),
            })
            .collect()
    }

    /// The rules over `signed`: (signer byte, voucher), each logged by
    /// its signer's node as `Evidence` then `VoucherSigned`.
    fn rules(signed: &[(u8, SignedObject)]) -> (Rules, CommunityId) {
        let f = founding();
        let c = CommunityId::of_founding(f.id());
        let harness = vec![Happened::Founded {
            community: "Gardeners".into(),
            id: c.to_string(),
            by: "n1".into(),
            founders: Vec::new(),
            record: Some(f),
            at_ms: T0,
        }];
        let mut events = vec![Vec::new(); 5];
        for (by, obj) in signed {
            let Ok(Payload::Community(rec)) = obj.verify() else {
                panic!()
            };
            let CommunityBody::MembershipVoucher(v) = rec.body else {
                panic!()
            };
            let log: &mut Vec<Logged> = &mut events[usize::from(*by) - 1];
            let seq = log.len() as u64;
            log.push(Logged {
                seq,
                event: StandingEvent::Evidence {
                    id: obj.id(),
                    object: obj.clone(),
                },
            });
            log.push(Logged {
                seq: seq + 1,
                event: StandingEvent::VoucherSigned {
                    community: c,
                    id: obj.id(),
                    subject: v.subject,
                    renews: None,
                    issuer_basis: v.issuer_basis,
                    at_ms: 0,
                },
            });
        }
        (Rules::new(&nodes(), &harness, &events), c)
    }

    #[test]
    fn two_founders_vouching_make_a_newcomer_a_reader_until_the_second_expiry() {
        let c0 = CommunityId::of_founding(founding().id());
        let a = voucher(c0, 1, 4, T0 + 3 * DAY_MS, IssuerBasis::Founding);
        let b = voucher(c0, 2, 4, T0 + 5 * DAY_MS, IssuerBasis::Founding);
        let (r, c) = rules(&[(1, a), (2, b)]);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        let kim = key(4).public();
        assert_eq!(r.earned_by_vouchers(&c, &kim), Some(T0 + 5 * DAY_MS));
        assert_eq!(
            r.intervals(&c, &kim),
            [(T0 + 5 * DAY_MS, T0 + 33 * DAY_MS)],
            "ends when the first of the two expires"
        );
        assert_eq!(r.reader_at(&c, &kim, T0 + 4 * DAY_MS), None);
    }

    #[test]
    fn a_basis_must_show_its_issuer_a_member_when_they_signed() {
        let c = CommunityId::of_founding(founding().id());
        // Kim (4) is vouched for by founders 1 and 2, then vouches for Jim
        // (5) on that basis, and Jim also gets one from founder 3.
        let a = voucher(c, 1, 4, T0 + DAY_MS, IssuerBasis::Founding);
        let b = voucher(c, 2, 4, T0 + 2 * DAY_MS, IssuerBasis::Founding);
        let basis = IssuerBasis::Vouchers {
            vouchers: vec![a.id(), b.id()],
        };
        let k = voucher(c, 4, 5, T0 + 3 * DAY_MS, basis.clone());
        let f = voucher(c, 3, 5, T0 + 3 * DAY_MS, IssuerBasis::Founding);
        // Kim signs again past her vouchers' 30 days, on the same basis:
        // refused.
        let late = voucher(c, 4, 1, T0 + 32 * DAY_MS, basis);
        // A newcomer can't claim founding.
        let fake = voucher(c, 5, 2, T0 + 4 * DAY_MS, IssuerBasis::Founding);
        let (r, c) = rules(&[
            (1, a),
            (2, b),
            (4, k.clone()),
            (3, f),
            (4, late.clone()),
            (5, fake.clone()),
        ]);
        let jim = key(5).public();
        assert_eq!(r.earned_by_vouchers(&c, &jim), Some(T0 + 3 * DAY_MS));
        let refused: Vec<ObjectId> = r.refused().iter().map(|(v, _)| v.id).collect();
        assert_eq!(refused.len(), 2);
        assert!(refused.contains(&late.id()) && refused.contains(&fake.id()));
        assert!(r.counts(&r.vouchers[&k.id()], T0 + 3 * DAY_MS));
    }

    #[test]
    fn one_voucher_a_period_and_never_one_issuer_twice() {
        let c = CommunityId::of_founding(founding().id());
        // Founder 1 signs Kim two in one period; only one counts, and one
        // issuer's two don't make two issuers.
        let a = voucher(c, 1, 4, T0 + DAY_MS, IssuerBasis::Founding);
        let b = voucher(c, 1, 4, T0 + 2 * DAY_MS, IssuerBasis::Founding);
        let (r, c) = rules(&[(1, a.clone()), (1, b.clone())]);
        assert_eq!(r.not_admitted(), 1);
        assert_eq!(r.earned_by_vouchers(&c, &key(4).public()), None);
        let lower = a.id().min(b.id());
        assert!(r.counts(&r.vouchers[&lower], T0 + 3 * DAY_MS));
    }

    #[test]
    fn founding_standing_lasts_30_to_44_days() {
        let (r, c) = rules(&[]);
        for b in 1..=3 {
            let id = key(b).public();
            let (from, until) = r.founding(&c, &id).unwrap();
            assert_eq!(from, T0);
            assert!((30..=44).contains(&((until - from) / DAY_MS)));
            assert_eq!(until, osp_proto::standing::founding_until(&c, &id, T0));
            assert_eq!(r.intervals(&c, &id), [(from, until)]);
        }
        assert_eq!(r.founding(&c, &key(4).public()), None);
    }

    #[test]
    fn a_node_logging_another_identitys_voucher_or_no_record_is_a_problem() {
        let c = CommunityId::of_founding(founding().id());
        let a = voucher(c, 1, 4, T0 + DAY_MS, IssuerBasis::Founding);
        // Logged by node 2, though 1 signed it.
        let (r, _) = rules(&[(2, a)]);
        assert_eq!(r.problems.len(), 1, "{:?}", r.problems);
        assert!(r.problems[0].contains("another identity"));
    }

    #[test]
    fn views_follow_each_nodes_rows() {
        let c = CommunityId::from_bytes([7; 32]);
        let changed = |at, after: Option<&str>| Logged {
            seq: 0,
            event: StandingEvent::StandingChanged {
                community: c,
                identity: "kim".into(),
                before: None,
                after: after.map(String::from),
                at_ms: at,
            },
        };
        let v = Views::new(&[vec![
            changed(10, Some("visitor never 0 - 0 -")),
            changed(20, Some("reader member 99 - 0 99")),
            changed(30, Some("reader lapsed 30 - 0 -")),
        ]]);
        assert!(!v.member_at(0, &c, "kim", 15));
        assert!(v.member_at(0, &c, "kim", 25));
        assert!(!v.member_at(0, &c, "kim", 30));
        assert_eq!(v.recognized_from(0, &c, "kim", 12), Some(20));
        assert_eq!(v.recognized_from(0, &c, "kim", 22), Some(22));
        assert_eq!(v.recognized_from(0, &c, "kim", 31), None);
        assert_eq!(v.turned_member(), [(0, c, "kim".to_string(), 20)]);
    }
}
