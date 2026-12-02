//! Exploring the kept evidence's drop order within a tag (P12 3.4, the
//! decision of 2026-12-02 in `docs/testing/p12-discovery.md`). Part 3's
//! world, rebuilt in memory as plain acts: 5,000 people in friend groups of
//! 20 under a tag each, regions, noise tags and `@-opal`'s 4 and 50. Each
//! day's acts go into a store kept to the budget the way the node keeps it
//! (window, cap per identity, fair split between tags), and only the order
//! within a tag changes. Then every tag's groups are found as the pass finds
//! them, and scored against the groups the world was made with.
//!
//! The orders:
//!
//! - `resharer`: today's, the resharer with the most acts under the tag,
//!   their oldest first.
//! - `relationship r`: the unit is a pair under the tag. Each pair keeps a
//!   core: one act on each of its latest 3 days, preferring a direction not
//!   yet covered, and its newest act the other way if the days didn't cover
//!   it. Everything else is surplus and goes first, oldest first. Then the
//!   cores split in two pools: established pairs (3 days or more) and new
//!   ones (1 or 2), new ones guaranteed a share `r` of the tag's room and
//!   either pool free to use what the other leaves. New pairs go by stage
//!   (one-day pairs first), then oldest; established ones whole pair by
//!   whole pair, stale ones (no act in a week) oldest first, then the pair
//!   whose two people both keep the most pairs.
//!
//! Ignored: run by hand,
//!
//! ```text
//! cargo test -p osp-node --lib groups::drop_order -- --ignored --nocapture
//! ```

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet},
};

use crate::{
    db::tags::{TAG_WINDOW_DAYS, links_from_acts},
    groups::{Candidate, find},
};

const GROUP: usize = 20;
const REGION: usize = 10;
const CROWD: usize = 4_946;
const MAX_ACTS: usize = 100_000;
const PER_IDENTITY: usize = 1_000;
const DAYS: i64 = 31;
const FLOOD_DAYS: i64 = 3;
/// Day numbers start here, so ages and the window work as on the clock.
const BASE: i64 = 20_000;
/// An established pair with no act in this many days is stale.
const STALE_DAYS: i64 = 7;

type Person = u32;
type Tag = u32;

const OPAL: Tag = 3_000;
fn band(g: usize) -> Tag {
    g as Tag
}
fn region(r: usize) -> Tag {
    1_000 + r as Tag
}
fn common(i: usize) -> Tag {
    2_000 + i as Tag
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn f64(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, p: f64) -> bool {
        self.f64() < p
    }
}

/// A set of new keys resharing each other under a tag.
type Flood = (Tag, Vec<Person>);

/// An act under a tag: (resharer, author, day).
type Act = (Person, Person, i64);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Order {
    Unlimited,
    Resharer,
    Relationship {
        reserve: f64,
        est: Est,
    },
    /// What the node does (`db::evidence::order`), from the same functions.
    Production,
}

/// How established pairs go, once the stale ones have.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Est {
    /// The pair whose last act is oldest; ties at random.
    Oldest,
    /// The pair whose two people both keep the most pairs: spread evenly.
    Balance,
    /// The person keeping the most pairs gives one up, to their partner
    /// ranked highest in a fixed random order: a dense core, and everyone
    /// else linked into it.
    Shed,
    /// As `Shed`, but every pair's depth (its older two days) goes before
    /// any pair's link (its newest): only seeds need three days. Someone's
    /// last seed, then last link, goes after everyone else's.
    Depth,
}

/// A fixed random rank.
fn mix(x: u64) -> u64 {
    Rng(x).next()
}

impl Order {
    fn name(self) -> String {
        match self {
            Order::Unlimited => "unlimited".into(),
            Order::Resharer => "resharer (today)".into(),
            Order::Relationship { reserve, est } => {
                format!("relationship {est:?}, reserve {:.0}%", reserve * 100.0)
            }
            Order::Production => "**the node's**".into(),
        }
    }
}

#[derive(Clone, Default)]
struct Store {
    tags: BTreeMap<Tag, BTreeSet<Act>>,
    /// Pairs that have had acts on 3 days, while they keep any act: they
    /// stay in the established pool when their depth is dropped.
    established: BTreeMap<Tag, HashSet<(Person, Person)>>,
    /// The node's marks (`Production`), as its triggers keep them: a pair
    /// with an act today and acts on 3 days within the window as of the
    /// last trim.
    marks: BTreeMap<Tag, HashSet<(Person, Person)>>,
    last_trim: i64,
}

impl Store {
    fn len(&self) -> usize {
        self.tags.values().map(|a| a.len()).sum()
    }

    fn add(&mut self, tag: Tag, act: Act) {
        self.tags.entry(tag).or_default().insert(act);
    }

    fn trim(&mut self, today: i64, order: Order) {
        if order == Order::Production {
            self.mark(today);
        }
        let from = today - TAG_WINDOW_DAYS + 1;
        for acts in self.tags.values_mut() {
            acts.retain(|a| a.2 >= from);
        }
        self.tags.retain(|_, a| !a.is_empty());
        if order == Order::Unlimited {
            return;
        }
        // The cap per identity, oldest first across tags.
        let mut per: HashMap<Person, Vec<(i64, Tag, Person)>> = HashMap::new();
        for (&tag, acts) in &self.tags {
            for &(r, a, d) in acts {
                per.entry(r).or_default().push((d, tag, a));
            }
        }
        for (r, mut theirs) in per {
            if theirs.len() > PER_IDENTITY {
                theirs.sort_unstable();
                for &(d, tag, a) in &theirs[..theirs.len() - PER_IDENTITY] {
                    self.tags.get_mut(&tag).unwrap().remove(&(r, a, d));
                }
            }
        }
        if order == Order::Production {
            self.trim_as_the_node(today);
            return;
        }
        // The fair split: a level every tag above is cut to.
        let total = self.len();
        if total <= MAX_ACTS {
            return;
        }
        let mut sizes: Vec<(Tag, usize)> = self.tags.iter().map(|(t, a)| (*t, a.len())).collect();
        let (mut lo, mut hi) = (0usize, sizes.iter().map(|s| s.1).max().unwrap());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if sizes.iter().map(|s| s.1.min(mid)).sum::<usize>() <= MAX_ACTS {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let mut spare = MAX_ACTS - sizes.iter().map(|s| s.1.min(lo)).sum::<usize>();
        sizes.sort_by_key(|s| s.0);
        for (tag, size) in sizes {
            if size <= lo {
                continue;
            }
            let mut target = lo;
            if spare > 0 && size > lo {
                target += 1;
                spare -= 1;
            }
            let acts = self.tags.get_mut(&tag).unwrap();
            let flags = self.established.entry(tag).or_default();
            let drop = acts.len() - target;
            let gone = match order {
                Order::Resharer => by_resharer(acts, drop),
                Order::Relationship { reserve, est } => {
                    by_relationship(acts, target, reserve, est, today, flags)
                }
                Order::Unlimited | Order::Production => unreachable!(),
            };
            for act in gone {
                acts.remove(&act);
            }
        }
        for (tag, flags) in &mut self.established {
            let live: HashSet<(Person, Person)> =
                self.tags.get(tag).map_or_else(HashSet::new, |acts| {
                    acts.iter().map(|a| (a.0.min(a.1), a.0.max(a.1))).collect()
                });
            flags.retain(|p| live.contains(p));
        }
    }
}

impl Store {
    /// Marks pairs as the node's insert trigger does.
    fn mark(&mut self, today: i64) {
        let since = self.last_trim - TAG_WINDOW_DAYS;
        for (&tag, acts) in &self.tags {
            let mut days: HashMap<(Person, Person), BTreeSet<i64>> = HashMap::new();
            for &(r, a, d) in acts {
                if d > since {
                    days.entry((r.min(a), r.max(a))).or_default().insert(d);
                }
            }
            for (p, ds) in days {
                if ds.len() >= 3 && ds.contains(&today) {
                    self.marks.entry(tag).or_default().insert(p);
                }
            }
        }
        self.last_trim = today;
    }

    /// The budget step as the node runs it, through `db::evidence::order`.
    fn trim_as_the_node(&mut self, today: i64) {
        use crate::db::evidence::order;
        let sizes: Vec<(Tag, usize)> = self.tags.iter().map(|(t, a)| (*t, a.len())).collect();
        for (tag, target) in order::tag_targets(&sizes, MAX_ACTS) {
            let acts: Vec<Act> = self.tags[&tag].iter().copied().collect();
            let empty = HashSet::new();
            let marked = self.marks.get(&tag).unwrap_or(&empty);
            let gone = order::within_tag(&acts, target, today, marked, |p| mix(*p as u64));
            let kept = self.tags.get_mut(&tag).unwrap();
            for i in gone {
                kept.remove(&acts[i]);
            }
        }
        for (tag, marks) in &mut self.marks {
            let live: HashSet<(Person, Person)> =
                self.tags.get(tag).map_or_else(HashSet::new, |acts| {
                    acts.iter().map(|a| (a.0.min(a.1), a.0.max(a.1))).collect()
                });
            marks.retain(|p| live.contains(p));
        }
    }
}

/// Today's order: `n` acts from the resharer with the most, their oldest.
fn by_resharer(acts: &BTreeSet<Act>, n: usize) -> Vec<Act> {
    let mut theirs: BTreeMap<Person, Vec<Act>> = BTreeMap::new();
    for &act in acts {
        theirs.entry(act.0).or_default().push(act);
    }
    for v in theirs.values_mut() {
        v.sort_by_key(|a| (a.2, a.1));
        v.reverse(); // oldest last, to pop
    }
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let (_, v) = theirs
            .iter_mut()
            .max_by(|x, y| x.1.len().cmp(&y.1.len()).then(y.0.cmp(x.0)))
            .unwrap();
        out.push(v.pop().unwrap());
    }
    out
}

/// An established pair's kept acts.
struct Pair {
    last: i64,
    pair: (Person, Person),
    link: Vec<Act>,
    depth: Vec<Act>,
}

/// The relationship order: the acts to drop so `target` stay.
fn by_relationship(
    acts: &BTreeSet<Act>,
    target: usize,
    reserve: f64,
    est: Est,
    today: i64,
    flags: &mut HashSet<(Person, Person)>,
) -> Vec<Act> {
    let mut pairs: BTreeMap<(Person, Person), Vec<Act>> = BTreeMap::new();
    for &act in acts {
        pairs
            .entry((act.0.min(act.1), act.0.max(act.1)))
            .or_default()
            .push(act);
    }
    let mut surplus: Vec<Act> = Vec::new();
    // (last day, days, pair, its core acts)
    let mut new: Vec<(usize, i64, Vec<Act>)> = Vec::new();
    let mut established: Vec<Pair> = Vec::new();
    for ((lo, hi), mut theirs) in pairs {
        theirs.sort_by_key(|a| Reverse((a.2, a.0)));
        let days: BTreeSet<i64> = theirs.iter().map(|a| a.2).collect();
        let core_days: Vec<i64> = days.iter().rev().take(3).copied().collect();
        let mut covered = [false, false]; // lo reshared, hi reshared
        // The link: its newest day's act, and its newest the other way if
        // the days don't cover it. Depth: one act on each of the next two.
        let mut link: Vec<Act> = Vec::new();
        let mut depth: Vec<Act> = Vec::new();
        for (k, &d) in core_days.iter().enumerate() {
            let on: Vec<&Act> = theirs.iter().filter(|a| a.2 == d).collect();
            let pick = on
                .iter()
                .find(|a| !covered[(a.0 != lo) as usize])
                .unwrap_or(&on[0]);
            covered[(pick.0 != lo) as usize] = true;
            if k == 0 {
                link.push(**pick)
            } else {
                depth.push(**pick)
            }
        }
        for (side, done) in covered.into_iter().enumerate() {
            if !done && let Some(a) = theirs.iter().find(|a| (a.0 != lo) as usize == side) {
                link.push(*a);
            }
        }
        for a in &theirs {
            if !link.contains(a) && !depth.contains(a) {
                surplus.push(*a);
            }
        }
        let last = *core_days.first().unwrap();
        depth.sort_by_key(|a| a.2);
        if days.len() >= 3 {
            flags.insert((lo, hi));
        }
        if flags.contains(&(lo, hi)) {
            established.push(Pair {
                last,
                pair: (lo, hi),
                link,
                depth,
            });
        } else {
            let mut core = link;
            core.extend(depth);
            core.sort_by_key(|a| a.2);
            new.push((days.len(), last, core));
        }
    }
    let mut out = Vec::new();
    let mut over = acts.len().saturating_sub(target);
    // Surplus first, oldest first.
    surplus.sort_by_key(|a| (a.2, a.0, a.1));
    for a in surplus {
        if over == 0 {
            return out;
        }
        out.push(a);
        over -= 1;
    }
    if over == 0 {
        return out;
    }
    let n: usize = new.iter().map(|p| p.2.len()).sum();
    let e: usize = established
        .iter()
        .map(|p| p.link.len() + p.depth.len())
        .sum();
    let keep_new = n.min(((reserve * target as f64).ceil() as usize).max(target.saturating_sub(e)));
    let keep_est = e.min(target - keep_new);
    // New: one-day pairs first, then oldest.
    new.sort_by_key(|p| (p.0, p.1));
    let mut drop_new = n - keep_new;
    'new: for (_, _, core) in new {
        for a in core {
            if drop_new == 0 {
                break 'new;
            }
            out.push(a);
            drop_new -= 1;
        }
    }
    // Established: stale pairs (no act in STALE_DAYS) first, oldest first;
    // then as `est` says.
    let mut drop_est = e - keep_est;
    let (mut stale, active): (Vec<_>, Vec<_>) = established
        .into_iter()
        .partition(|p| p.last <= today - STALE_DAYS);
    stale.sort_by_key(|p| (p.last, p.pair));
    for p in stale {
        for a in p.depth.into_iter().chain(p.link) {
            if drop_est == 0 {
                return out;
            }
            out.push(a);
            drop_est -= 1;
        }
    }
    if est == Est::Depth {
        drop_depth(&active, &mut drop_est, &mut out);
        return out;
    }
    let units: Vec<Vec<Act>> = active
        .iter()
        .map(|p| p.depth.iter().chain(&p.link).copied().collect())
        .collect();
    let mut degree: HashMap<Person, usize> = HashMap::new();
    for p in &active {
        *degree.entry(p.pair.0).or_default() += 1;
        *degree.entry(p.pair.1).or_default() += 1;
    }
    let key = |degree: &HashMap<Person, usize>, i: usize| {
        let (lo, hi) = active[i].pair;
        let (x, y) = (degree[&lo] as u64, degree[&hi] as u64);
        let (r, q) = (mix(lo as u64), mix(hi as u64));
        let age = u64::MAX - active[i].last as u64;
        let pair = mix(((lo as u64) << 32) | hi as u64);
        match est {
            Est::Oldest => (age, pair, 0),
            Est::Balance => (x.min(y), x.max(y), pair),
            Est::Shed | Est::Depth => (x.max(y), r.max(q), r.min(q)),
        }
    };
    let mut heap: BinaryHeap<(_, usize)> =
        (0..active.len()).map(|i| (key(&degree, i), i)).collect();
    while drop_est > 0 {
        let Some((k, i)) = heap.pop() else { break };
        let now = key(&degree, i);
        if now != k {
            heap.push((now, i));
            continue;
        }
        for &a in &units[i] {
            if drop_est == 0 {
                break;
            }
            out.push(a);
            drop_est -= 1;
        }
        *degree.get_mut(&active[i].pair.0).unwrap() -= 1;
        *degree.get_mut(&active[i].pair.1).unwrap() -= 1;
    }
    out
}

/// The depth rule over active established pairs. Each pair has two units,
/// its depth (older days) and its link (newest); a link goes only once its
/// depth has. In classes: depth where both people keep another seed, links
/// where both keep another link, someone's last seed, someone's last link.
/// Within a class, shed: the person keeping the most gives one up, to the
/// partner ranked highest.
fn drop_depth(active: &[Pair], drop: &mut usize, out: &mut Vec<Act>) {
    let mut seeds: HashMap<Person, u64> = HashMap::new();
    let mut links: HashMap<Person, u64> = HashMap::new();
    let mut has_depth: Vec<bool> = active.iter().map(|p| !p.depth.is_empty()).collect();
    for (i, p) in active.iter().enumerate() {
        for who in [p.pair.0, p.pair.1] {
            *links.entry(who).or_default() += 1;
            if has_depth[i] {
                *seeds.entry(who).or_default() += 1;
            }
        }
    }
    // (unit is depth, index)
    let key =
        |seeds: &HashMap<Person, u64>, links: &HashMap<Person, u64>, depth: bool, i: usize| {
            let (lo, hi) = active[i].pair;
            let deg = if depth { seeds } else { links };
            let (x, y) = (deg[&lo], deg[&hi]);
            let class = match (depth, x.min(y) > 1) {
                (true, true) => 3,
                (false, true) => 2,
                (true, false) => 1,
                (false, false) => 0,
            };
            let (r, q) = (mix(lo as u64), mix(hi as u64));
            (class, x.max(y), r.max(q), r.min(q))
        };
    let mut heap = BinaryHeap::new();
    for (i, &depth) in has_depth.iter().enumerate() {
        heap.push((key(&seeds, &links, depth, i), depth, i));
    }
    while *drop > 0 {
        let Some((k, depth, i)) = heap.pop() else {
            break;
        };
        let now = key(&seeds, &links, depth, i);
        if now != k {
            heap.push((now, depth, i));
            continue;
        }
        let p = &active[i];
        let unit = if depth { &p.depth } else { &p.link };
        for &a in unit {
            if *drop == 0 {
                return;
            }
            out.push(a);
            *drop -= 1;
        }
        let deg = if depth { &mut seeds } else { &mut links };
        *deg.get_mut(&p.pair.0).unwrap() -= 1;
        *deg.get_mut(&p.pair.1).unwrap() -= 1;
        if depth {
            has_depth[i] = false;
            heap.push((key(&seeds, &links, false, i), false, i));
        }
    }
}

/// The made-up world.
struct World {
    rng: Rng,
    next: Person,
    crowd: Vec<Person>,
    opal_small: Vec<Person>,
    opal_large: Vec<Person>,
    /// Under `@-opal` from day 20: does a new group emerge beside the 50?
    opal_new: Vec<Person>,
    /// Under `@-opal` on days 0–9 only: does it expire?
    opal_gone: Vec<Person>,
    /// Reshares every one of band 2's posts every day.
    prolific: Person,
    arrival: Arrival,
}

impl World {
    fn new(seed: u64, arrival: Arrival) -> Self {
        let mut w = World {
            arrival,
            rng: Rng(seed),
            next: 0,
            crowd: vec![],
            opal_small: vec![],
            opal_large: vec![],
            opal_new: vec![],
            opal_gone: vec![],
            prolific: 0,
        };
        w.crowd = w.people(CROWD);
        w.opal_small = w.people(4);
        w.opal_large = w.people(50);
        w.opal_new = w.people(5);
        w.opal_gone = w.people(8);
        w.prolific = w.people(1)[0];
        w
    }

    fn people(&mut self, n: usize) -> Vec<Person> {
        let out = (self.next..self.next + n as Person).collect();
        self.next += n as Person;
        out
    }

    fn bands(&self) -> usize {
        self.crowd.len().div_ceil(GROUP)
    }

    fn band_members(&self, g: usize) -> Vec<Person> {
        self.crowd[g * GROUP..((g + 1) * GROUP).min(self.crowd.len())].to_vec()
    }

    /// One day's acts, by tag. `floods` are sets resharing each other under
    /// a tag, 5 each a day.
    fn day(&mut self, day: i64, floods: &[(Tag, Vec<Person>)]) -> Vec<(Tag, Act)> {
        let d = BASE + day;
        let n = self.crowd.len();
        let groups = self.bands();
        let rng = &mut self.rng;
        // Each crowd post's tags.
        let mut tags: Vec<Vec<Tag>> = Vec::with_capacity(n);
        for i in 0..n {
            let g = i / GROUP;
            let mut t = vec![band(g)];
            if rng.chance(0.2) {
                t.push(region(g / REGION));
            }
            if rng.chance(0.1) {
                t.push(common(rng.below(3)));
            }
            tags.push(t);
        }
        let mut out = Vec::new();
        for i in 0..n {
            let g = i / GROUP;
            for _ in 0..3 {
                let roll = rng.f64();
                let q = if roll < 0.75 {
                    g * GROUP + rng.below(GROUP)
                } else if roll < 0.95 {
                    let other = (g / REGION * REGION + rng.below(REGION)).min(groups - 1);
                    other * GROUP + rng.below(GROUP)
                } else {
                    rng.below(n)
                }
                .min(n - 1);
                if q != i {
                    for &t in &tags[q] {
                        out.push((t, (self.crowd[i], self.crowd[q], d)));
                    }
                }
            }
        }
        let arrival = self.arrival;
        let mut among = |people: &[Person], k: usize, tag: Tag, out: &mut Vec<_>| {
            for &p in people {
                if arrival.distinct {
                    // As `osp-groups` does: k others, each once, of which a
                    // listing carries the newest `listed`.
                    let mut others: Vec<Person> =
                        people.iter().copied().filter(|&q| q != p).collect();
                    let k = k.min(arrival.listed.unwrap_or(k)).min(others.len());
                    for i in 0..k {
                        let j = i + rng.below(others.len() - i);
                        others.swap(i, j);
                        out.push((tag, (p, others[i], d)));
                    }
                    continue;
                }
                for _ in 0..k {
                    let q = people[rng.below(people.len())];
                    if q != p {
                        out.push((tag, (p, q, d)));
                    }
                }
            }
        };
        among(&self.opal_small, 3, OPAL, &mut out);
        among(&self.opal_large, 10, OPAL, &mut out);
        if arrival.extras && day >= 20 {
            among(&self.opal_new, 2, OPAL, &mut out);
        }
        if arrival.extras && day < 10 {
            among(&self.opal_gone, 3, OPAL, &mut out);
        }
        for (tag, people) in floods {
            among(people, 5, *tag, &mut out);
        }
        if arrival.extras {
            for q in self.band_members(2) {
                out.push((band(2), (self.prolific, q, d)));
            }
        }
        out
    }
}

/// How acts reach the store: the exploration's way, or nearer to how
/// `osp-groups` brings them to a node, to find what makes the two differ.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Arrival {
    /// `@-opal`'s and the floods' reshares go to different people each day,
    /// as `osp-groups` picks them, rather than at random with repeats.
    distinct: bool,
    /// At most this many of a person's reshares a day reach the store: a
    /// listing carries their 5 newest, and the node reads it once a round,
    /// after the day's reshares.
    listed: Option<usize>,
    /// The cases only the exploration has: a new group of 5 and one that
    /// stops, both under `@-opal`, and band 2's prolific resharer.
    extras: bool,
    /// A day's acts arrive in this many parts, in the order of their
    /// resharers as a directory lists them, the store trimmed after each:
    /// the node trims at each pass while it reads.
    parts: usize,
}

impl Arrival {
    const EXPLORED: Arrival = Arrival {
        distinct: false,
        listed: None,
        extras: true,
        parts: 1,
    };
}

/// Every tag's groups as of `today`.
fn groups(store: &Store, today: i64) -> BTreeMap<Tag, Vec<Candidate>> {
    store
        .tags
        .iter()
        .map(|(&tag, acts)| {
            let acts = acts
                .iter()
                .map(|&(r, a, d)| (name(r), name(a), d * 86_400_000));
            (tag, find(links_from_acts(acts, today)))
        })
        .collect()
}

fn name(p: Person) -> String {
    format!("{p:06}")
}

fn names(people: &[Person]) -> Vec<String> {
    let mut v: Vec<String> = people.iter().map(|&p| name(p)).collect();
    v.sort();
    v
}

/// The suggested group under `tag` holding the most of `want`, when it
/// holds at least two thirds of them: (how many, its size).
fn best(
    found: &BTreeMap<Tag, Vec<Candidate>>,
    tag: Tag,
    want: &[String],
) -> Option<(usize, usize)> {
    let set: HashSet<&String> = want.iter().collect();
    found
        .get(&tag)?
        .iter()
        .filter(|c| c.suggested)
        .map(|c| {
            (
                c.members.iter().filter(|m| set.contains(m)).count(),
                c.members.len(),
            )
        })
        .filter(|(shared, _)| *shared * 3 >= want.len() * 2)
        .max_by_key(|&(shared, size)| (shared, Reverse(size)))
}

struct Score {
    found: usize,
    /// Bands with a suggested group of at least 3 of them, two thirds of it
    /// theirs, however little of the band it holds.
    cores: usize,
    covered: f64,
    precision: f64,
    false_in_bands: usize,
    small: String,
    large: String,
    new: String,
    gone: String,
    band0: String,
    band2: String,
}

fn show(b: Option<(usize, usize)>, of: usize) -> String {
    match b {
        Some((shared, size)) if shared == of && size == of => "exact".into(),
        Some((shared, size)) => format!("{shared} of {of} in {size}"),
        None => "no".into(),
    }
}

fn score(world: &World, store: &Store, found: &BTreeMap<Tag, Vec<Candidate>>) -> Score {
    let mut hit = 0;
    let mut cores = 0;
    let mut covered = 0.0;
    let mut precision = 0.0;
    let mut false_in_bands = 0;
    for g in 0..world.bands() {
        let want = names(&world.band_members(g));
        if let Some((shared, size)) = best(found, band(g), &want) {
            hit += 1;
            covered += shared as f64 / want.len() as f64;
            precision += shared as f64 / size as f64;
        }
        let set: HashSet<&String> = want.iter().collect();
        if found.get(&band(g)).is_some_and(|cs| {
            cs.iter().any(|c| {
                let shared = c.members.iter().filter(|m| set.contains(m)).count();
                c.suggested && shared >= 3 && shared * 3 >= c.members.len() * 2
            })
        }) {
            cores += 1;
        }
        false_in_bands += found
            .get(&band(g))
            .map(|cs| {
                cs.iter()
                    .filter(|c| {
                        c.suggested
                            && c.members.iter().filter(|m| set.contains(m)).count() * 3
                                < c.members.len()
                    })
                    .count()
            })
            .unwrap_or(0);
    }
    let kept = |people: &[Person]| {
        let set: HashSet<Person> = people.iter().copied().collect();
        store.tags.get(&OPAL).map_or(0, |acts| {
            acts.iter()
                .filter(|a| set.contains(&a.0) && set.contains(&a.1))
                .count()
        })
    };
    let prolific = store.tags.get(&band(2)).map_or(0, |acts| {
        acts.iter().filter(|a| a.0 == world.prolific).count()
    });
    Score {
        found: hit,
        cores,
        covered: if hit > 0 { covered / hit as f64 } else { 0.0 },
        precision: if hit > 0 { precision / hit as f64 } else { 0.0 },
        false_in_bands,
        small: show(best(found, OPAL, &names(&world.opal_small)), 4),
        large: show(best(found, OPAL, &names(&world.opal_large)), 50),
        new: show(best(found, OPAL, &names(&world.opal_new)), 5),
        gone: format!(
            "{}, {} acts",
            show(best(found, OPAL, &names(&world.opal_gone)), 8),
            kept(&world.opal_gone)
        ),
        band0: show(best(found, band(0), &names(&world.band_members(0))), 20),
        band2: format!(
            "{}, prolific {} of {}",
            show(best(found, band(2), &names(&world.band_members(2))), 20),
            prolific,
            store.tags.get(&band(2)).map_or(0, |a| a.len())
        ),
    }
}

fn line(order: Order, day: i64, store: &Store, s: &Score) -> String {
    format!(
        "| {} | {day} | {} | {} ({:.0}%) | {} | {:.0}% | {:.0}% | {} | {} | {} | {} | {} | {} | {} |",
        order.name(),
        store.len(),
        s.found,
        100.0 * s.found as f64 / 248.0,
        s.cores,
        100.0 * s.covered,
        100.0 * s.precision,
        s.false_in_bands,
        s.small,
        s.large,
        s.new,
        s.gone,
        s.band0,
        s.band2,
    )
}

const HEADER: &str = "| Order | Day | Acts | Bands found | Cores found | Coverage | Precision | Outsider groups in bands | Opal 4 | Opal 50 | Opal new 5 | Opal gone 8 | band0 (burst) | band2 (prolific) |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |";

/// Runs one order through the month and the floods, printing a table.
fn run(order: Order, seed: u64) -> (Vec<String>, Vec<String>) {
    run_with(order, seed, Arrival::EXPLORED, true)
}

fn run_with(
    order: Order,
    seed: u64,
    arrival: Arrival,
    with_floods: bool,
) -> (Vec<String>, Vec<String>) {
    let mut world = World::new(seed, arrival);
    let mut store = Store::default();
    let mut rows = Vec::new();
    // Burst: 300 new keys under band 0's tag, on day 25 only.
    let burst = world.people(300);
    for day in 0..DAYS {
        let floods = if day == 25 {
            vec![(band(0), burst.clone())]
        } else {
            vec![]
        };
        let mut acts = world.day(day, &floods);
        if arrival.parts > 1 {
            // A directory lists people in the order they were made.
            acts.sort_by_key(|(_, a)| a.0);
        }
        let per = acts.len().div_ceil(arrival.parts.max(1)).max(1);
        for part in acts.chunks(per) {
            for &(tag, act) in part {
                store.add(tag, act);
            }
            store.trim(BASE + day, order);
        }
        if [5, 10, 20, 23, 25, 26, 30].contains(&day) {
            let found = groups(&store, BASE + day);
            if std::env::var("OSP_DEBUG").is_ok() && day == 30 {
                let acts = &store.tags[&OPAL];
                let small: HashSet<Person> = world.opal_small.iter().copied().collect();
                let large: HashSet<Person> = world.opal_large.iter().copied().collect();
                let mut pairs: BTreeMap<(Person, Person), BTreeSet<i64>> = BTreeMap::new();
                for &(r, a, d) in acts {
                    pairs.entry((r.min(a), r.max(a))).or_default().insert(d);
                }
                let of = |set: &HashSet<Person>| {
                    let ps: Vec<_> = pairs
                        .iter()
                        .filter(|(p, _)| set.contains(&p.0) && set.contains(&p.1))
                        .collect();
                    (
                        ps.len(),
                        ps.iter().filter(|(_, d)| d.len() >= 3).count(),
                        ps.iter().map(|(_, d)| d.len()).sum::<usize>(),
                    )
                };
                let cands: Vec<String> = found[&OPAL]
                    .iter()
                    .map(|c| {
                        format!(
                            "{}p/{}d/{}f/{}",
                            c.members.len(),
                            c.days,
                            c.founders.len(),
                            c.suggested
                        )
                    })
                    .collect();
                println!(
                    "DEBUG30 {}: opal {} acts; small (pairs, 3-day, days) {:?}; large {:?}; {:?}",
                    order.name(),
                    acts.len(),
                    of(&small),
                    of(&large),
                    cands
                );
            }
            rows.push(line(order, day, &store, &score(&world, &store, &found)));
        }
    }
    if !with_floods {
        return (rows, Vec::new());
    }
    // Floods from the day-30 store, 3 days each.
    let mut flood_rows = Vec::new();
    let before: BTreeMap<Tag, usize> = store.tags.iter().map(|(t, a)| (*t, a.len())).collect();
    let mut floods: Vec<(&str, Vec<Flood>)> = Vec::new();
    floods.push((
        "5,000 keys under region 0",
        vec![(region(0), world.people(5_000))],
    ));
    floods.push((
        "5,000 keys under band 1",
        vec![(band(1), world.people(5_000))],
    ));
    let mut many = Vec::new();
    for i in 0..5_000 {
        many.push((10_000 + i as Tag, world.people(3)));
    }
    floods.push(("5,000 tags of 3", many));
    for (what, flood) in floods {
        let mut world2 = World {
            rng: Rng(seed ^ 0xf1),
            next: world.next,
            crowd: world.crowd.clone(),
            opal_small: world.opal_small.clone(),
            opal_large: world.opal_large.clone(),
            opal_new: world.opal_new.clone(),
            opal_gone: world.opal_gone.clone(),
            prolific: world.prolific,
            arrival: world.arrival,
        };
        let mut s = store.clone();
        for day in DAYS..DAYS + FLOOD_DAYS {
            for (tag, act) in world2.day(day, &flood) {
                s.add(tag, act);
            }
            s.trim(BASE + day, order);
        }
        let today = BASE + DAYS + FLOOD_DAYS - 1;
        let found = groups(&s, today);
        let sc = score(&world2, &s, &found);
        let lost: Vec<usize> = before
            .iter()
            .filter(|(t, _)| **t < 10_000)
            .map(|(t, n)| n.saturating_sub(s.tags.get(t).map_or(0, |a| a.len())))
            .collect();
        let band1 = show(best(&found, band(1), &names(&world2.band_members(1))), 20);
        if std::env::var("OSP_DEBUG").is_ok() && what.starts_with("5,000 tags") {
            for tag in [band(5), OPAL] {
                let acts = &s.tags[&tag];
                let mut pairs: BTreeMap<(Person, Person), BTreeSet<i64>> = BTreeMap::new();
                for &(r, a, d) in acts {
                    pairs.entry((r.min(a), r.max(a))).or_default().insert(d);
                }
                let est = pairs.values().filter(|d| d.len() >= 3).count();
                let cands: Vec<String> = found[&tag]
                    .iter()
                    .map(|c| {
                        format!(
                            "{}p/{}d/{}f/{}",
                            c.members.len(),
                            c.days,
                            c.founders.len(),
                            c.suggested
                        )
                    })
                    .collect();
                println!(
                    "DEBUG {} tag {tag}: {} acts, {} pairs, {} established; {:?}",
                    order.name(),
                    acts.len(),
                    pairs.len(),
                    est,
                    cands
                );
            }
        }
        flood_rows.push(format!(
            "| {} | {what} | {} ({:.0}%) | {} | {} | {} | {} | most lost by a real tag {} |",
            order.name(),
            sc.found,
            100.0 * sc.found as f64 / 248.0,
            sc.cores,
            band1,
            sc.small,
            sc.large,
            lost.iter().max().unwrap_or(&0),
        ));
    }
    (rows, flood_rows)
}

#[test]
#[ignore]
fn explore_drop_order() {
    let seed = std::env::var("OSP_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(46);
    let mut orders = vec![Order::Unlimited, Order::Resharer, Order::Production];
    for est in [Est::Oldest, Est::Balance, Est::Shed, Est::Depth] {
        orders.push(Order::Relationship { reserve: 0.25, est });
    }
    for reserve in [0.0, 0.5] {
        orders.push(Order::Relationship {
            reserve,
            est: Est::Depth,
        });
    }
    let results: Vec<_> = std::thread::scope(|s| {
        let handles: Vec<_> = orders
            .iter()
            .map(|&o| s.spawn(move || run(o, seed)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    println!("\nSeed {seed}. 248 bands (the last of 6).\n\n{HEADER}");
    for (rows, _) in &results {
        for r in rows {
            println!("{r}");
        }
    }
    println!("\nFloods, 3 days from day 30:\n");
    println!(
        "| Order | Flood | Bands found | Cores found | band1 | Opal 4 | Opal 50 | Loss |\n| --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for (_, floods) in &results {
        for r in floods {
            println!("{r}");
        }
    }
}

/// Why do the nodes keep `@-opal`'s 50 as a group of 36 where the
/// exploration kept 47 (P12 3.4, the rerun on the relationship order)? The
/// node's order, unchanged, with acts arriving more and more as
/// `osp-groups` brings them: every 5 of a day's acts are the store's, then
/// trims while they arrive. Ignored: run by hand,
///
/// ```text
/// cargo test -p osp-node --lib --release groups::drop_order::explore_arrival -- --ignored --nocapture
/// ```
#[test]
#[ignore]
fn explore_arrival() {
    let seed = std::env::var("OSP_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(46);
    let harness = Arrival {
        distinct: true,
        listed: None,
        extras: false,
        parts: 1,
    };
    let ways: Vec<(&str, Arrival)> = vec![
        ("as explored", Arrival::EXPLORED),
        ("the harness's world, whole days", harness),
        (
            "listings carry 5 a day",
            Arrival {
                listed: Some(5),
                ..harness
            },
        ),
        (
            "trimmed 10 times while a day arrives",
            Arrival {
                parts: 10,
                ..harness
            },
        ),
        (
            "trimmed 100 times while a day arrives",
            Arrival {
                parts: 100,
                ..harness
            },
        ),
        (
            "5 a day, trimmed 100 times",
            Arrival {
                listed: Some(5),
                parts: 100,
                ..harness
            },
        ),
    ];
    let results: Vec<_> = std::thread::scope(|s| {
        let handles: Vec<_> = ways
            .iter()
            .map(|&(_, a)| s.spawn(move || run_with(Order::Production, seed, a, false)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    println!("\nSeed {seed}, the node's order, day 30.\n");
    println!("| Arrival | {}", &HEADER[2..HEADER.find('\n').unwrap()]);
    println!("| --- {}", &HEADER[HEADER.find('\n').unwrap() + 1..]);
    for ((what, _), (rows, _)) in ways.iter().zip(&results) {
        for r in rows.iter().filter(|r| r.contains("| 30 |")) {
            println!("| {what} {r}");
        }
    }
}
