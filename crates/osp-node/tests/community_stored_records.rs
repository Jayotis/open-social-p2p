//! What the harness is told of the records a world's nodes store (ADR
//! 0049, stage 6.5; `StoredRecords`), on the simulated network with real
//! nodes.
//!
//! A placement keeps four receipts, one a witness, the lowest IDs. So a
//! receipt can come, count, and give its place to another within the
//! hour, and by the day's end no node has it. The harness reads what the
//! nodes hold at a day's end, and a day's work credited for that receipt
//! had nothing behind it that the harness could name.
//!
//! Alice's, Kim's and Jimmy's nodes are given the same `StoredRecords`.
//! Alice's post is placed in Gardeners, with Kim's and Jimmy's receipts
//! (`support/replies.rs`). Five more founding members, whose keys the
//! test holds, sign receipts for it, and Kim's node is given them with
//! the highest ID first: each is stored, and three of the seven are let
//! go for a lower one.
//!
//! - All five are handed over, those Kim's node let go among them, and
//!   each once, though Alice's node stores some of them as well.
//! - A receipt that is refused is never handed over. One that waits for
//!   its placement is handed over once it is stored, and not before.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use std::{collections::BTreeSet, path::Path, sync::Arc};

use discussion::{now, sign, write};
use osp_node::{
    Config, Node, SimSettings, StoredRecords,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, ObjectId, PublicKey, SecretKey, SignedObject,
    placement::{MAX_RECEIPTS, Receipt},
    rpc::{ClientRequest, ClientResponse, PlacementInfo},
    standing::IssuerBasis,
};
use replies::{hears, open_thread_with, post};

/// A node on the simulated network that hands over what it stores.
async fn start(root: &Path, net: &SimNet, name: &str, stored: &Arc<StoredRecords>) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        stored_records: Some(stored.clone()),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

/// `by`'s receipt for `placement`, on founding standing, dated now.
fn receipt(by: &SecretKey, community: CommunityId, placement: ObjectId) -> SignedObject {
    let body = CommunityBody::Receipt(Receipt {
        placement,
        member_basis: IssuerBasis::Founding,
    });
    sign(by, Some(community), body, now())
}

/// The one placement of `post` that `node` holds.
async fn placed(node: &Node, community: CommunityId, post: ObjectId) -> PlacementInfo {
    match node
        .handle(ClientRequest::CommunityPlacements { community, post })
        .await
    {
        ClientResponse::Placements { placements, .. } => {
            assert_eq!(placements.len(), 1, "{placements:?}");
            placements.into_iter().next().unwrap()
        }
        other => panic!("{other:?}"),
    }
}

/// The IDs handed over since the last look, in order.
fn taken(stored: &StoredRecords) -> Vec<ObjectId> {
    stored.take().iter().map(SignedObject::id).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_record_stored_is_handed_over_once_those_let_go_included() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(656);
    let stored = Arc::new(StoredRecords::default());
    let alice = start(dir.path(), &net, "Alice", &stored).await;
    let kim = start(dir.path(), &net, "Kim", &stored).await;
    let jimmy = start(dir.path(), &net, "Jimmy", &stored).await;
    let witnesses: Vec<SecretKey> = (0..5).map(|_| SecretKey::generate()).collect();
    let others: Vec<PublicKey> = witnesses.iter().map(SecretKey::public).collect();
    let (community, tomatoes) = open_thread_with(&alice, &kim, &jimmy, &others).await;

    // What the three nodes hold was handed over, each record once: the
    // founding record is on all three.
    let first = taken(&stored);
    let once: BTreeSet<ObjectId> = first.iter().copied().collect();
    assert_eq!(once.len(), first.len(), "{first:?}");
    for node in [&alice, &kim, &jimmy] {
        let held = node.community_live(&community).unwrap();
        assert!(held.len() >= 4, "the founding, the placement, two receipts");
        for id in held {
            assert!(once.contains(&id), "{id} was stored and not handed over");
        }
    }
    assert_eq!(taken(&stored), []);

    // Five receipts come to Kim's node, the highest ID first.
    let placement = placed(&kim, community, tomatoes).await;
    assert_eq!(placement.receipts, 2);
    let mut receipts: Vec<SignedObject> = witnesses
        .iter()
        .map(|w| receipt(w, community, placement.placement))
        .collect();
    receipts.sort_by_key(|r| std::cmp::Reverse(r.id()));
    for r in &receipts {
        write(&kim, r);
    }
    let five: Vec<ObjectId> = receipts.iter().map(SignedObject::id).collect();
    let kept = placed(&kim, community, tomatoes).await.receipts;
    assert_eq!(kept as usize, MAX_RECEIPTS);
    let gone: Vec<ObjectId> = five
        .iter()
        .copied()
        .filter(|id| kim.community_record(id).unwrap().is_none())
        .collect();
    assert!(
        !gone.is_empty(),
        "of seven receipts three went, and two at most were Kim's and Jimmy's"
    );
    assert_eq!(taken(&stored), five, "those that went, {gone:?}, included");

    // Alice's node takes them from Kim's. Nothing new for the harness.
    hears(&alice, community, &[&kim]).await;
    assert!(
        five.iter()
            .any(|id| alice.community_record(id).unwrap().is_some()),
        "one of them came to Alice's node as well"
    );
    assert_eq!(taken(&stored), []);

    // Mallory is nobody in Gardeners: a receipt of theirs is refused.
    let mallory = receipt(&SecretKey::generate(), community, placement.placement);
    let refused = kim.receive_community(&mallory, None);
    assert!(
        !matches!(refused, Ok(Received::Stored { .. })),
        "{refused:?}"
    );
    assert_eq!(taken(&stored), []);

    // Alice places another post. A receipt for it comes to Kim's node
    // before the placement does, and waits: not stored, not handed over.
    let peas = post(&alice, "Peas").await;
    let place = ClientRequest::CommunityPlace {
        community,
        post: peas,
    };
    let ClientResponse::Placed { placement } = alice.handle(place).await else {
        panic!("Alice's node had her list read, and signs at once");
    };
    assert_eq!(taken(&stored), [placement]);
    let early = receipt(&witnesses[0], community, placement);
    let waits = kim.receive_community(&early, None).unwrap();
    assert!(!matches!(waits, Received::Stored { .. }), "{waits:?}");
    assert_eq!(taken(&stored), []);
    // The placement comes, and the receipt is stored after it.
    hears(&kim, community, &[&alice]).await;
    assert!(kim.community_record(&early.id()).unwrap().is_some());
    assert!(
        taken(&stored).contains(&early.id()),
        "it is stored now, and handed over"
    );

    for node in [alice, kim, jimmy] {
        node.shutdown().await.unwrap();
    }
}
