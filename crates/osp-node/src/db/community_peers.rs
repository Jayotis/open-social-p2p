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
//! - **Not carrying** (amended 2026-12-22, part 2): a reachable peer whose
//!   answer, asked for the founding record, ended without it. Its node left
//!   the community, paused it or never had it: all three answer alike. It
//!   stays on the list but is no use to Kim's node, so nothing is asked of
//!   it and nothing told, but for the founding record again: 1 day after
//!   the first such answer, 2 days after the first recheck that counted and
//!   4 days after the second. A recheck counts only if it's answered
//!   without the record too, and the third that does takes the peer off the
//!   list, with no exclusion. One that brings the record makes it an
//!   ordinary peer again, as it was. No answer, a busy one, one cut short
//!   and a record that fails its checks are none of them this sign.
//!
//! A potential peer that answers without the founding record is dropped at
//! once, and not taken again that UTC day, but by the owner.
//!
//! **Back from a pause** (part 2, item 8). A peer that isn't carrying the
//! community and introduces itself says it carries it again: its next
//! recheck is brought forward to that moment, and is the same recheck made
//! early. While this node's own subscription is paused, its peers don't
//! age (`db::subscriptions::back_from_pause`).
//!
//! Working partners are ADR 0023's record (`db::partners`), with the
//! community as the swarm. Asking Kim's node for records never puts the
//! asker in any of these tables: that comes from a viewing endpoint, which
//! says nothing of whose node it is. An introduction does, and only as a
//! potential peer: Kim's node must reach it, and it must serve checked
//! records, before it's reachable.
//!
//! **An asker as a lead** (ADR 0047, amended 2026-12-23). A
//! request for referrals comes from the asker's community media endpoint,
//! as an introduction does. While Kim's node is short of leads
//! (`community_leads`), it takes an asker that isn't on its list as a
//! potential peer, counted in the day's 8 with the introductions
//! (`add_asker`). A node whose peers all pull from it, and that knows none
//! of them, has no other way to learn of one. With its peers, a node keeps
//! nothing of who asked.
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

use super::{
    Db,
    community_leads::{carries_again, is_contact, keep_contact, seen_not_carrying, short_now},
    day_of,
};
use crate::db::carriers::DAY_MS;

/// What an answer without the founding record made of the peer that gave
/// it (`note_not_carrying`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sign {
    /// A reachable peer's first, or the first since the owner added it
    /// again: it isn't carrying the community, and its rechecks begin.
    First,
    /// A recheck of one that isn't, which counts: the next comes later.
    Counted,
    /// The third recheck that counts: it left the list, with no exclusion.
    Left,
    /// A potential peer's: dropped, and not taken as one again today.
    Lead,
}

/// What became of a potential peer whose last try failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TriesOut {
    /// Every try failed without a busy answer: dropped, and not taken from
    /// a referral for `EXCLUDED_FOR_MS`.
    Excluded,
    /// At least one try was answered busy, or it's one of the owner's
    /// contacts: dropped with no exclusion.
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
/// When a peer that isn't carrying the community is asked for its founding
/// record again: this long after the first sign, then after each recheck
/// that counted (ADR 0047, amended 2026-12-22, part 2). So it leaves the
/// list no sooner than 7 days after the first sign.
pub(crate) const RECHECK_AFTER_MS: [i64; 3] = [DAY_MS, 2 * DAY_MS, 4 * DAY_MS];
/// Rechecks of one peer a UTC day, those that don't count among them.
pub(crate) const MAX_RECHECKS_A_DAY: i64 = 3;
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
/// How long after a peer came to serve a node short of leads repeats an
/// unanswered ask of it after a pull that brought nothing new.
pub(crate) const REPEAT_QUIETLY_FOR_MS: i64 = DAY_MS;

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
    /// An introduction from a peer that isn't carrying the community: its
    /// next recheck is brought forward to now. Answered as `Known`.
    Back,
    /// Its tries ran out lately, or it answered today without the founding
    /// record.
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
    /// potential, and left as it is if reachable; if it isn't carrying the
    /// community, it's asked again at the next round and its three rechecks
    /// start over from that answer, so it never leaves the list sooner for
    /// having been added. Nothing without a subscription.
    ///
    /// It's also kept among the community's contacts, 8 at most, until the
    /// owner removes it or unsubscribes (amended 2026-12-22, part 4;
    /// `db::community_leads`): from there the node may try it again when
    /// it's short of leads, whatever became of it on this list. True if
    /// it's kept. A ninth is taken as a lead all the same, and not kept.
    pub(crate) fn add_contact(
        &self,
        community: &CommunityId,
        contact: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), contact.to_string());
        if !subscribed(&tx, &c, false)? {
            return Ok(false);
        }
        let kept = keep_contact(&tx, &c, &p, now)?;
        tx.execute(
            "DELETE FROM community_excluded WHERE community = ?1 AND peer = ?2",
            params![c, p],
        )?;
        // Nor is it held back as an anchor for having answered that it
        // doesn't carry the community (part 4).
        carries_again(&tx, &c, &p)?;
        // The owner reaches a node she chose whatever this one made of it
        // (§4.2), so it isn't left to wait for its date.
        tx.execute(
            "UPDATE community_peers SET recheck_ms = ?3, rechecks = NULL, tries = 0,
                 tried_ms = NULL, failed_ms = NULL
             WHERE community = ?1 AND peer = ?2 AND recheck_ms IS NOT NULL",
            params![c, p, now],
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
        Ok(kept)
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
    ///
    /// One that is a peer noted as not carrying the community says by it
    /// that it carries it again (amended 2026-12-22, part 2, item 8): its
    /// next recheck is brought forward to `now`, and answered `Known` as
    /// any peer's introduction is (`Referral::Back`). It's that recheck
    /// made early, not one more: it counts if the answer comes without the
    /// record again, it's one of the UTC day's 3, and it waits out an hour
    /// after a failed one.
    /// So introducing itself over and over has the peer asked 3 times a day
    /// at most, and off the list after three such answers. It draws on none
    /// of the day's 8, which are for nodes this one doesn't know.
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
            Referral::Known => {
                let forward = tx.execute(
                    "UPDATE community_peers SET recheck_ms = ?3
                     WHERE community = ?1 AND peer = ?2 AND recheck_ms > ?3",
                    params![c, p, now],
                )?;
                if forward == 0 {
                    return Ok(Referral::Known);
                }
                tx.commit()?;
                Ok(Referral::Back)
            }
            other => Ok(other),
        }
    }

    /// `asker` asked this node for referrals in `community`, from its
    /// community media endpoint (ADR 0047, amended 2026-12-23).
    /// If this node is short of leads at `now` it takes the asker as a
    /// potential peer, by the checks an introduction passes and out of the
    /// same 8 a UTC day: the subscription is active, the asker isn't a peer
    /// already or lately excluded, and a place for a lead is free. None if
    /// the node isn't short: then nothing is looked at, and nothing kept.
    ///
    /// The asker is a lead like one a referral brought. It isn't tried
    /// ahead of others, takes nobody's place when the table is full, and
    /// must serve a checked founding record to become a peer. Once it
    /// waits for its first try the node isn't short, so one is taken at a
    /// time. Nothing is kept of an asker that isn't taken.
    pub(crate) fn add_asker(
        &self,
        community: &CommunityId,
        asker: &EndpointId,
        now: i64,
    ) -> Result<Option<Referral>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), asker.to_string());
        if !short_now(&tx, &c, now)? {
            return Ok(None);
        }
        let taken = take_potential(&tx, &c, &p, INTRODUCTIONS, MAX_INTRODUCED_A_DAY, now)?;
        if taken == Referral::Taken {
            // A referral nobody gave, as a node worked with is taken
            // (`community_leads::take_anchors`).
            tx.execute(
                "INSERT INTO community_peers (community, peer, added_ms, kind, source)
                 VALUES (?1, ?2, ?3, 'potential', 'referral')",
                params![c, p, now],
            )?;
            tx.commit()?;
        }
        Ok(Some(taken))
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

    /// `community`'s reachable peers, the most recently served first: the
    /// whole list, those not carrying the community now among them.
    pub(crate) fn reachable_peers(&self, community: &CommunityId) -> Result<Vec<EndpointId>> {
        self.peers_where("kind = 'reachable'", params![community.to_string()])
    }

    /// `community`'s reachable peers that carry it, as far as this node
    /// knows: those it may name to others and tell of what it holds.
    pub(crate) fn carrying_peers(&self, community: &CommunityId) -> Result<Vec<EndpointId>> {
        self.peers_where(
            "kind = 'reachable' AND recheck_ms IS NULL",
            params![community.to_string()],
        )
    }

    /// `community`'s reachable peers that aren't carrying it, until they
    /// serve its founding record again.
    pub(crate) fn peers_not_carrying(&self, community: &CommunityId) -> Result<Vec<EndpointId>> {
        self.peers_where("recheck_ms IS NOT NULL", params![community.to_string()])
    }

    /// `community`'s reachable peers that may be picked at `now`: they carry
    /// it, and none failed to answer in the last hour.
    pub(crate) fn reachable_ready(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<Vec<EndpointId>> {
        self.peers_where(
            "kind = 'reachable' AND recheck_ms IS NULL
               AND (failed_ms IS NULL OR failed_ms <= ?2)",
            params![community.to_string(), now - RETRY_AFTER_MS],
        )
    }

    /// `community`'s peers that aren't carrying it and are due a recheck at
    /// `now`: its date has come, none failed to answer in the last hour, and
    /// the UTC day's 3 aren't spent.
    pub(crate) fn rechecks_due(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<Vec<EndpointId>> {
        self.peers_where(
            "recheck_ms <= ?2 AND (failed_ms IS NULL OR failed_ms <= ?3)
               AND (tried_ms IS NULL OR tried_ms < ?4 OR tries < ?5)",
            params![
                community.to_string(),
                now,
                now - RETRY_AFTER_MS,
                day_of(now) * DAY_MS,
                MAX_RECHECKS_A_DAY
            ],
        )
    }

    /// Each of `community`'s peers that aren't carrying it, with how many of
    /// its rechecks counted and when the next is due. For tests and
    /// `osp-sim`.
    pub(crate) fn rechecks(&self, community: &CommunityId) -> Result<Vec<(EndpointId, i64, i64)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT peer, COALESCE(rechecks, 0), recheck_ms FROM community_peers
             WHERE community = ?1 AND recheck_ms IS NOT NULL ORDER BY recheck_ms, peer",
        )?;
        let rows = stmt
            .query_map(params![community.to_string()], |r| {
                Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(p, counted, due)| Ok((p.parse()?, counted, due)))
            .collect()
    }

    /// Whether `peer` isn't carrying `community`.
    pub(crate) fn not_carrying(&self, community: &CommunityId, peer: &EndpointId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM community_peers
                 WHERE community = ?1 AND peer = ?2 AND recheck_ms IS NOT NULL",
                params![community.to_string(), peer.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Counts a recheck of `peer` in the UTC day's 3, before it's made: a
    /// restart in the middle of one doesn't give the day another.
    pub(crate) fn note_recheck(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE community_peers
             SET tries = CASE WHEN tried_ms >= ?4 THEN tries + 1 ELSE 1 END, tried_ms = ?3
             WHERE community = ?1 AND peer = ?2 AND recheck_ms IS NOT NULL",
            params![
                community.to_string(),
                peer.to_string(),
                now,
                day_of(now) * DAY_MS
            ],
        )?;
        Ok(())
    }

    /// `peer`'s answer, asked for `community`'s founding record, ended
    /// without it: it doesn't carry the community now (`Sign`; ADR 0047,
    /// amended 2026-12-22, part 2). What that made of it, or None if it
    /// isn't a peer. A peer already not carrying is asked only by a recheck
    /// that's due, so its answer is one that counts. Nothing else about the
    /// peer changes: what this node knows of its work stays.
    pub(crate) fn note_not_carrying(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<Option<Sign>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        let row: Option<(String, Option<i64>)> = tx
            .query_row(
                "SELECT kind, rechecks FROM community_peers WHERE community = ?1 AND peer = ?2",
                params![c, p],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((kind, rechecks)) = row else {
            return Ok(None);
        };
        // Rechecks that counted, this one with them: none for a first sign,
        // when there's no count yet.
        let counted = rechecks.map_or(0, |n| n + 1);
        let sign = if kind == "potential" {
            Sign::Lead
        } else if counted as usize == RECHECK_AFTER_MS.len() {
            Sign::Left
        } else if counted == 0 {
            Sign::First
        } else {
            Sign::Counted
        };
        match sign {
            Sign::First | Sign::Counted => {
                tx.execute(
                    "UPDATE community_peers SET recheck_ms = ?3, rechecks = ?4
                     WHERE community = ?1 AND peer = ?2",
                    params![c, p, now + RECHECK_AFTER_MS[counted as usize], counted],
                )?;
            }
            Sign::Left | Sign::Lead => {
                tx.execute(
                    "DELETE FROM community_peers WHERE community = ?1 AND peer = ?2",
                    params![c, p],
                )?;
            }
        }
        if sign == Sign::Lead {
            exclude(&tx, &c, &p, (day_of(now) + 1) * DAY_MS, now)?;
        }
        // Off the list, and not to be taken from the owner's contacts or
        // the nodes worked with for 30 days (part 4).
        if matches!(sign, Sign::Left | Sign::Lead) {
            seen_not_carrying(&tx, &c, &p, now)?;
        }
        tx.commit()?;
        Ok(Some(sign))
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

    /// The reachable peer `peer` answered a pull, with a record or with
    /// none: it's no longer one that didn't answer. Nothing changes in
    /// when it's picked, since an hour has passed for it to be pulled at
    /// all. What it changes is what a node short of leads counts as a
    /// node it can pull from (`community_leads`): one that didn't answer
    /// its last pull isn't, until it answers one.
    pub(crate) fn note_answered(&self, community: &CommunityId, peer: &EndpointId) -> Result<()> {
        self.conn().execute(
            "UPDATE community_peers SET failed_ms = NULL
             WHERE community = ?1 AND peer = ?2 AND kind = 'reachable'
               AND failed_ms IS NOT NULL",
            params![community.to_string(), peer.to_string()],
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
    /// says nothing against itself. One of the owner's contacts is let go
    /// with no exclusion either. What became of it, if its tries ran out.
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
        // The owner's contact is never shut out (amended 2026-12-22, part
        // 4): it's off this list, and tried again from hers in its turn.
        let contact = busy_tries.is_some() && is_contact(&tx, &c, &p)?;
        let out = busy_tries.map(|busy_tries| {
            if busy_tries > 0 || contact {
                TriesOut::Dropped
            } else {
                TriesOut::Excluded
            }
        });
        if out == Some(TriesOut::Excluded) {
            exclude(&tx, &c, &p, now + EXCLUDED_FOR_MS, now)?;
        }
        tx.commit()?;
        Ok(out)
    }

    /// `peer` served a record of `community` that passed the checking path:
    /// it's reachable, as of `now`, and carries the community, whatever it
    /// answered before. A full table lets go of a peer that isn't carrying
    /// the community, or if there's none of the one whose checked answer is
    /// oldest. Nothing if it isn't a peer: only the owner's contact, a
    /// referral or an introduction makes one. True if it wasn't carrying the
    /// community until now.
    pub(crate) fn note_served(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        let was: Option<(String, bool)> = tx
            .query_row(
                "SELECT kind, recheck_ms IS NOT NULL FROM community_peers
                 WHERE community = ?1 AND peer = ?2",
                params![c, p],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((kind, back)) = was else {
            return Ok(false);
        };
        // `joined_ms`: it comes to serve now, as a lead that served or a
        // peer that carries the community again. Either way it may not
        // count this node yet (`take_referral_turn`).
        tx.execute(
            "UPDATE community_peers SET kind = 'reachable', served_ms = ?3, tries = 0,
                 tried_ms = NULL, failed_ms = NULL, recheck_ms = NULL, rechecks = NULL,
                 joined_ms = CASE WHEN kind = 'potential' OR recheck_ms IS NOT NULL
                                  THEN ?3 ELSE joined_ms END
             WHERE community = ?1 AND peer = ?2",
            params![c, p, now],
        )?;
        if kind == "potential" {
            // It serves the founding record: an earlier answer that it
            // doesn't carry the community is over (part 4).
            carries_again(&tx, &c, &p)?;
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
        Ok(back)
    }

    /// Forgets reachable peers that served no checked record for 14 days,
    /// whether they carry the community or not. Not those of a subscription
    /// that is paused: its node asks nobody, so none of them could serve
    /// it, and the days of the pause don't count against them (amended
    /// 2026-12-22, part 2, item 8; `back_from_pause`).
    pub(crate) fn forget_quiet_peers(&self, now: i64) -> Result<usize> {
        Ok(self.conn().execute(
            "DELETE FROM community_peers WHERE kind = 'reachable' AND served_ms <= ?1
               AND community NOT IN (
                   SELECT community FROM community_subscriptions WHERE paused_ms IS NOT NULL)",
            params![now - REACHABLE_FOR_MS],
        )?)
    }

    /// Whether `peer`'s founding record is to be checked before pulling:
    /// it's potential, or reachable but hasn't served a checked record for
    /// a day, so a quiet community's peers stay reachable, or hasn't served
    /// one since this node's subscription came back from a pause (amended
    /// 2026-12-22, part 2, item 8).
    pub(crate) fn needs_check(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        let row: Option<(String, Option<i64>, Option<i64>)> = self
            .conn()
            .query_row(
                "SELECT p.kind, p.served_ms, s.resumed_ms FROM community_peers p
                 LEFT JOIN community_subscriptions s ON s.community = p.community
                 WHERE p.community = ?1 AND p.peer = ?2",
                params![community.to_string(), peer.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(match row {
            Some((kind, served, resumed)) => {
                kind == "potential"
                    || served.is_none_or(|s| {
                        s <= now - REFRESH_EVERY_MS || resumed.is_some_and(|back| s < back)
                    })
            }
            None => false,
        })
    }

    /// Whether `peer` is reachable and this node has never asked it for
    /// names in `community`, by a turn of `take_referral_turn`. The first
    /// ask follows the first pull that served, so what it served came
    /// another way: by a check, which asks for the founding record alone
    /// (ADR 0047, amended 2026-12-26). Or it was busy then, and that ask
    /// is still to be made.
    ///
    /// True once at most for each peer: the turn that follows a pull that
    /// served is then always an ask, which ends it. For that, a peer that
    /// left the list and came back isn't one never asked while an ask of
    /// it in the last day is kept, as that turn may not be due. It's in
    /// the database, so a restart in between changes nothing.
    pub(crate) fn never_asked(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM community_peers
                            WHERE community = ?1 AND peer = ?2 AND kind = 'reachable'
                              AND asked_ms IS NULL)
                AND NOT EXISTS (SELECT 1 FROM community_referral_asks
                                WHERE community = ?1 AND peer = ?2 AND at_ms > ?3)",
            params![community.to_string(), peer.to_string(), now - DAY_MS],
            |r| r.get(0),
        )?)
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
    ///
    /// `quiet`: the pull before it was answered to its end and brought
    /// nothing new. Then only an ask left unanswered is repeated, by the
    /// same bounds, and only where it can help and can't go on for good
    /// (ADR 0047, amended 2026-12-22, part 4, as decided 2026-12-23):
    /// - this node is short of leads;
    /// - the peer came to serve in the last day. A node asked for
    ///   referrals names nobody to one it hasn't pulled from, so a peer's
    ///   first answer is empty. In a community where nothing is published
    ///   no pull brings a record until the next day's check of the founding
    ///   record, and the names would wait for it;
    /// - an ask of it is on record and none was answered with a name: the
    ///   first ask of a peer always follows a pull that served, or the
    ///   first one after a check that did (`never_asked`).
    ///
    /// A peer of longer standing is asked after a served pull only, as
    /// before, so a node that is short for good, as every node of a
    /// community of fewer than 5 is, asks nothing more than it did.
    pub(crate) fn take_referral_turn(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        quiet: bool,
        now: i64,
    ) -> Result<ReferralTurn> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        if kind_of(&tx, &c, &p)?.as_deref() != Some("reachable") {
            return Ok(ReferralTurn::NotDue);
        }
        if quiet {
            let joined: Option<i64> = tx.query_row(
                "SELECT joined_ms FROM community_peers WHERE community = ?1 AND peer = ?2",
                params![c, p],
                |r| r.get(0),
            )?;
            if joined.is_none_or(|at| at <= now - REPEAT_QUIETLY_FOR_MS)
                || !short_now(&tx, &c, now)?
            {
                return Ok(ReferralTurn::NotDue);
            }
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
        // Nothing to repeat: its first ask isn't `quiet`.
        if quiet && last.is_none() {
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
    /// node's reachable peers that carry the community, the same 8 all day
    /// to anyone while those stay the same, less the asker if it's among
    /// them. Nothing unless the subscription is active and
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
            .carrying_peers(community)?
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
pub(super) fn subscribed(
    conn: &rusqlite::Connection,
    community: &str,
    active: bool,
) -> Result<bool> {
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

pub(super) fn kind_of(
    conn: &rusqlite::Connection,
    community: &str,
    peer: &str,
) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT kind FROM community_peers WHERE community = ?1 AND peer = ?2",
            params![community, peer],
            |r| r.get(0),
        )
        .optional()?)
}

pub(super) fn potential_here(tx: &Transaction, community: &str) -> Result<i64> {
    Ok(tx.query_row(
        "SELECT COUNT(*) FROM community_peers WHERE community = ?1 AND kind = 'potential'",
        params![community],
        |r| r.get(0),
    )?)
}

pub(super) fn potential_on_node(tx: &Transaction) -> Result<i64> {
    Ok(tx.query_row(
        "SELECT COUNT(*) FROM community_peers WHERE kind = 'potential'",
        [],
        |r| r.get(0),
    )?)
}

/// Makes room for the owner's contact: the newest referral or
/// introduction still waiting goes, in `community` or on the node. If there's none, the contact is
/// taken anyway: only the owner adds contacts.
pub(super) fn drop_newest_referral(tx: &Transaction, community: Option<&str>) -> Result<()> {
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

/// Makes room on a full list of reachable peers: one that isn't carrying its
/// community goes first, then the one whose checked answer is oldest.
fn drop_oldest_reachable(tx: &Transaction, community: Option<&str>) -> Result<()> {
    tx.execute(
        "DELETE FROM community_peers WHERE rowid = (
             SELECT rowid FROM community_peers
             WHERE kind = 'reachable' AND (?1 IS NULL OR community = ?1)
             ORDER BY recheck_ms IS NULL, served_ms, rowid LIMIT 1)",
        params![community],
    )?;
    Ok(())
}

/// Keeps `peer` from being taken as a potential peer of `community` until
/// `until`, but by the owner. The exclusions that ended by `now` go, so the
/// table holds no more than those still running.
fn exclude(tx: &Transaction, community: &str, peer: &str, until: i64, now: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM community_excluded WHERE until_ms <= ?1",
        params![now],
    )?;
    tx.execute(
        "INSERT INTO community_excluded (community, peer, until_ms) VALUES (?1, ?2, ?3)
         ON CONFLICT (community, peer) DO UPDATE SET until_ms = excluded.until_ms",
        params![community, peer, until],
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
            T0,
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

    /// Bob, reachable in the gardeners from `T0`, answered a day later
    /// without the founding record: the community, and when that was.
    fn stopped(db: &Db, bob: &EndpointId) -> (CommunityId, i64) {
        let gardeners = subscribed(db, 1);
        db.add_contact(&gardeners, bob, T0).unwrap();
        assert!(!db.note_served(&gardeners, bob, T0).unwrap());
        let sign = T0 + DAY_MS;
        assert!(db.needs_check(&gardeners, bob, sign).unwrap());
        assert_eq!(
            db.note_not_carrying(&gardeners, bob, sign).unwrap(),
            Some(Sign::First)
        );
        (gardeners, sign)
    }

    /// A round's recheck of Bob at `at`, due then and not a millisecond
    /// before `since`, answered without the record.
    fn recheck(db: &Db, c: &CommunityId, bob: &EndpointId, since: i64, at: i64) -> Option<Sign> {
        assert!(
            db.rechecks_due(c, since - 1).unwrap().is_empty(),
            "too early"
        );
        assert_eq!(db.rechecks_due(c, since).unwrap(), [*bob], "due");
        db.note_recheck(c, bob, at).unwrap();
        db.note_not_carrying(c, bob, at).unwrap()
    }

    /// Bob's node answers without the founding record: he's asked for it 1
    /// day after that, 2 days after the first recheck that counted and 4
    /// after the second, each from when the one before was made, and leaves
    /// the list on the third, 7 days after the first at the soonest. He
    /// isn't shut out: a referral brings him back at once (ADR 0047, amended
    /// 2026-12-22, part 2).
    #[test]
    fn a_peer_without_the_founding_record_is_asked_again_after_1_2_and_4_days() {
        let (_dir, db) = open();
        let bob = node(1);
        for late in [0, HOUR_MS] {
            let (gardeners, sign) = stopped(&db, &bob);
            assert_eq!(
                db.rechecks(&gardeners).unwrap(),
                [(bob, 0, sign + DAY_MS)],
                "no recheck counted yet"
            );
            let first = sign + DAY_MS + late;
            assert_eq!(
                recheck(&db, &gardeners, &bob, sign + DAY_MS, first),
                Some(Sign::Counted)
            );
            let second = first + 2 * DAY_MS + late;
            assert_eq!(
                recheck(&db, &gardeners, &bob, first + 2 * DAY_MS, second),
                Some(Sign::Counted)
            );
            assert_eq!(
                db.rechecks(&gardeners).unwrap(),
                [(bob, 2, second + 4 * DAY_MS)]
            );
            let third = second + 4 * DAY_MS + late;
            assert_eq!(
                recheck(&db, &gardeners, &bob, second + 4 * DAY_MS, third),
                Some(Sign::Left)
            );
            assert_eq!(third, sign + 7 * DAY_MS + 3 * late);
            assert!(db.reachable_peers(&gardeners).unwrap().is_empty());
            // No longer a peer, so nothing he answers is noted.
            assert_eq!(db.note_not_carrying(&gardeners, &bob, third).unwrap(), None);
            assert_eq!(
                db.add_referral(&gardeners, &bob, &node(2), third).unwrap(),
                Referral::Taken,
                "not shut out"
            );
        }
    }

    /// A recheck that brings no answer doesn't count: Bob's date stays, and
    /// he's asked again an hour later, at most 3 times a UTC day. One
    /// answered busy leaves the same marks but the hour: the endpoint's busy
    /// wait stands in for it.
    #[test]
    fn a_recheck_that_doesnt_count_leaves_the_date_and_goes_3_times_a_day() {
        let (_dir, db) = open();
        let bob = node(1);
        for answers_busy in [false, true] {
            let (gardeners, sign) = stopped(&db, &bob);
            let due = sign + DAY_MS;
            let mut at = due;
            for attempt in 1..=MAX_RECHECKS_A_DAY {
                assert_eq!(
                    db.rechecks_due(&gardeners, at).unwrap(),
                    [bob],
                    "attempt {attempt}"
                );
                db.note_recheck(&gardeners, &bob, at).unwrap();
                if !answers_busy {
                    db.note_unanswered(&gardeners, &bob, at).unwrap();
                    assert!(
                        db.rechecks_due(&gardeners, at + RETRY_AFTER_MS - 1)
                            .unwrap()
                            .is_empty(),
                        "within the hour"
                    );
                }
                assert_eq!(
                    db.rechecks(&gardeners).unwrap(),
                    [(bob, 0, due)],
                    "neither the count nor the date moved"
                );
                at += RETRY_AFTER_MS;
            }
            // The day's 3 are spent, to the day's end.
            let midnight = (day_of(due) + 1) * DAY_MS;
            assert!(at < midnight);
            for still in [at, midnight - 1] {
                assert!(db.rechecks_due(&gardeners, still).unwrap().is_empty());
            }
            assert_eq!(db.rechecks_due(&gardeners, midnight).unwrap(), [bob]);
            // The next day's first, a day late, counts, and the next date
            // runs from it.
            db.note_recheck(&gardeners, &bob, midnight).unwrap();
            assert_eq!(
                db.note_not_carrying(&gardeners, &bob, midnight).unwrap(),
                Some(Sign::Counted)
            );
            assert_eq!(
                db.rechecks(&gardeners).unwrap(),
                [(bob, 1, midnight + 2 * DAY_MS)]
            );
            db.end_subscription(&gardeners).unwrap();
        }
    }

    /// Whichever recheck brings the record, the third with the others, Bob
    /// is an ordinary peer from then: picked, named and told again, the
    /// count at zero, and Kim's record of his work as it was. If he stops
    /// again, it all begins again.
    #[test]
    fn the_record_at_any_recheck_makes_an_ordinary_peer_again() {
        for counted in 0..RECHECK_AFTER_MS.len() {
            let (_dir, db) = open();
            let (bob, carol) = (node(1), node(2));
            let (gardeners, sign) = stopped(&db, &bob);
            db.credit_partner(
                &gardeners,
                &bob,
                &bob,
                crate::db::partners::Way::ServedMe,
                9_000,
                T0,
            )
            .unwrap();
            db.add_contact(&gardeners, &carol, T0).unwrap();
            let mut due = sign + DAY_MS;
            for _ in 0..counted {
                assert_eq!(
                    recheck(&db, &gardeners, &bob, due, due),
                    Some(Sign::Counted)
                );
                due = db.rechecks(&gardeners).unwrap()[0].2;
            }
            // Out of reach once, then there.
            db.note_recheck(&gardeners, &bob, due).unwrap();
            db.note_unanswered(&gardeners, &bob, due).unwrap();
            let back = due + RETRY_AFTER_MS;
            db.note_recheck(&gardeners, &bob, back).unwrap();
            let worked = db.partners(&gardeners, back).unwrap();
            assert_eq!(worked.len(), 1, "his work counts all the while");
            assert!(
                db.note_served(&gardeners, &bob, back).unwrap(),
                "he's back, {counted} counted"
            );
            assert!(db.rechecks(&gardeners).unwrap().is_empty());
            assert!(!db.not_carrying(&gardeners, &bob).unwrap());
            assert_eq!(db.reachable_ready(&gardeners, back).unwrap(), [bob]);
            assert_eq!(db.carrying_peers(&gardeners).unwrap(), [bob]);
            assert!(!db.needs_check(&gardeners, &bob, back).unwrap());
            assert_eq!(db.partners(&gardeners, back).unwrap(), worked);
            db.note_served(&gardeners, &carol, back).unwrap();
            assert_eq!(db.referrals_for(&gardeners, &carol, back).unwrap(), [bob]);
            // Served again, he isn't back again.
            assert!(!db.note_served(&gardeners, &bob, back + 1).unwrap());
            // He stops again: a first sign, and the whole wait.
            let again = back + DAY_MS + 1;
            assert_eq!(
                db.note_not_carrying(&gardeners, &bob, again).unwrap(),
                Some(Sign::First)
            );
            assert_eq!(db.rechecks(&gardeners).unwrap(), [(bob, 0, again + DAY_MS)]);
        }
    }

    /// While Bob isn't carrying the community he's picked for nothing and
    /// named to nobody, though he's on the list, and what he asks is
    /// answered as before. A peer that only fails to answer is still named.
    #[test]
    fn a_peer_not_carrying_is_neither_picked_nor_named() {
        let (_dir, db) = open();
        let (bob, carol, dave) = (node(1), node(2), node(3));
        let (gardeners, sign) = stopped(&db, &bob);
        for p in [carol, dave] {
            db.add_contact(&gardeners, &p, T0).unwrap();
            db.note_served(&gardeners, &p, sign).unwrap();
        }
        db.note_unanswered(&gardeners, &dave, sign).unwrap();
        assert_eq!(db.reachable_ready(&gardeners, sign).unwrap(), [carol]);
        assert_eq!(db.peers_not_carrying(&gardeners).unwrap(), [bob]);
        let sorted = |mut peers: Vec<EndpointId>| {
            peers.sort();
            peers
        };
        assert_eq!(
            sorted(db.carrying_peers(&gardeners).unwrap()),
            sorted(vec![carol, dave])
        );
        assert_eq!(db.reachable_peers(&gardeners).unwrap().len(), 3);
        assert_eq!(
            db.referrals_for(&gardeners, &carol, sign).unwrap(),
            [dave],
            "Bob isn't named"
        );
        assert_eq!(
            sorted(db.referrals_for(&gardeners, &bob, sign).unwrap()),
            sorted(vec![carol, dave]),
            "Bob is still answered"
        );
        // Known, so neither a referral nor an introduction makes him a lead
        // while he's on the list. Another node's word changes nothing; his
        // own brings his recheck forward (item 8), and he's still not
        // picked or named until it finds the record.
        assert_eq!(
            db.add_referral(&gardeners, &bob, &carol, sign).unwrap(),
            Referral::Known
        );
        assert_eq!(db.rechecks(&gardeners).unwrap(), [(bob, 0, sign + DAY_MS)]);
        assert_eq!(
            db.add_introduction(&gardeners, &bob, sign).unwrap(),
            Referral::Back
        );
        assert_eq!(db.rechecks(&gardeners).unwrap(), [(bob, 0, sign)]);
        assert_eq!(db.reachable_ready(&gardeners, sign).unwrap(), [carol]);
        assert_eq!(
            db.referrals_for(&gardeners, &carol, sign).unwrap(),
            [dave],
            "Bob still isn't named"
        );
        // Another community's list is its own.
        let birds = subscribed(&db, 2);
        db.add_contact(&birds, &bob, T0).unwrap();
        db.note_served(&birds, &bob, T0).unwrap();
        assert_eq!(db.reachable_ready(&birds, sign).unwrap(), [bob]);
    }

    /// A full list lets go of the peer that isn't carrying the community
    /// before the one whose checked answer is oldest.
    #[test]
    fn a_peer_not_carrying_makes_room_first() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        for i in 0..MAX_REACHABLE {
            let peer = node(100 + i as u32);
            db.add_contact(&gardeners, &peer, T0).unwrap();
            db.note_served(&gardeners, &peer, T0 + i).unwrap();
        }
        let (oldest, stopped) = (node(100), node(150));
        let later = T0 + DAY_MS + MAX_REACHABLE;
        db.note_not_carrying(&gardeners, &stopped, later).unwrap();
        for (new, gone) in [(node(1), stopped), (node(2), oldest)] {
            db.add_contact(&gardeners, &new, later).unwrap();
            db.note_served(&gardeners, &new, later).unwrap();
            let now = db.reachable_peers(&gardeners).unwrap();
            assert_eq!(now.len() as i64, MAX_REACHABLE);
            assert!(now.contains(&new));
            assert!(!now.contains(&gone));
        }
    }

    /// A lead that answers without the founding record is dropped at once,
    /// whatever tries it had left, and not taken as one again that UTC day,
    /// but by the owner. It isn't shut out for 30 days.
    #[test]
    fn a_lead_without_the_founding_record_is_dropped_and_not_shut_out() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let (bob, carol) = (node(1), node(2));
        let midnight = (day_of(T0) + 1) * DAY_MS;
        db.add_referral(&gardeners, &carol, &bob, T0).unwrap();
        assert!(db.note_try(&gardeners, &carol, T0).unwrap());
        assert_eq!(
            db.note_not_carrying(&gardeners, &carol, T0).unwrap(),
            Some(Sign::Lead)
        );
        assert!(db.potential_peers(&gardeners).unwrap().is_empty());
        for at in [T0, midnight - 1] {
            assert_eq!(
                db.add_referral(&gardeners, &carol, &bob, at).unwrap(),
                Referral::Excluded
            );
            assert_eq!(
                db.add_introduction(&gardeners, &carol, at).unwrap(),
                Referral::Excluded
            );
        }
        // The owner's is taken all the same.
        db.add_contact(&gardeners, &carol, T0 + 1).unwrap();
        assert_eq!(db.potential_first(&gardeners).unwrap(), [carol]);
        assert_eq!(
            db.note_not_carrying(&gardeners, &carol, T0 + 2).unwrap(),
            Some(Sign::Lead)
        );
        // The next day, by either way.
        assert_eq!(
            db.add_introduction(&gardeners, &carol, midnight).unwrap(),
            Referral::Taken
        );
        assert_eq!(
            db.note_not_carrying(&gardeners, &carol, midnight).unwrap(),
            Some(Sign::Lead)
        );
        assert_eq!(
            db.add_referral(&gardeners, &carol, &bob, midnight + DAY_MS)
                .unwrap(),
            Referral::Taken
        );
        // What ended goes as another is noted, so these never pile up.
        for i in 0..3 {
            let lead = node(10 + i);
            let day = midnight + (1 + i64::from(i)) * DAY_MS;
            db.add_referral(&gardeners, &lead, &bob, day).unwrap();
            db.note_not_carrying(&gardeners, &lead, day).unwrap();
        }
        let kept: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM community_excluded", [], |r| r.get(0))
            .unwrap();
        assert_eq!(kept, 1, "only today's");
    }

    /// The owner adds Bob as a contact while he isn't carrying the
    /// community: he's asked at the next round, whatever his date, the
    /// hour's wait or the day's 3, and his rechecks start over from that
    /// answer, so he leaves no sooner for it (ADR 0047 §4.2: the owner can
    /// always add a contact).
    #[test]
    fn the_owners_contact_is_asked_again_and_its_rechecks_start_over() {
        let (_dir, db) = open();
        let bob = node(1);
        let (gardeners, sign) = stopped(&db, &bob);
        let first = sign + DAY_MS;
        assert_eq!(
            recheck(&db, &gardeners, &bob, first, first),
            Some(Sign::Counted)
        );
        let second = first + 2 * DAY_MS;
        for attempt in 0..MAX_RECHECKS_A_DAY {
            let at = second + attempt * RETRY_AFTER_MS;
            db.note_recheck(&gardeners, &bob, at).unwrap();
            db.note_unanswered(&gardeners, &bob, at).unwrap();
        }
        let added = second + 2 * RETRY_AFTER_MS + 1;
        assert!(db.rechecks_due(&gardeners, added).unwrap().is_empty());
        db.add_contact(&gardeners, &bob, added).unwrap();
        assert_eq!(db.rechecks_due(&gardeners, added).unwrap(), [bob]);
        assert!(
            db.reachable_ready(&gardeners, added).unwrap().is_empty(),
            "asked for the founding record, not pulled from"
        );
        db.note_recheck(&gardeners, &bob, added).unwrap();
        assert_eq!(
            db.note_not_carrying(&gardeners, &bob, added).unwrap(),
            Some(Sign::First)
        );
        assert_eq!(db.rechecks(&gardeners).unwrap(), [(bob, 0, added + DAY_MS)]);
        // Added while carrying it, nothing of the sort.
        db.note_served(&gardeners, &bob, added).unwrap();
        db.add_contact(&gardeners, &bob, added).unwrap();
        assert!(db.rechecks(&gardeners).unwrap().is_empty());
        assert_eq!(db.reachable_ready(&gardeners, added).unwrap(), [bob]);
    }

    /// The 14 days bound a peer that isn't carrying the community too:
    /// if it stops answering, it goes 14 days after its last checked record.
    #[test]
    fn a_peer_not_carrying_that_stops_answering_goes_after_14_days() {
        let (_dir, db) = open();
        let bob = node(1);
        let (gardeners, sign) = stopped(&db, &bob);
        let mut day = sign + DAY_MS;
        while day < T0 + REACHABLE_FOR_MS {
            assert_eq!(db.forget_quiet_peers(day).unwrap(), 0);
            db.note_recheck(&gardeners, &bob, day).unwrap();
            db.note_unanswered(&gardeners, &bob, day).unwrap();
            day += DAY_MS;
        }
        assert_eq!(db.rechecks(&gardeners).unwrap(), [(bob, 0, sign + DAY_MS)]);
        assert_eq!(db.forget_quiet_peers(T0 + REACHABLE_FOR_MS - 1).unwrap(), 0);
        assert_eq!(db.forget_quiet_peers(T0 + REACHABLE_FOR_MS).unwrap(), 1);
        assert!(db.reachable_peers(&gardeners).unwrap().is_empty());
    }

    /// What was noted of Bob outlasts a restart: that he isn't carrying the
    /// community, the rechecks that counted, the next one's date and how
    /// many of today's asks are left.
    #[test]
    fn what_is_noted_of_a_peer_not_carrying_outlasts_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let bob = node(1);
        let mut db = Db::open(&path).unwrap();
        let (gardeners, sign) = stopped(&db, &bob);
        let first = sign + DAY_MS;
        let second = first + 2 * DAY_MS;
        for (due, counted) in [(first, 0), (second, 1)] {
            drop(db);
            db = Db::open(&path).unwrap();
            assert_eq!(db.rechecks(&gardeners).unwrap(), [(bob, counted, due)]);
            assert!(db.reachable_ready(&gardeners, due).unwrap().is_empty());
            assert_eq!(
                recheck(&db, &gardeners, &bob, due, due),
                Some(Sign::Counted)
            );
        }
        // Two of a day's 3 before the restart leave one after it.
        let third = second + 4 * DAY_MS;
        for attempt in 0..MAX_RECHECKS_A_DAY {
            drop(db);
            db = Db::open(&path).unwrap();
            let at = third + attempt * RETRY_AFTER_MS;
            assert_eq!(db.rechecks_due(&gardeners, at).unwrap(), [bob]);
            db.note_recheck(&gardeners, &bob, at).unwrap();
            db.note_unanswered(&gardeners, &bob, at).unwrap();
        }
        drop(db);
        db = Db::open(&path).unwrap();
        let spent = third + MAX_RECHECKS_A_DAY * RETRY_AFTER_MS;
        assert!(db.rechecks_due(&gardeners, spent).unwrap().is_empty());
        assert_eq!(db.rechecks(&gardeners).unwrap(), [(bob, 2, third)]);
    }

    /// Bob, noted as not carrying the community, introduces himself: his
    /// node says it carries it again. His next recheck is due at once. It
    /// takes none of the day's 8 introductions, and he's picked and named
    /// by nobody until he has served the record (ADR 0047, amended
    /// 2026-12-22, part 2, item 8).
    #[test]
    fn a_peer_not_carrying_that_introduces_itself_is_asked_at_once() {
        let (_dir, db) = open();
        let (bob, kim) = (node(1), node(2));
        let (gardeners, sign) = stopped(&db, &bob);
        // He's back 3 hours after the sign, 21 before his recheck.
        let back = sign + 3 * HOUR_MS;
        assert!(db.rechecks_due(&gardeners, back).unwrap().is_empty());
        assert_eq!(
            db.add_introduction(&gardeners, &bob, back).unwrap(),
            Referral::Back
        );
        assert_eq!(db.rechecks(&gardeners).unwrap(), [(bob, 0, back)]);
        assert_eq!(db.rechecks_due(&gardeners, back).unwrap(), [bob]);
        assert!(db.reachable_ready(&gardeners, back).unwrap().is_empty());
        assert!(db.carrying_peers(&gardeners).unwrap().is_empty());
        // Saying it again changes nothing: the recheck is already due.
        assert_eq!(
            db.add_introduction(&gardeners, &bob, back + 1).unwrap(),
            Referral::Known
        );
        assert_eq!(db.rechecks(&gardeners).unwrap(), [(bob, 0, back)]);
        // The day's 8 are all still there for nodes this one doesn't know.
        for n in 0..MAX_INTRODUCED_A_DAY as u32 {
            assert_eq!(
                db.add_introduction(&gardeners, &node(100 + n), back)
                    .unwrap(),
                Referral::Taken,
                "{n}"
            );
        }
        assert_eq!(
            db.add_introduction(&gardeners, &kim, back).unwrap(),
            Referral::TooMany
        );
        // The recheck finds the record: an ordinary peer from then.
        db.note_recheck(&gardeners, &bob, back).unwrap();
        assert!(db.note_served(&gardeners, &bob, back).unwrap());
        assert!(db.rechecks(&gardeners).unwrap().is_empty());
        assert_eq!(db.reachable_ready(&gardeners, back).unwrap(), [bob]);
        assert_eq!(
            db.add_introduction(&gardeners, &bob, back + 1).unwrap(),
            Referral::Known
        );
        assert!(db.rechecks(&gardeners).unwrap().is_empty());
    }

    /// A recheck Bob's introduction brought forward is the next one made
    /// early, not one more. Answered without the record it counts, and the
    /// one after is due from it. So a node that keeps introducing itself
    /// without carrying the community is off the list after three, and then
    /// a lead like any other: dropped at its first such answer, and not
    /// taken again that day.
    #[test]
    fn introducing_itself_without_the_record_only_takes_a_peer_off_sooner() {
        let (_dir, db) = open();
        let bob = node(1);
        let (gardeners, sign) = stopped(&db, &bob);
        let mut at = sign + HOUR_MS;
        for (counted, next) in RECHECK_AFTER_MS.iter().enumerate().skip(1) {
            assert_eq!(
                db.add_introduction(&gardeners, &bob, at).unwrap(),
                Referral::Back
            );
            assert_eq!(recheck(&db, &gardeners, &bob, at, at), Some(Sign::Counted));
            assert_eq!(
                db.rechecks(&gardeners).unwrap(),
                [(bob, counted as i64, at + next)]
            );
            at += HOUR_MS;
        }
        assert_eq!(
            db.add_introduction(&gardeners, &bob, at).unwrap(),
            Referral::Back
        );
        assert_eq!(recheck(&db, &gardeners, &bob, at, at), Some(Sign::Left));
        assert!(db.reachable_peers(&gardeners).unwrap().is_empty());
        at += HOUR_MS;
        assert_eq!(day_of(at), day_of(sign), "all in one UTC day");
        assert_eq!(
            db.add_introduction(&gardeners, &bob, at).unwrap(),
            Referral::Taken
        );
        assert_eq!(
            db.note_not_carrying(&gardeners, &bob, at).unwrap(),
            Some(Sign::Lead)
        );
        assert_eq!(
            db.add_introduction(&gardeners, &bob, at + HOUR_MS).unwrap(),
            Referral::Excluded
        );
        // So that UTC day brought 4 requests at most: three rechecks, and
        // one try as a lead. The next has one: he's taken once more, as a
        // lead within the day's 8, and dropped at his answer.
        let tomorrow = (day_of(sign) + 1) * DAY_MS;
        assert_eq!(
            db.add_introduction(&gardeners, &bob, tomorrow).unwrap(),
            Referral::Taken
        );
        assert_eq!(
            db.note_not_carrying(&gardeners, &bob, tomorrow).unwrap(),
            Some(Sign::Lead)
        );
        assert_eq!(
            db.add_introduction(&gardeners, &bob, tomorrow + HOUR_MS)
                .unwrap(),
            Referral::Excluded
        );
    }

    /// However often Bob introduces himself, he's asked 3 times in a UTC
    /// day at most, an hour apart after an ask that brought no answer. None
    /// of those counts, and none moves his date back.
    #[test]
    fn introductions_never_bring_more_than_a_days_3_rechecks() {
        let (_dir, db) = open();
        let bob = node(1);
        let (gardeners, sign) = stopped(&db, &bob);
        let back = sign + HOUR_MS;
        for attempt in 0..MAX_RECHECKS_A_DAY {
            let at = back + attempt * RETRY_AFTER_MS;
            let said = db.add_introduction(&gardeners, &bob, at).unwrap();
            assert_eq!(said == Referral::Back, attempt == 0, "{attempt}");
            assert_eq!(db.rechecks_due(&gardeners, at).unwrap(), [bob]);
            db.note_recheck(&gardeners, &bob, at).unwrap();
            db.note_unanswered(&gardeners, &bob, at).unwrap();
            // Not again within the hour, whatever he says.
            db.add_introduction(&gardeners, &bob, at + 1).unwrap();
            let within = at + RETRY_AFTER_MS - 1;
            assert!(db.rechecks_due(&gardeners, within).unwrap().is_empty());
        }
        let spent = back + MAX_RECHECKS_A_DAY * RETRY_AFTER_MS;
        assert_eq!(day_of(spent), day_of(sign));
        db.add_introduction(&gardeners, &bob, spent).unwrap();
        assert!(db.rechecks_due(&gardeners, spent).unwrap().is_empty());
        assert_eq!(db.rechecks(&gardeners).unwrap(), [(bob, 0, back)]);
        // The next UTC day has its own 3.
        let tomorrow = (day_of(sign) + 1) * DAY_MS;
        assert_eq!(db.rechecks_due(&gardeners, tomorrow).unwrap(), [bob]);
    }

    /// An introduction to a node whose own subscription is paused does
    /// nothing, as before: it isn't carrying the community either.
    #[test]
    fn a_paused_node_takes_no_introduction_and_asks_nobody_sooner() {
        let (_dir, db) = open();
        let bob = node(1);
        let (gardeners, sign) = stopped(&db, &bob);
        let active = osp_proto::rpc::SubscriptionState::Active;
        let paused = osp_proto::rpc::SubscriptionState::Paused;
        db.move_subscription(&gardeners, active, paused, sign)
            .unwrap();
        assert_eq!(
            db.add_introduction(&gardeners, &bob, sign + HOUR_MS)
                .unwrap(),
            Referral::NotSubscribed
        );
        assert_eq!(db.rechecks(&gardeners).unwrap(), [(bob, 0, sign + DAY_MS)]);
    }

    /// While Kim's own subscription is paused her node asks nobody, so no
    /// peer can serve it a checked record: the days of the pause don't
    /// count against her peers. When it resumes, each one's 14 days go on
    /// from where they stopped, and each is asked for the founding record
    /// first, however lately it served. Another community's peers age as
    /// ever. A restart keeps all of it (ADR 0047, amended 2026-12-22, part
    /// 2, item 8).
    #[test]
    fn the_days_of_a_pause_dont_count_against_a_subscriptions_peers() {
        use osp_proto::rpc::SubscriptionState::{Active, Checking, Paused};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let mut db = Db::open(&path).unwrap();
        let (gardeners, birds) = (subscribed(&db, 1), subscribed(&db, 2));
        let (bob, carol, erin, frank, dave) = (node(1), node(2), node(3), node(4), node(5));
        // Before the pause, Bob served 2 days ago, Carol 13, Erin an hour
        // ago and Frank that very moment. Dave serves Birds.
        for (c, peer, ago) in [
            (gardeners, bob, 2 * DAY_MS),
            (gardeners, carol, 13 * DAY_MS),
            (gardeners, erin, HOUR_MS),
            (gardeners, frank, 0),
            (birds, dave, 2 * DAY_MS),
        ] {
            db.add_contact(&c, &peer, T0 - ago).unwrap();
            db.note_served(&c, &peer, T0 - ago).unwrap();
        }
        assert!(!db.needs_check(&gardeners, &erin, T0).unwrap());
        assert_eq!(db.resumed_ms(&gardeners).unwrap(), None);
        assert!(
            db.move_subscription(&gardeners, Active, Paused, T0)
                .unwrap()
        );

        // 20 days paused. Birds' Dave goes at his 14 days; Gardeners' stay.
        let mut forgotten = 0;
        for day in 1..=20 {
            if day == 10 {
                drop(db);
                db = Db::open(&path).unwrap();
            }
            forgotten += db.forget_quiet_peers(T0 + day * DAY_MS).unwrap();
        }
        assert_eq!(forgotten, 1);
        assert!(db.reachable_peers(&birds).unwrap().is_empty());
        assert_eq!(db.reachable_peers(&gardeners).unwrap().len(), 4);

        let back = T0 + 20 * DAY_MS;
        assert!(
            db.move_subscription(&gardeners, Paused, Active, back)
                .unwrap()
        );
        drop(db);
        db = Db::open(&path).unwrap();
        assert_eq!(db.resumed_ms(&gardeners).unwrap(), Some(back));
        // Each is asked for the founding record first: Erin and Frank too,
        // who served within the day by the subscription's own time.
        for peer in [bob, carol, erin, frank] {
            assert!(db.needs_check(&gardeners, &peer, back).unwrap());
        }
        // Erin serves it, and is pulled from as any peer for a day.
        db.note_served(&gardeners, &erin, back).unwrap();
        assert!(!db.needs_check(&gardeners, &erin, back + HOUR_MS).unwrap());
        assert!(db.needs_check(&gardeners, &erin, back + DAY_MS).unwrap());
        // Carol had one day left of her 14, and has it now.
        assert_eq!(db.forget_quiet_peers(back + DAY_MS - 1).unwrap(), 0);
        assert_eq!(db.forget_quiet_peers(back + DAY_MS).unwrap(), 1);
        assert_eq!(
            db.reachable_peers(&gardeners).unwrap(),
            [erin, frank, bob],
            "the order they served in is kept"
        );
        // Bob had 12, Frank all 14 but the millisecond that has him checked.
        assert_eq!(db.forget_quiet_peers(back + 12 * DAY_MS - 1).unwrap(), 0);
        assert_eq!(db.forget_quiet_peers(back + 12 * DAY_MS).unwrap(), 1);
        assert_eq!(db.forget_quiet_peers(back + 14 * DAY_MS - 2).unwrap(), 0);
        assert_eq!(db.forget_quiet_peers(back + 14 * DAY_MS - 1).unwrap(), 1);

        // A pause for room that takes the founding record ends when its
        // check begins: the node asks its peers again from then. Its days
        // don't count either, and a second pass over a paused subscription
        // doesn't start it again. Erin served at `back`, and has a day left
        // when it begins.
        let room = back + 13 * DAY_MS;
        db.pause_for_room(&gardeners, false, 1, room).unwrap();
        db.pause_for_room(&gardeners, false, 1, room + 5 * DAY_MS)
            .unwrap();
        let again = room + 30 * DAY_MS;
        assert!(
            db.move_subscription(&gardeners, Paused, Checking, again)
                .unwrap()
        );
        assert_eq!(db.forget_quiet_peers(again).unwrap(), 0);
        assert_eq!(db.resumed_ms(&gardeners).unwrap(), Some(again));
        // An hour on the record has come. It's back for its peers from
        // then: the day it introduces itself in begins, and Erin is asked
        // for the founding record first.
        assert!(
            db.activate_subscription(&gardeners, again + HOUR_MS)
                .unwrap()
        );
        assert_eq!(db.resumed_ms(&gardeners).unwrap(), Some(again + HOUR_MS));
        assert_eq!(db.reachable_peers(&gardeners).unwrap(), [erin]);
        assert!(db.needs_check(&gardeners, &erin, again + HOUR_MS).unwrap());
        // Her day ran from the check's start, not from the record's coming.
        assert_eq!(db.forget_quiet_peers(again + DAY_MS - 1).unwrap(), 0);
        assert_eq!(db.forget_quiet_peers(again + DAY_MS).unwrap(), 1);
    }

    /// A check of the founding record after a pause for room may never end:
    /// no peer serves it. The pause doesn't go on with it. From the check's
    /// start the node asks its peers again, so one that stays quiet is let
    /// go after the days it had left, and the check stops asking it.
    #[test]
    fn a_check_that_never_ends_lets_its_quiet_peers_go() {
        use osp_proto::rpc::SubscriptionState::{Checking, Paused};
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let (bob, carol) = (node(1), node(2));
        for (p, served) in [(bob, T0), (carol, T0 + 10 * DAY_MS)] {
            db.add_contact(&gardeners, &p, T0).unwrap();
            db.note_served(&gardeners, &p, served).unwrap();
        }
        // Paused for room on day 12: Bob has 2 days left, Carol 12.
        let room = T0 + 12 * DAY_MS;
        db.pause_for_room(&gardeners, false, 1, room).unwrap();
        // 40 days on its check begins, and nobody ever answers it.
        let check = room + 40 * DAY_MS;
        assert_eq!(db.forget_quiet_peers(check).unwrap(), 0);
        assert!(
            db.move_subscription(&gardeners, Paused, Checking, check)
                .unwrap()
        );
        assert_eq!(db.forget_quiet_peers(check + 2 * DAY_MS - 1).unwrap(), 0);
        assert_eq!(db.forget_quiet_peers(check + 2 * DAY_MS).unwrap(), 1);
        assert_eq!(db.reachable_peers(&gardeners).unwrap(), [carol]);
        assert_eq!(db.forget_quiet_peers(check + 12 * DAY_MS - 1).unwrap(), 0);
        assert_eq!(db.forget_quiet_peers(check + 12 * DAY_MS).unwrap(), 1);
        assert_eq!(
            db.subscription_peers(Checking).unwrap(),
            [],
            "the check has nobody left to ask"
        );
    }

    /// A new subscription was never away: nothing is noted as a resume,
    /// through its check or without one.
    #[test]
    fn a_new_subscription_is_not_back_from_a_pause() {
        use osp_proto::rpc::SubscriptionState::Checking;
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let birds = community(2);
        db.begin_subscription(&birds, T0).unwrap();
        assert_eq!(db.subscription(&birds).unwrap().unwrap().state, Checking);
        assert!(db.activate_subscription(&birds, T0 + 1).unwrap());
        for c in [gardeners, birds] {
            assert_eq!(db.resumed_ms(&c).unwrap(), None);
        }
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
        db.take_referral_turn(c, peer, false, at).unwrap()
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

    fn quietly(db: &Db, c: &CommunityId, peer: &EndpointId, at: i64) -> ReferralTurn {
        db.take_referral_turn(c, peer, true, at).unwrap()
    }

    /// After a pull that brought nothing new, a node short of leads
    /// repeats an ask that a peer new to it left unanswered, by the bounds
    /// every retry has: an hour apart, 6 of a peer in a UTC day. It's
    /// never a first ask, never while the node isn't short, and never of a
    /// peer that came to serve over a day ago: that one is asked after a
    /// served pull, as before (ADR 0047, amended 2026-12-22, part 4).
    #[test]
    fn a_node_short_of_leads_repeats_an_unanswered_ask_of_a_new_peer_after_a_quiet_pull() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let (bob, carol, dave) = (node(1), node(2), node(3));
        for contact in [&bob, &carol] {
            db.add_contact(&gardeners, contact, T0).unwrap();
            db.note_served(&gardeners, contact, T0).unwrap();
        }
        // Its round notes since when it has had fewer than 4 peers.
        db.leads_round(&gardeners, T0, 0.0).unwrap();
        let ReferralTurn::Ask { id, retry: 0 } = ask(&db, &gardeners, &bob, T0) else {
            panic!("the first ask, after the pull that served");
        };
        db.note_referral_answer(id, false).unwrap();
        // An hour on the ask is due again, and the node isn't short yet:
        // it has had its 2 peers for an hour.
        assert_eq!(
            quietly(&db, &gardeners, &bob, T0 + HOUR_MS),
            ReferralTurn::NotDue
        );
        // Short after 2 hours: the unanswered ask is repeated after a pull
        // that brought nothing, an hour apart, up to the day's 6 retries.
        for n in 1..=MAX_REFERRAL_RETRIES {
            let at = T0 + (n + 1) * HOUR_MS;
            assert_eq!(
                quietly(&db, &gardeners, &bob, at - 1),
                ReferralTurn::NotDue,
                "{n}"
            );
            let ReferralTurn::Ask { id, retry } = quietly(&db, &gardeners, &bob, at) else {
                panic!("retry {n}");
            };
            assert_eq!(i64::from(retry), n);
            db.note_referral_answer(id, false).unwrap();
        }
        assert_eq!(
            quietly(&db, &gardeners, &bob, T0 + 8 * HOUR_MS),
            ReferralTurn::Spent
        );
        // Carol's node was never asked: a quiet pull doesn't begin it.
        assert_eq!(
            quietly(&db, &gardeners, &carol, T0 + 8 * HOUR_MS),
            ReferralTurn::NotDue
        );
        // The next UTC day brings Bob's node its asks again, while it's
        // still new: until a day after it came to serve. From then on a
        // quiet pull asks nothing, for as long as the node is short, and
        // a pull that served asks as it always did.
        let midnight = (day_of(T0) + 1) * DAY_MS;
        let ReferralTurn::Ask { id, .. } = quietly(&db, &gardeners, &bob, midnight) else {
            panic!("the next UTC day");
        };
        db.note_referral_answer(id, false).unwrap();
        assert!(matches!(
            quietly(&db, &gardeners, &bob, T0 + DAY_MS - 1),
            ReferralTurn::Ask { .. }
        ));
        for days in [1, 2, 30] {
            let at = T0 + days * DAY_MS + HOUR_MS;
            assert_eq!(
                quietly(&db, &gardeners, &bob, at),
                ReferralTurn::NotDue,
                "day {days}"
            );
        }
        assert!(matches!(
            ask(&db, &gardeners, &bob, T0 + DAY_MS + HOUR_MS),
            ReferralTurn::Ask { .. }
        ));

        // Dave's node comes to serve two days on, and names someone at the
        // first repeat: no more is asked of it that day, quietly or not.
        let at = T0 + 2 * DAY_MS;
        db.add_contact(&gardeners, &dave, at).unwrap();
        db.note_served(&gardeners, &dave, at).unwrap();
        let ReferralTurn::Ask { id, retry: 0 } = ask(&db, &gardeners, &dave, at) else {
            panic!("Dave's first ask");
        };
        db.note_referral_answer(id, false).unwrap();
        let ReferralTurn::Ask { id, retry: 1 } = quietly(&db, &gardeners, &dave, at + HOUR_MS)
        else {
            panic!("Dave's repeat");
        };
        db.note_referral_answer(id, true).unwrap();
        for hours in [2, 5, 23] {
            assert_eq!(
                quietly(&db, &gardeners, &dave, at + hours * HOUR_MS),
                ReferralTurn::NotDue
            );
        }
        // A lead waits for its first try: the node isn't short, and
        // repeats nothing.
        let erin = node(4);
        db.add_contact(&gardeners, &erin, at + DAY_MS).unwrap();
        db.note_served(&gardeners, &erin, at + DAY_MS).unwrap();
        let ReferralTurn::Ask { id, .. } = ask(&db, &gardeners, &erin, at + DAY_MS) else {
            panic!("Erin's first ask");
        };
        db.note_referral_answer(id, false).unwrap();
        db.add_referral(&gardeners, &node(9), &erin, at + DAY_MS)
            .unwrap();
        assert_eq!(
            quietly(&db, &gardeners, &erin, at + DAY_MS + HOUR_MS),
            ReferralTurn::NotDue
        );

        // A node with its 4 peers isn't short: a new one is asked after a
        // served pull only.
        let birds = subscribed(&db, 2);
        for n in 11..=14 {
            db.add_contact(&birds, &node(n), T0).unwrap();
            db.note_served(&birds, &node(n), T0).unwrap();
        }
        db.leads_round(&birds, T0, 0.0).unwrap();
        let ReferralTurn::Ask { id, .. } = ask(&db, &birds, &node(11), T0) else {
            panic!("the first ask");
        };
        db.note_referral_answer(id, false).unwrap();
        for hours in [1, 3, 9] {
            assert_eq!(
                quietly(&db, &birds, &node(11), T0 + hours * HOUR_MS),
                ReferralTurn::NotDue
            );
        }
        assert!(matches!(
            ask(&db, &birds, &node(11), T0 + HOUR_MS),
            ReferralTurn::Ask { retry: 1, .. }
        ));

        // A peer of long standing that stopped carrying the community and
        // serves its founding record again is new once more: it may have
        // subscribed afresh, and not count this node.
        let frogs = subscribed(&db, 3);
        let frank = node(21);
        db.add_contact(&frogs, &frank, T0).unwrap();
        db.note_served(&frogs, &frank, T0).unwrap();
        db.leads_round(&frogs, T0, 0.0).unwrap();
        let back = T0 + 10 * DAY_MS;
        db.note_not_carrying(&frogs, &frank, back - DAY_MS).unwrap();
        db.note_served(&frogs, &frank, back).unwrap();
        let ReferralTurn::Ask { id, .. } = ask(&db, &frogs, &frank, back) else {
            panic!("asked on its return");
        };
        db.note_referral_answer(id, false).unwrap();
        assert!(matches!(
            quietly(&db, &frogs, &frank, back + HOUR_MS),
            ReferralTurn::Ask { retry: 1, .. }
        ));
    }

    /// A peer is one never asked from when it first served until it's asked
    /// for names, and a pull that served is then always followed by an ask
    /// (ADR 0047, amended 2026-12-26). One that left the list and is back
    /// is so again only once the last ask of it is a day old.
    #[test]
    fn a_peer_is_never_asked_until_its_first_ask() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let bob = node(1);
        assert!(!db.never_asked(&gardeners, &bob, T0).unwrap(), "unknown");
        db.add_contact(&gardeners, &bob, T0).unwrap();
        assert!(!db.never_asked(&gardeners, &bob, T0).unwrap(), "a lead");
        db.note_served(&gardeners, &bob, T0).unwrap();
        for hours in [0, 5, 30] {
            let at = T0 + hours * HOUR_MS;
            assert!(db.never_asked(&gardeners, &bob, at).unwrap());
        }
        let asked = T0 + 30 * HOUR_MS;
        let ReferralTurn::Ask { id, retry: 0 } = ask(&db, &gardeners, &bob, asked) else {
            panic!("the first ask");
        };
        for hours in [0, 1, 50] {
            let at = asked + hours * HOUR_MS;
            assert!(!db.never_asked(&gardeners, &bob, at).unwrap());
        }

        // Answered, and then dropped from the list and back on it. No ask
        // is due until a day after the last, so he isn't one never asked:
        // he would stay it, pull after pull.
        db.note_referral_answer(id, true).unwrap();
        db.conn()
            .execute("DELETE FROM community_peers", [])
            .unwrap();
        db.add_contact(&gardeners, &bob, asked).unwrap();
        db.note_served(&gardeners, &bob, asked).unwrap();
        let day_on = asked + DAY_MS;
        assert!(!db.never_asked(&gardeners, &bob, day_on - 1).unwrap());
        assert_eq!(ask(&db, &gardeners, &bob, day_on - 1), ReferralTurn::NotDue);
        assert!(db.never_asked(&gardeners, &bob, day_on).unwrap());
        assert!(matches!(
            ask(&db, &gardeners, &bob, day_on),
            ReferralTurn::Ask { retry: 0, .. }
        ));
        assert!(!db.never_asked(&gardeners, &bob, day_on).unwrap());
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
