//! The time a round spends on questions about the files the owner opened
//! (ADR 0047, amended 2026-12-17): at most 10 seconds, for every community
//! together, so the questions never hold up the other communities or the
//! fetches for long.
//!
//! Kim's node carries two communities, and she opens a file in each that
//! only Alice's node holds. Bob's and Dan's nodes take 6 seconds over any
//! question about the files they hold (a wait this test sets, on every
//! node in its process). In her node's next round:
//!
//! - the first community's first question is answered after 6 seconds:
//!   the peer doesn't hold the file;
//! - its second question has the 4 seconds left, and is cut short;
//! - the second community has no time left, and asks nobody;
//! - both files still come in that round, from Alice's node.
//!
//! With 10 seconds for each community, the second would have asked both
//! peers too, and the round would have taken 20 seconds.
//!
//! This file moves the test clock and slows every node's answers, so it
//! holds one test.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const HOUR: Duration = Duration::from_secs(60 * 60);
/// What Bob's and Dan's nodes take over a `have`: more than half the
/// round's 10 seconds, so the second question can't be answered in them.
const ANSWER_AFTER: Duration = Duration::from_secs(6);
/// The round's time for these questions (`OPENED_TIME`).
const OPENED_TIME: Duration = Duration::from_secs(10);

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

/// Alice posts a note in `id` with a file of 64 KiB named `name`, and
/// Kim's node gets the note as a pull would bring it, without a round.
async fn post_seen(
    alice: &Node,
    kim: &Node,
    id: &CommunityId,
    root: &Path,
    name: &str,
) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; 64 << 10];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    let file = alice.import_community_file(id, &path).await.unwrap();
    let note = alice.post_community_note(id, name, vec![file]).unwrap();
    let obj = alice.community_record(&note).unwrap().unwrap();
    assert!(matches!(
        kim.receive_community(&obj, None).unwrap(),
        Received::Stored { .. }
    ));
    file
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

/// Rounds an hour apart until every node has each other as a reachable
/// peer in each of `ids`. The first posts a note without files in each
/// every round, so each pull brings a record and the nodes introduce
/// themselves and ask for referrals.
async fn mesh(ids: &[CommunityId], nodes: &[&Node]) {
    let mut all = Vec::new();
    for n in nodes {
        all.push(media(n).await);
    }
    for _ in 0..40 {
        for id in ids {
            nodes[0]
                .post_community_note(id, "hello", Vec::new())
                .unwrap();
        }
        osp_proto::clock::advance(HOUR);
        for n in nodes {
            n.pull_communities().await.unwrap();
        }
        let mut full = true;
        for id in ids {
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
        }
        if full {
            // The hour's turns and any busy delays start afresh.
            osp_proto::clock::advance(HOUR);
            return;
        }
    }
    panic!("the nodes didn't all become each other's peers");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_time_for_questions_about_opened_files_is_one_for_every_community() {
    osp_proto::clock::reset();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(55);
    let alice = start(root, &net, "Alice", SimSettings::default()).await;
    let mut ids = Vec::new();
    for name in ["Gardeners", "Bakers"] {
        let found = ClientRequest::CommunityFixture {
            name: name.into(),
            members: vec![alice.identity()],
        };
        let ClientResponse::Community { id } = alice.handle(found).await else {
            panic!("no community");
        };
        ids.push(id);
    }
    assert_ne!(ids[0], ids[1]);
    let alices = media(&alice).await;
    let bob = start(root, &net, "Bob", SimSettings::default()).await;
    let dan = start(root, &net, "Dan", SimSettings::default()).await;
    // Kim's first fills end at their first round, so they ask no peer
    // anything: every `have` her node sends below is about an opened file.
    let kim = start(
        root,
        &net,
        "Kim",
        SimSettings {
            community_fill_for: Duration::ZERO,
            ..SimSettings::default()
        },
    )
    .await;
    for n in [&bob, &dan, &kim] {
        for id in &ids {
            n.subscribe_community(id, Some(alices)).await.unwrap();
        }
    }
    mesh(&ids, &[&alice, &bob, &dan, &kim]).await;
    for id in &ids {
        assert!(kim.community_fill_ended(id).unwrap().is_some());
    }

    // A file in each community that only Alice's node holds: Bob's and
    // Dan's nodes run no round after the posts, so they have neither the
    // notes nor the files.
    let a = post_seen(&alice, &kim, &ids[0], root, "a").await;
    let b = post_seen(&alice, &kim, &ids[1], root, "b").await;
    kim.open_community_file(&ids[0], &a.blob).unwrap();
    kim.open_community_file(&ids[1], &b.blob).unwrap();
    let k0 = kim.community_diag();
    let t0 = alice.community_traffic();

    osp_node::community::set_have_answer_delay(ANSWER_AFTER);
    let began = Instant::now();
    kim.pull_communities().await.unwrap();
    let took = began.elapsed();
    osp_node::community::set_have_answer_delay(Duration::ZERO);

    // Two questions, both in the community whose turn came first: one
    // answered no after 6 seconds, one cut short at 10. The other
    // community asked nobody, and both ran out of time.
    let got = kim.community_diag().since(&k0);
    let n = got.announcements;
    assert_eq!(
        (
            n.opened_questions,
            n.opened_files_asked,
            n.opened_held,
            n.opened_not_held,
            n.opened_failed,
        ),
        (2, 2, 0, 1, 1),
        "{n:?}"
    );
    assert_eq!((n.opened_out_of_time, n.opened_unasked), (2, 0), "{n:?}");
    // The questions took the round's 10 seconds and no more: less than
    // the 20 that 10 for each community would have come to.
    assert!(took >= OPENED_TIME, "the round took {took:?}");
    assert!(took < 2 * OPENED_TIME, "the round took {took:?}");

    // The fetches weren't held up past that round: both files came in it,
    // from Alice's node, which was asked nothing.
    assert!(held(&kim, &a.blob).await, "a didn't come");
    assert!(held(&kim, &b.blob).await, "b didn't come");
    assert_eq!(got.selection.author.completed, 2, "{:?}", got.selection);
    let d = got.distribution;
    assert_eq!(
        (d.opened_from_authors, d.opened_from_others),
        (2, 0),
        "{d:?}"
    );
    assert_eq!(
        alice.community_traffic().since(&t0).haves,
        0,
        "Alice's node was asked"
    );
    osp_proto::clock::reset();
}
