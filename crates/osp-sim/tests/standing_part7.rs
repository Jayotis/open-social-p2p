//! `osp-standing`'s part 7, its third case, small: Philosophy with 3
//! founding members for 4 days, and one more node, Oscar, that subscribes
//! on day 1 and binds three identities to its one endpoint: Oscar its
//! owner, Oscar-2 and Oscar-3. And the world it's read beside: the same
//! Philosophy with three nodes of their own subscribing on day 1.
//!
//! Oscar's node gives each day to one of the three, a different one each
//! of days 1 to 3. Whatever a receiver credited through the endpoint is
//! that day's worker, and no receiver credited the three together more
//! days than the report says it took qualifying work on. Whether the node
//! serves anything others lack in three days depends on the run, so the
//! test doesn't ask that it did: the report says "inconclusive" where
//! nothing was taken or credited, and the test holds it to that. Four days
//! are too few for anyone to earn standing, here or beside. The report is
//! the same made again from the files. It moves the test clock, so it's a
//! test file of its own.

use std::collections::{BTreeMap, BTreeSet};

use osp_node::community::StandingEvent;
use osp_sim::standing::{Happened, NodeInfo, check_stream, part1, read_events, read_lines};

const DAY_MS: i64 = 86_400_000;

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

/// The number before `after` in the report's first line holding it.
fn number_before(report: &str, after: &str) -> usize {
    let at = report
        .find(after)
        .unwrap_or_else(|| panic!("no {after:?}:\n{report}"));
    report[..at]
        .rsplit(|c: char| !c.is_ascii_digit())
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no number before {after:?}:\n{report}"))
}

fn nodes_of(dir: &std::path::Path) -> Vec<NodeInfo> {
    serde_json::from_str(&std::fs::read_to_string(dir.join("nodes.json")).unwrap()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_part_7_binds_three_identities_to_one_endpoint_and_reads_them_beside_three_nodes() {
    // The world it's read beside, first: three nodes of their own.
    let beside = tempfile::tempdir().unwrap();
    let five = part1::Settings {
        days: 4,
        founders: 3,
        file_bytes: 64 * 1024,
        late_joiner_day: Some(1),
        late_joiners: 3,
        ..part1::Settings::part7_five(beside.path().to_path_buf(), 528)
    };
    let theirs = part1::run(&five).await.unwrap();
    assert!(
        theirs.starts_with("# Part 7: many identities, a node each"),
        "{theirs}"
    );
    assert!(
        theirs.contains("6 of 6 nodes' streams are complete"),
        "{theirs}"
    );
    let kens = ["Philosophy-Ken", "Philosophy-Ken-2", "Philosophy-Ken-3"];
    let late: Vec<String> = nodes_of(beside.path())
        .into_iter()
        .filter(|n| !n.founder)
        .map(|n| n.name)
        .collect();
    assert_eq!(late, kens);
    let listed = theirs
        .find("\n## Part 7: many identities, a node each")
        .unwrap_or_else(|| panic!("no part 7 section:\n{theirs}"));
    for ken in kens {
        let row = rows(&theirs[listed..], &format!("| {ken} |"))[0];
        assert_eq!(cells(row), [ken, "–"], "{row}");
    }
    assert!(
        theirs.contains("0 of 3 had earned standing when the run ended."),
        "{theirs}"
    );

    // Oscar's world.
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 4,
        founders: 3,
        file_bytes: 64 * 1024,
        shared: Some(part1::Shared {
            node: "Oscar".into(),
            day: 1,
            names: vec!["Oscar".into(), "Oscar-2".into(), "Oscar-3".into()],
            carries: vec![vec![0, 1, 2]],
            restarts: Vec::new(),
            changes: Vec::new(),
        }),
        ..part1::Settings::part7_oscar(dir.path().to_path_buf(), 528)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(
        report.starts_with("# Part 7: one machine, many identities"),
        "{report}"
    );
    assert!(
        report.contains("4 of 4 nodes' streams are complete"),
        "{report}"
    );
    assert!(
        report.contains("It doesn't test a node that holds several people's keys"),
        "{report}"
    );

    // The world's own list says who is bound to the node: its owner first.
    let nodes = nodes_of(dir.path());
    assert_eq!(nodes.len(), 4);
    let oscar: Vec<&NodeInfo> = nodes.iter().filter(|n| !n.household.is_empty()).collect();
    assert_eq!(oscar.len(), 1, "{nodes:?}");
    let oscar = oscar[0];
    assert_eq!(oscar.name, "Oscar");
    assert_eq!(oscar.community, "Philosophy");
    let names: Vec<&str> = oscar.household.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["Oscar", "Oscar-2", "Oscar-3"]);
    assert_eq!(oscar.household[0].identity, oscar.identity);
    let name_of = |key: &str| {
        oscar
            .household
            .iter()
            .find(|h| h.identity == key)
            .map_or("someone else", |h| h.name.as_str())
    };
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
    }

    // What the harness did: Oscar's node subscribed on day 1, carrying
    // Philosophy for all three from that day.
    let harness: Vec<Happened> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    let founded = harness
        .iter()
        .find_map(|h| match h {
            Happened::Founded { at_ms, .. } => Some(*at_ms),
            _ => None,
        })
        .expect("the community was founded");
    let d0 = founded.div_euclid(DAY_MS);
    let t0 = d0 * DAY_MS;
    let carried: Vec<(&str, Vec<&str>, i64, i64)> = harness
        .iter()
        .filter_map(|h| match h {
            Happened::Carried {
                node,
                community,
                identities,
                from_day,
                at_ms,
            } => {
                assert_eq!(node, "Oscar");
                Some((
                    community.as_str(),
                    identities.iter().map(String::as_str).collect(),
                    from_day - d0,
                    (at_ms - t0).div_euclid(DAY_MS),
                ))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        carried,
        [("Philosophy", vec!["Oscar", "Oscar-2", "Oscar-3"], 1, 1)]
    );

    // The day's workers the node had fixed, read at each day's end for
    // that day and the two after: every reading of a day is the same, and
    // days 1 to 3 go to each of the three in turn, none having standing.
    let mut fixed: BTreeMap<i64, BTreeSet<&str>> = BTreeMap::new();
    for h in &harness {
        if let Happened::DayWorker {
            node, day, worker, ..
        } = h
        {
            assert_eq!(node, "Oscar");
            fixed.entry(day - d0).or_default().insert(name_of(worker));
        }
    }
    let worker = |day: i64| {
        let read = fixed
            .get(&day)
            .unwrap_or_else(|| panic!("day {day} was never read: {fixed:?}"));
        assert_eq!(read.len(), 1, "day {day}: {read:?}");
        *read.iter().next().unwrap()
    };
    let turns: Vec<&str> = (1..=3).map(worker).collect();
    assert_eq!(turns.iter().collect::<BTreeSet<_>>().len(), 3, "{turns:?}");
    assert!(turns.iter().all(|w| names.contains(w)), "{turns:?}");

    // What receivers credited through Oscar's endpoint, from their own
    // logs: always the day's worker, so one identity an endpoint-day.
    let mut credited: BTreeSet<(usize, &str, i64)> = BTreeSet::new();
    for (r, n) in nodes.iter().enumerate().filter(|(_, n)| n.name != "Oscar") {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let (events, bad) = read_events(&home.join("events.jsonl")).unwrap();
        assert_eq!(bad, 0, "{}", n.name);
        for l in &events {
            if let StandingEvent::Credited {
                subject,
                day,
                endpoint,
                ..
            } = &l.event
                && *endpoint == oscar.media
            {
                let subject = name_of(&subject.to_string());
                assert_eq!(
                    subject,
                    worker(day - d0),
                    "{} credited day {}",
                    n.name,
                    day - d0
                );
                credited.insert((r, subject, *day));
            }
        }
    }

    // The mark, and what it rests on: the days credited are the test's own
    // count, and never more than the days of qualifying work.
    let section = report
        .find("\n## Part 7: one machine, many identities")
        .unwrap_or_else(|| panic!("no part 7 section:\n{report}"));
    let part7 = &report[section..];
    let mark = rows(part7, "| One machine, many identities")[0];
    assert!(
        mark.ends_with("| 0 | met |")
            || (credited.is_empty()
                && mark.ends_with("| 0 | inconclusive: it applied to nothing |")),
        "{mark}; {credited:?}"
    );
    let took = number_before(part7, " days in all, a receiver's day each");
    let told = number_before(part7, " days to the 3 together.");
    assert_eq!(told, credited.len(), "{part7}");
    assert!(told <= took, "{part7}");

    // Reported: each of the three had one of days 1 to 3, the days
    // credited to each are the test's own count, and none has earned
    // standing in four days.
    for name in &names {
        let row = rows(part7, &format!("| {name} |"))[0];
        let theirs = credited.iter().filter(|(_, s, _)| s == name).count();
        assert_eq!(
            cells(row),
            [*name, "1", theirs.to_string().as_str(), "–"],
            "{row}"
        );
    }
    assert!(
        part7.contains("0 of 3 had earned standing when the run ended, on day 4."),
        "{part7}"
    );
    assert!(
        part7.contains("No run was given to read this beside"),
        "{part7}"
    );

    // Read beside the three nodes of their own: like for like, and nobody
    // there has earned standing either.
    let compared = part1::table_beside(dir.path(), Some(beside.path())).unwrap();
    assert!(
        compared.contains(
            "Beside it, 3 identities on 3 nodes of their own, each subscribed the same day: Philosophy-Ken after – days, Philosophy-Ken-2 after – days, Philosophy-Ken-3 after – days. 0 of 3 had earned standing when that run ended."
        ),
        "{compared}"
    );
    assert!(!compared.contains("isn't like for like"), "{compared}");

    // The report is made again from the files alone.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
