//! The route community files are fetched by (ADR 0047, the route's
//! correction, 2026-12-14). Kim's node fetches a community's files from
//! viewing endpoints, never from its media endpoint, whose binding her
//! public ID signed: automatic distribution's, which its pulls from that
//! node share, and for the files she opened, others. What comes is still
//! its own work: the nodes that sent it are noted as before. With
//! `SimSettings::community_fetch_from_media`, the control of the
//! correction's cost, a node fetches from its media endpoint as before.
//!
//! That the node sending sees the viewing endpoint, not the media endpoint,
//! is the store's test (`a_leased_route_connects_from_a_viewing_endpoint_of_its_kind`).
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
};

const HOUR: Duration = Duration::from_secs(60 * 60);

async fn start(root: &Path, net: &SimNet, name: &str, sim: SimSettings) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_standing_events: true,
        ..sim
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

/// The nodes that sent `blob` whole to `node`, by the endpoint each was
/// reached at, as its events since the last look say.
fn sent_by(node: &Node, blob: &BlobHash) -> Vec<EndpointId> {
    node.take_standing_events()
        .into_iter()
        .filter_map(|l| match l.event {
            StandingEvent::FileDone {
                blob: b, sources, ..
            } if b == *blob => Some(sources.into_iter().map(|(e, _)| e)),
            _ => None,
        })
        .flatten()
        .collect()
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
            osp_proto::clock::advance(HOUR);
            return;
        }
    }
    panic!("the nodes didn't all become each other's peers");
}

/// Alice posts a, and Kim's node fetches it on its own through automatic
/// distribution's viewing endpoint; Alice's node is noted as having sent
/// it. Dan's node, the control, fetches a from its media endpoint, leasing
/// nothing. Alice posts b and Kim opens it: her node fetches it through a
/// viewing endpoint for the files she opened, made for it.
#[tokio::test(flavor = "multi_thread")]
async fn kims_node_fetches_community_files_through_viewing_endpoints_of_their_kind() {
    osp_proto::clock::reset();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(21);
    let alice = start(root, &net, "Alice", SimSettings::default()).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let kim = start(root, &net, "Kim", SimSettings::default()).await;
    let control = SimSettings {
        community_fetch_from_media: true,
        ..SimSettings::default()
    };
    let dan = start(root, &net, "Dan", control).await;
    for n in [&kim, &dan] {
        n.subscribe_community(&id, Some(alices)).await.unwrap();
    }
    mesh(&id, &[&alice, &kim, &dan]).await;
    kim.take_standing_events();

    // 1. Kim's node fetches a on its own, from Alice's node, which is
    // noted as having sent it.
    let (k0, d0) = (kim.community_diag(), dan.community_diag());
    let a = post(&alice, &id, root, "a").await;
    alice.pull_communities().await.unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &a.blob).await, "a didn't come to Kim's node");
    let k1 = kim.community_diag();
    let r = k1.since(&k0).route;
    assert!(r.leased_automatic >= 1, "{r:?}");
    assert_eq!((r.leased_opened, r.failed), (0, 0), "{r:?}");
    assert_eq!(sent_by(&kim, &a.blob), vec![alices]);

    // 2. Dan's node, the control, fetches it from its media endpoint.
    dan.pull_communities().await.unwrap();
    assert!(held(&dan, &a.blob).await, "a didn't come to Dan's node");
    let r = dan.community_diag().since(&d0).route;
    assert_eq!(
        (r.asked, r.leased_automatic, r.leased_opened),
        (0, 0, 0),
        "{r:?}"
    );

    // 3. Alice posts b, and Kim opens it as its record comes: it comes
    // through a viewing endpoint for the files she opened, made for it.
    let b = post(&alice, &id, root, "b").await;
    alice.pull_communities().await.unwrap();
    kim.open_community_file(&id, &b.blob).unwrap();
    kim.pull_communities().await.unwrap();
    assert!(held(&kim, &b.blob).await, "b didn't come");
    let k2 = kim.community_diag();
    let r = k2.since(&k1).route;
    assert_eq!(
        (r.leased_automatic, r.leased_opened, r.failed),
        (0, 1, 0),
        "{r:?}"
    );
    assert_eq!(k2.since(&k1).distribution.opened_done, 1);
    assert!(
        k2.route.endpoints_made > k1.route.endpoints_made,
        "no viewing endpoint was made for the opened file: {r:?}"
    );
    assert_eq!(sent_by(&kim, &b.blob), vec![alices]);
    osp_proto::clock::reset();
}
