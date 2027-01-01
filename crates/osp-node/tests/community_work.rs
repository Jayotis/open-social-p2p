//! Community work to a voucher on the simulated network (ADR 0048 §5.1 and
//! §5.2, parts 5.1b and 5.2c), with no fixture work: Kim's node serves
//! Alice's records it lacked on three days, Alice's node asks Kim's
//! endpoint whose work that was, credits Kim, and on the third day signs
//! her a voucher on its own.
//!
//! Alice's node keeps the standing event log (ADR 0048 §5.6), and the log
//! is checked against what happened: every step from asking Kim's node for
//! Jimmy's notes to the voucher, and nothing taken away.
//!
//! It moves the clock a day at a time, so it's a test file of its own.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use iroh::EndpointId;
use osp_node::{
    Config, Node, SimSettings,
    community::{CameAs, Noted, Received, StandingEvent, TakenAs},
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, Payload, SecretKey, SignedObject,
    community::FixtureNote,
    rpc::{ClientRequest, ClientResponse},
    standing::IssuerBasis,
    work::day_of,
};

fn home(root: &Path, name: &str) -> PathBuf {
    root.join(name.to_lowercase())
}

async fn start(root: &Path, net: &SimNet, name: &str, log: bool) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    Node::init(&home(root, name), &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        record_standing_events: log,
        ..SimSettings::default()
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

/// The membership vouchers `node` holds in `community`, by subject.
fn voucher_subjects(node: &Node, community: &CommunityId) -> Vec<osp_proto::PublicKey> {
    node.community_live(community)
        .unwrap()
        .into_iter()
        .filter_map(|id| {
            let obj = node.community_record(&id).unwrap()?;
            let Ok(Payload::Community(record)) = obj.verify() else {
                return None;
            };
            match record.body {
                CommunityBody::MembershipVoucher(v) => Some(v.subject),
                _ => None,
            }
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn three_days_of_work_served_make_a_voucher_with_no_fixture_work() {
    // It counts UTC days: run from a midday, so no midnight comes between
    // the days it moves to.
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(79);
    let alices_node = start(dir.path(), &net, "Alice", true).await;
    let kim = start(dir.path(), &net, "Kim", false).await;
    // Jimmy, a founding member, writes notes; only Kim's node has them.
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
    kim.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    kim.pull_communities().await.unwrap();
    // Alice's owner gives Kim's node as a contact: Alice's pulls from it.
    let added = alices_node
        .handle(ClientRequest::CommunityContact {
            community: gardeners,
            endpoint: media(&kim).await,
        })
        .await;
    assert!(matches!(added, ClientResponse::Ok), "{added:?}");

    let mut days = Vec::new();
    let mut notes = Vec::new();
    for d in 0..3 {
        let today = day_of(osp_proto::clock::now_ms());
        days.push(today);
        // Nothing is due before the third day's work.
        assert_eq!(alices_node.community_vouch_now().unwrap(), 0, "day {d}");
        assert_eq!(voucher_subjects(&alices_node, &gardeners), [], "day {d}");
        let obj = note(&jimmy, gardeners, &format!("Day {d}: the beans are up"));
        notes.push(obj.id());
        assert!(matches!(
            kim.receive_community(&obj, None).unwrap(),
            Received::Stored { .. }
        ));
        alices_node.pull_communities().await.unwrap();
        assert_eq!(
            alices_node
                .community_work_rows(&gardeners, &kim.identity())
                .unwrap(),
            days.iter().map(|day| (*day, 1)).collect::<Vec<_>>(),
            "day {d}: Kim's endpoint served Jimmy's note, Alice's node lacked it"
        );
        if d < 2 {
            osp_proto::clock::advance(Duration::from_secs(24 * 60 * 60 + 60));
        }
    }
    // Three qualifying days: Alice's node vouches for Kim, on its founding
    // standing, and only for her. Its round may have done so already, at
    // its hour of the day; if not, its next turn does.
    alices_node.community_vouch_now().unwrap();
    assert_eq!(voucher_subjects(&alices_node, &gardeners), [kim.identity()]);
    // Once: nothing more is due.
    assert_eq!(alices_node.community_vouch_now().unwrap(), 0);
    let diag = alices_node.community_diag();
    assert_eq!(
        (diag.work.kept, diag.work.credited),
        (3, 3),
        "{:?}",
        diag.work
    );
    assert_eq!(
        diag.work.conflicts + diag.work.refused + diag.work.declined,
        0
    );
    // Its time taking in what Kim's node sent, a count a record: Jimmy's
    // three notes at least. And Kim's node's time answering Alice's: her
    // lists of IDs and her `get`s, each timed by kind.
    assert!(diag.phases.intake.count >= 3, "{:?}", diag.phases);
    let served = kim.community_diag().phases;
    assert!(
        served.serve_ids.count >= 1 && served.serve_get.count >= 3,
        "{served:?}"
    );
    // Its work tables as osp-sim reads them: Kim, one subject with 3 days,
    // an assignment a day, nothing waiting or blocked.
    let tables = alices_node.community_work_tables(&gardeners).unwrap();
    assert_eq!(
        (
            tables.subjects,
            tables.rows,
            tables.waiting,
            tables.assignments,
            tables.blocks
        ),
        (1, 3, 0, 3, 0),
        "{tables:?}"
    );
    // Its database, and of it the vouchers' tables with their indexes.
    let (all, vouchers) = alices_node
        .db_bytes(&["community_walk", "community_deps"])
        .unwrap();
    assert!(0 < vouchers && vouchers < all, "{vouchers} of {all}");
    // Its writes to the work tables, timed with the log on (part 5's
    // database time): Kim's work noted each day, and her assignments asked
    // for and taken.
    let time = alices_node.take_work_db_time();
    assert!(
        time.noting.calls >= 3 && time.settling.calls >= 3,
        "{time:?}"
    );
    assert!(
        time.noting.most_us <= time.noting.us && time.settling.most_us <= time.settling.us,
        "{time:?}"
    );

    // The log, from asking to the voucher.
    let kims_endpoint = media(&kim).await;
    let logged = alices_node.take_standing_events();
    // One session, numbered from 0 with no gap, opened by `Started`.
    assert!(matches!(logged[0].event, StandingEvent::Started { .. }));
    assert!(logged.iter().enumerate().all(|(i, l)| l.seq == i as u64));
    let log: Vec<_> = logged.into_iter().map(|l| l.event).collect();
    // Each round its pull of Gardeners, timed in wall time within the
    // round, with nothing left out (part 5's mark). Its own loop may have
    // run one too.
    let rounds: Vec<_> = log
        .iter()
        .filter_map(|e| match e {
            StandingEvent::Round {
                done,
                took_us,
                pulls,
                not_pulled,
                ..
            } => Some((*done, *took_us, pulls, not_pulled)),
            _ => None,
        })
        .collect();
    assert!(rounds.len() >= 3, "{rounds:?}");
    for (done, took_us, pulls, not_pulled) in &rounds {
        assert!(*done && not_pulled.is_empty(), "{rounds:?}");
        assert_eq!(
            pulls.iter().map(|p| p.community).collect::<Vec<_>>(),
            [gardeners]
        );
        assert!(
            pulls
                .iter()
                .all(|p| p.done && p.after_us + p.took_us <= *took_us),
            "{rounds:?}"
        );
    }
    for id in &notes {
        // What came is tied to the `get` that asked for it.
        let request = log
            .iter()
            .find_map(|e| match e {
                StandingEvent::Came {
                    id: came, request, ..
                } if came == id => Some(request.expect("came in answer to a get")),
                _ => None,
            })
            .expect("came");
        assert!(
            log.iter()
                .any(|e| matches!(e, StandingEvent::Asked { request: r, ids, .. }
                if *r == request && ids.contains(id))),
            "request {request} asked for it"
        );
        assert!(
            log.iter()
                .any(|e| matches!(e, StandingEvent::Asked { peer, ids, .. }
                if *peer == kims_endpoint && ids.contains(id))),
            "Alice's node asked Kim's for each note"
        );
        assert!(
            log.iter().any(|e| matches!(e, StandingEvent::Came { peer, id: came, author, came_as: CameAs::Stored { .. }, .. }
                if *peer == kims_endpoint && came == id && *author == jimmy.public())),
            "and each came from it, Jimmy's, and was stored"
        );
    }
    let noted: Vec<_> = log
        .iter()
        .filter_map(|e| match e {
            StandingEvent::WorkNoted {
                endpoint,
                day,
                authors,
                noted,
                ..
            } => {
                assert_eq!(*endpoint, kims_endpoint);
                assert_eq!(authors, &[jimmy.public()]);
                Some((*day, *noted))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        noted,
        days.iter()
            .map(|d| (*d, Noted::Waiting))
            .collect::<Vec<_>>(),
        "each day's note waited for the day's worker"
    );
    let taken: Vec<_> = log
        .iter()
        .filter_map(|e| match e {
            StandingEvent::WorkerTaken {
                endpoint,
                day,
                worker,
                taken_as,
                assignment,
                word,
                ..
            } => {
                assert_eq!((*endpoint, *worker), (kims_endpoint, kim.identity()));
                // The signed evidence: the assignment, and Kim's word it
                // came with, logged as evidence by its ID. That names her
                // and the endpoint, and nothing else of her.
                assert_eq!(
                    (assignment.endpoint, assignment.identity, assignment.day),
                    (kims_endpoint, kim.identity(), *day)
                );
                assert!(
                    log.iter()
                        .any(|e| matches!(e, StandingEvent::Evidence { id, object }
                    if id == word && object.signer() == kim.identity()
                        && matches!(object.verify(), Ok(Payload::Serves(s)) if s.endpoint == kims_endpoint)))
                );
                Some((*day, *taken_as))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        taken,
        days.iter()
            .map(|d| (*d, TakenAs::Kept { credited: true }))
            .collect::<Vec<_>>()
    );
    let asked = log
        .iter()
        .filter(|e| matches!(e, StandingEvent::WorkerAsked { .. }))
        .count();
    assert_eq!(asked, 3, "one question a day");
    let credited: Vec<_> = log
        .iter()
        .filter_map(|e| match e {
            StandingEvent::Credited {
                subject,
                day,
                endpoint,
                new_day,
                source_kept,
                ..
            } => {
                assert_eq!(
                    (*subject, endpoint.as_str(), *new_day, *source_kept),
                    (
                        kim.identity(),
                        kims_endpoint.to_string().as_str(),
                        true,
                        true
                    )
                );
                Some(*day)
            }
            _ => None,
        })
        .collect();
    assert_eq!(credited, days);
    let signed: Vec<_> = log
        .iter()
        .filter_map(|e| match e {
            StandingEvent::VoucherSigned {
                id,
                subject,
                renews,
                issuer_basis,
                ..
            } => Some((*id, *subject, *renews, issuer_basis.clone())),
            _ => None,
        })
        .collect();
    let [(voucher, subject, renews, basis)] = &signed[..] else {
        panic!("one voucher signed: {signed:?}");
    };
    assert_eq!(
        (*subject, *renews, basis),
        (kim.identity(), None, &IssuerBasis::Founding),
        "for Kim, on Alice's founding standing"
    );
    assert!(
        log.iter().any(|e| matches!(e, StandingEvent::StandingChanged { identity, before: None, after: Some(_), .. }
            if *identity == alices_node.identity().to_string())),
        "Alice's own founding standing, logged when first derived"
    );
    assert!(
        !log.iter().any(|e| matches!(
            e,
            StandingEvent::Removed { .. }
                | StandingEvent::Blocked { .. }
                | StandingEvent::Expired { .. }
                | StandingEvent::Displaced { .. }
                | StandingEvent::WorkerFailed { .. }
        )),
        "nothing taken away, expired or failed"
    );
    // Its walk finds the voucher valid, with each verdict logged; nothing
    // taken before comes again.
    alices_node.walk_community_vouchers(&gardeners).unwrap();
    let after = alices_node
        .take_standing_events()
        .into_iter()
        .map(|l| l.event)
        .collect::<Vec<_>>();
    assert!(
        after.iter().any(|e| matches!(e, StandingEvent::Walked { verdicts, .. }
            if verdicts.iter().any(|(id, v, why)| id == voucher && *v == "valid" && why.is_none()))),
        "{after:?}"
    );
    assert!(
        !after.iter().any(|e| matches!(
            e,
            StandingEvent::Credited { .. } | StandingEvent::VoucherSigned { .. }
        )),
        "taken once"
    );
}
