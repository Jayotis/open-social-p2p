//! What a visitor's node keeps of its visits stays within its room,
//! however often he reads on, and goes when its day is over though he
//! never visits again (ADR 0049, 6.4, corrected on review), on the
//! simulated network with real nodes.
//!
//! Gardeners has six of Alice's posts placed in it, and Kim wrote six
//! replies under the first. Lee subscribes to nothing. The room his
//! node's visits have is 32 MiB; the test sets it to less than the
//! community takes, so it's reached with a dozen records.
//!
//! - **The list of posts.** The node he reads from lists them one to a
//!   page. His node keeps what fits, says it has no room for more, and
//!   reads on no further. He asks five more times: it holds what it
//!   held, and not a byte past its room.
//! - **A thread.** With room for the posts and some of the replies, his
//!   node keeps the replies that fit and says so. He reads on five
//!   times: the same.
//! - **A day later** his node drops the visit by itself. He asked for
//!   nothing. The node does that when it starts and every ten minutes;
//!   the test runs the same pass by hand, as it doesn't wait ten minutes.
//!
//! This file moves the clock once, at its end, and holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{DAY, Liar, Lie, media, pass, start};
use iroh::EndpointId;
use osp_node::{Node, community_visit::set_visit_room, simnet::SimNet};
use osp_proto::{
    CommunityId, ObjectId,
    rpc::{ClientRequest, ClientResponse},
};
use replies::*;

/// How many posts Lee's node shows of the community after reading it
/// from `from`, and whether it said its room is used up.
async fn visit(node: &Node, community: CommunityId, from: EndpointId) -> (usize, bool) {
    match node
        .handle(ClientRequest::CommunityVisit { community, from })
        .await
    {
        ClientResponse::CommunityVisited { threads, full, .. } => (threads.len(), full),
        other => panic!("{other:?}"),
    }
}

/// The same of a thread's replies.
async fn visit_thread(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    from: EndpointId,
) -> (usize, bool) {
    let req = ClientRequest::CommunityVisitThread {
        community,
        post,
        from,
    };
    match node.handle(req).await {
        ClientResponse::CommunityVisitedThread { replies, full, .. } => (replies.len(), full),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_visitors_cache_keeps_to_its_room_and_goes_after_its_day() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(643);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let lee = start(dir.path(), &net, "Lee").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;

    // Five more posts of Alice's, and six replies of Kim's.
    for text in [
        "Beans are up",
        "Peas are done",
        "Kale is in",
        "Leeks next",
        "Garlic soon",
    ] {
        let post = post(&alice, text).await;
        let place = ClientRequest::CommunityPlace { community, post };
        match alice.handle(place).await {
            ClientResponse::Placed { .. } | ClientResponse::PlacementWaits { .. } => {}
            other => panic!("{other:?}"),
        }
        pulls(&[&kim, &alice]).await;
    }
    for n in 1..=6 {
        reply(&kim, community, tomatoes, None, &format!("Lovely, {n}")).await;
    }
    hears(&alice, community, &[&kim, &kim]).await;
    assert_eq!(lines(&alice, community, tomatoes).await.len(), 6);

    // What the whole of it takes in a visitor's cache: the posts, and
    // the posts with the thread.
    let alices = media(&alice).await;
    assert_eq!(visit(&lee, community, alices).await, (6, false));
    let posts = lee.visit_cache().unwrap().bytes;
    assert_eq!(
        visit_thread(&lee, community, tomatoes, alices).await,
        (6, false)
    );
    let all = lee.visit_cache().unwrap().bytes;
    assert!(0 < posts && posts < all);
    ok(&lee, ClientRequest::CommunityVisitForget { community }).await;
    assert_eq!(lee.visit_cache().unwrap().bytes, 0);

    // Room for about half the posts, listed one to a page. However often
    // Lee reads on, his node holds no more than its room.
    let (_router, pages) = Liar::spawn(&net, alices, Lie::Pages(1)).await;
    let room = posts / 2;
    set_visit_room(room);
    let mut held = Vec::new();
    for _ in 0..6 {
        let (shown, full) = visit(&lee, community, pages.id()).await;
        let cache = lee.visit_cache().unwrap();
        held.push((shown, full, cache.bytes));
    }
    let (shown, _, bytes) = held[0];
    assert!(
        held.iter().all(|h| h.2 <= room),
        "held past its room of {room} bytes: {held:?}"
    );
    assert!((1..6).contains(&shown), "{held:?}");
    assert_eq!(held, vec![(shown, true, bytes); 6], "the same each time");
    // A thread's page adds nothing either.
    let (_, full) = visit_thread(&lee, community, tomatoes, pages.id()).await;
    assert!(full);
    assert!(lee.visit_cache().unwrap().bytes <= room);
    ok(&lee, ClientRequest::CommunityVisitForget { community }).await;

    // Room for the posts and about half the replies.
    let room = posts + (all - posts) / 2;
    set_visit_room(room);
    assert_eq!(visit(&lee, community, alices).await, (6, false));
    let mut held = Vec::new();
    for _ in 0..6 {
        let (shown, full) = visit_thread(&lee, community, tomatoes, alices).await;
        held.push((shown, full, lee.visit_cache().unwrap().bytes));
    }
    let (shown, _, bytes) = held[0];
    assert!(
        held.iter().all(|h| h.2 <= room),
        "held past its room of {room} bytes: {held:?}"
    );
    assert!((1..6).contains(&shown), "{held:?}");
    assert_eq!(held, vec![(shown, true, bytes); 6], "the same each time");
    // The list of posts, read again, takes it no further.
    assert_eq!(visit(&lee, community, alices).await, (6, false));
    assert!(lee.visit_cache().unwrap().bytes <= room);

    // A day after the visit began, the node drops it by itself.
    let before = lee.visit_cache().unwrap();
    assert!(before.communities == 1 && before.records > 6, "{before:?}");
    pass(DAY - 60_000);
    assert_eq!(lee.sweep_visits().unwrap(), 0);
    assert_eq!(lee.visit_cache().unwrap(), before, "not before its day");
    pass(60_000);
    assert_eq!(lee.sweep_visits().unwrap(), 1);
    let after = lee.visit_cache().unwrap();
    assert_eq!(
        (after.communities, after.records, after.bytes),
        (0, 0, 0),
        "a visit past its day is still on the node"
    );
}
