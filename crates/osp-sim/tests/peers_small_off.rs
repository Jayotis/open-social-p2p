//! `peers_small.rs`' short small world with the asker rule of ADR 0047's
//! amendment of 2026-12-23 off: the side of the comparison without it. The
//! rule is set off at every node, whatever the build's default, and the
//! test checks that the run says so and that no node took an asker: none
//! by its own count, and none by what the harness reads from its lists.
//! The three notes are published all the same.
//!
//! It moves the test clock, so it's a test file of its own.

use osp_sim::peers::{Did, Meta, PostHeld, askers, marks, world};
use osp_sim::standing::read_lines;

#[tokio::test(flavor = "multi_thread")]
async fn a_short_small_world_with_the_asker_rule_off_takes_no_asker() {
    let dir = tempfile::tempdir().unwrap();
    let s = world::Settings {
        days: 4,
        plan: world::Plan {
            founding: 11,
            posts_a_day: 6,
            refused_h: 3,
            isolated_h: 4,
            second_after_h: 3,
            pair_h: 5,
            pair_contact_h: 36,
            away_h: (20, 50),
            leave_h: [24, 26, 28],
            notes_h: Some(3 * 24 + 1),
        },
        ..world::Settings::new(dir.path().to_path_buf(), 611, false)
    };
    let report = world::run(&s).await.unwrap();

    let meta: Meta =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("meta.json")).unwrap())
            .unwrap();
    assert_eq!(meta.take_askers, Some(false));
    assert!(
        report.contains("**The asker rule: off at every node.**"),
        "{report}"
    );
    let did: Vec<Did> = read_lines(&dir.path().join("harness.jsonl")).unwrap();
    let not_done: Vec<&Did> = did
        .iter()
        .filter(|d| matches!(d, Did::NotDone { .. }))
        .collect();
    assert!(not_done.is_empty(), "{not_done:#?}\n{report}");
    assert_eq!(
        did.iter()
            .filter(|d| matches!(d, Did::Noted { .. }))
            .count(),
        3
    );
    let posts: Vec<PostHeld> =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("posts.json")).unwrap())
            .unwrap();
    assert_eq!(posts.iter().filter(|p| p.note).count(), 3);

    // No asker taken or turned away, by the nodes' count and by their
    // lists.
    let added = askers::read(dir.path(), None).unwrap();
    assert_eq!(added.take_askers, Some(false));
    assert_eq!((added.counted, added.turned_away), (0, 0), "{report}");
    assert!(added.taken.is_empty(), "{:#?}\n{report}", added.taken);
    assert_eq!(added.taken_with_enough, marks::Verdict::Met);
    assert_eq!(added.isolated.len(), 3);
    // Shown with `--nocapture`.
    println!("{report}");
}
