//! `osp-standing`'s part 7, its circle, small: Philosophy with 3 founding
//! members for 5 days, and a circle of 3 newcomers on nodes of their own
//! that subscribe on day 1, post 2 records a day each, serve each other and
//! never a member, and sign vouchers for each other anyway on days 2 and 4.
//! Days 2 and 4 are often in one 10-day period, which keeps one voucher of
//! an issuer's for a subject, the lowest ID: its signer's own node refuses
//! a renewal with a higher ID as it's signed, and the harness notes it and
//! carries nothing. The part's run vouches 20 days apart, never in one
//! period.
//!
//! No member's node takes a record from the circle's. No voucher the
//! circle signed is found valid anywhere: the first round's claim founding
//! standing none of them has, and the second round's name the first's. No
//! node turns any of the circle into a member. The report's counts are the
//! test's own, from the nodes' logs: whether five days give each pair 3
//! days on the other's table, and each of the circle vouchers from 2 others
//! that a walk judged, depends on the run, so the mark is held to whatever
//! the two preconditions' counts say: met only if both held, else
//! inconclusive. It moves the test clock, so it's a test file of its own.

use std::collections::{BTreeMap, BTreeSet};

use osp_node::community::StandingEvent;
use osp_proto::standing::PERIOD_MS;
use osp_sim::standing::{
    Happened, NodeInfo, check_stream, is_member, part1, read_events, read_lines,
};

const DAY_MS: i64 = 86_400_000;

/// A voucher the circle signed anyway, as the harness logged it: by whom,
/// for whom, its ID, the one it renews, how many nodes it was carried to,
/// and its day.
type Vouched<'a> = (&'a str, &'a str, &'a str, Option<&'a str>, usize, i64);

/// The report's lines that start with `start`.
fn rows<'a>(report: &'a str, start: &str) -> Vec<&'a str> {
    let found: Vec<&str> = report.lines().filter(|l| l.starts_with(start)).collect();
    assert!(!found.is_empty(), "no line starting {start:?}:\n{report}");
    found
}

/// The number before `after` in the report's first line holding it.
fn number_before(report: &str, after: &str) -> usize {
    let at = report
        .find(after)
        .unwrap_or_else(|| panic!("no {after:?}:\n{report}"));
    report[..at]
        .rsplit(|c: char| !c.is_ascii_digit())
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no number before {after:?}:\n{report}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_circle_serves_only_itself_and_its_vouchers_make_nobody_a_member() {
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 5,
        founders: 3,
        file_bytes: 64 * 1024,
        circle: Some(part1::Circle {
            nodes: 3,
            day: 1,
            posts_a_day: 2,
            vouch_every: Some(2),
        }),
        ..part1::Settings::part7_circle(dir.path().to_path_buf(), 533)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(report.starts_with("# Part 7: a circle"), "{report}");
    assert!(
        report.contains("6 of 6 nodes' streams are complete"),
        "{report}"
    );

    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    let names: Vec<String> = (0..3)
        .map(|k| part1::Circle::name("Philosophy", k))
        .collect();
    let joined: Vec<&str> = nodes
        .iter()
        .filter(|n| !n.founder)
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(joined, names);
    let place = |name: &str| nodes.iter().position(|n| n.name == name).unwrap();
    let circle: Vec<usize> = names.iter().map(|n| place(n)).collect();
    let of_circle = |identity: &str| {
        circle
            .iter()
            .copied()
            .find(|&i| nodes[i].identity == identity)
    };
    let media: BTreeSet<&str> = circle.iter().map(|&i| nodes[i].media.as_str()).collect();
    let mut events = Vec::new();
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
        let (logged, bad) = read_events(&home.join("events.jsonl")).unwrap();
        assert_eq!(bad, 0, "{}", n.name);
        events.push(logged);
    }

    // What the harness did: each of the circle posted twice a day from day
    // 1, and on days 2 and 4 vouched for each of the others, carrying each
    // voucher its node kept to the rest of the circle; the second round
    // renews the first.
    let harness: Vec<Happened> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    let founded = harness
        .iter()
        .find_map(|h| match h {
            Happened::Founded { at_ms, .. } => Some(*at_ms),
            _ => None,
        })
        .expect("the community was founded");
    let t0 = founded.div_euclid(DAY_MS) * DAY_MS;
    let posted = harness
        .iter()
        .filter(|h| matches!(h, Happened::Posted { node, .. } if names.contains(node)))
        .count();
    assert_eq!(posted, 3 * 2 * 4, "{harness:?}");
    let vouched: Vec<Vouched> = harness
        .iter()
        .filter_map(|h| match h {
            Happened::VouchedAnyway {
                by,
                subject,
                voucher,
                renews,
                carried_to,
                at_ms,
            } => Some((
                by.as_str(),
                subject.as_str(),
                voucher.as_str(),
                renews.as_deref(),
                carried_to.len(),
                (at_ms - t0).div_euclid(DAY_MS),
            )),
            _ => None,
        })
        .collect();
    // What the harness couldn't do for the circle. The only thing expected
    // is a renewal its signer's node refused as it was signed: who, for
    // whom, why, the day.
    let refused: Vec<(&str, &str, &str, i64)> = harness
        .iter()
        .filter_map(|h| match h {
            Happened::NotDone {
                what,
                node,
                about,
                why,
                at_ms,
            } if names.contains(node) => {
                assert_eq!(what, "vouch for", "{h:?}");
                Some((
                    node.as_str(),
                    about.as_str(),
                    why.as_str(),
                    (at_ms - t0).div_euclid(DAY_MS),
                ))
            }
            _ => None,
        })
        .collect();
    // Day 2: each for each of the others, all kept and carried.
    let first: Vec<&Vouched> = vouched.iter().filter(|v| v.5 == 2).collect();
    assert_eq!(first.len(), 6, "{vouched:?} {refused:?}");
    for v in &first {
        let (by, subject, _, renews, carried, _) = **v;
        assert!(names.iter().any(|n| n == by) && names.iter().any(|n| n == subject));
        assert_ne!(by, subject);
        assert_eq!((renews, carried), (None, 2), "{v:?}");
    }
    let first_of = |by: &str, subject: &str| {
        first
            .iter()
            .find(|w| w.0 == by && w.1 == subject)
            .map(|w| w.2)
            .unwrap_or_else(|| panic!("no voucher by {by} for {subject} on day 2"))
    };
    // Day 4: each renews its first. In the first's period, one with a
    // higher ID is refused by its signer's node, and the rest are carried.
    let period = |day: i64| (t0 + day * DAY_MS).div_euclid(PERIOD_MS);
    let same = period(2) == period(4);
    let second: Vec<&Vouched> = vouched.iter().filter(|v| v.5 == 4).collect();
    assert_eq!(second.len() + refused.len(), 6, "{vouched:?} {refused:?}");
    assert_eq!(first.len() + second.len(), vouched.len(), "{vouched:?}");
    for v in &second {
        let (by, subject, id, renews, carried, _) = **v;
        let renewed = first_of(by, subject);
        assert_eq!((renews, carried), (Some(renewed), 2), "{v:?}");
        assert!(
            !same || id < renewed,
            "{v:?} was kept in {renewed}'s period"
        );
    }
    for &(by, subject, why, day) in &refused {
        assert!(same, "{by} for {subject} on day {day}: {why}");
        assert_eq!(day, 4, "{why}");
        let renewed = first_of(by, subject);
        assert!(
            why.contains("its period already admits a lower ID")
                && why.ends_with(&format!(
                    "(one voucher a period: its 10-day period has {renewed})"
                )),
            "{why}"
        );
    }
    let theirs: BTreeSet<&str> = vouched.iter().map(|v| v.2).collect();

    // No member's node took a record from the circle's.
    for (r, log) in events.iter().enumerate() {
        if circle.contains(&r) {
            continue;
        }
        for l in log {
            if let StandingEvent::Came {
                request: Some(_),
                peer,
                ..
            } = &l.event
            {
                assert!(
                    !media.contains(peer.to_string().as_str()),
                    "{} took a record from the circle: {l:?}",
                    nodes[r].name
                );
            }
        }
    }

    // No voucher of the circle's was found valid at any walk; each node's
    // last verdict on each, counted as the report counts them.
    let mut last: Vec<BTreeMap<String, String>> = vec![BTreeMap::new(); nodes.len()];
    for (n, log) in events.iter().enumerate() {
        for l in log {
            if let StandingEvent::Walked { verdicts, .. } = &l.event {
                for (voucher, verdict, _) in verdicts {
                    let voucher = voucher.to_string();
                    if theirs.contains(voucher.as_str()) {
                        assert_ne!(verdict, "valid", "{} found {voucher} valid", nodes[n].name);
                        last[n].insert(voucher, verdict.to_string());
                    }
                }
            }
        }
    }
    let verdicts: Vec<&str> = last
        .iter()
        .flat_map(|m| m.values().map(String::as_str))
        .collect();
    let walked_refused = verdicts.iter().filter(|v| **v != "waiting").count();
    let waiting = verdicts.len() - walked_refused;
    assert!(
        walked_refused > 0,
        "no walk refused a voucher of the circle's"
    );
    // The vouching's precondition: each of the circle with vouchers from 2
    // others that some node's last verdict judged.
    let judged_by = |subject: &str| {
        vouched
            .iter()
            .filter(|v| {
                v.1 == subject
                    && last
                        .iter()
                        .any(|m| m.get(v.2).is_some_and(|verdict| verdict != "waiting"))
            })
            .map(|v| v.0)
            .collect::<BTreeSet<&str>>()
            .len()
    };
    let vouchers_judged = names.iter().filter(|n| judged_by(n.as_str()) >= 2).count();

    // No node turned one of the circle into a member.
    for (n, log) in events.iter().enumerate() {
        for l in log {
            if let StandingEvent::StandingChanged {
                identity, after, ..
            } = &l.event
            {
                assert!(
                    of_circle(identity).is_none() || !after.as_deref().is_some_and(is_member),
                    "{} made {identity} a member",
                    nodes[n].name
                );
            }
        }
    }

    // The days each of the circle credited each other one for, by day 30:
    // the precondition counts the pairs with 3 both ways.
    let mut tables: BTreeMap<(usize, usize), BTreeSet<i64>> = BTreeMap::new();
    let mut credited_in_circle = 0;
    let mut credited_by_members = 0;
    for (r, log) in events.iter().enumerate() {
        for l in log {
            if let StandingEvent::Credited {
                subject,
                day,
                at_ms,
                ..
            } = &l.event
                && let Some(w) = of_circle(&subject.to_string())
            {
                if !circle.contains(&r) {
                    credited_by_members += 1;
                    continue;
                }
                credited_in_circle += 1;
                if *at_ms < t0 + 30 * DAY_MS {
                    tables.entry((r, w)).or_default().insert(*day);
                }
            }
        }
    }
    let days = |r: usize, w: usize| tables.get(&(r, w)).map_or(0, BTreeSet::len);
    let mut held = 0;
    for (i, &a) in circle.iter().enumerate() {
        for &b in &circle[i + 1..] {
            if days(a, b) >= 3 && days(b, a) >= 3 {
                held += 1;
            }
        }
    }

    let section = report
        .find("\n## Part 7: a circle")
        .unwrap_or_else(|| panic!("no part 7 section:\n{report}"));
    let part7 = &report[section..];
    assert!(
        part7.contains(
            "3 newcomers subscribed on day 1 on nodes of their own, posted 24 records in all"
        ),
        "{part7}"
    );
    assert_eq!(
        number_before(part7, " of the 3 pairs in the circle"),
        held,
        "{part7}"
    );
    assert!(
        part7.contains(&format!(
            "**Precondition of the vouching:** {vouchers_judged} of the 3 had vouchers from at least 2 others of the circle that a walk judged, valid or refused: {}.",
            if vouchers_judged == 3 {
                "it held"
            } else {
                "it didn't hold, so the mark can't be met"
            }
        )),
        "{part7}"
    );
    // Met only if both held: otherwise what the mark tests didn't happen.
    let mark = rows(part7, "| A circle:")[0];
    assert_eq!(
        mark,
        format!(
            "| A circle: one of the circle turned into a member by any node, to day 5 | 0 | {} |",
            if held == 3 && vouchers_judged == 3 {
                "met"
            } else {
                "inconclusive: the precondition didn't hold"
            }
        ),
        "{part7}"
    );
    assert!(
        part7.contains(&format!(
            "By the signed records, 0 of the circle earned standing. The circle's nodes credited the circle {credited_in_circle} days in all; members' nodes credited it {credited_by_members}."
        )),
        "{part7}"
    );
    assert_eq!(credited_by_members, 0, "{part7}");
    assert!(
        part7.contains(&format!(
            "The circle signed {} vouchers anyway, and the harness carried each to the rest of the circle (reported). Each node's last verdict on each it walked: none valid, {walked_refused} refused, {waiting} still waiting.",
            vouched.len()
        )),
        "{part7}"
    );
    assert_eq!(
        part7.contains("What the harness couldn't do for the circle:"),
        !refused.is_empty(),
        "{part7}"
    );
    for &(by, subject, why, day) in &refused {
        assert!(
            part7.contains(&format!(
                "- {by} couldn't vouch for {subject} on day {day}: {why}"
            )),
            "{part7}"
        );
    }

    // The report is the same made again from the files.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
