//! Posting to communities, as the owner's app does it (Doc 46, R4): which
//! ones they may post in, a post with the communities it's for, and where
//! it stands in each.
//!
//! A post in a community is an ordinary post of its author's, on their
//! profile as well, that's placed there (`community_placements`). Each
//! community is its own matter: one that can't take the post yet waits, and
//! says why, and the others go on.

use std::collections::BTreeSet;

use anyhow::{Result, ensure};
use iroh::PublicKey;
use osp_proto::{
    ObjectId, Payload,
    community::CommunityId,
    placement::{self, Authority},
    rpc::{
        Destination, MAX_POST_COMMUNITIES, MayPost, NotPlacedYet, PlacedIn, PlacedState,
        SubscriptionState,
    },
    sponsorship,
};
use tracing::debug;

use crate::{
    db::{
        community_asking::AskState, community_posting::NotPlaced, community_threads::PostState,
        now_ms,
    },
    node::Core,
    uploads::UploadKey,
};

impl Core {
    /// Checks the communities a new post is for, before anything of it is
    /// received: no more than one post goes to, each once, and each one the
    /// owner subscribes to. Whether they may post there is each community's
    /// own matter, and told beside the post.
    pub(crate) fn check_communities(&self, communities: &[CommunityId]) -> Result<()> {
        ensure!(
            communities.len() <= MAX_POST_COMMUNITIES,
            "a post can go to at most {MAX_POST_COMMUNITIES} communities at once"
        );
        for (n, community) in communities.iter().enumerate() {
            ensure!(
                !communities[..n].contains(community),
                "the same community is named twice"
            );
            let state = self.db.subscription(community)?.map(|s| s.state);
            ensure!(
                state.is_some_and(|s| s != SubscriptionState::Checking),
                "you aren't subscribed to one of the communities this post is for"
            );
        }
        Ok(())
    }

    /// Signs and stores `payload`, a new post, and asks for it to be placed
    /// in `communities`, as one step with what became of the `upload` it
    /// came as (`Db::publish_post`). Each placement is signed at once where
    /// nothing is in its way; the others wait. Returns the post's ID and its
    /// place in the outbox.
    pub(crate) fn store_post(
        &self,
        payload: &Payload,
        communities: &[CommunityId],
        upload: Option<&UploadKey>,
    ) -> Result<(ObjectId, u64)> {
        let obj = self.signer.sign(payload)?;
        let id = obj.id();
        let turn = self.placing_turn();
        let now = now_ms();
        let seq = self
            .db
            .publish_post(&obj, payload, communities, upload, now)?;
        for community in communities {
            // It waits if it can't go yet, and `places_of` says why.
            if let Err(e) = self.sign_waiting_in(&turn, community, now) {
                debug!(%community, "placing a new post: {e:#}");
            }
        }
        Ok((id, seq))
    }

    /// Where the owner may post, for a new post or for theirs that's out.
    pub(crate) fn destinations(&self, post: Option<&ObjectId>) -> Result<Vec<Destination>> {
        if let Some(post) = post {
            self.placeable(post)?;
        }
        let me = self.signer.identity();
        let now = now_ms();
        let mut all = Vec::new();
        for sub in self.db.subscriptions()? {
            if sub.state == SubscriptionState::Checking {
                continue;
            }
            let community = sub.community;
            let may = match (post, self.not_placed_yet(&community, post, now)?) {
                (_, NotPlacedYet::NobodyRead | NotPlacedYet::NextRound | NotPlacedYet::NoRoom) => {
                    MayPost::Yes
                }
                (_, NotPlacedYet::Paused) => MayPost::Paused,
                (_, NotPlacedYet::Settling) => MayPost::Settling,
                (_, NotPlacedYet::NeedsSponsor) => MayPost::NeedsSponsor,
                (_, NotPlacedYet::There | NotPlacedYet::TooSoon) => MayPost::There,
                (_, NotPlacedYet::Unknown) => MayPost::Unknown,
            };
            // On its way there already, but for one that waits for a sponsor
            // and nobody has been asked: then somebody can be.
            let on_its_way = match post {
                Some(post) => {
                    self.db.placing_asked_at(&community, post)?.is_some()
                        && (may != MayPost::NeedsSponsor
                            || self.db.open_ask_of(&community, post)?.is_some())
                }
                None => false,
            };
            all.push(Destination {
                name: self.community_name(&community)?,
                may: if on_its_way { MayPost::There } else { may },
                profile: self.db.shows_profile(&community, &me)?,
                community,
            });
        }
        Ok(all)
    }

    /// The first thing in the way of placing `post` in `community` now, or
    /// of placing a new post there: `NextRound` if there's none.
    fn not_placed_yet(
        &self,
        community: &CommunityId,
        post: Option<&ObjectId>,
        now: i64,
    ) -> Result<NotPlacedYet> {
        let state = self.db.subscription(community)?.map(|s| s.state);
        if state != Some(SubscriptionState::Active) {
            return Ok(NotPlacedYet::Paused);
        }
        if !self.db.membership_settled(community)? {
            return Ok(NotPlacedYet::Settling);
        }
        let me = self.signer.identity();
        let refused = match post {
            Some(post) => match self.db.check_place(community, &me, post, now) {
                Ok(_) => None,
                Err(e) => Some(NotPlaced::why(&e).unwrap_or(NotPlacedYet::Unknown)),
            },
            None => {
                let standing = self.db.owner_standing_now(community, &me, now)?;
                (!sponsorship::may_sponsor(&standing)).then_some(NotPlacedYet::NeedsSponsor)
            }
        };
        if let Some(why) = refused {
            return Ok(why);
        }
        if !self
            .db
            .list_served_since(community, now - placement::LIST_READ_WITHIN_MS)?
        {
            return Ok(NotPlacedYet::NobodyRead);
        }
        // Each round tries again.
        Ok(match post {
            Some(post) if self.db.placing_has_no_room(community, post)? => NotPlacedYet::NoRoom,
            _ => NotPlacedYet::NextRound,
        })
    }

    /// Who sponsored `post` in `community`, if it could be placed there with
    /// that, and only once the owner says so.
    pub(crate) fn sponsored_unasked(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        now: i64,
    ) -> Result<Option<PublicKey>> {
        let placing = self
            .db
            .check_place(community, &self.signer.identity(), post, now);
        Ok(match placing.map(|p| p.authority) {
            Ok(Authority::Sponsorship {
                sponsorship,
                sponsor,
            }) if !self.db.goes_sponsored(community, post, &sponsorship, now)? => Some(sponsor),
            _ => None,
        })
    }

    /// Where the owner's `post` stands in each community they asked for it
    /// to be in, or for it to be sponsored in, or where somebody sponsored
    /// it. By the communities' names.
    pub(crate) fn places_of(&self, post: &ObjectId) -> Result<Vec<PlacedIn>> {
        let me = self.signer.identity();
        let now = now_ms();
        let mut all = Vec::new();
        let asks = self.db.last_asks(post)?;
        let sponsored = self.db.sponsored_in(post)?;
        let mut about: BTreeSet<CommunityId> = self.db.communities_of(post)?.into_iter().collect();
        for community in asks.keys().chain(&sponsored) {
            if self.db.subscription(community)?.is_some() {
                about.insert(*community);
            }
        }
        for community in about {
            let paused = !self.db.subscription_active(&community)?;
            let (state, until_ms) = match self.db.stands_in(&community, post, &me)? {
                Some(s) if s.state == PostState::Deleted => continue,
                Some(s) if s.state == PostState::Withdrawn => (PlacedState::TakenOut, None),
                Some(s) if s.confirmed => (PlacedState::Confirmed, None),
                Some(s)
                    if s.state == PostState::Shown
                        && now <= s.placed_ms + placement::WITNESS_WITHIN_MS =>
                {
                    (PlacedState::Unconfirmed, None)
                }
                Some(s) => (
                    PlacedState::TooFew,
                    Some(s.placed_ms + placement::UNCONFIRMED_FOR_MS),
                ),
                None => (PlacedState::Waiting, None),
            };
            // One that's there doesn't wait, whatever was asked besides.
            let there = matches!(state, PlacedState::Confirmed | PlacedState::Unconfirmed);
            let ask = asks.get(&community);
            // What waited for a sponsor is over with the request.
            let over = ask.is_some_and(|a| a.state == AskState::Open && a.past(now));
            let asked = !there && !over && self.db.placing_asked_at(&community, post)?.is_some();
            // Of one that was there before, the owner decides by itself.
            let sponsor = match state == PlacedState::Waiting && sponsored.contains(&community) {
                true => self.sponsored_unasked(&community, post, now)?,
                false => None,
            };
            let (state, why, until_ms) = match (asked, state) {
                // It doesn't go by itself, so it still needs somebody: the
                // owner.
                (true, _) if sponsor.is_some() => {
                    (PlacedState::Waiting, Some(NotPlacedYet::NeedsSponsor), None)
                }
                (true, _) => (
                    PlacedState::Waiting,
                    Some(self.not_placed_yet(&community, Some(post), now)?),
                    None,
                ),
                (false, PlacedState::Waiting) if ask.is_some() || sponsor.is_some() => {
                    (PlacedState::NotThere, None, None)
                }
                // Somebody else's placement of it, which the thread has too.
                (false, PlacedState::Waiting) => continue,
                // It takes somebody to put it there again.
                (false, state @ (PlacedState::TakenOut | PlacedState::TooFew))
                    if self.not_placed_yet(&community, Some(post), now)?
                        == NotPlacedYet::NeedsSponsor =>
                {
                    (state, Some(NotPlacedYet::NeedsSponsor), until_ms)
                }
                (false, state) => (state, None, until_ms),
            };
            all.push(PlacedIn {
                name: self.community_name(&community)?,
                community,
                state,
                why,
                until_ms,
                paused,
                ask: ask.map(|ask| self.ask_info(ask)).transpose()?,
                sponsored_by: match sponsor {
                    Some(who) => Some(self.person_there(&community, &who)?),
                    None => None,
                },
            });
        }
        all.sort_by(|a, b| {
            (&a.name, a.community.as_bytes()).cmp(&(&b.name, b.community.as_bytes()))
        });
        Ok(all)
    }
}
