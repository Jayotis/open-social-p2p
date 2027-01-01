//! One post placed in two communities (Doc 25 G's sixth scenario; ADR
//! 0049, 6.1 to 6.3), on the simulated network with real nodes.
//!
//! Alice's node is a founder of Gardeners and of Walkers. Kim and Jimmy
//! are founding members of both. Alice writes "Tomatoes are in" once and
//! places it in each.
//!
//! - **Two placements, two threads.** Each community has a placement of
//!   its own, confirmed by receipts of its own. Kim answers in
//!   Gardeners and Jimmy in Walkers: each thread holds its own reply
//!   and not the other's, on every node.
//! - **A reply can't cross.** Kim can't answer, in Gardeners, the reply
//!   Jimmy wrote in Walkers.
//! - **A subscriber of one sees one.** Jo's node subscribes to Walkers
//!   alone: it takes that thread, and holds nothing of Gardeners.
//! - **A withdrawal is one community's.** Alice takes the post out of
//!   Gardeners. It stays in Walkers, shown, with the post kept beside
//!   that placement, and both threads keep their replies.
//! - **The post's own delete takes it from both.** Alice deletes the
//!   post. It's gone from Walkers and stays gone from Gardeners, on
//!   every node; nothing places it again in either; and both threads
//!   still hold what was said.
//!
//! A round pulls from peers drawn at random, so the test names each pull
//! (`hears`) where the order matters.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use std::time::Duration;

use discussion::{media, rows, start};
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, ObjectId,
    rpc::{ClientRequest, ClientResponse, PostState},
};
use replies::*;

/// Where `post` stands in `community` on `node`: its state there, and
/// each placement the node holds with whether it's confirmed and how
/// many receipts it has.
async fn stands(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
) -> (Option<PostState>, Vec<(ObjectId, bool, u32)>) {
    match node
        .handle(ClientRequest::CommunityPlacements { community, post })
        .await
    {
        ClientResponse::Placements {
            placements, post, ..
        } => (
            post,
            placements
                .into_iter()
                .map(|p| (p.placement, p.confirmed, p.receipts))
                .collect(),
        ),
        other => panic!("{other:?}"),
    }
}

/// How many placed posts `node` keeps beside their placements: one row
/// for each placement whose post is kept.
fn posts_kept(node: &Node) -> u64 {
    rows(node, "community_content")
}

/// The texts of the thread under `post` in `community` on `node`.
async fn said(node: &Node, community: CommunityId, post: ObjectId) -> Vec<String> {
    thread(node, community, post)
        .await
        .into_iter()
        .map(|r| r.text.unwrap_or_default())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn one_post_in_two_communities_is_two_threads_and_its_delete_takes_it_from_both() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(651);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let (a, k, j) = (alice.identity(), kim.identity(), jimmy.identity());
    let gardeners = found_named(&alice, "Gardeners", vec![a], vec![a, k, j]).await;
    let walkers = found_named(&alice, "Walkers", vec![a], vec![a, k, j]).await;
    assert_ne!(gardeners, walkers);
    let both = [gardeners, walkers];

    // One post, asked into each community. Kim's and Jimmy's nodes
    // subscribe to both and read Alice's lists; hers signs each placement
    // in its next round; theirs sign for each; the receipts go round.
    let tomatoes = post(&alice, "Tomatoes are in").await;
    let alices = media(&alice).await;
    for community in both {
        let waits = alice
            .handle(ClientRequest::CommunityPlace {
                community,
                post: tomatoes,
            })
            .await;
        assert!(
            matches!(waits, ClientResponse::PlacementWaits { .. }),
            "{waits:?}"
        );
        for node in [&kim, &jimmy] {
            node.subscribe_community(&community, Some(alices))
                .await
                .unwrap();
            knows(&alice, community, node).await;
        }
    }
    pulls(&[&kim, &jimmy, &alice, &kim, &alice, &jimmy, &alice, &kim]).await;

    // Two placements, two threads: each community has a placement of its
    // own, confirmed by two receipts of its own.
    let mut placed = Vec::new();
    for community in both {
        let (state, held) = stands(&alice, community, tomatoes).await;
        assert_eq!(state, Some(PostState::Shown));
        let [(placement, true, receipts)] = held[..] else {
            panic!("{held:?}");
        };
        assert!(receipts >= 2, "{held:?}");
        for node in [&kim, &jimmy] {
            let (state, theirs) = stands(node, community, tomatoes).await;
            assert_eq!(state, Some(PostState::Shown));
            assert!(
                matches!(theirs[..], [(p, true, r)] if p == placement && r >= 2),
                "{theirs:?}"
            );
        }
        placed.push(placement);
    }
    assert_ne!(placed[0], placed[1]);
    for node in [&alice, &kim, &jimmy] {
        assert_eq!(posts_kept(node), 2);
    }

    // Kim answers in Gardeners, Jimmy in Walkers. Each thread holds its
    // own reply and not the other's.
    let lovely = reply(&kim, gardeners, tomatoes, None, "They look lovely.").await;
    let path = reply(&jimmy, walkers, tomatoes, None, "By the canal path?").await;
    for community in both {
        hears(&alice, community, &[&kim, &jimmy]).await;
        hears(&kim, community, &[&jimmy]).await;
        hears(&jimmy, community, &[&kim]).await;
    }
    for node in [&alice, &kim, &jimmy] {
        assert_eq!(said(node, gardeners, tomatoes).await, ["They look lovely."]);
        assert_eq!(said(node, walkers, tomatoes).await, ["By the canal path?"]);
        assert!(!in_thread(node, gardeners, tomatoes, path).await);
        assert!(!in_thread(node, walkers, tomatoes, lovely).await);
    }

    // A reply can't cross: Kim can't answer Jimmy's Walkers reply in
    // Gardeners. Her node holds it, in the other thread.
    match kim
        .handle(say(gardeners, tomatoes, Some(path), "Which path?"))
        .await
    {
        ClientResponse::Error { message } => {
            assert!(message.contains("another thread"), "{message}")
        }
        other => panic!("a reply across two communities was taken: {other:?}"),
    }
    assert_eq!(said(&kim, gardeners, tomatoes).await, ["They look lovely."]);

    // Jo's node subscribes to Walkers alone and hears from Kim's, which
    // carries both: it takes Walkers' thread and nothing of Gardeners.
    jo.subscribe_community(&walkers, Some(media(&kim).await))
        .await
        .unwrap();
    hears(&jo, walkers, &[&kim]).await;
    hears(&jo, walkers, &[&kim]).await;
    let (state, held) = stands(&jo, walkers, tomatoes).await;
    assert_eq!(state, Some(PostState::Shown));
    assert!(
        matches!(held[..], [(p, true, _)] if p == placed[1]),
        "{held:?}"
    );
    assert_eq!(said(&jo, walkers, tomatoes).await, ["By the canal path?"]);
    assert_eq!(posts_kept(&jo), 1);
    match jo
        .handle(ClientRequest::CommunityPlacements {
            community: gardeners,
            post: tomatoes,
        })
        .await
    {
        ClientResponse::Error { .. } => {}
        ClientResponse::Placements {
            placements, post, ..
        } => assert!(placements.is_empty() && post.is_none(), "{placements:?}"),
        other => panic!("{other:?}"),
    }

    // Alice takes the post out of Gardeners. It's withdrawn there and
    // shown in Walkers, where the post is still kept; both threads keep
    // their replies.
    ok(
        &alice,
        ClientRequest::CommunityWithdraw {
            community: gardeners,
            post: tomatoes,
        },
    )
    .await;
    hears(&kim, gardeners, &[&alice]).await;
    hears(&jimmy, gardeners, &[&kim]).await;
    for node in [&alice, &kim, &jimmy] {
        assert_eq!(
            stands(node, gardeners, tomatoes).await.0,
            Some(PostState::Withdrawn)
        );
        assert_eq!(
            stands(node, walkers, tomatoes).await.0,
            Some(PostState::Shown)
        );
        assert_eq!(posts_kept(node), 1);
        assert_eq!(said(node, gardeners, tomatoes).await, ["They look lovely."]);
        assert_eq!(said(node, walkers, tomatoes).await, ["By the canal path?"]);
    }
    // Talk goes on in each: under the withdrawn post, and under the one
    // still shown.
    let did = reply(&jimmy, gardeners, tomatoes, Some(lovely), "They did.").await;
    let yes = reply(&kim, walkers, tomatoes, Some(path), "Yes, that one.").await;
    for community in both {
        hears(&kim, community, &[&jimmy]).await;
        hears(&jimmy, community, &[&kim]).await;
        hears(&alice, community, &[&kim]).await;
    }
    hears(&jo, walkers, &[&kim]).await;

    // Alice deletes the post itself. On her node it's gone from both at
    // once.
    if let ClientResponse::Error { message } =
        alice.handle(ClientRequest::Delete { id: tomatoes }).await
    {
        panic!("{message}");
    }
    assert_eq!(
        stands(&alice, walkers, tomatoes).await.0,
        Some(PostState::Deleted)
    );
    assert_eq!(posts_kept(&alice), 0);
    // Her node's next round writes the delete into each community it
    // placed the post in, and the others hear it there.
    pulls(&[&alice]).await;
    for community in both {
        hears(&kim, community, &[&alice]).await;
        hears(&jimmy, community, &[&kim]).await;
    }
    hears(&jo, walkers, &[&kim]).await;
    for node in [&alice, &kim, &jimmy] {
        assert_eq!(
            stands(node, walkers, tomatoes).await.0,
            Some(PostState::Deleted)
        );
        // In Gardeners the post was out already, and stays out: a node
        // says withdrawn or deleted there, and never shown.
        let there = stands(node, gardeners, tomatoes).await.0;
        assert_eq!(there, Some(PostState::Deleted));
        assert_eq!(posts_kept(node), 0);
        // What was said stays, in each thread apart.
        assert_eq!(
            said(node, gardeners, tomatoes).await,
            ["They look lovely.", "They did."]
        );
        assert_eq!(
            said(node, walkers, tomatoes).await,
            ["By the canal path?", "Yes, that one."]
        );
        assert!(in_thread(node, gardeners, tomatoes, did).await);
        assert!(in_thread(node, walkers, tomatoes, yes).await);
    }
    assert_eq!(
        stands(&jo, walkers, tomatoes).await.0,
        Some(PostState::Deleted)
    );
    assert_eq!(posts_kept(&jo), 0);
    assert_eq!(
        said(&jo, walkers, tomatoes).await,
        ["By the canal path?", "Yes, that one."]
    );

    // Nothing places a deleted post again, in either: her node no longer
    // holds it to place.
    for community in both {
        match alice
            .handle(ClientRequest::CommunityPlace {
                community,
                post: tomatoes,
            })
            .await
        {
            ClientResponse::Error { message } => {
                assert!(message.contains("doesn't hold that post"), "{message}")
            }
            other => panic!("a deleted post was placed again: {other:?}"),
        }
    }

    for node in [alice, kim, jimmy, jo] {
        node.shutdown().await.unwrap();
    }
}
