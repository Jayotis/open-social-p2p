//! A copy stays a while after its node tells a peer it holds it (ADR 0047
//! §4.4, amended 2026-12-09), on the simulated network, over an hour of
//! test clock. Alone in its own test binary: moving the clock would make
//! other tests' waiting copies due. The hold is off by default since
//! 2026-12-10; this tests the mechanism with it set.
//!
//! Counting copies is for the preservation stage since ADR 0047's
//! amendment of 2026-12-10 (stage 9b); these tests turn it on
//! (`SimSettings::community_counting`).

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
    rpc::{ClientRequest, ClientResponse},
};

const MB: u64 = 1 << 20;
/// The hold as amended 2026-12-09: a minute past the 10 in which a peer
/// takes "not held" for a lie.
const HOLD: Duration = Duration::from_secs(11 * 60);

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// A node aiming for 2 confirmed copies elsewhere, its copies waiting an
/// hour before they're checked again (the test makes them due), each
/// staying `hold` after the node last said it holds it, or after it
/// started.
async fn start(root: &Path, net: &SimNet, name: &str, hold: Duration) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_copies: 2,
        community_release_delay: Duration::from_secs(3600),
        community_claim_hold: hold,
        community_counting: true,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
    let published = osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64);
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published,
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

/// Alice's node founds Gardeners, then posts notes with a file each.
struct Gardeners {
    alice: SecretKey,
    node: Node,
    id: CommunityId,
}

impl Gardeners {
    async fn found(root: &Path, net: &SimNet) -> Self {
        let node = start(root, net, "Alice", Duration::ZERO).await;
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

    /// A note with `name`, a file of `mb` megabytes.
    async fn post(&self, root: &Path, name: &str, mb: usize) -> CommunityMedia {
        let file = self
            .node
            .import_community_file(&self.id, &some_file(root, name, mb))
            .await
            .unwrap();
        let body = CommunityBody::FixtureNote(FixtureNote {
            content: name.into(),
            media: vec![file],
        });
        write(&self.node, &sign(&self.alice, Some(self.id), body));
        file
    }

    /// Subscribes `node` through Alice's node and fetches what it can.
    async fn join(&self, node: &Node) {
        node.subscribe_community(&self.id, Some(media(&self.node).await))
            .await
            .unwrap();
        node.pull_communities().await.unwrap();
        node.pull_communities().await.unwrap();
    }
}

/// Makes `node` a contact of `of` in `community`, and pulls until `of`
/// reaches both its peers.
async fn contact(of: &Node, node: &Node, community: CommunityId) {
    let req = ClientRequest::CommunityContact {
        community,
        endpoint: media(node).await,
    };
    assert!(matches!(of.handle(req).await, ClientResponse::Ok));
    for _ in 0..8 {
        if of.community_peers(&community).unwrap().0.len() == 2 {
            break;
        }
        of.pull_communities().await.unwrap();
    }
    assert_eq!(of.community_peers(&community).unwrap().0.len(), 2);
}

/// Bob's node holds files 1 and 2 for Gardeners, each with 2 copies
/// confirmed elsewhere, so a copy of either may go to make room. Kim's
/// node holds them too, its peers Alice's and Bob's.
///
/// An hour on, past the hold from Bob's start, Kim asks Bob which files it
/// holds, and Bob names both. Then Bob's budget is cut and file 3 posted: a
/// copy of Bob's waits to be let go for its room, and stays past its due
/// time, as a check of Bob's claim now would take "not held" for a lie
/// (ADR 0051). 12 minutes after Bob's answer the hold is over: the copy is
/// checked against Alice's and Kim's and goes, and file 3 comes.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_stays_a_while_after_its_node_says_it_holds_it() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(81);
    let hold = HOLD;
    assert!(SimSettings::default().community_claim_hold.is_zero());
    let gardeners = Gardeners::found(dir.path(), &net).await;
    let early = [
        gardeners.post(dir.path(), "one", 2).await,
        gardeners.post(dir.path(), "two", 2).await,
    ];
    let bob = start(dir.path(), &net, "Bob", hold).await;
    gardeners.join(&bob).await;
    let elsewhere: Vec<EndpointId> = (1..=2u8)
        .map(|b| SecretKey::from_bytes(&[b; 32]).public())
        .collect();
    for f in &early {
        assert!(held(&bob, &f.blob).await, "Bob didn't fetch a file");
        for peer in &elsewhere {
            bob.note_community_copy(&gardeners.id, &f.blob, peer)
                .unwrap();
        }
    }
    let kim = start(dir.path(), &net, "Kim", Duration::ZERO).await;
    gardeners.join(&kim).await;
    for f in &early {
        assert!(held(&kim, &f.blob).await, "Kim didn't fetch a file");
    }
    contact(&kim, &bob, gardeners.id).await;
    contact(&bob, &kim, gardeners.id).await;

    // Kim may ask Bob again an hour after she last did. Before file 3, so
    // she doesn't fetch it and Bob's room is still needed for it.
    osp_proto::clock::advance(Duration::from_secs(61 * 60));
    kim.pull_communities().await.unwrap();

    bob.set_community_quota(5 * MB).await.unwrap();
    let three = gardeners.post(dir.path(), "three", 2).await;
    bob.pull_communities().await.unwrap();
    assert!(!held(&bob, &three.blob).await);
    for _ in 0..2 {
        assert_eq!(
            bob.community_releases_due_now().unwrap(),
            1,
            "a copy of Bob's should wait"
        );
        bob.pull_communities().await.unwrap();
    }
    for f in &early {
        assert!(held(&bob, &f.blob).await, "a copy went within the hold");
    }
    assert!(!held(&bob, &three.blob).await);

    osp_proto::clock::advance(hold + Duration::from_secs(60));
    for _ in 0..3 {
        bob.pull_communities().await.unwrap();
        if held(&bob, &three.blob).await {
            break;
        }
    }
    let mut kept = 0;
    for f in &early {
        kept += usize::from(held(&bob, &f.blob).await);
    }
    assert_eq!(kept, 1, "one copy should have gone");
    assert!(held(&bob, &three.blob).await, "file 3 didn't come");
    assert_eq!(bob.community_releases_due_now().unwrap(), 0);
    osp_proto::clock::reset();
}
