//! World D's layer at a size CI can run (ADR 0049, stage 6.5;
//! `docs/testing/p12-threads.md`): stage 4.6's world of one growing
//! community, 12 subscribers for two test days, once with a community's
//! talk laid over it on the same nodes and once as the control, where
//! nobody replies and each member writes one text note. Both runs have
//! the same text posts placed.
//!
//! It checks the layer, not the node: that the talk's files are written
//! and judged, that the other world still writes its own report, that
//! the control has the same placed posts and the notes whose delivery
//! the talk's replies are read beside, and that those notes are counted
//! apart from stage 4.6's own announcements of its posts' files. Set
//! `OSP_THREADS_DIR` to keep the files.

use std::path::Path;

use osp_sim::{
    hosting::{NETWORK_WAIT, growth},
    threads::marks::{self, Judged, Options, Sort, Verdict},
};

const SUBSCRIBERS: usize = 12;

fn settings(dir: &Path, threads: bool) -> growth::Settings {
    growth::Settings {
        dir: dir.to_path_buf(),
        seed: 652,
        subscribers: SUBSCRIBERS,
        days: 2,
        trial_hours: None,
        wait: NETWORK_WAIT,
        decision_record: false,
        perf_hours: Vec::new(),
        clock_start: None,
        // Everyone has joined by day 1's start.
        join_days: 1,
        opens: true,
        fails: None,
        founders: None,
        trace: false,
        waits: growth::Waits::default(),
        media: growth::Media::default(),
        // Alice and three more may write words from the start.
        founding_members: growth::FOUNDING_MEMBERS,
        threads: Some(threads),
    }
}

fn n(judged: &Judged, key: &str) -> u64 {
    judged.counts.get(key).copied().unwrap_or(0)
}

/// The text posts a run's harness wrote, in order: each one's test day
/// and its size.
fn posts_written(dir: &Path) -> Vec<(i64, u64)> {
    let meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("meta.json")).unwrap()).unwrap();
    let t0 = meta["t0_ms"].as_i64().unwrap();
    std::fs::read_to_string(dir.join("harness.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter_map(|did| {
            let wrote = did.get("wrote")?;
            Some((
                (wrote["at_ms"].as_i64()? - t0).div_euclid(24 * 3_600_000),
                wrote["text_bytes"].as_u64()?,
            ))
        })
        .collect()
}

fn no_integrity_miss(judged: &Judged) {
    for m in &judged.marks {
        if m.sort == Sort::Integrity {
            assert_ne!(m.verdict, Verdict::Missed, "{}: {:?}", m.key, m.examples);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn talk_laid_over_the_growth_world_is_written_and_judged() {
    let kept = std::env::var_os("OSP_THREADS_DIR");
    let temp = tempfile::tempdir().unwrap();
    let dir = kept.as_deref().map_or(temp.path(), Path::new);

    // With talk.
    let with = dir.join("talk");
    std::fs::create_dir_all(&with).unwrap();
    let own = growth::run(&settings(&with, true)).await.unwrap();
    assert!(!own.is_empty(), "the growth world's own report");
    assert!(with.join("report.md").exists() && with.join("saved.json").exists());
    let judged = marks::judge(&with.join("threads"), Options::default()).unwrap();
    eprintln!("{}", judged.report);
    assert_eq!(
        n(&judged, "subscribers"),
        SUBSCRIBERS as u64 + 1,
        "Alice and 12"
    );
    assert!(
        n(&judged, "did_signed") >= 4,
        "text posts placed and signed"
    );
    assert!(n(&judged, "did_replied_words") >= 10, "members write words");
    assert!(n(&judged, "did_replied_emoji") >= 10, "newcomers react");
    assert_eq!(
        n(&judged, "records_reply"),
        n(&judged, "did_replied"),
        "every reply made is a record the harness saw"
    );
    assert_eq!(n(&judged, "did_noted"), 0);
    // The register has every record the other world's nodes stored.
    assert_eq!(n(&judged, "register_missing"), 0);
    no_integrity_miss(&judged);
    // Credited work is followed to its evidence here too, and the tables
    // are read from the homes stage 4.6's world keeps a folder up.
    assert!(n(&judged, "credits_judged") > 0);
    assert_eq!(
        n(&judged, "credit_tables_read"),
        SUBSCRIBERS as u64 + 1,
        "every node's table of credited days"
    );
    assert_eq!(n(&judged, "credit_table_unlogged"), 0);
    let (talk_signed, talk_posts) = (
        n(&judged, "did_signed"),
        posts_written(&with.join("threads")),
    );
    // Stage 4.6's announcements of Alice's files are a row of their
    // own, and no comparison note is counted where none was written.
    assert!(
        judged
            .report
            .contains("| a file's announcement (stage 4.6's) |")
            && !judged
                .report
                .contains("| a comparison note (the control's) |"),
        "the announcements' delivery is reported by itself"
    );
    assert!(n(&judged, "file_announcements") > 0 && n(&judged, "comparison_notes") == 0);
    // The marks the talk is read by had something to judge.
    for key in [
        "log_whole",
        "agreement_replies",
        "offered_is_taken",
        "delivery_reaction",
        "delivery_member_reply",
    ] {
        assert_ne!(
            judged.mark(key).unwrap().verdict,
            Verdict::NotJudged,
            "{key}"
        );
    }

    // The control: the same world and seed, no replies.
    let without = dir.join("control");
    std::fs::create_dir_all(&without).unwrap();
    growth::run(&settings(&without, false)).await.unwrap();
    let judged = marks::judge(&without.join("threads"), Options::default()).unwrap();
    eprintln!("{}", judged.report);
    assert_eq!(n(&judged, "did_replied"), 0);
    assert_eq!(n(&judged, "records_reply"), 0);
    // The same text posts placed as with talk: as many signed, written
    // on the same days at the same sizes.
    assert_eq!(n(&judged, "did_signed"), talk_signed);
    assert_eq!(posts_written(&without.join("threads")), talk_posts);
    assert!(talk_posts.len() >= 4, "{talk_posts:?}");
    // Each member has written her note: Alice and the three the founding
    // record names with her. A node refuses a note from anyone else, and
    // nobody becomes a member in two days.
    assert_eq!(n(&judged, "did_noted"), growth::FOUNDING_MEMBERS as u64);
    assert!(
        n(&judged, "records_fixture_note") > growth::FOUNDING_MEMBERS as u64,
        "the members' notes and Alice's files' are in the register"
    );
    assert_eq!(n(&judged, "register_missing"), 0);
    no_integrity_miss(&judged);
    // The members' notes are counted apart from Alice's files'
    // announcements, each in its own row, and the notes by how many
    // nodes listed their author's.
    assert_eq!(
        n(&judged, "comparison_notes"),
        growth::FOUNDING_MEMBERS as u64
    );
    assert!(n(&judged, "file_announcements") > 0);
    assert!(
        judged.report.contains(&format!(
            "| a comparison note (the control's) | {} |",
            growth::FOUNDING_MEMBERS
        )) && judged
            .report
            .contains("| a file's announcement (stage 4.6's) |")
            && judged
                .report
                .contains("**The control's comparison notes, by the same**"),
        "the notes' delivery is reported, apart from the announcements'"
    );
}
