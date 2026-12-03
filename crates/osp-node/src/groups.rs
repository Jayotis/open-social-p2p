//! Emerging groups under an `@-` tag (ADR 0046 §3.3).
//!
//! Alice, Jimmy and Kim keep resharing each other's `@-gold` posts. Each
//! reshare is an act between two people under `@-gold`, and
//! [`Db::tag_links`](crate::db::Db::tag_links) weighs a pair's acts into a
//! link. This module finds groups in those links by seed expansion: start
//! from a strong pair and grow, then check what grew. Growing adds whoever
//! is linked to at least two of the group and makes it more closed on
//! itself: a larger share of its members' weight stays inside. Checking
//! drops members who give it less than a third of their own weight. So ten
//! prospectors who all reshare each other evenly grow into one group, while
//! an investor with a couple of weak links to them doesn't join. Unlike the
//! Universe's Louvain (`cluster.rs`), one person can be in several groups:
//! Dana, who reshares both prospectors and investors, joins both.
//!
//! The expansion is pure, over one tag's links. The pass every
//! [`PASS_EVERY`] ([`Runner`]) reads the due tags, expands them within a time
//! budget, and keeps the result through `db::groups`. A group is only ever a
//! suggestion to the owner: it names nobody a member or founder and sends
//! nothing.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Result;
use tracing::{debug, warn};

use crate::{
    db::{Db, day_of, evidence::EvidenceLimits, now_ms, tags::TagLink},
    node::Core,
};

#[cfg(test)]
mod drop_order;
#[cfg(any(test, feature = "sim"))]
pub mod probe;

/// Each person keeps only their this many strongest links under a tag, and
/// a link stays when it's among the strongest of both its people, so one
/// prolific person can't fill a tag's graph. As many as a full group of
/// [`MAX_PEOPLE`] has, so a group where everyone reshares everyone keeps
/// all its links.
pub const KEEP_LINKS_EACH: usize = MAX_PEOPLE;

/// Most links in a tag's graph; past it the links whose last act is oldest
/// go.
pub const MAX_LINKS: usize = 20_000;

/// A link seeds a group when it has acts on this many different days.
pub const SEED_DAYS: usize = 3;

/// Someone joins a growing group only when linked to at least this many of
/// its members, and when they make it more closed on itself.
pub const JOIN_LINKS: usize = 2;

/// Once a group has grown, a member stays when at least this share of their
/// weight under the tag goes to it.
pub const MEMBER_SHARE: f64 = 1.0 / 3.0;

/// Most people in a group.
pub const MAX_PEOPLE: usize = 200;

/// Two groups sharing at least this share of their people (Jaccard) are
/// one: the larger is kept. As a fraction `num / den`.
pub const MERGE_OVERLAP: (usize, usize) = (2, 3);

/// The smallest group kept between passes. Smaller ones are only seed pairs
/// nobody joined, and could never be suggested.
pub const KEEP_PEOPLE: usize = 3;

/// A group is suggested with at least this many people…
pub const SUGGEST_PEOPLE: usize = 3;

/// …acts inside it on this many different days…
pub const SUGGEST_DAYS: usize = 3;

/// …at least this many of them left with any one pair's acts left out, so
/// one pair can't carry a group…
pub const SUGGEST_DAYS_WITHOUT_ONE_PAIR: usize = 2;

/// …and this many potential founders.
pub const SUGGEST_FOUNDERS: usize = 3;

/// A potential founder has a tagged post another member reshared, links to
/// this many other members…
pub const FOUNDER_LINKS: usize = 2;

/// …and acts inside the group on this many different days.
pub const FOUNDER_DAYS: usize = 2;

/// How often the pass runs, and how long after the node starts the first
/// one does.
pub const PASS_EVERY: Duration = Duration::from_secs(10 * 60);

/// How long a pass may work. Checked between tags and between seeds.
pub const PASS_BUDGET: Duration = Duration::from_secs(2);

/// Keeps each person's [`KEEP_LINKS_EACH`] strongest links (a link stays
/// when both its people keep it), then at most [`MAX_LINKS`], dropping those
/// whose last act is oldest. Sorted by pair, as given.
pub fn prune(links: Vec<TagLink>) -> Vec<TagLink> {
    // Each person's links, strongest first; ties to the other's identity.
    let mut by_person: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, link) in links.iter().enumerate() {
        by_person.entry(&link.a).or_default().push(i);
        by_person.entry(&link.b).or_default().push(i);
    }
    let mut kept_by = vec![0u8; links.len()];
    for (person, mut theirs) in by_person {
        let other = |i: usize| -> &str {
            if links[i].a == person {
                &links[i].b
            } else {
                &links[i].a
            }
        };
        theirs.sort_by(|&x, &y| {
            links[y]
                .weight
                .total_cmp(&links[x].weight)
                .then_with(|| other(x).cmp(other(y)))
        });
        for &i in theirs.iter().take(KEEP_LINKS_EACH) {
            kept_by[i] += 1;
        }
    }
    let mut kept: Vec<TagLink> = links
        .into_iter()
        .zip(kept_by)
        .filter(|(_, by)| *by == 2)
        .map(|(link, _)| link)
        .collect();
    if kept.len() > MAX_LINKS {
        kept.sort_by(|x, y| {
            y.last_day()
                .cmp(&x.last_day())
                .then_with(|| y.weight.total_cmp(&x.weight))
                .then_with(|| (&x.a, &x.b).cmp(&(&y.a, &y.b)))
        });
        kept.truncate(MAX_LINKS);
        kept.sort_by(|x, y| (&x.a, &x.b).cmp(&(&y.a, &y.b)));
    }
    kept
}

/// One link in a [`Graph`], its people by number.
struct Edge {
    a: u32,
    b: u32,
    weight: f64,
    days: Vec<i64>,
    a_reshared: bool,
    b_reshared: bool,
}

/// One tag's links, pruned, with people numbered in identity order.
pub struct Graph {
    people: Vec<String>,
    edges: Vec<Edge>,
    /// Each person's `(other, edge)`s.
    adjacent: Vec<Vec<(u32, u32)>>,
    /// Each person's total weight under the tag.
    total: Vec<f64>,
    /// The edges that seed, strongest first.
    seeds: Vec<u32>,
}

impl Graph {
    /// The graph of `links` after [`prune`]. The links are sorted by pair
    /// first, so the order they came in changes nothing.
    pub fn new(mut links: Vec<TagLink>) -> Self {
        links.sort_by(|x, y| (&x.a, &x.b).cmp(&(&y.a, &y.b)));
        let links = prune(links);
        let mut people: Vec<String> = links
            .iter()
            .flat_map(|l| [l.a.clone(), l.b.clone()])
            .collect();
        people.sort();
        people.dedup();
        let number = |id: &str| people.binary_search_by(|p| p.as_str().cmp(id)).unwrap() as u32;
        let edges: Vec<Edge> = links
            .into_iter()
            .map(|l| Edge {
                a: number(&l.a),
                b: number(&l.b),
                weight: l.weight,
                days: l.days,
                a_reshared: l.a_reshared,
                b_reshared: l.b_reshared,
            })
            .collect();
        let mut adjacent = vec![Vec::new(); people.len()];
        let mut total = vec![0.0; people.len()];
        for (i, e) in edges.iter().enumerate() {
            adjacent[e.a as usize].push((e.b, i as u32));
            adjacent[e.b as usize].push((e.a, i as u32));
            total[e.a as usize] += e.weight;
            total[e.b as usize] += e.weight;
        }
        let mut seeds: Vec<u32> = (0..edges.len() as u32)
            .filter(|&i| edges[i as usize].days.len() >= SEED_DAYS)
            .collect();
        // Strongest first; ties in pair order, which is the edges' order.
        seeds.sort_by(|&x, &y| {
            edges[y as usize]
                .weight
                .total_cmp(&edges[x as usize].weight)
                .then(x.cmp(&y))
        });
        Self {
            people,
            edges,
            adjacent,
            total,
            seeds,
        }
    }
}

/// Seed expansion over one tag, which can stop between seeds and go on
/// later from the seed it reached.
#[derive(Default)]
pub struct Expansion {
    next_seed: usize,
    /// The groups so far, each sorted, in the order they were grown.
    groups: Vec<Vec<u32>>,
    /// Each person's groups, by index in `groups`.
    member_of: HashMap<u32, Vec<u32>>,
}

impl Expansion {
    /// Grows groups from the seeds still to do, checking `out_of_time` after
    /// each. True when every seed is done; false when it stopped early.
    pub fn run(&mut self, graph: &Graph, out_of_time: &mut dyn FnMut() -> bool) -> bool {
        while let Some(&seed) = graph.seeds.get(self.next_seed) {
            self.next_seed += 1;
            let edge = &graph.edges[seed as usize];
            let together = match (self.member_of.get(&edge.a), self.member_of.get(&edge.b)) {
                (Some(x), Some(y)) => x.iter().any(|g| y.contains(g)),
                _ => false,
            };
            if !together {
                let group = grow(graph, edge.a, edge.b);
                let index = self.groups.len() as u32;
                for &person in &group {
                    self.member_of.entry(person).or_default().push(index);
                }
                self.groups.push(group);
            }
            if self.next_seed < graph.seeds.len() && out_of_time() {
                return false;
            }
        }
        true
    }

    /// The groups found, once [`Expansion::run`] is done: overlapping ones
    /// merged, small ones left out, sorted by members.
    pub fn candidates(&self, graph: &Graph) -> Vec<Candidate> {
        // Larger first; ties to the one grown first.
        let mut order: Vec<usize> = (0..self.groups.len()).collect();
        order.sort_by(|&x, &y| {
            self.groups[y]
                .len()
                .cmp(&self.groups[x].len())
                .then(x.cmp(&y))
        });
        let mut kept: Vec<&Vec<u32>> = Vec::new();
        for i in order {
            let group = &self.groups[i];
            if group.len() < KEEP_PEOPLE {
                continue;
            }
            let (num, den) = MERGE_OVERLAP;
            if !kept.iter().any(|k| overlaps(k, group, num, den)) {
                kept.push(group);
            }
        }
        let mut found: Vec<Candidate> = kept.into_iter().map(|g| candidate(graph, g)).collect();
        found.sort_by(|x, y| x.members.cmp(&y.members));
        found
    }
}

/// The group grown from the seed pair `a`, `b`, then checked. Sorted.
///
/// Growing: the group's fitness is the share of its members' weight that
/// stays inside it (each link inside counts for both its people). Of those
/// linked to at least [`JOIN_LINKS`] members, whoever raises the fitness
/// most joins, ties to the most weight to the group, then the lower
/// identity, until nobody raises it or the group has [`MAX_PEOPLE`]. Nobody
/// is asked for a share of their own weight while the group is still small,
/// so an even group of any size grows whole. Someone from another group
/// with a few weak links to this one brings all their other links with
/// them, which lowers the fitness, so they stay out.
///
/// Checking: a member giving the grown group less than [`MEMBER_SHARE`] of
/// their weight leaves, again until nobody does.
fn grow(graph: &Graph, a: u32, b: u32) -> Vec<u32> {
    let mut members = vec![a, b];
    // Those next to the group: links to it, and weight to it.
    let mut near: HashMap<u32, (usize, f64)> = HashMap::new();
    let add = |person: u32, members: &[u32], near: &mut HashMap<u32, (usize, f64)>| {
        near.remove(&person);
        for &(other, edge) in &graph.adjacent[person as usize] {
            if !members.contains(&other) {
                let entry = near.entry(other).or_default();
                entry.0 += 1;
                entry.1 += graph.edges[edge as usize].weight;
            }
        }
    };
    add(a, &members, &mut near);
    add(b, &members, &mut near);
    // Twice the weight inside, and all the members' weight.
    let seed = near_weight(graph, a, b);
    let mut inside = 2.0 * seed;
    let mut all = graph.total[a as usize] + graph.total[b as usize];
    while members.len() < MAX_PEOPLE {
        let fitness = inside / all;
        let best = near
            .iter()
            .filter(|&(_, &(links, _))| links >= JOIN_LINKS)
            .map(|(&p, &(_, weight))| {
                let after = (inside + 2.0 * weight) / (all + graph.total[p as usize]);
                (after, weight, p)
            })
            .filter(|&(after, _, _)| after > fitness + 1e-12)
            .max_by(|x, y| {
                x.0.total_cmp(&y.0)
                    .then(x.1.total_cmp(&y.1))
                    .then(y.2.cmp(&x.2))
            });
        let Some((_, weight, person)) = best else {
            break;
        };
        members.push(person);
        inside += 2.0 * weight;
        all += graph.total[person as usize];
        add(person, &members, &mut near);
    }
    members.sort_unstable();
    loop {
        let leaving: Vec<u32> = members
            .iter()
            .copied()
            .filter(|&p| {
                let to_group: f64 = graph.adjacent[p as usize]
                    .iter()
                    .filter(|(other, _)| members.binary_search(other).is_ok())
                    .map(|&(_, edge)| graph.edges[edge as usize].weight)
                    .sum();
                to_group < graph.total[p as usize] * MEMBER_SHARE - 1e-12
            })
            .collect();
        if leaving.is_empty() {
            return members;
        }
        members.retain(|p| !leaving.contains(p));
    }
}

/// The weight of the link between `a` and `b`, if any.
fn near_weight(graph: &Graph, a: u32, b: u32) -> f64 {
    graph.adjacent[a as usize]
        .iter()
        .find(|&&(other, _)| other == b)
        .map_or(0.0, |&(_, edge)| graph.edges[edge as usize].weight)
}

/// Whether sorted `x` and `y` share at least `num / den` of their people.
fn overlaps<T: Ord>(x: &[T], y: &[T], num: usize, den: usize) -> bool {
    let (shared, all) = jaccard(x, y);
    shared * den >= all * num
}

/// The people sorted `x` and `y` share, and all of theirs.
pub fn jaccard<T: Ord>(x: &[T], y: &[T]) -> (usize, usize) {
    let (mut i, mut j, mut shared) = (0, 0, 0);
    while i < x.len() && j < y.len() {
        match x[i].cmp(&y[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    (shared, x.len() + y.len() - shared)
}

/// A group found under one tag.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// Identities, sorted.
    pub members: Vec<String>,
    /// The potential founders, sorted.
    pub founders: Vec<String>,
    /// Different days with an act inside the group.
    pub days: usize,
    /// The day of its last act inside the group.
    pub last_day: i64,
    /// Whether it's shown to the owner.
    pub suggested: bool,
}

fn candidate(graph: &Graph, group: &[u32]) -> Candidate {
    let inside = |p: u32| group.binary_search(&p).is_ok();
    // Edges inside the group, and how many of them have an act each day.
    let mut edges = Vec::new();
    let mut on_day: HashMap<i64, usize> = HashMap::new();
    for &p in group {
        for &(other, edge) in &graph.adjacent[p as usize] {
            if other > p && inside(other) {
                edges.push(edge);
                for &day in &graph.edges[edge as usize].days {
                    *on_day.entry(day).or_default() += 1;
                }
            }
        }
    }
    let days = on_day.len();
    // The days left when the pair that alone holds the most of them is left
    // out.
    let without_one_pair = edges
        .iter()
        .map(|&e| {
            let alone = graph.edges[e as usize]
                .days
                .iter()
                .filter(|d| on_day[d] == 1)
                .count();
            days - alone
        })
        .min()
        .unwrap_or(0);
    let founders: Vec<String> = group
        .iter()
        .filter(|&&p| {
            let mut reshared = false;
            let mut links = 0;
            let mut days: Vec<i64> = Vec::new();
            for &(other, edge) in &graph.adjacent[p as usize] {
                if !inside(other) {
                    continue;
                }
                let e = &graph.edges[edge as usize];
                links += 1;
                reshared |= if e.a == p { e.a_reshared } else { e.b_reshared };
                days.extend(&e.days);
            }
            days.sort_unstable();
            days.dedup();
            reshared && links >= FOUNDER_LINKS && days.len() >= FOUNDER_DAYS
        })
        .map(|&p| graph.people[p as usize].clone())
        .collect();
    let last_day = on_day.keys().copied().max().unwrap_or(i64::MIN);
    let suggested = group.len() >= SUGGEST_PEOPLE
        && days >= SUGGEST_DAYS
        && without_one_pair >= SUGGEST_DAYS_WITHOUT_ONE_PAIR
        && founders.len() >= SUGGEST_FOUNDERS;
    Candidate {
        members: group
            .iter()
            .map(|&p| graph.people[p as usize].clone())
            .collect(),
        founders,
        days,
        last_day,
        suggested,
    }
}

/// The groups in `links`, expanded in one go.
#[cfg(any(test, feature = "sim"))]
pub fn find(links: Vec<TagLink>) -> Vec<Candidate> {
    let graph = Graph::new(links);
    let mut expansion = Expansion::default();
    expansion.run(&graph, &mut || false);
    expansion.candidates(&graph)
}

/// A tag cut off by the time limit, to go on with in the next pass if its
/// evidence hasn't changed.
struct Resume {
    tag: String,
    links: Vec<TagLink>,
    graph: Graph,
    expansion: Expansion,
}

/// The pass's state between runs: a cut-off tag, the day due tags were
/// last marked for fading, and the kept evidence's limits.
#[derive(Default)]
pub struct Runner {
    resume: Option<Resume>,
    marked_day: Option<i64>,
    pub limits: EvidenceLimits,
}

/// What a pass did.
#[derive(Debug, Default, PartialEq)]
pub struct PassReport {
    /// Tags evaluated to the end.
    pub tags: usize,
    /// Whether a tag was cut off by the time limit.
    pub cut_off: bool,
}

impl Runner {
    /// One pass: the kept evidence is trimmed to its limits, once a day
    /// every tag with a group is marked (weights fade as days pass even when
    /// nothing arrives), then due tags are evaluated, oldest mark first,
    /// until `out_of_time`.
    pub fn pass(&mut self, db: &Db, out_of_time: &mut dyn FnMut() -> bool) -> Result<PassReport> {
        db.trim_evidence(&self.limits)?;
        let today = day_of(now_ms());
        if self.marked_day != Some(today) {
            db.mark_tag_groups_due()?;
            self.marked_day = Some(today);
        }
        let mut report = PassReport::default();
        while let Some((tag, since, links)) = db.take_due_tag()? {
            let mut work = match self.resume.take() {
                Some(r) if r.tag == tag && r.links == links => r,
                _ => Resume {
                    tag,
                    graph: Graph::new(links.clone()),
                    links,
                    expansion: Expansion::default(),
                },
            };
            if !work.expansion.run(&work.graph, out_of_time) {
                db.mark_tag_due_again(&work.tag, since)?;
                debug!(tag = work.tag, "tag groups cut off; resuming next pass");
                self.resume = Some(work);
                report.cut_off = true;
                break;
            }
            let found = work.expansion.candidates(&work.graph);
            db.save_tag_groups(&work.tag, &found)?;
            report.tags += 1;
            if out_of_time() {
                break;
            }
        }
        Ok(report)
    }
}

/// Runs a pass every [`PASS_EVERY`] (`SimSettings::groups_every`) on a
/// blocking thread, each for at most
/// [`PASS_BUDGET`]. A pass only reads and writes the database.
pub(crate) async fn pass_loop(core: Arc<Core>) {
    let mut runner = Some(Runner::default());
    loop {
        tokio::time::sleep(core.sim.groups_every).await;
        let Some(mut r) = runner.take() else { return };
        let db = core.db.clone();
        let done = tokio::task::spawn_blocking(move || {
            let started = Instant::now();
            let result = r.pass(&db, &mut || started.elapsed() >= PASS_BUDGET);
            (r, result, started.elapsed())
        })
        .await;
        match done {
            Ok((r, result, took)) => {
                runner = Some(r);
                match result {
                    Ok(report) if report.tags > 0 || report.cut_off => {
                        debug!(?report, ?took, "emerging groups pass")
                    }
                    Ok(_) => {}
                    Err(e) => warn!("finding emerging groups: {e:#}"),
                }
            }
            Err(e) => {
                warn!("the emerging groups pass stopped: {e}");
                runner = Some(Runner::default());
            }
        }
    }
}

/// Discover's pages (ADR 0046 §3.5): `items`, newest activity first, cut
/// into pages of at most `size` with at most `per_tag` of one tag on a
/// page. A group over its tag's share waits for a later page, where it
/// keeps its place ahead of newer ones. A page that still has room once
/// every other tag's groups are on it takes the waiting ones, so the share
/// never leaves a page short. Each page keeps the order `items` came in.
pub fn discover_pages<T>(
    items: Vec<T>,
    tag: impl Fn(&T) -> &str,
    size: usize,
    per_tag: usize,
) -> Vec<Vec<T>> {
    let size = size.max(1);
    let mut left: Vec<usize> = (0..items.len()).collect();
    let mut pages: Vec<Vec<usize>> = Vec::new();
    while !left.is_empty() {
        let mut page = Vec::new();
        let mut over = Vec::new();
        let mut on_page: HashMap<&str, usize> = HashMap::new();
        for &i in &left {
            let n = on_page.entry(tag(&items[i])).or_default();
            if page.len() < size && *n < per_tag {
                *n += 1;
                page.push(i);
            } else {
                over.push(i);
            }
        }
        let room = size - page.len();
        let filled = over.len().min(room);
        page.extend(over.drain(..filled));
        page.sort_unstable();
        pages.push(page);
        left = over;
    }
    let mut slots: Vec<Option<T>> = items.into_iter().map(Some).collect();
    pages
        .into_iter()
        .map(|p| p.into_iter().filter_map(|i| slots[i].take()).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{DAY_MS, tags::links_from_acts};

    /// Pages of `(tag, n)` items, as their numbers.
    fn paged(items: &[(&str, u32)], size: usize, per_tag: usize) -> Vec<Vec<u32>> {
        discover_pages(items.to_vec(), |x| x.0, size, per_tag)
            .into_iter()
            .map(|p| p.into_iter().map(|x| x.1).collect())
            .collect()
    }

    /// Kim's node suggests five `@-gold` groups, all busier than the rest:
    /// the first page holds three of them and the other tags' groups, and
    /// the two left over lead the next page.
    #[test]
    fn discover_pages_hold_few_of_one_tag() {
        let items = [
            ("gold", 1),
            ("gold", 2),
            ("gold", 3),
            ("gold", 4),
            ("gold", 5),
            ("opal", 6),
            ("jade", 7),
            ("ruby", 8),
            ("ruby", 9),
            ("onyx", 10),
        ];
        assert_eq!(
            paged(&items, 6, 3),
            vec![vec![1, 2, 3, 6, 7, 8], vec![4, 5, 9, 10]]
        );
    }

    /// With no other tag left, the share doesn't leave a page short: one
    /// tag's ten groups are one page, and a page of five is full.
    #[test]
    fn discover_pages_fill_when_one_tag_is_left() {
        let gold: Vec<_> = (1..=10).map(|n| ("gold", n)).collect();
        assert_eq!(paged(&gold, 50, 3), vec![(1..=10).collect::<Vec<_>>()]);
        assert_eq!(
            paged(&gold, 5, 3),
            vec![vec![1, 2, 3, 4, 5], vec![6, 7, 8, 9, 10]]
        );
        let mut items = gold.clone();
        items.push(("opal", 11));
        assert_eq!(
            paged(&items, 50, 3),
            vec![(1..=11).collect::<Vec<_>>()],
            "the waiting groups fill the page once opal's is on it"
        );
    }

    /// Every group is on exactly one page, and no page is over its size.
    #[test]
    fn discover_pages_cover_every_group_once() {
        let tags = ["gold", "opal", "jade"];
        let items: Vec<_> = (0..200u32)
            .map(|n| (tags[(n % 7 % 3) as usize], n))
            .collect();
        let pages = paged(&items, 50, 3);
        assert!(pages.iter().all(|p| !p.is_empty() && p.len() <= 50));
        let mut all: Vec<u32> = pages.concat();
        all.sort_unstable();
        assert_eq!(all, (0..200).collect::<Vec<_>>());
        assert!(paged(&[], 50, 3).is_empty());
    }

    const TODAY: i64 = 20_000;

    /// Links from acts `(resharer, author, days ago)`.
    fn links(acts: &[(&str, &str, i64)]) -> Vec<TagLink> {
        links_from_acts(
            acts.iter()
                .map(|&(x, y, ago)| (x.to_string(), y.to_string(), (TODAY - ago) * DAY_MS)),
            TODAY,
        )
    }

    /// Everyone in `people` resharing everyone else's posts on each of
    /// `days` (days ago).
    fn clique(people: &[String], days: &[i64], acts: &mut Vec<(String, String, i64)>) {
        for x in people {
            for y in people {
                if x != y {
                    for &d in days {
                        acts.push((x.clone(), y.clone(), d));
                    }
                }
            }
        }
    }

    fn find_in(acts: &[(String, String, i64)]) -> Vec<Candidate> {
        let acts: Vec<(&str, &str, i64)> = acts
            .iter()
            .map(|(x, y, d)| (x.as_str(), y.as_str(), *d))
            .collect();
        find(links(&acts))
    }

    fn names(prefix: &str, n: usize) -> Vec<String> {
        (0..n).map(|i| format!("{prefix}{i:02}")).collect()
    }

    /// Prospectors and investors share `@-gold`; Dana reshares both and is
    /// in both groups. Neither group pulls in the other.
    #[test]
    fn two_groups_under_one_tag_share_a_bridge() {
        let (pros, inv) = (names("p", 8), names("i", 8));
        let mut acts = Vec::new();
        clique(&pros, &[1, 4, 8], &mut acts);
        clique(&inv, &[2, 5, 9], &mut acts);
        for other in pros[..3].iter().chain(&inv[..3]) {
            for d in [3, 6, 10] {
                acts.push(("dana".into(), other.clone(), d));
                acts.push((other.clone(), "dana".into(), d));
            }
        }
        let found = find_in(&acts);
        assert_eq!(found.len(), 2, "{found:?}");
        for (group, side) in found.iter().zip([&inv, &pros]) {
            let mut want = side.clone();
            want.push("dana".into());
            want.sort();
            assert_eq!(group.members, want);
            assert!(group.suggested);
            assert_eq!(group.founders, want);
        }
    }

    /// One author with 50 resharers who don't reshare each other: no
    /// group with more than the author and one resharer, so none is kept.
    #[test]
    fn a_star_gives_no_group() {
        let mut acts = Vec::new();
        for r in names("r", 50) {
            for d in [1, 3, 5, 7] {
                acts.push((r.clone(), "author".to_string(), d));
            }
        }
        assert!(find_in(&acts).is_empty());
    }

    /// Two days of acts never seed, and a group isn't suggested when one
    /// pair carries its days or when its founders acted on one day.
    #[test]
    fn thin_evidence_isnt_suggested() {
        let people = names("a", 5);
        let mut acts = Vec::new();
        clique(&people, &[1, 2], &mut acts);
        assert!(find_in(&acts).is_empty());

        // Alice and Bob reshare each other on three days; Carol and Dan
        // join on one of them.
        let acts = links(&[
            ("alice", "bob", 1),
            ("bob", "alice", 2),
            ("alice", "bob", 3),
            ("carol", "alice", 1),
            ("carol", "bob", 1),
            ("dan", "alice", 1),
            ("dan", "bob", 1),
            ("dan", "carol", 1),
        ]);
        let found = find(acts);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].members, ["alice", "bob", "carol", "dan"]);
        assert_eq!(found[0].days, 3);
        assert!(!found[0].suggested);

        // Plenty of days, but Carol, Dan and Erin, reshared by Alice and Bob,
        // were each reshared on one day only, and Alice never was.
        let found = find(links(&[
            ("alice", "bob", 1),
            ("alice", "bob", 2),
            ("alice", "bob", 3),
            ("alice", "carol", 4),
            ("bob", "carol", 4),
            ("alice", "dan", 5),
            ("bob", "dan", 5),
            ("alice", "erin", 6),
            ("bob", "erin", 6),
        ]));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].members.len(), 5);
        assert_eq!(found[0].founders, ["bob"]);
        assert!(!found[0].suggested);
    }

    /// Someone with more links than [`KEEP_LINKS_EACH`] keeps their
    /// strongest, and the links between other people all stay.
    #[test]
    fn a_prolific_person_keeps_their_strongest_links_and_pushes_nobody_out() {
        let mut acts = Vec::new();
        for (i, r) in names("r", 300).into_iter().enumerate() {
            for d in 0..(1 + i as i64 % 7) {
                acts.push((r.clone(), "hub".to_string(), d));
            }
        }
        let group = names("g", 6);
        clique(&group, &[1, 2, 3], &mut acts);
        let acts: Vec<(&str, &str, i64)> = acts
            .iter()
            .map(|(x, y, d)| (x.as_str(), y.as_str(), *d))
            .collect();
        let all = links(&acts);
        let kept = prune(all.clone());
        let hubs = |ls: &[TagLink]| ls.iter().filter(|l| l.a == "hub").count();
        assert_eq!(hubs(&all), 300);
        assert_eq!(hubs(&kept), KEEP_LINKS_EACH);
        let weakest_kept = kept
            .iter()
            .filter(|l| l.a == "hub")
            .map(|l| l.weight)
            .fold(f64::MAX, f64::min);
        assert!(
            all.iter()
                .filter(|l| l.a == "hub" && !kept.contains(l))
                .all(|l| l.weight <= weakest_kept)
        );
        assert_eq!(kept.len() - hubs(&kept), 15);
    }

    /// The same evidence gives the same groups, in whatever order it comes.
    #[test]
    fn the_same_evidence_gives_the_same_groups() {
        let (pros, inv) = (names("p", 8), names("i", 8));
        let mut acts = Vec::new();
        clique(&pros, &[1, 4, 8], &mut acts);
        clique(&inv, &[2, 5, 9], &mut acts);
        for p in &pros[..4] {
            acts.push((p.clone(), inv[0].clone(), 3));
        }
        let first = find_in(&acts);
        acts.reverse();
        assert_eq!(find_in(&acts), first);
        let mut graph_links = links(
            &acts
                .iter()
                .map(|(x, y, d)| (x.as_str(), y.as_str(), *d))
                .collect::<Vec<_>>(),
        );
        graph_links.reverse();
        assert_eq!(find(graph_links), first);
    }

    /// Stopped after every seed and resumed, a tag ends with the groups of
    /// an uncut run.
    #[test]
    fn an_expansion_cut_after_each_seed_ends_the_same() {
        let (pros, inv) = (names("p", 8), names("i", 8));
        let mut acts = Vec::new();
        clique(&pros, &[1, 4, 8], &mut acts);
        clique(&inv, &[2, 5, 9], &mut acts);
        let acts: Vec<(&str, &str, i64)> = acts
            .iter()
            .map(|(x, y, d)| (x.as_str(), y.as_str(), *d))
            .collect();
        let graph = Graph::new(links(&acts));
        let mut expansion = Expansion::default();
        let mut stops = 0;
        while !expansion.run(&graph, &mut || true) {
            stops += 1;
        }
        assert!(stops > 0);
        assert_eq!(expansion.candidates(&graph), find(links(&acts)));
    }

    /// The ADR 0046 §3.3 graphs (amended 2026-12-01): people shouldn't get
    /// harder to find for having more healthy links.
    fn whole(found: &[Candidate], people: &[String]) -> bool {
        let mut want = people.to_vec();
        want.sort();
        found.iter().any(|c| c.members == want && c.suggested)
    }

    /// An even group of 10, 50 or 200, everyone resharing everyone on the
    /// same days, is one group.
    #[test]
    fn even_groups_of_any_size_are_one_group() {
        for n in [10, 50, MAX_PEOPLE] {
            let people = names("p", n);
            let mut acts = Vec::new();
            clique(&people, &[1, 4, 8, 12], &mut acts);
            let found = find_in(&acts);
            assert_eq!(found.len(), 1, "{n}: {} groups", found.len());
            assert!(whole(&found, &people), "{n}: {:?}", found[0].members.len());
        }
    }

    /// Dana is fully part of two dense groups: two groups, both with her.
    #[test]
    fn two_dense_groups_sharing_one_person_overlap() {
        let (mut pros, mut inv) = (names("p", 10), names("i", 10));
        pros.push("dana".into());
        inv.push("dana".into());
        let mut acts = Vec::new();
        clique(&pros, &[1, 4, 8, 12], &mut acts);
        clique(&inv, &[2, 5, 9, 13], &mut acts);
        let found = find_in(&acts);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(whole(&found, &pros) && whole(&found, &inv));
    }

    /// Two groups with a few one-day links between them stay apart, even
    /// where one person has two links into the other group.
    #[test]
    fn groups_with_weak_links_between_them_stay_apart() {
        let (pros, inv) = (names("p", 10), names("i", 10));
        let mut acts = Vec::new();
        clique(&pros, &[1, 4, 8, 12], &mut acts);
        clique(&inv, &[2, 5, 9, 13], &mut acts);
        for k in 0..5 {
            acts.push((pros[k].clone(), inv[k].clone(), 3));
            acts.push((inv[k].clone(), pros[k + 1].clone(), 6));
        }
        let found = find_in(&acts);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(whole(&found, &pros) && whole(&found, &inv));
    }

    /// A group of 4 beside one of 50 under the same tag, a few weak links
    /// between them: both are found.
    #[test]
    fn a_small_group_beside_a_large_one_is_found_too() {
        let (small, large) = (names("s", 4), names("l", 50));
        let mut acts = Vec::new();
        clique(&small, &[1, 3, 6], &mut acts);
        clique(&large, &[2, 5, 9, 13], &mut acts);
        for k in 0..3 {
            acts.push((small[k].clone(), large[k].clone(), 7));
        }
        let found = find_in(&acts);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(whole(&found, &small) && whole(&found, &large));
    }

    /// The overlapping and weakly linked graphs, their evidence shuffled:
    /// the same groups.
    #[test]
    fn evidence_in_any_order_gives_the_same_groups() {
        let (mut pros, mut inv) = (names("p", 10), names("i", 10));
        let mut acts = Vec::new();
        clique(&pros, &[1, 4, 8, 12], &mut acts);
        clique(&inv, &[2, 5, 9, 13], &mut acts);
        for k in 0..5 {
            acts.push((pros[k].clone(), inv[k].clone(), 3));
        }
        pros.push("dana".into());
        inv.push("dana".into());
        for other in pros.iter().chain(&inv).filter(|p| *p != "dana") {
            for d in [1, 6, 11] {
                acts.push(("dana".into(), other.clone(), d));
                acts.push((other.clone(), "dana".into(), d));
            }
        }
        let first = find_in(&acts);
        assert_eq!(first.len(), 2);
        // A fixed shuffle: a multiplicative step through the indexes.
        let n = acts.len();
        let step = (1..n)
            .rev()
            .find(|k| gcd(*k, n) == 1 && *k > n / 3)
            .unwrap();
        let shuffled: Vec<_> = (0..n).map(|i| acts[i * step % n].clone()).collect();
        assert_eq!(find_in(&shuffled), first);
        let mut graph_links = links(
            &shuffled
                .iter()
                .map(|(x, y, d)| (x.as_str(), y.as_str(), *d))
                .collect::<Vec<_>>(),
        );
        let m = graph_links.len();
        graph_links.rotate_left(m / 3);
        graph_links.swap(0, m - 1);
        assert_eq!(find(graph_links), first);
    }

    fn gcd(a: usize, b: usize) -> usize {
        if b == 0 { a } else { gcd(b, a % b) }
    }

    /// A fixed pseudo-random sequence below `n`, for the graphs below.
    fn sequence(seed: u64) -> impl FnMut(u64) -> u64 {
        let mut state = seed;
        move |n| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % n
        }
    }

    /// A community isn't a clique: 50 people each resharing 6 others of it,
    /// and 200 each resharing 8, over the month, are one group each.
    #[test]
    fn sparse_communities_are_found_whole() {
        let mut rnd = sequence(11);
        for (n, each) in [(50, 6), (MAX_PEOPLE, 8)] {
            let people = names("c", n);
            let mut acts = Vec::new();
            for x in &people {
                for _ in 0..each {
                    let y = &people[rnd(n as u64) as usize];
                    for _ in 0..3 {
                        acts.push((x.clone(), y.clone(), rnd(30) as i64));
                    }
                }
            }
            let found = find_in(&acts);
            assert_eq!(found.len(), 1, "{n}: {} groups", found.len());
            assert!(whole(&found, &people), "{n}");
        }
    }

    /// Each of ten prospectors reshares an investor on as many days as
    /// they reshare each other: still two groups. So is a chain of four
    /// groups, each sharing two people with the next.
    #[test]
    fn groups_linked_as_often_as_within_stay_apart() {
        let (pros, inv) = (names("p", 10), names("i", 10));
        let mut acts = Vec::new();
        clique(&pros, &[1, 4, 8, 12], &mut acts);
        clique(&inv, &[2, 5, 9, 13], &mut acts);
        for (k, p) in pros.iter().enumerate() {
            for d in 20..24 {
                acts.push((p.clone(), inv[k * 3 % 10].clone(), d));
            }
        }
        let found = find_in(&acts);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(whole(&found, &pros) && whole(&found, &inv));

        let mut acts = Vec::new();
        let chain: Vec<Vec<String>> = (0..4)
            .map(|g| (0..8).map(|i| format!("q{:02}", g * 6 + i)).collect())
            .collect();
        for group in &chain {
            clique(group, &[1, 4, 8, 12], &mut acts);
        }
        let found = find_in(&acts);
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(chain.iter().all(|g| whole(&found, g)));
    }

    /// Two groups of 12 sharing three people, among 1,000 others resharing
    /// at random, members too: the two groups, and nobody from the noise.
    #[test]
    fn groups_amid_noise_take_none_of_it() {
        let mut rnd = sequence(7);
        let noise = names("n", 1_000);
        let mut acts = Vec::new();
        let first = names("g", 12);
        let mut second = names("h", 9);
        second.extend(names("g", 3));
        clique(&first, &[1, 4, 8, 12], &mut acts);
        clique(&second, &[2, 5, 9, 13], &mut acts);
        for x in noise.iter().chain(&first) {
            for _ in 0..10 {
                let y = &noise[rnd(1_000) as usize];
                if x != y {
                    acts.push((x.clone(), y.clone(), rnd(30) as i64));
                }
            }
        }
        let found = find_in(&acts);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(whole(&found, &first) && whole(&found, &second));
    }
}
