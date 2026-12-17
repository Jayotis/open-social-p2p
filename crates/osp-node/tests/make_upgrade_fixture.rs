//! Writes the populated databases the cleanup's upgrade test opens
//! (Doc 43, "Consolidation decisions": a database made by the code as it
//! was before the cleanup, with a subscription, an own post's file held,
//! standing evidence and a voucher).
//!
//! Two nodes on the simulated network. Alice's node founds Gardeners, and
//! its owner posts a note with a file: the author's node, with its own
//! post's file held. Kim's node subscribes and takes the records and the
//! file: a subscriber's node. Over three days Kim's node serves Jimmy's
//! notes to Alice's, which credits her work and, on the third day, signs
//! her a voucher (as `tests/community_work.rs`).
//!
//! It does nothing unless `OSP_FIXTURE_OUT` names a directory. Then it
//! leaves there `alice.db` and `kim.db`, each a whole copy of the node's
//! database made after the node stopped, and `facts.json`, what the
//! upgrade test looks for in them.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse},
    work::day_of,
};

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

fn note(by: &SecretKey, community: CommunityId, text: &str) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
        community: Some(community),
        body: CommunityBody::FixtureNote(FixtureNote {
            content: text.into(),
            media: Vec::new(),
        }),
    });
    SignedObject::sign(by, &payload).unwrap()
}

/// A file of `mb` MiB whose bytes follow from its name.
fn some_file(dir: &Path, name: &str, mb: u64) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0; (mb as usize) << 20];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// The membership vouchers `node` holds in `community`, by subject.
fn voucher_subjects(node: &Node, community: &CommunityId) -> Vec<String> {
    node.community_live(community)
        .unwrap()
        .into_iter()
        .filter_map(|id| {
            let obj = node.community_record(&id).unwrap()?;
            let Ok(Payload::Community(record)) = obj.verify() else {
                return None;
            };
            match record.body {
                CommunityBody::MembershipVoucher(v) => Some(v.subject.to_string()),
                _ => None,
            }
        })
        .collect()
}

/// What `node` tells of itself that the upgrade test checks again.
async fn facts_of(
    node: &Node,
    community: &CommunityId,
    file: &osp_proto::BlobHash,
) -> serde_json::Value {
    let (whole, held_for) = node.community_file(file).await.unwrap();
    let tables: serde_json::Map<String, serde_json::Value> = node
        .community_table_rows()
        .unwrap()
        .into_iter()
        .map(|(table, rows)| (table, rows.into()))
        .collect();
    serde_json::json!({
        "identity": node.identity().to_string(),
        "live_records": node.community_live(community).unwrap().len(),
        "voucher_subjects": voucher_subjects(node, community),
        "file_whole": whole,
        "file_held_for": held_for.iter().map(|c| c.to_string()).collect::<Vec<_>>(),
        "subscriptions": node.community_subscriptions().unwrap(),
        "standing_rows": node.community_standing_rows(community).unwrap(),
        "community_table_rows": tables,
    })
}

/// A whole copy of the database at `from`, the write-ahead log's part of
/// it included, as one file at `to`.
fn copy_database(from: &Path, to: &Path) {
    let _ = std::fs::remove_file(to);
    let conn = rusqlite::Connection::open(from).unwrap();
    conn.execute("VACUUM INTO ?1", [to.to_str().unwrap()])
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn write_the_upgrade_fixture() {
    let Some(out) = std::env::var_os("OSP_FIXTURE_OUT").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&out).unwrap();
    // Work counts UTC days: run from a midday, so no midnight comes between
    // the days it moves to.
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(79);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = SecretKey::generate();
    let ClientResponse::Community { id: gardeners } = alices_node
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alices_node.identity(), jimmy.public()],
        })
        .await
    else {
        panic!("no community made");
    };

    // Alice's owner posts a note with a file: her node holds it as its own.
    let file = alices_node
        .import_community_file(&gardeners, &some_file(dir.path(), "tomatoes", 1))
        .await
        .unwrap();
    let blob = file.blob.clone();
    let own_post = alices_node
        .post_community_note(&gardeners, "The first tomatoes", vec![file])
        .unwrap();

    // Kim's node subscribes through Alice's, and takes the records and the
    // file.
    kim.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    for _ in 0..6 {
        kim.pull_communities().await.unwrap();
        if kim.community_file(&blob).await.unwrap().0 {
            break;
        }
    }
    assert_eq!(
        kim.community_file(&blob).await.unwrap(),
        (true, vec![gardeners]),
        "Kim's node holds the file for Gardeners"
    );

    // Alice's owner gives Kim's node as a contact: Alice's pulls from it.
    let added = alices_node
        .handle(ClientRequest::CommunityContact {
            community: gardeners,
            endpoint: media(&kim).await,
        })
        .await;
    assert!(matches!(added, ClientResponse::Ok), "{added:?}");
    let mut days = Vec::new();
    for d in 0..3 {
        days.push(day_of(osp_proto::clock::now_ms()));
        let obj = note(&jimmy, gardeners, &format!("Day {d}: the beans are up"));
        assert!(matches!(
            kim.receive_community(&obj, None).unwrap(),
            Received::Stored { .. }
        ));
        alices_node.pull_communities().await.unwrap();
        if d < 2 {
            osp_proto::clock::advance(Duration::from_secs(24 * 60 * 60 + 60));
        }
    }
    let work = alices_node
        .community_work_rows(&gardeners, &kim.identity())
        .unwrap();
    assert_eq!(work.len(), 3, "three days of Kim's work: {work:?}");
    alices_node.community_vouch_now().unwrap();
    assert_eq!(
        voucher_subjects(&alices_node, &gardeners),
        [kim.identity().to_string()],
        "Alice's node vouched for Kim"
    );
    // Kim's node takes the voucher.
    for _ in 0..3 {
        kim.pull_communities().await.unwrap();
    }

    let facts = serde_json::json!({
        "community": gardeners.to_string(),
        "jimmy": jimmy.public().to_string(),
        "file": blob.to_string(),
        "own_post": own_post.to_string(),
        "work_rows": work,
        "alice": facts_of(&alices_node, &gardeners, &blob).await,
        "kim": facts_of(&kim, &gardeners, &blob).await,
    });
    std::fs::write(
        out.join("facts.json"),
        serde_json::to_string_pretty(&facts).unwrap() + "\n",
    )
    .unwrap();

    alices_node.shutdown().await.unwrap();
    kim.shutdown().await.unwrap();
    copy_database(
        &home(dir.path(), "Alice").join("osp.db"),
        &out.join("alice.db"),
    );
    copy_database(&home(dir.path(), "Kim").join("osp.db"), &out.join("kim.db"));
}
