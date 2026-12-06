//! `osp-sim`'s settings for the measured run of ADR 0048 §5.6, on the
//! simulated network: an endpoint no profile binds (part 6), worker
//! questions turned off (part 5), and a voucher signed whatever the rules
//! say (parts 7 and 8). Each goes through the node's real paths, and the
//! standing event log shows what became of it.

use std::path::{Path, PathBuf};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CameAs, Received, StandingEvent},
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse},
    standing::IssuerBasis,
};

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn start(root: &Path, net: &SimNet, name: &str, sim: SimSettings) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_standing_events: true,
        ..sim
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

/// Alice founds Gardeners with Jimmy; `name`'s node subscribes through hers.
async fn gardeners(alices_node: &Node, jimmy: &SecretKey) -> CommunityId {
    let ClientResponse::Community { id } = alices_node
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alices_node.identity(), jimmy.public()],
        })
        .await
    else {
        panic!("no community made");
    };
    id
}

async fn contact(node: &Node, community: CommunityId, of: &Node) {
    let added = node
        .handle(ClientRequest::CommunityContact {
            community,
            endpoint: media(of).await,
        })
        .await;
    assert!(matches!(added, ClientResponse::Ok), "{added:?}");
}

/// Kim's profile doesn't bind her media endpoint, as a host circuit's
/// isn't: Alice's node asks whose work it was and refuses the answer, so
/// it credits nobody. Bob's node, with worker questions off, notes the same
/// work and never asks.
#[tokio::test(flavor = "multi_thread")]
async fn an_unbound_endpoint_credits_nobody_and_questions_off_ask_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(89);
    let alices_node = start(dir.path(), &net, "Alice", SimSettings::default()).await;
    let kims_node = start(
        dir.path(),
        &net,
        "Kim",
        SimSettings {
            bind_media_endpoint: false,
            ..SimSettings::default()
        },
    )
    .await;
    let bobs_node = start(
        dir.path(),
        &net,
        "Bob",
        SimSettings {
            ask_workers: false,
            ..SimSettings::default()
        },
    )
    .await;
    let Ok(Payload::Person(kim)) = kims_node.profile().verify() else {
        panic!("Kim's profile");
    };
    assert!(kim.media_endpoints.is_empty(), "no binding: {kim:?}");
    let jimmy = SecretKey::generate();
    let c = gardeners(&alices_node, &jimmy).await;
    for node in [&kims_node, &bobs_node] {
        node.subscribe_community(&c, Some(media(&alices_node).await))
            .await
            .unwrap();
        node.pull_communities().await.unwrap();
    }
    contact(&alices_node, c, &kims_node).await;
    contact(&bobs_node, c, &kims_node).await;
    let obj = note(&jimmy, c, "The beans are up");
    assert!(matches!(
        kims_node.receive_community(&obj, None).unwrap(),
        Received::Stored { .. }
    ));
    alices_node.take_standing_events();
    bobs_node.take_standing_events();
    alices_node.pull_communities().await.unwrap();
    bobs_node.pull_communities().await.unwrap();

    let endpoint = media(&kims_node).await;
    let log = alices_node.take_standing_events();
    assert!(
        log.iter().any(|e| matches!(e, StandingEvent::Came { id, came_as: CameAs::Stored { .. }, .. } if *id == obj.id())),
        "Alice's node got the note"
    );
    assert!(
        log.iter().any(|e| matches!(e, StandingEvent::WorkerFailed { endpoint: e, refused: true, .. } if *e == endpoint)),
        "and refused the answer from an endpoint no profile binds: {log:?}"
    );
    assert!(
        !log.iter()
            .any(|e| matches!(e, StandingEvent::Credited { .. }))
    );
    assert_eq!(
        alices_node
            .community_work_rows(&c, &kims_node.identity())
            .unwrap(),
        []
    );

    let log = bobs_node.take_standing_events();
    assert!(
        log.iter()
            .any(|e| matches!(e, StandingEvent::WorkNoted { .. })),
        "Bob's node noted the work, from whichever node served it first: {log:?}"
    );
    assert!(
        !log.iter().any(|e| matches!(
            e,
            StandingEvent::WorkerAsked { .. } | StandingEvent::Credited { .. }
        )),
        "and, with questions off, asked nothing and credited nothing"
    );
}

/// Kim, no member, signs a voucher for Jimmy anyway, on a founding standing
/// she doesn't have: it goes through the checking path, and her node's own
/// walk refuses it, with why.
#[tokio::test(flavor = "multi_thread")]
async fn a_voucher_signed_anyway_is_refused_by_the_walk() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(97);
    let alices_node = start(dir.path(), &net, "Alice", SimSettings::default()).await;
    let kims_node = start(dir.path(), &net, "Kim", SimSettings::default()).await;
    let jimmy = SecretKey::generate();
    let c = gardeners(&alices_node, &jimmy).await;
    kims_node
        .subscribe_community(&c, Some(media(&alices_node).await))
        .await
        .unwrap();
    kims_node.pull_communities().await.unwrap();
    let voucher = kims_node
        .sign_voucher_anyway(&c, jimmy.public(), None, IssuerBasis::Founding)
        .unwrap();
    kims_node.take_standing_events();
    kims_node.walk_community_vouchers(&c).unwrap();
    let log = kims_node.take_standing_events();
    assert!(
        log.iter().any(|e| matches!(e, StandingEvent::Walked { verdicts, .. }
            if verdicts.iter().any(|(id, v, why)| *id == voucher && *v == "refused" && why.is_some()))),
        "{log:?}"
    );
}
