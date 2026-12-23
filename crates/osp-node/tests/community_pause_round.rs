//! A pause that lands after a round has listed the communities it works
//! through (ADR 0047 §4.1: "Pausing stops all of the community's network
//! work at once"), with a real node and a peer the test runs.
//!
//! A round of Bob's node lists his active subscriptions once, then takes
//! each in turn: its pulls, then a question about new posts' files nobody
//! is known to hold (`have`), a request for authors' profiles, and at the
//! round's end an announcement of the files he holds that are new. All
//! three go from his media endpoint, the one his profile names. His one
//! peer is a stand-in (`support/stand_in.rs`) that notes every request
//! that reaches it and from which of Bob's endpoints. It holds one answer
//! while Bob's owner pauses a subscription and the test sets its mark, so
//! what it notes after the mark was begun after the pause.
//!
//! In the first scene the community being pulled is paused, with all
//! three waiting. Without the pause, the control, each reaches the peer.
//! With it none does, and once the owner resumes the announcement is
//! still owed and goes.
//!
//! In the second Bob carries two communities, and the one whose turn
//! hasn't come is paused while the other is pulled. Nothing is sent for
//! the paused one, in that round or the next; the other goes on.
//!
//! One question still goes for a paused community, from a viewing endpoint
//! that names nobody: whose work a peer's was on a day (`worker`), for
//! records it served before the pause. Whether a pause should stop it too
//! is an open decision; see `community_pause_pull.rs`.
//!
//! This file moves the test clock, so it holds one test.

#[path = "support/stand_in.rs"]
mod stand_in;

use std::time::Duration;

use osp_node::simnet::SimNet;
use osp_proto::{CommunityId, SecretKey, community::Scope};
use stand_in::{
    Kind, NEXT_ROUND, Sent, StandIn, Then, World, found, note_at, pause, post, resume, sent, start,
    world,
};

/// All that goes for a paused community.
fn only_the_worker_question() -> Sent {
    Sent {
        media: Vec::new(),
        viewing: vec![Kind::Worker],
    }
}

/// Kim posted a file and Bob's node pulled the post; then Bob posted one,
/// and Kim another. An hour on, the stand-in holds the last list of the
/// pull that brings Kim's second post: a recovery question about her new
/// file, a request for profiles and the announcement of Bob's file wait.
async fn the_community_being_pulled(then: Then) -> (World, Sent) {
    let w = world(321).await;
    post(&w.kim, &w.id, &w.root, "kims-first").await;
    w.bob.pull_communities().await.unwrap();
    post(&w.bob, &w.id, &w.root, "bobs-own").await;
    post(&w.kim, &w.id, &w.root, "kims-second").await;
    osp_proto::clock::advance(NEXT_ROUND);
    let held = w
        .stand_in
        .hold(|seen, _| seen.kind == Kind::Ids && seen.scope == Some(Scope::Discovery));
    let pulled = w.round(held, then).await;
    assert_eq!((pulled.stored, pulled.failed), (1, 0), "{then:?}");
    let after = w.after();
    (w, after)
}

/// What the stand-in noted after the test's last mark for `community`.
fn after_for(stand_in: &StandIn, community: CommunityId, media: iroh::EndpointId) -> Sent {
    let seen: Vec<_> = stand_in
        .after_mark()
        .into_iter()
        .filter(|s| s.community == Some(community))
        .collect();
    sent(&seen, media)
}

/// Bob carries Gardeners and Birds, each with a note by an author of its
/// own, and has posted a file in each. An hour on, the stand-in holds the
/// first list of the round, and the community it isn't for is paused.
/// Returns what the stand-in noted after that for the paused community and
/// for the other, then for the paused one in the round an hour later.
async fn the_community_whose_turn_has_not_come() -> (Sent, Sent, Sent) {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let net = SimNet::new(322);
    let kim = start(&root, &net, "Kim").await;
    let bob = start(&root, &net, "Bob").await;
    let stand_in = StandIn::start(&net, kim.media_addr().await.unwrap().id).await;
    bob.set_community_quota(64 << 20).await.unwrap();
    let media = bob.media_addr().await.unwrap().id;
    let mut ids = Vec::new();
    for name in ["Gardeners", "Birds"] {
        let author = SecretKey::generate();
        let id = found(&kim, name, &[bob.identity(), author.public()]).await;
        note_at(&kim, &author, id, "a note");
        bob.subscribe_community(&id, Some(stand_in.id()))
            .await
            .unwrap();
        ids.push(id);
    }
    bob.pull_communities().await.unwrap();
    for id in &ids {
        post(&bob, id, &root, &format!("bobs-own-{id}")).await;
    }
    osp_proto::clock::advance(NEXT_ROUND);
    let mut held = stand_in.hold_next(Kind::Ids);
    let mut paused = None;
    let (pulled, ()) = tokio::join!(bob.pull_communities(), async {
        let first = held.reached().await.community.unwrap();
        let later = if first == ids[0] { ids[1] } else { ids[0] };
        pause(&bob, later).await;
        stand_in.mark();
        paused = Some((later, first));
        held.release();
    });
    assert_eq!(pulled.unwrap().failed, 0);
    let (paused, other) = paused.unwrap();
    let this_round = after_for(&stand_in, paused, media);
    let others = after_for(&stand_in, other, media);
    stand_in.mark();
    osp_proto::clock::advance(NEXT_ROUND);
    bob.pull_communities().await.unwrap();
    (this_round, others, after_for(&stand_in, paused, media))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_stops_what_a_round_had_waiting() {
    // The community being pulled.
    let (_w, control) = the_community_being_pulled(Then::GoOn).await;
    assert_eq!(
        control.media,
        [
            Kind::Introduce,
            Kind::Peers,
            Kind::Have,
            Kind::Profiles,
            Kind::Announce
        ]
    );
    let (w, paused) = the_community_being_pulled(Then::Pause).await;
    assert_eq!(paused, only_the_worker_question());
    // Resumed a minute later, the announcement of Bob's file is still
    // owed: the pause kept it.
    osp_proto::clock::advance(Duration::from_secs(60));
    resume(&w.bob, w.id).await;
    let (_, back) = w.later_round(Duration::ZERO).await;
    assert_eq!(back.viewing.first(), Some(&Kind::Founding));
    assert!(back.media.contains(&Kind::Announce), "{back:?}");

    // The community whose turn hasn't come.
    let (paused, other, next) = the_community_whose_turn_has_not_come().await;
    assert_eq!(paused, only_the_worker_question());
    assert_eq!(other.media, [Kind::Profiles, Kind::Announce]);
    assert_eq!(next, only_the_worker_question());
}
