//! Part 4, "a receiver catching a changed assignment"
//! (`docs/testing/p12-standing.md`, part 4), from the files a run wrote.
//! Each mark is read from the nodes' own logs, from the moment Bob's node
//! took the changed answer, as it logged it. The node writes what the
//! conflict takes and its block first, in one write, and logs the answer
//! it took after: the marks read from the start of that write.
//!
//! - **Found:** Bob's node's `WorkerTaken` for the shared endpoint's day,
//!   taken as a conflict, between the changed answer given and the end of
//!   the receiver's round alone, as the harness logged both; and its
//!   `Blocked`.
//! - **Earlier days:** the days Bob's node held credited with the shared
//!   endpoint as a source just before (each `Credited` that kept it as a
//!   source, less each `SourceRemoved` before and each row `Removed` whole
//!   before, as a day older than the 30 days kept is, with no
//!   `SourceRemoved`), and those of them the conflict didn't take
//!   (`SourceRemoved` for a conflict, then).
//! - **Other endpoints' days:** the days Bob's node credited through
//!   Kim's second endpoint, and those a conflict took from it.
//! - **The exclusion:** `Credited` from the shared endpoint at Bob's node
//!   from the conflict to the end of its block, and after.
//! - **Vouchers already signed:** for each voucher signed before the
//!   conflict, at each node that had found it valid by then, any verdict
//!   other than `valid` after it and before the voucher's 30 days are over
//!   (`Walked`).
//! - **Other receivers:** conflicts found, blocks and credits taken for a
//!   conflict at any node but Bob's, from then on.
//!
//! A mark that had nothing to judge is inconclusive, never met (the
//! spec's rule on preconditions): "Earlier days" if Bob's node held no
//! day through the shared endpoint, "Other endpoints' days" if it credited
//! none through Kim's second endpoint, and "Vouchers already signed" if
//! no node had found a voucher valid by the conflict.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use osp_node::community::{Logged, Removal, StandingEvent, TakenAs};

use super::{Happened, earned::VALID_MS, part1::Changed, part1_marks::Inputs};
use crate::hosting::DAY_MS;

/// What the harness logged of the changed answer.
struct Answer<'a> {
    /// The shared node and the receiver (Bob), by their place in `nodes`.
    node: usize,
    receiver: usize,
    /// The UTC day asked about.
    day: i64,
    fixed: &'a str,
    named: &'a str,
    /// When the shared endpoint gave it, and when the receiver's round
    /// alone, the one it was given in, ended.
    at_ms: i64,
    round_end_ms: i64,
}

/// "yes" or "**no**".
fn met(ok: bool) -> &'static str {
    if ok { "yes" } else { "**no**" }
}

/// The state of a mark that judged `judged` cases, of which `failed`
/// failed: missed if any did, inconclusive for `why` if there was none to
/// judge, else met. Nothing to judge is never a mark met.
fn state(judged: usize, failed: usize, why: &str) -> String {
    if failed > 0 {
        met(false).to_string()
    } else if judged == 0 {
        format!("inconclusive: {why}")
    } else {
        met(true).to_string()
    }
}

/// The name a key goes by among those sharing a node, or its first
/// characters.
fn who(x: &Inputs, key: &str) -> String {
    x.nodes
        .iter()
        .flat_map(|n| &n.household)
        .find(|h| h.identity == key)
        .map_or_else(|| key.chars().take(10).collect(), |h| h.name.clone())
}

/// The days `events` credited with `endpoint` as a source before the
/// event at `before`, as subject and UTC day, less those taken from it
/// before then, and less the rows removed whole before then.
fn held_through(events: &[Logged], endpoint: &str, before: usize) -> BTreeSet<(String, i64)> {
    // By community too: a row removed whole is one community's.
    let mut held: BTreeSet<(String, String, i64)> = BTreeSet::new();
    for l in &events[..before] {
        match &l.event {
            StandingEvent::Credited {
                community,
                subject,
                day,
                endpoint: e,
                source_kept: true,
                ..
            } if e == endpoint => {
                held.insert((community.to_string(), subject.to_string(), *day));
            }
            StandingEvent::SourceRemoved {
                community,
                subject,
                day,
                endpoint: e,
                ..
            } if e == endpoint => {
                held.remove(&(community.to_string(), subject.to_string(), *day));
            }
            // A row removed whole takes its sources with it, and the node
            // logs no `SourceRemoved` for them: a day older than the 30
            // days kept, the subject past the community's bound, or a row
            // left with no source.
            StandingEvent::Removed {
                community,
                subject,
                day,
                ..
            } => {
                held.remove(&(community.to_string(), subject.to_string(), *day));
            }
            _ => {}
        }
    }
    held.into_iter().map(|(_, s, d)| (s, d)).collect()
}

/// Where the write that `found`, Bob's node's `WorkerTaken` for a
/// conflict, followed starts in `events`: its first source taken or block
/// for a conflict with `endpoint`, after the answer was given at
/// `given_ms`; `found` if it logged neither.
fn write_start(events: &[Logged], endpoint: &str, found: usize, given_ms: i64) -> usize {
    events[..found]
        .iter()
        .position(|l| match &l.event {
            StandingEvent::SourceRemoved {
                endpoint: e,
                removal: Removal::Conflict,
                at_ms,
                ..
            } => e == endpoint && *at_ms >= given_ms,
            StandingEvent::Blocked {
                endpoint: e,
                removal: Removal::Conflict,
                at_ms,
                ..
            } => e.to_string() == endpoint && *at_ms >= given_ms,
            _ => false,
        })
        .unwrap_or(found)
}

/// The sources `events` took from `endpoint` for a conflict from the
/// event at `from` on.
fn taken_for_conflict(events: &[Logged], endpoint: &str, from: usize) -> BTreeSet<(String, i64)> {
    events[from..]
        .iter()
        .filter_map(|l| match &l.event {
            StandingEvent::SourceRemoved {
                subject,
                day,
                endpoint: e,
                removal: Removal::Conflict,
                ..
            } if e == endpoint => Some((subject.to_string(), *day)),
            _ => None,
        })
        .collect()
}

/// Each voucher's verdicts at one node, in order: when, and whether
/// `valid`.
fn verdicts(events: &[Logged]) -> BTreeMap<osp_proto::ObjectId, Vec<(i64, bool)>> {
    let mut out: BTreeMap<_, Vec<(i64, bool)>> = BTreeMap::new();
    for l in events {
        if let StandingEvent::Walked {
            verdicts, at_ms, ..
        } = &l.event
        {
            for (id, verdict, _) in verdicts {
                out.entry(*id)
                    .or_default()
                    .push((*at_ms, &**verdict == "valid"));
            }
        }
    }
    out
}

/// Part 4's section of the report.
pub fn changed(out: &mut String, x: &Inputs) {
    let _ = writeln!(
        out,
        "\n## Part 4: a receiver catching a changed assignment\n"
    );
    let (Some(plan), Some(shared)) = (&x.meta.changed, &x.meta.shared) else {
        let _ = writeln!(out, "**This run has no part 4 plan.**");
        return;
    };
    let index = |name: &str| x.nodes.iter().position(|n| n.name == name);
    let utc0 = osp_proto::work::day_of(x.meta.t0_ms);
    let kim = shared
        .names
        .get(plan.identity)
        .map_or("nobody", String::as_str);
    let second = index(&Changed::second_node(kim));

    // What the harness did.
    let mut asked = None;
    let mut answer = None;
    let mut not_done = Vec::new();
    for h in x.harness {
        match h {
            Happened::AskedAgain {
                receiver, at_ms, ..
            } => asked = Some((receiver.as_str(), *at_ms)),
            Happened::ChangedAnswer {
                node,
                receiver,
                day,
                fixed,
                named,
                at_ms,
                round_end_ms,
            } => {
                if let (Some(node), Some(receiver)) = (index(node), index(receiver)) {
                    answer = Some(Answer {
                        node,
                        receiver,
                        day: *day,
                        fixed,
                        named,
                        at_ms: *at_ms,
                        round_end_ms: *round_end_ms,
                    });
                }
            }
            Happened::NotDone {
                what, node, why, ..
            } if what == "ask again" => {
                not_done.push(format!("{node}'s node: {why}"));
            }
            _ => {}
        }
    }
    let Some(a) = answer else {
        let why = match asked {
            None => format!(
                "no receiver's node held the shared endpoint's assignment for day {} during that day, so nobody was asked again",
                plan.day
            ),
            Some((receiver, at)) => format!(
                "{receiver}'s node was set to ask again on day {:.2}, and the changed answer was never given{}",
                x.day_of(at),
                if not_done.is_empty() {
                    String::new()
                } else {
                    format!(": {}", not_done.join("; "))
                }
            ),
        };
        let _ = writeln!(out, "**Not done:** {why}. Nothing here is judged.");
        return;
    };
    let name = |i: usize| x.nodes[i].name.as_str();
    let bob = name(a.receiver);
    let shared_media = x.nodes[a.node].media.as_str();
    let second_media = second.map(|k| x.nodes[k].media.as_str());
    let at_bob = &x.events[a.receiver];
    let _ = writeln!(
        out,
        "On day {:.2}, {}'s endpoint answered {bob}'s question about day {} naming {}, where the day's worker it had fixed is {}.\n",
        x.day_of(a.at_ms),
        name(a.node),
        a.day - utc0,
        who(x, a.named),
        who(x, a.fixed),
    );

    // Found: the conflict, as Bob's node took it.
    let found = at_bob.iter().position(|l| {
        matches!(&l.event, StandingEvent::WorkerTaken {
            endpoint,
            day,
            taken_as: TakenAs::Conflict,
            ..
        } if endpoint.to_string() == shared_media && *day == a.day)
    });
    let Some(found) = found else {
        let _ = writeln!(
            out,
            "| Case | Mark | Here | Met |\n| --- | --- | --- | --- |\n| Found | {bob}'s node records the conflict at the time the second answer is taken | it never did | **no** |"
        );
        return;
    };
    let found_ms = match &at_bob[found].event {
        StandingEvent::WorkerTaken { at_ms, .. } => *at_ms,
        _ => a.at_ms,
    };
    let start = write_start(at_bob, shared_media, found, a.at_ms);
    let start_ms = match &at_bob[start].event {
        StandingEvent::SourceRemoved { at_ms, .. } | StandingEvent::Blocked { at_ms, .. } => *at_ms,
        _ => found_ms,
    };
    let block = at_bob[start..].iter().find_map(|l| match &l.event {
        StandingEvent::Blocked {
            endpoint,
            until_ms,
            removal: Removal::Conflict,
            at_ms,
            ..
        } if endpoint.to_string() == shared_media => Some((*at_ms, *until_ms)),
        _ => None,
    });
    let until = block.map_or(found_ms + 30 * DAY_MS, |(_, until)| until);

    // Earlier days.
    let held = held_through(at_bob, shared_media, start);
    let taken = taken_for_conflict(at_bob, shared_media, start);
    let left = held.iter().filter(|d| !taken.contains(*d)).count();

    // Other endpoints' days: Kim's second endpoint's.
    // Held when the conflict came: by the run's end, days older than the 30
    // days kept have gone for their age.
    let through_second: BTreeSet<(String, i64)> = second_media
        .map(|e| held_through(at_bob, e, start))
        .unwrap_or_default();
    let credited_second: BTreeSet<(String, i64)> = second_media.map_or_else(BTreeSet::new, |e| {
        at_bob
            .iter()
            .filter_map(|l| match &l.event {
                StandingEvent::Credited {
                    subject,
                    day,
                    endpoint,
                    source_kept: true,
                    ..
                } if endpoint == e => Some((subject.to_string(), *day)),
                _ => None,
            })
            .collect()
    });
    let second_taken = second_media.map_or(0, |e| taken_for_conflict(at_bob, e, 0).len());

    // The exclusion.
    let credited_from_shared: Vec<i64> = at_bob[start..]
        .iter()
        .filter_map(|l| match &l.event {
            StandingEvent::Credited {
                endpoint, at_ms, ..
            } if endpoint == shared_media => Some(*at_ms),
            _ => None,
        })
        .collect();
    let inside = credited_from_shared.iter().filter(|&&t| t < until).count();
    let after: Vec<i64> = credited_from_shared
        .iter()
        .copied()
        .filter(|&t| t >= until)
        .collect();
    let end_ms = x.day_at(x.meta.days);
    let worked_after = at_bob
        .iter()
        .filter(|l| {
            matches!(&l.event, StandingEvent::WorkNoted { endpoint, at_ms, .. }
                if endpoint.to_string() == shared_media && *at_ms >= until)
        })
        .count();

    // Vouchers already signed.
    let signed: Vec<&super::earned::Voucher> = x
        .rules
        .vouchers
        .values()
        .filter(|v| v.published_ms < found_ms)
        .collect();
    let (mut valid_before, mut changed) = (0, 0);
    for events in x.events {
        let walked = verdicts(events);
        for v in &signed {
            let Some(seen) = walked.get(&v.id) else {
                continue;
            };
            let before = seen.iter().take_while(|(t, _)| *t <= found_ms).last();
            if before.is_some_and(|(_, valid)| *valid) {
                valid_before += 1;
                let expires = v.published_ms + VALID_MS;
                if seen
                    .iter()
                    .any(|(t, valid)| *t > found_ms && *t < expires && !valid)
                {
                    changed += 1;
                }
            }
        }
    }

    // Other receivers: from the start of the conflict's write at Bob's.
    let mut others = 0;
    for (i, events) in x.events.iter().enumerate() {
        if i == a.receiver {
            continue;
        }
        others += events
            .iter()
            .filter(|l| match &l.event {
                StandingEvent::WorkerTaken {
                    taken_as: TakenAs::Conflict,
                    at_ms,
                    ..
                } => *at_ms >= start_ms,
                StandingEvent::Blocked {
                    removal: Removal::Conflict,
                    at_ms,
                    ..
                }
                | StandingEvent::SourceRemoved {
                    removal: Removal::Conflict,
                    at_ms,
                    ..
                }
                | StandingEvent::Removed {
                    removal: Removal::Conflict,
                    at_ms,
                    ..
                } => *at_ms >= start_ms,
                _ => false,
            })
            .count();
    }

    // "At the time the second answer is taken": the endpoint gives it and
    // Bob's node takes it, each reading the clock itself, so it's met if
    // the conflict is recorded in the round the answer was given.
    let in_round = (a.at_ms..=a.round_end_ms).contains(&found_ms);
    let _ = writeln!(out, "| Case | Mark | Here | Met |");
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    let _ = writeln!(
        out,
        "| Found | {bob}'s node records the conflict at the time the second answer is taken | on day {:.2}, {} | {} |",
        x.day_of(found_ms),
        if in_round {
            format!(
                "in the round the answer was given, {} ms after it",
                found_ms - a.at_ms
            )
        } else {
            format!(
                "{} s from the answer, outside the round it was given",
                (found_ms - a.at_ms) / 1000
            )
        },
        met(in_round)
    );
    let _ = writeln!(
        out,
        "| Earlier days | Every day credited at {bob}'s node with the shared endpoint as a source loses it: **0** left | {left} of {} left | {} |",
        held.len(),
        state(
            held.len(),
            left,
            &format!("{bob}'s node held no day through the shared endpoint")
        )
    );
    let _ = writeln!(
        out,
        "| Other endpoints' days | Days at {bob}'s node credited through {kim}'s second endpoint stay: **0** removed | {} | {} |",
        match second_media {
            None => "her second endpoint never joined".to_string(),
            Some(_) if credited_second.is_empty() => {
                "none was credited through it here: nothing to keep".to_string()
            }
            Some(_) => format!(
                "{second_taken} removed for a conflict, of {} credited; {} held when the conflict came",
                credited_second.len(),
                through_second.len()
            ),
        },
        state(
            credited_second.len(),
            second_taken,
            "no day was credited through it"
        )
    );
    let _ = writeln!(
        out,
        "| The exclusion | Nothing from the shared endpoint credited at {bob}'s node until its block ends, 30 days from the conflict: **0** inside; and credited again after | {inside} inside, the block {}; after it, {} | {} |",
        match block {
            Some((at, until)) => format!("{:.1} days long", (until - at) as f64 / DAY_MS as f64),
            None => "**not logged**".to_string(),
        },
        if until >= end_ms {
            "the run ended first".to_string()
        } else if let Some(&first) = after.first() {
            format!(
                "{} credited, the first on day {:.2}",
                after.len(),
                x.day_of(first)
            )
        } else {
            format!("none credited, with {worked_after} items of its work noted")
        },
        met(inside == 0 && block.is_some())
    );
    let _ = writeln!(
        out,
        "| Vouchers already signed | Every voucher signed before the conflict stays valid to its expiry, at every node: **0** changed | {changed} of {valid_before} verdicts valid by then changed, at {} nodes, of {} vouchers | {} |",
        x.events.len(),
        signed.len(),
        state(
            valid_before,
            changed,
            "no node had found a voucher valid by the conflict"
        )
    );
    let _ = writeln!(
        out,
        "| Other receivers | No other receiver's work rows, assignments or blocks change because of it: **0** | {others} conflicts, blocks or credits taken for a conflict elsewhere | {} |",
        met(others == 0)
    );
    let _ = writeln!(
        out,
        "\n**How it's read.** The days are the run's, from day 0. A day credited counts once per subject and UTC day, as the node keeps it, and only where the shared endpoint was kept as one of its sources (at most 4). Credited again after the block is reported, not marked: it needs the shared endpoint to serve {bob}'s node again before the run ends. A voucher's verdicts are each node's own `Walked` ones; one not decided by the conflict isn't counted. A mark with nothing to judge is inconclusive, not met. Other receivers' later standing can change, since vouchers {bob}'s node no longer signs are legitimately missing; that's not read here."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logged(seq: u64, event: StandingEvent) -> Logged {
        Logged { seq, event }
    }

    #[test]
    fn a_mark_with_nothing_to_judge_is_inconclusive_not_met() {
        assert_eq!(state(0, 0, "nothing held"), "inconclusive: nothing held");
        assert_eq!(state(3, 0, "nothing held"), "yes");
        assert_eq!(state(3, 1, "nothing held"), "**no**");
        // A failure counts whatever else there was to judge.
        assert_eq!(state(0, 1, "nothing held"), "**no**");
    }

    #[test]
    fn what_was_held_through_an_endpoint_is_read_up_to_the_conflict() {
        let community =
            osp_proto::community::CommunityId::of_founding(osp_proto::ObjectId::of(b"part 4"));
        let subject = osp_proto::SecretKey::generate().public();
        let credited = |day: i64, endpoint: &str, at_ms: i64| StandingEvent::Credited {
            community,
            subject,
            day,
            endpoint: endpoint.into(),
            new_day: true,
            source_kept: true,
            at_ms,
        };
        let removed =
            |day: i64, endpoint: &str, removal: Removal, at_ms: i64| StandingEvent::SourceRemoved {
                community,
                subject,
                day,
                endpoint: endpoint.into(),
                removal,
                at_ms,
            };
        // A row removed whole, as the node logs a day older than the 30
        // days kept: `Removed`, with no `SourceRemoved` for its sources.
        let gone = |community, day: i64, removal: Removal, at_ms: i64| StandingEvent::Removed {
            community,
            subject,
            day,
            removal,
            limit: None,
            at_ms,
        };
        let elsewhere =
            osp_proto::community::CommunityId::of_founding(osp_proto::ObjectId::of(b"elsewhere"));
        let events = vec![
            logged(0, credited(1, "shared", 10)),
            logged(1, credited(2, "shared", 20)),
            logged(2, credited(2, "second", 21)),
            logged(3, gone(community, 1, Removal::Age, 30)),
            logged(4, credited(3, "shared", 40)),
            // Another community's row: not this one's.
            logged(5, gone(elsewhere, 3, Removal::Age, 45)),
            // The conflict, then what it took: day 3's row had no other
            // source, and goes whole.
            logged(6, removed(2, "shared", Removal::Conflict, 50)),
            logged(7, removed(3, "shared", Removal::Conflict, 50)),
            logged(8, gone(community, 3, Removal::Conflict, 50)),
            // Day 2, kept through the second endpoint, goes for its age
            // before the run's end.
            logged(9, gone(community, 2, Removal::Age, 90)),
        ];
        let held = held_through(&events, "shared", 6);
        let days: Vec<i64> = held.iter().map(|(_, d)| *d).collect();
        assert_eq!(days, [2, 3], "day 1 went for its age before");
        let taken = taken_for_conflict(&events, "shared", 6);
        assert_eq!(held.difference(&taken).count(), 0);
        assert!(taken_for_conflict(&events, "second", 0).is_empty());
        // The second endpoint's day was held when the conflict came, and
        // had gone for its age by the end.
        assert_eq!(held_through(&events, "second", 6).len(), 1);
        assert!(held_through(&events, "second", events.len()).is_empty());
    }

    #[test]
    fn the_conflicts_write_is_read_from_before_the_answer_taken_is_logged() {
        let community =
            osp_proto::community::CommunityId::of_founding(osp_proto::ObjectId::of(b"part 4"));
        let subject = osp_proto::SecretKey::generate().public();
        let credited = |day: i64, at_ms: i64| StandingEvent::Credited {
            community,
            subject,
            day,
            endpoint: "shared".into(),
            new_day: true,
            source_kept: true,
            at_ms,
        };
        let removed = |day: i64, removal: Removal, at_ms: i64| StandingEvent::SourceRemoved {
            community,
            subject,
            day,
            endpoint: "shared".into(),
            removal,
            at_ms,
        };
        // The node's order: what the conflict took, in one write, then the
        // answer taken, here at 7 (any event stands for it).
        let events = vec![
            logged(0, credited(1, 10)),
            logged(1, removed(1, Removal::Conflict, 20)),
            logged(2, credited(2, 30)),
            logged(3, credited(3, 40)),
            logged(4, removed(2, Removal::Conflict, 50)),
            logged(5, removed(3, Removal::Conflict, 50)),
            logged(6, credited(4, 50)),
            logged(7, credited(5, 51)),
        ];
        // An earlier conflict's removal (at 1) is before the answer at 45.
        let start = write_start(&events, "shared", 7, 45);
        assert_eq!(start, 4);
        let held = held_through(&events, "shared", start);
        assert_eq!(held.len(), 2, "days 2 and 3");
        assert_eq!(
            held.difference(&taken_for_conflict(&events, "shared", start))
                .count(),
            0
        );
        // Nothing for the conflict logged: read from the answer taken.
        assert_eq!(write_start(&events, "shared", 7, 60), 7);
        assert_eq!(write_start(&events, "other", 7, 0), 7);
    }
}
