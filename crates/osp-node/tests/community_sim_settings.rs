//! `osp-sim`'s settings for the measured run of ADR 0048 §5.6, on the
//! simulated network: an endpoint no profile binds (part 6), worker
//! questions turned off (part 5), a voucher signed whatever the rules say
//! (parts 7 and 8), stored, or carried elsewhere from a node that has left
//! the community, and part 7's newcomers who post and serve only some
//! askers or only their own posts. Each goes through the node's real
//! paths, and the standing event log shows what became of it.

use std::path::{Path, PathBuf};

use iroh::EndpointId;
use osp_node::{
    Config, Node, ServeOnlyTo, SimSettings,
    community::{CameAs, Received, StandingEvent},
    simnet::{Link, SimLink, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, SecretKey, SignedObject,
    community::{CommunityRequest, CommunityResponse, FixtureNote, Scope},
    rpc::{ClientRequest, ClientResponse},
    standing::{IssuerBasis, Status},
};

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn start(root: &Path, net: &SimNet, name: &str, sim: SimSettings) -> Node {
    start_on(root, net.link(Link::default()), name, sim).await
}

/// `start`, at `place` on the network.
async fn start_on(root: &Path, place: SimLink, name: &str, sim: SimSettings) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(place),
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
    let log = alices_node
        .take_standing_events()
        .into_iter()
        .map(|l| l.event)
        .collect::<Vec<_>>();
    assert!(
        log.iter().any(|e| matches!(e, StandingEvent::Came { id, came_as: CameAs::Stored { .. }, .. } if *id == obj.id())),
        "Alice's node got the note"
    );
    assert!(
        log.iter().any(|e| matches!(e, StandingEvent::WorkerFailed { endpoint: e, refused: true, .. } if *e == endpoint)),
        "and refused the answer: Kim says another endpoint is hers: {log:?}"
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

    let log = bobs_node
        .take_standing_events()
        .into_iter()
        .map(|l| l.event)
        .collect::<Vec<_>>();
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
    // Logged as the node's own vouchers are, the signed record first.
    let signed = kims_node
        .take_standing_events()
        .into_iter()
        .map(|l| l.event)
        .collect::<Vec<_>>();
    let evidence = signed
        .iter()
        .position(|e| matches!(e, StandingEvent::Evidence { id, .. } if *id == voucher));
    let said = signed
        .iter()
        .position(|e| matches!(e, StandingEvent::VoucherSigned { id, .. } if *id == voucher));
    assert!(
        matches!((evidence, said), (Some(e), Some(s)) if e < s),
        "{signed:?}"
    );
    kims_node.walk_community_vouchers(&c).unwrap();
    let log = kims_node
        .take_standing_events()
        .into_iter()
        .map(|l| l.event)
        .collect::<Vec<_>>();
    assert!(
        log.iter().any(|e| matches!(e, StandingEvent::Walked { verdicts, .. }
            if verdicts.iter().any(|(id, v, why)| *id == voucher && *v == "refused" && why.is_some()))),
        "{log:?}"
    );
}

/// Kim, a founding member, leaves Gardeners, and her node lets go of all
/// it held of it. It signs a voucher for Sam all the same, stored nowhere,
/// on the basis Alice's node reads for Kim: her founding standing, which
/// her leaving doesn't touch (ADR 0048 §5.2, rule 5). Alice's node takes
/// it as from Kim's endpoint, as the harness carries it in part 8, and its
/// walk finds it valid, though Kim is withdrawn there. Kim's own node,
/// holding nothing of Gardeners, reads no basis for her, and logs the
/// voucher as signed.
#[tokio::test(flavor = "multi_thread")]
async fn a_withdrawn_members_voucher_signed_unstored_counts_where_it_is_carried() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(107);
    let alices_node = start(dir.path(), &net, "Alice", SimSettings::default()).await;
    let kims_node = start(dir.path(), &net, "Kim", SimSettings::default()).await;
    let kim = kims_node.identity();
    let ClientResponse::Community { id: c } = alices_node
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alices_node.identity(), kim],
        })
        .await
    else {
        panic!("no community made");
    };
    kims_node
        .subscribe_community(&c, Some(media(&alices_node).await))
        .await
        .unwrap();
    kims_node.pull_communities().await.unwrap();

    let left = kims_node
        .handle(ClientRequest::CommunityUnsubscribe { community: c })
        .await;
    assert!(matches!(left, ClientResponse::Ok), "{left:?}");
    kims_node.deliver_withdrawals_now().await.unwrap();
    kims_node.remove_former_now(&c).unwrap();
    assert!(matches!(
        alices_node.community_standing_now(&c, &kim).unwrap().status,
        Status::Withdrawn { .. }
    ));
    assert_eq!(kims_node.issuer_basis(&c, &kim).unwrap(), None);
    let basis = alices_node.issuer_basis(&c, &kim).unwrap();
    assert_eq!(basis, Some(IssuerBasis::Founding));

    kims_node.take_standing_events();
    let sam = SecretKey::generate();
    let obj = kims_node
        .sign_voucher_unstored(&c, sam.public(), None, basis.unwrap())
        .unwrap();
    assert!(kims_node.community_record(&obj.id()).unwrap().is_none());
    let signed = kims_node
        .take_standing_events()
        .into_iter()
        .map(|l| l.event)
        .collect::<Vec<_>>();
    assert!(
        signed.iter().any(
            |e| matches!(e, StandingEvent::VoucherSigned { id, subject, .. } if *id == obj.id() && *subject == sam.public())
        ),
        "{signed:?}"
    );

    alices_node.take_standing_events();
    assert!(matches!(
        alices_node
            .receive_community(&obj, Some(media(&kims_node).await))
            .unwrap(),
        Received::Stored { .. }
    ));
    alices_node.walk_community_vouchers(&c).unwrap();
    let log = alices_node
        .take_standing_events()
        .into_iter()
        .map(|l| l.event)
        .collect::<Vec<_>>();
    assert!(
        log.iter().any(|e| matches!(e, StandingEvent::Came { id, request: None, came_as: CameAs::Stored { .. }, .. } if *id == obj.id())),
        "{log:?}"
    );
    assert!(
        log.iter()
            .any(|e| matches!(e, StandingEvent::Walked { verdicts, .. }
            if verdicts.iter().any(|(id, v, _)| *id == obj.id() && *v == "valid"))),
        "{log:?}"
    );
}

/// Sam, no member of Gardeners, writes a fixture note. Alice's node, as
/// built, refuses it: only the founding record's members write them. Kim's
/// node, whose settings name Sam a poster (part 7), takes it, and Sam is no
/// member there for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_posters_fixture_note_is_taken_only_where_the_settings_name_her() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(109);
    let sam = SecretKey::generate();
    let alices_node = start(dir.path(), &net, "Alice", SimSettings::default()).await;
    let kims_node = start(
        dir.path(),
        &net,
        "Kim",
        SimSettings {
            fixture_posters: vec![sam.public()],
            ..SimSettings::default()
        },
    )
    .await;
    let jimmy = SecretKey::generate();
    let c = gardeners(&alices_node, &jimmy).await;
    kims_node
        .subscribe_community(&c, Some(media(&alices_node).await))
        .await
        .unwrap();
    kims_node.pull_communities().await.unwrap();

    let sams = note(&sam, c, "Sam's tomatoes");
    let refused = alices_node.receive_community(&sams, None);
    assert!(refused.is_err(), "{refused:?}");
    assert!(matches!(
        kims_node.receive_community(&sams, None).unwrap(),
        Received::Stored { .. }
    ));
    let standing = kims_node.community_standing_now(&c, &sam.public()).unwrap();
    assert!(
        !matches!(standing.status, Status::Member { .. }),
        "{standing:?}"
    );
}

/// The IDs in an `ids` answer.
fn listed(answer: CommunityResponse) -> Vec<ObjectId> {
    match answer {
        CommunityResponse::Ids { records, .. } => records.into_iter().map(|r| r.id).collect(),
        other => panic!("not a list: {other:?}"),
    }
}

/// Part 7's serving: Sam's node, serving its owner's records alone, lists
/// and gives Kim's node Sam's own note and nothing else it holds, Alice's
/// note and the founding record among them. Alice's node, serving Sam's
/// node alone, answers Kim's node as a node holding nothing, and Sam's in
/// full, from whichever of its endpoints it asks: its pulls come from
/// viewing endpoints, which the network ties to Sam's node.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_serves_only_whom_and_what_its_settings_say() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(113);
    let only = ServeOnlyTo::default();
    let sams_place = net.link(Link::default());
    let alices_node = start(
        dir.path(),
        &net,
        "Alice",
        SimSettings {
            serve_only_to: Some(only.clone()),
            ..SimSettings::default()
        },
    )
    .await;
    let sams_node = start_on(
        dir.path(),
        sams_place.clone(),
        "Sam",
        SimSettings {
            serve_own_only: true,
            ..SimSettings::default()
        },
    )
    .await;
    let kims_node = start(dir.path(), &net, "Kim", SimSettings::default()).await;
    let (alices, sams) = (media(&alices_node).await, media(&sams_node).await);
    only.write().unwrap().push(sams_place);
    // Sam is a founding member here, so her node may post.
    let ClientResponse::Community { id: c } = alices_node
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alices_node.identity(), sams_node.identity()],
        })
        .await
    else {
        panic!("no community made");
    };
    let alices_note = alices_node
        .post_community_note(&c, "Alice's beans", Vec::new())
        .unwrap();
    sams_node
        .subscribe_community(&c, Some(alices))
        .await
        .unwrap();
    sams_node.pull_communities().await.unwrap();
    assert!(
        sams_node.community_record(&alices_note).unwrap().is_some(),
        "Sam's node took Alice's note from hers"
    );
    let sams_note = sams_node
        .post_community_note(&c, "Sam's tomatoes", Vec::new())
        .unwrap();

    let list = CommunityRequest::Ids {
        community: c,
        scope: Scope::Content,
        after: 0,
        epoch: String::new(),
        since_ms: None,
    };
    let from_sam = listed(kims_node.ask_community(sams, list.clone()).await.unwrap());
    assert_eq!(from_sam, [sams_note]);
    let got = kims_node
        .ask_community(
            sams,
            CommunityRequest::Get {
                community: c,
                ids: vec![alices_note, sams_note, c.founding()],
            },
        )
        .await
        .unwrap();
    let CommunityResponse::Records { records, .. } = got else {
        panic!("not records: {got:?}");
    };
    assert_eq!(
        records.iter().map(SignedObject::id).collect::<Vec<_>>(),
        [sams_note]
    );

    assert!(listed(kims_node.ask_community(alices, list.clone()).await.unwrap()).is_empty());
    let got = kims_node
        .ask_community(
            alices,
            CommunityRequest::Get {
                community: c,
                ids: vec![alices_note],
            },
        )
        .await
        .unwrap();
    assert!(
        matches!(&got, CommunityResponse::Records { records, .. } if records.is_empty()),
        "{got:?}"
    );
    let to_sam = listed(sams_node.ask_community(alices, list).await.unwrap());
    assert!(to_sam.contains(&alices_note), "{to_sam:?}");
}

/// The log's sessions: a shutdown ends one with `Stopped` and hands back
/// what's left; the node started again opens a new one, numbered from 0.
/// A stream with a gap or no `Stopped` can be told apart.
#[tokio::test(flavor = "multi_thread")]
async fn a_shutdown_ends_the_session_and_a_restart_opens_another() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(101);
    let alices_node = start(dir.path(), &net, "Alice", SimSettings::default()).await;
    let jimmy = SecretKey::generate();
    gardeners(&alices_node, &jimmy).await;
    alices_node.pull_communities().await.unwrap();
    let first = alices_node.shutdown_taking_events().await.unwrap();
    assert!(matches!(first[0].event, StandingEvent::Started { .. }));
    assert!(matches!(
        first.last().unwrap().event,
        StandingEvent::Stopped { .. }
    ));
    assert!(first.iter().enumerate().all(|(i, l)| l.seq == i as u64));

    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_standing_events: true,
        ..SimSettings::default()
    };
    let again = Node::spawn_sim(&home(dir.path(), "Alice"), sim)
        .await
        .unwrap();
    let second = again.take_standing_events();
    assert_eq!(second[0].seq, 0);
    assert!(matches!(second[0].event, StandingEvent::Started { .. }));
}

/// Kim's node sends Alice's founding record with every answer, asked for
/// or not. Alice's node logs it as unasked, tied to the `get` it came with,
/// before dropping it: never checked, stored or counted.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_sent_unasked_is_logged_before_it_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(103);
    let alices_node = start(dir.path(), &net, "Alice", SimSettings::default()).await;
    let kims_node = start(
        dir.path(),
        &net,
        "Kim",
        SimSettings {
            send_unasked: true,
            ..SimSettings::default()
        },
    )
    .await;
    let jimmy = SecretKey::generate();
    let c = gardeners(&alices_node, &jimmy).await;
    kims_node
        .subscribe_community(&c, Some(media(&alices_node).await))
        .await
        .unwrap();
    kims_node.pull_communities().await.unwrap();
    contact(&alices_node, c, &kims_node).await;
    let obj = note(&jimmy, c, "The beans are up");
    kims_node.receive_community(&obj, None).unwrap();
    alices_node.take_standing_events();
    alices_node.pull_communities().await.unwrap();
    let log: Vec<_> = alices_node
        .take_standing_events()
        .into_iter()
        .map(|l| l.event)
        .collect();
    let asked_note = log
        .iter()
        .find_map(|e| match e {
            StandingEvent::Asked { request, ids, .. } if ids.contains(&obj.id()) => Some(*request),
            _ => None,
        })
        .expect("asked for the note");
    assert!(
        log.iter()
            .any(|e| matches!(e, StandingEvent::Unasked { request, id, .. }
            if *request == asked_note && *id == c.founding())),
        "{log:?}"
    );
    assert!(
        !log.iter()
            .any(|e| matches!(e, StandingEvent::Came { id, request, .. }
            if *id == c.founding() && *request == Some(asked_note))),
        "dropped, not received"
    );
}
