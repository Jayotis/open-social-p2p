//! A pause that lands while a community is being pulled (ADR 0047 §4.1:
//! "Pausing stops all of the community's network work at once"), with a
//! real node and a peer the test runs.
//!
//! Bob's node carries Gardeners and has one peer there, a stand-in
//! (`support/stand_in.rs`) that notes every request that reaches it and
//! from which of Bob's endpoints, and holds one answer until the test lets
//! it go. While it's held Bob's node waits for it, his owner pauses the
//! subscription, and the test sets its mark. So what the stand-in notes
//! before the mark was sent before the pause, and what it notes after was
//! begun after it.
//!
//! Each scene runs twice: once with the pause, once without, the control.
//! The control shows what was waiting to be sent: an introduction and an
//! ask for referrals from Bob's media endpoint, the one his profile names.
//! With the pause none of it is sent.
//!
//! One question still goes for a paused community, from a viewing endpoint
//! that names nobody: whose work a peer's was on a day (`worker`, ADR 0048
//! §5.1), for records the peer served before the pause. It settles credit
//! the peer has already earned. ADR 0047 §4.1 says a pause stops all of a
//! community's network work, so it's a discrepancy: kept for now and
//! recorded for a later review (the maintainer, 2026-12-22). The test pins
//! it, so a change to it shows here. The stand-in doesn't answer it, so
//! it's asked again each round.
//!
//! This file moves the test clock, so it holds one test.

#[path = "support/stand_in.rs"]
mod stand_in;

use std::time::Duration;

use osp_proto::community::Scope;
use stand_in::{Kind, NEXT_ROUND, Sent, Then, World, resume, world};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// All that goes for a paused community.
fn only_the_worker_question() -> Sent {
    Sent {
        media: Vec::new(),
        viewing: vec![Kind::Worker],
    }
}

/// A pull that has stored a record. Kim wrote a note; the stand-in holds
/// the list Bob's node asks for after the `get` that brought it.
async fn a_pull_that_stored_a_record(then: Then) -> (World, Sent) {
    let w = world(301).await;
    let note = w
        .kim
        .post_community_note(&w.id, "a note", Vec::new())
        .unwrap();
    let held = w
        .stand_in
        .hold(|seen, log| seen.kind == Kind::Ids && log.iter().any(|s| s.kind == Kind::Get));
    let pulled = w.round(held, then).await;
    assert_eq!((pulled.stored, pulled.failed), (1, 0), "{then:?}");
    assert!(w.bob.community_record(&note).unwrap().is_some());
    let after = w.after();
    (w, after)
}

/// A pull that stores nothing, by a node back from a pause. Bob's owner
/// paused for a minute and resumed; the stand-in served the founding
/// record, put his introduction off and named nobody when asked for
/// referrals. An hour on nothing is new, and the stand-in holds the first
/// list of the pull. Bob's node has this one peer, a new one, and no lead
/// to try, so after the quiet pull it would ask for referrals again
/// (ADR 0047, the decisions of 2026-12-23).
async fn a_pull_that_stores_nothing(then: Then) -> Sent {
    let w = world(302).await;
    w.bob.pull_communities().await.unwrap();
    osp_proto::clock::advance(NEXT_ROUND);
    stand_in::pause(&w.bob, w.id).await;
    osp_proto::clock::advance(Duration::from_secs(60));
    resume(&w.bob, w.id).await;
    let (_, back) = w.later_round(Duration::ZERO).await;
    assert_eq!(back.viewing.first(), Some(&Kind::Founding));
    assert_eq!(back.media, [Kind::Introduce, Kind::Peers]);
    osp_proto::clock::advance(NEXT_ROUND);
    let pulled = w.round(w.stand_in.hold_next(Kind::Ids), then).await;
    assert_eq!((pulled.stored, pulled.failed), (0, 0), "{then:?}");
    w.after()
}

/// The pause lands while a `get` is on its way. The stand-in holds the
/// `get` of Kim's note.
async fn a_get_on_its_way(then: Then) -> Sent {
    let w = world(303).await;
    let note = w
        .kim
        .post_community_note(&w.id, "a note", Vec::new())
        .unwrap();
    let pulled = w.round(w.stand_in.hold_next(Kind::Get), then).await;
    // The answer was asked for before the pause: it's taken and kept.
    assert_eq!((pulled.stored, pulled.failed), (1, 0), "{then:?}");
    assert!(w.bob.community_record(&note).unwrap().is_some());
    w.after()
}

/// The pause lands while the list that names Kim's note is on its way, so
/// Bob's node doesn't ask for the note.
async fn a_list_on_its_way(then: Then) -> (World, Sent) {
    let w = world(304).await;
    w.kim
        .post_community_note(&w.id, "a note", Vec::new())
        .unwrap();
    let held = w
        .stand_in
        .hold(|seen, _| seen.kind == Kind::Ids && seen.scope == Some(Scope::Content));
    let pulled = w.round(held, then).await;
    let stored = usize::from(then == Then::GoOn);
    // Bob's node stopped of its own accord: that's no failure of the
    // peer's.
    assert_eq!((pulled.stored, pulled.failed), (stored, 0), "{then:?}");
    let after = w.after();
    (w, after)
}

/// The pause lands while the pull's own connection is being made, a day
/// after the stand-in last served a record, so the pull would begin by
/// asking for the founding record. The stand-in holds the connection
/// before its handshake.
async fn a_pull_being_connected(then: Then) -> Sent {
    let w = world(305).await;
    w.bob.pull_communities().await.unwrap();
    osp_proto::clock::advance(DAY + NEXT_ROUND);
    let pulled = w.round(w.stand_in.hold_next(Kind::Connect), then).await;
    assert_eq!((pulled.stored, pulled.failed), (0, 0), "{then:?}");
    w.after()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_stops_a_pull_and_what_would_follow_it() {
    // A pull that has stored a record: the introduction and the ask for
    // referrals that follow it aren't sent.
    let (_w, control) = a_pull_that_stored_a_record(Then::GoOn).await;
    assert_eq!(
        control.media,
        [Kind::Introduce, Kind::Peers, Kind::Profiles]
    );
    let (w, paused) = a_pull_that_stored_a_record(Then::Pause).await;
    assert_eq!(paused, only_the_worker_question());
    // Nor in the next round, an hour on.
    let (pulled, next) = w.later_round(NEXT_ROUND).await;
    assert_eq!((pulled.stored, pulled.failed), (0, 0));
    assert_eq!(next, only_the_worker_question());

    // A pull that stores nothing: the introduction for being back isn't
    // sent, nor the ask for referrals a node short of leads repeats.
    let control = a_pull_that_stores_nothing(Then::GoOn).await;
    assert_eq!(control.media, [Kind::Introduce, Kind::Peers]);
    let paused = a_pull_that_stores_nothing(Then::Pause).await;
    assert_eq!(paused, only_the_worker_question());

    // A `get` on its way: its answer is kept, and nothing follows.
    let control = a_get_on_its_way(Then::GoOn).await;
    assert_eq!(
        control.media,
        [Kind::Introduce, Kind::Peers, Kind::Profiles]
    );
    let paused = a_get_on_its_way(Then::Pause).await;
    assert_eq!(paused, only_the_worker_question());

    // A list on its way: the note it names isn't asked for, and the peer
    // isn't put off for an hour as one that failed. Resumed a minute
    // later, Bob's node pulls from it at once: the founding record first,
    // then the note.
    let (_w, control) = a_list_on_its_way(Then::GoOn).await;
    assert!(control.viewing.contains(&Kind::Get), "{control:?}");
    let (w, paused) = a_list_on_its_way(Then::Pause).await;
    assert_eq!(paused, only_the_worker_question());
    osp_proto::clock::advance(Duration::from_secs(60));
    resume(&w.bob, w.id).await;
    let (pulled, back) = w.later_round(Duration::ZERO).await;
    assert_eq!((pulled.stored, pulled.failed), (1, 0));
    assert_eq!(back.viewing.first(), Some(&Kind::Founding));
    assert!(back.viewing.contains(&Kind::Get), "{back:?}");
    assert_eq!(back.media, [Kind::Introduce, Kind::Peers, Kind::Profiles]);

    // The pull's own connection: the founding record isn't asked for.
    let control = a_pull_being_connected(Then::GoOn).await;
    assert_eq!(control.viewing.first(), Some(&Kind::Founding));
    let paused = a_pull_being_connected(Then::Pause).await;
    assert_eq!(paused.media, []);
    assert!(!paused.viewing.contains(&Kind::Founding), "{paused:?}");
}
