//! Governance revisions (ADR 0050 §7.1).
//!
//! A community's governance is a chain of revisions, each linked to the one
//! before and back to the founding record. A revision binds, by ID, every
//! record it rests on: the proposal, the approvals counted, the candidate's
//! acceptance. [`CertifiedState::apply`] decides whether a revision is valid
//! against the certified state below it, reading **nothing else**: not the
//! clock, not what else a node has heard. Two honest nodes holding the same
//! certified history reach the same verdict, and so does anyone checking the
//! history years later (ADR 0050, the maintainer's review B).
//!
//! The one check that reads a node's own clock, the window on a fresh
//! revision's `as_of`, belongs to live certifiers (7.2) and isn't here.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail, ensure};
use iroh_base::PublicKey;
use serde::{Deserialize, Serialize};

use crate::community::{CommunityBody, CommunityId, CommunityRecord};
use crate::object::ObjectId;

/// The longest an approval or acceptance can last: 14 days from signing,
/// the signer free to choose less (ADR 0050, choice 9).
pub const MAX_CONSENT_MS: i64 = 14 * 24 * 60 * 60 * 1000;

/// The smallest roster that can certify (ADR 0050, choice 2): 3 of 4 with
/// one member away. Below it, only revisions adding members are certified
/// (limited governance), and none of those exist until 7.3.
pub const MIN_ROSTER: usize = 4;

/// Most changes one proposal makes.
pub const MAX_PROPOSAL_CHANGES: usize = 16;
/// Most entries one revision includes.
pub const MAX_REVISION_ENTRIES: usize = 64;
/// Most approvals one entry binds: one per founder, and founder seats are
/// few.
pub const MAX_BOUND_APPROVALS: usize = 64;
/// Size limit of a revision record, like a founding record's.
pub const MAX_REVISION_BYTES: usize = 64 * 1024;

/// A revision, named by height and ID. Height 0 is the founding record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionRef {
    pub height: u64,
    pub id: ObjectId,
}

/// One change a proposal asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Change {
    /// Make a Writer a moderator (ADR 0050 §7.4): two-thirds of the
    /// founders approve, and the candidate accepts.
    PromoteModerator { candidate: PublicKey },
}

/// What a change changes. A revision changes each slot at most once, and a
/// proposal is stale if its slot changed after its base.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    ModeratorRole(PublicKey),
}

/// How two changes to the same slot relate (ADR 0050, choice 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflict {
    /// Every change to the slot has the same outcome: two proposals to
    /// promote Kim are one promotion.
    Duplicate,
    /// Changes to the slot can disagree, such as two texts for one rule.
    /// Needs a certified political procedure that holds only that item,
    /// which no stage has built yet, so no change may declare this.
    Contradicts,
}

impl Change {
    pub fn slot(&self) -> Slot {
        match self {
            Change::PromoteModerator { candidate } => Slot::ModeratorRole(*candidate),
        }
    }

    /// How this change conflicts with another in its slot. A change that
    /// can contradict can't be enabled until its resolution procedure
    /// exists (ADR 0050 §7.1); a test fails if one is.
    pub fn conflict(&self) -> Conflict {
        match self {
            Change::PromoteModerator { .. } => Conflict::Duplicate,
        }
    }
}

/// A proposed change to a community's governance, against the revision it
/// was written for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    pub base: RevisionRef,
    pub changes: Vec<Change>,
}

/// A founder's named approval of exactly one proposal, until a date.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Approval {
    pub proposal: ObjectId,
    /// RFC 3339. At most 14 days after `published`.
    pub until: String,
}

/// The consent of the person a change names, until a date.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Acceptance {
    pub proposal: ObjectId,
    /// RFC 3339. At most 14 days after `published`.
    pub until: String,
}

/// Its author takes back an approval or acceptance of theirs before it's
/// used. Not a validity rule, since a node may not have it yet: honest
/// proposers leave the change out (ADR 0050 §7.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WithdrawalOfConsent {
    pub consent: ObjectId,
}

/// A moderator resigns the appointment made by one certified revision, so
/// it can't be replayed against a later appointment (ADR 0050 §7.4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resignation {
    pub appointment: ObjectId,
}

/// What a revision includes, binding the exact records each rests on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case")]
pub enum Entry {
    Proposal {
        proposal: ObjectId,
        /// Exactly the approvals counted.
        approvals: Vec<ObjectId>,
        /// The acceptance, where a change needs one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        acceptance: Option<ObjectId>,
        /// Further records a change's rule reads, such as a Writer
        /// recognition (stage 5). None yet.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        evidence: Vec<ObjectId>,
    },
    Resignation {
        resignation: ObjectId,
    },
}

impl Entry {
    /// Every record this entry binds.
    pub fn bound(&self) -> Vec<ObjectId> {
        match self {
            Entry::Proposal {
                proposal,
                approvals,
                acceptance,
                evidence,
            } => std::iter::once(*proposal)
                .chain(approvals.iter().copied())
                .chain(acceptance.iter().copied())
                .chain(evidence.iter().copied())
                .collect(),
            Entry::Resignation { resignation } => vec![*resignation],
        }
    }
}

/// A governance revision: what the roster certifies (ADR 0050 §7.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    pub height: u64,
    /// Revision `height − 1`, or the founding record at height 1.
    pub previous: ObjectId,
    /// RFC 3339: the time this revision is judged at, consent and standing
    /// included.
    pub as_of: String,
    pub entries: Vec<Entry>,
}

impl Revision {
    /// Every record this revision binds, each once, in order.
    pub fn bound(&self) -> Vec<ObjectId> {
        let mut seen = BTreeSet::new();
        self.entries
            .iter()
            .flat_map(Entry::bound)
            .filter(|id| seen.insert(*id))
            .collect()
    }
}

pub(crate) fn parse_time(s: &str, what: &str) -> Result<i64> {
    crate::parse_rfc3339_ms(s).with_context(|| format!("{what} isn't an RFC 3339 time: {s:?}"))
}

/// Field checks for the governance kinds that need only the record itself.
pub(crate) fn check_body(body: &CommunityBody, published: &str) -> Result<()> {
    match body {
        CommunityBody::Proposal(p) => {
            ensure!(
                !p.changes.is_empty() && p.changes.len() <= MAX_PROPOSAL_CHANGES,
                "a proposal makes 1 to {MAX_PROPOSAL_CHANGES} changes"
            );
            let slots: BTreeSet<Slot> = p.changes.iter().map(Change::slot).collect();
            ensure!(
                slots.len() == p.changes.len(),
                "a proposal changes each slot once"
            );
            // One candidate's consent per proposal, so its one acceptance is
            // never in doubt.
            ensure!(
                p.changes.len() == 1
                    || !p
                        .changes
                        .iter()
                        .any(|c| matches!(c, Change::PromoteModerator { .. })),
                "a promotion is a proposal of its own"
            );
        }
        CommunityBody::Approval(Approval { until, .. })
        | CommunityBody::Acceptance(Acceptance { until, .. }) => {
            let signed = parse_time(published, "`published`")?;
            let until = parse_time(until, "`until`")?;
            ensure!(
                until >= signed && until - signed <= MAX_CONSENT_MS,
                "consent lasts at most 14 days from signing"
            );
        }
        CommunityBody::Revision(r) => {
            ensure!(r.height >= 1, "a revision's height is at least 1");
            parse_time(&r.as_of, "`as_of`")?;
            ensure!(
                !r.entries.is_empty() && r.entries.len() <= MAX_REVISION_ENTRIES,
                "a revision includes 1 to {MAX_REVISION_ENTRIES} entries"
            );
            for e in &r.entries {
                if let Entry::Proposal {
                    approvals,
                    evidence,
                    ..
                } = e
                {
                    ensure!(
                        approvals.len() <= MAX_BOUND_APPROVALS,
                        "an entry binds at most {MAX_BOUND_APPROVALS} approvals"
                    );
                    // Writer recognitions and vouchers come with stage 5.
                    ensure!(evidence.is_empty(), "no kind of evidence exists yet");
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// A roster member's certified membership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RosterEntry {
    /// When the membership ends unless refreshed (ADR 0050 §7.3), in Unix
    /// ms. `None` for a test-only community's members, who don't expire.
    pub valid_until: Option<i64>,
}

impl RosterEntry {
    pub fn valid_at(&self, ms: i64) -> bool {
        self.valid_until.is_none_or(|until| until > ms)
    }
}

/// A community's governance as its certified revisions leave it: founding
/// record plus revisions 1 to `height`, applied in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertifiedState {
    pub community: CommunityId,
    /// The ID at each height, the founding record's at 0.
    pub chain: Vec<ObjectId>,
    /// `as_of` of the latest revision, or `None` at height 0.
    pub as_of_ms: Option<i64>,
    pub founders: BTreeSet<PublicKey>,
    /// Writers, from the fixture until stage 5's recognitions.
    pub writers: BTreeSet<PublicKey>,
    /// Each moderator, with the revision that appointed them.
    pub moderators: BTreeMap<PublicKey, ObjectId>,
    pub roster: BTreeMap<PublicKey, RosterEntry>,
    /// The height each slot last changed at.
    pub changed: BTreeMap<Slot, u64>,
}

impl CertifiedState {
    /// The state a test-only community's founding record gives: its members
    /// are the roster, with no expiry, and its founders and writers as
    /// listed.
    #[cfg(feature = "community-fixtures")]
    pub fn of_fixture(
        founding: ObjectId,
        fixture: &crate::community::FixtureFounding,
    ) -> CertifiedState {
        CertifiedState {
            community: CommunityId::of_founding(founding),
            chain: vec![founding],
            as_of_ms: None,
            founders: fixture.founders.iter().copied().collect(),
            writers: fixture.writers.iter().copied().collect(),
            moderators: BTreeMap::new(),
            roster: fixture
                .members
                .iter()
                .map(|m| (*m, RosterEntry { valid_until: None }))
                .collect(),
            changed: BTreeMap::new(),
        }
    }

    /// The latest certified height.
    pub fn height(&self) -> u64 {
        self.chain.len() as u64 - 1
    }

    /// The latest revision's ID, or the founding record's.
    pub fn latest(&self) -> ObjectId {
        *self
            .chain
            .last()
            .expect("a chain starts at the founding record")
    }

    /// Whether `who` holds a roster entry valid at `ms`: their standing
    /// hasn't lapsed.
    fn standing_at(&self, who: &PublicKey, ms: i64) -> bool {
        self.roster.get(who).is_some_and(|e| e.valid_at(ms))
    }

    /// Approvals needed: `ceil(2F/3)` of the filled founder seats, lapsed
    /// founders included (ADR 0050, choice 7).
    pub fn approvals_needed(&self) -> usize {
        (2 * self.founders.len()).div_ceil(3)
    }

    /// Checks `revision` (whose ID is `id`) against this state and returns
    /// the state it certifies, reading only this state, the revision and the
    /// records it binds. `bound` must hold every bound record, each already
    /// checked by its signature and fields, under its own ID.
    pub fn apply(
        &self,
        id: ObjectId,
        revision: &Revision,
        bound: &BTreeMap<ObjectId, CommunityRecord>,
    ) -> Result<CertifiedState> {
        ensure!(
            revision.height == self.height() + 1,
            "revision {} comes after height {}",
            revision.height,
            self.height()
        );
        ensure!(
            revision.previous == self.latest(),
            "revision {} doesn't follow the certified revision {}",
            revision.height,
            self.height()
        );
        let as_of = parse_time(&revision.as_of, "`as_of`")?;
        if let Some(before) = self.as_of_ms {
            ensure!(
                as_of >= before,
                "`as_of` is earlier than the previous revision's"
            );
        }
        // Limited governance: below the smallest roster, only joins (7.3).
        ensure!(
            self.roster.len() >= MIN_ROSTER,
            "the roster has {} members, under {MIN_ROSTER}: only joins can be certified",
            self.roster.len()
        );

        let record = |rid: &ObjectId| -> Result<&CommunityRecord> {
            let r = bound
                .get(rid)
                .with_context(|| format!("bound record {rid} is missing"))?;
            ensure!(
                r.community == Some(self.community),
                "bound record {rid} is in another community"
            );
            Ok(r)
        };

        let mut next = self.clone();
        let mut slots = BTreeSet::new();
        for entry in &revision.entries {
            match entry {
                Entry::Proposal {
                    proposal,
                    approvals,
                    acceptance,
                    evidence,
                } => {
                    ensure!(evidence.is_empty(), "no kind of evidence exists yet");
                    let p = record(proposal)?;
                    let CommunityBody::Proposal(prop) = &p.body else {
                        bail!("{proposal} isn't a proposal");
                    };
                    // Founders don't change until stage 8's elections, so
                    // the founders at the base are today's.
                    ensure!(
                        self.founders.contains(&p.actor),
                        "{proposal} wasn't proposed by a founder"
                    );
                    ensure!(
                        prop.base.height <= self.height()
                            && self.chain[prop.base.height as usize] == prop.base.id,
                        "{proposal}'s base isn't in the certified chain"
                    );
                    for change in &prop.changes {
                        let slot = change.slot();
                        ensure!(
                            change.conflict() == Conflict::Duplicate,
                            "a change that can contradict needs a resolution procedure"
                        );
                        ensure!(slots.insert(slot), "the revision changes one slot twice");
                        ensure!(
                            self.changed
                                .get(&slot)
                                .is_none_or(|h| *h <= prop.base.height),
                            "{proposal} is stale: its slot changed after its base"
                        );
                    }

                    let mut approvers = BTreeSet::new();
                    for a in approvals {
                        let r = record(a)?;
                        let CommunityBody::Approval(ap) = &r.body else {
                            bail!("{a} isn't an approval");
                        };
                        ensure!(ap.proposal == *proposal, "{a} approves another proposal");
                        ensure!(
                            parse_time(&ap.until, "`until`")? >= as_of,
                            "{a} ran out before `as_of`"
                        );
                        ensure!(self.founders.contains(&r.actor), "{a} isn't by a founder");
                        ensure!(
                            self.standing_at(&r.actor, as_of),
                            "{a} is by a founder whose standing has lapsed"
                        );
                        ensure!(approvers.insert(r.actor), "two approvals by one founder");
                    }
                    ensure!(
                        approvers.len() >= self.approvals_needed(),
                        "{proposal} has {} approvals of {} needed",
                        approvers.len(),
                        self.approvals_needed()
                    );

                    for change in &prop.changes {
                        match change {
                            Change::PromoteModerator { candidate } => {
                                let acc = acceptance
                                    .as_ref()
                                    .context("a promotion needs the candidate's acceptance")?;
                                let r = record(acc)?;
                                let CommunityBody::Acceptance(ac) = &r.body else {
                                    bail!("{acc} isn't an acceptance");
                                };
                                ensure!(
                                    ac.proposal == *proposal && r.actor == *candidate,
                                    "{acc} isn't the candidate's acceptance of {proposal}"
                                );
                                ensure!(
                                    parse_time(&ac.until, "`until`")? >= as_of,
                                    "{acc} ran out before `as_of`"
                                );
                                ensure!(
                                    self.writers.contains(candidate),
                                    "the candidate isn't a Writer"
                                );
                                ensure!(
                                    !self.moderators.contains_key(candidate),
                                    "the candidate is already a moderator"
                                );
                                ensure!(
                                    self.standing_at(candidate, as_of),
                                    "the candidate's standing has lapsed"
                                );
                                next.moderators.insert(*candidate, id);
                            }
                        }
                        next.changed.insert(change.slot(), revision.height);
                    }
                    // Every kind of change so far needs an acceptance, so
                    // there's no case of one bound where none is needed yet.
                }
                Entry::Resignation { resignation } => {
                    let r = record(resignation)?;
                    let CommunityBody::Resignation(res) = &r.body else {
                        bail!("{resignation} isn't a resignation");
                    };
                    ensure!(
                        self.moderators.get(&r.actor) == Some(&res.appointment),
                        "{resignation} doesn't name its author's current appointment"
                    );
                    let slot = Slot::ModeratorRole(r.actor);
                    ensure!(slots.insert(slot), "the revision changes one slot twice");
                    next.moderators.remove(&r.actor);
                    next.changed.insert(slot, revision.height);
                }
            }
        }

        next.chain.push(id);
        next.as_of_ms = Some(as_of);
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SecretKey;
    use crate::object::SignedObject;
    use crate::types::Payload;

    const DAY: i64 = 24 * 60 * 60 * 1000;
    const T0: i64 = 1_800_000_000_000;

    fn at(ms: i64) -> String {
        crate::rfc3339_from_ms(ms as u64)
    }

    fn key(n: u8) -> SecretKey {
        SecretKey::from_bytes(&[n; 32])
    }

    fn record(
        actor: &SecretKey,
        community: CommunityId,
        published: i64,
        body: CommunityBody,
    ) -> CommunityRecord {
        CommunityRecord {
            actor: actor.public(),
            published: at(published),
            community: Some(community),
            body,
        }
    }

    fn id_of(r: &CommunityRecord) -> ObjectId {
        ObjectId::of(&serde_json::to_vec(&Payload::Community(r.clone())).unwrap())
    }

    #[test]
    fn every_kind_round_trips_signed() {
        let alice = key(1);
        let c = CommunityId::from_bytes([9; 32]);
        let p = ObjectId::from_bytes([7; 32]);
        let bodies = [
            CommunityBody::Proposal(Proposal {
                base: RevisionRef {
                    height: 0,
                    id: c.founding(),
                },
                changes: vec![Change::PromoteModerator {
                    candidate: key(2).public(),
                }],
            }),
            CommunityBody::Approval(Approval {
                proposal: p,
                until: at(T0 + DAY),
            }),
            CommunityBody::Acceptance(Acceptance {
                proposal: p,
                until: at(T0 + DAY),
            }),
            CommunityBody::WithdrawalOfConsent(WithdrawalOfConsent { consent: p }),
            CommunityBody::Resignation(Resignation { appointment: p }),
            CommunityBody::Revision(Revision {
                height: 1,
                previous: c.founding(),
                as_of: at(T0),
                entries: vec![Entry::Resignation { resignation: p }],
            }),
        ];
        for body in bodies {
            let r = record(&alice, c, T0, body);
            let signed = SignedObject::sign(&alice, &Payload::Community(r.clone())).unwrap();
            assert_eq!(signed.verify().unwrap(), Payload::Community(r));
        }
    }

    #[test]
    fn consent_lasts_at_most_14_days_from_signing() {
        let c = CommunityId::from_bytes([9; 32]);
        let p = ObjectId::from_bytes([7; 32]);
        let check = |until: i64| {
            record(
                &key(1),
                c,
                T0,
                CommunityBody::Approval(Approval {
                    proposal: p,
                    until: at(until),
                }),
            )
            .check_limits()
        };
        assert!(check(T0 + 14 * DAY).is_ok());
        assert!(check(T0 + DAY).is_ok(), "the signer may choose less");
        assert!(check(T0 + 14 * DAY + 1).is_err());
        assert!(check(T0 - 1).is_err(), "it can't end before it's signed");
        let acc = record(
            &key(1),
            c,
            T0,
            CommunityBody::Acceptance(Acceptance {
                proposal: p,
                until: at(T0 + 15 * DAY),
            }),
        );
        assert!(acc.check_limits().is_err());
    }

    #[test]
    fn a_proposal_changes_each_slot_once_and_promotes_one_candidate() {
        let c = CommunityId::from_bytes([9; 32]);
        let base = RevisionRef {
            height: 0,
            id: c.founding(),
        };
        let promote = |n: u8| Change::PromoteModerator {
            candidate: key(n).public(),
        };
        let check = |changes: Vec<Change>| {
            record(
                &key(1),
                c,
                T0,
                CommunityBody::Proposal(Proposal { base, changes }),
            )
            .check_limits()
        };
        assert!(check(vec![promote(2)]).is_ok());
        assert!(check(vec![]).is_err());
        assert!(check(vec![promote(2), promote(2)]).is_err());
        assert!(check(vec![promote(2), promote(3)]).is_err());
    }

    #[test]
    fn no_change_can_contradict_until_its_procedure_exists() {
        // ADR 0050, choice 8: list every kind of change here as it's added.
        let every_change = [Change::PromoteModerator {
            candidate: key(2).public(),
        }];
        for change in every_change {
            assert_eq!(change.conflict(), Conflict::Duplicate, "{change:?}");
        }
    }

    #[test]
    fn a_revision_depends_on_the_one_before_and_all_it_binds() {
        let c = CommunityId::from_bytes([9; 32]);
        let [prev, p, a1, a2, acc, res] =
            [1u8, 2, 3, 4, 5, 6].map(|n| ObjectId::from_bytes([n; 32]));
        let r = record(
            &key(1),
            c,
            T0,
            CommunityBody::Revision(Revision {
                height: 2,
                previous: prev,
                as_of: at(T0),
                entries: vec![
                    Entry::Proposal {
                        proposal: p,
                        approvals: vec![a1, a2],
                        acceptance: Some(acc),
                        evidence: vec![],
                    },
                    Entry::Resignation { resignation: res },
                ],
            }),
        );
        assert_eq!(
            r.dependencies(),
            vec![c.founding(), prev, p, a1, a2, acc, res]
        );
        assert_eq!(r.body.max_bytes(), MAX_REVISION_BYTES);
    }

    #[cfg(feature = "community-fixtures")]
    mod fixture {
        use super::*;
        use crate::community::FixtureFounding;

        /// Alice, Bob and Carol found; Kim and Dave are members; Kim and
        /// Dave are Writers.
        struct World {
            founding: ObjectId,
            state: CertifiedState,
            bound: BTreeMap<ObjectId, CommunityRecord>,
        }

        const ALICE: u8 = 1;
        const BOB: u8 = 2;
        const CAROL: u8 = 3;
        const KIM: u8 = 4;
        const DAVE: u8 = 5;
        const MALLORY: u8 = 6;

        fn world() -> World {
            let pk = |n: u8| key(n).public();
            let fixture = FixtureFounding {
                name: "Gardeners".into(),
                members: vec![pk(ALICE), pk(BOB), pk(CAROL), pk(KIM), pk(DAVE)],
                founders: vec![pk(ALICE), pk(BOB), pk(CAROL)],
                writers: vec![pk(KIM), pk(DAVE)],
                restricted: Vec::new(),
                rules: String::new(),
            };
            let founding = CommunityRecord {
                actor: pk(ALICE),
                published: at(T0),
                community: None,
                body: CommunityBody::FixtureFounding(fixture.clone()),
            };
            assert!(founding.check_limits().is_ok());
            let founding = id_of(&founding);
            World {
                founding,
                state: CertifiedState::of_fixture(founding, &fixture),
                bound: BTreeMap::new(),
            }
        }

        impl World {
            fn community(&self) -> CommunityId {
                CommunityId::of_founding(self.founding)
            }

            fn add(&mut self, who: u8, published: i64, body: CommunityBody) -> ObjectId {
                let r = record(&key(who), self.community(), published, body);
                r.check_limits().unwrap();
                let id = id_of(&r);
                self.bound.insert(id, r);
                id
            }

            fn propose(&mut self, by: u8, candidate: u8) -> ObjectId {
                let base = RevisionRef {
                    height: self.state.height(),
                    id: self.state.latest(),
                };
                self.add(
                    by,
                    T0,
                    CommunityBody::Proposal(Proposal {
                        base,
                        changes: vec![Change::PromoteModerator {
                            candidate: key(candidate).public(),
                        }],
                    }),
                )
            }

            fn approve(&mut self, by: u8, proposal: ObjectId, until: i64) -> ObjectId {
                self.add(
                    by,
                    T0,
                    CommunityBody::Approval(Approval {
                        proposal,
                        until: at(until),
                    }),
                )
            }

            fn accept(&mut self, by: u8, proposal: ObjectId, until: i64) -> ObjectId {
                self.add(
                    by,
                    T0,
                    CommunityBody::Acceptance(Acceptance {
                        proposal,
                        until: at(until),
                    }),
                )
            }

            fn revision(&self, as_of: i64, entries: Vec<Entry>) -> (ObjectId, Revision) {
                let rev = Revision {
                    height: self.state.height() + 1,
                    previous: self.state.latest(),
                    as_of: at(as_of),
                    entries,
                };
                let id = id_of(&record(
                    &key(ALICE),
                    self.community(),
                    as_of,
                    CommunityBody::Revision(rev.clone()),
                ));
                (id, rev)
            }

            fn apply(&self, as_of: i64, entries: Vec<Entry>) -> Result<(ObjectId, CertifiedState)> {
                let (id, rev) = self.revision(as_of, entries);
                Ok((id, self.state.apply(id, &rev, &self.bound)?))
            }

            fn certify(&mut self, as_of: i64, entries: Vec<Entry>) -> ObjectId {
                let (id, next) = self.apply(as_of, entries).unwrap();
                self.state = next;
                id
            }

            /// A promotion of `candidate` with these founders' approvals
            /// and the candidate's acceptance, all lasting a week.
            fn promotion(&mut self, candidate: u8, approvers: &[u8]) -> Entry {
                let p = self.propose(approvers[0], candidate);
                let approvals = approvers
                    .iter()
                    .map(|a| self.approve(*a, p, T0 + 7 * DAY))
                    .collect();
                let acceptance = Some(self.accept(candidate, p, T0 + 7 * DAY));
                Entry::Proposal {
                    proposal: p,
                    approvals,
                    acceptance,
                    evidence: vec![],
                }
            }
        }

        fn err(r: Result<(ObjectId, CertifiedState)>) -> String {
            r.map(|_| ()).unwrap_err().to_string()
        }

        #[test]
        fn two_of_three_founders_promote_a_writer_who_accepts() {
            let mut w = world();
            assert_eq!(w.state.approvals_needed(), 2);
            let entry = w.promotion(KIM, &[ALICE, BOB]);
            let id = w.certify(T0 + DAY, vec![entry]);
            assert_eq!(w.state.height(), 1);
            assert_eq!(w.state.moderators.get(&key(KIM).public()), Some(&id));
        }

        #[test]
        fn one_founder_isnt_enough() {
            let mut w = world();
            let entry = w.promotion(KIM, &[ALICE]);
            assert!(err(w.apply(T0 + DAY, vec![entry])).contains("1 approvals of 2"));
        }

        #[test]
        fn approvals_count_once_each_and_only_from_founders() {
            let mut w = world();
            let p = w.propose(ALICE, KIM);
            let a = w.approve(ALICE, p, T0 + 7 * DAY);
            let a_again = w.add(
                ALICE,
                T0 + 1,
                CommunityBody::Approval(Approval {
                    proposal: p,
                    until: at(T0 + 6 * DAY),
                }),
            );
            let m = w.approve(MALLORY, p, T0 + 7 * DAY);
            let acc = Some(w.accept(KIM, p, T0 + 7 * DAY));
            let twice = Entry::Proposal {
                proposal: p,
                approvals: vec![a, a_again],
                acceptance: acc,
                evidence: vec![],
            };
            assert!(err(w.apply(T0 + DAY, vec![twice])).contains("two approvals by one founder"));
            let stranger = Entry::Proposal {
                proposal: p,
                approvals: vec![a, m],
                acceptance: acc,
                evidence: vec![],
            };
            assert!(err(w.apply(T0 + DAY, vec![stranger])).contains("isn't by a founder"));
        }

        #[test]
        fn the_candidate_must_be_a_writer_and_must_accept() {
            let mut w = world();
            // Carol is a founder but not a Writer.
            let entry = w.promotion(CAROL, &[ALICE, BOB]);
            assert!(err(w.apply(T0 + DAY, vec![entry])).contains("isn't a Writer"));

            let p = w.propose(ALICE, KIM);
            let approvals = vec![
                w.approve(ALICE, p, T0 + 7 * DAY),
                w.approve(BOB, p, T0 + 7 * DAY),
            ];
            let none = Entry::Proposal {
                proposal: p,
                approvals: approvals.clone(),
                acceptance: None,
                evidence: vec![],
            };
            assert!(err(w.apply(T0 + DAY, vec![none])).contains("acceptance"));
            let daves = Some(w.accept(DAVE, p, T0 + 7 * DAY));
            let wrong = Entry::Proposal {
                proposal: p,
                approvals,
                acceptance: daves,
                evidence: vec![],
            };
            assert!(
                err(w.apply(T0 + DAY, vec![wrong])).contains("isn't the candidate's acceptance")
            );
        }

        #[test]
        fn consent_is_judged_at_as_of_never_later() {
            let mut w = world();
            let entry = w.promotion(KIM, &[ALICE, BOB]);
            // Within every `until` (a week): valid, whenever it's checked.
            // A quorum locked on this revision through a split that outlasts
            // the week still finishes it, because nothing here reads the
            // clock (ADR 0050, acceptance).
            assert!(w.apply(T0 + 7 * DAY, vec![entry.clone()]).is_ok());
            // A fresh revision binding the same consent after it ran out.
            assert!(err(w.apply(T0 + 7 * DAY + 1, vec![entry])).contains("ran out"));
        }

        #[test]
        fn a_lapsed_founder_fills_a_seat_but_cant_approve() {
            let mut w = world();
            w.state
                .roster
                .get_mut(&key(CAROL).public())
                .unwrap()
                .valid_until = Some(T0);
            assert_eq!(w.state.approvals_needed(), 2, "Carol's seat still counts");
            let entry = w.promotion(KIM, &[ALICE, CAROL]);
            assert!(err(w.apply(T0 + DAY, vec![entry])).contains("lapsed"));
            let entry = w.promotion(KIM, &[ALICE, BOB]);
            assert!(w.apply(T0 + DAY, vec![entry]).is_ok());
        }

        #[test]
        fn a_slot_changes_once_a_revision_and_a_duplicate_applies_once() {
            let mut w = world();
            let one = w.promotion(KIM, &[ALICE, BOB]);
            let two = w.promotion(KIM, &[BOB, CAROL]);
            assert!(
                err(w.apply(T0 + DAY, vec![one.clone(), two.clone()])).contains("one slot twice")
            );
            w.certify(T0 + DAY, vec![one]);
            // Written before the promotion, the duplicate is stale; written
            // after, it's already satisfied. Either way it never applies twice.
            assert!(err(w.apply(T0 + 2 * DAY, vec![two])).contains("stale"));
            let three = w.promotion(KIM, &[BOB, CAROL]);
            assert!(err(w.apply(T0 + 2 * DAY, vec![three])).contains("already a moderator"));
        }

        #[test]
        fn a_resignation_ends_only_the_appointment_it_names() {
            let mut w = world();
            let entry = w.promotion(KIM, &[ALICE, BOB]);
            let first = w.certify(T0 + DAY, vec![entry]);
            let res = w.add(
                KIM,
                T0 + DAY,
                CommunityBody::Resignation(Resignation { appointment: first }),
            );
            w.certify(T0 + 2 * DAY, vec![Entry::Resignation { resignation: res }]);
            assert!(w.state.moderators.is_empty());

            // Promoted again, she accepts; the old resignation does nothing.
            let entry = w.promotion(KIM, &[ALICE, BOB]);
            let second = w.certify(T0 + 3 * DAY, vec![entry]);
            assert_ne!(first, second);
            let replay = err(w.apply(T0 + 4 * DAY, vec![Entry::Resignation { resignation: res }]));
            assert!(replay.contains("current appointment"), "{replay}");
            // Only she can resign her appointment.
            let forged = w.add(
                MALLORY,
                T0 + 3 * DAY,
                CommunityBody::Resignation(Resignation {
                    appointment: second,
                }),
            );
            assert!(
                w.apply(
                    T0 + 4 * DAY,
                    vec![Entry::Resignation {
                        resignation: forged
                    }]
                )
                .is_err()
            );
        }

        #[test]
        fn a_proposal_is_stale_once_its_slot_changes_after_its_base() {
            let mut w = world();
            // Written at height 0, then Kim is promoted at 1 and resigns at 2.
            let old = w.promotion(KIM, &[ALICE, BOB]);
            let fresh = w.promotion(KIM, &[ALICE, BOB]);
            let first = w.certify(T0 + DAY, vec![fresh]);
            let res = w.add(
                KIM,
                T0 + DAY,
                CommunityBody::Resignation(Resignation { appointment: first }),
            );
            w.certify(T0 + 2 * DAY, vec![Entry::Resignation { resignation: res }]);
            assert!(err(w.apply(T0 + 3 * DAY, vec![old])).contains("stale"));
            // Written against height 2, it goes in.
            let current = w.promotion(KIM, &[ALICE, BOB]);
            assert!(w.apply(T0 + 3 * DAY, vec![current]).is_ok());
        }

        #[test]
        fn a_revision_follows_the_certified_chain() {
            let mut w = world();
            let entry = w.promotion(KIM, &[ALICE, BOB]);
            let (id, mut rev) = w.revision(T0 + DAY, vec![entry.clone()]);
            rev.previous = ObjectId::from_bytes([1; 32]);
            assert!(w.state.apply(id, &rev, &w.bound).is_err());
            let (id, mut rev) = w.revision(T0 + DAY, vec![entry.clone()]);
            rev.height = 2;
            assert!(w.state.apply(id, &rev, &w.bound).is_err());
            w.certify(T0 + DAY, vec![entry]);
            // `as_of` never goes back.
            let entry = w.promotion(DAVE, &[ALICE, BOB]);
            assert!(err(w.apply(T0, vec![entry])).contains("earlier"));
        }

        #[test]
        fn a_base_outside_the_chain_or_a_record_from_elsewhere_is_refused() {
            let mut w = world();
            let p = w.add(
                ALICE,
                T0,
                CommunityBody::Proposal(Proposal {
                    base: RevisionRef {
                        height: 0,
                        id: ObjectId::from_bytes([1; 32]),
                    },
                    changes: vec![Change::PromoteModerator {
                        candidate: key(KIM).public(),
                    }],
                }),
            );
            let approvals = vec![w.approve(ALICE, p, T0 + DAY), w.approve(BOB, p, T0 + DAY)];
            let acceptance = Some(w.accept(KIM, p, T0 + DAY));
            let entry = Entry::Proposal {
                proposal: p,
                approvals,
                acceptance,
                evidence: vec![],
            };
            assert!(err(w.apply(T0 + 1, vec![entry])).contains("base"));

            let mut entry = w.promotion(KIM, &[ALICE, BOB]);
            if let Entry::Proposal { approvals, .. } = &mut entry {
                let other = record(
                    &key(CAROL),
                    CommunityId::from_bytes([8; 32]),
                    T0,
                    CommunityBody::Approval(Approval {
                        proposal: ObjectId::from_bytes([2; 32]),
                        until: at(T0 + DAY),
                    }),
                );
                let oid = id_of(&other);
                w.bound.insert(oid, other);
                approvals.push(oid);
            }
            assert!(err(w.apply(T0 + 1, vec![entry])).contains("another community"));
        }

        #[test]
        fn a_missing_bound_record_stops_the_check() {
            let mut w = world();
            let entry = w.promotion(KIM, &[ALICE, BOB]);
            let Entry::Proposal {
                acceptance: Some(acc),
                ..
            } = &entry
            else {
                unreachable!()
            };
            w.bound.remove(acc);
            assert!(err(w.apply(T0 + DAY, vec![entry])).contains("missing"));
        }

        #[test]
        fn a_roster_under_four_certifies_nothing_but_joins() {
            let mut w = world();
            w.state.roster.remove(&key(DAVE).public());
            w.state.roster.remove(&key(CAROL).public());
            let entry = w.promotion(KIM, &[ALICE, BOB]);
            assert!(err(w.apply(T0 + DAY, vec![entry])).contains("only joins"));
        }

        #[test]
        fn a_fixtures_founders_and_writers_are_among_its_members() {
            let fixture = |founders: Vec<PublicKey>, writers: Vec<PublicKey>| {
                CommunityRecord {
                    actor: key(ALICE).public(),
                    published: at(T0),
                    community: None,
                    body: CommunityBody::FixtureFounding(FixtureFounding {
                        name: "Gardeners".into(),
                        members: vec![key(ALICE).public(), key(BOB).public()],
                        founders,
                        writers,
                        restricted: Vec::new(),
                        rules: String::new(),
                    }),
                }
                .check_limits()
            };
            assert!(fixture(vec![key(ALICE).public()], vec![key(BOB).public()]).is_ok());
            assert!(fixture(vec![key(KIM).public()], vec![]).is_err());
            assert!(fixture(vec![], vec![key(KIM).public()]).is_err());
            assert!(fixture(vec![key(ALICE).public(), key(ALICE).public()], vec![]).is_err());
        }
    }
}
