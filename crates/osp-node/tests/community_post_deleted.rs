//! A deleted post never comes back to a community (ADR 0049, 6.0g and
//! 6.3; changes 2 and 14), on the simulated network with real nodes.
//!
//! Alice's post "Tomatoes are in" is placed in Gardeners and confirmed
//! on her node, Kim's and Jimmy's. Kim answers it. Lee's node subscribes,
//! takes the thread from Alice's node, and then hears from nobody: it's
//! the peer that's out of date.
//!
//! Sam subscribes too: a newcomer, with a declaration and nothing more.
//! Sam follows Alice, outside the community. Alice deletes the post from
//! her profile, and her node goes off before its next round in the
//! community: it never writes the community's delete itself.
//!
//! - Sam's node has Alice's signed delete from her profile. It drops the
//!   post in Gardeners at once, and in its next round writes a delete of
//!   the placement that carries Alice's own as its proof, signed with a
//!   key made for that one record: neither Sam's identity nor Alice's.
//!   A newcomer's node can: the proof decides, and nothing about the
//!   carrier is read.
//! - Kim's node hears it from Sam's, and Jimmy's from Kim's: each drops
//!   the post. The thread stays, Kim's reply with it, and Jimmy's answer
//!   under it is taken.
//! - Jo's node subscribes two days later and hears from Kim's: it takes
//!   the placement with the delete beside it, and the replies, and never
//!   holds the post. Then it hears from Lee's node, which offers the
//!   placement with the post and its receipts. Nothing comes back.
//! - Bob's node is the control: it subscribes and hears from Lee's node
//!   only. It holds the post, as any node does that has heard nothing
//!   else. One pull from Kim's node and the post is gone there too, and
//!   on Lee's when it hears.
//!
//! A round pulls from peers drawn at random, so the test names each pull
//! (`hears`). The clock is moved here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use std::time::Duration;

use discussion::{DAY, came, media, pass, rows, start};
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityBody, CommunityId, ObjectId, Payload,
    rpc::{ClientRequest, ClientResponse, PostState},
};
use replies::*;

/// Where `post` stands in `community` on `node`.
async fn state(node: &Node, community: CommunityId, post: ObjectId) -> Option<PostState> {
    match node
        .handle(ClientRequest::CommunityPlacements { community, post })
        .await
    {
        ClientResponse::Placements { post, .. } => post,
        other => panic!("{other:?}"),
    }
}

/// How many placed posts `node` keeps beside their placements.
fn posts_kept(node: &Node) -> u64 {
    rows(node, "community_content")
}

async fn call(node: &Node, req: ClientRequest) -> ClientResponse {
    match node.handle(req).await {
        ClientResponse::Error { message } => panic!("request failed: {message}"),
        resp => resp,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_post_is_never_restored_by_a_peer_that_has_not_heard() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(630);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let lee = start(dir.path(), &net, "Lee").await;
    let sam = start(dir.path(), &net, "Sam").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;

    let lovely = reply(&kim, community, tomatoes, None, "They look lovely.").await;
    hears(&alice, community, &[&kim]).await;
    hears(&jimmy, community, &[&kim]).await;

    // Lee's node takes the thread from Alice's, and hears no more.
    lee.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    hears(&lee, community, &[&alice]).await;
    hears(&lee, community, &[&alice]).await;
    assert_eq!(
        state(&lee, community, tomatoes).await,
        Some(PostState::Shown)
    );
    assert_eq!(posts_kept(&lee), 1);

    // Sam subscribes: a newcomer. Sam follows Alice, outside Gardeners.
    sam.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    hears(&sam, community, &[&alice]).await;
    hears(&sam, community, &[&alice]).await;
    assert_eq!(
        state(&sam, community, tomatoes).await,
        Some(PostState::Shown)
    );
    let ClientResponse::Ticket { ticket } = call(&alice, ClientRequest::Invite).await else {
        panic!("no ticket");
    };
    call(&sam, ClientRequest::Follow { ticket }).await;
    call(&sam, ClientRequest::Sync).await;

    // Alice deletes the post from her profile.
    call(&alice, ClientRequest::Delete { id: tomatoes }).await;
    // Gone from Gardeners on her own node at once.
    assert_eq!(
        state(&alice, community, tomatoes).await,
        Some(PostState::Deleted)
    );
    assert_eq!(posts_kept(&alice), 0);

    // Sam's node has the delete from Alice's profile, and Alice's node
    // goes off before its round in the community.
    call(&sam, ClientRequest::Sync).await;
    assert!(sam.knows_deleted(&tomatoes).unwrap());
    let alices = alice.identity();
    alice.shutdown().await.unwrap();
    assert_eq!(
        state(&sam, community, tomatoes).await,
        Some(PostState::Deleted)
    );
    assert_eq!(posts_kept(&sam), 0);
    for node in [&kim, &jimmy] {
        assert_eq!(
            state(node, community, tomatoes).await,
            Some(PostState::Shown)
        );
    }

    // Sam's node carries it into the community in its next round, and
    // writes it once.
    let records = rows(&sam, "community_records");
    sam.pull_communities().await.unwrap();
    assert_eq!(rows(&sam, "community_records"), records + 1);
    sam.pull_communities().await.unwrap();
    assert_eq!(rows(&sam, "community_records"), records + 1);

    // Kim's node hears. What came is a delete with Alice's own as its
    // proof, under a key that is nobody's identity.
    came(&kim);
    hears(&kim, community, &[&sam]).await;
    let mut carried = 0;
    for (id, _) in came(&kim) {
        let record = kim.community_record(&id).unwrap().expect("stored");
        let Ok(Payload::Community(r)) = record.verify() else {
            panic!("not a community record");
        };
        if let CommunityBody::Delete(d) = &r.body {
            let proof = d.proof.as_ref().expect("a carried delete has a proof");
            assert_eq!(proof.signer(), alices);
            for known in [&sam, &kim, &jimmy, &lee] {
                assert_ne!(r.actor, known.identity());
            }
            assert_ne!(r.actor, alices);
            carried += 1;
        }
    }
    assert_eq!(carried, 1);
    // Jimmy's hears it from Kim's.
    hears(&jimmy, community, &[&kim]).await;
    for node in [&kim, &jimmy] {
        assert_eq!(
            state(node, community, tomatoes).await,
            Some(PostState::Deleted)
        );
        assert_eq!(posts_kept(node), 0);
        // Neither writes a delete of its own: each holds one.
        let records = rows(node, "community_records");
        node.pull_communities().await.unwrap();
        assert_eq!(rows(node, "community_records"), records);
    }

    // The conversation survives: Kim's reply is on both, and Jimmy's
    // answer is taken.
    assert!(in_thread(&jimmy, community, tomatoes, lovely).await);
    let answer = reply(&jimmy, community, tomatoes, Some(lovely), "They did.").await;
    hears(&kim, community, &[&jimmy]).await;
    assert!(in_thread(&kim, community, tomatoes, answer).await);

    // Jo's node subscribes two days later and hears from Kim's.
    pass(2 * DAY);
    jo.subscribe_community(&community, Some(media(&kim).await))
        .await
        .unwrap();
    hears(&jo, community, &[&kim]).await;
    hears(&jo, community, &[&kim]).await;
    assert_eq!(
        state(&jo, community, tomatoes).await,
        Some(PostState::Deleted)
    );
    assert_eq!(posts_kept(&jo), 0);
    assert_eq!(
        lines(&jo, community, tomatoes).await,
        lines(&kim, community, tomatoes).await
    );
    assert_eq!(lines(&jo, community, tomatoes).await.len(), 2);
    // Then from Lee's, which still holds the post and offers it.
    assert_eq!(
        state(&lee, community, tomatoes).await,
        Some(PostState::Shown)
    );
    hears(&jo, community, &[&lee]).await;
    hears(&jo, community, &[&lee]).await;
    assert_eq!(
        state(&jo, community, tomatoes).await,
        Some(PostState::Deleted)
    );
    assert_eq!(posts_kept(&jo), 0);

    // The control: Bob's node hears from Lee's only, and holds the post.
    bob.subscribe_community(&community, Some(media(&lee).await))
        .await
        .unwrap();
    hears(&bob, community, &[&lee]).await;
    hears(&bob, community, &[&lee]).await;
    assert_eq!(
        state(&bob, community, tomatoes).await,
        Some(PostState::Shown)
    );
    assert_eq!(posts_kept(&bob), 1);
    // One pull from Kim's node, and it's gone. Lee's hears from Jo's.
    hears(&bob, community, &[&kim]).await;
    assert_eq!(
        state(&bob, community, tomatoes).await,
        Some(PostState::Deleted)
    );
    assert_eq!(posts_kept(&bob), 0);
    hears(&lee, community, &[&jo]).await;
    assert_eq!(
        state(&lee, community, tomatoes).await,
        Some(PostState::Deleted)
    );
    assert_eq!(posts_kept(&lee), 0);
    // And Bob's node, offered the post by Lee's before, isn't again.
    hears(&bob, community, &[&lee]).await;
    assert_eq!(posts_kept(&bob), 0);

    for node in [kim, jimmy, lee, sam, jo, bob] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
