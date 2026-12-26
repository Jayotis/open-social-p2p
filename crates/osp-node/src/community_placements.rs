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

#[cfg(all(test, feature = "sim"))]
mod tests {
    use osp_proto::{
        CommunityRecord, Note, SecretKey, SignedObject,
        community::{Beside, CommunityRequest, CommunityResponse, FixtureFounding, Scope},
        placement::Authority,
        sponsorship::WriterBasis,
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
            .receive_community_beside(&placement, Some(&post), Some(peer), None)
            .unwrap();
        assert!(matches!(got, Received::Stored { .. }), "{got:?}");
        (c, placement)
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
