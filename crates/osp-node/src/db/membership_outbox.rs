//! Leaving and rejoining recognized membership on the node (ADR 0048 §5.3,
//! "Delivering the withdrawal", part 5.3c).
//!
//! Kim unsubscribes as a recognized member: in the one transaction that
//! ends her subscription, her node signs a withdrawal, keeps it among her
//! own links (`membership_own`, for good, apart from the budget), and
//! queues it with a delivery list copied from the community's peers before
//! they're forgotten. A crash leaves her either subscribed with nothing
//! signed, or gone with the withdrawal queued. Unsubscribed, nobody would
//! pull it from her node, so it's pushed, one peer at a time, each at most
//! once an hour and backing off to once a day, until 3 nodes hold it. A peer
//! that refuses it goes from the list; one that doesn't answer stays
//! (dishonesty, not connectivity). After 30 days it gives up. Either way the
//! delivery list goes when delivery ends, and how it ended stays.
//!
//! If a link of hers waits for one her node never signed, her chain can't
//! be known, so whether leaving is public can't either: the subscription
//! ends all the same, and her intent to leave is kept
//! (`membership_departures`), private, to be decided on subscribing again,
//! with every signed link of hers the node held then, stored or waiting
//! (`membership_departure_links`). She's told it's unsettled.
//!
//! A subscription starts out "rejoining": it signs no link and vouches for
//! no one until it has read a peer's membership list to its end. Her own
//! links, and those her undecided leaving kept, are stored again first, so
//! a peer that never got them can't make her a member again before the 24
//! hours, or make the evidence of an undecided leaving disappear. Until
//! every one of them is held here again (one may wait for a link it names,
//! or find no room) the node signs and vouches for nothing there.

use anyhow::{Context, Result};
use iroh::EndpointId;
use osp_proto::{
    Payload, SignedObject, community::CommunityId, object::ObjectId, standing::DAY_MS,
};
use rusqlite::{OptionalExtension, Transaction, params};

use super::{
    Db, activity, community_standing,
    subscriptions::{Subscription, forget_peers},
};

pub(crate) use community_standing::{Leave, OwnerView};

/// Peers copied into a delivery list, beyond the contact.
pub(crate) const DELIVERY_PEERS: i64 = 16;
/// Distinct nodes holding it before delivery is done.
pub(crate) const HELD_ENOUGH: i64 = 3;
/// The wait after a peer's first temporary failure, doubling to a day.
const FIRST_WAIT_MS: i64 = 60 * 60 * 1000;
/// How long delivery goes on before it gives up.
pub(crate) const GIVE_UP_MS: i64 = 30 * DAY_MS;

/// How one try went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Held,
    Refused,
    /// Busy, out of reach, or not yet able to take it: tried again later.
    NotNow,
}

/// Where delivering a withdrawal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Still being pushed: "Your leaving hasn't reached other members yet".
    Delivering,
    /// 3 nodes hold it.
    Delivered,
    /// 30 days passed without 3 holding it. It goes out again if the owner
    /// subscribes again.
    GaveUp,
    /// Nothing signed yet: a link of the owner's waited for one this node
    /// never had, so whether leaving was public is settled when they
    /// subscribe again and it's here.
    Unsettled,
}

/// The owner's withdrawal from one community, as delivery stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaving {
    pub community: CommunityId,
    /// Nodes that answered held.
    pub held: usize,
    /// Peers left to try: none once delivery has ended.
    pub peers: usize,
    pub state: Delivery,
}

/// One try due now.
#[derive(Debug, Clone)]
pub(crate) struct Due {
    pub community: CommunityId,
    pub peer: EndpointId,
    pub record: SignedObject,
}

/// Why the owner's own membership in a community isn't settled on this
/// node; it signs and vouches for nothing there until it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MembershipProblem {
    /// A membership record signed on another of their devices hasn't
    /// reached this node.
    EarlierLeavingUnsettled,
    /// Their own membership records aren't all back on this node yet.
    RecordsNotBack,
}

impl std::fmt::Display for MembershipProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::EarlierLeavingUnsettled => {
                "your earlier leaving isn't settled: a membership record signed on another of \
                 your devices hasn't reached this node, and it signs and vouches for nothing \
                 here until it does"
            }
            Self::RecordsNotBack => {
                "your own membership records aren't all back on this node yet, and it signs \
                 and vouches for nothing here until they are"
            }
        })
    }
}

impl Db {
    /// What the owner's leaving of `community` at `now` takes, with
    /// standing brought up to `now` first.
    #[cfg(test)]
    pub(crate) fn departure(
        &self,
        community: &CommunityId,
        owner: &iroh::PublicKey,
        now: i64,
    ) -> Result<Leave> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        community_standing::refresh(&tx, community, now)?;
        let leave = community_standing::departure(&tx, community, owner, now)?;
        tx.commit()?;
        Ok(leave)
    }

    /// Ends the subscription to `community` as the owner's unsubscribing
    /// does, in one transaction (ADR 0048, "Signed by the node, on the
    /// owner's word"): standing brought up to `now`; a public leaving's
    /// withdrawal, signed by `sign` with the link it follows, kept among the
    /// owner's own links and queued with up to 16 of the community's peers,
    /// the most recently reachable first, and its contacts; an undecided
    /// one's intent kept; then the subscription, its peers and cursors gone.
    /// Returns the subscription as it was, how leaving went, and how many
    /// peers the withdrawal goes to. If anything fails, nothing changes.
    pub(crate) fn end_subscription_leaving(
        &self,
        community: &CommunityId,
        owner: &iroh::PublicKey,
        now: i64,
        sign: impl FnOnce(Option<ObjectId>) -> Result<SignedObject>,
    ) -> Result<Option<(Subscription, Leave, usize)>> {
        let Some(was) = self.subscription(community)? else {
            return Ok(None);
        };
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        community_standing::refresh(&tx, community, now)?;
        let leave = community_standing::departure(&tx, community, owner, now)?;
        let mut peers = 0;
        match leave {
            Leave::Private => {}
            Leave::Public { after } => {
                let record = sign(after)?;
                keep_own(&tx, community, &record)?;
                tx.execute(
                    "INSERT OR REPLACE INTO membership_outbox (community, record, queued_ms)
                     VALUES (?1, ?2, ?3)",
                    params![c, record.id().to_string(), now],
                )?;
                tx.execute(
                    "DELETE FROM membership_outbox_peers WHERE community = ?1",
                    params![c],
                )?;
                peers = tx.execute(
                    "INSERT OR IGNORE INTO membership_outbox_peers (community, peer, next_ms)
                     SELECT community, peer, ?2 FROM (
                         SELECT community, peer FROM community_peers
                         WHERE community = ?1 AND kind = 'reachable'
                         ORDER BY served_ms DESC, peer LIMIT ?3)
                     UNION
                     SELECT community, peer, ?2 FROM community_peers
                     WHERE community = ?1 AND source = 'contact'",
                    params![c, now, DELIVERY_PEERS],
                )?;
            }
            Leave::Undecided => {
                tx.execute(
                    "INSERT OR REPLACE INTO membership_departures (community, departed_ms)
                     VALUES (?1, ?2)",
                    params![c, now],
                )?;
                // The evidence, before the records go with the remains.
                let held: Vec<String> = tx
                    .prepare(
                        "SELECT signed FROM community_records
                         WHERE community = ?1 AND actor = ?2
                           AND kind IN ('membership_withdrawal', 'membership_reactivation')
                         UNION ALL
                         SELECT p.signed FROM community_pending p
                         JOIN community_pending_links l ON l.id = p.id
                         WHERE l.community = ?1 AND l.author = ?2",
                    )?
                    .query_map(params![c, owner.to_string()], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                for signed in held {
                    let link: SignedObject =
                        serde_json::from_str(&signed).context("corrupt community record")?;
                    keep_link(&tx, "membership_departure_links", community, &link)?;
                }
            }
        }
        let ended = tx.execute(
            "DELETE FROM community_subscriptions WHERE community = ?1",
            params![c],
        )?;
        anyhow::ensure!(ended > 0, "not subscribed to that community");
        forget_peers(&tx, &c)?;
        tx.commit()?;
        Ok(Some((was, leave, peers)))
    }

    /// Keeps a link the owner's node signed in `community` among its own,
    /// for good; it settles an undecided leaving.
    pub(crate) fn keep_own_link(
        &self,
        community: &CommunityId,
        record: &SignedObject,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        keep_own(&tx, community, record)?;
        settle_departure(&tx, &community.to_string())?;
        tx.commit()?;
        Ok(())
    }

    /// The owner's own links in `community`, and those an undecided leaving
    /// kept, the earliest first: the order they're stored again in, so each
    /// finds the one it names.
    pub(crate) fn own_links(&self, community: &CommunityId) -> Result<Vec<SignedObject>> {
        let signed: Vec<String> = self
            .conn()
            .prepare(
                "SELECT signed FROM (
                     SELECT id, published_ms, signed FROM membership_own WHERE community = ?1
                     UNION
                     SELECT id, published_ms, signed FROM membership_departure_links
                     WHERE community = ?1)
                 ORDER BY published_ms, id",
            )?
            .query_map(params![community.to_string()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        signed
            .iter()
            .map(|s| serde_json::from_str(s).context("corrupt own link"))
            .collect()
    }

    /// Notes, after a refresh, whether the owner holds recognized
    /// membership of `community` at `now` (`community_standing::note_held`).
    /// The first time they've earned it, they're told, in the same
    /// transaction: once, whatever happens between (ADR 0048 §5.7).
    pub(crate) fn note_owner_held(
        &self,
        community: &CommunityId,
        owner: &iroh::PublicKey,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        if community_standing::note_held(&tx, community, owner, now)? {
            activity::note(&tx, &activity::earned_key(community), false, false, now)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Whether `community`'s subscription has learnt the owner's chain:
    /// it has read a peer's membership list, every link of the owner's it
    /// keeps is held here again, and no leaving of the owner's waits to be
    /// decided. Until then it vouches for no one.
    pub(crate) fn membership_settled(&self, community: &CommunityId) -> Result<bool> {
        let conn = self.conn();
        let c = community.to_string();
        let waiting = conn
            .query_row(
                "SELECT 1 FROM membership_rejoining WHERE community = ?1
                 UNION ALL
                 SELECT 1 FROM membership_departures WHERE community = ?1",
                params![c],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        Ok(!waiting && restored(&conn, &c)?)
    }

    /// What the owner should know while their own membership in `community`
    /// isn't settled here.
    pub(crate) fn membership_problem(
        &self,
        community: &CommunityId,
    ) -> Result<Option<MembershipProblem>> {
        let conn = self.conn();
        let c = community.to_string();
        let departure = conn
            .query_row(
                "SELECT 1 FROM membership_departures WHERE community = ?1",
                params![c],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        Ok(if departure {
            Some(MembershipProblem::EarlierLeavingUnsettled)
        } else if !restored(&conn, &c)? {
            Some(MembershipProblem::RecordsNotBack)
        } else {
            None
        })
    }

    /// What the owner is told of their own place in `community` at `now`:
    /// whether unsubscribing would sign a public withdrawal (Doc 44, R2), by
    /// the same reading `unsubscribe` makes, and where their membership
    /// stands (ADR 0048 §5.7). In a transaction that's rolled back, so
    /// nothing changes. It reads the owner's own vouchers, links,
    /// recognitions and answers there, each by its index.
    pub(crate) fn owner_view(
        &self,
        community: &CommunityId,
        owner: &iroh::PublicKey,
        now: i64,
    ) -> Result<OwnerView> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        community_standing::refresh(&tx, community, now)?;
        let view = community_standing::owner_view(&tx, community, owner, now)?;
        tx.rollback()?;
        Ok(view)
    }

    /// An undecided leaving of `community`, decided now that the
    /// subscription is back, caught up and has read its membership: the
    /// link a withdrawal would follow if the owner held recognized
    /// membership since their last withdrawal at the time they left (it's
    /// signed now, and the reactivation comes 24 hours later). If not, or
    /// they're withdrawn already, the intent goes and nothing is signed.
    /// None while there's nothing to sign yet.
    pub(crate) fn departure_due(
        &self,
        community: &CommunityId,
        owner: &iroh::PublicKey,
        now: i64,
    ) -> Result<Option<Option<ObjectId>>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let Some(departed) = tx
            .query_row(
                "SELECT departed_ms FROM membership_departures WHERE community = ?1",
                params![c],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        if !ready(&tx, &c)? {
            return Ok(None);
        }
        community_standing::refresh(&tx, community, now)?;
        let due = match community_standing::departure(&tx, community, owner, departed)? {
            Leave::Undecided => None,
            Leave::Public { after } => Some(after),
            Leave::Private => {
                settle_departure(&tx, &c)?;
                None
            }
        };
        tx.commit()?;
        Ok(due)
    }

    /// For each withdrawal still being delivered, the one peer whose turn
    /// has come, if any: the earliest due, then by key.
    pub(crate) fn deliveries_due(&self, now: i64) -> Result<Vec<Due>> {
        let rows: Vec<(String, String, String)> = self
            .conn()
            .prepare(
                "SELECT o.community, p.peer, m.signed FROM membership_outbox o
                 JOIN membership_own m ON m.id = o.record
                 JOIN membership_outbox_peers p ON p.community = o.community
                 WHERE o.state = 'delivering' AND p.held = 0 AND p.next_ms <= ?1
                   AND p.peer = (
                       SELECT q.peer FROM membership_outbox_peers q
                       WHERE q.community = o.community AND q.held = 0 AND q.next_ms <= ?1
                       ORDER BY q.next_ms, q.peer LIMIT 1)",
            )?
            .query_map(params![now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(c, p, signed)| {
                Ok(Due {
                    community: c.parse()?,
                    peer: p.parse()?,
                    record: serde_json::from_str(&signed).context("corrupt own link")?,
                })
            })
            .collect()
    }

    /// Notes how a try went. Held by 3: delivery is done; the delivery list
    /// goes, and the outcome stays. Returns whether it's done.
    pub(crate) fn delivered(
        &self,
        community: &CommunityId,
        peer: &EndpointId,
        outcome: Outcome,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (c, p) = (community.to_string(), peer.to_string());
        match outcome {
            Outcome::Held => {
                tx.execute(
                    "UPDATE membership_outbox_peers SET held = 1
                     WHERE community = ?1 AND peer = ?2",
                    params![c, p],
                )?;
            }
            Outcome::Refused => {
                tx.execute(
                    "DELETE FROM membership_outbox_peers WHERE community = ?1 AND peer = ?2",
                    params![c, p],
                )?;
            }
            Outcome::NotNow => {
                // An hour, then 2, 4, ... up to a day.
                tx.execute(
                    "UPDATE membership_outbox_peers
                     SET tries = tries + 1,
                         next_ms = ?3 + min(?4, ?5 << min(tries, 5))
                     WHERE community = ?1 AND peer = ?2",
                    params![c, p, now, DAY_MS, FIRST_WAIT_MS],
                )?;
            }
        }
        let held: i64 = tx.query_row(
            "SELECT COUNT(*) FROM membership_outbox_peers WHERE community = ?1 AND held = 1",
            params![c],
            |r| r.get(0),
        )?;
        let done = held >= HELD_ENOUGH;
        if done {
            end_delivery(&tx, &c, "delivered")?;
        }
        tx.commit()?;
        Ok(done)
    }

    /// Gives up delivering withdrawals queued 30 days ago, tells the owner
    /// (ADR 0048 §5.7), and returns their communities. The delivery list
    /// goes; the withdrawal stays among the owner's links, to go out again
    /// if they subscribe again, and how many held it stays.
    pub(crate) fn give_up_deliveries(&self, now: i64) -> Result<Vec<CommunityId>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let gone: Vec<String> = tx
            .prepare(
                "SELECT community FROM membership_outbox
                 WHERE state = 'delivering' AND queued_ms <= ?1",
            )?
            .query_map(params![now - GIVE_UP_MS], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let gone: Vec<CommunityId> = gone.iter().map(|c| c.parse()).collect::<Result<_, _>>()?;
        for c in &gone {
            end_delivery(&tx, &c.to_string(), "gave_up")?;
            activity::note(&tx, &activity::undelivered_key(c), true, false, now)?;
        }
        tx.commit()?;
        Ok(gone)
    }

    /// Every withdrawal of the owner's in the outbox, as delivery stands:
    /// the owner is told while it's undelivered, and if it gave up.
    pub(crate) fn leaving(&self) -> Result<Vec<Leaving>> {
        let rows: Vec<(String, i64, i64, String)> = self
            .conn()
            .prepare(
                "SELECT o.community,
                        o.held + (SELECT COUNT(*) FROM membership_outbox_peers p
                                  WHERE p.community = o.community AND p.held = 1),
                        (SELECT COUNT(*) FROM membership_outbox_peers p
                         WHERE p.community = o.community AND p.held = 0),
                        o.state
                 FROM membership_outbox o
                 UNION ALL
                 SELECT d.community, 0, 0, 'unsettled' FROM membership_departures d
                 WHERE d.community NOT IN (SELECT community FROM community_subscriptions)
                 ORDER BY 1",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(c, held, peers, state)| {
                Ok(Leaving {
                    community: c.parse()?,
                    held: held.max(0) as usize,
                    peers: peers.max(0) as usize,
                    state: match state.as_str() {
                        "delivering" => Delivery::Delivering,
                        "delivered" => Delivery::Delivered,
                        "unsettled" => Delivery::Unsettled,
                        _ => Delivery::GaveUp,
                    },
                })
            })
            .collect()
    }

    /// A reactivation was signed: the outbox for `community` empties. The
    /// withdrawal stays among the owner's links, and wherever it reached.
    pub(crate) fn empty_outbox(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        tx.execute(
            "DELETE FROM membership_outbox WHERE community = ?1",
            params![c],
        )?;
        tx.execute(
            "DELETE FROM membership_outbox_peers WHERE community = ?1",
            params![c],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// A new subscription to `community` signs no link and vouches for no
    /// one until it has read a peer's membership list to its end.
    pub(crate) fn begin_rejoining(&self, community: &CommunityId) -> Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO membership_rejoining (community) VALUES (?1)",
            params![community.to_string()],
        )?;
        Ok(())
    }

    /// Whether the note that the owner is rejoining `community` is kept.
    #[cfg(feature = "sim")]
    pub(crate) fn rejoining(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM membership_rejoining WHERE community = ?1",
                params![community.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// A subscription to `community` wasn't made after all: the note that
    /// its owner is rejoining goes with it.
    pub(crate) fn forget_rejoining(&self, community: &CommunityId) -> Result<()> {
        self.membership_read(community)
    }

    /// A peer's membership list of `community` was read to its end.
    pub(crate) fn membership_read(&self, community: &CommunityId) -> Result<()> {
        self.conn().execute(
            "DELETE FROM membership_rejoining WHERE community = ?1",
            params![community.to_string()],
        )?;
        Ok(())
    }

    /// The withdrawal of the owner's that a reactivation would name in
    /// `community` at `now`, if one may be signed: the subscription is
    /// active and has caught up and read its membership, no leaving waits
    /// to be decided, the owner's chain ends with that withdrawal, and 24
    /// hours have passed since it. With when it may be, if that's later.
    pub(crate) fn reactivation_due(
        &self,
        community: &CommunityId,
        owner: &iroh::PublicKey,
        now: i64,
    ) -> Result<Option<(ObjectId, i64)>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let undecided = tx
            .query_row(
                "SELECT 1 FROM membership_departures WHERE community = ?1",
                params![c],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if undecided || !ready(&tx, &c)? {
            return Ok(None);
        }
        community_standing::refresh(&tx, community, now)?;
        let due = community_standing::reactivation_due(&tx, community, owner)?;
        tx.commit()?;
        Ok(due)
    }
}

/// Whether `community`'s subscription is active, caught up, has read a
/// peer's membership list, and holds again every link of the owner's it
/// keeps.
fn ready(tx: &Transaction, community: &str) -> Result<bool> {
    let open = tx
        .query_row(
            "SELECT 1 FROM community_subscriptions WHERE community = ?1 AND state = 'active'
               AND community NOT IN (SELECT community FROM community_catch_up)
               AND community NOT IN (SELECT community FROM membership_rejoining)",
            params![community],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    Ok(open && restored(tx, community)?)
}

/// Whether every link the owner's node keeps for `community`, its own and
/// those an undecided leaving kept, is held in the store: one waiting for
/// a link it names, or refused for room, isn't.
fn restored(conn: &rusqlite::Connection, community: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM (
                 SELECT id FROM membership_own WHERE community = ?1
                 UNION
                 SELECT id FROM membership_departure_links WHERE community = ?1)
             WHERE id NOT IN (SELECT id FROM community_records)
             LIMIT 1",
            params![community],
            |_| Ok(()),
        )
        .optional()?
        .is_none())
}

/// An undecided leaving of `community` is decided: its intent and the
/// links it kept go (the owner's own stay in `membership_own`).
fn settle_departure(tx: &Transaction, community: &str) -> Result<()> {
    for table in ["membership_departures", "membership_departure_links"] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE community = ?1"),
            params![community],
        )?;
    }
    Ok(())
}

fn keep_own(tx: &Transaction, community: &CommunityId, record: &SignedObject) -> Result<()> {
    keep_link(tx, "membership_own", community, record)
}

/// Keeps a signed link in `table`, by its own date.
fn keep_link(
    tx: &Transaction,
    table: &str,
    community: &CommunityId,
    record: &SignedObject,
) -> Result<()> {
    let Payload::Community(r) = record.verify()? else {
        anyhow::bail!("not a community record");
    };
    let published = osp_proto::parse_rfc3339_ms(&r.published).context("a link's published time")?;
    tx.execute(
        &format!(
            "INSERT OR IGNORE INTO {table} (id, community, published_ms, signed)
             VALUES (?1, ?2, ?3, ?4)"
        ),
        params![
            record.id().to_string(),
            community.to_string(),
            published,
            serde_json::to_string(record)?
        ],
    )?;
    Ok(())
}

/// Delivery of `community`'s withdrawal ended as `state`: how many held it
/// is kept, and the delivery list goes.
fn end_delivery(tx: &Transaction, community: &str, state: &str) -> Result<()> {
    tx.execute(
        "UPDATE membership_outbox SET state = ?2,
             held = held + (SELECT COUNT(*) FROM membership_outbox_peers
                            WHERE community = ?1 AND held = 1)
         WHERE community = ?1",
        params![community, state],
    )?;
    tx.execute(
        "DELETE FROM membership_outbox_peers WHERE community = ?1",
        params![community],
    )?;
    Ok(())
}

#[cfg(all(test, feature = "community-fixtures"))]
mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        community::CommunityBody,
        rpc::MembershipStatus,
        standing::{MembershipReactivation, MembershipWithdrawal},
    };

    use super::*;
    use crate::db::{
        community::PENDING_FOR_MS,
        community_walk::tests::{
            NOW, T0, gardeners, key, open, receive, sign_at, subscribed, voucher, walk_all,
        },
    };

    fn leave(by: &SecretKey, c: CommunityId, after: Option<ObjectId>, at: i64) -> SignedObject {
        let body = CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after });
        sign_at(by, Some(c), body, at)
    }

    fn rejoin(by: &SecretKey, c: CommunityId, w: &SignedObject, at: i64) -> SignedObject {
        let body =
            CommunityBody::MembershipReactivation(MembershipReactivation { withdrawal: w.id() });
        sign_at(by, Some(c), body, at)
    }

    fn day(d: i64) -> i64 {
        T0 + d * DAY_MS
    }

    /// `n` reachable peers, served `n` ms apart, and a contact.
    fn peers(db: &Db, c: &CommunityId, n: u8) -> (Vec<EndpointId>, EndpointId) {
        let conn = db.conn();
        let reachable: Vec<EndpointId> = (0..n).map(|i| key(100 + i).public()).collect();
        for (i, p) in reachable.iter().enumerate() {
            conn.execute(
                "INSERT INTO community_peers (community, peer, added_ms, kind, source, served_ms)
                 VALUES (?1, ?2, 0, 'reachable', 'referral', ?3)",
                params![c.to_string(), p.to_string(), i as i64],
            )
            .unwrap();
        }
        let contact = key(99).public();
        conn.execute(
            "INSERT INTO community_peers (community, peer, added_ms, kind, source)
             VALUES (?1, ?2, 0, 'potential', 'contact')",
            params![c.to_string(), contact.to_string()],
        )
        .unwrap();
        (reachable, contact)
    }

    /// `owner` unsubscribes from `c` at `at`, their node signing what's due.
    /// Returns how leaving went, the withdrawal if one was signed, and the
    /// peers it goes to.
    fn unsubscribe(
        db: &Db,
        c: &CommunityId,
        owner: &SecretKey,
        at: i64,
    ) -> (Leave, Option<SignedObject>, usize) {
        let signed = std::cell::RefCell::new(None);
        let (_, leave, peers) = db
            .end_subscription_leaving(c, &owner.public(), at, |after| {
                let w = leave(owner, *c, after, at);
                *signed.borrow_mut() = Some(w.clone());
                Ok(w)
            })
            .unwrap()
            .expect("subscribed");
        (leave, signed.into_inner(), peers)
    }

    fn count(db: &Db, sql: &str) -> i64 {
        db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// Kim, a Reader by Alice's and Bob's vouchers.
    fn kim_a_reader(db: &Db, c: CommunityId, alice: &SecretKey, bob: &SecretKey, kim: &SecretKey) {
        for v in [voucher(alice, c, kim, &[], 3), voucher(bob, c, kim, &[], 4)] {
            receive(db, &v).unwrap();
        }
        walk_all(db, &c);
    }

    /// Alice, a founding member, has held standing: her leaving is public,
    /// starting the chain. Jimmy never held it: his is private. Kim with two
    /// vouchers is a Reader; withdrawn, she has nothing to withdraw again;
    /// back, her next one names her reactivation, also once her standing
    /// has lapsed since.
    #[test]
    fn leaving_is_public_only_for_someone_who_held_standing_since_their_last() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        let public = |after| Leave::Public { after };
        assert_eq!(
            db.departure(&c, &alice.public(), day(5)).unwrap(),
            public(None)
        );
        assert_eq!(
            db.departure(&c, &jimmy.public(), day(5)).unwrap(),
            Leave::Private
        );

        kim_a_reader(&db, c, &alice, &bob, &kim);
        assert_eq!(
            db.departure(&c, &kim.public(), day(6)).unwrap(),
            public(None)
        );
        let w = leave(&kim, c, None, day(7));
        receive(&db, &w).unwrap();
        assert_eq!(
            db.departure(&c, &kim.public(), day(8)).unwrap(),
            Leave::Private
        );
        let r = rejoin(&kim, c, &w, day(8));
        receive(&db, &r).unwrap();
        assert_eq!(
            db.departure(&c, &kim.public(), day(9)).unwrap(),
            public(Some(r.id()))
        );
        // Her standing lapsed on day 33: she held standing after
        // rejoining, so leaving on day 40 is still public.
        assert_eq!(
            db.departure(&c, &kim.public(), day(40)).unwrap(),
            public(Some(r.id()))
        );
    }

    /// The withdrawal is kept among the owner's links and queued with 16
    /// peers, the most recently served first, and the contact. One peer a
    /// round is tried; a refusal drops it, a timeout keeps it for an hour,
    /// then 2; 3 held ends delivery: the list goes, the outcome and the
    /// withdrawal stay. It survives a restart.
    #[test]
    fn the_outbox_delivers_to_3_drops_refusals_and_backs_off() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let (alice, bob) = (key(1), key(2));
        let (found, c) = gardeners(&alice, &bob);
        let (reachable, contact, w) = {
            let db = Db::open(&path).unwrap();
            subscribed(&db, &found, &c);
            let (reachable, contact) = peers(&db, &c, 20);
            let (leave, w, listed) = unsubscribe(&db, &c, &alice, day(5));
            assert_eq!((leave, listed), (Leave::Public { after: None }, 17));
            (reachable, contact, w.unwrap())
        };
        let db = Db::open(&path).unwrap();
        // The newest-served 16, and the contact; the 4 oldest left out.
        let listed: Vec<String> = db
            .conn()
            .prepare("SELECT peer FROM membership_outbox_peers ORDER BY peer")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(listed.contains(&contact.to_string()));
        for old in &reachable[..4] {
            assert!(!listed.contains(&old.to_string()));
        }

        let mut t = day(5);
        let one = |t: i64| {
            let due = db.deliveries_due(t).unwrap();
            assert!(due.len() <= 1, "one peer at a time");
            due.into_iter().next()
        };
        let first = one(t).unwrap();
        assert_eq!(first.record.id(), w.id());
        assert!(!db.delivered(&c, &first.peer, Outcome::Refused, t).unwrap());
        let timed_out = one(t).unwrap().peer;
        db.delivered(&c, &timed_out, Outcome::NotNow, t).unwrap();
        let tries = |p: &EndpointId| -> (i64, i64) {
            db.conn()
                .query_row(
                    "SELECT tries, next_ms FROM membership_outbox_peers WHERE peer = ?1",
                    params![p.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap()
        };
        assert_eq!(
            tries(&timed_out),
            (1, t + FIRST_WAIT_MS),
            "kept, an hour on"
        );
        t += 1;
        db.delivered(&c, &timed_out, Outcome::NotNow, t).unwrap();
        assert_eq!(tries(&timed_out), (2, t + 2 * FIRST_WAIT_MS));
        for _ in 0..10 {
            db.delivered(&c, &timed_out, Outcome::NotNow, t).unwrap();
        }
        assert_eq!(tries(&timed_out).1, t + DAY_MS, "backing off to a day");
        let refused_gone = count(
            &db,
            &format!(
                "SELECT COUNT(*) FROM membership_outbox_peers WHERE peer = '{}'",
                first.peer
            ),
        );
        assert_eq!(refused_gone, 0, "a refusal drops the peer");

        let left = &db.leaving().unwrap()[0];
        assert_eq!(
            (left.held, left.peers, left.state),
            (0, 16, Delivery::Delivering)
        );
        for n in 1..=3 {
            let p = one(t).unwrap().peer;
            let done = db.delivered(&c, &p, Outcome::Held, t).unwrap();
            assert_eq!(done, n == 3);
        }
        let left = &db.leaving().unwrap()[0];
        assert_eq!(
            (left.held, left.peers, left.state),
            (3, 0, Delivery::Delivered)
        );
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM membership_outbox_peers"),
            0,
            "the delivery list goes"
        );
        assert!(one(t).is_none());
        let own: Vec<ObjectId> = db.own_links(&c).unwrap().iter().map(|l| l.id()).collect();
        assert_eq!(own, [w.id()], "the owner's copy stays");
    }

    /// Undelivered for 30 days: given up, the owner told, the delivery list
    /// gone and how many held it kept. The withdrawal stays among the
    /// owner's links, to go out on subscribing again. A reactivation empties
    /// the outbox and keeps the withdrawal.
    #[test]
    fn after_30_days_it_gives_up_drops_the_list_and_keeps_the_withdrawal() {
        let (_dir, db) = open();
        let (alice, bob) = (key(1), key(2));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        peers(&db, &c, 2);
        let (_, w, _) = unsubscribe(&db, &c, &alice, day(5));
        let w = w.unwrap();
        let p = db.deliveries_due(day(5)).unwrap()[0].peer;
        db.delivered(&c, &p, Outcome::Held, day(5)).unwrap();
        assert!(db.give_up_deliveries(day(35) - 1).unwrap().is_empty());
        assert_eq!(db.give_up_deliveries(day(35)).unwrap(), [c]);
        assert!(
            db.give_up_deliveries(day(36)).unwrap().is_empty(),
            "told once"
        );
        let told = db.activity_rows(None, 10).unwrap();
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].key, activity::undelivered_key(&c));
        assert_eq!((told[0].last_ms, told[0].read), (day(35), false));
        let left = &db.leaving().unwrap()[0];
        assert_eq!(
            (left.held, left.peers, left.state),
            (1, 0, Delivery::GaveUp)
        );
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM membership_outbox_peers"),
            0
        );
        assert!(db.deliveries_due(day(36)).unwrap().is_empty());
        db.empty_outbox(&c).unwrap();
        assert!(db.leaving().unwrap().is_empty());
        assert_eq!(db.own_links(&c).unwrap()[0].id(), w.id());
    }

    /// Unsubscribing is one transaction: if signing fails partway, Kim is
    /// still subscribed with her peers and nothing kept or queued; once it
    /// commits, a restart finds her gone and the withdrawal queued.
    #[test]
    fn an_interrupted_unsubscribe_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let (alice, bob) = (key(1), key(2));
        let (found, c) = gardeners(&alice, &bob);
        {
            let db = Db::open(&path).unwrap();
            subscribed(&db, &found, &c);
            peers(&db, &c, 3);
            let failed = db.end_subscription_leaving(&c, &alice.public(), day(5), |_| {
                anyhow::bail!("the signer went away")
            });
            assert!(failed.is_err());
            assert!(db.subscription_active(&c).unwrap());
            assert_eq!(count(&db, "SELECT COUNT(*) FROM community_peers"), 4);
            for table in [
                "membership_own",
                "membership_outbox",
                "membership_outbox_peers",
            ] {
                assert_eq!(count(&db, &format!("SELECT COUNT(*) FROM {table}")), 0);
            }
            unsubscribe(&db, &c, &alice, day(5));
        }
        let db = Db::open(&path).unwrap();
        assert!(db.subscription(&c).unwrap().is_none(), "not participating");
        assert_eq!(count(&db, "SELECT COUNT(*) FROM community_peers"), 0);
        assert_eq!(db.leaving().unwrap()[0].peers, 4);
        assert_eq!(db.deliveries_due(day(5)).unwrap().len(), 1);
    }

    /// Stores again what the node keeps of the owner's links in `c`, the
    /// earliest first, as a rejoining round does.
    fn restore(db: &Db, c: &CommunityId) {
        for link in db.own_links(c).unwrap() {
            let _ = receive(db, &link);
        }
    }

    /// Kim's reactivation, signed on another of her machines, waits for a
    /// withdrawal this node never got or signed: her chain can't be known.
    /// She leaves all the same, nothing signed, her intent kept with the
    /// reactivation, and she's told it's unsettled. Back through a peer
    /// that never had either link, her node stores the reactivation again
    /// from its own copy: it waits again, and when the pending table lets
    /// it go, the copy is still kept and the leaving still undecided. Only
    /// once the withdrawal comes, and the reactivation with it is held, is
    /// it decided: her node signs the withdrawal it owed. If her node had
    /// signed both links, they'd place her chain at once.
    #[test]
    fn an_undecided_leaving_keeps_its_evidence_until_it_is_decided() {
        let (_dir, db) = open();
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        kim_a_reader(&db, c, &alice, &bob, &kim);
        let w = leave(&kim, c, None, day(5));
        let r = rejoin(&kim, c, &w, day(7));
        receive(&db, &r).unwrap();
        assert_eq!(
            db.departure(&c, &kim.public(), day(8)).unwrap(),
            Leave::Undecided
        );
        let (leave_was, signed, _) = unsubscribe(&db, &c, &kim, day(8));
        assert_eq!((leave_was, signed.is_none()), (Leave::Undecided, true));
        assert!(db.subscription(&c).unwrap().is_none(), "gone all the same");
        db.leave_remains(&c, None, day(8)).unwrap();
        let told = db.leaving().unwrap();
        assert_eq!(
            (told.len(), told[0].state),
            (1, Delivery::Unsettled),
            "nothing pushed, and she's told"
        );
        assert!(!db.community_pending(&r.id()).unwrap(), "the remains went");

        // Back through a stale peer: her vouchers come again, her
        // reactivation only from her node's copy.
        subscribed(&db, &found, &c);
        db.begin_rejoining(&c).unwrap();
        kim_a_reader(&db, c, &alice, &bob, &kim);
        db.membership_read(&c).unwrap();
        restore(&db, &c);
        assert!(db.community_pending(&r.id()).unwrap(), "waiting again");
        let unsettled = |db: &Db| {
            assert_eq!(db.departure_due(&c, &kim.public(), day(9)).unwrap(), None);
            assert!(!db.membership_settled(&c).unwrap());
            assert_eq!(
                db.reactivation_due(&c, &kim.public(), day(9)).unwrap(),
                None
            );
            assert!(
                db.membership_problem(&c).unwrap()
                    == Some(MembershipProblem::EarlierLeavingUnsettled)
            );
        };
        unsettled(&db);
        // The pending table lets it go: nothing of the evidence goes.
        db.expire_community_pending(NOW + PENDING_FOR_MS + 1)
            .unwrap();
        assert!(!db.community_pending(&r.id()).unwrap());
        unsettled(&db);
        assert_eq!(db.own_links(&c).unwrap()[0].id(), r.id());

        // The withdrawal comes; the next round places both.
        receive(&db, &w).unwrap();
        restore(&db, &c);
        assert_eq!(
            db.departure_due(&c, &kim.public(), day(9)).unwrap(),
            Some(Some(r.id())),
            "a Reader again from day 7: public"
        );
        let owed = leave(&kim, c, Some(r.id()), day(9));
        db.keep_own_link(&c, &owed).unwrap();
        receive(&db, &owed).unwrap();
        assert!(db.membership_settled(&c).unwrap());
        assert_eq!(db.membership_problem(&c).unwrap(), None);
        assert_eq!(db.departure_due(&c, &kim.public(), day(9)).unwrap(), None);
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM membership_departure_links"),
            0,
            "decided: the kept copies go"
        );

        // Her own links, though, she can always place.
        let (_dir2, db) = open();
        subscribed(&db, &found, &c);
        kim_a_reader(&db, c, &alice, &bob, &kim);
        receive(&db, &r).unwrap();
        db.keep_own_link(&c, &w).unwrap();
        db.keep_own_link(&c, &r).unwrap();
        assert_eq!(
            db.departure(&c, &kim.public(), day(8)).unwrap(),
            Leave::Public {
                after: Some(r.id())
            }
        );
    }

    /// Alice rejoins. Her node keeps her withdrawal, which names a
    /// reactivation signed on another of her machines that this node never
    /// had: stored again, it waits. Her membership list is read and 24 hours
    /// have passed, but until her withdrawal is held here again her node
    /// signs no reactivation and vouches for no one. Once the reactivation
    /// it names comes, it's placed, and both are due.
    #[test]
    fn nothing_is_signed_until_the_owners_links_are_held_again() {
        let (_dir, db) = open();
        let (alice, bob) = (key(1), key(2));
        let (found, c) = gardeners(&alice, &bob);
        let w1 = leave(&alice, c, None, day(1));
        let r1 = rejoin(&alice, c, &w1, day(2));
        let w2 = leave(&alice, c, Some(r1.id()), day(3));
        db.keep_own_link(&c, &w1).unwrap();
        db.keep_own_link(&c, &w2).unwrap();
        subscribed(&db, &found, &c);
        db.begin_rejoining(&c).unwrap();
        db.membership_read(&c).unwrap();
        restore(&db, &c);
        assert!(db.community_pending(&w2.id()).unwrap(), "waits for r1");
        assert!(!db.membership_settled(&c).unwrap());
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(5)).unwrap(),
            None
        );
        assert!(db.membership_problem(&c).unwrap() == Some(MembershipProblem::RecordsNotBack));
        // The pending table lets w2 go: the chain held would end at w1, and
        // a reactivation naming it would fork her chain. Still nothing.
        db.expire_community_pending(NOW + PENDING_FOR_MS + 1)
            .unwrap();
        assert!(!db.community_pending(&w2.id()).unwrap());
        assert!(!db.membership_settled(&c).unwrap());
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(5)).unwrap(),
            None
        );
        receive(&db, &r1).unwrap();
        restore(&db, &c);
        assert!(db.membership_settled(&c).unwrap());
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(5)).unwrap(),
            Some((w2.id(), day(4)))
        );
    }

    /// Alice rejoins with her withdrawal kept, and no room for it: it's
    /// checked and not stored. Her membership list is read and 24 hours
    /// have passed, but with her withdrawal not held here the chain this
    /// node holds says nothing of her leaving, and it signs no reactivation
    /// and vouches for no one, and she's told. Once there's room, it's
    /// stored, and the reactivation is due.
    #[test]
    fn nothing_is_signed_while_the_owners_links_find_no_room() {
        use crate::{community::Received, db::community_budget::Admission};
        let (_dir, db) = open();
        let (alice, bob) = (key(1), key(2));
        let (found, c) = gardeners(&alice, &bob);
        let w = leave(&alice, c, None, day(1));
        db.keep_own_link(&c, &w).unwrap();
        subscribed(&db, &found, &c);
        db.begin_rejoining(&c).unwrap();
        db.membership_read(&c).unwrap();
        let full = Admission {
            check_only: true,
            ..Admission::default()
        };
        for link in db.own_links(&c).unwrap() {
            let got = db
                .receive_admitted(&link, None, NOW, |o| o.verify(), Some(&full))
                .unwrap();
            assert_eq!(got.received, Received::NoRoom { essential: true });
        }
        assert!(!db.membership_settled(&c).unwrap());
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(3)).unwrap(),
            None
        );
        assert!(db.membership_problem(&c).unwrap().is_some());
        restore(&db, &c);
        assert!(db.membership_settled(&c).unwrap());
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(3)).unwrap(),
            Some((w.id(), day(2)))
        );
    }

    /// Kim was a Reader on day 6, and her node noted it. By day 70 her
    /// vouchers have expired and been dropped for room: the records alone
    /// would make her someone who never held standing. The note keeps her
    /// leaving public. Jimmy, never a member, still leaves privately.
    #[test]
    fn leaving_after_the_vouchers_that_showed_membership_went_is_public() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy) = (key(1), key(2), key(3), key(4));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        kim_a_reader(&db, c, &alice, &bob, &kim);
        db.refresh_standing(&c, day(6)).unwrap();
        db.note_owner_held(&c, &kim.public(), day(6)).unwrap();
        for _ in 0..2 {
            assert!(db.trim_voucher_chain(&c, 1, day(70)).unwrap().is_some());
        }
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM community_walk"),
            0,
            "her vouchers are gone"
        );
        assert_eq!(
            db.departure(&c, &kim.public(), day(70)).unwrap(),
            Leave::Public { after: None }
        );
        db.conn()
            .execute("DELETE FROM membership_held", [])
            .unwrap();
        assert_eq!(
            db.departure(&c, &kim.public(), day(70)).unwrap(),
            Leave::Private,
            "without the note, she'd look like she never held it"
        );
        // Kim's node's note is Kim's; Jimmy's node never made one.
        assert_eq!(
            db.departure(&c, &jimmy.public(), day(70)).unwrap(),
            Leave::Private
        );
    }

    /// Kim's node tells her once that she's a member, when it first sees
    /// her vouchers make her one (ADR 0048 §5.7): not at the next round, nor
    /// when her membership comes back after it lapsed, though she has
    /// cleared her Activity. Alice, a founding member, is told nothing.
    #[test]
    fn becoming_a_member_is_told_once_and_not_to_a_founding_member() {
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let (found, c) = gardeners(&alice, &bob);
        let note = |db: &Db, owner: &SecretKey, d: i64| {
            db.refresh_standing(&c, day(d)).unwrap();
            db.note_owner_held(&c, &owner.public(), day(d)).unwrap();
            let rows = db.activity_rows(None, 10).unwrap();
            rows.into_iter().map(|r| r.key).collect::<Vec<_>>()
        };
        let (_dir, alices) = open();
        subscribed(&alices, &found, &c);
        assert!(note(&alices, &alice, 2).is_empty());

        let (_dir, kims) = open();
        subscribed(&kims, &found, &c);
        assert!(note(&kims, &kim, 2).is_empty(), "not a member yet");
        kim_a_reader(&kims, c, &alice, &bob, &kim);
        let earned = activity::earned_key(&c);
        assert_eq!(note(&kims, &kim, 6), [earned.as_str()]);
        assert_eq!(note(&kims, &kim, 7), [earned.as_str()]);
        // It's said while it's so at the moment she looks, whenever the
        // table was last brought up to date.
        let member = |d| kims.owner_is_member(&c, &kim.public(), day(d)).unwrap();
        assert!(member(7) && !member(34));
        kims.forget_activity(&earned).unwrap();
        // Lapsed on day 33. Jimmy and Lee, Readers by then, vouch for her
        // on day 35, and she's a member again.
        assert!(note(&kims, &kim, 34).is_empty());
        let status = |t| kims.owner_view(&c, &kim.public(), t).unwrap().status;
        assert!(matches!(status(day(34)), MembershipStatus::Lapsed { .. }));
        for reader in [&key(4), &key(5)] {
            let theirs = [
                voucher(&alice, c, reader, &[], 20),
                voucher(&bob, c, reader, &[], 21),
            ];
            let hers = voucher(reader, c, &kim, &[&theirs[0], &theirs[1]], 35);
            for v in theirs.iter().chain([&hers]) {
                receive(&kims, v).unwrap();
            }
        }
        walk_all(&kims, &c);
        assert_eq!(status(day(37)), MembershipStatus::Member);
        assert!(note(&kims, &kim, 37).is_empty());
        assert!(member(37));
    }

    /// A reactivation is due only once the subscription is active, caught
    /// up and has read a peer's membership list, the owner's chain ends
    /// with a withdrawal, and from 24 hours after it.
    #[test]
    fn a_reactivation_waits_for_the_membership_list_and_24_hours() {
        let (_dir, db) = open();
        let (alice, bob) = (key(1), key(2));
        let (found, c) = gardeners(&alice, &bob);
        subscribed(&db, &found, &c);
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(1)).unwrap(),
            None
        );
        let w = leave(&alice, c, None, day(2));
        receive(&db, &w).unwrap();
        db.begin_rejoining(&c).unwrap();
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(4)).unwrap(),
            None,
            "its membership list not read yet"
        );
        db.membership_read(&c).unwrap();
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(4)).unwrap(),
            Some((w.id(), day(3)))
        );
        let r = rejoin(&alice, c, &w, day(4));
        receive(&db, &r).unwrap();
        assert_eq!(
            db.reactivation_due(&c, &alice.public(), day(5)).unwrap(),
            None
        );
    }
}
