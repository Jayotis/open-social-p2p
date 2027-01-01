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
//! A second test has Sam at a node of his own too, and Bob's node pulling
//! from the shared one. The conflict Alice's node finds leaves the days Sam
//! earned through his own node, the voucher Alice's node signed him before
//! and all of Bob's node's tables as they were, and the shared endpoint's
//! work counts at Alice's node again once the 30 days are over (part 4's
//! other marks).
//!
//! A third has part 2's two changes of whom the node carries the community
//! for and its two restarts: one change after tomorrow's worker is fixed,
//! one before, and no fixed day ever changes.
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

/// Gives `node` the word of `who`, who shares it, that its media endpoint is
/// theirs: its answers to `worker` carry that (ADR 0048, 5.1).
async fn gives_word(node: &Node, who: &SecretKey) {
    let theirs = osp_proto::types::Serves {
        actor: who.public(),
        endpoint: media(node).await,
        published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
    };
    let word = SignedObject::sign(who, &Payload::Serves(theirs)).unwrap();
    node.keep_worker_word(word).unwrap();
}

/// Sam's profile, binding every node and media endpoint the profiles of
/// `nodes` bind: a household sharing one node, or Sam at two.
fn sams_profile(sam: &SecretKey, nodes: &[SignedObject]) -> SignedObject {
    let mut person = osp_proto::Person {
        actor: sam.public(),
        name: "Sam".into(),
        summary: None,
        discoverable: false,
        nodes: Vec::new(),
        media_endpoints: Vec::new(),
        icon: None,
        attachment: Vec::new(),
        published: osp_proto::rfc3339_from_ms(osp_proto::clock::now_ms() as u64),
    };
    for owners in nodes {
        let Ok(Payload::Person(owner)) = owners.verify() else {
            panic!("a node's profile");
        };
        person.nodes.extend(owner.nodes);
        person.media_endpoints.extend(owner.media_endpoints);
    }
    SignedObject::sign(sam, &Payload::Person(person)).unwrap()
}

/// What a receiver's node holds of others' work in `community`: each
/// subject's days, the sizes of its work tables (assignments and blocks
/// among them) and the vouchers its walk found valid.
fn work_held(node: &Node, community: &CommunityId) -> WorkHeld {
    let mut days = node.community_work_days_by_subject(community).unwrap();
    days.sort();
    let mut valid = node.community_valid_vouchers(community).unwrap();
    valid.sort();
    WorkHeld {
        days,
        tables: format!("{:?}", node.community_work_tables(community).unwrap()),
        valid,
    }
}

#[derive(Debug, PartialEq)]
struct WorkHeld {
    days: Vec<(String, i64)>,
    tables: String,
    valid: Vec<(String, String)>,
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
    let sams = sams_profile(&sam, &[kims_node.profile()]);
    kims_node.keep_profile(&sams).unwrap();
    alices_node.keep_profile(&sams).unwrap();
    gives_word(&kims_node, &sam).await;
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
    gives_word(&kims_node, &sam).await;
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

#[tokio::test(flavor = "multi_thread")]
async fn a_caught_conflict_takes_only_the_shared_endpoints_days_at_the_one_receiver() {
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(89);
    let logged = SimSettings {
        record_standing_events: true,
        ..SimSettings::default()
    };
    let lie: Arc<Mutex<Option<PublicKey>>> = Arc::default();
    let hook = {
        let lie = lie.clone();
        WorkerAnswer(Arc::new(move |_: &WorkerQuestion| *lie.lock().unwrap()))
    };
    let alices_node = start(dir.path(), &net, "Alice", logged, true).await;
    let kims_node = start(
        dir.path(),
        &net,
        "Kim",
        SimSettings {
            worker_answer: Some(hook),
            ..SimSettings::default()
        },
        true,
    )
    .await;
    // Sam's own node: its owner is a key of its own, and it carries
    // Gardeners for Sam alone, from before its first day is fixed.
    let sams_node = start(dir.path(), &net, "Sam2", SimSettings::default(), true).await;
    let bobs_node = start(dir.path(), &net, "Bob", SimSettings::default(), true).await;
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
    let today = day_of(osp_proto::clock::now_ms());
    sams_node.set_day_worker_candidates(gardeners, vec![sam.public()]);
    for node in [&kims_node, &sams_node] {
        node.subscribe_community(&gardeners, Some(media(&alices_node).await))
            .await
            .unwrap();
        node.pull_communities().await.unwrap();
    }
    // Sam's profile binds the shared node and his own. He joins the shared
    // one after its tomorrow is fixed: its day after tomorrow is his.
    let sams = sams_profile(&sam, &[kims_node.profile(), sams_node.profile()]);
    for node in [&alices_node, &kims_node, &sams_node, &bobs_node] {
        node.keep_profile(&sams).unwrap();
    }
    for node in [&kims_node, &sams_node] {
        gives_word(node, &sam).await;
    }
    kims_node.set_day_worker_candidates(gardeners, vec![sam.public()]);
    assert_eq!(
        kims_node.day_worker_now(&gardeners, today + 2).unwrap(),
        sam.public()
    );
    assert_eq!(
        sams_node.day_worker_now(&gardeners, today).unwrap(),
        sam.public()
    );
    let (shared, sams_own) = (media(&kims_node).await, media(&sams_node).await);
    for endpoint in [shared, sams_own] {
        let added = alices_node
            .handle(ClientRequest::CommunityContact {
                community: gardeners,
                endpoint,
            })
            .await;
        assert!(matches!(added, ClientResponse::Ok), "{added:?}");
    }
    // Bob's node knows the shared node alone.
    bobs_node
        .subscribe_community(&gardeners, Some(shared))
        .await
        .unwrap();
    bobs_node.pull_communities().await.unwrap();

    // Jimmy's note reaches one node. Alice's node pulls first, while that
    // node alone holds it, then Bob's.
    let serve = async |from: &Node, text: &str| {
        let obj = note(&jimmy, gardeners, text);
        assert!(matches!(
            from.receive_community(&obj, None).unwrap(),
            Received::Stored { .. }
        ));
        alices_node.pull_communities().await.unwrap();
        bobs_node.pull_communities().await.unwrap();
    };
    let rows = |of: &PublicKey| alices_node.community_work_rows(&gardeners, of).unwrap();

    // Today: the shared node's day is Kim's, Sam's own node's is Sam's.
    serve(&kims_node, "Today: the beans are up").await;
    serve(&sams_node, "Today: and the peas").await;
    osp_proto::clock::advance(DAY + Duration::from_secs(60));
    serve(&sams_node, "A day on: the squash").await;
    osp_proto::clock::advance(DAY);
    // The day after tomorrow: the shared node's day is Sam's.
    serve(&kims_node, "Two days on: the leeks").await;
    assert_eq!(rows(&kim), [(today, 1)]);
    assert_eq!(
        rows(&sam.public()),
        [(today, 1), (today + 1, 1), (today + 2, 1)],
        "two days through his own node, one through the shared one"
    );

    // Three days: Alice's node vouches for Sam. The voucher reaches the
    // shared node, and Bob's through it.
    alices_node.community_vouch_now().unwrap();
    alices_node.walk_community_vouchers(&gardeners).unwrap();
    let voucher = [(alices_node.identity().to_string(), sam.public().to_string())];
    assert_eq!(
        alices_node.community_valid_vouchers(&gardeners).unwrap(),
        voucher
    );
    kims_node.pull_communities().await.unwrap();
    bobs_node.pull_communities().await.unwrap();
    bobs_node.walk_community_vouchers(&gardeners).unwrap();
    let bobs_before = work_held(&bobs_node, &gardeners);
    assert_eq!(bobs_before.valid, voucher, "Bob's node holds it valid");
    assert!(
        bobs_before.days.iter().any(|(subject, days)| {
            [kim.to_string(), sam.public().to_string()].contains(subject) && *days > 0
        }),
        "Bob's node credited the shared endpoint's work too: {bobs_before:?}"
    );
    alices_node.take_standing_events();

    // The shared node now says the day after tomorrow was Kim's. Alice's
    // node asks again and catches it.
    *lie.lock().unwrap() = Some(kim);
    alices_node
        .ask_worker_again(&gardeners, &shared, today + 2)
        .unwrap();
    alices_node.pull_communities().await.unwrap();
    let found_ms = alices_node
        .take_standing_events()
        .into_iter()
        .find_map(|l| match l.event {
            StandingEvent::Blocked {
                endpoint,
                removal: Removal::Conflict,
                at_ms,
                ..
            } if endpoint == shared => Some(at_ms),
            _ => None,
        })
        .expect("the conflict found");

    // Earlier days through the shared endpoint go; those through Sam's own
    // node stay.
    assert_eq!(rows(&kim), []);
    assert_eq!(
        rows(&sam.public()),
        [(today, 1), (today + 1, 1)],
        "0 of the days through Sam's own endpoint removed"
    );
    // The voucher signed before stays valid at Alice's node, and no other
    // is signed or taken back.
    assert_eq!(alices_node.community_vouch_now().unwrap(), 0);
    alices_node.walk_community_vouchers(&gardeners).unwrap();
    assert_eq!(
        alices_node.community_valid_vouchers(&gardeners).unwrap(),
        voucher
    );
    // Bob's node, pulling from the shared node while it lies and after
    // the shared node has pulled from Alice's, changes nothing: its days,
    // assignments, blocks and the voucher are as they were.
    bobs_node.pull_communities().await.unwrap();
    kims_node.pull_communities().await.unwrap();
    bobs_node.pull_communities().await.unwrap();
    bobs_node.walk_community_vouchers(&gardeners).unwrap();
    assert_eq!(work_held(&bobs_node, &gardeners), bobs_before);
    assert_eq!(
        bobs_node.community_work_tables(&gardeners).unwrap().blocks,
        0
    );
    *lie.lock().unwrap() = None;

    // Sam's own node's work still counts at Alice's node: the day comes
    // back through it.
    let credited = |log: Vec<osp_node::community::Logged>| {
        log.into_iter()
            .filter(|l| matches!(l.event, StandingEvent::Credited { .. }))
            .count()
    };
    serve(&sams_node, "Two days on: the chard").await;
    assert_eq!(
        rows(&sam.public()),
        [(today, 1), (today + 1, 1), (today + 2, 1)]
    );
    alices_node.take_standing_events();

    // The shared endpoint's doesn't for 30 days from the moment the
    // conflict was found, and does again after.
    let to = |ms: i64| {
        osp_proto::clock::advance(Duration::from_millis(
            (ms - osp_proto::clock::now_ms()) as u64,
        ))
    };
    let thirty_days = 30 * DAY.as_millis() as i64;
    // A week at a time, since a node forgets a peer that served it nothing
    // for 14 days; then ten minutes short of the 30 days.
    let week = 7 * DAY.as_millis() as i64;
    for at in [
        week,
        2 * week,
        3 * week,
        4 * week,
        thirty_days - 10 * 60 * 1000,
    ] {
        to(found_ms + at);
        serve(&kims_node, "Inside the thirty days").await;
        let log = alices_node.take_standing_events();
        assert!(
            log.iter().any(|l| matches!(
                l.event,
                StandingEvent::WorkNoted {
                    noted: Noted::Blocked,
                    ..
                }
            )),
            "{at} ms after: {log:?}"
        );
        assert_eq!(credited(log), 0, "nothing credited inside the 30 days");
    }
    to(found_ms + thirty_days + 60 * 1000);
    let day = day_of(osp_proto::clock::now_ms());
    serve(&kims_node, "A minute past thirty days").await;
    assert_eq!(
        credited(alices_node.take_standing_events()),
        1,
        "credited again after"
    );
    assert_eq!(rows(&sam.public()).last(), Some(&(day, 1)));
}

#[tokio::test(flavor = "multi_thread")]
async fn two_changes_and_two_restarts_never_change_a_day_already_fixed() {
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(97);
    let alices_node = start(dir.path(), &net, "Alice", SimSettings::default(), true).await;
    let mut kims_node = start(dir.path(), &net, "Kim", SimSettings::default(), true).await;
    let (kim, sam, jo) = (
        kims_node.identity(),
        SecretKey::generate(),
        SecretKey::generate(),
    );
    let ClientResponse::Community { id: gardeners } = alices_node
        .handle(ClientRequest::CommunityFixture {
            name: "Gardeners".into(),
            members: vec![alices_node.identity()],
        })
        .await
    else {
        panic!("no community made");
    };
    kims_node
        .subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    for housemate in [&sam, &jo] {
        kims_node
            .keep_profile(&sams_profile(housemate, &[kims_node.profile()]))
            .unwrap();
    }
    let today = day_of(osp_proto::clock::now_ms());
    // The days fixed so far, each with its worker. A round fixes its day's
    // and the next day's, so only those are read: reading a later day
    // would fix it.
    let mut fixed: Vec<(i64, PublicKey)> = Vec::new();
    let round = async |node: &Node, fixed: &mut Vec<(i64, PublicKey)>, why: &str| {
        node.pull_communities().await.unwrap();
        let now = day_of(osp_proto::clock::now_ms());
        for day in [now, now + 1] {
            let worker = node.day_worker_now(&gardeners, day).unwrap();
            match fixed.iter().find(|(d, _)| *d == day) {
                Some((_, was)) => assert_eq!(worker, *was, "day {day} changed {why}"),
                None => fixed.push((day, worker)),
            }
        }
        for (day, was) in fixed.iter() {
            assert_eq!(
                node.day_worker_now(&gardeners, *day).unwrap(),
                *was,
                "day {day} changed {why}"
            );
        }
    };
    let restart = async |node: Node, carried: &[PublicKey]| {
        node.shutdown().await.unwrap();
        let node = start(dir.path(), &net, "Kim", SimSettings::default(), false).await;
        // What it carries is kept in memory only: set again before a round.
        node.set_day_worker_candidates(gardeners, carried.to_vec());
        node
    };

    // Today and tomorrow are Kim's, the owner alone, and stay hers over the
    // first restart.
    round(&kims_node, &mut fixed, "in the first round").await;
    kims_node = restart(kims_node, &[]).await;
    round(&kims_node, &mut fixed, "over the first restart").await;

    // The first change, after tomorrow's worker is fixed: Sam, from the
    // day after tomorrow. The node restarts tomorrow, and tomorrow is
    // still Kim's.
    kims_node.set_day_worker_candidates(gardeners, vec![sam.public()]);
    round(&kims_node, &mut fixed, "by the first change").await;
    osp_proto::clock::advance(DAY);
    kims_node = restart(kims_node, &[sam.public()]).await;
    round(&kims_node, &mut fixed, "over the second restart").await;
    osp_proto::clock::advance(DAY);
    round(&kims_node, &mut fixed, "on the first change's day").await;

    // The second change, as a day starts and before its round fixes
    // tomorrow's worker: Jo, from tomorrow. Today stays Sam's.
    osp_proto::clock::advance(DAY);
    kims_node.set_day_worker_candidates(gardeners, vec![jo.public()]);
    round(&kims_node, &mut fixed, "by the second change").await;
    osp_proto::clock::advance(DAY);
    round(&kims_node, &mut fixed, "on the second change's day").await;

    assert_eq!(
        fixed,
        [
            (today, kim),
            (today + 1, kim),
            (today + 2, sam.public()),
            (today + 3, sam.public()),
            (today + 4, jo.public()),
            (today + 5, jo.public()),
        ]
    );
}
