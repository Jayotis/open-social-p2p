//! `osp-standing`'s part 4, small: Philosophy with 3 founding members for
//! 4 days, one node, Shared, from day 1 for Sam its owner, Kim and Jo,
//! and Kim's second endpoint, Kim-2, on day 2 alone. On day 3 the shared
//! endpoint is to answer one receiver's question about day 3 again,
//! naming another of the three.
//!
//! Kim's profile binds both nodes, so both carry her: the harness logs
//! the binding, and Kim-2 is gone as day 3 starts. Whether the shared
//! endpoint serves anyone on day 3, so that a receiver holds its
//! assignment to be asked again, depends on the run. If it does, the
//! changed answer reaches that receiver's node alone, which takes it as a
//! conflict in the round it was given: every day it held through the
//! shared endpoint goes, nothing from it is credited there after, and no
//! other node finds a conflict. If it doesn't, the report says the case
//! wasn't done. The report is the same made again from the files. It
//! moves the test clock, so it's a test file of its own.

use osp_node::community::{StandingEvent, TakenAs};
use osp_sim::standing::{Happened, NodeInfo, check_stream, part1, read_events, read_lines};

/// The report's line that starts with `start`.
fn row<'a>(report: &'a str, start: &str) -> &'a str {
    report
        .lines()
        .find(|l| l.starts_with(start))
        .unwrap_or_else(|| panic!("no line starting {start:?}:\n{report}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_part_4_changes_one_answer_for_one_receiver_and_only_it_finds_the_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 4,
        founders: 3,
        file_bytes: 64 * 1024,
        shared: Some(part1::Shared {
            node: "Shared".into(),
            day: 1,
            names: vec!["Sam".into(), "Kim".into(), "Jo".into()],
            carries: vec![vec![0, 1, 2]],
            restarts: Vec::new(),
            changes: Vec::new(),
        }),
        changed: Some(part1::Changed {
            identity: 1,
            second: (2, 2),
            day: 3,
        }),
        ..part1::Settings::part4(dir.path().to_path_buf(), 534)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(
        report.starts_with("# Part 4: a receiver catching a changed assignment"),
        "{report}"
    );
    assert!(
        report.contains("5 of 5 nodes' streams are complete"),
        "{report}"
    );

    // Kim is a key of the harness's at both nodes.
    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    let node = |name: &str| nodes.iter().position(|n| n.name == name).unwrap();
    let (shared, second) = (node("Shared"), node("Kim-2"));
    let names =
        |i: usize| -> Vec<&str> { nodes[i].household.iter().map(|h| h.name.as_str()).collect() };
    assert_eq!(names(shared), ["Sam", "Kim", "Jo"]);
    assert_eq!(names(second), ["Kim-2", "Kim"]);
    let kim = &nodes[shared].household[1].identity;
    assert_eq!(&nodes[second].household[1].identity, kim);
    assert_ne!(
        &nodes[shared].identity, kim,
        "Kim doesn't own the shared node"
    );

    let harness: Vec<Happened> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    assert!(
        harness
            .iter()
            .any(|h| matches!(h, Happened::Bound { identity, nodes, .. }
            if identity == "Kim" && nodes == &["Shared".to_string(), "Kim-2".to_string()])),
        "{harness:?}"
    );
    assert!(
        harness
            .iter()
            .any(|h| matches!(h, Happened::Left { node, .. } if node == "Kim-2")),
        "{harness:?}"
    );

    let mut events = Vec::new();
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
        let (logged, bad) = read_events(&home.join("events.jsonl")).unwrap();
        assert_eq!(bad, 0, "{}", n.name);
        events.push(logged);
    }

    let asked = harness.iter().find_map(|h| match h {
        Happened::AskedAgain { receiver, .. } => Some(receiver.clone()),
        _ => None,
    });
    let changed = harness.iter().find_map(|h| match h {
        Happened::ChangedAnswer {
            receiver,
            day,
            fixed,
            named,
            at_ms,
            round_end_ms,
            ..
        } => Some((
            receiver.clone(),
            *day,
            fixed.clone(),
            named.clone(),
            *at_ms,
            *round_end_ms,
        )),
        _ => None,
    });
    let Some((receiver, day, fixed, named, at_ms, round_end_ms)) = changed else {
        assert!(report.contains("**Not done:**"), "{report}");
        return;
    };
    assert_eq!(asked.as_deref(), Some(receiver.as_str()));
    assert_ne!(fixed, named);
    let sharing: Vec<&str> = nodes[shared]
        .household
        .iter()
        .map(|h| h.identity.as_str())
        .collect();
    assert!(sharing.contains(&fixed.as_str()) && sharing.contains(&named.as_str()));
    assert_ne!(receiver, "Shared");
    assert_ne!(receiver, "Kim-2");

    // At the receiver's node: the day's worker first, then the conflict,
    // in the round the changed answer was given. The endpoint gives it and
    // the receiver takes it each reading the clock, so not at the same
    // millisecond.
    let media = &nodes[shared].media;
    let bob = node(&receiver);
    let taken: Vec<(String, TakenAs, i64)> = events[bob]
        .iter()
        .filter_map(|l| match &l.event {
            StandingEvent::WorkerTaken {
                endpoint,
                day: d,
                worker,
                taken_as,
                at_ms,
                ..
            } if endpoint.to_string() == *media && *d == day => {
                Some((worker.to_string(), *taken_as, *at_ms))
            }
            _ => None,
        })
        .collect();
    assert!(
        taken
            .iter()
            .any(|(w, t, at)| *w == fixed && matches!(t, TakenAs::Kept { .. }) && *at < at_ms),
        "{taken:?}"
    );
    assert!(
        taken.iter().any(|(w, t, at)| *w == named
            && *t == TakenAs::Conflict
            && (at_ms..=round_end_ms).contains(at)),
        "{taken:?}"
    );
    // No other node took the changed answer, or found any conflict.
    for (i, logged) in events.iter().enumerate() {
        if i == bob {
            continue;
        }
        for l in logged {
            match &l.event {
                StandingEvent::WorkerTaken {
                    endpoint,
                    day: d,
                    worker,
                    taken_as,
                    ..
                } => {
                    assert_ne!(*taken_as, TakenAs::Conflict, "{}", nodes[i].name);
                    let the_changed_answer =
                        endpoint.to_string() == *media && *d == day && worker.to_string() == named;
                    assert!(
                        !the_changed_answer,
                        "{} took the changed answer",
                        nodes[i].name
                    );
                }
                StandingEvent::Blocked { .. } => panic!("{} blocked someone", nodes[i].name),
                _ => {}
            }
        }
    }

    // The report's marks, as the logs show them.
    assert!(row(&report, "| Found |").ends_with("| yes |"), "{report}");
    // A mark with nothing to judge is inconclusive, never met: whether
    // this small world gave Bob's node a day through the shared endpoint,
    // or any node a valid voucher, by day 3 is the run's to say.
    let earlier = row(&report, "| Earlier days |");
    assert!(earlier.contains("| 0 of "), "{report}");
    if earlier.contains("| 0 of 0 left |") {
        assert!(earlier.contains("| inconclusive: "), "{report}");
    } else {
        assert!(earlier.ends_with("| yes |"), "{report}");
    }
    let exclusion = row(&report, "| The exclusion |");
    assert!(
        exclusion.contains("| 0 inside, the block 30.0 days long; after it, the run ended first |"),
        "{report}"
    );
    let vouchers = row(&report, "| Vouchers already signed |");
    assert!(vouchers.contains("| 0 of "), "{report}");
    if vouchers.contains("| 0 of 0 verdicts ") {
        assert!(vouchers.contains("| inconclusive: "), "{report}");
    } else {
        assert!(vouchers.ends_with("| yes |"), "{report}");
    }
    assert!(
        row(&report, "| Other receivers |").contains("| 0 conflicts"),
        "{report}"
    );

    // The same report again, from the files.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
