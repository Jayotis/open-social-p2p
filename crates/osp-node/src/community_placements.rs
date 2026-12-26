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
//! **Witnessing.** Each round, after the community's lists are pulled, the
//! node signs a receipt for each placement it could have refused: one it
//! holds with its post, dated in the last 24 hours, whose authority is
//! good by the node's records now, that fewer than two receipts are held
//! for. Only if the owner is a recognized member, is neither its author
//! nor its sponsor, and the node isn't behind: a node that hasn't read a
//! peer's lists to their end in the last hour, or that's catching up,
//! signs nothing, so it can't put its name to a placement whose
//! sponsorship was withdrawn while it was away.

use anyhow::{Context, Result, ensure};
use osp_proto::{
    CommunityBody, ObjectId, Payload,
    community::CommunityId,
    placement::{self, Placement, Receipt},
    rpc::{PlacementInfo, SubscriptionState},
};
use tracing::{debug, info};

use crate::{
    community::NO_ROOM_FOR_OWN,
    db::{community::Received, now_ms},
    node::Core,
};

impl Core {
    /// The owner places their `post` in `community` as a thread.
    pub(crate) fn place(&self, community: &CommunityId, post: ObjectId) -> Result<ObjectId> {
        self.membership_ready(community)?;
        let owner = self.signer.identity();
        let signed = self
            .db
            .get_object(&post)?
            .context("this node doesn't hold that post")?;
        ensure!(
            signed.signer() == owner,
            "only a post's author can place it: that one isn't yours"
        );
        ensure!(
            !self.db.is_tombstoned(&post)?,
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
        let placing = self.db.check_place(community, &owner, &post, now_ms())?;
        let obj = self.sign_community_record(
            community,
            CommunityBody::Placement(Placement {
                post,
                media,
                authority: placing.authority,
                after: placing.after,
            }),
        )?;
        match self.receive_community_beside(&obj, Some(&signed), None, None)? {
            Received::Stored { .. } | Received::Had => {}
            Received::NoRoom { .. } => anyhow::bail!(NO_ROOM_FOR_OWN),
            other => anyhow::bail!("the placement wasn't stored: {other:?}"),
        }
        info!(%community, post = %post.fmt_short(), "placed a post");
        Ok(obj.id())
    }

    /// The placements of `post` this node holds in `community`, oldest
    /// first.
    pub(crate) fn placements(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<Vec<PlacementInfo>> {
        Ok(self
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
            .collect())
    }

    /// A round's work on `community`'s placements, after its lists were
    /// pulled: those that wait for their receipts are looked at again,
    /// receipts whose vouchers were walked since are counted, those shown
    /// for 72 hours without two receipts stop being shown, and the owner's
    /// receipts are signed.
    pub(crate) fn placements_round(&self, community: &CommunityId) -> Result<()> {
        let now = now_ms();
        let taken = self
            .db
            .retry_unproved(community, now, |o| self.verify_received(o))?;
        let round = self.db.placements_round(community, now)?;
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
