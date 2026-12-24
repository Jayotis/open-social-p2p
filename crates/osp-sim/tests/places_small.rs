//! The comparison of ADR 0047's amendment of 2026-12-21, small, to try its
//! harness: part 8's world as is with 12 subscribers for 2 days, 1 of them
//! late, 2 on lines of their own and 2 writing a note, run as variant A and
//! as variant D.
//!
//! It checks that each run set both switches at every node as its variant
//! has them and recorded them, with the numbers the nodes ran with; that
//! the additions are the same nodes in both; that every note was published
//! and followed to every node; that every list was written at each day's
//! end and can be read back; that stage 5.6's judge read every node's log
//! and found no credited day the rules don't allow, a note's author's
//! among them; and that the figures and the report are made from the files
//! alone. It judges nothing about the rules: what the variants do is for
//! the measured runs to show. It moves the test clock, so it's a test file
//! of its own.

use std::{path::Path, time::Duration};

use osp_sim::hosting::{
    fails, growth,
    places::{self, Credits, DayLists, Figures, NoteKind, Plan, Variant},
};
use osp_sim::standing::read_lines;

const SUBSCRIBERS: usize = 12;
const DAYS: i64 = 2;

fn plan(variant: Variant) -> Plan {
    Plan {
        late: 1,
        late_day: 0,
        listed_after_h: 20,
        slow: 2,
        // The network's speeds and delays pass in real time: on the
        // comparison's lines, 5 Mbit/s and 150 ms, this world takes 2
        // minutes a test hour. Faster here, where no figure is read.
        slow_mbps: 50,
        slow_delay_ms: 2,
        notes_each: 1,
        note_after_h: 6,
        notes_hour: 30,
        ..Plan::approved(variant)
    }
}

async fn run(dir: &Path, variant: Variant) -> (growth::Saved, String) {
    let dir = dir.join(variant.to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let s = growth::Settings {
        dir: dir.clone(),
        seed: 733,
        subscribers: SUBSCRIBERS,
        days: DAYS,
        trial_hours: None,
        wait: Duration::from_secs_f64(places::WAIT_SECS),
        decision_record: true,
        perf_hours: Vec::new(),
        clock_start: osp_proto::parse_rfc3339_ms(places::CLOCK_START),
        join_days: fails::JOIN_DAYS,
        opens: true,
        fails: Some(fails::Case::AsIs),
        founders: None,
        trace: false,
        waits: growth::Waits::default(),
        media: growth::Media::default(),
        founding_members: 1,
        places: Some(plan(variant)),
    };
    let report = growth::run(&s).await.unwrap();
    let saved =
        serde_json::from_str(&std::fs::read_to_string(dir.join("saved.json")).unwrap()).unwrap();
    (saved, report)
}

/// Two JSON values the same, a number to the last digits a float keeps
/// when it's written and read again.
fn same(a: &serde_json::Value, b: &serde_json::Value, at: &str) {
    use serde_json::Value::*;
    match (a, b) {
        (Number(x), Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            assert!(
                (x - y).abs() <= 1e-9 * x.abs().max(1.0),
                "{at}: {x} and {y}"
            );
        }
        (Array(x), Array(y)) => {
            assert_eq!(x.len(), y.len(), "{at}");
            x.iter().zip(y).for_each(|(x, y)| same(x, y, at));
        }
        (Object(x), Object(y)) => {
            assert_eq!(x.len(), y.len(), "{at}");
            for (k, v) in x {
                same(v, y.get(k).unwrap_or_else(|| panic!("{at}: no {k}")), k);
            }
        }
        _ => assert_eq!(a, b, "{at}"),
    }
}

fn check(dir: &Path, variant: Variant, saved: &growth::Saved, report: &str) -> Figures {
    let dir = dir.join(variant.to_string());
    let seen = saved.places.as_ref().expect("the comparison's record");

    // The settings, as set and as every node told them.
    assert_eq!(seen.plan, plan(variant));
    assert_eq!(seen.numbers.kept_places, variant.kept_places());
    assert_eq!(seen.numbers.reintroduce, variant.reintroduce());
    assert_eq!(seen.nodes_telling, SUBSCRIBERS + 1, "{variant}");
    assert!(seen.nodes_telling_otherwise.is_empty(), "{seen:?}");
    assert_eq!(saved.wait_ms, 3_000);
    assert_eq!(
        (seen.numbers.list_places, seen.numbers.kept_places_most),
        (64, 48)
    );
    let said = format!(
        "**Variant {}**, {}: kept places **{}**, introducing again **{}**, as 13 node(s)",
        variant.to_string().to_uppercase(),
        variant.what(),
        if variant.kept_places() { "on" } else { "off" },
        if variant.reintroduce() { "on" } else { "off" },
    );
    assert!(report.contains(&said), "{said}\n{report}");
    assert!(report.contains("and none told otherwise"), "{report}");

    // The additions: 1 late, 2 slow and no author among them, 2 notes.
    let roles = &seen.roles;
    assert_eq!(roles.late, [12]);
    assert_eq!((roles.slow.len(), roles.note_day0.len()), (2, 1));
    assert!(
        roles
            .slow
            .iter()
            .chain(&roles.note_day0)
            .all(|n| (6..=11).contains(n))
    );
    assert!(seen.notes_missed.is_empty(), "{:?}", seen.notes_missed);
    let notes: Vec<_> = seen.posts.iter().filter(|p| p.note.is_some()).collect();
    assert_eq!(notes.len(), 2);
    for note in &notes {
        let by_late = roles.late.contains(&note.author);
        assert_eq!(note.note == Some(NoteKind::Late), by_late);
        assert!(by_late || roles.note_day0.contains(&note.author));
        // Its author's node has it from the start; in a world this small
        // every other node comes to hold it.
        assert_eq!(note.held_min[note.author], Some(0));
        let lacking: Vec<usize> = (0..=SUBSCRIBERS)
            .filter(|&n| note.held_min[n].is_none())
            .collect();
        assert!(
            lacking.is_empty(),
            "{} lacks {}'s note",
            lacking[0],
            note.author
        );
    }
    // The files are followed too: every one posted has its record's line.
    assert_eq!(
        seen.posts.iter().filter(|p| p.file.is_some()).count(),
        saved.files.len()
    );
    // Each late joiner's lists were counted 20 hours after it joined.
    assert_eq!(seen.late_named.len(), 1, "{:?}", seen.late_named);

    // The lists, a line a day, every node of the day in each.
    let lists: Vec<DayLists> = read_lines(&dir.join("lists.jsonl")).unwrap();
    assert_eq!(lists.len(), DAYS as usize);
    for day in &lists {
        assert_eq!(day.nodes.len(), SUBSCRIBERS + 1, "day {}", day.day);
        assert!(day.nodes.iter().skip(1).any(|n| !n.peers.is_empty()));
    }
    assert_eq!(seen.served_by_place.len(), DAYS as usize);
    let served: u64 = seen.served_by_place.iter().flatten().sum();
    assert!(served > 0, "no file was served");

    // The judge of crediting read every node's log to its end.
    let credits: Credits =
        serde_json::from_str(&std::fs::read_to_string(dir.join("credits.json")).unwrap()).unwrap();
    assert!(
        credits.events > 0 && credits.events_unread == 0,
        "{credits:?}"
    );
    assert_eq!(credits.wrong_days, 0, "{credits:#?}");
    assert!(credits.allowed_days > 0, "{credits:#?}");
    assert_eq!(credits.disagreements, 0, "{credits:#?}");
    assert!(seen.events_bytes > 0 && seen.lists_bytes > 0);

    // The figures, from the files alone, the same as the run wrote.
    let figures = places::figures(&dir).unwrap();
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("figures.json")).unwrap()).unwrap();
    same(
        &serde_json::to_value(&figures).unwrap(),
        &written,
        "figures",
    );
    assert_eq!(figures.variant, Some(variant));
    assert_eq!(figures.late_included.map(|o| o.of), Some(1));
    assert_eq!(
        figures
            .heard
            .map(|h| (h.all.of, h.late.of, h.day0.of, h.missed)),
        Some((2, 1, 1, 0))
    );
    assert_eq!(figures.few_posts.map(|o| o.of), Some(SUBSCRIBERS));
    assert!(figures.no_usable.is_some());
    assert_eq!(figures.slow.map(|s| s.nodes), Some(2));
    assert_eq!(figures.signs.is_some(), variant.reintroduce());
    assert!(figures.credits.is_some());
    figures
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_comparison_sets_and_records_each_variants_settings() {
    let dir = tempfile::tempdir().unwrap();
    let (a_saved, a_report) = run(dir.path(), Variant::A).await;
    let a = check(dir.path(), Variant::A, &a_saved, &a_report);
    let (d_saved, d_report) = run(dir.path(), Variant::D).await;
    let d = check(dir.path(), Variant::D, &d_saved, &d_report);

    // The same world but for the switches.
    let (x, y) = (
        a_saved.places.as_ref().unwrap(),
        d_saved.places.as_ref().unwrap(),
    );
    assert_eq!(x.roles, y.roles);
    // The test clock runs while the first nodes start, so two runs' hour
    // 0 are moments apart; everything after is set from it.
    assert!((a_saved.hour0_ms - d_saved.hour0_ms).abs() < 60_000);
    let joined = |s: &growth::Saved| -> Vec<(usize, i64, usize)> {
        s.newcomers
            .iter()
            .map(|(n, c)| (*n, c.joined_hour, c.contact))
            .collect()
    };
    assert_eq!(joined(&a_saved), joined(&d_saved));

    // With the switches off, nothing of either part happened at any node.
    assert_eq!(
        (a.kept_changes, a.leads_held_rounds, a.overlooked_told),
        (0, 0, 0)
    );
    println!(
        "D: kept {} leads held {} overlooked told {}; slow found A {:?} D {:?}",
        d.kept_changes,
        d.leads_held_rounds,
        d.overlooked_told,
        a.slow.map(|s| s.found_slow),
        d.slow.map(|s| s.found_slow),
    );

    // The report of the two, from their files: both runs' settings, D
    // judged against A, and nothing chosen while B and C aren't run.
    let report = places::compare(dir.path()).unwrap();
    assert!(report.contains("## Variant D, both"), "{report}");
    assert!(!report.contains("isn't A's"), "{report}");
    assert!(report.contains("**Variant A**, today's rules: kept places **off**"));
    assert!(report.contains("**Variant D**, both: kept places **on**"));
    assert!(
        report.contains("**Not run here: B, C. Nothing is chosen until all four are.**"),
        "{report}"
    );
    println!("{report}");
}
