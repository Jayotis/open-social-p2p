//! Who counts this node, and what it does when too few do (ADR 0047,
//! amended 2026-12-21, part 2, with corrections B, E, F and G of
//! 2026-12-22; approved as a design, built for its measured comparison and
//! not in force until that supports it).
//!
//! A node's own list says whom it can pull from. It says nothing of who
//! pulls from it, and what Kim publishes travels only when another node
//! pulls from hers. A node can have its 64 peers and be on nobody's list:
//! overlooked. It receives everything and is heard by nobody.
//!
//! **Who counts her.** Kim's node can tell for many of its peers without a
//! new message. Each peer is in one of three states. The latest clear sign
//! decides, and holds for 3 days.
//! - *Counts her:* Bob's node did something it does only with a peer it
//!   pulls from. It named someone when she asked for referrals, asked her
//!   for referrals, announced a file to her, asked her about a new post's
//!   file, or introduced itself to her. Names aren't read so for 4 days
//!   after her own pause: a peer that noted her as not carrying the
//!   community still names others to her, and pulls from her only at its
//!   next recheck.
//! - *Doesn't count her, confirmed:* he took her introduction or put it
//!   off, which he does only for a node that isn't on his list. Or he
//!   gave two empty answers in a row to her asks for referrals, at least
//!   4 hours apart, and hasn't introduced himself to her in the last 3
//!   days. Or her subscription came back from a pause, and no sign has
//!   come from him since (correction G).
//! - *Uncertain:* everything else. One empty answer, "known", a failed or
//!   busy ask, silence, a sign older than 3 days.
//!
//! A peer that isn't carrying the community is left out on both sides, and
//! what it said before goes with its first sign (correction F).
//!
//! **Overlooked.** Judged only on enough clear signs: from half of her
//! peers, at least 3, and 8 are always enough. With 3 peers or fewer this
//! does nothing, and the rule for a node short of peers applies as before.
//! She is overlooked while fewer than 8 count her and also fewer than a
//! quarter of those with a clear sign, rounded up and at least 2.
//!
//! **What she does about it.** Her node introduces itself to up to 4 peers
//! confirmed not to count it, at random, not those of the last time if
//! there are others. The first time one of her owner's contacts is among
//! them, if any isn't known to count her (correction B). After a resume
//! only a peer that has served the founding record since is told, so
//! nothing goes to one that left during the pause. Then it waits 1
//! hour, 2, 4, 8, and 12 hours each time after, each varied by a fifth. At
//! most 12 a community a UTC day and 64 on the node. It stops once it's no
//! longer overlooked, and the waits start from 1 hour again only after a
//! whole day of not being.
//!
//! **What Bob does with one.** He takes 8 introductions a community a day,
//! as before. The last 4 are only for nodes that had no place on his list
//! in the last 7 days, so a few nodes that keep coming back can't use up
//! the way in. He remembers whom he let go for those 7 days, 256 a
//! community at most.
//!
//! All of it is in the database (correction E): a restart forgets none of
//! it. Nothing here makes a peer reachable, a partner or anything toward
//! standing, and no message is new: an introduction is the one a node
//! short of peers already sends.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::community::CommunityId;
use rusqlite::{OptionalExtension, Transaction, params};

use super::{
    Db,
    community_peers::{MAX_INTRODUCED_A_DAY, subscribed},
    day_of,
};
use crate::db::carriers::DAY_MS;

const HOUR_MS: i64 = 60 * 60 * 1000;
/// How long a clear sign holds.
pub(crate) const SIGN_FOR_MS: i64 = 3 * DAY_MS;
/// Least time between two empty answers that together confirm a peer
/// doesn't count this node.
pub(crate) const EMPTY_APART_MS: i64 = 4 * HOUR_MS;
/// How long after its own subscription came back from a pause a node
/// reads no sign in the names a peer gives it. A peer that noted it as not
/// carrying the community still answers its asks with names, as it answers
/// any peer, and pulls from it again only at its next recheck: 4 days off
/// at most (`RECHECK_AFTER_MS`).
pub(crate) const NAMES_AFTER_RESUME_MS: i64 = 4 * DAY_MS;
/// Peers that count a node, at which it's never overlooked. Also the clear
/// signs that are always enough to judge on.
pub(crate) const WELL_COUNTED: usize = 8;
/// Clear signs to judge on, at least.
pub(crate) const FEWEST_SIGNS: usize = 3;
/// Peers below which this does nothing.
pub(crate) const FEWEST_PEERS: usize = 4;
/// Peers a node introduces itself to in one turn, at most.
pub(crate) const TOLD_A_TURN: usize = 4;
/// The wait after each turn: the last holds from then on.
pub(crate) const WAITS_MS: [i64; 5] =
    [HOUR_MS, 2 * HOUR_MS, 4 * HOUR_MS, 8 * HOUR_MS, 12 * HOUR_MS];
/// Introductions for being overlooked, in one community a UTC day and on
/// the node.
pub(crate) const MOST_A_DAY: i64 = 12;
pub(crate) const MOST_A_DAY_ON_NODE: i64 = 64;
/// How long a node goes without being overlooked before its waits start
/// from the first again.
pub(crate) const START_OVER_AFTER_MS: i64 = DAY_MS;
/// How long a node that was let go from a list is remembered, and how
/// many a community.
pub(crate) const LET_GO_FOR_MS: i64 = 7 * DAY_MS;
pub(crate) const LET_GO_KEPT: i64 = 256;
/// Of a day's 8 introductions, the last ones kept for nodes that had no
/// place on the list in `LET_GO_FOR_MS`.
pub(crate) const KEPT_FOR_NEW: i64 = 4;

/// What a node makes of its peers' signs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Judged {
    /// Too few peers, or too few clear signs: nothing is done.
    TooFewSigns,
    Overlooked,
    Counted,
}

/// Whether a node with `peers` peers that carry the community is
/// overlooked, when `counts` of them count it and `not` are confirmed not
/// to. The rest are uncertain, and count neither way.
pub(crate) fn judge(peers: usize, counts: usize, not: usize) -> Judged {
    if peers < FEWEST_PEERS {
        return Judged::TooFewSigns;
    }
    let clear = counts + not;
    let needed = peers.div_ceil(2).clamp(FEWEST_SIGNS, WELL_COUNTED);
    if clear < needed {
        return Judged::TooFewSigns;
    }
    if counts < WELL_COUNTED && counts < clear.div_ceil(4).max(2) {
        Judged::Overlooked
    } else {
        Judged::Counted
    }
}

/// How a node's peers stand to it, for `Node::community_counted_by`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountedBy {
    /// Peers that carry the community.
    pub peers: usize,
    /// Of them, those that count this node, those confirmed not to, and
    /// those it can't tell of.
    pub counts: usize,
    pub not: usize,
    pub uncertain: usize,
    /// Whether there were signs enough to judge on, and it's overlooked.
    pub judged: bool,
    pub overlooked: bool,
}

/// A community's row of `community_overlooked`: the turns taken, when the
/// next is due, since when the node is well counted, the UTC day and its
/// count of introductions, and when the last turn was.
type State = (i64, Option<i64>, Option<i64>, i64, i64, Option<i64>);

/// What a round's look at who counts the node came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Turn {
    /// The setting is off, or the subscription isn't active.
    Off,
    NotJudged,
    Counted,
    /// Overlooked, and the wait since the last turn isn't over.
    Waiting,
    /// Overlooked, and the day's 12, or the node's 64, are sent.
    DaySpent,
    /// Overlooked, and a turn is due: the peers to introduce itself to, in
    /// the order to try them, and how many introductions may be sent.
    Tell {
        peers: Vec<EndpointId>,
        room: usize,
    },
}

impl Db {
    /// Sets `SimSettings::reintroduce`, once, as the node starts.
    pub(crate) fn set_reintroduce(&self, on: bool) {
        self.reintroduce
            .store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether an overlooked node introduces itself again
    /// (`SimSettings::reintroduce`).
    pub(crate) fn reintroduce(&self) -> bool {
        self.reintroduce.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// `peer` did something it does only with a peer it pulls from: it
    /// counts this node, as of `now`. Nothing unless it's one of
    /// `community`'s peers.
    pub(crate) fn sign_counts(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<()> {
        if !self.reintroduce() {
            return Ok(());
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        counts(&tx, &community.to_string(), &peer.to_string(), now)?;
        tx.commit()?;
        Ok(())
    }

    /// `peer` introduced itself to this node at `now`: it counts it, and
    /// an empty answer from it in the next 3 days confirms nothing. A node
    /// with nobody else on its list has nobody to name.
    pub(crate) fn sign_introduced(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<()> {
        if !self.reintroduce() {
            return Ok(());
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        if counts(&tx, &c, &p, now)? {
            tx.execute(
                "UPDATE community_counted SET introduced_ms = ?3
                 WHERE community = ?1 AND peer = ?2",
                params![c, p, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// `peer` took this node's introduction or put it off, at `now`: it
    /// does that only for a node that isn't on its list. An answer of
    /// "known" is no sign and isn't noted here.
    pub(crate) fn sign_not_listed(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<()> {
        if !self.reintroduce() {
            return Ok(());
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        if is_peer(&tx, &c, &p)? {
            tx.execute(
                "INSERT INTO community_counted (community, peer, counts, sign_ms)
                 VALUES (?1, ?2, 0, ?3)
                 ON CONFLICT (community, peer) DO UPDATE SET counts = 0,
                     sign_ms = excluded.sign_ms",
                params![c, p, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// `peer` answered this node's ask for referrals at `now`, with names
    /// if `named`. Names are a sign that it counts this node, but in the 4
    /// days after this node's own subscription came back from a pause
    /// (`NAMES_AFTER_RESUME_MS`). An empty answer is one only with another
    /// before it, at least 4 hours
    /// earlier and nothing but empty answers between, from a peer that
    /// hasn't introduced itself in the last 3 days.
    pub(crate) fn sign_referrals(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        named: bool,
        now: i64,
    ) -> Result<()> {
        if !self.reintroduce() {
            return Ok(());
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        if named {
            let resumed: Option<i64> = tx
                .query_row(
                    "SELECT resumed_ms FROM community_subscriptions WHERE community = ?1",
                    params![c],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            if resumed.is_none_or(|at| now - at >= NAMES_AFTER_RESUME_MS) {
                counts(&tx, &c, &p, now)?;
                tx.commit()?;
            }
            return Ok(());
        }
        if !is_peer(&tx, &c, &p)? {
            return Ok(());
        }
        let row: Option<(Option<i64>, Option<i64>)> = tx
            .query_row(
                "SELECT empty_ms, introduced_ms FROM community_counted
                 WHERE community = ?1 AND peer = ?2",
                params![c, p],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (first_empty, introduced) = row.unwrap_or((None, None));
        if introduced.is_some_and(|at| at > now - SIGN_FOR_MS) {
            // And the run of empty answers starts after those 3 days.
            tx.execute(
                "UPDATE community_counted SET empty_ms = NULL
                 WHERE community = ?1 AND peer = ?2",
                params![c, p],
            )?;
        } else if first_empty.is_some_and(|at| now - at >= EMPTY_APART_MS) {
            tx.execute(
                "UPDATE community_counted SET counts = 0, sign_ms = ?3
                 WHERE community = ?1 AND peer = ?2",
                params![c, p, now],
            )?;
        } else if first_empty.is_none() {
            tx.execute(
                "INSERT INTO community_counted (community, peer, empty_ms) VALUES (?1, ?2, ?3)
                 ON CONFLICT (community, peer) DO UPDATE SET empty_ms = excluded.empty_ms",
                params![c, p, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Whether this node is judged on signs in `community`: the rule is
    /// on, and it has the 4 peers that takes. With fewer the rule for a
    /// node short of peers applies, and for one back from a pause.
    pub(crate) fn judged_by_signs(&self, community: &CommunityId) -> Result<bool> {
        if !self.reintroduce() {
            return Ok(false);
        }
        let peers: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM community_peers
             WHERE community = ?1 AND kind = 'reachable' AND recheck_ms IS NULL",
            params![community.to_string()],
            |r| r.get(0),
        )?;
        Ok(peers as usize >= FEWEST_PEERS)
    }

    /// How `community`'s peers stand to this node at `now`.
    pub(crate) fn counted(&self, community: &CommunityId, now: i64) -> Result<CountedBy> {
        counted(&self.conn(), &community.to_string(), now)
    }

    /// One round's look at who counts this node in `community`, at `now`:
    /// if it's overlooked and a turn is due, whom to introduce itself to.
    /// `salt` orders the peers for this turn. Nothing is counted as sent
    /// until `overlooked_told`.
    pub(crate) fn overlooked_turn(
        &self,
        community: &CommunityId,
        now: i64,
        salt: u64,
    ) -> Result<Turn> {
        if !self.reintroduce() {
            return Ok(Turn::Off);
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        if !subscribed(&tx, &c, true)? {
            return Ok(Turn::Off);
        }
        // What is kept of a node that is no peer any more goes.
        tx.execute(
            "DELETE FROM community_counted WHERE community = ?1 AND peer NOT IN (
                 SELECT peer FROM community_peers WHERE community = ?1)",
            params![c],
        )?;
        let of = counted(&tx, &c, now)?;
        let state: Option<State> = tx
            .query_row(
                "SELECT turns, next_ms, well_since_ms, day, day_sent, last_ms
                 FROM community_overlooked WHERE community = ?1",
                params![c],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .optional()?;
        let (turns, next, well_since, day, day_sent, last) =
            state.unwrap_or((0, None, None, 0, 0, None));
        if !of.overlooked {
            // The waits start over only after a whole day of this.
            let since = well_since.unwrap_or(now);
            let turns = if now - since >= START_OVER_AFTER_MS {
                0
            } else {
                turns
            };
            if state.is_some() {
                tx.execute(
                    "UPDATE community_overlooked SET well_since_ms = ?2, turns = ?3
                     WHERE community = ?1",
                    params![c, since, turns],
                )?;
            }
            tx.commit()?;
            return Ok(if of.judged {
                Turn::Counted
            } else {
                Turn::NotJudged
            });
        }
        let today = day_of(now);
        let day_sent = if day == today { day_sent } else { 0 };
        tx.execute(
            "INSERT INTO community_overlooked (community, turns, day, day_sent)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (community) DO UPDATE SET well_since_ms = NULL, day = excluded.day,
                 day_sent = excluded.day_sent",
            params![c, turns, today, day_sent],
        )?;
        tx.commit()?;
        if next.is_some_and(|at| at > now) {
            return Ok(Turn::Waiting);
        }
        let on_node: i64 = conn.query_row(
            "SELECT COALESCE(SUM(day_sent), 0) FROM community_overlooked WHERE day = ?1",
            params![today],
            |r| r.get(0),
        )?;
        let room = (MOST_A_DAY - day_sent)
            .min(MOST_A_DAY_ON_NODE - on_node)
            .min(TOLD_A_TURN as i64);
        if room <= 0 {
            return Ok(Turn::DaySpent);
        }

        // Peers confirmed not to count it, in this turn's order: not those
        // of the last turn if there are others. After a resume, only a
        // peer that has served the founding record since: one that left
        // during the pause is found by that check, and is sent nothing
        // (amended 2026-12-22, part 2, item 8, rule b).
        let mut stmt = conn.prepare_cached(
            "SELECT p.peer, s.told_ms FROM community_peers p
             JOIN community_counted s ON s.community = p.community AND s.peer = p.peer
             WHERE p.community = ?1 AND p.kind = 'reachable' AND p.recheck_ms IS NULL
               AND s.counts = 0 AND s.sign_ms > ?2
               AND (s.acknowledged_ms IS NULL OR s.acknowledged_ms <= ?3)
               AND NOT EXISTS (
                   SELECT 1 FROM community_subscriptions b
                   WHERE b.community = p.community AND b.resumed_ms IS NOT NULL
                     AND (p.served_ms IS NULL OR p.served_ms < b.resumed_ms))",
        )?;
        let confirmed: Vec<(String, Option<i64>)> = stmt
            .query_map(params![c, now - SIGN_FOR_MS, now - DAY_MS], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        let told_last = |at: &Option<i64>| last.is_some() && *at == last;
        let others = confirmed.iter().any(|(_, at)| !told_last(at));
        let mut order: Vec<(u64, String)> = confirmed
            .into_iter()
            .filter(|(_, at)| !others || !told_last(at))
            .map(|(peer, _)| (rank(salt, &peer), peer))
            .collect();
        order.sort_unstable();
        let mut peers: Vec<String> = order.into_iter().map(|(_, peer)| peer).collect();
        // The first time, one of the owner's contacts goes first, if any
        // isn't known to count this node: on its list of peers or not, but
        // not one seen not to carry the community.
        if turns == 0 {
            let contact: Option<String> = conn
                .query_row(
                    "SELECT k.peer FROM community_contacts k
                     WHERE k.community = ?1
                       AND NOT EXISTS (
                           SELECT 1 FROM community_counted s
                           WHERE s.community = k.community AND s.peer = k.peer
                             AND ((s.counts = 1 AND s.sign_ms > ?2)
                                  OR s.acknowledged_ms > ?3))
                       AND NOT EXISTS (
                           SELECT 1 FROM community_peers p
                           WHERE p.community = k.community AND p.peer = k.peer
                             AND p.recheck_ms IS NOT NULL)
                       AND NOT EXISTS (
                           SELECT 1 FROM community_anchors a
                           WHERE a.community = k.community AND a.peer = k.peer
                             AND a.left_ms IS NOT NULL)
                       AND NOT EXISTS (
                           SELECT 1 FROM community_peers p
                           JOIN community_subscriptions b ON b.community = p.community
                           WHERE p.community = k.community AND p.peer = k.peer
                             AND p.kind = 'reachable' AND b.resumed_ms IS NOT NULL
                             AND (p.served_ms IS NULL OR p.served_ms < b.resumed_ms))
                     ORDER BY k.added_ms, k.rowid LIMIT 1",
                    params![c, now - SIGN_FOR_MS, now - DAY_MS],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(contact) = contact {
                peers.retain(|p| *p != contact);
                peers.insert(0, contact);
            }
        }
        let peers = peers
            .into_iter()
            .map(|p| Ok(p.parse()?))
            .collect::<Result<Vec<EndpointId>>>()?;
        Ok(Turn::Tell {
            peers,
            room: room as usize,
        })
    }

    /// A turn was taken at `now`: this node introduced itself to `told`
    /// for being overlooked in `community`. The next is due after this
    /// turn's wait, varied by `vary`, a part of it between -0.2 and 0.2. A
    /// turn that found nobody to tell counts too: the node waits as long
    /// before it looks again.
    pub(crate) fn overlooked_told(
        &self,
        community: &CommunityId,
        told: &[EndpointId],
        now: i64,
        vary: f64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let turns: i64 = tx
            .query_row(
                "SELECT turns FROM community_overlooked WHERE community = ?1",
                params![c],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let wait = WAITS_MS[(turns as usize).min(WAITS_MS.len() - 1)];
        let next = now + (wait as f64 * (1.0 + vary)) as i64;
        tx.execute(
            "INSERT INTO community_overlooked (community, turns, next_ms, day, day_sent, last_ms)
             VALUES (?1, 1, ?2, ?3, ?4, ?5)
             ON CONFLICT (community) DO UPDATE SET turns = turns + 1, next_ms = excluded.next_ms,
                 day_sent = day_sent + excluded.day_sent, last_ms = excluded.last_ms",
            params![c, next, day_of(now), told.len() as i64, now],
        )?;
        for peer in told {
            tx.execute(
                "INSERT INTO community_counted (community, peer, told_ms) VALUES (?1, ?2, ?3)
                 ON CONFLICT (community, peer) DO UPDATE SET told_ms = excluded.told_ms",
                params![c, peer.to_string(), now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// `peer` took this node's introduction for being overlooked at `now`,
    /// or knew it already: it isn't told again for a day, as with any
    /// introduction. Kept here so that a restart doesn't forget it
    /// (correction E).
    pub(crate) fn overlooked_acknowledged(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO community_counted (community, peer, acknowledged_ms)
             VALUES (?1, ?2, ?3)
             ON CONFLICT (community, peer) DO UPDATE SET
                 acknowledged_ms = excluded.acknowledged_ms",
            params![community.to_string(), peer.to_string(), now],
        )?;
        Ok(())
    }

    /// Takes `peer` off `community`'s list at `now`, as a full list lets a
    /// peer go. For tests: a small world's lists never fill.
    #[cfg(any(test, feature = "sim"))]
    pub(crate) fn let_peer_go(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        let gone = tx.execute(
            "DELETE FROM community_peers
             WHERE community = ?1 AND peer = ?2 AND kind = 'reachable'",
            params![c, p],
        )? > 0;
        if gone {
            let_go(&tx, &c, &p, now)?;
        }
        tx.commit()?;
        Ok(gone)
    }

    /// The nodes `community` let go from its list in the last 7 days, at
    /// `now`. For tests.
    #[cfg(test)]
    pub(crate) fn let_go(&self, community: &CommunityId, now: i64) -> Result<Vec<EndpointId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT peer FROM community_let_go WHERE community = ?1 AND at_ms > ?2
             ORDER BY at_ms, peer",
        )?;
        let rows = stmt
            .query_map(params![community.to_string(), now - LET_GO_FOR_MS], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|p| Ok(p.parse()?)).collect()
    }
}

/// Where `peer` falls in a turn's order.
fn rank(salt: u64, peer: &str) -> u64 {
    let mut h = blake3::Hasher::new();
    h.update(b"osp-overlooked-v0");
    h.update(&salt.to_be_bytes());
    h.update(peer.as_bytes());
    let mut first = [0; 8];
    first.copy_from_slice(&h.finalize().as_bytes()[..8]);
    u64::from_be_bytes(first)
}

/// Whether `peer` is one of `community`'s peers, of either kind.
fn is_peer(conn: &rusqlite::Connection, community: &str, peer: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_peers WHERE community = ?1 AND peer = ?2",
            params![community, peer],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Notes that `peer` counts this node as of `now`, which ends a run of
/// empty answers. False, and nothing noted, if it isn't a peer.
fn counts(tx: &Transaction, community: &str, peer: &str, now: i64) -> Result<bool> {
    if !is_peer(tx, community, peer)? {
        return Ok(false);
    }
    tx.execute(
        "INSERT INTO community_counted (community, peer, counts, sign_ms) VALUES (?1, ?2, 1, ?3)
         ON CONFLICT (community, peer) DO UPDATE SET counts = 1, sign_ms = excluded.sign_ms,
             empty_ms = NULL",
        params![community, peer, now],
    )?;
    Ok(true)
}

/// How `community`'s peers that carry it stand to this node at `now`.
fn counted(conn: &rusqlite::Connection, community: &str, now: i64) -> Result<CountedBy> {
    let (peers, counts, not): (i64, i64, i64) = conn.query_row(
        "SELECT COUNT(*),
                COALESCE(SUM(s.counts = 1 AND s.sign_ms > ?2), 0),
                COALESCE(SUM(s.counts = 0 AND s.sign_ms > ?2), 0)
         FROM community_peers p
         LEFT JOIN community_counted s ON s.community = p.community AND s.peer = p.peer
         WHERE p.community = ?1 AND p.kind = 'reachable' AND p.recheck_ms IS NULL",
        params![community, now - SIGN_FOR_MS],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let (peers, counts, not) = (peers as usize, counts as usize, not as usize);
    let judged = judge(peers, counts, not);
    Ok(CountedBy {
        peers,
        counts,
        not,
        uncertain: peers - counts - not,
        judged: judged != Judged::TooFewSigns,
        overlooked: judged == Judged::Overlooked,
    })
}

/// `peer` isn't carrying `community`, by its first sign: what it said of
/// this node goes, a "put off" among it. It puts every introduction off
/// while it's paused or has left, which says nothing of its list
/// (correction F). While it isn't carrying it's left out of the count.
pub(super) fn not_carrying(tx: &Transaction, community: &str, peer: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM community_counted WHERE community = ?1 AND peer = ?2",
        params![community, peer],
    )?;
    Ok(())
}

/// `community`'s subscription is back from a pause at `now`: every peer is
/// taken as not counting this node until a newer sign says otherwise, and
/// a turn is due at once, with the waits from the first (correction G).
/// While it was paused its peers noted that it wasn't carrying the
/// community, and what it held of them from before says nothing of now.
pub(super) fn back_from_pause(tx: &Transaction, community: &str, now: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM community_counted WHERE community = ?1",
        params![community],
    )?;
    tx.execute(
        "INSERT INTO community_counted (community, peer, counts, sign_ms)
         SELECT community, peer, 0, ?2 FROM community_peers
         WHERE community = ?1 AND kind = 'reachable'",
        params![community, now],
    )?;
    tx.execute(
        "UPDATE community_overlooked SET turns = 0, next_ms = NULL, well_since_ms = NULL,
             last_ms = NULL
         WHERE community = ?1",
        params![community],
    )?;
    Ok(())
}

/// `peer` leaves `community`'s list of reachable peers at `now`, for
/// another or for having served nothing: remembered for 7 days, the 256
/// latest. An introduction from it in those days isn't one of the day's
/// last 4.
pub(super) fn let_go(tx: &Transaction, community: &str, peer: &str, now: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO community_let_go (community, peer, at_ms) VALUES (?1, ?2, ?3)
         ON CONFLICT (community, peer) DO UPDATE SET at_ms = excluded.at_ms",
        params![community, peer, now],
    )?;
    tx.execute(
        "DELETE FROM community_let_go WHERE community = ?1 AND (at_ms <= ?2 OR rowid NOT IN (
             SELECT rowid FROM community_let_go WHERE community = ?1
             ORDER BY at_ms DESC, rowid DESC LIMIT ?3))",
        params![community, now - LET_GO_FOR_MS, LET_GO_KEPT],
    )?;
    Ok(())
}

/// Whether an introduction from `peer` at `now` is held back: `taken` of
/// `community`'s 8 for the day are taken, the last 4 are for nodes that
/// had no place on its list in the last 7 days, and this one had.
pub(super) fn held_back(
    conn: &rusqlite::Connection,
    community: &str,
    peer: &str,
    taken: i64,
    now: i64,
) -> Result<bool> {
    if taken < MAX_INTRODUCED_A_DAY - KEPT_FOR_NEW {
        return Ok(false);
    }
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_let_go
             WHERE community = ?1 AND peer = ?2 AND at_ms > ?3",
            params![community, peer, now - LET_GO_FOR_MS],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;
    use osp_proto::rpc::SubscriptionState;
    use tempfile::TempDir;

    use super::*;
    use crate::db::community_peers::{Referral, Sign};

    /// The start of a UTC day: 2027-01-16.
    const T0: i64 = 20_834 * DAY_MS;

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

    fn subscribed(db: &Db, n: u8) -> CommunityId {
        let c = CommunityId::from_bytes([n; 32]);
        db.activate_subscription(&c, T0).unwrap();
        c
    }

    /// Kim's peers in `c`, nodes 100 up: the first is the contact her
    /// owner gave, and the rest came by referrals.
    fn peers(db: &Db, c: &CommunityId, n: u32, now: i64) -> Vec<EndpointId> {
        let all: Vec<EndpointId> = (100..100 + n).map(node).collect();
        db.add_contact(c, &all[0], now).unwrap();
        db.note_served(c, &all[0], now).unwrap();
        for (i, peer) in all.iter().enumerate().skip(1) {
            let from = &all[(i - 1) / 8];
            assert_eq!(
                db.add_referral(c, peer, from, now).unwrap(),
                Referral::Taken
            );
            db.note_served(c, peer, now).unwrap();
        }
        all
    }

    /// The state `peer` is in at `now`.
    fn state(db: &Db, c: &CommunityId, peer: &EndpointId, now: i64) -> &'static str {
        let row: Option<(Option<i64>, Option<i64>)> = db
            .conn()
            .query_row(
                "SELECT counts, sign_ms FROM community_counted WHERE community = ?1 AND peer = ?2",
                params![c.to_string(), peer.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .unwrap();
        match row {
            Some((Some(1), Some(at))) if at > now - SIGN_FOR_MS => "counts",
            Some((Some(0), Some(at))) if at > now - SIGN_FOR_MS => "not",
            _ => "uncertain",
        }
    }

    /// Each sign and the state it leaves a peer in. Five things Bob does
    /// only with a peer he pulls from say he counts Kim. Taking her
    /// introduction, putting it off, or two empty answers 4 hours apart
    /// say he doesn't. One empty answer, two close together, "known", a
    /// failed ask and silence leave him uncertain. The latest clear sign
    /// decides, for 3 days.
    #[test]
    fn each_sign_puts_a_peer_in_its_state() {
        let (_dir, db) = open();
        let c = subscribed(&db, 1);
        let p = peers(&db, &c, 8, T0);
        let now = T0 + HOUR_MS;
        assert!((0..8).all(|i| state(&db, &c, &p[i], now) == "uncertain"));

        // He named someone, asked her, announced or asked about a file,
        // or introduced himself.
        db.sign_referrals(&c, &p[0], true, now).unwrap();
        db.sign_counts(&c, &p[1], now).unwrap();
        db.sign_introduced(&c, &p[2], now).unwrap();
        // He took her introduction, or put it off.
        db.sign_not_listed(&c, &p[3], now).unwrap();
        // Empty answers: one, then another 3 hours on, then one 4 hours
        // after the first.
        db.sign_referrals(&c, &p[4], false, now).unwrap();
        assert_eq!(state(&db, &c, &p[4], now), "uncertain");
        db.sign_referrals(&c, &p[4], false, now + 3 * HOUR_MS)
            .unwrap();
        assert_eq!(state(&db, &c, &p[4], now + 3 * HOUR_MS), "uncertain");
        db.sign_referrals(&c, &p[4], false, now + 4 * HOUR_MS)
            .unwrap();
        // p[5] answered empty, then with a name, then empty again: the run
        // was broken, and starts over.
        db.sign_referrals(&c, &p[5], false, now).unwrap();
        db.sign_referrals(&c, &p[5], true, now + HOUR_MS).unwrap();
        db.sign_referrals(&c, &p[5], false, now + 5 * HOUR_MS)
            .unwrap();
        // p[6] answered "known" to her introduction, her ask of p[7]
        // failed: neither is noted at all.
        let later = now + 5 * HOUR_MS;
        let states: Vec<&str> = p.iter().map(|x| state(&db, &c, x, later)).collect();
        assert_eq!(
            states,
            [
                "counts",
                "counts",
                "counts",
                "not",
                "not",
                "counts",
                "uncertain",
                "uncertain"
            ]
        );
        let of = db.counted(&c, later).unwrap();
        assert_eq!((of.peers, of.counts, of.not, of.uncertain), (8, 4, 2, 2));

        // The latest clear sign decides.
        db.sign_not_listed(&c, &p[0], later).unwrap();
        db.sign_counts(&c, &p[3], later).unwrap();
        assert_eq!(state(&db, &c, &p[0], later), "not");
        assert_eq!(state(&db, &c, &p[3], later), "counts");
        // A node that is no peer leaves nothing.
        db.sign_counts(&c, &node(1), later).unwrap();
        db.sign_not_listed(&c, &node(1), later).unwrap();
        db.sign_referrals(&c, &node(1), false, later).unwrap();
        assert_eq!(state(&db, &c, &node(1), later), "uncertain");

        // After 3 days with no sign, nobody is clear.
        let old = later + SIGN_FOR_MS;
        assert!(p.iter().all(|x| state(&db, &c, x, old) == "uncertain"));
        let of = db.counted(&c, old).unwrap();
        assert_eq!((of.counts, of.not, of.uncertain), (0, 0, 8));
        assert!(!of.judged && !of.overlooked);

        // With the setting off no sign is kept.
        db.set_reintroduce(false);
        db.sign_counts(&c, &p[7], old).unwrap();
        assert_eq!(state(&db, &c, &p[7], old), "uncertain");
        assert_eq!(db.overlooked_turn(&c, old, 1).unwrap(), Turn::Off);
    }

    /// Bob's only peer is Kim. He has nobody to name, so every answer of
    /// his to her asks is empty, though he pulls from her. He introduces
    /// himself each day, as a node short of peers does, and for 30 days he
    /// is never taken as not counting her. Once he has stopped for 3 days,
    /// two empty answers do confirm it.
    #[test]
    fn a_peer_whose_only_peer_is_kim_is_never_confirmed_as_not_counting_her() {
        let (_dir, db) = open();
        let c = subscribed(&db, 1);
        let bob = peers(&db, &c, 5, T0)[1];
        for day in 0..30 {
            let at = T0 + day * DAY_MS;
            db.sign_introduced(&c, &bob, at + HOUR_MS).unwrap();
            for ask in 0..3 {
                let now = at + (2 + 5 * ask) * HOUR_MS;
                db.sign_referrals(&c, &bob, false, now).unwrap();
                assert_ne!(state(&db, &c, &bob, now), "not", "day {day}");
            }
        }
        // He found other peers and no longer introduces himself. For 3
        // days after the last time his empty answers confirm nothing.
        let last = T0 + 29 * DAY_MS + HOUR_MS;
        for hour in [30, 40, 70] {
            db.sign_referrals(&c, &bob, false, last + hour * HOUR_MS)
                .unwrap();
            assert_ne!(state(&db, &c, &bob, last + hour * HOUR_MS), "not");
        }
        let after = last + SIGN_FOR_MS;
        db.sign_referrals(&c, &bob, false, after).unwrap();
        assert_eq!(state(&db, &c, &bob, after), "uncertain");
        db.sign_referrals(&c, &bob, false, after + 4 * HOUR_MS)
            .unwrap();
        assert_eq!(state(&db, &c, &bob, after + 4 * HOUR_MS), "not");
    }

    /// When a node is judged, and when it's overlooked: the amendment's
    /// table, row by row.
    #[test]
    fn a_node_is_judged_only_on_enough_clear_signs() {
        use Judged::*;
        // Up to 3 peers: nothing, whatever the signs.
        for peers in 0..=3 {
            assert_eq!(judge(peers, 0, peers), TooFewSigns);
        }
        // Of 6 peers, 5 confirmed not to count her and 1 that does.
        assert_eq!(judge(6, 1, 5), Overlooked);
        // Of 6 peers, 1 that does and 5 uncertain: not judged.
        assert_eq!(judge(6, 1, 0), TooFewSigns);
        // Half of her peers and never fewer than 3.
        assert_eq!(judge(4, 0, 2), TooFewSigns);
        assert_eq!(judge(4, 0, 3), Overlooked);
        assert_eq!(judge(10, 0, 4), TooFewSigns);
        assert_eq!(judge(10, 0, 5), Overlooked);
        // Clear signs from 8 are always enough.
        assert_eq!(judge(64, 0, 7), TooFewSigns);
        assert_eq!(judge(64, 0, 8), Overlooked);
        // 1 of 20 counts her. 21 of 64 do.
        assert_eq!(judge(20, 1, 19), Overlooked);
        assert_eq!(judge(64, 21, 43), Counted);
        // Fewer than 8 and fewer than a quarter of the clear signs,
        // rounded up and at least 2.
        assert_eq!(judge(64, 7, 57), Overlooked);
        assert_eq!(judge(64, 8, 56), Counted);
        assert_eq!(judge(20, 4, 16), Overlooked);
        assert_eq!(judge(20, 5, 15), Counted);
        assert_eq!(judge(6, 2, 4), Counted);
        assert_eq!(judge(4, 1, 3), Overlooked);
        assert_eq!(judge(4, 2, 2), Counted);
        // Uncertain peers count neither way.
        assert_eq!(judge(64, 2, 6), Counted);
        assert_eq!(judge(64, 1, 7), Overlooked);
    }

    /// The peers of a `Tell`, and how many may be told.
    fn tell(turn: Turn) -> (Vec<EndpointId>, usize) {
        match turn {
            Turn::Tell { peers, room } => (peers, room),
            other => panic!("no turn: {other:?}"),
        }
    }

    /// A turn: the node introduces itself to the first `room` of those
    /// named, and each takes it.
    fn take_turn(db: &Db, c: &CommunityId, now: i64, salt: u64) -> Vec<EndpointId> {
        let (peers, room) = tell(db.overlooked_turn(c, now, salt).unwrap());
        let told: Vec<EndpointId> = peers.into_iter().take(room).collect();
        for peer in &told {
            db.sign_not_listed(c, peer, now).unwrap();
        }
        db.overlooked_told(c, &told, now, 0.0).unwrap();
        told
    }

    /// 1 of Kim's 20 peers counts her: her node introduces itself, to 4
    /// at a time and not to the 4 of the turn before. The waits are 1
    /// hour, 2 and 4, then the day's 12 are sent and it waits for the next
    /// day, then 8 hours and 12 from then on. Counted again for less than
    /// a day, it goes on where it was. After a whole day counted, the
    /// waits start from 1 hour.
    #[test]
    fn an_overlooked_node_introduces_itself_with_growing_waits_within_the_days_12() {
        let (_dir, db) = open();
        let c = subscribed(&db, 1);
        let p = peers(&db, &c, 20, T0);
        // Her contact counts her. The other 19 took an introduction.
        let confirm = |now: i64| {
            db.sign_counts(&c, &p[0], now).unwrap();
            for peer in &p[1..] {
                db.sign_not_listed(&c, peer, now).unwrap();
            }
        };
        confirm(T0);
        let of = db.counted(&c, T0).unwrap();
        assert!(of.judged && of.overlooked);
        assert_eq!((of.counts, of.not), (1, 19));

        // The first turn is due at once.
        let (named, room) = tell(db.overlooked_turn(&c, T0, 1).unwrap());
        assert_eq!((named.len(), room), (19, 4));
        assert!(!named.contains(&p[0]), "one that counts her isn't told");
        let first = take_turn(&db, &c, T0, 1);
        assert_eq!(first.len(), 4);
        // An hour's wait.
        let hour = |h: i64| T0 + h * HOUR_MS;
        assert_eq!(
            db.overlooked_turn(&c, hour(1) - 1, 2).unwrap(),
            Turn::Waiting
        );
        let (named, _) = tell(db.overlooked_turn(&c, hour(1), 2).unwrap());
        assert_eq!(named.len(), 15);
        assert!(first.iter().all(|peer| !named.contains(peer)));
        let second = take_turn(&db, &c, hour(1), 2);
        // 2 hours, then 4.
        assert_eq!(
            db.overlooked_turn(&c, hour(3) - 1, 3).unwrap(),
            Turn::Waiting
        );
        let third = take_turn(&db, &c, hour(3), 3);
        assert!(second.iter().all(|peer| !third.contains(peer)));
        assert_eq!(
            db.overlooked_turn(&c, hour(7) - 1, 4).unwrap(),
            Turn::Waiting
        );
        // 12 are sent: no more today.
        assert_eq!(db.overlooked_turn(&c, hour(7), 4).unwrap(), Turn::DaySpent);
        assert_eq!(db.overlooked_turn(&c, hour(23), 4).unwrap(), Turn::DaySpent);
        // The next day: a turn, then 8 hours, then 12 and 12.
        confirm(hour(24));
        take_turn(&db, &c, hour(24), 5);
        assert_eq!(
            db.overlooked_turn(&c, hour(32) - 1, 6).unwrap(),
            Turn::Waiting
        );
        take_turn(&db, &c, hour(32), 6);
        assert_eq!(
            db.overlooked_turn(&c, hour(44) - 1, 7).unwrap(),
            Turn::Waiting
        );
        take_turn(&db, &c, hour(44), 7);
        assert_eq!(
            db.overlooked_turn(&c, hour(56) - 1, 8).unwrap(),
            Turn::Waiting
        );

        // 8 of them come to count her: she isn't overlooked, for 20 hours.
        for peer in &p[1..9] {
            db.sign_counts(&c, peer, hour(56)).unwrap();
        }
        assert_eq!(db.overlooked_turn(&c, hour(56), 9).unwrap(), Turn::Counted);
        confirm(hour(76));
        // Overlooked again within the day: the waits go on, at 12 hours.
        take_turn(&db, &c, hour(76), 10);
        assert_eq!(
            db.overlooked_turn(&c, hour(88) - 1, 11).unwrap(),
            Turn::Waiting
        );
        // Counted for a whole day: the waits start over, at 1 hour.
        for peer in &p[1..9] {
            db.sign_counts(&c, peer, hour(90)).unwrap();
        }
        assert_eq!(db.overlooked_turn(&c, hour(90), 12).unwrap(), Turn::Counted);
        assert_eq!(
            db.overlooked_turn(&c, hour(114), 12).unwrap(),
            Turn::Counted
        );
        confirm(hour(115));
        take_turn(&db, &c, hour(115), 13);
        assert_eq!(
            db.overlooked_turn(&c, hour(116) - 1, 14).unwrap(),
            Turn::Waiting
        );
        tell(db.overlooked_turn(&c, hour(116), 14).unwrap());

        // 21 of 64 count her: nothing is sent.
        let birds = subscribed(&db, 2);
        let q = peers(&db, &birds, 64, T0);
        for (i, peer) in q.iter().enumerate() {
            if i < 21 {
                db.sign_counts(&birds, peer, T0).unwrap();
            } else {
                db.sign_not_listed(&birds, peer, T0).unwrap();
            }
        }
        assert_eq!(db.overlooked_turn(&birds, T0, 1).unwrap(), Turn::Counted);
    }

    /// The node's 64 a day: overlooked in 6 communities, it sends 12 in
    /// each of 5 and the last 4 in the sixth.
    #[test]
    fn a_node_sends_64_introductions_a_day_for_being_overlooked_at_most() {
        let (_dir, db) = open();
        let mut sent = Vec::new();
        for n in 1..=6 {
            let c = subscribed(&db, n);
            for peer in &peers(&db, &c, 20, T0) {
                db.sign_not_listed(&c, peer, T0).unwrap();
            }
            let mut of_this = 0;
            // Turns through the day, as the waits allow.
            for hour in [0, 1, 3, 7] {
                let now = T0 + hour * HOUR_MS;
                if let Turn::Tell { .. } = db.overlooked_turn(&c, now, hour as u64).unwrap() {
                    of_this += take_turn(&db, &c, now, hour as u64).len();
                }
            }
            sent.push(of_this);
        }
        assert_eq!(sent, [12, 12, 12, 12, 12, 4]);
    }

    /// The first time, one of the owner's contacts is among those told, if
    /// any isn't known to count her node (correction B): Alice, who is no
    /// longer on its list. Not a second time, not one that counts it, and
    /// not one seen not to carry the community.
    #[test]
    fn the_first_turn_includes_a_contact_not_known_to_count_the_node() {
        let (_dir, db) = open();
        let c = subscribed(&db, 1);
        let p = peers(&db, &c, 12, T0);
        // A second contact, Alice, that never became a peer.
        let alice = node(7);
        db.add_contact(&c, &alice, T0).unwrap();
        for peer in &p[1..] {
            db.sign_not_listed(&c, peer, T0).unwrap();
        }
        // The first contact, a peer, counts her: Alice goes first.
        db.sign_counts(&c, &p[0], T0).unwrap();
        let (named, _) = tell(db.overlooked_turn(&c, T0, 1).unwrap());
        assert_eq!(named[0], alice);
        assert_eq!(named.len(), 12);
        let told = take_turn(&db, &c, T0, 1);
        assert!(told.contains(&alice));
        let (named, _) = tell(db.overlooked_turn(&c, T0 + HOUR_MS, 2).unwrap());
        assert!(!named.contains(&alice), "only the first time");

        // In another community the first contact is uncertain: it's the
        // one, though it's no peer confirmed not to count her.
        let birds = subscribed(&db, 2);
        let q = peers(&db, &birds, 12, T0);
        for peer in &q[1..] {
            db.sign_not_listed(&birds, peer, T0).unwrap();
        }
        let (named, _) = tell(db.overlooked_turn(&birds, T0, 1).unwrap());
        assert_eq!(named[0], q[0]);
        // And in a third it isn't carrying the community: nobody is added.
        let frogs = subscribed(&db, 3);
        let r = peers(&db, &frogs, 12, T0);
        for peer in &r[1..] {
            db.sign_not_listed(&frogs, peer, T0).unwrap();
        }
        assert_eq!(
            db.note_not_carrying(&frogs, &r[0], T0).unwrap(),
            Some(Sign::First)
        );
        let (named, _) = tell(db.overlooked_turn(&frogs, T0, 1).unwrap());
        assert!(!named.contains(&r[0]));
        assert_eq!(named.len(), 11);
    }

    /// A peer that took her introduction, or knew her already, isn't told
    /// again for a day, as with any introduction. It's in the database,
    /// so a restart doesn't forget it (correction E).
    #[test]
    fn a_peer_that_took_or_knew_her_isnt_told_again_for_a_day() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let c = CommunityId::from_bytes([1; 32]);
        let first = {
            let db = Db::open(&path).unwrap();
            db.activate_subscription(&c, T0).unwrap();
            for peer in &peers(&db, &c, 6, T0) {
                db.sign_not_listed(&c, peer, T0).unwrap();
            }
            let (first, _) = tell(db.overlooked_turn(&c, T0, 1).unwrap());
            assert_eq!(first.len(), 6);
            // Four are told: one takes her, one knew her, two put her off.
            db.overlooked_told(&c, &first[..4], T0, 0.0).unwrap();
            db.overlooked_acknowledged(&c, &first[0], T0).unwrap();
            db.overlooked_acknowledged(&c, &first[1], T0).unwrap();
            first
        };
        // A restart. The next turn is for the two not told last time.
        let db = Db::open(&path).unwrap();
        let (second, _) = tell(db.overlooked_turn(&c, T0 + HOUR_MS, 2).unwrap());
        assert_eq!(second.len(), 2);
        assert!(second.iter().all(|peer| first[4..].contains(peer)));
        db.overlooked_told(&c, &second, T0 + HOUR_MS, 0.0).unwrap();
        // The one after is for the two that put her off, and not for the
        // two that took her or knew her.
        let (third, _) = tell(db.overlooked_turn(&c, T0 + 3 * HOUR_MS, 3).unwrap());
        assert_eq!(third.len(), 2);
        assert!(third.iter().all(|peer| first[2..4].contains(peer)));
        // A day after, those two may be told again.
        let (later, _) = tell(db.overlooked_turn(&c, T0 + DAY_MS, 4).unwrap());
        assert!(later.contains(&first[0]) && later.contains(&first[1]));
    }

    /// A peer that isn't carrying the community is left out on both sides,
    /// and what it said before its first sign goes (correction F): Bob,
    /// paused, put off Kim's introduction as he puts off everyone's.
    #[test]
    fn a_peer_not_carrying_is_left_out_and_its_put_off_is_struck() {
        let (_dir, db) = open();
        let c = subscribed(&db, 1);
        let p = peers(&db, &c, 6, T0);
        let bob = p[5];
        db.sign_counts(&c, &p[0], T0).unwrap();
        db.sign_counts(&c, &p[1], T0).unwrap();
        db.sign_not_listed(&c, &p[2], T0).unwrap();
        db.sign_not_listed(&c, &bob, T0).unwrap();
        let of = db.counted(&c, T0).unwrap();
        assert_eq!((of.peers, of.counts, of.not), (6, 2, 2));

        assert_eq!(
            db.note_not_carrying(&c, &bob, T0 + HOUR_MS).unwrap(),
            Some(Sign::First)
        );
        assert_eq!(state(&db, &c, &bob, T0 + HOUR_MS), "uncertain");
        let of = db.counted(&c, T0 + HOUR_MS).unwrap();
        assert_eq!((of.peers, of.counts, of.not), (5, 2, 1));
        // He isn't told while he isn't carrying it, whatever he says.
        db.sign_not_listed(&c, &bob, T0 + 2 * HOUR_MS).unwrap();
        let of = db.counted(&c, T0 + 2 * HOUR_MS).unwrap();
        assert_eq!((of.peers, of.not), (5, 1));
    }

    /// Back from a pause, every peer is taken as not counting the node
    /// until a newer sign says otherwise, and a turn is due at once
    /// (correction G). What it held from before the pause says nothing:
    /// its peers noted meanwhile that it wasn't carrying the community.
    /// It's all in the database, so a restart forgets none of it
    /// (correction E).
    #[test]
    fn back_from_a_pause_every_peer_is_taken_as_not_counting_the_node() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let c = CommunityId::from_bytes([1; 32]);
        let (active, paused) = (SubscriptionState::Active, SubscriptionState::Paused);
        let back = T0 + 5 * DAY_MS;
        let p = {
            let db = Db::open(&path).unwrap();
            db.activate_subscription(&c, T0).unwrap();
            let p = peers(&db, &c, 10, T0);
            for peer in &p {
                db.sign_counts(&c, peer, T0).unwrap();
            }
            assert_eq!(db.overlooked_turn(&c, T0, 1).unwrap(), Turn::Counted);
            assert!(
                db.move_subscription(&c, active, paused, T0 + DAY_MS)
                    .unwrap()
            );
            assert_eq!(
                db.overlooked_turn(&c, T0 + 2 * DAY_MS, 1).unwrap(),
                Turn::Off
            );
            assert!(db.move_subscription(&c, paused, active, back).unwrap());
            p
        };
        // A restart.
        let db = Db::open(&path).unwrap();
        let of = db.counted(&c, back).unwrap();
        assert_eq!((of.peers, of.counts, of.not), (10, 0, 10));
        assert!(of.judged && of.overlooked);
        // It's overlooked from that moment, and tells nobody yet: a peer
        // is asked for the founding record first after a resume, and one
        // that left during the pause is sent nothing.
        let (named, room) = tell(db.overlooked_turn(&c, back, 1).unwrap());
        assert_eq!((named.len(), room), (0, 4));
        // Its first round pulls from three, and each serves that record.
        for peer in &p[..3] {
            db.note_served(&c, peer, back).unwrap();
        }
        let (named, _) = tell(db.overlooked_turn(&c, back, 1).unwrap());
        assert_eq!(named.len(), 3);
        // The contact goes first.
        assert_eq!(named[0], p[0]);
        for peer in &p[3..] {
            db.note_served(&c, peer, back).unwrap();
        }
        let (named, room) = tell(db.overlooked_turn(&c, back, 1).unwrap());
        assert_eq!((named.len(), room, named[0]), (10, 4, p[0]));
        let told = take_turn(&db, &c, back, 1);

        // Another restart: the turn and the wait are kept.
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(
            db.overlooked_turn(&c, back + HOUR_MS - 1, 2).unwrap(),
            Turn::Waiting
        );
        // Names from a peer are no sign for 4 days from the resume: one
        // that noted this node as not carrying the community names others
        // to it all the same, and doesn't pull from it yet.
        db.sign_referrals(&c, &p[9], true, back + HOUR_MS).unwrap();
        assert_eq!(state(&db, &c, &p[9], back + HOUR_MS), "not");
        // Those told pull from it again and ask it for referrals: 3 of 10
        // count it, a quarter of the clear signs rounded up, and it stops.
        for peer in &told[..3] {
            db.sign_counts(&c, peer, back + HOUR_MS).unwrap();
        }
        assert_eq!(
            db.overlooked_turn(&c, back + HOUR_MS, 2).unwrap(),
            Turn::Counted
        );

        // After those 4 days names are a sign again.
        let later = back + NAMES_AFTER_RESUME_MS;
        db.sign_referrals(&c, &p[9], true, later).unwrap();
        assert_eq!(state(&db, &c, &p[9], later), "counts");

        // With 3 peers nothing is judged: the rule for a node short of
        // peers applies as before.
        let birds = CommunityId::from_bytes([2; 32]);
        db.activate_subscription(&birds, T0).unwrap();
        peers(&db, &birds, 3, T0);
        assert!(
            db.move_subscription(&birds, active, paused, T0 + DAY_MS)
                .unwrap()
        );
        assert!(db.move_subscription(&birds, paused, active, back).unwrap());
        assert_eq!(
            db.overlooked_turn(&birds, back, 1).unwrap(),
            Turn::NotJudged
        );
        assert!(!db.judged_by_signs(&birds).unwrap());
        assert!(db.judged_by_signs(&c).unwrap());
    }

    /// Bob takes 8 introductions a day. The last 4 are only for nodes that
    /// had no place on his list in the last 7 days: 8 that he let go
    /// yesterday get 4 between them, and 4 he never listed get the rest.
    /// After 7 days they're as new as anyone. He remembers the 256 he let
    /// go last.
    #[test]
    fn returning_nodes_cant_take_a_days_last_4_introductions() {
        let (_dir, db) = open();
        let c = subscribed(&db, 1);
        let p = peers(&db, &c, 9, T0);
        for peer in &p[1..] {
            assert!(db.let_peer_go(&c, peer, T0).unwrap());
        }
        assert_eq!(db.let_go(&c, T0).unwrap().len(), 8);
        let next = T0 + DAY_MS;
        let answers: Vec<Referral> = p[1..]
            .iter()
            .map(|peer| db.add_introduction(&c, peer, next).unwrap())
            .collect();
        assert_eq!(answers[..4], [Referral::Taken; 4]);
        assert_eq!(answers[4..], [Referral::TooMany; 4]);
        for n in 1..=4 {
            assert_eq!(
                db.add_introduction(&c, &node(n), next).unwrap(),
                Referral::Taken
            );
        }
        assert_eq!(
            db.add_introduction(&c, &node(5), next).unwrap(),
            Referral::TooMany
        );
        // With the setting off, the 8 go to whoever comes first.
        let birds = subscribed(&db, 2);
        let q = peers(&db, &birds, 9, T0);
        for peer in &q[1..] {
            assert!(db.let_peer_go(&birds, peer, T0).unwrap());
        }
        db.set_reintroduce(false);
        for peer in &q[1..] {
            assert_eq!(
                db.add_introduction(&birds, peer, next).unwrap(),
                Referral::Taken
            );
        }
        db.set_reintroduce(true);

        // 7 days after they were let go, the 4 turned away are new again.
        let week = T0 + LET_GO_FOR_MS;
        assert!(db.let_go(&c, week).unwrap().is_empty());
        for n in 11..=14 {
            assert_eq!(
                db.add_introduction(&c, &node(n), week).unwrap(),
                Referral::Taken
            );
        }
        assert_eq!(
            db.add_introduction(&c, &p[5], week).unwrap(),
            Referral::Taken
        );

        // The three ways off a list are all remembered: for another peer
        // on a full list, after 14 days with no checked record, and for
        // not carrying the community.
        // With kept places (part 1) a full list picks who makes room by
        // its own order, and that peer is remembered the same way.
        let toads = subscribed(&db, 4);
        let t = peers(&db, &toads, 64, T0);
        db.add_contact(&toads, &node(8), T0 + 2).unwrap();
        db.note_served(&toads, &node(8), T0 + 2).unwrap();
        let made_room = db.let_go(&toads, T0 + 2).unwrap();
        assert_eq!(made_room.len(), 1);
        assert!(t.contains(&made_room[0]));
        assert!(!db.reachable_peers(&toads).unwrap().contains(&made_room[0]));
        db.set_kept_places(false);
        let frogs = subscribed(&db, 3);
        let r = peers(&db, &frogs, 64, T0);
        db.note_served(&frogs, &r[1], T0 + 1).unwrap();
        db.add_contact(&frogs, &node(9), T0 + 2).unwrap();
        db.note_served(&frogs, &node(9), T0 + 2).unwrap();
        assert_eq!(db.let_go(&frogs, T0 + 2).unwrap(), [r[0]]);
        for (i, at) in [DAY_MS, 3 * DAY_MS, 7 * DAY_MS, 14 * DAY_MS]
            .into_iter()
            .enumerate()
        {
            let sign = db.note_not_carrying(&frogs, &r[2], T0 + at).unwrap();
            assert_eq!(sign == Some(Sign::Left), i == 3, "{sign:?}");
        }
        let late = T0 + 14 * DAY_MS;
        assert_eq!(db.let_go(&frogs, late).unwrap(), [r[2]]);
        db.note_served(&frogs, &r[3], late).unwrap();
        // 62 of this community's, the 64 of the one before, and the one
        // left in each of the first two.
        assert_eq!(db.forget_quiet_peers(late + 2).unwrap(), 128);
        assert_eq!(db.reachable_peers(&frogs).unwrap(), [r[3]]);
        // With the one that left for not carrying it. The one that made
        // room 14 days ago is no longer remembered.
        assert_eq!(db.let_go(&frogs, late + 2).unwrap().len(), 63);
        // Only the 256 let go last are kept.
        for n in 0..300 {
            let tx = db.conn();
            let tx = tx.unchecked_transaction().unwrap();
            let who = node(20_000 + n).to_string();
            let_go(&tx, &frogs.to_string(), &who, late + 3 + i64::from(n)).unwrap();
            tx.commit().unwrap();
        }
        let kept = db.let_go(&frogs, late + 400).unwrap();
        assert_eq!(kept.len() as i64, LET_GO_KEPT);
        assert!(kept.contains(&node(20_299)) && !kept.contains(&node(20_000)));
    }

    /// 40 days of signs, turns and introductions credit nothing: no
    /// working partner, no day of work, nothing for vouching. And
    /// unsubscribing leaves none of it.
    #[test]
    fn forty_days_of_signs_and_introductions_credit_nothing() {
        let (_dir, db) = open();
        let c = subscribed(&db, 1);
        let p = peers(&db, &c, 20, T0);
        let mut told = 0;
        for d in 0..40 {
            let now = T0 + d * DAY_MS + HOUR_MS;
            for (i, peer) in p.iter().enumerate() {
                match (i + d as usize) % 4 {
                    0 => db.sign_counts(&c, peer, now).unwrap(),
                    1 => db.sign_introduced(&c, peer, now).unwrap(),
                    2 => db.sign_not_listed(&c, peer, now).unwrap(),
                    _ => db.sign_referrals(&c, peer, false, now).unwrap(),
                }
                // The daily check of the founding record.
                db.note_served(&c, peer, now).unwrap();
            }
            for peer in &p[3..] {
                db.sign_not_listed(&c, peer, now).unwrap();
            }
            if let Turn::Tell { .. } = db.overlooked_turn(&c, now, d as u64).unwrap() {
                told += take_turn(&db, &c, now, d as u64).len();
            }
            for n in 0..8 {
                db.add_introduction(&c, &node(10_000 + d as u32 * 10 + n), now)
                    .unwrap();
            }
        }
        assert!(told >= 100, "{told} introductions");
        assert!(db.partners(&c, T0 + 40 * DAY_MS).unwrap().is_empty());
        assert!(db.worked_with(&c, T0 + 40 * DAY_MS).unwrap().is_empty());
        let rows = db.community_table_rows().unwrap();
        let credited: u64 = rows
            .iter()
            .filter(|(table, _)| table.starts_with("community_work"))
            .map(|(_, n)| n)
            .sum();
        assert_eq!(credited, 0);
        let partner_days: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM partner_days", [], |r| r.get(0))
            .unwrap();
        assert_eq!(partner_days, 0);

        db.end_subscription(&c).unwrap();
        let left: u64 = db
            .community_table_rows()
            .unwrap()
            .into_iter()
            .filter(|(table, _)| {
                [
                    "community_counted",
                    "community_overlooked",
                    "community_let_go",
                ]
                .contains(&table.as_str())
            })
            .map(|(_, n)| n)
            .sum();
        assert_eq!(left, 0);
    }
}
