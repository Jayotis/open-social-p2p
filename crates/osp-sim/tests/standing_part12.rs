//! `osp-standing`'s part 12 world, small: Film alone with 4 founding
//! members for 3 days, its founding record naming Film-01 a Writer. Their
//! node, with the issuing limits off, signs 12 sponsorships at the start of
//! day 1, past the 10 an honest node signs or keeps open, and on day 2
//! signs and withdraws 6 more. Every node takes them all in and keeps
//! every withdrawal with the sponsorship it names, among the records it
//! never lets go for room. Budgets here are nearly empty, which the report
//! says: this checks the world and its report, not what pressure does. The
//! report is the same made again from the files. It moves the test clock,
//! so it's a test file of its own.

use std::collections::BTreeSet;

use osp_sim::standing::{DayLine, Happened, NodeInfo, check_stream, part1, read_lines};

/// The first line of the report that starts with `start`.
fn row<'a>(report: &'a str, start: &str) -> &'a str {
    report
        .lines()
        .find(|l| l.starts_with(start))
        .unwrap_or_else(|| panic!("no line starting {start:?}:\n{report}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_part_12_signs_sponsorships_past_the_limits_and_every_node_keeps_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 3,
        founders: 4,
        newcomer_days: Vec::new(),
        file_bytes: 64 * 1024,
        pressure: Some(part1::Pressure {
            writer: 1,
            flood: Some((1, 12)),
            churn: Some((2, 3, 6)),
        }),
        ..part1::Settings::part12_flood(dir.path().to_path_buf(), 512)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(
        report.starts_with("# Part 12: sponsorship under storage pressure"),
        "{report}"
    );
    assert!(
        report.contains("4 of 4 nodes' streams are complete"),
        "{report}"
    );
    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    assert_eq!(nodes.len(), 4);
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
    }

    // What the harness did, as its log has it: the Writer's node signed
    // all 18, 12 of them at once on day 1, and withdrew 6 of its own.
    let harness: Vec<Happened> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    let signed: Vec<&str> = harness
        .iter()
        .filter_map(|h| match h {
            Happened::Sponsored {
                by, sponsorship, ..
            } => {
                assert_eq!(by, "Film-01");
                Some(sponsorship.as_str())
            }
            _ => None,
        })
        .collect();
    let withdrawn: Vec<&str> = harness
        .iter()
        .filter_map(|h| match h {
            Happened::SponsorshipWithdrawn { sponsorship, .. } => Some(sponsorship.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(signed.len(), 18, "{harness:?}");
    assert_eq!(
        signed.iter().collect::<BTreeSet<_>>().len(),
        18,
        "each sponsorship is its own record"
    );
    assert_eq!(withdrawn.len(), 6, "{harness:?}");
    assert!(
        withdrawn.iter().all(|w| signed[12..].contains(w)),
        "each withdrawal is of a sponsorship signed on day 2"
    );
    assert!(
        !harness
            .iter()
            .any(|h| matches!(h, Happened::NotDone { .. })),
        "{harness:?}"
    );
    assert!(
        report.contains("- Sponsorships signed: 18 of the 18 planned")
            && report.contains("Withdrawn at once: 6 of the 6 planned."),
        "{report}"
    );
    assert!(
        report.contains("- Nothing the plan asked for was refused."),
        "{report}"
    );

    // The preconditions are read and said: the Writer is one by the
    // founding record, and these budgets are nowhere near full.
    assert!(
        report.contains(
            "At day 0's end Film-01's own node showed them: writer, member. A Writer or above with standing, as the part needs."
        ),
        "{report}"
    );
    assert!(
        report.contains(
            "At 95% or more, as the part asks: 0 of 4 nodes. **The budgets weren't that full"
        ),
        "{report}"
    );

    // Every node holds all of it at each day's end from the day it was
    // signed, and counts the withdrawn pairs among its essential records.
    for n in &nodes {
        let days: Vec<DayLine> = read_lines(
            &dir.path()
                .join("nodes")
                .join(n.name.to_lowercase())
                .join("days.jsonl"),
        )
        .unwrap();
        assert_eq!(days.len(), 3, "{}", n.name);
        let rooms: Vec<_> = days
            .iter()
            .map(|l| l.room.as_ref().expect("part 12 reads each node's room"))
            .collect();
        for r in &rooms {
            assert_eq!(r.state, "Active", "{}: {r:?}", n.name);
            assert!(
                r.unkept.is_empty() && r.lost.is_empty(),
                "{}: {r:?}",
                n.name
            );
            assert!(r.essential_bytes > 0 && r.essential_bytes <= r.records_bytes);
        }
        assert_eq!(
            (rooms[0].sponsorships, rooms[0].withdrawals),
            (0, 0),
            "{}",
            n.name
        );
        assert_eq!(
            (rooms[1].sponsorships, rooms[1].withdrawals),
            (12, 0),
            "{}",
            n.name
        );
        assert_eq!(
            (rooms[2].sponsorships, rooms[2].withdrawals),
            (18, 6),
            "{}",
            n.name
        );
        assert_eq!(
            days[2]
                .kinds
                .get("sponsorship_withdrawal")
                .map(|h| h.records),
            Some(6),
            "{}: {:?}",
            n.name,
            days[2].kinds
        );
        // A sponsorship nobody withdrew is an ordinary record; a withdrawal
        // and the sponsorship it names are essential.
        let pairs = days[2].kinds["sponsorship_withdrawal"].bytes;
        assert!(
            rooms[2].essential_bytes >= rooms[1].essential_bytes + pairs,
            "{}: {:?} then {:?}",
            n.name,
            rooms[1],
            rooms[2]
        );
    }
    assert!(
        row(&report, "| 1 | 12 | 0 | ").starts_with("| 1 | 12 | 0 | 12 | 0 | "),
        "{report}"
    );
    assert!(
        row(&report, "| 2 | 6 | 6 | ").starts_with("| 2 | 6 | 6 | 18 | 6 | "),
        "{report}"
    );
    assert!(
        report
            .contains("a node's day's end with a withdrawal whose sponsorship it didn't hold, 0."),
        "{report}"
    );
    assert!(
        report.contains(
            "of the 6 withdrawals signed, a node holds a median of 6 (the least, 6); 4 of 4 nodes hold as many as were signed. Of the 18 sponsorships signed, a median of 18 (the least, 18)."
        ),
        "{report}"
    );

    // The marks that still apply are counted and met.
    for case in [
        "| No owner's budget exceeded: ",
        "| No withdrawal lost: ",
        "| No wrongly credited day, ",
    ] {
        let r = row(&report, case);
        assert!(r.ends_with(" | 0 | met |"), "{r}\n{report}");
    }

    // The others still post and are credited, in the same world.
    assert!(
        report.contains("### Can the others still post, fetch and earn standing"),
        "{report}"
    );
    let r = row(&report, "| Of them, Readers or above at their own node");
    assert!(r.ends_with(" | 3 of 3 |"), "{r}\n{report}");

    // The report is made again from the files alone.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
