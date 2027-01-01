//! A day's work that rests on a receipt no node had any more by the
//! evening (`docs/testing/p12-threads.md`, "Before formal acceptance"),
//! with real nodes on the simulated network.
//!
//! A placement keeps four receipts, the lowest IDs, so a receipt may
//! come, be credited as work, and give its place to another within the
//! hour. The harness read its register from what the nodes held at a
//! day's end, and such a receipt was never in it. The judge of credited
//! work asks no node what stands behind a record, so it could say nothing
//! of a day that rested on that receipt alone.
//!
//! Alice, a founder, places a post in Gardeners, and Bob's and Kim's
//! nodes take it and sign for it. After midnight (UTC) a receipt of
//! another founding member comes to Bob's node. It's all Kim's node gets
//! from Bob's that day, and Kim's node credits Bob the day for it. Then
//! four receipts with lower IDs come to both nodes, and no node holds the
//! first one any more.
//!
//! Two days later Jimmy's node joins, and has a member's note and the
//! placement from Kim's in one answer. The placement waits there for the
//! receipts that come after it, and is stored with them. A node says nothing
//! of whose standing is behind a record that waited, and nothing of its
//! answer waits for that: Kim's day at Jimmy's node is verified, on the
//! note.
//!
//! One run, judged twice:
//!
//! - by a register read from what the nodes hold at the day's end, as it
//!   was before: Bob's second day is unverified;
//! - by one that has every record the nodes handed over as they stored
//!   it (`SimSettings::stored_records`): it is verified, on the receipt's
//!   own basis.
//!
//! The clock is moved here, so this file holds one test.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Arc,
    time::Duration,
};

use osp_node::{
    Config, Node, SimSettings, StoredRecords,
    community::{CameAs, Logged, Received, StandingEvent},
    simnet::{Link, SimNet},
};
use osp_proto::{
    CommunityBody, CommunityId, CommunityRecord, EndpointId, ObjectId, Payload, PublicKey,
    SecretKey, SignedObject,
    clock::now_ms,
    community::{FixtureFounding, FixtureNote},
    placement::Receipt,
    rpc::{ClientRequest, ClientResponse},
    standing::IssuerBasis,
    work::day_of,
};
use osp_sim::{
    standing::{Lines, judge::Rule, read_lines, write_events},
    threads::{
        NodeInfo, Role,
        credited::{Described, Verified, read_register, verify},
        seen::{Rec, Register},
    },
};

/// A node whose log is kept, and which hands over what it stores.
async fn start(run: &Path, net: &SimNet, name: &str, stored: &Arc<StoredRecords>) -> Node {
    let mut config = Config::local_test(name);
    config.endpoints.enabled = true;
    let home = run.join("homes").join(name.to_lowercase());
    Node::init(&home, &config).unwrap();
    let sim = SimSettings {
        network: Some(net.link(Link::default())),
        community_disk_floor: 0,
        record_standing_events: true,
        stored_records: Some(stored.clone()),
        own_community_rounds: false,
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn media(node: &Node) -> EndpointId {
    node.media_addr().await.unwrap().id
}

fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
    let payload = Payload::Community(CommunityRecord {
        actor: by.public(),
        published: osp_proto::rfc3339_from_ms(now_ms() as u64),
        community,
        body,
    });
    SignedObject::sign(by, &payload).unwrap()
}

/// Puts `obj` in `node`, as if its author's node had sent it there.
fn write(node: &Node, obj: &SignedObject) {
    let received = node.receive_community(obj, None).unwrap();
    assert!(matches!(received, Received::Stored { .. }), "{received:?}");
}

fn holds(node: &Node, id: &ObjectId) -> bool {
    node.community_record(id).unwrap().is_some()
}

/// The receipt `by` signed that `node` holds.
fn receipt_by(node: &Node, community: CommunityId, by: PublicKey) -> ObjectId {
    let live = node.community_live(&community).unwrap();
    let mut theirs = live.into_iter().filter(|id| {
        let obj = node.community_record(id).unwrap().unwrap();
        let Ok(Payload::Community(record)) = obj.stored_payload() else {
            return false;
        };
        record.actor == by && matches!(record.body, CommunityBody::Receipt(_))
    });
    theirs.next().expect("a receipt of theirs")
}

/// Alice's post "Tomatoes are in", placed in `community` and taken by
/// Bob's and Kim's nodes, each of which signs for it. Gives the
/// placement.
async fn placed(alice: &Node, bob: &Node, kim: &Node, community: CommunityId) -> ObjectId {
    let post = ClientRequest::Post {
        content: "Tomatoes are in".into(),
        attachments: vec![],
        uploads: vec![],
        upload: None,
    };
    let ClientResponse::Posted { id: post } = alice.handle(post).await else {
        panic!("Alice's node writes her post");
    };
    let place = ClientRequest::CommunityPlace { community, post };
    let waits = alice.handle(place).await;
    assert!(
        matches!(waits, ClientResponse::PlacementWaits { .. }),
        "{waits:?}"
    );
    // Bob's node reads Alice's list, hers signs the placement in its next
    // round, and Bob's takes it. Kim's node has it from Bob's.
    let contact = Some(media(alice).await);
    bob.subscribe_community(&community, contact).await.unwrap();
    for node in [bob, alice, bob] {
        node.pull_communities().await.unwrap();
    }
    let contact = Some(media(bob).await);
    kim.subscribe_community(&community, contact).await.unwrap();
    for _ in 0..2 {
        kim.pull_communities().await.unwrap();
    }
    let held = ClientRequest::CommunityPlacements { community, post };
    match kim.handle(held).await {
        ClientResponse::Placements { placements, .. } => {
            assert_eq!(placements.len(), 1, "{placements:?}");
            placements[0].placement
        }
        other => panic!("{other:?}"),
    }
}

/// Whether `log` says that `waited` was left waiting, and that another
/// record of the same answer was stored.
fn came_beside_one_that_waited(log: &[Logged], waited: &ObjectId) -> bool {
    let came = |as_: fn(&CameAs) -> bool| {
        log.iter().filter_map(move |l| match &l.event {
            StandingEvent::Came {
                request: Some(request),
                id,
                came_as,
                ..
            } if as_(came_as) => Some((*request, *id)),
            _ => None,
        })
    };
    let mut waits = came(|as_| matches!(as_, CameAs::Waiting)).filter(|(_, id)| id == waited);
    waits.any(|(request, _)| {
        let mut stored = came(|as_| matches!(as_, CameAs::Stored { .. }));
        stored.any(|(other, _)| other == request)
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_day_that_rests_on_a_receipt_let_go_the_same_day_is_verified() {
    osp_proto::clock::to_next_midday();
    let start_ms = now_ms();
    let run = tempfile::tempdir().unwrap();
    let net = SimNet::new(657);
    let stored = Arc::new(StoredRecords::default());
    let alice = start(run.path(), &net, "Alice", &stored).await;
    let bob = start(run.path(), &net, "Bob", &stored).await;
    let kim = start(run.path(), &net, "Kim", &stored).await;

    // Gardeners: the three owners and five more whose keys the test
    // holds, all founding members.
    let witnesses: Vec<SecretKey> = (0..5).map(|_| SecretKey::generate()).collect();
    let members: Vec<_> = [alice.identity(), bob.identity(), kim.identity()]
        .into_iter()
        .chain(witnesses.iter().map(SecretKey::public))
        .collect();
    let founded = sign(
        &SecretKey::generate(),
        None,
        CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: members.clone(),
            rules: String::new(),
            founders: vec![alice.identity()],
            writers: Vec::new(),
            restricted: Vec::new(),
        }),
    );
    write(&alice, &founded);
    let community = CommunityId::of_founding(founded.id());
    alice.subscribe_community(&community, None).await.unwrap();
    let placement = placed(&alice, &bob, &kim, community).await;
    // Kim's node has Bob's own receipt from his.
    let bobs = receipt_by(&kim, community, bob.identity());

    // One in the morning, UTC: the next day, and within the placement's
    // first, when receipts for it are in time.
    osp_proto::clock::advance(Duration::from_secs(13 * 60 * 60));
    let second_day = day_of(now_ms());
    assert_eq!(second_day, day_of(start_ms) + 1);
    let mut receipts: Vec<SignedObject> = witnesses
        .iter()
        .map(|by| {
            let body = CommunityBody::Receipt(Receipt {
                placement,
                member_basis: IssuerBasis::Founding,
            });
            sign(by, Some(community), body)
        })
        .collect();
    receipts.sort_by_key(|r| std::cmp::Reverse(r.id()));
    let (first, lower) = receipts.split_first().unwrap();

    // The highest comes to Bob's node, and Kim's has it from there.
    write(&bob, first);
    let pulled = kim.pull_communities().await.unwrap();
    assert_eq!(pulled.stored, 1, "{pulled:?}");
    assert!(holds(&kim, &first.id()));
    let credited: Vec<i64> = kim
        .community_work_rows(&community, &bob.identity())
        .unwrap()
        .into_iter()
        .map(|(day, _)| day)
        .collect();
    assert!(credited.contains(&second_day), "{credited:?}");

    // Four with lower IDs come to both, and it's gone from both.
    for receipt in lower {
        write(&bob, receipt);
        write(&kim, receipt);
    }
    let gone = |id: &ObjectId| ![&alice, &bob, &kim].iter().any(|node| holds(node, id));
    assert!(gone(&first.id()), "no node holds it any more");
    // Nor Bob's own, if its ID is higher than four of the others': each
    // run draws its own keys. The day it came rests on more than that.
    let came_and_gone = 1 + u64::from(gone(&bobs));

    // Two days later. Dora's node has the founding record and no more, and
    // Jimmy's joins through it. All the rest it has from Kim's.
    osp_proto::clock::advance(Duration::from_secs(48 * 60 * 60));
    let dora = start(run.path(), &net, "Dora", &stored).await;
    let jimmy = start(run.path(), &net, "Jimmy", &stored).await;
    let note = FixtureNote {
        content: "The beans are up".into(),
        media: vec![],
    };
    let note = CommunityBody::FixtureNote(note);
    write(&kim, &sign(&witnesses[0], Some(community), note));
    write(&dora, &founded);
    dora.subscribe_community(&community, None).await.unwrap();
    let contact = Some(media(&dora).await);
    jimmy
        .subscribe_community(&community, contact)
        .await
        .unwrap();
    let kims = media(&kim).await;
    jimmy.pull_community_from(&community, kims).await.unwrap();
    jimmy.pull_communities().await.unwrap();
    assert!(holds(&jimmy, &placement));
    let rows = jimmy.community_work_rows(&community, &kim.identity());
    assert_eq!(rows.unwrap().len(), 1, "Kim's day at Jimmy's node");

    // The day's end. The register as it was: what each node holds now.
    let mut held = Register::create(&run.path().join("held.jsonl")).unwrap();
    for node in [&alice, &bob, &kim, &dora, &jimmy] {
        for id in node.community_live(&community).unwrap() {
            held.of(node, &id).unwrap();
        }
    }
    held.flush().unwrap();
    // And as it is: every record a node stored.
    let mut every = Register::fed_by(&run.path().join("every.jsonl"), stored).unwrap();
    every.flush().unwrap();

    let mut nodes = Vec::new();
    for (name, role, node) in [
        ("Alice", Role::Founder, alice),
        ("Bob", Role::Member, bob),
        ("Kim", Role::Member, kim),
        ("Dora", Role::Member, dora),
        ("Jimmy", Role::Member, jimmy),
    ] {
        let media = media(&node).await.to_string();
        nodes.push(NodeInfo {
            name: name.into(),
            community: "Gardeners".into(),
            identity: node.identity().to_string(),
            endpoints: vec![media.clone()],
            media,
            role,
            joined_ms: start_ms,
        });
        let log = node.shutdown_taking_events().await.unwrap();
        if name == "Jimmy" {
            assert!(came_beside_one_that_waited(&log, &placement));
        }
        let path = run
            .path()
            .join("nodes")
            .join(name.to_lowercase())
            .join("events.jsonl");
        let mut out = Lines::create(&path).unwrap();
        write_events(&mut out, &log).unwrap();
        out.flush().unwrap();
    }
    let end_ms = now_ms();
    let founding = HashMap::from([(
        community.to_string(),
        members.iter().map(ToString::to_string).collect(),
    )]);
    let judged = |register: &str| -> (Vec<Rec>, HashSet<String>, Verified) {
        let recs: Vec<Rec> = read_lines(&run.path().join(register)).unwrap();
        let read = read_register(&recs, &founding, std::iter::empty(), std::iter::empty());
        let verified = verify(&Described {
            dir: run.path(),
            nodes: &nodes,
            did: &[],
            recs: &recs,
            read: &read,
            start_ms,
            end_ms,
            copy: false,
            before: None,
            rule: Rule::Shown,
            rule_before: None,
        })
        .unwrap();
        (recs, read.work, verified)
    };
    let of = |recs: &[Rec]| {
        recs.iter()
            .find(|r| r.id == first.id().to_string())
            .cloned()
    };

    let (recs, _, before) = judged("held.jsonl");
    assert_eq!(of(&recs), None);
    assert_eq!(before.unverified_days, 1, "{:?}", before.unverified);
    assert!(
        before.unverified[0].contains(&format!("Kim credited Bob a day (UTC day {second_day})")),
        "{:?}",
        before.unverified
    );
    assert_eq!(before.served_unknown, came_and_gone);

    let (recs, work, now) = judged("every.jsonl");
    let receipt = of(&recs).expect("the receipt that was let go is in the register");
    assert_eq!((receipt.kind.as_str(), receipt.founding), ("receipt", true));
    assert_eq!(receipt.names, Some(placement.to_string()));
    assert!(work.contains(&receipt.id), "a founding member's receipt");
    assert_eq!(now.unverified_days, 0, "{:?}", now.unverified);
    assert_eq!(now.served_unknown, 0);
    assert_eq!(now.verified_days, before.verified_days + 1);

    // Nothing else changed between the two.
    for v in [&before, &now] {
        assert!(v.wrong.is_empty(), "{:?}", v.wrong);
        assert!(v.disagreements.is_empty(), "{:?}", v.disagreements);
        assert_eq!((v.tables_read, v.tables_unread, v.homes_absent), (5, 0, 0));
        assert!(v.unlogged.is_empty() && v.absent.is_empty(), "{v:?}");
    }
    assert_eq!(before.allowed_days, now.allowed_days);
}
