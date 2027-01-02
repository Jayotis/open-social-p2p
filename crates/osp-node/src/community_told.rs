//! What the owner is told of their communities in Activity (ADR 0048 §5.7;
//! Doc 39, decisions 67 and 69; Doc 46, R8): what needs them, changes what
//! they may do, or answers them, each once, in the inbox they already have.
//! Kim is told when:
//!
//! - Bob, a moderator, recognizes her as a Writer: an offer she can accept.
//! - She's become a member of Gardeners, by what her node did there.
//! - Gardeners stopped arriving, and she hadn't paused it: her node has no
//!   room for it, or has had no node to pull it from for 2 hours.
//! - Her node stopped sending her leaving of Gardeners: nobody confirmed
//!   it, or 1 or 2 nodes did.
//!
//! - Somebody answered her post or a reply of hers there, in words or with a
//!   reaction: one entry for each thing answered, with how many people did.
//! - Bob sponsored her post, or didn't take it on.
//! - Her post has been there for a day, and too few members' nodes saw it.
//!
//! And Bob, that members suggested Lee as a Writer, and that Kim asks him to
//! sponsor a post. Hosting, syncing, vouching, and a membership that renews
//! by itself are silent: they show where she looks for them, never here. So
//! do new posts, and what others say to each other.
//!
//! An app gets these only if it asks for them, since one from before can't
//! read a page with one, and since nothing of communities shows while the
//! Front Page is switched off. `db::community_told` notes them.

use std::collections::HashMap;

use anyhow::Result;
use iroh::PublicKey;
use osp_proto::{
    CommunityBody, ObjectId,
    community::{CommunityId, CommunityRecord, ThreadId, thread_id},
    rpc::{
        ActivityPerson, ActivityWhat, AskStanding, BlockTarget, CommunityAnswered,
        CommunityLeaving, LeavingState, MAX_ACTIVITY_NAMES, StoppedBy, SubscriptionState,
    },
    writer::NominationFacts,
};

use crate::{
    activity::{Counts, Shown, start_of},
    db::{
        activity::{ABOUT_COMMUNITIES, ANSWERED, ActivityRow, REACTED},
        community_leads::TOLD_AFTER_MS,
        community_lists::Under,
        membership_outbox::Delivery,
        now_ms,
        subscriptions::Subscription,
    },
    node::Core,
    trust::plain,
};

/// What of the owner's was answered: their post, or their reply in its
/// thread.
struct Answered {
    post: ObjectId,
    reply: Option<ObjectId>,
}

impl Answered {
    /// As the key of its entry names it (`db::activity::answered_key`).
    fn of(about: &str) -> Option<Self> {
        let (post, reply) = match about.split_once(':') {
            Some((post, reply)) => (post, Some(reply)),
            None => (about, None),
        };
        Some(Self {
            post: post.parse().ok()?,
            reply: reply.map(|r| r.parse()).transpose().ok()?,
        })
    }

    fn thread(&self, community: &CommunityId) -> ThreadId {
        thread_id(community, &self.post)
    }

    fn under<'a>(&'a self, community: &'a CommunityId, thread: &'a ThreadId) -> Under<'a> {
        match &self.reply {
            Some(reply) => Under::Reply(reply),
            None => Under::Post(community, thread),
        }
    }
}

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
                self.db.note_not_confirmed(&community, &owner, now)?;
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
    /// `community:` (`db::activity`). `latest` is the last answer noted, of
    /// an entry of who answered the owner.
    pub(crate) fn community_entry(&self, key: &str, latest: Option<&str>) -> Result<Shown> {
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
                        moderator: self.person_told(&community, offer.moderator)?,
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
                        subject: self.person_told(&community, subject)?,
                        recognized,
                    }),
                    None => self.not_found(&community)?,
                }
            }
            ANSWERED | REACTED => {
                let reacted = kind == REACTED;
                match self.answered(community, community_name, about, reacted, latest)? {
                    Some(told) if reacted => Shown::Says(ActivityWhat::CommunityReacted(told)),
                    Some(told) => Shown::Says(ActivityWhat::CommunityReplied(told)),
                    // Let go for room, say. What comes back isn't told anew,
                    // so the entry waits for it.
                    None => Shown::Quiet,
                }
            }
            "asked" => self.asked_entry(community, community_name, about, now)?,
            "sponsor" => self.sponsor_entry(community, community_name, about, now)?,
            "unconfirmed" => {
                let Ok(placement) = about.parse::<ObjectId>() else {
                    return Ok(Shown::Gone);
                };
                match self.db.not_confirmed(&community, &owner, &placement, now)? {
                    Some((post, until_ms)) => Shown::Says(ActivityWhat::PostNotConfirmed {
                        community,
                        community_name,
                        post,
                        until_ms,
                    }),
                    None => self.not_found(&community)?,
                }
            }
            // Subscribed again: it goes out again with that, or is settled.
            _ => Shown::Gone,
        })
    }

    /// Whether the entry `row` counts, if it's of who answered the owner: no
    /// more is read than that takes. None for any other.
    pub(crate) fn answer_counts(&self, row: &ActivityRow) -> Result<Option<Counts>> {
        let Some((kind, rest)) = row
            .key
            .strip_prefix(ABOUT_COMMUNITIES)
            .and_then(|key| key.split_once(':'))
            .filter(|(kind, _)| [ANSWERED, REACTED].contains(kind))
        else {
            return Ok(None);
        };
        let here = match rest.split_once(':') {
            Some((community, about)) => {
                let (community, about) = (community.parse().ok(), Answered::of(about));
                community.zip(about)
            }
            None => None,
        };
        let Some((community, about)) = here else {
            return Ok(Some(Counts::Gone));
        };
        if self.db.subscription(&community)?.is_none() {
            return Ok(Some(Counts::Gone));
        }
        let (thread, latest) = (about.thread(&community), row.latest.as_deref());
        let under = about.under(&community, &thread);
        Ok(Some(
            match self.db.is_answered(under, kind == REACTED, latest)? {
                true => Counts::Yes,
                false => Counts::No,
            },
        ))
    }

    /// Who answered what `about` names, the owner's post or a reply of
    /// theirs under it. None if nobody's answer is shown now.
    fn answered(
        &self,
        community: CommunityId,
        community_name: Option<String>,
        about: &str,
        reacted: bool,
        latest: Option<&str>,
    ) -> Result<Option<CommunityAnswered>> {
        let Some(about) = Answered::of(about) else {
            return Ok(None);
        };
        let thread = about.thread(&community);
        let under = about.under(&community, &thread);
        let Some(who) = self.db.answerers(under, reacted, latest)? else {
            return Ok(None);
        };
        let Answered { post, reply } = about;
        // A reaction says nothing by itself, so what it's to is named.
        let text = match (reacted, &reply) {
            (false, _) => Some(start_of(&who.text)),
            (true, Some(reply)) => self.db.own_reply_text(reply)?.map(|t| start_of(&t)),
            (true, None) => self.own_post_text(&post)?,
        };
        Ok(Some(CommunityAnswered {
            count: who.count as u64,
            people: who
                .latest
                .into_iter()
                .take(MAX_ACTIVITY_NAMES)
                .map(|actor| self.person_told(&community, actor))
                .collect::<Result<_>>()?,
            text: text.unwrap_or_default(),
            community,
            community_name,
            post,
            reply,
        }))
    }

    /// That somebody asks the owner to sponsor the post `about` names, for
    /// as long as it's among what they're shown of that
    /// (`Core::sponsor_requests`).
    fn asked_entry(
        &self,
        community: CommunityId,
        community_name: Option<String>,
        about: &str,
        now: i64,
    ) -> Result<Shown> {
        let asked = match about.parse::<ObjectId>() {
            Ok(post) => self.db.asked_about(&community, &post, now)?,
            Err(_) => None,
        };
        Ok(match asked {
            None => Shown::Gone,
            Some(asked) if !self.shows_asked(&asked, now)? => Shown::Quiet,
            Some(asked) => Shown::Says(ActivityWhat::SponsorAsked {
                community,
                community_name,
                post: asked.post,
                author: ActivityPerson {
                    actor: asked.author,
                    name: plain(&asked.person()?.name),
                },
            }),
        })
    }

    /// What came of asking somebody to sponsor the owner's post, both as
    /// `about` names them, or that they sponsored it unasked. Nothing while
    /// the request is open.
    fn sponsor_entry(
        &self,
        community: CommunityId,
        community_name: Option<String>,
        about: &str,
        now: i64,
    ) -> Result<Shown> {
        let Some((Ok(post), Ok(sponsor))) = about
            .split_once(':')
            .map(|(post, sponsor)| (post.parse::<ObjectId>(), sponsor.parse::<PublicKey>()))
        else {
            return Ok(Shown::Gone);
        };
        if self.placeable(&post).is_err() {
            return Ok(Shown::Gone); // Deleted since.
        }
        if self.blocked(sponsor)? {
            return Ok(Shown::Quiet);
        }
        // Whether they sponsored it, in the last 14 days: only then is it
        // looked at whether that can place it.
        let sponsored = self.db.sponsored_by(&community, &post, &sponsor, now)?;
        let waits = sponsored && self.sponsored_unasked(&community, &post, now)? == Some(sponsor);
        let me = self.signer.identity();
        let there = sponsored && self.db.stands_in(&community, &post, &me)?.is_some();
        let asked = match self.db.ask_of(&community, &post, &sponsor)? {
            Some(ask) => Some(self.ask_info(&ask)?.state),
            None => None,
        };
        let answer = match asked {
            // Whatever they had said before.
            _ if waits || there => AskStanding::Sponsored,
            Some(AskStanding::OnItsWay | AskStanding::Asked | AskStanding::Unknown) => {
                return Ok(Shown::Quiet);
            }
            Some(end) => end,
            // They sponsored it, and what makes them a Writer is still being
            // checked here, say.
            None if sponsored => return Ok(Shown::Quiet),
            None => return self.not_found(&community),
        };
        Ok(Shown::Says(ActivityWhat::SponsorAnswered {
            sponsor: self.person_told(&community, sponsor)?,
            community,
            community_name,
            post,
            answer,
            waits,
        }))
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

    /// `actor`, as they're named in `community`: without a name if nobody
    /// passed theirs on there and the owner doesn't know them otherwise
    /// (`Core::community_person`). Not checked.
    fn person_told(&self, community: &CommunityId, actor: PublicKey) -> Result<ActivityPerson> {
        Ok(ActivityPerson {
            actor,
            name: (self.community_person_name(community, &actor)?).unwrap_or_default(),
        })
    }
}
