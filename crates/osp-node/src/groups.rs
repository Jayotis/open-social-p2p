//! Emerging groups under an `@-` tag (ADR 0046 §3.3).
//!
//! Alice, Jimmy and Kim keep resharing each other's `@-gold` posts. Each
//! reshare is an act between two people under `@-gold`, and
//! [`Db::tag_links`](crate::db::Db::tag_links) weighs a pair's acts into a
//! link. This module finds groups in those links by seed expansion: start
//! from a strong pair, and add whoever is linked to at least two of the group
//! and gives it a good share of their weight under the tag. Unlike the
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

/// Each person keeps only their this many strongest links under a tag, and
/// a link stays when it's among the strongest of both its people, so one
/// prolific person can't fill a tag's graph.
pub const KEEP_LINKS_EACH: usize = 50;

/// Most links in a tag's graph; past it the links whose last act is oldest
/// go.
pub const MAX_LINKS: usize = 20_000;

/// A link seeds a group when it has acts on this many different days.
pub const SEED_DAYS: usize = 3;

/// Someone joins a group when linked to at least this many of its members…
pub const JOIN_LINKS: usize = 2;

/// …and at least this share of their weight under the tag goes to it.
pub const JOIN_SHARE: f64 = 1.0 / 3.0;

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
    /// The graph of `links` after [`prune`].
    pub fn new(links: Vec<TagLink>) -> Self {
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

/// The group grown from the seed pair `a`, `b`: whoever has links to at
/// least [`JOIN_LINKS`] members and gives it at least [`JOIN_SHARE`] of
/// their weight joins, the most weight to the group first, until nobody
/// qualifies or it has [`MAX_PEOPLE`]. Sorted.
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
    while members.len() < MAX_PEOPLE {
        let best = near
            .iter()
            .filter(|&(&p, &(links, weight))| {
                links >= JOIN_LINKS && weight >= graph.total[p as usize] * JOIN_SHARE - 1e-12
            })
            .max_by(|(p, (_, w)), (q, (_, v))| w.total_cmp(v).then(q.cmp(p)))
            .map(|(&p, _)| p);
        let Some(person) = best else { break };
        members.push(person);
        add(person, &members, &mut near);
    }
    members.sort_unstable();
    members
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
#[cfg(test)]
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{DAY_MS, tags::links_from_acts};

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

    /// Someone with hundreds of links keeps their 50 strongest, and the
    /// links between other people all stay.
    #[test]
    fn a_prolific_person_keeps_50_links_and_pushes_nobody_out() {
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
}
