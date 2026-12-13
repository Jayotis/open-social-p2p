//! The bound on the files the owner opened (ADR 0047, amended 2026-12-12),
//! over many days on the simulated network. Kim's node opens files day
//! after day while Alice keeps posting. Without the bound, the files Kim
//! opened fill her community's room within days, and new posts find none.
//! This file moves the test clock, so it runs on its own.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CommunityDecision, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash, CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{CommunityMedia, FixtureFounding, FixtureNote},
};

const MB: u64 = 1 << 20;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_community_decisions: true,
        // What this file tests came before ADR 0047's 2026-12-13 amendment,
        // and its fixtures count on peers asked at random for new posts' files.
        community_announce: false,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::clock::now_rfc3339(),
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

fn write(node: &Node, obj: &SignedObject) {
    assert!(matches!(
        node.receive_community(obj, None).unwrap(),
        Received::Stored { .. }
    ));
}

/// Alice's node founds Gardeners.
async fn found(root: &Path, net: &SimNet) -> (SecretKey, Node, CommunityId) {
    let node = start(root, net, "Alice").await;
    let alice = SecretKey::generate();
    let founding = sign(
        &alice,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice.public()],
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    );
    let id = CommunityId::of_founding(founding.id());
    write(&node, &founding);
    node.subscribe_community(&id, None).await.unwrap();
    (alice, node, id)
}

/// Alice's note with a file of 1 MB no other file shares, published now.
async fn post(
    root: &Path,
    alice: &SecretKey,
    node: &Node,
    id: &CommunityId,
    name: &str,
) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; MB as usize];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    let file = node.import_community_file(id, &path).await.unwrap();
    let note = CommunityBody::FixtureNote(FixtureNote {
        content: name.into(),
        media: vec![file],
    });
    write(node, &sign(alice, Some(*id), note));
    file
}

async fn held(node: &Node, blob: &BlobHash) -> bool {
    !node.community_file(blob).await.unwrap().1.is_empty()
}

/// Ten days: each day Alice posts 3 files of 1 MB, and Kim, with 8 MB for
/// Gardeners, opens 2 of them. By the fourth day her opened files would
/// fill the room, as in part 8's measured run, and the day's posts would
/// find none.
/// With the bound, every day's posts come, and the opened files past half
/// the room for media aren't deleted for it: they stay until room is
/// needed, and once gone they come back only if she opens them again.
#[tokio::test(flavor = "multi_thread")]
async fn ten_days_of_opening_files_leave_room_for_new_posts() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(91);
    let (alice, gardeners, id) = found(dir.path(), &net).await;
    let kim = start(dir.path(), &net, "Kim").await;
    kim.set_community_quota(8 * MB).await.unwrap();
    let alices = gardeners.media_addr().await.unwrap().id;
    kim.subscribe_community(&id, Some::<EndpointId>(alices))
        .await
        .unwrap();

    let mut past_their_share = false;
    let mut opened: Vec<CommunityMedia> = Vec::new();
    for day in 0..10 {
        let mut posts = Vec::new();
        for n in 0..3 {
            posts.push(post(dir.path(), &alice, &gardeners, &id, &format!("d{day}-{n}")).await);
        }
        // A round fetches at most 2 files of a community, and a copy goes
        // only as its replacement's bytes come.
        let mut rounds = 0;
        loop {
            kim.pull_communities().await.unwrap();
            rounds += 1;
            let mut all = true;
            for p in &posts {
                all &= held(&kim, &p.blob).await;
            }
            if all {
                break;
            }
            assert!(
                rounds < 12,
                "day {day}: the day's posts didn't all come in {rounds} rounds; \
                 her room {:?}; why fetches failed {:?}; her node's decisions {:?}",
                kim.community_room_split(&id).unwrap(),
                kim.community_diag().fetch_failures,
                kim.take_community_decisions(),
            );
        }
        // Yesterday's opened files, within half her room, kept their place.
        for f in &opened {
            assert!(
                held(&kim, &f.blob).await,
                "day {day}: a file opened yesterday went"
            );
        }
        opened = posts[..2].to_vec();
        for f in &opened {
            kim.open_community_file(&id, &f.blob).unwrap();
        }

        past_their_share |= kim.community_room_split(&id).unwrap().opened_past > 0;
        osp_proto::clock::advance(DAY);
    }
    assert!(
        past_their_share,
        "no opened file was ever held past its share: the bound wasn't reached"
    );
    let decisions = kim.take_community_decisions();
    assert!(
        !decisions
            .iter()
            .any(|d| matches!(d, CommunityDecision::NoRoom { .. })),
        "a wanted file found no room"
    );
    // One she opened that went for room isn't fetched back unasked.
    assert_eq!(kim.community_diag().distribution.opened_picked, 0);
    osp_proto::clock::reset();
}
