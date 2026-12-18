//! Work credited for a community's file (ADR 0048 §5.1), as files travel
//! since ADR 0047's amendments of 2026-12-13 and 14: fetched through a
//! viewing endpoint, and from another subscriber's node when the author's
//! isn't there. The standing run (ADR 0048 §5.6) counts a whole file
//! served as a qualifying day, and its tests of crediting served records
//! only.
//!
//! Alice posts a file. Bob's node takes it from hers: her own post's
//! file, which earns her nothing. Jo's node subscribes through Bob's with
//! its disk under the floor, so the records come on the first day and the
//! file doesn't. The next day Alice's node is off and Jo's disk has room:
//! the file comes from Bob's node, and that alone is a day of Bob's work
//! at Jo's node.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::StandingEvent,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
    work::day_of,
};

const HOUR: Duration = Duration::from_secs(60 * 60);

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_standing_events: true,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `node` posts a note with a file of 64 KiB no other file shares.
async fn post(node: &Node, id: &CommunityId, root: &Path, name: &str) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; 64 << 10];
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

/// What `node`'s events since the last look say of fetching `blob`: the
/// peers each try could ask, when the node didn't hold it; and for each
/// time it came whole, the endpoints that sent it and the authors of the
/// records naming it.
#[derive(Default)]
struct Fetched {
    asked: Vec<Vec<EndpointId>>,
    done: Vec<(Vec<EndpointId>, Vec<iroh::PublicKey>)>,
}

fn fetched(node: &Node, blob: &BlobHash) -> Fetched {
    let mut f = Fetched::default();
    for l in node.take_standing_events() {
        match l.event {
            StandingEvent::FileAsked {
                blob: b,
                held_before: false,
                peers,
                ..
            } if b == *blob => f.asked.push(peers),
            StandingEvent::FileDone {
                blob: b,
                sources,
                authors,
                ..
            } if b == *blob => f
                .done
                .push((sources.into_iter().map(|(e, _)| e).collect(), authors)),
            _ => {}
        }
    }
    f
}

/// The days `node` credits `worker` with in `community`.
fn days(node: &Node, community: &CommunityId, worker: &iroh::PublicKey) -> Vec<i64> {
    node.community_work_rows(community, worker)
        .unwrap()
        .into_iter()
        .map(|(day, _)| day)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_another_subscribers_node_serves_is_a_days_work() {
    // Work counts UTC days: run from a midday, so no midnight comes between
    // the days it moves to.
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(98);
    let alice = start(root, &net, "Alice").await;
    let author = alice.identity();
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![author],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };

    // Bob's node takes Alice's post and its file from her node: her own,
    // which earns her nothing.
    let bob = start(root, &net, "Bob").await;
    bob.subscribe_community(&id, Some(media(&alice).await))
        .await
        .unwrap();
    let a = post(&alice, &id, root, "a").await;
    for _ in 0..3 {
        bob.pull_communities().await.unwrap();
        if held(&bob, &a.blob).await {
            break;
        }
    }
    assert!(held(&bob, &a.blob).await, "a didn't come to Bob's node");
    assert_eq!(
        days(&bob, &id, &author),
        Vec::<i64>::new(),
        "Alice's node served only what she wrote"
    );

    // Jo's node subscribes through Bob's, its disk under the floor: the
    // records come, served by Bob's node, and the file doesn't.
    let jo = start(root, &net, "Jo").await;
    jo.set_community_disk_floor(u64::MAX);
    jo.subscribe_community(&id, Some(media(&bob).await))
        .await
        .unwrap();
    jo.pull_communities().await.unwrap();
    let first_day = day_of(osp_proto::clock::now_ms());
    assert_eq!(
        days(&jo, &id, &bob.identity()),
        [first_day],
        "Bob's node served Jo's node Alice's records"
    );
    assert!(!held(&jo, &a.blob).await, "a came under the disk floor");

    // The next day Alice's node is off, and Jo's disk has room: the file
    // comes from Bob's node.
    alice.shutdown().await.unwrap();
    osp_proto::clock::advance(Duration::from_secs(24 * 60 * 60 + 60));
    let second_day = day_of(osp_proto::clock::now_ms());
    jo.take_standing_events();
    jo.set_community_disk_floor(0);
    for _ in 0..8 {
        jo.pull_communities().await.unwrap();
        if held(&jo, &a.blob).await {
            break;
        }
        osp_proto::clock::advance(HOUR);
    }
    assert!(held(&jo, &a.blob).await, "a didn't come from Bob's node");
    // The standing event log (ADR 0048 §5.6), which the measured run's
    // judge reads: the fetch, of a file not held before, with peers to ask;
    // and the file done, sent by Bob's node, noted by the endpoint it was
    // reached at, with Alice as the author of what names it.
    let log = fetched(&jo, &a.blob);
    assert!(
        log.asked.iter().any(|peers| !peers.is_empty()),
        "no fetch with a peer to ask was logged"
    );
    assert_eq!(
        log.done,
        vec![(vec![media(&bob).await], vec![author])],
        "Bob's node sent it whole, once, and Alice wrote what names it"
    );
    // Its next round asks that endpoint whose work the day's was, if the
    // one that fetched the file hadn't yet.
    jo.pull_communities().await.unwrap();
    assert_eq!(
        days(&jo, &id, &bob.identity()),
        [first_day, second_day],
        "the file Bob's node served is a day of Bob's work"
    );
    assert_eq!(
        days(&jo, &id, &author),
        Vec::<i64>::new(),
        "and nobody else's"
    );
}
