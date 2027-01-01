//! A reply taken back stays taken back on a node that never held it, and
//! what a peer's list says of a delete hides nothing (ADR 0049, 6.0g and
//! 6.2; change 10), on the simulated network with real nodes.
//!
//! Kim answers Alice's post twice. An hour later she takes the second
//! reply back. Bob's node hears, and Alice's doesn't: it still holds the
//! text. Alice answers both of Kim's replies.
//!
//! Jo's node subscribes after that and lists discussion from a moment
//! between Kim's replies and her delete, so the delete is listed to it
//! and the replies aren't. Its first peer is Mallory's, in front of
//! Bob's node, which says the delete is of Kim's first reply and gives
//! no author or date for it.
//!
//! - Jo's node fetches the delete that entry lists, by itself, and it
//!   isn't of the reply the entry named: bad data from Mallory's node,
//!   and nothing is kept. An unsigned entry never keeps a record out.
//! - From Bob's node the delete is listed as it is. Jo's node doesn't
//!   hold the reply, so it fetches the signed delete alone, checks Kim's
//!   signature, and keeps a tombstone: the reply's ID under her identity.
//!   It fetches no reply for that.
//! - From Alice's node come her two answers, and above them Kim's two
//!   replies with the texts Alice's node still holds. The first is shown
//!   with its text, whatever Mallory's list said. The second is under the
//!   tombstone: Jo's node keeps the record, so Alice's answer has its
//!   place, and never the text.
//! - When Alice's node has heard, its list brings Kim's delete to Jo's
//!   node, which holds it with the reply from then on, and the tombstone
//!   goes.
//!
//! A round pulls from peers drawn at random, so the test names each pull
//! (`hears`). The clock is moved here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{HOUR, Liar, Lie, media, now, pass, rows, start};
use osp_node::simnet::SimNet;
use replies::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_taken_back_is_never_shown_and_a_lists_word_hides_nothing() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(622);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;

    // Kim's two replies reach Alice's and Bob's nodes.
    let lovely = reply(&kim, community, tomatoes, None, "Lovely. How many plants?").await;
    let regret = reply(&kim, community, tomatoes, None, "Mine all died, honestly").await;
    bob.subscribe_community(&community, Some(media(&kim).await))
        .await
        .unwrap();
    hears(&alice, community, &[&kim]).await;
    hears(&bob, community, &[&kim, &kim]).await;
    for node in [&alice, &bob] {
        assert_eq!(
            text_of(node, community, tomatoes, regret).await.as_deref(),
            Some("Mine all died, honestly")
        );
    }

    // An hour on she takes the second back. Bob's node hears. Alice's
    // doesn't, and she answers both.
    pass(HOUR);
    let between = now();
    pass(HOUR);
    unsay(&kim, community, regret).await;
    hears(&bob, community, &[&kim]).await;
    assert_eq!(text_of(&bob, community, tomatoes, regret).await, None);
    let six = reply(&alice, community, tomatoes, Some(lovely), "Six").await;
    let sorry = reply(&alice, community, tomatoes, Some(regret), "Oh no. Slugs?").await;
    assert!(text_of(&alice, community, tomatoes, regret).await.is_some());

    // Jo's node lists discussion from between the two. Mallory's node, in
    // front of Bob's, lists Kim's delete as one of her first reply.
    let (_router, mallory) = Liar::spawn(&net, media(&bob).await, Lie::Deletes(lovely)).await;
    jo.set_discussion_horizon(&community, Some(between));
    jo.subscribe_community(&community, Some(mallory.id()))
        .await
        .unwrap();
    let mut heard = osp_node::community::Pulled::default();
    for _ in 0..2 {
        let pulled = jo
            .pull_community_from(&community, mallory.id())
            .await
            .unwrap();
        heard.false_hints += pulled.false_hints;
        heard.tombstones += pulled.tombstones;
    }
    assert_eq!(
        (heard.false_hints, heard.tombstones),
        (1, 0),
        "the delete Mallory's list named a wrong record for: {heard:?}"
    );
    assert_eq!(rows(&jo, "community_reply_tombstones"), 0);
    assert!(!mallory.fetched().contains(&lovely));
    assert!(lines(&jo, community, tomatoes).await.is_empty());

    // Bob's node lists it as it is: the signed delete alone, and a
    // tombstone from it.
    let listed = hears(&jo, community, &[&bob]).await;
    assert_eq!(listed.tombstones, 1, "{listed:?}");
    assert_eq!(rows(&jo, "community_reply_tombstones"), 1);
    // The node's log, which a build for the simulator keeps, says the
    // delete reached it as a tombstone: of Kim's second reply, from
    // Bob's node. What Mallory's node listed left no such line.
    let entombed: Vec<_> = jo
        .take_standing_events()
        .into_iter()
        .filter_map(|line| match line.event {
            osp_node::community::StandingEvent::Entombed { peer, of, .. } => Some((peer, of)),
            _ => None,
        })
        .collect();
    assert_eq!(entombed, [(media(&bob).await, regret)]);
    assert!(lines(&jo, community, tomatoes).await.is_empty());

    // Alice's node hasn't heard, and gives both replies with their texts
    // as the context of her answers.
    hears(&jo, community, &[&alice]).await;
    let member = |id, under, text: Option<&str>| {
        (id, under, "member".to_string(), text.map(|t| t.to_string()))
    };
    let mut expected = vec![
        member(lovely, None, Some("Lovely. How many plants?")),
        member(regret, None, None),
        member(six, Some(lovely), Some("Six")),
        member(sorry, Some(regret), Some("Oh no. Slugs?")),
    ];
    // Kim's two are of one moment or not: the thread orders by date,
    // then ID.
    let thread = thread(&jo, community, tomatoes).await;
    expected.sort_by_key(|(id, ..)| thread.iter().position(|r| r.reply == *id));
    assert_eq!(lines(&jo, community, tomatoes).await, expected);
    assert_eq!(rows(&jo, "community_reply_tombstones"), 1);

    // Alice's node hears of the delete, and Jo's has it from hers: held
    // with the reply, and the tombstone has done its work.
    hears(&alice, community, &[&kim]).await;
    assert_eq!(text_of(&alice, community, tomatoes, regret).await, None);
    hears(&jo, community, &[&alice]).await;
    assert_eq!(rows(&jo, "community_reply_tombstones"), 0);
    assert_eq!(lines(&jo, community, tomatoes).await, expected);
    assert_eq!(rows(&jo, "community_pending"), 0);

    for node in [alice, kim, jimmy, bob, jo] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
