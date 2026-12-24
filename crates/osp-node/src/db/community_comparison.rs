//! What `osp-sim`'s comparison of ADR 0047's amendment of 2026-12-21 reads
//! of a node: each peer on a community's list as the rules see it, and the
//! numbers the build runs with. Only in a build with the `sim` feature.
//! Nothing here writes, and no rule reads anything from it.
//!
//! `Node::community_places` tells of a place without a quality figure, and
//! stays so. A measured run has to show that the slow lines of its world
//! were found slow by somebody, or the requirement for slower nodes wasn't
//! tested. So this says of each peer whether the list's own rule finds it
//! slow or unfinished: the finding, and never a figure.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::community::CommunityId;
use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::{
    Db, community_leads, community_overlooked as overlooked, community_peers,
    community_places as places,
};
use crate::db::carriers::DAY_MS;

const HOUR_MS: i64 = 60 * 60 * 1000;

/// One reachable peer of a community, as the node's rules see it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerSeen {
    pub peer: EndpointId,
    /// It carries the community: no recheck is due of it.
    pub carrying: bool,
    /// The node can pull from it: it carries the community and answered
    /// the last pull made of it (`community_leads`' count of usable peers).
    pub usable: bool,
    /// It holds a kept place, and not an open one. With
    /// `SimSettings::kept_places` off no place is kept.
    pub kept: bool,
    /// Since when it has had its place, in Unix milliseconds.
    pub placed_ms: i64,
    /// Pulls tried of it since then, and those it answered to the end.
    pub pulls: i64,
    pub answers: i64,
    /// When it last sent something asked for, lacked and checked.
    pub useful_ms: Option<i64>,
    /// What its signs say: it counts this node, it's confirmed not to, or
    /// none if the node can't tell. With `SimSettings::reintroduce` off no
    /// sign is noted, and every peer reads as none.
    pub counts: Option<bool>,
    /// The list's rule finds it slow, or finds that it leaves transfers
    /// unfinished (`community_places::slow`, `Quality::unfinished`).
    pub slow: bool,
    pub unfinished: bool,
}

/// The numbers of the amendment of 2026-12-21 and its corrections, as this
/// build has them, with the two switches as the node was started. Every
/// one is an experimental starting value. Times are in hours.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ComparisonNumbers {
    /// `SimSettings::kept_places` and `SimSettings::reintroduce`.
    pub kept_places: bool,
    pub reintroduce: bool,
    /// Reachable peers a community, and of them kept places at most.
    pub list_places: i64,
    pub kept_places_most: usize,
    /// How long an open place lasts, and unanswered pulls in a row that
    /// end it sooner.
    pub open_for_h: i64,
    pub silent_pulls: i64,
    /// To have proved itself a peer answered this many pulls, and 3 in 4
    /// of those tried.
    pub proven_answers: i64,
    /// Kept places that change hands a UTC day, and how long a peer is
    /// kept before it can be drawn.
    pub changes_a_day: i64,
    pub drawn_after_h: i64,
    /// How long a kept peer may go without answering, and without sending
    /// anything new while others do.
    pub silent_after_h: i64,
    pub nothing_new_for_h: i64,
    /// Of a day's 8 referrals, those from open places.
    pub referrals_from_open: usize,
    /// Quality: measurements a finding needs, how many times worse than
    /// the middle is slow, peers a figure needs for a middle, and the
    /// smallest transfer whose speed is measured, in bytes.
    pub enough_measures: u32,
    pub slow_by: f64,
    pub middle_of: usize,
    pub rate_from_bytes: u64,
    /// How long a clear sign holds, and the least time between two empty
    /// answers that confirm.
    pub sign_for_h: i64,
    pub empty_apart_h: i64,
    /// Peers that count a node at which it's never overlooked, the fewest
    /// clear signs to judge on, and the fewest peers.
    pub well_counted: usize,
    pub fewest_signs: usize,
    pub fewest_peers: usize,
    /// Peers told in a turn, the waits after each turn, and the most
    /// introductions a community a UTC day and on the node.
    pub told_a_turn: usize,
    pub waits_h: Vec<i64>,
    pub most_a_day: i64,
    pub most_a_day_on_node: i64,
    /// Strangers taken a community a UTC day, the last of them kept for
    /// nodes with no place on the list in `let_go_for_h`, and how many
    /// such nodes are remembered.
    pub strangers_a_day: i64,
    pub kept_for_new: i64,
    pub let_go_for_h: i64,
    pub let_go_kept: i64,
    /// Usable peers at which a node isn't short of leads.
    pub enough_peers: i64,
}

impl Db {
    /// `community`'s reachable peers at `now`, each as the rules see it.
    pub(crate) fn peers_seen(&self, community: &CommunityId, now: i64) -> Result<Vec<PeerSeen>> {
        let conn = self.conn();
        let c = community.to_string();
        let list = places::load(&conn, &c)?;
        let slow = places::slow(&list);
        let mut stmt = conn.prepare_cached(
            "SELECT p.peer, p.failed_ms IS NULL,
                    CASE WHEN s.sign_ms > ?2 THEN s.counts END
             FROM community_peers p
             LEFT JOIN community_counted s ON s.community = p.community AND s.peer = p.peer
             WHERE p.community = ?1 AND p.kind = 'reachable' ORDER BY p.peer",
        )?;
        let rows = stmt
            .query_map(params![c, now - overlooked::SIGN_FOR_MS], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        // Both readings are of one moment and in one order.
        anyhow::ensure!(
            rows.len() == list.len(),
            "the list changed between two readings"
        );
        list.iter()
            .zip(slow)
            .zip(rows)
            .map(|((h, slow), (peer, answered, counts))| {
                anyhow::ensure!(peer == h.peer, "the list changed between two readings");
                Ok(PeerSeen {
                    peer: h.peer.parse()?,
                    carrying: h.carrying,
                    usable: h.carrying && answered,
                    kept: h.kept,
                    placed_ms: h.placed,
                    pulls: h.pulls,
                    answers: h.answers,
                    useful_ms: h.useful,
                    // A peer that isn't carrying is left out on both sides.
                    counts: counts.filter(|_| h.carrying).map(|c| c == 1),
                    slow,
                    unfinished: h.quality.unfinished(),
                })
            })
            .collect()
    }

    /// The amendment's numbers as this build has them, and the two
    /// switches as this node was started.
    pub(crate) fn comparison_numbers(&self) -> ComparisonNumbers {
        ComparisonNumbers {
            kept_places: self.kept_places(),
            reintroduce: self.reintroduce(),
            list_places: community_peers::MAX_REACHABLE,
            kept_places_most: places::KEPT_PLACES,
            open_for_h: places::OPEN_FOR_MS / HOUR_MS,
            silent_pulls: places::SILENT_PULLS,
            proven_answers: places::PROVEN_ANSWERS,
            changes_a_day: places::CHANGES_A_DAY,
            drawn_after_h: places::DRAWN_AFTER_MS / HOUR_MS,
            silent_after_h: places::SILENT_AFTER_MS / HOUR_MS,
            nothing_new_for_h: places::NOTHING_NEW_FOR_MS / HOUR_MS,
            referrals_from_open: places::REFERRALS_FROM_OPEN,
            enough_measures: places::ENOUGH_MEASURES,
            slow_by: places::SLOW_BY,
            middle_of: places::MIDDLE_OF,
            rate_from_bytes: places::RATE_FROM_BYTES,
            sign_for_h: overlooked::SIGN_FOR_MS / HOUR_MS,
            empty_apart_h: overlooked::EMPTY_APART_MS / HOUR_MS,
            well_counted: overlooked::WELL_COUNTED,
            fewest_signs: overlooked::FEWEST_SIGNS,
            fewest_peers: overlooked::FEWEST_PEERS,
            told_a_turn: overlooked::TOLD_A_TURN,
            waits_h: overlooked::WAITS_MS.iter().map(|ms| ms / HOUR_MS).collect(),
            most_a_day: overlooked::MOST_A_DAY,
            most_a_day_on_node: overlooked::MOST_A_DAY_ON_NODE,
            strangers_a_day: community_peers::MAX_INTRODUCED_A_DAY,
            kept_for_new: overlooked::KEPT_FOR_NEW,
            let_go_for_h: overlooked::LET_GO_FOR_MS / HOUR_MS,
            let_go_kept: overlooked::LET_GO_KEPT,
            enough_peers: community_leads::ENOUGH_PEERS,
        }
    }
}

// A day is 24 of the hours the numbers are told in.
const _: () = assert!(DAY_MS == 24 * HOUR_MS);

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers told are the amendment's starting values, as approved
    /// on 2026-12-21: a change to one is a change to what a measured run
    /// compares, and has to be made on purpose.
    #[test]
    fn the_numbers_are_the_amendments_starting_values() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("node.db")).unwrap();
        let n = db.comparison_numbers();
        assert!(n.kept_places && n.reintroduce, "on, as built");
        assert_eq!((n.list_places, n.kept_places_most), (64, 48));
        assert_eq!((n.open_for_h, n.silent_pulls, n.proven_answers), (24, 3, 3));
        assert_eq!((n.changes_a_day, n.drawn_after_h), (2, 96));
        assert_eq!((n.silent_after_h, n.nothing_new_for_h), (72, 168));
        assert_eq!(n.referrals_from_open, 4);
        assert_eq!((n.enough_measures, n.slow_by, n.middle_of), (20, 4.0, 5));
        assert_eq!(n.rate_from_bytes, 1 << 20);
        assert_eq!((n.sign_for_h, n.empty_apart_h), (72, 4));
        assert_eq!((n.well_counted, n.fewest_signs, n.fewest_peers), (8, 3, 4));
        assert_eq!(n.told_a_turn, 4);
        assert_eq!(n.waits_h, [1, 2, 4, 8, 12]);
        assert_eq!((n.most_a_day, n.most_a_day_on_node), (12, 64));
        assert_eq!((n.strangers_a_day, n.kept_for_new), (8, 4));
        assert_eq!((n.let_go_for_h, n.let_go_kept), (168, 256));
        assert_eq!(n.enough_peers, 4);
        db.set_kept_places(false);
        db.set_reintroduce(false);
        let off = db.comparison_numbers();
        assert!(!off.kept_places && !off.reintroduce);
    }
}
