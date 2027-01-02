//! The owner's replies (ADR 0049, 6.2): signing one, taking it back, and
//! reading a thread as this node holds it.
//!
//! Kim answers Bob's post in Gardeners, or a reply under it. Her node
//! signs a small record that commits to her text, with a fresh salt, and
//! keeps the text beside it. It names her declaration, and what lets it
//! carry text: nothing, and then it's emoji only; the one voucher a
//! member's node signed for hers; or what shows her a recognized member.
//! She doesn't choose that. Her node reads it from the records it holds.
//!
//! Her node signs within the limits every node enforces on what it takes
//! in (6.0e), so every honest node holds the same replies of hers: a
//! hundred a day, ten of them at most before she's a recognized member,
//! and dated no earlier than the reply she answers.

use std::fmt;

use anyhow::{Context, Result, bail, ensure};
use osp_proto::{
    ObjectId, Payload,
    community::{CommunityBody, CommunityDelete, CommunityId, CommunityRecord, thread_id},
    reply::{
        AHEAD_MS, NEWCOMER_REPLIES_A_DAY, REPLIES_A_DAY, Reply, ReplyFacts, ReplyText, SALT_BYTES,
        Standing,
    },
    rfc3339_from_ms,
    rpc::{MayReply, NoReply, SubscriptionState, ThreadReply},
    standing::DAY_MS,
};
use tracing::info;

use crate::{
    community::{NO_ROOM_FOR_OWN, Received},
    db::{community::Came, community_lists::Under, now_ms},
    node::Core,
};

/// What the owner is told when text isn't open to them yet.
const EMOJI_ONLY: &str = "your reply can be emoji for now: text opens once a member's node \
     has vouched for yours";

/// What the owner is told at the day's limit: every node holds a hundred
/// of a day's replies from one identity, and of them ten that aren't a
/// recognized member's.
const DAY_FULL: &str = "that's today's replies in this community: ten a day until you're \
     a recognized member, and a hundred a day in all";

/// Why the owner's reply isn't signed: by name for the app, and in words
/// for the command line.
#[derive(Debug)]
pub(crate) struct Unsigned {
    pub why: NoReply,
    pub again_ms: Option<i64>,
    words: String,
}

impl Unsigned {
    fn new(why: NoReply, words: impl Into<String>) -> Self {
        Self {
            why,
            again_ms: None,
            words: words.into(),
        }
    }
}

impl fmt::Display for Unsigned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words)
    }
}

impl std::error::Error for Unsigned {}

/// A salt as the phone writes it.
fn salt_bytes(hex: &str) -> Result<[u8; SALT_BYTES]> {
    data_encoding::HEXLOWER_PERMISSIVE
        .decode(hex.as_bytes())
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .with_context(|| format!("a reply's salt is {SALT_BYTES} bytes in hexadecimal"))
}

/// The date of a reply written at `now` by somebody whose newest one there
/// has the date `last`: after it, unless that's so far ahead that no other
/// node took it, as of a clock that was wrong.
fn dated(now: i64, last: Option<i64>) -> i64 {
    match last {
        Some(last) if last <= now + AHEAD_MS => now.max(last + 1),
        _ => now,
    }
}

/// When the UTC day of `ms` ends.
fn day_ends(ms: i64) -> i64 {
    (ms.div_euclid(DAY_MS) + 1) * DAY_MS
}

impl Core {
    /// The owner answers in the thread `post` starts in `community`: the
    /// post itself, or the reply `parent`. Everything a receiving node
    /// checks is checked first, so the owner is told at once why not.
    ///
    /// Asked for again with the same `salt` and text, it's the reply that
    /// was signed then: the phone didn't hear of it. So is a reaction they
    /// have there already.
    pub(crate) fn community_reply(
        &self,
        community: &CommunityId,
        post: ObjectId,
        parent: Option<ObjectId>,
        text: String,
        salt: Option<&str>,
    ) -> Result<ObjectId> {
        let me = self.signer.identity();
        let declaration = self
            .db
            .subscription(community)?
            .and_then(|s| s.declaration)
            .ok_or_else(|| {
                Unsigned::new(
                    NoReply::NotActive,
                    "you aren't subscribed to this community",
                )
            })?;
        let thread = thread_id(community, &post);
        let given = salt.map(salt_bytes).transpose()?;
        let under = match &parent {
            Some(parent) => Under::Reply(parent),
            None => Under::Post(community, &thread),
        };
        if let Some(said) = match given {
            Some(salt) => self.db.said_with(community, &me, under, &salt, &text)?,
            None => None,
        } {
            return Ok(said);
        }
        if let Some(there) = self.db.own_reaction(under, &text)? {
            return Ok(there);
        }
        ensure!(
            self.db.thread_shown(community, &thread)?,
            Unsigned::new(
                NoReply::NoPost,
                "this node doesn't show that post as a thread of the community"
            )
        );
        // Dated now, and no earlier than the reply it answers (6.2), nor
        // than their own before it: what they said last of their profile is
        // what counts (ADR 0047, amended 2027-01-01).
        let mut published_ms = dated(now_ms(), self.db.newest_reply_ms(community, &me)?);
        if let Some(parent) = &parent {
            let above = self.db.held_reply(parent)?.ok_or_else(|| {
                Unsigned::new(
                    NoReply::NoParent,
                    "this node doesn't hold the reply you're answering",
                )
            })?;
            ensure!(
                above.thread == thread.to_string(),
                "the reply you're answering is in another thread"
            );
            published_ms = published_ms.max(above.published_ms);
        }
        // A moderator closed it (6.3): every node would let the reply go.
        ensure!(
            !self.db.thread_closed_at(community, &thread, published_ms)?,
            Unsigned::new(NoReply::Closed, "that thread is closed")
        );
        // The day's two counts, by what this reply will stand on (6.0e):
        // becoming a member during the day starts neither over.
        let (basis, standing) = self.db.reply_basis(community, &me, published_ms)?;
        ensure!(
            self.db
                .reply_day_has_place(community, &me, published_ms, standing)?,
            Unsigned {
                again_ms: Some(day_ends(published_ms)),
                ..Unsigned::new(NoReply::DayFull, DAY_FULL)
            }
        );
        let profile = self.db.profile_answer(community)? == Some(true);
        // Never one salt for two texts: a reply taken back is hidden by it.
        let salt = match given {
            Some(salt) if !self.db.salt_used(community, &me, &salt)? => salt,
            _ => {
                let mut salt = [0u8; SALT_BYTES];
                getrandom::fill(&mut salt)
                    .map_err(|e| anyhow::anyhow!("no random bytes for a reply's salt: {e}"))?;
                salt
            }
        };
        let beside = ReplyText::new(salt, text);
        let record = CommunityRecord {
            actor: me,
            published: rfc3339_from_ms(published_ms as u64),
            community: Some(*community),
            body: CommunityBody::Reply(Reply {
                thread,
                parent,
                declaration,
                basis,
                text: beside.hash()?,
                profile,
            }),
        };
        let obj = self.signer.sign(&Payload::Community(record.clone()))?;
        let facts = ReplyFacts::of(obj.id(), &record).context("unreachable: a reply")?;
        if let Err(e) = facts.carries(&beside, standing) {
            match standing {
                Standing::Newcomer => bail!(Unsigned::new(NoReply::EmojiOnly, EMOJI_ONLY)),
                _ => bail!(Unsigned::new(NoReply::Length, format!("{e:#}"))),
            }
        }
        match self.receive_community_beside(&obj, Some(&Came::Text(beside)), None, None)? {
            Received::Stored { .. } | Received::Had => {}
            Received::NoRoom { .. } => bail!(Unsigned::new(NoReply::NoRoom, NO_ROOM_FOR_OWN)),
            Received::NotHeld { why } => bail!("the reply wasn't kept: {why}"),
            other => bail!("the reply wasn't stored: {other:?}"),
        }
        info!(%community, reply = %obj.id().fmt_short(), "replied");
        Ok(obj.id())
    }

    /// What the owner may write in `community` now, for the app to say
    /// before they try. It's checked again when they do.
    pub(crate) fn may_reply(&self, community: &CommunityId) -> Result<MayReply> {
        let (me, now) = (self.signer.identity(), now_ms());
        let active = self
            .db
            .subscription(community)?
            .is_some_and(|s| s.state == SubscriptionState::Active);
        let (_, standing) = self.db.reply_basis(community, &me, now)?;
        let held = self.db.replies_that_day(community, &me, now)?;
        let (a_day, left) = match standing.member() {
            true => (REPLIES_A_DAY, REPLIES_A_DAY.saturating_sub(held.all)),
            false => (
                NEWCOMER_REPLIES_A_DAY,
                NEWCOMER_REPLIES_A_DAY
                    .saturating_sub(held.newcomers)
                    .min(REPLIES_A_DAY.saturating_sub(held.all)),
            ),
        };
        Ok(MayReply {
            active,
            text: standing != Standing::Newcomer,
            left: left as u32,
            a_day: a_day as u32,
            day_ends_ms: day_ends(now),
            close: active && self.db.may_close(community, &me, now)?,
            profile: self.db.shows_profile(community, &me)?,
        })
    }

    /// The owner takes back their reply `reply`: its text and salt go here
    /// now, and on every node that hears of the delete. The record stays.
    pub(crate) fn community_reply_delete(
        &self,
        community: &CommunityId,
        reply: ObjectId,
    ) -> Result<()> {
        let held = self
            .db
            .held_reply(&reply)?
            .context("this node doesn't hold that reply")?;
        ensure!(
            held.author == self.signer.identity(),
            "only its author takes a reply back"
        );
        self.sign_community(
            community,
            CommunityBody::Delete(CommunityDelete::own(reply)),
        )?;
        Ok(())
    }

    /// The replies this node holds in the thread `post` starts in
    /// `community`, oldest first, and what it keeps of the thread (6.0h).
    pub(crate) fn community_thread(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<(Vec<ThreadReply>, osp_proto::rpc::ThreadReading)> {
        let thread = thread_id(community, post);
        let replies = self
            .db
            .thread_replies(community, &thread)?
            .into_iter()
            .map(|r| ThreadReply {
                reply: r.id,
                parent: r.parent,
                author: r.author,
                published_ms: r.published_ms,
                standing: r.standing,
                text: r.text,
            })
            .collect();
        Ok((replies, self.thread_reading(community, &thread)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kim answers a reply dated nine minutes ahead, so hers is too. What
    /// she writes next says what she thinks now, and has to be the newer.
    #[test]
    fn a_reply_is_dated_after_its_authors_last() {
        let now = 1_767_225_600_000;
        assert_eq!(dated(now, None), now);
        assert_eq!(dated(now, Some(now - 1)), now);
        assert_eq!(dated(now, Some(now)), now + 1);
        let ahead = now + 9 * 60_000;
        assert_eq!(dated(now, Some(ahead)), ahead + 1);
        let wrong = now + 365 * DAY_MS;
        assert_eq!(dated(now, Some(wrong)), now);
    }
}
