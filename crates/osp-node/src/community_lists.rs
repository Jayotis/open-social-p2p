//! What the owner's app is shown of the communities they subscribe to (Doc
//! 46, R1 to R3): a list of posts, a thread a page at a time, and what a
//! community says of itself. All of it is read from what this node holds.
//!
//! **A page of a thread** is the answers to one thing, the post or a reply,
//! each with the first few under it, [`LEVELS`] deep. It never holds more
//! than [`MAX_THREAD_ROWS`] replies, however wide or deep the thread is:
//! what's left out is counted beside the reply it's under, and the app asks
//! for it there.
//!
//! **A community's files** are opened by the community's own way ([`Core::
//! open_community_file`]). The way an ordinary post's file is opened asks
//! the nodes of people the owner follows, from this node's own address,
//! and would tell them what the owner looks at. So a file that only
//! communities' posts name here never goes that way, whoever asks for it.

use std::collections::HashMap;

use anyhow::{Context, Result, bail, ensure};
use osp_proto::{
    BlobHash, CommunityBody, ObjectId, Payload, PublicKey,
    community::{CommunityId, thread_id},
    rpc::{
        CommunityAboutInfo, CommunityPerson, CommunityPost, CommunityReply, CommunityThreadPage,
        MAX_POSTS_PAGE, MAX_THREAD_ROWS, NotShown, PostOrder, PostPlace, Reactions, ReplyOrder,
        ReplyPlace, SubscriptionState,
    },
};
use tracing::debug;

use crate::{
    community_opened::OPENED_TIME,
    db::{
        community_lists::{COUNTED, Head, Shown, Under},
        community_threads, now_ms,
    },
    node::Core,
};

/// Posts looked at in one reading of the store.
const HEADS: usize = 64;
/// Answers on a page to what it's about.
const ANSWERS: usize = 20;
/// Answers under each of those, and under each of these, that come along.
const FIRST: usize = 3;
/// How deep a page goes.
const LEVELS: u32 = 4;
/// How often opening a file tries for it before the app is told it didn't
/// come. Other files opened earlier are fetched first, two at a time.
const OPEN_TRIES: usize = 3;

/// What the app is told of a file that didn't come.
const NOT_HERE_NOW: &str = "no node that has this file could send it just now";

/// People's names and pictures, each looked up once a page.
#[derive(Default)]
struct Names(HashMap<(CommunityId, PublicKey), (Option<String>, Option<BlobHash>)>);

/// A reply in a page, before its words for the app.
struct Line {
    row: Shown,
    depth: u32,
    answers: u32,
    left: u32,
}

impl Core {
    /// The owner's subscription to `community`, past its check: what there
    /// has to be for anything of it to be shown.
    fn subscribed_here(&self, community: &CommunityId) -> Result<()> {
        let state = self.db.subscription(community)?.map(|s| s.state);
        ensure!(state.is_some(), "you aren't subscribed to that community");
        ensure!(
            state != Some(SubscriptionState::Checking),
            "that community is still being checked here"
        );
        Ok(())
    }

    /// A page of posts of `community`, or of every community subscribed to
    /// (R1), and where the next page begins. A post the owner blocked, or
    /// whose author they did, isn't among them, nor one the project's hide
    /// list holds, nor one that waits for two members' nodes past its time.
    /// One its author deleted or took out is, while there are replies.
    pub(crate) async fn community_posts(
        &self,
        community: Option<&CommunityId>,
        order: PostOrder,
        after: Option<PostPlace>,
        limit: u32,
    ) -> Result<(Vec<CommunityPost>, Option<PostPlace>)> {
        if let Some(community) = community {
            self.subscribed_here(community)?;
        }
        let limit = limit.clamp(1, MAX_POSTS_PAGE) as usize;
        let mut names = Names::default();
        let mut posts: Vec<CommunityPost> = Vec::new();
        let mut last = None;
        let mut at = after;
        loop {
            let heads = self.db.thread_heads(community, order, at.as_ref(), HEADS)?;
            let whole = heads.len() < HEADS;
            for head in heads {
                let place = head.place(order);
                at = Some(place.clone());
                let post = self.community_post(&head, &mut names).await?;
                let listed = match post.not_shown {
                    None => true,
                    Some(NotShown::Deleted | NotShown::Withdrawn) => {
                        post.replies > 0 && !self.db.account_blocked(&head.author)?
                    }
                    Some(_) => false,
                };
                if !listed {
                    continue;
                }
                if posts.len() == limit {
                    return Ok((posts, last));
                }
                posts.push(post);
                last = Some(place);
            }
            if whole {
                return Ok((posts, None));
            }
        }
    }

    /// A post as it's shown, or why it isn't.
    async fn community_post(&self, head: &Head, names: &mut Names) -> Result<CommunityPost> {
        let (community, thread) = (&head.community, &head.thread);
        let state = self.db.post_state(community, &head.post, &head.author)?;
        let placed = match state {
            Some(community_threads::PostState::Shown) => self.db.placed_post(head)?,
            _ => None,
        };
        let confirmed = placed.as_ref().is_some_and(|(_, confirmed)| *confirmed);
        let mut item = None;
        let not_shown = match (&placed, state) {
            (Some((post, _)), _) => match self.db.post_not_shown(post)? {
                Some(why) => Some(why),
                None => {
                    let mut shown = self
                        .feed_item(post)
                        .await?
                        .context("what was placed isn't a post")?;
                    if shown.actor_name.is_none() {
                        shown.actor_name = self.shown_name(community, &head.author, names).await?.0;
                    }
                    item = Some(shown);
                    None
                }
            },
            (None, Some(community_threads::PostState::Deleted)) => Some(NotShown::Deleted),
            (None, Some(community_threads::PostState::Withdrawn)) => Some(NotShown::Withdrawn),
            (None, _) => Some(NotShown::Unconfirmed),
        };
        let (replies, new_replies) = self.db.thread_counts(community, thread)?;
        let reading = self.thread_reading(community, thread)?;
        let now = now_ms();
        Ok(CommunityPost {
            community: *community,
            community_name: self.community_name(community)?,
            post: head.post,
            author: head.author,
            placed_ms: head.placed_ms,
            item,
            not_shown,
            confirmed,
            closed_ms: self
                .db
                .closing_end(community, thread)?
                .filter(|l| l.kind == osp_proto::closing::ClosingKind::Closure)
                .map(|l| l.published_ms)
                .filter(|ms| *ms <= now),
            replies,
            new_replies,
            may_lack: reading.look_for_more() || replies >= COUNTED,
            talk_ms: head.talk_ms,
        })
    }

    /// A page of the thread `post` starts in `community` (R3).
    pub(crate) async fn community_thread_page(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        under: Option<ObjectId>,
        order: ReplyOrder,
        after: Option<ReplyPlace>,
    ) -> Result<CommunityThreadPage> {
        self.subscribed_here(community)?;
        let thread = thread_id(community, post);
        // First, so that what comes while the page is read is new next time.
        let upto = self.db.newest_record_seq()?;
        let mut names = Names::default();
        let mut shown = None;
        for head in self.db.heads_of(community, &thread)? {
            let post = self.community_post(&head, &mut names).await?;
            if post.not_shown.is_none() {
                shown = Some(post);
                break;
            }
            shown.get_or_insert(post);
        }
        let shown = shown.context("this node doesn't hold that post in this community")?;
        let looked = self.db.thread_looked(community, &thread)?;

        // What a page under a reply stands under, from the top down.
        let mut above = Vec::new();
        let mut above_more = false;
        let mut at = under;
        while let Some(id) = at {
            if above.len() == MAX_THREAD_ROWS {
                above_more = true;
                break;
            }
            let row = self
                .db
                .shown_reply(community, &thread, &id)?
                .context("this node doesn't hold that reply")?;
            at = row.parent;
            above.push(row);
        }
        above.reverse();

        let top = match &under {
            Some(reply) => Under::Reply(reply),
            None => Under::Post(community, &thread),
        };
        let direct = self.db.replies_under(
            top,
            order,
            after.as_ref().map(|a| (a.ms, &a.reply)),
            ANSWERS + 1,
        )?;
        let mut lines = Vec::new();
        let mut last = None;
        let mut next = None;
        for (n, row) in direct.into_iter().enumerate() {
            if n == ANSWERS || lines.len() >= MAX_THREAD_ROWS {
                next = last;
                break;
            }
            last = Some(ReplyPlace {
                ms: row.published_ms,
                reply: row.id,
            });
            self.with_answers(row, 0, order, &mut lines)?;
        }

        let mut replies = Vec::with_capacity(lines.len());
        for line in lines {
            replies.push(
                self.community_reply_shown(community, line, looked, &mut names)
                    .await?,
            );
        }
        let mut stands_under = Vec::with_capacity(above.len());
        for (depth, row) in above.into_iter().enumerate() {
            let answers = self.db.count_answers(Under::Reply(&row.id))?;
            let line = Line {
                row,
                depth: depth as u32,
                answers,
                left: 0,
            };
            stands_under.push(
                self.community_reply_shown(community, line, looked, &mut names)
                    .await?,
            );
        }
        Ok(CommunityThreadPage {
            reactions: match shown.not_shown {
                None => self.db.reactions(Under::Post(community, &thread))?,
                Some(_) => Reactions::default(),
            },
            post: shown,
            above: stands_under,
            above_more,
            replies,
            next,
            reading: self.thread_reading(community, &thread)?,
            upto: upto.max(0) as u64,
            may: self.may_reply(community)?,
        })
    }

    /// Puts `row` on the page, `depth` down, and the first answers under it
    /// after it, while there's room.
    fn with_answers(
        &self,
        row: Shown,
        depth: u32,
        order: ReplyOrder,
        lines: &mut Vec<Line>,
    ) -> Result<()> {
        let id = row.id;
        let answers = self.db.count_answers(Under::Reply(&id))?;
        let at = lines.len();
        lines.push(Line {
            row,
            depth,
            answers,
            left: answers,
        });
        if answers == 0 || depth + 1 >= LEVELS {
            return Ok(());
        }
        for answer in self
            .db
            .replies_under(Under::Reply(&id), order, None, FIRST)?
        {
            if lines.len() >= MAX_THREAD_ROWS {
                break;
            }
            lines[at].left = lines[at].left.saturating_sub(1);
            self.with_answers(answer, depth + 1, order, lines)?;
        }
        Ok(())
    }

    async fn community_reply_shown(
        &self,
        community: &CommunityId,
        line: Line,
        looked: Option<i64>,
        names: &mut Names,
    ) -> Result<CommunityReply> {
        let Line {
            row,
            depth,
            answers,
            left,
        } = line;
        let own = row.author == self.signer.identity();
        let waiting = own && row.not_shown.is_none() && self.db.nobody_read(community, &row.id)?;
        // Nothing says who wrote what somebody took back, or who it is that
        // the owner doesn't want to read.
        let (author_name, author_picture) = match row.not_shown {
            None => self.shown_name(community, &row.author, names).await?,
            Some(_) => (None, None),
        };
        Ok(CommunityReply {
            reactions: match row.not_shown {
                None => self.db.reactions(Under::Reply(&row.id))?,
                Some(_) => Reactions::default(),
            },
            reply: row.id,
            parent: row.parent,
            author: row.author,
            author_name,
            author_picture,
            own,
            published_ms: row.published_ms,
            text: row.text,
            not_shown: row.not_shown,
            is_new: !own && looked.is_some_and(|seen| row.seq > seen),
            waiting,
            depth,
            answers,
            answers_left: left,
        })
    }

    /// The name and picture `actor` is shown by in `community`.
    async fn shown_name(
        &self,
        community: &CommunityId,
        actor: &PublicKey,
        names: &mut Names,
    ) -> Result<(Option<String>, Option<BlobHash>)> {
        let key = (*community, *actor);
        if let Some(known) = names.0.get(&key) {
            return Ok(known.clone());
        }
        let name = self.community_person_name(community, actor)?;
        let picture = match self.db.icon_of(actor)? {
            Some((blob, _)) if name.is_some() && self.store.has(&blob).await? => Some(blob),
            _ => None,
        };
        names.0.insert(key, (name.clone(), picture));
        Ok((name, picture))
    }

    /// The name `actor` gives themselves, from the newest profile this node
    /// holds of them: of someone the owner follows or found, or one that was
    /// passed on in a community. Not checked.
    ///
    /// What was passed on in another community doesn't name them here. Who
    /// they show themselves to is a community's matter (ADR 0047, amended
    /// 2027-01-01): somebody who posted in Night Sky and only reacts in
    /// Gardeners was told there that others see their ID.
    fn community_person_name(
        &self,
        community: &CommunityId,
        actor: &PublicKey,
    ) -> Result<Option<String>> {
        if self.db.profile(actor)?.is_none() && !self.db.profile_may_go(community, actor)? {
            return Ok(None);
        }
        Ok(self
            .db
            .newest_author_profile(actor)?
            .and_then(|(profile, _)| match profile.stored_payload() {
                Ok(Payload::Person(person)) => Some(crate::trust::plain(&person.name)),
                _ => None,
            })
            .filter(|name| !name.trim().is_empty()))
    }

    /// The owner looked at the thread as it was at `upto`.
    pub(crate) fn community_thread_looked(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        upto: u64,
    ) -> Result<()> {
        self.subscribed_here(community)?;
        self.db.note_looked(
            community,
            &thread_id(community, post),
            i64::try_from(upto).unwrap_or(i64::MAX),
            now_ms(),
        )
    }

    /// What `community` says of itself, and since when this node keeps its
    /// replies (R2).
    pub(crate) fn community_about(&self, community: &CommunityId) -> Result<CommunityAboutInfo> {
        self.subscribed_here(community)?;
        let (founders, rules) = self.founding_words(community)?;
        Ok(CommunityAboutInfo {
            community: *community,
            name: self.community_name(community)?,
            founded_ms: self.db.community_founded_ms(community)?,
            founders: founders
                .into_iter()
                .map(|actor| {
                    Ok(CommunityPerson {
                        name: self.community_person_name(community, &actor)?,
                        actor,
                    })
                })
                .collect::<Result<_>>()?,
            rules,
            discussion: self.discussion_kept(community)?,
            profile: self.db.shows_profile(community, &self.signer.identity())?,
        })
    }

    /// The founders a founding record names, or the founding members where
    /// it names none, and the rules in it, as plain text.
    #[cfg(feature = "community-fixtures")]
    fn founding_words(&self, community: &CommunityId) -> Result<(Vec<PublicKey>, String)> {
        let Some(founding) = self.db.community_record(&community.founding())? else {
            return Ok(Default::default());
        };
        let Payload::Community(record) = founding.stored_payload()? else {
            return Ok(Default::default());
        };
        Ok(match record.body {
            CommunityBody::FixtureFounding(f) => (
                match f.founders.is_empty() {
                    true => f.members,
                    false => f.founders,
                },
                f.rules
                    .lines()
                    .map(crate::trust::plain)
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            _ => Default::default(),
        })
    }

    /// Only fixtures found communities so far: a release build reads none.
    #[cfg(not(feature = "community-fixtures"))]
    fn founding_words(&self, _community: &CommunityId) -> Result<(Vec<PublicKey>, String)> {
        let _ = CommunityBody::kind;
        Ok(Default::default())
    }

    /// Opens `blob`, a file that only `community`'s posts name here, for
    /// the owner, who waits for it: noted as opened, and fetched now, by
    /// the way a round fetches such a file (ADR 0047, the route's
    /// correction). Peers are asked from the viewing endpoint for the
    /// files the owner opened, never from this node's own address.
    ///
    /// It takes its turn with the rounds, so nothing is fetched twice, and
    /// it waits for a round that's going. Files opened before it come
    /// first, so it tries a few times.
    pub(crate) async fn open_community_file(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<u64> {
        self.db.note_community_opened(community, blob, now_ms())?;
        for _ in 0..OPEN_TRIES {
            let _turn = self.pulling_communities.lock().await;
            if let Some(size) = self.store.stored_size(blob).await? {
                return Ok(size);
            }
            let mut time = OPENED_TIME;
            if let Err(e) = self.opened_round(community, &[], &mut time).await {
                debug!("asking about a file just opened: {e:#}");
            }
            let mut budget = self.community_budget(now_ms())?;
            self.fetch_community_files(community, &mut budget).await?;
            if let Some(size) = self.store.stored_size(blob).await? {
                return Ok(size);
            }
            if !self.db.subscription_active(community)? {
                break;
            }
        }
        bail!("{NOT_HERE_NOW}")
    }
}
