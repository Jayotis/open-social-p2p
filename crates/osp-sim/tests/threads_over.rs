//! World D's layer at a size CI can run (ADR 0049, stage 6.5;
//! `docs/testing/p12-threads.md`): stage 4.6's world of one growing
//! community, 12 subscribers for two test days, once with a community's
//! talk laid over it on the same nodes and once as the control, where
//! nobody talks and each subscriber writes one text note.
//!
//! It checks the layer, not the node: that the talk's files are written
//! and judged, that the other world still writes its own report, and
//! that the control has the notes whose delivery the talk's replies are
//! read beside. Set `OSP_THREADS_DIR` to keep the files.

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
    no_integrity_miss(&judged);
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

    // The control: the same world and seed, no talk.
    let without = dir.join("control");
    std::fs::create_dir_all(&without).unwrap();
    growth::run(&settings(&without, false)).await.unwrap();
    let judged = marks::judge(&without.join("threads"), Options::default()).unwrap();
    eprintln!("{}", judged.report);
    assert_eq!(n(&judged, "did_replied"), 0);
    assert_eq!(n(&judged, "records_reply"), 0);
    // Each member has written her note: Alice and the three the founding
    // record names with her. A node refuses a note from anyone else, and
    // nobody becomes a member in two days.
    assert_eq!(n(&judged, "did_noted"), growth::FOUNDING_MEMBERS as u64);
    assert!(
        n(&judged, "records_fixture_note") > growth::FOUNDING_MEMBERS as u64,
        "the members' notes and Alice's files' are in the register"
    );
    no_integrity_miss(&judged);
    assert!(
        judged.report.contains("a note (stage 4.6's record)")
            && judged
                .report
                .contains("**Notes, stage 4.6's records, by the same**"),
        "the notes' delivery is reported"
    );
}
