//! Who reaches whom, and the introductions that build it (P12 4.6, run E):
//! at each day's end, the graph of subscribers joined by reachable peers,
//! its groups apart from the founder and how evenly subscribers are
//! named; and by day, the introductions the nodes sent (ADR 0047 §4.2,
//! amended for run E).

use std::fmt::Write as _;

use osp_node::community::CommunityDiag;
use serde::{Deserialize, Serialize};

use super::growth::{Day, Hour};

/// The subscribers' graph at a day's end, each node's reachable peers as
/// the harness last read them (a node away keeps what it had).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub subscribers: usize,
    /// Groups of subscribers joined by reachable peers either way, the
    /// founder left out: how many, the largest's size, the subscribers
    /// outside it, and those with no subscriber as a peer either way.
    pub groups: usize,
    pub largest: usize,
    pub outside: usize,
    pub alone: usize,
    /// Groups with the founder's links counted too.
    pub groups_with_founder: usize,
    /// How many subscribers name each subscriber a reachable peer: the
    /// median, the 90th percentile and the most; the share of all such
    /// names that go to the most named 1%; and the subscribers naming the
    /// founder.
    pub named_median: usize,
    pub named_90: usize,
    pub named_most: usize,
    pub top_share: f64,
    pub founder_named: usize,
}

struct Groups(Vec<usize>);

impl Groups {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }

    fn root(&mut self, mut a: usize) -> usize {
        while self.0[a] != a {
            self.0[a] = self.0[self.0[a]];
            a = self.0[a];
        }
        a
    }

    fn join(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.root(a), self.root(b));
        self.0[ra] = rb;
    }
}

/// The graph of `reachable`, each node's reachable peers by number, node
/// `founder` among them.
pub fn measure(reachable: &[Vec<usize>], founder: usize) -> Graph {
    let n = reachable.len();
    let subs: Vec<usize> = (0..n).filter(|&m| m != founder).collect();
    let mut without = Groups::new(n);
    let mut with = Groups::new(n);
    let mut linked = vec![false; n];
    let mut named = vec![0usize; n];
    for (a, peers) in reachable.iter().enumerate() {
        for &b in peers.iter().filter(|&&b| b < n && b != a) {
            with.join(a, b);
            if a == founder || b == founder {
                continue;
            }
            without.join(a, b);
            linked[a] = true;
            linked[b] = true;
            named[b] += 1;
        }
    }
    let mut sizes = std::collections::HashMap::new();
    for &m in &subs {
        *sizes.entry(without.root(m)).or_insert(0usize) += 1;
    }
    let largest = sizes.values().copied().max().unwrap_or(0);
    let groups_with: std::collections::HashSet<usize> = (0..n).map(|m| with.root(m)).collect();
    let mut counts: Vec<usize> = subs.iter().map(|&m| named[m]).collect();
    counts.sort_unstable();
    let total: usize = counts.iter().sum();
    let top = (subs.len() as f64 * 0.01).round().max(1.0) as usize;
    let top_sum: usize = counts.iter().rev().take(top).sum();
    let at = |q: f64| {
        counts
            .get(((counts.len() as f64 - 1.0) * q).round().max(0.0) as usize)
            .copied()
            .unwrap_or(0)
    };
    Graph {
        subscribers: subs.len(),
        groups: sizes.len(),
        largest,
        outside: subs.len() - largest,
        alone: subs.iter().filter(|&&m| !linked[m]).count(),
        groups_with_founder: groups_with.len(),
        named_median: at(0.5),
        named_90: at(0.9),
        named_most: counts.last().copied().unwrap_or(0),
        top_share: top_sum as f64 / total.max(1) as f64,
        founder_named: reachable
            .iter()
            .enumerate()
            .filter(|(a, peers)| *a != founder && peers.contains(&founder))
            .count(),
    }
}

/// The graph by day.
pub fn graph_section(out: &mut String, days: &[Day]) {
    if days.iter().all(|d| d.graph.subscribers == 0) {
        return;
    }
    let _ = writeln!(
        out,
        "\n### Who reaches whom\n\nAt each day's end, the subscribers joined by reachable peers either way, as the harness last read each node's table (a node away keeps what it had). Groups: with Alice left out, how many, the largest's size, the subscribers outside it, and those with no subscriber as a peer at all; then the groups with Alice's links counted. Named: how many subscribers name each subscriber a reachable peer (median / 90th / most), the share of all those names going to the most named 1%, and the subscribers naming Alice.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Subscribers | Groups without Alice | Largest | Outside it | With no subscriber peer | Groups with Alice | Named: median / 90th / most | Top 1%'s share | Naming Alice |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(10));
    for d in days {
        let g = &d.graph;
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {} / {} / {} | {:.1}% | {} |",
            d.day,
            g.subscribers,
            g.groups,
            g.largest,
            g.outside,
            g.alone,
            g.groups_with_founder,
            g.named_median,
            g.named_90,
            g.named_most,
            100.0 * g.top_share,
            g.founder_named
        );
    }
}

/// The introductions the nodes sent, by day, and the nodes introducing
/// themselves at the day's end.
pub fn introductions_sent(out: &mut String, by_day: &[(i64, CommunityDiag)], hours: &[Hour]) {
    if by_day.iter().all(|(_, x)| {
        x.intros_sent.sent + x.intros_sent.not_needed + x.intros_sent.acknowledged == 0
    }) {
        return;
    }
    let _ = writeln!(
        out,
        "\n### Introductions sent\n\nCounted where they were sent (ADR 0047 §4.2, amended for run E). A node introduces itself after a checked pull while it has fewer than 4 usable reachable peers; at 4 it stops (stopped), and it starts again after an hour with fewer (resumed). Answers: accepted, already known, deferred, unanswered (failed or busy), or unsaid (a node built before). Not sent: the node had its peers; the peer accepted or knew it in the last 24 hours; or it was sent to that peer in the last hour, or 7 times in 24. Introducing: subscribers online at the day's end still introducing themselves, and of them those past their first day.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Sent | Accepted / known / deferred / unanswered / unsaid | Not sent: had peers / acknowledged / not yet | Stopped / resumed | Introducing at the end / past their first day |"
    );
    let _ = writeln!(out, "|{}", " --- |".repeat(6));
    for (d, x) in by_day {
        let i = &x.intros_sent;
        let end = hours.iter().rfind(|h| h.hour / 24 == *d);
        let (introducing, settled) = end.map_or((0, 0), |h| (h.introducing, h.introducing_settled));
        let _ = writeln!(
            out,
            "| {d} | {} | {} / {} / {} / {} / {} | {} / {} / {} | {} / {} | {introducing} / {settled} |",
            i.sent,
            i.accepted,
            i.known,
            i.deferred,
            i.unanswered,
            i.unsaid,
            i.not_needed,
            i.acknowledged,
            i.not_yet,
            i.stopped,
            i.resumed
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Alice (0) knows everyone and everyone knows her; 1, 2 and 3 know
    /// each other, 4 and 5 only each other, and 6 no subscriber.
    #[test]
    fn groups_are_counted_with_the_founder_left_out() {
        let reachable = vec![
            vec![1, 2, 3, 4, 5, 6],
            vec![0, 2],
            vec![0, 3],
            vec![0, 1, 2],
            vec![0, 5],
            vec![0],
            vec![0],
        ];
        let g = measure(&reachable, 0);
        assert_eq!(g.subscribers, 6);
        assert_eq!((g.groups, g.largest, g.outside, g.alone), (3, 3, 3, 1));
        assert_eq!(g.groups_with_founder, 1);
        // Named by subscribers: 1 by 3; 2 by 1 and 3; 3 by 2; 5 by 4.
        assert_eq!((g.named_median, g.named_90, g.named_most), (1, 2, 2));
        assert!((g.top_share - 2.0 / 5.0).abs() < 1e-9, "{}", g.top_share);
        assert_eq!(g.founder_named, 6);
        assert_eq!(measure(&[], 0), Graph::default());
    }
}
