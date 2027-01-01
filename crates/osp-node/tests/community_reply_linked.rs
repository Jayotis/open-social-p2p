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
//! - **It doesn't ask that peer who wrote it:** that question names his
//!   node, and would tell whose look it was. Kim and Jimmy both said that
//!   their profile goes with what they write, and his node has neither.
//! - **Opened again it's there,** and nobody is asked.
//! - **With no room for it** he's told that it was found. It takes the place
//!   of nothing newer: what opened threads bring has its own share.
//! - **One that his peers don't have yet** comes from the node the link
//!   names, which is asked last.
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
use iroh::EndpointId;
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
    link_from(node, community, post, reply, Vec::new()).await
}

/// The same for a link that names the nodes `from`.
async fn link_from(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    reply: ObjectId,
    from: Vec<EndpointId>,
) -> Option<LinkedReply> {
    let request = ClientRequest::CommunityLinked {
        community,
        post,
        reply: Some(reply),
        from,
    };
    match node.handle(request).await {
        ClientResponse::CommunityLinked { post: true, reply } => reply,
        ClientResponse::CommunityLinked { reply: None, .. } => None,
        other => panic!("{other:?}"),
    }
}

/// Everything `node`'s community budget is charged for.
async fn counted(node: &Node) -> u64 {
    match node.handle(ClientRequest::CommunityBudget).await {
        ClientResponse::CommunityBudget(info) => info.counted_bytes,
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
    for node in [&kim, &jimmy] {
        let yes = ClientRequest::CommunityShowProfile {
            community,
            show: true,
        };
        assert!(matches!(node.handle(yes).await, ClientResponse::Ok));
    }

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
    let got_before = peer.asked("get").len();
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
    let (asked_path, asked_get) = (peer.asked("path"), peer.asked("get"));
    assert!(!asked_path.is_empty() && asked_get.len() > got_before);
    let own = jo.endpoint_ids();
    for from in asked_path.iter().chain(&asked_get[got_before..]) {
        assert!(!own.contains(from), "asked from one of the node's own");
        assert!(
            !pulls_from.contains(from),
            "asked from the endpoint its pulls use"
        );
    }
    assert_eq!(alice.community_table_rows().unwrap(), before);

    // His node has neither's profile, and doesn't ask that peer about them:
    // not in its next rounds, and not once a day has passed either. About
    // Alice, whose post came by itself, it does.
    let asks = async |jo: &Node| {
        jo.pull_communities().await.unwrap();
        let about = peer.asked_about();
        assert!(about.contains(&alice.identity()));
        [&kim, &jimmy]
            .map(|who| about.contains(&who.identity()))
            .contains(&true)
    };
    assert!(!asks(&jo).await);
    pass(25 * HOUR);
    assert!(!asks(&jo).await);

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

    // His node is full to the byte, and something new of Kim's is on it.
    let fresh = reply(&kim, community, tomatoes, None, "Fresh today").await;
    hears(&alice, community, &[&kim]).await;
    jo.pull_community_from(&community, peer.id()).await.unwrap();
    assert!(in_thread(&jo, community, tomatoes, fresh).await);
    let full = counted(&jo).await;
    jo.set_community_quota(full).await.unwrap();
    let holds = async |jo: &Node| {
        let read = reading(jo, community, tomatoes).await;
        let held = lines(jo, community, tomatoes).await.len();
        (held, read.since_ms, read.missing, counted(jo).await)
    };
    let before = holds(&jo).await;
    let found = link(&jo, community, tomatoes, line[5]).await;
    assert_eq!(found, Some(LinkedReply::NotKept));
    assert!(in_thread(&jo, community, tomatoes, fresh).await);
    assert_eq!(holds(&jo).await, before);
    jo.set_community_quota(full + 10_000_000).await.unwrap();
    assert_eq!(link(&jo, community, tomatoes, line[5]).await, here);

    // The same for what *Look for more* brings, though it's new and would
    // have come in the next round by itself.
    reply(&jimmy, community, tomatoes, None, "A late one").await;
    hears(&alice, community, &[&jimmy]).await;
    let look = ClientRequest::CommunityThreadOpen {
        community,
        post: tomatoes,
    };
    let looked = jo.handle(look).await;
    assert!(
        matches!(looked, ClientResponse::CommunityThreadOpened { replies, .. } if replies > 0),
        "{looked:?}"
    );
    assert!(!asks(&jo).await);

    // Kim's newest is on her own node only. His peer is asked first, and then
    // hers, which the link names.
    let newest = reply(&kim, community, tomatoes, None, "Just now").await;
    assert_eq!(link(&jo, community, tomatoes, newest).await, nowhere);
    let got = peer.asked("get").len();
    let kims = media(&kim).await;
    assert_eq!(
        link_from(&jo, community, tomatoes, newest, vec![kims]).await,
        here
    );
    assert_eq!(peer.asked("get").len(), got + 1);
    assert!(!asks(&jo).await, "the peer knows that somebody wanted it");
    // What she writes after it comes to everybody by itself, and then that
    // peer is asked who she is.
    reply(&kim, community, tomatoes, None, "And now").await;
    hears(&alice, community, &[&kim]).await;
    let _ = asks(&jo).await;
    assert!(asks(&jo).await);

    // Nobody answers.
    let last = reply(&kim, community, tomatoes, None, "And that's all").await;
    alice.shutdown().await.unwrap();
    drop(_router);
    assert_eq!(
        link(&jo, community, tomatoes, last).await,
        Some(LinkedReply::NotAsked)
    );
}
