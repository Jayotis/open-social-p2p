//! World C at CI's size: a community of seven subscribers' nodes for
//! three test days, with two of Mallory's nodes that list a tenth of
//! each of the four floods on the second day, and its control, the same
//! seed without them (`docs/testing/p12-threads.md`, aim 4).
//!
//! It checks the harness, not the node: that Mallory's nodes are met and
//! asked, that the flood is listed, taken and counted, that the marks
//! that read it are reached, that each notices the fault it is for, and
//! that the control has none of it. What the nodes do under the flood
//! is the measured world's to say; what this one showed is in the plan.

use std::path::Path;

use osp_sim::threads::{
    Settings, Talk, compare,
    hostile::{Hostile, Kind},
    marks::{self, Judged, Options, Sort, Verdict},
    world,
};

fn settings(dir: &Path, hostile: bool) -> Settings {
    let days = 3;
    Settings {
        days,
        talks: vec![Talk {
            posts: 3,
            posts_with_file: 1,
            replies: 40,
            reactions: 3,
            taken_back_in_1000: 0,
            closings: Vec::new(),
            delete_days: Vec::new(),
            withdraw_days: Vec::new(),
            ..Talk::film(days)
        }],
        founding: 5,
        founders: 1,
        writers: 2,
        early: 1,
        newcomer_days: vec![1],
        late_day: None,
        restarts_a_day: 1,
        visitors: 0,
        open_older_from: None,
        resign_day: None,
        file_bytes: 64 * 1024,
        quota_mb: 50,
        keep_days: Vec::new(),
        hostile: hostile.then(|| Hostile {
            nodes: 2,
            days: vec![
                (1, Kind::One),
                (1, Kind::Crowd),
                (1, Kind::Chain),
                (1, Kind::Wide),
            ],
            scale: 10,
        }),
        ..Settings::world_c(dir.to_path_buf(), 653, hostile)
    }
}

fn judge(dir: &Path) -> Judged {
    marks::judge(
        dir,
        Options {
            search_homes: false,
        },
    )
    .unwrap()
}

fn missed(judged: &Judged, sort: Sort) -> Vec<&str> {
    judged
        .marks
        .iter()
        .filter(|m| m.sort == sort && m.verdict == Verdict::Missed)
        .map(|m| m.key.as_str())
        .collect()
}

/// A copy of the run at `from` with `change` made to one of its files.
fn changed(from: &Path, to: &Path, file: &str, change: impl Fn(&str) -> String) -> Judged {
    osp_sim::hosting::copy_dir(from, to).unwrap();
    let text = std::fs::read_to_string(to.join(file)).unwrap();
    std::fs::write(to.join(file), change(&text)).unwrap();
    judge(to)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn a_small_hostile_world_counts_the_flood_and_its_control_has_none() {
    let kept = std::env::var_os("OSP_THREADS_DIR").map(std::path::PathBuf::from);
    let temp = tempfile::tempdir().unwrap();
    let dir = kept.as_deref().unwrap_or(temp.path());

    // The world with Mallory's two nodes.
    let with = dir.join("hostile");
    world::run(&settings(&with, true)).await.unwrap();
    let judged = judge(&with);
    eprintln!("{}", judged.report);
    let n = |key: &str| judged.counts.get(key).copied().unwrap_or(0);

    // The flood, as the harness made it: a tenth of each kind.
    assert_eq!(n("did_flooded"), 4);
    assert_eq!(n("flood_records"), 100 + 1000 + 200 + 500);
    // Every subscriber's node there was given both of Mallory's, each
    // day from the first hostile one.
    assert!(n("did_met") >= 2 * 6, "{}", n("did_met"));
    // Mallory's nodes were asked, and sent some of it.
    assert!(n("mallory_asked") > 0);
    assert!(n("mallory_lists_most") >= 1);
    assert!(n("mallory_sent") > 0);
    // Some of it is held on subscribers' nodes, and the judge saw it
    // there.
    assert!(n("flood_held_most") > 0);
    // The marks that read the flood were reached.
    for key in ["pulls_bounded", "flood_day_limit", "flood_earns_nothing"] {
        let mark = judged.mark(key).unwrap();
        assert!(mark.judged > 0, "{key} judged nothing");
    }
    for key in ["rounds_in_time", "pending_bounded", "never_paused"] {
        let mark = judged.mark(key).unwrap();
        assert_eq!(mark.verdict, Verdict::Met, "{key}: {:?}", mark.examples);
    }
    assert!(judged.report.contains("## The flood"));
    // Stage 4.6's mark for a placed post's file is measured here, and
    // what the nodes' pulls received was taken, lists included.
    let file = judged.mark("delivery_file").unwrap();
    assert!(file.judged > 0, "no post's file was judged");
    for what in [
        "received_discussion_lists",
        "received_discussion_list_bytes",
        "received_get_bytes",
        "received_replies",
    ] {
        assert!(n(what) > 0, "{what}");
    }
    // What the world showed of the node under a flood is the plan's to
    // say, and the measured world's to judge: printed, not asserted.
    eprintln!(
        "integrity missed: {:?}; delivery missed: {:?}",
        missed(&judged, Sort::Integrity),
        missed(&judged, Sort::Delivery)
    );

    // Each of the flood's marks notices the fault it is for, in a copy
    // of the run's files, and the other doesn't.
    let before = |key: &str| judged.mark(key).unwrap().failed;
    let pages = changed(&with, &dir.join("pages"), "mallory.jsonl", |text| {
        text.replacen("\"lists\":", "\"lists\":11,\"was\":", 1)
    });
    assert!(pages.mark("pulls_bounded").unwrap().failed > before("pulls_bounded"));
    assert_eq!(
        pages.mark("flood_day_limit").unwrap().failed,
        before("flood_day_limit")
    );
    // Every reaction of the flood by one identity: a node that holds
    // more than ten of the crowd's holds more than ten of hers.
    let one = changed(&with, &dir.join("one"), "flood.jsonl", |text| {
        text.lines()
            .map(|line| {
                let mut rec: marks::FloodLine = serde_json::from_str(line).unwrap();
                rec.author = "one".into();
                serde_json::to_string(&rec).unwrap() + "\n"
            })
            .collect()
    });
    if n("flood_held_most") > 10 {
        assert!(one.mark("flood_day_limit").unwrap().failed > before("flood_day_limit"));
    }
    assert_eq!(
        one.mark("pulls_bounded").unwrap().failed,
        before("pulls_bounded")
    );
    // A voucher for one of the flood's identities.
    let vouched = changed(&with, &dir.join("vouched"), "records.jsonl", |text| {
        let flood = std::fs::read_to_string(with.join("flood.jsonl")).unwrap();
        let first: marks::FloodLine = serde_json::from_str(flood.lines().next().unwrap()).unwrap();
        let mut done = false;
        text.lines()
            .map(|line| {
                let mut rec: serde_json::Value = serde_json::from_str(line).unwrap();
                if !done && rec["kind"] == "membership_voucher" {
                    rec["subject"] = first.author.clone().into();
                    done = true;
                }
                rec.to_string() + "\n"
            })
            .collect()
    });
    assert_eq!(vouched.mark("flood_earns_nothing").unwrap().failed, 1);
    // A file that reached one member's node seven hours late.
    let posts: Vec<(String, Vec<String>)> = std::fs::read_to_string(with.join("harness.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter_map(|did| {
            let wrote = did.get("wrote")?;
            let blobs = wrote.get("blobs")?.as_array()?;
            Some((
                wrote["node"].as_str()?.to_string(),
                blobs
                    .iter()
                    .filter_map(|b| b.as_str().map(str::to_string))
                    .collect(),
            ))
        })
        .collect();
    let nodes: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(with.join("nodes.json")).unwrap()).unwrap();
    let member = nodes
        .iter()
        .find(|n| n["role"] == "member" && !posts.iter().any(|(by, _)| n["name"] == by.as_str()))
        .and_then(|n| n["name"].as_str())
        .unwrap()
        .to_lowercase();
    let late = changed(
        &with,
        &dir.join("late"),
        &format!("nodes/{member}/events.jsonl"),
        |text| {
            text.lines()
                .map(|line| {
                    let mut e: serde_json::Value = serde_json::from_str(line).unwrap();
                    if let Some(done) = e["event"].get_mut("FileDone")
                        && posts
                            .iter()
                            .any(|(_, blobs)| blobs.iter().any(|b| done["blob"] == b.as_str()))
                    {
                        let at = done["at_ms"].as_i64().unwrap();
                        done["at_ms"] = (at + 7 * 3_600_000).into();
                    }
                    e.to_string() + "\n"
                })
                .collect()
        },
    );
    assert!(late.mark("delivery_file").unwrap().failed > before("delivery_file"));
    // And the three every world is held to.
    let line_of = |from: &Path| {
        let nodes = from.join("nodes");
        let name = std::fs::read_dir(&nodes)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .min()
            .unwrap();
        format!("nodes/{name}/days.jsonl")
    };
    let file = line_of(&with);
    let waits = changed(&with, &dir.join("waits"), &file, |text| {
        text.replacen("\"pending_most\":[", "\"pending_most\":[1001,201,", 1)
            .replacen(",201,", ",201],\"was\":[", 1)
    });
    assert_eq!(waits.mark("pending_bounded").unwrap().failed, 1);
    let slow = changed(&with, &dir.join("slow"), &file, |text| {
        text.replacen("\"round_ms_max\":", "\"round_ms_max\":180001,\"was\":", 1)
    });
    assert_eq!(slow.mark("rounds_in_time").unwrap().failed, 1);
    let paused = changed(&with, &dir.join("paused"), &file, |text| {
        text.replacen("\"state\":\"active\"", "\"state\":\"paused\"", 1)
    });
    assert_eq!(paused.mark("never_paused").unwrap().failed, 1);

    // The control: the same world without Mallory's nodes.
    let without = dir.join("control");
    world::run(&settings(&without, false)).await.unwrap();
    let control = judge(&without);
    let c = |key: &str| control.counts.get(key).copied().unwrap_or(0);
    assert_eq!(
        (
            c("did_flooded"),
            c("did_met"),
            c("flood_records"),
            c("mallory_asked")
        ),
        (0, 0, 0, 0)
    );
    for key in ["pulls_bounded", "flood_day_limit", "flood_earns_nothing"] {
        assert_eq!(control.mark(key).unwrap().verdict, Verdict::NotJudged);
    }
    // The file's mark is measured in the control as it is with them.
    assert!(control.mark("delivery_file").unwrap().judged > 0);
    assert_eq!(
        missed(&control, Sort::Integrity),
        Vec::<&str>::new(),
        "{}",
        control.report
    );
    assert!(!control.report.contains("## The flood"));

    // The two side by side.
    let compared = compare::compare(&with, &without).unwrap();
    eprintln!("{compared}");
    assert!(compared.contains("| pulls_bounded |"));
    assert!(compared.contains("| delivery_file |"));
    assert!(compared.contains("Received: discussion's lists and paths, KiB"));
    assert!(compared.contains("| 2 |"));
}
