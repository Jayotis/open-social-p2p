//! A community's talk on a node with little room (ADR 0049, 6.0c, 6.0d
//! and 6.2; changes 9 and 10), on the simulated network with real nodes.
//!
//! Alice, Kim and Jimmy say a great deal under Alice's post: ninety long
//! replies. Jo's node has room for about a third of that.
//!
//! - It takes the replies as they're listed, the oldest first, and when
//!   the room is used each new one takes the place of the oldest it
//!   holds. It ends with the newest, inside its budget. The community
//!   isn't paused or out of date, and the thread's placement, its post
//!   and its receipts are where they were: talk takes no other record's
//!   room.
//! - Its horizon has moved forward to the newest reply it let go, so the
//!   next pull asks for none of them again.
//! - Jo's own reply finds room, and is never the one that goes.
//! - Alice places a second post. Its placement, the post and the receipts
//!   are records, which come before discussion in the order of room:
//!   replies give way to them, and the new thread is shown.
//! - Jo raises the budget. The horizon goes back to where it was, and the
//!   node fetches the replies it let go: the whole thread.
//!
//! A round pulls from peers drawn at random, so the test names each pull
//! (`hears`). The clock is moved here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{media, pass, start};
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, ObjectId,
    rpc::{ClientRequest, ClientResponse, SubscriptionState},
};
use replies::*;

/// Whether `node` shows `post`'s placement in `community` as confirmed.
async fn placed(node: &Node, community: CommunityId, post: ObjectId) -> bool {
    match node
        .handle(ClientRequest::CommunityPlacements { community, post })
        .await
    {
        ClientResponse::Placements { placements, .. } => placements.iter().any(|p| p.confirmed),
        other => panic!("{other:?}"),
    }
}

/// The replies of `said` that `node` holds under `post`, as their places
/// in `said`.
async fn holds(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    said: &[ObjectId],
) -> Vec<usize> {
    let thread = thread(node, community, post).await;
    (0..said.len())
        .filter(|n| thread.iter().any(|r| r.reply == said[*n]))
        .collect()
}

fn state(node: &Node, community: &CommunityId) -> SubscriptionState {
    node.community_subscriptions()
        .unwrap()
        .into_iter()
        .find(|s| s.community == *community)
        .expect("subscribed")
        .state
}

#[tokio::test(flavor = "multi_thread")]
async fn talk_past_a_nodes_room_goes_oldest_first_and_pauses_nothing() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(623);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;

    let (_, essential) = alice.community_record_bytes(&community).unwrap();

    // Ninety replies of nearly 4,000 bytes, a second apart: a node orders
    // replies by their dates, then their IDs, and two written in one
    // millisecond would go in the IDs' order and not the test's.
    let filler = "and another thing about tomatoes ".repeat(118);
    let mut said = Vec::new();
    for n in 0..30 {
        for (node, name) in [(&alice, "Alice"), (&kim, "Kim"), (&jimmy, "Jimmy")] {
            let text = format!("{n:02} from {name}: {filler}");
            assert!(text.len() > 3_900 && text.len() <= 4_000);
            said.push(reply(node, community, tomatoes, None, &text).await);
            pass(1000);
        }
    }
    hears(&alice, community, &[&kim, &jimmy]).await;
    let all: Vec<usize> = (0..90).collect();
    assert_eq!(holds(&alice, community, tomatoes, &said).await, all);
    // None of it is essential: what a node can't do without is what it
    // was before anyone spoke.
    assert_eq!(
        alice.community_record_bytes(&community).unwrap().1,
        essential
    );
    let dated: Vec<i64> = {
        let thread = thread(&alice, community, tomatoes).await;
        said.iter()
            .map(|id| thread.iter().find(|r| r.reply == *id).unwrap().published_ms)
            .collect()
    };

    // Jo's node: 200,000 bytes for its communities.
    const ROOM: u64 = 200_000;
    jo.set_community_quota(ROOM).await.unwrap();
    jo.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    let before = jo.discussion_horizon(&community).expect("a horizon");
    assert!(before < dated[0], "30 days back");
    hears(&jo, community, &[&alice, &alice]).await;
    let held = holds(&jo, community, tomatoes, &said).await;
    assert!(held.len() > 20 && held.len() < 60, "{held:?}");
    let newest: Vec<usize> = (90 - held.len()..90).collect();
    assert_eq!(held, newest, "the newest are the ones it holds");
    let (bytes, _) = jo.community_record_bytes(&community).unwrap();
    assert!(bytes <= ROOM, "{bytes}");
    assert_eq!(state(&jo, &community), SubscriptionState::Active);
    assert!(!jo.community_behind(&community).unwrap());
    assert!(placed(&jo, community, tomatoes).await);
    // The horizon is at the newest it let go, and nothing is asked again.
    assert_eq!(
        jo.discussion_horizon(&community),
        Some(dated[90 - held.len() - 1])
    );
    let again = hears(&jo, community, &[&alice]).await;
    assert_eq!((again.fetched, again.stored), (0, 0), "{again:?}");

    // Jo's own reply finds room: the oldest she holds goes for it.
    let hers = reply(&jo, community, tomatoes, None, "🍅").await;
    assert!(in_thread(&jo, community, tomatoes, hers).await);
    let (bytes, _) = jo.community_record_bytes(&community).unwrap();
    assert!(bytes <= ROOM, "{bytes}");

    // A second post is placed, seen and confirmed. On Jo's node replies
    // give way to its records.
    let beans = post(&alice, &format!("Beans are in. {filler}")).await;
    let place = ClientRequest::CommunityPlace {
        community,
        post: beans,
    };
    let asked = alice.handle(place).await;
    assert!(
        matches!(
            asked,
            ClientResponse::Placed { .. } | ClientResponse::PlacementWaits { .. }
        ),
        "{asked:?}"
    );
    pulls(&[&kim, &jimmy, &alice, &kim, &alice, &jimmy, &alice]).await;
    assert!(placed(&alice, community, beans).await);
    let before_beans = holds(&jo, community, tomatoes, &said).await;
    hears(&jo, community, &[&alice, &alice]).await;
    assert!(placed(&jo, community, beans).await);
    let after_beans = holds(&jo, community, tomatoes, &said).await;
    assert!(after_beans.len() < before_beans.len(), "{after_beans:?}");
    assert_eq!(
        after_beans,
        (90 - after_beans.len()..90).collect::<Vec<_>>(),
        "the oldest went"
    );
    assert!(in_thread(&jo, community, tomatoes, hers).await);
    let (bytes, _) = jo.community_record_bytes(&community).unwrap();
    assert!(bytes <= ROOM, "{bytes}");
    assert_eq!(state(&jo, &community), SubscriptionState::Active);
    assert!(!jo.community_behind(&community).unwrap());

    // Room is given: the horizon goes back, and the thread is whole.
    jo.set_community_quota(10 << 30).await.unwrap();
    pulls(&[&jo]).await;
    hears(&jo, community, &[&alice]).await;
    assert_eq!(holds(&jo, community, tomatoes, &said).await, all);
    // Thirty days before its first listing, which came a moment after
    // the test read it.
    let back = jo.discussion_horizon(&community).expect("a horizon");
    assert!(back < dated[0] && (back - before).abs() < 60_000, "{back}");
    assert!(in_thread(&jo, community, tomatoes, hers).await);

    for node in [alice, kim, jimmy, jo] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
