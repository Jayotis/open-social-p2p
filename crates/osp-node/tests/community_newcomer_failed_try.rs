//! A newcomer whose introduction was taken, and whose contact's first try
//! of her failed (ADR 0047 §4.2, amended 2026-12-16), on the simulated
//! network, over two UTC midnights of test clock.
//!
//! In the run at 1,000 subscribers (2026-12-17), four newcomers' contacts
//! took their introductions, yet every ask for referrals in their first
//! day was answered empty, and they stayed short of peers. The saved
//! results don't say what each contact did. This reproduces one way it
//! comes about, by the rules as they stand: the contact's first try of the
//! newcomer fails.
//!
//! Alice's node is the contact, and has reached 4 early subscribers. She
//! posts a note an hour, so a pull from her node brings something new,
//! after which a newcomer introduces itself and asks for referrals. Kim
//! and Jimmy join through her at midday, and both introductions are taken.
//! Kim's node is cut off for Alice's next round: her node tries Kim first,
//! which fails, then Jimmy, who serves her. Kim's node is back a few
//! seconds later.
//!
//! - **Jimmy**, tried and reached, gets referrals at his next ask, an hour
//!   on, and has 3 reachable peers other than Alice within 4 hours.
//! - **Kim** waits her day, as any lead whose try failed does: Alice's node
//!   doesn't try her again until a day after the failed try. Meanwhile her
//!   asks are answered empty, as Alice's node hasn't reached her: 7 on her
//!   first UTC day, an hour apart, then none till midnight, and 7 more
//!   after it. Her introduction, sent again a day after it was taken, is
//!   answered known and changes nothing. A day after the failed try, Alice's
//!   node tries her again and reaches her, but her asks for that UTC day
//!   are spent. Her next ask, after the next midnight, brings referrals,
//!   about 36 hours after she joined, and she then has 3 reachable peers
//!   other than Alice within 3 rounds.
//!
//! Nothing here is a broken rule: each wait is one the rules set. It's
//! a limitation of the rules together, written up in Doc 43.
//!
//! It moves the clock, so it's a test file of its own.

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

const HOUR: Duration = Duration::from_secs(60 * 60);
/// Hours of rounds after the failed try, at one hour and a minute each:
/// past the second midnight, and 3 rounds more.
const STEPS: usize = 39;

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

fn write(node: &Node, obj: &SignedObject) {
    assert!(matches!(
        node.receive_community(obj, None).unwrap(),
        Received::Stored { .. }
    ));
}

async fn round(node: &Node) {
    node.pull_communities().await.unwrap();
}

/// Alice posts note `n`.
fn post(node: &Node, alice: &SecretKey, community: CommunityId, n: usize) {
    let note = sign(
        alice,
        Some(community),
        CommunityBody::FixtureNote(FixtureNote {
            content: format!("Note {n}"),
            media: Vec::new(),
        }),
    );
    write(node, &note);
}

/// `node`'s reachable peers other than Alice's node.
fn others(node: &Node, community: &CommunityId, alice: EndpointId) -> usize {
    let (reachable, _) = node.community_peers(community).unwrap();
    reachable.iter().filter(|&&p| p != alice).count()
}

/// What one hour's rounds left, as Alice's node and Kim's see it.
#[derive(Debug, Clone, Copy)]
struct Hour {
    /// Alice's node's tries of potential peers so far, and whether Kim is
    /// a reachable peer of hers.
    alices_tries: u64,
    kim_reached: bool,
    /// Kim's asks for referrals so far, the referrals in their answers,
    /// and her reachable peers other than Alice.
    kims_asks: u64,
    kims_referrals: u64,
    kims_others: usize,
    /// The introductions Kim's node has sent so far, those taken among
    /// them, and those answered known.
    kims_intros: (u64, u64, u64),
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newcomer_whose_first_try_fails_waits_for_the_next_try_and_the_next_utc_day() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    // Kim's node is cut off for one try: it isn't waited for long.
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(53);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let alices_media = media(&alices_node).await;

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
    post(&alices_node, &alice, gardeners, 0);
    let mut notes = 1;
    alices_node
        .subscribe_community(&gardeners, None)
        .await
        .unwrap();

    // Four early subscribers join through Alice, and her node reaches
    // each, one a round: the peers she'll refer.
    let mut early = Vec::new();
    for i in 0..4 {
        let node = start(dir.path(), &net, &format!("Early{i}")).await;
        node.subscribe_community(&gardeners, Some(alices_media))
            .await
            .unwrap();
        round(&node).await;
        early.push(node);
    }
    for _ in 0..4 {
        round(&alices_node).await;
    }
    let (reachable, potential) = alices_node.community_peers(&gardeners).unwrap();
    assert_eq!(reachable.len(), 4, "{reachable:?}");
    assert!(potential.is_empty(), "{potential:?}");

    // Kim, then Jimmy, join through Alice: both introductions are taken,
    // and both first asks answered empty, as her node hasn't tried them.
    let kim = start(dir.path(), &net, "Kim").await;
    let kims_media = media(&kim).await;
    kim.subscribe_community(&gardeners, Some(alices_media))
        .await
        .unwrap();
    round(&kim).await;
    osp_proto::clock::advance(Duration::from_secs(1));
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jimmys_media = media(&jimmy).await;
    jimmy
        .subscribe_community(&gardeners, Some(alices_media))
        .await
        .unwrap();
    round(&jimmy).await;
    for node in [&kim, &jimmy] {
        let d = node.community_diag();
        assert_eq!(d.intros_sent.accepted, 1, "{:?}", d.intros_sent);
        assert_eq!((d.asks.asked, d.asks.empty), (1, 1), "{:?}", d.asks);
    }
    assert_eq!(alices_node.community_diag().introductions.taken, 6);
    let (_, potential) = alices_node.community_peers(&gardeners).unwrap();
    assert_eq!(potential, [kims_media, jimmys_media]);

    // Kim's node is cut off for Alice's next round. Her node tries Kim
    // first, as the older introduction, which fails, then Jimmy, who
    // serves her a checked record and is reachable.
    assert!(net.set_online(kims_media, false));
    round(&alices_node).await;
    assert!(net.set_online(kims_media, true));
    let tries = alices_node.community_diag().tries;
    assert_eq!((tries.attempted, tries.served), (6, 5), "{tries:?}");
    assert_eq!(
        tries.connect_timeout + tries.connect_error + tries.request_failed,
        1,
        "{tries:?}"
    );
    let (reachable, potential) = alices_node.community_peers(&gardeners).unwrap();
    assert!(reachable.contains(&jimmys_media), "{reachable:?}");
    assert!(!reachable.contains(&kims_media), "{reachable:?}");
    assert_eq!(potential, [kims_media]);

    // Hours of rounds: Alice posts, Kim's node pulls (and Jimmy's, for 4
    // hours), then Alice's.
    let mut hours: Vec<Hour> = Vec::new();
    let mut jimmys_referrals = 0;
    let mut jimmys_others = 0;
    for step in 1..=STEPS {
        osp_proto::clock::advance(HOUR + Duration::from_secs(60));
        post(&alices_node, &alice, gardeners, notes);
        notes += 1;
        round(&kim).await;
        if step <= 4 {
            round(&jimmy).await;
            if step == 1 {
                jimmys_referrals = jimmy.community_diag().asks.referrals;
            }
            jimmys_others = others(&jimmy, &gardeners, alices_media);
        }
        round(&alices_node).await;
        let (reachable, _) = alices_node.community_peers(&gardeners).unwrap();
        let k = kim.community_diag();
        hours.push(Hour {
            alices_tries: alices_node.community_diag().tries.attempted,
            kim_reached: reachable.contains(&kims_media),
            kims_asks: k.asks.asked,
            kims_referrals: k.asks.referrals,
            kims_others: others(&kim, &gardeners, alices_media),
            kims_intros: (
                k.intros_sent.sent,
                k.intros_sent.accepted,
                k.intros_sent.known,
            ),
        });
    }
    // `hours[h - 1]` is the hour `h` after the failed try.
    let at = |h: usize| hours[h - 1];

    // Jimmy: referrals at his next ask, an hour on, and 3 reachable peers
    // other than Alice within 4 hours.
    assert!(jimmys_referrals >= 3, "{jimmys_referrals}");
    assert!(jimmys_others >= 3, "{jimmys_others}");

    // Kim: Alice's node tries her again only a day after the failed try.
    for h in 1..=23 {
        assert_eq!(at(h).alices_tries, 6, "hour {h}: {:?}", at(h));
        assert!(!at(h).kim_reached, "hour {h}: {:?}", at(h));
    }
    assert_eq!(at(24).alices_tries, 7, "{:?}", at(24));
    assert!(at(24).kim_reached, "{:?}", at(24));

    // Her asks till then: 7 on her first UTC day, the first and 6 retries
    // an hour apart, 7 more after midnight, all empty; then none, spent,
    // till the next midnight, though Alice's node reached her at hour 24.
    assert_eq!(at(11).kims_asks, 7, "{:?}", at(11));
    assert_eq!(at(35).kims_asks, 14, "{:?}", at(35));
    for h in 1..=35 {
        assert_eq!(at(h).kims_referrals, 0, "hour {h}: {:?}", at(h));
        assert_eq!(at(h).kims_others, 0, "hour {h}: {:?}", at(h));
    }
    let k = kim.community_diag();
    assert_eq!(k.asks.failed, 0, "{:?}", k.asks);
    assert!(k.asks.spent >= 1, "{:?}", k.asks);
    // Her introduction, sent again a day after it was taken: known. Read
    // at hour 35, while Alice's node is still her only peer: once she has
    // referrals, at hour 36, she introduces herself to the peers referred,
    // and the counts at the end have those in them too.
    assert_eq!(at(35).kims_intros, (2, 1, 1), "{:?}", at(35));
    assert!(
        k.intros_sent.sent > 2,
        "no introduction to a peer referred: {:?}",
        k.intros_sent
    );

    // After the second midnight, her next ask brings referrals, and she
    // has 3 reachable peers other than Alice within 3 rounds.
    assert!(at(36).kims_referrals >= 3, "{:?}", at(36));
    assert!(at(STEPS).kims_others >= 3, "{:?}", at(STEPS));
    osp_proto::clock::reset();
}
