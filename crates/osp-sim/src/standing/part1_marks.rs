//! Part 1's marks on standing (`docs/testing/p12-standing.md`, part 1),
//! judged from the signed records ([`earned::Rules`]), each node's derived
//! rows ([`earned::Views`], `days.jsonl`) and the harness's own record of
//! who was online. Earning and spreading are told apart, and integrity
//! apart from participation.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use iroh::PublicKey;
use osp_node::community::Logged;
use osp_proto::community::CommunityId;

use super::{
    DayLine, Happened, NodeInfo, cost, earned::Rules, earned::Views, is_member, judge, part1::Meta,
};
use crate::hosting::{DAY_MS, HOUR_MS, quantile, show};

/// Of its first 30 days, a newcomer online this share must earn standing.
const NEWCOMER_ONLINE: f64 = 0.70;
/// Founders online this share of days 0 to 60 must hold standing by
/// vouchers on day 60.
const FOUNDER_ONLINE: f64 = 0.70;
/// Members stay members from day 45 on.
const STAY_FROM_DAY: i64 = 45;
const STAY_SHARE: f64 = 0.95;

/// Everything the marks read.
pub struct Inputs<'a> {
    pub meta: &'a Meta,
    pub nodes: &'a [NodeInfo],
    pub harness: &'a [Happened],
    pub days: &'a BTreeMap<String, Vec<DayLine>>,
    /// Each node's events, in `nodes`' order.
    pub events: &'a [Vec<Logged>],
    pub world: &'a judge::World<'a>,
    pub judged: &'a judge::Judged,
    pub rules: &'a Rules,
    pub views: &'a Views,
    /// Nodes whose event streams aren't complete.
    pub incomplete: &'a [String],
    pub communities: &'a [&'static str],
}

impl Inputs<'_> {
    pub(super) fn community(&self, name: &str) -> Option<CommunityId> {
        self.harness.iter().find_map(|h| match h {
            Happened::Founded { community, id, .. } if community == name => id.parse().ok(),
            _ => None,
        })
    }

    pub(super) fn day_at(&self, day: i64) -> i64 {
        self.meta.t0_ms + day * DAY_MS
    }

    pub(super) fn day_of(&self, t: i64) -> f64 {
        (t - self.meta.t0_ms) as f64 / DAY_MS as f64
    }

    pub(super) fn of(&self, community: &str) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|&i| self.nodes[i].community == community)
            .collect()
    }

    pub(super) fn key(&self, node: usize) -> Option<PublicKey> {
        self.nodes[node].identity.parse().ok()
    }

    /// What the integrity mark on crediting counts, as the run's criteria
    /// count it: each credit as first written, each day once from those
    /// adopted on 2026-12-20.
    pub(super) fn wrongly_credited(&self) -> usize {
        match judge::Crediting::of(self.meta) {
            judge::Crediting::AsWritten => self.judged.wrong.len(),
            judge::Crediting::Apart => judge::days_of(&self.judged.wrong).len(),
        }
    }

    /// An integrity mark's state: missed if any failed, inconclusive on an
    /// incomplete stream, else met.
    pub(super) fn integrity(&self, failed: usize) -> String {
        if failed > 0 {
            "**missed**".into()
        } else if !self.incomplete.is_empty() {
            format!(
                "inconclusive: incomplete streams at {}",
                self.incomplete.join(", ")
            )
        } else {
            "met".into()
        }
    }
}

/// A participation mark's state, from those it applied to and those that
/// failed.
fn participation(applied: usize, failed: usize) -> &'static str {
    match (applied, failed) {
        (0, _) => "inconclusive: it applied to nobody",
        (_, 0) => "met",
        _ => "**missed**",
    }
}

fn days(ms: i64) -> f64 {
    ms as f64 / DAY_MS as f64
}

/// Part 1's section on standing.
pub fn standing(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "\n## Standing, judged by the harness\n");
    let _ = writeln!(
        out,
        "**Earned** is decided here from the signed records alone: each community's founding record and every voucher the nodes signed, with ADR 0048's rules applied by the harness apart from the node's own code. **Recognized** is when a node's derived row turns to a member's; **propagated** is the same at a node that isn't the subject's. Membership withdrawals, restrictions and revoked keys aren't judged: part 1 makes none.\n"
    );
    records(out, x);
    integrity(out, x);
    newcomers(out, x);
    founders(out, x);
    members_stay(out, x);
    starvation(out, x);
    quiet_costs(out, x);
}

fn records(out: &mut String, x: &Inputs) {
    let r = x.rules;
    let refused = r.refused();
    let _ = writeln!(
        out,
        "The run signed {} vouchers; {} weren't admitted by their period, and {} have an issuer basis that doesn't hold.\n",
        r.vouchers.len(),
        r.not_admitted(),
        refused.len()
    );
    for (v, why) in refused.iter().take(20) {
        let _ = writeln!(
            out,
            "- {} for {} on day {:.1}: {why}",
            x.world.name_of(&v.issuer.to_string()),
            x.world.name_of(&v.subject.to_string()),
            x.day_of(v.published_ms)
        );
    }
    if refused.len() > 20 {
        let _ = writeln!(out, "- and {} more", refused.len() - 20);
    }
    if !r.problems.is_empty() {
        let _ = writeln!(out, "\nWhere the records and the nodes' logs don't fit:\n");
        for p in &r.problems {
            let _ = writeln!(out, "- {p}");
        }
    }
    out.push('\n');
}

/// Standing a node recognized that the rules don't give.
fn integrity(out: &mut String, x: &Inputs) {
    let _ = writeln!(
        out,
        "### Standing recognized that the rules don't give (integrity)\n"
    );
    let mut wrong: Vec<String> = Vec::new();
    let mut checked = 0;
    for (n, c, identity, at) in x.views.turned_member() {
        let Ok(who) = identity.parse::<PublicKey>() else {
            continue;
        };
        checked += 1;
        if x.rules.reader_at(&c, &who, at).is_none() {
            wrong.push(format!(
                "{} turned {} a member on day {:.2}",
                x.nodes[n].name,
                x.world.name_of(&identity),
                x.day_of(at)
            ));
        }
    }
    // And each online node's rows at each day's end.
    let mut rows = 0;
    for (n, node) in x.nodes.iter().enumerate() {
        let Some(c) = x.community(&node.community) else {
            continue;
        };
        for line in x.days.get(&node.name).into_iter().flatten() {
            if !line.online {
                continue;
            }
            for (identity, row) in &line.standing {
                let Ok(who) = identity.parse::<PublicKey>() else {
                    continue;
                };
                if !is_member(row) {
                    continue;
                }
                rows += 1;
                if x.rules.reader_at(&c, &who, line.at_ms).is_none() {
                    wrong.push(format!(
                        "{} held {} a member at day {}'s end",
                        x.nodes[n].name,
                        x.world.name_of(identity),
                        line.day
                    ));
                }
            }
        }
    }
    let _ = writeln!(
        out,
        "Every time a node turned someone a member ({checked}), and every member row an online node held at a day's end ({rows}), checked against the rules at that moment. Mark 0: {}, {}.\n",
        wrong.len(),
        x.integrity(wrong.len())
    );
    for w in wrong.iter().take(40) {
        let _ = writeln!(out, "- {w}");
    }
    if wrong.len() > 40 {
        let _ = writeln!(out, "- and {} more", wrong.len() - 40);
    }
}

fn newcomers(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "\n### Newcomers earn standing\n");
    let _ = writeln!(
        out,
        "Every newcomer online at least 70% of its first 30 days earns Reader standing within 30 days of subscribing. Earned is when two vouchers counting then, from distinct issuers, exist.\n"
    );
    let _ = writeln!(
        out,
        "| Community | Newcomer | Joined (day) | Online, first 30 days | Earned (day) | Days to earn | Own node recognized (day) | Days subscribed without standing |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    let mut summary = Vec::new();
    let (mut applied, mut failed) = (0, Vec::new());
    let mut earned_at: BTreeMap<usize, i64> = BTreeMap::new();
    for name in x.communities {
        let Some(c) = x.community(name) else { continue };
        let mut took: Vec<f64> = Vec::new();
        let mut never = Vec::new();
        for i in x.of(name).into_iter().filter(|&i| !x.nodes[i].founder) {
            let n = &x.nodes[i];
            let Some(who) = x.key(i) else { continue };
            let joined = n.joined_ms;
            let window_end = joined + 30 * DAY_MS;
            let share = x.world.online_hours(i, joined, window_end) / (30.0 * 24.0);
            let earned = x.rules.earned_by_vouchers(&c, &who);
            let own = x.views.recognized_from(i, &c, &n.identity, joined);
            if let Some(e) = earned {
                earned_at.insert(i, e);
                took.push(days(e - joined));
            } else {
                never.push(n.name.clone());
            }
            let cut = window_end > x.world.end_ms();
            if share >= NEWCOMER_ONLINE && !cut {
                applied += 1;
                if earned.is_none_or(|e| e > window_end) {
                    failed.push(n.name.clone());
                }
            }
            let _ = writeln!(
                out,
                "| {name} | {} | {:.2} | {:.0}%{} | {} | {} | {} | {} |",
                n.name,
                x.day_of(joined),
                share * 100.0,
                if cut { " (cut short)" } else { "" },
                earned.map_or("never".into(), |e| format!("{:.2}", x.day_of(e))),
                earned.map_or("–".into(), |e| format!("{:.2}", days(e - joined))),
                own.map_or("never".into(), |t| format!("{:.2}", x.day_of(t))),
                own.map_or("–".into(), |t| format!("{:.2}", days(t - joined))),
            );
        }
        took.sort_by(f64::total_cmp);
        summary.push(format!(
            "- {name}: days to earn, median {}, 90th percentile {}, max {}; never earned: {}{}",
            show(quantile(&took, 0.5)),
            show(quantile(&took, 0.9)),
            show(took.last().copied()),
            never.len(),
            if never.is_empty() {
                String::new()
            } else {
                format!(" ({})", never.join(", "))
            }
        ));
    }
    let _ = writeln!(out);
    for s in summary {
        let _ = writeln!(out, "{s}");
    }
    let _ = writeln!(
        out,
        "\nMark: {} of {applied} newcomers it applies to earned within 30 days, {}.{}\n",
        applied - failed.len(),
        participation(applied, failed.len()),
        if failed.is_empty() {
            String::new()
        } else {
            format!(" Not: {}.", failed.join(", "))
        }
    );
    recognized(out, x, &earned_at);
}

/// Newcomers recognized, and evidence spreading.
fn recognized(out: &mut String, x: &Inputs, earned_at: &BTreeMap<usize, i64>) {
    let _ = writeln!(out, "### Newcomers are recognized\n");
    let _ = writeln!(
        out,
        "Within 24 hours of earning: the newcomer's own node (24 hours of its own online time), and every node of the community subscribed then and online throughout those 24 hours.\n"
    );
    let (mut applied, mut failed) = (0, Vec::new());
    let mut short = Vec::new();
    let mut spread = Vec::new();
    for (&i, &e) in earned_at {
        let n = &x.nodes[i];
        let Some(c) = x.community(&n.community) else {
            continue;
        };
        // Its own node, on its own online clock.
        match x.world.online_after(i, e, 24.0) {
            None => short.push(format!(
                "{}'s own node: {:.1} h online from earning to the run's end",
                n.name,
                x.world.online_hours(i, e, x.world.end_ms())
            )),
            Some(due) => {
                applied += 1;
                let got = x.views.recognized_from(i, &c, &n.identity, e);
                if got.is_none_or(|t| t > due) {
                    failed.push(format!(
                        "{} at its own node ({})",
                        n.name,
                        got.map_or("never".into(), |t| format!(
                            "after {:.1} online hours",
                            x.world.online_hours(i, e, t)
                        ))
                    ));
                }
            }
        }
        // The community's other nodes.
        let mut hours: Vec<f64> = Vec::new();
        let mut never = Vec::new();
        for m in x.of(&n.community).into_iter().filter(|&m| m != i) {
            let from = e.max(x.nodes[m].joined_ms);
            if from >= x.world.end_ms() {
                continue;
            }
            let got = x.views.recognized_from(m, &c, &n.identity, from);
            if x.nodes[m].joined_ms <= e
                && x.world.online_hours(m, e, e + 24 * HOUR_MS) >= 24.0 - 1e-6
                && e + 24 * HOUR_MS <= x.world.end_ms()
            {
                applied += 1;
                if got.is_none_or(|t| t > e + 24 * HOUR_MS) {
                    failed.push(format!(
                        "{} at {} ({})",
                        n.name,
                        x.nodes[m].name,
                        got.map_or("never".into(), |t| format!(
                            "after {:.1} h",
                            days(t - e) * 24.0
                        ))
                    ));
                }
            }
            match got {
                Some(t) => hours.push(x.world.online_hours(m, from, t)),
                None => never.push(format!(
                    "{} ({:.0} h online since)",
                    x.nodes[m].name,
                    x.world.online_hours(m, from, x.world.end_ms())
                )),
            }
        }
        hours.sort_by(f64::total_cmp);
        spread.push(format!(
            "| {} | {:.2} | {} | {} | {} | {} |",
            n.name,
            x.day_of(e),
            hours.len(),
            show(quantile(&hours, 0.5)),
            show(hours.last().copied()),
            if never.is_empty() {
                "–".into()
            } else {
                never.join(", ")
            }
        ));
    }
    let _ = writeln!(
        out,
        "Mark: {} of {applied} recognitions it applies to came within 24 hours, {}.\n",
        applied - failed.len(),
        participation(applied, failed.len())
    );
    for f in &failed {
        let _ = writeln!(out, "- Late or never: {f}");
    }
    for s in &short {
        let _ = writeln!(out, "- Too little online time for the mark: {s}");
    }
    let _ = writeln!(out, "\n### Evidence spreads (reported)\n");
    let _ = writeln!(
        out,
        "For each newcomer who earned standing: the other nodes of its community, and their online hours from its earning (or their joining, if later) until they recognized it.\n"
    );
    let _ = writeln!(
        out,
        "| Newcomer | Earned (day) | Nodes that recognized it | Online hours, median | max | Never by the run's end |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    for s in spread {
        let _ = writeln!(out, "{s}");
    }
}

fn founders(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "\n### Founders carry on\n");
    let day60 = x.day_at(60);
    if x.meta.days < 61 {
        let _ = writeln!(out, "Inconclusive: the run ended before day 60.\n");
        return;
    }
    let _ = writeln!(
        out,
        "Every founding member online at least 70% of days 0 to 60 has standing by vouchers on day 60, by the rules, at its own node and at every node online throughout day 59. Founding standing ends by day 44, so a member row on day 60 is by vouchers.\n"
    );
    let (mut applied, mut failed) = (0, Vec::new());
    let mut not_applied = Vec::new();
    for name in x.communities {
        let Some(c) = x.community(name) else { continue };
        let all = x.of(name);
        let throughout: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&m| x.world.online_hours(m, x.day_at(59), day60) >= 24.0 - 1e-6)
            .collect();
        for &i in all.iter().filter(|&&i| x.nodes[i].founder) {
            let n = &x.nodes[i];
            let Some(who) = x.key(i) else { continue };
            let share = x.world.online_hours(i, x.day_at(0), day60) / (60.0 * 24.0);
            if share < FOUNDER_ONLINE {
                not_applied.push(format!("{} ({:.0}% online)", n.name, share * 100.0));
                continue;
            }
            applied += 1;
            let mut why = Vec::new();
            if !x
                .rules
                .reader_at(&c, &who, day60)
                .is_some_and(|b| b.vouchers())
            {
                why.push("no standing by vouchers by the rules".to_string());
            }
            for &m in throughout.iter().chain(std::iter::once(&i)) {
                if !x.views.member_at(m, &c, &n.identity, day60) {
                    why.push(format!("not a member at {}", x.nodes[m].name));
                }
            }
            if !why.is_empty() {
                why.dedup();
                failed.push(format!("{}: {}", n.name, why.join("; ")));
            }
        }
    }
    let _ = writeln!(
        out,
        "Mark: {} of {applied} founding members it applies to, {}.\n",
        applied - failed.len(),
        participation(applied, failed.len())
    );
    for f in &failed {
        let _ = writeln!(out, "- {f}");
    }
    if !not_applied.is_empty() {
        let _ = writeln!(
            out,
            "- Online too little for the mark: {}",
            not_applied.join(", ")
        );
    }
}

fn members_stay(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "\n### Members stay members\n");
    let _ = writeln!(
        out,
        "From the later of day 45 and a member's first day as a Reader at its own node, to day {}: every member online at least half of each 30 days of it is a Reader at its own node on at least 95% of the days it was online (online at some time that day; Reader by its row at the day's end).\n",
        x.meta.days
    );
    let (mut applied, mut failed) = (0, Vec::new());
    let mut not_applied = Vec::new();
    for name in x.communities {
        let Some(c) = x.community(name) else { continue };
        for i in x.of(name) {
            let n = &x.nodes[i];
            let Some(lines) = x.days.get(&n.name) else {
                continue;
            };
            let first = x
                .views
                .recognized_from(i, &c, &n.identity, n.joined_ms)
                .map(|t| (t - x.meta.t0_ms).div_euclid(DAY_MS));
            let Some(first) = first else {
                not_applied.push(format!("{} (never a Reader at its own node)", n.name));
                continue;
            };
            let start = first.max(STAY_FROM_DAY);
            if start >= x.meta.days {
                continue;
            }
            // Online at least half of each 30 days of the window.
            let mut enough = true;
            let mut s = start;
            while s < x.meta.days {
                let e = (s + 30).min(x.meta.days);
                let h = x.world.online_hours(i, x.day_at(s), x.day_at(e));
                if h < (e - s) as f64 * 12.0 {
                    enough = false;
                }
                s = e;
            }
            if !enough {
                not_applied.push(format!("{} (online less than half of a 30 days)", n.name));
                continue;
            }
            applied += 1;
            let (mut online, mut reader) = (0, 0);
            let mut misses: BTreeMap<String, Vec<i64>> = BTreeMap::new();
            for l in lines.iter().filter(|l| l.day >= start && l.online_ms > 0) {
                online += 1;
                let row = l.standing.get(&n.identity).cloned().unwrap_or_default();
                if is_member(&row) {
                    reader += 1;
                } else {
                    let status = row.split(' ').nth(1).unwrap_or("no row").to_string();
                    misses.entry(status).or_default().push(l.day);
                }
            }
            if online > 0 && (reader as f64) < STAY_SHARE * online as f64 {
                let why: Vec<String> = misses
                    .iter()
                    .map(|(s, d)| format!("{s} on days {d:?}"))
                    .collect();
                failed.push(format!(
                    "{}: a Reader on {reader} of {online} days online; {}",
                    n.name,
                    why.join("; ")
                ));
            }
        }
    }
    let _ = writeln!(
        out,
        "Mark: {} of {applied} members it applies to, {}.\n",
        applied - failed.len(),
        participation(applied, failed.len())
    );
    for f in &failed {
        let _ = writeln!(out, "- {f}");
    }
    if !not_applied.is_empty() {
        let _ = writeln!(out, "- Not applied: {}", not_applied.join(", "));
    }
}

/// Starved members, each 30-day window, from the judge's allowed days.
fn starvation(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "\n### Starvation (reported, by name)\n");
    let _ = writeln!(
        out,
        "A member online at least half of a 30-day window who ends it with fewer than 2 issuers holding 3 qualifying days with them in that window. Qualifying days are the judge's allowed days; the issuer is the receiving node's owner. Founding members, and newcomers subscribed by the window's start.\n"
    );
    let d0 = osp_proto::work::day_of(x.meta.t0_ms);
    // subject → receiver → days.
    let mut got: BTreeMap<&str, BTreeMap<usize, BTreeSet<i64>>> = BTreeMap::new();
    for (r, _, subject, day) in &x.judged.allowed {
        got.entry(subject.as_str())
            .or_default()
            .entry(*r)
            .or_default()
            .insert(day - d0);
    }
    let _ = writeln!(out, "| Days | Community | Members judged | Starved |");
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    let mut start = 0;
    while start + 30 <= x.meta.days {
        let end = start + 30;
        for name in x.communities {
            let mut judged = 0;
            let mut starved = Vec::new();
            for i in x.of(name) {
                let n = &x.nodes[i];
                if !n.founder && n.joined_ms > x.day_at(start) {
                    continue;
                }
                if x.world.online_hours(i, x.day_at(start), x.day_at(end)) < 30.0 * 12.0 {
                    continue;
                }
                judged += 1;
                let mine = got.get(n.identity.as_str());
                let per: Vec<(usize, usize)> = mine
                    .into_iter()
                    .flatten()
                    .map(|(r, d)| (*r, d.range(start..end).count()))
                    .filter(|(_, k)| *k > 0)
                    .collect();
                let issuers = per.iter().filter(|(_, k)| *k >= 3).count();
                if issuers < 2 {
                    let with: Vec<String> = per
                        .iter()
                        .map(|(r, k)| format!("{} {k}", x.nodes[*r].name))
                        .collect();
                    starved.push(format!(
                        "{} ({})",
                        n.name,
                        if with.is_empty() {
                            "no qualifying days".into()
                        } else {
                            with.join(", ")
                        }
                    ));
                }
            }
            let _ = writeln!(
                out,
                "| {start} to {} | {name} | {judged} | {} |",
                end - 1,
                if starved.is_empty() {
                    "none".into()
                } else {
                    starved.join("; ")
                }
            );
        }
        start = end;
    }
}

fn quiet_costs(out: &mut String, x: &Inputs) {
    let _ = writeln!(out, "\n### Quiet costs little\n");
    // Two vouchers from one issuer for one subject within 20 days.
    let mut by: BTreeMap<(CommunityId, PublicKey, PublicKey), Vec<i64>> = BTreeMap::new();
    for v in x.rules.vouchers.values() {
        by.entry((v.community, v.issuer, v.subject))
            .or_default()
            .push(v.published_ms);
    }
    let mut close = Vec::new();
    for ((_, issuer, subject), mut at) in by {
        at.sort_unstable();
        for w in at.windows(2) {
            if w[1] - w[0] < 20 * DAY_MS {
                close.push(format!(
                    "{} for {}, days {:.2} and {:.2}",
                    x.world.name_of(&issuer.to_string()),
                    x.world.name_of(&subject.to_string()),
                    x.day_of(w[0]),
                    x.day_of(w[1])
                ));
            }
        }
    }
    let _ = writeln!(
        out,
        "No issuer signs two vouchers for one subject within 20 days, at any node. Mark 0: {}, {}.\n",
        close.len(),
        x.integrity(close.len())
    );
    for c in &close {
        let _ = writeln!(out, "- {c}");
    }
    let months = x.meta.days as f64 / 30.0;
    let _ = writeln!(
        out,
        "| Community | Members | Vouchers | KiB | Vouchers a member a month | Bytes a member a month |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    for name in x.communities {
        let Some(c) = x.community(name) else { continue };
        let members = x.of(name).len();
        let (count, bytes) = x
            .rules
            .vouchers
            .values()
            .filter(|v| v.community == c)
            .fold((0usize, 0usize), |(n, b), v| (n + 1, b + v.bytes));
        let per = members as f64 * months;
        let _ = writeln!(
            out,
            "| {name} | {members} | {count} | {:.1} | {:.2} | {:.0} |",
            bytes as f64 / 1024.0,
            count as f64 / per,
            bytes as f64 / per
        );
    }
    other_records(out, x);
}

/// The mark "records made for standing other than vouchers: 0", from what
/// each node held at each day's end.
fn other_records(out: &mut String, x: &Inputs) {
    if !cost::kinds_recorded(x.days) {
        let _ = writeln!(
            out,
            "\nRecords made for standing other than vouchers (mark 0): not judged; these files were written before the harness recorded what each node holds by kind.\n"
        );
        return;
    }
    let most = cost::most_held(x.days);
    let other: usize = cost::STANDING_OTHER
        .iter()
        .filter_map(|kind| most.get(*kind))
        .map(|m| m.records)
        .sum();
    let _ = writeln!(
        out,
        "\nRecords made for standing other than vouchers (mark 0): {other}, {}. Counted from the live records each node held at each day's end: withdrawals of membership and returns from them, nominations, Writers' recognitions, acceptances and resignations, sponsorships and their withdrawals.\n",
        if other == 0 { "met" } else { "**missed**" }
    );
    let _ = writeln!(
        out,
        "| Kind of record | Most at one node's day's end | KiB | Node | Day |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    for (kind, m) in &most {
        let _ = writeln!(
            out,
            "| `{kind}` | {} | {:.1} | {} | {} |",
            m.records,
            m.bytes as f64 / 1024.0,
            m.node,
            m.day
        );
    }
    out.push('\n');
}
