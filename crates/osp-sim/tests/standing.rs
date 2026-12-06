//! `osp-standing`'s part 1 world, small: 3 founders and a newcomer in each
//! community, for a day. Every node's event stream is complete, every node
//! has its day's line, and the founders are Readers at their own nodes on
//! their founding standing. It moves the test clock, so it's a test file of
//! its own.

use osp_sim::standing::{DayLine, Happened, NodeInfo, check_stream, is_member, part1, read_lines};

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
        let days: Vec<DayLine> = read_lines(&home.join("days.jsonl")).unwrap();
        assert_eq!(days.len(), 1, "{}", n.name);
        if n.founder {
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
