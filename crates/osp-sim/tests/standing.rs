//! `osp-standing`'s part 1 world, small: 3 founders and a newcomer in each
//! community, for a day. Every node's event stream is complete, every node
//! has its day's line, and the founders are Readers at their own nodes on
//! their founding standing. Each day's line says what its node holds by kind,
//! and the report judges the last of part 1's marks from it. Each node logs
//! every round it ran, and part 5's mark on rounds is judged from them. It
//! moves the test clock, so it's a test file of its own.

use osp_node::community::StandingEvent;
use osp_sim::standing::{
    DayLine, Happened, NodeInfo, check_stream, is_member, part1, read_events, read_lines,
};

#[tokio::test(flavor = "multi_thread")]
async fn a_small_part_1_keeps_complete_logs() {
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 1,
        founders: 3,
        newcomer_days: vec![0],
        file_bytes: 64 * 1024,
        ..part1::Settings::new(dir.path().to_path_buf(), 501)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(
        report.contains("8 of 8 nodes' streams are complete"),
        "{report}"
    );
    // No one withdraws, nominates or sponsors in part 1, and the report
    // says so from what the nodes held; the cost section follows the marks.
    assert!(
        report.contains("Records made for standing other than vouchers (mark 0): 0, met"),
        "{report}"
    );
    assert!(
        report.contains("## Cost (parts 5 and 11, from this run's files)"),
        "{report}"
    );
    // Part 5's mark on rounds, judged here: a day of short rounds leaves
    // no community without a pull for 6 minutes.
    assert!(
        report.contains("## Rounds not held up (part 5's mark)")
            && report.contains("**Judged here,**")
            && report.contains("Mark 0: 0 missed turns, met."),
        "{report}"
    );
    // So is its mark on what's displaced and declined, and part 11's
    // readings are under Cost.
    let displaced = report
        .split("## Displaced and declined (part 5's mark)")
        .nth(1)
        .expect("the section on what's displaced and declined");
    let displaced = &displaced[..displaced.find("\n## ").unwrap_or(displaced.len())];
    assert!(displaced.contains("Mark 0: 0, met."), "{displaced}");
    assert!(
        report.contains("### The work table, the vouchers kept for others, and the database")
            && report.contains("### Database time noting and settling work (part 5)"),
        "{report}"
    );

    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    assert_eq!(nodes.len(), 8);
    assert_eq!(
        nodes.iter().filter(|n| !n.founder).count(),
        2,
        "a newcomer each"
    );
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
        assert_eq!(stream.sessions, 1, "{}", n.name);
        // A round logged for each the harness ran: a founder's node every
        // round of the day, a newcomer's from when it joined.
        let (events, _) = read_events(&home.join("events.jsonl")).unwrap();
        let rounds = events
            .iter()
            .filter(|l| matches!(l.event, StandingEvent::Round { .. }))
            .count();
        if n.founder {
            assert_eq!(rounds, 480, "{}", n.name);
        } else {
            assert!((1..=480).contains(&rounds), "{}: {rounds}", n.name);
        }
        let days: Vec<DayLine> = read_lines(&home.join("days.jsonl")).unwrap();
        assert_eq!(days.len(), 1, "{}", n.name);
        // What it keeps beside its records (part 11): nothing is 60 days
        // old, and its database holds the vouchers' tables.
        let kept = days[0].kept.expect("the harness read its tables");
        assert_eq!(kept.basis_only.records, 0, "{}", n.name);
        assert!(
            0 < kept.voucher_db_bytes && kept.voucher_db_bytes < kept.db_bytes,
            "{}: {kept:?}",
            n.name
        );
        assert!(kept.work.subjects <= kept.work.rows, "{}: {kept:?}", n.name);
        // Part 5's database time: every node that ran rounds settled work,
        // asking for its waiting work each round.
        let time = days[0].work_db.expect("the harness took its database time");
        assert!(
            days[0].rounds == 0 || time.settling.calls > 0,
            "{}: {time:?}",
            n.name
        );
        let held: usize = days[0].kinds.values().map(|h| h.records).sum();
        assert!(
            held >= days[0].scope_records,
            "{}: the day's line counts every live record by kind: {:?}",
            n.name,
            days[0].kinds
        );
        if n.founder {
            assert_eq!(
                days[0].kinds.get("fixture_founding").map(|h| h.records),
                Some(1),
                "{} holds its community's founding record: {:?}",
                n.name,
                days[0].kinds
            );
            let own = days[0].standing.get(&n.identity);
            assert!(
                own.is_some_and(|r| is_member(r)),
                "{} is a Reader at its own node: {own:?}",
                n.name
            );
        }
    }
    let harness: Vec<Happened> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    let posted = harness
        .iter()
        .filter(|h| matches!(h, Happened::Posted { .. }))
        .count();
    let files = harness
        .iter()
        .filter(|h| matches!(h, Happened::Posted { file: Some(_), .. }))
        .count();
    let not: Vec<&Happened> = harness
        .iter()
        .filter(|h| matches!(h, Happened::NotPosted { .. }))
        .collect();
    assert!(
        posted >= 12,
        "most of the day's 14 posts: {posted}; {not:?}"
    );
    assert!(files >= 4, "most of Film's 6 files: {files}");
    // The report is made again from the files alone.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
