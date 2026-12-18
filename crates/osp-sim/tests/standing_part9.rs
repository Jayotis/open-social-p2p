//! `osp-standing`'s part 9 world, small: 3 founders in each community for 2
//! days, 2 nodes restarted each day, and a late joiner in each community on
//! day 1. Every restart is in the harness's log and leaves its node's event
//! stream complete, with a session more; the report judges "same evidence,
//! same answer" from the files and is the same made again from them. It
//! moves the test clock, so it's a test file of its own.

use osp_sim::standing::{DayLine, Happened, NodeInfo, check_stream, part1, read_lines};

/// The report's row for `case` in part 9's table.
fn row<'a>(report: &'a str, case: &str) -> &'a str {
    let start = format!("| {case} | ");
    report
        .lines()
        .find(|l| l.starts_with(&start))
        .unwrap_or_else(|| panic!("no row for {case}:\n{report}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_part_9_restarts_nodes_and_judges_the_same_answer() {
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 2,
        founders: 3,
        newcomer_days: Vec::new(),
        file_bytes: 64 * 1024,
        late_joiner_day: Some(1),
        ..part1::Settings::part9(dir.path().to_path_buf(), 502)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(
        report.starts_with("# Part 9: same evidence, same answer"),
        "{report}"
    );
    assert!(
        report.contains("8 of 8 nodes' streams are complete"),
        "{report}"
    );
    assert!(
        report.contains("**What happened:** 4 restarts of 4 planned"),
        "{report}"
    );
    for ken in ["Philosophy-Ken (day 1.", "Film-Ken (day 1."] {
        assert!(report.contains(ken), "{ken}: {report}");
    }

    // The marks two days can judge. No voucher is signed that soon, so
    // convergence has nothing to judge it on, and says so.
    let same = row(&report, "Same view (settled)");
    assert!(same.ends_with("| 0 differences | met |"), "{same}");
    assert!(!same.contains("| 0 pairs"), "{same}");
    let pending = row(&report, "Pending grants nothing");
    assert!(pending.ends_with("| 0 | met |"), "{pending}");
    let convergence = row(&report, "Convergence");
    assert!(
        convergence.ends_with("| 0 past 24 hours | inconclusive: nothing to judge it on |"),
        "{convergence}"
    );
    let late = row(&report, "A late joiner: the same three");
    assert!(late.ends_with("| met |"), "{late}");
    // Each node's first row for each of its community's 3 founding members
    // gives founding's end: the 3 founders' nodes, and Ken's.
    let stagger = row(&report, "Founding's stagger");
    assert!(stagger.ends_with("| 0 differences | met |"), "{stagger}");
    assert!(
        stagger.starts_with("| Founding's stagger | 24 first rows"),
        "{stagger}"
    );

    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    assert_eq!(nodes.len(), 8);
    let kens: Vec<&str> = nodes
        .iter()
        .filter(|n| !n.founder)
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(kens.len(), 2, "a late joiner each: {kens:?}");
    assert!(kens.iter().all(|k| k.ends_with("-Ken")), "{kens:?}");

    let harness: Vec<Happened> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    let restarted: Vec<&str> = harness
        .iter()
        .filter_map(|h| match h {
            Happened::Restarted { node, .. } => Some(node.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(restarted.len(), 4, "2 a day: {restarted:?}");
    let (mut sessions, mut noted) = (0, 0);
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
        let times = restarted.iter().filter(|r| **r == n.name).count();
        assert_eq!(
            stream.sessions,
            1 + times,
            "{}: a session for each start",
            n.name
        );
        sessions += stream.sessions;
        let days: Vec<DayLine> = read_lines(&home.join("days.jsonl")).unwrap();
        noted += days.iter().map(|d| d.restarts as usize).sum::<usize>();
    }
    assert_eq!(sessions, 8 + 4);
    assert_eq!(noted, 4, "each restart is in its node's line for the day");

    // The report is made again from the files alone.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
