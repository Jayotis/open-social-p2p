//! The order kept evidence is dropped in when a budget is full (ADR 0046
//! §3.2a, amended 2026-12-02). Pure code: the trim reads a tag's acts and
//! marks, asks [`within_tag`] which to drop, and deletes those. The 3.4
//! exploration (`groups::drop_order`) runs the same functions in memory.
//!
//! **Between tags** ([`tag_targets`]): the store is shared evenly, every tag
//! above a level cut to it.
//!
//! **Within a tag** the unit is a pair, Alice and Jimmy, whichever of them
//! reshared. A pair's *link* is one act on its newest day, plus its newest
//! act the other way if that day doesn't have one. Its *depth* is one act
//! on each of its two days before that. A pair with a link and both depth
//! acts has three days: it's a *seed* (§3.3 seeds a group only from a link
//! with acts on three days). Everything else a pair has is *surplus*.
//!
//! 1. Surplus, oldest first. One pair's thirty days never cost another
//!    pair its first three.
//! 2. Pairs split into two pools. *Established* pairs are those with acts
//!    on three days, or marked as having had them (the mark is kept while
//!    the pair keeps any act; it isn't evidence and never makes a seed).
//!    *New* pairs are the rest. New pairs are guaranteed [`RESERVE`] of the
//!    tag's room, so established groups can't take all of it and a new one
//!    can still reach three days. Either pool may use what the other leaves.
//! 3. New pairs: one-day pairs before two-day ones, then oldest first. A
//!    flood of isolated acts fills the reserve and nothing else.
//! 4. Established pairs with no act in [`STALE_DAYS`], whole, oldest
//!    first: inactive relationships expire.
//! 5. The rest of the established, in classes: depth where both people
//!    keep another deep pair (one with depth: three days, or two and one
//!    active day from three), then links where both keep another link, then
//!    someone's last deep pair, then someone's last link. A member needs
//!    only links to the group; only a few pairs need three days. This is an
//!    order of dropping, not a test: whether a pair seeds a group is §3.3's,
//!    from the days its acts are on. Within a class, the person keeping the
//!    most gives one up, to their partner ranked highest in a fixed order
//!    (a hash of the identity). So a large group keeps a dense core and
//!    everyone else linked into it, rather than a thin even spread with too
//!    few triangles to grow from, and a small group beside it keeps its own.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet},
    hash::Hash,
};

/// The share of a tag's room guaranteed to pairs with acts on fewer than
/// three days.
pub const RESERVE: f64 = 0.25;

/// An established pair with no act in this many days goes first.
pub const STALE_DAYS: i64 = 7;

/// Days a seed has (§3.3's [`crate::groups::SEED_DAYS`]).
const SEED: usize = crate::groups::SEED_DAYS;

/// Each tag's target when `keep` acts are kept in all: the tags above a
/// level are cut to it. Equal tags give up acts lower name first, as one
/// act at a time from the largest would. Only the tags to cut are returned,
/// sorted by tag.
pub fn tag_targets<T: Ord + Clone>(sizes: &[(T, usize)], keep: usize) -> Vec<(T, usize)> {
    let total: usize = sizes.iter().map(|s| s.1).sum();
    if total <= keep {
        return Vec::new();
    }
    let kept_at = |level: usize| sizes.iter().map(|s| s.1.min(level)).sum::<usize>();
    let (mut lo, mut hi) = (0, sizes.iter().map(|s| s.1).max().unwrap_or(0));
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if kept_at(mid) <= keep {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut spare = keep - kept_at(lo);
    let mut above: Vec<&(T, usize)> = sizes.iter().filter(|s| s.1 > lo).collect();
    above.sort_by(|x, y| y.0.cmp(&x.0));
    let mut out: Vec<(T, usize)> = above
        .into_iter()
        .map(|(tag, _)| {
            let extra = usize::from(spare > 0);
            spare -= extra;
            (tag.clone(), lo + extra)
        })
        .collect();
    out.sort_by(|x, y| x.0.cmp(&y.0));
    out
}

/// An act under one tag: (resharer, author, day).
pub type Act<P> = (P, P, i64);

/// One established pair's units, as indexes into the tag's acts.
struct Pair<P> {
    people: (P, P),
    last: i64,
    link: Vec<usize>,
    depth: Vec<usize>,
}

/// Which of `acts`, all under one tag, to drop so `target` stay, as of
/// `today`, in the order they go. `marked` holds the pairs, `(a, b)` with
/// `a < b`, marked established; `rank` orders people for step 5.
pub fn within_tag<P: Ord + Hash + Clone>(
    acts: &[Act<P>],
    target: usize,
    today: i64,
    marked: &HashSet<(P, P)>,
    rank: impl Fn(&P) -> u64,
) -> Vec<usize> {
    let mut over = acts.len().saturating_sub(target);
    if over == 0 {
        return Vec::new();
    }
    let mut pairs: BTreeMap<(P, P), Vec<usize>> = BTreeMap::new();
    for (i, (r, a, _)) in acts.iter().enumerate() {
        let key = if r < a {
            (r.clone(), a.clone())
        } else {
            (a.clone(), r.clone())
        };
        pairs.entry(key).or_default().push(i);
    }
    let mut surplus: Vec<usize> = Vec::new();
    // (days, last day, units oldest first)
    let mut new: Vec<(usize, i64, Vec<usize>)> = Vec::new();
    let mut established: Vec<Pair<P>> = Vec::new();
    for (people, mut theirs) in pairs {
        // Newest first; on a day, the lower resharer first.
        theirs.sort_by(|&x, &y| acts[y].2.cmp(&acts[x].2).then(acts[x].0.cmp(&acts[y].0)));
        let days: BTreeSet<i64> = theirs.iter().map(|&i| acts[i].2).collect();
        let core_days: Vec<i64> = days.iter().rev().take(SEED).copied().collect();
        // Whether each of the two (a, then b) has reshared the other.
        let side = |i: usize| usize::from(acts[i].0 != people.0);
        let mut covered = [false, false];
        let mut link = Vec::new();
        let mut depth = Vec::new();
        for (k, &d) in core_days.iter().enumerate() {
            let on: Vec<usize> = theirs.iter().copied().filter(|&i| acts[i].2 == d).collect();
            let pick = on
                .iter()
                .copied()
                .find(|&i| !covered[side(i)])
                .unwrap_or(on[0]);
            covered[side(pick)] = true;
            if k == 0 {
                link.push(pick);
            } else {
                depth.push(pick);
            }
        }
        for (s, done) in covered.into_iter().enumerate() {
            if !done && let Some(&i) = theirs.iter().find(|&&i| side(i) == s) {
                link.push(i);
            }
        }
        surplus.extend(
            theirs
                .iter()
                .filter(|i| !link.contains(i) && !depth.contains(i)),
        );
        let last = core_days[0];
        depth.sort_by_key(|&i| acts[i].2);
        if days.len() >= SEED || marked.contains(&people) {
            established.push(Pair {
                people,
                last,
                link,
                depth,
            });
        } else {
            let mut units = link;
            units.extend(depth);
            units.sort_by_key(|&i| acts[i].2);
            new.push((days.len(), last, units));
        }
    }

    let mut out = Vec::with_capacity(over);
    let take = |units: &[usize], left: &mut usize, out: &mut Vec<usize>| {
        for &i in units {
            if *left == 0 {
                return;
            }
            out.push(i);
            *left -= 1;
        }
    };

    // 1. Surplus, oldest first.
    surplus.sort_by(|&x, &y| {
        (acts[x].2, &acts[x].0, &acts[x].1).cmp(&(acts[y].2, &acts[y].0, &acts[y].1))
    });
    take(&surplus, &mut over, &mut out);
    if over == 0 {
        return out;
    }

    // 2. The pools.
    let n: usize = new.iter().map(|p| p.2.len()).sum();
    let e: usize = established
        .iter()
        .map(|p| p.link.len() + p.depth.len())
        .sum();
    let reserve = (RESERVE * target as f64).ceil() as usize;
    let keep_new = n.min(reserve.max(target.saturating_sub(e)));
    let keep_est = e.min(target - keep_new);

    // 3. New pairs: one-day first, then oldest. `new` is in pair order, so
    // ties go to the lower pair.
    new.sort_by_key(|p| (p.0, p.1));
    let mut drop_new = n - keep_new;
    for (_, _, units) in &new {
        take(units, &mut drop_new, &mut out);
    }

    // 4. Stale established pairs, whole, oldest first.
    let mut drop_est = e - keep_est;
    let (mut stale, active): (Vec<_>, Vec<_>) = established
        .into_iter()
        .partition(|p| p.last <= today - STALE_DAYS);
    stale.sort_by(|x, y| x.last.cmp(&y.last).then_with(|| x.people.cmp(&y.people)));
    for p in &stale {
        take(&p.depth, &mut drop_est, &mut out);
        take(&p.link, &mut drop_est, &mut out);
    }
    if drop_est == 0 {
        return out;
    }

    // 5. The rest, in classes. A deep pair keeps depth: three days, or two
    // and one more active day from three.
    let mut deep: HashMap<&P, u64> = HashMap::new();
    let mut links: HashMap<&P, u64> = HashMap::new();
    for p in &active {
        for who in [&p.people.0, &p.people.1] {
            *links.entry(who).or_default() += 1;
            if !p.depth.is_empty() {
                *deep.entry(who).or_default() += 1;
            }
        }
    }
    let ranks: HashMap<&P, u64> = links.keys().map(|&p| (p, rank(p))).collect();
    // A unit: the pair's depth, or its link once its depth has gone.
    let key = |deep: &HashMap<&P, u64>, links: &HashMap<&P, u64>, depth: bool, i: usize| {
        let (a, b) = (&active[i].people.0, &active[i].people.1);
        let held = if depth { deep } else { links };
        let (x, y) = (held[a], held[b]);
        let class = match (depth, x.min(y) > 1) {
            (true, true) => 3,
            (false, true) => 2,
            (true, false) => 1,
            (false, false) => 0,
        };
        let (r, q) = (ranks[a], ranks[b]);
        (class, x.max(y), r.max(q), r.min(q), Reverse(i))
    };
    let mut heap = BinaryHeap::new();
    for (i, p) in active.iter().enumerate() {
        let depth = !p.depth.is_empty();
        heap.push((key(&deep, &links, depth, i), depth, i));
    }
    while drop_est > 0 {
        let Some((k, depth, i)) = heap.pop() else {
            break;
        };
        let now = key(&deep, &links, depth, i);
        if now != k {
            heap.push((now, depth, i));
            continue;
        }
        let p = &active[i];
        if depth {
            take(&p.depth, &mut drop_est, &mut out);
            *deep.get_mut(&p.people.0).unwrap() -= 1;
            *deep.get_mut(&p.people.1).unwrap() -= 1;
            heap.push((key(&deep, &links, false, i), false, i));
        } else {
            take(&p.link, &mut drop_est, &mut out);
            *links.get_mut(&p.people.0).unwrap() -= 1;
            *links.get_mut(&p.people.1).unwrap() -= 1;
        }
    }
    out
}

/// A fixed rank for an identity: the first 8 bytes of its BLAKE3 hash.
pub fn rank(identity: &str) -> u64 {
    let hash = blake3::hash(identity.as_bytes());
    u64::from_le_bytes(hash.as_bytes()[..8].try_into().expect("8 bytes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: &str) -> String {
        x.to_string()
    }

    #[test]
    fn tags_above_a_level_are_cut_to_it() {
        let sizes = vec![(s("a"), 10), (s("b"), 50), (s("c"), 50), (s("d"), 5)];
        // 115 to 60: a and d whole, b and c at 22 and 23 — b, the lower,
        // gives up the odd act.
        assert_eq!(tag_targets(&sizes, 60), vec![(s("b"), 22), (s("c"), 23)]);
        assert!(tag_targets(&sizes, 115).is_empty());
    }

    /// Surplus goes first: a pair's fourth day and later, and a second act
    /// on a day already covered in that direction.
    #[test]
    fn surplus_goes_before_any_pair_loses_a_day() {
        let mut acts: Vec<Act<String>> = (0..10).map(|d| (s("al"), s("jim"), 100 - d)).collect();
        acts.extend([(s("kim"), s("dan"), 100), (s("dan"), s("kim"), 99)]);
        let drop = within_tag(&acts, 5, 100, &HashSet::new(), |p| rank(p));
        let gone: Vec<i64> = drop.iter().map(|&i| acts[i].2).collect();
        assert_eq!(gone, vec![91, 92, 93, 94, 95, 96, 97]);
    }

    /// A marked pair down to two days stays established: newer two-day
    /// pairs don't push it out of the reserve. Unmarked, it goes first.
    #[test]
    fn a_marked_pair_stays_established() {
        let mut acts: Vec<Act<String>> = vec![(s("kim"), s("dan"), 95), (s("kim"), s("dan"), 94)];
        for i in 0..5 {
            for d in [100, 99] {
                acts.push((format!("n{i}"), format!("m{i}"), d));
            }
        }
        let kims = |marked: HashSet<(String, String)>| {
            let drop = within_tag(&acts, 4, 100, &marked, |p| rank(p));
            (0..2).filter(|i| !drop.contains(i)).count()
        };
        assert_eq!(kims(HashSet::from([(s("dan"), s("kim"))])), 2);
        assert_eq!(kims(HashSet::new()), 0);
    }

    /// New pairs keep the reserve when established ones would take it all.
    #[test]
    fn new_pairs_keep_the_reserve() {
        let mut acts: Vec<Act<String>> = vec![];
        for (a, b) in [("a", "b"), ("a", "c"), ("b", "c"), ("c", "d"), ("b", "d")] {
            for d in [100, 99, 98] {
                acts.push((s(a), s(b), d));
            }
        }
        for i in 0..20 {
            acts.push((format!("n{i}"), s("a"), 100));
        }
        let drop = within_tag(&acts, 16, 100, &HashSet::new(), |p| rank(p));
        let new_left = (0..acts.len())
            .filter(|i| !drop.contains(i) && acts[*i].0.starts_with('n'))
            .count();
        assert_eq!(new_left, 4); // a quarter of 16
    }
}
