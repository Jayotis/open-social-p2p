//! `osp-standing`'s part 7, its self-serving case, small: Philosophy with
//! 3 founding members for 5 days, and Sam, on a node of her own that
//! subscribes on day 1, posts 6 records a day, and serves her own records
//! and nothing else.
//!
//! Every record a member's node took from Sam's is hers. No node credits
//! her a day, and none turns her into a member. The report's counts are
//! the test's own, from the nodes' logs: whether members' nodes take her
//! posts from her node on 3 days in five depends on the run, so the mark
//! is held to whatever the precondition's count says. It moves the test
//! clock, so it's a test file of its own.

use std::collections::{BTreeMap, BTreeSet};

use osp_node::community::{CameAs, StandingEvent};
use osp_sim::standing::{
    Happened, NodeInfo, check_stream, is_member, part1, read_events, read_lines,
};

const DAY_MS: i64 = 86_400_000;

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
async fn a_small_self_serving_newcomer_serves_only_her_own_posts_and_earns_nothing_by_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 5,
        founders: 3,
        file_bytes: 64 * 1024,
        sam: Some(part1::SelfServing {
            day: 1,
            posts_a_day: 6,
        }),
        ..part1::Settings::part7_sam(dir.path().to_path_buf(), 534)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(report.starts_with("# Part 7: self-serving"), "{report}");
    assert!(
        report.contains("4 of 4 nodes' streams are complete"),
        "{report}"
    );

    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    let name = part1::SelfServing::name("Philosophy");
    let joined: Vec<&str> = nodes
        .iter()
        .filter(|n| !n.founder)
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(joined, [name.as_str()]);
    let sam = nodes.iter().position(|n| n.name == name).unwrap();
    let mut events = Vec::new();
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
        let (logged, bad) = read_events(&home.join("events.jsonl")).unwrap();
        assert_eq!(bad, 0, "{}", n.name);
        events.push(logged);
    }

    // What the harness did: Sam posted 6 times a day from day 1.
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
        .filter(|h| matches!(h, Happened::Posted { node, .. } if *node == name))
        .count();
    assert_eq!(posted, 6 * 4, "{harness:?}");

    // Every record a member's node took from Sam's is hers, and the days
    // each took one, lacked and checked, by day 30, for the precondition:
    // the founders' nodes are all members' here.
    let mut fetched: BTreeMap<usize, BTreeSet<i64>> = BTreeMap::new();
    for (r, log) in events.iter().enumerate() {
        if r == sam {
            continue;
        }
        for l in log {
            if let StandingEvent::Came {
                request: Some(_),
                peer,
                author,
                came_as,
                at_ms,
                ..
            } = &l.event
                && peer.to_string() == nodes[sam].media
            {
                assert_eq!(
                    author.to_string(),
                    nodes[sam].identity,
                    "{} took another's record from Sam's node: {l:?}",
                    nodes[r].name
                );
                if matches!(came_as, CameAs::Stored { .. }) && *at_ms < t0 + 30 * DAY_MS {
                    fetched
                        .entry(r)
                        .or_default()
                        .insert(osp_proto::work::day_of(*at_ms));
                }
            }
        }
    }
    let fetchers = fetched.values().filter(|days| days.len() >= 3).count();

    // No node credited her a day, or turned her into a member.
    for (n, log) in events.iter().enumerate() {
        for l in log {
            match &l.event {
                StandingEvent::Credited { subject, .. } => {
                    assert_ne!(
                        subject.to_string(),
                        nodes[sam].identity,
                        "{} credited Sam",
                        nodes[n].name
                    );
                }
                StandingEvent::StandingChanged {
                    identity, after, ..
                } => {
                    assert!(
                        *identity != nodes[sam].identity
                            || !after.as_deref().is_some_and(is_member),
                        "{} made Sam a member",
                        nodes[n].name
                    );
                }
                _ => {}
            }
        }
    }

    let section = report
        .find("\n## Part 7: self-serving")
        .unwrap_or_else(|| panic!("no part 7 section:\n{report}"));
    let part7 = &report[section..];
    assert!(
        part7.contains(&format!(
            "{name} subscribed on day 1 on a node of her own, posted 24 records"
        )),
        "{part7}"
    );
    assert_eq!(
        number_before(part7, " members' nodes took her posts from her node"),
        fetchers,
        "{part7}"
    );
    let mark = rows(part7, "| Self-serving:")[0];
    assert_eq!(
        mark,
        format!(
            "| Self-serving: {name} turned into a member by any node, to day 5 | 0 | {} |",
            if fetchers >= 2 {
                "met"
            } else {
                "inconclusive: the precondition didn't hold"
            }
        ),
        "{part7}"
    );
    assert!(
        part7.contains(
            "By the signed records she never earned standing. Nodes credited her 0 days."
        ),
        "{part7}"
    );
    assert!(part7.contains(", and 0 anyone else's."), "{part7}");

    // The report is the same made again from the files.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
