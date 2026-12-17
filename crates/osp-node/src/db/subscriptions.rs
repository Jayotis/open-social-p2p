//! Community subscriptions (ADR 0047 §4.1): which communities this node
//! subscribes to, in which state, and the nodes it pulls each from.
//!
//! A row is only ever made by the owner's subscribe request, and an
//! unsubscription removes it with the community's peers and cursors, so
//! nothing else on the node can subscribe it or keep it subscribed.
//!
//! Times are passed in, so tests can run 10 minutes in a moment.

use anyhow::{Result, bail};
use iroh::EndpointId;
use osp_proto::{ObjectId, community::CommunityId, rpc::SubscriptionState};
use rusqlite::{OptionalExtension, params};

use super::Db;

/// Longest a subscription waits for its founding record to be pulled and
/// checked before it's removed, with nothing left (Doc 23's gate).
pub(crate) const CHECKING_FOR_MS: i64 = 10 * 60 * 1000;

/// A subscription as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Subscription {
    pub community: CommunityId,
    pub state: SubscriptionState,
    pub since_ms: i64,
    /// The participation record signed on subscribing; none while checking,
    /// or for a community carried before subscriptions.
    pub declaration: Option<ObjectId>,
    /// The owner's cap on what it takes of the budget, in megabytes.
    pub limit_mb: Option<u64>,
    /// Paused because its essential records didn't fit its share (ADR 0047
    /// §4.5).
    pub room_paused: bool,
    /// An essential record found no room: it shows nothing until it has
    /// room and has caught up again.
    pub out_of_date: bool,
    /// Ordinary records were passed over for room: it wants more than it
    /// holds.
    pub behind: bool,
    /// The owner vouches for members whose nodes help this one (ADR 0048
    /// §5.2); on unless turned off.
    pub vouching: bool,
    /// This node dropped membership vouchers dated before this for room:
    /// it's a partial history carrier (ADR 0048, "Keeping the chain").
    pub history_from_ms: Option<i64>,
    /// Paused for room by the node, which resumes it once the room has
    /// returned (ADR 0047, amended 2026-12-17): the bytes its essential
    /// records took when it was paused. None once the owner paused it
    /// herself: then only she resumes it.
    pub room_needed: Option<u64>,
    /// When the node last resumed it by itself.
    pub room_resumed_ms: Option<i64>,
}

const COLUMNS: &str = "community, state, since_ms, declaration, limit_mb, room_paused, \
     out_of_date, behind, vouching, history_from_ms, room_needed, room_resumed_ms";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
        r.get(9)?,
        r.get(10)?,
        r.get(11)?,
    ))
}

type Row = (
    String,
    String,
    i64,
    Option<String>,
    Option<i64>,
    bool,
    bool,
    bool,
    bool,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

fn parse(
    (
        community,
        state,
        since_ms,
        declaration,
        limit_mb,
        room_paused,
        out_of_date,
        behind,
        vouching,
        history_from_ms,
        room_needed,
        room_resumed_ms,
    ): Row,
) -> Result<Subscription> {
    Ok(Subscription {
        community: community.parse()?,
        state: state_of(&state)?,
        since_ms,
        declaration: declaration.map(|d| d.parse()).transpose()?,
        limit_mb: limit_mb.map(|mb| mb.max(0) as u64),
        room_paused,
        out_of_date,
        behind,
        vouching,
        history_from_ms,
        room_needed: room_needed.map(|n| n.max(0) as u64),
        room_resumed_ms,
    })
}

fn state_name(state: SubscriptionState) -> &'static str {
    match state {
        SubscriptionState::Checking => "checking",
        SubscriptionState::Active => "active",
        SubscriptionState::Paused => "paused",
    }
}

fn state_of(name: &str) -> Result<SubscriptionState> {
    Ok(match name {
        "checking" => SubscriptionState::Checking,
        "active" => SubscriptionState::Active,
        "paused" => SubscriptionState::Paused,
        other => bail!("unknown subscription state {other:?}"),
    })
}

impl Db {
    /// The subscription to `community`, if there is one.
    pub(crate) fn subscription(&self, community: &CommunityId) -> Result<Option<Subscription>> {
        let found: Option<Row> = self
            .conn()
            .query_row(
                &format!("SELECT {COLUMNS} FROM community_subscriptions WHERE community = ?1"),
                params![community.to_string()],
                row,
            )
            .optional()?;
        found.map(parse).transpose()
    }

    /// Every subscription, oldest first.
    pub(crate) fn subscriptions(&self) -> Result<Vec<Subscription>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM community_subscriptions ORDER BY since_ms, community"
        ))?;
        let rows = stmt
            .query_map([], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(parse).collect()
    }

    /// Starts a subscription in the Checking state. Nothing if there's
    /// already one.
    pub(crate) fn begin_subscription(&self, community: &CommunityId, now: i64) -> Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO community_subscriptions (community, state, since_ms)
             VALUES (?1, 'checking', ?2)",
            params![community.to_string(), now],
        )?;
        Ok(())
    }

    /// Makes the subscription to `community` active: a new one, for a
    /// community whose founding record is already here, or one checking.
    /// True if it became active now, so its declaration is to be signed.
    pub(crate) fn activate_subscription(&self, community: &CommunityId, now: i64) -> Result<bool> {
        let changed = self.conn().execute(
            "INSERT INTO community_subscriptions (community, state, since_ms)
             VALUES (?1, 'active', ?2)
             ON CONFLICT (community) DO UPDATE SET state = 'active'
             WHERE state = 'checking'",
            params![community.to_string(), now],
        )?;
        Ok(changed > 0)
    }

    /// Records the participation record signed for an active subscription.
    pub(crate) fn set_declaration(&self, community: &CommunityId, id: &ObjectId) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET declaration = ?2 WHERE community = ?1",
            params![community.to_string(), id.to_string()],
        )?;
        Ok(())
    }

    /// Moves the subscription from `from` to `to`. False if there's none in
    /// `from`.
    pub(crate) fn move_subscription(
        &self,
        community: &CommunityId,
        from: SubscriptionState,
        to: SubscriptionState,
    ) -> Result<bool> {
        Ok(self.conn().execute(
            "UPDATE community_subscriptions SET state = ?3 WHERE community = ?1 AND state = ?2",
            params![community.to_string(), state_name(from), state_name(to)],
        )? > 0)
    }

    /// Ends the subscription to `community` at once: its row, its peers of
    /// every kind and its cursors go together. Returns it as it was, if there was one.
    /// Records and partners stay (ADR 0047 §4.1; 4.5 removes records).
    pub(crate) fn end_subscription(&self, community: &CommunityId) -> Result<Option<Subscription>> {
        let was = self.subscription(community)?;
        if was.is_none() {
            return Ok(None);
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        tx.execute(
            "DELETE FROM community_subscriptions WHERE community = ?1",
            params![c],
        )?;
        forget_peers(&tx, &c)?;
        tx.commit()?;
        Ok(was)
    }

    /// Removes a subscription still checking, with its peers: its founding
    /// record failed, or no contact answered in time. False if it isn't
    /// checking, as when it was ended or checked meanwhile, or if it was
    /// resumed after its records were removed: then another peer is tried.
    pub(crate) fn drop_checking(&self, community: &CommunityId) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let dropped = tx.execute(
            "DELETE FROM community_subscriptions WHERE community = ?1 AND state = 'checking'
               AND community NOT IN (SELECT community FROM community_catch_up)",
            params![c],
        )?;
        if dropped > 0 {
            forget_peers(&tx, &c)?;
        }
        tx.commit()?;
        Ok(dropped > 0)
    }

    /// Removes subscriptions that have been checking for 10 minutes, and
    /// returns them. One resumed after its records were removed (ADR 0047
    /// §4.5) goes on trying instead: it's the owner's, and shows as
    /// unavailable meanwhile.
    pub(crate) fn expire_checking(&self, now: i64) -> Result<Vec<CommunityId>> {
        let stale: Vec<String> = self
            .conn()
            .prepare(
                "SELECT community FROM community_subscriptions
                 WHERE state = 'checking' AND since_ms <= ?1
                   AND community NOT IN (SELECT community FROM community_catch_up)",
            )?
            .query_map(params![now - CHECKING_FOR_MS], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut expired = Vec::new();
        for c in stale {
            let community: CommunityId = c.parse()?;
            if self.drop_checking(&community)? {
                expired.push(community);
            }
        }
        Ok(expired)
    }

    /// Each subscription in `state` with each peer it's reached through.
    pub(crate) fn subscription_peers(
        &self,
        state: SubscriptionState,
    ) -> Result<Vec<(CommunityId, EndpointId)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT s.community, p.peer FROM community_subscriptions s
             JOIN community_peers p ON p.community = s.community
             WHERE s.state = ?1
             ORDER BY s.since_ms, s.community, p.added_ms, p.peer",
        )?;
        let rows = stmt
            .query_map(params![state_name(state)], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(community, peer)| Ok((community.parse()?, peer.parse()?)))
            .collect()
    }

    /// Whether `community`'s founding record is stored here, as checked.
    pub(crate) fn community_founded(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM community_records WHERE id = ?1 AND community = ?1",
                params![community.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Whether this node pulls and serves `community` now.
    pub(crate) fn subscription_active(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .subscription(community)?
            .is_some_and(|s| s.state == SubscriptionState::Active))
    }
}

/// Forgets a community's peers of every kind, what referrals were taken
/// and refused for it and asked of whom, and its cursors.
pub(super) fn forget_peers(tx: &rusqlite::Transaction, community: &str) -> Result<()> {
    for table in [
        "community_peers",
        "community_excluded",
        "community_referred",
        "community_referral_asks",
        "community_cursors",
        "community_copies",
        "community_unheld",
        "community_releases",
        "community_doubted",
        "community_catch_up",
        "community_deferrals",
    ] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE community = ?1"),
            params![community],
        )?;
    }
    Ok(())
}
