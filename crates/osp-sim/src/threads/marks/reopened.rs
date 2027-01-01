//! What a node received of discussion's lists on the days a thread of its
//! community was reopened, beside an ordinary day, and what a reopening
//! gave it back (ADR 0049, 6.3, amended 2026-12-29).
//!
//! After a reopening a node reads each peer's list of discussion once
//! more, and only what is dated from the reopening on. Until then it
//! started every list over: in world A that came to 62 MiB a node on one
//! day, for no reply it lacked. So both sides are read here, for each
//! reopening: what it cost, and what it let in.
//!
//! Reported, not marked. The node tests hold what a node must have after
//! a reopening (`community_thread_reopened`).

use std::{collections::BTreeMap, fmt::Write};

use anyhow::Result;
use osp_node::community::PullReceived;

use super::{EXAMPLES, Events, Gone, Rec, Run, mid};
use crate::{hosting::show, threads::DAY_MS};

/// How far ahead a signed date may run: a reading begins this much before
/// the reopening's.
const AHEAD_MS: i64 = osp_proto::reply::AHEAD_MS;

/// What a subscriber's pulls received in a day.
pub(super) struct Received {
    pub node: usize,
    pub day: i64,
    pub pulls: PullReceived,
}

/// A figure over the nodes that were there all day: the mean, and the
/// most on one.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct ANode {
    pub mean: f64,
    pub most: u64,
}

impl ANode {
    fn over(values: &[u64]) -> Option<ANode> {
        (!values.is_empty()).then(|| ANode {
            mean: values.iter().sum::<u64>() as f64 / values.len() as f64,
            most: values.iter().copied().max().unwrap_or(0),
        })
    }
}

/// A day of a community on which a thread of it was reopened.
#[derive(Debug, PartialEq)]
pub(super) struct ReopenedDay {
    pub community: String,
    pub day: i64,
    pub threads: usize,
    /// Nodes that were there from the day's start to its end.
    pub nodes: usize,
    /// Bytes of discussion's lists a node received that day, and the day
    /// after. None: no node was there all day, or the run had ended.
    pub lists: Option<ANode>,
    pub after: Option<ANode>,
    /// The same on the community's ordinary days, those with no
    /// reopening on them or the day before: the median of the days'
    /// means, and how many days there are.
    pub ordinary: Option<f64>,
    pub ordinary_days: usize,
    /// Of those bytes, the lists read once more for the reopening, on
    /// both days together, with their pages and the records they listed.
    pub again: Option<ANode>,
    pub again_pages: Option<ANode>,
    pub again_listed: Option<ANode>,
}

/// One reopening: how it got round, and what it let in.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Reopening {
    pub community: String,
    pub at_ms: i64,
    /// Subscribers there as it was signed, and the minutes until each of
    /// those that heard of it did.
    pub there: usize,
    pub heard: Vec<f64>,
    /// Replies, and deletes of replies, in the whole community dated from
    /// 10 minutes before it to the last of those hearing of it: about
    /// what a reading has to list.
    pub between: usize,
    /// Node and reply, of the replies it lets in, before the node heard
    /// of it: declined because the thread was closed, or let go while it
    /// waited for one that was; and let go for the closure.
    pub declined: u64,
    pub let_go: u64,
    /// Of those, the ones the node had again, with the minutes since it
    /// heard; the ones it didn't whose author took them back; and the
    /// others.
    pub back: Vec<f64>,
    pub taken_back: u64,
    pub lacking: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct Reopened {
    pub days: Vec<ReopenedDay>,
    pub each: Vec<Reopening>,
}

/// The first of the times a node stored a record that is after `since`.
fn next_after(since: i64, first: Option<i64>, again: Option<&Vec<i64>>) -> Option<i64> {
    first
        .into_iter()
        .chain(again.into_iter().flatten().copied())
        .filter(|at| *at > since)
        .min()
}

/// Whether `p`'s author signed a delete of it.
fn taken_back(run: &Run, p: &Rec) -> bool {
    run.recs
        .iter()
        .any(|d| d.kind == "delete" && d.names.as_ref() == Some(&p.id) && d.author == p.author)
}

/// Reads both from the run's files.
pub(super) fn read(run: &Run, ev: &Events, gone: &Gone, received: &[Received]) -> Reopened {
    // Each reopening of the run's own days, with its thread.
    let mut reopenings: Vec<(&Rec, &str)> = run
        .recs
        .iter()
        .filter(|r| r.kind == "thread_reopening" && r.published_ms >= run.start_ms)
        .filter_map(|r| {
            let closure = r.names.as_ref().and_then(|id| run.rec_by_id(id))?;
            Some((r, closure.thread.as_deref()?))
        })
        .collect();
    reopenings.sort_by_key(|(r, _)| (r.published_ms, r.n));
    Reopened {
        days: days(run, &reopenings, received),
        each: reopenings
            .iter()
            .map(|&(r, thread)| one(run, ev, gone, &reopenings, r, thread))
            .collect(),
    }
}

fn days(run: &Run, reopenings: &[(&Rec, &str)], received: &[Received]) -> Vec<ReopenedDay> {
    let name = |r: &Rec| run.community.get(&r.community).cloned();
    let mut threads: BTreeMap<(String, i64), usize> = BTreeMap::new();
    for (r, _) in reopenings {
        if let Some(community) = name(r) {
            *threads
                .entry((community, run.day_of(r.published_ms)))
                .or_default() += 1;
        }
    }
    // By community and day, what each node there all day received.
    let mut by_day: BTreeMap<(&str, i64), Vec<(usize, &PullReceived)>> = BTreeMap::new();
    for r in received {
        let from = run.meta.t0_ms + r.day * DAY_MS;
        if run.on(r.node, from, from + DAY_MS - 1) {
            by_day
                .entry((&run.nodes[r.node].community, r.day))
                .or_default()
                .push((r.node, &r.pulls));
        }
    }
    let over = |community: &str, day: i64, of: fn(&PullReceived) -> u64| -> Vec<(usize, u64)> {
        by_day
            .get(&(community, day))
            .into_iter()
            .flatten()
            .map(|(node, pulls)| (*node, of(pulls)))
            .collect()
    };
    let a_node = |values: &[(usize, u64)]| {
        ANode::over(&values.iter().map(|(_, bytes)| *bytes).collect::<Vec<_>>())
    };
    let was_reopened = |community: &str, day: i64| threads.contains_key(&(community.into(), day));
    threads
        .iter()
        .map(|((community, day), threads)| {
            let lists = |r: &PullReceived| r.discussion_list_bytes;
            let ordinary: Vec<f64> = by_day
                .keys()
                .filter(|(c, d)| c == community && !was_reopened(c, *d) && !was_reopened(c, d - 1))
                .filter_map(|(c, d)| Some(a_node(&over(c, *d, lists))?.mean))
                .collect();
            // The reading once more goes on into the next day where the
            // reopening came late in this one: a node's two days
            // together, of those that were there for this one.
            let both = |of: fn(&PullReceived) -> u64| {
                let mut values = over(community, *day, of);
                for (node, more) in over(community, day + 1, of) {
                    if let Some((_, value)) = values.iter_mut().find(|(n, _)| *n == node) {
                        *value += more;
                    }
                }
                a_node(&values)
            };
            let that_day = over(community, *day, lists);
            ReopenedDay {
                community: community.clone(),
                day: *day,
                threads: *threads,
                nodes: that_day.len(),
                lists: a_node(&that_day),
                after: a_node(&over(community, day + 1, lists)),
                ordinary_days: ordinary.len(),
                ordinary: mid(&ordinary).0,
                again: both(|r| r.reopened_list_bytes),
                again_pages: both(|r| r.reopened_lists),
                again_listed: both(|r| r.reopened_listed),
            }
        })
        .collect()
}

fn one(
    run: &Run,
    ev: &Events,
    gone: &Gone,
    all: &[(&Rec, &str)],
    r: &Rec,
    thread: &str,
) -> Reopening {
    let at = r.published_ms;
    let mut this = Reopening {
        community: run
            .community
            .get(&r.community)
            .cloned()
            .unwrap_or_else(|| Run::short(&r.community).to_string()),
        at_ms: at,
        ..Reopening::default()
    };
    let mut last = at;
    for x in (0..run.nodes.len()).filter(|&x| run.there(x, &r.community, at, at)) {
        this.there += 1;
        if let Some(heard) = run.held_at(ev, x, r) {
            this.heard.push((heard - at) as f64 / 60_000.0);
            last = last.max(heard);
        }
    }
    let of_a_reply = |d: &Rec| {
        d.names
            .as_ref()
            .and_then(|id| run.rec_by_id(id))
            .is_some_and(|of| of.kind == "reply")
    };
    this.between = run
        .recs
        .iter()
        .filter(|d| {
            d.community == r.community
                && (at - AHEAD_MS..=last).contains(&d.published_ms)
                && (d.kind == "reply" || (d.kind == "delete" && of_a_reply(d)))
        })
        .count();
    // The replies it lets in: of its thread, dated from it on, before the
    // thread's next reopening and in no span the thread was closed.
    let next = all
        .iter()
        .filter(|(o, t)| *t == thread && (o.published_ms, o.n) > (at, r.n))
        .map(|(o, _)| o.published_ms)
        .min()
        .unwrap_or(i64::MAX);
    let closed = run.closed_spans(
        run.recs
            .iter()
            .filter(|c| match c.kind.as_str() {
                "thread_closure" => c.thread.as_deref() == Some(thread),
                "thread_reopening" => c
                    .names
                    .as_ref()
                    .and_then(|id| run.rec_by_id(id))
                    .is_some_and(|closure| closure.thread.as_deref() == Some(thread)),
                _ => false,
            })
            .map(|c| c.n),
    );
    let let_in: Vec<&Rec> = run
        .recs
        .iter()
        .filter(|p| p.kind == "reply" && p.thread.as_deref() == Some(thread))
        .filter(|p| (at..next).contains(&p.published_ms))
        .filter(|p| {
            !closed
                .iter()
                .any(|&(from, to)| (from..to).contains(&p.published_ms))
        })
        .collect();
    for x in 0..run.nodes.len() {
        let Some(heard) = run.held_at(ev, x, r) else {
            continue;
        };
        for p in &let_in {
            // The last time it went for the closure before the node
            // heard, or else when it was declined.
            let went = gone
                .closed
                .get(&(x, p.n))
                .into_iter()
                .flatten()
                .filter(|went| **went <= heard)
                .max()
                .copied();
            let declined = ev.declined[x]
                .get(&p.n)
                .into_iter()
                .chain(
                    gone.waited[x]
                        .get(&p.id)
                        .into_iter()
                        .flatten()
                        .map(|w| &w.1),
                )
                .filter(|at| **at <= heard)
                .max()
                .copied();
            let since = match (went, declined) {
                (Some(went), _) => {
                    this.let_go += 1;
                    went
                }
                (None, Some(declined)) => {
                    this.declined += 1;
                    declined
                }
                (None, None) => continue,
            };
            let first = ev.arrived[x].get(&p.n).copied();
            match next_after(since, first, ev.again[x].get(&p.n)) {
                Some(back) => this.back.push((back - heard) as f64 / 60_000.0),
                None if taken_back(run, p) => this.taken_back += 1,
                None => {
                    let line = format!(
                        "{} {} reply {} before it heard of the reopening at {}, and hadn't it again by the run's end",
                        run.name(x),
                        if went.is_some() { "let go" } else { "declined" },
                        Run::short(&p.id),
                        run.when(heard)
                    );
                    this.lacking.push(line);
                }
            }
        }
    }
    this
}

impl Reopened {
    /// The figures for `marks.json`.
    pub fn counts(&self) -> Vec<(String, u64)> {
        let sum = |of: fn(&Reopening) -> u64| self.each.iter().map(of).sum::<u64>();
        // Over the days a thread was reopened: the mean of the days' means.
        let mean = |of: fn(&ReopenedDay) -> Option<f64>| -> u64 {
            let days: Vec<f64> = self.days.iter().filter_map(of).collect();
            (days.iter().sum::<f64>() / days.len().max(1) as f64).round() as u64
        };
        let most = |of: fn(&ReopenedDay) -> Option<ANode>| {
            let days = self.days.iter().filter_map(of);
            days.map(|n| n.most).max().unwrap_or(0)
        };
        [
            ("reopened", self.each.len() as u64),
            ("reopened_days", self.days.len() as u64),
            (
                "reopened_day_list_bytes_a_node",
                mean(|d| Some(d.lists?.mean)),
            ),
            (
                "reopened_day_after_list_bytes_a_node",
                mean(|d| Some(d.after?.mean)),
            ),
            (
                "reopened_ordinary_day_list_bytes_a_node",
                mean(|d| d.ordinary),
            ),
            ("reopened_again_bytes_most", most(|d| d.again)),
            ("reopened_again_listed_most", most(|d| d.again_listed)),
            ("reopened_declined", sum(|r| r.declined)),
            ("reopened_let_go", sum(|r| r.let_go)),
            ("reopened_back", sum(|r| r.back.len() as u64)),
            ("reopened_taken_back", sum(|r| r.taken_back)),
            ("reopened_lacking", sum(|r| r.lacking.len() as u64)),
        ]
        .map(|(key, n)| (key.to_string(), n))
        .into()
    }

    /// The report's section.
    pub fn write(&self, run: &Run, o: &mut String) -> Result<()> {
        writeln!(o, "## After a thread was reopened")?;
        writeln!(o)?;
        if self.each.is_empty() {
            writeln!(o, "No thread was reopened.")?;
            writeln!(o)?;
            return Ok(());
        }
        writeln!(
            o,
            "A node that hears of a reopening reads each peer's list of discussion once more, and only what is dated from the reopening on, less the 10 minutes a clock may run ahead (ADR 0049, 6.3, amended 2026-12-29). A node built before 2026-12-30 started every list over instead, and has nothing under \"read once more\". What a node received of discussion's lists that day stands beside the day after and an ordinary day of the same community, one with no reopening on it or the day before. Each figure is over the nodes that were there all day: the mean, and the most on one; an ordinary day is the median of the days' means."
        )?;
        writeln!(o)?;
        writeln!(
            o,
            "| Community | Day | Threads reopened | Nodes | Discussion's lists that day, KiB a node | The most | The day after, KiB a node | An ordinary day, KiB a node | Ordinary days | Read once more, KiB a node | The most | Pages a node | Records listed in them, a node | The most |"
        )?;
        writeln!(
            o,
            "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
        )?;
        let kib = |bytes: Option<f64>| bytes.map_or("–".into(), |b| format!("{:.1}", b / 1024.0));
        let mean = |n: Option<ANode>| n.map(|n| n.mean);
        let most = |n: Option<ANode>| n.map(|n| n.most as f64);
        let plain = |n: Option<f64>| n.map_or("–".into(), |n| format!("{n:.1}"));
        for d in &self.days {
            writeln!(
                o,
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                d.community,
                d.day,
                d.threads,
                d.nodes,
                kib(mean(d.lists)),
                kib(most(d.lists)),
                kib(mean(d.after)),
                kib(d.ordinary),
                d.ordinary_days,
                kib(mean(d.again)),
                kib(most(d.again)),
                plain(mean(d.again_pages)),
                plain(mean(d.again_listed)),
                d.again_listed.map_or("–".into(), |n| n.most.to_string()),
            )?;
        }
        writeln!(o)?;
        writeln!(
            o,
            "What each reopening let in: replies of its thread dated from it on, which a node had declined because the thread was closed (or let go while they waited for one it declined), or had let go for the closure, before it heard. Counted for each node and reply.{}",
            match run.meta.files {
                0 =>
                    " This run's logs don't tell a reply declined for a closed thread from the others a node doesn't hold, so those aren't counted.",
                _ => "",
            }
        )?;
        writeln!(o)?;
        writeln!(
            o,
            "| Community | Reopened | Nodes there | Heard of it | Minutes to it, median | The last | Said in the community meanwhile | Declined | Let go | Had again | Minutes to it, median | The last | Taken back by their author | Not had again |"
        )?;
        writeln!(
            o,
            "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
        )?;
        for r in &self.each {
            let (heard, back) = (mid(&r.heard), mid(&r.back));
            writeln!(
                o,
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                r.community,
                run.when(r.at_ms),
                r.there,
                r.heard.len(),
                show(heard.0),
                show(heard.2),
                r.between,
                match run.meta.files {
                    0 => "–".into(),
                    _ => r.declined.to_string(),
                },
                r.let_go,
                r.back.len(),
                show(back.0),
                show(back.2),
                r.taken_back,
                r.lacking.len(),
            )?;
        }
        writeln!(o)?;
        writeln!(
            o,
            "Said meanwhile: replies, and deletes of replies, in the whole community dated from 10 minutes before the reopening to the last of those nodes hearing of it. That is about what a node's reading has to list from each peer."
        )?;
        writeln!(o)?;
        for line in self
            .each
            .iter()
            .flat_map(|r| &r.lacking)
            .take(EXAMPLES)
            .map(|line| format!("- {line}"))
        {
            writeln!(o, "{line}")?;
        }
        if self.each.iter().any(|r| !r.lacking.is_empty()) {
            writeln!(o)?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::collections::{HashMap, HashSet};

    use osp_node::GoneWhy;

    use super::*;
    use crate::threads::{FILES, HOUR_MS, MINUTE_MS, Meta, NodeInfo, Role, Settings};

    const COMMUNITY: &str = "gardeners";

    fn node(name: &str, joined_day: i64) -> NodeInfo {
        NodeInfo {
            name: name.into(),
            community: "Gardeners".into(),
            identity: name.to_lowercase(),
            media: format!("{name}-media"),
            endpoints: Vec::new(),
            role: Role::Member,
            joined_ms: joined_day * DAY_MS,
        }
    }

    /// A run of `days` whose test clock begins at zero, with these nodes
    /// and records, numbered in their order.
    pub fn run(files: u32, days: i64, nodes: Vec<NodeInfo>, mut recs: Vec<Rec>) -> Run {
        for (n, r) in recs.iter_mut().enumerate() {
            r.n = n as u32;
            r.community = COMMUNITY.into();
        }
        let by = |key: fn(&NodeInfo) -> &String| {
            let all = nodes.iter().enumerate();
            all.map(|(x, n)| (key(n).clone(), x)).collect()
        };
        Run {
            dir: "unused".into(),
            meta: Meta {
                settings: Settings::world_a("unused".into(), 1),
                files,
                t0_ms: 0,
                copy: None,
                copy_from: None,
                commit: None,
                wall_secs: 0,
            },
            did: Vec::new(),
            before: Vec::new(),
            rec_n: recs.iter().map(|r| (r.id.clone(), r.n)).collect(),
            by_name: by(|n| &n.name),
            by_media: by(|n| &n.media),
            by_identity: by(|n| &n.identity),
            community: [(COMMUNITY.to_string(), "Gardeners".to_string())].into(),
            post_of_thread: HashMap::new(),
            first_day: 0,
            start_ms: 0,
            end_ms: days * DAY_MS,
            left: HashMap::new(),
            away: Vec::new(),
            flood: HashMap::new(),
            asked: Vec::new(),
            flood_authors: HashSet::new(),
            mallory: HashSet::new(),
            vouchers: HashMap::new(),
            noted: HashSet::new(),
            nodes,
            recs,
        }
    }

    fn rec(kind: &str, id: &str, author: &str, at: i64) -> Rec {
        Rec {
            id: id.into(),
            kind: kind.into(),
            author: author.into(),
            published_ms: at,
            ..Rec::default()
        }
    }

    fn reply(id: &str, thread: &str, author: &str, at: i64) -> Rec {
        Rec {
            thread: Some(thread.into()),
            ..rec("reply", id, author, at)
        }
    }

    fn names(kind: &str, id: &str, author: &str, of: &str, at: i64) -> Rec {
        Rec {
            names: Some(of.into()),
            ..rec(kind, id, author, at)
        }
    }

    /// What a node received: discussion's lists in all, and of those the
    /// ones read once more, with their pages and what they listed.
    fn lists(node: usize, day: i64, bytes: u64, again: (u64, u64, u64)) -> Received {
        Received {
            node,
            day,
            pulls: PullReceived {
                discussion_list_bytes: bytes,
                reopened_lists: again.0,
                reopened_list_bytes: again.1,
                reopened_listed: again.2,
                ..PullReceived::default()
            },
        }
    }

    /// Alice reopens "Tomatoes" on the third day at 23:58, so Kim's and
    /// Jimmy's nodes read their peers' lists once more after midnight.
    /// Gail's node joins on the third day, and Bob's leaves on the
    /// fourth: what their days cost isn't a whole day's.
    #[test]
    fn a_reopenings_day_stands_beside_an_ordinary_one() {
        let at = 3 * DAY_MS - 2 * MINUTE_MS;
        let recs = vec![
            Rec {
                thread: Some("tomatoes".into()),
                ..rec("thread_closure", "closed", "alice", DAY_MS)
            },
            names("thread_reopening", "opened", "alice", "closed", at),
        ];
        let nodes = ["Alice", "Kim", "Jimmy", "Bob"].map(|name| node(name, 0));
        let nodes = nodes.into_iter().chain([node("Gail", 2)]).collect();
        let mut run = run(FILES, 6, nodes, recs);
        run.nodes[4].joined_ms += HOUR_MS;
        run.left.insert(3, 3 * DAY_MS + HOUR_MS);
        let none = (0, 0, 0);
        let mut received = Vec::new();
        for (day, bytes) in [(0, 900), (1, 1000), (2, 1200), (3, 5000), (4, 1100)] {
            for node in 0..3 {
                // Kim's node receives a hundred bytes more than Alice's,
                // and Jimmy's two hundred.
                let again = match (day, node) {
                    (2, 0) => (3, 60, 0),
                    (3, 1) => (2, 40, 5),
                    (3, 2) => (4, 110, 1),
                    _ => none,
                };
                received.push(lists(node, day, bytes + 100 * node as u64, again));
            }
        }
        received.push(lists(3, 2, 1200, none));
        received.push(lists(3, 3, 1_000_000, none));
        received.push(lists(4, 2, 1_000_000, none));
        received.push(lists(4, 3, 5100, none));
        // The last day has no line of any node: the run ended in it.
        let empty = || vec![HashMap::new(); 5];
        let ev = Events {
            arrived: vec![HashMap::new(); 5],
            again: vec![HashMap::new(); 5],
            declined: vec![HashMap::new(); 5],
            ..Events::default()
        };
        let gone = Gone {
            reply: vec![HashMap::new(); 5],
            times: vec![HashMap::new(); 5],
            waited: vec![HashMap::new(); 5],
            receipts: empty(),
            closed: HashMap::new(),
            taken_back: vec![HashSet::new(); 5],
            rows: Vec::new(),
        };
        let read = read(&run, &ev, &gone, &received);
        let a_node = |mean: f64, most: u64| Some(ANode { mean, most });
        assert_eq!(
            read.days,
            [ReopenedDay {
                community: "Gardeners".into(),
                day: 2,
                threads: 1,
                nodes: 4,
                lists: a_node((1200 + 1300 + 1400 + 1200) as f64 / 4.0, 1400),
                after: a_node((5000 + 5100 + 5200 + 5100) as f64 / 4.0, 5200),
                // Days 0, 1 and 4, each the mean of three nodes. The day
                // after the reopening isn't one.
                ordinary: Some(1100.0),
                ordinary_days: 3,
                // Bob's node read nothing once more.
                again: a_node((60 + 40 + 110) as f64 / 4.0, 110),
                again_pages: a_node((3 + 2 + 4) as f64 / 4.0, 4),
                again_listed: a_node(6.0 / 4.0, 5),
            }]
        );
    }

    /// What a reopening gives back is counted for each node and reply,
    /// from the node's log and its rows of what went.
    #[test]
    fn a_reopening_gives_back_what_its_closure_took() {
        let at = DAY_MS;
        let minute = |n: i64| at + n * MINUTE_MS;
        let thread = "tomatoes";
        let closure = |id: &str, at: i64| Rec {
            thread: Some(thread.into()),
            ..rec("thread_closure", id, "alice", at)
        };
        let recs = vec![
            closure("closed", at - HOUR_MS),
            names("thread_reopening", "opened", "alice", "closed", at),
            // In again: these four.
            reply("left", thread, "jo", at),
            reply("plenty", thread, "gail", minute(1)),
            reply("ten", thread, "jo", minute(2)),
            reply("never", thread, "jo", minute(3)),
            // Out for good, dated while the thread was closed; and one of
            // another thread.
            reply("shut", thread, "jo", minute(-1)),
            reply("beans", "beans", "jo", minute(2)),
            // Closed once more and opened again: what's dated in between
            // stays out, and what's dated after belongs to the second.
            closure("closed again", minute(60)),
            reply("shut again", thread, "jo", minute(61)),
            names(
                "thread_reopening",
                "opened again",
                "alice",
                "closed again",
                minute(120),
            ),
            reply("late", thread, "jo", minute(121)),
            names("delete", "gone", "gail", "plenty", minute(9)),
            // Not of discussion, and before the ten minutes.
            names("delete", "a post's", "alice", "a post", minute(1)),
            reply("early", "beans", "jo", minute(-11)),
        ];
        let names = ["Alice", "Kim", "Jimmy", "Bob"];
        let n = |id: &str| recs.iter().position(|r| r.id == id).unwrap() as u32;
        let (opened, again) = (n("opened"), n("opened again"));
        let (left, plenty, ten) = (n("left"), n("plenty"), n("ten"));
        let (never, shut, beans, late) = (n("never"), n("shut"), n("beans"), n("late"));
        let shut_again = n("shut again");
        let mut ev = Events {
            arrived: vec![
                HashMap::new(),
                // Kim's node: it had declined two replies, one of which
                // it has 4 minutes after it heard. It let a third go for
                // the closure, and has that one 5 minutes after.
                [
                    (opened, minute(4)),
                    (left, minute(8)),
                    (ten, minute(3)),
                    (again, minute(125)),
                    (late, minute(127)),
                ]
                .into(),
                // Jimmy's heard of the first reopening after all was in,
                // and never of the second.
                [(opened, minute(6)), (left, minute(7)), (plenty, minute(7))].into(),
                HashMap::new(),
            ],
            again: vec![HashMap::new(); 4],
            declined: vec![HashMap::new(); 4],
            ..Events::default()
        };
        ev.again[1].insert(ten, vec![minute(9)]);
        ev.declined[1] = [
            (left, minute(2)),
            (never, minute(3)),
            (shut, minute(1)),
            (beans, minute(3)),
            (shut_again, minute(61)),
            // Declined after it heard of the first reopening, for the
            // second closure: the second one's.
            (late, minute(122)),
        ]
        .into();
        // Bob's declined one and never heard of a reopening.
        ev.declined[3].insert(left, minute(2));
        // Gail's answer to "left" waited for it on Kim's node, and went
        // with it.
        let mut waited = vec![HashMap::new(); 4];
        waited[1].insert("plenty".to_string(), vec![(GoneWhy::Waited, minute(2))]);
        let gone = Gone {
            reply: vec![HashMap::new(); 4],
            times: vec![HashMap::new(); 4],
            waited,
            receipts: vec![HashMap::new(); 4],
            closed: [((1, ten), vec![minute(4)])].into(),
            taken_back: vec![HashSet::new(); 4],
            rows: Vec::new(),
        };
        let nodes = names.map(|name| node(name, 0)).into();
        let run = run(FILES, 2, nodes, recs);
        let read = read(&run, &ev, &gone, &[]);
        assert_eq!(read.days[0].lists, None, "no node has a day's line");
        let [first, second] = &read.each[..] else {
            panic!("{:?}", read.each);
        };
        assert_eq!((first.there, second.there), (4, 4));
        // Alice's node had it as she signed it.
        assert_eq!(first.heard, [0.0, 4.0, 6.0]);
        assert_eq!(second.heard, [0.0, 5.0]);
        // The four, "shut" and "beans", from 10 minutes before it to
        // Jimmy's node hearing of it. The delete came later.
        assert_eq!(first.between, 6);
        // Kim's "left", "plenty" and "never", and "ten".
        assert_eq!((first.declined, first.let_go), (3, 1));
        assert_eq!(first.back, [4.0, 5.0]);
        assert_eq!(first.taken_back, 1, "Gail took hers back");
        assert_eq!(first.lacking.len(), 1, "{:?}", first.lacking);
        assert!(first.lacking[0].starts_with("Kim declined reply never before it heard"));
        assert_eq!((second.declined, second.let_go), (1, 0));
        assert_eq!(second.back, [2.0]);
        assert!(second.lacking.is_empty());

        let counts: HashMap<String, u64> = read.counts().into_iter().collect();
        for (key, is) in [
            ("reopened", 2),
            ("reopened_days", 1),
            ("reopened_declined", 4),
            ("reopened_let_go", 1),
            ("reopened_back", 3),
            ("reopened_taken_back", 1),
            ("reopened_lacking", 1),
        ] {
            assert_eq!(counts[key], is, "{key}");
        }
        let mut report = String::new();
        read.write(&run, &mut report).unwrap();
        assert!(
            report.contains(
                "| Gardeners | day 1, 00:00 | 4 | 3 | 4.0 | 6.0 | 6 | 3 | 1 | 2 | 4.0 | 5.0 | 1 | 1 |"
            ),
            "{report}"
        );
        assert!(report.contains("- Kim declined reply never before"));

        // A run whose logs don't say why a reply wasn't held doesn't
        // read as one with none declined.
        let older = Run {
            meta: Meta {
                files: 0,
                ..run.meta.clone()
            },
            ..run
        };
        let mut report = String::new();
        read.write(&older, &mut report).unwrap();
        assert!(report.contains("| 6 | – | 1 | 2 |"), "{report}");
        assert!(report.contains("so those aren't counted"));
    }
}
