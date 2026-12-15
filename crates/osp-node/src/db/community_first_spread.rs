//! When this node came to hold a new post's file, for a holder's own first
//! spread (ADR 0047, amended 2026-12-13, item 5), a variant. The owner's
//! first posts' times, kept for the author's first spread (item 4), went
//! with it on 2026-12-15.

use anyhow::Result;
use osp_proto::BlobHash;
use rusqlite::params;

use super::Db;

impl Db {
    /// When this node first came to hold `blob` for a community while its
    /// post was new, as its queue of files to announce keeps it (the
    /// owner's own posts' files aside): for a holder's own first spread
    /// (item 5).
    pub(crate) fn held_new_since(&self, blob: &BlobHash) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT MIN(queued_ms) FROM community_announce_out
                 WHERE blob = ?1 AND author = 0",
            )?
            .query_row(params![blob.to_string()], |r| r.get(0))?)
    }
}
