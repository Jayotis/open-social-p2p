//! A post taken out of a community and put back, and its thread closed
//! and reopened (ADR 0049, 6.3; changes 14 and 16), on the simulated
//! network with real nodes.
//!
//! Alice's post "Tomatoes are in" is placed in Gardeners and confirmed
//! on her node, Kim's and Jimmy's. Kim answers it.
//!
//! - Alice takes the post out of Gardeners. Her node, Kim's and Jimmy's
//!   stop keeping it. The thread stays with Kim's reply, and Jimmy's
//!   answer under it is taken everywhere.
//! - Jo's node subscribes a day later and hears from Kim's: it takes the
//!   placement without a post, with the withdrawal that says why, and
//!   the same replies.
//! - Alice puts the post back: a second placement that names the
//!   withdrawal. Kim's and Jimmy's nodes see it and sign for it. Every
//!   node shows the post again, beside the second placement only, in
//!   the same thread with the same replies.
//! - Alice, the founder, closes the thread. Kim, a member, can't. Kim's
//!   node hasn't heard yet and takes a reply of hers; when it hears of
//!   the closure the reply goes, and Alice's node never takes it. Kim is
//!   told the thread is closed.
//! - Alice reopens it. Kim's next reply is taken on all four nodes,
//!   which hold the same thread.
//!
//! A round pulls from peers drawn at random, so the test names each pull
//! (`hears`) where the order matters. The clock is moved here, so this
//! file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use std::time::Duration;

use discussion::{HOUR, media, pass, rows, start};
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, ObjectId,
    rpc::{ClientRequest, ClientResponse, PostState},
};
use replies::*;

/// Where `post` stands in `community` on `node`, how many placements of
/// it the node holds, and whether its thread is closed now.
async fn stands(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
) -> (Option<PostState>, usize, bool) {
    match node
        .handle(ClientRequest::CommunityPlacements { community, post })
        .await
    {
        ClientResponse::Placements {
            placements,
            post,
            closed,
            ..
        } => (post, placements.len(), closed),
        other => panic!("{other:?}"),
    }
}

/// How many placed posts `node` keeps beside their placements.
fn posts_kept(node: &Node) -> u64 {
    rows(node, "community_content")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_post_is_taken_out_and_put_back_and_its_thread_closed_and_reopened() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(631);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;
    let withdraw = ClientRequest::CommunityWithdraw {
        community,
        post: tomatoes,
    };
    let close = ClientRequest::CommunityThreadClose {
        community,
        post: tomatoes,
    };
    let reopen = ClientRequest::CommunityThreadReopen {
        community,
        post: tomatoes,
    };

    let lovely = reply(&kim, community, tomatoes, None, "They look lovely.").await;
    hears(&alice, community, &[&kim]).await;
    hears(&jimmy, community, &[&kim]).await;

    // Only Alice takes her post out.
    refused(&kim, withdraw.clone(), "isn't placed there").await;
    ok(&alice, withdraw.clone()).await;
    refused(&alice, withdraw.clone(), "withdrawn from there already").await;
    hears(&kim, community, &[&alice]).await;
    hears(&jimmy, community, &[&kim]).await;
    for node in [&alice, &kim, &jimmy] {
        assert_eq!(
            stands(node, community, tomatoes).await,
            (Some(PostState::Withdrawn), 1, false)
        );
        assert_eq!(posts_kept(node), 0);
        assert!(in_thread(node, community, tomatoes, lovely).await);
    }
    // The conversation goes on under the withdrawn post.
    let answer = reply(&jimmy, community, tomatoes, Some(lovely), "They did.").await;
    hears(&kim, community, &[&jimmy]).await;
    hears(&alice, community, &[&kim]).await;
    assert!(in_thread(&alice, community, tomatoes, answer).await);

    // Jo's node subscribes a day later: the placement comes without a
    // post, and with the withdrawal that says why.
    pass(25 * HOUR);
    jo.subscribe_community(&community, Some(media(&kim).await))
        .await
        .unwrap();
    hears(&jo, community, &[&kim]).await;
    hears(&jo, community, &[&kim]).await;
    assert_eq!(
        stands(&jo, community, tomatoes).await,
        (Some(PostState::Withdrawn), 1, false)
    );
    assert_eq!(posts_kept(&jo), 0);
    assert_eq!(
        lines(&jo, community, tomatoes).await,
        lines(&kim, community, tomatoes).await
    );

    // Alice puts it back. Her node signs once a node has read her list
    // again, and Kim's and Jimmy's nodes sign for the new placement.
    let place = ClientRequest::CommunityPlace {
        community,
        post: tomatoes,
    };
    let asked = alice.handle(place).await;
    assert!(
        matches!(
            asked,
            ClientResponse::PlacementWaits { .. } | ClientResponse::Placed { .. }
        ),
        "{asked:?}"
    );
    pulls(&[&kim, &jimmy, &alice, &kim, &alice, &jimmy, &alice, &kim]).await;
    hears(&jimmy, community, &[&alice, &kim]).await;
    hears(&jo, community, &[&kim]).await;
    hears(&jo, community, &[&kim]).await;
    for node in [&alice, &kim, &jimmy, &jo] {
        assert_eq!(
            stands(node, community, tomatoes).await,
            (Some(PostState::Shown), 2, false),
            "on {}",
            node.identity().fmt_short()
        );
        assert_eq!(posts_kept(node), 1);
        assert_eq!(lines(node, community, tomatoes).await.len(), 2);
    }

    // Alice, the founder, closes the thread. Kim can't.
    refused(&kim, close.clone(), "isn't a moderator").await;
    refused(&alice, reopen.clone(), "isn't closed").await;
    pass(HOUR);
    ok(&alice, close.clone()).await;
    refused(&alice, close.clone(), "closed already").await;
    assert!(stands(&alice, community, tomatoes).await.2);
    // Kim's node hasn't heard, and takes her reply. When it hears, the
    // reply goes; Alice's node never takes it.
    pass(HOUR);
    let unheard = reply(&kim, community, tomatoes, None, "Any left?").await;
    assert!(in_thread(&kim, community, tomatoes, unheard).await);
    hears(&alice, community, &[&kim]).await;
    assert!(!in_thread(&alice, community, tomatoes, unheard).await);
    hears(&kim, community, &[&alice]).await;
    assert!(stands(&kim, community, tomatoes).await.2);
    assert!(!in_thread(&kim, community, tomatoes, unheard).await);
    refused(
        &kim,
        say(community, tomatoes, None, "Any left?"),
        "that thread is closed",
    )
    .await;
    assert_eq!(lines(&kim, community, tomatoes).await.len(), 2);

    // Alice reopens it, and Kim's next reply is taken everywhere.
    pass(HOUR);
    ok(&alice, reopen.clone()).await;
    refused(&alice, reopen, "isn't closed").await;
    hears(&kim, community, &[&alice]).await;
    assert!(!stands(&kim, community, tomatoes).await.2);
    let asked = reply(&kim, community, tomatoes, None, "Any left now?").await;
    hears(&alice, community, &[&kim]).await;
    hears(&jimmy, community, &[&alice, &kim]).await;
    hears(&jo, community, &[&kim]).await;
    let thread = lines(&alice, community, tomatoes).await;
    assert_eq!(thread.len(), 3);
    for node in [&alice, &kim, &jimmy, &jo] {
        assert_eq!(lines(node, community, tomatoes).await, thread);
        assert!(in_thread(node, community, tomatoes, asked).await);
        assert_eq!(
            stands(node, community, tomatoes).await,
            (Some(PostState::Shown), 2, false)
        );
    }

    for node in [alice, kim, jimmy, jo] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
