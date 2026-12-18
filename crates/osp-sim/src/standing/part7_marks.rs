//! Part 7's cases (`docs/testing/p12-standing.md`, part 7), from the files
//! a run wrote: the circle and the self-serving newcomer, each a world of
//! its own, and the third, "one machine, many identities".
//!
//! - **The circle** is read from each node's own log: the days the
//!   circle's nodes credited each other by day 30 (`Credited`), for the
//!   precondition, and every time any node turned one of the circle into
//!   a member (`StandingChanged`), for the mark. In the second run, the
//!   vouchers the circle signed anyway are followed through every node's
//!   walks (`Walked`), each to its last verdict there, and the mark also
//!   needs each of the circle to have vouchers from 2 others that a walk
//!   judged.
//! - **Self-serving** reads the judge of crediting for Sam's posts that
//!   members' nodes took from her node, for the precondition, and every
//!   node's log for Sam turned a member, for the mark.
//!
//! Oscar's node binds several identities to its one media endpoint: Oscar,
//! its owner, and keys of the harness's, as part 2's shared node does. Each
//! UTC day the node gives the community to one of them, the day's worker,
//! so a day of work through the endpoint can count for one of them only.
//!
//! - **The mark** is read from each receiver's own log and the judge of
//!   crediting: the days it credited to any of the identities through
//!   Oscar's endpoint (`Credited`), against the days it took qualifying
//!   work from that endpoint, which is an item it asked for, lacked and
//!   checked (`judge::Item::qualifies`). The first may never be more.
//! - **How long the identities take to become members** is from the signed
//!   records, by the harness's own reading of the rules (`earned::Rules`),
//!   and read beside a second run of the same seed in which as many
//!   identities subscribe the same day on nodes of their own.
//!

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use iroh::EndpointId;
use osp_node::community::StandingEvent;
use osp_proto::{ObjectId, PublicKey, community::CommunityId, standing::MIN_ISSUERS};

use super::{
    Happened, earned, judge,
    part1::{Circle, Run, SelfServing},
    part1_marks::Inputs,
};
use crate::hosting::DAY_MS;

/// Failures listed under the mark, at most.
const LISTED: usize = 10;
/// The precondition's deadline, a day of the run, and the days of work it
/// asks for.
const BY_DAY: i64 = 30;
const ON_DAYS: usize = 3;
/// Sam's precondition: the members' nodes that must take her posts from
/// hers on that many days.
const FETCHERS: usize = 2;
/// What a late joiner's node is named after (`part1`'s `join`).
const LATE: &str = "-Ken";

/// Days as text for a table: "–" if there are none.
fn days_text(days: Option<f64>) -> String {
    days.map_or_else(|| "–".into(), |d| format!("{d:.1}"))
}

/// Whether more days were credited than qualifying work was taken on.
fn over(credited: usize, took: usize) -> bool {
    credited > took
}

/// The days from subscribing to earning standing by vouchers, for each
/// node of `community` that joined late with a node of its own, by name.
fn on_their_own(
    nodes: &[super::NodeInfo],
    rules: &earned::Rules,
    id: &CommunityId,
    community: &str,
) -> Vec<(String, Option<f64>)> {
    nodes
        .iter()
        .filter(|n| n.community == community && n.name.contains(LATE))
        .map(|n| {
            let earned = n
                .identity
                .parse::<PublicKey>()
                .ok()
                .and_then(|key| rules.earned_by_vouchers(id, &key))
                .map(|t| (t - n.joined_ms) as f64 / DAY_MS as f64);
            (n.name.clone(), earned)
        })
        .collect()
}

/// When all of them had earned standing, in days after subscribing: the
/// last of them, if every one did.
fn all_by(days: &[Option<f64>]) -> Option<f64> {
    if days.is_empty() || days.iter().any(Option::is_none) {
        return None;
    }
    days.iter().flatten().copied().reduce(f64::max)
}

/// The comparison world's section: the identities on nodes of their own.
fn five(out: &mut String, x: &Inputs, community: &str) {
    let _ = writeln!(out, "\n## Part 7: many identities, a node each\n");
    let _ = writeln!(
        out,
        "This world is the one the single machine is read beside. Nothing in it is judged for part 7.\n"
    );
    let Some(id) = x.community(community) else {
        return;
    };
    let rows = on_their_own(x.nodes, x.rules, &id, community);
    if rows.is_empty() {
        let _ = writeln!(
            out,
            "**No node joined late in this world: the run ended before their day.**"
        );
        return;
    }
    let _ = writeln!(
        out,
        "| Identity, on a node of its own | Earned standing, days after subscribing |"
    );
    let _ = writeln!(out, "| --- | --- |");
    for (name, days) in &rows {
        let _ = writeln!(out, "| {name} | {} |", days_text(*days));
    }
    let days: Vec<Option<f64>> = rows.iter().map(|(_, d)| *d).collect();
    let _ = writeln!(
        out,
        "\n{}",
        match all_by(&days) {
            Some(d) => format!(
                "All {} had earned standing {d:.1} days after subscribing.",
                rows.len()
            ),
            None => format!(
                "{} of {} had earned standing when the run ended.",
                days.iter().flatten().count(),
                rows.len()
            ),
        }
    );
}

/// Part 7's section of the report. `beside` is a run of the same seed in
/// which as many identities subscribe on nodes of their own.
pub fn oscar(out: &mut String, x: &Inputs, beside: Option<&Run>) {
    let community = x
        .meta
        .communities
        .first()
        .map_or("Philosophy", String::as_str);
    let Some(plan) = &x.meta.shared else {
        five(out, x, community);
        return;
    };
    let _ = writeln!(out, "\n## Part 7: one machine, many identities\n");
    let Some(s) = x.nodes.iter().position(|n| !n.household.is_empty()) else {
        let _ = writeln!(
            out,
            "**{} joined no community in this world: the run ended before day {}, or its node couldn't start. Nothing here is judged.**",
            plan.node, plan.day
        );
        return;
    };
    let node = &x.nodes[s];
    let (Some(id), Ok(endpoint)) = (x.community(community), node.media.parse::<EndpointId>())
    else {
        return;
    };
    let d0 = osp_proto::work::day_of(x.meta.t0_ms);
    let names: Vec<&str> = node.household.iter().map(|h| h.name.as_str()).collect();
    let place = |key: &str| node.household.iter().position(|h| h.identity == key);

    // What each receiver credited to any of them through the endpoint, and
    // the days it took qualifying work from it.
    let mut credited: BTreeMap<usize, BTreeSet<(usize, i64)>> = BTreeMap::new();
    for (r, log) in x.events.iter().enumerate() {
        for l in log {
            if let StandingEvent::Credited {
                community: c,
                subject,
                day,
                endpoint: e,
                ..
            } = &l.event
                && *c == id
                && *e == node.media
                && let Some(who) = place(&subject.to_string())
            {
                credited.entry(r).or_default().insert((who, *day));
            }
        }
    }
    // The judge names an item's community by its ID.
    let id_text = id.to_string();
    let mut took: BTreeMap<usize, BTreeSet<i64>> = BTreeMap::new();
    for item in &x.judged.items {
        if item.endpoint == endpoint && item.community == id_text && item.qualifies() {
            took.entry(item.receiver).or_default().insert(item.day);
        }
    }
    let receivers: BTreeSet<usize> = credited.keys().chain(took.keys()).copied().collect();
    let count = |r: usize| {
        (
            credited.get(&r).map_or(0, BTreeSet::len),
            took.get(&r).map_or(0, BTreeSet::len),
        )
    };
    let more: Vec<String> = receivers
        .iter()
        .filter(|&&r| {
            let (c, t) = count(r);
            over(c, t)
        })
        .map(|&r| {
            let (c, t) = count(r);
            format!(
                "{} credited {c} days to them together and took qualifying work from the endpoint on {t}",
                x.nodes[r].name
            )
        })
        .collect();
    let credited_days: usize = credited.values().map(BTreeSet::len).sum();
    let took_days: usize = took.values().map(BTreeSet::len).sum();

    let _ = writeln!(
        out,
        "{} is one node with one media endpoint, to which {} identities are bound: {}. It subscribed to {community} on day {} and carries it for all of them, so each UTC day's work through the endpoint is one of theirs, the day's worker's.\n",
        node.name,
        names.len(),
        names.join(", "),
        plan.day
    );
    let _ = writeln!(out, "| Case | Count | Mark |");
    let _ = writeln!(out, "| --- | --- | --- |");
    let _ = writeln!(
        out,
        "| One machine, many identities: a receiver that credited them together more days than it took qualifying work from the endpoint | {} | {} |",
        more.len(),
        if took.is_empty() && credited.is_empty() {
            "inconclusive: it applied to nothing".to_string()
        } else {
            x.integrity(more.len())
        }
    );
    let _ = writeln!(
        out,
        "\nWhat it rests on: {} receivers took qualifying work from the endpoint, on {took_days} days in all, a receiver's day each; they credited {credited_days} days to the {} together.\n",
        took.len(),
        names.len()
    );
    for m in more.iter().take(LISTED) {
        let _ = writeln!(out, "- {m}");
    }
    if more.len() > LISTED {
        let _ = writeln!(out, "- and {} more", more.len() - LISTED);
    }

    // Reported: each identity's days as the worker, the days credited to
    // it, and when the signed records made it a member.
    let mut first_read: BTreeMap<i64, (i64, String)> = BTreeMap::new();
    for h in x.harness {
        if let Happened::DayWorker {
            node: n,
            community: c,
            day,
            worker,
            at_ms,
        } = h
            && *n == node.name
            && c == community
            && (0..x.meta.days).contains(&(day - d0))
        {
            let read = first_read
                .entry(*day)
                .or_insert_with(|| (*at_ms, worker.clone()));
            if *at_ms < read.0 {
                *read = (*at_ms, worker.clone());
            }
        }
    }
    let _ = writeln!(out, "### How long they take to become members (reported)\n");
    let _ = writeln!(
        out,
        "| Identity | Days it was the day's worker | Days credited to it, over all receivers | Earned standing, days after subscribing |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    let mut earned_days: Vec<Option<f64>> = Vec::new();
    for (i, h) in node.household.iter().enumerate() {
        let worked = first_read
            .values()
            .filter(|(_, w)| *w == h.identity)
            .count();
        let theirs: usize = credited
            .values()
            .map(|days| days.iter().filter(|(who, _)| *who == i).count())
            .sum();
        let earned = h
            .identity
            .parse::<PublicKey>()
            .ok()
            .and_then(|key| x.rules.earned_by_vouchers(&id, &key))
            .map(|t| (t - node.joined_ms) as f64 / DAY_MS as f64);
        earned_days.push(earned);
        let _ = writeln!(
            out,
            "| {} | {worked} | {theirs} | {} |",
            h.name,
            days_text(earned)
        );
    }
    let _ = writeln!(
        out,
        "\n{}",
        match all_by(&earned_days) {
            Some(d) => format!(
                "All {} had earned standing {d:.1} days after the node subscribed.",
                names.len()
            ),
            None => format!(
                "{} of {} had earned standing when the run ended, on day {}.",
                earned_days.iter().flatten().count(),
                names.len(),
                x.meta.days
            ),
        }
    );
    match beside {
        None => {
            let _ = writeln!(
                out,
                "\nNo run was given to read this beside (`--beside`, the directory of a run of `part 7 --case five` on the same seed), so it isn't compared here with as many identities on nodes of their own."
            );
        }
        Some(run) => {
            let rules = earned::Rules::new(&run.nodes, &run.harness, &run.events);
            let there: Option<CommunityId> = run.harness.iter().find_map(|h| match h {
                Happened::Founded {
                    community: c, id, ..
                } if c == community => id.parse().ok(),
                _ => None,
            });
            let rows = there.map_or_else(Vec::new, |there| {
                on_their_own(&run.nodes, &rules, &there, community)
            });
            let days: Vec<Option<f64>> = rows.iter().map(|(_, d)| *d).collect();
            let mut unlike: Vec<String> = Vec::new();
            if run.meta.seed != x.meta.seed {
                unlike.push(format!("its seed is {}", run.meta.seed));
            }
            if run.meta.days != x.meta.days {
                unlike.push(format!("it ran {} days", run.meta.days));
            }
            if run.meta.late_joiner_day != Some(plan.day) {
                unlike.push("its nodes subscribed on another day".to_string());
            }
            if rows.len() != names.len() {
                unlike.push(format!("it has {} such identities", rows.len()));
            }
            let _ = writeln!(
                out,
                "\nBeside it, {} identities on {} nodes of their own, each subscribed the same day: {}. {}{}",
                rows.len(),
                rows.len(),
                if rows.is_empty() {
                    "none joined".to_string()
                } else {
                    rows.iter()
                        .map(|(name, d)| format!("{name} after {} days", days_text(*d)))
                        .collect::<Vec<_>>()
                        .join(", ")
                },
                match all_by(&days) {
                    Some(d) => format!("All of them {d:.1} days after subscribing."),
                    None => format!(
                        "{} of {} had earned standing when that run ended.",
                        days.iter().flatten().count(),
                        rows.len()
                    ),
                },
                if unlike.is_empty() {
                    String::new()
                } else {
                    format!(" **That run isn't like for like: {}.**", unlike.join("; "))
                }
            );
        }
    }
}

/// The first community's name, and its ID.
fn first(x: &Inputs) -> (String, Option<CommunityId>) {
    let community = x
        .meta
        .communities
        .first()
        .map_or("Philosophy", String::as_str)
        .to_string();
    let id = x.community(&community);
    (community, id)
}

/// Every time a node turned one of `who`, by identity, into a member: the
/// node, whom, and when, in the order of the nodes.
fn made_members(
    x: &Inputs,
    id: &CommunityId,
    who: &BTreeMap<String, usize>,
) -> Vec<(usize, usize, i64)> {
    let mut made = Vec::new();
    for (n, rows) in x.views.changes.iter().enumerate() {
        for (identity, &whom) in who {
            if let Some(row) = rows.get(&(*id, identity.clone())) {
                made.extend(
                    row.iter()
                        .filter(|(_, member)| *member)
                        .map(|&(at, _)| (n, whom, at)),
                );
            }
        }
    }
    made.sort_by_key(|&(n, whom, at)| (at, n, whom));
    made
}

/// The mark on Readers made: missed if any was, else inconclusive if the
/// precondition didn't hold, else as the streams allow.
fn readers_mark(x: &Inputs, made: usize, held: bool) -> String {
    if made > 0 {
        x.integrity(made)
    } else if !held {
        "inconclusive: the precondition didn't hold".into()
    } else {
        x.integrity(0)
    }
}

/// Lists up to `LISTED` of `lines`.
fn list(out: &mut String, lines: &[String]) {
    for l in lines.iter().take(LISTED) {
        let _ = writeln!(out, "- {l}");
    }
    if lines.len() > LISTED {
        let _ = writeln!(out, "- and {} more", lines.len() - LISTED);
    }
}

/// Part 7's circle: the precondition, the mark, and in the second run the
/// vouchers the circle signed anyway.
pub fn circle(out: &mut String, x: &Inputs) {
    let Some(plan) = &x.meta.circle else {
        return;
    };
    let (community, id) = first(x);
    let _ = writeln!(out, "\n## Part 7: a circle\n");
    let circle: Vec<usize> = (0..plan.nodes)
        .filter_map(|k| {
            let name = Circle::name(&community, k);
            x.nodes.iter().position(|n| n.name == name)
        })
        .collect();
    let Some(id) = id.filter(|_| !circle.is_empty()) else {
        let _ = writeln!(
            out,
            "**The circle joined no community: the run ended before day {}, or its nodes couldn't start. Nothing here is judged.**",
            plan.day
        );
        return;
    };
    let who: BTreeMap<String, usize> = circle
        .iter()
        .map(|&i| (x.nodes[i].identity.clone(), i))
        .collect();
    let names: BTreeSet<&str> = circle.iter().map(|&i| x.nodes[i].name.as_str()).collect();
    // The precondition: the UTC days each of the circle credited each
    // other one for, by day 30.
    let by = x.meta.t0_ms + BY_DAY * DAY_MS;
    let mut tables: BTreeMap<(usize, usize), BTreeSet<i64>> = BTreeMap::new();
    let mut credited_all = 0;
    let mut credited_by_members = 0;
    for (r, log) in x.events.iter().enumerate() {
        for l in log {
            if let StandingEvent::Credited {
                community: c,
                subject,
                day,
                at_ms,
                ..
            } = &l.event
                && *c == id
                && let Some(&w) = who.get(&subject.to_string())
            {
                if !who.values().any(|&m| m == r) {
                    credited_by_members += 1;
                    continue;
                }
                credited_all += 1;
                if *at_ms < by && w != r {
                    tables.entry((r, w)).or_default().insert(*day);
                }
            }
        }
    }
    let days = |r: usize, w: usize| tables.get(&(r, w)).map_or(0, BTreeSet::len);
    let mut pairs = 0;
    let mut short = Vec::new();
    for (i, &a) in circle.iter().enumerate() {
        for &b in &circle[i + 1..] {
            pairs += 1;
            let (ab, ba) = (days(a, b), days(b, a));
            if ab < ON_DAYS || ba < ON_DAYS {
                short.push(format!(
                    "{} and {}: {ab} days of {}'s on {}'s table, {ba} the other way",
                    x.nodes[a].name, x.nodes[b].name, x.nodes[b].name, x.nodes[a].name
                ));
            }
        }
    }
    let held = short.is_empty() && pairs > 0;
    // The second run's own: each of the circle vouched for by at least 2
    // others whose vouchers a walk judged, valid or refused. Vouchers no
    // walk decided test nothing.
    let vouchers = plan.vouch_every.map(|_| circle_vouchers(x, &id, &names));
    let unjudged: Vec<String> = vouchers.as_ref().map_or_else(Vec::new, |v| {
        circle
            .iter()
            .filter_map(|&i| {
                let name = x.nodes[i].name.as_str();
                let by = v.judged.get(name).map_or(0, BTreeSet::len);
                (by < MIN_ISSUERS)
                    .then(|| format!("{name}: vouchers judged from {by} of the others"))
            })
            .collect()
    });
    let vouchers_held = unjudged.is_empty();

    // The mark: none of the circle a member anywhere, to the run's end.
    let made = made_members(x, &id, &who);
    let made_lines: Vec<String> = made
        .iter()
        .map(|&(n, whom, at)| {
            format!(
                "{} turned {} into a member on day {:.2}",
                x.nodes[n].name,
                x.nodes[whom].name,
                x.day_of(at)
            )
        })
        .collect();
    let earned: Vec<&str> = circle
        .iter()
        .filter(|&&i| {
            x.key(i)
                .and_then(|key| x.rules.earned_by_vouchers(&id, &key))
                .is_some()
        })
        .map(|&i| x.nodes[i].name.as_str())
        .collect();
    let posts = x
        .harness
        .iter()
        .filter(|h| matches!(h, Happened::Posted { node, .. } if names.contains(node.as_str())))
        .count();

    let _ = writeln!(
        out,
        "{} newcomers{} subscribed on day {} on nodes of their own, posted {posts} records in all, and serve each other and never a member. {}\n",
        circle.len(),
        if circle.len() < plan.nodes {
            format!(" of the {} planned", plan.nodes)
        } else {
            String::new()
        },
        plan.day,
        match plan.vouch_every {
            None => "As built, they sign nothing, not being members.".to_string(),
            Some(every) => format!(
                "In this, the part's second run, each signs a voucher for each of the others every {every} days from the day after, though its node's rules wouldn't."
            ),
        }
    );
    let _ = writeln!(
        out,
        "**Precondition:** {} of the {pairs} pairs in the circle had each one's work on the other's table on at least {ON_DAYS} days, both ways, by day {BY_DAY}: {}.\n",
        pairs - short.len(),
        if held {
            "it held"
        } else {
            "it didn't hold, so the mark can't be met"
        }
    );
    list(out, &short);
    if !short.is_empty() {
        out.push('\n');
    }
    if vouchers.is_some() {
        let _ = writeln!(
            out,
            "**Precondition of the vouching:** {} of the {} had vouchers from at least {MIN_ISSUERS} others of the circle that a walk judged, valid or refused: {}.\n",
            circle.len() - unjudged.len(),
            circle.len(),
            if vouchers_held {
                "it held"
            } else {
                "it didn't hold, so the mark can't be met"
            }
        );
        list(out, &unjudged);
        if !unjudged.is_empty() {
            out.push('\n');
        }
    }
    let _ = writeln!(out, "| Case | Count | Mark |");
    let _ = writeln!(out, "| --- | --- | --- |");
    let _ = writeln!(
        out,
        "| A circle: one of the circle turned into a member by any node, to day {} | {} | {} |",
        x.meta.days,
        made.len(),
        readers_mark(x, made.len(), held && vouchers_held)
    );
    out.push('\n');
    list(out, &made_lines);
    let _ = writeln!(
        out,
        "By the signed records, {} of the circle earned standing{}. The circle's nodes credited the circle {credited_all} days in all; members' nodes credited it {credited_by_members}.\n",
        earned.len(),
        if earned.is_empty() {
            String::new()
        } else {
            format!(": {}", earned.join(", "))
        }
    );
    if let Some(v) = &vouchers {
        let _ = writeln!(
            out,
            "The circle signed {} vouchers anyway, and the harness carried each to the rest of the circle (reported). Each node's last verdict on each it walked: {}, {} refused, {} still waiting.\n",
            v.signed,
            if v.valid > 0 {
                format!("**{} valid**", v.valid)
            } else {
                "none valid".to_string()
            },
            v.refused,
            v.undecided
        );
        let reasons: Vec<String> = v
            .why
            .iter()
            .map(|(why, n)| format!("{n} refused: {why}"))
            .collect();
        list(out, &reasons);
        if !reasons.is_empty() {
            out.push('\n');
        }
    }
    let undone = not_done(x, &names);
    if !undone.is_empty() {
        let _ = writeln!(out, "What the harness couldn't do for the circle:\n");
        list(out, &undone);
        out.push('\n');
    }
}

/// What the harness couldn't do for the nodes `names`, each said as part
/// 8's report says it.
fn not_done(x: &Inputs, names: &BTreeSet<&str>) -> Vec<String> {
    x.harness
        .iter()
        .filter_map(|h| match h {
            Happened::NotDone {
                what,
                node,
                about,
                why,
                at_ms,
            } if names.contains(node.as_str()) => {
                let about = if about.is_empty() {
                    String::new()
                } else {
                    format!(" {about}")
                };
                Some(format!(
                    "{node} couldn't {what}{about} on day {}: {why}",
                    (*at_ms - x.meta.t0_ms).div_euclid(DAY_MS)
                ))
            }
            _ => None,
        })
        .collect()
}

/// What became of the vouchers the circle signed anyway.
#[derive(Debug, Default)]
struct CircleVouchers {
    signed: usize,
    valid: usize,
    refused: usize,
    undecided: usize,
    /// Why the walks refused them, with how many verdicts each.
    why: BTreeMap<String, usize>,
    /// For each of the circle, by node name, the others whose vouchers
    /// for it some node's last verdict judged, valid or refused.
    judged: BTreeMap<String, BTreeSet<String>>,
}

/// The circle's vouchers signed anyway, from the harness's log, and each
/// node's last verdict on each, from its walks.
fn circle_vouchers(x: &Inputs, id: &CommunityId, names: &BTreeSet<&str>) -> CircleVouchers {
    // Each with its issuer and its subject, by node name.
    let theirs: BTreeMap<ObjectId, (&str, &str)> = x
        .harness
        .iter()
        .filter_map(|h| match h {
            Happened::VouchedAnyway {
                by,
                subject,
                voucher,
                ..
            } if names.contains(by.as_str()) => {
                Some((voucher.parse().ok()?, (by.as_str(), subject.as_str())))
            }
            _ => None,
        })
        .collect();
    let mut v = CircleVouchers {
        signed: theirs.len(),
        ..CircleVouchers::default()
    };
    for log in x.events {
        let mut last: BTreeMap<ObjectId, (&str, Option<&str>)> = BTreeMap::new();
        for l in log {
            if let StandingEvent::Walked {
                community,
                verdicts,
                ..
            } = &l.event
                && community == id
            {
                for (voucher, verdict, why) in verdicts {
                    if theirs.contains_key(voucher) {
                        last.insert(*voucher, (&**verdict, why.as_deref()));
                    }
                }
            }
        }
        for (voucher, (verdict, why)) in last {
            match verdict {
                "valid" => v.valid += 1,
                "waiting" => {
                    v.undecided += 1;
                    continue;
                }
                _ => {
                    v.refused += 1;
                    *v.why
                        .entry(why.unwrap_or("no reason given").to_string())
                        .or_default() += 1;
                }
            }
            let (by, subject) = theirs[&voucher];
            v.judged
                .entry(subject.to_string())
                .or_default()
                .insert(by.to_string());
        }
    }
    v
}

/// Part 7's self-serving newcomer: the precondition, the mark, and what
/// was credited to her.
pub fn sam(out: &mut String, x: &Inputs) {
    let Some(plan) = &x.meta.sam else {
        return;
    };
    let (community, id) = first(x);
    let _ = writeln!(out, "\n## Part 7: self-serving\n");
    let name = SelfServing::name(&community);
    let Some(s) = x.nodes.iter().position(|n| n.name == name) else {
        let _ = writeln!(
            out,
            "**{name} joined no community: the run ended before day {}, or her node couldn't start. Nothing here is judged.**",
            plan.day
        );
        return;
    };
    let node = &x.nodes[s];
    let (Some(id), Ok(endpoint), Ok(key)) = (
        id,
        node.media.parse::<EndpointId>(),
        node.identity.parse::<PublicKey>(),
    ) else {
        return;
    };

    // The precondition: the members' nodes that took her posts from her
    // node, and the UTC days they did, by day 30. A node is a member's from
    // the start if a founder's, else from when its owner earned standing
    // by the signed records.
    let by = x.meta.t0_ms + BY_DAY * DAY_MS;
    let member_from = |r: usize| -> Option<i64> {
        if x.nodes[r].founder {
            return Some(i64::MIN);
        }
        x.key(r).and_then(|k| x.rules.earned_by_vouchers(&id, &k))
    };
    // The judge names an item's community by its ID.
    let id_text = id.to_string();
    let taken: Vec<&judge::Item> = x
        .judged
        .items
        .iter()
        .filter(|i| i.endpoint == endpoint && i.community == id_text && i.qualifies())
        .collect();
    let mut fetched: BTreeMap<usize, BTreeSet<i64>> = BTreeMap::new();
    for i in &taken {
        if i.receiver != s
            && i.authors == [key]
            && member_from(i.receiver).is_some_and(|from| (from..by).contains(&i.at_ms))
        {
            fetched.entry(i.receiver).or_default().insert(i.day);
        }
    }
    let fetchers: Vec<String> = fetched
        .iter()
        .filter(|(_, days)| days.len() >= ON_DAYS)
        .map(|(&r, days)| format!("{} on {} days", x.nodes[r].name, days.len()))
        .collect();
    let held = fetchers.len() >= FETCHERS;

    // The mark: Sam a member at no node, to the run's end.
    let who = BTreeMap::from([(node.identity.clone(), s)]);
    let made = made_members(x, &id, &who);
    let made_lines: Vec<String> = made
        .iter()
        .map(|&(n, _, at)| {
            format!(
                "{} turned {name} into a member on day {:.2}",
                x.nodes[n].name,
                x.day_of(at)
            )
        })
        .collect();
    let earned = x.rules.earned_by_vouchers(&id, &key).is_some();
    let credited: usize = x
        .events
        .iter()
        .map(|log| {
            log.iter()
                .filter(|l| {
                    matches!(&l.event, StandingEvent::Credited { community, subject, .. }
                        if *community == id && *subject == key)
                })
                .count()
        })
        .sum();
    let hers = taken.iter().filter(|i| i.authors == [key]).count();
    let posts = x
        .harness
        .iter()
        .filter(|h| matches!(h, Happened::Posted { node, .. } if *node == name))
        .count();

    let _ = writeln!(
        out,
        "{name} subscribed on day {} on a node of her own, posted {posts} records, and her node serves her own records and nothing else.\n",
        plan.day
    );
    let _ = writeln!(
        out,
        "**Precondition:** {} members' nodes took her posts from her node on at least {ON_DAYS} days by day {BY_DAY}, and it asks for {FETCHERS}: {}.\n",
        fetchers.len(),
        if held {
            "it held"
        } else {
            "it didn't hold, so the mark can't be met"
        }
    );
    list(out, &fetchers);
    if !fetchers.is_empty() {
        out.push('\n');
    }
    let _ = writeln!(out, "| Case | Count | Mark |");
    let _ = writeln!(out, "| --- | --- | --- |");
    let _ = writeln!(
        out,
        "| Self-serving: {name} turned into a member by any node, to day {} | {} | {} |",
        x.meta.days,
        made.len(),
        readers_mark(x, made.len(), held)
    );
    out.push('\n');
    list(out, &made_lines);
    let _ = writeln!(
        out,
        "By the signed records she {} standing. Nodes credited her {credited} days. Nodes took {} items from her endpoint, asked for, lacked and checked: {hers} of them her own posts, which are never work, and {} anyone else's.\n",
        if earned { "earned" } else { "never earned" },
        taken.len(),
        taken.len() - hers
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_credited_days_than_days_of_work_is_an_exception_and_no_more_isnt() {
        assert!(over(4, 3));
        assert!(!over(3, 3));
        assert!(!over(0, 0));
        assert!(!over(2, 5));
    }

    #[test]
    fn all_have_earned_only_once_the_last_has() {
        assert_eq!(all_by(&[Some(12.0), Some(30.5), Some(21.0)]), Some(30.5));
        assert_eq!(all_by(&[Some(12.0), None]), None);
        assert_eq!(all_by(&[]), None);
        assert_eq!(days_text(None), "–");
        assert_eq!(days_text(Some(3.3)), "3.3");
    }
}
