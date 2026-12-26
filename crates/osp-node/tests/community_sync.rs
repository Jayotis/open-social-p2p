//! Community records pulled between nodes over `osp/community/0` (ADR 0045
//! §2.4), on the simulated network. Alice writes on her node; Bob subscribes
//! to the community through Alice's; Kim subscribes through Bob's (ADR 0047
//! §4.1).
//!
//! Each pull goes from a viewing endpoint to a media endpoint, as for any
//! found post's media. Which records Bob may serve, and Kim's cursor, are
//! tested in `db::community` and `community`.

use std::path::{Path, PathBuf};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{Pulled, Received},
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, SecretKey, SignedObject,
    community::{CommunityDelete, FixtureFounding, FixtureNote},
    rpc::{
        ClientRequest, ClientResponse, CommunitySubscription, ContactAnswer, MembershipStatus,
        SubscriptionState,
    },
};

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

/// Someone with media and direct endpoints, on `net`.
async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    restart(root, net, name).await
}

async fn restart(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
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

fn founding(by: &SecretKey, name: &str, members: &[&SecretKey]) -> (SignedObject, CommunityId) {
    let founded = sign(
        by,
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: name.into(),
            members: members.iter().map(|m| m.public()).collect(),
            rules: String::new(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    );
    let id = CommunityId::of_founding(founded.id());
    (founded, id)
}

fn note(by: &SecretKey, community: CommunityId, text: &str) -> SignedObject {
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: text.into(),
        media: Vec::new(),
    });
    sign(by, Some(community), body)
}

fn delete(by: &SecretKey, community: CommunityId, target: &SignedObject) -> SignedObject {
    let body = CommunityBody::Delete(CommunityDelete {
        object: target.id(),
    });
    sign(by, Some(community), body)
}

/// Written on the owner's own node.
fn write(node: &Node, obj: &SignedObject) {
    assert!(matches!(
        node.receive_community(obj, None).unwrap(),
        Received::Stored { .. }
    ));
}

/// The kind of a record a node holds.
fn kind(node: &Node, id: &ObjectId) -> String {
    let obj = node.community_record(id).unwrap().unwrap();
    let Payload::Community(record) = obj.verify().unwrap() else {
        panic!("not a community record");
    };
    record.body.kind().to_string()
}

/// A node's live records, sorted: each node stores them in its own order.
/// Not its owner's declarations, which are its own and never travel.
fn live(node: &Node, community: &CommunityId) -> Vec<ObjectId> {
    let mut ids = node.community_live(community).unwrap();
    ids.retain(|id| !["participation", "withdrawal"].contains(&kind(node, id).as_str()));
    ids.sort();
    ids
}

/// The kinds of a node's own declarations in `community`, in order.
fn declarations(node: &Node, community: &CommunityId) -> Vec<String> {
    let mut kinds: Vec<String> = node
        .community_live(community)
        .unwrap()
        .iter()
        .map(|id| kind(node, id))
        .collect();
    kinds.retain(|k| k == "participation" || k == "withdrawal");
    kinds
}

async fn subscribe(
    node: &Node,
    community: &CommunityId,
    contact: Option<EndpointId>,
) -> CommunitySubscription {
    node.subscribe_community(community, contact).await.unwrap()
}

async fn subscriptions(node: &Node) -> Vec<CommunitySubscription> {
    let ClientResponse::Subscriptions { subscriptions, .. } =
        node.handle(ClientRequest::CommunitySubscriptions).await
    else {
        panic!("no subscriptions");
    };
    subscriptions
}

async fn ok(node: &Node, req: ClientRequest) {
    let resp = node.handle(req).await;
    assert!(matches!(resp, ClientResponse::Ok), "{resp:?}");
}

async fn pull(node: &Node) -> Pulled {
    let pulled = node.pull_communities().await.unwrap();
    assert_eq!(pulled.failed, 0, "{pulled:?}");
    pulled
}

/// Doc 42's exit for stage 2: a record from Alice reaches Kim through Bob,
/// out of order, duplicated and across restarts, and all three derive the
/// same view. Kim never shows the note Alice took back, though her delete
/// reached Kim first, and a new epoch on Bob costs Kim a list, not records.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_from_alice_reaches_kim_through_bob() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(45);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let kim = start(dir.path(), &net, "Kim").await;

    let (alice, jimmy) = (SecretKey::generate(), SecretKey::generate());
    let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice, &jimmy]);
    let oops = note(&alice, gardeners, "Oops");
    let tomatoes = note(&alice, gardeners, "Tomatoes are in");
    let beans = note(&jimmy, gardeners, "Beans too");
    let taken_back = delete(&alice, gardeners, &oops);
    for obj in [&founded, &oops, &tomatoes, &beans, &taken_back] {
        write(&alices_node, obj);
    }

    // Out of order: Alice's delete and Jimmy's note reach Kim by another
    // way first, Jimmy's before the community's founding record.
    assert_eq!(
        kim.receive_community(&beans, None).unwrap(),
        Received::Waiting {
            missing: vec![founded.id()]
        }
    );

    // Alice's node founded it, so subscribes without a contact.
    subscribe(&alices_node, &gardeners, None).await;
    // Bob's subscription pulls and checks the founding record, then the rest.
    let sub = subscribe(&bob, &gardeners, Some(media(&alices_node).await)).await;
    assert_eq!(sub.state, SubscriptionState::Active);
    let pulled = pull(&bob).await;
    assert_eq!(pulled.stored, 3, "{pulled:?}");
    assert_eq!(live(&bob, &gardeners), live(&alices_node, &gardeners));

    // Both restart before Kim pulls; the media endpoint keeps its ID.
    let bobs_media = media(&bob).await;
    bob.shutdown().await.unwrap();
    let bob = restart(dir.path(), &net, "Bob").await;
    assert_eq!(media(&bob).await, bobs_media);
    kim.shutdown().await.unwrap();
    let kim = restart(dir.path(), &net, "Kim").await;
    assert_eq!(
        kim.receive_community(&founded, None).unwrap(),
        Received::Stored { woke: 1 }
    );
    write(&kim, &taken_back);

    // The founding record is here already: active at once, through Bob.
    let sub = subscribe(&kim, &gardeners, Some(bobs_media)).await;
    assert_eq!(sub.state, SubscriptionState::Active);
    let pulled = pull(&kim).await;
    // Bob lists the founding record and both notes. Duplicated: what Kim
    // had already isn't fetched again. Not Alice's delete: it reached Bob
    // before its target, which Alice no longer serves, so he can't place
    // it. A delete travels the way its target did.
    assert_eq!(pulled.listed, 3, "{pulled:?}");
    assert_eq!(pulled.fetched, 1, "{pulled:?}");
    let want = live(&alices_node, &gardeners);
    assert_eq!(want, {
        let mut ids = vec![founded.id(), tomatoes.id(), beans.id()];
        ids.sort();
        ids
    });
    assert_eq!(live(&kim, &gardeners), want);
    assert_eq!(live(&bob, &gardeners), want);
    assert!(kim.community_record(&oops.id()).unwrap().is_none());

    // Alice writes again; it comes through after Kim restarts, and nothing
    // she has comes again.
    let more = note(&alice, gardeners, "Squash next week");
    write(&alices_node, &more);
    kim.shutdown().await.unwrap();
    let kim = restart(dir.path(), &net, "Kim").await;
    pull(&bob).await;
    let pulled = pull(&kim).await;
    assert_eq!((pulled.listed, pulled.fetched), (1, 1), "{pulled:?}");
    assert_eq!(live(&kim, &gardeners), live(&alices_node, &gardeners));

    // A new epoch on Bob: Kim lists from the start, and fetches nothing.
    bob.new_community_epoch().unwrap();
    let pulled = pull(&kim).await;
    // Six scopes since discussion has one of its own (ADR 0049, 6.0f).
    assert_eq!(pulled.new_epochs, 6, "a cursor per scope: {pulled:?}");
    assert_eq!(pulled.listed, 4, "{pulled:?}");
    assert_eq!(pulled.fetched, 0, "{pulled:?}");
    // And then carries on from where that left it.
    let pulled = pull(&kim).await;
    assert_eq!((pulled.new_epochs, pulled.listed), (0, 0), "{pulled:?}");
}

/// ADR 0045 §2.5, as `osp community fixture` and `osp community subscribe`
/// do it: Alice's node makes a test community signed by her identity and
/// subscribes to it, Kim's subscribes through Alice's, and Jimmy's note in
/// it comes through after the founding record. Both nodes say in their status that they're built for
/// testing.
#[tokio::test(flavor = "multi_thread")]
async fn a_fixture_community_syncs_between_nodes() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(52);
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
    let founded = alices_node
        .community_record(&gardeners.founding())
        .unwrap()
        .expect("the founding record is stored");
    assert_eq!(founded.signer(), alices_node.identity());
    let beans = note(&jimmy, gardeners, "Beans are in");
    write(&alices_node, &beans);

    let subscribed = kim
        .handle(ClientRequest::CommunitySubscribe {
            community: gardeners,
            contact: Some(media(&alices_node).await),
            contacts: Vec::new(),
        })
        .await;
    let ClientResponse::Subscription(sub) = subscribed else {
        panic!("not subscribed: {subscribed:?}");
    };
    assert_eq!(sub.state, SubscriptionState::Active);
    assert!(
        kim.community_record(&gardeners.founding())
            .unwrap()
            .is_some()
    );
    let pulled = pull(&kim).await;
    assert_eq!(pulled.stored, 1, "{pulled:?}");
    assert_eq!(live(&kim, &gardeners), live(&alices_node, &gardeners));
    // Each signed its own participation, kept on its own node.
    for node in [&alices_node, &kim] {
        assert_eq!(declarations(node, &gardeners), ["participation"]);
    }

    for node in [&alices_node, &kim] {
        let ClientResponse::Status(status) = node.handle(ClientRequest::Status).await else {
            panic!("no status");
        };
        assert!(status.community_fixtures);
    }
}

/// A community of 1,050 notes crosses the `ids` page of 1,000 and many
/// `get` pages of 100, and comes whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_community_bigger_than_a_page_comes_whole() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(46);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;

    let alice = SecretKey::generate();
    let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
    write(&alices_node, &founded);
    for i in 0..1_050 {
        write(&alices_node, &note(&alice, gardeners, &format!("Note {i}")));
    }

    subscribe(&alices_node, &gardeners, None).await;
    subscribe(&bob, &gardeners, Some(media(&alices_node).await)).await;
    let pulled = pull(&bob).await;
    // The founding record came with the subscription.
    assert_eq!(
        (pulled.listed, pulled.fetched, pulled.stored),
        (1_051, 1_050, 1_050),
        "{pulled:?}"
    );
    assert_eq!(live(&bob, &gardeners), live(&alices_node, &gardeners));
    let pulled = pull(&bob).await;
    assert_eq!(pulled.listed, 0, "{pulled:?}");
}

/// ADR 0047 §4.1, through every state: Kim subscribes through Alice's node
/// and pulls; subscribing again changes nothing; paused, her node neither
/// pulls nor serves Jimmy's node, which pulls from hers, and resumed it does
/// both; unsubscribed, at once neither, with her withdrawal signed and
/// nothing to pull from.
#[tokio::test(flavor = "multi_thread")]
async fn a_subscription_goes_through_every_state() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(47);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmys_node = start(dir.path(), &net, "Jimmy").await;

    let alice = SecretKey::generate();
    let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
    write(&alices_node, &founded);
    write(&alices_node, &note(&alice, gardeners, "Tomatoes are in"));
    subscribe(&alices_node, &gardeners, None).await;

    let sub = subscribe(&kim, &gardeners, Some(media(&alices_node).await)).await;
    assert_eq!(sub.state, SubscriptionState::Active);
    assert_eq!(pull(&kim).await.stored, 1);
    let row = |s: &CommunitySubscription| (s.community, s.state, s.since_ms);
    let rows: Vec<_> = subscriptions(&kim).await.iter().map(row).collect();
    assert_eq!(rows, [row(&sub)]);
    // Subscribing twice changes nothing: no second declaration.
    assert_eq!(row(&subscribe(&kim, &gardeners, None).await), row(&sub));
    assert_eq!(declarations(&kim, &gardeners), ["participation"]);
    subscribe(&jimmys_node, &gardeners, Some(media(&kim).await)).await;
    assert_eq!(pull(&jimmys_node).await.stored, 1);
    assert_eq!(
        live(&jimmys_node, &gardeners),
        live(&alices_node, &gardeners)
    );

    // Paused: Kim's node pulls nothing new, and Jimmy's gets nothing from it.
    ok(
        &kim,
        ClientRequest::CommunityPause {
            community: gardeners,
        },
    )
    .await;
    assert_eq!(
        subscriptions(&kim).await[0].state,
        SubscriptionState::Paused
    );
    let beans = note(&alice, gardeners, "Beans next");
    write(&alices_node, &beans);
    assert_eq!(pull(&kim).await, Pulled::default());
    assert!(kim.community_record(&beans.id()).unwrap().is_none());
    let squash = note(&alice, gardeners, "Squash after");
    write(&kim, &squash);
    let pulled = pull(&jimmys_node).await;
    assert_eq!((pulled.listed, pulled.stored), (0, 0), "{pulled:?}");

    // Resumed, by request or by subscribing again: both again.
    ok(
        &kim,
        ClientRequest::CommunityResume {
            community: gardeners,
        },
    )
    .await;
    assert_eq!(pull(&kim).await.stored, 1);
    ok(
        &kim,
        ClientRequest::CommunityPause {
            community: gardeners,
        },
    )
    .await;
    assert_eq!(
        subscribe(&kim, &gardeners, None).await.state,
        SubscriptionState::Active
    );
    assert_eq!(pull(&jimmys_node).await.stored, 2);
    assert_eq!(declarations(&kim, &gardeners), ["participation"]);

    // Unsubscribed: no row, nothing pulled or served, the withdrawal signed.
    ok(
        &kim,
        ClientRequest::CommunityUnsubscribe {
            community: gardeners,
        },
    )
    .await;
    assert!(subscriptions(&kim).await.is_empty());
    assert_eq!(
        declarations(&kim, &gardeners),
        ["participation", "withdrawal"]
    );
    write(&alices_node, &note(&alice, gardeners, "Peas too"));
    assert_eq!(pull(&kim).await, Pulled::default());
    write(&kim, &note(&alice, gardeners, "Onions"));
    let pulled = pull(&jimmys_node).await;
    assert_eq!((pulled.listed, pulled.stored), (0, 0), "{pulled:?}");
    let again = kim
        .handle(ClientRequest::CommunityPause {
            community: gardeners,
        })
        .await;
    assert!(matches!(again, ClientResponse::Error { .. }), "{again:?}");
}

/// Doc 23's gate: a subscription whose founding record doesn't come leaves
/// nothing. Bob's node doesn't have the community, so it's refused at once;
/// a contact out of reach leaves it checking, and when the contact comes
/// back the next round checks it and pulls.
#[tokio::test(flavor = "multi_thread")]
async fn a_founding_record_that_doesnt_come_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(48);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let kim = start(dir.path(), &net, "Kim").await;

    let alice = SecretKey::generate();
    let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
    write(&alices_node, &founded);
    let tomatoes = note(&alice, gardeners, "Tomatoes are in");
    write(&alices_node, &tomatoes);
    subscribe(&alices_node, &gardeners, None).await;

    // Bob doesn't have it, or a paused one. That answer doesn't end the
    // check (ADR 0047, amended 2026-12-22, part 3; before, it did): the
    // owner reads it, and cancels. Nothing is left.
    let bobs_media = media(&bob).await;
    let sub = subscribe(&kim, &gardeners, Some(bobs_media)).await;
    assert_eq!(sub.state, SubscriptionState::Checking);
    let answers: Vec<_> = sub
        .check
        .expect("a check")
        .contacts
        .iter()
        .map(|c| (c.endpoint, c.answer))
        .collect();
    assert_eq!(answers, [(bobs_media, ContactAnswer::NotServing)]);
    let community = gardeners;
    ok(&kim, ClientRequest::CommunityUnsubscribe { community }).await;
    assert!(subscriptions(&kim).await.is_empty());
    assert!(kim.community_live(&gardeners).unwrap().is_empty());
    assert!(kim.former_communities().unwrap().is_empty());
    // With no contact at all, there's nothing to check it through.
    assert!(kim.subscribe_community(&gardeners, None).await.is_err());

    // Alice's node is away: checking, nothing signed, and a pull round
    // does nothing for it.
    let alices_media = media(&alices_node).await;
    alices_node.shutdown().await.unwrap();
    let sub = subscribe(&kim, &gardeners, Some(alices_media)).await;
    assert_eq!(sub.state, SubscriptionState::Checking);
    let pulled = kim.pull_communities().await.unwrap();
    assert_eq!(pulled, Pulled::default());
    assert_eq!(
        subscriptions(&kim).await[0].state,
        SubscriptionState::Checking
    );
    assert!(kim.community_live(&gardeners).unwrap().is_empty());
    assert!(declarations(&kim, &gardeners).is_empty());

    // Back. Her contact is asked again 3 minutes after its last ask
    // (`community_check_contacts` moves the clock to show it); here the
    // owner cancels and subscribes again. The founding record is checked,
    // and the next round pulls the rest.
    let alices_node = restart(dir.path(), &net, "Alice").await;
    assert_eq!(media(&alices_node).await, alices_media);
    ok(&kim, ClientRequest::CommunityUnsubscribe { community }).await;
    let sub = subscribe(&kim, &gardeners, Some(alices_media)).await;
    assert_eq!(sub.state, SubscriptionState::Active);
    assert_eq!(pull(&kim).await.stored, 1);
    assert_eq!(
        subscriptions(&kim).await[0].state,
        SubscriptionState::Active
    );
    assert_eq!(live(&kim, &gardeners), live(&alices_node, &gardeners));
    assert_eq!(declarations(&kim, &gardeners), ["participation"]);
}

/// ADR 0047 §4.2's run row: Kim subscribes through Bob and ends up pulling
/// from a peer other than Bob, Carol, whom Bob referred, with Bob and the
/// founder offline. Carol gets her chance in the first round after the
/// referral, and serving checked records makes Bob, then Carol, Kim's
/// partners.
#[tokio::test(flavor = "multi_thread")]
async fn a_referred_peer_keeps_the_community_going_without_bob_or_the_founder() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(49);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let carol = start(dir.path(), &net, "Carol").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let (alices_media, bobs_media) = (media(&alices_node).await, media(&bob).await);
    let (carols_media, kims_media) = (media(&carol).await, media(&kim).await);

    let alice = SecretKey::generate();
    let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
    write(&alices_node, &founded);
    write(&alices_node, &note(&alice, gardeners, "Tomatoes are in"));
    subscribe(&alices_node, &gardeners, None).await;
    for node in [&bob, &carol] {
        subscribe(node, &gardeners, Some(alices_media)).await;
        pull(node).await;
    }

    // Bob's owner adds Carol, and later Kim, as contacts; each becomes
    // reachable to Bob by serving him a checked record.
    let contact = |endpoint| ClientRequest::CommunityContact {
        community: gardeners,
        endpoint,
    };
    ok(&bob, contact(carols_media)).await;
    pull(&bob).await;
    subscribe(&kim, &gardeners, Some(bobs_media)).await;
    ok(&bob, contact(kims_media)).await;
    pull(&bob).await;
    let (reachable, potential) = bob.community_peers(&gardeners).unwrap();
    assert!(potential.is_empty(), "{potential:?}");
    for peer in [alices_media, carols_media, kims_media] {
        assert!(reachable.contains(&peer), "{reachable:?}");
    }

    // Kim pulls from Bob, who refers Alice and Carol to her.
    assert_eq!(pull(&kim).await.stored, 1);
    let (reachable, mut potential) = kim.community_peers(&gardeners).unwrap();
    assert_eq!(reachable, [bobs_media]);
    potential.sort();
    let mut referred = vec![alices_media, carols_media];
    referred.sort();
    assert_eq!(potential, referred);
    assert_eq!(kim.community_partners(&gardeners).unwrap(), [bobs_media]);

    // Alice writes once more; only Carol pulls it. Then Alice and Bob go.
    let late = note(&alice, gardeners, "Squash next week");
    write(&alices_node, &late);
    assert_eq!(pull(&carol).await.stored, 1);
    alices_node.shutdown().await.unwrap();
    bob.shutdown().await.unwrap();

    // Kim's next round tries a referred peer; Alice's absence gives her
    // place to Carol at once.
    let pulled = kim.pull_communities().await.unwrap();
    assert_eq!(pulled.stored, 1, "{pulled:?}");
    assert!(kim.community_record(&late.id()).unwrap().is_some());
    let (reachable, _) = kim.community_peers(&gardeners).unwrap();
    assert!(reachable.contains(&carols_media), "{reachable:?}");
    assert!(
        kim.community_partners(&gardeners)
            .unwrap()
            .contains(&carols_media)
    );
}

/// Asking is no relationship (ADR 0047 §4.2): Mallory's node subscribes
/// through Kim's, pulling the founding record as any viewer could, and is
/// in none of Kim's tables. Pulling from her, it introduces itself and asks
/// for referrals: that makes it a potential peer of Kim's and nothing more.
/// It gets no referrals, isn't reachable until Kim's node reaches it, and
/// is no one's partner.
#[tokio::test(flavor = "multi_thread")]
async fn asking_is_no_relationship_and_an_introduction_only_a_lead() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(50);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let mallory = start(dir.path(), &net, "Mallory").await;
    let (alices_media, kims_media) = (media(&alices_node).await, media(&kim).await);
    let mallorys_media = media(&mallory).await;

    let alice = SecretKey::generate();
    let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
    write(&alices_node, &founded);
    write(&alices_node, &note(&alice, gardeners, "Tomatoes are in"));
    subscribe(&alices_node, &gardeners, None).await;
    subscribe(&kim, &gardeners, Some(alices_media)).await;
    pull(&kim).await;

    let nowhere = |node: &Node| {
        let (reachable, potential) = node.community_peers(&gardeners).unwrap();
        !reachable.contains(&mallorys_media)
            && !potential.contains(&mallorys_media)
            && !node
                .community_partners(&gardeners)
                .unwrap()
                .contains(&mallorys_media)
    };
    subscribe(&mallory, &gardeners, Some(kims_media)).await;
    assert!(nowhere(&kim) && nowhere(&alices_node));

    assert_eq!(pull(&mallory).await.stored, 1);
    // Mallory asked Kim for referrals after pulling, and got none.
    assert_eq!(
        mallory.community_peers(&gardeners).unwrap(),
        (vec![kims_media], vec![])
    );
    let (reachable, potential) = kim.community_peers(&gardeners).unwrap();
    assert_eq!(reachable, [alices_media]);
    assert_eq!(potential, [mallorys_media]);
    // Kim's partner is Alice, who served her records she lacked.
    assert_eq!(kim.community_partners(&gardeners).unwrap(), [alices_media]);
    assert!(nowhere(&alices_node));

    // Kim's answer said she took Mallory's introduction (ADR 0047 §4.2,
    // amended for run E). It made Mallory nothing to Kim but a potential
    // peer, as above.
    let sent = mallory.community_diag().intros_sent;
    assert_eq!((sent.sent, sent.accepted), (1, 1), "{sent:?}");
    // Mallory, short of peers, still introduces itself, but not again to
    // Kim within the day: another checked pull from Kim sends none.
    write(&kim, &note(&alice, gardeners, "Beans next"));
    assert_eq!(pull(&mallory).await.stored, 1);
    let sent = mallory.community_diag().intros_sent;
    assert_eq!((sent.sent, sent.acknowledged), (1, 1), "{sent:?}");
    assert!(mallory.community_introducing(&gardeners));
    let (_, potential) = kim.community_peers(&gardeners).unwrap();
    assert_eq!(potential, [mallorys_media]);
}

/// The vouchers in `community` a node holds, walked or not.
fn vouchers(node: &Node, community: &CommunityId) -> Vec<ObjectId> {
    let mut ids = node.community_live(community).unwrap();
    ids.retain(|id| kind(node, id) == "membership_voucher");
    ids
}

/// ADR 0048 §5.2 on real nodes. Alice founds Gardeners with herself and Bob
/// as members. Kim's node served Alice's on two days: nothing is signed. On
/// a third, Alice's node signs a voucher for Kim on her founding standing,
/// walks it to valid and serves it; Bob's node pulls it, walks it, and
/// serves it in turn to Jo's. Once Alice turns vouching off, nothing more is
/// signed; once she turns it on again, the voucher due is.
#[tokio::test(flavor = "multi_thread")]
async fn a_founding_members_node_vouches_after_three_days_of_work() {
    const DAY: i64 = osp_proto::standing::DAY_MS;
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(71);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let (kim, sam) = (SecretKey::generate(), SecretKey::generate());
    let ClientResponse::Community { id: gardeners } = alices_node
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alices_node.identity(), bob.identity()],
        })
        .await
    else {
        panic!("no community made");
    };

    let now = osp_proto::clock::now_ms();
    for d in [2, 1] {
        alices_node
            .fixture_work(&gardeners, &kim.public(), now - d * DAY)
            .unwrap();
    }
    assert_eq!(alices_node.community_vouch_now().unwrap(), 0);
    alices_node
        .fixture_work(&gardeners, &kim.public(), now)
        .unwrap();
    assert_eq!(alices_node.community_vouch_now().unwrap(), 1);
    // Due once: it's held now.
    assert_eq!(alices_node.community_vouch_now().unwrap(), 0);
    let signed = vouchers(&alices_node, &gardeners);
    assert_eq!(signed.len(), 1);
    let obj = alices_node.community_record(&signed[0]).unwrap().unwrap();
    assert_eq!(obj.signer(), alices_node.identity());
    let Payload::Community(record) = obj.verify().unwrap() else {
        panic!("not a community record");
    };
    let CommunityBody::MembershipVoucher(v) = record.body else {
        panic!("not a voucher");
    };
    assert_eq!(v.subject, kim.public());
    assert_eq!(v.renews, None);
    assert_eq!(v.issuer_basis, osp_proto::standing::IssuerBasis::Founding);
    alices_node.walk_community_vouchers(&gardeners).unwrap();

    subscribe(&bob, &gardeners, Some(media(&alices_node).await)).await;
    pull(&bob).await;
    assert_eq!(vouchers(&bob, &gardeners), signed);
    subscribe(&jo, &gardeners, Some(media(&bob).await)).await;
    pull(&jo).await;
    assert_eq!(vouchers(&jo, &gardeners), signed, "Bob's node serves it");

    let set = |community, on| ClientRequest::CommunityVouching { community, on };
    ok(&alices_node, set(gardeners, false)).await;
    let membership = subscriptions(&alices_node).await[0]
        .membership
        .clone()
        .unwrap();
    assert!(!membership.vouching);
    assert_eq!(membership.status, MembershipStatus::Member, "as before");
    for d in [2, 1, 0] {
        alices_node
            .fixture_work(&gardeners, &sam.public(), now - d * DAY)
            .unwrap();
    }
    assert_eq!(alices_node.community_vouch_now().unwrap(), 0);
    ok(&alices_node, set(gardeners, true)).await;
    let membership = subscriptions(&alices_node).await[0]
        .membership
        .clone()
        .unwrap();
    assert!(membership.vouching);
    assert_eq!(alices_node.community_vouch_now().unwrap(), 1);
    let elsewhere = set(CommunityId::from_bytes([9; 32]), false);
    let resp = alices_node.handle(elsewhere).await;
    assert!(
        matches!(&resp, ClientResponse::Error { message } if message.contains("not subscribed")),
        "{resp:?}"
    );
}

/// ADR 0048 §5.1 on real nodes. Alice founds Gardeners. Bob's node pulls
/// it from Alice's: everything it got was Alice's own, so Alice's node is
/// credited nothing by Bob's (choice 2). Jo's node pulls it from Bob's:
/// Alice's records, which Jo lacked, served by Bob's endpoint. Jo's node
/// asks that endpoint whose work it was, gets Bob, signed by the endpoint
/// and bound by Bob's profile, and credits Bob with today, once. Pulling
/// again changes nothing, and the assignment is reused, not asked again.
#[tokio::test(flavor = "multi_thread")]
async fn work_served_is_credited_to_the_days_worker_and_not_for_own_records() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(73);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let ClientResponse::Community { id: gardeners } = alices_node
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alices_node.identity(), bob.identity()],
        })
        .await
    else {
        panic!("no community made");
    };
    let today = osp_proto::work::day_of(osp_proto::clock::now_ms());

    subscribe(&bob, &gardeners, Some(media(&alices_node).await)).await;
    pull(&bob).await;
    pull(&bob).await;
    assert_eq!(
        bob.community_work_rows(&gardeners, &alices_node.identity())
            .unwrap(),
        [],
        "only Alice's own records came from Alice's node"
    );

    subscribe(&jo, &gardeners, Some(media(&bob).await)).await;
    pull(&jo).await;
    assert_eq!(
        jo.community_work_rows(&gardeners, &bob.identity()).unwrap(),
        [(today, 1)],
        "Bob's endpoint served Jo's node Alice's records"
    );
    assert_eq!(
        jo.community_work_rows(&gardeners, &alices_node.identity())
            .unwrap(),
        []
    );
    pull(&jo).await;
    assert_eq!(
        jo.community_work_rows(&gardeners, &bob.identity()).unwrap(),
        [(today, 1)]
    );
}
