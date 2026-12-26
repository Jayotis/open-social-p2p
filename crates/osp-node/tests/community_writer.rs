//! Writer on the simulated network, from the owners' side (ADR 0048 §5.4,
//! part 5.4b). Alice's node is a founder of Gardeners; Kim and Jimmy are
//! founding members, so Readers. Kim nominates Jimmy, and Alice's
//! suggestions list shows him; Alice offers him Writer; Jimmy's node gets
//! the offer by pulling, he accepts, and every node shows him a Writer. As
//! one, he sponsors a post of Kim's and withdraws it (ADR 0048 §5.5), which
//! Kim, a Reader, can't. He resigns, and is a Reader again.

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
    CommunityBody, CommunityId, CommunityRecord, Payload, PublicKey, SecretKey, SignedObject,
    community::FixtureFounding,
    rpc::{ClientRequest, ClientResponse, WriterOffer, WriterSuggestion},
    standing::Level,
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

/// Gardeners, founded now by a key of its own, with `founders` and these
/// founding members, written on `node`, which subscribes to it.
async fn found(node: &Node, founders: Vec<PublicKey>, members: Vec<PublicKey>) -> CommunityId {
    let key = SecretKey::generate();
    let published = osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64);
    let founded = SignedObject::sign(
        &key,
        &Payload::Community(CommunityRecord {
            actor: key.public(),
            published,
            community: None,
            body: CommunityBody::FixtureFounding(FixtureFounding {
                name: "Gardeners".into(),
                members,
                rules: String::new(),
                founders,
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
        }),
    )
    .unwrap();
    assert!(matches!(
        node.receive_community(&founded, None).unwrap(),
        Received::Stored { .. }
    ));
    let id = CommunityId::of_founding(founded.id());
    node.subscribe_community(&id, None).await.unwrap();
    id
}

async fn ok(node: &Node, req: ClientRequest) {
    let resp = node.handle(req).await;
    assert!(matches!(resp, ClientResponse::Ok), "{resp:?}");
}

async fn refused(node: &Node, req: ClientRequest, why: &str) {
    match node.handle(req).await {
        ClientResponse::Error { message } => assert!(message.contains(why), "{message}"),
        other => panic!("expected an error with {why:?}, got {other:?}"),
    }
}

async fn suggestions(node: &Node, community: CommunityId) -> Vec<WriterSuggestion> {
    match node
        .handle(ClientRequest::CommunityWriterSuggestions { community })
        .await
    {
        ClientResponse::WriterSuggestions { suggestions } => suggestions,
        other => panic!("{other:?}"),
    }
}

async fn offers(node: &Node, community: CommunityId) -> Vec<WriterOffer> {
    match node
        .handle(ClientRequest::CommunityWriterOffers { community })
        .await
    {
        ClientResponse::WriterOffers { offers } => offers,
        other => panic!("{other:?}"),
    }
}

async fn pull(nodes: &[&Node]) {
    for node in nodes {
        node.pull_communities().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_nominated_reader_is_offered_writer_accepts_and_resigns() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(71);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let (a, k, j) = (alice.identity(), kim.identity(), jimmy.identity());
    let gardeners = found(&alice, vec![a], vec![a, k, j]).await;
    let alices = media(&alice).await;
    for node in [&kim, &jimmy] {
        node.subscribe_community(&gardeners, Some(alices))
            .await
            .unwrap();
    }
    let community = gardeners;
    // Alice's node reaches theirs to pull what they sign.
    for node in [&kim, &jimmy] {
        ok(
            &alice,
            ClientRequest::CommunityContact {
                community,
                endpoint: media(node).await,
            },
        )
        .await;
    }

    // Not before Kim's node has read the community's membership.
    refused(
        &kim,
        ClientRequest::CommunityNominate {
            community,
            subject: j,
        },
        "isn't settled",
    )
    .await;
    pull(&[&kim, &jimmy, &alice]).await;

    // Kim, a Reader, nominates Jimmy; not herself, and not twice.
    refused(
        &kim,
        ClientRequest::CommunityNominate {
            community,
            subject: k,
        },
        "yourself",
    )
    .await;
    ok(
        &kim,
        ClientRequest::CommunityNominate {
            community,
            subject: j,
        },
    )
    .await;
    // Signed in the same millisecond, a second nomination is the first one
    // over again, the same record, and nothing to refuse.
    tokio::time::sleep(Duration::from_millis(2)).await;
    refused(
        &kim,
        ClientRequest::CommunityNominate {
            community,
            subject: j,
        },
        "one live nomination per subject",
    )
    .await;
    // Only a moderator sees suggestions; only a founder recognizes.
    refused(
        &kim,
        ClientRequest::CommunityWriterSuggestions { community },
        "only a moderator",
    )
    .await;
    refused(
        &kim,
        ClientRequest::CommunityRecognizeWriter {
            community,
            subject: j,
        },
        "only a founder",
    )
    .await;

    pull(&[&alice]).await;
    assert_eq!(
        suggestions(&alice, community).await,
        vec![WriterSuggestion {
            subject: j,
            nominators: 1,
            served_here: false,
        }]
    );

    // Alice offers Jimmy Writer, once.
    ok(
        &alice,
        ClientRequest::CommunityRecognizeWriter {
            community,
            subject: j,
        },
    )
    .await;
    refused(
        &alice,
        ClientRequest::CommunityRecognizeWriter {
            community,
            subject: j,
        },
        "already offered",
    )
    .await;
    assert_eq!(
        jimmy.community_standing_now(&community, &j).unwrap().level,
        Level::Reader
    );

    // Jimmy's node pulls the offer; he accepts, and everyone sees a Writer.
    pull(&[&jimmy]).await;
    let open = offers(&jimmy, community).await;
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open[0].moderator, a);
    refused(
        &kim,
        ClientRequest::CommunityAcceptWriter {
            community,
            recognition: open[0].recognition,
        },
        "no open Writer offer to you",
    )
    .await;
    ok(
        &jimmy,
        ClientRequest::CommunityAcceptWriter {
            community,
            recognition: open[0].recognition,
        },
    )
    .await;
    assert!(offers(&jimmy, community).await.is_empty());
    pull(&[&alice, &kim]).await;
    for node in [&alice, &kim, &jimmy] {
        assert_eq!(
            node.community_standing_now(&community, &j).unwrap().level,
            Level::Writer
        );
    }
    assert!(
        suggestions(&alice, community).await.is_empty(),
        "a Writer isn't suggested"
    );
    refused(
        &alice,
        ClientRequest::CommunityRecognizeWriter {
            community,
            subject: j,
        },
        "already a Writer",
    )
    .await;

    // A Writer now, Jimmy sponsors a post of Kim's; Kim, a Reader, can't
    // sponsor his, and he can't sponsor his own.
    let post = osp_proto::ObjectId::from_bytes([5; 32]);
    let sponsorship = match jimmy
        .handle(ClientRequest::CommunitySponsor {
            community,
            post,
            author: k,
        })
        .await
    {
        ClientResponse::Sponsored { sponsorship } => sponsorship,
        other => panic!("{other:?}"),
    };
    refused(
        &kim,
        ClientRequest::CommunitySponsor {
            community,
            post,
            author: j,
        },
        "only a Writer",
    )
    .await;
    refused(
        &jimmy,
        ClientRequest::CommunitySponsor {
            community,
            post,
            author: j,
        },
        "others' posts",
    )
    .await;
    let withdraw = ClientRequest::CommunityWithdrawSponsorship {
        community,
        sponsorship,
    };
    pull(&[&alice, &kim]).await;
    refused(&kim, withdraw.clone(), "only its sponsor").await;
    ok(&jimmy, withdraw.clone()).await;
    refused(&jimmy, withdraw, "already withdrawn").await;

    // He resigns: a Reader again everywhere, and suggested again while
    // Kim's nomination is live.
    ok(&jimmy, ClientRequest::CommunityResignWriter { community }).await;
    refused(
        &jimmy,
        ClientRequest::CommunityResignWriter { community },
        "haven't accepted",
    )
    .await;
    pull(&[&alice, &kim]).await;
    for node in [&alice, &kim, &jimmy] {
        assert_eq!(
            node.community_standing_now(&community, &j).unwrap().level,
            Level::Reader
        );
    }
    assert_eq!(suggestions(&alice, community).await.len(), 1);
}
