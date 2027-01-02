//! Opening an older thread brings it a page at a time, through a viewing
//! endpoint of its own (ADR 0049, 6.4 and 6.0h), on the simulated network
//! with real nodes.
//!
//! Kim and Jimmy answer Alice's post 120 times between them. Two hours
//! later Kim answers once more. Jo subscribes after that, and his node
//! keeps replies since a moment between the two: it lists Kim's last
//! reply and none of the 120.
//!
//! - **What Jo is told.** His node says since when it keeps replies, and
//!   that earlier replies of this thread may not be here: the thread
//!   began before that date. It doesn't say the community is behind.
//! - **He opens the thread.** His node asks the peer for the thread's
//!   list, whatever its records' dates, and takes the first 100. More are
//!   to come, and it says so, and that 100 earlier replies were found.
//! - **He reads on.** The next page brings the other 20, and 120 were
//!   found. The peer's list was read to its end and all it named is
//!   held. The line about earlier replies stays (amended 2026-12-29): the
//!   node can't know that list was whole, and nothing says the thread is
//!   complete. It let nothing go, so it counts nothing as missing.
//! - **What the peer saw.** The pages were asked from an endpoint that
//!   isn't one of his node's own, and isn't the one its pulls from that
//!   peer came from. The peer's node kept nothing of it.
//! - **Opening again** asks again and brings nothing new.
//!
//! The peer is Alice's node behind an endpoint the test runs, which
//! passes everything on as it is and notes where each request came from.
//! The clock is moved here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{HOUR, Liar, Lie, media, now, pass, start};
use osp_node::simnet::SimNet;
use replies::*;

#[tokio::test(flavor = "multi_thread")]
async fn an_older_thread_comes_a_page_at_a_time_through_its_own_viewing_endpoint() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(640);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;

    // 120 replies: Kim's 70, each of Jimmy's 50 under one of hers.
    let mut kims = Vec::new();
    for n in 0..70 {
        let text = format!("Row {n} is ripe");
        kims.push(reply(&kim, community, tomatoes, None, &text).await);
    }
    hears(&jimmy, community, &[&kim]).await;
    for (n, row) in kims.iter().enumerate().take(50) {
        let text = format!("Picked row {n}");
        reply(&jimmy, community, tomatoes, Some(*row), &text).await;
    }
    hears(&alice, community, &[&kim, &jimmy]).await;
    assert_eq!(lines(&alice, community, tomatoes).await.len(), 120);

    // Two hours on, one more.
    pass(HOUR);
    let between = now();
    pass(HOUR);
    let slugs = reply(&kim, community, tomatoes, None, "Slugs this week").await;
    hears(&alice, community, &[&kim]).await;

    // Jo subscribes, and his node keeps replies since between the two.
    let (_router, peer) = Liar::spawn(&net, media(&alice).await, Lie::Watches).await;
    jo.subscribe_community(&community, Some(peer.id()))
        .await
        .unwrap();
    jo.keep_discussion_since(&community, between).unwrap();
    for _ in 0..2 {
        jo.pull_community_from(&community, peer.id()).await.unwrap();
    }
    let held: Vec<_> = lines(&jo, community, tomatoes).await;
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].0, slugs);
    let told = reading(&jo, community, tomatoes).await;
    assert_eq!(told.since_ms, Some(between));
    assert!(told.earlier && told.opened_ms.is_none() && !told.more);
    assert_eq!((told.missing, told.found), (0, 0));
    assert!(told.look_for_more());
    let sub = match jo
        .handle(osp_proto::rpc::ClientRequest::CommunitySubscriptions)
        .await
    {
        osp_proto::rpc::ClientResponse::Subscriptions { subscriptions, .. } => subscriptions
            .into_iter()
            .find(|s| s.community == community)
            .unwrap(),
        other => panic!("{other:?}"),
    };
    let kept = sub
        .discussion
        .clone()
        .expect("what it keeps of the discussion");
    assert_eq!((kept.since_ms, kept.no_longer_fits), (Some(between), false));
    assert!(sub.catch_up.is_none(), "not behind: {sub:?}");

    // He opens the thread: the first 100, and more to come.
    let pulls_from = peer.asked("ids");
    assert!(!pulls_from.is_empty() && peer.asked("thread").is_empty());
    let before = alice.community_table_rows().unwrap();
    let (stored, not_kept, told) = open(&jo, community, tomatoes).await;
    assert_eq!((stored, not_kept), (100, 0));
    assert!(told.earlier && told.more && told.opened_ms.is_some());
    assert_eq!((told.missing, told.found), (0, 100));
    assert_eq!(lines(&jo, community, tomatoes).await.len(), 101);

    // He reads on: the other 20, and the list's end.
    let looked = look(&jo, community, tomatoes).await;
    assert_eq!(
        (looked.replies, looked.recovered, looked.not_kept),
        (20, 0, 0)
    );
    let told = looked.reading;
    assert!(told.earlier && !told.more, "the line stays: {told:?}");
    assert_eq!((told.missing, told.found), (0, 120));
    assert!(!told.members_uncertain && !told.newcomers_uncertain);
    assert!(told.look_for_more(), "and looking for more stays offered");
    assert_eq!(
        told.since_ms,
        Some(between),
        "it still keeps replies since then"
    );
    assert_eq!(
        lines(&jo, community, tomatoes).await,
        lines(&alice, community, tomatoes).await
    );

    // What the peer saw of it, and what Alice's node kept: nothing.
    let pages_from = peer.asked("thread");
    assert!(!pages_from.is_empty());
    let own = jo.endpoint_ids();
    for from in &pages_from {
        assert!(!own.contains(from), "asked from one of the node's own");
        assert!(
            !pulls_from.contains(from),
            "asked from the endpoint its pulls use"
        );
    }
    assert_eq!(alice.community_table_rows().unwrap(), before);

    // Opening again asks again, and nothing new comes.
    let (stored, not_kept, told) = open(&jo, community, tomatoes).await;
    assert_eq!((stored, not_kept), (0, 0));
    assert!(told.earlier && !told.more);
    assert_eq!((told.missing, told.found), (0, 120));

    // A post his node holds no placement of opens nothing.
    refused(
        &jo,
        osp_proto::rpc::ClientRequest::CommunityThreadOpen {
            community,
            post: slugs,
        },
        "holds no placement",
    )
    .await;
}
