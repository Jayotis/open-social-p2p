//! Part 7's third case, "one machine, many identities"
//! (`docs/testing/p12-standing.md`, part 7), from the files a run wrote.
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
//! The part's circle and its self-serving case aren't here: each needs a
//! node that serves only some subscribers or only its own posts, which the
//! node has no setting for.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use iroh::EndpointId;
use osp_node::community::StandingEvent;
use osp_proto::{PublicKey, community::CommunityId};

use super::{Happened, earned, part1::Run, part1_marks::Inputs};
use crate::hosting::DAY_MS;

/// Failures listed under the mark, at most.
const LISTED: usize = 10;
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
