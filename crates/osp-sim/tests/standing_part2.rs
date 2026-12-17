//! `osp-standing`'s part 2 world, small: Philosophy and Film with 3
//! founding members each, for 4 days, and one more node, Shared, that
//! subscribes to both on day 1 for three identities: Kim its owner, Sam
//! and Jo. It carries Philosophy for Kim alone and Film for all three. Jo
//! is added to Philosophy's during day 1, which applies from day 3; the
//! node is restarted on day 2; and as day 3 starts Philosophy goes back to
//! Kim alone, which applies from day 4.
//!
//! The node fixes each day's worker ahead and keeps it: every reading the
//! harness takes of a day is the same, a restart and the changes included,
//! Film's days go to each of the three in turn, and Philosophy's day 3 goes
//! to Jo. Whatever a receiver was told or credited through the shared
//! endpoint is the worker fixed for that day. Whether its node serves
//! anything others lack in three days depends on the run, so the test
//! doesn't ask that it did: the report says "inconclusive" where nothing
//! was told, and the test holds it to that. The report is the same made
//! again from the files. It moves the test clock, so it's a test file of
//! its own.

use std::collections::{BTreeMap, BTreeSet};

use osp_node::community::StandingEvent;
use osp_sim::standing::{
    DayLine, Happened, NodeInfo, check_stream, part1, read_events, read_lines,
};

const DAY_MS: i64 = 86_400_000;

/// The report's lines that start with `start`.
fn rows<'a>(report: &'a str, start: &str) -> Vec<&'a str> {
    let found: Vec<&str> = report.lines().filter(|l| l.starts_with(start)).collect();
    assert!(!found.is_empty(), "no line starting {start:?}:\n{report}");
    found
}

/// The name of the one sharing `node` whose identity is `key`.
fn sharer<'a>(node: &'a NodeInfo, key: &str) -> &'a str {
    node.household
        .iter()
        .find(|h| h.identity == key)
        .map_or("someone else", |h| h.name.as_str())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_part_2_shares_a_node_and_fixes_each_day_for_one_of_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 4,
        loads: vec![part1::PHILOSOPHY, part1::FILM],
        founders: 3,
        file_bytes: 64 * 1024,
        shared: Some(part1::Shared {
            node: "Shared".into(),
            day: 1,
            names: vec!["Kim".into(), "Sam".into(), "Jo".into()],
            carries: vec![vec![0], vec![0, 1, 2]],
            restarts: vec![2],
            changes: vec![
                part1::Change {
                    day: 1,
                    early: false,
                    community: 0,
                    identities: vec![0, 2],
                },
                part1::Change {
                    day: 3,
                    early: true,
                    community: 0,
                    identities: vec![0],
                },
            ],
        }),
        ..part1::Settings::part2(dir.path().to_path_buf(), 522)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(report.starts_with("# Part 2: a shared node"), "{report}");
    assert!(
        report.contains("7 of 7 nodes' streams are complete"),
        "{report}"
    );
    assert!(
        report.contains("It doesn't test a node that holds several people's keys"),
        "{report}"
    );

    // The world's own list says who shares the node: its owner first.
    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("nodes.json")).unwrap())
            .unwrap();
    assert_eq!(nodes.len(), 7);
    let shared: Vec<&NodeInfo> = nodes.iter().filter(|n| !n.household.is_empty()).collect();
    assert_eq!(shared.len(), 1, "{nodes:?}");
    let shared = shared[0];
    assert_eq!(shared.name, "Shared");
    assert_eq!(shared.community, "Philosophy");
    assert!(!shared.founder);
    let names: Vec<&str> = shared.household.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["Kim", "Sam", "Jo"]);
    assert_eq!(shared.household[0].identity, shared.identity);
    assert_eq!(
        shared
            .household
            .iter()
            .map(|h| h.identity.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        3,
        "three identities"
    );
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
        // Only the shared node is restarted, once.
        assert_eq!(
            stream.sessions,
            if n.name == "Shared" { 2 } else { 1 },
            "{}",
            n.name
        );
    }

    // What the harness did, as its log has it.
    let harness: Vec<Happened> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    // Day 0 starts at a UTC midnight, and the communities are founded in
    // its first seconds, once their founding members' nodes are up.
    let founded = harness
        .iter()
        .find_map(|h| match h {
            Happened::Founded { at_ms, .. } => Some(*at_ms),
            _ => None,
        })
        .expect("a community was founded");
    let d0 = founded.div_euclid(DAY_MS);
    let t0 = d0 * DAY_MS;
    let joined: Vec<(&str, i64)> = harness
        .iter()
        .filter_map(|h| match h {
            Happened::Joined {
                node,
                community,
                at_ms,
                ..
            } if node == "Shared" => Some((community.as_str(), (at_ms - t0).div_euclid(DAY_MS))),
            _ => None,
        })
        .collect();
    assert_eq!(joined, [("Philosophy", 1), ("Film", 1)]);
    // Who it carries each community for, and the test day each setting
    // applies from: at once when it subscribes; two days on for a change
    // made during a day, tomorrow's worker being fixed; the next day for a
    // change made as a day starts.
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
                assert_eq!(node, "Shared");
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
        [
            ("Philosophy", vec!["Kim"], 1, 1),
            ("Film", vec!["Kim", "Sam", "Jo"], 1, 1),
            ("Philosophy", vec!["Kim", "Jo"], 3, 1),
            ("Philosophy", vec!["Kim"], 4, 3),
        ]
    );
    let restarted: Vec<i64> = harness
        .iter()
        .filter_map(|h| match h {
            Happened::Restarted { node, at_ms, .. } => {
                assert_eq!(node, "Shared");
                Some((at_ms - t0).div_euclid(DAY_MS))
            }
            _ => None,
        })
        .collect();
    assert_eq!(restarted, [2]);

    // The day's workers the node had fixed, as the harness read them at
    // each day's end, for that day and the two after: every reading of a
    // day is the same, across the restart and both changes.
    let mut fixed: BTreeMap<(&str, i64), BTreeSet<&str>> = BTreeMap::new();
    let mut readings = 0;
    for h in &harness {
        if let Happened::DayWorker {
            node,
            community,
            day,
            worker,
            ..
        } = h
        {
            assert_eq!(node, "Shared");
            readings += 1;
            fixed
                .entry((community.as_str(), day - d0))
                .or_default()
                .insert(sharer(shared, worker));
        }
    }
    // Days 1 to 3 end with it subscribed, 3 days read at each, in 2
    // communities.
    assert_eq!(readings, 18, "{harness:?}");
    let worker = |community: &str, day: i64| {
        let read = fixed
            .get(&(community, day))
            .unwrap_or_else(|| panic!("{community}'s day {day} was never read: {fixed:?}"));
        assert_eq!(read.len(), 1, "{community}, day {day}: {read:?}");
        *read.iter().next().unwrap()
    };
    // Philosophy is Kim's alone, until Jo is carried too from day 3: Jo
    // has had no day and Kim two, so the day is Jo's. From day 4 it's
    // Kim's alone again.
    assert_eq!(
        (1..=5).map(|d| worker("Philosophy", d)).collect::<Vec<_>>(),
        ["Kim", "Kim", "Jo", "Kim", "Kim"]
    );
    // Film's go to each of the three in turn: none has standing, so the
    // one with fewest days lately.
    let film: Vec<&str> = (1..=5).map(|d| worker("Film", d)).collect();
    assert_eq!(
        film[..3].iter().collect::<BTreeSet<_>>().len(),
        3,
        "{film:?}"
    );
    assert!(film.iter().all(|w| names.contains(w)), "{film:?}");

    // What receivers were told and credited through the shared endpoint,
    // from their own logs: always the worker fixed for that day.
    let community_of: BTreeMap<String, &str> = harness
        .iter()
        .filter_map(|h| match h {
            Happened::Founded { community, id, .. } => Some((id.clone(), community.as_str())),
            _ => None,
        })
        .collect();
    let (mut told, mut credited) = (0, 0);
    let mut subjects: BTreeSet<&str> = BTreeSet::new();
    for n in nodes.iter().filter(|n| n.name != "Shared") {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let (events, bad) = read_events(&home.join("events.jsonl")).unwrap();
        assert_eq!(bad, 0, "{}", n.name);
        for l in &events {
            match &l.event {
                StandingEvent::WorkerTaken {
                    community,
                    endpoint,
                    day,
                    worker: named,
                    ..
                } if endpoint.to_string() == shared.media => {
                    told += 1;
                    let c = community_of[&community.to_string()];
                    assert_eq!(
                        sharer(shared, &named.to_string()),
                        worker(c, day - d0),
                        "{} was told of {c}'s day {}",
                        n.name,
                        day - d0
                    );
                }
                // An answer that didn't come is the network's; one that
                // came and was refused would be the shared node's.
                StandingEvent::WorkerFailed {
                    endpoint,
                    why,
                    refused: true,
                    ..
                } if endpoint.to_string() == shared.media => {
                    panic!("{} refused the shared endpoint's answer: {why}", n.name);
                }
                StandingEvent::Credited {
                    community,
                    subject,
                    day,
                    endpoint,
                    ..
                } if *endpoint == shared.media => {
                    credited += 1;
                    let c = community_of[&community.to_string()];
                    let subject = sharer(shared, &subject.to_string());
                    assert_eq!(
                        subject,
                        worker(c, day - d0),
                        "{} credited {c}'s day {}",
                        n.name,
                        day - d0
                    );
                    subjects.insert(subject);
                }
                _ => {}
            }
        }
    }
    // No day is credited through an endpoint without its answer taken.
    assert!(
        credited == 0 || told > 0,
        "{credited} credited, {told} told"
    );

    // The marks. Nothing is missed; a mark with nothing to judge says so
    // and isn't called met.
    let judged = |applied: bool| {
        if applied {
            "| 0 | met |"
        } else {
            "| 0 | inconclusive: it applied to nothing |"
        }
    };
    let from = report
        .find("\n## Part 2: a shared node")
        .unwrap_or_else(|| panic!("no part 2 section:\n{report}"));
    let to = report[from..]
        .find("**The sections from here on are part 1's")
        .map_or(report.len(), |i| from + i);
    let part2 = &report[from..to];
    assert!(!part2.contains("**missed**"), "{part2}");
    let one = rows(&report, "| One identity an endpoint-day")[0];
    assert!(one.ends_with("| 0 | met |"), "{one}");
    let same = rows(&report, "| The same answer everywhere")[0];
    assert!(same.ends_with(judged(told > 0)), "{same}; {told} told");
    let ahead = rows(&report, "| Fixed in advance");
    assert_eq!(ahead.len(), 3, "{ahead:?}");
    assert!(ahead[0].ends_with("| 0 | met |"), "{}", ahead[0]);
    assert!(
        ahead[1].ends_with("| 0 | met |")
            || ahead[1].ends_with("| 0 | inconclusive: it applied to nothing |"),
        "{}",
        ahead[1]
    );
    assert!(ahead[2].ends_with("| 0 | met |"), "{}", ahead[2]);
    // Four days are too few for anyone to earn standing: not judged.
    let earns = rows(&report, "| Each earns standing")[0];
    assert!(
        earns.ends_with("| 0 of 0 | inconclusive: it applied to nobody |"),
        "{earns}"
    );
    assert!(
        report.contains("Not judged, the run being too short: Kim in Philosophy; Kim in Film; Sam in Film; Jo in Film."),
        "{report}"
    );
    // What the marks rest on is said, with the shared endpoint's part:
    // how many of those sharing it a day was credited to.
    assert!(
        report.contains(&format!(
            " of them the shared endpoint's, to {} of those sharing it; ",
            subjects.len()
        )),
        "{subjects:?}\n{report}"
    );
    // The plan as carried out, and who needed each day most.
    assert!(
        report
            .contains("When it subscribed it carried: Philosophy for Kim; Film for Kim, Sam, Jo."),
        "{report}"
    );
    assert!(
        report.contains("- Changed on day 1: Philosophy for Kim, Jo, from day 3 on")
            && report.contains("- Changed on day 3: Philosophy for Kim, from day 4 on")
            && report.contains("- Restarted on: day 2."),
        "{report}"
    );
    assert!(
        report.contains("**Philosophy**") && report.contains("**Film**"),
        "{report}"
    );
    assert_eq!(
        report
            .matches("given to someone other than the one who needed it most: 0.")
            .count(),
        2,
        "{report}"
    );

    // The shared node's own rows for those sharing it, in each community
    // it carries, are in its days' lines from the day it subscribed.
    let days: Vec<DayLine> =
        read_lines(&dir.path().join("nodes").join("shared").join("days.jsonl")).unwrap();
    assert_eq!(days.len(), 3, "days 1 to 3");
    for l in &days {
        assert_eq!(
            l.carried.keys().map(String::as_str).collect::<Vec<_>>(),
            ["Film", "Philosophy"],
            "day {}",
            l.day
        );
    }

    // The report is made again from the files alone.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
