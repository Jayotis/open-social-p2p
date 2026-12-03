//! Community holds (ADR 0047 §4.3): a file is held for a community while a
//! live record of that community uses it, one hold per file and community,
//! whose ID is the community's. A file used by two communities has two
//! holds and is on disk once.
//!
//! The holds are rows of the `holds` table like any other (ADR 0026): this
//! is what's particular to communities. The views say which files live
//! records use (`community_media`); a hold whose file no live record of its
//! community uses any more goes, and with its last hold a file's bytes.

use anyhow::Result;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::params;

use super::{Db, refresh_class};

impl Db {
    /// Files live records of `community` use that this node doesn't hold
    /// for it, with their declared sizes, at most `limit`.
    pub(crate) fn community_files_wanted(
        &self,
        community: &CommunityId,
        limit: usize,
    ) -> Result<Vec<(BlobHash, u64)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT m.blob, MAX(m.size) FROM community_media m
             WHERE m.community = ?1
               AND NOT EXISTS (SELECT 1 FROM holds h
                               WHERE h.hash = m.blob AND h.kind = 'community'
                                 AND h.post = m.community)
             GROUP BY m.blob ORDER BY m.blob LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![community.to_string(), limit as i64], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(blob, size)| Ok((blob.parse()?, size.max(0) as u64)))
            .collect()
    }

    /// Drops `community`'s holds on files none of its live records use any
    /// more, as after an author's delete: at once, whatever else holds
    /// them. Returns the files no hold keeps now, whose bytes may go.
    pub(crate) fn release_unused_community_files(
        &self,
        community: &CommunityId,
    ) -> Result<Vec<BlobHash>> {
        self.release_community_where(
            community,
            "AND NOT EXISTS (SELECT 1 FROM community_media m
                             WHERE m.community = holds.post AND m.blob = holds.hash)",
        )
    }

    /// Drops every hold of `community`, as on unsubscribing. Returns the
    /// files no hold keeps now.
    pub(crate) fn release_community(&self, community: &CommunityId) -> Result<Vec<BlobHash>> {
        self.release_community_where(community, "")
    }

    fn release_community_where(
        &self,
        community: &CommunityId,
        filter: &str,
    ) -> Result<Vec<BlobHash>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let sql = format!(
            "DELETE FROM holds WHERE kind = 'community' AND post = ?1 {filter} RETURNING hash"
        );
        let dropped: Vec<String> = tx
            .prepare(&sql)?
            .query_map(params![community.to_string()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut freed = Vec::new();
        for hash in dropped {
            if !refresh_class(&tx, &hash)? {
                freed.push(hash.parse()?);
            }
        }
        tx.commit()?;
        Ok(freed)
    }

    /// Whether `blob` is held for a community this node actively subscribes
    /// to: what puts a community's file on the media endpoint's public list.
    pub(crate) fn community_file_served(&self, blob: &BlobHash) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM holds h
                            JOIN community_subscriptions s ON s.community = h.post
                            WHERE h.hash = ?1 AND h.kind = 'community' AND s.state = 'active')",
            params![blob.to_string()],
            |r| r.get(0),
        )?)
    }

    /// The communities `blob` is held for, for tests.
    pub(crate) fn community_holds_of(&self, blob: &BlobHash) -> Result<Vec<CommunityId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT post FROM holds WHERE hash = ?1 AND kind = 'community' ORDER BY post",
        )?;
        let rows = stmt
            .query_map(params![blob.to_string()], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|c| c.parse()).collect()
    }
}
