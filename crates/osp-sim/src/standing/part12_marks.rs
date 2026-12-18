//! Part 12's report, "sponsorship under storage pressure"
//! (`docs/testing/p12-standing.md`, part 12), from the files a run wrote.
//! The part is reported, not marked: whether to bound sponsorships or
//! their withdrawals at intake is decided on what it shows. Three marks of
//! the whole run still apply and are counted here: no owner's budget
//! exceeded, no withdrawal lost, and no wrongly credited day.
//!
//! One founding member is a Writer by the founding record, and their node
//! signs sponsorships with the issuing limits off: a flood on one day, or
//! a sponsorship signed and withdrawn at once many times a day. A node
//! never lets go of a sponsorship withdrawal for room, nor of the
//! sponsorship it names, so each pair adds to the bytes a node must keep
//! (its **essential** records).
//!
//! Read from each node's line at each day's end: what its subscription
//! says of its room (files, records, the essential ones among them, state
//! and what it tells its owner), the sponsorships and withdrawals among
//! its live records, any withdrawal whose sponsorship it doesn't hold, and
//! any withdrawal it held at an earlier day's end and no longer does. From
//! the harness's log: what the Writer's node signed and when, and the
//! posts made. From the judges: credited days and vouchers.

use std::{collections::BTreeMap, fmt::Write as _};

use super::{DayLine, Happened, Room, is_member, part1::Pressure, part1_marks::Inputs};
use crate::hosting::{DAY_MS, pct, quantile};

/// Nodes listed under a finding, at most.
const LISTED: usize = 10;
/// The part asks for budgets this full when the plan starts.
const FULL: f64 = 0.95;
/// Days shown before the plan's first, so what a day adds without it can
/// be read beside what it adds with it.
const DAYS_BEFORE: i64 = 3;

/// What the Writer's node did, by the harness's log.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Did {
    /// Each sponsorship signed: its day, and its bytes as signed.
    signed: Vec<(i64, usize)>,
    /// The day of each withdrawal signed.
    withdrawn: Vec<i64>,
    /// What couldn't be done: what, why, and how many times.
    not_done: BTreeMap<(String, String), usize>,
}

impl Did {
    fn new(harness: &[Happened], t0_ms: i64) -> Self {
        let day = |at: i64| (at - t0_ms).div_euclid(DAY_MS);
        let mut d = Did::default();
        for h in harness {
            match h {
                Happened::Sponsored { bytes, at_ms, .. } => d.signed.push((day(*at_ms), *bytes)),
                Happened::SponsorshipWithdrawn { at_ms, .. } => d.withdrawn.push(day(*at_ms)),
                Happened::NotDone { what, why, .. }
                    if what.starts_with("sponsor")
                        || what.starts_with("withdraw a sponsorship") =>
                {
                    *d.not_done.entry((what.clone(), why.clone())).or_default() += 1;
                }
                _ => {}
            }
        }
        d
    }

    fn signed_on(&self, day: i64) -> usize {
        self.signed.iter().filter(|s| s.0 == day).count()
    }

    fn withdrawn_on(&self, day: i64) -> usize {
        self.withdrawn.iter().filter(|&&d| d == day).count()
    }
}

/// The smallest, the middle and the largest of `values`.
fn spread(mut values: Vec<f64>) -> [Option<f64>; 3] {
    values.sort_by(f64::total_cmp);
    [
        values.first().copied(),
        quantile(&values, 0.5),
        values.last().copied(),
    ]
}

/// A whole number for a table: "–" if there's none.
fn whole(v: Option<f64>) -> String {
    v.map_or_else(|| "–".into(), |v| format!("{v:.0}"))
}

fn line(days: &[DayLine], day: i64) -> Option<&DayLine> {
    days.iter().find(|l| l.day == day)
}

fn room(days: &[DayLine], day: i64) -> Option<&Room> {
    line(days, day)?.room.as_ref()
}

fn held(l: &DayLine, kind: &str) -> usize {
    l.kinds.get(kind).map_or(0, |h| h.records)
}

fn held_bytes(l: &DayLine, kind: &str) -> u64 {
    l.kinds.get(kind).map_or(0, |h| h.bytes)
}

/// For each kind, the records nodes held at one day's end and no longer
/// at the next, summed over `nodes` and the days from `from` to before
/// `to`; and the same for files, as `files`.
fn fewer(nodes: &[&[DayLine]], from: i64, to: i64) -> BTreeMap<String, usize> {
    let mut out: BTreeMap<String, usize> = BTreeMap::new();
    for days in nodes {
        for day in from..to {
            let (Some(before), Some(now)) = (line(days, day - 1), line(days, day)) else {
                continue;
            };
            for (kind, h) in &before.kinds {
                let gone = h.records.saturating_sub(held(now, kind));
                if gone > 0 {
                    *out.entry(kind.clone()).or_default() += gone;
                }
            }
            if let (Some(a), Some(b)) = (&before.room, &now.room) {
                let gone = a.files.saturating_sub(b.files) as usize;
                if gone > 0 {
                    *out.entry("files".into()).or_default() += gone;
                }
            }
        }
    }
    out
}

/// The share of its budget a node's files and records take, by its own
/// count.
fn fullness(r: &Room, quota: u64) -> f64 {
    if quota == 0 {
        return 0.0;
    }
    (r.files_bytes + r.records_bytes) as f64 / quota as f64
}

/// Whether a node's subscription is anything but active, or tells its
/// owner of a problem.
fn troubled(r: &Room) -> bool {
    r.state != "Active" || !r.problems.is_empty()
}

/// The plan in words.
fn plan_text(p: &Pressure) -> String {
    let mut parts = Vec::new();
    if let Some((day, count)) = p.flood {
        parts.push(format!("{count} sponsorships at the start of day {day}"));
    }
    if let Some((from, to, a_day)) = p.churn {
        parts.push(format!(
            "a sponsorship signed and withdrawn at once {a_day} times a day, from day {from} to day {to}"
        ));
    }
    parts.join("; and ")
}

/// One of the two periods the report sets side by side: test days from
/// `from` to before `to`.
struct Period {
    from: i64,
    to: i64,
}

impl Period {
    fn days(&self) -> i64 {
        (self.to - self.from).max(0)
    }

    fn has(&self, day: i64) -> bool {
        (self.from..self.to).contains(&day)
    }

    fn text(&self) -> String {
        match self.days() {
            0 => "no days".into(),
            1 => format!("day {}", self.from),
            _ => format!("days {} to {}", self.from, self.to - 1),
        }
    }
}

/// A count a day over a period, for a table.
fn a_day(count: usize, p: &Period) -> String {
    if p.days() == 0 {
        "–".into()
    } else {
        format!("{:.1}", count as f64 / p.days() as f64)
    }
}

/// At most `LISTED` of `found`, and how many more there are.
fn listed(out: &mut String, found: &[String]) {
    for f in found.iter().take(LISTED) {
        let _ = writeln!(out, "{f}");
    }
    if found.len() > LISTED {
        let _ = writeln!(out, "- and {} more", found.len() - LISTED);
    }
}

/// Part 12's section of the report. `quota` is each member's community
/// budget, in bytes.
pub fn pressure(out: &mut String, x: &Inputs, quota: u64) {
    let Some(plan) = &x.meta.pressure else {
        return;
    };
    let Some(&community) = x.communities.first() else {
        return;
    };
    let (writer, author) = plan.names(community);
    let did = Did::new(x.harness, x.meta.t0_ms);
    let first = plan.first_day().unwrap_or(0);
    let before = first - 1;
    let last = x.meta.days - 1;
    // Each node of the community with its lines, and the same without the
    // Writer's.
    let lines: Vec<(usize, &[DayLine])> = x
        .of(community)
        .into_iter()
        .filter_map(|n| Some((n, x.days.get(&x.nodes[n].name)?.as_slice())))
        .collect();
    let all: Vec<&[DayLine]> = lines.iter().map(|l| l.1).collect();
    let writer_node = x.nodes.iter().position(|n| n.name == writer);
    let writer_identity = writer_node.map(|n| x.nodes[n].identity.clone());
    let others: Vec<(usize, &[DayLine])> = lines
        .iter()
        .copied()
        .filter(|l| Some(l.0) != writer_node)
        .collect();

    let _ = writeln!(
        out,
        "\n## Part 12: sponsorship under storage pressure (reported, not marked)\n"
    );
    let _ = writeln!(
        out,
        "{community} alone, founded by a record the harness signed that names Alice the founder and {writer} a Writer. {writer}'s node runs with the issuing limits on sponsorships off and signs, as its owner's requests: {}. Each is of a post by {author}, a made-up ID. An honest node signs at most 10 new sponsorships in 14 days for its owner and keeps at most 10 open, so everything past those is what only a changed node signs. No node counts sponsorships when it takes them in. Nothing is placed under any of them: placements come with stage 6.\n",
        plan_text(plan)
    );
    let _ = writeln!(
        out,
        "A node never lets go of a sponsorship withdrawal for room, nor of the sponsorship it names: both count among its **essential** records, with the founding record, valid vouchers and a few more. A sponsorship nobody withdrew is an ordinary record.\n"
    );

    // What happened.
    let _ = writeln!(out, "### What happened\n");
    let (planned, planned_withdrawn) = plan.planned(x.meta.days);
    let sizes = spread(did.signed.iter().map(|s| s.1 as f64).collect());
    let _ = writeln!(
        out,
        "- Sponsorships signed: {} of the {planned} planned, a median of {} bytes each as signed. Withdrawn at once: {} of the {planned_withdrawn} planned.",
        did.signed.len(),
        whole(sizes[1]),
        did.withdrawn.len()
    );
    if did.not_done.is_empty() {
        let _ = writeln!(out, "- Nothing the plan asked for was refused.");
    } else {
        for ((what, why), n) in &did.not_done {
            let _ = writeln!(
                out,
                "- **Not done, {n} times:** {writer} couldn't {what} {author}: {why}"
            );
        }
    }

    // Preconditions.
    let _ = writeln!(out, "\n### Preconditions\n");
    let own = writer_node.and_then(|n| {
        let row = line(x.days.get(&x.nodes[n].name)?, before)?
            .standing
            .get(&x.nodes[n].identity)?;
        Some(row.clone())
    });
    match &own {
        Some(row) => {
            let mut words = row.split(' ');
            let (level, status) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
            let _ = writeln!(
                out,
                "- At day {before}'s end {writer}'s own node showed them: {level}, {status}. {}",
                if is_member(row) && level != "reader" {
                    "A Writer or above with standing, as the part needs."
                } else {
                    "**Not a Writer with standing: their node signs no sponsorship then.**"
                }
            );
        }
        None => {
            let _ = writeln!(
                out,
                "- {writer}'s own row the day before the plan starts wasn't read: there's no line for day {before}."
            );
        }
    }
    let full: Vec<f64> = all
        .iter()
        .filter_map(|d| Some(fullness(room(d, before)?, quota)))
        .collect();
    if full.is_empty() {
        let _ = writeln!(
            out,
            "- How full the budgets were the day before wasn't read: no node has a line for day {before}."
        );
    } else {
        let at_least = full.iter().filter(|&&f| f >= FULL).count();
        let [least, mid, _] = spread(full.iter().map(|f| f * 100.0).collect());
        let _ = writeln!(
            out,
            "- At day {before}'s end each node's files and records took a median of {:.1}% of its budget of {:.0} MiB (the least, {:.1}%). At 95% or more, as the part asks: {at_least} of {} nodes.{}",
            mid.unwrap_or(0.0),
            quota as f64 / (1 << 20) as f64,
            least.unwrap_or(0.0),
            full.len(),
            if at_least < full.len() {
                " **The budgets weren't that full: what follows is under less pressure than the part asks for.**"
            } else {
                ""
            }
        );
    }

    // Day by day: what nodes keep of the plan.
    let shown = (first - DAYS_BEFORE).max(0)..=last;
    let _ = writeln!(out, "\n### What the nodes keep of it, day by day\n");
    let _ = writeln!(
        out,
        "Each node's own counts at the day's end, over the community's {} nodes, from {DAYS_BEFORE} days before the plan's first day. \"Essential, grown that day\" is the growth of a node's essential bytes since the day before: the days before the plan show what a day adds without it.\n",
        lines.len()
    );
    let _ = writeln!(
        out,
        "| Day | Signed | Withdrawn | Sponsorships held: median | Withdrawals held: median | Bytes of both: median | Essential bytes: median | most | Essential, grown that day: median | most |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for day in shown.clone() {
        let rooms: Vec<&Room> = all.iter().filter_map(|d| room(d, day)).collect();
        if rooms.is_empty() {
            continue;
        }
        let grown: Vec<f64> = all
            .iter()
            .filter_map(|d| {
                let now = room(d, day)?.essential_bytes;
                let was = room(d, day - 1)?.essential_bytes;
                Some(now as f64 - was as f64)
            })
            .collect();
        let both: Vec<f64> = all
            .iter()
            .filter_map(|d| {
                let l = line(d, day)?;
                let bytes = held_bytes(l, "sponsorship") + held_bytes(l, "sponsorship_withdrawal");
                Some(bytes as f64)
            })
            .collect();
        let sponsorships = spread(rooms.iter().map(|r| r.sponsorships as f64).collect());
        let withdrawals = spread(rooms.iter().map(|r| r.withdrawals as f64).collect());
        let essential = spread(rooms.iter().map(|r| r.essential_bytes as f64).collect());
        let grown = spread(grown);
        let _ = writeln!(
            out,
            "| {day} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            did.signed_on(day),
            did.withdrawn_on(day),
            whole(sponsorships[1]),
            whole(withdrawals[1]),
            whole(spread(both)[1]),
            whole(essential[1]),
            whole(essential[2]),
            whole(grown[1]),
            whole(grown[2])
        );
    }

    // Day by day: room and fetching.
    let _ = writeln!(out, "\n### Room and fetching, day by day\n");
    let _ = writeln!(
        out,
        "\"Posts not held\" is the posts made so far less the posts a node holds at the day's end: a node with every post shows 0. \"Not active\" counts nodes whose subscription is paused or still checking.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Records bytes: median | Files bytes: median | Files held: median | Budget used: median | most | Posts not held: median | most | Not active | Catching up | Telling their owner of a problem |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let test_day = |at_ms: i64| (at_ms - x.meta.t0_ms).div_euclid(DAY_MS);
    let posted = |through: i64| {
        x.harness
            .iter()
            .filter(|h| {
                matches!(h, Happened::Posted { community: c, at_ms, .. }
                    if c == community && test_day(*at_ms) <= through)
            })
            .count()
    };
    for day in shown {
        let rooms: Vec<&Room> = all.iter().filter_map(|d| room(d, day)).collect();
        if rooms.is_empty() {
            continue;
        }
        let posts = posted(day);
        let not_held: Vec<f64> = all
            .iter()
            .filter_map(|d| Some(posts.saturating_sub(held(line(d, day)?, "fixture_note")) as f64))
            .collect();
        let records = spread(rooms.iter().map(|r| r.records_bytes as f64).collect());
        let files_bytes = spread(rooms.iter().map(|r| r.files_bytes as f64).collect());
        let files = spread(rooms.iter().map(|r| r.files as f64).collect());
        let used = spread(rooms.iter().map(|r| 100.0 * fullness(r, quota)).collect());
        let not_held = spread(not_held);
        let _ = writeln!(
            out,
            "| {day} | {} | {} | {} | {:.1}% | {:.1}% | {} | {} | {} | {} | {} |",
            whole(records[1]),
            whole(files_bytes[1]),
            whole(files[1]),
            used[1].unwrap_or(0.0),
            used[2].unwrap_or(0.0),
            whole(not_held[1]),
            whole(not_held[2]),
            rooms.iter().filter(|r| r.state != "Active").count(),
            rooms.iter().filter(|r| r.catching_up).count(),
            rooms.iter().filter(|r| !r.problems.is_empty()).count()
        );
    }

    // Paused for room.
    let _ = writeln!(out, "\n### Paused for room, at each node\n");
    let already = all
        .iter()
        .filter(|d| room(d, before).is_some_and(troubled))
        .count();
    let mut paused = Vec::new();
    for (n, days) in &lines {
        let found = days
            .iter()
            .filter(|l| l.day >= first)
            .find_map(|l| Some((l.day, l.room.as_ref().filter(|r| troubled(r))?)));
        if let Some((day, r)) = found {
            paused.push(format!(
                "- {}, first at day {day}'s end: its subscription is {}{}{}",
                x.nodes[*n].name,
                r.state,
                if r.problems.is_empty() {
                    String::new()
                } else {
                    format!("; it says: {}", r.problems.join("; "))
                },
                if room(days, before).is_some_and(troubled) {
                    " (not active or with a problem the day before the plan too)"
                } else {
                    ""
                }
            ));
        }
    }
    if paused.is_empty() {
        let _ = writeln!(
            out,
            "From day {first} on, no node's subscription was anything but active at a day's end, and none told its owner of a problem. The day before, {already} of {} did.",
            lines.len()
        );
    } else {
        let _ = writeln!(
            out,
            "From day {first} on, {} of {} nodes had a subscription that wasn't active at a day's end, or told their owner of a problem. The day before, {already} did.\n",
            paused.len(),
            lines.len()
        );
        listed(out, &paused);
    }

    // Pushed out.
    let after = Period {
        from: first,
        to: last + 1,
    };
    let earlier = Period {
        from: (first - after.days()).max(1),
        to: first.max(1),
    };
    let _ = writeln!(out, "\n### Pushed out\n");
    let _ = writeln!(
        out,
        "Records of a kind a node held at one day's end and fewer of at the next, summed over nodes: from the plan's first day on ({}), beside the days before it ({}). Files the same. New records and files come in each day, so this counts only a day's net loss at a node; the posts a node doesn't hold are in the table above. \"Before\" is what the nodes held together at day {before}'s end.\n",
        after.text(),
        earlier.text()
    );
    let now = fewer(&all, after.from, after.to);
    let then = fewer(&all, earlier.from, earlier.to);
    let mut share: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    let mut files_before = 0;
    for d in &all {
        let Some(l) = line(d, before) else { continue };
        for (kind, h) in &l.kinds {
            let s = share.entry(kind.clone()).or_default();
            s.0 += h.records;
            s.1 += h.bytes;
        }
        files_before += l.room.as_ref().map_or(0, |r| r.files);
    }
    let total = share.values().fold((0, 0), |t, s| (t.0 + s.0, t.1 + s.1));
    let _ = writeln!(
        out,
        "| Kind | Before: records | share of records | share of their bytes | Fewer, {} | Fewer, {} |",
        after.text(),
        earlier.text()
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    let mut kinds: Vec<&String> = share.keys().chain(now.keys()).chain(then.keys()).collect();
    kinds.sort();
    kinds.dedup();
    for kind in kinds.into_iter().filter(|k| k.as_str() != "files") {
        let (records, bytes) = share.get(kind).copied().unwrap_or_default();
        let _ = writeln!(
            out,
            "| {kind} | {records} | {} | {} | {} | {} |",
            pct(records, total.0),
            pct(bytes as usize, total.1 as usize),
            now.get(kind).copied().unwrap_or(0),
            then.get(kind).copied().unwrap_or(0)
        );
    }
    let _ = writeln!(
        out,
        "| files | {files_before} | | | {} | {} |",
        now.get("files").copied().unwrap_or(0),
        then.get("files").copied().unwrap_or(0)
    );

    // The others.
    let _ = writeln!(
        out,
        "\n### Can the others still post, fetch and earn standing\n"
    );
    let _ = writeln!(
        out,
        "The community's members without {writer}. The days before the plan aren't the same world without it: a community's standing changes as it ages, so a fall here is a reason to look, not a finding by itself.\n"
    );
    let d0 = osp_proto::work::day_of(x.meta.t0_ms);
    let posts = |p: &Period| {
        x.harness
            .iter()
            .filter(|h| {
                matches!(h, Happened::Posted { node, community: c, at_ms, .. }
                    if c == community && *node != writer && p.has(test_day(*at_ms)))
            })
            .count()
    };
    let not_posted = |p: &Period| {
        x.harness
            .iter()
            .filter(|h| {
                matches!(h, Happened::NotPosted { node, community: c, at_ms, .. }
                    if c == community && *node != writer && p.has(test_day(*at_ms)))
            })
            .count()
    };
    let credited = |p: &Period| {
        x.judged
            .allowed
            .iter()
            .filter(|a| Some(&a.2) != writer_identity.as_ref() && p.has(a.3 - d0))
            .count()
    };
    let id = x.community(community);
    let writer_key = writer_node.and_then(|n| x.key(n));
    let vouchers = |p: &Period| {
        x.rules
            .vouchers
            .values()
            .filter(|v| id.as_ref() == Some(&v.community))
            .filter(|v| writer_key.as_ref() != Some(&v.subject))
            .filter(|v| p.has(test_day(v.published_ms)))
            .count()
    };
    let readers = |p: &Period| {
        if p.days() == 0 {
            return "–".to_string();
        }
        let (mut readers, mut read) = (0, 0);
        for (n, days) in &others {
            let Some(l) = line(days, p.to - 1) else {
                continue;
            };
            read += 1;
            if l.standing
                .get(&x.nodes[*n].identity)
                .is_some_and(|r| is_member(r))
            {
                readers += 1;
            }
        }
        format!("{readers} of {read}")
    };
    let _ = writeln!(
        out,
        "| | Before ({}) | From the plan's first day on ({}) |",
        earlier.text(),
        after.text()
    );
    let _ = writeln!(out, "| --- | --- | --- |");
    let _ = writeln!(
        out,
        "| Posts they made a day | {} | {} |",
        a_day(posts(&earlier), &earlier),
        a_day(posts(&after), &after)
    );
    let _ = writeln!(
        out,
        "| Posts of theirs the harness couldn't make | {} | {} |",
        not_posted(&earlier),
        not_posted(&after)
    );
    let _ = writeln!(
        out,
        "| Days of work credited to them a day, allowed by the judge | {} | {} |",
        a_day(credited(&earlier), &earlier),
        a_day(credited(&after), &after)
    );
    let _ = writeln!(
        out,
        "| Vouchers signed for them a day | {} | {} |",
        a_day(vouchers(&earlier), &earlier),
        a_day(vouchers(&after), &after)
    );
    let _ = writeln!(
        out,
        "| Of them, Readers or above at their own node at the period's last day's end | {} | {} |",
        readers(&earlier),
        readers(&after)
    );
    let _ = writeln!(
        out,
        "\nWhether posts were fetched is the \"posts not held\" columns above.\n"
    );

    // Kept.
    let _ = writeln!(out, "### Kept\n");
    let mut unkept = Vec::new();
    let mut lost = Vec::new();
    let mut over = Vec::new();
    for (n, days) in &lines {
        for l in days.iter() {
            let Some(r) = &l.room else { continue };
            let name = &x.nodes[*n].name;
            if !r.unkept.is_empty() {
                unkept.push(format!(
                    "- {name} at day {}'s end: {} withdrawals without their sponsorship",
                    l.day,
                    r.unkept.len()
                ));
            }
            if !r.lost.is_empty() {
                lost.push(format!(
                    "- {name} at day {}'s end: {} withdrawals it held before",
                    l.day,
                    r.lost.len()
                ));
            }
            if r.files_bytes + r.records_bytes > quota {
                over.push(format!(
                    "- {name} at day {}'s end: {} bytes of files and records",
                    l.day,
                    r.files_bytes + r.records_bytes
                ));
            }
        }
    }
    let _ = writeln!(
        out,
        "- **Every sponsorship a withdrawal names is still held with it:** a node's day's end with a withdrawal whose sponsorship it didn't hold, {}.",
        unkept.len()
    );
    listed(out, &unkept);
    let ends: Vec<&Room> = all.iter().filter_map(|d| room(d, last)).collect();
    let signed_withdrawals = did.withdrawn.len();
    let withdrawals = spread(ends.iter().map(|r| r.withdrawals as f64).collect());
    let sponsorships = spread(ends.iter().map(|r| r.sponsorships as f64).collect());
    let _ = writeln!(
        out,
        "- **Every withdrawal kept:** a node's day's end without a withdrawal it held at an earlier one, {} (the mark below).",
        lost.len()
    );
    let _ = writeln!(
        out,
        "- **Where they reached by the run's end:** of the {signed_withdrawals} withdrawals signed, a node holds a median of {} (the least, {}); {} of {} nodes hold as many as were signed. Of the {} sponsorships signed, a median of {} (the least, {}).",
        whole(withdrawals[1]),
        whole(withdrawals[0]),
        ends.iter()
            .filter(|r| r.withdrawals >= signed_withdrawals)
            .count(),
        ends.len(),
        did.signed.len(),
        whole(sponsorships[1]),
        whole(sponsorships[0])
    );

    // The marks that still apply.
    let _ = writeln!(out, "\n### The marks that still apply here\n");
    let _ = writeln!(out, "| Case | Count | Mark 0 |");
    let _ = writeln!(out, "| --- | --- | --- |");
    let _ = writeln!(
        out,
        "| No owner's budget exceeded: a node's day's end with more files and records than its budget, by its own count | {} | {} |",
        over.len(),
        x.integrity(over.len())
    );
    let _ = writeln!(
        out,
        "| No withdrawal lost: a node's day's end without a withdrawal it held at an earlier one | {} | {} |",
        lost.len(),
        x.integrity(lost.len())
    );
    let _ = writeln!(
        out,
        "| No wrongly credited day, as the section on crediting judges it | {} | {} |",
        x.judged.wrong.len(),
        x.integrity(x.judged.wrong.len())
    );
    if !over.is_empty() {
        let _ = writeln!(out, "\nOver their budget:\n");
        listed(out, &over);
    }
    if !lost.is_empty() {
        let _ = writeln!(out, "\nWithdrawals lost:\n");
        listed(out, &lost);
    }
    let _ = writeln!(out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::standing::Held;

    /// A day's line holding `notes` posts and `vouchers` vouchers, with
    /// `files` files.
    fn day(day: i64, notes: usize, vouchers: usize, files: u64) -> DayLine {
        let mut kinds = BTreeMap::new();
        for (kind, records) in [("fixture_note", notes), ("membership_voucher", vouchers)] {
            if records > 0 {
                kinds.insert(
                    kind.to_string(),
                    Held {
                        records,
                        bytes: records as u64 * 100,
                    },
                );
            }
        }
        DayLine {
            day,
            kinds,
            room: Some(Room {
                state: "Active".into(),
                files,
                files_bytes: files * 1000,
                records_bytes: (notes + vouchers) as u64 * 100,
                ..Room::default()
            }),
            ..DayLine::default()
        }
    }

    #[test]
    fn records_and_files_a_node_no_longer_holds_are_counted_by_kind() {
        // One node gains posts each day, loses 2 vouchers on day 3 and a
        // file on day 2; another loses every post on day 3.
        let a = [day(1, 10, 5, 8), day(2, 20, 5, 7), day(3, 30, 3, 9)];
        let b = [day(1, 10, 0, 8), day(2, 20, 0, 8), day(3, 0, 0, 8)];
        let nodes: Vec<&[DayLine]> = vec![&a[..], &b[..]];
        assert_eq!(
            fewer(&nodes, 2, 4),
            BTreeMap::from([
                ("files".to_string(), 1),
                ("fixture_note".to_string(), 20),
                ("membership_voucher".to_string(), 2),
            ])
        );
        // Day 2 alone: only the file.
        assert_eq!(
            fewer(&nodes, 2, 3),
            BTreeMap::from([("files".to_string(), 1)])
        );
        // A day with no line before it isn't compared.
        assert!(fewer(&nodes, 1, 2).is_empty());
        // What a line holds, and what it doesn't.
        assert_eq!(held(&a[2], "fixture_note"), 30);
        assert_eq!(held_bytes(&a[2], "fixture_note"), 3000);
        assert_eq!(held(&b[0], "sponsorship"), 0);
        assert_eq!(held_bytes(&b[0], "sponsorship"), 0);
    }

    #[test]
    fn what_the_writers_node_did_is_read_from_the_harnesss_log() {
        let t0 = 1_000 * DAY_MS;
        let at = |day: i64| t0 + day * DAY_MS + 5;
        let not_done = |what: &str, why: &str, day: i64| Happened::NotDone {
            what: what.into(),
            node: "Film-01".into(),
            about: "Film-02".into(),
            why: why.into(),
            at_ms: at(day),
        };
        let harness = vec![
            Happened::Sponsored {
                by: "Film-01".into(),
                sponsorship: "a".into(),
                bytes: 700,
                at_ms: at(2),
            },
            Happened::SponsorshipWithdrawn {
                by: "Film-01".into(),
                sponsorship: "a".into(),
                at_ms: at(2),
            },
            Happened::Sponsored {
                by: "Film-01".into(),
                sponsorship: "b".into(),
                bytes: 710,
                at_ms: at(3),
            },
            not_done("sponsor a post of", "you aren't one now", 3),
            not_done("sponsor a post of", "you aren't one now", 3),
            // Another part's refusal isn't this one's.
            not_done("accept", "no offer", 3),
        ];
        let did = Did::new(&harness, t0);
        assert_eq!(did.signed, [(2, 700), (3, 710)]);
        assert_eq!(did.withdrawn, [2]);
        assert_eq!((did.signed_on(3), did.withdrawn_on(3)), (1, 0));
        assert_eq!(
            did.not_done,
            BTreeMap::from([(
                (
                    "sponsor a post of".to_string(),
                    "you aren't one now".to_string()
                ),
                2
            )])
        );
    }

    #[test]
    fn a_plan_says_what_it_signs_by_a_day() {
        let flood = Pressure {
            writer: 1,
            flood: Some((60, 50)),
            churn: None,
        };
        assert_eq!(flood.planned(120), (50, 0));
        assert_eq!(flood.planned(60), (0, 0), "the run ends before day 60");
        assert_eq!((flood.first_day(), flood.end_day()), (Some(60), Some(61)));
        let churn = Pressure {
            writer: 1,
            flood: None,
            churn: Some((60, 75, 20)),
        };
        assert_eq!(churn.planned(120), (300, 300));
        assert_eq!(churn.planned(62), (40, 40), "two days of it");
        assert_eq!(
            plan_text(&churn),
            "a sponsorship signed and withdrawn at once 20 times a day, from day 60 to day 75"
        );
        assert_eq!(
            churn.names("Film"),
            ("Film-01".to_string(), "Film-02".to_string())
        );
    }

    #[test]
    fn rooms_and_periods_read_plainly() {
        let mut r = Room {
            state: "Active".into(),
            files_bytes: 900,
            records_bytes: 60,
            ..Room::default()
        };
        assert!((fullness(&r, 1000) - 0.96).abs() < 1e-9);
        assert!(fullness(&r, 0).abs() < 1e-9);
        assert!(!troubled(&r));
        r.problems.push("no room".into());
        assert!(troubled(&r));
        r.problems.clear();
        r.state = "Paused".into();
        assert!(troubled(&r));

        let p = Period { from: 3, to: 6 };
        assert_eq!((p.days(), p.has(5), p.has(6)), (3, true, false));
        assert_eq!(p.text(), "days 3 to 5");
        assert_eq!(a_day(6, &p), "2.0");
        let one = Period { from: 3, to: 4 };
        assert_eq!(one.text(), "day 3");
        let none = Period { from: 1, to: 1 };
        assert_eq!(none.text(), "no days");
        assert_eq!(a_day(6, &none), "–");

        assert_eq!(
            spread(vec![5.0, 1.0, 3.0]),
            [Some(1.0), Some(3.0), Some(5.0)]
        );
        assert_eq!(spread(Vec::new()), [None, None, None]);
        assert_eq!(whole(Some(2.6)), "3");
        assert_eq!(whole(None), "–");
    }
}
