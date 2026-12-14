//! The author's first spread (ADR 0047, amended 2026-12-13, item 4). With
//! a per-file limit configured, Alice's node sends a file she just posted
//! to as many strangers as ask, with no copy count, for 30 minutes; from
//! 3 hours on it's held to the ordinary limit, and a new post with the
//! same file starts no new spread.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const HOUR: Duration = Duration::from_secs(60 * 60);

async fn start(root: &Path, net: &SimNet, name: &str, tweak: fn(&mut SimSettings)) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let mut sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_hosting_delay: Duration::ZERO,
        community_announce: true,
        ..SimSettings::default()
    };
    tweak(&mut sim);
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `node` posts a note with a 1 MB file no other file shares.
async fn post(node: &Node, id: &CommunityId, root: &Path, name: &str) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; 1 << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    let file = node.import_community_file(id, &path).await.unwrap();
    node.post_community_note(id, name, vec![file]).unwrap();
    file
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

/// Alice's node sends one whole copy of a file an hour, ordinarily. Bob's,
/// Dan's, Kim's and Eve's nodes subscribe through hers. Alice posts a:
/// Bob's and Dan's nodes fetch it from hers within minutes, two copies past
/// the ordinary limit, and go away. Three hours later Alice posts a again.
/// Kim's node fetches it from hers, and Eve's, in the same hour, finds her
/// node busy: a is an ordinary file now, the repost notwithstanding.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_file_goes_to_all_who_ask_at_first_then_to_the_ordinary_limit() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(39);
    let alice = start(root, &net, "Alice", |s| s.community_file_copies_an_hour = 1).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let mut subscribers = Vec::new();
    for name in ["Bob", "Dan", "Kim", "Eve"] {
        let n = start(root, &net, name, |_| {}).await;
        n.subscribe_community(&id, Some(alices)).await.unwrap();
        subscribers.push(n);
    }
    let [bob, dan, kim, eve] = &subscribers[..] else {
        unreachable!()
    };
    for _ in 0..4 {
        alice.post_community_note(&id, "hello", Vec::new()).unwrap();
        for n in [bob, dan, kim, eve] {
            n.pull_communities().await.unwrap();
        }
        alice.pull_communities().await.unwrap();
    }
    let before = alice.community_traffic();

    // Within minutes of the post: two copies, past the ordinary one.
    let a = post(&alice, &id, root, "a").await;
    alice.pull_communities().await.unwrap();
    for n in [bob, dan] {
        n.pull_communities().await.unwrap();
        assert!(held(n, &a.blob).await, "a didn't come");
        assert!(net.set_online(media(n).await, false));
    }
    let sent = alice.community_traffic().since(&before);
    assert_eq!(
        (
            sent.whole_files,
            sent.first_spread_taken,
            sent.first_spread_over_copies
        ),
        (2, 2, 0),
        "{sent:?}"
    );

    // Three hours on, posted again: one copy an hour.
    osp_proto::clock::advance(3 * HOUR);
    alice.post_community_note(&id, "a again", vec![a]).unwrap();
    alice.pull_communities().await.unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(kim, &a.blob).await, "a didn't come to Kim's node");
    eve.pull_communities().await.unwrap();
    assert!(!held(eve, &a.blob).await, "a went past the ordinary limit");
    let sent = alice.community_traffic().since(&before);
    assert_eq!(
        (sent.whole_files, sent.first_spread_taken),
        (3, 2),
        "{sent:?}"
    );
    // The diagnostic counts Eve's refusal by its cause, and the peers
    // table written for each copy and each refusal.
    let r = sent.refusals;
    assert!(r.file_copies >= 1, "{r:?}");
    assert_eq!(r.after_wait(), 0, "{r:?}");
    assert!(r.peer_writes >= 3 + r.file_copies, "{r:?}");
    osp_proto::clock::reset();
}
