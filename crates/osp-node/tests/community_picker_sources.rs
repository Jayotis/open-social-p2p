//! What picks a round's files judges a new post's sources as its fetch
//! does (ADR 0047, amended 2026-12-18).
//!
//! A node fetches at most 2 files a round, the files its owner opened
//! first. A new post's file comes only from peers known to hold it and,
//! last, from its authors' nodes. What picked the files counted any peer
//! not known to lack one as a source. So a file whose author's node
//! couldn't be asked, and that no peer was known to hold, was picked, found
//! no source in its fetch, began no wait, and was picked again the next
//! round. Two such files the owner had opened took both places, and the
//! node fetched nothing else: in part 8's outage runs of 2026-12-17, other
//! authors' posts waited up to 147 minutes for it.
//!
//! Here Alice's node goes away. Kim has opened three of her files, x, y1
//! and y2, that only her node holds:
//!
//! - **x** was asked about of Bob's node, which doesn't hold it. That takes
//!   Bob's node's turn for the hour, so it's asked nothing of y1 and y2,
//!   opened later: nothing is known of its copies of them, as of most
//!   peers' in a community of any size.
//! - **Each file is tried once** at Alice's node, which can't be reached,
//!   so her node isn't asked for it again for 2 hours.
//! - **Then Bob posts z.** In Kim's node's next round, x, y1 and y2 are
//!   passed over, as no fetch would have a source for them, and z takes a
//!   place and comes from Bob's node. Before the correction y1 and y2 took
//!   both places and z waited.
//! - **Alice's node is back.** Once its 2 hours are over, x, y1 and y2 are
//!   picked again and come from it: passing a file over starts no wait and
//!   leaves nothing stuck.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDecision, PassedWhy, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, ObjectId,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const HOUR: Duration = Duration::from_secs(60 * 60);
const MINUTE: Duration = Duration::from_secs(60);

async fn start(root: &Path, net: &SimNet, name: &str, sim: SimSettings) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..sim
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `node` posts a note with a file of 64 KiB no other file shares: the
/// note, and its file.
async fn post(
    node: &Node,
    id: &CommunityId,
    root: &Path,
    name: &str,
) -> (ObjectId, CommunityMedia) {
    let path = root.join(name);
    let mut bytes = vec![0; 64 << 10];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    let file = node.import_community_file(id, &path).await.unwrap();
    let note = node.post_community_note(id, name, vec![file]).unwrap();
    (note, file)
}

/// `to` gets `from`'s `note` as a pull would bring it, without a round.
fn give(to: &Node, from: &Node, note: &ObjectId) {
    let obj = from.community_record(note).unwrap().unwrap();
    assert!(matches!(
        to.receive_community(&obj, None).unwrap(),
        Received::Stored { .. }
    ));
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
            // The hour's turns and any busy delays start afresh.
            osp_proto::clock::advance(HOUR);
            return;
        }
    }
    panic!("the nodes didn't all become each other's peers");
}

/// What `node` decided since it was last asked: the files it picked to
/// fetch, and those it passed over as nothing could send them.
fn decided(node: &Node) -> (Vec<BlobHash>, Vec<BlobHash>) {
    let (mut picked, mut no_source) = (Vec::new(), Vec::new());
    for d in node.take_community_decisions() {
        match d {
            CommunityDecision::Fetch { blob, .. } => picked.push(blob),
            CommunityDecision::Passed {
                blob,
                why: PassedWhy::NoSource,
                ..
            } => no_source.push(blob),
            _ => {}
        }
    }
    (picked, no_source)
}

#[tokio::test(flavor = "multi_thread")]
async fn files_no_fetch_has_a_source_for_leave_their_places_to_one_that_has() {
    osp_proto::clock::reset();
    // Alice's node is cut off below: it isn't waited for long.
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(57);
    let alice = start(root, &net, "Alice", SimSettings::default()).await;
    let bob = start(root, &net, "Bob", SimSettings::default()).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity(), bob.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    // Kim's node keeps what it picked and passed over, and its first fill
    // ends at its first round, so it asks no peer anything.
    let kim = start(
        root,
        &net,
        "Kim",
        SimSettings {
            record_community_decisions: true,
            record_passed: true,
            community_fill_for: Duration::ZERO,
            ..SimSettings::default()
        },
    )
    .await;
    for n in [&bob, &kim] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &bob, &kim]).await;
    assert!(kim.community_fill_ended(&id).unwrap().is_some());

    // With every place free, a file Bob posts comes in Kim's node's next
    // round: his node announces it, hers pulls his records and fetches it.
    let (_, z0) = post(&bob, &id, root, "z0").await;
    bob.pull_communities().await.unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &z0.blob).await, "z0 didn't come in one round");

    // Alice posts x, y1 and y2, and her node goes away. Nobody else has
    // the notes or the files.
    let (x_note, x) = post(&alice, &id, root, "x").await;
    let (y1_note, y1) = post(&alice, &id, root, "y1").await;
    let (y2_note, y2) = post(&alice, &id, root, "y2").await;
    assert!(net.set_online(alices, false));

    // Kim opens x. Her node asks Bob's about it, which doesn't hold it,
    // then tries Alice's, which can't be reached.
    give(&kim, &alice, &x_note);
    kim.open_community_file(&id, &x.blob).unwrap();
    let k0 = kim.community_diag();
    kim.pull_communities().await.unwrap();
    let n = kim.community_diag().since(&k0).announcements;
    assert_eq!(
        (n.opened_questions, n.opened_files_asked, n.opened_not_held),
        (1, 1, 1),
        "{n:?}"
    );
    assert!(!held(&kim, &x.blob).await);

    // 17 minutes on, x's own wait is over. Kim opens y1 and y2. Bob's
    // node's turn for the hour is taken, so it's asked nothing about them.
    // Each is tried at Alice's node, which can't be reached.
    osp_proto::clock::advance(17 * MINUTE);
    give(&kim, &alice, &y1_note);
    give(&kim, &alice, &y2_note);
    kim.open_community_file(&id, &y1.blob).unwrap();
    kim.open_community_file(&id, &y2.blob).unwrap();
    kim.take_community_decisions();
    kim.pull_communities().await.unwrap();
    let (picked, _) = decided(&kim);
    assert_eq!(picked, [y1.blob, y2.blob], "what the second round picked");
    assert!(!held(&kim, &y1.blob).await && !held(&kim, &y2.blob).await);

    // 17 minutes on again, their own waits are over, and Alice's node
    // isn't asked for any of the three for 2 hours from its try. Bob
    // posts z, and his node announces it.
    osp_proto::clock::advance(17 * MINUTE);
    let (_, z) = post(&bob, &id, root, "z").await;
    bob.pull_communities().await.unwrap();
    kim.take_community_decisions();
    kim.pull_communities().await.unwrap();
    let (picked, no_source) = decided(&kim);
    // Nothing is known of Bob's node's copies of y1 and y2: it was asked
    // once about an opened file, x alone, and no recovery answer said
    // "not held". Recovery may ask about z, when its record comes before
    // Bob's node's announcement is counted: it never asks about a file
    // the owner opened.
    let n = kim.community_diag().since(&k0).announcements;
    assert_eq!(
        (
            n.opened_questions,
            n.opened_files_asked,
            n.recovery_not_held
        ),
        (1, 1, 0),
        "{n:?}"
    );
    // The three are passed over, as no fetch would have a source for
    // them, and z takes a place.
    for (name, f) in [("x", &x), ("y1", &y1), ("y2", &y2)] {
        assert!(
            no_source.contains(&f.blob),
            "{name} wasn't passed over for want of a source"
        );
        assert!(!picked.contains(&f.blob), "{name} took a place");
    }
    assert_eq!(picked, [z.blob], "what the third round picked");
    assert!(
        held(&kim, &z.blob).await,
        "z waited behind files with no source"
    );

    // Alice's node is back. Her node's 2 hours over, the three are picked
    // again and come from it: passing them over left nothing stuck.
    assert!(net.set_online(alices, true));
    osp_proto::clock::advance(2 * HOUR);
    for _ in 0..6 {
        kim.pull_communities().await.unwrap();
        let mut all = true;
        for f in [&x, &y1, &y2] {
            all &= held(&kim, &f.blob).await;
        }
        if all {
            break;
        }
        osp_proto::clock::advance(20 * MINUTE);
    }
    for (name, f) in [("x", &x), ("y1", &y1), ("y2", &y2)] {
        assert!(
            held(&kim, &f.blob).await,
            "{name} didn't come once Alice was back"
        );
    }
    osp_proto::clock::reset();
}
