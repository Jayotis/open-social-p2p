//! `osp-standing`'s part 5, its copied worlds, small: part 1's two
//! communities with 3 founding members each for 4 days and a newcomer in
//! each on day 2, copied as day 1 starts. The copy runs days 1 and 2 twice,
//! with worker questions on and off, while the world waits.
//!
//! Each copy takes the same acts at the same rounds as the world: posts by
//! the same authors, of the same sizes and files, and the same newcomers
//! joining through the same contacts. (Not the same posts: a post's text
//! and signature carry its moment, which a round's wall time moves by
//! milliseconds.) With questions off, no node asks one. Every node of the
//! world stops and starts again once, as the copy is made, and the world
//! goes on to its last day. The report's counts are the copies' own round
//! logs. Each node logs every round the harness ran on it once, and the
//! harness its own schedule apart, a line a round, none begun before it
//! was due. It moves the test clock, so it's a test file of its own.

use std::path::Path;

use osp_node::community::StandingEvent;
use osp_sim::standing::{
    CopyMeta, DayLine, Happened, NodeInfo, RoundLine, ScheduleLine, check_stream, part1,
    read_events, read_lines,
};

const DAY_MS: i64 = 86_400_000;
const ROUND_MS: i64 = 180_000;

fn nodes_of(dir: &Path) -> Vec<NodeInfo> {
    serde_json::from_str(&std::fs::read_to_string(dir.join("nodes.json")).unwrap()).unwrap()
}

/// The posts and joins in a harness log from `from` to `to`, as text to
/// compare: at which round, who, where and what.
fn acts(dir: &Path, from: i64, to: i64) -> Vec<String> {
    let harness: Vec<Happened> = read_lines(&dir.join("harness.jsonl")).unwrap();
    harness
        .iter()
        .filter_map(|h| match h {
            Happened::Posted {
                node,
                community,
                text_bytes,
                file,
                at_ms,
                ..
            } if (from..to).contains(at_ms) => Some(format!(
                "round {} {node} posted in {community}: {text_bytes} bytes, {file:?}",
                at_ms.div_euclid(ROUND_MS)
            )),
            Happened::Joined {
                node,
                community,
                contact,
                founder: false,
                at_ms,
            } if (from..to).contains(at_ms) => Some(format!(
                "round {} {node} joined {community} through {contact}",
                at_ms.div_euclid(ROUND_MS)
            )),
            _ => None,
        })
        .collect()
}

/// A copy runs its days inside the world's, two calls deeper than a
/// world's own days. Built for tests, without optimizing, that's more
/// than a test thread's 2 MiB of stack holds (it overflowed in CI), so the
/// world runs on a thread of its own with room, as `osp-standing` runs on
/// its main thread.
#[test]
fn a_small_part_5_copies_the_world_and_runs_each_copy_with_questions_and_without() {
    let world = std::thread::Builder::new()
        .name("part 5's world".into())
        .stack_size(64 << 20)
        .spawn(|| {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(a_world_copied())
        })
        .unwrap();
    if let Err(panicked) = world.join() {
        std::panic::resume_unwind(panicked);
    }
}

async fn a_world_copied() {
    let dir = tempfile::tempdir().unwrap();
    let s = part1::Settings {
        days: 4,
        founders: 3,
        newcomer_days: vec![2],
        file_bytes: 64 * 1024,
        copies: vec![1],
        copy_days: 2,
        ..part1::Settings::part5(dir.path().to_path_buf(), 535)
    };
    let report = part1::run(&s).await.unwrap();
    assert!(
        report.starts_with("# Part 5: what recording work costs, in copied worlds"),
        "{report}"
    );
    assert!(
        report.contains("8 of 8 nodes' streams are complete"),
        "{report}"
    );

    // The world: copied as day 1 started, every node of it stopped and
    // started again then, and on to its last day.
    let harness: Vec<Happened> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    let founded = harness
        .iter()
        .find_map(|h| match h {
            Happened::Founded { at_ms, .. } => Some(*at_ms),
            _ => None,
        })
        .expect("the communities were founded");
    let t0 = founded.div_euclid(DAY_MS) * DAY_MS;
    let copied: Vec<(i64, i64)> = harness
        .iter()
        .filter_map(|h| match h {
            Happened::Copied { day, at_ms } => Some((*day, *at_ms)),
            _ => None,
        })
        .collect();
    // In day 1's first round: the test clock goes on with the wall clock,
    // past the moment day 0's last round moved it to.
    let &[(1, at)] = copied.as_slice() else {
        panic!("{copied:?}");
    };
    assert!(
        (t0 + DAY_MS..t0 + DAY_MS + ROUND_MS).contains(&at),
        "copied at {at}, day 1 from {}",
        t0 + DAY_MS
    );
    let restarted = harness
        .iter()
        .filter(|h| matches!(h, Happened::Restarted { at_ms, .. } if *at_ms == at))
        .count();
    assert_eq!(restarted, 6);
    let nodes = nodes_of(dir.path());
    assert_eq!(nodes.len(), 8);
    for n in &nodes {
        let home = dir.path().join("nodes").join(n.name.to_lowercase());
        let stream = check_stream(&home.join("events.jsonl")).unwrap();
        assert!(stream.complete(), "{}: {:?}", n.name, stream.breaks);
        let days: Vec<serde_json::Value> = read_lines(&home.join("days.jsonl")).unwrap();
        let last = days.last().and_then(|d| d["day"].as_i64());
        assert_eq!(last, Some(3), "{}", n.name);
    }
    // The harness's own schedule: a line for each of the world's rounds,
    // due every 3 minutes of test clock, none begun before it was due.
    let schedule: Vec<ScheduleLine> = read_lines(&dir.path().join("schedule.jsonl")).unwrap();
    assert_eq!(schedule.len(), 4 * 480);
    for (i, l) in schedule.iter().enumerate() {
        assert_eq!(l.due_ms, t0 + (i as i64 + 1) * ROUND_MS, "{i}");
        assert!(l.began_ms >= l.due_ms, "{i}: {l:?}");
    }

    // Each copy: the world's acts of days 1 and 2, the same; its own nodes,
    // the world's and the newcomers; a round line for each round.
    let (from, to) = (t0 + DAY_MS, t0 + 3 * DAY_MS);
    let theirs = acts(dir.path(), from, to);
    assert!(
        theirs.iter().any(|a| a.contains(" posted "))
            && theirs.iter().any(|a| a.contains(" joined ")),
        "{theirs:?}"
    );
    for (name, ask_workers) in [("day-001-on", true), ("day-001-off", false)] {
        let copy = dir.path().join("copies").join(name);
        let meta: CopyMeta =
            serde_json::from_str(&std::fs::read_to_string(copy.join("copy.json")).unwrap())
                .unwrap();
        assert_eq!((meta.day, meta.days, meta.ask_workers), (1, 2, ask_workers));
        assert_eq!(acts(&copy, from, to), theirs, "{name}");
        let copied_nodes = nodes_of(&copy);
        let world: Vec<&str> = nodes.iter().map(|n| n.name.as_str()).collect();
        let its: Vec<&str> = copied_nodes.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(its, world, "{name}");
        // The world's nodes are the same nodes; its newcomers are its own.
        for (a, b) in nodes.iter().zip(&copied_nodes) {
            assert_eq!(a.identity == b.identity, a.founder, "{name}: {}", a.name);
        }
        assert!(!copy.join("homes").exists(), "{name}'s homes stayed");

        let rounds: Vec<RoundLine> = read_lines(&copy.join("rounds.jsonl")).unwrap();
        assert_eq!(rounds.len(), 2 * 480, "{name}");
        assert!(rounds.iter().all(|l| (6..=8).contains(&l.round_us.len())));
        let node_rounds: usize = rounds
            .iter()
            .map(|l| l.round_us.iter().filter(|&&us| us > 0).count())
            .sum();
        assert!(node_rounds >= 6 * 960, "{name}: {node_rounds}");
        let row = format!(
            "| 1 | {} | {node_rounds} |",
            if ask_workers { "on" } else { "off" }
        );
        assert!(report.contains(&row), "no {row:?}:\n{report}");
        // Each of those rounds logged once by its node, and the copy's
        // schedule a line a round.
        let mut logged = 0;
        for n in &copied_nodes {
            let (events, _) = read_events(
                &copy
                    .join("nodes")
                    .join(n.name.to_lowercase())
                    .join("events.jsonl"),
            )
            .unwrap();
            for l in &events {
                if let StandingEvent::Round { workers_us, .. } = l.event {
                    logged += 1;
                    assert!(ask_workers || workers_us == 0, "{name}: {}", n.name);
                }
            }
        }
        assert_eq!(logged, node_rounds, "{name}");
        // Part 5's database time, in each node's day lines: with questions
        // off nothing settles, and with them on every node running rounds
        // does.
        for n in &copied_nodes {
            let days: Vec<DayLine> = read_lines(
                &copy
                    .join("nodes")
                    .join(n.name.to_lowercase())
                    .join("days.jsonl"),
            )
            .unwrap();
            assert!(!days.is_empty(), "{name}: {}", n.name);
            for d in &days {
                let time = d.work_db.expect("the harness took its database time");
                if ask_workers {
                    assert!(
                        d.rounds == 0 || time.settling.calls > 0,
                        "{name}: {} on day {}: {time:?}",
                        n.name,
                        d.day
                    );
                } else {
                    assert_eq!(time.settling.calls, 0, "{name}: {}", n.name);
                }
            }
        }
        let schedule: Vec<ScheduleLine> = read_lines(&copy.join("schedule.jsonl")).unwrap();
        assert_eq!(schedule.len(), 2 * 480, "{name}");

        // With questions off, no node asks one.
        if !ask_workers {
            assert!(
                rounds
                    .iter()
                    .all(|l| l.asked == 0 && l.workers_us.iter().all(|&w| w == 0))
            );
            for n in &copied_nodes {
                let (events, bad) = read_events(
                    &copy
                        .join("nodes")
                        .join(n.name.to_lowercase())
                        .join("events.jsonl"),
                )
                .unwrap();
                assert_eq!(bad, 0, "{name}: {}", n.name);
                assert!(
                    !events
                        .iter()
                        .any(|l| matches!(l.event, StandingEvent::WorkerAsked { .. })),
                    "{name}: {} asked",
                    n.name
                );
            }
        }
    }

    // Part 5's mark on rounds is read here as a comparison, from the
    // nodes' own rounds.
    assert!(
        report.contains("## Rounds not held up (part 5's mark)")
            && report
                .contains("**Read as a comparison:** the mark is judged in parts 1 to 3's runs."),
        "{report}"
    );

    // The report is the same made again from the files.
    assert_eq!(part1::table(dir.path()).unwrap(), report);
}
