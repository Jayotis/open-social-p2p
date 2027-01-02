//! The standing event log, for the measured run of ADR 0048 §5.6 (`osp-sim`).
//!
//! With `SimSettings::record_standing_events`, a node keeps, as they
//! happen, the facts the harness needs to judge for itself whether the work
//! it credited was work the rules allow: what it asked peers for, what came
//! and what became of it, the work it noted, its questions about each day's
//! worker, each day credited or taken away and why, the vouchers it signed,
//! its walks, every change in the standing it derives, and each round's
//! pull of each community, timed (part 5's mark). The harness
//! takes them with `Node::take_standing_events`. Beside them, apart from
//! the events, it keeps the time its writes to the work tables took (part
//! 5's database time), which the harness takes with
//! `Node::take_work_db_time`.
//!
//! **Complete or not, the harness can tell.** Every event has a sequence
//! number, one after another from 0 in each run of the node (a session,
//! opened by `Started`): events from a database write are numbered while
//! the write still holds the database, so their order is commit order.
//! `Node::shutdown_taking_events` ends a session with `Stopped` and hands
//! back what's left. A gap in the numbers, or a session with no `Stopped`,
//! is an incomplete stream, and no integrity mark may pass on one.
//!
//! Nothing here decides anything: a node behaves the same with the log on
//! or off. Off, each place that would log costs one check of a flag. A build
//! without the simulator (the `sim` feature), as every release is, can't turn
//! it on, and the compiler leaves those places out.

use std::{
    borrow::Cow,
    cell::Cell,
    collections::{BTreeMap, HashMap, HashSet},
    marker::PhantomData,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use anyhow::Result;
use iroh::{EndpointId, PublicKey};
use osp_proto::{
    BlobHash, ObjectId, Payload, SignedObject, community::CommunityId, work::DayAssignment,
};
use serde::{Deserialize, Serialize};

use crate::{
    community::Received,
    db::{community_standing::Refreshed, community_threads::CLOSED, now_ms},
    node::Core,
};

/// What became of a community record a peer sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CameAs {
    /// Checked and stored, with the records it woke.
    Stored { woke: usize },
    /// Already stored, or already waiting.
    Had,
    /// Waiting for records it names.
    Waiting,
    /// A reply of discussion that lacks a record it names and has no free
    /// room to wait in: in hand while the page it came in is read, and
    /// `Retried` then, whatever became of it. Not in logs from before
    /// 2026-12-30.
    InHand,
    /// Would have waited, but too many wait already.
    Dropped,
    /// No room in its community.
    NoRoom { essential: bool },
    /// Not kept: a voucher nothing here needs.
    Unneeded,
    /// Not held, with nothing wrong with it: a reply past its author's
    /// day or dated ahead (ADR 0049, 6.0e), or a placement without its
    /// post.
    NotHeld,
    /// Not held: a reply whose thread was closed at its date (6.3). It's
    /// in again once a reopening dated no later than it comes. A log from
    /// before 2026-12-30 has `NotHeld` for it.
    Closed,
    /// Refused by the checking path, with why.
    Refused(String),
}

/// What became of an item of work noted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Noted {
    /// Credited at once, from the endpoint's kept assignment.
    Credited,
    /// Not credited: the kept assignment's worker is one of its authors.
    OwnWork,
    /// Waiting for the endpoint's assignment.
    Waiting,
    /// Not kept: the endpoint-day already waits with as many author sets
    /// as it may.
    SetsFull,
    /// Nothing: the endpoint's work doesn't count here now.
    Blocked,
    /// Nothing: its kept assignment is no longer used.
    Stopped,
}

/// A work table as its bound turned work away: the rows it held for the
/// bound's scope, and the bound. Logged with the work turned away, so
/// part 5's mark reads the table's state at that moment rather than an
/// hourly reading of it. Not in logs from before 2026-12-19.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtLimit {
    pub held: u64,
    pub bound: u64,
    /// The node's bound over every community, not the community's own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_node: bool,
}

impl AtLimit {
    /// Whether the table held as many as its bound allows.
    pub fn reached(&self) -> bool {
        self.held >= self.bound
    }
}

/// What became of a day assignment that checked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TakenAs {
    Kept { credited: bool },
    Same,
    Conflict,
    Declined,
    Stopped,
}

/// What a record was asked of a peer as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskedAs {
    /// An entry of the peer's list that this node lacked.
    List,
    /// By its ID, as one this node needs: named by a record that waits
    /// here (its author's declaration, a voucher its basis names, the
    /// record it's under), or the community's founding record.
    Needed,
    /// On the path above a reply that waits here: context.
    Path,
    /// An entry of a thread this node's owner opened.
    Thread,
}

/// Why a credited day went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Removal {
    /// Its endpoint sent bad data in the community.
    BadData,
    /// Its endpoint changed its day assignment here.
    Conflict,
    /// The community's 1,000 subjects: the one with the fewest days went.
    Bound,
    /// Older than the 30 days kept.
    Age,
}

/// One event, at `at_ms` on the test clock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StandingEvent {
    /// A session of the log began: the node started, with the log on.
    Started { at_ms: i64 },
    /// The session ended: the node is shutting down. Nothing after it.
    Stopped { at_ms: i64 },
    /// This node asked `peer` for these records of `community`, a `get`,
    /// numbered `request` so what came can be matched to it.
    Asked {
        request: u64,
        community: CommunityId,
        peer: EndpointId,
        ids: Vec<ObjectId>,
        at_ms: i64,
        /// What it asked for them as. Not in logs from before 2026-12-30.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asked_as: Option<AskedAs>,
    },
    /// Discussion `peer` listed that this node lacks and didn't ask for,
    /// and why (ADR 0049, 6.0f): `waited_out` its 20 minutes from that
    /// peer, `before_horizon`, its author's `day_full` here, `entombed` by
    /// its author's delete, `no_room`, or a delete of a record this node
    /// doesn't hold (`unheld`). While newcomers' talk is under pressure
    /// also a newcomer's reply the store would refuse (`past_level`), and
    /// a reply whose entry gives no author or no date (`no_hint`). With
    /// `Asked`, everything a peer listed that this node lacked. Logged by
    /// builds with `sim` only, for stage 6.5's harness.
    PassedBy {
        community: CommunityId,
        peer: EndpointId,
        why: Cow<'static, str>,
        ids: Vec<ObjectId>,
        at_ms: i64,
    },
    /// A tombstone kept from `delete`, a signed delete `peer` listed of a
    /// record this node doesn't hold (`of`): passed by as `unheld`, then
    /// fetched by itself and its signature checked (ADR 0049, 6.0g). The
    /// delete has reached this node, which holds no record of it. Logged
    /// by builds with `sim` only, for stage 6.5's harness.
    Entombed {
        community: CommunityId,
        peer: EndpointId,
        delete: ObjectId,
        of: ObjectId,
        at_ms: i64,
    },
    /// How what newcomers hold of `community`'s discussion here stands to
    /// their room (ADR 0049, 6.0d), in bytes: logged as this node comes
    /// under pressure (`pressed`: they hold their `tenth` and nothing is
    /// `free`, not even for the smallest reply) and as it comes out of
    /// it. While it isn't under pressure it's logged again after
    /// something left its discussion, and as the room grows, so the most
    /// room there was between two of its records of discussion can be
    /// read. Logged by builds with `sim` only, for stage 6.5's harness.
    NewcomersRoom {
        community: CommunityId,
        pressed: bool,
        /// What newcomers hold, what waits with it.
        newcomers: u64,
        tenth: u64,
        free: u64,
        /// The community's room on this node, records and files.
        room: u64,
        at_ms: i64,
    },
    /// This node's cursor in `peer`'s list of `community`'s discussion
    /// was put back to its start: there's room again for the newcomers'
    /// talk it passed by (ADR 0049, 6.0f; `community_room_again`). Logged
    /// by builds with `sim` only, for stage 6.5's harness.
    ListAgain {
        community: CommunityId,
        peer: EndpointId,
        at_ms: i64,
    },
    /// A record in the answer to `request` that it didn't ask for, before
    /// it's filtered out: never checked, stored or counted.
    Unasked {
        request: u64,
        peer: EndpointId,
        id: ObjectId,
        community: Option<CommunityId>,
        kind: Option<String>,
        author: PublicKey,
        at_ms: i64,
    },
    /// A record that waited for others and was taken up when one came,
    /// with the endpoint that sent it (None: the owner's own) and when,
    /// and what became of it now.
    Woke {
        id: ObjectId,
        community: Option<CommunityId>,
        kind: Option<String>,
        author: PublicKey,
        from: Option<EndpointId>,
        arrived_ms: i64,
        came_as: CameAs,
        at_ms: i64,
    },
    /// A record that waited and that a round looked at again with nothing
    /// new come for it (ADR 0049, 6.1 and 6.2): a reply whose voucher
    /// was walked since or whose thread is shown now, a placement whose
    /// receipts may count now. With the endpoint that sent it (None: the
    /// owner's own) and when, and what became of it: stored, not held
    /// with its reason, or `Waiting` again, its 20 minutes still counted
    /// from when it first came. Or a reply that came in the page being
    /// read and found no room, looked at again once what it lacked has
    /// come or since another needs it above itself (6.0d, amended
    /// 2026-12-30): sent once. Or a reply that waited since an earlier
    /// pull and was refused with the path above it.
    Retried {
        id: ObjectId,
        community: Option<CommunityId>,
        kind: Option<String>,
        author: PublicKey,
        from: Option<EndpointId>,
        arrived_ms: i64,
        came_as: CameAs,
        at_ms: i64,
    },
    /// A record that waited 20 minutes for others and went.
    WaitedOut {
        id: ObjectId,
        community: CommunityId,
        from: Option<EndpointId>,
        arrived_ms: i64,
        at_ms: i64,
    },
    /// A signed object the events below name by ID (a worker's word, say),
    /// logged once a session, the first time it's named.
    Evidence { id: ObjectId, object: SignedObject },
    /// A community record `peer` sent, asked for or not, and what became
    /// of it. Its community and author are as it claims, if it parses.
    Came {
        /// The `get` it answered; None if it wasn't asked for, as a
        /// delivered withdrawal isn't.
        request: Option<u64>,
        peer: EndpointId,
        id: ObjectId,
        community: Option<CommunityId>,
        kind: Option<String>,
        author: PublicKey,
        came_as: CameAs,
        at_ms: i64,
    },
    /// A community file this node set out to fetch: whether it held it
    /// whole already (then nothing is fetched), and the peers it may ask.
    FileAsked {
        community: CommunityId,
        blob: BlobHash,
        held_before: bool,
        peers: Vec<EndpointId>,
        at_ms: i64,
    },
    /// A fetch that didn't bring the file, or stopped with the
    /// subscription.
    FileNotDone {
        community: CommunityId,
        blob: BlobHash,
        why: String,
        at_ms: i64,
    },
    /// A community file this node fetched, complete and checked, with the
    /// bytes each endpoint sent and the authors of the records naming it.
    FileDone {
        community: CommunityId,
        blob: BlobHash,
        sources: Vec<(EndpointId, u64)>,
        authors: Vec<PublicKey>,
        at_ms: i64,
    },
    /// An endpoint sent bytes of a file not matching their hash.
    BadData {
        endpoint: EndpointId,
        blob: BlobHash,
        communities: Vec<CommunityId>,
        at_ms: i64,
    },
    /// An item of work noted from `endpoint` on `day`, its authors, and
    /// what became of it.
    WorkNoted {
        community: CommunityId,
        endpoint: EndpointId,
        day: i64,
        authors: Vec<PublicKey>,
        noted: Noted,
        /// With `SetsFull`: the author sets its endpoint-day held then.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<AtLimit>,
        at_ms: i64,
    },
    /// Waiting endpoint-days pushed out by the bounds on waiting work.
    Displaced {
        community: CommunityId,
        endpoint: String,
        day: i64,
        /// The endpoint-days waiting, in the bound's scope, before it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<AtLimit>,
        at_ms: i64,
    },
    /// An endpoint-day that waited for its assignment until too late.
    Expired {
        community: CommunityId,
        endpoint: String,
        day: i64,
        at_ms: i64,
    },
    /// `worker` asked of an endpoint for one community and day.
    WorkerAsked {
        community: CommunityId,
        endpoint: EndpointId,
        day: i64,
        at_ms: i64,
    },
    /// No answer, or one that didn't check out.
    WorkerFailed {
        community: CommunityId,
        endpoint: EndpointId,
        day: i64,
        why: String,
        refused: bool,
        /// A refused answer's signed assignment and the ID of the word with
        /// it, if it was one.
        answer: Option<(DayAssignment, ObjectId)>,
        at_ms: i64,
    },
    /// An answer that checked out, naming `worker`, and what became of it.
    WorkerTaken {
        community: CommunityId,
        endpoint: EndpointId,
        day: i64,
        worker: PublicKey,
        taken_as: TakenAs,
        /// With `Declined`: the assignments kept then, in the full
        /// table's scope.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<AtLimit>,
        /// The signed assignment, and the ID of the worker's word that it
        /// came with (an `Evidence` event).
        assignment: DayAssignment,
        word: ObjectId,
        at_ms: i64,
    },
    /// A day credited to `subject`, from `endpoint` (empty for a
    /// fixture's work). `new_day` if the subject had no row for the day
    /// before; `source_kept` if the endpoint was kept as one of the row's
    /// sources (at most 4).
    Credited {
        community: CommunityId,
        subject: PublicKey,
        day: i64,
        endpoint: String,
        new_day: bool,
        source_kept: bool,
        at_ms: i64,
    },
    /// One endpoint taken away as a source of a credited day. The day
    /// stays if another endpoint is a source of it; a `Removed` follows if
    /// not.
    SourceRemoved {
        community: CommunityId,
        subject: PublicKey,
        day: i64,
        endpoint: String,
        removal: Removal,
        at_ms: i64,
    },
    /// A credited day gone.
    Removed {
        community: CommunityId,
        subject: PublicKey,
        day: i64,
        removal: Removal,
        /// With `Bound`: the community's subjects with work rows then.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<AtLimit>,
        at_ms: i64,
    },
    /// An endpoint whose work doesn't count here until `until_ms`.
    Blocked {
        community: CommunityId,
        endpoint: EndpointId,
        until_ms: i64,
        removal: Removal,
        at_ms: i64,
    },
    /// A membership voucher this node's owner signed. The signed record is
    /// logged just before it, as `Evidence`.
    VoucherSigned {
        community: CommunityId,
        id: ObjectId,
        subject: PublicKey,
        renews: Option<ObjectId>,
        issuer_basis: osp_proto::standing::IssuerBasis,
        at_ms: i64,
    },
    /// One batch of walking a community's vouchers, and how long it took:
    /// each verdict reached, as `valid`, `waiting` or `refused` with why.
    Walked {
        community: CommunityId,
        verdicts: Vec<(ObjectId, Cow<'static, str>, Option<String>)>,
        more: bool,
        took_ms: u64,
        at_ms: i64,
    },
    /// What this node found of whose standing is behind a record it was
    /// sent (ADR 0048, 5.1b), as it stored it or once the vouchers it names
    /// were walked: `valid`, a recognized member's, so carrying it is work;
    /// `nobody`; `refused`, with why; or `gone`, if the record went before
    /// that was known. While it isn't known there's no line. Nor is there
    /// one:
    ///
    /// - of a kind of which it's known before the record is stored: the
    ///   founding record, a note, a reply, a declaration;
    /// - of a voucher, whose walk is logged, but for one that's sent again;
    /// - of what waited in the store first, or was here before, unless it
    ///   names vouchers; and of a withdrawal stored beside its placement.
    ///   None of these is work.
    ///
    /// Not in logs from before 2026-12-31.
    Behind {
        community: CommunityId,
        id: ObjectId,
        found: Cow<'static, str>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
        at_ms: i64,
    },
    /// A change in the standing this node derives for `identity`: the
    /// row before (None if it had none) and after (None if it went), as
    /// `level status status_ms office link_pending next_change_ms`.
    StandingChanged {
        community: CommunityId,
        identity: String,
        before: Option<String>,
        after: Option<String>,
        at_ms: i64,
    },
    /// One round of the node's community work (`pull_communities`), for
    /// part 5's mark: every community pulled at least once every 2 rounds.
    /// `began_ms`, on the test clock, is when the simulation ran it; every
    /// other time is wall time, what the work itself took, so the two are
    /// never mixed. `pulls` are each active subscription's pull of records
    /// from its peers, in the round's order. `not_pulled` are those active
    /// as the round began that it never pulled, the round having stopped
    /// first. A round a restart cuts short leaves no event.
    Round {
        began_ms: i64,
        took_us: u64,
        /// False if it stopped on an error. One that stopped before it
        /// listed its subscriptions has no pulls and none not pulled.
        done: bool,
        /// Its time on `worker` questions (ADR 0048 §5.1).
        workers_us: u64,
        pulls: Vec<CommunityPull>,
        not_pulled: Vec<CommunityId>,
    },
}

/// One community's pull of records from its peers in a round
/// (`StandingEvent::Round`), in wall time: how far into the round it began
/// and how long it took.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityPull {
    pub community: CommunityId,
    pub after_us: u64,
    pub took_us: u64,
    /// False if the pull failed, which stops the round.
    pub done: bool,
    /// What the pull did, over the community's peers (`Pulled`). Not in
    /// logs from before stage 6.5's harness (2026-12-27).
    #[serde(default)]
    pub listed: u32,
    #[serde(default)]
    pub fetched: u32,
    #[serde(default)]
    pub stored: u32,
    #[serde(default)]
    pub passed_by: u32,
    #[serde(default)]
    pub path_pages: u32,
    /// Its peers' pulls that stopped on an error.
    #[serde(default)]
    pub failed: u32,
}

/// Calls of one kind and their wall time: how many; their processing in
/// all, and the longest; and apart from it, their waits for the node's
/// database while another of its tasks held it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timed {
    pub calls: u64,
    pub us: u64,
    pub most_us: u64,
    pub waited_us: u64,
}

impl Timed {
    fn add(&mut self, us: u64, waited_us: u64) {
        self.calls += 1;
        self.us = self.us.saturating_add(us);
        self.most_us = self.most_us.max(us);
        self.waited_us = self.waited_us.saturating_add(waited_us);
    }

    /// The two together.
    pub fn and(self, other: Self) -> Self {
        Self {
            calls: self.calls + other.calls,
            us: self.us.saturating_add(other.us),
            most_us: self.most_us.max(other.most_us),
            waited_us: self.waited_us.saturating_add(other.waited_us),
        }
    }
}

/// The time a node's calls writing its work tables took to process, in
/// wall time (part 5's database time): each call from its start to its
/// end, less its waits for the node's database, which another of its tasks
/// held, kept apart. Noting an item of work as it comes is `noting`; everything after
/// it is `settling`: choosing the waiting work to ask about, which expires
/// what waited too long, noting it asked, taking an answer, and a penalty
/// for bad data.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkDbTime {
    pub noting: Timed,
    pub settling: Timed,
}

impl WorkDbTime {
    /// The two together.
    pub fn and(self, other: Self) -> Self {
        Self {
            noting: self.noting.and(other.noting),
            settling: self.settling.and(other.settling),
        }
    }
}

/// Which of `WorkDbTime`'s two a call is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkCall {
    Noting,
    Settling,
}

thread_local! {
    /// Whether a work call is timed on this thread, and the time this
    /// thread has waited for a node's database while one was.
    static TIMING: Cell<bool> = const { Cell::new(false) };
    static WAITED_US: Cell<u64> = const { Cell::new(0) };
}

/// Takes a node's database with `lock`, noting the wait if a work call is
/// timed on this thread, so its time leaves the wait out (`Db::conn`, with
/// the log on).
pub(crate) fn waiting_for<T>(lock: impl FnOnce() -> T) -> T {
    if !TIMING.with(Cell::get) {
        return lock();
    }
    let began = Instant::now();
    let taken = lock();
    let us = micros(began.elapsed());
    WAITED_US.with(|w| w.set(w.get().wrapping_add(us)));
    taken
}

/// Times one call writing the work tables until it drops, on every way out
/// of the call, less its waits for the node's database
/// (`EventLog::time_work`). The calls are synchronous and don't nest.
pub(crate) struct WorkTimer<'a> {
    log: &'a EventLog,
    call: WorkCall,
    began: Instant,
    /// This thread's waits so far as the call began, and whether a call
    /// was timed on it already.
    waited: u64,
    outer: bool,
    /// Made and dropped on one thread: the waits it leaves out are this
    /// thread's.
    _here: PhantomData<*const ()>,
}

impl Drop for WorkTimer<'_> {
    fn drop(&mut self) {
        let waited = WAITED_US.with(Cell::get).wrapping_sub(self.waited);
        TIMING.with(|t| t.set(self.outer));
        let us = micros(self.began.elapsed()).saturating_sub(waited);
        let mut time = self.log.work_time.lock().unwrap_or_else(|e| e.into_inner());
        match self.call {
            WorkCall::Noting => time.noting.add(us, waited),
            WorkCall::Settling => time.settling.add(us, waited),
        }
    }
}

/// An event with its number in the session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Logged {
    pub seq: u64,
    pub event: StandingEvent,
}

#[derive(Debug, Default)]
struct Kept {
    next: u64,
    events: Vec<Logged>,
    /// Evidence already logged this session.
    evidence: HashSet<ObjectId>,
}

impl Kept {
    fn add(&mut self, event: StandingEvent) {
        self.events.push(Logged {
            seq: self.next,
            event,
        });
        self.next += 1;
    }
}

/// The log, kept by the node's database so the work tables' writes can
/// add to it as they commit.
#[derive(Debug, Default)]
pub(crate) struct EventLog {
    on: AtomicBool,
    kept: Mutex<Kept>,
    requests: std::sync::atomic::AtomicU64,
    /// Each community's standing rows as last logged, to log only what
    /// changed. Empty after a restart, so a restarted node's first refresh
    /// logs every row as new.
    standing: Mutex<HashMap<CommunityId, BTreeMap<String, String>>>,
    /// The work tables' writes since the harness last took their time.
    work_time: Mutex<WorkDbTime>,
}

impl EventLog {
    /// Turns the log on, opening the session, or off.
    pub(crate) fn set(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
        self.push(|| StandingEvent::Started { at_ms: now_ms() });
    }

    /// A number for a request this node is about to make, if logging.
    pub(crate) fn request(&self) -> Option<u64> {
        self.on()
            .then(|| self.requests.fetch_add(1, Ordering::Relaxed))
    }

    /// Logs `object` as evidence once a session; returns its ID.
    pub(crate) fn evidence(&self, object: &SignedObject) -> ObjectId {
        let id = object.id();
        if self.on() {
            let mut kept = self.lock();
            if kept.evidence.insert(id) {
                kept.add(StandingEvent::Evidence {
                    id,
                    object: object.clone(),
                });
            }
        }
        id
    }

    pub(crate) fn on(&self) -> bool {
        cfg!(feature = "sim") && self.on.load(Ordering::Relaxed)
    }

    /// Keeps `event`, if the log is on.
    pub(crate) fn push(&self, event: impl FnOnce() -> StandingEvent) {
        if self.on() {
            self.lock().add(event());
        }
    }

    /// Keeps what one write collected, once it's committed. Called while
    /// the write still holds the database, so the numbers follow commit
    /// order.
    pub(crate) fn keep(&self, batch: Batch) {
        if !batch.events.is_empty() {
            let mut kept = self.lock();
            for event in batch.events {
                kept.add(event);
            }
        }
    }

    pub(crate) fn take(&self) -> Vec<Logged> {
        std::mem::take(&mut self.lock().events)
    }

    /// Times one call writing the work tables, from now until what this
    /// returns drops, less its waits for the node's database, if the log
    /// is on. Hold it in a named binding (`let _timer`), so it lasts the
    /// call.
    pub(crate) fn time_work(&self, call: WorkCall) -> Option<WorkTimer<'_>> {
        self.on().then(|| WorkTimer {
            log: self,
            call,
            began: Instant::now(),
            waited: WAITED_US.with(Cell::get),
            outer: TIMING.with(|t| t.replace(true)),
            _here: PhantomData,
        })
    }

    /// The time the work tables' writes took since the last time.
    pub(crate) fn take_work_time(&self) -> WorkDbTime {
        std::mem::take(&mut *self.work_time.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// A batch for one write, collecting only if the log is on.
    pub(crate) fn batch(&self) -> Batch {
        Batch {
            on: self.on(),
            events: Vec::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// What one transaction changed, kept only once it commits.
#[derive(Debug)]
pub(crate) struct Batch {
    pub on: bool,
    events: Vec<StandingEvent>,
}

impl Batch {
    pub(crate) fn push(&mut self, event: impl FnOnce() -> StandingEvent) {
        if self.on {
            self.events.push(event());
        }
    }
}

/// A round of community work as it goes, for `StandingEvent::Round`: made
/// only while the log is on.
#[derive(Debug)]
pub(crate) struct RoundRecord {
    began_ms: i64,
    began: Instant,
    active: Vec<CommunityId>,
    pulls: Vec<CommunityPull>,
    workers_us: u64,
}

impl RoundRecord {
    /// A record of the round beginning now, if `log` is on.
    pub(crate) fn begin(log: &EventLog) -> Option<Self> {
        log.on().then(|| Self {
            began_ms: now_ms(),
            began: Instant::now(),
            active: Vec::new(),
            pulls: Vec::new(),
            workers_us: 0,
        })
    }

    /// The subscriptions active as the round began, in the round's order.
    pub(crate) fn active(&mut self, active: &[CommunityId]) {
        active.clone_into(&mut self.active);
    }

    /// `community`'s pull, which began at `began` and has just ended:
    /// the round's counts `before` it and `after`.
    pub(crate) fn pulled(
        &mut self,
        community: CommunityId,
        began: Instant,
        done: bool,
        before: &crate::community::Pulled,
        after: &crate::community::Pulled,
    ) {
        let since = |after: usize, before: usize| {
            u32::try_from(after.saturating_sub(before)).unwrap_or(u32::MAX)
        };
        self.pulls.push(CommunityPull {
            community,
            after_us: micros(began.saturating_duration_since(self.began)),
            took_us: micros(began.elapsed()),
            done,
            listed: since(after.listed, before.listed),
            fetched: since(after.fetched, before.fetched),
            stored: since(after.stored, before.stored),
            passed_by: since(after.passed_by, before.passed_by),
            path_pages: since(after.path_pages, before.path_pages),
            failed: since(after.failed, before.failed),
        });
    }

    /// Time the round spent on `worker` questions.
    pub(crate) fn workers(&mut self, took: std::time::Duration) {
        self.workers_us += micros(took);
    }

    /// The round's event, as it ends, `done` or stopped on an error.
    pub(crate) fn event(self, done: bool) -> StandingEvent {
        let not_pulled = self
            .active
            .iter()
            .filter(|c| !self.pulls.iter().any(|p| p.community == **c))
            .copied()
            .collect();
        StandingEvent::Round {
            began_ms: self.began_ms,
            took_us: micros(self.began.elapsed()),
            done,
            workers_us: self.workers_us,
            pulls: self.pulls,
            not_pulled,
        }
    }
}

fn micros(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

impl Core {
    /// Logs that this node asked `peer` for `ids` of `community` at
    /// `at_ms`, and returns the request's number, if logging.
    pub(crate) fn log_asked(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        ids: &[ObjectId],
        asked_as: AskedAs,
        at_ms: i64,
    ) -> Option<u64> {
        let log = self.db.standing_log();
        let request = log.request()?;
        log.push(|| StandingEvent::Asked {
            request,
            community: *community,
            peer,
            ids: ids.to_vec(),
            at_ms,
            asked_as: Some(asked_as),
        });
        Some(request)
    }

    /// Logs the discussion `peer` listed that this node passed by, each
    /// with why, an event a reason.
    #[cfg(feature = "sim")]
    pub(crate) fn log_passed_by(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        passed: Vec<(ObjectId, &'static str)>,
    ) {
        let log = self.db.standing_log();
        if passed.is_empty() || !log.on() {
            return;
        }
        let mut by_why: BTreeMap<&'static str, Vec<ObjectId>> = BTreeMap::new();
        for (id, why) in passed {
            by_why.entry(why).or_default().push(id);
        }
        for (why, ids) in by_why {
            log.push(|| StandingEvent::PassedBy {
                community: *community,
                peer,
                why: Cow::Borrowed(why),
                ids,
                at_ms: now_ms(),
            });
        }
    }

    /// Logs a tombstone kept from a signed delete of a record this node
    /// doesn't hold.
    #[cfg(feature = "sim")]
    pub(crate) fn log_entombed(
        &self,
        community: &CommunityId,
        peer: EndpointId,
        delete: ObjectId,
        of: ObjectId,
    ) {
        self.db.standing_log().push(|| StandingEvent::Entombed {
            community: *community,
            peer,
            delete,
            of,
            at_ms: now_ms(),
        });
    }

    /// Logs a record in the answer to `request` that wasn't asked for,
    /// before it's filtered out.
    pub(crate) fn log_unasked(&self, request: Option<u64>, peer: EndpointId, obj: &SignedObject) {
        let Some(request) = request else { return };
        self.db.standing_log().push(|| {
            let (community, kind) = claims(obj);
            StandingEvent::Unasked {
                request,
                peer,
                id: obj.id(),
                community,
                kind,
                author: obj.signer(),
                at_ms: now_ms(),
            }
        });
    }

    /// Logs a record `peer` sent and what became of it.
    pub(crate) fn log_came(
        &self,
        request: Option<u64>,
        peer: EndpointId,
        obj: &SignedObject,
        received: &Result<Received>,
    ) {
        self.db.standing_log().push(|| {
            let (community, kind) = claims(obj);
            StandingEvent::Came {
                request,
                peer,
                id: obj.id(),
                community,
                kind,
                author: obj.signer(),
                came_as: came_as(received.as_ref()),
                at_ms: now_ms(),
            }
        });
    }

    /// Logs what became of a reply that `peer` sent before in the page
    /// this node reads of its list, and that found no room then: it was in
    /// hand, and another reply here needs it above itself.
    pub(crate) fn log_again(
        &self,
        peer: EndpointId,
        obj: &SignedObject,
        received: &Result<Received>,
    ) {
        self.db.standing_log().push(|| {
            let (community, kind) = claims(obj);
            let now = now_ms();
            StandingEvent::Retried {
                id: obj.id(),
                community,
                kind,
                author: obj.signer(),
                from: Some(peer),
                arrived_ms: now,
                came_as: came_as(received.as_ref()),
                at_ms: now,
            }
        });
    }

    /// Brings `community`'s standing up to now, logging every row that
    /// changed.
    pub(crate) fn refresh_logged(&self, community: &CommunityId) -> Result<Refreshed> {
        let log = self.db.standing_log();
        let now = now_ms();
        let done = self.db.refresh_standing(community, now)?;
        if !log.on() {
            return Ok(done);
        }
        let mut last = log.standing.lock().unwrap_or_else(|e| e.into_inner());
        if done.derived == 0 && last.contains_key(community) {
            return Ok(done);
        }
        let rows = self.db.standing_snapshot(community)?;
        let before = last.remove(community).unwrap_or_default();
        let identities: std::collections::BTreeSet<&String> =
            before.keys().chain(rows.keys()).collect();
        for identity in identities {
            let (was, is) = (before.get(identity), rows.get(identity));
            if was != is {
                log.push(|| StandingEvent::StandingChanged {
                    community: *community,
                    identity: identity.clone(),
                    before: was.cloned(),
                    after: is.cloned(),
                    at_ms: now,
                });
            }
        }
        last.insert(*community, rows);
        Ok(done)
    }
}

/// The community and kind a record claims, if it parses as one.
pub(crate) fn claims(obj: &SignedObject) -> (Option<CommunityId>, Option<String>) {
    match obj.stored_payload() {
        Ok(Payload::Community(record)) => (
            Some(record.community_of(obj.id())),
            Some(record.body.kind().to_string()),
        ),
        _ => (None, None),
    }
}

/// What became of a record, as logged.
pub(crate) fn came_as(received: Result<&Received, &anyhow::Error>) -> CameAs {
    match received {
        Ok(Received::Stored { woke }) => CameAs::Stored { woke: *woke },
        Ok(Received::Had) => CameAs::Had,
        Ok(Received::Waiting { .. }) => CameAs::Waiting,
        Ok(Received::Dropped) => CameAs::Dropped,
        Ok(Received::NoRoom { essential }) => CameAs::NoRoom {
            essential: *essential,
        },
        Ok(Received::NoRoomToWait { .. }) => CameAs::InHand,
        Ok(Received::Unneeded) => CameAs::Unneeded,
        Ok(Received::NotHeld { why }) if *why == CLOSED => CameAs::Closed,
        Ok(Received::NotHeld { .. }) => CameAs::NotHeld,
        Err(e) => CameAs::Refused(format!("{e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A call writing the work tables is timed only with the log on, on
    /// whichever way it leaves, and taking the time starts it again.
    #[test]
    fn work_table_writes_are_timed_only_with_the_log_on() {
        let log = EventLog::default();
        drop(log.time_work(WorkCall::Noting));
        assert_eq!(log.take_work_time(), WorkDbTime::default());
        log.set(true);
        {
            let _timer = log.time_work(WorkCall::Noting);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let stopped = || -> Result<()> {
            let _timer = log.time_work(WorkCall::Settling);
            anyhow::bail!("stopped on an error")
        };
        assert!(stopped().is_err());
        let time = log.take_work_time();
        assert_eq!((time.noting.calls, time.settling.calls), (1, 1), "{time:?}");
        assert!(
            time.noting.us >= 2_000 && time.noting.most_us == time.noting.us,
            "{time:?}"
        );
        assert_eq!(log.take_work_time(), WorkDbTime::default());
    }

    /// A call's waits for the node's database are left out of its time:
    /// only its processing counts. A wait outside a timed call is no
    /// call's.
    #[test]
    fn a_work_calls_wait_for_the_database_is_left_out() {
        let log = EventLog::default();
        log.set(true);
        {
            let _timer = log.time_work(WorkCall::Noting);
            waiting_for(|| std::thread::sleep(std::time::Duration::from_millis(50)));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        waiting_for(|| std::thread::sleep(std::time::Duration::from_millis(5)));
        let time = log.take_work_time();
        assert_eq!((time.noting.calls, time.settling.calls), (1, 0), "{time:?}");
        assert!((2_000..40_000).contains(&time.noting.us), "{time:?}");
        // The wait, kept apart.
        assert!(time.noting.waited_us >= 50_000, "{time:?}");
    }
}
