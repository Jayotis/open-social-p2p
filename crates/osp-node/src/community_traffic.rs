//! What a node has sent for communities since it started, by kind: records
//! and their lists, `have` answers, whole files and other parts of files,
//! and piece checks (ADR 0047 §4.6). In memory only; the measured run reads
//! it (`Node::community_traffic`) to tell whose upload a community leans on.
//! Answers are counted at their encoded size, files at the payload sent.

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
            }
        );
        c.have(10);
        let d = c.now().since(&first);
        assert_eq!((d.have_bytes, d.haves, d.media_bytes), (10, 1, 0));
    }
}
