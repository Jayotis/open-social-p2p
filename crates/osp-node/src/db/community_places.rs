//! Kept places and open places in a community's list of peers (ADR 0047,
//! amended 2026-12-21, part 1, with corrections A and C of 2026-12-22;
//! approved as a design, built for its measured comparison and not in
//! force until that supports it).
//!
//! Without this a full list is a queue: whoever served a checked record
//! longest ago goes when a stranger serves one, so Bob, who answers every
//! time and has nothing new, grows old on it. At 250 subscribers a list
//! turns over in hours.
//!
//! **Three facts about a peer, kept apart.**
//! - *Reliability:* of the pulls Kim's node tried of Bob, how many he
//!   answered to the end. "Nothing new" is a full answer. A busy answer
//!   counts neither way, and nothing counts from a peer that isn't
//!   carrying the community (correction A).
//! - *Usefulness:* when he last sent something it had asked for, lacked
//!   and checked: a record or a file. That it happened counts, not how
//!   much.
//! - *Quality:* how fast and how steadily he answers (`Quality`). It
//!   decides one thing: who goes when the day's second kept place changes
//!   hands.
//!
//! **Two kinds of place,** once a list is full: at most 48 of its 64 are
//! kept, and the rest are open. A list that isn't full takes every peer
//! that serves a checked record and lets none go, so nothing here acts
//! under 64.
//!
//! **An open place lasts a day.** A peer new to the list holds one for 24
//! hours unless it stops answering: 3 pulls in a row unanswered. While none is free the node tries no
//! lead, but for a contact its owner added. When the day is over and
//! someone waits:
//! - Bob moves to a kept place if one is free and he has proved himself:
//!   he answered at least 3 pulls and at least 3 in 4 of those tried, and
//!   sent at least one thing Kim lacked. If nobody on the list sent
//!   anything new that day, answering is enough. Among several, one is
//!   drawn.
//! - Otherwise he makes room. Nothing is held against him.
//!
//! **Kept places change hands too.**
//! - A peer that isn't carrying the community holds none.
//! - One that hasn't answered for 3 days gives its place to an open peer
//!   that qualifies.
//! - Besides those, 2 a day change hands if an open peer qualifies, among
//!   peers kept for 4 days or more. The first goes at random. The second
//!   is the first of these that applies: one that sent nothing new in 7
//!   days while others did; one that leaves transfers unfinished; or of
//!   two drawn at random, the slow one if just one of them is slow.
//!
//! A peer that gives up a kept place has an open one again, for a day,
//! with its counts started over: it may earn its way back.
//!
//! **No place earns anything.** Nothing here credits work or reads
//! standing, and nothing of it leaves the node: no message or backup
//! carries a place, a count or a quality figure, and none of them holds an
//! address, a relay or a region.
//!
//! The rules are functions of a list (`settle`, `leaver`), so a test can
//! run them for months with no node. Times are passed in.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::community::CommunityId;
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use super::{Db, community_peers::MAX_REACHABLE, day_of};
use crate::db::carriers::DAY_MS;

/// Kept places in a full list. The other 16 are open.
pub(crate) const KEPT_PLACES: usize = 48;
/// How long a peer holds an open place before it may be asked to make
/// room.
pub(crate) const OPEN_FOR_MS: i64 = DAY_MS;
/// Pulls a peer answered, at least, to have proved itself, and the share
/// of those tried: 3 in 4.
pub(crate) const PROVEN_ANSWERS: i64 = 3;
/// Kept places that change hands a UTC day, besides those of peers that
/// stopped answering.
pub(crate) const CHANGES_A_DAY: i64 = 2;
/// How long a peer is kept before it can be drawn for a change.
pub(crate) const DRAWN_AFTER_MS: i64 = 4 * DAY_MS;
/// How long a kept peer may go without answering.
pub(crate) const SILENT_AFTER_MS: i64 = 3 * DAY_MS;
/// How long a kept peer may send nothing new, while others do, before
/// it's the first to go in the day's second change.
pub(crate) const NOTHING_NEW_FOR_MS: i64 = 7 * DAY_MS;
/// Pulls in a row an open place's holder leaves unanswered before it has
/// stopped answering, and makes room at once. A failed pull isn't repeated
/// for an hour, so that is 2 hours at least. One timeout costs nothing: a
/// busy answer isn't counted at all, and a poor connection isn't a fault.
pub(crate) const SILENT_PULLS: i64 = 3;
/// Of the 8 peers named in a day's referrals, how many come from open
/// places, so new names travel and not only well-known ones.
pub(crate) const REFERRALS_FROM_OPEN: usize = 4;

/// Measurements a quality finding needs, on 2 UTC days or more.
pub(crate) const ENOUGH_MEASURES: u32 = 20;
/// How many times worse than the middle of the list a peer is to be slow.
pub(crate) const SLOW_BY: f64 = 4.0;
/// Peers with a figure, at least, for the list to have a middle.
pub(crate) const MIDDLE_OF: usize = 5;
/// Past this many of one kind, a peer's measurements are halved: old ones
/// count for less.
const HALVE_PAST: u32 = 256;
/// The smallest transfer whose speed is measured.
pub(crate) const RATE_FROM_BYTES: u64 = 1024 * 1024;

/// What Kim's node measured of a peer, on connections and transfers it
/// made anyway: no probes. Kept beside the peer, and gone with it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Quality {
    /// Transfers begun, and those completed. Busy answers aren't begun.
    pub begun: u32,
    pub done: u32,
    /// Connections made: how many, the sum of their times in
    /// milliseconds, and of the squares.
    pub connects: u32,
    pub connect_ms: f64,
    pub connect_sq: f64,
    /// First bytes of transfers, the same way.
    pub firsts: u32,
    pub first_ms: f64,
    pub first_sq: f64,
    /// Transfers of 1 MiB or more: how many, and the sum of bytes a second.
    pub rates: u32,
    pub rate_sum: f64,
    /// The UTC days of the first measurement and the latest.
    pub first_day: i64,
    pub last_day: i64,
}

/// One thing measured of a peer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Measure {
    /// A connection made, in this many milliseconds.
    Connected(f64),
    /// A transfer begun.
    Begun,
    /// Its first byte, this long after it was asked for.
    FirstByte(f64),
    /// A transfer completed: its bytes, and how long it took.
    Done { bytes: u64, ms: f64 },
}

impl Quality {
    fn add(&mut self, m: Measure, day: i64) {
        if self.first_day == 0 {
            self.first_day = day;
        }
        self.last_day = day;
        match m {
            Measure::Connected(ms) => {
                self.connects += 1;
                self.connect_ms += ms;
                self.connect_sq += ms * ms;
                if self.connects > HALVE_PAST {
                    self.connects /= 2;
                    self.connect_ms /= 2.0;
                    self.connect_sq /= 2.0;
                }
            }
            Measure::Begun => {
                self.begun += 1;
                if self.begun > HALVE_PAST {
                    self.begun /= 2;
                    self.done /= 2;
                }
            }
            Measure::FirstByte(ms) => {
                self.firsts += 1;
                self.first_ms += ms;
                self.first_sq += ms * ms;
                if self.firsts > HALVE_PAST {
                    self.firsts /= 2;
                    self.first_ms /= 2.0;
                    self.first_sq /= 2.0;
                }
            }
            Measure::Done { bytes, ms } => {
                self.done = (self.done + 1).min(self.begun.max(1));
                if bytes >= RATE_FROM_BYTES && ms > 0.0 {
                    self.rates += 1;
                    self.rate_sum += bytes as f64 * 1000.0 / ms;
                    if self.rates > HALVE_PAST {
                        self.rates /= 2;
                        self.rate_sum /= 2.0;
                    }
                }
            }
        }
    }

    /// Whether `n` measurements are enough for a finding.
    fn enough(&self, n: u32) -> bool {
        n >= ENOUGH_MEASURES && self.last_day > self.first_day
    }

    /// It completes fewer than half of its transfers.
    pub(crate) fn unfinished(&self) -> bool {
        self.enough(self.begun) && self.done * 2 < self.begun
    }

    /// The figures a peer is compared on, each if there are enough
    /// measurements of it: the time to connect and its variation, the time
    /// to the first byte and its variation, in milliseconds, where more is
    /// worse; and bytes a second, where less is.
    fn figures(&self) -> [Option<f64>; 5] {
        let mean = |n: u32, sum: f64| self.enough(n).then(|| sum / n as f64);
        let spread = |n: u32, sum: f64, sq: f64| {
            self.enough(n).then(|| {
                let mean = sum / n as f64;
                (sq / n as f64 - mean * mean).max(0.0).sqrt()
            })
        };
        [
            mean(self.connects, self.connect_ms),
            spread(self.connects, self.connect_ms, self.connect_sq),
            mean(self.firsts, self.first_ms),
            spread(self.firsts, self.first_ms, self.first_sq),
            mean(self.rates, self.rate_sum),
        ]
    }
}

/// Which of `list` are slow: 4 times worse than the middle of this list on
/// the time to connect, the time to the first byte, the variation of
/// either, or bytes a second. Compared within the list, a node that is far
/// from everyone doesn't find everyone slow. A figure that fewer than 5 of
/// the list have has no middle, and finds nobody slow.
///
/// A floor and not a ranking: above it a faster peer gets nothing more.
pub(crate) fn slow(list: &[Held]) -> Vec<bool> {
    let figures: Vec<[Option<f64>; 5]> = list.iter().map(|h| h.quality.figures()).collect();
    let mut found = vec![false; list.len()];
    for figure in 0..5 {
        let mut have: Vec<f64> = figures.iter().filter_map(|f| f[figure]).collect();
        if have.len() < MIDDLE_OF {
            continue;
        }
        have.sort_by(f64::total_cmp);
        let middle = have[have.len() / 2];
        for (i, of) in figures.iter().enumerate() {
            let Some(value) = of[figure] else { continue };
            // Bytes a second is the last figure: less is worse.
            found[i] |= if figure == 4 {
                value * SLOW_BY < middle
            } else {
                middle > 0.0 && value > middle * SLOW_BY
            };
        }
    }
    found
}

/// The place one reachable peer holds on a community's list, as
/// `Node::community_places` tells it. No quality figure is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerPlace {
    pub peer: EndpointId,
    /// It holds a kept place, and not an open one.
    pub kept: bool,
    /// Since when it has had the place, in Unix milliseconds.
    pub placed_ms: i64,
    /// Pulls tried of it since then, and those it answered to the end.
    pub pulls: i64,
    pub answers: i64,
    /// When it last sent something asked for, lacked and checked.
    pub useful_ms: Option<i64>,
}

/// One peer on a community's list, as the rules see it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Held {
    pub peer: String,
    pub kept: bool,
    /// When it took the place it has.
    pub placed: i64,
    /// Pulls tried of it since then, and those it answered to the end.
    pub pulls: i64,
    pub answers: i64,
    /// When it last answered one.
    pub answered: Option<i64>,
    /// When it last sent something asked for, lacked and checked.
    pub useful: Option<i64>,
    pub carrying: bool,
    /// It left the last 3 pulls made of it unanswered, or more.
    pub silent: bool,
    /// When it last served a checked record.
    pub served: i64,
    pub quality: Quality,
}

impl Held {
    /// A peer that takes an open place at `now`.
    #[cfg(test)]
    pub(crate) fn new(peer: &str, now: i64) -> Self {
        Held {
            peer: peer.into(),
            kept: false,
            placed: now,
            pulls: 0,
            answers: 0,
            answered: None,
            useful: None,
            carrying: true,
            silent: false,
            served: now,
            quality: Quality::default(),
        }
    }

    /// It has proved itself in the place it holds: it answered at least 3
    /// pulls and 3 in 4 of those tried, and sent something new since it
    /// took the place. With `quiet`, nobody on the list sent anything new
    /// in the last day, and answering is enough: a quiet community
    /// doesn't lose its peers for being quiet.
    fn proved(&self, quiet: bool) -> bool {
        self.carrying
            && self.answers >= PROVEN_ANSWERS
            && self.answers * 4 >= self.pulls * 3
            && (quiet || self.useful.is_some_and(|at| at >= self.placed))
    }

    fn day_over(&self, now: i64) -> bool {
        now - self.placed >= OPEN_FOR_MS
    }
}

/// Nobody on `list` sent anything new in the day before `now`.
fn quiet(list: &[Held], now: i64) -> bool {
    !list
        .iter()
        .any(|h| h.useful.is_some_and(|at| at > now - DAY_MS))
}

/// Why a peer made room for a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Room {
    /// It isn't carrying the community.
    NotCarrying,
    /// It held an open place and didn't answer the last pull made of it.
    Silent,
    /// Its day in an open place was over.
    DayOver,
    /// The owner added a contact, and no open place was free: the peer
    /// that held one longest goes, within its day.
    ForContact,
}

/// Who on a full `list` makes room if a new peer serves at `now`, and why.
/// None if no open place is free: then no lead is tried. With
/// `for_contact` the new peer is a contact the owner added, which is
/// always tried, so someone always goes.
///
/// A peer that isn't carrying the community goes first. Then an open
/// place's holder that stopped answering. Then one whose day is over: one
/// that hasn't proved itself before one that has and found no kept place
/// free, and the longest in its place first. A kept place's holder never
/// makes room for a new peer.
pub(crate) fn leaver(list: &[Held], now: i64, for_contact: bool) -> Option<(usize, Room)> {
    let oldest = |of: &mut dyn Iterator<Item = (usize, &Held)>, key: &dyn Fn(&Held) -> i64| {
        of.min_by_key(|(_, h)| (key(h), h.peer.clone()))
            .map(|(i, _)| i)
    };
    let all = || list.iter().enumerate();
    if let Some(i) = oldest(&mut all().filter(|(_, h)| !h.carrying), &|h| h.served) {
        return Some((i, Room::NotCarrying));
    }
    let open = || all().filter(|(_, h)| !h.kept);
    if let Some(i) = oldest(&mut open().filter(|(_, h)| h.silent), &|h| h.placed) {
        return Some((i, Room::Silent));
    }
    let quiet = quiet(list, now);
    let over = || open().filter(|(_, h)| h.day_over(now));
    if let Some(i) = oldest(&mut over().filter(|(_, h)| !h.proved(quiet)), &|h| h.placed)
        .or_else(|| oldest(&mut over(), &|h| h.placed))
    {
        return Some((i, Room::DayOver));
    }
    if for_contact {
        return oldest(&mut open(), &|h| h.placed).map(|i| (i, Room::ForContact));
    }
    None
}

/// Why a kept place changed hands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Change {
    /// Its holder isn't carrying the community.
    NotCarrying,
    /// Its holder hadn't answered for 3 days.
    Silent,
    /// The day's first change: drawn at random.
    Drawn,
    /// The day's second: it sent nothing new in 7 days while others did.
    NothingNew,
    /// The day's second: it leaves transfers unfinished.
    Unfinished,
    /// The day's second: of two drawn, the slow one.
    Slow,
    /// The day's second: of two drawn, neither or both were slow.
    DrawnOfTwo,
}

/// The UTC day a list's changes were last counted in, and how many of its
/// 2 were made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Day {
    pub day: i64,
    pub changes: i64,
}

/// What a round's look at the places made of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Settled {
    /// Peers that moved from an open place to a kept one.
    pub kept: Vec<String>,
    /// Peers that gave up a kept place, and why.
    pub gave_up: Vec<(String, Change)>,
}

/// One round's look at a community's places at `now`: who moves to a kept
/// place, and which kept places change hands. `pick(n)` draws a number
/// under `n`. Nothing for a list that isn't full.
pub(crate) fn settle(
    list: &mut [Held],
    day: &mut Day,
    now: i64,
    pick: &mut dyn FnMut(usize) -> usize,
) -> Settled {
    let mut done = Settled::default();
    if (list.len() as i64) < MAX_REACHABLE {
        return done;
    }
    // A peer that isn't carrying the community holds no kept place
    // (correction A). It makes room for the next new peer.
    for h in list.iter_mut().filter(|h| h.kept && !h.carrying) {
        h.kept = false;
        done.gave_up.push((h.peer.clone(), Change::NotCarrying));
    }
    let quiet = quiet(list, now);
    // An open peer whose day is over and that has proved itself, drawn at
    // random: not the one that sent most.
    let qualifier = |list: &[Held], pick: &mut dyn FnMut(usize) -> usize| {
        let of: Vec<usize> = (0..list.len())
            .filter(|i| {
                let h = &list[*i];
                !h.kept && h.day_over(now) && h.proved(quiet)
            })
            .collect();
        (!of.is_empty()).then(|| of[pick(of.len()) % of.len()])
    };
    let keep = |list: &mut [Held], i: usize, done: &mut Settled| {
        list[i].kept = true;
        list[i].placed = now;
        done.kept.push(list[i].peer.clone());
    };
    // Back to an open place, for a day, with its counts started over.
    let give_up = |list: &mut [Held], i: usize, why: Change, done: &mut Settled| {
        let h = &mut list[i];
        h.kept = false;
        h.placed = now;
        h.pulls = 0;
        h.answers = 0;
        done.gave_up.push((h.peer.clone(), why));
    };

    // One that hasn't answered for 3 days gives its place to one that
    // qualifies.
    let silent: Vec<usize> = (0..list.len())
        .filter(|i| {
            let h = &list[*i];
            h.kept && h.answered.unwrap_or(h.placed) <= now - SILENT_AFTER_MS
        })
        .collect();
    for i in silent {
        let Some(q) = qualifier(list, pick) else {
            break;
        };
        give_up(list, i, Change::Silent, &mut done);
        // It keeps the date of its place, so its day is over: it makes
        // room when someone waits.
        list[i].placed = now - OPEN_FOR_MS;
        keep(list, q, &mut done);
    }
    // Kept places nobody holds go to those that qualify.
    while list.iter().filter(|h| h.kept).count() < KEPT_PLACES {
        let Some(q) = qualifier(list, pick) else {
            break;
        };
        keep(list, q, &mut done);
    }
    // The day's 2 changes.
    let today = day_of(now);
    if day.day != today {
        *day = Day {
            day: today,
            changes: 0,
        };
    }
    while day.changes < CHANGES_A_DAY && list.iter().filter(|h| h.kept).count() >= KEPT_PLACES {
        let Some(q) = qualifier(list, pick) else {
            break;
        };
        let drawable: Vec<usize> = (0..list.len())
            .filter(|i| list[*i].kept && now - list[*i].placed >= DRAWN_AFTER_MS)
            .collect();
        if drawable.is_empty() {
            break;
        }
        let draw =
            |of: &[usize], pick: &mut dyn FnMut(usize) -> usize| of[pick(of.len()) % of.len()];
        let (out, why) = if day.changes == 0 {
            (draw(&drawable, pick), Change::Drawn)
        } else {
            second_change(list, &drawable, now, pick)
        };
        give_up(list, out, why, &mut done);
        keep(list, q, &mut done);
        day.changes += 1;
    }
    done
}

/// Who gives up the day's second kept place, of `drawable`: the first of
/// these that applies. A peer that sent nothing new in 7 days while
/// others did. One that leaves transfers unfinished. Or of two drawn at
/// random, the slow one if just one of them is slow, and otherwise the
/// first drawn.
///
/// Being slow only tips a draw. Taking a slow peer first would, within
/// weeks, leave the kept places with almost none, however reliable they
/// are.
fn second_change(
    list: &[Held],
    drawable: &[usize],
    now: i64,
    pick: &mut dyn FnMut(usize) -> usize,
) -> (usize, Change) {
    let draw = |of: &[usize], pick: &mut dyn FnMut(usize) -> usize| of[pick(of.len()) % of.len()];
    let new_lately = |h: &Held| h.useful.is_some_and(|at| at > now - NOTHING_NEW_FOR_MS);
    let nothing_new: Vec<usize> = drawable
        .iter()
        .copied()
        .filter(|i| {
            !new_lately(&list[*i])
                && list
                    .iter()
                    .enumerate()
                    .any(|(j, other)| j != *i && new_lately(other))
        })
        .collect();
    if !nothing_new.is_empty() {
        return (draw(&nothing_new, pick), Change::NothingNew);
    }
    let unfinished: Vec<usize> = drawable
        .iter()
        .copied()
        .filter(|i| list[*i].quality.unfinished())
        .collect();
    if !unfinished.is_empty() {
        return (draw(&unfinished, pick), Change::Unfinished);
    }
    let first = draw(drawable, pick);
    let rest: Vec<usize> = drawable.iter().copied().filter(|i| *i != first).collect();
    if rest.is_empty() {
        return (first, Change::DrawnOfTwo);
    }
    let second = draw(&rest, pick);
    let slow = slow(list);
    match (slow[first], slow[second]) {
        (true, false) => (first, Change::Slow),
        (false, true) => (second, Change::Slow),
        _ => (first, Change::DrawnOfTwo),
    }
}

/// The peers named in a day's referrals, of `ranked`, each with whether it
/// holds a kept place, in the day's order: up to 4 from open places and
/// the rest from kept ones, `most` in all. If either kind runs short the
/// other makes up for it.
pub(crate) fn named<T: Copy>(ranked: &[(T, bool)], most: usize) -> Vec<T> {
    let kept = ranked.iter().filter(|(_, kept)| *kept).count();
    let open = ranked.len() - kept;
    let mut from_open = open
        .min(REFERRALS_FROM_OPEN.max(most.saturating_sub(kept)))
        .min(most);
    let mut from_kept = kept.min(most - from_open);
    ranked
        .iter()
        .filter(|(_, kept)| {
            let left = if *kept {
                &mut from_kept
            } else {
                &mut from_open
            };
            let named = *left > 0;
            *left -= usize::from(named);
            named
        })
        .map(|(peer, _)| *peer)
        .collect()
}

impl Db {
    /// Sets `SimSettings::kept_places`, once, as the node starts.
    pub(crate) fn set_kept_places(&self, on: bool) {
        self.kept_places
            .store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether a full list keeps places (`SimSettings::kept_places`).
    pub(crate) fn kept_places(&self) -> bool {
        self.kept_places.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// A pull of the reachable peer `peer` was tried: `answered` if it
    /// answered to the end, with records or with none. A busy answer isn't
    /// noted at all. Nothing for a peer that isn't carrying the community:
    /// its answers count neither for nor against it (correction A).
    pub(crate) fn note_pull(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        answered: bool,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE community_peers
             SET pulls = COALESCE(pulls, 0) + 1, answers = COALESCE(answers, 0) + ?3,
                 missed = CASE WHEN ?3 THEN 0 ELSE COALESCE(missed, 0) + 1 END,
                 answered_ms = CASE WHEN ?3 THEN ?4 ELSE answered_ms END
             WHERE community = ?1 AND peer = ?2 AND kind = 'reachable' AND recheck_ms IS NULL",
            params![community.to_string(), peer.to_string(), answered, now],
        )?;
        Ok(())
    }

    /// Notes what was measured of the reachable peer `peer` at `now`, on a
    /// connection or a transfer the node made anyway. Nothing if it isn't
    /// one of `community`'s reachable peers.
    pub(crate) fn note_quality(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        measured: &[Measure],
        now: i64,
    ) -> Result<()> {
        if measured.is_empty() || !self.kept_places() {
            return Ok(());
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        let kept: Option<Option<String>> = tx
            .query_row(
                "SELECT quality FROM community_peers
                 WHERE community = ?1 AND peer = ?2 AND kind = 'reachable'",
                params![c, p],
                |r| r.get(0),
            )
            .optional()?;
        let Some(kept) = kept else { return Ok(()) };
        let mut quality: Quality = kept
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        for m in measured {
            quality.add(*m, day_of(now));
        }
        tx.execute(
            "UPDATE community_peers SET quality = ?3 WHERE community = ?1 AND peer = ?2",
            params![c, p, serde_json::to_string(&quality)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Whether a lead of `community` may be tried at `now`: its list isn't
    /// full, or someone would make room if the lead served. Always, with
    /// kept places off.
    pub(crate) fn open_place_free(&self, community: &CommunityId, now: i64) -> Result<bool> {
        if !self.kept_places() {
            return Ok(true);
        }
        let conn = self.conn();
        let list = load(&conn, &community.to_string())?;
        Ok((list.len() as i64) < MAX_REACHABLE || leaver(&list, now, false).is_some())
    }

    /// One round's look at `community`'s places at `now` (`settle`), kept.
    /// `pick(n)` draws a number under `n`.
    pub(crate) fn places_round(
        &self,
        community: &CommunityId,
        now: i64,
        pick: &mut dyn FnMut(usize) -> usize,
    ) -> Result<Settled> {
        if !self.kept_places() {
            return Ok(Settled::default());
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let was = load(&tx, &c)?;
        if (was.len() as i64) < MAX_REACHABLE {
            return Ok(Settled::default());
        }
        let day_was: Day = tx
            .query_row(
                "SELECT day, changes FROM community_places WHERE community = ?1",
                params![c],
                |r| {
                    Ok(Day {
                        day: r.get(0)?,
                        changes: r.get(1)?,
                    })
                },
            )
            .optional()?
            .unwrap_or_default();
        let (mut list, mut day) = (was.clone(), day_was);
        let settled = settle(&mut list, &mut day, now, pick);
        for (h, before) in list.iter().zip(&was) {
            if h != before {
                tx.execute(
                    "UPDATE community_peers
                     SET place = ?3, placed_ms = ?4, pulls = ?5, answers = ?6
                     WHERE community = ?1 AND peer = ?2",
                    params![
                        c,
                        h.peer,
                        h.kept.then_some("kept"),
                        h.placed,
                        h.pulls,
                        h.answers
                    ],
                )?;
            }
        }
        if day != day_was {
            tx.execute(
                "INSERT INTO community_places (community, day, changes) VALUES (?1, ?2, ?3)
                 ON CONFLICT (community) DO UPDATE SET day = excluded.day,
                     changes = excluded.changes",
                params![c, day.day, day.changes],
            )?;
        }
        tx.commit()?;
        Ok(settled)
    }

    /// The place each of `community`'s reachable peers holds, by peer. For
    /// tests and `osp-sim`.
    pub(crate) fn places(&self, community: &CommunityId) -> Result<Vec<PeerPlace>> {
        load(&self.conn(), &community.to_string())?
            .into_iter()
            .map(|h| {
                Ok(PeerPlace {
                    peer: h.peer.parse()?,
                    kept: h.kept,
                    placed_ms: h.placed,
                    pulls: h.pulls,
                    answers: h.answers,
                    useful_ms: h.useful,
                })
            })
            .collect()
    }
}

/// `community`'s reachable peers, by peer.
pub(super) fn load(conn: &rusqlite::Connection, community: &str) -> Result<Vec<Held>> {
    let mut stmt = conn.prepare_cached(
        "SELECT peer, place IS NOT NULL, COALESCE(placed_ms, joined_ms, added_ms),
                COALESCE(pulls, 0), COALESCE(answers, 0), answered_ms, useful_ms,
                recheck_ms IS NULL, COALESCE(missed, 0) >= ?2, COALESCE(served_ms, 0), quality
         FROM community_peers WHERE community = ?1 AND kind = 'reachable' ORDER BY peer",
    )?;
    let rows = stmt
        .query_map(params![community, SILENT_PULLS], |r| {
            Ok(Held {
                peer: r.get(0)?,
                kept: r.get(1)?,
                placed: r.get(2)?,
                pulls: r.get(3)?,
                answers: r.get(4)?,
                answered: r.get(5)?,
                useful: r.get(6)?,
                carrying: r.get(7)?,
                silent: r.get(8)?,
                served: r.get(9)?,
                quality: r
                    .get::<_, Option<String>>(10)?
                    .and_then(|json| serde_json::from_str(&json).ok())
                    .unwrap_or_default(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// `peer` takes an open place on `community`'s list at `now`: it came to
/// serve, as a lead or as a peer that carries the community again. Its
/// counts start over.
pub(super) fn placed(tx: &Transaction, community: &str, peer: &str, now: i64) -> Result<()> {
    tx.execute(
        "UPDATE community_peers
         SET place = NULL, placed_ms = ?3, pulls = 0, answers = 0, missed = 0,
             answered_ms = NULL
         WHERE community = ?1 AND peer = ?2",
        params![community, peer, now],
    )?;
    Ok(())
}

/// `newcomer` has just served and `community`'s list is one over: someone
/// else makes room (`leaver`). With `for_contact` the newcomer is a
/// contact the owner added. If nobody would by the rules, as when a lead
/// was tried before the list filled, the open place held longest goes: the
/// list never holds more than 64.
pub(super) fn make_room(
    tx: &Transaction,
    community: &str,
    newcomer: &str,
    for_contact: bool,
    now: i64,
) -> Result<Option<Room>> {
    let list: Vec<Held> = load(tx, community)?
        .into_iter()
        .filter(|h| h.peer != newcomer)
        .collect();
    let Some((i, why)) = leaver(&list, now, for_contact).or_else(|| leaver(&list, now, true))
    else {
        return Ok(None);
    };
    tx.execute(
        "DELETE FROM community_peers WHERE community = ?1 AND peer = ?2",
        params![community, list[i].peer],
    )?;
    // Remembered as let go, as when a full list drops its oldest
    // (`community_overlooked`).
    super::community_overlooked::let_go(tx, community, &list[i].peer, now)?;
    Ok(Some(why))
}

/// The node `node`, reached at `endpoint`, sent bad data of the swarm
/// `swarm` (`bad_partner`): if the swarm is a community and the node one of
/// its reachable peers, it holds no kept place from `now`. It has an open
/// one whose day is over, with nothing to show for itself, so it is the
/// first to make room for a peer that carries the community.
pub(super) fn bad_data(
    tx: &Transaction,
    swarm: &str,
    node: &str,
    endpoint: &str,
    now: i64,
) -> Result<()> {
    let Some(community) = swarm.strip_prefix("community:") else {
        return Ok(());
    };
    tx.execute(
        "UPDATE community_peers
         SET place = NULL, placed_ms = ?4, pulls = 0, answers = 0, useful_ms = NULL
         WHERE community = ?1 AND peer IN (?2, ?3) AND kind = 'reachable'",
        params![community, node, endpoint, now - OPEN_FOR_MS],
    )?;
    Ok(())
}

/// `community`'s subscription is back from a pause of `away` milliseconds:
/// the node asked nobody meanwhile, so the pause doesn't count against the
/// day a peer has in an open place, the 3 days a kept peer may go without
/// answering or the 7 it may send nothing new.
pub(super) fn back_from_pause(
    tx: &Transaction,
    community: &str,
    away: i64,
    now: i64,
) -> Result<()> {
    tx.execute(
        "UPDATE community_peers
         SET placed_ms = MIN(placed_ms + ?2, ?3), answered_ms = MIN(answered_ms + ?2, ?3),
             useful_ms = MIN(useful_ms + ?2, ?3)
         WHERE community = ?1 AND kind = 'reachable'",
        params![community, away, now],
    )?;
    Ok(())
}

/// The node `node`, reached at `endpoint`, sent
/// this node something of the swarm `swarm` that it had asked for, lacked
/// and checked, at `now` (`credit_partner`): if the swarm is a community
/// and the node one of its reachable peers, that is when it was last
/// useful.
pub(super) fn useful(
    tx: &Transaction,
    swarm: &str,
    node: &str,
    endpoint: &str,
    now: i64,
) -> Result<()> {
    let Some(community) = swarm.strip_prefix("community:") else {
        return Ok(());
    };
    tx.execute(
        "UPDATE community_peers SET useful_ms = ?4
         WHERE community = ?1 AND peer IN (?2, ?3) AND kind = 'reachable'",
        params![community, node, endpoint, now],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use iroh::SecretKey;
    use tempfile::TempDir;

    use super::*;
    use crate::db::{
        community_peers::{MAX_POTENTIAL, Referral},
        partners::Way,
    };
    use osp_proto::rpc::SubscriptionState;

    const HOUR: i64 = 60 * 60 * 1000;
    /// The start of a UTC day: 2027-01-16.
    const T0: i64 = 20_834 * DAY_MS;

    /// Numbers that look random and are the same every run.
    struct Dice(u64);

    impl Dice {
        fn pick(&mut self, under: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % under as u64) as usize
        }
    }

    fn name(n: usize) -> String {
        format!("n{n:03}")
    }

    /// Kim's full list at `now`: the first `kept` names hold kept places,
    /// for 10 days already, and the rest open ones taken at `now`.
    fn full(now: i64, kept: usize) -> Vec<Held> {
        (0..MAX_REACHABLE as usize)
            .map(|n| {
                let mut h = Held::new(&name(n), now);
                if n < kept {
                    h.kept = true;
                    h.placed = now - 10 * DAY_MS;
                    h.answered = Some(now);
                    h.useful = Some(now);
                }
                h
            })
            .collect()
    }

    /// The peer answers a pull to the end, with nothing new.
    fn answers(h: &mut Held, now: i64) {
        h.pulls += 1;
        h.answers += 1;
        h.answered = Some(now);
        h.silent = false;
    }

    /// And sends something Kim asked for, lacked and checked.
    fn sends(h: &mut Held, now: i64) {
        answers(h, now);
        h.useful = Some(now);
        h.served = now;
    }

    /// `peer` comes as a lead at `now`. Kim's node tries it only if someone
    /// would make room; then it serves the founding record and takes that
    /// place. Who made room, if it was tried.
    fn arrives(list: &mut [Held], peer: &str, now: i64) -> Option<(String, Room)> {
        let (i, why) = leaver(list, now, false)?;
        let gone = std::mem::replace(&mut list[i], Held::new(peer, now));
        Some((gone.peer, why))
    }

    fn kept(list: &[Held]) -> BTreeSet<String> {
        list.iter()
            .filter(|h| h.kept)
            .map(|h| h.peer.clone())
            .collect()
    }

    fn at<'a>(list: &'a mut [Held], peer: &str) -> &'a mut Held {
        list.iter_mut().find(|h| h.peer == peer).unwrap()
    }

    /// Bob holds a kept place and has nothing new: he answers 120 pulls in
    /// 30 days with no record. Strangers come all the while, each with the
    /// founding record, which Kim has, and each answers every pull with
    /// nothing new too. Others in the community do send new things. Bob
    /// keeps his place, and no stranger gets a kept one: 16 open places
    /// are all they pass through.
    ///
    /// Then two strangers send something Kim lacked. They have proved
    /// themselves, so two kept places change hands that day, and Bob,
    /// with nothing new for 7 days while others had, is one who gives his
    /// up: for a peer that showed more, and never for one that only came.
    #[test]
    fn nothing_new_keeps_a_kept_place_and_a_stranger_repeating_the_founding_record_takes_none() {
        let mut list = full(T0, 48);
        let (mut day, mut dice) = (Day::default(), Dice(7));
        let bob = name(0);
        at(&mut list, &bob).useful = Some(T0 - DAY_MS);
        let mut strangers = 0;
        let mut passed = BTreeSet::new();
        for hour in 1..=30 * 24 {
            let now = T0 + hour * HOUR;
            for h in list.iter_mut() {
                let stranger = !h.kept;
                if h.peer == bob {
                    // Every 6 hours, nothing new.
                    if hour % 6 == 0 {
                        answers(h, now);
                    }
                } else if stranger {
                    // Nothing new, and the founding record once more.
                    answers(h, now);
                    h.served = now;
                } else {
                    sends(h, now);
                }
            }
            let settled = settle(&mut list, &mut day, now, &mut |n| dice.pick(n));
            assert_eq!(settled, Settled::default(), "hour {hour}");
            while let Some((gone, why)) = arrives(&mut list, &name(1000 + strangers), now) {
                assert_eq!(why, Room::DayOver);
                assert!(gone != bob && passed.insert(gone));
                strangers += 1;
            }
        }
        assert_eq!(at(&mut list, &bob).answers, 120);
        assert!(at(&mut list, &bob).kept);
        assert_eq!(kept(&list), (0..48).map(name).collect());
        // 16 open places, each for a day, 30 times over.
        assert_eq!(strangers, 16 * 30);

        // Two strangers send something new, and their day is over.
        let now = T0 + 31 * DAY_MS;
        let proved: Vec<String> = list
            .iter()
            .filter(|h| !h.kept)
            .take(2)
            .map(|h| h.peer.clone())
            .collect();
        for h in list.iter_mut().filter(|h| h.kept && h.peer != bob) {
            sends(h, now);
        }
        for peer in &proved {
            for _ in 0..3 {
                sends(at(&mut list, peer), now);
            }
        }
        let settled = settle(&mut list, &mut day, now, &mut |n| dice.pick(n));
        assert_eq!(
            settled.kept.iter().collect::<BTreeSet<_>>(),
            proved.iter().collect()
        );
        assert_eq!(settled.gave_up.len(), 2);
        assert!(
            settled.gave_up.contains(&(bob.clone(), Change::NothingNew))
                || settled.gave_up[0] == (bob.clone(), Change::Drawn),
            "{settled:?}"
        );
        // He has an open place again, for a day, and is still on the list.
        let bob = at(&mut list, &bob);
        assert!(!bob.kept && bob.placed == now && bob.answers == 0);
    }

    /// An open place lasts its day. While all 16 are within theirs and
    /// answering, no lead is tried: nobody would make room. One that stops
    /// answering makes room at once. When the day is over, one that hasn't
    /// proved itself goes before one that has, and the longest there
    /// first. The owner's contact is tried whatever the places hold.
    #[test]
    fn an_open_place_lasts_its_day() {
        let mut list = full(T0, 48);
        let late = T0 + 23 * HOUR;
        for h in list.iter_mut() {
            sends(h, late);
            sends(h, late);
            sends(h, late);
        }
        assert_eq!(leaver(&list, late, false), None);
        assert_eq!(arrives(&mut list, "lead", late), None);
        // The owner's contact: the open place held longest, by name among
        // equals. Never a kept one.
        assert_eq!(leaver(&list, late, true), Some((48, Room::ForContact)));

        // n050 doesn't answer a pull.
        list[50].pulls += 1;
        list[50].silent = true;
        assert_eq!(leaver(&list, late, false), Some((50, Room::Silent)));
        answers(&mut list[50], late);

        // The day is over. n055 answered 3 pulls of 5: under 3 in 4.
        let over = T0 + DAY_MS;
        list[55].pulls += 2;
        assert_eq!(leaver(&list, over, false), Some((55, Room::DayOver)));
        assert_eq!(
            arrives(&mut list, "lead", over),
            Some((name(55), Room::DayOver))
        );
        // The rest have proved themselves and no kept place is free: the
        // first of them makes room all the same, and the lead that just
        // came has its own day.
        assert_eq!(leaver(&list, over, false), Some((48, Room::DayOver)));
        for n in 0..15 {
            let gone = arrives(&mut list, &format!("lead{n}"), over).unwrap();
            assert_eq!(gone.1, Room::DayOver);
        }
        assert_eq!(arrives(&mut list, "one more", over), None);
        assert_eq!(kept(&list), (0..48).map(name).collect());
        // A peer that isn't carrying the community makes room before any
        // of them, from a kept place too.
        list[3].carrying = false;
        assert_eq!(leaver(&list, over, false), Some((3, Room::NotCarrying)));
    }

    /// One kept place is free and three open peers have proved themselves.
    /// Which of them gets it is a draw: over 3,000 draws each gets about a
    /// third. Nothing the rule sees says how much a peer sent: one record
    /// or fifty files leave the same date. A peer that sent nothing new
    /// doesn't qualify while others did.
    #[test]
    fn a_kept_place_is_drawn_among_those_that_proved_themselves() {
        let mut won = [0; 3];
        for seed in 1..=3_000 {
            let mut list = full(T0, 47);
            let now = T0 + DAY_MS;
            // Kept for a day: none of them can be drawn to change hands.
            for h in list.iter_mut().filter(|h| h.kept) {
                h.placed = T0;
            }
            // n047, n048 and n049 answered 3 pulls and sent something.
            for h in list.iter_mut().take(50) {
                for _ in 0..3 {
                    sends(h, now - HOUR);
                }
            }
            // n050 answered and sent nothing; n051 sent something and
            // answered 2 pulls.
            for _ in 0..3 {
                answers(&mut list[50], now - HOUR);
            }
            sends(&mut list[51], now - HOUR);
            answers(&mut list[51], now - HOUR);
            let mut dice = Dice(seed);
            let settled = settle(&mut list, &mut Day::default(), now, &mut |n| dice.pick(n));
            assert_eq!(settled.kept.len(), 1);
            assert!(settled.gave_up.is_empty());
            let n: usize = settled.kept[0][1..].parse().unwrap();
            won[n - 47] += 1;
        }
        assert!(won.iter().all(|n| (850..=1_150).contains(n)), "{won:?}");
    }

    /// Kept places change hands 2 a UTC day when open peers qualify, and
    /// only among peers kept for 4 days or more: none in the first 4 days
    /// of a list whose 48 were all kept together, and never one the day
    /// brought in. Whoever gives one up has an open place again, with a
    /// day of its own.
    #[test]
    fn kept_places_change_hands_2_a_day_and_none_under_4_days() {
        let mut list = full(T0, 48);
        for h in list.iter_mut().filter(|h| h.kept) {
            h.placed = T0;
        }
        let (mut day, mut dice) = (Day::default(), Dice(11));
        let mut changes = Vec::new();
        for hour in 0..12 * 24 {
            let now = T0 + hour * HOUR;
            for h in list.iter_mut() {
                sends(h, now);
                // Open peers whose day is over, with enough to show.
                if !h.kept && h.answers < 3 {
                    h.answers = 3;
                    h.pulls = 3;
                }
            }
            let kept_since: Vec<(String, i64)> = list
                .iter()
                .filter(|h| h.kept)
                .map(|h| (h.peer.clone(), h.placed))
                .collect();
            let settled = settle(&mut list, &mut day, now, &mut |n| dice.pick(n));
            assert_eq!(settled.kept.len(), settled.gave_up.len());
            assert_eq!(kept(&list).len(), 48);
            for (peer, why) in settled.gave_up {
                let since = kept_since.iter().find(|(p, _)| *p == peer).unwrap().1;
                assert!(now - since >= DRAWN_AFTER_MS, "{peer} kept {since}");
                let h = at(&mut list, &peer);
                assert!(!h.kept && h.placed == now && h.pulls == 0);
                changes.push((day_of(now) - day_of(T0), why));
            }
        }
        for d in 0..12 {
            let of: Vec<Change> = changes
                .iter()
                .filter(|(on, _)| *on == d)
                .map(|(_, why)| *why)
                .collect();
            if d < 4 {
                assert!(of.is_empty(), "day {d}: {of:?}");
            } else {
                // The first is a draw. The second is a draw of two:
                // everybody sends new things, finishes and is fast.
                assert_eq!(of, [Change::Drawn, Change::DrawnOfTwo], "day {d}");
            }
        }
    }

    /// A quiet community: 64 peers that all answer, nothing posted for 30
    /// days. Answering is enough for a kept place, nobody leaves the list
    /// and nobody gives up a place for having nothing new or for silence.
    #[test]
    fn a_quiet_community_lets_nobody_go_for_having_nothing_new() {
        let mut list = full(T0, 0);
        let names: BTreeSet<String> = list.iter().map(|h| h.peer.clone()).collect();
        let (mut day, mut dice) = (Day::default(), Dice(3));
        let mut reasons = BTreeSet::new();
        for hour in 0..30 * 24 {
            let now = T0 + hour * HOUR;
            for h in list.iter_mut() {
                if hour % 4 == 0 {
                    answers(h, now);
                }
            }
            let settled = settle(&mut list, &mut day, now, &mut |n| dice.pick(n));
            reasons.extend(settled.gave_up.iter().map(|(_, why)| format!("{why:?}")));
            if hour == 23 {
                assert!(kept(&list).is_empty(), "nobody's day is over");
            }
            if hour == 24 {
                assert_eq!(kept(&list).len(), 48);
            }
        }
        assert_eq!(
            list.iter().map(|h| h.peer.clone()).collect::<BTreeSet<_>>(),
            names
        );
        assert_eq!(kept(&list).len(), 48);
        // Places still pass around, by the draw, so the 16 in open places
        // aren't shut out of the kept ones.
        assert_eq!(
            reasons,
            BTreeSet::from(["Drawn".to_string(), "DrawnOfTwo".to_string()])
        );
    }

    /// 48 peers proved themselves and go on sending new things. 100
    /// strangers come, each with a valid founding record, and each answers
    /// every pull, with nothing Kim lacks. Each has an open place for its
    /// day. None of the 48 loses its place to them.
    #[test]
    fn a_hundred_strangers_never_take_the_place_of_a_peer_that_proved_itself() {
        let mut list = full(T0, 48);
        let (mut day, mut dice) = (Day::default(), Dice(5));
        let mut came = 0;
        let mut hour = 0;
        while came < 100 {
            hour += 1;
            let now = T0 + hour * HOUR;
            for h in list.iter_mut() {
                if h.kept {
                    sends(h, now);
                } else {
                    answers(h, now);
                }
            }
            let settled = settle(&mut list, &mut day, now, &mut |n| dice.pick(n));
            assert_eq!(settled, Settled::default());
            while came < 100 {
                let Some((gone, _)) = arrives(&mut list, &name(1000 + came), now) else {
                    break;
                };
                assert!(
                    gone[1..].parse::<usize>().unwrap() >= 48,
                    "{gone} made room"
                );
                came += 1;
            }
        }
        assert_eq!(kept(&list), (0..48).map(name).collect());
        // 16 a day: the hundredth came on the seventh day.
        assert_eq!(hour, 7 * 24);
    }

    /// What Kim's node measured of a peer: `n` connections of `ms` each,
    /// give or take `spread`, on 2 days.
    fn measured(n: u32, ms: f64, spread: f64) -> Quality {
        let mut q = Quality::default();
        for i in 0..n {
            let off = if i % 2 == 0 { spread } else { -spread };
            q.add(Measure::Connected(ms + off), 20_834 + i64::from(i % 2));
        }
        q
    }

    fn with_quality(list: &mut [Held], of: impl Fn(usize) -> Quality) {
        for (n, h) in list.iter_mut().enumerate() {
            h.quality = of(n);
        }
    }

    /// The floor: slow is 4 times worse than the middle of Kim's own list,
    /// found from 20 measurements on 2 days or more. A peer 3 times worse
    /// isn't slow, and is treated exactly as the fastest. If everyone is
    /// far from Kim nobody is slow. Each of the figures can find a peer
    /// slow: the time to connect, its variation, the time to a transfer's
    /// first byte, and bytes a second.
    #[test]
    fn slow_is_a_floor_within_the_list() {
        let mut list = full(T0, 48);
        with_quality(&mut list, |n| match n {
            1 => measured(40, 300.0, 5.0),
            2 => measured(40, 500.0, 5.0),
            // Too few measurements, and all on one day.
            3 => measured(19, 5_000.0, 5.0),
            4 => {
                let mut q = Quality::default();
                (0..40).for_each(|_| q.add(Measure::Connected(5_000.0), 20_834));
                q
            }
            // As fast as the rest in the middle, and very uneven.
            5 => measured(40, 100.0, 90.0),
            _ => measured(40, 100.0, 5.0),
        });
        let found = slow(&list);
        let slow_ones: Vec<usize> = (0..64).filter(|n| found[*n]).collect();
        assert_eq!(slow_ones, [2, 5]);

        // Kim is far from everyone: all take 2 seconds. Nobody is slow.
        with_quality(&mut list, |_| measured(40, 2_000.0, 100.0));
        assert!(slow(&list).iter().all(|s| !s));

        // Fewer than 5 peers measured: no middle, and nobody slow.
        with_quality(&mut list, |n| match n {
            0 => measured(40, 9_000.0, 5.0),
            1..=3 => measured(40, 100.0, 5.0),
            _ => Quality::default(),
        });
        assert!(slow(&list).iter().all(|s| !s));

        // Transfers: the first byte, and bytes a second on files of 1 MiB
        // or more. A small file's rate isn't measured.
        let transfers = |first_ms: f64, mib_a_second: f64, bytes: u64| {
            let mut q = Quality::default();
            for i in 0..40 {
                let day = 20_834 + i % 2;
                q.add(Measure::Begun, day);
                q.add(Measure::FirstByte(first_ms), day);
                let ms = bytes as f64 / (mib_a_second * 1024.0 * 1024.0) * 1000.0;
                q.add(Measure::Done { bytes, ms }, day);
            }
            q
        };
        let mib = 1024 * 1024;
        with_quality(&mut list, |n| match n {
            0 => transfers(900.0, 8.0, 4 * mib),
            1 => transfers(200.0, 1.0, 4 * mib),
            2 => transfers(200.0, 0.01, mib / 2),
            _ => transfers(200.0, 8.0, 4 * mib),
        });
        let found = slow(&list);
        assert_eq!((0..64).filter(|n| found[*n]).collect::<Vec<_>>(), [0, 1]);
        assert!(list.iter().all(|h| !h.quality.unfinished()));

        // Unfinished: fewer than half of the transfers begun were completed.
        let mut q = Quality::default();
        for i in 0..40 {
            q.add(Measure::Begun, 20_834 + i % 2);
            if i % 3 == 0 {
                q.add(Measure::Done { bytes: 10, ms: 5.0 }, 20_834 + i % 2);
            }
        }
        assert!(q.unfinished());
    }

    /// A slow peer loses only a draw. In the day's second change two kept
    /// peers are drawn: if just one of them is slow it goes, and if both
    /// or neither are, the first drawn. Its open place is never touched
    /// for being slow, it's never taken first, and after giving up a kept
    /// place it has an open one like anybody.
    #[test]
    fn a_slow_peer_loses_only_a_draw() {
        let mut list = full(T0, 48);
        let now = T0 + DAY_MS;
        with_quality(&mut list, |n| match n {
            0 | 1 | 60 => measured(40, 900.0, 5.0),
            _ => measured(40, 100.0, 5.0),
        });
        for h in list.iter_mut() {
            sends(h, now);
        }
        let mut counts = std::collections::BTreeMap::new();
        for seed in 1..=2_000 {
            let mut dice = Dice(seed);
            let drawable: Vec<usize> = (0..48).collect();
            let (out, why) = second_change(&list, &drawable, now, &mut |n| dice.pick(n));
            let slow_out = out < 2;
            *counts.entry((slow_out, why)).or_insert(0) += 1;
        }
        // Two slow of 48. Both drawn: 2 x 1 of 48 x 47. Just one: about 1
        // draw in 12, and then it's the slow one that goes.
        let of = |slow_out: bool, why: Change| counts.get(&(slow_out, why)).copied().unwrap_or(0);
        assert_eq!(of(false, Change::Slow), 0);
        assert!((110..=230).contains(&of(true, Change::Slow)), "{counts:?}");
        assert!(of(true, Change::DrawnOfTwo) <= 10, "{counts:?}");
        assert!(of(false, Change::DrawnOfTwo) >= 1_700, "{counts:?}");

        // n060 is slow and holds an open place, within its day and after
        // it: it makes room in its turn, by the date and not by its speed.
        assert_eq!(leaver(&list, now - HOUR, false), None);
        for h in list.iter_mut().filter(|h| !h.kept) {
            h.answers = 3;
            h.pulls = 3;
        }
        assert_eq!(leaver(&list, now, false), Some((48, Room::DayOver)));
    }

    /// The share of the list's places that slow nodes hold, over 60 days
    /// of the list's rules alone: 250 names that all answer and all send
    /// new things, one in `one_in` of them slow. Returns the share over
    /// the 60 days and over the last 30, each as a fraction of an even
    /// share.
    fn slow_share(one_in: usize, seed: u64) -> (f64, f64) {
        let mut dice = Dice(seed);
        let is_slow = |n: usize| n.is_multiple_of(one_in);
        let quality = |n: usize| measured(40, if is_slow(n) { 900.0 } else { 100.0 }, 5.0);
        let number = |h: &Held| h.peer[1..].parse::<usize>().unwrap();
        let mut order: Vec<usize> = (0..250).collect();
        for i in (1..order.len()).rev() {
            order.swap(i, dice.pick(i + 1));
        }
        let mut list: Vec<Held> = order[..64]
            .iter()
            .map(|n| {
                let mut h = Held::new(&name(*n), T0);
                h.quality = quality(*n);
                h
            })
            .collect();
        let mut day = Day::default();
        let (mut all, mut late) = (0.0, 0.0);
        for hour in 0..60 * 24 {
            let now = T0 + hour * HOUR;
            for h in list.iter_mut() {
                sends(h, now);
            }
            settle(&mut list, &mut day, now, &mut |n| dice.pick(n));
            // Names not on the list come as leads while someone would
            // make room.
            while leaver(&list, now, false).is_some() {
                let n = loop {
                    let n = dice.pick(250);
                    if !list.iter().any(|h| number(h) == n) {
                        break n;
                    }
                };
                arrives(&mut list, &name(n), now).unwrap();
                at(&mut list, &name(n)).quality = quality(n);
            }
            let slow = list.iter().filter(|h| is_slow(number(h))).count() as f64;
            all += slow;
            if hour >= 30 * 24 {
                late += slow;
            }
        }
        let even = 64.0 * (0..250).filter(|n| is_slow(*n)).count() as f64 / 250.0;
        (all / (60.0 * 24.0) / even, late / (30.0 * 24.0) / even)
    }

    /// The requirement that protects slow, reliable nodes, on the rule
    /// alone: over 60 days, with a fifth of 250 names slow and again with
    /// one in twenty, slow nodes hold at least 70% of an even share of
    /// Kim's 64 places. Also over the last 30 of the 60 days, once the
    /// first, even filling of the list has worn off.
    #[test]
    fn slow_nodes_hold_their_share_of_the_places_over_60_days() {
        for one_in in [5, 20] {
            let runs: Vec<(f64, f64)> = (1..=20).map(|seed| slow_share(one_in, seed)).collect();
            let all = runs.iter().map(|r| r.0).sum::<f64>() / runs.len() as f64;
            let late = runs.iter().map(|r| r.1).sum::<f64>() / runs.len() as f64;
            println!("one in {one_in} slow: {all:.3} of an even share, {late:.3} in days 31 to 60");
            assert!(all >= 0.70 && late >= 0.70, "one in {one_in}: {all} {late}");
            // And no more than an even share: being slow earns nothing.
            assert!(late <= 1.0, "one in {one_in}: {late}");
        }
    }

    fn open() -> (TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        (dir, db)
    }

    fn node(n: u32) -> EndpointId {
        let mut seed = [0; 32];
        seed[..4].copy_from_slice(&n.to_be_bytes());
        seed[31] = 1;
        SecretKey::from_bytes(&seed).public()
    }

    fn subscribed(db: &Db) -> CommunityId {
        let c = CommunityId::from_bytes([7; 32]);
        db.activate_subscription(&c, T0).unwrap();
        c
    }

    /// Kim's 64 peers in the database, nodes 100 to 163, on the list since
    /// `now`.
    fn peers(db: &Db, c: &CommunityId, now: i64) {
        for n in 100..164 {
            db.add_contact(c, &node(n), now).unwrap();
            db.note_served(c, &node(n), now).unwrap();
        }
    }

    fn place(db: &Db, c: &CommunityId, peer: EndpointId) -> Option<PeerPlace> {
        db.places(c).unwrap().into_iter().find(|p| p.peer == peer)
    }

    /// Each peer answers 3 pulls and sends one new record.
    fn all_prove_themselves(db: &Db, c: &CommunityId, now: i64) {
        for p in db.places(c).unwrap() {
            for _ in 0..3 {
                db.note_pull(c, &p.peer, true, now).unwrap();
            }
            db.credit_partner(c, &p.peer, &p.peer, Way::ServedMe, 100, now)
                .unwrap();
        }
    }

    /// The rules, through the database and the calls a round makes: what a
    /// pull and a checked record leave, when a lead may be tried, who makes
    /// room, who is kept, and what a peer that stopped carrying the
    /// community or sent bad data holds.
    #[test]
    fn a_full_list_keeps_places_in_the_database() {
        let (_dir, db) = open();
        let c = subscribed(&db);
        peers(&db, &c, T0);
        let (bob, carol, dave) = (node(100), node(101), node(102));
        let all = db.places(&c).unwrap();
        assert_eq!(all.len(), 64);
        assert!(
            all.iter()
                .all(|p| !p.kept && p.placed_ms == T0 && p.pulls == 0)
        );

        // Pulls: answered to the end, not answered, and what was new.
        let noon = T0 + 12 * HOUR;
        all_prove_themselves(&db, &c, noon);
        db.note_pull(&c, &bob, false, noon).unwrap();
        let of_bob = place(&db, &c, bob).unwrap();
        assert_eq!(
            (of_bob.pulls, of_bob.answers, of_bob.useful_ms),
            (4, 3, Some(noon))
        );
        // A node that isn't a peer leaves nothing.
        db.note_pull(&c, &node(1), true, noon).unwrap();
        assert_eq!(db.places(&c).unwrap().len(), 64);

        // Everybody is within their day: a lead a referral brought isn't
        // tried, and the owner's contact is.
        let (lead, contact) = (node(1), node(2));
        assert_eq!(
            db.add_referral(&c, &lead, &bob, noon).unwrap(),
            Referral::Taken
        );
        assert!(!db.open_place_free(&c, noon).unwrap());
        db.add_contact(&c, &contact, noon).unwrap();
        assert_eq!(db.potential_contacts(&c).unwrap(), [contact]);
        db.note_served(&c, &contact, noon).unwrap();
        let now = db.places(&c).unwrap();
        assert_eq!(now.len(), 64);
        assert!(now.iter().any(|p| p.peer == contact && p.placed_ms == noon));
        // With the switch off a lead is always tried, as before.
        db.set_kept_places(false);
        assert!(db.open_place_free(&c, noon).unwrap());
        db.set_kept_places(true);
        // One pull unanswered, or two, costs a peer nothing. After the
        // third in a row it has stopped answering, and would make room.
        // One answer and it hasn't.
        let flaky = node(163);
        for missed in 1..=3 {
            db.note_pull(&c, &flaky, false, noon).unwrap();
            assert_eq!(db.open_place_free(&c, noon).unwrap(), missed == 3);
        }
        db.note_pull(&c, &flaky, true, noon).unwrap();
        assert!(!db.open_place_free(&c, noon).unwrap());

        // A day on: 48 are kept, by the draw.
        let next = T0 + DAY_MS;
        let mut dice = Dice(1);
        let settled = db.places_round(&c, next, &mut |n| dice.pick(n)).unwrap();
        assert_eq!(settled.kept.len(), 48);
        let now = db.places(&c).unwrap();
        assert_eq!(now.iter().filter(|p| p.kept).count(), 48);
        assert!(now.iter().filter(|p| p.kept).all(|p| p.placed_ms == next));
        assert!(!place(&db, &c, contact).unwrap().kept, "its day isn't over");
        // The same again changes nothing.
        let again = db.places_round(&c, next, &mut |n| dice.pick(n)).unwrap();
        assert_eq!(again, Settled::default());

        // Now the lead is tried, and takes an open place.
        assert!(db.open_place_free(&c, next).unwrap());
        let kept_before: BTreeSet<EndpointId> =
            now.iter().filter(|p| p.kept).map(|p| p.peer).collect();
        db.note_served(&c, &lead, next).unwrap();
        let now = db.places(&c).unwrap();
        assert_eq!(now.len(), 64);
        assert!(now.iter().any(|p| p.peer == lead && !p.kept));
        let kept_now: BTreeSet<EndpointId> =
            now.iter().filter(|p| p.kept).map(|p| p.peer).collect();
        assert_eq!(kept_now, kept_before);

        // A kept peer that isn't carrying the community holds no kept
        // place, its answers count for nothing, and it makes room first.
        let mut kept_peers = kept_now.into_iter();
        let (left, bad) = (kept_peers.next().unwrap(), kept_peers.next().unwrap());
        db.note_not_carrying(&c, &left, next).unwrap();
        let of_left = place(&db, &c, left).unwrap();
        assert!(!of_left.kept);
        db.note_pull(&c, &left, true, next).unwrap();
        assert_eq!(place(&db, &c, left).unwrap().pulls, of_left.pulls);
        // One that sent bad data gives its kept place up at once, and is
        // next to make room.
        db.bad_partner(&c, &bad, &bad, next).unwrap();
        let of_bad = place(&db, &c, bad).unwrap();
        assert!(!of_bad.kept && of_bad.useful_ms.is_none() && of_bad.answers == 0);
        for (n, gone) in [(3, left), (4, bad)] {
            assert_eq!(
                db.add_referral(&c, &node(n), &carol, next).unwrap(),
                Referral::Taken
            );
            db.note_served(&c, &node(n), next).unwrap();
            assert!(place(&db, &c, gone).is_none());
            assert_eq!(db.places(&c).unwrap().len(), 64);
        }

        // Referrals: 8 names, 4 of them from open places.
        let names = db.referrals_for(&c, &dave, next).unwrap();
        let named_kept = names
            .iter()
            .filter(|p| place(&db, &c, **p).unwrap().kept)
            .count();
        assert!(names.len() >= 7 && named_kept <= 4, "{names:?}");
        assert_eq!(names.len() - named_kept, 4);
        assert_eq!(db.referrals_for(&c, &dave, next + HOUR).unwrap(), names);
    }

    /// The 8 names of a day's referrals: up to 4 from open places, and the
    /// rest from kept ones. A short kind is made up from the other, and a
    /// list with no kept place names its first 8 as before.
    #[test]
    fn referrals_name_up_to_4_peers_from_open_places() {
        let ranked =
            |kept: &[bool]| -> Vec<(usize, bool)> { kept.iter().copied().enumerate().collect() };
        // Kept and open, turn about.
        let mixed: Vec<bool> = (0..64).map(|n| n % 4 != 0).collect();
        let names = named(&ranked(&mixed), 8);
        assert_eq!(names, [0, 1, 2, 3, 4, 5, 8, 12]);
        // None kept: the first 8.
        assert_eq!(named(&ranked(&[false; 64]), 8), [0, 1, 2, 3, 4, 5, 6, 7]);
        // 2 kept: 6 from open places. 2 open: 6 from kept ones.
        let two_kept: Vec<bool> = (0..20).map(|n| n < 2).collect();
        assert_eq!(named(&ranked(&two_kept), 8), [0, 1, 2, 3, 4, 5, 6, 7]);
        let two_open: Vec<bool> = (0..20).map(|n| n >= 2).collect();
        assert_eq!(named(&ranked(&two_open), 8), [0, 1, 2, 3, 4, 5, 6, 7]);
        let late_open: Vec<bool> = (0..20).map(|n| n < 18).collect();
        assert_eq!(named(&ranked(&late_open), 8), [0, 1, 2, 3, 4, 5, 18, 19]);
        // Fewer than 8 on the list: all of them.
        assert_eq!(named(&ranked(&[true, false, true]), 8), [0, 1, 2]);
    }

    /// Correction C: the 32 places for leads are full of referrals. A
    /// subscriber that introduces itself takes the place of the newest
    /// referral still waiting, within the day's 8. It never takes the
    /// place of another introduction or of the owner's contact. With kept
    /// places off it's turned away, as before.
    #[test]
    fn an_introduction_takes_the_place_of_the_newest_waiting_referral() {
        let (_dir, db) = open();
        let c = subscribed(&db);
        let referrers: Vec<EndpointId> = (100..104).map(node).collect();
        for r in &referrers {
            db.add_contact(&c, r, T0).unwrap();
            db.note_served(&c, r, T0).unwrap();
        }
        for n in 0..MAX_POTENTIAL as u32 {
            let from = &referrers[(n / 8) as usize];
            let taken = db.add_referral(&c, &node(200 + n), from, T0 + i64::from(n));
            assert_eq!(taken.unwrap(), Referral::Taken);
        }
        let leads = |db: &Db| db.potential_peers(&c).unwrap();
        assert_eq!(leads(&db).len() as i64, MAX_POTENTIAL);

        db.set_kept_places(false);
        assert_eq!(
            db.add_introduction(&c, &node(1), T0 + HOUR).unwrap(),
            Referral::Full
        );
        db.set_kept_places(true);
        for n in 0..8 {
            let newest = node(200 + MAX_POTENTIAL as u32 - 1 - n);
            assert!(leads(&db).contains(&newest));
            let taken = db.add_introduction(&c, &node(1 + n), T0 + HOUR).unwrap();
            assert_eq!(taken, Referral::Taken);
            assert!(!leads(&db).contains(&newest), "the newest referral went");
            assert_eq!(leads(&db).len() as i64, MAX_POTENTIAL);
        }
        // The day's 8 are taken.
        assert_eq!(
            db.add_introduction(&c, &node(50), T0 + HOUR).unwrap(),
            Referral::TooMany
        );
        // They're tried first, as any introduction.
        assert_eq!(db.potential_first(&c).unwrap().len(), 8);

        // The next day the places hold 24 referrals and 8 introductions.
        // 8 more take referrals' places; then only 16 referrals are left,
        // and so on until none is: an introduction makes no room among
        // introductions.
        let mut day = 1;
        while leads(&db).len() > db.potential_first(&c).unwrap().len() {
            for n in 0..8 {
                let who = node(1_000 + day * 10 + n);
                let taken = db.add_introduction(&c, &who, T0 + i64::from(day) * DAY_MS);
                assert_eq!(taken.unwrap(), Referral::Taken);
            }
            day += 1;
        }
        assert_eq!(day, 4);
        assert_eq!(
            db.add_introduction(&c, &node(9_999), T0 + 4 * DAY_MS)
                .unwrap(),
            Referral::Full
        );
    }

    /// A pause doesn't count against the places: the day in an open place,
    /// the 3 days a kept peer may go unanswered and the 7 it may send
    /// nothing new all run on from the resume.
    #[test]
    fn a_pause_doesnt_count_against_a_place() {
        let (_dir, db) = open();
        let c = subscribed(&db);
        peers(&db, &c, T0);
        all_prove_themselves(&db, &c, T0 + HOUR);
        let mut dice = Dice(1);
        let next = T0 + DAY_MS;
        db.places_round(&c, next, &mut |n| dice.pick(n)).unwrap();
        let before = db.places(&c).unwrap();

        let (active, paused) = (SubscriptionState::Active, SubscriptionState::Paused);
        let away = 10 * DAY_MS;
        assert!(db.move_subscription(&c, active, paused, next).unwrap());
        assert!(
            db.move_subscription(&c, paused, active, next + away)
                .unwrap()
        );
        let after = db.places(&c).unwrap();
        for (was, is) in before.iter().zip(&after) {
            assert_eq!(is.kept, was.kept);
            assert_eq!(is.placed_ms, was.placed_ms + away);
            assert_eq!(is.useful_ms, was.useful_ms.map(|at| at + away));
        }
        // Nobody answered for 10 days, and nobody gives up a kept place.
        let settled = db
            .places_round(&c, next + away + HOUR, &mut |n| dice.pick(n))
            .unwrap();
        assert!(settled.gave_up.is_empty(), "{settled:?}");
    }

    /// 40 days of leads that serve the founding record, pulls answered
    /// with nothing new, introductions, referrals and places kept and
    /// given up credit no work: no partner, no day of work, nothing for
    /// vouching. And unsubscribing leaves nothing of the places.
    #[test]
    fn forty_days_of_places_credit_nothing() {
        let (_dir, db) = open();
        let c = subscribed(&db);
        peers(&db, &c, T0);
        let mut dice = Dice(9);
        let mut changes = 0;
        for d in 0..40 {
            let now = T0 + d * DAY_MS + HOUR;
            for p in db.places(&c).unwrap() {
                for _ in 0..4 {
                    db.note_pull(&c, &p.peer, true, now).unwrap();
                }
                // The daily check of the founding record.
                db.note_served(&c, &p.peer, now).unwrap();
            }
            let settled = db.places_round(&c, now, &mut |n| dice.pick(n)).unwrap();
            changes += settled.gave_up.len();
            for n in 0..8 {
                let who = node(10_000 + d as u32 * 10 + n);
                assert_eq!(db.add_introduction(&c, &who, now).unwrap(), Referral::Taken);
                if db.open_place_free(&c, now).unwrap() {
                    db.note_served(&c, &who, now).unwrap();
                }
            }
            let asker = db.places(&c).unwrap()[0].peer;
            db.referrals_for(&c, &asker, now).unwrap();
        }
        assert!(changes >= 60, "{changes} kept places changed hands");
        assert_eq!(db.places(&c).unwrap().iter().filter(|p| p.kept).count(), 48);
        assert!(db.partners(&c, T0 + 40 * DAY_MS).unwrap().is_empty());
        assert!(db.worked_with(&c, T0 + 40 * DAY_MS).unwrap().is_empty());
        let rows = db.community_table_rows().unwrap();
        let credited: u64 = rows
            .iter()
            .filter(|(table, _)| table.starts_with("community_work"))
            .map(|(_, n)| n)
            .sum();
        assert_eq!(credited, 0);
        let partner_days: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM partner_days", [], |r| r.get(0))
            .unwrap();
        assert_eq!(partner_days, 0);

        db.end_subscription(&c).unwrap();
        let left: u64 = db
            .community_table_rows()
            .unwrap()
            .into_iter()
            .filter(|(table, _)| table == "community_peers" || table == "community_places")
            .map(|(_, n)| n)
            .sum();
        assert_eq!(left, 0);
    }

    /// What is kept of a peer's quality is counts, sums of times and two
    /// day numbers: no address, relay, network or region, nor anything one
    /// could be worked out from. It's kept beside the peer and goes with
    /// it, and what the node tells of a peer's place leaves it out.
    #[test]
    fn quality_figures_hold_no_address_and_go_with_the_peer() {
        let (_dir, db) = open();
        let c = subscribed(&db);
        let bob = node(100);
        db.add_contact(&c, &bob, T0).unwrap();
        // Nothing is measured of a lead.
        db.note_quality(&c, &bob, &[Measure::Connected(80.0)], T0)
            .unwrap();
        db.note_served(&c, &bob, T0).unwrap();
        let measured = [
            Measure::Connected(80.0),
            Measure::Begun,
            Measure::FirstByte(120.0),
            Measure::Done {
                bytes: 2 * 1024 * 1024,
                ms: 500.0,
            },
        ];
        db.note_quality(&c, &bob, &measured, T0).unwrap();
        db.note_quality(&c, &bob, &measured[..1], T0 + DAY_MS)
            .unwrap();
        let kept: String = db
            .conn()
            .query_row(
                "SELECT quality FROM community_peers WHERE peer = ?1",
                params![bob.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        let value: serde_json::Value = serde_json::from_str(&kept).unwrap();
        let fields = value.as_object().unwrap();
        let names: BTreeSet<&str> = fields.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            BTreeSet::from([
                "begun",
                "done",
                "connects",
                "connect_ms",
                "connect_sq",
                "firsts",
                "first_ms",
                "first_sq",
                "rates",
                "rate_sum",
                "first_day",
                "last_day",
            ])
        );
        assert!(fields.values().all(serde_json::Value::is_number));
        let quality: Quality = serde_json::from_str(&kept).unwrap();
        assert_eq!(
            (quality.connects, quality.begun, quality.done, quality.rates),
            (2, 1, 1, 1)
        );
        assert_eq!(quality.last_day - quality.first_day, 1);
        // What the node tells of the place says nothing of it.
        let told = format!("{:?}", db.places(&c).unwrap());
        assert!(!told.contains("connect") && !told.contains("quality"));
        // It goes with the peer.
        db.conn()
            .execute(
                "DELETE FROM community_peers WHERE peer = ?1",
                params![bob.to_string()],
            )
            .unwrap();
        db.add_contact(&c, &bob, T0 + 2 * DAY_MS).unwrap();
        db.note_served(&c, &bob, T0 + 2 * DAY_MS).unwrap();
        let kept: Option<String> = db
            .conn()
            .query_row(
                "SELECT quality FROM community_peers WHERE peer = ?1",
                params![bob.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, None);
    }
}
