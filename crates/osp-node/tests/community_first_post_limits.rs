//! What a node sends once a subscription's check brought the founding
//! record (ADR 0047 §4.2, amended 2026-12-26), as the peer that served it
//! sees it, with a stand-in for that peer (`support/stand_in.rs`).
//!
//! In a community where nothing is published, Bob's node now introduces
//! itself after its first pull, as it always has where there was a record
//! to pull. This holds it to what it did there:
//! - during the check, and until a round of its own, nothing leaves its
//!   media endpoint, the one that names it;
//! - a contact that didn't serve the record never hears from it either;
//! - one introduction and one ask for names, the same as in a community
//!   with a post in it, and no more after a pull that brings nothing: an
//!   introduction put off isn't sent again, and the ask is repeated within
//!   the 7 a UTC day it always had.
//!
//! This file moves the test clock, so it holds one test.

use osp_node::simnet::SimNet;
use osp_proto::{SecretKey, community::CommunityId, rpc::SubscriptionState};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{
    Founding, Kind, NEXT_ROUND, Seen, Sent, StandIn, found, note_at, sent, stand_ins, start,
};

/// What reached `stand_in` after its last mark about `community`. Asks for
/// the profile of a post's author are left out: they come of the post.
fn about(stand_in: &StandIn, community: CommunityId, media: iroh::EndpointId) -> Sent {
    let seen: Vec<Seen> = stand_in
        .after_mark()
        .into_iter()
        .filter(|s| s.community == Some(community) && s.kind != Kind::Profiles)
        .collect();
    sent(&seen, media)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_checked_founding_record_is_followed_by_what_a_served_pull_is_and_no_more() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(633);
    let kim = start(root, &net, "Kim").await;
    let bob = start(root, &net, "Bob").await;
    let kims = kim.media_addr().await.unwrap().id;
    let media = bob.media_addr().await.unwrap().id;
    let contacts = stand_ins(&net, kims, 2).await;
    let (without, serving) = (&contacts[0], &contacts[1]);
    without.answer_founding(Founding::Without);

    // Two communities of Kim's. Nothing is published in Walks. Gardeners
    // has a post.
    let walks = found(&kim, "Walks", &[bob.identity()]).await;
    let jimmy = SecretKey::generate();
    let gardeners = found(&kim, "Gardeners", &[bob.identity(), jimmy.public()]).await;
    note_at(&kim, &jimmy, gardeners, "A rose");

    // Bob subscribes to both through the same two contacts. The first
    // isn't serving them, the second is. All of it is asked from viewing
    // endpoints.
    for id in [walks, gardeners] {
        let sub = bob
            .subscribe_community_through(&id, &[without.id(), serving.id()])
            .await
            .unwrap();
        assert_eq!(sub.state, SubscriptionState::Active);
        for contact in &contacts {
            let sent = about(contact, id, media);
            assert_eq!(sent.media, [], "his node named itself in a check");
            assert_eq!(sent.viewing, [Kind::Founding]);
        }
    }

    // His first round. In each community the same two asks follow the
    // pull, and the founding record isn't asked for again.
    serving.mark();
    without.mark();
    bob.pull_communities().await.unwrap();
    for id in [walks, gardeners] {
        let sent = about(serving, id, media);
        assert_eq!(sent.media, [Kind::Introduce, Kind::Peers]);
        assert!(!sent.viewing.contains(&Kind::Founding), "{sent:?}");
    }
    let intros = bob.community_diag().intros_sent;
    assert_eq!((intros.sent, intros.deferred), (2, 2));

    // Nine more hours, a round in each, and nothing is published. The
    // introductions were put off, and after pulls that bring nothing they
    // aren't sent again. The ask for names is repeated as it was before:
    // 6 times in the UTC day, and then no more.
    for id in [walks, gardeners] {
        assert!(bob.community_introducing(&id), "it has one peer");
    }
    let mut names = 0;
    for hour in 1..=9 {
        serving.mark();
        osp_proto::clock::advance(NEXT_ROUND);
        bob.pull_communities().await.unwrap();
        let (quiet, posted) = (
            about(serving, walks, media),
            about(serving, gardeners, media),
        );
        assert_eq!(quiet.media, posted.media, "hour {hour}");
        assert!(
            quiet.media.is_empty() || quiet.media == [Kind::Peers],
            "hour {hour}: {quiet:?}"
        );
        names += quiet.media.len();
    }
    assert_eq!(names, 6);
    assert_eq!(bob.community_diag().intros_sent.sent, 2);

    // The contact that didn't serve them is still tried in its turn, as
    // the owner's contacts are while a node is short of leads: for the
    // founding record alone, and from viewing endpoints.
    for id in [walks, gardeners] {
        let sent = about(without, id, media);
        assert_eq!(sent.media, []);
        assert!(
            sent.viewing.iter().all(|k| *k == Kind::Founding),
            "{sent:?}"
        );
    }
    osp_proto::clock::reset();
}
