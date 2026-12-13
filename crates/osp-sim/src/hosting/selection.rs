//! What part 1's report shows beside the diagnostic for run C (P12 4.6,
//! the maintainer's decisions of 2026-12-07): how nodes picked the sources
//! of community files (ADR 0047 §4.4, amended 2026-12-07); who fetched whole
//! files from Alice, with what else they could have asked; and whose
//! introductions were turned away, and when. A run from before these were
//! recorded says so in each section.

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
};

use osp_node::community::{
    AttemptsByOutcome, ByReferral, CommunityDiag, CommunityTraffic, ServedFetch, SourceTier,
};
use serde::{Deserialize, Serialize};

use super::{
    DAY_MS, HOUR_MS,
    growth::{Day, FULL_DAY_H, Hour, Newcomer},
    quantile, show,
};

/// Introductions a subscriber takes in one community a day (ADR 0047
/// §4.2, as built: `MAX_INTRODUCED_A_DAY`), all introducers together.
const INTRODUCED_A_DAY: u64 = 8;

/// Whole files one group of sources sent subscribers in a day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ServedBy {
    pub files: usize,
    /// By what the fetcher knew of the source: confirmed, claimed, explored.
    pub by_tier: [usize; 3],
    /// Sent by an author's node, offered after the peers (ADR 0047 item 5).
    #[serde(default)]
    pub by_author: usize,
    /// Sent by a host a busy author's node named (ADR 0047, part E).
    #[serde(default)]
    pub by_named: usize,
    /// Sent by a peer that announced the file (ADR 0047, amended
    /// 2026-12-13).
    #[serde(default)]
    pub by_announced: usize,
    /// Asked first among the sources.
    pub first: usize,
    /// Others offered that the fetcher knew as holders, summed, and the
    /// files with none.
    pub known_others: usize,
    pub no_known_other: usize,
    /// Others among the fetcher's reachable peers holding the file online
    /// at the last hour's end, summed, and the files with none.
    pub other_holders: usize,
    pub no_other_holder: usize,
    /// Fetchers by their reachable peers at the last hour's end: under 3,
    /// 3 to 9, 10 to 29, 30 or more.
    pub by_fetcher_peers: [usize; 4],
    /// Fetchers in their first day.
    pub newcomers: usize,
}

/// A day's whole files fetched by subscribers, Alice's apart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ServedSeen {
    pub alice: ServedBy,
    pub others: ServedBy,
}

impl ServedSeen {
    /// One whole file fetched: `s` as the fetcher saw it, with what the
    /// harness knew at the last hour's end: the fetcher's reachable peers,
    /// and how many of them other than the source held the file online.
    pub fn note(
        &mut self,
        from_alice: bool,
        s: &ServedFetch,
        fetcher_peers: usize,
        other_holders: usize,
        newcomer: bool,
    ) {
        let b = if from_alice {
            &mut self.alice
        } else {
            &mut self.others
        };
        b.files += 1;
        match s.tier {
            SourceTier::Author => b.by_author += 1,
            SourceTier::Named => b.by_named += 1,
            SourceTier::Announced => b.by_announced += 1,
            t => b.by_tier[t as usize] += 1,
        }
        b.first += usize::from(s.position == 0);
        b.known_others += s.known_others;
        b.no_known_other += usize::from(s.known_others == 0);
        b.other_holders += other_holders;
        b.no_other_holder += usize::from(other_holders == 0);
        b.by_fetcher_peers[match fetcher_peers {
            0..3 => 0,
            3..10 => 1,
            10..30 => 2,
            _ => 3,
        }] += 1;
        b.newcomers += usize::from(newcomer);
    }
}

/// Who an introduction came from, as the harness saw them then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Introducer {
    /// A newcomer in its first day, without its reachable peers yet.
    Short,
    /// A newcomer in its first day that had them by the last hour's end.
    Had,
    /// A subscriber past its first day, or Alice.
    Settled,
}

/// One UTC day's introductions, the day a node's limit of 8 counts by.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct IntroDay {
    pub utc_day: i64,
    /// The test hour the UTC day began at, from the run's start.
    pub starts_at_h: f64,
    pub short: ByReferral,
    pub had: ByReferral,
    pub settled: ByReferral,
}

/// A receiver that took its 8th introduction of a UTC day, and when: hours
/// into the UTC day.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Saturated {
    pub utc_day: i64,
    pub receiver: usize,
    pub at_h: f64,
}

/// Introductions as the harness takes them, every round.
#[derive(Debug, Default)]
pub struct Intros {
    pub days: BTreeMap<i64, IntroDay>,
    pub saturated: Vec<Saturated>,
    taken: HashMap<(i64, usize), u64>,
}

impl Intros {
    /// `taken`: what `receiver` made of `introducer`'s introductions since
    /// the last round, at `now_ms` on the test clock that began at `t0`.
    pub fn note(
        &mut self,
        receiver: usize,
        introducer: Introducer,
        taken: &ByReferral,
        now_ms: i64,
        t0: i64,
    ) {
        let utc_day = now_ms.div_euclid(DAY_MS);
        let day = self.days.entry(utc_day).or_insert_with(|| IntroDay {
            utc_day,
            starts_at_h: (utc_day * DAY_MS - t0) as f64 / HOUR_MS as f64,
            ..IntroDay::default()
        });
        let by = match introducer {
            Introducer::Short => &mut day.short,
            Introducer::Had => &mut day.had,
            Introducer::Settled => &mut day.settled,
        };
        *by = by.plus(taken);
        if taken.taken == 0 {
            return;
        }
        let n = self.taken.entry((utc_day, receiver)).or_default();
        let before = *n;
        *n += taken.taken;
        if before < INTRODUCED_A_DAY && *n >= INTRODUCED_A_DAY {
            self.saturated.push(Saturated {
                utc_day,
                receiver,
                at_h: (now_ms - utc_day * DAY_MS) as f64 / HOUR_MS as f64,
            });
        }
        self.taken.retain(|(d, _), _| *d >= utc_day - 1);
    }
}

pub(super) fn attempts(a: &AttemptsByOutcome) -> u64 {
    a.completed
        + a.busy
        + a.not_hosting
        + a.bad_data
        + a.unreachable
        + a.failed
        + a.handed_on
        + a.stopped
        + a.not_tried
}

fn per(a: usize, b: usize) -> String {
    if b == 0 {
        "-".into()
    } else {
        format!("{:.1}", a as f64 / b as f64)
    }
}

/// The run's picking of sources, by day (ADR 0047 §4.4, amended
/// 2026-12-07).
pub fn sources_section(out: &mut String, by_day: &[(i64, CommunityDiag)]) {
    let _ = writeln!(
        out,
        "\n### Picking sources\n\nAs amended 2026-12-07: a fetch asks the peers whose copy it confirmed in the last 7 days first, then those that claimed it in the last 2 hours, each at random among equals, then up to 3 peers nothing current is known of, then, with no counting, the nodes of the file's authors as their profiles name them (ADR 0047 item 5). A peer or an author's node that said in the last 2 hours that it doesn't hold the file, or couldn't be reached for it, is left out unless it claimed the file or a piece checked out since; a file every ready peer is left out for isn't picked. Nothing is held against those peers.\n"
    );
    if by_day
        .iter()
        .all(|(_, x)| x.selection == Default::default())
    {
        let _ = writeln!(
            out,
            "Not recorded in this run: it picked sources at random among its reachable peers."
        );
        return;
    }
    let _ = writeln!(
        out,
        "| Day | Files passed over, no source | Downloads with a known holder / exploring only | Offered: confirmed / claimed / explored / author | Left out: said no or unreachable / unknown past 3 | Attempts: confirmed (done) | Claimed (done) | Explored (done, not hosting) | Author's node (done, unreachable) |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(9));
    for (d, x) in by_day {
        let s = &x.selection;
        let _ = writeln!(
            out,
            "| {d} | {} | {} / {} | {} / {} / {} / {} | {} / {} | {} ({}) | {} ({}) | {} ({}, {}) | {} ({}, {}) |",
            s.no_source,
            s.with_known,
            s.exploring,
            s.offered_confirmed,
            s.offered_claimed,
            s.offered_explored,
            s.offered_author,
            s.avoided,
            s.unexplored,
            attempts(&s.confirmed),
            s.confirmed.completed,
            attempts(&s.claimed),
            s.claimed.completed,
            attempts(&s.explored),
            s.explored.completed,
            s.explored.not_hosting,
            attempts(&s.author),
            s.author.completed,
            s.author.unreachable,
        );
    }
    let _ = writeln!(
        out,
        "\nWords against copies noted (files a `have` answer left out; piece checks and fetch attempts that said not held or couldn't reach the peer), and those a later claim or confirmation ended.\n"
    );
    let _ = writeln!(
        out,
        "| Day | `have`: no | Piece check: no / unreachable | Fetch: no / unreachable | Ended by a claim or confirmation |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(5));
    for (d, x) in by_day {
        let s = &x.selection;
        let _ = writeln!(
            out,
            "| {d} | {} | {} / {} | {} / {} | {} |",
            s.no_have,
            s.no_check,
            s.unreachable_check,
            s.no_fetch,
            s.unreachable_fetch,
            s.superseded
        );
    }
}

fn mib(b: u64) -> f64 {
    b as f64 / (1 << 20) as f64
}

/// Alice's upload: how much by kind, how many knew her, and for each whole
/// file she sent, what else the fetcher could have asked.
pub fn alice_section(out: &mut String, days: &[Day], hours: &[Hour]) {
    let _ = writeln!(
        out,
        "\n### Alice's upload\n\nWhat Alice's node sent by kind, all nodes' whole files beside hers, and the subscribers online with Alice among their reachable peers at the hour's end (the mean over the day's hours) against a subscriber's mean.\n"
    );
    // Runs before these were recorded have no count of who knew Alice.
    let recorded = days.iter().any(|d| d.served != ServedSeen::default());
    let _ = writeln!(
        out,
        "| Day | Records (MiB) | Files (MiB) | Whole files: Alice / all | `have` answers (MiB) | Piece checks (MiB) | Knew Alice | Knew a subscriber (mean) |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(8));
    for d in days {
        let alice = d.sent.first().copied().unwrap_or_default();
        let all_files: u64 = d
            .sent
            .iter()
            .map(|t: &CommunityTraffic| t.whole_files)
            .sum();
        let day_hours: Vec<&Hour> = hours.iter().filter(|h| h.hour / 24 == d.day).collect();
        let knew = |f: &dyn Fn(&Hour) -> f64| {
            if day_hours.is_empty() {
                0.0
            } else {
                day_hours.iter().map(|h| f(h)).sum::<f64>() / day_hours.len() as f64
            }
        };
        let alice_known = knew(&|h| h.peer_tables.alice as f64);
        let mean_known = knew(&|h| {
            let others = h.peer_tables.reachable.saturating_sub(h.peer_tables.alice);
            others as f64 / h.started.saturating_sub(1).max(1) as f64
        });
        let alice_known = if recorded {
            format!("{alice_known:.1}")
        } else {
            "not recorded".into()
        };
        let _ = writeln!(
            out,
            "| {} | {:.1} | {:.1} | {} / {} | {:.1} | {:.1} | {alice_known} | {:.1} |",
            d.day,
            mib(alice.record_bytes),
            mib(alice.media_bytes),
            alice.whole_files,
            all_files,
            mib(alice.have_bytes),
            mib(alice.check_bytes),
            mean_known
        );
    }
    if days.iter().all(|d| d.served == ServedSeen::default()) {
        let _ = writeln!(out, "\nWho fetched from Alice wasn't recorded in this run.");
        return;
    }
    let _ = writeln!(
        out,
        "\nWhole files subscribers fetched, by the source that sent them: what the fetcher knew of it (confirmed / claimed / announced / explored / the author's node / a host the author's node named), whether it was asked first, the other known holders the fetch was offered (a mean, and files with none), and the other subscribers among the fetcher's reachable peers holding the file online at the last hour's end (a mean, and files with none); then the fetchers by their reachable peers then (under 3 / 3–9 / 10–29 / 30+) and those in their first day.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Sent by | Files | Confirmed / claimed / announced / explored / author / named | Asked first | Known others offered (none) | Other holders among its peers (none) | Fetcher's peers <3 / 3–9 / 10–29 / 30+ | Fetcher in its first day |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(9));
    for d in days {
        for (who, b) in [("Alice", &d.served.alice), ("others", &d.served.others)] {
            let _ = writeln!(
                out,
                "| {} | {who} | {} | {} / {} / {} / {} / {} / {} | {} | {} ({}) | {} ({}) | {} / {} / {} / {} | {} |",
                d.day,
                b.files,
                b.by_tier[0],
                b.by_tier[1],
                b.by_announced,
                b.by_tier[2],
                b.by_author,
                b.by_named,
                b.first,
                per(b.known_others, b.files),
                b.no_known_other,
                per(b.other_holders, b.files),
                b.no_other_holder,
                b.by_fetcher_peers[0],
                b.by_fetcher_peers[1],
                b.by_fetcher_peers[2],
                b.by_fetcher_peers[3],
                b.newcomers
            );
        }
    }
}

/// Whose introductions receivers took and turned away, a UTC day at a
/// time, when receivers took their 8th, and what became of the newcomers
/// that stayed short of peers.
pub fn introductions_section(
    out: &mut String,
    intro_days: &[IntroDay],
    saturated: &[Saturated],
    newcomers: &BTreeMap<usize, Newcomer>,
) {
    let _ = writeln!(
        out,
        "\n### Introductions turned away\n\nA subscriber takes at most {INTRODUCED_A_DAY} introductions a community a UTC day, from anyone it doesn't know yet; past that it turns them away as too many. By introducer: a newcomer in its first day still short of its peers, one that had them by the last hour's end, and a subscriber past its first day. A cell is taken / too many / full.\n"
    );
    if intro_days.is_empty() {
        let _ = writeln!(
            out,
            "Not recorded in this run apart from the counts in \"Introductions and referrals\"."
        );
        return;
    }
    let _ = writeln!(
        out,
        "| UTC day (from test hour) | Short newcomers | Newcomers with peers | Settled | Receivers that took their {INTRODUCED_A_DAY} | Hours into the day they did: 10th / median / 90th |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(6));
    let cell = |b: &ByReferral| format!("{} / {} / {}", b.taken, b.too_many, b.full);
    for d in intro_days {
        let mut at: Vec<f64> = saturated
            .iter()
            .filter(|s| s.utc_day == d.utc_day)
            .map(|s| s.at_h)
            .collect();
        at.sort_by(f64::total_cmp);
        let _ = writeln!(
            out,
            "| {} ({:.1}) | {} | {} | {} | {} | {} / {} / {} |",
            d.utc_day - intro_days[0].utc_day,
            d.starts_at_h,
            cell(&d.short),
            cell(&d.had),
            cell(&d.settled),
            at.len(),
            show(quantile(&at, 0.1)),
            show(quantile(&at, 0.5)),
            show(quantile(&at, 0.9)),
        );
    }

    // The newcomers online all their first day that stayed short.
    let short: Vec<&Newcomer> = newcomers
        .values()
        .filter(|c| c.first_day_online_h >= FULL_DAY_H && c.peers_at_hour.is_none())
        .collect();
    if short.is_empty() || short.iter().all(|c| c.introduced_to.is_empty()) {
        return;
    }
    let sat_at = |day: i64, receiver: usize| -> Option<f64> {
        saturated
            .iter()
            .find(|s| s.utc_day == day && s.receiver == receiver)
            .map(|s| s.at_h)
    };
    let full_on_join = short
        .iter()
        .filter(|c| {
            let day = c.joined_ms.div_euclid(DAY_MS);
            let into = (c.joined_ms - day * DAY_MS) as f64 / HOUR_MS as f64;
            sat_at(day, c.contact).is_some_and(|at| at <= into)
        })
        .count();
    let contact_refused = short
        .iter()
        .filter(|c| {
            c.introduced_to
                .get(&c.contact)
                .is_some_and(|b| b.too_many > 0 && b.taken == 0)
        })
        .count();
    let taken_anywhere = short
        .iter()
        .filter(|c| c.introduced_to.values().any(|b| b.taken > 0))
        .count();
    let mut receivers: Vec<f64> = short.iter().map(|c| c.introduced_to.len() as f64).collect();
    receivers.sort_by(f64::total_cmp);
    let sum = short
        .iter()
        .flat_map(|c| c.introduced_to.values())
        .fold(ByReferral::default(), |a, b| a.plus(b));
    let mut joined_into: Vec<f64> = short
        .iter()
        .map(|c| {
            let day = c.joined_ms.div_euclid(DAY_MS);
            (c.joined_ms - day * DAY_MS) as f64 / HOUR_MS as f64
        })
        .collect();
    joined_into.sort_by(f64::total_cmp);
    let _ = writeln!(
        out,
        "\nThe {} newcomers online all their first day that stayed short of peers introduced themselves to {} subscribers at the median in it (their contact among them), {} times in all: taken {}, known {}, too many {}, full {}. {} were taken by anyone; {} were turned away by their contact every time as too many; {} joined after their contact had taken its {INTRODUCED_A_DAY} for that UTC day. They joined at a median of {} hours into the UTC day.",
        short.len(),
        show(quantile(&receivers, 0.5)),
        sum.taken + sum.known + sum.too_many + sum.full + sum.excluded + sum.not_subscribed,
        sum.taken,
        sum.known,
        sum.too_many,
        sum.full,
        taken_anywhere,
        contact_refused,
        full_on_join,
        show(quantile(&joined_into, 0.5)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(n: u8) -> iroh::EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
    }

    /// A receiver's 8th introduction of a UTC day is when it saturates,
    /// counted by the day it falls in; each introducer's kind apart.
    #[test]
    fn a_receiver_saturates_at_its_eighth_introduction_of_the_day() {
        let mut i = Intros::default();
        let t0 = 10 * DAY_MS + 8 * HOUR_MS;
        let taken = |n: u64| ByReferral {
            taken: n,
            ..ByReferral::default()
        };
        let refused = ByReferral {
            too_many: 2,
            ..ByReferral::default()
        };
        i.note(1, Introducer::Had, &taken(5), t0 + HOUR_MS, t0);
        i.note(1, Introducer::Settled, &taken(2), t0 + 2 * HOUR_MS, t0);
        assert!(i.saturated.is_empty());
        i.note(1, Introducer::Had, &taken(1), t0 + 3 * HOUR_MS, t0);
        assert_eq!(i.saturated.len(), 1);
        assert_eq!(i.saturated[0].at_h, 11.0);
        i.note(1, Introducer::Short, &refused, t0 + 4 * HOUR_MS, t0);
        // The next UTC day starts afresh, 16 test hours in.
        i.note(1, Introducer::Short, &taken(1), t0 + 17 * HOUR_MS, t0);
        let days: Vec<&IntroDay> = i.days.values().collect();
        assert_eq!(days.len(), 2);
        assert_eq!((days[0].had.taken, days[0].short.too_many), (6, 2));
        assert_eq!(days[1].starts_at_h, 16.0);
        assert_eq!(days[1].short.taken, 1);
        assert_eq!(i.saturated.len(), 1);
    }

    #[test]
    fn whole_files_served_are_counted_by_source() {
        let mut s = ServedSeen::default();
        let fetch = |tier, position, known_others| ServedFetch {
            server: ep(1),
            blob: osp_proto::BlobHash::from_bytes([1; 32]),
            tier,
            position,
            offered: 4,
            known_others,
        };
        s.note(true, &fetch(SourceTier::Confirmed, 0, 0), 2, 0, true);
        s.note(true, &fetch(SourceTier::Claimed, 1, 3), 40, 5, false);
        s.note(false, &fetch(SourceTier::Explored, 0, 0), 12, 1, false);
        let a = s.alice;
        assert_eq!((a.files, a.by_tier, a.first), (2, [1, 1, 0], 1));
        assert_eq!((a.known_others, a.no_known_other), (3, 1));
        assert_eq!((a.other_holders, a.no_other_holder), (5, 1));
        assert_eq!((a.by_fetcher_peers, a.newcomers), ([1, 0, 0, 1], 1));
        assert_eq!(s.others.by_fetcher_peers, [0, 0, 1, 0]);
        // Sent by an author's node, offered after the peers.
        s.note(false, &fetch(SourceTier::Author, 2, 0), 12, 0, false);
        assert_eq!((s.others.by_tier, s.others.by_author), ([0, 0, 1], 1));
        // Sent by a peer that announced it.
        s.note(false, &fetch(SourceTier::Announced, 0, 1), 12, 0, false);
        assert_eq!((s.others.by_tier, s.others.by_announced), ([0, 0, 1], 1));
    }
}
