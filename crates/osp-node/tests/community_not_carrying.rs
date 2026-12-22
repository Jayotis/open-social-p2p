//! A peer that unsubscribes is asked 3 more times and left alone (ADR 0047,
//! amended 2026-12-22, part 2), with real nodes on the simulated network.
//!
//! Kim's node pulls Gardeners from Alice's, Bob's and Carol's. Bob
//! unsubscribes: his node answers, and has nothing of Gardeners to give.
//! Until his daily check falls due Kim's node goes on pulling from him.
//! That check brings an answer without the founding record, and from then
//! he's asked for that record alone, 1, 3 and 7 days later, and leaves the
//! list on the third. Meanwhile he's told of no file and not named to Dave,
//! who joins through Kim. Before, he was asked at every pull for 14 days.
//! When he subscribes again he introduces himself, and is a peer again.
//! Files are `community_not_carrying_files`.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::CommunityDecision,
    simnet::{Link, SimNet},
};
use osp_proto::{
    clock::now_ms,
    rpc::{ClientRequest, ClientResponse},
};

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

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

fn pass(ms: i64) {
    osp_proto::clock::advance(Duration::from_millis(ms as u64));
}

async fn round(node: &Node) {
    node.pull_communities().await.unwrap();
}

/// When `kim`'s node pulled from `peer`, or asked it for the founding
/// record, since the last look.
fn pulls(kim: &Node, peer: EndpointId) -> Vec<i64> {
    kim.take_community_decisions()
        .into_iter()
        .filter_map(|d| match d {
            CommunityDecision::Pulled { peer: p, at_ms, .. } if p == peer => Some(at_ms),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_that_unsubscribes_is_asked_three_times_more_and_left_alone() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(109);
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
            members: vec![alice.identity(), carol.identity(), kim.identity()],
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
    for _ in 0..2 {
        round(&kim).await;
    }
    let reachable = || kim.community_peers(&id).unwrap().0;
    for peer in [alices, bobs, carols] {
        assert!(reachable().contains(&peer));
    }
    pulls(&kim, bobs);

    // Bob unsubscribes. For the rest of the day his node is pulled from as
    // before: nothing says he's gone but that nothing comes.
    ok(&bob, ClientRequest::CommunityUnsubscribe { community: id }).await;
    for _ in 0..3 {
        pass(6 * HOUR);
        round(&kim).await;
    }
    assert_eq!(pulls(&kim, bobs).len(), 3);
    assert!(kim.community_not_carrying(&id).unwrap().is_empty());

    // His daily check: the sign.
    pass(6 * HOUR + MINUTE);
    round(&kim).await;
    let sign = pulls(&kim, bobs);
    assert_eq!(sign.len(), 1);
    let sign = sign[0];
    let due = kim.community_not_carrying(&id).unwrap()[0].2;
    assert_eq!(kim.community_not_carrying(&id).unwrap(), [(bobs, 0, due)]);
    assert!((due - sign - DAY).abs() < MINUTE);
    let bob_before = bob.community_diag();

    // He's told of no file: Kim's own new one goes to the others.
    let told = |n: &Node| n.community_diag().announcements.received;
    let told_before = [&alice, &carol].map(told);
    let path = root.join("beans");
    std::fs::write(&path, "beans".repeat(1000)).unwrap();
    let beans = kim.import_community_file(&id, &path).await.unwrap();
    kim.post_community_note(&id, "beans", vec![beans]).unwrap();
    round(&kim).await;
    assert_eq!([&alice, &carol].map(told), told_before.map(|n| n + 1));

    // He's named to nobody: Dave joins through Kim, and hears of the others.
    let dave = start(root, &net, "Dave").await;
    dave.subscribe_community(&id, Some(kims)).await.unwrap();
    round(&dave).await;
    round(&kim).await;
    pass(HOUR + MINUTE);
    // Something new for Dave's pull, after which he asks again.
    kim.post_community_note(&id, "peas", Vec::new()).unwrap();
    round(&dave).await;
    let (known, mut named) = dave.community_peers(&id).unwrap();
    assert_eq!(known, [kims]);
    named.sort();
    let mut others = [alices, carols];
    others.sort();
    assert_eq!(named, others, "Bob isn't named");

    // Kim's node goes on pulling, 4 times a day, and asks him 3 times more:
    // 1, 3 and 7 days after the sign, each at the first round once it's
    // due. He's on the list until the third.
    assert_eq!(pulls(&kim, bobs), [0; 0]);
    let mut asks = Vec::new();
    while now_ms() < sign + 10 * DAY {
        pass(6 * HOUR);
        round(&kim).await;
        asks.extend(pulls(&kim, bobs));
        assert_eq!(reachable().contains(&bobs), asks.len() < 3, "{asks:?}");
    }
    assert_eq!(asks.len(), 3, "{asks:?}");
    let mut from = sign;
    for (at, days) in asks.iter().zip([1, 2, 4]) {
        let late = at - (from + days * DAY);
        assert!((-MINUTE..7 * HOUR).contains(&late), "{asks:?}");
        from = *at;
    }
    let n = kim.community_diag().not_carrying;
    assert_eq!(
        (n.signs, n.rechecks, n.counted, n.left, n.returned),
        (1, 3, 3, 1, 0)
    );
    // Nothing else reached his node: no announcement, no introduction, no
    // question about files.
    let bob_after = bob.community_diag();
    assert_eq!(bob_after.announcements, bob_before.announcements);
    assert_eq!(bob_after.introductions, bob_before.introductions);

    // Bob subscribes again, through Kim. His node introduces itself, and is
    // tried as any newcomer's is.
    bob.subscribe_community(&id, Some(kims)).await.unwrap();
    round(&bob).await;
    assert!(kim.community_peers(&id).unwrap().1.contains(&bobs));
    round(&kim).await;
    assert!(reachable().contains(&bobs));
    assert!(kim.community_not_carrying(&id).unwrap().is_empty());
    osp_proto::clock::reset();
}
