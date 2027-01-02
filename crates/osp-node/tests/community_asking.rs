//! Asking for a sponsor (ADR 0048, 5.5; Doc 46, R5), on the simulated network
//! with real nodes.
//!
//! Alice founded Gardeners and Bob is a Writer there. Kim is a member and no
//! Writer, so a post of hers needs a sponsor. She asks Bob.
//!
//! - **It goes to Bob's node and to no other,** and nothing in the community
//!   says it.
//! - **He sponsors it,** and it's placed without another word of hers.
//! - **He says no,** she takes it back, or 14 days pass: then a sponsorship
//!   that still comes places nothing. She's told of it, and places the post
//!   herself if she wants.
//! - **His node is off:** it's asked once it's back.
//! - **A no from anybody else** counts for nothing, and somebody Bob blocked
//!   gets the answer that anyone does.
//! - **What his node answers tells nobody what he keeps to himself,** as that
//!   he has paused the community, and a stranger whose node never answers
//!   holds up nothing of his (`strangers`).
//!
//! The clock is moved here, so this file holds one test.

#[path = "support/stranger.rs"]
mod stranger;

use std::{path::Path, time::Duration};

use iroh::{
    Endpoint, EndpointId, RelayMode,
    endpoint::{Connection, presets},
    protocol::{AcceptError, ProtocolHandler, Router},
};
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, OspCode, Payload, Person, PublicKey,
    SOCIAL_ALPN, SecretKey, SignedObject,
    community::FixtureFounding,
    rpc::{
        ActivityWhat, AskInfo, AskStanding, BlockTarget, ClientRequest, ClientResponse, MayPost,
        NotGiven, NotPlacedYet, PlacedIn, PlacedState, SponsorRequest,
    },
    social::{SocialRequest, SocialResponse, SponsorAnswer},
};

const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = root.join(name);
    Node::init(&home, &config).unwrap();
    again(root, net, name).await
}

async fn again(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&root.join(name), sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

fn now() -> u64 {
    osp_proto::clock::now_ms() as u64
}

/// Gardeners, founded now on `node`, which subscribes to it.
async fn found(
    node: &Node,
    founder: PublicKey,
    writer: PublicKey,
    members: Vec<PublicKey>,
) -> CommunityId {
    let key = SecretKey::generate();
    let founded = SignedObject::sign(
        &key,
        &Payload::Community(CommunityRecord {
            actor: key.public(),
            published: osp_proto::rfc3339_from_ms(now()),
            community: None,
            body: CommunityBody::FixtureFounding(FixtureFounding {
                name: "Gardeners".into(),
                members,
                rules: String::new(),
                founders: vec![founder],
                writers: vec![writer],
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

async fn call(node: &Node, req: ClientRequest) -> ClientResponse {
    match node.handle(req).await {
        ClientResponse::Error { message } => panic!("{message}"),
        resp => resp,
    }
}

async fn refused(node: &Node, req: ClientRequest, why: &str) {
    match node.handle(req).await {
        ClientResponse::Error { message } => assert!(message.contains(why), "{message}"),
        resp => panic!("{resp:?}"),
    }
}

async fn pull(nodes: &[&Node]) {
    for node in nodes {
        node.pull_communities().await.unwrap();
    }
}

async fn post(node: &Node, content: &str) -> ObjectId {
    let req = ClientRequest::Post {
        content: content.into(),
        attachments: Vec::new(),
        uploads: Vec::new(),
        upload: None,
    };
    match call(node, req).await {
        ClientResponse::Posted { id } => id,
        other => panic!("{other:?}"),
    }
}

/// Where `post` stands in the one community here.
async fn place(node: &Node, post: ObjectId) -> Option<PlacedIn> {
    match call(node, ClientRequest::Show { id: post }).await {
        ClientResponse::Item { mut item } => item.places.pop(),
        other => panic!("{other:?}"),
    }
}

async fn requests(node: &Node) -> Vec<SponsorRequest> {
    match call(node, ClientRequest::SponsorRequests).await {
        ClientResponse::SponsorRequests { requests } => requests,
        other => panic!("{other:?}"),
    }
}

/// Whether she can post there, or `post` of hers, in the one community here.
async fn may(node: &Node, post: Option<ObjectId>) -> MayPost {
    match call(node, ClientRequest::CommunityDestinations { post }).await {
        ClientResponse::CommunityDestinations { communities } => communities[0].may,
        other => panic!("{other:?}"),
    }
}

/// Every row of `node`'s community tables, but for those of what's asked
/// between people.
fn community_rows(node: &Node) -> Vec<(String, u64)> {
    let mut rows = node.community_table_rows().unwrap();
    rows.retain(|(table, _)| table.starts_with("community_record"));
    rows
}

/// What `node`'s Activity says of sponsors, the latest change first: a post
/// to sponsor, or what came of a request, and whether it's unread.
async fn told(node: &Node) -> Vec<(ObjectId, Option<(AskStanding, bool)>, String, bool)> {
    let req = ClientRequest::Activity {
        before: None,
        limit: None,
        communities: true,
    };
    let ClientResponse::Activity { entries, .. } = call(node, req).await else {
        panic!("not a page of Activity");
    };
    let about = entries.into_iter().filter_map(|e| match e.what {
        ActivityWhat::SponsorAsked { post, author, .. } => Some((post, None, author.name, !e.read)),
        ActivityWhat::SponsorAnswered {
            post,
            sponsor,
            answer,
            waits,
            ..
        } => Some((post, Some((answer, waits)), sponsor.name, !e.read)),
        _ => None,
    });
    about.collect()
}

/// Waits for what one node tells another by itself.
async fn until(what: &str, mut is: impl AsyncFnMut() -> bool) {
    for _ in 0..200 {
        if is().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("not within 10 seconds: {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_open_request_places_a_post_by_itself() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(648);
    let alice = start(dir.path(), &net, "Alice").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let (a, b, k) = (alice.identity(), bob.identity(), kim.identity());
    let gardeners = found(&alice, a, b, vec![a, b, k]).await;
    let (alices, bobs) = (media(&alice).await, media(&bob).await);
    for node in [&bob, &kim] {
        node.subscribe_community(&gardeners, Some(alices))
            .await
            .unwrap();
    }
    let contact = ClientRequest::CommunityContact {
        community: gardeners,
        endpoint: bobs,
    };
    call(&kim, contact).await;

    let ask = async |post: ObjectId, note: &str| -> ClientResponse {
        let req = ClientRequest::CommunityAskSponsor {
            community: gardeners,
            post,
            sponsor: b,
            note: note.into(),
        };
        kim.handle(req).await
    };
    let asked = async |post: ObjectId| -> AskStanding {
        match ask(post, "").await {
            ClientResponse::SponsorAsk { ask } => ask.state,
            other => panic!("{other:?}"),
        }
    };
    let sponsors = async || match call(
        &kim,
        ClientRequest::CommunitySponsors {
            community: gardeners,
        },
    )
    .await
    {
        ClientResponse::SponsorsToAsk { people } => people,
        other => panic!("{other:?}"),
    };
    let answer = async |post: ObjectId, yes: bool| {
        let req = ClientRequest::SponsorAnswer {
            community: gardeners,
            post,
            yes,
        };
        call(&bob, req).await
    };
    // Bob sponsors it without having been asked, or after that was over.
    let sponsor = async |post: ObjectId| {
        let req = ClientRequest::CommunitySponsor {
            community: gardeners,
            post,
            author: k,
        };
        call(&bob, req).await
    };
    // Each node hears what the others have, and Kim's list is read.
    let rounds = async || {
        pull(&[&kim, &bob, &alice, &kim, &bob, &alice, &kim]).await;
    };

    // Nobody's node is known to hers, until Bob has posted there: his
    // profile goes along with that.
    rounds().await;
    assert!(sponsors().await.is_empty());
    let tomatoes = post(&kim, "Tomatoes are in").await;
    refused(
        &kim,
        ClientRequest::CommunityAskSponsor {
            community: gardeners,
            post: tomatoes,
            sponsor: b,
            note: String::new(),
        },
        "no node is known",
    )
    .await;
    assert_eq!(place(&kim, tomatoes).await, None, "nothing was begun");
    let bobs_post = ClientRequest::PostIn {
        communities: vec![gardeners],
        content: "Who has seeds?".into(),
        attachments: Vec::new(),
        uploads: Vec::new(),
        upload: None,
    };
    call(&bob, bobs_post).await;
    rounds().await;
    let people = sponsors().await;
    assert_eq!(people.len(), 1, "{people:?}");
    assert_eq!(people[0].person.identity, b);
    assert_eq!(people[0].person.name.as_deref(), Some("Bob"));

    // She asks, and his node has it. Nobody else's has, and the community
    // knows nothing of it.
    let before = [&alice, &bob, &kim].map(community_rows);
    let note = "Could you have a look?";
    let ClientResponse::SponsorAsk { ask: first } = ask(tomatoes, note).await else {
        panic!("not asked");
    };
    assert_eq!(first.state, AskStanding::Asked);
    assert_eq!(first.sponsor.name.as_deref(), Some("Bob"));
    rounds().await;
    assert_eq!([&alice, &bob, &kim].map(community_rows), before);
    assert!(requests(&alice).await.is_empty());
    let there = place(&kim, tomatoes).await.unwrap();
    assert_eq!(there.state, PlacedState::Waiting);
    assert_eq!(there.why, Some(NotPlacedYet::NeedsSponsor));
    assert_eq!(there.ask, Some(first));
    assert_eq!(there.sponsored_by, None);

    // His Activity tells him, and nobody else's.
    let to_bob = (tomatoes, None, "Kim".to_string(), true);
    assert_eq!(told(&bob).await, [to_bob]);
    assert!(told(&alice).await.is_empty() && told(&kim).await.is_empty());
    let all = requests(&bob).await;
    assert_eq!(all.len(), 1, "{all:?}");
    let SponsorRequest {
        author,
        content,
        note: noted,
        community_name,
        code,
        ..
    } = &all[0];
    assert_eq!((author.identity, author.name.as_deref()), (k, Some("Kim")));
    assert_eq!(
        (content.as_str(), noted.as_str()),
        ("Tomatoes are in", note)
    );
    assert_eq!(community_name.as_deref(), Some("Gardeners"));
    let OspCode::Post { id, by } = code.parse().unwrap() else {
        panic!("{code}");
    };
    assert_eq!(
        (id, by.actor, by.node.id),
        (tomatoes, k, kim.addr().await.id)
    );

    // One at a time: for that post, and of her with him.
    let second = ask(tomatoes, "").await;
    assert!(
        matches!(&second, ClientResponse::Error { message } if message.contains("already")),
        "{second:?}"
    );
    let beans = post(&kim, "Beans next").await;
    assert_eq!(asked(beans).await, AskStanding::OneOpen);
    let there = place(&kim, beans).await.unwrap();
    assert_eq!(there.state, PlacedState::NotThere);

    // He sponsors it, and it's there without another word of hers.
    let given = answer(tomatoes, true).await;
    assert!(
        matches!(given, ClientResponse::Sponsored { .. }),
        "{given:?}"
    );
    assert!(requests(&bob).await.is_empty());
    rounds().await;
    let there = place(&kim, tomatoes).await.unwrap();
    assert!(
        matches!(
            there.state,
            PlacedState::Unconfirmed | PlacedState::Confirmed
        ),
        "{there:?}"
    );
    assert_eq!(there.ask.unwrap().state, AskStanding::Sponsored);
    // That's told too, and he has nothing left to answer. What she read as
    // she asked isn't new to her.
    let bob_said = |post, answer, waits, unread| {
        let who = "Bob".to_string();
        (post, Some((answer, waits)), who, unread)
    };
    assert!(told(&bob).await.is_empty());
    assert_eq!(
        told(&kim).await,
        [
            bob_said(tomatoes, AskStanding::Sponsored, false, true),
            bob_said(beans, AskStanding::OneOpen, false, false),
        ]
    );
    let it_is_there = ask(tomatoes, "").await;
    assert!(
        matches!(it_is_there, ClientResponse::Error { .. }),
        "{it_is_there:?}"
    );
    // She takes it out. That's how it stands then, and not that Bob
    // sponsored it, though with that she can still put it back herself.
    let take_out = ClientRequest::CommunityWithdraw {
        community: gardeners,
        post: tomatoes,
    };
    call(&kim, take_out).await;
    let out = place(&kim, tomatoes).await.unwrap();
    assert_eq!(
        (out.state, out.why, &out.sponsored_by),
        (PlacedState::TakenOut, None, &None),
        "{out:?}"
    );

    // One she wrote for Gardeners, before she or her node knew that it needs
    // a sponsor, waits for one. She can ask for it then, and only then.
    let squash = match call(
        &kim,
        ClientRequest::PostIn {
            communities: vec![gardeners],
            content: "Squash".into(),
            attachments: Vec::new(),
            uploads: Vec::new(),
            upload: None,
        },
    )
    .await
    {
        ClientResponse::Posted { id } => id,
        other => panic!("{other:?}"),
    };
    let there = place(&kim, squash).await.unwrap();
    assert_eq!(
        (there.state, there.why, there.ask),
        (PlacedState::Waiting, Some(NotPlacedYet::NeedsSponsor), None)
    );
    assert_eq!(may(&kim, Some(squash)).await, MayPost::NeedsSponsor);
    assert_eq!(asked(squash).await, AskStanding::Asked);
    assert_eq!(may(&kim, Some(squash)).await, MayPost::There);
    // She sees a mistake in it, deletes it, and asks about a new one at once.
    // His node takes one of hers at a time, and hears first that the other
    // is over.
    call(&kim, ClientRequest::Delete { id: squash }).await;
    let corrected = post(&kim, "Squashes").await;
    assert_eq!(asked(corrected).await, AskStanding::Asked);
    let posts: Vec<ObjectId> = requests(&bob).await.iter().map(|r| r.post).collect();
    assert_eq!(posts, [corrected]);
    let back = ClientRequest::CommunityAskSponsorBack {
        community: gardeners,
        post: corrected,
    };
    call(&kim, back).await;
    until("he isn't asked any more", async || {
        requests(&bob).await.is_empty()
    })
    .await;
    // Three new ones an hour from one person.
    osp_proto::clock::advance(HOUR);

    // What comes after a request is over places nothing by itself.
    let places_nothing = async |post: ObjectId| {
        sponsor(post).await;
        rounds().await;
        let there = place(&kim, post).await.unwrap();
        assert_eq!(there.state, PlacedState::NotThere, "{there:?}");
        let by = there.sponsored_by.clone().unwrap();
        assert_eq!(by.name.as_deref(), Some("Bob"));
        let waits = bob_said(post, AskStanding::Sponsored, true, true);
        assert_eq!(told(&kim).await[0], waits, "she's asked to say so");
        rounds().await;
        assert_eq!(place(&kim, post).await.unwrap(), there);
    };

    // He says no to the next.
    assert_eq!(asked(beans).await, AskStanding::Asked);
    assert!(matches!(answer(beans, false).await, ClientResponse::Ok));
    assert!(requests(&bob).await.is_empty());
    until("her node hears the no", async || {
        let ask = place(&kim, beans).await.unwrap().ask;
        matches!(
            ask,
            Some(AskInfo {
                state: AskStanding::No,
                ..
            })
        )
    })
    .await;
    let no = bob_said(beans, AskStanding::No, false, true);
    assert_eq!(told(&kim).await[0], no);
    places_nothing(beans).await;
    // Asked again, his node says it again, and he isn't bothered.
    // And then she says so herself.
    let req = ClientRequest::CommunityPlace {
        community: gardeners,
        post: beans,
    };
    call(&kim, req).await;
    rounds().await;
    let there = place(&kim, beans).await.unwrap();
    assert!(
        matches!(
            there.state,
            PlacedState::Unconfirmed | PlacedState::Confirmed
        ),
        "{there:?}"
    );
    // That he had said no first is over, wherever it's told.
    assert_eq!(there.ask.unwrap().state, AskStanding::Sponsored);
    let after_all = bob_said(beans, AskStanding::Sponsored, false, true);
    assert_eq!(told(&kim).await[0], after_all);

    // She asks him about another, and Alice sponsors it meanwhile. It's
    // there by that, so Kim hears of it, and Bob has nothing to answer.
    let leeks = post(&kim, "Leeks").await;
    assert_eq!(asked(leeks).await, AskStanding::Asked);
    let by_alice = ClientRequest::CommunitySponsor {
        community: gardeners,
        post: leeks,
        author: k,
    };
    call(&alice, by_alice).await;
    rounds().await;
    let there = place(&kim, leeks).await.unwrap();
    assert!(
        matches!(
            there.state,
            PlacedState::Unconfirmed | PlacedState::Confirmed
        ),
        "{there:?}"
    );
    let sponsored = (AskStanding::Sponsored, false);
    let nameless = String::new(); // She has never posted there.
    assert_eq!(
        told(&kim).await[0],
        (leeks, Some(sponsored), nameless, true)
    );
    until("he isn't asked about the leeks any more", async || {
        call(&kim, ClientRequest::Sync).await;
        requests(&bob).await.is_empty()
    })
    .await;
    let turnips = post(&kim, "Turnips").await;
    assert_eq!(asked(turnips).await, AskStanding::Asked);
    answer(turnips, false).await;
    until("the no to the turnips", async || {
        place(&kim, turnips).await.unwrap().ask.unwrap().state == AskStanding::No
    })
    .await;
    assert_eq!(asked(turnips).await, AskStanding::No);
    assert!(requests(&bob).await.is_empty());
    osp_proto::clock::advance(HOUR);

    // She takes one back: it's gone from his list, and nothing waits.
    let peas = post(&kim, "Peas").await;
    assert_eq!(asked(peas).await, AskStanding::Asked);
    assert_eq!(requests(&bob).await.len(), 1);
    let back = ClientRequest::CommunityAskSponsorBack {
        community: gardeners,
        post: peas,
    };
    call(&kim, back.clone()).await;
    assert_eq!(place(&kim, peas).await, None);
    until("his node hears that it's over", async || {
        requests(&bob).await.is_empty()
    })
    .await;
    refused(&kim, back, "no request").await;
    places_nothing(peas).await;
    let gone = answer(peas, true).await;
    assert!(
        matches!(
            gone,
            ClientResponse::NotGiven {
                why: NotGiven::Gone,
                ..
            }
        ),
        "{gone:?}"
    );

    // The same if she says that it shouldn't go there.
    let radish = post(&kim, "Radish").await;
    assert_eq!(asked(radish).await, AskStanding::Asked);
    call(
        &kim,
        ClientRequest::CommunityPlaceCancel {
            community: gardeners,
            post: radish,
        },
    )
    .await;
    assert_eq!(place(&kim, radish).await, None);
    until("his node hears of that too", async || {
        call(&kim, ClientRequest::Sync).await;
        requests(&bob).await.is_empty()
    })
    .await;
    places_nothing(radish).await;
    let sponsored = ask(radish, "").await;
    assert!(
        matches!(&sponsored, ClientResponse::Error { message } if message.contains("already")),
        "{sponsored:?}"
    );

    // While Gardeners is paused on his node, she hears nothing of that: his
    // node has her request, and he reads it once he resumes.
    let pause = ClientRequest::CommunityPause {
        community: gardeners,
    };
    call(&bob, pause).await;
    let onions = post(&kim, "Onions").await;
    assert_eq!(asked(onions).await, AskStanding::Asked);
    assert!(requests(&bob).await.is_empty() && told(&bob).await.is_empty());
    let resume = ClientRequest::CommunityResume {
        community: gardeners,
    };
    call(&bob, resume).await;
    until("he can read it", async || {
        pull(&[&bob]).await;
        requests(&bob).await.len() == 1
    })
    .await;
    assert_eq!(told(&bob).await.len(), 1);
    // She blocks him: nothing more is asked of him, and what he sponsors
    // isn't offered to her.
    let bob_himself = BlockTarget::Account { actor: b };
    let block = ClientRequest::Block {
        target: bob_himself,
    };
    call(&kim, block).await;
    assert_eq!(place(&kim, onions).await, None);
    until("his node hears that it's over", async || {
        call(&kim, ClientRequest::Sync).await;
        requests(&bob).await.is_empty()
    })
    .await;
    sponsor(onions).await;
    rounds().await;
    assert_eq!(place(&kim, onions).await, None);
    let of_others: Vec<ObjectId> = told(&kim).await.into_iter().map(|t| t.0).collect();
    assert_eq!(of_others, [leeks], "nothing of somebody she blocked");
    let unblock = ClientRequest::Unblock {
        target: bob_himself,
    };
    call(&kim, unblock).await;
    let offered = place(&kim, onions).await.unwrap();
    assert_eq!(offered.state, PlacedState::NotThere);
    assert!(offered.sponsored_by.is_some());
    osp_proto::clock::advance(HOUR);

    // A no from a node that wasn't asked counts for nothing.
    let kale = post(&kim, "Kale").await;
    assert_eq!(asked(kale).await, AskStanding::Asked);
    let (kims, mallory) = (kim.addr().await.id, SecretKey::generate());
    let no = SocialRequest::NotSponsored {
        community: gardeners,
        post: kale,
    };
    let said = stranger::ask_node(&net, &mallory, kims, &no).await;
    assert!(matches!(said, SocialResponse::Ok), "{said:?}");
    let ask_now = place(&kim, kale).await.unwrap().ask.unwrap();
    assert_eq!(ask_now.state, AskStanding::Asked);
    // Nor does what somebody else takes back.
    let not_hers = SocialRequest::AskSponsorBack {
        community: gardeners,
        post: kale,
    };
    let bobs_node = bob.addr().await.id;
    stranger::ask_node(&net, &mallory, bobs_node, &not_hers).await;
    assert_eq!(requests(&bob).await.len(), 1);

    // Bob blocks Kim: he isn't shown it, and she's answered as anyone.
    call(
        &bob,
        ClientRequest::Block {
            target: BlockTarget::Account { actor: k },
        },
    )
    .await;
    assert!(requests(&bob).await.is_empty());
    let leek = post(&kim, "Leek").await;
    assert_eq!(asked(leek).await, AskStanding::OneOpen);
    call(
        &bob,
        ClientRequest::Unblock {
            target: BlockTarget::Account { actor: k },
        },
    )
    .await;
    assert_eq!(requests(&bob).await.len(), 1);

    // Mallory's node asks with a profile that isn't of its owner, and in the
    // name of a post that isn't theirs.
    let (who, node) = (SecretKey::generate(), mallory.public());
    let profile = |nodes: Vec<EndpointId>| {
        let person = Person {
            actor: who.public(),
            name: "Mallory".into(),
            summary: None,
            discoverable: false,
            nodes,
            media_endpoints: Vec::new(),
            published: osp_proto::rfc3339_from_ms(now()),
            icon: None,
            attachment: Vec::new(),
        };
        SignedObject::sign(&who, &Payload::Person(person)).unwrap()
    };
    let words = |by: &SecretKey| {
        let note = osp_proto::Note {
            actor: by.public(),
            content: "Buy these".into(),
            published: osp_proto::rfc3339_from_ms(now()),
            attachment: Vec::new(),
            in_reply_to: None,
        };
        SignedObject::sign(by, &Payload::Note(note)).unwrap()
    };
    for (post, profile, taken) in [
        (words(&who), profile(vec![kims]), false),
        (words(&SecretKey::generate()), profile(vec![node]), false),
        (words(&who), profile(vec![node]), true),
    ] {
        let req = SocialRequest::AskSponsor {
            community: gardeners,
            post,
            profile,
            note: String::new(),
            open_ms: 1000,
        };
        let said = stranger::ask_node(&net, &mallory, bobs_node, &req).await;
        let asked = matches!(
            said,
            SocialResponse::SponsorAsked {
                answer: SponsorAnswer::Asked
            }
        );
        assert_eq!(asked, taken, "{said:?}");
    }
    // Somebody he knows comes first, and each is shown with what his node
    // knows of them, and not with what they say of themselves alone.
    let all = requests(&bob).await;
    let known: Vec<_> = all
        .iter()
        .map(|r| (r.author.identity, r.followed, r.member))
        .collect();
    assert_eq!(known, [(k, false, true), (who.public(), false, false)]);

    // 14 days without an answer, and it's over on both sides.
    osp_proto::clock::advance(DAY * 14);
    let ask_now = place(&kim, kale).await.unwrap().ask.unwrap();
    assert_eq!(ask_now.state, AskStanding::OutOfTime);
    assert!(requests(&bob).await.is_empty());
    places_nothing(kale).await;
    // The one she took out needs a sponsor again by now.
    let out = place(&kim, tomatoes).await.unwrap();
    assert_eq!(
        (out.state, out.why),
        (PlacedState::TakenOut, Some(NotPlacedYet::NeedsSponsor))
    );
    assert_eq!(may(&kim, Some(tomatoes)).await, MayPost::NeedsSponsor);

    // His node is off as she asks. It has it once it's back.
    bob.shutdown().await.unwrap();
    let chard = post(&kim, "Chard").await;
    let req = ClientRequest::CommunityAskSponsor {
        community: gardeners,
        post: chard,
        sponsor: b,
        note: String::new(),
    };
    let ClientResponse::SponsorAsk { ask: sent } = call(&kim, req).await else {
        panic!("not asked");
    };
    assert_eq!(sent.state, AskStanding::OnItsWay);
    let bob = again(dir.path(), &net, "Bob").await;
    until("it reaches his node", async || {
        call(&kim, ClientRequest::Sync).await;
        place(&kim, chard).await.unwrap().ask.unwrap().state == AskStanding::Asked
    })
    .await;
    assert_eq!(requests(&bob).await.len(), 1);
    strangers(&net, &bob, &kim, gardeners, chard).await;
    for node in [alice, bob, kim] {
        node.shutdown().await.unwrap();
    }
}

/// Somebody nobody has heard of, whose node `node` is, asks for a sponsor of
/// "Buy these": what their node sends.
fn from_nobody(
    who: &SecretKey,
    node: EndpointId,
    community: CommunityId,
    open_for: Duration,
) -> SocialRequest {
    let person = Person {
        actor: who.public(),
        name: " ".into(),
        summary: None,
        discoverable: false,
        nodes: vec![node],
        media_endpoints: Vec::new(),
        published: osp_proto::rfc3339_from_ms(now()),
        icon: None,
        attachment: Vec::new(),
    };
    let note = osp_proto::Note {
        actor: who.public(),
        content: "Buy these".into(),
        published: osp_proto::rfc3339_from_ms(now()),
        attachment: Vec::new(),
        in_reply_to: None,
    };
    SocialRequest::AskSponsor {
        community,
        post: SignedObject::sign(who, &Payload::Note(note)).unwrap(),
        profile: SignedObject::sign(who, &Payload::Person(person)).unwrap(),
        note: String::new(),
        open_ms: open_for.as_millis() as u64,
    }
}

/// A node that takes a connection and never answers.
#[derive(Debug, Clone)]
struct Silent;

impl ProtocolHandler for Silent {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        connection.closed().await;
        Ok(())
    }
}

/// What strangers learn from being answered, and what they can hold up.
/// `bob` may sponsor in Gardeners and has Kim's request for `chard`. `kim`
/// may not.
async fn strangers(net: &SimNet, bob: &Node, kim: &Node, gardeners: CommunityId, chard: ObjectId) {
    let nodes = [bob.addr().await.id, kim.addr().await.id];
    let asks =
        async |of: EndpointId, key: &SecretKey, req: &SocialRequest| match stranger::ask_node(
            net, key, of, req,
        )
        .await
        {
            SocialResponse::SponsorAsked { answer } => answer,
            other => panic!("{other:?}"),
        };
    let pause = ClientRequest::CommunityPause {
        community: gardeners,
    };
    let resume = ClientRequest::CommunityResume {
        community: gardeners,
    };

    // The same answers while it's paused: whoever isn't a Writer there keeps
    // to themselves that they subscribe, and nobody learns that he pauses.
    for paused in [false, true] {
        for (node, want) in [
            (nodes[0], SponsorAnswer::Asked),
            (nodes[1], SponsorAnswer::Cant),
        ] {
            let (who, key) = (SecretKey::generate(), SecretKey::generate());
            let req = from_nobody(&who, key.public(), gardeners, HOUR);
            assert_eq!(asks(node, &key, &req).await, want, "paused: {paused}");
        }
        for node in [bob, kim] {
            let next = if paused { &resume } else { &pause };
            call(node, next.clone()).await;
        }
    }
    until("he can read them", async || {
        pull(&[bob, kim]).await;
        requests(bob).await.len() == 3
    })
    .await;
    // No name is no name. And each is open as long as its author's node said.
    let all = requests(bob).await;
    assert_eq!(all[0].post, chard);
    assert!(all[1..].iter().all(|r| r.author.name.is_none()), "{all:?}");
    osp_proto::clock::advance(HOUR);
    assert_eq!(requests(bob).await.len(), 1);

    // He sponsors one. Their node asks again, as when his answer got lost:
    // he isn't asked twice, or he'd use up another of his ten for it.
    let (who, key) = (SecretKey::generate(), SecretKey::generate());
    let req = from_nobody(&who, key.public(), gardeners, DAY);
    assert_eq!(asks(nodes[0], &key, &req).await, SponsorAnswer::Asked);
    let asked = requests(bob).await.pop().unwrap();
    let yes = ClientRequest::SponsorAnswer {
        community: gardeners,
        post: asked.post,
        yes: true,
    };
    let given = call(bob, yes).await;
    assert!(
        matches!(given, ClientResponse::Sponsored { .. }),
        "{given:?}"
    );
    assert_eq!(asks(nodes[0], &key, &req).await, SponsorAnswer::Asked);
    assert_eq!(requests(bob).await.len(), 1);

    // He says no to ten whose nodes never answer. That holds up neither his
    // refresh nor the no that Kim's node waits for.
    let mut silent = Vec::new();
    for _ in 0..9 {
        let (who, key) = (SecretKey::generate(), SecretKey::generate());
        let req = from_nobody(&who, key.public(), gardeners, DAY);
        assert_eq!(asks(nodes[0], &key, &req).await, SponsorAnswer::Asked);
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .add_custom_transport(net.link(Link::default()).transport(key.public()))
            .secret_key(key)
            .bind()
            .await
            .unwrap();
        silent.push(
            Router::builder(endpoint)
                .accept(SOCIAL_ALPN, Silent)
                .spawn(),
        );
    }
    let all = requests(bob).await;
    assert_eq!((all.len(), all[0].post), (10, chard));
    let began = std::time::Instant::now();
    for asked in all.iter().rev() {
        let no = ClientRequest::SponsorAnswer {
            community: gardeners,
            post: asked.post,
            yes: false,
        };
        assert!(matches!(call(bob, no).await, ClientResponse::Ok));
    }
    call(bob, ClientRequest::Sync).await;
    until("Kim's node hears his no", async || {
        place(kim, chard).await.unwrap().ask.unwrap().state == AskStanding::No
    })
    .await;
    // One try at a node that never answers takes two minutes.
    assert!(began.elapsed() < Duration::from_secs(30));
    for router in silent {
        router.shutdown().await.unwrap();
    }
}
