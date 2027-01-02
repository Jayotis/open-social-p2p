//! What the app reads of communities, on the simulated network (Doc 46, R1
//! to R3, R10).
//!
//! Alice's node is a founder of Gardeners, Kim is a founding member, and
//! Jimmy only subscribed. Alice places a post with a photo. Kim answers it,
//! Jimmy reacts, and each reads the same thread on their own node: the
//! post, the reply with its author, the reaction counted apart.
//!
//! Somebody who only replies has their profile passed on if they said so,
//! and while they do (ADR 0047, amended 2027-01-01).
//!
//! And the one that guards who is asked what. Kim follows Dan, who has
//! nothing to do with Gardeners. She opens a file of Alice's in Gardeners
//! that her node lacks. It comes by the community's own way, and Dan's node
//! hears nothing of it. Then she opens a photo Dan posted, which her node
//! does ask his for: that shows the test would have seen it.

use std::{
    collections::HashSet,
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
    BlobHash, CommunityBody, CommunityId, CommunityRecord, EndpointBinding, EndpointKind, ObjectId,
    Payload, PublicKey, SecretKey, SignedObject,
    community::{CommunityRequest, CommunityResponse, FixtureFounding},
    rpc::{
        ActivityWhat, ClientRequest, ClientResponse, CommunityPost, CommunityThreadPage, PersonCan,
        PostOrder, ReplyOrder,
    },
};

#[path = "support/stranger.rs"]
mod stranger;

/// Longest a test waits for something that's sure to come.
const SURE: Duration = Duration::from_secs(60);

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn restart(root: &Path, net: &SimNet, name: &str) -> Node {
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        // So that a file let go of is soon off the disk.
        store_gc_every: Duration::from_millis(500),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home(root, name), sim).await.unwrap()
}

async fn start(root: &Path, net: &SimNet, name: &str) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    restart(root, net, name).await
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

/// Gardeners, founded now by a key of its own, written on `node`, which
/// subscribes to it.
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
                rules: "Be kind.\nNo peat.".into(),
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

/// A file no post anywhere names.
fn bulbs_of_nobody() -> BlobHash {
    BlobHash::from_bytes([9; 32])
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

/// Posts a photo made by ffmpeg, captioned `text`.
async fn post_photo(node: &Node, dir: &Path, text: &str) -> ObjectId {
    let photo = dir.join("photo.png");
    let status = tokio::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi"])
        .args(["-i", "testsrc=size=320x240", "-frames:v", "1"])
        .arg(&photo)
        .status()
        .await
        .expect("ffmpeg must be installed");
    assert!(status.success());
    let req = ClientRequest::Post {
        content: text.into(),
        attachments: vec![photo],
        uploads: vec![],
        upload: None,
    };
    match call(node, req).await {
        ClientResponse::Posted { id } => id,
        other => panic!("{other:?}"),
    }
}

async fn posts(node: &Node, community: Option<CommunityId>) -> Vec<CommunityPost> {
    let req = ClientRequest::CommunityPosts {
        community,
        order: PostOrder::Talk,
        after: None,
        limit: 30,
    };
    match call(node, req).await {
        ClientResponse::CommunityPosts { posts, next: None } => posts,
        other => panic!("{other:?}"),
    }
}

async fn thread(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    under: Option<ObjectId>,
) -> CommunityThreadPage {
    let req = ClientRequest::CommunityThreadPage {
        community,
        post,
        under,
        order: ReplyOrder::Oldest,
        after: None,
    };
    match call(node, req).await {
        ClientResponse::CommunityThreadPage(page) => *page,
        other => panic!("{other:?}"),
    }
}

async fn reply(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    parent: Option<ObjectId>,
    text: &str,
) -> ObjectId {
    let req = ClientRequest::CommunityReply {
        community,
        post,
        parent,
        text: text.into(),
        named: false,
        salt: None,
    };
    match call(node, req).await {
        ClientResponse::Replied { reply } => reply,
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_post_and_its_thread_are_read_page_by_page_on_each_node() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(661);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let (a, k) = (alice.identity(), kim.identity());
    let community = found(&alice, vec![a], vec![a, k]).await;
    let alices = media(&alice).await;
    for node in [&kim, &jimmy] {
        node.subscribe_community(&community, Some(alices))
            .await
            .unwrap();
        let contact = ClientRequest::CommunityContact {
            community,
            endpoint: media(node).await,
        };
        call(&alice, contact).await;
    }
    assert!(posts(&kim, None).await.is_empty());

    // Alice's post with a photo, placed once another node has read her
    // list, and pulled.
    let tomatoes = post_photo(&alice, dir.path(), "Tomatoes").await;
    call(
        &alice,
        ClientRequest::CommunityPlace {
            community,
            post: tomatoes,
        },
    )
    .await;
    pull(&[&kim, &jimmy, &alice, &kim, &jimmy, &alice, &kim, &jimmy]).await;

    for node in [&alice, &kim, &jimmy] {
        let listed = posts(node, None).await;
        let [one] = &listed[..] else {
            panic!("{listed:?}");
        };
        assert_eq!((one.post, one.author), (tomatoes, a));
        assert_eq!(one.community_name.as_deref(), Some("Gardeners"));
        assert_eq!((one.replies, one.new_replies), (0, None));
        assert_eq!(one.talk_ms, one.placed_ms);
        let item = one.item.as_ref().expect("the post is shown");
        assert_eq!(item.content, "Tomatoes");
        assert_eq!(item.actor_name.as_deref(), Some("Alice"));
        assert!(item.attachments[0].local, "its photo is here");
    }

    // Kim answers, Jimmy reacts to the post and to her reply, and hers is
    // answered by Alice.
    let kims = reply(&kim, community, tomatoes, None, "Mine too").await;
    pull(&[&alice, &jimmy]).await;
    reply(&jimmy, community, tomatoes, None, "🍅").await;
    reply(&jimmy, community, tomatoes, Some(kims), "👍").await;
    pull(&[&alice]).await;
    let alicess = reply(&alice, community, tomatoes, Some(kims), "Which sort?").await;
    pull(&[&kim, &jimmy, &alice, &kim, &jimmy]).await;

    for node in [&alice, &kim, &jimmy] {
        let page = thread(node, community, tomatoes, None).await;
        let rows: Vec<_> = page
            .replies
            .iter()
            .map(|r| (r.reply, r.text.as_deref(), r.depth, r.answers))
            .collect();
        assert_eq!(
            rows,
            [
                (kims, Some("Mine too"), 0, 1),
                (alicess, Some("Which sort?"), 1, 0)
            ]
        );
        assert_eq!(page.reactions.kinds[0].emoji, "🍅");
        assert_eq!(page.replies[0].reactions.kinds[0].emoji, "👍");
        let hers = node.identity() == jimmy.identity();
        assert_eq!(page.reactions.kinds[0].own.is_some(), hers);
        assert_eq!(page.replies[1].author_name.as_deref(), Some("Alice"));
        assert_eq!(page.replies[0].own, node.identity() == k);
        assert!(page.above.is_empty() && page.next.is_none());

        // A page under Kim's reply says what it stands under.
        let under = thread(node, community, tomatoes, Some(kims)).await;
        assert_eq!(under.above.len(), 1);
        assert_eq!(under.above[0].reply, kims);
        assert_eq!(under.replies.len(), 1);
        assert_eq!(posts(node, Some(community)).await[0].replies, 2);
    }

    // Nobody posted under Kim's name there, so Jimmy's node has no profile
    // of hers: she's shown by her ID.
    let page = thread(&jimmy, community, tomatoes, None).await;
    assert_eq!(page.replies[0].author_name, None);

    // Jimmy looks, and what comes afterwards is new to him.
    call(
        &jimmy,
        ClientRequest::CommunityThreadLooked {
            community,
            post: tomatoes,
            upto: page.upto,
        },
    )
    .await;
    assert_eq!(posts(&jimmy, None).await[0].new_replies, Some(0));
    reply(&alice, community, tomatoes, None, "And basil").await;
    pull(&[&jimmy]).await;
    assert_eq!(posts(&jimmy, None).await[0].new_replies, Some(1));
    let page = thread(&jimmy, community, tomatoes, None).await;
    let new: Vec<_> = page.replies.iter().map(|r| r.is_new).collect();
    assert_eq!(new, [false, false, true]);

    // What the community says of itself.
    let ClientResponse::CommunityAbout(about) =
        call(&jimmy, ClientRequest::CommunityAbout { community }).await
    else {
        panic!("no answer about it");
    };
    assert_eq!(about.name.as_deref(), Some("Gardeners"));
    assert_eq!(about.rules, "Be kind.\nNo peat.");
    assert_eq!(about.founders.len(), 1);
    assert_eq!(about.founders[0].name.as_deref(), Some("Alice"));

    // Nothing is shown of a community a node doesn't subscribe to.
    let other = CommunityId::from_bytes([9; 32]);
    let refused = jimmy
        .handle(ClientRequest::CommunityPosts {
            community: Some(other),
            order: PostOrder::Talk,
            after: None,
            limit: 30,
        })
        .await;
    assert!(matches!(refused, ClientResponse::Error { .. }));
    for node in [alice, kim, jimmy] {
        node.shutdown().await.unwrap();
    }
}

/// Kim has no post in Gardeners. She reacts and replies, and Jimmy's node
/// holds both, has no name for her, and asks nobody for one. She says yes:
/// what she wrote before doesn't say so, and with her next reply his node
/// gets her profile from hers. Bob's node, which never meets Kim's, gets it
/// from Jimmy's. Then she says no. Her own node gives it to nobody from
/// that moment, whatever her last reply still says. With the next one
/// Jimmy's stops passing it on as well, and doesn't show her name any more.
/// Nor does it once she takes that one back. And when she leaves and comes
/// back, and her old replies with her, her node has no yes of hers.
///
/// Then she posts in Birds, where Jimmy subscribes too. So his node has her
/// profile once more, and shows her name there. What she wrote in Gardeners
/// stays under her ID.
///
/// Alice's node is there all along, has none of this, and is one that
/// Jimmy's could ask. His asks Kim's, which handed over her reply: after an
/// ask in vain the next would be an hour away.
#[tokio::test(flavor = "multi_thread")]
async fn a_repliers_profile_goes_with_their_yes_and_stops_with_their_no() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(663);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let (a, k) = (alice.identity(), kim.identity());
    let community = found(&alice, vec![a], vec![a, k]).await;
    let (alices, kims, jimmys) = (media(&alice).await, media(&kim).await, media(&jimmy).await);
    for node in [&kim, &jimmy] {
        node.subscribe_community(&community, Some(alices))
            .await
            .unwrap();
    }
    for (node, endpoint) in [(&jimmy, kims), (&kim, jimmys)] {
        call(
            node,
            ClientRequest::CommunityContact {
                community,
                endpoint,
            },
        )
        .await;
    }
    let tomatoes = post_photo(&alice, dir.path(), "Tomatoes").await;
    let place = ClientRequest::CommunityPlace {
        community,
        post: tomatoes,
    };
    call(&alice, place).await;
    pull(&[&kim, &jimmy, &alice, &kim, &jimmy]).await;
    let asked = || jimmy.community_diag().profiles.authors_asked;
    let about_alice = asked();

    // What the reader at `node` sees of who wrote what.
    let names = async |node: &Node| -> Vec<Option<String>> {
        let page = thread(node, community, tomatoes, None).await;
        page.replies.into_iter().map(|r| r.author_name).collect()
    };
    let shows = async |show: bool| {
        call(
            &kim,
            ClientRequest::CommunityShowProfile { community, show },
        )
        .await;
    };
    // Whether Kim's node gives her profile to somebody who asks it.
    let gives = async |from: &EndpointId| -> bool {
        let (stranger, node) = (SecretKey::generate(), SecretKey::generate());
        let now = osp_proto::clock::now_ms() as u64;
        let question = CommunityRequest::Profiles {
            community,
            authors: vec![k],
            from: EndpointBinding::new(&node, &stranger, EndpointKind::Media, now),
        };
        match stranger::ask(&net, &stranger, *from, &question).await {
            CommunityResponse::Profiles { profiles } => !profiles.is_empty(),
            other => panic!("{other:?}"),
        }
    };

    reply(&kim, community, tomatoes, None, "🍅").await;
    reply(&kim, community, tomatoes, None, "Mine too").await;
    pull(&[&jimmy]).await;
    assert_eq!(names(&jimmy).await, [None]);
    assert!(!gives(&kims).await);
    assert_eq!(asked(), about_alice);

    // She says yes, and what she wrote before stays as she signed it.
    shows(true).await;
    pull(&[&jimmy]).await;
    assert_eq!(names(&jimmy).await, [None]);
    assert!(!gives(&kims).await);
    assert_eq!(asked(), about_alice, "asked about Kim before she said yes");
    reply(&kim, community, tomatoes, None, "And basil").await;
    pull(&[&jimmy]).await;
    let kims_name = Some("Kim".to_string());
    assert_eq!(names(&jimmy).await, [kims_name.clone(), kims_name.clone()]);
    assert_eq!(asked(), about_alice + 1);
    assert!(gives(&kims).await && gives(&jimmys).await);

    // It's passed on among the community's nodes.
    assert!(net.set_online(kims, false));
    let bob = start(dir.path(), &net, "Bob").await;
    bob.subscribe_community(&community, Some(jimmys))
        .await
        .unwrap();
    pull(&[&bob]).await;
    assert_eq!(names(&bob).await, [kims_name.clone(), kims_name]);
    assert!(net.set_online(kims, true));

    // She says no: at once on her own node, and elsewhere with what she
    // writes next.
    shows(false).await;
    assert!(!gives(&kims).await);
    let dill = reply(&kim, community, tomatoes, None, "And dill").await;
    let waiting = async || {
        let page = thread(&kim, community, tomatoes, None).await;
        page.replies.iter().filter(|r| r.waiting).count()
    };
    assert_eq!(waiting().await, 1, "no node was given that one yet");
    pull(&[&jimmy]).await;
    assert_eq!(waiting().await, 0);
    assert!(!gives(&jimmys).await);
    assert_eq!(names(&jimmy).await, [None, None, None]);
    // Taking that one back is no yes.
    let back = ClientRequest::CommunityReplyDelete {
        community,
        reply: dill,
    };
    call(&kim, back).await;
    pull(&[&jimmy]).await;
    assert!(!gives(&jimmys).await);
    assert_eq!(names(&jimmy).await, [None, None]);

    // She posts in Birds, and his node has her profile again. It names her
    // there, and neither names her nor gives it on in Gardeners.
    let birds = found(&kim, vec![k], vec![k]).await;
    jimmy.subscribe_community(&birds, Some(kims)).await.unwrap();
    let place = ClientRequest::CommunityPlace {
        community: birds,
        post: post_photo(&kim, dir.path(), "A wren").await,
    };
    call(&kim, place).await;
    pull(&[&jimmy, &kim, &jimmy]).await;
    let in_birds = &posts(&jimmy, Some(birds)).await[0];
    let item = in_birds.item.as_ref().expect("her post is shown there");
    assert_eq!(item.actor_name.as_deref(), Some("Kim"));
    assert_eq!(names(&jimmy).await, [None, None]);
    assert!(!gives(&jimmys).await);

    // She leaves Gardeners and comes back. Her reply that said yes comes
    // back to her node, which hasn't asked her again.
    call(&kim, ClientRequest::CommunityUnsubscribe { community }).await;
    kim.subscribe_community(&community, Some(jimmys))
        .await
        .unwrap();
    pull(&[&kim, &kim]).await;
    let page = thread(&kim, community, tomatoes, None).await;
    assert_eq!(page.replies.iter().filter(|r| r.own).count(), 2);
    assert!(!gives(&kims).await);
    for node in [alice, kim, jimmy, bob] {
        node.shutdown().await.unwrap();
    }
}

/// Alice's post in Gardeners is answered, and a reply of hers under it. Her
/// Activity has one entry for each, as the answers come: with Kim's name
/// once Kim shows who she is there, and with how many people it was. An app
/// that doesn't ask for entries about communities gets none of it, in its
/// pages or its count. Turned off for Gardeners, nothing new is told.
///
/// From what Kim shows there, Alice opens her profile and follows her,
/// though her node knows her from nowhere else. Until Kim says yes she can
/// do neither, nor ever through another community. And she can suggest Kim
/// as a Writer, who is a Reader, once; Jimmy, who isn't a member, not at all.
#[tokio::test(flavor = "multi_thread")]
async fn who_answers_her_is_told_and_followed_by_what_they_show_there() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(674);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let (a, k, j) = (alice.identity(), kim.identity(), jimmy.identity());
    let community = found(&alice, vec![a], vec![a, k]).await;
    for node in [&kim, &jimmy] {
        node.subscribe_community(&community, Some(media(&alice).await))
            .await
            .unwrap();
    }
    for endpoint in [media(&kim).await, media(&jimmy).await] {
        let contact = ClientRequest::CommunityContact {
            community,
            endpoint,
        };
        call(&alice, contact).await;
    }
    let tomatoes = post_photo(&alice, dir.path(), "Tomatoes").await;
    let place = ClientRequest::CommunityPlace {
        community,
        post: tomatoes,
    };
    call(&alice, place).await;
    pull(&[&kim, &jimmy, &alice, &kim, &jimmy]).await;

    // What Alice's Activity says of Gardeners, the latest change first: what
    // was answered, how, by how many, who last, and the words.
    type Told = (
        Option<ObjectId>,
        bool,
        u64,
        Vec<(PublicKey, String)>,
        String,
    );
    let activity = async |communities: bool| -> (Vec<Told>, u64) {
        let req = ClientRequest::Activity {
            before: None,
            limit: None,
            communities,
        };
        let ClientResponse::Activity {
            entries, unread, ..
        } = call(&alice, req).await
        else {
            panic!("not a page of Activity");
        };
        let told = entries.into_iter().filter_map(|e| {
            let (reacted, of) = match e.what {
                ActivityWhat::CommunityReplied(of) => (false, of),
                ActivityWhat::CommunityReacted(of) => (true, of),
                _ => return None,
            };
            assert_eq!((of.community, of.post), (community, tomatoes));
            assert_eq!(of.community_name.as_deref(), Some("Gardeners"));
            let people = of.people.into_iter().map(|p| (p.actor, p.name));
            Some((of.reply, reacted, of.count, people.collect(), of.text))
        });
        (told.collect(), unread)
    };
    let nobody = String::new();
    assert_eq!(activity(true).await.0, []);

    let mine = reply(&kim, community, tomatoes, None, "Mine too").await;
    reply(&jimmy, community, tomatoes, None, "🍅").await;
    pull(&[&alice]).await;
    let (told, unread) = activity(true).await;
    let of_kim = (None, false, 1, vec![(k, nobody.clone())], "Mine too".into());
    let of_jimmy = (None, true, 1, vec![(j, nobody.clone())], "Tomatoes".into());
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(
        told.contains(&of_kim) && told.contains(&of_jimmy),
        "{told:?}"
    );
    assert!(unread >= 2);
    assert_eq!(activity(false).await, (Vec::new(), 0));

    // What she can do about each of them.
    let can = async |who: PublicKey| -> PersonCan {
        let page = thread(&alice, community, tomatoes, None).await;
        let of = page.replies.iter().rfind(|r| r.author == who);
        of.map_or(PersonCan::default(), |r| r.author_can)
    };
    let suggest_only = PersonCan {
        suggest: true,
        ..PersonCan::default()
    };
    assert_eq!(can(k).await, suggest_only, "Kim hasn't shown who she is");
    pull(&[&jimmy]).await;
    reply(&jimmy, community, tomatoes, Some(mine), "🥕").await;
    pull(&[&alice]).await;
    assert_eq!(activity(true).await.0.len(), 2, "that was to Kim");
    let about_kim = async |req: ClientRequest| match alice.handle(req).await {
        ClientResponse::Error { message } => Err(message),
        ClientResponse::Profile { profile } => Ok(Some(*profile)),
        ClientResponse::Ok => Ok(None),
        other => panic!("{other:?}"),
    };
    let profile_in = |community| ClientRequest::CommunityProfile {
        community,
        actor: k,
    };
    let follow_in = |community| ClientRequest::CommunityFollow {
        community,
        actor: k,
    };
    for req in [profile_in(community), follow_in(community)] {
        let refused = about_kim(req).await.unwrap_err();
        assert!(refused.contains("no profile"), "{refused}");
    }

    // Alice answers Kim, who answers that, and shows who she is.
    let hers = reply(&alice, community, tomatoes, Some(mine), "How many?").await;
    pull(&[&kim]).await;
    let yes = ClientRequest::CommunityShowProfile {
        community,
        show: true,
    };
    call(&kim, yes).await;
    reply(&kim, community, tomatoes, Some(hers), "Three rows").await;
    pull(&[&alice]).await;
    let (told, _) = activity(true).await;
    let named = vec![(k, "Kim".to_string())];
    assert_eq!(
        told[0],
        (Some(hers), false, 1, named, "Three rows".into()),
        "{told:?}"
    );
    assert_eq!(told.len(), 3);

    // Who she is in Gardeners is no matter of another community's.
    let birds = found(&alice, vec![a], vec![a]).await;
    assert!(about_kim(profile_in(birds)).await.is_err());
    assert!(about_kim(follow_in(birds)).await.is_err());
    let nowhere_else = ClientRequest::Profile { actor: k };
    assert!(about_kim(nowhere_else).await.is_err());
    let profile = about_kim(profile_in(community)).await.unwrap().unwrap();
    assert_eq!(
        (profile.person.name.as_str(), profile.person.actor),
        ("Kim", k)
    );
    assert!(profile.from_community && !profile.followed);

    let both = PersonCan {
        profile: true,
        follow: true,
        suggest: true,
    };
    assert_eq!(can(k).await, both);
    let suggestion = ClientRequest::CommunityNominate {
        community,
        subject: k,
    };
    for req in [suggestion, follow_in(community)] {
        assert!(about_kim(req).await.unwrap().is_none());
    }
    assert_eq!(
        can(k).await,
        PersonCan {
            profile: true,
            ..PersonCan::default()
        }
    );
    let ClientResponse::Following { follows } = call(&alice, ClientRequest::Following).await else {
        panic!("not whom she follows");
    };
    let followed: Vec<PublicKey> = follows.iter().map(|f| f.actor).collect();
    assert_eq!(followed, [k]);

    // Turned off, what comes is on the page and not in Activity.
    let tell = |on| ClientRequest::CommunityTellReplies { community, on };
    call(&alice, tell(false)).await;
    let ClientResponse::CommunityAbout(about) =
        call(&alice, ClientRequest::CommunityAbout { community }).await
    else {
        panic!("nothing about Gardeners");
    };
    assert_eq!(about.tells_replies, Some(false));
    let read = ClientRequest::ActivityRead {
        keys: Vec::new(),
        through: Some(u64::MAX),
        communities: true,
    };
    call(&alice, read).await;
    reply(&kim, community, tomatoes, None, "And basil").await;
    pull(&[&alice]).await;
    let (told, unread) = activity(true).await;
    assert_eq!((told.len(), unread), (3, 0), "{told:?}");
    call(&alice, tell(true)).await;
    reply(&jimmy, community, tomatoes, None, "🥬").await;
    pull(&[&alice]).await;
    assert_eq!(activity(true).await.1, 1);
    for node in [alice, kim, jimmy] {
        node.shutdown().await.unwrap();
    }
}

/// The app lost the answer to a reply, and asks for the same one again: her
/// node signs it once. Another text with the same salt is a reply of its
/// own. A reaction she has there isn't signed twice either, until she has
/// taken it back.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_reply_asked_for_again_is_signed_once() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(667);
    let alice = start(dir.path(), &net, "Alice").await;
    let a = alice.identity();
    let community = found(&alice, vec![a], vec![a]).await;
    let kim = start(dir.path(), &net, "Kim").await;
    kim.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    let tomatoes = post_photo(&alice, dir.path(), "Tomatoes").await;
    let place = ClientRequest::CommunityPlace {
        community,
        post: tomatoes,
    };
    call(&alice, place).await;
    pull(&[&kim, &alice]).await;

    let say = async |parent: Option<ObjectId>, text: &str, salt: Option<&str>| -> ObjectId {
        let request = ClientRequest::CommunityReply {
            community,
            post: tomatoes,
            parent,
            text: text.into(),
            named: true,
            salt: salt.map(Into::into),
        };
        match alice.handle(request).await {
            ClientResponse::Replied { reply } => reply,
            other => panic!("{other:?}"),
        }
    };
    let salt = Some("00112233445566778899aabbccddeeff");
    let mine = say(None, "Mine too", salt).await;
    assert_eq!(say(None, "Mine too", salt).await, mine);
    let other = say(None, "Mine too, all of them", salt).await;
    assert_ne!(other, mine);
    // That one's salt is its own, so it can't be asked for with this one.
    assert_ne!(say(None, "Mine too, all of them", salt).await, other);
    // Under another reply it's another one.
    assert_ne!(say(Some(mine), "Mine too", salt).await, mine);
    assert_ne!(say(None, "Mine too", None).await, mine);

    let tomato = say(None, "🍅", None).await;
    assert_eq!(say(None, "🍅", salt).await, tomato);
    assert_ne!(say(Some(mine), "🍅", None).await, tomato);
    let back = ClientRequest::CommunityReplyDelete {
        community,
        reply: tomato,
    };
    call(&alice, back).await;
    assert_ne!(say(None, "🍅", None).await, tomato);

    // Something that isn't a salt is said so, and nothing is signed.
    let bad = ClientRequest::CommunityReply {
        community,
        post: tomatoes,
        parent: None,
        text: "Mine too".into(),
        named: true,
        salt: Some("salt".into()),
    };
    assert!(matches!(
        alice.handle(bad).await,
        ClientResponse::Error { .. }
    ));
    for node in [alice, kim] {
        node.shutdown().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_a_communitys_file_asks_nobody_its_owner_follows() {
    osp_node::community::set_network_wait(Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(662);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let dan = start(dir.path(), &net, "Dan").await;
    let (a, k) = (alice.identity(), kim.identity());
    let community = found(&alice, vec![a], vec![a, k]).await;
    kim.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    alice
        .post_community_note(&community, "hello", Vec::new())
        .unwrap();
    pull(&[&kim, &kim]).await;

    // Kim follows Dan, who posted a photo, and what that left her node to
    // send is sent.
    let dans_photo = post_photo(&dan, dir.path(), "Dan's own").await;
    let ClientResponse::Ticket { ticket } = call(&dan, ClientRequest::Invite).await else {
        panic!("no ticket");
    };
    call(&kim, ClientRequest::Follow { ticket }).await;
    call(&kim, ClientRequest::Sync).await;
    tokio::time::timeout(SURE, kim.background_synced(2))
        .await
        .expect("the sync the follow woke never ran");
    dan.shutdown().await.unwrap();
    let dan = restart(dir.path(), &net, "Dan").await;
    tokio::time::timeout(SURE, kim.connections_closed())
        .await
        .expect("a connection of Kim's stayed open");

    // A post of Alice's comes to Kim's node, and its file doesn't.
    let path = dir.path().join("seeds");
    let bytes: Vec<u8> = (0..64u32 << 10).map(|n| (n * 31 % 251) as u8).collect();
    std::fs::write(&path, bytes).unwrap();
    let file = alice
        .import_community_file(&community, &path)
        .await
        .unwrap();
    let note = alice
        .post_community_note(&community, "seeds", vec![file])
        .unwrap();
    let note = alice.community_record(&note).unwrap().unwrap();
    assert!(matches!(
        kim.receive_community(&note, None).unwrap(),
        Received::Stored { .. }
    ));
    assert!(!kim.community_file(&file.blob).await.unwrap().0);

    let ids = |node: &Node| -> HashSet<EndpointId> { node.endpoint_ids().into_iter().collect() };
    let (kims, dans) = (ids(&kim), ids(&dan));
    let asked_dan = || {
        net.senders()
            .into_iter()
            .filter(|(from, to)| kims.contains(from) && dans.contains(to))
            .count()
    };
    net.record_senders();
    let got = kim.open_blob_in(&community, &file.blob).await;
    assert_eq!(asked_dan(), 0, "Dan's node was asked about it");
    assert_eq!(got.unwrap(), 64 << 10);

    // Opened anywhere else, no post names it: a community's file is opened
    // in the community.
    assert!(kim.open_blob(&bulbs_of_nobody()).await.is_err());

    // Kim follows Alice too, whose post with a photo is on her profile as
    // well as in Gardeners. Bob's node carries Gardeners and has the photo,
    // Kim's let it go, and Alice's is off. Opened in Gardeners it comes from
    // Bob's, and Dan's hears nothing. The ordinary way would ask his.
    let bob = start(dir.path(), &net, "Bob").await;
    bob.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    let contact = ClientRequest::CommunityContact {
        community,
        endpoint: media(&bob).await,
    };
    call(&kim, contact).await;
    let ClientResponse::Ticket { ticket } = call(&alice, ClientRequest::Invite).await else {
        panic!("no ticket");
    };
    call(&kim, ClientRequest::Follow { ticket }).await;
    let tomatoes = post_photo(&alice, dir.path(), "Tomatoes").await;
    let place = ClientRequest::CommunityPlace {
        community,
        post: tomatoes,
    };
    call(&alice, place).await;
    call(&kim, ClientRequest::Sync).await;
    pull(&[&bob, &alice, &bob, &kim, &bob, &kim]).await;
    let listed = posts(&kim, Some(community)).await;
    let item = listed[0].item.as_ref().expect("her post is shown");
    let photo = item.attachments[0].attachment.blob;
    assert!(bob.community_file(&photo).await.unwrap().0);
    let let_go = async |blob: &BlobHash| {
        kim.let_go_of_blob(blob).await.unwrap();
        let gone = async {
            while kim.community_file(blob).await.unwrap().0 {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        tokio::time::timeout(SURE, gone)
            .await
            .expect("the collector didn't take the photo off the disk");
    };
    let_go(&photo).await;
    alice.shutdown().await.unwrap();
    net.record_senders();
    kim.open_blob_in(&community, &photo).await.unwrap();
    assert_eq!(asked_dan(), 0, "Dan's node was asked about it");
    let_go(&photo).await;
    let _ = kim.open_blob(&photo).await;
    assert!(asked_dan() > 0, "the test wouldn't have seen it");
    let alice = restart(dir.path(), &net, "Alice").await;
    net.record_senders();

    // Paused, it isn't asked for anywhere, and not of Dan either.
    let other = dir.path().join("bulbs");
    std::fs::write(&other, vec![7u8; 48 << 10]).unwrap();
    let bulbs = alice
        .import_community_file(&community, &other)
        .await
        .unwrap();
    let note = alice
        .post_community_note(&community, "bulbs", vec![bulbs])
        .unwrap();
    let note = alice.community_record(&note).unwrap().unwrap();
    kim.receive_community(&note, None).unwrap();
    call(&kim, ClientRequest::CommunityPause { community }).await;
    let why = kim.open_blob_in(&community, &bulbs.blob).await.unwrap_err();
    assert!(why.to_string().contains("paused"), "{why:#}");
    assert_eq!(asked_dan(), 0, "Dan's node was asked about it");

    // The control: Dan's own photo is asked of his node.
    let ClientResponse::Item { item } = call(&kim, ClientRequest::Show { id: dans_photo }).await
    else {
        panic!("Dan's post isn't here");
    };
    let photo: BlobHash = item.attachments[0].attachment.blob;
    let_go(&photo).await;
    kim.open_blob(&photo).await.unwrap();
    assert!(asked_dan() > 0, "the test wouldn't have seen it");
    for node in [alice, bob, kim, dan] {
        node.shutdown().await.unwrap();
    }
}
