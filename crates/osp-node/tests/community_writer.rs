//! Writer on the simulated network, from the owners' side (ADR 0048 §5.4,
//! part 5.4b). Alice's node is a founder of Gardeners; Kim and Jimmy are
//! founding members, so Readers. Kim nominates Jimmy, and Alice's
//! suggestions list shows him; Alice offers him Writer; Jimmy's node gets
//! the offer by pulling, he accepts, and every node shows him a Writer. As
//! one, he sponsors a post of Kim's and withdraws it (ADR 0048 §5.5), which
//! Kim, a Reader, can't. He resigns, and is a Reader again.
//!
//! Alice's Activity tells her that Jimmy was suggested, and Jimmy's tells
//! him of her offer (ADR 0048 §5.7): once, only in an app that asks for
//! what's about communities, and not of someone he blocked. Their nodes let
//! go of Gardeners for want of room and have it back, and neither is told
//! a second time.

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
    rpc::{
        ActivityEntry, ActivityWhat, BlockTarget, ClientRequest, ClientResponse, SubscriptionState,
        WriterOffer, WriterSuggestion,
    },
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

/// The offers `node`'s owner can accept, as its list of subscriptions gives
/// them with their membership.
async fn offers(node: &Node) -> Vec<WriterOffer> {
    match node.handle(ClientRequest::CommunitySubscriptions).await {
        ClientResponse::Subscriptions { subscriptions, .. } => {
            subscriptions[0].membership.clone().unwrap().offers
        }
        other => panic!("{other:?}"),
    }
}

/// `node`'s owner's Activity as an app that shows communities reads it, and
/// how many entries are unread. It checks that an app from before is given
/// none of them, and that the node's status counts them apart.
async fn activity(node: &Node) -> (Vec<ActivityEntry>, u64) {
    let page = |communities| ClientRequest::Activity {
        before: None,
        limit: None,
        communities,
    };
    let ClientResponse::Activity {
        entries, unread, ..
    } = node.handle(page(false)).await
    else {
        panic!("no Activity");
    };
    assert_eq!((entries.len(), unread), (0, 0), "{entries:?}");
    let ClientResponse::Activity {
        entries, unread, ..
    } = node.handle(page(true)).await
    else {
        panic!("no Activity");
    };
    let ClientResponse::Status(status) = node.handle(ClientRequest::Status).await else {
        panic!("no status");
    };
    assert_eq!(
        (status.activity_unread, status.community_activity_unread),
        (0, unread)
    );
    (entries, unread)
}

/// `node`'s community budget falls under what `community`'s essential
/// records take, so it pauses the community and lets go of its records. The
/// room returns, and it resumes the community by itself and catches up. Its
/// owner reads their Activity all along. Returns what it said while the
/// community was paused.
async fn without_room_for_a_while(node: &Node, community: &CommunityId) -> Vec<ActivityEntry> {
    let state = || node.community_subscriptions().unwrap()[0].state;
    let (_, essential) = node.community_record_bytes(community).unwrap();
    node.set_community_quota(essential - 1).await.unwrap();
    assert_eq!(state(), SubscriptionState::Paused);
    let (meanwhile, _) = activity(node).await;
    node.set_community_quota(100 << 20).await.unwrap();
    for _ in 0..3 {
        pull(&[node]).await;
        activity(node).await;
    }
    assert_eq!(state(), SubscriptionState::Active);
    meanwhile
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

    assert_eq!(activity(&alice).await.1, 0);
    pull(&[&alice]).await;
    assert_eq!(
        suggestions(&alice, community).await,
        vec![WriterSuggestion {
            subject: j,
            nominators: 1,
            served_here: false,
            name: None,
            offered_until_ms: None,
        }]
    );
    // She's told, and Jimmy isn't: a nomination is for the moderators.
    let (entries, unread) = activity(&alice).await;
    assert_eq!((entries.len(), unread), (1, 1), "{entries:?}");
    let suggested = |entry: &ActivityEntry| match &entry.what {
        ActivityWhat::WriterSuggested {
            community_name,
            subject,
            recognized,
            ..
        } => {
            assert_eq!(community_name.as_deref(), Some("Gardeners"));
            // Jimmy hasn't posted here, so Alice's node has no name of his.
            assert_eq!((subject.actor, subject.name.as_str()), (j, ""));
            *recognized
        }
        other => panic!("{other:?}"),
    };
    assert!(!suggested(&entries[0]));
    without_room_for_a_while(&alice, &community).await;
    assert_eq!(activity(&alice).await, (entries, 1), "told once");
    pull(&[&jimmy]).await;
    assert_eq!(activity(&jimmy).await.0.len(), 0);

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
    // Done, as her Activity and the list say.
    let (entries, unread) = activity(&alice).await;
    assert_eq!((entries.len(), unread), (1, 0), "{entries:?}");
    assert!(suggested(&entries[0]));
    let listed = suggestions(&alice, community).await;
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert!(listed[0].offered_until_ms.is_some(), "{listed:?}");
    assert_eq!(
        jimmy.community_standing_now(&community, &j).unwrap().level,
        Level::Reader
    );

    // Jimmy's node pulls the offer; he accepts, and everyone sees a Writer.
    pull(&[&jimmy]).await;
    let open = offers(&jimmy).await;
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open[0].moderator, a);
    assert_eq!(listed[0].offered_until_ms, Some(open[0].open_until_ms));
    assert!(offers(&alice).await.is_empty());
    let offered = |entries: &[ActivityEntry]| match entries {
        [
            ActivityEntry {
                what:
                    ActivityWhat::WriterOffered {
                        recognition,
                        moderator,
                        open_until_ms,
                        accepted,
                        ..
                    },
                ..
            },
        ] => {
            assert_eq!(*recognition, open[0].recognition);
            assert_eq!(moderator.actor, a);
            assert_eq!(*open_until_ms, open[0].open_until_ms);
            *accepted
        }
        other => panic!("{other:?}"),
    };
    let (entries, unread) = activity(&jimmy).await;
    assert!(!offered(&entries));
    assert_eq!(unread, 1);
    let meanwhile = without_room_for_a_while(&jimmy, &community).await;
    assert!(meanwhile.is_empty(), "the offer isn't here: {meanwhile:?}");
    assert_eq!(activity(&jimmy).await, (entries, 1), "told once");
    // While he has Alice blocked, his Activity says nothing of her offer.
    // The community's page still has it.
    let target = BlockTarget::Account { actor: a };
    let blocked = jimmy.handle(ClientRequest::Block { target }).await;
    assert!(
        matches!(blocked, ClientResponse::Blocked { .. }),
        "{blocked:?}"
    );
    assert_eq!(activity(&jimmy).await.0.len(), 0);
    assert_eq!(offers(&jimmy).await, open);
    ok(&jimmy, ClientRequest::Unblock { target }).await;
    assert!(!offered(&activity(&jimmy).await.0));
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
    assert!(offers(&jimmy).await.is_empty());
    let (entries, unread) = activity(&jimmy).await;
    assert!(offered(&entries), "accepted");
    assert_eq!(unread, 0);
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
