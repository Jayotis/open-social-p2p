//! Peers known to take a node's announcements (step 1 of newcomer-assisted
//! distribution, proposed 2026-12-20; `community_listeners`). Alice's,
//! Bob's, Charlie's and Dave's nodes become each other's peers. On the
//! way, each one's introductions and its answers with referrals show the
//! others that it counts them as its peers: signs. Alice posts a file.
//! Her node, announcing its owner's own post, picks as before, at random.
//! Bob's node fetches the file from hers, and tells Charlie's and Dave's
//! first, as they gave signs. Charlie's node takes Bob's announcement,
//! dropping nothing as from an unknown sender, and the file comes to it
//! from Bob's, not from Alice's.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{Announcements, CommunityDiag},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const HOUR: Duration = Duration::from_secs(60 * 60);

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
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

/// Rounds an hour apart until every node has each other as a reachable
/// peer. The first posts a note without files each round, so each pull
/// brings a record and the nodes introduce themselves and ask for
/// referrals.
async fn mesh(id: &CommunityId, nodes: &[&Node]) {
    let mut all = Vec::new();
    for n in nodes {
        all.push(media(n).await);
    }
    for _ in 0..40 {
        nodes[0]
            .post_community_note(id, "hello", Vec::new())
            .unwrap();
        osp_proto::clock::advance(HOUR);
        for n in nodes {
            n.pull_communities().await.unwrap();
        }
        let mut full = true;
        for (i, n) in nodes.iter().enumerate() {
            let (reachable, _) = n.community_peers(id).unwrap();
            if all
                .iter()
                .enumerate()
                .any(|(j, e)| j != i && !reachable.contains(e))
            {
                full = false;
            }
        }
        if full {
            // The hour's copies and any busy delays start afresh.
            osp_proto::clock::advance(HOUR);
            return;
        }
    }
    panic!("the nodes didn't all become each other's peers");
}

fn announced(d: &CommunityDiag) -> Announcements {
    d.announcements
}

#[tokio::test(flavor = "multi_thread")]
async fn a_holder_tells_first_the_peers_known_to_take_its_announcements() {
    osp_proto::clock::reset();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(41);
    let alice = start(root, &net, "Alice").await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let bob = start(root, &net, "Bob").await;
    let charlie = start(root, &net, "Charlie").await;
    let dave = start(root, &net, "Dave").await;
    for n in [&bob, &charlie, &dave] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &charlie, &dave]).await;

    // Meeting, each showed the others it counts them as its peers: by its
    // introductions, and by answering their asks with referrals.
    let (mut introduced, mut referred) = (0, 0);
    for (name, n) in [("Bob", &bob), ("Charlie", &charlie), ("Dave", &dave)] {
        let a = announced(&n.community_diag());
        assert!(
            a.signs_introduced + a.signs_referred > 0,
            "{name}'s node: {a:?}"
        );
        assert_eq!(a.signs_let_go, 0, "{name}'s node: {a:?}");
        introduced += a.signs_introduced;
        referred += a.signs_referred;
    }
    assert!(introduced > 0 && referred > 0, "{introduced} {referred}");
    let (a0, b0, c0) = (
        alice.community_diag(),
        bob.community_diag(),
        charlie.community_diag(),
    );

    // Alice posts a. Her node tells all three, at random as before: it's
    // her own post's file, whatever the signs.
    let a = post(&alice, &id, root, "a").await;
    alice.pull_communities().await.unwrap();
    let n = announced(&alice.community_diag().since(&a0));
    assert_eq!(
        (
            n.files_announced,
            n.at_random,
            n.to_listeners,
            n.listeners_known
        ),
        (1, 3, 0, 0),
        "{n:?}"
    );

    // Bob's node took her announcement, a sign of its own; it fetches a
    // from Alice's, the only holder, and tells Charlie's and Dave's first,
    // both with signs. Alice's node, known to hold a, isn't told.
    bob.pull_communities().await.unwrap();
    assert!(held(&bob, &a.blob).await, "a didn't come to Bob's node");
    let n = announced(&bob.community_diag().since(&b0));
    assert!(n.signs_announced >= 1, "{n:?}");
    assert_eq!(
        (
            n.files_announced,
            n.to_listeners,
            n.at_random,
            n.listeners_known
        ),
        (1, 2, 0, 2),
        "{n:?}"
    );
    assert_eq!(n.messages, 2, "{n:?}");

    // Charlie's node took both announcements, Alice's and Bob's, and
    // dropped neither as from a node it doesn't count. a comes to it
    // from Bob's: an announced source, asked before the author's node.
    charlie.pull_communities().await.unwrap();
    assert!(
        held(&charlie, &a.blob).await,
        "a didn't come to Charlie's node"
    );
    let d = charlie.community_diag().since(&c0);
    let n = announced(&d);
    assert_eq!((n.received, n.unknown_sender), (2, 0), "{n:?}");
    assert!(n.signs_announced >= 2, "{n:?}");
    assert_eq!(d.selection.announced.completed, 1, "{d:?}");
    osp_proto::clock::reset();
}
