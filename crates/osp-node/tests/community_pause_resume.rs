//! A pause and a resume that both land before an earlier pull is over
//! (ADR 0047 §4.1; amended 2026-12-22, part 2, item 8), with a real node
//! and a peer the test runs.
//!
//! After a resume Bob's node asks each peer for the community's founding
//! record before anything else, and introduces itself only to a peer that
//! served it: while he was paused his node answered that it doesn't carry
//! the community, so his peers may have noted that. A pull that began
//! before the pause mustn't stand in for that: it asked for no founding
//! record, and what it brought it may have brought before the pause.
//!
//! His one peer in Gardeners is a stand-in (`support/stand_in.rs`) that
//! notes every request that reaches it and from which of Bob's endpoints.
//! It holds one answer while Bob's owner pauses the subscription, resumes
//! it a minute later, and the test sets its mark. What the stand-in notes
//! after the mark was begun after the resume.
//!
//! In every scene the pull that was under way ends there: it lists and
//! fetches nothing more, and no introduction or ask for referrals follows
//! it. The next round begins with the founding record, and the
//! introduction comes after it. A record the old pull left unfetched comes
//! then.
//!
//! This file moves the test clock, so it holds one test.

#[path = "support/stand_in.rs"]
mod stand_in;

use std::time::Duration;

use osp_proto::{ObjectId, community::Scope};
use stand_in::{Held, Kind, NEXT_ROUND, Sent, Then, World, world};

const MINUTE: Duration = Duration::from_secs(60);

/// Bob's node has pulled Gardeners once; then Kim writes a note if `note`.
/// An hour on comes the round the scenes interrupt.
async fn an_hour_in(seed: u64, note: bool) -> (World, Option<ObjectId>) {
    let w = world(seed).await;
    w.bob.pull_communities().await.unwrap();
    let note = note.then(|| {
        w.kim
            .post_community_note(&w.id, "a note", Vec::new())
            .unwrap()
    });
    osp_proto::clock::advance(NEXT_ROUND);
    (w, note)
}

/// The requests of a pull among `sent`: lists and fetches.
fn pulls(sent: &Sent) -> Vec<Kind> {
    sent.viewing
        .iter()
        .filter(|k| matches!(k, Kind::Ids | Kind::Get | Kind::Founding))
        .copied()
        .collect()
}

/// What the old pull and its exchange would have sent: nothing of it came
/// after the resume.
fn nothing_of_the_old_pull(after: &Sent) {
    assert_eq!(pulls(after), [], "{after:?}");
    assert!(!after.media.contains(&Kind::Introduce), "{after:?}");
    assert!(!after.media.contains(&Kind::Peers), "{after:?}");
}

/// The round a minute after, which stores `stored` records: the founding
/// record first, the introduction after it.
async fn the_next_round_checks_first(w: &World, stored: usize, scene: &str) {
    let next = the_next_round_checks(w, stored, scene).await;
    assert_eq!(
        next.media.first(),
        Some(&Kind::Introduce),
        "{scene}: {next:?}"
    );
}

/// The round a minute after, which stores `stored` records: it begins with
/// the founding record.
async fn the_next_round_checks(w: &World, stored: usize, scene: &str) -> Sent {
    let (pulled, next) = w.later_round(MINUTE).await;
    assert_eq!((pulled.stored, pulled.failed), (stored, 0), "{scene}");
    assert_eq!(
        next.viewing.first(),
        Some(&Kind::Founding),
        "{scene}: {next:?}"
    );
    next
}

/// One round, interrupted at `held` by a pause and a resume.
async fn interrupted(w: &World, held: Held) -> (usize, Sent) {
    let pulled = w.round(held, Then::PauseAndResume).await;
    assert_eq!(pulled.failed, 0);
    (pulled.stored, w.after())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_from_before_a_pause_does_not_stand_in_for_the_check_after_it() {
    // Kim's note waits, and the old pull hasn't listed it yet: it's left
    // for the next round.
    let (w, note) = an_hour_in(331, true).await;
    let (stored, after) = interrupted(&w, w.stand_in.hold_next(Kind::Ids)).await;
    assert_eq!(stored, 0);
    nothing_of_the_old_pull(&after);
    the_next_round_checks_first(&w, 1, "a note waits").await;
    assert!(w.bob.community_record(&note.unwrap()).unwrap().is_some());

    // Nothing is new: the old pull would have ended quietly, and an
    // introduction for being back would have followed it.
    let (w, _) = an_hour_in(332, false).await;
    let (stored, after) = interrupted(&w, w.stand_in.hold_next(Kind::Ids)).await;
    assert_eq!(stored, 0);
    nothing_of_the_old_pull(&after);
    the_next_round_checks_first(&w, 0, "nothing is new").await;

    // The old pull stored Kim's note before the pause, and is at its last
    // list: the note is kept, and the peer isn't noted as having served
    // since the resume.
    let (w, note) = an_hour_in(333, true).await;
    let held = w
        .stand_in
        .hold(|seen, _| seen.kind == Kind::Ids && seen.scope == Some(Scope::Discovery));
    let (stored, after) = interrupted(&w, held).await;
    assert_eq!(stored, 1);
    assert!(w.bob.community_record(&note.unwrap()).unwrap().is_some());
    nothing_of_the_old_pull(&after);
    the_next_round_checks_first(&w, 0, "stored before the pause").await;

    // The old pull is over, and its introduction is being answered: the
    // ask for referrals that would follow isn't sent. That introduction
    // reached the peer before the pause and counts as sent, so the next
    // goes an hour after it, as any does; the founding record is asked for
    // at once.
    let (w, _) = an_hour_in(334, true).await;
    let (stored, after) = interrupted(&w, w.stand_in.hold_next(Kind::Introduce)).await;
    assert_eq!(stored, 1);
    nothing_of_the_old_pull(&after);
    let next = the_next_round_checks(&w, 0, "the introduction is being answered").await;
    assert_eq!(next.media, [], "{next:?}");
    let (_, later) = w.later_round(NEXT_ROUND).await;
    assert_eq!(later.media.first(), Some(&Kind::Introduce), "{later:?}");

    // Without the pause and the resume, the control: the pull goes on,
    // and the introduction and the ask for referrals follow it.
    let (w, _) = an_hour_in(335, true).await;
    let pulled = w.round(w.stand_in.hold_next(Kind::Ids), Then::GoOn).await;
    assert_eq!((pulled.stored, pulled.failed), (1, 0));
    let control = w.after();
    assert!(pulls(&control).contains(&Kind::Get), "{control:?}");
    assert_eq!(control.media[..2], [Kind::Introduce, Kind::Peers]);
}
