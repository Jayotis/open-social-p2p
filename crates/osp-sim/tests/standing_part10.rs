//! `osp-standing`'s part 10 world, small: Philosophy alone with 6 founding
//! members for 4 days. On day 1 Alice's node offers Writer to Kim and Jo,
//! who accept, and two members nominate a third. On day 2 Kim's node goes
//! away and Jo unsubscribes; on day 3 Kim's node is back and Jo subscribes
//! again, a day after her withdrawal as a return needs. Founding standing
//! lasts the whole run, so Kim never lapses and that mark says it
//! has nothing to judge; Jo comes back a Reader and not a Writer; the
//! member nominated is never a Writer. The report is the same made again
//! from the files. It moves the test clock, so it's a test file of its
//! own.

use osp_sim::standing::{DayLine, Happened, NodeInfo, check_stream, part1, read_lines};

/// The report's row for `case` in part 10's table.
fn row<'a>(report: &'a str, case: &str) -> &'a str {
    let start = format!("| {case} | ");
    report
        .lines()
        .find(|l| l.starts_with(&start))
        .unwrap_or_else(|| panic!("no row for {case}:\n{report}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_part_10_makes_writers_and_judges_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 4,
        founders: 6,
        newcomer_days: Vec::new(),
        writers: Some(part1::Writers {
            day: 1,
            recognized: 2,
            nominated: 1,
            nominators: 2,
            away: (2, 3),
            leave: (2, 3),
        }),
        ..part1::Settings::part10(dir.path().to_path_buf(), 503)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(report.starts_with("# Part 10: Writers"), "{report}");
    assert!(
        report.contains("6 of 6 nodes' streams are complete"),
        "{report}"
    );

    // What the harness did, as its log has it.
    let harness: Vec<Happened> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    let count = |is: fn(&Happened) -> bool| harness.iter().filter(|h| is(h)).count();
    // Everything planned was done. One thing may be late, and is logged
    // with its reason: Alice's node acts as a member only once it has read
    // a peer's membership list, and it knows no peer until a subscriber
    // introduces itself, which one does after her node has served it a
    // checked record: her first post, or the founding record checked again
    // a day on. So if she posts nothing on day 0, the offers wait a few
    // minutes into day 1.
    let not_done: Vec<&Happened> = harness
        .iter()
        .filter(|h| matches!(h, Happened::NotDone { what, .. } if what != "offer Writer yet to"))
        .collect();
    assert!(not_done.is_empty(), "{not_done:#?}\n{report}");
    assert_eq!(count(|h| matches!(h, Happened::Recognized { .. })), 2);
    assert_eq!(count(|h| matches!(h, Happened::Accepted { .. })), 2);
    assert_eq!(count(|h| matches!(h, Happened::Nominated { .. })), 2);
    assert_eq!(count(|h| matches!(h, Happened::Away { .. })), 1);
    assert_eq!(count(|h| matches!(h, Happened::Back { .. })), 1);
    assert_eq!(count(|h| matches!(h, Happened::Left { .. })), 1);
    assert_eq!(count(|h| matches!(h, Happened::Rejoined { .. })), 1);
    // The founding record is the harness's, naming Alice the founder.
    assert!(
        harness
            .iter()
            .any(|h| matches!(h, Happened::Founded { by, .. } if by == "the harness")),
        "{:?}",
        harness.first()
    );
    // Both offers within day 1's first hour, and both accepted.
    assert!(
        report.contains("Writer offered to 2 of 2 planned, the last 0."),
        "{report}"
    );
    assert!(
        report.contains(" hours into day 1, and accepted by 2, the last "),
        "{report}"
    );
    assert!(
        report.contains("2 nominations signed of 2 planned, for 1 members."),
        "{report}"
    );
    assert!(
        report.contains(
            "Kim's node was away from day 2 to day 3. Jo unsubscribed on day 2 and subscribed again on day 3."
        ),
        "{report}"
    );
    assert!(
        report.contains("Kim is Philosophy-01, Jo is Philosophy-02."),
        "{report}"
    );

    // Before anyone went, both were Writers wherever a view was settled.
    assert!(
        report
            .contains("At day 1's end, Kim is a Writer at 6 of 6 settled nodes and Jo at 6 of 6."),
        "{report}"
    );

    // Four days are inside founding standing: Kim can't lapse, and the
    // mark says so. Jo is back a Reader, no Writer; nominations made none.
    let back = row(&report, "Lapse and return");
    assert!(
        back.ends_with(
            "| inconclusive: Kim's standing hadn't lapsed at every settled node by day 2's end |"
        ),
        "{back}"
    );
    let ended = row(&report, "Withdrawal ends it");
    assert!(ended.ends_with("| 0 a Writer | met |"), "{ended}");
    assert!(!ended.contains("| 0 settled views"), "{ended}");
    let nominated = row(&report, "Nominations grant nothing");
    assert!(nominated.ends_with("| 0 a Writer | met |"), "{nominated}");
    assert!(
        nominated.contains("of the 1 members nominated"),
        "{nominated}"
    );

    // One community, six nodes, each stream whole.
    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    assert_eq!(nodes.len(), 6);
    assert!(nodes.iter().all(|n| n.community == "Philosophy"));
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
    }

    // Alice is the founder by the founding record, at her own node, and a
    // Writer's own node says so of its owner.
    let last = |n: &NodeInfo| -> DayLine {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let days: Vec<DayLine> = read_lines(&home.join("days.jsonl")).unwrap();
        days.into_iter().last().unwrap()
    };
    let alice = &nodes[0];
    assert_eq!(alice.name, "Philosophy-Alice");
    let row = &last(alice).standing[&alice.identity];
    assert!(row.starts_with("founder member "), "{row}");
    let kim = &nodes[1];
    assert_eq!(kim.name, "Philosophy-01");
    let row = &last(kim).standing[&kim.identity];
    assert!(row.starts_with("writer member "), "{row}");

    // The report is made again from the files alone.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
