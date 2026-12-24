//! What ADR 0047's amendment of 2026-12-23 adds to the small world's
//! marks, read from a run's files alone: a node asked for names may take
//! the asker as a lead.
//!
//! Iris's, Igor's and Ida's nodes carry the community with no peer. Others
//! subscribe through them, find their peers another way, and come to list
//! them. On 2026-12-23 each of the three ended on many lists and held no
//! post. The same world is run with the rule off and on
//! (`world::Settings::take_askers`, set at every node and recorded in
//! `meta.json`), and on day 8 each of the three publishes one note. A run
//! with the rule on is held to:
//!
//! - each of the three has a usable peer within 24 hours of first being on
//!   another node's list;
//! - it holds at least 90% of the members' posts written after that;
//! - its note is held by every member's node within 6 hours;
//! - no node with 4 usable peers took an asker;
//! - no node took more than 8 strangers in a day;
//! - every case of 2026-12-23 ends as it did, against a run of then.
//!
//! A run with the rule off has the same read and reported, not judged.
//!
//! **How each is read.**
//!
//! - *On a list:* another node's `community_peers` row for it is a
//!   reachable peer that carries the community and answered its last pull,
//!   as `watch` counts a usable peer.
//! - *A member's node:* a founding member's, subscribed when the note is
//!   published.
//! - *An asker taken:* a lead that appears in a node's `community_peers`
//!   as a referral nobody gave, with no row among its anchors. The count
//!   is checked against the nodes' own (`CommunityDiag::anchors.askers`),
//!   and the mark is inconclusive if the two differ.
//! - *Strangers taken in a day:* introductions taken and askers taken, a
//!   node a test day, which begins at a UTC midnight.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    Did, Meta, NodeDay, NodeInfo, PostHeld,
    marks::{Summary, Verdict},
    watch::{ANCHORS, Log, PEERS, usable_row},
    world::NOTE_WRITERS,
};
use crate::hosting::{DAY_MS, HOUR_MS};
use crate::standing::read_lines;

const USABLE_WITHIN_H: f64 = 24.0;
const POSTS_HELD: f64 = 0.90;
const NOTE_WITHIN_H: i64 = 6;
/// A node with this many usable peers isn't short of leads.
const ENOUGH: u32 = 4;
const STRANGERS_A_DAY: u64 = 8;

/// One of the three nodes with no peer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Isolated {
    pub name: String,
    /// When its node began to carry the community, in hours from day 0.
    pub started_h: f64,
    /// When another node first listed it, in hours from day 0, and whose.
    pub listed_h: Option<f64>,
    pub listed_by: Option<String>,
    /// Hours from then to its first usable peer: 0 if it had one already.
    pub usable_after_h: Option<f64>,
    pub usable_at_end: usize,
    /// The lists it's on at the end.
    pub listed_at_end: usize,
    /// The members' posts written after it was first listed, and those of
    /// them it holds at the end.
    pub posts_after: usize,
    pub posts_held: usize,
    /// Its note: when, in hours from day 0; the members' nodes subscribed
    /// then; those of them holding it within 6 hours, and at the end; and
    /// every node holding it at the end, its own apart.
    pub note_h: Option<f64>,
    pub members: usize,
    pub members_in_time: usize,
    pub members_at_end: usize,
    pub holders_at_end: usize,
    pub usable: Verdict,
    pub posts: Verdict,
    pub note: Verdict,
}

/// An asker a node took as a lead.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Taken {
    pub node: String,
    pub asker: String,
    pub at_h: f64,
    /// The node's usable peers as the round began.
    pub usable_before: u32,
}

/// One case of 2026-12-23 beside the same case of the run it's held
/// against.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseBeside {
    pub id: String,
    pub node: String,
    pub then: String,
    pub now: String,
    pub same: bool,
}

/// What the amendment of 2026-12-23 adds to a run's summary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Added {
    /// The rule as the run set it at every node. None: a run of a build
    /// without it.
    pub take_askers: Option<bool>,
    pub isolated: Vec<Isolated>,
    pub taken: Vec<Taken>,
    /// Askers taken and turned away, as the nodes counted them.
    pub counted: u64,
    pub turned_away: u64,
    pub taken_with_enough: Verdict,
    /// The most strangers one node took in a day: how many, whose, the
    /// day.
    pub most_strangers: Option<(u64, String, i64)>,
    pub strangers: Verdict,
    /// The run the cases are held against, and each case beside it.
    pub against: Option<String>,
    pub cases: Vec<CaseBeside>,
    pub cases_same: Verdict,
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    serde_json::from_str(&text).with_context(|| path.display().to_string())
}

fn words(v: &Verdict) -> String {
    match v {
        Verdict::Met => "**met**".into(),
        Verdict::Missed => "**missed**".into(),
        Verdict::Inconclusive(why) => format!("**inconclusive**: {why}"),
        Verdict::NotJudged => "not judged".into(),
    }
}

/// How a case ended, in a few words: what's compared with a run of then.
fn ended(c: &super::marks::CaseResult) -> String {
    let verdict = match &c.verdict {
        Verdict::Met => "met",
        Verdict::Missed => "missed",
        Verdict::Inconclusive(_) => "inconclusive",
        Verdict::NotJudged => "reported",
    };
    let subscription = match (c.subscribed, c.active_at_end) {
        (false, _) => "never subscribed",
        (true, true) => "active at the end",
        (true, false) => "not active at the end",
    };
    format!("{verdict}; {subscription}")
}

fn diag_u64(diag: &Value, path: &[&str]) -> u64 {
    path.iter()
        .try_fold(diag, |v, k| v.get(k))
        .and_then(Value::as_u64)
        .unwrap_or(0)
}

/// What a run under `dir` came to, with its cases held against the run
/// under `against`, if one is named.
pub fn read(dir: &Path, against: Option<&Path>) -> Result<Added> {
    let meta: Meta = read_json(&dir.join("meta.json"))?;
    let nodes: Vec<NodeInfo> = read_json(&dir.join("nodes.json"))?;
    let did: Vec<Did> = read_lines(&dir.join("harness.jsonl"))?;
    let posts: Option<Vec<PostHeld>> = match dir.join("posts.json") {
        p if p.exists() => Some(read_json(&p)?),
        _ => None,
    };
    let at = |name: &str| -> PathBuf { dir.join("nodes").join(name.to_lowercase()) };
    let mut logs: BTreeMap<&str, Log> = BTreeMap::new();
    let mut days: BTreeMap<&str, Vec<NodeDay>> = BTreeMap::new();
    for n in &nodes {
        let watch = at(&n.name).join("watch.jsonl");
        logs.insert(
            &n.name,
            if watch.exists() {
                Log::read(&watch)?
            } else {
                Log::default()
            },
        );
        days.insert(&n.name, read_lines(&at(&n.name).join("days.jsonl"))?);
    }
    let t0 = meta.t0_ms;
    let end = t0 + meta.days * DAY_MS;
    // The last day's last round begins as the day ends, and is read after.
    let last = end + crate::hosting::ROUND_MS - 1;
    let hours = |ms: i64| (ms - t0) as f64 / HOUR_MS as f64;
    let name_of = |media: &str| {
        nodes
            .iter()
            .find(|n| n.media == media)
            .map_or_else(|| media.chars().take(8).collect(), |n| n.name.clone())
    };
    // Whether a node's owner was subscribed at `t`, by what the harness
    // did.
    let subscribed_at = |name: &str, t: i64| {
        let mut on = false;
        for d in &did {
            match d {
                Did::Subscribed { node, at_ms, .. } if node == name && *at_ms <= t => on = true,
                Did::Left { node, at_ms } if node == name && *at_ms <= t => on = false,
                _ => {}
            }
        }
        on
    };

    let mut isolated = Vec::new();
    for name in NOTE_WRITERS {
        let Some(node) = nodes.iter().find(|n| n.name == name) else {
            continue;
        };
        // When another node first held it as a usable peer.
        let listed = nodes
            .iter()
            .filter(|n| n.name != name)
            .filter_map(|n| {
                let first = logs[n.name.as_str()]
                    .history(PEERS, &node.media)
                    .iter()
                    .find(|(_, row)| row.as_ref().is_some_and(usable_row))?;
                Some((first.0, n.name.clone()))
            })
            .min();
        let own = &logs[name];
        let first_usable = own
            .peer_times()
            .into_iter()
            .find(|&t| !own.usable_at(t).is_empty());
        let usable_after_h = listed
            .as_ref()
            .and_then(|(at, _)| first_usable.map(|t| (t - at).max(0) as f64 / HOUR_MS as f64));
        let usable = match (&listed, usable_after_h) {
            (None, _) => Verdict::Inconclusive("no other node listed it".into()),
            (Some(_), Some(h)) => {
                if h <= USABLE_WITHIN_H {
                    Verdict::Met
                } else {
                    Verdict::Missed
                }
            }
            (Some((at, _)), None) if ((end - at) as f64) < USABLE_WITHIN_H * HOUR_MS as f64 => {
                Verdict::Inconclusive("the run ended within 24 hours of it".into())
            }
            (Some(_), None) => Verdict::Missed,
        };
        let listed_at_end = nodes
            .iter()
            .filter(|n| n.name != name)
            .filter(|n| {
                logs[n.name.as_str()]
                    .row_at(PEERS, &node.media, last)
                    .is_some_and(usable_row)
            })
            .count();
        let (mut posts_after, mut posts_held) = (0, 0);
        let mut note = None;
        if let (Some(posts), Some((at, _))) = (&posts, &listed) {
            for p in posts.iter().filter(|p| !p.note && p.at_ms > *at) {
                posts_after += 1;
                posts_held += usize::from(p.held_ms.contains_key(name));
            }
        }
        if let Some(posts) = &posts {
            note = posts.iter().find(|p| p.note && p.node == name);
        }
        let posts_verdict = match (&posts, &listed) {
            (None, _) => {
                Verdict::Inconclusive("the run kept no record of who holds which post".into())
            }
            (_, None) => Verdict::Inconclusive("no other node listed it".into()),
            _ if posts_after == 0 => Verdict::Inconclusive("no post was written after".into()),
            _ if posts_held as f64 >= POSTS_HELD * posts_after as f64 => Verdict::Met,
            _ => Verdict::Missed,
        };
        let members: Vec<&NodeInfo> = match note {
            Some(note) => nodes
                .iter()
                .filter(|n| n.role.founding() && subscribed_at(&n.name, note.at_ms))
                .collect(),
            None => Vec::new(),
        };
        let held_by = |n: &NodeInfo, by: i64| {
            note.is_some_and(|note| note.held_ms.get(&n.name).is_some_and(|&at| at <= by))
        };
        let members_in_time = note.map_or(0, |note| {
            members
                .iter()
                .filter(|n| held_by(n, note.at_ms + NOTE_WITHIN_H * HOUR_MS))
                .count()
        });
        let note_verdict = match note {
            None => Verdict::Inconclusive("it published no note".into()),
            Some(_) if members.is_empty() => {
                Verdict::Inconclusive("no member's node was subscribed".into())
            }
            Some(_) if members_in_time == members.len() => Verdict::Met,
            Some(_) => Verdict::Missed,
        };
        isolated.push(Isolated {
            name: name.into(),
            started_h: hours(node.started_ms),
            listed_h: listed.as_ref().map(|(at, _)| hours(*at)),
            listed_by: listed.map(|(_, by)| by),
            usable_after_h,
            usable_at_end: own.usable_at(last).len(),
            listed_at_end,
            posts_after,
            posts_held,
            note_h: note.map(|n| hours(n.at_ms)),
            members: members.len(),
            members_in_time,
            members_at_end: members.iter().filter(|n| held_by(n, i64::MAX)).count(),
            holders_at_end: note.map_or(0, |n| n.held_ms.len().saturating_sub(1)),
            usable,
            posts: posts_verdict,
            note: note_verdict,
        });
    }

    // Askers taken, from each node's list as it changed.
    let mut taken = Vec::new();
    for n in &nodes {
        let log = &logs[n.name.as_str()];
        let keys: Vec<&str> = log.keys(PEERS).collect();
        for key in keys {
            let mut had = false;
            for (at, row) in log.history(PEERS, key) {
                let Some(row) = row else {
                    had = false;
                    continue;
                };
                let is = |column: &str, value: &str| {
                    row.get(column).and_then(Value::as_str) == Some(value)
                };
                if !had
                    && is("kind", "potential")
                    && is("source", "referral")
                    && row.get("referrer").is_none_or(Value::is_null)
                    && log.row_at(ANCHORS, key, *at).is_none()
                {
                    taken.push(Taken {
                        node: n.name.clone(),
                        asker: name_of(key),
                        at_h: hours(*at),
                        usable_before: log.counts_before(*at).usable,
                    });
                }
                had = true;
            }
        }
    }
    taken.sort_by(|a, b| a.at_h.total_cmp(&b.at_h));
    let (mut counted, mut turned_away) = (0, 0);
    let mut most_strangers: Option<(u64, String, i64)> = None;
    for n in &nodes {
        let mut before = 0;
        for day in &days[n.name.as_str()] {
            let strangers = diag_u64(&day.diag, &["introductions", "taken"])
                + diag_u64(&day.diag, &["anchors", "askers"]);
            let today = strangers.saturating_sub(before);
            before = strangers;
            if most_strangers
                .as_ref()
                .is_none_or(|(most, _, _)| today > *most)
            {
                most_strangers = Some((today, n.name.clone(), day.day));
            }
        }
        if let Some(day) = days[n.name.as_str()].last() {
            counted += diag_u64(&day.diag, &["anchors", "askers"]);
            turned_away += diag_u64(&day.diag, &["anchors", "askers_turned_away"]);
        }
    }
    let taken_with_enough = if taken.len() as u64 != counted {
        Verdict::Inconclusive(format!(
            "the lists show {} askers taken and the nodes counted {counted}",
            taken.len()
        ))
    } else if taken.iter().any(|t| t.usable_before >= ENOUGH) {
        Verdict::Missed
    } else {
        Verdict::Met
    };
    let strangers = match &most_strangers {
        Some((most, _, _)) if *most > STRANGERS_A_DAY => Verdict::Missed,
        Some(_) => Verdict::Met,
        None => Verdict::Inconclusive("no node's day was read".into()),
    };

    // The cases, beside those of a run of 2026-12-23.
    let mut cases = Vec::new();
    let mut cases_same = Verdict::NotJudged;
    if let Some(against) = against {
        let now: Summary = read_json(&dir.join("summary.json"))?;
        let then: Summary = read_json(&against.join("summary.json"))?;
        for c in &then.cases {
            let here = now.cases.iter().find(|x| x.id == c.id && x.node == c.node);
            let (was, is) = (ended(c), here.map_or("not in this run".into(), ended));
            cases.push(CaseBeside {
                id: c.id.clone(),
                node: c.node.clone(),
                same: was == is,
                then: was,
                now: is,
            });
        }
        cases_same = if cases.is_empty() {
            Verdict::Inconclusive("the run of then has no case".into())
        } else if cases.iter().all(|c| c.same) && cases.len() == now.cases.len() {
            Verdict::Met
        } else {
            Verdict::Missed
        };
    }
    Ok(Added {
        take_askers: meta.take_askers,
        isolated,
        taken,
        counted,
        turned_away,
        taken_with_enough,
        most_strangers,
        strangers,
        against: against.map(|p| p.display().to_string()),
        cases,
        cases_same,
    })
}

fn h(v: Option<f64>) -> String {
    v.map_or("–".into(), |v| format!("{v:.1}"))
}

fn rule(on: Option<bool>) -> &'static str {
    match on {
        Some(true) => "on at every node",
        Some(false) => "off at every node",
        None => "not in this build",
    }
}

/// The run's report of what the amendment of 2026-12-23 adds.
pub fn render(a: &Added) -> String {
    let mut out = String::new();
    let judged = a.take_askers == Some(true);
    let _ = writeln!(
        out,
        "\n## Nodes with no peer that others list, and askers (ADR 0047, amended 2026-12-23)\n"
    );
    let _ = writeln!(
        out,
        "**The asker rule: {}.** {}\n",
        rule(a.take_askers),
        if judged {
            "This run is held to the marks below."
        } else {
            "This is the side without the rule: the same is read and reported, and the marks \
             on the three nodes say what today's rules come to."
        }
    );
    let _ = writeln!(
        out,
        "| Node | Carries the community from (h) | First on another's list (h), whose | Hours from then to a usable peer | Usable peers at the end | Lists it's on at the end | Members' posts after, held | Its note (h) | Members' nodes holding it within 6 h, and at the end |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for i in &a.isolated {
        let _ = writeln!(
            out,
            "| {} | {:.1} | {}{} | {} | {} | {} | {} of {} | {} | {} and {} of {} |",
            i.name,
            i.started_h,
            h(i.listed_h),
            i.listed_by
                .as_ref()
                .map_or(String::new(), |by| format!(", {by}'s")),
            h(i.usable_after_h),
            i.usable_at_end,
            i.listed_at_end,
            i.posts_held,
            i.posts_after,
            h(i.note_h),
            i.members_in_time,
            i.members_at_end,
            i.members,
        );
    }
    let _ = writeln!(out);
    for i in &a.isolated {
        let _ = writeln!(
            out,
            "- **{}:** a usable peer within 24 hours of being listed: {}. At least 90% of the posts written after: {}. Its note at every member's node within 6 hours: {}.",
            i.name,
            words(&i.usable),
            words(&i.posts),
            words(&i.note),
        );
    }
    let _ = writeln!(
        out,
        "- **Askers taken as leads:** {} by the nodes' lists, {} by their own count, and {} turned away. No node with 4 usable peers took one: {}.",
        a.taken.len(),
        a.counted,
        a.turned_away,
        words(&a.taken_with_enough),
    );
    for t in &a.taken {
        let _ = writeln!(
            out,
            "  - {}'s node took {}'s at hour {:.1}, with {} usable peer(s).",
            t.node, t.asker, t.at_h, t.usable_before
        );
    }
    let _ = writeln!(
        out,
        "- **Strangers taken in a day, introductions and askers together:** {}. No node took more than 8: {}.",
        a.most_strangers
            .as_ref()
            .map_or("none read".into(), |(n, who, day)| {
                format!("at most {n}, by {who}'s node on day {day}")
            }),
        words(&a.strangers),
    );
    match &a.against {
        None => {
            let _ = writeln!(
                out,
                "- **The cases of 2026-12-23:** not set beside a run of then here (`osp-peers askers --against`)."
            );
        }
        Some(against) => {
            let _ = writeln!(
                out,
                "- **Every case ends as it did on 2026-12-23** (against `{against}`): {}.\n",
                words(&a.cases_same)
            );
            let _ = writeln!(out, "| Case | Node | Then | This run | |");
            let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
            for c in &a.cases {
                let _ = writeln!(
                    out,
                    "| {} | {} | {} | {} | {} |",
                    c.id,
                    c.node,
                    c.then,
                    c.now,
                    if c.same { "the same" } else { "**differs**" }
                );
            }
        }
    }
    out
}

/// What the amendment adds to the run under `dir`, and its report.
pub fn report(dir: &Path, against: Option<&Path>) -> Result<(Added, String)> {
    let added = read(dir, against)?;
    let text = render(&added);
    Ok((added, text))
}

/// Two runs of the world side by side: the rule off, and on, each with
/// its cases against a run of 2026-12-23 if one is named.
pub fn compare(off: &Path, on: &Path, against: Option<&Path>) -> Result<String> {
    let (a, b) = (read(off, against)?, read(on, against)?);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# The small world with the asker rule off and on (ADR 0047, amended 2026-12-23)\n"
    );
    let _ = writeln!(
        out,
        "- **Off:** `{}`, the rule {}.\n- **On:** `{}`, the rule {}.",
        off.display(),
        rule(a.take_askers),
        on.display(),
        rule(b.take_askers),
    );
    if a.take_askers != Some(false) || b.take_askers != Some(true) {
        let _ = writeln!(
            out,
            "\n**These two aren't the rule off and on, as their own files say: nothing below is a comparison.**"
        );
    }
    let _ = writeln!(out, "\n| | Off | On |\n| --- | --- | --- |");
    for (x, y) in a.isolated.iter().zip(&b.isolated) {
        let mut row = |what: &str, of: &dyn Fn(&Isolated) -> String| {
            let _ = writeln!(out, "| **{}:** {what} | {} | {} |", x.name, of(x), of(y));
        };
        row("first on another node's list, hour", &|i| h(i.listed_h));
        row("hours from then to a usable peer", &|i| {
            format!("{} ({})", h(i.usable_after_h), words(&i.usable))
        });
        row("usable peers at the end", &|i| i.usable_at_end.to_string());
        row("lists it's on at the end", &|i| i.listed_at_end.to_string());
        row("members' posts written after, held", &|i| {
            format!(
                "{} of {} ({})",
                i.posts_held,
                i.posts_after,
                words(&i.posts)
            )
        });
        row("its note at the members' nodes within 6 hours", &|i| {
            format!(
                "{} of {} ({})",
                i.members_in_time,
                i.members,
                words(&i.note)
            )
        });
    }
    let mut row = |what: &str, of: &dyn Fn(&Added) -> String| {
        let _ = writeln!(out, "| {what} | {} | {} |", of(&a), of(&b));
    };
    row("Askers taken: by the lists / by the nodes' count", &|x| {
        format!("{} / {}", x.taken.len(), x.counted)
    });
    row("Askers turned away", &|x| x.turned_away.to_string());
    row("No node with 4 usable peers took an asker", &|x| {
        words(&x.taken_with_enough)
    });
    row("The most strangers a node took in a day", &|x| {
        x.most_strangers
            .as_ref()
            .map_or("–".into(), |(n, who, day)| {
                format!("{n} ({who}, day {day})")
            })
    });
    row("No node took more than 8 strangers in a day", &|x| {
        words(&x.strangers)
    });
    row("Every case ends as it did on 2026-12-23", &|x| {
        words(&x.cases_same)
    });
    for (side, x) in [("off", &a), ("on", &b)] {
        for c in x.cases.iter().filter(|c| !c.same) {
            let _ = writeln!(
                out,
                "\n- With the rule {side}, case {} ({}) ended differently: then {}; now {}.",
                c.id, c.node, c.then, c.now
            );
        }
    }
    let held = |i: &Isolated| {
        [&i.usable, &i.posts, &i.note]
            .into_iter()
            .all(|v| *v == Verdict::Met)
    };
    let all = b.isolated.len() == NOTE_WRITERS.len()
        && b.isolated.iter().all(held)
        && b.taken_with_enough == Verdict::Met
        && b.strangers == Verdict::Met
        && b.cases_same == Verdict::Met;
    let _ = writeln!(
        out,
        "\n**With the rule on, {}.**",
        if all {
            "every mark is met"
        } else {
            "not every mark is met: see above. A mark that is inconclusive or not judged isn't met"
        }
    );
    Ok(out)
}
