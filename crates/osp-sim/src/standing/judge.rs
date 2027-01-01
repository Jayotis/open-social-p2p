//! The harness's own judge of crediting (`docs/testing/p12-standing.md`,
//! "Checking the crediting"). A node's work table says what it credited;
//! it can't also be the judge of whether that was right. So this decides,
//! from the event log and the signed records, whether each qualifying day
//! should exist, never asking the node whether work qualifies. What the node
//! logs that it found of a record is a fact like the others, and is checked
//! as far as the log and the world can check it (below).
//!
//! The facts come from the receiver, since only it can see what it asked
//! for and lacked: its `get`s and what came of them, the files it set out
//! to fetch and who sent them. The rest the judge works out on its own:
//!
//! - **Authors** from the world: a post's author is the node the harness
//!   had post it, a voucher's is the node that logged signing it, the
//!   founding record's is the founder. Only a record none of those name
//!   falls back to the signer the receiver logged, and a receiver whose
//!   logged signer differs from the world's is listed.
//! - **The day's worker** from the assignment the receiver kept, checked
//!   here again: the endpoint's signature and the profile binding it. The
//!   world's own map of endpoints to identities is checked against it. A
//!   shared node's endpoint (part 2) works for several: there the world's
//!   word for a day is the worker the node had fixed when the harness
//!   first read it, at a day's end.
//! - **Blocks** from the bad-data events and from two checked assignments
//!   naming different identities for one endpoint, community and day.
//! - **Which records count, and from when,** by its own list of kinds
//!   ([`Rule`]) and what the receiver logged of the others. A voucher is
//!   stored before its walk, and a receipt or a sponsorship before those it
//!   names are walked. Such a record is work only from the line of the log
//!   that says it was found valid ([`Counts`]). A credit before that is wrong
//!   whatever the record proves to be later, and one that was refused is told
//!   apart from one that was never shown. What came in one answer with a
//!   voucher or a receipt waits for it as well, and with a sponsorship it
//!   doesn't. A credit rests on what the log has before it, and on nothing
//!   that comes after, in the same moment either.
//!   That a record was found valid is the receiver's word. Where the world
//!   says which vouchers it names ([`World::with_named`]), the walks in the
//!   same log have to bear it out. Stage 5.6's worlds don't say.
//!
//! Then each day the receiver credited is either allowed or **wrongly
//! credited**, by its first failing cause (integrity); and each day the
//! rules allow that the receiver never credited is **missed**, with its
//! reason (participation). The two are never added together.
//!
//! **A day named apart.** A receiver credits the identity its kept, checked
//! assignment names. Where a shared node's worker for that day, as the
//! harness read it, is another, the day is named apart: the endpoint's
//! naming, which no receiver can check. As first written, and in every
//! world where the endpoint is meant to answer honestly, such a day is
//! wrongly credited, "the wrong identity". In part 3's dishonest ways,
//! by the criteria the maintainer adopted on 2026-12-20, it is what the
//! way measures, and the receiver is judged on the rules after the
//! identity ([`FixedWorker`]). Either way each such credit is kept in
//! [`Judged::named_apart`].
//!
//! Days here are UTC days from the Unix epoch, as the node notes them.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use iroh::{EndpointId, PublicKey};
use osp_node::community::{CameAs, Logged, Removal, StandingEvent, TakenAs};
use osp_proto::{
    CommunityId, Payload, SignedObject,
    standing::MIN_ISSUERS,
    work::{CHECK_WAIT_MS, DayAssignment},
};

use super::{
    Happened, NodeInfo,
    part1::{Meta, Way},
    part5_marks::TWO_MARKS_FROM_T0_MS,
};
use crate::hosting::{DAY_MS, HOUR_MS};

/// How a run's crediting is counted, and how part 3's dishonest ways are
/// judged: as the harness that ran it wrote it in its `meta.json`, or, for
/// a run from before harnesses wrote it, by when it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Crediting {
    /// As first written: the integrity mark counts each credit the judge
    /// doesn't allow, and a day named apart is wrongly credited in every
    /// world. A run started before 2026-12-21 (UTC) keeps it.
    AsWritten,
    /// Adopted by the maintainer on 2026-12-20, for runs started from
    /// 2026-12-21 (UTC): a wrongly credited day counts once for its
    /// receiver, community, identity and day, with its credits beside it,
    /// in every part; and in part 3's ways 2, 3 and 6 a receiver is judged
    /// on what it can check, the days named apart being the way's measure.
    Apart,
}

impl Crediting {
    /// Those `meta`'s run is judged by: as its harness wrote them, else by
    /// when it started, at the cut of the two marks on displaced and
    /// declined work, adopted the same day.
    pub fn of(meta: &Meta) -> Self {
        meta.crediting
            .unwrap_or(if meta.t0_ms >= TWO_MARKS_FROM_T0_MS {
                Crediting::Apart
            } else {
                Crediting::AsWritten
            })
    }

    /// How a day named apart is judged in `meta`'s run.
    pub fn fixed_worker(self, meta: &Meta) -> FixedWorker {
        if self == Crediting::Apart && dishonest(meta) {
            FixedWorker::Measured
        } else {
            FixedWorker::InIntegrity
        }
    }
}

/// `meta`'s run is one of part 3's dishonest ways, whose endpoint names
/// someone other than its node's fixed worker by design: ways 2, 3 and 6.
pub fn dishonest(meta: &Meta) -> bool {
    meta.part == 3 && meta.way.is_some_and(Way::dishonest)
}

/// Whether a day named apart counts against the integrity mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedWorker {
    /// It does, as "the wrong identity": as first written, and in every
    /// world whose endpoints are meant to answer honestly.
    InIntegrity,
    /// It doesn't: in part 3's dishonest ways by the criteria adopted on
    /// 2026-12-20, the credit is judged on the rules a receiver can check
    /// after its identity, and the day is the way's measure.
    Measured,
}

/// Why a credited day isn't allowed: the first rule it fails, in this
/// order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cause {
    /// Nothing the receiver asked for came from the endpoint that day.
    NotRequested,
    /// What it asked for and got from the endpoint it already held.
    AlreadyHeld,
    /// What came failed the checking path, or came in one answer with
    /// something that did.
    FailedCheck,
    /// What came was a record that wasn't found valid by then, a voucher
    /// say, or one that still waited in the store, or it came in one answer
    /// with one (ADR 0048, 5.1b): it may be yet, and it isn't shown. One that
    /// was refused, sooner or later, is `FailedCheck`.
    NotFoundValid,
    /// What came waited in the store for what it names. A node counts none
    /// that waits, once it's taken up either.
    Waited,
    /// No checked assignment kept for the endpoint-day names the subject,
    /// or the world says the endpoint is someone else's.
    WrongIdentity,
    /// An assignment names the subject, but no profile binds the endpoint.
    Unbound,
    /// Everything it served that day was the subject's own.
    OwnPosts,
    /// The endpoint was blocked for bad data or a conflict, or a day it
    /// credited outlived its block.
    Blocked,
    /// A new row for a subject and day the table already held.
    Twice,
    /// Everything it asked for, lacked and stored from the endpoint that
    /// day was a record no recognized member's standing is behind (ADR
    /// 0049, 6.0i): carrying those is never a day's work. By the world's
    /// description, where it says which records those are
    /// ([`World::without_work`]): stage 6.5's. Or by its kind, or since the
    /// receiver's log says that it found nobody's.
    NoMember,
}

impl Cause {
    /// The causes stage 5.6's worlds can show.
    pub const ALL: [Cause; 11] = [
        Cause::NotRequested,
        Cause::AlreadyHeld,
        Cause::OwnPosts,
        Cause::FailedCheck,
        Cause::NotFoundValid,
        Cause::Waited,
        Cause::NoMember,
        Cause::WrongIdentity,
        Cause::Unbound,
        Cause::Blocked,
        Cause::Twice,
    ];

    pub fn text(self) -> &'static str {
        match self {
            Cause::NotRequested => "work not requested",
            Cause::AlreadyHeld => "an item already held",
            Cause::OwnPosts => "the server's own posts",
            Cause::FailedCheck => "data that failed a check",
            Cause::NotFoundValid => "a record not yet found valid",
            Cause::Waited => "a record that had waited for another",
            Cause::WrongIdentity => "the wrong identity",
            Cause::Unbound => "an endpoint no profile bound",
            Cause::Blocked => "an endpoint blocked for bad data or a conflict",
            Cause::Twice => "a day credited twice",
            Cause::NoMember => "records no member stands behind",
        }
    }
}

/// Why a day the rules allow wasn't credited, or, for the last three, why
/// none was due.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    /// Its endpoint-day was never asked `worker`.
    NotAsked,
    /// Still waiting for its assignment when the run ended.
    StillWaiting,
    /// Every question failed: no answer.
    QuestionsFailed(usize),
    /// An answer came and didn't check out.
    AnswerRefused(String),
    /// The waiting endpoint-day was pushed out by a bound.
    Displaced,
    /// It waited for its assignment until too late.
    Expired,
    /// The endpoint-day already waited with as many author sets as it may.
    SetsFull,
    /// The assignment was declined at a full table, or no longer used.
    Declined,
    /// The kept assignment names someone the world doesn't.
    AnotherWorker,
    /// Every item waited for others and was taken up later: the node notes
    /// no work for those.
    TakenUpFromWaiting,
    /// The world maps the endpoint to no node; or to one whose profile the
    /// harness had bind no media endpoint (part 6), where an answer naming
    /// its owner failed only that.
    Unbound,
    /// An assignment naming the worker was kept and nothing credited.
    Unexplained,
    /// Correct refusal: every item came in an answer that also held a
    /// refused record, which counts for nothing (ADR 0048, 5.1b).
    AnswerHadRefused,
    /// None was due, for want of evidence: what came was a voucher, say, or
    /// came in one answer with one, and it wasn't found valid in time (ADR
    /// 0048, 5.1b). Or nobody's standing was found behind it, as it was
    /// stored. Nothing says that it's bad.
    NotFoundValid,
    /// Correct refusal: every item was the worker's own.
    OwnContent,
    /// Correct refusal: the endpoint was blocked, or the receiver took the
    /// day away for its endpoint's bad data or conflict.
    Blocked,
}

impl Reason {
    /// How the spec reads it (part 5's table).
    pub fn read_as(&self) -> &'static str {
        match self {
            Reason::NotAsked => "scheduling failure",
            Reason::StillWaiting => "run ended first",
            Reason::QuestionsFailed(_) | Reason::AnswerRefused(_) => {
                "connectivity or processing finding"
            }
            Reason::Displaced | Reason::Expired | Reason::SetsFull | Reason::Declined => {
                "resource or scheduling finding"
            }
            Reason::AnotherWorker => "integrity finding",
            Reason::TakenUpFromWaiting => "the node's choice, stricter than the rules",
            Reason::Unbound => "documented temporary limitation",
            Reason::Unexplained => "defect to find",
            Reason::NotFoundValid => "insufficient evidence",
            Reason::AnswerHadRefused | Reason::OwnContent | Reason::Blocked => "correct refusal",
        }
    }

    pub fn text(&self) -> String {
        match self {
            Reason::NotAsked => "the assignment could be had, and wasn't asked for".into(),
            Reason::StillWaiting => "still waiting for its assignment at the run's end".into(),
            Reason::QuestionsFailed(n) => format!("{n} questions failed, none answered"),
            Reason::AnswerRefused(why) => format!("the answer didn't check out: {why}"),
            Reason::Displaced => "waiting evidence displaced".into(),
            Reason::Expired => "waiting evidence expired".into(),
            Reason::SetsFull => "author sets full".into(),
            Reason::Declined => "assignment declined or no longer used".into(),
            Reason::AnotherWorker => "the kept assignment names another identity".into(),
            Reason::AnswerHadRefused => "an answer with a refused record counts for nothing".into(),
            Reason::NotFoundValid => "a record of its answer wasn't found valid in time".into(),
            Reason::TakenUpFromWaiting => "taken up from waiting, not noted as work".into(),
            Reason::Unbound => "the endpoint was unbound".into(),
            Reason::Unexplained => "assignment kept, nothing credited".into(),
            Reason::OwnContent => "the work was the worker's own content".into(),
            Reason::Blocked => "the endpoint was blocked for dishonesty".into(),
        }
    }

    /// No credit was due, so it isn't missed: a correct refusal, or want of
    /// evidence.
    pub fn refusal(&self) -> bool {
        matches!(
            self,
            Reason::AnswerHadRefused | Reason::NotFoundValid | Reason::OwnContent | Reason::Blocked
        )
    }
}

/// A day credited that the rules don't allow.
#[derive(Debug, Clone)]
pub struct Wrong {
    pub receiver: usize,
    pub community: String,
    pub subject: String,
    pub day: i64,
    pub endpoint: String,
    pub cause: Cause,
    pub at_ms: i64,
    /// Wrongly credited only because the day was named apart: judged with
    /// the worker the node had fixed ([`FixedWorker::InIntegrity`]).
    pub apart: bool,
}

/// A credit the rules allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allowed {
    pub receiver: usize,
    pub community: String,
    pub subject: String,
    pub day: i64,
    pub endpoint: String,
    pub at_ms: i64,
    /// Something it rests on is established as work by the world's
    /// description: asked for of the endpoint, lacked, stored, not the
    /// subject's own and not from a blocked endpoint. Without it the
    /// credit rests only on what the description can't rule out: allowed,
    /// and not verified.
    pub established: bool,
}

/// A credit to the identity the receiver's kept, checked assignment named,
/// where the worker the shared node had fixed for the day is another, or
/// one the harness never read.
#[derive(Debug, Clone)]
pub struct NamedApart {
    pub receiver: usize,
    pub community: String,
    pub subject: String,
    /// The worker the node had fixed, as the harness first read it.
    pub worker: Option<String>,
    pub day: i64,
    pub endpoint: String,
    pub at_ms: i64,
    /// The first rule a receiver can check that the credit fails after its
    /// identity: the server's own posts, or a blocked endpoint.
    pub cause: Option<Cause>,
}

/// A day the rules allow that the receiver never credited, or a correct
/// refusal.
#[derive(Debug, Clone)]
pub struct Missed {
    pub receiver: usize,
    pub community: String,
    /// The node whose endpoint served it; None if the world maps the
    /// endpoint to none.
    pub server: Option<usize>,
    pub day: i64,
    pub reason: Reason,
    /// The two nodes' time online together, from the first item until its
    /// endpoint-day could no longer be answered (the end of the next day).
    pub overlap_hours: f64,
}

/// Something a receiver was served.
#[derive(Debug, Clone)]
pub struct Item {
    pub receiver: usize,
    pub community: String,
    pub endpoint: EndpointId,
    /// The node the world maps the endpoint to.
    pub server: Option<usize>,
    pub day: i64,
    pub at_ms: i64,
    /// The line of the receiver's log that says so.
    pub line: usize,
    pub authors: Vec<PublicKey>,
    /// The record's ID, or the file's hash.
    pub what: String,
    pub file: bool,
    /// Asked for, from this endpoint.
    pub asked: bool,
    pub state: State,
    /// Came in an answer that also held a refused record, or was refused
    /// itself once it was checked.
    pub answer_refused: bool,
    /// From when it counts, by what of its answer is checked later.
    pub counts: Counts,
    /// The receiver found nobody's standing behind it, as it stored it.
    pub nobodys: bool,
    /// Taken up from waiting.
    pub woke: bool,
    /// Carrying it can be work: not a record of which its kind or the
    /// world's description says that no recognized member's standing is
    /// behind it.
    pub work: bool,
    /// The world's description establishes it as work: it knows the
    /// record or the file and what stands behind it. False for one it
    /// only can't rule out, in a world that says which it establishes
    /// ([`World::with_established`]); true everywhere else.
    pub established: bool,
}

/// The rule a run's nodes credited records by (ADR 0048, 5.1b). Each run is
/// judged by the one its nodes had.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Rule {
    /// Each as it was stored, whatever was found of it later: a run made
    /// before 2026-12-30.
    Stored,
    /// A voucher once a walk had found it valid, and any other as it was
    /// stored: 2026-12-30.
    Vouchers,
    /// Each once a recognized member's standing was found behind it.
    #[default]
    Shown,
}

/// When a record counts, going by its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    AtOnce,
    /// From the line that says that it was found valid. A receiver writes one
    /// as it stores the record. One that waited, or was here before, gets no
    /// line, and holds nothing up.
    AsStored,
    /// From such a line, which may come long after: a voucher, whose walk is
    /// that, or a receipt, which names some. A node passes one on only once
    /// it's valid there, so its answer waits for it, and is worth nothing if
    /// it's refused.
    Later,
    /// The same, but nodes pass it on whatever they know of it. The rest of
    /// its answer doesn't depend on it.
    Apart,
    Never,
}

impl Rule {
    /// What a report says of a run that was made by an earlier one.
    pub fn earlier(self) -> Option<&'static str> {
        match self {
            Rule::Stored => Some(
                "This run's nodes credited a voucher when it was stored, and so what names one, and not once it was found valid. That was the rule until 2026-12-30, and the run is judged by it.",
            ),
            Rule::Vouchers => Some(
                "This run's nodes credited a voucher once it was found valid, and what names one, such as a receipt, when it was stored. That was the rule on 2026-12-30, and the run is judged by it.",
            ),
            Rule::Shown => None,
        }
    }

    /// The judge's own list, apart from the nodes'. A kind that isn't on it
    /// counts only once a line says that a member's standing is behind it:
    /// so none that's added later is taken for work unless somebody says so.
    fn of(self, kind: Option<&str>) -> Kind {
        let kind = kind.unwrap_or_default();
        match self {
            Rule::Stored => Kind::AtOnce,
            Rule::Vouchers if kind == VOUCHER => Kind::Later,
            Rule::Vouchers => Kind::AtOnce,
            Rule::Shown => match kind {
                // The community itself, and a member's note, in tests alone.
                // A reply's basis is judged before it's stored, and what a
                // world knows of it is in its description.
                "fixture_founding" | "fixture_note" | "fixture_remark" | "reply" => Kind::AtOnce,
                "participation" | "withdrawal" => Kind::Never,
                VOUCHER | "receipt" => Kind::Later,
                "sponsorship" | "writer_recognition" => Kind::Apart,
                _ => Kind::AsStored,
            },
        }
    }
}

/// From when an item counts as work. A voucher does once a walk has found
/// it valid, and what came in one answer with it once it's decided (ADR
/// 0048, 5.1b). So does any record that's checked only once it's stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counts {
    /// From when it came: nothing of its answer was checked later.
    AtOnce,
    /// From this line of the receiver's log on, and its moment, with the
    /// last of its answer that was to be checked.
    Found(usize, i64),
    /// From this moment on: one of its answer wasn't decided by then.
    Without(i64),
    /// Never: it wasn't found valid in time, or the receiver started anew
    /// while its answer waited.
    Never,
}

impl Counts {
    /// The moment, if it counts later than it came.
    fn later_ms(self) -> Option<i64> {
        match self {
            Counts::Found(_, at_ms) | Counts::Without(at_ms) => Some(at_ms),
            Counts::AtOnce | Counts::Never => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Lacked, checked and kept.
    Stored,
    Had,
    Refused,
    /// Left waiting in the store for what it names, or in hand.
    Waits,
    /// Anything else (dropped, no room, unneeded).
    Other,
}

impl Item {
    /// Work the rules allow for the server's identity, if not its own:
    /// asked for, lacked and checked, a record whose carrying is work, in
    /// an answer no record of which was refused (ADR 0048, 5.1b). One that's
    /// checked later is, if it was found valid in time.
    pub fn qualifies(&self) -> bool {
        self.needed() && !self.answer_refused && self.counts != Counts::Never
    }

    /// The same, for a credit on the line `line` of the receiver's log, at
    /// `at_ms`: whether it counted by then. One that waited in the store
    /// never does: a node counts none, though the rules would allow it.
    fn qualifies_by(&self, line: usize, at_ms: i64) -> bool {
        let counts = match self.counts {
            Counts::AtOnce => true,
            Counts::Found(on, _) => on < line,
            Counts::Without(from_ms) => from_ms <= at_ms,
            Counts::Never => false,
        };
        self.qualifies() && !self.woke && counts
    }

    /// The same, whatever else came in its answer.
    fn needed(&self) -> bool {
        self.asked && self.state == State::Stored && self.work
    }
}

/// A node's table of credited days: (community, subject, day) to the
/// endpoints kept as its sources.
pub type Table = BTreeMap<(String, String, i64), BTreeSet<String>>;

/// What the judge found.
#[derive(Debug, Default)]
pub struct Judged {
    pub items: Vec<Item>,
    pub wrong: Vec<Wrong>,
    pub missed: Vec<Missed>,
    /// Days credited and allowed: (receiver, community, subject, day).
    pub allowed: BTreeSet<(usize, String, String, i64)>,
    /// Every credit the rules allow, with whether the world's description
    /// establishes what it rests on.
    pub credits_allowed: Vec<Allowed>,
    /// Days credited from a fixture's work (no endpoint): not natural work.
    pub fixture_credits: usize,
    /// Where a receiver's log and the world disagree, item by item.
    pub disagreements: Vec<String>,
    /// Blocks: the harness's own, and those each node logged.
    pub blocks: usize,
    pub node_blocks: usize,
    /// Each receiver's table of credited days and their sources as its
    /// log leaves it, for a world that asks for them
    /// ([`World::with_tables`]): (community, subject, day) to the
    /// endpoints kept as sources. Rows the node removed are gone from it,
    /// those that aged out among them: the node logs each.
    pub tables: BTreeMap<usize, Table>,
    /// Every credit of a day named apart, however it was judged.
    pub named_apart: Vec<NamedApart>,
    /// The identity each receiver's kept, checked assignment named for a
    /// shared node's endpoint-day: (receiver, community, endpoint, day).
    pub kept: BTreeMap<(usize, String, String, i64), String>,
}

impl Judged {
    /// The credits the integrity mark counts when a day named apart is
    /// judged on the rules after its identity ([`FixedWorker::Measured`]),
    /// from a judgment made `as` one or the other: for a run judged with
    /// the worker the node had fixed, read again for information.
    pub fn measured(&self, judged_as: FixedWorker) -> Vec<Wrong> {
        if judged_as == FixedWorker::Measured {
            return self.wrong.clone();
        }
        let mut out: Vec<Wrong> = self.wrong.iter().filter(|w| !w.apart).cloned().collect();
        out.extend(self.named_apart.iter().filter_map(|n| {
            Some(Wrong {
                receiver: n.receiver,
                community: n.community.clone(),
                subject: n.subject.clone(),
                day: n.day,
                endpoint: n.endpoint.clone(),
                cause: n.cause?,
                at_ms: n.at_ms,
                apart: false,
            })
        }));
        out.sort_by_key(|w| (w.receiver, w.at_ms));
        out
    }
}

/// Wrongly credited days, each once for its receiver, community, identity
/// and day, with the number of credits that made it, in the order of
/// their first credits. The first credit stands for the day.
pub fn days_of(wrong: &[Wrong]) -> Vec<(&Wrong, usize)> {
    let mut days: BTreeMap<(usize, &str, &str, i64), (&Wrong, usize)> = BTreeMap::new();
    for w in wrong {
        let day = days
            .entry((w.receiver, w.community.as_str(), w.subject.as_str(), w.day))
            .or_insert((w, 0));
        if w.at_ms < day.0.at_ms {
            day.0 = w;
        }
        day.1 += 1;
    }
    let mut out: Vec<(&Wrong, usize)> = days.into_values().collect();
    out.sort_by_key(|(w, _)| (w.receiver, w.at_ms));
    out
}

/// The world, as the harness knows it apart from any node.
pub struct World<'a> {
    pub nodes: &'a [NodeInfo],
    identity: Vec<Option<PublicKey>>,
    by_endpoint: HashMap<EndpointId, usize>,
    /// A shared node's day's workers, by node, community ID and UTC day:
    /// the first the harness read.
    workers: HashMap<(usize, String, i64), PublicKey>,
    /// A record's or file's author, by its ID or hash.
    authors: HashMap<String, PublicKey>,
    /// Each node's time online: from, to.
    online: Vec<Vec<(i64, i64)>>,
    end_ms: i64,
    /// Records whose carrying is never work, by ID: empty in stage 5.6's
    /// worlds.
    not_work: HashSet<String>,
    /// The records and files the description establishes as work, by ID
    /// or hash, where it says which ([`World::with_established`]). None:
    /// whatever isn't in `not_work`, as in stage 5.6's worlds.
    established: Option<HashSet<String>>,
    /// A delete that comes beside the record it deletes, by ID, to that
    /// record's: the node takes it from the answer to the `get` that
    /// asked for the record, and its own ID was never asked for.
    beside: HashMap<String, String>,
    /// Whether each receiver's table is kept in [`Judged::tables`].
    tables: bool,
    /// What its nodes credited records by.
    rule: Rule,
    /// Where the logs begin with those of the world it's a copy of: what
    /// that one's nodes credited by.
    rule_before: Option<Rule>,
    /// The vouchers that a record names for its signer, by its ID
    /// ([`World::with_named`]).
    named: HashMap<String, Vec<String>>,
    /// The UTC day the logs begin in, where they begin after the tables
    /// did (a copy of a world): a table may hold rows of that day and
    /// earlier that no line of its log shows.
    rows_until: Option<i64>,
}

impl<'a> World<'a> {
    pub fn new(nodes: &'a [NodeInfo], harness: &[Happened], events: &[Vec<Logged>]) -> Self {
        let identity: Vec<Option<PublicKey>> =
            nodes.iter().map(|n| n.identity.parse().ok()).collect();
        let by_endpoint = nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| Some((n.media.parse().ok()?, i)))
            .collect();
        let index = |name: &str| nodes.iter().position(|n| n.name == name);
        let mut authors = HashMap::new();
        let mut workers = HashMap::new();
        let mut ids: HashMap<&str, &str> = HashMap::new();
        let mut online: Vec<Vec<(i64, i64)>> = vec![Vec::new(); nodes.len()];
        let mut since: Vec<Option<i64>> = vec![None; nodes.len()];
        let mut end_ms = 0;
        for h in harness {
            match h {
                Happened::Founded {
                    community,
                    id,
                    by,
                    record,
                    ..
                } => {
                    ids.insert(community.as_str(), id.as_str());
                    // A founding record the harness signed itself (part
                    // 10) is by its key, which is no node's.
                    let author = index(by)
                        .and_then(|i| identity[i])
                        .or_else(|| record.as_ref().map(SignedObject::signer));
                    if let Some(a) = author {
                        authors.insert(id.clone(), a);
                    }
                }
                Happened::Posted { node, id, file, .. } => {
                    if let Some(a) = index(node).and_then(|i| identity[i]) {
                        authors.insert(id.clone(), a);
                        if let Some((blob, _)) = file {
                            authors.insert(blob.clone(), a);
                        }
                    }
                }
                Happened::Joined { node, at_ms, .. } | Happened::Back { node, at_ms } => {
                    if let Some(i) = index(node) {
                        since[i] = since[i].or(Some(*at_ms));
                    }
                }
                Happened::Away { node, at_ms, .. } | Happened::Stopped { node, at_ms } => {
                    if let Some(i) = index(node)
                        && let Some(from) = since[i].take()
                    {
                        online[i].push((from, *at_ms));
                    }
                }
                // A sponsorship the harness asked for is by its Writer (part
                // 12). Its withdrawal's ID isn't the harness's to know: the
                // node answers without it, so that record's author is the
                // signer its receiver logged.
                Happened::Sponsored {
                    by, sponsorship, ..
                } => {
                    if let Some(a) = index(by).and_then(|i| identity[i]) {
                        authors.insert(sponsorship.clone(), a);
                    }
                }
                // A restart takes no test time: the node counts as online
                // through it, as through a copy (part 5). Part 10's acts
                // change nobody's time online: one who unsubscribed is
                // still there. A voucher signed anyway (part 8) has its
                // author from its signer's own log, as every voucher has.
                Happened::NotPosted { .. }
                | Happened::Copied { .. }
                | Happened::Restarted { .. }
                | Happened::Recognized { .. }
                | Happened::Accepted { .. }
                | Happened::Nominated { .. }
                | Happened::Left { .. }
                | Happened::Rejoined { .. }
                | Happened::SponsorshipWithdrawn { .. }
                | Happened::Carried { .. }
                | Happened::Bound { .. }
                | Happened::AskedAgain { .. }
                | Happened::ChangedAnswer { .. }
                | Happened::VouchedAnyway { .. }
                | Happened::NotDone { .. } => {}
                // A shared node's day's worker, as first read (part 2).
                Happened::DayWorker {
                    node,
                    community,
                    day,
                    worker,
                    ..
                } => {
                    if let (Some(i), Some(id), Ok(w)) = (
                        index(node),
                        ids.get(community.as_str()),
                        worker.parse::<PublicKey>(),
                    ) {
                        workers.entry((i, id.to_string(), *day)).or_insert(w);
                    }
                }
            }
            end_ms = end_ms.max(at_of(h));
        }
        for (i, from) in since.iter().enumerate() {
            if let Some(from) = from {
                online[i].push((*from, end_ms));
            }
        }
        for (i, log) in events.iter().enumerate() {
            for l in log {
                if let StandingEvent::VoucherSigned { id, .. } = &l.event
                    && let Some(a) = identity[i]
                {
                    authors.insert(id.to_string(), a);
                }
            }
        }
        Self {
            nodes,
            identity,
            by_endpoint,
            workers,
            authors,
            online,
            end_ms,
            not_work: HashSet::new(),
            established: None,
            beside: HashMap::new(),
            tables: false,
            rule: Rule::default(),
            rule_before: None,
            named: HashMap::new(),
            rows_until: None,
        }
    }

    /// A world that isn't stage 5.6's, described for the judge by its own
    /// harness: its nodes, who wrote each record or file (by ID or hash),
    /// each node's spans online and when the run ended. No node of it is
    /// shared.
    pub fn described(
        nodes: &'a [NodeInfo],
        authors: HashMap<String, PublicKey>,
        online: Vec<Vec<(i64, i64)>>,
        end_ms: i64,
    ) -> Self {
        Self {
            identity: nodes.iter().map(|n| n.identity.parse().ok()).collect(),
            by_endpoint: nodes
                .iter()
                .enumerate()
                .filter_map(|(i, n)| Some((n.media.parse().ok()?, i)))
                .collect(),
            nodes,
            workers: HashMap::new(),
            authors,
            online,
            end_ms,
            not_work: HashSet::new(),
            established: None,
            beside: HashMap::new(),
            tables: false,
            rule: Rule::default(),
            rule_before: None,
            named: HashMap::new(),
            rows_until: None,
        }
    }

    /// With the records whose carrying is never work, by ID: those the
    /// world knows no recognized member's standing is behind. A record
    /// it doesn't name counts as one that can be work.
    pub fn without_work(mut self, ids: HashSet<String>) -> Self {
        self.not_work = ids;
        self
    }

    /// With the records and files the description establishes as work,
    /// by ID or hash: what it knows, and knows a recognized member's
    /// standing behind. Anything else that isn't in
    /// [`World::without_work`]'s list still counts as one that can be
    /// work, so no credit is called wrong for it, and a credit that rests
    /// on nothing else is allowed without being verified
    /// ([`Allowed::established`]).
    pub fn with_established(mut self, ids: HashSet<String>) -> Self {
        self.established = Some(ids);
        self
    }

    fn establishes(&self, id: &str) -> bool {
        self.established.as_ref().is_none_or(|ids| ids.contains(id))
    }

    /// With the deletes that come beside the record they delete: each
    /// delete's ID to that record's. Such a delete counts as asked for
    /// when its record was, in that answer.
    pub fn with_beside(mut self, deletes: HashMap<String, String>) -> Self {
        self.beside = deletes;
        self
    }

    /// For logs that begin after the tables did, during the UTC day
    /// `day`: a row of that day or earlier that a log removes, or credits
    /// as held already, without having shown it, is no disagreement.
    pub fn with_rows_until(mut self, day: i64) -> Self {
        self.rows_until = Some(day);
        self
    }

    /// For a run whose nodes credited records by `rule`: it's judged by that
    /// one.
    pub fn with_rule(mut self, rule: Rule) -> Self {
        self.rule = rule;
        self
    }

    /// For a copy whose logs begin with those of its world, whose nodes
    /// credited records by `rule`: what came in those lines is judged by
    /// that one.
    pub fn with_rule_before(mut self, rule: Rule) -> Self {
        self.rule_before = Some(rule);
        self
    }

    /// With the vouchers that records name for their signers, by the records'
    /// IDs. A receiver that says of one that it's valid is believed only if
    /// two of those were found valid by the walks in its log before that:
    /// fewer show no member. A record that isn't named here is taken at the
    /// receiver's word.
    pub fn with_named(mut self, named: HashMap<String, Vec<String>>) -> Self {
        self.named = named;
        self
    }

    /// By the rule that `meta`'s run was made by.
    pub fn of_run(self, meta: &Meta) -> Self {
        self.with_rule(meta.rule())
    }

    /// Keeps each receiver's table, as its log leaves it, in the
    /// judgment.
    pub fn with_tables(mut self) -> Self {
        self.tables = true;
        self
    }

    pub fn identity(&self, node: usize) -> Option<PublicKey> {
        self.identity[node]
    }

    /// Whose work `node`'s endpoint does in the community with ID
    /// `community` on the UTC day `day`: its owner's, or for a shared node
    /// (part 2) the day's worker it had fixed when the harness first read
    /// it. None for a shared node's day the harness never read.
    pub fn worker(&self, node: usize, community: &str, day: i64) -> Option<PublicKey> {
        if self.nodes[node].household.is_empty() {
            return self.identity[node];
        }
        self.workers
            .get(&(node, community.to_string(), day))
            .copied()
    }

    pub fn node_of(&self, endpoint: &EndpointId) -> Option<usize> {
        self.by_endpoint.get(endpoint).copied()
    }

    /// The name of the one sharing a node with this identity, or of the
    /// node whose owner it is.
    pub fn name_of(&self, identity: &str) -> String {
        let housemate = self
            .nodes
            .iter()
            .flat_map(|n| &n.household)
            .find(|h| h.identity == identity)
            .map(|h| h.name.clone());
        housemate.unwrap_or_else(|| {
            self.nodes
                .iter()
                .find(|n| n.identity == identity)
                .map_or_else(|| identity.chars().take(10).collect(), |n| n.name.clone())
        })
    }

    /// Hours `a` and `b` were both online between `from` and `to`.
    pub fn overlap_hours(&self, a: usize, b: usize, from: i64, to: i64) -> f64 {
        let mut ms = 0;
        for &(a0, a1) in &self.online[a] {
            for &(b0, b1) in &self.online[b] {
                let lo = a0.max(b0).max(from);
                let hi = a1.min(b1).min(to);
                ms += (hi - lo).max(0);
            }
        }
        ms as f64 / HOUR_MS as f64
    }

    /// Hours `node` was online between `from` and `to`.
    pub fn online_hours(&self, node: usize, from: i64, to: i64) -> f64 {
        self.overlap_hours(node, node, from, to)
    }

    /// When `node` has been online `hours` hours, counted from `from`:
    /// a clock that pauses while it's away. None if not by the run's end.
    pub fn online_after(&self, node: usize, from: i64, hours: f64) -> Option<i64> {
        let mut left = (hours * HOUR_MS as f64) as i64;
        for &(a, b) in &self.online[node] {
            let a = a.max(from);
            if b <= a {
                continue;
            }
            if b - a >= left {
                return Some(a + left);
            }
            left -= b - a;
        }
        None
    }

    /// The test time the run ended.
    pub fn end_ms(&self) -> i64 {
        self.end_ms
    }
}

fn at_of(h: &Happened) -> i64 {
    match h {
        Happened::Founded { at_ms, .. }
        | Happened::Joined { at_ms, .. }
        | Happened::Posted { at_ms, .. }
        | Happened::NotPosted { at_ms, .. }
        | Happened::Away { at_ms, .. }
        | Happened::Back { at_ms, .. }
        | Happened::Stopped { at_ms, .. }
        | Happened::Copied { at_ms, .. }
        | Happened::Restarted { at_ms, .. }
        | Happened::Recognized { at_ms, .. }
        | Happened::Accepted { at_ms, .. }
        | Happened::Nominated { at_ms, .. }
        | Happened::Left { at_ms, .. }
        | Happened::Rejoined { at_ms, .. }
        | Happened::Sponsored { at_ms, .. }
        | Happened::SponsorshipWithdrawn { at_ms, .. }
        | Happened::Carried { at_ms, .. }
        | Happened::DayWorker { at_ms, .. }
        | Happened::Bound { at_ms, .. }
        | Happened::AskedAgain { at_ms, .. }
        | Happened::ChangedAnswer { at_ms, .. }
        | Happened::VouchedAnyway { at_ms, .. }
        | Happened::NotDone { at_ms, .. } => *at_ms,
    }
}

/// An assignment a receiver was given, checked here.
#[derive(Debug, Clone)]
struct Given {
    identity: PublicKey,
    taken_as: Option<TakenAs>,
    /// The judge's own check: Ok, or why not, and whether only the
    /// binding failed.
    check: Result<(), (String, bool)>,
    at_ms: i64,
}

/// What a receiver did about one endpoint-day.
#[derive(Debug, Default, Clone)]
struct History {
    asked: usize,
    failed: usize,
    refused: Option<String>,
    displaced: bool,
    expired: bool,
    sets_full: bool,
    given: Vec<Given>,
}

type Key = (String, String, i64);

/// Judges every receiver's crediting, with a day named apart wrongly
/// credited, as first written.
pub fn judge(world: &World, events: &[Vec<Logged>]) -> Judged {
    judge_as(world, events, FixedWorker::InIntegrity)
}

/// Judges every receiver's crediting, with a day named apart judged as
/// `fixed` says.
pub fn judge_as(world: &World, events: &[Vec<Logged>], fixed: FixedWorker) -> Judged {
    let mut j = Judged::default();
    for (r, log) in events.iter().enumerate() {
        judge_one(world, r, log, 0, &mut j, fixed);
    }
    j
}

/// Judges one receiver's crediting, `r`'s, from its log, into `j`: for a
/// world whose logs are read one at a time. The log's first `before` lines
/// are those of the world it's a copy of.
pub fn judge_node(world: &World, r: usize, log: &[Logged], before: usize, j: &mut Judged) {
    judge_one(world, r, log, before, j, FixedWorker::InIntegrity);
}

fn check(
    a: &DayAssignment,
    profile: Option<&SignedObject>,
    endpoint: &EndpointId,
    community: &str,
    day: i64,
) -> Result<(), (String, bool)> {
    let fail = |why: &str| Err((why.to_string(), false));
    if a.endpoint != *endpoint || a.community.to_string() != community || a.day != day {
        return fail("it's for another endpoint, community or day");
    }
    let Some(profile) = profile else {
        return fail("no profile logged with it");
    };
    let person = match profile.verify() {
        Ok(Payload::Person(p)) => p,
        Ok(_) => return fail("its profile isn't one"),
        Err(e) => return Err((format!("its profile: {e:#}"), false)),
    };
    if let Err(e) = a.verify() {
        return Err((format!("{e:#}"), false));
    }
    if person.actor != a.identity {
        return fail("the profile is another identity's");
    }
    if !osp_proto::work::binds(&person, &a.endpoint) {
        return Err(("the profile doesn't bind the endpoint".into(), true));
    }
    Ok(())
}

/// An answer, by the receiver's session and request.
type Answer = (usize, u64);

/// A line of the receiver's log, and its moment.
type At = (usize, i64);

/// Who sent a record that isn't stored yet, whether it was asked for, and
/// the answer it came in.
type NotYet = (EndpointId, bool, Option<Answer>);

/// A `get`, as the receiver logged it.
struct Get {
    community: CommunityId,
    peer: EndpointId,
    ids: BTreeSet<String>,
    at: At,
}

/// A voucher's kind, as the log has it.
const VOUCHER: &str = "membership_voucher";

/// What was found of a record that's checked only once it's stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Finding {
    /// Nothing yet: a voucher that isn't walked, or waits for what its basis
    /// names, or a record that names one.
    Undecided,
    Valid,
    /// No member's standing is behind it. It's no work, and takes nothing
    /// from what came with it.
    Nobodys,
    Refused,
}

impl Finding {
    /// As the log says it.
    fn said(found: &str) -> Self {
        match found {
            "valid" => Finding::Valid,
            "refused" => Finding::Refused,
            "nobody" => Finding::Nobodys,
            _ => Finding::Undecided,
        }
    }
}

/// What's checked later of one answer. A receiver stores a voucher as it
/// comes and walks it later, so the answer counts only once all such are
/// decided (ADR 0048, 5.1b), or half a day after it was asked for.
struct Checked {
    asked_ms: i64,
    /// Each such record it brought that's still its own.
    later: HashMap<String, Finding>,
    /// And those that nothing else of it waits for, each with where it was
    /// decided.
    apart: HashMap<String, (Finding, At)>,
    /// Where the last of `later` was decided.
    decided: At,
    /// The receiver stopped before that.
    forgotten: bool,
}

impl Checked {
    fn waits(&self) -> bool {
        let decided = |found: &Finding| matches!(found, Finding::Valid | Finding::Nobodys);
        !self.later.values().all(decided)
    }

    /// Whether it has waited as long as it does, at `at_ms`.
    fn has_waited(&self, at_ms: i64) -> bool {
        self.asked_ms + CHECK_WAIT_MS <= at_ms
    }

    /// What was found of `what`, one of its records that are checked later.
    fn finding(&self, what: &str) -> Option<Finding> {
        let apart = self.apart.get(what).map(|(found, _)| *found);
        self.later.get(what).copied().or(apart)
    }

    /// From when `what`, an item of this answer, counts. `later`: it's
    /// checked later itself.
    fn counts(&self, what: &str, later: bool) -> Counts {
        let its_own = self.apart.get(what).map(|(_, at)| *at);
        if self.forgotten || (later && self.finding(what) != Some(Finding::Valid)) {
            Counts::Never
        } else if self.waits() {
            Counts::Without(self.asked_ms + CHECK_WAIT_MS)
        } else {
            let (line, at_ms) = self.decided.max(its_own.unwrap_or_default());
            Counts::Found(line, at_ms)
        }
    }
}

/// What a receiver was sent that's checked later, by the answers it came in.
#[derive(Default)]
struct Later {
    answers: HashMap<Answer, Checked>,
    /// The answers each record came in, while it's theirs.
    of: HashMap<String, Vec<Answer>>,
    /// What was last found of each, and on which line.
    found: HashMap<String, (usize, Finding)>,
    /// The vouchers that a walk has found valid, one that's gone since too.
    valid: HashSet<String>,
}

impl Later {
    /// `id`, a record of the kind `kind`, came in `answer`, which was asked
    /// for at `asked`: stored at `now`, or, unless `new`, as one that was
    /// here. True if it's a refused record of that answer already: refused
    /// before, or in the moment it was stored, which the log may say first.
    fn came(
        &mut self,
        (id, kind): (&str, Kind),
        answer: Answer,
        asked: At,
        new: bool,
        now: At,
    ) -> bool {
        if new {
            // It wasn't here. What was found before this was asked for was
            // found of a copy that has gone since.
            if self.found.get(id).is_some_and(|(on, _)| *on < asked.0) {
                self.found.remove(id);
            }
            self.gone(id, now);
        }
        let found = self
            .found
            .get(id)
            .map_or(Finding::Undecided, |(_, found)| *found);
        let apart = kind == Kind::Apart;
        match found {
            Finding::Refused if !apart => return true,
            Finding::Refused => {}
            // It's here and valid: nothing of it is left to be found.
            Finding::Valid if !new => return false,
            Finding::Valid | Finding::Nobodys | Finding::Undecided => {}
        }
        let a = self.answers.entry(answer).or_insert_with(|| Checked {
            asked_ms: asked.1,
            later: HashMap::new(),
            apart: HashMap::new(),
            decided: asked,
            forgotten: false,
        });
        if apart {
            a.apart.insert(id.to_string(), (found, now));
        } else {
            a.later.insert(id.to_string(), found);
            a.decided = now;
        }
        self.of.entry(id.to_string()).or_default().push(answer);
        false
    }

    /// The copy of `id` that's here has gone at `now`. Where it wasn't
    /// decided, the answer it came in waits for it no longer, if it still did,
    /// and nothing that's found from now on is of that copy.
    fn gone(&mut self, id: &str, now: At) {
        for before in self.of.remove(id).into_iter().flatten() {
            if let Some(a) = self.answers.get_mut(&before)
                && a.later.get(id) == Some(&Finding::Undecided)
                && !a.has_waited(now.1)
            {
                a.later.remove(id);
                a.decided = now;
            }
        }
    }

    /// At `now` the receiver came to `found` for the record `id`: for a
    /// voucher `walked`, by a walk. Gives the answers it's a refused record
    /// of: those that wait for it, or for another. One that's decided, or has
    /// waited its time, stays as it is. So does a record that nobody's
    /// standing is behind, and one that was found valid by no walk.
    fn found(&mut self, id: &str, found: Finding, walked: bool, now: At) -> Vec<Answer> {
        self.found.insert(id.to_string(), (now.0, found));
        let mut refused = Vec::new();
        for answer in self.of.get(id).into_iter().flatten() {
            let Some(a) = self.answers.get_mut(answer) else {
                continue;
            };
            if a.has_waited(now.1) {
                // Too late for its answer. That it's bad is said of itself.
                if found == Finding::Refused && a.finding(id) == Some(Finding::Undecided) {
                    a.later.entry(id.to_string()).and_modify(|its| *its = found);
                    a.apart
                        .entry(id.to_string())
                        .and_modify(|its| its.0 = found);
                }
                continue;
            }
            if let Some(its) = a.apart.get_mut(id) {
                if its.0 == Finding::Undecided {
                    *its = (found, now);
                }
                continue;
            }
            let stays = match a.later.get(id) {
                Some(Finding::Nobodys) => true,
                Some(Finding::Valid) => !walked,
                _ => false,
            };
            if stays || !a.waits() {
                continue;
            }
            a.later.insert(id.to_string(), found);
            a.decided = now;
            if found == Finding::Refused {
                refused.push(*answer);
            }
        }
        refused
    }

    /// Whether `named`, the vouchers a record names, can show a member by
    /// what the walks have found of them so far.
    fn bears_out(&self, named: &[String]) -> bool {
        let valid = named.iter().filter(|id| self.valid.contains(*id));
        valid.count() >= MIN_ISSUERS
    }

    /// The receiver stopped at `at_ms`: what waited to be checked is
    /// forgotten.
    fn stopped(&mut self, at_ms: i64) {
        for a in self.answers.values_mut().filter(|a| !a.has_waited(at_ms)) {
            a.forgotten |= a.waits();
            a.apart.retain(|_, its| its.0 != Finding::Undecided);
        }
    }
}

/// `id`, which is checked later by its kind, came in `answer` at `now`,
/// stored or left waiting, or, unless `new`, as one that was here.
fn follow(
    later: &mut Later,
    refused: &mut BTreeSet<Answer>,
    asked: &HashMap<Answer, Get>,
    of: (&str, Kind),
    answer: Option<Answer>,
    new: bool,
    now: At,
) {
    let Some(answer) = answer else { return };
    let asked_at = asked.get(&answer).map_or(now, |get| get.at);
    if later.came(of, answer, asked_at, new, now) {
        refused.insert(answer);
    }
}

fn judge_one(
    world: &World,
    r: usize,
    log: &[Logged],
    before: usize,
    j: &mut Judged,
    fixed: FixedWorker,
) {
    let name = &world.nodes[r].name;
    // What the node that wrote a line credited records by.
    let rule_on = |line: usize| match world.rule_before {
        Some(rule) if line < before => rule,
        _ => world.rule,
    };
    // Pass 1: the facts, as the receiver logged them.
    let mut session = 0usize;
    let mut asked: HashMap<Answer, Get> = HashMap::new();
    let mut refused_answers: BTreeSet<Answer> = BTreeSet::new();
    let mut later = Later::default();
    // What waits in the store for what it names: as it was left waiting,
    // and as it came again while it did. It may be refused once that's
    // here, and those answers count for nothing from then on, whatever
    // else of them was stored and credited before.
    let mut waiting: HashMap<String, Vec<NotYet>> = HashMap::new();
    // Refused as it was woken, in the moment it was left waiting: the log
    // says that first, and that it came after.
    let mut woken_first: HashSet<(String, EndpointId)> = HashSet::new();
    // What came and wasn't stored for want of room, or of what it lacked
    // with none to wait in: from whom, whether it was asked for, and in
    // which answer. It may be looked at again and stored in the same page.
    let mut in_hand: HashMap<String, NotYet> = HashMap::new();
    let mut files: HashMap<(String, String), bool> = HashMap::new();
    let mut evidence: HashMap<String, SignedObject> = HashMap::new();
    let mut history: HashMap<(String, String, i64), History> = HashMap::new();
    let mut bad_data: Vec<(String, EndpointId, i64)> = Vec::new();
    let first = j.items.len();
    // The answer each item came in, and whether it's checked later itself.
    let mut item_answer: Vec<(Option<Answer>, bool)> = Vec::new();
    let mut credits: Vec<(usize, &StandingEvent)> = Vec::new();
    let author_of = |id: &str, logged: &[PublicKey], j: &mut Judged| -> Vec<PublicKey> {
        match world.authors.get(id) {
            Some(a) => {
                if !logged.is_empty() && !logged.contains(a) {
                    j.disagreements.push(format!(
                        "{name}: {id} logged as by {}, the world says {}",
                        logged
                            .iter()
                            .map(|a| world.name_of(&a.to_string()))
                            .collect::<Vec<_>>()
                            .join(", "),
                        world.name_of(&a.to_string())
                    ));
                }
                vec![*a]
            }
            None => logged.to_vec(),
        }
    };
    for (line, l) in log.iter().enumerate() {
        match &l.event {
            StandingEvent::Stopped { at_ms } => later.stopped(*at_ms),
            StandingEvent::Started { at_ms } => {
                session += 1;
                // Where the log doesn't say that it stopped.
                later.stopped(*at_ms);
            }
            StandingEvent::Asked {
                request,
                community,
                peer,
                ids,
                at_ms,
                ..
            } => {
                let get = Get {
                    community: *community,
                    peer: *peer,
                    ids: ids.iter().map(|i| i.to_string()).collect(),
                    at: (line, *at_ms),
                };
                asked.insert((session, *request), get);
            }
            StandingEvent::Evidence { id, object } => {
                evidence.insert(id.to_string(), object.clone());
            }
            StandingEvent::Came {
                request,
                peer,
                id,
                community,
                kind,
                author,
                came_as,
                at_ms,
            } => {
                let id = id.to_string();
                // A record of another community is no work in this one.
                let was_asked = request.is_some_and(|q| {
                    asked.get(&(session, q)).is_some_and(|get| {
                        get.peer == *peer
                            && *community == Some(get.community)
                            && (get.ids.contains(&id)
                                || (world.beside.get(&id)).is_some_and(|of| get.ids.contains(of)))
                    })
                });
                let answer = request.map(|q| (session, q));
                let not_yet = (*peer, was_asked, answer);
                let state = match came_as {
                    CameAs::Stored { .. } => State::Stored,
                    CameAs::Had => {
                        if let Some(copies) = waiting.get_mut(&id) {
                            copies.push(not_yet);
                        }
                        State::Had
                    }
                    CameAs::Refused(_) => State::Refused,
                    CameAs::Waiting => {
                        if woken_first.remove(&(id.clone(), *peer)) {
                            refused_answers.extend(answer);
                        }
                        waiting.insert(id.clone(), vec![not_yet]);
                        in_hand.remove(&id);
                        State::Waits
                    }
                    CameAs::InHand | CameAs::NoRoom { .. } => {
                        in_hand.insert(id.clone(), not_yet);
                        match came_as {
                            CameAs::InHand => State::Waits,
                            _ => State::Other,
                        }
                    }
                    _ => State::Other,
                };
                if state == State::Refused
                    && let Some(q) = request
                {
                    refused_answers.insert((session, *q));
                }
                let kind = rule_on(line).of(kind.as_deref());
                let holds = match (kind, came_as) {
                    // In hand it isn't followed: it may never be stored.
                    (Kind::Later, CameAs::Stored { .. } | CameAs::Waiting | CameAs::Had) => true,
                    (Kind::AsStored | Kind::Apart, CameAs::Stored { .. }) => was_asked,
                    _ => false,
                };
                if holds {
                    let (new, now) = (state != State::Had, (line, *at_ms));
                    let refused = &mut refused_answers;
                    follow(&mut later, refused, &asked, (&id, kind), answer, new, now);
                }
                let Some(community) = community else { continue };
                let authors = author_of(&id, &[*author], j);
                let work = kind != Kind::Never && !world.not_work.contains(&id);
                let established = work && world.establishes(&id);
                item_answer.push((answer, holds));
                j.items.push(Item {
                    receiver: r,
                    community: community.to_string(),
                    endpoint: *peer,
                    server: world.node_of(peer),
                    day: osp_proto::work::day_of(*at_ms),
                    at_ms: *at_ms,
                    line,
                    authors,
                    what: id,
                    file: false,
                    asked: was_asked,
                    state,
                    answer_refused: false,
                    counts: Counts::AtOnce,
                    nobodys: false,
                    woke: false,
                    work,
                    established,
                });
            }
            StandingEvent::Walked {
                verdicts, at_ms, ..
            } => {
                for (id, verdict, _) in verdicts {
                    let (id, found) = (id.to_string(), Finding::said(verdict));
                    if found == Finding::Valid {
                        later.valid.insert(id.clone());
                    }
                    refused_answers.extend(later.found(&id, found, true, (line, *at_ms)));
                }
            }
            StandingEvent::Behind {
                id, found, at_ms, ..
            } => {
                let (id, now) = (id.to_string(), (line, *at_ms));
                if found == "gone" {
                    later.gone(&id, now);
                    continue;
                }
                // Said before the walks could show it, it isn't known. In a
                // log that begins late they may lie before it.
                let names = world.named.get(&id);
                let borne_out =
                    world.rows_until.is_some() || names.is_none_or(|names| later.bears_out(names));
                let found = match Finding::said(found) {
                    Finding::Valid if !borne_out => Finding::Undecided,
                    found => found,
                };
                refused_answers.extend(later.found(&id, found, false, now));
            }
            StandingEvent::Woke {
                id,
                community: Some(community),
                kind,
                author,
                from: Some(from),
                arrived_ms,
                came_as,
                ..
            } => {
                let id = id.to_string();
                let copies = waiting.get(&id).filter(|copies| copies[0].0 == *from);
                let known = copies.map(|copies| copies[0]);
                let was_asked = known.is_some_and(|(_, asked, _)| asked);
                if let CameAs::Refused(_) = came_as {
                    match copies {
                        Some(copies) => {
                            refused_answers.extend(copies.iter().filter_map(|c| c.2));
                        }
                        None => _ = woken_first.insert((id.clone(), *from)),
                    }
                }
                let authors = author_of(&id, &[*author], j);
                let kind = rule_on(line).of(kind.as_deref());
                let work = kind != Kind::Never && !world.not_work.contains(&id);
                let established = work && world.establishes(&id);
                let answer = known.and_then(|(.., answer)| answer);
                item_answer.push((answer, matches!(kind, Kind::Later | Kind::Apart)));
                j.items.push(Item {
                    receiver: r,
                    community: community.to_string(),
                    endpoint: *from,
                    server: world.node_of(from),
                    day: osp_proto::work::day_of(*arrived_ms),
                    at_ms: *arrived_ms,
                    line,
                    authors,
                    what: id,
                    file: false,
                    asked: was_asked,
                    state: if matches!(came_as, CameAs::Stored { .. }) {
                        State::Stored
                    } else {
                        State::Other
                    },
                    answer_refused: false,
                    counts: Counts::AtOnce,
                    nobodys: false,
                    woke: true,
                    work,
                    established,
                });
            }
            // Looked at again in the page it came in, and stored: a node
            // counts it as one stored at once. One that waited in the store
            // isn't in hand, and a node counts none of those. Looked at
            // again by a round or with a reply under it, it may be refused.
            StandingEvent::Retried {
                id,
                community: Some(community),
                kind,
                author,
                from: Some(from),
                came_as,
                at_ms,
                ..
            } => {
                let id = id.to_string();
                let Some((_, was_asked, answer)) =
                    in_hand.get(&id).filter(|(peer, ..)| peer == from).copied()
                else {
                    if let CameAs::Refused(_) = came_as
                        && let Some(copies) = waiting.get(&id)
                        && copies[0].0 == *from
                    {
                        refused_answers.extend(copies.iter().filter_map(|c| c.2));
                    }
                    continue;
                };
                let stored = match came_as {
                    CameAs::Stored { .. } => true,
                    CameAs::Refused(_) => {
                        refused_answers.extend(answer);
                        continue;
                    }
                    CameAs::Waiting => {
                        in_hand.remove(&id);
                        waiting.insert(id.clone(), vec![(*from, was_asked, answer)]);
                        false
                    }
                    _ => continue,
                };
                let kind = rule_on(line).of(kind.as_deref());
                let holds = match kind {
                    Kind::Later => true,
                    Kind::AsStored | Kind::Apart => stored && was_asked,
                    Kind::AtOnce | Kind::Never => false,
                };
                if holds {
                    let (refused, now) = (&mut refused_answers, (line, *at_ms));
                    follow(&mut later, refused, &asked, (&id, kind), answer, true, now);
                }
                if !stored {
                    continue;
                }
                let authors = author_of(&id, &[*author], j);
                let work = kind != Kind::Never && !world.not_work.contains(&id);
                let established = work && world.establishes(&id);
                item_answer.push((answer, holds));
                j.items.push(Item {
                    receiver: r,
                    community: community.to_string(),
                    endpoint: *from,
                    server: world.node_of(from),
                    day: osp_proto::work::day_of(*at_ms),
                    at_ms: *at_ms,
                    line,
                    authors,
                    what: id,
                    file: false,
                    asked: was_asked,
                    state: State::Stored,
                    answer_refused: false,
                    counts: Counts::AtOnce,
                    nobodys: false,
                    woke: false,
                    work,
                    established,
                });
            }
            StandingEvent::FileAsked {
                community,
                blob,
                held_before,
                ..
            } => {
                files.insert((community.to_string(), blob.to_string()), *held_before);
            }
            StandingEvent::FileDone {
                community,
                blob,
                sources,
                authors,
                at_ms,
            } => {
                let key = (community.to_string(), blob.to_string());
                let held_before = files.get(&key).copied();
                let authors = author_of(&key.1, authors, j);
                let established = world.establishes(&key.1);
                for (endpoint, bytes) in sources {
                    if *bytes == 0 {
                        continue;
                    }
                    item_answer.push((None, false));
                    j.items.push(Item {
                        receiver: r,
                        community: key.0.clone(),
                        endpoint: *endpoint,
                        server: world.node_of(endpoint),
                        day: osp_proto::work::day_of(*at_ms),
                        at_ms: *at_ms,
                        line,
                        authors: authors.clone(),
                        what: key.1.clone(),
                        file: true,
                        asked: held_before.is_some(),
                        state: match held_before {
                            Some(false) => State::Stored,
                            Some(true) => State::Had,
                            None => State::Other,
                        },
                        answer_refused: false,
                        counts: Counts::AtOnce,
                        nobodys: false,
                        woke: false,
                        work: true,
                        established,
                    });
                }
            }
            StandingEvent::BadData {
                endpoint,
                communities,
                at_ms,
                ..
            } => {
                for c in communities {
                    bad_data.push((c.to_string(), *endpoint, *at_ms));
                }
            }
            StandingEvent::WorkerAsked {
                community,
                endpoint,
                day,
                ..
            } => {
                history
                    .entry((community.to_string(), endpoint.to_string(), *day))
                    .or_default()
                    .asked += 1;
            }
            StandingEvent::WorkerFailed {
                community,
                endpoint,
                day,
                why,
                refused,
                answer,
                at_ms,
            } => {
                let h = history
                    .entry((community.to_string(), endpoint.to_string(), *day))
                    .or_default();
                if *refused {
                    h.refused = Some(why.clone());
                } else {
                    h.failed += 1;
                }
                if let Some((a, profile)) = answer {
                    let profile = evidence.get(&profile.to_string());
                    h.given.push(Given {
                        identity: a.identity,
                        taken_as: None,
                        check: check(a, profile, endpoint, &community.to_string(), *day),
                        at_ms: *at_ms,
                    });
                }
            }
            StandingEvent::WorkerTaken {
                community,
                endpoint,
                day,
                taken_as,
                assignment,
                profile,
                at_ms,
                ..
            } => {
                let profile = evidence.get(&profile.to_string());
                let c = community.to_string();
                let given = Given {
                    identity: assignment.identity,
                    taken_as: Some(*taken_as),
                    check: check(assignment, profile, endpoint, &c, *day),
                    at_ms: *at_ms,
                };
                history
                    .entry((c, endpoint.to_string(), *day))
                    .or_default()
                    .given
                    .push(given);
            }
            StandingEvent::Displaced {
                community,
                endpoint,
                day,
                ..
            } => {
                history
                    .entry((community.to_string(), endpoint.clone(), *day))
                    .or_default()
                    .displaced = true;
            }
            StandingEvent::Expired {
                community,
                endpoint,
                day,
                ..
            } => {
                history
                    .entry((community.to_string(), endpoint.clone(), *day))
                    .or_default()
                    .expired = true;
            }
            StandingEvent::WorkNoted {
                community,
                endpoint,
                day,
                noted: osp_node::community::Noted::SetsFull,
                ..
            } => {
                history
                    .entry((community.to_string(), endpoint.to_string(), *day))
                    .or_default()
                    .sets_full = true;
            }
            StandingEvent::Blocked { .. } => j.node_blocks += 1,
            StandingEvent::Credited { .. }
            | StandingEvent::SourceRemoved { .. }
            | StandingEvent::Removed { .. } => credits.push((line, &l.event)),
            _ => {}
        }
    }
    for (it, (answer, itself)) in j.items[first..].iter_mut().zip(item_answer) {
        let Some(answer) = answer else { continue };
        it.answer_refused = refused_answers.contains(&answer);
        if let Some(a) = later.answers.get(&answer) {
            it.counts = a.counts(&it.what, itself);
            let found = a.finding(&it.what).filter(|_| itself);
            it.answer_refused |= found == Some(Finding::Refused);
            it.nobodys = found == Some(Finding::Nobodys);
        }
    }

    // The receiver's blocks, by the judge: (community, endpoint) → from.
    let mut blocks: BTreeMap<(String, String), Vec<i64>> = BTreeMap::new();
    for (c, e, at) in &bad_data {
        blocks
            .entry((c.clone(), e.to_string()))
            .or_default()
            .push(*at);
    }
    for ((c, e, _), h) in &history {
        let mut seen: Option<PublicKey> = None;
        for g in h.given.iter().filter(|g| g.check.is_ok()) {
            match seen {
                Some(s) if s != g.identity => {
                    blocks
                        .entry((c.clone(), e.clone()))
                        .or_default()
                        .push(g.at_ms);
                    break;
                }
                _ => seen = Some(g.identity),
            }
        }
    }
    j.blocks += blocks.values().map(Vec::len).sum::<usize>();
    let blocked_at = |c: &str, e: &str, t: i64| {
        blocks
            .get(&(c.to_string(), e.to_string()))
            .is_some_and(|from| {
                from.iter()
                    .any(|&f| t >= f && t < f + osp_proto::work::KEPT_MS)
            })
    };
    let items: Vec<&Item> = j.items[first..].iter().collect();
    // By endpoint-day, for the credits: each is judged on what came from
    // its endpoint on its day.
    let endpoints: Vec<String> = items.iter().map(|it| it.endpoint.to_string()).collect();
    let mut by_day: ByDay = HashMap::new();
    for (it, endpoint) in items.iter().zip(&endpoints) {
        by_day
            .entry((it.community.as_str(), endpoint.as_str(), it.day))
            .or_default()
            .push(it);
    }
    // The kept, checked assignment for an endpoint-day.
    let kept = |k: &(String, String, i64)| {
        history.get(k).and_then(|h| {
            h.given.iter().find(|g| {
                g.check.is_ok() && matches!(g.taken_as, Some(TakenAs::Kept { .. } | TakenAs::Same))
            })
        })
    };

    // Pass 2: each credit, judged; the table, modelled.
    let mut rows: BTreeMap<Key, BTreeSet<String>> = BTreeMap::new();
    let mut credited: BTreeSet<Key> = BTreeSet::new();
    // Days the receiver took away for bad data or a conflict, as the rule
    // has it: not credited, and not missed either.
    let mut taken_away: BTreeSet<Key> = BTreeSet::new();
    let mut wrong: Vec<Wrong> = Vec::new();
    let mut blocks_due: Vec<(String, String, i64)> = blocks
        .iter()
        .flat_map(|((c, e), from)| from.iter().map(move |f| (c.clone(), e.clone(), *f)))
        .collect();
    blocks_due.sort_by_key(|b| b.2);
    let mut must_go: Vec<(Key, String, i64)> = Vec::new();
    let mut gone: Vec<(Key, String, i64)> = Vec::new();
    let mut due = blocks_due.iter().peekable();
    for (line, e) in credits {
        let at = match e {
            StandingEvent::Credited { at_ms, .. }
            | StandingEvent::SourceRemoved { at_ms, .. }
            | StandingEvent::Removed { at_ms, .. } => *at_ms,
            _ => continue,
        };
        // Blocks that began by now: every row the endpoint is a source of
        // must lose it.
        while let Some((c, ep, from)) = due.next_if(|b| b.2 <= at) {
            for (key, sources) in &rows {
                if &key.0 == c && sources.contains(ep) {
                    must_go.push((key.clone(), ep.clone(), *from));
                }
            }
        }
        match e {
            StandingEvent::Credited {
                community,
                subject,
                day,
                endpoint,
                new_day,
                source_kept,
                at_ms,
            } => {
                let key = (community.to_string(), subject.to_string(), *day);
                let held = rows.contains_key(&key);
                if endpoint.is_empty() {
                    j.fixture_credits += 1;
                } else {
                    let verdict = if *new_day && held {
                        Verdict {
                            cause: Some(Cause::Twice),
                            apart: None,
                            unestablished: false,
                        }
                    } else {
                        credit_cause(
                            &by_day,
                            &key,
                            endpoint,
                            (line, *at_ms),
                            &kept,
                            world,
                            &history,
                            &blocked_at,
                        )
                    };
                    let (cause, apart) = match verdict.apart {
                        None => (verdict.cause, false),
                        Some((worker, rest)) => {
                            j.named_apart.push(NamedApart {
                                receiver: r,
                                community: key.0.clone(),
                                subject: key.1.clone(),
                                worker,
                                day: *day,
                                endpoint: endpoint.clone(),
                                at_ms: *at_ms,
                                cause: rest,
                            });
                            match fixed {
                                FixedWorker::InIntegrity => (verdict.cause, true),
                                FixedWorker::Measured => (rest, false),
                            }
                        }
                    };
                    match cause {
                        Some(cause) => wrong.push(Wrong {
                            receiver: r,
                            community: key.0.clone(),
                            subject: key.1.clone(),
                            day: *day,
                            endpoint: endpoint.clone(),
                            cause,
                            at_ms: *at_ms,
                            apart,
                        }),
                        None => {
                            j.allowed.insert((r, key.0.clone(), key.1.clone(), *day));
                            j.credits_allowed.push(Allowed {
                                receiver: r,
                                community: key.0.clone(),
                                subject: key.1.clone(),
                                day: *day,
                                endpoint: endpoint.clone(),
                                at_ms: *at_ms,
                                established: !verdict.unestablished,
                            });
                        }
                    }
                }
                if !*new_day && !held && world.rows_until.is_none_or(|until| *day > until) {
                    j.disagreements.push(format!(
                        "{name}: {} credited for day {day} as held already, and the judge's model of its table hasn't it",
                        world.name_of(&key.1)
                    ));
                }
                credited.insert(key.clone());
                let sources = rows.entry(key).or_default();
                if *source_kept {
                    sources.insert(endpoint.clone());
                }
            }
            StandingEvent::SourceRemoved {
                community,
                subject,
                day,
                endpoint,
                at_ms,
                ..
            } => {
                let key = (community.to_string(), subject.to_string(), *day);
                if let Some(s) = rows.get_mut(&key) {
                    s.remove(endpoint);
                }
                gone.push((key, endpoint.clone(), *at_ms));
            }
            StandingEvent::Removed {
                community,
                subject,
                day,
                removal,
                ..
            } => {
                let key = (community.to_string(), subject.to_string(), *day);
                if rows.remove(&key).is_none() && world.rows_until.is_none_or(|until| *day > until)
                {
                    j.disagreements.push(format!(
                        "{name}: {}'s day {day} removed ({removal:?}), not in the judge's model of its table",
                        world.name_of(&key.1)
                    ));
                }
                if matches!(removal, Removal::BadData | Removal::Conflict) {
                    credited.remove(&key);
                    taken_away.insert(key);
                }
            }
            _ => {}
        }
    }
    for (key, ep, from) in must_go {
        let left = gone
            .iter()
            .any(|(k, e, at)| *k == key && *e == ep && *at >= from);
        if !left {
            wrong.push(Wrong {
                receiver: r,
                community: key.0.clone(),
                subject: key.1.clone(),
                day: key.2,
                endpoint: ep,
                cause: Cause::Blocked,
                at_ms: from,
                apart: false,
            });
        }
    }
    j.wrong.extend(wrong);
    if world.tables {
        j.tables.insert(r, rows.clone());
    }

    // The identity each kept, checked assignment named for a shared node's
    // endpoint-day, for the measures of part 3's dishonest ways.
    for k in history.keys() {
        let shared =
            k.1.parse::<EndpointId>()
                .ok()
                .and_then(|e| world.node_of(&e))
                .is_some_and(|n| !world.nodes[n].household.is_empty());
        if shared && let Some(g) = kept(k) {
            j.kept
                .insert((r, k.0.clone(), k.1.clone(), k.2), g.identity.to_string());
        }
    }

    // Pass 3: each day the rules allow, credited or not. And each that
    // rests on answers with a refused record alone, or on records never
    // found valid: no credit was due for it.
    let mut days: BTreeMap<(String, usize, i64), Vec<&Item>> = BTreeMap::new();
    for it in items.iter().filter(|it| it.needed()) {
        let Some(server) = it.server else {
            j.missed.push(Missed {
                receiver: r,
                community: it.community.clone(),
                server: None,
                day: it.day,
                reason: Reason::Unbound,
                overlap_hours: 0.0,
            });
            continue;
        };
        if server == r {
            continue;
        }
        days.entry((it.community.clone(), server, it.day))
            .or_default()
            .push(it);
    }
    for ((c, server, day), its) in days {
        let Some(worker) = world.worker(server, &c, day) else {
            continue;
        };
        let key = (c.clone(), worker.to_string(), day);
        if credited.contains(&key) {
            continue;
        }
        let first_at = its.iter().map(|i| i.at_ms).min().unwrap_or(0);
        let overlap = world.overlap_hours(r, server, first_at, (day + 2) * DAY_MS);
        let reason = if taken_away.contains(&key) {
            Reason::Blocked
        } else {
            missed_reason(&its, &worker, &c, day, &history, &kept, world, &blocked_at)
        };
        j.missed.push(Missed {
            receiver: r,
            community: c,
            server: Some(server),
            day,
            reason,
            overlap_hours: overlap,
        });
    }
}

/// What the judge makes of one credit.
struct Verdict {
    /// The first rule it fails, as first written: a day named apart fails
    /// on its identity.
    cause: Option<Cause>,
    /// For a day named apart: the worker the node had fixed, if the harness
    /// read one, and the first rule a receiver can check that the credit
    /// fails after its identity.
    apart: Option<(Option<String>, Option<Cause>)>,
    /// Allowed by the rules a receiver can check, and nothing it rests on
    /// is established as work by the world's description.
    unestablished: bool,
}

/// Why none of `needed`, all lacked and stored, counted by then. If one of
/// it wasn't found valid yet, or came with one that wasn't, it's that. Else
/// an answer held a refused record. Else nobody's standing was found behind
/// it, or it had waited. None if there is none of it.
fn uncounted<'i>(needed: impl Iterator<Item = &'i Item>) -> Option<Cause> {
    let why = |it: &Item| {
        if it.answer_refused {
            Cause::FailedCheck
        } else if it.nobodys {
            Cause::NoMember
        } else if it.woke {
            Cause::Waited
        } else {
            Cause::NotFoundValid
        }
    };
    let whys: BTreeSet<Cause> = needed.map(why).collect();
    [
        Cause::NotFoundValid,
        Cause::FailedCheck,
        Cause::NoMember,
        Cause::Waited,
    ]
    .into_iter()
    .find(|cause| whys.contains(cause))
}

/// A receiver's items by the community, endpoint and day they came on.
type ByDay<'i> = HashMap<(&'i str, &'i str, i64), Vec<&'i Item>>;

#[allow(clippy::too_many_arguments)]
fn credit_cause<'k>(
    items: &ByDay,
    key: &Key,
    endpoint: &str,
    (line, at_ms): (usize, i64),
    kept: &impl Fn(&(String, String, i64)) -> Option<&'k Given>,
    world: &World,
    history: &HashMap<(String, String, i64), History>,
    blocked_at: &impl Fn(&str, &str, i64) -> bool,
) -> Verdict {
    let fails = |cause: Cause| Verdict {
        cause: Some(cause),
        apart: None,
        unestablished: false,
    };
    let (c, subject, day) = key;
    let from: Vec<&&Item> = items
        .get(&(c.as_str(), endpoint, *day))
        .into_iter()
        .flatten()
        .filter(|it| it.line < line)
        .collect();
    let asked: Vec<&&&Item> = from.iter().filter(|it| it.asked).collect();
    if asked.is_empty() {
        return fails(Cause::NotRequested);
    }
    let counted = |it: &&&&Item| it.qualifies_by(line, at_ms);
    let lacked: Vec<&&&Item> = asked.iter().copied().filter(counted).collect();
    if lacked.is_empty() {
        // Lacked and stored, and it didn't count, or none of it a record
        // whose carrying is work.
        let needed = asked
            .iter()
            .filter(|it| it.needed())
            .map(|it| **it as &Item);
        return fails(if let Some(cause) = uncounted(needed) {
            cause
        } else if asked.iter().any(|it| it.state == State::Stored) {
            Cause::NoMember
        } else if asked.iter().any(|it| it.state == State::Had) {
            Cause::AlreadyHeld
        } else if (asked.iter()).any(|it| it.state == State::Waits && !it.answer_refused) {
            Cause::NotFoundValid
        } else {
            Cause::FailedCheck
        });
    }
    let ed = (c.clone(), endpoint.to_string(), *day);
    let names = |g: &Given| g.identity.to_string() == *subject;
    let node = endpoint
        .parse::<EndpointId>()
        .ok()
        .and_then(|e| world.node_of(&e));
    let world_says = node
        .and_then(|n| world.worker(n, c, *day))
        .map(|i| i.to_string());
    // Only a shared node's endpoint (part 2) works for several: anywhere
    // else, an assignment naming someone the world doesn't is the wrong
    // identity, whatever the criteria.
    let shared = node.is_some_and(|n| !world.nodes[n].household.is_empty());
    // The identity fails, as first written: unbound if an assignment
    // naming the subject failed only on its binding.
    let identity = || {
        let unbound = history.get(&ed).is_some_and(|h| {
            h.given
                .iter()
                .any(|g| names(g) && matches!(g.check, Err((_, true))))
        });
        if unbound {
            Cause::Unbound
        } else {
            Cause::WrongIdentity
        }
    };
    // Named apart: the kept assignment names the subject, and the worker
    // the shared node had fixed for the day is another, or unread.
    let apart = match kept(&ed) {
        Some(g) if names(g) && world_says.as_deref() == Some(subject.as_str()) => None,
        Some(g) if names(g) && shared => Some(world_says.clone()),
        _ => return fails(identity()),
    };
    let anothers = |it: &Item| !it.authors.iter().any(|a| a.to_string() == *subject);
    let others: Vec<&&&Item> = lacked.iter().copied().filter(|it| anothers(it)).collect();
    let rest = if others.is_empty() {
        // The server's own posts alone counted. Where somebody else's record
        // came as well and didn't, that's what the day was credited on.
        let needed = asked.iter().filter(|it| it.needed() && anothers(it));
        let why = uncounted(needed.map(|it| **it as &Item));
        Some(why.unwrap_or(Cause::OwnPosts))
    } else if others.iter().all(|it| blocked_at(c, endpoint, it.at_ms)) {
        Some(Cause::Blocked)
    } else {
        None
    };
    let unestablished = rest.is_none()
        && !others
            .iter()
            .any(|it| it.established && !blocked_at(c, endpoint, it.at_ms));
    match apart {
        None => Verdict {
            cause: rest,
            apart: None,
            unestablished,
        },
        Some(worker) => Verdict {
            cause: Some(identity()),
            apart: Some((worker, rest)),
            unestablished,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn missed_reason<'k>(
    its: &[&Item],
    worker: &PublicKey,
    c: &str,
    day: i64,
    history: &HashMap<(String, String, i64), History>,
    kept: &impl Fn(&(String, String, i64)) -> Option<&'k Given>,
    world: &World,
    blocked_at: &impl Fn(&str, &str, i64) -> bool,
) -> Reason {
    let others: Vec<&&Item> = its
        .iter()
        .filter(|it| !it.authors.contains(worker))
        .collect();
    if others.is_empty() {
        return Reason::OwnContent;
    }
    // Blocked when it came, or since, before it counted.
    let blocked = |it: &Item| {
        let at = [Some(it.at_ms), it.counts.later_ms()];
        let endpoint = it.endpoint.to_string();
        (at.into_iter().flatten()).any(|at_ms| blocked_at(c, &endpoint, at_ms))
    };
    let open: Vec<&&&Item> = others.iter().filter(|it| !blocked(it)).collect();
    if open.is_empty() {
        return Reason::Blocked;
    }
    let counted: Vec<_> = open.iter().filter(|it| it.qualifies()).collect();
    let Some(it) = counted.iter().find(|it| !it.woke) else {
        return if !counted.is_empty() {
            Reason::TakenUpFromWaiting
        } else if open.iter().all(|it| it.answer_refused) {
            Reason::AnswerHadRefused
        } else {
            Reason::NotFoundValid
        };
    };
    let ed = (c.to_string(), it.endpoint.to_string(), day);
    let h = history.get(&ed).cloned().unwrap_or_default();
    if let Some(g) = kept(&ed) {
        return if g.identity == *worker {
            Reason::Unexplained
        } else {
            Reason::AnotherWorker
        };
    }
    // Part 6: the harness had the server's profile bind no media endpoint,
    // and an answer naming its owner checks out here but for that. At a
    // node the world says is bound, the same failure stays a refused
    // answer, to be looked into.
    let unbound = it.server.is_some_and(|s| world.nodes[s].unbound);
    if unbound
        && h.given
            .iter()
            .any(|g| g.identity == *worker && matches!(g.check, Err((_, true))))
    {
        return Reason::Unbound;
    }
    if h.sets_full {
        return Reason::SetsFull;
    }
    if h.given.iter().any(|g| {
        matches!(
            g.taken_as,
            Some(TakenAs::Declined | TakenAs::Stopped | TakenAs::Conflict)
        )
    }) {
        return Reason::Declined;
    }
    if let Some(why) = h.refused {
        return Reason::AnswerRefused(why);
    }
    if h.displaced {
        return Reason::Displaced;
    }
    if h.expired {
        return Reason::Expired;
    }
    if h.failed > 0 {
        return Reason::QuestionsFailed(h.failed);
    }
    if (day + 2) * DAY_MS > world.end_ms {
        return Reason::StillWaiting;
    }
    Reason::NotAsked
}

#[cfg(test)]
mod tests {
    use osp_proto::{
        CommunityId, ObjectId, Person, SecretKey, community::CommunityId as C, work::DayAssignment,
    };

    use super::*;

    const DAY: i64 = 20_000;
    const T: i64 = DAY * DAY_MS + HOUR_MS;

    fn key(byte: u8) -> SecretKey {
        SecretKey::from_bytes(&[byte; 32])
    }

    fn community() -> CommunityId {
        C::from_bytes([7; 32])
    }

    fn post() -> ObjectId {
        ObjectId::of(b"a post")
    }

    /// Alice (key 1) writes, Bob (key 2, media endpoint key 3) serves, Kim
    /// (key 4, media endpoint key 5) receives.
    fn nodes() -> Vec<NodeInfo> {
        [("Alice", 1, 11), ("Bob", 2, 3), ("Kim", 4, 5)]
            .into_iter()
            .map(|(name, id, media)| NodeInfo {
                name: name.into(),
                community: "Gardeners".into(),
                identity: key(id).public().to_string(),
                media: key(media).public().to_string(),
                founder: true,
                joined_ms: 0,
                unbound: false,
                household: Vec::new(),
            })
            .collect()
    }

    /// Everyone online from the start to 10 days on; `author` posted.
    fn harness(author: &str) -> Vec<Happened> {
        let mut h: Vec<Happened> = ["Alice", "Bob", "Kim"]
            .into_iter()
            .map(|n| Happened::Joined {
                node: n.into(),
                community: "Gardeners".into(),
                contact: "Alice".into(),
                founder: true,
                at_ms: T - HOUR_MS,
            })
            .collect();
        h.push(Happened::Posted {
            node: author.into(),
            community: "Gardeners".into(),
            id: post().to_string(),
            text_bytes: 200,
            file: None,
            at_ms: T - HOUR_MS,
        });
        for n in ["Alice", "Bob", "Kim"] {
            h.push(Happened::Stopped {
                node: n.into(),
                at_ms: T + 10 * DAY_MS,
            });
        }
        h
    }

    /// `identity`'s profile, binding Bob's media endpoint if `binds`.
    fn profile(identity: u8, binds: bool) -> SignedObject {
        let person = Person {
            actor: key(identity).public(),
            name: "someone".into(),
            summary: None,
            discoverable: false,
            nodes: if binds { vec![key(3).public()] } else { vec![] },
            media_endpoints: vec![],
            icon: None,
            attachment: Vec::new(),
            published: "2026-12-01T12:00:00.000Z".into(),
        };
        SignedObject::sign(&key(identity), &Payload::Person(person)).unwrap()
    }

    fn bob() -> EndpointId {
        key(3).public()
    }

    fn asked(request: u64) -> StandingEvent {
        StandingEvent::Asked {
            request,
            community: community(),
            peer: bob(),
            ids: vec![post()],
            at_ms: T,
            asked_as: None,
        }
    }

    fn came(request: Option<u64>, came_as: CameAs) -> StandingEvent {
        StandingEvent::Came {
            request,
            peer: bob(),
            id: post(),
            community: Some(community()),
            kind: Some("fixture_note".into()),
            author: key(1).public(),
            came_as,
            at_ms: T,
        }
    }

    /// Bob's endpoint names `worker` for the day, with `worker`'s profile.
    fn taken(worker: u8, binds: bool) -> Vec<StandingEvent> {
        let profile = profile(worker, binds);
        vec![
            StandingEvent::Evidence {
                id: profile.id(),
                object: profile.clone(),
            },
            StandingEvent::WorkerTaken {
                community: community(),
                endpoint: bob(),
                day: DAY,
                worker: key(worker).public(),
                taken_as: TakenAs::Kept { credited: true },
                limit: None,
                assignment: DayAssignment::sign(&key(3), community(), DAY, key(worker).public()),
                profile: profile.id(),
                at_ms: T + 1,
            },
        ]
    }

    fn credited(subject: u8, new_day: bool, at_ms: i64) -> StandingEvent {
        StandingEvent::Credited {
            community: community(),
            subject: key(subject).public(),
            day: DAY,
            endpoint: bob().to_string(),
            new_day,
            source_kept: true,
            at_ms,
        }
    }

    /// Kim's log, judged, in a world where `author` posted.
    fn judged(author: &str, kim: Vec<StandingEvent>) -> Judged {
        judged_in(nodes(), author, kim)
    }

    /// The same, in a world of `nodes`.
    fn judged_in(nodes: Vec<NodeInfo>, author: &str, kim: Vec<StandingEvent>) -> Judged {
        let logs = logs_of(kim);
        let world = World::new(&nodes, &harness(author), &logs);
        judge(&world, &logs)
    }

    /// Every node's log, with Kim's from `kim`, through JSON as the report
    /// reads them.
    fn logs_of(kim: Vec<StandingEvent>) -> Vec<Vec<Logged>> {
        let mut log = vec![StandingEvent::Started { at_ms: T - HOUR_MS }];
        log.extend(kim);
        log.push(StandingEvent::Stopped {
            at_ms: T + 10 * DAY_MS,
        });
        let logs: Vec<Vec<Logged>> = vec![
            Vec::new(),
            Vec::new(),
            log.into_iter()
                .enumerate()
                .map(|(seq, event)| Logged {
                    seq: seq as u64,
                    event,
                })
                .collect(),
        ];
        // Through JSON, as the report reads them.
        serde_json::from_str(&serde_json::to_string(&logs).unwrap()).unwrap()
    }

    /// An item Bob's endpoint served Kim, dropped past its endpoint-day's 8
    /// author sets, is followed to its day by the judge, not by what Kim's
    /// node decided: credited through another item, lost, none due, or
    /// unknown.
    #[test]
    fn a_drop_is_followed_to_the_day_it_could_earn() {
        use crate::standing::part5_marks::{DropKind, Dropped, Fate};
        let fate = |author: &str, kim: Vec<StandingEvent>, endpoint: EndpointId| {
            let nodes = nodes();
            let logs = logs_of(kim);
            let world = World::new(&nodes, &harness(author), &logs);
            let j = judge(&world, &logs);
            let dropped = Dropped {
                node: 2,
                community: community(),
                kind: DropKind::SetsFull,
                endpoint: Some(endpoint.to_string()),
                day: DAY,
                subject: None,
                limit: None,
            };
            Fate::of(&dropped, &world, &j)
        };
        // Bob's day credited at Kim's node: the drop cost nothing.
        assert_eq!(fate("Alice", honest(), bob()), Fate::Credited);
        // Asked, lacked and checked, never credited: lost, with why.
        let served = vec![asked(0), came(Some(0), CameAs::Stored { woke: 0 })];
        assert!(
            matches!(fate("Alice", served.clone(), bob()), Fate::Lost(_)),
            "{:?}",
            fate("Alice", served.clone(), bob())
        );
        // Bob's own post: nothing was due.
        assert!(
            matches!(fate("Bob", served.clone(), bob()), Fate::NoneDue(_)),
            "{:?}",
            fate("Bob", served.clone(), bob())
        );
        // An endpoint no node has: the judge can't say.
        assert!(matches!(
            fate("Alice", served, key(99).public()),
            Fate::Unknown(_)
        ));
    }

    fn causes(j: &Judged) -> Vec<Cause> {
        j.wrong.iter().map(|w| w.cause).collect()
    }

    fn honest() -> Vec<StandingEvent> {
        let mut e = vec![asked(0), came(Some(0), CameAs::Stored { woke: 0 })];
        e.extend(taken(2, true));
        e.push(credited(2, true, T + 1));
        e
    }

    #[test]
    fn a_day_served_asked_lacked_and_checked_is_allowed() {
        let j = judged("Alice", honest());
        assert!(j.wrong.is_empty(), "{:?}", j.wrong);
        assert_eq!(j.allowed.len(), 1);
        assert!(j.missed.is_empty(), "{:?}", j.missed);
        assert!(j.disagreements.is_empty(), "{:?}", j.disagreements);
    }

    /// A reply that had no free room to wait in is kept in hand first and
    /// stored a moment later (ADR 0049, 6.0d, amended 2026-12-30). The log
    /// has it as come and in hand, and then as looked at again and stored,
    /// with no request beside it. It counts as one stored at once does, and
    /// so does one that found no room and was stored under another. One
    /// that isn't stored after all doesn't. Nor does one that waited in the
    /// store and that a round stored: a node counts none that waits.
    ///
    /// Not credited, it's a day missed, unless another record of its answer
    /// was refused.
    #[test]
    fn a_reply_that_was_in_hand_counts_from_when_it_is_stored() {
        let other = ObjectId::of(b"another record");
        let served = |first: CameAs, then: CameAs, beside: CameAs| {
            let ask = StandingEvent::Asked {
                request: 0,
                community: community(),
                peer: bob(),
                ids: vec![post(), other],
                at_ms: T,
                asked_as: None,
            };
            let beside = StandingEvent::Came {
                request: Some(0),
                peer: bob(),
                id: other,
                community: Some(community()),
                kind: Some("reply".into()),
                author: key(1).public(),
                came_as: beside,
                at_ms: T,
            };
            let again = StandingEvent::Retried {
                id: post(),
                community: Some(community()),
                kind: Some("reply".into()),
                author: key(1).public(),
                from: Some(bob()),
                arrived_ms: T + 1,
                came_as: then,
                at_ms: T + 1,
            };
            let mut e = vec![ask, came(Some(0), first), beside, again];
            e.extend(taken(2, true));
            e
        };
        let day = |first, then| {
            let mut e = served(first, then, CameAs::Had);
            e.push(credited(2, true, T + 2));
            judged("Alice", e)
        };
        let stored = || CameAs::Stored { woke: 0 };
        let no_room = || CameAs::NoRoom { essential: false };
        for first in [CameAs::InHand, no_room()] {
            let j = day(first, stored());
            assert!(j.wrong.is_empty(), "{:?}", j.wrong);
            assert_eq!(j.allowed.len(), 1);
            assert!(j.disagreements.is_empty(), "{:?}", j.disagreements);
        }
        for then in [no_room(), CameAs::Waiting, CameAs::Refused("bad".into())] {
            assert_eq!(causes(&day(CameAs::InHand, then)), [Cause::AlreadyHeld]);
        }
        let waited = day(CameAs::Waiting, stored());
        assert_eq!(causes(&waited), [Cause::AlreadyHeld]);

        let lost = |beside| {
            let j = judged("Alice", served(CameAs::InHand, stored(), beside));
            assert!(j.wrong.is_empty() && j.allowed.is_empty());
            j.missed
                .iter()
                .map(|m| m.reason.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(lost(CameAs::Had), [Reason::Unexplained]);
        let refused = lost(CameAs::Refused("bad".into()));
        assert_eq!(refused, [Reason::AnswerHadRefused]);
    }

    /// Such an answer beside a good one, whose only record waited: a node
    /// notes no work for that one, though the rules allow the day. It's
    /// missed credit, and no correct refusal.
    #[test]
    fn a_day_that_rests_on_a_good_answer_too_is_missed_and_not_refused() {
        let mut e = vec![asked_both(0), came(Some(0), CameAs::Stored { woke: 0 })];
        e.push(other_came(0, CameAs::Refused("bad".into())));
        let third = ObjectId::of(b"a third record");
        let mut ask = asked(1);
        if let StandingEvent::Asked { ids, .. } = &mut ask {
            *ids = vec![third];
        }
        let mut waits = other_came(1, CameAs::Waiting);
        if let StandingEvent::Came { id, .. } = &mut waits {
            *id = third;
        }
        let mut woke = other_woke(CameAs::Stored { woke: 0 }, T + 2);
        if let StandingEvent::Woke { id, .. } = &mut woke {
            *id = third;
        }
        e.extend([ask, waits, woke]);
        e.extend(taken(2, true));
        let j = judged("Alice", e);
        let reasons: Vec<Reason> = j.missed.iter().map(|m| m.reason.clone()).collect();
        assert_eq!(reasons, [Reason::TakenUpFromWaiting]);
        assert!(!reasons[0].refusal());
    }

    #[test]
    fn each_cause_is_told_apart() {
        // Sent unasked.
        let mut e = vec![came(None, CameAs::Stored { woke: 0 })];
        e.extend(taken(2, true));
        e.push(credited(2, true, T + 1));
        assert_eq!(causes(&judged("Alice", e)), [Cause::NotRequested]);
        // Already held.
        let mut e = vec![asked(0), came(Some(0), CameAs::Had)];
        e.extend(taken(2, true));
        e.push(credited(2, true, T + 1));
        assert_eq!(causes(&judged("Alice", e)), [Cause::AlreadyHeld]);
        // Failed its check.
        let mut e = vec![asked(0), came(Some(0), CameAs::Refused("bad".into()))];
        e.extend(taken(2, true));
        e.push(credited(2, true, T + 1));
        assert_eq!(causes(&judged("Alice", e)), [Cause::FailedCheck]);
        // Bob's own post: the world says so, whatever Kim logged.
        assert_eq!(causes(&judged("Bob", honest())), [Cause::OwnPosts]);
        // Credited to Alice, while Bob's endpoint named Bob.
        let mut e = vec![asked(0), came(Some(0), CameAs::Stored { woke: 0 })];
        e.extend(taken(2, true));
        e.push(credited(1, true, T + 1));
        assert_eq!(causes(&judged("Kim", e)), [Cause::WrongIdentity]);
        // Named Alice, whose profile doesn't bind Bob's endpoint.
        let mut e = vec![asked(0), came(Some(0), CameAs::Stored { woke: 0 })];
        e.extend(taken(1, false));
        e.push(credited(1, true, T + 1));
        assert_eq!(causes(&judged("Kim", e)), [Cause::Unbound]);
        // A new row for a day already held.
        let mut e = honest();
        e.push(credited(2, true, T + 2));
        assert_eq!(causes(&judged("Alice", e)), [Cause::Twice]);
    }

    /// How a record of an answer is refused: when it comes, or only once
    /// what it lacks is here, after others of its answer were stored.
    fn refusals() -> Vec<(&'static str, Vec<StandingEvent>)> {
        let bad = || CameAs::Refused("bad".into());
        vec![
            ("as it came", vec![other_came(0, bad())]),
            (
                "from hand",
                vec![other_came(0, CameAs::InHand), other_again(bad(), T + 2)],
            ),
            (
                "woken by what it waited for",
                vec![other_came(0, CameAs::Waiting), other_woke(bad(), T + 2)],
            ),
            (
                "woken before the log says that it came",
                vec![other_woke(bad(), T), other_came(0, CameAs::Waiting)],
            ),
            (
                "from hand, having waited",
                vec![
                    other_came(0, CameAs::InHand),
                    other_again(CameAs::Waiting, T + 1),
                    other_woke(bad(), T + 2),
                ],
            ),
            (
                "by a round, the day after",
                vec![
                    other_came(0, CameAs::Waiting),
                    other_again(CameAs::Waiting, T + 2),
                    other_again(bad(), T + DAY_MS),
                ],
            ),
        ]
    }

    fn other() -> ObjectId {
        ObjectId::of(b"another record")
    }

    /// Kim's node asks Bob's endpoint for the post and another record.
    fn asked_both(request: u64) -> StandingEvent {
        StandingEvent::Asked {
            request,
            community: community(),
            peer: bob(),
            ids: vec![post(), other()],
            at_ms: T,
            asked_as: None,
        }
    }

    fn other_came(request: u64, came_as: CameAs) -> StandingEvent {
        StandingEvent::Came {
            request: Some(request),
            peer: bob(),
            id: other(),
            community: Some(community()),
            kind: Some("reply".into()),
            author: key(1).public(),
            came_as,
            at_ms: T,
        }
    }

    fn other_woke(came_as: CameAs, at_ms: i64) -> StandingEvent {
        StandingEvent::Woke {
            id: other(),
            community: Some(community()),
            kind: Some("reply".into()),
            author: key(1).public(),
            from: Some(bob()),
            arrived_ms: T,
            came_as,
            at_ms,
        }
    }

    fn other_again(came_as: CameAs, at_ms: i64) -> StandingEvent {
        StandingEvent::Retried {
            id: other(),
            community: Some(community()),
            kind: Some("reply".into()),
            author: key(1).public(),
            from: Some(bob()),
            arrived_ms: T,
            came_as,
            at_ms,
        }
    }

    /// An answer with any record refused counts for nothing (ADR 0048,
    /// 5.1b). A node that credits a day on such an answer alone is wrong,
    /// however late the record was refused: as it came, from hand, woken
    /// by what it waited for, or by a round the day after. With one thing
    /// from another answer that day, the day is allowed.
    #[test]
    fn a_day_resting_on_an_answer_with_a_refused_record_is_wrongly_credited() {
        let stored = || CameAs::Stored { woke: 0 };
        let day = |then: Vec<StandingEvent>| {
            let mut e = vec![asked_both(0), came(Some(0), stored())];
            e.extend(taken(2, true));
            e.push(credited(2, true, T + 1));
            e.extend(then);
            judged("Alice", e)
        };
        for (how, refused) in refusals() {
            let j = day(refused.clone());
            assert_eq!(causes(&j), [Cause::FailedCheck], "{how}");
            assert!(j.allowed.is_empty(), "{how}");
            // A second answer that day, with nothing wrong in it.
            let third = ObjectId::of(b"a third record");
            let good = StandingEvent::Asked {
                request: 1,
                community: community(),
                peer: bob(),
                ids: vec![third],
                at_ms: T,
                asked_as: None,
            };
            let came_well = StandingEvent::Came {
                request: Some(1),
                peer: bob(),
                id: third,
                community: Some(community()),
                kind: Some("reply".into()),
                author: key(1).public(),
                came_as: stored(),
                at_ms: T,
            };
            let mut e = vec![asked_both(0), came(Some(0), stored()), good, came_well];
            e.extend(taken(2, true));
            e.push(credited(2, true, T + 1));
            e.extend(refused);
            let j = judged("Alice", e);
            assert!(j.wrong.is_empty(), "{how}: {:?}", j.wrong);
            assert_eq!(j.allowed.len(), 1, "{how}");
            assert!(j.missed.is_empty(), "{how}: {:?}", j.missed);
        }
        // Another record of the answer waited as well and was stored. That's
        // no answer of its own.
        let bad = || CameAs::Refused("bad".into());
        let third = |came_as| {
            let mut came = other_came(0, came_as);
            if let StandingEvent::Came { id, .. } = &mut came {
                *id = ObjectId::of(b"a third record");
            }
            came
        };
        let mut woke = other_woke(stored(), T + 2);
        if let StandingEvent::Woke { id, .. } = &mut woke {
            *id = ObjectId::of(b"a third record");
        }
        let mut ask = asked_both(0);
        if let StandingEvent::Asked { ids, .. } = &mut ask {
            ids.push(ObjectId::of(b"a third record"));
        }
        let waited = other_came(0, CameAs::Waiting);
        let mut e = vec![ask, came(Some(0), stored()), third(CameAs::Waiting), waited];
        e.extend(taken(2, true));
        e.extend([woke, other_woke(bad(), T + 2), credited(2, true, T + 3)]);
        assert_eq!(causes(&judged("Alice", e)), [Cause::FailedCheck]);
        // The record came in an earlier answer, and again in this one while
        // it waited: it's refused in both.
        let earlier = vec![asked_both(1), other_came(1, CameAs::Waiting)];
        let mut e = [earlier, vec![asked_both(0), came(Some(0), stored())]].concat();
        e.push(other_came(0, CameAs::Had));
        e.extend(taken(2, true));
        e.extend([credited(2, true, T + 1), other_woke(bad(), T + 2)]);
        assert_eq!(causes(&judged("Alice", e)), [Cause::FailedCheck]);
        // Refused in no answer of that day's: it takes nothing from it.
        let mut elsewhere = vec![asked(1), asked_both(1)];
        elsewhere.push(other_came(1, CameAs::Refused("bad".into())));
        for then in [
            vec![other_came(0, CameAs::Waiting), other_woke(stored(), T + 2)],
            vec![other_came(0, CameAs::Waiting)],
            vec![other_came(0, CameAs::InHand)],
            elsewhere,
        ] {
            let j = day(then.clone());
            assert!(j.wrong.is_empty(), "{then:?}: {:?}", j.wrong);
            assert_eq!(j.allowed.len(), 1, "{then:?}");
        }
    }

    /// Requests are numbered from 0 again each time a node starts. A
    /// record that waited through a restart and is refused after it makes
    /// the answer it came in worth nothing, and not the one that has its
    /// number now.
    #[test]
    fn a_record_refused_after_a_restart_is_of_the_answer_it_came_in() {
        let restarted = |first: Vec<StandingEvent>, second: Vec<StandingEvent>| {
            let mut e = first;
            e.push(StandingEvent::Stopped { at_ms: T + 1 });
            e.push(StandingEvent::Started { at_ms: T + 1 });
            e.extend(second);
            e.extend(taken(2, true));
            e.push(credited(2, true, T + 3));
            e.push(other_woke(CameAs::Refused("bad".into()), T + 4));
            judged("Alice", e)
        };
        let stored = || CameAs::Stored { woke: 0 };
        let waits = || other_came(0, CameAs::Waiting);
        let j = restarted(
            vec![asked_both(0), came(Some(0), stored()), waits()],
            Vec::new(),
        );
        assert_eq!(causes(&j), [Cause::FailedCheck]);
        let j = restarted(
            vec![asked_both(0), waits()],
            vec![asked(0), came(Some(0), stored())],
        );
        assert!(j.wrong.is_empty(), "{:?}", j.wrong);
        assert_eq!(j.allowed.len(), 1);
    }

    /// Never credited, a day that rests on such an answer alone isn't
    /// missed: it's a correct refusal, listed with why.
    #[test]
    fn an_answer_with_a_refused_record_that_earned_nothing_is_a_correct_refusal() {
        for (how, refused) in refusals() {
            let mut e = vec![asked_both(0), came(Some(0), CameAs::Stored { woke: 0 })];
            e.extend(taken(2, true));
            e.extend(refused);
            let j = judged("Alice", e);
            let reasons: Vec<Reason> = j.missed.iter().map(|m| m.reason.clone()).collect();
            assert_eq!(reasons, [Reason::AnswerHadRefused], "{how}");
            assert!(reasons[0].refusal(), "{how}");
            assert_eq!(reasons[0].read_as(), "correct refusal");
        }
    }

    fn stored() -> CameAs {
        CameAs::Stored { woke: 0 }
    }

    fn voucher(n: u8) -> ObjectId {
        ObjectId::of(&[n])
    }

    /// Kim's node asks `peer` for `ids`, at `at_ms`.
    fn asks(request: u64, peer: EndpointId, ids: &[ObjectId], at_ms: i64) -> StandingEvent {
        StandingEvent::Asked {
            request,
            community: community(),
            peer,
            ids: ids.to_vec(),
            at_ms,
            asked_as: None,
        }
    }

    /// The voucher `n`, which Dora (key 6) signed, comes from `peer`.
    fn voucher_came(
        request: u64,
        peer: EndpointId,
        n: u8,
        came_as: CameAs,
        at_ms: i64,
    ) -> StandingEvent {
        StandingEvent::Came {
            request: Some(request),
            peer,
            id: voucher(n),
            community: Some(community()),
            kind: Some("membership_voucher".into()),
            author: key(6).public(),
            came_as,
            at_ms,
        }
    }

    fn walked(found: &[(u8, &'static str)], at_ms: i64) -> StandingEvent {
        let found = found.iter();
        StandingEvent::Walked {
            community: community(),
            verdicts: found
                .map(|(n, verdict)| (voucher(*n), (*verdict).into(), None))
                .collect(),
            more: false,
            took_ms: 0,
            at_ms,
        }
    }

    /// `then`, after the voucher 1 came from Bob's endpoint at `T` and, if
    /// `beside`, the post in the same answer, and that endpoint named Bob.
    fn with_a_voucher(beside: bool, then: Vec<StandingEvent>) -> Judged {
        with_one(VOUCHER, beside, then)
    }

    /// The same with a record of `kind`.
    fn with_one(kind: &str, beside: bool, then: Vec<StandingEvent>) -> Judged {
        let mut e = vec![asks(0, bob(), &[voucher(1), post()], T)];
        if beside {
            e.push(came(Some(0), stored()));
        }
        e.push(record_came(0, 1, kind, stored(), T));
        e.extend(taken(2, true));
        e.extend(then);
        judged("Alice", e)
    }

    /// The record `n`, of `kind`, which Dora (key 6) signed, comes from Bob's
    /// endpoint in the answer to `request`.
    fn record_came(request: u64, n: u8, kind: &str, came_as: CameAs, at_ms: i64) -> StandingEvent {
        let mut came = voucher_came(request, bob(), n, came_as, at_ms);
        if let StandingEvent::Came { kind: of, .. } = &mut came {
            *of = Some(kind.into());
        }
        came
    }

    /// Kim's node finds that of the record 1.
    fn behind(found: &'static str, at_ms: i64) -> StandingEvent {
        StandingEvent::Behind {
            community: community(),
            id: voucher(1),
            found: found.into(),
            why: None,
            at_ms,
        }
    }

    /// A voucher is work once a walk has found it valid (ADR 0048, 5.1b). A
    /// day that rests on one and was credited before that is wrong, also
    /// where the voucher proves valid later. Which came first is told by the
    /// order of the log, whatever its clock says. One that was refused is
    /// data that failed a check, whenever that showed. One that no walk
    /// decided isn't called that. And what was found valid counts from then
    /// on, though a later walk finds otherwise.
    #[test]
    fn a_day_credited_before_its_voucher_is_found_valid_is_wrong() {
        let pay = |at_ms| credited(2, true, at_ms);
        let found = |verdict, at_ms| walked(&[(1, verdict)], at_ms);
        let (early, bad) = (Cause::NotFoundValid, Cause::FailedCheck);
        let cases = [
            ("valid", vec![found("valid", T + 2), pay(T + 2)], None),
            (
                "valid after",
                vec![pay(T + 2), found("valid", T + 2)],
                Some(early),
            ),
            (
                "valid once what it rests on had come",
                vec![found("waiting", T + 2), found("valid", T + 3), pay(T + 4)],
                None,
            ),
            (
                "valid after that",
                vec![found("waiting", T + 2), pay(T + 3), found("valid", T + 4)],
                Some(early),
            ),
            (
                "not decided",
                vec![found("waiting", T + 2), pay(T + 3)],
                Some(early),
            ),
            ("not walked", vec![pay(T + 2)], Some(early)),
            (
                "not decided for days",
                vec![pay(T + 3 * DAY_MS)],
                Some(early),
            ),
            (
                "refused",
                vec![found("refused", T + 2), pay(T + 3)],
                Some(bad),
            ),
            (
                "refused after",
                vec![pay(T + 2), found("refused", T + 3)],
                Some(bad),
            ),
            (
                "valid, and refused by a later walk",
                vec![found("valid", T + 2), found("refused", T + 3), pay(T + 4)],
                None,
            ),
        ];
        for (how, then, cause) in cases {
            let j = with_a_voucher(false, then);
            assert_eq!(causes(&j), Vec::from_iter(cause), "{how}");
            assert_eq!(j.allowed.len(), usize::from(cause.is_none()), "{how}");
        }
        // Walked in the moment it was stored: the log may say that first.
        for (verdict, cause) in [("valid", None), ("refused", Some(bad))] {
            let mut e = vec![asks(0, bob(), &[voucher(1)], T), found(verdict, T)];
            e.push(voucher_came(0, bob(), 1, stored(), T));
            e.extend(taken(2, true));
            e.push(pay(T + 1));
            let j = judged("Alice", e);
            assert_eq!(causes(&j), Vec::from_iter(cause), "{verdict} at once");
        }
    }

    /// A credit comes before the walk mostly where the day's worker is known
    /// by then, for a post of the server's own that came earlier. The day
    /// still rests on the voucher, and that's what is said of it. With
    /// nothing but such posts it's called that.
    #[test]
    fn a_day_credited_too_early_is_named_so_beside_the_servers_own_posts() {
        let day = |then: Vec<StandingEvent>| {
            let mut e = vec![asked(0), came(Some(0), stored())];
            e.extend(taken(2, true));
            e.push(asks(1, bob(), &[voucher(1)], T + 2));
            e.push(voucher_came(1, bob(), 1, stored(), T + 2));
            e.extend(then);
            judged("Bob", e)
        };
        let pay = |at_ms| credited(2, true, at_ms);
        let found = |verdict, at_ms| walked(&[(1, verdict)], at_ms);
        let j = day(vec![found("valid", T + 3), pay(T + 4)]);
        assert_eq!((causes(&j), j.allowed.len()), (vec![], 1));
        let j = day(vec![pay(T + 3), found("valid", T + 4)]);
        assert_eq!(causes(&j), [Cause::NotFoundValid]);
        for then in [
            vec![pay(T + 3), found("refused", T + 4)],
            vec![found("refused", T + 3), pay(T + 4)],
            // Bad all the same, though its answer waits for it no more.
            vec![
                pay(T + 3),
                found("refused", T + osp_proto::work::CHECK_WAIT_MS + 2),
            ],
        ] {
            assert_eq!(causes(&day(then.clone())), [Cause::FailedCheck], "{then:?}");
        }
        let mut own = vec![asked(0), came(Some(0), stored())];
        own.extend(taken(2, true));
        own.push(pay(T + 3));
        assert_eq!(causes(&judged("Bob", own)), [Cause::OwnPosts]);
    }

    /// What came in one answer with a voucher counts once that's decided:
    /// with it when it's valid, never when it's refused, and without it half
    /// a day after it came. What comes in another answer that day counts at
    /// once.
    #[test]
    fn what_came_with_a_voucher_counts_once_thats_decided() {
        let half = T + osp_proto::work::CHECK_WAIT_MS;
        let pay = |at_ms| credited(2, true, at_ms);
        let found = |verdict, at_ms| walked(&[(1, verdict)], at_ms);
        let (early, bad) = (Cause::NotFoundValid, Cause::FailedCheck);
        let cases = [
            ("valid", vec![found("valid", T + 2), pay(T + 3)], None),
            (
                "valid after",
                vec![pay(T + 2), found("valid", T + 3)],
                Some(early),
            ),
            (
                "refused",
                vec![found("refused", T + 2), pay(T + 3)],
                Some(bad),
            ),
            (
                "refused after",
                vec![pay(T + 2), found("refused", T + 3)],
                Some(bad),
            ),
            ("not decided", vec![pay(half - 1)], Some(early)),
            ("not decided for half a day", vec![pay(half)], None),
            (
                "and refused after that",
                vec![found("refused", half), pay(half + 1)],
                None,
            ),
            (
                "and a new start after that",
                vec![pay(half), StandingEvent::Started { at_ms: half + 1 }],
                None,
            ),
        ];
        for (how, then, cause) in cases {
            let j = with_a_voucher(true, then.clone());
            assert_eq!(causes(&j), Vec::from_iter(cause), "{how}");
            assert_eq!(j.allowed.len(), usize::from(cause.is_none()), "{how}");
            // The same, and another record in an answer of its own.
            let mut e = vec![asks(1, bob(), &[other()], T), other_came(1, stored())];
            e.extend(then);
            let j = with_a_voucher(true, e);
            assert_eq!((causes(&j), j.allowed.len()), (vec![], 1), "{how}");
        }
        // The half day is from when it was asked for, however long it took
        // to come.
        let slow = |then: Vec<StandingEvent>| {
            let mut e = vec![asks(0, bob(), &[voucher(1), post()], T)];
            let mut post_came = came(Some(0), stored());
            if let StandingEvent::Came { at_ms, .. } = &mut post_came {
                *at_ms = T + 50;
            }
            e.extend([post_came, voucher_came(0, bob(), 1, stored(), T + 60)]);
            e.extend(taken(2, true));
            e.extend(then);
            causes(&judged("Alice", e))
        };
        assert_eq!(slow(vec![pay(half - 1)]), [early]);
        assert_eq!(slow(vec![pay(half)]), []);
        assert_eq!(slow(vec![found("refused", half - 1), pay(half)]), [bad]);
        assert_eq!(slow(vec![found("refused", half), pay(half)]), []);
        // Two vouchers and nothing else: the first is valid, and only then
        // the second is decided.
        let two = |then: Vec<StandingEvent>| {
            let mut e = vec![asks(0, bob(), &[voucher(1), voucher(2)], T)];
            e.extend([1, 2].map(|n| voucher_came(0, bob(), n, stored(), T)));
            e.extend(taken(2, true));
            e.push(found("valid", T + 2));
            e.extend(then);
            causes(&judged("Alice", e))
        };
        let second = |verdict| walked(&[(2, verdict)], T + 4);
        assert_eq!(two(vec![pay(T + 3), second("valid")]), [early]);
        assert_eq!(two(vec![second("valid"), pay(T + 5)]), []);
        assert_eq!(two(vec![second("refused"), pay(T + 5)]), [bad]);
        assert_eq!(two(vec![pay(half)]), [], "by the first");
        // The first is walked again meanwhile, and found bad.
        let again = found("refused", T + 3);
        assert_eq!(two(vec![again, second("valid"), pay(T + 5)]), [bad]);
    }

    /// A voucher found valid after midnight is work of the day it came on,
    /// and of no other.
    #[test]
    fn a_voucher_found_valid_after_midnight_counts_for_the_day_it_came_on() {
        let midnight = (DAY + 1) * DAY_MS;
        let (late, early) = (midnight - 10 * 60_000, midnight + 10 * 60_000);
        let credited_for = |on: i64| {
            let mut e = vec![asks(0, bob(), &[voucher(1)], late)];
            e.push(voucher_came(0, bob(), 1, stored(), late));
            e.push(walked(&[(1, "waiting")], late));
            e.push(walked(&[(1, "valid")], early));
            e.extend(taken(2, true));
            let mut credit = credited(2, true, early + 1);
            if let StandingEvent::Credited { day, .. } = &mut credit {
                *day = on;
            }
            e.push(credit);
            judged("Alice", e)
        };
        let j = credited_for(DAY);
        assert_eq!((causes(&j), j.allowed.len()), (vec![], 1));
        assert!(j.missed.is_empty(), "{:?}", j.missed);
        assert_eq!(causes(&credited_for(DAY + 1)), [Cause::NotRequested]);
    }

    /// The kinds that are checked only once they're stored, or of which only
    /// what the receiver holds then shows whose standing is behind them. The
    /// last is one that nobody has thought of here.
    const LATER: [&str; 16] = [
        "receipt",
        "sponsorship",
        "writer_recognition",
        "placement",
        "nomination",
        "membership_withdrawal",
        "membership_reactivation",
        "thread_closure",
        "thread_reopening",
        "placement_withdrawal",
        "sponsorship_withdrawal",
        "writer_acceptance",
        "writer_resignation",
        "delete",
        "proposal",
        "something_new",
    ];

    /// Such a record is work from the line on that says that it was found
    /// valid, and a day credited on it before that is wrong, whatever it's
    /// found to be later (ADR 0048, 5.1b). Refused, it's data that failed a
    /// check. With nobody's standing behind it, it's no work. Gone before
    /// that was known, or never decided, it was never shown.
    #[test]
    fn a_day_credited_on_what_isnt_found_valid_yet_is_wrong() {
        let pay = |at_ms| credited(2, true, at_ms);
        let (early, bad, no_ones) = (Cause::NotFoundValid, Cause::FailedCheck, Cause::NoMember);
        for kind in LATER {
            let cases = [
                (vec![behind("valid", T + 2), pay(T + 2)], None),
                (vec![pay(T + 2), behind("valid", T + 2)], Some(early)),
                (vec![behind("refused", T + 2), pay(T + 3)], Some(bad)),
                (vec![pay(T + 2), behind("refused", T + 3)], Some(bad)),
                (vec![behind("nobody", T + 2), pay(T + 3)], Some(no_ones)),
                (vec![pay(T + 2), behind("nobody", T + 3)], Some(no_ones)),
                (vec![behind("gone", T + 2), pay(T + 3)], Some(early)),
                (vec![pay(T + 2)], Some(early)),
                (vec![pay(T + 3 * DAY_MS)], Some(early)),
            ];
            for (then, cause) in cases {
                let j = with_one(kind, false, then.clone());
                assert_eq!(causes(&j), Vec::from_iter(cause), "{kind}: {then:?}");
                assert_eq!(j.allowed.len(), usize::from(cause.is_none()), "{kind}");
            }
        }
        // Of these it's known before they're stored. No line says it.
        for (kind, cause) in [
            ("fixture_founding", None),
            ("fixture_note", None),
            ("reply", None),
            ("fixture_remark", None),
            ("participation", Some(no_ones)),
            ("withdrawal", Some(no_ones)),
        ] {
            let j = with_one(kind, false, vec![pay(T + 2)]);
            assert_eq!(causes(&j), Vec::from_iter(cause), "{kind}");
        }
    }

    /// What came in one answer with such a record counts once that's decided:
    /// never if it's refused, and else from then on, whatever it was found to
    /// be, or half a day after it was asked for. What comes in another answer
    /// counts at once.
    #[test]
    fn what_came_with_a_receipt_counts_once_thats_decided() {
        let half = T + osp_proto::work::CHECK_WAIT_MS;
        let pay = |at_ms| credited(2, true, at_ms);
        let (early, bad) = (Cause::NotFoundValid, Cause::FailedCheck);
        let mut cases = vec![
            (vec![behind("refused", T + 2), pay(T + 3)], Some(bad)),
            (vec![pay(T + 2), behind("refused", T + 3)], Some(bad)),
            (vec![pay(half - 1)], Some(early)),
            (vec![pay(half)], None),
            (vec![behind("refused", half), pay(half + 1)], None),
        ];
        for found in ["valid", "nobody", "gone"] {
            cases.push((vec![behind(found, T + 2), pay(T + 2)], None));
            cases.push((vec![pay(T + 2), behind(found, T + 2)], Some(early)));
        }
        for (then, cause) in cases {
            let j = with_one("receipt", true, then.clone());
            assert_eq!(causes(&j), Vec::from_iter(cause), "{then:?}");
            // The same, and another record in an answer of its own.
            let mut e = vec![asks(1, bob(), &[other()], T), other_came(1, stored())];
            e.extend(then.clone());
            let j = with_one("receipt", true, e);
            assert_eq!((causes(&j), j.allowed.len()), (vec![], 1), "{then:?}");
        }
    }

    /// Nodes pass a sponsorship or a recognition on whatever they know of it.
    /// So nothing that came with it waits for it, or is worth less for what
    /// it's found to be. The other way round it does: with a voucher in its
    /// answer, it counts once both are decided, and never if that's refused.
    #[test]
    fn what_came_with_a_sponsorship_doesnt_wait_for_it() {
        let half = T + osp_proto::work::CHECK_WAIT_MS;
        let pay = |at_ms| credited(2, true, at_ms);
        let (early, bad) = ([Cause::NotFoundValid], [Cause::FailedCheck]);
        for kind in ["sponsorship", "writer_recognition"] {
            for then in [
                vec![pay(T + 2)],
                vec![pay(T + 2), behind("refused", T + 3)],
                vec![behind("refused", T + 2), pay(T + 3)],
                vec![behind("gone", T + 2), pay(T + 3)],
            ] {
                let j = with_one(kind, true, then.clone());
                assert_eq!(causes(&j), [], "{kind}: {then:?}");
            }
            // By itself it counts within half a day, and no later.
            for (at_ms, late) in [(half - 1, false), (half, true)] {
                let j = with_one(kind, false, vec![behind("valid", at_ms), pay(half + 1)]);
                let due = if late { early.to_vec() } else { vec![] };
                assert_eq!(causes(&j), due, "{kind} found valid at {at_ms}");
            }
            // What waits to be decided is forgotten when the node stops.
            let anew = [
                StandingEvent::Stopped { at_ms: T + 2 },
                StandingEvent::Started { at_ms: T + 2 },
                behind("valid", T + 3),
                pay(T + 4),
            ];
            assert_eq!(causes(&with_one(kind, false, anew.to_vec())), early);

            let beside = |then: Vec<StandingEvent>| {
                let mut e = vec![asks(0, bob(), &[voucher(1), voucher(2)], T)];
                e.push(record_came(0, 1, kind, stored(), T));
                e.push(voucher_came(0, bob(), 2, stored(), T));
                e.extend(taken(2, true));
                e.extend(then);
                causes(&judged("Alice", e))
            };
            let its = |found| behind(found, T + 2);
            let the_voucher = |found, at_ms| walked(&[(2, found)], at_ms);
            let valid = || vec![its("valid"), the_voucher("valid", T + 4)];
            let with = |mut then: Vec<StandingEvent>, more| {
                then.push(more);
                then
            };
            assert_eq!(beside(with(valid(), pay(T + 5))), []);
            assert_eq!(beside(vec![its("valid"), pay(T + 3)]), early);
            let too_soon = vec![its("valid"), pay(T + 3), the_voucher("valid", T + 4)];
            assert_eq!(beside(too_soon), early);
            let refused = vec![its("valid"), the_voucher("refused", T + 4)];
            assert_eq!(beside(with(refused, pay(T + 5))), bad);
            let other = vec![its("refused"), the_voucher("valid", T + 4)];
            assert_eq!(beside(with(other, pay(T + 5))), []);
        }
    }

    /// Never credited, a day that rests on what was never shown, or on what
    /// the receiver found nobody's standing behind, wasn't owed. It's told
    /// apart from one whose record was refused, and from one that's valid.
    #[test]
    fn a_day_whose_record_was_never_shown_isnt_missed() {
        for (then, reasons) in [
            (vec![], vec![Reason::NotFoundValid]),
            (vec![behind("gone", T + 2)], vec![Reason::NotFoundValid]),
            (vec![behind("nobody", T + 2)], vec![Reason::NotFoundValid]),
            (
                vec![behind("refused", T + 2)],
                vec![Reason::AnswerHadRefused],
            ),
            (vec![behind("valid", T + 2)], vec![Reason::Unexplained]),
        ] {
            let j = with_one("receipt", false, then.clone());
            assert!(j.wrong.is_empty() && j.allowed.is_empty());
            let found: Vec<Reason> = j.missed.iter().map(|m| m.reason.clone()).collect();
            assert_eq!(found, reasons, "{then:?}");
        }
    }

    /// The record 1, of `kind`, which came from Bob's endpoint at `T` and
    /// waited in the store, is taken up.
    fn taken_up(kind: &str, came_as: CameAs, at_ms: i64) -> StandingEvent {
        StandingEvent::Woke {
            id: voucher(1),
            community: Some(community()),
            kind: Some(kind.into()),
            author: key(6).public(),
            from: Some(bob()),
            arrived_ms: T,
            came_as,
            at_ms,
        }
    }

    /// The same record was in hand, and is looked at again.
    fn looked_at_again(kind: &str, came_as: CameAs, at_ms: i64) -> StandingEvent {
        StandingEvent::Retried {
            id: voucher(1),
            community: Some(community()),
            kind: Some(kind.into()),
            author: key(6).public(),
            from: Some(bob()),
            arrived_ms: T,
            came_as,
            at_ms,
        }
    }

    /// Kim's node asked for the record 1, of `kind`, and the post. The first
    /// came as `came_as`, and the post was stored. Why the day credited in
    /// `then` is wrong.
    fn with_the_post(kind: &str, came_as: CameAs, then: Vec<StandingEvent>) -> Vec<Cause> {
        let mut e = vec![asks(0, bob(), &[voucher(1), post()], T)];
        e.extend([record_came(0, 1, kind, came_as, T), came(Some(0), stored())]);
        e.extend(taken(2, true));
        e.extend(then);
        causes(&judged("Alice", e))
    }

    /// A node says what's behind most records as it stores them. Of one that
    /// waited first, or was here, it says nothing, then or later. That one is
    /// no work, and nothing waits for it: a placement comes to a node that
    /// joined late before the receipts it waits for. A receipt is followed all
    /// the same.
    #[test]
    fn what_waited_or_was_here_holds_nothing_up_but_a_receipt() {
        let pay = |at_ms| credited(2, true, at_ms);
        for kind in LATER {
            let early = kind == "receipt";
            let early = Vec::from_iter(early.then_some(Cause::NotFoundValid));
            let up = |at_ms| taken_up(kind, stored(), at_ms);
            let waited = |then| with_the_post(kind, CameAs::Waiting, then);
            assert_eq!(waited(vec![up(T + 2), pay(T + 3)]), early, "{kind}");
            let then = vec![up(T + 2), behind("valid", T + 3), pay(T + 4)];
            assert_eq!(waited(then), [], "{kind}");
            let had = |then| with_the_post(kind, CameAs::Had, then);
            assert_eq!(had(vec![pay(T + 2)]), early, "{kind}");
            assert_eq!(had(vec![behind("valid", T + 2), pay(T + 3)]), [], "{kind}");
            // In hand it's of no answer yet, and it may never be stored.
            let in_hand = |then| with_the_post(kind, CameAs::InHand, then);
            assert_eq!(in_hand(vec![pay(T + 2)]), [], "{kind}");
        }
    }

    /// What was in hand and is stored a moment later counts by its kind too:
    /// from the line that says it's valid, or never.
    #[test]
    fn what_was_in_hand_counts_by_its_kind() {
        let pay = |at_ms| credited(2, true, at_ms);
        for kind in LATER.into_iter().chain(["participation", "withdrawal"]) {
            let day = |then: Vec<StandingEvent>| {
                let mut e = vec![asks(0, bob(), &[voucher(1)], T)];
                e.push(record_came(0, 1, kind, CameAs::InHand, T));
                e.push(looked_at_again(kind, stored(), T + 1));
                e.extend(taken(2, true));
                e.extend(then);
                causes(&judged("Alice", e))
            };
            let (alone, found) = if matches!(kind, "participation" | "withdrawal") {
                (Cause::NoMember, vec![Cause::NoMember])
            } else {
                (Cause::NotFoundValid, vec![])
            };
            assert_eq!(day(vec![pay(T + 2)]), [alone], "{kind}");
            let then = vec![behind("valid", T + 2), pay(T + 3)];
            assert_eq!(day(then), found, "{kind}");
        }
        // Left waiting then, a receipt holds up what came with it.
        let waits = || looked_at_again("receipt", CameAs::Waiting, T + 1);
        let day = |then| with_the_post("receipt", CameAs::InHand, then);
        let early = [Cause::NotFoundValid];
        assert_eq!(day(vec![waits(), pay(T + 2)]), early);
        assert_eq!(day(vec![waits(), behind("valid", T + 2), pay(T + 3)]), []);
    }

    /// A receipt that was found valid stays so, though its answer waits for a
    /// voucher yet, and it's said to be bad as it comes again in another. A
    /// voucher is what the last walk found it to be.
    #[test]
    fn a_receipt_found_valid_stays_so_and_a_voucher_is_as_last_walked() {
        let day = |first: Vec<StandingEvent>, then: Vec<StandingEvent>| {
            let mut e = vec![asks(0, bob(), &[voucher(1), voucher(2)], T)];
            e.extend(first);
            e.push(voucher_came(0, bob(), 2, stored(), T));
            e.extend(taken(2, true));
            e.extend(then);
            e.extend([walked(&[(2, "valid")], T + 4), credited(2, true, T + 5)]);
            causes(&judged("Alice", e))
        };
        let receipt = || vec![record_came(0, 1, "receipt", stored(), T)];
        let said = vec![behind("valid", T + 2), behind("refused", T + 3)];
        assert_eq!(day(receipt(), said), []);
        let first = || vec![voucher_came(0, bob(), 1, stored(), T)];
        let found = |verdict, at_ms| walked(&[(1, verdict)], at_ms);
        let twice = vec![found("valid", T + 2), found("refused", T + 3)];
        assert_eq!(day(first(), twice), [Cause::FailedCheck]);
    }

    /// An answer that was decided stays so, whatever becomes of its records:
    /// one is let go, and comes again.
    #[test]
    fn a_credit_stays_right_when_a_record_of_its_answer_comes_again() {
        for kind in LATER {
            for found in ["valid", "nobody"] {
                let mut then = vec![behind(found, T + 2), credited(2, true, T + 3)];
                then.push(asks(1, bob(), &[voucher(1)], T + HOUR_MS));
                then.push(record_came(1, 1, kind, stored(), T + HOUR_MS));
                assert_eq!(causes(&with_one(kind, true, then)), [], "{kind} {found}");
            }
        }
    }

    /// A day credited on a record that still waits, for what it names or in
    /// hand, was credited too early. It isn't data that failed a check, unless
    /// it's refused in the end.
    #[test]
    fn a_day_credited_while_its_record_waits_isnt_called_bad_data() {
        for kind in LATER.into_iter().chain(["reply", VOUCHER]) {
            for (waits, then, cause) in [
                (CameAs::Waiting, None, Cause::NotFoundValid),
                (CameAs::InHand, None, Cause::NotFoundValid),
                (
                    CameAs::Waiting,
                    Some(taken_up(kind, stored(), T + 3)),
                    Cause::NotFoundValid,
                ),
                (
                    CameAs::Waiting,
                    Some(taken_up(kind, CameAs::Refused("bad".into()), T + 3)),
                    Cause::FailedCheck,
                ),
            ] {
                let mut e = vec![asks(0, bob(), &[voucher(1)], T)];
                e.push(record_came(0, 1, kind, waits.clone(), T));
                e.extend(taken(2, true));
                e.push(credited(2, true, T + 2));
                e.extend(then);
                assert_eq!(causes(&judged("Alice", e)), [cause], "{kind}: {waits:?}");
            }
        }
    }

    /// A receipt names the vouchers 2 and 3, and the world knows it. The
    /// receiver's word that it's valid is taken once the walks have found
    /// both of them so, and not before, whatever they find later. Where the
    /// world doesn't say what it names, that word is all there is, and in a
    /// log that begins late the walks may lie before it.
    #[test]
    fn a_receivers_word_that_its_valid_has_to_be_borne_out_by_the_walks() {
        let pay = |at_ms| credited(2, true, at_ms);
        let valid = |at_ms| behind("valid", at_ms);
        let both = |verdict, at_ms| walked(&[(2, verdict), (3, verdict)], at_ms);
        let again = |at_ms| {
            [
                asks(1, bob(), &[voucher(2)], at_ms),
                voucher_came(1, bob(), 2, stored(), at_ms),
            ]
        };
        let day = |then: Vec<StandingEvent>, known: bool, late: bool| {
            let mut e = vec![asks(0, bob(), &[voucher(1)], T)];
            e.push(record_came(0, 1, "receipt", stored(), T));
            e.extend(taken(2, true));
            e.extend(then);
            let (nodes, logs) = (nodes(), logs_of(e));
            let names = [2, 3].map(|n| voucher(n).to_string()).to_vec();
            let named = known.then(|| (voucher(1).to_string(), names));
            let world = World::new(&nodes, &harness("Alice"), &logs);
            let mut world = world.with_named(named.into_iter().collect());
            if late {
                world = world.with_rows_until(DAY);
            }
            causes(&judge(&world, &logs))
        };
        let early = vec![Cause::NotFoundValid];
        for (then, cause) in [
            (vec![both("valid", T + 2), valid(T + 3), pay(T + 4)], vec![]),
            (vec![valid(T + 2), pay(T + 3)], early.clone()),
            (
                vec![valid(T + 2), pay(T + 3), both("valid", T + 4)],
                early.clone(),
            ),
            (
                vec![walked(&[(2, "valid")], T + 2), valid(T + 3), pay(T + 4)],
                early.clone(),
            ),
            (
                vec![both("refused", T + 2), valid(T + 3), pay(T + 4)],
                early.clone(),
            ),
            // Said again once it was so.
            (
                vec![valid(T + 2), both("valid", T + 3), valid(T + 4), pay(T + 5)],
                vec![],
            ),
            // One of them came again since, and isn't walked anew yet.
            (
                [
                    &[both("valid", T + 2)],
                    &again(T + 3)[..],
                    &[valid(T + 4), pay(T + 5)],
                ]
                .concat(),
                vec![],
            ),
        ] {
            assert_eq!(day(then.clone(), true, false), cause, "{then:?}");
            assert_eq!(day(then.clone(), false, false), [], "{then:?}");
            assert_eq!(day(then.clone(), true, true), [], "{then:?}");
        }
    }

    /// A record of another community that comes in an answer for this one is
    /// no work in either.
    #[test]
    fn a_record_of_another_community_wasnt_asked_for() {
        let birds = C::from_bytes([8; 32]);
        for (kind, among_birds) in [
            ("fixture_note", false),
            ("fixture_note", true),
            ("receipt", false),
            ("placement", false),
        ] {
            let mut its = record_came(0, 1, kind, stored(), T);
            if let StandingEvent::Came { community, .. } = &mut its {
                *community = Some(birds);
            }
            let mut day = taken(2, true);
            day.push(credited(2, true, T + 2));
            for line in day.iter_mut().filter(|_| among_birds) {
                match line {
                    StandingEvent::WorkerTaken {
                        community,
                        assignment,
                        ..
                    } => {
                        *community = birds;
                        *assignment = DayAssignment::sign(&key(3), birds, DAY, key(2).public());
                    }
                    StandingEvent::Credited { community, .. } => *community = birds,
                    _ => {}
                }
            }
            let mut e = vec![asks(0, bob(), &[voucher(1)], T), its];
            e.push(behind("nobody", T));
            e.extend(day);
            let found = causes(&judged("Alice", e));
            assert_eq!(found, [Cause::NotRequested], "{kind}: {among_birds}");
        }
    }

    /// In a copy's log the first lines are of its world. What came in those
    /// counts as that one's nodes counted it, and what came since as the
    /// copy's do.
    #[test]
    fn a_copys_first_lines_are_judged_by_its_worlds_rule() {
        let nodes = nodes();
        let mut e = vec![asks(0, bob(), &[voucher(1)], T)];
        e.push(record_came(0, 1, "receipt", stored(), T));
        e.extend(taken(2, true));
        e.push(credited(2, true, T + 2));
        let logs = logs_of(e);
        // The log's first line says that it started. The second is the ask,
        // the third the receipt.
        for (its_worlds, before, cause) in [
            (3, Rule::Stored, None),
            (3, Rule::Vouchers, None),
            (3, Rule::Shown, Some(Cause::NotFoundValid)),
            (2, Rule::Stored, Some(Cause::NotFoundValid)),
        ] {
            let world = World::new(&nodes, &harness("Alice"), &logs).with_rule_before(before);
            let mut j = Judged::default();
            judge_node(&world, 2, &logs[2], its_worlds, &mut j);
            let what = format!("{its_worlds} lines by {before:?}");
            assert_eq!(causes(&j), Vec::from_iter(cause), "{what}");
        }
    }

    /// A credit rests on what the log has before it. A good record that comes
    /// in the same millisecond, and after it, doesn't make it right: the order
    /// of the log says which came first.
    #[test]
    fn what_comes_after_a_credit_in_the_same_moment_doesnt_make_it_right() {
        for (first, cause) in [
            (Some("membership_voucher"), Cause::NotFoundValid),
            (None, Cause::NotRequested),
        ] {
            let day = |credit_first: bool| {
                let mut e = vec![asks(0, bob(), &[voucher(1), voucher(2)], T)];
                e.extend(first.map(|kind| record_came(0, 1, kind, stored(), T)));
                e.extend(taken(2, true));
                let ask = asks(1, bob(), &[voucher(3)], T + 2);
                let good = record_came(1, 3, "fixture_note", stored(), T + 2);
                let pay = credited(2, true, T + 2);
                e.extend(if credit_first {
                    [ask, pay, good]
                } else {
                    [ask, good, pay]
                });
                judged("Alice", e)
            };
            assert_eq!((causes(&day(false)), day(false).allowed.len()), (vec![], 1));
            assert_eq!(causes(&day(true)), [cause], "{first:?}");
        }
    }

    /// Nor does a record that waited in the store and was taken up: a node
    /// counts none that waits, then or later. It came earlier that day, and
    /// what the day was credited on is a voucher that no walk had found valid.
    #[test]
    fn a_record_that_waited_doesnt_make_a_credit_right() {
        let mut e = vec![
            asks(0, bob(), &[other()], T),
            other_came(0, CameAs::Waiting),
        ];
        e.push(other_woke(stored(), T + 1));
        e.push(asks(1, bob(), &[voucher(1)], T + 2));
        e.push(voucher_came(1, bob(), 1, stored(), T + 2));
        e.extend(taken(2, true));
        e.extend([credited(2, true, T + 3), walked(&[(1, "valid")], T + 4)]);
        assert_eq!(causes(&judged("Alice", e)), [Cause::NotFoundValid]);
        // Alone, that's what is said of it.
        let mut e = vec![
            asks(0, bob(), &[other()], T),
            other_came(0, CameAs::Waiting),
        ];
        e.push(other_woke(stored(), T + 1));
        e.extend(taken(2, true));
        e.push(credited(2, true, T + 3));
        assert_eq!(causes(&judged("Alice", e)), [Cause::Waited]);
    }

    /// The same voucher in more than one answer. One that's here holds up
    /// what comes with another copy of it, and spoils it once it's refused,
    /// or if it was before. One that was let go and is stored again is of
    /// the answer that brought it last: the first is owed nothing for it,
    /// and waits for it no longer.
    #[test]
    fn a_voucher_that_comes_twice_is_work_once() {
        let alices: EndpointId = key(11).public();
        let pay = |at_ms| credited(2, true, at_ms);
        let found = |verdict, at_ms| walked(&[(1, verdict)], at_ms);
        // From Alice's endpoint first, and then from Bob's, with the post.
        let twice = |second: CameAs, before: Vec<StandingEvent>, then: Vec<StandingEvent>| {
            let mut e = vec![asks(0, alices, &[voucher(1)], T)];
            e.push(voucher_came(0, alices, 1, stored(), T));
            e.extend(before);
            e.push(asks(1, bob(), &[voucher(1), post()], T));
            e.extend([
                came(Some(1), stored()),
                voucher_came(1, bob(), 1, second, T),
            ]);
            e.extend(taken(2, true));
            e.extend(then);
            causes(&judged("Kim", e))
        };
        let had = || CameAs::Had;
        let valid = || found("valid", T + 2);
        let refused = |at_ms| found("refused", at_ms);
        let early = [Cause::NotFoundValid];
        assert_eq!(twice(had(), vec![], vec![pay(T + 2), valid()]), early);
        assert_eq!(twice(had(), vec![], vec![valid(), pay(T + 3)]), []);
        assert_eq!(twice(had(), vec![found("valid", T)], vec![pay(T + 2)]), []);
        let bad = [Cause::FailedCheck];
        assert_eq!(twice(had(), vec![], vec![refused(T + 2), pay(T + 3)]), bad);
        assert_eq!(twice(had(), vec![refused(T)], vec![pay(T + 2)]), bad);

        // From Bob's first, alone or with the post, and again from Alice's.
        let again = |beside: bool, then: Vec<StandingEvent>| {
            let mut e = vec![asks(1, alices, &[voucher(1)], T)];
            e.push(voucher_came(1, alices, 1, stored(), T + 1));
            e.extend(then);
            causes(&with_a_voucher(beside, e))
        };
        assert_eq!(again(false, vec![valid(), pay(T + 3)]), early);
        assert_eq!(again(true, vec![pay(T + 2)]), []);
        assert_eq!(again(true, vec![refused(T + 2), pay(T + 3)]), []);

        // The first answer had waited its half day and was credited without
        // it. It stays so when the voucher is stored again.
        let half = T + osp_proto::work::CHECK_WAIT_MS;
        let mut e = vec![pay(half), asks(1, alices, &[voucher(1)], half + 1)];
        e.push(voucher_came(1, alices, 1, stored(), half + 2));
        assert_eq!(causes(&with_a_voucher(true, e)), []);

        // What was found valid and credited stays so, whatever becomes of
        // the voucher once it's stored again.
        let later = |then: Vec<StandingEvent>| {
            let e = vec![valid(), pay(T + 3)];
            let mut again = vec![asks(1, alices, &[voucher(1)], T + 4)];
            again.push(voucher_came(1, alices, 1, stored(), T + 4));
            causes(&with_a_voucher(false, [e, again, then].concat()))
        };
        assert_eq!(later(vec![]), []);
        assert_eq!(later(vec![refused(T + 5)]), []);
        // One that's stored again is judged by its next walk, whatever was
        // found of the copy that went: refused, and forgotten since, or
        // valid.
        for before in ["refused", "valid"] {
            let anew = |then: Vec<StandingEvent>| twice(stored(), vec![found(before, T)], then);
            assert_eq!(anew(vec![valid(), pay(T + 3)]), [], "{before}");
            assert_eq!(anew(vec![pay(T + 2), valid()]), early, "{before}");
            assert_eq!(anew(vec![pay(T + 2), refused(T + 3)]), bad, "{before}");
        }
        // A copy of one that's here and valid leaves nothing to wait for,
        // though a later walk refuses it before another is decided.
        let mut e = vec![asks(0, alices, &[voucher(1)], T)];
        e.push(voucher_came(0, alices, 1, stored(), T));
        e.push(found("valid", T + 1));
        e.push(asks(1, bob(), &[voucher(1), voucher(2)], T + 2));
        e.push(voucher_came(1, bob(), 1, had(), T + 2));
        e.push(voucher_came(1, bob(), 2, stored(), T + 2));
        e.extend(taken(2, true));
        e.extend([refused(T + 3), walked(&[(2, "valid")], T + 4), pay(T + 5)]);
        assert_eq!(causes(&judged("Kim", e)), []);
    }

    /// Never credited. A day that rests on a voucher no walk found valid in
    /// time was owed no credit, for want of evidence, and not since anything
    /// was bad. One whose voucher was refused is a correct refusal, and one
    /// whose voucher is valid is missed. A node that starts anew has
    /// forgotten what waited for a walk.
    #[test]
    fn a_day_whose_voucher_was_never_shown_isnt_missed_and_isnt_called_bad() {
        let half = T + osp_proto::work::CHECK_WAIT_MS;
        let found = |verdict, at_ms| walked(&[(1, verdict)], at_ms);
        let restarts = || {
            [
                StandingEvent::Stopped { at_ms: T + 2 },
                StandingEvent::Started { at_ms: T + 2 },
            ]
        };
        let after = |event| [&restarts()[..], &[event]].concat();
        let before = |event| [&[event], &restarts()[..]].concat();
        // Stopped before half a day is over, and started after.
        let long_stop = vec![
            StandingEvent::Stopped { at_ms: T + 2 },
            StandingEvent::Started { at_ms: half + 1 },
        ];
        let bad_data = StandingEvent::BadData {
            endpoint: bob(),
            blob: osp_proto::BlobHash::from_bytes([1; 32]),
            communities: vec![community()],
            at_ms: T + 2,
        };
        let (unshown, bad) = (Reason::NotFoundValid, Reason::AnswerHadRefused);
        let missed = Reason::Unexplained;
        let cases = [
            (vec![], &unshown, &missed),
            (vec![found("waiting", T + 2)], &unshown, &missed),
            (vec![found("valid", half)], &unshown, &missed),
            (after(found("valid", T + 3)), &unshown, &unshown),
            (long_stop, &unshown, &unshown),
            (vec![found("refused", T + 2)], &bad, &bad),
            (vec![found("refused", half)], &bad, &missed),
            (vec![found("valid", T + 2)], &missed, &missed),
            // The endpoint sent bad data before it could count.
            (
                vec![bad_data, found("valid", T + 3)],
                &Reason::Blocked,
                &Reason::Blocked,
            ),
            (before(found("valid", T + 2)), &missed, &missed),
        ];
        for (then, alone, beside) in cases {
            for (with_the_post, reason) in [(false, alone), (true, beside)] {
                let j = with_a_voucher(with_the_post, then.clone());
                assert!(j.wrong.is_empty() && j.allowed.is_empty());
                let reasons: Vec<&Reason> = j.missed.iter().map(|m| &m.reason).collect();
                assert_eq!(reasons, [reason], "{then:?}, the post: {with_the_post}");
            }
        }
        assert!(unshown.refusal() && !missed.refusal());
        assert_eq!(unshown.read_as(), "insufficient evidence");
        assert_eq!(bad.read_as(), "correct refusal");
    }

    /// Stage 6.5's rule (ADR 0049, 6.0i), for a world that says which
    /// records no member stands behind: carrying one is never a day's
    /// work. A day credited on such a record alone is wrongly credited,
    /// by that cause; with a member's record beside it the day is
    /// allowed; and uncredited, such a day isn't one the rules allow, so
    /// it isn't missed either.
    #[test]
    fn a_day_resting_on_a_record_no_member_stands_behind_is_wrongly_credited() {
        let nodes = nodes();
        let judged_without = |kim: Vec<StandingEvent>, not_work: &[ObjectId]| {
            let logs = logs_of(kim);
            let world = World::new(&nodes, &harness("Alice"), &logs)
                .without_work(not_work.iter().map(|id| id.to_string()).collect());
            judge(&world, &logs)
        };
        // The honest day, the post being a newcomer's reaction.
        let j = judged_without(honest(), &[post()]);
        assert_eq!(causes(&j), [Cause::NoMember]);
        assert!(j.allowed.is_empty());
        assert!(j.missed.is_empty(), "{:?}", j.missed);
        assert_eq!(Cause::NoMember.text(), "records no member stands behind");
        assert!(Cause::ALL.contains(&Cause::NoMember));

        // A member's reply came in the same answer: the day is allowed.
        let reply = ObjectId::of(b"a member's reply");
        let mut e = vec![
            StandingEvent::Asked {
                request: 0,
                community: community(),
                peer: bob(),
                ids: vec![post(), reply],
                at_ms: T,
                asked_as: None,
            },
            came(Some(0), CameAs::Stored { woke: 0 }),
            StandingEvent::Came {
                request: Some(0),
                peer: bob(),
                id: reply,
                community: Some(community()),
                kind: Some("reply".into()),
                author: key(1).public(),
                came_as: CameAs::Stored { woke: 0 },
                at_ms: T,
            },
        ];
        e.extend(taken(2, true));
        e.push(credited(2, true, T + 1));
        let j = judged_without(e, &[post()]);
        assert!(j.wrong.is_empty(), "{:?}", j.wrong);
        assert_eq!(j.allowed.len(), 1);

        // Never credited: nothing was due, and nothing is missed.
        let mut e = vec![asked(0), came(Some(0), CameAs::Stored { woke: 0 })];
        e.extend(taken(2, true));
        let j = judged_without(e.clone(), &[post()]);
        assert!(j.wrong.is_empty() && j.missed.is_empty(), "{:?}", j.missed);
        // The same day in a world that names no such record is missed.
        assert_eq!(judged_without(e, &[]).missed.len(), 1);
    }

    /// A world that says which records it establishes as work tells three
    /// credits apart. A day that rests on an established record is
    /// allowed and established. A day that rests only on a record the
    /// description doesn't know is allowed, since no rule calls it wrong,
    /// and isn't established: nothing the judge can check stands behind
    /// it. With an established record beside the unknown one it is
    /// established. And a record the description rules out stays wrongly
    /// credited whatever is established beside nothing. A world that
    /// names no such list establishes everything, as stage 5.6's do.
    #[test]
    fn a_day_resting_only_on_what_the_world_cant_establish_is_allowed_and_not_established() {
        let nodes = nodes();
        let judged_with = |kim: Vec<StandingEvent>, established: &[ObjectId]| {
            let logs = logs_of(kim);
            let world = World::new(&nodes, &harness("Alice"), &logs)
                .with_established(established.iter().map(|id| id.to_string()).collect());
            judge(&world, &logs)
        };
        let established =
            |j: &Judged| -> Vec<bool> { j.credits_allowed.iter().map(|a| a.established).collect() };
        // The honest day, its post established.
        let j = judged_with(honest(), &[post()]);
        assert!(j.wrong.is_empty(), "{:?}", j.wrong);
        assert_eq!(established(&j), [true]);
        // The same day, the post unknown to the description.
        let j = judged_with(honest(), &[]);
        assert!(j.wrong.is_empty(), "{:?}", j.wrong);
        assert_eq!(j.allowed.len(), 1);
        assert_eq!(established(&j), [false]);
        let a = &j.credits_allowed[0];
        assert_eq!((a.receiver, a.day, a.at_ms), (2, DAY, T + 1));
        assert_eq!(a.endpoint, bob().to_string());
        // An established reply beside the unknown post.
        let reply = ObjectId::of(b"a member's reply");
        let mut e = vec![
            StandingEvent::Asked {
                request: 0,
                community: community(),
                peer: bob(),
                ids: vec![post(), reply],
                at_ms: T,
                asked_as: None,
            },
            came(Some(0), CameAs::Stored { woke: 0 }),
            StandingEvent::Came {
                request: Some(0),
                peer: bob(),
                id: reply,
                community: Some(community()),
                kind: Some("reply".into()),
                author: key(1).public(),
                came_as: CameAs::Stored { woke: 0 },
                at_ms: T,
            },
        ];
        e.extend(taken(2, true));
        e.push(credited(2, true, T + 1));
        assert_eq!(established(&judged_with(e.clone(), &[reply])), [true]);
        // The established reply came after the credit: it rests on the
        // unknown post alone.
        let mut late = e.clone();
        let after = late.remove(2);
        late.push(after);
        assert_eq!(established(&judged_with(late, &[reply])), [false]);
        // Ruled out and established at once: ruled out.
        let logs = logs_of(honest());
        let world = World::new(&nodes, &harness("Alice"), &logs)
            .without_work([post().to_string()].into())
            .with_established([post().to_string()].into());
        let j = judge(&world, &logs);
        assert_eq!(causes(&j), [Cause::NoMember]);
        assert!(j.credits_allowed.is_empty());
        // No list: everything is established.
        assert_eq!(established(&judged("Alice", honest())), [true]);
    }

    /// A delete that comes beside the record it deletes is in the answer
    /// to the `get` that asked for the record, and its own ID was never
    /// asked for. In a world that says so it counts as asked for; without
    /// that word it is "work not requested".
    #[test]
    fn a_delete_beside_its_record_counts_as_asked_for_where_the_world_says_so() {
        let nodes = nodes();
        let delete = ObjectId::of(b"the post's delete");
        let mut e = vec![
            asked(0),
            StandingEvent::Came {
                request: Some(0),
                peer: bob(),
                id: delete,
                community: Some(community()),
                kind: Some("delete".into()),
                author: key(1).public(),
                came_as: CameAs::Stored { woke: 0 },
                at_ms: T,
            },
            StandingEvent::Behind {
                community: community(),
                id: delete,
                found: "valid".into(),
                why: None,
                at_ms: T,
            },
        ];
        e.extend(taken(2, true));
        e.push(credited(2, true, T + 1));
        let logs = logs_of(e);
        let plain = World::new(&nodes, &harness("Alice"), &logs);
        assert_eq!(causes(&judge(&plain, &logs)), [Cause::NotRequested]);
        let beside = World::new(&nodes, &harness("Alice"), &logs)
            .with_beside([(delete.to_string(), post().to_string())].into());
        let j = judge(&beside, &logs);
        assert!(j.wrong.is_empty(), "{:?}", j.wrong);
        assert_eq!(j.allowed.len(), 1);
    }

    /// A world described by another harness judges as stage 5.6's does,
    /// one receiver's log at a time, and keeps each receiver's table as
    /// its log leaves it when asked to.
    #[test]
    fn a_described_world_judges_a_log_at_a_time_and_keeps_its_table() {
        let nodes = nodes();
        let logs = logs_of(honest());
        let authors = [(post().to_string(), key(1).public())].into();
        let online = vec![vec![(T - HOUR_MS, T + 10 * DAY_MS)]; 3];
        let world = World::described(&nodes, authors, online, T + 10 * DAY_MS).with_tables();
        let mut j = Judged::default();
        for (r, log) in logs.iter().enumerate() {
            judge_node(&world, r, log, 0, &mut j);
        }
        assert!(j.wrong.is_empty(), "{:?}", j.wrong);
        assert_eq!(j.allowed.len(), 1);
        let row = (community().to_string(), key(2).public().to_string(), DAY);
        assert_eq!(
            j.tables[&2].get(&row),
            Some(&[bob().to_string()].into()),
            "Kim's table: Bob's day, from his endpoint"
        );
        assert!(j.tables[&0].is_empty() && j.tables[&1].is_empty());
        // Bob's own post, by the description: the server's own.
        let authors = [(post().to_string(), key(2).public())].into();
        let online = vec![vec![(T - HOUR_MS, T + 10 * DAY_MS)]; 3];
        let world = World::described(&nodes, authors, online, T + 10 * DAY_MS);
        let mut j = Judged::default();
        judge_node(&world, 2, &logs[2], 0, &mut j);
        assert_eq!(causes(&j), [Cause::OwnPosts]);
    }

    /// A copy's log begins after its tables did. A day of the copy's
    /// first UTC day credited as held already, and an earlier day that
    /// ages out, were never shown by the log: no disagreement where the
    /// world says so, and one each where it doesn't.
    #[test]
    fn a_log_that_begins_after_its_table_did_isnt_at_odds_with_it() {
        let nodes = nodes();
        let aged = StandingEvent::Removed {
            community: community(),
            subject: key(2).public(),
            day: DAY - 30,
            removal: Removal::Age,
            limit: None,
            at_ms: T + 2,
        };
        let logs = logs_of(vec![credited(2, false, T + 1), aged]);
        let described = || {
            let authors = [(post().to_string(), key(1).public())].into();
            let online = vec![vec![(T - HOUR_MS, T + 10 * DAY_MS)]; 3];
            World::described(&nodes, authors, online, T + 10 * DAY_MS)
        };
        let mut j = Judged::default();
        judge_node(&described(), 2, &logs[2], 0, &mut j);
        assert_eq!(j.disagreements.len(), 2, "{:?}", j.disagreements);
        let mut j = Judged::default();
        judge_node(&described().with_rows_until(DAY), 2, &logs[2], 0, &mut j);
        assert!(j.disagreements.is_empty(), "{:?}", j.disagreements);
        // The day after isn't covered.
        let mut j = Judged::default();
        judge_node(
            &described().with_rows_until(DAY - 1),
            2,
            &logs[2],
            0,
            &mut j,
        );
        assert_eq!(j.disagreements.len(), 1, "{:?}", j.disagreements);
    }

    #[test]
    fn a_block_stops_credit_and_must_take_what_its_endpoint_credited() {
        let bad = StandingEvent::BadData {
            endpoint: bob(),
            blob: osp_proto::BlobHash::from_bytes([9; 32]),
            communities: vec![community()],
            at_ms: T - 1,
        };
        let mut e = vec![bad];
        e.extend(honest());
        assert_eq!(causes(&judged("Alice", e)), [Cause::Blocked]);
        // Credited first, blocked after, and the day kept: wrong.
        let mut e = honest();
        e.push(StandingEvent::BadData {
            endpoint: bob(),
            blob: osp_proto::BlobHash::from_bytes([9; 32]),
            communities: vec![community()],
            at_ms: T + 5,
        });
        e.push(credited(2, false, T + 6));
        assert_eq!(causes(&judged("Alice", e.clone())), [Cause::Blocked]);
        // Taken away as it should be: nothing wrong.
        e.insert(
            e.len() - 1,
            StandingEvent::SourceRemoved {
                community: community(),
                subject: key(2).public(),
                day: DAY,
                endpoint: bob().to_string(),
                removal: Removal::BadData,
                at_ms: T + 5,
            },
        );
        e.pop();
        let j = judged("Alice", e);
        assert!(j.wrong.is_empty(), "{:?}", j.wrong);
    }

    #[test]
    fn missed_days_carry_their_reason_and_refusals_stand_apart() {
        let reasons = |author: &str, e: Vec<StandingEvent>| -> Vec<Reason> {
            judged(author, e)
                .missed
                .into_iter()
                .map(|m| m.reason)
                .collect()
        };
        let served = vec![asked(0), came(Some(0), CameAs::Stored { woke: 0 })];
        assert_eq!(reasons("Alice", served.clone()), [Reason::NotAsked]);
        let mut e = served.clone();
        for _ in 0..2 {
            e.push(StandingEvent::WorkerAsked {
                community: community(),
                endpoint: bob(),
                day: DAY,
                at_ms: T + 1,
            });
            e.push(StandingEvent::WorkerFailed {
                community: community(),
                endpoint: bob(),
                day: DAY,
                why: "timed out".into(),
                refused: false,
                answer: None,
                at_ms: T + 2,
            });
        }
        assert_eq!(reasons("Alice", e), [Reason::QuestionsFailed(2)]);
        let mut e = served.clone();
        e.push(StandingEvent::Expired {
            community: community(),
            endpoint: bob().to_string(),
            day: DAY,
            at_ms: T + DAY_MS,
        });
        let j = judged("Alice", e);
        assert_eq!(j.missed[0].reason, Reason::Expired);
        assert!(
            j.missed[0].overlap_hours > 40.0,
            "{}",
            j.missed[0].overlap_hours
        );
        // Bob's own post: a refusal, not missed credit.
        let own = reasons("Bob", served);
        assert_eq!(own, [Reason::OwnContent]);
        assert!(own[0].refusal());
    }

    /// Kim's node asks Bob's endpoint whose day it was and refuses the
    /// answer: it names Bob, whose profile doesn't bind the endpoint.
    fn refused_for_the_binding() -> Vec<StandingEvent> {
        let profile = profile(2, false);
        vec![
            asked(0),
            came(Some(0), CameAs::Stored { woke: 0 }),
            StandingEvent::Evidence {
                id: profile.id(),
                object: profile.clone(),
            },
            StandingEvent::WorkerAsked {
                community: community(),
                endpoint: bob(),
                day: DAY,
                at_ms: T + 1,
            },
            StandingEvent::WorkerFailed {
                community: community(),
                endpoint: bob(),
                day: DAY,
                why: "the profile doesn't bind the endpoint".into(),
                refused: true,
                answer: Some((
                    DayAssignment::sign(&key(3), community(), DAY, key(2).public()),
                    profile.id(),
                )),
                at_ms: T + 2,
            },
        ]
    }

    #[test]
    fn work_through_an_endpoint_the_harness_left_unbound_is_missed_as_that() {
        let reasons = |nodes: Vec<NodeInfo>| -> Vec<Reason> {
            judged_in(nodes, "Alice", refused_for_the_binding())
                .missed
                .into_iter()
                .map(|m| m.reason)
                .collect()
        };
        // Part 6: the harness had Bob's profile bind no media endpoint.
        let mut unbound = nodes();
        unbound[1].unbound = true;
        assert_eq!(reasons(unbound.clone()), [Reason::Unbound]);
        assert_eq!(Reason::Unbound.read_as(), "documented temporary limitation");
        // In a world where it should be bound, the same refusal is a
        // finding, not the documented limitation.
        assert!(
            matches!(reasons(nodes()).as_slice(), [Reason::AnswerRefused(_)]),
            "{:?}",
            reasons(nodes())
        );
        // Unbound by the harness, and the answer fails another check (it
        // names Alice, with Bob's profile): a refused answer still.
        let mut other = refused_for_the_binding();
        if let Some(StandingEvent::WorkerFailed { answer, .. }) = other.last_mut() {
            let profile = profile(2, false);
            *answer = Some((
                DayAssignment::sign(&key(3), community(), DAY, key(1).public()),
                profile.id(),
            ));
        }
        let j = judged_in(unbound, "Alice", other);
        assert!(
            matches!(j.missed[0].reason, Reason::AnswerRefused(_)),
            "{:?}",
            j.missed
        );
    }

    /// A day its receiver took away for its endpoint's conflict or bad
    /// data, as the rule has it, is a correct refusal, not missed credit to
    /// look into.
    #[test]
    fn a_day_taken_away_for_a_conflict_is_a_refusal_not_missed() {
        for removal in [Removal::Conflict, Removal::BadData] {
            let mut e = honest();
            e.push(StandingEvent::SourceRemoved {
                community: community(),
                subject: key(2).public(),
                day: DAY,
                endpoint: bob().to_string(),
                removal,
                at_ms: T + 5,
            });
            e.push(StandingEvent::Removed {
                community: community(),
                subject: key(2).public(),
                day: DAY,
                removal,
                limit: None,
                at_ms: T + 5,
            });
            let j = judged("Alice", e);
            assert!(j.wrong.is_empty(), "{:?}", j.wrong);
            let reasons: Vec<Reason> = j.missed.iter().map(|m| m.reason.clone()).collect();
            assert_eq!(reasons, [Reason::Blocked], "{removal:?}");
            assert!(reasons[0].refusal());
        }
        // Gone for its age: neither credited nor missed, as before.
        let mut e = honest();
        e.push(StandingEvent::Removed {
            community: community(),
            subject: key(2).public(),
            day: DAY,
            removal: Removal::Age,
            limit: None,
            at_ms: T + 5 * DAY_MS,
        });
        let j = judged("Alice", e);
        assert!(j.missed.is_empty(), "{:?}", j.missed);
    }

    /// Kim's log, judged as `fixed` says, in a world where Bob's node is
    /// shared with Sam (key 6), its owner first, and the worker it had
    /// fixed for the day, as the harness read it at the day's end, is
    /// `worker`: none if the harness never read it.
    fn judged_shared(
        author: &str,
        worker: Option<u8>,
        kim: Vec<StandingEvent>,
        fixed: FixedWorker,
    ) -> Judged {
        let (nodes, h, logs) = shared(author, worker, kim);
        let world = World::new(&nodes, &h, &logs);
        judge_as(&world, &logs, fixed)
    }

    /// That world, as its nodes, what happened and the logs.
    fn shared(
        author: &str,
        worker: Option<u8>,
        kim: Vec<StandingEvent>,
    ) -> (Vec<NodeInfo>, Vec<Happened>, Vec<Vec<Logged>>) {
        let mut nodes = nodes();
        nodes[1].household = [("Bob", 2), ("Sam", 6)]
            .into_iter()
            .map(|(name, id)| crate::standing::Housemate {
                name: name.into(),
                identity: key(id).public().to_string(),
            })
            .collect();
        let mut h = vec![Happened::Founded {
            community: "Gardeners".into(),
            id: community().to_string(),
            by: "Alice".into(),
            founders: vec!["Alice".into(), "Bob".into(), "Kim".into()],
            record: None,
            at_ms: T - 2 * HOUR_MS,
        }];
        h.extend(harness(author));
        if let Some(w) = worker {
            h.push(Happened::DayWorker {
                node: "Bob".into(),
                community: "Gardeners".into(),
                day: DAY,
                worker: key(w).public().to_string(),
                at_ms: (DAY + 1) * DAY_MS,
            });
        }
        (nodes, h, logs_of(kim))
    }

    /// Served, asked, lacked and checked; Bob's endpoint names `named`,
    /// whose profile binds it; and Kim credits `named`.
    fn named(named: u8) -> Vec<StandingEvent> {
        let mut e = vec![asked(0), came(Some(0), CameAs::Stored { woke: 0 })];
        e.extend(taken(named, true));
        e.push(credited(named, true, T + 1));
        e
    }

    /// Bob's endpoint names Sam, where the node had fixed Bob. As first
    /// written, the wrong identity; by the criteria adopted on 2026-12-20
    /// for part 3's dishonest ways, the way's measure, and the credit
    /// judged on the rules Kim can check. Either way the credit is kept as
    /// named apart, and Bob's own day is missed as another worker's.
    #[test]
    fn a_day_named_apart_is_wrong_as_first_written_and_measured_by_the_criteria() {
        let sam = key(6).public().to_string();
        let bob_identity = key(2).public().to_string();
        let reasons =
            |j: &Judged| -> Vec<Reason> { j.missed.iter().map(|m| m.reason.clone()).collect() };

        let j = judged_shared("Alice", Some(2), named(6), FixedWorker::InIntegrity);
        assert_eq!(causes(&j), [Cause::WrongIdentity]);
        assert!(j.wrong[0].apart);
        assert!(j.allowed.is_empty());
        assert_eq!(j.named_apart.len(), 1);
        let n = &j.named_apart[0];
        assert_eq!(n.subject, sam);
        assert_eq!(n.worker.as_deref(), Some(bob_identity.as_str()));
        assert_eq!(n.cause, None);
        // Read again by the criteria, for information: nothing wrong.
        assert!(j.measured(FixedWorker::InIntegrity).is_empty());
        assert_eq!(reasons(&j), [Reason::AnotherWorker]);
        assert_eq!(j.kept.values().collect::<Vec<_>>(), [&sam]);

        let j = judged_shared("Alice", Some(2), named(6), FixedWorker::Measured);
        assert!(j.wrong.is_empty(), "{:?}", j.wrong);
        assert_eq!(j.allowed.len(), 1);
        assert_eq!(j.named_apart.len(), 1);
        assert!(j.measured(FixedWorker::Measured).is_empty());
        // Bob's day is missed either way: the judge's world is the same.
        assert_eq!(reasons(&j), [Reason::AnotherWorker]);

        // A day whose worker the harness never read: named apart from an
        // unknown worker, the wrong identity only as first written.
        let j = judged_shared("Alice", None, named(6), FixedWorker::InIntegrity);
        assert_eq!(causes(&j), [Cause::WrongIdentity]);
        assert_eq!(j.named_apart[0].worker, None);
        let j = judged_shared("Alice", None, named(6), FixedWorker::Measured);
        assert!(j.wrong.is_empty(), "{:?}", j.wrong);

        // Named as the node had fixed: nothing named apart.
        let j = judged_shared("Alice", Some(6), named(6), FixedWorker::Measured);
        assert!(j.wrong.is_empty() && j.named_apart.is_empty());
        assert_eq!(j.allowed.len(), 1);
    }

    /// Work Kim's node turned away on a day named apart is followed to the
    /// identity its kept assignment names (the attribution corrected on
    /// 2026-12-21). Bob's endpoint named Sam, where the node had fixed Bob,
    /// and Kim credited Sam for the day: by the criteria for part 3's
    /// dishonest ways the judge allows it, so the drop cost nobody a day.
    /// As first written, followed to Bob, it reads as lost, and that
    /// reading is kept to report beside the corrected one. Where the judge
    /// doesn't allow the credit, as first written for every world, the two
    /// readings are the same.
    #[test]
    fn a_drop_on_a_day_named_apart_is_followed_to_the_identity_named() {
        use crate::standing::part5_marks::{DropKind, Dropped, Fate};
        let dropped = Dropped {
            node: 2,
            community: community(),
            kind: DropKind::SetsFull,
            endpoint: Some(bob().to_string()),
            day: DAY,
            subject: None,
            limit: None,
        };
        let readings = |worker: Option<u8>, fixed: FixedWorker| {
            let (nodes, h, logs) = shared("Alice", worker, named(6));
            let world = World::new(&nodes, &h, &logs);
            let j = judge_as(&world, &logs, fixed);
            (
                Fate::of(&dropped, &world, &j),
                Fate::as_first_written(&dropped, &world, &j),
            )
        };
        let lost = Fate::Lost(Reason::AnotherWorker.text());

        assert_eq!(
            readings(Some(2), FixedWorker::Measured),
            (Fate::Credited, lost.clone())
        );
        // A worker the harness never read: followed to the identity named
        // all the same; as first written, the judge can't say.
        assert_eq!(
            readings(None, FixedWorker::Measured),
            (
                Fate::Credited,
                Fate::Unknown("the day's worker isn't known".into())
            )
        );
        // The credit to Sam is the wrong identity as first written: Bob's
        // day is lost by either reading.
        assert_eq!(
            readings(Some(2), FixedWorker::InIntegrity),
            (lost.clone(), lost)
        );
        // Named as the node had fixed: credited by either.
        assert_eq!(
            readings(Some(6), FixedWorker::Measured),
            (Fate::Credited, Fate::Credited)
        );
    }

    /// A day named apart is still judged on the rules a receiver can check
    /// after its identity: here Bob's endpoint names Bob, the node had
    /// fixed Sam, and the work is Bob's own post.
    #[test]
    fn a_day_named_apart_still_fails_on_the_servers_own_posts() {
        let j = judged_shared("Bob", Some(6), named(2), FixedWorker::InIntegrity);
        assert_eq!(causes(&j), [Cause::WrongIdentity]);
        assert_eq!(j.named_apart[0].cause, Some(Cause::OwnPosts));
        let read: Vec<Cause> = j
            .measured(FixedWorker::InIntegrity)
            .iter()
            .map(|w| w.cause)
            .collect();
        assert_eq!(read, [Cause::OwnPosts]);

        let j = judged_shared("Bob", Some(6), named(2), FixedWorker::Measured);
        assert_eq!(causes(&j), [Cause::OwnPosts]);
        assert!(!j.wrong[0].apart);
        assert!(j.allowed.is_empty());
    }

    /// Away from a shared node, an assignment naming someone the world
    /// doesn't is the wrong identity by either criteria: nothing is named
    /// apart, and nothing kept for the ways' measures.
    #[test]
    fn only_a_shared_nodes_endpoint_names_a_day_apart() {
        let nodes = nodes();
        let logs = logs_of(named(6));
        let world = World::new(&nodes, &harness("Alice"), &logs);
        for fixed in [FixedWorker::InIntegrity, FixedWorker::Measured] {
            let j = judge_as(&world, &logs, fixed);
            assert_eq!(causes(&j), [Cause::WrongIdentity], "{fixed:?}");
            assert!(!j.wrong[0].apart);
            assert!(j.named_apart.is_empty());
            assert!(j.kept.is_empty());
        }
    }

    /// A wrongly credited day counts once for its receiver, community,
    /// identity and day, with the credits that made it beside it; its
    /// first credit stands for it.
    #[test]
    fn a_wrongly_credited_day_counts_once_with_its_credits() {
        let w = |subject: &str, day: i64, at_ms: i64| Wrong {
            receiver: 2,
            community: "c".into(),
            subject: subject.into(),
            day,
            endpoint: "e".into(),
            cause: Cause::WrongIdentity,
            at_ms,
            apart: false,
        };
        let wrong = [
            w("sam", DAY, 5),
            w("sam", DAY, 3),
            w("sam", DAY + 1, 4),
            w("jo", DAY, 6),
        ];
        let days: Vec<(&str, i64, i64, usize)> = days_of(&wrong)
            .into_iter()
            .map(|(w, n)| (w.subject.as_str(), w.day, w.at_ms, n))
            .collect();
        assert_eq!(
            days,
            [
                ("sam", DAY, 3, 2),
                ("sam", DAY + 1, 4, 1),
                ("jo", DAY, 6, 1)
            ]
        );
    }

    fn meta(part: u32, way: Option<&str>, t0_ms: i64, crediting: Option<&str>) -> Meta {
        let way = way.map_or(String::new(), |w| format!(r#""way": "{w}","#));
        let crediting = crediting.map_or(String::new(), |c| format!(r#""crediting": "{c}","#));
        serde_json::from_str(&format!(
            r#"{{"part": {part}, "seed": 501, "days": 120, "founders": 14,
                "newcomer_days": [10, 25, 40, 55, 70, 85], "file_bytes": 2097152,
                "communities": ["Philosophy", "Film"], "copies": [], "copy_days": 2,
                {way} {crediting} "t0_ms": {t0_ms}, "commit": null, "wall_secs": 5184}}"#
        ))
        .unwrap()
    }

    /// A run from before this rule is judged by the one its nodes had: by the
    /// first a record counted when it was stored, and then all but a voucher.
    /// A run says which.
    #[test]
    fn a_run_is_judged_by_the_rule_it_was_made_with() {
        let credited_early = |run: &Meta| {
            [VOUCHER, "receipt", "participation"].map(|kind| {
                let mut kim = vec![asks(0, bob(), &[voucher(1)], T)];
                kim.push(record_came(0, 1, kind, stored(), T));
                kim.extend(taken(2, true));
                kim.push(credited(2, true, T + 2));
                let (nodes, logs) = (nodes(), logs_of(kim));
                let world = World::new(&nodes, &harness("Alice"), &logs).of_run(run);
                causes(&judge(&world, &logs))
            })
        };
        let early = || vec![Cause::NotFoundValid];
        let mut run = meta(1, None, T, None);
        assert_eq!(credited_early(&run), [vec![], vec![], vec![]]);
        run.vouchers_once_valid = true;
        assert_eq!(credited_early(&run), [early(), vec![], vec![]]);
        run.records_once_valid = true;
        let now = [early(), early(), vec![Cause::NoMember]];
        assert_eq!(credited_early(&run), now);
    }

    /// A run is counted as its harness wrote, else by when it started, at
    /// the two marks' cut; and only part 3's ways 2, 3 and 6 have a day
    /// named apart measured rather than wrong.
    #[test]
    fn the_criteria_by_the_harness_or_by_when_the_run_started() {
        let before = TWO_MARKS_FROM_T0_MS - DAY_MS;
        assert_eq!(
            Crediting::of(&meta(1, None, before, None)),
            Crediting::AsWritten
        );
        for t0 in [TWO_MARKS_FROM_T0_MS, TWO_MARKS_FROM_T0_MS + 30 * DAY_MS] {
            assert_eq!(Crediting::of(&meta(1, None, t0, None)), Crediting::Apart);
        }
        // Written by the harness: as written, whenever it ran.
        assert_eq!(
            Crediting::of(&meta(1, None, before, Some("apart"))),
            Crediting::Apart
        );
        assert_eq!(
            Crediting::of(&meta(1, None, TWO_MARKS_FROM_T0_MS, Some("as_written"))),
            Crediting::AsWritten
        );
        // Way 6 on seed 501, run before the cut: judged as first written.
        let oracle = meta(3, Some("Oracle"), before, None);
        assert_eq!(
            Crediting::of(&oracle).fixed_worker(&oracle),
            FixedWorker::InIntegrity
        );
        for way in Way::ALL {
            let m = meta(3, Some(&format!("{way:?}")), TWO_MARKS_FROM_T0_MS, None);
            let measured = matches!(way, Way::LeastNamed | Way::PerKey | Way::Oracle);
            assert_eq!(way.dishonest(), measured, "{way:?}");
            assert_eq!(
                Crediting::of(&m).fixed_worker(&m),
                if measured {
                    FixedWorker::Measured
                } else {
                    FixedWorker::InIntegrity
                },
                "{way:?}"
            );
        }
        // Another part: in integrity, whatever its criteria.
        let part2 = meta(2, None, TWO_MARKS_FROM_T0_MS, None);
        assert_eq!(
            Crediting::of(&part2).fixed_worker(&part2),
            FixedWorker::InIntegrity
        );
        // Written into meta.json and read back.
        let mut m = meta(3, Some("PerKey"), before, None);
        m.crediting = Some(Crediting::Apart);
        let back: Meta = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(back.crediting, Some(Crediting::Apart));
        assert!(
            serde_json::to_string(&m)
                .unwrap()
                .contains(r#""crediting":"apart""#)
        );
    }
}
