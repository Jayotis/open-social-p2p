//! Community holds (ADR 0047 §4.3): a file is held for a community while a
//! live record of that community uses it, one hold per file and community,
//! whose ID is the community's. A file used by two communities has two
//! holds and is on disk once.
//!
//! The holds are rows of the `holds` table like any other (ADR 0026): this
//! is what's particular to communities. The views say which files live
//! records use (`community_media`); a hold whose file no live record of its
//! community uses any more goes, and with its last hold a file's bytes.
//!
//! **The author's own files** (ADR 0047, amended 2026-12-10): a post
//! written through this node, not received from a peer, is its owner's,
//! and the files of it the node holds are held as its own too, one `own`
//! hold per file whose ID is the post's. Turnover, the community budget and
//! the disk floor pass them over; only the post's delete by its author lets
//! them go.
//!
//! **A file imported to post** (amended 2026-12-17) is its owner's from the
//! import, before any record names it: a `to_post` hold, whose ID is the
//! community's. The same paths pass it over. The post's `own` hold takes
//! its place when the post is stored. A file no post of the owner's names
//! within [`TO_POST_FOR_MS`] loses it (`expire_to_post`), so a post given
//! up, an import cut short or a post the node refused leaves nothing held
//! for good.

use anyhow::Result;
use iroh::PublicKey;
use osp_proto::{BlobHash, ObjectId, community::CommunityId};
use rusqlite::{OptionalExtension, params};

use super::{BlobClass, BlobHold, Db, add_hold, refresh_class};

/// A condition on a `holds` row `h`: no `own` hold keeps its file, and
/// none of a file imported to post. The community release paths take it, so
/// they pass the author's own files over.
pub(crate) const NOT_OWN: &str = "NOT EXISTS (SELECT 1 FROM holds o WHERE o.hash = h.hash
                 AND o.kind IN ('own', 'to_post'))";

/// How long a file imported to post is kept for a post that hasn't come: a
/// day. Posting takes moments, so only a post given up, or one that failed,
/// waits this long.
pub(crate) const TO_POST_FOR_MS: i64 = 24 * 60 * 60 * 1000;

impl Db {
    /// Holds those of `blobs` this node has as its own, for `post`, a
    /// record of `community` written through it. Returns those held; one
    /// not here is skipped. A file imported to post in `community` is no
    /// longer waiting for its post.
    pub(crate) fn hold_own_post_files(
        &self,
        post: &ObjectId,
        community: &CommunityId,
        blobs: &[BlobHash],
    ) -> Result<Vec<BlobHash>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let waiting = BlobHold::to_post(community);
        let mut held = Vec::new();
        for blob in blobs {
            let hex = blob.to_string();
            let here: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM blobs WHERE hash = ?1)",
                params![hex],
                |r| r.get(0),
            )?;
            if !here {
                continue;
            }
            let hold = BlobHold {
                class: BlobClass::Own,
                post: Some(*post),
            };
            add_hold(&tx, &hex, hold)?;
            tx.execute(
                "DELETE FROM holds WHERE hash = ?1 AND kind = ?2 AND post = ?3",
                params![hex, waiting.class.as_str(), waiting.post_key()],
            )?;
            refresh_class(&tx, &hex)?;
            held.push(*blob);
        }
        tx.commit()?;
        Ok(held)
    }

    /// Lets go of the files imported to post before `now_ms` less
    /// [`TO_POST_FOR_MS`] that no post has taken, and with each the hold of
    /// the community it was to be posted in, unless a live record of that
    /// community uses the file after all. Returns those no hold keeps now,
    /// whose bytes may go.
    pub(crate) fn expire_to_post(&self, now_ms: i64) -> Result<Vec<BlobHash>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let dropped: Vec<(String, String)> = tx
            .prepare(
                "DELETE FROM holds WHERE kind = 'to_post' AND added_ms <= ?1
                 RETURNING hash, post",
            )?
            .query_map(params![now_ms - TO_POST_FOR_MS], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut freed: Vec<BlobHash> = Vec::new();
        for (hash, community) in dropped {
            tx.execute(
                "DELETE FROM holds WHERE kind = 'community' AND post = ?2 AND hash = ?1
                   AND NOT EXISTS (SELECT 1 FROM community_media m
                                   WHERE m.community = ?2 AND m.blob = ?1)",
                params![hash, community],
            )?;
            let blob: BlobHash = hash.parse()?;
            // A file imported for two communities had two holds: it's
            // counted once.
            if !refresh_class(&tx, &hash)? && !freed.contains(&blob) {
                freed.push(blob);
            }
        }
        tx.commit()?;
        Ok(freed)
    }

    /// Lets go of the `own` holds for `post`, as on its author's delete.
    /// Returns the files they were on, and of those the ones no hold keeps
    /// now, whose bytes may go.
    pub(crate) fn release_own_post_files(
        &self,
        post: &ObjectId,
    ) -> Result<(Vec<BlobHash>, Vec<BlobHash>)> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let dropped: Vec<String> = tx
            .prepare("DELETE FROM holds WHERE kind = 'own' AND post = ?1 RETURNING hash")?
            .query_map(params![post.to_string()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let (mut released, mut freed) = (Vec::new(), Vec::new());
        for hash in dropped {
            let blob: BlobHash = hash.parse()?;
            if !refresh_class(&tx, &hash)? {
                freed.push(blob);
            }
            released.push(blob);
        }
        tx.commit()?;
        Ok((released, freed))
    }

    /// Who signed community record `id`, if this node has it or removed it
    /// for room.
    pub(crate) fn community_record_actor(&self, id: &ObjectId) -> Result<Option<PublicKey>> {
        let actor: Option<String> = self
            .conn()
            .query_row(
                "SELECT actor FROM community_records WHERE id = ?1
                 UNION ALL
                 SELECT actor FROM community_tombstones WHERE target = ?1
                 LIMIT 1",
                params![id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(actor.map(|a| a.parse()).transpose()?)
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
                            WHERE h.hash = ?1 AND h.kind = 'community' AND s.state = 'active'
                              AND s.community NOT IN (SELECT community FROM community_catch_up))",
            params![blob.to_string()],
            |r| r.get(0),
        )?)
    }

    /// The communities whose live records use `blob`, or that hold it.
    pub(crate) fn communities_using(&self, blob: &BlobHash) -> Result<Vec<CommunityId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT community FROM community_media WHERE blob = ?1
             UNION
             SELECT post FROM holds WHERE kind = 'community' AND hash = ?1",
        )?;
        let rows = stmt
            .query_map(params![blob.to_string()], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|c| c.parse()).collect()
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
