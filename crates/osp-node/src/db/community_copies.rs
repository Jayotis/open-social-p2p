//! What Kim's node knows of the copies other subscribers hold of a
//! community's files, to pick a fetch's sources by (ADR 0047 §4.4, as
//! built: Doc 43), and the files it holds itself.
//!
//! A peer that answers `have` with a file *claims* it. Its copy is
//! *confirmed* once it sent part of a complete, checked download of the
//! file, and stays so for 7 days. Kim's own copy is never counted: these
//! are copies elsewhere. A confirmed copy says where the file came from
//! once, not that the peer holds the whole file, will keep it, or is
//! independent of the others.
//!
//! A peer's word against its copy, or a failure to reach it for the file,
//! keeps it from being a source of that file for a while, longer each time
//! (`community_unheld`); one that sent bad data isn't heard for 7 days
//! (`community_doubted`).
//!
//! Nobody counts copies: the estimating checks, the fetch order by fewest
//! copies and the checked, delayed releases of the design tried first were
//! removed after stage 4.6.
//!
//! Times are passed in, so tests can run days in a moment.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::{OptionalExtension, params};

use super::{Db, community_holds::NOT_OWN, refresh_class};
use crate::db::carriers::DAY_MS;

/// How long a checked download confirms a copy.
pub(crate) const CONFIRMED_FOR_MS: i64 = 7 * DAY_MS;
/// Least time between two `have`s to one peer about one community.
pub(crate) const HAVE_EVERY_MS: i64 = 60 * 60 * 1000;
/// How long a peer's claims aren't taken after it sent bad data.
pub(crate) const DOUBTED_FOR_MS: i64 = 7 * DAY_MS;
/// How long a peer's first word that it doesn't hold a file, or a first
/// failure to reach it for the file, keeps it from being a source of that
/// file, unless a claim or a confirmation comes after: two `have`
/// periods, so a peer asked each hour stays out while it keeps saying no
/// (ADR 0047 §4.4, amended 2026-12-07).
pub(crate) const UNHELD_FOR_MS: i64 = 2 * HAVE_EVERY_MS;
/// The waits a source's words against one file grow through, each double
/// the last, its wait over before each (ADR 0047, part F): 2 hours, then
/// 4, then 8 each time after.
pub(crate) const WAIT_LEVELS: i64 = 3;
/// How long a source's words against a file are counted after its last:
/// a week, as long as a post's files count as new.
pub(crate) const STRIKES_KEPT_MS: i64 = 7 * DAY_MS;
/// A claim this recent makes its peer a likely source of the file; an
/// older one says nothing either way.
pub(crate) const CLAIM_FRESH_MS: i64 = 2 * HAVE_EVERY_MS;

/// A word against a source's copy of a file, as noted (ADR 0047, part F).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Strike {
    /// The source's words against the file, each after its wait was over:
    /// 1 for a first.
    pub strikes: u32,
    /// It came while the source waited, starting the same wait again.
    pub again: bool,
}

/// What a peer's word, or its silence, said against its copy of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unheld {
    /// It said it doesn't hold it: a `have` answer without it, or a fetch
    /// it said it doesn't host.
    SaidNo,
    /// A fetch couldn't reach it.
    Unreachable,
}

/// What a node knows of one peer's copy of a file, to pick sources by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Evidence {
    pub claimed_ms: Option<i64>,
    pub confirmed_ms: Option<i64>,
    /// It said no, or couldn't be reached, and its wait for the file
    /// hasn't ended, with no claim or confirmation since.
    pub unheld: bool,
    /// When it announced the file, if it did in the last 24 hours (ADR
    /// 0047, amended 2026-12-13).
    pub announced_ms: Option<i64>,
}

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

/// Notes a peer's word against its copy of a file (`Db::note_unheld`): a
/// strike if its wait for the file was over, and a wait as long as its
/// strikes make it (ADR 0047, part F); a word while it waits starts the
/// same wait again. Returns the strikes.
const UNHELD_UPSERT: &str =
    "INSERT INTO community_unheld (community, blob, peer, at_ms, unreachable, strikes, until_ms)
     VALUES (?1, ?2, ?3, ?4, ?5, 1, ?4 + ?6)
     ON CONFLICT(community, blob, peer) DO UPDATE SET
         strikes = MAX(strikes + (until_ms <= excluded.at_ms), 1),
         until_ms = excluded.at_ms
             + (?6 << (MIN(MAX(strikes + (until_ms <= excluded.at_ms), 1), ?7) - 1)),
         at_ms = excluded.at_ms, unreachable = excluded.unreachable
     RETURNING strikes";

/// A short wait for a source that said "not held" of a new post's file
/// known to exist (ADR 0047, amended 2026-12-11): `?5` long, `?6` at most
/// for the file. It counts no strike, so the first wait after them is the
/// one the source's strikes say. Returns nothing once they're used up.
const SHORT_UPSERT: &str = "INSERT INTO community_unheld
         (community, blob, peer, at_ms, unreachable, strikes, until_ms, shorts)
     VALUES (?1, ?2, ?3, ?4, 0, 0, ?4 + ?5, 1)
     ON CONFLICT(community, blob, peer) DO UPDATE SET
         shorts = shorts + 1, until_ms = excluded.at_ms + ?5,
         at_ms = excluded.at_ms, unreachable = 0
     WHERE shorts < ?6
     RETURNING shorts";

/// Ends a source's wait for a file and forgets its strikes: it said it
/// holds the file, a copy of it checked out, or the author's node named it.
const UNHELD_END: &str =
    "DELETE FROM community_unheld WHERE community = ?1 AND blob = ?2 AND peer = ?3";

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
    /// those are claims now, and those it no longer holds aren't copies,
    /// and it isn't a source of them for a while (`note_unheld`). A claim
    /// ends what it said against the file before, its strikes too. Returns
    /// the files it claims now that it was waiting out a word against.
    pub(crate) fn note_claims(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        asked: &[BlobHash],
        held: &[BlobHash],
        now: i64,
    ) -> Result<usize> {
        if self.claims_doubted(community, peer, now)? {
            return Ok(0);
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        let mut superseded = 0;
        {
            let mut claim = tx.prepare_cached(
                "INSERT INTO community_copies (community, blob, peer, claimed_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(community, blob, peer) DO UPDATE SET claimed_ms = excluded.claimed_ms",
            )?;
            let mut held_now = tx.prepare_cached(
                "DELETE FROM community_unheld
                 WHERE community = ?1 AND blob = ?2 AND peer = ?3 AND until_ms > ?4",
            )?;
            let mut end = tx.prepare_cached(UNHELD_END)?;
            let mut gone = tx.prepare_cached(
                "DELETE FROM community_copies WHERE community = ?1 AND blob = ?2 AND peer = ?3",
            )?;
            let mut said_no = tx.prepare_cached(UNHELD_UPSERT)?;
            let mut unannounced = tx.prepare_cached(
                "DELETE FROM community_announced WHERE community = ?1 AND blob = ?2 AND peer = ?3",
            )?;
            for blob in asked {
                let b = blob.to_string();
                if held.contains(blob) {
                    claim.execute(params![c, b, p, now])?;
                    superseded += held_now.execute(params![c, b, p, now])?;
                    end.execute(params![c, b, p])?;
                } else {
                    gone.execute(params![c, b, p])?;
                    unannounced.execute(params![c, b, p])?;
                    said_no.query_row(
                        params![c, b, p, now, false, UNHELD_FOR_MS, WAIT_LEVELS],
                        |_| Ok(()),
                    )?;
                }
            }
        }
        tx.commit()?;
        Ok(superseded)
    }

    /// A piece of `blob` from `peer` checked out, or it sent part of a
    /// complete, checked download: a confirmed copy at `now`, which ends
    /// what it said against the file before, its strikes too. True if it
    /// was waiting out a word against it.
    pub(crate) fn note_confirmed(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, b, p) = (community.to_string(), blob.to_string(), peer.to_string());
        tx.execute(
            "INSERT INTO community_copies (community, blob, peer, claimed_ms, confirmed_ms)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(community, blob, peer) DO UPDATE SET
                 claimed_ms = excluded.claimed_ms, confirmed_ms = excluded.confirmed_ms",
            params![c, b, p, now],
        )?;
        let superseded = tx.execute(
            "DELETE FROM community_unheld
             WHERE community = ?1 AND blob = ?2 AND peer = ?3 AND until_ms > ?4",
            params![c, b, p, now],
        )?;
        tx.execute(UNHELD_END, params![c, b, p])?;
        tx.commit()?;
        Ok(superseded > 0)
    }

    /// `peer` said at `now` that it doesn't hold `blob` for `community`, or
    /// couldn't be reached for it: it isn't offered as a source of the file
    /// for a while, unless it claims the file, a piece checks out or the
    /// author's node names it meanwhile. The wait grows with each word
    /// against the file that comes after the last wait ended (ADR 0047,
    /// part F): 2 hours, then 4, then 8 each time after. Only the source
    /// order uses this: its claims, its copies and its standing stay as
    /// they were.
    pub(crate) fn note_unheld(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
        why: Unheld,
        now: i64,
    ) -> Result<Strike> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, b, p) = (community.to_string(), blob.to_string(), peer.to_string());
        let again = tx
            .query_row(
                "SELECT until_ms > ?4 FROM community_unheld
                 WHERE community = ?1 AND blob = ?2 AND peer = ?3",
                params![c, b, p, now],
                |r| r.get::<_, bool>(0),
            )
            .optional()?
            .unwrap_or(false);
        // An announced source that says no isn't one any more (ADR 0047,
        // amended 2026-12-13); one out of reach stays, waiting.
        if why == Unheld::SaidNo {
            tx.execute(
                "DELETE FROM community_announced WHERE community = ?1 AND blob = ?2 AND peer = ?3",
                params![c, b, p],
            )?;
        }
        let strikes: i64 = tx.query_row(
            UNHELD_UPSERT,
            params![
                c,
                b,
                p,
                now,
                why == Unheld::Unreachable,
                UNHELD_FOR_MS,
                WAIT_LEVELS
            ],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(Strike {
            strikes: u32::try_from(strikes).unwrap_or(u32::MAX),
            again,
        })
    }

    /// `peer` said at `now` that it doesn't hold `blob` of `community`, a
    /// new post's file this node knows exists: it waits `short_ms`, not
    /// the 2 hours, if it has had fewer than `most` such waits for the file
    /// (ADR 0047, amended 2026-12-11, choice 4). Returns how many it has
    /// had, this one with them, or nothing if they're used up.
    pub(crate) fn note_short_wait(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
        now: i64,
        short_ms: i64,
        most: u32,
    ) -> Result<Option<u32>> {
        if most == 0 {
            return Ok(None);
        }
        let shorts: Option<i64> = self
            .conn()
            .query_row(
                SHORT_UPSERT,
                params![
                    community.to_string(),
                    blob.to_string(),
                    peer.to_string(),
                    now,
                    short_ms,
                    most
                ],
                |r| r.get(0),
            )
            .optional()?;
        Ok(shorts.map(|n| u32::try_from(n).unwrap_or(u32::MAX)))
    }

    /// `peer` announced `blob` of `community` at `now` (ADR 0047, amended
    /// 2026-12-13): its wait for the file after a no ends, so it's asked,
    /// but its strikes stay, so a false announcement makes the next wait
    /// longer. True if it was waiting.
    pub(crate) fn end_unheld_on_announce(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        Ok(self.conn().execute(
            "UPDATE community_unheld SET until_ms = ?4
             WHERE community = ?1 AND blob = ?2 AND peer = ?3 AND until_ms > ?4",
            params![
                community.to_string(),
                blob.to_string(),
                peer.to_string(),
                now
            ],
        )? > 0)
    }

    /// The author's node named `hosts` as holders of `blob` (ADR 0047, part
    /// E): their waits for it end, and their strikes go (part F). Returns
    /// how many were waiting.
    pub(crate) fn end_unheld(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        hosts: &[EndpointId],
        now: i64,
    ) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, b) = (community.to_string(), blob.to_string());
        let mut ended = 0;
        {
            let mut waiting = tx.prepare_cached(
                "DELETE FROM community_unheld
                 WHERE community = ?1 AND blob = ?2 AND peer = ?3 AND until_ms > ?4",
            )?;
            let mut end = tx.prepare_cached(UNHELD_END)?;
            for h in hosts {
                let h = h.to_string();
                ended += waiting.execute(params![c, b, h, now])?;
                end.execute(params![c, b, h])?;
            }
        }
        tx.commit()?;
        Ok(ended)
    }

    /// An author is back: a post or profile of hers published at
    /// `back_ms` came. What was noted against her node's endpoints
    /// `endpoints` before then, for every file, goes: their waits end and
    /// their strikes are forgotten (ADR 0047, part F). Returns how many
    /// were waiting at `now`.
    pub(crate) fn end_unheld_of(
        &self,
        endpoints: &[EndpointId],
        back_ms: i64,
        now: i64,
    ) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let mut ended = 0;
        {
            let mut waiting = tx.prepare_cached(
                "DELETE FROM community_unheld WHERE peer = ?1 AND at_ms < ?2 AND until_ms > ?3",
            )?;
            let mut end =
                tx.prepare_cached("DELETE FROM community_unheld WHERE peer = ?1 AND at_ms < ?2")?;
            for e in endpoints {
                let e = e.to_string();
                ended += waiting.execute(params![e, back_ms, now])?;
                end.execute(params![e, back_ms])?;
            }
        }
        tx.commit()?;
        Ok(ended)
    }

    /// What this node knows at `now` of each peer's copy of `blob` in
    /// `community` that it has heard anything of: to pick the file's
    /// sources by (ADR 0047 §4.4, amended 2026-12-07).
    pub(crate) fn source_evidence(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<HashMap<EndpointId, Evidence>> {
        let (c, b) = (community.to_string(), blob.to_string());
        let mut known: HashMap<EndpointId, Evidence> = HashMap::new();
        let rows: Vec<(String, i64, Option<i64>)> = {
            let conn = self.conn();
            let mut copies = conn.prepare_cached(
                "SELECT peer, claimed_ms, confirmed_ms FROM community_copies
                 WHERE community = ?1 AND blob = ?2",
            )?;
            copies
                .query_map(params![c, b], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        for (peer, claimed, confirmed) in rows {
            let e = known.entry(peer.parse()?).or_default();
            e.claimed_ms = Some(claimed);
            e.confirmed_ms = confirmed;
        }
        for (peer, at) in self.announced_sources(community, blob, now)? {
            known.entry(peer).or_default().announced_ms = Some(at);
        }
        // The connection is free again: `unheld_peers` takes it.
        for peer in self.unheld_peers(community, blob, now)? {
            known.entry(peer).or_default().unheld = true;
        }
        Ok(known)
    }

    /// The peers waiting at `now` out a word that they don't hold `blob`
    /// for `community`, or a failure to reach them for it, with no claim,
    /// confirmation or naming since.
    pub(crate) fn unheld_peers(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        now: i64,
    ) -> Result<HashSet<EndpointId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT peer FROM community_unheld
             WHERE community = ?1 AND blob = ?2 AND until_ms > ?3",
        )?;
        let rows = stmt
            .query_map(params![community.to_string(), blob.to_string(), now], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|p| Ok(p.parse()?)).collect()
    }

    /// When `peer` last claimed `blob` for `community`, if it does.
    #[cfg(any(test, feature = "community-fixtures"))]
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

    /// Each file of `community` with copies elsewhere confirmed in the last
    /// 7 days at `now`, and how many: this node's estimate, for `osp-sim`.
    pub(crate) fn confirmed_copies_by_file(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<Vec<(BlobHash, usize)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT blob, COUNT(*) FROM community_copies
             WHERE community = ?1 AND confirmed_ms >= ?2 GROUP BY blob",
        )?;
        let rows = stmt
            .query_map(
                params![community.to_string(), now - CONFIRMED_FOR_MS],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(blob, n)| Ok((blob.parse()?, n.max(0) as usize)))
            .collect()
    }

    /// The files this node holds for `community`, the most copies
    /// confirmed elsewhere at `now` first, at random among equals: the
    /// order copies are let go in.
    pub(crate) fn held_for(&self, community: &CommunityId, now: i64) -> Result<Vec<File>> {
        let conn = self.conn();
        let sql = format!(
            "SELECT b.hash, b.size, {} AS copies
             FROM holds h JOIN blobs b ON b.hash = h.hash
             WHERE h.kind = 'community' AND h.post = ?1 AND {NOT_OWN}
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

    /// Bytes of the files this node holds for `community`.
    pub(crate) fn community_held_bytes(&self, community: &CommunityId) -> Result<u64> {
        let held: i64 = self.conn().query_row(
            &format!(
                "SELECT COALESCE(SUM(b.size), 0) FROM holds h JOIN blobs b ON b.hash = h.hash
                 WHERE h.kind = 'community' AND h.post = ?1 AND {NOT_OWN}"
            ),
            params![community.to_string()],
            |r| r.get(0),
        )?;
        Ok(held.max(0) as u64)
    }

    /// Of the files `community`'s live records use, how many this node
    /// holds for it.
    pub(crate) fn community_files_held(&self, community: &CommunityId) -> Result<u64> {
        let held: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM (
                 SELECT m.blob FROM community_media m
                 WHERE m.community = ?1
                   AND EXISTS (SELECT 1 FROM holds h
                               WHERE h.hash = m.blob AND h.kind = 'community'
                                 AND h.post = m.community)
                 GROUP BY m.blob)",
            params![community.to_string()],
            |r| r.get(0),
        )?;
        Ok(held.max(0) as u64)
    }

    /// Lets go of this node's copy of `blob` for `community`: its hold.
    /// Returns the file if no hold keeps it now, so its bytes may go.
    pub(crate) fn release_community_file(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<Option<BlobHash>> {
        Ok(self.release_community_copy(community, blob)?.1)
    }

    /// As `release_community_file`, and first whether the community held
    /// it until now: false if it had gone already, so it made no room.
    pub(crate) fn release_community_copy(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<(bool, Option<BlobHash>)> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, b) = (community.to_string(), blob.to_string());
        // The author's own files stay, whatever let go of them.
        let dropped = tx.execute(
            "DELETE FROM holds WHERE kind = 'community' AND post = ?1 AND hash = ?2
               AND NOT EXISTS (SELECT 1 FROM holds o WHERE o.hash = ?2 AND o.kind = 'own')",
            params![c, b],
        )?;
        let freed = dropped > 0 && !refresh_class(&tx, &b)?;
        tx.commit()?;
        Ok((dropped > 0, freed.then_some(*blob)))
    }

    /// Forgets what no longer counts at `now`: claims and confirmations
    /// over 7 days old or of files the community neither uses nor holds,
    /// words against a copy past their week, and doubts that have ended.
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
            "DELETE FROM community_unheld WHERE at_ms < ?1",
            params![now - STRIKES_KEPT_MS],
        )?;
        tx.execute(
            "DELETE FROM community_doubted WHERE until_ms <= ?1",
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

    /// Copies of `f` confirmed elsewhere for `c` at `now`.
    fn confirmed(db: &Db, c: &CommunityId, f: &BlobHash, now: i64) -> usize {
        db.confirmed_copies_by_file(c, now)
            .unwrap()
            .into_iter()
            .find(|(b, _)| b == f)
            .map_or(0, |(_, n)| n)
    }

    /// A claim isn't a confirmed copy; a checked download is, for 7 days,
    /// and the peer saying it no longer holds the file ends it.
    #[test]
    fn only_a_checked_download_confirms_a_copy() {
        let (_dir, db) = temp_db();
        let (c, f) = (community(1), blob(1));
        db.note_claims(&c, &peer(1), &[f, blob(2)], &[f], T0)
            .unwrap();
        db.note_claims(&c, &peer(2), &[f], &[f], T0).unwrap();
        assert_eq!(confirmed(&db, &c, &f, T0), 0);
        db.note_confirmed(&c, &f, &peer(1), T0).unwrap();
        assert_eq!(confirmed(&db, &c, &f, T0), 1);
        assert_eq!(confirmed(&db, &c, &f, T0 + CONFIRMED_FOR_MS + 1), 0);
        // Another community's copies are its own.
        assert_eq!(confirmed(&db, &community(2), &f, T0), 0);
        // Saying it no longer holds it ends a copy.
        db.note_claims(&c, &peer(1), &[f], &[], T0).unwrap();
        assert_eq!(confirmed(&db, &c, &f, T0), 0);
    }

    /// A peer's word against its copy of a file (ADR 0047 §4.4, amended
    /// 2026-12-07) lasts `UNHELD_FOR_MS`, unless a claim or a confirmation
    /// comes after it; a fresh word outweighs an older confirmation. It
    /// changes no copy count, and pruning takes it a week after.
    #[test]
    fn a_word_against_a_copy_lasts_until_a_claim_or_a_confirmation() {
        let (_dir, db) = temp_db();
        let (c, f) = (community(1), blob(1));
        let unheld = |at: i64| db.unheld_peers(&c, &f, at).unwrap();
        // Peer 1 answers `have` without it.
        assert_eq!(db.note_claims(&c, &peer(1), &[f], &[], T0).unwrap(), 0);
        assert_eq!(unheld(T0), HashSet::from([peer(1)]));
        assert!(db.source_evidence(&c, &f, T0).unwrap()[&peer(1)].unheld);
        assert!(unheld(T0 + UNHELD_FOR_MS + 1).is_empty(), "it grows old");
        // A claim after it ends it at once.
        assert_eq!(db.note_claims(&c, &peer(1), &[f], &[f], T0 + 1).unwrap(), 1);
        assert!(unheld(T0 + 1).is_empty());
        let e = db.source_evidence(&c, &f, T0 + 1).unwrap()[&peer(1)];
        assert_eq!((e.claimed_ms, e.unheld), (Some(T0 + 1), false));
        // Peer 2's copy was confirmed; then a fetch couldn't reach it.
        assert!(!db.note_confirmed(&c, &f, &peer(2), T0).unwrap());
        db.note_unheld(&c, &f, &peer(2), Unheld::Unreachable, T0 + 5)
            .unwrap();
        let e = db.source_evidence(&c, &f, T0 + 5).unwrap()[&peer(2)];
        assert_eq!((e.confirmed_ms, e.unheld), (Some(T0), true));
        // The copy still counts: only the source order uses the word.
        assert_eq!(confirmed(&db, &c, &f, T0 + 5), 1);
        // A piece that checks out after it ends it.
        assert!(db.note_confirmed(&c, &f, &peer(2), T0 + 6).unwrap());
        assert!(unheld(T0 + 6).is_empty());
        // A fetch's no, then pruning once it's old.
        db.note_unheld(&c, &f, &peer(3), Unheld::SaidNo, T0 + 7)
            .unwrap();
        let rows = |db: &Db| -> i64 {
            db.conn()
                .query_row("SELECT COUNT(*) FROM community_unheld", [], |r| r.get(0))
                .unwrap()
        };
        assert!(rows(&db) >= 1);
        db.prune_copies(T0 + 7 + UNHELD_FOR_MS + 1).unwrap();
        assert!(rows(&db) >= 1, "its strikes are kept after its wait");
        db.prune_copies(T0 + 7 + STRIKES_KEPT_MS + 1).unwrap();
        assert_eq!(rows(&db), 0);
    }

    /// Short waits (ADR 0047, amended 2026-12-11): a source gets at most
    /// so many for a file, each its set length, and they count no strike:
    /// the first ordinary wait after them, and after a strike before them,
    /// is the one its strikes say.
    #[test]
    fn a_source_gets_a_few_short_waits_for_a_file() {
        let (_dir, db) = temp_db();
        let (c, f, g) = (community(1), blob(1), blob(2));
        let h = HAVE_EVERY_MS;
        let short = |p: u8, b: &BlobHash, at: i64| {
            db.note_short_wait(&c, b, &peer(p), at, h / 4, 2).unwrap()
        };
        let no = |p: u8, b: &BlobHash, at: i64| {
            db.note_unheld(&c, b, &peer(p), Unheld::SaidNo, at)
                .unwrap()
                .strikes
        };
        let waiting = |b: &BlobHash, at: i64| db.unheld_peers(&c, b, at).unwrap();
        assert_eq!(short(1, &f, T0), Some(1));
        assert!(waiting(&f, T0 + h / 4 - 1).contains(&peer(1)));
        assert!(waiting(&f, T0 + h / 4).is_empty());
        assert_eq!(short(1, &f, T0 + h), Some(2));
        assert_eq!(short(1, &f, T0 + 2 * h), None, "only 2 for one file");
        // The first ordinary wait after them is a first one: 2 hours.
        assert_eq!(no(1, &f, T0 + 2 * h), 1);
        assert!(waiting(&f, T0 + 4 * h - 1).contains(&peer(1)));
        assert!(waiting(&f, T0 + 4 * h).is_empty());
        // A strike before them stays: the next is a second, 4 hours.
        assert_eq!(no(2, &g, T0), 1);
        assert_eq!(short(2, &g, T0 + 2 * h), Some(1));
        assert_eq!(no(2, &g, T0 + 3 * h), 2);
        assert!(waiting(&g, T0 + 7 * h - 1).contains(&peer(2)));
        assert!(
            db.note_short_wait(&c, &g, &peer(3), T0, h, 0)
                .unwrap()
                .is_none()
        );
    }

    /// A source's wait for one file grows with each word against it that
    /// comes once its wait is over (ADR 0047, part F): 2 hours, then 4,
    /// then 8, and 8 each time after. A word while it waits starts the same
    /// wait again. Its wait for another file, and another source's for this
    /// one, are their own. A claim, a confirmation or the author's node
    /// naming it ends the wait and forgets the strikes; so does the
    /// author's return, for every file of her node.
    #[test]
    fn a_sources_wait_for_a_file_grows_with_each_no() {
        let (_dir, db) = temp_db();
        let (c, f, g) = (community(1), blob(1), blob(2));
        let h = HAVE_EVERY_MS;
        let no = |p: u8, b: &BlobHash, at: i64| {
            db.note_unheld(&c, b, &peer(p), Unheld::Unreachable, at)
                .unwrap()
                .strikes
        };
        let waiting = |b: &BlobHash, at: i64| db.unheld_peers(&c, b, at).unwrap();
        assert_eq!(no(1, &f, T0), 1);
        assert!(waiting(&f, T0 + 2 * h - 1).contains(&peer(1)));
        assert!(waiting(&f, T0 + 2 * h).is_empty());
        // Asked again once its wait ended: a second no waits 4 hours.
        let t = T0 + 2 * h;
        assert_eq!(no(1, &f, t), 2);
        assert!(waiting(&f, t + 4 * h - 1).contains(&peer(1)));
        assert!(waiting(&f, t + 4 * h).is_empty());
        // A word while it waits starts the same wait again, no strike.
        let again = db
            .note_unheld(&c, &f, &peer(1), Unheld::SaidNo, t + h)
            .unwrap();
        assert_eq!(
            again,
            Strike {
                strikes: 2,
                again: true
            }
        );
        assert!(waiting(&f, t + 5 * h - 1).contains(&peer(1)));
        let t = t + 5 * h;
        assert_eq!(no(1, &f, t), 3);
        assert!(waiting(&f, t + 8 * h - 1).contains(&peer(1)));
        let t = t + 8 * h;
        assert_eq!(no(1, &f, t), 4);
        assert!(waiting(&f, t + 8 * h - 1).contains(&peer(1)));
        assert!(waiting(&f, t + 8 * h).is_empty(), "8 hours each time after");
        // Its own wait for another file; another source's for this one.
        assert_eq!(no(1, &g, t), 1);
        assert_eq!(no(2, &f, t), 1);
        assert!(waiting(&g, t + 2 * h).is_empty());
        // A claim ends the wait and forgets the strikes.
        assert_eq!(db.note_claims(&c, &peer(1), &[f], &[f], t + 1).unwrap(), 1);
        assert_eq!(waiting(&f, t + 1), HashSet::from([peer(2)]));
        assert_eq!(no(1, &f, t + 2), 1);
        // So does a confirmation, and the author's node naming it.
        assert!(db.note_confirmed(&c, &f, &peer(1), t + 3).unwrap());
        assert_eq!(no(1, &f, t + 4), 1);
        assert_eq!(db.end_unheld(&c, &f, &[peer(1)], t + 5).unwrap(), 1);
        assert_eq!(no(1, &f, t + 6), 1);
        // The author back, with a post published after those words: her
        // node waits for no file. A word after her post stands.
        assert_eq!(no(3, &g, t + 8), 1);
        assert_eq!(
            db.end_unheld_of(&[peer(1), peer(3)], t + 7, t + 9).unwrap(),
            2
        );
        assert_eq!(waiting(&g, t + 9), HashSet::from([peer(3)]));
        assert_eq!(waiting(&f, t + 9), HashSet::from([peer(2)]));
        assert_eq!(no(1, &g, t + 10), 1);
    }

    /// A doubted peer's claims go and aren't taken for 7 days.
    #[test]
    fn a_doubted_peer_is_unheard() {
        let (_dir, db) = temp_db();
        let (c, f) = (community(1), blob(1));
        db.note_confirmed(&c, &f, &peer(1), T0).unwrap();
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
}
