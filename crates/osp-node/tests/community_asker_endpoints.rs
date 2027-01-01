//! Only a request for referrals makes a lead of the node that sent it, and
//! of that only what an introduction would make (ADR 0047, amended
//! 2026-12-23). The asker here is an endpoint the test runs,
//! which sends a real node whatever it's told to.
//!
//! Iris's node founded Gardeners and nobody else carries it yet: it has
//! nobody to pull from, so it is short of leads.
//!
//! What's shown:
//! - **What a pull sends makes no lead.** An endpoint asks Iris's node 100
//!   times for the community's records, for its founding record,
//!   whether it holds a file, its discussion, a thread and a path: what a
//!   node sends from a viewing endpoint, a visitor's among them (ADR
//!   0049, 6.4).
//!   Iris's node answers each, lists nobody and keeps nothing of the
//!   asker. One thing is kept, once: when its list of the community's
//!   posts was last read to the end, a time and no name (ADR 0049, 6.1:
//!   an author's node signs a placement only where one could be seen).
//! - **A request for referrals does,** once: the endpoint is a lead. The
//!   answer is the empty list, the same bytes as the answer to an endpoint
//!   that isn't taken.
//! - **Mallory's endpoints, which never answer a try.** One is taken at a
//!   time, each only after the last was tried, and 8 in the UTC day. The
//!   ninth isn't. Iris's node made 8 tries that day for it, and none
//!   served.
//! - **The next day** an asker is taken again.
//!
//! This file moves the test clock, so it holds one test.

use std::time::Duration;

use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr, endpoint::presets};
use osp_node::simnet::{self, Link, SimNet};
use osp_proto::{
    BlobHash, CommunityId, SecretKey,
    community::{COMMUNITY_ALPN, CommunityRequest, CommunityResponse, Scope},
    framing::{read_frame, write_frame},
};

#[path = "support/stand_in.rs"]
mod stand_in;
use stand_in::{found, start};

const HOUR: i64 = 60 * 60 * 1000;

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

/// An endpoint on `net` that accepts no connection, as a viewing endpoint
/// doesn't, or one of Mallory's that never answers.
async fn endpoint(net: &SimNet) -> Endpoint {
    let key = SecretKey::generate();
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .add_custom_transport(net.link(Link::default()).transport(key.public()))
        .secret_key(key)
        .bind()
        .await
        .unwrap()
}

/// `from` asks the node at `to` each of `requests` on one connection.
async fn ask(from: &Endpoint, to: EndpointId, requests: &[CommunityRequest]) -> Vec<Vec<u8>> {
    let addr = EndpointAddr::from_parts(to, [TransportAddr::Custom(simnet::addr(to))]);
    let conn = from.connect(addr, COMMUNITY_ALPN).await.unwrap();
    let mut answers = Vec::new();
    for request in requests {
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        write_frame(&mut send, request).await.unwrap();
        send.finish().unwrap();
        let answer: CommunityResponse = read_frame(&mut recv).await.unwrap();
        answers.push(serde_json::to_vec(&answer).unwrap());
    }
    conn.close(0u32.into(), b"done");
    answers
}

fn peers_request(community: CommunityId) -> CommunityRequest {
    CommunityRequest::Peers { community }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_request_for_referrals_makes_a_lead() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    // A try of an endpoint that accepts nothing waits this long, where a
    // built node waits 10 seconds.
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(1225);
    let iris = start(dir.path(), &net, "Iris").await;
    let iriss = iris.media_addr().await.unwrap().id;
    let jimmy = SecretKey::generate();
    let gardeners = found(&iris, "Gardeners", &[jimmy.public()]).await;
    iris.pull_communities().await.unwrap();
    let lists = || iris.community_peers(&gardeners).unwrap();
    let empty = serde_json::to_vec(&CommunityResponse::Peers { peers: Vec::new() }).unwrap();

    // What a pull sends, 100 times: answered, and nothing made of it.
    let viewer = endpoint(&net).await;
    let before = iris.community_table_rows().unwrap();
    let pull = [
        CommunityRequest::Ids {
            community: gardeners,
            scope: Scope::Content,
            after: 0,
            epoch: String::new(),
            since_ms: None,
        },
        CommunityRequest::Get {
            community: gardeners,
            ids: vec![gardeners.founding()],
        },
        CommunityRequest::Have {
            community: gardeners,
            blobs: vec![BlobHash::from_bytes([7; 32])],
        },
        // What a visitor's node, or a subscriber's that opens an older
        // thread, sends besides (ADR 0049, 6.4).
        CommunityRequest::Ids {
            community: gardeners,
            scope: Scope::Discussion,
            after: 0,
            epoch: String::new(),
            since_ms: None,
        },
        CommunityRequest::Thread {
            community: gardeners,
            thread: gardeners.founding(),
            after: 0,
        },
        CommunityRequest::Path {
            community: gardeners,
            record: gardeners.founding(),
        },
    ];
    for _ in 0..100 {
        assert_eq!(ask(&viewer, iriss, &pull).await.len(), 6);
    }
    assert_eq!(lists(), (Vec::new(), Vec::new()));
    // Two rows more, in all: when the list of posts was last read, and when
    // the list of replies was.
    let mut after = iris.community_table_rows().unwrap();
    for note in ["community_list_served", "community_talk_read"] {
        let read = after.iter_mut().find(|(table, _)| table == note).unwrap();
        assert_eq!(read.1, 1, "{note}");
        read.1 = 0;
    }
    assert_eq!(after, before);
    assert_eq!(iris.community_diag().anchors.askers, 0);

    // A request for referrals: the same endpoint is a lead, and is told
    // nothing of it.
    let taken = ask(&viewer, iriss, &[peers_request(gardeners)]).await;
    assert_eq!(taken, std::slice::from_ref(&empty));
    assert_eq!(lists(), (Vec::new(), vec![viewer.id()]));

    // Mallory's endpoints. While the first lead waits for its try, none is
    // taken, and the answer is the same bytes.
    let mut mallory = Vec::new();
    for _ in 0..9 {
        mallory.push(endpoint(&net).await);
    }
    let before = iris.community_table_rows().unwrap();
    for hers in &mallory {
        let answer = ask(hers, iriss, &[peers_request(gardeners)]).await;
        assert_eq!(answer, std::slice::from_ref(&empty));
    }
    assert_eq!(lists().1, [viewer.id()]);
    assert_eq!(iris.community_table_rows().unwrap(), before);

    // One is taken after each try: 8 strangers that day, the first lead
    // among them, and no more.
    for (i, hers) in mallory.iter().enumerate() {
        pass(3 * 60 * 1000);
        iris.pull_communities().await.unwrap();
        ask(hers, iriss, &[peers_request(gardeners)]).await;
        let on_list = lists().1.contains(&hers.id());
        assert_eq!(on_list, i < 7, "her endpoint {}", i + 1);
    }
    pass(3 * 60 * 1000);
    iris.pull_communities().await.unwrap();
    let diag = iris.community_diag();
    assert_eq!(diag.anchors.askers, 8, "{:?}", diag.anchors);
    assert_eq!(diag.anchors.askers_turned_away, 2, "{:?}", diag.anchors);
    assert_eq!((diag.tries.attempted, diag.tries.served), (8, 0));
    assert!(lists().0.is_empty());

    // The next UTC day an asker is taken again.
    pass(24 * HOUR);
    iris.pull_communities().await.unwrap();
    let honest = endpoint(&net).await;
    ask(&honest, iriss, &[peers_request(gardeners)]).await;
    assert!(lists().1.contains(&honest.id()));

    osp_node::community::set_network_wait(Duration::from_secs(10));
    osp_proto::clock::reset();
}
