//! When the owner first posted each of her files (ADR 0047, amended
//! 2026-12-13, item 4): the start of its first spread. Kept, one row a
//! file, so a restart carries the schedule on and a new post with the same
//! file starts no new spread.

use anyhow::Result;
use osp_proto::BlobHash;
use rusqlite::{OptionalExtension, params};

use super::Db;

impl Db {
    /// The owner posted `blobs` at `now`: each one's first post, if it's
    /// the first.
    pub(crate) fn note_first_posted(&self, blobs: &[BlobHash], now: i64) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT OR IGNORE INTO community_first_posted (blob, first_ms) VALUES (?1, ?2)",
            )?;
            for b in blobs {
                stmt.execute(params![b.to_string(), now])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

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

    /// When the owner first posted `blob`, if she did.
    pub(crate) fn first_posted(&self, blob: &BlobHash) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .prepare_cached("SELECT first_ms FROM community_first_posted WHERE blob = ?1")?
            .query_row(params![blob.to_string()], |r| r.get(0))
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first post's time stays, a later post's with the same file
    /// changing nothing; a file never posted has none.
    #[test]
    fn a_files_first_post_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("node.db")).unwrap();
        let (a, b) = (BlobHash::from_bytes([1; 32]), BlobHash::from_bytes([2; 32]));
        db.note_first_posted(&[a], 1_000).unwrap();
        db.note_first_posted(&[a, b], 5_000).unwrap();
        assert_eq!(db.first_posted(&a).unwrap(), Some(1_000));
        assert_eq!(db.first_posted(&b).unwrap(), Some(5_000));
        assert_eq!(
            db.first_posted(&BlobHash::from_bytes([3; 32])).unwrap(),
            None
        );
    }
}
