//! `osp-threads`, small: the harness of stage 6.5's worlds
//! (`docs/testing/p12-threads.md`), checked. One community of seven
//! subscribers and a visitor talks for two test days; two copies of it
//! run a day more, one with its founder's node off and one with little
//! room.
//!
//! **What this is for:** that the harness counts what it says it counts,
//! and that each mark notices what it's for. It isn't a measurement: its
//! numbers are far too small to say anything of a community, and no
//! figure of the plan is judged from it.
//!
//! - The run's files agree with each other: what the owners did, by the
//!   harness's log, is what the nodes' records show.
//! - Every mark has the verdict a small honest world gives it, the ones
//!   with nothing to judge named, so a mark that goes quiet is seen.
//! - Each mark is then shown a run in which one thing is wrong, made by
//!   changing one of the run's files by hand: it is missed, and no mark
//!   but those that must go with it changes.

#[path = "support/holds.rs"]
mod holds;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use osp_sim::threads::{
    Change, DAY_MS, FILES, Settings, Talk,
    marks::{self, Judged, Options, Verdict},
    world,
};
use serde_json::{Value, json};

#[test]
fn a_small_world_of_threads_counts_what_it_says() {
    let ran = std::thread::Builder::new()
        .name("a small world of threads".into())
        .stack_size(64 << 20)
        .spawn(|| {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(a_small_world())
        })
        .unwrap();
    if let Err(panicked) = ran.join() {
        std::panic::resume_unwind(panicked);
    }
}

/// The verdict of each mark in the small honest world. `Not`: nothing
/// in two days of seven nodes for it to judge.
const VERDICTS: &[(&str, Verdict)] = &[
    ("log_whole", Verdict::Met),
    ("register_whole", Verdict::Met),
    ("delivery_reaction", Verdict::Met),
    ("delivery_newcomer_text", Verdict::NotJudged),
    ("words_need_standing", Verdict::Met),
    ("agreement_replies", Verdict::Met),
    ("closed_none_kept", Verdict::Met),
    ("closed_none_let_go_outside", Verdict::NotJudged),
    ("delivery_member_reply", Verdict::Met),
    ("delivery_closure", Verdict::Met),
    ("deleted_not_shown", Verdict::Met),
    ("delivery_delete_hour", Verdict::Met),
    ("delivery_delete_day", Verdict::Met),
    ("left_for_a_reason", Verdict::Met),
    ("members_not_let_go_for_newcomers", Verdict::NotJudged),
    ("files_not_let_go_for_newcomers", Verdict::NotJudged),
    // The small hostile world with less room judges it, and shows it its
    // faults.
    (
        "newcomers_not_stored_again_without_room",
        Verdict::NotJudged,
    ),
    ("never_behind", Verdict::Met),
    ("says_part_unkept", Verdict::NotJudged),
    ("confirmed_needs_two", Verdict::Met),
    ("agreement_placements", Verdict::Met),
    ("delivery_confirmed", Verdict::Met),
    ("says_confirmed", Verdict::Met),
    ("stays_shown", Verdict::Met),
    ("unconfirmed_ends", Verdict::NotJudged),
    ("resigned_writer", Verdict::Met),
    ("offered_is_taken", Verdict::Met),
    ("visitors_hold_nothing", Verdict::Met),
    ("visitors_unknown", Verdict::Met),
    ("rounds_in_time", Verdict::Met),
    ("pending_bounded", Verdict::Met),
    ("never_paused", Verdict::Met),
    ("delivery_file", Verdict::Met),
    // World C's: nothing to judge without Mallory's nodes. The small
    // hostile world (`threads_hostile`) reaches both and shows each a
    // fault, and shows the three above one each too.
    ("pulls_bounded", Verdict::NotJudged),
    ("flood_day_limit", Verdict::NotJudged),
    ("flood_earns_nothing", Verdict::NotJudged),
    // Credited work, followed to its evidence apart from the nodes' word.
    ("credited_work_verified", Verdict::Met),
];

fn verdicts(judged: &Judged) -> BTreeMap<String, Verdict> {
    judged
        .marks
        .iter()
        .map(|m| (m.key.clone(), m.verdict))
        .collect()
}

async fn a_small_world() {
    let temp = tempfile::tempdir().unwrap();
    // OSP_THREADS_DIR: where to leave the run's files, to read them after.
    let dir = match std::env::var_os("OSP_THREADS_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => temp.path().to_path_buf(),
    };
    let days = 2;
    let s = Settings {
        days,
        talks: vec![Talk {
            posts: 3,
            posts_with_file: 1,
            replies: 40,
            reactions: 3,
            taken_back_in_1000: 250,
            // One closed on the first day and opened again on the
            // second, and one closed on the second for good.
            closings: vec![(0, Some(1)), (1, None)],
            delete_days: vec![1],
            withdraw_days: vec![1],
            ..Talk::film(days)
        }],
        founding: 5,
        founders: 1,
        writers: 2,
        early: 1,
        newcomer_days: vec![1],
        late_day: None,
        restarts_a_day: 1,
        visitors: 1,
        open_older_from: None,
        resign_day: Some(1),
        founders_off_hours: 4,
        file_bytes: 64 * 1024,
        quota_mb: 50,
        keep_days: vec![1],
        ..Settings::world_a(dir.join("world"), 651)
    };
    world::run(&s).await.unwrap();
    let world = dir.join("world");
    let judged = marks::judge(
        &world,
        Options {
            search_homes: true,
            ..Options::default()
        },
    )
    .unwrap();
    eprintln!("{}", judged.report);

    // The run's files agree with each other.
    let n = |key: &str| judged.counts.get(key).copied().unwrap_or(0);
    assert_eq!((n("nodes"), n("subscribers"), n("days")), (8, 7, 2));
    assert_eq!(
        n("did_replied"),
        n("records_reply"),
        "every reply written is a record"
    );
    assert_eq!(
        n("did_replied"),
        n("did_replied_words") + n("did_replied_emoji")
    );
    assert_eq!(
        n("did_signed"),
        n("records_placement"),
        "every placement signed is a record"
    );
    assert_eq!(
        n("did_asked_to_place"),
        n("did_signed"),
        "every placement asked for was signed"
    );
    assert_eq!(n("did_sponsored"), n("records_sponsorship"));
    assert_eq!(n("did_closed"), n("records_thread_closure"));
    assert_eq!(n("did_withdrew"), n("records_placement_withdrawal"));
    assert_eq!(
        n("did_took_back") + n("did_deleted_post"),
        n("records_delete"),
        "every reply taken back and every post deleted left a delete"
    );
    assert_eq!(
        n("deletes_unplaced"),
        0,
        "the harness knows what each delete deletes"
    );
    // And everything a world is to hold happened in this one.
    for (what, least) in [
        ("did_replied_words", 40),
        ("did_replied_emoji", 4),
        ("did_took_back", 3),
        ("did_signed", 5),
        ("did_sponsored", 1),
        ("did_closed", 2),
        ("did_reopened", 1),
        ("did_withdrew", 1),
        ("did_deleted_post", 1),
        ("did_recognized", 1),
        ("did_accepted_writer", 1),
        ("did_resigned", 1),
        ("did_restarted", 2),
        ("did_visited", 2),
        ("did_kept", 1),
        ("records_receipt", 10),
    ] {
        assert!(n(what) >= least, "{what}: {} of at least {least}", n(what));
    }

    // With room for its records no node lets a placement go, or a
    // receipt of a placement it calls confirmed.
    for none in [
        "placements_no_longer_held",
        "confirmed_kept_without_two",
        "gone_rows",
    ] {
        assert_eq!(n(none), 0, "{none}");
    }

    // Every placement judged was one two members could witness, and
    // none of them went unwitnessed.
    assert_eq!(n("placements_unwitnessed"), 0);
    // With room for every record no node is left out of who could hold
    // one, so the shares over all the subscribers there are the marks'.
    assert_eq!(n("no_room_left_out"), 0);
    for key in ["reaction", "member_reply", "closure", "delete_hour"] {
        let mark = judged.mark(&format!("delivery_{key}")).unwrap();
        assert_eq!(
            (
                n(&format!("all_there_judged_{key}")),
                n(&format!("all_there_reached_{key}"))
            ),
            (mark.judged, mark.judged - mark.failed),
            "{key}, over all the subscribers there"
        );
    }
    assert!(judged.report.contains("Of all there, after 1 h"));
    // The newcomers' first vouchers are the community's own.
    let newcomers = nodes(&world)
        .iter()
        .filter(|n| n["role"] == "newcomer")
        .count() as u64;
    assert!(newcomers > 0);
    assert_eq!(n("newcomers_film"), newcomers);
    assert_eq!(n("first_voucher_film") + n("never_vouched_film"), newcomers);
    assert!(judged.report.contains("| Film |"));
    // A post's file was placed, and what the pulls received was taken.
    assert!(n("files_placed") >= 1);
    for what in [
        "received_discussion_lists",
        "received_discussion_list_bytes",
        "received_other_list_bytes",
        "received_get_bytes",
        "received_replies",
        "received_reply_bytes",
    ] {
        assert!(n(what) > 0, "{what}");
    }
    assert!(
        n("received_replies") >= n("did_replied"),
        "each reply written was fetched by a node at least"
    );

    // A thread was reopened. Every node there heard of it and read its
    // peers' lists once more from its date, which came to a part of what
    // the day's lists cost, and named fewer records than one peer's list
    // holds.
    assert_eq!((n("reopened"), n("reopened_days")), (1, 1));
    for what in [
        "received_reopened_lists",
        "received_reopened_list_bytes",
        "reopened_day_list_bytes_a_node",
        "reopened_again_bytes_most",
    ] {
        assert!(n(what) > 0, "{what}");
    }
    // No ordinary day stands beside it: on the only other one the nodes
    // came after midnight. The judge's own tests have some.
    assert_eq!(n("reopened_ordinary_day_list_bytes_a_node"), 0);
    assert!(n("received_reopened_lists") >= 6 * 5, "each from each");
    assert!(n("received_reopened_list_bytes") < n("received_discussion_list_bytes") / 4);
    assert!(n("reopened_again_listed_most") < n("did_replied") / 2);
    assert_eq!(n("reopened_lacking"), 0);
    assert!(judged.report.contains("## After a thread was reopened"));
    assert!(judged.report.contains("| Film | 1 | 1 |"));

    // Credited work was followed to its evidence, and each subscriber's
    // table of credited days read from its home against its log.
    assert!(n("credits_judged") > 0, "no day was credited");
    assert!(n("credited_days_allowed") > 0);
    assert_eq!(n("credited_days_wrong"), 0);
    assert!(n("credit_tables_read") > 0, "no home's table was read");
    assert!(n("credit_table_rows") > 0);
    assert_eq!(n("credit_table_unlogged"), 0);
    assert_eq!(n("credit_tables_unread"), 0);
    assert!(judged.report.contains("## Credited work, verified"));

    // The register is whole: whatever a node's log says it stored is in
    // it.
    assert_eq!(n("register_missing"), 0);
    // Each credited day has one of three verdicts, and none is wrong.
    assert_eq!(n("credited_days_wrong"), 0);
    assert!(n("credited_days_verified") > 0);
    assert_eq!(
        n("credited_days_verified") + n("credited_days_unverified"),
        n("credited_days_allowed")
    );
    assert_eq!(n("credit_homes_absent"), 0, "every node's home is there");
    assert!(n("credit_served_established") > 0);

    // Each mark's verdict. Credited work is met only when every credited
    // day is verified and every table compared. Nothing here is unverified:
    // the harness has every record and every file that a day may rest on.
    assert_eq!(n("credited_days_unverified"), 0);
    let honest = verdicts(&judged);
    let mut expected: BTreeMap<String, Verdict> =
        VERDICTS.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    if n("credit_table_absent") + n("credit_disagreements") > 0 {
        expected.insert("credited_work_verified".into(), Verdict::Inconclusive);
    }
    assert_eq!(honest, expected);
    let files = dir.join("changed");
    every_file_is_listed_and_previews_are_for_credited_work(&world, &files);

    // Each mark notices what it's for.
    // What the honest world itself gave each mark to judge.
    let mut seen = missed_or_met(&judged);
    let mut wrong = Vec::new();
    for (name, missed, change) in changes() {
        let _ = std::fs::remove_dir_all(&files);
        copy_files(&world, &files);
        change(&files);
        let judged = marks::judge(&files, Options::default()).unwrap();
        let mut expected = honest.clone();
        // The homes aren't copied: nothing to search, and no table to
        // compare with a log, which that mark counts and doesn't pass
        // over.
        expected.insert("visitors_unknown".into(), Verdict::NotJudged);
        expected.insert("credited_work_verified".into(), Verdict::Inconclusive);
        // A key with a `+` before it: the change gives that mark
        // something to judge, and it holds.
        // A key with a `?` before it: the mark may miss or not, and is
        // left out of the comparison. Only the judge of credited work
        // has it, for the changes that alter what a node's log says came
        // or what the register says of a reply's basis: a credited day
        // may rest on that very record, and then the changed files say
        // the day was credited for nothing, which that mark must notice.
        let mut got = verdicts(&judged);
        for key in missed {
            if let Some(either) = key.strip_prefix('?') {
                expected.remove(either);
                got.remove(either);
            } else if let Some(met) = key.strip_prefix('+') {
                expected.insert(met.to_string(), Verdict::Met);
            } else {
                expected.insert(key.to_string(), Verdict::Missed);
            }
        }
        if got != expected {
            let differs: Vec<String> = expected
                .iter()
                .filter(|(k, v)| got.get(*k) != Some(v))
                .map(|(k, v)| format!("{k}: {:?}, not {v:?}", got[k]))
                .collect();
            wrong.push(format!("{name}: {}", differs.join("; ")));
        }
        seen.extend(
            missed
                .iter()
                .copied()
                .filter(|key| !key.starts_with(['+', '?'])),
        );
    }
    assert!(
        wrong.is_empty(),
        "marks that didn't answer a change as they must:\n{}",
        wrong.join("\n")
    );

    // The check that the machine kept up: more than 2% of a day's pulls
    // timing out, over every node. The world's own pulls were counted,
    // and its days kept up.
    assert!(n("pulls_made") > 0);
    assert_eq!(n("days_not_kept_up"), 0);
    // Every node with a tenth of its pulls failed, and none of them on a
    // wait: a busy peer, a refusal. The day is judged as it was.
    let pulls_failed = |timed_out_on: Option<i64>, of_nodes_off: bool| {
        let _ = std::fs::remove_dir_all(&files);
        copy_files(&world, &files);
        for node in std::fs::read_dir(files.join("nodes")).unwrap() {
            let days = format!(
                "nodes/{}/days.jsonl",
                node.unwrap().file_name().to_string_lossy()
            );
            change_lines(&files, &days, |days| {
                for day in days.iter_mut() {
                    let failed = day["pulled"]["pulls"].as_u64().unwrap() / 10;
                    day["pulled"]["failed"] = json!(failed);
                    let on_a_wait = timed_out_on == day["day"].as_i64();
                    day["pulled"]["timed_out"] = json!(if on_a_wait { failed } else { 0 });
                    day["pulled"]["timed_out_off"] =
                        json!(if on_a_wait && of_nodes_off { failed } else { 0 });
                }
                true
            });
        }
        marks::judge(&files, Options::default()).unwrap()
    };
    let failed = pulls_failed(None, false);
    let count = |judged: &Judged, key: &str| judged.counts.get(key).copied().unwrap_or(0);
    assert!(count(&failed, "pulls_failed_otherwise") >= n("pulls_made") / 11);
    assert_eq!(count(&failed, "pulls_timed_out"), 0);
    assert_eq!(count(&failed, "days_not_kept_up"), 0);
    let mut expected = honest.clone();
    expected.insert("visitors_unknown".into(), Verdict::NotJudged);
    expected.insert("credited_work_verified".into(), Verdict::Inconclusive);
    assert_eq!(verdicts(&failed), expected, "failures that aren't timeouts");
    // The same failures, on waits that ran out, on the second day: that
    // day isn't kept up with, the first is, and the report says so.
    let timed_out = pulls_failed(Some(1), false);
    assert_eq!(
        count(&timed_out, "pulls_failed_otherwise"),
        count(&failed, "pulls_failed_otherwise") - count(&timed_out, "pulls_timed_out")
    );
    assert!(count(&timed_out, "pulls_timed_out") > 0);
    assert_eq!(count(&timed_out, "days_not_kept_up"), 1);
    assert!(
        timed_out
            .report
            .contains("The machine didn't keep up on days {1}"),
        "the report names the day"
    );
    // The same timeouts again, every one of a node the harness had off:
    // they are counted, and the day is judged as it was.
    let off = pulls_failed(Some(1), true);
    assert_eq!(
        count(&off, "pulls_timed_out_of_nodes_off"),
        count(&timed_out, "pulls_timed_out")
    );
    assert_eq!(count(&off, "days_not_kept_up"), 0);
    assert_eq!(verdicts(&off), expected, "timeouts of nodes that were off");

    // A delete that reached a node as a tombstone is counted as that.
    let _ = std::fs::remove_dir_all(&files);
    copy_files(&world, &files);
    plant_tombstone(&files, true);
    let entombed = marks::judge(&files, Options::default()).unwrap();
    assert_eq!(
        count(&entombed, "deletes_reached_by_tombstone"),
        n("deletes_reached_by_tombstone") + 1
    );

    // A receipt that Kim's node says it stored and the register hasn't:
    // one is missing from it, and the report says so.
    let _ = std::fs::remove_dir_all(&files);
    copy_files(&world, &files);
    change_lines(&files, "nodes/film-kim/events.jsonl", |events| {
        let stored = events
            .iter_mut()
            .filter_map(|e| e.pointer_mut("/event/Came"))
            .find(|came| came["kind"] == "receipt" && came["came_as"].get("Stored").is_some());
        stored.is_some_and(|came| {
            came["id"] = json!("ff".repeat(32));
            true
        })
    });
    let missing = marks::judge(&files, Options::default()).unwrap();
    assert_eq!(count(&missing, "register_missing"), 1);
    assert!(
        missing
            .report
            .contains("Missing from it, though a node's log says it was stored: 1.")
    );
    // A formal run isn't accepted with it: the register's mark is missed.
    let mark = missing.mark("register_whole").unwrap();
    assert_eq!((mark.verdict, mark.failed), (Verdict::Missed, 1));
    assert!(mark.examples[0].contains("Film-Kim stored record ffffffff"));
    // A run made before the nodes handed their records over doesn't say
    // so in its files. What is missing is counted, and nothing judged.
    let mut meta: Value =
        serde_json::from_slice(&std::fs::read(files.join("meta.json")).unwrap()).unwrap();
    assert_eq!(
        meta.as_object_mut().unwrap().remove("files"),
        Some(json!(FILES))
    );
    std::fs::write(files.join("meta.json"), serde_json::to_vec(&meta).unwrap()).unwrap();
    let older = marks::judge(&files, Options::default()).unwrap();
    assert_eq!(count(&older, "register_missing"), 1);
    assert_eq!(
        older.mark("register_whole").unwrap().verdict,
        Verdict::NotJudged
    );
    // Nor does it say that its nodes waited to find a record valid before
    // they credited it, and it's judged as one whose nodes didn't.
    let as_stored = "nodes credited a voucher when it was stored";
    assert!(older.report.contains(as_stored) && !missing.report.contains(as_stored));

    // The same files judged twice give the same report, down to what a
    // mark names as examples. By Kim's log every reply that came waited,
    // to the run's end; and then, all of them were asked for at once and
    // none came. Each time that's more than a mark names.
    for waited in [true, false] {
        let _ = std::fs::remove_dir_all(&files);
        copy_files(&world, &files);
        change_lines(&files, "nodes/film-kim/events.jsonl", |events| {
            let is_reply = |e: &Value| {
                e.pointer("/event/Came/kind")
                    .is_some_and(|kind| kind == "reply")
            };
            if waited {
                for e in events.iter_mut().filter(|e| is_reply(e)) {
                    e["event"]["Came"]["came_as"] = json!("Waiting");
                }
                let settles = ["Woke", "Retried", "WaitedOut"];
                events.retain(|e| settles.iter().all(|kind| e["event"].get(kind).is_none()));
                return true;
            }
            let replies: Vec<Value> = events
                .iter()
                .filter(|e| is_reply(e))
                .map(|e| e["event"]["Came"]["id"].clone())
                .collect();
            events.retain(|e| !is_reply(e));
            let asked = events
                .iter_mut()
                .find_map(|e| e.pointer_mut("/event/Asked/ids"));
            asked.is_some_and(|ids| {
                *ids = replies.into();
                true
            })
        });
        let once = marks::judge(&files, Options::default()).unwrap();
        let taken = once.mark("offered_is_taken").unwrap();
        assert!(taken.failed > taken.examples.len() as u64, "{taken:?}");
        let twice = marks::judge(&files, Options::default()).unwrap();
        assert_eq!(once.report, twice.report, "waited: {waited}");
    }

    // A visitor's identity in a subscriber's home is found.
    let lee = nodes(&world)
        .into_iter()
        .find(|n| n["role"] == "visitor")
        .unwrap();
    let planted = world.join("homes/film-kim/planted");
    std::fs::write(
        &planted,
        format!("seen: {}", lee["identity"].as_str().unwrap()),
    )
    .unwrap();
    let judged = marks::judge(
        &world,
        Options {
            search_homes: true,
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(
        judged.mark("visitors_unknown").unwrap().verdict,
        Verdict::Missed
    );
    std::fs::remove_file(&planted).unwrap();
    seen.push("visitors_unknown");

    // A credited day in a node's table that its log never credited is
    // found: Kim's home, copied, with a day for the visitor in it.
    let _ = std::fs::remove_dir_all(&files);
    copy_files(&world, &files);
    let home = files.join("homes/film-kim");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::copy(world.join("homes/film-kim/osp.db"), home.join("osp.db")).unwrap();
    {
        let db = rusqlite::Connection::open(home.join("osp.db")).unwrap();
        // Closed again before it's judged: nothing is left beside the
        // file.
        let community: String = db
            .query_row(
                "SELECT community FROM community_work_days LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let day: i64 = db
            .query_row("SELECT MAX(day) FROM community_work_days", [], |r| r.get(0))
            .unwrap();
        db.execute(
            "INSERT INTO community_work_days (community, subject, day) VALUES (?1, ?2, ?3)",
            rusqlite::params![community, lee["identity"].as_str().unwrap(), day],
        )
        .unwrap();
    }
    let unlogged = marks::judge(&files, Options::default()).unwrap();
    let mark = unlogged.mark("credited_work_verified").unwrap();
    assert_eq!(mark.verdict, Verdict::Missed);
    assert_eq!(mark.failed, 1, "{:?}", mark.examples);
    assert!(
        mark.examples[0].contains("its log never credited it"),
        "{:?}",
        mark.examples
    );
    assert_eq!(count(&unlogged, "credit_tables_read"), 1);
    assert_eq!(
        count(&unlogged, "credit_homes_absent"),
        nodes(&world).len() as u64 - 1,
        "the nodes whose homes weren't copied are counted"
    );
    // The visitor's node has no log of work. A day in its table is one
    // its log never credited, where a node without a log was passed over
    // until 2026-12-30.
    std::fs::remove_dir_all(files.join("homes")).unwrap();
    let home = format!("homes/{}", lee["name"].as_str().unwrap().to_lowercase());
    std::fs::create_dir_all(files.join(&home)).unwrap();
    std::fs::copy(
        world.join(&home).join("osp.db"),
        files.join(&home).join("osp.db"),
    )
    .unwrap();
    {
        let db = rusqlite::Connection::open(files.join(&home).join("osp.db")).unwrap();
        db.execute(
            "INSERT INTO community_work_days (community, subject, day) VALUES ('c', ?1, 1)",
            rusqlite::params![lee["identity"].as_str().unwrap()],
        )
        .unwrap();
    }
    let visitor = marks::judge(&files, Options::default()).unwrap();
    let mark = visitor.mark("credited_work_verified").unwrap();
    assert_eq!(mark.verdict, Verdict::Missed);
    assert!(
        mark.examples
            .iter()
            .any(|e| e.contains("Lee-1's table holds") && e.contains("its log never credited it")),
        "{:?}",
        mark.examples
    );
    // A write-ahead log beside the database: the home is left unread,
    // and the mark isn't met for it.
    std::fs::write(files.join(&home).join("osp.db-wal"), b"not empty").unwrap();
    let unread = marks::judge(&files, Options::default()).unwrap();
    assert_eq!(count(&unread, "credit_tables_unread"), 1);
    assert_eq!(
        unread.mark("credited_work_verified").unwrap().verdict,
        Verdict::Inconclusive
    );

    // The copies run, and what only they have is judged.
    let off = dir.join("founders-off");
    world::run_copy(&world, 1, Change::FoundersOff, 1, &off)
        .await
        .unwrap();
    let judged = marks::judge(&off, Options::default()).unwrap();
    eprintln!("{}", judged.report);
    let n = |key: &str| judged.counts.get(key).copied().unwrap_or(0);
    // Its nodes began with what they held in the world, and the judge of
    // what is stored again counts from there: what it adds up is what the
    // nodes' rows come to, as in the world itself.
    let whole = marks::judge(&world, Options::default()).unwrap();
    let compared = [(&world, &whole), (&off, &judged)]
        .map(|(run, judged)| holds::the_judge_adds_up_what_the_nodes_hold(run, judged));
    assert!(compared.iter().all(|n| *n > 0), "{compared:?}");
    assert_eq!(n("did_away"), 2, "Alice's node went off, and came back");
    assert_eq!(
        n("did_deleted_post"),
        1 + 1,
        "her delete, carried by a newcomer's node, and the day's own"
    );
    assert_integrity(&judged, &[]);
    assert_eq!(n("register_missing"), 0);
    seen.extend(missed_or_met(&judged));
    // The copy took over what the world's owners took back, deleted and
    // resigned before its day, and counts none of those replies as one
    // no node holds. Its nodes that are off time out, and those pulls
    // aren't the machine's.
    let meta: Value =
        serde_json::from_slice(&std::fs::read(world.join("meta.json")).unwrap()).unwrap();
    let copy_began = meta["t0_ms"].as_i64().unwrap() + 86_400_000;
    let before = |what: &str| {
        lines(&world.join("harness.jsonl"))
            .iter()
            .filter_map(|did| did.get(what))
            .filter(|did| did["at_ms"].as_i64().unwrap() < copy_began)
            .count() as u64
    };
    let took_back = before("took_back");
    assert!(took_back > 0, "the world's first day took a reply back");
    assert_eq!(
        n("before_copy_did"),
        took_back + before("deleted_post") + before("resigned")
    );
    assert_eq!(n("replies_held_by_none_at_end"), 0);
    assert!(n("held_share_most_in_1000") <= 1000);
    assert!(n("pulls_timed_out_of_nodes_off") > 0);
    assert!(n("pulls_timed_out_of_nodes_off") <= n("pulls_timed_out"));
    // Without what it took over, as a copy was until 2026-12-29: a reply
    // taken back before its day reads as one no node holds, where no
    // node kept its record for an answer under it.
    let _ = std::fs::remove_dir_all(&files);
    copy_files(&off, &files);
    std::fs::remove_file(files.join("before.jsonl")).unwrap();
    let unknowing = marks::judge(&files, Options::default()).unwrap();
    let none = count(&unknowing, "replies_held_by_none_at_end");
    assert!(
        (1..=took_back).contains(&none),
        "{none} replies read as held by no node, of {took_back} taken back before"
    );
    assert_eq!(count(&unknowing, "before_copy_did"), 0);

    // Credited work in a copy is judged from its world's first line, its
    // first day included: the copy's files name the world's folder.
    // Without it the judge says so, and counts what it couldn't judge;
    // named again by the option, it is whole again.
    assert_eq!(n("credit_copy_from_the_start"), 1);
    assert_eq!(n("credited_days_before_copys_log"), 0);
    assert_eq!(n("credit_rows_before_copys_log"), 0);
    assert_eq!(n("credited_days_wrong"), 0);
    let mut copied: Value =
        serde_json::from_slice(&std::fs::read(files.join("meta.json")).unwrap()).unwrap();
    assert!(copied["copy_from"].is_string(), "{copied}");
    copied.as_object_mut().unwrap().remove("copy_from");
    std::fs::write(
        files.join("meta.json"),
        serde_json::to_vec(&copied).unwrap(),
    )
    .unwrap();
    let alone = marks::judge(&files, Options::default()).unwrap();
    assert_eq!(count(&alone, "credit_copy_from_the_start"), 0);
    assert_eq!(count(&alone, "credited_days_wrong"), 0);
    let named = marks::judge(
        &files,
        Options {
            copy_of: Some(world.clone()),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(count(&named, "credit_copy_from_the_start"), 1);
    assert_eq!(count(&named, "credited_days_before_copys_log"), 0);
    for key in [
        "credited_days_verified",
        "credited_days_unverified",
        "credits_judged",
    ] {
        assert_eq!(count(&named, key), n(key), "{key}");
    }

    let little = dir.join("little-room");
    world::run_copy(&world, 1, Change::LittleRoom, 1, &little)
        .await
        .unwrap();
    let judged = marks::judge(&little, Options::default()).unwrap();
    eprintln!("{}", judged.report);
    let n = |key: &str| judged.counts.get(key).copied().unwrap_or(0);
    assert_eq!(
        n("did_room"),
        6,
        "the room of every subscriber there at the day's start was set"
    );
    assert!(n("gone_rows") > 0, "something was let go for room");
    // What went for room is in the register with the rest.
    assert_eq!(n("register_missing"), 0);
    // The room stays as set to the end, through the day's restart.
    let squeezed = std::fs::read_dir(little.join("nodes"))
        .unwrap()
        .filter(|node| {
            let hours = lines(&node.as_ref().unwrap().path().join("hours.jsonl"));
            hours.last().is_some_and(|hour| {
                hour["communities"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|c| c["room_bytes"].as_u64().unwrap() < 1 << 20)
            })
        })
        .count();
    assert_eq!(
        squeezed, 6,
        "nodes whose room is still the copy's at its end"
    );
    assert!(n("horizon_on") > 0, "a horizon moved on as replies went");
    // What those nodes say of the threads the replies went from (6.0h,
    // amended 2026-12-29): some count what's missing, and with room
    // this short at least one thread fell back to saying only that
    // replies of a part may be.
    assert!(
        n("threads_say_missing") + n("threads_say_uncertain") > 0,
        "no node says anything of a thread it let replies of go"
    );
    assert!(
        n("threads_say_uncertain") > 0,
        "no thread fell back: the entries' bound wasn't reached"
    );
    assert_eq!(n("deletes_unplaced"), 0);
    // Every integrity mark holds in this copy too. Two of them were
    // exceptions here until the node was corrected (#642): nodes were
    // behind for hours while they held replies that could give way, and
    // replies waited with nothing in the log to say what became of them.
    assert_integrity(&judged, &[]);
    // Nodes this short of room are behind, and each such hour is one the
    // judge can account for.
    assert!(
        n("behind_no_room_hours")
            + n("behind_waits_for_a_tenth_hours")
            + n("behind_tried_hours")
            + n("behind_new_hours")
            > 0,
        "no node was behind for want of room"
    );
    for key in ["members_not_let_go_for_newcomers", "says_part_unkept"] {
        assert_eq!(
            judged.mark(key).unwrap().verdict,
            Verdict::Met,
            "{key} in little room"
        );
    }
    // Nodes that said they had no room are left out of the marks and
    // counted among everyone a record was for: over all of them no more
    // records reach 95% than over those that could hold them.
    for key in ["reaction", "member_reply"] {
        let mark = judged.mark(&format!("delivery_{key}")).unwrap();
        assert!(
            n(&format!("all_there_reached_{key}")) <= mark.judged - mark.failed,
            "{key}, over all the subscribers there"
        );
        assert!(n(&format!("all_there_judged_{key}")) >= mark.judged);
    }
    eprintln!(
        "little room: {} nodes left out for no room; member replies reaching 95%: {} of {} that could hold them, {} of {} of all there",
        n("no_room_left_out"),
        judged.mark("delivery_member_reply").unwrap().judged
            - judged.mark("delivery_member_reply").unwrap().failed,
        judged.mark("delivery_member_reply").unwrap().judged,
        n("all_there_reached_member_reply"),
        n("all_there_judged_member_reply"),
    );
    seen.extend(missed_or_met(&judged));

    // Every mark was either shown a fault it caught or judged something
    // somewhere, but the two no world this small can reach and world C's
    // three.
    let unreached: Vec<&str> = VERDICTS
        .iter()
        .map(|(key, _)| *key)
        .filter(|key| !seen.contains(key))
        .collect();
    assert_eq!(
        unreached,
        [
            "delivery_newcomer_text",
            "closed_none_let_go_outside",
            "pulls_bounded",
            "flood_day_limit",
            "flood_earns_nothing"
        ]
    );
}

/// No integrity mark is missed, but those named.
fn assert_integrity(judged: &Judged, but: &[&str]) {
    for m in &judged.marks {
        if m.sort == marks::Sort::Integrity && !but.contains(&m.key.as_str()) {
            assert_ne!(m.verdict, Verdict::Missed, "{}: {:?}", m.key, m.examples);
        }
    }
}

fn missed_or_met(judged: &Judged) -> Vec<&'static str> {
    VERDICTS
        .iter()
        .map(|(key, _)| *key)
        .filter(|key| {
            judged
                .mark(key)
                .is_some_and(|m| m.verdict != Verdict::NotJudged)
        })
        .collect()
}

/// Adds to Kim's node's rows that it let a member's reply go an hour
/// before the end, for `why`: one it holds at the end in the run, and
/// no longer does. Its thread says what it said, which is nothing of a
/// reply that went.
fn plant_gone(dir: &Path, why: &str) {
    let records = lines(&dir.join("records.jsonl"));
    let days = lines(&dir.join(KIM));
    // A reply Kim's node holds at the end.
    let last = days.last().unwrap();
    let held = last["communities"][0]["threads"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|t| t["replies"].as_array().unwrap())
        .find(|r| r[1].as_u64().unwrap() & LIVE != 0)
        .unwrap()
        .clone();
    change_lines(dir, KIM, |days| {
        let last = days.last_mut().unwrap();
        for t in last["communities"][0]["threads"].as_array_mut().unwrap() {
            t["replies"].as_array_mut().unwrap().retain(|r| *r != held);
        }
        true
    });
    let rec = &records[held[0].as_u64().unwrap() as usize];
    let row = json!({
        "community": rec["community"], "kind": "reply", "id": rec["id"],
        "part": "members", "author": rec["author"], "why": why,
        "count": 1, "bytes": rec["bytes"],
        "at_ms": last["at_ms"].as_i64().unwrap() - 3_600_000,
    });
    change_lines(dir, "nodes/film-kim/gone.jsonl", |rows| {
        rows.push(row);
        true
    });
}

/// Adds to Kim's node's rows that it let a reply go an hour before the
/// end as one its author had taken back, and takes from its last line
/// the reply and the mark that it's deleted: the tombstone has gone for
/// room since, and the node says nothing of the reply. `signed`: a reply
/// its author did sign a delete of; otherwise one nobody deleted.
fn plant_taken_back(dir: &Path, signed: bool) {
    let records = lines(&dir.join("records.jsonl"));
    let by_id = |id: &Value| records.iter().find(|r| r["id"] == *id);
    let deleted: Vec<&Value> = records
        .iter()
        .filter(|r| r["kind"] == "delete")
        .filter_map(|d| by_id(&d["names"]).filter(|t| t["author"] == d["author"]))
        .filter(|t| t["kind"] == "reply")
        .collect();
    let rec = match signed {
        true => *deleted.first().expect("a reply its author took back"),
        false => {
            let days = lines(&dir.join(KIM));
            let held = days.last().unwrap()["communities"][0]["threads"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|t| t["replies"].as_array().unwrap())
                .map(|r| &records[r[0].as_u64().unwrap() as usize])
                .find(|r| !deleted.iter().any(|d| d["id"] == r["id"]))
                .unwrap()
                .clone();
            &records[held["n"].as_u64().unwrap() as usize]
        }
    };
    let n = rec["n"].clone();
    let mut at_ms = 0;
    change_lines(dir, KIM, |days| {
        let last = days.last_mut().unwrap();
        at_ms = last["at_ms"].as_i64().unwrap() - 3_600_000;
        for t in last["communities"][0]["threads"].as_array_mut().unwrap() {
            t["replies"].as_array_mut().unwrap().retain(|r| r[0] != n);
            t["deleted"].as_array_mut().unwrap().retain(|d| *d != n);
        }
        true
    });
    let row = json!({
        "community": rec["community"], "kind": "reply", "id": rec["id"],
        "part": "members", "author": rec["author"], "why": "fit",
        "count": 1, "bytes": rec["bytes"], "at_ms": at_ms, "taken_back": true,
    });
    change_lines(dir, "nodes/film-kim/gone.jsonl", |rows| {
        rows.push(row);
        true
    });
}

/// Adds to Kim's node's rows that it let copies of files go an hour
/// before the end, for `why`.
fn plant_copies_gone(dir: &Path, why: &str) {
    let days = lines(&dir.join(KIM));
    let last = days.last().unwrap();
    let community = lines(&dir.join("records.jsonl"))[0]["community"].clone();
    let row = json!({
        "community": community, "kind": "copy", "why": why,
        "count": 2, "bytes": 131_072,
        "at_ms": last["at_ms"].as_i64().unwrap() - 3_600_000,
    });
    change_lines(dir, "nodes/film-kim/gone.jsonl", |rows| {
        rows.push(row);
        true
    });
}

/// A delete of a reply that a node stored as it came, a day or more
/// before the end, and that held the reply by then: its log says instead
/// that it passed the delete by, holding no such reply, and with `kept`
/// that it kept a tombstone from the signed delete then.
fn plant_tombstone(dir: &Path, kept: bool) {
    let records = lines(&dir.join("records.jsonl"));
    let deletes: Vec<&Value> = records
        .iter()
        .filter(|r| r["kind"] == "delete")
        .filter(|r| {
            records
                .iter()
                .any(|of| of["id"] == r["names"] && of["kind"] == "reply")
        })
        .collect();
    for node in nodes(dir) {
        let file = format!(
            "nodes/{}/events.jsonl",
            node["name"].as_str().unwrap().to_lowercase()
        );
        if !dir.join(&file).exists() {
            continue;
        }
        let events = lines(&dir.join(&file));
        let end = events.last().unwrap()["event"]["Stopped"]["at_ms"]
            .as_i64()
            .unwrap();
        let stored = |id: &Value| {
            events.iter().position(|e| {
                let came = &e["event"]["Came"];
                came["id"] == *id && came["came_as"].get("Stored").is_some()
            })
        };
        let found = deletes.iter().find_map(|delete| {
            let made = delete["published_ms"].as_i64().unwrap();
            let at = stored(&delete["id"])?;
            let reply = stored(&delete["names"])?;
            let held = events[reply]["event"]["Came"]["at_ms"].as_i64().unwrap() <= made;
            (held && made + 25 * 3_600_000 < end).then_some((at, *delete))
        });
        let Some((at, delete)) = found else {
            continue;
        };
        change_lines(dir, &file, |events| {
            let came = events[at]["event"]["Came"].clone();
            events[at]["event"] = if kept {
                json!({ "Entombed": {
                    "community": came["community"], "peer": came["peer"],
                    "delete": delete["id"], "of": delete["names"], "at_ms": came["at_ms"],
                }})
            } else {
                json!({ "PassedBy": {
                    "community": came["community"], "peer": came["peer"],
                    "why": "unheld", "ids": [delete["id"]], "at_ms": came["at_ms"],
                }})
            };
            true
        });
        return;
    }
    panic!("no node stored a delete of a reply it held, a day before the end");
}

/// The first day a subscriber's node credited from an endpoint, in its
/// log: `field` of that line becomes the visitor's `with` (its media
/// endpoint, or its identity).
fn plant_credit(dir: &Path, field: &str, with: &str) {
    let all = nodes(dir);
    let visitor = all.iter().find(|n| n["role"] == "visitor").unwrap();
    for node in all.iter().filter(|n| n["role"] != "visitor") {
        let file = format!(
            "nodes/{}/events.jsonl",
            node["name"].as_str().unwrap().to_lowercase()
        );
        let credits = |e: &Value| {
            e["event"]["Credited"]["endpoint"]
                .as_str()
                .is_some_and(|endpoint| !endpoint.is_empty())
        };
        if !dir.join(&file).exists() || !lines(&dir.join(&file)).iter().any(credits) {
            continue;
        }
        change_lines(dir, &file, |events| {
            let e = events.iter_mut().find(|e| credits(e)).unwrap();
            e["event"]["Credited"][field] = visitor[with].clone();
            true
        });
        return;
    }
    panic!("no subscriber's node credited a day from an endpoint");
}

/// A day that a subscriber's node credited from an endpoint, on records and
/// no file: in its log each of those is of `kind` now, and it isn't known
/// yet whose standing is behind it.
fn plant_unshown(dir: &Path, kind: &str) {
    for node in nodes(dir).iter().filter(|n| n["role"] != "visitor") {
        let file = format!(
            "nodes/{}/events.jsonl",
            node["name"].as_str().unwrap().to_lowercase()
        );
        if !dir.join(&file).exists() {
            continue;
        }
        let mut events = lines(&dir.join(&file));
        let credited = events.iter().enumerate().find_map(|(line, e)| {
            let credit = &e["event"]["Credited"];
            let endpoint = credit["endpoint"].as_str().filter(|e| !e.is_empty())?;
            let by_a_file = |e: &Value| {
                let done = &e["event"]["FileDone"];
                let sources = done["sources"].as_array();
                sources.is_some_and(|all| all.iter().any(|from| from[0] == endpoint))
                    && done["at_ms"].as_i64().unwrap() / DAY_MS == credit["day"]
            };
            let rests_on_none = !events[..line].iter().any(by_a_file);
            rests_on_none.then(|| (line, endpoint.to_string(), credit["day"].clone()))
        });
        let Some((line, endpoint, day)) = credited else {
            continue;
        };
        let mut changed = Vec::new();
        for e in &mut events[..line] {
            if let Some(came) = e["event"].get_mut("Came")
                && came["peer"] == endpoint.as_str()
                && came["at_ms"].as_i64().unwrap() / DAY_MS == day
            {
                came["kind"] = json!(kind);
                changed.push(came["id"].clone());
            }
        }
        for e in &mut events {
            if let Some(behind) = e["event"].get_mut("Behind")
                && changed.contains(&behind["id"])
            {
                behind["found"] = json!("waiting");
            }
        }
        write_lines(&dir.join(&file), &events);
        return;
    }
    panic!("no subscriber's node credited a day on records alone");
}

/// The posts with a file, by what the harness wrote: each one's author
/// and its files' hashes.
fn file_posts(dir: &Path) -> Vec<(Value, Vec<Value>)> {
    lines(&dir.join("harness.jsonl"))
        .into_iter()
        .filter_map(|d| {
            let wrote = d.get("wrote")?;
            let blobs = wrote.get("blobs")?.as_array()?.clone();
            Some((wrote["node"].clone(), blobs))
        })
        .collect()
}

/// The run's files without its nodes' homes.
/// Every file that any node fetched is in the harness's own list, the
/// pictures and the previews their authors' nodes made of them. A day of
/// work may rest on any of them.
///
/// And the previews are for that alone. Without them each mark but the one
/// on credited work says the same, and so does every other figure: how many
/// files were placed, and on how many nodes they were in time.
fn every_file_is_listed_and_previews_are_for_credited_work(world: &Path, files: &Path) {
    let mut listed = [BTreeSet::new(), BTreeSet::new()];
    for did in lines(&world.join("harness.jsonl")) {
        for (of, listed) in ["blobs", "previews"].into_iter().zip(&mut listed) {
            let named = did["wrote"][of].as_array().into_iter().flatten();
            listed.extend(named.map(|blob| blob.as_str().unwrap().to_string()));
        }
    }
    let [pictures, previews] = listed;
    assert!(!pictures.is_empty());
    assert_eq!(pictures.len(), previews.len(), "each picture has one");
    assert!(pictures.is_disjoint(&previews));
    let mut fetched = BTreeSet::new();
    for node in std::fs::read_dir(world.join("nodes")).unwrap() {
        for line in lines(&node.unwrap().path().join("events.jsonl")) {
            let blob = line["event"]["FileDone"]["blob"].as_str();
            fetched.extend(blob.map(str::to_string));
        }
    }
    let of = |listed: &BTreeSet<String>| fetched.intersection(listed).count();
    assert!(of(&pictures) > 0 && of(&previews) > 0, "{fetched:?}");
    assert_eq!(of(&pictures) + of(&previews), fetched.len());

    let judged = [true, false].map(|with_previews| {
        let _ = std::fs::remove_dir_all(files);
        copy_files(world, files);
        if !with_previews {
            change_lines(files, "harness.jsonl", |did| {
                let wrote = did.iter_mut().filter_map(|did| did.get_mut("wrote"));
                wrote.fold(false, |any, wrote| {
                    any | wrote.as_object_mut().unwrap().remove("previews").is_some()
                })
            });
        }
        let judged = marks::judge(files, Options::default()).unwrap();
        // `register_work`: of what the harness knows, how much is work.
        let of_others = |key: &String| !key.starts_with("credit") && key != "register_work";
        let mut marks = verdicts(&judged);
        marks.retain(|key, _| of_others(key));
        let mut counts = judged.counts;
        counts.retain(|key, _| of_others(key));
        (marks, counts)
    });
    assert_eq!(judged[0], judged[1]);
    assert_eq!(judged[0].0["delivery_file"], Verdict::Met);
}

fn copy_files(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if entry.file_type().unwrap().is_file() {
            std::fs::copy(entry.path(), to.join(&name)).unwrap();
        } else if name == "nodes" {
            for node in std::fs::read_dir(entry.path()).unwrap() {
                let node = node.unwrap();
                let into = to.join("nodes").join(node.file_name());
                std::fs::create_dir_all(&into).unwrap();
                for file in std::fs::read_dir(node.path()).unwrap() {
                    let file = file.unwrap();
                    std::fs::copy(file.path(), into.join(file.file_name())).unwrap();
                }
            }
        }
    }
}

fn nodes(dir: &Path) -> Vec<Value> {
    serde_json::from_slice(&std::fs::read(dir.join("nodes.json")).unwrap()).unwrap()
}

fn lines(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn write_lines(path: &Path, lines: &[Value]) {
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(path, text).unwrap();
}

/// Changes the lines of `file` under `dir` with `change`, which says
/// whether it changed anything: it must.
fn change_lines(dir: &Path, file: &str, change: impl FnOnce(&mut Vec<Value>) -> bool) {
    let path = dir.join(file);
    let mut all = lines(&path);
    assert!(change(&mut all), "nothing in {file} to change");
    write_lines(&path, &all);
}

/// The thread lines of a node's days, each with its day's place.
fn threads(days: &mut [Value]) -> impl Iterator<Item = (usize, &mut Value)> {
    days.iter_mut().enumerate().flat_map(|(d, day)| {
        day["communities"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .flat_map(|c| c["threads"].as_array_mut().unwrap().iter_mut())
            .map(move |t| (d, t))
    })
}

const SHOWN: u64 = 1;
const TEXT: u64 = 2;
const DELETED: u64 = 4;
const MOVED: u64 = 8;
const LIVE: u64 = 16;
const KIM: &str = "nodes/film-kim/days.jsonl";

type Change1 = Box<dyn Fn(&Path)>;

/// One thing wrong at a time: what is changed, the marks that must miss
/// for it, and the change.
fn changes() -> Vec<(&'static str, &'static [&'static str], Change1)> {
    let flag = |dir: &Path, has: u64, lacks: u64, set: u64, clear: u64| {
        change_lines(dir, KIM, |days| {
            // The last line that has such a reply: nothing after it
            // takes the change back.
            let found = threads(days)
                .flat_map(|(_, t)| t["replies"].as_array_mut().unwrap().iter_mut())
                .filter(|r| {
                    let flags = r[1].as_u64().unwrap();
                    flags & has == has && flags & lacks == 0
                })
                .last();
            found.is_some_and(|r| {
                r[1] = json!((r[1].as_u64().unwrap() | set) & !clear);
                true
            })
        })
    };
    // A post Kim's node showed before its last day and has a line for on
    // it: on every line the node never held a receipt for it and shows it
    // by a placement dated `hours` before the last line, which says
    // `state` of it.
    let unconfirmed = |dir: &Path, state: &'static str, hours: i64| {
        change_lines(dir, KIM, |days| {
            let last = days.len() - 1;
            let at_ms = days[last]["at_ms"].as_i64().unwrap();
            let mut early: Vec<Value> = Vec::new();
            let mut post = None;
            for (d, t) in threads(days) {
                if d < last {
                    if t["state"] == "shown" {
                        early.push(t["post"].clone());
                    }
                } else if t["state"] == "shown" && early.contains(&t["post"]) {
                    post = Some(t["post"].clone());
                    break;
                }
            }
            let Some(post) = post else {
                return false;
            };
            for (d, t) in threads(days).filter(|(_, t)| t["post"] == post) {
                t["receipts"] = json!([]);
                let ended = d == last && state != "shown";
                for p in t["placements"].as_array_mut().unwrap() {
                    p["confirmed"] = json!(false);
                    p["shown"] = json!(!ended);
                    p["receipts"] = json!(0);
                    p["published_ms"] = json!(at_ms - hours * 3_600_000);
                }
                if d == last {
                    t["state"] = json!(state);
                }
            }
            true
        })
    };
    // A member's reply that Bob's node stored as it came, early enough
    // to be judged: it comes and waits instead, and a later line of a
    // round's own becomes a round's second look at it, with `came_as`
    // as what became of it. With `late` none, that is the next such
    // line, three minutes on. With `late`, it is the first one more than
    // that long after the reply came, at that line's own time.
    let retried = |dir: &Path, came_as: Value, late: Option<i64>| {
        let records = lines(&dir.join("records.jsonl"));
        let founding: Vec<Value> = nodes(dir)
            .into_iter()
            .filter(|n| n["role"] != "newcomer" && n["role"] != "visitor")
            .map(|n| n["identity"].clone())
            .collect();
        change_lines(dir, "nodes/film-bob/events.jsonl", |events| {
            let end = events.last().unwrap()["event"]["Stopped"]["at_ms"]
                .as_i64()
                .unwrap();
            let Some(at) = events.iter().position(|e| {
                let came = &e["event"]["Came"];
                came["kind"] == "reply"
                    && came["came_as"].get("Stored").is_some()
                    && founding.contains(&came["author"])
                    && came["at_ms"].as_i64().unwrap() < end - 6 * 3_600_000
                    && records.iter().any(|r| r["id"] == came["id"])
            }) else {
                return false;
            };
            let came_at = events[at]["event"]["Came"]["at_ms"].as_i64().unwrap();
            let Some(round) = events[at..].iter().position(|e| {
                let walked = &e["event"]["Walked"];
                walked.is_object()
                    && late.is_none_or(|ms| walked["at_ms"].as_i64().unwrap() > came_at + ms)
            }) else {
                return false;
            };
            let looked = match late {
                Some(_) => events[at + round]["event"]["Walked"]["at_ms"]
                    .as_i64()
                    .unwrap(),
                None => came_at + 180_000,
            };
            events[at]["event"]["Came"]["came_as"] = json!("Waiting");
            let came = events[at]["event"]["Came"].clone();
            events[at + round]["event"] = json!({ "Retried": {
                "id": came["id"], "community": came["community"], "kind": came["kind"],
                "author": came["author"], "from": came["peer"], "arrived_ms": came_at,
                "came_as": came_as, "at_ms": looked,
            }});
            true
        })
    };
    vec![
        (
            "a deleted reply's words shown",
            // And the other nodes, which know the same delete, don't.
            &["deleted_not_shown", "agreement_replies"],
            Box::new(move |dir| flag(dir, DELETED, 0, SHOWN | TEXT, 0)),
        ),
        (
            "one node puts a reply under another parent",
            &["agreement_replies"],
            Box::new(move |dir| flag(dir, LIVE | SHOWN, DELETED | MOVED, MOVED, 0)),
        ),
        (
            "one node shows a reply without its words",
            &["agreement_replies"],
            Box::new(move |dir| flag(dir, LIVE | SHOWN | TEXT, DELETED, 0, TEXT)),
        ),
        (
            "a placement confirmed with no receipt held",
            &["confirmed_needs_two"],
            Box::new(|dir| {
                change_lines(dir, KIM, |days| {
                    // The first line that says so: a node that has said
                    // so goes on, whatever it lets go later.
                    let found = threads(days).find(|(_, t)| {
                        t["placements"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|p| p["confirmed"] == true)
                    });
                    found.is_some_and(|(_, t)| {
                        t["receipts"] = json!([]);
                        true
                    })
                })
            }),
        ),
        (
            "a placement confirmed whose receipts the node's notes say left it",
            // No mark misses: a node goes on calling a placement
            // confirmed after it lets receipts go, and with a line a
            // day the first line that says so can come after they went.
            &[],
            Box::new(|dir| {
                let mut left = Vec::new();
                change_lines(dir, KIM, |days| {
                    let found = threads(days).find(|(_, t)| {
                        t["placements"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|p| p["confirmed"] == true)
                    });
                    found.is_some_and(|(_, t)| {
                        left = t["receipts"].as_array().unwrap().clone();
                        t["receipts"] = json!([]);
                        true
                    })
                });
                let records = lines(&dir.join("records.jsonl"));
                change_lines(dir, "nodes/film-kim/gone.jsonl", |gone| {
                    for n in &left {
                        let r = records.iter().find(|r| &r["n"] == n).unwrap();
                        gone.push(json!({
                            "community": r["community"], "kind": "receipt", "id": r["id"],
                            "author": r["author"], "why": "fit", "count": 1,
                            "bytes": r["bytes"], "at_ms": 0,
                        }));
                    }
                    !left.is_empty()
                })
            }),
        ),
        (
            // It goes on showing the post past its 72 hours, which a node
            // that never held two receipts for it may not.
            "one node doesn't call a placement confirmed that others with its receipts do",
            &["agreement_placements", "says_confirmed", "unconfirmed_ends"],
            Box::new(|dir| {
                change_lines(dir, KIM, |days| {
                    // The first thread it ever called confirmed, on every
                    // line: it never says so.
                    let Some(post) = threads(days)
                        .find(|(_, t)| {
                            t["placements"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|p| p["confirmed"] == true)
                        })
                        .map(|(_, t)| t["post"].clone())
                    else {
                        return false;
                    };
                    for (_, t) in threads(days).filter(|(_, t)| t["post"] == post) {
                        for p in t["placements"].as_array_mut().unwrap() {
                            p["confirmed"] = json!(false);
                        }
                    }
                    true
                })
            }),
        ),
        (
            "a member's reply let go for a newcomer's past the newcomers' tenth, and nothing said of its thread",
            &["members_not_let_go_for_newcomers", "says_part_unkept"],
            Box::new(|dir| plant_gone(dir, "newcomers_past")),
        ),
        (
            // Inside their tenth a newcomer's reply takes room as a
            // member's does (6.0d): only the thread's silence is a fault.
            "a member's reply let go for a newcomer's inside the tenth, and nothing said of its thread",
            &["+members_not_let_go_for_newcomers", "says_part_unkept"],
            Box::new(|dir| plant_gone(dir, "newcomers")),
        ),
        (
            // The node had let the reply go; it holds the tombstone and
            // not the reply, and the delete has reached it.
            "a delete that reached a node as a tombstone, the reply let go there before",
            &[
                "+delivery_delete_hour",
                "+delivery_delete_day",
                "?credited_work_verified",
            ],
            Box::new(|dir| plant_tombstone(dir, true)),
        ),
        (
            "a delete a node passed by and kept no tombstone from",
            &[
                "delivery_delete_hour",
                "delivery_delete_day",
                "?credited_work_verified",
            ],
            Box::new(|dir| plant_tombstone(dir, false)),
        ),
        (
            // Its author had taken it back: the node keeps a tombstone
            // and no entry, and owes no word of it once the tombstone
            // has gone for room too. Seen once in a little-room world,
            // where the judge counted such a reply as one the node
            // should have said was missing.
            "a reply let go after its author took it back, and its tombstone gone since",
            // It went as the community was fitted to its room, which is
            // a member's reply going for no newcomer's.
            &["+says_part_unkept", "+members_not_let_go_for_newcomers"],
            Box::new(|dir| plant_taken_back(dir, true)),
        ),
        (
            "a reply let go as taken back by its author, who signed no delete of it",
            &["says_part_unkept", "+members_not_let_go_for_newcomers"],
            Box::new(|dir| plant_taken_back(dir, false)),
        ),
        (
            "copies of files let go for a newcomer's reply past the newcomers' tenth",
            &["files_not_let_go_for_newcomers"],
            Box::new(|dir| plant_copies_gone(dir, "newcomers_past")),
        ),
        (
            // Inside their tenth a newcomer's reply takes room as a
            // member's does, from files too.
            "copies of files let go for a newcomer's reply inside the tenth",
            &["+files_not_let_go_for_newcomers"],
            Box::new(|dir| plant_copies_gone(dir, "newcomers")),
        ),
        (
            // Its receipts are there and dated a day late: nobody
            // witnessed it in time, though the members' nodes held it.
            // Judged on who could have witnessed it, that is a miss; and
            // the nodes that call it confirmed do so on no witness.
            "a placement the members' nodes held and nobody witnessed in time",
            &["delivery_confirmed", "confirmed_needs_two"],
            Box::new(|dir| {
                let harness = lines(&dir.join("harness.jsonl"));
                let deleted: Vec<Value> = harness
                    .iter()
                    .filter_map(|d| d.get("deleted_post").map(|d| d["post"].clone()))
                    .collect();
                // A post with a file is left alone: its file's mark
                // leaves an unconfirmed placement to this one.
                let with_file: Vec<Value> = harness
                    .iter()
                    .filter_map(|d| d.get("wrote"))
                    .filter(|w| w.get("blobs").is_some())
                    .map(|w| w["post"].clone())
                    .collect();
                change_lines(dir, "records.jsonl", |records| {
                    let withdrawn: Vec<Value> = records
                        .iter()
                        .filter(|r| r["kind"] == "placement_withdrawal")
                        .map(|r| r["names"].clone())
                        .collect();
                    // The first placement its author left alone.
                    let Some(placement) = records
                        .iter()
                        .filter(|r| {
                            r["kind"] == "placement"
                                && !withdrawn.contains(&r["id"])
                                && !deleted.contains(&r["names"])
                                && !with_file.contains(&r["names"])
                        })
                        .min_by_key(|r| r["published_ms"].as_i64())
                        .cloned()
                    else {
                        return false;
                    };
                    let late = placement["published_ms"].as_i64().unwrap() + 25 * 3_600_000;
                    let mut changed = false;
                    for r in records
                        .iter_mut()
                        .filter(|r| r["kind"] == "receipt" && r["names"] == placement["id"])
                    {
                        r["published_ms"] = json!(late);
                        changed = true;
                    }
                    changed
                })
            }),
        ),
        (
            "a post's file that reached one node seven hours late",
            &["delivery_file", "?credited_work_verified"],
            Box::new(|dir| {
                let posts = file_posts(dir);
                // A founding member who wrote none of them: her node was
                // there for each.
                let who = nodes(dir)
                    .into_iter()
                    .find(|n| {
                        n["role"] == "member" && !posts.iter().any(|(by, _)| *by == n["name"])
                    })
                    .unwrap();
                let file = format!(
                    "nodes/{}/events.jsonl",
                    who["name"].as_str().unwrap().to_lowercase()
                );
                change_lines(dir, &file, |events| {
                    let mut changed = false;
                    for e in events.iter_mut() {
                        let Some(done) = e["event"].get_mut("FileDone") else {
                            continue;
                        };
                        if posts.iter().any(|(_, blobs)| blobs.contains(&done["blob"])) {
                            let at = done["at_ms"].as_i64().unwrap();
                            done["at_ms"] = json!(at + 7 * 3_600_000);
                            changed = true;
                        }
                    }
                    changed
                })
            }),
        ),
        (
            "a closure dated before replies a node keeps",
            &["closed_none_kept", "delivery_closure"],
            Box::new(|dir| {
                change_lines(dir, "records.jsonl", |records| {
                    let Some(thread) = records
                        .iter()
                        .find(|r| r["kind"] == "thread_closure")
                        .map(|r| r["thread"].clone())
                    else {
                        return false;
                    };
                    let first = records
                        .iter()
                        .filter(|r| r["kind"] == "reply" && r["thread"] == thread)
                        .filter_map(|r| r["published_ms"].as_i64())
                        .min();
                    let Some(first) = first else { return false };
                    for r in records.iter_mut().filter(|r| r["kind"] == "thread_closure") {
                        r["published_ms"] = json!(first - 1);
                    }
                    true
                })
            }),
        ),
        (
            "a reply held one day and gone the next, with nothing said",
            &["left_for_a_reason"],
            Box::new(|dir| {
                change_lines(dir, KIM, |days| {
                    // A thread with a line on the first day and on the
                    // last, and a reply live on both.
                    let last = days.len() - 1;
                    let mut early: Vec<(Value, Vec<u64>)> = Vec::new();
                    for (d, t) in threads(days) {
                        let live: Vec<u64> = t["replies"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter(|r| r[1].as_u64().unwrap() & LIVE != 0)
                            .map(|r| r[0].as_u64().unwrap())
                            .collect();
                        if d < last {
                            early.push((t["post"].clone(), live));
                            continue;
                        }
                        let Some((_, before)) = early.iter().find(|(post, _)| *post == t["post"])
                        else {
                            continue;
                        };
                        let replies = t["replies"].as_array_mut().unwrap();
                        let Some(at) = replies.iter().position(|r| {
                            r[1].as_u64().unwrap() & LIVE != 0
                                && before.contains(&r[0].as_u64().unwrap())
                        }) else {
                            continue;
                        };
                        replies.remove(at);
                        return true;
                    }
                    false
                })
            }),
        ),
        (
            "a post shown one day and not the next, with no withdrawal",
            &["stays_shown"],
            Box::new(|dir| {
                change_lines(dir, KIM, |days| {
                    let last = days.len() - 1;
                    let mut early: Vec<Value> = Vec::new();
                    for (d, t) in threads(days) {
                        if d < last {
                            // Confirmed there: one never confirmed may
                            // stop being shown, at its 72 hours.
                            let confirmed = t["placements"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|p| p["confirmed"] == true);
                            if t["state"] == "shown" && confirmed {
                                early.push(t["post"].clone());
                            }
                        } else if t["state"] == "shown" && early.contains(&t["post"]) {
                            t["state"] = json!("not_shown");
                            return true;
                        }
                    }
                    false
                })
            }),
        ),
        (
            // The node's log has its two receipts all the same, so it also
            // never says what it should: in each of these three.
            "a post never confirmed on a node stops being shown a day after its placement",
            &["unconfirmed_ends", "says_confirmed"],
            Box::new(move |dir| unconfirmed(dir, "not_shown", 24)),
        ),
        (
            // The rule (ADR 0049, 6.1): judged, and it holds.
            "a post never confirmed on a node stops being shown after its 72 hours",
            &["+unconfirmed_ends", "says_confirmed"],
            Box::new(move |dir| unconfirmed(dir, "not_shown", 73)),
        ),
        (
            "a post never confirmed on a node is still shown 80 hours after its placement",
            &["unconfirmed_ends", "says_confirmed"],
            Box::new(move |dir| unconfirmed(dir, "shown", 80)),
        ),
        (
            "a reply in words with no basis",
            &["words_need_standing", "?credited_work_verified"],
            Box::new(|dir| {
                let wrote: Vec<Value> = lines(&dir.join("harness.jsonl"))
                    .into_iter()
                    .filter(|d| d["replied"]["words"] == true)
                    .map(|d| d["replied"]["reply"].clone())
                    .collect();
                change_lines(dir, "records.jsonl", |records| {
                    let found = records.iter_mut().rev().find(|r| wrote.contains(&r["id"]));
                    found.is_some_and(|r| {
                        r["no_basis"] = json!(true);
                        r["founding"] = json!(false);
                        true
                    })
                })
            }),
        ),
        (
            "a line missing from a node's event log",
            &["log_whole"],
            Box::new(|dir| {
                change_lines(dir, "nodes/film-bob/events.jsonl", |events| {
                    // A round's own line: nothing else is read from it.
                    let at = events
                        .iter()
                        .position(|e| e["event"].get("Walked").is_some());
                    at.is_some_and(|at| {
                        events.remove(at);
                        true
                    })
                })
            }),
        ),
        (
            // A retry that waits on is a reply that waits: what became
            // of it is still owed, and nothing says.
            "a reply a round looked at again and left waiting, to the run's end",
            &[
                "offered_is_taken",
                "delivery_member_reply",
                "?credited_work_verified",
            ],
            Box::new(move |dir| retried(dir, json!("Waiting"), None)),
        ),
        (
            // No mark misses: the round's line says what became of it.
            "a reply that waited and a round stored",
            &["?credited_work_verified"],
            Box::new(move |dir| retried(dir, json!({ "Stored": { "woke": 0 } }), None)),
        ),
        (
            // Stored in the end isn't stored in time: past the 20
            // minutes a reply waits and two rounds, with nothing logged
            // by then to say why. It reached Bob's node inside the hour
            // all the same, so the delivery mark is met.
            "a reply that waited and a round stored only after its 20 minutes and two rounds",
            &["offered_is_taken", "?credited_work_verified"],
            Box::new(move |dir| {
                retried(dir, json!({ "Stored": { "woke": 0 } }), Some(27 * 60_000))
            }),
        ),
        (
            // The record it came as is one nobody registered.
            "a reply asked for that never came",
            &[
                "offered_is_taken",
                "delivery_member_reply",
                "register_whole",
                "?credited_work_verified",
            ],
            Box::new(|dir| {
                let records = lines(&dir.join("records.jsonl"));
                let founding: Vec<Value> = nodes(dir)
                    .into_iter()
                    .filter(|n| n["role"] != "newcomer" && n["role"] != "visitor")
                    .map(|n| n["identity"].clone())
                    .collect();
                change_lines(dir, "nodes/film-bob/events.jsonl", |events| {
                    // A member's reply that came once, early enough to be
                    // judged: it comes as another record instead.
                    let end = events.last().unwrap()["event"]["Stopped"]["at_ms"]
                        .as_i64()
                        .unwrap();
                    let found = events.iter_mut().find(|e| {
                        let came = &e["event"]["Came"];
                        came["kind"] == "reply"
                            && came["came_as"].get("Stored").is_some()
                            && founding.contains(&came["author"])
                            && came["at_ms"].as_i64().unwrap() < end - 6 * 3_600_000
                            && records.iter().any(|r| r["id"] == came["id"])
                    });
                    found.is_some_and(|e| {
                        e["event"]["Came"]["id"] = json!("00".repeat(32));
                        true
                    })
                })
            }),
        ),
        (
            "a reply that reached one node two hours late",
            &["delivery_member_reply", "?credited_work_verified"],
            Box::new(|dir| {
                let founding: Vec<Value> = nodes(dir)
                    .into_iter()
                    .filter(|n| n["role"] != "newcomer" && n["role"] != "visitor")
                    .map(|n| n["identity"].clone())
                    .collect();
                change_lines(dir, "nodes/film-bob/events.jsonl", |events| {
                    let end = events.last().unwrap()["event"]["Stopped"]["at_ms"]
                        .as_i64()
                        .unwrap();
                    let found = events.iter_mut().find(|e| {
                        let came = &e["event"]["Came"];
                        came["kind"] == "reply"
                            && came["came_as"].get("Stored").is_some()
                            && founding.contains(&came["author"])
                            && came["at_ms"].as_i64().unwrap() < end - 6 * 3_600_000
                    });
                    found.is_some_and(|e| {
                        let at = e["event"]["Came"]["at_ms"].as_i64().unwrap();
                        e["event"]["Came"]["at_ms"] = json!(at + 2 * 3_600_000);
                        true
                    })
                })
            }),
        ),
        (
            "a day credited from an endpoint the node asked nothing of",
            &["credited_work_verified"],
            Box::new(|dir| plant_credit(dir, "endpoint", "media")),
        ),
        (
            "a day credited to an identity no assignment named",
            &["credited_work_verified"],
            Box::new(|dir| plant_credit(dir, "subject", "identity")),
        ),
        (
            "a day credited on vouchers that no walk had found valid",
            &["credited_work_verified"],
            Box::new(|dir| plant_unshown(dir, "membership_voucher")),
        ),
        (
            "a day credited on receipts whose signers nothing shows members",
            &["credited_work_verified"],
            Box::new(|dir| plant_unshown(dir, "receipt")),
        ),
        (
            "a visitor's node with rows in community tables",
            &["visitors_hold_nothing"],
            Box::new(|dir| {
                change_lines(dir, "nodes/lee-1/days.jsonl", |days| {
                    days[0]["community_rows"] = json!(3);
                    true
                })
            }),
        ),
        (
            "a node behind for an hour",
            &["never_behind"],
            Box::new(|dir| {
                change_lines(dir, "nodes/film-bob/hours.jsonl", |hours| {
                    hours[5]["communities"][0]["behind"] = json!(true);
                    // And before its last round: it has had a round to
                    // try its room in.
                    hours[5]["communities"][0]["behind_before"] = json!(true);
                    true
                })
            }),
        ),
        (
            "a placement by the Writer who resigned, dated after",
            &["resigned_writer"],
            Box::new(|dir| {
                let harness = lines(&dir.join("harness.jsonl"));
                let resigned = harness
                    .iter()
                    .find_map(|d| d.get("resigned"))
                    .unwrap()
                    .clone();
                let who = nodes(dir)
                    .into_iter()
                    .find(|n| n["name"] == resigned["node"])
                    .unwrap();
                change_lines(dir, "records.jsonl", |records| {
                    let found = records
                        .iter_mut()
                        .rev()
                        .find(|r| r["kind"] == "placement" && r["author"] == who["identity"]);
                    found.is_some_and(|r| {
                        r["published_ms"] = json!(resigned["at_ms"].as_i64().unwrap() + 60_000);
                        true
                    })
                })
            }),
        ),
    ]
}
