//! The notes of the comparison of ADR 0047's amendment of 2026-12-21 give
//! their authors nothing by themselves, checked at nodes started exactly as
//! the comparison's harness starts them (`hosting::places::World`).
//!
//! Sam's identity is made before any node starts, and every node's
//! settings name her a poster, as the harness does for the 50 nodes that
//! write a note. She's no founding member. Her node subscribes once
//! everything is where it belongs, so the one record it has that anyone
//! lacks is her note:
//!
//! - Alice's node takes the note from Sam's own node, the only one that
//!   has it. It credits Sam no day of work for it.
//! - Jimmy's node takes it from Alice's while Sam's is switched off. It
//!   credits Sam nothing either, and credits Alice one day: passing a note
//!   on is work like passing on any record, and the note adds that one
//!   record to what there is to pass on.
//! - Sam's standing is what it was before the note at every node, hers
//!   among them: never a member. No node holds a voucher for her, after
//!   the members' nodes signed those due.
//!
//! The same holds with both of the amendment's switches off (variant A)
//! and on (variant D). It moves the test clock, so it's a test file of its
//! own.

use std::time::Duration;

use osp_node::{SimSettings, simnet::SimNet};
use osp_proto::{CommunityId, ObjectId, standing::Status};
use osp_sim::hosting::{
    DAY_MS, HOUR_MS, Peer, ROUND_MS, add_contact, clock_to, found_with,
    places::{self, Plan, Variant, World},
};

/// `subject`'s days of work at `at`'s node.
fn days(at: &Peer, c: &CommunityId, subject: &Peer) -> i64 {
    let subject = subject.node.identity().to_string();
    at.node
        .community_work_days_by_subject(c)
        .unwrap()
        .into_iter()
        .find(|(s, _)| *s == subject)
        .map_or(0, |(_, days)| days)
}

/// Rounds of `pulling`'s nodes, a test-clock round apart from `*now`, until
/// `done` or `most` rounds.
async fn rounds(now: &mut i64, pulling: &[&Peer], most: usize, done: impl Fn() -> bool) -> bool {
    for _ in 0..most {
        *now += ROUND_MS;
        clock_to(*now);
        for p in pulling {
            p.node.pull_communities().await.ok();
        }
        if done() {
            return true;
        }
    }
    done()
}

fn holds(p: &Peer, id: &ObjectId) -> bool {
    p.node.community_stored(id).unwrap()
}

async fn a_note_gives_nothing(variant: Variant, seed: u64) {
    let dir = tempfile::tempdir().unwrap();
    osp_proto::clock::reset();
    osp_proto::clock::start_at(osp_proto::parse_rfc3339_ms(places::CLOCK_START).unwrap());
    osp_node::community::set_network_wait(Duration::from_secs(1));
    let net = SimNet::new(seed);
    // The harness's own world for the settings and the identity: 8
    // subscribers, of whom the last joins late and writes a note.
    let plan = Plan {
        late: 1,
        slow: 0,
        notes_each: 1,
        ..Plan::approved(variant)
    };
    let world = World::new(plan, seed, 8, dir.path()).unwrap();
    let poster = world.roles().late[0];
    let settings = world.settings(SimSettings {
        community_disk_floor: 0,
        own_community_rounds: false,
        ..SimSettings::default()
    });
    assert_eq!(settings.kept_places, variant.kept_places());
    assert_eq!(settings.reintroduce, variant.reintroduce());
    assert_eq!(settings.fixture_posters.len(), 2);
    let homes = dir.path().join("homes");
    // Each node as the harness starts one: on the line the world gives it,
    // Sam's for the identity made for her.
    let start = |name: &'static str, words: Option<String>| {
        let (homes, net, settings) = (homes.clone(), net.clone(), settings.clone());
        let line = world.line(poster);
        async move {
            Peer::start_placed(&homes, &net, line, name, 64, 0, words.as_deref(), settings)
                .await
                .unwrap()
        }
    };
    let alice = start("Alice", None).await;
    let kim = start("Kim", None).await;
    let jimmy = start("Jimmy", None).await;
    let mut sam = start("Sam", world.words(poster).map(str::to_string)).await;
    assert!(world.posters().contains(&sam.node.identity()));

    // Alice founds Gardeners with Kim: two members' nodes that could vouch.
    let c = found_with(&alice.node, "Gardeners", &[kim.node.identity()])
        .await
        .unwrap()
        .id;
    for text in ["Alice's beans", "Alice's peas"] {
        alice
            .node
            .post_community_note(&c, text, Vec::new())
            .unwrap();
    }
    let mut now = osp_proto::clock::now_ms();
    for p in [&kim, &jimmy] {
        p.node
            .subscribe_community(&c, Some(alice.media))
            .await
            .unwrap();
    }
    rounds(&mut now, &[&alice, &kim, &jimmy], 10, || false).await;
    // Sam's node subscribes now, and holds what the others hold.
    sam.node
        .subscribe_community(&c, Some(alice.media))
        .await
        .unwrap();
    rounds(&mut now, &[&alice, &kim, &jimmy, &sam], 10, || false).await;

    // The next UTC day, so a day of work credited from here is a new one.
    now = (now / DAY_MS + 1) * DAY_MS + HOUR_MS;
    clock_to(now);
    let everyone = [&alice, &kim, &jimmy, &sam];
    let before: Vec<Status> = everyone
        .iter()
        .map(|p| {
            p.node
                .community_standing_now(&c, &sam.node.identity())
                .unwrap()
                .status
        })
        .collect();
    for p in [&alice, &kim, &jimmy] {
        assert_eq!(days(p, &c, &sam), 0, "{} before the note", p.name);
    }
    let alices_before = days(&jimmy, &c, &alice);

    // Sam's note, at her node alone. Alice's node is given Sam's as a
    // contact and takes the note from it: nowhere else has it.
    let note = sam
        .node
        .post_community_note(&c, "Sam's tomatoes", Vec::new())
        .unwrap();
    add_contact(&alice.node, c, sam.media).await.unwrap();
    assert!(
        rounds(&mut now, &[&alice], 60, || holds(&alice, &note)).await,
        "Alice's node didn't take Sam's note from Sam's node"
    );
    assert!(!holds(&jimmy, &note) && !holds(&kim, &note));
    assert_eq!(days(&alice, &c, &sam), 0, "from her own node");

    // Sam's node is switched off. Jimmy's takes the note from Alice's.
    sam.set_online(false);
    assert!(
        rounds(&mut now, &[&jimmy, &kim], 60, || holds(&jimmy, &note)
            && holds(&kim, &note))
        .await,
        "the note didn't go on from Alice's node"
    );
    sam.set_online(true);
    rounds(&mut now, &[&alice, &kim, &jimmy, &sam], 5, || false).await;

    // Nobody credits Sam a day. Whoever took the note from Alice's node
    // credits Alice the day: the note is one more record to pass on.
    for p in [&alice, &kim, &jimmy] {
        assert_eq!(days(p, &c, &sam), 0, "{} after the note", p.name);
    }
    assert_eq!(
        days(&jimmy, &c, &alice),
        alices_before + 1,
        "passing the note on is a day's work"
    );

    // The members' nodes sign the vouchers due: none is for Sam, and her
    // standing is what it was at every node.
    for p in [&alice, &kim] {
        p.node.community_vouch_now().unwrap();
    }
    rounds(&mut now, &[&alice, &kim, &jimmy, &sam], 5, || false).await;
    let sams = sam.node.identity().to_string();
    for (p, was) in [&alice, &kim, &jimmy, &sam].into_iter().zip(before) {
        let vouchers = p.node.community_valid_vouchers(&c).unwrap();
        assert!(
            vouchers.iter().all(|(_, subject)| *subject != sams),
            "{}: {vouchers:?}",
            p.name
        );
        let standing = p
            .node
            .community_standing_now(&c, &sam.node.identity())
            .unwrap();
        assert_eq!(standing.status, was, "{}", p.name);
        assert_eq!(standing.status, Status::Never, "{}", p.name);
        assert!(standing.office.is_none());
    }
    for p in [alice, kim, jimmy, sam] {
        p.shutdown().await.unwrap();
    }
}

/// One test for both, as each moves the process's test clock.
#[tokio::test(flavor = "multi_thread")]
async fn a_note_gives_its_author_no_work_no_voucher_and_no_membership() {
    a_note_gives_nothing(Variant::A, 721).await;
    a_note_gives_nothing(Variant::D, 722).await;
}
