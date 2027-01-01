//! Newcomers' replies that come to a node more than once (ADR 0049, 6.0d
//! as amended 2026-12-30): what each node of a run was sent, what it was
//! sent again and what became of it, and whether a reply it let go for
//! room was stored there again with the room as it was.
//!
//! Read from a node's event log, its rows of what left (`gone.jsonl`) and
//! the run's register, a node at a time ([`Follow`]). Who held how much
//! at an exchange is added up here, from what came, what its owner wrote,
//! what left, and what each reply counts as by its own signed record
//! (`marks/counted.rs`). It isn't taken from the node. A copy's node is
//! followed from its world's first line, since it began with what it held
//! there, and is judged from the copy's.
//!
//! **Stored again without room** is a failure (the mark
//! `newcomers_not_stored_again_without_room`). A reply that went for room
//! may be stored again when
//!
//! 1. it took room that was free: no newcomer's reply went for it;
//! 2. room came free since it went, and others had taken it first: at
//!    some moment there was room for a reply of its size, or its author's
//!    holdings among the newcomers' fell otherwise than for room (their
//!    delete, a closure, a member's answer under one of theirs). And what
//!    went for it was of an identity that held more than its author does
//!    with it, or an older reply of its own author;
//! 3. the node's owner opened its thread, and it came by a page of it;
//! 4. it is context: asked for as the reply above one that waits, and
//!    one under it was stored with it.
//!
//! A list that was read again is none of these by itself.
//!
//! **Traffic is counted and judged by no mark,** in three kinds. A reply
//! that comes again is *recovery* when it comes as context or by a look,
//! or from a list and is stored once the node had room again since it
//! last went or was refused: a tenth of the community's room free, or the
//! newcomers inside their tenth by a tenth of it, which is what a node
//! itself calls room again (ADR 0049, 6.0c). It was *fetched for
//! nothing* when it came from a list and was refused, or was stored in
//! another's place without room. Between the two is one stored in *room
//! left over*: enough for it, and less than room again, as an exchange of
//! two replies of different sizes leaves. The mark allows that and it
//! isn't called recovery here.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use osp_node::{
    DiscussionGone, GoneWhy,
    community::{AskedAs, CameAs, StandingEvent},
};
use serde::{Deserialize, Serialize};

use super::{HOUR_MS, MINUTE_MS};

/// A reply under one that came as context is stored in the same exchange
/// with the peer: within this.
const WITH_IT_MS: i64 = MINUTE_MS;

/// Less than this free is room again on no node, however small.
const LEAST: u64 = 2048;

/// A reply as the run's register has it.
#[derive(Debug, Clone, Default)]
pub struct Reply {
    pub id: String,
    pub author: String,
    pub at_ms: i64,
    pub thread: Option<String>,
    pub parent: Option<String>,
    /// Its own basis shows no recognized member: a newcomer's, on no basis
    /// or on one member's voucher.
    pub newcomers: bool,
    /// What a node counts it as: its record, and its text beside it.
    pub record: u64,
    pub text: u64,
    /// The run's files say both, what it stands on and what it takes. Where
    /// they don't, nor do they say what its author holds.
    pub known: bool,
}

/// Every reply of a run, and every delete of one.
#[derive(Debug, Default)]
pub struct Replies {
    all: Vec<Reply>,
    place: HashMap<String, u32>,
    /// A delete's ID to the reply it deletes, where its signer is the
    /// reply's author.
    deletes: HashMap<String, u32>,
    /// The authors of a reply that isn't known ([`Reply::known`]).
    unsure: HashSet<String>,
}

impl Replies {
    /// `deletes`: each delete's ID, the record it deletes and its signer.
    pub fn new(
        all: impl IntoIterator<Item = Reply>,
        deletes: impl IntoIterator<Item = (String, String, String)>,
    ) -> Self {
        let mut replies = Replies::default();
        for reply in all {
            let next = replies.all.len() as u32;
            if let std::collections::hash_map::Entry::Vacant(new) =
                replies.place.entry(reply.id.clone())
            {
                new.insert(next);
                if !reply.known {
                    replies.unsure.insert(reply.author.clone());
                }
                replies.all.push(reply);
            }
        }
        for (delete, target, signer) in deletes {
            if let Some(n) = replies.of(&target)
                && replies.all[n as usize].author == signer
            {
                replies.deletes.insert(delete, n);
            }
        }
        replies
    }

    fn of(&self, id: &str) -> Option<u32> {
        self.place.get(id).copied()
    }

    fn get(&self, n: u32) -> &Reply {
        &self.all[n as usize]
    }

    /// Whether `a` is the older of the two, by date and then by ID: the
    /// order a node lets one author's replies go in.
    fn older(&self, a: u32, b: u32) -> bool {
        let (a, b) = (self.get(a), self.get(b));
        (a.at_ms, &a.id) < (b.at_ms, &b.id)
    }
}

/// What newcomers' replies cost one node.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Traffic {
    /// Newcomers' replies that came to it, and their bytes with their
    /// texts.
    pub came: u64,
    pub came_bytes: u64,
    /// Of those, the ones that had come to it before.
    pub again: u64,
    pub again_bytes: u64,
    /// The same by what became of them: records and bytes.
    pub again_became: BTreeMap<Again, (u64, u64)>,
    /// Stored, and of those the ones it had stored before.
    pub stored: u64,
    pub stored_again: u64,
    pub stored_again_why: BTreeMap<StoredAgain, u64>,
    /// Fetched, and refused for want of room.
    pub refused: u64,
    /// Entries of lists passed by without a fetch: past the level its
    /// author holds, deleted by its author, or without an author or a
    /// date.
    pub past_level: u64,
    pub entombed: u64,
    pub no_hint: u64,
    /// Lists read again from their start because there was room again.
    pub lists_again: u64,
    /// Newcomers' replies that went for room, and the most times one did.
    pub went: u64,
    pub went_most: u64,
    /// Newcomers' replies that went for another newcomer's when the
    /// node's last line said a reply of the smallest size still fitted.
    pub went_with_some_room: u64,
}

/// What became of a newcomer's reply that came to a node again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Again {
    /// Recovery: asked for as context, by a look of the node's owner, or
    /// stored once there was room again.
    Context,
    Look,
    Recovered,
    /// Stored in room left over, with no room again since it went.
    LeftOver,
    /// Fetched for nothing: stored in another's place with no room come
    /// free, refused for want of room, refused for another reason; and
    /// asked for as context and not kept, for either.
    WithoutRoom,
    NoRoom,
    NotKept,
    ContextNotKept,
    /// It was here, or waited here, when it came.
    Had,
    /// It waited for what it names and then went, or waits still.
    Waited,
}

impl Again {
    pub fn recovery(self) -> bool {
        matches!(self, Again::Context | Again::Look | Again::Recovered)
    }

    pub fn for_nothing(self) -> bool {
        matches!(
            self,
            Again::WithoutRoom | Again::NoRoom | Again::NotKept | Again::ContextNotKept
        )
    }

    pub fn word(self) -> &'static str {
        match self {
            Again::Context => "asked for as the reply above one that waited, and stored",
            Again::Look => "asked for by a look of the node's owner",
            Again::Recovered => "from a list, and stored: there had been room again",
            Again::LeftOver => "from a list, and stored in room left over, with no room again",
            Again::WithoutRoom => {
                "from a list, and stored in another's place with no room come free"
            }
            Again::NoRoom => "from a list, and refused for want of room",
            Again::NotKept => "from a list, and not kept for another reason",
            Again::ContextNotKept => "asked for as the reply above one that waited, and not kept",
            Again::Had => "it was here, or waited here",
            Again::Waited => "from a list, and left to wait without being stored",
        }
    }
}

/// Why a newcomer's reply was stored on a node that had stored it before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoredAgain {
    /// The four of the module's text.
    FreeRoom,
    RoomSince,
    Look,
    Context,
    /// None of them: the mark's failure.
    WithoutRoom,
    /// It had gone for a reason the mark isn't about: a closure, the
    /// owner's own reply, a reply inside the newcomers' tenth.
    WentOtherwise,
    /// The run's lines don't say what it made room for (written before
    /// 2026-12-30), or its files what a reply of either author counts as.
    Unknown,
}

impl StoredAgain {
    pub fn word(self) -> &'static str {
        match self {
            StoredAgain::FreeRoom => "there was free room for it",
            StoredAgain::RoomSince => {
                "room had come free since it went, and it took the place of one that ranks after it"
            }
            StoredAgain::Look => "the node's owner opened its thread",
            StoredAgain::Context => "one under it was stored with it",
            StoredAgain::WithoutRoom => "none of these: no room had come free",
            StoredAgain::WentOtherwise => "it hadn't gone for want of room",
            StoredAgain::Unknown => "the run's files don't say",
        }
    }
}

/// A reply stored again with the room as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Miss {
    pub reply: String,
    pub went_ms: i64,
    pub why: GoneWhy,
    pub stored_ms: i64,
    pub says: String,
}

/// What a node's lines say of the mark.
#[derive(Debug, Default)]
pub struct Followed {
    pub traffic: Traffic,
    /// Newcomers' replies that went for room, each going one: what the
    /// mark judges.
    pub judged: u64,
    pub misses: Vec<Miss>,
    /// Stored again, in a run whose files don't say what for, or in what
    /// order.
    pub unknown: u64,
    /// What each identity holds among the newcomers' in the end, by this
    /// count, with what waits: what a test holds against the node's rows.
    pub holds: BTreeMap<String, u64>,
}

/// A reply the node holds, by this count.
struct Here {
    /// Among the newcomers' replies: its own basis is a newcomer's, and
    /// no member's reply is held under it.
    newcomers: bool,
    deleted: bool,
}

/// The last time a reply went.
struct Went {
    at_ms: i64,
    why: GoneWhy,
    /// Of what was seen by then: the order of its author's losses, and
    /// the lines on the newcomers' room.
    order: u64,
    rooms: usize,
    judged: bool,
}

/// What went for a reply that was taken in.
#[derive(Default)]
struct Exchange {
    newcomers: u64,
    out_of_order: Option<String>,
    /// What one of the two held isn't known, so neither is the order.
    unsure: bool,
    /// The lines on the newcomers' room, when the first of them went.
    rooms: usize,
}

/// A reply stored again as context, until one under it is.
struct AsContext {
    reply: u32,
    went: Went,
    stored_ms: i64,
    bytes: u64,
}

/// One node's newcomers' replies, followed through its log.
pub struct Follow<'a> {
    replies: &'a Replies,
    /// What left the node, in order, not yet seen.
    rows: VecDeque<&'a DiscussionGone>,
    /// The threads its owner opened, and when each look was done.
    looks: Vec<(String, i64)>,
    /// The replies and deletes its owner wrote there, and when, not yet
    /// seen: a node's log says what came to it, and these didn't.
    own: VecDeque<(i64, String)>,
    asked: HashMap<u64, AskedAs>,
    held: HashMap<u32, Here>,
    /// The replies held under each.
    under: HashMap<u32, Vec<u32>>,
    waits: HashMap<u32, u64>,
    /// What each identity holds among the newcomers', what waits with it.
    holds: HashMap<&'a str, u64>,
    /// Its author's delete is held, or was, by reply.
    taken_back: HashSet<u32>,
    came: HashSet<u32>,
    stored: HashSet<u32>,
    stored_ms: HashMap<u32, i64>,
    /// How each reply that waits, or comes now, was asked for, and
    /// whether it had come before.
    route: HashMap<u32, (Option<AskedAs>, bool)>,
    /// Those that were refused for room and haven't come since: whether
    /// they had come before, and what was noted of them if so. Still in
    /// hand, such a one is stored after all if one that's stored needs it
    /// above itself.
    refused: HashMap<u32, Option<Again>>,
    went: HashMap<u32, Went>,
    goings: HashMap<u32, u64>,
    exchange: HashMap<u32, Exchange>,
    /// The room for one more newcomer's reply, as each line gave it, and
    /// whether that was room again.
    rooms: Vec<(u64, bool)>,
    /// How many of those lines there were when a reply last went or was
    /// refused.
    out: HashMap<u32, usize>,
    pressed: Option<bool>,
    order: u64,
    lost: HashMap<&'a str, u64>,
    context: Vec<AsContext>,
    /// A copy's node, whose world's lines aren't there: nothing says what
    /// anybody held here as the copy began.
    blind: bool,
    done: Followed,
}

impl Traffic {
    /// Of the replies that came again, those that were recovery, those
    /// stored in room left over, and those fetched for nothing: records
    /// and bytes of each. What was here already, or was left to wait, is
    /// none of them.
    pub fn recovery(&self) -> (u64, u64) {
        self.sum(Again::recovery)
    }

    pub fn left_over(&self) -> (u64, u64) {
        self.sum(|became| became == Again::LeftOver)
    }

    pub fn for_nothing(&self) -> (u64, u64) {
        self.sum(Again::for_nothing)
    }

    fn sum(&self, pick: fn(Again) -> bool) -> (u64, u64) {
        self.again_became
            .iter()
            .filter(|(became, _)| pick(**became))
            .fold((0, 0), |all, (_, n)| (all.0 + n.0, all.1 + n.1))
    }

    /// Adds another node's.
    pub fn add(&mut self, other: &Traffic) {
        self.came += other.came;
        self.came_bytes += other.came_bytes;
        self.again += other.again;
        self.again_bytes += other.again_bytes;
        for (became, (records, bytes)) in &other.again_became {
            let cell = self.again_became.entry(*became).or_default();
            *cell = (cell.0 + records, cell.1 + bytes);
        }
        self.stored += other.stored;
        self.stored_again += other.stored_again;
        for (why, n) in &other.stored_again_why {
            *self.stored_again_why.entry(*why).or_insert(0) += n;
        }
        self.refused += other.refused;
        self.past_level += other.past_level;
        self.entombed += other.entombed;
        self.no_hint += other.no_hint;
        self.lists_again += other.lists_again;
        self.went += other.went;
        self.went_most = self.went_most.max(other.went_most);
        self.went_with_some_room += other.went_with_some_room;
    }
}

impl<'a> Follow<'a> {
    pub fn new(
        replies: &'a Replies,
        rows: impl IntoIterator<Item = &'a DiscussionGone>,
        looks: Vec<(String, i64)>,
        mut own: Vec<(i64, String)>,
    ) -> Self {
        own.sort();
        Follow {
            replies,
            rows: rows.into_iter().collect(),
            looks,
            own: own.into(),
            asked: HashMap::new(),
            held: HashMap::new(),
            under: HashMap::new(),
            waits: HashMap::new(),
            holds: HashMap::new(),
            taken_back: HashSet::new(),
            came: HashSet::new(),
            stored: HashSet::new(),
            stored_ms: HashMap::new(),
            route: HashMap::new(),
            refused: HashMap::new(),
            went: HashMap::new(),
            goings: HashMap::new(),
            exchange: HashMap::new(),
            rooms: Vec::new(),
            out: HashMap::new(),
            pressed: None,
            order: 0,
            lost: HashMap::new(),
            context: Vec::new(),
            blind: false,
            done: Followed::default(),
        }
    }

    /// The node is a copy's, and its world's lines aren't there.
    pub fn blind(&mut self) {
        self.blind = true;
    }

    /// The next line of the node's log.
    pub fn saw(&mut self, event: &StandingEvent) {
        self.order += 1;
        match event {
            StandingEvent::Started { at_ms } => {
                self.rows_until(*at_ms, None);
                self.asked.clear();
            }
            StandingEvent::Asked {
                request,
                asked_as: Some(asked_as),
                ..
            } => {
                self.asked.insert(*request, *asked_as);
            }
            StandingEvent::NewcomersRoom {
                pressed,
                newcomers,
                tenth,
                free,
                room,
                at_ms,
                ..
            } => {
                self.rows_until(*at_ms, None);
                self.pressed = Some(*pressed);
                let inside = tenth.saturating_sub(*newcomers);
                self.rooms.push(match pressed {
                    true => (0, false),
                    false => (
                        inside.max(*free),
                        *free >= (room / 10).max(LEAST) || inside >= (tenth / 10).max(LEAST),
                    ),
                });
            }
            StandingEvent::ListAgain { .. } => self.done.traffic.lists_again += 1,
            StandingEvent::PassedBy { why, ids, .. } => {
                let n = ids.len() as u64;
                match why.as_ref() {
                    "past_level" => self.done.traffic.past_level += n,
                    "entombed" => self.done.traffic.entombed += n,
                    "no_hint" => self.done.traffic.no_hint += n,
                    _ => {}
                }
            }
            StandingEvent::Came {
                request,
                id,
                came_as,
                at_ms,
                ..
            } => {
                let id = id.to_string();
                self.rows_until(*at_ms, Some(&id));
                if let Some(&n) = self.replies.deletes.get(&id) {
                    if matches!(came_as, CameAs::Stored { .. } | CameAs::Waiting) {
                        self.took_back(n);
                    }
                    return;
                }
                let Some(n) = self.replies.of(&id) else {
                    return;
                };
                let asked_as = request.and_then(|r| self.asked.get(&r)).copied();
                self.arrived(n, asked_as, came_as, *at_ms);
            }
            StandingEvent::Woke {
                id, came_as, at_ms, ..
            }
            | StandingEvent::Retried {
                id, came_as, at_ms, ..
            } => {
                let id = id.to_string();
                self.rows_until(*at_ms, Some(&id));
                if let Some(&n) = self.replies.deletes.get(&id) {
                    if matches!(came_as, CameAs::Stored { .. }) {
                        self.took_back(n);
                    }
                    return;
                }
                let Some(n) = self.replies.of(&id) else {
                    return;
                };
                if *came_as == CameAs::Waiting {
                    // One that was in hand waits from now on.
                    self.waits_from_now(n);
                    return;
                }
                self.waits_no_more(n);
                if let CameAs::Stored { .. } = came_as {
                    self.needed_after_all(n);
                }
                self.became(n, came_as, *at_ms);
            }
            StandingEvent::WaitedOut { id, at_ms, .. } => {
                self.rows_until(*at_ms, None);
                if let Some(n) = self.replies.of(&id.to_string()) {
                    self.waits_no_more(n);
                    self.ended(n, Again::Waited);
                }
            }
            _ => {}
        }
    }

    /// What is counted and judged begins here. The lines before this were a
    /// copy's world's, and say what its node held as the copy began.
    pub fn begins(&mut self) {
        self.done = Followed::default();
        self.goings.clear();
        self.context.clear();
    }

    /// What the node's lines came to.
    pub fn end(mut self) -> Followed {
        self.rows_until(i64::MAX, None);
        let waiting: Vec<u32> = self.route.keys().copied().collect();
        for n in waiting {
            self.ended(n, Again::Waited);
        }
        for c in std::mem::take(&mut self.context) {
            self.context_unmet(c);
        }
        self.done.traffic.went_most = self.goings.values().copied().max().unwrap_or(0);
        let holds = self.holds.iter().filter(|(_, bytes)| **bytes > 0);
        self.done.holds = holds
            .map(|(who, bytes)| (who.to_string(), *bytes))
            .collect();
        self.done
    }

    /// What a node counts the reply as now.
    fn size(&self, n: u32) -> u64 {
        let reply = self.replies.get(n);
        match self.taken_back.contains(&n) {
            true => reply.record,
            false => reply.record + reply.text,
        }
    }

    /// Takes up what the owner wrote and what left by `at_ms`, and with it
    /// the rows of what made room for `taken_in`, whose line this is.
    fn rows_until(&mut self, at_ms: i64, taken_in: Option<&str>) {
        while self.own.front().is_some_and(|(at, _)| *at <= at_ms)
            && let Some((at, id)) = self.own.pop_front()
        {
            self.left_until(at, Some(&id));
            if let Some(n) = self.replies.of(&id) {
                self.wrote(n, at);
            } else if let Some(&n) = self.replies.deletes.get(&id) {
                self.took_back(n);
            }
        }
        self.left_until(at_ms, taken_in);
    }

    /// The node's owner wrote the reply `n` there: it's held from then on,
    /// and is no traffic.
    fn wrote(&mut self, n: u32, at_ms: i64) {
        self.order += 1;
        self.stored.insert(n);
        self.stored_ms.insert(n, at_ms);
        self.holds_now(n);
        self.context_met(n);
    }

    fn left_until(&mut self, at_ms: i64, taken_in: Option<&str>) {
        let mut take = 0;
        for (i, row) in self.rows.iter().enumerate() {
            if row.at_ms > at_ms {
                break;
            }
            let its_own = taken_in.is_some() && row.made_for.as_deref() == taken_in;
            if row.at_ms < at_ms || its_own || row.made_for.is_none() {
                take = i + 1;
            }
        }
        for _ in 0..take {
            if let Some(row) = self.rows.pop_front() {
                self.left(row);
            }
        }
    }

    /// Something left the node's discussion.
    fn left(&mut self, row: &'a DiscussionGone) {
        self.order += 1;
        let Some(n) = row.id.as_deref().and_then(|id| self.replies.of(id)) else {
            return;
        };
        let waited = row.kind == "waiting";
        if row.kind != "reply" && !waited {
            return;
        }
        let newcomers = waited || row.part.as_deref() != Some("members");
        let author = self.replies.get(n).author.as_str();
        // What it went for, if that's a reply.
        if newcomers
            && let Some(taken_in) = row.made_for.as_deref()
            && let Some(f) = self.replies.of(taken_in)
        {
            let theirs = self.holds.get(author).copied().unwrap_or(0);
            let comes = self.replies.get(f).author.as_str();
            let with_it = self.holds.get(comes).copied().unwrap_or(0) + self.size(f);
            let in_order = match author == comes {
                true => self.replies.older(n, f),
                false => theirs > with_it,
            };
            let rooms = self.rooms.len();
            let exchange = self.exchange.entry(f).or_insert_with(|| Exchange {
                rooms,
                ..Exchange::default()
            });
            exchange.newcomers += 1;
            let unsure = author != comes
                && (self.blind
                    || [author, comes]
                        .iter()
                        .any(|who| self.replies.unsure.contains(*who)));
            exchange.unsure |= unsure;
            if !in_order && !unsure && exchange.out_of_order.is_none() {
                exchange.out_of_order = Some(match author == comes {
                    true => "it took the place of a newer reply of its own author".into(),
                    false => format!(
                        "it took the place of a reply of one who held {theirs} bytes, and its author held {with_it} with it"
                    ),
                });
            }
            if row.why == GoneWhy::NewcomersPast && self.pressed == Some(false) {
                self.done.traffic.went_with_some_room += 1;
            }
        }
        if waited {
            self.waits_no_more(n);
            self.ended(n, Again::Waited);
            return;
        }
        self.gives_up(n);
        if !newcomers {
            return;
        }
        if matches!(row.why, GoneWhy::Closed | GoneWhy::Tombstones) {
            self.lost.insert(author, self.order);
        } else {
            self.done.traffic.went += 1;
            *self.goings.entry(n).or_insert(0) += 1;
        }
        let judged = matches!(
            row.why,
            GoneWhy::NewcomersPast | GoneWhy::Members | GoneWhy::Fit
        );
        self.done.judged += u64::from(judged);
        self.out.insert(n, self.rooms.len());
        self.went.insert(
            n,
            Went {
                at_ms: row.at_ms,
                why: row.why,
                order: self.order,
                rooms: self.rooms.len(),
                judged,
            },
        );
    }

    /// A reply came from a peer.
    fn arrived(&mut self, n: u32, asked_as: Option<AskedAs>, came_as: &CameAs, at_ms: i64) {
        let newcomers = self.replies.get(n).newcomers;
        let before = !self.came.insert(n);
        self.refused.remove(&n);
        if newcomers {
            let bytes = self.size(n);
            let t = &mut self.done.traffic;
            t.came += 1;
            t.came_bytes += bytes;
            if before {
                t.again += 1;
                t.again_bytes += bytes;
            }
        }
        match came_as {
            // It waits: what becomes of it is said by a later line. One
            // that waits already keeps the way it was asked for.
            CameAs::Waiting => {
                if self.waits_from_now(n) {
                    if newcomers {
                        self.route.insert(n, (asked_as, before));
                    }
                } else if newcomers && before {
                    self.note_again(n, Again::Had);
                }
            }
            CameAs::Had => {
                if newcomers && before {
                    self.note_again(n, Again::Had);
                }
            }
            // In hand while its page is read: it holds nothing here, and a
            // later line says what became of it.
            CameAs::InHand => {
                if newcomers {
                    self.route.insert(n, (asked_as, before));
                }
            }
            _ => {
                if newcomers {
                    self.route.insert(n, (asked_as, before));
                }
                self.became(n, came_as, at_ms);
            }
        }
    }

    /// What became of a reply that came, or that waited.
    fn became(&mut self, n: u32, came_as: &CameAs, at_ms: i64) {
        match came_as {
            CameAs::Stored { .. } => self.takes_in(n, at_ms),
            CameAs::NoRoom { .. } => {
                let noted = self.ended(n, Again::NoRoom);
                if self.replies.get(n).newcomers {
                    self.done.traffic.refused += 1;
                    self.refused.insert(n, noted);
                }
                self.out.insert(n, self.rooms.len());
            }
            _ => _ = self.ended(n, Again::NotKept),
        }
    }

    /// The reply is stored now, without having come again. If it was
    /// refused when it came, it was in hand since, and one under it that's
    /// stored needs it: it's that one's context, and wasn't refused.
    fn needed_after_all(&mut self, n: u32) {
        let Some(noted) = self.refused.remove(&n) else {
            return;
        };
        let bytes = self.size(n);
        let t = &mut self.done.traffic;
        t.refused = t.refused.saturating_sub(1);
        if let Some(cell) = noted.and_then(|became| t.again_became.get_mut(&became)) {
            *cell = (cell.0.saturating_sub(1), cell.1.saturating_sub(bytes));
        }
        self.route.insert(n, (Some(AskedAs::Path), noted.is_some()));
    }

    /// The reply waits here from now on, and counts with what its author
    /// holds. False if it did already.
    fn waits_from_now(&mut self, n: u32) -> bool {
        if self.waits.contains_key(&n) {
            return false;
        }
        let bytes = self.size(n);
        self.waits.insert(n, bytes);
        *self.holds.entry(&self.replies.get(n).author).or_insert(0) += bytes;
        true
    }

    /// The reply isn't on its way any more. If it had come before, what
    /// became of it this time, which is given back: `listed`, for one that
    /// came from a list.
    fn ended(&mut self, n: u32, listed: Again) -> Option<Again> {
        self.exchange.remove(&n);
        let Some((asked_as, true)) = self.route.remove(&n) else {
            return None;
        };
        let became = match asked_as {
            Some(AskedAs::Path | AskedAs::Needed) => match listed {
                Again::Recovered | Again::LeftOver | Again::WithoutRoom => Again::Context,
                _ => Again::ContextNotKept,
            },
            Some(AskedAs::Thread) => Again::Look,
            Some(AskedAs::List) | None => listed,
        };
        self.note_again(n, became);
        Some(became)
    }

    fn note_again(&mut self, n: u32, became: Again) {
        let bytes = self.size(n);
        let cell = self.done.traffic.again_became.entry(became).or_default();
        cell.0 += 1;
        cell.1 += bytes;
    }

    /// The node stored the reply.
    fn takes_in(&mut self, n: u32, at_ms: i64) {
        let reply = self.replies.get(n);
        let exchange = self.exchange.remove(&n);
        let asked_as = self.route.get(&n).and_then(|(asked_as, _)| *asked_as);
        let again = !self.stored.insert(n);
        self.stored_ms.insert(n, at_ms);
        let size = self.size(n);
        self.holds_now(n);
        if !reply.newcomers {
            // What was stored above it, as its context.
            self.context_met(n);
            return;
        }
        self.done.traffic.stored += 1;
        self.context_met(n);
        // Room again, since it was last here or last refused?
        let since = self.out.remove(&n).unwrap_or(0).min(self.rooms.len());
        let mut became = match self.rooms[since..].iter().any(|(_, again)| *again) {
            true => Again::Recovered,
            false => Again::LeftOver,
        };
        if again {
            self.done.traffic.stored_again += 1;
            let why = match self.went.remove(&n) {
                Some(went) if went.judged => {
                    let why = self.stored_again(n, &went, exchange.as_ref(), asked_as, at_ms);
                    match &why {
                        Ok(StoredAgain::Unknown) => self.done.unknown += 1,
                        Ok(_) => {}
                        Err(says) => self.done.misses.push(Miss {
                            reply: reply.id.clone(),
                            went_ms: went.at_ms,
                            why: went.why,
                            stored_ms: at_ms,
                            says: says.clone(),
                        }),
                    }
                    if let Ok(StoredAgain::Context) = why {
                        // Said once one under it is stored too.
                        self.context.push(AsContext {
                            reply: n,
                            went,
                            stored_ms: at_ms,
                            bytes: size,
                        });
                        let under = self.under.get(&n).cloned().unwrap_or_default();
                        for child in under {
                            self.context_met(child);
                        }
                        None
                    } else {
                        Some(why.unwrap_or(StoredAgain::WithoutRoom))
                    }
                }
                _ => Some(StoredAgain::WentOtherwise),
            };
            if let Some(why) = why {
                *self.done.traffic.stored_again_why.entry(why).or_insert(0) += 1;
                if why == StoredAgain::WithoutRoom {
                    became = Again::WithoutRoom;
                }
            }
        }
        self.ended(n, became);
    }

    /// The reply `n` is held from now on, and counted.
    fn holds_now(&mut self, n: u32) {
        let reply = self.replies.get(n);
        self.held.insert(
            n,
            Here {
                newcomers: reply.newcomers,
                deleted: self.taken_back.contains(&n),
            },
        );
        if let Some(parent) = reply.parent.as_deref().and_then(|p| self.replies.of(p)) {
            self.under.entry(parent).or_default().push(n);
        }
        if !reply.newcomers {
            // One that was taken back before it came keeps nothing by
            // itself.
            if !self.taken_back.contains(&n) || self.held_up(n) {
                self.brings_up(n);
            }
            return;
        }
        *self.holds.entry(&reply.author).or_insert(0) += self.size(n);
        // One held under it from a member keeps it with the members', and
        // what it's under with it: a line's answer may be logged first.
        if self.held_up(n) {
            self.moves(n, false);
            self.brings_up(n);
        }
    }

    /// Why a reply that went for room is stored again, or what's wrong
    /// with it.
    fn stored_again(
        &self,
        n: u32,
        went: &Went,
        exchange: Option<&Exchange>,
        asked_as: Option<AskedAs>,
        at_ms: i64,
    ) -> Result<StoredAgain, String> {
        let reply = self.replies.get(n);
        if self.pressed.is_none() {
            return Ok(StoredAgain::Unknown);
        }
        let Some(exchange) = exchange.filter(|e| e.newcomers > 0) else {
            return Ok(StoredAgain::FreeRoom);
        };
        let size = self.size(n);
        let since = went.rooms.min(self.rooms.len());
        let until = exchange.rooms.clamp(since, self.rooms.len());
        let most = self.rooms[since..until]
            .iter()
            .map(|(room, _)| *room)
            .max()
            .unwrap_or(0);
        let fell = self
            .lost
            .get(reply.author.as_str())
            .is_some_and(|&at| at > went.order);
        let room_came = most >= size || fell;
        if room_came && exchange.out_of_order.is_none() && !exchange.unsure {
            return Ok(StoredAgain::RoomSince);
        }
        let looked = |thread: &String| {
            self.looks
                .iter()
                .any(|(t, at)| t == thread && (at_ms..at_ms + HOUR_MS).contains(at))
        };
        if asked_as == Some(AskedAs::Thread) && reply.thread.as_ref().is_some_and(looked) {
            return Ok(StoredAgain::Look);
        }
        if matches!(asked_as, Some(AskedAs::Path | AskedAs::Needed)) {
            return Ok(StoredAgain::Context);
        }
        // A failure, unless what isn't known could make it right: how much
        // it takes or its author held, or, with nothing else wrong, the
        // order.
        let unsure = self.replies.unsure.contains(&reply.author);
        if unsure || (room_came && exchange.out_of_order.is_none()) {
            return Ok(StoredAgain::Unknown);
        }
        Err(match (&exchange.out_of_order, room_came) {
            (Some(order), true) => format!("room had come free since, but {order}"),
            (Some(order), false) => format!("no room had come free since, and {order}"),
            (None, _) => format!(
                "in another newcomer's place, and no room had come free since: at most {most} bytes, and it takes {size}"
            ),
        })
    }

    /// The reply `child` is stored: one above it that was stored again as
    /// its context is just that.
    fn context_met(&mut self, child: u32) {
        let Some(parent) = self
            .replies
            .get(child)
            .parent
            .as_deref()
            .and_then(|p| self.replies.of(p))
        else {
            return;
        };
        let Some(at) = self.stored_ms.get(&child).copied() else {
            return;
        };
        let before = self.context.len();
        self.context
            .retain(|c| c.reply != parent || (at - c.stored_ms).abs() > WITH_IT_MS);
        let met = (before - self.context.len()) as u64;
        if met > 0 {
            *self
                .done
                .traffic
                .stored_again_why
                .entry(StoredAgain::Context)
                .or_insert(0) += met;
        }
    }

    /// Stored again as context, and nothing under it was.
    fn context_unmet(&mut self, c: AsContext) {
        let became = &mut self.done.traffic.again_became;
        if let Some(cell) = became.get_mut(&Again::Context) {
            *cell = (cell.0.saturating_sub(1), cell.1.saturating_sub(c.bytes));
            let cell = became.entry(Again::WithoutRoom).or_default();
            *cell = (cell.0 + 1, cell.1 + c.bytes);
        }
        *self
            .done
            .traffic
            .stored_again_why
            .entry(StoredAgain::WithoutRoom)
            .or_insert(0) += 1;
        self.done.misses.push(Miss {
            reply: self.replies.get(c.reply).id.clone(),
            went_ms: c.went.at_ms,
            why: c.went.why,
            stored_ms: c.stored_ms,
            says: format!(
                "asked for as the reply above one that waited, and nothing under it was stored with it; it takes {} bytes",
                c.bytes
            ),
        });
    }

    /// The reply doesn't wait any more.
    fn waits_no_more(&mut self, n: u32) {
        if let Some(bytes) = self.waits.remove(&n) {
            self.takes_from(n, bytes);
        }
    }

    fn takes_from(&mut self, n: u32, bytes: u64) {
        if let Some(held) = self.holds.get_mut(self.replies.get(n).author.as_str()) {
            *held = held.saturating_sub(bytes);
        }
    }

    /// The reply left the node: it's counted no more, and what it kept
    /// with the members' above it is looked at again.
    fn gives_up(&mut self, n: u32) {
        let size = self.size(n);
        let Some(here) = self.held.remove(&n) else {
            return;
        };
        if here.newcomers {
            self.takes_from(n, size);
        }
        self.settles_above(n, true);
    }

    /// Its author took the reply back: its text goes, and a member's
    /// keeps nothing above it with the members' any more.
    fn took_back(&mut self, n: u32) {
        let before = self.size(n);
        if !self.taken_back.insert(n) {
            return;
        }
        let after = self.size(n);
        if self.waits.contains_key(&n) {
            // It waits with its text until it's looked at again.
            return;
        }
        let Some(here) = self.held.get_mut(&n) else {
            return;
        };
        here.deleted = true;
        if here.newcomers {
            self.takes_from(n, before - after);
            self.lost.insert(&self.replies.get(n).author, self.order);
        }
        self.settles_above(n, false);
    }

    /// Whether a member's reply is held under `n`, or one that is itself
    /// held up: a deleted member's holds nothing up by itself.
    fn held_up(&self, n: u32) -> bool {
        self.under.get(&n).is_some_and(|under| {
            under.iter().any(|c| {
                self.held.get(c).is_some_and(|here| {
                    !here.newcomers
                        && (self.replies.get(*c).newcomers || !here.deleted || self.held_up(*c))
                })
            })
        })
    }

    /// The replies above a member's that was stored count with the
    /// members' (6.0d), up to one that does already. A member's that was
    /// taken back is passed on the way.
    fn brings_up(&mut self, n: u32) {
        let mut next = self.replies.get(n).parent.as_deref();
        while let Some(parent) = next.and_then(|p| self.replies.of(p)) {
            let Some(here) = self.held.get(&parent) else {
                break;
            };
            if !here.newcomers && !self.passed_on(parent) {
                break;
            }
            self.moves(parent, false);
            next = self.replies.get(parent).parent.as_deref();
        }
    }

    /// Whether the held reply `n` is a member's that was taken back: it
    /// counts with the members' and keeps nothing above it there by
    /// itself.
    fn passed_on(&self, n: u32) -> bool {
        !self.replies.get(n).newcomers && self.held.get(&n).is_some_and(|here| here.deleted)
    }

    /// The reply `n` went, or was taken back: those above it count with
    /// the newcomers' again, up to the first that something else keeps.
    fn settles_above(&mut self, n: u32, went: bool) {
        let mut below = n;
        let mut gone = went;
        while let Some(parent) = self
            .replies
            .get(below)
            .parent
            .as_deref()
            .and_then(|p| self.replies.of(p))
        {
            if gone && let Some(under) = self.under.get_mut(&parent) {
                under.retain(|c| *c != below);
            }
            gone = false;
            let with_members = self.held.get(&parent).is_some_and(|here| !here.newcomers);
            if !with_members || self.held_up(parent) {
                break;
            }
            if self.replies.get(parent).newcomers {
                self.moves(parent, true);
            } else if !self.passed_on(parent) {
                break;
            }
            below = parent;
        }
    }

    /// The held reply `n` counts among the newcomers' from now on, or not.
    fn moves(&mut self, n: u32, newcomers: bool) {
        let size = self.size(n);
        let author = self.replies.get(n).author.as_str();
        let Some(here) = self.held.get_mut(&n) else {
            return;
        };
        if here.newcomers == newcomers {
            return;
        }
        here.newcomers = newcomers;
        let held = self.holds.entry(author).or_insert(0);
        match newcomers {
            true => *held += size,
            false => {
                *held = held.saturating_sub(size);
                self.lost.insert(author, self.order);
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use iroh::SecretKey;
    use osp_proto::{ObjectId, community::CommunityId};

    use super::*;

    /// Any endpoint, community and signer: the count reads none of them.
    fn peer() -> iroh::EndpointId {
        SecretKey::from_bytes(&[9; 32]).public()
    }

    fn community() -> CommunityId {
        CommunityId::of_founding(id(255))
    }

    pub fn id(n: u8) -> ObjectId {
        ObjectId::from_bytes([n; 32])
    }

    const BYTES: u64 = 845;

    /// Reply `n` by `author`, dated `n` minutes in, under `parent`. A
    /// member's stands on a basis.
    fn reply(n: u8, author: &str, parent: Option<u8>) -> Reply {
        Reply {
            id: id(n).to_string(),
            author: author.into(),
            at_ms: i64::from(n) * MINUTE_MS,
            thread: Some("tomatoes".into()),
            parent: parent.map(|p| id(p).to_string()),
            newcomers: author != "Kim",
            record: BYTES - 40,
            text: 40,
            known: true,
        }
    }

    /// A node's lines, one a second.
    #[derive(Default)]
    pub struct Lines {
        at_ms: i64,
        requests: u64,
        events: Vec<StandingEvent>,
        rows: Vec<DiscussionGone>,
        own: Vec<(i64, String)>,
    }

    impl Lines {
        pub fn tick(&mut self) -> i64 {
            self.at_ms += 1000;
            self.at_ms
        }

        /// How the newcomers stand to their room, which is `free`: room
        /// again from 2,000 bytes on.
        pub fn room(&mut self, free: u64) -> &mut Self {
            let at_ms = self.tick();
            self.events.push(StandingEvent::NewcomersRoom {
                community: community(),
                pressed: free < 837,
                newcomers: 10_000,
                tenth: 9_000,
                free,
                room: 20_000,
                at_ms,
            });
            self
        }

        /// Reply `n` comes, asked for as `asked_as`, in the place of
        /// each of `of`, `why`.
        pub fn comes(
            &mut self,
            n: u8,
            asked_as: AskedAs,
            of: &[(u8, &str, GoneWhy)],
            came_as: CameAs,
        ) -> &mut Self {
            let at_ms = self.tick();
            let request = self.requests;
            self.requests += 1;
            self.events.push(StandingEvent::Asked {
                request,
                community: community(),
                peer: peer(),
                ids: vec![id(n)],
                at_ms,
                asked_as: Some(asked_as),
            });
            for (gone, author, why) in of {
                self.goes(*gone, author, *why, Some(n));
            }
            self.events.push(StandingEvent::Came {
                request: Some(request),
                peer: peer(),
                id: id(n),
                community: Some(community()),
                kind: Some("reply".into()),
                author: peer(),
                came_as,
                at_ms: self.at_ms,
            });
            self
        }

        /// Reply `n`, which came before, is looked at again: `woke`, by one
        /// it waited for.
        fn again(&mut self, n: u8, woke: bool, came_as: CameAs) -> &mut Self {
            let at_ms = self.tick();
            let (id, community, kind) = (id(n), Some(community()), Some("reply".into()));
            let (author, from, arrived_ms) = (peer(), Some(peer()), at_ms);
            self.events.push(match woke {
                true => StandingEvent::Woke {
                    id,
                    community,
                    kind,
                    author,
                    from,
                    arrived_ms,
                    came_as,
                    at_ms,
                },
                false => StandingEvent::Retried {
                    id,
                    community,
                    kind,
                    author,
                    from,
                    arrived_ms,
                    came_as,
                    at_ms,
                },
            });
            self
        }

        pub fn stored(&mut self, n: u8) -> &mut Self {
            self.comes(n, AskedAs::List, &[], CameAs::Stored { woke: 0 })
        }

        pub fn goes(
            &mut self,
            n: u8,
            author: &str,
            why: GoneWhy,
            made_for: Option<u8>,
        ) -> &mut Self {
            self.rows.push(DiscussionGone {
                community: community().to_string(),
                kind: "reply".into(),
                id: Some(id(n).to_string()),
                part: Some("newcomers".into()),
                author: Some(author.into()),
                why,
                count: 1,
                bytes: BYTES,
                at_ms: self.at_ms,
                taken_back: false,
                made_for: made_for.map(|m| id(m).to_string()),
            });
            self
        }

        /// The lines so far.
        pub fn len(&self) -> usize {
            self.events.len()
        }

        /// The same for a copy that began with line `began`, and by its own
        /// lines alone.
        pub fn followed_from(&self, replies: &Replies, began: usize) -> Followed {
            let mut follow = Follow::new(replies, &self.rows, Vec::new(), Vec::new());
            let (before, copys) = self.events.split_at(began);
            before.iter().for_each(|event| follow.saw(event));
            follow.begins();
            copys.iter().for_each(|event| follow.saw(event));
            follow.end()
        }

        pub fn alone_from(&self, replies: &Replies, began: usize) -> Followed {
            let mut follow = Follow::new(replies, &self.rows, Vec::new(), Vec::new());
            follow.blind();
            self.events[began..]
                .iter()
                .for_each(|event| follow.saw(event));
            follow.end()
        }

        pub fn followed(&self, replies: &Replies, looks: &[i64]) -> Followed {
            let looks = looks.iter().map(|at| ("tomatoes".into(), *at)).collect();
            let mut follow = Follow::new(replies, &self.rows, looks, self.own.clone());
            for event in &self.events {
                follow.saw(event);
            }
            follow.end()
        }
    }

    pub const STORED: CameAs = CameAs::Stored { woke: 0 };
    pub const PAST: GoneWhy = GoneWhy::NewcomersPast;

    pub fn why(f: &Followed) -> Vec<(StoredAgain, u64)> {
        f.traffic
            .stored_again_why
            .iter()
            .map(|(why, n)| (*why, *n))
            .collect()
    }

    /// Mallory's 1, 2, 3 and Ned's 4 are held and the room is full.
    /// Mallory's oldest goes for Nora's 5.
    fn full() -> (Replies, Lines) {
        let replies = Replies::new(
            [
                reply(1, "Mallory", None),
                reply(2, "Mallory", None),
                reply(3, "Mallory", None),
                reply(4, "Ned", None),
                reply(5, "Nora", None),
                reply(6, "Kim", Some(1)),
                reply(7, "Mallory", None),
                reply(8, "Nora", None),
            ],
            [(id(30).to_string(), id(4).to_string(), "Ned".to_string())],
        );
        let mut lines = Lines::default();
        lines.room(4 * BYTES);
        for n in 1..=4 {
            lines.stored(n);
        }
        lines
            .room(0)
            .comes(5, AskedAs::List, &[(1, "Mallory", PAST)], STORED);
        (replies, lines)
    }

    /// The next list offers what went, and it's stored in the place of
    /// the next: the mark's failure, whatever else was read between.
    #[test]
    fn a_reply_stored_again_in_anothers_place_fails() {
        let (replies, mut lines) = full();
        lines.comes(1, AskedAs::List, &[(2, "Mallory", PAST)], STORED);
        let f = lines.followed(&replies, &[]);
        assert_eq!((f.judged, f.misses.len(), f.unknown), (2, 1, 0));
        assert!(
            f.misses[0].says.contains("a newer reply of its own author"),
            "{}",
            f.misses[0].says
        );
        assert_eq!(why(&f), [(StoredAgain::WithoutRoom, 1)]);
        let t = &f.traffic;
        assert_eq!((t.came, t.again, t.stored, t.stored_again), (6, 1, 6, 1));
        assert_eq!(t.for_nothing(), (1, BYTES));
        assert_eq!(t.recovery(), (0, 0));

        // In the place of one who holds less, and of one who holds more:
        // no room had come free for either.
        for place in [(4, "Ned"), (5, "Nora")] {
            let (replies, mut lines) = full();
            lines.comes(1, AskedAs::List, &[(place.0, place.1, PAST)], STORED);
            assert_eq!(lines.followed(&replies, &[]).misses.len(), 1);
        }
        let (replies, mut lines) = full();
        lines.comes(4, AskedAs::List, &[], CameAs::Had);
        lines.goes(4, "Ned", GoneWhy::Members, None);
        lines.comes(4, AskedAs::List, &[(2, "Mallory", PAST)], STORED);
        let f = lines.followed(&replies, &[]);
        assert_eq!(f.misses.len(), 1);
        assert!(f.misses[0].says.contains("no room had come free since"));
    }

    /// Refused, or here already, it's traffic and no failure.
    #[test]
    fn a_reply_that_comes_again_and_is_refused_is_counted_and_not_judged() {
        let (replies, mut lines) = full();
        lines
            .comes(1, AskedAs::List, &[], CameAs::NoRoom { essential: false })
            .comes(2, AskedAs::List, &[], CameAs::Had);
        let f = lines.followed(&replies, &[]);
        assert_eq!((f.judged, f.misses.len()), (1, 0));
        let t = &f.traffic;
        assert_eq!((t.again, t.refused, t.stored_again), (2, 1, 0));
        assert_eq!(t.for_nothing(), (1, BYTES));
        assert_eq!(t.again_became[&Again::Had], (1, BYTES));
    }

    /// Room that came free is a reason, by an ordinary list as by any:
    /// free when the reply came, or free since and taken by others first.
    #[test]
    fn a_reply_stored_again_where_room_came_free_is_recovery() {
        let (replies, mut lines) = full();
        lines.room(3 * BYTES).stored(1);
        let f = lines.followed(&replies, &[]);
        assert_eq!((f.judged, f.misses.len()), (1, 0));
        assert_eq!(why(&f), [(StoredAgain::FreeRoom, 1)]);
        assert_eq!(f.traffic.recovery(), (1, BYTES));
        assert_eq!(f.traffic.left_over(), (0, 0));

        // Room for it and no more, as an exchange leaves over, is none
        // of the mark's failures, and it isn't called recovery.
        let (replies, mut lines) = full();
        lines.room(2 * BYTES).stored(1);
        let f = lines.followed(&replies, &[]);
        assert_eq!(why(&f), [(StoredAgain::FreeRoom, 1)]);
        assert_eq!(f.traffic.recovery(), (0, 0));
        assert_eq!(f.traffic.left_over(), (1, BYTES));
        // Nor is it for one that was refused, when room again was before.
        let (replies, mut lines) = full();
        lines
            .room(3 * BYTES)
            .room(0)
            .comes(1, AskedAs::List, &[], CameAs::NoRoom { essential: false })
            .room(BYTES)
            .stored(1);
        let f = lines.followed(&replies, &[]);
        assert_eq!(f.traffic.for_nothing(), (1, BYTES));
        assert_eq!(f.traffic.left_over(), (1, BYTES));
        assert_eq!(f.traffic.recovery(), (0, 0));

        // Ned's went for Nora's; then Nora wrote more, in room that came
        // free, and one of Mallory's gives way to Ned's: she holds more.
        let (replies, mut lines) = full();
        lines
            .goes(4, "Ned", GoneWhy::Fit, None)
            .room(BYTES)
            .stored(7)
            .room(0)
            .comes(4, AskedAs::List, &[(2, "Mallory", PAST)], STORED);
        let f = lines.followed(&replies, &[]);
        assert_eq!((f.judged, f.misses.len()), (3, 0), "{:?}", f.misses);
        assert_eq!(why(&f), [(StoredAgain::RoomSince, 1)]);

        // Room for less than it takes is none. And with room come free,
        // an exchange the wrong way round still fails.
        for (free, gives, says) in [
            (BYTES - 1, (2, "Mallory"), "no room had come free since"),
            (BYTES, (5, "Nora"), "who held 845 bytes"),
        ] {
            let (replies, mut lines) = full();
            lines
                .goes(4, "Ned", GoneWhy::Fit, None)
                .room(free)
                .room(0)
                .comes(4, AskedAs::List, &[(gives.0, gives.1, PAST)], STORED);
            let f = lines.followed(&replies, &[]);
            assert_eq!(f.misses.len(), 1);
            assert!(f.misses[0].says.contains(says), "{}", f.misses[0].says);
        }
    }

    /// Its author's holdings fell otherwise than for room: a member's
    /// answer took one of theirs in with the members'.
    #[test]
    fn a_reply_whose_author_was_answered_may_come_back() {
        let replies = Replies::new(
            [
                reply(1, "Ned", None),
                reply(2, "Ned", None),
                reply(3, "Mallory", None),
                reply(4, "Mallory", None),
                reply(5, "Kim", Some(2)),
                reply(6, "Nora", None),
            ],
            [(id(31).to_string(), id(5).to_string(), "Kim".to_string())],
        );
        let ned_goes = |lines: &mut Lines| {
            lines.room(4 * BYTES);
            for n in 1..=4 {
                lines.stored(n);
            }
            lines
                .room(0)
                .comes(6, AskedAs::List, &[(1, "Ned", PAST)], STORED);
        };
        let back = |lines: &mut Lines| {
            lines.comes(1, AskedAs::List, &[(3, "Mallory", PAST)], STORED);
        };
        let mut lines = Lines::default();
        ned_goes(&mut lines);
        lines.stored(5);
        back(&mut lines);
        let f = lines.followed(&replies, &[]);
        assert_eq!(f.misses, []);
        assert_eq!(why(&f), [(StoredAgain::RoomSince, 1)]);
        // The same where Kim wrote it on her own node, which nothing came
        // to. It's no traffic. Taken back again, it keeps nothing.
        for (deleted, misses) in [(false, 0), (true, 1)] {
            let mut lines = Lines::default();
            ned_goes(&mut lines);
            let at = lines.tick();
            lines.own.push((at, id(5).to_string()));
            if deleted {
                let at = lines.tick();
                lines.own.push((at, id(31).to_string()));
            }
            back(&mut lines);
            let f = lines.followed(&replies, &[]);
            assert_eq!(f.misses.len(), misses);
            assert_eq!((f.traffic.came, f.traffic.stored), (6, 6));
        }
        // Not answered, he holds as much as she does with it.
        let mut lines = Lines::default();
        ned_goes(&mut lines);
        back(&mut lines);
        assert_eq!(lines.followed(&replies, &[]).misses.len(), 1);
    }

    /// Context comes back with what is under it, whichever line says so
    /// first, and with nothing under it fails.
    #[test]
    fn a_reply_that_comes_as_context_needs_one_under_it() {
        let comes = |lines: &mut Lines| {
            lines.comes(1, AskedAs::Path, &[(2, "Mallory", PAST)], STORED);
        };
        let (replies, mut lines) = full();
        comes(&mut lines);
        lines.stored(6);
        let f = lines.followed(&replies, &[]);
        assert_eq!(f.misses, []);
        assert_eq!(why(&f), [(StoredAgain::Context, 1)]);
        assert_eq!(f.traffic.recovery(), (1, BYTES));

        // Woken by it, the one under it is logged first.
        let (replies, mut lines) = full();
        lines
            .comes(6, AskedAs::List, &[], CameAs::Waiting)
            .again(6, true, STORED);
        lines.at_ms -= 1000;
        comes(&mut lines);
        let f = lines.followed(&replies, &[]);
        assert_eq!(f.misses, []);
        assert_eq!(why(&f), [(StoredAgain::Context, 1)]);

        let (replies, mut lines) = full();
        comes(&mut lines);
        let f = lines.followed(&replies, &[]);
        assert_eq!(f.misses.len(), 1);
        assert_eq!(f.traffic.for_nothing(), (1, BYTES));
        assert_eq!(f.traffic.recovery(), (0, 0));
    }

    /// A reply in hand has come once, and what became of it is said by a
    /// later line: stored, refused, or left to wait after all.
    #[test]
    fn a_reply_in_hand_comes_once_and_ends_by_a_later_line() {
        let refused = CameAs::NoRoom { essential: false };
        let (replies, mut lines) = full();
        lines
            .comes(7, AskedAs::List, &[], CameAs::InHand)
            .again(7, false, STORED);
        let f = lines.followed(&replies, &[]);
        let t = &f.traffic;
        assert_eq!((t.came, t.again, t.stored, t.refused), (6, 0, 6, 0));

        // The next lists offer one that went: in hand it finds no room,
        // or waits, which is no end yet.
        for (became, class) in [
            (refused.clone(), Again::NoRoom),
            (CameAs::Waiting, Again::Waited),
            (CameAs::Dropped, Again::NotKept),
        ] {
            let (replies, mut lines) = full();
            lines
                .comes(1, AskedAs::List, &[], CameAs::InHand)
                .again(1, false, became.clone());
            let f = lines.followed(&replies, &[]);
            let t = &f.traffic;
            assert_eq!((t.again, t.stored_again), (1, 0));
            assert_eq!(t.refused, u64::from(became == refused));
            assert_eq!(t.again_became, BTreeMap::from([(class, (1, BYTES))]));
            assert_eq!(f.misses, []);
        }
        // Waiting, it counts with what its author holds: Nora has more
        // than Ned would then, and with one that was refused she hasn't.
        for (became, misses) in [(CameAs::Waiting, 0), (refused, 1)] {
            let (replies, mut lines) = full();
            lines
                .comes(8, AskedAs::List, &[], CameAs::InHand)
                .again(8, false, became)
                .goes(4, "Ned", GoneWhy::Fit, None)
                .room(BYTES)
                .room(0)
                .comes(4, AskedAs::List, &[(5, "Nora", PAST)], STORED);
            assert_eq!(lines.followed(&replies, &[]).misses.len(), misses);
        }
    }

    /// Refused as a list's and still in hand, a reply is stored after all
    /// for one under it: that's context, and it wasn't fetched for
    /// nothing. With nothing under it stored it's a failure like any.
    #[test]
    fn a_reply_refused_from_a_list_may_be_context_for_the_next() {
        let refused = CameAs::NoRoom { essential: false };
        let (replies, mut lines) = full();
        lines.comes(1, AskedAs::List, &[], refused.clone()).comes(
            6,
            AskedAs::List,
            &[],
            CameAs::InHand,
        );
        lines.goes(2, "Mallory", PAST, Some(1));
        lines.again(1, false, STORED).again(6, false, STORED);
        let f = lines.followed(&replies, &[]);
        assert_eq!(f.misses, []);
        assert_eq!(why(&f), [(StoredAgain::Context, 1)]);
        let t = &f.traffic;
        assert_eq!((t.came, t.again, t.refused), (6, 1, 0));
        assert_eq!((t.recovery(), t.for_nothing()), ((1, BYTES), (0, 0)));

        let (replies, mut lines) = full();
        lines.comes(1, AskedAs::List, &[], refused).tick();
        lines.goes(2, "Mallory", PAST, Some(1));
        lines.again(1, false, STORED);
        let f = lines.followed(&replies, &[]);
        assert_eq!(f.misses.len(), 1);
        assert_eq!(f.traffic.for_nothing(), (1, BYTES));
    }

    /// What a member's answer keeps with the members' is all of what's
    /// above it, whichever is logged first, and past a member's reply that
    /// was taken back. Ned's two are under each other, then one Kim took
    /// back, then her answer. While it's held he holds nothing among the
    /// newcomers', so Mallory's place is his to take. Once she takes that
    /// back too he holds both again.
    #[test]
    fn what_is_above_a_members_answer_counts_with_the_members() {
        let replies = Replies::new(
            [
                reply(1, "Ned", None),
                reply(2, "Ned", Some(1)),
                reply(3, "Kim", Some(2)),
                reply(4, "Kim", Some(3)),
                reply(5, "Mallory", None),
                reply(6, "Mallory", None),
                reply(7, "Ned", None),
            ],
            [
                (id(30).to_string(), id(3).to_string(), "Kim".to_string()),
                (id(31).to_string(), id(4).to_string(), "Kim".to_string()),
            ],
        );
        let back = |lines: &mut Lines| {
            // One more of Ned's went since, room came free and was taken.
            lines.stored(7).tick();
            lines
                .goes(7, "Ned", GoneWhy::Fit, None)
                .room(BYTES)
                .room(0)
                .comes(7, AskedAs::List, &[(5, "Mallory", PAST)], STORED);
        };
        // By itself the one she took back keeps nothing.
        let mut lines = Lines::default();
        lines.room(6 * BYTES).stored(5).stored(6);
        lines.comes(30, AskedAs::Needed, &[], CameAs::Waiting);
        lines.stored(1).stored(2).stored(3);
        back(&mut lines);
        assert_eq!(lines.followed(&replies, &[]).misses.len(), 1);
        for order in [[1, 2, 3, 4], [4, 3, 2, 1], [4, 1, 2, 3], [4, 3, 1, 2]] {
            let mut lines = Lines::default();
            lines.room(6 * BYTES).stored(5).stored(6);
            lines.comes(30, AskedAs::Needed, &[], CameAs::Waiting);
            for n in order {
                lines.stored(n);
            }
            let mut later = Lines {
                at_ms: lines.at_ms,
                requests: lines.requests,
                events: lines.events.clone(),
                ..Lines::default()
            };
            back(&mut lines);
            assert_eq!(lines.followed(&replies, &[]).misses, [], "{order:?}");
            later.comes(31, AskedAs::List, &[], STORED);
            back(&mut later);
            let f = later.followed(&replies, &[]);
            assert_eq!(f.misses.len(), 1, "{order:?}");
        }
    }

    /// A page of an opened thread is a reason only if the harness says
    /// the owner opened it.
    #[test]
    fn a_look_is_a_reason_when_the_owner_looked() {
        let (replies, mut lines) = full();
        lines.comes(1, AskedAs::Thread, &[(2, "Mallory", PAST)], STORED);
        let looked = lines.followed(&replies, &[lines.at_ms + 5]);
        assert_eq!(why(&looked), [(StoredAgain::Look, 1)]);
        assert_eq!(looked.misses, []);
        assert_eq!(looked.traffic.recovery(), (1, BYTES));
        let before = lines.followed(&replies, &[lines.at_ms - 5]);
        assert_eq!(before.misses.len(), 1);
    }

    /// A run whose lines don't say how the newcomers stood to their room
    /// says nothing of a reply stored again.
    #[test]
    fn a_run_without_the_lines_says_nothing() {
        let (replies, mut lines) = full();
        lines.comes(1, AskedAs::List, &[(2, "Mallory", PAST)], STORED);
        lines
            .events
            .retain(|e| !matches!(e, StandingEvent::NewcomersRoom { .. }));
        let f = lines.followed(&replies, &[]);
        assert_eq!((f.misses.len(), f.unknown), (0, 1));
        assert_eq!(why(&f), [(StoredAgain::Unknown, 1)]);
    }

    /// A reply taken back is counted without its text, and its author
    /// holds that much less.
    #[test]
    fn a_reply_taken_back_is_counted_without_its_text() {
        let (replies, mut lines) = full();
        let at_ms = lines.tick();
        lines.events.push(StandingEvent::Came {
            request: None,
            peer: peer(),
            id: id(30),
            community: Some(community()),
            kind: Some("delete".into()),
            author: peer(),
            came_as: STORED,
            at_ms,
        });
        lines.comes(4, AskedAs::List, &[], CameAs::Had);
        let f = lines.followed(&replies, &[]);
        assert_eq!(f.traffic.again_bytes, BYTES - 40);
    }
}
