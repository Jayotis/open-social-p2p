//! What a node knows of the files it lacks, as `osp-sim`'s late-files
//! follow reads it, and whether each peer was reached lately. Nothing a
//! node does reads either: both are kept from the copy-counting design
//! tried first (ADR 0051), removed after stage 4.6, so the simulator's
//! reports read as they did.
//!
//! **The four states.** For each file it lacks, the node counts the copies
//! confirmed in the last 7 days whose peers aren't out of reach lately,
//! the fresh claims of peers not confirmed, and the peers heard from, yes
//! or no, in the last 2 hours (`db::community_lacked::Known`). Confirmed
//! at `TARGET`: *enough*. Confirmed and claimed together at it: *to
//! investigate*. Short, with at least 8 peers heard from, or every ready
//! peer if fewer: *to copy*. Otherwise *unknown*.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};

use crate::{
    db::community_lacked::{FileState, Known},
    node::Core,
};

/// Peers heard from before few claims mean a file is to copy: this many,
/// or every ready peer if fewer.
const HEARD_FROM: usize = 8;
/// The copies elsewhere the copy-counting design aimed for: what a file's
/// state is told by.
const TARGET: usize = 3;

/// A file the node lacks, as `osp-sim` reads it at one moment without
/// moving anything on: what the node knows of it, and its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LackedSeen {
    pub blob: BlobHash,
    /// Copies confirmed elsewhere, less peers out of reach lately; fresh
    /// claims of peers not confirmed.
    pub confirmed: usize,
    pub claimed: usize,
    /// A known holder is ready, or the file is on disk already.
    pub holder: bool,
    pub state: FileState,
    /// Never set since copy counting went: the deferral clocks that set
    /// them are gone. Kept so `osp-sim`'s late-files follow reads as
    /// before.
    pub eligible: bool,
    pub aged: bool,
}

/// The state of `k` with `target` copies aimed for and `ready` peers ready.
pub(crate) fn state_of(k: &Known, target: usize, ready: usize) -> FileState {
    if k.confirmed >= target {
        FileState::Enough
    } else if k.confirmed + k.claimed >= target {
        FileState::Investigate
    } else if ready > 0 && k.heard >= ready.min(HEARD_FROM) {
        FileState::Copy
    } else {
        FileState::Unknown
    }
}

impl Core {
    /// Notes whether `peer` answered something for `community`, busy or not
    /// (`reached`), or couldn't be reached. Only `lacked_seen` reads it.
    pub(crate) fn note_reach(&self, community: &CommunityId, peer: &EndpointId, reached: bool) {
        let noted = if reached {
            self.db.note_reached(community, peer)
        } else {
            self.db.note_unreached(community, peer, crate::db::now_ms())
        };
        if let Err(e) = noted {
            tracing::debug!("noting whether {} was reached: {e:#}", peer.fmt_short());
        }
    }

    /// Every file `community` lacks at `now` and what the node knows of
    /// each, read without changing anything: for `osp-sim`.
    pub(crate) fn lacked_seen(&self, community: &CommunityId, now: i64) -> Result<Vec<LackedSeen>> {
        let (ready, known) = self.db.lacked_files(community, now)?;
        Ok(known
            .into_iter()
            .map(|k| LackedSeen {
                blob: k.blob,
                confirmed: k.confirmed,
                claimed: k.claimed,
                holder: k.holder || k.stored,
                state: state_of(&k, TARGET, ready),
                eligible: false,
                aged: false,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(confirmed: usize, claimed: usize, heard: usize) -> Known {
        Known {
            blob: BlobHash::from_bytes([1; 32]),
            size: 10,
            confirmed,
            claimed,
            heard,
            holder: true,
            stored: false,
            posted_ms: Some(0),
        }
    }

    /// The four states: not knowing is never taken for scarce.
    #[test]
    fn the_four_states() {
        use FileState::*;
        let s = |c, cl, h, ready| state_of(&known(c, cl, h), 3, ready);
        assert_eq!(s(3, 0, 0, 20), Enough);
        assert_eq!(s(1, 2, 3, 20), Investigate);
        assert_eq!(s(0, 1, 8, 20), Copy);
        assert_eq!(s(0, 1, 7, 20), Unknown);
        // Fewer than 8 ready: every one of them.
        assert_eq!(s(0, 0, 3, 3), Copy);
        assert_eq!(s(0, 0, 2, 3), Unknown);
        // None ready: nothing to tell by.
        assert_eq!(s(0, 0, 0, 0), Unknown);
    }
}
