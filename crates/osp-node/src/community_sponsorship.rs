//! Sponsorship, the owner's side (ADR 0048 §5.5): sponsoring someone
//! else's post and withdrawing a sponsorship. Each record is signed with
//! the node's identity and stored through the checking path, like anyone's;
//! the checks before it say in plain words why the node won't sign.
//! Sponsoring needs current authority and stays within the issuing limits;
//! withdrawing never waits and is never limited.

use anyhow::Result;
use iroh::PublicKey;
use osp_proto::{
    CommunityBody, ObjectId,
    community::CommunityId,
    sponsorship::{Sponsorship, SponsorshipWithdrawal},
};
use tracing::info;

use crate::{db::now_ms, node::Core};

impl Core {
    /// The owner, a Writer, moderator or founder, sponsors `post` by
    /// `author`.
    pub(crate) fn sponsor(
        &self,
        community: &CommunityId,
        post: ObjectId,
        author: PublicKey,
    ) -> Result<ObjectId> {
        self.membership_ready(community)?;
        let (writer_basis, member_basis) = self.db.check_sponsor_within(
            community,
            &self.signer.identity(),
            &author,
            now_ms(),
            !self.sim.ignore_sponsoring_limits,
        )?;
        let id = self.sign_community(
            community,
            CommunityBody::Sponsorship(Sponsorship {
                post,
                author,
                writer_basis,
                member_basis,
            }),
        )?;
        // Somebody who asked for it has it.
        self.db.forget_asked(community, &post, None)?;
        info!(%community, author = %author.fmt_short(), "sponsored a post");
        Ok(id)
    }

    /// The owner withdraws a sponsorship of theirs: no later placement
    /// under it.
    pub(crate) fn withdraw_sponsorship(
        &self,
        community: &CommunityId,
        sponsorship: ObjectId,
    ) -> Result<()> {
        self.writer_ready(community)?;
        self.db
            .check_withdraw_sponsorship(community, &self.signer.identity(), &sponsorship)?;
        self.sign_community(
            community,
            CommunityBody::SponsorshipWithdrawal(SponsorshipWithdrawal { sponsorship }),
        )?;
        info!(%community, "withdrew a sponsorship");
        Ok(())
    }
}
