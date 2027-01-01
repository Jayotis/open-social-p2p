//! A remark whose evidence no peer has doesn't stop the list (ADR 0049,
//! 6.0f; change 6 of "What changes in the code that exists"), on the
//! simulated network with real nodes.
//!
//! A remark stands in for stage 6.2's reply (`support/discussion.rs`),
//! and the record it names as its evidence for the vouchers a reply's
//! basis will name. Kim's remark on Alice's node names a note that Alice
//! has since deleted, so her node holds the remark and can't serve what
//! it needs. On Jo's node the remark waits for it. What's listed after
//! it still comes, round after round. When its 20 minutes end, Jo's node
//! passes the remark in the list of Alice's node, and that list is read
//! to its end. The community is never behind for it: unknown isn't
//! invalid, and it isn't a reason to stop.
//!
//! Before this change the remark was let go after its 20 minutes and
//! fetched again from the same peer, every 20 minutes for good, and the
//! cursor never moved past it.
//!
//! What came in one answer with the remark is work of Alice's node (ADR
//! 0048, 5.1b), and is noted once it's clear that the remark isn't refused:
//! when its 20 minutes end, for the day it came.
//!
//! This file moves the test clock, so it holds one test.

#[path = "support/discussion.rs"]
mod discussion;

use discussion::*;
use osp_node::{Node, community::StandingEvent, simnet::SimNet};
use osp_proto::{PublicKey, SecretKey, work::day_of};

/// The days of the work noted on `node` for what `author` signed, since
/// the log was last read.
fn noted(node: &Node, author: PublicKey) -> Vec<i64> {
    let events = node.take_standing_events().into_iter();
    let days = events.filter_map(|line| match line.event {
        StandingEvent::WorkNoted { day, authors, .. } if authors == [author] => Some(day),
        _ => None,
    });
    days.collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remark_whose_evidence_never_comes_is_passed_after_its_20_minutes() {
    // Ten minutes before midnight (UTC): the remark's 20 end the day after.
    pass((2 * DAY - 10 * MINUTE - now() % DAY) % DAY);
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(621);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let (alice, kim) = (SecretKey::generate(), SecretKey::generate());
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let top = note(&alice, gardeners, "Tomatoes are in", now() - DAY);
    write(&alices_node, &top);
    let slip = note(&alice, gardeners, "A slip of paper", now() - DAY);
    write(&alices_node, &slip);
    let unproved = remark_with(&kim, gardeners, &top, &top, "Unproved", now(), &[slip.id()]);
    write(&alices_node, &unproved);
    write(&alices_node, &delete(&alice, gardeners, &slip));
    let after = remark(&kim, gardeners, &top, &top, "Lovely", now());
    write(&alices_node, &after);

    let jo = start(dir.path(), &net, "Jo").await;
    jo.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    // The remark waits for the slip, which Alice's node doesn't serve.
    // The one listed after it comes all the same.
    let pulled = pull(&jo).await;
    assert_eq!(pulled.passed_by, 0, "{pulled:?}");
    assert!(stored(&jo, &after) && shown(&jo, &gardeners, &after));
    assert!(!stored(&jo, &unproved) && !stored(&jo, &slip));
    assert_eq!(rows(&jo, "community_pending"), 1);
    assert!(!jo.community_behind(&gardeners).unwrap());
    let came_on = day_of(now());
    let work = noted(&jo, kim.public());
    assert!(work.is_empty(), "one of the answer waits: {work:?}");

    // 10 minutes on it still waits, and what Kim says meanwhile comes.
    pass(10 * MINUTE);
    let later = remark(&kim, gardeners, &top, &after, "And the beans", now());
    write(&alices_node, &later);
    let pulled = pull(&jo).await;
    assert_eq!(pulled.passed_by, 0, "{pulled:?}");
    assert!(stored(&jo, &later));
    assert_eq!(rows(&jo, "community_pending"), 1);
    assert_eq!(rows(&jo, "community_passed"), 0);
    assert_eq!(day_of(now()), came_on + 1);
    assert_eq!(noted(&jo, kim.public()), [came_on + 1], "its own answer's");

    // Its 20 minutes over, it's let go, and passed in this peer's list.
    pass(11 * MINUTE);
    let pulled = pull(&jo).await;
    assert_eq!(pulled.passed_by, 1, "{pulled:?}");
    assert!(!stored(&jo, &unproved));
    assert_eq!(rows(&jo, "community_pending"), 0);
    assert_eq!(rows(&jo, "community_passed"), 1);
    assert!(!jo.community_behind(&gardeners).unwrap());
    assert_eq!(noted(&jo, kim.public()), [came_on], "the first answer's");
    // The list is read to its end: the next pull is listed nothing, and
    // asks for nothing.
    let pulled = pull(&jo).await;
    assert_eq!(
        (pulled.listed, pulled.fetched, pulled.passed_by),
        (0, 0, 0),
        "{pulled:?}"
    );
    assert!(!jo.community_behind(&gardeners).unwrap());
}
