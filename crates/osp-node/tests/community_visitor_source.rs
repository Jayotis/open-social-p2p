//! A visitor is shown a community as the node he reads from holds it, and
//! never what another node gave him as if this one held it (ADR 0049,
//! 6.4, corrected on review), on the simulated network with real nodes.
//!
//! Gardeners has Alice's post "Tomatoes are in" placed in it. Kim answers
//! it, then writes a second reply and takes it back. Jimmy's node heard
//! the second reply and not that it was taken back. Lee subscribes to
//! nothing.
//!
//! - **He reads from Mallory's node,** which lists the thread with a
//!   reply of her own in it, one that names vouchers his node can't read.
//!   It's shown, with its standing not checked: the stated limit of a
//!   visit.
//! - **He reads a thread only from the node he read the community from.**
//!   Asked to read the thread from Alice's node while his view is
//!   Mallory's, his node refuses.
//! - **He reads from Alice's node,** which never took Mallory's reply.
//!   Her reply isn't shown: it was Mallory's node's alone.
//! - **He reads from Jimmy's node,** which still holds Kim's second reply
//!   with its text. His node checked Kim's signed delete when it read
//!   from Alice's: the reply is shown without its text.
//! - **Back at Mallory's node,** her reply is read again and shown: it's
//!   her node's view.
//!
//! This file moves no clock.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{Liar, Lie, media, now, sign, start};
use iroh::EndpointId;
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityBody, CommunityId, ObjectId, SecretKey,
    community::thread_id,
    reply::{Reply, ReplyText},
    rpc::{ClientRequest, ClientResponse, VisitedBasis, VisitedReply, VisitedThread},
    standing::IssuerBasis,
};
use replies::*;

async fn visit(node: &Node, community: CommunityId, from: EndpointId) -> Vec<VisitedThread> {
    match node
        .handle(ClientRequest::CommunityVisit { community, from })
        .await
    {
        ClientResponse::CommunityVisited { threads, more, .. } => {
            assert!(!more);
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
        ClientResponse::CommunityVisitedThread { replies, more, .. } => {
            assert!(!more);
            replies
        }
        other => panic!("{other:?}"),
    }
}

/// The replies shown, as (ID, text), in the order of their IDs.
fn shown(read: &[VisitedReply]) -> Vec<(ObjectId, Option<&str>)> {
    let mut shown: Vec<_> = read.iter().map(|r| (r.reply, r.text.as_deref())).collect();
    shown.sort();
    shown
}

#[tokio::test(flavor = "multi_thread")]
async fn a_visitor_is_shown_one_nodes_view_and_what_was_taken_back_stays_out() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(642);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let lee = start(dir.path(), &net, "Lee").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;

    // Kim's two replies reach Jimmy's node. That she took the second back
    // reaches Alice's only.
    let lovely = reply(&kim, community, tomatoes, None, "Lovely. How many plants?").await;
    let regret = reply(&kim, community, tomatoes, None, "Mine all died, honestly").await;
    hears(&jimmy, community, &[&kim]).await;
    unsay(&kim, community, regret).await;
    hears(&alice, community, &[&kim, &kim]).await;
    assert_eq!(
        text_of(&jimmy, community, tomatoes, regret)
            .await
            .as_deref(),
        Some("Mine all died, honestly"),
        "Jimmy's node hasn't heard"
    );
    assert_eq!(text_of(&alice, community, tomatoes, regret).await, None);

    // Mallory's node: Alice's, with a reply of Mallory's own listed in
    // the thread. It names vouchers, which a visitor's node can't read.
    let alices = media(&alice).await;
    let (_router, mallorys) = Liar::spawn(&net, alices, Lie::Watches).await;
    let mallory = SecretKey::generate();
    let seeds = ReplyText::new([7; osp_proto::reply::SALT_BYTES], "Buy my seeds!");
    let unchecked = sign(
        &mallory,
        Some(community),
        CommunityBody::Reply(Reply {
            thread: thread_id(&community, &tomatoes),
            parent: None,
            declaration: ObjectId::from_bytes([8; 32]),
            basis: Some(IssuerBasis::Vouchers {
                vouchers: vec![ObjectId::from_bytes([9; 32])],
                profile: false,
            }),
            text: seeds.hash().unwrap(),
        }),
        now(),
    );
    mallorys.adds(unchecked.clone(), seeds);
    let hers = unchecked.id();

    // Read from Mallory's node: her reply is shown, standing not checked.
    assert_eq!(visit(&lee, community, mallorys.id()).await.len(), 1);
    let read = visit_thread(&lee, community, tomatoes, mallorys.id()).await;
    let mut with_hers = vec![
        (lovely, Some("Lovely. How many plants?")),
        (regret, None),
        (hers, Some("Buy my seeds!")),
    ];
    with_hers.sort();
    assert_eq!(shown(&read), with_hers);
    assert_eq!(
        read.iter().find(|r| r.reply == hers).map(|r| r.basis),
        Some(VisitedBasis::Unchecked)
    );

    // A thread is read from the node the community was read from.
    refused(
        &lee,
        ClientRequest::CommunityVisitThread {
            community,
            post: tomatoes,
            from: alices,
        },
        "from another node",
    )
    .await;

    // Read from Alice's node, which never took it: it isn't shown.
    assert_eq!(visit(&lee, community, alices).await.len(), 1);
    let read = visit_thread(&lee, community, tomatoes, alices).await;
    let mut without = vec![(lovely, Some("Lovely. How many plants?")), (regret, None)];
    without.sort();
    assert_eq!(
        shown(&read),
        without,
        "a reply only Mallory's node gave is shown as Alice's node's"
    );

    // Read from Jimmy's node, which holds Kim's second reply with its
    // text: what Lee's node saw taken back stays out.
    let jimmys = media(&jimmy).await;
    assert_eq!(visit(&lee, community, jimmys).await.len(), 1);
    let read = visit_thread(&lee, community, tomatoes, jimmys).await;
    assert_eq!(shown(&read), without);

    // Back at Mallory's node: her view again.
    assert_eq!(visit(&lee, community, mallorys.id()).await.len(), 1);
    let read = visit_thread(&lee, community, tomatoes, mallorys.id()).await;
    assert_eq!(shown(&read), with_hers);
}
