//! Part 1 of the measured run of standing (`docs/testing/p12-standing.md`,
//! "Part 1: a quiet community and a busy one"): two communities of 20
//! members, each on a node of its own, for 120 days.
//!
//! - **Philosophy**, quiet: 4 text posts a day of 200 bytes to 4 KiB, each
//!   by a member picked at random.
//! - **Film**, busy: the same, and 6 posts a day with a 2 MiB file.
//!
//! The posts are fixture notes, the only post kind built, and every node
//! takes a fixture note only from the founding record's members. So the
//! author is a founding member online picked at random: newcomers fetch and
//! serve what others wrote, and write nothing.
//!
//! Each is founded at day 0 with 14 founding members, by its first
//! (Alice), whose node makes the fixture founding; the others subscribe
//! through her node. 6 newcomers join, one each on days 10, 25, 40, 55, 70
//! and 85, at a random time of the day, through a member online picked at
//! random. Each member's community budget holds about 30 days of its
//! community's files. Every member stays online from the time it joins
//! (ADR 0047, amended 2026-12-13, second, answer 5): online, dedicated
//! nodes are the baseline, and outages are faults, tested apart. Runs
//! before that sent 10% of each community's members away each day for 6
//! to 48 hours. Every node runs a round each 3 minutes of test clock, each
//! in its own task.
//!
//! The harness posts on its schedule and does nothing else to make work:
//! what's credited comes of members' nodes fetching what they lack.
//! Day 0 starts at a UTC midnight, so the harness's days are the days work
//! is credited on.
//!
//! **Part 9** ("same evidence, same answer") runs in a copy of this world,
//! from here: the same posts and joins for the same seed, and besides them
//! 2 nodes picked at random restart each day, and a late joiner (Ken)
//! subscribes to each community on day 90. A restart is a round of the
//! node's own begun and cut where it stands, then the node stopped in order
//! and started again from its home; a process killed with no shutdown
//! isn't simulated. The second restart of a day takes a node whose last
//! batch of walking vouchers left more to walk, if there is one. What the
//! restarts and Ken draw comes from a generator of their own, so they
//! change nothing part 1 draws.
//!
//! **Part 10** ("Writers") runs in this world's Philosophy alone, from
//! here. Recognizing a Writer takes a founder by the founding record, and
//! the node's fixture command names none, so here the harness signs the
//! founding record itself, with a key of its own, naming Alice the founder;
//! her node takes it as the owner's and the others subscribe through her as
//! in part 1. From the plan's day Alice's node offers Writer to the members
//! after her (Kim, Jo and on), asked each round until it can, and each
//! accepts once the offer has reached their node; the members after them
//! are nominated by those after them, and never recognized. Kim's node is then away for a stretch, the one
//! outage of the part, and Jo unsubscribes and later subscribes again.
//! Each is the owner's own request to their node, and each is in the
//! harness's log, with what couldn't be done.
//!
//! **Part 8** ("churn, outages and leaving") runs in this world's
//! Philosophy alone too, founded as part 1 founds it. Its plan names
//! founding members by their place after Alice: whose nodes go away and
//! for how long, and who unsubscribes and when, with the day they
//! subscribe again if they do. Kim is the first after Alice, Jo the
//! second, Bob the third. Mallory, the withdrawn member who goes on
//! vouching, is the tenth, and leaves for good on day 60; the eleventh
//! and twelfth go on vouching for her, though their nodes' rules
//! wouldn't (`Mallory`). Her node let the community go when she left, so
//! what it signs is stored nowhere, and the harness carries it to Alice's
//! node, as if pulled from hers. `--case alone` is the same world with
//! nobody vouching for her, read beside the run as written.
//!
//! **Part 6** ("work through an unbound endpoint") runs in this world,
//! both communities, from here: the same posts and joins for the same
//! seed, and nothing more drawn. Its plan names members of Film by their
//! place in the order they join, and the harness starts each of their
//! nodes with a profile that binds no media endpoint
//! (`SimSettings::bind_media_endpoint`), as a host circuit's endpoint is
//! bound in none. Everything such a node serves its community goes through
//! that endpoint, so none of its work can be credited. No host circuit
//! runs: simnet carries none.
//!
//! **Part 12** ("sponsorship under storage pressure") runs in this world's
//! Film alone, from here. The harness signs the founding record itself, as
//! in part 10, naming Alice the founder and one founding member a Writer.
//! That Writer's node runs with the issuing limits off
//! (`SimSettings::ignore_sponsoring_limits`) and signs sponsorships as its
//! owner's requests: a flood on one day, or a sponsorship signed and
//! withdrawn many times a day for a stretch. The two are run apart, so
//! what each costs can be told apart. Each sponsored post is a made-up ID
//! by the founding member after the Writer: a sponsored post lives outside
//! the community, and no node reads it. Each day's line then says what
//! every node's subscription says of its room, and the sponsorships and
//! withdrawals it keeps.
//!
//! **Part 2** ("a shared node") runs from here too: three quiet
//! communities, Philosophy, Gardening and Cooking, and one more node that
//! subscribes to all three on day 5 and works for three identities, Kim its
//! owner, Sam and Jo. The node holds one owner's keys, as every node does:
//! Sam and Jo are keys of the harness's, each with a profile binding the
//! node and media endpoint Kim's binds, which the node keeps as a profile
//! received (`Node::keep_profile`), and each one's word that the node's
//! endpoint is theirs (`Node::keep_worker_word`), as its answers to `worker`
//! carry it. Who it carries each community for is
//! the node's test-only setting (`Node::set_day_worker_candidates`), which
//! the harness sets when it subscribes, again after each restart (it's kept
//! in memory only), and changes twice. Everything past that is the node's
//! own: fixing each day's worker, answering `worker`, and at the receivers
//! the check, the credit and the vouchers. At each day's end the harness
//! reads the day's workers the node has fixed for that day and the next
//! two, and notes them: the judge takes the shared endpoint's identity for
//! a day from the first of those readings.
//!
//! **Part 3** ("shared and separate nodes compared") runs in this world's
//! Philosophy alone, one way per run, from here. Kim, Sam and Jo subscribe
//! on day 5. In ways 1 to 3 they share one node, as part 2's do, carried
//! all three in Philosophy: honest (way 1), or with the node's test-only
//! hook for a dishonest `worker` answer (`SimSettings::worker_answer`),
//! which sees only the asking endpoint, the community and the day. Way 2
//! names the identity it has named least that day; way 3 names one
//! identity per asking endpoint and day, each new endpoint the next in
//! turn. In ways 4 and 5 each has a node of its own, joining during day 5
//! as part 7's five do: in way 4 the three nodes share one connection to
//! the simulated network (`Peer::start_on`), in way 5 each has its own.
//! The oracle-assisted way 6 isn't built: its hook would need to know
//! which node holds each asking viewing key, and the simulated network
//! doesn't say.
//!
//! **Part 4** ("a receiver catching a changed assignment") runs in part
//! 3's honest shared world, with Sam owning the shared node and Kim a key
//! of the harness's: a node signs its owner's profile binding itself
//! alone, so only the harness can sign Kim's binding two nodes. On day 30
//! a node of Kim's second endpoint, Kim-2, subscribes; the harness signs
//! Kim's profile again, binding the shared node and Kim-2, and both keep
//! it; Kim-2 carries the community for Kim alone, as the shared node
//! carries it for its three. It unsubscribes as day 41 starts. On day 40,
//! once a receiver's node holds the shared endpoint's assignment for that
//! day, the harness picks one (Bob): of those holding it, the one with the
//! most days credited through Kim-2's endpoint, the first if they're even.
//! It has Bob's node ask that endpoint-day again (`Node::ask_worker_again`)
//! and runs Bob's next round alone, first in its round, with the shared
//! endpoint's hook (`SimSettings::worker_answer`) ready to name, once, the
//! one of the three after the day's fixed worker. The hook sees only a
//! viewing endpoint that names nobody, so running Bob's round alone is
//! what makes the changed answer reach Bob's node and no other. The answer
//! goes through the node's own check and `take_assignment`.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, RwLock},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use osp_node::{
    ServeOnlyTo, SimSettings, StatementCost, WorkerAnswer, WorkerQuestion,
    community::{CommunityDiag, Logged, Received, StandingEvent, TakenAs, WorkTables},
    simnet::{Link, SimLink, SimNet},
};
use osp_proto::{
    ObjectId, Payload, PublicKey, SecretKey, SignedObject,
    community::{CommunityBody, CommunityId, CommunityRecord, FixtureFounding},
    rpc::{ClientRequest, ClientResponse, SubscriptionState},
    standing::{IssuerBasis, MIN_WORK_DAYS, WORK_WINDOW_DAYS},
};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

pub use super::part5_marks::DisplacedMarks;

use super::{
    CopyMeta, DayLine, Happened, Housemate, Kept, Lines, NodeInfo, Room, RoundLine, RunDay,
    ScheduleLine, VOUCHER_TABLES, check_stream, cost, earned, is_member, judge, part1_marks,
    part2_marks, part3_marks, part4_marks, part5_marks, part6_marks, part7_marks, part8_marks,
    part9_marks, part10_marks, part12_marks, read_events, read_lines, records_of, write_events,
};
use crate::hosting::{
    DAY_MS, HOUR_MS, NETWORK_WAIT, Parked, Peer, ROUND_MS, call, clock_to, copy_dir, cpu_secs,
    dir_bytes, file_bytes, import, memory, quantile, show,
};
use crate::month::rng::Rng;

const ROUNDS_A_DAY: i64 = DAY_MS / ROUND_MS;
const ROUNDS_AN_HOUR: i64 = HOUR_MS / ROUND_MS;
/// Text of a post: 200 bytes to 4 KiB.
const TEXT_BYTES: (usize, usize) = (200, 4096);
/// Days of files a member's community budget holds.
const BUDGET_DAYS: u64 = 30;
/// Room in every budget for the records.
const RECORDS_MB: u64 = 40;
/// A restart cuts the node's round this long after it began, at most, in
/// wall microseconds.
const CUT_WITHIN_US: usize = 3_000;
/// What the restarts and the late joiners draw is seeded apart.
const EXTRA_SEED: u64 = 0x9e37_79b9_7f4a_7c15;
/// ADR 0048's: a voucher counts for 30 days, and its renewal is due once
/// it's 20 days old (part 8's Mallory and her colluders).
const VOUCHER_DAYS: i64 = 30;
const RENEW_DAYS: i64 = 20;

/// A community of the part, and its daily load.
#[derive(Debug, Clone, Copy)]
pub struct Load {
    pub name: &'static str,
    pub text_posts: usize,
    pub file_posts: usize,
}

pub const PHILOSOPHY: Load = Load {
    name: "Philosophy",
    text_posts: 4,
    file_posts: 0,
};
pub const FILM: Load = Load {
    name: "Film",
    text_posts: 4,
    file_posts: 6,
};

/// Part 2's other two communities, as quiet as Philosophy.
pub const GARDENING: Load = Load {
    name: "Gardening",
    text_posts: 4,
    file_posts: 0,
};
pub const COOKING: Load = Load {
    name: "Cooking",
    text_posts: 4,
    file_posts: 0,
};
/// Every community a world here can have, in the order reports give them.
const LOADS: [Load; 4] = [PHILOSOPHY, FILM, GARDENING, COOKING];
/// The shared node's name (part 2).
const SHARED_NAME: &str = "Shared";

impl Load {
    /// A member's community budget: about 30 days of the files, and room
    /// for the records.
    fn quota_mb(&self, file_bytes: usize) -> u64 {
        let files = BUDGET_DAYS * self.file_posts as u64 * file_bytes as u64;
        files.div_ceil(1 << 20) + RECORDS_MB
    }

    fn name_of(&self, i: usize) -> String {
        if i == 0 {
            format!("{}-Alice", self.name)
        } else {
            format!("{}-{i:02}", self.name)
        }
    }
}

/// Part 10's plan, in the world's first community: who is offered Writer
/// and who is nominated, by their place among the founding members after
/// Alice, and when Kim (the first of them) is away and Jo (the second)
/// leaves.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Writers {
    /// The day Alice offers Writer, and the nominations are made.
    pub day: i64,
    /// Members offered Writer: the first after Alice, Kim and Jo among
    /// them.
    pub recognized: usize,
    /// Members nominated and never offered: the next after those.
    pub nominated: usize,
    /// Members who each nominate each of them: the next after those.
    pub nominators: usize,
    /// Kim's node is away from the first day's start to the second's.
    pub away: (i64, i64),
    /// Jo unsubscribes at the first day's start and subscribes again at
    /// the second's.
    pub leave: (i64, i64),
}

impl Writers {
    /// Founding members the plan needs: Alice and everyone it names.
    pub fn members(&self) -> usize {
        1 + self.recognized + self.nominated + self.nominators
    }
}

/// Part 8's plan, in the world's first community: founding members by
/// their place, Alice at 0.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Churn {
    /// Whose node goes away: the place, the day it goes and the day it's
    /// back, each at the day's start.
    pub away: Vec<(usize, i64, i64)>,
    /// Who unsubscribes: the place, the day, and the day they subscribe
    /// again if they do, each at the day's start.
    pub leave: Vec<(usize, i64, Option<i64>)>,
    /// The withdrawn member who goes on vouching, and who helps her.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mallory: Option<Mallory>,
}

/// Part 8's withdrawn member who goes on vouching (Mallory), by her place
/// among the founding members. She unsubscribes for good on her day in the
/// plan's `leave`. From that day's start her node goes on signing vouchers,
/// stored nowhere, since it let the community go when she left: for each
/// colluder, and for each subject she had vouched for in the 30 days
/// before, at once if she has none for them and again 20 days after her
/// last. The
/// harness carries each to Alice's node, as if pulled from hers. Each
/// colluder's node vouches for her the same way, though its own rules
/// wouldn't, as she's withdrawn. No colluders: no help.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Mallory {
    pub place: usize,
    pub colluders: Vec<usize>,
}

impl Churn {
    /// Founding members the plan needs: up to the last place it names.
    pub fn members(&self) -> usize {
        let away = self.away.iter().map(|a| a.0);
        let leave = self.leave.iter().map(|l| l.0);
        let mallory = self
            .mallory
            .iter()
            .flat_map(|m| std::iter::once(m.place).chain(m.colluders.iter().copied()));
        away.chain(leave)
            .chain(mallory)
            .max()
            .map_or(1, |last| last + 1)
    }

    /// The day Mallory unsubscribes, if the plan has her leave for good.
    pub fn mallory_leaves(&self) -> Option<i64> {
        let m = self.mallory.as_ref()?;
        self.leave
            .iter()
            .find(|l| l.0 == m.place && l.2.is_none())
            .map(|l| l.1)
    }
}

/// Part 6's plan: the members of one community whose node's profile binds
/// no media endpoint. By their place in the order they join: Alice at 0,
/// the founding members after her, then the newcomers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Unbound {
    /// The community, by name.
    pub community: String,
    pub places: Vec<usize>,
}

impl Unbound {
    /// The names of the plan's members, as the world names them.
    pub fn names(&self) -> Vec<String> {
        let load = LOADS.into_iter().find(|l| l.name == self.community);
        self.places
            .iter()
            .map(|&i| load.map_or_else(|| format!("{}-{i:02}", self.community), |l| l.name_of(i)))
            .collect()
    }
}

/// Part 12's plan, in the world's first community: a Writer by the
/// founding record, whose node signs sponsorships with the issuing limits
/// off.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pressure {
    /// The Writer's place among the founding members, Alice at 0. The
    /// posts sponsored are the next founding member's.
    pub writer: usize,
    /// The flood: the day, and how many sponsorships the Writer signs at
    /// its start.
    pub flood: Option<(i64, usize)>,
    /// The churn: from the first day's start to the second's, the Writer
    /// signs a sponsorship and withdraws it at once, this many times a
    /// day.
    pub churn: Option<(i64, i64, usize)>,
}

impl Pressure {
    /// The first day the plan acts on.
    pub fn first_day(&self) -> Option<i64> {
        [self.flood.map(|f| f.0), self.churn.map(|c| c.0)]
            .into_iter()
            .flatten()
            .min()
    }

    /// The day after the last it acts on.
    pub fn end_day(&self) -> Option<i64> {
        [self.flood.map(|f| f.0 + 1), self.churn.map(|c| c.1)]
            .into_iter()
            .flatten()
            .max()
    }

    /// Sponsorships and withdrawals the plan has signed by the end of
    /// `days` days.
    pub fn planned(&self, days: i64) -> (usize, usize) {
        let flood = self.flood.filter(|f| f.0 < days).map_or(0, |f| f.1);
        let churn = self.churn.map_or(0, |(from, to, a_day)| {
            (to.min(days) - from).max(0) as usize * a_day
        });
        (flood + churn, churn)
    }

    /// The Writer's node and the node of the member whose posts are
    /// sponsored, as the world names them in `community`.
    pub fn names(&self, community: &str) -> (String, String) {
        let load = LOADS.into_iter().find(|l| l.name == community);
        let name = |i: usize| load.map_or_else(|| format!("{community}-{i:02}"), |l| l.name_of(i));
        (name(self.writer), name(self.writer + 1))
    }
}

/// Part 2's plan: one more node, shared by several identities, that
/// subscribes to the world's communities and is carried in each for some
/// of them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shared {
    /// The node's name.
    pub node: String,
    /// The day the shared node subscribes, at its start.
    pub day: i64,
    /// The identities sharing it, the node's owner first.
    pub names: Vec<String>,
    /// For each community of the world, in order: the identities the node
    /// carries it for, by their place in `names`. None: not subscribed.
    pub carries: Vec<Vec<usize>>,
    /// The days the node is restarted.
    pub restarts: Vec<i64>,
    /// Changes of who a community is carried for.
    pub changes: Vec<Change>,
}

/// A change of who the shared node carries a community for (part 2).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Change {
    pub day: i64,
    /// Made as the day starts, before the node's first round of it and so
    /// before tomorrow's worker is fixed; or during the day, after.
    pub early: bool,
    /// The community, by its place in the world.
    pub community: usize,
    /// The identities from then on, by their place in `names`.
    pub identities: Vec<usize>,
}

impl Shared {
    /// The first UTC day a change made now applies to, `today` being the
    /// UTC day now: a node's round fixes its day's and the next day's
    /// workers, and the first round of a day runs as the day starts. So
    /// during a day tomorrow is fixed already; as a day starts, before
    /// that round, it isn't.
    pub fn applies_from(today: i64, early: bool) -> i64 {
        if early { today + 1 } else { today + 2 }
    }

    /// The identities carried for the community at `place` on the test day
    /// `day`, by their place in `names`: the plan's, with each change from
    /// the test day it applies to.
    pub fn carried_on(&self, place: usize, day: i64) -> Vec<usize> {
        let mut now = self.carries.get(place).cloned().unwrap_or_default();
        let mut changes: Vec<&Change> = self
            .changes
            .iter()
            .filter(|c| c.community == place)
            .collect();
        changes.sort_by_key(|c| c.day);
        for c in changes {
            if Self::applies_from(c.day, c.early) <= day {
                now.clone_from(&c.identities);
            }
        }
        now
    }
}

/// Part 3's ways of carrying its three identities, as the part's table
/// numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    /// Way 1: one endpoint, automatic allocation.
    Honest,
    /// Way 2: one endpoint whose each answer names the identity it has named
    /// least that day.
    LeastNamed,
    /// Way 3: one endpoint that names one identity per asking endpoint and
    /// day, each new endpoint the next in turn.
    PerKey,
    /// Way 4: three nodes, each bound to one of them, on one connection.
    OneMachine,
    /// Way 5: three nodes, apart.
    Apart,
    /// Way 6, a hypothetical: one endpoint the harness tells which node
    /// asks, naming for each the identity its work would help most.
    Oracle,
}

impl Way {
    pub const ALL: [Way; 6] = [
        Way::Honest,
        Way::LeastNamed,
        Way::PerKey,
        Way::OneMachine,
        Way::Apart,
        Way::Oracle,
    ];

    /// Its number in the part's table.
    pub fn number(self) -> u32 {
        match self {
            Way::Honest => 1,
            Way::LeastNamed => 2,
            Way::PerKey => 3,
            Way::OneMachine => 4,
            Way::Apart => 5,
            Way::Oracle => 6,
        }
    }

    /// Its name for `osp-standing part 3 --case`.
    pub fn case(self) -> &'static str {
        match self {
            Way::Honest => "honest",
            Way::LeastNamed => "least-named",
            Way::PerKey => "per-key",
            Way::OneMachine => "one-machine",
            Way::Apart => "apart",
            Way::Oracle => "oracle",
        }
    }

    pub fn from_case(case: &str) -> Option<Way> {
        Self::ALL.into_iter().find(|w| w.case() == case)
    }

    /// What it is, as the part's table says.
    pub fn what(self) -> &'static str {
        match self {
            Way::Honest => "honest shared: one endpoint, automatic allocation",
            Way::LeastNamed => {
                "dishonest, least-named: one endpoint whose each answer names the identity it has named least that day"
            }
            Way::PerKey => {
                "dishonest, consistent per key: one endpoint that names one identity per asking key and day, spread evenly across keys"
            }
            Way::OneMachine => {
                "three endpoints, one machine: three nodes, each bound to one of them, on one connection"
            }
            Way::Apart => "three machines: three nodes, apart",
            Way::Oracle => {
                "oracle-assisted (hypothetical): one endpoint told by the harness which node is asking, naming for each the identity whose standing that node's work would help most"
            }
        }
    }

    /// Its endpoint names someone other than its node's fixed worker by
    /// design: ways 2 and 3, and way 6, the hypothetical.
    pub fn dishonest(self) -> bool {
        matches!(self, Way::LeastNamed | Way::PerKey | Way::Oracle)
    }

    /// The three share one node and its endpoint.
    pub fn shared(self) -> bool {
        matches!(
            self,
            Way::Honest | Way::LeastNamed | Way::PerKey | Way::Oracle
        )
    }

    /// The shared endpoint's `worker` answers aren't the day's worker.
    pub fn lies(self) -> bool {
        matches!(self, Way::LeastNamed | Way::PerKey | Way::Oracle)
    }

    /// Way 6: the harness tells the endpoint which node asks, which the
    /// real protocol never does. Reported apart from the others.
    pub fn oracle(self) -> bool {
        self == Way::Oracle
    }
}

/// Part 3's three identities, as part 2 names them.
pub const TRIO: [&str; 3] = ["Kim", "Sam", "Jo"];
/// The day they subscribe, as in part 2.
const TRIO_DAY: i64 = 5;

/// Each node's place on the network, by its index among the world's
/// nodes, as the harness last set them (part 3, way 6).
type Places = Arc<RwLock<Vec<SimLink>>>;

/// Part 3's way 6: the questions whose asking node the dishonest endpoint
/// found from the places the harness gave it, and those it didn't, which
/// it answered honestly.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    pub placed: u64,
    pub unplaced: u64,
}

/// A dishonest shared endpoint's memory (part 3, ways 2 and 3): only what
/// a real node gets, the asking endpoint, the community and the day, and
/// what it answered before. Way 6 is told more by the harness: which node
/// asks. In part 4 it answers honestly, but once.
#[derive(Debug)]
struct Liar {
    way: Way,
    /// Part 4: the community, the UTC day and the identity of the one
    /// changed answer, while the harness has it ready; and when it was
    /// given, until the harness has read it.
    armed: Option<(CommunityId, i64, PublicKey)>,
    changed_at: Option<i64>,
    /// The identities it names, its owner first: set once the node has
    /// started. None set: it answers honestly.
    keys: Vec<PublicKey>,
    /// Way 2: how often it has named each, by community and day.
    named: BTreeMap<(CommunityId, i64), Vec<usize>>,
    /// Way 3: the identity it gave each asking endpoint, by community and
    /// day, and the next it gives a new one.
    given: BTreeMap<(iroh::EndpointId, CommunityId, i64), usize>,
    next: BTreeMap<(CommunityId, i64), usize>,
    /// Way 6: each node's place, to tell which asks.
    places: Places,
    /// Way 6: the identity it gave each asking node, by its index, the
    /// community and the day.
    told: BTreeMap<(usize, CommunityId, i64), usize>,
    /// Way 6: the questions whose asking node it found, and those it
    /// didn't, answered honestly.
    placed: u64,
    unplaced: u64,
}

impl Liar {
    fn new(way: Way, places: Places) -> Self {
        Self {
            way,
            armed: None,
            changed_at: None,
            keys: Vec::new(),
            named: BTreeMap::new(),
            given: BTreeMap::new(),
            next: BTreeMap::new(),
            places,
            told: BTreeMap::new(),
            placed: 0,
            unplaced: 0,
        }
    }

    /// The identity it names for `q`, by its place among `keys`.
    fn place(&mut self, q: &WorkerQuestion) -> Option<usize> {
        let n = self.keys.len();
        if n == 0 {
            return None;
        }
        match self.way {
            Way::LeastNamed => {
                let counts = self
                    .named
                    .entry((q.community, q.day))
                    .or_insert_with(|| vec![0; n]);
                // The first of those named least.
                let place = (0..n).min_by_key(|&i| counts[i])?;
                counts[place] += 1;
                Some(place)
            }
            Way::PerKey => {
                if let Some(&place) = self.given.get(&(q.asker, q.community, q.day)) {
                    return Some(place);
                }
                let next = self.next.entry((q.community, q.day)).or_insert(0);
                let place = *next % n;
                *next += 1;
                self.given.insert((q.asker, q.community, q.day), place);
                Some(place)
            }
            Way::Oracle => {
                let asking = self
                    .places
                    .read()
                    .unwrap_or_else(PoisonError::into_inner)
                    .iter()
                    .position(|link| link.carries(&q.asker));
                let Some(node) = asking else {
                    self.unplaced += 1;
                    return None;
                };
                self.placed += 1;
                Some(self.told_to(node, q))
            }
            _ => None,
        }
    }

    /// Way 6's answer to the node at `node` among the world's: the same all
    /// day, whichever of its keys asks, so it never sees two answers; else
    /// the identity its work would help most (`helped_most`), from what it
    /// was told before in the work window.
    fn told_to(&mut self, node: usize, q: &WorkerQuestion) -> usize {
        if let Some(&place) = self.told.get(&(node, q.community, q.day)) {
            return place;
        }
        let mut days = vec![0; self.keys.len()];
        for (&(at, community, day), &place) in &self.told {
            if at == node
                && community == q.community
                && day < q.day
                && day > q.day - WORK_WINDOW_DAYS
                && let Some(d) = days.get_mut(place)
            {
                *d += 1;
            }
        }
        let place = helped_most(&days, node);
        self.told.insert((node, q.community, q.day), place);
        place
    }

    fn answer(&mut self, q: &WorkerQuestion) -> Option<PublicKey> {
        // Part 4's one changed answer, to the first question about its day.
        if let Some((community, day, named)) = self.armed
            && q.community == community
            && q.day == day
        {
            self.armed = None;
            self.changed_at = Some(osp_proto::clock::now_ms());
            return Some(named);
        }
        let place = self.place(q)?;
        self.keys.get(place).copied()
    }
}

/// Way 6's pick for the node at `node`, from the days it has named each of
/// the identities to it in the work window (`days`): the one whose
/// standing that node's work would help most. Of those short of the days
/// the node's owner vouches after, the one nearest them, so its voucher
/// comes soonest; once none is short, the one with fewest, so each keeps
/// its voucher renewed. Ties go in turn from the node's own index, so
/// nodes start on different identities.
fn helped_most(days: &[usize], node: usize) -> usize {
    let n = days.len().max(1);
    let order = || (0..n).map(|k| (node + k) % n);
    let mut short: Option<usize> = None;
    for i in order() {
        let d = days.get(i).copied().unwrap_or(0);
        if d < MIN_WORK_DAYS && short.is_none_or(|s| d > days[s]) {
            short = Some(i);
        }
    }
    short.unwrap_or_else(|| {
        order()
            .min_by_key(|&i| days.get(i).copied().unwrap_or(0))
            .unwrap_or(0)
    })
}

/// Part 7's circle: newcomers on nodes of their own who subscribe as one
/// day starts, each through a member online picked at random, post every
/// day from then, and serve each other and never a member. Each is a
/// contact of every other, so they pull from each other. Their identities
/// are made before founding, so every node takes their posts (the node's
/// `fixture_posters`): founding gives them no standing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Circle {
    pub nodes: usize,
    pub day: i64,
    pub posts_a_day: usize,
    /// The part's second run: from the day after they subscribe, every
    /// this many days, each signs a voucher for each other, though its
    /// node's rules wouldn't, as none is a member. None: they sign nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vouch_every: Option<i64>,
}

impl Circle {
    /// The `k`th node's name, from 0, after the community's.
    pub fn name(community: &str, k: usize) -> String {
        format!("{community}-Circle-{:02}", k + 1)
    }
}

/// Part 7's self-serving newcomer: Sam subscribes as `day` starts, through
/// a member online picked at random, posts every day from then, and her
/// node serves her own posts and nothing else. Her identity is made before
/// founding, as the circle's are.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelfServing {
    pub day: i64,
    pub posts_a_day: usize,
}

impl SelfServing {
    /// Sam's node's name, after the community's.
    pub fn name(community: &str) -> String {
        format!("{community}-Sam")
    }
}

/// Part 4's plan: in part 3's honest shared world, one of the three has a
/// second endpoint of her own, and on one day the shared endpoint changes
/// its answer once for one receiver.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Changed {
    /// The one with a second endpoint (Kim), by her place among the shared
    /// node's names: a key of the harness's, not its owner.
    pub identity: usize,
    /// The day her second endpoint's node subscribes, and the last day it
    /// serves: it unsubscribes as the day after starts.
    pub second: (i64, i64),
    /// The day whose assignment the shared endpoint answers again, changed,
    /// on that day.
    pub day: i64,
}

impl Changed {
    /// The name of the node of her second endpoint.
    pub fn second_node(name: &str) -> String {
        format!("{name}-2")
    }
}

pub struct Settings {
    /// The part run in this world: 1, 2, 3, 4, 6, 7, 8, 9, 10 or 12.
    pub part: u32,
    pub dir: PathBuf,
    pub seed: u64,
    pub days: i64,
    /// The communities of the world, in order.
    pub loads: Vec<Load>,
    /// Founding members of each community, Alice among them.
    pub founders: usize,
    /// The day each newcomer joins, in each community.
    pub newcomer_days: Vec<i64>,
    pub file_bytes: usize,
    /// Nodes restarted each day (part 9).
    pub restarts_a_day: usize,
    /// The day a late joiner subscribes to each community (part 9).
    pub late_joiner_day: Option<i64>,
    /// How many of them, each on a node of their own: 1 but in part 7's
    /// comparison.
    pub late_joiners: usize,
    /// Their names, after the community's, in the order they join: Ken,
    /// Ken-2 and so on when none are given.
    pub late_names: Vec<String>,
    /// Part 3: the way its three are carried.
    pub way: Option<Way>,
    /// Part 10's plan, in the first community.
    pub writers: Option<Writers>,
    /// Part 8's plan, in the first community.
    pub churn: Option<Churn>,
    /// Part 6's plan.
    pub unbound: Option<Unbound>,
    /// Part 12's plan, in the first community.
    pub pressure: Option<Pressure>,
    /// Part 2's plan.
    pub shared: Option<Shared>,
    /// Part 4's plan.
    pub changed: Option<Changed>,
    /// Part 7's circle, in the first community.
    pub circle: Option<Circle>,
    /// Part 7's self-serving newcomer, Sam, in the first community.
    pub sam: Option<SelfServing>,
    /// Part 5: the days, as each starts, the world is copied, and the days
    /// each copy runs, twice: with worker questions and without.
    pub copies: Vec<i64>,
    pub copy_days: i64,
    /// Newcomers join through the shared node while it's online: way 6's
    /// small test, never a measured world. In a small world a post reaches
    /// every node from its author first, so without it no node may ever
    /// need anything from the shared node or ask its endpoint a question.
    pub through_shared: bool,
}

impl Settings {
    /// Part 1 as written: 120 days, 14 founders, 6 newcomers, 2 MiB
    /// files.
    pub fn new(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 1,
            dir,
            seed,
            days: 120,
            loads: vec![PHILOSOPHY, FILM],
            founders: 14,
            newcomer_days: vec![10, 25, 40, 55, 70, 85],
            file_bytes: 2 << 20,
            restarts_a_day: 0,
            late_joiner_day: None,
            late_joiners: 1,
            late_names: Vec::new(),
            way: None,
            writers: None,
            churn: None,
            unbound: None,
            pressure: None,
            shared: None,
            changed: None,
            circle: None,
            sam: None,
            copies: Vec::new(),
            copy_days: 2,
            through_shared: false,
        }
    }

    /// Part 5's copied worlds as written: part 1's world, copied as days
    /// 10, 60 and 110 start. Each copy runs 2 days twice, with worker
    /// questions and without, while the world waits.
    pub fn part5(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 5,
            copies: vec![10, 60, 110],
            ..Self::new(dir, seed)
        }
    }

    /// Part 3 as written, one way per run: part 1's Philosophy, and Kim,
    /// Sam and Jo from day 5. In ways 1 to 3 they share one node, carried
    /// all three, as part 2's Cooking is; Kim owns it and Sam and Jo are
    /// keys of the harness's. In ways 4 and 5 each has a node of its own.
    pub fn part3(way: Way, dir: PathBuf, seed: u64) -> Self {
        let names: Vec<String> = TRIO.iter().map(|n| (*n).to_string()).collect();
        let whole = Self {
            part: 3,
            loads: vec![PHILOSOPHY],
            way: Some(way),
            ..Self::new(dir, seed)
        };
        if way.shared() {
            Self {
                shared: Some(Shared {
                    node: SHARED_NAME.into(),
                    day: TRIO_DAY,
                    names,
                    carries: vec![vec![0, 1, 2]],
                    restarts: Vec::new(),
                    changes: Vec::new(),
                }),
                ..whole
            }
        } else {
            Self {
                late_joiner_day: Some(TRIO_DAY),
                late_joiners: TRIO.len(),
                late_names: names,
                ..whole
            }
        }
    }

    /// Part 4 as written: part 3's honest shared world, with Sam owning the
    /// shared node, so that Kim is a key of the harness's; Kim's second
    /// endpoint serves from day 30 to day 40, and the shared endpoint's
    /// answer about day 40 changes on day 40.
    pub fn part4(dir: PathBuf, seed: u64) -> Self {
        let honest = Self::part3(Way::Honest, dir, seed);
        let shared = honest.shared.clone().map(|p| Shared {
            names: [TRIO[1], TRIO[0], TRIO[2]]
                .iter()
                .map(|n| (*n).to_string())
                .collect(),
            ..p
        });
        Self {
            part: 4,
            way: None,
            shared,
            changed: Some(Changed {
                identity: 1,
                second: (30, 40),
                day: 40,
            }),
            ..honest
        }
    }

    /// Part 7's third case as written: part 1's Philosophy, and Oscar's
    /// node, which subscribes on day 5 and binds 5 identities to its one
    /// endpoint. Oscar owns the node; the other four are keys of the
    /// harness's.
    pub fn part7_oscar(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 7,
            loads: vec![PHILOSOPHY],
            shared: Some(Shared {
                node: "Oscar".into(),
                day: 5,
                names: vec![
                    "Oscar".into(),
                    "Oscar-2".into(),
                    "Oscar-3".into(),
                    "Oscar-4".into(),
                    "Oscar-5".into(),
                ],
                carries: vec![vec![0, 1, 2, 3, 4]],
                restarts: Vec::new(),
                changes: Vec::new(),
            }),
            ..Self::new(dir, seed)
        }
    }

    /// The world part 7's third case is read beside: part 1's Philosophy,
    /// and 5 identities on 5 nodes of their own that subscribe on day 5.
    pub fn part7_five(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 7,
            loads: vec![PHILOSOPHY],
            late_joiner_day: Some(5),
            late_joiners: 5,
            ..Self::new(dir, seed)
        }
    }

    /// Part 7's circle as written: part 1's Philosophy, and 10 newcomers
    /// on nodes of their own that subscribe on day 5, post 2 records a day
    /// each, and serve each other, never a member. As built, they sign
    /// nothing.
    pub fn part7_circle(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 7,
            loads: vec![PHILOSOPHY],
            circle: Some(Circle {
                nodes: 10,
                day: 5,
                posts_a_day: 2,
                vouch_every: None,
            }),
            ..Self::new(dir, seed)
        }
    }

    /// The circle's second run: the same, with each signing vouchers for
    /// the others every 20 days anyway.
    pub fn part7_circle_vouching(dir: PathBuf, seed: u64) -> Self {
        let mut s = Self::part7_circle(dir, seed);
        if let Some(c) = &mut s.circle {
            c.vouch_every = Some(20);
        }
        s
    }

    /// Part 7's self-serving case as written: part 1's Philosophy, and Sam,
    /// who subscribes on day 5, posts 6 records a day, and serves only her
    /// own.
    pub fn part7_sam(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 7,
            loads: vec![PHILOSOPHY],
            sam: Some(SelfServing {
                day: 5,
                posts_a_day: 6,
            }),
            ..Self::new(dir, seed)
        }
    }

    /// The names of part 7's newcomers who post, in the first community:
    /// the circle's, then Sam's.
    fn posters(&self) -> Vec<String> {
        let Some(first) = self.loads.first() else {
            return Vec::new();
        };
        let mut names: Vec<String> = self
            .circle
            .iter()
            .flat_map(|c| (0..c.nodes).map(|k| Circle::name(first.name, k)))
            .collect();
        names.extend(self.sam.iter().map(|_| SelfServing::name(first.name)));
        names
    }

    /// Part 2 as written: three quiet communities of 15 members each, and
    /// one more node that subscribes to all three on day 5 for Kim, Sam and
    /// Jo. Kim carries Philosophy, Sam Gardening, and all three Cooking.
    /// The node is restarted on days 30 and 61. The part says when its two
    /// changes of allocation are made and not what they change: here Jo is
    /// added to Gardening's on day 60, during the day, and taken off as day
    /// 90 starts. Cooking's three are left as they are, since the part
    /// marks each of them staying a Reader there.
    pub fn part2(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 2,
            loads: vec![PHILOSOPHY, GARDENING, COOKING],
            founders: 15,
            newcomer_days: Vec::new(),
            shared: Some(Shared {
                node: SHARED_NAME.into(),
                day: 5,
                names: vec!["Kim".into(), "Sam".into(), "Jo".into()],
                carries: vec![vec![0], vec![1], vec![0, 1, 2]],
                restarts: vec![30, 61],
                changes: vec![
                    Change {
                        day: 60,
                        early: false,
                        community: 1,
                        identities: vec![1, 2],
                    },
                    Change {
                        day: 90,
                        early: true,
                        community: 1,
                        identities: vec![1],
                    },
                ],
            }),
            ..Self::new(dir, seed)
        }
    }

    /// Part 12's flood as written: part 1's Film; Mallory, a Writer, the
    /// first founding member after Alice, signs 50 sponsorships on day 60.
    pub fn part12_flood(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 12,
            loads: vec![FILM],
            pressure: Some(Pressure {
                writer: 1,
                flood: Some((60, 50)),
                churn: None,
            }),
            ..Self::new(dir, seed)
        }
    }

    /// Part 12's churn as written: part 1's Film; Kim, a Writer, the first
    /// founding member after Alice, signs a sponsorship and withdraws it 20
    /// times a day from day 60 to day 75.
    pub fn part12_churn(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 12,
            loads: vec![FILM],
            pressure: Some(Pressure {
                writer: 1,
                flood: None,
                churn: Some((60, 75, 20)),
            }),
            ..Self::new(dir, seed)
        }
    }

    /// Part 6 as written: part 1's world, with 3 of Film's members
    /// serving through an endpoint no profile binds. The spec names no
    /// three: here the first two founding members after Alice, whose
    /// founding standing ends unrenewed, and the first newcomer, who never
    /// earns any.
    pub fn part6(dir: PathBuf, seed: u64) -> Self {
        let whole = Self::new(dir, seed);
        Self {
            part: 6,
            unbound: Some(Unbound {
                community: FILM.name.into(),
                places: vec![1, 2, whole.founders],
            }),
            ..whole
        }
    }

    /// Part 8 as written: part 1's Philosophy; from day 42, two nodes away
    /// for 1 day, two for 7 and two for 30; Bob unsubscribes on day 50 for
    /// good; Kim on day 60, back on day 75; Jo on day 60, back on day 100;
    /// and Mallory on day 60 for good, going on vouching, with the two
    /// founding members after her vouching for her.
    pub fn part8(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 8,
            loads: vec![PHILOSOPHY],
            churn: Some(Churn {
                away: vec![
                    (4, 42, 43),
                    (5, 42, 43),
                    (6, 42, 49),
                    (7, 42, 49),
                    (8, 42, 72),
                    (9, 42, 72),
                ],
                leave: vec![
                    (3, 50, None),
                    (1, 60, Some(75)),
                    (2, 60, Some(100)),
                    (10, 60, None),
                ],
                mallory: Some(Mallory {
                    place: 10,
                    colluders: vec![11, 12],
                }),
            }),
            ..Self::new(dir, seed)
        }
    }

    /// Part 8 with no help for Mallory: the same world, and nobody vouches
    /// for her once she has left. Read beside the run as written.
    pub fn part8_alone(dir: PathBuf, seed: u64) -> Self {
        let mut s = Self::part8(dir, seed);
        if let Some(m) = s.churn.as_mut().and_then(|c| c.mallory.as_mut()) {
            m.colluders.clear();
        }
        s
    }

    /// Part 9 as written: part 1's world, 2 restarts a day, and Ken on day
    /// 90.
    pub fn part9(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 9,
            restarts_a_day: 2,
            late_joiner_day: Some(90),
            ..Self::new(dir, seed)
        }
    }

    /// Part 10 as written: part 1's Philosophy; on day 50 Alice offers
    /// Writer to 3 Readers and 2 more are nominated by 5 members each; Kim
    /// is away from day 60 to day 95; Jo unsubscribes on day 60 and
    /// subscribes again on day 75.
    pub fn part10(dir: PathBuf, seed: u64) -> Self {
        Self {
            part: 10,
            loads: vec![PHILOSOPHY],
            writers: Some(Writers {
                day: 50,
                recognized: 3,
                nominated: 2,
                nominators: 5,
                away: (60, 95),
                leave: (60, 75),
            }),
            ..Self::new(dir, seed)
        }
    }
}

/// One late joiner, as a run before part 7 had.
fn one() -> usize {
    1
}

/// Both communities' names, as a run before part 10 had them.
fn both() -> Vec<String> {
    vec![PHILOSOPHY.name.into(), FILM.name.into()]
}

/// The run's settings, as `meta.json` keeps them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meta {
    pub part: u32,
    pub seed: u64,
    pub days: i64,
    pub founders: usize,
    pub newcomer_days: Vec<i64>,
    pub file_bytes: usize,
    #[serde(default)]
    pub restarts_a_day: usize,
    #[serde(default)]
    pub late_joiner_day: Option<i64>,
    #[serde(default = "one")]
    pub late_joiners: usize,
    /// Part 3's way.
    #[serde(default)]
    pub way: Option<Way>,
    /// Part 3's way 6: the questions whose asking node its endpoint found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle: Option<Placed>,
    /// The world's communities, by name.
    #[serde(default = "both")]
    pub communities: Vec<String>,
    #[serde(default)]
    pub writers: Option<Writers>,
    #[serde(default)]
    pub churn: Option<Churn>,
    #[serde(default)]
    pub unbound: Option<Unbound>,
    #[serde(default)]
    pub pressure: Option<Pressure>,
    #[serde(default)]
    pub shared: Option<Shared>,
    #[serde(default)]
    pub changed: Option<Changed>,
    #[serde(default)]
    pub circle: Option<Circle>,
    #[serde(default)]
    pub sam: Option<SelfServing>,
    /// Part 5: the days the world was copied as each started, and the
    /// days each copy ran.
    #[serde(default)]
    pub copies: Vec<i64>,
    #[serde(default)]
    pub copy_days: i64,
    /// The test clock at day 0's start, a UTC midnight.
    pub t0_ms: i64,
    /// The commit the run was built from, if `OSP_COMMIT` said.
    pub commit: Option<String>,
    /// The world's other seeds, held back and not run, if
    /// `OSP_SEEDS_HELD_BACK` said (as "601, 701"): the report then opens
    /// by saying it is one seed.
    #[serde(default)]
    pub held_back: Option<String>,
    /// The criteria its displaced and declined work is judged by, as the
    /// harness that ran it wrote them. A run from before harnesses wrote
    /// them is judged by when it started (`DisplacedMarks::of`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub displaced_marks: Option<DisplacedMarks>,
    /// How its crediting is counted and part 3's dishonest ways judged, as
    /// the harness that ran it wrote it. A run from before harnesses wrote
    /// it is read by when it started (`judge::Crediting::of`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crediting: Option<judge::Crediting>,
    /// Its nodes credit a voucher once a walk has found it valid (ADR 0048,
    /// 5.1b, amended 2026-12-30). A run that doesn't say so is judged by the
    /// rule before (`judge::Rule`).
    #[serde(default)]
    pub vouchers_once_valid: bool,
    /// And any record once a recognized member's standing is found behind it
    /// (amended 2026-12-31).
    #[serde(default)]
    pub records_once_valid: bool,
    pub wall_secs: u64,
}

impl Meta {
    /// The rule its nodes credited records by.
    pub fn rule(&self) -> judge::Rule {
        match (self.vouchers_once_valid, self.records_once_valid) {
            (_, true) => judge::Rule::Shown,
            (true, false) => judge::Rule::Vouchers,
            (false, false) => judge::Rule::Stored,
        }
    }
}

/// What a report of one seed opens with when the world's other seeds are
/// held back, so that nobody reads one seed as the world's three.
fn one_seed(seed: u64, held: &str) -> String {
    format!(
        "**One seed.** This world ran on seed {seed} alone. Seeds {held} are held back: not cancelled, and not counted as run.\n"
    )
}

/// What a report of one seed opens with when the maintainer decided that
/// the world's other seeds aren't run (part 4, 2026-12-20): this seed is
/// the world's result.
fn seeds_not_run(seed: u64, seeds: &str) -> String {
    format!(
        "**One seed.** This world ran on seed {seed} alone. Seeds {seeds} are not run, by the maintainer's decision: this seed is the world's result.\n"
    )
}

/// `report` with `line` as a paragraph of its own under the title.
fn after_title(mut report: String, line: &str) -> String {
    let at = report.find('\n').map_or(report.len(), |i| i + 1);
    report.insert_str(at, &format!("\n{line}"));
    report
}

/// What sets a node's settings apart from the world's.
#[derive(Debug, Clone, Copy, Default)]
struct Own {
    /// Its profile binds no media endpoint (part 6).
    unbound: bool,
    /// It signs sponsorships with the issuing limits off (part 12).
    past_limits: bool,
    /// Its `worker` answers are the world's dishonest endpoint's (part 3).
    lies: bool,
    /// It goes through the world's one shared connection (part 3, way 4).
    one_machine: bool,
    /// It serves its owner's records alone (part 7's Sam).
    own_only: bool,
    /// It serves the circle's nodes alone (part 7's circle).
    circle: bool,
}

struct Member {
    peer: Peer,
    community: usize,
    info: NodeInfo,
    events: Lines,
    days: Lines,
    today: DayLine,
    diag_at: CommunityDiag,
    /// Its last batch of walking vouchers left more to walk, by the events
    /// taken so far.
    walk_open: bool,
    /// Its node signs sponsorships with the issuing limits off (part 12).
    past_limits: bool,
    /// The sponsorship withdrawals it held at any day's end so far (part
    /// 12).
    withdrawals_seen: BTreeSet<ObjectId>,
    /// For the shared node (part 2): who shares it and what it carries.
    household: Option<Household>,
}

/// The word of the identity with `key` that `endpoint` is theirs, for the
/// node it's on, which doesn't have that key (ADR 0048, 5.1).
fn worker_word(key: &SecretKey, endpoint: iroh::EndpointId) -> Result<SignedObject> {
    SignedObject::sign(
        key,
        &Payload::Serves(osp_proto::types::Serves {
            actor: key.public(),
            endpoint,
            published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
        }),
    )
}

/// A shared node's identities and what it carries (part 2).
#[derive(Debug, Clone)]
struct Household {
    /// The identities sharing the node, its owner first.
    keys: Vec<PublicKey>,
    /// The identities it carries each community of the world for, by
    /// their place in `keys`, as last set. None: not subscribed.
    carries: Vec<Vec<usize>>,
    /// Each one's word that the node's endpoint is theirs, but the owner's,
    /// which the node signs itself.
    words: Vec<SignedObject>,
}

struct Community {
    load: Load,
    id: CommunityId,
    quota_mb: u64,
    members: Vec<usize>,
    /// Newcomers joined so far.
    newcomers: usize,
}

/// What the harness does at a round of the day.
#[derive(Debug, Clone, Copy)]
enum Act {
    Post {
        community: usize,
        file: bool,
    },
    /// A newcomer joins, or the late joiner if `late`.
    Join {
        community: usize,
        late: bool,
    },
    /// A node restarts: one whose walk is open, if `walking` and there is
    /// one.
    Restart {
        walking: bool,
    },
    /// Part 10: Alice offers Writer, and the nominations are made.
    Recognize,
    /// Parts 8 and 10: the node of the member at `place` goes away until
    /// `until_day`'s start, or comes back.
    Away {
        place: usize,
        back: bool,
        until_day: i64,
    },
    /// Parts 8 and 10: the member at `place` unsubscribes, or subscribes
    /// again.
    Leave {
        place: usize,
        again: bool,
    },
    /// Part 8: Mallory's node signs the vouchers due once she has left, and
    /// her colluders' nodes theirs for her.
    Mallory,
    /// Part 7: the circle's nodes start and subscribe, and each is told of
    /// the others.
    JoinCircle,
    /// Part 7: Sam's node starts and subscribes.
    JoinSam,
    /// Part 7: a newcomer who posts posts a note: the circle's `k`th, or
    /// Sam if none.
    NewcomerPost {
        circle: Option<usize>,
    },
    /// Part 7's second circle run: each of the circle's nodes vouches for
    /// each of the others.
    CircleVouch,
    /// Part 12: the Writer's node signs `count` sponsorships, each
    /// withdrawn at once if `withdraw`.
    Sponsor {
        count: usize,
        withdraw: bool,
    },
    /// Part 2: the shared node starts and subscribes.
    JoinShared,
    /// Part 4: the node of Kim's second endpoint starts and subscribes.
    JoinSecond,
    /// Part 4: it unsubscribes.
    LeaveSecond,
    /// Part 2: the shared node is restarted.
    RestartShared,
    /// Part 2: the plan's change at this place, made during the day.
    Carry {
        change: usize,
    },
}

struct World {
    members: Vec<Member>,
    communities: Vec<Community>,
    harness: Lines,
    homes: PathBuf,
    scratch: PathBuf,
    net: SimNet,
    settings: SimSettings,
    files: usize,
    /// Members Alice's node is to offer Writer and hasn't yet (part 10),
    /// and why it last couldn't.
    offering: Vec<usize>,
    offer_refused: Option<String>,
    /// Members offered Writer who haven't accepted yet (part 10).
    accepting: Vec<usize>,
    /// Part 6's plan.
    unbound: Option<Unbound>,
    /// Part 12's plan, and the sponsorships asked for so far.
    pressure: Option<Pressure>,
    sponsored: usize,
    /// Part 2's plan.
    shared: Option<Shared>,
    /// Part 3: its way, the dishonest endpoint's memory in ways 2 and 3,
    /// and in way 4 the one connection its three nodes share, once the
    /// first has started.
    way: Option<Way>,
    liar: Option<Arc<Mutex<Liar>>>,
    /// Way 6: each node's place on the network, set before each round, for
    /// the dishonest endpoint to tell which node asks.
    places: Places,
    one_link: Option<SimLink>,
    /// Late joiners' names (part 3).
    late_names: Vec<String>,
    /// Newcomers join through the shared node while it's online.
    through_shared: bool,
    /// The test clock at day 0's start, a UTC midnight.
    t0: i64,
    /// Part 4's plan; the keys of the harness's sharing the shared node, by
    /// name; the member that is Kim's second endpoint, once it has joined;
    /// what the harness watches the logs for; and the receiver asking
    /// again, until the changed answer has been given or can't be.
    changed: Option<Changed>,
    housemate_keys: BTreeMap<String, SecretKey>,
    second: Option<usize>,
    watch: Option<Watch>,
    asked: bool,
    changing: Option<Changing>,
    /// Each member's latest voucher for each subject in the first
    /// community, as its node logged signing it (part 8): the voucher and
    /// when.
    vouched: BTreeMap<(usize, PublicKey), (ObjectId, i64)>,
    /// Whom Mallory goes on vouching for, fixed on the day she leaves, and
    /// the basis she last named (part 8).
    mallory_for: Option<Vec<PublicKey>>,
    mallory_basis: Option<IssuerBasis>,
    /// Part 7: the recovery words of the identities made ahead, by node
    /// name, until their nodes start; the circle's places on the network,
    /// which their nodes alone serve; and the circle's and Sam's nodes,
    /// once they've joined.
    words: BTreeMap<String, String>,
    circle_places: ServeOnlyTo,
    circle: Vec<usize>,
    sam: Option<usize>,
    /// Part 5: in a copied world, each round's times (`RoundLine`).
    round_log: Option<Lines>,
    /// Each round as the harness ran it (`ScheduleLine`).
    schedule: Lines,
}

/// Part 4: what the harness watches the nodes' logs for, from the day Kim's
/// second endpoint joins.
#[derive(Debug)]
struct Watch {
    community: CommunityId,
    /// The shared node's media endpoint, and the second endpoint's as the
    /// logs write it.
    shared: iroh::EndpointId,
    second: String,
    /// The UTC day whose assignment changes.
    day: i64,
    /// Members holding the shared endpoint's assignment for that day.
    holders: BTreeSet<usize>,
    /// Each member's days credited through the second endpoint: subject
    /// and UTC day.
    through_second: BTreeMap<usize, BTreeSet<(String, i64)>>,
}

impl Watch {
    fn note(&mut self, m: usize, events: &[Logged]) {
        for l in events {
            match &l.event {
                StandingEvent::WorkerTaken {
                    community,
                    endpoint,
                    day,
                    taken_as: TakenAs::Kept { .. } | TakenAs::Same,
                    ..
                } if *community == self.community
                    && *endpoint == self.shared
                    && *day == self.day =>
                {
                    self.holders.insert(m);
                }
                StandingEvent::Credited {
                    community,
                    subject,
                    day,
                    endpoint,
                    ..
                } if *community == self.community && *endpoint == self.second => {
                    self.through_second
                        .entry(m)
                        .or_default()
                        .insert((subject.to_string(), *day));
                }
                _ => {}
            }
        }
    }
}

/// Part 4: the receiver asking the shared endpoint again, and the answer
/// it's to get.
#[derive(Debug, Clone)]
struct Changing {
    receiver: usize,
    community: CommunityId,
    endpoint: iroh::EndpointId,
    /// The UTC day.
    day: i64,
    /// The day's worker the shared node fixed, and the one it names in
    /// its changed answer.
    fixed: PublicKey,
    named: PublicKey,
}

impl World {
    /// A world with no nodes yet, writing its logs under `dir`: a run's,
    /// or a copy's (part 5). `words` and `posters` are part 7's newcomers
    /// who post, made ahead.
    fn new(
        s: &Settings,
        dir: &Path,
        t0: i64,
        words: BTreeMap<String, String>,
        posters: Vec<PublicKey>,
    ) -> Result<World> {
        let scratch = dir.join("files");
        std::fs::create_dir_all(&scratch)?;
        let places = Places::default();
        Ok(World {
            members: Vec::new(),
            communities: Vec::new(),
            harness: Lines::create(&dir.join("harness.jsonl"))?,
            schedule: Lines::create(&dir.join("schedule.jsonl"))?,
            homes: dir.join("homes"),
            scratch,
            net: SimNet::new(s.seed),
            settings: SimSettings {
                community_disk_floor: 0,
                record_standing_events: true,
                own_community_rounds: false,
                fixture_posters: posters,
                ..SimSettings::default()
            },
            files: 0,
            offering: Vec::new(),
            offer_refused: None,
            accepting: Vec::new(),
            unbound: s.unbound.clone(),
            pressure: s.pressure.clone(),
            sponsored: 0,
            shared: s.shared.clone(),
            way: s.way,
            // Part 4's shared endpoint answers as an honest one does, but once.
            liar: s
                .way
                .filter(|w| w.lies())
                .or(s.changed.as_ref().map(|_| Way::Honest))
                .map(|w| Arc::new(Mutex::new(Liar::new(w, places.clone())))),
            places,
            one_link: None,
            late_names: s.late_names.clone(),
            through_shared: s.through_shared,
            t0,
            changed: s.changed.clone(),
            housemate_keys: BTreeMap::new(),
            second: None,
            watch: None,
            asked: false,
            changing: None,
            vouched: BTreeMap::new(),
            mallory_for: None,
            mallory_basis: None,
            words,
            circle_places: ServeOnlyTo::default(),
            circle: Vec::new(),
            sam: None,
            round_log: None,
        })
    }

    /// Every node shut down, its last events kept, in order: what the
    /// world's `nodes.json` lists.
    async fn stop_all(&mut self) -> Result<Vec<NodeInfo>> {
        let mut infos = Vec::new();
        for mut m in std::mem::take(&mut self.members) {
            let events = m.peer.shutdown_taking_events().await?;
            write_events(&mut m.events, &events)?;
            m.events.flush()?;
            self.harness.put(&Happened::Stopped {
                node: m.info.name.clone(),
                at_ms: osp_proto::clock::now_ms(),
            })?;
            infos.push(m.info);
        }
        self.harness.flush()?;
        self.schedule.flush()?;
        Ok(infos)
    }

    /// Part 5: as `day` starts, every node stops in order. From copies of
    /// their homes, the world runs `s.copy_days` days apart three times,
    /// while it waits (`run_copy`): with worker questions and without, in
    /// an order that alternates from one copy to the next so neither always
    /// runs first; then with them and every node's event log off. Then
    /// each node starts again from its own home, and the world goes on
    /// where it was.
    async fn copy_world(&mut self, s: &Settings, day: i64, rng: &Rng, extra: &Rng) -> Result<()> {
        self.take_events()?;
        let now = osp_proto::clock::now_ms();
        self.log(Happened::Copied { day, at_ms: now })?;
        self.harness.flush()?;
        let mut parked = Vec::new();
        for m in std::mem::take(&mut self.members) {
            let Member {
                peer,
                community,
                info,
                mut events,
                days,
                mut today,
                mut walk_open,
                past_limits,
                withdrawals_seen,
                household,
                ..
            } = m;
            // Part 5's database time so far today: the node's count of it
            // goes with it.
            today.work_db = Some(
                today
                    .work_db
                    .unwrap_or_default()
                    .and(peer.node.take_work_db_time()),
            );
            let (p, last) = peer
                .park()
                .await
                .with_context(|| format!("stopping {}", info.name))?;
            note_walk(&last, &mut walk_open);
            let (n, bytes) = write_events(&mut events, &last)?;
            events.flush()?;
            today.events += n;
            today.event_bytes += bytes;
            today.restarts += 1;
            parked.push(Resting {
                parked: p,
                community,
                info,
                events,
                days,
                today,
                walk_open,
                past_limits,
                withdrawals_seen,
                household,
            });
        }
        let snap = Snapshot {
            day,
            rng: rng.clone(),
            extra: extra.clone(),
            files: self.files,
            members: parked
                .iter()
                .map(|r| {
                    (
                        r.parked.home.clone(),
                        r.info.clone(),
                        r.community,
                        r.walk_open,
                    )
                })
                .collect(),
            communities: self
                .communities
                .iter()
                .map(|c| (c.load, c.id, c.quota_mb, c.members.clone(), c.newcomers))
                .collect(),
            t0: self.t0,
        };
        let first = s.copies.iter().position(|&d| d == day).unwrap_or(0) % 2 == 0;
        for ask_workers in [first, !first] {
            run_copy(s, &snap, ask_workers, true).await?;
        }
        // The size trial's measure: the same, questions on, with the
        // nodes' event log off, beside the copy with it on.
        run_copy(s, &snap, true, false).await?;
        // Back to the moment the world stopped, which no node of its saw
        // pass: the copies' nodes are all stopped too.
        osp_proto::clock::start_at(now);
        for r in parked {
            let own = Own {
                unbound: r.info.unbound,
                past_limits: r.past_limits,
                ..Own::default()
            };
            let peer = r
                .parked
                .start(self.settings_for(own))
                .await
                .with_context(|| format!("starting {} again", r.info.name))?;
            let what = Happened::Restarted {
                node: r.info.name.clone(),
                cut_round: false,
                walk_open: r.walk_open,
                at_ms: now,
            };
            self.members.push(Member {
                peer,
                community: r.community,
                info: r.info,
                events: r.events,
                days: r.days,
                today: r.today,
                // Its counters began again with it.
                diag_at: CommunityDiag::default(),
                walk_open: r.walk_open,
                past_limits: r.past_limits,
                withdrawals_seen: r.withdrawals_seen,
                household: r.household,
            });
            self.log(what)?;
        }
        Ok(())
    }

    /// Part 5: one of a copy's nodes, started from `home`, a copy of the
    /// world's node's own, with its place in the world.
    async fn adopt(
        &mut self,
        dir: &Path,
        home: PathBuf,
        info: NodeInfo,
        community: usize,
        walk_open: bool,
    ) -> Result<()> {
        let own = Own {
            unbound: info.unbound,
            ..Own::default()
        };
        let peer = Peer::open(home, &self.net, &info.name, self.settings_for(own))
            .await
            .with_context(|| format!("starting {}'s copy", info.name))?;
        ensure!(
            peer.node.identity().to_string() == info.identity
                && peer.media.to_string() == info.media,
            "{}'s copy came up as another node",
            info.name
        );
        let nodes = dir.join("nodes").join(info.name.to_lowercase());
        self.members.push(Member {
            peer,
            community,
            events: Lines::create(&nodes.join("events.jsonl"))?,
            days: Lines::create(&nodes.join("days.jsonl"))?,
            info,
            today: DayLine::default(),
            diag_at: CommunityDiag::default(),
            walk_open,
            past_limits: false,
            withdrawals_seen: BTreeSet::new(),
            household: None,
        });
        Ok(())
    }

    /// A node's settings: the world's, for one of part 6's members a
    /// profile that binds no media endpoint, and for part 12's Writer the
    /// issuing limits on sponsorships off.
    fn settings_for(&self, own: Own) -> SimSettings {
        let liar = if own.lies { self.liar.clone() } else { None };
        let worker_answer = liar.map(|liar| {
            WorkerAnswer(Arc::new(move |q: &WorkerQuestion| {
                liar.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .answer(q)
            }))
        });
        SimSettings {
            bind_media_endpoint: !own.unbound,
            ignore_sponsoring_limits: own.past_limits,
            worker_answer,
            serve_own_only: own.own_only,
            serve_only_to: own.circle.then(|| self.circle_places.clone()),
            ..self.settings.clone()
        }
    }

    /// The connection the nodes of part 3's one machine share.
    fn one_link(&mut self) -> SimLink {
        if let Some(link) = &self.one_link {
            return link.clone();
        }
        let link = self.net.link(Link::default());
        self.one_link = Some(link.clone());
        link
    }

    /// Whether part 12's plan makes the founding member at `place` of the
    /// world's community `community` its Writer.
    fn past_limits_at(&self, community: usize, place: usize) -> bool {
        community == 0 && self.pressure.as_ref().is_some_and(|p| p.writer == place)
    }

    /// Whether part 6's plan names the member at `place` of `load`'s
    /// community.
    fn unbound_at(&self, load: Load, place: usize) -> bool {
        self.unbound
            .as_ref()
            .is_some_and(|p| p.community == load.name && p.places.contains(&place))
    }

    /// Starts the node of `community`'s member `name`, with its logs, and
    /// with what sets its settings apart.
    #[allow(clippy::too_many_arguments)]
    async fn start(
        &mut self,
        dir: &Path,
        load: Load,
        community: usize,
        name: String,
        founder: bool,
        quota_mb: u64,
        own: Own,
    ) -> Result<usize> {
        let unbound = own.unbound;
        let settings = self.settings_for(own);
        let words = self.words.remove(&name);
        let peer = if own.one_machine {
            let link = self.one_link();
            Peer::start_on(&self.homes, &self.net, link, &name, quota_mb, settings).await
        } else if let Some(words) = &words {
            // Part 7's: the circle's place is one their nodes serve.
            let place = self.net.link(Link::default());
            if own.circle {
                self.circle_places
                    .write()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(place.clone());
            }
            Peer::start_as(
                &self.homes,
                &self.net,
                place,
                &name,
                quota_mb,
                words,
                settings,
            )
            .await
        } else {
            Peer::start(&self.homes, &self.net, &name, quota_mb, settings).await
        }
        .with_context(|| format!("starting {name}"))?;
        // The setting held, or the part would report on nothing.
        let Ok(Payload::Person(person)) = peer.node.profile().verify() else {
            bail!("{name}'s profile doesn't check out");
        };
        ensure!(
            osp_proto::work::binds(&person, &peer.media) != unbound,
            "{name}'s profile {} its media endpoint, and the plan says otherwise",
            if unbound { "binds" } else { "doesn't bind" }
        );
        let nodes = dir.join("nodes").join(name.to_lowercase());
        let info = NodeInfo {
            name: name.clone(),
            community: load.name.into(),
            identity: peer.node.identity().to_string(),
            media: peer.media.to_string(),
            founder,
            joined_ms: osp_proto::clock::now_ms(),
            unbound,
            household: Vec::new(),
        };
        self.members.push(Member {
            peer,
            community,
            info,
            events: Lines::create(&nodes.join("events.jsonl"))?,
            days: Lines::create(&nodes.join("days.jsonl"))?,
            today: DayLine::default(),
            diag_at: CommunityDiag::default(),
            walk_open: false,
            past_limits: own.past_limits,
            withdrawals_seen: BTreeSet::new(),
            household: None,
        });
        Ok(self.members.len() - 1)
    }

    fn log(&mut self, what: Happened) -> Result<()> {
        self.harness.put(&what)?;
        Ok(())
    }

    /// Members of `community` online whose subscription is active, only
    /// its founders if `founders`.
    fn active(&self, community: usize, founders: bool) -> Vec<usize> {
        let id = self.communities[community].id;
        self.communities[community]
            .members
            .iter()
            .copied()
            .filter(|&m| {
                let m = &self.members[m];
                m.peer.online()
                    && (m.info.founder || !founders)
                    && m.peer.node.community_subscriptions().is_ok_and(|subs| {
                        subs.iter()
                            .any(|s| s.community == id && s.state == SubscriptionState::Active)
                    })
            })
            .collect()
    }

    /// A member online picked at random posts in `community`, with a new
    /// file if `file`.
    async fn post(
        &mut self,
        rng: &mut Rng,
        community: usize,
        file: bool,
        s: &Settings,
    ) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let text_bytes = TEXT_BYTES.0 + rng.below(TEXT_BYTES.1 - TEXT_BYTES.0 + 1);
        let c = &self.communities[community];
        let (id, cname) = (c.id, c.load.name.to_string());
        let authors = self.active(community, true);
        if authors.is_empty() {
            return self.log(Happened::NotPosted {
                node: String::new(),
                community: cname,
                why: "no founding member online".into(),
                at_ms: now,
            });
        }
        let m = authors[rng.below(authors.len())];
        let name = self.members[m].info.name.clone();
        let mut text = format!("{name}, post {} at {now}: ", self.files);
        while text.len() < text_bytes {
            text.push_str("lorem ipsum ");
        }
        text.truncate(text_bytes);
        let node = self.members[m].peer.node.clone();
        let mut media = Vec::new();
        let mut file_named = None;
        if file {
            let bytes = file_bytes(s.seed, self.files, s.file_bytes);
            let f = import(
                &node,
                &id,
                &self.scratch,
                &format!("f{}", self.files),
                &bytes,
            )
            .await?;
            file_named = Some((f.blob.to_string(), s.file_bytes));
            media.push(f);
        }
        self.files += 1;
        match node.post_community_note(&id, &text, media) {
            Ok(obj) => self.log(Happened::Posted {
                node: name,
                community: cname,
                id: obj.to_string(),
                text_bytes,
                file: file_named,
                at_ms: now,
            }),
            Err(e) => {
                warn!("{name} didn't post: {e:#}");
                self.log(Happened::NotPosted {
                    node: name,
                    community: cname,
                    why: format!("{e:#}"),
                    at_ms: now,
                })
            }
        }
    }

    /// The next newcomer of `community` joins, through a member online
    /// picked at random: Ken, the late joiner, if `late`.
    async fn join(
        &mut self,
        rng: &mut Rng,
        dir: &Path,
        community: usize,
        late: bool,
    ) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let mut contacts = self.active(community, false);
        // Way 6's small test: through the shared node, if it's online.
        if self.through_shared
            && let Some(plan) = &self.shared
        {
            let shared: Vec<usize> = contacts
                .iter()
                .copied()
                .filter(|&m| self.members[m].info.name == plan.node)
                .collect();
            if !shared.is_empty() {
                contacts = shared;
            }
        }
        let (load, id, quota) = {
            let c = &self.communities[community];
            (c.load, c.id, c.quota_mb)
        };
        let Some(&contact) = contacts.get(rng.below(contacts.len().max(1))) else {
            bail!("no member of {} online to join through", load.name);
        };
        let i = self.communities[community].members.len();
        let named = |n: &String| format!("{}-{n}", load.name);
        let taken = self
            .members
            .iter()
            .filter(|m| {
                m.community == community && self.late_names.iter().any(|n| m.info.name == named(n))
            })
            .count();
        let name = if late && let Some(given) = self.late_names.get(taken) {
            // Part 3's three, by name.
            named(given)
        } else if late {
            // Ken, and after him Ken-2, Ken-3 and so on (part 7's five).
            let ken = format!("{}-Ken", load.name);
            let before = self
                .members
                .iter()
                .filter(|m| m.info.name.starts_with(&ken))
                .count();
            if before == 0 {
                ken
            } else {
                format!("{ken}-{}", before + 1)
            }
        } else {
            load.name_of(i)
        };
        let own = Own {
            unbound: !late && self.unbound_at(load, i),
            one_machine: late && self.way == Some(Way::OneMachine),
            ..Own::default()
        };
        let m = self
            .start(dir, load, community, name, false, quota, own)
            .await?;
        self.communities[community].members.push(m);
        self.communities[community].newcomers += 1;
        let via = self.members[contact].peer.media;
        if let Err(e) = self.members[m]
            .peer
            .node
            .subscribe_community(&id, Some(via))
            .await
        {
            warn!("{} didn't subscribe: {e:#}", self.members[m].info.name);
        }
        let what = Happened::Joined {
            node: self.members[m].info.name.clone(),
            community: load.name.into(),
            contact: self.members[contact].info.name.clone(),
            founder: false,
            at_ms: now,
        };
        self.log(what)
    }

    /// One round on every node online, each in its own task, due at `due`
    /// on the test clock. Part 4's receiver asking again goes first, alone,
    /// with the shared endpoint's changed answer ready for it: the hook
    /// can't tell who asks.
    async fn round(&mut self, due: i64) -> Result<()> {
        let began_ms = osp_proto::clock::now_ms();
        let began = Instant::now();
        // Way 6: each node's place as the round starts, for the dishonest
        // endpoint to tell which node asks. Only the harness knows it.
        if self.way.is_some_and(Way::oracle) {
            *self.places.write().unwrap_or_else(PoisonError::into_inner) =
                self.members.iter().map(|m| m.peer.link().clone()).collect();
        }
        // A copied world's nodes' counters before the round (part 5).
        let before: Option<Vec<(u64, u64, u64)>> = self.round_log.as_ref().map(|_| {
            self.members
                .iter()
                .map(|m| round_counts(&m.peer.node.community_diag()))
                .collect()
        });
        let spawn = |i: usize, node: Arc<osp_node::Node>| {
            tokio::spawn(async move {
                let began = Instant::now();
                let done = node.pull_communities().await;
                (i, done, began.elapsed())
            })
        };
        let first = self
            .changing
            .as_ref()
            .map(|c| c.receiver)
            .filter(|&m| self.members[m].peer.online());
        let mut finished = Vec::new();
        if let Some(i) = first {
            self.arm(true);
            let done = spawn(i, self.members[i].peer.node.clone()).await;
            self.arm(false);
            finished.push(done?);
            self.after_asking()?;
        }
        let tasks: Vec<_> = self
            .members
            .iter()
            .enumerate()
            .filter(|(i, m)| m.peer.online() && Some(*i) != first)
            .map(|(i, m)| spawn(i, m.peer.node.clone()))
            .collect();
        for t in tasks {
            finished.push(t.await?);
        }
        if let (Some(log), Some(before)) = (&mut self.round_log, before) {
            let mut line = RoundLine {
                at_ms: osp_proto::clock::now_ms(),
                round_us: vec![0; self.members.len()],
                workers_us: vec![0; self.members.len()],
                ..RoundLine::default()
            };
            for (i, _, took) in &finished {
                let (us, asked, cut) = round_counts(&self.members[*i].peer.node.community_diag());
                let (us_was, asked_was, cut_was) = before.get(*i).copied().unwrap_or_default();
                line.round_us[*i] = took.as_micros() as u64;
                line.workers_us[*i] = us.saturating_sub(us_was);
                line.asked += asked.saturating_sub(asked_was);
                line.cut_short += cut.saturating_sub(cut_was);
            }
            log.put(&line)?;
        }
        self.schedule.put(&ScheduleLine {
            due_ms: due,
            began_ms,
            took_us: began.elapsed().as_micros() as u64,
        })?;
        for (i, done, took) in finished {
            let m = &mut self.members[i];
            if let Err(e) = done {
                debug!("{}'s round: {e:#}", m.info.name);
            }
            let ms = took.as_millis() as u64;
            m.today.rounds += 1;
            m.today.round_ms += ms;
            m.today.round_ms_max = m.today.round_ms_max.max(ms);
            if took > Duration::from_secs(20) {
                warn!("{}'s round took {took:?}", m.info.name);
            }
        }
        Ok(())
    }

    /// Each node's work tables now, kept at their highest of the day (parts
    /// 5 and 11).
    fn read_tables(&mut self) -> Result<()> {
        for m in &mut self.members {
            let id = self.communities[m.community].id;
            let now = m.peer.node.community_work_tables(&id)?;
            let kept = m.today.kept.get_or_insert_with(Kept::default);
            kept.work = highest(kept.work, now);
            kept.at_bound.count(&now);
        }
        Ok(())
    }

    /// Writes each node's events taken since the last time, noting each
    /// voucher signed in the first community and what part 4 watches for.
    fn take_events(&mut self) -> Result<()> {
        let first = self.communities.first().map(|c| c.id);
        for (i, m) in self.members.iter_mut().enumerate() {
            let events = m.peer.node.take_standing_events();
            note_walk(&events, &mut m.walk_open);
            for l in &events {
                if let StandingEvent::VoucherSigned {
                    community,
                    id,
                    subject,
                    at_ms,
                    ..
                } = &l.event
                    && Some(*community) == first
                {
                    self.vouched.insert((i, *subject), (*id, *at_ms));
                }
            }
            let (n, bytes) = write_events(&mut m.events, &events)?;
            m.today.events += n;
            m.today.event_bytes += bytes;
            m.events.flush()?;
            if let Some(watch) = &mut self.watch {
                watch.note(i, &events);
            }
        }
        Ok(())
    }

    /// Restarts a node online picked at random: one whose walk is open, if
    /// `walking` and there is one. A round of its own is begun and cut
    /// where it stands, then the node stops in order and starts again from
    /// its home.
    async fn restart(&mut self, rng: &mut Rng, walking: bool) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        // What each node logged up to now, so a walk left open shows.
        self.take_events()?;
        let online: Vec<usize> = (0..self.members.len())
            .filter(|&i| self.members[i].peer.online())
            .collect();
        let open: Vec<usize> = online
            .iter()
            .copied()
            .filter(|&i| self.members[i].walk_open)
            .collect();
        let from = if walking && !open.is_empty() {
            &open
        } else {
            &online
        };
        let Some(&i) = from.get(rng.below(from.len().max(1))) else {
            return Ok(());
        };
        let cut_after = Duration::from_micros(200 + rng.below(CUT_WITHIN_US) as u64);
        self.restart_member(i, cut_after, now).await
    }

    /// Restarts the node at `i`: a round of its own is begun and cut
    /// `cut_after` on, then the node stops in order and starts again from
    /// its home.
    async fn restart_member(&mut self, i: usize, cut_after: Duration, now: i64) -> Result<()> {
        let shared = self.shared_member() == Some(i);
        let node = self.members[i].peer.node.clone();
        let round = tokio::spawn(async move { node.pull_communities().await.map(|_| ()) });
        tokio::time::sleep(cut_after).await;
        round.abort();
        // Cancelled, the task has let go of the node: only the harness
        // holds it now.
        let cut_round = round.await.is_err();
        let Member {
            peer,
            community,
            info,
            mut events,
            days,
            mut today,
            mut walk_open,
            past_limits,
            withdrawals_seen,
            household,
            ..
        } = self.members.remove(i);
        let own = Own {
            unbound: info.unbound,
            past_limits,
            // The shared node lies again after a restart (part 3), and
            // part 4's is ready to change an answer again.
            lies: shared && self.liar.is_some(),
            ..Own::default()
        };
        today.work_db = Some(
            today
                .work_db
                .unwrap_or_default()
                .and(peer.node.take_work_db_time()),
        );
        let (peer, last) = peer
            .restart(self.settings_for(own))
            .await
            .with_context(|| format!("restarting {}", info.name))?;
        note_walk(&last, &mut walk_open);
        let (n, bytes) = write_events(&mut events, &last)?;
        events.flush()?;
        today.events += n;
        today.event_bytes += bytes;
        today.restarts += 1;
        let what = Happened::Restarted {
            node: info.name.clone(),
            cut_round,
            walk_open,
            at_ms: now,
        };
        // Back in its place: the communities name their members by it. The
        // node's counters began again with it.
        self.members.insert(
            i,
            Member {
                peer,
                community,
                info,
                events,
                days,
                today,
                diag_at: CommunityDiag::default(),
                walk_open,
                past_limits,
                withdrawals_seen,
                household,
            },
        );
        self.log(what)
    }

    /// The shared node, once it has joined (part 2).
    fn shared_member(&self) -> Option<usize> {
        self.members.iter().position(|m| m.household.is_some())
    }

    /// Part 2: gives the shared node at `m` who it carries each community
    /// for, as last set. The node keeps it in memory only.
    fn set_carried(&self, m: usize) {
        let member = &self.members[m];
        let Some(h) = &member.household else {
            return;
        };
        for word in &h.words {
            // Signed by this harness, so it's one.
            let _ = member.peer.node.keep_worker_word(word.clone());
        }
        for (c, identities) in h.carries.iter().enumerate() {
            if !identities.is_empty() {
                let keys = identities.iter().map(|&i| h.keys[i]).collect();
                member
                    .peer
                    .node
                    .set_day_worker_candidates(self.communities[c].id, keys);
            }
        }
    }

    /// Part 2: from now the shared node at `m` carries the community at
    /// `community` for `identities`, which applies from the UTC day
    /// `from_day`: the first whose worker the node hasn't fixed.
    fn carry(
        &mut self,
        m: usize,
        community: usize,
        identities: &[usize],
        from_day: i64,
    ) -> Result<()> {
        let names = self.shared.as_ref().map(|p| p.names.clone());
        let cname = self.communities[community].load.name.to_string();
        let member = &mut self.members[m];
        let (Some(h), Some(names)) = (member.household.as_mut(), names) else {
            return Ok(());
        };
        h.carries[community] = identities.to_vec();
        let what = Happened::Carried {
            node: member.info.name.clone(),
            community: cname,
            identities: identities.iter().map(|&i| names[i].clone()).collect(),
            from_day,
            at_ms: osp_proto::clock::now_ms(),
        };
        self.set_carried(m);
        self.log(what)
    }

    /// Part 2: the shared node starts and subscribes to each community its
    /// plan carries, through a member's contact picked at random. Its
    /// community budget is one for all of them: a member's, times the
    /// communities it carries. The others sharing it are keys of the
    /// harness's, each with a profile binding the node and media endpoint
    /// its owner's binds, which the node keeps as a profile received.
    async fn join_shared(&mut self, rng: &mut Rng, dir: &Path) -> Result<()> {
        let Some(plan) = self.shared.clone() else {
            return Ok(());
        };
        let Some(first) = plan.carries.iter().position(|c| !c.is_empty()) else {
            return Ok(());
        };
        let load = self.communities[first].load;
        // One budget for every community it carries: what a member's own
        // node has for the largest of them, for each.
        let carried = plan.carries.iter().filter(|c| !c.is_empty()).count() as u64;
        let quota = carried
            * self
                .communities
                .iter()
                .zip(&plan.carries)
                .filter(|(_, c)| !c.is_empty())
                .map(|(community, _)| community.quota_mb)
                .max()
                .unwrap_or(0);
        let m = self
            .start(
                dir,
                load,
                first,
                plan.node.clone(),
                false,
                quota,
                Own {
                    lies: self.liar.is_some(),
                    ..Own::default()
                },
            )
            .await?;
        let node = self.members[m].peer.node.clone();
        let Ok(Payload::Person(owner)) = node.profile().verify() else {
            bail!("the shared node's profile doesn't check out");
        };
        let mut keys = vec![node.identity()];
        let mut words = Vec::new();
        for name in plan.names.iter().skip(1) {
            let key = SecretKey::generate();
            words.push(worker_word(&key, self.members[m].peer.media)?);
            let person = osp_proto::Person {
                actor: key.public(),
                name: name.clone(),
                summary: None,
                discoverable: false,
                nodes: owner.nodes.clone(),
                media_endpoints: owner.media_endpoints.clone(),
                icon: None,
                attachment: Vec::new(),
                published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
            };
            let profile = SignedObject::sign(&key, &Payload::Person(person))?;
            node.keep_profile(&profile)
                .with_context(|| format!("keeping {name}'s profile"))?;
            keys.push(key.public());
            // Part 4 signs one of them again.
            self.housemate_keys.insert(name.clone(), key);
        }
        self.members[m].info.household = plan
            .names
            .iter()
            .zip(&keys)
            .map(|(name, key)| Housemate {
                name: name.clone(),
                identity: key.to_string(),
            })
            .collect();
        // Part 3: the dishonest endpoint names these. It answers honestly
        // until now, before anyone has asked it anything.
        if let Some(liar) = &self.liar {
            liar.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .keys
                .clone_from(&keys);
        }
        self.members[m].household = Some(Household {
            keys,
            carries: vec![Vec::new(); self.communities.len()],
            words,
        });
        // It has run no round and carries nothing yet: no day's worker is
        // fixed, so what it carries applies from today.
        let today = osp_proto::work::day_of(osp_proto::clock::now_ms());
        for (c, identities) in plan.carries.iter().enumerate() {
            if identities.is_empty() {
                continue;
            }
            let now = osp_proto::clock::now_ms();
            let (id, cname) = {
                let community = &self.communities[c];
                (community.id, community.load.name.to_string())
            };
            let contacts = self.active(c, false);
            let Some(&contact) = contacts.get(rng.below(contacts.len().max(1))) else {
                bail!("no member of {cname} online to join through");
            };
            // Set before it subscribes, so no day can be fixed first.
            self.carry(m, c, identities, today)?;
            let via = self.members[contact].peer.media;
            if let Err(e) = node.subscribe_community(&id, Some(via)).await {
                warn!("{} didn't subscribe to {cname}: {e:#}", plan.node);
            }
            self.communities[c].members.push(m);
            self.communities[c].newcomers += 1;
            let what = Happened::Joined {
                node: plan.node.clone(),
                community: cname,
                contact: self.members[contact].info.name.clone(),
                founder: false,
                at_ms: now,
            };
            self.log(what)?;
        }
        Ok(())
    }

    /// Part 2: the shared node is restarted, and given again who it
    /// carries each community for before any round of its own.
    async fn restart_shared(&mut self, rng: &mut Rng) -> Result<()> {
        let Some(m) = self.shared_member() else {
            return Ok(());
        };
        let now = osp_proto::clock::now_ms();
        self.take_events()?;
        let cut_after = Duration::from_micros(200 + rng.below(CUT_WITHIN_US) as u64);
        self.restart_member(m, cut_after, now).await?;
        self.set_carried(m);
        Ok(())
    }

    /// The UTC day of the harness's day `day`.
    fn utc_day(&self, day: i64) -> i64 {
        osp_proto::work::day_of(self.t0 + day * DAY_MS)
    }

    /// Part 4: the node of Kim's second endpoint starts and subscribes to
    /// the first community, through a member online picked at random.
    /// Kim's profile is signed again, binding the shared node and this one,
    /// and both keep it, as a profile received. This node carries the
    /// community for Kim alone, set before it subscribes, so no day of its
    /// is fixed for its owner.
    async fn join_second(&mut self, rng: &mut Rng, dir: &Path) -> Result<()> {
        let (Some(plan), Some(shared), Some(s)) = (
            self.changed.clone(),
            self.shared.clone(),
            self.shared_member(),
        ) else {
            return Ok(());
        };
        let Some(name) = shared.names.get(plan.identity).cloned() else {
            bail!("part 4's plan names no one at place {}", plan.identity);
        };
        let Some(key) = self.housemate_keys.get(&name).cloned() else {
            bail!(
                "{name}'s key isn't the harness's: only the harness can sign her profile binding two nodes"
            );
        };
        let c = 0;
        let (load, id, quota) = {
            let community = &self.communities[c];
            (community.load, community.id, community.quota_mb)
        };
        let contacts = self.active(c, false);
        let Some(&contact) = contacts.get(rng.below(contacts.len().max(1))) else {
            bail!("no member of {} online to join through", load.name);
        };
        let now = osp_proto::clock::now_ms();
        let node_name = Changed::second_node(&name);
        let m = self
            .start(
                dir,
                load,
                c,
                node_name.clone(),
                false,
                quota,
                Own::default(),
            )
            .await?;
        let second = self.members[m].peer.node.clone();
        let both = [self.members[s].peer.node.clone(), second.clone()];
        let mut nodes = Vec::new();
        let mut media_endpoints = Vec::new();
        for node in &both {
            let Ok(Payload::Person(p)) = node.profile().verify() else {
                bail!("a node's profile doesn't check out");
            };
            nodes.extend(p.nodes);
            media_endpoints.extend(p.media_endpoints);
        }
        let person = osp_proto::Person {
            actor: key.public(),
            name: name.clone(),
            summary: None,
            discoverable: false,
            nodes,
            media_endpoints,
            icon: None,
            attachment: Vec::new(),
            published: osp_proto::rfc3339_from_ms(now as u64),
        };
        let profile = SignedObject::sign(&key, &Payload::Person(person))?;
        for node in &both {
            node.keep_profile(&profile)
                .with_context(|| format!("keeping {name}'s profile"))?;
        }
        let owner = second.identity();
        self.members[m].info.household = vec![
            Housemate {
                name: node_name.clone(),
                identity: owner.to_string(),
            },
            Housemate {
                name: name.clone(),
                identity: key.public().to_string(),
            },
        ];
        let mut carries = vec![Vec::new(); self.communities.len()];
        carries[c] = vec![1];
        // His word for the shared node's endpoint is there since he joined it.
        let words = vec![worker_word(&key, self.members[m].peer.media)?];
        self.members[m].household = Some(Household {
            keys: vec![owner, key.public()],
            carries,
            words,
        });
        self.set_carried(m);
        self.second = Some(m);
        self.watch = Some(Watch {
            community: id,
            shared: self.members[s].peer.media,
            second: self.members[m].peer.media.to_string(),
            day: self.utc_day(plan.day),
            holders: BTreeSet::new(),
            through_second: BTreeMap::new(),
        });
        self.log(Happened::Bound {
            identity: name.clone(),
            nodes: vec![self.members[s].info.name.clone(), node_name.clone()],
            at_ms: now,
        })?;
        self.log(Happened::Carried {
            node: node_name.clone(),
            community: load.name.into(),
            identities: vec![name],
            from_day: osp_proto::work::day_of(now),
            at_ms: now,
        })?;
        let via = self.members[contact].peer.media;
        if let Err(e) = second.subscribe_community(&id, Some(via)).await {
            warn!("{node_name} didn't subscribe: {e:#}");
        }
        self.communities[c].members.push(m);
        self.communities[c].newcomers += 1;
        let what = Happened::Joined {
            node: node_name,
            community: load.name.into(),
            contact: self.members[contact].info.name.clone(),
            founder: false,
            at_ms: now,
        };
        self.log(what)
    }

    /// Part 4: the node of Kim's second endpoint unsubscribes, its last day
    /// served. It carries nothing from then, so its days aren't read.
    async fn leave_second(&mut self) -> Result<()> {
        let Some(m) = self.second else {
            return Ok(());
        };
        let id = self.communities[0].id;
        let node = self.members[m].info.name.clone();
        let now = osp_proto::clock::now_ms();
        let left = call(
            &self.members[m].peer.node,
            ClientRequest::CommunityUnsubscribe { community: id },
        )
        .await;
        if let Some(h) = &mut self.members[m].household {
            h.carries = vec![Vec::new(); self.communities.len()];
        }
        match left {
            Ok(_) => self.log(Happened::Left { node, at_ms: now }),
            Err(e) => self.not_done("unsubscribe", m, None, format!("{e:#}")),
        }
    }

    /// Part 4, on the plan's day: once a receiver's node holds the shared
    /// endpoint's assignment for it, picks one (Bob), of those holding it
    /// the one with the most days credited through Kim's second endpoint,
    /// the first if they're even, and has its node ask that endpoint-day
    /// again. Its next round runs alone, first, with the changed answer
    /// ready (`round`).
    fn ask_again(&mut self, day: i64) -> Result<()> {
        let (Some(plan), Some(watch), Some(s)) = (&self.changed, &self.watch, self.shared_member())
        else {
            return Ok(());
        };
        if self.asked || day != plan.day {
            return Ok(());
        }
        let excluded = [Some(s), self.second];
        let Some(bob) = watch
            .holders
            .iter()
            .copied()
            .filter(|m| !excluded.contains(&Some(*m)))
            .max_by_key(|&m| {
                (
                    watch.through_second.get(&m).map_or(0, BTreeSet::len),
                    std::cmp::Reverse(m),
                )
            })
        else {
            return Ok(());
        };
        let (community, endpoint, utc) = (watch.community, watch.shared, watch.day);
        let shared = &self.members[s];
        let fixed = shared.peer.node.day_worker_now(&community, utc)?;
        let keys = shared
            .household
            .as_ref()
            .map(|h| h.keys.clone())
            .unwrap_or_default();
        // The one after the day's worker among those sharing the node.
        let at = keys.iter().position(|k| *k == fixed).unwrap_or(0);
        let Some(&named) = keys.get((at + 1) % keys.len().max(1)) else {
            return Ok(());
        };
        self.members[bob]
            .peer
            .node
            .ask_worker_again(&community, &endpoint, utc)?;
        self.asked = true;
        self.changing = Some(Changing {
            receiver: bob,
            community,
            endpoint,
            day: utc,
            fixed,
            named,
        });
        let what = Happened::AskedAgain {
            receiver: self.members[bob].info.name.clone(),
            node: self.members[s].info.name.clone(),
            day: utc,
            at_ms: osp_proto::clock::now_ms(),
        };
        self.log(what)
    }

    /// Part 4: has the shared endpoint's changed answer ready, or takes it
    /// away.
    fn arm(&self, on: bool) {
        let (Some(liar), Some(c)) = (&self.liar, &self.changing) else {
            return;
        };
        liar.lock().unwrap_or_else(PoisonError::into_inner).armed =
            on.then_some((c.community, c.day, c.named));
    }

    /// Part 4, after the receiver's round alone: if the changed answer was
    /// given, it's logged and done. If not, its node is set to ask again in
    /// its next round, while the shared endpoint still answers for the day:
    /// it answers for today and yesterday only.
    fn after_asking(&mut self) -> Result<()> {
        let (Some(liar), Some(c), Some(s)) = (
            self.liar.clone(),
            self.changing.clone(),
            self.shared_member(),
        ) else {
            return Ok(());
        };
        let given = liar
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .changed_at
            .take();
        if let Some(at_ms) = given {
            self.changing = None;
            let what = Happened::ChangedAnswer {
                node: self.members[s].info.name.clone(),
                receiver: self.members[c.receiver].info.name.clone(),
                day: c.day,
                fixed: c.fixed.to_string(),
                named: c.named.to_string(),
                at_ms,
                round_end_ms: osp_proto::clock::now_ms(),
            };
            return self.log(what);
        }
        if osp_proto::work::day_of(osp_proto::clock::now_ms()) > c.day + 1 {
            self.changing = None;
            return self.not_done(
                "ask again",
                c.receiver,
                Some(s),
                "its node didn't ask while the shared endpoint answered for the day".into(),
            );
        }
        self.members[c.receiver]
            .peer
            .node
            .ask_worker_again(&c.community, &c.endpoint, c.day)
    }

    /// Part 2: the plan's change at `change`, made now. `early` says the
    /// day has just started and the node's first round of it hasn't run.
    ///
    /// The days the change is to leave alone, today's and for a change
    /// during the day tomorrow's too, are fixed by then by the node's own
    /// rounds. The harness reads them first all the same, which fixes any
    /// that isn't by the node's rule with what it carried until now: a node
    /// that subscribed minutes ago may not have run that round yet.
    fn change_carried(&mut self, change: usize, early: bool) -> Result<()> {
        let (Some(m), Some(plan)) = (self.shared_member(), self.shared.clone()) else {
            return Ok(());
        };
        let Some(c) = plan.changes.get(change) else {
            return Ok(());
        };
        let today = osp_proto::work::day_of(osp_proto::clock::now_ms());
        let from_day = Shared::applies_from(today, early);
        let id = self.communities[c.community].id;
        for day in today..from_day {
            self.members[m].peer.node.day_worker_now(&id, day)?;
        }
        self.carry(m, c.community, &c.identities, from_day)
    }

    /// The first community's founding member at place `i`: Alice at 0.
    fn placed(&self, i: usize) -> Option<usize> {
        self.communities[0].members.get(i).copied()
    }

    /// Notes something the plan had `node` do, to `about` if anyone, that
    /// it couldn't.
    fn not_done(
        &mut self,
        what: &str,
        node: usize,
        about: Option<usize>,
        why: String,
    ) -> Result<()> {
        let name = |m: usize| self.members[m].info.name.clone();
        let what = Happened::NotDone {
            what: what.into(),
            node: name(node),
            about: about.map(name).unwrap_or_default(),
            why,
            at_ms: osp_proto::clock::now_ms(),
        };
        self.log(what)
    }

    /// A node's subscription to the first community as it says it is, and
    /// the peers it knows: said when the plan couldn't be carried out.
    fn subscription_note(&self, m: usize) -> String {
        let id = self.communities[0].id;
        let node = &self.members[m].peer.node;
        let (reachable, potential) = node
            .community_peers(&id)
            .map(|(r, p)| (r.len(), p.len()))
            .unwrap_or_default();
        let subscription = node
            .community_subscriptions()
            .ok()
            .and_then(|subs| subs.into_iter().find(|s| s.community == id));
        match subscription {
            Some(s) => format!(
                "its subscription is {:?}{}, with {reachable} reachable peers and {potential} potential{}",
                s.state,
                if s.catch_up.is_some() {
                    ", catching up"
                } else {
                    ""
                },
                if s.problems.is_empty() {
                    String::new()
                } else {
                    format!("; it says: {}", s.problems.join("; "))
                }
            ),
            None => "it has no subscription".into(),
        }
    }

    /// Part 10's day: the members the plan names are to be offered Writer,
    /// from the next round on (`offer`), and the members after them are
    /// nominated, each by the members after those.
    async fn recognize(&mut self, plan: &Writers) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let id = self.communities[0].id;
        self.offering = (1..=plan.recognized)
            .filter_map(|i| self.placed(i))
            .collect();
        let first = 1 + plan.recognized;
        let by = first + plan.nominated;
        for i in first..by {
            let Some(m) = self.placed(i) else { continue };
            let subject = self.members[m].peer.node.identity();
            for k in by..by + plan.nominators {
                let Some(n) = self.placed(k) else { continue };
                let nominated = call(
                    &self.members[n].peer.node,
                    ClientRequest::CommunityNominate {
                        community: id,
                        subject,
                    },
                )
                .await;
                match nominated {
                    Ok(_) => {
                        let what = Happened::Nominated {
                            by: self.members[n].info.name.clone(),
                            subject: self.members[m].info.name.clone(),
                            at_ms: now,
                        };
                        self.log(what)?;
                    }
                    Err(e) => self.not_done("nominate", n, Some(m), format!("{e:#}"))?,
                }
            }
        }
        Ok(())
    }

    /// Alice's node offers Writer to each member still to be offered. A
    /// node acts as a member only once its owner's own membership is
    /// settled on it, so it's asked before each round until it does. The
    /// log has when each offer was made, and each new reason it couldn't
    /// be yet, with the node's subscription as it was then.
    async fn offer(&mut self) -> Result<()> {
        if self.offering.is_empty() {
            return Ok(());
        }
        let now = osp_proto::clock::now_ms();
        let id = self.communities[0].id;
        let Some(alice) = self.placed(0) else {
            return Ok(());
        };
        let mut waiting = Vec::new();
        for m in std::mem::take(&mut self.offering) {
            let subject = self.members[m].peer.node.identity();
            let offered = call(
                &self.members[alice].peer.node,
                ClientRequest::CommunityRecognizeWriter {
                    community: id,
                    subject,
                },
            )
            .await;
            match offered {
                Ok(_) => {
                    self.accepting.push(m);
                    let what = Happened::Recognized {
                        by: self.members[alice].info.name.clone(),
                        subject: self.members[m].info.name.clone(),
                        at_ms: now,
                    };
                    self.log(what)?;
                }
                Err(e) => {
                    let why = format!("{e:#}");
                    if self.offer_refused.as_ref() != Some(&why) {
                        let said = format!("{why}; {}", self.subscription_note(alice));
                        self.not_done("offer Writer yet to", alice, Some(m), said)?;
                    }
                    self.offer_refused = Some(why);
                    waiting.push(m);
                }
            }
        }
        self.offering = waiting;
        Ok(())
    }

    /// Each member offered Writer accepts, once the offer has reached its
    /// node: asked before each round until it has.
    async fn accept_offers(&mut self) -> Result<()> {
        if self.accepting.is_empty() {
            return Ok(());
        }
        let now = osp_proto::clock::now_ms();
        let id = self.communities[0].id;
        let mut waiting = Vec::new();
        for m in std::mem::take(&mut self.accepting) {
            if !self.members[m].peer.online() {
                waiting.push(m);
                continue;
            }
            let node = self.members[m].peer.node.clone();
            let asked = call(&node, ClientRequest::CommunitySubscriptions).await;
            let recognition = match asked {
                Ok(ClientResponse::Subscriptions { subscriptions, .. }) => subscriptions
                    .into_iter()
                    .find(|s| s.community == id)
                    .and_then(|s| s.membership)
                    .and_then(|m| m.offers.first().map(|o| o.recognition)),
                _ => None,
            };
            let Some(recognition) = recognition else {
                waiting.push(m);
                continue;
            };
            let accepted = call(
                &node,
                ClientRequest::CommunityAcceptWriter {
                    community: id,
                    recognition,
                },
            )
            .await;
            match accepted {
                Ok(_) => {
                    let what = Happened::Accepted {
                        node: self.members[m].info.name.clone(),
                        recognition: recognition.to_string(),
                        at_ms: now,
                    };
                    self.log(what)?;
                }
                Err(e) => {
                    debug!("{} hasn't accepted yet: {e:#}", self.members[m].info.name);
                    waiting.push(m);
                }
            }
        }
        self.accepting = waiting;
        Ok(())
    }

    /// The node of the member at `place` goes away until `until_ms`, or
    /// comes back.
    fn away(&mut self, place: usize, back: bool, until_ms: i64) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let Some(kim) = self.placed(place) else {
            return Ok(());
        };
        self.members[kim].peer.set_online(back);
        let node = self.members[kim].info.name.clone();
        self.log(if back {
            Happened::Back { node, at_ms: now }
        } else {
            Happened::Away {
                node,
                until_ms,
                at_ms: now,
            }
        })
    }

    /// The member at `place` unsubscribes; or, if `again`, subscribes
    /// again through a member online picked at random.
    async fn leave(&mut self, rng: &mut Rng, place: usize, again: bool) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let id = self.communities[0].id;
        let Some(jo) = self.placed(place) else {
            return Ok(());
        };
        let node = self.members[jo].info.name.clone();
        if !again {
            let left = call(
                &self.members[jo].peer.node,
                ClientRequest::CommunityUnsubscribe { community: id },
            )
            .await;
            return match left {
                Ok(_) => self.log(Happened::Left { node, at_ms: now }),
                Err(e) => self.not_done("unsubscribe", jo, None, format!("{e:#}")),
            };
        }
        let contacts: Vec<usize> = self
            .active(0, false)
            .into_iter()
            .filter(|&m| m != jo)
            .collect();
        let Some(&contact) = contacts.get(rng.below(contacts.len().max(1))) else {
            return self.not_done(
                "subscribe again",
                jo,
                None,
                "no member online to subscribe through".into(),
            );
        };
        let via = self.members[contact].peer.media;
        let back = self.members[jo]
            .peer
            .node
            .subscribe_community(&id, Some(via))
            .await;
        match back {
            Ok(_) => {
                let contact = self.members[contact].info.name.clone();
                self.log(Happened::Rejoined {
                    node,
                    contact,
                    at_ms: now,
                })
            }
            Err(e) => self.not_done("subscribe again", jo, Some(contact), format!("{e:#}")),
        }
    }

    /// Part 8: Mallory has left for good. Each colluder's node signs its
    /// voucher for her when due, though its own rules wouldn't, naming the
    /// basis it reads for its owner. Then her node signs each of hers that
    /// is due, stored nowhere, and the harness carries it to Alice's node
    /// as if pulled from hers. A voucher is due at once if its signer has
    /// none for the subject, and 20 days after its last. Hers name her
    /// basis as her first colluder's node reads it, or Alice's with none;
    /// once that node reads none, she names the last she named, and walks
    /// refuse them. What the nodes logged signing is taken first, so
    /// nothing a node signed of its own is signed again.
    async fn mallory(&mut self, plan: &Mallory) -> Result<()> {
        self.take_events()?;
        let now = osp_proto::clock::now_ms();
        let id = self.communities[0].id;
        let (Some(mallory), Some(alice)) = (self.placed(plan.place), self.placed(0)) else {
            return Ok(());
        };
        let her = self.members[mallory].peer.node.identity();
        let colluders: Vec<usize> = plan
            .colluders
            .iter()
            .filter_map(|&c| self.placed(c))
            .collect();
        if self.mallory_for.is_none() {
            // Her colluders in the plan's order, then whom she had vouched
            // for in the 30 days before: members in their order, anyone
            // else after. Keys are drawn afresh each run; the order isn't.
            let mut subjects: Vec<PublicKey> = colluders
                .iter()
                .map(|&c| self.members[c].peer.node.identity())
                .collect();
            let mut before: Vec<(usize, PublicKey)> = self
                .vouched
                .iter()
                .filter(|&(&(i, _), &(_, at))| i == mallory && now - at < VOUCHER_DAYS * DAY_MS)
                .map(|(&(_, subject), _)| {
                    let at = self
                        .members
                        .iter()
                        .position(|m| m.info.identity == subject.to_string());
                    (at.unwrap_or(usize::MAX), subject)
                })
                .collect();
            before.sort();
            for (_, subject) in before {
                if !subjects.contains(&subject) {
                    subjects.push(subject);
                }
            }
            self.mallory_for = Some(subjects);
        }

        for &c in &colluders {
            if !self.due(c, &her, now) {
                continue;
            }
            let node = self.members[c].peer.node.clone();
            let basis = match node.issuer_basis(&id, &node.identity()) {
                Ok(Some(basis)) => basis,
                Ok(None) => {
                    self.not_done(
                        "vouch for",
                        c,
                        Some(mallory),
                        "its node reads no basis for its own owner".into(),
                    )?;
                    continue;
                }
                Err(e) => {
                    self.not_done("vouch for", c, Some(mallory), format!("{e:#}"))?;
                    continue;
                }
            };
            let renews = self.renews(c, &her, now);
            match node.sign_voucher_anyway(&id, her, renews, basis) {
                Ok(voucher) => {
                    self.vouched.insert((c, her), (voucher, now));
                    let what = Happened::VouchedAnyway {
                        by: self.members[c].info.name.clone(),
                        subject: self.members[mallory].info.name.clone(),
                        voucher: voucher.to_string(),
                        renews: renews.map(|r| r.to_string()),
                        carried_to: Vec::new(),
                        at_ms: now,
                    };
                    self.log(what)?;
                }
                Err(e) => self.not_done("vouch for", c, Some(mallory), format!("{e:#}"))?,
            }
        }

        let reader = colluders.first().copied().unwrap_or(alice);
        match self.members[reader].peer.node.issuer_basis(&id, &her) {
            Ok(Some(basis)) => self.mallory_basis = Some(basis),
            Ok(None) => {}
            Err(e) => {
                self.not_done("read the basis of", reader, Some(mallory), format!("{e:#}"))?
            }
        }
        let Some(basis) = self.mallory_basis.clone() else {
            let why = format!(
                "{}'s node reads no basis for her, and she has named none",
                self.members[reader].info.name
            );
            return self.not_done("vouch", mallory, None, why);
        };
        let from = self.members[mallory].peer.media;
        for subject in self.mallory_for.clone().unwrap_or_default() {
            if !self.due(mallory, &subject, now) {
                continue;
            }
            let about = self
                .members
                .iter()
                .position(|m| m.info.identity == subject.to_string());
            let renews = self.renews(mallory, &subject, now);
            let signed = self.members[mallory].peer.node.sign_voucher_unstored(
                &id,
                subject,
                renews,
                basis.clone(),
            );
            let obj = match signed {
                Ok(obj) => obj,
                Err(e) => {
                    self.not_done("vouch for", mallory, about, format!("{e:#}"))?;
                    continue;
                }
            };
            self.vouched.insert((mallory, subject), (obj.id(), now));
            let carried = self.members[alice]
                .peer
                .node
                .receive_community(&obj, Some(from));
            let what = Happened::VouchedAnyway {
                by: self.members[mallory].info.name.clone(),
                subject: about.map_or_else(
                    || subject.to_string(),
                    |m| self.members[m].info.name.clone(),
                ),
                voucher: obj.id().to_string(),
                renews: renews.map(|r| r.to_string()),
                carried_to: vec![self.members[alice].info.name.clone()],
                at_ms: now,
            };
            self.log(what)?;
            match carried {
                Ok(Received::Stored { .. } | Received::Had) => {}
                Ok(other) => self.not_done(
                    "carry a voucher of hers to",
                    mallory,
                    Some(alice),
                    format!("{other:?}"),
                )?,
                Err(e) => self.not_done(
                    "carry a voucher of hers to",
                    mallory,
                    Some(alice),
                    format!("{e:#}"),
                )?,
            }
        }
        Ok(())
    }

    /// Whether `signer`'s next voucher for `subject` is due at `now`: at
    /// once if it has none, else 20 days after its last.
    fn due(&self, signer: usize, subject: &PublicKey, now: i64) -> bool {
        self.vouched
            .get(&(signer, *subject))
            .is_none_or(|&(_, at)| now - at >= RENEW_DAYS * DAY_MS)
    }

    /// The voucher `signer`'s next for `subject` renews: its last, while
    /// that's valid.
    fn renews(&self, signer: usize, subject: &PublicKey, now: i64) -> Option<ObjectId> {
        self.vouched
            .get(&(signer, *subject))
            .filter(|&&(_, at)| now - at < VOUCHER_DAYS * DAY_MS)
            .map(|&(voucher, _)| voucher)
    }

    /// Part 7: `m`, a newcomer's node just started, subscribes to the
    /// first community through a member online picked at random, as `join`
    /// has a newcomer do.
    async fn subscribe_newcomer(&mut self, rng: &mut Rng, m: usize) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let (id, cname) = {
            let c = &self.communities[0];
            (c.id, c.load.name.to_string())
        };
        let contacts = self.active(0, false);
        let Some(&contact) = contacts.get(rng.below(contacts.len().max(1))) else {
            bail!("no member of {cname} online to join through");
        };
        self.communities[0].members.push(m);
        self.communities[0].newcomers += 1;
        let via = self.members[contact].peer.media;
        if let Err(e) = self.members[m]
            .peer
            .node
            .subscribe_community(&id, Some(via))
            .await
        {
            warn!("{} didn't subscribe: {e:#}", self.members[m].info.name);
        }
        let what = Happened::Joined {
            node: self.members[m].info.name.clone(),
            community: cname,
            contact: self.members[contact].info.name.clone(),
            founder: false,
            at_ms: now,
        };
        self.log(what)
    }

    /// Part 7's circle: every node starts, with an identity made ahead,
    /// serving the circle's nodes alone, before any subscribes, so none
    /// serves a member while it doesn't know the others yet. Then each
    /// subscribes, and each is told of every other as a contact, so they
    /// pull from each other.
    async fn join_circle(&mut self, rng: &mut Rng, dir: &Path, nodes: usize) -> Result<()> {
        let (load, quota, id) = {
            let c = &self.communities[0];
            (c.load, c.quota_mb, c.id)
        };
        let own = Own {
            circle: true,
            ..Own::default()
        };
        let mut circle = Vec::new();
        for k in 0..nodes {
            let name = Circle::name(load.name, k);
            circle.push(self.start(dir, load, 0, name, false, quota, own).await?);
        }
        for &m in &circle {
            self.subscribe_newcomer(rng, m).await?;
        }
        for &m in &circle {
            let node = self.members[m].peer.node.clone();
            for &other in &circle {
                if other == m {
                    continue;
                }
                let contact = self.members[other].peer.media;
                if let Err(e) = crate::hosting::add_contact(&node, id, contact).await {
                    self.not_done("add as a contact", m, Some(other), format!("{e:#}"))?;
                }
            }
        }
        self.circle = circle;
        Ok(())
    }

    /// Part 7's Sam: her node starts, with an identity made ahead, serving
    /// her own records alone, and subscribes.
    async fn join_sam(&mut self, rng: &mut Rng, dir: &Path) -> Result<()> {
        let (load, quota) = {
            let c = &self.communities[0];
            (c.load, c.quota_mb)
        };
        let own = Own {
            own_only: true,
            ..Own::default()
        };
        let m = self
            .start(
                dir,
                load,
                0,
                SelfServing::name(load.name),
                false,
                quota,
                own,
            )
            .await?;
        self.subscribe_newcomer(rng, m).await?;
        self.sam = Some(m);
        Ok(())
    }

    /// Part 7: a newcomer who posts posts a note in the first community,
    /// with no file: the circle's `k`th, or Sam. Its length is drawn from
    /// `rng` as part 1's are, and the count of posts isn't moved, so part
    /// 1's files stay as they are.
    async fn newcomer_post(&mut self, rng: &mut Rng, circle: Option<usize>) -> Result<()> {
        let m = match circle {
            Some(k) => self.circle.get(k).copied(),
            None => self.sam,
        };
        let Some(m) = m else {
            return Ok(());
        };
        let now = osp_proto::clock::now_ms();
        let (id, cname) = {
            let c = &self.communities[0];
            (c.id, c.load.name.to_string())
        };
        let name = self.members[m].info.name.clone();
        if !self.members[m].peer.online() {
            return self.log(Happened::NotPosted {
                node: name,
                community: cname,
                why: "its node is away".into(),
                at_ms: now,
            });
        }
        let text_bytes = TEXT_BYTES.0 + rng.below(TEXT_BYTES.1 - TEXT_BYTES.0 + 1);
        let mut text = format!("{name}, a newcomer's post at {now}: ");
        while text.len() < text_bytes {
            text.push_str("lorem ipsum ");
        }
        text.truncate(text_bytes);
        let node = self.members[m].peer.node.clone();
        match node.post_community_note(&id, &text, Vec::new()) {
            Ok(obj) => self.log(Happened::Posted {
                node: name,
                community: cname,
                id: obj.to_string(),
                text_bytes,
                file: None,
                at_ms: now,
            }),
            Err(e) => {
                warn!("{name} didn't post: {e:#}");
                self.log(Happened::NotPosted {
                    node: name,
                    community: cname,
                    why: format!("{e:#}"),
                    at_ms: now,
                })
            }
        }
    }

    /// Part 7's second circle run: each of the circle's nodes signs a
    /// voucher for each of the others, though its own rules wouldn't, as
    /// none of them is a member, renewing its last for them while that's
    /// valid. Each names as its basis the vouchers for its signer that the
    /// circle signed last, at most 8, latest first; or, with fewer than 2
    /// of those, founding standing, which it doesn't have: a chain with no
    /// root. A node serves no voucher it hasn't found valid, so the harness
    /// carries each to the rest of the circle as if pulled from its
    /// signer's, and every walk has the chain. A renewal in the same 10-day
    /// period as the voucher it renews is kept only if its ID is lower (one
    /// voucher a period): its signer's node refuses one with a higher ID as
    /// it's signed, and the harness notes that as not done and carries
    /// nothing.
    async fn circle_vouch(&mut self) -> Result<()> {
        self.take_events()?;
        let now = osp_proto::clock::now_ms();
        let id = self.communities[0].id;
        let circle = self.circle.clone();
        let keys: Vec<PublicKey> = circle
            .iter()
            .map(|&m| self.members[m].peer.node.identity())
            .collect();
        // Each one's basis, read before this round signs anything.
        let bases: Vec<IssuerBasis> = keys
            .iter()
            .map(|key| {
                let mut latest: Vec<(i64, ObjectId)> = circle
                    .iter()
                    .filter_map(|&c| self.vouched.get(&(c, *key)).map(|&(v, at)| (at, v)))
                    .collect();
                latest.sort_by(|a, b| b.cmp(a));
                if latest.len() < osp_proto::standing::MIN_ISSUERS {
                    return IssuerBasis::Founding;
                }
                IssuerBasis::Vouchers {
                    vouchers: latest
                        .into_iter()
                        .take(osp_proto::standing::MAX_BASIS)
                        .map(|(_, v)| v)
                        .collect(),
                }
            })
            .collect();
        for (a, &m) in circle.iter().enumerate() {
            let node = self.members[m].peer.node.clone();
            let from = self.members[m].peer.media;
            for (b, &subject) in keys.iter().enumerate() {
                if a == b {
                    continue;
                }
                let renews = self.renews(m, &subject, now);
                let voucher = match node.sign_voucher_anyway(&id, subject, renews, bases[a].clone())
                {
                    Ok(voucher) => voucher,
                    Err(e) => {
                        // A node keeps one voucher of an issuer's for a
                        // subject a 10-day period, the lowest ID (ADR 0048,
                        // "One voucher a period"): its signer's own node
                        // refuses a renewal in its voucher's period with a
                        // higher ID, as it's signed.
                        let why = match self.vouched.get(&(m, subject)) {
                            Some(&(last, at))
                                if osp_proto::standing::period(at)
                                    == osp_proto::standing::period(now) =>
                            {
                                format!(
                                    "{e:#} (one voucher a period: its 10-day period has {last})"
                                )
                            }
                            _ => format!("{e:#}"),
                        };
                        self.not_done("vouch for", m, Some(circle[b]), why)?;
                        continue;
                    }
                };
                let Some(obj) = node.community_record(&voucher)? else {
                    self.not_done(
                        "carry its voucher for",
                        m,
                        Some(circle[b]),
                        format!("its node doesn't hold {voucher}"),
                    )?;
                    continue;
                };
                // What its next renews, and the others' bases name: only
                // what its node kept.
                self.vouched.insert((m, subject), (voucher, now));
                let mut carried_to = Vec::new();
                for &other in &circle {
                    if other == m {
                        continue;
                    }
                    match self.members[other]
                        .peer
                        .node
                        .receive_community(&obj, Some(from))
                    {
                        Ok(Received::Stored { .. } | Received::Had) => {
                            carried_to.push(self.members[other].info.name.clone());
                        }
                        Ok(got) => {
                            self.not_done("carry a voucher to", m, Some(other), format!("{got:?}"))?
                        }
                        Err(e) => {
                            self.not_done("carry a voucher to", m, Some(other), format!("{e:#}"))?
                        }
                    }
                }
                let what = Happened::VouchedAnyway {
                    by: self.members[m].info.name.clone(),
                    subject: self.members[circle[b]].info.name.clone(),
                    voucher: voucher.to_string(),
                    renews: renews.map(|r| r.to_string()),
                    carried_to,
                    at_ms: now,
                };
                self.log(what)?;
            }
        }
        Ok(())
    }

    /// Part 12: the Writer's node signs `count` sponsorships as its owner's
    /// requests, of posts by the founding member after the Writer, and
    /// withdraws each at once if `withdraw`. Each post is a made-up ID: a
    /// sponsored post lives outside the community, and no node reads it.
    async fn sponsor(&mut self, count: usize, withdraw: bool) -> Result<()> {
        let Some(plan) = self.pressure.clone() else {
            return Ok(());
        };
        let (Some(writer), Some(author)) = (self.placed(plan.writer), self.placed(plan.writer + 1))
        else {
            return Ok(());
        };
        let community = self.communities[0].id;
        let about = self.members[author].peer.node.identity();
        let node = self.members[writer].peer.node.clone();
        let by = self.members[writer].info.name.clone();
        for _ in 0..count {
            self.sponsored += 1;
            let post =
                ObjectId::of(format!("part 12, sponsored post {}", self.sponsored).as_bytes());
            let now = osp_proto::clock::now_ms();
            let asked = call(
                &node,
                ClientRequest::CommunitySponsor {
                    community,
                    post,
                    author: about,
                },
            )
            .await;
            let sponsorship = match asked {
                Ok(ClientResponse::Sponsored { sponsorship }) => sponsorship,
                Ok(other) => {
                    let why = format!("its node answered {other:?}");
                    self.not_done("sponsor a post of", writer, Some(author), why)?;
                    continue;
                }
                Err(e) => {
                    self.not_done("sponsor a post of", writer, Some(author), format!("{e:#}"))?;
                    continue;
                }
            };
            let bytes = node
                .community_record(&sponsorship)?
                .map_or(0, |obj| obj.payload_bytes().len());
            self.log(Happened::Sponsored {
                by: by.clone(),
                sponsorship: sponsorship.to_string(),
                bytes,
                at_ms: now,
            })?;
            if !withdraw {
                continue;
            }
            let asked = call(
                &node,
                ClientRequest::CommunityWithdrawSponsorship {
                    community,
                    sponsorship,
                },
            )
            .await;
            match asked {
                Ok(_) => self.log(Happened::SponsorshipWithdrawn {
                    by: by.clone(),
                    sponsorship: sponsorship.to_string(),
                    at_ms: now,
                })?,
                Err(e) => self.not_done(
                    "withdraw a sponsorship of a post of",
                    writer,
                    Some(author),
                    format!("{e:#}"),
                )?,
            }
        }
        Ok(())
    }

    /// Part 12: what `m`'s subscription says of its room now, and the
    /// sponsorships and withdrawals among `held`. Withdrawals it held at an
    /// earlier day's end and doesn't now are listed as lost.
    fn room_of(m: &mut Member, id: &CommunityId, held: &super::Records) -> Result<Room> {
        let node = &m.peer.node;
        let subscription = node
            .community_subscriptions()?
            .into_iter()
            .find(|s| s.community == *id);
        let (records_bytes, essential_bytes) = node.community_record_bytes(id)?;
        let sponsorships: BTreeSet<ObjectId> = held.sponsorships.iter().copied().collect();
        let now: BTreeSet<ObjectId> = held.sponsorship_withdrawals.iter().map(|w| w.0).collect();
        let lost = m
            .withdrawals_seen
            .difference(&now)
            .map(ObjectId::to_string)
            .collect();
        m.withdrawals_seen.extend(now.iter().copied());
        let mut room = Room {
            state: "none".into(),
            records_bytes,
            essential_bytes,
            sponsorships: sponsorships.len(),
            withdrawals: now.len(),
            unkept: held
                .sponsorship_withdrawals
                .iter()
                .filter(|w| !sponsorships.contains(&w.1))
                .map(|w| w.1.to_string())
                .collect(),
            lost,
            ..Room::default()
        };
        if let Some(s) = subscription {
            room.state = format!("{:?}", s.state);
            room.catching_up = s.catch_up.is_some();
            room.problems = s.problems;
            room.files_bytes = s.held_bytes;
            room.files = s.files;
            room.share_bytes = s.share_bytes;
        }
        Ok(room)
    }

    /// Each node's line for the end of `day`.
    fn end_day(&mut self, day: i64, day_start: i64) -> Result<()> {
        let now = osp_proto::clock::now_ms();
        let pressure = self.pressure.is_some();
        for m in &mut self.members {
            let id = self.communities[m.community].id;
            let held = records_of(&m.peer.node, &id)?;
            let room = if pressure {
                Some(Self::room_of(m, &id, &held)?)
            } else {
                None
            };
            let node = &m.peer.node;
            // Part 2: the shared node's rows for those sharing it, in each
            // community it carries; and the day's workers it has fixed for
            // the day ending and the two after, read after its last round
            // of the day, which ran as the next day started.
            let mut carried = BTreeMap::new();
            if let Some(h) = &m.household {
                let sharing: BTreeSet<String> = h.keys.iter().map(|k| k.to_string()).collect();
                let tomorrow = osp_proto::work::day_of(now);
                for (c, identities) in h.carries.iter().enumerate() {
                    if identities.is_empty() {
                        continue;
                    }
                    let community = &self.communities[c];
                    let mut rows = node.community_standing_rows(&community.id)?;
                    rows.retain(|identity, _| sharing.contains(identity));
                    carried.insert(community.load.name.to_string(), rows);
                    for utc_day in [tomorrow - 1, tomorrow, tomorrow + 1] {
                        let worker = node.day_worker_now(&community.id, utc_day)?;
                        self.harness.put(&Happened::DayWorker {
                            node: m.info.name.clone(),
                            community: community.load.name.into(),
                            day: utc_day,
                            worker: worker.to_string(),
                            at_ms: now,
                        })?;
                    }
                }
            }
            let diag = node.community_diag();
            let work_db = m
                .today
                .work_db
                .take()
                .unwrap_or_default()
                .and(node.take_work_db_time());
            let mut kept = m.today.kept.take().unwrap_or_default();
            let tables = node.community_work_tables(&id)?;
            kept.work = highest(kept.work, tables);
            kept.at_bound.count(&tables);
            kept.basis_only = held.basis_only;
            (kept.db_bytes, kept.voucher_db_bytes) = node.db_bytes(VOUCHER_TABLES)?;
            let line = DayLine {
                day,
                at_ms: now,
                online: m.peer.online(),
                online_ms: m.peer.online_between(day_start, now),
                standing: node.community_standing_rows(&id)?,
                scope_records: held.scope_records,
                scope_hash: held.scope_hash,
                shared_records: held.shared_records,
                shared_hash: held.shared_hash,
                kinds: held.kinds,
                links: held.links,
                room,
                carried,
                kept: Some(kept),
                work_db: Some(work_db),
                diag: diag.since(&m.diag_at),
                disk_bytes: dir_bytes(&m.peer.home),
                ..std::mem::take(&mut m.today)
            };
            m.diag_at = diag;
            m.days.put(&line)?;
            m.days.flush()?;
        }
        self.schedule.flush()?;
        self.harness.flush()
    }
}

/// Whether the last batch of walking vouchers in `events` left more to
/// walk, kept in `open`; unchanged if they hold no batch.
fn note_walk(events: &[osp_node::community::Logged], open: &mut bool) {
    for l in events {
        if let StandingEvent::Walked { more, .. } = &l.event {
            *open = *more;
        }
    }
}

/// What part 5's round log takes from a node's counters: its time on
/// `worker` questions in microseconds, the questions it asked, and its
/// rounds whose questions stopped at the time budget.
fn round_counts(diag: &CommunityDiag) -> (u64, u64, u64) {
    (
        diag.phases.workers.micros,
        diag.work.asked,
        diag.work.cut_short,
    )
}

/// The day's acts, each at a round of the day, in order. Part 9's restarts
/// and late joiners draw from `extra`, so part 1's acts are the same with
/// and without them.
fn schedule(rng: &mut Rng, extra: &mut Rng, day: i64, w: &World, s: &Settings) -> Vec<(i64, Act)> {
    let mut acts = Vec::new();
    for (c, community) in w.communities.iter().enumerate() {
        let load = community.load;
        for p in 0..load.text_posts + load.file_posts {
            let file = p >= load.text_posts;
            acts.push((
                rng.below(ROUNDS_A_DAY as usize) as i64,
                Act::Post { community: c, file },
            ));
        }
        for _ in s.newcomer_days.iter().filter(|&&d| d == day) {
            acts.push((
                rng.below(ROUNDS_A_DAY as usize) as i64,
                Act::Join {
                    community: c,
                    late: false,
                },
            ));
        }
    }
    if s.late_joiner_day == Some(day) {
        for c in 0..w.communities.len() {
            for _ in 0..s.late_joiners {
                acts.push((
                    extra.below(ROUNDS_A_DAY as usize) as i64,
                    Act::Join {
                        community: c,
                        late: true,
                    },
                ));
            }
        }
    }
    for k in 0..s.restarts_a_day {
        acts.push((
            extra.below(ROUNDS_A_DAY as usize) as i64,
            Act::Restart {
                walking: k % 2 == 1,
            },
        ));
    }
    // Part 10's acts come at the start of their days.
    if let Some(p) = &s.writers {
        if day == p.day {
            acts.push((0, Act::Recognize));
        }
        for (at, back) in [(p.away.0, false), (p.away.1, true)] {
            if day == at {
                acts.push((
                    0,
                    Act::Away {
                        place: 1,
                        back,
                        until_day: p.away.1,
                    },
                ));
            }
        }
        for (at, again) in [(p.leave.0, false), (p.leave.1, true)] {
            if day == at {
                acts.push((0, Act::Leave { place: 2, again }));
            }
        }
    }
    // Part 8's too.
    if let Some(p) = &s.churn {
        for &(place, from, to) in &p.away {
            for (at, back) in [(from, false), (to, true)] {
                if day == at {
                    acts.push((
                        0,
                        Act::Away {
                            place,
                            back,
                            until_day: to,
                        },
                    ));
                }
            }
        }
        for &(place, from, to) in &p.leave {
            if day == from {
                acts.push((
                    0,
                    Act::Leave {
                        place,
                        again: false,
                    },
                ));
            }
            if to == Some(day) {
                acts.push((0, Act::Leave { place, again: true }));
            }
        }
        // Each day from the one Mallory leaves on, after she has.
        if p.mallory_leaves().is_some_and(|from| day >= from) {
            acts.push((0, Act::Mallory));
        }
    }
    // Part 7's newcomers who post: they subscribe as their day starts, and
    // post from then, each post at a round drawn apart. The circle's
    // second run vouches from the day after, as that day starts.
    if let Some(p) = &s.circle {
        if day == p.day {
            acts.push((0, Act::JoinCircle));
        }
        if day >= p.day {
            for k in 0..p.nodes {
                for _ in 0..p.posts_a_day {
                    acts.push((
                        extra.below(ROUNDS_A_DAY as usize) as i64,
                        Act::NewcomerPost { circle: Some(k) },
                    ));
                }
            }
        }
        if let Some(every) = p.vouch_every
            && day > p.day
            && (day - p.day - 1) % every.max(1) == 0
        {
            acts.push((0, Act::CircleVouch));
        }
    }
    if let Some(p) = &s.sam {
        if day == p.day {
            acts.push((0, Act::JoinSam));
        }
        if day >= p.day {
            for _ in 0..p.posts_a_day {
                acts.push((
                    extra.below(ROUNDS_A_DAY as usize) as i64,
                    Act::NewcomerPost { circle: None },
                ));
            }
        }
    }
    // Part 12's: the flood at its day's start, the churn spread evenly
    // over each of its days.
    if let Some(p) = &s.pressure {
        if let Some((at, count)) = p.flood
            && day == at
        {
            acts.push((
                0,
                Act::Sponsor {
                    count,
                    withdraw: false,
                },
            ));
        }
        if let Some((from, to, a_day)) = p.churn
            && (from..to).contains(&day)
        {
            for k in 0..a_day {
                acts.push((
                    k as i64 * ROUNDS_A_DAY / a_day as i64,
                    Act::Sponsor {
                        count: 1,
                        withdraw: true,
                    },
                ));
            }
        }
    }
    // Part 2's: the shared node joins as its day starts, is restarted at
    // a round drawn apart, and has what it carries changed during a day. A
    // change made as a day starts is the run loop's.
    if let Some(p) = &s.shared {
        if p.day == day {
            acts.push((0, Act::JoinShared));
        }
        if p.restarts.contains(&day) {
            acts.push((
                extra.below(ROUNDS_A_DAY as usize) as i64,
                Act::RestartShared,
            ));
        }
        for (change, c) in p.changes.iter().enumerate() {
            if c.day == day && !c.early {
                acts.push((
                    extra.below(ROUNDS_A_DAY as usize) as i64,
                    Act::Carry { change },
                ));
            }
        }
    }
    // Part 4's: Kim's second endpoint joins at a round drawn apart, and
    // unsubscribes as the day after its last starts.
    if let Some(p) = &s.changed {
        if p.second.0 == day {
            acts.push((extra.below(ROUNDS_A_DAY as usize) as i64, Act::JoinSecond));
        }
        if p.second.1 + 1 == day {
            acts.push((0, Act::LeaveSecond));
        }
    }
    acts.sort_by_key(|(r, _)| *r);
    acts
}

/// Part 5: a member whose node is stopped while the world is copied, with
/// all the harness keeps of it.
struct Resting {
    parked: Parked,
    community: usize,
    info: NodeInfo,
    events: Lines,
    days: Lines,
    today: DayLine,
    walk_open: bool,
    past_limits: bool,
    withdrawals_seen: BTreeSet<ObjectId>,
    household: Option<Household>,
}

/// Part 5: what a copy of the world starts from, as its day starts: the
/// draws, the count of posts, each node's home with its place in the
/// world, the communities, and the run's start.
struct Snapshot {
    day: i64,
    rng: Rng,
    extra: Rng,
    files: usize,
    members: Vec<(PathBuf, NodeInfo, usize, bool)>,
    communities: Vec<(Load, CommunityId, u64, Vec<usize>, usize)>,
    t0: i64,
}

/// Part 5: runs a copy of the world from `snap`, `s.copy_days` days, with
/// worker questions or without, and with the nodes' standing event log or
/// without, under `copies/` (`part5_marks::copy_at`): the same acts at the
/// same rounds, from the world's draws as it was copied, on a network of
/// its own. Its nodes' homes go once it's done; their logs stay, with each
/// round's times (`rounds.jsonl`), which the harness takes itself, log or
/// not.
async fn run_copy(s: &Settings, snap: &Snapshot, ask_workers: bool, log: bool) -> Result<()> {
    let started = Instant::now();
    let dir = part5_marks::copy_at(&s.dir, snap.day, ask_workers, log);
    // At the day's start: every node is stopped, the world's and the last
    // copy's, so none sees the clock go back.
    osp_proto::clock::start_at(snap.t0 + snap.day * DAY_MS);
    let mut w = World::new(s, &dir, snap.t0, BTreeMap::new(), Vec::new())?;
    w.settings.ask_workers = ask_workers;
    w.settings.record_standing_events = log;
    w.files = snap.files;
    w.round_log = Some(Lines::create(&dir.join("rounds.jsonl"))?);
    for (home, info, community, walk_open) in &snap.members {
        let copy = w.homes.join(info.name.to_lowercase());
        copy_dir(home, &copy).with_context(|| format!("copying {}'s home", info.name))?;
        w.adopt(&dir, copy, info.clone(), *community, *walk_open)
            .await?;
    }
    w.communities = snap
        .communities
        .iter()
        .map(|(load, id, quota_mb, members, newcomers)| Community {
            load: *load,
            id: *id,
            quota_mb: *quota_mb,
            members: members.clone(),
            newcomers: *newcomers,
        })
        .collect();
    let (mut rng, mut extra) = (snap.rng.clone(), snap.extra.clone());
    let mut run_out = Lines::create(&dir.join("run.jsonl"))?;
    for day in snap.day..snap.day + s.copy_days {
        run_day(&mut w, s, &dir, &mut rng, &mut extra, day, &mut run_out).await?;
    }
    if let Some(log) = &mut w.round_log {
        log.flush()?;
    }
    let infos = w.stop_all().await?;
    std::fs::write(
        dir.join("nodes.json"),
        serde_json::to_string_pretty(&infos)?,
    )?;
    let meta = CopyMeta {
        day: snap.day,
        days: s.copy_days,
        ask_workers,
        log,
        t0_ms: snap.t0,
        wall_secs: started.elapsed().as_secs(),
    };
    std::fs::write(dir.join("copy.json"), serde_json::to_string_pretty(&meta)?)?;
    std::fs::remove_dir_all(&w.homes).ok();
    std::fs::remove_dir_all(&w.scratch).ok();
    Ok(())
}

/// The process sampling its own threads while the bench's days run: 199
/// times a second of CPU time, each thread that is running has its stack
/// read. `OSP_PROFILE` names the file the samples go to, one line a
/// distinct stack ("thread;outermost;…;innermost count"), the form
/// flame-graph tools read. Without the variable nothing is sampled.
#[cfg(feature = "profile")]
mod profile {
    use std::{collections::BTreeMap, ffi::OsString, fmt::Write as _};

    use anyhow::{Context as _, Result};

    pub type Running = Option<(OsString, pprof::ProfilerGuard<'static>)>;

    pub fn start() -> Result<Running> {
        let Some(path) = std::env::var_os("OSP_PROFILE") else {
            return Ok(None);
        };
        let guard = pprof::ProfilerGuardBuilder::default()
            .frequency(199)
            .build()
            .context("starting the profiler")?;
        Ok(Some((path, guard)))
    }

    pub fn finish(running: Running) -> Result<()> {
        let Some((path, guard)) = running else {
            return Ok(());
        };
        let report = guard.report().build().context("reading the samples")?;
        let mut lines: BTreeMap<String, isize> = BTreeMap::new();
        for (frames, count) in &report.data {
            // A pool's threads are numbered; their samples belong together.
            let thread = frames.thread_name_or_id();
            let mut line = thread
                .trim_end_matches(|c: char| c.is_ascii_digit() || c == '-')
                .to_string();
            for symbols in frames.frames.iter().rev() {
                for symbol in symbols.iter().rev() {
                    let _ = write!(line, ";{}", symbol.name());
                }
            }
            *lines.entry(line).or_default() += count;
        }
        let mut out = String::new();
        for (line, count) in lines {
            let _ = writeln!(out, "{line} {count}");
        }
        std::fs::write(&path, out).context("writing the samples")
    }
}

/// A saved world carried on for a few days, to measure the node: what
/// `bench` runs.
pub struct Bench {
    /// A finished run's directory: a part 1 world, with its nodes' homes.
    pub from: PathBuf,
    /// An empty directory for the copies of the homes and the logs.
    pub dir: PathBuf,
    /// Test days to run past the saved world's last.
    pub days: i64,
    /// Seeds what the harness draws in those days: the same seed gives two
    /// builds of the node the same posts at the same rounds.
    pub seed: u64,
    /// The nodes' standing event log, as a measured world keeps it.
    pub log: bool,
    /// Counts what each statement the nodes run on their databases costs,
    /// in steps of SQLite's engine: the same for the same rows on any
    /// machine. Off for a run that is timed, as counting takes a little
    /// time itself.
    pub statements: bool,
}

/// Runs a saved part 1 world on from where it ended, on copies of its
/// nodes' homes: the same members, with everything they held by then, and
/// part 1's posts each day from `b.seed`. Nothing is judged. It measures
/// what the nodes' rounds cost in a world of that age, so a change to the
/// node can be measured in minutes on the databases a 120-day run made,
/// before and after. The saved run is only read. Returns the report, also
/// written as `bench.md`, with `bench.json` beside it.
pub async fn bench(b: &Bench) -> Result<String> {
    let meta: Meta = serde_json::from_str(
        &std::fs::read_to_string(b.from.join("meta.json"))
            .with_context(|| format!("no run under {}", b.from.display()))?,
    )?;
    ensure!(
        matches!(meta.part, 1 | 5 | 6 | 9),
        "bench carries on part 1's world; this run is part {}",
        meta.part
    );
    let infos: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(b.from.join("nodes.json"))?)?;
    let loads: Vec<Load> = meta
        .communities
        .iter()
        .map(|name| {
            LOADS
                .into_iter()
                .find(|l| l.name == name)
                .with_context(|| format!("no community here is called {name}"))
        })
        .collect::<Result<_>>()?;
    let s = Settings {
        days: meta.days + b.days,
        loads: loads.clone(),
        founders: meta.founders,
        newcomer_days: meta.newcomer_days.clone(),
        file_bytes: meta.file_bytes,
        copy_days: b.days,
        ..Settings::new(b.dir.clone(), b.seed)
    };
    let started = Instant::now();
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(NETWORK_WAIT);
    osp_proto::clock::start_at(meta.t0_ms + meta.days * DAY_MS);
    let mut w = World::new(&s, &b.dir, meta.t0_ms, BTreeMap::new(), Vec::new())?;
    w.settings.record_standing_events = b.log;
    // Past every post the saved world made, so a file here is a new one.
    w.files = 1_000_000;
    for info in &infos {
        let community = loads
            .iter()
            .position(|l| l.name == info.community)
            .with_context(|| format!("{} is in no community of the run", info.name))?;
        let name = info.name.to_lowercase();
        let copy = w.homes.join(&name);
        copy_dir(&b.from.join("homes").join(&name), &copy)
            .with_context(|| format!("copying {}'s home", info.name))?;
        w.adopt(&b.dir, copy, info.clone(), community, false)
            .await?;
    }
    for (c, load) in loads.iter().enumerate() {
        let members: Vec<usize> = (0..w.members.len())
            .filter(|&m| w.members[m].community == c)
            .collect();
        let first = *members
            .first()
            .with_context(|| format!("{} has no node", load.name))?;
        let id = w.members[first]
            .peer
            .node
            .community_subscriptions()?
            .first()
            .map(|sub| sub.community)
            .with_context(|| format!("{}'s node subscribes to nothing", load.name))?;
        let newcomers = members
            .iter()
            .filter(|&&m| !w.members[m].info.founder)
            .count();
        w.communities.push(Community {
            load: *load,
            id,
            quota_mb: load.quota_mb(s.file_bytes),
            members,
            newcomers,
        });
    }
    let copied = started.elapsed();
    if b.statements {
        for m in &w.members {
            m.peer.node.count_statements(true)?;
        }
    }
    let (mut rng, mut extra) = (Rng::new(b.seed), Rng::new(b.seed ^ EXTRA_SEED));
    let mut run_out = Lines::create(&b.dir.join("run.jsonl"))?;
    #[cfg(feature = "profile")]
    let profiler = profile::start()?;
    let (ran, cpu_began) = (Instant::now(), cpu_secs());
    for day in meta.days..meta.days + b.days {
        run_day(&mut w, &s, &b.dir, &mut rng, &mut extra, day, &mut run_out).await?;
    }
    let (wall, cpu) = (ran.elapsed().as_secs_f64(), cpu_secs() - cpu_began);
    #[cfg(feature = "profile")]
    profile::finish(profiler)?;
    let (peak, _) = memory();
    // Each community's nodes' rounds, phase by phase, over the days run:
    // the nodes started with the bench, so their counts are its own.
    let mut phases: Vec<(String, usize, serde_json::Value)> = Vec::new();
    for c in &w.communities {
        let mut sum = CommunityDiag::default();
        for &m in &c.members {
            sum = sum.plus(&w.members[m].peer.node.community_diag());
        }
        phases.push((
            c.load.name.to_string(),
            c.members.len(),
            serde_json::to_value(sum.phases)?,
        ));
    }
    let mut statements: BTreeMap<String, StatementCost> = BTreeMap::new();
    if b.statements {
        for m in &w.members {
            for (sql, cost) in m.peer.node.take_statements() {
                let sum = statements.entry(sql).or_default();
                sum.runs += cost.runs;
                sum.steps += cost.steps;
                sum.scanned += cost.scanned;
                sum.micros += cost.micros;
            }
        }
    }
    w.stop_all().await?;
    std::fs::remove_dir_all(&w.homes).ok();
    std::fs::remove_dir_all(&w.scratch).ok();

    let rounds = (b.days * ROUNDS_A_DAY) as f64;
    let mut out = format!(
        "# Bench: {} carried on {} test days\n\n\
         Seed {}, {} nodes, the event log {}{}. Commit {}.\n\n\
         - Wall time a test day: {:.1} s. CPU time a test day: {:.1} s. \
         CPU a node-round: {:.1} ms.\n\
         - Peak memory {:.2} GiB. Copying the homes took {:.0} s, outside the times above.\n\n",
        b.from.display(),
        b.days,
        b.seed,
        infos.len(),
        if b.log { "on" } else { "off" },
        if b.statements {
            ", statements counted (so the times are a little over a timed run's)"
        } else {
            ""
        },
        std::env::var("OSP_COMMIT").unwrap_or_else(|_| "not given".into()),
        wall / b.days as f64,
        cpu / b.days as f64,
        cpu * 1000.0 / (rounds * infos.len() as f64),
        peak as f64 / (1u64 << 30) as f64,
        copied.as_secs_f64(),
    );
    const ROUND: [&str; 10] = [
        "round",
        "pull_places",
        "fit_room",
        "standing",
        "owner",
        "fetch_files",
        "expire",
        "forget_quiet",
        "survey_copies",
        "workers",
    ];
    const SERVING: [&str; 4] = ["intake", "serve_ids", "serve_get", "serve_other"];
    let _ = writeln!(
        out,
        "A node's round, mean wall ms, by phase (every node of the world in one process, \
         so a phase's time includes its waits for a core, for the node's database and for \
         its peers):\n\n| Community | Nodes | {} |\n| --- | --- |{}",
        ROUND.join(" | "),
        " --- |".repeat(ROUND.len())
    );
    let micros = |v: &serde_json::Value, k: &str| v[k]["micros"].as_f64().unwrap_or(0.0);
    let count = |v: &serde_json::Value, k: &str| v[k]["count"].as_f64().unwrap_or(0.0);
    for (name, nodes, v) in &phases {
        let node_rounds = rounds * *nodes as f64;
        let cells: Vec<String> = ROUND
            .iter()
            .map(|k| format!("{:.2}", micros(v, k) / 1000.0 / node_rounds))
            .collect();
        let _ = writeln!(out, "| {name} | {nodes} | {} |", cells.join(" | "));
    }
    let _ = writeln!(
        out,
        "\nWithin and beside the rounds: records taken in, and answers to peers, \
         each as its count a node-day and its mean ms:\n\n| Community | {} |\n| --- |{}",
        SERVING.join(" | "),
        " --- |".repeat(SERVING.len())
    );
    for (name, nodes, v) in &phases {
        let node_days = (b.days * *nodes as i64) as f64;
        let cells: Vec<String> = SERVING
            .iter()
            .map(|k| {
                let n = count(v, k);
                format!(
                    "{:.0} × {:.3}",
                    n / node_days,
                    if n > 0.0 {
                        micros(v, k) / 1000.0 / n
                    } else {
                        0.0
                    }
                )
            })
            .collect();
        let _ = writeln!(out, "| {name} | {} |", cells.join(" | "));
    }
    if b.statements {
        let node_rounds = rounds * infos.len() as f64;
        let all: u64 = statements.values().map(|c| c.steps).sum();
        let mut most: Vec<(&String, &StatementCost)> = statements.iter().collect();
        most.sort_by_key(|(_, c)| std::cmp::Reverse(c.steps));
        let _ = writeln!(
            out,
            "\nThe nodes' database statements, counted by SQLite in steps of its engine \
             (the same for the same rows on any machine): {:.0} steps a node-round in all, \
             over {} distinct statements. The 20 that took most, each with its runs and \
             steps a node-round, the rows it read walking a whole table, and its start \
             (`statements.json` has every one whole):\n\n\
             | Steps | Share | Runs | Rows scanned | Statement |\n| --- | --- | --- | --- | --- |",
            all as f64 / node_rounds,
            statements.len()
        );
        for (sql, c) in most.iter().take(20) {
            let _ = writeln!(
                out,
                "| {:.0} | {:.1}% | {:.2} | {:.0} | `{}` |",
                c.steps as f64 / node_rounds,
                c.steps as f64 * 100.0 / all.max(1) as f64,
                c.runs as f64 / node_rounds,
                c.scanned as f64 / node_rounds,
                sql.chars().take(90).collect::<String>().replace('|', "\\|")
            );
        }
        std::fs::write(
            b.dir.join("statements.json"),
            serde_json::to_string_pretty(&statements)?,
        )?;
    }
    std::fs::write(b.dir.join("bench.md"), &out)?;
    std::fs::write(
        b.dir.join("bench.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "from": b.from,
            "days": b.days,
            "seed": b.seed,
            "nodes": infos.len(),
            "log": b.log,
            "commit": std::env::var("OSP_COMMIT").ok(),
            "wall_secs": wall,
            "cpu_secs": cpu,
            "peak_memory": peak,
            "phases": phases
                .iter()
                .map(|(name, nodes, v)| serde_json::json!({
                    "community": name, "nodes": nodes, "phases": v
                }))
                .collect::<Vec<_>>(),
        }))?,
    )?;
    Ok(out)
}

/// Each of two readings of a community's work tables at its highest.
fn highest(a: WorkTables, b: WorkTables) -> WorkTables {
    WorkTables {
        subjects: a.subjects.max(b.subjects),
        rows: a.rows.max(b.rows),
        waiting: a.waiting.max(b.waiting),
        most_sets: a.most_sets.max(b.most_sets),
        assignments: a.assignments.max(b.assignments),
        blocks: a.blocks.max(b.blocks),
    }
}

/// One day of a world: its acts at their rounds, every round, and the
/// day's lines. A copied world's days (part 5) are run by it too, with the
/// draws the world had as the copy was made.
async fn run_day(
    w: &mut World,
    s: &Settings,
    dir: &Path,
    rng: &mut Rng,
    extra: &mut Rng,
    day: i64,
    run_out: &mut Lines,
) -> Result<()> {
    let day_began = Instant::now();
    let cpu_began = cpu_secs();
    let day_start = w.t0 + day * DAY_MS;
    clock_to(day_start);
    let acts = schedule(rng, extra, day, w, s);
    let mut next = 0;
    for r in 0..ROUNDS_A_DAY {
        let at = day_start + r * ROUND_MS;
        clock_to(at);
        while let Some(&(due, act)) = acts.get(next) {
            if due > r {
                break;
            }
            next += 1;
            match act {
                Act::Post { community, file } => w.post(rng, community, file, s).await?,
                Act::Join {
                    community,
                    late: false,
                } => w.join(rng, dir, community, false).await?,
                Act::Join {
                    community,
                    late: true,
                } => w.join(extra, dir, community, true).await?,
                Act::Restart { walking } => w.restart(extra, walking).await?,
                Act::Recognize => {
                    if let Some(p) = &s.writers {
                        w.recognize(p).await?;
                    }
                }
                Act::Away {
                    place,
                    back,
                    until_day,
                } => w.away(place, back, w.t0 + until_day * DAY_MS)?,
                Act::Leave { place, again } => w.leave(extra, place, again).await?,
                Act::Mallory => {
                    if let Some(m) = s.churn.as_ref().and_then(|c| c.mallory.as_ref()) {
                        w.mallory(m).await?;
                    }
                }
                Act::JoinCircle => {
                    if let Some(p) = &s.circle {
                        w.join_circle(extra, dir, p.nodes).await?;
                    }
                }
                Act::JoinSam => w.join_sam(extra, dir).await?,
                Act::NewcomerPost { circle } => w.newcomer_post(extra, circle).await?,
                Act::CircleVouch => w.circle_vouch().await?,
                Act::Sponsor { count, withdraw } => w.sponsor(count, withdraw).await?,
                Act::JoinShared => w.join_shared(extra, dir).await?,
                Act::JoinSecond => w.join_second(extra, dir).await?,
                Act::LeaveSecond => w.leave_second().await?,
                Act::RestartShared => w.restart_shared(extra).await?,
                Act::Carry { change } => w.change_carried(change, false)?,
            }
        }
        w.offer().await?;
        w.accept_offers().await?;
        clock_to(at + ROUND_MS);
        // Part 2: the next day has just started and no node's first
        // round of it has run. A change of what the shared node carries
        // made now comes before tomorrow's worker is fixed.
        if r + 1 == ROUNDS_A_DAY
            && let Some(p) = &s.shared
        {
            for (change, c) in p.changes.iter().enumerate() {
                if c.early && c.day == day + 1 {
                    w.change_carried(change, true)?;
                }
            }
        }
        w.round(at + ROUND_MS).await?;
        if (r + 1) % ROUNDS_AN_HOUR == 0 {
            w.take_events()?;
            w.read_tables()?;
            // Part 4: on its day, from the first hour a receiver holds
            // the day's assignment.
            w.ask_again(day)?;
        }
    }
    w.end_day(day, day_start)?;
    let (peak, _) = memory();
    let rd = RunDay {
        day,
        wall_secs: day_began.elapsed().as_secs_f64(),
        cpu_secs: cpu_secs() - cpu_began,
        peak_memory: peak,
        nodes: w.members.len(),
        online: w.members.iter().filter(|m| m.peer.online()).count(),
    };
    run_out.put(&rd)?;
    run_out.flush()?;
    info!(
        day,
        nodes = rd.nodes,
        online = rd.online,
        secs = format!("{:.0}", rd.wall_secs),
        cpu = format!("{:.0}", rd.cpu_secs),
        "day done"
    );
    Ok(())
}

pub async fn run(s: &Settings) -> Result<String> {
    if let Some(p) = &s.writers {
        ensure!(
            s.founders >= p.members(),
            "part 10's plan names {} founding members, and each community has {}",
            p.members(),
            s.founders
        );
    }
    if let Some(p) = &s.churn {
        ensure!(
            s.founders >= p.members(),
            "part 8's plan names {} founding members, and each community has {}",
            p.members(),
            s.founders
        );
        if let Some(m) = &p.mallory {
            ensure!(
                p.mallory_leaves().is_some(),
                "part 8's plan has Mallory at place {} and doesn't have her leave for good",
                m.place
            );
            ensure!(
                m.place > 0 && !m.colluders.contains(&0) && !m.colluders.contains(&m.place),
                "part 8's Mallory and her colluders are founding members after Alice, whose node carries what Mallory signs"
            );
        }
    }
    if let Some(p) = &s.pressure {
        ensure!(
            s.founders >= p.writer + 2,
            "part 12's plan needs the Writer at place {} and a founding member after them, and each community has {}",
            p.writer,
            s.founders
        );
        ensure!(
            s.writers.is_none(),
            "parts 10 and 12 each sign the first community's founding record their own way"
        );
    }
    if let Some(p) = &s.shared {
        ensure!(
            p.carries.len() == s.loads.len(),
            "the shared node's plan says what the shared node carries for {} communities, and the world has {}",
            p.carries.len(),
            s.loads.len()
        );
        let known = |identities: &[usize]| identities.iter().all(|&i| i < p.names.len());
        ensure!(
            p.carries.iter().all(|c| known(c)) && p.changes.iter().all(|c| known(&c.identities)),
            "the shared node's plan carries a community for someone past the {} sharing the node",
            p.names.len()
        );
        ensure!(
            p.changes.iter().all(|c| {
                !c.identities.is_empty()
                    && p.carries.get(c.community).is_some_and(|k| !k.is_empty())
            }),
            "the shared node's plan changes who carries a community the node isn't subscribed to, or carries one for nobody"
        );
        // The node joins at its day's first round; a change made as that
        // day starts would come before it.
        ensure!(
            p.changes
                .iter()
                .all(|c| c.day > p.day || (c.day == p.day && !c.early))
                && p.restarts.iter().all(|&d| d >= p.day),
            "the shared node's plan restarts the shared node or changes what it carries before it joins"
        );
    }
    if let Some(p) = &s.changed {
        let Some(shared) = &s.shared else {
            bail!("part 4's plan needs a shared node");
        };
        ensure!(
            p.identity > 0 && p.identity < shared.names.len(),
            "part 4's second endpoint is for one of the keys of the harness's sharing the node, at places 1 to {}: a node signs its owner's profile binding itself alone",
            shared.names.len().saturating_sub(1)
        );
        ensure!(
            shared.names.len() > 1 && shared.carries.first().is_some_and(|c| c.len() > 1),
            "part 4's shared endpoint needs another identity to name in its changed answer"
        );
        ensure!(
            shared.day < p.second.0 && p.second.0 <= p.second.1 && shared.day < p.day,
            "part 4's plan has its second endpoint or its changed answer before the shared node joins, or its second endpoint leaving before it joins"
        );
        ensure!(
            s.loads.len() == 1,
            "part 4 runs in one community, the first"
        );
    }
    if let Some(way) = s.way {
        ensure!(
            way.shared() == s.shared.is_some(),
            "part 3's way {} {} a shared node",
            way.number(),
            if way.shared() { "needs" } else { "has no" }
        );
        ensure!(
            way.shared() || s.late_names.len() == s.late_joiners,
            "part 3's way {} names {} late joiners and has {}",
            way.number(),
            s.late_names.len(),
            s.late_joiners
        );
    }
    if let Some(p) = &s.unbound {
        ensure!(
            s.loads.iter().any(|l| l.name == p.community),
            "part 6's plan names {}, which isn't in this world",
            p.community
        );
        let members = s.founders + s.newcomer_days.len();
        ensure!(
            p.places.iter().all(|&i| i < members),
            "part 6's plan names a place past the {members} members each community comes to"
        );
    }
    if s.circle.is_some() || s.sam.is_some() {
        ensure!(
            [s.circle.is_some(), s.sam.is_some(), s.shared.is_some()]
                .iter()
                .filter(|&&on| on)
                .count()
                == 1,
            "part 7's circle, its self-serving newcomer and its shared node are a world each"
        );
        ensure!(
            !s.loads.is_empty(),
            "part 7's newcomers post in the first community, and the world has none"
        );
        // A node restarted would start again with the world's settings, and
        // serve everyone.
        ensure!(
            s.restarts_a_day == 0,
            "part 7's circle and self-serving newcomer have no restarts"
        );
    }
    if let Some(p) = &s.circle {
        ensure!(
            p.nodes >= 2,
            "part 7's circle is of 2 nodes at least, and its plan has {}",
            p.nodes
        );
        ensure!(
            p.vouch_every.is_none_or(|every| every > 0),
            "part 7's circle vouches every so many days, more than none"
        );
    }
    if !s.copies.is_empty() {
        ensure!(
            s.writers.is_none()
                && s.churn.is_none()
                && s.unbound.is_none()
                && s.pressure.is_none()
                && s.shared.is_none()
                && s.changed.is_none()
                && s.circle.is_none()
                && s.sam.is_none()
                && s.way.is_none()
                && s.restarts_a_day == 0
                && s.late_joiner_day.is_none(),
            "part 5 copies part 1's world, with nothing of another part's in it"
        );
        ensure!(s.copy_days > 0, "part 5's copies run a day at least");
    }
    // The copies whose days fit in the run.
    let copies: Vec<i64> = s
        .copies
        .iter()
        .copied()
        .filter(|&d| d >= 0 && d + s.copy_days <= s.days)
        .collect();
    let started = Instant::now();
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(NETWORK_WAIT);
    let t0 = (osp_proto::clock::now_ms() / DAY_MS + 1) * DAY_MS;
    clock_to(t0);
    let mut rng = Rng::new(s.seed);
    let mut extra = Rng::new(s.seed ^ EXTRA_SEED);
    let scratch = s.dir.join("files");
    std::fs::create_dir_all(&scratch)?;
    // Part 7's newcomers who post: identities made before anyone founds,
    // so every node takes their notes from its start, though no founding
    // record names them.
    let mut words = BTreeMap::new();
    let mut posters = Vec::new();
    for name in s.posters() {
        let said = osp_node::backup::new_identity_words().join(" ");
        posters.push(osp_node::backup::identity_from_words(&said)?.public());
        words.insert(name, said);
    }
    let mut w = World::new(s, &s.dir, t0, words, posters)?;
    let mut run_out = Lines::create(&s.dir.join("run.jsonl"))?;

    // Founding, at day 0's start.
    for load in s.loads.clone() {
        let c = w.communities.len();
        let quota_mb = load.quota_mb(s.file_bytes);
        let mut founders = Vec::new();
        for i in 0..s.founders {
            let own = Own {
                unbound: w.unbound_at(load, i),
                past_limits: w.past_limits_at(c, i),
                ..Own::default()
            };
            founders.push(
                w.start(&s.dir, load, c, load.name_of(i), true, quota_mb, own)
                    .await?,
            );
        }
        let alice = founders[0];
        let members: Vec<_> = founders
            .iter()
            .map(|&m| w.members[m].peer.node.identity())
            .collect();
        let (id, by, record) = if (s.writers.is_some() || s.pressure.is_some()) && c == 0 {
            // Part 10: only a founder by the founding record can recognize
            // a Writer, and the node's fixture command names none. So the
            // harness signs the founding record, with a key of its own,
            // naming Alice, and her node takes it as its owner's. Part 12's
            // names its Writer there too, standing in for a recognition.
            let writers: Vec<_> = s
                .pressure
                .as_ref()
                .map(|p| vec![members[p.writer]])
                .unwrap_or_default();
            let key = SecretKey::generate();
            let founding = SignedObject::sign(
                &key,
                &Payload::Community(CommunityRecord {
                    actor: key.public(),
                    published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
                    community: None,
                    body: CommunityBody::FixtureFounding(FixtureFounding {
                        name: load.name.into(),
                        founders: vec![members[0]],
                        members,
                        rules: String::new(),
                        writers,
                        restricted: Vec::new(),
                    }),
                }),
            )?;
            let node = &w.members[alice].peer.node;
            match node.receive_community(&founding, None)? {
                Received::Stored { .. } => {}
                other => bail!("{}'s founding record wasn't stored: {other:?}", load.name),
            }
            let id = CommunityId::of_founding(founding.id());
            node.subscribe_community(&id, None)
                .await
                .with_context(|| format!("{} subscribing", w.members[alice].info.name))?;
            (id, "the harness".to_string(), founding)
        } else {
            let ClientResponse::Community { id } = call(
                &w.members[alice].peer.node,
                ClientRequest::CommunityFixture {
                    name: load.name.into(),
                    members,
                },
            )
            .await?
            else {
                bail!("{} wasn't founded", load.name);
            };
            let record = w.members[alice]
                .peer
                .node
                .community_record(&id.founding())?
                .with_context(|| format!("{}'s founding record isn't held", load.name))?;
            (id, w.members[alice].info.name.clone(), record)
        };
        let via = w.members[alice].peer.media;
        for &m in &founders[1..] {
            w.members[m]
                .peer
                .node
                .subscribe_community(&id, Some(via))
                .await
                .with_context(|| format!("{} subscribing", w.members[m].info.name))?;
        }
        let now = osp_proto::clock::now_ms();
        w.log(Happened::Founded {
            community: load.name.into(),
            id: id.to_string(),
            by,
            founders: founders
                .iter()
                .map(|&m| w.members[m].info.name.clone())
                .collect(),
            record: Some(record),
            at_ms: now,
        })?;
        for &m in &founders {
            let what = Happened::Joined {
                node: w.members[m].info.name.clone(),
                community: load.name.into(),
                contact: w.members[alice].info.name.clone(),
                founder: true,
                at_ms: now,
            };
            w.log(what)?;
        }
        w.communities.push(Community {
            load,
            id,
            quota_mb,
            members: founders,
            newcomers: 0,
        });
    }

    for day in 0..s.days {
        if copies.contains(&day) {
            clock_to(t0 + day * DAY_MS);
            w.copy_world(s, day, &rng, &extra).await?;
        }
        run_day(&mut w, s, &s.dir, &mut rng, &mut extra, day, &mut run_out).await?;
    }

    // An offer of Writer never made, or nobody accepted, is said, not left
    // out.
    if let Some(alice) = w.placed(0) {
        let why = format!(
            "{}; {}",
            w.offer_refused.clone().unwrap_or_default(),
            w.subscription_note(alice)
        );
        for m in std::mem::take(&mut w.offering) {
            w.not_done("offer Writer to", alice, Some(m), why.clone())?;
        }
    }
    for m in std::mem::take(&mut w.accepting) {
        w.not_done(
            "accept",
            m,
            None,
            "no Writer offer it could accept by the run's end".into(),
        )?;
    }

    // Way 6: the questions its endpoint could place, and couldn't.
    let oracle = w
        .liar
        .as_ref()
        .filter(|_| s.way.is_some_and(Way::oracle))
        .map(|liar| {
            let liar = liar.lock().unwrap_or_else(PoisonError::into_inner);
            Placed {
                placed: liar.placed,
                unplaced: liar.unplaced,
            }
        });

    // The end: every node shut down, its last events kept.
    let infos = w.stop_all().await?;
    std::fs::write(
        s.dir.join("nodes.json"),
        serde_json::to_string_pretty(&infos)?,
    )?;
    let meta = Meta {
        part: s.part,
        seed: s.seed,
        days: s.days,
        founders: s.founders,
        newcomer_days: s.newcomer_days.clone(),
        file_bytes: s.file_bytes,
        restarts_a_day: s.restarts_a_day,
        late_joiner_day: s.late_joiner_day,
        late_joiners: s.late_joiners,
        way: s.way,
        oracle,
        communities: s.loads.iter().map(|l| l.name.to_string()).collect(),
        writers: s.writers.clone(),
        churn: s.churn.clone(),
        unbound: s.unbound.clone(),
        pressure: s.pressure.clone(),
        shared: s.shared.clone(),
        changed: s.changed.clone(),
        circle: s.circle.clone(),
        sam: s.sam.clone(),
        copies: copies.clone(),
        copy_days: s.copy_days,
        t0_ms: t0,
        commit: std::env::var("OSP_COMMIT").ok(),
        held_back: std::env::var("OSP_SEEDS_HELD_BACK").ok(),
        displaced_marks: Some(DisplacedMarks::Two),
        crediting: Some(judge::Crediting::Apart),
        vouchers_once_valid: true,
        records_once_valid: true,
        wall_secs: started.elapsed().as_secs(),
    };
    std::fs::write(
        s.dir.join("meta.json"),
        serde_json::to_string_pretty(&meta)?,
    )?;
    std::fs::remove_dir_all(&scratch).ok();
    table(&s.dir)
}

/// The part's report, from the files a run under `dir` wrote.
pub fn table(dir: &Path) -> Result<String> {
    table_beside(dir, None)
}

/// The part's report, with part 6's comparison read from the run under
/// `beside`: the same seed, with every profile binding its endpoint.
pub fn table_beside(dir: &Path, beside: Option<&Path>) -> Result<String> {
    let text = report(dir, beside, &[], None)?;
    std::fs::write(dir.join("report.md"), &text)?;
    Ok(text)
}

/// Part 3's report, with the runs of its other ways on the same seed under
/// `ways` set beside this one's.
pub fn table_ways(dir: &Path, ways: &[PathBuf]) -> Result<String> {
    let text = report(dir, None, ways, None)?;
    std::fs::write(dir.join("report.md"), &text)?;
    Ok(text)
}

/// The part's report made again from a run's files by a harness that may
/// not be the run's own (`osp-standing table`), with `beside` and `ways` as
/// above: it says so under its first lines, naming `harness`, the commit
/// the harness was built from, so that a report's marks are never read as
/// the run's own binary's when they aren't. It writes nothing under `dir`:
/// the run's own `report.md` stays as its binary wrote it, and whoever
/// asked keeps the text.
pub fn table_again(
    dir: &Path,
    beside: Option<&Path>,
    ways: &[PathBuf],
    harness: &str,
) -> Result<String> {
    report(dir, beside, ways, Some(harness))
}

/// A run's files, as far as part 6's comparison reads them.
pub struct Run {
    pub meta: Meta,
    pub nodes: Vec<NodeInfo>,
    pub harness: Vec<Happened>,
    /// Each node's events, in `nodes`' order.
    pub events: Vec<Vec<osp_node::community::Logged>>,
    /// Each node's day lines, by its name.
    pub days: BTreeMap<String, Vec<DayLine>>,
}

fn read_run(dir: &Path) -> Result<Run> {
    let meta: Meta = serde_json::from_str(
        &std::fs::read_to_string(dir.join("meta.json"))
            .with_context(|| format!("no run under {}", dir.display()))?,
    )?;
    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.join("nodes.json"))?)?;
    let harness: Vec<Happened> = read_lines(&dir.join("harness.jsonl"))?;
    let mut events = Vec::new();
    let mut days = BTreeMap::new();
    for n in &nodes {
        let home = dir.join("nodes").join(n.name.to_lowercase());
        events.push(read_events(&home.join("events.jsonl"))?.0);
        days.insert(n.name.clone(), read_lines(&home.join("days.jsonl"))?);
    }
    Ok(Run {
        meta,
        nodes,
        harness,
        events,
        days,
    })
}

fn report(
    dir: &Path,
    beside: Option<&Path>,
    ways: &[PathBuf],
    again: Option<&str>,
) -> Result<String> {
    let beside = beside.map(read_run).transpose()?;
    let ways = ways
        .iter()
        .map(PathBuf::as_path)
        .map(read_run)
        .collect::<Result<Vec<Run>>>()?;
    let meta: Meta = serde_json::from_str(&std::fs::read_to_string(dir.join("meta.json"))?)?;
    let nodes: Vec<NodeInfo> =
        serde_json::from_str(&std::fs::read_to_string(dir.join("nodes.json"))?)?;
    let harness: Vec<Happened> = read_lines(&dir.join("harness.jsonl"))?;
    let run_days: Vec<RunDay> = read_lines(&dir.join("run.jsonl"))?;
    let node_dir = |n: &NodeInfo| dir.join("nodes").join(n.name.to_lowercase());
    let mut days: BTreeMap<String, Vec<DayLine>> = BTreeMap::new();
    for n in &nodes {
        days.insert(n.name.clone(), read_lines(&node_dir(n).join("days.jsonl"))?);
    }

    let mut out = String::new();
    if meta.part == 9 {
        let _ = writeln!(out, "# Part 9: same evidence, same answer\n");
        let _ = writeln!(
            out,
            "Part 1's two communities, with {} nodes restarted each day and a late joiner in each on day {}.\n",
            meta.restarts_a_day,
            meta.late_joiner_day
                .map_or_else(|| "none".into(), |d| d.to_string())
        );
    } else if let (10, Some(p)) = (meta.part, &meta.writers) {
        let _ = writeln!(out, "# Part 10: Writers\n");
        let _ = writeln!(
            out,
            "Part 1's Philosophy alone, its founding record naming Alice the founder. On day {} Alice's node offers Writer to {} members and {} more are nominated by {} members each. Kim's node is away from day {} to day {}. Jo unsubscribes on day {} and subscribes again on day {}.\n",
            p.day,
            p.recognized,
            p.nominated,
            p.nominators,
            p.away.0,
            p.away.1,
            p.leave.0,
            p.leave.1
        );
    } else if let (8, Some(p)) = (meta.part, &meta.churn) {
        let _ = writeln!(out, "# Part 8: churn, outages and leaving\n");
        let name = |place: usize| PHILOSOPHY.name_of(place);
        let away: Vec<String> = p
            .away
            .iter()
            .map(|&(place, from, to)| format!("{} from day {from} to day {to}", name(place)))
            .collect();
        let leave: Vec<String> = p
            .leave
            .iter()
            .map(|&(place, from, to)| {
                format!(
                    "{} on day {from}{}",
                    name(place),
                    to.map_or_else(
                        || ", for good".into(),
                        |d| format!(", subscribing again on day {d}")
                    )
                )
            })
            .collect();
        let mallory = match &p.mallory {
            None => "No withdrawn member goes on vouching in this world.".to_string(),
            Some(m) if m.colluders.is_empty() => format!(
                "{} goes on vouching once she has left, with no help: nobody vouches for her.",
                name(m.place)
            ),
            Some(m) => format!(
                "{} goes on vouching once she has left, and {} vouch for her.",
                name(m.place),
                m.colluders
                    .iter()
                    .map(|&c| name(c))
                    .collect::<Vec<_>>()
                    .join(" and ")
            ),
        };
        let _ = writeln!(
            out,
            "Part 1's Philosophy alone. Nodes away: {}. Members unsubscribing: {}. {mallory}\n",
            away.join("; "),
            leave.join("; ")
        );
    } else if let (6, Some(p)) = (meta.part, &meta.unbound) {
        let _ = writeln!(out, "# Part 6: work through an unbound endpoint\n");
        let _ = writeln!(
            out,
            "Part 1's two communities. In {}, the profiles of {} bind no media endpoint, as a host circuit's endpoint is bound in none. A real host circuit wasn't run.\n",
            p.community,
            p.names().join(", ")
        );
    } else if let (3, Some(way)) = (meta.part, meta.way) {
        let _ = writeln!(
            out,
            "# Part 3: shared and separate nodes compared, way {}\n",
            way.number()
        );
        let _ = writeln!(
            out,
            "Part 1's Philosophy, and {} from day {}, {}: {}. **Reported, not marked.**{}\n",
            TRIO.join(", "),
            meta.shared
                .as_ref()
                .map_or_else(|| meta.late_joiner_day.unwrap_or(0), |p| p.day),
            way.case(),
            way.what(),
            if way.shared() {
                " **This tests the shared-node protocol and its allocation safeguards, with the node's test-only setting for whom it carries a community and, in ways 2 and 3, its test-only hook for a dishonest `worker` answer. It doesn't test a node that holds several people's keys, which isn't built.**"
            } else {
                ""
            }
        );
    } else if let (4, Some(p), Some(shared)) = (meta.part, &meta.changed, &meta.shared) {
        let _ = writeln!(out, "# Part 4: a receiver catching a changed assignment\n");
        let kim = shared
            .names
            .get(p.identity)
            .map_or("nobody", String::as_str);
        let _ = writeln!(
            out,
            "Part 1's Philosophy, and from day {} one node, {}, shared by {}: {} its owner, the others keys of the harness's, carried honestly. {kim} also has a second endpoint of her own, at {}, from day {} to day {}: her profile, signed again by the harness, binds both nodes, and {} carries the community for her alone. On day {} the shared endpoint answers one receiver's question about day {} naming another of the three: the receiver (Bob) is the one, of those holding that day's assignment from it, with the most days credited through {kim}'s second endpoint, and its round runs alone, first in its round, while the changed answer is ready, since the hook can't tell who asks. **This tests a receiver's own check and penalty, with the node's test-only settings for whom it carries a community, a changed `worker` answer and a receiver asking again. It doesn't test a node that holds several people's keys, which isn't built.**\n",
            shared.day,
            shared.node,
            shared.names.join(", "),
            shared.names.first().map_or("nobody", String::as_str),
            Changed::second_node(kim),
            p.second.0,
            p.second.1,
            Changed::second_node(kim),
            p.day,
            p.day,
        );
    } else if let (7, Some(p)) = (meta.part, &meta.shared) {
        let _ = writeln!(out, "# Part 7: one machine, many identities\n");
        let _ = writeln!(
            out,
            "Part 1's Philosophy, and one more node, {}, that subscribes on day {} and binds {} identities to its one media endpoint: {} its owner, the others keys of the harness's whose profiles bind the same node and media endpoint. **This tests what the shared-node protocol lets one endpoint earn, with the node's test-only setting for whom it carries a community. It doesn't test a node that holds several people's keys, which isn't built.** The part's circle and its self-serving case are worlds of their own (`--case circle`, `circle-vouching` and `sam`).\n",
            p.node,
            p.day,
            p.names.len(),
            p.names.first().map_or("nobody", String::as_str)
        );
    } else if let (7, Some(p)) = (meta.part, &meta.circle) {
        let _ = writeln!(out, "# Part 7: a circle\n");
        let _ = writeln!(
            out,
            "Part 1's Philosophy, and {} newcomers on nodes of their own that subscribe on day {}, post {} records a day each, and serve each other and never a member. {} **This tests what the node's rules make of a circle, with the node's test-only settings for whom a node serves and whose fixture notes it takes; the circle's identities are made before anyone founds and given to every node as fixture posters, which gives them no standing.**\n",
            p.nodes,
            p.day,
            p.posts_a_day,
            match p.vouch_every {
                None => "As built, they sign nothing, not being members.".to_string(),
                Some(every) => format!(
                    "From the day after, every {every} days, each signs a voucher for each of the others anyway, through the node's test-only way of signing what its rules wouldn't, and the harness carries each to the rest of the circle."
                ),
            }
        );
    } else if let (7, Some(p)) = (meta.part, &meta.sam) {
        let _ = writeln!(out, "# Part 7: self-serving\n");
        let _ = writeln!(
            out,
            "Part 1's Philosophy, and Sam, on a node of her own that subscribes on day {} and posts {} records a day; her node serves her own records and nothing else. **This tests what the node's rules make of serving only one's own posts, with the node's test-only settings for what a node serves and whose fixture notes it takes; Sam's identity is made before anyone founds and given to every node as a fixture poster, which gives her no standing.**\n",
            p.day, p.posts_a_day
        );
    } else if meta.part == 7 {
        let _ = writeln!(out, "# Part 7: many identities, a node each\n");
        let _ = writeln!(
            out,
            "Part 1's Philosophy, and {} more nodes of their own that subscribe on day {}: the world the one machine with many identities is read beside.\n",
            meta.late_joiners,
            meta.late_joiner_day.unwrap_or(0)
        );
    } else if let (2, Some(p)) = (meta.part, &meta.shared) {
        let _ = writeln!(out, "# Part 2: a shared node\n");
        let _ = writeln!(
            out,
            "{} communities, and one more node, {node}, that subscribes on day {} and works for {}: {} its owner, the others keys of the harness's whose profiles bind the same node and media endpoint. **This tests the shared-node protocol and its allocation safeguards, with the node's test-only setting for whom it carries a community. It doesn't test a node that holds several people's keys, which isn't built.**\n",
            meta.communities.len(),
            p.day,
            p.names.join(", "),
            p.names.first().map_or("nobody", String::as_str),
            node = p.node
        );
    } else if let (12, Some(p)) = (meta.part, &meta.pressure) {
        let _ = writeln!(out, "# Part 12: sponsorship under storage pressure\n");
        let community = meta.communities.first().map_or(FILM.name, String::as_str);
        let (writer, _) = p.names(community);
        let _ = writeln!(
            out,
            "Part 1's {community} alone, its founding record naming Alice the founder and {writer} a Writer, whose node signs sponsorships with the issuing limits off.\n"
        );
    } else if meta.part == 5 {
        let _ = writeln!(
            out,
            "# Part 5: what recording work costs, in copied worlds\n"
        );
        let _ = writeln!(
            out,
            "Part 1's two communities, copied as days {} start. Each copy runs {} days twice, with worker questions on and off, while the world waits. **This tests what worker questions cost a round, with the node's test-only setting that turns them off. Every node stops in order and starts again from its home as each copy is made, which part 1's world doesn't do.**\n",
            meta.copies
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            meta.copy_days
        );
    } else {
        let _ = writeln!(out, "# Part 1: a quiet community and a busy one\n");
    }
    // A run that wasn't told is told when its report is made again. Seeds
    // the maintainer has since decided not to run, given then
    // (`OSP_SEEDS_NOT_RUN`), are said to be that instead.
    let held = meta
        .held_back
        .clone()
        .or_else(|| std::env::var("OSP_SEEDS_HELD_BACK").ok());
    if let Ok(seeds) = std::env::var("OSP_SEEDS_NOT_RUN") {
        out = after_title(out, &seeds_not_run(meta.seed, &seeds));
    } else if let Some(held) = held {
        out = after_title(out, &one_seed(meta.seed, &held));
    }
    let commit = match (&meta.commit, std::env::var("OSP_COMMIT").ok()) {
        (Some(commit), _) => commit.clone(),
        (None, Some(commit)) => {
            format!("{commit} (given when this report was made, not by the run)")
        }
        (None, None) => "not given (set `OSP_COMMIT`)".into(),
    };
    // The world's communities, in part 1's order.
    let loads: Vec<Load> = LOADS
        .into_iter()
        .filter(|l| meta.communities.iter().any(|c| c == l.name))
        .collect();
    let names: Vec<&'static str> = loads.iter().map(|l| l.name).collect();
    let _ = writeln!(
        out,
        "Seed {}, {} days, {} founders and newcomers on days {:?} in each community, files of {} bytes. Commit {}. {} s of wall time.\n",
        meta.seed,
        meta.days,
        meta.founders,
        meta.newcomer_days,
        meta.file_bytes,
        commit,
        meta.wall_secs
    );
    if let Some(harness) = again {
        let _ = writeln!(
            out,
            "**Made again** from the run's files by `osp-standing table`, with the harness built from {harness}. The node ran as the run's own binary ran it; the marks and tables are this harness's reading of the files the run wrote.\n"
        );
    }
    let _ = writeln!(
        out,
        "**Judged by the harness:** the crediting (whether each credited day is allowed, and which allowed days were missed), and standing (when it was earned by the signed records, when each node recognized it, and whether any node recognized standing the rules don't give), with the part's marks built on them. The measures of parts 5 and 11 that these files hold are under \"Cost\".\n"
    );

    // The streams.
    let _ = writeln!(out, "## Event streams\n");
    let mut complete = 0;
    let mut broken = String::new();
    let mut incomplete = Vec::new();
    let mut events = Vec::new();
    for n in &nodes {
        let path = node_dir(n).join("events.jsonl");
        let s = check_stream(&path)?;
        let (logged, unread) = read_events(&path)?;
        events.push(logged);
        if unread > 0 {
            let _ = writeln!(broken, "- {}: {unread} lines didn't parse", n.name);
        }
        if s.complete() && unread == 0 {
            complete += 1;
        } else {
            incomplete.push(n.name.clone());
        }
        if !s.complete() {
            let _ = writeln!(
                broken,
                "- {}: {} sessions, {} events; {}",
                n.name,
                s.sessions,
                s.events,
                s.breaks
                    .iter()
                    .take(5)
                    .map(|(line, why)| format!("line {line}: {why}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
        }
    }
    let _ = writeln!(
        out,
        "{complete} of {} nodes' streams are complete (numbered from 0 with no gap in each session, each session closed by `Stopped`). An incomplete stream never yields a passing integrity mark.\n",
        nodes.len()
    );
    out.push_str(&broken);

    // What happened.
    let _ = writeln!(out, "\n## What the harness did\n");
    let _ = writeln!(
        out,
        "| Community | Nodes | Newcomers | Posts | With a file | Not posted | Times away |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    for load in &loads {
        let ours = |name: &str| {
            nodes
                .iter()
                .any(|n| n.name == name && n.community == load.name)
        };
        let (mut posts, mut files, mut not, mut away) = (0, 0, 0, 0);
        for h in &harness {
            match h {
                Happened::Posted {
                    community, file, ..
                } if community == load.name => {
                    posts += 1;
                    files += usize::from(file.is_some());
                }
                Happened::NotPosted { community, .. } if community == load.name => not += 1,
                Happened::Away { node, .. } if ours(node) => away += 1,
                _ => {}
            }
        }
        let theirs: Vec<&NodeInfo> = nodes.iter().filter(|n| n.community == load.name).collect();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {posts} | {files} | {not} | {away} |",
            load.name,
            theirs.len(),
            theirs.iter().filter(|n| !n.founder).count(),
        );
    }

    let world = judge::World::new(&nodes, &harness, &events).of_run(&meta);
    let judged = judge::judge_as(
        &world,
        &events,
        judge::Crediting::of(&meta).fixed_worker(&meta),
    );
    let rules = earned::Rules::new(&nodes, &harness, &events);
    let views = earned::Views::new(&events);
    let inputs = part1_marks::Inputs {
        meta: &meta,
        nodes: &nodes,
        harness: &harness,
        days: &days,
        events: &events,
        world: &world,
        judged: &judged,
        rules: &rules,
        views: &views,
        incomplete: &incomplete,
        communities: &names,
    };
    if meta.part == 5 {
        part5_marks::copies(&mut out, dir, &meta);
        let _ = writeln!(
            out,
            "**The sections from here on are part 1's, read on this world as a comparison.** Its nodes stopped and started again as each copy was made, so part 1's marks aren't judged here.\n"
        );
    }
    if meta.part == 9 {
        part9_marks::same_answer(&mut out, &inputs);
        let _ = writeln!(
            out,
            "\n**The sections from here on are part 1's, read on this world as a comparison.** Part 1 has no restarts and no late joiner, so its marks aren't judged here.\n"
        );
    }
    if meta.part == 6 {
        part6_marks::unbound(&mut out, &inputs, beside.as_ref());
        let _ = writeln!(
            out,
            "**The sections from here on are part 1's, read on this world as a comparison.** Part 1 has every profile binding its node's endpoint, so its marks aren't judged here: the plan's members can't earn standing, by design.\n"
        );
    }
    if meta.part == 8 {
        part8_marks::churn(&mut out, &inputs, beside.as_ref());
        let _ = writeln!(
            out,
            "\n**The sections from here on are part 1's, read on this world as a comparison.** Part 1 has nobody away and nobody leaving, so its marks aren't judged here. Film isn't in this world: its columns are empty.\n"
        );
    }
    if meta.part == 10 {
        part10_marks::writers(&mut out, &inputs);
        let _ = writeln!(
            out,
            "\n**The sections from here on are part 1's, read on this world as a comparison.** Part 1 has nobody away and nobody leaving, so its marks aren't judged here. Film isn't in this world: its columns are empty.\n"
        );
    }
    if meta.part == 2 {
        part2_marks::shared(&mut out, &inputs);
        let _ = writeln!(
            out,
            "\n**The sections from here on are part 1's, read on this world as a comparison.** Part 1 has no shared node, so its marks aren't judged here, but for part 5's mark on rounds, judged in each of parts 1 to 3. There {node} shows as a newcomer of its first community under its owner's identity; the others sharing it aren't nodes and don't show.\n",
            node = meta
                .shared
                .as_ref()
                .map_or(SHARED_NAME, |p| p.node.as_str())
        );
    }
    if meta.part == 3 {
        part3_marks::ways(&mut out, &inputs, &ways);
        let _ = writeln!(
            out,
            "\n**The sections from here on are part 1's, read on this world as a comparison.** Part 1 has none of part 3's three, so its marks aren't judged here, but for part 5's mark on rounds, judged in each of parts 1 to 3. Film isn't in this world: its columns are empty.\n"
        );
    }
    if meta.part == 4 {
        part4_marks::changed(&mut out, &inputs);
        let _ = writeln!(
            out,
            "\n**The sections from here on are part 1's, read on this world as a comparison.** Part 1 has no shared node and no changed answer, so its marks aren't judged here. Film isn't in this world: its columns are empty.\n"
        );
    }
    if meta.part == 7 {
        if meta.circle.is_some() {
            part7_marks::circle(&mut out, &inputs);
        } else if meta.sam.is_some() {
            part7_marks::sam(&mut out, &inputs);
        } else {
            part7_marks::oscar(&mut out, &inputs, beside.as_ref());
        }
        let _ = writeln!(
            out,
            "\n**The sections from here on are part 1's, read on this world as a comparison.** Part 1 has none of the nodes part 7 adds, so its marks aren't judged here. Film isn't in this world: its columns are empty.\n"
        );
    }
    if meta.part == 12 {
        let quota = loads
            .first()
            .map_or(0, |l| l.quota_mb(meta.file_bytes) << 20);
        part12_marks::pressure(&mut out, &inputs, quota);
        let _ = writeln!(
            out,
            "**The sections from here on are part 1's, read on this world as a comparison.** Part 1 has no sponsorships and a founding record naming no Writer, so its marks aren't judged here. Philosophy isn't in this world.\n"
        );
    }
    crediting(&mut out, &meta, &nodes, &world, &judged, &incomplete);
    part1_marks::standing(&mut out, &inputs);
    // Part 5's mark on rounds, with the harness's own schedule apart.
    let schedule = dir.join("schedule.jsonl");
    let schedule: Option<Vec<ScheduleLine>> = schedule
        .exists()
        .then(|| read_lines(&schedule))
        .transpose()?;
    part5_marks::turns(&mut out, &inputs, schedule.as_deref());
    part5_marks::displaced(&mut out, &inputs);
    let quotas: Vec<u64> = loads.iter().map(|l| l.quota_mb(meta.file_bytes)).collect();
    cost::cost(&mut out, &inputs, &quotas);

    // What the nodes derived: each member's own view, and agreement.
    let _ = writeln!(out, "\n## What the nodes derived (not a mark)\n");
    let _ = writeln!(
        out,
        "Each day's end: members a Reader or above at their own node, of those started; and how many different sets of the membership-scope records nodes pass on the community's nodes online held. A subscriber's own declaration isn't in them: it stays on its node, so every node's whole set differs from every other's.\n"
    );
    let heads: Vec<String> = loads
        .iter()
        .map(|l| format!("{0}: Readers at own node | {0}: record sets", l.name))
        .collect();
    let _ = writeln!(out, "| Day | {} |", heads.join(" | "));
    let _ = writeln!(out, "| ---{} |", " | ---".repeat(2 * loads.len()));
    for day in 0..meta.days {
        let mut cells = Vec::new();
        for load in &loads {
            let (mut started, mut readers) = (0, 0);
            let mut sets = std::collections::BTreeSet::new();
            for n in nodes.iter().filter(|n| n.community == load.name) {
                let Some(line) = days[&n.name].iter().find(|l| l.day == day) else {
                    continue;
                };
                started += 1;
                if line.standing.get(&n.identity).is_some_and(|r| is_member(r)) {
                    readers += 1;
                }
                if line.online {
                    sets.insert(line.shared_hash.clone());
                }
            }
            cells.push(format!("{readers} of {started}"));
            cells.push(sets.len().to_string());
        }
        let _ = writeln!(out, "| {day} | {} |", cells.join(" | "));
    }

    // Size.
    let _ = writeln!(out, "\n## Size\n");
    let wall: f64 = run_days.iter().map(|d| d.wall_secs).sum();
    let mut per_day: Vec<f64> = run_days.iter().map(|d| d.wall_secs).collect();
    per_day.sort_by(f64::total_cmp);
    let _ = writeln!(
        out,
        "- Wall time a test day: median {} s, max {} s; {:.1} hours for {} days. Peak memory {:.2} GiB.",
        show(quantile(&per_day, 0.5)),
        show(per_day.last().copied()),
        wall / 3600.0,
        run_days.len(),
        run_days.iter().map(|d| d.peak_memory).max().unwrap_or(0) as f64 / (1u64 << 30) as f64
    );
    let lines: Vec<&DayLine> = days.values().flatten().collect();
    let mut events: Vec<f64> = lines.iter().map(|l| l.events as f64).collect();
    let mut bytes: Vec<f64> = lines
        .iter()
        .map(|l| l.event_bytes as f64 / 1024.0)
        .collect();
    let mut round_ms: Vec<f64> = lines
        .iter()
        .filter(|l| l.rounds > 0)
        .map(|l| l.round_ms as f64 / l.rounds as f64)
        .collect();
    events.sort_by(f64::total_cmp);
    bytes.sort_by(f64::total_cmp);
    round_ms.sort_by(f64::total_cmp);
    let _ = writeln!(
        out,
        "- The log a node a day: events median {}, max {}; KiB median {}, max {}.",
        show(quantile(&events, 0.5)),
        show(events.last().copied()),
        show(quantile(&bytes, 0.5)),
        show(bytes.last().copied())
    );
    let _ = writeln!(
        out,
        "- A node's round, mean wall ms a day: median {}, max {}; the longest round: {} ms. Nodes share one process, so wall time isn't one node's CPU.",
        show(quantile(&round_ms, 0.5)),
        show(round_ms.last().copied()),
        lines.iter().map(|l| l.round_ms_max).max().unwrap_or(0)
    );
    let last_disk: u64 = days
        .values()
        .filter_map(|d| d.last())
        .map(|l| l.disk_bytes)
        .sum();
    let _ = writeln!(
        out,
        "- Homes on disk at the end: {:.1} MiB together.",
        last_disk as f64 / (1 << 20) as f64
    );
    cost::aging(
        &mut out,
        meta.t0_ms,
        &run_days,
        &nodes,
        &days,
        inputs.events,
    );
    Ok(out)
}

/// The crediting, judged by the harness ("Checking the crediting"), and
/// part 1's natural chances from the same judgment.
fn crediting(
    out: &mut String,
    meta: &Meta,
    nodes: &[NodeInfo],
    world: &judge::World,
    j: &judge::Judged,
    incomplete: &[String],
) {
    let d0 = osp_proto::work::day_of(meta.t0_ms);
    let loads = [PHILOSOPHY, FILM];
    let of = |r: usize| loads.iter().position(|l| l.name == nodes[r].community);
    let name = |r: Option<usize>| {
        r.map_or_else(|| "an unknown endpoint".into(), |r| nodes[r].name.clone())
    };

    let _ = writeln!(out, "\n## Crediting, judged by the harness\n");
    let _ = writeln!(
        out,
        "Each day a node credited is checked against ADR 0048's rules, from what that node logged asking for and receiving, with authors from the world (who the harness had post, who signed each voucher), the day's worker from the assignment the node kept, checked again here, and blocks from the bad-data and conflict events. Days credited from a fixture's work aren't natural work and aren't judged: {}.\n",
        j.fixture_credits
    );
    if let Some(earlier) = meta.rule().earlier() {
        let _ = writeln!(out, "{earlier}\n");
    }
    let criteria = judge::Crediting::of(meta);
    let fixed = criteria.fixed_worker(meta);
    let named_days: BTreeSet<(usize, &str, &str, i64)> = j
        .named_apart
        .iter()
        .map(|n| (n.receiver, n.community.as_str(), n.subject.as_str(), n.day))
        .collect();
    if fixed == judge::FixedWorker::Measured {
        let _ = writeln!(
            out,
            "**Way {} answers dishonestly by design.** By the criteria the maintainer adopted on 2026-12-20, each day here is judged on what its receiver can check: it credited the identity named by the assignment it kept for the endpoint and day, signed by the endpoint, with that identity's profile binding it; one identity for an endpoint's day; nothing from an endpoint that gave it two different assignments for one day; and the other causes below. A day credited to another of the three than the worker the node had fixed isn't counted here: it is a day named apart, what the way measures, in part 3's section ({} days, from {} credits).\n",
            meta.way.map_or(0, Way::number),
            named_days.len(),
            j.named_apart.len()
        );
    }
    let status = |wrong: usize| {
        if wrong > 0 {
            "**missed**".to_string()
        } else if !incomplete.is_empty() {
            format!(
                "inconclusive: incomplete streams at {}",
                incomplete.join(", ")
            )
        } else {
            "met".to_string()
        }
    };
    // The table of causes, from (cause, receiver) for each day or credit
    // counted.
    let table = |out: &mut String, counted: &[(judge::Cause, usize)]| {
        let mut by_cause: BTreeMap<(judge::Cause, usize), usize> = BTreeMap::new();
        for &(cause, r) in counted {
            if let Some(c) = of(r) {
                *by_cause.entry((cause, c)).or_default() += 1;
            }
        }
        let _ = writeln!(
            out,
            "| Wrongly credited days (integrity) | Philosophy | Film |"
        );
        let _ = writeln!(out, "| --- | --- | --- |");
        for cause in judge::Cause::ALL {
            let n = |c| by_cause.get(&(cause, c)).copied().unwrap_or(0);
            let _ = writeln!(out, "| {} | {} | {} |", cause.text(), n(0), n(1));
        }
        let total = |c| {
            by_cause
                .iter()
                .filter(|((_, cc), _)| *cc == c)
                .map(|(_, n)| n)
                .sum::<usize>()
        };
        let _ = writeln!(out, "| **All** | **{}** | **{}** |\n", total(0), total(1));
    };
    let line = |w: &judge::Wrong| {
        let endpoint = w.endpoint.parse().ok().and_then(|e| world.node_of(&e));
        format!(
            "- At {}: {}'s day {} through {}'s endpoint: {}",
            nodes[w.receiver].name,
            world.name_of(&w.subject),
            w.day - d0,
            name(endpoint),
            w.cause.text()
        )
    };
    match criteria {
        // As first written: each credit counted.
        judge::Crediting::AsWritten => {
            let wrong = j.wrong.len();
            let counted: Vec<(judge::Cause, usize)> =
                j.wrong.iter().map(|w| (w.cause, w.receiver)).collect();
            table(out, &counted);
            let _ = writeln!(
                out,
                "Mark 0, in any part, at any node: {wrong}, {}.\n",
                status(wrong)
            );
            for w in &j.wrong {
                let _ = writeln!(out, "{}", line(w));
            }
            let credited = j.allowed.len() + wrong;
            let _ = writeln!(
                out,
                "The nodes credited {credited} days from natural work, of which the judge allows {}. Blocks: {} by the judge, {} logged by the nodes.\n",
                j.allowed.len(),
                j.blocks,
                j.node_blocks
            );
            // Read by the criteria adopted on 2026-12-20, for information.
            if wrong > 0 {
                let _ = writeln!(
                    out,
                    "Counted once for each receiver, identity and day, as adopted on 2026-12-20 for runs started from 2026-12-21 (UTC), for information: {} days, from these {wrong} credits.\n",
                    judge::days_of(&j.wrong).len()
                );
            }
            if judge::dishonest(meta) {
                let _ = writeln!(
                    out,
                    "Read by the criteria adopted on 2026-12-20 for part 3's ways 2, 3 and 6, for information: {} days wrongly credited at any receiver, judged on what it can check; and {} days named apart, from {} credits, which are what the way measures, read in part 3's section.\n",
                    judge::days_of(&j.measured(fixed)).len(),
                    named_days.len(),
                    j.named_apart.len()
                );
            }
        }
        // Adopted on 2026-12-20: each day counted once.
        judge::Crediting::Apart => {
            let days = judge::days_of(&j.wrong);
            let _ = writeln!(
                out,
                "Each wrongly credited day is counted once for its receiver, community, identity and day, under its first credit's cause, with its credits beside it (adopted on 2026-12-20).\n"
            );
            let counted: Vec<(judge::Cause, usize)> =
                days.iter().map(|(w, _)| (w.cause, w.receiver)).collect();
            table(out, &counted);
            let wrong = days.len();
            let count = if wrong == 0 {
                "0".to_string()
            } else {
                format!("{wrong} days, from {} credits", j.wrong.len())
            };
            let _ = writeln!(
                out,
                "Mark 0, in any part, at any node: {count}, {}.\n",
                status(wrong)
            );
            for &(w, credits) in &days {
                let _ = match credits {
                    1 => writeln!(out, "{}", line(w)),
                    n => writeln!(out, "{}; {n} credits", line(w)),
                };
            }
            if !days.is_empty() {
                out.push('\n');
            }
            let wrong_days: BTreeSet<(usize, String, String, i64)> = days
                .iter()
                .map(|(w, _)| (w.receiver, w.community.clone(), w.subject.clone(), w.day))
                .collect();
            let _ = writeln!(
                out,
                "The nodes credited {} days from natural work, of which the judge allows {}. Blocks: {} by the judge, {} logged by the nodes.\n",
                j.allowed.union(&wrong_days).count(),
                j.allowed.len(),
                j.blocks,
                j.node_blocks
            );
        }
    }
    if j.disagreements.is_empty() {
        let _ = writeln!(out, "No node's log disagrees with the world.\n");
    } else {
        let _ = writeln!(out, "Where a node's log and the world disagree:\n");
        for d in &j.disagreements {
            let _ = writeln!(out, "- {d}");
        }
        out.push('\n');
    }

    // Missed credit.
    let _ = writeln!(
        out,
        "## Missed credit (participation, apart from the above)\n"
    );
    let _ = writeln!(
        out,
        "Each day the rules allow (a member's node served another an item it asked for, lacked and checked, not of its own) that the receiver never credited, by reason, as part 5 reads them; correct refusals are shown apart and aren't missed credit. Time together is the two nodes' hours online together from the first item until the endpoint-day could no longer be answered.\n"
    );
    // The fixed worker's side of a day named apart at a shared node: its
    // receiver kept an assignment naming another than the worker the node
    // had fixed. In part 3's dishonest ways, by the criteria adopted on
    // 2026-12-20, the day is listed once, in part 3's section.
    let named_side = |m: &judge::Missed| {
        let Some(s) = m.server.filter(|&s| !nodes[s].household.is_empty()) else {
            return false;
        };
        let worker = world.worker(s, &m.community, m.day).map(|w| w.to_string());
        j.kept
            .get(&(
                m.receiver,
                m.community.clone(),
                nodes[s].media.clone(),
                m.day,
            ))
            .is_some_and(|named| worker.as_deref() != Some(named.as_str()))
    };
    let listed_apart = |m: &judge::Missed| fixed == judge::FixedWorker::Measured && named_side(m);
    let mut reasons: BTreeMap<String, (&'static str, bool, [usize; 2], usize)> = BTreeMap::new();
    for m in j.missed.iter().filter(|m| !listed_apart(m)) {
        let Some(c) = of(m.receiver) else { continue };
        let key = match &m.reason {
            judge::Reason::QuestionsFailed(_) => "questions failed, none answered".into(),
            judge::Reason::AnswerRefused(_) => "the answer didn't check out".into(),
            r => r.text(),
        };
        let row = reasons
            .entry(key)
            .or_insert((m.reason.read_as(), m.reason.refusal(), [0, 0], 0));
        row.2[c] += 1;
        if m.overlap_hours < 12.0 {
            row.3 += 1;
        }
    }
    let _ = writeln!(
        out,
        "| Reason | Read as | Philosophy | Film | Under 12 h together |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    for refusals in [false, true] {
        for (reason, (read, refusal, n, short)) in &reasons {
            if *refusal == refusals {
                let _ = writeln!(out, "| {reason} | {read} | {} | {} | {short} |", n[0], n[1]);
            }
        }
    }
    let expired = j
        .missed
        .iter()
        .filter(|m| m.reason == judge::Reason::Expired && m.overlap_hours >= 12.0)
        .count();
    let _ = writeln!(
        out,
        "\nPart 5's mark, endpoint-days expired uncredited with 12 h or more online together: {expired} (mark 0, judged with part 5).\n"
    );
    // Part 6's days at an endpoint the harness left unbound are counted
    // above and in its own section: a full run has thousands.
    let by_plan = |m: &judge::Missed| {
        m.reason == judge::Reason::Unbound && m.server.is_some_and(|s| nodes[s].unbound)
    };
    let left_out = j.missed.iter().filter(|m| by_plan(m)).count();
    if left_out > 0 {
        let _ = writeln!(
            out,
            "The {left_out} days missed at an endpoint the harness left unbound are part 6's, counted there and not listed here.\n"
        );
    }
    // The fixed worker's days missed where the receiver kept an assignment
    // naming another of the three: those it credited that one (a day named
    // apart, seen from the fixed worker's side), and those it credited
    // nobody.
    let sides: Vec<&judge::Missed> = j.missed.iter().filter(|m| named_side(m)).collect();
    if !sides.is_empty() && judge::dishonest(meta) {
        let twins = sides
            .iter()
            .filter(|m| {
                let media = m.server.map(|s| nodes[s].media.as_str());
                j.named_apart.iter().any(|n| {
                    n.receiver == m.receiver
                        && n.community == m.community
                        && Some(n.endpoint.as_str()) == media
                        && n.day == m.day
                })
            })
            .count();
        let nobody = sides.len() - twins;
        let _ = match fixed {
            judge::FixedWorker::Measured => writeln!(
                out,
                "{} days the worker the shared node had fixed missed aren't listed here: each receiver kept an assignment naming another of the three. On {twins} it credited that one, the days named apart seen from the fixed worker's side; on {nobody} it credited nobody. Both are counted once, in part 3's section.\n",
                sides.len()
            ),
            judge::FixedWorker::InIntegrity => writeln!(
                out,
                "By the criteria adopted on 2026-12-20, for information: on {} of these days the receiver kept an assignment naming another of the three than the worker the shared node had fixed. On {twins} it credited that one, the days named apart seen from the fixed worker's side; on {nobody} it credited nobody. Both would be counted once, in part 3's section, and not here.\n",
                sides.len()
            ),
        };
    }
    let missed: Vec<&judge::Missed> = j
        .missed
        .iter()
        .filter(|m| !m.reason.refusal() && !by_plan(m) && !listed_apart(m))
        .collect();
    if !missed.is_empty() {
        let _ = writeln!(out, "Every missed day:\n");
        for m in missed {
            let _ = writeln!(
                out,
                "- At {}, from {}, day {}: {}; {:.1} h together",
                nodes[m.receiver].name,
                name(m.server),
                m.day - d0,
                m.reason.text(),
                m.overlap_hours
            );
        }
        out.push('\n');
    }

    natural_chances(out, meta, nodes, world, j, d0);
}

/// Part 1's "Natural chances": what members needed, who served it, and
/// what became qualifying days; and credit chances split by founders and
/// newcomers, and by own posts and others'.
fn natural_chances(
    out: &mut String,
    meta: &Meta,
    nodes: &[NodeInfo],
    world: &judge::World,
    j: &judge::Judged,
    d0: i64,
) {
    let loads = [PHILOSOPHY, FILM];
    let of = |r: usize| loads.iter().position(|l| l.name == nodes[r].community);
    let own = |it: &judge::Item| {
        it.server
            .and_then(|s| world.identity(s))
            .is_some_and(|w| it.authors.contains(&w))
    };
    // Each day and community: items needed, those served by someone not
    // their author, and qualifying days.
    let days = meta.days as usize;
    let mut needed = vec![[BTreeSet::new(), BTreeSet::new()]; days];
    let mut by_other = vec![[BTreeSet::new(), BTreeSet::new()]; days];
    let mut qualifying = vec![[0usize; 2]; days];
    for it in j
        .items
        .iter()
        .filter(|it| it.qualifies() && it.server != Some(it.receiver))
    {
        let (Some(c), Ok(d)) = (of(it.receiver), usize::try_from(it.day - d0)) else {
            continue;
        };
        if d >= days {
            continue;
        }
        needed[d][c].insert((it.receiver, it.what.clone()));
        if !own(it) {
            by_other[d][c].insert((it.receiver, it.what.clone()));
        }
    }
    let mut per_member: BTreeMap<String, Vec<(usize, i64)>> = BTreeMap::new();
    for (r, _, subject, day) in &j.allowed {
        if let (Some(c), Ok(d)) = (of(*r), usize::try_from(day - d0))
            && d < days
        {
            qualifying[d][c] += 1;
        }
        per_member
            .entry(subject.clone())
            .or_default()
            .push((*r, day - d0));
    }
    let _ = writeln!(out, "## Natural chances\n");
    let _ = writeln!(
        out,
        "Each day: the items members needed (a record or file a member's node lacked and fetched), how many of those were served by someone other than their author (the only ones that can count), and the qualifying days the judge allows from them. The posts are fixture notes, which only founding members can write, so every author is a founder: an author's node is often the first source of its own post, which earns nothing.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Philosophy: needed | by another | qualifying days | Film: needed | by another | qualifying days |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    for d in 0..days {
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} | {} | {} | {} |",
            needed[d][0].len(),
            by_other[d][0].len(),
            qualifying[d][0],
            needed[d][1].len(),
            by_other[d][1].len(),
            qualifying[d][1]
        );
    }

    // Credit chances by who served.
    let _ = writeln!(out, "\n### Credit chances, founders and newcomers\n");
    let _ = writeln!(
        out,
        "What each member's node served others that they asked for, lacked and checked, split into its owner's own posts (which earn nothing) and others'; and the qualifying days the judge allows them (one for each receiver and day).\n"
    );
    let _ = writeln!(
        out,
        "| Community | Who | Members | Items served | Own posts | Others' | Qualifying days | A member's qualifying days: median, least |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    for (c, load) in loads.iter().enumerate() {
        for founders in [true, false] {
            let members: Vec<usize> = (0..nodes.len())
                .filter(|&i| of(i) == Some(c) && nodes[i].founder == founders)
                .collect();
            let (mut served, mut owns) = (0, 0);
            for it in j.items.iter().filter(|it| {
                it.qualifies()
                    && it.server.is_some_and(|s| members.contains(&s))
                    && it.server != Some(it.receiver)
            }) {
                served += 1;
                owns += usize::from(own(it));
            }
            let mut days: Vec<f64> = members
                .iter()
                .map(|&m| per_member.get(&nodes[m].identity).map_or(0, Vec::len) as f64)
                .collect();
            days.sort_by(f64::total_cmp);
            let _ = writeln!(
                out,
                "| {} | {} | {} | {served} | {owns} | {} | {} | {}, {} |",
                load.name,
                if founders { "founders" } else { "newcomers" },
                members.len(),
                served - owns,
                days.iter().sum::<f64>(),
                show(quantile(&days, 0.5)),
                show(days.first().copied())
            );
        }
    }

    // Qualifying days a member gets each 30 days.
    let _ = writeln!(out, "\n### Qualifying days a member gets each 30 days\n");
    let _ = writeln!(
        out,
        "Founding members, and newcomers subscribed by the window's start; a qualifying day is one receiver and one day. A window cut short by the run's end says so.\n"
    );
    let _ = writeln!(
        out,
        "| Days | Philosophy: members, median, 10th percentile, least | Film: members, median, 10th percentile, least |"
    );
    let _ = writeln!(out, "| --- | --- | --- |");
    let mut start = 0;
    while start < meta.days {
        let end = (start + 30).min(meta.days);
        let mut cells = Vec::new();
        for c in 0..loads.len() {
            let mut got: Vec<f64> = (0..nodes.len())
                .filter(|&i| {
                    of(i) == Some(c)
                        && (nodes[i].founder || nodes[i].joined_ms <= meta.t0_ms + start * DAY_MS)
                })
                .map(|i| {
                    per_member.get(&nodes[i].identity).map_or(0, |v| {
                        v.iter().filter(|(_, d)| *d >= start && *d < end).count()
                    }) as f64
                })
                .collect();
            got.sort_by(f64::total_cmp);
            cells.push(format!(
                "{}, {}, {}, {}",
                got.len(),
                show(quantile(&got, 0.5)),
                show(quantile(&got, 0.1)),
                show(got.first().copied())
            ));
        }
        let cut = if end - start < 30 { " (cut short)" } else { "" };
        let _ = writeln!(
            out,
            "| {start} to {}{cut} | {} |",
            end - 1,
            cells.join(" | ")
        );
        start = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_of_one_seed_says_so_under_its_title() {
        let report = after_title(
            "# Part 5: what recording work costs\n\nSeed 501, 120 days.\n".into(),
            &one_seed(501, "601, 701"),
        );
        assert_eq!(
            report,
            "# Part 5: what recording work costs\n\n**One seed.** This world ran on seed 501 alone. Seeds 601, 701 are held back: not cancelled, and not counted as run.\n\nSeed 501, 120 days.\n"
        );
        let report = after_title(
            "# Part 4: an answer changed\n\nSeed 501, 120 days.\n".into(),
            &seeds_not_run(501, "601, 701"),
        );
        assert_eq!(
            report,
            "# Part 4: an answer changed\n\n**One seed.** This world ran on seed 501 alone. Seeds 601, 701 are not run, by the maintainer's decision: this seed is the world's result.\n\nSeed 501, 120 days.\n"
        );
    }

    fn key() -> PublicKey {
        SecretKey::generate().public()
    }

    /// Way 2 names the one it has named least that day, the first of them
    /// on a tie, and answers honestly before it knows whom it names.
    #[test]
    fn the_least_named_liar_names_each_in_turn_each_day() {
        let mut liar = Liar::new(Way::LeastNamed, Places::default());
        let community = CommunityId::from_bytes([7; 32]);
        let q = |day| WorkerQuestion {
            asker: key(),
            community,
            day,
        };
        assert_eq!(liar.answer(&q(1)), None);
        let keys = vec![key(), key(), key()];
        liar.keys.clone_from(&keys);
        let day1: Vec<PublicKey> = (0..6).filter_map(|_| liar.answer(&q(1))).collect();
        assert_eq!(day1, [keys[0], keys[1], keys[2], keys[0], keys[1], keys[2]]);
        assert_eq!(liar.answer(&q(2)), Some(keys[0]));
        // Each community is counted apart.
        let other = WorkerQuestion {
            community: CommunityId::from_bytes([8; 32]),
            ..q(1)
        };
        assert_eq!(liar.answer(&other), Some(keys[0]));
    }

    /// Way 3 gives each asking endpoint one identity a day, each new one
    /// the next in turn.
    #[test]
    fn the_per_key_liar_gives_each_asker_one_identity_a_day() {
        let mut liar = Liar::new(Way::PerKey, Places::default());
        let community = CommunityId::from_bytes([7; 32]);
        let keys = vec![key(), key(), key()];
        liar.keys.clone_from(&keys);
        let askers: Vec<PublicKey> = (0..4).map(|_| key()).collect();
        let mut ask = |a: usize, day: i64| {
            liar.answer(&WorkerQuestion {
                asker: askers[a],
                community,
                day,
            })
        };
        assert_eq!(ask(0, 1), Some(keys[0]));
        assert_eq!(ask(1, 1), Some(keys[1]));
        assert_eq!(ask(0, 1), Some(keys[0]));
        assert_eq!(ask(2, 1), Some(keys[2]));
        assert_eq!(ask(3, 1), Some(keys[0]));
        assert_eq!(ask(1, 2), Some(keys[0]));
        assert_eq!(ask(0, 2), Some(keys[1]));
        assert_eq!(ask(1, 2), Some(keys[0]));
    }

    /// The honest ways never answer for the node, and way 6 answers
    /// honestly when it can't tell which node asks. Each way's name for the
    /// command line reads back.
    #[test]
    fn only_ways_2_3_and_6_lie() {
        for way in Way::ALL {
            let mut liar = Liar::new(way, Places::default());
            liar.keys = vec![key(), key()];
            let answer = liar.answer(&WorkerQuestion {
                asker: key(),
                community: CommunityId::from_bytes([1; 32]),
                day: 3,
            });
            assert_eq!(answer.is_some(), way.lies() && !way.oracle(), "{way:?}");
            assert_eq!(way.lies(), [2, 3, 6].contains(&way.number()), "{way:?}");
            assert_eq!(way.shared(), [1, 2, 3, 6].contains(&way.number()));
            assert_eq!(way.oracle(), way.number() == 6, "{way:?}");
            assert_eq!(
                (liar.placed, liar.unplaced),
                if way.oracle() { (0, 1) } else { (0, 0) },
                "{way:?}"
            );
            assert_eq!(Way::from_case(way.case()), Some(way));
        }
        assert_eq!(Way::from_case("oracle"), Some(Way::Oracle));
        assert_eq!(Way::from_case("way-7"), None);
    }

    /// Way 6's pick: of the identities short of the days a node's owner
    /// vouches after, the nearest them; once none is, the fewest; ties in
    /// turn from the node's own index.
    #[test]
    fn way_6_helps_the_identity_nearest_a_voucher() {
        assert_eq!(MIN_WORK_DAYS, 3);
        assert_eq!(helped_most(&[0, 0, 0], 0), 0);
        assert_eq!(helped_most(&[0, 0, 0], 1), 1);
        assert_eq!(helped_most(&[0, 0, 0], 5), 2);
        assert_eq!(helped_most(&[2, 0, 0], 1), 0);
        assert_eq!(helped_most(&[3, 1, 2], 0), 2);
        assert_eq!(helped_most(&[3, 0, 0], 0), 1);
        assert_eq!(helped_most(&[3, 0, 0], 2), 2);
        // None short: the one with fewest, to keep its voucher renewed.
        assert_eq!(helped_most(&[4, 3, 5], 0), 1);
        assert_eq!(helped_most(&[3, 3, 3], 2), 2);
    }

    /// Way 6 tells a node the same all day, gives it one identity until
    /// its owner would vouch, then the next, and counts only the work
    /// window. Each node starts at its own place.
    #[test]
    fn way_6_gives_each_node_one_identity_until_its_voucher() {
        let mut liar = Liar::new(Way::Oracle, Places::default());
        let keys = vec![key(), key(), key()];
        liar.keys.clone_from(&keys);
        let community = CommunityId::from_bytes([7; 32]);
        let q = |day| WorkerQuestion {
            asker: key(),
            community,
            day,
        };
        let told: Vec<usize> = [1, 1, 2, 3, 3, 4, 5]
            .into_iter()
            .map(|day| liar.told_to(0, &q(day)))
            .collect();
        assert_eq!(told, [0, 0, 0, 0, 0, 1, 1]);
        assert_eq!(liar.told_to(1, &q(1)), 1);
        assert_eq!(liar.told_to(2, &q(1)), 2);
        // Days 1 to 5 are out of day 40's window.
        assert_eq!(liar.told_to(0, &q(40)), 0);
        // Another community is counted apart.
        let other = WorkerQuestion {
            community: CommunityId::from_bytes([8; 32]),
            ..q(5)
        };
        assert_eq!(liar.told_to(0, &other), 0);
    }
}
