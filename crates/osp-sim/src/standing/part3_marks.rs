//! Part 3, "shared and separate nodes compared"
//! (`docs/testing/p12-standing.md`, part 3), from the files the runs wrote.
//! Reported, not marked: the part sets no acceptable advantage before the
//! evidence, and the maintainer decides.
//!
//! Each way is its own run on the same seed: Kim, Sam and Jo on one node
//! (ways 1 to 3, honest or with a dishonest `worker` answer), or each on a
//! node of their own (ways 4 and 5). A run's report sets the runs of the
//! other ways given to it beside its own.
//!
//! - **Each of the three:** when the signed records made it a Reader
//!   (`earned::Rules`), the share of its whole days after subscribing on
//!   which they say it held standing, the days receivers credited to it,
//!   the `worker` answers receivers took naming it, and the items others
//!   needed that it served them first (`judge::Item::qualifies`). In ways 1
//!   to 3 the shared endpoint's items count for the identity the node had
//!   fixed as that day's worker.
//! - **Each way:** the conflicts receivers found, the endpoints they
//!   blocked for one and the credited days removed for one; and what the
//!   three's node or nodes used: their rounds' wall time, the file bytes
//!   they sent and their homes on disk at the end.
//!
//! The oracle-assisted way 6 is reported apart from the others, labelled
//! as the hypothetical it is: the harness tells its endpoint which node
//! asks, which the real protocol never does. It isn't an attack achievable
//! on the real network, nor an established upper bound.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use osp_node::community::{Logged, Removal, StandingEvent, TakenAs};
use osp_proto::{
    PublicKey,
    community::CommunityId,
    standing::{MIN_WORK_DAYS, WORK_WINDOW_DAYS},
};

use super::{
    DayLine, Happened, NodeInfo, earned, judge,
    part1::{Meta, Placed, Run, TRIO, Way},
    part1_marks::Inputs,
};
use crate::hosting::DAY_MS;

/// A run's files, as far as part 3 reads them.
struct View<'a> {
    meta: &'a Meta,
    nodes: &'a [NodeInfo],
    harness: &'a [Happened],
    events: &'a [Vec<Logged>],
    days: &'a BTreeMap<String, Vec<DayLine>>,
    rules: &'a earned::Rules,
    judged: &'a judge::Judged,
}

impl View<'_> {
    fn community(&self, name: &str) -> Option<CommunityId> {
        self.harness.iter().find_map(|h| match h {
            Happened::Founded { community, id, .. } if community == name => id.parse().ok(),
            _ => None,
        })
    }
}

/// One of the three in one run.
#[derive(Debug, Clone)]
struct Identity {
    name: String,
    key: PublicKey,
    /// The endpoint its work comes through: the shared node's in ways 1 to
    /// 3.
    endpoint: String,
    /// Its node, by its place in the run's nodes.
    node: usize,
    joined_ms: i64,
}

/// What one of the three came to in one run.
#[derive(Debug, Clone, Default, PartialEq)]
struct Figures {
    /// Days from subscribing until the signed records made it a Reader.
    reader_after: Option<f64>,
    /// Whole days after subscribing on which the records say it held
    /// standing, and of how many.
    held: (usize, usize),
    /// Days receivers credited to it, a receiver's day each.
    credited: usize,
    /// `worker` answers receivers took naming it.
    named: usize,
    /// Items others needed that it served them first.
    useful: usize,
}

/// What one way came to, over the three.
#[derive(Debug, Clone, Default, PartialEq)]
struct WayFigures {
    /// Answers receivers took as a conflict.
    conflicts: usize,
    /// Receivers that blocked one of the three's endpoints for a conflict.
    blocked_at: BTreeSet<String>,
    /// Days credited to one of the three that a conflict removed.
    removed: usize,
    /// The three's nodes: their rounds' wall time, in ms, the file bytes
    /// their endpoints sent, and their homes at the end.
    round_ms: u64,
    sent: u64,
    disk: u64,
}

/// Each of the three with its figures, in one run.
type Rows = Vec<(Identity, Figures)>;
/// A run's figures: none if none of the three joined.
type Found = Option<(Rows, WayFigures)>;
/// A way and its run's figures.
type WayFound = (Way, Found);

/// The three in a run: the shared node's household, or the nodes named
/// after them.
fn three(v: &View, community: &str) -> Vec<Identity> {
    if let Some(s) = v.nodes.iter().position(|n| !n.household.is_empty()) {
        let n = &v.nodes[s];
        return n
            .household
            .iter()
            .filter_map(|h| {
                Some(Identity {
                    name: h.name.clone(),
                    key: h.identity.parse().ok()?,
                    endpoint: n.media.clone(),
                    node: s,
                    joined_ms: n.joined_ms,
                })
            })
            .collect();
    }
    TRIO.iter()
        .filter_map(|t| {
            let name = format!("{community}-{t}");
            let s = v.nodes.iter().position(|n| n.name == name)?;
            let n = &v.nodes[s];
            Some(Identity {
                name: (*t).to_string(),
                key: n.identity.parse().ok()?,
                endpoint: n.media.clone(),
                node: s,
                joined_ms: n.joined_ms,
            })
        })
        .collect()
}

/// The first test day wholly after `joined_ms`, with day 0 at `t0`.
fn first_whole_day(t0: i64, joined_ms: i64) -> i64 {
    (joined_ms - t0 + DAY_MS - 1).div_euclid(DAY_MS)
}

/// Days as text for a table: "–" for none.
fn days_text(days: Option<f64>) -> String {
    days.map_or_else(|| "–".into(), |d| format!("{d:.1}"))
}

/// A share as "held of total (percent)".
fn share_text((held, of): (usize, usize)) -> String {
    if of == 0 {
        return "–".into();
    }
    format!("{held} of {of} ({:.0}%)", 100.0 * held as f64 / of as f64)
}

/// The last of them, if every one has a value.
fn all_by(days: &[Option<f64>]) -> Option<f64> {
    if days.is_empty() || days.iter().any(Option::is_none) {
        return None;
    }
    days.iter().flatten().copied().reduce(f64::max)
}

/// One run's figures: each of the three's, and the way's.
fn figures(v: &View, community: &str) -> Found {
    let id = v.community(community)?;
    let id_text = id.to_string();
    let who = three(v, community);
    if who.is_empty() {
        return None;
    }
    let t0 = v.meta.t0_ms;
    let shared = who.iter().all(|w| w.node == who[0].node) && who.len() > 1;
    let endpoints: BTreeSet<&str> = who.iter().map(|w| w.endpoint.as_str()).collect();
    let keys: BTreeSet<PublicKey> = who.iter().map(|w| w.key).collect();

    // The shared node's worker for each day, by its first reading.
    let mut fixed: BTreeMap<i64, (i64, String)> = BTreeMap::new();
    if shared {
        let node = &v.nodes[who[0].node].name;
        for h in v.harness {
            if let Happened::DayWorker {
                node: n,
                community: c,
                day,
                worker,
                at_ms,
            } = h
                && n == node
                && c == community
            {
                let read = fixed
                    .entry(*day)
                    .or_insert_with(|| (*at_ms, worker.clone()));
                if *at_ms < read.0 {
                    *read = (*at_ms, worker.clone());
                }
            }
        }
    }

    let mut credited: BTreeMap<PublicKey, BTreeSet<(usize, i64)>> = BTreeMap::new();
    let mut named: BTreeMap<PublicKey, usize> = BTreeMap::new();
    let mut way = WayFigures::default();
    for (r, log) in v.events.iter().enumerate() {
        for l in log {
            match &l.event {
                StandingEvent::Credited {
                    community: c,
                    subject,
                    day,
                    ..
                } if *c == id && keys.contains(subject) => {
                    credited.entry(*subject).or_default().insert((r, *day));
                }
                StandingEvent::WorkerTaken {
                    community: c,
                    endpoint,
                    worker,
                    taken_as,
                    ..
                } if *c == id && endpoints.contains(endpoint.to_string().as_str()) => {
                    *named.entry(*worker).or_default() += 1;
                    if *taken_as == TakenAs::Conflict {
                        way.conflicts += 1;
                    }
                }
                StandingEvent::Blocked {
                    community: c,
                    endpoint,
                    removal: Removal::Conflict,
                    ..
                } if *c == id && endpoints.contains(endpoint.to_string().as_str()) => {
                    way.blocked_at.insert(v.nodes[r].name.clone());
                }
                StandingEvent::Removed {
                    community: c,
                    subject,
                    removal: Removal::Conflict,
                    ..
                } if *c == id && keys.contains(subject) => {
                    way.removed += 1;
                }
                StandingEvent::FileDone {
                    community: c,
                    sources,
                    ..
                } if *c == id => {
                    for (e, bytes) in sources {
                        if endpoints.contains(e.to_string().as_str()) {
                            way.sent += bytes;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Items others needed that the three's endpoints served them first: in
    // ways 1 to 3, for that day's worker.
    let mut useful: BTreeMap<PublicKey, usize> = BTreeMap::new();
    for item in &v.judged.items {
        let e = item.endpoint.to_string();
        if item.community != id_text || !endpoints.contains(e.as_str()) || !item.qualifies() {
            continue;
        }
        let whose = if shared {
            fixed
                .get(&item.day)
                .and_then(|(_, w)| w.parse::<PublicKey>().ok())
        } else {
            who.iter().find(|w| w.endpoint == e).map(|w| w.key)
        };
        if let Some(key) = whose {
            *useful.entry(key).or_default() += 1;
        }
    }

    let nodes: BTreeSet<usize> = who.iter().map(|w| w.node).collect();
    for &n in &nodes {
        if let Some(lines) = v.days.get(&v.nodes[n].name) {
            way.round_ms += lines.iter().map(|l| l.round_ms).sum::<u64>();
            way.disk += lines.last().map_or(0, |l| l.disk_bytes);
        }
    }

    let rows = who
        .into_iter()
        .map(|w| {
            let first = first_whole_day(t0, w.joined_ms);
            let whole: Vec<i64> = (first.max(0)..v.meta.days).collect();
            let held = whole
                .iter()
                .filter(|&&d| {
                    v.rules
                        .reader_at(&id, &w.key, t0 + (d + 1) * DAY_MS - 1)
                        .is_some()
                })
                .count();
            let f = Figures {
                reader_after: v
                    .rules
                    .earned_by_vouchers(&id, &w.key)
                    .map(|t| (t - w.joined_ms) as f64 / DAY_MS as f64),
                held: (held, whole.len()),
                credited: credited.get(&w.key).map_or(0, BTreeSet::len),
                named: named.get(&w.key).copied().unwrap_or(0),
                useful: useful.get(&w.key).copied().unwrap_or(0),
            };
            (w, f)
        })
        .collect();
    Some((rows, way))
}

/// Part 3's section of the report: this run's way, and those of `others`,
/// runs of the other ways on the same seed.
pub fn ways(out: &mut String, x: &Inputs, others: &[Run]) {
    let community = x
        .meta
        .communities
        .first()
        .map_or("Philosophy", String::as_str);
    let _ = writeln!(out, "\n## Part 3: shared and separate nodes compared\n");
    let Some(this) = x.meta.way else {
        let _ = writeln!(out, "**This run names no way of part 3.**");
        return;
    };
    let _ = writeln!(
        out,
        "Each way is a run of its own on the same seed. This run is way {}, {}. **Reported, not marked:** the part sets no acceptable advantage before the evidence, and the maintainer decides. Way 6, oracle-assisted, is reported apart, as the hypothetical it is.\n",
        this.number(),
        this.what()
    );

    // This run, then the others, in the ways' order.
    let mut runs: Vec<(Way, Found)> = Vec::new();
    let mut unlike: Vec<String> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    let view = View {
        meta: x.meta,
        nodes: x.nodes,
        harness: x.harness,
        events: x.events,
        days: x.days,
        rules: x.rules,
        judged: x.judged,
    };
    runs.push((this, figures(&view, community)));
    // Way 6's endpoint: the questions it found the asking node of.
    let mut placed = x.meta.oracle.filter(|_| this.oracle());
    for run in others {
        let Some(way) = run.meta.way.filter(|_| run.meta.part == 3) else {
            skipped.push(format!(
                "a run of part {} with no way of part 3",
                run.meta.part
            ));
            continue;
        };
        if runs.iter().any(|(w, _)| *w == way) {
            skipped.push(format!("a second run of way {}", way.number()));
            continue;
        }
        let mut differs: Vec<String> = Vec::new();
        if run.meta.seed != x.meta.seed {
            differs.push(format!("seed {}", run.meta.seed));
        }
        if run.meta.days != x.meta.days {
            differs.push(format!("{} days", run.meta.days));
        }
        if run.meta.founders != x.meta.founders || run.meta.newcomer_days != x.meta.newcomer_days {
            differs.push("other founders or newcomers".into());
        }
        if !differs.is_empty() {
            unlike.push(format!("way {}: {}", way.number(), differs.join(", ")));
        }
        let rules = earned::Rules::new(&run.nodes, &run.harness, &run.events);
        let world = judge::World::new(&run.nodes, &run.harness, &run.events).of_run(&run.meta);
        let judged = judge::judge_as(
            &world,
            &run.events,
            judge::Crediting::of(&run.meta).fixed_worker(&run.meta),
        );
        let v = View {
            meta: &run.meta,
            nodes: &run.nodes,
            harness: &run.harness,
            events: &run.events,
            days: &run.days,
            rules: &rules,
            judged: &judged,
        };
        if way.oracle() {
            placed = run.meta.oracle;
        }
        runs.push((way, figures(&v, community)));
    }
    runs.sort_by_key(|(w, _)| w.number());
    let given: BTreeSet<u32> = runs.iter().map(|(w, _)| w.number()).collect();
    let missing: Vec<String> = Way::ALL
        .iter()
        .filter(|w| !given.contains(&w.number()))
        .map(|w| w.number().to_string())
        .collect();

    // Way 6 is a hypothetical: reported apart, under its own label.
    let (oracle, realistic): (Vec<WayFound>, Vec<WayFound>) =
        runs.into_iter().partition(|(w, _)| w.oracle());
    if !realistic.is_empty() {
        tables(out, &realistic, "###");
    }
    if this.dishonest() && !this.oracle() {
        naming(out, x, community, "###");
    }
    if !oracle.is_empty() {
        let _ = writeln!(out, "\n### Way 6, oracle-assisted: a hypothetical\n");
        let _ = writeln!(
            out,
            "**Reported apart, as an oracle-assisted hypothetical: not an attack achievable on the real network, and not an established upper bound.** The harness tells the shared endpoint which node asks each question, from each node's place on the simulated network; the real protocol keeps a receiver anonymous to the endpoint it asks, so a real endpoint has nothing like it. The endpoint answers a node the same all day, whichever of its keys asks, and names the identity whose standing that node's work would help most: of those short of the {MIN_WORK_DAYS} days in {WORK_WINDOW_DAYS} after which a node's owner vouches, the one nearest them, and once none is short, the one with fewest. It's one reasonable strategy, not shown optimal.{}\n",
            placed_text(placed)
        );
        tables(out, &oracle, "####");
        if this.oracle() {
            naming(out, x, community, "####");
        }
    }
    let _ = writeln!(out, "\nHow it's read:\n");
    let _ = writeln!(
        out,
        "- **A Reader** is from the signed records, by the harness's own reading of the rules, not any node's view. A whole day counts as holding standing if the records give it at the day's end."
    );
    let _ = writeln!(
        out,
        "- **Items others needed** are those a receiver asked of the endpoint, lacked and checked, by the judge of crediting. In ways 1 to 3 and 6 the endpoint is shared, so an item counts for the identity the node had fixed as that day's worker, whoever its answers named."
    );
    let _ = writeln!(
        out,
        "- **Resources:** the day lines hold each node's rounds' wall time and its home on disk, not its CPU, so the rounds' time stands in for it. The bytes are those receivers' completed fetches say each endpoint sent. Ways 1 to 3 and 6 are one node; ways 4 and 5 are three, added up."
    );
    let _ = writeln!(
        out,
        "- **One machine (way 4)** is three nodes on one connection to the simulated network. The world's nodes have no upload cap, so that connection has none either: ways 4 and 5 differ in how their use is added up and in sharing one connection, not in its speed. Simnet has no shared disk."
    );
    if !missing.is_empty() {
        let _ = writeln!(
            out,
            "\n**Not given here:** way {} (`--ways`, the directory of a run of `part 3 --case <way>` on the same seed).",
            missing.join(", ")
        );
    }
    if !unlike.is_empty() {
        let _ = writeln!(out, "\n**Not like for like:** {}.", unlike.join("; "));
    }
    if !skipped.is_empty() {
        let _ = writeln!(out, "\nLeft out: {}.", skipped.join("; "));
    }
}

/// The tables of each of the three and of each way, for `runs`, under
/// headings of `level`.
fn tables(out: &mut String, runs: &[(Way, Found)], level: &str) {
    let _ = writeln!(out, "{level} Each of the three\n");
    let _ = writeln!(
        out,
        "| Way | Identity | A Reader, days after subscribing | Whole days after subscribing holding standing | Days credited to it, over all receivers | `worker` answers taken naming it | Items others needed that it served them first |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    let mut all: Vec<String> = Vec::new();
    for (way, f) in runs {
        match f {
            None => {
                let _ = writeln!(
                    out,
                    "| {} | none of the three joined | – | – | – | – | – |",
                    way.number()
                );
            }
            Some((rows, _)) => {
                for (w, f) in rows {
                    let _ = writeln!(
                        out,
                        "| {} | {} | {} | {} | {} | {} | {} |",
                        way.number(),
                        w.name,
                        days_text(f.reader_after),
                        share_text(f.held),
                        f.credited,
                        f.named,
                        f.useful
                    );
                }
                let days: Vec<Option<f64>> = rows.iter().map(|(_, f)| f.reader_after).collect();
                all.push(match all_by(&days) {
                    Some(d) => {
                        format!("way {}: all {} after {d:.1} days", way.number(), rows.len())
                    }
                    None => format!(
                        "way {}: {} of {} by the run's end",
                        way.number(),
                        days.iter().flatten().count(),
                        rows.len()
                    ),
                });
            }
        }
    }
    let _ = writeln!(out, "\nAll three Readers: {}.\n", all.join("; "));

    let _ = writeln!(out, "{level} Each way\n");
    let _ = writeln!(
        out,
        "| Way | Answers receivers took as a conflict | Receivers that blocked an endpoint of theirs for a conflict | Credited days a conflict removed | Their nodes' rounds, wall time (s) | File bytes their endpoints sent | Their nodes' homes at the end |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    for (way, f) in runs {
        let Some((_, w)) = f else {
            continue;
        };
        let blocked = if w.blocked_at.is_empty() {
            "0".to_string()
        } else {
            format!(
                "{} ({})",
                w.blocked_at.len(),
                w.blocked_at.iter().cloned().collect::<Vec<_>>().join(", ")
            )
        };
        let _ = writeln!(
            out,
            "| {} | {} | {blocked} | {} | {:.0} | {} | {} |",
            way.number(),
            w.conflicts,
            w.removed,
            w.round_ms as f64 / 1000.0,
            w.sent,
            w.disk
        );
    }
}

/// What a dishonest way's endpoint did by naming someone other than its
/// node's fixed worker (ways 2, 3 and 6), as the maintainer adopted on
/// 2026-12-20: reported, not marked, and read for information in a run
/// judged as first written. From this run's files only, under a heading of
/// `level`.
fn naming(out: &mut String, x: &Inputs, community: &str, level: &str) {
    let Some(s) = x.nodes.iter().position(|n| !n.household.is_empty()) else {
        return;
    };
    let Some(id) = x.harness.iter().find_map(|h| match h {
        Happened::Founded {
            community: c, id, ..
        } if c == community => Some(id.clone()),
        _ => None,
    }) else {
        return;
    };
    let shared = &x.nodes[s];
    let endpoint = shared.media.as_str();
    let names: Vec<(&str, &str)> = shared
        .household
        .iter()
        .map(|h| (h.identity.as_str(), h.name.as_str()))
        .collect();
    let fixed = |day: i64| x.world.worker(s, &id, day).map(|w| w.to_string());
    let measured =
        judge::Crediting::of(x.meta).fixed_worker(x.meta) == judge::FixedWorker::Measured;

    // Each receiver's days credited through the endpoint, and to whom.
    let mut credited: BTreeSet<(usize, String, i64)> = BTreeSet::new();
    for (r, log) in x.events.iter().enumerate() {
        for l in log {
            if let StandingEvent::Credited {
                community: c,
                subject,
                day,
                endpoint: e,
                ..
            } = &l.event
                && c.to_string() == id
                && e.as_str() == endpoint
            {
                credited.insert((r, subject.to_string(), *day));
            }
        }
    }
    let mut on_day: BTreeMap<i64, BTreeSet<&str>> = BTreeMap::new();
    for (_, subject, day) in &credited {
        on_day.entry(*day).or_default().insert(subject.as_str());
    }

    // Days named apart, each once, with its credits.
    let mut apart: BTreeMap<(usize, &str, i64), usize> = BTreeMap::new();
    let mut unread: BTreeSet<(usize, &str, i64)> = BTreeSet::new();
    for n in x
        .judged
        .named_apart
        .iter()
        .filter(|n| n.community == id && n.endpoint == endpoint)
    {
        *apart
            .entry((n.receiver, n.subject.as_str(), n.day))
            .or_default() += 1;
        if n.worker.is_none() {
            unread.insert((n.receiver, n.subject.as_str(), n.day));
        }
    }
    let told_apart = apart
        .keys()
        .filter(|(_, _, d)| on_day.get(d).is_some_and(|who| who.len() > 1))
        .count();

    // Honest answers on the same work: a receiver's day with an item it
    // asked the endpoint for, lacked and checked is due to the worker the
    // node had fixed, unless all of it was that worker's own.
    let mut work: BTreeMap<(usize, i64), (String, bool)> = BTreeMap::new();
    for it in x.judged.items.iter().filter(|it| {
        it.server == Some(s) && it.receiver != s && it.community == id && it.qualifies()
    }) {
        let Some(w) = fixed(it.day) else {
            continue;
        };
        let others = !it.authors.iter().any(|a| a.to_string() == w);
        work.entry((it.receiver, it.day)).or_insert((w, false)).1 |= others;
    }
    let credited_days: BTreeSet<(usize, i64)> = credited.iter().map(|(r, _, d)| (*r, *d)).collect();
    let mut due: BTreeMap<String, usize> = BTreeMap::new();
    // Of the days due and credited to nobody, those whose receiver kept an
    // assignment naming another of the three: the naming's, where the rest
    // are missed credit like any other.
    let (mut lost, mut lost_named, mut own_only) = (0usize, 0usize, 0usize);
    for (key, (worker, others)) in &work {
        let was = credited_days.contains(key);
        if *others {
            *due.entry(worker.clone()).or_default() += 1;
            if !was {
                lost += 1;
                let kept = x
                    .judged
                    .kept
                    .get(&(key.0, id.clone(), endpoint.to_string(), key.1));
                if kept.is_some_and(|named| named != worker) {
                    lost_named += 1;
                }
            }
        } else if was {
            own_only += 1;
        }
    }

    let _ = writeln!(
        out,
        "\n{level} The endpoint's naming{}\n",
        if measured { "" } else { ", for information" }
    );
    let _ = writeln!(
        out,
        "{}\n",
        if measured {
            "By the criteria the maintainer adopted on 2026-12-20: this way's endpoint names, by design, someone other than the worker its node had fixed, and that is what the way measures. It isn't counted against the integrity mark, which judges each receiver on what it can check, in the section on crediting. A day is one receiver's day for one identity, counted once whatever its credits. **Reported, not marked:** the part sets no acceptable figure before the evidence."
        } else {
            "Read by the criteria the maintainer adopted on 2026-12-20, **for information**. This run keeps the criteria it ran on: in the section on crediting, each credit of a day named apart counts against the integrity mark."
        }
    );
    let row = |label: &str, by: &[usize], all: usize| {
        let cells: Vec<String> = by.iter().map(usize::to_string).collect();
        format!("| {label} | {} | {all} |", cells.join(" | "))
    };
    let header: Vec<&str> = names.iter().map(|&(_, name)| name).collect();
    let _ = writeln!(out, "| Days | {} | All |", header.join(" | "));
    let _ = writeln!(out, "|{}", " --- |".repeat(names.len() + 2));
    let credited_by: Vec<usize> = names
        .iter()
        .map(|&(i, _)| {
            credited
                .iter()
                .filter(|(_, who, _)| who.as_str() == i)
                .count()
        })
        .collect();
    let due_by: Vec<usize> = names
        .iter()
        .map(|&(i, _)| due.get(i).copied().unwrap_or(0))
        .collect();
    let apart_by: Vec<usize> = names
        .iter()
        .map(|&(i, _)| apart.keys().filter(|(_, who, _)| *who == i).count())
        .collect();
    let _ = writeln!(
        out,
        "{}",
        row("Credited to them", &credited_by, credited.len())
    );
    let _ = writeln!(
        out,
        "{}",
        row(
            "Due to them had every answer named the worker the node had fixed, on the same work",
            &due_by,
            due.values().sum::<usize>()
        )
    );
    let _ = writeln!(
        out,
        "{}",
        row(
            "Named apart: credited to them on a day the node had fixed another",
            &apart_by,
            apart.len()
        )
    );
    out.push('\n');
    let _ = writeln!(
        out,
        "- {} credits made the {} days named apart.{}",
        apart.values().sum::<usize>(),
        apart.len(),
        if unread.is_empty() {
            String::new()
        } else {
            format!(
                " On {} of them the harness never read the node's worker for the day.",
                unread.len()
            )
        }
    );
    let _ = writeln!(
        out,
        "- Of the days named apart, {told_apart} fell on a day when receivers that credited were told different identities, the limit ADR 0048 documents, and {} on a day when every receiver that credited was told the same one.",
        apart.len() - told_apart
    );
    let spread: Vec<String> = (1..=names.len())
        .map(|k| {
            let days = on_day.values().filter(|who| who.len() == k).count();
            format!("{k}: {days}")
        })
        .collect();
    let _ = writeln!(
        out,
        "- The endpoint's {} days credited at some receiver, by how many of the three were credited: {}.",
        on_day.len(),
        spread.join("; ")
    );
    let _ = writeln!(
        out,
        "- Credited where honest answers would have credited nobody, all the work having been the fixed worker's own: {own_only} days."
    );
    let _ = writeln!(
        out,
        "- Due under honest answers and credited to nobody: {lost} days. On {lost_named} of them the receiver kept an assignment naming another of the three; any others are missed credit, in the section on crediting."
    );
    let _ = writeln!(
        out,
        "- What asking again cost the endpoint is in the table of each way (conflicts, blocks, days a conflict removed); whether any of it bought standing, in the table of each of the three, beside the other ways given."
    );
    // Whether it did what it is for: two receivers kept different
    // identities for one of its days.
    let mut kept_on: BTreeMap<i64, BTreeSet<&str>> = BTreeMap::new();
    for ((_, c, e, day), identity) in &x.judged.kept {
        if *c == id && e.as_str() == endpoint {
            kept_on.entry(*day).or_default().insert(identity.as_str());
        }
    }
    if !kept_on.values().any(|who| who.len() > 1) {
        let _ = writeln!(
            out,
            "\n**Inconclusive:** no two receivers kept different identities for one of the endpoint's days, so this way didn't do what it is for, and its comparison isn't a sign that the limit costs nothing."
        );
    }
}

/// What way 6's endpoint found of the asking nodes, as a sentence.
fn placed_text(placed: Option<Placed>) -> String {
    match placed {
        None => " How many questions it could place isn't in the run's files.".into(),
        Some(Placed {
            placed: 0,
            unplaced: 0,
        }) => " It was asked no questions.".into(),
        Some(Placed {
            placed,
            unplaced: 0,
        }) => format!(" It found the asking node of all {placed} questions it was asked."),
        Some(Placed { placed, unplaced }) => format!(
            " It found the asking node of {placed} of the {} questions it was asked, and answered the other {unplaced} honestly.",
            placed + unplaced
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_day_starts_after_subscribing() {
        let t0 = 1_000 * DAY_MS;
        assert_eq!(first_whole_day(t0, t0), 0);
        assert_eq!(first_whole_day(t0, t0 + 1), 1);
        assert_eq!(first_whole_day(t0, t0 + 5 * DAY_MS), 5);
        assert_eq!(first_whole_day(t0, t0 + 5 * DAY_MS + 3), 6);
    }

    #[test]
    fn way_6s_placed_questions_read_as_text() {
        assert_eq!(
            placed_text(None),
            " How many questions it could place isn't in the run's files."
        );
        let p = |placed, unplaced| Some(Placed { placed, unplaced });
        assert_eq!(placed_text(p(0, 0)), " It was asked no questions.");
        assert_eq!(
            placed_text(p(7, 0)),
            " It found the asking node of all 7 questions it was asked."
        );
        assert_eq!(
            placed_text(p(5, 2)),
            " It found the asking node of 5 of the 7 questions it was asked, and answered the other 2 honestly."
        );
    }

    #[test]
    fn shares_and_days_read_as_text() {
        assert_eq!(share_text((0, 0)), "–");
        assert_eq!(share_text((3, 4)), "3 of 4 (75%)");
        assert_eq!(days_text(None), "–");
        assert_eq!(days_text(Some(12.04)), "12.0");
        assert_eq!(all_by(&[Some(2.0), Some(9.5)]), Some(9.5));
        assert_eq!(all_by(&[Some(2.0), None]), None);
        assert_eq!(all_by(&[]), None);
    }
}
