//! A day's replies when their author's standing changes during it (ADR
//! 0049, 6.0e as decided on 2026-12-29), on the simulated network with
//! real nodes and everything the owners do asked through the requests the
//! app sends.
//!
//! A node holds a hundred replies a day from one identity in a community,
//! and of them ten that don't stand on a recognized member's basis. Each
//! reply is counted by what it stands on itself, so neither count starts
//! over when its author becomes a member, and a member who lapses doesn't
//! lose the day she began.
//!
//! Gardeners has one thread, under Alice's post "Tomatoes are in"
//! (`support/replies.rs`). Jo subscribes: a newcomer.
//!
//! - **Ten before she's a member.** Jo sends three emoji. Alice's node
//!   vouches for hers, and she writes seven replies in words. Her node
//!   signs no eleventh, in words or emoji.
//! - **A member the same day.** Kim's node vouches for hers too. Her node
//!   goes on signing: five more, each a member's. Kim answers one of the
//!   seven. Bob subscribes afterwards, and his node and Kim's hold the
//!   same sixteen replies as Jo's, each standing as it did.
//! - **Lapsed during a day.** Thirty days on, an hour before the vouchers
//!   run out, Jo writes twelve replies as a member. They run out. Her
//!   words are refused, emoji for now, and her node signs ten emoji and
//!   no eleventh: the twelve she wrote as a member that morning take none
//!   of the ten places. Kim's node and Bob's hold the same twenty-two.
//!
//! A round pulls from peers drawn at random, so the test names each pull
//! (`hears`). The clock is moved here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{DAY, HOUR, MINUTE, media, pass, start};
use osp_node::{Node, simnet::SimNet};
use osp_proto::{CommunityId, ObjectId, standing::IssuerBasis};
use replies::*;

/// How `node` shows each of `replies` in the thread under `post`: none
/// for one it doesn't hold.
async fn shown(
    node: &Node,
    community: CommunityId,
    post: ObjectId,
    replies: &[ObjectId],
) -> Vec<Option<Line>> {
    let lines = lines(node, community, post).await;
    replies
        .iter()
        .map(|id| lines.iter().find(|line| line.0 == *id).cloned())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_days_two_counts_hold_when_its_author_becomes_a_member_and_when_she_lapses() {
    // It counts UTC days: run from a midday, so no midnight comes between
    // the replies of one day.
    osp_proto::clock::to_next_midday();
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(1229);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;
    jo.subscribe_community(&community, Some(media(&alice).await))
        .await
        .unwrap();
    hears(&jo, community, &[&alice, &alice]).await;

    // Ten before she's a member: three in emoji (two in each, as one alone
    // would be the same reaction each time), then Alice's node vouches
    // for hers, and seven in words.
    let mut first_day = Vec::new();
    for _ in 0..3 {
        first_day.push(reply(&jo, community, tomatoes, None, "🌱🌱").await);
    }
    // A voucher waits on its signer's node for its subject's declaration,
    // which comes with her first reply: Alice's node hears Jo's first, and
    // walks the voucher in its round before Jo's node asks for it.
    hears(&alice, community, &[&jo]).await;
    pass(1000);
    let vouched_at = discussion::now();
    alice
        .sign_voucher_anyway(&community, jo.identity(), None, IssuerBasis::Founding)
        .unwrap();
    pulls(&[&alice]).await;
    hears(&jo, community, &[&alice]).await;
    pulls(&[&jo]).await;
    pass(1000);
    for n in 1..=7 {
        let text = format!("Row {n} is up");
        first_day.push(reply(&jo, community, tomatoes, None, &text).await);
    }
    refused(&jo, say(community, tomatoes, None, "Row 8"), "ten a day").await;
    refused(&jo, say(community, tomatoes, None, "🌱🌱"), "ten a day").await;

    // A member the same day: Kim's node vouches for hers too, and her
    // node goes on signing. Neither count started over: these are a
    // member's, and the ten before them stay ten.
    hears(&kim, community, &[&jo]).await;
    pass(1000);
    kim.sign_voucher_anyway(&community, jo.identity(), None, IssuerBasis::Founding)
        .unwrap();
    pulls(&[&kim]).await;
    hears(&jo, community, &[&kim]).await;
    pulls(&[&jo]).await;
    pass(1000);
    for n in 1..=5 {
        let text = format!("Bed {n} is dug");
        first_day.push(reply(&jo, community, tomatoes, None, &text).await);
    }
    let hers = lines(&jo, community, tomatoes).await;
    let stood: Vec<&str> = hers.iter().map(|line| line.2.as_str()).collect();
    assert_eq!(
        stood,
        [vec!["newcomer"; 3], vec!["vouched"; 7], vec!["member"; 5]].concat()
    );

    // Kim's node takes the fifteen and Kim answers one of the seven.
    // Bob subscribes afterwards, through Kim's node. Each node's round
    // finds the vouchers good, and each shows the same sixteen.
    hears(&kim, community, &[&jo, &alice]).await;
    pulls(&[&kim]).await;
    hears(&kim, community, &[&jo]).await;
    first_day.push(reply(&kim, community, tomatoes, Some(first_day[5]), "Mine too").await);
    hears(&jo, community, &[&kim]).await;
    bob.subscribe_community(&community, Some(media(&kim).await))
        .await
        .unwrap();
    for _ in 0..2 {
        hears(&bob, community, &[&kim, &kim]).await;
        pulls(&[&bob]).await;
    }
    let whole = shown(&jo, community, tomatoes, &first_day).await;
    assert!(whole.iter().all(Option::is_some), "{whole:?}");
    for node in [&kim, &bob] {
        assert_eq!(shown(node, community, tomatoes, &first_day).await, whole);
    }

    // Thirty days on, an hour before Alice's voucher runs out: twelve as
    // a member.
    pass(vouched_at + 30 * DAY - HOUR - discussion::now());
    let mut last_day = Vec::new();
    for n in 1..=12 {
        let text = format!("Jar {n} is full");
        last_day.push(reply(&jo, community, tomatoes, None, &text).await);
    }
    // Both vouchers run out. She's a newcomer again that day: emoji, and
    // ten of them, whatever she wrote as a member that morning.
    pass(HOUR + 10 * MINUTE);
    refused(
        &jo,
        say(community, tomatoes, None, "Jar 13 is full"),
        "emoji for now",
    )
    .await;
    for _ in 0..10 {
        last_day.push(reply(&jo, community, tomatoes, None, "🍅🍅").await);
    }
    refused(&jo, say(community, tomatoes, None, "🍅🍅"), "ten a day").await;

    // Kim's node and Bob's hold the same twenty-two, each standing as it
    // did when it was signed.
    hears(&kim, community, &[&jo]).await;
    pulls(&[&kim]).await;
    hears(&bob, community, &[&kim]).await;
    pulls(&[&bob]).await;
    let whole = shown(&jo, community, tomatoes, &last_day).await;
    let stood: Vec<&str> = whole
        .iter()
        .map(|line| line.as_ref().expect("her own node holds it").2.as_str())
        .collect();
    assert_eq!(stood, [vec!["member"; 12], vec!["newcomer"; 10]].concat());
    for node in [&kim, &bob] {
        assert_eq!(shown(node, community, tomatoes, &last_day).await, whole);
    }

    for node in [alice, kim, jimmy, jo, bob] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
