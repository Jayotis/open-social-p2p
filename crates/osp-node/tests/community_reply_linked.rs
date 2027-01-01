//! A link to a reply the node doesn't hold (Doc 46, R6), on the simulated
//! network with real nodes.
//!
//! Kim and Jimmy talk under Alice's post, each under the other's reply.
//! Jo subscribes two hours later, and his node keeps replies since then:
//! it holds none of it. Somebody sends him a link to the fourth.
//!
//! - **His node asks for that reply and what it answers,** and holds those
//!   four then, and nothing else of the thread.
//! - **It asks from the viewing endpoint for what he opens,** and not from
//!   one of his node's own or the one its pulls use. The peer keeps nothing
//!   of it.
//! - **Opened again it's there,** and nobody is asked.
//! - **A reply nobody has, or of another thread, isn't here,** and he's told
//!   so rather than that something failed.
//! - **With nobody to answer** he's told that.
//! - **A post that isn't there** is said too.
//!
//! The clock is moved here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{HOUR, Liar, Lie, media, now, pass, start};
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    ObjectId,
    community::CommunityId,
    rpc::{ClientRequest, ClientResponse, LinkedReply},
};
use replies::*;

/// What `node` says to a link to `reply` under `post`: nothing if it has no
/// such post there.
async fn link(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    reply: ObjectId,
) -> Option<LinkedReply> {
    let request = ClientRequest::CommunityLinked {
        community,
        post,
        reply: Some(reply),
    };
    match node.handle(request).await {
        ClientResponse::CommunityLinked { post: true, reply } => reply,
        ClientResponse::CommunityLinked { reply: None, .. } => None,
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_linked_reply_comes_with_what_it_answers_and_nothing_else() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(646);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;

    // Six in a line, and four beside them.
    let mut line: Vec<ObjectId> = Vec::new();
    for n in 0..6 {
        let (who, other) = match n % 2 {
            0 => (&kim, &jimmy),
            _ => (&jimmy, &kim),
        };
        let text = format!("And so on, {n}");
        line.push(reply(who, community, tomatoes, line.last().copied(), &text).await);
        hears(other, community, &[who]).await;
    }
    for n in 0..4 {
        reply(&kim, community, tomatoes, None, &format!("Beside {n}")).await;
    }
    hears(&alice, community, &[&kim, &jimmy]).await;
    assert_eq!(lines(&alice, community, tomatoes).await.len(), 10);

    // Jo's node keeps replies since a moment after all of them.
    pass(HOUR);
    let since = now();
    pass(HOUR);
    let (_router, peer) = Liar::spawn(&net, media(&alice).await, Lie::Watches).await;
    jo.subscribe_community(&community, Some(peer.id()))
        .await
        .unwrap();
    jo.keep_discussion_since(&community, since).unwrap();
    for _ in 0..2 {
        jo.pull_community_from(&community, peer.id()).await.unwrap();
    }
    assert!(lines(&jo, community, tomatoes).await.is_empty());

    // The link: that reply, and the three above it.
    let pulls_from = peer.asked("ids");
    let before = alice.community_table_rows().unwrap();
    assert!(peer.asked("path").is_empty());
    let here = Some(LinkedReply::Here);
    assert_eq!(link(&jo, community, tomatoes, line[3]).await, here);
    let held: Vec<ObjectId> = lines(&jo, community, tomatoes)
        .await
        .iter()
        .map(|l| l.0)
        .collect();
    assert_eq!(held.len(), 4, "{held:?}");
    for id in &line[..4] {
        assert!(held.contains(id));
    }
    let asked_from = peer.asked("path");
    assert!(!asked_from.is_empty());
    let own = jo.endpoint_ids();
    for from in &asked_from {
        assert!(!own.contains(from), "asked from one of the node's own");
        assert!(
            !pulls_from.contains(from),
            "asked from the endpoint its pulls use"
        );
    }
    assert_eq!(alice.community_table_rows().unwrap(), before);

    // Again: it's there.
    let asked = (peer.asked("path").len(), peer.asked("get").len());
    assert_eq!(link(&jo, community, tomatoes, line[3]).await, here);
    assert_eq!(
        (peer.asked("path").len(), peer.asked("get").len()),
        asked,
        "nobody was asked"
    );

    // One nobody has, and one of another thread.
    let nowhere = Some(LinkedReply::Nowhere);
    let nobodys = ObjectId::from_bytes([9; 32]);
    assert_eq!(link(&jo, community, tomatoes, nobodys).await, nowhere);
    let beans = post(&alice, "Beans").await;
    hears(&kim, community, &[&alice]).await;
    let request = ClientRequest::CommunityPlace {
        community,
        post: beans,
    };
    let placed = alice.handle(request).await;
    assert!(
        matches!(placed, ClientResponse::Placed { .. }),
        "{placed:?}"
    );
    assert_eq!(link(&jo, community, beans, line[3]).await, None, "not yet");
    jo.pull_community_from(&community, peer.id()).await.unwrap();
    assert_eq!(link(&jo, community, beans, line[3]).await, nowhere);

    // Nobody answers.
    alice.shutdown().await.unwrap();
    drop(_router);
    assert_eq!(
        link(&jo, community, tomatoes, line[5]).await,
        Some(LinkedReply::NotAsked)
    );
}
