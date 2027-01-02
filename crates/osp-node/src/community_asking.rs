//! Asking for a sponsor (ADR 0048, 5.5; Doc 46, R5).
//!
//! Kim can't start a thread in Gardeners. Bob, a Writer there, can sponsor a
//! post of hers, and then she can place it. She picks him, and her node asks
//! his: with the post, which is public already, her profile, so that he sees
//! who asks, and a note. That goes to his node and to no other, and no record
//! of the community says it. Bob sponsors the post, which is a public record
//! as any sponsorship, or says no, and his node tells hers so.
//!
//! **Only an open request places the post by itself.** What opens, ends and
//! signs is kept apart by one turn (`Core::placing_turn`), so nothing of it
//! happens in between: a request that Kim took back, that ran out or that
//! Bob said no to is over before any placement is looked at, and the
//! placement that waited for it is gone with it (`db::community_asking`). A
//! sponsorship that comes later, or that nobody asked for, waits for her own
//! word.
//!
//! **What his node answers goes by the community's records alone:** whether
//! he can sponsor there. That he subscribes without being a member, or has
//! paused the community, is known to nobody (ADR 0047), and an answer that
//! differed would tell whoever asks. So a request is taken while it's paused
//! as ever, and he reads it once he resumes.
//!
//! **A node that can't be reached** is tried again as for a reply (ADR
//! 0028): after 1 minute, 5, 30, 2 hours, 12 hours, then daily, until the
//! request's 14 days are over. Taking it back and saying no are told the same
//! way. All of it by a loop of its own ([`tell_loop`]), several at once: a
//! stranger's node that never answers holds up nothing else.

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use iroh::{EndpointAddr, EndpointId, PublicKey};
use n0_future::{BufferedStreamExt, StreamExt, stream};
use osp_proto::{
    ObjectId, OspCode, Payload, SignedObject,
    community::CommunityId,
    placement::{self, Authority},
    rpc::{
        AskInfo, AskStanding, GivenSponsorship, NamedPerson, NotGiven, NotPlacedYet,
        SponsorRequest, SponsorToAsk,
    },
    social::{self, MAX_SPONSOR_NOTE_CHARS, SocialRequest, SocialResponse, SponsorAnswer},
    ticket::FollowTicket,
};
use tokio::task::JoinSet;
use tracing::{debug, info, warn};

use crate::{
    community_lists::Names,
    db::{
        activity::sponsor_key,
        community_asking::{Ask, AskState, Asked, BOUNDS, OPEN_FOR_MS, Took},
        community_posting::NotPlaced,
        now_ms,
    },
    node::Core,
    replying::retry_after,
    social::BUSY,
    trust::plain,
};

/// Longest one try may take, over Tor's first connection too.
const TRY_TIMEOUT: Duration = Duration::from_secs(2 * 60);
/// Nodes told at once, in one pass.
const TRIES_AT_ONCE: usize = 8;
/// How often what's due is looked for.
const LOOK_EVERY: Duration = Duration::from_secs(60);

/// Tells the nodes asked, and those that asked, what's due, for as long as
/// this one runs. One pass that waits for a node that doesn't answer doesn't
/// keep the next from beginning.
pub(crate) async fn tell_loop(core: Arc<Core>) {
    let mut passes = JoinSet::new();
    loop {
        if let Some(tor) = &core.tor {
            tor.ready().await;
        }
        while passes.try_join_next().is_some() {}
        passes.spawn(core.clone().tell_asks(false));
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// What came of the owner's yes.
pub(crate) enum Given {
    Sponsorship(ObjectId),
    Not(NotGiven, Option<i64>),
}

fn check_note(note: &str) -> Result<String> {
    let note = plain(note);
    ensure!(
        note.chars().count() <= MAX_SPONSOR_NOTE_CHARS,
        "the note is longer than {MAX_SPONSOR_NOTE_CHARS} characters"
    );
    Ok(note)
}

// ---- the one who asks ----

impl Core {
    /// Whom the owner can ask in `community`: everybody who may sponsor there
    /// and whose node this one knows, those the owner follows first. Nobody
    /// the owner blocked.
    pub(crate) async fn sponsors_to_ask(
        &self,
        community: &CommunityId,
    ) -> Result<Vec<SponsorToAsk>> {
        self.writer_ready(community)?;
        let me = self.signer.identity();
        let follows: Vec<PublicKey> = self.db.follows()?.iter().map(|f| f.actor).collect();
        let mut names = Names::default();
        let mut people = Vec::new();
        for who in self.db.sponsors_in(community, now_ms())? {
            if who == me
                || self.db.account_blocked(&who)?
                || self.sponsors_node(community, &who)?.is_none()
            {
                continue;
            }
            let (name, picture) = self.shown_name(community, &who, &mut names).await?;
            people.push(SponsorToAsk {
                person: NamedPerson {
                    identity: who,
                    name,
                },
                picture,
                followed: follows.contains(&who),
            });
        }
        people.sort_by(|a, b| {
            (!a.followed, &a.person.name, a.person.identity.as_bytes()).cmp(&(
                !b.followed,
                &b.person.name,
                b.person.identity.as_bytes(),
            ))
        });
        Ok(people)
    }

    /// The node of `who`'s to ask: the first in the profile they're shown by
    /// in `community`, or the one followed.
    fn sponsors_node(
        &self,
        community: &CommunityId,
        who: &PublicKey,
    ) -> Result<Option<EndpointId>> {
        let named = self
            .community_person(community, who)?
            .and_then(|person| person.nodes.first().copied());
        Ok(named.or_else(|| self.creator_node(who)))
    }

    /// Asks `sponsor` to sponsor the owner's `post` in `community`. Waits for
    /// the first try's answer, or with `wait` for at most that long; the
    /// tries go on either way.
    pub(crate) async fn ask_sponsor(
        self: &Arc<Self>,
        community: &CommunityId,
        post: &ObjectId,
        sponsor: PublicKey,
        note: &str,
        wait: Option<Duration>,
    ) -> Result<AskInfo> {
        let note = check_note(note)?;
        // What was asked about a post that's deleted by now is over, so that
        // the same person can be asked about another.
        self.tidy_asks()?;
        let asked = {
            let _turn = self.placing_turn();
            let now = now_ms();
            let (signed, _) = self.placeable(post)?;
            self.membership_ready(community)?;
            self.end_past_ask(community, post, now)?;
            let me = self.signer.identity();
            ensure!(sponsor != me, "nobody sponsors their own post");
            ensure!(
                !self.db.can_sponsor(community, &me, now)?,
                "you can post there yourself: nobody has to sponsor it"
            );
            ensure!(
                self.db.can_sponsor(community, &sponsor, now)?,
                "{} can't sponsor a post there",
                sponsor.fmt_short()
            );
            // Nobody is asked for what's there, or only needs the owner's
            // word.
            match self.db.check_place(community, &me, post, now) {
                Ok(_) => bail!("somebody sponsored that post there already: you can place it"),
                Err(e) if NotPlaced::why(&e) == Some(NotPlacedYet::NeedsSponsor) => {}
                Err(e) => return Err(e),
            }
            let node = self
                .sponsors_node(community, &sponsor)?
                .with_context(|| format!("no node is known for {}", sponsor.fmt_short()))?;
            let ask = Ask {
                community: *community,
                post: *post,
                sponsor,
                node,
                note,
                asked_ms: now,
                state: AskState::Open,
                heard: false,
                tries: 0,
                // If this node stops before the first try is done, the loop
                // takes it up.
                next_try_ms: Some(now + retry_after(1).as_millis() as i64),
            };
            // Said now, and not by a node that can't read it.
            ensure!(
                serde_json::to_vec(&self.request_for(&ask, signed, now))?.len()
                    <= social::MAX_REQUEST_LEN as usize,
                "that post is too long to send along with the request"
            );
            self.db.open_ask(&ask)?;
            ask
        };
        info!(%community, post = %post.fmt_short(), "asked for a sponsor");
        let core = self.clone();
        let first = tokio::spawn(async move { core.try_ask(&asked).await });
        match wait {
            Some(wait) => {
                let _ = tokio::time::timeout(wait, first).await;
            }
            None => {
                let _ = first.await;
            }
        }
        let now = self.db.last_asks(post)?.remove(community);
        let ask = self.ask_info(&now.context("the request was taken back")?)?;
        // What came of it already, the owner is told here.
        if !matches!(ask.state, AskStanding::OnItsWay | AskStanding::Asked) {
            let key = sponsor_key(community, post, &sponsor);
            self.db.mark_activity_read(&[key], None, true)?;
        }
        Ok(ask)
    }

    /// The owner takes back the request for `post` in `community`, and with it
    /// the placement that waits for it.
    pub(crate) fn ask_sponsor_back(
        self: &Arc<Self>,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<()> {
        let was = {
            let _turn = self.placing_turn();
            self.db.end_ask(community, post, AskState::Back, now_ms())?
        };
        if was.is_none() {
            let owner = self.signer.identity();
            ensure!(
                !self
                    .db
                    .placements_of(community, post)?
                    .iter()
                    .any(|p| p.author == owner),
                "too late: your node has signed the placement of that post there"
            );
            bail!("no request for that post is open there");
        }
        info!(%community, post = %post.fmt_short(), "took back a request for a sponsor");
        self.tell_asks_soon(false);
        Ok(())
    }

    /// The owner blocked `who`: nothing more is asked of them. Told like
    /// anything that's taken back.
    pub(crate) fn ask_back_from(&self, who: &PublicKey) -> Result<()> {
        let _turn = self.placing_turn();
        for ask in self.db.open_asks()? {
            if ask.sponsor == *who {
                self.db
                    .end_ask(&ask.community, &ask.post, AskState::Back, now_ms())?;
            }
        }
        Ok(())
    }

    /// The node `remote` says no for its owner.
    pub(crate) fn not_sponsored(
        &self,
        remote: EndpointId,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<()> {
        let _turn = self.placing_turn();
        let Some(ask) = self.db.open_ask_of(community, post)? else {
            return Ok(());
        };
        // Only the one who was asked can say it, from a node of theirs.
        if ask.node != remote && self.sponsors_node(community, &ask.sponsor)? != Some(remote) {
            debug!(node = %remote.fmt_short(), "a no from a node that wasn't asked");
            return Ok(());
        }
        self.db.end_ask(community, post, AskState::No, now_ms())?;
        info!(%community, post = %post.fmt_short(), "a request for a sponsor was declined");
        Ok(())
    }

    /// A placement of `post` was signed, in the turn its caller holds: with
    /// the sponsorship of `sponsor`, or by the owner's own right. What was
    /// asked is over. Somebody who was asked and isn't needed any more is
    /// told so, and the owner that another sponsored it.
    pub(crate) fn ask_placed(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        authority: &Authority,
        now: i64,
    ) -> Result<()> {
        let by = match authority {
            Authority::Sponsorship { sponsor, .. } => Some(sponsor),
            _ => None,
        };
        let Some(ask) = self.db.open_ask_of(community, post)? else {
            // By the owner's word, so they know.
            if let Some(sponsor) = by {
                self.db.sponsored_after_all(community, post, sponsor)?;
            }
            return Ok(());
        };
        if by == Some(&ask.sponsor) {
            self.db.end_ask(community, post, AskState::Done, now)?;
            return Ok(());
        }
        self.db.end_ask(community, post, AskState::Back, now)?;
        if let Some(sponsor) = by {
            let key = sponsor_key(community, post, sponsor);
            self.db.note_activity(&key, true, false, now)?;
        }
        Ok(())
    }

    /// How the last request for `post` in each community stands.
    pub(crate) fn ask_info(&self, ask: &Ask) -> Result<AskInfo> {
        let past = ask.past(now_ms());
        Ok(AskInfo {
            sponsor: self.person_there(&ask.community, &ask.sponsor)?,
            asked_ms: ask.asked_ms,
            state: match ask.state {
                AskState::Open if past => AskStanding::OutOfTime,
                AskState::Open if ask.heard => AskStanding::Asked,
                AskState::Open => AskStanding::OnItsWay,
                AskState::Done => AskStanding::Sponsored,
                AskState::No => AskStanding::No,
                AskState::Cant => AskStanding::Cant,
                AskState::OneOpen => AskStanding::OneOpen,
                AskState::Out => AskStanding::OutOfTime,
                AskState::Back => AskStanding::Unknown,
            },
        })
    }

    /// `who`, as they're named in `community`.
    pub(crate) fn person_there(
        &self,
        community: &CommunityId,
        who: &PublicKey,
    ) -> Result<NamedPerson> {
        Ok(NamedPerson {
            identity: *who,
            name: self.community_person_name(community, who)?,
        })
    }

    /// What's sent of the open request `ask`, for the post `signed`.
    fn request_for(&self, ask: &Ask, signed: SignedObject, now: i64) -> SocialRequest {
        SocialRequest::AskSponsor {
            community: ask.community,
            post: signed,
            profile: self.profile(),
            note: ask.note.clone(),
            open_ms: ask.left(now),
        }
    }

    /// Tells `ask`'s node of it, or of its end, once.
    async fn try_ask(&self, ask: &Ask) -> Result<()> {
        // One try at a time, so that an end isn't told before its beginning.
        let _trying = self.trying_asks.start(ask.post).await;
        let next = now_ms() + retry_after(ask.tries + 1).as_millis() as i64;
        let Some(ask) = self.db.ask_try_begins(ask, next)? else {
            return Ok(()); // Told or ended meanwhile, or another is at it.
        };
        // To their node as it's known now; an end to the one that has the
        // request, wherever its owner lives by now.
        let node = self
            .sponsors_node(&ask.community, &ask.sponsor)?
            .unwrap_or(ask.node);
        match ask.state {
            AskState::Open => self.try_open_ask(&ask, node).await,
            AskState::Back => {
                let back = SocialRequest::AskSponsorBack {
                    community: ask.community,
                    post: ask.post,
                };
                let node = if ask.heard { ask.node } else { node };
                match self.ask_or_tell(node, &back).await {
                    Some(_) => self.db.forget_ask(&ask),
                    None => Ok(()), // The next try is set already.
                }
            }
            _ => Ok(()),
        }
    }

    /// Sends the open request `ask` to `node`, and keeps what it says.
    async fn try_open_ask(&self, ask: &Ask, node: EndpointId) -> Result<()> {
        // Their node takes one of the owner's at a time in a community, so
        // it hears first that an earlier one is over.
        for over in self.db.ends_untold(&ask.community, &ask.sponsor)? {
            Box::pin(self.try_ask(&over)).await?;
        }
        if !self
            .db
            .ends_untold(&ask.community, &ask.sponsor)?
            .is_empty()
        {
            return Ok(());
        }
        let now = now_ms();
        let Ok((signed, _)) = self.placeable(&ask.post) else {
            return Ok(()); // `tidy_asks` ends it, as one past its days.
        };
        if ask.past(now) {
            return Ok(());
        }
        let request = self.request_for(ask, signed, now);
        let Some(answer) = self.ask_or_tell(node, &request).await else {
            return Ok(()); // The next try is set already.
        };
        let end = match answer {
            SocialResponse::SponsorAsked {
                answer: SponsorAnswer::Asked,
            } => return self.db.ask_heard(ask, &node),
            SocialResponse::SponsorAsked {
                answer: SponsorAnswer::No,
            } => AskState::No,
            SocialResponse::SponsorAsked {
                answer: SponsorAnswer::OneOpen,
            } => AskState::OneOpen,
            // A node that doesn't know the question can't take it either.
            other => {
                debug!(node = %node.fmt_short(), "a sponsor's node can't take a request: {other:?}");
                AskState::Cant
            }
        };
        let _turn = self.placing_turn();
        // It may have ended meanwhile, and another be open by now.
        if self
            .db
            .open_ask_of(&ask.community, &ask.post)?
            .is_some_and(|open| open.sponsor == ask.sponsor && open.asked_ms == ask.asked_ms)
        {
            self.db.end_ask(&ask.community, &ask.post, end, now_ms())?;
        }
        Ok(())
    }

    /// What `node` says to `request`. None if it couldn't be reached, or says
    /// to come again later.
    async fn ask_or_tell(
        &self,
        node: EndpointId,
        request: &SocialRequest,
    ) -> Option<SocialResponse> {
        let answer = tokio::time::timeout(
            TRY_TIMEOUT,
            self.social_answer(&EndpointAddr::new(node), request),
        )
        .await;
        match answer {
            Ok(Ok(SocialResponse::Error { message })) if message == BUSY => None,
            Ok(Ok(answer)) => Some(answer),
            Ok(Err(e)) => {
                debug!(node = %node.fmt_short(), "another's node didn't answer: {e:#}");
                None
            }
            Err(_) => None,
        }
    }

    /// Ends the request for `post` if its 14 days are over, in the turn its
    /// caller holds. The loop does that within a minute, and what the owner
    /// says meanwhile mustn't end with it.
    pub(crate) fn end_past_ask(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        now: i64,
    ) -> Result<()> {
        if self
            .db
            .open_ask_of(community, post)?
            .is_some_and(|ask| ask.past(now))
        {
            self.db.end_ask(community, post, AskState::Out, now)?;
        }
        Ok(())
    }

    /// Requests of the owner's whose 14 days are over end, and those for a
    /// post that's gone are taken back. One in a community they left went
    /// with that.
    pub(crate) fn tidy_asks(&self) -> Result<()> {
        let now = now_ms();
        {
            // From reading them to ending them: nothing said meanwhile ends
            // with what was over before it.
            let _turn = self.placing_turn();
            for ask in self.db.open_asks()? {
                let end = if ask.past(now) {
                    AskState::Out
                } else if self.placeable(&ask.post).is_err() {
                    AskState::Back
                } else {
                    continue;
                };
                self.db.end_ask(&ask.community, &ask.post, end, now)?;
            }
        }
        // Somebody who asked there isn't left waiting for an owner who's
        // gone.
        for asked in self.db.asked_open(now)? {
            if self.db.subscription(&asked.community)?.is_none() {
                self.db.say_no(&asked.community, &asked.post, now)?;
            }
        }
        self.db.forget_old_asks(now)
    }

    /// Tells what's due, on both sides, or with `all` what's still to be told
    /// at any time.
    pub(crate) async fn tell_asks(self: Arc<Self>, all: bool) {
        if let Err(e) = self.tell_due(all).await {
            warn!("telling of requests for a sponsor failed: {e:#}");
        }
    }

    async fn tell_due(self: &Arc<Self>, all: bool) -> Result<()> {
        self.tidy_asks()?;
        let now = if all { i64::MAX } else { now_ms() };
        let mut due = Vec::new();
        for ask in self.db.asks_due(now)? {
            // Nobody has to hear any more that it's over.
            if ask.state == AskState::Back && ask.past(now_ms()) {
                self.db.forget_ask(&ask)?;
            } else {
                due.push(Due::Ask(ask));
            }
        }
        due.extend(
            self.db
                .noes_due(now)?
                .into_iter()
                .map(|no| Due::No(Box::new(no))),
        );
        let mut tries = stream::iter(due)
            .map(|due| {
                let core = self.clone();
                async move {
                    match due {
                        Due::Ask(ask) => core.try_ask(&ask).await,
                        Due::No(no) => core.tell_no(&no).await,
                    }
                }
            })
            .buffered_unordered(TRIES_AT_ONCE);
        while let Some(told) = tries.next().await {
            if let Err(e) = told {
                warn!("telling of a request for a sponsor failed: {e:#}");
            }
        }
        Ok(())
    }

    /// `tell_asks`, now and in the background.
    pub(crate) fn tell_asks_soon(self: &Arc<Self>, all: bool) {
        tokio::spawn(self.clone().tell_asks(all));
    }
}

/// Something to tell another's node.
enum Due {
    Ask(Ask),
    No(Box<Asked>),
}

// ---- the one who is asked ----

impl Core {
    /// `remote` asks for its owner whether this node's sponsors `post` in
    /// `community`, which is open for another `open_ms`. Refuses what isn't a
    /// request: a post that isn't an original one of the profile's identity,
    /// or a profile that isn't signed or doesn't list `remote`.
    pub(crate) fn asked_to_sponsor(
        &self,
        remote: EndpointId,
        community: &CommunityId,
        post: &SignedObject,
        profile: &SignedObject,
        note: &str,
        open_ms: u64,
    ) -> Result<SponsorAnswer> {
        let note = check_note(note)?;
        ensure!(open_ms > 0, "that request is over");
        let Payload::Person(person) = profile.verify()? else {
            bail!("not a profile");
        };
        ensure!(
            person.nodes.contains(&remote),
            "the profile doesn't list your node"
        );
        let author = person.actor;
        ensure!(
            author != self.signer.identity(),
            "a node of this identity can't ask it for a sponsorship"
        );
        let Payload::Note(words) = post.verify()? else {
            bail!("only an original post can be sponsored");
        };
        ensure!(
            words.actor == author && !words.is_reply(),
            "only an original post of the asking identity can be sponsored"
        );
        ensure!(
            placement::media_of(&words).len() <= placement::MAX_PLACEMENT_MEDIA,
            "that post uses more files than a placement can list"
        );
        ensure!(
            !self.db.signed_by_revoked_key(post)? && !self.db.signed_by_revoked_key(profile)?,
            "signed by a key its identity revoked"
        );
        let (me, now) = (self.signer.identity(), now_ms());
        // By the community's records, and nothing else. Anything that
        // differed while it's paused here, or still being checked, would
        // tell who carries it (module docs).
        if self.db.subscription(community)?.is_none()
            || !self.db.can_sponsor(community, &me, now)?
        {
            return Ok(SponsorAnswer::Cant);
        }
        let id = post.id();
        // Done already, and their node hasn't heard: it asks again when an
        // answer got lost. The owner isn't shown it twice.
        if self.db.sponsored_by(community, &id, &me, now)? {
            return Ok(SponsorAnswer::Asked);
        }
        let (followed, member) = self.knows(community, &author, now)?;
        let took = self.db.take_asked(
            &Asked {
                community: *community,
                author,
                post: id,
                node: remote,
                signed: Some(post.clone()),
                profile: profile.clone(),
                note,
                known: followed || member,
                asked_ms: now,
                until_ms: now.saturating_add(open_ms.min(OPEN_FOR_MS as u64) as i64),
                tries: 0,
                next_try_ms: None,
            },
            BOUNDS,
        )?;
        debug!(%community, author = %author.fmt_short(), ?took, "asked to sponsor a post");
        Ok(match took {
            // Somebody blocked is kept and counted as anyone is, and only
            // the list leaves them out.
            Took::Kept => SponsorAnswer::Asked,
            Took::OneOpen => SponsorAnswer::OneOpen,
            Took::SaidNo => SponsorAnswer::No,
            Took::Full => bail!(BUSY),
        })
    }

    /// Whether the owner follows `who`, and whether `who` is a member of
    /// `community`.
    fn knows(&self, community: &CommunityId, who: &PublicKey, now: i64) -> Result<(bool, bool)> {
        Ok((
            self.db.follows()?.iter().any(|f| f.actor == *who),
            self.db.is_member_at(community, who, now)?,
        ))
    }

    /// `remote` takes back what it asked.
    pub(crate) fn asked_back(
        &self,
        remote: EndpointId,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<()> {
        self.db.forget_asked(community, post, Some(&remote))
    }

    /// What others ask the owner to sponsor: in communities where they can,
    /// and nothing of somebody they blocked or that the project's list hides.
    pub(crate) fn sponsor_requests(&self) -> Result<Vec<SponsorRequest>> {
        let now = now_ms();
        let me = self.signer.identity();
        let mut all = Vec::new();
        for asked in self.db.asked_open(now)? {
            if !self.shows_asked(&asked, now)? {
                continue;
            }
            let Some(signed) = &asked.signed else {
                continue;
            };
            let Payload::Note(words) = signed.stored_payload()? else {
                continue;
            };
            let name = plain(&asked.person()?.name);
            let (followed, member) = self.knows(&asked.community, &asked.author, now)?;
            all.push(SponsorRequest {
                community_name: self.community_name(&asked.community)?,
                author: NamedPerson {
                    identity: asked.author,
                    name: Some(name).filter(|name| !name.trim().is_empty()),
                },
                followed,
                member,
                content: words.content,
                files: words.attachment.len() as u32,
                code: OspCode::Post {
                    id: asked.post,
                    by: FollowTicket {
                        actor: asked.author,
                        node: EndpointAddr::new(asked.node),
                    },
                }
                .to_string(),
                note: asked.note.clone(),
                asked_ms: asked.asked_ms,
                again_ms: self.db.sponsors_again_at(&asked.community, &me, now)?,
                community: asked.community,
                post: asked.post,
            });
        }
        Ok(all)
    }

    /// Whether the owner is shown the open request `asked`: they can sponsor
    /// there now, and the post isn't of somebody they blocked, nor hidden by
    /// the project's list.
    pub(crate) fn shows_asked(&self, asked: &Asked, now: i64) -> Result<bool> {
        let Some(signed) = &asked.signed else {
            return Ok(false);
        };
        let me = self.signer.identity();
        Ok(self.membership_ready(&asked.community).is_ok()
            && self.db.can_sponsor(&asked.community, &me, now)?
            && self.db.post_not_shown(signed)?.is_none())
    }

    /// The owner sponsors the post of a request, or says no to it.
    pub(crate) fn answer_sponsor_request(
        self: &Arc<Self>,
        community: &CommunityId,
        post: &ObjectId,
        yes: bool,
    ) -> Result<Option<Given>> {
        let now = now_ms();
        if !yes {
            if self.db.say_no(community, post, now)? {
                self.tell_asks_soon(false);
            }
            return Ok(None);
        }
        let Some(asked) = self
            .db
            .asked_open(now)?
            .into_iter()
            .find(|a| a.community == *community && a.post == *post)
        else {
            return Ok(Some(Given::Not(NotGiven::Gone, None)));
        };
        let me = self.signer.identity();
        if self.membership_ready(community).is_err() || !self.db.can_sponsor(community, &me, now)? {
            return Ok(Some(Given::Not(NotGiven::Cant, None)));
        }
        if let Some(again) = self.db.sponsors_again_at(community, &me, now)? {
            return Ok(Some(Given::Not(NotGiven::Limit, Some(again))));
        }
        let id = self.sponsor(community, *post, asked.author)?;
        Ok(Some(Given::Sponsorship(id)))
    }

    /// The sponsorships the owner gave in `community`, with their authors'
    /// names, and when they can give one again if they can't now.
    pub(crate) fn sponsorships_given(
        &self,
        community: &CommunityId,
    ) -> Result<(Vec<GivenSponsorship>, Option<i64>)> {
        let (me, now) = (self.signer.identity(), now_ms());
        let mut given = self.db.given_by(community, &me, now)?;
        for g in &mut given {
            g.name = self.community_person_name(community, &g.author)?;
        }
        Ok((given, self.db.sponsors_again_at(community, &me, now)?))
    }

    /// Tells the node that asked that the owner said no, once.
    async fn tell_no(&self, no: &Asked) -> Result<()> {
        let next = now_ms() + retry_after(no.tries + 1).as_millis() as i64;
        // Nobody waits for it any more once the request has run out.
        let next = (next <= no.until_ms).then_some(next);
        if !self.db.no_try_begins(no, next)? {
            return Ok(()); // Told meanwhile, or another is at it.
        }
        let request = SocialRequest::NotSponsored {
            community: no.community,
            post: no.post,
        };
        match self.ask_or_tell(no.node, &request).await {
            Some(_) => self.db.no_told(no),
            None => Ok(()),
        }
    }
}
