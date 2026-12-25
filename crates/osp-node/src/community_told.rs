//! What the owner is told of their communities in Activity (ADR 0048 §5.7;
//! Doc 39, decisions 67 and 69): what needs them or changes what they may
//! do, each once, in the inbox they already have. Kim is told when:
//!
//! - Bob, a moderator, recognizes her as a Writer: an offer she can accept.
//! - She's become a member of Gardeners, by what her node did there.
//! - Gardeners stopped arriving, and she hadn't paused it: her node has no
//!   room for it, or has had no node to pull it from for 2 hours.
//! - Her node stopped sending her leaving of Gardeners: nobody confirmed
//!   it, or 1 or 2 nodes did.
//!
//! And Bob, that members suggested Lee as a Writer. Hosting, syncing,
//! vouching, and a membership that renews by itself are silent: they show
//! where she looks for them, never here.
//!
//! An app gets these only if it asks for them, since one from before can't
//! read a page with one, and since nothing of communities shows while the
//! Front Page is switched off. `db::community_told` notes them.

use std::collections::HashMap;

use anyhow::Result;
use iroh::PublicKey;
use osp_proto::{
    CommunityBody, ObjectId,
    community::{CommunityId, CommunityRecord},
    rpc::{
        ActivityPerson, ActivityWhat, BlockTarget, CommunityLeaving, LeavingState, StoppedBy,
        SubscriptionState,
    },
    writer::NominationFacts,
};

use crate::{
    activity::{Shown, name_in},
    db::{
        community_leads::TOLD_AFTER_MS, membership_outbox::Delivery, now_ms,
        subscriptions::Subscription,
    },
    node::Core,
};

impl Core {
    /// Once a round, for each subscription: whether it stopped arriving,
    /// and any Writer offer not told of yet. An offer waits until the
    /// owner's own membership is settled here, as accepting it does.
    ///
    /// With no node to pull a community from, they're told once that has
    /// lasted 2 hours, as with 1 (`TOLD_AFTER_MS`). A peer that didn't
    /// answer isn't asked again for an hour. So if Kim's own connection
    /// drops for some minutes, a small community may have none for that
    /// hour, and there's nothing for her to do. Its page says so at once.
    ///
    /// It reads the community's short list of peers and a few rows by their
    /// keys: no more in a long history than in a short one (ADR 0052).
    pub(crate) fn tell_owner(&self, now: i64) -> Result<()> {
        let owner = self.signer.identity();
        let before = self.no_node_since.lock().expect("poisoned").clone();
        let mut no_node_since = HashMap::new();
        for sub in self.db.subscriptions()? {
            let community = sub.community;
            match self.stopped_by(&sub)? {
                Some(StoppedBy::NoNode) => {
                    let since = *before.get(&community).unwrap_or(&now);
                    no_node_since.insert(community, since);
                    // Until then nothing is noted, not that it's over
                    // either: after a restart it may be one told already.
                    if now - since >= TOLD_AFTER_MS {
                        self.db.note_stopped(&community, true, now)?;
                    }
                }
                why => self.db.note_stopped(&community, why.is_some(), now)?,
            }
            if sub.state == SubscriptionState::Active && self.records_all_here(&community)? {
                self.db.note_writer_offers(&community, &owner, now)?;
            }
        }
        *self.no_node_since.lock().expect("poisoned") = no_node_since;
        Ok(())
    }

    /// A nomination just came from a peer: told to the owner if they're a
    /// moderator. Not one that has run out, nor those that come as the
    /// community catches up, which the suggestions list has.
    pub(crate) fn tell_nomination(
        &self,
        id: ObjectId,
        community: &CommunityId,
        record: &CommunityRecord,
    ) -> Result<()> {
        let now = now_ms();
        let CommunityBody::Nomination(nomination) = &record.body else {
            return Ok(());
        };
        if !NominationFacts::of(id, record).is_some_and(|n| n.live_at(now))
            || self.db.catching_up(community)?
        {
            return Ok(());
        }
        self.db
            .note_writer_suggested(community, &self.signer.identity(), &nomination.subject, now)
    }

    /// What stopped `sub` from arriving, if something has and its owner
    /// didn't: its node paused it for room, an essential record found none,
    /// or it has no node to pull it from. The conditions its page shows
    /// (Doc 44, R2) say the same.
    fn stopped_by(&self, sub: &Subscription) -> Result<Option<StoppedBy>> {
        let no_node = match sub.state {
            SubscriptionState::Paused => {
                // Room it waits for is the node's own pause: hers has none.
                return Ok(sub.room_needed.map(|_| StoppedBy::NoRoom));
            }
            _ if sub.out_of_date => return Ok(Some(StoppedBy::NoRoom)),
            SubscriptionState::Checking => self.nobody_to_ask(&sub.community)?.is_some(),
            SubscriptionState::Active => self
                .short_of_nodes(&sub.community)?
                .is_some_and(|(_, seen)| seen.nodes == 0),
        };
        Ok(no_node.then_some(StoppedBy::NoNode))
    }

    /// Whether this node has what an entry about `community` is read from:
    /// not while it waits for room, nor until it has caught up after that
    /// and the owner's own membership is settled here.
    fn records_all_here(&self, community: &CommunityId) -> Result<bool> {
        Ok(!self.db.catching_up(community)? && self.db.membership_settled(community)?)
    }

    /// What an entry says whose subject isn't found in `community`: gone,
    /// or not back yet. In the second case the entry is kept, or it would be
    /// told a second time.
    fn not_found(&self, community: &CommunityId) -> Result<Shown> {
        Ok(if self.records_all_here(community)? {
            Shown::Gone
        } else {
            Shown::Quiet
        })
    }

    /// What the entry with this key says now: `key` is what follows
    /// `community:` (`db::activity`).
    pub(crate) fn community_entry(&self, key: &str) -> Result<Shown> {
        let mut parts = key.splitn(3, ':');
        let (Some(kind), Some(Ok(community))) =
            (parts.next(), parts.next().map(|c| c.parse::<CommunityId>()))
        else {
            return Ok(Shown::Gone);
        };
        let about = parts.next().unwrap_or_default();
        let Some(sub) = self.db.subscription(&community)? else {
            // Left: only what came of her leaving is still hers to know.
            return match kind {
                "given_up" => self.given_up_entry(community),
                _ => Ok(Shown::Gone),
            };
        };
        let now = now_ms();
        let owner = self.signer.identity();
        let community_name = self.community_name(&community)?;
        Ok(match kind {
            "member" if !self.db.owner_is_member(&community, &owner, now)? => Shown::Quiet,
            "member" => Shown::Says(ActivityWhat::MembershipEarned {
                community,
                community_name,
            }),
            "stopped" => match self.stopped_by(&sub)? {
                Some(why) => Shown::Says(ActivityWhat::SubscriptionStopped {
                    community,
                    community_name,
                    why,
                }),
                None => Shown::Quiet,
            },
            "offer" => {
                let Ok(recognition) = about.parse::<ObjectId>() else {
                    return Ok(Shown::Gone);
                };
                let told = self
                    .db
                    .writer_offer_told(&community, &owner, &recognition, now)?;
                match told {
                    Some((offer, _)) if self.blocked(offer.moderator)? => Shown::Quiet,
                    Some((offer, accepted)) => Shown::Says(ActivityWhat::WriterOffered {
                        community,
                        community_name,
                        recognition,
                        moderator: self.community_person(offer.moderator)?,
                        open_until_ms: offer.open_until_ms,
                        accepted,
                    }),
                    None => self.not_found(&community)?,
                }
            }
            "suggested" => {
                let Ok(subject) = about.parse::<PublicKey>() else {
                    return Ok(Shown::Gone);
                };
                match self
                    .db
                    .writer_suggested_told(&community, &owner, &subject, now)?
                {
                    Some(_) if self.blocked(subject)? => Shown::Quiet,
                    Some(recognized) => Shown::Says(ActivityWhat::WriterSuggested {
                        community,
                        community_name,
                        subject: self.community_person(subject)?,
                        recognized,
                    }),
                    None => self.not_found(&community)?,
                }
            }
            // Subscribed again: it goes out again with that, or is settled.
            _ => Shown::Gone,
        })
    }

    /// Whether the owner blocked `actor`: their Activity then says nothing
    /// of them, and the community's page still has what they did there.
    fn blocked(&self, actor: PublicKey) -> Result<bool> {
        self.db.is_blocked(&BlockTarget::Account { actor })
    }

    fn given_up_entry(&self, community: CommunityId) -> Result<Shown> {
        let left = self
            .db
            .leaving()?
            .into_iter()
            .find(|l| l.community == community && l.state == Delivery::GaveUp);
        Ok(match left {
            Some(left) => Shown::Says(ActivityWhat::LeavingGivenUp {
                community,
                community_name: self.community_name(&community)?,
                confirmed: left.held as u32,
            }),
            None => Shown::Gone,
        })
    }

    /// The communities the owner left that aren't done with: some of the
    /// other members may still take them for a member. Not one they've
    /// subscribed to again, whose page says where they stand, nor one whose
    /// leaving 3 nodes have confirmed.
    pub(crate) fn community_leavings(&self) -> Result<Vec<CommunityLeaving>> {
        let mut leavings = Vec::new();
        for left in self.db.leaving()? {
            let state = match left.state {
                Delivery::Delivered => continue,
                Delivery::Delivering => LeavingState::Delivering,
                Delivery::GaveUp => LeavingState::GaveUp,
                Delivery::Unsettled => LeavingState::Unsettled,
            };
            if self.db.subscription(&left.community)?.is_none() {
                leavings.push(CommunityLeaving {
                    community: left.community,
                    name: self.community_name(&left.community)?,
                    state,
                    confirmed: left.held as u32,
                });
            }
        }
        Ok(leavings)
    }

    /// The name `actor` gives themselves, from the newest profile this node
    /// holds of them: one passed on in a community they posted in, or that
    /// of someone the owner follows or found. None for anyone else: a
    /// profile goes round a community only for those who post there (the
    /// maintainer, 2026-12-10; ADR 0047 item 5). Not checked.
    pub(crate) fn community_person_name(&self, actor: &PublicKey) -> Result<Option<String>> {
        Ok(self
            .db
            .newest_author_profile(actor)?
            .map(|(profile, _)| name_in(&profile))
            .filter(|name| !name.is_empty()))
    }

    fn community_person(&self, actor: PublicKey) -> Result<ActivityPerson> {
        Ok(ActivityPerson {
            actor,
            name: self.community_person_name(&actor)?.unwrap_or_default(),
        })
    }
}
