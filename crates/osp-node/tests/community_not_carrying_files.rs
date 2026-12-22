//! Files, and a peer that isn't carrying the community (ADR 0047, amended
//! 2026-12-22, part 2), with real nodes on the simulated network.
//!
//! Kim's node pulls Gardeners from Alice's, Bob's and Carol's. Bob's owner
//! pauses it, and at his daily check Kim's node notes that he isn't
//! carrying it. Until he's back:
//!
//! - he's asked for nobody else's file, though he said he holds it;
//! - what he said doesn't keep Kim's node from asking the others who holds
//!   it, as it would if he were a source to try;
//! - the file of his own post is still asked of his node, as its author's:
//!   it keeps and serves its owner's files through a pause, and may be the
//!   only one that has them.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDecision, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const HOUR: Duration = Duration::from_secs(60 * 60);

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_community_decisions: true,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

async fn ok(node: &Node, req: ClientRequest) {
    let answer = node.handle(req).await;
    assert!(matches!(answer, ClientResponse::Ok), "{answer:?}");
}

async fn round(node: &Node) {
    node.pull_communities().await.unwrap();
}

/// A file of `node`'s own, for a post.
async fn import(node: &Node, id: &CommunityId, root: &Path, name: &str) -> CommunityMedia {
    let path = root.join(name);
    std::fs::write(&path, name.repeat(1000)).unwrap();
    node.import_community_file(id, &path).await.unwrap()
}

/// `author` posts a note with `file`. `kim`'s node has the note at once, and
/// heard that `holder` holds its file.
fn post_claimed(
    author: &Node,
    id: &CommunityId,
    file: CommunityMedia,
    kim: &Node,
    holder: EndpointId,
) {
    let post = author.post_community_note(id, "look", vec![file]).unwrap();
    let post = author.community_record(&post).unwrap().unwrap();
    assert!(matches!(
        kim.receive_community(&post, None).unwrap(),
        Received::Stored { .. }
    ));
    kim.note_community_claim(id, &file.blob, &holder).unwrap();
}

fn held(node: &Node, id: &CommunityId, blob: &BlobHash) -> bool {
    node.community_held(id).unwrap().contains(blob)
}

/// The nodes `node` tried to fetch files from since the last look.
fn tried(node: &Node) -> Vec<EndpointId> {
    node.take_community_decisions()
        .into_iter()
        .filter_map(|d| match d {
            CommunityDecision::Attempt { peer, .. } => Some(peer),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_not_carrying_is_asked_for_no_file_but_its_own_posts() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(127);
    let alice = start(root, &net, "Alice").await;
    let bob = start(root, &net, "Bob").await;
    let carol = start(root, &net, "Carol").await;
    let kim = start(root, &net, "Kim").await;
    let [alices, bobs, carols, kims] = [
        media(&alice).await,
        media(&bob).await,
        media(&carol).await,
        media(&kim).await,
    ];
    let ClientResponse::Community { id } = alice
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: [&alice, &bob, &carol].map(|n| n.identity()).to_vec(),
        })
        .await
    else {
        panic!("no community");
    };
    for node in [&bob, &carol, &kim] {
        node.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    for endpoint in [bobs, carols] {
        ok(
            &kim,
            ClientRequest::CommunityContact {
                community: id,
                endpoint,
            },
        )
        .await;
    }
    // Kim's node finds an author's node by the author's profile, which it
    // asks one of its peers about at a time, at random: each has its own.
    // So everyone posts once, and it has all three before the test begins.
    for node in [&alice, &bob, &carol] {
        node.post_community_note(&id, "hello", Vec::new()).unwrap();
    }
    for _ in 0..60 {
        round(&kim).await;
        if kim.community_diag().profiles.taken == 3 {
            break;
        }
        // An author asked about in vain waits up to a day.
        osp_proto::clock::advance(DAY);
    }
    assert_eq!(kim.community_diag().profiles.taken, 3);

    // Bob posts beans. His node is busy for files, so Kim's has the post
    // and not its file when he pauses the community.
    let beans = import(&bob, &id, root, "beans").await;
    bob.answer_busy_for_files(true);
    bob.post_community_note(&id, "beans", vec![beans]).unwrap();
    round(&kim).await;
    assert_eq!(tried(&kim), [bobs]);
    assert!(!held(&kim, &id, &beans.blob));
    ok(&bob, ClientRequest::CommunityPause { community: id }).await;
    osp_proto::clock::advance(DAY + HOUR);
    round(&kim).await;
    let away = || -> Vec<EndpointId> {
        let noted = kim.community_not_carrying(&id).unwrap();
        noted.into_iter().map(|(peer, ..)| peer).collect()
    };
    assert_eq!(away(), [bobs]);
    assert!(!held(&kim, &id, &beans.blob));
    tried(&kim);

    // His own post's file still comes from his node, once it isn't busy.
    bob.answer_busy_for_files(false);
    osp_proto::clock::advance(HOUR);
    round(&kim).await;
    assert_eq!(tried(&kim), [bobs]);
    assert!(held(&kim, &id, &beans.blob), "his own post's file");
    assert_eq!(away(), [bobs], "he's still not carrying it");

    // Another's doesn't, though Kim's node heard he holds it.
    let squash = import(&carol, &id, root, "squash").await;
    post_claimed(&carol, &id, squash, &kim, bobs);
    round(&kim).await;
    assert_eq!(tried(&kim), [carols]);
    assert!(kim.community_claimed(&id, &squash.blob, &bobs).unwrap());
    assert!(held(&kim, &id, &squash.blob));

    // Alice posts peas. Carol's node gets the file while Kim's is out of
    // reach, so Kim's hears of no holder but Bob, and Alice's goes away.
    // Bob isn't a source, so Kim's node asks a peer it pulled who holds the
    // file: Carol's does.
    let peas = import(&alice, &id, root, "peas").await;
    post_claimed(&alice, &id, peas, &kim, bobs);
    net.set_online(kims, false);
    for _ in 0..5 {
        if held(&carol, &id, &peas.blob) {
            break;
        }
        round(&carol).await;
    }
    assert!(held(&carol, &id, &peas.blob));
    net.set_online(alices, false);
    net.set_online(kims, true);
    let asked = |n: &Node| n.community_diag().announcements.recovery_questions;
    let before = asked(&kim);
    round(&kim).await;
    assert!(kim.community_claimed(&id, &peas.blob, &bobs).unwrap());
    assert_eq!(asked(&kim), before + 1, "nobody was asked who holds it");
    assert!(held(&kim, &id, &peas.blob));
    let from = tried(&kim);
    assert!(from.contains(&carols), "{from:?}");
    assert!(!from.contains(&bobs), "{from:?}");
    assert_eq!(away(), [bobs]);
    osp_proto::clock::reset();
}
