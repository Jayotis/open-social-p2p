//! A dishonest `have` answer in ordinary distribution: the fault setting
//! `SimSettings::false_claims`, which stage 4.6's part 5 runs at scale.
//!
//! Mallory's node says it holds every file it's asked about and, with no
//! room, holds none. Kim's node subscribes through hers, its only peer,
//! while Alice's node, the author's, is out of reach. Nobody announced
//! Alice's new post's file to Kim's node, so it asks the peer it just
//! pulled, Mallory's, whether it holds it (recovery). She says yes, which
//! makes her node a source of it. The fetch asks her and hears "not
//! hosting". That one failed ask is all the lie costs: the file isn't taken
//! as held, and her node isn't asked for it again in the rounds that
//! follow.

use std::{path::Path, sync::Arc, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, FalseClaims, Node, SimSettings,
    community::CommunityDecision,
    simnet::{Link, SimNet},
};
use osp_proto::{
    BlobHash,
    community::{CommunityId, CommunityMedia},
    rpc::{ClientRequest, ClientResponse},
};

const MB: u64 = 1 << 20;

async fn start(root: &Path, net: &SimNet, name: &str, false_claims: Option<FalseClaims>) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        false_claims,
        record_community_decisions: true,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `node` posts a note with a 4 MB file no other file shares.
async fn post(node: &Node, id: &CommunityId, root: &Path, name: &str) -> CommunityMedia {
    let path = root.join(name);
    let mut bytes = vec![0; 4 << 20];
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

/// The fetch attempts of `peer` among `decisions`, each with how it ended.
fn tries_of(decisions: &[CommunityDecision], peer: EndpointId) -> Vec<(String, bool)> {
    decisions
        .iter()
        .filter_map(|d| match d {
            CommunityDecision::Attempt {
                peer: p,
                outcome,
                partial,
                ..
            } if *p == peer => Some((outcome.clone(), *partial)),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_false_claim_costs_one_failed_ask() {
    // Alice's node is out of reach for part of this: no try of it waits
    // long.
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(83);
    let alice = start(root, &net, "Alice", None).await;
    let found = ClientRequest::CommunityFixture {
        name: "Gardeners".into(),
        members: vec![alice.identity()],
    };
    let ClientResponse::Community { id } = alice.handle(found).await else {
        panic!("no community");
    };
    let alices = media(&alice).await;
    let one = post(&alice, &id, root, "one").await;

    // Mallory's node takes the records, and has no room for the file.
    let lies = FalseClaims(Arc::new(|_, _| true));
    let mallory = start(root, &net, "Mallory", Some(lies)).await;
    mallory.set_community_quota(MB).await.unwrap();
    mallory
        .subscribe_community(&id, Some(alices))
        .await
        .unwrap();
    mallory.pull_communities().await.unwrap();
    assert!(
        !held(&mallory, &one.blob).await,
        "Mallory had no room for it"
    );
    let mallorys = media(&mallory).await;

    // Kim's node has Mallory's alone to ask.
    assert!(net.set_online(alices, false));
    let kim = start(root, &net, "Kim", None).await;
    kim.subscribe_community(&id, Some(mallorys)).await.unwrap();
    let before = kim.community_diag();
    let mut decisions = Vec::new();
    for _ in 0..4 {
        kim.pull_communities().await.unwrap();
        decisions.extend(kim.take_community_decisions());
        if !tries_of(&decisions, mallorys).is_empty() {
            break;
        }
    }
    let asked = kim.community_diag().since(&before).announcements;
    assert!(
        asked.recovery_held >= 1,
        "Mallory's answer didn't claim it: {asked:?}"
    );
    assert_eq!(
        tries_of(&decisions, mallorys),
        [("NotHosting".to_string(), false)],
        "Kim's node didn't catch it in one ask: {decisions:?}"
    );
    assert!(!held(&kim, &one.blob).await);

    // No more tries of her.
    let mut later = Vec::new();
    for _ in 0..2 {
        kim.pull_communities().await.unwrap();
        later.extend(kim.take_community_decisions());
    }
    assert_eq!(
        tries_of(&later, mallorys),
        Vec::<(String, bool)>::new(),
        "her node was asked for it again"
    );
    assert!(!held(&kim, &one.blob).await);
}
