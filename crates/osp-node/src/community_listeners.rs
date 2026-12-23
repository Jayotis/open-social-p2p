//! Peers known to take this node's announcements: step 1 of
//! newcomer-assisted distribution (Doc 43, proposed 2026-12-20). Approved
//! for investigation only. It isn't merged before its measured comparison.
//!
//! **The problem.** Kim's node announces a file to its reachable peers, the
//! nodes it pulled from (`community_announce`). Bob takes an announcement
//! only from a node he counts as his own reachable peer: one he pulled
//! from. A pull doesn't say who made it, so Bob counts Kim's node back
//! only in two cases. Either she introduced herself to him, or he pulled
//! from her too. Otherwise her announcement is dropped as from an unknown
//! sender.
//!
//! **The signs.** A peer shows that it counts Kim's node in three ways,
//! each sent only to a node it counts as its own peer:
//!
//! - an announcement Kim's node takes from it;
//! - its introduction, taken or already known;
//! - its answer to Kim's ask for referrals, with referrals in it.
//!
//! **Keeping them.** A sign lasts `LISTENS_FOR_MS` from the last one. It
//! is kept only from an endpoint that Kim's node itself has as a peer of
//! either kind at the time, so nobody can make it keep signs by sending
//! from endpoints it doesn't know. At most `MAX_SIGNS` are kept on the
//! node. Past that, the expired go first, then the oldest. The signs live
//! in memory only, on the test clock's time. A restart forgets them, at
//! the cost of announcing at random until signs come again.
//!
//! **Telling.** When Kim's node announces a file, it fills its places in
//! this order:
//!
//! 1. the peers that noted asking about the file, as before;
//! 2. peers with a sign, at random among them, keeping at least
//!    `RANDOM_PLACES` free;
//! 3. the places left, at random among every peer it may tell, signs or
//!    not, so the peers told keep varying.
//!
//! The author's node, announcing its owner's own post, picks as before:
//! more of those announcements heard would mean more fetches from her.
//! Nothing changes on the wire, for the node told, or in whom a node
//! fetches from or serves.

use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, MutexGuard},
};

use iroh::EndpointId;
use osp_proto::community::CommunityId;

use crate::{community::shuffled, db::carriers::DAY_MS};

/// How long a sign lasts from the last one. A peer is asked for
/// referrals once a UTC day, and it keeps Kim's node as its peer for 14
/// days from the last checked record it pulled. Two days stays well
/// within that and outlasts a day's gap between signs.
pub(crate) const LISTENS_FOR_MS: i64 = 2 * DAY_MS;
/// Signs kept on the node, every community together: one for each
/// reachable peer the node may keep (`MAX_REACHABLE_ON_NODE`).
pub(crate) const MAX_SIGNS: usize = 4_096;
/// The places of a non-author's announcement always left for peers picked
/// at random, whatever the signs.
pub(crate) const RANDOM_PLACES: usize = 2;

/// What showed that a peer counts this node as its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sign {
    /// An announcement taken from it.
    Announced,
    /// Its introduction, taken or already known.
    Introduced,
    /// Its answer to an ask for referrals, with referrals in it.
    Referred,
}

/// The last sign of each peer, by community.
#[derive(Debug, Default)]
pub(crate) struct Listeners {
    last: Mutex<HashMap<(CommunityId, EndpointId), i64>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Listeners {
    /// A sign at `now` that `peer` counts this node as its peer in
    /// `community`. Returns how many signs were let go to keep the bound.
    pub(crate) fn note(&self, community: &CommunityId, peer: &EndpointId, now: i64) -> usize {
        let mut last = lock(&self.last);
        let key = (*community, *peer);
        let mut let_go = 0;
        if !last.contains_key(&key) && last.len() >= MAX_SIGNS {
            let before = last.len();
            last.retain(|_, at| *at > now - LISTENS_FOR_MS);
            let_go = before - last.len();
            if last.len() >= MAX_SIGNS
                && let Some(oldest) = last.iter().min_by_key(|(_, at)| **at).map(|(k, _)| *k)
            {
                last.remove(&oldest);
                let_go += 1;
            }
        }
        let at = last.entry(key).or_insert(now);
        *at = (*at).max(now);
        let_go
    }

    /// Of `peers`, those with a sign in `community` lasting at `now`.
    pub(crate) fn listening(
        &self,
        community: &CommunityId,
        peers: &[EndpointId],
        now: i64,
    ) -> HashSet<EndpointId> {
        let last = lock(&self.last);
        peers
            .iter()
            .filter(|p| {
                last.get(&(*community, **p))
                    .is_some_and(|at| *at > now - LISTENS_FOR_MS)
            })
            .copied()
            .collect()
    }

    /// Signs kept, lasting or not.
    #[cfg(test)]
    fn kept(&self) -> usize {
        lock(&self.last).len()
    }
}

/// Whom a holder tells of one file, and why each was picked.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Targets {
    pub to: Vec<EndpointId>,
    /// The peers that noted asking about the file.
    pub noted: usize,
    /// Peers with a sign, picked for it.
    pub listeners: usize,
    /// Peers picked at random among all.
    pub random: usize,
    /// The peers with a sign it could tell, picked or not.
    pub listening: usize,
}

/// Whom to tell of one file, up to `fanout`: `noted` first, then, when
/// `by_sign`, peers of `rest` with a sign (in `listening`) at random,
/// leaving `RANDOM_PLACES` places, then the places left at random among
/// all of `rest` not yet picked. `rest` holds the peers it may tell that
/// aren't in `noted`. Without `by_sign`, or with no sign, the pick is as
/// before: `noted` first, then the rest at random.
pub(crate) fn targets(
    noted: Vec<EndpointId>,
    rest: Vec<EndpointId>,
    listening: &HashSet<EndpointId>,
    fanout: usize,
    by_sign: bool,
) -> Targets {
    let mut to = noted;
    to.truncate(fanout);
    let noted = to.len();
    let mut rest = rest;
    let mut listeners = 0;
    let mut with_sign = 0;
    if by_sign {
        let (heard, others): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(|p| listening.contains(p));
        with_sign = heard.len();
        let places = fanout.saturating_sub(noted).saturating_sub(RANDOM_PLACES);
        let mut heard = shuffled(heard);
        let left = heard.split_off(places.min(heard.len()));
        listeners = heard.len();
        to.extend(heard);
        rest = others;
        rest.extend(left);
    }
    let room = fanout.saturating_sub(to.len());
    let random: Vec<EndpointId> = shuffled(rest).into_iter().take(room).collect();
    let random_n = random.len();
    to.extend(random);
    Targets {
        to,
        noted,
        listeners,
        random: random_n,
        listening: with_sign,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000_000;

    fn peer(n: u16) -> EndpointId {
        let mut bytes = [0u8; 32];
        bytes[..2].copy_from_slice(&n.to_le_bytes());
        bytes[2] = 1;
        iroh::SecretKey::from_bytes(&bytes).public()
    }

    fn gardeners() -> CommunityId {
        CommunityId::from_bytes([7; 32])
    }

    fn knitters() -> CommunityId {
        CommunityId::from_bytes([8; 32])
    }

    fn peers(range: std::ops::Range<u16>) -> Vec<EndpointId> {
        range.map(peer).collect()
    }

    #[test]
    fn a_sign_lasts_two_days_from_the_last_and_only_in_its_community() {
        let l = Listeners::default();
        let (bob, kim) = (peer(1), peer(2));
        assert_eq!(l.note(&gardeners(), &bob, T0), 0);
        let both = [bob, kim];
        let at = |t: i64| l.listening(&gardeners(), &both, t);
        assert_eq!(at(T0), HashSet::from([bob]));
        assert_eq!(at(T0 + LISTENS_FOR_MS - 1), HashSet::from([bob]));
        assert!(at(T0 + LISTENS_FOR_MS).is_empty());
        // Another community's peers are apart.
        assert!(l.listening(&knitters(), &both, T0).is_empty());
        // A later sign renews it; an earlier one doesn't shorten it.
        l.note(&gardeners(), &bob, T0 + DAY_MS);
        l.note(&gardeners(), &bob, T0);
        assert_eq!(at(T0 + DAY_MS + LISTENS_FOR_MS - 1), HashSet::from([bob]));
        assert!(at(T0 + DAY_MS + LISTENS_FOR_MS).is_empty());
    }

    #[test]
    fn past_the_bound_the_expired_go_first_then_the_oldest() {
        let l = Listeners::default();
        let c = gardeners();
        // Half the bound signed at T0, half a day later.
        let n = MAX_SIGNS as u16;
        for i in 0..n / 2 {
            assert_eq!(l.note(&c, &peer(i), T0), 0);
        }
        for i in n / 2..n {
            assert_eq!(l.note(&c, &peer(i), T0 + DAY_MS), 0);
        }
        assert_eq!(l.kept(), MAX_SIGNS);
        // Renewing one kept lets nothing go.
        assert_eq!(l.note(&c, &peer(0), T0 + DAY_MS), 0);
        assert_eq!(l.kept(), MAX_SIGNS);
        // Two days on, the first half expired, all but peer 0's renewal:
        // they go, and nothing else.
        let late = T0 + LISTENS_FOR_MS + 1;
        assert_eq!(l.note(&c, &peer(n), late), (n / 2 - 1) as usize);
        assert_eq!(l.kept(), MAX_SIGNS - (n / 2 - 1) as usize + 1);
        // Full again with none expired: the oldest goes, one at a time.
        let mut next = n + 1;
        while l.kept() < MAX_SIGNS {
            l.note(&c, &peer(next), late);
            next += 1;
        }
        assert_eq!(l.note(&c, &peer(next), late), 1);
        assert_eq!(l.kept(), MAX_SIGNS);
        let all: Vec<EndpointId> = (0..=next).map(peer).collect();
        let lasting = l.listening(&c, &all, late);
        assert_eq!(lasting.len(), MAX_SIGNS);
        assert!(lasting.contains(&peer(next)));
    }

    #[test]
    fn without_signs_the_pick_is_as_before() {
        let noted = vec![peer(100), peer(101)];
        let rest = peers(0..20);
        for by_sign in [false, true] {
            let t = targets(noted.clone(), rest.clone(), &HashSet::new(), 8, by_sign);
            assert_eq!(&t.to[..2], &noted[..]);
            assert_eq!(t.to.len(), 8);
            assert_eq!((t.noted, t.listeners, t.random, t.listening), (2, 0, 6, 0));
            assert!(t.to[2..].iter().all(|p| rest.contains(p)));
        }
        // Fewer peers than places: every one is told.
        let t = targets(Vec::new(), peers(0..5), &HashSet::new(), 8, true);
        assert_eq!(t.to.len(), 5);
    }

    #[test]
    fn peers_with_a_sign_come_after_the_noted_and_two_places_stay_random() {
        let rest = peers(0..40);
        let listening: HashSet<EndpointId> = peers(0..10).into_iter().collect();
        let t = targets(Vec::new(), rest.clone(), &listening, 8, true);
        assert_eq!((t.noted, t.listeners, t.random, t.listening), (0, 6, 2, 10));
        assert!(t.to[..6].iter().all(|p| listening.contains(p)));
        assert_eq!(t.to.len(), 8);
        let unique: HashSet<_> = t.to.iter().collect();
        assert_eq!(unique.len(), 8);
        // A noted peer takes a place from the signs, not from chance.
        let t = targets(vec![peer(50)], rest.clone(), &listening, 8, true);
        assert_eq!((t.noted, t.listeners, t.random), (1, 5, 2));
        // Noted peers filling all but one place leave that one to chance.
        let t = targets(peers(50..57), rest.clone(), &listening, 8, true);
        assert_eq!((t.noted, t.listeners, t.random), (7, 0, 1));
        // Fewer signs than places: the rest go at random.
        let few: HashSet<EndpointId> = peers(0..3).into_iter().collect();
        let t = targets(Vec::new(), rest.clone(), &few, 8, true);
        assert_eq!((t.listeners, t.random), (3, 5));
        // The author's own post: as before, whatever the signs.
        let t = targets(Vec::new(), rest, &listening, 64, false);
        assert_eq!((t.listeners, t.random, t.listening), (0, 40, 0));
    }

    #[test]
    fn the_peers_told_vary_among_those_with_a_sign_and_beyond_them() {
        // 12 with a sign among 48: over many files, each with a sign is
        // told sometimes, and so are those without.
        let rest = peers(0..48);
        let listening: HashSet<EndpointId> = peers(0..12).into_iter().collect();
        let mut told: HashMap<EndpointId, usize> = HashMap::new();
        for _ in 0..400 {
            let t = targets(Vec::new(), rest.clone(), &listening, 8, true);
            assert_eq!((t.listeners, t.random), (6, 2));
            for p in t.to {
                *told.entry(p).or_default() += 1;
            }
        }
        // Each with a sign: about 400 * 6 / 12 = 200 times.
        for p in peers(0..12) {
            let n = told.get(&p).copied().unwrap_or(0);
            assert!((120..=280).contains(&n), "{n} for a peer with a sign");
        }
        // Without: about 400 * 2 / 42 = 19 each; nearly all told at least
        // once, none often.
        let without: Vec<usize> = peers(12..48)
            .iter()
            .map(|p| told.get(p).copied().unwrap_or(0))
            .collect();
        assert!(without.iter().filter(|n| **n > 0).count() >= 30);
        assert!(without.iter().all(|n| *n < 60));
    }
}
