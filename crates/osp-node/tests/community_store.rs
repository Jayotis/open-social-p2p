//! The community store on a real node (ADR 0045 §2.3): records signed by
//! certified keys are checked as any object is, revocation included, and
//! what's stored survives a restart. The store's own rules (waiting,
//! limits, deletes, views) are tested in `db::community`.
//!
//! Kim's node receives the records directly: sync between nodes is §2.4.

use std::path::Path;

use osp_node::{Config, Node, community::Received};
use osp_proto::{
    CertifiedKey, CommunityBody, CommunityId, CommunityRecord, EarlierKeys, Payload, SecretKey,
    SignedObject,
    community::{FixtureFounding, FixtureNote},
};

async fn start(root: &Path, name: &str) -> Node {
    let home = root.join(name.to_lowercase());
    Node::init(&home, &Config::local_test(name)).unwrap();
    Node::spawn(&home).await.unwrap()
}

/// `secs` from now, as a `published` date.
fn at(secs: i64) -> String {
    let now = osp_proto::clock::now_ms();
    osp_proto::rfc3339_from_ms((now + secs * 1000) as u64)
}

fn record(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> Payload {
    Payload::Community(CommunityRecord {
        actor: by.public(),
        published: at(0),
        community,
        body,
    })
}

fn note(by: &SecretKey, community: CommunityId, text: &str) -> Payload {
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: text.into(),
        media: Vec::new(),
    });
    record(by, Some(community), body)
}

/// Alice signs with a key she certified, then certifies a new one that
/// revokes it, as if it was stolen. Kim's node stores what the old key
/// signed before it learned, and refuses what it signs after.
#[tokio::test(flavor = "multi_thread")]
async fn records_by_a_revoked_key_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start(dir.path(), "Kim").await;
    let alice = SecretKey::generate();
    let old = CertifiedKey::certify(&alice, SecretKey::generate(), at(-60), EarlierKeys::Retired)
        .unwrap();
    let new = CertifiedKey::certify(&alice, SecretKey::generate(), at(-30), EarlierKeys::Revoked)
        .unwrap();

    let founding = record(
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
    let founded = SignedObject::sign_certified(&old, &founding).unwrap();
    let gardeners = CommunityId::of_founding(founded.id());
    assert_eq!(
        kim.receive_community(&founded, None).unwrap(),
        Received::Stored { woke: 0 }
    );
    // The new key's certificate comes with a note it signed.
    let by_new = SignedObject::sign_certified(&new, &note(&alice, gardeners, "New key")).unwrap();
    assert_eq!(
        kim.receive_community(&by_new, None).unwrap(),
        Received::Stored { woke: 0 }
    );
    let by_old = SignedObject::sign_certified(&old, &note(&alice, gardeners, "Stolen")).unwrap();
    let err = format!("{:#}", kim.receive_community(&by_old, None).unwrap_err());
    assert!(err.contains("revoked"), "{err}");
    assert!(kim.community_record(&by_old.id()).unwrap().is_none());

    kim.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn whats_stored_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let kim = start(dir.path(), "Kim").await;
    let alice = SecretKey::generate();
    let founding = record(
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
    let founded = SignedObject::sign(&alice, &founding).unwrap();
    let gardeners = CommunityId::of_founding(founded.id());
    let hers = SignedObject::sign(&alice, &note(&alice, gardeners, "Tomatoes are in")).unwrap();
    // Out of order: the note waits for the community, then comes through.
    assert!(matches!(
        kim.receive_community(&hers, None).unwrap(),
        Received::Waiting { .. }
    ));
    assert_eq!(
        kim.receive_community(&founded, None).unwrap(),
        Received::Stored { woke: 1 }
    );
    let live = kim.community_live(&gardeners).unwrap();
    assert_eq!(live, vec![founded.id(), hers.id()]);
    kim.shutdown().await.unwrap();

    let kim = Node::spawn(&dir.path().join("kim")).await.unwrap();
    assert_eq!(kim.community_live(&gardeners).unwrap(), live);
    assert_eq!(kim.community_record(&hers.id()).unwrap(), Some(hers));
    kim.shutdown().await.unwrap();
}
