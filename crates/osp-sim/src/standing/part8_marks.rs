//! Part 8's marks, "churn, outages and leaving"
//! (`docs/testing/p12-standing.md`, part 8), judged from the files a run
//! wrote: the harness's record of which nodes went away and who
//! unsubscribed, each node's rows and the membership withdrawals and
//! returns it held at each day's end, each node's own log of the records
//! that came to it, and the judges of crediting and of standing.
//!
//! A node's view of someone is **settled** as in part 9. Only nodes online
//! at a day's end are read, and a node whose owner has unsubscribed has no
//! view until they've subscribed again; what it then shows is a new view,
//! read apart from the one before.
//!
//! A withdrawal is pushed to a node, which derives standing from it in its
//! own next round, so a row can be one round behind a withdrawal that came
//! in a day's last round. A node is therefore read on a withdrawal from the
//! day's end after the one where it first held it. A return comes by a
//! node's own sync, in the round that derives from it.
//!
//! Mallory, the withdrawn member who goes on vouching, is reported as it
//! is, as the part asks, and not judged: how long the vouchers she signed
//! once she had left went on counting, by the signed records and by the
//! nodes' walks, with the help the run gave her, and beside it a run of the
//! same seed with other help, if one is given.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use osp_node::community::{CameAs, Logged, StandingEvent};
use osp_proto::{ObjectId, PublicKey, community::CommunityId};

use super::{
    DayLine, Happened, Link, NodeInfo,
    earned::Rules,
    is_member,
    part1::{Meta, Run},
    part1_marks::Inputs,
    part9_marks::{Row, Walks},
};
use crate::hosting::DAY_MS;

const WITHDRAWAL: &str = "membership_withdrawal";
const RETURN: &str = "membership_reactivation";
/// Failures listed under a mark, at most.
const LISTED: usize = 10;
/// Days of work with one issuer, and issuers, that earn standing (ADR
/// 0048).
const WORK_DAYS: usize = 3;
const ISSUERS: usize = 2;
/// A member who earned standing again is recognized at their own node
/// within this many hours of its own time online, from the end of the last
/// of the days of work.
const BACK_WITHIN_HOURS: f64 = 48.0;
/// ADR 0048's: a voucher counts for 30 days from its date.
const VOUCHER_MS: i64 = 30 * DAY_MS;

/// What a settled row says of someone: the status, its time (a member's
/// `valid_until`, or when a lapse or a withdrawal began), and the level.
/// The status is `none` where the node has no row.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    status: String,
    at: Option<i64>,
    level: String,
}

impl Seen {
    fn of(row: Option<Row>) -> Self {
        match row {
            Some(row) => Self {
                status: row.status,
                at: row.status_ms,
                level: row.level,
            },
            None => Self {
                status: "none".into(),
                at: None,
                level: String::new(),
            },
        }
    }

    fn text(&self) -> String {
        match self.at {
            Some(at) => format!("{} {} ({at})", self.level, self.status),
            None => format!("{} {}", self.level, self.status),
        }
    }
}

/// Who did what, from the harness's log, by their place in `nodes`.
#[derive(Debug, Default)]
struct Did {
    /// Each outage: the node, when it went, and when it was back.
    away: Vec<(usize, i64, Option<i64>)>,
    /// Each leaving: the node, when, and when its owner subscribed again.
    left: Vec<(usize, i64, Option<i64>)>,
    not_done: Vec<String>,
}

impl Did {
    fn new(x: &Inputs) -> Self {
        let index = |name: &str| x.nodes.iter().position(|n| n.name == name);
        let mut d = Self::default();
        for h in x.harness {
            match h {
                Happened::Away { node, at_ms, .. } => {
                    if let Some(i) = index(node) {
                        d.away.push((i, *at_ms, None));
                    }
                }
                Happened::Back { node, at_ms } => {
                    if let Some(i) = index(node)
                        && let Some(open) =
                            d.away.iter_mut().rev().find(|a| a.0 == i && a.2.is_none())
                    {
                        open.2 = Some(*at_ms);
                    }
                }
                Happened::Left { node, at_ms } => {
                    if let Some(i) = index(node) {
                        d.left.push((i, *at_ms, None));
                    }
                }
                Happened::Rejoined { node, at_ms, .. } => {
                    if let Some(i) = index(node)
                        && let Some(open) =
                            d.left.iter_mut().rev().find(|l| l.0 == i && l.2.is_none())
                    {
                        open.2 = Some(*at_ms);
                    }
                }
                Happened::NotDone {
                    what,
                    node,
                    about,
                    why,
                    at_ms,
                } => {
                    let about = if about.is_empty() {
                        String::new()
                    } else {
                        format!(" {about}")
                    };
                    d.not_done.push(format!(
                        "{node} couldn't {what}{about} on day {}: {why}",
                        (*at_ms - x.meta.t0_ms).div_euclid(DAY_MS)
                    ));
                }
                _ => {}
            }
        }
        d
    }

    /// Whether `node`'s owner had unsubscribed and not subscribed again at
    /// `t`.
    fn gone(&self, node: usize, t: i64) -> bool {
        self.left
            .iter()
            .any(|&(n, left, again)| n == node && left <= t && again.is_none_or(|a| t < a))
    }
}

/// `node`'s line for `day`, if it was online and subscribed at the day's
/// end.
fn line<'a>(x: &'a Inputs, did: &Did, node: usize, day: i64) -> Option<&'a DayLine> {
    let line = x
        .days
        .get(&x.nodes[node].name)?
        .iter()
        .find(|l| l.day == day)?;
    (line.online && !did.gone(node, line.at_ms)).then_some(line)
}

/// What `node`'s `line` says of `identity`, if its view is settled. A row
/// that can't be read is counted in `unread`.
fn seen(
    x: &Inputs,
    walks: &[Walks],
    node: usize,
    line: &DayLine,
    identity: &str,
    unread: &mut usize,
) -> Option<Seen> {
    let row = match line.standing.get(identity) {
        None => None,
        Some(text) => match Row::read(text) {
            Some(row) => Some(row),
            None => {
                *unread += 1;
                return None;
            }
        },
    };
    if row.as_ref().is_some_and(Row::pending)
        || walks[node]
            .pending_subjects(x.rules, line.at_ms)
            .contains(identity)
    {
        return None;
    }
    Some(Seen::of(row))
}

/// The links of `kind` among `links`.
fn of_kind<'a>(links: &'a BTreeMap<String, Link>, kind: &str) -> Vec<&'a Link> {
    links.values().filter(|l| l.kind == kind).collect()
}

/// Whether `line` holds the link `id`.
fn holds(line: &DayLine, id: &str) -> bool {
    line.links.iter().any(|l| l.id == id)
}

/// The standing ends among one node's views of one member, in day order,
/// and those of them dated before the latest `valid_until` the node had
/// given since the member's last withdrawal: the day, when the lapse is
/// dated, and that `valid_until`.
fn early_ends(views: &[(i64, Seen)]) -> (usize, Vec<(i64, i64, i64)>) {
    let (mut ends, mut early) = (0, Vec::new());
    let mut high: Option<i64> = None;
    let mut member = false;
    for (day, s) in views {
        match s.status.as_str() {
            "member" => {
                high = high.max(s.at);
                member = true;
            }
            "lapsed" => {
                if member {
                    ends += 1;
                    if let (Some(until), Some(at)) = (high, s.at)
                        && at < until
                    {
                        early.push((*day, at, until));
                    }
                }
                high = None;
                member = false;
            }
            // Their own withdrawal ends it, and isn't an early end.
            "withdrawn" => {
                high = None;
                member = false;
            }
            _ => {}
        }
    }
    (ends, early)
}

/// The last of the days of work that earn standing again: the day the
/// second issuer had its third day, among each receiver's allowed test
/// days from `from_day` on.
fn work_done(per_receiver: &BTreeMap<usize, BTreeSet<i64>>, from_day: i64) -> Option<i64> {
    let mut thirds: Vec<i64> = per_receiver
        .values()
        .filter_map(|days| days.range(from_day..).nth(WORK_DAYS - 1).copied())
        .collect();
    thirds.sort_unstable();
    thirds.get(ISSUERS - 1).copied()
}

/// A mark's state: inconclusive for `why`, if there's a reason and no
/// failure; else as any integrity mark.
fn state(x: &Inputs, failed: usize, why: Option<String>) -> String {
    match why {
        Some(why) if failed == 0 => format!("inconclusive: {why}"),
        _ => x.integrity(failed),
    }
}

fn list(out: &mut String, title: &str, failures: &[String]) {
    if failures.is_empty() {
        return;
    }
    let _ = writeln!(out, "{title}\n");
    for f in failures.iter().take(LISTED) {
        let _ = writeln!(out, "- {f}");
    }
    if failures.len() > LISTED {
        let _ = writeln!(out, "- and {} more", failures.len() - LISTED);
    }
    out.push('\n');
}

/// The middle and the largest of `hours`, as text.
fn spread(hours: &mut [f64]) -> String {
    if hours.is_empty() {
        return "none".into();
    }
    hours.sort_by(f64::total_cmp);
    format!(
        "median {:.1}, max {:.1}",
        hours[hours.len() / 2],
        hours[hours.len() - 1]
    )
}

/// Part 8's section of the report. `beside` is a run of the same seed
/// whose Mallory had other help.
pub fn churn(out: &mut String, x: &Inputs, beside: Option<&Run>) {
    let _ = writeln!(
        out,
        "## Churn, outages and leaving (part 8), judged by the harness\n"
    );
    let (Some(plan), Some(name)) = (&x.meta.churn, x.communities.first()) else {
        let _ = writeln!(out, "This run had no plan for outages and leaving.\n");
        return;
    };
    let Some(community) = x.community(name) else {
        let _ = writeln!(out, "{name} wasn't founded.\n");
        return;
    };
    let members = x.of(name);
    let walks: Vec<Walks> = x
        .events
        .iter()
        .map(|log| Walks::new(log.as_slice()))
        .collect();
    let did = Did::new(x);
    let node_name = |n: usize| x.nodes[n].name.as_str();
    let day_of = |t: i64| (t - x.meta.t0_ms).div_euclid(DAY_MS);
    let mut unread = 0;

    let _ = writeln!(
        out,
        "A node's view is **settled** as in part 9. Only nodes online at a day's end are read, and a node whose owner has unsubscribed isn't until they've subscribed again; what it shows then is read as a new view. A node is read on a withdrawal from the day's end after the one where it first held it, since a withdrawal is pushed to a node and that node derives standing from it in its own next round.{}\n",
        if plan.mallory.is_some() {
            " Mallory, who goes on vouching once she has left, is read with the rest here, and her vouchers are reported at the end, not judged."
        } else {
            ""
        }
    );

    // What happened, against the plan.
    let back = did.away.iter().filter(|a| a.2.is_some()).count();
    let again = did.left.iter().filter(|l| l.2.is_some()).count();
    let planned_again = plan.leave.iter().filter(|l| l.2.is_some()).count();
    let _ = writeln!(
        out,
        "**What happened:** {} of {} planned outages began and {} ended. {} of {} planned members unsubscribed, and {} of {} subscribed again.",
        did.away.len(),
        plan.away.len(),
        back,
        did.left.len(),
        plan.leave.len(),
        again,
        planned_again
    );
    for line in &did.not_done {
        let _ = writeln!(out, "- {line}");
    }
    out.push('\n');

    // The preconditions.
    let issuers = did
        .away
        .iter()
        .filter(|&&(n, at, _)| {
            x.key(n).is_some_and(|key| {
                x.rules
                    .vouchers
                    .values()
                    .any(|v| v.issuer == key && x.rules.counts(v, at))
            })
        })
        .count();
    let readers = did
        .left
        .iter()
        .filter(|&&(n, at, _)| {
            line(x, &did, n, day_of(at) - 1)
                .and_then(|l| l.standing.get(&x.nodes[n].identity))
                .is_some_and(|row| is_member(row))
        })
        .count();
    let _ = writeln!(
        out,
        "**Preconditions.** {issuers} of the {} nodes that went away held a counted voucher for someone when they went. {readers} of the {} members who unsubscribed were Readers at their own node at the end of the day before.\n",
        did.away.len(),
        did.left.len()
    );

    // No early ends: each node's views of each member, in day order. A
    // node that was gone starts a new view.
    let (mut ends, mut early) = (0, Vec::new());
    for &n in &members {
        for &m in &members {
            let identity = &x.nodes[m].identity;
            let mut views: Vec<(i64, Seen)> = Vec::new();
            let mut judge = |views: &mut Vec<(i64, Seen)>| {
                let (some, found) = early_ends(views);
                ends += some;
                for (day, at, until) in found {
                    early.push(format!(
                        "{} at day {day}'s end: {} lapsed on day {:.2}, and it had given until day {:.2}",
                        node_name(n),
                        node_name(m),
                        x.day_of(at),
                        x.day_of(until)
                    ));
                }
                views.clear();
            };
            for day in 0..x.meta.days {
                if did.gone(n, x.day_at(day + 1)) {
                    judge(&mut views);
                    continue;
                }
                let Some(l) = line(x, &did, n, day) else {
                    continue;
                };
                if let Some(s) = seen(x, &walks, n, l, identity, &mut unread) {
                    views.push((day, s));
                }
            }
            judge(&mut views);
        }
    }
    let early_why = if issuers == 0 {
        Some("no node that went away held a counted voucher for anyone".to_string())
    } else if ends == 0 {
        Some("no settled view of a member's standing ended".to_string())
    } else {
        None
    };

    // Every withdrawal and return any node held at a day's end.
    let mut links: BTreeMap<String, Link> = BTreeMap::new();
    for l in x.days.values().flatten().flat_map(|l| &l.links) {
        links.entry(l.id.clone()).or_insert_with(|| l.clone());
    }
    let index_of = |identity: &str| x.nodes.iter().position(|n| n.identity == identity);

    // Leavers alike everywhere.
    let (mut left_read, mut left_failed) = (0, Vec::new());
    for w in of_kind(&links, WITHDRAWAL) {
        let Some(who) = index_of(&w.actor) else {
            continue;
        };
        for &n in &members {
            for day in 1..x.meta.days {
                let (Some(l), Some(before)) = (line(x, &did, n, day), line(x, &did, n, day - 1))
                else {
                    continue;
                };
                // Held since the day before, and no return after it held.
                let returned = l.links.iter().any(|r| {
                    r.kind == RETURN && r.actor == w.actor && r.published_ms > w.published_ms
                });
                if !holds(l, &w.id) || !holds(before, &w.id) || returned {
                    continue;
                }
                let Some(s) = seen(x, &walks, n, l, &w.actor, &mut unread) else {
                    continue;
                };
                left_read += 1;
                if s.status != "withdrawn" || s.at != Some(w.published_ms) {
                    left_failed.push(format!(
                        "{} at day {day}'s end: {} is {}, and the withdrawal is dated {}",
                        node_name(n),
                        node_name(who),
                        s.text(),
                        w.published_ms
                    ));
                }
            }
        }
    }
    let left_why = if readers < did.left.len() {
        Some("a member who unsubscribed wasn't a Reader at their own node then".to_string())
    } else if left_read == 0 {
        Some("no settled node held a withdrawal for a day".to_string())
    } else {
        None
    };

    // Rejoiners alike everywhere.
    let (mut back_read, mut back_failed) = (0, Vec::new());
    let (mut back_readers, mut waiting, mut behind) = (0, 0, 0);
    for r in of_kind(&links, RETURN) {
        let (Some(who), Ok(key)) = (index_of(&r.actor), r.actor.parse::<iroh::PublicKey>()) else {
            continue;
        };
        for &n in &members {
            for day in 0..x.meta.days {
                let Some(l) = line(x, &did, n, day) else {
                    continue;
                };
                // The latest return of theirs it holds, and no withdrawal
                // after it.
                let left_again = l.links.iter().any(|w| {
                    w.kind == WITHDRAWAL && w.actor == r.actor && w.published_ms > r.published_ms
                });
                if !holds(l, &r.id) || left_again {
                    continue;
                }
                let Some(s) = seen(x, &walks, n, l, &r.actor, &mut unread) else {
                    continue;
                };
                back_read += 1;
                // A member's row whose time has passed says no more than a
                // lapse would.
                let member = s.status == "member" && s.at.is_some_and(|until| until > l.at_ms);
                let earned = x.rules.reader_at(&community, &key, l.at_ms).is_some();
                if s.status == "withdrawn" {
                    back_failed.push(format!(
                        "{} at day {day}'s end: {} is still withdrawn, with the return held",
                        node_name(n),
                        node_name(who)
                    ));
                } else if member && !earned {
                    back_failed.push(format!(
                        "{} at day {day}'s end: {} is a member, and the signed records give no standing then",
                        node_name(n),
                        node_name(who)
                    ));
                } else if member {
                    back_readers += 1;
                } else if earned {
                    behind += 1;
                } else {
                    waiting += 1;
                }
            }
        }
    }
    let back_why = if readers < did.left.len() {
        Some("a member who unsubscribed wasn't a Reader at their own node then".to_string())
    } else if back_read == 0 {
        Some("no settled node held a return".to_string())
    } else if back_readers == 0 {
        Some("no settled node holding a return said its member was a member again".to_string())
    } else {
        None
    };

    // Lapses come back: by the signed records, each time a member's
    // standing ended and they then did the work that earns it again.
    let d0 = osp_proto::work::day_of(x.meta.t0_ms);
    let mut work: BTreeMap<&str, BTreeMap<usize, BTreeSet<i64>>> = BTreeMap::new();
    for (r, _, subject, day) in &x.judged.allowed {
        work.entry(subject.as_str())
            .or_default()
            .entry(*r)
            .or_default()
            .insert(day - d0);
    }
    let turned = x.views.turned_member();
    let (mut lapses, mut applied, mut short) = (0, 0, 0);
    let mut came_back = Vec::new();
    let mut not_back = Vec::new();
    for &m in &members {
        let Some(key) = x.key(m) else {
            continue;
        };
        let identity = &x.nodes[m].identity;
        let intervals = x.rules.intervals(&community, &key);
        for (i, &(_, lapsed)) in intervals.iter().enumerate() {
            if lapsed >= x.world.end_ms() {
                continue;
            }
            lapses += 1;
            let from_day = (lapsed - x.meta.t0_ms + DAY_MS - 1).div_euclid(DAY_MS);
            let Some(done) = work
                .get(identity.as_str())
                .and_then(|per| work_done(per, from_day))
            else {
                continue;
            };
            let Some(due) = x
                .world
                .online_after(m, x.day_at(done + 1), BACK_WITHIN_HOURS)
            else {
                short += 1;
                continue;
            };
            applied += 1;
            let earned = intervals.get(i + 1).map(|&(from, _)| from);
            let recognized = turned
                .iter()
                .filter(|(n, c, id, at)| {
                    *n == m && *c == community && id == identity && *at >= lapsed
                })
                .map(|(_, _, _, at)| *at)
                .min();
            let text = format!(
                "{}: lapsed on day {:.2}, the work done by day {done}'s end, {}, {}",
                node_name(m),
                x.day_of(lapsed),
                earned.map_or_else(
                    || "not earned again by the signed records".to_string(),
                    |t| format!("earned again on day {:.2}", x.day_of(t))
                ),
                recognized.map_or_else(
                    || "never recognized again at their own node".to_string(),
                    |t| format!("recognized at their own node on day {:.2}", x.day_of(t))
                )
            );
            if earned.is_some() && recognized.is_some_and(|t| t <= due) {
                came_back.push(text);
            } else {
                not_back.push(text);
            }
        }
    }
    let lapse_why = (applied == 0).then(|| {
        format!(
            "of {lapses} times the signed records ended a member's standing, none was followed by {WORK_DAYS} days of work with each of {ISSUERS} issuers and {BACK_WITHIN_HOURS:.0} hours online after them ({short} ran out of time)"
        )
    });
    let unread_why = (unread > 0).then(|| format!("{unread} rows couldn't be read"));

    let _ = writeln!(out, "| Case | Read on | Failures | Mark |");
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    let _ = writeln!(
        out,
        "| No early ends | {ends} times a settled view of a member's standing ended, other than by their own withdrawal | {} dated before the `valid_until` that node had given | {} |",
        early.len(),
        state(x, early.len(), early_why.or_else(|| unread_why.clone()))
    );
    let _ = writeln!(
        out,
        "| Leavers alike everywhere | {left_read} settled views of a member who left, at nodes holding the withdrawal since the day before and no return | {} not withdrawn from the withdrawal's date | {} |",
        left_failed.len(),
        state(
            x,
            left_failed.len(),
            left_why.or_else(|| unread_why.clone())
        )
    );
    let _ = writeln!(
        out,
        "| Rejoiners alike everywhere | {back_read} settled views of a member who came back, at nodes holding the return: {back_readers} a member again, {waiting} not one and the signed records give none, {behind} not one though they do | {} still withdrawn, or a member the signed records don't give | {} |",
        back_failed.len(),
        state(
            x,
            back_failed.len(),
            back_why.or_else(|| unread_why.clone())
        )
    );
    let _ = writeln!(
        out,
        "| Lapses come back | {applied} times a member's standing ended by the signed records and they then worked {WORK_DAYS} days with each of {ISSUERS} issuers | {} not earned again, or not recognized at their own node within {BACK_WITHIN_HOURS:.0} hours of its time online | {} |\n",
        not_back.len(),
        state(x, not_back.len(), lapse_why.or(unread_why))
    );
    list(
        out,
        "Where standing ended before the time the node had given:",
        &early,
    );
    list(
        out,
        "Where a member who left wasn't withdrawn from the withdrawal's date:",
        &left_failed,
    );
    list(
        out,
        "Where a member who came back was read wrongly:",
        &back_failed,
    );
    list(out, "Lapses that didn't come back in time:", &not_back);
    list(out, "Lapses that came back:", &came_back);

    // Withdrawals reach nodes: reported.
    let _ = writeln!(out, "### Withdrawals reach nodes (reported)\n");
    let _ = writeln!(
        out,
        "For each withdrawal a node held at a day's end: the nodes subscribed when it was signed, how many of them it came to, and the hours of each one's own time online until it did.\n"
    );
    let _ = writeln!(
        out,
        "| Withdrawal of | Signed on day | Nodes it came to | Online hours until it came | Never by the run's end |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    let withdrawals = of_kind(&links, WITHDRAWAL);
    for w in &withdrawals {
        let who = index_of(&w.actor);
        let mut hours = Vec::new();
        let mut never = Vec::new();
        let mut asked = 0;
        for &n in &members {
            if Some(n) == who
                || x.nodes[n].joined_ms > w.published_ms
                || did.gone(n, w.published_ms)
            {
                continue;
            }
            asked += 1;
            let came = x.events[n]
                .iter()
                .filter_map(|l| match &l.event {
                    StandingEvent::Came {
                        id,
                        came_as: CameAs::Stored { .. } | CameAs::Had,
                        at_ms,
                        ..
                    } if id.to_string() == w.id => Some(*at_ms),
                    _ => None,
                })
                .min();
            match came {
                Some(at) => hours.push(x.world.online_hours(n, w.published_ms, at)),
                None => never.push(format!(
                    "{} ({:.0} h online since)",
                    node_name(n),
                    x.world.online_hours(n, w.published_ms, x.world.end_ms())
                )),
            }
        }
        let _ = writeln!(
            out,
            "| {} | {:.2} | {} of {asked} | {} | {} |",
            who.map_or("someone unknown", node_name),
            x.day_of(w.published_ms),
            hours.len(),
            spread(&mut hours),
            if never.is_empty() {
                "none".to_string()
            } else {
                never.join(", ")
            }
        );
    }
    if withdrawals.is_empty() {
        let _ = writeln!(out, "| none held by any node at a day's end | | | | |");
    }
    out.push('\n');
    mallory(out, x, beside);
}

/// What Mallory's vouchers came to in one run, by its signed records and
/// its nodes' walks.
#[derive(Debug, Default)]
struct MalloryRead {
    /// Who vouched for her once she had left, by node: none, no help.
    colluders: Vec<String>,
    /// The run's start and end, when she unsubscribed, and how many
    /// vouchers of hers counted then, by the signed records.
    t0_ms: i64,
    end_ms: i64,
    left_ms: i64,
    counting: usize,
    /// Vouchers she signed once she had left, those the signed records
    /// count, and when the last of those stops counting.
    signed: usize,
    counted: usize,
    until_ms: Option<i64>,
    /// Vouchers for her signed once she had left, and those counted.
    for_her: usize,
    for_her_counted: usize,
    /// The end of the stretch of standing she was in when she left, by the
    /// signed records, which don't read withdrawals: none if she wasn't in
    /// one.
    standing_until: Option<i64>,
    /// The nodes' last verdicts on the vouchers she signed once she had
    /// left, a voucher and a node each: valid, refused and undecided; and
    /// those a decided verdict differs from the signed records on.
    valid: usize,
    refused: usize,
    undecided: usize,
    against: Vec<String>,
}

impl MalloryRead {
    fn day_of(&self, t: i64) -> f64 {
        (t - self.t0_ms) as f64 / DAY_MS as f64
    }

    fn after(&self, t: i64) -> f64 {
        (t - self.left_ms) as f64 / DAY_MS as f64
    }

    fn help(&self) -> String {
        if self.colluders.is_empty() {
            "no help".into()
        } else {
            format!("{} vouching for her", self.colluders.join(" and "))
        }
    }

    fn until(&self) -> String {
        match self.until_ms {
            None => "none counted".into(),
            Some(t) if t >= self.end_ms => format!(
                "still counting at the run's end, {:.1} days after she left",
                self.after(self.end_ms)
            ),
            Some(t) => format!(
                "day {:.2}, {:.1} days after she left",
                self.day_of(t),
                self.after(t)
            ),
        }
    }

    fn standing(&self) -> String {
        match self.standing_until {
            None => "none when she left".into(),
            Some(t) if t >= self.end_ms => "held to the run's end".into(),
            Some(t) => format!(
                "ended on day {:.2}, {:.1} days after she left",
                self.day_of(t),
                self.after(t)
            ),
        }
    }
}

/// Reads what Mallory's vouchers came to in a run, from its files, with
/// `rules` its signed records. None if its plan had no Mallory or she never
/// left.
fn read_mallory(
    meta: &Meta,
    nodes: &[NodeInfo],
    harness: &[Happened],
    events: &[Vec<Logged>],
    rules: &Rules,
) -> Option<MalloryRead> {
    let plan = meta.churn.as_ref()?.mallory.as_ref()?;
    let name = meta.communities.first()?;
    let community: CommunityId = harness.iter().find_map(|h| match h {
        Happened::Founded { community, id, .. } if community == name => id.parse().ok(),
        _ => None,
    })?;
    let members: Vec<usize> = (0..nodes.len())
        .filter(|&i| nodes[i].community == *name)
        .collect();
    let at = |place: usize| members.get(place).copied();
    let m = at(plan.place)?;
    let her: PublicKey = nodes[m].identity.parse().ok()?;
    let left_ms = harness.iter().find_map(|h| match h {
        Happened::Left { node, at_ms } if *node == nodes[m].name => Some(*at_ms),
        _ => None,
    })?;
    let mut r = MalloryRead {
        colluders: plan
            .colluders
            .iter()
            .filter_map(|&c| at(c))
            .map(|c| nodes[c].name.clone())
            .collect(),
        t0_ms: meta.t0_ms,
        end_ms: meta.t0_ms + meta.days * DAY_MS,
        left_ms,
        ..MalloryRead::default()
    };
    let here: Vec<_> = rules
        .vouchers
        .values()
        .filter(|v| v.community == community)
        .collect();
    r.counting = here
        .iter()
        .filter(|v| v.issuer == her && rules.counts(v, left_ms))
        .count();
    // Hers once she had left, each with whether the signed records count
    // it: a voucher's basis and period are its own, so it counts from its
    // date for its 30 days or not at all.
    let hers: BTreeMap<ObjectId, bool> = here
        .iter()
        .filter(|v| v.issuer == her && v.published_ms >= left_ms)
        .map(|v| (v.id, rules.counts(v, v.published_ms)))
        .collect();
    r.signed = hers.len();
    r.counted = hers.values().filter(|&&c| c).count();
    r.until_ms = here
        .iter()
        .filter(|v| hers.get(&v.id) == Some(&true))
        .map(|v| v.published_ms + VOUCHER_MS)
        .max();
    let for_her: Vec<bool> = here
        .iter()
        .filter(|v| v.subject == her && v.published_ms >= left_ms)
        .map(|v| rules.counts(v, v.published_ms))
        .collect();
    r.for_her = for_her.len();
    r.for_her_counted = for_her.iter().filter(|&&c| c).count();
    r.standing_until = rules
        .intervals(&community, &her)
        .into_iter()
        .find(|&(from, to)| from <= left_ms && left_ms < to)
        .map(|(_, to)| to);
    for (n, log) in events.iter().enumerate() {
        let mut last: BTreeMap<ObjectId, &str> = BTreeMap::new();
        for l in log {
            if let StandingEvent::Walked {
                community: c,
                verdicts,
                ..
            } = &l.event
                && *c == community
            {
                for (id, verdict, _) in verdicts {
                    if hers.contains_key(id) {
                        last.insert(*id, &**verdict);
                    }
                }
            }
        }
        for (id, verdict) in last {
            match verdict {
                "valid" => r.valid += 1,
                "waiting" => r.undecided += 1,
                _ => r.refused += 1,
            }
            let counted = hers.get(&id) == Some(&true);
            if verdict != "waiting" && (verdict == "valid") != counted {
                r.against.push(format!(
                    "{} walked {} as {verdict}, and the signed records {}",
                    nodes[n].name,
                    id.to_string().chars().take(10).collect::<String>(),
                    if counted { "count it" } else { "don't" }
                ));
            }
        }
    }
    Some(r)
}

/// One row of Mallory's table.
fn mallory_row(out: &mut String, run: &str, r: &MalloryRead) {
    let _ = writeln!(
        out,
        "| {run}: {} | {} | {} | {} | {} of {} | {} | {}, {}, {} | {} |",
        r.help(),
        r.signed,
        r.counted,
        r.until(),
        r.for_her_counted,
        r.for_her,
        r.standing(),
        r.valid,
        r.refused,
        r.undecided,
        r.against.len()
    );
}

/// Mallory, reported as it is: how long the vouchers of a member who has
/// withdrawn went on counting, with this run's help, and beside it a run of
/// the same seed with other help, if one is given.
fn mallory(out: &mut String, x: &Inputs, beside: Option<&Run>) {
    if x.meta.churn.as_ref().is_none_or(|c| c.mallory.is_none()) {
        return;
    }
    let _ = writeln!(
        out,
        "### Mallory: a withdrawn member's vouchers (reported)\n"
    );
    let Some(here) = read_mallory(x.meta, x.nodes, x.harness, x.events, x.rules) else {
        let _ = writeln!(
            out,
            "The plan has a withdrawn member who goes on vouching, and she never left, so there's nothing to report.\n"
        );
        return;
    };
    let there = beside.and_then(|run| {
        let rules = Rules::new(&run.nodes, &run.harness, &run.events);
        read_mallory(&run.meta, &run.nodes, &run.harness, &run.events, &rules).map(|r| (run, r))
    });
    let _ = writeln!(
        out,
        "Mallory left on day {:.2}, when {} vouchers of hers counted by the signed records. From then her node signs, stored nowhere, a voucher for each colluder and for each subject she had vouched for in the 30 days before, at once if she has none for them and again 20 days after her last, naming her basis as a node holding the community reads it, and the harness carries each to Alice's node as if pulled from hers. Each colluder's node vouches for her the same way, though its own rules wouldn't. ADR 0048 states the limit before stage 7.3: on her own, she can date vouchers that count until her basis lapses, at most 30 days, and each then runs its own 30; with colluders renewing hers, as long as they go on. What counts is read from the signed records, by the harness's reading of the rules, which don't read withdrawals, as the issuer check doesn't; the nodes' verdicts are their own walks', a voucher and a node each, as last walked.\n",
        here.day_of(here.left_ms),
        here.counting
    );
    let _ = writeln!(
        out,
        "| Run | Hers once she had left | Counted by the signed records | Hers counted until | For her once she had left, counted | Her standing by the signed records | Nodes' verdicts on hers: valid, refused, undecided | Verdicts against the signed records |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    mallory_row(out, "This run", &here);
    if let Some((_, r)) = &there {
        mallory_row(out, "Beside", r);
    }
    out.push('\n');
    list(
        out,
        "Where a node's verdict differs from the signed records, in this run:",
        &here.against,
    );
    match (beside, &there) {
        (None, _) => {
            let _ = writeln!(
                out,
                "No run was given to read this beside (`--beside`, the directory of a run of the same seed with other help: `part 8` has two colluders, `part 8 --case alone` none).\n"
            );
        }
        (Some(_), None) => {
            let _ = writeln!(
                out,
                "The run given to read this beside has no Mallory who left.\n"
            );
        }
        (Some(_), Some((run, r))) => {
            list(
                out,
                "Where a node's verdict differs from the signed records, beside:",
                &r.against,
            );
            let mut unlike = Vec::new();
            if run.meta.seed != x.meta.seed {
                unlike.push(format!("its seed is {}", run.meta.seed));
            }
            if run.meta.days != x.meta.days {
                unlike.push(format!("it ran {} days", run.meta.days));
            }
            if r.colluders == here.colluders {
                unlike.push("it gave her the same help".to_string());
            }
            if !unlike.is_empty() {
                let _ = writeln!(
                    out,
                    "**The run beside isn't like for like: {}.**\n",
                    unlike.join("; ")
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(status: &str, at: Option<i64>) -> Seen {
        Seen {
            status: status.into(),
            at,
            level: "reader".into(),
        }
    }

    #[test]
    fn a_lapse_dated_before_the_time_given_is_an_early_end() {
        // A member until 50, renewed until 80, then lapsed at 80: an end,
        // and not early.
        let views = [
            (1, seen("member", Some(50))),
            (2, seen("member", Some(80))),
            (3, seen("lapsed", Some(80))),
            (4, seen("lapsed", Some(80))),
        ];
        assert_eq!(early_ends(&views), (1, vec![]));

        // Given until 80 and then lapsed at 50, as if a voucher stopped
        // counting: early.
        let views = [(1, seen("member", Some(80))), (2, seen("lapsed", Some(50)))];
        assert_eq!(early_ends(&views), (1, vec![(2, 50, 80)]));
    }

    #[test]
    fn a_withdrawal_is_no_early_end_and_starts_again() {
        // Withdrawn with time left, back with less, lapsed when that ran
        // out: neither an early end.
        let views = [
            (1, seen("member", Some(80))),
            (2, seen("withdrawn", Some(20))),
            (3, seen("member", Some(60))),
            (4, seen("lapsed", Some(60))),
        ];
        assert_eq!(early_ends(&views), (1, vec![]));

        // Lapsed with no member's row before it in this view: nothing
        // ended here.
        let views = [(1, seen("lapsed", Some(10))), (2, seen("none", None))];
        assert_eq!(early_ends(&views), (0, vec![]));
    }

    #[test]
    fn the_work_is_done_when_the_second_issuer_has_its_third_day() {
        let days = |d: &[i64]| d.iter().copied().collect::<BTreeSet<i64>>();
        let mut per: BTreeMap<usize, BTreeSet<i64>> = BTreeMap::new();
        // Before the lapse on day 50, plenty; it doesn't count.
        per.insert(0, days(&[40, 41, 42, 51, 52, 55]));
        per.insert(1, days(&[51, 53, 54, 58]));
        per.insert(2, days(&[60, 61]));
        // Receiver 1 has its third day on 54, receiver 0 on 55: the second
        // of them is 55.
        assert_eq!(work_done(&per, 50), Some(55));
        // Counted from day 52, receiver 0 has 2 days and receiver 1 three:
        // only one issuer.
        assert_eq!(work_done(&per, 52), None);
        assert_eq!(work_done(&BTreeMap::new(), 0), None);
    }

    #[test]
    fn a_row_is_read_with_its_time_and_level() {
        let s = Seen::of(Row::read("visitor withdrawn Some(9) None false None"));
        assert_eq!((s.status.as_str(), s.at), ("withdrawn", Some(9)));
        assert_eq!(Seen::of(None).status, "none");
    }
}
