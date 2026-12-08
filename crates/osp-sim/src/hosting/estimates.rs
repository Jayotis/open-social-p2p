//! The midnight stall's diagnostics (P12 4.6, from run E): runs C, D and
//! D2 nearly stopped fetching from test hour 73 until the next UTC
//! midnight. What's read here, each changing nothing a node does:
//!
//! - the estimating checks' allowance (2 a file and 600 on the node a UTC
//!   day): at each hour's end, every online node's checks left and the
//!   files that had their 2; and as the rounds met it, the files left out
//!   before any check was chosen, and checks refused as they were taken;
//! - picks by the age of the file picked, and by what the picking node had
//!   confirmed against who held the file online;
//! - at each hour's end, every online node's estimate of each file it
//!   lacks against the file's holders online;
//! - each download's eligible sources.

use std::fmt::Write as _;

use osp_node::community::CommunityDiag;
use serde::{Deserialize, Serialize};

use super::growth::{Day, Hour};

/// Estimating checks a node may make a UTC day (`osp-node`'s
/// `CHECKS_A_DAY`).
pub const CHECKS_A_DAY: u64 = 600;
/// Copies elsewhere a node aims for.
const TARGET: usize = 3;

/// The estimating allowance at an hour's end, over the nodes online.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Allowance {
    pub nodes: usize,
    /// Nodes with all 600 spent.
    pub spent: usize,
    /// Checks left on the median node.
    pub left_median: u64,
    /// Files that had their 2 today, all nodes together.
    pub files_at_two: u64,
}

impl Allowance {
    /// Each node's `(spent, files at their 2)` today.
    pub fn of(nodes: &[(u64, u64)]) -> Self {
        let mut left: Vec<u64> = nodes
            .iter()
            .map(|(spent, _)| CHECKS_A_DAY.saturating_sub(*spent))
            .collect();
        left.sort_unstable();
        Self {
            nodes: nodes.len(),
            spent: nodes.iter().filter(|(s, _)| *s >= CHECKS_A_DAY).count(),
            left_median: left.get(left.len() / 2).copied().unwrap_or(0),
            files_at_two: nodes.iter().map(|(_, f)| f).sum(),
        }
    }
}

/// The nodes' estimates against the holders, at an hour's end: pairs of
/// a node online and a file it doesn't hold.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Estimates {
    /// With fewer than 3 copies confirmed elsewhere, so wanted; and of
    /// them, held by 3 or more other nodes online.
    pub wanted: usize,
    pub wanted_held_3: usize,
    /// With 3 or more confirmed; and of them, held by fewer than 3 other
    /// nodes online.
    pub enough: usize,
    pub enough_held_under_3: usize,
}

impl Estimates {
    /// A pair whose node confirmed `confirmed` copies elsewhere, of a file
    /// `held` other nodes online hold.
    pub fn note(&mut self, confirmed: usize, held: usize) {
        if confirmed < TARGET {
            self.wanted += 1;
            self.wanted_held_3 += usize::from(held >= TARGET);
        } else {
            self.enough += 1;
            self.enough_held_under_3 += usize::from(held < TARGET);
        }
    }
}

/// The bucket of `Picks::by_age` for a file `hours` old: under 1, 1 to 5,
/// 6 to 23, 24 to 71, 72 or more.
pub fn age_bucket(hours: i64) -> usize {
    match hours {
        ..1 => 0,
        1..6 => 1,
        6..24 => 2,
        24..72 => 3,
        _ => 4,
    }
}

fn join<T: ToString>(a: &[T]) -> String {
    a.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" / ")
}

/// Picks by the age of the file, and by what the picker had confirmed
/// against the holders online.
pub fn picks_by_age(out: &mut String, days: &[Day]) {
    if days
        .iter()
        .all(|d| d.decisions.picks_seen.by_age.iter().sum::<usize>() == 0)
    {
        return;
    }
    let _ = writeln!(
        out,
        "\nThe same picks by the age of the file at the pick, and by the copies the picking node had confirmed elsewhere (0 / 1 / 2) against the nodes other than it holding the file online at the last hour's end. A pick of a file 3 or more hold online is one a node with the right estimate wouldn't make.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Age: under 1 h / 1–6 h / 6–24 h / 1–3 days / 3 days+ | Confirmed 0, held online by 0 / 1–2 / 3–9 / 10–49 / 50+ | Confirmed 1 | Confirmed 2 |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(5));
    for d in days {
        let p = &d.decisions.picks_seen;
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            d.day,
            join(&p.by_age),
            join(&p.confirmed_by_holders[0]),
            join(&p.confirmed_by_holders[1]),
            join(&p.confirmed_by_holders[2]),
        );
    }
}

/// The allowance as the rounds met it, by day, and each download's
/// eligible sources.
pub fn allowance_by_day(out: &mut String, by_day: &[(i64, CommunityDiag)]) {
    if by_day.iter().all(|(_, x)| x.allowance.rounds == 0) {
        return;
    }
    let _ = writeln!(
        out,
        "\n### The checks' allowance\n\nA node may make 2 estimating checks of a file a UTC day, and 600 in all. Each round looks for claims due a check: the files with one, summed over the rounds (file-rounds), and of them those left out before any check was chosen, as the node's 600 were spent, or as the file had had its 2. Then checks chosen, taken from the allowance or refused as one was spent meanwhile.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Rounds | With the node's 600 spent | File-rounds due | Left out: node's 600 / file's 2 | Checks taken | Refused: node's 600 / file's 2 |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(7));
    for (d, x) in by_day {
        let a = &x.allowance;
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} | {} / {} | {} | {} / {} |",
            a.rounds,
            a.rounds_node_spent,
            a.files_due,
            a.left_node,
            a.left_file,
            a.taken,
            a.refused_node,
            a.refused_file
        );
    }

    let _ = writeln!(
        out,
        "\nEach download's eligible sources: the known holders among them (confirmed, or claimed in the last 2 hours), and all of them, the peers nothing current is known of included, before 3 of those are picked to explore. A peer whose latest word was against the file, or one waited for after a busy answer, isn't eligible.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Downloads | Known holders: 0 / 1 / 2 / 3+ | All eligible: 1 / 2–3 / 4–7 / 8–15 / 16+ |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(4));
    for (d, x) in by_day {
        let e = &x.eligible;
        let _ = writeln!(
            out,
            "| {d} | {} | {} | {} |",
            e.known_0 + e.known_1 + e.known_2 + e.known_3,
            join(&[e.known_0, e.known_1, e.known_2, e.known_3]),
            join(&[e.all_1, e.all_2, e.all_4, e.all_8, e.all_16]),
        );
    }
}

/// The allowance, the estimates and the fetches, hour by hour.
pub fn by_hour(out: &mut String, hours: &[Hour], hour0_ms: i64) {
    if hours.iter().all(|h| h.allowance.nodes == 0) {
        return;
    }
    let _ = writeln!(
        out,
        "\n### The checks' allowance by hour\n\nEach hour of the test clock and the UTC time it began. Picks, fetches completed and piece checks passed in the hour, all nodes together. At the hour's end, over the nodes online: those with all 600 checks spent, the checks left on the median node, and the files that had their 2 today, all nodes together. Left out: file-rounds left out in the hour before any check was chosen (node's 600 / file's 2). Wanted: pairs of a node online and a file it lacks with fewer than 3 copies confirmed elsewhere, and of them those 3 or more other nodes held online.\n"
    );
    let _ = writeln!(
        out,
        "| Hour | UTC | Online | Picks | Fetches done | Checks passed | Nodes at 600 | Left, median node | Files at their 2 | Left out: node's / file's | Wanted / held by 3+ |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(11));
    for h in hours {
        let at = hour0_ms + h.hour * 3_600_000;
        let utc = osp_proto::rfc3339_from_ms(at.max(0) as u64);
        let hhmm = utc.get(11..16).unwrap_or("");
        let (x, a, e) = (&h.diag, &h.allowance, &h.estimates);
        let _ = writeln!(
            out,
            "| {} | {hhmm} | {} | {} | {} | {} | {} | {} | {} | {} / {} | {} / {} |",
            h.hour,
            a.nodes,
            x.fetches.picked,
            x.fetches.done,
            x.piece_checks.passed,
            a.spent,
            a.left_median,
            a.files_at_two,
            x.allowance.left_node,
            x.allowance.left_file,
            e.wanted,
            e.wanted_held_3
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_allowance_and_the_estimates_add_up() {
        let a = Allowance::of(&[(600, 40), (100, 3), (0, 0), (650, 2)]);
        assert_eq!((a.nodes, a.spent, a.files_at_two), (4, 2, 45));
        assert_eq!(a.left_median, 500, "left: 0, 0, 500, 600; the upper middle");
        assert_eq!(Allowance::of(&[]).left_median, 0);

        let mut e = Estimates::default();
        e.note(0, 40);
        e.note(2, 1);
        e.note(3, 2);
        e.note(5, 9);
        assert_eq!(
            (e.wanted, e.wanted_held_3, e.enough, e.enough_held_under_3),
            (2, 1, 2, 1)
        );
        assert_eq!(
            [0, 1, 5, 6, 23, 24, 71, 72].map(age_bucket),
            [0, 1, 1, 2, 2, 3, 3, 4]
        );
    }
}
