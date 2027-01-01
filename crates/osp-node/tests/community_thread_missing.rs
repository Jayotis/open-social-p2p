//! What a node says of a thread it holds part of, and whom it asks when
//! its owner looks for more (ADR 0049, 6.0h and 6.4, amended 2026-12-29),
//! on the simulated network with real nodes. Everything an owner does or
//! is told goes through the requests the app sends.
//!
//! Alice, Kim and Jimmy answer Alice's post 48 times, a second apart.
//! Alice's node holds all 48. Bob's node keeps replies since the 31st,
//! so it holds the last 17: he never let one go, and can't know there
//! were 31 before.
//!
//! **Alice, Bob and Jo.** Jo's node keeps replies since after the last,
//! and knows only Bob's.
//!
//! - He looks. Bob's node answers, and 17 come. Jo is told that 17
//!   earlier replies were found and that there may be more. His node let
//!   nothing go, so it counts nothing as missing.
//! - His node gets to know Alice's, and hears from Bob's again after.
//!   He looks again. Alice's node, not yet read for this thread, is asked
//!   before Bob's is asked twice, and the other 31 come.
//! - Nothing he's told says the thread is complete, before or after:
//!   looking for more stays offered.
//!
//! **Jan's node, with little room.** It held all 48, and her room for
//! communities is lowered: the oldest go for room, and her node says how
//! many.
//!
//! - **A peer that misleads** changes nothing it knows. One whose list of
//!   the thread is empty, one that lists everything and sends nothing,
//!   and Bob's, whose list ends early, each answer a look: the count of
//!   missing replies is what it was after each.
//! - **A peer that holds all 48 answers,** once she has given the
//!   community room again: every reply her node let go is back, and it's
//!   told as that many recovered.
//! - **What the owner is shown** carries counts of replies, and no name
//!   or count of a node that was asked.
//!
//! Each peer the test must watch or switch off is Alice's or Bob's node
//! behind an endpoint the test runs (`Liar`). The clock is moved here, so
//! this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{Liar, Lie, media, now, pass, start};
use osp_node::{Node, simnet::SimNet};
use osp_proto::{
    CommunityId, ObjectId,
    rpc::{ClientRequest, ClientResponse},
};
use replies::*;

/// The replies of `said` that `node` holds under `post`, as their places
/// in `said`.
async fn holds(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    said: &[ObjectId],
) -> Vec<usize> {
    let thread = thread(node, community, post).await;
    (0..said.len())
        .filter(|n| thread.iter().any(|r| r.reply == said[*n]))
        .collect()
}

/// `node` is given `peer` as a contact for `community` and pulls from it
/// once, a second after anything before: it knows it, and has heard from
/// it most lately.
async fn hears_from(node: &Node, community: CommunityId, peer: &Liar) {
    pass(1000);
    ok(
        node,
        ClientRequest::CommunityContact {
            community,
            endpoint: peer.id(),
        },
    )
    .await;
    node.pull_community_from(&community, peer.id())
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_says_what_it_let_go_and_asks_a_peer_not_yet_read_before_one_it_has() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(648);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let jan = start(dir.path(), &net, "Jan").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;

    // 48 replies of nearly 4,000 bytes, a second apart.
    let filler = "and another thing about tomatoes ".repeat(118);
    let mut said = Vec::new();
    for n in 0..16 {
        for (node, name) in [(&alice, "Alice"), (&kim, "Kim"), (&jimmy, "Jimmy")] {
            let text = format!("{n:02} from {name}: {filler}");
            said.push(reply(node, community, tomatoes, None, &text).await);
            pass(1000);
        }
    }
    hears(&alice, community, &[&kim, &jimmy]).await;
    let all: Vec<usize> = (0..48).collect();
    assert_eq!(holds(&alice, community, tomatoes, &said).await, all);
    let dated: Vec<i64> = {
        let thread = thread(&alice, community, tomatoes).await;
        said.iter()
            .map(|id| thread.iter().find(|r| r.reply == *id).unwrap().published_ms)
            .collect()
    };

    // Bob's node keeps replies since the 31st: it holds the last 17.
    let alices = media(&alice).await;
    bob.subscribe_community(&community, Some(alices))
        .await
        .unwrap();
    bob.keep_discussion_since(&community, dated[30]).unwrap();
    hears(&bob, community, &[&alice, &alice]).await;
    let last_17: Vec<usize> = (31..48).collect();
    assert_eq!(holds(&bob, community, tomatoes, &said).await, last_17);
    // He never let one go: his node counts nothing as missing, and says
    // only what the date says.
    let bobs_own = reading(&bob, community, tomatoes).await;
    assert_eq!(bobs_own.missing, 0);
    assert!(bobs_own.earlier && !bobs_own.members_uncertain);

    // Jan's node holds all 48, from Alice's node behind an endpoint the
    // test can switch off.
    let (alice_for_jan, first) = Liar::spawn(&net, alices, Lie::Watches).await;
    jan.subscribe_community(&community, Some(first.id()))
        .await
        .unwrap();
    for _ in 0..2 {
        hears_from(&jan, community, &first).await;
    }
    assert_eq!(holds(&jan, community, tomatoes, &said).await, all);
    let told = reading(&jan, community, tomatoes).await;
    assert_eq!((told.missing, told.found), (0, 0));
    assert!(!told.earlier && !told.look_for_more(), "{told:?}");

    // ---- Alice, Bob and Jo.
    pass(1000);
    let (_bob_router, bobs) = Liar::spawn(&net, media(&bob).await, Lie::Watches).await;
    let (_alice_router, alice_for_jo) = Liar::spawn(&net, alices, Lie::Watches).await;
    jo.subscribe_community(&community, Some(bobs.id()))
        .await
        .unwrap();
    jo.keep_discussion_since(&community, now()).unwrap();
    for _ in 0..2 {
        hears_from(&jo, community, &bobs).await;
    }
    assert!(holds(&jo, community, tomatoes, &said).await.is_empty());
    let told = reading(&jo, community, tomatoes).await;
    assert_eq!((told.missing, told.found), (0, 0));
    assert!(told.earlier && told.look_for_more(), "{told:?}");

    // He looks: Bob's node is the one his knows, and 17 come.
    let looked = look(&jo, community, tomatoes).await;
    assert_eq!(
        (looked.replies, looked.recovered, looked.not_kept),
        (17, 0, 0)
    );
    assert_eq!(holds(&jo, community, tomatoes, &said).await, last_17);
    let told = &looked.reading;
    assert_eq!((told.missing, told.found), (0, 17));
    assert!(told.earlier && !told.more, "there may be more: {told:?}");
    assert!(told.look_for_more());

    // His node gets to know Alice's, and hears from Bob's again after:
    // Bob's is the one that answered it most lately.
    hears_from(&jo, community, &alice_for_jo).await;
    hears_from(&jo, community, &bobs).await;
    assert_eq!(holds(&jo, community, tomatoes, &said).await, last_17);
    let (bob_asked, alice_asked) = (
        bobs.asked("thread").len(),
        alice_for_jo.asked("thread").len(),
    );
    assert!(bob_asked > 0 && alice_asked == 0);

    // He looks again: Alice's, not yet read, before Bob's a second time.
    let looked = look(&jo, community, tomatoes).await;
    assert_eq!(
        (looked.replies, looked.recovered, looked.not_kept),
        (31, 0, 0)
    );
    assert!(alice_for_jo.asked("thread").len() > alice_asked);
    assert_eq!(
        bobs.asked("thread").len(),
        bob_asked,
        "Bob's wasn't asked twice"
    );
    assert_eq!(holds(&jo, community, tomatoes, &said).await, all);
    let told = &looked.reading;
    assert_eq!((told.missing, told.found), (0, 48));
    assert!(
        told.earlier && told.look_for_more(),
        "nothing says the thread is complete: {told:?}"
    );

    // ---- Jan's node, with little room.
    const ROOM: u64 = 200_000;
    jan.set_community_quota(ROOM).await.unwrap();
    hears_from(&jan, community, &first).await;
    let kept = holds(&jan, community, tomatoes, &said).await;
    let gone = 48 - kept.len();
    assert!(gone > 0 && gone <= 31, "{kept:?}");
    assert_eq!(kept, (gone..48).collect::<Vec<_>>(), "the oldest went");
    let told = reading(&jan, community, tomatoes).await;
    assert_eq!(told.missing as usize, gone);
    assert!(!told.members_uncertain && !told.newcomers_uncertain);
    assert!(told.look_for_more());

    // The peer that holds everything can't be reached now.
    alice_for_jan.shutdown().await.unwrap();

    // A peer that misleads: an empty list, a list whose records never
    // come, and Bob's, which ends early. Each is the peer that answered
    // most lately when she looks.
    let (_empty_router, empty) = Liar::spawn(&net, alices, Lie::NoThreads).await;
    let (_withholds_router, withholds) = Liar::spawn(&net, alices, Lie::Withholds).await;
    for peer in [&empty, &withholds, &bobs] {
        let before = peer.asked("thread").len();
        hears_from(&jan, community, peer).await;
        let looked = look(&jan, community, tomatoes).await;
        assert!(
            peer.asked("thread").len() > before,
            "it was asked: {:?} {looked:?}",
            peer.kinds_asked()
        );
        assert_eq!((looked.replies, looked.recovered), (0, 0), "{looked:?}");
        assert_eq!(looked.reading.missing as usize, gone, "{looked:?}");
        assert!(looked.reading.look_for_more());
        assert_eq!(holds(&jan, community, tomatoes, &said).await, kept);
    }
    assert!(
        !withholds.fetched().is_empty(),
        "it was asked for what it named"
    );

    // She gives the community room again, and a peer that holds all 48
    // answers: every reply her node let go is back.
    let (_second_router, second) = Liar::spawn(&net, alices, Lie::Watches).await;
    hears_from(&jan, community, &second).await;
    assert_eq!(holds(&jan, community, tomatoes, &said).await, kept);
    jan.set_community_quota(10 << 30).await.unwrap();
    let looked = look(&jan, community, tomatoes).await;
    assert_eq!(looked.recovered as usize, gone, "{looked:?}");
    assert_eq!(looked.replies as usize, gone, "{looked:?}");
    assert_eq!(looked.reading.missing, 0);
    assert_eq!(holds(&jan, community, tomatoes, &said).await, all);

    // What the owner is shown: counts of replies, and nothing of the
    // nodes that were asked.
    let peers = [
        first.id(),
        second.id(),
        empty.id(),
        withholds.id(),
        bobs.id(),
    ];
    for req in [
        ClientRequest::CommunityThread {
            community,
            post: tomatoes,
        },
        ClientRequest::CommunityThreadOpen {
            community,
            post: tomatoes,
        },
    ] {
        let answer = jan.handle(req).await;
        assert!(
            matches!(
                answer,
                ClientResponse::CommunityThread { .. }
                    | ClientResponse::CommunityThreadOpened { .. }
            ),
            "{answer:?}"
        );
        let shown = serde_json::to_value(&answer).unwrap();
        let reading = shown
            .get("reading")
            .and_then(|r| r.as_object())
            .unwrap_or_else(|| panic!("{shown}"));
        for (name, value) in reading {
            assert!(
                value.is_number() || value.is_boolean(),
                "{name} is neither a count, a date nor a yes or no: {value}"
            );
            assert!(!name.contains("peer") && !name.contains("node"), "{name}");
        }
        let text = shown.to_string();
        for peer in peers {
            assert!(!text.contains(&peer.to_string()), "{text}");
        }
    }

    for node in [alice, kim, jimmy, bob, jo, jan] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
