//! What the tests of replies share (ADR 0049, 6.2): real nodes on the
//! simulated network, each with its owner, and a community with one
//! thread open in it.
//!
//! Alice's node is a founder of Gardeners. Alice, Kim and Jimmy are its
//! founding members, so recognized members from the start. Alice writes
//! "Tomatoes are in" and places it, and Kim's and Jimmy's nodes see the
//! placement in its first day, so the thread is shown on all three
//! (`community_placements.rs` tells that part). Anyone else who
//! subscribes is a newcomer: a declaration and nothing more.
//!
//! Everything an owner does goes through the requests the app sends.

#![allow(dead_code)]

use osp_node::{
    Node,
    community::{Pulled, Received},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, PublicKey, SecretKey,
    SignedObject,
    community::FixtureFounding,
    rpc::{ClientRequest, ClientResponse, ThreadReply},
};

use super::discussion::media;

/// Gardeners, founded now by a key of its own, with `founders` and these
/// founding members, written on `node`, which subscribes to it.
pub async fn found(node: &Node, founders: Vec<PublicKey>, members: Vec<PublicKey>) -> CommunityId {
    found_named(node, "Gardeners", founders, members).await
}

/// The same, under the name given: a second community is another
/// founding record, signed by another key.
pub async fn found_named(
    node: &Node,
    name: &str,
    founders: Vec<PublicKey>,
    members: Vec<PublicKey>,
) -> CommunityId {
    let key = SecretKey::generate();
    let published = osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64);
    let founded = SignedObject::sign(
        &key,
        &Payload::Community(CommunityRecord {
            actor: key.public(),
            published,
            community: None,
            body: CommunityBody::FixtureFounding(FixtureFounding {
                name: name.into(),
                members,
                rules: String::new(),
                founders,
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
        }),
    )
    .unwrap();
    assert!(matches!(
        node.receive_community(&founded, None).unwrap(),
        Received::Stored { .. }
    ));
    let id = CommunityId::of_founding(founded.id());
    node.subscribe_community(&id, None).await.unwrap();
    id
}

pub async fn ok(node: &Node, req: ClientRequest) {
    let resp = node.handle(req).await;
    assert!(matches!(resp, ClientResponse::Ok), "{resp:?}");
}

pub async fn refused(node: &Node, req: ClientRequest, why: &str) {
    match node.handle(req).await {
        ClientResponse::Error { message } => assert!(message.contains(why), "{message}"),
        other => panic!("expected an error with {why:?}, got {other:?}"),
    }
}

/// One round of pulls on each node in turn.
pub async fn pulls(nodes: &[&Node]) {
    for node in nodes {
        node.pull_communities().await.unwrap();
    }
}

/// `node` pulls `community` from each of `from`'s nodes, once, in turn. A
/// round's pulls go to peers drawn at random, so a test says who hears
/// from whom.
pub async fn hears(node: &Node, community: CommunityId, from: &[&Node]) -> Pulled {
    let mut all = Pulled::default();
    for peer in from {
        let pulled = node
            .pull_community_from(&community, media(peer).await)
            .await
            .unwrap();
        all.listed += pulled.listed;
        all.fetched += pulled.fetched;
        all.stored += pulled.stored;
        all.passed_by += pulled.passed_by;
        all.false_hints += pulled.false_hints;
        all.tombstones += pulled.tombstones;
    }
    all
}

/// `node`'s rounds may pull `community` from `from`'s node as well, from
/// now on.
pub async fn knows(node: &Node, community: CommunityId, from: &Node) {
    let endpoint = media(from).await;
    ok(
        node,
        ClientRequest::CommunityContact {
            community,
            endpoint,
        },
    )
    .await;
}

/// The post `text`, written by the node's owner.
pub async fn post(node: &Node, text: &str) -> ObjectId {
    let req = ClientRequest::Post {
        content: text.into(),
        attachments: vec![],
        uploads: vec![],
        upload: None,
    };
    match node.handle(req).await {
        ClientResponse::Posted { id } => id,
        other => panic!("{other:?}"),
    }
}

/// Gardeners with Alice's post placed in it and the placement confirmed
/// on Alice's, Kim's and Jimmy's nodes. Gives the community and the post.
pub async fn open_thread(alice: &Node, kim: &Node, jimmy: &Node) -> (CommunityId, ObjectId) {
    open_thread_with(alice, kim, jimmy, &[]).await
}

/// The same, with `others` founding members too: people whose keys the
/// test holds, to sign for them.
pub async fn open_thread_with(
    alice: &Node,
    kim: &Node,
    jimmy: &Node,
    others: &[PublicKey],
) -> (CommunityId, ObjectId) {
    open_thread_by(alice, kim, jimmy, &[], others).await
}

/// The same, with some of the `others` founders beside Alice.
pub async fn open_thread_by(
    alice: &Node,
    kim: &Node,
    jimmy: &Node,
    founders: &[PublicKey],
    others: &[PublicKey],
) -> (CommunityId, ObjectId) {
    let (a, k, j) = (alice.identity(), kim.identity(), jimmy.identity());
    let members = [a, k, j].into_iter().chain(others.iter().copied());
    let founders = [a].into_iter().chain(founders.iter().copied());
    let community = found(alice, founders.collect(), members.collect()).await;
    let tomatoes = post(alice, "Tomatoes are in").await;
    let place = ClientRequest::CommunityPlace {
        community,
        post: tomatoes,
    };
    let waits = alice.handle(place).await;
    assert!(
        matches!(waits, ClientResponse::PlacementWaits { .. }),
        "{waits:?}"
    );
    let alices = media(alice).await;
    for node in [kim, jimmy] {
        node.subscribe_community(&community, Some(alices))
            .await
            .unwrap();
        knows(alice, community, node).await;
    }
    // Kim's and Jimmy's nodes read Alice's lists; hers signs the placement
    // in its next round; each of theirs signs for it; and the receipts go
    // round.
    pulls(&[kim, jimmy, alice, kim, alice, jimmy, alice, kim]).await;
    for node in [alice, kim, jimmy] {
        match node
            .handle(ClientRequest::CommunityPlacements {
                community,
                post: tomatoes,
            })
            .await
        {
            ClientResponse::Placements { placements, .. } => {
                assert!(
                    placements.len() == 1 && placements[0].confirmed,
                    "{placements:?}"
                )
            }
            other => panic!("{other:?}"),
        }
    }
    (community, tomatoes)
}

/// The owner answers `post`, or the reply `under`, with `text`.
pub async fn reply(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    under: Option<ObjectId>,
    text: &str,
) -> ObjectId {
    match node.handle(say(community, post, under, text)).await {
        ClientResponse::Replied { reply } => reply,
        other => panic!("{text:?}: {other:?}"),
    }
}

/// The request `reply` sends.
pub fn say(
    community: CommunityId,
    post: ObjectId,
    under: Option<ObjectId>,
    text: &str,
) -> ClientRequest {
    ClientRequest::CommunityReply {
        community,
        post,
        parent: under,
        text: text.into(),
        named: false,
        salt: None,
    }
}

/// The owner takes their reply back.
pub async fn unsay(node: &Node, community: CommunityId, reply: ObjectId) {
    ok(
        node,
        ClientRequest::CommunityReplyDelete { community, reply },
    )
    .await;
}

/// The thread under `post` as `node` holds it, oldest first.
pub async fn thread(node: &Node, community: CommunityId, post: ObjectId) -> Vec<ThreadReply> {
    match node
        .handle(ClientRequest::CommunityThread { community, post })
        .await
    {
        ClientResponse::CommunityThread { replies, .. } => replies,
        other => panic!("{other:?}"),
    }
}

/// What `node` says it keeps of the thread under `post` (ADR 0049, 6.0h).
pub async fn reading(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
) -> osp_proto::rpc::ThreadReading {
    match node
        .handle(ClientRequest::CommunityThread { community, post })
        .await
    {
        ClientResponse::CommunityThread { reading, .. } => reading,
        other => panic!("{other:?}"),
    }
}

/// The owner opens the thread under `post`, or reads on in it: the records
/// the page brought and those it named that weren't kept, and what the
/// node says of the thread after it.
pub async fn open(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
) -> (u32, u32, osp_proto::rpc::ThreadReading) {
    match node
        .handle(ClientRequest::CommunityThreadOpen { community, post })
        .await
    {
        ClientResponse::CommunityThreadOpened {
            stored,
            not_kept,
            reading,
            ..
        } => (stored, not_kept, reading),
        other => panic!("{other:?}"),
    }
}

/// What looking for more brought, as the owner is told it.
#[derive(Debug)]
pub struct Looked {
    /// Replies the node took in.
    pub replies: u32,
    /// Those of them it had let go for room and holds again.
    pub recovered: u32,
    /// Records the page named that weren't kept.
    pub not_kept: u32,
    /// What the node says of the thread afterwards.
    pub reading: osp_proto::rpc::ThreadReading,
}

/// As `open`, with everything the owner is told.
pub async fn look(node: &Node, community: CommunityId, post: ObjectId) -> Looked {
    match node
        .handle(ClientRequest::CommunityThreadOpen { community, post })
        .await
    {
        ClientResponse::CommunityThreadOpened {
            not_kept,
            replies,
            recovered,
            reading,
            ..
        } => Looked {
            replies,
            recovered,
            not_kept,
            reading,
        },
        other => panic!("{other:?}"),
    }
}

/// One reply of a thread, to compare: its ID, what it's under, how its
/// author stood, and its text.
pub type Line = (ObjectId, Option<ObjectId>, String, Option<String>);

/// `thread`, as lines.
pub async fn lines(node: &Node, community: CommunityId, post: ObjectId) -> Vec<Line> {
    thread(node, community, post)
        .await
        .into_iter()
        .map(|r| (r.reply, r.parent, r.standing, r.text))
        .collect()
}

/// The text `node` shows for `reply` in the thread under `post`: none if
/// it holds the reply without text; panics if it doesn't hold the reply.
pub async fn text_of(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    reply: ObjectId,
) -> Option<String> {
    thread(node, community, post)
        .await
        .into_iter()
        .find(|r| r.reply == reply)
        .unwrap_or_else(|| panic!("the thread has no reply {reply}"))
        .text
}

/// Whether `node` holds `reply` in the thread under `post`.
pub async fn in_thread(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    reply: ObjectId,
) -> bool {
    thread(node, community, post)
        .await
        .iter()
        .any(|r| r.reply == reply)
}
