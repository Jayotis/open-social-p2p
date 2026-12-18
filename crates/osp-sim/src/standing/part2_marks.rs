//! Part 2's marks, "a shared node" (`docs/testing/p12-standing.md`, part
//! 2), from the files a run wrote.
//!
//! One node works for several identities, its owner and the others sharing
//! it, through one media endpoint. Each UTC day it gives each community it
//! carries to one of them, the day's worker, fixed before the day starts,
//! and tells every receiver that asks the same.
//!
//! - **What receivers were told and credited** is read from their own
//!   logs: each checked answer to `worker` (`WorkerTaken`), each refused
//!   one that carried an assignment (`WorkerFailed`), and each day credited
//!   (`Credited`).
//! - **What the node had fixed** is read from the harness's log: at each
//!   day's end the harness reads the day's workers of that day and the two
//!   after (`DayWorker`). A day's first reading that comes before the day
//!   starts is what "fixed in advance" is judged against.
//! - **Whom it carried a community for** is the harness's own setting, with
//!   the first UTC day each change applies to (`Carried`).
//! - **Standing** is earned by the signed records, as everywhere
//!   (`earned::Rules`), and shown at the shared node by its own rows for
//!   those sharing it, in each community it carries.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use iroh::EndpointId;
use osp_node::community::StandingEvent;
use osp_proto::{PublicKey, community::CommunityId};

use super::{Happened, part1_marks::Inputs, part9_marks::Row};
use crate::hosting::DAY_MS;

/// Failures listed under a mark, at most.
const LISTED: usize = 10;
/// A newcomer carried alone earns standing within this many days.
const ALONE_DAYS: i64 = 30;
/// Those sharing a community have all earned it this many days after the
/// node subscribed: day 50, for a node that subscribes on day 5.
const TOGETHER_DAYS: i64 = 45;
/// And each is a Reader at their own node on this share of the days from
/// then on.
const READER_SHARE: f64 = 0.95;

/// Whom the shared node carries a community for, from a UTC day on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Carry {
    community: String,
    /// By name.
    identities: Vec<String>,
    from_day: i64,
    at_ms: i64,
}

/// Those `community` is carried for on the UTC day `day`: the last setting
/// made that applies by then.
fn in_force<'a>(carries: &'a [Carry], community: &str, day: i64) -> Option<&'a [String]> {
    carries
        .iter()
        .filter(|c| c.community == community && c.from_day <= day)
        .max_by_key(|c| (c.from_day, c.at_ms))
        .map(|c| c.identities.as_slice())
}

/// Whether the worker, whose standing ends at `worker` (None: they hold
/// none), is among those who need the day most: nobody carried has none
/// while the worker has some, and nobody's ends sooner.
fn neediest(worker: Option<i64>, carried: &[Option<i64>]) -> bool {
    let rank = |until: Option<i64>| until.unwrap_or(i64::MIN);
    carried.iter().all(|&c| rank(worker) <= rank(c))
}

/// A participation mark's state.
fn participation(applied: usize, failed: usize) -> &'static str {
    match (applied, failed) {
        (0, _) => "inconclusive: it applied to nobody",
        (_, 0) => "met",
        _ => "**missed**",
    }
}

/// At most `LISTED` of `found`, and how many more there are.
fn listed(out: &mut String, found: &[String]) {
    for f in found.iter().take(LISTED) {
        let _ = writeln!(out, "- {f}");
    }
    if found.len() > LISTED {
        let _ = writeln!(out, "- and {} more", found.len() - LISTED);
    }
}

/// A test day for a table: "–" if there's none.
fn day_text(day: Option<f64>) -> String {
    day.map_or_else(|| "–".into(), |d| format!("{d:.1}"))
}

/// Part 2's section of the report.
pub fn shared(out: &mut String, x: &Inputs) {
    let Some(plan) = &x.meta.shared else {
        return;
    };
    let _ = writeln!(out, "\n## Part 2: a shared node\n");
    let Some(s) = x.nodes.iter().position(|n| !n.household.is_empty()) else {
        let _ = writeln!(
            out,
            "**No shared node joined this world: the run ended before day {}, or it couldn't start. Nothing here is judged.**",
            plan.day
        );
        return;
    };
    let node = &x.nodes[s];
    let endpoint: Option<EndpointId> = node.media.parse().ok();
    let d0 = osp_proto::work::day_of(x.meta.t0_ms);
    let test_day = |utc_day: i64| utc_day - d0;
    let ids: Vec<(&str, CommunityId)> = x
        .communities
        .iter()
        .filter_map(|&c| Some((c, x.community(c)?)))
        .collect();
    let name_of_id = |id: &CommunityId| ids.iter().find(|(_, i)| i == id).map(|(n, _)| *n);
    let who = |key: &str| {
        node.household
            .iter()
            .find(|h| h.identity == key)
            .map_or_else(|| x.world.name_of(key), |h| h.name.clone())
    };
    let key_of = |name: &str| {
        node.household
            .iter()
            .find(|h| h.name == name)
            .map(|h| h.identity.clone())
    };

    // What the harness set and read.
    let mut carries: Vec<Carry> = Vec::new();
    let mut fixed: BTreeMap<(String, i64), Vec<(String, i64)>> = BTreeMap::new();
    let mut restarts: Vec<i64> = Vec::new();
    let mut joined: BTreeMap<String, i64> = BTreeMap::new();
    for h in x.harness {
        match h {
            Happened::Carried {
                node: n,
                community,
                identities,
                from_day,
                at_ms,
            } if *n == node.name => carries.push(Carry {
                community: community.clone(),
                identities: identities.clone(),
                from_day: *from_day,
                at_ms: *at_ms,
            }),
            Happened::DayWorker {
                node: n,
                community,
                day,
                worker,
                at_ms,
            } if *n == node.name => fixed
                .entry((community.clone(), *day))
                .or_default()
                .push((worker.clone(), *at_ms)),
            Happened::Restarted { node: n, at_ms, .. } if *n == node.name => {
                restarts.push((at_ms - x.meta.t0_ms).div_euclid(DAY_MS));
            }
            Happened::Joined {
                node: n,
                community,
                at_ms,
                ..
            } if *n == node.name => {
                joined.entry(community.clone()).or_insert(*at_ms);
            }
            _ => {}
        }
    }

    // What receivers were told by the shared endpoint, and what every
    // receiver credited through any endpoint.
    let mut told: BTreeMap<(String, i64), BTreeMap<String, BTreeSet<usize>>> = BTreeMap::new();
    let mut credited: BTreeMap<(usize, String, String, i64), BTreeSet<String>> = BTreeMap::new();
    for (r, log) in x.events.iter().enumerate() {
        for l in log {
            match &l.event {
                StandingEvent::WorkerTaken {
                    community,
                    endpoint: e,
                    day,
                    worker,
                    ..
                } if Some(*e) == endpoint => {
                    if let Some(c) = name_of_id(community) {
                        told.entry((c.to_string(), *day))
                            .or_default()
                            .entry(worker.to_string())
                            .or_default()
                            .insert(r);
                    }
                }
                StandingEvent::WorkerFailed {
                    community,
                    endpoint: e,
                    day,
                    answer: Some((assignment, _)),
                    ..
                } if Some(*e) == endpoint => {
                    if let Some(c) = name_of_id(community) {
                        told.entry((c.to_string(), *day))
                            .or_default()
                            .entry(assignment.identity.to_string())
                            .or_default()
                            .insert(r);
                    }
                }
                StandingEvent::Credited {
                    community,
                    subject,
                    day,
                    endpoint: e,
                    ..
                } if !e.is_empty() => {
                    if let Some(c) = name_of_id(community) {
                        credited
                            .entry((r, e.clone(), c.to_string(), *day))
                            .or_default()
                            .insert(subject.to_string());
                    }
                }
                _ => {}
            }
        }
    }

    // The plan, as the harness carried it out.
    let carried_text = |c: &Carry| format!("{} for {}", c.community, c.identities.join(", "));
    let first: Vec<String> = carries
        .iter()
        .filter(|c| joined.contains_key(&c.community))
        .filter(|c| {
            !carries
                .iter()
                .any(|o| o.community == c.community && o.at_ms < c.at_ms)
        })
        .map(carried_text)
        .collect();
    let changes: Vec<&Carry> = carries
        .iter()
        .filter(|c| {
            carries
                .iter()
                .any(|o| o.community == c.community && o.at_ms < c.at_ms)
        })
        .collect();
    let _ = writeln!(
        out,
        "{} is one node with one media endpoint, shared by {}. When it subscribed it carried: {}.",
        node.name,
        node.household
            .iter()
            .map(|h| h.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        if first.is_empty() {
            "nothing".to_string()
        } else {
            first.join("; ")
        }
    );
    for c in &changes {
        let _ = writeln!(
            out,
            "- Changed on day {}: {}, from day {} on, the first day whose worker wasn't fixed yet.",
            (c.at_ms - x.meta.t0_ms).div_euclid(DAY_MS),
            carried_text(c),
            test_day(c.from_day)
        );
    }
    let _ = writeln!(
        out,
        "- Restarted on: {}. What it carries is kept in memory only, so the harness set it again after each restart, before any round.",
        if restarts.is_empty() {
            "no day".to_string()
        } else {
            restarts
                .iter()
                .map(|d| format!("day {d}"))
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    let _ = writeln!(
        out,
        "- The part says when its two changes of allocation are made and not what they change. A node's only allocation setting is whom it carries a community for, so the changes are of that.\n"
    );

    // One identity an endpoint-day.
    let twice: Vec<String> = credited
        .iter()
        .filter(|(_, subjects)| subjects.len() > 1)
        .map(|((r, e, c, day), subjects)| {
            format!(
                "{} credited {}'s endpoint in {c} on day {} to {}",
                x.nodes[*r].name,
                e.parse::<EndpointId>()
                    .ok()
                    .and_then(|e| x.world.node_of(&e))
                    .map_or_else(
                        || e.chars().take(10).collect::<String>(),
                        |n| x.nodes[n].name.clone()
                    ),
                test_day(*day),
                subjects
                    .iter()
                    .map(|k| who(k))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
        .collect();
    let of_shared: Vec<_> = credited
        .iter()
        .filter(|((_, e, _, _), _)| *e == node.media)
        .collect();
    let shared_subjects: BTreeSet<&String> = of_shared.iter().flat_map(|(_, s)| s.iter()).collect();

    // The same answer everywhere.
    let differing: Vec<String> = told
        .iter()
        .filter(|(_, workers)| workers.len() > 1)
        .map(|((c, day), workers)| {
            format!(
                "{c}, day {}: {}",
                test_day(*day),
                workers
                    .iter()
                    .map(|(k, receivers)| format!(
                        "{} told to {} receivers",
                        who(k),
                        receivers.len()
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        })
        .collect();
    let receivers_told: BTreeSet<usize> = told
        .values()
        .flat_map(|w| w.values().flatten().copied())
        .collect();

    // Fixed in advance.
    let reread: Vec<String> = fixed
        .iter()
        .filter(|(_, readings)| readings.iter().any(|r| r.0 != readings[0].0))
        .map(|((c, day), readings)| {
            format!(
                "{c}, day {}: read as {}",
                test_day(*day),
                readings
                    .iter()
                    .map(|(k, at)| format!(
                        "{} at day {}'s end",
                        who(k),
                        (at - x.meta.t0_ms).div_euclid(DAY_MS) - 1
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
        .collect();
    // A day is judged against its reading only if the reading came before
    // the day started. The node's first two days are read once they have:
    // the harness first reads at the end of the day it subscribes.
    let before = |day: i64, at_ms: i64| at_ms < day * DAY_MS;
    let mut told_other = Vec::new();
    let (mut told_judged, mut told_unread, mut told_late) = (0, 0, 0);
    for ((c, day), workers) in &told {
        match fixed.get(&(c.clone(), *day)).and_then(|r| r.first()) {
            None => told_unread += 1,
            Some((_, at)) if !before(*day, *at) => told_late += 1,
            Some((fixed_worker, _)) => {
                told_judged += 1;
                let others: Vec<String> = workers
                    .keys()
                    .filter(|k| *k != fixed_worker)
                    .map(|k| who(k))
                    .collect();
                if !others.is_empty() {
                    told_other.push(format!(
                        "{c}, day {}: {} was fixed, and receivers were told {}",
                        test_day(*day),
                        who(fixed_worker),
                        others.join(", ")
                    ));
                }
            }
        }
    }
    let mut not_carried = Vec::new();
    let mut carried_judged = 0;
    for ((c, day), readings) in &fixed {
        let Some(names) = in_force(&carries, c, *day) else {
            continue;
        };
        carried_judged += 1;
        let worker = who(&readings[0].0);
        if !names.contains(&worker) {
            not_carried.push(format!(
                "{c}, day {}: given to {worker}, and it was carried for {} then",
                test_day(*day),
                names.join(", ")
            ));
        }
    }

    // Each earns standing.
    let last = x.meta.days - 1;
    let lines = x.days.get(&node.name).map_or(&[][..], Vec::as_slice);
    let mut standing_rows = Vec::new();
    let (mut applied, mut failed) = (0, 0);
    let mut short = Vec::new();
    // The plan names a community by its place in the world.
    for (place, community) in x.meta.communities.iter().enumerate() {
        let community = community.as_str();
        let Some(carried) = plan.carries.get(place).filter(|c| !c.is_empty()) else {
            continue;
        };
        let (Some(id), Some(&joined_ms)) = (x.community(community), joined.get(community)) else {
            continue;
        };
        let alone = carried.len() == 1;
        // When standing is due, counted from the moment the node
        // subscribed, and the test day that falls in: from that day's end
        // on, staying a Reader is counted for those who share a community.
        let allowed = if alone { ALONE_DAYS } else { TOGETHER_DAYS };
        let due_ms = joined_ms + allowed * DAY_MS;
        let due = (due_ms - x.meta.t0_ms).div_euclid(DAY_MS);
        for &i in carried {
            let Some(name) = plan.names.get(i) else {
                continue;
            };
            let Some(key) = key_of(name).and_then(|k| k.parse::<PublicKey>().ok()) else {
                continue;
            };
            let earned = x.rules.earned_by_vouchers(&id, &key);
            let in_time = earned.is_some_and(|t| t <= due_ms);
            let reader_days: Vec<bool> = lines
                .iter()
                .filter(|l| l.day >= due)
                .map(|l| {
                    l.carried
                        .get(community)
                        .and_then(|rows| rows.get(&key.to_string()))
                        .is_some_and(|row| super::is_member(row))
                })
                .collect();
            let readers = reader_days.iter().filter(|&&r| r).count();
            let stayed = alone
                || reader_days.is_empty()
                || readers as f64 >= READER_SHARE * reader_days.len() as f64;
            let state = if last < due && !in_time {
                short.push(format!("{name} in {community}"));
                format!("inconclusive: the run ends before day {due}'s end")
            } else {
                applied += 1;
                if in_time && stayed {
                    "met".to_string()
                } else {
                    failed += 1;
                    "**missed**".to_string()
                }
            };
            standing_rows.push(format!(
                "| {community} | {name} | {} | {} | {:.1} | {} | {state} |",
                if alone { "alone" } else { "with others" },
                day_text(earned.map(|t| x.day_of(t))),
                x.day_of(due_ms),
                if alone {
                    "not asked".to_string()
                } else if reader_days.is_empty() {
                    "–".to_string()
                } else {
                    format!("{readers} of {}", reader_days.len())
                }
            ));
        }
    }

    // The marks.
    let nothing = |applied: usize, failed: usize| {
        if applied == 0 && failed == 0 {
            "inconclusive: it applied to nothing".to_string()
        } else {
            x.integrity(failed)
        }
    };
    let _ = writeln!(out, "| Case | Count | Mark |");
    let _ = writeln!(out, "| --- | --- | --- |");
    let _ = writeln!(
        out,
        "| One identity an endpoint-day: at any receiver, an endpoint, community and day credited to more than one identity | {} | {} |",
        twice.len(),
        nothing(credited.len(), twice.len())
    );
    let _ = writeln!(
        out,
        "| The same answer everywhere: a community and day for which the shared endpoint told receivers different identities | {} | {} |",
        differing.len(),
        nothing(told.len(), differing.len())
    );
    let _ = writeln!(
        out,
        "| Fixed in advance: a day whose worker differed between two readings | {} | {} |",
        reread.len(),
        nothing(fixed.len(), reread.len())
    );
    let _ = writeln!(
        out,
        "| Fixed in advance: a day for which a receiver was told someone other than the worker read before the day started | {} | {} |",
        told_other.len(),
        nothing(told_judged, told_other.len())
    );
    let _ = writeln!(
        out,
        "| Fixed in advance: a day given to someone the node didn't carry the community for then, each change counted from the day it was due | {} | {} |",
        not_carried.len(),
        nothing(carried_judged, not_carried.len())
    );
    let _ = writeln!(
        out,
        "| Each earns standing: those carried who didn't earn it in time, or didn't stay Readers | {failed} of {applied} | {} |",
        participation(applied, failed)
    );
    let _ = writeln!(
        out,
        "\nWhat they rest on: {} endpoint-days credited at receivers, {} of them the shared endpoint's, to {} of those sharing it; {} community-days for which {} receivers were told a worker by it; {} community-days read, {} of them told to a receiver after a reading made before the day started.{}{}",
        credited.len(),
        of_shared.len(),
        shared_subjects.len(),
        told.len(),
        receivers_told.len(),
        fixed.len(),
        told_judged,
        if told_late > 0 {
            format!(
                " {told_late} community-days were told whose first reading came once the day had started (the node's first two days): they aren't judged against it."
            )
        } else {
            String::new()
        },
        if told_unread > 0 {
            format!(" {told_unread} community-days were told and never read.")
        } else {
            String::new()
        }
    );
    for (title, found) in [
        ("Credited to more than one identity", &twice),
        ("Told differently", &differing),
        ("Read differently", &reread),
        ("Told other than fixed", &told_other),
        ("Given to someone not carried", &not_carried),
    ] {
        if !found.is_empty() {
            let _ = writeln!(out, "\n{title}:\n");
            listed(out, found);
        }
    }

    // Each earns standing.
    let _ = writeln!(out, "\n### Each earns standing\n");
    let _ = writeln!(
        out,
        "Earned by the signed records. One carried alone has {ALONE_DAYS} days from the moment the node subscribes; those who share a community have {TOGETHER_DAYS} (day 50, for a node that subscribes as day 5 starts), and from then each is to be a Reader by the shared node's own rows at {:.0}% of the days' ends. Only those the node carried from the start are judged; one added by a change is in the table below, not here.\n",
        READER_SHARE * 100.0
    );
    let _ = writeln!(
        out,
        "| Community | Identity | Carried | Earned standing (day) | Due by (day) | Reader at day's end from then | Mark |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    for r in &standing_rows {
        let _ = writeln!(out, "{r}");
    }
    if !short.is_empty() {
        let _ = writeln!(
            out,
            "\nNot judged, the run being too short: {}.",
            short.join("; ")
        );
    }

    // Who needed it most.
    let _ = writeln!(out, "\n### Who needed it most (reported)\n");
    let _ = writeln!(
        out,
        "For each community carried for more than one identity: each day's worker, beside when each one's standing would end (`valid_until`, as a test day; \"none\" for no standing) by the shared node's own rows at the end of the day its last round fixed that worker. A day goes to whoever needs it most: one with no standing, then the one whose standing ends soonest. Days given to someone else are counted; the rows are read just after the worker was fixed, not at that moment.\n"
    );
    for &community in x.communities {
        let days: Vec<(i64, &String)> = fixed
            .iter()
            .filter(|((c, _), _)| c == community)
            .map(|((_, day), readings)| (*day, &readings[0].0))
            .collect();
        let several = days
            .iter()
            .any(|(day, _)| in_force(&carries, community, *day).is_some_and(|n| n.len() > 1));
        if !several {
            continue;
        }
        let names: Vec<&String> = plan.names.iter().collect();
        let _ = writeln!(out, "**{community}**\n");
        let _ = writeln!(
            out,
            "| Day | Carried for | Worker | {} | To the one who needed it most |",
            names
                .iter()
                .map(|n| format!("{n}: standing until"))
                .collect::<Vec<_>>()
                .join(" | ")
        );
        let _ = writeln!(
            out,
            "| --- | --- | --- | {} | --- |",
            names.iter().map(|_| "---").collect::<Vec<_>>().join(" | ")
        );
        let (mut judged, mut elsewhere) = (0, 0);
        let mut given: BTreeMap<String, usize> = BTreeMap::new();
        for (day, worker) in days {
            let Some(carried) = in_force(&carries, community, day) else {
                continue;
            };
            let worker = who(worker);
            if test_day(day) <= last {
                *given.entry(worker.clone()).or_default() += 1;
            }
            // The rows at the end of the test day whose last round fixed
            // this day's worker: two days before.
            let rows = lines
                .iter()
                .find(|l| l.day == test_day(day) - 2)
                .and_then(|l| l.carried.get(community));
            let until = |name: &String| -> Option<Option<i64>> {
                let rows = rows?;
                let key = key_of(name)?;
                Some(
                    rows.get(&key)
                        .and_then(|row| Row::read(row))
                        .filter(|r| r.status == "member")
                        .and_then(|r| r.status_ms),
                )
            };
            let shown: Vec<String> = names
                .iter()
                .map(|n| match until(n) {
                    _ if !carried.contains(n) => "not carried".to_string(),
                    None => "–".to_string(),
                    Some(None) => "none".to_string(),
                    Some(Some(t)) => format!("{:.1}", x.day_of(t)),
                })
                .collect();
            let known: Option<Vec<Option<i64>>> = carried.iter().map(&until).collect();
            let verdict = match (known, until(&worker)) {
                (Some(all), Some(w)) if carried.len() > 1 => {
                    judged += 1;
                    if neediest(w, &all) {
                        "yes"
                    } else {
                        elsewhere += 1;
                        "**no**"
                    }
                }
                _ => "–",
            };
            let _ = writeln!(
                out,
                "| {} | {} | {worker} | {} | {verdict} |",
                test_day(day),
                carried.join(", "),
                shown.join(" | ")
            );
        }
        let _ = writeln!(
            out,
            "\nDays given, to the run's end: {}. Days judged (several carried, and rows read): {judged}; given to someone other than the one who needed it most: {elsewhere}.\n",
            if given.is_empty() {
                "none".to_string()
            } else {
                given
                    .iter()
                    .map(|(n, d)| format!("{n} {d}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::standing::part1::{Change, Shared};

    fn carry(community: &str, identities: &[&str], from_day: i64, at_ms: i64) -> Carry {
        Carry {
            community: community.into(),
            identities: identities.iter().map(|s| s.to_string()).collect(),
            from_day,
            at_ms,
        }
    }

    #[test]
    fn a_change_of_whom_a_community_is_carried_for_applies_from_its_day() {
        let carries = [
            carry("Gardening", &["Sam"], 105, 1),
            carry("Cooking", &["Kim", "Sam", "Jo"], 105, 2),
            carry("Gardening", &["Sam", "Jo"], 162, 3),
            carry("Gardening", &["Sam"], 191, 4),
        ];
        let at = |day: i64| in_force(&carries, "Gardening", day).map(<[String]>::to_vec);
        assert_eq!(at(104), None, "before it subscribed");
        assert_eq!(at(105), Some(vec!["Sam".to_string()]));
        assert_eq!(at(161), Some(vec!["Sam".to_string()]), "a fixed day stays");
        assert_eq!(at(162), Some(vec!["Sam".to_string(), "Jo".to_string()]));
        assert_eq!(at(190), Some(vec!["Sam".to_string(), "Jo".to_string()]));
        assert_eq!(at(191), Some(vec!["Sam".to_string()]));
        // Another community's settings aren't this one's.
        assert_eq!(
            in_force(&carries, "Cooking", 200).map(<[String]>::len),
            Some(3)
        );
        assert_eq!(in_force(&carries, "Philosophy", 200), None);
        // Two settings for one day: the later one made.
        let twice = [
            carry("Cooking", &["Kim"], 105, 1),
            carry("Cooking", &["Jo"], 105, 2),
        ];
        assert_eq!(
            in_force(&twice, "Cooking", 105).map(<[String]>::to_vec),
            Some(vec!["Jo".to_string()])
        );
    }

    #[test]
    fn the_day_goes_to_whoever_needs_it_most() {
        // Nobody with standing: anyone is among the neediest.
        assert!(neediest(None, &[None, None, None]));
        // One with none comes before any with some.
        assert!(neediest(None, &[None, Some(50), Some(40)]));
        assert!(!neediest(Some(40), &[None, Some(50), Some(40)]));
        // Then whose ends soonest; a tie is either's.
        assert!(neediest(Some(40), &[Some(40), Some(50), Some(40)]));
        assert!(!neediest(Some(50), &[Some(40), Some(50)]));
    }

    #[test]
    fn the_plan_says_when_a_change_applies() {
        // During a day tomorrow is fixed already; as a day starts it isn't.
        assert_eq!(Shared::applies_from(60, false), 62);
        assert_eq!(Shared::applies_from(90, true), 91);
        let plan = Shared {
            node: "Shared".into(),
            day: 5,
            names: vec!["Kim".into(), "Sam".into(), "Jo".into()],
            carries: vec![vec![0], vec![1], vec![0, 1, 2]],
            restarts: vec![30, 61],
            changes: vec![
                Change {
                    day: 60,
                    early: false,
                    community: 1,
                    identities: vec![1, 2],
                },
                Change {
                    day: 90,
                    early: true,
                    community: 1,
                    identities: vec![1],
                },
            ],
        };
        assert_eq!(plan.carried_on(1, 61), [1]);
        assert_eq!(plan.carried_on(1, 62), [1, 2]);
        assert_eq!(plan.carried_on(1, 90), [1, 2]);
        assert_eq!(plan.carried_on(1, 91), [1]);
        assert_eq!(
            plan.carried_on(2, 100),
            [0, 1, 2],
            "Cooking's aren't changed"
        );
        assert_eq!(plan.carried_on(7, 100), Vec::<usize>::new());
    }

    #[test]
    fn marks_and_days_read_plainly() {
        assert_eq!(participation(0, 0), "inconclusive: it applied to nobody");
        assert_eq!(participation(3, 0), "met");
        assert_eq!(participation(3, 1), "**missed**");
        assert_eq!(day_text(Some(12.34)), "12.3");
        assert_eq!(day_text(None), "–");
    }
}
