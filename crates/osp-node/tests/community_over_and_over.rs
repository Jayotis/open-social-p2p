//! Subscribing and unsubscribing over and over, in a community with a peer
//! (ADR 0047 §4.1; the measured run's part 6, "over and over"). Nothing of
//! the community builds up on Kim's node, its database stays the size it
//! was, and the other subscriber's peer table never has more than the one
//! entry for her node.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityId,
    rpc::{ClientRequest, ClientResponse},
};

const MB: u64 = 1 << 20;
/// The mark's 200 cycles, a minute apart.
const CYCLES: usize = 200;
/// Alice's notes, which Kim's node pulls again in every cycle.
const NOTES: usize = 30;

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

/// The size of `node`'s database, in bytes: what its status answer counts
/// as space, less its files.
async fn database_bytes(node: &Node) -> u64 {
    match node.handle(ClientRequest::Status).await {
        ClientResponse::Status(status) => {
            status.space_bytes - status.storage.iter().map(|s| s.bytes).sum::<u64>()
        }
        other => panic!("{other:?}"),
    }
}

async fn unsubscribe(node: &Node, community: CommunityId) {
    let answer = node
        .handle(ClientRequest::CommunityUnsubscribe { community })
        .await;
    assert!(matches!(answer, ClientResponse::Ok), "{answer:?}");
}

/// The rows of the community table `name`.
fn rows(tables: &[(String, u64)], name: &str) -> u64 {
    tables
        .iter()
        .find(|(table, _)| table == name)
        .map(|(_, rows)| *rows)
        .unwrap_or_else(|| panic!("no table {name}"))
}

/// Alice's node founds Gardeners and posts 30 notes. Kim's node subscribes
/// through it, pulls the community, and unsubscribes, 200 times, a minute
/// apart. Each time, its peer entries go with the subscription.
///
/// After the last cycle, as after the first: the records it keeps, the
/// tombstones, the records waiting and the peer entries are the same in
/// number, and the database is at most 1 MiB larger. Between the 100th
/// cycle and the last, no community table has gained or lost a row, so
/// nothing builds up cycle by cycle. Alice's node has one peer entry, for
/// Kim's node, and none for any other endpoint of hers.
#[tokio::test(flavor = "multi_thread")]
async fn two_hundred_subscriptions_with_a_peer_leave_nothing_that_builds_up() {
    // Midday, so the 200 minutes cross no UTC midnight and the node's
    // daily counts all fall in one day.
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(97);
    let alice = start(dir.path(), &net, "Alice").await;
    let ClientResponse::Community { id } = alice
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alice.identity()],
        })
        .await
    else {
        panic!("no community made");
    };
    for i in 0..NOTES {
        alice
            .post_community_note(&id, &format!("Note {i}"), Vec::new())
            .unwrap();
    }
    let alices = media(&alice).await;
    let kim = start(dir.path(), &net, "Kim").await;
    let kims = media(&kim).await;

    let mut after_first = None;
    let mut after_hundredth = None;
    for cycle in 1..=CYCLES {
        kim.subscribe_community(&id, Some(alices)).await.unwrap();
        kim.pull_communities().await.unwrap();
        if cycle <= 3 {
            // Alice's node comes to know Kim's as a peer.
            alice.pull_communities().await.unwrap();
        }
        if cycle == 1 || cycle == CYCLES {
            // The cycle is a real one: Kim's node has its peer and the notes.
            let (reachable, potential) = kim.community_peers(&id).unwrap();
            assert!(
                reachable.contains(&alices) || potential.contains(&alices),
                "cycle {cycle}: Kim's node has no peer"
            );
            let live = kim.community_live(&id).unwrap().len();
            assert!(live >= NOTES, "cycle {cycle}: {live} records came");
        }

        unsubscribe(&kim, id).await;
        let (reachable, potential) = kim.community_peers(&id).unwrap();
        assert!(
            reachable.is_empty() && potential.is_empty(),
            "cycle {cycle}: peer entries stayed: {reachable:?} {potential:?}"
        );
        assert!(kim.community_subscriptions().unwrap().is_empty());
        if cycle == 1 {
            after_first = Some((
                kim.community_table_rows().unwrap(),
                database_bytes(&kim).await,
            ));
        }
        if cycle == CYCLES / 2 {
            after_hundredth = Some(kim.community_table_rows().unwrap());
        }
        osp_proto::clock::advance(Duration::from_secs(60));
    }
    let (first, first_bytes) = after_first.unwrap();
    let hundredth = after_hundredth.unwrap();
    let last = kim.community_table_rows().unwrap();
    let last_bytes = database_bytes(&kim).await;

    // The mark's counts, after the first cycle and after the last: records
    // kept, tombstones, records waiting, peer entries.
    for table in [
        "community_records",
        "community_tombstones",
        "community_pending",
        "community_pending_links",
        "community_peers",
    ] {
        assert_eq!(
            rows(&first, table),
            rows(&last, table),
            "{table}: rows after the first cycle and after the last"
        );
    }
    // What stays is the remains of one unsubscription: the founding record,
    // and Kim's own declaration and withdrawal at most.
    let kept = rows(&last, "community_records");
    assert!((1..=3).contains(&kept), "{kept} records kept");
    assert_eq!(rows(&last, "community_peers"), 0);

    // Nothing builds up cycle by cycle, in any community table.
    let changed: Vec<_> = hundredth
        .iter()
        .zip(&last)
        .filter(|(then, now)| then != now)
        .collect();
    assert!(
        changed.is_empty(),
        "community tables after the 100th cycle and after the last: {changed:?}"
    );

    // The database file may grow only by SQLite's own bounded overhead.
    assert!(
        last_bytes <= first_bytes + MB,
        "the database grew from {first_bytes} to {last_bytes} bytes"
    );

    // Alice's node has one entry for Kim's node, and none for any other
    // endpoint of hers: her pulls come from viewing endpoints, which are
    // nobody's peers.
    let (reachable, potential) = alice.community_peers(&id).unwrap();
    let all: Vec<EndpointId> = reachable.into_iter().chain(potential).collect();
    assert_eq!(all, vec![kims], "Alice's node's peers");
    osp_proto::clock::reset();
}
