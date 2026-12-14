//! What a node has sent for communities since it started, by kind: records
//! and their lists, `have` answers, authors' profiles, hosting
//! notifications and their answers, whole files and other parts of files,
//! and piece checks (ADR 0047 §4.6). In memory only; the measured run reads
//! it (`Node::community_traffic`) to tell whose upload a community leans on.
//! Answers and notifications are counted at their encoded size, files at
//! the payload sent. With them, what the node's fetches cost in
//! connections: those opened, and those it couldn't make.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use serde::{Deserialize, Serialize};

/// A copy of the counts at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityTraffic {
    /// `ids`, `get`, `peers` and founding answers: bytes, and the records
    /// sent in `get` answers.
    pub record_bytes: u64,
    pub records: u64,
    /// `have` answers: bytes, and answers.
    pub have_bytes: u64,
    pub haves: u64,
    /// Files served for a community: bytes, and transfers that sent a
    /// whole file.
    pub media_bytes: u64,
    pub whole_files: u64,
    /// Other files: a followed author's media, a reshare.
    pub other_media_bytes: u64,
    /// One-chunk requests, as piece checks make: bytes, and requests.
    pub check_bytes: u64,
    pub checks: u64,
    /// `profiles` answers (ADR 0047 item 5, part D): bytes.
    #[serde(default)]
    pub profile_bytes: u64,
    /// Hosting notifications sent, and `hosting` and `who_hosts` answers
    /// (part E): bytes.
    #[serde(default)]
    pub hosting_bytes: u64,
    /// Connections the node's downloads opened, whatever for, from its own
    /// endpoints or its viewing endpoints (a pool's connection kept from
    /// before isn't counted again), and attempts that couldn't connect: out
    /// of reach, out of time connecting, or turned away at once as busy.
    #[serde(default)]
    pub connects: u64,
    #[serde(default)]
    pub connects_failed: u64,
    /// The owner's files in their first spread (ADR 0047, amended
    /// 2026-12-13, item 4): strangers' requests taken, and those refused
    /// busy as past the hour's copies or as the file's share of the first
    /// spreads' places was in use.
    #[serde(default)]
    pub first_spread_taken: u64,
    #[serde(default)]
    pub first_spread_over_copies: u64,
    #[serde(default)]
    pub first_spread_over_share: u64,
    /// A holder's own first spread (item 5), a variant: strangers' requests
    /// taken in it, and those refused busy as past its copies.
    #[serde(default)]
    pub holder_spread_taken: u64,
    #[serde(default)]
    pub holder_spread_over_copies: u64,
}

impl CommunityTraffic {
    /// What was sent between `earlier` and this.
    pub fn since(&self, earlier: &Self) -> Self {
        Self {
            record_bytes: self.record_bytes.saturating_sub(earlier.record_bytes),
            records: self.records.saturating_sub(earlier.records),
            have_bytes: self.have_bytes.saturating_sub(earlier.have_bytes),
            haves: self.haves.saturating_sub(earlier.haves),
            media_bytes: self.media_bytes.saturating_sub(earlier.media_bytes),
            whole_files: self.whole_files.saturating_sub(earlier.whole_files),
            other_media_bytes: self
                .other_media_bytes
                .saturating_sub(earlier.other_media_bytes),
            check_bytes: self.check_bytes.saturating_sub(earlier.check_bytes),
            checks: self.checks.saturating_sub(earlier.checks),
            profile_bytes: self.profile_bytes.saturating_sub(earlier.profile_bytes),
            hosting_bytes: self.hosting_bytes.saturating_sub(earlier.hosting_bytes),
            connects: self.connects.saturating_sub(earlier.connects),
            connects_failed: self.connects_failed.saturating_sub(earlier.connects_failed),
            first_spread_taken: self
                .first_spread_taken
                .saturating_sub(earlier.first_spread_taken),
            first_spread_over_copies: self
                .first_spread_over_copies
                .saturating_sub(earlier.first_spread_over_copies),
            first_spread_over_share: self
                .first_spread_over_share
                .saturating_sub(earlier.first_spread_over_share),
            holder_spread_taken: self
                .holder_spread_taken
                .saturating_sub(earlier.holder_spread_taken),
            holder_spread_over_copies: self
                .holder_spread_over_copies
                .saturating_sub(earlier.holder_spread_over_copies),
        }
    }

    /// This and `other` together.
    pub fn plus(&self, other: &Self) -> Self {
        Self {
            record_bytes: self.record_bytes + other.record_bytes,
            records: self.records + other.records,
            have_bytes: self.have_bytes + other.have_bytes,
            haves: self.haves + other.haves,
            media_bytes: self.media_bytes + other.media_bytes,
            whole_files: self.whole_files + other.whole_files,
            other_media_bytes: self.other_media_bytes + other.other_media_bytes,
            check_bytes: self.check_bytes + other.check_bytes,
            checks: self.checks + other.checks,
            profile_bytes: self.profile_bytes + other.profile_bytes,
            hosting_bytes: self.hosting_bytes + other.hosting_bytes,
            connects: self.connects + other.connects,
            connects_failed: self.connects_failed + other.connects_failed,
            first_spread_taken: self.first_spread_taken + other.first_spread_taken,
            first_spread_over_copies: self.first_spread_over_copies
                + other.first_spread_over_copies,
            first_spread_over_share: self.first_spread_over_share + other.first_spread_over_share,
            holder_spread_taken: self.holder_spread_taken + other.holder_spread_taken,
            holder_spread_over_copies: self.holder_spread_over_copies
                + other.holder_spread_over_copies,
        }
    }
}

/// The counters, shared by the community protocol and the blob server.
#[derive(Debug, Default)]
pub(crate) struct Counters {
    record_bytes: AtomicU64,
    records: AtomicU64,
    have_bytes: AtomicU64,
    haves: AtomicU64,
    media_bytes: AtomicU64,
    whole_files: AtomicU64,
    other_media_bytes: AtomicU64,
    check_bytes: AtomicU64,
    checks: AtomicU64,
    profile_bytes: AtomicU64,
    hosting_bytes: AtomicU64,
    connects: AtomicU64,
    connects_failed: AtomicU64,
    first_spread: [AtomicU64; 5],
}

/// What became of a stranger's request for a file in its first spread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FirstSpread {
    Taken = 0,
    OverCopies = 1,
    OverShare = 2,
    HolderTaken = 3,
    HolderOverCopies = 4,
}

/// What a blob transfer was, by what it asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sent {
    /// One chunk of a file larger than one: a piece check.
    Check,
    /// A file, or part of one, held for a community.
    Community {
        whole: bool,
    },
    Other,
}

impl Counters {
    pub(crate) fn records(&self, bytes: usize, records: usize) {
        self.record_bytes.fetch_add(bytes as u64, Relaxed);
        self.records.fetch_add(records as u64, Relaxed);
    }

    pub(crate) fn have(&self, bytes: usize) {
        self.have_bytes.fetch_add(bytes as u64, Relaxed);
        self.haves.fetch_add(1, Relaxed);
    }

    pub(crate) fn profiles(&self, bytes: usize) {
        self.profile_bytes.fetch_add(bytes as u64, Relaxed);
    }

    pub(crate) fn hosting(&self, bytes: usize) {
        self.hosting_bytes.fetch_add(bytes as u64, Relaxed);
    }

    /// A download opened a connection.
    pub(crate) fn connected(&self) {
        self.connects.fetch_add(1, Relaxed);
    }

    /// A download couldn't connect.
    pub(crate) fn connect_failed(&self) {
        self.connects_failed.fetch_add(1, Relaxed);
    }

    pub(crate) fn first_spread(&self, what: FirstSpread) {
        self.first_spread[what as usize].fetch_add(1, Relaxed);
    }

    pub(crate) fn blob(&self, sent: Sent, bytes: u64) {
        match sent {
            Sent::Check => {
                self.check_bytes.fetch_add(bytes, Relaxed);
                self.checks.fetch_add(1, Relaxed);
            }
            Sent::Community { whole } => {
                self.media_bytes.fetch_add(bytes, Relaxed);
                if whole {
                    self.whole_files.fetch_add(1, Relaxed);
                }
            }
            Sent::Other => {
                self.other_media_bytes.fetch_add(bytes, Relaxed);
            }
        }
    }

    pub(crate) fn now(&self) -> CommunityTraffic {
        CommunityTraffic {
            record_bytes: self.record_bytes.load(Relaxed),
            records: self.records.load(Relaxed),
            have_bytes: self.have_bytes.load(Relaxed),
            haves: self.haves.load(Relaxed),
            media_bytes: self.media_bytes.load(Relaxed),
            whole_files: self.whole_files.load(Relaxed),
            other_media_bytes: self.other_media_bytes.load(Relaxed),
            check_bytes: self.check_bytes.load(Relaxed),
            checks: self.checks.load(Relaxed),
            profile_bytes: self.profile_bytes.load(Relaxed),
            hosting_bytes: self.hosting_bytes.load(Relaxed),
            connects: self.connects.load(Relaxed),
            connects_failed: self.connects_failed.load(Relaxed),
            first_spread_taken: self.first_spread[FirstSpread::Taken as usize].load(Relaxed),
            first_spread_over_copies: self.first_spread[FirstSpread::OverCopies as usize]
                .load(Relaxed),
            first_spread_over_share: self.first_spread[FirstSpread::OverShare as usize]
                .load(Relaxed),
            holder_spread_taken: self.first_spread[FirstSpread::HolderTaken as usize].load(Relaxed),
            holder_spread_over_copies: self.first_spread[FirstSpread::HolderOverCopies as usize]
                .load(Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_counts_apart() {
        let c = Counters::default();
        c.records(500, 3);
        c.have(40);
        c.blob(Sent::Check, 1024);
        c.blob(Sent::Community { whole: true }, 4096);
        c.blob(Sent::Community { whole: false }, 2048);
        c.blob(Sent::Other, 100);
        c.profiles(300);
        c.hosting(200);
        c.connected();
        c.connect_failed();
        c.first_spread(FirstSpread::Taken);
        c.first_spread(FirstSpread::OverShare);
        let first = c.now();
        assert_eq!(
            first,
            CommunityTraffic {
                record_bytes: 500,
                records: 3,
                have_bytes: 40,
                haves: 1,
                media_bytes: 6144,
                whole_files: 1,
                other_media_bytes: 100,
                check_bytes: 1024,
                checks: 1,
                profile_bytes: 300,
                hosting_bytes: 200,
                connects: 1,
                connects_failed: 1,
                first_spread_taken: 1,
                first_spread_over_copies: 0,
                first_spread_over_share: 1,
                holder_spread_taken: 0,
                holder_spread_over_copies: 0,
            }
        );
        c.have(10);
        let d = c.now().since(&first);
        assert_eq!((d.have_bytes, d.haves, d.media_bytes), (10, 1, 0));
    }
}
