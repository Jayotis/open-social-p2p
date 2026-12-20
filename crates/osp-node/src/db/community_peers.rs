//! A subscription's peers (ADR 0047 §4.2): the nodes Kim's node pulls a
//! community from, each established by something different.
//!
//! - **Potential:** a contact the owner gave, a referral from a reachable
//!   peer, or a subscriber that introduced itself, so two new subscribers
//!   with one contact in common can find each other. Tried at most 3 times, a day apart. One whose tries run
//!   out is dropped and not taken from a referral again for 30 days.
//! - **Reachable:** it served Kim's node a record of the community that
//!   passed the checking path, in the last 14 days. Only these are referred
//!   to others, and only to these.
//!
//! Working partners are ADR 0023's record (`db::partners`), with the
//! community as the swarm. Asking Kim's node for records or referrals never
//! puts the asker in any of these tables. Only an introduction does, and
//! only as a potential peer: Kim's node must reach it, and it must serve
//! checked records, before it's reachable.
//!
//! Every table here is bounded: 32 potential peers a community and 1,024 on
//! the node, 64 reachable a community and 4,096 on the node, 8 referrals
//! taken from one referrer a day, 256 tries a day on the node.
//!
//! Times are passed in, so tests can run days in a moment.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::community::CommunityId;
use rusqlite::{OptionalExtension, Transaction, params};

use super::{Db, day_of};
use crate::db::carriers::DAY_MS;

/// What became of a potential peer whose last try failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TriesOut {
    /// Every try failed without a busy answer: dropped, and not taken from
    /// a referral for `EXCLUDED_FOR_MS`.
    Excluded,
    /// At least one try was answered busy: dropped with no exclusion.
    Dropped,
}

/// Potential peers kept for one community, and on the node.
pub(crate) const MAX_POTENTIAL: i64 = 32;
pub(crate) const MAX_POTENTIAL_ON_NODE: i64 = 1_024;
/// Tries a potential peer gets, at least `TRY_EVERY_MS` apart.
pub(crate) const MAX_TRIES: i64 = 3;
pub(crate) const TRY_EVERY_MS: i64 = DAY_MS;
/// Tries on the node a UTC day, every community together.
pub(crate) const MAX_TRIES_A_DAY: i64 = 256;
/// Of the day's tries, the last ones kept for peers that introduced
/// themselves or the owner added as contacts (ADR 0047 §4.2, amended
/// 2026-12-16): referrals stop this many short of `MAX_TRIES_A_DAY`.
pub(crate) const TRIES_KEPT_FOR_FIRST: i64 = 8;
/// How long a peer whose tries ran out isn't taken from a referral.
pub(crate) const EXCLUDED_FOR_MS: i64 = 30 * DAY_MS;
/// Referrals taken from one referrer a day, for one community.
pub(crate) const MAX_REFERRED_A_DAY: i64 = 8;
/// Reachable peers kept for one community, and on the node.
pub(crate) const MAX_REACHABLE: i64 = 64;
pub(crate) const MAX_REACHABLE_ON_NODE: i64 = 4_096;
/// How long a reachable peer stays one without serving a checked record.
pub(crate) const REACHABLE_FOR_MS: i64 = 14 * DAY_MS;
/// Subscribers that introduce themselves, taken as potential peers for one
/// community a day.
pub(crate) const MAX_INTRODUCED_A_DAY: i64 = 8;
/// How long a reachable peer that didn't answer isn't picked again.
pub(crate) const RETRY_AFTER_MS: i64 = 60 * 60 * 1000;
/// Stands for every introducer together in `community_referred`.
const INTRODUCTIONS: &str = "introductions";
/// Peers named in one answer to `peers`.
pub(crate) const MAX_REFERRALS: usize = osp_proto::community::MAX_REFERRALS;
/// How often a reachable peer is asked for referrals once it answered
/// with one, or its founding record checked again to keep it reachable
/// while nothing new comes.
pub(crate) const REFRESH_EVERY_MS: i64 = DAY_MS;
/// Retries of an unsuccessful ask for referrals, one reachable peer and
/// community in a UTC day, after the first ask (ADR 0047 §4.2, amended
/// 2026-12-07; by the UTC day since 2026-12-16).
pub(crate) const MAX_REFERRAL_RETRIES: i64 = 6;
/// Least time between two asks of one peer for referrals.
pub(crate) const REFERRAL_RETRY_AFTER_MS: i64 = 60 * 60 * 1000;
/// Retries on the node in a UTC day, every community together.
pub(crate) const MAX_REFERRAL_RETRIES_ON_NODE: i64 = 64;

/// Whether to ask a reachable peer for referrals now (`take_referral_turn`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReferralTurn {
    /// Ask now: the first ask in a UTC day (`retry` 0), or retry 1 to 6
    /// after as many unsuccessful asks. `id` names it for
    /// `note_referral_answer`.
    Ask { id: i64, retry: u8 },
    /// Not now: answered with a referral in the last day, asked in the
    /// last hour, or not a reachable peer.
    NotDue,
    /// Its retries for the UTC day are spent.
    Spent,
    /// The node's retries for the UTC day are spent.
    NoAllowance,
}

/// What became of a referral.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Referral {
    Taken,
    /// Already a peer of either kind.
    Known,
    /// Its tries ran out lately.
    Excluded,
    /// The referrer gave 8 today, or 8 introduced themselves.
    TooMany,
    /// The community's or the node's potential peers are full.
    Full,
    /// Not an active subscription.
    NotSubscribed,
}

impl Db {
    /// The owner adds `contact` for `community`, on subscribing or later:
    /// a potential peer whatever a referral's exclusion says, which it
    /// lifts. If the potential peers are full it takes the place of the
    /// newest referral still waiting. One already a peer is tried afresh if
    /// potential, and left as it is if reachable. Nothing without a
    /// subscription.
    pub(crate) fn add_contact(
        &self,
        community: &CommunityId,
        contact: &EndpointId,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), contact.to_string());
        if !subscribed(&tx, &c, false)? {
            return Ok(());
        }
        tx.execute(
            "DELETE FROM community_excluded WHERE community = ?1 AND peer = ?2",
            params![c, p],
        )?;
        let known = tx.execute(
            "UPDATE community_peers SET source = 'contact', referrer = NULL, tries = 0,
                 tried_ms = NULL
             WHERE community = ?1 AND peer = ?2 AND kind = 'potential'",
            params![c, p],
        )? > 0
            || kind_of(&tx, &c, &p)?.is_some();
        if !known {
            if potential_here(&tx, &c)? >= MAX_POTENTIAL {
                drop_newest_referral(&tx, Some(&c))?;
            } else if potential_on_node(&tx)? >= MAX_POTENTIAL_ON_NODE {
                drop_newest_referral(&tx, None)?;
            }
            tx.execute(
                "INSERT INTO community_peers (community, peer, added_ms, kind, source)
                 VALUES (?1, ?2, ?3, 'potential', 'contact')",
                params![c, p, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// `peer`, referred by `referrer` for an active subscription. A full
    /// table drops the new referral, never one waiting for its tries.
    pub(crate) fn add_referral(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        referrer: &EndpointId,
        now: i64,
    ) -> Result<Referral> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p, r) = (
            community.to_string(),
            peer.to_string(),
            referrer.to_string(),
        );
        let taken = take_potential(&tx, &c, &p, &r, MAX_REFERRED_A_DAY, now)?;
        if taken == Referral::Taken {
            tx.execute(
                "INSERT INTO community_peers (community, peer, added_ms, kind, source, referrer)
                 VALUES (?1, ?2, ?3, 'potential', 'referral', ?4)",
                params![c, p, now, r],
            )?;
            tx.commit()?;
        }
        Ok(taken)
    }

    /// A subscriber introduced itself by its media endpoint (ADR 0047 §4.2,
    /// as built): a potential peer, if the subscription is active, it isn't
    /// already a peer or lately excluded, and fewer than 8 came today. A
    /// full table drops it, as it would a referral.
    ///
    /// One already waiting as a referral becomes an introduction, counted
    /// in the day's 8 (amended 2026-12-16): tried first if it hasn't been
    /// tried yet, with its tries as they were, so introducing itself again
    /// never gives it more.
    pub(crate) fn add_introduction(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<Referral> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        let taken = take_potential(&tx, &c, &p, INTRODUCTIONS, MAX_INTRODUCED_A_DAY, now)?;
        match taken {
            Referral::Taken => {
                tx.execute(
                    "INSERT INTO community_peers (community, peer, added_ms, kind, source)
                     VALUES (?1, ?2, ?3, 'potential', 'introduction')",
                    params![c, p, now],
                )?;
                tx.commit()?;
                Ok(taken)
            }
            Referral::Known if waiting_referral(&tx, &c, &p)? => {
                if !spend_allowance(&tx, &c, INTRODUCTIONS, MAX_INTRODUCED_A_DAY, now)? {
                    return Ok(Referral::TooMany);
                }
                tx.execute(
                    "UPDATE community_peers SET source = 'introduction', referrer = NULL
                     WHERE community = ?1 AND peer = ?2 AND kind = 'potential'
                       AND source = 'referral'",
                    params![c, p],
                )?;
                tx.commit()?;
                Ok(Referral::Taken)
            }
            other => Ok(other),
        }
    }

    /// `community`'s potential peers due a try at `now`, oldest first.
    pub(crate) fn potential_due(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<Vec<EndpointId>> {
        self.peers_where(
            "kind = 'potential' AND tries < ?2 AND (tried_ms IS NULL OR tried_ms <= ?3)",
            params![community.to_string(), MAX_TRIES, now - TRY_EVERY_MS],
        )
    }

    /// `community`'s potential peers tried first (ADR 0047 §4.2, amended
    /// 2026-12-16): those that introduced themselves or the owner added as
    /// contacts, not tried yet, oldest first. A newcomer that asked to be
    /// known is tried before the leads referrals brought; at most 8 a
    /// community a day come by introduction.
    pub(crate) fn potential_first(&self, community: &CommunityId) -> Result<Vec<EndpointId>> {
        self.peers_where(
            "kind = 'potential' AND tries = 0 AND source IN ('introduction', 'contact')",
            params![community.to_string()],
        )
    }

    /// All of `community`'s potential peers, oldest first.
    pub(crate) fn potential_peers(&self, community: &CommunityId) -> Result<Vec<EndpointId>> {
        self.peers_where("kind = 'potential'", params![community.to_string()])
    }

    /// `community`'s reachable peers, the most recently served first.
    pub(crate) fn reachable_peers(&self, community: &CommunityId) -> Result<Vec<EndpointId>> {
        self.peers_where("kind = 'reachable'", params![community.to_string()])
    }

    /// `community`'s reachable peers that may be picked at `now`: none that
    /// didn't answer in the last hour.
    pub(crate) fn reachable_ready(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<Vec<EndpointId>> {
        self.peers_where(
            "kind = 'reachable' AND (failed_ms IS NULL OR failed_ms <= ?2)",
            params![community.to_string(), now - RETRY_AFTER_MS],
        )
    }

    /// The reachable peer `peer` didn't answer: it isn't picked for an hour.
    /// A potential peer's tries already space it out.
    pub(crate) fn note_unanswered(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE community_peers SET failed_ms = ?3
             WHERE community = ?1 AND peer = ?2 AND kind = 'reachable'",
            params![community.to_string(), peer.to_string(), now],
        )?;
        Ok(())
    }

    fn peers_where(&self, filter: &str, args: impl rusqlite::Params) -> Result<Vec<EndpointId>> {
        let conn = self.conn();
        let sql = format!(
            "SELECT peer FROM community_peers WHERE community = ?1 AND {filter}
             ORDER BY served_ms DESC, added_ms, peer"
        );
        let mut stmt = conn.prepare_cached(&sql)?;
        let rows = stmt
            .query_map(args, |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|p| Ok(p.parse()?)).collect()
    }

    /// Spends one of the node's tries for today on `peer`, a potential peer
    /// of `community`. False, spending nothing, if today's are used up:
    /// `TRIES_KEPT_FOR_FIRST` short of them for every try but the first of
    /// a peer that introduced itself or the owner added, so the last are
    /// kept for those first tries (`potential_first`).
    pub(crate) fn note_try(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let day = day_of(now);
        let used: i64 = tx
            .query_row(
                "SELECT count FROM community_tries WHERE day = ?1",
                params![day],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let first = tx
            .query_row(
                "SELECT 1 FROM community_peers
                 WHERE community = ?1 AND peer = ?2 AND kind = 'potential' AND tries = 0
                   AND source IN ('introduction', 'contact')",
                params![community.to_string(), peer.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        let most = if first {
            MAX_TRIES_A_DAY
        } else {
            MAX_TRIES_A_DAY - TRIES_KEPT_FOR_FIRST
        };
        if used >= most {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO community_tries (day, count) VALUES (?1, 1)
             ON CONFLICT (day) DO UPDATE SET count = count + 1",
            params![day],
        )?;
        tx.execute("DELETE FROM community_tries WHERE day < ?1", params![day])?;
        tx.execute(
            "UPDATE community_peers SET tries = tries + 1, tried_ms = ?3
             WHERE community = ?1 AND peer = ?2 AND kind = 'potential'",
            params![community.to_string(), peer.to_string(), now],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Rows in each table whose name starts `community`, by name: how the
    /// community state grows (P12 4.6's diagnostic).
    pub(crate) fn community_table_rows(&self) -> Result<Vec<(String, u64)>> {
        let conn = self.conn();
        let names: Vec<String> = conn
            .prepare(
                "SELECT name FROM sqlite_master
                 WHERE type = 'table' AND name LIKE 'community%' ORDER BY name",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        names
            .into_iter()
            .map(|name| {
                // The names come from the schema, never from outside.
                let rows: i64 =
                    conn.query_row(&format!("SELECT COUNT(*) FROM \"{name}\""), [], |r| {
                        r.get(0)
                    })?;
                Ok((name, rows as u64))
            })
            .collect()
    }

    /// A try of `peer` found no checked record, or `busy`, it answered busy
    /// (ADR 0047 §4.2, busy peers). Once its tries are spent it's dropped: excluded,
    /// not taken from a referral for 30 days, if every try failed without a
    /// busy answer; otherwise let go with no exclusion, since a busy node
    /// says nothing against itself. What became of it, if its tries ran out.
    pub(crate) fn note_try_failed(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        busy: bool,
        now: i64,
    ) -> Result<Option<TriesOut>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        if busy {
            tx.execute(
                "UPDATE community_peers SET busy_tries = busy_tries + 1
                 WHERE community = ?1 AND peer = ?2 AND kind = 'potential'",
                params![c, p],
            )?;
        }
        let busy_tries: Option<i64> = tx
            .query_row(
                "DELETE FROM community_peers
                 WHERE community = ?1 AND peer = ?2 AND kind = 'potential' AND tries >= ?3
                 RETURNING busy_tries",
                params![c, p, MAX_TRIES],
                |r| r.get(0),
            )
            .optional()?;
        let out = busy_tries.map(|busy_tries| {
            if busy_tries > 0 {
                TriesOut::Dropped
            } else {
                TriesOut::Excluded
            }
        });
        if out == Some(TriesOut::Excluded) {
            tx.execute(
                "INSERT INTO community_excluded (community, peer, until_ms) VALUES (?1, ?2, ?3)
                 ON CONFLICT (community, peer) DO UPDATE SET until_ms = excluded.until_ms",
                params![c, p, now + EXCLUDED_FOR_MS],
            )?;
        }
        tx.commit()?;
        Ok(out)
    }

    /// `peer` served a record of `community` that passed the checking path:
    /// it's reachable, as of `now`. A full table lets go of the peer whose
    /// checked answer is oldest. Nothing if it isn't a peer: only the
    /// owner's contact or a referral makes one.
    pub(crate) fn note_served(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        let was = kind_of(&tx, &c, &p)?;
        if was.is_none() {
            return Ok(());
        }
        tx.execute(
            "UPDATE community_peers SET kind = 'reachable', served_ms = ?3, tries = 0,
                 tried_ms = NULL, failed_ms = NULL
             WHERE community = ?1 AND peer = ?2",
            params![c, p, now],
        )?;
        if was.as_deref() == Some("potential") {
            let here: i64 = tx.query_row(
                "SELECT COUNT(*) FROM community_peers
                 WHERE community = ?1 AND kind = 'reachable'",
                params![c],
                |r| r.get(0),
            )?;
            if here > MAX_REACHABLE {
                drop_oldest_reachable(&tx, Some(&c))?;
            }
            let all: i64 = tx.query_row(
                "SELECT COUNT(*) FROM community_peers WHERE kind = 'reachable'",
                [],
                |r| r.get(0),
            )?;
            if all > MAX_REACHABLE_ON_NODE {
                drop_oldest_reachable(&tx, None)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Forgets reachable peers that served no checked record for 14 days.
    pub(crate) fn forget_quiet_peers(&self, now: i64) -> Result<usize> {
        Ok(self.conn().execute(
            "DELETE FROM community_peers WHERE kind = 'reachable' AND served_ms <= ?1",
            params![now - REACHABLE_FOR_MS],
        )?)
    }

    /// Whether `peer`'s founding record is to be checked before pulling:
    /// it's potential, or reachable but hasn't served a checked record for
    /// a day, so a quiet community's peers stay reachable.
    pub(crate) fn needs_check(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        let row: Option<(String, Option<i64>)> = self
            .conn()
            .query_row(
                "SELECT kind, served_ms FROM community_peers WHERE community = ?1 AND peer = ?2",
                params![community.to_string(), peer.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(match row {
            Some((kind, served)) => {
                kind == "potential" || served.is_none_or(|s| s <= now - REFRESH_EVERY_MS)
            }
            None => false,
        })
    }

    /// Whether to ask the reachable peer `peer` for referrals about
    /// `community` now, and if so notes the ask (ADR 0047 §4.2, amended
    /// 2026-12-07). Once it answered with a referral, a day later. After
    /// an unsuccessful ask (an empty answer, a failed connection, out of
    /// time) it's retried, at least an hour apart, up to 6 times in a UTC
    /// day: at most 7 unsuccessful asks of a peer in a UTC day, the day the
    /// peer counts the introductions it takes by (amended 2026-12-16; a
    /// rolling day before). Retries draw on the node's 64 a UTC day; first
    /// asks don't. Nothing else changes: no introduction, potential-peer or
    /// exclusion bound.
    pub(crate) fn take_referral_turn(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<ReferralTurn> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        if kind_of(&tx, &c, &p)?.as_deref() != Some("reachable") {
            return Ok(ReferralTurn::NotDue);
        }
        tx.execute(
            "DELETE FROM community_referral_asks WHERE at_ms <= ?1",
            params![now - DAY_MS],
        )?;
        let today = day_of(now) * DAY_MS;
        let (answered, unsuccessful, last): (i64, i64, Option<i64>) = tx.query_row(
            "SELECT COALESCE(SUM(answered = 1), 0),
                    COALESCE(SUM(answered IS NOT 1 AND at_ms >= ?3), 0), MAX(at_ms)
             FROM community_referral_asks WHERE community = ?1 AND peer = ?2",
            params![c, p, today],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if answered > 0 || last.is_some_and(|t| t > now - REFERRAL_RETRY_AFTER_MS) {
            return Ok(ReferralTurn::NotDue);
        }
        if unsuccessful > MAX_REFERRAL_RETRIES {
            return Ok(ReferralTurn::Spent);
        }
        let retry = unsuccessful as u8;
        if retry > 0 {
            let retries: i64 = tx.query_row(
                "SELECT COUNT(*) FROM community_referral_asks WHERE retry = 1 AND at_ms >= ?1",
                params![today],
                |r| r.get(0),
            )?;
            if retries >= MAX_REFERRAL_RETRIES_ON_NODE {
                return Ok(ReferralTurn::NoAllowance);
            }
        }
        tx.execute(
            "INSERT INTO community_referral_asks (community, peer, at_ms, retry)
             VALUES (?1, ?2, ?3, ?4)",
            params![c, p, now, retry > 0],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE community_peers SET asked_ms = ?3 WHERE community = ?1 AND peer = ?2",
            params![c, p, now],
        )?;
        tx.commit()?;
        Ok(ReferralTurn::Ask { id, retry })
    }

    /// The ask `id` was `answered` with a referral, or not: unsuccessful.
    /// If answered after unsuccessful asks of the same peer, how long after
    /// the first of them still kept, in milliseconds.
    pub(crate) fn note_referral_answer(&self, id: i64, answered: bool) -> Result<Option<i64>> {
        let conn = self.conn();
        conn.execute(
            "UPDATE community_referral_asks SET answered = ?2 WHERE rowid = ?1",
            params![id, answered],
        )?;
        if !answered {
            return Ok(None);
        }
        Ok(conn.query_row(
            "SELECT a.at_ms - MIN(u.at_ms) FROM community_referral_asks a
             JOIN community_referral_asks u
               ON u.community = a.community AND u.peer = a.peer
              AND u.at_ms < a.at_ms AND u.answered IS NOT 1
             WHERE a.rowid = ?1",
            params![id],
            |r| r.get(0),
        )?)
    }

    /// The answer to `peers { community }` from `asker`: up to 8 of this
    /// node's reachable peers, the same 8 all day to anyone, less the asker
    /// if it's among them. Nothing unless the subscription is active and
    /// the asker is a reachable peer: a node has to have served this one
    /// checked records before it's told of anyone.
    pub(crate) fn referrals_for(
        &self,
        community: &CommunityId,
        asker: &EndpointId,
        now: i64,
    ) -> Result<Vec<EndpointId>> {
        let conn = self.conn();
        let c = community.to_string();
        if !subscribed(&conn, &c, true)?
            || kind_of(&conn, &c, &asker.to_string())?.as_deref() != Some("reachable")
        {
            return Ok(Vec::new());
        }
        let salt: String = conn.query_row(
            "SELECT COALESCE(referral_salt, '') FROM community_state",
            [],
            |r| r.get(0),
        )?;
        drop(conn);
        let day = day_of(now);
        let mut ranked: Vec<([u8; 32], EndpointId)> = self
            .reachable_peers(community)?
            .into_iter()
            .map(|peer| {
                let mut h = blake3::Hasher::new();
                h.update(b"osp-referrals-v0");
                h.update(salt.as_bytes());
                h.update(&day.to_be_bytes());
                h.update(community.as_bytes());
                h.update(peer.as_bytes());
                (*h.finalize().as_bytes(), peer)
            })
            .collect();
        ranked.sort_unstable_by_key(|(rank, _)| *rank);
        Ok(ranked
            .into_iter()
            .take(MAX_REFERRALS)
            .map(|(_, peer)| peer)
            .filter(|peer| peer != asker)
            .collect())
    }
}

/// Whether there's a subscription to `community`, active if `active`.
fn subscribed(conn: &rusqlite::Connection, community: &str, active: bool) -> Result<bool> {
    let state: Option<String> = conn
        .query_row(
            "SELECT state FROM community_subscriptions WHERE community = ?1",
            params![community],
            |r| r.get(0),
        )
        .optional()?;
    Ok(state.is_some_and(|s| !active || s == "active"))
}

/// Whether a potential peer from `from` (a referrer, or every introducer
/// together) may be taken: the checks and counting a referral and an
/// introduction share. Counts it if so; the caller inserts it.
fn take_potential(
    tx: &Transaction,
    community: &str,
    peer: &str,
    from: &str,
    a_day: i64,
    now: i64,
) -> Result<Referral> {
    if !subscribed(tx, community, true)? {
        return Ok(Referral::NotSubscribed);
    }
    if kind_of(tx, community, peer)?.is_some() {
        return Ok(Referral::Known);
    }
    let excluded: Option<i64> = tx
        .query_row(
            "SELECT until_ms FROM community_excluded WHERE community = ?1 AND peer = ?2",
            params![community, peer],
            |row| row.get(0),
        )
        .optional()?;
    if excluded.is_some_and(|until| until > now) {
        return Ok(Referral::Excluded);
    }
    if given_today(tx, community, from, now)? >= a_day {
        return Ok(Referral::TooMany);
    }
    if potential_here(tx, community)? >= MAX_POTENTIAL
        || potential_on_node(tx)? >= MAX_POTENTIAL_ON_NODE
    {
        return Ok(Referral::Full);
    }
    tx.execute(
        "DELETE FROM community_excluded WHERE community = ?1 AND peer = ?2",
        params![community, peer],
    )?;
    spend_allowance(tx, community, from, a_day, now)?;
    Ok(Referral::Taken)
}

/// How many `from` gave in `community` this UTC day: a referrer's
/// referrals, or with `INTRODUCTIONS` every introduction.
fn given_today(tx: &Transaction, community: &str, from: &str, now: i64) -> Result<i64> {
    Ok(tx
        .query_row(
            "SELECT count FROM community_referred
             WHERE community = ?1 AND referrer = ?2 AND day = ?3",
            params![community, from, day_of(now)],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

/// Counts one more from `from` today, if fewer than `a_day` came: false,
/// counting nothing, if they had.
fn spend_allowance(
    tx: &Transaction,
    community: &str,
    from: &str,
    a_day: i64,
    now: i64,
) -> Result<bool> {
    if given_today(tx, community, from, now)? >= a_day {
        return Ok(false);
    }
    let day = day_of(now);
    tx.execute(
        "INSERT INTO community_referred (community, referrer, day, count)
         VALUES (?1, ?2, ?3, 1)
         ON CONFLICT (community, referrer, day) DO UPDATE SET count = count + 1",
        params![community, from, day],
    )?;
    tx.execute(
        "DELETE FROM community_referred WHERE day < ?1",
        params![day],
    )?;
    Ok(true)
}

/// Whether `peer` waits in `community` as a referral.
fn waiting_referral(tx: &Transaction, community: &str, peer: &str) -> Result<bool> {
    Ok(tx
        .query_row(
            "SELECT 1 FROM community_peers
             WHERE community = ?1 AND peer = ?2 AND kind = 'potential' AND source = 'referral'",
            params![community, peer],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn kind_of(conn: &rusqlite::Connection, community: &str, peer: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT kind FROM community_peers WHERE community = ?1 AND peer = ?2",
            params![community, peer],
            |r| r.get(0),
        )
        .optional()?)
}

fn potential_here(tx: &Transaction, community: &str) -> Result<i64> {
    Ok(tx.query_row(
        "SELECT COUNT(*) FROM community_peers WHERE community = ?1 AND kind = 'potential'",
        params![community],
        |r| r.get(0),
    )?)
}

fn potential_on_node(tx: &Transaction) -> Result<i64> {
    Ok(tx.query_row(
        "SELECT COUNT(*) FROM community_peers WHERE kind = 'potential'",
        [],
        |r| r.get(0),
    )?)
}

/// Makes room for the owner's contact: the newest referral or
/// introduction still waiting goes, in `community` or on the node. If there's none, the contact is
/// taken anyway: only the owner adds contacts.
fn drop_newest_referral(tx: &Transaction, community: Option<&str>) -> Result<()> {
    tx.execute(
        "DELETE FROM community_peers WHERE rowid = (
             SELECT rowid FROM community_peers
             WHERE kind = 'potential' AND source != 'contact'
               AND (?1 IS NULL OR community = ?1)
             ORDER BY added_ms DESC, rowid DESC LIMIT 1)",
        params![community],
    )?;
    Ok(())
}

fn drop_oldest_reachable(tx: &Transaction, community: Option<&str>) -> Result<()> {
    tx.execute(
        "DELETE FROM community_peers WHERE rowid = (
             SELECT rowid FROM community_peers
             WHERE kind = 'reachable' AND (?1 IS NULL OR community = ?1)
             ORDER BY served_ms, rowid LIMIT 1)",
        params![community],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;
    use osp_proto::community::CommunityId;
    use tempfile::TempDir;

    use super::*;
    use crate::db::partners::Swarm;

    /// 2027-01-15, in Unix milliseconds.
    const T0: i64 = 1_800_000_000_000;

    fn open() -> (TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        (dir, db)
    }

    fn node(n: u32) -> EndpointId {
        let mut seed = [0; 32];
        seed[..4].copy_from_slice(&n.to_be_bytes());
        seed[31] = 1;
        SecretKey::from_bytes(&seed).public()
    }

    fn community(n: u32) -> CommunityId {
        let mut bytes = [0; 32];
        bytes[..4].copy_from_slice(&n.to_be_bytes());
        CommunityId::from_bytes(bytes)
    }

    fn subscribed(db: &Db, n: u32) -> CommunityId {
        let c = community(n);
        db.activate_subscription(&c, T0).unwrap();
        c
    }

    /// A potential peer gets 3 tries a day apart; one that never serves is
    /// dropped and refused from referrals for 30 days, but the owner can
    /// add it back whenever.
    #[test]
    fn a_potential_peer_gets_three_tries_a_day_apart_then_is_excluded() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let (bob, carol) = (node(1), node(2));
        assert_eq!(
            db.add_referral(&gardeners, &carol, &bob, T0).unwrap(),
            Referral::Taken
        );
        let mut now = T0;
        for try_no in 1..=MAX_TRIES {
            assert_eq!(
                db.potential_due(&gardeners, now).unwrap(),
                [carol],
                "try {try_no}"
            );
            assert!(db.note_try(&gardeners, &carol, now).unwrap());
            assert_eq!(
                db.note_try_failed(&gardeners, &carol, false, now).unwrap(),
                (try_no == MAX_TRIES).then_some(TriesOut::Excluded)
            );
            // Not due again within the day.
            assert!(
                db.potential_due(&gardeners, now + TRY_EVERY_MS - 1)
                    .unwrap()
                    .is_empty()
            );
            now += TRY_EVERY_MS;
        }
        assert!(db.potential_peers(&gardeners).unwrap().is_empty());
        let dave = node(3);
        assert_eq!(
            db.add_referral(&gardeners, &carol, &dave, now).unwrap(),
            Referral::Excluded
        );
        assert_eq!(
            db.add_referral(
                &gardeners,
                &carol,
                &dave,
                now - TRY_EVERY_MS + EXCLUDED_FOR_MS
            )
            .unwrap(),
            Referral::Taken
        );
        // The owner's contact is taken despite the exclusion, and lifts it.
        let (birds, erin) = (subscribed(&db, 2), node(4));
        db.add_referral(&birds, &erin, &bob, T0).unwrap();
        for day in 0..MAX_TRIES {
            let at = T0 + day * TRY_EVERY_MS;
            db.note_try(&birds, &erin, at).unwrap();
            db.note_try_failed(&birds, &erin, false, at).unwrap();
        }
        assert!(db.potential_peers(&birds).unwrap().is_empty());
        db.add_contact(&birds, &erin, now).unwrap();
        assert_eq!(db.potential_due(&birds, now).unwrap(), [erin]);
    }

    /// A busy answer spends a try but never counts toward an exclusion
    /// (ADR 0047 §4.2, busy peers): a potential peer whose tries ran out with any of
    /// them busy is let go, and a referral can bring it back at once.
    #[test]
    fn a_busy_try_spends_a_try_but_never_excludes() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let (bob, carol, dave) = (node(1), node(2), node(3));
        for peer in [carol, dave] {
            db.add_referral(&gardeners, &peer, &bob, T0).unwrap();
        }
        // Carol: two failures and one busy answer. Dave: busy every time.
        for try_no in 1..=MAX_TRIES {
            let at = T0 + (try_no - 1) * TRY_EVERY_MS;
            for (peer, busy) in [(carol, try_no == 2), (dave, true)] {
                assert!(db.note_try(&gardeners, &peer, at).unwrap());
                assert_eq!(
                    db.note_try_failed(&gardeners, &peer, busy, at).unwrap(),
                    (try_no == MAX_TRIES).then_some(TriesOut::Dropped),
                    "try {try_no}"
                );
            }
        }
        assert!(db.potential_peers(&gardeners).unwrap().is_empty());
        let later = T0 + MAX_TRIES * TRY_EVERY_MS;
        for peer in [carol, dave] {
            assert_eq!(
                db.add_referral(&gardeners, &peer, &node(4), later).unwrap(),
                Referral::Taken,
                "not excluded"
            );
        }
    }

    /// Referrals are bounded: 8 from one referrer a day, 32 waiting for a
    /// community, and a full table drops the new one. The owner's contact
    /// takes the newest referral's place.
    #[test]
    fn referrals_are_bounded_and_the_owners_contact_always_gets_in() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let bob = node(1);
        let taken = (0..10)
            .filter(|i| {
                db.add_referral(&gardeners, &node(100 + i), &bob, T0)
                    .unwrap()
                    == Referral::Taken
            })
            .count();
        assert_eq!(taken as i64, MAX_REFERRED_A_DAY);
        assert_eq!(
            db.add_referral(&gardeners, &node(200), &bob, T0 + DAY_MS)
                .unwrap(),
            Referral::Taken
        );
        // From many referrers, up to 32 waiting.
        let mut n = 300;
        while db.potential_peers(&gardeners).unwrap().len() < MAX_POTENTIAL as usize {
            let referrer = node(n);
            for _ in 0..MAX_REFERRED_A_DAY {
                n += 1;
                let _ = db.add_referral(&gardeners, &node(n), &referrer, T0 + n as i64);
            }
            n += 1;
        }
        let waiting = db.potential_peers(&gardeners).unwrap();
        assert_eq!(waiting.len() as i64, MAX_POTENTIAL);
        assert_eq!(
            db.add_referral(&gardeners, &node(9_000), &node(8_999), T0)
                .unwrap(),
            Referral::Full
        );
        assert_eq!(db.potential_peers(&gardeners).unwrap(), waiting);
        // Known, of either kind, is no news.
        assert_eq!(
            db.add_referral(&gardeners, &waiting[0], &node(8_999), T0)
                .unwrap(),
            Referral::Known
        );

        let newest = *waiting
            .iter()
            .max_by_key(|p| {
                db.conn()
                    .query_row(
                        "SELECT added_ms FROM community_peers WHERE peer = ?1",
                        params![p.to_string()],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap()
            })
            .unwrap();
        let kims_pick = node(9_001);
        db.add_contact(&gardeners, &kims_pick, T0 + 10 * DAY_MS)
            .unwrap();
        let now_waiting = db.potential_peers(&gardeners).unwrap();
        assert_eq!(now_waiting.len() as i64, MAX_POTENTIAL);
        assert!(now_waiting.contains(&kims_pick));
        assert!(!now_waiting.contains(&newest));

        // None for a community not subscribed to, or paused.
        let birds = community(2);
        assert_eq!(
            db.add_referral(&birds, &node(1), &bob, T0).unwrap(),
            Referral::NotSubscribed
        );
        db.add_contact(&birds, &node(1), T0).unwrap();
        assert!(db.potential_peers(&birds).unwrap().is_empty());
    }

    /// The node's potential peers stop at 1,024 across communities, and its
    /// tries at 256 a day.
    #[test]
    fn the_node_wide_bounds_hold() {
        let (_dir, db) = open();
        let mut n = 0;
        for c in 0..40 {
            let community = subscribed(&db, c);
            for r in 0..4 {
                let referrer = node(1_000_000 + c * 10 + r);
                for _ in 0..MAX_REFERRED_A_DAY {
                    n += 1;
                    let _ = db.add_referral(&community, &node(n), &referrer, T0);
                }
            }
        }
        let all: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM community_peers WHERE kind = 'potential'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(all, MAX_POTENTIAL_ON_NODE);

        let mut tried = 0;
        'all: for c in 0..40 {
            for peer in db.potential_due(&community(c), T0).unwrap() {
                if !db.note_try(&community(c), &peer, T0).unwrap() {
                    break 'all;
                }
                tried += 1;
            }
        }
        // All referrals: they stop short of the tries kept for introductions
        // (`the_days_last_tries_are_kept_for_introductions`).
        assert_eq!(tried, MAX_TRIES_A_DAY - TRIES_KEPT_FOR_FIRST);
        // A new day, new tries.
        let c = community(0);
        let peer = db.potential_due(&c, T0 + DAY_MS).unwrap()[0];
        assert!(db.note_try(&c, &peer, T0 + DAY_MS).unwrap());
    }

    /// A peer is reachable once it serves a checked record, for 14 days
    /// from the last; a full table lets the oldest go. Only a peer already
    /// in the table can become reachable.
    #[test]
    fn reachable_peers_last_14_days_and_the_oldest_goes_first() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let stranger = node(7);
        db.note_served(&gardeners, &stranger, T0).unwrap();
        assert!(db.reachable_peers(&gardeners).unwrap().is_empty());

        for i in 0..=MAX_REACHABLE {
            let peer = node(100 + i as u32);
            db.add_contact(&gardeners, &peer, T0).unwrap();
            db.note_served(&gardeners, &peer, T0 + i).unwrap();
        }
        let reachable = db.reachable_peers(&gardeners).unwrap();
        assert_eq!(reachable.len() as i64, MAX_REACHABLE);
        assert!(!reachable.contains(&node(100)), "the oldest went");
        // Served again keeps one; the rest are forgotten after 14 days.
        let kept = node(150);
        db.note_served(&gardeners, &kept, T0 + 13 * DAY_MS).unwrap();
        assert!(!db.needs_check(&gardeners, &kept, T0 + 13 * DAY_MS).unwrap());
        assert!(db.needs_check(&gardeners, &kept, T0 + 14 * DAY_MS).unwrap());
        assert_eq!(
            db.forget_quiet_peers(T0 + REACHABLE_FOR_MS + MAX_REACHABLE)
                .unwrap() as i64,
            MAX_REACHABLE - 1
        );
        assert_eq!(db.reachable_peers(&gardeners).unwrap(), [kept]);
    }

    /// Referrals go only to reachable peers of an active subscription, and
    /// name at most 8 reachable peers, the same all day to anyone asking.
    #[test]
    fn referrals_go_to_reachable_peers_and_are_the_same_all_day() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let peers: Vec<EndpointId> = (0..20).map(|i| node(100 + i)).collect();
        for p in &peers {
            db.add_contact(&gardeners, p, T0).unwrap();
            db.note_served(&gardeners, p, T0).unwrap();
        }
        let (waiting, stranger) = (node(1), node(2));
        db.add_contact(&gardeners, &waiting, T0).unwrap();
        for asker in [waiting, stranger] {
            assert!(db.referrals_for(&gardeners, &asker, T0).unwrap().is_empty());
        }
        // Someone outside the day's 8 is told all 8; anyone else the same
        // less themselves, all day.
        let outside = peers
            .iter()
            .find(|p| db.referrals_for(&gardeners, p, T0).unwrap().len() == MAX_REFERRALS)
            .unwrap();
        let day = db.referrals_for(&gardeners, outside, T0).unwrap();
        assert!(day.iter().all(|p| peers.contains(p)));
        let late = T0 - T0.rem_euclid(DAY_MS) + DAY_MS - 1;
        for asker in &peers {
            let mut want = day.clone();
            want.retain(|p| p != asker);
            assert_eq!(db.referrals_for(&gardeners, asker, late).unwrap(), want);
        }
        // Paused: none to anyone.
        db.move_subscription(
            &gardeners,
            osp_proto::rpc::SubscriptionState::Active,
            osp_proto::rpc::SubscriptionState::Paused,
        )
        .unwrap();
        assert!(
            db.referrals_for(&gardeners, &peers[0], T0)
                .unwrap()
                .is_empty()
        );
    }

    /// Introductions: 8 a community a day, only for an active
    /// subscription, never of a known or excluded peer, and the owner's
    /// contact can take an introduction's place.
    #[test]
    fn introductions_are_bounded_leads() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let taken = (0..10)
            .filter(|i| {
                db.add_introduction(&gardeners, &node(100 + i), T0).unwrap() == Referral::Taken
            })
            .count();
        assert_eq!(taken as i64, MAX_INTRODUCED_A_DAY);
        assert_eq!(
            db.add_introduction(&gardeners, &node(100), T0).unwrap(),
            Referral::Known
        );
        assert_eq!(
            db.add_introduction(&gardeners, &node(200), T0 + DAY_MS)
                .unwrap(),
            Referral::Taken
        );
        // Only potential: none reachable, none referred.
        assert!(db.reachable_peers(&gardeners).unwrap().is_empty());
        assert!(
            db.referrals_for(&gardeners, &node(100), T0)
                .unwrap()
                .is_empty()
        );
        // An excluded peer can't come back by introducing itself.
        for day in 0..MAX_TRIES {
            let at = T0 + day * TRY_EVERY_MS;
            db.note_try(&gardeners, &node(101), at).unwrap();
            db.note_try_failed(&gardeners, &node(101), false, at)
                .unwrap();
        }
        assert_eq!(
            db.add_introduction(&gardeners, &node(101), T0 + 5 * DAY_MS)
                .unwrap(),
            Referral::Excluded
        );
        // Paused, or not subscribed: none.
        let birds = community(2);
        assert_eq!(
            db.add_introduction(&birds, &node(1), T0).unwrap(),
            Referral::NotSubscribed
        );
    }

    /// A peer that introduced itself, or the owner's contact, not tried
    /// yet, is tried before the leads referrals brought, oldest first; once
    /// tried, it's one of the rest (ADR 0047 §4.2, amended 2026-12-16).
    #[test]
    fn introduced_peers_and_contacts_are_tried_first() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let bob = node(1);
        let (carol, dave, kim, erin) = (node(2), node(3), node(4), node(5));
        db.add_referral(&gardeners, &carol, &bob, T0).unwrap();
        db.add_introduction(&gardeners, &kim, T0 + 1).unwrap();
        db.add_referral(&gardeners, &dave, &bob, T0 + 2).unwrap();
        db.add_contact(&gardeners, &erin, T0 + 3).unwrap();
        assert_eq!(db.potential_first(&gardeners).unwrap(), [kim, erin]);
        assert_eq!(db.potential_due(&gardeners, T0 + 4).unwrap().len(), 4);
        assert!(db.note_try(&gardeners, &kim, T0 + 4).unwrap());
        db.note_try_failed(&gardeners, &kim, false, T0 + 4).unwrap();
        assert_eq!(db.potential_first(&gardeners).unwrap(), [erin]);
        // Another community's are its own.
        assert!(db.potential_first(&community(2)).unwrap().is_empty());
    }

    /// Referrals stop 8 short of the day's 256 tries, so the last are kept
    /// for peers that introduced themselves or the owner added; none goes
    /// past 256 (amended 2026-12-16).
    #[test]
    fn the_days_last_tries_are_kept_for_introductions() {
        let (_dir, db) = open();
        let mut referred = Vec::new();
        let mut n = 0;
        'fill: for c in 0..40 {
            let community = subscribed(&db, c);
            for r in 0..4 {
                let referrer = node(1_000_000 + c * 10 + r);
                for _ in 0..MAX_REFERRED_A_DAY {
                    n += 1;
                    if db
                        .add_referral(&community, &node(n), &referrer, T0)
                        .unwrap()
                        == Referral::Taken
                    {
                        referred.push((community, node(n)));
                    }
                    if referred.len() as i64 > MAX_TRIES_A_DAY {
                        break 'fill;
                    }
                }
            }
        }
        let tried = referred
            .iter()
            .take_while(|(c, p)| db.note_try(c, p, T0).unwrap())
            .count() as i64;
        assert_eq!(tried, MAX_TRIES_A_DAY - TRIES_KEPT_FOR_FIRST);
        // The kept tries go to introductions, then none is left.
        let gardeners = subscribed(&db, 99);
        let introduced: Vec<EndpointId> = (0..TRIES_KEPT_FOR_FIRST + 1)
            .map(|i| node(5_000_000 + i as u32))
            .collect();
        for (i, p) in introduced.iter().enumerate() {
            let day = T0 + (i as i64 / MAX_INTRODUCED_A_DAY) * 60_000;
            let _ = db.add_introduction(&gardeners, p, day);
        }
        let firsts = db.potential_first(&gardeners).unwrap();
        assert_eq!(firsts.len() as i64, MAX_INTRODUCED_A_DAY);
        for p in &firsts {
            assert!(db.note_try(&gardeners, p, T0).unwrap());
        }
        let (last_c, last_p) = referred[tried as usize];
        assert!(!db.note_try(&last_c, &last_p, T0).unwrap());
        db.add_contact(&gardeners, &node(6_000_000), T0).unwrap();
        assert!(!db.note_try(&gardeners, &node(6_000_000), T0).unwrap());
    }

    /// Only a first try draws on the kept tries: Kim introduced herself and
    /// her first try failed; a day later, with the referrals' share spent,
    /// her second waits like a referral's, while Jimmy's first, new that
    /// day, still goes (amended 2026-12-16).
    #[test]
    fn only_first_tries_draw_on_the_kept_tries() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let (kim, jimmy) = (node(1), node(2));
        db.add_introduction(&gardeners, &kim, T0).unwrap();
        assert!(db.note_try(&gardeners, &kim, T0).unwrap());
        db.note_try_failed(&gardeners, &kim, false, T0).unwrap();
        let next_day = T0 + DAY_MS;
        let mut n = 100;
        let mut spent = 0;
        'fill: for c in 2..60 {
            let community = subscribed(&db, c);
            for r in 0..4 {
                let referrer = node(1_000_000 + c * 10 + r);
                for _ in 0..MAX_REFERRED_A_DAY {
                    n += 1;
                    if db
                        .add_referral(&community, &node(n), &referrer, next_day)
                        .unwrap()
                        == Referral::Taken
                    {
                        if !db.note_try(&community, &node(n), next_day).unwrap() {
                            break 'fill;
                        }
                        spent += 1;
                    }
                }
            }
        }
        assert_eq!(spent, MAX_TRIES_A_DAY - TRIES_KEPT_FOR_FIRST);
        assert_eq!(db.potential_due(&gardeners, next_day).unwrap(), [kim]);
        assert!(!db.note_try(&gardeners, &kim, next_day).unwrap());
        db.add_introduction(&gardeners, &jimmy, next_day).unwrap();
        assert_eq!(db.potential_first(&gardeners).unwrap(), [jimmy]);
        assert!(db.note_try(&gardeners, &jimmy, next_day).unwrap());
    }

    /// Kim, waiting as one of Bob's referrals, introduces herself: she's an
    /// introduction now, tried first and counted in the day's 8, with her
    /// tries as they were. Once the day's 8 came she stays a referral, and
    /// a reachable peer introducing itself is only known (amended
    /// 2026-12-16).
    #[test]
    fn a_waiting_referral_that_introduces_itself_is_tried_first() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let bob = node(1);
        let (kim, jimmy, carol) = (node(2), node(3), node(4));
        for p in [kim, jimmy, carol] {
            db.add_referral(&gardeners, &p, &bob, T0).unwrap();
        }
        assert!(db.potential_first(&gardeners).unwrap().is_empty());
        assert_eq!(
            db.add_introduction(&gardeners, &kim, T0 + 1).unwrap(),
            Referral::Taken
        );
        assert_eq!(db.potential_first(&gardeners).unwrap(), [kim]);
        // Jimmy was tried once already: an introduction now, but not tried
        // first, and his tries go on from one.
        assert!(db.note_try(&gardeners, &jimmy, T0 + 2).unwrap());
        db.note_try_failed(&gardeners, &jimmy, false, T0 + 2)
            .unwrap();
        assert_eq!(
            db.add_introduction(&gardeners, &jimmy, T0 + 3).unwrap(),
            Referral::Taken
        );
        assert_eq!(db.potential_first(&gardeners).unwrap(), [kim]);
        assert!(
            !db.potential_due(&gardeners, T0 + 4)
                .unwrap()
                .contains(&jimmy)
        );
        // Kim and Jimmy took 2 of the day's 8.
        for i in 0..MAX_INTRODUCED_A_DAY - 2 {
            assert_eq!(
                db.add_introduction(&gardeners, &node(100 + i as u32), T0 + 5)
                    .unwrap(),
                Referral::Taken
            );
        }
        assert_eq!(
            db.add_introduction(&gardeners, &carol, T0 + 6).unwrap(),
            Referral::TooMany
        );
        assert!(!db.potential_first(&gardeners).unwrap().contains(&carol));
        // A reachable peer is known, as before.
        db.note_served(&gardeners, &kim, T0 + 7).unwrap();
        assert_eq!(
            db.add_introduction(&gardeners, &kim, T0 + DAY_MS).unwrap(),
            Referral::Known
        );
    }

    /// A reachable peer that didn't answer isn't picked for an hour; serving
    /// again clears it.
    #[test]
    fn an_unanswered_reachable_peer_waits_an_hour() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let bob = node(1);
        db.add_contact(&gardeners, &bob, T0).unwrap();
        db.note_served(&gardeners, &bob, T0).unwrap();
        assert_eq!(db.reachable_ready(&gardeners, T0).unwrap(), [bob]);
        db.note_unanswered(&gardeners, &bob, T0).unwrap();
        assert!(
            db.reachable_ready(&gardeners, T0 + RETRY_AFTER_MS - 1)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            db.reachable_ready(&gardeners, T0 + RETRY_AFTER_MS).unwrap(),
            [bob]
        );
        // Still reachable meanwhile, and referred.
        assert_eq!(db.reachable_peers(&gardeners).unwrap(), [bob]);
        db.note_unanswered(&gardeners, &bob, T0 + 2 * RETRY_AFTER_MS)
            .unwrap();
        db.note_served(&gardeners, &bob, T0 + 2 * RETRY_AFTER_MS + 1)
            .unwrap();
        assert_eq!(
            db.reachable_ready(&gardeners, T0 + 2 * RETRY_AFTER_MS + 1)
                .unwrap(),
            [bob]
        );
    }

    #[test]
    fn a_community_swarm_key_never_matches_an_authors() {
        let author = SecretKey::from_bytes(&[5; 32]).public();
        let same_bytes = CommunityId::from_bytes(*author.as_bytes());
        assert_ne!(author.swarm_key(), same_bytes.swarm_key());
        assert!(same_bytes.swarm_key().starts_with("community:"));
    }

    const HOUR_MS: i64 = REFERRAL_RETRY_AFTER_MS;

    fn ask(db: &Db, c: &CommunityId, peer: &EndpointId, at: i64) -> ReferralTurn {
        db.take_referral_turn(c, peer, at).unwrap()
    }

    /// Asked for referrals once a day once answered with one; after an
    /// unsuccessful ask, retried at least an hour apart, 6 times in a UTC
    /// day (ADR 0047 §4.2, amended 2026-12-07 and 2026-12-16).
    #[test]
    fn a_reachable_peer_is_asked_again_after_an_unsuccessful_ask() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let bob = node(1);
        db.add_contact(&gardeners, &bob, T0).unwrap();
        assert_eq!(
            ask(&db, &gardeners, &bob, T0),
            ReferralTurn::NotDue,
            "not yet reachable"
        );
        db.note_served(&gardeners, &bob, T0).unwrap();
        let ReferralTurn::Ask { id, retry: 0 } = ask(&db, &gardeners, &bob, T0) else {
            panic!("the first ask");
        };
        db.note_referral_answer(id, false).unwrap();
        // An hour apart, then up to 6 retries.
        assert_eq!(
            ask(&db, &gardeners, &bob, T0 + HOUR_MS - 1),
            ReferralTurn::NotDue
        );
        for n in 1..=MAX_REFERRAL_RETRIES {
            let ReferralTurn::Ask { id, retry } = ask(&db, &gardeners, &bob, T0 + n * HOUR_MS)
            else {
                panic!("retry {n}");
            };
            assert_eq!(i64::from(retry), n);
            db.note_referral_answer(id, false).unwrap();
        }
        let after = T0 + 7 * HOUR_MS;
        assert_eq!(ask(&db, &gardeners, &bob, after), ReferralTurn::Spent);
        // By the UTC day, as Bob counts the introductions he takes: spent
        // to the day's end, and due again as the next begins, with the
        // first of that day's asks, not 24 hours after the first.
        let midnight = (day_of(T0) + 1) * DAY_MS;
        assert!(midnight < T0 + DAY_MS);
        assert_eq!(
            ask(&db, &gardeners, &bob, midnight - 1),
            ReferralTurn::Spent
        );
        let ReferralTurn::Ask { id, retry: 0 } = ask(&db, &gardeners, &bob, midnight) else {
            panic!("the next UTC day");
        };
        db.note_referral_answer(id, false).unwrap();
        assert_eq!(
            ask(&db, &gardeners, &bob, midnight + HOUR_MS - 1),
            ReferralTurn::NotDue
        );
        // Answered with a referral: then once a day, as before.
        let at = midnight + HOUR_MS;
        let ReferralTurn::Ask { id, retry: 1 } = ask(&db, &gardeners, &bob, at) else {
            panic!("an hour later");
        };
        // From the first unsuccessful ask still kept: the first of all.
        assert_eq!(db.note_referral_answer(id, true).unwrap(), Some(at - T0));
        assert_eq!(
            ask(&db, &gardeners, &bob, at + 2 * HOUR_MS),
            ReferralTurn::NotDue
        );
        assert_eq!(
            ask(&db, &gardeners, &bob, at + DAY_MS - 1),
            ReferralTurn::NotDue
        );
        assert!(matches!(
            ask(&db, &gardeners, &bob, at + DAY_MS),
            ReferralTurn::Ask { retry: 0, .. }
        ));
        // An ask under way, never answered, counts as unsuccessful.
        let carol = node(2);
        db.add_contact(&gardeners, &carol, T0).unwrap();
        db.note_served(&gardeners, &carol, T0).unwrap();
        assert!(matches!(
            ask(&db, &gardeners, &carol, T0),
            ReferralTurn::Ask { retry: 0, .. }
        ));
        assert!(matches!(
            ask(&db, &gardeners, &carol, T0 + HOUR_MS),
            ReferralTurn::Ask { retry: 1, .. }
        ));
    }

    /// Retries draw on the node's 64 a UTC day, every community together;
    /// first asks don't. No other bound moves.
    #[test]
    fn referral_retries_are_bounded_on_the_node() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let birds = subscribed(&db, 2);
        let peers: Vec<EndpointId> = (1..=40).map(node).collect();
        for (c, p) in [&gardeners, &birds]
            .into_iter()
            .flat_map(|c| peers.iter().map(move |p| (c, p)))
        {
            db.add_contact(c, p, T0).unwrap();
            db.note_served(c, p, T0).unwrap();
            let ReferralTurn::Ask { id, retry: 0 } = ask(&db, c, p, T0) else {
                panic!("first asks");
            };
            db.note_referral_answer(id, false).unwrap();
        }
        let dave = node(99);
        db.add_contact(&gardeners, &dave, T0).unwrap();
        db.note_served(&gardeners, &dave, T0).unwrap();
        let tries_before = db.community_table_rows().unwrap();
        let mut retried = 0;
        for (c, p) in [&gardeners, &birds]
            .into_iter()
            .flat_map(|c| peers.iter().map(move |p| (c, p)))
        {
            match ask(&db, c, p, T0 + HOUR_MS) {
                ReferralTurn::Ask { retry: 1, .. } => retried += 1,
                ReferralTurn::NoAllowance => {}
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(retried, MAX_REFERRAL_RETRIES_ON_NODE);
        // A first ask still goes.
        assert!(matches!(
            ask(&db, &gardeners, &dave, T0 + HOUR_MS),
            ReferralTurn::Ask { retry: 0, .. }
        ));
        // Spent to the UTC day's end; the next day, retries again. The
        // day's first ask of a peer is a first ask, then a retry.
        let midnight = (day_of(T0) + 1) * DAY_MS;
        assert_eq!(
            ask(&db, &birds, &peers[38], midnight - HOUR_MS),
            ReferralTurn::NoAllowance
        );
        let ReferralTurn::Ask { id, retry: 0 } = ask(&db, &birds, &peers[38], midnight) else {
            panic!("the day's first ask");
        };
        db.note_referral_answer(id, false).unwrap();
        assert!(matches!(
            ask(&db, &birds, &peers[38], midnight + HOUR_MS),
            ReferralTurn::Ask { retry: 1, .. }
        ));
        // A day after the retries, the allowance is back: a first ask
        // (the earlier ones aged out), then a retry.
        let later = T0 + DAY_MS + HOUR_MS + 1;
        let ReferralTurn::Ask { id, retry: 0 } = ask(&db, &birds, &peers[39], later) else {
            panic!("a first ask a day later");
        };
        db.note_referral_answer(id, false).unwrap();
        assert!(matches!(
            ask(&db, &birds, &peers[39], later + HOUR_MS),
            ReferralTurn::Ask { retry: 1, .. }
        ));
        // Asks leave the other tables as they were: tries, exclusions,
        // referrals and introductions taken.
        let after = db.community_table_rows().unwrap();
        let other = |rows: &[(String, u64)]| -> Vec<(String, u64)> {
            rows.iter()
                .filter(|(t, _)| t != "community_referral_asks")
                .cloned()
                .collect()
        };
        assert_eq!(other(&tries_before), other(&after));
    }
}
