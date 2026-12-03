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
        let row: Option<(String, i64, Option<String>)> = self
            .conn()
            .query_row(
                "SELECT state, since_ms, declaration FROM community_subscriptions
                 WHERE community = ?1",
                params![community.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        row.map(|(state, since_ms, declaration)| {
            Ok(Subscription {
                community: *community,
                state: state_of(&state)?,
                since_ms,
                declaration: declaration.map(|d| d.parse()).transpose()?,
            })
        })
        .transpose()
    }

    /// Every subscription, oldest first.
    pub(crate) fn subscriptions(&self) -> Result<Vec<Subscription>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT community, state, since_ms, declaration FROM community_subscriptions
             ORDER BY since_ms, community",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(community, state, since_ms, declaration)| {
                Ok(Subscription {
                    community: community.parse()?,
                    state: state_of(&state)?,
                    since_ms,
                    declaration: declaration.map(|d| d.parse()).transpose()?,
                })
            })
            .collect()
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

    /// Adds a node to reach a subscription through: the contact the owner
    /// gave. Nothing if there's no subscription.
    pub(crate) fn add_contact(
        &self,
        community: &CommunityId,
        contact: &EndpointId,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO community_peers (community, peer, added_ms)
             SELECT ?1, ?2, ?3
             WHERE EXISTS (SELECT 1 FROM community_subscriptions WHERE community = ?1)",
            params![community.to_string(), contact.to_string(), now],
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

    /// Ends the subscription to `community` at once: its row, its peers and
    /// its cursors go together. Returns it as it was, if there was one.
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
        tx.execute(
            "DELETE FROM community_peers WHERE community = ?1",
            params![c],
        )?;
        tx.execute(
            "DELETE FROM community_cursors WHERE community = ?1",
            params![c],
        )?;
        tx.commit()?;
        Ok(was)
    }

    /// Removes a subscription still checking, with its peers: its founding
    /// record failed, or no contact answered in time. False if it isn't
    /// checking, as when it was ended or checked meanwhile.
    pub(crate) fn drop_checking(&self, community: &CommunityId) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let dropped = tx.execute(
            "DELETE FROM community_subscriptions WHERE community = ?1 AND state = 'checking'",
            params![c],
        )?;
        if dropped > 0 {
            tx.execute(
                "DELETE FROM community_peers WHERE community = ?1",
                params![c],
            )?;
            tx.execute(
                "DELETE FROM community_cursors WHERE community = ?1",
                params![c],
            )?;
        }
        tx.commit()?;
        Ok(dropped > 0)
    }

    /// Removes subscriptions that have been checking for 10 minutes, and
    /// returns them.
    pub(crate) fn expire_checking(&self, now: i64) -> Result<Vec<CommunityId>> {
        let stale: Vec<String> = self
            .conn()
            .prepare(
                "SELECT community FROM community_subscriptions
                 WHERE state = 'checking' AND since_ms <= ?1",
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
