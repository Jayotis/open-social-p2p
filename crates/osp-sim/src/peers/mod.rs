//! Worlds for how a node finds and keeps the nodes it pulls a community
//! from (ADR 0047 §4.2 and its amendments of 2026-12-21 and 2026-12-22).
//! `osp-peers` runs them.
//!
//! - `watch`: what each node keeps for reaching a community, read from its
//!   database after every round and logged as it changes: who is on whose
//!   list, each peer's state, the anchors taken, and what the owner is
//!   told. It reads whatever columns a build has, so it serves any world,
//!   and a later build's kept places and signs with no change.
//! - `world`: the small world of the amendment of 2026-12-22: 30 nodes for
//!   10 days, with a newcomer whose contact refuses, one whose contact has
//!   no peer, a pair, a member back through a node with no peer, and three
//!   members who leave.
//! - `marks`: what a run came to, from its files alone, and two runs side
//!   by side: the same world on two builds of the node.
//! - `askers`: what the amendment of 2026-12-23 adds to the small world's
//!   marks: the three nodes with no peer that others come to list, the
//!   notes they publish, and the askers taken as leads.
//!
//! **Everything judged is read from files.** A run writes, under its
//! directory:
//!
//! - `meta.json`: the seed, the plan, the commit the harness was built
//!   from (`OSP_COMMIT`), whether the node's build keeps anchors, and what
//!   the run cost;
//! - `nodes.json`: each node's name, part in the world, identity and media
//!   endpoint;
//! - `cases.json`: each measured node, what it was given, and what it's
//!   held to;
//! - `harness.jsonl`: what the harness did, each with its test time;
//! - `nodes/<name>/watch.jsonl`: `watch`'s log;
//! - `nodes/<name>/events.jsonl`: the node's standing event log, which has
//!   every request it made for a record by ID, the founding record among
//!   them, each item of work it noted, and each day it credited;
//! - `nodes/<name>/days.jsonl`: at each day's end, its rounds, what its
//!   log cost, and its counters since it started;
//! - `run.jsonl` and `schedule.jsonl`: each day's and each round's wall
//!   time;
//! - `posts.json`: every post and note, with when each node came to hold
//!   its record.
//!
//! `report.md` and `summary.json` are made from these (`marks::report`),
//! and can be made again.

pub mod askers;
pub mod marks;
pub mod watch;
pub mod world;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A node's part in the small world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// A founding member who stays, and posts.
    Staying,
    /// A founding member who unsubscribes and subscribes again.
    Returning,
    /// A founding member who unsubscribes for good.
    Leaving,
    /// A node that never carries the community.
    Stranger,
    /// A node given the founding record, carrying the community with no
    /// peer.
    Alone,
    /// A node that subscribes through a contact.
    Newcomer,
}

impl Role {
    /// Named a member in the founding record.
    pub fn founding(self) -> bool {
        matches!(self, Role::Staying | Role::Returning | Role::Leaving)
    }
}

/// A node of the run, as `nodes.json` lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeInfo {
    pub name: String,
    pub role: Role,
    pub identity: String,
    /// Its media endpoint: others reach it by this, and `watch.jsonl`
    /// names peers by it.
    pub media: String,
    pub started_ms: i64,
}

/// Something the harness did, as `harness.jsonl` lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Did {
    /// The harness signed the founding record, with a key that signs
    /// nothing else (`signer`).
    Founded {
        id: String,
        signer: String,
        record: osp_proto::SignedObject,
        at_ms: i64,
    },
    Started {
        node: String,
        role: Role,
        at_ms: i64,
    },
    /// The harness gave `node` the founding record, as its owner's.
    HeldFounding {
        node: String,
        at_ms: i64,
    },
    /// `node`'s owner subscribed through `contacts`: the state the node
    /// answered with, and whether it held the founding record before.
    Subscribed {
        node: String,
        contacts: Vec<String>,
        state: String,
        held_founding: bool,
        at_ms: i64,
    },
    /// `node`'s owner added `contact`'s node as a contact.
    ContactGiven {
        node: String,
        contact: String,
        at_ms: i64,
    },
    /// `node`'s owner unsubscribed.
    Left {
        node: String,
        at_ms: i64,
    },
    Posted {
        node: String,
        id: String,
        text_bytes: usize,
        at_ms: i64,
    },
    /// `node`'s owner, no member, published a note (the amendment of
    /// 2026-12-23): every node's settings name her a poster. Apart from
    /// `Posted`, which are the members' posts.
    Noted {
        node: String,
        id: String,
        text_bytes: usize,
        at_ms: i64,
    },
    Stopped {
        node: String,
        at_ms: i64,
    },
    /// Something the plan had `node` do, that it couldn't.
    NotDone {
        what: String,
        node: String,
        why: String,
        at_ms: i64,
    },
}

/// What other way into the community a measured node has, besides its
/// first contact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    None,
    /// A second contact, given by its owner.
    SecondContact,
    /// The nodes it worked with before it left.
    Partners,
    /// Only what its one peer comes to name.
    ThroughPeer,
}

/// Where a recovery is counted from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Counted {
    /// The owner's subscribe request.
    Subscribed,
    /// The owner adding the second contact.
    ContactGiven,
    /// The round in which `node`'s node first pulled from the contact its
    /// owner added: the pair's objective, as accepted on 2026-12-23.
    PeerReached { node: String },
}

/// What a measured node is held to (ADR 0047, amended 2026-12-22,
/// "Acceptance").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Objective {
    /// It has no other way in: its owner is told within 3 hours.
    Told,
    /// It has 3 peers other than its first contact within `hours`.
    Recover { hours: i64, from: Counted },
    /// Nothing is judged: what it came to is reported.
    Reported,
}

/// A measured node, as `cases.json` lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Case {
    /// The case, "1a" to "4b".
    pub id: String,
    pub node: String,
    pub what: String,
    /// When its owner subscribed, or its node began to carry the
    /// community.
    pub from_ms: i64,
    pub first_contact: Option<String>,
    /// The second contact, and when it was given.
    pub second_contact: Option<(String, i64)>,
    pub way: Way,
    pub objective: Objective,
}

/// One node's end of a test day, as `days.jsonl` lists it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NodeDay {
    pub day: i64,
    pub at_ms: i64,
    pub rounds: u64,
    pub round_ms: u64,
    pub round_ms_max: u64,
    pub events: u64,
    pub event_bytes: u64,
    /// The node's `CommunityDiag` since it started, as the build has it.
    pub diag: Value,
}

/// A run, as `meta.json` describes it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meta {
    pub world: String,
    pub seed: u64,
    pub days: i64,
    /// The test clock at day 0's start, a UTC midnight.
    pub t0_ms: i64,
    pub plan: world::Plan,
    /// The commit the harness and its nodes were built from, as
    /// `OSP_COMMIT` said.
    pub commit: Option<String>,
    /// The node's build keeps anchors (ADR 0047, amended 2026-12-22, part
    /// 4): its database has their table.
    pub anchors_built: bool,
    /// `SimSettings::take_askers` as the run set it at every node (ADR
    /// 0047, amended 2026-12-23): none in a run of a build without the
    /// rule, which had nothing to set.
    #[serde(default)]
    pub take_askers: Option<bool>,
    /// The identities every node's settings named as posters
    /// (`SimSettings::fixture_posters`), by their nodes' names.
    #[serde(default)]
    pub posters: Vec<String>,
    pub readings: u64,
    pub wall_secs: u64,
    /// The bytes of the nodes' homes, and of everything else the run wrote.
    pub homes_bytes: u64,
    pub logs_bytes: u64,
}

/// A post or a note, as `posts.json` lists it, with when each node came
/// to hold its record: the end of the round it was first found held in.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostHeld {
    pub id: String,
    pub node: String,
    pub at_ms: i64,
    /// A note of one of the three nodes with no peer, and no member's
    /// post.
    pub note: bool,
    pub held_ms: std::collections::BTreeMap<String, i64>,
}
