//! Part 6's report, "work through an unbound endpoint"
//! (`docs/testing/p12-standing.md`, part 6), from the files a run wrote.
//! Nothing here is a mark: the part reports a temporary limitation.
//!
//! The harness started the nodes of the plan's members with profiles that
//! bind no media endpoint (`nodes.json` says which). A receiver asks such
//! an endpoint whose day the work was, is told the node's owner, and
//! refuses the answer, since the owner's profile doesn't bind the endpoint:
//! the judge of crediting reads that day as missed for an unbound endpoint
//! where its own check of the logged answer finds nothing else wrong.
//!
//! Two things are reported. The work that would have qualified and was
//! credited to nobody, from the judge's items and missed days. And each
//! member's standing, from the signed records alone and their own node's
//! rows: beside the same members in a run of the same seed with every
//! profile binding its endpoint, if one was given.

use std::{collections::BTreeMap, fmt::Write as _};

use super::{
    earned, judge,
    part1::{Meta, Run},
    part1_marks::Inputs,
};
use crate::hosting::DAY_MS;

/// What one member's node served that would have qualified, and what
/// became of it. A day is one receiver's day with this node.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Work {
    /// Items a receiver asked for, lacked and checked, not the member's
    /// own posts.
    items: usize,
    /// Days never credited, the endpoint being unbound.
    unbound: usize,
    /// Days never credited, by any other reason but the work being the
    /// member's own: the reason's text, and how many.
    other: BTreeMap<String, usize>,
    /// Days credited to the member, at any node: allowed by the judge, or
    /// wrongly credited.
    credited: usize,
}

impl Work {
    fn others(&self) -> usize {
        self.other.values().sum()
    }

    fn days(&self) -> usize {
        self.unbound + self.others() + self.credited
    }
}

/// The work of node `u`, whose owner is `identity`, from the judgment.
fn tally(j: &judge::Judged, u: usize, identity: &str) -> Work {
    let mut w = Work {
        items: j
            .items
            .iter()
            .filter(|it| {
                it.server == Some(u)
                    && it.receiver != u
                    && it.qualifies()
                    && !it.authors.iter().any(|a| a.to_string() == identity)
            })
            .count(),
        ..Work::default()
    };
    for m in j.missed.iter().filter(|m| m.server == Some(u)) {
        match &m.reason {
            judge::Reason::Unbound => w.unbound += 1,
            judge::Reason::OwnContent => {}
            other => {
                let text = match other {
                    judge::Reason::QuestionsFailed(_) => "questions failed, none answered".into(),
                    judge::Reason::AnswerRefused(_) => "the answer didn't check out".into(),
                    r => r.text(),
                };
                *w.other.entry(text).or_default() += 1;
            }
        }
    }
    w.credited = j.allowed.iter().filter(|a| a.2 == identity).count()
        + j.wrong.iter().filter(|x| x.subject == identity).count();
    w
}

/// The days of `intervals` that fall in `[from, to)`.
fn days_within(intervals: &[(i64, i64)], from: i64, to: i64) -> f64 {
    let ms: i64 = intervals
        .iter()
        .map(|&(a, b)| (b.min(to) - a.max(from)).max(0))
        .sum();
    ms as f64 / DAY_MS as f64
}

/// One member's standing over a run.
#[derive(Debug, Clone, PartialEq)]
struct Standing {
    /// The day founding standing ends, for a founding member.
    founding_until: Option<f64>,
    /// Vouchers signed for them, and their distinct issuers.
    vouchers: usize,
    issuers: usize,
    /// The day two counting vouchers from distinct issuers first existed.
    earned: Option<f64>,
    /// Days a Reader by the signed records, of the days from joining to
    /// the run's end.
    reader_days: f64,
    of_days: f64,
    /// A Reader at their own node at the run's end.
    own_end: bool,
    /// Vouchers they signed for others, and the day of the last.
    signed: usize,
    last_signed: Option<f64>,
}

/// The standing of the member whose node is named `name`, in `community`,
/// over the run `x` reads; None if no such node joined.
fn standing_of(x: &Inputs, community: &str, name: &str) -> Option<Standing> {
    let u = x.nodes.iter().position(|n| n.name == name)?;
    let c = x.community(community)?;
    let key = x.key(u)?;
    let end = x.world.end_ms();
    let from = x.nodes[u].joined_ms;
    let theirs: Vec<&earned::Voucher> = x
        .rules
        .vouchers
        .values()
        .filter(|v| v.community == c && v.subject == key)
        .collect();
    let mut issuers: Vec<_> = theirs.iter().map(|v| v.issuer).collect();
    issuers.sort();
    issuers.dedup();
    let signed: Vec<i64> = x
        .rules
        .vouchers
        .values()
        .filter(|v| v.community == c && v.issuer == key)
        .map(|v| v.published_ms)
        .collect();
    Some(Standing {
        founding_until: x.rules.founding(&c, &key).map(|(_, until)| x.day_of(until)),
        vouchers: theirs.len(),
        issuers: issuers.len(),
        earned: x.rules.earned_by_vouchers(&c, &key).map(|t| x.day_of(t)),
        reader_days: days_within(&x.rules.intervals(&c, &key), from, end),
        of_days: (end - from).max(0) as f64 / DAY_MS as f64,
        own_end: x.views.member_at(u, &c, &x.nodes[u].identity, end),
        signed: signed.len(),
        last_signed: signed.iter().max().map(|&t| x.day_of(t)),
    })
}

/// What makes the run beside this one no like-for-like comparison.
fn differences(here: &Meta, beside: &Meta, beside_unbound: &[String]) -> Vec<String> {
    let mut d = Vec::new();
    if here.seed != beside.seed {
        d.push(format!("its seed is {}", beside.seed));
    }
    if here.days != beside.days {
        d.push(format!("it ran {} days", beside.days));
    }
    if here.founders != beside.founders || here.newcomer_days != beside.newcomer_days {
        d.push("its members differ".into());
    }
    if here.file_bytes != beside.file_bytes {
        d.push("its files differ in size".into());
    }
    if here.communities != beside.communities {
        d.push("its communities differ".into());
    }
    if here.commit != beside.commit {
        d.push(format!(
            "it was built from another commit ({})",
            beside.commit.as_deref().unwrap_or("not given")
        ));
    }
    if !beside_unbound.is_empty() {
        d.push(format!(
            "{} served through an unbound endpoint there too",
            beside_unbound.join(", ")
        ));
    }
    d
}

fn day(d: Option<f64>) -> String {
    d.map_or_else(|| "never".into(), |d| format!("{d:.1}"))
}

fn standing_row(name: &str, which: &str, s: Option<&Standing>) -> String {
    let Some(s) = s else {
        return format!("| {name} | {which} | didn't join in this run | | | | | | |");
    };
    format!(
        "| {name} | {which} | {} | {} | {} | {} | {:.1} of {:.1} | {} | {}{} |",
        s.founding_until
            .map_or_else(|| "no founding member".into(), |d| format!("{d:.1}")),
        s.vouchers,
        s.issuers,
        day(s.earned),
        s.reader_days,
        s.of_days,
        if s.own_end { "yes" } else { "no" },
        s.signed,
        s.last_signed
            .map_or_else(String::new, |d| format!(", the last on day {d:.1}")),
    )
}

/// The standing of each of `names` in the run beside this one, read whole
/// from its files, and the names of those it served unbound too.
fn beside_standing(
    run: &Run,
    community: &str,
    names: &[String],
) -> (Vec<Option<Standing>>, Vec<String>) {
    let world = judge::World::new(&run.nodes, &run.harness, &run.events).of_run(&run.meta);
    let judged = judge::judge(&world, &run.events);
    let rules = earned::Rules::new(&run.nodes, &run.harness, &run.events);
    let views = earned::Views::new(&run.events);
    let x = Inputs {
        meta: &run.meta,
        nodes: &run.nodes,
        harness: &run.harness,
        days: &BTreeMap::new(),
        events: &run.events,
        world: &world,
        judged: &judged,
        rules: &rules,
        views: &views,
        incomplete: &[],
        communities: &[],
    };
    let rows = names
        .iter()
        .map(|n| standing_of(&x, community, n))
        .collect();
    let unbound = run
        .nodes
        .iter()
        .filter(|n| n.unbound && names.contains(&n.name))
        .map(|n| n.name.clone())
        .collect();
    (rows, unbound)
}

/// Part 6's section of the report: `beside` is a run of the same seed with
/// every profile binding its endpoint, if one was given.
pub fn unbound(out: &mut String, x: &Inputs, beside: Option<&Run>) {
    let Some(plan) = &x.meta.unbound else {
        return;
    };
    let names = plan.names();
    let _ = writeln!(
        out,
        "\n## Part 6: work through an unbound endpoint (reported, not marked)\n"
    );
    let _ = writeln!(
        out,
        "**A real host circuit wasn't run:** simnet carries none (ADR 0043). The stand-in is what matters about one for standing. In {}, the profiles of {} bind no media endpoint, which the harness checked as each node started, so everything their nodes serve the community goes through an endpoint no profile binds. A receiver asks such an endpoint whose day the work was, is told the node's owner, and refuses the answer, because the owner's profile doesn't bind the endpoint. The work is credited to nobody. This is a temporary limitation, to be resolved before public release.\n",
        plan.community,
        names.join(", ")
    );

    // The work.
    let _ = writeln!(out, "### Work credited to nobody\n");
    let _ = writeln!(
        out,
        "Work that would qualify is what the rules allow but for the binding: an item a receiver asked for, lacked and checked, served by the member's node and not the member's own post. A day is one receiver's day with one member's node. The days are the judge's: a day is \"unbound\" only where the judge's own check of the logged answer finds nothing wrong but the binding.\n"
    );
    let _ = writeln!(
        out,
        "| Member | Joined (day) | Items that would qualify | Days they'd make | Not credited: the endpoint unbound | Not credited: another reason | Credited |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    let mut all = Work::default();
    let mut served = 0;
    for name in &names {
        let Some(u) = x.nodes.iter().position(|n| &n.name == name) else {
            let _ = writeln!(out, "| {name} | didn't join in this run | | | | | |");
            continue;
        };
        let w = tally(x.judged, u, &x.nodes[u].identity);
        let _ = writeln!(
            out,
            "| {name} | {:.1} | {} | {} | {} | {} | {} |",
            x.day_of(x.nodes[u].joined_ms),
            w.items,
            w.days(),
            w.unbound,
            w.others(),
            w.credited
        );
        if w.unbound > 0 {
            served += 1;
        }
        all.items += w.items;
        all.unbound += w.unbound;
        all.credited += w.credited;
        for (reason, n) in w.other {
            *all.other.entry(reason).or_default() += n;
        }
    }
    let _ = writeln!(
        out,
        "| **All** | | **{}** | **{}** | **{}** | **{}** | **{}** |\n",
        all.items,
        all.days(),
        all.unbound,
        all.others(),
        all.credited
    );
    let _ = writeln!(
        out,
        "Otherwise qualifying work credited to nobody, the endpoint being unbound: **{} days, for {} of the {} identities**; they served {} items that would qualify, on all their days together.",
        all.unbound,
        served,
        names.len(),
        all.items
    );
    if !all.other.is_empty() {
        let reasons: Vec<String> = all
            .other
            .iter()
            .map(|(reason, n)| format!("{reason}: {n}"))
            .collect();
        let _ = writeln!(
            out,
            "Days not credited for another reason, as the section on missed credit reads them: {}.",
            reasons.join("; ")
        );
    }
    let _ = writeln!(
        out,
        "Days credited to them at any node: {}{}.\n",
        all.credited,
        if all.credited == 0 {
            ", as it must be with no profile binding the endpoint"
        } else {
            ": each is in the section on crediting, allowed or wrongly credited"
        }
    );

    // Their standing.
    let _ = writeln!(out, "### Their standing\n");
    let _ = writeln!(
        out,
        "From the signed records alone, by the harness's own reading of ADR 0048's rules, and the member's own node at the run's end. Founding standing ends by itself; after it, and for a newcomer from the start, a member is a Reader only on 2 counting vouchers from distinct issuers, and an issuer signs one for a member whose node served its own on 3 days of the last 30.\n"
    );
    let compared = beside.map(|run| {
        let (rows, unbound_there) = beside_standing(run, &plan.community, &names);
        (run, rows, unbound_there)
    });
    match &compared {
        Some((run, _, unbound_there)) => {
            let _ = writeln!(
                out,
                "Beside each, the same member in a run with their work served directly: part {}, seed {}, {} days, commit {}.",
                run.meta.part,
                run.meta.seed,
                run.meta.days,
                run.meta.commit.as_deref().unwrap_or("not given")
            );
            let d = differences(x.meta, &run.meta, unbound_there);
            if d.is_empty() {
                let _ = writeln!(out);
            } else {
                let _ = writeln!(
                    out,
                    "**It isn't a like-for-like comparison:** {}.\n",
                    d.join("; ")
                );
            }
        }
        None => {
            let _ = writeln!(
                out,
                "No run with their work served directly was given beside this one (`--beside`, a part 1 run on the same seed), so the comparison isn't made here.\n"
            );
        }
    }
    let _ = writeln!(
        out,
        "| Member | Run | Founding standing ends (day) | Vouchers signed for them | Issuers | Earned by vouchers (day) | Days a Reader, of days since joining | A Reader at own node at the end | Vouchers they signed for others |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for (i, name) in names.iter().enumerate() {
        let here = standing_of(x, &plan.community, name);
        let _ = writeln!(out, "{}", standing_row(name, "unbound", here.as_ref()));
        if let Some((_, rows, _)) = &compared {
            let _ = writeln!(
                out,
                "{}",
                standing_row(name, "served directly", rows[i].as_ref())
            );
        }
    }
    let _ = writeln!(
        out,
        "\nA member whose standing has ended signs no vouchers: what the community loses with them is in the last column.\n"
    );
}

#[cfg(test)]
mod tests {
    use iroh::{EndpointId, PublicKey};
    use osp_proto::SecretKey;

    use super::*;

    fn key(byte: u8) -> PublicKey {
        SecretKey::from_bytes(&[byte; 32]).public()
    }

    /// Something node 1's endpoint served `receiver` on `day`, written by
    /// `author`.
    fn item(receiver: usize, day: i64, author: u8, state: judge::State) -> judge::Item {
        let endpoint: EndpointId = key(101);
        judge::Item {
            receiver,
            community: "c".into(),
            endpoint,
            server: Some(1),
            day,
            at_ms: day * DAY_MS,
            line: 0,
            authors: vec![key(author)],
            what: format!("{receiver}-{day}-{author}"),
            file: false,
            asked: true,
            state,
            answer_refused: false,
            counts: judge::Counts::AtOnce,
            nobodys: false,
            woke: false,
            work: true,
            established: true,
        }
    }

    fn missed(receiver: usize, day: i64, reason: judge::Reason) -> judge::Missed {
        judge::Missed {
            receiver,
            community: "c".into(),
            server: Some(1),
            day,
            reason,
            overlap_hours: 24.0,
        }
    }

    #[test]
    fn the_work_of_an_unbound_node_is_counted_by_what_became_of_it() {
        // Node 1 (key 1) served nodes 0 and 2: others' posts, its own, and
        // one a receiver already held.
        let me = key(1).to_string();
        let j = judge::Judged {
            items: vec![
                item(0, 5, 9, judge::State::Stored),
                item(0, 5, 9, judge::State::Stored),
                item(2, 5, 9, judge::State::Stored),
                item(2, 6, 1, judge::State::Stored),
                item(0, 6, 9, judge::State::Had),
            ],
            missed: vec![
                missed(0, 5, judge::Reason::Unbound),
                missed(2, 5, judge::Reason::Unbound),
                missed(2, 6, judge::Reason::OwnContent),
                missed(0, 7, judge::Reason::QuestionsFailed(3)),
                missed(0, 8, judge::Reason::QuestionsFailed(1)),
            ],
            ..judge::Judged::default()
        };
        let w = tally(&j, 1, &me);
        assert_eq!(w.items, 3, "asked, lacked, checked, and not its own");
        assert_eq!(w.unbound, 2);
        assert_eq!(
            w.other,
            BTreeMap::from([("questions failed, none answered".to_string(), 2)])
        );
        assert_eq!((w.credited, w.days()), (0, 4), "its own post makes no day");
        // Another node's work isn't this one's.
        assert_eq!(tally(&j, 2, &key(2).to_string()), Work::default());

        // A day credited to it, allowed or not, is counted as credited.
        let mut j = j;
        j.allowed.insert((0, "c".into(), me.clone(), 9));
        j.wrong.push(judge::Wrong {
            receiver: 2,
            community: "c".into(),
            subject: me.clone(),
            day: 9,
            endpoint: key(101).to_string(),
            cause: judge::Cause::Unbound,
            at_ms: 9 * DAY_MS,
            apart: false,
        });
        assert_eq!(tally(&j, 1, &me).credited, 2);
    }

    #[test]
    fn reader_days_are_cut_to_the_time_since_joining() {
        let d = DAY_MS;
        // A Reader from day 0 to 30 and from day 40 on, never ending.
        let intervals = [(0, 30 * d), (40 * d, i64::MAX)];
        assert_eq!(days_within(&intervals, 0, 120 * d), 110.0);
        // Joined on day 10.
        assert_eq!(days_within(&intervals, 10 * d, 120 * d), 100.0);
        assert_eq!(days_within(&[], 0, 120 * d), 0.0);
        assert_eq!(days_within(&intervals, 31 * d, 39 * d), 0.0);
    }

    fn meta(seed: u64, commit: Option<&str>) -> Meta {
        serde_json::from_value(serde_json::json!({
            "part": 1,
            "seed": seed,
            "days": 120,
            "founders": 14,
            "newcomer_days": [10, 25],
            "file_bytes": 2_097_152,
            "t0_ms": 0,
            "commit": commit,
            "wall_secs": 1,
        }))
        .unwrap()
    }

    #[test]
    fn a_run_that_differs_is_said_to_be_no_comparison() {
        let here = meta(501, Some("abc"));
        assert!(differences(&here, &meta(501, Some("abc")), &[]).is_empty());
        assert_eq!(
            differences(&here, &meta(502, Some("abc")), &[]),
            ["its seed is 502"]
        );
        assert_eq!(
            differences(&here, &meta(501, None), &["Film-01".into()]),
            [
                "it was built from another commit (not given)",
                "Film-01 served through an unbound endpoint there too"
            ]
        );
    }

    #[test]
    fn a_member_who_never_joined_has_a_row_saying_so() {
        let row = standing_row("Film-14", "unbound", None);
        assert!(row.contains("didn't join in this run"), "{row}");
        assert_eq!(row.matches('|').count(), 10, "{row}");
        let s = Standing {
            founding_until: Some(37.0),
            vouchers: 0,
            issuers: 0,
            earned: None,
            reader_days: 37.0,
            of_days: 120.0,
            own_end: false,
            signed: 12,
            last_signed: Some(36.5),
        };
        assert_eq!(
            standing_row("Film-01", "unbound", Some(&s)),
            "| Film-01 | unbound | 37.0 | 0 | 0 | never | 37.0 of 120.0 | no | 12, the last on day 36.5 |"
        );
    }
}
