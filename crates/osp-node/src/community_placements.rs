//! Placements and receipts, the owner's side (ADR 0049, 6.1): placing a
//! post of the owner's in a community as a thread, and witnessing other
//! members' placements. Each record is signed with the node's identity and
//! stored through the checking path, like anyone's; the checks before it
//! say in plain words why the node won't sign.
//!
//! **Placing.** The placement names the post and lists its files, and
//! names why its author may start a thread: what makes them a Writer, or
//! the sponsorship they hold. It goes to peers with the post beside it.
//!
//! **When it's signed.** A receipt counts only if it's dated within 24
//! hours of the placement, so a placement no node pulls in its first day
//! can never count: a founder's first post in a community nobody has
//! subscribed to yet, or a newcomer's whose node no other has heard of.
//! So the node holds what the owner asked for, unsigned, until some node
//! has read its list of the community's posts to the end in the last 24
//! hours, and signs then, with that moment's date. It doesn't wait for a
//! witness, which would wait for the placement in turn; it waits to be
//! pulled from, which it sees itself. What it keeps of that is one time a
//! community, and nothing of who asked. The request is kept across
//! restarts, the owner can take it back, and everything is checked again
//! when it's signed: the post isn't deleted, the community is active
//! here, the owner is still a Writer or the sponsorship still stands.
//!
//! **Signed or taken back, never both.** A round and the owner's own
//! requests come from different tasks. Asking, signing and taking back
//! each hold `Core::placing` for their whole turn, so a round chooses the
//! requests it signs and signs them with nothing between. A request taken
//! back is never signed after; a cancel that comes while its request is
//! being signed waits, and is told it's too late.
//!
//! **Witnessing.** Each round, after the community's lists are pulled, the
//! node signs a receipt for each placement it could have refused: one it
//! holds with its post, dated in the last 24 hours, whose authority is
//! good by the node's records now, that fewer than two receipts that
//! count are held for. Only if the owner is a recognized member, is
//! neither its author nor its sponsor, and the node isn't behind: a node
//! that hasn't read a peer's lists to their end in the last hour, or
//! that's catching up, signs nothing, so it can't put its name to a
//! placement whose sponsorship was withdrawn while it was away.

use anyhow::{Context, Result, ensure};
use osp_proto::{
    CommunityBody, CommunityRecord, ObjectId, Payload, SecretKey, SignedObject,
    closing::{ClosingKind, ThreadClosure, ThreadReopening},
    community::{CommunityDelete, CommunityId, CommunityMedia, thread_id},
    placement::{self, Authority, Placement, PlacementWithdrawal, Receipt},
    rpc::{NotPlacedYet, PlacementInfo, PlacementWaiting, PostState, SubscriptionState},
};
use tracing::{debug, info};

use crate::{
    community::NO_ROOM_FOR_OWN,
    db::{
        community::Received, community_asking::AskState, community_placements::Placing,
        community_posting::NotPlaced, community_threads, now_ms,
    },
    node::Core,
};

/// Why a placement waits while nothing else is in its way.
const NO_NODE_HAS_READ: &str = "no node has read your node's list of this community's posts in \
    the last 24 hours. Your node signs the placement once one does, so that members' nodes have \
    their day to see it";

/// Why it waits with a sponsorship that nobody asked for (ADR 0048, "Asking
/// for a sponsor").
const SPONSORED_SINCE: &str = "somebody sponsored that post after you said to place it, and you \
    hadn't asked for a sponsor. Say again that it should be placed there, and your node does it \
    with that sponsorship";

#[cfg(test)]
thread_local! {
    /// Called on this thread by `sign_waiting` once it has chosen a
    /// request and checked it, immediately before it signs: a test's place
    /// to have another task act at that moment.
    static BEFORE_SIGNING: std::cell::RefCell<Option<Box<dyn FnMut()>>> =
        const { std::cell::RefCell::new(None) };
}

impl Core {
    /// The owner asks for their `post` to be placed in `community` as a
    /// thread. Everything is checked now, so the owner is told at once
    /// why not. Then the node signs it if some node has read its list of
    /// the community's posts in the last 24 hours; if none has, it waits
    /// (module docs), and the answer is none.
    ///
    /// One thing can't be checked yet on a new subscription: whether the
    /// owner may, while the node hasn't read a peer's membership list and
    /// so hasn't learnt the owner's own chain (ADR 0048, "Rejoining"). A
    /// node that subscribes where no other node is yet stays there until
    /// one comes. The request waits for that as well, and is checked
    /// then.
    pub(crate) fn place(
        &self,
        community: &CommunityId,
        post: ObjectId,
    ) -> Result<Option<ObjectId>> {
        let turn = self.placing_turn();
        let now = now_ms();
        self.placeable(&post)?;
        self.writer_ready(community)?;
        self.end_past_ask(community, &post, now)?;
        if self.db.membership_settled(community)? {
            self.db
                .check_place(community, &self.signer.identity(), &post, now)?;
        }
        self.db.ask_placing(community, &post, now)?;
        let signed = self.sign_waiting_in(&turn, community, now)?;
        Ok(signed
            .into_iter()
            .find(|(p, _)| *p == post)
            .map(|(_, id)| id))
    }

    /// The turn in which the owner's placements are asked for, signed or
    /// taken back (`Core::placing`).
    pub(crate) fn placing_turn(&self) -> std::sync::MutexGuard<'_, ()> {
        self.placing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes back a placement of `post` the owner asked for that isn't
    /// signed yet. From when this succeeds the node never signs it. One
    /// the node has signed, or is signing as this comes, isn't taken back:
    /// the owner is told it's too late.
    ///
    /// A request for a sponsor that it waits for is taken back with it. The
    /// person asked is told within a minute (`tell_asks`).
    pub(crate) fn cancel_placing(&self, community: &CommunityId, post: &ObjectId) -> Result<()> {
        let _turn = self.placing_turn();
        let asked = self.db.end_ask(community, post, AskState::Back, now_ms())?;
        if !self.db.forget_placing(community, post)? && asked.is_none() {
            let owner = self.signer.identity();
            let signed = self
                .db
                .placements_of(community, post)?
                .iter()
                .any(|p| p.author == owner);
            ensure!(
                !signed,
                "too late: your node has signed the placement of that post there"
            );
            anyhow::bail!("no placement of that post is waiting to be signed there");
        }
        info!(%community, post = %post.fmt_short(), "a waiting placement was taken back");
        Ok(())
    }

    /// Whether `post` is one the owner can place: theirs, held, not
    /// deleted, an original post, with no more files than a placement
    /// lists. With the post and those files. Nothing but deleting it
    /// changes the answer.
    pub(crate) fn placeable(&self, post: &ObjectId) -> Result<(SignedObject, Vec<CommunityMedia>)> {
        let signed = self
            .db
            .get_object(post)?
            .context("this node doesn't hold that post")?;
        ensure!(
            signed.signer() == self.signer.identity(),
            "only a post's author can place it: that one isn't yours"
        );
        ensure!(
            !self.db.is_tombstoned(post)?,
            "you deleted that post: it can't be placed"
        );
        let Payload::Note(note) = signed.stored_payload()? else {
            anyhow::bail!("only an original post can be placed as a thread");
        };
        ensure!(
            !note.is_reply(),
            "a reply can't be placed as a thread: place the post it answers, or write a new one"
        );
        let media = placement::media_of(&note);
        ensure!(
            media.len() <= placement::MAX_PLACEMENT_MEDIA,
            "that post uses more files than a placement can list"
        );
        Ok((signed, media))
    }

    /// Whether the owner may place `post` in `community` at `now`, and
    /// what the placement names: the community is active here and the
    /// owner's membership settled, and they're a Writer with standing or
    /// hold a sponsorship of the post that still stands
    /// (`Db::check_place`).
    fn may_place(&self, community: &CommunityId, post: &ObjectId, now: i64) -> Result<Placing> {
        self.membership_ready(community)?;
        self.db
            .check_place(community, &self.signer.identity(), post, now)
    }

    /// Signs the placements the owner asked for in `community` that wait,
    /// if some node has read this node's list of its posts to the end in
    /// the last 24 hours. Each is checked again, here, immediately before
    /// it's signed, as when it was asked for. One whose post is gone is
    /// forgotten; one the owner may not place now goes on waiting, and
    /// `placements` says why. Returns each post with its placement.
    ///
    /// In one turn, from reading what waits to the last signature: the
    /// owner can't take a request back between the two.
    fn sign_waiting(&self, community: &CommunityId, now: i64) -> Result<Vec<(ObjectId, ObjectId)>> {
        self.sign_waiting_in(&self.placing_turn(), community, now)
    }

    /// `sign_waiting`, in a turn its caller holds.
    pub(crate) fn sign_waiting_in(
        &self,
        _turn: &std::sync::MutexGuard<'_, ()>,
        community: &CommunityId,
        now: i64,
    ) -> Result<Vec<(ObjectId, ObjectId)>> {
        let mut waiting = Vec::new();
        for post in self.db.placing_asked(community)? {
            match self.placeable(&post) {
                Ok(_) => waiting.push(post),
                Err(e) => {
                    self.db.forget_placing(community, &post)?;
                    info!(%community, post = %post.fmt_short(), "a waiting placement was dropped: {e:#}");
                }
            }
        }
        if waiting.is_empty()
            || !self
                .db
                .list_served_since(community, now - placement::LIST_READ_WITHIN_MS)?
        {
            return Ok(Vec::new());
        }
        let mut placed = Vec::new();
        for post in waiting {
            // Everything again, with nothing between it and the signature.
            let checked = self.placeable(&post).and_then(|(signed, media)| {
                Ok((signed, media, self.may_place(community, &post, now)?))
            });
            let (signed, media, placing) = match checked {
                Ok(checked) => checked,
                // It's there, as when it was asked for twice: nothing waits.
                // So it is less than a day after it was placed, when nobody
                // can ask for it again: this node stopped right after it
                // had signed.
                Err(e)
                    if matches!(
                        NotPlaced::why(&e),
                        Some(NotPlacedYet::There | NotPlacedYet::TooSoon)
                    ) =>
                {
                    self.db.forget_placing(community, &post)?;
                    continue;
                }
                Err(e) => {
                    debug!(%community, post = %post.fmt_short(), "a placement still waits: {e:#}");
                    continue;
                }
            };
            // A sponsorship that nobody asked for, or that came after a
            // request was over, waits for the owner's word.
            if let Authority::Sponsorship { sponsorship, .. } = &placing.authority
                && !self.db.goes_sponsored(community, &post, sponsorship, now)?
            {
                debug!(%community, post = %post.fmt_short(), "sponsored, and not asked for");
                continue;
            }
            let authority = placing.authority.clone();
            #[cfg(test)]
            BEFORE_SIGNING.with(|hook| {
                if let Some(hook) = hook.borrow_mut().as_mut() {
                    hook()
                }
            });
            match self.sign_placement(community, post, &signed, media, placing) {
                Ok(id) => {
                    self.ask_placed(community, &post, &authority, now)?;
                    self.db.forget_placing(community, &post)?;
                    placed.push((post, id));
                }
                Err(e) => {
                    let no_room = NotPlaced::why(&e) == Some(NotPlacedYet::NoRoom);
                    self.db.note_placing_room(community, &post, no_room)?;
                    debug!(%community, post = %post.fmt_short(), "a placement wasn't signed: {e:#}")
                }
            }
        }
        Ok(placed)
    }

    /// Signs and stores the owner's placement of `post`, dated now.
    fn sign_placement(
        &self,
        community: &CommunityId,
        post: ObjectId,
        signed: &SignedObject,
        media: Vec<CommunityMedia>,
        placing: Placing,
    ) -> Result<ObjectId> {
        let obj = self.sign_community_record(
            community,
            CommunityBody::Placement(Placement {
                post,
                media,
                authority: placing.authority,
                after: placing.after,
            }),
        )?;
        let beside = crate::db::community::Came::Post(signed.clone());
        match self.receive_community_beside(&obj, Some(&beside), None, None)? {
            Received::Stored { .. } | Received::Had => {}
            Received::NoRoom { .. } => {
                anyhow::bail!(NotPlaced::new(NotPlacedYet::NoRoom, NO_ROOM_FOR_OWN))
            }
            other => anyhow::bail!("the placement wasn't stored: {other:?}"),
        }
        info!(%community, post = %post.fmt_short(), "placed a post");
        Ok(obj.id())
    }

    /// The owner takes their `post` out of `community` (ADR 0049, 6.3):
    /// this community only. Every node that hears of it stops showing and
    /// serving the post there; the thread and what was said in it stay.
    /// A new placement puts it back. Returns the withdrawal.
    ///
    /// Signed at once: taking something out needs no witness. A request for
    /// it to be placed there again goes with it, or the next round would put
    /// it back. One for a post that isn't there yet is taken back with
    /// `cancel_placing`, not this.
    pub(crate) fn withdraw_placement(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<ObjectId> {
        let _turn = self.placing_turn();
        self.writer_ready(community)?;
        let placement = self
            .db
            .check_withdraw(community, &self.signer.identity(), post)?;
        let withdrawal = self.sign_community(
            community,
            CommunityBody::PlacementWithdrawal(PlacementWithdrawal { placement }),
        )?;
        self.db.forget_placing(community, post)?;
        info!(%community, post = %post.fmt_short(), "withdrew a post");
        self.let_go_unused(community)?;
        Ok(withdrawal)
    }

    /// Lets go of the files only a post that's no longer shown wanted.
    fn let_go_unused(&self, community: &CommunityId) -> Result<()> {
        let freed = self.db.release_unused_community_files(community)?;
        self.letting_go
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(freed);
        Ok(())
    }

    /// Writes a community delete for each placement in `community` whose
    /// post this node knows its author deleted, and that has none yet
    /// (6.0g). The owner's own placements: signed by the owner, with no
    /// proof. Anyone else's: with the post's own signed delete as the
    /// proof, signed with a key made for that one record and thrown
    /// away, so the record says nothing of who subscribes here or whose
    /// node held the delete. The node does this by itself, whoever its
    /// owner is there. Returns how many it wrote.
    pub(crate) fn carry_deletes(&self, community: &CommunityId) -> Result<usize> {
        let owner = self.signer.identity();
        let mut written = 0;
        for due in self.db.placements_to_delete(community)? {
            let stored = if due.author == owner {
                self.sign_community(
                    community,
                    CommunityBody::Delete(CommunityDelete::own(due.placement)),
                )
                .map(|_| ())
            } else {
                let key = SecretKey::generate();
                let record = CommunityRecord {
                    actor: key.public(),
                    published: osp_proto::rfc3339_from_ms(now_ms() as u64),
                    community: Some(*community),
                    body: CommunityBody::Delete(CommunityDelete {
                        object: due.placement,
                        proof: Some(Box::new(due.proof)),
                    }),
                };
                SignedObject::sign(&key, &Payload::Community(record)).and_then(|obj| {
                    match self.receive_community(&obj, None)? {
                        Received::Stored { .. } | Received::Had | Received::Unneeded => Ok(()),
                        other => anyhow::bail!("the carried delete wasn't stored: {other:?}"),
                    }
                })
            };
            match stored {
                Ok(()) => {
                    written += 1;
                    info!(
                        %community,
                        placement = %due.placement.fmt_short(),
                        own = due.author == owner,
                        "wrote the delete of a deleted post's placement"
                    );
                }
                Err(e) => debug!(%community, "a placement's delete wasn't written: {e:#}"),
            }
        }
        if written > 0 {
            self.let_go_unused(community)?;
        }
        Ok(written)
    }

    /// The owner, a moderator, closes the thread `post` starts in
    /// `community` (6.3): replies dated from now on are out, on every
    /// node, until it's reopened. Returns the closure.
    pub(crate) fn close_thread(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<ObjectId> {
        self.membership_ready(community)?;
        let thread = thread_id(community, post);
        let end = self.db.closing_end(community, &thread)?;
        ensure!(
            end.as_ref()
                .is_none_or(|l| l.kind == ClosingKind::Reopening),
            "that thread is closed already"
        );
        let closure = self.sign_community(
            community,
            CommunityBody::ThreadClosure(ThreadClosure {
                thread,
                after: end.map(|l| l.id),
            }),
        )?;
        info!(%community, post = %post.fmt_short(), "closed a thread");
        Ok(closure)
    }

    /// The owner, a moderator, reopens the thread `post` starts in
    /// `community`: replies dated from now on are in again. Returns the
    /// reopening.
    pub(crate) fn reopen_thread(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<ObjectId> {
        self.membership_ready(community)?;
        let thread = thread_id(community, post);
        let end = self
            .db
            .closing_end(community, &thread)?
            .filter(|l| l.kind == ClosingKind::Closure)
            .context("that thread isn't closed")?;
        let reopening = self.sign_community(
            community,
            CommunityBody::ThreadReopening(ThreadReopening { closure: end.id }),
        )?;
        info!(%community, post = %post.fmt_short(), "reopened a thread");
        Ok(reopening)
    }

    /// Where the post stands in `community` by its author's placements
    /// held here, if any is, and whether its thread is closed now.
    pub(crate) fn post_state(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<(Option<PostState>, bool)> {
        let author = self
            .db
            .placements_of(community, post)?
            .first()
            .map(|p| p.author);
        let state = match author {
            Some(author) => self.db.post_state(community, post, &author)?,
            None => None,
        };
        let closed = self
            .db
            .thread_closed_at(community, &thread_id(community, post), now_ms())?;
        Ok((
            state.map(|s| match s {
                community_threads::PostState::Shown => PostState::Shown,
                community_threads::PostState::NotShown => PostState::NotShown,
                community_threads::PostState::Withdrawn => PostState::Withdrawn,
                community_threads::PostState::Deleted => PostState::Deleted,
            }),
            closed,
        ))
    }

    /// The placements of `post` this node holds in `community`, oldest
    /// first, and the one the owner asked for that isn't signed yet, with
    /// why.
    pub(crate) fn placements(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<(Vec<PlacementInfo>, Option<PlacementWaiting>)> {
        let held = self
            .db
            .placements_of(community, post)?
            .into_iter()
            .map(|p| PlacementInfo {
                placement: p.id,
                published_ms: p.published_ms,
                confirmed: p.confirmed,
                shown: p.shown && !p.confirmed,
                receipts: p.receipts as u32,
            })
            .collect();
        Ok((held, self.placement_waiting(community, post)?))
    }

    /// The placement of `post` the owner asked for in `community` that
    /// isn't signed yet, and why not: the first thing in its way now.
    pub(crate) fn placement_waiting(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<Option<PlacementWaiting>> {
        let Some(requested_ms) = self.db.placing_asked_at(community, post)? else {
            return Ok(None);
        };
        let now = now_ms();
        let allowed = self
            .placeable(post)
            .and_then(|_| self.may_place(community, post, now));
        let why = match allowed {
            Err(e) => format!("{e:#}"),
            Ok(Placing {
                authority: Authority::Sponsorship { sponsorship, .. },
                ..
            }) if !self.db.goes_sponsored(community, post, &sponsorship, now)? => {
                SPONSORED_SINCE.into()
            }
            Ok(_)
                if self
                    .db
                    .list_served_since(community, now - placement::LIST_READ_WITHIN_MS)? =>
            {
                "your node signs it in its next round".into()
            }
            Ok(_) => NO_NODE_HAS_READ.into(),
        };
        Ok(Some(PlacementWaiting { requested_ms, why }))
    }

    /// A round's work on `community`'s placements, after its lists were
    /// pulled: the owner's own that wait are signed if a node has read
    /// this one's list, those that wait for their receipts are looked at
    /// again, receipts whose vouchers were walked since are counted, those
    /// shown for 72 hours without two receipts stop being shown, and the
    /// owner's receipts are signed.
    pub(crate) fn placements_round(&self, community: &CommunityId) -> Result<()> {
        let now = now_ms();
        if let Err(e) = self.sign_waiting(community, now) {
            debug!(%community, "the owner's waiting placements: {e:#}");
        }
        let taken = self
            .db
            .retry_unproved(community, now, |o| self.verify_received(o))?;
        let round = self.db.placements_round(community, now)?;
        // A post this node knows its author deleted: each placement of
        // it gets its delete, the author's own or carried (6.0g).
        if let Err(e) = self.carry_deletes(community) {
            debug!(%community, "the deletes of deleted posts' placements: {e:#}");
        }
        // Replies that waited for a voucher its walk has decided since,
        // or for a thread this node shows now (6.2).
        let replies = self
            .db
            .retry_replies(community, now, |o| self.verify_received(o))?;
        if replies > 0 {
            debug!(%community, replies, "waiting replies taken");
        }
        if round.unshown > 0 || round.refused > 0 {
            // Files only an unconfirmed placement wanted are let go.
            let freed = self.db.release_unused_community_files(community)?;
            self.letting_go
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend(freed);
        }
        if taken > 0 || round != Default::default() {
            debug!(%community, taken, ?round, "placements looked at");
        }
        self.witness(community, now)
    }

    /// Signs the owner's receipts for `community`'s placements (module
    /// docs). Signs nothing while the node can't tell that what it holds
    /// is current.
    fn witness(&self, community: &CommunityId, now: i64) -> Result<()> {
        let Some(subscription) = self.db.subscription(community)? else {
            return Ok(());
        };
        if subscription.state != SubscriptionState::Active
            || subscription.out_of_date
            || self.db.catching_up(community)?
            || !self.db.membership_settled(community)?
            || !self.db.authority_lists_read(community, now)?
        {
            return Ok(());
        }
        let owner = self.signer.identity();
        for (placement, member_basis) in self.db.placements_to_witness(community, &owner, now)? {
            let signed = self.sign_community(
                community,
                CommunityBody::Receipt(Receipt {
                    placement,
                    member_basis,
                }),
            );
            match signed {
                Ok(_) => {
                    info!(%community, placement = %placement.fmt_short(), "witnessed a placement")
                }
                Err(e) => debug!(%community, "a receipt wasn't signed: {e:#}"),
            }
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "sim"))]
mod tests {
    use osp_proto::{
        CommunityRecord, Note, PublicKey, SecretKey,
        community::{Beside, CommunityRequest, CommunityResponse, FixtureFounding, Scope},
        placement::Authority,
        rpc::{ClientRequest, ClientResponse},
        sponsorship::{Sponsorship, SponsorshipWithdrawal, WriterBasis},
        standing::IssuerBasis,
    };

    use super::*;
    use crate::{
        Config, Node, SimSettings,
        db::community_placements::AUTHORITY_SCOPES,
        simnet::{Link, SimNet},
    };

    const SCOPES: [Scope; 6] = [
        Scope::Administration,
        Scope::Moderation,
        Scope::Membership,
        Scope::Content,
        Scope::Discussion,
        Scope::Discovery,
    ];

    fn signed(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
        SignedObject::sign(
            by,
            &Payload::Community(CommunityRecord {
                actor: by.public(),
                published: osp_proto::rfc3339_from_ms(now_ms() as u64),
                community,
                body,
            }),
        )
        .unwrap()
    }

    /// A community Alice founds now, with Kim a founding member, that
    /// Kim's node subscribes to; and Alice's placement of a post of
    /// hers, which the node takes as from a peer.
    async fn placed(kim: &Node, alice: &SecretKey, name: &str) -> (CommunityId, SignedObject) {
        let core = &kim.core;
        let found = signed(
            alice,
            None,
            CommunityBody::FixtureFounding(FixtureFounding {
                name: name.into(),
                members: vec![alice.public(), kim.identity()],
                rules: String::new(),
                founders: vec![alice.public()],
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
        );
        let c = CommunityId::of_founding(found.id());
        core.receive_community(&found, None).unwrap();
        kim.subscribe_community(&c, None).await.unwrap();
        core.db.membership_read(&c).unwrap();
        let post = SignedObject::sign(
            alice,
            &Payload::Note(Note {
                actor: alice.public(),
                content: format!("Tomatoes in {name}"),
                published: osp_proto::rfc3339_from_ms(now_ms() as u64),
                attachment: Vec::new(),
                in_reply_to: None,
            }),
        )
        .unwrap();
        let placement = signed(
            alice,
            Some(c),
            CommunityBody::Placement(Placement {
                post: post.id(),
                media: Vec::new(),
                authority: Authority::Writer {
                    writer_basis: WriterBasis::Founding,
                    member_basis: IssuerBasis::Founding,
                },
                after: None,
            }),
        );
        let peer = SecretKey::generate().public();
        let got = core
            .receive_community_beside(
                &placement,
                Some(&crate::db::community::Came::Post(post.clone())),
                Some(peer),
                None,
            )
            .unwrap();
        assert!(matches!(got, Received::Stored { .. }), "{got:?}");
        (c, placement)
    }

    const HOUR: i64 = 60 * 60 * 1000;

    async fn spawn(home: &std::path::Path, net: &SimNet) -> Node {
        let sim = SimSettings {
            network: Some(net.link(Link::default())),
            ..SimSettings::default()
        };
        Node::spawn_sim(home, sim).await.unwrap()
    }

    /// A community Alice founds now with these founders and founding
    /// members, that the node subscribes to, its membership settled.
    async fn founded(
        node: &Node,
        alice: &SecretKey,
        name: &str,
        founders: Vec<PublicKey>,
        members: Vec<PublicKey>,
    ) -> CommunityId {
        let found = signed(
            alice,
            None,
            CommunityBody::FixtureFounding(FixtureFounding {
                name: name.into(),
                members,
                rules: String::new(),
                founders,
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
        );
        let c = CommunityId::of_founding(found.id());
        node.core.receive_community(&found, None).unwrap();
        node.subscribe_community(&c, None).await.unwrap();
        node.core.db.membership_read(&c).unwrap();
        c
    }

    /// A post the node's owner writes.
    async fn posted(node: &Node, text: &str) -> ObjectId {
        let req = ClientRequest::Post {
            content: text.into(),
            attachments: vec![],
            uploads: vec![],
            upload: None,
        };
        match node.handle(req).await {
            ClientResponse::Posted { id } => id,
            other => panic!("{other:?}"),
        }
    }

    /// Some node, one this node has never seen, reads its list of the
    /// community's records in `scope` to the end.
    fn list_is_read(node: &Node, community: CommunityId, scope: Scope) {
        let stranger = SecretKey::generate().public();
        let req = CommunityRequest::Ids {
            community,
            scope,
            after: 0,
            epoch: String::new(),
            since_ms: None,
        };
        let listed = node.core.answer_community(&req, &stranger).unwrap();
        assert!(matches!(listed, CommunityResponse::Ids { more: false, .. }));
    }

    /// The placements of `post` the node holds, and why one waits.
    fn stands(
        node: &Node,
        c: &CommunityId,
        post: &ObjectId,
    ) -> (Vec<PlacementInfo>, Option<String>) {
        let (held, waiting) = node.core.placements(c, post).unwrap();
        (held, waiting.map(|w| w.why))
    }

    /// Kim founds Gardeners on her node and places its first post before
    /// any other node has subscribed. No node could witness it in its
    /// first day, so her node holds it, unsigned: through its rounds,
    /// through a list read 25 hours ago, through a read of another list,
    /// and through a restart. Once some node has read its list of the
    /// community's posts to the end, the next round signs it, dated then.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_placement_waits_unsigned_until_a_node_reads_the_list_of_posts() {
        let dir = tempfile::tempdir().unwrap();
        let net = SimNet::new(614);
        let mut config = Config::local_test("Kim");
        config.endpoints.enabled = true;
        Node::init(dir.path(), &config).unwrap();
        let kim = spawn(dir.path(), &net).await;
        let me = kim.identity();
        let c = founded(
            &kim,
            &SecretKey::generate(),
            "Gardeners",
            vec![me],
            vec![me],
        )
        .await;
        let tomatoes = posted(&kim, "Tomatoes").await;

        let asked = now_ms();
        assert_eq!(kim.core.place(&c, tomatoes).unwrap(), None);
        let (held, why) = stands(&kim, &c, &tomatoes);
        assert!(held.is_empty());
        assert!(why.unwrap().contains("no node has read"));
        // Asked again: the same request, as first asked.
        assert_eq!(kim.core.place(&c, tomatoes).unwrap(), None);
        let first_asked = kim
            .core
            .db
            .placing_asked_at(&c, &tomatoes)
            .unwrap()
            .unwrap();
        assert!(first_asked >= asked);

        kim.core.placements_round(&c).unwrap();
        kim.core
            .db
            .set_list_served(&c, now_ms() - 25 * HOUR)
            .unwrap();
        kim.core.placements_round(&c).unwrap();
        list_is_read(&kim, c, Scope::Membership);
        kim.core.placements_round(&c).unwrap();
        assert!(stands(&kim, &c, &tomatoes).0.is_empty());

        kim.shutdown().await.unwrap();
        let kim = spawn(dir.path(), &net).await;
        kim.core.placements_round(&c).unwrap();
        let (held, why) = stands(&kim, &c, &tomatoes);
        assert!(held.is_empty());
        assert!(why.unwrap().contains("no node has read"));
        assert_eq!(
            kim.core.db.placing_asked_at(&c, &tomatoes).unwrap(),
            Some(first_asked)
        );

        // The read alone signs nothing: the node's next round does.
        let read = now_ms();
        list_is_read(&kim, c, Scope::Content);
        let (held, why) = stands(&kim, &c, &tomatoes);
        assert!(held.is_empty());
        assert!(why.unwrap().contains("next round"));
        kim.core.placements_round(&c).unwrap();
        let (held, why) = stands(&kim, &c, &tomatoes);
        assert_eq!(why, None);
        let [placed] = &held[..] else {
            panic!("{held:?}");
        };
        assert!(placed.shown && !placed.confirmed && placed.published_ms >= read);
        assert_eq!(kim.core.db.placing_asked(&c).unwrap(), Vec::new());

        // With a node reading its list, the next is signed as it's asked
        // for.
        let beans = posted(&kim, "Beans").await;
        assert!(kim.core.place(&c, beans).unwrap().is_some());
        assert_eq!(stands(&kim, &c, &beans).1, None);
        kim.shutdown().await.unwrap();
    }

    /// Kim is a Reader in Bakers, where Alice and Bob are the founders,
    /// and Alice sponsors five posts of hers. No node reads Kim's yet, so
    /// each placement she asks for waits. She takes the first back. She
    /// deletes the second post. Alice withdraws the third's sponsorship.
    /// Then a node reads Kim's list, and her node's round checks each
    /// again before it signs: only the fourth and fifth are placed. The
    /// second's request is dropped; the third's goes on waiting and says
    /// why. Bob sponsors that post, which she hadn't asked for: it waits for
    /// her word, and is placed with his once she says so. Leaving the
    /// community forgets what still waits.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_waiting_placement_is_checked_again_when_it_is_signed() {
        let dir = tempfile::tempdir().unwrap();
        let net = SimNet::new(615);
        let mut config = Config::local_test("Kim");
        config.endpoints.enabled = true;
        Node::init(dir.path(), &config).unwrap();
        let kim = spawn(dir.path(), &net).await;
        let core = &kim.core;
        let (alice, bob) = (SecretKey::generate(), SecretKey::generate());
        let me = kim.identity();
        let founders = vec![alice.public(), bob.public()];
        let members = vec![alice.public(), bob.public(), me];
        let c = founded(&kim, &alice, "Bakers", founders, members).await;
        let sponsor = |by: &SecretKey, post: ObjectId| {
            let s = signed(
                by,
                Some(c),
                CommunityBody::Sponsorship(Sponsorship {
                    post,
                    author: me,
                    writer_basis: WriterBasis::Founding,
                    member_basis: IssuerBasis::Founding,
                }),
            );
            let got = core.receive_community(&s, None).unwrap();
            assert!(matches!(got, Received::Stored { .. }), "{got:?}");
            s
        };
        let mut posts = Vec::new();
        let mut sponsorships = Vec::new();
        for text in ["Rye", "Wheat", "Spelt", "Oats", "Barley"] {
            let post = posted(&kim, text).await;
            // Unsponsored, it isn't even asked for.
            let err = core.place(&c, post).unwrap_err();
            assert!(format!("{err:#}").contains("no sponsorship"), "{err:#}");
            sponsorships.push(sponsor(&alice, post));
            assert_eq!(core.place(&c, post).unwrap(), None);
            posts.push(post);
        }
        let [rye, wheat, spelt, oats, barley] = posts[..] else {
            unreachable!();
        };
        assert_eq!(core.db.placing_asked(&c).unwrap(), posts);

        // Taken back, once.
        core.cancel_placing(&c, &rye).unwrap();
        assert!(core.cancel_placing(&c, &rye).is_err());
        // Deleted.
        let deleted = kim.handle(ClientRequest::Delete { id: wheat }).await;
        assert!(matches!(deleted, ClientResponse::Ok), "{deleted:?}");
        // Its sponsorship withdrawn.
        let withdrawal = signed(
            &alice,
            Some(c),
            CommunityBody::SponsorshipWithdrawal(SponsorshipWithdrawal {
                sponsorship: sponsorships[2].id(),
            }),
        );
        core.receive_community(&withdrawal, None).unwrap();

        list_is_read(&kim, c, Scope::Content);
        core.placements_round(&c).unwrap();
        assert_eq!(stands(&kim, &c, &rye), (Vec::new(), None));
        assert_eq!(stands(&kim, &c, &wheat), (Vec::new(), None));
        let (held, why) = stands(&kim, &c, &spelt);
        assert!(held.is_empty());
        assert!(why.unwrap().contains("no sponsorship"));
        for (post, sponsorship) in [(oats, &sponsorships[3]), (barley, &sponsorships[4])] {
            let (held, why) = stands(&kim, &c, &post);
            assert_eq!(why, None);
            let [placed] = &held[..] else {
                panic!("{held:?}");
            };
            let record = core
                .db
                .community_record(&placed.placement)
                .unwrap()
                .unwrap();
            let Ok(Payload::Community(record)) = record.verify() else {
                panic!("not a community record");
            };
            let CommunityBody::Placement(p) = record.body else {
                panic!("not a placement");
            };
            assert_eq!(
                p.authority,
                Authority::Sponsorship {
                    sponsorship: sponsorship.id(),
                    sponsor: alice.public(),
                }
            );
        }
        assert_eq!(core.db.placing_asked(&c).unwrap(), vec![spelt]);

        // Bob sponsors it. She hadn't asked for that, so it's placed once
        // she says so again (ADR 0048, "Asking for a sponsor").
        sponsor(&bob, spelt);
        core.placements_round(&c).unwrap();
        let (held, why) = stands(&kim, &c, &spelt);
        assert_eq!((held.len(), why.as_deref()), (0, Some(SPONSORED_SINCE)));
        assert!(core.place(&c, spelt).unwrap().is_some());
        let (held, why) = stands(&kim, &c, &spelt);
        assert!(held.len() == 1 && why.is_none(), "{held:?} {why:?}");
        // Had her node stopped right after it signed, the request would be
        // here still. It's done, and doesn't place the post again a day
        // later.
        core.db.ask_placing(&c, &spelt, now_ms()).unwrap();
        core.placements_round(&c).unwrap();
        assert_eq!(core.db.placing_asked(&c).unwrap(), Vec::new());

        // What still waits is forgotten with the subscription. The last
        // read of the list is 25 hours old by now.
        core.db.set_list_served(&c, now_ms() - 25 * HOUR).unwrap();
        let rice = posted(&kim, "Rice").await;
        sponsor(&alice, rice);
        assert_eq!(core.place(&c, rice).unwrap(), None);
        assert_eq!(core.db.placing_asked(&c).unwrap(), vec![rice]);
        core.unsubscribe(&c).await.unwrap();
        assert_eq!(core.db.placing_asked(&c).unwrap(), Vec::new());
        assert!(!core.db.list_served_since(&c, 0).unwrap());
        kim.shutdown().await.unwrap();
    }

    /// Kim asks for two posts to be placed, and a node reads her list.
    /// She takes the first back before her node's round: it's never
    /// signed, in that round or after. Her cancel of the second comes
    /// from another task at the worst moment, when the round has chosen
    /// the request and checked it and is about to sign. It doesn't return
    /// while the round holds its turn. The round signs, and then the
    /// cancel is told it's too late. Before the turn was held, that cancel
    /// returned success and the placement was signed all the same.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_request_is_signed_or_taken_back_and_never_both() {
        use std::{sync::mpsc, time::Duration};

        let dir = tempfile::tempdir().unwrap();
        let net = SimNet::new(616);
        let mut config = Config::local_test("Kim");
        config.endpoints.enabled = true;
        Node::init(dir.path(), &config).unwrap();
        let kim = spawn(dir.path(), &net).await;
        let me = kim.identity();
        let c = founded(
            &kim,
            &SecretKey::generate(),
            "Gardeners",
            vec![me],
            vec![me],
        )
        .await;
        let weeds = posted(&kim, "Weeds").await;
        let tomatoes = posted(&kim, "Tomatoes").await;
        assert_eq!(kim.core.place(&c, weeds).unwrap(), None);
        assert_eq!(kim.core.place(&c, tomatoes).unwrap(), None);
        list_is_read(&kim, c, Scope::Content);
        kim.core.cancel_placing(&c, &weeds).unwrap();

        // Her cancel of the second, from another thread, as the round is
        // about to sign: the thread says when it's about to ask, and what
        // it was told.
        let (started, starts) = mpsc::channel();
        let (answered, answers) = mpsc::channel::<Result<(), String>>();
        let answers = std::sync::Arc::new(std::sync::Mutex::new(answers));
        let (core, waits) = (kim.core.clone(), answers.clone());
        let mut asked = false;
        BEFORE_SIGNING.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                assert!(!asked, "one request is left to sign");
                asked = true;
                let (core, started, answered) = (core.clone(), started.clone(), answered.clone());
                std::thread::spawn(move || {
                    started.send(()).unwrap();
                    let told = core.cancel_placing(&c, &tomatoes);
                    answered.send(told.map_err(|e| format!("{e:#}"))).unwrap();
                });
                starts.recv().unwrap();
                // It has no answer while the round holds its turn.
                let early = waits
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_millis(100));
                assert_eq!(early, Err(mpsc::RecvTimeoutError::Timeout));
            }))
        });
        kim.core.placements_round(&c).unwrap();
        BEFORE_SIGNING.with(|hook| *hook.borrow_mut() = None);

        let told = answers.lock().unwrap().recv().unwrap();
        assert!(
            told.as_ref().is_err_and(|e| e.contains("too late")),
            "{told:?}"
        );
        let (held, why) = stands(&kim, &c, &tomatoes);
        assert!(held.len() == 1 && why.is_none(), "{held:?} {why:?}");
        // Asked again once it's signed: too late, as before.
        let err = kim.core.cancel_placing(&c, &tomatoes).unwrap_err();
        assert!(format!("{err:#}").contains("too late"), "{err:#}");

        // The one taken back in time was never signed, and isn't later.
        kim.core.placements_round(&c).unwrap();
        assert_eq!(stands(&kim, &c, &weeds), (Vec::new(), None));
        let err = kim.core.cancel_placing(&c, &weeds).unwrap_err();
        assert!(format!("{err:#}").contains("no placement of that post is waiting"));
        kim.shutdown().await.unwrap();
    }

    fn receipts(kim: &Node, placement: &SignedObject) -> usize {
        kim.core
            .db
            .placement_state(&placement.id())
            .unwrap()
            .unwrap()
            .receipts
    }

    /// Kim, a member, holds Alice's placement. Her node signs no receipt
    /// until it has read a peer's lists to their end in the last hour, in
    /// each scope authority is read from; nor while the community is
    /// catching up after lacking room. Then it signs one, by itself, and
    /// never a second.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_node_that_is_behind_or_catching_up_signs_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let net = SimNet::new(611);
        let mut config = Config::local_test("Kim");
        config.endpoints.enabled = true;
        Node::init(dir.path(), &config).unwrap();
        let sim = SimSettings {
            network: Some(net.link(Link::default())),
            ..SimSettings::default()
        };
        let kim = Node::spawn_sim(dir.path(), sim).await.unwrap();
        let alice = SecretKey::generate();
        let core = &kim.core;
        let db = &core.db;
        let (gardeners, tomatoes) = placed(&kim, &alice, "Gardeners").await;
        let (bakers, bread) = placed(&kim, &alice, "Bakers").await;

        // Nothing read from a peer yet.
        core.placements_round(&gardeners).unwrap();
        assert_eq!(receipts(&kim, &tomatoes), 0);
        // Read an hour ago, and one scope not at all.
        let now = now_ms();
        for scope in AUTHORITY_SCOPES {
            db.list_read(&gardeners, scope, now - 60 * 60 * 1000)
                .unwrap();
        }
        core.placements_round(&gardeners).unwrap();
        assert_eq!(receipts(&kim, &tomatoes), 0);
        for scope in &AUTHORITY_SCOPES[1..] {
            db.list_read(&gardeners, *scope, now).unwrap();
        }
        core.placements_round(&gardeners).unwrap();
        assert_eq!(receipts(&kim, &tomatoes), 0);

        // Bakers is read, and catching up: nothing.
        for scope in AUTHORITY_SCOPES {
            db.list_read(&bakers, scope, now).unwrap();
        }
        db.mark_out_of_date(&bakers).unwrap();
        assert!(db.catching_up(&bakers).unwrap());
        core.placements_round(&bakers).unwrap();
        assert_eq!(receipts(&kim, &bread), 0);

        // Gardeners read now in every scope: Kim's receipt, once.
        db.list_read(&gardeners, AUTHORITY_SCOPES[0], now).unwrap();
        for _ in 0..2 {
            core.placements_round(&gardeners).unwrap();
            assert_eq!(receipts(&kim, &tomatoes), 1);
        }
        assert_eq!(receipts(&kim, &bread), 0);
        let mine: Vec<SignedObject> = db
            .community_ids(&gardeners, Scope::Content, 0, 100)
            .unwrap()
            .into_iter()
            .filter(|r| r.kind == "receipt")
            .map(|r| db.community_record(&r.id).unwrap().unwrap())
            .collect();
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].signer(), kim.identity());

        // Bakers has caught up: its turn.
        for scope in SCOPES {
            db.scope_read(&bakers, scope).unwrap();
        }
        assert!(!db.catching_up(&bakers).unwrap());
        core.placements_round(&bakers).unwrap();
        assert_eq!(receipts(&kim, &bread), 1);
        kim.shutdown().await.unwrap();
    }

    /// A visitor's node reads the community's posts from this one
    /// without subscribing (change 11's content half): asked by an
    /// endpoint it has never seen, the node lists the placement and
    /// sends it with its post beside it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_stranger_is_answered_with_the_placement_and_its_post() {
        let dir = tempfile::tempdir().unwrap();
        let net = SimNet::new(612);
        let mut config = Config::local_test("Kim");
        config.endpoints.enabled = true;
        Node::init(dir.path(), &config).unwrap();
        let sim = SimSettings {
            network: Some(net.link(Link::default())),
            ..SimSettings::default()
        };
        let kim = Node::spawn_sim(dir.path(), sim).await.unwrap();
        let alice = SecretKey::generate();
        let (community, placement) = placed(&kim, &alice, "Gardeners").await;
        let visitor = SecretKey::generate().public();
        let listed = kim
            .core
            .answer_community(
                &CommunityRequest::Ids {
                    community,
                    scope: Scope::Content,
                    after: 0,
                    epoch: String::new(),
                    since_ms: None,
                },
                &visitor,
            )
            .unwrap();
        let CommunityResponse::Ids { records, more, .. } = listed else {
            panic!("{listed:?}");
        };
        assert!(!more);
        assert_eq!(
            records.iter().map(|r| r.id).collect::<Vec<_>>(),
            vec![placement.id()]
        );
        let got = kim
            .core
            .answer_community(
                &CommunityRequest::Get {
                    community,
                    ids: vec![placement.id()],
                },
                &visitor,
            )
            .unwrap();
        let CommunityResponse::Records { records, beside } = got else {
            panic!("{got:?}");
        };
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id(), placement.id());
        let [Beside { record, post, .. }] = &beside[..] else {
            panic!("{beside:?}");
        };
        assert_eq!(*record, placement.id());
        let post = post.as_ref().unwrap();
        assert_eq!(post.signer(), alice.public());
        let Ok(Payload::Note(note)) = post.verify() else {
            panic!("not a post");
        };
        assert_eq!(note.content, "Tomatoes in Gardeners");
        kim.shutdown().await.unwrap();
    }
}
