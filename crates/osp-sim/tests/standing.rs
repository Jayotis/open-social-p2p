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
    // So are its two marks on what's displaced and declined, a run started
    // now being judged by them: no limit turned work away off its bound,
    // and with no drop at a bound, nothing to judge for lost credit. Each
    // table's bound is reported, and none was reached. Part 11's readings
    // are under Cost.
    let displaced = section(&report, "## Displaced and declined (part 5's two marks)");
    assert!(displaced.contains("Mark A, 0: 0, met."), "{displaced}");
    assert!(
        displaced.contains(
            "Mark B, 0 lost: 0, inconclusive: no table's bound turned work away, so there was nothing to judge."
        ),
        "{displaced}"
    );
    assert!(
        displaced.contains("- Film's author sets of one endpoint-day (bound 8): not reached."),
        "{displaced}"
    );
    assert!(
        !report.contains("## Displaced and declined (part 5's mark)"),
        "{report}"
    );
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

    // Made again by `osp-standing table`, it names the harness that made
    // it, and nothing else changes.
    let again = part1::table_again(dir.path(), None, &[], "abc1234").unwrap();
    let made = "**Made again** from the run's files by `osp-standing table`, with the harness built from abc1234. The node ran as the run's own binary ran it; the marks and tables are this harness's reading of the files the run wrote.\n\n";
    assert_eq!(again.matches(made).count(), 1, "{again}");
    assert_eq!(again.replacen(made, "", 1), report);
    // The run's own report stays as it was written: nothing is written
    // over it.
    assert_eq!(
        std::fs::read_to_string(dir.path().join("report.md")).unwrap(),
        report
    );

    // A run whose criteria are the one mark, as every run started before
    // 2026-12-21 is, keeps it, with the two read beside it for information.
    let path = dir.path().join("meta.json");
    let mut meta: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(meta["displaced_marks"], "two", "a run writes its criteria");
    // And the rule its nodes credit a voucher by. One that doesn't is from
    // before that rule, and its report says so.
    let now = ["vouchers_once_valid", "records_once_valid"];
    assert!(now.iter().all(|rule| meta[*rule] == true), "{meta}");
    let before = "nodes credited a voucher when it was stored";
    assert!(!report.contains(before));
    for rule in now {
        meta[rule] = false.into();
    }
    meta["displaced_marks"] = "one".into();
    std::fs::write(&path, serde_json::to_string_pretty(&meta).unwrap()).unwrap();
    let one = part1::table(dir.path()).unwrap();
    let displaced = section(&one, "## Displaced and declined (part 5's mark)");
    assert!(displaced.contains("\nMark 0: 0, met.\n"), "{displaced}");
    assert!(
        displaced.contains("**For information: the two marks adopted on 2026-12-20, not in force for this run.**")
            && displaced.contains("mark A (a limit turns work away only at its bound) would be 0, met; mark B (no credit the rules allow is lost to a limit) 0 lost of 0 drops followed, inconclusive"),
        "{displaced}"
    );
    assert!(!one.contains("(part 5's two marks)"), "{one}");
    assert!(one.contains(before), "{one}");
}

/// The section of `report` under `heading`, to the next heading of its
/// level.
fn section<'a>(report: &'a str, heading: &str) -> &'a str {
    let s = report
        .split(heading)
        .nth(1)
        .unwrap_or_else(|| panic!("no {heading:?}:\n{report}"));
    &s[..s.find("\n## ").unwrap_or(s.len())]
}
