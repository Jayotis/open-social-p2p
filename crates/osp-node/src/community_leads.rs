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
//! The owner is told when her node has no node to pull the community
//! from, or one, and only what it saw: how many it tried, and for how
//! long. Never which, and nothing of why no other node was named to it.
//! With 2 or 3 it goes on trying and says nothing.

use anyhow::{Result, bail, ensure};
use iroh::EndpointId;
use osp_proto::{
    community::CommunityId,
    rpc::{ShortOfNodes, SubscriptionState},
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

    /// `asker` asked this node for referrals in `community`: if the node
    /// is short of leads, the asker becomes one (ADR 0047, amended
    /// 2026-12-23, proposed; `Db::add_asker`). A node learns of others
    /// from its peers, and one that has none learns of nobody, though
    /// others may pull from it every hour: they pull from viewing
    /// endpoints. A request for referrals is what they send under their
    /// community media endpoint.
    ///
    /// The round then tries the lead as any other, from a viewing
    /// endpoint. Nothing is sent here, the asker's answer is what it was,
    /// and this credits nothing.
    pub(crate) fn take_asker(
        &self,
        community: &CommunityId,
        asker: &EndpointId,
        now: i64,
    ) -> Result<()> {
        use crate::db::community_peers::Referral;
        let Some(taken) = self.db.add_asker(community, asker, now)? else {
            return Ok(());
        };
        self.community_diag.asker(taken);
        match taken {
            Referral::Taken => info!(
                "community {} is short of leads: trying a node that asked it for referrals",
                community.fmt_short()
            ),
            // On the list already: the usual case, and nothing to say.
            Referral::Known | Referral::Back => {}
            other => debug!(
                ?other,
                "community {} is short of leads, and didn't take a node that asked it for \
                 referrals",
                community.fmt_short()
            ),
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

    /// What the owner is told of an active subscription whose node has no
    /// node to pull it from, or one (part 5, as decided 2026-12-23): the
    /// words for the command line, and what the node saw.
    /// None while it pulls from 2 nodes or more, though it goes on trying
    /// under 4; before its first tries have left it short, or it has waited
    /// half an hour for one; for the first 2 hours with one node; and on
    /// the node that founded a community nobody else carries yet, until it
    /// has tried the first that turns up, or waited as long to.
    pub(crate) fn short_of_nodes(
        &self,
        community: &CommunityId,
    ) -> Result<Option<(String, ShortOfNodes)>> {
        let now = now_ms();
        let leads = self.db.leads(community, now)?;
        if !leads.told(now) {
            return Ok(None);
        }
        // A node that founded the community and knew of no other node for
        // it isn't missing anything: nobody has subscribed yet.
        if !leads.knew_a_node && self.db.founded_by(community, &self.signer.identity())? {
            return Ok(None);
        }
        let seen = ShortOfNodes {
            nodes: leads.usable.max(0) as u32,
            for_ms: leads.one_since_ms.map_or(0, |since| (now - since).max(0)),
            tried: leads.tried.max(0) as u32,
        };
        let words = match seen.nodes {
            0 => no_node(seen.tried),
            _ => one_node(seen.for_ms),
        };
        Ok(Some((words, seen)))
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

/// Part 5's words for a node that pulls a community from 1 node, and has
/// found no other for `for_ms`. It's for her to know, and asks nothing of
/// her: the community arrives, and the node goes on looking by itself. In
/// a community of 2 nodes it stays.
fn one_node(for_ms: i64) -> String {
    let hours = for_ms / HOUR_MS;
    let lasted = match hours {
        ..=1 => "1 hour".to_string(),
        2..=47 => format!("{hours} hours"),
        _ => format!("{} days", hours / 24),
    };
    format!(
        "Receiving this community from 1 node only. Your node has found no other for {lasted}. \
         It goes on looking, and you can add a contact."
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
            one_node(2 * HOUR_MS),
            "Receiving this community from 1 node only. Your node has found no other for 2 \
             hours. It goes on looking, and you can add a contact."
        );
        assert_eq!(
            one_node(50 * HOUR_MS + 5),
            "Receiving this community from 1 node only. Your node has found no other for 2 \
             days. It goes on looking, and you can add a contact."
        );
        for words in [no_node(1), no_node(7), one_node(9 * HOUR_MS)] {
            for never in ["knows", "cut off", "isolated", "holding"] {
                assert!(!words.contains(never), "{words}");
            }
        }
        for _ in 0..200 {
            assert!(varied().abs() <= WAIT_VARIES_BY);
        }
    }
}
