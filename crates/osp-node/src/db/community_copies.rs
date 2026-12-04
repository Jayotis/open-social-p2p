//! Scarcity first (ADR 0047 §4.4): what Kim's node knows of the copies
//! other subscribers hold of a community's files, and the copies it waits
//! to let go.
//!
//! A peer that answers `have` with a file *claims* it. It's a *confirmed*
//! copy once a 1 KiB piece of it checks out, or the peer sent part of a
//! complete, checked download of it, and stays one for 7 days. Kim's own
//! copy is never counted: these are copies elsewhere. A confirmed copy is a
//! local estimate of availability, not a replica: a piece shows the peer
//! could hand over one chunk when asked, not that it holds the whole file,
//! will keep it, or is independent of the others.
//!
//! Estimating piece checks, to rank what to fetch, are bounded at 2 a file
//! and 600 on the node a day. Releasing has its own checks
//! (`community_copies.rs` in the node), never these.
//!
//! A copy picked to be let go waits in `community_releases` with the time
//! it's due; one whose fresh checks fell short stays there, kept, for 7
//! days, and isn't picked again meanwhile. At most 8 of one community wait
//! at once.
//!
//! Times are passed in, so tests can run days in a moment.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::{OptionalExtension, params};

use super::{Db, day_of, refresh_class};
use crate::db::carriers::DAY_MS;

/// How long a passed check or a checked download confirms a copy.
pub(crate) const CONFIRMED_FOR_MS: i64 = 7 * DAY_MS;
/// A claim confirmed longer ago than this is due an estimating check again.
pub(crate) const RECHECK_AFTER_MS: i64 = DAY_MS;
/// Estimating checks of one file a day.
pub(crate) const CHECKS_PER_FILE_A_DAY: i64 = 2;
/// Estimating checks on the node a day.
pub(crate) const CHECKS_A_DAY: i64 = 600;
/// Most copies of one community waiting to be let go at once.
pub(crate) const MAX_WAITING: i64 = 8;
/// How long a copy whose release was cancelled is kept before it may be
/// picked again.
pub(crate) const KEPT_FOR_MS: i64 = 7 * DAY_MS;
/// Least time between two `have`s to one peer about one community.
pub(crate) const HAVE_EVERY_MS: i64 = 60 * 60 * 1000;
/// A claim this recent that its peer can't back with a piece contradicts
/// itself; an older one may simply have been let go since.
pub(crate) const FRESH_CLAIM_MS: i64 = 10 * 60 * 1000;
/// How long a peer's claims aren't taken after it sent bad data or
/// couldn't send what it had just claimed.
pub(crate) const DOUBTED_FOR_MS: i64 = 7 * DAY_MS;

/// One of a community's files, with its size and the copies confirmed
/// elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct File {
    pub blob: BlobHash,
    pub size: u64,
    pub copies: usize,
}

/// The confirmed copies of `m.blob` (or whatever `blob` names) in
/// `?1`'s community at `?2`, the oldest confirmation still counted.
const COPIES: &str = "(SELECT COUNT(*) FROM community_copies c
                       WHERE c.community = ?1 AND c.blob = {blob} AND c.confirmed_ms >= ?2)";

fn copies_of(blob: &str) -> String {
    COPIES.replace("{blob}", blob)
}

fn files(rows: Vec<(String, i64, i64)>) -> Result<Vec<File>> {
    rows.into_iter()
        .map(|(blob, size, copies)| {
            Ok(File {
                blob: blob.parse()?,
                size: size.max(0) as u64,
                copies: copies.max(0) as usize,
            })
        })
        .collect()
}

impl Db {
    /// `peer` answered `have` about `asked` in `community` with `held`:
    /// those are claims now, and those it no longer holds aren't copies.
    pub(crate) fn note_claims(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        asked: &[BlobHash],
        held: &[BlobHash],
        now: i64,
    ) -> Result<()> {
        if self.claims_doubted(community, peer, now)? {
            return Ok(());
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        for blob in asked {
            if held.contains(blob) {
                tx.execute(
                    "INSERT INTO community_copies (community, blob, peer, claimed_ms)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(community, blob, peer) DO UPDATE SET claimed_ms = excluded.claimed_ms",
                    params![c, blob.to_string(), p, now],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM community_copies WHERE community = ?1 AND blob = ?2 AND peer = ?3",
                    params![c, blob.to_string(), p],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// A piece of `blob` from `peer` checked out, or it sent part of a
    /// complete, checked download: a confirmed copy at `now`.
    pub(crate) fn note_confirmed(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO community_copies (community, blob, peer, claimed_ms, confirmed_ms)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(community, blob, peer) DO UPDATE SET
                 claimed_ms = excluded.claimed_ms, confirmed_ms = excluded.confirmed_ms",
            params![
                community.to_string(),
                blob.to_string(),
                peer.to_string(),
                now
            ],
        )?;
        Ok(())
    }

    /// `peer` couldn't be reached to check its copy of `blob`: the copy
    /// isn't confirmed any more, and the claim stays, to be checked again.
    /// Nothing is held against the peer.
    pub(crate) fn note_check_unanswered(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE community_copies SET confirmed_ms = NULL
             WHERE community = ?1 AND blob = ?2 AND peer = ?3",
            params![community.to_string(), blob.to_string(), peer.to_string()],
        )?;
        Ok(())
    }

    /// When `peer` last claimed `blob` for `community`, if it does.
    pub(crate) fn claimed_at(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
    ) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT claimed_ms FROM community_copies
                 WHERE community = ?1 AND blob = ?2 AND peer = ?3",
                params![community.to_string(), blob.to_string(), peer.to_string()],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// `peer`'s claims in `community` aren't taken for 7 days from `now`,
    /// and those it made are forgotten.
    pub(crate) fn doubt_claims(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        tx.execute(
            "INSERT OR REPLACE INTO community_doubted (community, peer, until_ms)
             VALUES (?1, ?2, ?3)",
            params![c, p, now + DOUBTED_FOR_MS],
        )?;
        tx.execute(
            "DELETE FROM community_copies WHERE community = ?1 AND peer = ?2",
            params![c, p],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Whether `peer`'s claims in `community` aren't taken at `now`.
    pub(crate) fn claims_doubted(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM community_doubted
                            WHERE community = ?1 AND peer = ?2 AND until_ms > ?3)",
            params![community.to_string(), peer.to_string(), now],
            |r| r.get(0),
        )?)
    }

    /// `peer` claimed `blob` and failed its piece check: neither a claim
    /// nor a copy, whatever it passed before.
    pub(crate) fn note_check_failed(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
    ) -> Result<()> {
        self.conn().execute(
            "DELETE FROM community_copies WHERE community = ?1 AND blob = ?2 AND peer = ?3",
            params![community.to_string(), blob.to_string(), peer.to_string()],
        )?;
        Ok(())
    }

    /// Copies of `blob` confirmed elsewhere for `community` at `now`.
    pub(crate) fn copies_elsewhere(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<usize> {
        let n: i64 = self.conn().query_row(
            &format!("SELECT {}", copies_of("?3")),
            params![
                community.to_string(),
                now - CONFIRMED_FOR_MS,
                blob.to_string()
            ],
            |r| r.get(0),
        )?;
        Ok(n.max(0) as usize)
    }

    /// The newest confirmation of `blob` counted at `now`, if any.
    pub(crate) fn newest_confirmation(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<Option<i64>> {
        Ok(self.conn().query_row(
            "SELECT MAX(confirmed_ms) FROM community_copies
             WHERE community = ?1 AND blob = ?2 AND confirmed_ms >= ?3",
            params![
                community.to_string(),
                blob.to_string(),
                now - CONFIRMED_FOR_MS
            ],
            |r| r.get(0),
        )?)
    }

    /// Every file `community`'s live records use, with the peers whose
    /// copies are confirmed at `now` and when each was confirmed: the
    /// node's estimate of each, for `osp-sim`.
    pub(crate) fn community_estimates(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<Vec<crate::community_copies::FileEstimate>> {
        let conn = self.conn();
        let c = community.to_string();
        let blobs: Vec<String> = conn
            .prepare("SELECT DISTINCT blob FROM community_media WHERE community = ?1")?
            .query_map(params![c], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let confirmed: Vec<(String, String, i64)> = conn
            .prepare(
                "SELECT blob, peer, confirmed_ms FROM community_copies
                 WHERE community = ?1 AND confirmed_ms >= ?2",
            )?
            .query_map(params![c, now - CONFIRMED_FOR_MS], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut by_blob: std::collections::HashMap<String, Vec<(EndpointId, i64)>> =
            std::collections::HashMap::new();
        for (blob, peer, at) in confirmed {
            by_blob.entry(blob).or_default().push((peer.parse()?, at));
        }
        blobs
            .into_iter()
            .map(|b| {
                let peers = by_blob.remove(&b).unwrap_or_default();
                Ok((b.parse()?, peers))
            })
            .collect()
    }

    /// Up to `limit` of `community`'s files, those live records use or this
    /// node holds for it, at random: what to ask a peer `have` about.
    pub(crate) fn files_to_ask(
        &self,
        community: &CommunityId,
        limit: usize,
    ) -> Result<Vec<BlobHash>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT blob FROM (
                 SELECT blob FROM community_media WHERE community = ?1
                 UNION
                 SELECT hash FROM holds WHERE kind = 'community' AND post = ?1)
             ORDER BY random() LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![community.to_string(), limit as i64], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|b| b.parse()).collect()
    }

    /// Whether `peer` may be asked `have` about `community` at `now`, at
    /// most once an hour; if so, notes it.
    pub(crate) fn take_have_turn(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        let changed = self.conn().execute(
            "UPDATE community_peers SET have_ms = ?3
             WHERE community = ?1 AND peer = ?2 AND (have_ms IS NULL OR have_ms <= ?4)",
            params![
                community.to_string(),
                peer.to_string(),
                now,
                now - HAVE_EVERY_MS
            ],
        )?;
        Ok(changed > 0)
    }

    /// Up to `limit` claims in `community` due an estimating check: never
    /// confirmed, or not for a day. The files with the fewest confirmed
    /// copies first, then claims never confirmed, at random among equals.
    /// Each with the size to check it by: the stored one if this node
    /// holds the file, otherwise the size its records give.
    pub(crate) fn claims_to_check(
        &self,
        community: &CommunityId,
        now: i64,
        limit: usize,
    ) -> Result<Vec<(BlobHash, u64, EndpointId)>> {
        let conn = self.conn();
        let sql = format!(
            "SELECT blob, size, peer FROM (
                 SELECT k.blob, k.peer, k.confirmed_ms,
                     COALESCE((SELECT size FROM blobs WHERE hash = k.blob),
                              (SELECT MAX(size) FROM community_media m
                               WHERE m.community = ?1 AND m.blob = k.blob)) AS size,
                     {} AS copies
                 FROM community_copies k
                 WHERE k.community = ?1 AND (k.confirmed_ms IS NULL OR k.confirmed_ms < ?3))
             WHERE size IS NOT NULL
             ORDER BY copies, confirmed_ms IS NOT NULL, random() LIMIT ?4",
            copies_of("k.blob")
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(
                params![
                    community.to_string(),
                    now - CONFIRMED_FOR_MS,
                    now - RECHECK_AFTER_MS,
                    limit as i64
                ],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(blob, size, peer)| Ok((blob.parse()?, size.max(0) as u64, peer.parse()?)))
            .collect()
    }

    /// Takes one estimating check of `blob` from the day's budget at `now`:
    /// false if the file has had 2 today or the node 600.
    pub(crate) fn take_estimate_check(&self, blob: &BlobHash, now: i64) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let day = day_of(now);
        let (node, file): (i64, i64) = tx.query_row(
            "SELECT COALESCE(SUM(count), 0), COALESCE(SUM(CASE WHEN blob = ?2 THEN count END), 0)
             FROM community_checks WHERE day = ?1",
            params![day, blob.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if node >= CHECKS_A_DAY || file >= CHECKS_PER_FILE_A_DAY {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO community_checks (day, blob, count) VALUES (?1, ?2, 1)
             ON CONFLICT(day, blob) DO UPDATE SET count = count + 1",
            params![day, blob.to_string()],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Files live records of `community` use that this node doesn't hold
    /// for it, with fewer than `target` copies confirmed elsewhere at
    /// `now`: the fewest first, at random among equals, so subscribers
    /// don't all fetch the same one. A file no one claims and one no one
    /// has confirmed are alike. At most `limit`.
    pub(crate) fn wanted_by_scarcity(
        &self,
        community: &CommunityId,
        now: i64,
        target: usize,
        limit: usize,
    ) -> Result<Vec<File>> {
        let conn = self.conn();
        let sql = format!(
            "SELECT m.blob, MAX(m.size), {} AS copies FROM community_media m
             WHERE m.community = ?1
               AND NOT EXISTS (SELECT 1 FROM holds h
                               WHERE h.hash = m.blob AND h.kind = 'community'
                                 AND h.post = m.community)
             GROUP BY m.blob HAVING copies < ?3
             ORDER BY copies, random() LIMIT ?4",
            copies_of("m.blob")
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(
                params![
                    community.to_string(),
                    now - CONFIRMED_FOR_MS,
                    target as i64,
                    limit as i64
                ],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        files(rows)
    }

    /// The files this node holds for `community`, the most copies
    /// confirmed elsewhere at `now` first, at random among equals: the
    /// order copies are let go in.
    pub(crate) fn held_for(&self, community: &CommunityId, now: i64) -> Result<Vec<File>> {
        let conn = self.conn();
        let sql = format!(
            "SELECT b.hash, b.size, {} AS copies
             FROM holds h JOIN blobs b ON b.hash = h.hash
             WHERE h.kind = 'community' AND h.post = ?1
             ORDER BY copies DESC, random()",
            copies_of("b.hash")
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(
                params![community.to_string(), now - CONFIRMED_FOR_MS],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        files(rows)
    }

    /// What `community` holds and what it wants at `now`, in bytes: what it
    /// holds, and with it the files it would fetch, those under `target`
    /// copies elsewhere: the files' part of ADR 0047 §4.5's want.
    pub(crate) fn community_wants(
        &self,
        community: &CommunityId,
        now: i64,
        target: usize,
    ) -> Result<(u64, u64)> {
        let held: i64 = self.conn().query_row(
            "SELECT COALESCE(SUM(b.size), 0) FROM holds h JOIN blobs b ON b.hash = h.hash
             WHERE h.kind = 'community' AND h.post = ?1",
            params![community.to_string()],
            |r| r.get(0),
        )?;
        let wanted: u64 = self
            .wanted_by_scarcity(community, now, target, i64::MAX as usize)?
            .iter()
            .map(|f| f.size)
            .sum();
        let held = held.max(0) as u64;
        Ok((held, held + wanted))
    }

    /// Of the files `community`'s live records use, how many this node
    /// holds for it, and how many have fewer than `target` copies confirmed
    /// elsewhere at `now`.
    pub(crate) fn community_files(
        &self,
        community: &CommunityId,
        now: i64,
        target: usize,
    ) -> Result<(u64, u64)> {
        let sql = format!(
            "SELECT COALESCE(SUM(held), 0), COALESCE(SUM(copies < ?3), 0) FROM (
                 SELECT EXISTS (SELECT 1 FROM holds h
                                WHERE h.hash = m.blob AND h.kind = 'community'
                                  AND h.post = m.community) AS held,
                        {} AS copies
                 FROM community_media m WHERE m.community = ?1 GROUP BY m.blob)",
            copies_of("m.blob")
        );
        let (held, under): (i64, i64) = self.conn().query_row(
            &sql,
            params![community.to_string(), now - CONFIRMED_FOR_MS, target as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((held.max(0) as u64, under.max(0) as u64))
    }

    /// Of the files this node holds for `community`, the one with the most
    /// copies confirmed elsewhere at `now`, if that's at least `target` and
    /// it's neither waiting to be let go nor kept after a cancelled
    /// release.
    pub(crate) fn release_candidate(
        &self,
        community: &CommunityId,
        now: i64,
        target: usize,
    ) -> Result<Option<File>> {
        let conn = self.conn();
        let sql = format!(
            "SELECT b.hash, b.size, {} AS copies
             FROM holds h JOIN blobs b ON b.hash = h.hash
             WHERE h.kind = 'community' AND h.post = ?1
               AND NOT EXISTS (SELECT 1 FROM community_releases r
                               WHERE r.community = h.post AND r.blob = h.hash)
               AND copies >= ?3
             ORDER BY copies DESC, random() LIMIT 1",
            copies_of("b.hash")
        );
        let row = conn
            .query_row(
                &sql,
                params![community.to_string(), now - CONFIRMED_FOR_MS, target as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(files(row.into_iter().collect())?.pop())
    }

    /// Bytes of the files this node holds for `community` that could be let
    /// go at `now`: those with at least `target` copies confirmed
    /// elsewhere, waiting or not, but none kept after a cancelled release.
    pub(crate) fn releasable_bytes(
        &self,
        community: &CommunityId,
        now: i64,
        target: usize,
    ) -> Result<u64> {
        let sql = format!(
            "SELECT COALESCE(SUM(size), 0) FROM (
                 SELECT b.size, {} AS copies
                 FROM holds h JOIN blobs b ON b.hash = h.hash
                 WHERE h.kind = 'community' AND h.post = ?1
                   AND NOT EXISTS (SELECT 1 FROM community_releases r
                                   WHERE r.community = h.post AND r.blob = h.hash
                                     AND r.due_ms IS NULL))
             WHERE copies >= ?3",
            copies_of("b.hash")
        );
        let n: i64 = self.conn().query_row(
            &sql,
            params![community.to_string(), now - CONFIRMED_FOR_MS, target as i64],
            |r| r.get(0),
        )?;
        Ok(n.max(0) as u64)
    }

    /// Bytes of `community`'s copies waiting to be let go.
    pub(crate) fn waiting_bytes(&self, community: &CommunityId) -> Result<u64> {
        let n: i64 = self.conn().query_row(
            "SELECT COALESCE(SUM(b.size), 0) FROM community_releases r
             JOIN blobs b ON b.hash = r.blob
             WHERE r.community = ?1 AND r.due_ms IS NOT NULL",
            params![community.to_string()],
            |r| r.get(0),
        )?;
        Ok(n.max(0) as u64)
    }

    /// `blob` no longer waits to be let go from `community`: the room it
    /// would free isn't needed now. It isn't kept for 7 days, as a
    /// cancelled release is, and may be picked again.
    pub(crate) fn unschedule_release(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<()> {
        self.conn().execute(
            "DELETE FROM community_releases
             WHERE community = ?1 AND blob = ?2 AND due_ms IS NOT NULL",
            params![community.to_string(), blob.to_string()],
        )?;
        Ok(())
    }

    /// Copies of `community` waiting to be let go.
    pub(crate) fn releases_waiting(&self, community: &CommunityId) -> Result<usize> {
        let n: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM community_releases WHERE community = ?1 AND due_ms IS NOT NULL",
            params![community.to_string()],
            |r| r.get(0),
        )?;
        Ok(n.max(0) as usize)
    }

    /// `blob` waits to be let go from `community` at `due`. False if 8 of
    /// the community wait already.
    pub(crate) fn schedule_release(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        due: i64,
    ) -> Result<bool> {
        if self.releases_waiting(community)? as i64 >= MAX_WAITING {
            return Ok(false);
        }
        self.conn().execute(
            "INSERT OR REPLACE INTO community_releases (community, blob, due_ms)
             VALUES (?1, ?2, ?3)",
            params![community.to_string(), blob.to_string(), due],
        )?;
        Ok(true)
    }

    /// Copies due to be checked and let go at `now`, the earliest due first.
    pub(crate) fn due_releases(&self, now: i64) -> Result<Vec<(CommunityId, BlobHash)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT community, blob FROM community_releases
             WHERE due_ms IS NOT NULL AND due_ms <= ?1 ORDER BY due_ms",
        )?;
        let rows = stmt
            .query_map(params![now], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(c, b)| Ok((c.parse()?, b.parse()?)))
            .collect()
    }

    /// Makes every copy waiting to be let go due at `now`, for tests.
    #[cfg(feature = "community-fixtures")]
    pub(crate) fn releases_due_now(&self, now: i64) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE community_releases SET due_ms = ?1 WHERE due_ms IS NOT NULL",
            params![now],
        )?)
    }

    /// The release of `blob` from `community` was cancelled: the copy is
    /// kept, and not picked again for 7 days.
    pub(crate) fn keep_after_release(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO community_releases (community, blob, kept_until_ms)
             VALUES (?1, ?2, ?3)",
            params![community.to_string(), blob.to_string(), now + KEPT_FOR_MS],
        )?;
        Ok(())
    }

    /// Lets go of this node's copy of `blob` for `community`: its hold, and
    /// any wait for its release. Returns the file if no hold keeps it now,
    /// so its bytes may go.
    pub(crate) fn release_community_file(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<Option<BlobHash>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, b) = (community.to_string(), blob.to_string());
        let dropped = tx.execute(
            "DELETE FROM holds WHERE kind = 'community' AND post = ?1 AND hash = ?2",
            params![c, b],
        )?;
        tx.execute(
            "DELETE FROM community_releases WHERE community = ?1 AND blob = ?2",
            params![c, b],
        )?;
        let freed = dropped > 0 && !refresh_class(&tx, &b)?;
        tx.commit()?;
        Ok(freed.then_some(*blob))
    }

    /// Forgets what no longer counts at `now`: claims and confirmations
    /// over 7 days old or of files the community neither uses nor holds,
    /// earlier days' checks, cancelled releases past their 7 days, and
    /// waits for copies no longer held.
    pub(crate) fn prune_copies(&self, now: i64) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM community_copies
             WHERE MAX(claimed_ms, COALESCE(confirmed_ms, 0)) < ?1
                OR (NOT EXISTS (SELECT 1 FROM community_media m
                                WHERE m.community = community_copies.community
                                  AND m.blob = community_copies.blob)
                    AND NOT EXISTS (SELECT 1 FROM holds h
                                    WHERE h.kind = 'community'
                                      AND h.post = community_copies.community
                                      AND h.hash = community_copies.blob))",
            params![now - CONFIRMED_FOR_MS],
        )?;
        tx.execute(
            "DELETE FROM community_checks WHERE day < ?1",
            params![day_of(now)],
        )?;
        tx.execute(
            "DELETE FROM community_doubted WHERE until_ms <= ?1",
            params![now],
        )?;
        tx.execute(
            "DELETE FROM community_releases
             WHERE (due_ms IS NULL AND kept_until_ms <= ?1)
                OR NOT EXISTS (SELECT 1 FROM holds h
                               WHERE h.kind = 'community' AND h.post = community_releases.community
                                 AND h.hash = community_releases.blob)",
            params![now],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Whether this node holds `blob` for `community`, so it may answer
    /// `have` with it: while it actively subscribes, never for a file held
    /// only for something else.
    pub(crate) fn holds_for_community(
        &self,
        community: &CommunityId,
        blobs: &[BlobHash],
    ) -> Result<Vec<BlobHash>> {
        if !self.subscription_active(community)? || self.catching_up(community)? {
            return Ok(Vec::new());
        }
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM holds
                            WHERE kind = 'community' AND post = ?1 AND hash = ?2)",
        )?;
        let mut held = Vec::new();
        for blob in blobs {
            if stmt.query_row(params![community.to_string(), blob.to_string()], |r| {
                r.get::<_, bool>(0)
            })? && !held.contains(blob)
            {
                held.push(*blob);
            }
        }
        Ok(held)
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::db::BlobHold;

    fn temp_db() -> (TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        (dir, db)
    }

    const T0: i64 = 1_000 * DAY_MS;

    fn community(b: u8) -> CommunityId {
        CommunityId::from_bytes([b; 32])
    }

    fn blob(b: u8) -> BlobHash {
        BlobHash::from_bytes([b; 32])
    }

    fn peer(b: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[b; 32]).public()
    }

    /// A claim isn't a copy; a passed check is, for 7 days, and a failed
    /// one ends it.
    #[test]
    fn only_a_checked_claim_is_a_copy() {
        let (_dir, db) = temp_db();
        let (c, f) = (community(1), blob(1));
        db.note_claims(&c, &peer(1), &[f, blob(2)], &[f], T0)
            .unwrap();
        db.note_claims(&c, &peer(2), &[f], &[f], T0).unwrap();
        assert_eq!(db.copies_elsewhere(&c, &f, T0).unwrap(), 0);
        db.note_confirmed(&c, &f, &peer(1), T0).unwrap();
        assert_eq!(db.copies_elsewhere(&c, &f, T0).unwrap(), 1);
        assert_eq!(
            db.copies_elsewhere(&c, &f, T0 + CONFIRMED_FOR_MS + 1)
                .unwrap(),
            0
        );
        // Another community's copies are its own.
        assert_eq!(db.copies_elsewhere(&community(2), &f, T0).unwrap(), 0);
        db.note_check_failed(&c, &f, &peer(1)).unwrap();
        assert_eq!(db.copies_elsewhere(&c, &f, T0).unwrap(), 0);
        // Saying it no longer holds it ends a copy too.
        db.note_confirmed(&c, &f, &peer(2), T0).unwrap();
        db.note_claims(&c, &peer(2), &[f], &[], T0).unwrap();
        assert_eq!(db.copies_elsewhere(&c, &f, T0).unwrap(), 0);
    }

    /// Files are fetched fewest confirmed copies first, a file no one
    /// claims among them, and none with the target.
    #[test]
    fn the_scarcest_files_are_fetched_first() {
        let (_dir, db) = temp_db();
        let c = community(1);
        for b in 1..=4 {
            db.conn()
                .execute(
                    "INSERT INTO community_media (record, community, blob, size)
                     VALUES (?1, ?2, ?3, 10)",
                    params![format!("r{b}"), c.to_string(), blob(b).to_string()],
                )
                .unwrap();
        }
        // File 1: 2 copies. File 2: 1, and a claim. File 3: claimed only.
        // File 4: nobody. File 5 isn't used.
        for p in [1, 2] {
            db.note_confirmed(&c, &blob(1), &peer(p), T0).unwrap();
        }
        db.note_confirmed(&c, &blob(2), &peer(1), T0).unwrap();
        db.note_claims(&c, &peer(2), &[blob(2), blob(3)], &[blob(2), blob(3)], T0)
            .unwrap();
        let order: Vec<(BlobHash, usize)> = db
            .wanted_by_scarcity(&c, T0, 3, 10)
            .unwrap()
            .into_iter()
            .map(|f| (f.blob, f.copies))
            .collect();
        assert_eq!(&order[2..], [(blob(2), 1), (blob(1), 2)]);
        let mut unknown = vec![order[0].0, order[1].0];
        unknown.sort();
        let mut expected = vec![blob(3), blob(4)];
        expected.sort();
        assert_eq!(unknown, expected);
        // At the target of 2, file 1 isn't wanted.
        assert_eq!(db.wanted_by_scarcity(&c, T0, 2, 10).unwrap().len(), 3);
    }

    /// A peer that couldn't be reached keeps its claim, unconfirmed. A
    /// doubted peer's claims go and aren't taken for 7 days.
    #[test]
    fn an_unreachable_copy_is_unconfirmed_and_a_doubted_peer_unheard() {
        let (_dir, db) = temp_db();
        let (c, f) = (community(1), blob(1));
        db.note_confirmed(&c, &f, &peer(1), T0).unwrap();
        db.note_check_unanswered(&c, &f, &peer(1)).unwrap();
        assert_eq!(db.copies_elsewhere(&c, &f, T0).unwrap(), 0);
        assert_eq!(db.claimed_at(&c, &f, &peer(1)).unwrap(), Some(T0));
        db.doubt_claims(&c, &peer(1), T0).unwrap();
        assert_eq!(db.claimed_at(&c, &f, &peer(1)).unwrap(), None);
        db.note_claims(&c, &peer(1), &[f], &[f], T0 + 1).unwrap();
        assert_eq!(db.claimed_at(&c, &f, &peer(1)).unwrap(), None);
        let later = T0 + DOUBTED_FOR_MS;
        db.prune_copies(later).unwrap();
        db.note_claims(&c, &peer(1), &[f], &[f], later).unwrap();
        assert_eq!(db.claimed_at(&c, &f, &peer(1)).unwrap(), Some(later));
    }

    /// Estimating checks: 2 a file and 600 on the node a day.
    #[test]
    fn the_estimating_budget_holds_a_file_and_the_node() {
        let (_dir, db) = temp_db();
        assert!(db.take_estimate_check(&blob(1), T0).unwrap());
        assert!(db.take_estimate_check(&blob(1), T0).unwrap());
        assert!(!db.take_estimate_check(&blob(1), T0).unwrap());
        assert!(db.take_estimate_check(&blob(1), T0 + DAY_MS).unwrap());
        let mut taken = 0;
        for i in 0..400u16 {
            let b = BlobHash::from_bytes(blake3::hash(&i.to_le_bytes()).into());
            while db.take_estimate_check(&b, T0 + 2 * DAY_MS).unwrap() {
                taken += 1;
            }
        }
        assert_eq!(taken, CHECKS_A_DAY);
    }

    /// The release wait: at most 8 a community, a cancelled one kept for 7
    /// days, and a copy no longer held forgotten.
    #[test]
    fn releases_wait_within_their_bounds() {
        let (_dir, db) = temp_db();
        let c = community(1);
        for b in 1..=9 {
            db.put_blob(&blob(b), BlobHold::community(&c), 10).unwrap();
            db.note_confirmed(&c, &blob(b), &peer(1), T0).unwrap();
        }
        for b in 1..=8 {
            assert!(db.schedule_release(&c, &blob(b), T0 + 10).unwrap());
        }
        assert!(!db.schedule_release(&c, &blob(9), T0).unwrap());
        assert_eq!(db.due_releases(T0 + 9).unwrap(), vec![]);
        assert_eq!(db.due_releases(T0 + 10).unwrap().len(), 8);
        // Only the ninth may be picked: the rest wait.
        assert_eq!(
            db.release_candidate(&c, T0, 1).unwrap().map(|f| f.blob),
            Some(blob(9))
        );
        assert_eq!(db.release_candidate(&c, T0, 2).unwrap(), None);
        db.keep_after_release(&c, &blob(1), T0).unwrap();
        assert_eq!(db.releases_waiting(&c).unwrap(), 7);
        db.prune_copies(T0 + KEPT_FOR_MS - 1).unwrap();
        assert_eq!(db.due_releases(T0 + 10).unwrap().len(), 7);
        // Let go: no hold keeps it, its wait goes.
        assert_eq!(
            db.release_community_file(&c, &blob(2)).unwrap(),
            Some(blob(2))
        );
        assert_eq!(db.releases_waiting(&c).unwrap(), 6);
    }
}
