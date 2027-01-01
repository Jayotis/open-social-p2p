//! Sync for discussion (ADR 0049, 6.0f and 6.0g; changes 5 to 7 of "What
//! changes in the code that exists"), on the simulated network with real
//! nodes.
//!
//! Replies come with stage 6.2. Until then a remark stands in for one
//! (`support/discussion.rs`): a structure record under another in a
//! thread. Alice's node holds a community with a note of hers and what's
//! said under it. Jo's node subscribes through hers, or through a peer
//! that lies in its lists, and the tests read what its pulls did.
//!
//! The tests named in the ADR for this part: a flood is passed by without
//! one `get`; a path of 250 comes in three pages, and each record is
//! stored with its parent already there; a pull reads no more than 10
//! pages of path for one community and peer; a peer whose list gives a
//! false author is noted for bad data when the record comes; none of
//! this marks a community behind. A deleted remark comes with its delete
//! beside it and never shows. And a peer built before this change, which
//! can't read a request for discussion, is pulled as it was.
//! `community_discussion_waits.rs` and `community_discussion_two_peers.rs`
//! hold those that move the clock.

#[path = "support/discussion.rs"]
mod discussion;

use discussion::*;
use osp_node::simnet::SimNet;
use osp_proto::{
    ObjectId, SecretKey, SignedObject,
    community::{CommunityRequest, CommunityResponse, MAX_THREAD_PAGE},
};

/// `count` remarks by `by` on `node`, 40 days old, each under the one
/// before it and the first under `top`.
fn chain(
    node: &osp_node::Node,
    by: &SecretKey,
    community: osp_proto::CommunityId,
    top: &SignedObject,
    count: usize,
) -> Vec<SignedObject> {
    let mut chain: Vec<SignedObject> = Vec::new();
    for i in 0..count {
        let parent = chain.last().unwrap_or(top);
        let r = remark(
            by,
            community,
            top,
            parent,
            &format!("{i}"),
            now() - 40 * DAY,
        );
        write(node, &r);
        chain.push(r);
    }
    chain
}

/// A path of 250 comes in three pages, and each record is stored with its
/// parent already there. Jo's node keeps the last 30 days. Under Alice's
/// note sit 250 remarks of 40 days ago, each under the one before, and
/// under the last of them Jimmy's remark of today. Jo's node is listed
/// today's remark alone. It waits for the one it's under, so Jo's node
/// reads the path above it, three pages, down to Alice's note, which it
/// holds. It fetches the 250 from the note down. None of them waits:
/// each finds its parent stored. The last wakes Jimmy's.
///
/// Kim took back the 101st of them. It comes with her delete beside it:
/// stored, never shown, and the thread keeps its shape around it. The
/// list offered Jo's node that delete too, before it held the remark, and
/// it passed it by.
#[tokio::test(flavor = "multi_thread")]
async fn a_path_of_250_comes_in_three_pages_each_record_under_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(611);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let (alice, kim, jimmy) = (
        SecretKey::generate(),
        SecretKey::generate(),
        SecretKey::generate(),
    );
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let top = note(&alice, gardeners, "Tomatoes are in", now() - 41 * DAY);
    write(&alices_node, &top);
    let old = chain(&alices_node, &kim, gardeners, &top, 250);
    let taken_back = delete(&kim, gardeners, &old[100]);
    write(&alices_node, &taken_back);
    let tip = remark(&jimmy, gardeners, &top, &old[249], "Today", now());
    write(&alices_node, &tip);

    let jo = start(dir.path(), &net, "Jo").await;
    jo.set_discussion_horizon(&gardeners, Some(now() - 30 * DAY));
    let alices = media(&alices_node).await;
    jo.subscribe_community(&gardeners, Some(alices))
        .await
        .unwrap();
    jo.take_standing_events();
    let pulled = pull(&jo).await;
    assert_eq!(pulled.path_pages, 3, "{pulled:?}");
    // Kim's delete is of today, so it's listed as well. Jo's node doesn't
    // hold what it deletes yet and passes it by.
    assert_eq!((pulled.passed_by, pulled.false_hints), (1, 0), "{pulled:?}");
    assert!(old.iter().all(|r| stored(&jo, r)));
    assert!(stored(&jo, &tip) && shown(&jo, &gardeners, &tip));
    // Only today's remark waited, and Kim's delete, which came beside the
    // remark it deletes and was taken first: every other record found what
    // it's under stored.
    let waited: Vec<ObjectId> = came(&jo)
        .into_iter()
        .filter(|(_, waited)| *waited)
        .map(|(id, _)| id)
        .collect();
    assert_eq!(waited, [tip.id(), taken_back.id()]);
    assert_eq!(rows(&jo, "community_pending"), 0);
    // The remark Kim took back: here with her delete, and not shown.
    assert!(stored(&jo, &old[100]) && stored(&jo, &taken_back));
    assert!(!shown(&jo, &gardeners, &old[100]));
    assert!(shown(&jo, &gardeners, &old[99]) && shown(&jo, &gardeners, &old[101]));
    assert!(!jo.community_behind(&gardeners).unwrap());
    // The next pull reads nothing more.
    let pulled = pull(&jo).await;
    assert_eq!((pulled.listed, pulled.path_pages), (0, 0), "{pulled:?}");

    // What Alice's node answers when asked for the thread, as a node whose
    // owner opens it will ask (6.4): its records in the order she stored
    // them, 100 a page, each with its author and date.
    let asked = CommunityRequest::Thread {
        community: gardeners,
        thread: top.id(),
        after: 0,
    };
    let CommunityResponse::Ids { records, more, .. } =
        jo.ask_community(alices, asked).await.unwrap()
    else {
        panic!("not a list");
    };
    assert!(more);
    assert_eq!(
        records.iter().map(|r| r.id).collect::<Vec<_>>(),
        old[..MAX_THREAD_PAGE]
            .iter()
            .map(|r| r.id())
            .collect::<Vec<_>>()
    );
    assert!(records.iter().all(|r| r.author == Some(kim.public())));
    // And for a deleted remark: the record, with its delete beside it.
    let asked = CommunityRequest::Get {
        community: gardeners,
        ids: vec![old[100].id(), old[101].id()],
    };
    let CommunityResponse::Records { records, beside } =
        jo.ask_community(alices, asked).await.unwrap()
    else {
        panic!("not records");
    };
    assert_eq!(records.len(), 2);
    assert_eq!(beside.len(), 1);
    assert_eq!(beside[0].record, old[100].id());
    assert_eq!(
        beside[0].delete.as_ref().map(SignedObject::id),
        Some(taken_back.id())
    );
}

/// A pull reads no more than 10 pages of path for one community and peer.
/// Today's remark sits under 1,050 others, more than 10 pages list. Jo's
/// node reads its 10 pages, meets no record it holds, and fetches none of
/// them: the remark waits, and the next pull tries again. Nothing here is
/// a failure, and the community isn't behind.
#[tokio::test(flavor = "multi_thread")]
async fn a_pull_reads_no_more_than_10_pages_of_path() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(612);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let (alice, kim, jimmy) = (
        SecretKey::generate(),
        SecretKey::generate(),
        SecretKey::generate(),
    );
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let top = note(&alice, gardeners, "Tomatoes are in", now() - 41 * DAY);
    write(&alices_node, &top);
    let old = chain(&alices_node, &kim, gardeners, &top, 1_050);
    let tip = remark(&jimmy, gardeners, &top, &old[1_049], "Today", now());
    write(&alices_node, &tip);

    let jo = start(dir.path(), &net, "Jo").await;
    jo.set_discussion_horizon(&gardeners, Some(now() - 30 * DAY));
    jo.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    for round in 0..2 {
        let pulled = pull(&jo).await;
        assert_eq!(pulled.path_pages, 10, "round {round}: {pulled:?}");
        assert!(!stored(&jo, &tip), "round {round}");
        assert!(!old.iter().any(|r| stored(&jo, r)), "round {round}");
        assert_eq!(rows(&jo, "community_pending"), 1, "round {round}");
        assert!(!jo.community_behind(&gardeners).unwrap());
    }
    assert!(stored(&jo, &top));
}

/// A flood is passed by without one `get`. Mallory wrote 300 remarks 40
/// days ago, and Kim one today. Jo's node keeps the last 30 days and asks
/// for those. Its one peer ignores that and lists everything, each entry
/// with its true author and date. Jo's node passes the 300 by on their
/// dates: it asks for none of them, its cursor moves past them, and the
/// community isn't behind. Kim's remark comes.
#[tokio::test(flavor = "multi_thread")]
async fn a_flood_is_passed_by_without_one_get() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(613);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let (alice, kim, mallory) = (
        SecretKey::generate(),
        SecretKey::generate(),
        SecretKey::generate(),
    );
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let top = note(&alice, gardeners, "Tomatoes are in", now() - 41 * DAY);
    write(&alices_node, &top);
    let flood: Vec<SignedObject> = (0..300)
        .map(|i| {
            let r = remark(
                &mallory,
                gardeners,
                &top,
                &top,
                &format!("{i}"),
                now() - 40 * DAY,
            );
            write(&alices_node, &r);
            r
        })
        .collect();
    let said = remark(&kim, gardeners, &top, &top, "Lovely", now());
    write(&alices_node, &said);

    let (_router, liar) = Liar::spawn(&net, media(&alices_node).await, Lie::IgnoresSince).await;
    let jo = start(dir.path(), &net, "Jo").await;
    jo.set_discussion_horizon(&gardeners, Some(now() - 30 * DAY));
    jo.subscribe_community(&gardeners, Some(liar.id()))
        .await
        .unwrap();
    let pulled = pull(&jo).await;
    assert_eq!(pulled.passed_by, 300, "{pulled:?}");
    assert_eq!(pulled.false_hints, 0, "{pulled:?}");
    assert!(stored(&jo, &said) && stored(&jo, &top));
    let fetched = liar.fetched();
    assert!(fetched.contains(&said.id()));
    assert!(!flood.iter().any(|r| fetched.contains(&r.id())));
    assert!(!flood.iter().any(|r| stored(&jo, r)));
    assert!(!jo.community_behind(&gardeners).unwrap());
    // Its cursor is past them: the next pull is listed nothing.
    let pulled = pull(&jo).await;
    assert_eq!((pulled.listed, pulled.passed_by), (0, 0), "{pulled:?}");
}

/// What Jo's node makes of Kim's remark when its one peer's list lies
/// about it in `lie`, with no horizon: the remark is asked for, it comes,
/// and it isn't what the list said.
async fn lied_to(seed: u64, lie: impl FnOnce(&SecretKey) -> Lie) {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(seed);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let (alice, kim, mallory) = (
        SecretKey::generate(),
        SecretKey::generate(),
        SecretKey::generate(),
    );
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let top = note(&alice, gardeners, "Tomatoes are in", now() - DAY);
    write(&alices_node, &top);
    let said = remark(&kim, gardeners, &top, &top, "Lovely", now());
    write(&alices_node, &said);

    let (_router, liar) = Liar::spawn(&net, media(&alices_node).await, lie(&mallory)).await;
    let jo = start(dir.path(), &net, "Jo").await;
    jo.subscribe_community(&gardeners, Some(liar.id()))
        .await
        .unwrap();
    let pulled = pull(&jo).await;
    assert_eq!(pulled.false_hints, 1, "{pulled:?}");
    assert!(liar.fetched().contains(&said.id()));
    assert!(!stored(&jo, &said));
    assert!(stored(&jo, &top), "what it listed truly came");
    assert!(!jo.community_behind(&gardeners).unwrap());
    assert_eq!(rows(&jo, "community_passed"), 0);
    assert_eq!(rows(&jo, "community_pending"), 0);
}

/// A peer whose list gives a false author is noted for bad data when the
/// record comes. Jo's one peer says Mallory wrote Kim's remark. The remark
/// that comes is signed by Kim, so it isn't what the list said: Jo's node
/// doesn't take it from this peer and notes the bad data. Nothing is
/// remembered of the remark itself, so another peer's list offers it
/// afresh (`community_discussion_two_peers.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn a_false_author_in_a_list_is_bad_data_when_the_record_comes() {
    lied_to(614, |mallory| Lie::Author(mallory.public())).await;
}

/// The same for a date later than the one the remark is signed with. A
/// node dates a record it stores no later than it's signed, so no honest
/// list gives one. An earlier date isn't told from an honest one: it can
/// only make this node pass the remark by in that peer's list
/// (`community_discussion_two_peers.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn a_later_date_in_a_list_is_bad_data_when_the_record_comes() {
    lied_to(615, |_| Lie::Later(HOUR)).await;
}

/// A peer built before stage 6 is pulled as it was. It can't read a
/// request for discussion and ends the connection on it, after it has
/// served the scopes that come first. For Jo's node that isn't a failed
/// pull, round after round: Alice's notes come, and what's said under
/// them doesn't, from this peer.
#[tokio::test(flavor = "multi_thread")]
async fn a_peer_built_before_stage_6_is_pulled_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(616);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let (alice, kim) = (SecretKey::generate(), SecretKey::generate());
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let top = note(&alice, gardeners, "Tomatoes are in", now() - DAY);
    write(&alices_node, &top);
    let said = remark(&kim, gardeners, &top, &top, "Lovely", now());
    write(&alices_node, &said);

    let (_router, old) = Liar::spawn(&net, media(&alices_node).await, Lie::OldBuild).await;
    let jo = start(dir.path(), &net, "Jo").await;
    jo.subscribe_community(&gardeners, Some(old.id()))
        .await
        .unwrap();
    // `pull` holds that no pull failed.
    pull(&jo).await;
    assert!(stored(&jo, &top) && !stored(&jo, &said));
    let second = note(&alice, gardeners, "Beans next", now());
    write(&alices_node, &second);
    pull(&jo).await;
    assert!(stored(&jo, &second) && !stored(&jo, &said));
    assert!(!jo.community_behind(&gardeners).unwrap());
}

/// A delete reaches a node that holds its record as context. Jo's node
/// keeps the last 30 days. Jimmy's remark of today sits under Kim's of 40
/// days ago, so Jo's node fetched Kim's as well, as the context of
/// Jimmy's: it's older than the horizon, and no list offered it. Then Kim
/// takes hers back. Jo's node hears of that in an ordinary pull, with
/// nobody opening the thread: Kim's remark isn't shown any more, its
/// record stays, and Jimmy's still sits under it.
///
/// And no more than that comes. Kim takes back another remark of 40 days
/// ago, which Jo's node never held. That delete costs Jo's node a line of
/// a list: it's passed by, neither it nor the remark is fetched, and
/// nothing waits.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_reaches_a_node_that_holds_its_record_as_context() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(617);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let (alice, kim, jimmy) = (
        SecretKey::generate(),
        SecretKey::generate(),
        SecretKey::generate(),
    );
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let top = note(&alice, gardeners, "Tomatoes are in", now() - 41 * DAY);
    write(&alices_node, &top);
    let old = remark(
        &kim,
        gardeners,
        &top,
        &top,
        "Mine are late",
        now() - 40 * DAY,
    );
    write(&alices_node, &old);
    let aside = remark(&kim, gardeners, &top, &top, "Beans too", now() - 40 * DAY);
    write(&alices_node, &aside);
    let tip = remark(&jimmy, gardeners, &top, &old, "Still?", now());
    write(&alices_node, &tip);

    let jo = start(dir.path(), &net, "Jo").await;
    jo.set_discussion_horizon(&gardeners, Some(now() - 30 * DAY));
    jo.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    let pulled = pull(&jo).await;
    assert_eq!(pulled.path_pages, 1, "{pulled:?}");
    assert!(shown(&jo, &gardeners, &old) && shown(&jo, &gardeners, &tip));
    assert!(
        !stored(&jo, &aside),
        "older than the horizon, nobody's context"
    );

    // Kim takes back the remark Jimmy answered.
    let taken_back = delete(&kim, gardeners, &old);
    write(&alices_node, &taken_back);
    let pulled = pull(&jo).await;
    assert!(
        stored(&jo, &taken_back),
        "the delete of a record held as context didn't come: {pulled:?}"
    );
    assert!(stored(&jo, &old) && !shown(&jo, &gardeners, &old));
    assert!(shown(&jo, &gardeners, &tip));

    // And the one Jo's node never held.
    let aside_back = delete(&kim, gardeners, &aside);
    write(&alices_node, &aside_back);
    jo.take_standing_events();
    let pulled = pull(&jo).await;
    assert_eq!(pulled.passed_by, 1, "{pulled:?}");
    assert!(
        !came(&jo)
            .iter()
            .any(|(id, _)| *id == aside_back.id() || *id == aside.id()),
        "neither was fetched"
    );
    assert!(!stored(&jo, &aside_back) && !stored(&jo, &aside));
    assert_eq!(rows(&jo, "community_pending"), 0);
    assert!(!jo.community_behind(&gardeners).unwrap());
    let pulled = pull(&jo).await;
    assert_eq!((pulled.listed, pulled.passed_by), (0, 0), "{pulled:?}");
}

/// A list that names a false record for a delete is bad data, whatever
/// else it leaves out. Jo's node holds Kim's remark of 40 days ago as the
/// context of Jimmy's, and not her other one of that day. Kim takes the
/// other one back. Jo's one peer lists that delete as the delete of the
/// remark Jo's node holds, and gives neither its author nor its date. Jo's
/// node asks for it, as a delete of a record it holds. What comes deletes
/// another record, so it isn't what the list said: Jo's node doesn't take
/// it from this peer and notes the bad data. Nothing waits, and the remark
/// Jo's node never wanted isn't asked for.
#[tokio::test(flavor = "multi_thread")]
async fn a_false_record_named_for_a_delete_is_bad_data_with_nothing_else_said() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(618);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let (alice, kim, jimmy) = (
        SecretKey::generate(),
        SecretKey::generate(),
        SecretKey::generate(),
    );
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let top = note(&alice, gardeners, "Tomatoes are in", now() - 41 * DAY);
    write(&alices_node, &top);
    let old = remark(
        &kim,
        gardeners,
        &top,
        &top,
        "Mine are late",
        now() - 40 * DAY,
    );
    write(&alices_node, &old);
    let aside = remark(&kim, gardeners, &top, &top, "Beans too", now() - 40 * DAY);
    write(&alices_node, &aside);
    let tip = remark(&jimmy, gardeners, &top, &old, "Still?", now());
    write(&alices_node, &tip);

    let (_router, liar) =
        Liar::spawn(&net, media(&alices_node).await, Lie::Deletes(old.id())).await;
    let jo = start(dir.path(), &net, "Jo").await;
    jo.set_discussion_horizon(&gardeners, Some(now() - 30 * DAY));
    jo.subscribe_community(&gardeners, Some(liar.id()))
        .await
        .unwrap();
    let pulled = pull(&jo).await;
    assert_eq!(pulled.false_hints, 0, "{pulled:?}");
    assert!(shown(&jo, &gardeners, &old) && shown(&jo, &gardeners, &tip));
    assert!(!stored(&jo, &aside));

    let aside_back = delete(&kim, gardeners, &aside);
    write(&alices_node, &aside_back);
    let pulled = pull(&jo).await;
    assert_eq!(
        pulled.false_hints, 1,
        "a delete that isn't of the record its entry named was taken: {pulled:?}"
    );
    let fetched = liar.fetched();
    assert!(fetched.contains(&aside_back.id()));
    assert!(!fetched.contains(&aside.id()));
    assert!(!stored(&jo, &aside_back) && !stored(&jo, &aside));
    assert!(
        shown(&jo, &gardeners, &old),
        "the remark it holds is as it was"
    );
    assert_eq!(rows(&jo, "community_pending"), 0);
    assert!(!jo.community_behind(&gardeners).unwrap());
}
