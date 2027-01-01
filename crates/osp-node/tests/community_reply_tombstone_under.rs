//! A reply taken back stays taken back when a newer reply under it is
//! listed on the same page as its delete (ADR 0049, 6.0g and 6.2; change
//! 10), on the simulated network with real nodes.
//!
//! Kim answers Alice's post. Two hours later she takes the reply back.
//! Bob's node hears, and Alice's doesn't: it still holds the text. Alice
//! answers Kim's reply, and Bob's node takes her answer too.
//!
//! Jo's node subscribes after that and lists discussion from a moment
//! between Kim's reply and her delete. So one page of Bob's list names
//! Kim's delete, and Alice's answer under the reply it deletes. Jo's
//! node holds neither the reply nor anything under it yet.
//!
//! - Jo's node fetches Alice's answer, which waits for Kim's reply above
//!   it. It fetches Kim's signed delete alone and keeps a tombstone from
//!   it, though a record now waits for the reply it deletes.
//! - Then the connection to Bob's node is lost, before Jo's node has read
//!   the path above Alice's answer. Bob's node would have sent Kim's
//!   reply with her delete beside it.
//! - Jo's node reads the path from Alice's node instead, which hasn't
//!   heard, and gets Kim's reply with its text. It keeps the record, so
//!   Alice's answer has its place, and never the text.
//! - When Alice's node has heard, its list brings Kim's delete to Jo's
//!   node, which holds it with the reply from then on, and the tombstone
//!   goes.
//!
//! Lee's node is the control: the same list from Bob's node, with
//! nothing lost. It reads the path from Bob's node in the same pull, and
//! Kim's reply comes with her delete beside it. It ends with the same
//! thread and no tombstone: the delete is held with the reply.
//!
//! Alice says something of her own under the post first. Jo's node
//! fetches the oldest reply of an author it holds nothing from ahead of
//! the rest, with what that reply waits for. With that one not under
//! Kim's reply, her answer comes in the ordinary fetch, as it does from
//! any author the node has heard before.
//!
//! A round pulls from peers drawn at random, so the test names each pull
//! (`hears`). The clock is moved here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{HOUR, Liar, Lie, MINUTE, media, now, pass, rows, start};
use osp_node::simnet::SimNet;
use replies::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_delete_listed_beside_a_reply_under_what_it_deletes_keeps_the_text_out() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(623);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let lee = start(dir.path(), &net, "Lee").await;
    let (community, tomatoes) = open_thread(&alice, &kim, &jimmy).await;

    // Kim's reply reaches Alice's and Bob's nodes.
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

    // Two hours on she takes it back. Bob's node hears. Alice's doesn't,
    // and she answers it. Bob's node takes her two replies.
    pass(HOUR);
    let between = now();
    pass(HOUR);
    let six = reply(&alice, community, tomatoes, None, "Six plants here").await;
    pass(MINUTE);
    unsay(&kim, community, regret).await;
    hears(&bob, community, &[&kim]).await;
    assert_eq!(text_of(&bob, community, tomatoes, regret).await, None);
    let sorry = reply(&alice, community, tomatoes, Some(regret), "Oh no. Slugs?").await;
    assert!(text_of(&alice, community, tomatoes, regret).await.is_some());
    hears(&bob, community, &[&alice]).await;
    assert!(in_thread(&bob, community, tomatoes, sorry).await);
    assert_eq!(text_of(&bob, community, tomatoes, regret).await, None);

    // Jo's node lists discussion from between the two, from Bob's node.
    // The connection is lost when it asks for the path above Alice's
    // answer, which waits for Kim's reply.
    let (_router, lossy) = Liar::spawn(&net, media(&bob).await, Lie::LosesPaths).await;
    jo.set_discussion_horizon(&community, Some(between));
    jo.subscribe_community(&community, Some(lossy.id()))
        .await
        .unwrap();
    let lost = jo.pull_community_from(&community, lossy.id()).await;
    assert!(
        lost.is_err(),
        "the pull should have lost its peer: {lost:?}"
    );
    assert!(lossy.fetched().contains(&sorry));
    assert!(!lossy.fetched().contains(&regret));
    assert!(in_thread(&jo, community, tomatoes, six).await);
    assert!(!in_thread(&jo, community, tomatoes, sorry).await);
    assert_eq!(rows(&jo, "community_pending"), 1);
    let tombstones = rows(&jo, "community_reply_tombstones");

    // Alice's node hasn't heard, and gives Kim's reply with its text as
    // the context of her answer.
    hears(&jo, community, &[&alice]).await;
    let member = |id, under, text: Option<&str>| {
        (id, under, "member".to_string(), text.map(|t| t.to_string()))
    };
    let expected = vec![
        member(regret, None, None),
        member(six, None, Some("Six plants here")),
        member(sorry, Some(regret), Some("Oh no. Slugs?")),
    ];
    assert_eq!(lines(&jo, community, tomatoes).await, expected);
    assert_eq!(tombstones, 1, "kept from Kim's delete in Bob's list");
    assert_eq!(rows(&jo, "community_reply_tombstones"), 1);
    assert_eq!(rows(&jo, "community_pending"), 0);

    // The control: Lee's node lists the same from Bob's node, and nothing
    // is lost. Kim's reply comes from Bob's node with her delete.
    lee.set_discussion_horizon(&community, Some(between));
    lee.subscribe_community(&community, Some(media(&bob).await))
        .await
        .unwrap();
    hears(&lee, community, &[&bob]).await;
    assert_eq!(lines(&lee, community, tomatoes).await, expected);
    assert_eq!(rows(&lee, "community_reply_tombstones"), 0);
    assert_eq!(rows(&lee, "community_pending"), 0);

    // Alice's node hears of the delete, and Jo's has it from hers: held
    // with the reply, and the tombstone has done its work.
    hears(&alice, community, &[&kim]).await;
    assert_eq!(text_of(&alice, community, tomatoes, regret).await, None);
    hears(&jo, community, &[&alice]).await;
    assert_eq!(rows(&jo, "community_reply_tombstones"), 0);
    assert_eq!(lines(&jo, community, tomatoes).await, expected);

    for node in [alice, kim, jimmy, bob, jo, lee] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
