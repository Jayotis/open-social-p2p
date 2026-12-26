//! Leads that don't come from peers (ADR 0047, amended 2026-12-22, parts 4
//! and 5).
//!
//! Every lead Kim's node gets otherwise comes from one of its peers: a
//! referral, or a peer that took its introduction. A node whose peers name
//! nobody gets none. So it keeps a few *anchors*, nodes it may try that no
//! peer named, of two kinds for now:
//!
//! - **The owner's contacts:** the nodes named at subscribing and any added
//!   since, 8 a community, in a list of their own (`community_contacts`).
//!   Kept until the owner removes one or unsubscribes: a failed try, a full
//!   list of peers and 14 quiet days take the node off the list of peers,
//!   never off this one, and a contact is never shut out for 30 days.
//! - **Peers it worked with:** ADR 0023's record of working partners
//!   (`db::partners`), with a row whose last work is under 90 days old.
//!   Nothing new is stored for them.
//!
//! The community's doors are a third kind, with stage 9.
//!
//! **Short of leads.** A node turns to its anchors when it has fewer than 4
//! usable peers and no lead is waiting for its first try. With no usable
//! peer it is short at once. With 1 to 3 it is short once it has had fewer
//! than 4 for 2 hours. A usable peer is a reachable peer that carries the
//! community and answered the last pull made of it. A node introduces
//! itself by nearly the same test, which takes a peer that didn't answer
//! as usable again an hour later; here it isn't until it has answered
//! (`counts`).
//!
//! **A turn.** While short, the node takes up to 2 anchors that aren't on
//! its list of peers as leads, contacts before partners. They are tried as
//! any lead is: a pull of the founding record from a viewing endpoint, one
//! of the node's 256 tries a day, 3 tries a day apart. If it's still short
//! the next turn comes 2 hours later, then 4, 8, 12, and then every 24,
//! each wait varied by a fifth; at most 6 anchors a community a UTC day. It
//! doesn't give up. It stops once it isn't short, and the waits start from
//! 2 hours again only after a whole day without being short.
//!
//! **An anchor is only ever tried.** It holds no place on the list of
//! peers until it has served, as any lead, and is named to nobody. Nothing
//! here credits anything. A partner whose 3 tries fail isn't taken again
//! for 30 days, as any lead. A contact is taken again when its turn comes.
//!
//! **A node that answered that it doesn't carry the community** isn't
//! taken as an anchor for 30 days, a contact no more than a node worked
//! with: a node that has left is left alone. That is its answer to a try,
//! ended without the founding record, or the last of the three rechecks of
//! a peer (part 2). Silence never counts. The 30 days hold back this
//! node's own choice of anchors and nothing else: the rechecks come
//! before them, a referral that names the node or its own introduction is
//! taken as any other, and its owner adding it as a contact has it tried
//! in the next round. They end when the owner adds it, or when it serves
//! the founding record (`carries_again`).
//!
//! **What the owner is told** (part 5, as decided 2026-12-23). The node
//! turns to its anchors with fewer than 4 usable peers. Its owner is told
//! only when it has none, or 1 for 2 hours, and only once a round has
//! found it short with nothing to take: its first tries are made and
//! didn't help, or it had none to make. From then on the notice follows
//! the number of nodes it can pull from, whether or not a lead is being
//! tried at the moment, until it has had 4 again.
//!
//! A lead's first try is usually the next round's, and can be hours away:
//! its node is busy and is asked for other communities too, or the day's
//! tries are spent. So a lead still waiting for it holds the notice back
//! for half an hour at most (`HOLDS_BACK_MS`). That changes what the owner
//! is told and nothing the node asks.
//!
//! What a node holds of this is in the database, so a restart neither
//! forgets the 2 hours nor starts the waits over. It goes with the
//! subscription.
//!
//! **An anchor's record** (`community_anchors`) is when the node last took
//! it, and when it last answered that it doesn't carry the community. It's
//! what this node did and saw, so it doesn't depend on whose contact the
//! anchor is: the owner removing one from her contacts leaves it as it is.
//! Nor does the day's 6 depend on it. They're a count of their own, so
//! nothing that becomes of a record gives the day another anchor. Each
//! date is kept for 30 days. Every round clears what's older, of every
//! community, also on a node that has its peers and never takes an anchor
//! again (`Db::forget_old_anchors`).
//!
//! Times are passed in, so tests can run days in a moment.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::community::CommunityId;
use rusqlite::{OptionalExtension, Transaction, params};

use super::{
    Db,
    community_peers::{
        EXCLUDED_FOR_MS, MAX_POTENTIAL, MAX_POTENTIAL_ON_NODE, drop_newest_referral, kind_of,
        potential_here, potential_on_node, subscribed,
    },
    day_of,
    partners::{self, Swarm},
};
use crate::db::carriers::DAY_MS;

const HOUR_MS: i64 = 60 * 60 * 1000;

/// Contacts kept for one community.
pub(crate) const MAX_CONTACTS: i64 = osp_proto::community::MAX_CODE_NODES as i64;
/// Usable peers under which a node may be short of leads: the number a
/// node introduces itself under.
pub(crate) const ENOUGH_PEERS: i64 = crate::introductions::ENOUGH_PEERS as i64;
/// How long a node has had 1 to 3 usable peers before it's short.
pub(crate) const SHORT_AFTER_MS: i64 = 2 * HOUR_MS;
/// The wait after each turn of a node that is still short: the last one
/// repeats.
pub(crate) const TURN_WAITS_MS: [i64; 5] = [
    2 * HOUR_MS,
    4 * HOUR_MS,
    8 * HOUR_MS,
    12 * HOUR_MS,
    24 * HOUR_MS,
];
/// How far a wait is varied, either way, as a part of it.
pub(crate) const WAIT_VARIES_BY: f64 = 0.2;
/// Anchors taken in one turn, and for one community in a UTC day.
pub(crate) const ANCHORS_A_TURN: i64 = 2;
pub(crate) const ANCHORS_A_DAY: i64 = 6;
/// How long a node hasn't been short before its waits start over.
pub(crate) const WAITS_START_OVER_AFTER_MS: i64 = DAY_MS;
/// How long a taken anchor is remembered, for the owner's count and the
/// order of turns.
const TAKEN_KEPT_FOR_MS: i64 = EXCLUDED_FOR_MS;
/// How long a node that answered that it doesn't carry the community
/// isn't taken as an anchor.
pub(crate) const LEFT_ALONE_FOR_MS: i64 = EXCLUDED_FOR_MS;
/// Usable peers at or under which the owner is told.
pub(crate) const TOLD_AT_PEERS: i64 = 1;
/// How long a node has had 1 usable peer before its owner is told. With
/// none she's told at once.
pub(crate) const TOLD_AFTER_MS: i64 = SHORT_AFTER_MS;
/// How long a lead still waiting for its first try holds back what the
/// owner is told: the longest wait a busy answer begins. A busy node is
/// left alone for every community at once, and when that ends one of them
/// gets its try, so the last of several could wait for hours.
pub(crate) const HOLDS_BACK_MS: i64 = crate::busy::MOST_WAIT_MS;

/// What a node holds for reaching a community, at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Leads {
    /// Reachable peers it may pull from now.
    pub usable: i64,
    /// It's short of leads.
    pub short: bool,
    /// Since when it has had fewer than `ENOUGH_PEERS` usable peers, as
    /// its rounds saw it.
    pub few_since_ms: Option<i64>,
    /// Since when it has had `TOLD_AT_PEERS` usable peers or fewer.
    pub one_since_ms: Option<i64>,
    /// Turns it has taken since its waits last started over.
    pub turns: i64,
    /// Nodes it tried and can't pull from now: peers on its list, the
    /// anchors it took while short, and those that answered in the last 30
    /// days that they don't carry the community.
    pub tried: i64,
    /// A round found it short with nothing to take, or with a lead that had
    /// waited `HOLDS_BACK_MS` for its first try, since it last had its
    /// peers: its owner may be told (`Leads::told`).
    pub tries_made: bool,
    /// The last such round knew of another node for the community
    /// (`knows_a_node`). A node that founded a community nobody has
    /// subscribed to yet knows none.
    pub knew_a_node: bool,
}

impl Leads {
    /// Whether the owner is told at `now` (part 5): the node's tries have
    /// left it short, and it has no usable peer, or has had 1 for 2 hours.
    pub(crate) fn told(&self, now: i64) -> bool {
        self.tries_made
            && match self.usable {
                0 => true,
                n if n <= TOLD_AT_PEERS => self
                    .one_since_ms
                    .is_some_and(|since| now - since >= TOLD_AFTER_MS),
                _ => false,
            }
    }
}

/// The anchors one turn took as leads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Turn {
    pub contacts: Vec<EndpointId>,
    pub partners: Vec<EndpointId>,
}

/// What a round made of a community's leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LeadsRound {
    /// It has its peers, or a lead still waits for its first try.
    NotShort,
    /// Short, and its next turn isn't due.
    Waiting,
    /// Short, with the UTC day's anchors taken: its turn waits for the
    /// next day.
    DaySpent,
    /// Short, and it took a turn: the anchors taken, none if it has none
    /// that isn't on its list or put off.
    Took(Turn),
}

/// What a node's rounds have come to since it last had 4 usable peers. Kept
/// as a number.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Tries {
    /// None found it short with nothing to take.
    #[default]
    Going = 0,
    /// The last that did knew of no other node for the community.
    NobodyKnown = 1,
    /// The last that did knew of one, and had tried it: a node that has
    /// just turned up waits for its try, and until then the node isn't
    /// short. Or a lead has waited `HOLDS_BACK_MS` for its first try.
    Made = 2,
}

/// What's kept of a community's leads between rounds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct State {
    few_since: Option<i64>,
    /// Since when it has had at most 1 usable peer.
    one_since: Option<i64>,
    /// Since when it hasn't been short, as its rounds saw it.
    well_since: Option<i64>,
    turns: i64,
    /// When its next turn may be taken: none before the first.
    next: Option<i64>,
    tries: Tries,
    /// The UTC day of its last turn, and how many anchors it has taken that
    /// day. Counted here and not from the anchors' records, which have
    /// reasons of their own to change.
    day: i64,
    taken: i64,
}

impl Db {
    /// The owner's contacts for `community`, in the order given.
    pub(crate) fn contacts(&self, community: &CommunityId) -> Result<Vec<EndpointId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT peer FROM community_contacts WHERE community = ?1 ORDER BY added_ms, rowid",
        )?;
        let rows = stmt
            .query_map(params![community.to_string()], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|p| Ok(p.parse()?)).collect()
    }

    /// The owner removes `contact` from `community`'s contacts. If it
    /// still waits as a lead she gave, that goes too; a reachable peer
    /// stays one, as it's on the list by what it served. False if it
    /// wasn't a contact.
    ///
    /// What this node did with it and saw of it stays, and holds for it as
    /// for any other anchor. If it answered that it doesn't carry the
    /// community, it's left alone for the rest of its 30 days, also as a
    /// node this one worked with. If it was taken today, it's among the
    /// day's 6.
    pub(crate) fn remove_contact(
        &self,
        community: &CommunityId,
        contact: &EndpointId,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), contact.to_string());
        let removed = tx.execute(
            "DELETE FROM community_contacts WHERE community = ?1 AND peer = ?2",
            params![c, p],
        )? > 0;
        if removed {
            tx.execute(
                "DELETE FROM community_peers
                 WHERE community = ?1 AND peer = ?2 AND kind = 'potential' AND source = 'contact'",
                params![c, p],
            )?;
        }
        tx.commit()?;
        Ok(removed)
    }

    /// Whether `identity` signed `community`'s founding record: this node
    /// founded it, if that's its own.
    pub(crate) fn founded_by(
        &self,
        community: &CommunityId,
        identity: &iroh::PublicKey,
    ) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM community_founding WHERE community = ?1 AND actor = ?2",
                params![community.to_string(), identity.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// What this node holds for reaching `community` at `now`, as its
    /// owner is told (part 5). Nothing is changed: a round keeps the times.
    pub(crate) fn leads(&self, community: &CommunityId, now: i64) -> Result<Leads> {
        let conn = self.conn();
        let c = community.to_string();
        let (usable, fresh) = counts(&conn, &c)?;
        let state = state(&conn, &c)?;
        // Before its first round a node with fewer has had them since now.
        let few_since_ms = (usable < ENOUGH_PEERS).then(|| state.few_since.unwrap_or(now));
        let one_since_ms = (usable <= TOLD_AT_PEERS).then(|| state.one_since.unwrap_or(now));
        let on_list: i64 = conn.query_row(
            "SELECT COUNT(*) FROM (
                 SELECT peer FROM community_peers
                 WHERE community = ?1 AND (kind = 'reachable' OR tries > 0)
                 UNION
                 SELECT peer FROM community_anchors
                 WHERE community = ?1 AND (taken_ms IS NOT NULL OR left_ms > ?2))",
            params![c, now - LEFT_ALONE_FOR_MS],
            |r| r.get(0),
        )?;
        let active = subscribed(&conn, &c, true)?;
        Ok(Leads {
            usable,
            short: active && is_short(usable, fresh, few_since_ms, now),
            few_since_ms,
            one_since_ms,
            turns: state.turns,
            tried: (on_list - usable).max(0),
            tries_made: active && state.tries != Tries::Going,
            knew_a_node: state.tries == Tries::Made,
        })
    }

    /// One round's look at `community`'s leads at `now`, before its peers
    /// are pulled: notes since when it has had too few peers, and if it's
    /// short and a turn is due, takes up to 2 anchors as leads. `vary` is
    /// how far the wait before the next turn is varied, as a part of it:
    /// between -0.2 and 0.2. Nothing for a subscription that isn't active.
    pub(crate) fn leads_round(
        &self,
        community: &CommunityId,
        now: i64,
        vary: f64,
    ) -> Result<LeadsRound> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        if !subscribed(&tx, &c, true)? {
            return Ok(LeadsRound::NotShort);
        }
        let (usable, fresh) = counts(&tx, &c)?;
        let was = state(&tx, &c)?;
        let mut s = was;
        s.few_since = (usable < ENOUGH_PEERS).then(|| was.few_since.unwrap_or(now));
        s.one_since = (usable <= TOLD_AT_PEERS).then(|| was.one_since.unwrap_or(now));
        // With its 4 peers again, what its tries came to is over.
        if s.few_since.is_none() {
            s.tries = Tries::Going;
        }
        let round = if !is_short(usable, fresh, s.few_since, now) {
            let since = *s.well_since.get_or_insert(now);
            if now - since >= WAITS_START_OVER_AFTER_MS {
                s.turns = 0;
                s.next = None;
                // What it took goes. A node seen not to carry the
                // community stays put off for its 30 days.
                tx.execute(
                    "DELETE FROM community_anchors WHERE community = ?1 AND left_ms IS NULL",
                    params![c],
                )?;
                tx.execute(
                    "UPDATE community_anchors SET taken_ms = NULL WHERE community = ?1",
                    params![c],
                )?;
            }
            LeadsRound::NotShort
        } else {
            s.well_since = None;
            let today = day_of(now);
            let taken_today = if s.day == today { s.taken } else { 0 };
            // Short, and this round takes nothing: the leads it had are
            // tried, and so are the anchors of its last turn. Its owner
            // may be told.
            let mut nothing_to_take = true;
            let round = if s.next.is_some_and(|at| now < at) {
                LeadsRound::Waiting
            } else if taken_today >= ANCHORS_A_DAY {
                s.next = Some((today + 1) * DAY_MS);
                LeadsRound::DaySpent
            } else {
                let most = (ANCHORS_A_DAY - taken_today).min(ANCHORS_A_TURN);
                let turn = take_anchors(&tx, community, now, most)?;
                let wait = TURN_WAITS_MS[(s.turns.max(0) as usize).min(TURN_WAITS_MS.len() - 1)];
                let varied = (wait as f64 * vary.clamp(-WAIT_VARIES_BY, WAIT_VARIES_BY)) as i64;
                s.turns += 1;
                s.next = Some(now + wait + varied);
                let took = turn.contacts.len() + turn.partners.len();
                (s.day, s.taken) = (today, taken_today + took as i64);
                nothing_to_take = took == 0;
                LeadsRound::Took(turn)
            };
            if nothing_to_take {
                s.tries = if knows_a_node(&tx, community, now)? {
                    Tries::Made
                } else {
                    Tries::NobodyKnown
                };
            }
            round
        };
        // A lead that can't have its first try for so long no longer holds
        // back what the owner is told. The node isn't short for it, and
        // takes nothing in its place.
        let long_ago = |since: i64| now - since >= HOLDS_BACK_MS;
        if fresh > 0
            && s.few_since.is_some_and(long_ago)
            && waits_since(&tx, &c)?.is_some_and(long_ago)
        {
            s.tries = Tries::Made;
        }
        if s != was {
            tx.execute(
                "INSERT INTO community_leads
                     (community, few_since_ms, one_since_ms, well_since_ms, turns, next_ms, told,
                      day, day_taken)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (community) DO UPDATE SET few_since_ms = excluded.few_since_ms,
                     one_since_ms = excluded.one_since_ms,
                     well_since_ms = excluded.well_since_ms, turns = excluded.turns,
                     next_ms = excluded.next_ms, told = excluded.told, day = excluded.day,
                     day_taken = excluded.day_taken",
                params![
                    c,
                    s.few_since,
                    s.one_since,
                    s.well_since,
                    s.turns,
                    s.next,
                    s.tries as i64,
                    s.day,
                    s.taken
                ],
            )?;
        }
        tx.commit()?;
        Ok(round)
    }

    /// The anchors `community` took while short and still remembers, with
    /// when each was last taken, oldest first. For tests and `osp-sim`.
    pub(crate) fn anchors_taken(&self, community: &CommunityId) -> Result<Vec<(EndpointId, i64)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT peer, taken_ms FROM community_anchors
             WHERE community = ?1 AND taken_ms IS NOT NULL
             ORDER BY taken_ms, peer",
        )?;
        let rows = stmt
            .query_map(params![community.to_string()], |r| {
                Ok((r.get::<_, String>(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(p, at)| Ok((p.parse()?, at)))
            .collect()
    }

    /// Clears what's kept of anchors once it's 30 days old, of every
    /// community, each date by itself: when one was taken, and when one
    /// answered that it doesn't carry the community. How many records went.
    /// A round does it, so 30 days are a bound also on a node that has its
    /// peers and takes no anchor again, and while a community is paused.
    pub(crate) fn forget_old_anchors(&self, now: i64) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE community_anchors
             SET taken_ms = CASE WHEN taken_ms > ?1 THEN taken_ms END,
                 left_ms = CASE WHEN left_ms > ?2 THEN left_ms END
             WHERE taken_ms <= ?1 OR left_ms <= ?2",
            params![now - TAKEN_KEPT_FOR_MS, now - LEFT_ALONE_FOR_MS],
        )?;
        let gone = tx.execute(
            "DELETE FROM community_anchors WHERE taken_ms IS NULL AND left_ms IS NULL",
            [],
        )?;
        tx.commit()?;
        Ok(gone)
    }
}

/// Keeps `contact` among `community`'s contacts, in the transaction that
/// takes it as a lead (`Db::add_contact`). True if it's among them after:
/// it was already, or there were fewer than 8. With 8 kept it is tried as
/// the owner asked and not kept: she removes one to keep another.
pub(super) fn keep_contact(
    tx: &Transaction,
    community: &str,
    contact: &str,
    now: i64,
) -> Result<bool> {
    let known = tx
        .query_row(
            "SELECT 1 FROM community_contacts WHERE community = ?1 AND peer = ?2",
            params![community, contact],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if known {
        return Ok(true);
    }
    let kept: i64 = tx.query_row(
        "SELECT COUNT(*) FROM community_contacts WHERE community = ?1",
        params![community],
        |r| r.get(0),
    )?;
    if kept >= MAX_CONTACTS {
        return Ok(false);
    }
    tx.execute(
        "INSERT INTO community_contacts (community, peer, added_ms) VALUES (?1, ?2, ?3)",
        params![community, contact, now],
    )?;
    Ok(true)
}

/// Whether `peer` is one of `community`'s contacts.
pub(super) fn is_contact(conn: &rusqlite::Connection, community: &str, peer: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_contacts WHERE community = ?1 AND peer = ?2",
            params![community, peer],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// `community`'s subscription leaves a pause of `away` ms at `now`: the
/// time of the pause doesn't count toward being short, or toward a turn's
/// wait. The node asked nobody meanwhile.
pub(super) fn back_from_pause(
    tx: &Transaction,
    community: &str,
    away: i64,
    now: i64,
) -> Result<()> {
    tx.execute(
        "UPDATE community_leads SET few_since_ms = MIN(few_since_ms + ?2, ?3),
             one_since_ms = MIN(one_since_ms + ?2, ?3),
             well_since_ms = MIN(well_since_ms + ?2, ?3), next_ms = next_ms + ?2
         WHERE community = ?1",
        params![community, away, now],
    )?;
    Ok(())
}

/// Whether a node with `usable` usable peers and `fresh` leads waiting for
/// their first try is short of leads at `now`.
fn is_short(usable: i64, fresh: i64, few_since: Option<i64>, now: i64) -> bool {
    usable < ENOUGH_PEERS
        && fresh == 0
        && (usable == 0 || few_since.is_some_and(|since| now - since >= SHORT_AFTER_MS))
}

/// `community`'s usable peers, and its leads not tried yet. A usable peer
/// is reachable, carries the community, and answered the last pull made
/// of it. The round's own test lets one that didn't answer be picked again
/// an hour later (`reachable_ready`); here it isn't a node to pull from
/// until it has answered. Otherwise a node whose peers all went silent
/// would seem to have them back for a few minutes of every hour, and the
/// 2 hours of having too few would never pass.
fn counts(conn: &rusqlite::Connection, community: &str) -> Result<(i64, i64)> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(kind = 'reachable' AND recheck_ms IS NULL
                             AND failed_ms IS NULL), 0),
                COALESCE(SUM(kind = 'potential' AND tries = 0), 0)
         FROM community_peers WHERE community = ?1",
        params![community],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

/// Since when the first of `community`'s leads still to have its first try
/// has been on the list.
fn waits_since(conn: &rusqlite::Connection, community: &str) -> Result<Option<i64>> {
    Ok(conn.query_row(
        "SELECT MIN(added_ms) FROM community_peers
         WHERE community = ?1 AND kind = 'potential' AND tries = 0",
        params![community],
        |r| r.get(0),
    )?)
}

/// Whether the node is short of leads for `community` at `now`, by what
/// its last round noted: for an ask that only a node short of leads makes
/// (`Db::take_referral_turn`).
pub(super) fn short_now(conn: &rusqlite::Connection, community: &str, now: i64) -> Result<bool> {
    if !subscribed(conn, community, true)? {
        return Ok(false);
    }
    let (usable, fresh) = counts(conn, community)?;
    let few_since = (usable < ENOUGH_PEERS).then(|| state(conn, community).map(|s| s.few_since));
    let few_since = few_since.transpose()?.map(|since| since.unwrap_or(now));
    Ok(is_short(usable, fresh, few_since, now))
}

fn state(conn: &rusqlite::Connection, community: &str) -> Result<State> {
    Ok(conn
        .query_row(
            "SELECT few_since_ms, one_since_ms, well_since_ms, turns, next_ms, told, day,
                    day_taken
             FROM community_leads WHERE community = ?1",
            params![community],
            |r| {
                Ok(State {
                    few_since: r.get(0)?,
                    one_since: r.get(1)?,
                    well_since: r.get(2)?,
                    turns: r.get(3)?,
                    next: r.get(4)?,
                    tries: match r.get::<_, i64>(5)? {
                        0 => Tries::Going,
                        1 => Tries::NobodyKnown,
                        _ => Tries::Made,
                    },
                    day: r.get(6)?,
                    taken: r.get(7)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

/// Whether the node knows of another node for `community` at `now`: a
/// contact, a node on its list of peers, or one it worked with. An
/// anchor's record isn't one by itself: it outlasts the owner removing her
/// contact.
fn knows_a_node(conn: &rusqlite::Connection, community: &CommunityId, now: i64) -> Result<bool> {
    let listed: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM community_contacts WHERE community = ?1)
             OR EXISTS (SELECT 1 FROM community_peers WHERE community = ?1)",
        params![community.to_string()],
        |r| r.get(0),
    )?;
    Ok(listed || !partners::worked_with(conn, &community.swarm_key(), now)?.is_empty())
}

/// Whether `peer` may be taken as an anchor of `community` at `now`: it
/// isn't on the list of peers, as a peer or a lead, isn't put off, and
/// didn't answer in the last 30 days that it doesn't carry the community.
fn free(tx: &rusqlite::Connection, community: &str, peer: &str, now: i64) -> Result<bool> {
    if kind_of(tx, community, peer)?.is_some() {
        return Ok(false);
    }
    let left: Option<i64> = tx
        .query_row(
            "SELECT left_ms FROM community_anchors WHERE community = ?1 AND peer = ?2",
            params![community, peer],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if left.is_some_and(|left| left > now - LEFT_ALONE_FOR_MS) {
        return Ok(false);
    }
    let until: Option<i64> = tx
        .query_row(
            "SELECT until_ms FROM community_excluded WHERE community = ?1 AND peer = ?2",
            params![community, peer],
            |r| r.get(0),
        )
        .optional()?;
    Ok(until.is_none_or(|until| until <= now))
}

/// `peer` answered at `now` that it doesn't carry `community`: its answer
/// to a try ended without the founding record, or it's a peer left alone
/// after its rechecks (`note_not_carrying`). For 30 days it isn't taken as
/// an anchor, a contact no more than a node worked with: a node that has
/// left is left alone (ADR 0047, amended 2026-12-22, part 2). Without this
/// a node short of leads would ask a contact that left once a day for as
/// long as it's short, which in a community of fewer than 5 nodes is
/// always.
///
/// Only the node's own choice of anchors is held back (`free`). A referral
/// that names the node, its introduction, and the owner adding it as a
/// contact are taken as they were. The last of these ends the 30 days, and
/// so does its serving the founding record (`carries_again`).
pub(super) fn seen_not_carrying(
    tx: &Transaction,
    community: &str,
    peer: &str,
    now: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO community_anchors (community, peer, left_ms) VALUES (?1, ?2, ?3)
         ON CONFLICT (community, peer) DO UPDATE SET left_ms = excluded.left_ms",
        params![community, peer, now],
    )?;
    Ok(())
}

/// `peer`'s answer that it doesn't carry `community` no longer holds it
/// back as an anchor: the owner added it as a contact, which is hers to
/// decide whatever this node made of it, or it has served the founding
/// record, so it carries the community again.
pub(super) fn carries_again(tx: &Transaction, community: &str, peer: &str) -> Result<()> {
    tx.execute(
        "UPDATE community_anchors SET left_ms = NULL
         WHERE community = ?1 AND peer = ?2 AND left_ms IS NOT NULL",
        params![community, peer],
    )?;
    Ok(())
}

/// When `peer` was last taken as an anchor of `community`, 0 if it isn't
/// remembered.
fn taken_ms(tx: &rusqlite::Connection, community: &str, peer: &str) -> Result<i64> {
    Ok(tx
        .query_row(
            "SELECT COALESCE(taken_ms, 0) FROM community_anchors
             WHERE community = ?1 AND peer = ?2",
            params![community, peer],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

/// Takes up to `most` anchors of `community` as leads at `now`: its
/// contacts first, then the nodes it worked with, in each kind the one
/// taken longest ago first. A contact is taken as the owner's contact is,
/// in the place of the newest waiting referral if the leads are full. A
/// partner is taken as a referral nobody gave, and not at all if the leads
/// are full.
fn take_anchors(tx: &Transaction, community: &CommunityId, now: i64, most: i64) -> Result<Turn> {
    let c = community.to_string();
    let mut turn = Turn::default();
    let mut left = most.max(0) as usize;
    let noted = |peer: &str| -> Result<()> {
        tx.execute(
            "INSERT INTO community_anchors (community, peer, taken_ms) VALUES (?1, ?2, ?3)
             ON CONFLICT (community, peer) DO UPDATE SET taken_ms = excluded.taken_ms",
            params![c, peer, now],
        )?;
        Ok(())
    };

    let listed: Vec<String> = tx
        .prepare_cached(
            "SELECT peer FROM community_contacts WHERE community = ?1 ORDER BY added_ms, rowid",
        )?
        .query_map(params![c], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut contacts = Vec::new();
    for (place, peer) in listed.iter().enumerate() {
        if free(tx, &c, peer, now)? {
            contacts.push((taken_ms(tx, &c, peer)?, place, peer));
        }
    }
    contacts.sort();
    for (_, _, peer) in contacts.into_iter().take(left) {
        if potential_here(tx, &c)? >= MAX_POTENTIAL {
            drop_newest_referral(tx, Some(&c))?;
        } else if potential_on_node(tx)? >= MAX_POTENTIAL_ON_NODE {
            drop_newest_referral(tx, None)?;
        }
        // A millisecond apart, so they're tried in the order taken.
        tx.execute(
            "INSERT INTO community_peers (community, peer, added_ms, kind, source)
             VALUES (?1, ?2, ?3, 'potential', 'contact')",
            params![c, peer, now + turn.contacts.len() as i64],
        )?;
        noted(peer)?;
        turn.contacts.push(peer.parse()?);
        left -= 1;
    }

    if left == 0 {
        return Ok(turn);
    }
    let mut worked = Vec::new();
    for (place, peer) in partners::worked_with(tx, &community.swarm_key(), now)?
        .into_iter()
        .enumerate()
    {
        if !listed.contains(&peer) && free(tx, &c, &peer, now)? {
            worked.push((taken_ms(tx, &c, &peer)?, place, peer));
        }
    }
    worked.sort();
    for (_, _, peer) in worked.into_iter().take(left) {
        if potential_here(tx, &c)? >= MAX_POTENTIAL
            || potential_on_node(tx)? >= MAX_POTENTIAL_ON_NODE
        {
            break;
        }
        let place = (turn.contacts.len() + turn.partners.len()) as i64;
        tx.execute(
            "INSERT INTO community_peers (community, peer, added_ms, kind, source)
             VALUES (?1, ?2, ?3, 'potential', 'referral')",
            params![c, peer, now + place],
        )?;
        noted(&peer)?;
        turn.partners.push(peer.parse()?);
    }
    Ok(turn)
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;
    use osp_proto::rpc::SubscriptionState;
    use tempfile::TempDir;

    use super::*;
    use crate::db::{
        community_peers::{
            MAX_REACHABLE, REACHABLE_FOR_MS, RECHECK_AFTER_MS, Referral, Sign, TriesOut,
        },
        partners::Way,
    };

    /// 2027-01-15 08:00 UTC, in Unix milliseconds.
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

    /// `peer` becomes a reachable peer of `c` that served at `at`.
    fn peer(db: &Db, c: &CommunityId, peer: &EndpointId, at: i64) {
        // A referrer of its own, as one gives 8 a day.
        let referrer = SecretKey::generate().public();
        assert_eq!(
            db.add_referral(c, peer, &referrer, at).unwrap(),
            Referral::Taken
        );
        db.note_served(c, peer, at).unwrap();
    }

    /// A try of the lead `peer` that nobody answers.
    fn failed_try(db: &Db, c: &CommunityId, peer: &EndpointId, at: i64) -> Option<TriesOut> {
        assert!(db.note_try(c, peer, at).unwrap());
        db.note_try_failed(c, peer, false, at).unwrap()
    }

    /// Every lead of `c` not tried yet is tried at `at`, and nobody answers.
    fn fail_fresh(db: &Db, c: &CommunityId, at: i64) {
        for lead in db.potential_first(c).unwrap() {
            failed_try(db, c, &lead, at);
        }
        for lead in db.potential_due(c, at).unwrap() {
            let fresh: bool = db
                .conn()
                .query_row(
                    "SELECT tries = 0 FROM community_peers WHERE community = ?1 AND peer = ?2",
                    params![c.to_string(), lead.to_string()],
                    |r| r.get(0),
                )
                .unwrap();
            if fresh {
                failed_try(db, c, &lead, at);
            }
        }
    }

    fn took(round: LeadsRound) -> Turn {
        match round {
            LeadsRound::Took(turn) => turn,
            other => panic!("no turn was taken: {other:?}"),
        }
    }

    /// The owner's contacts are a list of their own: 8 a community, in the
    /// order given, kept until she removes one. A ninth is tried as she
    /// asked and not kept.
    #[test]
    fn the_owners_contacts_are_kept_8_a_community_until_she_removes_one() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let given: Vec<EndpointId> = (1..=8).map(node).collect();
        for (i, contact) in given.iter().enumerate() {
            assert!(db.add_contact(&gardeners, contact, T0 + i as i64).unwrap());
        }
        assert_eq!(db.contacts(&gardeners).unwrap(), given);
        // Given again, it's one contact, in its place.
        assert!(db.add_contact(&gardeners, &given[2], T0 + 100).unwrap());
        assert_eq!(db.contacts(&gardeners).unwrap(), given);
        // A ninth is a lead, as any contact she adds, and isn't kept.
        let ninth = node(9);
        assert!(!db.add_contact(&gardeners, &ninth, T0 + 200).unwrap());
        assert_eq!(db.contacts(&gardeners).unwrap(), given);
        assert!(db.potential_peers(&gardeners).unwrap().contains(&ninth));

        // She removes one that still waits to be tried: it's off both
        // lists. One the community is pulled from stays a peer.
        assert!(db.remove_contact(&gardeners, &given[0]).unwrap());
        assert!(!db.remove_contact(&gardeners, &given[0]).unwrap());
        assert!(!db.potential_peers(&gardeners).unwrap().contains(&given[0]));
        db.note_served(&gardeners, &given[1], T0 + 300).unwrap();
        assert!(db.remove_contact(&gardeners, &given[1]).unwrap());
        assert_eq!(db.reachable_peers(&gardeners).unwrap(), vec![given[1]]);
        assert_eq!(db.contacts(&gardeners).unwrap(), given[2..]);
        // Now the ninth is kept, after the others.
        assert!(db.add_contact(&gardeners, &ninth, T0 + 400).unwrap());
        assert_eq!(db.contacts(&gardeners).unwrap().last(), Some(&ninth));
        assert_eq!(db.contacts(&gardeners).unwrap().len(), 7);

        // Another community's are apart, and there are none without a
        // subscription.
        let birds = subscribed(&db, 2);
        assert!(db.add_contact(&birds, &given[0], T0).unwrap());
        assert_eq!(db.contacts(&birds).unwrap(), vec![given[0]]);
        assert!(!db.add_contact(&community(3), &given[0], T0).unwrap());
        assert!(db.contacts(&community(3)).unwrap().is_empty());
    }

    /// A contact outlasts what takes a node off the list of peers: 3 failed
    /// tries, a full list and 14 quiet days. It's never shut out, and it's
    /// named to nobody while it isn't a peer that served.
    #[test]
    fn a_contact_survives_3_failed_tries_a_full_list_and_14_quiet_days() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let (alice, bob, carol) = (node(1), node(2), node(3));
        for contact in [alice, bob, carol] {
            db.add_contact(&gardeners, &contact, T0).unwrap();
        }
        // Alice never answers: after her third try she's off the list of
        // peers, with no exclusion, where a referral would be shut out for
        // 30 days.
        assert_eq!(failed_try(&db, &gardeners, &alice, T0), None);
        assert_eq!(failed_try(&db, &gardeners, &alice, T0 + DAY_MS), None);
        assert_eq!(
            failed_try(&db, &gardeners, &alice, T0 + 2 * DAY_MS),
            Some(TriesOut::Dropped)
        );
        assert!(!db.potential_peers(&gardeners).unwrap().contains(&alice));
        assert!(
            free(
                &db.conn().unchecked_transaction().unwrap(),
                &gardeners.to_string(),
                &alice.to_string(),
                T0 + 2 * DAY_MS
            )
            .unwrap()
        );

        // Bob served once, and then nothing for 14 days.
        db.note_served(&gardeners, &bob, T0).unwrap();
        // Carol served, and 64 others since: the full list lets her go.
        db.note_served(&gardeners, &carol, T0 + 1).unwrap();
        for n in 0..MAX_REACHABLE as u32 {
            peer(&db, &gardeners, &node(100 + n), T0 + DAY_MS + n as i64);
        }
        let on_list = db.reachable_peers(&gardeners).unwrap();
        assert_eq!(on_list.len() as i64, MAX_REACHABLE);
        assert!(!on_list.contains(&bob) && !on_list.contains(&carol));
        db.forget_quiet_peers(T0 + DAY_MS + REACHABLE_FOR_MS + 100)
            .unwrap();
        assert!(db.reachable_peers(&gardeners).unwrap().is_empty());

        // All three are her contacts still, and no answer names them.
        assert_eq!(db.contacts(&gardeners).unwrap(), vec![alice, bob, carol]);
        let asker = node(500);
        peer(&db, &gardeners, &asker, T0 + 20 * DAY_MS);
        assert!(
            db.referrals_for(&gardeners, &asker, T0 + 20 * DAY_MS)
                .unwrap()
                .is_empty()
        );
    }

    /// Unsubscribing deletes the contacts and what the node made of them,
    /// and leaves the record of working partners as it does today.
    #[test]
    fn unsubscribing_deletes_the_contacts_and_leaves_the_partner_record() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let (alice, bob) = (node(1), node(2));
        db.add_contact(&gardeners, &alice, T0).unwrap();
        failed_try(&db, &gardeners, &alice, T0);
        db.credit_partner(&gardeners, &bob, &bob, Way::ServedMe, 1_000, T0)
            .unwrap();
        // Short at once: Bob, whom it worked with, is taken as a lead.
        let turn = took(db.leads_round(&gardeners, T0, 0.0).unwrap());
        assert_eq!((turn.contacts, turn.partners), (vec![], vec![bob]));
        assert_eq!(db.anchors_taken(&gardeners).unwrap(), vec![(bob, T0)]);

        db.end_subscription(&gardeners).unwrap();
        assert!(db.contacts(&gardeners).unwrap().is_empty());
        assert!(db.anchors_taken(&gardeners).unwrap().is_empty());
        for table in ["community_contacts", "community_leads", "community_anchors"] {
            let rows: i64 = db
                .conn()
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(rows, 0, "{table}");
        }
        assert_eq!(
            db.partners(&gardeners, T0).unwrap(),
            vec![(bob, bob)],
            "the partner record stays"
        );

        // Subscribing again starts with the partners and nothing else: a
        // contact given before isn't remembered.
        db.activate_subscription(&gardeners, T0 + 15 * DAY_MS)
            .unwrap();
        let turn = took(db.leads_round(&gardeners, T0 + 15 * DAY_MS, 0.0).unwrap());
        assert_eq!((turn.contacts, turn.partners), (vec![], vec![bob]));
    }

    /// With no usable peer a node is short at once. With 1 to 3 it's short
    /// once it has had fewer than 4 for 2 hours, and not before. A lead
    /// waiting for its first try, a peer not carrying the community and
    /// one that didn't answer its last pull are each counted as the rule
    /// says. With 4 usable peers it never is.
    #[test]
    fn short_at_once_with_no_peer_and_after_2_hours_with_a_few() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        // Nobody: short at once, before any round, with nothing to try.
        let at_once = db.leads(&gardeners, T0).unwrap();
        assert!(at_once.short && at_once.usable == 0 && at_once.turns == 0);
        assert_eq!(
            took(db.leads_round(&gardeners, T0, 0.0).unwrap()),
            Turn::default()
        );
        assert_eq!(db.leads(&gardeners, T0).unwrap().turns, 1);

        // One peer, from T0 in a community of its own.
        let birds = subscribed(&db, 2);
        let alice = node(1);
        peer(&db, &birds, &alice, T0);
        for at in [T0, T0 + HOUR_MS, T0 + SHORT_AFTER_MS - 1] {
            assert_eq!(
                db.leads_round(&birds, at, 0.0).unwrap(),
                LeadsRound::NotShort
            );
            assert!(!db.leads(&birds, at).unwrap().short);
        }
        // A lead waits for its first try at the 2 hours: not short. Once
        // it's tried and nobody answered, short at once: the 2 hours run
        // on having too few peers.
        let lead = node(2);
        db.add_referral(&birds, &lead, &alice, T0 + SHORT_AFTER_MS - 1)
            .unwrap();
        let at = T0 + SHORT_AFTER_MS + 5;
        assert_eq!(
            db.leads_round(&birds, at, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        failed_try(&db, &birds, &lead, at);
        let leads = db.leads(&birds, at).unwrap();
        assert!(leads.short);
        assert_eq!((leads.usable, leads.few_since_ms), (1, Some(T0)));
        assert!(matches!(
            db.leads_round(&birds, at, 0.0).unwrap(),
            LeadsRound::Took(_)
        ));

        // Four peers: never short, in 14 quiet days of rounds, and no
        // anchor is touched, though it has a contact and a partner.
        let frogs = subscribed(&db, 3);
        db.add_contact(&frogs, &node(40), T0).unwrap();
        failed_try(&db, &frogs, &node(40), T0);
        db.credit_partner(&frogs, &node(41), &node(41), Way::ServedMe, 500, T0)
            .unwrap();
        let four: Vec<EndpointId> = (10..14).map(node).collect();
        for p in &four {
            peer(&db, &frogs, p, T0);
        }
        let mut at = T0;
        while at < T0 + REACHABLE_FOR_MS {
            assert_eq!(
                db.leads_round(&frogs, at, 0.0).unwrap(),
                LeadsRound::NotShort
            );
            at += 3 * 60 * 1000;
        }
        assert!(db.anchors_taken(&frogs).unwrap().is_empty());
        assert_eq!(db.leads(&frogs, at).unwrap().few_since_ms, None);

        // One of the four stops carrying the community: it isn't usable,
        // and the 2 hours begin. One that didn't answer isn't either,
        // until it answers a pull: the hour after which it's picked again
        // doesn't make it a node to pull from.
        assert_eq!(
            db.note_not_carrying(&frogs, &four[0], at).unwrap(),
            Some(Sign::First)
        );
        assert_eq!(
            db.leads_round(&frogs, at, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        assert_eq!(db.leads(&frogs, at).unwrap().few_since_ms, Some(at));
        db.note_unanswered(&frogs, &four[1], at + HOUR_MS).unwrap();
        assert_eq!(db.leads(&frogs, at + HOUR_MS + 1).unwrap().usable, 2);
        assert_eq!(db.leads(&frogs, at + 2 * HOUR_MS).unwrap().usable, 2);
        db.note_answered(&frogs, &four[1]).unwrap();
        assert_eq!(db.leads(&frogs, at + 2 * HOUR_MS).unwrap().usable, 3);
        let turn = took(db.leads_round(&frogs, at + SHORT_AFTER_MS, 0.0).unwrap());
        assert_eq!((turn.contacts, turn.partners), (vec![], vec![node(41)]));

        // Not for a subscription that is paused: it asks nobody.
        db.move_subscription(
            &gardeners,
            SubscriptionState::Active,
            SubscriptionState::Paused,
            T0 + DAY_MS,
        )
        .unwrap();
        assert!(!db.leads(&gardeners, T0 + DAY_MS).unwrap().short);
        assert_eq!(
            db.leads_round(&gardeners, T0 + 2 * DAY_MS, 0.0).unwrap(),
            LeadsRound::NotShort
        );
    }

    /// While a node stays short its turns come 2, 4, 8, 12 and then every
    /// 24 hours apart, each wait varied by a fifth at most. They start
    /// from 2 hours again only after a whole day without being short. A
    /// restart keeps all of it.
    #[test]
    fn the_waits_grow_to_24_hours_and_start_over_after_a_day_not_short() {
        let (dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let mut at = T0;
        assert!(matches!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::Took(_)
        ));
        for hours in [2, 4, 8, 12, 24, 24, 24] {
            let wait = hours * HOUR_MS;
            assert_eq!(
                db.leads_round(&gardeners, at + wait - 1, 0.0).unwrap(),
                LeadsRound::Waiting,
                "{hours}"
            );
            at += wait;
            assert!(
                matches!(
                    db.leads_round(&gardeners, at, 0.0).unwrap(),
                    LeadsRound::Took(_)
                ),
                "{hours}"
            );
        }
        assert_eq!(db.leads(&gardeners, at).unwrap().turns, 8);

        // It has its peers for a day less a moment, and is short again:
        // its next turn comes when it was due, and the waits go on from
        // where they were.
        drop(db);
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let four: Vec<EndpointId> = (10..14).map(node).collect();
        for p in &four {
            peer(&db, &gardeners, p, at);
        }
        // Every one of the four stops carrying the community, or serves
        // its founding record again.
        let stop = |at: i64| {
            for p in &four {
                assert_eq!(
                    db.note_not_carrying(&gardeners, p, at).unwrap(),
                    Some(Sign::First)
                );
            }
        };
        let back = |at: i64| {
            for p in &four {
                db.note_served(&gardeners, p, at).unwrap();
            }
        };
        assert_eq!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        let almost = at + WAITS_START_OVER_AFTER_MS - 1;
        assert_eq!(
            db.leads_round(&gardeners, almost, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        stop(almost);
        assert_eq!(
            db.leads_round(&gardeners, almost, 0.0).unwrap(),
            LeadsRound::Waiting,
            "24 hours after its eighth turn, and no sooner"
        );
        at = almost + 1;
        assert!(matches!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::Took(_)
        ));
        assert_eq!(db.leads(&gardeners, at).unwrap().turns, 9);
        assert_eq!(
            db.leads_round(&gardeners, at + 24 * HOUR_MS - 1, 0.0)
                .unwrap(),
            LeadsRound::Waiting
        );

        // A whole day with its peers: the waits start over.
        at += 2 * HOUR_MS;
        back(at);
        assert_eq!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        assert_eq!(db.leads(&gardeners, at).unwrap().turns, 9);
        at += WAITS_START_OVER_AFTER_MS;
        assert_eq!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        assert_eq!(db.leads(&gardeners, at).unwrap().turns, 0);
        stop(at);
        // Each wait is varied by a fifth, and never by more: 2 hours and
        // 24 minutes, 4 hours and 48 minutes, then 8 hours less 96.
        let mut vary = 0.2;
        for (hours, next_vary) in [(2, 9.0), (4, -9.0), (8, 0.0)] {
            assert!(matches!(
                db.leads_round(&gardeners, at, vary).unwrap(),
                LeadsRound::Took(_)
            ));
            let wait = hours * HOUR_MS;
            let wait = wait + (wait as f64 * vary.clamp(-0.2, 0.2)) as i64;
            assert_eq!(
                db.leads_round(&gardeners, at + wait - 1, 0.0).unwrap(),
                LeadsRound::Waiting,
                "{hours}"
            );
            at += wait;
            vary = next_vary;
        }
        assert!(matches!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::Took(_)
        ));
    }

    /// A turn takes 2 anchors at most and a UTC day 6: the owner's
    /// contacts in the order given, then the nodes it worked with, the
    /// most work first. None holds a place: each is a lead, tried like any
    /// other, and named to nobody.
    #[test]
    fn two_anchors_a_turn_and_6_a_day_contacts_before_partners() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let contacts: Vec<EndpointId> = (1..=3).map(node).collect();
        for (i, contact) in contacts.iter().enumerate() {
            db.add_contact(&gardeners, contact, T0 - DAY_MS + i as i64)
                .unwrap();
            // Each was tried when she gave it, and didn't answer 3 times.
            for day in 0..3 {
                failed_try(&db, &gardeners, contact, T0 - 9 * DAY_MS + day * DAY_MS);
            }
        }
        assert!(db.potential_peers(&gardeners).unwrap().is_empty());
        // Six nodes it worked with, the sixth the most.
        let partners: Vec<EndpointId> = (11..=16).map(node).collect();
        for (i, partner) in partners.iter().enumerate() {
            db.credit_partner(
                &gardeners,
                partner,
                partner,
                Way::ServedMe,
                1_000 * (i as u64 + 1),
                T0 - DAY_MS,
            )
            .unwrap();
        }
        // One it worked with 90 days ago, and one that sent bad data.
        let (old, bad) = (node(20), node(21));
        db.credit_partner(
            &gardeners,
            &bad,
            &bad,
            Way::ServedMe,
            9_000_000,
            T0 - DAY_MS,
        )
        .unwrap();
        db.bad_partner(&gardeners, &bad, &bad, T0 - DAY_MS).unwrap();
        db.conn()
            .execute(
                "INSERT INTO partners (swarm, node, endpoint, served_me, faded_ms)
                 VALUES (?1, ?2, ?2, 1e12, ?3)",
                params![gardeners.swarm_key(), old.to_string(), T0 - 90 * DAY_MS - 1],
            )
            .unwrap();

        // 08:00: the first two contacts.
        let turn = took(db.leads_round(&gardeners, T0, 0.0).unwrap());
        assert_eq!(
            (turn.contacts, turn.partners),
            (contacts[..2].to_vec(), vec![])
        );
        // Leads, and nothing more: on no list of peers that serve, in no
        // answer, and waiting for their first try the node isn't short.
        assert!(db.reachable_peers(&gardeners).unwrap().is_empty());
        assert_eq!(db.potential_first(&gardeners).unwrap(), contacts[..2]);
        assert_eq!(
            db.leads_round(&gardeners, T0 + 1, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        assert!(!db.leads(&gardeners, T0 + 1).unwrap().short);
        fail_fresh(&db, &gardeners, T0 + 1);
        let leads = db.leads(&gardeners, T0 + 2).unwrap();
        assert!(leads.short);
        assert_eq!((leads.usable, leads.turns, leads.tried), (0, 1, 2));
        assert_eq!(
            db.leads_round(&gardeners, T0 + 2, 0.0).unwrap(),
            LeadsRound::Waiting
        );

        // 10:00: the third contact, and the node it worked with most.
        let at = T0 + 2 * HOUR_MS;
        let turn = took(db.leads_round(&gardeners, at, 0.0).unwrap());
        assert_eq!(
            (turn.contacts, turn.partners),
            (vec![contacts[2]], vec![partners[5]])
        );
        fail_fresh(&db, &gardeners, at);
        // 14:00: the next two it worked with. Six in the day.
        let at = at + 4 * HOUR_MS;
        let turn = took(db.leads_round(&gardeners, at, 0.0).unwrap());
        assert_eq!(
            (turn.contacts, turn.partners),
            (vec![], vec![partners[4], partners[3]])
        );
        fail_fresh(&db, &gardeners, at);
        assert_eq!(db.leads(&gardeners, at).unwrap().tried, 6);
        // 22:00: the day's 6 are taken, and the turn waits for the day to
        // turn.
        let at = at + 8 * HOUR_MS;
        assert_eq!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::DaySpent
        );
        let midnight = (day_of(T0) + 1) * DAY_MS;
        assert_eq!(
            db.leads_round(&gardeners, midnight - 1, 0.0).unwrap(),
            LeadsRound::Waiting
        );
        let turn = took(db.leads_round(&gardeners, midnight, 0.0).unwrap());
        assert_eq!(
            (turn.contacts, turn.partners),
            (vec![], vec![partners[2], partners[1]])
        );
        // Neither the one from 90 days ago nor the one that sent bad data
        // was taken, and none is named to a peer that asks.
        let taken: Vec<EndpointId> = db
            .anchors_taken(&gardeners)
            .unwrap()
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        assert_eq!(taken.len(), 8);
        assert!(!taken.contains(&old) && !taken.contains(&bad));
        let asker = node(500);
        peer(&db, &gardeners, &asker, midnight);
        assert!(
            db.referrals_for(&gardeners, &asker, midnight)
                .unwrap()
                .is_empty()
        );
    }

    /// A contact whose 3 tries fail is taken again when its turn comes. A
    /// node it worked with isn't for 30 days, as any lead. One that
    /// answered without the founding record isn't taken again for 30
    /// days, whichever it is.
    #[test]
    fn a_contact_is_taken_again_in_its_turn_and_a_partner_not_for_30_days() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let (contact, partner) = (node(1), node(2));
        db.add_contact(&gardeners, &contact, T0).unwrap();
        db.credit_partner(&gardeners, &partner, &partner, Way::ServedMe, 1_000, T0)
            .unwrap();
        // The contact she gave is tried first, and nobody answers. Then
        // the node is short: its partner is taken.
        failed_try(&db, &gardeners, &contact, T0);
        let turn = took(db.leads_round(&gardeners, T0, 0.0).unwrap());
        assert_eq!((turn.contacts, turn.partners), (vec![], vec![partner]));
        failed_try(&db, &gardeners, &partner, T0);
        // Both use their other two tries, a day apart.
        for day in 1..3 {
            let at = T0 + day * DAY_MS;
            let out = failed_try(&db, &gardeners, &contact, at);
            assert_eq!(out, (day == 2).then_some(TriesOut::Dropped));
            let out = failed_try(&db, &gardeners, &partner, at);
            assert_eq!(out, (day == 2).then_some(TriesOut::Excluded));
        }
        assert!(db.potential_peers(&gardeners).unwrap().is_empty());
        // The next turn takes the contact again, and not the partner.
        let mut at = T0 + 3 * DAY_MS;
        let turn = took(db.leads_round(&gardeners, at, 0.0).unwrap());
        assert_eq!((turn.contacts, turn.partners), (vec![contact], vec![]));
        // It answers, without the founding record: it doesn't carry the
        // community. It's dropped, and not taken again for 30 days, though
        // turns come: a node that has left is left alone. It stays her
        // contact.
        assert!(db.note_try(&gardeners, &contact, at).unwrap());
        assert_eq!(
            db.note_not_carrying(&gardeners, &contact, at).unwrap(),
            Some(Sign::Lead)
        );
        let left = at;
        for days in [1, 2, 7, 20] {
            at = left + days * DAY_MS;
            assert_eq!(
                took(db.leads_round(&gardeners, at, 0.0).unwrap()),
                Turn::default(),
                "day {days}"
            );
        }
        assert_eq!(db.contacts(&gardeners).unwrap(), vec![contact]);
        // 30 days after its last try, the partner is taken again: its
        // work, 32 days old, is still on record. The contact isn't yet.
        at = T0 + 2 * DAY_MS + EXCLUDED_FOR_MS + 1;
        let turn = took(db.leads_round(&gardeners, at, 0.0).unwrap());
        assert_eq!((turn.contacts, turn.partners), (vec![], vec![partner]));
        failed_try(&db, &gardeners, &partner, at);
        // A day later the contact's 30 days are over too.
        at = left + LEFT_ALONE_FOR_MS + 1;
        let turn = took(db.leads_round(&gardeners, at, 0.0).unwrap());
        assert_eq!((turn.contacts, turn.partners), (vec![contact], vec![]));

        // A contact that serves is a peer like any other, and no anchor
        // any more while it is.
        db.note_served(&gardeners, &contact, at).unwrap();
        assert_eq!(db.reachable_peers(&gardeners).unwrap(), vec![contact]);
        assert_eq!(db.leads(&gardeners, at).unwrap().usable, 1);
    }

    /// Taking a node off her contacts ends that it's kept as one, and
    /// nothing else. One that answered that it doesn't carry the community
    /// is left alone for the rest of its 30 days, though this node worked
    /// with it too and may take those. Given again it's tried at once, as
    /// any contact she adds.
    #[test]
    fn a_contact_she_removes_is_left_alone_for_the_rest_of_its_30_days() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        // Bob's node was her way in, so hers worked with it as well. Then
        // it left: it answers a try without the founding record.
        let bob = node(1);
        db.add_contact(&gardeners, &bob, T0).unwrap();
        db.credit_partner(&gardeners, &bob, &bob, Way::ServedMe, 1_000, T0)
            .unwrap();
        let says_no = |at: i64| {
            assert!(db.note_try(&gardeners, &bob, at).unwrap());
            assert_eq!(
                db.note_not_carrying(&gardeners, &bob, at).unwrap(),
                Some(Sign::Lead)
            );
        };
        says_no(T0);
        let turn = took(db.leads_round(&gardeners, T0, 0.0).unwrap());
        assert_eq!(turn, Turn::default());

        // She takes it off. Her node has nobody and takes a turn a day,
        // and none is Bob's until his 30 days are over.
        assert!(db.remove_contact(&gardeners, &bob).unwrap());
        assert!(db.contacts(&gardeners).unwrap().is_empty());
        for day in 1..30 {
            let turn = took(db.leads_round(&gardeners, T0 + day * DAY_MS, 0.0).unwrap());
            assert_eq!(turn, Turn::default(), "day {day}");
        }
        let at = T0 + LEFT_ALONE_FOR_MS;
        let turn = took(db.leads_round(&gardeners, at, 0.0).unwrap());
        assert_eq!((turn.contacts, turn.partners), (vec![], vec![bob]));

        // He says no again, and that's 30 days more. She gives him as a
        // contact all the same, which is hers to decide.
        says_no(at);
        let at = at + DAY_MS;
        let turn = took(db.leads_round(&gardeners, at, 0.0).unwrap());
        assert_eq!(turn, Turn::default());
        assert!(db.add_contact(&gardeners, &bob, at).unwrap());
        assert_eq!(db.potential_first(&gardeners).unwrap(), vec![bob]);
    }

    /// The UTC day's 6 anchors are a count of their own. Taking nodes off
    /// her contacts gives the day none back. One taken as her contact and,
    /// once she has removed it, again as a node this one worked with
    /// counts both times.
    #[test]
    fn removing_contacts_gives_the_day_no_more_than_its_6_anchors() {
        let (_dir, db) = open();
        // Contacts tried when she gave them, 3 times each, and silent.
        let give = |c: &CommunityId, contacts: &[EndpointId]| {
            for (i, contact) in contacts.iter().enumerate() {
                let at = T0 - 9 * DAY_MS;
                db.add_contact(c, contact, at + i as i64).unwrap();
                for day in 0..3 {
                    failed_try(&db, c, contact, at + day * DAY_MS);
                }
            }
        };
        let gardeners = subscribed(&db, 1);
        let contacts: Vec<EndpointId> = (1..=8).map(node).collect();
        give(&gardeners, &contacts);
        // 08:00, 10:00 and 14:00: two a turn, and none answers.
        let mut at = T0;
        for (turn, wait) in contacts.chunks(2).zip([2, 4, 8]) {
            let taken = took(db.leads_round(&gardeners, at, 0.0).unwrap());
            assert_eq!(taken.contacts, turn);
            fail_fresh(&db, &gardeners, at);
            at += wait * HOUR_MS;
        }
        // She takes those six off. The turn due at 22:00 has two contacts
        // it hasn't taken, and still waits for the day to turn.
        for contact in &contacts[..6] {
            assert!(db.remove_contact(&gardeners, contact).unwrap());
        }
        assert_eq!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::DaySpent
        );
        let midnight = (day_of(T0) + 1) * DAY_MS;
        let turn = took(db.leads_round(&gardeners, midnight, 0.0).unwrap());
        assert_eq!(turn.contacts, contacts[6..]);

        // Bob's node is her contact in Birds, and hers worked with it and
        // with three others.
        let birds = subscribed(&db, 2);
        let (bob, carol) = (node(11), node(12));
        give(&birds, &[bob, carol]);
        let others: Vec<EndpointId> = (13..=15).map(node).collect();
        for (n, partner) in others.iter().chain([&bob]).enumerate() {
            let work = 1_000 * (9 - n as u64);
            db.credit_partner(&birds, partner, partner, Way::ServedMe, work, T0 - DAY_MS)
                .unwrap();
        }
        let turn = took(db.leads_round(&birds, T0, 0.0).unwrap());
        assert_eq!((turn.contacts, turn.partners), (vec![bob, carol], vec![]));
        fail_fresh(&db, &birds, T0);
        // She removes Bob's. It was taken last, so its turn as one of the
        // others comes after theirs.
        assert!(db.remove_contact(&birds, &bob).unwrap());
        let at = T0 + 2 * HOUR_MS;
        let turn = took(db.leads_round(&birds, at, 0.0).unwrap());
        assert_eq!(turn.partners, others[..2]);
        fail_fresh(&db, &birds, at);
        let at = at + 4 * HOUR_MS;
        let turn = took(db.leads_round(&birds, at, 0.0).unwrap());
        assert_eq!(turn.partners, [others[2], bob]);
        fail_fresh(&db, &birds, at);
        // Five nodes, and six taken.
        assert_eq!(
            db.leads_round(&birds, at + 8 * HOUR_MS, 0.0).unwrap(),
            LeadsRound::DaySpent
        );
    }

    /// A contact she removed is no node this one knows of, whatever it
    /// remembers of trying it. So a founder whose only contact never served
    /// is told nothing again once she has taken it off, as before she gave
    /// it (`Core::short_of_nodes`).
    #[test]
    fn a_contact_she_removed_is_no_longer_a_node_this_one_knows_of() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let bob = node(1);
        db.add_contact(&gardeners, &bob, T0 - 9 * DAY_MS).unwrap();
        for day in 0..3 {
            failed_try(&db, &gardeners, &bob, T0 - 9 * DAY_MS + day * DAY_MS);
        }
        assert_eq!(
            took(db.leads_round(&gardeners, T0, 0.0).unwrap()).contacts,
            [bob]
        );
        failed_try(&db, &gardeners, &bob, T0);
        let knew = |at: i64| {
            db.leads_round(&gardeners, at, 0.0).unwrap();
            db.leads(&gardeners, at).unwrap().knew_a_node
        };
        assert!(knew(T0 + 1));
        assert!(db.remove_contact(&gardeners, &bob).unwrap());
        assert!(!knew(T0 + 2));
        // The number of nodes tried is what her node did, and stays.
        assert_eq!(db.leads(&gardeners, T0 + 2).unwrap().tried, 1);
    }

    /// The owner is told when her node has no node to pull the community
    /// from, or has had 1 for 2 hours, and only once its first tries have
    /// left it short: within 3 hours, though it has anchors left to take.
    /// With 2 or 3 nodes it goes on trying and she's told nothing. Once
    /// she's told, a lead being tried doesn't take the notice away.
    #[test]
    fn the_owner_is_told_with_no_node_or_one_once_the_first_tries_failed() {
        const ROUND: i64 = 3 * 60 * 1000;
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let alice = node(1);
        peer(&db, &gardeners, &alice, T0);
        // Five contacts that never answered, each off the list of peers
        // after its 3 tries.
        let contacts: Vec<EndpointId> = (11..=15).map(node).collect();
        for (i, contact) in contacts.iter().enumerate() {
            db.add_contact(&gardeners, contact, T0 - 9 * DAY_MS + i as i64)
                .unwrap();
            for day in 0..3 {
                failed_try(&db, &gardeners, contact, T0 - 9 * DAY_MS + day * DAY_MS);
            }
        }
        let told = |at: i64| db.leads(&gardeners, at).unwrap().told(at);

        // One node for 2 hours, a round every 3 minutes: not short, and
        // nothing told.
        let mut at = T0;
        while at < T0 + SHORT_AFTER_MS {
            assert_eq!(
                db.leads_round(&gardeners, at, 0.0).unwrap(),
                LeadsRound::NotShort
            );
            assert!(!told(at));
            at += ROUND;
        }
        // Short: the first two contacts are taken. Nothing is told while
        // one of them still waits for its try.
        let turn = took(db.leads_round(&gardeners, at, 0.0).unwrap());
        assert_eq!(turn.contacts, contacts[..2]);
        assert!(!told(at));
        failed_try(&db, &gardeners, &contacts[0], at);
        at += ROUND;
        assert_eq!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        assert!(!told(at));
        failed_try(&db, &gardeners, &contacts[1], at);
        // Both tried, and neither answered. The next round finds the node
        // short with nothing to take, and its owner is told: 6 minutes
        // after the 2 hours, with three contacts it hasn't taken yet.
        at += ROUND;
        assert_eq!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::Waiting
        );
        assert!(told(at));
        assert!(at - T0 < 3 * HOUR_MS);
        let leads = db.leads(&gardeners, at).unwrap();
        assert_eq!((leads.usable, leads.tried), (1, 2));
        assert_eq!(leads.one_since_ms, Some(T0));

        // The next turn, 2 hours after the first, takes two more. While
        // they wait the node isn't short, and she's still told: it still
        // has 1 node.
        at = T0 + 2 * SHORT_AFTER_MS;
        let turn = took(db.leads_round(&gardeners, at, 0.0).unwrap());
        assert_eq!(turn.contacts, contacts[2..4]);
        assert!(!db.leads(&gardeners, at).unwrap().short);
        assert!(told(at));
        fail_fresh(&db, &gardeners, at);

        // A second node serves. With 2 the node is still short of leads
        // and goes on with its turns, and its owner is told nothing.
        let bob = node(2);
        at += 2 * ROUND;
        peer(&db, &gardeners, &bob, at);
        assert_eq!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::Waiting
        );
        let leads = db.leads(&gardeners, at).unwrap();
        assert!(leads.short && leads.usable == 2 && !leads.told(at));
        // Bob's node stops answering: 1 node again, from now. She's told
        // once that has lasted 2 hours, and how long it has.
        at = T0 + 5 * HOUR_MS;
        db.note_unanswered(&gardeners, &bob, at).unwrap();
        db.leads_round(&gardeners, at, 0.0).unwrap();
        assert!(!told(at) && !told(at + TOLD_AFTER_MS - 1));
        assert!(told(at + TOLD_AFTER_MS));
        assert_eq!(db.leads(&gardeners, at).unwrap().one_since_ms, Some(at));
        // It answers a pull: nothing to tell.
        at += TOLD_AFTER_MS;
        db.note_answered(&gardeners, &bob).unwrap();
        assert!(!told(at));

        // Four nodes: it isn't short, and what its tries came to is over.
        for n in [3, 4] {
            peer(&db, &gardeners, &node(n), at);
        }
        assert_eq!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        assert!(!db.leads(&gardeners, at).unwrap().tries_made);
        // All four stop answering. Short at once, and its next turn isn't
        // due: the round takes nothing, and she's told in that round.
        at += 10 * ROUND;
        for n in 1..=4 {
            db.note_unanswered(&gardeners, &node(n), at).unwrap();
        }
        assert!(!told(at), "no round has seen it yet");
        assert_eq!(
            db.leads_round(&gardeners, at, 0.0).unwrap(),
            LeadsRound::Waiting
        );
        assert!(told(at));
        assert_eq!(db.leads(&gardeners, at).unwrap().usable, 0);

        // A node that never had a peer: two contacts, tried when given.
        // Nothing is told while they wait. Both fail, the next round has
        // nothing to take, and she's told within minutes.
        let birds = subscribed(&db, 2);
        for contact in &contacts[..2] {
            db.add_contact(&birds, contact, T0).unwrap();
        }
        assert_eq!(
            db.leads_round(&birds, T0, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        assert!(!db.leads(&birds, T0).unwrap().told(T0));
        fail_fresh(&db, &birds, T0);
        let at = T0 + 2 * ROUND;
        assert_eq!(
            took(db.leads_round(&birds, at, 0.0).unwrap()),
            Turn::default()
        );
        let leads = db.leads(&birds, at).unwrap();
        assert!(leads.told(at));
        assert_eq!((leads.usable, leads.tried), (0, 2));
        assert!(leads.knew_a_node);
        // A node with no contact, no peer and nobody it worked with knows
        // of no other node: what its owner is told then depends on whether
        // it founded the community (`Core::short_of_nodes`).
        let frogs = subscribed(&db, 3);
        took(db.leads_round(&frogs, at, 0.0).unwrap());
        let leads = db.leads(&frogs, at).unwrap();
        assert!(leads.told(at) && !leads.knew_a_node);
        // The first other node turns up. While it waits for its try, and
        // while it's being tried, that stays: the tries made are from
        // before it. It counts once a round has nothing left to take.
        db.add_introduction(&frogs, &bob, at).unwrap();
        let knew = |at: i64| db.leads(&frogs, at).unwrap().knew_a_node;
        assert!(!knew(at));
        assert_eq!(
            db.leads_round(&frogs, at, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        assert!(db.note_try(&frogs, &bob, at).unwrap());
        assert!(!knew(at));
        db.note_try_failed(&frogs, &bob, false, at).unwrap();
        assert!(!knew(at));
        assert_eq!(
            db.leads_round(&frogs, at + ROUND, 0.0).unwrap(),
            LeadsRound::Waiting
        );
        assert!(knew(at + ROUND));
        // So does one it worked with.
        let toads = subscribed(&db, 4);
        db.credit_partner(&toads, &alice, &alice, Way::ServedMe, 1_000, at)
            .unwrap();
        assert_eq!(
            took(db.leads_round(&toads, at, 0.0).unwrap()).partners,
            [alice]
        );
        assert!(!db.leads(&toads, at).unwrap().told(at));
        fail_fresh(&db, &toads, at);
        db.leads_round(&toads, at + ROUND, 0.0).unwrap();
        let leads = db.leads(&toads, at + ROUND).unwrap();
        assert!(leads.told(at + ROUND) && leads.knew_a_node);
        // A contact that answers that it doesn't carry the community is off
        // the list at once, and counts among the nodes tried, for the 30
        // days her node leaves it alone.
        let newts = subscribed(&db, 5);
        db.add_contact(&newts, &alice, at).unwrap();
        assert!(db.note_try(&newts, &alice, at).unwrap());
        assert_eq!(
            db.note_not_carrying(&newts, &alice, at).unwrap(),
            Some(Sign::Lead)
        );
        took(db.leads_round(&newts, at, 0.0).unwrap());
        let tried = |at: i64| db.leads(&newts, at).unwrap().tried;
        assert!(db.leads(&newts, at).unwrap().told(at));
        assert_eq!((tried(at), tried(at + LEFT_ALONE_FOR_MS)), (1, 0));
        // Not of a subscription that is paused.
        let (active, off) = (SubscriptionState::Active, SubscriptionState::Paused);
        db.move_subscription(&birds, active, off, at).unwrap();
        assert!(!db.leads(&birds, at).unwrap().told(at));
    }

    /// A lead can wait for hours before its first try: its node is busy and
    /// is asked for other communities too, or the day's tries are spent. It
    /// holds back what the owner is told for half an hour at most, so she's
    /// told within 3 hours all the same. Nothing else comes of it: the node
    /// isn't short of leads, and takes no anchor in its place.
    #[test]
    fn a_lead_that_waits_for_its_first_try_holds_the_notice_back_for_half_an_hour() {
        const ROUND: i64 = 3 * 60 * 1000;
        let (_dir, db) = open();
        let (alice, bob, carol, dave) = (node(1), node(2), node(3), node(4));
        // A round every 3 minutes from `from` on, until the owner is told:
        // how long that took.
        let told_after = |c: &CommunityId, from: i64| {
            for at in (0..).map(|n| from + n * ROUND) {
                assert!(at - from <= 4 * HOUR_MS, "never told");
                db.leads_round(c, at, 0.0).unwrap();
                if db.leads(c, at).unwrap().told(at) {
                    return at - from;
                }
            }
            unreachable!()
        };

        // No node, and a contact that isn't tried. Carol's node, which hers
        // worked with, isn't taken meanwhile.
        let gardeners = subscribed(&db, 1);
        db.add_contact(&gardeners, &bob, T0).unwrap();
        db.credit_partner(&gardeners, &carol, &carol, Way::ServedMe, 1_000, T0)
            .unwrap();
        assert_eq!(told_after(&gardeners, T0), HOLDS_BACK_MS);
        let mut at = T0 + HOLDS_BACK_MS;
        let leads = db.leads(&gardeners, at).unwrap();
        assert!(!leads.short && leads.knew_a_node);
        assert_eq!((leads.usable, leads.tried, leads.turns), (0, 0, 0));
        // Its try comes at last, and nobody answers. She's told all along,
        // and the next round takes Carol's.
        failed_try(&db, &gardeners, &bob, at);
        assert!(db.leads(&gardeners, at).unwrap().told(at));
        at += ROUND;
        let turn = took(db.leads_round(&gardeners, at, 0.0).unwrap());
        assert_eq!((turn.contacts, turn.partners), (vec![], vec![carol]));
        assert!(db.leads(&gardeners, at).unwrap().told(at));

        // One node. The 2 hours pass, the turn takes two nodes hers worked
        // with, and neither can be tried: told half an hour after that.
        let birds = subscribed(&db, 2);
        peer(&db, &birds, &alice, T0);
        for former in [&carol, &dave] {
            db.credit_partner(&birds, former, former, Way::ServedMe, 1_000, T0)
                .unwrap();
        }
        let after = told_after(&birds, T0);
        assert_eq!(after, TOLD_AFTER_MS + HOLDS_BACK_MS);
        assert!(after < 3 * HOUR_MS);
        assert_eq!(db.anchors_taken(&birds).unwrap().len(), 2);

        // A pause isn't time a lead has waited: 6 minutes of the half hour
        // had passed when it began, and the rest goes on after it.
        let frogs = subscribed(&db, 3);
        db.add_contact(&frogs, &bob, T0).unwrap();
        db.leads_round(&frogs, T0, 0.0).unwrap();
        let (active, off) = (SubscriptionState::Active, SubscriptionState::Paused);
        let paused = T0 + 2 * ROUND;
        db.move_subscription(&frogs, active, off, paused).unwrap();
        let resumed = paused + 10 * DAY_MS;
        db.move_subscription(&frogs, off, active, resumed).unwrap();
        assert_eq!(told_after(&frogs, resumed), HOLDS_BACK_MS - 2 * ROUND);

        // A founder who has been alone for days: the half hour is that of
        // the first node that turns up, not of her days alone.
        let toads = subscribed(&db, 4);
        took(db.leads_round(&toads, T0, 0.0).unwrap());
        let at = T0 + 5 * DAY_MS;
        db.add_introduction(&toads, &bob, at).unwrap();
        let knew = |at: i64| {
            db.leads_round(&toads, at, 0.0).unwrap();
            db.leads(&toads, at).unwrap().knew_a_node
        };
        assert!(!knew(at) && !knew(at + HOLDS_BACK_MS - 1));
        assert!(knew(at + HOLDS_BACK_MS));
    }

    /// The 30 days after a node answered that it doesn't carry the
    /// community hold back this node's own choice of anchors, and nothing
    /// else. A peer goes through part 2's three rechecks first. A referral
    /// that names the node, and its own introduction, are taken as any
    /// other. The owner adding it as a contact has it tried in the next
    /// round. Serving the founding record, or the owner's choice, ends
    /// the 30 days.
    #[test]
    fn the_30_days_hold_back_only_the_nodes_own_choice_of_anchors() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let (contact, partner, gone) = (node(1), node(2), node(3));
        let held_back = || -> i64 {
            db.conn()
                .query_row(
                    "SELECT COUNT(*) FROM community_anchors WHERE left_ms IS NOT NULL",
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };
        // A peer it worked with unsubscribes. Its first answer without
        // the founding record starts the rechecks: a day, 2 days and 4
        // days on. Until the last it's a peer being rechecked, and nothing
        // is held against it.
        peer(&db, &gardeners, &partner, T0);
        db.credit_partner(&gardeners, &partner, &partner, Way::ServedMe, 1_000, T0)
            .unwrap();
        let mut at = T0 + DAY_MS;
        assert_eq!(
            db.note_not_carrying(&gardeners, &partner, at).unwrap(),
            Some(Sign::First)
        );
        for (i, wait) in RECHECK_AFTER_MS.iter().enumerate() {
            assert_eq!(held_back(), 0);
            assert!(db.not_carrying(&gardeners, &partner).unwrap());
            at += wait;
            let last = i + 1 == RECHECK_AFTER_MS.len();
            assert_eq!(
                db.note_not_carrying(&gardeners, &partner, at).unwrap(),
                Some(if last { Sign::Left } else { Sign::Counted })
            );
        }
        assert_eq!(held_back(), 1);
        // Two contacts, tried when given. Each answers without the
        // founding record.
        for c in [contact, gone] {
            db.add_contact(&gardeners, &c, at).unwrap();
            assert!(db.note_try(&gardeners, &c, at).unwrap());
            assert_eq!(
                db.note_not_carrying(&gardeners, &c, at).unwrap(),
                Some(Sign::Lead)
            );
        }
        assert_eq!(held_back(), 3);
        // The node has nobody, and its turns take none of the three.
        let left = at;
        for days in [0, 1, 5, 20] {
            at = left + days * DAY_MS;
            assert_eq!(
                took(db.leads_round(&gardeners, at, 0.0).unwrap()),
                Turn::default(),
                "day {days}"
            );
        }

        // Ordinary rediscovery. A peer names the first contact: it's a
        // lead as any referral. It serves the founding record, so it's a
        // peer, and nothing is held against it any more.
        at += HOUR_MS;
        assert_eq!(
            db.add_referral(&gardeners, &contact, &node(50), at)
                .unwrap(),
            Referral::Taken
        );
        db.note_served(&gardeners, &contact, at).unwrap();
        assert_eq!(db.reachable_peers(&gardeners).unwrap(), vec![contact]);
        assert_eq!(held_back(), 2);
        // The node it worked with introduces itself: taken as any
        // introduction, and a peer again once it serves.
        assert_eq!(
            db.add_introduction(&gardeners, &partner, at).unwrap(),
            Referral::Taken
        );
        db.note_served(&gardeners, &partner, at).unwrap();
        assert_eq!(held_back(), 1);

        // The owner's action. She gives the other contact again: it's
        // tried in the next round, whatever its last answer was, and is
        // no longer held back.
        assert!(db.add_contact(&gardeners, &gone, at).unwrap());
        assert_eq!(db.potential_first(&gardeners).unwrap(), vec![gone]);
        assert_eq!(held_back(), 0);
        // This time nobody answers, 3 times. Silence holds nothing back:
        // it leaves the list of peers, and the next turn takes it again.
        for day in 0..3 {
            failed_try(&db, &gardeners, &gone, at + day * DAY_MS);
        }
        at += 3 * DAY_MS;
        let turn = took(db.leads_round(&gardeners, at, 0.0).unwrap());
        assert_eq!((turn.contacts, turn.partners), (vec![gone], vec![]));
    }

    /// The days of a pause count neither toward the 2 hours nor toward a
    /// turn's wait: the node asked nobody meanwhile.
    #[test]
    fn a_pause_doesnt_count_toward_being_short() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let alice = node(1);
        peer(&db, &gardeners, &alice, T0);
        assert_eq!(
            db.leads_round(&gardeners, T0, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        let paused = T0 + HOUR_MS;
        let (active, off) = (SubscriptionState::Active, SubscriptionState::Paused);
        db.move_subscription(&gardeners, active, off, paused)
            .unwrap();
        let resumed = paused + 10 * DAY_MS;
        db.move_subscription(&gardeners, off, active, resumed)
            .unwrap();
        // One hour of the two had passed.
        assert_eq!(
            db.leads_round(&gardeners, resumed + HOUR_MS - 1, 0.0)
                .unwrap(),
            LeadsRound::NotShort
        );
        assert!(matches!(
            db.leads_round(&gardeners, resumed + HOUR_MS, 0.0).unwrap(),
            LeadsRound::Took(_)
        ));
        // And of the 2 hours before its next turn, one has passed when
        // it's paused again for a week.
        let paused = resumed + 2 * HOUR_MS;
        db.move_subscription(&gardeners, active, off, paused)
            .unwrap();
        let resumed = paused + 7 * DAY_MS;
        db.move_subscription(&gardeners, off, active, resumed)
            .unwrap();
        assert_eq!(
            db.leads_round(&gardeners, resumed + HOUR_MS - 1, 0.0)
                .unwrap(),
            LeadsRound::Waiting
        );
        assert!(matches!(
            db.leads_round(&gardeners, resumed + HOUR_MS, 0.0).unwrap(),
            LeadsRound::Took(_)
        ));
    }

    /// The record of working partners is cleared of rows 90 days old by
    /// the rounds, whether or not the node credits anyone again.
    #[test]
    fn partners_of_90_days_ago_go_without_a_credit() {
        let (_dir, db) = open();
        let gardeners = community(1);
        let (alice, bob) = (node(1), node(2));
        db.credit_partner(&gardeners, &alice, &alice, Way::ServedMe, 1_000, T0)
            .unwrap();
        db.credit_partner(&gardeners, &bob, &bob, Way::ServedMe, 1_000, T0 + DAY_MS)
            .unwrap();
        let rows = |db: &Db| -> i64 {
            db.conn()
                .query_row("SELECT COUNT(*) FROM partners", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(db.forget_old_partners(T0 + 90 * DAY_MS).unwrap(), 0);
        assert_eq!(rows(&db), 2);
        assert_eq!(db.forget_old_partners(T0 + 90 * DAY_MS + 1).unwrap(), 1);
        assert_eq!(rows(&db), 1);
        assert_eq!(db.forget_old_partners(T0 + 91 * DAY_MS + 1).unwrap(), 1);
        assert_eq!(rows(&db), 0);
    }

    /// What's kept of an anchor is cleared by the rounds once it's 30 days
    /// old, each of its two dates by itself: on a node that has its peers
    /// and never takes an anchor, and while a community is paused.
    #[test]
    fn an_anchors_record_goes_after_30_days_though_none_is_taken_again() {
        let (_dir, db) = open();
        let rows = || -> i64 {
            db.conn()
                .query_row("SELECT COUNT(*) FROM community_anchors", [], |r| r.get(0))
                .unwrap()
        };
        // Gardeners comes from five nodes. One has left: its answer to its
        // last recheck is at T0. With the other four the node isn't short.
        let gardeners = subscribed(&db, 1);
        for n in 1..=5 {
            peer(&db, &gardeners, &node(n), T0 - 8 * DAY_MS);
        }
        for _ in RECHECK_AFTER_MS {
            db.note_not_carrying(&gardeners, &node(5), T0).unwrap();
        }
        assert_eq!(
            db.note_not_carrying(&gardeners, &node(5), T0).unwrap(),
            Some(Sign::Left)
        );
        // Birds and Frogs have one contact each, taken as an anchor at T0,
        // and silent. Then she pauses Birds, and Frogs' contact answers a
        // day later that it doesn't carry Frogs.
        let (birds, frogs) = (subscribed(&db, 2), subscribed(&db, 3));
        for (c, contact) in [(&birds, node(6)), (&frogs, node(7))] {
            db.add_contact(c, &contact, T0 - 9 * DAY_MS).unwrap();
            for day in 0..3 {
                failed_try(&db, c, &contact, T0 - 9 * DAY_MS + day * DAY_MS);
            }
            let turn = took(db.leads_round(c, T0, 0.0).unwrap());
            assert_eq!(turn.contacts, [contact]);
            failed_try(&db, c, &contact, T0);
        }
        let (active, off) = (SubscriptionState::Active, SubscriptionState::Paused);
        db.move_subscription(&birds, active, off, T0 + HOUR_MS)
            .unwrap();
        assert!(db.note_try(&frogs, &node(7), T0 + DAY_MS).unwrap());
        db.note_not_carrying(&frogs, &node(7), T0 + DAY_MS).unwrap();
        assert_eq!(rows(), 3);

        // A round of Gardeners a day. It takes nothing, and nothing goes
        // before its time.
        for day in 0..30 {
            let at = T0 + day * DAY_MS;
            assert_eq!(db.forget_old_anchors(at).unwrap(), 0, "day {day}");
            assert_eq!(
                db.leads_round(&gardeners, at, 0.0).unwrap(),
                LeadsRound::NotShort
            );
        }
        assert_eq!(db.forget_old_anchors(T0 + 30 * DAY_MS - 1).unwrap(), 0);
        assert_eq!((rows(), db.anchors_taken(&frogs).unwrap().len()), (3, 1));
        // 30 days on, Gardeners' and Birds' go. Of Frogs' the date it was
        // taken goes, and its answer stays for the day it still has.
        assert_eq!(db.forget_old_anchors(T0 + 30 * DAY_MS).unwrap(), 2);
        assert_eq!((rows(), db.anchors_taken(&frogs).unwrap().len()), (1, 0));
        assert_eq!(db.forget_old_anchors(T0 + 31 * DAY_MS - 1).unwrap(), 0);
        assert_eq!(db.forget_old_anchors(T0 + 31 * DAY_MS).unwrap(), 1);
        assert_eq!(rows(), 0);
        assert_eq!(db.leads(&gardeners, T0 + 31 * DAY_MS).unwrap().turns, 0);
    }

    /// A database from before this keeps the contacts its owner gave where
    /// the list of peers still says so: the oldest 8 a community.
    #[test]
    fn contacts_given_before_are_taken_from_the_list_of_peers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let gardeners = community(1);
        {
            let db = Db::open(&path).unwrap();
            db.activate_subscription(&gardeners, T0).unwrap();
            for n in 0..10 {
                db.add_contact(&gardeners, &node(n), T0 + n as i64).unwrap();
            }
            db.note_served(&gardeners, &node(3), T0 + 50).unwrap();
            db.add_referral(&gardeners, &node(90), &node(3), T0)
                .unwrap();
            // Back to before the migration that makes them, as that build
            // left it, and that migration run again alone: found by what
            // it makes, so those after it aren't run a second time.
            let conn = db.conn();
            conn.execute_batch(
                "DROP TABLE community_contacts; DROP TABLE community_leads;
                 DROP TABLE community_anchors;
                 ALTER TABLE community_peers DROP COLUMN joined_ms;",
            )
            .unwrap();
            let all = crate::db::MIGRATIONS;
            let made = all
                .iter()
                .position(|m| m.contains("CREATE TABLE community_contacts"))
                .expect("the migration that makes the contacts");
            conn.pragma_update(None, "user_version", made as i64)
                .unwrap();
            crate::db::run_migrations(&conn, &all[..=made], crate::db::migration_step).unwrap();
            conn.pragma_update(None, "user_version", all.len() as i64)
                .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let kept: Vec<EndpointId> = (0..8).map(node).collect();
        assert_eq!(db.contacts(&gardeners).unwrap(), kept);
        assert!(db.anchors_taken(&gardeners).unwrap().is_empty());
    }

    /// Every row of the community's tables, to see that nothing was kept.
    fn rows(db: &Db) -> Vec<(String, u64)> {
        db.community_table_rows().unwrap()
    }

    /// A node with nobody to pull from takes a node that asks it for
    /// referrals as a lead (ADR 0047, amended 2026-12-23): one
    /// at a time, as a referral nobody gave, and the asker is named nobody.
    #[test]
    fn a_node_with_no_peer_takes_an_asker_as_a_lead_one_at_a_time() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let (bob, carol) = (node(1), node(2));
        assert_eq!(
            db.add_asker(&gardeners, &bob, T0).unwrap(),
            Some(Referral::Taken)
        );
        assert_eq!(db.potential_peers(&gardeners).unwrap(), [bob]);
        // No priority: it isn't among those tried first, and its first try
        // isn't one of the 8 kept for introductions and contacts.
        assert!(db.potential_first(&gardeners).unwrap().is_empty());
        assert_eq!(db.potential_due(&gardeners, T0).unwrap(), [bob]);
        // The answer it gets is the empty one: a lead is named nobody.
        assert!(db.referrals_for(&gardeners, &bob, T0).unwrap().is_empty());
        // While it waits for its try the node isn't short: Carol's ask,
        // and Bob's own again, change nothing.
        let before = rows(&db);
        for asker in [carol, bob] {
            assert_eq!(db.add_asker(&gardeners, &asker, T0 + 1).unwrap(), None);
        }
        assert_eq!(rows(&db), before);
        // Bob's try fails: short again, and Carol's next ask is taken.
        assert_eq!(failed_try(&db, &gardeners, &bob, T0 + 2), None);
        assert_eq!(
            db.add_asker(&gardeners, &bob, T0 + 3).unwrap(),
            Some(Referral::Known)
        );
        assert_eq!(
            db.add_asker(&gardeners, &carol, T0 + 3).unwrap(),
            Some(Referral::Taken)
        );
        // Carol serves the founding record: a peer, as any lead that does.
        assert!(db.note_try(&gardeners, &carol, T0 + 4).unwrap());
        db.note_served(&gardeners, &carol, T0 + 4).unwrap();
        assert_eq!(db.reachable_peers(&gardeners).unwrap(), [carol]);
    }

    /// With 1 to 3 usable peers a node takes an asker once it has had too
    /// few for 2 hours, and not before. With 4 it never does, and keeps
    /// nothing of who asked.
    #[test]
    fn an_asker_is_taken_after_2_hours_with_a_few_peers_and_never_with_4() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        peer(&db, &gardeners, &node(1), T0);
        assert_eq!(
            db.leads_round(&gardeners, T0, 0.0).unwrap(),
            LeadsRound::NotShort
        );
        let asker = node(50);
        let before = rows(&db);
        for at in [T0, T0 + HOUR_MS, T0 + SHORT_AFTER_MS - 1] {
            assert_eq!(db.add_asker(&gardeners, &asker, at).unwrap(), None);
        }
        assert_eq!(rows(&db), before);
        assert_eq!(
            db.add_asker(&gardeners, &asker, T0 + SHORT_AFTER_MS)
                .unwrap(),
            Some(Referral::Taken)
        );

        // Four usable peers, for 30 days of asks from 1,000 nodes: nothing
        // is taken and no table changes.
        let birds = subscribed(&db, 2);
        for n in 1..=ENOUGH_PEERS as u32 {
            peer(&db, &birds, &node(n), T0);
        }
        db.leads_round(&birds, T0, 0.0).unwrap();
        let before = rows(&db);
        for n in 0..1_000u32 {
            let at = T0 + n as i64 * 43 * 60 * 1000;
            assert_eq!(db.add_asker(&birds, &node(1_000 + n), at).unwrap(), None);
        }
        assert_eq!(rows(&db), before);
        assert!(db.potential_peers(&birds).unwrap().is_empty());
    }

    /// Askers and introductions are counted together: 8 strangers a
    /// community a UTC day, however they came. A ninth is turned away, and
    /// the next day one is taken again.
    #[test]
    fn askers_count_in_the_days_8_with_introductions() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        // Five introduce themselves, and their tries fail.
        for n in 1..=5 {
            assert_eq!(
                db.add_introduction(&gardeners, &node(n), T0).unwrap(),
                Referral::Taken
            );
        }
        fail_fresh(&db, &gardeners, T0);
        // Three askers, each taken once the one before was tried.
        for n in 6..=8 {
            assert_eq!(
                db.add_asker(&gardeners, &node(n), T0 + n as i64).unwrap(),
                Some(Referral::Taken)
            );
            failed_try(&db, &gardeners, &node(n), T0 + n as i64);
        }
        // The day's 8 are taken: a ninth stranger isn't, by either way.
        let before = rows(&db);
        assert_eq!(
            db.add_asker(&gardeners, &node(9), T0 + 100).unwrap(),
            Some(Referral::TooMany)
        );
        assert_eq!(
            db.add_introduction(&gardeners, &node(9), T0 + 100).unwrap(),
            Referral::TooMany
        );
        assert_eq!(rows(&db), before);
        // The next UTC day, one is taken again.
        let tomorrow = (day_of(T0) + 1) * DAY_MS;
        assert_eq!(
            db.add_asker(&gardeners, &node(9), tomorrow).unwrap(),
            Some(Referral::Taken)
        );
    }

    /// Who isn't taken, though the node is short: one shut out for 30 days
    /// after its tries, one that answered today without the founding
    /// record, and anyone when the places for leads are full. An asker
    /// takes nobody's place. Nor is one taken for a subscription that is
    /// paused or has ended.
    #[test]
    fn an_asker_shut_out_or_with_no_place_free_isnt_taken() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        // Mallory's node never answers: 3 tries, a day apart, and it's
        // shut out for 30 days, as any lead.
        let mallory = node(1);
        assert_eq!(
            db.add_asker(&gardeners, &mallory, T0).unwrap(),
            Some(Referral::Taken)
        );
        for day in 0..3 {
            failed_try(&db, &gardeners, &mallory, T0 + day * DAY_MS);
        }
        let later = T0 + 3 * DAY_MS;
        assert_eq!(
            db.add_asker(&gardeners, &mallory, later).unwrap(),
            Some(Referral::Excluded)
        );
        assert_eq!(
            db.add_asker(&gardeners, &mallory, T0 + 2 * DAY_MS + EXCLUDED_FOR_MS)
                .unwrap(),
            Some(Referral::Taken)
        );

        // One that answered a try without the founding record isn't taken
        // again that UTC day.
        let birds = subscribed(&db, 2);
        let left = node(2);
        assert_eq!(
            db.add_asker(&birds, &left, T0).unwrap(),
            Some(Referral::Taken)
        );
        assert!(db.note_try(&birds, &left, T0).unwrap());
        assert_eq!(
            db.note_not_carrying(&birds, &left, T0).unwrap(),
            Some(Sign::Lead)
        );
        assert_eq!(
            db.add_asker(&birds, &left, T0 + HOUR_MS).unwrap(),
            Some(Referral::Excluded)
        );

        // The 32 places are full of leads that were tried and wait for
        // their next try: the node is short, and an asker is turned away.
        let fish = subscribed(&db, 3);
        for n in 0..MAX_POTENTIAL as u32 {
            let lead = node(100 + n);
            let referrer = SecretKey::generate().public();
            assert_eq!(
                db.add_referral(&fish, &lead, &referrer, T0).unwrap(),
                Referral::Taken
            );
            failed_try(&db, &fish, &lead, T0);
        }
        let before = rows(&db);
        assert_eq!(
            db.add_asker(&fish, &node(3), T0 + 1).unwrap(),
            Some(Referral::Full)
        );
        assert_eq!(rows(&db), before);

        // Paused: the node asks nobody, and takes nobody.
        let frogs = subscribed(&db, 4);
        let (active, off) = (SubscriptionState::Active, SubscriptionState::Paused);
        db.move_subscription(&frogs, active, off, T0).unwrap();
        assert_eq!(db.add_asker(&frogs, &node(4), T0 + 1).unwrap(), None);
        // And none without a subscription.
        assert_eq!(db.add_asker(&community(9), &node(4), T0).unwrap(), None);
    }

    /// Being asked, taking the asker and trying it credit nothing: no
    /// partner is noted and no day of work. The asker is on no list of
    /// anchors either: it's a lead and nothing else.
    #[test]
    fn taking_an_asker_credits_nothing() {
        let (_dir, db) = open();
        let gardeners = subscribed(&db, 1);
        let bob = node(1);
        assert_eq!(
            db.add_asker(&gardeners, &bob, T0).unwrap(),
            Some(Referral::Taken)
        );
        assert!(db.note_try(&gardeners, &bob, T0).unwrap());
        db.note_served(&gardeners, &bob, T0).unwrap();
        assert!(db.partners(&gardeners, T0).unwrap().is_empty());
        assert!(db.anchors_taken(&gardeners).unwrap().is_empty());
        let credited: u64 = rows(&db)
            .into_iter()
            .filter(|(table, _)| table.starts_with("community_work"))
            .map(|(_, n)| n)
            .sum();
        assert_eq!(credited, 0);
    }
}
