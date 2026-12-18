//! `osp-standing`'s part 6 world, small: Film alone with 5 founding
//! members and a newcomer on day 1, for 4 days. The profiles of two
//! founding members and of the newcomer bind no media endpoint, as a host
//! circuit's endpoint is bound in none. Their nodes serve the community as
//! any node does, and no day is credited to them at any node: the days
//! their work would have made are reported as missed for an unbound
//! endpoint, no voucher is signed for them, and the newcomer never earns
//! standing. The members whose profiles do bind their endpoints are
//! credited in the same world. The report is the same made again from the
//! files, and reads a run given beside it. It moves the test clock, so it's
//! a test file of its own.

use osp_sim::standing::{DayLine, NodeInfo, check_stream, part1, read_lines};

/// The first line of the report that starts with `start`.
fn row<'a>(report: &'a str, start: &str) -> &'a str {
    report
        .lines()
        .find(|l| l.starts_with(start))
        .unwrap_or_else(|| panic!("no line starting {start:?}:\n{report}"))
}

/// A table row's cells, without the bold marks.
fn cells(row: &str) -> Vec<String> {
    row.trim_matches('|')
        .split('|')
        .map(|c| c.trim().trim_matches('*').to_string())
        .collect()
}

/// The first whole number in `text` after `after`.
fn number_after(text: &str, after: &str) -> usize {
    let rest = &text[text
        .find(after)
        .unwrap_or_else(|| panic!("no {after:?}:\n{text}"))
        + after.len()..];
    rest.chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap_or_else(|_| panic!("no number after {after:?}:\n{text}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_part_6_credits_nobody_for_work_through_an_unbound_endpoint() {
    let dir = tempfile::tempdir().unwrap();
    let unbound = ["Film-01", "Film-02", "Film-05"];
    let s = part1::Settings {
        days: 4,
        loads: vec![part1::FILM],
        founders: 5,
        newcomer_days: vec![1],
        file_bytes: 64 * 1024,
        unbound: Some(part1::Unbound {
            community: "Film".into(),
            places: vec![1, 2, 5],
        }),
        ..part1::Settings::part6(dir.path().to_path_buf(), 506)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(
        report.starts_with("# Part 6: work through an unbound endpoint"),
        "{report}"
    );
    assert!(
        report.contains("6 of 6 nodes' streams are complete"),
        "{report}"
    );
    assert!(
        report.contains(
            "In Film, the profiles of Film-01, Film-02, Film-05 bind no media endpoint, which the harness checked as each node started"
        ),
        "{report}"
    );
    assert!(
        report.contains("A real host circuit wasn't run"),
        "{report}"
    );

    // The world's own list says whose profile binds no endpoint.
    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    assert_eq!(nodes.len(), 6);
    let listed: Vec<&str> = nodes
        .iter()
        .filter(|n| n.unbound)
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(listed, unbound);
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
    }
    // The newcomer did subscribe, whoever it joined through: two days on
    // it holds the community's founding record.
    let days: Vec<DayLine> =
        read_lines(&dir.path().join("nodes").join("film-05").join("days.jsonl")).unwrap();
    let last = days.last().expect("Film-05 has its days' lines");
    assert_eq!(
        last.kinds.get("fixture_founding").map(|h| h.records),
        Some(1),
        "Film-05 holds the founding record: {:?}",
        last.kinds
    );

    // No day is credited through an endpoint no profile binds, at any node:
    // none wrongly, and none at all to the three.
    assert!(
        report.contains("Mark 0, in any part, at any node: 0, met."),
        "{report}"
    );
    assert!(
        report.contains(
            "Days credited to them at any node: 0, as it must be with no profile binding the endpoint."
        ),
        "{report}"
    );
    // Their nodes did work that would have qualified, and it's reported as
    // missed for the unbound endpoint, the same count in both sections.
    let all = cells(row(&report, "| **All** | | "));
    let number = |cell: &str| -> usize {
        cell.parse()
            .unwrap_or_else(|_| panic!("{cell:?} in {all:?}\n{report}"))
    };
    let (items, days_made, days_unbound, credited) = (
        number(&all[2]),
        number(&all[3]),
        number(&all[4]),
        number(&all[6]),
    );
    assert!(
        items > 0 && days_unbound > 0,
        "the three served work that would qualify: {all:?}\n{report}"
    );
    assert!(days_made >= days_unbound, "{all:?}");
    assert_eq!(credited, 0, "{all:?}");
    assert!(
        report.contains(&format!(
            "The {days_unbound} days missed at an endpoint the harness left unbound are part 6's"
        )),
        "{report}"
    );
    // The members whose profiles bind their endpoints are credited, in the
    // same world.
    let allowed = number_after(&report, "from natural work, of which the judge allows ");
    assert!(allowed > 0, "{report}");

    // Their standing: no voucher for any of the three. The founding
    // members are Readers on founding standing all 4 days; the newcomer
    // never is, and signs nothing.
    for name in ["Film-01", "Film-02"] {
        let r = row(&report, &format!("| {name} | unbound | "));
        assert!(
            r.contains(" | 0 | 0 | never | 4.0 of 4.0 | yes | "),
            "{r}\n{report}"
        );
    }
    let r = row(&report, "| Film-05 | unbound | ");
    assert!(
        r.starts_with("| Film-05 | unbound | no founding member | 0 | 0 | never | 0.0 of ")
            && r.ends_with(" | no | 0 |"),
        "{r}\n{report}"
    );
    assert!(
        report.contains("No run with their work served directly was given beside this one"),
        "{report}"
    );

    // The report is made again from the files alone.
    assert_eq!(part1::table(dir.path()).unwrap(), report);

    // A run beside it is read from its own files, and said to be no
    // comparison where it isn't one: here the run itself, in which the
    // three served unbound too. The same files give the same rows.
    let beside = part1::table_beside(dir.path(), Some(dir.path())).unwrap();
    assert!(
        beside.contains(
            "**It isn't a like-for-like comparison:** Film-01, Film-02, Film-05 served through an unbound endpoint there too."
        ),
        "{beside}"
    );
    for name in unbound {
        let here = row(&beside, &format!("| {name} | unbound | "));
        let there = row(&beside, &format!("| {name} | served directly | "));
        assert_eq!(there, here.replacen("unbound", "served directly", 1));
    }
}
