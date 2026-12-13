//! A stalled part goes first (ADR 0047, amended 2026-12-11: a stopped
//! transfer's part), at the 6 hours as built, against a control that never
//! counts a part as stalled. The small worlds never had a fetch stop
//! partway; this world is built to stop one, and keep its source away
//! past 6 hours.
//!
//! This file moves the test clock, so it holds one test.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDecision, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
    rpc::{ClientRequest, ClientResponse},
};

const MB: u64 = 1 << 20;
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);

async fn start(
    root: &Path,
    net: &SimNet,
    name: &str,
    link: Link,
    part_stall: Option<Duration>,
) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let d = SimSettings::default();
    let sim = SimSettings {
        network: Some(net.link(link)),
        record_community_decisions: true,
        community_part_stall: part_stall.unwrap_or(d.community_part_stall),
        // Not what this tests: a file's first own wait of 4 hours, so that
        // file 3 still waits when room is needed, and no short waits, so
        // that Bob's no waits 2 hours.
        community_file_wait: 4 * HOUR,
        community_short_waits: 0,
        // What this file tests came before ADR 0047's 2026-12-13 amendment,
        // and its fixtures count on peers asked at random for new posts' files.
        community_announce: false,
        // Nodes fetch Alice's new file from hers at once, which her first
        // spread's share of her places wouldn't let them: off (ADR 0047,
        // amended 2026-12-13, item 4).
        community_first_spread: false,
        ..d
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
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

/// `mb` megabytes no other file shares.
fn some_file(dir: &Path, name: &str, mb: usize) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0; mb << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    path
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

/// Alice's node founds Gardeners; Alice posts notes through it, each with
/// a file it holds.
struct Gardeners {
    alice: SecretKey,
    node: Node,
    id: CommunityId,
}

impl Gardeners {
    async fn found(root: &Path, net: &SimNet) -> Self {
        let node = start(root, net, "Alice", Link::default(), None).await;
        let alice = SecretKey::generate();
        let founded = sign(
            &alice,
            None,
            CommunityBody::FixtureFounding(FixtureFounding {
                name: "Gardeners".into(),
                members: vec![alice.public()],
                rules: String::new(),
                founders: Vec::new(),
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
        );
        let id = CommunityId::of_founding(founded.id());
        write(&node, &founded);
        node.subscribe_community(&id, None).await.unwrap();
        Self { alice, node, id }
    }

    /// A note with `name` and a file of `mb` megabytes, published now.
    async fn post(&self, root: &Path, name: &str, mb: usize) -> CommunityMedia {
        let file = self
            .node
            .import_community_file(&self.id, &some_file(root, name, mb))
            .await
            .unwrap();
        let note = CommunityBody::FixtureNote(FixtureNote {
            content: name.into(),
            media: vec![file],
        });
        write(&self.node, &sign(&self.alice, Some(self.id), note));
        file
    }
}

/// Moves the test clock on `by`. A node's pool closes a connection unused
/// for 5 seconds, as it would have in those hours: that takes real time.
async fn time_passes(by: Duration) {
    osp_proto::clock::advance(by);
    tokio::time::sleep(Duration::from_secs(6)).await;
}

/// What went for room, in order: `(file, whole copy, made room for)`.
fn went(node: &Node) -> Vec<(BlobHash, bool, Option<BlobHash>)> {
    node.take_community_decisions()
        .iter()
        .filter_map(|d| match d {
            CommunityDecision::TurnedOver { blob, wanted, .. } => Some((*blob, true, *wanted)),
            CommunityDecision::PartLetGo { blob, wanted, .. } => Some((*blob, false, *wanted)),
            _ => None,
        })
        .collect()
}

/// `node` subscribes through `via` and takes `peer` as a contact, pulling
/// until it reaches it.
async fn meet(node: &Node, id: &CommunityId, via: EndpointId, peer: EndpointId) {
    node.subscribe_community(id, Some(via)).await.unwrap();
    let contact = ClientRequest::CommunityContact {
        community: *id,
        endpoint: peer,
    };
    assert!(matches!(node.handle(contact).await, ClientResponse::Ok));
    for _ in 0..4 {
        node.pull_communities().await.unwrap();
        if node.community_peers(id).unwrap().0.contains(&peer) {
            return;
        }
    }
    panic!("the peer wasn't reached");
}

/// Pulls at `kim` and `lee` at once.
async fn both_pull(kim: &Node, lee: &Node) {
    let (k, l) = tokio::join!(kim.pull_communities(), lee.pull_communities());
    k.unwrap();
    l.unwrap();
}

/// Kim's node, with a part stalled after 6 hours as built, and Lee's, the
/// control, whose parts never stall, are each on a 2 Mbit/s link with room
/// for 6 MB, and hold Alice's files 1 and 2, of 2 MB each. Bob's node, with
/// room for records only, is a peer of both. Alice posts file 3, and her
/// node goes away a second into both fetches: each keeps a part, and
/// Bob's node says it doesn't hold 3. Two hours and a quarter on, Bob's
/// says no again: that fetch brought nothing, and file 3 waits 4 hours.
///
/// Six hours and ten minutes after the part came, Alice's node is back and
/// she posts file 5, which needs room. File 3 still waits, so it can't be
/// tried, though her node could send it. At Kim's node the part has
/// stalled and goes first. At Lee's it hasn't, and file 1, the copy used
/// least lately, goes instead.
#[tokio::test(flavor = "multi_thread")]
async fn a_part_stalled_6_hours_goes_before_any_whole_copy() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(1));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(133);
    let gardeners = Gardeners::found(root, &net).await;
    let alices = gardeners.node.media_addr().await.unwrap().id;
    let bob = start(root, &net, "Bob", Link::default(), None).await;
    bob.set_community_quota(MB).await.unwrap();
    bob.subscribe_community(&gardeners.id, Some(alices))
        .await
        .unwrap();
    bob.pull_communities().await.unwrap();
    let bobs = bob.media_addr().await.unwrap().id;
    let slow = Link {
        down_bps: 2_000_000,
        ..Link::default()
    };
    let kim = start(root, &net, "Kim", slow, None).await;
    let lee = start(root, &net, "Lee", slow, Some(30 * 24 * HOUR)).await;
    for node in [&kim, &lee] {
        node.set_community_quota(6 * MB).await.unwrap();
        meet(node, &gardeners.id, alices, bobs).await;
    }
    let one = gardeners.post(root, "one", 2).await;
    both_pull(&kim, &lee).await;
    let two = gardeners.post(root, "two", 2).await;
    both_pull(&kim, &lee).await;
    for node in [&kim, &lee] {
        assert!(held(node, &one.blob).await, "file 1 didn't come");
        assert!(held(node, &two.blob).await, "file 2 didn't come");
        node.take_community_decisions();
    }

    // Alice's node goes away a second into file 3.
    let three = gardeners.post(root, "three", 2).await;
    let (k, l, ()) = tokio::join!(kim.pull_communities(), lee.pull_communities(), async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(net.set_online(alices, false));
    });
    k.unwrap();
    l.unwrap();
    for node in [&kim, &lee] {
        assert!(!held(node, &three.blob).await, "file 3 came whole");
        assert_eq!(node.community_diag().distribution.parts_kept, 1);
    }

    // Bob's node says no again: file 3 waits 4 hours.
    time_passes(2 * HOUR + 15 * MINUTE).await;
    both_pull(&kim, &lee).await;
    for node in [&kim, &lee] {
        assert!(!held(node, &three.blob).await, "file 3 came");
        assert_eq!(node.community_diag().failures.file_waits_begun, 1);
        node.take_community_decisions();
    }

    // 6 hours 10 minutes after the part came: file 5 needs room.
    time_passes(3 * HOUR + 55 * MINUTE).await;
    assert!(net.set_online(alices, true));
    let five = gardeners.post(root, "five", 2).await;
    both_pull(&kim, &lee).await;
    for node in [&kim, &lee] {
        assert!(held(node, &five.blob).await, "file 5 didn't come");
    }
    let kims = went(&kim);
    assert_eq!(
        kims.first(),
        Some(&(three.blob, false, Some(five.blob))),
        "{kims:?}"
    );
    let lees = went(&lee);
    assert_eq!(
        lees.first(),
        Some(&(one.blob, true, Some(five.blob))),
        "{lees:?}"
    );
    assert!(
        !lees.iter().any(|(b, _, _)| *b == three.blob),
        "Lee's part went: {lees:?}"
    );
    osp_proto::clock::reset();
}
