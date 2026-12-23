//! A node short of leads turns to its anchors, and tells its owner (ADR
//! 0047, amended 2026-12-22, parts 4 and 5; the rules are in
//! `db::community_leads`).
//!
//! Each round, before a community's peers are pulled, the node looks at
//! what it holds for reaching it. With fewer than 4 usable peers and no
//! lead waiting for its first try, it takes up to 2 anchors as leads: the
//! contacts its owner gave, then the nodes it worked with before. The pull
//! round then tries them as it tries any lead, from a viewing endpoint, so
//! nothing here opens a connection or sends anything. An anchor that
//! serves is a peer like any other: the node introduces itself to it and
//! asks it for referrals by the rules it already has.
//!
//! The owner is told only what her node saw: how many nodes it can pull
//! the community from, how many it tried, and for how long. Never which,
//! and nothing of why no other node was named to it.

use anyhow::{Result, bail, ensure};
use iroh::EndpointId;
use osp_proto::{
    community::CommunityId,
    rpc::{ShortOfNodes, SubscriptionCondition, SubscriptionState},
};
use tracing::{debug, info};

use crate::{
    db::{
        community_leads::{LeadsRound, WAIT_VARIES_BY},
        now_ms,
    },
    node::Core,
};

const HOUR_MS: i64 = 60 * 60 * 1000;

impl Core {
    /// One round's look at `community`'s leads, before its peers are
    /// pulled: if it's short of them and a turn is due, up to 2 of its
    /// anchors become leads, for this round's pull to try.
    pub(crate) fn leads_round(&self, community: &CommunityId) -> Result<()> {
        let round = self.db.leads_round(community, now_ms(), varied())?;
        self.community_diag.leads(&round);
        match &round {
            LeadsRound::Took(turn) if turn.contacts.is_empty() && turn.partners.is_empty() => {
                debug!(
                    "community {} is short of leads, with no contact or former partner to try",
                    community.fmt_short()
                );
            }
            LeadsRound::Took(turn) => info!(
                contacts = turn.contacts.len(),
                partners = turn.partners.len(),
                "community {} is short of leads: trying nodes its owner gave or it worked with",
                community.fmt_short()
            ),
            LeadsRound::DaySpent => debug!(
                "community {} is short of leads, and tried its 6 for today",
                community.fmt_short()
            ),
            LeadsRound::NotShort | LeadsRound::Waiting => {}
        }
        Ok(())
    }

    /// The owner takes `endpoint` off `community`'s contacts (part 4). A
    /// node the community is pulled from stays on that list.
    pub(crate) fn remove_community_contact(
        &self,
        community: &CommunityId,
        endpoint: EndpointId,
    ) -> Result<()> {
        let _held = self.subscribing();
        match self.subscription_state(community)? {
            None => bail!("not subscribed to that community"),
            // A new subscription's check asks the contacts it was given,
            // and holds them in memory.
            Some(SubscriptionState::Checking) if !self.db.catching_up(community)? => bail!(
                "the community is still being checked: cancel the check and subscribe again \
                 to name other nodes"
            ),
            Some(_) => {}
        }
        ensure!(
            self.db.remove_contact(community, &endpoint)?,
            "that node isn't one of this community's contacts"
        );
        Ok(())
    }

    /// What the owner is told of an active subscription whose node found
    /// too few nodes to pull it from (part 5): the condition, its words
    /// for the command line, and what the node saw. None while it has its
    /// peers, while a lead or an anchor is still to be tried, and until
    /// its first turn at its anchors has left it short.
    pub(crate) fn short_of_nodes(
        &self,
        community: &CommunityId,
    ) -> Result<Option<(SubscriptionCondition, String, ShortOfNodes)>> {
        let now = now_ms();
        let leads = self.db.leads(community, now)?;
        // Nothing before its first turn, and nothing while an anchor is
        // still to try: the node hasn't done what it can yet.
        if !leads.short || leads.turns == 0 || leads.to_try > 0 {
            return Ok(None);
        }
        let seen = ShortOfNodes {
            nodes: leads.usable.max(0) as u32,
            for_ms: leads.few_since_ms.map_or(0, |since| (now - since).max(0)),
            tried: leads.tried.max(0) as u32,
        };
        Ok(Some(if seen.nodes == 0 {
            (
                SubscriptionCondition::NoNodeToPullFrom,
                no_node(seen.tried),
                seen,
            )
        } else {
            (
                SubscriptionCondition::FewNodesToPullFrom,
                few_nodes(seen.nodes, seen.for_ms),
                seen,
            )
        }))
    }
}

/// How far this turn's wait is varied, as a part of it: a fifth either
/// way, so nodes that ran short together don't all try again together.
fn varied() -> f64 {
    let mut bytes = [0; 8];
    let _ = getrandom::fill(&mut bytes);
    let unit = u64::from_le_bytes(bytes) as f64 / u64::MAX as f64;
    (2.0 * unit - 1.0) * WAIT_VARIES_BY
}

/// Part 5's words for a node with no node to pull a community from, with
/// how many it `tried`. They say what this node saw, and nothing about any
/// other node.
pub(crate) fn no_node(tried: u32) -> String {
    let start = "Not receiving this community. Your node has no node to pull it from.";
    match tried {
        0 => format!("{start} Add a contact."),
        1 => format!("{start} The 1 it tried didn't answer, or isn't serving it. Add a contact."),
        n => {
            format!("{start} The {n} it tried didn't answer, or aren't serving it. Add a contact.")
        }
    }
}

/// Part 5's words for a node that pulls a community from `nodes` nodes, 1
/// to 3, and has found no other for `for_ms`.
fn few_nodes(nodes: u32, for_ms: i64) -> String {
    let from = match nodes {
        1 => "1 node".to_string(),
        n => format!("{n} nodes"),
    };
    let hours = for_ms / HOUR_MS;
    let lasted = match hours {
        ..=1 => "1 hour".to_string(),
        2..=47 => format!("{hours} hours"),
        _ => format!("{} days", hours / 24),
    };
    format!(
        "Receiving this community from {from} only. Your node has found no other for {lasted}. \
         Add a contact."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words of part 5, and nothing about any other node.
    #[test]
    fn the_notices_say_what_the_node_saw() {
        assert_eq!(
            no_node(3),
            "Not receiving this community. Your node has no node to pull it from. The 3 it \
             tried didn't answer, or aren't serving it. Add a contact."
        );
        assert_eq!(
            no_node(0),
            "Not receiving this community. Your node has no node to pull it from. Add a contact."
        );
        assert_eq!(
            few_nodes(1, 2 * HOUR_MS),
            "Receiving this community from 1 node only. Your node has found no other for 2 \
             hours. Add a contact."
        );
        assert_eq!(
            few_nodes(3, 50 * HOUR_MS + 5),
            "Receiving this community from 3 nodes only. Your node has found no other for 2 \
             days. Add a contact."
        );
        for words in [no_node(1), no_node(7), few_nodes(2, 9 * HOUR_MS)] {
            for never in ["knows", "cut off", "isolated", "holding"] {
                assert!(!words.contains(never), "{words}");
            }
        }
        for _ in 0..200 {
            assert!(varied().abs() <= WAIT_VARIES_BY);
        }
    }
}
