//! Two new subscribers finding each other (ADR 0047 §4.2), on the simulated
//! network, over days of test clock. Alone in its own test binary: moving
//! the clock would expire other tests' checking subscriptions and waiting
//! records.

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
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::{FixtureFounding, FixtureNote},
};

const DAY: Duration = Duration::from_secs(86_400);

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

fn note(by: &SecretKey, community: CommunityId, text: &str) -> SignedObject {
    let body = CommunityBody::FixtureNote(FixtureNote {
        content: text.into(),
        media: Vec::new(),
    });
    sign(by, Some(community), body)
}

fn write(node: &Node, obj: &SignedObject) {
    assert!(matches!(
        node.receive_community(obj, None).unwrap(),
        Received::Stored { .. }
    ));
}

/// The stored records a round brought, whatever else failed.
async fn round(node: &Node) -> usize {
    node.pull_communities().await.unwrap().stored
}

/// Kim and Jimmy both subscribe through Alice's node, the founder's, and
/// nobody else. Each introduces itself to Alice when it pulls; Alice tries
/// each and finds it serves checked records, so refers each to the other a
/// day later. With Alice gone, Jimmy gets her last note from Kim.
///
/// Along the way, serving a founding record already held keeps a peer
/// reachable and never makes it a partner: Alice's node, which got nothing
/// new from either, has no partners, and Kim, who got nothing new from
/// Jimmy over two days of checks, doesn't count him as one. Jimmy, who got
/// a note he lacked from Kim, does.
#[tokio::test(flavor = "multi_thread")]
async fn two_new_subscribers_find_each_other_without_the_founder() {
    osp_proto::clock::reset();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(51);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let (alices_media, kims_media) = (media(&alices_node).await, media(&kim).await);
    let jimmys_media = media(&jimmy).await;

    let alice = SecretKey::generate();
    let founded = sign(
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
    let gardeners = CommunityId::of_founding(founded.id());
    write(&alices_node, &founded);
    write(&alices_node, &note(&alice, gardeners, "Tomatoes are in"));
    alices_node
        .subscribe_community(&gardeners, None)
        .await
        .unwrap();

    for node in [&kim, &jimmy] {
        node.subscribe_community(&gardeners, Some(alices_media))
            .await
            .unwrap();
        assert_eq!(round(node).await, 1);
    }
    // Both introduced themselves; Alice's node holds them as potential
    // peers only, and they hold no one but Alice.
    let (reachable, mut potential) = alices_node.community_peers(&gardeners).unwrap();
    assert!(reachable.is_empty(), "{reachable:?}");
    potential.sort();
    let mut both = vec![kims_media, jimmys_media];
    both.sort();
    assert_eq!(potential, both);

    // Alice's node tries one a round, in its newcomer place; each serves
    // the founding record she already holds, so is reachable.
    for _ in 0..2 {
        assert_eq!(round(&alices_node).await, 0);
    }
    let (mut reachable, potential) = alices_node.community_peers(&gardeners).unwrap();
    reachable.sort();
    assert_eq!(reachable, both);
    assert!(potential.is_empty(), "{potential:?}");
    assert!(
        alices_node
            .community_partners(&gardeners)
            .unwrap()
            .is_empty()
    );

    // A day on, each asks Alice again and is referred the other.
    osp_proto::clock::advance(DAY + Duration::from_secs(60));
    for (node, other) in [(&kim, jimmys_media), (&jimmy, kims_media)] {
        round(node).await;
        let (reachable, potential) = node.community_peers(&gardeners).unwrap();
        assert_eq!(reachable, [alices_media]);
        assert_eq!(potential, [other]);
    }

    // Alice writes once more; Kim's next round tries Jimmy, and gets it
    // from Alice. Then Alice goes.
    let late = note(&alice, gardeners, "Squash next week");
    write(&alices_node, &late);
    round(&kim).await;
    assert!(kim.community_record(&late.id()).unwrap().is_some());
    alices_node.shutdown().await.unwrap();

    // Jimmy reaches Kim, a peer he found through Alice, and gets the note.
    assert_eq!(round(&jimmy).await, 1);
    assert!(jimmy.community_record(&late.id()).unwrap().is_some());
    let (reachable, _) = jimmy.community_peers(&gardeners).unwrap();
    assert!(reachable.contains(&kims_media), "{reachable:?}");
    assert!(
        jimmy
            .community_partners(&gardeners)
            .unwrap()
            .contains(&kims_media)
    );

    // Kim reached Jimmy too, and checks him again a day later; he only
    // ever served what she held, so he's reachable and not her partner.
    let (reachable, _) = kim.community_peers(&gardeners).unwrap();
    assert!(reachable.contains(&jimmys_media), "{reachable:?}");
    osp_proto::clock::advance(DAY + Duration::from_secs(60));
    round(&kim).await;
    let (reachable, _) = kim.community_peers(&gardeners).unwrap();
    assert!(reachable.contains(&jimmys_media), "{reachable:?}");
    assert!(
        !kim.community_partners(&gardeners)
            .unwrap()
            .contains(&jimmys_media)
    );
    osp_proto::clock::reset();
}
