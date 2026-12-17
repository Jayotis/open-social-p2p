//! One budget (ADR 0047 §4.5): what a community's records take of the
//! community budget, and removing them when it's short.
//!
//! **Essential records** are those others are checked against: the founding
//! record, deletes, the owner's own declarations, and any record a kept
//! record depends on (`community_deps`). The rest are ordinary.
//!
//! **Removing records** (`remove_ordinary_records`): only ordinary ones, and
//! none a kept record depends on; others' before the owner's, which never
//! go for a record of her own (ADR 0047, amended 2026-12-11); deleted
//! records' targets first, as they're never shown anyway, then the oldest.
//! It repeats, so a record that depended on another goes before it. If
//! even the essential records don't fit, the subscription is paused and all
//! the community's records go, the founding record last, and it too if it
//! doesn't fit (`pause_for_room`).
//! Each removal is one transaction and picks one new epoch, so peers
//! pulling from this node list from the start, and resets this node's own
//! cursors for the community, so with room again its pulls fetch only what
//! went.
//!
//! **Copies for records** (`release_copies_in`): records come before
//! copies (amended 2026-12-11), so a checked record that fits its
//! community's room, but not the budget, lets the community's copies go:
//! the automatic ones before the files the owner opened, the least lately
//! used first. The owner's own files stay, as ever.
//!
//! **Catching up:** after its records were all removed, or on subscribing
//! again, a community shows and serves nothing but its founding record
//! until, for each scope this node may read, one peer's list has been read
//! to its end (`community_catch_up`). A delete removed with everything else
//! so comes back before what it removed can show again.
//!
//! **Former subscriptions** keep their founding record and the owner's own
//! declaration and withdrawal, within the budget and at most 100 of them,
//! the oldest going first. Removing them is only removing records: whether
//! the node subscribes lives in `community_subscriptions`, which only the
//! owner's subscribe request fills.

use anyhow::Result;
use osp_proto::{
    BlobHash, ObjectId,
    community::{CommunityId, Scope},
};
use rusqlite::{OptionalExtension, Transaction, params};

use super::{Db, community_holds::NOT_OWN, refresh_class};

/// Most former subscriptions whose remains are kept.
pub(crate) const MAX_FORMER: usize = 100;

/// What one tombstone counts for in the budget: a target's and an author's
/// IDs, and the row around them.
pub(crate) const TOMBSTONE_BYTES: u64 = 192;

/// The room the node gave a record before checking it (ADR 0047 §4.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Admission {
    /// Bytes of ordinary records to remove first, by community, in the
    /// record's own transaction once it has passed every check.
    pub removals: Vec<(CommunityId, u64)>,
    /// Former subscriptions whose remains go first, the same way.
    pub former: Vec<CommunityId>,
    /// Bytes of copies to let go, the same way: records come before copies
    /// (ADR 0047, amended 2026-12-11, room in order). Only the record's
    /// own community's: the automatic copies, and the files the owner
    /// opened past their share, go before those within it, the least
    /// lately used first.
    pub copies: Vec<(CommunityId, u64)>,
    /// The record's community's room for media, its share less its
    /// records: the opened files within their share of it go last
    /// (amended 2026-12-12).
    pub media_room: u64,
    /// The owner's identity: her records are the last ordinary records
    /// removed for room.
    pub owner: Option<String>,
    /// The record is the owner's own: her records aren't removed for it.
    pub own: bool,
    /// No room at all: check it, store nothing, and say whether it passed.
    pub check_only: bool,
}

/// What became of an admitted record, and the bytes removed for it.
#[derive(Debug)]
pub(crate) struct Admitted {
    pub received: crate::community::Received,
    pub freed: Vec<(CommunityId, u64)>,
    /// The copies let go for it.
    pub copies: Vec<LetGo>,
}

/// Copies one community let go for a record (`Admission::copies`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LetGo {
    pub community: CommunityId,
    /// Their bytes, as the budget counts them.
    pub bytes: u64,
    /// How many copies went.
    pub count: u64,
    /// Each copy that went, and when it was last used, or came.
    pub released: Vec<(BlobHash, Option<i64>)>,
    /// Those no hold keeps now: the store lets them go.
    pub files: Vec<BlobHash>,
}

/// What a record's checked admission removed: ordinary records' bytes, by
/// community, and the copies let go.
#[derive(Debug, Default)]
pub(crate) struct Freed {
    pub records: Vec<(CommunityId, u64)>,
    pub copies: Vec<LetGo>,
}

/// The scopes a community catches up in: those with kinds a node may read
/// from another (ADR 0045 §2.2), membership since vouchers (ADR 0048
/// §5.2). The others are closed until their stages, so no peer would list
/// them, and they aren't waited for.
pub(crate) const CATCH_UP_SCOPES: [Scope; 3] =
    [Scope::Administration, Scope::Membership, Scope::Content];

/// Whether `community_records r` is essential: its community's founding
/// record, a delete, one of the owner's declarations (kinds kept only from
/// the owner), one a kept record depends on, a membership voucher its
/// walk found valid (ADR 0048, "Keeping the chain"), which standing is
/// derived from, or a membership withdrawal or reactivation, without which
/// a leaver would count as a member again (§5.3), or a Writer
/// recognition, acceptance or resignation, which Writer is derived from
/// (§5.4), or a sponsorship withdrawal, without which a withdrawn
/// sponsorship would let placements through again (§5.5; the sponsorship
/// it names is kept with it, as a dependency). Expired vouchers among those go before the community is
/// paused for room (`trim_voucher_chain`).
const ESSENTIAL: &str = "(r.id = r.community
    OR r.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                  'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                  'writer_resignation', 'sponsorship_withdrawal')
    OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = r.id)
    OR (r.kind = 'membership_voucher'
        AND EXISTS (SELECT 1 FROM community_walk w WHERE w.id = r.id AND w.verdict = 'valid')))";

/// What a former subscription may keep at most: its founding record, the
/// owner's own declarations and, from 5.3c, the owner's own membership
/// withdrawals and reactivations (ADR 0047 §4.5 item 6).
const REMAINS: &str = "(r.id = r.community OR r.kind IN ('participation', 'withdrawal')
    OR r.id IN (SELECT id FROM membership_own))";

/// Bytes of a community's records.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RecordBytes {
    pub all: u64,
    pub essential: u64,
}

impl Db {
    /// Bytes of the records this node keeps for `community`, and of the
    /// essential ones among them: those stored, those waiting for one they
    /// depend on, and its tombstones, which are essential.
    pub(crate) fn community_record_bytes(&self, community: &CommunityId) -> Result<RecordBytes> {
        let (all, essential): (i64, i64) = self.conn().query_row(
            &format!(
                "SELECT
                   (SELECT COALESCE(SUM(r.bytes), 0) FROM community_records r
                    WHERE r.community = ?1)
                   + (SELECT COALESCE(SUM(bytes), 0) FROM community_pending
                      WHERE community = ?1)
                   + (SELECT COUNT(*) * ?2 FROM community_tombstones WHERE community = ?1),
                   (SELECT COALESCE(SUM(r.bytes), 0) FROM community_records r
                    WHERE r.community = ?1 AND {ESSENTIAL})
                   + (SELECT COALESCE(SUM(bytes), 0) FROM community_pending
                      WHERE community = ?1 AND essential)
                   + (SELECT COUNT(*) * ?2 FROM community_tombstones WHERE community = ?1)"
            ),
            params![community.to_string(), TOMBSTONE_BYTES as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(RecordBytes {
            all: all.max(0) as u64,
            essential: essential.max(0) as u64,
        })
    }

    /// What `community` would keep if paused for room with its founding
    /// record: that record, and a tombstone for each of its deletes. None
    /// if the founding record isn't here.
    pub(crate) fn paused_remains_bytes(&self, community: &CommunityId) -> Result<Option<u64>> {
        let Some(founding) = self.founding_bytes(community)? else {
            return Ok(None);
        };
        let tombstones: i64 = self.conn().query_row(
            "SELECT (SELECT COUNT(*) FROM community_records
                     WHERE community = ?1 AND kind = 'delete')
                  + (SELECT COUNT(*) FROM community_tombstones WHERE community = ?1)",
            params![community.to_string()],
            |r| r.get(0),
        )?;
        Ok(Some(founding + tombstones.max(0) as u64 * TOMBSTONE_BYTES))
    }

    /// The size of `community`'s founding record, if it's here.
    pub(crate) fn founding_bytes(&self, community: &CommunityId) -> Result<Option<u64>> {
        let bytes: Option<i64> = self
            .conn()
            .query_row(
                "SELECT bytes FROM community_records WHERE id = ?1 AND community = ?1",
                params![community.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(bytes.map(|b| b.max(0) as u64))
    }

    /// Removes `community`'s ordinary records, others' before the owner's
    /// (`owner`), deleted targets first, then the oldest, never one a kept
    /// record depends on, until at least `need` bytes are freed or none is
    /// left. One transaction and, if anything went, one new epoch. Returns
    /// the bytes freed.
    pub(crate) fn remove_ordinary_records(
        &self,
        community: &CommunityId,
        need: u64,
        owner: Option<&str>,
    ) -> Result<u64> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let freed = remove_ordinary_in(&tx, &community.to_string(), need, owner, false)?;
        if freed > 0 {
            next_epoch(&tx)?;
        }
        tx.commit()?;
        Ok(freed)
    }

    /// Pauses the subscription to `community` because its essential records
    /// don't fit its share, and removes all its records, all but the
    /// founding record if `keep_founding`. It shows nothing once resumed
    /// until it has caught up, and takes in its whole voucher chain again
    /// if there's room. Returns the bytes freed.
    ///
    /// `needed` is what its essential records take, in bytes. It's kept
    /// for a subscription that was active, which the node resumes once the
    /// room has returned (`room_returned`). One paused already keeps what
    /// it had: the owner's own pause stays hers to end, and a second pass
    /// over a paused one, with only its founding record left, doesn't
    /// lower what it needs.
    pub(crate) fn pause_for_room(
        &self,
        community: &CommunityId,
        keep_founding: bool,
        needed: u64,
    ) -> Result<u64> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        tx.execute(
            "UPDATE community_subscriptions
             SET room_needed = CASE WHEN state = 'active' THEN ?2 ELSE room_needed END,
                 state = 'paused', room_paused = 1, behind = 0, history_from_ms = NULL
             WHERE community = ?1 AND state != 'checking'",
            params![c, needed.clamp(1, i64::MAX as u64) as i64],
        )?;
        let keep = if keep_founding {
            "r.id = r.community"
        } else {
            "0"
        };
        let freed = remove_all_but(&tx, &c, keep, keep_founding)?;
        if freed.is_some() {
            next_epoch(&tx)?;
        }
        begin_catch_up(&tx, &c)?;
        tx.commit()?;
        Ok(freed.unwrap_or(0))
    }

    /// Takes the room pause off `community`'s subscription, if it had one.
    /// What it needed stays until it has caught up (`settle_room_needs`),
    /// so the budget reckons with it while its records come back.
    pub(crate) fn clear_room_pause(&self, community: &CommunityId) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET room_paused = 0 WHERE community = ?1",
            params![community.to_string()],
        )?;
        Ok(())
    }

    /// The owner paused `community` herself: the node doesn't resume it,
    /// whether or not it had paused it for room. If it had, her resume
    /// still finds it paused for room, and has it catch up.
    pub(crate) fn keep_room_pause(&self, community: &CommunityId) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET room_needed = NULL WHERE community = ?1",
            params![community.to_string()],
        )?;
        Ok(())
    }

    /// Notes that the node resumed `community` by itself at `now`.
    pub(crate) fn note_room_resumed(&self, community: &CommunityId, now: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET room_resumed_ms = ?2 WHERE community = ?1",
            params![community.to_string(), now],
        )?;
        Ok(())
    }

    /// Forgets what the subscriptions resumed after a room pause needed,
    /// once each is active and has caught up: its records are back, and
    /// say what it needs.
    pub(crate) fn settle_room_needs(&self) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET room_needed = NULL
             WHERE state = 'active' AND room_needed IS NOT NULL
               AND community NOT IN (SELECT community FROM community_catch_up)",
            [],
        )?;
        Ok(())
    }

    /// After unsubscribing: `community`'s records go but for its founding
    /// record, the owner's `declaration` and its withdrawal, and it's a
    /// former subscription from `now`. Earlier declarations go, so
    /// subscribing again and again leaves nothing that builds up. Past 100
    /// former subscriptions, the oldest one's remains go too, in the same
    /// transaction.
    pub(crate) fn leave_remains(
        &self,
        community: &CommunityId,
        declaration: Option<&ObjectId>,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        // An ID is hex, so it's safe in the condition.
        let keep = match declaration {
            Some(d) => format!(
                "r.id = r.community OR r.id = '{d}'
                 OR r.id IN (SELECT record FROM community_deps WHERE needs = '{d}')
                 OR r.id IN (SELECT id FROM membership_own)"
            ),
            None => "r.id = r.community OR r.id IN (SELECT id FROM membership_own)".to_string(),
        };
        let mut removed = remove_all_but(&tx, &c, &keep, true)?.is_some();
        tx.execute(
            "INSERT INTO community_former (community, ended_ms) VALUES (?1, ?2)
             ON CONFLICT (community) DO UPDATE SET ended_ms = excluded.ended_ms",
            params![c, now],
        )?;
        let over: Vec<String> = tx
            .prepare(
                "SELECT community FROM community_former
                 ORDER BY ended_ms DESC, community DESC LIMIT -1 OFFSET ?1",
            )?
            .query_map(params![MAX_FORMER as i64], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for o in over {
            tx.execute(
                "DELETE FROM community_former WHERE community = ?1",
                params![o],
            )?;
            removed |= remove_all_but(&tx, &o, "0", false)?.is_some();
        }
        if removed {
            next_epoch(&tx)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Former subscriptions, the oldest first, with the bytes their remains
    /// take. Any keeping more than remains, as from before 4.5, is trimmed
    /// to them first, in one transaction.
    pub(crate) fn former_subscriptions(&self) -> Result<Vec<(CommunityId, u64)>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let untrimmed: Vec<String> = tx
            .prepare(&format!(
                "SELECT DISTINCT f.community FROM community_former f
                 JOIN community_records r ON r.community = f.community
                 WHERE NOT {REMAINS}"
            ))?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut removed = false;
        for c in untrimmed {
            removed |= remove_all_but(&tx, &c, REMAINS, true)?.is_some();
        }
        if removed {
            next_epoch(&tx)?;
        }
        let rows: Vec<(String, i64)> = tx
            .prepare(
                "SELECT f.community,
                        (SELECT COALESCE(SUM(bytes), 0) FROM community_records r
                         WHERE r.community = f.community)
                        + (SELECT COUNT(*) * ?1 FROM community_tombstones t
                           WHERE t.community = f.community)
                 FROM community_former f ORDER BY f.ended_ms, f.community",
            )?
            .query_map(params![TOMBSTONE_BYTES as i64], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        tx.commit()?;
        rows.into_iter()
            .map(|(c, bytes)| Ok((c.parse()?, bytes.max(0) as u64)))
            .collect()
    }

    /// Removes a former subscription's remains. It changes nothing about
    /// whether the node subscribes, or any role.
    pub(crate) fn remove_former(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        if remove_former_in(&tx, &community.to_string())?.is_some() {
            next_epoch(&tx)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The owner subscribes to `community` again: it's no longer a former
    /// subscription. True if it was one, with remains here, so it catches
    /// up before it shows anything.
    pub(crate) fn subscribe_again(&self, community: &CommunityId) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let was = tx.execute(
            "DELETE FROM community_former WHERE community = ?1",
            params![c],
        )? > 0;
        let has_records = tx
            .query_row(
                "SELECT 1 FROM community_records WHERE community = ?1",
                params![c],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if was && has_records {
            begin_catch_up(&tx, &c)?;
        }
        tx.commit()?;
        Ok(was && has_records)
    }

    /// Whether `community` shows nothing until it has caught up.
    pub(crate) fn catching_up(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM community_catch_up WHERE community = ?1",
                params![community.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// A peer's list of `community` in `scope` was read to its end. True if
    /// that caught the community up.
    pub(crate) fn scope_read(&self, community: &CommunityId, scope: Scope) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let taken = tx.execute(
            "DELETE FROM community_catch_up WHERE community = ?1 AND scope = ?2",
            params![c, scope.as_str()],
        )?;
        let left: i64 = tx.query_row(
            "SELECT COUNT(*) FROM community_catch_up WHERE community = ?1",
            params![c],
            |r| r.get(0),
        )?;
        let caught_up = taken > 0 && left == 0;
        if caught_up {
            tx.execute(
                "UPDATE community_subscriptions SET out_of_date = 0 WHERE community = ?1",
                params![c],
            )?;
        }
        tx.commit()?;
        Ok(caught_up)
    }

    /// An essential record of an active subscription to `community`,
    /// checked, found no room: it's out of date, and shows and serves nothing but its founding record until
    /// it has room and has caught up again.
    pub(crate) fn mark_out_of_date(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let marked = tx.execute(
            "UPDATE community_subscriptions SET out_of_date = 1
             WHERE community = ?1 AND state = 'active'",
            params![c],
        )?;
        if marked > 0 {
            begin_catch_up(&tx, &c)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Sets the owner's cap on `community`, in megabytes, or takes it away.
    /// False if it isn't subscribed to.
    pub(crate) fn set_community_limit(
        &self,
        community: &CommunityId,
        mb: Option<u64>,
    ) -> Result<bool> {
        Ok(self.conn().execute(
            "UPDATE community_subscriptions SET limit_mb = ?2 WHERE community = ?1",
            params![
                community.to_string(),
                mb.map(|mb| i64::try_from(mb).unwrap_or(i64::MAX))
            ],
        )? > 0)
    }

    /// Notes whether `community`'s ordinary records were passed over for
    /// room, so its cursors start again once room comes.
    pub(crate) fn set_behind(&self, community: &CommunityId, behind: bool) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET behind = ?2 WHERE community = ?1",
            params![community.to_string(), behind],
        )?;
        Ok(())
    }

    /// Whether `community`'s ordinary records were passed over for room.
    pub(crate) fn behind(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT behind FROM community_subscriptions WHERE community = ?1",
                params![community.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    /// Room came back for `community`: its cursors start again, so its
    /// pulls fetch, by the have/want comparison, what was passed over.
    pub(crate) fn catch_up_passed_over(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        tx.execute(
            "UPDATE community_subscriptions SET behind = 0 WHERE community = ?1",
            params![c],
        )?;
        tx.execute(
            "DELETE FROM community_cursors WHERE community = ?1",
            params![c],
        )?;
        tx.commit()?;
        Ok(())
    }
}

/// Marks `community` to catch up in every scope it may read.
fn begin_catch_up(tx: &Transaction, community: &str) -> Result<()> {
    for scope in CATCH_UP_SCOPES {
        tx.execute(
            "INSERT OR IGNORE INTO community_catch_up (community, scope) VALUES (?1, ?2)",
            params![community, scope.as_str()],
        )?;
    }
    Ok(())
}

/// Removes every record of `community` but those `keep` (a condition on
/// `r`) holds for, and those waiting for anything, the founding record
/// last, and resets this node's cursors for it. With `tombstones`, each
/// delete removed leaves its target's and author's IDs, so what it deleted
/// never shows again; without, the community's tombstones go too. The
/// bytes freed, if anything went: the caller picks the transaction's one
/// new epoch.
fn remove_all_but(
    tx: &Transaction,
    community: &str,
    keep: &str,
    tombstones: bool,
) -> Result<Option<u64>> {
    if tombstones {
        tx.execute(
            &format!(
                "INSERT OR IGNORE INTO community_tombstones (community, target, actor)
                 SELECT r.community, r.target, r.actor FROM community_records r
                 WHERE r.community = ?1 AND r.kind = 'delete' AND r.target IS NOT NULL
                   AND NOT ({keep})"
            ),
            params![community],
        )?;
    } else {
        tx.execute(
            "DELETE FROM community_tombstones WHERE community = ?1",
            params![community],
        )?;
    }
    let rows: Vec<(String, i64)> = tx
        .prepare(&format!(
            "SELECT r.id, r.bytes FROM community_records r
             WHERE r.community = ?1 AND NOT ({keep})
             ORDER BY r.id = r.community, r.published_ms DESC, r.seq DESC"
        ))?
        .query_map(params![community], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut freed = 0u64;
    for (id, bytes) in &rows {
        remove_record(tx, community, id)?;
        freed += (*bytes).max(0) as u64;
    }
    let waiting: Vec<String> = tx
        .prepare("DELETE FROM community_pending WHERE community = ?1 RETURNING id")?
        .query_map(params![community], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in waiting {
        tx.execute(
            "DELETE FROM community_waits WHERE waiting = ?1",
            params![id],
        )?;
    }
    if rows.is_empty() {
        return Ok(None);
    }
    reset_cursors(tx, community)?;
    Ok(Some(freed))
}

/// Removes a former subscription's remains, and the bytes they freed, if
/// any went; only a former one, never a community subscribed to
/// meanwhile. The caller picks the new epoch.
pub(super) fn remove_former_in(tx: &Transaction, community: &str) -> Result<Option<u64>> {
    let former = tx.execute(
        "DELETE FROM community_former WHERE community = ?1
           AND community NOT IN (SELECT community FROM community_subscriptions)",
        params![community],
    )?;
    if former == 0 {
        return Ok(None);
    }
    let tombstones: i64 = tx.query_row(
        "SELECT COUNT(*) FROM community_tombstones WHERE community = ?1",
        params![community],
        |r| r.get(0),
    )?;
    let freed = remove_all_but(tx, community, "0", false)?.unwrap_or(0);
    Ok(Some(freed + tombstones.max(0) as u64 * TOMBSTONE_BYTES))
}

/// Removes `community`'s ordinary records, deleted targets first, then the
/// oldest, never one a kept record depends on, until at least `need` bytes
/// are freed or none is left, and resets this node's cursors for it if any
/// went. Returns the bytes freed; the caller picks the new epoch.
pub(super) fn remove_ordinary_in(
    tx: &Transaction,
    community: &str,
    need: u64,
    owner: Option<&str>,
    keep_owner: bool,
) -> Result<u64> {
    if need == 0 {
        return Ok(0);
    }
    let keep = if keep_owner && owner.is_some() {
        "AND r.actor <> ?2"
    } else {
        ""
    };
    let sql = format!(
        "SELECT r.id, r.bytes FROM community_records r
         WHERE r.community = ?1 AND NOT {ESSENTIAL} {keep}
         ORDER BY r.actor = ?2,
                  EXISTS (SELECT 1 FROM community_records d
                          WHERE d.kind = 'delete' AND d.target = r.id
                            AND d.actor = r.actor AND d.community = r.community) DESC,
                  r.published_ms, r.seq
         LIMIT 256"
    );
    let owner = owner.unwrap_or_default();
    let mut freed = 0u64;
    'removing: loop {
        let batch: Vec<(String, i64)> = tx
            .prepare(&sql)?
            .query_map(params![community, owner], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if batch.is_empty() {
            break;
        }
        for (id, bytes) in batch {
            if freed >= need {
                break 'removing;
            }
            remove_record(tx, community, &id)?;
            freed += bytes.max(0) as u64;
        }
    }
    if freed > 0 {
        reset_cursors(tx, community)?;
    }
    Ok(freed)
}

/// Lets go of `community`'s copies, the least lately used first, until at
/// least `need` bytes went or none is left (ADR 0047, amended 2026-12-11:
/// records come before copies). The files the owner opened within their
/// share of `media_room`, the community's room less its records, go last;
/// those past it go with the automatic copies (amended 2026-12-12). The
/// owner's own files stay, as ever. Returns what went.
pub(super) fn release_copies_in(
    tx: &Transaction,
    community: &CommunityId,
    need: u64,
    media_room: u64,
) -> Result<LetGo> {
    let mut gone = LetGo {
        community: *community,
        bytes: 0,
        count: 0,
        released: Vec::new(),
        files: Vec::new(),
    };
    if need == 0 {
        return Ok(gone);
    }
    let c = community.to_string();
    let in_place = super::community_distribution::opened_in_place(tx, &c, media_room)?;
    let mut rows: Vec<(String, i64, Option<i64>)> = tx
        .prepare(&format!(
            "SELECT h.hash, b.size, u.used_ms FROM holds h JOIN blobs b ON b.hash = h.hash
             LEFT JOIN community_use u ON u.community = h.post AND u.blob = h.hash
             WHERE h.kind = 'community' AND h.post = ?1 AND {NOT_OWN}
             ORDER BY COALESCE(u.used_ms, 0), COALESCE(u.fetched_ms, 0), h.hash"
        ))?
        .query_map(params![c], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // Stable: each group keeps the least lately used first.
    rows.sort_by_key(|(hash, _, _)| in_place.contains(hash));
    for (hash, size, used_ms) in rows {
        if gone.bytes >= need {
            break;
        }
        tx.execute(
            "DELETE FROM holds WHERE kind = 'community' AND post = ?1 AND hash = ?2",
            params![c, hash],
        )?;
        tx.execute(
            "DELETE FROM community_releases WHERE community = ?1 AND blob = ?2",
            params![c, hash],
        )?;
        gone.bytes += size.max(0) as u64;
        gone.count += 1;
        let blob: BlobHash = hash.parse()?;
        gone.released.push((blob, used_ms));
        if !refresh_class(tx, &hash)? {
            gone.files.push(blob);
        }
    }
    Ok(gone)
}

/// Removes one record and what the views derived from it.
pub(super) fn remove_record(tx: &Transaction, community: &str, id: &str) -> Result<()> {
    tx.execute("DELETE FROM community_records WHERE id = ?1", params![id])?;
    tx.execute("DELETE FROM community_live WHERE id = ?1", params![id])?;
    tx.execute("DELETE FROM community_media WHERE record = ?1", params![id])?;
    tx.execute("DELETE FROM community_deps WHERE record = ?1", params![id])?;
    if id == community {
        tx.execute(
            "DELETE FROM community_founding WHERE community = ?1",
            params![community],
        )?;
        tx.execute(
            "DELETE FROM community_members WHERE community = ?1",
            params![community],
        )?;
    }
    Ok(())
}

/// A new epoch for the node, so peers list from the start: once a
/// transaction, however much it removed.
pub(super) fn next_epoch(tx: &Transaction) -> Result<()> {
    tx.execute(
        "UPDATE community_state SET epoch = lower(hex(randomblob(16)))",
        [],
    )?;
    Ok(())
}

/// This node's own cursors for `community` start again, so with room it
/// fetches back what it removed.
fn reset_cursors(tx: &Transaction, community: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM community_cursors WHERE community = ?1",
        params![community],
    )?;
    Ok(())
}
