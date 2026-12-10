//! ADR 0051's exploratory variants (accepted for exploration, 2026-12-08):
//! what Kim's node investigates, what it copies and what it lets go, kept
//! apart. Each variant is a sim setting (`SimSettings::scarcity`); the
//! default, A, is the rule as built (ADR 0047 §4.4, amended 2026-12-07),
//! and the maintainer chooses the final rule from the exploratory runs.
//!
//! **The four states** (B to E). For each file it lacks, the node counts
//! the copies confirmed in the last 7 days whose peers aren't out of reach
//! lately, the fresh claims of peers not confirmed, and the peers heard
//! from, yes or no, in the last 2 hours (`db::scarcity::Known`). Confirmed
//! at the target: *enough*. Confirmed and claimed together at the target:
//! *to investigate*. Short, with at least 8 peers heard from, or every
//! ready peer if fewer: *to copy*. Otherwise *unknown*.
//!
//! **Eligible to copy:** a file to copy, or one put off for 24 hours of the
//! node online (`db::scarcity`'s deferral clocks), or under variant E an
//! unknown file posted in the last day with a known holder ready. Only an
//! eligible file with a known holder ready may take room or cause a copy to
//! be let go. Those eligible for a day or more come first, the longest
//! first; then the fewest confirmed, then the fewest claims, at random
//! among equals. Claims set priority, never eligibility.
//!
//! **Checks** (C to E): files to investigate first, the closest to scarce
//! first; then confirmations expiring within a day of files that would fall
//! under the target, with at least 4 of a round's 16 kept for them; then
//! the rest. A confirmed claim is due again only within a day of expiring.
//! Both allowances count a rolling 24 hours: the node's 600, and 2 checks a
//! file, or 3 for a file to investigate under D.
//!
//! Letting a copy go is unchanged in every variant.

use std::{
    collections::{HashMap, HashSet},
    fmt,
    str::FromStr,
};

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};

use crate::{
    community_copies::CommunityDecision,
    community_diag::ScarcityCount,
    db::{
        carriers::DAY_MS,
        community_copies::{CHECKS_PER_FILE_A_DAY, CONFIRMED_FOR_MS, File},
        scarcity::{Clock, ClosedWhy, DueClaim, EligibleWhy, FileState, Known},
    },
    node::Core,
};

/// Peers heard from before few claims mean a file is to copy (ADR 0051,
/// choice 2): this many, or every ready peer if fewer.
pub(crate) const HEARD_FROM: usize = 8;
/// An eligible file waits no longer than this, in the node's online time,
/// before claims stop ordering it.
pub(crate) const AGED_AFTER_MS: i64 = DAY_MS;
/// Variant E copies an unknown file posted this recently.
pub(crate) const EARLY_WITHIN_MS: i64 = DAY_MS;
/// Of a round's checks, kept for expiring confirmations while any are due.
pub(crate) const EXPIRING_RESERVED: usize = 4;
/// Checks of a file to investigate in any 24 hours under variant D.
pub(crate) const INVESTIGATE_CHECKS: i64 = 3;

/// Which of ADR 0051's variants the node runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Scarcity {
    /// As built: ADR 0047 §4.4, amended 2026-12-07.
    #[default]
    A,
    /// The four states and the deferral, counting a confirmation now,
    /// fetching only from known holders, room only for eligible files with
    /// one, unresolved files asked about first.
    B,
    /// B, with the checks where they change a decision and a rolling 24
    /// hours, 2 checks a file.
    C,
    /// C, with 3 checks in 24 hours for a file to investigate.
    D,
    /// C with early copying.
    E,
    /// D with early copying.
    De,
}

impl Scarcity {
    pub const ALL: [Self; 6] = [Self::A, Self::B, Self::C, Self::D, Self::E, Self::De];

    /// The four states and what comes with them (B to E).
    pub(crate) fn states(self) -> bool {
        self != Self::A
    }

    /// The checks reallocated, on rolling allowances (C to E).
    pub(crate) fn checks_reallocated(self) -> bool {
        !matches!(self, Self::A | Self::B)
    }

    /// Checks of a file in any 24 hours, or a UTC day under A and B.
    pub(crate) fn file_allowance(self, investigate: bool) -> i64 {
        if investigate && matches!(self, Self::D | Self::De) {
            INVESTIGATE_CHECKS
        } else {
            CHECKS_PER_FILE_A_DAY
        }
    }

    /// Early copying (E).
    pub(crate) fn early(self) -> bool {
        matches!(self, Self::E | Self::De)
    }
}

impl fmt::Display for Scarcity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::A => "a",
            Self::B => "b",
            Self::C => "c",
            Self::D => "d",
            Self::E => "e",
            Self::De => "de",
        })
    }
}

impl FromStr for Scarcity {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|v| v.to_string() == s.to_ascii_lowercase())
            .ok_or_else(|| anyhow::anyhow!("no scarcity variant {s:?}: a, b, c, d, e or de"))
    }
}

/// Why a file was planned to be fetched, recorded with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FetchWhy {
    /// Variant A: under the target.
    Scarce,
    /// Eligible: to copy, or its deferral ended.
    Eligible,
    /// Eligible for 24 hours of the node online or more.
    Aged,
    /// Unknown, posted in the last day, a known holder ready (variant E).
    Early,
    /// Ordinary distribution (ADR 0047, amended 2026-12-10): a post
    /// published lately, fetched as its record arrives.
    New,
    /// The owner opened it.
    Opened,
    /// A newcomer's first fill found few peers hold it; `claimed` is how
    /// many of those asked said they do.
    Fill,
}

/// A file the node lacks, as it stands this round.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Lacked {
    pub known: Known,
    pub state: FileState,
    pub clock: Option<Clock>,
}

impl Lacked {
    fn eligible(&self) -> bool {
        self.clock.is_some_and(|c| c.eligible_ms.is_some())
    }

    /// Whether variant E would copy it early at `now`.
    fn early(&self, now: i64) -> bool {
        self.state == FileState::Unknown
            && self.known.holder
            && self
                .known
                .posted_ms
                .is_some_and(|t| t >= now - EARLY_WITHIN_MS)
    }

    /// Unresolved: unknown, to investigate, or eligible with no known holder
    /// ready. Asked about first in `have`.
    fn unresolved(&self) -> bool {
        matches!(self.state, FileState::Unknown | FileState::Investigate)
            || (self.eligible() && !self.known.holder && !self.known.stored)
    }
}

/// A file the node lacks, as `osp-sim` reads it at one moment without
/// moving anything on: what the node knows of it, its state by ADR 0051's
/// rules, and its deferral (variants B to E keep one; A none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LackedSeen {
    pub blob: BlobHash,
    /// Copies confirmed elsewhere, less peers out of reach lately; fresh
    /// claims of peers not confirmed.
    pub confirmed: usize,
    pub claimed: usize,
    /// A known holder is ready, or the file is on disk already: what an
    /// eligible file needs to take room.
    pub holder: bool,
    pub state: FileState,
    /// Eligible to copy; and eligible for a day of the node online or more,
    /// so it takes room before any file eligible since.
    pub eligible: bool,
    pub aged: bool,
}

/// A file planned to be fetched, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub file: File,
    pub why: FetchWhy,
    pub claimed: usize,
}

/// The state of `k` with `target` copies aimed for and `ready` peers ready
/// (ADR 0051, "Three questions, kept apart").
pub(crate) fn state_of(k: &Known, target: usize, ready: usize) -> FileState {
    if k.confirmed >= target {
        FileState::Enough
    } else if k.confirmed + k.claimed >= target {
        FileState::Investigate
    } else if ready > 0 && k.heard >= ready.min(HEARD_FROM) {
        FileState::Copy
    } else {
        FileState::Unknown
    }
}

/// The files of `lacked` that may take room, in the order they take it, at
/// online time `online` and `now`: eligible ones, and under `early` the
/// unknown ones variant E copies, each with a known holder ready or on disk
/// already. Those eligible for `AGED_AFTER_MS` or more first, the longest
/// first; then the fewest confirmed, the fewest claims, at random.
pub(crate) fn order_eligible(lacked: &[Lacked], online: i64, now: i64, early: bool) -> Vec<Wanted> {
    let mut aged = Vec::new();
    let mut rest = Vec::new();
    for l in crate::community::shuffled(lacked.to_vec()) {
        if !(l.known.holder || l.known.stored) {
            continue;
        }
        let wanted = |why| Wanted {
            file: File {
                blob: l.known.blob,
                size: l.known.size,
                copies: l.known.confirmed,
            },
            why,
            claimed: l.known.claimed,
        };
        match l.clock.and_then(|c| c.eligible_ms) {
            Some(at) if at + AGED_AFTER_MS <= online => aged.push((at, wanted(FetchWhy::Aged))),
            Some(_) => rest.push(wanted(FetchWhy::Eligible)),
            None if early && l.early(now) => rest.push(wanted(FetchWhy::Early)),
            None => {}
        }
    }
    aged.sort_by_key(|(at, _)| *at);
    rest.sort_by_key(|w| (w.file.copies, w.claimed));
    aged.into_iter().map(|(_, w)| w).chain(rest).collect()
}

/// What a check is for (variants C to E).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckGroup {
    /// A claim of a file to investigate.
    Investigate,
    /// A confirmation expiring within a day, of a file that would fall
    /// under the target without it.
    Expiring,
    /// Anything else due.
    Other,
}

/// A check to make, what it's for, and its file's allowance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Check {
    pub blob: BlobHash,
    pub size: u64,
    pub peer: EndpointId,
    pub group: Option<CheckGroup>,
    pub allowance: i64,
}

/// Orders `due` for checking at `now` (variants C to E): files to
/// investigate, `investigate` with their confirmed and claimed together,
/// the closest to scarce first, claims never confirmed before ones
/// confirmed earlier; then expiring confirmations of files that would fall
/// under `target`, the soonest first, at least `EXPIRING_RESERVED` of them
/// first while any are due; then the rest, the fewest confirmed first. A
/// file gets no more checks than its allowance leaves, `used` of it gone.
/// At most `limit`.
pub(crate) fn order_checks(
    due: Vec<DueClaim>,
    investigate: &HashMap<BlobHash, usize>,
    used: &HashMap<BlobHash, i64>,
    allowance: impl Fn(bool) -> i64,
    target: usize,
    now: i64,
    limit: usize,
) -> Vec<Check> {
    let expiring_since = now - CONFIRMED_FOR_MS;
    let mut groups: [Vec<DueClaim>; 3] = Default::default();
    for d in crate::community::shuffled(due) {
        let expiring = d.confirmed_ms.is_some_and(|t| t >= expiring_since);
        if investigate.contains_key(&d.blob) {
            groups[0].push(d);
        } else if expiring && d.file_confirmed.saturating_sub(d.file_expiring) < target {
            groups[1].push(d);
        } else {
            groups[2].push(d);
        }
    }
    let [mut inv, mut exp, mut other] = groups;
    inv.sort_by_key(|d| (investigate[&d.blob], d.confirmed_ms.is_some()));
    exp.sort_by_key(|d| d.confirmed_ms);
    other.sort_by_key(|d| (d.file_confirmed, d.confirmed_ms.is_some()));
    let reserved = exp.len().min(EXPIRING_RESERVED);
    let rest_of_exp = exp.split_off(reserved);
    let order = exp
        .into_iter()
        .map(|d| (d, CheckGroup::Expiring))
        .chain(inv.into_iter().map(|d| (d, CheckGroup::Investigate)))
        .chain(rest_of_exp.into_iter().map(|d| (d, CheckGroup::Expiring)))
        .chain(other.into_iter().map(|d| (d, CheckGroup::Other)));
    let mut left: HashMap<BlobHash, i64> = HashMap::new();
    let mut out = Vec::new();
    for (d, group) in order {
        if out.len() == limit {
            break;
        }
        let each = allowance(investigate.contains_key(&d.blob));
        let l = left
            .entry(d.blob)
            .or_insert_with(|| each - used.get(&d.blob).copied().unwrap_or(0));
        if *l <= 0 {
            continue;
        }
        *l -= 1;
        out.push(Check {
            blob: d.blob,
            size: d.size,
            peer: d.peer,
            group: Some(group),
            allowance: each,
        });
    }
    out
}

impl Core {
    /// Notes whether `peer` answered something for `community`, busy or not
    /// (`reached`), or couldn't be reached: ADR 0051's confirmations
    /// counted now. Every variant keeps it; only B to E read it.
    pub(crate) fn note_reach(&self, community: &CommunityId, peer: &EndpointId, reached: bool) {
        let noted = if reached {
            self.db.note_reached(community, peer)
        } else {
            self.db.note_unreached(community, peer, crate::db::now_ms())
        };
        if let Err(e) = noted {
            tracing::debug!("noting whether {} was reached: {e:#}", peer.fmt_short());
        }
    }

    /// Every file `community` lacks at `now`, in its state, with its
    /// deferral clock moved on (variants B to E). With `tally`, the states
    /// are counted for the diagnostic: once a round, as files are picked.
    pub(crate) fn scarcity_view(
        &self,
        community: &CommunityId,
        now: i64,
        tally: bool,
    ) -> Result<Vec<Lacked>> {
        let target = self.sim.community_copies.max(1);
        let (ready, known) = self.db.lacked_files(community, now)?;
        let states: Vec<(BlobHash, FileState)> = known
            .iter()
            .map(|k| (k.blob, state_of(k, target, ready)))
            .collect();
        let online = self.db.online_ms()?;
        let d = self.db.update_deferrals(community, &states, online)?;
        let diag = &self.community_diag;
        diag.scarcity(ScarcityCount::DeferralsBegun, d.began.len() as u64);
        for (blob, clock, why) in &d.eligible {
            diag.scarcity(
                match why {
                    EligibleWhy::ToCopy => ScarcityCount::EligibleToCopy,
                    EligibleWhy::Waited => ScarcityCount::EligibleWaited,
                },
                1,
            );
            self.record(|| {
                Ok(CommunityDecision::Eligible {
                    community: *community,
                    blob: *blob,
                    why: *why,
                    began_online_ms: clock.since_ms,
                    online_ms: online,
                    at_ms: now,
                })
            });
        }
        for (blob, clock, why) in &d.closed {
            diag.scarcity(
                match why {
                    ClosedWhy::Confirmed => ScarcityCount::ClosedConfirmed,
                    ClosedWhy::Held => ScarcityCount::ClosedHeld,
                    ClosedWhy::Gone => ScarcityCount::ClosedGone,
                },
                1,
            );
            self.record(|| {
                Ok(CommunityDecision::DeferralClosed {
                    community: *community,
                    blob: *blob,
                    why: *why,
                    began_online_ms: clock.since_ms,
                    eligible_online_ms: clock.eligible_ms,
                    online_ms: online,
                    at_ms: now,
                })
            });
        }
        let lacked: Vec<Lacked> = known
            .into_iter()
            .zip(states)
            .map(|(known, (blob, state))| Lacked {
                known,
                state,
                clock: d.clocks.get(&blob).copied(),
            })
            .collect();
        if tally {
            for l in &lacked {
                diag.scarcity(
                    match l.state {
                        FileState::Enough => ScarcityCount::Enough,
                        FileState::Investigate => ScarcityCount::Investigate,
                        FileState::Copy => ScarcityCount::ToCopy,
                        FileState::Unknown => ScarcityCount::Unknown,
                    },
                    1,
                );
                if l.eligible() {
                    diag.scarcity(ScarcityCount::Eligible, 1);
                    if !l.known.holder && !l.known.stored {
                        diag.scarcity(ScarcityCount::EligibleNoHolder, 1);
                    }
                    if l.clock
                        .and_then(|c| c.eligible_ms)
                        .is_some_and(|at| at + AGED_AFTER_MS <= online)
                    {
                        diag.scarcity(ScarcityCount::Aged, 1);
                    }
                } else if self.sim.scarcity.early() && l.early(now) {
                    diag.scarcity(ScarcityCount::Early, 1);
                }
            }
        }
        Ok(lacked)
    }

    /// Every file `community` lacks at `now`, as `scarcity_view` sees it,
    /// read without moving a deferral clock or counting anything: for
    /// `osp-sim`. The clocks are as the node's last round left them.
    pub(crate) fn lacked_seen(&self, community: &CommunityId, now: i64) -> Result<Vec<LackedSeen>> {
        let target = self.sim.community_copies.max(1);
        let (ready, known) = self.db.lacked_files(community, now)?;
        let clocks = self.db.deferral_clocks(community)?;
        let online = self.db.online_ms()?;
        Ok(known
            .into_iter()
            .map(|k| {
                let eligible_ms = clocks.get(&k.blob).and_then(|c| c.eligible_ms);
                LackedSeen {
                    blob: k.blob,
                    confirmed: k.confirmed,
                    claimed: k.claimed,
                    holder: k.holder || k.stored,
                    state: state_of(&k, target, ready),
                    eligible: eligible_ms.is_some(),
                    aged: eligible_ms.is_some_and(|at| at + AGED_AFTER_MS <= online),
                }
            })
            .collect())
    }

    /// The files `community` would fetch at `now`, in order, at most
    /// `limit`: the scarcest under the target under variant A, the
    /// eligible ones with a known holder under B to E.
    pub(crate) fn wanted(
        &self,
        community: &CommunityId,
        now: i64,
        limit: usize,
        tally: bool,
    ) -> Result<Vec<Wanted>> {
        let target = self.sim.community_copies.max(1);
        if !self.sim.scarcity.states() {
            return Ok(self
                .db
                .wanted_by_scarcity(community, now, target, limit)?
                .into_iter()
                .map(|file| Wanted {
                    file,
                    why: FetchWhy::Scarce,
                    claimed: 0,
                })
                .collect());
        }
        let lacked = self.scarcity_view(community, now, tally)?;
        let online = self.db.online_ms()?;
        let mut order = order_eligible(&lacked, online, now, self.sim.scarcity.early());
        order.truncate(limit);
        Ok(order)
    }

    /// The files of `community` to ask `have` about first (B to E):
    /// unknown, to investigate, or eligible with no known holder ready.
    pub(crate) fn unresolved(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<HashSet<BlobHash>> {
        Ok(self
            .scarcity_view(community, now, false)?
            .iter()
            .filter(|l| l.unresolved())
            .map(|l| l.known.blob)
            .collect())
    }

    /// The claims of `community` to check this round at `now` (C to E), at
    /// most `limit`, none once the node has had its 600 in 24 hours.
    pub(crate) fn checks_reallocated(
        &self,
        community: &CommunityId,
        now: i64,
        limit: usize,
    ) -> Result<Vec<Check>> {
        let (node, used) = self.db.checks_in_window(now)?;
        if node >= crate::db::community_copies::CHECKS_A_DAY {
            return Ok(Vec::new());
        }
        let target = self.sim.community_copies.max(1);
        let investigate: HashMap<BlobHash, usize> = self
            .scarcity_view(community, now, false)?
            .iter()
            .filter(|l| l.state == FileState::Investigate)
            .map(|l| (l.known.blob, l.known.confirmed + l.known.claimed))
            .collect();
        let due = self.db.due_claims(community, now)?;
        let variant = self.sim.scarcity;
        Ok(order_checks(
            due,
            &investigate,
            &used,
            |inv| variant.file_allowance(inv),
            target,
            now,
            limit,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(b: u8) -> BlobHash {
        BlobHash::from_bytes([b; 32])
    }

    fn peer(b: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[b; 32]).public()
    }

    fn known(b: u8, confirmed: usize, claimed: usize, heard: usize) -> Known {
        Known {
            blob: blob(b),
            size: 10,
            confirmed,
            claimed,
            heard,
            holder: true,
            stored: false,
            posted_ms: Some(0),
        }
    }

    #[test]
    fn variants_parse_and_print() {
        for v in Scarcity::ALL {
            assert_eq!(v.to_string().parse::<Scarcity>().unwrap(), v);
        }
        assert_eq!("DE".parse::<Scarcity>().unwrap(), Scarcity::De);
        assert!("f".parse::<Scarcity>().is_err());
        assert_eq!(Scarcity::default(), Scarcity::A);
        assert_eq!(Scarcity::D.file_allowance(true), 3);
        assert_eq!(Scarcity::D.file_allowance(false), 2);
        assert_eq!(Scarcity::C.file_allowance(true), 2);
    }

    /// The four states: not knowing is never taken for scarce.
    #[test]
    fn the_four_states() {
        use FileState::*;
        let s = |c, cl, h, ready| state_of(&known(1, c, cl, h), 3, ready);
        assert_eq!(s(3, 0, 0, 20), Enough);
        assert_eq!(s(1, 2, 3, 20), Investigate);
        assert_eq!(s(0, 1, 8, 20), Copy);
        assert_eq!(s(0, 1, 7, 20), Unknown);
        // Fewer than 8 ready: every one of them.
        assert_eq!(s(0, 0, 3, 3), Copy);
        assert_eq!(s(0, 0, 2, 3), Unknown);
        // None ready: nothing to tell by.
        assert_eq!(s(0, 0, 0, 0), Unknown);
    }

    fn lacked(b: u8, confirmed: usize, claimed: usize, eligible_ms: Option<i64>) -> Lacked {
        Lacked {
            known: known(b, confirmed, claimed, 8),
            state: if confirmed + claimed >= 3 {
                FileState::Investigate
            } else {
                FileState::Copy
            },
            clock: Some(Clock {
                since_ms: 0,
                eligible_ms,
            }),
        }
    }

    /// Only eligible files with a known holder take room; those eligible a
    /// day or more first, the longest first, where claims play no part;
    /// then fewest confirmed, then fewest claims. Claims never make a file
    /// ineligible.
    #[test]
    fn claims_order_eligible_files_but_never_exclude_them() {
        let online = 3 * DAY_MS;
        let mut no_holder = lacked(9, 0, 0, Some(0));
        no_holder.known.holder = false;
        let files = vec![
            // Eligible just under a day.
            lacked(1, 0, 0, Some(2 * DAY_MS + 5)),
            // Many claims, eligible longest: first.
            lacked(2, 1, 5, Some(DAY_MS / 2)),
            lacked(3, 0, 2, Some(2 * DAY_MS + 1)),
            lacked(4, 1, 0, Some(2 * DAY_MS + 2)),
            // Many claims, eligible a day and a bit.
            lacked(5, 0, 9, Some(DAY_MS)),
            // Still deferred.
            lacked(6, 0, 0, None),
            no_holder,
        ];
        let order: Vec<(BlobHash, FetchWhy)> = order_eligible(&files, online, 0, false)
            .into_iter()
            .map(|w| (w.file.blob, w.why))
            .collect();
        assert_eq!(
            order,
            vec![
                (blob(2), FetchWhy::Aged),
                (blob(5), FetchWhy::Aged),
                (blob(1), FetchWhy::Eligible),
                (blob(3), FetchWhy::Eligible),
                (blob(4), FetchWhy::Eligible),
            ]
        );
    }

    /// Variant E: an unknown file posted in the last day with a known
    /// holder ready is copied early, in its place by confirmed and claims.
    #[test]
    fn early_copying_takes_only_new_unknown_files_with_a_holder() {
        let now = 10 * DAY_MS;
        let mut new = lacked(1, 0, 1, None);
        new.state = FileState::Unknown;
        new.known.posted_ms = Some(now - 1);
        let mut old = new;
        old.known.blob = blob(2);
        old.known.posted_ms = Some(now - 2 * DAY_MS);
        let mut no_holder = new;
        no_holder.known.blob = blob(3);
        no_holder.known.holder = false;
        let files = [new, old, no_holder];
        assert!(order_eligible(&files, 0, now, false).is_empty());
        let order = order_eligible(&files, 0, now, true);
        assert_eq!(order.len(), 1);
        assert_eq!(
            (order[0].file.blob, order[0].why),
            (blob(1), FetchWhy::Early)
        );
    }

    fn due(b: u8, p: u8, confirmed_ms: Option<i64>, file: (usize, usize)) -> DueClaim {
        DueClaim {
            blob: blob(b),
            size: 10,
            peer: peer(p),
            confirmed_ms,
            file_confirmed: file.0,
            file_expiring: file.1,
        }
    }

    /// Checks go first to files to investigate, closest to scarce first,
    /// with at least 4 kept for expiring confirmations of files that would
    /// fall under the target; then the rest. No file past its allowance.
    #[test]
    fn checks_go_where_they_change_a_decision() {
        let now = 30 * DAY_MS;
        let expiring = Some(now - CONFIRMED_FOR_MS + 1000);
        let mut claims = Vec::new();
        // Files 1 and 2 to investigate: 1 is closer to scarce.
        for p in 1..=4 {
            claims.push(due(1, p, None, (0, 0)));
            claims.push(due(2, p, None, (1, 0)));
        }
        // Files 10 to 15: one expiring confirmation each, at the target.
        for b in 10..=15 {
            claims.push(due(b, 1, expiring, (3, 1)));
        }
        // File 20: expiring, far over the target: other.
        claims.push(due(20, 1, expiring, (9, 1)));
        // File 30: a claim of a file not to investigate: other.
        claims.push(due(30, 1, None, (0, 0)));
        let investigate = HashMap::from([(blob(1), 3), (blob(2), 4)]);
        let used = HashMap::from([(blob(2), 1)]);
        let checks = order_checks(
            claims,
            &investigate,
            &used,
            |inv| Scarcity::D.file_allowance(inv),
            3,
            now,
            16,
        );
        let groups: Vec<(BlobHash, CheckGroup)> =
            checks.iter().map(|c| (c.blob, c.group.unwrap())).collect();
        // 4 expiring first.
        assert!(groups[..4].iter().all(|(_, g)| *g == CheckGroup::Expiring));
        // Then file 1's 3 (D), then file 2's 2 left.
        assert_eq!(
            groups[4..9].iter().map(|(b, _)| *b).collect::<Vec<_>>(),
            vec![blob(1), blob(1), blob(1), blob(2), blob(2)]
        );
        // The other 2 expiring, then the rest: 20 is over the target.
        assert!(
            groups[9..11]
                .iter()
                .all(|(_, g)| *g == CheckGroup::Expiring)
        );
        assert_eq!(
            groups[11..].iter().map(|(b, _)| *b).collect::<Vec<_>>(),
            vec![blob(30), blob(20)]
        );
        // Under C, a file to investigate gets 2.
        let claims: Vec<DueClaim> = (1..=4).map(|p| due(1, p, None, (0, 0))).collect();
        let c = order_checks(
            claims,
            &investigate,
            &HashMap::new(),
            |inv| Scarcity::C.file_allowance(inv),
            3,
            now,
            16,
        );
        assert_eq!(c.len(), 2);
    }
}
