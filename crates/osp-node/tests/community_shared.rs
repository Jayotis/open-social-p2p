//! A shared node's day's worker on the simulated network, with `osp-sim`'s
//! settings for the measured run (ADR 0048 §5.6, parts 2 and 4).
//!
//! Kim's node carries Gardeners for Kim and Sam, whose profile binds the
//! same node and media endpoint. Alice's node, a founding member, pulls
//! Jimmy's notes from it and asks whose day each was:
//!
//! - an allocation change applies from the first day not yet fixed, and a
//!   fixed day stays, across a restart;
//! - each day goes to its fixed worker, Kim's to Kim and Sam's to Sam;
//! - then Kim's node changes its answer for Sam's day, and Alice's node,
//!   asking again, finds the conflict through the real check: every day
//!   the endpoint earned there goes, and its work doesn't count there for
//!   30 days from that moment.
//!
//! It moves the clock, so it's a test file of its own.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings, WorkerAnswer, WorkerQuestion,
    community::{Noted, Received, Removal, StandingEvent, TakenAs},
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, PublicKey, SecretKey, SignedObject,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse},
    work::day_of,
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn start(root: &Path, net: &SimNet, name: &str, sim: SimSettings, init: bool) -> Node {
    if init {
        let mut config = Config::local_test(name);
        config.endpoints.enabled = true;
        Node::init(&home(root, name), &config).unwrap();
    }
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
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

/// Sam's profile, binding the node and media endpoint Kim's profile binds:
/// a household sharing one node.
fn sams_profile(sam: &SecretKey, kims: &SignedObject) -> SignedObject {
    let Ok(Payload::Person(kim)) = kims.verify() else {
        panic!("Kim's profile");
    };
    let person = osp_proto::Person {
        actor: sam.public(),
        name: "Sam".into(),
        summary: None,
        discoverable: false,
        nodes: kim.nodes.clone(),
        media_endpoints: kim.media_endpoints.clone(),
        icon: None,
        attachment: Vec::new(),
        published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
    };
    SignedObject::sign(sam, &Payload::Person(person)).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shared_nodes_days_are_fixed_and_a_changed_answer_is_caught() {
    // It counts UTC days: run from a midday, so no midnight comes between
    // the days it moves to.
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(83);
    let logged = SimSettings {
        record_standing_events: true,
        ..SimSettings::default()
    };
    let alices_node = start(dir.path(), &net, "Alice", logged, true).await;
    let kims_node = start(dir.path(), &net, "Kim", SimSettings::default(), true).await;
    let (kim, sam, jimmy) = (
        kims_node.identity(),
        SecretKey::generate(),
        SecretKey::generate(),
    );
    let ClientResponse::Community { id: gardeners } = alices_node
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alices_node.identity(), jimmy.public()],
        })
        .await
    else {
        panic!("no community made");
    };
    kims_node
        .subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    // Its round fixes today's and tomorrow's worker: Kim, the owner alone.
    kims_node.pull_communities().await.unwrap();
    let today = day_of(osp_proto::clock::now_ms());

    // Sam joins the household after tomorrow is fixed: from the day after.
    let sams = sams_profile(&sam, &kims_node.profile());
    kims_node.keep_profile(&sams).unwrap();
    alices_node.keep_profile(&sams).unwrap();
    kims_node.set_day_worker_candidates(gardeners, vec![sam.public()]);
    assert_eq!(kims_node.day_worker_now(&gardeners, today).unwrap(), kim);
    assert_eq!(
        kims_node.day_worker_now(&gardeners, today + 1).unwrap(),
        kim,
        "tomorrow was fixed before the change"
    );
    assert_eq!(
        kims_node.day_worker_now(&gardeners, today + 2).unwrap(),
        sam.public(),
        "the first day not yet fixed"
    );

    // A restart, with the change forgotten and a dishonest answer ready:
    // the fixed days are as they were.
    kims_node.shutdown().await.unwrap();
    let lie: Arc<Mutex<Option<PublicKey>>> = Arc::default();
    let asked: Arc<Mutex<Vec<WorkerQuestion>>> = Arc::default();
    let hook = {
        let (lie, asked) = (lie.clone(), asked.clone());
        WorkerAnswer(Arc::new(move |q: &WorkerQuestion| {
            asked.lock().unwrap().push(*q);
            *lie.lock().unwrap()
        }))
    };
    let kims_node = start(
        dir.path(),
        &net,
        "Kim",
        SimSettings {
            worker_answer: Some(hook),
            ..SimSettings::default()
        },
        false,
    )
    .await;
    for (day, worker) in [(today, kim), (today + 1, kim), (today + 2, sam.public())] {
        assert_eq!(
            kims_node.day_worker_now(&gardeners, day).unwrap(),
            worker,
            "day {day} after the restart"
        );
    }
    let added = alices_node
        .handle(ClientRequest::CommunityContact {
            community: gardeners,
            endpoint: media(&kims_node).await,
        })
        .await;
    assert!(matches!(added, ClientResponse::Ok), "{added:?}");
    let endpoint = media(&kims_node).await;

    // Each day goes to its fixed worker: today Kim's, the day after
    // tomorrow Sam's.
    let serve = async |text: &str| {
        let obj = note(&jimmy, gardeners, text);
        assert!(matches!(
            kims_node.receive_community(&obj, None).unwrap(),
            Received::Stored { .. }
        ));
        alices_node.pull_communities().await.unwrap();
    };
    serve("Today: the beans are up").await;
    osp_proto::clock::advance(2 * DAY + Duration::from_secs(60));
    serve("Two days on: the peas too").await;
    assert_eq!(
        alices_node.community_work_rows(&gardeners, &kim).unwrap(),
        [(today, 1)]
    );
    assert_eq!(
        alices_node
            .community_work_rows(&gardeners, &sam.public())
            .unwrap(),
        [(today + 2, 1)]
    );
    assert!(
        asked
            .lock()
            .unwrap()
            .iter()
            .all(|q| q.community == gardeners),
        "the hook sees each question"
    );
    alices_node.take_standing_events();

    // Kim's node now says the day after tomorrow was Kim's. Alice's node
    // asks again and catches it.
    *lie.lock().unwrap() = Some(kim);
    alices_node
        .ask_worker_again(&gardeners, &endpoint, today + 2)
        .unwrap();
    let found_after = osp_proto::clock::now_ms();
    alices_node.pull_communities().await.unwrap();
    let log = alices_node
        .take_standing_events()
        .into_iter()
        .map(|l| l.event)
        .collect::<Vec<_>>();
    assert!(
        log.iter().any(|e| matches!(e, StandingEvent::WorkerTaken { day, worker, taken_as: TakenAs::Conflict, .. }
            if *day == today + 2 && *worker == kim)),
        "{log:?}"
    );
    let removed: Vec<_> = log
        .iter()
        .filter_map(|e| match e {
            StandingEvent::Removed {
                subject,
                day,
                removal: Removal::Conflict,
                ..
            } => Some((*subject, *day)),
            _ => None,
        })
        .collect();
    assert_eq!(
        removed.len(),
        2,
        "every day the endpoint earned there: {removed:?}"
    );
    assert!(removed.contains(&(kim, today)) && removed.contains(&(sam.public(), today + 2)));
    let until = log
        .iter()
        .find_map(|e| match e {
            StandingEvent::Blocked {
                endpoint: blocked,
                until_ms,
                removal: Removal::Conflict,
                at_ms,
                ..
            } if *blocked == endpoint => Some((*until_ms, *at_ms)),
            _ => None,
        })
        .expect("blocked");
    assert!(until.1 >= found_after, "from the moment it was found");
    assert_eq!(until.0 - until.1, 30 * DAY.as_millis() as i64);
    assert_eq!(
        alices_node.community_work_rows(&gardeners, &kim).unwrap(),
        []
    );
    assert_eq!(
        alices_node
            .community_work_rows(&gardeners, &sam.public())
            .unwrap(),
        []
    );

    // Its work there doesn't count now, whoever it names.
    *lie.lock().unwrap() = None;
    serve("Still two days on: the squash").await;
    let log = alices_node
        .take_standing_events()
        .into_iter()
        .map(|l| l.event)
        .collect::<Vec<_>>();
    assert!(
        log.iter().any(|e| matches!(
            e,
            StandingEvent::WorkNoted {
                noted: Noted::Blocked,
                ..
            }
        )),
        "{log:?}"
    );
    assert!(
        !log.iter()
            .any(|e| matches!(e, StandingEvent::Credited { .. })),
        "nothing credited while blocked"
    );
}
