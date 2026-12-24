//! The comparison of ADR 0047's amendment of 2026-12-21 (kept places, and
//! an overlooked node that introduces itself again), with what the
//! amendment of 2026-12-23 adds to it. **Built for a measured comparison
//! that isn't authorized yet: nothing here is run but by its tests.**
//!
//! The world is the cleanup's validation's: part 8's world as is (`fails`,
//! Alice, four more authors and Tom), every node online, every node's
//! upload capped and files of 4 MiB. Three additions, the same in every
//! variant, drawn by the seed alone:
//!
//! - **late joiners:** the last `Plan::late` subscribers join during day
//!   `Plan::late_day`, spread over its hours, each through a subscriber
//!   picked at random;
//! - **slower lines:** `Plan::slow` of the subscribers who join on day 0,
//!   none an author, are on a line of `Plan::slow_mbps` each way with
//!   `Plan::slow_delay_ms` more delay each way. They stay online like the
//!   rest;
//! - **notes:** each late joiner publishes one note, text only,
//!   `Plan::note_after_h` hours after it joins, and `Plan::notes_each` of
//!   the subscribers of day 0, none an author, each publish one at hour
//!   `Plan::notes_hour`. Their identities are made before any node starts
//!   and every node takes their notes (`SimSettings::fixture_posters`),
//!   which gives them no standing.
//!
//! **The four variants** are one binary. Each run sets both switches for
//! every node it starts, the sampling nodes among them, and never leaves
//! one to its default:
//!
//! | | `kept_places` | `reintroduce` |
//! | --- | --- | --- |
//! | A, today | off | off |
//! | B, retention alone | on | off |
//! | C, reintroduction alone | off | on |
//! | D, both | on | on |
//!
//! The asker rule of 2026-12-23 isn't in this binary, so it's off in all
//! four.
//!
//! **What a run writes besides growth's files:**
//!
//! - in `saved.json`, `places`: the plan, the numbers the nodes ran with
//!   as each of them told (`Node::comparison_numbers`), who was late, slow
//!   and wrote a note, every post with when each node came to hold its
//!   record, who found whom slow, and the files served by the kind of
//!   place their sender held;
//! - `lists.jsonl`: at each day's end, every node's list: each peer with
//!   its place, whether it's usable, what its signs say and whether the
//!   list finds it slow; and how many lists each node is on;
//! - `nodes.json`, `harness.jsonl` and `nodes/<name>/events.jsonl`: what
//!   stage 5.6's judge of crediting reads (`standing::judge`), so every
//!   credited day is checked as that harness checks it;
//! - `credits.json`: what the judge found (`credits`);
//! - `figures.json`: the run's figures for the marks (`figures`).
//!
//! `compare` sets the variants under a directory side by side and judges
//! B, C and D against A by the marks fixed on 2026-12-21 and 2026-12-23.
//! Everything judged is read from the files.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt::{self, Write as _},
    io::Write as _,
    path::{Path, PathBuf},
    str::FromStr,
    time::Duration,
};

use anyhow::{Context, Result};
use iroh::{EndpointId, PublicKey};
use osp_node::{ComparisonNumbers, SimSettings, simnet::Link};
use osp_proto::{CommunityId, ObjectId, standing::MIN_WORK_DAYS};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use super::fails::{self, AUTHORS, TOM};
use super::growth::{self, ALICE, File, Hour, Saved};
use super::{HOUR_MS, MINUTE_MS, Peer, pct, quantile};
use crate::month::rng::Rng;
use crate::standing::{self, Happened, Lines, judge, read_events, read_lines, write_events};

/// The comparison's world, as approved on 2026-12-21: the cleanup's
/// validation's otherwise.
pub const SUBSCRIBERS: usize = 250;
pub const DAYS: i64 = 8;
pub const SEED: u64 = 7;
pub const UPLOAD_MBPS: u64 = 20;
pub const FILE_MIB: usize = 4;
/// The test clock's start, as the validation's and run E's.
pub const CLOCK_START: &str = "2026-12-07T13:47:48.382Z";
/// The cap on every wait for a peer that doesn't answer, in seconds. The
/// validation's was 1; a round trip between two slower lines takes 0.6 s
/// of it on the network alone, and connecting takes one and asking
/// another, so at 1 a slow node would look silent for the harness's
/// reason and not its line's. The same in every variant, and recorded.
pub const WAIT_SECS: f64 = 3.0;
const COMMUNITY: &str = "Gardeners";
/// The name the founding record's signer goes by in the judge's files: no
/// node's, so the record is by its key and nobody's own post.
const FOUNDING_KEY: &str = "the founding key";

const SLOW_SEED: u64 = 0x510e_11e5;
const NOTE_SEED: u64 = 0x0707_e5a1;
/// A note's text, in bytes: stage 5.6's posts'.
const NOTE_BYTES: (usize, usize) = (200, 4096);

/// The marks, fixed on 2026-12-21 and 2026-12-23, before anything ran.
const TAKEN_IN_MOST: f64 = 20.0;
const FEW_LISTS: usize = 5;
const FEW_LISTS_SHARE: f64 = 0.10;
/// Of the late joiners, how many must be on more than 5 lists 48 hours
/// after joining (`Plan::listed_after_h`): 22 of 25.
const LATE_INCLUDED: f64 = 22.0 / 25.0;
const MEMBERS_HOUR: i64 = 120;
const MEMBERS_ABOVE_A: f64 = 15.0;
const REACH_MORE_MIN: f64 = 6.0;
const OVERHEAD_OVER: f64 = 0.05;
const TENTH_ABOVE_A: f64 = 2.0;
/// The slow nodes may fall behind the rest by this many points more than
/// in A.
const SLOW_BEHIND_MORE: f64 = 10.0;
const HELD_SHARE: f64 = 0.95;
const HEARD_WITHIN_MIN: u32 = 6 * 60;
/// Posts this close to the run's end are left out of what a node should
/// hold.
const LEFT_OUT_H: i64 = 6;
/// Of the notes, how many must be heard: 45 of 50.
const HEARD_SHARE: f64 = 45.0 / 50.0;
/// Differences within this between two runs of one seed aren't read as an
/// effect (2026-12-21, "Chance"): in points of overlooked nodes, and of
/// members.
const CHANCE_FEW_LISTS: f64 = 7.0;
const CHANCE_MEMBERS: f64 = 4.0;

/// One of the comparison's four runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    /// Today's rules.
    A,
    /// Retention alone: kept places, with item 10's referrals.
    B,
    /// Reintroduction alone.
    C,
    /// Both.
    D,
}

impl Variant {
    pub const ALL: [Variant; 4] = [Variant::A, Variant::B, Variant::C, Variant::D];
    /// The order a variant that qualifies is chosen in, fixed on
    /// 2026-12-21: the one that adds the fewest rules first.
    pub const CHOSEN_IN: [Variant; 3] = [Variant::C, Variant::B, Variant::D];

    /// `SimSettings::kept_places` in this variant.
    pub fn kept_places(self) -> bool {
        matches!(self, Variant::B | Variant::D)
    }

    /// `SimSettings::reintroduce` in this variant.
    pub fn reintroduce(self) -> bool {
        matches!(self, Variant::C | Variant::D)
    }

    pub fn what(self) -> &'static str {
        match self {
            Variant::A => "today's rules",
            Variant::B => "retention alone",
            Variant::C => "reintroduction alone",
            Variant::D => "both",
        }
    }
}

impl fmt::Display for Variant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Variant::A => "a",
            Variant::B => "b",
            Variant::C => "c",
            Variant::D => "d",
        })
    }
}

impl FromStr for Variant {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|v| v.to_string() == s.to_ascii_lowercase())
            .ok_or_else(|| anyhow::anyhow!("no variant {s:?}: a, b, c or d"))
    }
}

/// A run's variant and the world's three additions. `Plan::approved` is
/// the comparison as approved; a test of the harness makes a smaller one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub variant: Variant,
    /// Subscribers who join during `late_day`, the last of them.
    pub late: usize,
    pub late_day: i64,
    /// How long after it joins a late joiner's lists are counted, in
    /// hours.
    pub listed_after_h: i64,
    /// Subscribers of day 0 on a slower line: its speed each way, in
    /// Mbit/s, and the delay it adds each way, in milliseconds. A round
    /// trip with an ordinary node takes twice the delay more, and between
    /// two slow nodes four times.
    pub slow: usize,
    pub slow_mbps: u64,
    pub slow_delay_ms: u64,
    /// Each late joiner publishes a note this many hours after it joins,
    /// and `notes_each` subscribers of day 0 each publish one at
    /// `notes_hour`. With `notes` off nobody does.
    pub notes: bool,
    pub notes_each: usize,
    pub note_after_h: i64,
    pub notes_hour: i64,
}

impl Plan {
    /// The comparison as approved on 2026-12-21, with the 50 notes
    /// accepted on 2026-12-23.
    pub fn approved(variant: Variant) -> Self {
        Plan {
            variant,
            late: 25,
            late_day: 3,
            listed_after_h: 48,
            slow: 50,
            slow_mbps: 5,
            slow_delay_ms: 150,
            notes: true,
            notes_each: 25,
            note_after_h: 48,
            notes_hour: 144,
        }
    }

    /// A slow node's line.
    pub fn slow_line(&self) -> Link {
        Link {
            up_bps: self.slow_mbps * 1_000_000,
            down_bps: self.slow_mbps * 1_000_000,
            delay: Duration::from_millis(self.slow_delay_ms),
            ..Link::default()
        }
    }
}

/// Who is late, on a slow line, and writes a note at `Plan::notes_hour`:
/// drawn by the seed and the plan's sizes, and by nothing a run does, so
/// they're the same nodes in every variant.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roles {
    pub late: Vec<usize>,
    pub slow: Vec<usize>,
    pub note_day0: Vec<usize>,
}

impl Roles {
    pub fn drawn(seed: u64, subscribers: usize, plan: &Plan) -> Result<Self> {
        let early = subscribers.saturating_sub(plan.late);
        // Neither an author nor Tom, and not a late joiner.
        let free: Vec<usize> = (TOM + 1..=early).collect();
        anyhow::ensure!(
            plan.slow <= free.len() && plan.notes_each <= free.len(),
            "{} subscribers of day 0 besides the authors, for {} slow lines and {} notes",
            free.len(),
            plan.slow,
            plan.notes_each
        );
        let draw = |salt: u64, k: usize| {
            let mut from = free.clone();
            Rng::new(seed ^ salt).shuffle(&mut from);
            from.truncate(k);
            from.sort_unstable();
            from
        };
        Ok(Roles {
            late: (early + 1..=subscribers).collect(),
            slow: draw(SLOW_SEED, plan.slow),
            note_day0: if plan.notes {
                draw(NOTE_SEED, plan.notes_each)
            } else {
                Vec::new()
            },
        })
    }

    /// Everyone who writes a note.
    pub fn posters(&self, plan: &Plan) -> Vec<usize> {
        if !plan.notes {
            return Vec::new();
        }
        let mut all: Vec<usize> = self.late.iter().chain(&self.note_day0).copied().collect();
        all.sort_unstable();
        all
    }
}

/// A post whose record is followed to every node: a file's, or a note.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostSeen {
    pub id: String,
    pub author: usize,
    pub posted_ms: i64,
    /// Its number among `Saved::files`, or none for a note.
    pub file: Option<usize>,
    /// For a note: its author joined late, or was a subscriber of day 0.
    pub note: Option<NoteKind>,
    /// Minutes from the post to the end of the round in which each node,
    /// by its number, first held the record. None: it never did. A node
    /// that joined after the post has the minutes all the same.
    pub held_min: Vec<Option<u32>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    Late,
    Day0,
}

/// What a run of the comparison keeps besides growth's, in `saved.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Seen {
    pub plan: Plan,
    pub roles: Roles,
    /// The amendment's numbers and both switches, as Alice's node told
    /// them, and how many nodes told the same: Alice's and every
    /// subscriber's. The sampling nodes are started with the same
    /// settings, and aren't asked.
    pub numbers: ComparisonNumbers,
    pub nodes_telling: usize,
    pub nodes_telling_otherwise: Vec<String>,
    /// The asker rule of 2026-12-23: not in this binary.
    pub asker_rule: String,
    /// Every node's `serving.max_upload_mbps`, slow lines included: the
    /// line is what makes those slow.
    pub upload_mbps: u64,
    pub posts: Vec<PostSeen>,
    /// Notes the plan had and that weren't published, and why.
    pub notes_missed: Vec<(usize, String)>,
    /// For each node, by its number, how many others' lists found it slow
    /// at some hour's end, and the first hour one did. A node measures its
    /// peers' quality only with kept places on: in variants A and C nobody
    /// is found slow, whatever its line.
    pub found_slow_by: Vec<usize>,
    pub first_found_slow_h: Vec<Option<i64>>,
    /// Each late joiner's lists `Plan::listed_after_h` hours after it
    /// joined: how many other subscribers named it then.
    pub late_named: BTreeMap<usize, usize>,
    /// Whole files served to the run's nodes each day, by the place their
    /// sender held on the fetcher's list at the last hour's end: kept,
    /// open, and on no place.
    pub served_by_place: Vec<[u64; 3]>,
    /// The bytes the event logs and the lists came to.
    pub events_bytes: u64,
    pub lists_bytes: u64,
}

/// One peer on a node's list at a day's end, by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerLine {
    pub p: usize,
    pub usable: bool,
    pub carrying: bool,
    pub kept: bool,
    pub placed_ms: i64,
    pub pulls: i64,
    pub answers: i64,
    pub useful_ms: Option<i64>,
    /// What its signs say: it counts this node, it's confirmed not to, or
    /// none.
    pub counts: Option<bool>,
    pub slow: bool,
    pub unfinished: bool,
}

/// One node's list at a day's end.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NodeLine {
    pub n: usize,
    pub peers: Vec<PeerLine>,
    /// Peers the node can pull from, the leads it holds, and peers of the
    /// list that are no node of the run.
    pub usable: usize,
    pub leads: usize,
    pub unknown: usize,
    /// How many other subscribers name it a reachable peer or a partner,
    /// Alice's node apart, as the run's end counts it.
    pub named_by: usize,
    /// What the node makes of who counts it.
    pub judged: bool,
    pub overlooked: bool,
    /// It introduces itself, by today's rule for a node short of peers.
    pub introducing: bool,
}

/// Every node's list at one day's end: a line of `lists.jsonl`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DayLists {
    pub day: i64,
    pub at_ms: i64,
    pub nodes: Vec<NodeLine>,
}

/// The comparison's side of a run.
pub struct World {
    plan: Plan,
    seed: u64,
    dir: PathBuf,
    roles: Roles,
    slow: HashSet<usize>,
    words: BTreeMap<usize, String>,
    posters: Vec<PublicKey>,
    seen: Seen,
    ids: Vec<ObjectId>,
    /// For each node, the posts whose records it doesn't hold yet.
    lacking: Vec<Vec<usize>>,
    files_seen: usize,
    /// Late joiners' notes still to come, by when they're due.
    notes_due: BTreeMap<usize, i64>,
    day0_posted: bool,
    /// Whether each fetcher's peer held a kept place at the last hour's
    /// end.
    place_of: HashMap<(usize, usize), bool>,
    slow_finders: Vec<BTreeSet<usize>>,
    /// Late joiners whose lists are still to be read, by the hour.
    late_due: BTreeMap<usize, i64>,
    joined_ms: BTreeMap<usize, i64>,
    served_today: [u64; 3],
    harness: Lines,
    lists: Lines,
    infos: Vec<standing::NodeInfo>,
    founding_members: usize,
}

impl World {
    pub fn new(plan: Plan, seed: u64, subscribers: usize, dir: &Path) -> Result<Self> {
        let roles = Roles::drawn(seed, subscribers, &plan)?;
        // The identities that write a note, made before any node starts,
        // so that every node takes their notes from its start.
        let mut words = BTreeMap::new();
        let mut posters = Vec::new();
        for n in roles.posters(&plan) {
            let said = osp_node::backup::new_identity_words().join(" ");
            posters.push(osp_node::backup::identity_from_words(&said)?.public());
            words.insert(n, said);
        }
        Ok(World {
            plan,
            seed,
            dir: dir.to_path_buf(),
            slow: roles.slow.iter().copied().collect(),
            seen: Seen {
                plan,
                roles: roles.clone(),
                numbers: ComparisonNumbers::default(),
                nodes_telling: 0,
                nodes_telling_otherwise: Vec::new(),
                asker_rule: "not built into this binary: off in every variant".into(),
                upload_mbps: 0,
                posts: Vec::new(),
                notes_missed: Vec::new(),
                found_slow_by: Vec::new(),
                first_found_slow_h: Vec::new(),
                late_named: BTreeMap::new(),
                served_by_place: Vec::new(),
                events_bytes: 0,
                lists_bytes: 0,
            },
            roles,
            words,
            posters,
            ids: Vec::new(),
            lacking: Vec::new(),
            files_seen: 0,
            notes_due: BTreeMap::new(),
            day0_posted: false,
            place_of: HashMap::new(),
            slow_finders: Vec::new(),
            late_due: BTreeMap::new(),
            joined_ms: BTreeMap::new(),
            served_today: [0; 3],
            harness: Lines::create(&dir.join("harness.jsonl"))?,
            lists: Lines::create(&dir.join("lists.jsonl"))?,
            infos: Vec::new(),
            founding_members: TOM + 1,
        })
    }

    /// Every node's settings in this run: both switches as the variant
    /// has them, set here and not left to a default, the identities whose
    /// notes are taken, and the event log the judge of crediting reads.
    pub fn settings(&self, base: SimSettings) -> SimSettings {
        SimSettings {
            kept_places: self.plan.variant.kept_places(),
            reintroduce: self.plan.variant.reintroduce(),
            fixture_posters: self.posters.clone(),
            record_standing_events: true,
            ..base
        }
    }

    /// Who is late, on a slow line, and writes a note.
    pub fn roles(&self) -> &Roles {
        &self.roles
    }

    /// The identities whose notes every node takes.
    pub fn posters(&self) -> &[PublicKey] {
        &self.posters
    }

    /// Node `n`'s line, and the words of its identity if it writes a note.
    pub fn line(&self, n: usize) -> Link {
        if self.slow.contains(&n) {
            self.plan.slow_line()
        } else {
            Link::default()
        }
    }

    pub fn words(&self, n: usize) -> Option<&str> {
        self.words.get(&n).map(String::as_str)
    }

    /// The community is founded: its record, for the judge. A founding
    /// member's node is listed from here, as it serves from here.
    pub fn founded(
        &mut self,
        peers: &[Peer],
        ready: &BTreeMap<usize, Peer>,
        community: &CommunityId,
        upload_mbps: u64,
    ) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let record = peers[ALICE]
            .node
            .community_record(&community.founding())?
            .context("Alice's node doesn't hold the founding record")?;
        self.seen.upload_mbps = upload_mbps;
        self.harness.put(&Happened::Founded {
            community: COMMUNITY.into(),
            id: community.to_string(),
            by: FOUNDING_KEY.into(),
            founders: (0..self.founding_members).map(growth::name).collect(),
            record: Some(record),
            at_ms: now,
        })?;
        self.told(&peers[ALICE]);
        self.listed(ALICE, &peers[ALICE], now);
        for (&n, p) in ready {
            self.told(p);
            self.listed(n, p, now);
        }
        self.harness.put(&Happened::Joined {
            node: growth::name(ALICE),
            community: COMMUNITY.into(),
            contact: growth::name(ALICE),
            founder: true,
            at_ms: now,
        })?;
        self.joined_ms.insert(ALICE, now);
        Ok(())
    }

    /// Notes what a node says it runs with: the first is kept, and one
    /// that says otherwise is named.
    fn told(&mut self, peer: &Peer) {
        let numbers = peer.node.comparison_numbers();
        if self.seen.nodes_telling == 0 {
            self.seen.numbers = numbers;
            self.seen.nodes_telling = 1;
        } else if numbers == self.seen.numbers {
            self.seen.nodes_telling += 1;
        } else {
            self.seen.nodes_telling_otherwise.push(peer.name.clone());
        }
    }

    fn listed(&mut self, n: usize, peer: &Peer, now: i64) {
        if self.infos.len() <= n {
            self.infos.resize(
                n + 1,
                standing::NodeInfo {
                    name: String::new(),
                    community: COMMUNITY.into(),
                    identity: String::new(),
                    media: String::new(),
                    founder: false,
                    joined_ms: 0,
                    unbound: false,
                    household: Vec::new(),
                },
            );
        }
        self.infos[n] = standing::NodeInfo {
            name: peer.name.clone(),
            community: COMMUNITY.into(),
            identity: peer.node.identity().to_string(),
            media: peer.media.to_string(),
            founder: n < self.founding_members,
            joined_ms: now,
            unbound: false,
            household: Vec::new(),
        };
    }

    /// Node `n` subscribed through `contact`'s node.
    pub fn joined(&mut self, n: usize, peer: &Peer, contact: usize, hour: i64) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        if n >= self.founding_members {
            self.told(peer);
        }
        // A founding member's node was listed when the community was
        // founded: it keeps that time, as it has served since.
        if self.infos.get(n).is_none_or(|i| i.name.is_empty()) {
            self.listed(n, peer, now);
        }
        self.harness.put(&Happened::Joined {
            node: peer.name.clone(),
            community: COMMUNITY.into(),
            contact: growth::name(contact),
            founder: n < self.founding_members,
            at_ms: now,
        })?;
        self.joined_ms.insert(n, now);
        if self.plan.notes && self.roles.late.contains(&n) {
            self.notes_due
                .insert(n, now + self.plan.note_after_h * HOUR_MS);
        }
        if self.roles.late.contains(&n) {
            self.late_due.insert(n, hour + self.plan.listed_after_h);
        }
        // Every post so far is one it doesn't hold yet.
        self.room_for(n);
        self.lacking[n] = (0..self.seen.posts.len()).collect();
        Ok(())
    }

    fn room_for(&mut self, n: usize) {
        if self.lacking.len() <= n {
            self.lacking.resize(n + 1, Vec::new());
        }
        for p in &mut self.seen.posts {
            if p.held_min.len() <= n {
                p.held_min.resize(n + 1, None);
            }
        }
    }

    /// A post to follow: every node started so far lacks its record, but
    /// its author's.
    fn follow(&mut self, id: ObjectId, author: usize, posted_ms: i64, file: Option<usize>) {
        let i = self.seen.posts.len();
        let nodes = self.lacking.len();
        let mut held_min = vec![None; nodes];
        if let Some(own) = held_min.get_mut(author) {
            *own = Some(0);
        }
        self.seen.posts.push(PostSeen {
            id: id.to_string(),
            author,
            posted_ms,
            file,
            note: None,
            held_min,
        });
        self.ids.push(id);
        for (n, lacks) in self.lacking.iter_mut().enumerate() {
            if n != author && self.joined_ms.contains_key(&n) {
                lacks.push(i);
            }
        }
    }

    /// The files posted since the last look are followed, and told to the
    /// judge with their authors.
    pub fn files_posted(&mut self, files: &[File], file_bytes: usize) -> Result<()> {
        while self.files_seen < files.len() {
            let f = self.files_seen;
            self.files_seen += 1;
            let file = &files[f];
            let Some(id) = file.record else { continue };
            self.follow(id, file.author, file.posted_ms, Some(f));
            self.harness.put(&Happened::Posted {
                node: growth::name(file.author),
                community: COMMUNITY.into(),
                id: id.to_string(),
                text_bytes: 0,
                file: Some((file.blob.to_string(), file_bytes)),
                at_ms: file.posted_ms,
            })?;
        }
        Ok(())
    }

    /// The round's start at `now`, in hour `hour`: the notes due are
    /// published, each by its author's node as its owner.
    pub fn round_start(
        &mut self,
        hour: i64,
        r: i64,
        now: i64,
        peers: &[Peer],
        community: &CommunityId,
    ) -> Result<()> {
        if !self.plan.notes {
            return Ok(());
        }
        let mut due: Vec<(usize, NoteKind)> = self
            .notes_due
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(&n, _)| (n, NoteKind::Late))
            .collect();
        if hour == self.plan.notes_hour && r == 0 && !self.day0_posted {
            self.day0_posted = true;
            due.extend(self.roles.note_day0.iter().map(|&n| (n, NoteKind::Day0)));
        }
        for (n, kind) in due {
            self.notes_due.remove(&n);
            let Some(peer) = peers.get(n).filter(|p| p.online()) else {
                self.seen
                    .notes_missed
                    .push((n, "its node wasn't online".into()));
                continue;
            };
            let text = note_text(self.seed, n);
            match peer.node.post_community_note(community, &text, Vec::new()) {
                Ok(id) => {
                    self.follow(id, n, now, None);
                    if let Some(p) = self.seen.posts.last_mut() {
                        p.note = Some(kind);
                    }
                    self.harness.put(&Happened::Posted {
                        node: peer.name.clone(),
                        community: COMMUNITY.into(),
                        id: id.to_string(),
                        text_bytes: text.len(),
                        file: None,
                        at_ms: now,
                    })?;
                }
                Err(e) => {
                    warn!("{} didn't publish its note: {e:#}", peer.name);
                    self.seen.notes_missed.push((n, format!("{e:#}")));
                }
            }
        }
        Ok(())
    }

    /// A whole file `server` sent `by`: counted by the place `server`
    /// held on `by`'s list at the last hour's end.
    pub fn served(&mut self, by: usize, server: usize) {
        let kind = match self.place_of.get(&(by, server)) {
            Some(true) => 0,
            Some(false) => 1,
            None => 2,
        };
        self.served_today[kind] += 1;
    }

    /// A round's end at `now`: which of the records it lacked each node
    /// online now holds.
    pub fn round_end(&mut self, now: i64, peers: &[Peer]) -> Result<()> {
        for (n, peer) in peers.iter().enumerate() {
            if !peer.online() || self.lacking.get(n).is_none_or(Vec::is_empty) {
                continue;
            }
            let lacks = std::mem::take(&mut self.lacking[n]);
            let mut still = Vec::with_capacity(lacks.len());
            for i in lacks {
                if peer.node.community_stored(&self.ids[i])? {
                    let post = &mut self.seen.posts[i];
                    let minutes = (now - post.posted_ms).max(0) / MINUTE_MS;
                    post.held_min[n] = Some(u32::try_from(minutes).unwrap_or(u32::MAX));
                } else {
                    still.push(i);
                }
            }
            self.lacking[n] = still;
        }
        Ok(())
    }

    /// How many other subscribers name each node a reachable peer or a
    /// partner, Alice's node apart: as growth counts it at a run's end.
    fn named(
        peers: &[Peer],
        community: &CommunityId,
        index: &HashMap<EndpointId, usize>,
    ) -> Result<Vec<usize>> {
        let mut named = vec![0; peers.len()];
        for (n, p) in peers.iter().enumerate().skip(1) {
            let (reachable, _) = p.node.community_peers(community)?;
            let partners = p.node.community_partners(community)?;
            let theirs: BTreeSet<usize> = reachable
                .iter()
                .chain(&partners)
                .filter_map(|e| index.get(e).copied())
                .filter(|&m| m != n && m != ALICE)
                .collect();
            for m in theirs {
                named[m] += 1;
            }
        }
        Ok(named)
    }

    /// An hour's end: each node's list is read for who it finds slow and
    /// the place each peer holds; the event logs are written out; a late
    /// joiner's lists are counted when its 48 hours are up; and at a day's
    /// end every list is written.
    pub fn hour_end(
        &mut self,
        hour: i64,
        last: bool,
        peers: &[Peer],
        community: &CommunityId,
        index: &HashMap<EndpointId, usize>,
    ) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let day_end = hour % 24 == 23 || last;
        self.slow_finders.resize(peers.len(), BTreeSet::new());
        self.seen.first_found_slow_h.resize(peers.len(), None);
        self.place_of.clear();
        let mut lines = Vec::new();
        for (n, peer) in peers.iter().enumerate() {
            let list = peer.node.community_peers_seen(community)?;
            let mut line = NodeLine {
                n,
                ..NodeLine::default()
            };
            for seen in &list {
                line.usable += usize::from(seen.usable);
                let Some(&p) = index.get(&seen.peer) else {
                    line.unknown += 1;
                    continue;
                };
                self.place_of.insert((n, p), seen.kept);
                if seen.slow {
                    self.slow_finders[p].insert(n);
                    self.seen.first_found_slow_h[p].get_or_insert(hour);
                }
                if day_end {
                    line.peers.push(PeerLine {
                        p,
                        usable: seen.usable,
                        carrying: seen.carrying,
                        kept: seen.kept,
                        placed_ms: seen.placed_ms,
                        pulls: seen.pulls,
                        answers: seen.answers,
                        useful_ms: seen.useful_ms,
                        counts: seen.counts,
                        slow: seen.slow,
                        unfinished: seen.unfinished,
                    });
                }
            }
            if day_end {
                let counted = peer.node.community_counted_by(community)?;
                line.judged = counted.judged;
                line.overlooked = counted.overlooked;
                line.leads = peer.node.community_peers(community)?.1.len();
                line.introducing = peer.node.community_introducing(community);
                lines.push(line);
            }
        }
        // The event logs, an hour's worth at a time.
        for peer in peers {
            self.seen.events_bytes += append_events(&self.dir, peer)?;
        }
        self.harness.flush()?;
        let due: Vec<usize> = self
            .late_due
            .iter()
            .filter(|(_, at)| **at <= hour)
            .map(|(&n, _)| n)
            .collect();
        if day_end || !due.is_empty() {
            let named = Self::named(peers, community, index)?;
            for n in due {
                self.late_due.remove(&n);
                self.seen.late_named.insert(n, named[n]);
            }
            if day_end {
                for line in &mut lines {
                    line.named_by = named[line.n];
                }
                self.seen.lists_bytes += self.lists.put(&DayLists {
                    day: hour / 24,
                    at_ms: now,
                    nodes: lines,
                })?;
                self.lists.flush()?;
                self.seen
                    .served_by_place
                    .push(std::mem::take(&mut self.served_today));
            }
        }
        Ok(())
    }

    /// The run's end: what it kept, for `saved.json`.
    pub fn finish(&mut self) -> Result<Seen> {
        self.seen.found_slow_by = self.slow_finders.iter().map(BTreeSet::len).collect();
        for &n in self.notes_due.keys() {
            self.seen
                .notes_missed
                .push((n, "the run ended before it was due".into()));
        }
        if self.plan.notes && !self.day0_posted {
            for &n in &self.roles.note_day0 {
                self.seen
                    .notes_missed
                    .push((n, "the run ended before it was due".into()));
            }
        }
        std::fs::write(
            self.dir.join("nodes.json"),
            serde_json::to_string_pretty(&self.infos)?,
        )?;
        self.lists.flush()?;
        self.harness.flush()?;
        Ok(self.seen.clone())
    }

    /// Stops every node in order, each log ending with its `Stopped`, and
    /// says so to the judge.
    pub async fn stop(mut self, peers: Vec<Peer>) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        for peer in peers {
            let name = peer.name.clone();
            let path = events_path(&self.dir, &name);
            let events = peer.shutdown_taking_events().await?;
            let mut out = Lines::append(&path)?;
            write_events(&mut out, &events)?;
            out.flush()?;
            self.harness.put(&Happened::Stopped {
                node: name,
                at_ms: now,
            })?;
        }
        self.harness.flush()?;
        info!("every node stopped, and its log is closed");
        Ok(())
    }
}

fn events_path(dir: &Path, name: &str) -> PathBuf {
    dir.join("nodes")
        .join(name.to_lowercase())
        .join("events.jsonl")
}

/// Takes `peer`'s standing events since the last time and adds them to
/// its file. The bytes written.
fn append_events(dir: &Path, peer: &Peer) -> Result<u64> {
    let events = peer.node.take_standing_events();
    if events.is_empty() {
        return Ok(0);
    }
    let mut out = Lines::append(&events_path(dir, &peer.name))?;
    let (_, bytes) = write_events(&mut out, &events)?;
    out.flush()?;
    Ok(bytes)
}

/// A note's text: its author's name and filling, its length drawn by the
/// seed and the author alone.
fn note_text(seed: u64, n: usize) -> String {
    let mut rng = Rng::new(seed ^ NOTE_SEED ^ (n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let bytes = NOTE_BYTES.0 + rng.below(NOTE_BYTES.1 - NOTE_BYTES.0 + 1);
    let mut text = format!("{}'s note: ", growth::name(n));
    while text.len() < bytes {
        text.push_str("lorem ipsum ");
    }
    text.truncate(bytes);
    text
}

/// What stage 5.6's judge of crediting found in a run: every day a node
/// credited, checked against what its own log shows it asked for, lacked
/// and checked.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Credits {
    /// Days credited and allowed, and days credited that the rules don't
    /// allow, each once for its receiver, subject and day, by cause.
    pub allowed_days: usize,
    pub wrong_days: usize,
    pub wrong_by_cause: BTreeMap<String, usize>,
    pub wrong_first: Vec<String>,
    /// Where a receiver's log and the world disagree.
    pub disagreements: usize,
    /// The notes' records as items of work. Taken from their author's own
    /// node: never work, by the rules. Taken from another node, asked for,
    /// lacked and checked: that node's work, as any record is.
    pub note_items_own: usize,
    pub note_items_carried: usize,
    /// Allowed days that rest on a note's record alone: the day would not
    /// be there without the notes.
    pub days_on_a_note_alone: usize,
    /// Allowed days by subject, by node number: days some node credits it.
    pub allowed_by_subject: BTreeMap<usize, usize>,
    pub events: u64,
    pub events_unread: usize,
}

/// Judges every credited day of the run under `dir` from its files, as
/// stage 5.6's harness does.
pub fn credits(dir: &Path) -> Result<Credits> {
    let nodes: Vec<standing::NodeInfo> = serde_json::from_str(
        &std::fs::read_to_string(dir.join("nodes.json")).context("nodes.json")?,
    )?;
    let harness: Vec<Happened> = read_lines(&dir.join("harness.jsonl"))?;
    let mut events = Vec::with_capacity(nodes.len());
    let mut out = Credits::default();
    for node in &nodes {
        let path = events_path(dir, &node.name);
        if path.exists() {
            let (log, bad) = read_events(&path)?;
            out.events += log.len() as u64;
            out.events_unread += bad;
            events.push(log);
        } else {
            events.push(Vec::new());
        }
    }
    let world = judge::World::new(&nodes, &harness, &events);
    let judged = judge::judge(&world, &events);
    let notes: HashSet<&str> = harness
        .iter()
        .filter_map(|h| match h {
            Happened::Posted { id, file: None, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect();
    let identity_of: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.identity.as_str(), i))
        .collect();
    out.allowed_days = judged.allowed.len();
    for (_, _, subject, _) in &judged.allowed {
        if let Some(&n) = identity_of.get(subject.as_str()) {
            *out.allowed_by_subject.entry(n).or_default() += 1;
        }
    }
    let wrong = judge::days_of(&judged.wrong);
    out.wrong_days = wrong.len();
    for (w, credits) in &wrong {
        *out.wrong_by_cause.entry(w.cause.text().into()).or_default() += 1;
        if out.wrong_first.len() < 20 {
            out.wrong_first.push(format!(
                "{} credited {} on day {} from {}: {} ({credits} credit(s))",
                nodes[w.receiver].name,
                world.name_of(&w.subject),
                w.day,
                w.endpoint,
                w.cause.text()
            ));
        }
    }
    out.disagreements = judged.disagreements.len();
    // The notes as work: for each receiver, server and day, whether
    // anything but a note qualified.
    let mut days: BTreeMap<(usize, usize, i64), (bool, bool)> = BTreeMap::new();
    for item in &judged.items {
        let Some(server) = item.server else { continue };
        let own = world
            .identity(server)
            .is_some_and(|id| item.authors.contains(&id));
        let note = notes.contains(item.what.as_str());
        if note && item.qualifies() {
            if own {
                out.note_items_own += 1;
            } else {
                out.note_items_carried += 1;
            }
        }
        if item.qualifies() && !own {
            let day = days.entry((item.receiver, server, item.day)).or_default();
            if note {
                day.0 = true;
            } else {
                day.1 = true;
            }
        }
    }
    out.days_on_a_note_alone = days
        .iter()
        .filter(|((receiver, server, day), (note, other))| {
            *note
                && !*other
                && world.identity(*server).is_some_and(|id| {
                    judged.allowed.contains(&(
                        *receiver,
                        nodes[*receiver].community.clone(),
                        id.to_string(),
                        *day,
                    ))
                })
        })
        .count();
    Ok(out)
}

/// A count of some, of how many.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Of {
    pub n: usize,
    pub of: usize,
}

impl Of {
    fn new(n: usize, of: usize) -> Self {
        Of { n, of }
    }

    /// As a percentage: none of nothing.
    pub fn share(&self) -> Option<f64> {
        (self.of > 0).then(|| 100.0 * self.n as f64 / self.of as f64)
    }

    fn show(&self) -> String {
        format!("{} of {} ({})", self.n, self.of, pct(self.n, self.of))
    }
}

/// The three figures of the requirement for slower, reliable nodes, for
/// the slow nodes and for the rest, authors and late joiners apart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct SlowFigures {
    pub nodes: usize,
    /// Of the slow nodes, those another node's list ever found slow.
    pub found_slow: usize,
    pub members: (Of, Of),
    pub included: (Of, Of),
    pub taking_part: (Of, Of),
    /// The places the slow nodes hold at the end, kept and open, of all
    /// such places on the subscribers' lists.
    pub kept_places: Of,
    pub open_places: Of,
}

/// Whether the notes were heard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heard {
    pub all: Of,
    pub late: Of,
    pub day0: Of,
    /// Those of the notes of day 0 whose authors are on slow lines.
    pub slow_authors: Of,
    pub missed: usize,
}

/// How a node's reading of who counts it stood against the real lists, at
/// the days' ends, summed over the nodes and the days.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signs {
    /// Peers read as counting the node: those that did list it, and not.
    pub counts_right: usize,
    pub counts_wrong: usize,
    /// Peers read as confirmed not to: those that didn't, and did.
    pub not_right: usize,
    pub not_wrong: usize,
    pub uncertain: usize,
    /// Days' ends at which a node was judged, and found overlooked.
    pub judged: usize,
    pub overlooked: usize,
}

/// One run's figures for the marks, from its files alone. A figure the
/// run's files don't hold is none: a run of part 8 as is, saved before
/// this harness, has those growth kept and none of the rest.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Figures {
    pub variant: Option<Variant>,
    pub seed: u64,
    pub subscribers: usize,
    pub days: i64,
    /// Peers taken in from outside, a node a day, over the last two days.
    pub taken_in: f64,
    /// Subscribers on 5 lists or fewer at the end.
    pub few_lists: Of,
    /// Late joiners on more than 5 lists 48 hours after joining, of those
    /// whose 48 hours had passed when the run ended; and those whose
    /// hadn't, who are read as nothing.
    pub late_included: Option<Of>,
    #[serde(default)]
    pub late_not_due: usize,
    /// Newcomers with 3 reachable peers within a day, of those whose first
    /// day had ended or who had them; and those still in their first day
    /// without them when the run ended.
    pub newcomers_with_peers: Of,
    #[serde(default)]
    pub newcomers_not_due: usize,
    /// Members at hour 120, of those who joined on day 0 besides the
    /// founding members.
    pub members: Option<Of>,
    pub credits: Option<Credits>,
    /// Alice's share of the file bytes sent on the last day, in percent.
    pub alice_share: Option<f64>,
    /// Minutes for the other authors' posts to reach 95%: the median, the
    /// 90th percentile, the files, and those that never got there.
    pub reach_median: Option<f64>,
    pub reach_p90: Option<f64>,
    pub reach_files: usize,
    pub reach_never: usize,
    /// The community protocol's connections (pulls, `have`, referrals,
    /// profiles, announcements) and failed asks, a subscriber a day, over
    /// the last two days: the report's columns, which the amendment's
    /// 1,930 to 1,980 and 52 to 53 are. The downloads' connections are
    /// reported beside them.
    pub connections: f64,
    pub failed_asks: f64,
    pub download_connections: f64,
    /// Of the file bytes the subscribers sent in a day, the authors and
    /// Tom apart, the share the busiest tenth of them sent, in percent:
    /// the mean of the last two days'.
    pub busiest_tenth: Option<f64>,
    pub slow: Option<SlowFigures>,
    /// Days' ends at which a subscriber had no usable peer, after its
    /// first day, and who.
    pub no_usable: Option<usize>,
    pub no_usable_who: Vec<(usize, i64, usize)>,
    /// Subscribers holding under 95% of the posts published while they
    /// were subscribed, and the slow ones among them.
    pub few_posts: Option<Of>,
    pub few_posts_slow: Option<Of>,
    pub heard: Option<Heard>,
    // Reported beside the marks.
    pub announcements_dropped: Of,
    pub asks_empty: Of,
    pub mutual_pairs: Option<usize>,
    pub pairs_3_days: usize,
    /// The share of those pairs held by the busiest tenth of the nodes
    /// credited, in percent.
    pub pairs_3_days_tenth: Option<f64>,
    /// Hours from joining to membership, for the late joiners who became
    /// members, sorted.
    pub late_member_hours: Vec<i64>,
    pub served_by_place: Option<[u64; 3]>,
    /// Introductions the nodes took, turned away, and sent for being
    /// overlooked.
    pub introductions_taken: u64,
    pub introductions_turned_away: u64,
    pub overlooked_told: u64,
    pub kept_changes: u64,
    pub leads_held_rounds: u64,
    pub signs: Option<Signs>,
    /// Peers on a list at a day's end that were gone at the next, a node a
    /// day, by the kind of place; and the median hours a peer had held its
    /// place, at the last day's end.
    pub left_kept: Option<f64>,
    pub left_open: Option<f64>,
    pub kept_hours: Option<f64>,
    pub open_hours: Option<f64>,
    pub wall_hours: f64,
    pub peak_gib: f64,
}

struct Run {
    saved: Saved,
    hours: Vec<Hour>,
    lists: Vec<DayLists>,
    credits: Option<Credits>,
}

fn read_run(dir: &Path) -> Result<Run> {
    let path = dir.join("saved.json");
    let saved: Saved = serde_json::from_str(&std::fs::read_to_string(&path)?)
        .with_context(|| path.display().to_string())?;
    let hours = growth::read_hours(dir)?;
    let lists = match dir.join("lists.jsonl") {
        p if p.exists() => read_lines(&p)?,
        _ => Vec::new(),
    };
    let credits = match dir.join("credits.json") {
        p if p.exists() => Some(serde_json::from_str(&std::fs::read_to_string(&p)?)?),
        _ => None,
    };
    Ok(Run {
        saved,
        hours,
        lists,
        credits,
    })
}

/// The run under `dir`'s figures for the marks.
pub fn figures(dir: &Path) -> Result<Figures> {
    Ok(figures_of(&read_run(dir)?))
}

fn median_of(mut v: Vec<f64>) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    quantile(&v, 0.5)
}

fn figures_of(run: &Run) -> Figures {
    let (saved, hours) = (&run.saved, &run.hours);
    let places = saved.places.as_ref();
    let last = hours.last().map_or(0, |h| h.hour);
    let window: Vec<&Hour> = hours.iter().filter(|h| h.hour > last - 48).collect();
    let nodes = hours.last().map_or(1, |h| h.started).max(1) as f64;
    let mut f = Figures {
        variant: places.map(|p| p.plan.variant),
        seed: saved.seed,
        subscribers: saved.subscribers,
        days: saved.days,
        wall_hours: saved.wall_secs as f64 / 3600.0,
        peak_gib: saved
            .days_seen
            .iter()
            .map(|d| d.peak_memory)
            .max()
            .unwrap_or(0) as f64
            / (1u64 << 30) as f64,
        credits: run.credits.clone(),
        ..Figures::default()
    };

    // Stability: peers that came to serve, a node a day.
    let served: u64 = window.iter().map(|h| h.diag.tries.served).sum();
    f.taken_in = served as f64 / nodes / 2.0;

    // Who is included.
    let late: HashSet<usize> = places
        .map(|p| p.roles.late.iter().copied().collect())
        .unwrap_or_default();
    let slow: HashSet<usize> = places
        .map(|p| p.roles.slow.iter().copied().collect())
        .unwrap_or_default();
    let subscribers: Vec<usize> = saved.newcomers.keys().copied().collect();
    let on_few = |n: &usize| saved.newcomers[n].named_by <= FEW_LISTS;
    f.few_lists = Of::new(
        subscribers.iter().filter(|n| on_few(n)).count(),
        subscribers.len(),
    );
    // A late joiner is read 48 hours after joining: one the run ended
    // before is neither on enough lists nor short of them.
    f.late_included = places.filter(|_| !late.is_empty()).map(|p| {
        Of::new(
            p.late_named.values().filter(|&&k| k > FEW_LISTS).count(),
            p.late_named.len(),
        )
    });
    f.late_not_due = places.map_or(0, |p| late.len().saturating_sub(p.late_named.len()));
    // The same for a newcomer still in its first day at the end.
    f.newcomers_not_due = saved
        .newcomers
        .values()
        .filter(|c| c.peers_at_hour.is_none() && c.joined_hour + 24 > saved.days * 24)
        .count();
    f.newcomers_with_peers = Of::new(
        saved
            .newcomers
            .values()
            .filter(|c| c.peers_at_hour.is_some())
            .count(),
        saved.newcomers.len() - f.newcomers_not_due,
    );

    // Membership: those who joined on day 0, the founding members apart.
    let founding = if saved.fails.is_some() {
        TOM + 1
    } else {
        saved.founding_members.max(1)
    };
    let day0: Vec<usize> = subscribers
        .iter()
        .copied()
        .filter(|n| *n >= founding && saved.newcomers[n].joined_hour < 24)
        .collect();
    let member_by = |n: &usize, hour: i64| {
        saved
            .stage5
            .as_ref()
            .and_then(|s| s.member_from_hour.get(n))
            .is_some_and(|&h| h < hour)
    };
    if saved.stage5.is_some() && last + 1 >= MEMBERS_HOUR {
        f.members = Some(Of::new(
            day0.iter().filter(|n| member_by(n, MEMBERS_HOUR)).count(),
            day0.len(),
        ));
    }

    // Alice's share of the last day's file bytes.
    if let Some(day) = saved.days_seen.last() {
        let all: u64 = day.sent.iter().map(|t| t.media_bytes).sum();
        if all > 0 {
            f.alice_share = Some(100.0 * day.sent[ALICE].media_bytes as f64 / all as f64);
        }
    }

    // Distribution speed: the other authors' posts, as part 8 reads them.
    if let Some(seen) = &saved.fails {
        let from = saved.hour0_ms + fails::EVENT_HOUR * HOUR_MS;
        let to = saved.hour0_ms + (hours.len() as i64 - LEFT_OUT_H) * HOUR_MS;
        let mut minutes: Vec<f64> = saved
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| {
                (1..=AUTHORS).contains(&file.author)
                    && !file.case_only
                    && file.posted_ms >= from
                    && file.posted_ms < to
            })
            .map(|(i, file)| {
                seen.reached_ms
                    .get(&i)
                    .map_or(f64::INFINITY, |&at| (at - file.posted_ms) as f64 / 60_000.0)
            })
            .collect();
        minutes.sort_by(f64::total_cmp);
        f.reach_files = minutes.len();
        f.reach_never = minutes.iter().filter(|m| m.is_infinite()).count();
        f.reach_median = quantile(&minutes, 0.5);
        f.reach_p90 = quantile(&minutes, 0.9);
    }

    // Overhead: connections and failed asks, a subscriber a day.
    let costs = growth::day_costs(saved, hours);
    let two: Vec<&growth::DayCost> = costs.iter().rev().take(2).collect();
    let subscriber_days: f64 = two.iter().map(|c| c.subscriber_days).sum::<f64>().max(1.0);
    f.connections = two
        .iter()
        .map(|c| c.community_connections as f64)
        .sum::<f64>()
        / subscriber_days;
    f.download_connections = two
        .iter()
        .map(|c| (c.connects + c.connects_failed) as f64)
        .sum::<f64>()
        / subscriber_days;
    f.failed_asks = two.iter().map(|c| c.failed as f64).sum::<f64>() / subscriber_days;

    // Concentration: of the file bytes a day's subscribers sent, the
    // authors and Tom apart, the share the busiest tenth of them sent:
    // each of the last two days', and their mean.
    let shares: Vec<f64> = saved
        .days_seen
        .iter()
        .rev()
        .take(2)
        .filter_map(|d| {
            let mut sent: Vec<u64> = subscribers
                .iter()
                .filter(|n| **n > TOM || saved.fails.is_none())
                .map(|&n| d.sent.get(n).map_or(0, |t| t.media_bytes))
                .collect();
            sent.sort_unstable_by(|a, b| b.cmp(a));
            let all: u64 = sent.iter().sum();
            let tenth: u64 = sent.iter().take(sent.len() / 10).sum();
            (all > 0).then(|| 100.0 * tenth as f64 / all as f64)
        })
        .collect();
    if !shares.is_empty() {
        f.busiest_tenth = Some(shares.iter().sum::<f64>() / shares.len() as f64);
    }

    // Pairs that work together on 3 days, and who holds them.
    if let Some(stage5) = &saved.stage5 {
        let mut pairs: Vec<usize> = stage5
            .credited
            .iter()
            .map(|by_days| by_days.iter().skip(MIN_WORK_DAYS).sum::<u32>() as usize)
            .collect();
        f.pairs_3_days = pairs.iter().sum();
        pairs.retain(|&k| k > 0);
        pairs.sort_unstable_by(|a, b| b.cmp(a));
        if f.pairs_3_days > 0 {
            let tenth: usize = pairs.iter().take((pairs.len() / 10).max(1)).sum();
            f.pairs_3_days_tenth = Some(100.0 * tenth as f64 / f.pairs_3_days as f64);
        }
        let mut hours_to: Vec<i64> = late
            .iter()
            .filter_map(|n| {
                let from = stage5.member_from_hour.get(n)?;
                Some(from - saved.newcomers.get(n)?.joined_hour)
            })
            .collect();
        hours_to.sort_unstable();
        f.late_member_hours = hours_to;
    }

    // Reported: the counts every node keeps.
    let all = hours
        .iter()
        .fold(osp_node::community::CommunityDiag::default(), |a, h| {
            a.plus(&h.diag)
        });
    f.announcements_dropped = Of::new(
        all.announcements.unknown_sender as usize,
        all.announcements.received as usize,
    );
    f.asks_empty = Of::new(all.asks.empty as usize, all.asks.asked as usize);
    f.overlooked_told = all.overlooked.told;
    f.kept_changes = all.kept_places.kept;
    f.leads_held_rounds = all.kept_places.leads_held;
    f.introductions_taken = all.introductions.taken;
    f.introductions_turned_away = all.introductions.too_many + all.introductions.full;

    let Some(places) = places else {
        return f;
    };

    // The slower, reliable nodes, and the rest: neither an author nor a
    // late joiner.
    let rest: Vec<usize> = day0.iter().copied().filter(|n| !slow.contains(n)).collect();
    let slow_nodes: Vec<usize> = day0.iter().copied().filter(|n| slow.contains(n)).collect();
    let credited_3 = |n: &usize| {
        saved.stage5.as_ref().is_some_and(|s| {
            s.credited
                .get(*n)
                .is_some_and(|by| by.iter().skip(MIN_WORK_DAYS).any(|&k| k > 0))
        })
    };
    let both = |test: &dyn Fn(&usize) -> bool| {
        (
            Of::new(
                slow_nodes.iter().filter(|n| test(n)).count(),
                slow_nodes.len(),
            ),
            Of::new(rest.iter().filter(|n| test(n)).count(), rest.len()),
        )
    };
    let (mut kept, mut open) = (Of::default(), Of::default());
    if let Some(day) = run.lists.last() {
        for line in day.nodes.iter().filter(|l| l.n != ALICE) {
            for p in &line.peers {
                let place = if p.kept { &mut kept } else { &mut open };
                place.of += 1;
                place.n += usize::from(slow.contains(&p.p));
            }
        }
    }
    f.slow = Some(SlowFigures {
        nodes: slow_nodes.len(),
        found_slow: slow_nodes
            .iter()
            .filter(|&&n| places.found_slow_by.get(n).is_some_and(|&k| k > 0))
            .count(),
        members: both(&|n| member_by(n, MEMBERS_HOUR)),
        included: both(&|n| !on_few(n)),
        taking_part: both(&credited_3),
        kept_places: kept,
        open_places: open,
    });

    // Nobody to pull from: a subscriber's days' ends with no usable peer,
    // after its first.
    let day_of_joining = |n: usize| saved.newcomers.get(&n).map(|c| c.joined_hour / 24);
    let mut none = Vec::new();
    for day in &run.lists {
        for line in &day.nodes {
            if line.n != ALICE
                && line.usable == 0
                && day_of_joining(line.n).is_some_and(|d| day.day > d)
            {
                none.push((line.n, day.day, line.named_by));
            }
        }
    }
    f.no_usable = (!run.lists.is_empty()).then_some(none.len());
    f.no_usable_who = none;

    // Posts received: of the posts published while a subscriber was
    // there, the last 6 hours' apart, how many it holds.
    let end = saved.hour0_ms + hours.len() as i64 * HOUR_MS;
    let holds_few = |n: usize| {
        let Some(c) = saved.newcomers.get(&n) else {
            return false;
        };
        let due: Vec<&PostSeen> = places
            .posts
            .iter()
            .filter(|p| {
                p.author != n
                    && p.posted_ms >= c.joined_ms
                    && p.posted_ms < end - LEFT_OUT_H * HOUR_MS
            })
            .collect();
        let held = due
            .iter()
            .filter(|p| p.held_min.get(n).is_some_and(Option::is_some))
            .count();
        !due.is_empty() && (held as f64) < HELD_SHARE * due.len() as f64
    };
    f.few_posts = Some(Of::new(
        subscribers.iter().filter(|&&n| holds_few(n)).count(),
        subscribers.len(),
    ));
    f.few_posts_slow = Some(Of::new(
        slow_nodes.iter().filter(|&&n| holds_few(n)).count(),
        slow_nodes.len(),
    ));

    // Posts heard: a note held by 95% of the subscribers who were there
    // when it was published, within 6 hours.
    if places.plan.notes {
        let mut heard = Heard {
            missed: places.notes_missed.len(),
            ..Heard::default()
        };
        for post in &places.posts {
            let Some(kind) = post.note else { continue };
            let there: Vec<usize> = subscribers
                .iter()
                .copied()
                .filter(|&n| n != post.author && saved.newcomers[&n].joined_ms < post.posted_ms)
                .collect();
            let held = there
                .iter()
                .filter(|&&n| {
                    post.held_min
                        .get(n)
                        .copied()
                        .flatten()
                        .is_some_and(|m| m <= HEARD_WITHIN_MIN)
                })
                .count();
            let was = !there.is_empty() && held as f64 >= HELD_SHARE * there.len() as f64;
            let count = |of: &mut Of| {
                of.of += 1;
                of.n += usize::from(was);
            };
            count(&mut heard.all);
            match kind {
                NoteKind::Late => count(&mut heard.late),
                NoteKind::Day0 => {
                    count(&mut heard.day0);
                    if slow.contains(&post.author) {
                        count(&mut heard.slow_authors);
                    }
                }
            }
        }
        f.heard = Some(heard);
    }

    f.served_by_place = Some(places.served_by_place.iter().fold([0; 3], |mut a, d| {
        for (x, y) in a.iter_mut().zip(d) {
            *x += y;
        }
        a
    }));

    // The lists: pairs that count each other, what the signs said against
    // them, and how long a peer stays.
    if let Some(day) = run.lists.last() {
        let lists: HashMap<usize, HashSet<usize>> = day
            .nodes
            .iter()
            .map(|l| (l.n, l.peers.iter().map(|p| p.p).collect()))
            .collect();
        f.mutual_pairs = Some(
            lists
                .iter()
                .flat_map(|(&a, theirs)| theirs.iter().map(move |&b| (a, b)))
                .filter(|(a, b)| a < b && lists.get(b).is_some_and(|l| l.contains(a)))
                .count(),
        );
        let hours_held = |kept: bool| {
            median_of(
                day.nodes
                    .iter()
                    .filter(|l| l.n != ALICE)
                    .flat_map(|l| &l.peers)
                    .filter(|p| p.kept == kept)
                    .map(|p| (day.at_ms - p.placed_ms).max(0) as f64 / HOUR_MS as f64)
                    .collect(),
            )
        };
        f.kept_hours = hours_held(true);
        f.open_hours = hours_held(false);
    }
    let mut signs = Signs::default();
    let (mut left_kept, mut left_open, mut node_days) = (0usize, 0usize, 0usize);
    for (d, day) in run.lists.iter().enumerate() {
        let lists: HashMap<usize, HashSet<usize>> = day
            .nodes
            .iter()
            .map(|l| (l.n, l.peers.iter().map(|p| p.p).collect()))
            .collect();
        for line in &day.nodes {
            signs.judged += usize::from(line.judged);
            signs.overlooked += usize::from(line.overlooked);
            for p in line.peers.iter().filter(|p| p.carrying) {
                let lists_it = lists.get(&p.p).is_some_and(|l| l.contains(&line.n));
                match (p.counts, lists_it) {
                    (Some(true), true) => signs.counts_right += 1,
                    (Some(true), false) => signs.counts_wrong += 1,
                    (Some(false), false) => signs.not_right += 1,
                    (Some(false), true) => signs.not_wrong += 1,
                    (None, _) => signs.uncertain += 1,
                }
            }
            if let Some(next) = run.lists.get(d + 1)
                && line.n != ALICE
                && let Some(after) = next.nodes.iter().find(|l| l.n == line.n)
            {
                let stays: HashSet<usize> = after.peers.iter().map(|p| p.p).collect();
                node_days += 1;
                for p in line.peers.iter().filter(|p| !stays.contains(&p.p)) {
                    if p.kept {
                        left_kept += 1;
                    } else {
                        left_open += 1;
                    }
                }
            }
        }
    }
    if places.plan.variant.reintroduce() {
        f.signs = Some(signs);
    }
    if node_days > 0 {
        f.left_kept = Some(left_kept as f64 / node_days as f64);
        f.left_open = Some(left_open as f64 / node_days as f64);
    }
    f
}

/// How a mark came out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Met,
    Missed,
    /// It couldn't be judged, and why: never read as met.
    Inconclusive(String),
}

impl Verdict {
    fn of(ok: bool) -> Self {
        if ok { Verdict::Met } else { Verdict::Missed }
    }

    fn words(&self) -> String {
        match self {
            Verdict::Met => "**met**".into(),
            Verdict::Missed => "**missed**".into(),
            Verdict::Inconclusive(why) => format!("**inconclusive**: {why}"),
        }
    }
}

/// One mark of one variant: what it's held to, what it read, A's reading
/// if the mark is against A, and how it came out.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mark {
    pub group: &'static str,
    pub what: String,
    pub held_to: String,
    pub read: String,
    pub a: Option<String>,
    pub verdict: Verdict,
}

fn lacking(what: &str) -> Verdict {
    Verdict::Inconclusive(format!("the run's files have no {what}"))
}

fn num(v: Option<f64>, digits: usize) -> String {
    match v {
        None => "–".into(),
        Some(v) if v.is_infinite() => "not reached".into(),
        Some(v) => format!("{v:.digits$}"),
    }
}

/// A figure that must be no more than A's plus `more`.
/// How those a figure couldn't be read for yet are told beside it.
fn not_due(n: usize) -> String {
    if n == 0 {
        String::new()
    } else {
        format!("; {n} not yet due when the run ended")
    }
}

fn at_most(x: Option<f64>, a: Option<f64>, more: f64, what: &str) -> Verdict {
    match (x, a) {
        (Some(x), Some(a)) if a.is_finite() => Verdict::of(x <= a + more),
        (Some(_), Some(_)) => Verdict::Inconclusive(format!("A's {what} wasn't reached")),
        _ => lacking(what),
    }
}

/// `x`'s marks against `a`, the run of today's rules beside it.
pub fn marks(x: &Figures, a: &Figures) -> Vec<Mark> {
    let mut out = Vec::new();
    let mut push =
        |group, what: &str, held_to: String, read: String, a: Option<String>, verdict| {
            out.push(Mark {
                group,
                what: what.into(),
                held_to,
                read,
                a,
                verdict,
            });
        };
    let share = |of: Option<Of>| of.and_then(|o| o.share());
    let shown = |of: Option<Of>| of.map_or("–".into(), |o| o.show());

    push(
        "Peer-list stability",
        "Peers taken in from outside, a node a day, over the last two days",
        format!("at most {TAKEN_IN_MOST:.0}"),
        format!("{:.0}", x.taken_in),
        Some(format!("{:.0}", a.taken_in)),
        Verdict::of(x.taken_in <= TAKEN_IN_MOST),
    );
    push(
        "Newcomer inclusion",
        "Subscribers on 5 lists or fewer at the end",
        format!("at most {:.0}%", 100.0 * FEW_LISTS_SHARE),
        x.few_lists.show(),
        Some(a.few_lists.show()),
        match x.few_lists.share() {
            Some(s) => Verdict::of(s <= 100.0 * FEW_LISTS_SHARE),
            None => lacking("subscribers"),
        },
    );
    push(
        "Newcomer inclusion",
        "Late joiners on more than 5 lists 48 hours after joining",
        "at least 22 of 25".into(),
        shown(x.late_included) + &not_due(x.late_not_due),
        Some(shown(a.late_included) + &not_due(a.late_not_due)),
        match x.late_included {
            _ if x.late_not_due > 0 => Verdict::Inconclusive(format!(
                "the run ended within 48 hours of {} late joiner(s) joining",
                x.late_not_due
            )),
            Some(o) if o.of > 0 => Verdict::of(o.n as f64 >= LATE_INCLUDED * o.of as f64),
            _ => lacking("late joiners"),
        },
    );
    push(
        "Newcomer inclusion",
        "Newcomers with 3 peers within a day",
        "every one, as now".into(),
        x.newcomers_with_peers.show() + &not_due(x.newcomers_not_due),
        Some(a.newcomers_with_peers.show() + &not_due(a.newcomers_not_due)),
        if x.newcomers_with_peers.n < x.newcomers_with_peers.of {
            Verdict::Missed
        } else if x.newcomers_not_due > 0 {
            Verdict::Inconclusive(format!(
                "the run ended in the first day of {} newcomer(s) without 3 peers yet",
                x.newcomers_not_due
            ))
        } else {
            Verdict::Met
        },
    );
    push(
        "Membership",
        "Members at hour 120, of those who joined on day 0",
        format!("at least {MEMBERS_ABOVE_A:.0} points above A"),
        shown(x.members),
        Some(shown(a.members)),
        match (share(x.members), share(a.members)) {
            (Some(x), Some(a)) => Verdict::of(x >= a + MEMBERS_ABOVE_A),
            _ => lacking("members at hour 120"),
        },
    );
    push(
        "Membership",
        "Days credited without work asked for, lacked and checked",
        "none".into(),
        x.credits.as_ref().map_or("–".into(), |c| {
            format!(
                "{} of {} credited days",
                c.wrong_days,
                c.wrong_days + c.allowed_days
            )
        }),
        None,
        match &x.credits {
            Some(c) if c.allowed_days + c.wrong_days == 0 => {
                Verdict::Inconclusive("no day was credited".into())
            }
            Some(c) => Verdict::of(c.wrong_days == 0),
            None => lacking("judgement of the credited days"),
        },
    );
    push(
        "Author's upload",
        "Alice's share of the file bytes, on the last day",
        "no higher than A's (the founder's mark, 10%, is reported)".into(),
        format!("{}%", num(x.alice_share, 1)),
        Some(format!("{}%", num(a.alice_share, 1))),
        at_most(x.alice_share, a.alice_share, 0.0, "share of the file bytes"),
    );
    for (what, xv, av) in [
        ("median", x.reach_median, a.reach_median),
        ("90th percentile", x.reach_p90, a.reach_p90),
    ] {
        push(
            "Distribution speed",
            &format!("Minutes for a post to reach 95%, {what}"),
            format!("at most {REACH_MORE_MIN:.0} more than A"),
            num(xv, 0),
            Some(num(av, 0)),
            at_most(xv, av, REACH_MORE_MIN, "time to 95%"),
        );
    }
    for (what, xv, av) in [
        (
            "The community protocol's connections",
            x.connections,
            a.connections,
        ),
        ("Failed asks", x.failed_asks, a.failed_asks),
    ] {
        push(
            "Overhead",
            &format!("{what}, a subscriber a day, over the last two days"),
            format!("at most {:.0}% over A", 100.0 * OVERHEAD_OVER),
            format!("{xv:.0}"),
            Some(format!("{av:.0}")),
            Verdict::of(xv <= av * (1.0 + OVERHEAD_OVER)),
        );
    }
    push(
        "Concentration",
        "File bytes sent by the busiest tenth, authors apart",
        format!("at most {TENTH_ABOVE_A:.0} points above A"),
        format!("{}%", num(x.busiest_tenth, 1)),
        Some(format!("{}%", num(a.busiest_tenth, 1))),
        at_most(
            x.busiest_tenth,
            a.busiest_tenth,
            TENTH_ABOVE_A,
            "busiest tenth",
        ),
    );
    // The three of 2026-12-23.
    push(
        "Nobody to pull from",
        "Days' ends at which a subscriber has no usable peer, after its first day",
        "no more than in A (none is the aim)".into(),
        x.no_usable.map_or("–".into(), |n| n.to_string()),
        Some(a.no_usable.map_or("–".into(), |n| n.to_string())),
        match (x.no_usable, a.no_usable) {
            (Some(x), Some(a)) => Verdict::of(x <= a),
            _ => lacking("lists at the days' ends"),
        },
    );
    push(
        "Posts received",
        "Subscribers holding under 95% of the posts published while they were subscribed",
        "no more than in A (none is the aim)".into(),
        shown(x.few_posts),
        Some(shown(a.few_posts)),
        match (x.few_posts, a.few_posts) {
            (Some(x), Some(a)) => Verdict::of(x.n <= a.n),
            _ => lacking("record of who holds which post"),
        },
    );
    push(
        "Posts heard",
        "Notes held by 95% of the subscribers within 6 hours",
        "at least 45 of 50".into(),
        x.heard.map_or("–".into(), |h| {
            format!(
                "{}; late joiners' {}, day 0's {}",
                h.all.show(),
                h.late.show(),
                h.day0.show()
            )
        }),
        Some(a.heard.map_or("–".into(), |h| h.all.show())),
        match x.heard {
            Some(h) if h.missed > 0 => {
                Verdict::Inconclusive(format!("{} of the notes weren't published", h.missed))
            }
            Some(h) if h.all.of > 0 => Verdict::of(h.all.n as f64 >= HEARD_SHARE * h.all.of as f64),
            _ => lacking("notes"),
        },
    );
    out
}

/// The requirement for slower, reliable nodes, for `x` against `a`: for
/// each of its three figures, the slow nodes are no worse off than the
/// same nodes in A, and the rest lead them by at most 10 points more than
/// in A. A variant that uses quality must have tested it: half of the slow
/// nodes found slow by a peer.
pub fn slow_requirement(x: &Figures, a: &Figures) -> (Vec<Mark>, Verdict) {
    let (Some(xs), Some(als)) = (&x.slow, &a.slow) else {
        return (Vec::new(), lacking("slow lines"));
    };
    let mut out = Vec::new();
    let mut all = Vec::new();
    for (what, xv, av) in [
        ("Members at hour 120", xs.members, als.members),
        ("On more than 5 lists at the end", xs.included, als.included),
        (
            "Credited with work on 3 days or more",
            xs.taking_part,
            als.taking_part,
        ),
    ] {
        let figures = (xv.0.share(), xv.1.share(), av.0.share(), av.1.share());
        let (not_worse, not_behind) = match figures {
            (Some(xs), Some(xr), Some(a_s), Some(ar)) => (
                Verdict::of(xs >= a_s),
                Verdict::of(xr - xs <= ar - a_s + SLOW_BEHIND_MORE),
            ),
            _ => (lacking("slow nodes"), lacking("slow nodes")),
        };
        out.push(Mark {
            group: "Slower, reliable nodes",
            what: format!("{what}: not worse than today"),
            held_to: "no lower than the same nodes in A".into(),
            read: xv.0.show(),
            a: Some(av.0.show()),
            verdict: not_worse.clone(),
        });
        out.push(Mark {
            group: "Slower, reliable nodes",
            what: format!("{what}: not left behind"),
            held_to: format!(
                "the rest lead them by at most {SLOW_BEHIND_MORE:.0} points more than in A"
            ),
            read: format!(
                "{} points (the rest: {})",
                num(figures.1.zip(figures.0).map(|(r, s)| r - s), 1),
                xv.1.show()
            ),
            a: Some(format!(
                "{} points (the rest: {})",
                num(figures.3.zip(figures.2).map(|(r, s)| r - s), 1),
                av.1.show()
            )),
            verdict: not_behind.clone(),
        });
        all.push(not_worse);
        all.push(not_behind);
    }
    // A node measures its peers' quality only with kept places on.
    let uses_quality = x.variant.is_some_and(Variant::kept_places);
    let tested = 2 * xs.found_slow >= xs.nodes && xs.nodes > 0;
    let found = |f: &Figures, s: &SlowFigures| {
        if f.variant.is_some_and(Variant::kept_places) {
            Of::new(s.found_slow, s.nodes).show()
        } else {
            "not measured: kept places are off".into()
        }
    };
    out.push(Mark {
        group: "Slower, reliable nodes",
        what: "The slow nodes a peer's list ever found slow".into(),
        held_to: if uses_quality {
            "at least half, or the requirement wasn't tested".into()
        } else {
            "reported: this variant doesn't use quality".into()
        },
        read: found(x, xs),
        a: Some(found(a, als)),
        verdict: if !uses_quality || tested {
            Verdict::Met
        } else {
            Verdict::Inconclusive("fewer than half were found slow".into())
        },
    });
    let overall = if all.contains(&Verdict::Missed) {
        Verdict::Missed
    } else if uses_quality && !tested {
        Verdict::Inconclusive(
            "fewer than half of the slow nodes were ever found slow by a peer, so the \
             requirement wasn't tested"
                .into(),
        )
    } else if let Some(v) = all.iter().find(|v| matches!(v, Verdict::Inconclusive(_))) {
        v.clone()
    } else {
        Verdict::Met
    };
    (out, overall)
}

/// Whether `x` qualifies: every mark met, and the requirement for slower
/// nodes. An inconclusive mark doesn't count as met.
pub fn qualifies(marks: &[Mark], requirement: &Verdict) -> bool {
    marks.iter().all(|m| m.verdict == Verdict::Met) && *requirement == Verdict::Met
}

/// The variant chosen among those that qualify, by the order fixed on
/// 2026-12-21: C, then B, then D.
pub fn chosen(qualifying: &[Variant]) -> Option<Variant> {
    Variant::CHOSEN_IN
        .into_iter()
        .find(|v| qualifying.contains(v))
}

/// How a run's settings are told in a report: everything the experiment
/// sets, as the run recorded it.
pub fn settings_text(saved: &Saved) -> String {
    let mut out = String::new();
    let Some(p) = &saved.places else {
        return "A run of part 8 as is, without the comparison's additions.\n".into();
    };
    let on = |b: bool| if b { "on" } else { "off" };
    let n = &p.numbers;
    let _ = writeln!(
        out,
        "- **Variant {}**, {}: kept places **{}**, introducing again **{}**, as {} node(s) of the run told on starting{}. The asker rule of 2026-12-23: {}.",
        p.plan.variant.to_string().to_uppercase(),
        p.plan.variant.what(),
        on(n.kept_places),
        on(n.reintroduce),
        p.nodes_telling,
        if p.nodes_telling_otherwise.is_empty() {
            ", and none told otherwise".to_string()
        } else {
            format!(
                "; **{} told otherwise**: {}",
                p.nodes_telling_otherwise.len(),
                p.nodes_telling_otherwise.join(", ")
            )
        },
        p.asker_rule,
    );
    let _ = writeln!(
        out,
        "- **The world:** seed {}, {} subscribers, {} days, test clock from {}. {}. Every wait for a peer that doesn't answer is capped at {} ms.",
        saved.seed,
        saved.subscribers,
        saved.days,
        osp_proto::rfc3339_from_ms(saved.hour0_ms.max(0) as u64),
        saved.media.describe(),
        saved.wait_ms,
    );
    let _ = writeln!(
        out,
        "- **Late joiners:** {} during day {}, {} to {}. Their lists are counted {} hours after each joins.",
        p.roles.late.len(),
        p.plan.late_day,
        p.roles
            .late
            .first()
            .map_or("–".into(), |&n| growth::name(n)),
        p.roles.late.last().map_or("–".into(), |&n| growth::name(n)),
        p.plan.listed_after_h,
    );
    let _ = writeln!(
        out,
        "- **Slower lines:** {} subscribers of day 0, none an author: {} Mbit/s each way and {} ms more delay each way, their node's own upload cap {} Mbit/s as every node's.",
        p.roles.slow.len(),
        p.plan.slow_mbps,
        p.plan.slow_delay_ms,
        p.upload_mbps,
    );
    if p.plan.notes {
        let _ = writeln!(
            out,
            "- **Notes:** each late joiner {} hours after joining, and {} subscribers of day 0 at hour {} ({} of them on slow lines). Published: {}; not published: {}.",
            p.plan.note_after_h,
            p.roles.note_day0.len(),
            p.plan.notes_hour,
            p.roles
                .note_day0
                .iter()
                .filter(|n| p.roles.slow.contains(n))
                .count(),
            p.posts.iter().filter(|x| x.note.is_some()).count(),
            p.notes_missed.len(),
        );
    } else {
        let _ = writeln!(out, "- **Notes:** none.");
    }
    let _ = writeln!(
        out,
        "- **Part 1's numbers** (starting values): {} places a list, at most {} kept; an open place lasts {} h, or until {} pulls in a row go unanswered; proved by {} answers and 3 in 4 of the pulls tried; {} kept places change hands a day, among peers kept {} h or more; a kept peer silent for {} h gives up its place, and one with nothing new in {} h goes first; {} of a day's 8 referrals from open places; slow is {} times worse than the middle of a list, from {} measurements on 2 days, with {} peers for a middle.",
        n.list_places,
        n.kept_places_most,
        n.open_for_h,
        n.silent_pulls,
        n.proven_answers,
        n.changes_a_day,
        n.drawn_after_h,
        n.silent_after_h,
        n.nothing_new_for_h,
        n.referrals_from_open,
        n.slow_by,
        n.enough_measures,
        n.middle_of,
    );
    let _ = writeln!(
        out,
        "- **Part 2's numbers** (starting values): a sign holds {} h, two empty answers {} h apart confirm; judged on signs from half the peers, at least {}, and {} always enough, with {} peers or more; overlooked under {} that count it and under a quarter of the clear signs; {} peers told a turn, then waits of {:?} h; at most {} introductions a community a day and {} on the node; {} strangers taken a day, the last {} for nodes off the list for {} h, {} remembered.",
        n.sign_for_h,
        n.empty_apart_h,
        n.fewest_signs,
        n.well_counted,
        n.fewest_peers,
        n.well_counted,
        n.told_a_turn,
        n.waits_h,
        n.most_a_day,
        n.most_a_day_on_node,
        n.strangers_a_day,
        n.kept_for_new,
        n.let_go_for_h,
        n.let_go_kept,
    );
    out
}

fn reported(out: &mut String, runs: &BTreeMap<Variant, Figures>) {
    let _ = writeln!(out, "\n## Reported beside the marks, not marked\n");
    let _ = write!(out, "| |");
    for v in runs.keys() {
        let _ = write!(out, " {} |", v.to_string().to_uppercase());
    }
    let _ = writeln!(out, "\n| --- |{}", " --- |".repeat(runs.len()));
    let mut row = |what: &str, cell: &dyn Fn(&Figures) -> String| {
        let _ = write!(out, "| {what} |");
        for f in runs.values() {
            let _ = write!(out, " {} |", cell(f));
        }
        let _ = writeln!(out);
    };
    row("Announcements dropped", &|f| f.announcements_dropped.show());
    row("Asks for referrals answered empty", &|f| {
        f.asks_empty.show()
    });
    row("Pairs of nodes that count each other, at the end", &|f| {
        f.mutual_pairs.map_or("–".into(), |n| n.to_string())
    });
    row("Pairs that work together on 3 days", &|f| {
        f.pairs_3_days.to_string()
    });
    row(
        "Of those, held by the busiest tenth of the nodes credited",
        &|f| format!("{}%", num(f.pairs_3_days_tenth, 1)),
    );
    row(
        "Late joiners who became members: hours from joining",
        &|f| match f.late_member_hours.as_slice() {
            [] => "none".into(),
            h => format!(
                "{} of them, the first after {} h, the median after {} h",
                h.len(),
                h[0],
                h[h.len() / 2]
            ),
        },
    );
    row(
        "Kept places the slow nodes hold, of all kept places",
        &|f| f.slow.map_or("–".into(), |s| s.kept_places.show()),
    );
    row(
        "Open places the slow nodes hold, of all open places",
        &|f| f.slow.map_or("–".into(), |s| s.open_places.show()),
    );
    row("An even share for the slow nodes", &|f| {
        f.slow.map_or("–".into(), |s| {
            pct(s.nodes, f.subscribers.saturating_sub(1))
        })
    });
    row(
        "Files from kept places / open places / nodes on no place",
        &|f| {
            f.served_by_place
                .map_or("–".into(), |[k, o, n]| format!("{k} / {o} / {n}"))
        },
    );
    row("Downloads' connections, a subscriber a day", &|f| {
        format!("{:.0}", f.download_connections)
    });
    row("Introductions taken / turned away", &|f| {
        format!(
            "{} / {}",
            f.introductions_taken, f.introductions_turned_away
        )
    });
    row("Introductions sent for being overlooked", &|f| {
        f.overlooked_told.to_string()
    });
    row("Peers moved to a kept place", &|f| {
        f.kept_changes.to_string()
    });
    row("Rounds in which leads waited for an open place", &|f| {
        f.leads_held_rounds.to_string()
    });
    row("Who counts it, read right: counts / doesn't", &|f| {
        f.signs.map_or("–".into(), |s| {
            format!(
                "{} / {}",
                Of::new(s.counts_right, s.counts_right + s.counts_wrong).show(),
                Of::new(s.not_right, s.not_right + s.not_wrong).show()
            )
        })
    });
    row("Peers it couldn't tell of", &|f| {
        f.signs.map_or("–".into(), |s| {
            Of::new(
                s.uncertain,
                s.uncertain + s.counts_right + s.counts_wrong + s.not_right + s.not_wrong,
            )
            .show()
        })
    });
    row("Days' ends a node was judged / found overlooked", &|f| {
        f.signs
            .map_or("–".into(), |s| format!("{} / {}", s.judged, s.overlooked))
    });
    row(
        "Peers gone from a list by the next day's end, a node a day: kept / open",
        &|f| format!("{} / {}", num(f.left_kept, 1), num(f.left_open, 1)),
    );
    row(
        "Median hours a peer had held its place at the end: kept / open",
        &|f| format!("{} / {}", num(f.kept_hours, 0), num(f.open_hours, 0)),
    );
    row(
        "Subscribers on slow lines holding under 95% of the posts",
        &|f| f.few_posts_slow.map_or("–".into(), |o| o.show()),
    );
    row("Notes of day 0 from slow lines that were heard", &|f| {
        f.heard.map_or("–".into(), |h| h.slow_authors.show())
    });
    row(
        "Nodes with nobody to pull from at a day's end: node, day, lists it was on",
        &|f| match f.no_usable_who.as_slice() {
            [] => "none".into(),
            who => who
                .iter()
                .take(12)
                .map(|(n, d, l)| format!("{} day {d} on {l}", growth::name(*n)))
                .collect::<Vec<_>>()
                .join("; "),
        },
    );
    row("Askers taken as leads", &|_| {
        "the rule isn't in this binary".into()
    });
    row("Credited days that rest on a note's record alone", &|f| {
        f.credits
            .as_ref()
            .map_or("–".into(), |c| c.days_on_a_note_alone.to_string())
    });
    row(
        "Notes' records as work: from their author's node / carried by another",
        &|f| {
            f.credits.as_ref().map_or("–".into(), |c| {
                format!("{} / {}", c.note_items_own, c.note_items_carried)
            })
        },
    );
    row("Wall time, hours; peak memory, GiB", &|f| {
        format!("{:.1}; {:.1}", f.wall_hours, f.peak_gib)
    });
}

/// The variants run under `dir`, each in a directory named for it, read
/// from their files.
pub fn read_variants(dir: &Path) -> Result<BTreeMap<Variant, (Saved, Figures)>> {
    let mut runs = BTreeMap::new();
    for v in Variant::ALL {
        let d = dir.join(v.to_string());
        if !d.join("saved.json").exists() {
            continue;
        }
        let run = read_run(&d)?;
        let places = run
            .saved
            .places
            .as_ref()
            .with_context(|| format!("{} isn't a run of the comparison", d.display()))?;
        anyhow::ensure!(
            places.plan.variant == v,
            "{} holds variant {}",
            d.display(),
            places.plan.variant
        );
        let figures = figures_of(&run);
        runs.insert(v, (run.saved, figures));
    }
    Ok(runs)
}

/// Whether two runs are of one world: the seed, the size, the days, the
/// clock, the media and the three additions, the variant apart.
fn same_world(a: &Saved, b: &Saved) -> Vec<String> {
    let mut differ = Vec::new();
    let mut check = |what: &str, same: bool| {
        if !same {
            differ.push(what.to_string());
        }
    };
    check("the seed", a.seed == b.seed);
    check("the subscribers", a.subscribers == b.subscribers);
    check("the days", a.days == b.days);
    // The test clock runs while the first nodes start: hour 0 is moments
    // after the start that was set, and everything after is set from it.
    check(
        "the clock's start",
        (a.hour0_ms - b.hour0_ms).abs() < MINUTE_MS,
    );
    check("the media", a.media == b.media);
    check(
        "the wait for a peer that doesn't answer",
        a.wait_ms == b.wait_ms,
    );
    let joins = |s: &Saved| -> Vec<(usize, i64, usize)> {
        s.newcomers
            .iter()
            .map(|(n, c)| (*n, c.joined_hour, c.contact))
            .collect()
    };
    check(
        "when each subscriber joined, and through whom",
        joins(a) == joins(b),
    );
    if let (Some(x), Some(y)) = (&a.places, &b.places) {
        check("who is late, slow and writes a note", x.roles == y.roles);
        check(
            "the plan",
            Plan {
                variant: Variant::A,
                ..x.plan
            } == Plan {
                variant: Variant::A,
                ..y.plan
            },
        );
        let numbers = |n: &ComparisonNumbers| ComparisonNumbers {
            kept_places: false,
            reintroduce: false,
            ..n.clone()
        };
        check(
            "the amendment's numbers",
            numbers(&x.numbers) == numbers(&y.numbers),
        );
    }
    differ
}

/// The comparison's report from the variants under `dir`: each one's
/// settings as recorded, B, C and D each judged against A, and the variant
/// the fixed order chooses.
pub fn compare(dir: &Path) -> Result<String> {
    let runs = read_variants(dir)?;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# The comparison of ADR 0047's amendment of 2026-12-21: kept places, and an overlooked node\n"
    );
    if runs.is_empty() {
        let _ = writeln!(out, "No runs under {}.", dir.display());
        return Ok(out);
    }
    let _ = writeln!(out, "## The settings of each run, as it recorded them\n");
    for (saved, _) in runs.values() {
        out.push_str(&settings_text(saved));
        let _ = writeln!(out);
    }
    let Some((a_saved, a)) = runs.get(&Variant::A) else {
        let _ = writeln!(
            out,
            "**No run of variant A here: nothing is judged.** The marks are against today's rules run beside the others."
        );
        return Ok(out);
    };
    // A variant whose world isn't A's is shown, and can't qualify.
    let mut other_world = BTreeSet::new();
    for (v, (saved, _)) in &runs {
        let differ = same_world(a_saved, saved);
        if !differ.is_empty() {
            other_world.insert(*v);
            let _ = writeln!(
                out,
                "**Variant {}'s world isn't A's: {} differ. Its marks against A aren't a comparison, and it can't qualify.**\n",
                v.to_string().to_uppercase(),
                differ.join(", ")
            );
        }
    }
    let mut qualifying = Vec::new();
    for (v, (_, x)) in runs.iter().filter(|(v, _)| **v != Variant::A) {
        let marks = marks(x, a);
        let (slow, requirement) = slow_requirement(x, a);
        let _ = writeln!(
            out,
            "## Variant {}, {}\n",
            v.to_string().to_uppercase(),
            v.what()
        );
        let _ = writeln!(out, "| | Mark | This run | A | |");
        let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
        for m in marks.iter().chain(&slow) {
            let _ = writeln!(
                out,
                "| **{}:** {} | {} | {} | {} | {} |",
                m.group,
                m.what,
                m.held_to,
                m.read,
                m.a.as_deref().unwrap_or("–"),
                m.verdict.words()
            );
        }
        let missed = marks
            .iter()
            .filter(|m| m.verdict == Verdict::Missed)
            .count();
        let open = marks
            .iter()
            .filter(|m| matches!(m.verdict, Verdict::Inconclusive(_)))
            .count();
        let _ = writeln!(
            out,
            "\n- The requirement for slower, reliable nodes: {}.",
            requirement.words()
        );
        let ok = qualifies(&marks, &requirement) && !other_world.contains(v);
        let _ = writeln!(
            out,
            "- **Variant {} {}:** {} of {} marks met, {missed} missed, {open} inconclusive.",
            v.to_string().to_uppercase(),
            if other_world.contains(v) {
                "doesn't qualify, as its world isn't A's"
            } else if ok {
                "qualifies"
            } else {
                "doesn't qualify"
            },
            marks.iter().filter(|m| m.verdict == Verdict::Met).count(),
            marks.len(),
        );
        if ok {
            qualifying.push(*v);
        }
    }
    let figures: BTreeMap<Variant, Figures> =
        runs.iter().map(|(v, (_, f))| (*v, f.clone())).collect();
    let _ = writeln!(out, "\n## How it's read\n");
    let effect = |x: Option<f64>, a: Option<f64>| x.zip(a).map(|(x, a)| x - a);
    for (what, of, chance) in [
        (
            "subscribers on 5 lists or fewer",
            (&|f: &Figures| f.few_lists.share()) as &dyn Fn(&Figures) -> Option<f64>,
            CHANCE_FEW_LISTS,
        ),
        (
            "members at hour 120",
            &|f: &Figures| f.members.and_then(|m| m.share()),
            CHANCE_MEMBERS,
        ),
    ] {
        let diff = |v: Variant| figures.get(&v).and_then(|f| effect(of(f), of(a)));
        let (b, c, d) = (diff(Variant::B), diff(Variant::C), diff(Variant::D));
        let together = d.zip(b).zip(c).map(|((d, b), c)| d - b - c);
        let _ = writeln!(
            out,
            "- **Points of {what}:** retention's effect (B less A) {}, reintroduction's (C less A) {}, and what they do only together (D less A, less both) {}. A difference within {chance:.0} points isn't read as an effect: two runs of one seed differ by that much.",
            num(b, 1),
            num(c, 1),
            num(together, 1),
        );
    }
    let missing: Vec<String> = Variant::ALL
        .into_iter()
        .filter(|v| !runs.contains_key(v))
        .map(|v| v.to_string().to_uppercase())
        .collect();
    let _ = writeln!(
        out,
        "- **Chosen, by the order fixed on 2026-12-21 (C, then B, then D):** {}{}",
        match chosen(&qualifying) {
            Some(v) => format!(
                "variant {}, the simplest of those that qualify ({}).",
                v.to_string().to_uppercase(),
                qualifying
                    .iter()
                    .map(|v| v.to_string().to_uppercase())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            None => "none: no variant meets every mark and the requirement for slower nodes. There is no second step, and the results go to the maintainer.".into(),
        },
        if missing.is_empty() {
            String::new()
        } else {
            format!(" **Not run here: {}. Nothing is chosen until all four are.**", missing.join(", "))
        }
    );
    reported(&mut out, &figures);
    Ok(out)
}

/// A run's own report of the comparison's side: its settings and its
/// figures, with nothing judged, since a mark needs A beside it.
pub fn run_report(dir: &Path) -> Result<String> {
    let run = read_run(dir)?;
    let f = figures_of(&run);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "\n## The comparison of 2026-12-21: this run's settings and figures\n"
    );
    out.push_str(&settings_text(&run.saved));
    let _ = writeln!(
        out,
        "\nNothing is judged here: the marks are against variant A, run beside this one (`osp-hosting places-table`).\n"
    );
    let mut only = BTreeMap::new();
    only.insert(f.variant.unwrap_or(Variant::A), f.clone());
    let _ = writeln!(out, "| | This run |\n| --- | --- |");
    let shown = |of: Option<Of>| of.map_or("–".into(), |o| o.show());
    for (what, read) in [
        (
            "Peers taken in from outside, a node a day, last two days",
            format!("{:.0}", f.taken_in),
        ),
        (
            "Subscribers on 5 lists or fewer at the end",
            f.few_lists.show(),
        ),
        (
            "Late joiners on more than 5 lists after 48 hours",
            shown(f.late_included) + &not_due(f.late_not_due),
        ),
        (
            "Newcomers with 3 peers within a day",
            f.newcomers_with_peers.show() + &not_due(f.newcomers_not_due),
        ),
        ("Members at hour 120, of day 0's", shown(f.members)),
        (
            "Credited days the rules don't allow",
            f.credits.as_ref().map_or("not judged yet".into(), |c| {
                format!("{} of {}", c.wrong_days, c.wrong_days + c.allowed_days)
            }),
        ),
        (
            "Alice's share of the last day's file bytes",
            format!("{}%", num(f.alice_share, 1)),
        ),
        (
            "Minutes for a post to reach 95%: median / 90th",
            format!("{} / {}", num(f.reach_median, 0), num(f.reach_p90, 0)),
        ),
        (
            "The community protocol's connections / failed asks, a subscriber a day",
            format!("{:.0} / {:.0}", f.connections, f.failed_asks),
        ),
        (
            "File bytes sent by the busiest tenth",
            format!("{}%", num(f.busiest_tenth, 1)),
        ),
        (
            "Days' ends with no usable peer",
            f.no_usable.map_or("–".into(), |n| n.to_string()),
        ),
        (
            "Subscribers holding under 95% of the posts",
            shown(f.few_posts),
        ),
        ("Notes heard", f.heard.map_or("–".into(), |h| h.all.show())),
        (
            "Slow nodes a peer's list ever found slow",
            match f.slow {
                Some(s) if f.variant.is_some_and(Variant::kept_places) => {
                    Of::new(s.found_slow, s.nodes).show()
                }
                Some(_) => "not measured: kept places are off".into(),
                None => "–".into(),
            },
        ),
    ] {
        let _ = writeln!(out, "| {what} | {read} |");
    }
    reported(&mut out, &only);
    if let Some(c) = &f.credits
        && !c.wrong_first.is_empty()
    {
        let _ = writeln!(out, "\nCredited days the rules don't allow, the first:\n");
        for w in &c.wrong_first {
            let _ = writeln!(out, "- {w}");
        }
    }
    Ok(out)
}

/// Writes what the comparison adds to a finished run under `dir`: the
/// judgement of its credited days and its figures. The run's own files
/// are read and not changed.
pub fn after_run(dir: &Path) -> Result<String> {
    let credits = credits(dir)?;
    let mut out = std::fs::File::create(dir.join("credits.json"))?;
    out.write_all(serde_json::to_string_pretty(&credits)?.as_bytes())?;
    let figures = figures(dir)?;
    std::fs::write(
        dir.join("figures.json"),
        serde_json::to_string_pretty(&figures)?,
    )?;
    run_report(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_variant_sets_both_switches() {
        let set: Vec<(bool, bool)> = Variant::ALL
            .into_iter()
            .map(|v| (v.kept_places(), v.reintroduce()))
            .collect();
        assert_eq!(
            set,
            [(false, false), (true, false), (false, true), (true, true)]
        );
        for v in Variant::ALL {
            assert_eq!(v.to_string().parse::<Variant>().unwrap(), v);
            assert_eq!(v.to_string().to_uppercase().parse::<Variant>().unwrap(), v);
        }
        assert!("e".parse::<Variant>().is_err());
    }

    /// Who is late, slow and writes a note depends on the seed and the
    /// sizes alone: the same in every variant, no author or late joiner
    /// among the slow or the note writers of day 0.
    #[test]
    fn the_roles_are_the_same_in_every_variant() {
        let roles: Vec<Roles> = Variant::ALL
            .into_iter()
            .map(|v| Roles::drawn(SEED, SUBSCRIBERS, &Plan::approved(v)).unwrap())
            .collect();
        assert!(roles.windows(2).all(|w| w[0] == w[1]));
        let r = &roles[0];
        assert_eq!(
            (r.late.len(), r.slow.len(), r.note_day0.len()),
            (25, 50, 25)
        );
        assert_eq!(r.late, (226..=250).collect::<Vec<_>>());
        for n in r.slow.iter().chain(&r.note_day0) {
            assert!(*n > TOM && *n <= 225, "{n}");
        }
        assert_eq!(r.posters(&Plan::approved(Variant::A)).len(), 50);
        // Another seed draws others.
        let other = Roles::drawn(SEED + 1, SUBSCRIBERS, &Plan::approved(Variant::A)).unwrap();
        assert_ne!(other.slow, r.slow);
        // Too small a world for the plan is refused.
        assert!(Roles::drawn(SEED, 40, &Plan::approved(Variant::A)).is_err());
    }

    fn figures(variant: Variant) -> Figures {
        let of = |n, of| Of::new(n, of);
        Figures {
            variant: Some(variant),
            subscribers: 250,
            taken_in: 120.0,
            few_lists: of(100, 250),
            late_included: Some(of(5, 25)),
            newcomers_with_peers: of(250, 250),
            members: Some(of(110, 220)),
            credits: Some(Credits {
                allowed_days: 1_000,
                ..Credits::default()
            }),
            alice_share: Some(18.0),
            reach_median: Some(36.0),
            reach_p90: Some(36.0),
            connections: 1_950.0,
            failed_asks: 52.0,
            busiest_tenth: Some(24.0),
            slow: Some(SlowFigures {
                nodes: 50,
                found_slow: 40,
                members: (of(20, 50), of(90, 170)),
                included: (of(25, 50), of(110, 170)),
                taking_part: (of(30, 50), of(120, 170)),
                ..SlowFigures::default()
            }),
            no_usable: Some(0),
            few_posts: Some(of(3, 250)),
            heard: Some(Heard {
                all: of(20, 50),
                ..Heard::default()
            }),
            ..Figures::default()
        }
    }

    fn good(variant: Variant) -> Figures {
        let of = |n, of| Of::new(n, of);
        Figures {
            taken_in: 18.0,
            few_lists: of(20, 250),
            late_included: Some(of(23, 25)),
            members: Some(of(150, 220)),
            heard: Some(Heard {
                all: of(46, 50),
                ..Heard::default()
            }),
            ..figures(variant)
        }
    }

    fn verdict<'a>(marks: &'a [Mark], what: &str) -> &'a Verdict {
        &marks
            .iter()
            .find(|m| m.what.starts_with(what))
            .unwrap_or_else(|| panic!("no mark {what}"))
            .verdict
    }

    /// A itself misses the fixed marks, as today's rules do in the saved
    /// runs; a variant that meets every one qualifies.
    #[test]
    fn a_variant_is_judged_against_a_and_the_fixed_numbers() {
        let a = figures(Variant::A);
        let d = good(Variant::D);
        let marks = marks(&d, &a);
        assert!(
            marks.iter().all(|m| m.verdict == Verdict::Met),
            "{marks:#?}"
        );
        let (_, requirement) = slow_requirement(&d, &a);
        assert_eq!(requirement, Verdict::Met);
        assert!(qualifies(&marks, &requirement));

        // Each mark at its edge.
        let edge = |change: &dyn Fn(&mut Figures), what: &str, expect: Verdict| {
            let mut x = good(Variant::D);
            change(&mut x);
            assert_eq!(*verdict(&super::marks(&x, &a), what), expect, "{what}");
        };
        edge(&|x| x.taken_in = 20.0, "Peers taken in", Verdict::Met);
        edge(&|x| x.taken_in = 20.6, "Peers taken in", Verdict::Missed);
        edge(
            &|x| x.few_lists = Of::new(25, 250),
            "Subscribers on 5",
            Verdict::Met,
        );
        edge(
            &|x| x.few_lists = Of::new(26, 250),
            "Subscribers on 5",
            Verdict::Missed,
        );
        edge(
            &|x| x.late_included = Some(Of::new(22, 25)),
            "Late joiners",
            Verdict::Met,
        );
        edge(
            &|x| x.late_included = Some(Of::new(21, 25)),
            "Late joiners",
            Verdict::Missed,
        );
        edge(
            &|x| x.newcomers_with_peers = Of::new(249, 250),
            "Newcomers with 3",
            Verdict::Missed,
        );
        // One whose time hadn't come when the run ended is neither: the
        // mark can't be read.
        edge(
            &|x| {
                x.late_included = Some(Of::new(20, 20));
                x.late_not_due = 5;
            },
            "Late joiners",
            Verdict::Inconclusive(
                "the run ended within 48 hours of 5 late joiner(s) joining".into(),
            ),
        );
        edge(
            &|x| {
                x.newcomers_with_peers = Of::new(245, 245);
                x.newcomers_not_due = 5;
            },
            "Newcomers with 3",
            Verdict::Inconclusive(
                "the run ended in the first day of 5 newcomer(s) without 3 peers yet".into(),
            ),
        );
        edge(
            &|x| {
                x.newcomers_with_peers = Of::new(244, 245);
                x.newcomers_not_due = 5;
            },
            "Newcomers with 3",
            Verdict::Missed,
        );
        // 110 of 220 in A is 50%: 65% is 143.
        edge(
            &|x| x.members = Some(Of::new(143, 220)),
            "Members at hour",
            Verdict::Met,
        );
        edge(
            &|x| x.members = Some(Of::new(142, 220)),
            "Members at hour",
            Verdict::Missed,
        );
        edge(
            &|x| x.credits.as_mut().unwrap().wrong_days = 1,
            "Days credited",
            Verdict::Missed,
        );
        edge(
            &|x| x.alice_share = Some(18.1),
            "Alice's share",
            Verdict::Missed,
        );
        edge(
            &|x| x.reach_p90 = Some(42.0),
            "Minutes for a post to reach 95%, 90th",
            Verdict::Met,
        );
        edge(
            &|x| x.reach_p90 = Some(43.0),
            "Minutes for a post to reach 95%, 90th",
            Verdict::Missed,
        );
        edge(
            &|x| x.reach_median = Some(f64::INFINITY),
            "Minutes for a post to reach 95%, median",
            Verdict::Missed,
        );
        edge(
            &|x| x.connections = 2_047.0,
            "The community protocol's",
            Verdict::Met,
        );
        edge(
            &|x| x.connections = 2_048.0,
            "The community protocol's",
            Verdict::Missed,
        );
        edge(&|x| x.failed_asks = 55.0, "Failed asks", Verdict::Missed);
        edge(
            &|x| x.busiest_tenth = Some(26.0),
            "File bytes sent",
            Verdict::Met,
        );
        edge(
            &|x| x.busiest_tenth = Some(26.1),
            "File bytes sent",
            Verdict::Missed,
        );
        edge(&|x| x.no_usable = Some(1), "Days' ends", Verdict::Missed);
        edge(
            &|x| x.few_posts = Some(Of::new(4, 250)),
            "Subscribers holding",
            Verdict::Missed,
        );
        edge(
            &|x| x.heard.as_mut().unwrap().all = Of::new(45, 50),
            "Notes held",
            Verdict::Met,
        );
        edge(
            &|x| x.heard.as_mut().unwrap().all = Of::new(44, 50),
            "Notes held",
            Verdict::Missed,
        );
    }

    /// What can't be judged is inconclusive, and never met: a figure the
    /// files lack, a control that didn't reach 95%, notes that weren't
    /// published, and no credited day.
    #[test]
    fn what_cant_be_judged_isnt_met() {
        let a = figures(Variant::A);
        let inconclusive = |x: &Figures, a: &Figures, what: &str| {
            let marks = marks(x, a);
            assert!(
                matches!(verdict(&marks, what), Verdict::Inconclusive(_)),
                "{what}: {:?}",
                verdict(&marks, what)
            );
            assert!(!qualifies(&marks, &Verdict::Met));
        };
        let mut x = good(Variant::D);
        x.members = None;
        inconclusive(&x, &a, "Members at hour");
        let mut x = good(Variant::D);
        x.credits = None;
        inconclusive(&x, &a, "Days credited");
        let mut x = good(Variant::D);
        x.credits = Some(Credits::default());
        inconclusive(&x, &a, "Days credited");
        let mut x = good(Variant::D);
        x.heard.as_mut().unwrap().missed = 2;
        inconclusive(&x, &a, "Notes held");
        let mut x = good(Variant::D);
        x.no_usable = None;
        inconclusive(&x, &a, "Days' ends");
        let mut never = figures(Variant::A);
        never.reach_median = Some(f64::INFINITY);
        inconclusive(
            &good(Variant::D),
            &never,
            "Minutes for a post to reach 95%, median",
        );
    }

    /// The requirement for slower nodes: no worse than the same nodes in
    /// A, not left behind by more than 10 points more, and tested where
    /// the variant uses quality.
    #[test]
    fn slower_nodes_must_not_end_worse_off() {
        let a = figures(Variant::A);
        let judged = |change: &dyn Fn(&mut SlowFigures), variant| {
            let mut x = good(variant);
            change(x.slow.as_mut().unwrap());
            slow_requirement(&x, &a).1
        };
        assert_eq!(judged(&|_| {}, Variant::D), Verdict::Met);
        // One slow node fewer a member than in A: worse than today.
        assert_eq!(
            judged(&|s| s.members.0 = Of::new(19, 50), Variant::D),
            Verdict::Missed
        );
        // In A the rest lead by 52.9 - 40 = 12.9 points. The slow nodes
        // may gain and still be left behind: 22 of 50 is 44%, and the
        // rest at 67.6% lead by 23.6, more than 22.9.
        assert_eq!(
            judged(
                &|s| s.members = (Of::new(22, 50), Of::new(115, 170)),
                Variant::D
            ),
            Verdict::Missed
        );
        assert_eq!(
            judged(
                &|s| s.members = (Of::new(22, 50), Of::new(113, 170)),
                Variant::D
            ),
            Verdict::Met
        );
        // Fewer than half found slow: untested for B and D, which use
        // quality, and no matter for C, which doesn't.
        for (variant, expect_met) in [(Variant::B, false), (Variant::D, false), (Variant::C, true)]
        {
            let v = judged(&|s| s.found_slow = 24, variant);
            assert_eq!(v == Verdict::Met, expect_met, "{variant}: {v:?}");
            assert!(expect_met || matches!(v, Verdict::Inconclusive(_)));
        }
        assert_eq!(judged(&|s| s.found_slow = 25, Variant::B), Verdict::Met);
        // An inconclusive requirement doesn't qualify a variant.
        let x = good(Variant::B);
        let marks = marks(&x, &a);
        assert!(!qualifies(
            &marks,
            &Verdict::Inconclusive("untested".into())
        ));
    }

    #[test]
    fn the_simplest_variant_that_qualifies_is_chosen() {
        assert_eq!(
            chosen(&[Variant::B, Variant::C, Variant::D]),
            Some(Variant::C)
        );
        assert_eq!(chosen(&[Variant::D, Variant::B]), Some(Variant::B));
        assert_eq!(chosen(&[Variant::D]), Some(Variant::D));
        assert_eq!(chosen(&[]), None);
        // A is never chosen: it's what the others are judged against.
        assert_eq!(chosen(&[Variant::A]), None);
    }

    #[test]
    fn a_notes_text_is_its_authors_and_the_seeds() {
        let a = note_text(7, 30);
        assert_eq!(a, note_text(7, 30));
        assert!(a.starts_with("Sub-0030's note: "));
        assert!((NOTE_BYTES.0..=NOTE_BYTES.1).contains(&a.len()));
        assert_ne!(a.len(), note_text(7, 31).len());
    }
}
