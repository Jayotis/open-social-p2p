//! Posting to communities as the app does it (Doc 46, R4), on the simulated
//! network: a post goes out once, is on its author's profile, and stands in
//! each community on its own.
//!
//! Kim is a founder of Gardeners, where Alice and Jo are members, and of
//! Film, where nobody else's node is yet, so hers can't know how she stands
//! there. In Birds, Alice's, she's a member and no Writer, so a post of hers
//! needs a sponsor there. She paused Chess.
//!
//! This file moves the test clock, so it holds one test.

use std::{path::Path, time::Duration};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::Received,
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, ObjectId, Payload, PublicKey, SecretKey,
    SignedObject,
    community::FixtureFounding,
    rpc::{
        ClientRequest, ClientResponse, Destination, FeedItem, MayPost, NotPlacedYet, NotShown,
        PlacedState, PostOrder, Upload, UploadId,
    },
};

fn config(name: &str) -> Config {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    config
}

async fn spawn(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        ..SimSettings::default()
    };
    Node::spawn_sim(&root.join(name), sim).await.unwrap()
}

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    Node::init(&root.join(name), &config(name)).unwrap();
    spawn(root, net, name).await
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// `name`, founded now on `node`, which subscribes to it.
async fn found(
    node: &Node,
    name: &str,
    founders: Vec<PublicKey>,
    members: Vec<PublicKey>,
) -> CommunityId {
    let key = SecretKey::generate();
    let founded = SignedObject::sign(
        &key,
        &Payload::Community(CommunityRecord {
            actor: key.public(),
            published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
            community: None,
            body: CommunityBody::FixtureFounding(FixtureFounding {
                name: name.into(),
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

async fn call(node: &Node, req: ClientRequest) -> ClientResponse {
    match node.handle(req).await {
        ClientResponse::Error { message } => panic!("{message}"),
        resp => resp,
    }
}

async fn pull(nodes: &[&Node]) {
    for node in nodes {
        node.pull_communities().await.unwrap();
    }
}

async fn item(node: &Node, id: ObjectId) -> FeedItem {
    match call(node, ClientRequest::Show { id }).await {
        ClientResponse::Item { item } => item,
        other => panic!("{other:?}"),
    }
}

type Place = (String, PlacedState, Option<NotPlacedYet>);

/// Where `id` stands, by the communities' names.
async fn places(node: &Node, id: ObjectId) -> Vec<Place> {
    item(node, id)
        .await
        .places
        .into_iter()
        .map(|p| (p.name.unwrap(), p.state, p.why))
        .collect()
}

async fn destinations(node: &Node, post: Option<ObjectId>) -> Vec<(String, MayPost)> {
    let req = ClientRequest::CommunityDestinations { post };
    let ClientResponse::CommunityDestinations { communities } = call(node, req).await else {
        panic!("no destinations");
    };
    let mut all: Vec<(String, MayPost)> = communities
        .into_iter()
        .map(|Destination { name, may, .. }| (name.unwrap(), may))
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

fn post_in(communities: Vec<CommunityId>, content: &str) -> ClientRequest {
    ClientRequest::PostIn {
        communities,
        content: content.into(),
        attachments: Vec::new(),
        uploads: Vec::new(),
        upload: None,
    }
}

async fn posted(node: &Node, req: ClientRequest) -> ObjectId {
    match call(node, req).await {
        ClientResponse::Posted { id } => id,
        other => panic!("{other:?}"),
    }
}

fn named(all: &[(&str, PlacedState, Option<NotPlacedYet>)]) -> Vec<Place> {
    all.iter()
        .map(|(n, s, w)| (n.to_string(), *s, *w))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_post_stands_in_each_community_on_its_own() {
    use NotPlacedYet::{NeedsSponsor, NobodyRead, Settling};
    use PlacedState::{Confirmed, TakenOut, TooFew, Unconfirmed, Waiting};
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let net = SimNet::new(665);
    let kim = start(root, &net, "Kim").await;
    let alice = start(root, &net, "Alice").await;
    let jo = start(root, &net, "Jo").await;
    let [k, a, j] = [&kim, &alice, &jo].map(Node::identity);
    let gardeners = found(&kim, "Gardeners", vec![k], vec![k, a, j]).await;
    let film = found(&kim, "Film", vec![k], vec![k]).await;
    let chess = found(&kim, "Chess", vec![k], vec![k]).await;
    let birds = found(&alice, "Birds", vec![a], vec![a, k]).await;
    for node in [&alice, &jo] {
        node.subscribe_community(&gardeners, Some(media(&kim).await))
            .await
            .unwrap();
        let contact = ClientRequest::CommunityContact {
            community: gardeners,
            endpoint: media(node).await,
        };
        call(&kim, contact).await;
    }
    kim.subscribe_community(&birds, Some(media(&alice).await))
        .await
        .unwrap();
    call(&kim, ClientRequest::CommunityPause { community: chess }).await;
    pull(&[&kim, &kim]).await;

    // Where she may post, before she writes.
    let may = |birds, chess, film, gardeners| {
        [
            ("Birds", birds),
            ("Chess", chess),
            ("Film", film),
            ("Gardeners", gardeners),
        ]
        .map(|(n, m)| (n.to_string(), m))
        .to_vec()
    };
    use MayPost::{NeedsSponsor as Sponsored, Paused, Settling as Unknown, There, Yes};
    assert_eq!(
        destinations(&kim, None).await,
        may(Sponsored, Paused, Unknown, Yes)
    );

    // What can't be asked is refused whole, and nothing is posted.
    let before = match call(&kim, ClientRequest::Feed { limit: 50 }).await {
        ClientResponse::Feed { items } => items.len(),
        other => panic!("{other:?}"),
    };
    for bad in [
        vec![gardeners, gardeners],
        vec![CommunityId::from_bytes([9; 32])],
        (0..21).map(|n| CommunityId::from_bytes([n; 32])).collect(),
    ] {
        let refused = kim.handle(post_in(bad, "Tomatoes")).await;
        assert!(matches!(refused, ClientResponse::Error { .. }));
    }

    // One post, three communities: each says for itself why it isn't there.
    let tomatoes = posted(&kim, post_in(vec![gardeners, film, birds], "Tomatoes")).await;
    let ClientResponse::Feed { items } = call(&kim, ClientRequest::Feed { limit: 50 }).await else {
        panic!("no feed");
    };
    assert_eq!(items.len(), before + 1, "it's out once");
    let waiting = |birds| {
        named(&[
            ("Birds", Waiting, Some(birds)),
            ("Film", Waiting, Some(Settling)),
            ("Gardeners", Waiting, Some(NobodyRead)),
        ])
    };
    assert_eq!(places(&kim, tomatoes).await, waiting(NeedsSponsor));
    // In Birds it waits for a sponsor, and she can ask somebody.
    assert_eq!(
        destinations(&kim, Some(tomatoes)).await,
        may(Sponsored, Paused, There, There)
    );

    // Alice and Jo read her list, her node places it, and they confirm it.
    pull(&[&alice, &jo, &kim]).await;
    let there = |gardeners| {
        named(&[
            ("Birds", Waiting, Some(NeedsSponsor)),
            ("Film", Waiting, Some(Settling)),
            ("Gardeners", gardeners, None),
        ])
    };
    assert_eq!(places(&kim, tomatoes).await, there(Unconfirmed));
    pull(&[&alice, &jo, &kim]).await;
    assert_eq!(places(&kim, tomatoes).await, there(Confirmed));
    let posts = ClientRequest::CommunityPosts {
        community: Some(gardeners),
        order: PostOrder::Talk,
        after: None,
        limit: 10,
    };
    let ClientResponse::CommunityPosts { posts: seen, .. } = call(&jo, posts.clone()).await else {
        panic!("no posts");
    };
    assert_eq!((seen.len(), seen[0].post), (1, tomatoes));
    let shown = seen[0].item.as_ref().expect("it's shown there");
    assert!(
        shown.places.is_empty(),
        "where a post of hers stands is for her alone"
    );

    // She takes the request for Birds back, and the post out of Gardeners,
    // and puts it back there.
    let cancel = ClientRequest::CommunityPlaceCancel {
        community: birds,
        post: tomatoes,
    };
    call(&kim, cancel).await;
    let withdraw = ClientRequest::CommunityWithdraw {
        community: gardeners,
        post: tomatoes,
    };
    call(&kim, withdraw).await;
    let now = |gardeners| {
        named(&[
            ("Film", Waiting, Some(Settling)),
            ("Gardeners", gardeners, None),
        ])
    };
    assert_eq!(places(&kim, tomatoes).await, now(TakenOut));
    assert_eq!(
        destinations(&kim, Some(tomatoes)).await,
        may(Sponsored, Paused, There, Yes)
    );
    let back = ClientRequest::CommunityPlace {
        community: gardeners,
        post: tomatoes,
    };
    call(&kim, back).await;
    assert_eq!(
        places(&kim, tomatoes).await,
        now(Unconfirmed),
        "what was confirmed before she took it out says nothing of now"
    );
    pull(&[&alice, &jo, &kim]).await;
    assert_eq!(places(&kim, tomatoes).await, now(Confirmed));

    // A video for Gardeners had come from her phone when her node stopped,
    // and her phone is gone. The node prepares it at its next start, and it
    // goes where it was to go.
    let clip = root.join("clip.mp4");
    let made = tokio::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi"])
        .args(["-i", "testsrc=duration=1:size=320x240:rate=10"])
        .args(["-c:v", "libx264", "-preset", "ultrafast"])
        .arg(&clip)
        .status()
        .await
        .expect("ffmpeg must be installed");
    assert!(made.success());
    // With it some words for Gardeners and Film, which she left since.
    call(
        &kim,
        ClientRequest::CommunityUnsubscribe { community: film },
    )
    .await;
    kim.shutdown().await.unwrap();
    let home = root.join("Kim");
    let (phone, upload) = (
        SecretKey::generate().public(),
        UploadId::from_bytes([1; 32]),
    );
    let size = std::fs::metadata(&clip).unwrap().len();
    rusqlite::Connection::open(home.join("osp.db"))
        .unwrap()
        .execute(
            "INSERT INTO uploads (device, id, content, files, state, updated_ms, communities)
             VALUES (?1, ?2, 'Vines', ?3, 'receiving', ?4, ?5)",
            rusqlite::params![
                phone.to_string(),
                upload.to_string(),
                serde_json::to_string(&[Upload {
                    name: "clip.mp4".into(),
                    size
                }])
                .unwrap(),
                osp_proto::clock::now_ms(),
                serde_json::to_string(&[gardeners]).unwrap(),
            ],
        )
        .unwrap();
    rusqlite::Connection::open(home.join("osp.db"))
        .unwrap()
        .execute(
            "INSERT INTO uploads (device, id, content, files, state, updated_ms, communities)
             VALUES (?1, ?2, 'Wind', '[]', 'receiving', ?3, ?4)",
            rusqlite::params![
                phone.to_string(),
                UploadId::from_bytes([2; 32]).to_string(),
                osp_proto::clock::now_ms(),
                serde_json::to_string(&[gardeners, film]).unwrap(),
            ],
        )
        .unwrap();
    let folder = home.join("uploads").join(format!("{phone}-{upload}"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::copy(&clip, folder.join("0.mp4")).unwrap();
    let kim = spawn(root, &net, "Kim").await;
    let out = async |content: &str| {
        let found = async {
            loop {
                let request = ClientRequest::Feed { limit: 9 };
                let ClientResponse::Feed { items } = call(&kim, request).await else {
                    panic!("no feed");
                };
                if let Some(found) = items.iter().find(|i| i.content == content) {
                    return found.id;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(60), found)
            .await
            .expect("it wasn't posted")
    };
    let (vines, wind) = (out("Vines").await, out("Wind").await);
    assert_eq!(
        places(&kim, wind).await,
        named(&[("Gardeners", Unconfirmed, None)]),
        "nothing waits for her to come back to Film"
    );
    assert_eq!(
        places(&kim, vines).await,
        named(&[("Gardeners", Unconfirmed, None)]),
        "Alice and Jo had read her list within the day"
    );

    // Nobody came by within its first day, so it isn't confirmed. It's shown
    // for 2 days more, and she can post it there again.
    osp_proto::clock::advance(Duration::from_secs(25 * 3600));
    let lines = item(&kim, vines).await.places;
    let now = osp_proto::clock::now_ms();
    assert_eq!(lines[0].state, TooFew);
    let left = lines[0].until_ms.unwrap() - now;
    assert!(
        (46 * 3600 * 1000..48 * 3600 * 1000).contains(&left),
        "{left}"
    );
    let mut without_film = may(Sponsored, Paused, Unknown, Yes);
    without_film.retain(|(name, _)| name != "Film");
    assert_eq!(destinations(&kim, Some(vines)).await, without_film);
    // She asks for that, and it waits, as nobody has read her list today. On
    // her other phone she takes it out. It isn't put back when somebody has.
    let again = ClientRequest::CommunityPlace {
        community: gardeners,
        post: vines,
    };
    call(&kim, again).await;
    let waits = named(&[("Gardeners", Waiting, Some(NobodyRead))]);
    assert_eq!(places(&kim, vines).await, waits);
    let withdraw = ClientRequest::CommunityWithdraw {
        community: gardeners,
        post: vines,
    };
    call(&kim, withdraw).await;
    let taken_out = named(&[("Gardeners", TakenOut, None)]);
    assert_eq!(places(&kim, vines).await, taken_out);
    pull(&[&alice, &jo, &kim]).await;
    assert_eq!(places(&kim, vines).await, taken_out);

    // Deleting a post takes it out of each community, and its line with it.
    call(&kim, ClientRequest::Delete { id: tomatoes }).await;
    pull(&[&kim, &alice, &jo]).await;
    let ClientResponse::CommunityThreadPage(page) = call(
        &jo,
        ClientRequest::CommunityThreadPage {
            community: gardeners,
            post: tomatoes,
            under: None,
            order: Default::default(),
            after: None,
        },
    )
    .await
    else {
        panic!("no thread");
    };
    assert_eq!(page.post.not_shown, Some(NotShown::Deleted));
    osp_proto::clock::reset();
    for node in [kim, alice, jo] {
        node.shutdown().await.unwrap();
    }
}
