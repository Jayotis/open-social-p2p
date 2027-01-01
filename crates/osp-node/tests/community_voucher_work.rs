//! A voucher is work for the peer that served it once it's found valid, and
//! so is what names one (ADR 0048, 5.1b), on the simulated network with real
//! nodes and nothing credited by hand.
//!
//! Gail's and Hana's vouchers for Alice come to Jo's node from Alice's ten
//! minutes before midnight (UTC), and Alice's sponsorship of Zoe's post,
//! which names them. The vouchers name those that made Gail and Hana
//! members. These are past their 60 days, and Jo's node had no use for them
//! until a voucher here named them (5.2b). So the walk can't decide Gail's
//! and Hana's yet, nor whether Alice could sponsor, and all of it is
//! nobody's work. After midnight the next round fetches the four by their
//! IDs, and the walk finds every one valid. Now what came before midnight is
//! work of the node that served it, of the day it came on, and is credited
//! once.
//!
//! This file moves the test clock, so it holds one test.

#[path = "support/discussion.rs"]
mod discussion;

use discussion::*;
use osp_node::{Node, community::StandingEvent, simnet::SimNet};
use osp_proto::{
    CommunityBody, CommunityId, ObjectId, PublicKey, SecretKey, SignedObject,
    community::FixtureFounding,
    sponsorship::{Sponsorship, WriterBasis},
    standing::{IssuerBasis, MembershipVoucher, POLICY},
    work::day_of,
};

/// Gardeners, founded by `alice`, its founder, 90 days ago with `bob`, on
/// `node`.
async fn founded(node: &Node, alice: &SecretKey, bob: &SecretKey) -> CommunityId {
    let body = CommunityBody::FixtureFounding(FixtureFounding {
        name: "Gardeners".into(),
        members: vec![alice.public(), bob.public()],
        rules: String::new(),
        founders: vec![alice.public()],
        writers: Vec::new(),
        restricted: Vec::new(),
    });
    let founded = sign(alice, None, body, now() - 90 * DAY);
    let id = CommunityId::of_founding(founded.id());
    write(node, &founded);
    node.subscribe_community(&id, None).await.unwrap();
    id
}

/// What shows somebody a member: founding standing, or the vouchers `named`.
fn on(named: &[SignedObject]) -> IssuerBasis {
    match named {
        [] => IssuerBasis::Founding,
        named => IssuerBasis::Vouchers {
            vouchers: named.iter().map(|v| v.id()).collect(),
        },
    }
}

/// `by`'s voucher for `subject`, `days` days old, on founding standing or
/// on the vouchers `named`.
fn voucher(
    by: &SecretKey,
    community: CommunityId,
    subject: &SecretKey,
    named: &[SignedObject],
    days: i64,
) -> SignedObject {
    let body = CommunityBody::MembershipVoucher(MembershipVoucher {
        subject: subject.public(),
        renews: None,
        issuer_basis: on(named),
        policy: POLICY,
    });
    sign(by, Some(community), body, now() - days * DAY)
}

/// The work noted on `node` since its log was last read: the day of each,
/// and whose record it was.
fn noted(node: &Node) -> Vec<(i64, PublicKey)> {
    let mut noted = Vec::new();
    for line in node.take_standing_events() {
        if let StandingEvent::WorkNoted { day, authors, .. } = line.event {
            noted.extend(authors.into_iter().map(|author| (day, author)));
        }
    }
    noted
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_found_valid_after_midnight_is_work_of_the_day_it_came_on() {
    osp_proto::clock::to_next_midday();
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(995);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let [alice, bob, gail, hana, zoe] = [0; 5].map(|_| SecretKey::generate());
    let gardeners = founded(&alices_node, &alice, &bob).await;
    let jo = start(dir.path(), &net, "Jo").await;
    jo.subscribe_community(&gardeners, Some(media(&alices_node).await))
        .await
        .unwrap();
    pull(&jo).await;
    // The days Jo's node credits the owner of Alice's node with.
    let credited = || {
        let rows = jo.community_work_rows(&gardeners, &alices_node.identity());
        let days = rows.unwrap().into_iter().map(|(day, _)| day);
        days.collect::<Vec<_>>()
    };
    let first = credited();
    noted(&jo);

    // Ten minutes before the next midnight Alice's node has heard of all of
    // it, and walked the vouchers.
    pass(36 * 60 * MINUTE - 10 * MINUTE);
    let old =
        [&gail, &hana].map(|whose| [&alice, &bob].map(|by| voucher(by, gardeners, whose, &[], 65)));
    let theirs = [
        voucher(&gail, gardeners, &alice, &old[0], 40),
        voucher(&hana, gardeners, &alice, &old[1], 40),
    ];
    let sponsorship = CommunityBody::Sponsorship(Sponsorship {
        post: ObjectId::of(b"what Zoe posted"),
        author: zoe.public(),
        writer_basis: WriterBasis::Founding,
        member_basis: on(&theirs),
    });
    let sponsorship = sign(&alice, Some(gardeners), sponsorship, now() - 20 * DAY);
    for voucher in theirs.iter().chain(old.iter().flatten()) {
        write(&alices_node, voucher);
    }
    write(&alices_node, &sponsorship);
    alices_node.walk_community_vouchers(&gardeners).unwrap();
    pull(&jo).await;
    let came_on = day_of(now());
    let here = |records: &[SignedObject]| records.iter().all(|obj| stored(&jo, obj));
    assert!(here(&theirs) && stored(&jo, &sponsorship));
    let olds = || old.iter().flatten().filter(|obj| stored(&jo, obj)).count();
    assert_eq!(olds(), 0, "not walked back yet");
    assert_eq!(noted(&jo), [], "none of it is known to be valid");
    assert_eq!(credited(), first);

    // Midnight passes, and the four that they name come.
    pass(20 * MINUTE);
    pull(&jo).await;
    assert_eq!(day_of(now()), came_on + 1);
    assert_eq!(olds(), 4);
    let mut work = noted(&jo);
    let mut due = vec![
        (came_on, gail.public()),
        (came_on, hana.public()),
        (came_on, alice.public()),
        (came_on + 1, alice.public()),
        (came_on + 1, bob.public()),
    ];
    work.sort();
    due.sort();
    assert_eq!(work, due, "each of the day it came on");
    let days = [&first[..], &[came_on, came_on + 1]].concat();
    assert_eq!(credited(), days);

    // Once.
    pull(&jo).await;
    assert_eq!((noted(&jo), credited()), (vec![], days));
}
