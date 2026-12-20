//! `osp-standing`'s part 3, way 6, small: Philosophy with 3 founding
//! members for 4 days, and Kim, Sam and Jo on one shared node from day 1,
//! whose `worker` answers the harness tells which node is asking. A
//! newcomer joins on day 2 through the shared node, and so takes the
//! records before it from there: in a world this small, every post
//! reaches the others from its author first, and nothing else would be
//! sure to need the shared node (it asked nothing in CI without it).
//!
//! The endpoint finds the asking node of every question. Each node gets
//! one identity from it all day, whichever of its keys asks, so no
//! receiver takes an answer as a conflict. Each node starts at its own
//! place among the three, in turn, and keeps it until its owner would
//! vouch: three days of work, which the run's days 1 to 3 don't pass. So
//! every answer a node takes names the one at its own place. The report
//! sets way 6 apart, labelled as a hypothetical, and its counts of the
//! answers taken naming each are the test's own. Four days are too few to
//! earn standing. The report is the same made again from the files. It
//! moves the test clock, so it's a test file of its own.

use std::collections::{BTreeMap, BTreeSet};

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

#[tokio::test(flavor = "multi_thread")]
async fn a_small_way_6_tells_each_asking_node_one_identity_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 4,
        founders: 3,
        file_bytes: 64 * 1024,
        newcomer_days: vec![2],
        through_shared: true,
        shared: Some(part1::Shared {
            node: "Shared".into(),
            day: 1,
            names: vec!["Kim".into(), "Sam".into(), "Jo".into()],
            carries: vec![vec![0, 1, 2]],
            restarts: Vec::new(),
            changes: Vec::new(),
        }),
        ..part1::Settings::part3(part1::Way::Oracle, dir.path().to_path_buf(), 536)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(
        report.starts_with("# Part 3: shared and separate nodes compared, way 6"),
        "{report}"
    );
    assert!(
        report.contains("5 of 5 nodes' streams are complete"),
        "{report}"
    );

    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    let shared: Vec<&NodeInfo> = nodes.iter().filter(|n| !n.household.is_empty()).collect();
    assert_eq!(shared.len(), 1, "{nodes:?}");
    let shared = shared[0];
    let names: Vec<&str> = shared.household.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["Kim", "Sam", "Jo"]);

    // Every question asked of the shared endpoint, and every answer taken
    // from it: by the node's place among the world's, the day, the
    // identity named.
    let mut asked = 0;
    let mut taken: Vec<(usize, i64, String)> = Vec::new();
    for (r, n) in nodes.iter().enumerate() {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
        let (events, bad) = read_events(&home.join("events.jsonl")).unwrap();
        assert_eq!(bad, 0, "{}", n.name);
        for l in &events {
            match &l.event {
                StandingEvent::WorkerAsked { endpoint, .. }
                    if endpoint.to_string() == shared.media =>
                {
                    asked += 1;
                }
                StandingEvent::WorkerTaken {
                    endpoint,
                    day,
                    worker,
                    ..
                } if endpoint.to_string() == shared.media => {
                    taken.push((r, *day, worker.to_string()));
                }
                _ => {}
            }
        }
    }

    // The endpoint found the asking node of every question that reached it.
    let meta: part1::Meta =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("meta.json")).unwrap())
            .unwrap();
    let placed = meta.oracle.expect("way 6 counts what it placed");
    assert_eq!(placed.unplaced, 0, "{placed:?}");
    assert!(
        placed.placed > 0 && placed.placed <= asked,
        "{placed:?} of {asked} asked"
    );

    // One identity a node a day, and each node the one at its own place.
    assert!(!taken.is_empty(), "no receiver took an answer from it");
    let mut by_day: BTreeMap<(usize, i64), BTreeSet<&str>> = BTreeMap::new();
    for (r, day, worker) in &taken {
        by_day.entry((*r, *day)).or_default().insert(worker);
        let own = &shared.household[r % 3];
        assert_eq!(
            *worker, own.identity,
            "{} took {worker} for day {day}, not {}",
            nodes[*r].name, own.name
        );
    }
    assert!(by_day.values().all(|w| w.len() == 1), "{by_day:?}");

    // The report: way 6 apart, labelled, and none of the other five here.
    let section = report
        .find("\n## Part 3: shared and separate nodes compared")
        .unwrap_or_else(|| panic!("no part 3 section:\n{report}"));
    let part3 = &report[section..];
    assert!(
        part3.contains("**Not given here:** way 1, 2, 3, 4, 5"),
        "{part3}"
    );
    assert!(!part3.contains("\n### Each of the three"), "{part3}");
    assert!(
        part3.contains("### Way 6, oracle-assisted: a hypothetical\n"),
        "{part3}"
    );
    assert!(
        part3.contains(
            "**Reported apart, as an oracle-assisted hypothetical: not an attack achievable on the real network, and not an established upper bound.**"
        ),
        "{part3}"
    );
    assert!(
        part3.contains(&format!(
            "It found the asking node of all {} questions it was asked.",
            placed.placed
        )),
        "{part3}"
    );
    for (place, name) in names.iter().enumerate() {
        let row = rows(part3, &format!("| 6 | {name} |"))[0];
        let c = cells(row);
        assert_eq!(c[2], "–", "{row}");
        let named = taken
            .iter()
            .filter(|(_, _, w)| *w == shared.household[place].identity)
            .count();
        assert_eq!(c[5], named.to_string(), "{row}");
    }
    // No receiver took an answer of its as a conflict, or blocked it.
    let row = rows(part3, "| 6 | ")
        .into_iter()
        .find(|r| cells(r).len() == 7 && cells(r)[1].parse::<usize>().is_ok())
        .unwrap_or_else(|| panic!("no row of way 6's in its table of each way:\n{part3}"));
    let c = cells(row);
    assert_eq!((c[1], c[2], c[3]), ("0", "0", "0"), "{row}");

    // Way 6 answers dishonestly by design: by the criteria adopted on
    // 2026-12-20, which the run wrote, its receivers are judged on what
    // they can check, and its endpoint's naming is reported apart, under
    // the hypothetical's heading.
    assert!(
        report.contains("**Way 6 answers dishonestly by design.**"),
        "{report}"
    );
    assert!(part3.contains("\n#### The endpoint's naming\n"), "{part3}");

    // Made again from the files, the report is the same.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
