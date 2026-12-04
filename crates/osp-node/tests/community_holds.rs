//! Community holds on the simulated network (ADR 0047 §4.3): a community's
//! files travel to its subscribers, stop with a paused subscription, and go
//! with their records or the subscription, leaving other holds.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{CommunityDelete, CommunityMedia, FixtureFounding, FixtureNote},
    rpc::{ClientRequest, ClientResponse},
};

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn start(root: &Path, net: &SimNet, name: &str, link: Link) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(link)),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
    let published = osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64);
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published,
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

fn founding(by: &SecretKey, name: &str) -> (SignedObject, CommunityId) {
    let founded = sign(
        by,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: name.into(),
            members: vec![by.public()],
            rules: String::new(),
        }),
    );
    let id = CommunityId::of_founding(founded.id());
    (founded, id)
}

fn note(
    by: &SecretKey,
    community: CommunityId,
    text: &str,
    media: &[CommunityMedia],
) -> SignedObject {
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: text.into(),
        media: media.to_vec(),
    });
    sign(by, Some(community), body)
}

fn write(node: &Node, obj: &SignedObject) {
    assert!(matches!(
        node.receive_community(obj, None).unwrap(),
        Received::Stored { .. }
    ));
}

/// `mb` megabytes no other file shares.
fn some_file(dir: &Path, name: &str, mb: usize) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0; mb << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    path
}

async fn ok(node: &Node, req: ClientRequest) {
    let resp = node.handle(req).await;
    assert!(matches!(resp, ClientResponse::Ok), "{resp:?}");
}

/// Alice's node founds Gardeners and Birders, and posts file A in a
/// Gardeners note and file B in both. Kim's node subscribes to both through
/// Alice's and fetches A once and B once, holding B for both. Jimmy's node,
/// on a slow link, subscribes to Gardeners through Kim's.
///
/// While Jimmy fetches A and B from Kim, Kim pauses Gardeners: A, served
/// only for Gardeners, stops at once; B, held for Birders too, comes whole.
/// Then Jimmy pauses his own Gardeners while fetching A again: the fetch is
/// cancelled. Alice's delete of the note with A, and then Kim leaving
/// Birders, release only those holds.
#[tokio::test(flavor = "multi_thread")]
async fn a_communitys_files_stop_with_its_subscription_and_go_with_their_records() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(53);
    let fast = Link::default();
    let alices_node = start(dir.path(), &net, "Alice", fast).await;
    let kim = start(dir.path(), &net, "Kim", fast).await;
    let slow = Link {
        down_bps: 4_000_000,
        ..Link::default()
    };
    let jimmy = start(dir.path(), &net, "Jimmy", slow).await;
    let (alices_media, kims_media) = (media(&alices_node).await, media(&kim).await);

    let alice = SecretKey::generate();
    let (garden, gardeners) = founding(&alice, "Gardeners");
    let (birding, birders) = founding(&alice, "Birders");
    write(&alices_node, &garden);
    write(&alices_node, &birding);
    let a = alices_node
        .import_community_file(&gardeners, &some_file(dir.path(), "a", 8))
        .await
        .unwrap();
    let b = alices_node
        .import_community_file(&gardeners, &some_file(dir.path(), "b", 4))
        .await
        .unwrap();
    alices_node
        .import_community_file(&birders, &some_file(dir.path(), "b", 4))
        .await
        .unwrap();
    let with_a = note(&alice, gardeners, "Tomatoes", &[a, b]);
    write(&alices_node, &with_a);
    write(&alices_node, &note(&alice, birders, "A heron", &[b]));
    for c in [gardeners, birders] {
        alices_node.subscribe_community(&c, None).await.unwrap();
        kim.subscribe_community(&c, Some(alices_media))
            .await
            .unwrap();
    }
    kim.pull_communities().await.unwrap();
    assert_eq!(
        kim.community_file(&a.blob).await.unwrap(),
        (true, vec![gardeners])
    );
    let mut both = vec![gardeners, birders];
    both.sort();
    assert_eq!(
        kim.community_file(&b.blob).await.unwrap(),
        (true, both.clone())
    );
    // Alice's node counts what it sent Kim's: the records, and both files
    // whole. A transfer is counted as it ends, just after Kim has it.
    let mut sent = alices_node.community_traffic();
    for _ in 0..50 {
        if sent.whole_files >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        sent = alices_node.community_traffic();
    }
    assert!(sent.records >= 4 && sent.record_bytes > 0, "{sent:?}");
    assert_eq!(sent.whole_files, 2, "{sent:?}");
    assert!(sent.media_bytes >= (a.size + b.size), "{sent:?}");
    assert_eq!(kim.community_traffic().whole_files, 0);

    // Jimmy fetches A and B from Kim; Kim pauses Gardeners meanwhile.
    jimmy
        .subscribe_community(&gardeners, Some(kims_media))
        .await
        .unwrap();
    let started = Instant::now();
    let (round, ()) = tokio::join!(jimmy.pull_communities(), async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let pause = ClientRequest::CommunityPause {
            community: gardeners,
        };
        ok(&kim, pause).await;
    });
    round.unwrap();
    // A stopped short of its 16 s; B, held for Birders too, came.
    assert!(
        !jimmy.community_file(&a.blob).await.unwrap().0,
        "A came whole"
    );
    assert!(
        started.elapsed() < Duration::from_secs(16),
        "{:?}",
        started.elapsed()
    );
    assert!(
        jimmy.community_file(&b.blob).await.unwrap().0,
        "B didn't come"
    );

    // Kim resumes; Jimmy fetches A again, and pauses his own Gardeners.
    ok(
        &kim,
        ClientRequest::CommunityResume {
            community: gardeners,
        },
    )
    .await;
    let started = Instant::now();
    let (round, ()) = tokio::join!(jimmy.pull_communities(), async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let pause = ClientRequest::CommunityPause {
            community: gardeners,
        };
        ok(&jimmy, pause).await;
    });
    round.unwrap();
    assert!(
        !jimmy.community_file(&a.blob).await.unwrap().0,
        "A came whole"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );

    // Alice takes back the note with A and B: Kim's Gardeners holds on both
    // go, and B stays, held for Birders.
    let taken_back = sign(
        &alice,
        Some(gardeners),
        CommunityBody::Delete(CommunityDelete {
            object: with_a.id(),
        }),
    );
    write(&alices_node, &taken_back);
    kim.pull_communities().await.unwrap();
    assert!(kim.community_file(&a.blob).await.unwrap().1.is_empty());
    assert_eq!(
        kim.community_file(&b.blob).await.unwrap(),
        (true, vec![birders])
    );

    // Kim leaves Birders: its hold goes at once, and B with it.
    ok(
        &kim,
        ClientRequest::CommunityUnsubscribe { community: birders },
    )
    .await;
    assert!(kim.community_file(&b.blob).await.unwrap().1.is_empty());
}

/// Kim's node subscribes to Gardeners and Birders through Alice's. Each
/// round gives every active community a turn, and the budget it reads
/// gives each a share, together within the quota, with what each holds.
#[tokio::test(flavor = "multi_thread")]
async fn each_round_gives_every_community_a_turn_and_a_share() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(54);
    let alices_node = start(dir.path(), &net, "Alice", Link::default()).await;
    let kim = start(dir.path(), &net, "Kim", Link::default()).await;
    let alices_media = media(&alices_node).await;
    let alice = SecretKey::generate();
    let (garden, gardeners) = founding(&alice, "Gardeners");
    let (birding, birders) = founding(&alice, "Birders");
    write(&alices_node, &garden);
    write(&alices_node, &birding);
    let a = alices_node
        .import_community_file(&gardeners, &some_file(dir.path(), "a", 1))
        .await
        .unwrap();
    write(&alices_node, &note(&alice, gardeners, "Tomatoes", &[a]));
    for c in [gardeners, birders] {
        alices_node.subscribe_community(&c, None).await.unwrap();
        kim.subscribe_community(&c, Some(alices_media))
            .await
            .unwrap();
    }
    let before = kim.community_turns();
    kim.pull_communities().await.unwrap();
    kim.pull_communities().await.unwrap();
    let turns = kim.community_turns();
    for c in [gardeners, birders] {
        let had = before.get(&c).copied().unwrap_or(0);
        assert!(turns[&c] >= had + 2, "{c:?}: {turns:?}");
    }

    let (shares, quota) = kim.community_shares().unwrap();
    assert_eq!(shares.len(), 2, "{shares:?}");
    let held: u64 = shares.values().map(|s| s.held).sum();
    assert!(held <= quota, "{held} > {quota}");
    // Gardeners holds its records and file A.
    let garden_share = shares[&gardeners];
    assert!(garden_share.held >= a.size, "{garden_share:?}");
    assert!(
        garden_share.share > 0 && garden_share.want > 0,
        "{garden_share:?}"
    );
    assert_eq!(garden_share.releasing, 0);
}
