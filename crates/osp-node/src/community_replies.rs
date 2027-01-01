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
        NEWCOMER_REPLIES_A_DAY, REPLIES_A_DAY, Reply, ReplyFacts, ReplyText, SALT_BYTES, Standing,
    },
    rfc3339_from_ms,
    rpc::{MayReply, NoReply, ShowsProfile, SubscriptionState, ThreadReply},
    standing::DAY_MS,
};
use tracing::info;

use crate::{
    community::{NO_ROOM_FOR_OWN, Received},
    db::{community::Came, now_ms},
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

/// When the UTC day of `ms` ends.
fn day_ends(ms: i64) -> i64 {
    (ms.div_euclid(DAY_MS) + 1) * DAY_MS
}

impl Core {
    /// The owner answers in the thread `post` starts in `community`: the
    /// post itself, or the reply `parent`. Everything a receiving node
    /// checks is checked first, so the owner is told at once why not.
    pub(crate) fn community_reply(
        &self,
        community: &CommunityId,
        post: ObjectId,
        parent: Option<ObjectId>,
        text: String,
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
        ensure!(
            self.db.thread_shown(community, &thread)?,
            Unsigned::new(
                NoReply::NoPost,
                "this node doesn't show that post as a thread of the community"
            )
        );
        // Dated now, and no earlier than the reply it answers (6.2).
        let mut published_ms = now_ms();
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
        let profile = self.db.shows_profile(community, &me)? == ShowsProfile::Yes;
        let mut salt = [0u8; SALT_BYTES];
        getrandom::fill(&mut salt)
            .map_err(|e| anyhow::anyhow!("no random bytes for a reply's salt: {e}"))?;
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
