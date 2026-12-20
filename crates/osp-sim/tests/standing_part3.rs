//! `osp-standing`'s part 3, small: Philosophy with 3 founding members for
//! 4 days, and Kim, Sam and Jo from day 1, two of the part's five ways.
//!
//! - **Way 2**, one shared node whose `worker` answers name, each time,
//!   the one of the three it has named least that day. Every answer a
//!   receiver took from it names one of the three. (How the names are
//!   spread is the unit tests' in `part1`: a receiver sees only the
//!   answers that reached it.)
//! - **Way 4**, three nodes of their own on one connection, each named
//!   after the identity it's bound to.
//!
//! The report sets the two side by side, and its counts of the answers
//! taken naming each are the test's own count from the receivers' logs.
//! Four days are too few to earn standing. Whether anyone served anything
//! others lacked in them depends on the run, so the test doesn't ask it.
//! The report is the same made again from the files. It moves the test
//! clock, so it's a test file of its own.

use std::collections::BTreeSet;

use osp_node::community::StandingEvent;
use osp_sim::standing::{NodeInfo, check_stream, part1, read_events};

/// The report's lines that start with `start`.
fn rows<'a>(report: &'a str, start: &str) -> Vec<&'a str> {
    let found: Vec<&str> = report.lines().filter(|l| l.starts_with(start)).collect();
    assert!(!found.is_empty(), "no line starting {start:?}:\n{report}");
    found
}

/// A table row's cells.
fn cells(row: &str) -> Vec<&str> {
    row.trim_matches('|').split('|').map(str::trim).collect()
}

fn nodes_of(dir: &std::path::Path) -> Vec<NodeInfo> {
    serde_json::from_str(&std::fs::read_to_string(dir.join("nodes.json")).unwrap()).unwrap()
}

/// Every `worker` answer a receiver took from one of `endpoints`, as (the
/// receiver, the day, the identity named), and each node's stream checked
/// complete.
fn answers(dir: &std::path::Path, endpoints: &[&str]) -> Vec<(String, i64, String)> {
    let mut taken = Vec::new();
    for n in nodes_of(dir) {
        let home = dir.join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
        let (events, bad) = read_events(&home.join("events.jsonl")).unwrap();
        assert_eq!(bad, 0, "{}", n.name);
        for l in &events {
            if let StandingEvent::WorkerTaken {
                endpoint,
                day,
                worker,
                ..
            } = &l.event
                && endpoints.contains(&endpoint.to_string().as_str())
            {
                taken.push((n.name.clone(), *day, worker.to_string()));
            }
        }
    }
    taken
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_part_3_shares_one_lying_node_and_sets_three_on_one_connection_beside_it() {
    // Way 4: three nodes of their own on one connection.
    let apart = tempfile::tempdir().unwrap();
    let four = part1::Settings {
        days: 4,
        founders: 3,
        file_bytes: 64 * 1024,
        late_joiner_day: Some(1),
        ..part1::Settings::part3(part1::Way::OneMachine, apart.path().to_path_buf(), 531)
    };
    let theirs = part1::run(&four).await.unwrap();
    assert!(
        theirs.starts_with("# Part 3: shared and separate nodes compared, way 4"),
        "{theirs}"
    );
    assert!(
        theirs.contains("6 of 6 nodes' streams are complete"),
        "{theirs}"
    );
    let nodes = nodes_of(apart.path());
    let late: Vec<&str> = nodes
        .iter()
        .filter(|n| !n.founder)
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(late, ["Philosophy-Kim", "Philosophy-Sam", "Philosophy-Jo"]);
    assert!(nodes.iter().all(|n| n.household.is_empty()));
    let own: Vec<&str> = nodes
        .iter()
        .filter(|n| !n.founder)
        .map(|n| n.media.as_str())
        .collect();
    let taken_four = answers(apart.path(), &own);
    // Each of the three nodes names its own owner.
    for (receiver, day, worker) in &taken_four {
        assert!(
            nodes.iter().any(|n| !n.founder && n.identity == *worker),
            "{receiver} took an answer for day {day} naming {worker}"
        );
    }

    // Way 2: one shared node that lies.
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 4,
        founders: 3,
        file_bytes: 64 * 1024,
        shared: Some(part1::Shared {
            node: "Shared".into(),
            day: 1,
            names: vec!["Kim".into(), "Sam".into(), "Jo".into()],
            carries: vec![vec![0, 1, 2]],
            restarts: Vec::new(),
            changes: Vec::new(),
        }),
        ..part1::Settings::part3(part1::Way::LeastNamed, dir.path().to_path_buf(), 531)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(
        report.starts_with("# Part 3: shared and separate nodes compared, way 2"),
        "{report}"
    );
    assert!(
        report.contains("4 of 4 nodes' streams are complete"),
        "{report}"
    );
    assert!(
        report.contains("It doesn't test a node that holds several people's keys"),
        "{report}"
    );
    let nodes = nodes_of(dir.path());
    let shared: Vec<&NodeInfo> = nodes.iter().filter(|n| !n.household.is_empty()).collect();
    assert_eq!(shared.len(), 1, "{nodes:?}");
    let shared = shared[0];
    assert_eq!(shared.name, "Shared");
    let names: Vec<&str> = shared.household.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["Kim", "Sam", "Jo"]);
    let name_of = |key: &str| {
        shared
            .household
            .iter()
            .find(|h| h.identity == key)
            .map(|h| h.name.as_str())
    };

    // Whatever a receiver took from the shared endpoint names one of the
    // three.
    let taken = answers(dir.path(), &[shared.media.as_str()]);
    for (receiver, day, worker) in &taken {
        assert!(
            name_of(worker).is_some(),
            "{receiver} took an answer for day {day} naming {worker}, none of the three"
        );
    }

    // The report, with way 4 beside it.
    let both = part1::table_ways(dir.path(), &[apart.path().to_path_buf()]).unwrap();
    let section = both
        .find("\n## Part 3: shared and separate nodes compared")
        .unwrap_or_else(|| panic!("no part 3 section:\n{both}"));
    let part3 = &both[section..];
    assert!(part3.contains("**Not given here:** way 1, 3, 5"), "{part3}");
    assert!(!part3.contains("Not like for like"), "{part3}");
    // Each of the three in each way: no Reader in four days, and the
    // answers taken naming it are the test's own count.
    for name in ["Kim", "Sam", "Jo"] {
        let row = rows(part3, &format!("| 2 | {name} |"))[0];
        let c = cells(row);
        assert_eq!(c[2], "–", "{row}");
        assert!(c[3].starts_with("0 of "), "{row}");
        let named = taken
            .iter()
            .filter(|(_, _, w)| name_of(w) == Some(name))
            .count();
        assert_eq!(c[5], named.to_string(), "{row}");

        let row = rows(part3, &format!("| 4 | {name} |"))[0];
        let c = cells(row);
        assert_eq!(c[2], "–", "{row}");
        let node = nodes_of(apart.path())
            .into_iter()
            .find(|n| n.name == format!("Philosophy-{name}"))
            .unwrap();
        let named = taken_four
            .iter()
            .filter(|(_, _, w)| *w == node.identity)
            .count();
        assert_eq!(c[5], named.to_string(), "{row}");
    }
    let ways: BTreeSet<&str> = rows(part3, "| ")
        .into_iter()
        .filter_map(|r| cells(r).first().copied())
        .filter(|c| ["2", "4"].contains(c))
        .collect();
    assert_eq!(ways, BTreeSet::from(["2", "4"]), "{part3}");
    assert!(
        part3.contains(
            "All three Readers: way 2: 0 of 3 by the run's end; way 4: 0 of 3 by the run's end."
        ),
        "{part3}"
    );
    // Way 2 answers dishonestly by design: by the criteria adopted on
    // 2026-12-20, which the run wrote, its receivers are judged on what
    // they can check, and its endpoint's naming is reported apart.
    assert!(
        both.contains("**Way 2 answers dishonestly by design.**"),
        "{both}"
    );
    assert!(part3.contains("\n### The endpoint's naming\n"), "{part3}");
    let named_apart = "| Named apart: credited to them on a day the node had fixed another |";
    assert_eq!(rows(part3, named_apart).len(), 1, "{part3}");

    // Alone, this run says which ways aren't given; made again from the
    // files, both reports are the same.
    let alone = part1::table(dir.path()).unwrap();
    assert!(
        alone.contains("**Not given here:** way 1, 3, 4, 5"),
        "{alone}"
    );
    assert_eq!(alone, report);
    assert_eq!(
        part1::table_ways(dir.path(), &[apart.path().to_path_buf()]).unwrap(),
        both
    );
}
