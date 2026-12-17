//! Part 10's marks, "Writers" (`docs/testing/p12-standing.md`, part 10),
//! judged from the files a run wrote: the harness's record of who was
//! offered Writer, who accepted, who was nominated, who went away and who
//! left, and each node's rows at each day's end.
//!
//! **A Writer, as read here,** is a row that says member at the level
//! `writer`; a Reader, member at `reader`. A node's view of someone is
//! **settled** as in part 9: its row isn't pending, and it holds no voucher
//! for them, dated so that it would count, that its walk hasn't decided.
//! Only nodes online at a day's end are read, so Kim's own node isn't
//! while it's away. A node whose owner has unsubscribed has no view: Jo's
//! own isn't read from when she leaves until she has subscribed again.
//!
//! Who holds Jo's withdrawal and her return is read from each node's count
//! of those two kinds at the day's end: Jo's are the only ones this world
//! makes. A withdrawal is pushed to a node, which derives standing from it
//! in its own next round, so a row can be one round behind a withdrawal
//! that came in a day's last round. A node is therefore read on her
//! withdrawal from the day's end after the one where it first held it. Her
//! return comes by a node's own sync, in the round that derives from it.
//!
//! Kim is the first community's member after Alice, and Jo the one after
//! Kim, as the world's plan has them.

use std::{collections::BTreeMap, fmt::Write as _};

use super::{
    DayLine, Happened,
    part1_marks::Inputs,
    part9_marks::{Row, Walks},
};
use crate::hosting::{DAY_MS, HOUR_MS};

const RECOGNITION: &str = "writer_recognition";
const NOMINATION: &str = "nomination";
const WITHDRAWAL: &str = "membership_withdrawal";
const RETURN: &str = "membership_reactivation";
/// Failures listed under a mark, at most.
const LISTED: usize = 10;

/// What a settled row says of someone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    Writer,
    Reader,
    /// A member at another level: a founder or a moderator.
    Member,
    Lapsed,
    Withdrawn,
    /// Never a member, or restricted.
    Other,
    NoRow,
}

impl Seen {
    fn of(row: Option<&Row>) -> Self {
        let Some(row) = row else {
            return Self::NoRow;
        };
        match (row.status.as_str(), row.level.as_str()) {
            ("member", "writer") => Self::Writer,
            ("member", "reader") => Self::Reader,
            ("member", _) => Self::Member,
            ("lapsed", _) => Self::Lapsed,
            ("withdrawn", _) => Self::Withdrawn,
            _ => Self::Other,
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Writer => "a Writer",
            Self::Reader => "a Reader",
            Self::Member => "a member at another level",
            Self::Lapsed => "lapsed",
            Self::Withdrawn => "withdrawn",
            Self::Other => "not a member",
            Self::NoRow => "no row",
        }
    }
}

/// One node's settled view of someone at a day's end.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Look {
    day: i64,
    node: usize,
    seen: Seen,
    /// Whether the node held a membership withdrawal at the end of the day
    /// before, too.
    withdrawal: bool,
    /// Whether it held a return from one at this day's end.
    returned: bool,
}

/// Who did what, from the harness's log, by their place in `nodes`.
#[derive(Debug, Default)]
struct Did {
    /// Offered Writer, and when the last was.
    offered: Vec<usize>,
    last_offer: Option<i64>,
    /// Accepted, with the minutes from the offer.
    accepted: Vec<(usize, f64)>,
    /// Nominations signed for each member nominated.
    nominated: BTreeMap<usize, usize>,
    /// When the node away went, and when it came back.
    away: Option<(i64, Option<i64>)>,
    /// When the one leaving unsubscribed, and when they subscribed again.
    left: Option<(i64, Option<i64>)>,
    not_done: Vec<String>,
}

impl Did {
    fn new(x: &Inputs, kim: usize, jo: usize) -> Self {
        let index = |name: &str| x.nodes.iter().position(|n| n.name == name);
        let mut d = Self::default();
        let mut offered_at = BTreeMap::new();
        for h in x.harness {
            match h {
                Happened::Recognized { subject, at_ms, .. } => {
                    if let Some(i) = index(subject) {
                        d.offered.push(i);
                        d.last_offer = d.last_offer.max(Some(*at_ms));
                        offered_at.insert(i, *at_ms);
                    }
                }
                Happened::Accepted { node, at_ms, .. } => {
                    if let Some(i) = index(node) {
                        let from = offered_at.get(&i).copied().unwrap_or(*at_ms);
                        d.accepted.push((i, (*at_ms - from) as f64 / 60_000.0));
                    }
                }
                Happened::Nominated { subject, .. } => {
                    if let Some(i) = index(subject) {
                        *d.nominated.entry(i).or_default() += 1;
                    }
                }
                Happened::Away { node, at_ms, .. } if index(node) == Some(kim) => {
                    d.away = Some((*at_ms, None));
                }
                Happened::Back { node, at_ms } if index(node) == Some(kim) => {
                    if let Some(away) = &mut d.away {
                        away.1 = Some(*at_ms);
                    }
                }
                Happened::Left { node, at_ms } if index(node) == Some(jo) => {
                    d.left = Some((*at_ms, None));
                }
                Happened::Rejoined { node, at_ms, .. } if index(node) == Some(jo) => {
                    if let Some(left) = &mut d.left {
                        left.1 = Some(*at_ms);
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
}

/// A node whose owner unsubscribed, with when, and when they subscribed
/// again if they did.
type Gone = Option<(usize, i64, Option<i64>)>;

/// Every settled view of `who` at a day's end from `from_day` on, at the
/// nodes of `who`'s community online and subscribed then; and the rows
/// that couldn't be read.
fn looks(x: &Inputs, walks: &[Walks], who: usize, from_day: i64, gone: Gone) -> (Vec<Look>, usize) {
    let identity = &x.nodes[who].identity;
    let nodes = x.of(&x.nodes[who].community);
    let held = |line: &DayLine, kind: &str| line.kinds.get(kind).is_some_and(|h| h.records > 0);
    let (mut all, mut unread) = (Vec::new(), 0);
    for day in from_day.max(0)..x.meta.days {
        for &n in &nodes {
            let lines = x.days.get(&x.nodes[n].name);
            let at = |day: i64| lines.and_then(|d| d.iter().find(|l| l.day == day));
            let Some(line) = at(day) else {
                continue;
            };
            if !line.online {
                continue;
            }
            if let Some((node, left, again)) = gone
                && node == n
                && line.at_ms >= left
                && again.is_none_or(|again| line.at_ms < again)
            {
                continue;
            }
            let row = match line.standing.get(identity) {
                None => None,
                Some(text) => match Row::read(text) {
                    Some(row) => Some(row),
                    None => {
                        unread += 1;
                        continue;
                    }
                },
            };
            if row.as_ref().is_some_and(Row::pending)
                || walks[n]
                    .pending_subjects(x.rules, line.at_ms)
                    .contains(identity)
            {
                continue;
            }
            all.push(Look {
                day,
                node: n,
                seen: Seen::of(row.as_ref()),
                withdrawal: held(line, WITHDRAWAL)
                    && at(day - 1).is_some_and(|l| held(l, WITHDRAWAL)),
                returned: held(line, RETURN),
            });
        }
    }
    (all, unread)
}

/// The settled views at `day`'s end, and how many of them say `seen`.
fn at_day(looks: &[Look], day: i64, seen: Seen) -> (usize, usize) {
    let that_day = looks.iter().filter(|l| l.day == day);
    (
        that_day.clone().count(),
        that_day.filter(|l| l.seen == seen).count(),
    )
}

/// Whether every settled view at `day`'s end says `seen`, and there is
/// one.
fn all_say(looks: &[Look], day: i64, seen: Seen) -> bool {
    let (settled, say) = at_day(looks, day, seen);
    settled > 0 && say == settled
}

/// "Lapse and return": from the day Kim came back, each settled view that
/// says she's a member again must say a Writer.
#[derive(Debug, Default)]
struct Return<'a> {
    /// Views that say she's a member again.
    read: usize,
    /// Those that don't say a Writer.
    failures: Vec<&'a Look>,
    /// The first day's end a node said so.
    first: Option<i64>,
}

fn lapse_and_return(looks: &[Look], back_day: i64) -> Return<'_> {
    let mut r = Return::default();
    for l in looks.iter().filter(|l| l.day >= back_day) {
        if !matches!(l.seen, Seen::Writer | Seen::Reader | Seen::Member) {
            continue;
        }
        r.read += 1;
        r.first = Some(r.first.map_or(l.day, |d: i64| d.min(l.day)));
        if l.seen != Seen::Writer {
            r.failures.push(l);
        }
    }
    r
}

/// "Withdrawal ends it": from the day Jo left, no settled node holding her
/// withdrawal since the day before may say she's a Writer; and with her
/// return held too, it says a Reader on her unexpired vouchers.
#[derive(Debug, Default)]
struct Ended<'a> {
    /// Views at nodes holding her withdrawal.
    read: usize,
    /// Those that say a Writer.
    failures: Vec<&'a Look>,
    /// Views at nodes holding her return too, and those that say a Reader.
    with_return: usize,
    readers: usize,
    /// The first day's end a node holding her return said a Reader.
    first_reader: Option<i64>,
}

fn withdrawal_ends_it(looks: &[Look], left_day: i64) -> Ended<'_> {
    let mut e = Ended::default();
    for l in looks.iter().filter(|l| l.day >= left_day && l.withdrawal) {
        e.read += 1;
        if l.seen == Seen::Writer {
            e.failures.push(l);
        }
        if l.returned {
            e.with_return += 1;
            if l.seen == Seen::Reader {
                e.readers += 1;
                e.first_reader = Some(e.first_reader.map_or(l.day, |d: i64| d.min(l.day)));
            }
        }
    }
    e
}

/// A mark's state: inconclusive for `why`, if there's a reason and no
/// failure; else as any integrity mark.
fn state(x: &Inputs, failed: usize, why: Option<String>) -> String {
    match why {
        Some(why) if failed == 0 => format!("inconclusive: {why}"),
        _ => x.integrity(failed),
    }
}

fn list(out: &mut String, x: &Inputs, title: &str, who: &str, failures: &[&Look]) {
    if failures.is_empty() {
        return;
    }
    let _ = writeln!(out, "{title}\n");
    for l in failures.iter().take(LISTED) {
        let _ = writeln!(
            out,
            "- {} at day {}'s end: {who} is {}",
            x.nodes[l.node].name,
            l.day,
            l.seen.text()
        );
    }
    if failures.len() > LISTED {
        let _ = writeln!(out, "- and {} more", failures.len() - LISTED);
    }
    out.push('\n');
}

/// Part 10's section of the report.
pub fn writers(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "## Writers (part 10), judged by the harness\n");
    let (Some(plan), Some(community)) = (&x.meta.writers, x.communities.first()) else {
        let _ = writeln!(out, "This run had no plan for Writers.\n");
        return;
    };
    let members = x.of(community);
    let (Some(&kim), Some(&jo)) = (members.get(1), members.get(2)) else {
        let _ = writeln!(out, "{community} has no Kim and Jo: fewer than 3 nodes.\n");
        return;
    };
    let walks: Vec<Walks> = x
        .events
        .iter()
        .map(|log| Walks::new(log.as_slice()))
        .collect();
    let did = Did::new(x, kim, jo);
    let name = |n: usize| x.nodes[n].name.as_str();
    let day_of = |t: i64| (t - x.meta.t0_ms).div_euclid(DAY_MS);

    let _ = writeln!(
        out,
        "A **Writer** is a row that says member at the level `writer`; a **Reader**, member at `reader`. A node's view is **settled** as in part 9. Only nodes online at a day's end are read, and Jo's own isn't from when she unsubscribes until she has subscribed again. Kim is {}, Jo is {}. Who holds Jo's withdrawal and her return is read from each node's count of those kinds: hers are the only ones this world makes. A node is read on her withdrawal from the day's end after the one where it first held it, since a withdrawal is pushed to a node and that node derives standing from it in its own next round.\n",
        name(kim),
        name(jo)
    );

    // What happened.
    let mut minutes: Vec<f64> = did.accepted.iter().map(|(_, m)| *m).collect();
    minutes.sort_by(f64::total_cmp);
    let signed: usize = did.nominated.values().sum();
    let _ = writeln!(
        out,
        "**What happened:** Writer offered to {} of {} planned{}, and accepted by {}{}. {} nominations signed of {} planned, for {} members.",
        did.offered.len(),
        plan.recognized,
        did.last_offer.map_or_else(String::new, |t| format!(
            ", the last {:.1} hours into day {}",
            (t - x.day_at(plan.day)) as f64 / HOUR_MS as f64,
            plan.day
        )),
        did.accepted.len(),
        minutes.last().map_or_else(String::new, |m| format!(
            ", the last {m:.0} minutes after the offer"
        )),
        signed,
        plan.nominated * plan.nominators,
        did.nominated.len()
    );
    let _ = writeln!(
        out,
        "{}. {}.",
        match did.away {
            Some((at, Some(back))) => format!(
                "Kim's node was away from day {} to day {}",
                day_of(at),
                day_of(back)
            ),
            Some((at, None)) => format!(
                "Kim's node went away on day {} and wasn't back by the run's end",
                day_of(at)
            ),
            None => "Kim's node didn't go away".into(),
        },
        match did.left {
            Some((at, Some(again))) => format!(
                "Jo unsubscribed on day {} and subscribed again on day {}",
                day_of(at),
                day_of(again)
            ),
            Some((at, None)) => format!(
                "Jo unsubscribed on day {} and hadn't subscribed again by the run's end",
                day_of(at)
            ),
            None => "Jo didn't unsubscribe".into(),
        }
    );
    for line in &did.not_done {
        let _ = writeln!(out, "- {line}");
    }
    out.push('\n');

    // The preconditions: Writers before day 60, and Kim's lapse.
    let before = plan.away.0.min(plan.leave.0) - 1;
    let gone: Gone = did.left.map(|(left, again)| (jo, left, again));
    let (kims, kim_unread) = looks(x, &walks, kim, before, gone);
    let (jos, jo_unread) = looks(x, &walks, jo, before, gone);
    let kim_writer = at_day(&kims, before, Seen::Writer);
    let jo_writer = at_day(&jos, before, Seen::Writer);
    let last_away = plan.away.1 - 1;
    let kim_lapsed = at_day(&kims, last_away, Seen::Lapsed);
    let first_lapsed = kims
        .iter()
        .filter(|l| l.day >= plan.away.0 && l.seen == Seen::Lapsed)
        .map(|l| l.day)
        .min();
    let _ = writeln!(
        out,
        "**Preconditions.** At day {before}'s end, Kim is a Writer at {} of {} settled nodes and Jo at {} of {}. At day {last_away}'s end, the last before Kim's return, she is lapsed at {} of {} settled nodes{}.\n",
        kim_writer.1,
        kim_writer.0,
        jo_writer.1,
        jo_writer.0,
        kim_lapsed.1,
        kim_lapsed.0,
        first_lapsed.map_or_else(String::new, |d| format!(
            "; a node first said so at day {d}'s end"
        ))
    );

    // Lapse and return.
    let back = lapse_and_return(&kims, plan.away.1);
    let most_recognitions = x
        .days
        .values()
        .flatten()
        .map(|l| l.kinds.get(RECOGNITION).map_or(0, |h| h.records))
        .max()
        .unwrap_or(0);
    let new_recognitions = most_recognitions.saturating_sub(did.offered.len());
    let back_why = if !all_say(&kims, before, Seen::Writer) {
        Some(format!(
            "Kim wasn't a Writer at every settled node at day {before}'s end"
        ))
    } else if did.away.is_none_or(|(_, back)| back.is_none()) {
        Some("Kim's node didn't go away and come back".into())
    } else if !all_say(&kims, last_away, Seen::Lapsed) {
        Some(format!(
            "Kim's standing hadn't lapsed at every settled node by day {last_away}'s end"
        ))
    } else if back.read == 0 {
        Some("no settled node said Kim was a member again by the run's end".into())
    } else {
        None
    };
    let unread_why =
        |unread: usize| (unread > 0).then(|| format!("{unread} rows couldn't be read"));

    // Withdrawal ends it.
    let ended = withdrawal_ends_it(&jos, plan.leave.0);
    let ended_why = if !all_say(&jos, before, Seen::Writer) {
        Some(format!(
            "Jo wasn't a Writer at every settled node at day {before}'s end"
        ))
    } else if did.left.is_none_or(|(_, again)| again.is_none()) {
        Some("Jo didn't unsubscribe and subscribe again".into())
    } else if ended.read == 0 {
        Some("no settled node held a withdrawal of Jo's for a day".into())
    } else if ended.readers == 0 {
        Some("no settled node holding Jo's return said she was a Reader again".into())
    } else {
        None
    };

    // Nominations grant nothing.
    let (mut read, mut made) = (0, Vec::new());
    let mut unread = kim_unread + jo_unread;
    let mut nominated_looks = Vec::new();
    for &who in did.nominated.keys() {
        let (theirs, n) = looks(x, &walks, who, plan.day, gone);
        unread += n;
        nominated_looks.push((who, theirs));
    }
    for (who, theirs) in &nominated_looks {
        read += theirs.len();
        made.extend(
            theirs
                .iter()
                .filter(|l| l.seen == Seen::Writer)
                .map(|l| (*who, l)),
        );
    }
    let most_nominations = x
        .days
        .values()
        .flatten()
        .map(|l| l.kinds.get(NOMINATION).map_or(0, |h| h.records))
        .max()
        .unwrap_or(0);
    let nominated_why = if signed == 0 {
        Some("no nomination was signed".into())
    } else if read == 0 {
        Some("no settled view of anyone nominated".into())
    } else {
        None
    };

    let _ = writeln!(out, "| Case | Read on | Failures | Mark |");
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    let _ = writeln!(
        out,
        "| Lapse and return | {} settled views that say Kim is a member again, at a day's end from day {}{}; the most Writer offers a node held, {} of {} made | {} not a Writer, {} offers nobody made | {} |",
        back.read,
        plan.away.1,
        back.first
            .map_or_else(String::new, |d| format!(", the first at day {d}'s end")),
        most_recognitions,
        did.offered.len(),
        back.failures.len(),
        new_recognitions,
        state(
            x,
            back.failures.len() + new_recognitions,
            back_why.or_else(|| unread_why(kim_unread))
        )
    );
    let _ = writeln!(
        out,
        "| Withdrawal ends it | {} settled views of Jo at nodes holding her withdrawal since the day before, at a day's end from day {}; {} of them at nodes holding her return too, {} saying a Reader{} | {} a Writer | {} |",
        ended.read,
        plan.leave.0,
        ended.with_return,
        ended.readers,
        ended
            .first_reader
            .map_or_else(String::new, |d| format!(", the first at day {d}'s end")),
        ended.failures.len(),
        state(
            x,
            ended.failures.len(),
            ended_why.or_else(|| unread_why(jo_unread))
        )
    );
    let _ = writeln!(
        out,
        "| Nominations grant nothing | {read} settled views of the {} members nominated, at a day's end from day {}; the most nominations a node held, {most_nominations} of {signed} signed | {} a Writer | {} |\n",
        did.nominated.len(),
        plan.day,
        made.len(),
        state(
            x,
            made.len(),
            nominated_why.or_else(|| unread_why(unread - kim_unread - jo_unread))
        )
    );

    list(
        out,
        x,
        "Where Kim was a member again and not a Writer:",
        "Kim",
        &back.failures,
    );
    list(
        out,
        x,
        "Where Jo's withdrawal was held and she was still a Writer:",
        "Jo",
        &ended.failures,
    );
    if !made.is_empty() {
        let _ = writeln!(out, "Where someone nominated was a Writer:\n");
        for (who, l) in made.iter().take(LISTED) {
            let _ = writeln!(
                out,
                "- {} at day {}'s end: {}",
                name(l.node),
                l.day,
                name(*who)
            );
        }
        if made.len() > LISTED {
            let _ = writeln!(out, "- and {} more", made.len() - LISTED);
        }
        out.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(day: i64, node: usize, seen: Seen, withdrawal: bool, returned: bool) -> Look {
        Look {
            day,
            node,
            seen,
            withdrawal,
            returned,
        }
    }

    #[test]
    fn a_row_is_read_as_what_it_says() {
        let seen = |text: &str| Seen::of(Row::read(text).as_ref());
        assert_eq!(seen("writer member Some(9) None false None"), Seen::Writer);
        assert_eq!(seen("reader member Some(9) None false None"), Seen::Reader);
        assert_eq!(
            seen("founder member Some(9) Some(\"founder\") false None"),
            Seen::Member
        );
        assert_eq!(
            seen("subscriber lapsed Some(9) None false None"),
            Seen::Lapsed
        );
        assert_eq!(
            seen("visitor withdrawn Some(9) None false None"),
            Seen::Withdrawn
        );
        assert_eq!(seen("visitor never None None false None"), Seen::Other);
        assert_eq!(Seen::of(None), Seen::NoRow);
    }

    #[test]
    fn every_settled_view_must_say_it_and_there_must_be_one() {
        let looks = [
            look(59, 0, Seen::Writer, false, false),
            look(59, 1, Seen::Writer, false, false),
            look(60, 0, Seen::Writer, false, false),
            look(60, 1, Seen::Reader, false, false),
        ];
        assert_eq!(at_day(&looks, 59, Seen::Writer), (2, 2));
        assert!(all_say(&looks, 59, Seen::Writer));
        assert!(!all_say(&looks, 60, Seen::Writer));
        // Nothing read isn't everyone saying so.
        assert!(!all_say(&looks, 61, Seen::Writer));
    }

    #[test]
    fn kim_back_as_a_member_must_be_a_writer() {
        // Lapsed while away and on the day she's back; then a member again,
        // a Writer at one node and only a Reader at another.
        let looks = [
            look(94, 0, Seen::Lapsed, false, false),
            look(95, 0, Seen::Lapsed, false, false),
            look(99, 0, Seen::Writer, false, false),
            look(99, 1, Seen::Reader, false, false),
            look(100, 1, Seen::Writer, false, false),
        ];
        let r = lapse_and_return(&looks, 95);
        assert_eq!((r.read, r.first), (3, Some(99)));
        assert_eq!(r.failures, [&looks[3]]);

        // Never a member again: nothing to read, which the report calls
        // inconclusive.
        let r = lapse_and_return(&looks[..2], 95);
        assert_eq!((r.read, r.first, r.failures.len()), (0, None, 0));
    }

    #[test]
    fn jo_is_no_writer_where_her_withdrawal_is_held() {
        let looks = [
            // Before she left, and at a node that hasn't held her
            // withdrawal for a day: a Writer still, and not read.
            look(59, 0, Seen::Writer, false, false),
            look(60, 1, Seen::Writer, false, false),
            // Her withdrawal held: withdrawn.
            look(60, 0, Seen::Withdrawn, true, false),
            // Her return held too: a Reader again at one node, a Writer at
            // another, which is the failure.
            look(75, 0, Seen::Reader, true, true),
            look(75, 1, Seen::Writer, true, true),
            // Later her vouchers ran out: lapsed, no failure of this mark.
            look(95, 0, Seen::Lapsed, true, true),
        ];
        let e = withdrawal_ends_it(&looks, 60);
        assert_eq!((e.read, e.with_return, e.readers), (4, 3, 1));
        assert_eq!(e.first_reader, Some(75));
        assert_eq!(e.failures, [&looks[4]]);
    }
}
