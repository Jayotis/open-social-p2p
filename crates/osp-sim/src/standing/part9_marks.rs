//! Part 9's marks, "same evidence, same answer"
//! (`docs/testing/p12-standing.md`, part 9), judged from the files a run
//! wrote: each node's day lines, its event log, and the harness's own
//! record of restarts and joins.
//!
//! **Pending and settled, as read here.** A node's view of someone is
//! pending while its row says so, or while it holds a voucher for them,
//! dated so that it would count, that its walk hasn't decided: no verdict
//! yet, or `waiting` for a voucher its basis names. It's settled otherwise.
//! What a node holds and decided is rebuilt from its log: a voucher is held
//! from the `Came` or `Woke` that stored it, or its own `VoucherSigned`,
//! and decided by the first `valid` or `refused` among its `Walked`
//! verdicts. The vouchers' own facts (subject, issuer, date, basis) are the
//! signed records', as [`Rules`] read them.
//!
//! **Same evidence** is the same membership-scope records nodes pass on,
//! at a day's end: one hash of their IDs in each node's day line. A
//! subscriber's declaration and its withdrawal aren't in it. A node keeps
//! those only from its own owner and serves them to nobody, so no two
//! subscribers' nodes hold the same of them, and they grant nothing.
//!
//! Convergence is counted by voucher, since a voucher's verdict is what a
//! view waits for: from when the node held it and every voucher its basis
//! names, back to founding, to its verdict, on the node's own time online.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use iroh::PublicKey;
use osp_node::community::{CameAs, Logged, StandingEvent};
use osp_proto::{ObjectId, community::CommunityId};

use super::{
    DayLine, Happened,
    earned::{Rules, Voucher, founding_until},
    is_member,
    part1_marks::Inputs,
};
use crate::hosting::{DAY_MS, MINUTE_MS, quantile, show};

/// The voucher kind's name, as events give it.
const VOUCHER: &str = "membership_voucher";
/// A voucher counts for 30 days from its date (ADR 0048).
const VALID_MS: i64 = 30 * DAY_MS;
/// Distinct issuers a Reader needs.
const ISSUERS: usize = 2;
/// A node holding all a view needs settles it within this much of its own
/// time online.
const SETTLE_HOURS: f64 = 24.0;
/// Failures listed under a mark, at most.
const LISTED: usize = 10;

/// A standing row as a node gives it: `level status status_ms office
/// link_pending next_change_ms`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) level: String,
    pub(super) status: String,
    pub(super) status_ms: Option<i64>,
    office: Option<String>,
    link_pending: bool,
}

/// What two settled nodes with the same records must give alike: the status
/// with its time (a member's `valid_until`, or when a lapse or a withdrawal
/// began), the office, and a member's level. A level below Reader isn't
/// compared: `subscriber` is known only on the subscriber's own node.
type View = (String, Option<i64>, Option<String>, Option<String>);

/// `Some(n)` as `{:?}` wrote it.
fn some_ms(word: &str) -> Option<i64> {
    word.strip_prefix("Some(")?.strip_suffix(')')?.parse().ok()
}

impl Row {
    pub(super) fn read(row: &str) -> Option<Self> {
        let w: Vec<&str> = row.split(' ').collect();
        if w.len() != 6 {
            return None;
        }
        Some(Self {
            level: w[0].into(),
            status: w[1].into(),
            status_ms: some_ms(w[2]),
            office: w[3]
                .strip_prefix("Some(\"")
                .and_then(|o| o.strip_suffix("\")"))
                .map(str::to_string),
            link_pending: w[4] == "true",
        })
    }

    pub(super) fn pending(&self) -> bool {
        self.status == "pending" || self.link_pending
    }

    /// Shown as no longer a member for a reason a missing record could
    /// change.
    fn gone(&self) -> bool {
        matches!(self.status.as_str(), "lapsed" | "withdrawn")
    }

    fn view(&self) -> View {
        let level = (self.status == "member").then(|| self.level.clone());
        (
            self.status.clone(),
            self.status_ms,
            self.office.clone(),
            level,
        )
    }
}

/// The view of an identity a node has no row for.
fn no_row() -> View {
    ("never".into(), None, None, None)
}

fn show_view(v: &View) -> String {
    let mut s = v.0.clone();
    if let Some(ms) = v.1 {
        let _ = write!(s, " {ms}");
    }
    if let Some(office) = &v.2 {
        let _ = write!(s, ", {office}");
    }
    if let Some(level) = &v.3 {
        let _ = write!(s, ", {level}");
    }
    s
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Valid,
    Waiting,
    Refused,
}

/// What one node did with the vouchers it took in, by its log.
#[derive(Debug, Default)]
pub(super) struct Walks {
    /// When each voucher was first stored here.
    stored: BTreeMap<ObjectId, i64>,
    /// Each voucher's verdicts here, in order.
    verdicts: BTreeMap<ObjectId, Vec<(i64, Verdict)>>,
}

impl Walks {
    pub(super) fn new(log: &[Logged]) -> Self {
        let mut w = Self::default();
        for l in log {
            w.note(&l.event);
        }
        w
    }

    /// Takes in one event of the node's log, in order.
    fn note(&mut self, event: &StandingEvent) {
        match event {
            StandingEvent::Came {
                id,
                kind,
                came_as: CameAs::Stored { .. },
                at_ms,
                ..
            }
            | StandingEvent::Woke {
                id,
                kind,
                came_as: CameAs::Stored { .. },
                at_ms,
                ..
            } if kind.as_deref() == Some(VOUCHER) => {
                self.stored.entry(*id).or_insert(*at_ms);
            }
            StandingEvent::VoucherSigned { id, at_ms, .. } => {
                self.stored.entry(*id).or_insert(*at_ms);
            }
            StandingEvent::Walked {
                verdicts, at_ms, ..
            } => {
                for (id, verdict, _) in verdicts {
                    let v = match &**verdict {
                        "valid" => Verdict::Valid,
                        "waiting" => Verdict::Waiting,
                        _ => Verdict::Refused,
                    };
                    self.verdicts.entry(*id).or_default().push((*at_ms, v));
                }
            }
            _ => {}
        }
    }

    /// The voucher's last verdict among the events taken in.
    fn last(&self, id: &ObjectId) -> Option<Verdict> {
        self.verdicts.get(id)?.last().map(|(_, v)| *v)
    }

    /// The voucher's verdict here at `t`: the last reached by then.
    fn verdict_at(&self, id: &ObjectId, t: i64) -> Option<Verdict> {
        self.verdicts
            .get(id)?
            .iter()
            .take_while(|(at, _)| *at <= t)
            .last()
            .map(|(_, v)| *v)
    }

    /// When the voucher was decided: its first `valid` or `refused`.
    fn settled_at(&self, id: &ObjectId) -> Option<i64> {
        self.verdicts
            .get(id)?
            .iter()
            .find(|(_, v)| *v != Verdict::Waiting)
            .map(|(at, _)| *at)
    }

    /// Whether the voucher is held at `t` with its walk not decided.
    fn undecided_at(&self, id: &ObjectId, t: i64) -> bool {
        self.stored.get(id).is_some_and(|at| *at <= t)
            && !matches!(
                self.verdict_at(id, t),
                Some(Verdict::Valid | Verdict::Refused)
            )
    }

    /// Whether the voucher is held, by the events taken in, with its walk
    /// not decided.
    fn undecided(&self, id: &ObjectId) -> bool {
        self.stored.contains_key(id)
            && !matches!(self.last(id), Some(Verdict::Valid | Verdict::Refused))
    }

    /// The subjects with a voucher held here at `t` that would count by
    /// its date and whose walk isn't decided: views pending, whatever their
    /// rows say.
    pub(super) fn pending_subjects(&self, rules: &Rules, t: i64) -> BTreeSet<String> {
        self.stored
            .keys()
            .filter(|id| self.undecided_at(id, t))
            .filter_map(|id| rules.vouchers.get(id))
            .filter(|v| counts_at(v, t))
            .map(|v| v.subject.to_string())
            .collect()
    }
}

/// Whether `v` would count at `t` by its date: `published ≤ t < published
/// + 30 days`.
fn counts_at(v: &Voucher, t: i64) -> bool {
    v.published_ms <= t && t < v.published_ms + VALID_MS
}

/// Each community's vouchers for each subject, in order of date.
type BySubject<'a> = BTreeMap<(CommunityId, PublicKey), Vec<&'a Voucher>>;

fn by_subject(rules: &Rules) -> BySubject<'_> {
    let mut m: BySubject = BTreeMap::new();
    for v in rules.vouchers.values() {
        m.entry((v.community, v.subject)).or_default().push(v);
    }
    for list in m.values_mut() {
        list.sort_by_key(|v| (v.published_ms, v.id));
    }
    m
}

/// The vouchers for `who` in `c`, in order of date.
fn vouchers_of<'a, 'b>(
    subjects: &'b BySubject<'a>,
    c: &CommunityId,
    who: &PublicKey,
) -> &'b [&'a Voucher] {
    subjects.get(&(*c, *who)).map_or(&[][..], Vec::as_slice)
}

/// The harness's restarts: node, when, whether a round was cut, whether a
/// walk was left open.
#[derive(Debug, Default)]
struct Restarts(Vec<(usize, i64, bool, bool)>);

impl Restarts {
    fn new(x: &Inputs) -> Self {
        let mut all = Vec::new();
        for h in x.harness {
            if let Happened::Restarted {
                node,
                cut_round,
                walk_open,
                at_ms,
            } = h
                && let Some(n) = x.nodes.iter().position(|i| i.name == *node)
            {
                all.push((n, *at_ms, *cut_round, *walk_open));
            }
        }
        Self(all)
    }

    /// Whether `node` restarted from `from` to `to`, both included.
    fn within(&self, node: usize, from: i64, to: i64) -> bool {
        self.0
            .iter()
            .any(|(n, at, ..)| *n == node && from <= *at && *at <= to)
    }
}

/// A difference between settled nodes holding the same evidence.
#[derive(Debug)]
struct Difference {
    day: i64,
    community: &'static str,
    identity: String,
    views: Vec<(View, Vec<usize>)>,
}

#[derive(Debug, Default)]
struct SameView {
    /// Pairs of settled views of one identity compared.
    compared: usize,
    /// Views left out as pending.
    pending: usize,
    /// Rows that couldn't be read.
    unread: usize,
    differences: Vec<Difference>,
    /// Each node and day that took part in a comparison.
    took_part: BTreeSet<(usize, i64)>,
    /// Nodes online at a day's end, over the days.
    online: usize,
    /// Of those, the ones no other node of the community held the same
    /// evidence as: compared with nobody.
    alone: usize,
}

fn same_view(x: &Inputs, walks: &[Walks]) -> SameView {
    let mut s = SameView::default();
    for name in x.communities {
        let nodes = x.of(name);
        for day in 0..x.meta.days {
            let lines: Vec<(usize, &DayLine)> = nodes
                .iter()
                .filter_map(|&n| {
                    let line = x
                        .days
                        .get(&x.nodes[n].name)?
                        .iter()
                        .find(|l| l.day == day)?;
                    line.online.then_some((n, line))
                })
                .collect();
            s.day(day, name, &lines, |n, t| {
                walks[n].pending_subjects(x.rules, t)
            });
        }
    }
    s
}

impl SameView {
    /// One community's day's end: its nodes online, each with its line,
    /// put together by the evidence they hold, and each such group's
    /// settled views of each identity compared. `waiting(node, t)` is whom
    /// the node holds an undecided voucher for at `t`.
    fn day(
        &mut self,
        day: i64,
        community: &'static str,
        lines: &[(usize, &DayLine)],
        waiting: impl Fn(usize, i64) -> BTreeSet<String>,
    ) {
        let mut groups: BTreeMap<&str, Vec<(usize, &DayLine)>> = BTreeMap::new();
        for &(n, line) in lines {
            groups
                .entry(line.shared_hash.as_str())
                .or_default()
                .push((n, line));
        }
        for group in groups.into_values() {
            self.online += group.len();
            if group.len() < 2 {
                self.alone += 1;
                continue;
            }
            let waiting: Vec<BTreeSet<String>> = group
                .iter()
                .map(|(n, line)| waiting(*n, line.at_ms))
                .collect();
            let identities: BTreeSet<&String> =
                group.iter().flat_map(|(_, l)| l.standing.keys()).collect();
            for id in identities {
                let mut views: BTreeMap<View, Vec<usize>> = BTreeMap::new();
                for (k, (n, line)) in group.iter().enumerate() {
                    let view = match line.standing.get(id) {
                        None => no_row(),
                        Some(text) => match Row::read(text) {
                            None => {
                                self.unread += 1;
                                continue;
                            }
                            Some(row) if row.pending() => {
                                self.pending += 1;
                                continue;
                            }
                            Some(row) => row.view(),
                        },
                    };
                    if waiting[k].contains(id) {
                        self.pending += 1;
                        continue;
                    }
                    views.entry(view).or_default().push(*n);
                }
                let settled: usize = views.values().map(Vec::len).sum();
                if settled < 2 {
                    continue;
                }
                self.compared += settled * (settled - 1) / 2;
                for &n in views.values().flatten() {
                    self.took_part.insert((n, day));
                }
                if views.len() > 1 {
                    self.differences.push(Difference {
                        day,
                        community,
                        identity: id.clone(),
                        views: views.into_iter().collect(),
                    });
                }
            }
        }
    }
}

/// A row that gave what the node couldn't establish, or took it away for
/// a record still missing.
#[derive(Debug)]
struct Grant {
    node: usize,
    at_ms: i64,
    identity: String,
    what: String,
}

#[derive(Debug, Default)]
struct Grants {
    /// Rows that turned to a member's.
    members: usize,
    /// Rows that turned to lapsed or withdrawn.
    gone: usize,
    /// Rows lapsed or withdrawn at a day's end.
    day_ends: usize,
    /// Every row checked: its node and when.
    checked: Vec<(usize, i64)>,
    failures: Vec<Grant>,
}

/// The vouchers for one subject a node holds undecided at a moment, as
/// `undecided` tells: the first that would count by its date, if any.
fn waits_on<'a>(
    theirs: &[&'a Voucher],
    t: i64,
    undecided: impl Fn(&ObjectId) -> bool,
) -> Option<&'a Voucher> {
    theirs
        .iter()
        .copied()
        .find(|v| counts_at(v, t) && undecided(&v.id))
}

fn grants(x: &Inputs, walks: &[Walks]) -> Grants {
    let subjects = by_subject(x.rules);
    let mut g = Grants::default();
    // Each row as it changed, against what the node had decided by then.
    for (n, log) in x.events.iter().enumerate() {
        let mut now = Walks::default();
        for l in log {
            now.note(&l.event);
            let StandingEvent::StandingChanged {
                community,
                identity,
                after: Some(after),
                at_ms,
                ..
            } = &l.event
            else {
                continue;
            };
            let (Some(row), Ok(who)) = (Row::read(after), identity.parse::<PublicKey>()) else {
                continue;
            };
            let theirs = vouchers_of(&subjects, community, &who);
            if is_member(after) {
                g.members += 1;
                g.checked.push((n, *at_ms));
                let founding = x
                    .rules
                    .founding(community, &who)
                    .is_some_and(|(from, until)| from <= *at_ms && *at_ms < until);
                let issuers: BTreeSet<PublicKey> = theirs
                    .iter()
                    .filter(|v| {
                        v.issuer != v.subject
                            && counts_at(v, *at_ms)
                            && now.last(&v.id) == Some(Verdict::Valid)
                    })
                    .map(|v| v.issuer)
                    .collect();
                if !founding && issuers.len() < ISSUERS {
                    g.failures.push(Grant {
                        node: n,
                        at_ms: *at_ms,
                        identity: identity.clone(),
                        what: format!(
                            "a member's row with no founding standing then and vouchers found valid from {} issuers",
                            issuers.len()
                        ),
                    });
                }
            } else if row.gone() {
                g.gone += 1;
                g.checked.push((n, *at_ms));
                if let Some(v) = waits_on(theirs, *at_ms, |id| now.undecided(id)) {
                    g.failures.push(Grant {
                        node: n,
                        at_ms: *at_ms,
                        identity: identity.clone(),
                        what: format!(
                            "turned to {} while a voucher from {} wasn't decided",
                            row.status,
                            x.world.name_of(&v.issuer.to_string())
                        ),
                    });
                }
            }
        }
    }
    // Each day's end: a row left lapsed or withdrawn while a voucher waits.
    for (n, node) in x.nodes.iter().enumerate() {
        let Some(c) = x.community(&node.community) else {
            continue;
        };
        for line in x.days.get(&node.name).into_iter().flatten() {
            for (identity, text) in &line.standing {
                let (Some(row), Ok(who)) = (Row::read(text), identity.parse::<PublicKey>()) else {
                    continue;
                };
                if !row.gone() {
                    continue;
                }
                g.day_ends += 1;
                g.checked.push((n, line.at_ms));
                let t = line.at_ms;
                let theirs = vouchers_of(&subjects, &c, &who);
                if let Some(v) = waits_on(theirs, t, |id| walks[n].undecided_at(id, t)) {
                    g.failures.push(Grant {
                        node: n,
                        at_ms: t,
                        identity: identity.clone(),
                        what: format!(
                            "{} at the end of day {} while a voucher from {} wasn't decided",
                            row.status,
                            line.day,
                            x.world.name_of(&v.issuer.to_string())
                        ),
                    });
                }
            }
        }
    }
    g
}

/// One voucher at one node: from when the node held all its verdict needs,
/// to its verdict (or to when it stopped mattering, undecided).
#[derive(Debug)]
struct Settle {
    node: usize,
    voucher: ObjectId,
    from_ms: i64,
    to_ms: i64,
    /// The node's time online between them.
    hours: f64,
    decided: bool,
}

impl Settle {
    fn late(&self) -> bool {
        self.hours > SETTLE_HOURS
    }
}

#[derive(Debug, Default)]
struct Convergence {
    /// Vouchers decided, and those undecided past the allowance.
    settles: Vec<Settle>,
    /// Undecided, with all they need held, within the allowance.
    not_due: usize,
    /// Undecided, with a voucher their basis names never held here.
    incomplete: usize,
    /// Held, but signed by no node of the run.
    unknown: usize,
}

/// For voucher `id` at one node: the latest arrival among it and every
/// voucher its basis names, back to founding, of those held here; and
/// whether all of them were held.
fn complete_from(
    id: &ObjectId,
    w: &Walks,
    rules: &Rules,
    memo: &mut BTreeMap<ObjectId, (i64, bool)>,
) -> (i64, bool) {
    if let Some(known) = memo.get(id) {
        return *known;
    }
    let Some(&at) = w.stored.get(id) else {
        return (i64::MIN, false);
    };
    let mut out = (at, true);
    // A basis names strictly earlier vouchers, so this can't come round;
    // noted first against a record that breaks the rule.
    memo.insert(*id, out);
    match rules.vouchers.get(id) {
        None => out.1 = false,
        Some(v) => {
            for named in v.basis.vouchers() {
                let (t, all) = complete_from(named, w, rules, memo);
                out.0 = out.0.max(t);
                out.1 &= all;
            }
        }
    }
    memo.insert(*id, out);
    out
}

fn convergence(x: &Inputs, walks: &[Walks]) -> Convergence {
    let end = x.world.end_ms();
    let mut c = Convergence::default();
    for (n, w) in walks.iter().enumerate() {
        let mut memo = BTreeMap::new();
        for id in w.stored.keys() {
            let Some(v) = x.rules.vouchers.get(id) else {
                c.unknown += 1;
                continue;
            };
            let (from, complete) = complete_from(id, w, x.rules, &mut memo);
            match w.settled_at(id) {
                Some(at) => c.settles.push(Settle {
                    node: n,
                    voucher: *id,
                    from_ms: from,
                    to_ms: at,
                    hours: x.world.online_hours(n, from, at),
                    decided: true,
                }),
                None if !complete => c.incomplete += 1,
                None => {
                    // Undecided: it matters until its date no longer
                    // counts, or the run's end.
                    let until = end.min(v.published_ms + VALID_MS);
                    let hours = x.world.online_hours(n, from, until);
                    if hours > SETTLE_HOURS {
                        c.settles.push(Settle {
                            node: n,
                            voucher: *id,
                            from_ms: from,
                            to_ms: until,
                            hours,
                            decided: false,
                        });
                    } else {
                        c.not_due += 1;
                    }
                }
            }
        }
    }
    c
}

/// The late joiners: nodes that aren't founders' and joined on the late
/// joiner's day.
fn late_joiners(x: &Inputs) -> Vec<usize> {
    let Some(day) = x.meta.late_joiner_day else {
        return Vec::new();
    };
    (0..x.nodes.len())
        .filter(|&n| {
            let at = x.nodes[n].joined_ms;
            !x.nodes[n].founder && x.day_at(day) <= at && at < x.day_at(day + 1)
        })
        .collect()
}

/// A late joiner's catching up, by its own log: the vouchers dated before
/// it joined that its walk decided, the batches of walking up to the last
/// of them, the minutes from joining to each verdict, sorted, and those it
/// held undecided at the end.
#[derive(Debug, Default, PartialEq)]
struct CatchUp {
    walked: usize,
    batches: usize,
    minutes: Vec<f64>,
    undecided: usize,
}

fn catch_up(log: &[Logged], rules: &Rules, joined_ms: i64) -> CatchUp {
    let w = Walks::new(log);
    let before = |id: &ObjectId| {
        rules
            .vouchers
            .get(id)
            .is_some_and(|v| v.published_ms < joined_ms)
    };
    let mut c = CatchUp::default();
    let mut last = joined_ms;
    for id in w.stored.keys().filter(|id| before(id)) {
        match w.settled_at(id) {
            Some(at) => {
                c.walked += 1;
                c.minutes
                    .push((at - joined_ms).max(0) as f64 / MINUTE_MS as f64);
                last = last.max(at);
            }
            None => c.undecided += 1,
        }
    }
    c.minutes.sort_by(f64::total_cmp);
    c.batches = log
        .iter()
        .filter(|l| {
            matches!(&l.event, StandingEvent::Walked { at_ms, .. }
                if joined_ms <= *at_ms && *at_ms <= last)
        })
        .count();
    c
}

#[derive(Debug, Default)]
struct Stagger {
    /// A node's first member row for a founding member, read before any
    /// voucher for them was signed: its `valid_until` is founding's end.
    readings: usize,
    /// Founding members a node gave no such row.
    not_read: usize,
    differences: Vec<String>,
    /// Each community's days founding standing ends, sorted.
    ends: Vec<(&'static str, Vec<f64>)>,
}

fn stagger(x: &Inputs) -> Stagger {
    let subjects = by_subject(x.rules);
    let mut s = Stagger::default();
    for name in x.communities {
        let Some(c) = x.community(name) else { continue };
        let Some(f) = x.rules.foundings.get(&c) else {
            continue;
        };
        let expected: BTreeMap<PublicKey, i64> = f
            .members
            .iter()
            .map(|m| (*m, founding_until(&c, m, f.activation_ms)))
            .collect();
        let mut ends: Vec<f64> = expected.values().map(|u| x.day_of(*u)).collect();
        ends.sort_by(f64::total_cmp);
        s.ends.push((*name, ends));
        for n in x.of(name) {
            // The node's first member row for each founding member.
            let mut first: BTreeMap<PublicKey, (i64, Row)> = BTreeMap::new();
            for l in &x.events[n] {
                let StandingEvent::StandingChanged {
                    community,
                    identity,
                    after: Some(after),
                    at_ms,
                    ..
                } = &l.event
                else {
                    continue;
                };
                if *community != c || !is_member(after) {
                    continue;
                }
                let (Some(row), Ok(who)) = (Row::read(after), identity.parse::<PublicKey>()) else {
                    continue;
                };
                if expected.contains_key(&who) {
                    first.entry(who).or_insert((*at_ms, row));
                }
            }
            for (who, until) in &expected {
                let vouched_by = |t: i64| {
                    subjects
                        .get(&(c, *who))
                        .is_some_and(|vs| vs.iter().any(|v| v.published_ms <= t))
                };
                match first.get(who) {
                    Some((at, row)) if *at < *until && !vouched_by(*at) => {
                        s.readings += 1;
                        if row.status_ms != Some(*until) {
                            s.differences.push(format!(
                                "{} gives {} founding standing until {:?}, not {until}",
                                x.nodes[n].name,
                                x.world.name_of(&who.to_string()),
                                row.status_ms
                            ));
                        }
                    }
                    _ => s.not_read += 1,
                }
            }
        }
    }
    s
}

/// A mark's state: inconclusive with nothing to judge it on, else as any
/// integrity mark.
fn state(x: &Inputs, applied: usize, failed: usize) -> String {
    if applied == 0 && failed == 0 {
        "inconclusive: nothing to judge it on".into()
    } else {
        x.integrity(failed)
    }
}

/// The same three marks over part of the run: what each was read on, and
/// its failures.
#[derive(Debug, Default)]
struct Three {
    compared: usize,
    differences: usize,
    rows: usize,
    grants: usize,
    settles: usize,
    late: usize,
}

impl Three {
    /// The three marks' results, each kept where its test holds: of a
    /// node and day compared, of a row's node and time, of a voucher's
    /// wait.
    fn of(
        same: &SameView,
        given: &Grants,
        conv: &Convergence,
        node_day: impl Fn(usize, i64) -> bool,
        row: impl Fn(usize, i64) -> bool,
        settle: impl Fn(&Settle) -> bool,
    ) -> Self {
        Self {
            compared: same
                .took_part
                .iter()
                .filter(|(n, d)| node_day(*n, *d))
                .count(),
            differences: same
                .differences
                .iter()
                .filter(|d| {
                    d.views
                        .iter()
                        .flat_map(|(_, ns)| ns)
                        .any(|n| node_day(*n, d.day))
                })
                .count(),
            rows: given.checked.iter().filter(|(n, t)| row(*n, *t)).count(),
            grants: given
                .failures
                .iter()
                .filter(|f| row(f.node, f.at_ms))
                .count(),
            settles: conv.settles.iter().filter(|s| settle(s)).count(),
            late: conv
                .settles
                .iter()
                .filter(|s| s.late() && settle(s))
                .count(),
        }
    }

    fn applied(&self) -> usize {
        self.compared + self.rows + self.settles
    }

    fn failed(&self) -> usize {
        self.differences + self.grants + self.late
    }

    fn read_on(&self) -> String {
        format!(
            "{} node-days compared, {} rows, {} vouchers",
            self.compared, self.rows, self.settles
        )
    }

    fn failures(&self) -> String {
        format!(
            "{} differences, {} rows, {} vouchers",
            self.differences, self.grants, self.late
        )
    }
}

/// Part 9's section of the report.
pub fn same_answer(out: &mut String, x: &Inputs) {
    let walks: Vec<Walks> = x
        .events
        .iter()
        .map(|log| Walks::new(log.as_slice()))
        .collect();
    let restarts = Restarts::new(x);
    let late = late_joiners(x);
    let same = same_view(x, &walks);
    let given = grants(x, &walks);
    let conv = convergence(x, &walks);
    let founding = stagger(x);
    let day_of = |t: i64| (t - x.meta.t0_ms).div_euclid(DAY_MS);

    let _ = writeln!(
        out,
        "## Same evidence, same answer (part 9), judged by the harness\n"
    );
    let _ = writeln!(
        out,
        "A node's view of someone is **pending** while its row says so, or while it holds a voucher for them, dated so that it would count, that its walk hasn't decided; **settled** otherwise. Two nodes hold the **same evidence** when the membership-scope records nodes pass on are the same at both at a day's end; a subscriber's own declaration isn't one of them, since it stays on its node and grants nothing. What each node held and decided is rebuilt from its own log, and the vouchers' facts are the signed records'.\n"
    );

    // What happened.
    let planned = x.meta.restarts_a_day as i64 * x.meta.days;
    let cut = restarts.0.iter().filter(|r| r.2).count();
    let walking = restarts.0.iter().filter(|r| r.3).count();
    let _ = writeln!(
        out,
        "**What happened:** {} restarts of {planned} planned; {cut} cut a round of the node's short, and {walking} fell with the node's last batch of walking vouchers leaving more to walk. A restart here is the node stopped in order and started again from its home; a process killed with no shutdown isn't simulated.",
        restarts.0.len()
    );
    if late.is_empty() {
        let _ = writeln!(
            out,
            "No late joiner: {}.\n",
            match x.meta.late_joiner_day {
                Some(d) if d >= x.meta.days => format!("the run ended before day {d}"),
                Some(d) => format!("none joined on day {d}"),
                None => "none was planned".into(),
            }
        );
    } else {
        let names: Vec<String> = late
            .iter()
            .map(|&n| {
                format!(
                    "{} (day {:.2})",
                    x.nodes[n].name,
                    x.day_of(x.nodes[n].joined_ms)
                )
            })
            .collect();
        let _ = writeln!(out, "Late joiners: {}.\n", names.join(", "));
    }

    // The three marks over the whole run, then over the restarts and the
    // late joiners.
    let mut times: Vec<f64> = conv
        .settles
        .iter()
        .filter(|s| s.decided)
        .map(|s| s.hours * 60.0)
        .collect();
    times.sort_by(f64::total_cmp);
    let late_settles: Vec<&Settle> = conv.settles.iter().filter(|s| s.late()).collect();
    // A restart counts against a comparison at the end of its day, a row
    // in the day after it, and a voucher whose wait it fell in.
    let restarted = Three::of(
        &same,
        &given,
        &conv,
        |n, d| restarts.within(n, x.day_at(d), x.day_at(d + 1) - 1),
        |n, t| restarts.within(n, t - DAY_MS, t),
        |s| restarts.within(s.node, s.from_ms, s.to_ms),
    );
    let joined_late = Three::of(
        &same,
        &given,
        &conv,
        |n, _| late.contains(&n),
        |n, _| late.contains(&n),
        |s| late.contains(&s.node),
    );

    let _ = writeln!(out, "| Case | Read on | Failures | Mark |");
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    let _ = writeln!(
        out,
        "| Same view (settled) | {} pairs of settled views of one identity, at nodes with the same evidence at a day's end; {} views pending, left out; of {} nodes online at a day's end, {} held evidence no other did{} | {} differences | {} |",
        same.compared,
        same.pending,
        same.online,
        same.alone,
        if same.unread > 0 {
            format!("; {} rows couldn't be read", same.unread)
        } else {
            String::new()
        },
        same.differences.len(),
        if same.unread > 0 && same.differences.is_empty() {
            "inconclusive: rows that couldn't be read".to_string()
        } else {
            state(x, same.compared, same.differences.len())
        }
    );
    let _ = writeln!(
        out,
        "| Pending grants nothing | {} rows that turned to a member's, {} that turned to lapsed or withdrawn, {} lapsed or withdrawn at a day's end | {} | {} |",
        given.members,
        given.gone,
        given.day_ends,
        given.failures.len(),
        state(x, given.checked.len(), given.failures.len())
    );
    let _ = writeln!(
        out,
        "| Convergence | {} vouchers decided at a node holding all their verdict needs: minutes of its own time online, median {}, 90th percentile {}, most {}. {} more undecided within the allowance, {} waiting for a voucher never held there | {} past 24 hours | {} |",
        times.len(),
        show(quantile(&times, 0.5)),
        show(quantile(&times, 0.9)),
        show(times.last().copied()),
        conv.not_due,
        conv.incomplete,
        late_settles.len(),
        state(x, conv.settles.len(), late_settles.len())
    );
    let restarts_mark = if restarts.0.is_empty() {
        "inconclusive: no node restarted".to_string()
    } else if cut == 0 && restarted.failed() == 0 {
        "inconclusive: no restart cut a round".to_string()
    } else {
        state(x, restarted.applied(), restarted.failed())
    };
    let _ = writeln!(
        out,
        "| Restarts: the same three | {} | {} | {restarts_mark} |",
        restarted.read_on(),
        restarted.failures()
    );
    let late_mark = if late.is_empty() {
        "inconclusive: no late joiner".to_string()
    } else {
        state(x, joined_late.applied(), joined_late.failed())
    };
    let _ = writeln!(
        out,
        "| A late joiner: the same three | {} | {} | {late_mark} |",
        joined_late.read_on(),
        joined_late.failures()
    );
    let _ = writeln!(
        out,
        "| Founding's stagger | {} first rows for a founding member, read before any voucher for them was signed; {} not read | {} differences | {} |\n",
        founding.readings,
        founding.not_read,
        founding.differences.len(),
        state(x, founding.readings, founding.differences.len())
    );
    if !restarts.0.is_empty() && walking == 0 {
        let _ = writeln!(
            out,
            "No restart fell with a walk left open, so a restart mid-walk is **inconclusive** here: a batch walks 256 vouchers, and no node had more than that waiting when the harness looked.\n"
        );
    }
    if conv.unknown > 0 {
        let _ = writeln!(
            out,
            "{} vouchers held were signed by no node of the run, and aren't judged.\n",
            conv.unknown
        );
    }

    // The failures, each named.
    if !same.differences.is_empty() {
        let _ = writeln!(out, "Views that differ:\n");
        for d in same.differences.iter().take(LISTED) {
            let views: Vec<String> = d
                .views
                .iter()
                .map(|(v, ns)| {
                    let names: Vec<&str> = ns.iter().map(|&n| x.nodes[n].name.as_str()).collect();
                    format!("{} at {}", show_view(v), names.join(", "))
                })
                .collect();
            let _ = writeln!(
                out,
                "- Day {}, {}, {}: {}",
                d.day,
                d.community,
                x.world.name_of(&d.identity),
                views.join("; ")
            );
        }
        if same.differences.len() > LISTED {
            let _ = writeln!(out, "- and {} more", same.differences.len() - LISTED);
        }
        out.push('\n');
    }
    if !given.failures.is_empty() {
        let _ = writeln!(out, "Rows a pending view shouldn't give:\n");
        for f in given.failures.iter().take(LISTED) {
            let _ = writeln!(
                out,
                "- {} on day {}, of {}: {}",
                x.nodes[f.node].name,
                day_of(f.at_ms),
                x.world.name_of(&f.identity),
                f.what
            );
        }
        if given.failures.len() > LISTED {
            let _ = writeln!(out, "- and {} more", given.failures.len() - LISTED);
        }
        out.push('\n');
    }
    if !late_settles.is_empty() {
        let _ = writeln!(out, "Vouchers past the allowance:\n");
        for s in late_settles.iter().take(LISTED) {
            let id: String = s.voucher.to_string().chars().take(10).collect();
            let _ = writeln!(
                out,
                "- {}: voucher {id}, all it needs held from day {}, {} after {:.1} hours online",
                x.nodes[s.node].name,
                day_of(s.from_ms),
                if s.decided {
                    "decided"
                } else {
                    "still undecided"
                },
                s.hours
            );
        }
        if late_settles.len() > LISTED {
            let _ = writeln!(out, "- and {} more", late_settles.len() - LISTED);
        }
        out.push('\n');
    }
    for d in founding.differences.iter().take(LISTED) {
        let _ = writeln!(out, "- {d}");
    }

    // Reported.
    for &n in &late {
        let node = &x.nodes[n];
        let c = catch_up(&x.events[n], x.rules, node.joined_ms);
        let _ = writeln!(
            out,
            "**{} catching up (reported):** {} vouchers dated before it joined walked to a verdict, in {} batches; minutes from joining to a verdict, median {}, most {}; {} of them undecided at the end.",
            node.name,
            c.walked,
            c.batches,
            show(quantile(&c.minutes, 0.5)),
            show(c.minutes.last().copied()),
            c.undecided
        );
    }
    for (name, ends) in &founding.ends {
        let days: Vec<String> = ends.iter().map(|d| format!("{d:.0}")).collect();
        let _ = writeln!(
            out,
            "**{name}, the days founding standing ends (reported):** {}.",
            days.join(", ")
        );
    }
}

#[cfg(test)]
mod tests {
    use osp_proto::{
        Payload, SignedObject,
        community::{CommunityBody, CommunityRecord, FixtureFounding},
        standing::{IssuerBasis, MembershipVoucher, POLICY},
    };

    use super::*;
    use crate::standing::NodeInfo;

    const T0: i64 = 20_000 * DAY_MS;
    const HOUR: i64 = 60 * MINUTE_MS;

    fn key(byte: u8) -> osp_proto::SecretKey {
        osp_proto::SecretKey::from_bytes(&[byte; 32])
    }

    fn sign(by: u8, at: i64, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
        let k = key(by);
        let record = CommunityRecord {
            actor: k.public(),
            published: osp_proto::rfc3339_from_ms(at as u64),
            community,
            body,
        };
        SignedObject::sign(&k, &Payload::Community(record)).unwrap()
    }

    /// Founders 1, 2 and 3.
    fn founding() -> SignedObject {
        sign(
            1,
            T0,
            None,
            CommunityBody::FixtureFounding(FixtureFounding {
                name: "Gardeners".into(),
                members: [1, 2, 3].map(|b| key(b).public()).to_vec(),
                founders: Vec::new(),
                writers: Vec::new(),
                restricted: Vec::new(),
                rules: String::new(),
            }),
        )
    }

    fn voucher(c: CommunityId, by: u8, subject: u8, at: i64, basis: IssuerBasis) -> SignedObject {
        sign(
            by,
            at,
            Some(c),
            CommunityBody::MembershipVoucher(MembershipVoucher {
                subject: key(subject).public(),
                renews: None,
                issuer_basis: basis,
                policy: POLICY,
            }),
        )
    }

    fn nodes() -> Vec<NodeInfo> {
        (1..=4)
            .map(|b| NodeInfo {
                name: format!("n{b}"),
                community: "Gardeners".into(),
                identity: key(b).public().to_string(),
                media: key(b + 100).public().to_string(),
                founder: b <= 3,
                joined_ms: T0,
                unbound: false,
                household: Vec::new(),
            })
            .collect()
    }

    /// The rules over `signed`, each voucher logged by its signer's node.
    fn rules(signed: &[(u8, &SignedObject)]) -> (Rules, CommunityId) {
        let f = founding();
        let c = CommunityId::of_founding(f.id());
        let harness = vec![Happened::Founded {
            community: "Gardeners".into(),
            id: c.to_string(),
            by: "n1".into(),
            founders: Vec::new(),
            record: Some(f),
            at_ms: T0,
        }];
        let mut events = vec![Vec::new(); 4];
        for (by, obj) in signed {
            let Ok(Payload::Community(rec)) = obj.verify() else {
                panic!()
            };
            let CommunityBody::MembershipVoucher(v) = rec.body else {
                panic!()
            };
            let log: &mut Vec<Logged> = &mut events[usize::from(*by) - 1];
            log.push(Logged {
                seq: log.len() as u64,
                event: StandingEvent::Evidence {
                    id: obj.id(),
                    object: (*obj).clone(),
                },
            });
            log.push(Logged {
                seq: log.len() as u64,
                event: StandingEvent::VoucherSigned {
                    community: c,
                    id: obj.id(),
                    subject: v.subject,
                    renews: None,
                    issuer_basis: v.issuer_basis,
                    at_ms: 0,
                },
            });
        }
        let r = Rules::new(&nodes(), &harness, &events);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        (r, c)
    }

    /// A voucher come from a peer and stored, as a node logs it.
    fn came(c: CommunityId, v: &SignedObject, at: i64) -> StandingEvent {
        StandingEvent::Came {
            request: None,
            peer: key(200).public(),
            id: v.id(),
            community: Some(c),
            kind: Some(VOUCHER.into()),
            author: key(1).public(),
            came_as: CameAs::Stored { woke: 0 },
            at_ms: at,
        }
    }

    /// One batch of walking, as a node logs it.
    fn walked(
        c: CommunityId,
        verdicts: &[(&SignedObject, &'static str)],
        at: i64,
    ) -> StandingEvent {
        StandingEvent::Walked {
            community: c,
            verdicts: verdicts
                .iter()
                .map(|(v, verdict)| (v.id(), (*verdict).into(), None))
                .collect(),
            more: false,
            took_ms: 0,
            at_ms: at,
        }
    }

    fn log(events: Vec<StandingEvent>) -> Vec<Logged> {
        events
            .into_iter()
            .enumerate()
            .map(|(seq, event)| Logged {
                seq: seq as u64,
                event,
            })
            .collect()
    }

    #[test]
    fn a_row_is_read_as_the_node_writes_it() {
        let member =
            Row::read("founder member Some(1728000000000) Some(\"founder\") false None").unwrap();
        assert_eq!(
            member.view(),
            (
                "member".to_string(),
                Some(1_728_000_000_000),
                Some("founder".to_string()),
                Some("founder".to_string())
            )
        );
        assert!(!member.pending() && !member.gone());
        // Below Reader, the level isn't part of the view: the subscriber's
        // own node says `subscriber` where another says `visitor`.
        let own = Row::read("subscriber lapsed Some(5) None false None").unwrap();
        let others = Row::read("visitor lapsed Some(5) None false None").unwrap();
        assert_eq!(own.view(), others.view());
        assert!(own.gone());
        assert!(
            Row::read("visitor pending None None false Some(7)")
                .unwrap()
                .pending()
        );
        assert!(
            Row::read("reader member Some(9) None true None")
                .unwrap()
                .pending(),
            "a link still waited for"
        );
        assert_eq!(
            Row::read("visitor never None None false None")
                .unwrap()
                .view(),
            no_row()
        );
        assert_eq!(Row::read("reader member"), None);
    }

    /// A node's day line: the evidence it holds and its rows.
    fn line(evidence: &str, rows: &[(&str, &str)]) -> DayLine {
        DayLine {
            online: true,
            at_ms: T0 + DAY_MS,
            shared_hash: evidence.into(),
            standing: rows
                .iter()
                .map(|(who, row)| ((*who).to_string(), (*row).to_string()))
                .collect(),
            ..DayLine::default()
        }
    }

    #[test]
    fn views_are_compared_among_nodes_holding_the_same_evidence() {
        let member = "reader member Some(100) None false None";
        let later = "reader member Some(200) None false None";
        let pending = "subscriber pending None None false None";
        let nobody = |_: usize, _: i64| BTreeSet::<String>::new();

        // Kim and Bob hold the same evidence and agree on both people; Jo
        // holds other evidence, so her different view isn't a difference.
        let kim = line("e1", &[("ann", member), ("ben", member)]);
        let bob = line("e1", &[("ann", member), ("ben", member)]);
        let jo = line("e2", &[("ann", later)]);
        let mut s = SameView::default();
        s.day(0, "Gardeners", &[(0, &kim), (1, &bob), (2, &jo)], nobody);
        assert_eq!((s.compared, s.differences.len()), (2, 0));
        assert_eq!((s.online, s.alone, s.pending), (3, 1, 0));
        assert_eq!(s.took_part, BTreeSet::from([(0, 0), (1, 0)]));

        // The same evidence and another answer is a difference: a later
        // end at Bob, and a row Bob lacks.
        let bob = line("e1", &[("ann", later)]);
        let mut s = SameView::default();
        s.day(3, "Gardeners", &[(0, &kim), (1, &bob)], nobody);
        assert_eq!(s.compared, 2);
        let differ: Vec<&str> = s.differences.iter().map(|d| d.identity.as_str()).collect();
        assert_eq!(differ, ["ann", "ben"]);
        assert_eq!(s.differences[0].day, 3);

        // A view pending isn't compared, by its row or by a voucher the
        // node's walk hasn't decided.
        let bob = line("e1", &[("ann", pending), ("ben", later)]);
        let mut s = SameView::default();
        s.day(0, "Gardeners", &[(0, &kim), (1, &bob)], |n, _| {
            if n == 0 {
                BTreeSet::from(["ben".to_string()])
            } else {
                BTreeSet::new()
            }
        });
        assert_eq!((s.compared, s.pending, s.differences.len()), (0, 2, 0));
        assert!(s.took_part.is_empty());
    }

    #[test]
    fn a_voucher_is_pending_from_its_arrival_to_its_verdict() {
        let c0 = CommunityId::of_founding(founding().id());
        let a = voucher(c0, 1, 4, T0 + DAY_MS, IssuerBasis::Founding);
        let b = voucher(c0, 2, 4, T0 + DAY_MS, IssuerBasis::Founding);
        let (r, c) = rules(&[(1, &a), (2, &b)]);
        let kim = key(4).public().to_string();
        let at = T0 + 2 * DAY_MS;
        let w = Walks::new(&log(vec![
            came(c, &a, at),
            came(c, &b, at),
            walked(c, &[(&a, "valid"), (&b, "waiting")], at + HOUR),
            walked(c, &[(&b, "valid")], at + 3 * HOUR),
        ]));
        assert!(w.pending_subjects(&r, at - 1).is_empty(), "not held yet");
        assert_eq!(w.pending_subjects(&r, at), BTreeSet::from([kim.clone()]));
        assert_eq!(
            w.pending_subjects(&r, at + HOUR),
            BTreeSet::from([kim]),
            "one of the two still waits"
        );
        assert!(w.pending_subjects(&r, at + 3 * HOUR).is_empty());
        assert_eq!(w.settled_at(&a.id()), Some(at + HOUR));
        assert_eq!(w.settled_at(&b.id()), Some(at + 3 * HOUR));
        // Undecided for good, it stops making the view pending once its
        // date no longer counts.
        let never = Walks::new(&log(vec![came(c, &a, at)]));
        assert_eq!(never.pending_subjects(&r, T0 + 30 * DAY_MS).len(), 1);
        assert!(never.pending_subjects(&r, T0 + 31 * DAY_MS).is_empty());
    }

    #[test]
    fn a_voucher_is_complete_from_the_last_arrival_its_basis_reaches() {
        let c0 = CommunityId::of_founding(founding().id());
        // Kim (4) is vouched for by founders 1 and 2, then vouches for 3.
        let a = voucher(c0, 1, 4, T0 + DAY_MS, IssuerBasis::Founding);
        let b = voucher(c0, 2, 4, T0 + DAY_MS, IssuerBasis::Founding);
        let kims = voucher(
            c0,
            4,
            3,
            T0 + 2 * DAY_MS,
            IssuerBasis::Vouchers {
                vouchers: vec![a.id(), b.id()],
            },
        );
        let (r, c) = rules(&[(1, &a), (2, &b), (4, &kims)]);
        let at = T0 + 3 * DAY_MS;
        // Kim's voucher comes first, one it names an hour later, the other
        // 5 hours later.
        let w = Walks::new(&log(vec![
            came(c, &kims, at),
            walked(c, &[(&kims, "waiting")], at),
            came(c, &a, at + HOUR),
            came(c, &b, at + 5 * HOUR),
            walked(
                c,
                &[(&a, "valid"), (&b, "valid"), (&kims, "valid")],
                at + 6 * HOUR,
            ),
        ]));
        let mut memo = BTreeMap::new();
        assert_eq!(
            complete_from(&kims.id(), &w, &r, &mut memo),
            (at + 5 * HOUR, true)
        );
        assert_eq!(complete_from(&a.id(), &w, &r, &mut memo), (at + HOUR, true));
        // Without one it names, it's never complete.
        let part = Walks::new(&log(vec![came(c, &kims, at), came(c, &a, at + HOUR)]));
        assert_eq!(
            complete_from(&kims.id(), &part, &r, &mut BTreeMap::new()),
            (at + HOUR, false)
        );
    }

    #[test]
    fn a_late_joiner_catches_up_on_the_vouchers_dated_before_it_joined() {
        let c0 = CommunityId::of_founding(founding().id());
        let a = voucher(c0, 1, 4, T0 + DAY_MS, IssuerBasis::Founding);
        let b = voucher(c0, 2, 4, T0 + DAY_MS, IssuerBasis::Founding);
        let new = voucher(c0, 3, 4, T0 + 9 * DAY_MS, IssuerBasis::Founding);
        let (r, c) = rules(&[(1, &a), (2, &b), (3, &new)]);
        let joined = T0 + 5 * DAY_MS;
        let events = log(vec![
            came(c, &a, joined),
            came(c, &b, joined),
            walked(c, &[(&a, "valid")], joined + 3 * MINUTE_MS),
            walked(c, &[(&b, "valid")], joined + 6 * MINUTE_MS),
            came(c, &new, T0 + 9 * DAY_MS),
            walked(c, &[(&new, "valid")], T0 + 9 * DAY_MS),
        ]);
        assert_eq!(
            catch_up(&events, &r, joined),
            CatchUp {
                walked: 2,
                batches: 2,
                minutes: vec![3.0, 6.0],
                undecided: 0,
            },
            "the voucher signed after it joined isn't part of catching up"
        );
    }
}
