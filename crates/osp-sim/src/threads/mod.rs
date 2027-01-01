//! The worlds of community threads (ADR 0049, stage 6.5), as
//! `docs/testing/p12-threads.md` sets them out: real nodes on the
//! simulated network and the test clock, a round each 3 minutes as the
//! node's own loop does, with owners who place posts, answer, react,
//! take back, delete, withdraw, close and read, each through the request
//! the app sends. `osp-threads` runs it.
//!
//! **Every mark is judged from files**, as stage 5.6's are
//! (`crate::standing`). A run writes, under its directory:
//!
//! - `meta.json`: the world's settings, its seed and the test clock at
//!   day 0;
//! - `nodes.json`: each node's name, community, identity, endpoint, what
//!   it was in the community when it joined, and when;
//! - `harness.jsonl`: what each owner did and when (`Did`), with what
//!   couldn't be done and why;
//! - `records.jsonl`: every community record a node of the run stored,
//!   once, those that were gone again by the day's end included: its
//!   kind, author, date and what it names (`seen::Rec`). The other files
//!   name records by ID. A run made before 2026-12-30 has in it only
//!   what some node still held at a day's end;
//! - `nodes/<name>/events.jsonl`: the node's event log
//!   (`osp_node::community::Logged`), taken each hour and at shutdown:
//!   what it asked peers for and passed by, what came and what became of
//!   it, the vouchers it signed, each round;
//! - `nodes/<name>/gone.jsonl`: what left its discussions and why
//!   (`osp_node::DiscussionGone`), taken each hour and before a restart;
//! - `nodes/<name>/hours.jsonl`: each hour, the peers it lists in its
//!   community, what waits, and whether it calls the community behind;
//! - `nodes/<name>/days.jsonl`: each day's end, what it holds and shows:
//!   bytes against its room, its rounds, and each thread that changed
//!   since the last day's line, as the node shows it (`seen::ThreadSeen`);
//! - `run.jsonl`: each test day's wall time and the process's CPU and
//!   memory; `schedule.jsonl`: each round as the harness ran it;
//! - in world C, `mallory.json`: Mallory's nodes and the node behind
//!   each; `flood.jsonl`: every reaction they held, by whom, under what
//!   and whether they listed it (`hostile::FloodRec`); `mallory.jsonl`:
//!   what each asker asked of each of them in each round
//!   (`hostile::Asked`).
//!
//! `report.md` is built from these only (`marks::report`).
//!
//! - `world`: the world, its owners' acts and their schedule;
//! - `hostile`: world C's flood and the nodes that serve it;
//! - `compare`: a world beside its control;
//! - `seen`: what a node holds and shows at a day's end, and the records'
//!   register;
//! - `marks`: the marks and measures, read from a run's files;
//! - `again`: newcomers' replies that came to a node more than once.

pub mod again;
pub mod compare;
pub mod credited;
pub mod hostile;
pub mod marks;
pub mod seen;
pub mod world;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::standing::judge::Rule;

pub use crate::hosting::{DAY_MS, HOUR_MS, MINUTE_MS, ROUND_MS};

pub const ROUNDS_A_DAY: i64 = DAY_MS / ROUND_MS;
pub const ROUNDS_AN_HOUR: i64 = HOUR_MS / ROUND_MS;

/// What a community's owners do in a day (`docs/testing/p12-threads.md`,
/// "World A's two communities"). Every figure there in italics is
/// provisional, and so is each here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Talk {
    pub name: String,
    /// Posts placed a day, and how many of them carry a file.
    pub posts: usize,
    pub posts_with_file: usize,
    /// A text post's length, least and most.
    pub post_bytes: (usize, usize),
    /// Text replies a day, all who may write words together.
    pub replies: usize,
    /// A text reply's length: least, most and median.
    pub reply_bytes: (usize, usize, usize),
    /// Reactions a day, each newcomer.
    pub reactions: usize,
    /// Of ten replies, how many answer the post and not another reply.
    pub to_post_in_10: usize,
    /// Of a day's replies, the share in a thousand that go to one thread
    /// of that day. The rest are spread over the last 3 days' threads.
    pub crowd_in_1000: usize,
    /// Of a thousand replies, how many their author takes back within a
    /// day.
    pub taken_back_in_1000: usize,
    /// A post is deleted by its author on these days, and every `every`
    /// days from the first if `weekly`.
    pub delete_days: Vec<i64>,
    /// A post is withdrawn on these days and placed again 2 days later.
    pub withdraw_days: Vec<i64>,
    /// A thread is closed on a day and reopened on another (None: never).
    pub closings: Vec<(i64, Option<i64>)>,
}

impl Talk {
    /// Philosophy, the quiet one, over `days`.
    pub fn philosophy(days: i64) -> Talk {
        Talk {
            name: "Philosophy".into(),
            posts: 2,
            posts_with_file: 0,
            post_bytes: (200, 4096),
            replies: 10,
            reply_bytes: (200, 1000, 500),
            reactions: 1,
            to_post_in_10: 7,
            crowd_in_1000: 0,
            taken_back_in_1000: 33,
            delete_days: one_day(20, days),
            withdraw_days: one_day(12, days),
            closings: one_day(15, days)
                .into_iter()
                .map(|d| (d, Some(22).filter(|r| *r < days)))
                .collect(),
        }
    }

    /// Film, the busy one, over `days`.
    pub fn film(days: i64) -> Talk {
        let weekly = |first: i64| (first..days).step_by(7).collect::<Vec<i64>>();
        Talk {
            name: "Film".into(),
            posts: 10,
            posts_with_file: 6,
            post_bytes: (200, 4096),
            replies: 300,
            reply_bytes: (50, 4000, 300),
            reactions: 5,
            to_post_in_10: 5,
            crowd_in_1000: 333,
            taken_back_in_1000: 30,
            delete_days: weekly(6),
            withdraw_days: weekly(5),
            // Every second one is reopened after 2 days.
            closings: weekly(4)
                .into_iter()
                .enumerate()
                .map(|(n, d)| (d, (n % 2 == 1).then_some(d + 2).filter(|r| *r < days)))
                .collect(),
        }
    }
}

fn one_day(day: i64, days: i64) -> Vec<i64> {
    (day < days).then_some(day).into_iter().collect()
}

/// What a copy of a world changes (the plan's A′).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// Alice's node and every founder's node are cut off for 48 hours
    /// (`Settings::founders_off_hours`) and come back. A newcomer's node carries Alice's delete of a post while
    /// hers is off.
    FoundersOff,
    /// A fifth of each community's nodes, no founder among them,
    /// unsubscribe and don't come back.
    FifthGone,
    /// Every subscriber's budget is set so that the talk held is about
    /// three times discussion's half, and one post's file is then wanted
    /// by every node.
    LittleRoom,
}

/// A world's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub dir: PathBuf,
    pub seed: u64,
    pub days: i64,
    pub talks: Vec<Talk>,
    /// Founding members of each community, Alice the first; how many of
    /// them are founders; and how many after the founders are Writers.
    pub founding: usize,
    pub founders: usize,
    pub writers: usize,
    /// Subscribers who join on day 0 and are no founding members.
    pub early: usize,
    /// Days a newcomer joins each community, one each.
    pub newcomer_days: Vec<i64>,
    /// The day Ken subscribes to each community.
    pub late_day: Option<i64>,
    /// Nodes restarted each day, in the middle of a round.
    pub restarts_a_day: usize,
    /// Visitors, on nodes of their own subscribed to nothing: each reads
    /// each community once a day and opens one thread there.
    pub visitors: usize,
    /// From this day each owner opens one thread older than her node's
    /// horizon a week.
    pub open_older_from: Option<i64>,
    /// The day one Writer of each community resigns: a founding member a
    /// founder recognized the day before, who accepted. The day after,
    /// she asks her node to place one more post.
    pub resign_day: Option<i64>,
    /// In the copy with the founders' nodes off: for how long.
    pub founders_off_hours: i64,
    /// A post's file, and a subscriber's room for a community.
    pub file_bytes: usize,
    pub quota_mb: u64,
    /// Days whose start the world is kept at, for copies: every node
    /// stops, the homes are copied, and every node starts again.
    pub keep_days: Vec<i64>,
    /// World C: Mallory's nodes and what they list, in the first
    /// community.
    #[serde(default)]
    pub hostile: Option<hostile::Hostile>,
    /// Counts what each node's database did in its rounds, in steps of
    /// SQLite's engine (`osp_node::StatementCost`): the same number on
    /// any machine for the same work. The counting itself takes time, so
    /// a run that times its rounds leaves it off.
    #[serde(default)]
    pub count_statements: bool,
}

/// A node's room for the community in world C with less room
/// ([`Settings::world_c_little_room`]), MiB.
pub const WORLD_C_LITTLE_ROOM_MB: u64 = 64;

impl Settings {
    /// World A: Philosophy and Film for 45 days.
    pub fn world_a(dir: PathBuf, seed: u64) -> Settings {
        Settings::world_a_for(dir, seed, 45)
    }

    /// World A cut to `days`, to try the harness: what it plans for a
    /// later day doesn't happen.
    pub fn world_a_for(dir: PathBuf, seed: u64, days: i64) -> Settings {
        let within = |day: i64| Some(day).filter(|d| *d < days);
        Settings {
            dir,
            seed,
            days,
            talks: vec![Talk::philosophy(days), Talk::film(days)],
            founding: 14,
            founders: 3,
            writers: 2,
            early: 2,
            newcomer_days: (1..=8).map(|n| n * 4).filter(|d| *d < days).collect(),
            late_day: within(35),
            restarts_a_day: 2,
            visitors: 4,
            open_older_from: within(30),
            resign_day: within(25),
            founders_off_hours: 48,
            file_bytes: 2 << 20,
            quota_mb: 400,
            keep_days: [20, 30].into_iter().filter(|d| *d < days).collect(),
            hostile: None,
            count_statements: false,
        }
    }

    /// World C: one community of 20 honest nodes with world A's busy
    /// workload for 8 days, and Mallory's three nodes if `hostile`: two
    /// calm days, a day each of the four floods, two days after. Without
    /// them it is the control, the same seed and the same 20.
    pub fn world_c(dir: PathBuf, seed: u64, hostile: bool) -> Settings {
        let days = 8;
        Settings {
            talks: vec![Talk::film(days)],
            founding: 14,
            early: 2,
            newcomer_days: vec![1, 2, 3, 4],
            late_day: None,
            visitors: 0,
            open_older_from: None,
            resign_day: None,
            keep_days: Vec::new(),
            hostile: hostile.then(hostile::Hostile::planned),
            ..Settings::world_a_for(dir, seed, days)
        }
    }

    /// World C with less room, and its control: the same 20 nodes, talk
    /// and flood, each node with [`WORLD_C_LITTLE_ROOM_MB`] for the
    /// community where the plan's world has 400. The newcomers' tenth of
    /// discussion's half is then 3.2 MiB, about 3,500 of the flood's
    /// reactions, where the crowd's day lists 10,000; and the files and
    /// records a node of the first world C held pass 64 MiB on its
    /// fifth day (61.6 MiB at the fourth's end and 74.6 at the fifth's,
    /// 61.3 of them files), so the room is full when the last flood
    /// comes. The control's pass it the same day (65.0 MiB, then 76.2).
    /// For the two marks on what gives way to a newcomer's
    /// reply past the tenth, which the plan's world never reached
    /// (`docs/testing/p12-threads.md`, "Proposed for the formal round").
    pub fn world_c_little_room(dir: PathBuf, seed: u64, hostile: bool) -> Settings {
        Settings {
            quota_mb: WORLD_C_LITTLE_ROOM_MB,
            ..Settings::world_c(dir, seed, hostile)
        }
    }

    /// Each community's subscribers once everyone has joined.
    pub fn subscribers(&self) -> usize {
        self.founding + self.early + self.newcomer_days.len() + usize::from(self.late_day.is_some())
    }

    /// World A for a size trial: `days` of it with everyone there from
    /// day 0. The newcomers the world as planned brings in from day 4 on,
    /// and Ken on day 35, join on day 0 beside the two who do anyway, so
    /// a trial of two days runs the 25 subscribers of each community the
    /// 45 days end with. Its talk is the plan's for those days; its marks
    /// aren't the plan's, as nobody joins later.
    pub fn world_a_size_trial(dir: PathBuf, seed: u64, days: i64) -> Settings {
        let planned = Settings::world_a(dir.clone(), seed).subscribers();
        let mut s = Settings::world_a_for(dir, seed, days);
        s.early += planned - s.subscribers();
        s
    }
}

/// What a node was when it joined its community.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// A founding member who is a founder: Alice the first.
    Founder,
    /// A founding member who is a Writer.
    Writer,
    /// Another founding member.
    Member,
    /// A subscriber no founding record names.
    Newcomer,
    /// A visitor's node: subscribed to nothing.
    Visitor,
}

impl Role {
    /// A recognized member from the founding record.
    pub fn founding(self) -> bool {
        matches!(self, Role::Founder | Role::Writer | Role::Member)
    }
}

/// A node of the run, as `nodes.json` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeInfo {
    pub name: String,
    /// Empty for a visitor.
    pub community: String,
    pub identity: String,
    /// The media endpoint: others reach it by this.
    pub media: String,
    /// Every endpoint of its own, the media one among them. A visitor's
    /// must be in no other node's home.
    pub endpoints: Vec<String>,
    pub role: Role,
    /// When it subscribed, or started, on the test clock.
    pub joined_ms: i64,
}

/// Something an owner did, or the harness to a node, as `harness.jsonl`
/// lists it. `node` is the node's name; IDs are whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Did {
    Founded {
        community: String,
        id: String,
        at_ms: i64,
    },
    Joined {
        node: String,
        community: String,
        contact: String,
        at_ms: i64,
    },
    /// A text note written in the community, as stage 4.6's records
    /// are: world D's control, which has no talk.
    Noted {
        node: String,
        community: String,
        note: String,
        at_ms: i64,
    },
    /// World C: a subscriber's node is given one of Mallory's nodes as
    /// a contact of the community, as it would be given any.
    Met {
        node: String,
        mallory: String,
        at_ms: i64,
    },
    /// World C: Mallory's nodes hold a day's flood from now, in the
    /// thread of `post`, under the reply `under` for the kinds that
    /// answer one.
    Flooded {
        kind: hostile::Kind,
        day: i64,
        community: String,
        post: String,
        under: Option<String>,
        records: usize,
        at_ms: i64,
    },
    /// World D: a file the world under the talk (stage 4.6's) had an
    /// author's node post in a note. The talk places no post with a file,
    /// so these are all the files its nodes fetch.
    Filed {
        node: String,
        blob: String,
        at_ms: i64,
    },
    /// A post written, outside any community.
    Wrote {
        node: String,
        post: String,
        text_bytes: usize,
        file_bytes: usize,
        /// Its files, by hash, previews aside: what the community's nodes
        /// fetch once it's placed, and whose delivery is judged.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        blobs: Vec<String>,
        /// The previews its author's node made of them, by hash. The signed
        /// post names them as it does the files, and nodes fetch them and
        /// pass them on as they do those: a day of work may rest on one.
        /// A run from before they were listed has none here.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        previews: Vec<String>,
        at_ms: i64,
    },
    Sponsored {
        node: String,
        author: String,
        community: String,
        post: String,
        sponsorship: String,
        at_ms: i64,
    },
    /// The owner asked her node to place the post: it signs once another
    /// node has read its list (`Signed`).
    AskedToPlace {
        node: String,
        community: String,
        post: String,
        again: bool,
        at_ms: i64,
    },
    /// Her node's placement, seen signed: its ID and its signed date.
    Signed {
        node: String,
        community: String,
        post: String,
        placement: String,
        published_ms: i64,
        at_ms: i64,
    },
    Replied {
        node: String,
        community: String,
        post: String,
        parent: Option<String>,
        reply: String,
        /// Words, or a reaction in emoji.
        words: bool,
        text_bytes: usize,
        at_ms: i64,
    },
    TookBack {
        node: String,
        community: String,
        post: String,
        reply: String,
        at_ms: i64,
    },
    DeletedPost {
        node: String,
        post: String,
        at_ms: i64,
    },
    Withdrew {
        node: String,
        community: String,
        post: String,
        at_ms: i64,
    },
    Closed {
        node: String,
        community: String,
        post: String,
        at_ms: i64,
    },
    Reopened {
        node: String,
        community: String,
        post: String,
        at_ms: i64,
    },
    /// A founder offered `subject` to be a Writer.
    Recognized {
        node: String,
        subject: String,
        community: String,
        at_ms: i64,
    },
    AcceptedWriter {
        node: String,
        community: String,
        at_ms: i64,
    },
    Resigned {
        node: String,
        community: String,
        at_ms: i64,
    },
    /// The owner opened a thread older than her node keeps: what the page
    /// brought, and what the node says of the thread after it.
    OpenedOlder {
        node: String,
        community: String,
        post: String,
        stored: u32,
        not_kept: u32,
        /// In a run written before the amendment of 2026-12-29 was
        /// built: the node said earlier replies aren't kept.
        #[serde(default)]
        part_unkept: bool,
        /// Replies the look brought, and of them those the node knew
        /// were missing.
        #[serde(default)]
        replies: u32,
        #[serde(default)]
        recovered: u32,
        /// Replies the node knows are missing after it.
        #[serde(default)]
        missing: u32,
        /// It says replies of the thread may be missing: the thread began
        /// before the date it keeps replies since, or a part fell back.
        #[serde(default)]
        uncertain: bool,
        more: bool,
        at_ms: i64,
    },
    /// A visitor read a community from `from`'s node and opened a thread
    /// there: the threads its cache holds, and the replies of the one.
    Visited {
        node: String,
        community: String,
        from: String,
        threads: usize,
        post: Option<String>,
        replies: usize,
        at_ms: i64,
    },
    Restarted {
        node: String,
        cut_round: bool,
        at_ms: i64,
    },
    /// A copy's change: a node cut off, or back.
    Away {
        node: String,
        back: bool,
        at_ms: i64,
    },
    /// A copy's change: a subscriber left for good.
    Left {
        node: String,
        community: String,
        at_ms: i64,
    },
    /// A copy's change: a node's room for its communities.
    Room {
        node: String,
        bytes: u64,
        at_ms: i64,
    },
    /// The world kept as a day starts, for copies.
    Kept {
        day: i64,
        at_ms: i64,
    },
    Stopped {
        node: String,
        at_ms: i64,
    },
    /// Something an owner was to do and couldn't, with why.
    NotDone {
        node: String,
        community: String,
        what: String,
        why: String,
        at_ms: i64,
    },
}

/// What a run's files hold has grown since the first run was made. Each
/// run says which of these it was made with (`Meta::files`), and the judge
/// doesn't hold an older one to what its files couldn't say, or its nodes
/// didn't do yet.
///
/// - 0: before 2026-12-30, or a run that doesn't say.
/// - 1: every record is registered as a node stores it
///   (`SimSettings::stored_records`), so the register is to be whole; and
///   a node's log tells a reply declined because its thread was closed
///   from the others it doesn't hold (`CameAs::Closed`).
/// - 2: its nodes credit a voucher once a walk has found it valid, and what
///   came with one once that's decided (ADR 0048, 5.1b). Before, a voucher
///   was credited when it was stored.
/// - 3: they credit any record once a recognized member's standing is found
///   behind it (5.1b, amended 2026-12-31), and log what they find.
pub const FILES: u32 = 3;

/// A run, as `meta.json` holds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub settings: Settings,
    /// `FILES`, as it was when the run was made.
    #[serde(default)]
    pub files: u32,
    /// The test clock at day 0's start, a UTC midnight.
    pub t0_ms: i64,
    /// For a copy: the day it starts at, the days it ran and what it
    /// changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<CopyOf>,
    /// For a copy: the folder of the world it copies, as it was when the
    /// copy ran. The judge of credited work reads that world's logs for
    /// what each node did before the copy began.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_from: Option<PathBuf>,
    /// The commit the run was built from, if `OSP_COMMIT` said.
    pub commit: Option<String>,
    pub wall_secs: u64,
}

impl Meta {
    /// The rule its nodes credited records by.
    pub fn rule(&self) -> Rule {
        match self.files {
            0 | 1 => Rule::Stored,
            2 => Rule::Vouchers,
            _ => Rule::Shown,
        }
    }

    /// The rule that the nodes of the run at `dir` did, if it's there and
    /// says so.
    pub fn rule_at(dir: &Path) -> Result<Option<Rule>> {
        let path = dir.join("meta.json");
        if !path.exists() {
            return Ok(None);
        }
        let meta: Meta = serde_json::from_slice(&std::fs::read(&path)?)
            .with_context(|| path.display().to_string())?;
        Ok(Some(meta.rule()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyOf {
    pub from_day: i64,
    pub days: i64,
    pub change: Change,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run says by its files which rule its nodes credited records by. One
    /// that says nothing is from before there was a choice.
    #[test]
    fn a_run_is_judged_by_the_rule_its_files_say() {
        let meta = |files: Option<u32>| -> Meta {
            let settings = Settings::world_a(PathBuf::from("unused"), 1);
            let mut meta = serde_json::json!({
                "settings": settings, "t0_ms": 0, "commit": null, "wall_secs": 0,
            });
            if let Some(files) = files {
                meta["files"] = files.into();
            }
            serde_json::from_value(meta).unwrap()
        };
        let rules = [None, Some(1), Some(2), Some(3), Some(FILES)].map(|files| meta(files).rule());
        let (stored, shown) = (Rule::Stored, Rule::Shown);
        assert_eq!(rules, [stored, stored, Rule::Vouchers, shown, shown]);
        // Of the world that a copy was made from, by its files.
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Meta::rule_at(dir.path()).unwrap(), None);
        let says = serde_json::to_vec(&meta(Some(2))).unwrap();
        std::fs::write(dir.path().join("meta.json"), says).unwrap();
        assert_eq!(Meta::rule_at(dir.path()).unwrap(), Some(Rule::Vouchers));
    }

    /// Two days of world A as planned have 16 subscribers a community:
    /// the others join from day 4 on. The size trial has all 25 from
    /// day 0, as the 45 days do at their end.
    #[test]
    fn a_size_trial_of_two_days_has_world_as_full_population() {
        let dir = PathBuf::from("unused");
        let planned = Settings::world_a(dir.clone(), 1);
        assert_eq!((planned.subscribers(), planned.talks.len()), (25, 2));
        assert_eq!(Settings::world_a_for(dir.clone(), 1, 2).subscribers(), 16);
        let trial = Settings::world_a_size_trial(dir, 1, 2);
        assert_eq!((trial.subscribers(), trial.early), (25, 11));
        assert!(trial.newcomer_days.is_empty() && trial.late_day.is_none());
        assert_eq!((trial.days, trial.visitors), (2, planned.visitors));
    }
}
