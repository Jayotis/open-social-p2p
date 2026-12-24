//! When Kim's node introduces itself to a reachable peer (ADR 0047 §4.2,
//! amended for run E): only while it needs peers, and not again to a peer
//! that took it or knew it already in the last 24 hours.
//!
//! - **Needing peers:** fewer than 4 usable reachable peers in the
//!   community (reachable, no unanswered pull in the last hour). At 4 it
//!   stops introducing itself; it starts again once it has had fewer than
//!   4 for an hour. Every peer counts the same, whoever runs it.
//! - **Repeats:** an introduction accepted or already known isn't sent to
//!   that peer again for 24 hours. One deferred, unanswered, or answered by
//!   a node that doesn't say what became of it may be sent again an hour
//!   later, at most 7 to one peer in a UTC day: the day the peer counts the
//!   8 it takes by, so one deferred late in a day can go again once the
//!   peer's day turns (amended 2026-12-16; a rolling 24 hours before).
//!
//! - **Back from a pause** (amended 2026-12-22, part 2, item 8): for a day
//!   after its subscription resumes, a node introduces itself however many
//!   usable peers it has. Its peers are nodes it pulls from. While it was
//!   paused, those that pulled from it noted that it wasn't carrying the
//!   community, and let it go after a week: what it has says nothing of
//!   who pulls from it now. It stops before the day ends once 4 peers have
//!   taken it as a new lead, which is as many as a newcomer introduces
//!   itself for. An introduction that a peer knew it by costs that peer
//!   none of its day's 8, so those aren't counted. No answer is read as a
//!   sign that anyone pulls from this node. The repeats above hold, but an
//!   answer from before the pause doesn't stand for one since.
//!
//! Kept in memory only, on the test clock's time: a restart forgets it, at
//! the cost of an introduction each. When a subscription resumed is in the
//! database, so a restart doesn't end that day, and the count of 4 starts
//! again. Nothing here makes a peer reachable, a partner or anything toward
//! standing.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

use iroh::EndpointId;
use osp_proto::community::{CommunityId, IntroductionOutcome};

use crate::db::{carriers::DAY_MS, day_of};

const HOUR_MS: i64 = 60 * 60 * 1000;
/// Usable reachable peers at which a node stops introducing itself.
pub(crate) const ENOUGH_PEERS: usize = 4;
/// How long a node has had fewer than `ENOUGH_PEERS` before it introduces
/// itself again.
pub(crate) const RESUME_AFTER_MS: i64 = HOUR_MS;
/// How long an introduction accepted or already known isn't repeated.
pub(crate) const ACKNOWLEDGED_FOR_MS: i64 = DAY_MS;
/// Least time between two introductions to one peer.
pub(crate) const AGAIN_AFTER_MS: i64 = HOUR_MS;
/// Most introductions to one peer in a UTC day.
pub(crate) const MOST_A_DAY: usize = 7;
/// How long after its subscription resumed a node introduces itself
/// whatever peers it has. No longer than `ACKNOWLEDGED_FOR_MS`, so no peer
/// takes or knows it twice for one return.
pub(crate) const BACK_FOR_MS: i64 = DAY_MS;
/// Past this many peers remembered, the old ones are let go.
const PRUNE_PAST: usize = 4096;

/// What became of an introduction sent, as the sender heard it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    Accepted,
    Known,
    Deferred,
    /// No answer: the connection or the request failed, or it was busy.
    Unanswered,
    /// Answered by a node that doesn't say what became of it.
    Unsaid,
}

impl From<Option<IntroductionOutcome>> for Answer {
    fn from(o: Option<IntroductionOutcome>) -> Self {
        match o {
            Some(IntroductionOutcome::Accepted) => Self::Accepted,
            Some(IntroductionOutcome::Known) => Self::Known,
            Some(IntroductionOutcome::Deferred) => Self::Deferred,
            None => Self::Unsaid,
        }
    }
}

impl Answer {
    /// Whether it stops repeats for `ACKNOWLEDGED_FOR_MS`.
    pub(crate) fn acknowledged(self) -> bool {
        matches!(self, Self::Accepted | Self::Known)
    }
}

/// Whether an introduction to a peer is due, and if not, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Due {
    Yes,
    /// The node has its peers: it isn't introducing itself.
    NotNeeded,
    /// The peer accepted it or knew it already in the last 24 hours.
    Acknowledged,
    /// Sent to the peer in the last hour, or 7 times this UTC day.
    NotYet,
}

/// A change in whether a node introduces itself in a community.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    /// It reached `ENOUGH_PEERS`: it stops.
    Stopped,
    /// It had fewer for `RESUME_AFTER_MS`: it starts again.
    Resumed,
}

#[derive(Debug, Clone, Copy, Default)]
struct Needs {
    /// It reached `ENOUGH_PEERS` and hasn't had fewer for an hour since.
    settled: bool,
    /// Since when a settled node has had fewer.
    below_since: Option<i64>,
}

/// The introductions sent to each peer in a community in the last 24
/// hours, when and how answered, oldest first.
type Sent = HashMap<(CommunityId, EndpointId), Vec<(i64, Answer)>>;

/// The introductions this node sends, community by community.
#[derive(Debug, Default)]
pub(crate) struct Introductions {
    needs: Mutex<HashMap<CommunityId, Needs>>,
    sent: Mutex<Sent>,
}

impl Introductions {
    /// Whether the node needs peers in `community` at `now`, with `usable`
    /// usable reachable peers, and whether that just changed.
    pub(crate) fn needs_peers(
        &self,
        community: &CommunityId,
        usable: usize,
        now: i64,
    ) -> (bool, Option<Change>) {
        let mut needs = lock(&self.needs);
        let n = needs.entry(*community).or_default();
        if usable >= ENOUGH_PEERS {
            let change = (!n.settled).then_some(Change::Stopped);
            *n = Needs {
                settled: true,
                below_since: None,
            };
            return (false, change);
        }
        if !n.settled {
            return (true, None);
        }
        let since = *n.below_since.get_or_insert(now);
        if now - since >= RESUME_AFTER_MS {
            *n = Needs::default();
            return (true, Some(Change::Resumed));
        }
        (false, None)
    }

    /// Whether the node introduces itself in `community` now: not once it
    /// has had its peers, until it has been short of them for an hour.
    pub(crate) fn introducing(&self, community: &CommunityId) -> bool {
        !lock(&self.needs).get(community).is_some_and(|n| n.settled)
    }

    /// Since when, if the node introduces itself in `community` at `now`
    /// because its subscription came back from a pause at `resumed`: for
    /// `BACK_FOR_MS`, until `ENOUGH_PEERS` peers have accepted it since.
    pub(crate) fn back_since(
        &self,
        community: &CommunityId,
        resumed: Option<i64>,
        now: i64,
    ) -> Option<i64> {
        let since = resumed.filter(|at| (0..BACK_FOR_MS).contains(&(now - at)))?;
        let accepted = lock(&self.sent)
            .iter()
            .filter(|((c, _), _)| c == community)
            .flat_map(|(_, list)| list)
            .filter(|(at, a)| *at >= since && *a == Answer::Accepted)
            .count();
        (accepted < ENOUGH_PEERS).then_some(since)
    }

    /// Whether an introduction to `peer` in `community` is due at `now`,
    /// for a node that needs peers or is back from a pause since `back`.
    /// An acknowledgement from before the pause doesn't stand for one
    /// since: the peer may have let this node go meanwhile.
    pub(crate) fn due(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
        back: Option<i64>,
    ) -> Due {
        let mut sent = lock(&self.sent);
        let Some(list) = sent.get_mut(&(*community, *peer)) else {
            return Due::Yes;
        };
        list.retain(|(at, _)| *at > now - DAY_MS);
        if list.iter().any(|(at, a)| {
            a.acknowledged()
                && *at > now - ACKNOWLEDGED_FOR_MS
                && back.is_none_or(|since| *at >= since)
        }) {
            return Due::Acknowledged;
        }
        let today = day_of(now);
        if list
            .last()
            .is_some_and(|(at, _)| *at > now - AGAIN_AFTER_MS)
            || list.iter().filter(|(at, _)| day_of(*at) == today).count() >= MOST_A_DAY
        {
            return Due::NotYet;
        }
        Due::Yes
    }

    /// An introduction to `peer` in `community` was sent at `now`, and
    /// answered so.
    pub(crate) fn sent(&self, community: &CommunityId, peer: EndpointId, now: i64, a: Answer) {
        let mut sent = lock(&self.sent);
        if sent.len() > PRUNE_PAST {
            sent.retain(|_, list| list.last().is_some_and(|(at, _)| *at > now - DAY_MS));
        }
        sent.entry((*community, peer)).or_default().push((now, a));
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000_000;
    const MIN: i64 = 60 * 1000;

    fn peer(n: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
    }

    fn gardeners() -> CommunityId {
        CommunityId::from_bytes([7; 32])
    }

    /// A newcomer introduces itself until it has 4 usable peers, then
    /// stops; it starts again only once it has had fewer for an hour.
    #[test]
    fn a_node_introduces_itself_until_it_has_4_peers_and_again_after_an_hour_short() {
        let (i, c) = (Introductions::default(), gardeners());
        assert!(i.introducing(&c));
        for usable in 0..ENOUGH_PEERS {
            assert_eq!(i.needs_peers(&c, usable, T0), (true, None), "{usable}");
        }
        assert_eq!(
            i.needs_peers(&c, ENOUGH_PEERS, T0),
            (false, Some(Change::Stopped))
        );
        assert_eq!(i.needs_peers(&c, 9, T0 + MIN), (false, None));
        assert!(!i.introducing(&c));

        // Short for most of an hour, then 4 again: still settled.
        assert_eq!(i.needs_peers(&c, 3, T0 + 2 * MIN), (false, None));
        assert_eq!(i.needs_peers(&c, 3, T0 + 61 * MIN), (false, None));
        assert_eq!(i.needs_peers(&c, 4, T0 + 61 * MIN + 1), (false, None));
        // Short for a whole hour: it starts again.
        assert_eq!(i.needs_peers(&c, 2, T0 + 70 * MIN), (false, None));
        assert_eq!(
            i.needs_peers(&c, 2, T0 + 130 * MIN),
            (true, Some(Change::Resumed))
        );
        assert!(i.introducing(&c));
        assert_eq!(i.needs_peers(&c, 3, T0 + 131 * MIN), (true, None));
        // Another community is apart.
        let other = CommunityId::from_bytes([8; 32]);
        assert_eq!(i.needs_peers(&other, 0, T0), (true, None));
    }

    /// Accepted and known aren't repeated for 24 hours; deferred,
    /// unanswered and unsaid are, an hour apart, at most 7 a UTC day.
    #[test]
    fn an_introduction_is_repeated_only_when_it_wasnt_taken() {
        let (i, c) = (Introductions::default(), gardeners());
        for (n, answer) in [(1, Answer::Accepted), (2, Answer::Known)] {
            let p = peer(n);
            assert_eq!(i.due(&c, &p, T0, None), Due::Yes);
            i.sent(&c, p, T0, answer);
            assert_eq!(i.due(&c, &p, T0 + 2 * 60 * MIN, None), Due::Acknowledged);
            assert_eq!(i.due(&c, &p, T0 + DAY_MS - 1, None), Due::Acknowledged);
            assert_eq!(i.due(&c, &p, T0 + DAY_MS, None), Due::Yes, "{answer:?}");
        }
        for (n, answer) in [
            (3, Answer::Deferred),
            (4, Answer::Unanswered),
            (5, Answer::Unsaid),
        ] {
            let p = peer(n);
            let mut at = T0;
            for k in 0..MOST_A_DAY {
                assert_eq!(i.due(&c, &p, at, None), Due::Yes, "{answer:?} {k}");
                i.sent(&c, p, at, answer);
                assert_eq!(i.due(&c, &p, at + 59 * MIN, None), Due::NotYet);
                at += 60 * MIN;
            }
            assert_eq!(i.due(&c, &p, at, None), Due::NotYet, "7 in a UTC day");
            // Due again as the next UTC day begins, the day the peer counts
            // the 8 it takes by, not 24 hours after the first.
            let midnight = (day_of(T0) + 1) * DAY_MS;
            assert!(midnight < T0 + DAY_MS);
            assert_eq!(i.due(&c, &p, midnight - 1, None), Due::NotYet);
            assert_eq!(i.due(&c, &p, midnight, None), Due::Yes);
            assert_eq!(i.due(&c, &p, T0 + DAY_MS + 1, None), Due::Yes);
        }
        // An acknowledgement after deferrals stops the repeats.
        let p = peer(6);
        i.sent(&c, p, T0, Answer::Deferred);
        i.sent(&c, p, T0 + 60 * MIN, Answer::Accepted);
        assert_eq!(i.due(&c, &p, T0 + 3 * 60 * MIN, None), Due::Acknowledged);
    }

    /// For a day after its subscription resumes a node introduces itself
    /// whatever peers it has, until 4 have accepted it. An answer from
    /// before the pause doesn't stand for one since.
    #[test]
    fn a_node_back_from_a_pause_introduces_itself_for_a_day_until_4_accept() {
        let (i, c) = (Introductions::default(), gardeners());
        // It has its peers, and introduces itself to nobody.
        assert_eq!(i.needs_peers(&c, 6, T0), (false, Some(Change::Stopped)));
        assert_eq!(i.back_since(&c, None, T0), None, "never paused");
        // Kim knew it an hour before it paused.
        let kim = peer(1);
        i.sent(&c, kim, T0, Answer::Known);
        let back = T0 + 3 * 60 * MIN;
        assert_eq!(i.back_since(&c, Some(back), back - 1), None);
        assert_eq!(i.back_since(&c, Some(back), back), Some(back));
        assert_eq!(i.due(&c, &kim, back, None), Due::Acknowledged);
        assert_eq!(i.due(&c, &kim, back, Some(back)), Due::Yes);
        i.sent(&c, kim, back, Answer::Known);
        assert_eq!(i.due(&c, &kim, back + MIN, Some(back)), Due::Acknowledged);
        // Deferred is tried again an hour later, as ever.
        let dave = peer(2);
        i.sent(&c, dave, back, Answer::Deferred);
        assert_eq!(i.due(&c, &dave, back + 59 * MIN, Some(back)), Due::NotYet);
        assert_eq!(i.due(&c, &dave, back + 60 * MIN, Some(back)), Due::Yes);
        // Known answers don't end it, however many. The fourth acceptance
        // does. Those of another community, or from before, don't count.
        for n in 10..40 {
            i.sent(&c, peer(n), back + MIN, Answer::Known);
        }
        let other = CommunityId::from_bytes([8; 32]);
        for n in 40..44 {
            i.sent(&other, peer(n), back + MIN, Answer::Accepted);
            i.sent(&c, peer(n), back - MIN, Answer::Accepted);
        }
        for n in 50..(50 + ENOUGH_PEERS as u8) {
            assert_eq!(i.back_since(&c, Some(back), back + 2 * MIN), Some(back));
            i.sent(&c, peer(n), back + 2 * MIN, Answer::Accepted);
        }
        assert_eq!(i.back_since(&c, Some(back), back + 2 * MIN), None);
        assert_eq!(i.back_since(&other, Some(back), back + 2 * MIN), None);
        // Without them, it ends with the day.
        let (j, last) = (Introductions::default(), back + BACK_FOR_MS - 1);
        j.sent(&c, kim, back, Answer::Accepted);
        assert_eq!(j.back_since(&c, Some(back), last), Some(back));
        assert_eq!(j.back_since(&c, Some(back), last + 1), None);
        // A restart forgets the answers and not the resume: it goes on.
        let k = Introductions::default();
        assert_eq!(k.back_since(&c, Some(back), back + 2 * MIN), Some(back));
        assert_eq!(k.due(&c, &kim, back + 2 * MIN, Some(back)), Due::Yes);
    }

    #[test]
    fn an_old_nodes_answer_says_nothing_of_what_became_of_it() {
        assert_eq!(Answer::from(None), Answer::Unsaid);
        assert_eq!(
            Answer::from(Some(IntroductionOutcome::Known)),
            Answer::Known
        );
    }
}
