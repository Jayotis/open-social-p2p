//! What the owner's app is shown of the communities they subscribe to (Doc
//! 46, R1 to R3): a list of posts, a thread a page at a time, and what a
//! community says of itself. All of it is read from what this node holds.
//!
//! **A page of a thread** is the answers to one thing, the post or a reply,
//! each with the first few under it, [`LEVELS`] deep. It never holds more
//! than [`MAX_THREAD_ROWS`] replies, however wide or deep the thread is,
//! those a page about a reply stands under counted in: what's left out is
//! counted beside the reply it's under, and the app asks for it there.
//!
//! **A community's files** are opened by the community's own way ([`Core::
//! open_community_file`]). The way an ordinary post's file is opened asks
//! the nodes of people the owner follows, from this node's own address,
//! and would tell them what the owner looks at. So a file that only
//! communities' posts name here never goes that way, whoever asks for it.

use std::collections::{BTreeSet, HashMap, HashSet};

use anyhow::{Context, Result, ensure};
use osp_proto::{
    BlobHash, CommunityBody, ObjectId, Payload, PublicKey, SignedObject,
    community::{CommunityId, thread_id},
    rpc::{
        CommunityAboutInfo, CommunityPerson, CommunityPost, CommunityReply, CommunityThreadPage,
        MAX_POSTS_PAGE, MAX_THREAD_ROWS, NotShown, PersonCan, PostOrder, PostPlace, Reactions,
        ReplyOrder, ReplyPlace, SubscriptionState,
    },
};
use tracing::debug;

use crate::{
    community_distribution::ForTheOwner,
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
/// Most replies above a page about a reply, that one among them. The page
/// about the first of them has those above it.
const ABOVE: usize = MAX_THREAD_ROWS / 2;
/// How often opening a file tries for it before the app is told it didn't
/// come. Other files opened earlier are fetched first, two at a time.
const OPEN_TRIES: usize = 3;

/// How often a file the owner waits for is looked at while a round fetches
/// it.
const ON_THE_WAY_CHECK: std::time::Duration = std::time::Duration::from_millis(200);

/// What the app is told of a file that didn't come.
const NOT_HERE_NOW: &str = "no node that has this file could send it just now";

/// What a page says of the people on it, each looked up once: their names
/// and pictures, and what the owner can do about them.
#[derive(Default)]
pub(crate) struct Names {
    shown: HashMap<(CommunityId, PublicKey), (Option<String>, Option<BlobHash>)>,
    can: HashMap<(CommunityId, PublicKey), PersonCan>,
    /// Whom the owner follows.
    follows: Option<HashSet<PublicKey>>,
    /// Whom they've suggested as a Writer in each community, and none where
    /// they can't suggest anybody.
    suggested: HashMap<CommunityId, Option<BTreeSet<PublicKey>>>,
}

/// A post as it's kept beside its placement, and whether that's confirmed.
type Placed = (SignedObject, bool);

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
                let (placed, not_shown) = self.head_state(&head)?;
                // One that isn't listed has nothing counted for it.
                if !matches!(
                    not_shown,
                    None | Some(NotShown::Deleted | NotShown::Withdrawn)
                ) {
                    continue;
                }
                let gone = not_shown.is_some();
                let post = self
                    .community_post(&head, placed, not_shown, &mut names)
                    .await?;
                if gone && post.replies == 0 {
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

    /// The post kept at a thread's head, with whether it's confirmed, and
    /// why the owner isn't shown it, if they aren't.
    fn head_state(&self, head: &Head) -> Result<(Option<Placed>, Option<NotShown>)> {
        use community_threads::PostState;
        let state = self
            .db
            .post_state(&head.community, &head.post, &head.author)?;
        let placed = match state {
            Some(PostState::Shown) => self.db.placed_post(head)?,
            _ => None,
        };
        let why = match (&placed, state) {
            (Some((post, _)), _) => self.db.post_not_shown(post)?,
            (None, Some(PostState::Deleted)) => Some(NotShown::Deleted),
            (None, Some(PostState::Withdrawn)) => Some(NotShown::Withdrawn),
            (None, _) => Some(NotShown::Unconfirmed),
        };
        Ok((placed, why))
    }

    /// A post as it's shown, or why it isn't (`head_state`).
    async fn community_post(
        &self,
        head: &Head,
        placed: Option<Placed>,
        not_shown: Option<NotShown>,
        names: &mut Names,
    ) -> Result<CommunityPost> {
        let (community, thread) = (&head.community, &head.thread);
        let confirmed = placed.as_ref().is_some_and(|(_, confirmed)| *confirmed);
        let item = match (&placed, not_shown) {
            (Some((post, _)), None) => {
                let mut shown = self
                    .feed_item(post)
                    .await?
                    .context("what was placed isn't a post")?;
                if shown.actor_name.is_none() {
                    shown.actor_name = self.shown_name(community, &head.author, names).await?.0;
                }
                for a in &mut shown.attachments {
                    a.still = match &a.attachment.thumbnail {
                        Some(still) => self.store.has(&still.blob).await?,
                        None => false,
                    };
                }
                Some(shown)
            }
            _ => None,
        };
        let (replies, new_replies, more) = self.db.thread_counts(community, thread)?;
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
            paused: !self.db.subscription_active(community)?,
            closed_ms: self
                .db
                .closing_end(community, thread)?
                .filter(|l| l.kind == osp_proto::closing::ClosingKind::Closure)
                .map(|l| l.published_ms)
                .filter(|ms| *ms <= now),
            replies,
            new_replies,
            may_lack: reading.look_for_more() || more,
            talk_ms: head.talk_ms,
            author_can: match not_shown {
                None => self.person_can(community, &head.author, names)?,
                Some(_) => PersonCan::default(),
            },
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
        let head = self
            .db
            .head_of(community, &thread)?
            .context("this node doesn't hold that post in this community")?;
        let (placed, not_shown) = self.head_state(&head)?;
        let shown = self
            .community_post(&head, placed, not_shown, &mut names)
            .await?;
        let looked = self.db.thread_looked(community, &thread)?;

        // What a page under a reply stands under, from the top down.
        let mut above = Vec::new();
        let mut above_more = false;
        let mut at = under;
        while let Some(id) = at {
            if above.len() == ABOVE {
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
        let room = MAX_THREAD_ROWS - above.len();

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
            if n == ANSWERS || lines.len() >= room {
                next = last;
                break;
            }
            last = Some(ReplyPlace {
                ms: row.published_ms,
                reply: row.id,
            });
            self.with_answers(row, 0, order, room, &mut lines)?;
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
    /// after it, while there's `room` for so many lines.
    fn with_answers(
        &self,
        row: Shown,
        depth: u32,
        order: ReplyOrder,
        room: usize,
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
            if lines.len() >= room {
                break;
            }
            // Past what's counted there are more, and not how many.
            if answers < COUNTED {
                lines[at].left = lines[at].left.saturating_sub(1);
            }
            self.with_answers(answer, depth + 1, order, room, lines)?;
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
            author_can: match row.not_shown {
                None => self.person_can(community, &row.author, names)?,
                Some(_) => PersonCan::default(),
            },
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
    pub(crate) async fn shown_name(
        &self,
        community: &CommunityId,
        actor: &PublicKey,
        names: &mut Names,
    ) -> Result<(Option<String>, Option<BlobHash>)> {
        let key = (*community, *actor);
        if let Some(known) = names.shown.get(&key) {
            return Ok(known.clone());
        }
        let name = self.community_person_name(community, actor)?;
        let picture = match self.db.icon_of(actor)? {
            Some((blob, _)) if name.is_some() && self.store.has(&blob).await? => Some(blob),
            _ => None,
        };
        names.shown.insert(key, (name.clone(), picture));
        Ok((name, picture))
    }

    /// What the owner can do about `actor`, whose words they read in
    /// `community`.
    fn person_can(
        &self,
        community: &CommunityId,
        actor: &PublicKey,
        names: &mut Names,
    ) -> Result<PersonCan> {
        let me = self.signer.identity();
        if *actor == me {
            return Ok(PersonCan::default());
        }
        let key = (*community, *actor);
        if let Some(known) = names.can.get(&key) {
            return Ok(*known);
        }
        if names.follows.is_none() {
            names.follows = Some(self.db.follows()?.iter().map(|f| f.actor).collect());
        }
        let followed = names.follows.as_ref().is_some_and(|f| f.contains(actor));
        if !names.suggested.contains_key(community) {
            let may = self.membership_ready(community).is_ok();
            let theirs = match may {
                true => self.db.suggested_by(community, &me, now_ms())?,
                false => None,
            };
            names.suggested.insert(*community, theirs);
        }
        let person = self.community_person(community, actor)?;
        let can = PersonCan {
            profile: person.is_some(),
            follow: !followed && person.is_some_and(|person| !person.nodes.is_empty()),
            suggest: match &names.suggested[community] {
                Some(theirs) => !theirs.contains(actor) && self.db.is_reader(community, actor)?,
                None => false,
            },
        };
        names.can.insert(key, can);
        Ok(can)
    }

    /// The name `actor` gives themselves, as `community_person` has them. Not
    /// checked.
    pub(crate) fn community_person_name(
        &self,
        community: &CommunityId,
        actor: &PublicKey,
    ) -> Result<Option<String>> {
        Ok(self
            .community_person(community, actor)?
            .map(|person| crate::trust::plain(&person.name))
            .filter(|name| !name.trim().is_empty()))
    }

    /// `actor`, by the newest profile this node holds of them: of someone the
    /// owner follows or found, or one that was passed on in `community`.
    /// Nobody the owner blocked.
    ///
    /// What was passed on in another community doesn't name them here. Who
    /// they show themselves to is a community's matter (ADR 0047, amended
    /// 2027-01-01): somebody who posted in Night Sky and only reacts in
    /// Gardeners was told there that others see their ID.
    pub(crate) fn community_person(
        &self,
        community: &CommunityId,
        actor: &PublicKey,
    ) -> Result<Option<osp_proto::Person>> {
        let known = self.db.profile(actor)?.is_some();
        if self.db.account_blocked(actor)?
            || !(known || self.db.profile_may_go(community, actor)?)
        {
            return Ok(None);
        }
        Ok(self
            .db
            .newest_author_profile(actor)?
            .and_then(|(profile, _)| match profile.stored_payload() {
                Ok(Payload::Person(person)) => Some(person),
                _ => None,
            }))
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
            tells_replies: Some(self.db.tells_replies(community)?),
        })
    }

    /// The owner wants Activity to tell of replies to them in `community`, or
    /// not.
    pub(crate) fn tell_replies(&self, community: &CommunityId, on: bool) -> Result<()> {
        self.subscribed_here(community)?;
        self.db.set_tells_replies(community, on)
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

    /// Opens `blob`, a file of one of `community`'s posts, for the owner,
    /// who waits for it: noted as opened, and fetched now if it isn't here,
    /// by the way a round fetches such a file (ADR 0047, the route's
    /// correction). Peers are asked from the viewing endpoint for the files
    /// the owner opened, never from this node's own address, and nobody
    /// outside the community is asked, whoever else has posted the file.
    ///
    /// It comes beside the rounds (`fetch_files`). One that a round is
    /// fetching already is waited for, not fetched twice.
    pub(crate) async fn open_community_file(
        &self,
        community: &CommunityId,
        blob: &BlobHash,
    ) -> Result<u64> {
        self.subscribed_here(community)?;
        ensure!(
            self.db.community_file_size(community, blob)?.is_some(),
            "no post of that community here includes that file"
        );
        self.db.note_community_opened(community, blob, now_ms())?;
        for _ in 0..OPEN_TRIES {
            while self.on_the_way.has(blob) {
                tokio::time::sleep(ON_THE_WAY_CHECK).await;
            }
            if let Some(size) = self.store.stored_size(blob).await? {
                return Ok(size);
            }
            ensure!(
                self.db.subscription_active(community)?,
                "that community is paused here, so its files aren't fetched"
            );
            let _owners = ForTheOwner(&self.on_the_way);
            let mut time = OPENED_TIME;
            if let Err(e) = self.opened_round(community, &[], &mut time).await {
                debug!("asking about a file just opened: {e:#}");
            }
            let mut budget = self.community_budget(now_ms())?;
            self.fetch_files(community, &mut budget, Some(blob)).await?;
        }
        self.store.stored_size(blob).await?.context(NOT_HERE_NOW)
    }
}

#[cfg(all(test, feature = "sim"))]
mod tests {
    use std::{collections::BTreeSet, path::Path, time::Duration};

    use iroh::SecretKey;
    use osp_proto::{
        CommunityRecord,
        community::Participation,
        reply::{Reply, ReplyText, SALT_BYTES},
        rpc::{ClientRequest, ClientResponse},
        standing::IssuerBasis,
    };

    use super::*;
    use crate::{
        Config, Node, SimSettings,
        db::community::Received,
        simnet::{Link, SimNet},
    };

    async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
        let home = root.join(name);
        let mut config = Config::local_test(name);
        config.endpoints.enabled = true;
        Node::init(&home, &config).unwrap();
        let sim = SimSettings {
            network: Some(net.link(Link::default())),
            ..SimSettings::default()
        };
        Node::spawn_sim(&home, sim).await.unwrap()
    }

    /// No answer holds more than 100 replies, whatever the thread is like.
    /// This one has a chain of 300, each under the one before, 20 answers to
    /// the last of those with three under each, and 150 more answers to the
    /// post with four under every third of them. Followed from each place
    /// that says there's more, all of it is read. A page about a reply far
    /// down has the 50 it stands under, and the page about the first of those
    /// the ones above.
    #[tokio::test(flavor = "multi_thread")]
    async fn no_answer_about_a_thread_holds_more_than_a_hundred_replies() {
        let dir = tempfile::tempdir().unwrap();
        let alice = start(dir.path(), &SimNet::new(673), "alice").await;
        let core = &alice.core;
        let people: Vec<SecretKey> = (0..8).map(|_| SecretKey::generate()).collect();
        let mut members: Vec<PublicKey> = people.iter().map(|p| p.public()).collect();
        members.push(alice.identity());
        let found = ClientRequest::CommunityFixtureFounded {
            name: "Gardeners".into(),
            members,
            founders: vec![alice.identity()],
        };
        let ClientResponse::Community { id: c } = alice.handle(found).await else {
            panic!("no community");
        };
        let post = ClientRequest::Post {
            content: "Beans".into(),
            attachments: Vec::new(),
            uploads: Vec::new(),
            upload: None,
        };
        let ClientResponse::Posted { id: post } = alice.handle(post).await else {
            panic!("not posted");
        };
        core.db.set_list_served(&c, now_ms()).unwrap();
        assert!(core.place(&c, post).unwrap().is_some());

        let at = now_ms();
        let signed = |by: &SecretKey, body: CommunityBody| {
            let payload = Payload::Community(CommunityRecord {
                actor: by.public(),
                published: osp_proto::rfc3339_from_ms(at as u64),
                community: Some(c),
                body,
            });
            SignedObject::sign(by, &payload).unwrap()
        };
        let declared: Vec<ObjectId> = people
            .iter()
            .map(|p| {
                let record = signed(p, CommunityBody::Participation(Participation {}));
                alice.receive_community(&record, None).unwrap();
                record.id()
            })
            .collect();
        let mut said = Vec::new();
        let mut says = |parent: Option<ObjectId>| {
            let n = said.len();
            let text = ReplyText::new([n as u8; SALT_BYTES], format!("Bean {n}"));
            let reply = Reply {
                thread: thread_id(&c, &post),
                parent,
                declaration: declared[n % people.len()],
                basis: Some(IssuerBasis::Founding),
                text: text.hash().unwrap(),
                profile: false,
            };
            let reply = signed(&people[n % people.len()], CommunityBody::Reply(reply));
            let took = alice.receive_reply(&reply, &text).unwrap();
            assert!(matches!(took, Received::Stored { .. }), "{took:?}");
            said.push(reply.id());
            reply.id()
        };
        let mut chain = Vec::new();
        for _ in 0..300 {
            chain.push(says(chain.last().copied()));
        }
        for n in 0..170 {
            let (under, more) = match n {
                0..20 => (chain.last().copied(), 3),
                _ => (None, if n % 3 == 0 { 4 } else { 0 }),
            };
            let answer = says(under);
            for _ in 0..more {
                says(Some(answer));
            }
        }

        let page = async |under, after| {
            let oldest = ReplyOrder::Oldest;
            let page = core.community_thread_page(&c, &post, under, oldest, after);
            let page = page.await.unwrap();
            let rows = page.above.len() + page.replies.len();
            assert!(rows <= MAX_THREAD_ROWS, "{rows} under {under:?}");
            page
        };
        let mut seen = BTreeSet::new();
        let mut more = vec![(None, None)];
        while let Some((under, after)) = more.pop() {
            let page = page(under, after).await;
            if let Some(next) = page.next {
                more.push((under, Some(next)));
            }
            for reply in page.replies {
                if reply.answers_left > 0 {
                    more.push((Some(reply.reply), None));
                }
                seen.insert(reply.reply);
            }
        }
        assert_eq!(seen, said.iter().copied().collect::<BTreeSet<_>>());

        let deep = page(Some(chain[249]), None).await;
        let above: Vec<ObjectId> = deep.above.iter().map(|r| r.reply).collect();
        assert_eq!(above, chain[200..250]);
        assert!(deep.above_more);
        let up = page(Some(above[0]), None).await;
        assert_eq!(up.above.last().unwrap().reply, chain[200]);
        let top = page(Some(chain[49]), None).await;
        assert!(top.above.len() == 50 && !top.above_more);
        alice.shutdown().await.unwrap();
    }

    /// Alice's node posts two files in Gardeners. Kim's node holds the turn
    /// its rounds take, as through a round whose own files take long. The
    /// file Kim opens comes all the same. The other is on its way for a
    /// round, so she waits for that and it isn't fetched twice: it's here
    /// once the round is done with it, or she's told that it can't be had.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_the_owner_opens_comes_beside_a_round() {
        crate::community::set_network_wait(Duration::from_millis(500));
        let dir = tempfile::tempdir().unwrap();
        let net = SimNet::new(664);
        let alice = start(dir.path(), &net, "alice").await;
        let kim = start(dir.path(), &net, "kim").await;
        let found = ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alice.identity()],
        };
        let ClientResponse::Community { id } = alice.handle(found).await else {
            panic!("no community");
        };
        let alices = alice.media_addr().await.unwrap().id;
        kim.subscribe_community(&id, Some(alices)).await.unwrap();
        // With something of Alice's, Kim's node learns where hers is.
        alice.post_community_note(&id, "hello", Vec::new()).unwrap();
        kim.pull_communities().await.unwrap();
        kim.pull_communities().await.unwrap();
        let mut files = Vec::new();
        for n in 0..2u8 {
            let path = dir.path().join(format!("file{n}"));
            std::fs::write(&path, vec![n + 1; 48 << 10]).unwrap();
            let file = alice.import_community_file(&id, &path).await.unwrap();
            let note = alice.post_community_note(&id, "seeds", vec![file]).unwrap();
            let note = alice.community_record(&note).unwrap().unwrap();
            kim.receive_community(&note, None).unwrap();
            files.push(file.blob);
        }
        let core = &kim.core;
        let within = |blob: BlobHash| {
            tokio::time::timeout(Duration::from_secs(20), async move {
                core.open_community_file(&id, &blob).await
            })
        };
        let round = core.pulling_communities.lock().await;
        let size = within(files[0]).await.expect("it waited for the round");
        assert_eq!(size.unwrap(), 48 << 10);
        // The last acknowledgements for that one go out after it's here, some
        // hundredths of a second later on a busy computer. They ask for
        // nothing, and the network counts every packet. So what it was
        // fetched with is closed first: a closed endpoint sends no more.
        core.viewing.close_all().await;

        let coming = core.on_the_way.begins(&id, &files[1], 48 << 10);
        net.record_senders();
        let early = tokio::time::timeout(
            Duration::from_secs(1),
            core.open_community_file(&id, &files[1]),
        );
        assert!(early.await.is_err(), "it didn't wait for what's coming");
        assert!(
            !net.senders().iter().any(|(_, to)| *to == alices),
            "Alice's node was asked for it meanwhile"
        );
        drop(coming);
        let size = within(files[1]).await.expect("it waited for the round");
        assert_eq!(size.unwrap(), 48 << 10);
        drop(round);
        for node in [alice, kim] {
            node.shutdown().await.unwrap();
        }
    }
}
