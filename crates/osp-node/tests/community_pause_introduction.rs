//! A pause that lands inside the exchange that follows a pull (ADR 0047
//! §4.1: "Pausing stops all of the community's network work at once"),
//! with a real node and a peer the test runs.
//!
//! After a pull that brought a checked record, Bob's node connects to the
//! peer from its media endpoint, the one his profile names, introduces
//! itself and asks for referrals, one after the other on that connection.
//! His one peer in Gardeners is a stand-in (`support/stand_in.rs`) that
//! notes every request that reaches it and from which of Bob's endpoints.
//! It holds that connection before its handshake, or holds its answer to
//! the introduction, while Bob's owner pauses the subscription and the
//! test sets its mark. What the stand-in notes before the mark was sent
//! before the pause, and what it notes after was begun after it.
//!
//! Each scene runs with the pause and without, the control. Paused while
//! the connection is made, Bob's node sends neither. Paused while the
//! introduction is answered, that introduction was already sent and the
//! ask for referrals isn't.
//!
//! One question still goes for a paused community, from a viewing endpoint
//! that names nobody: whose work a peer's was on a day (`worker`), for
//! records it served before the pause. Whether a pause should stop it too
//! is an open decision; see `community_pause_pull.rs`.
//!
//! This file moves the test clock, so it holds one test.

#[path = "support/stand_in.rs"]
mod stand_in;

use stand_in::{Kind, Sent, Then, World, world};

/// All that goes for a paused community.
fn only_the_worker_question() -> Sent {
    Sent {
        media: Vec::new(),
        viewing: vec![Kind::Worker],
    }
}

/// Kim wrote a note, and Bob's node pulls it. The stand-in holds the first
/// connection made after the `get` that brought it: the one from Bob's
/// media endpoint.
async fn while_the_connection_is_made(then: Then) -> (World, Sent) {
    let w = world(311).await;
    w.kim
        .post_community_note(&w.id, "a note", Vec::new())
        .unwrap();
    let held = w
        .stand_in
        .hold(|seen, log| seen.kind == Kind::Connect && log.iter().any(|s| s.kind == Kind::Get));
    let pulled = w.round(held, then).await;
    assert_eq!((pulled.stored, pulled.failed), (1, 0), "{then:?}");
    let after = w.after();
    (w, after)
}

/// The same, and the stand-in holds its answer to the introduction.
async fn while_the_introduction_is_answered(then: Then) -> (World, Sent) {
    let w = world(312).await;
    w.kim
        .post_community_note(&w.id, "a note", Vec::new())
        .unwrap();
    let pulled = w.round(w.stand_in.hold_next(Kind::Introduce), then).await;
    assert_eq!((pulled.stored, pulled.failed), (1, 0), "{then:?}");
    let after = w.after();
    (w, after)
}

/// The kinds the stand-in noted from Bob's media endpoint, from the first.
fn from_media(w: &World) -> Vec<Kind> {
    stand_in::sent(&w.stand_in.seen(), w.media).media
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_stops_an_introduction_and_an_ask_for_referrals() {
    // While the connection is made: neither is sent.
    let (_w, control) = while_the_connection_is_made(Then::GoOn).await;
    assert_eq!(
        control.media,
        [Kind::Introduce, Kind::Peers, Kind::Profiles]
    );
    let (w, paused) = while_the_connection_is_made(Then::Pause).await;
    assert_eq!(paused, only_the_worker_question());
    assert_eq!(from_media(&w), []);

    // While the introduction is answered: it reached the peer before the
    // pause, and the ask for referrals isn't sent.
    let (_w, control) = while_the_introduction_is_answered(Then::GoOn).await;
    assert_eq!(control.media, [Kind::Peers, Kind::Profiles]);
    let (w, paused) = while_the_introduction_is_answered(Then::Pause).await;
    assert_eq!(paused, only_the_worker_question());
    assert_eq!(from_media(&w), [Kind::Introduce]);
}
