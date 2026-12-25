//! Removals make no new epoch (ADR 0049, 6.0f, and change 3 of "What
//! changes in the code that exists"), on the simulated network with real
//! nodes.
//!
//! A record's place in a node's list comes from one counter for the whole
//! node that only goes up. A record removed leaves a gap; one taken back
//! gets a new, later place; a delete gets its own, later place. So a peer's
//! cursor is still right after a removal, and a new epoch would only make
//! every peer list every community of that node from the start.
//!
//! The six cases the maintainer named for this change: Bob removes a record
//! and takes it back, and Kim's cursor finds it; a delete reaches a node
//! whose cursor passed its record; the same across Bob's and Kim's
//! restarts; Bob's budget under pressure, removing all day; Kim catches up
//! after room is given; Bob carrying three communities and removing in one.
//!
//! Alice writes on her node. Bob's node subscribes through hers, and Kim's
//! through Bob's, so what reaches Kim came from Bob's list. Each test counts
//! the lines Kim's pulls read from it: a list begun again from the start
//! would show there, whatever its cause.

use std::path::{Path, PathBuf};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{Pulled, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, SecretKey, SignedObject,
    community::{CommunityDelete, FixtureFounding, FixtureNote},
};

const MB: u64 = 1 << 20;
const MINUTE: i64 = 60 * 1000;

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// A node on the simulated network, with announcing off.
async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    restart(root, net, name).await
}

async fn restart(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// A record by `by`, dated `minutes_ago`: the order records go in for room
/// is by their dates, so the tests give each its own.
fn sign(
    by: &SecretKey,
    community: Option<CommunityId>,
    body: CommunityBody,
    minutes_ago: i64,
) -> SignedObject {
    let at = osp_proto::clock::now_ms() - minutes_ago * MINUTE;
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(at as u64),
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

fn write(node: &Node, obj: &SignedObject) {
    assert!(matches!(
        node.receive_community(obj, None).unwrap(),
        Received::Stored { .. }
    ));
}

/// Founds a community named `name` by `alice` on `node`, a day ago, and
/// subscribes the node to it.
async fn found(node: &Node, alice: &SecretKey, name: &str) -> CommunityId {
    let founded = sign(
        alice,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: name.into(),
            members: vec![alice.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
        24 * 60,
    );
    let id = CommunityId::of_founding(founded.id());
    write(node, &founded);
    node.subscribe_community(&id, None).await.unwrap();
    id
}

/// Alice's note number `i` in `community`, written on her node. Note 0 is
/// the oldest, and each later one a minute newer.
fn post(node: &Node, alice: &SecretKey, community: CommunityId, i: usize) -> SignedObject {
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: format!("Note {i}"),
        media: Vec::new(),
    });
    let n = sign(alice, Some(community), body, 12 * 60 - i as i64);
    write(node, &n);
    n
}

/// Alice's delete of `target`, written on her node.
fn take_back(
    node: &Node,
    alice: &SecretKey,
    community: CommunityId,
    target: &SignedObject,
) -> SignedObject {
    let body = CommunityBody::Delete(CommunityDelete {
        object: target.id(),
    });
    let d = sign(alice, Some(community), body, 0);
    write(node, &d);
    d
}

/// `community`'s live records on `node` but its own declarations, which are
/// never served, sorted: each node stores them in its own order.
fn content(node: &Node, community: &CommunityId) -> Vec<ObjectId> {
    let mut ids: Vec<ObjectId> = node
        .community_live(community)
        .unwrap()
        .into_iter()
        .filter(|id| {
            let obj = node.community_record(id).unwrap().unwrap();
            let Ok(Payload::Community(r)) = obj.stored_payload() else {
                return false;
            };
            !matches!(
                r.body,
                CommunityBody::Participation(_) | CommunityBody::Withdrawal(_)
            )
        })
        .collect();
    ids.sort();
    ids
}

fn stored(node: &Node, obj: &SignedObject) -> bool {
    node.community_stored(&obj.id()).unwrap()
}

/// One round of pulls, none of which failed.
async fn pull(node: &Node) -> Pulled {
    let pulled = node.pull_communities().await.unwrap();
    assert_eq!(pulled.failed, 0, "{pulled:?}");
    pulled
}

/// What a round did, as the tests compare it: new epochs met, lines of
/// peers' lists read, records fetched, records stored.
fn did(pulled: &Pulled) -> (usize, usize, usize, usize) {
    (
        pulled.new_epochs,
        pulled.listed,
        pulled.fetched,
        pulled.stored,
    )
}

/// Bob removes a record and takes it back, and Kim's cursor finds it with no
/// new epoch. Bob's budget falls a byte short, so his oldest note goes. Kim
/// then subscribes through his node and reads his list to its end, past the
/// place the note had. With room again Bob takes the note back from Alice's
/// node: it gets a new place at the end of his list. Kim's next pull reads
/// that one line and fetches the note.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_bob_removed_and_took_back_reaches_kim_with_no_new_epoch() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(601);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let alice = SecretKey::generate();
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let notes: Vec<SignedObject> = (0..5)
        .map(|i| post(&alices_node, &alice, gardeners, i))
        .collect();
    let bob = start(dir.path(), &net, "Bob").await;
    bob.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    pull(&bob).await;
    assert_eq!(content(&bob, &gardeners), content(&alices_node, &gardeners));
    let epoch = bob.community_epoch().unwrap();

    let (all, _) = bob.community_record_bytes(&gardeners).unwrap();
    bob.set_community_quota(all - 1).await.unwrap();
    assert!(!stored(&bob, &notes[0]), "the oldest note stayed");
    assert!(notes[1..].iter().all(|n| stored(&bob, n)));
    assert_eq!(bob.community_epoch().unwrap(), epoch);

    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&gardeners, Some(media(&bob).await))
        .await
        .unwrap();
    let pulled = pull(&kim).await;
    assert_eq!(pulled.new_epochs, 0, "{pulled:?}");
    assert!(!stored(&kim, &notes[0]));
    assert_eq!(content(&kim, &gardeners), content(&bob, &gardeners));

    bob.set_community_quota(100 * MB).await.unwrap();
    let pulled = pull(&bob).await;
    assert_eq!(pulled.stored, 1, "{pulled:?}");
    assert!(stored(&bob, &notes[0]));
    assert_eq!(bob.community_epoch().unwrap(), epoch);

    let pulled = pull(&kim).await;
    assert_eq!(did(&pulled), (0, 1, 1, 1), "{pulled:?}");
    assert_eq!(content(&kim, &gardeners), content(&alices_node, &gardeners));
    // And then carries on from where that left it.
    let pulled = pull(&kim).await;
    assert_eq!(did(&pulled), (0, 0, 0, 0), "{pulled:?}");
}

/// A delete reaches a node whose cursor passed its record. Kim holds note 3
/// from Bob's node, and her cursor there is past it. Alice takes the note
/// back: her delete gets its own, later place in Bob's list. Bob's budget
/// then falls a byte short, and the deleted note is the first to go from his
/// node, the delete staying. Kim's next pull reads the one line, the delete
/// comes, and the note no longer shows on her node.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_reaches_kim_after_her_cursor_passed_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(602);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let alice = SecretKey::generate();
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let notes: Vec<SignedObject> = (0..5)
        .map(|i| post(&alices_node, &alice, gardeners, i))
        .collect();
    let bob = start(dir.path(), &net, "Bob").await;
    bob.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    pull(&bob).await;
    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&gardeners, Some(media(&bob).await))
        .await
        .unwrap();
    pull(&kim).await;
    assert_eq!(content(&kim, &gardeners), content(&alices_node, &gardeners));
    assert!(content(&kim, &gardeners).contains(&notes[3].id()));
    let epoch = bob.community_epoch().unwrap();

    let gone = take_back(&alices_node, &alice, gardeners, &notes[3]);
    let pulled = pull(&bob).await;
    assert_eq!(pulled.stored, 1, "{pulled:?}");
    let (all, _) = bob.community_record_bytes(&gardeners).unwrap();
    bob.set_community_quota(all - 1).await.unwrap();
    assert!(!stored(&bob, &notes[3]), "the deleted note stayed");
    assert!(stored(&bob, &gone), "the delete went");
    assert_eq!(bob.community_epoch().unwrap(), epoch);

    let pulled = pull(&kim).await;
    assert_eq!(did(&pulled), (0, 1, 1, 1), "{pulled:?}");
    assert!(stored(&kim, &gone));
    assert!(!content(&kim, &gardeners).contains(&notes[3].id()));
    assert_eq!(content(&kim, &gardeners), content(&alices_node, &gardeners));
}

/// The same across Bob's and Kim's restarts. Bob removes his oldest note
/// and restarts; Kim subscribes, reads his list past the note's place, and
/// restarts; Alice takes note 4 back; Bob takes the removed note back and
/// the delete in, and restarts again. His epoch is the one he began with,
/// and Kim's pull reads two lines: the note at its new place, and the
/// delete.
#[tokio::test(flavor = "multi_thread")]
async fn removing_and_taking_back_across_restarts_of_bob_and_kim() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(603);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let alice = SecretKey::generate();
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let notes: Vec<SignedObject> = (0..5)
        .map(|i| post(&alices_node, &alice, gardeners, i))
        .collect();
    let bob = start(dir.path(), &net, "Bob").await;
    bob.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    pull(&bob).await;
    let epoch = bob.community_epoch().unwrap();
    let (all, _) = bob.community_record_bytes(&gardeners).unwrap();
    bob.set_community_quota(all - 1).await.unwrap();
    assert!(!stored(&bob, &notes[0]), "the oldest note stayed");

    // Bob restarts: the media endpoint keeps its ID, and the node its
    // epoch. His budget is his configuration's again, with room.
    let bobs_media = media(&bob).await;
    bob.shutdown().await.unwrap();
    let bob = restart(dir.path(), &net, "Bob").await;
    assert_eq!(media(&bob).await, bobs_media);
    assert_eq!(bob.community_epoch().unwrap(), epoch);
    assert!(!stored(&bob, &notes[0]));

    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&gardeners, Some(bobs_media))
        .await
        .unwrap();
    let pulled = pull(&kim).await;
    assert_eq!(pulled.new_epochs, 0, "{pulled:?}");
    assert!(!stored(&kim, &notes[0]));
    assert!(notes[1..].iter().all(|n| stored(&kim, n)));
    kim.shutdown().await.unwrap();
    let kim = restart(dir.path(), &net, "Kim").await;

    let gone = take_back(&alices_node, &alice, gardeners, &notes[4]);
    let pulled = pull(&bob).await;
    assert_eq!(pulled.stored, 2, "{pulled:?}");
    assert!(stored(&bob, &notes[0]) && stored(&bob, &gone));
    bob.shutdown().await.unwrap();
    let bob = restart(dir.path(), &net, "Bob").await;
    assert_eq!(bob.community_epoch().unwrap(), epoch);

    let pulled = pull(&kim).await;
    assert_eq!(did(&pulled), (0, 2, 2, 2), "{pulled:?}");
    assert!(stored(&kim, &notes[0]));
    assert!(!content(&kim, &gardeners).contains(&notes[4].id()));
    assert_eq!(content(&kim, &gardeners), content(&alices_node, &gardeners));
}

/// Bob's budget under pressure, removing all day. His records fill his
/// budget exactly. For 20 rounds Alice takes back her newest note: each
/// delete is essential and comes in by removing ordinary records from Bob's
/// node, the deleted notes first, then his oldest. Kim, who has room for
/// everything, pulls from Bob after each. Every round costs her the one
/// line of the new delete, where a new epoch would have cost her Bob's whole
/// list each time, and nothing Alice took back shows on her node.
#[tokio::test(flavor = "multi_thread")]
async fn bob_removing_all_day_costs_kim_one_line_for_each_new_record() {
    const NOTES: usize = 300;
    const ROUNDS: usize = 20;
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(604);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let alice = SecretKey::generate();
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let notes: Vec<SignedObject> = (0..NOTES)
        .map(|i| post(&alices_node, &alice, gardeners, i))
        .collect();
    let bob = start(dir.path(), &net, "Bob").await;
    bob.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    pull(&bob).await;
    assert!(notes.iter().all(|n| stored(&bob, n)));
    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&gardeners, Some(media(&bob).await))
        .await
        .unwrap();
    pull(&kim).await;
    assert!(notes.iter().all(|n| stored(&kim, n)));

    let (all, _) = bob.community_record_bytes(&gardeners).unwrap();
    bob.set_community_quota(all).await.unwrap();
    assert!(
        notes.iter().all(|n| stored(&bob, n)),
        "a full budget removed"
    );
    let epoch = bob.community_epoch().unwrap();

    let mut lines = 0;
    for round in 0..ROUNDS {
        let gone = take_back(&alices_node, &alice, gardeners, &notes[NOTES - 1 - round]);
        let pulled = pull(&bob).await;
        assert_eq!(pulled.stored, 1, "round {round}: {pulled:?}");
        assert!(stored(&bob, &gone), "round {round}: the delete didn't fit");
        let (now, _) = bob.community_record_bytes(&gardeners).unwrap();
        assert!(now <= all, "round {round}: {now} bytes past {all}");

        let pulled = pull(&kim).await;
        assert_eq!(did(&pulled), (0, 1, 1, 1), "round {round}: {pulled:?}");
        lines += pulled.listed;
    }
    assert_eq!(lines, ROUNDS);
    assert_eq!(bob.community_epoch().unwrap(), epoch);
    let removed = notes.iter().filter(|n| !stored(&bob, n)).count();
    assert!(removed >= ROUNDS / 2, "Bob removed {removed} notes");
    let shown = content(&kim, &gardeners);
    assert_eq!(shown, content(&alices_node, &gardeners));
    for n in &notes[NOTES - ROUNDS..] {
        assert!(!shown.contains(&n.id()), "a note Alice took back shows");
    }
}

/// Kim catches up after room is given, and what she takes in then gets new
/// places in her own list. Kim's budget holds part of Gardeners, so she
/// passes the rest over. Jo subscribes through her node and reads her list
/// to its end. Given room, Kim's own cursors start over and her pulls bring
/// what she passed over: no peer's epoch changed for it, and hers doesn't
/// either. Jo's next pull reads exactly the lines of what Kim took in
/// since.
#[tokio::test(flavor = "multi_thread")]
async fn kim_catches_up_after_room_is_given_and_jo_finds_what_she_took_in() {
    const NOTES: usize = 60;
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(605);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let alice = SecretKey::generate();
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let notes: Vec<SignedObject> = (0..NOTES)
        .map(|i| post(&alices_node, &alice, gardeners, i))
        .collect();
    let kim = start(dir.path(), &net, "Kim").await;
    kim.set_community_quota(12_000).await.unwrap();
    kim.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    pull(&kim).await;
    pull(&kim).await;
    let held = notes.iter().filter(|n| stored(&kim, n)).count();
    assert!(held > 0 && held < NOTES, "Kim holds {held} notes");
    assert!(kim.community_behind(&gardeners).unwrap());

    let jo = start(dir.path(), &net, "Jo").await;
    jo.subscribe_community(&gardeners, Some(media(&kim).await))
        .await
        .unwrap();
    let pulled = pull(&jo).await;
    assert_eq!(pulled.new_epochs, 0, "{pulled:?}");
    assert_eq!(content(&jo, &gardeners), content(&kim, &gardeners));
    let (alices_epoch, kims_epoch) = (
        alices_node.community_epoch().unwrap(),
        kim.community_epoch().unwrap(),
    );

    kim.set_community_quota(100 * MB).await.unwrap();
    let mut new_epochs = 0;
    for _ in 0..2 {
        new_epochs += pull(&kim).await.new_epochs;
    }
    assert_eq!(new_epochs, 0);
    assert!(notes.iter().all(|n| stored(&kim, n)));
    assert!(!kim.community_behind(&gardeners).unwrap());
    assert_eq!(content(&kim, &gardeners), content(&alices_node, &gardeners));
    assert_eq!(alices_node.community_epoch().unwrap(), alices_epoch);
    assert_eq!(kim.community_epoch().unwrap(), kims_epoch);

    let pulled = pull(&jo).await;
    let came = NOTES - held;
    assert_eq!(did(&pulled), (0, came, came, came), "{pulled:?}");
    assert_eq!(content(&jo, &gardeners), content(&alices_node, &gardeners));
}

/// Bob carries three communities and removes in one. His budget falls a
/// byte short of what the three hold, and the level cut takes it from the
/// largest, Gardeners: its oldest note goes, and Birds and Bees keep
/// everything. The epoch is one for the whole node, so a new one would have
/// had Kim list all three from the start. She lists nothing. Alice then
/// posts in Birds, and Bob, with room again, takes that in and the Gardeners
/// note back: Kim reads those two lines, and fetches the one she lacks.
#[tokio::test(flavor = "multi_thread")]
async fn removing_in_one_of_three_communities_lists_nothing_in_any() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(606);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let alice = SecretKey::generate();
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let birds = found(&alices_node, &alice, "Birds").await;
    let bees = found(&alices_node, &alice, "Bees").await;
    let all = [gardeners, birds, bees];
    let in_gardeners: Vec<SignedObject> = (0..40)
        .map(|i| post(&alices_node, &alice, gardeners, i))
        .collect();
    let in_others: Vec<SignedObject> = (0..3)
        .flat_map(|i| [birds, bees].map(|c| post(&alices_node, &alice, c, i)))
        .collect();

    let alices_media = media(&alices_node).await;
    let bob = start(dir.path(), &net, "Bob").await;
    for c in &all {
        bob.subscribe_community(c, Some(alices_media))
            .await
            .unwrap();
    }
    pull(&bob).await;
    let bobs_media = media(&bob).await;
    let kim = start(dir.path(), &net, "Kim").await;
    for c in &all {
        kim.subscribe_community(c, Some(bobs_media)).await.unwrap();
    }
    pull(&kim).await;
    for c in &all {
        assert_eq!(content(&kim, c), content(&alices_node, c));
    }
    let epoch = bob.community_epoch().unwrap();

    let held: u64 = all
        .iter()
        .map(|c| bob.community_record_bytes(c).unwrap().0)
        .sum();
    bob.set_community_quota(held - 1).await.unwrap();
    assert!(!stored(&bob, &in_gardeners[0]), "the oldest note stayed");
    assert!(in_gardeners[1..].iter().all(|n| stored(&bob, n)));
    assert!(in_others.iter().all(|n| stored(&bob, n)));
    assert_eq!(bob.community_epoch().unwrap(), epoch);
    let pulled = pull(&kim).await;
    assert_eq!(did(&pulled), (0, 0, 0, 0), "{pulled:?}");

    let chirp = post(&alices_node, &alice, birds, 3);
    bob.set_community_quota(100 * MB).await.unwrap();
    let pulled = pull(&bob).await;
    assert_eq!(pulled.stored, 2, "{pulled:?}");
    assert!(stored(&bob, &in_gardeners[0]) && stored(&bob, &chirp));
    assert_eq!(bob.community_epoch().unwrap(), epoch);
    let pulled = pull(&kim).await;
    assert_eq!(did(&pulled), (0, 2, 1, 1), "{pulled:?}");
    for c in &all {
        assert_eq!(content(&kim, c), content(&alices_node, c));
    }
}
