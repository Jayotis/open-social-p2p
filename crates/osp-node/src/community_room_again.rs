//! When there's room for newcomers' talk again, peers' lists are read
//! again, one at a time (ADR 0049, 6.0f, amended 2026-12-30).
//!
//! While newcomers' talk is under pressure on a node it passes by, in each
//! peer's list, what its store would refuse (`db::community_level`), and
//! its cursor in that list moves on past it. It has moved past what was
//! fetched and refused as well, and past what was held and went. Nothing
//! is kept about any of it. So once there's room, the lists have to offer
//! it again, and the node reads them again from their start: what its
//! store would take now is fetched, once, and what it wouldn't is passed
//! by again.
//!
//! **One list a round.** What a node lacks may be on any of its peers', or
//! on one alone, and a peer may hold none of it or say what isn't so. So a
//! turn goes round all of them ([`Turn`]): in the order of their IDs, each
//! once, from the one after the peer last read again. After a start that's
//! a place of the node's own, so restarts don't always ask the same one
//! first. A peer that can't be reached now has its list read from the
//! start whenever it's next pulled, and the turn goes on.
//!
//! **It ends by itself.** A list is read again only while there's room,
//! and what makes a turn due is counted only while there's none, by one
//! measure (`DiscussionRoom::room_again`, `db::community_level`'s
//! `note_newcomers_short`). So a turn in which nothing came up short ends once every
//! peer was read again; one in which something did, because the room
//! filled up, begins anew from where it got to when there's room again.
//! Between the two the turn waits: the peers it hasn't come to may be the
//! only ones to hold a reply.
//!
//! When the horizon of members' talk goes back, every list starts over
//! anyway, and no turn is due.
//!
//! All of it is in memory. A node that starts with its newcomers' part
//! full assumes that something came up short.

use std::collections::HashSet;

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::community::CommunityId;
use tracing::debug;

use crate::{
    db::community_discussion::{DiscussionRoom, tenth},
    node::Core,
};

/// Where a node is in reading its peers' lists of one community again.
#[derive(Debug, Default)]
pub(crate) struct Turn {
    /// The community was short of room for newcomers' talk since the last
    /// turn ended.
    due: bool,
    /// How often it had been when last looked at (`Db::newcomers_short`).
    short: i64,
    /// The peer last read again; none since the node started.
    last: Option<EndpointId>,
    /// The peers read again in this turn.
    read: HashSet<EndpointId>,
}

impl Turn {
    /// The community has been short of room `short` times since the node
    /// started: if that's more than when last looked at, every peer is due.
    fn look(&mut self, short: i64) {
        if self.short != short {
            self.short = short;
            self.due = true;
            self.read.clear();
        }
    }

    /// Nothing is due: every list was read again, or starts over.
    fn over(&mut self) {
        self.due = false;
        self.read.clear();
    }

    /// The next of `peers` to read again, in the order of their IDs, going
    /// round from the one last read or from the place `from`. None ends
    /// the turn: each was read again and nothing came up short since.
    fn next(&mut self, peers: &[EndpointId], from: &[u8; 32]) -> Option<EndpointId> {
        let after = self.last.map_or(*from, |peer| *peer.as_bytes());
        let next = peers
            .iter()
            .filter(|peer| !self.read.contains(*peer))
            .min_by_key(|peer| (*peer.as_bytes() <= after, *peer.as_bytes()))
            .copied();
        match next {
            Some(peer) => {
                self.last = Some(peer);
                self.read.insert(peer);
            }
            None => self.over(),
        }
        next
    }
}

/// The room of a community whose newcomers hold their tenth of it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FullOf {
    pub room: DiscussionRoom,
    /// Nothing is free there either, not even for the smallest reply.
    pub pressed: bool,
}

impl Core {
    /// The room `community`'s discussion has on this node now, if the
    /// community was given any.
    fn talk_room(&self, community: &CommunityId) -> Option<DiscussionRoom> {
        self.community_room
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .talk_room(community)
    }

    /// The room `community`'s discussion has on this node, if newcomers
    /// hold their tenth of it there: then a list's entry is held against
    /// what the store would do with it. None if they don't, or the
    /// community hasn't been given room.
    pub(crate) fn newcomers_full_in(&self, community: &CommunityId) -> Result<Option<FullOf>> {
        let Some(room) = self.talk_room(community) else {
            return Ok(None);
        };
        let full = self.db.newcomers_full(community, &room)?;
        Ok(full.map(|pressed| FullOf { room, pressed }))
    }

    /// Newcomers' replies in a list of `community` weren't stored for want
    /// of room and of what they lack: they're offered again once there is
    /// ([`crate::db::Db::newcomers_left_out`]).
    pub(crate) fn newcomers_left_out(&self, community: &CommunityId) -> Result<()> {
        match self.talk_room(community) {
            Some(room) => self.db.newcomers_left_out(community, &room),
            None => Ok(()),
        }
    }

    /// The horizon of `community`'s discussion went back and this node's
    /// cursors with it: what came up short is offered again with the rest.
    pub(crate) fn lists_start_over(&self, community: &CommunityId) -> Result<()> {
        let short = self.db.newcomers_short(community)?;
        let mut turns = self
            .community_room
            .turns
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let turn = turns.entry(*community).or_default();
        turn.look(short);
        turn.over();
        Ok(())
    }

    /// If there was no room for some of newcomers' talk of `community` and
    /// there's room again, puts this node's cursor in one peer's list back
    /// to its start, and returns that peer: it's read again when it's next
    /// pulled. Called once a round.
    pub(crate) fn read_again_for_room(
        &self,
        community: &CommunityId,
    ) -> Result<Option<EndpointId>> {
        let Some(room) = self.talk_room(community) else {
            return Ok(None);
        };
        let newcomers = self.db.discussion_bytes(community)?.newcomers_hold();
        let short = self.db.newcomers_short(community)?;
        let peer = {
            let mut turns = self
                .community_room
                .turns
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            // The first look since the node started: what came up short
            // before isn't known, and with their part full something did.
            let turn = turns.entry(*community).or_insert_with(|| Turn {
                due: newcomers >= tenth(room.half),
                ..Turn::default()
            });
            turn.look(short);
            if !turn.due || !room.room_again(newcomers) {
                return Ok(None);
            }
            let from = blake3::keyed_hash(&self.db.level_salt()?, community.as_bytes());
            turn.next(&self.db.carrying_peers(community)?, from.as_bytes())
        };
        let Some(peer) = peer else {
            return Ok(None);
        };
        self.db.discussion_list_again(community, &peer)?;
        debug!(
            community = %community.fmt_short(),
            peer = %peer.fmt_short(),
            "room for newcomers' talk again: this peer's list is read from its start"
        );
        #[cfg(feature = "sim")]
        self.db
            .standing_log()
            .push(|| crate::standing_events::StandingEvent::ListAgain {
                community: *community,
                peer,
                at_ms: crate::db::now_ms(),
            });
        Ok(Some(peer))
    }
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::*;
    use crate::db::community_level::{SMALLEST_DECLARATION, SMALLEST_REPLY};

    const MB: u64 = 1024 * 1024;

    fn room(all: u64, free: u64) -> DiscussionRoom {
        DiscussionRoom {
            half: all / 2,
            free,
            all,
            ..DiscussionRoom::default()
        }
    }

    /// The figures of the design's table: a community with 1, 64 or 400
    /// MiB of room, half of it discussion's. And a room so small that a
    /// tenth is less than any reply.
    #[test]
    fn there_is_room_again_at_a_tenth_and_not_at_what_one_reply_leaves() {
        for (all, sure, free_at, inside_at) in [
            (MB, 52_428, 104_857, 47_186),
            (64 * MB, 3_355_443, 6_710_886, 3_019_899),
            (400 * MB, 20_971_520, 41_943_040, 18_874_368),
        ] {
            assert_eq!(tenth(all / 2), sure);
            assert!(room(all, free_at).room_again(sure));
            assert!(!room(all, free_at - 1).room_again(sure));
            assert!(room(all, 0).room_again(inside_at));
            assert!(!room(all, 0).room_again(inside_at + 1));
        }
        let small = 6_000;
        assert!(!room(small, 2_047).room_again(300));
        assert!(room(small, 2_048).room_again(300));
        assert!(!room(small, 0).room_again(0));
    }

    /// Never both at once: what makes a turn due, and what lets a list be
    /// read again.
    #[test]
    fn under_pressure_there_is_never_room_again() {
        for all in [6_000, 100_000, MB, 64 * MB, 400 * MB] {
            let sure = tenth(all / 2);
            for free in [
                0,
                1,
                SMALLEST_REPLY - 1,
                SMALLEST_REPLY,
                2_047,
                2_048,
                tenth(all),
                all,
            ] {
                for newcomers in [0, sure / 2, sure - sure / 10, sure, 2 * sure] {
                    let room = room(all, free);
                    // A list's entry is passed by for want of room where not
                    // even the smallest reply fits, with the declaration it
                    // may bring.
                    let passes = room.newcomers_full(newcomers)
                        && room.free < SMALLEST_REPLY + SMALLEST_DECLARATION;
                    assert!(!room.newcomers_pressed(newcomers) || passes);
                    assert!(
                        !(passes && room.room_again(newcomers)),
                        "{room:?} {newcomers}"
                    );
                }
            }
        }
    }

    fn peers(n: u8) -> Vec<EndpointId> {
        let mut peers: Vec<EndpointId> = (1..=n)
            .map(|k| SecretKey::from_bytes(&[k; 32]).public())
            .collect();
        peers.sort_by_key(|p| *p.as_bytes());
        peers
    }

    /// A turn asks each peer once, in the order of their IDs from the
    /// place the node starts at, and ends. The next begins after the peer
    /// the last one ended with.
    #[test]
    fn a_turn_asks_each_peer_once_from_where_the_last_one_got_to() {
        let p = peers(4);
        let from = *p[1].as_bytes();
        let mut turn = Turn::default();
        turn.look(turn.short + 1);
        let asked: Vec<_> = std::iter::from_fn(|| turn.next(&p, &from)).collect();
        assert_eq!(asked, [p[2], p[3], p[0], p[1]]);
        assert!(!turn.due, "it's over");

        // Another place is another first peer, and past the last comes
        // the first.
        let mut turn = Turn::default();
        turn.look(turn.short + 1);
        assert_eq!(turn.next(&p, &[0xff; 32]), Some(p[0]));
        assert_eq!(turn.next(&p, &from), Some(p[1]));
        // Something is passed by: all of them again, from here on.
        turn.look(turn.short + 1);
        let asked: Vec<_> = std::iter::from_fn(|| turn.next(&p, &from)).collect();
        assert_eq!(asked, [p[2], p[3], p[0], p[1]]);
        assert!(!turn.due);
    }

    /// A peer that came or went while a turn is on: the turn takes the
    /// new one in its place, and doesn't wait for the other.
    #[test]
    fn a_turn_goes_by_the_peers_there_are() {
        let p = peers(5);
        let mut turn = Turn::default();
        turn.look(turn.short + 1);
        let some = [p[0], p[2], p[4]];
        assert_eq!(turn.next(&some, &[0; 32]), Some(p[0]));
        assert_eq!(turn.next(&p, &[0; 32]), Some(p[1]));
        let left = [p[0], p[1], p[3]];
        assert_eq!(turn.next(&left, &[0; 32]), Some(p[3]));
        assert_eq!(turn.next(&left, &[0; 32]), None);
        assert!(!turn.due);
        assert_eq!(Turn::default().next(&[], &[0; 32]), None);
    }
}
