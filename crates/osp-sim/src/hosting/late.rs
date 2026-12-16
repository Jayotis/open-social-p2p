//! Late files, step by step (after ADR 0051's exploratory runs of
//! 2026-12-09, where files posted once the budgets were full got no copy
//! but Alice's under variants B to E). Each file posted from `FROM_DAY` on,
//! at each subscriber that had joined before it was posted (a pair), is
//! followed to a copy: its record seen, a known holder ready, eligible (B
//! to E), its room held (`NoRoom`), planned to be fetched (`Fetch`), held.
//! Releases are counted with what had become, when a copy picked to make
//! room ended its wait unneeded, of the file the room was last held for.
//! Each copy let go is kept with its file and hour, so the report can say
//! whether letting go left a file under the target: several nodes letting
//! go of one file at once, each counting the others' copies.
//!
//! Nothing here changes what a node does: the harness reads the node's own
//! decisions, and at each hour's end what it knows of the files it lacks
//! (`community_lacked`, which moves nothing on).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write as _,
};

use anyhow::Result;
use osp_node::community::{CommunityDecision, FileState, LackedSeen};
use osp_proto::BlobHash;
use serde::{Deserialize, Serialize};

use super::growth::{ALICE, File, Hour, TARGET};
use super::{Bits, HOUR_MS, Key, quantile, show};

/// Files posted from this day on are followed.
pub const FROM_DAY: i64 = 2;

/// One file at one subscriber: the hour each step was first seen.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LatePair {
    pub file: usize,
    pub node: usize,
    /// Its record had arrived: the file lacked or held at an hour's end.
    pub seen: Option<i64>,
    /// A known holder ready (or the file on disk), at an hour's end.
    pub holder: Option<i64>,
    /// Eligible to copy at an hour's end (B to E); and eligible with a
    /// known holder ready at the same hour's end.
    pub eligible: Option<i64>,
    pub eligible_holder: Option<i64>,
    /// The node's plan held its room for it (`NoRoom`).
    pub room: Option<i64>,
    /// Planned to be fetched (`Fetch`).
    pub planned: Option<i64>,
    /// Held whole at an hour's end.
    pub held: Option<i64>,
    /// After its room was held, and before it was held: an hour's end at
    /// which it was lacked with no known holder ready.
    pub holder_gone_waiting: Option<i64>,
    /// At the last hour's end it was lacked: its confirmed copies and its
    /// state ("enough", "investigate", "copy", "unknown").
    pub last_confirmed: usize,
    pub last_state: String,
}

/// One day's releases, and the files that take room first.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LateDay {
    pub day: i64,
    /// Copies picked to go to make room, let go after their checks, and
    /// kept after them.
    pub picked: usize,
    pub let_go: usize,
    pub kept: usize,
    /// The waits the picked copies were given, in hours (median, 90th):
    /// a random time within the release delay.
    #[serde(default)]
    pub waits: Option<[f64; 2]>,
    /// Picked copies whose wait ended with the room no longer needed, by
    /// what had become of the file the node's room was last held for.
    pub unneeded: BTreeMap<String, usize>,
    /// Aged eligible files with a known holder, at each subscriber online
    /// at the hours' ends (median, 90th, most): they take room before any
    /// file eligible since.
    pub aged_ahead: Option<[f64; 3]>,
}

/// A copy let go after its checks: by node `node`, of file `file`, in
/// hour `hour`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct LetGo {
    pub file: usize,
    pub node: usize,
    pub hour: i64,
}

/// What a run keeps of the late files.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Late {
    pub pairs: Vec<LatePair>,
    pub days: Vec<LateDay>,
    /// Every copy let go after its checks (none in runs before it was
    /// kept).
    #[serde(default)]
    pub let_go: Vec<LetGo>,
}

/// The late files followed through a run.
#[derive(Debug, Default)]
pub struct Follow {
    /// By (file, node).
    pairs: HashMap<(usize, usize), LatePair>,
    /// Each node's file its room was last held for: the first held in the
    /// node's latest round that held room, by the round's time.
    room_for: HashMap<usize, usize>,
    room_at: HashMap<usize, i64>,
    let_go: Vec<LetGo>,
    day: LateDay,
    aged: Vec<f64>,
    waits: Vec<f64>,
    /// The nodes run variant B to E.
    states: bool,
}

impl Follow {
    pub fn new(states: bool) -> Self {
        Self {
            states,
            ..Self::default()
        }
    }

    /// File `f`, posted at `hour`, followed at each subscriber of `1..nodes`.
    pub fn posted(&mut self, f: usize, hour: i64, nodes: usize) {
        if hour / 24 < FROM_DAY {
            return;
        }
        for n in (ALICE + 1)..nodes {
            self.pairs.insert(
                (f, n),
                LatePair {
                    file: f,
                    node: n,
                    ..LatePair::default()
                },
            );
        }
    }

    /// One of node `n`'s decisions at `hour`. `lacked` reads what the node
    /// knows now of the files it lacks: called only when a release ends
    /// unneeded.
    pub fn decision(
        &mut self,
        n: usize,
        hour: i64,
        d: &CommunityDecision,
        by_blob: &HashMap<BlobHash, usize>,
        files: &[File],
        lacked: impl FnOnce() -> Result<Vec<LackedSeen>>,
    ) -> Result<()> {
        match d {
            CommunityDecision::NoRoom { blob, at_ms, .. } => {
                if let Some(&f) = by_blob.get(blob) {
                    // A round records the files holding room first, in
                    // order, then those passed over: the first is the
                    // one the free room is held for.
                    if self.room_at.insert(n, *at_ms) != Some(*at_ms) {
                        self.room_for.insert(n, f);
                    }
                    if let Some(p) = self.pairs.get_mut(&(f, n)) {
                        p.room.get_or_insert(hour);
                    }
                }
            }
            CommunityDecision::Fetch { blob, .. } => {
                if let Some(p) = by_blob.get(blob).and_then(|&f| self.pairs.get_mut(&(f, n))) {
                    p.planned.get_or_insert(hour);
                }
            }
            CommunityDecision::Pick { at_ms, due_ms, .. } => {
                self.day.picked += 1;
                self.waits.push((due_ms - at_ms) as f64 / HOUR_MS as f64);
            }
            CommunityDecision::Retire {
                blob, went: true, ..
            } => {
                self.day.let_go += 1;
                if let Some(&file) = by_blob.get(blob) {
                    self.let_go.push(LetGo {
                        file,
                        node: n,
                        hour,
                    });
                }
            }
            CommunityDecision::Retire { went: false, .. } => self.day.kept += 1,
            CommunityDecision::Unneeded { .. } => {
                let why = match self.room_for.get(&n) {
                    None => "no file waited for room".to_string(),
                    Some(&f) => {
                        let seen = lacked()?.into_iter().find(|l| l.blob == files[f].blob);
                        let late = files[f].posted_hour / 24 >= FROM_DAY;
                        format!(
                            "{}: {}",
                            if late { "late file" } else { "older file" },
                            release_why(seen.as_ref(), self.states)
                        )
                    }
                };
                *self.day.unneeded.entry(why).or_default() += 1;
            }
            _ => {}
        }
        Ok(())
    }

    /// Hour `hour`'s end: the files each node held (`held`), and for each
    /// subscriber online what it knew of the files it lacked (`lacked`).
    /// Nodes away are left as they were.
    pub fn hour_end(
        &mut self,
        hour: i64,
        held: &[Bits],
        lacked: &HashMap<usize, Vec<LackedSeen>>,
        files: &[File],
    ) {
        let known: HashMap<usize, HashMap<BlobHash, &LackedSeen>> = lacked
            .iter()
            .map(|(&n, ls)| {
                let aged = ls.iter().filter(|l| l.aged && l.holder).count();
                self.aged.push(aged as f64);
                (n, ls.iter().map(|l| (l.blob, l)).collect())
            })
            .collect();
        for (&(f, n), p) in &mut self.pairs {
            let Some(theirs) = known.get(&n) else {
                continue;
            };
            if held.get(n).is_some_and(|h| h.contains(f)) {
                p.seen.get_or_insert(hour);
                p.held.get_or_insert(hour);
                continue;
            }
            let Some(l) = theirs.get(&files[f].blob) else {
                continue;
            };
            p.seen.get_or_insert(hour);
            if l.holder {
                p.holder.get_or_insert(hour);
            }
            if l.eligible {
                p.eligible.get_or_insert(hour);
                if l.holder {
                    p.eligible_holder.get_or_insert(hour);
                }
            }
            if p.room.is_some() && p.held.is_none() && !l.holder {
                p.holder_gone_waiting.get_or_insert(hour);
            }
            p.last_confirmed = l.confirmed;
            p.last_state = state_name(l.state).into();
        }
    }

    /// Day `day`'s end: its releases and the files ahead.
    pub fn day_end(&mut self, day: i64) -> LateDay {
        self.aged.sort_by(f64::total_cmp);
        let q = |x| quantile(&self.aged, x);
        let aged_ahead = match (q(0.5), q(0.9), self.aged.last()) {
            (Some(m), Some(n), Some(&most)) => Some([m, n, most]),
            _ => None,
        };
        self.aged.clear();
        self.waits.sort_by(f64::total_cmp);
        let waits = quantile(&self.waits, 0.5).zip(quantile(&self.waits, 0.9));
        self.waits.clear();
        LateDay {
            day,
            aged_ahead,
            waits: waits.map(|(m, n)| [m, n]),
            ..std::mem::take(&mut self.day)
        }
    }

    /// The pairs, by file and node.
    pub fn pairs(&self) -> Vec<LatePair> {
        let mut v: Vec<LatePair> = self.pairs.values().cloned().collect();
        v.sort_by_key(|p| (p.file, p.node));
        v
    }

    /// The copies let go after their checks, in the order they went.
    pub fn let_go(&self) -> Vec<LetGo> {
        self.let_go.clone()
    }
}

/// What letting go did to the files' copies.
#[derive(Debug, Default, PartialEq)]
struct AfterLetGo {
    /// Copies let go after their checks.
    let_go: usize,
    /// Of them, those that left their file with fewer than the target's
    /// copies held at the hour's end, by any node: Alice's counted, and a
    /// node away by what it held.
    under: usize,
    /// The files those were of, and the fewest copies one left.
    files_under: usize,
    fewest: Option<usize>,
    /// Files let go by 2 or more nodes in the same hour (file-hours).
    same_hour: usize,
}

fn after_let_go(late: &Late, hours: &[Hour]) -> AfterLetGo {
    let by_hour: HashMap<i64, &Hour> = hours.iter().map(|h| (h.hour, h)).collect();
    let mut out = AfterLetGo {
        let_go: late.let_go.len(),
        ..AfterLetGo::default()
    };
    let mut files = BTreeSet::new();
    let mut same: HashMap<(usize, i64), usize> = HashMap::new();
    for g in &late.let_go {
        *same.entry((g.file, g.hour)).or_default() += 1;
        let Some(h) = by_hour.get(&g.hour) else {
            continue;
        };
        let left = h.holders.get(g.file).map_or(0, |b| b.len());
        if left < TARGET {
            out.under += 1;
            files.insert(g.file);
            out.fewest = Some(out.fewest.map_or(left, |m| m.min(left)));
        }
    }
    out.files_under = files.len();
    out.same_hour = same.values().filter(|&&n| n >= 2).count();
    out
}

fn state_name(s: FileState) -> &'static str {
    match s {
        FileState::Enough => "enough",
        FileState::Investigate => "investigate",
        FileState::Copy => "copy",
        FileState::Unknown => "unknown",
    }
}

/// What had become of the file a node's room was last held for, when a
/// copy picked to make room ended its wait unneeded: `seen` is the node's
/// view of it then, none if it no longer lacked it. A known holder and
/// eligibility matter only under B to E (`states`).
fn release_why(seen: Option<&LackedSeen>, states: bool) -> &'static str {
    match seen {
        None => "it came",
        Some(l) if l.confirmed >= TARGET => "counted at the target",
        Some(l) if states && !l.holder => "no known holder",
        Some(l) if states && !l.eligible => "not eligible",
        Some(_) => "still wanted",
    }
}

/// The steps a pair can reach, the furthest first.
const STEPS: [&str; 9] = [
    "Held",
    "Planned, not held",
    "Room held for it, not planned",
    "Eligible with a known holder, no further",
    "Eligible, never with a known holder then",
    "Counted at the target",
    "A known holder, no further",
    "Record seen, never a known holder",
    "Record never seen",
];
/// The steps only B to E have.
const STATE_STEPS: [usize; 2] = [3, 4];

/// The furthest step `p` reached (an index of `STEPS`).
fn furthest(p: &LatePair, states: bool) -> usize {
    if p.held.is_some() {
        0
    } else if p.planned.is_some() {
        1
    } else if p.room.is_some() {
        2
    } else if states && p.eligible_holder.is_some() {
        3
    } else if states && p.eligible.is_some() {
        4
    } else if p.seen.is_some() && p.last_confirmed >= TARGET {
        5
    } else if p.holder.is_some() {
        6
    } else if p.seen.is_some() {
        7
    } else {
        8
    }
}

/// The report's section on the late files.
pub fn section(out: &mut String, late: &Late, files: &[File], hours: &[Hour], states: bool) {
    let _ = writeln!(out, "\n### Late files, step by step\n");
    if late.pairs.is_empty() {
        let _ = writeln!(out, "Not followed in this run.");
        return;
    }
    let _ = writeln!(
        out,
        "Each file posted from day {FROM_DAY} on, at each subscriber that had joined before it was posted (a pair), counted once at the furthest step it reached by the run's end: held at an hour's end; planned to be fetched; its room held by the node's plan; eligible (B to E) with a known holder ready at the same hour's end; counted at the target; a known holder ready at an hour's end; its record seen. Read from the nodes' decisions and, at the hours' ends, what each subscriber online knew of the files it lacked: nothing here changes what a node does. A node away isn't read until it's back.\n"
    );
    let posted_day = |p: &LatePair| files[p.file].posted_hour / 24;
    let last_day = late.pairs.iter().map(posted_day).max().unwrap_or(FROM_DAY);
    let header: Vec<&str> = STEPS.to_vec();
    let _ = writeln!(out, "| Day posted | Pairs | {} |", header.join(" | "));
    let _ = writeln!(out, "|{}", " --- |".repeat(STEPS.len() + 2));
    for day in FROM_DAY..=last_day {
        let pairs: Vec<&LatePair> = late.pairs.iter().filter(|p| posted_day(p) == day).collect();
        let mut at = [0usize; STEPS.len()];
        for p in &pairs {
            at[furthest(p, states)] += 1;
        }
        let cells: Vec<String> = at
            .iter()
            .enumerate()
            .map(|(i, n)| {
                if !states && STATE_STEPS.contains(&i) {
                    "–".into()
                } else {
                    n.to_string()
                }
            })
            .collect();
        let _ = writeln!(out, "| {day} | {} | {} |", pairs.len(), cells.join(" | "));
    }

    let _ = writeln!(
        out,
        "\nHours from posting to each step, of the pairs that reached it (median / 90th; pairs).\n"
    );
    let _ = writeln!(
        out,
        "| Day posted | Record seen | A known holder | Eligible with a known holder | Room held | Planned | Held |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- |");
    type Step = fn(&LatePair) -> Option<i64>;
    let steps: [Step; 6] = [
        |p| p.seen,
        |p| p.holder,
        |p| p.eligible_holder,
        |p| p.room,
        |p| p.planned,
        |p| p.held,
    ];
    for day in FROM_DAY..=last_day {
        let cells: Vec<String> = steps
            .iter()
            .enumerate()
            .map(|(i, step)| {
                if !states && i == 2 {
                    return "–".into();
                }
                let mut v: Vec<f64> = late
                    .pairs
                    .iter()
                    .filter(|p| posted_day(p) == day)
                    .filter_map(|p| step(p).map(|h| (h - files[p.file].posted_hour) as f64))
                    .collect();
                v.sort_by(f64::total_cmp);
                format!(
                    "{} / {}; {}",
                    show(quantile(&v, 0.5)),
                    show(quantile(&v, 0.9)),
                    v.len()
                )
            })
            .collect();
        let _ = writeln!(out, "| {day} | {} |", cells.join(" | "));
    }

    let stuck: Vec<&LatePair> = late
        .pairs
        .iter()
        .filter(|p| furthest(p, states) == 6)
        .collect();
    let mut by_state: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &stuck {
        *by_state.entry(p.last_state.as_str()).or_default() += 1;
    }
    if states {
        let waited: Vec<&LatePair> = late
            .pairs
            .iter()
            .filter(|p| p.room.is_some() && p.held.is_none())
            .collect();
        let _ = writeln!(
            out,
            "\n- Pairs whose room was held and that weren't held by the end: {}; of them, found lacked at a later hour's end with no known holder ready: {}",
            waited.len(),
            waited
                .iter()
                .filter(|p| p.holder_gone_waiting.is_some())
                .count()
        );
        let _ = writeln!(
            out,
            "- Pairs with a known holder, no further, by their state at the last look: {}",
            list(&by_state)
        );
    }

    let _ = writeln!(
        out,
        "\nCopies picked to go to make room, the waits they were given (hours), and how their waits ended: let go after their checks, kept after them, or cancelled as the room was no longer needed, by what had become then of the file the node's room was last held for. Aged files ahead: eligible for a day of the node online or more, with a known holder, at each subscriber online at the hours' ends; they take room before any file eligible since. Copies held by subscribers at the day's end, those beyond the target's {TARGET} of each file, and those of late files.\n"
    );
    let _ = writeln!(
        out,
        "| Day | Picked to go | Wait (median / 90th) | Let go | Kept | Cancelled | Why cancelled | Aged files ahead (median / 90th / most) | Copies held | Beyond {TARGET} | Of late files |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for d in &late.days {
        let (held, beyond, of_late) = copies_at_day_end(hours, files, d.day);
        let aged = d.aged_ahead.map_or("–".into(), |[m, n, most]| {
            format!("{m:.0} / {n:.0} / {most:.0}")
        });
        let unneeded: BTreeMap<&str, usize> =
            d.unneeded.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {aged} | {held} | {beyond} | {of_late} |",
            d.day,
            d.picked,
            d.waits
                .map_or("–".into(), |[m, n]| format!("{m:.0} / {n:.0}")),
            d.let_go,
            d.kept,
            d.unneeded.values().sum::<usize>(),
            list(&unneeded),
        );
    }
    let a = after_let_go(late, hours);
    let _ = writeln!(
        out,
        "\n- Copies let go after their checks: {}; of them, those that left their file with fewer than {TARGET} copies held at the hour's end (by any node, Alice's counted, a node away by what it held): {} ({} files, fewest left {}). Files let go by two or more nodes in the same hour: {}",
        a.let_go,
        a.under,
        a.files_under,
        a.fewest.map_or("–".into(), |n| n.to_string()),
        a.same_hour
    );
}

/// "a 2; b 1", or "–".
fn list(counts: &BTreeMap<&str, usize>) -> String {
    if counts.is_empty() {
        return "–".into();
    }
    counts
        .iter()
        .map(|(k, n)| format!("{k} {n}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// At day `day`'s last hour: copies held by subscribers, away or not;
/// those beyond the target's of each file; and those of late files.
fn copies_at_day_end(hours: &[Hour], files: &[File], day: i64) -> (usize, usize, usize) {
    let Some(h) = hours
        .iter()
        .filter(|h| h.hour / 24 == day)
        .max_by_key(|h| h.hour)
    else {
        return (0, 0, 0);
    };
    let (mut held, mut beyond, mut of_late) = (0, 0, 0);
    for (f, holders) in h.holders.iter().enumerate() {
        let n = holders.iter().filter(|&m| m != ALICE).count();
        held += n;
        beyond += n.saturating_sub(TARGET);
        if files.get(f).is_some_and(|x| x.posted_hour / 24 >= FROM_DAY) {
            of_late += n;
        }
    }
    (held, beyond, of_late)
}

/// The headline numbers for `compare`.
pub fn key_rows(k: &mut Key, late: &Late, hours: &[Hour], states: bool) {
    if late.pairs.is_empty() {
        return;
    }
    let mut at = [0usize; STEPS.len()];
    for p in &late.pairs {
        at[furthest(p, states)] += 1;
    }
    k.row(
        "Late pairs: held / planned / room held / eligible with a holder",
        format!(
            "{} / {} / {} / {} of {}",
            at[0],
            at[1],
            at[2],
            if states {
                at[3].to_string()
            } else {
                "–".into()
            },
            late.pairs.len()
        ),
    );
    let cancelled: usize = late.days.iter().flat_map(|d| d.unneeded.values()).sum();
    let picked: usize = late.days.iter().map(|d| d.picked).sum();
    k.row(
        "Copies picked to go / cancelled as unneeded",
        format!("{picked} / {cancelled}"),
    );
    let a = after_let_go(late, hours);
    k.row(
        format!("Let go / left a file under {TARGET} / same file, same hour").as_str(),
        format!("{} / {} / {}", a.let_go, a.under, a.same_hour),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(b: u8) -> BlobHash {
        BlobHash::from_bytes([b; 32])
    }

    fn file(b: u8, posted_hour: i64) -> File {
        File {
            blob: blob(b),
            posted_hour,
            author: ALICE,
            posted_ms: 0,
            case_only: false,
            record: None,
        }
    }

    fn seen(b: u8, holder: bool, eligible: bool, confirmed: usize) -> LackedSeen {
        LackedSeen {
            blob: blob(b),
            confirmed,
            claimed: 0,
            holder,
            state: FileState::Copy,
            eligible,
            aged: false,
        }
    }

    /// Letting go is judged by what it left at the hour's end, Alice's
    /// copy counted: a copy that left its file under the target counts, and
    /// two nodes letting go of one file in one hour count once.
    #[test]
    fn letting_go_is_judged_by_the_copies_it_left() {
        let holders = |nodes: &[usize]| {
            let mut b = Bits::default();
            for &n in nodes {
                b.insert(n);
            }
            b
        };
        let hours = vec![
            Hour {
                hour: 60,
                holders: vec![holders(&[0, 1, 2, 3]), holders(&[0, 4])],
                ..Hour::default()
            },
            Hour {
                hour: 61,
                holders: vec![holders(&[0, 1, 2]), holders(&[0, 4])],
                ..Hour::default()
            },
        ];
        let go = |file, node, hour| LetGo { file, node, hour };
        let late = Late {
            let_go: vec![
                // Leaves 4 copies of file 1.
                go(0, 5, 60),
                // Nodes 5 and 6 let go of file 2 at once: 2 copies left.
                go(1, 5, 60),
                go(1, 6, 60),
                // Leaves file 1 at the target.
                go(0, 3, 61),
            ],
            ..Late::default()
        };
        assert_eq!(
            after_let_go(&late, &hours),
            AfterLetGo {
                let_go: 4,
                under: 2,
                files_under: 1,
                fewest: Some(2),
                same_hour: 1,
            }
        );
    }

    /// A release ended unneeded is put down to what had become of the file
    /// the room was held for; holders and eligibility only count under B
    /// to E.
    #[test]
    fn releases_are_put_down_to_the_file_they_made_room_for() {
        assert_eq!(release_why(None, true), "it came");
        let s = seen(1, false, true, 3);
        assert_eq!(release_why(Some(&s), true), "counted at the target");
        let s = seen(1, false, true, 1);
        assert_eq!(release_why(Some(&s), true), "no known holder");
        assert_eq!(release_why(Some(&s), false), "still wanted");
        let s = seen(1, true, false, 1);
        assert_eq!(release_why(Some(&s), true), "not eligible");
        let s = seen(1, true, true, 1);
        assert_eq!(release_why(Some(&s), true), "still wanted");
    }

    /// A pair is followed from its posting: its record seen, a holder, its
    /// room held, the holder gone while it waits, a cancelled release; and
    /// it's counted at its furthest step. Files posted before `FROM_DAY`
    /// and Alice aren't followed.
    #[test]
    fn a_late_file_is_followed_step_by_step() {
        let files = vec![file(1, 10), file(2, 50)];
        let by_blob: HashMap<BlobHash, usize> =
            files.iter().enumerate().map(|(i, f)| (f.blob, i)).collect();
        let mut follow = Follow::new(true);
        follow.posted(0, 10, 3);
        follow.posted(1, 50, 3);
        assert_eq!(follow.pairs().len(), 2, "file 1 at nodes 1 and 2");
        let held = vec![Bits::default(); 3];
        // Hour 50: node 1 lacks it with a holder, eligible; node 2 away.
        let lacked = HashMap::from([(1, vec![seen(2, true, true, 0)])]);
        follow.hour_end(50, &held, &lacked, &files);
        // Node 1's plan holds its room for it, then for nothing.
        let no_room = CommunityDecision::NoRoom {
            community: osp_proto::community::CommunityId::from_bytes([9; 32]),
            blob: blob(2),
            at_ms: 0,
        };
        follow
            .decision(1, 51, &no_room, &by_blob, &files, || Ok(vec![]))
            .unwrap();
        // Hour 52: the claim is gone.
        let lacked = HashMap::from([(1, vec![seen(2, false, true, 0)])]);
        follow.hour_end(52, &held, &lacked, &files);
        let unneeded = CommunityDecision::Unneeded {
            community: osp_proto::community::CommunityId::from_bytes([9; 32]),
            blob: blob(1),
            at_ms: 0,
        };
        follow
            .decision(1, 53, &unneeded, &by_blob, &files, || {
                Ok(vec![seen(2, false, true, 0)])
            })
            .unwrap();
        // Node 2, with no room held, cancels one too.
        follow
            .decision(2, 53, &unneeded, &by_blob, &files, || Ok(vec![]))
            .unwrap();
        // A copy picked to go, given 10 hours' wait.
        let pick = CommunityDecision::Pick {
            community: osp_proto::community::CommunityId::from_bytes([9; 32]),
            blob: blob(1),
            copies: 4,
            newest_ms: None,
            at_ms: 0,
            due_ms: 10 * HOUR_MS,
        };
        follow
            .decision(1, 53, &pick, &by_blob, &files, || Ok(vec![]))
            .unwrap();
        let day = follow.day_end(2);
        assert_eq!((day.picked, day.waits), (1, Some([10.0, 10.0])));
        assert_eq!(
            day.unneeded,
            BTreeMap::from([
                ("late file: no known holder".to_string(), 1),
                ("no file waited for room".to_string(), 1)
            ])
        );
        assert_eq!(day.aged_ahead, Some([0.0, 0.0, 0.0]));
        let pairs = follow.pairs();
        let p = &pairs[0];
        assert_eq!((p.file, p.node), (1, 1));
        assert_eq!(
            (
                p.seen,
                p.holder,
                p.eligible_holder,
                p.room,
                p.holder_gone_waiting
            ),
            (Some(50), Some(50), Some(50), Some(51), Some(52))
        );
        assert_eq!(furthest(p, true), 2);
        // Node 2 was never read: its record never seen.
        assert_eq!(furthest(&pairs[1], true), 8);
    }

    /// The furthest step: held beats everything; the states' steps only
    /// count under B to E.
    #[test]
    fn a_pair_counts_at_its_furthest_step() {
        let p = LatePair {
            seen: Some(1),
            holder: Some(1),
            eligible: Some(2),
            eligible_holder: Some(2),
            ..LatePair::default()
        };
        assert_eq!(furthest(&p, true), 3);
        assert_eq!(furthest(&p, false), 6);
        let at_target = LatePair {
            seen: Some(1),
            last_confirmed: TARGET,
            ..LatePair::default()
        };
        assert_eq!(furthest(&at_target, true), 5);
        let held = LatePair {
            held: Some(9),
            ..p.clone()
        };
        assert_eq!(furthest(&held, true), 0);
    }
}
