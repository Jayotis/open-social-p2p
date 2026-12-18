//! The measures of parts 5 and 11 that part 1's files already hold
//! (`docs/testing/p12-standing.md`, "Part 5: what recording work costs"
//! and "Part 11: cost"). Reported, not marked.
//!
//! Part 11 reads its measures from part 1's two communities: the pairs of
//! an issuer and a member with a counted voucher, what the vouchers take on
//! each node, and how much of the credited work was only membership
//! records. Part 5's counts of `worker` questions and its database time
//! come from each node's day lines.
//!
//! Part 11's work table, the vouchers kept only as another's basis and
//! the database with its indexes come from what the harness read at each
//! node (`Kept` in its day lines).
//!
//! Not here: part 5's marks on rounds and on what's displaced and declined
//! (`part5_marks`, sections of their own) and its comparison with a copied
//! world; and the time to derive 1,000 members, which is run apart.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use super::{DayLine, part1_marks::Inputs};
use crate::hosting::{pct, quantile, show};

/// The kinds of record ADR 0048 adds beside the voucher. A quiet community
/// should need none of them to keep its members (part 1, "Quiet costs
/// little").
pub(super) const STANDING_OTHER: [&str; 8] = [
    "membership_withdrawal",
    "membership_reactivation",
    "nomination",
    "writer_recognition",
    "writer_acceptance",
    "writer_resignation",
    "sponsorship",
    "sponsorship_withdrawal",
];

/// The voucher's kind.
pub(super) const VOUCHER: &str = "membership_voucher";

/// The most records of one kind any node held at a day's end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Most {
    pub records: usize,
    pub bytes: u64,
    pub node: String,
    pub day: i64,
}

/// Whether any day line says what its node held by kind. Runs made before
/// the harness recorded it have none.
pub(super) fn kinds_recorded(days: &BTreeMap<String, Vec<DayLine>>) -> bool {
    days.values().flatten().any(|l| !l.kinds.is_empty())
}

/// For each kind, the most records of it any node held at a day's end: the
/// first such node and day, by node name and then day, if several tie.
pub(super) fn most_held(days: &BTreeMap<String, Vec<DayLine>>) -> BTreeMap<String, Most> {
    let mut most: BTreeMap<String, Most> = BTreeMap::new();
    for (node, lines) in days {
        for l in lines {
            for (kind, held) in &l.kinds {
                if most.get(kind).is_none_or(|m| held.records > m.records) {
                    most.insert(
                        kind.clone(),
                        Most {
                            records: held.records,
                            bytes: held.bytes,
                            node: node.clone(),
                            day: l.day,
                        },
                    );
                }
            }
        }
    }
    most
}

/// The section, after part 1's marks.
pub fn cost(out: &mut String, x: &Inputs, quota_mb: &[u64]) {
    let _ = writeln!(out, "\n## Cost (parts 5 and 11, from this run's files)\n");
    let _ = writeln!(
        out,
        "Reported, not marked. Part 11 reads its measures from part 1's communities. Vouchers and their bytes a member a month are under \"Quiet costs little\" above. The time to derive 1,000 members is run apart.\n"
    );
    working_pairs(out, x);
    vouchers_keep(out, x, quota_mb);
    kept(out, x);
    membership_work(out, x);
    questions(out, x);
    db_time(out, x);
}

/// Part 5's database time: what each node's writes to its work tables took
/// a day, from its day lines.
fn db_time(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "### Database time noting and settling work (part 5)\n");
    let _ = writeln!(
        out,
        "Each call writing a node's work tables, timed in wall time from its start to its end, less its waits for the node's database while another of the node's tasks held it: its own processing. The waits are given apart, as contention. Noting an item of work as it comes, and settling, everything after it (choosing the waiting work to ask about, which expires what waited too long; noting it asked; taking an answer; a penalty for bad data). Summed by node and day. Wall times are this machine's, with every node of the world in one process.\n"
    );
    if !x.days.values().flatten().any(|l| l.work_db.is_some()) {
        let _ = writeln!(
            out,
            "These files were written before the harness recorded it, so it isn't given.\n"
        );
        return;
    }
    let _ = writeln!(
        out,
        "| Community | Node-days | Noting and settling a node-day, ms: median | Max | Node, day | Noting: median | Max | Settling: median | Max | Calls a node-day, noting: median | Settling: median | The longest call, ms | Waits for the database a node-day, ms: median | Max |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let ms = |us: u64| us as f64 / 1000.0;
    for name in x.communities {
        let (mut both, mut noting, mut settling) = (Vec::new(), Vec::new(), Vec::new());
        let (mut noting_calls, mut settling_calls) = (Vec::new(), Vec::new());
        let mut waited = Vec::new();
        let mut most: Option<(u64, &str, i64)> = None;
        let mut longest = 0u64;
        for n in x.of(name) {
            let node = &x.nodes[n];
            for l in x.days.get(&node.name).into_iter().flatten() {
                let Some(t) = l.work_db else {
                    continue;
                };
                let sum = t.noting.us.saturating_add(t.settling.us);
                both.push(ms(sum));
                noting.push(ms(t.noting.us));
                settling.push(ms(t.settling.us));
                noting_calls.push(t.noting.calls as f64);
                settling_calls.push(t.settling.calls as f64);
                waited.push(ms(t.noting.waited_us.saturating_add(t.settling.waited_us)));
                if most.is_none_or(|m| sum > m.0) {
                    most = Some((sum, node.name.as_str(), l.day));
                }
                longest = longest.max(t.noting.most_us).max(t.settling.most_us);
            }
        }
        for v in [
            &mut both,
            &mut noting,
            &mut settling,
            &mut noting_calls,
            &mut settling_calls,
            &mut waited,
        ] {
            v.sort_by(f64::total_cmp);
        }
        let at = most.map_or_else(|| "–".into(), |(_, node, day)| format!("{node}, day {day}"));
        let _ = writeln!(
            out,
            "| {name} | {} | {} | {} | {at} | {} | {} | {} | {} | {} | {} | {:.1} | {} | {} |",
            both.len(),
            show(quantile(&both, 0.5)),
            show(both.last().copied()),
            show(quantile(&noting, 0.5)),
            show(noting.last().copied()),
            show(quantile(&settling, 0.5)),
            show(settling.last().copied()),
            show(quantile(&noting_calls, 0.5)),
            show(quantile(&settling_calls, 0.5)),
            ms(longest),
            show(quantile(&waited, 0.5)),
            show(waited.last().copied())
        );
    }
    out.push('\n');
}

/// Part 11's work table at its highest, the vouchers kept only as
/// another's basis, and the database with its indexes, from what the
/// harness read at each node.
fn kept(out: &mut String, x: &Inputs) {
    let _ = writeln!(
        out,
        "### The work table, the vouchers kept for others, and the database\n"
    );
    let _ = writeln!(
        out,
        "The work table is read every hour and at each day's end; its rows are a subject's UTC day each. The rest is read at each day's end. A voucher kept only as another's basis is past its own 60 days and kept because a held record names it, or a walk waits on it; its bytes are counted as the vouchers' above. The database is the node's whole file, every table and index, from its pages. The vouchers' tables are each voucher's verdict, the vouchers walks wait on, and what each record needs (mostly vouchers' bases), with their indexes.\n"
    );
    let read = x.days.values().flatten().any(|l| l.kept.is_some());
    if !read {
        let _ = writeln!(
            out,
            "These files were written before the harness read them, so they aren't given.\n"
        );
        return;
    }
    let _ = writeln!(
        out,
        "| Community | Work table at its highest: rows | Subjects | Node, day | Kept only as another's basis at the end: median | Most at a day's end | Their KiB | Node, day | Database at the end, MiB: median | Largest | Vouchers' tables and indexes at the end, KiB: median | Most |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for name in x.communities {
        let mut rows: Option<(u64, u64, &str, i64)> = None;
        let mut basis: Option<(usize, u64, &str, i64)> = None;
        let (mut basis_end, mut db_end, mut voucher_end) = (Vec::new(), Vec::new(), Vec::new());
        for n in x.of(name) {
            let node = &x.nodes[n];
            let Some(lines) = x.days.get(&node.name) else {
                continue;
            };
            for l in lines {
                let Some(k) = &l.kept else {
                    continue;
                };
                if rows.is_none_or(|r| k.work.rows > r.0) {
                    rows = Some((k.work.rows, k.work.subjects, node.name.as_str(), l.day));
                }
                if basis.is_none_or(|b| k.basis_only.records > b.0) {
                    basis = Some((
                        k.basis_only.records,
                        k.basis_only.bytes,
                        node.name.as_str(),
                        l.day,
                    ));
                }
            }
            if let Some(k) = lines.last().and_then(|l| l.kept) {
                basis_end.push(k.basis_only.records as f64);
                db_end.push(k.db_bytes as f64 / (1u64 << 20) as f64);
                voucher_end.push(k.voucher_db_bytes as f64 / 1024.0);
            }
        }
        for v in [&mut basis_end, &mut db_end, &mut voucher_end] {
            v.sort_by(f64::total_cmp);
        }
        let (rows, subjects, rows_at) = match rows {
            Some((r, s, node, day)) => (r.to_string(), s.to_string(), format!("{node}, day {day}")),
            None => ("–".into(), "–".into(), "–".into()),
        };
        let (most, kib, basis_at) = match basis {
            Some((records, bytes, node, day)) => (
                records.to_string(),
                format!("{:.1}", bytes as f64 / 1024.0),
                format!("{node}, day {day}"),
            ),
            None => ("–".into(), "–".into(), "–".into()),
        };
        let _ = writeln!(
            out,
            "| {name} | {rows} | {subjects} | {rows_at} | {} | {most} | {kib} | {basis_at} | {} | {} | {} | {} |",
            show(quantile(&basis_end, 0.5)),
            show(quantile(&db_end, 0.5)),
            show(db_end.last().copied()),
            show(quantile(&voucher_end, 0.5)),
            show(voucher_end.last().copied())
        );
    }
    out.push('\n');
}

/// Part 11's working pairs: each day, issuers and members joined by a
/// voucher that counts then.
fn working_pairs(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "### Working pairs\n");
    let _ = writeln!(
        out,
        "At each day's end, by the signed records alone: the pairs of an issuer and a member with a voucher that counts then, and the members with at least one such voucher.\n"
    );
    let ids: Vec<_> = x.communities.iter().map(|name| x.community(name)).collect();
    let mut head = String::from("| Day |");
    let mut rule = String::from("| --- |");
    for name in x.communities {
        let _ = write!(head, " {name}: pairs | members vouched for |");
        rule.push_str(" --- | --- |");
    }
    let _ = writeln!(out, "{head}");
    let _ = writeln!(out, "{rule}");
    let mut highest = vec![(0usize, 0i64); ids.len()];
    for day in 0..x.meta.days {
        let t = x.day_at(day + 1) - 1;
        let mut row = format!("| {day} |");
        for (i, id) in ids.iter().enumerate() {
            let mut pairs = BTreeSet::new();
            let mut subjects = BTreeSet::new();
            if let Some(c) = id {
                for v in x
                    .rules
                    .vouchers
                    .values()
                    .filter(|v| v.community == *c && x.rules.counts(v, t))
                {
                    pairs.insert((v.issuer, v.subject));
                    subjects.insert(v.subject);
                }
            }
            if pairs.len() > highest[i].0 {
                highest[i] = (pairs.len(), day);
            }
            let _ = write!(row, " {} | {} |", pairs.len(), subjects.len());
        }
        let _ = writeln!(out, "{row}");
    }
    out.push('\n');
    for (i, name) in x.communities.iter().enumerate() {
        let _ = writeln!(
            out,
            "- {name}: the most pairs at a day's end, {}, on day {}.",
            highest[i].0, highest[i].1
        );
    }
    out.push('\n');
}

/// Part 11's "what vouchers keep", as far as the files show it: the
/// vouchers each node holds and their signed bytes, the room they take of
/// the community's budget, and the time the round spends on walks and
/// standing.
fn vouchers_keep(out: &mut String, x: &Inputs, quota_mb: &[u64]) {
    let _ = writeln!(out, "### What vouchers keep\n");
    let recorded = kinds_recorded(x.days);
    let _ = writeln!(
        out,
        "A node's vouchers are the live voucher records it holds at a day's end, with their signed bytes. Their share of the budget is of the node's whole budget for the community. The time is the round's phase for voucher walks, standing and rejoining, a node a day.{}\n",
        if recorded {
            ""
        } else {
            " These files were written before the harness recorded what each node holds by kind, so the vouchers held aren't given."
        }
    );
    let _ = writeln!(
        out,
        "| Community | Vouchers a node holds at the end: median | Most at a day's end | Node, day | Their KiB | Share of that budget | Walks and standing, ms a node a day: median | Max | Share of the rounds' time |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for (i, name) in x.communities.iter().enumerate() {
        let mut at_end: Vec<f64> = Vec::new();
        let mut most: Option<(usize, u64, &str, i64)> = None;
        let mut walk_ms: Vec<f64> = Vec::new();
        let (mut walk, mut round) = (0u64, 0u64);
        for n in x.of(name) {
            let node = &x.nodes[n];
            let Some(lines) = x.days.get(&node.name) else {
                continue;
            };
            if let Some(last) = lines.last() {
                at_end.push(last.kinds.get(VOUCHER).map_or(0, |h| h.records) as f64);
            }
            for l in lines {
                if let Some(h) = l.kinds.get(VOUCHER)
                    && most.is_none_or(|m| h.records > m.0)
                {
                    most = Some((h.records, h.bytes, node.name.as_str(), l.day));
                }
                let p = &l.diag.phases;
                if p.round.count > 0 {
                    walk_ms.push(p.standing.micros as f64 / 1000.0);
                    walk += p.standing.micros;
                    round += p.round.micros;
                }
            }
        }
        at_end.sort_by(f64::total_cmp);
        walk_ms.sort_by(f64::total_cmp);
        let held = |v: String| if recorded { v } else { "–".into() };
        let (count, bytes, at) = match most {
            Some((records, bytes, node, day)) => (
                records.to_string(),
                Some(bytes),
                format!("{node}, day {day}"),
            ),
            None => ("0".into(), None, "–".into()),
        };
        let share = match (bytes, quota_mb.get(i)) {
            (Some(b), Some(&mb)) if mb > 0 => {
                format!("{:.2}%", 100.0 * b as f64 / (mb << 20) as f64)
            }
            _ => "–".into(),
        };
        let of_round = if round == 0 {
            "–".into()
        } else {
            format!("{:.1}%", 100.0 * walk as f64 / round as f64)
        };
        let _ = writeln!(
            out,
            "| {name} | {} | {} | {} | {} | {} | {} | {} | {of_round} |",
            held(show(quantile(&at_end, 0.5))),
            held(count),
            held(at),
            held(show(bytes.map(|b| b as f64 / 1024.0))),
            held(share),
            show(quantile(&walk_ms, 0.5)),
            show(walk_ms.last().copied()),
        );
    }
    out.push('\n');
}

/// Part 11's "work from membership records": of the days credited and
/// allowed, those whose only items were vouchers.
fn membership_work(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "### Work from membership records\n");
    let _ = writeln!(
        out,
        "Of the days the nodes credited and the judge allows: those whose only items were vouchers, the only membership records this part makes. An item is a day's if the receiver asked the credited member's node for it, lacked it and checked it, and that member didn't write it. It shows whether vouchers make the work that makes more vouchers.\n"
    );
    let vouchers: BTreeSet<String> = x.rules.vouchers.keys().map(ToString::to_string).collect();
    // Each receiver, community, worker and day: its items, and those of
    // them that are vouchers.
    let mut items: BTreeMap<(usize, &str, String, i64), (usize, usize)> = BTreeMap::new();
    for it in x.judged.items.iter().filter(|it| it.qualifies()) {
        let Some(worker) = it.server.and_then(|s| x.world.identity(s)) else {
            continue;
        };
        if it.server == Some(it.receiver) || it.authors.contains(&worker) {
            continue;
        }
        let e = items
            .entry((
                it.receiver,
                it.community.as_str(),
                worker.to_string(),
                it.day,
            ))
            .or_default();
        e.0 += 1;
        if !it.file && vouchers.contains(&it.what) {
            e.1 += 1;
        }
    }
    let _ = writeln!(
        out,
        "| Community | Credited days allowed | Only vouchers | Share | No item found for the day |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    for name in x.communities {
        let (mut all, mut only, mut none) = (0usize, 0usize, 0usize);
        for (r, c, subject, day) in &x.judged.allowed {
            if x.nodes[*r].community != *name {
                continue;
            }
            all += 1;
            match items.get(&(*r, c.as_str(), subject.clone(), *day)) {
                Some((n, v)) if n == v => only += 1,
                Some(_) => {}
                None => none += 1,
            }
        }
        let _ = writeln!(
            out,
            "| {name} | {all} | {only} | {} | {none} |",
            pct(only, all)
        );
    }
    out.push('\n');
}

/// Part 5's counts of `worker` questions, from each node's day lines.
fn questions(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "### Worker questions (part 5's counts)\n");
    let _ = writeln!(
        out,
        "From each node's day lines, over the run. Part 5's mark on rounds not held up is in its own section above, and its comparison with a copied world in part 5's report; its mark on endpoint-days that expired uncredited is under \"Missed credit\" above.\n"
    );
    let _ = writeln!(
        out,
        "| Community | Asked | Answered | Failed | Refused | Assignments kept | Credited a day | Conflicts | Declined at a full table | Stopped | Expired unanswered | Rounds cut short |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    let mut times = String::new();
    for name in x.communities {
        let mut sum = [0u64; 11];
        let mut asked_a_day: Vec<f64> = Vec::new();
        let mut round_ms: Vec<f64> = Vec::new();
        let mut longest = 0u64;
        for n in x.of(name) {
            let Some(lines) = x.days.get(&x.nodes[n].name) else {
                continue;
            };
            for l in lines {
                let w = &l.diag.work;
                for (total, v) in sum.iter_mut().zip([
                    w.asked,
                    w.answered,
                    w.failed,
                    w.refused,
                    w.kept,
                    w.credited,
                    w.conflicts,
                    w.declined,
                    w.stopped,
                    w.expired,
                    w.cut_short,
                ]) {
                    *total += v;
                }
                if l.rounds > 0 {
                    asked_a_day.push(w.asked as f64);
                }
                let p = &l.diag.phases.workers;
                if p.count > 0 {
                    round_ms.push(p.micros as f64 / p.count as f64 / 1000.0);
                }
                longest = longest.max(p.max_micros);
            }
        }
        asked_a_day.sort_by(f64::total_cmp);
        round_ms.sort_by(f64::total_cmp);
        let _ = writeln!(
            out,
            "| {name} | {} |",
            sum.iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(" | ")
        );
        let _ = writeln!(
            times,
            "| {name} | {} | {} | {} | {} | {} | {:.1} |",
            show(quantile(&asked_a_day, 0.5)),
            show(asked_a_day.last().copied()),
            show(quantile(&round_ms, 0.5)),
            show(quantile(&round_ms, 0.95)),
            show(round_ms.last().copied()),
            longest as f64 / 1000.0
        );
    }
    let _ = writeln!(
        out,
        "\n| Community | Questions a node a day: median | Max | Time on questions a round, ms, by node and day: median | 95th percentile | Max | The longest single round's, ms |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    out.push_str(&times);
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::super::Held;
    use super::*;

    fn line(day: i64, kinds: &[(&str, usize, u64)]) -> DayLine {
        DayLine {
            day,
            kinds: kinds
                .iter()
                .map(|(kind, records, bytes)| {
                    (
                        kind.to_string(),
                        Held {
                            records: *records,
                            bytes: *bytes,
                        },
                    )
                })
                .collect(),
            ..DayLine::default()
        }
    }

    /// The most of each kind is the highest count at any node's day's end,
    /// with where and when; a tie keeps the first node and day.
    #[test]
    fn the_most_of_each_kind_names_its_node_and_day() {
        let mut days = BTreeMap::new();
        days.insert(
            "Kim".to_string(),
            vec![
                line(0, &[(VOUCHER, 2, 900)]),
                line(1, &[(VOUCHER, 5, 2250), ("fixture_note", 4, 4000)]),
            ],
        );
        days.insert(
            "Bob".to_string(),
            vec![
                line(0, &[(VOUCHER, 5, 2300)]),
                line(1, &[(VOUCHER, 3, 1350), ("membership_withdrawal", 1, 300)]),
            ],
        );
        assert!(kinds_recorded(&days));
        let most = most_held(&days);
        // Bob comes before Kim by name, so his 5 on day 0 stays.
        assert_eq!(
            most[VOUCHER],
            Most {
                records: 5,
                bytes: 2300,
                node: "Bob".into(),
                day: 0
            }
        );
        assert_eq!(most["fixture_note"].node, "Kim");
        let other: usize = STANDING_OTHER
            .iter()
            .filter_map(|kind| most.get(*kind))
            .map(|m| m.records)
            .sum();
        assert_eq!(other, 1, "Bob's withdrawal is a record made for standing");
    }

    /// Lines written before kinds were recorded say nothing, and that's
    /// told apart from holding nothing of a kind.
    #[test]
    fn old_lines_have_no_kinds() {
        let mut days = BTreeMap::new();
        days.insert("Kim".to_string(), vec![DayLine::default()]);
        assert!(!kinds_recorded(&days));
        assert!(most_held(&days).is_empty());
        let old: DayLine = serde_json::from_str(
            &serde_json::to_string(&DayLine::default())
                .unwrap()
                .replace("\"kinds\":{},", ""),
        )
        .unwrap();
        assert!(old.kinds.is_empty(), "a line with no `kinds` still reads");
    }
}
