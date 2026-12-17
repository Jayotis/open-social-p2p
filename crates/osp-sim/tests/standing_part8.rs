//! `osp-standing`'s part 8 world, small: Philosophy alone with 6 founding
//! members for 4 days. On day 1 one node goes away for a day, and Kim, Jo
//! and Bob unsubscribe. Jo subscribes again on day 2, Kim on day 3, Bob
//! never. Founding standing lasts the whole run, so nobody's standing ends
//! but by their own withdrawal, and the two cases that need a lapse say
//! they have nothing to judge. A member who left is withdrawn from the
//! withdrawal's date wherever it's held, and one who came back is a member
//! again wherever the return is. The report is the same made again from
//! the files. It moves the test clock, so it's a test file of its own.

use osp_sim::standing::{DayLine, Happened, NodeInfo, check_stream, part1, read_lines};

/// The report's row for `case` in part 8's table.
fn row<'a>(report: &'a str, case: &str) -> &'a str {
    let start = format!("| {case} | ");
    report
        .lines()
        .find(|l| l.starts_with(&start))
        .unwrap_or_else(|| panic!("no row for {case}:\n{report}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_part_8_has_members_leave_and_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 4,
        founders: 6,
        newcomer_days: Vec::new(),
        churn: Some(part1::Churn {
            away: vec![(4, 1, 2)],
            leave: vec![(3, 1, None), (1, 1, Some(3)), (2, 1, Some(2))],
        }),
        ..part1::Settings::part8(dir.path().to_path_buf(), 504)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(
        report.starts_with("# Part 8: churn, outages and leaving"),
        "{report}"
    );
    assert!(
        report.contains("6 of 6 nodes' streams are complete"),
        "{report}"
    );

    // What the harness did, as its log has it.
    let harness: Vec<Happened> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    let count = |is: fn(&Happened) -> bool| harness.iter().filter(|h| is(h)).count();
    let not_done: Vec<&Happened> = harness
        .iter()
        .filter(|h| matches!(h, Happened::NotDone { .. }))
        .collect();
    assert!(not_done.is_empty(), "{not_done:#?}\n{report}");
    assert_eq!(count(|h| matches!(h, Happened::Away { .. })), 1);
    assert_eq!(count(|h| matches!(h, Happened::Back { .. })), 1);
    assert_eq!(count(|h| matches!(h, Happened::Left { .. })), 3);
    assert_eq!(count(|h| matches!(h, Happened::Rejoined { .. })), 2);
    assert!(
        report.contains(
            "1 of 1 planned outages began and 1 ended. 3 of 3 planned members unsubscribed, and 2 of 2 subscribed again."
        ),
        "{report}"
    );
    // All three were Readers when they left. Nobody signs a voucher in 4
    // days of founding standing, so the node that went away was no issuer.
    assert!(
        report.contains("0 of the 1 nodes that went away held a counted voucher"),
        "{report}"
    );
    assert!(
        report.contains(
            "3 of the 3 members who unsubscribed were Readers at their own node at the end of the day before."
        ),
        "{report}"
    );

    // Nothing lapses in 4 days: both cases that need a lapse say so.
    let early = row(&report, "No early ends");
    assert!(early.contains("| inconclusive: "), "{early}");
    let lapses = row(&report, "Lapses come back");
    assert!(lapses.contains("| inconclusive: "), "{lapses}");

    // Bob's withdrawal is read on days 2 and 3, Kim's on day 2; Jo's
    // return on days 2 and 3, Kim's on day 3.
    let left = row(&report, "Leavers alike everywhere");
    assert!(
        left.ends_with("| 0 not withdrawn from the withdrawal's date | met |"),
        "{left}\n{report}"
    );
    assert!(!left.contains("| 0 settled views"), "{left}");
    let back = row(&report, "Rejoiners alike everywhere");
    assert!(
        back.ends_with("| 0 still withdrawn, or a member the signed records don't give | met |"),
        "{back}\n{report}"
    );
    assert!(!back.contains("| 0 settled views"), "{back}");

    // Each withdrawal came to nodes, and the report says to how many.
    assert!(
        report.contains("### Withdrawals reach nodes (reported)"),
        "{report}"
    );
    for who in ["Philosophy-01", "Philosophy-02", "Philosophy-03"] {
        assert!(report.contains(&format!("| {who} | 1.00 | ")), "{report}");
    }

    // The day lines carry whose withdrawals and returns a node holds: at
    // the end, Alice's node holds all three withdrawals and both returns.
    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    assert_eq!(nodes.len(), 6);
    let alice = &nodes[0];
    let home = dir.path().join("nodes").join(alice.name.to_lowercase());
    let days: Vec<DayLine> = read_lines(&home.join("days.jsonl")).unwrap();
    let last = days.last().unwrap();
    let held = |kind: &str| last.links.iter().filter(|l| l.kind == kind).count();
    assert_eq!(held("membership_withdrawal"), 3, "{:?}", last.links);
    assert_eq!(held("membership_reactivation"), 2, "{:?}", last.links);
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
    }

    // The report is made again from the files alone.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
