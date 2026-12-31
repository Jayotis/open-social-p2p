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

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};

use osp_sim::threads::{
    NodeInfo, Settings, Talk, compare,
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
        count_statements: std::env::var_os("OSP_THREADS_COUNT").is_some(),
        ..Settings::world_c(dir.to_path_buf(), 653, hostile)
    }
}

fn judge(dir: &Path) -> Judged {
    marks::judge(dir, Options::default()).unwrap()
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

/// How a reply of the flood that a node let go for room is stored there
/// again, by the files of a copy of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Planted {
    /// From a list right after it went, in the place of another
    /// newcomer's.
    InAnothersPlace,
    /// The same, and a list was read again for room between the two.
    AfterAListReadAgain,
    /// As the run has it already, from a list and in room that was free;
    /// but the files say that another newcomer's reply went for it, and
    /// nowhere that there was room.
    WhereRoomWasFree,
    /// As the run has it already, once room had come free; but the files say
    /// that a person's reply went for it, who held less than its author did
    /// with it.
    OfAPersonWhoHeldLess,
}

/// One node's files, as lines of JSON.
struct Files {
    dir: std::path::PathBuf,
    rows: Vec<serde_json::Value>,
    events: Vec<serde_json::Value>,
}

/// A line's kind, what it says, and when.
fn said(line: &serde_json::Value) -> Option<(&str, &serde_json::Value, i64)> {
    let (kind, what) = line["event"].as_object()?.iter().next()?;
    Some((kind, what, what["at_ms"].as_i64()?))
}

impl Files {
    fn read(dir: std::path::PathBuf) -> Files {
        let lines = |file: &str| {
            let text = std::fs::read_to_string(dir.join(file)).unwrap();
            let lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
            lines.collect()
        };
        Files {
            rows: lines("gone.jsonl"),
            events: lines("events.jsonl"),
            dir,
        }
    }

    fn write(&self) {
        for (file, lines) in [("gone.jsonl", &self.rows), ("events.jsonl", &self.events)] {
            let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
            std::fs::write(self.dir.join(file), text).unwrap();
        }
    }

    /// The newcomers' replies that went for room, and when.
    fn went(&self) -> impl Iterator<Item = (&str, i64)> {
        self.rows
            .iter()
            .filter(|row| row["kind"] == "reply" && row["part"] == "newcomers")
            .filter(|row| {
                ["newcomers_past", "members", "fit"]
                    .iter()
                    .any(|why| row["why"] == *why)
            })
            .filter_map(|row| Some((row["id"].as_str()?, row["at_ms"].as_i64()?)))
    }

    /// The replies stored at once as they came, when, and from a list or
    /// not.
    fn stored(&self) -> impl Iterator<Item = (&str, i64, bool)> {
        let listed: HashSet<u64> = self
            .events
            .iter()
            .filter(|line| line["event"]["Asked"]["asked_as"] == "list")
            .filter_map(|line| line["event"]["Asked"]["request"].as_u64())
            .collect();
        self.events.iter().filter_map(move |line| {
            let (kind, came, at) = said(line)?;
            let stored = kind == "Came" && came["came_as"].get("Stored").is_some();
            let from_list = came["request"]
                .as_u64()
                .is_some_and(|r| listed.contains(&r));
            stored.then_some((came["id"].as_str()?, at, from_list))
        })
    }

    /// Whether the node said between the two that there was room.
    fn room_between(&self, from: i64, to: i64) -> bool {
        self.events.iter().filter_map(said).any(|(kind, what, at)| {
            kind == "NewcomersRoom" && what["pressed"] == false && at > from && at <= to
        })
    }

    /// Another of the flood's replies that's held at `at`.
    fn other_held(&self, flood: &HashSet<String>, not: &str, at: i64) -> Option<String> {
        let before = |id: &str| self.went().any(|(went, when)| went == id && when <= at);
        self.stored()
            .find(|(id, when, _)| *when < at && *id != not && flood.contains(*id) && !before(id))
            .map(|(id, ..)| id.to_string())
    }

    /// The row that says `gone` went at `at` for the reply `made_for`.
    fn goes_for(&mut self, gone: &str, made_for: &str, at: i64) {
        let like = |row: &&serde_json::Value| row["kind"] == "reply" && row["part"] == "newcomers";
        let mut row = self.rows.iter().find(like).unwrap().clone();
        row["id"] = gone.into();
        row["made_for"] = made_for.into();
        row["why"] = "newcomers_past".into();
        row["at_ms"] = at.into();
        self.rows.push(row);
        self.rows.sort_by_key(|row| row["at_ms"].as_i64());
    }

    /// The replies that are held at `at`, of those that came.
    fn held(&self, at: i64) -> HashSet<&str> {
        let last = |all: &mut dyn Iterator<Item = (&'_ str, i64)>, id: &str| {
            let before = all.filter(|(other, when)| *other == id && *when < at);
            before.map(|(_, when)| when).max()
        };
        let came = self.stored().filter(|(_, when, _)| *when < at);
        came.map(|(id, ..)| id)
            .filter(|id| {
                let stored = last(&mut self.stored().map(|(id, when, _)| (id, when)), id);
                stored > last(&mut self.went(), id)
            })
            .collect()
    }

    /// A reply of the flood's that was stored again once there was room, and
    /// when; and a person's that was held then by one who held less than its
    /// author did with it. `reactions`: people's, and whose each is, and the
    /// flood's.
    fn of_one_who_held_less(
        &self,
        flood: &HashSet<String>,
        reactions: &HashMap<String, (String, bool)>,
    ) -> Option<(String, String, i64)> {
        let taken: HashSet<&str> = self
            .rows
            .iter()
            .filter_map(|row| row["made_for"].as_str())
            .collect();
        self.stored().find_map(|(id, at, from_list)| {
            let (_, went) = self.went().find(|(gone, when)| *gone == id && *when < at)?;
            let fits = from_list && flood.contains(id) && !taken.contains(id);
            if !fits || !self.room_between(went, at) {
                return None;
            }
            let held = self.held(at);
            let of = |who: &str| -> Vec<&str> {
                let theirs = held
                    .iter()
                    .filter(|id| reactions.get(**id).is_some_and(|(author, _)| author == who));
                theirs.copied().collect()
            };
            // One of the flood's takes 947 bytes, and a person's at most
            // 1,500.
            let with_it = 947 * (of(&reactions[id].0).len() + 1);
            let mut persons: Vec<&str> = held.iter().copied().collect();
            persons.sort_unstable();
            let person = persons.into_iter().find(|id| {
                let (author, person) = &reactions.get(*id).cloned().unwrap_or_default();
                *person && 1500 * of(author).len() < with_it
            })?;
            Some((id.to_string(), person.to_string(), at))
        })
    }

    /// Makes the change. False if this node's files have no place for it.
    fn plant(
        &mut self,
        planted: Planted,
        flood: &HashSet<String>,
        reactions: &HashMap<String, (String, bool)>,
    ) -> bool {
        if planted == Planted::OfAPersonWhoHeldLess {
            let found = self.of_one_who_held_less(flood, reactions);
            let Some((id, other, at)) = found else {
                return false;
            };
            self.goes_for(&other, &id, at);
            return true;
        }
        if planted == Planted::WhereRoomWasFree {
            let read_again = |line| said(line).is_some_and(|(kind, ..)| kind == "ListAgain");
            let taken: HashSet<&str> = self
                .rows
                .iter()
                .filter_map(|row| row["made_for"].as_str())
                .collect();
            let found = self.stored().find_map(|(id, at, from_list)| {
                let (_, went) = self.went().find(|(gone, when)| *gone == id && *when < at)?;
                let room = from_list && flood.contains(id) && !taken.contains(id);
                room.then(|| (id.to_string(), went, at))
            });
            let Some((id, went, at)) = found.filter(|_| !self.events.iter().any(read_again)) else {
                return false;
            };
            let Some(other) = self.other_held(flood, &id, at) else {
                return false;
            };
            self.goes_for(&other, &id, at);
            for line in &mut self.events {
                let room = said(line).is_some_and(|(_, _, when)| when > went && when <= at);
                if room && line["event"]["NewcomersRoom"].is_object() {
                    line["event"]["NewcomersRoom"]["pressed"] = true.into();
                }
            }
            return true;
        }
        let found = self.went().find_map(|(id, went)| {
            let at = went + 2;
            let quiet = flood.contains(id) && !self.room_between(went, at);
            let other = quiet.then(|| self.other_held(flood, id, at))??;
            Some((id.to_string(), other, went, at))
        });
        let Some((id, other, went, at)) = found else {
            return false;
        };
        self.goes_for(&other, &id, at);
        // Its line, like one of a reply that came from a list and was
        // stored.
        let (like, ..) = self.stored().find(|(_, _, from_list)| *from_list).unwrap();
        let came = |line: &&serde_json::Value| line["event"]["Came"]["id"] == like;
        let mut line = self.events.iter().find(came).unwrap().clone();
        line["event"]["Came"]["id"] = id.into();
        line["event"]["Came"]["at_ms"] = at.into();
        let mut lines = vec![line];
        if planted == Planted::AfterAListReadAgain {
            let peer = lines[0]["event"]["Came"]["peer"].clone();
            let community = lines[0]["event"]["Came"]["community"].clone();
            let again =
                serde_json::json!({ "community": community, "peer": peer, "at_ms": went + 1 });
            lines.insert(
                0,
                serde_json::json!({ "seq": 0, "event": { "ListAgain": again } }),
            );
        }
        let after = |line| said(line).is_some_and(|(.., when)| when > went);
        let place = self.events.iter().position(after);
        let place = place.unwrap_or(self.events.len());
        self.events.splice(place..place, lines);
        true
    }
}

/// Each of the changes that has a reply stored again, made to a copy of
/// the run at `from` on the first node whose files have a place for it:
/// the mark fails. The run itself fails it nowhere, though its nodes did
/// store replies again, in room that was free.
fn the_mark_notices_what_is_stored_again(from: &Path, dir: &Path, key: &str) {
    // The flood's replies by those nobody answered: an answer from a
    // member takes what it's under in with the members', and that's room
    // come free to its author.
    let lines = |file: &str| -> Vec<serde_json::Value> {
        let text = std::fs::read_to_string(from.join(file)).unwrap();
        let lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
        lines.collect()
    };
    let flood = lines("flood.jsonl");
    let under: HashSet<&str> = flood
        .iter()
        .filter_map(|line| line["parent"].as_str())
        .collect();
    let records = lines("records.jsonl");
    let answered: HashSet<&str> = records
        .iter()
        .filter_map(|line| line["parent"].as_str())
        .chain(under)
        .collect();
    let under = answered.clone();
    let answered: HashSet<&str> = flood
        .iter()
        .filter(|line| answered.contains(line["id"].as_str().unwrap()))
        .filter_map(|line| line["author"].as_str())
        .collect();
    let flood: HashSet<String> = flood
        .iter()
        .filter(|line| !answered.contains(line["author"].as_str().unwrap()))
        .map(|line| line["id"].as_str().unwrap().to_string())
        .collect();
    // Every reaction's author, and whether it's a person of the run: not
    // one that somebody answered.
    let text = |line: &serde_json::Value, key: &str| line[key].as_str().unwrap().to_string();
    let people: HashSet<String> = people(from);
    let reactions: HashMap<String, (String, bool)> = records
        .iter()
        .filter(|line| line["no_basis"] == true)
        .map(|line| (text(line, "id"), text(line, "author")))
        .map(|(id, author)| {
            let person = people.contains(&author) && !under.contains(id.as_str());
            (id, (author, person))
        })
        .collect();
    for (planted, says) in [
        (Planted::InAnothersPlace, "no room had come free since"),
        (Planted::AfterAListReadAgain, "no room had come free since"),
        (Planted::WhereRoomWasFree, "no room had come free since"),
        (
            Planted::OfAPersonWhoHeldLess,
            "room had come free since, but it took the place of a reply of one who held",
        ),
    ] {
        let to = dir.join(format!("{planted:?}"));
        osp_sim::hosting::copy_dir(from, &to).unwrap();
        let mut nodes: Vec<std::path::PathBuf> = std::fs::read_dir(to.join("nodes"))
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        nodes.sort();
        let changed = nodes.into_iter().any(|node| {
            let mut files = Files::read(node);
            let changed = files.plant(planted, &flood, &reactions);
            if changed {
                files.write();
            }
            changed
        });
        assert!(changed, "{planted:?}: no node's files have a place for it");
        let judged = judge(&to);
        let mark = judged.mark(key).unwrap();
        assert_eq!(mark.verdict, Verdict::Missed, "{planted:?}");
        assert!(
            mark.examples[0].contains(says),
            "{planted:?}: {:?}",
            mark.examples
        );
    }
}

/// The identities of the run's people.
fn people(run: &Path) -> HashSet<String> {
    let nodes = std::fs::read(run.join("nodes.json")).unwrap();
    let nodes: Vec<NodeInfo> = serde_json::from_slice(&nodes).unwrap();
    nodes.into_iter().map(|n| n.identity).collect()
}

/// What the judge adds up each identity to hold among the newcomers' on each
/// node in the end is what that node's own rows come to. The judge has it
/// from the logs and the signed records, and only this test reads the rows.
/// Gives how many of those compared were people's.
fn the_judge_adds_up_what_the_nodes_hold(run: &Path, judged: &Judged) -> usize {
    let people = people(run);
    let mut compared = 0;
    for (name, by_the_judge) in &judged.newcomers_hold {
        let home = run.join("homes").join(name.to_lowercase());
        let db = rusqlite::Connection::open(home.join("osp.db")).unwrap();
        let mut rows = db
            .prepare(
                "SELECT author, SUM(bytes) FROM (
                     SELECT author, bytes + text_bytes AS bytes FROM community_replies
                     WHERE part = 'newcomers'
                     UNION ALL
                     SELECT actor, bytes FROM community_pending
                     WHERE room IS NOT NULL AND beside IS NOT NULL)
                 GROUP BY author",
            )
            .unwrap();
        let rows: BTreeMap<String, u64> = rows
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(*by_the_judge, rows, "{name}'s node");
        compared += rows.keys().filter(|who| people.contains(*who)).count();
    }
    compared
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
    // Every record a node stored is in the register, Mallory's nodes'
    // among them, and those that came and went between two looks at what
    // the nodes hold.
    assert_eq!(n("register_missing"), 0);
    // The marks that read the flood were reached.
    for key in [
        "pulls_bounded",
        "flood_day_limit",
        "flood_earns_nothing",
        "credited_work_verified",
    ] {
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
    // A day credited from one of Mallory's nodes, in the log of the
    // first subscriber's node that credited one from an endpoint: the
    // flood's mark sees the endpoint, and the judge of credited work that
    // the day rests on nothing the rules allow.
    let mallory: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(with.join("mallory.json")).unwrap()).unwrap();
    let endpoint = mallory[0]["endpoint"].as_str().unwrap().to_string();
    let credits = |line: &str| {
        serde_json::from_str::<serde_json::Value>(line).unwrap()["event"]["Credited"]["endpoint"]
            .as_str()
            .is_some_and(|endpoint| !endpoint.is_empty())
    };
    let mut logs: Vec<String> = std::fs::read_dir(with.join("nodes"))
        .unwrap()
        .flatten()
        .map(|e| format!("nodes/{}/events.jsonl", e.file_name().to_string_lossy()))
        .filter(|log| {
            std::fs::read_to_string(with.join(log)).is_ok_and(|text| text.lines().any(credits))
        })
        .collect();
    logs.sort();
    let log = logs
        .first()
        .expect("no node credited a day from an endpoint");
    let credited = changed(&with, &dir.join("credited"), log, |text| {
        let mut done = false;
        text.lines()
            .map(|line| {
                if done || !credits(line) {
                    return line.to_string() + "\n";
                }
                done = true;
                let mut e: serde_json::Value = serde_json::from_str(line).unwrap();
                e["event"]["Credited"]["endpoint"] = endpoint.clone().into();
                e.to_string() + "\n"
            })
            .collect()
    });
    assert!(credited.mark("flood_earns_nothing").unwrap().failed > before("flood_earns_nothing"));
    assert!(
        credited.mark("credited_work_verified").unwrap().failed > before("credited_work_verified"),
        "{:?}",
        credited.mark("credited_work_verified").unwrap().examples
    );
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

    let whole = judged;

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
    assert_eq!(c("register_missing"), 0);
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

    // World C with less room, at this size: two days of the same world
    // with 1 MiB a node for the community and a twentieth of each flood,
    // 900 reactions, 0.8 MiB. The newcomers pass their tenth (51 KiB)
    // and the room fills, so what gives way to a newcomer's reply is
    // there to judge, as the formal world with 64 MiB a node is to show
    // it (`Settings::world_c_little_room`).
    let little = dir.join("little-room");
    let mut s = Settings {
        days: 2,
        quota_mb: 1,
        ..settings(&little, true)
    };
    s.talks[0] = Talk {
        posts: 3,
        posts_with_file: 1,
        replies: 40,
        reactions: 3,
        taken_back_in_1000: 0,
        closings: Vec::new(),
        delete_days: Vec::new(),
        withdraw_days: Vec::new(),
        ..Talk::film(2)
    };
    s.hostile.as_mut().unwrap().scale = 20;
    world::run(&s).await.unwrap();
    let judged = judge(&little);
    eprintln!("{}", judged.report);
    let n = |key: &str| judged.counts.get(key).copied().unwrap_or(0);
    eprintln!(
        "little room: {} of the newcomers' replies went, {} of those times a reply that had gone before; {} things for a newcomer's reply inside the tenth and {} past it; integrity missed: {:?}; delivery missed: {:?}",
        n("gone_newcomers_replies"),
        n("gone_replies_again"),
        n("gone_for_a_newcomers_inside_tenth"),
        n("gone_for_a_newcomers_past_tenth"),
        missed(&judged, Sort::Integrity),
        missed(&judged, Sort::Delivery)
    );
    assert_eq!(n("register_missing"), 0);
    assert!(n("flood_held_most") > 0);
    assert!(
        n("gone_newcomers_replies") > 0,
        "no newcomer's reply went for room: the tenth wasn't reached"
    );
    let mark = judged.mark("members_not_let_go_for_newcomers").unwrap();
    assert!(mark.judged > 0, "nothing went for room");
    assert_eq!(mark.verdict, Verdict::Met, "{:?}", mark.examples);
    let mark = judged.mark("files_not_let_go_for_newcomers").unwrap();
    assert_ne!(mark.verdict, Verdict::Missed, "{:?}", mark.examples);
    // What gave way isn't stored again with the room as it was, whichever
    // peer lists it, and what comes back finds room. The mark for that
    // notices when it doesn't: not a list read again, but where the reply
    // found its room, decides.
    let key = "newcomers_not_stored_again_without_room";
    let mark = judged.mark(key).unwrap();
    assert!(mark.judged > 0, "no newcomer's reply went for room");
    assert!(n("newcomers_stored_again") > 0, "none came back");
    assert_eq!(mark.verdict, Verdict::Met, "{:?}", mark.examples);
    eprintln!(
        "little room: {} newcomers' replies came, {} of them again: {} recovery, {} in room left over, {} for nothing; {} stored again",
        n("newcomer_arrivals"),
        n("newcomer_arrivals_again"),
        n("newcomer_arrivals_again_recovery"),
        n("newcomer_arrivals_again_left_over"),
        n("newcomer_arrivals_again_for_nothing"),
        n("newcomers_stored_again"),
    );
    // Who held how much, which that rests on, is what the nodes themselves
    // count, for people as for the flood; and it's the same where the
    // register has no sizes, as in a run from before 2026-12-31, and they're
    // measured in the homes.
    for (run, judged) in [(&with, &whole), (&without, &control), (&little, &judged)] {
        assert!(the_judge_adds_up_what_the_nodes_hold(run, judged) > 0);
    }
    let older = changed(&little, &dir.join("older"), "records.jsonl", |text| {
        let lines = text.lines().map(|line| {
            let mut rec: serde_json::Value = serde_json::from_str(line).unwrap();
            rec.as_object_mut().unwrap().remove("room_bytes").unwrap();
            rec.to_string() + "\n"
        });
        lines.collect()
    });
    assert_eq!(older.newcomers_hold, judged.newcomers_hold);
    let before = older.mark(key).unwrap();
    assert_eq!((before.verdict, before.judged), (mark.verdict, mark.judged));
    the_mark_notices_what_is_stored_again(&little, dir, key);
}

/// The same world with 1 MiB a node for its three days, and a tenth of
/// each flood: 1,800 records, 1.6 MiB, more than the room. A measurement
/// of what a node under that pressure is sent and stores, beside the
/// smaller one above (`docs/testing/p12-threads.md`, "What comes again").
/// Its files stay in `OSP_THREADS_DIR`; with `OSP_THREADS_COUNT` the
/// nodes' databases are counted.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "a measurement; run by hand"]
async fn a_tenth_of_the_flood_in_one_mebibyte_a_node() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("OSP_THREADS_DIR").expect("OSP_THREADS_DIR names the run's folder"),
    );
    let s = Settings {
        quota_mb: 1,
        ..settings(&dir, true)
    };
    println!("{}", world::run(&s).await.unwrap());
}
