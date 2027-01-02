//! A visitor reads a community without subscribing and without showing
//! who they are, and what a visitor's node reads is never served on (ADR
//! 0049, 6.4 and mark 8; Doc 36, decision 37), on the simulated network
//! with real nodes.
//!
//! Gardeners has Alice's post "Tomatoes are in" placed in it. Kim answers
//! it, Jimmy answers her, Kim writes a second reply and takes it back,
//! and Bob, who only subscribes, sends an emoji. Lee subscribes to
//! nothing. He has the community's ID and the address of a node that
//! carries it.
//!
//! - **He reads the community.** His node shows the post, by Alice, and
//!   under it the four replies: Kim's and Jimmy's as founding members',
//!   which the founding record shows; Kim's second without its text; and
//!   Bob's emoji, which stands on nothing.
//! - **What the node he read from saw:** requests for the founding
//!   record, the list of posts, one thread and the records those list,
//!   from an endpoint that isn't one of his node's own. No introduction,
//!   no request for referrals. Alice's node keeps nothing of it.
//! - **What his node kept of it:** nothing in the community store, not a
//!   row, and no subscription. An endpoint that asks his node for the
//!   community's records gets none: it isn't served on.
//! - **A node that lies.** Mallory's node adds replies to the thread it
//!   lists. One claims founding standing for Mallory, one carries text
//!   with no basis, and one comes with other words than it committed to:
//!   his node keeps none of the three. One names vouchers his node can't
//!   read: it's shown with its standing not checked, which is the stated
//!   limit of a visit. Her emoji is shown, as anyone's is.
//! - **Alice withdraws the placement.** His node reads the signed
//!   withdrawal and shows the post no more. Kim's node hasn't heard, and
//!   still lists the placement: read from there, it isn't put back.
//! - **A subscriber doesn't visit.** Kim's node refuses: the community's
//!   threads are on it. Somebody whose node is still looking for the founding
//!   record does.
//! - **Somebody he blocked** has a line in place of their words, on a visit
//!   as elsewhere.
//! - **The list of what he looked at** has Gardeners, by its name, with the
//!   node it's read from, what it takes and when it goes, until he has it
//!   forgotten.
//!
//! This file moves no clock.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{Liar, Lie, media, now, sign, start};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr, endpoint::presets};
use osp_node::{
    Node,
    simnet::{self, Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, ObjectId, SecretKey,
    community::{COMMUNITY_ALPN, CommunityRequest, CommunityResponse, Scope, thread_id},
    framing::{read_frame, write_frame},
    reply::{Reply, ReplyText},
    rpc::{
        BlockTarget, ClientRequest, ClientResponse, NotShown, SubscriptionState, VisitInfo,
        VisitedBasis, VisitedReply, VisitedThread,
    },
    standing::IssuerBasis,
};
use replies::*;

async fn visit(node: &Node, community: CommunityId, from: EndpointId) -> Vec<VisitedThread> {
    match node
        .handle(ClientRequest::CommunityVisit { community, from })
        .await
    {
        ClientResponse::CommunityVisited {
            name,
            threads,
            more,
            full,
        } => {
            assert_eq!(name.as_deref(), Some("Gardeners"));
            assert!(!more && !full);
            threads
        }
        other => panic!("{other:?}"),
    }
}

async fn visit_thread(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    from: EndpointId,
) -> Vec<VisitedReply> {
    let req = ClientRequest::CommunityVisitThread {
        community,
        post,
        from,
    };
    match node.handle(req).await {
        ClientResponse::CommunityVisitedThread {
            replies,
            more,
            full,
        } => {
            assert!(!more && !full);
            replies
        }
        other => panic!("{other:?}"),
    }
}

/// What `node` holds of communities it only looked at.
async fn visits(node: &Node) -> Vec<VisitInfo> {
    match node.handle(ClientRequest::CommunityVisits).await {
        ClientResponse::CommunityVisits { visits } => visits,
        other => panic!("{other:?}"),
    }
}

/// One request from an endpoint of the test's to the node at `to`.
async fn ask(net: &SimNet, to: EndpointId, request: &CommunityRequest) -> CommunityResponse {
    let key = SecretKey::generate();
    let from = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .add_custom_transport(net.link(Link::default()).transport(key.public()))
        .secret_key(key)
        .bind()
        .await
        .unwrap();
    let addr = EndpointAddr::from_parts(to, [TransportAddr::Custom(simnet::addr(to))]);
    let conn = from.connect(addr, COMMUNITY_ALPN).await.unwrap();
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    write_frame(&mut send, request).await.unwrap();
    send.finish().unwrap();
    let answer = read_frame(&mut recv).await.unwrap();
    conn.close(0u32.into(), b"done");
    answer
}

#[tokio::test(flavor = "multi_thread")]
async fn a_visitor_reads_without_an_identity_and_serves_nothing_on() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(641);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let lee = start(dir.path(), &net, "Lee").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;

    let lovely = reply(&kim, community, tomatoes, None, "Lovely. How many plants?").await;
    hears(&jimmy, community, &[&kim]).await;
    let six = reply(&jimmy, community, tomatoes, Some(lovely), "Six, I think").await;
    let regret = reply(&kim, community, tomatoes, None, "Mine all died, honestly").await;
    unsay(&kim, community, regret).await;
    bob.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    hears(&bob, community, &[&alice, &alice]).await;
    let emoji = reply(&bob, community, tomatoes, None, "🍅").await;
    hears(&alice, community, &[&kim, &jimmy, &bob, &bob]).await;
    assert_eq!(lines(&alice, community, tomatoes).await.len(), 4);

    // Lee reads the community from Alice's node, behind an endpoint that
    // notes what it's asked and by whom.
    let (_router, peer) = Liar::spawn(&net, media(&alice).await, Lie::Watches).await;
    let lees_before = lee.community_table_rows().unwrap();
    let alices_before = alice.community_table_rows().unwrap();
    let threads = visit(&lee, community, peer.id()).await;
    assert_eq!(threads.len(), 1, "{threads:?}");
    assert_eq!(
        (
            threads[0].post,
            threads[0].author,
            threads[0].content.as_str()
        ),
        (tomatoes, alice.identity(), "Tomatoes are in")
    );
    let read = visit_thread(&lee, community, tomatoes, peer.id()).await;
    let shown = |r: &VisitedReply| (r.reply, r.parent, r.author, r.basis, r.text.clone());
    let mut expected = vec![
        (
            lovely,
            None,
            kim.identity(),
            VisitedBasis::Founding,
            Some("Lovely. How many plants?".to_string()),
        ),
        (
            six,
            Some(lovely),
            jimmy.identity(),
            VisitedBasis::Founding,
            Some("Six, I think".to_string()),
        ),
        (regret, None, kim.identity(), VisitedBasis::Founding, None),
        (
            emoji,
            None,
            bob.identity(),
            VisitedBasis::None,
            Some("🍅".to_string()),
        ),
    ];
    expected.sort_by_key(|e| read.iter().position(|r| r.reply == e.0));
    assert_eq!(read.iter().map(shown).collect::<Vec<_>>(), expected);

    // What the node he read from saw, and what it kept.
    assert_eq!(peer.kinds_asked(), ["get", "ids", "thread"]);
    let own = lee.endpoint_ids();
    for from in peer.askers() {
        assert!(!own.contains(&from), "asked from one of the node's own");
    }
    assert_eq!(alice.community_table_rows().unwrap(), alices_before);

    // He blocks Jimmy: his reply is there without its words, and whoever
    // else answers him would still stand under it. And then Alice.
    let block = async |actor, on: bool| {
        let target = BlockTarget::Account { actor };
        let req = match on {
            true => ClientRequest::Block { target },
            false => ClientRequest::Unblock { target },
        };
        let done = lee.handle(req).await;
        assert!(!matches!(done, ClientResponse::Error { .. }), "{done:?}");
    };
    block(jimmy.identity(), true).await;
    let read_now = visit_thread(&lee, community, tomatoes, peer.id()).await;
    for r in &read_now {
        let gone = match r.reply {
            id if id == six => Some(NotShown::Blocked),
            id if id == regret => Some(NotShown::Deleted),
            _ => None,
        };
        assert_eq!((r.not_shown, r.text.is_none()), (gone, gone.is_some()));
    }
    block(alice.identity(), true).await;
    let there = visit(&lee, community, peer.id()).await;
    assert_eq!(there[0].not_shown, Some(NotShown::Blocked));
    assert_eq!(there[0].content, "");
    for actor in [jimmy.identity(), alice.identity()] {
        block(actor, false).await;
    }

    // What he looked at.
    let began = now();
    let looked = visits(&lee).await;
    assert_eq!(looked.len(), 1, "{looked:?}");
    let VisitInfo {
        name,
        from,
        bytes,
        until_ms,
        ..
    } = &looked[0];
    assert_eq!((name.as_deref(), *from), (Some("Gardeners"), peer.id()));
    assert!(*bytes > 0);
    let day = 24 * 60 * 60 * 1000;
    assert!(*until_ms <= began + day && *until_ms > began + day - 60_000);

    // What his node kept: nothing in the community store, and nothing
    // to serve on.
    assert_eq!(lee.community_table_rows().unwrap(), lees_before);
    match lee.handle(ClientRequest::CommunitySubscriptions).await {
        ClientResponse::Subscriptions { subscriptions, .. } => assert!(subscriptions.is_empty()),
        other => panic!("{other:?}"),
    }
    let lees = media(&lee).await;
    let listed = ask(
        &net,
        lees,
        &CommunityRequest::Ids {
            community,
            scope: Scope::Content,
            after: 0,
            epoch: String::new(),
            since_ms: None,
        },
    )
    .await;
    assert!(
        matches!(&listed, CommunityResponse::Ids { records, .. } if records.is_empty()),
        "{listed:?}"
    );
    let got = ask(
        &net,
        lees,
        &CommunityRequest::Get {
            community,
            ids: vec![community.founding(), lovely],
        },
    )
    .await;
    assert!(
        matches!(&got, CommunityResponse::Records { records, .. } if records.is_empty()),
        "{got:?}"
    );

    // Mallory's node lists the thread with replies of her own in it.
    let (_router2, liar) = Liar::spawn(&net, media(&alice).await, Lie::Watches).await;
    let mallory = SecretKey::generate();
    let thread = thread_id(&community, &tomatoes);
    let said = |basis: Option<IssuerBasis>, commits_to: &str, sends: &str| {
        let committed = ReplyText::new([7; osp_proto::reply::SALT_BYTES], commits_to);
        let body = CommunityBody::Reply(Reply {
            thread,
            parent: None,
            declaration: ObjectId::from_bytes([8; 32]),
            basis,
            text: committed.hash().unwrap(),
            profile: false,
        });
        let sent = ReplyText::new([7; osp_proto::reply::SALT_BYTES], sends);
        (sign(&mallory, Some(community), body, now()), sent)
    };
    let vouchers = || {
        Some(IssuerBasis::Vouchers {
            vouchers: vec![ObjectId::from_bytes([9; 32])],
        })
    };
    let founding = said(
        Some(IssuerBasis::Founding),
        "I founded this",
        "I founded this",
    );
    let bare = said(None, "Buy my seeds", "Buy my seeds");
    let swapped = said(vouchers(), "Nice tomatoes", "Alice's tomatoes are poison");
    let unchecked = said(vouchers(), "Buy my seeds!", "Buy my seeds!");
    let sprout = said(None, "🌱", "🌱");
    for (obj, text) in [&founding, &bare, &swapped, &unchecked, &sprout] {
        liar.adds(obj.clone(), text.clone());
    }
    // Lee reads the community from her node, then the thread: a thread is
    // read from the node the community was read from.
    refused(
        &lee,
        ClientRequest::CommunityVisitThread {
            community,
            post: tomatoes,
            from: liar.id(),
        },
        "from another node",
    )
    .await;
    assert_eq!(visit(&lee, community, liar.id()).await.len(), 1);
    let read = visit_thread(&lee, community, tomatoes, liar.id()).await;
    let has = |id: ObjectId| read.iter().find(|r| r.reply == id).map(|r| r.basis);
    assert_eq!(
        has(founding.0.id()),
        None,
        "a false claim of founding standing"
    );
    assert_eq!(has(bare.0.id()), None, "text that stands on nothing");
    assert_eq!(has(swapped.0.id()), None, "other words than it commits to");
    assert_eq!(has(unchecked.0.id()), Some(VisitedBasis::Unchecked));
    assert_eq!(has(sprout.0.id()), Some(VisitedBasis::None));
    assert_eq!(read.len(), 6, "{read:?}");
    assert_eq!(lee.community_table_rows().unwrap(), lees_before);

    // Alice withdraws the placement. Lee's node reads the withdrawal and
    // shows the post no more, even from Kim's node, which hasn't heard.
    ok(
        &alice,
        ClientRequest::CommunityWithdraw {
            community,
            post: tomatoes,
        },
    )
    .await;
    assert!(visit(&lee, community, peer.id()).await.is_empty());
    assert!(visit(&lee, community, media(&kim).await).await.is_empty());
    assert_eq!(lee.community_table_rows().unwrap(), lees_before);

    // A subscriber reads from her own node.
    refused(
        &kim,
        ClientRequest::CommunityVisit {
            community,
            from: media(&alice).await,
        },
        "subscribes to that community",
    )
    .await;

    // Forgotten: nothing left to open a thread in.
    ok(&lee, ClientRequest::CommunityVisitForget { community }).await;
    assert!(visits(&lee).await.is_empty());
    refused(
        &lee,
        ClientRequest::CommunityVisitThread {
            community,
            post: tomatoes,
            from: peer.id(),
        },
        "read the community's threads first",
    )
    .await;

    // His node begins to subscribe through one that isn't there. While it
    // looks for the founding record he can look as before.
    let gone = SecretKey::generate().public();
    let req = ClientRequest::CommunitySubscribe {
        community,
        contact: Some(gone),
        contacts: Vec::new(),
    };
    let ClientResponse::Subscription(sub) = lee.handle(req).await else {
        panic!("not begun");
    };
    assert_eq!(sub.state, SubscriptionState::Checking);
    assert!(visit(&lee, community, peer.id()).await.is_empty());
}
