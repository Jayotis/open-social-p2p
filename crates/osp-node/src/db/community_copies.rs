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

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};
use rusqlite::{OptionalExtension, params};

use super::{Db, community_holds::NOT_OWN, day_of, refresh_class};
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

/// Which estimating allowance refused a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spent {
    /// The node has had its 600 today.
    Node,
    /// The file has had its 2 today.
    File,
}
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
    /// It said it doesn't hold it: a `have` answer without it, a piece
    /// check it couldn't back, or a fetch it said it doesn't host.
    SaidNo,
    /// A piece check or a fetch couldn't reach it.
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

    /// When `peer`'s copy of `blob` for `community` was last confirmed, if
    /// it was and the copy is still known.
    pub(crate) fn confirmed_at(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        peer: &EndpointId,
    ) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT confirmed_ms FROM community_copies
                 WHERE community = ?1 AND blob = ?2 AND peer = ?3",
                params![community.to_string(), blob.to_string(), peer.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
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
    /// node holds for it, those in `first` first, at random otherwise: what
    /// to ask a peer `have` about. `first` is empty under variant A; ADR
    /// 0051's B to E put the unresolved files there.
    pub(crate) fn files_to_ask(
        &self,
        community: &CommunityId,
        limit: usize,
        first: &HashSet<BlobHash>,
    ) -> Result<Vec<BlobHash>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT blob FROM (
                 SELECT blob FROM community_media WHERE community = ?1
                 UNION
                 SELECT hash FROM holds WHERE kind = 'community' AND post = ?1)
             ORDER BY random() LIMIT ?2",
        )?;
        let all = if first.is_empty() {
            limit
        } else {
            usize::MAX >> 1
        };
        let rows = stmt
            .query_map(params![community.to_string(), all as i64], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut files: Vec<BlobHash> =
            rows.into_iter().map(|b| b.parse()).collect::<Result<_>>()?;
        // Stable: those first stay at random among themselves.
        files.sort_by_key(|b| !first.contains(b));
        files.truncate(limit);
        Ok(files)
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
    ///
    /// Only what the day's budget could still check: none once the node
    /// has had its 600, and no file that has had its 2. This runs every
    /// round, so its cost follows the community's claims once over:
    /// copies are counted a file at a time, and sizes looked up a file at
    /// a time, not for each claim.
    pub(crate) fn claims_to_check(
        &self,
        community: &CommunityId,
        now: i64,
        limit: usize,
    ) -> Result<Vec<(BlobHash, u64, EndpointId)>> {
        let conn = self.conn();
        let day = day_of(now);
        let spent: i64 = conn.query_row(
            "SELECT COALESCE(SUM(count), 0) FROM community_checks WHERE day = ?1",
            params![day],
            |r| r.get(0),
        )?;
        if spent >= CHECKS_A_DAY {
            return Ok(Vec::new());
        }
        let mut stmt = conn.prepare_cached(
            "WITH due AS (
                 SELECT k.blob, k.peer, k.confirmed_ms FROM community_copies k
                 WHERE k.community = ?1 AND (k.confirmed_ms IS NULL OR k.confirmed_ms < ?3)
                   AND NOT EXISTS (SELECT 1 FROM community_checks x
                                   WHERE x.day = ?5 AND x.blob = k.blob AND x.count >= ?6)),
             files AS MATERIALIZED (
                 SELECT f.blob,
                     COALESCE((SELECT size FROM blobs WHERE hash = f.blob),
                              (SELECT MAX(size) FROM community_media m
                               WHERE m.community = ?1 AND m.blob = f.blob)) AS size,
                     (SELECT COUNT(*) FROM community_copies c
                      WHERE c.community = ?1 AND c.blob = f.blob AND c.confirmed_ms >= ?2)
                         AS copies
                 FROM (SELECT DISTINCT blob FROM due) f)
             SELECT due.blob, files.size, due.peer
             FROM due JOIN files ON files.blob = due.blob
             WHERE files.size IS NOT NULL
             ORDER BY files.copies, due.confirmed_ms IS NOT NULL, random() LIMIT ?4",
        )?;
        let rows = stmt
            .query_map(
                params![
                    community.to_string(),
                    now - CONFIRMED_FOR_MS,
                    now - RECHECK_AFTER_MS,
                    limit as i64,
                    day,
                    CHECKS_PER_FILE_A_DAY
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
    #[cfg(test)]
    pub(crate) fn take_estimate_check(&self, blob: &BlobHash, now: i64) -> Result<bool> {
        Ok(self.take_estimate_check_or_spent(blob, now)?.is_none())
    }

    /// `take_estimate_check`, saying which allowance was spent if refused:
    /// the node's first.
    pub(crate) fn take_estimate_check_or_spent(
        &self,
        blob: &BlobHash,
        now: i64,
    ) -> Result<Option<Spent>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let day = day_of(now);
        let (node, file): (i64, i64) = tx.query_row(
            "SELECT COALESCE(SUM(count), 0), COALESCE(SUM(CASE WHEN blob = ?2 THEN count END), 0)
             FROM community_checks WHERE day = ?1",
            params![day, blob.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if node >= CHECKS_A_DAY {
            return Ok(Some(Spent::Node));
        }
        if file >= CHECKS_PER_FILE_A_DAY {
            return Ok(Some(Spent::File));
        }
        tx.execute(
            "INSERT INTO community_checks (day, blob, count) VALUES (?1, ?2, 1)
             ON CONFLICT(day, blob) DO UPDATE SET count = count + 1",
            params![day, blob.to_string()],
        )?;
        tx.commit()?;
        Ok(None)
    }

    /// For the diagnostic, as `claims_to_check` meets the allowance at
    /// `now`: the files of `community` with a claim due a check, the files
    /// among them that have had their 2 today, and whether the node has had
    /// its 600. Files left out before any check is chosen.
    pub(crate) fn checks_left_out(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<(u64, u64, bool)> {
        let conn = self.conn();
        let day = day_of(now);
        let spent: i64 = conn.query_row(
            "SELECT COALESCE(SUM(count), 0) FROM community_checks WHERE day = ?1",
            params![day],
            |r| r.get(0),
        )?;
        let (due, at_two): (i64, i64) = conn.query_row(
            "WITH due AS (
                 SELECT DISTINCT blob FROM community_copies
                 WHERE community = ?1 AND (confirmed_ms IS NULL OR confirmed_ms < ?2))
             SELECT COUNT(*), COALESCE(SUM(EXISTS (
                 SELECT 1 FROM community_checks x
                 WHERE x.day = ?3 AND x.blob = due.blob AND x.count >= ?4)), 0)
             FROM due",
            params![
                community.to_string(),
                now - RECHECK_AFTER_MS,
                day,
                CHECKS_PER_FILE_A_DAY
            ],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((due as u64, at_two as u64, spent >= CHECKS_A_DAY))
    }

    /// The estimating checks this node has had in the UTC day of `now`, and
    /// the files that have had their 2: for `osp-sim`.
    pub(crate) fn estimate_checks_today(&self, now: i64) -> Result<(u64, u64)> {
        let (spent, files): (i64, i64) = self.conn().query_row(
            "SELECT COALESCE(SUM(count), 0), COALESCE(SUM(count >= ?2), 0)
             FROM community_checks WHERE day = ?1",
            params![day_of(now), CHECKS_PER_FILE_A_DAY],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((spent as u64, files as u64))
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

    /// What `community` holds and what it wants at `now`, in bytes: what it
    /// holds, and with it the files it would fetch, those under `target`
    /// copies elsewhere: the files' part of ADR 0047 §4.5's want.
    pub(crate) fn community_wants(
        &self,
        community: &CommunityId,
        now: i64,
        target: usize,
    ) -> Result<(u64, u64)> {
        let held = self.community_held_bytes(community)?;
        let wanted: u64 = self
            .wanted_by_scarcity(community, now, target, i64::MAX as usize)?
            .iter()
            .map(|f| f.size)
            .sum();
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
             WHERE h.kind = 'community' AND h.post = ?1 AND {NOT_OWN}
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
                 WHERE h.kind = 'community' AND h.post = ?1 AND {NOT_OWN}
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

    /// `blob`, waiting to be let go from `community`, is due at `due`
    /// instead.
    pub(crate) fn postpone_release(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
        due: i64,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE community_releases SET due_ms = ?3
             WHERE community = ?1 AND blob = ?2 AND due_ms IS NOT NULL",
            params![community.to_string(), blob.to_string(), due],
        )?;
        Ok(())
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
               AND NOT EXISTS (SELECT 1 FROM holds o WHERE o.hash = ?2
                               AND o.kind IN ('own', 'to_post'))",
            params![c, b],
        )?;
        tx.execute(
            "DELETE FROM community_releases WHERE community = ?1 AND blob = ?2",
            params![c, b],
        )?;
        let freed = dropped > 0 && !refresh_class(&tx, &b)?;
        tx.commit()?;
        Ok((dropped > 0, freed.then_some(*blob)))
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
            "DELETE FROM community_unheld WHERE at_ms < ?1",
            params![now - STRIKES_KEPT_MS],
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
        assert_eq!(db.copies_elsewhere(&c, &f, T0 + 5).unwrap(), 1);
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

    /// What the diagnostic reads of the allowance (P12 4.6, run E): the
    /// files due a check, those that had their 2, whether the node had its
    /// 600, and which allowance refused a check. It changes nothing.
    #[test]
    fn the_allowance_says_what_it_left_out_and_why() {
        let (_dir, db) = temp_db();
        let c = community(1);
        for n in 1..=3 {
            db.note_claims(&c, &peer(1), &[blob(n)], &[blob(n)], T0)
                .unwrap();
        }
        db.note_confirmed(&c, &blob(3), &peer(2), T0).unwrap();
        assert_eq!(db.checks_left_out(&c, T0).unwrap(), (3, 0, false));
        assert_eq!(db.take_estimate_check_or_spent(&blob(1), T0).unwrap(), None);
        assert_eq!(db.take_estimate_check_or_spent(&blob(1), T0).unwrap(), None);
        assert_eq!(
            db.take_estimate_check_or_spent(&blob(1), T0).unwrap(),
            Some(Spent::File)
        );
        assert_eq!(db.checks_left_out(&c, T0).unwrap(), (3, 1, false));
        assert_eq!(db.estimate_checks_today(T0).unwrap(), (2, 1));
        let mut i = 0u16;
        loop {
            let b = BlobHash::from_bytes(blake3::hash(&i.to_le_bytes()).into());
            i += 1;
            match db.take_estimate_check_or_spent(&b, T0).unwrap() {
                None | Some(Spent::File) => {}
                Some(Spent::Node) => break,
            }
        }
        assert_eq!(db.checks_left_out(&c, T0).unwrap(), (3, 1, true));
        assert_eq!(db.estimate_checks_today(T0).unwrap().0, CHECKS_A_DAY as u64);
        assert_eq!(db.estimate_checks_today(T0 + DAY_MS).unwrap(), (0, 0));
        assert_eq!(
            db.checks_left_out(&c, T0 + DAY_MS).unwrap(),
            (3, 0, false),
            "a new UTC day"
        );
        assert_eq!(db.confirmed_copies_by_file(&c, T0).unwrap(), [(blob(3), 1)]);
        assert_eq!(
            db.confirmed_copies_by_file(&c, T0 + CONFIRMED_FOR_MS + 1)
                .unwrap(),
            []
        );
    }

    /// `blob` is one of `community`'s files, of `size`, as its records give.
    fn media(db: &Db, c: &CommunityId, b: &BlobHash, size: i64) {
        db.conn()
            .execute(
                "INSERT INTO community_media (record, community, blob, size)
                 VALUES (?1, ?2, ?3, ?4)",
                params![format!("r{b}"), c.to_string(), b.to_string(), size],
            )
            .unwrap();
    }

    /// Each claim's place in the order: its file's confirmed copies, and
    /// whether it was ever confirmed.
    fn keys(
        db: &Db,
        c: &CommunityId,
        now: i64,
        claims: &[(BlobHash, u64, EndpointId)],
    ) -> Vec<(usize, bool)> {
        claims
            .iter()
            .map(|(b, _, p)| {
                let confirmed: Option<i64> = db
                    .conn()
                    .query_row(
                        "SELECT confirmed_ms FROM community_copies
                         WHERE community = ?1 AND blob = ?2 AND peer = ?3",
                        params![c.to_string(), b.to_string(), p.to_string()],
                        |r| r.get(0),
                    )
                    .unwrap();
                (db.copies_elsewhere(c, b, now).unwrap(), confirmed.is_some())
            })
            .collect()
    }

    /// The query as it was before 2026-12-07, one count and size lookup a
    /// claim: the reference the new one keeps the order of, and what the
    /// benchmark compares it with.
    fn claims_to_check_before(
        db: &Db,
        c: &CommunityId,
        now: i64,
        limit: usize,
    ) -> Vec<(BlobHash, u64, EndpointId)> {
        let conn = db.conn();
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
        let mut stmt = conn.prepare(&sql).unwrap();
        stmt.query_map(
            params![
                c.to_string(),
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
        )
        .unwrap()
        .map(|r| {
            let (b, s, p) = r.unwrap();
            (b.parse().unwrap(), s as u64, p.parse().unwrap())
        })
        .collect()
    }

    /// A community of `files` files, each claimed by `peers` peers: some
    /// claims never confirmed, some confirmed over a day ago (due again),
    /// some confirmed within the day (not due), mixed by a fixed seed so
    /// files have different confirmed copies.
    fn claims_world(db: &Db, c: &CommunityId, files: u32, peers: u32, seed: u64) {
        let mut x = seed | 1;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        for f in 0..files {
            let b = BlobHash::from_bytes(blake3::hash(&f.to_le_bytes()).into());
            tx.execute(
                "INSERT INTO community_media (record, community, blob, size)
                 VALUES (?1, ?2, ?3, 1000)",
                params![format!("r{f}"), c.to_string(), b.to_string()],
            )
            .unwrap();
            for p in 0..peers {
                let peer =
                    iroh::SecretKey::from_bytes(blake3::hash(&p.to_le_bytes()).as_bytes()).public();
                let confirmed = match next() % 3 {
                    0 => None,
                    1 => Some(T0 - 2 * DAY_MS),
                    _ => Some(T0 - DAY_MS / 2),
                };
                tx.execute(
                    "INSERT INTO community_copies (community, blob, peer, claimed_ms, confirmed_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        c.to_string(),
                        b.to_string(),
                        peer.to_string(),
                        T0 - DAY_MS,
                        confirmed
                    ],
                )
                .unwrap();
            }
        }
        tx.commit().unwrap();
    }

    /// Claims due a check: the files with the fewest confirmed copies
    /// first, then claims never confirmed; none confirmed within the day,
    /// none of a file with no size to check it by.
    #[test]
    fn claims_are_checked_scarcest_and_never_confirmed_first() {
        let (_dir, db) = temp_db();
        let c = community(1);
        for b in 1..=3 {
            media(&db, &c, &blob(b), 10);
        }
        // File 1: 2 copies confirmed within the day, a claim confirmed 2
        // days ago, and one never confirmed. File 2: no copies, a claim
        // confirmed 2 days ago and one never confirmed. File 3: one copy.
        // File 4 has no size.
        for p in [1, 2] {
            db.note_confirmed(&c, &blob(1), &peer(p), T0).unwrap();
        }
        db.note_confirmed(&c, &blob(1), &peer(3), T0 - 2 * DAY_MS)
            .unwrap();
        db.note_confirmed(&c, &blob(2), &peer(3), T0 - 2 * DAY_MS)
            .unwrap();
        db.note_confirmed(&c, &blob(3), &peer(1), T0).unwrap();
        for b in [1, 2, 4] {
            db.note_claims(&c, &peer(4), &[blob(b)], &[blob(b)], T0)
                .unwrap();
        }
        let got: Vec<(BlobHash, EndpointId)> = db
            .claims_to_check(&c, T0, 10)
            .unwrap()
            .into_iter()
            .map(|(b, size, p)| {
                assert_eq!(size, 10);
                (b, p)
            })
            .collect();
        // File 2's 2 claims have no confirmed copies behind them; file 1's
        // have 2 (the claim confirmed 2 days ago counts for 7). The
        // never-confirmed one first in each.
        assert_eq!(
            got,
            [
                (blob(2), peer(4)),
                (blob(2), peer(3)),
                (blob(1), peer(4)),
                (blob(1), peer(3)),
            ]
        );
        assert_eq!(db.claims_to_check(&c, T0, 1).unwrap().len(), 1);
        // Another community's claims are its own.
        assert!(
            db.claims_to_check(&community(2), T0, 10)
                .unwrap()
                .is_empty()
        );
    }

    /// No claim of a file that has had its 2 checks today, and none at all
    /// once the node has had its 600; the next day they're due again.
    #[test]
    fn claims_to_check_stay_within_the_days_budget() {
        let (_dir, db) = temp_db();
        let c = community(1);
        for b in [1, 2] {
            media(&db, &c, &blob(b), 10);
            db.note_claims(&c, &peer(1), &[blob(b)], &[blob(b)], T0)
                .unwrap();
        }
        assert!(db.take_estimate_check(&blob(1), T0).unwrap());
        // One check left for file 1: still due.
        assert_eq!(db.claims_to_check(&c, T0, 10).unwrap().len(), 2);
        assert!(db.take_estimate_check(&blob(1), T0).unwrap());
        let due: Vec<BlobHash> = db
            .claims_to_check(&c, T0, 10)
            .unwrap()
            .into_iter()
            .map(|(b, _, _)| b)
            .collect();
        assert_eq!(due, [blob(2)]);
        let mut i = 0u16;
        while db.claims_to_check(&c, T0, 10).unwrap().len() == 1 {
            let b = BlobHash::from_bytes(blake3::hash(&i.to_le_bytes()).into());
            db.take_estimate_check(&b, T0).unwrap();
            i += 1;
        }
        assert_eq!(
            db.conn()
                .query_row(
                    "SELECT SUM(count) FROM community_checks WHERE day = ?1",
                    params![day_of(T0)],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            CHECKS_A_DAY
        );
        assert_eq!(db.claims_to_check(&c, T0 + DAY_MS, 10).unwrap().len(), 2);
    }

    /// With no checks spent, the order is the one before 2026-12-07: the
    /// same files' copies and the same confirmed or not, claim by claim,
    /// over a mixed world, whole and for one round's 16.
    #[test]
    fn claims_to_check_keeps_the_order_it_had() {
        let (_dir, db) = temp_db();
        let c = community(1);
        claims_world(&db, &c, 40, 12, 7);
        for limit in [16, 10_000] {
            let new = db.claims_to_check(&c, T0, limit).unwrap();
            let old = claims_to_check_before(&db, &c, T0, limit);
            assert_eq!(new.len(), old.len());
            assert_eq!(keys(&db, &c, T0, &new), keys(&db, &c, T0, &old));
            let mut a = new.clone();
            let mut b = old.clone();
            a.sort();
            b.sort();
            if limit == 10_000 {
                assert_eq!(a, b);
            }
        }
        // At random among equals: two whole lists aren't the same order.
        let one = db.claims_to_check(&c, T0, 10_000).unwrap();
        assert!((0..5).any(|_| db.claims_to_check(&c, T0, 10_000).unwrap() != one));
    }

    /// The cost of a round's pick as a community's claims grow, before
    /// and after 2026-12-07. Run in release:
    /// `cargo test -p osp-node --release claims_to_check_scales -- --ignored --nocapture`
    #[test]
    #[ignore = "a benchmark: prints times, run by hand"]
    fn claims_to_check_scales() {
        println!("| Files | Claims | Before (ms a pick) | Now (ms a pick) |");
        println!("| --- | --- | --- | --- |");
        for (files, peers) in [(30, 10), (120, 25), (240, 50), (480, 100), (960, 100)] {
            let (_dir, db) = temp_db();
            let c = community(1);
            claims_world(&db, &c, files, peers, 11);
            let time = |f: &dyn Fn()| {
                let runs = 20;
                let start = std::time::Instant::now();
                for _ in 0..runs {
                    f();
                }
                start.elapsed().as_secs_f64() * 1000.0 / runs as f64
            };
            let before = time(&|| {
                claims_to_check_before(&db, &c, T0, 16);
            });
            let now = time(&|| {
                db.claims_to_check(&c, T0, 16).unwrap();
            });
            println!("| {files} | {} | {before:.2} | {now:.2} |", files * peers);
        }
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
