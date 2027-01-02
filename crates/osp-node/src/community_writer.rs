//! Writer, the owner's side (ADR 0048 §5.4, part 5.4b): nominating,
//! recognizing, accepting and resigning, and the lists the owner reads.
//! Each record is signed with the node's identity and stored through the
//! checking path, like anyone's; the checks before it say in plain words
//! why the node won't sign.

use anyhow::{Result, ensure};
use iroh::PublicKey;
use osp_proto::{
    CommunityBody, ObjectId,
    community::CommunityId,
    rpc::{SubscriptionState, WriterOffer, WriterSuggestion},
    writer::{ModeratorBasis, Nomination, WriterAcceptance, WriterRecognition, WriterResignation},
};
use tracing::info;

use crate::{
    db::{
        activity::{offer_key, suggested_key},
        now_ms,
    },
    node::Core,
};

impl Core {
    /// Writer actions need the community active here, so its records are
    /// current and the record goes out.
    pub(crate) fn writer_ready(&self, community: &CommunityId) -> Result<()> {
        let state = self.db.subscription(community)?.map(|s| s.state);
        ensure!(state.is_some(), "not subscribed to that community");
        ensure!(
            state == Some(SubscriptionState::Active),
            "that community is paused or still being checked here"
        );
        Ok(())
    }

    /// Acting as a member waits until the owner's own membership is
    /// settled here: their links all held again and any earlier leaving
    /// decided (ADR 0048, "Rejoining"). Giving a role up never waits.
    pub(crate) fn membership_ready(&self, community: &CommunityId) -> Result<()> {
        self.writer_ready(community)?;
        ensure!(
            self.db.membership_settled(community)?,
            "your membership there isn't settled on this node yet: `osp community list` says why"
        );
        Ok(())
    }

    /// The owner suggests `subject` to the moderators.
    pub(crate) fn nominate(&self, community: &CommunityId, subject: PublicKey) -> Result<()> {
        self.membership_ready(community)?;
        self.db
            .check_nominate(community, &self.signer.identity(), &subject, now_ms())?;
        self.sign_community(community, CommunityBody::Nomination(Nomination { subject }))?;
        info!(%community, subject = %subject.fmt_short(), "nominated as a Writer");
        Ok(())
    }

    /// The owner, a founder, recognizes `subject`, a Reader, as a Writer.
    pub(crate) fn recognize_writer(
        &self,
        community: &CommunityId,
        subject: PublicKey,
    ) -> Result<ObjectId> {
        self.membership_ready(community)?;
        let member_basis =
            self.db
                .check_recognize(community, &self.signer.identity(), &subject, now_ms())?;
        let id = self.sign_community(
            community,
            CommunityBody::WriterRecognition(WriterRecognition {
                subject,
                moderator_basis: ModeratorBasis::Founding,
                member_basis,
            }),
        )?;
        self.db
            .mark_activity_read(&[suggested_key(community, &subject)], None, true)?;
        info!(%community, subject = %subject.fmt_short(), "offered Writer");
        Ok(id)
    }

    /// The offers made to the owner they can still accept, each with its
    /// moderator's name where the node has it.
    pub(crate) fn writer_offers(&self, community: &CommunityId) -> Result<Vec<WriterOffer>> {
        let mut offers = self
            .db
            .writer_offers(community, &self.signer.identity(), now_ms())?;
        for offer in &mut offers {
            offer.moderator_name = self.community_person_name(community, &offer.moderator)?;
        }
        Ok(offers)
    }

    /// The owner accepts an offer to be a Writer.
    pub(crate) fn accept_writer(
        &self,
        community: &CommunityId,
        recognition: ObjectId,
    ) -> Result<()> {
        self.membership_ready(community)?;
        self.db
            .check_accept(community, &self.signer.identity(), &recognition, now_ms())?;
        self.sign_community(
            community,
            CommunityBody::WriterAcceptance(WriterAcceptance { recognition }),
        )?;
        self.db
            .mark_activity_read(&[offer_key(community, &recognition)], None, true)?;
        info!(%community, "accepted being a Writer");
        Ok(())
    }

    /// The owner gives up being a Writer: every recognition they accepted
    /// and haven't resigned.
    pub(crate) fn resign_writer(&self, community: &CommunityId) -> Result<()> {
        self.writer_ready(community)?;
        let open = self
            .db
            .writer_to_resign(community, &self.signer.identity())?;
        ensure!(
            !open.is_empty(),
            "you haven't accepted being a Writer there"
        );
        for recognition in open {
            self.sign_community(
                community,
                CommunityBody::WriterResignation(WriterResignation { recognition }),
            )?;
        }
        info!(%community, "resigned as a Writer");
        Ok(())
    }

    pub(crate) fn writer_suggestions(
        &self,
        community: &CommunityId,
    ) -> Result<Vec<WriterSuggestion>> {
        self.writer_ready(community)?;
        let mut suggestions =
            self.db
                .writer_suggestions(community, &self.signer.identity(), now_ms())?;
        for s in &mut suggestions {
            s.name = self.community_person_name(community, &s.subject)?;
        }
        Ok(suggestions)
    }
}
