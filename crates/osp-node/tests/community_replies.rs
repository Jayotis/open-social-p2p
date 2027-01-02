//! Replies on the simulated network (ADR 0049, 6.2), with real nodes and
//! everything their owners do asked through the requests the app sends.
//!
//! Gardeners has one thread, under Alice's post "Tomatoes are in"
//! (`support/replies.rs`). Kim, a founding member, answers it in words.
//! Jo subscribes that day and is a newcomer: her node tells her that
//! words open once a member's node has vouched for hers, and takes her
//! emoji. She answers Kim's reply with another. The replies, Kim's text
//! and Jo's declaration travel in ordinary pulls, and the thread reads
//! the same on every node: who wrote what under what, and how each stood.
//!
//! Kim takes her reply back. Its text goes from her node at once and from
//! every other node when it hears. The record stays, so Jo's answer keeps
//! its place under it. Jo can't take Kim's reply back.
//!
//! Carrying a member's reply to a node that lacked it is work for the
//! node that served it. Carrying a newcomer's reply, its delete or a
//! declaration is nobody's (6.0i).
//!
//! Jo's node signs ten replies a day for her and no more, one she took
//! back still counted, and no node holds an eleventh. Bob's node, which holds her ten, is told by a
//! lying peer that she wrote Kim's newest reply as well. It passes that
//! reply by in that peer's list without asking for it, and takes it from
//! Alice's node, whose list says who wrote it.
//!
//! A round pulls from peers drawn at random, so the test names each pull
//! (`hears`). The clock is moved here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{Liar, Lie, media, pass, rows, start};
use osp_node::{Node, community::StandingEvent, simnet::SimNet};
use osp_proto::PublicKey;
use replies::*;

/// The authors whose records' carrying `node` noted as work since the
/// test last looked.
fn worked_for(node: &Node) -> Vec<PublicKey> {
    node.take_standing_events()
        .into_iter()
        .filter_map(|l| match l.event {
            StandingEvent::WorkNoted { authors, .. } => Some(authors),
            _ => None,
        })
        .flatten()
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_answered_and_reads_the_same_on_every_node() {
    osp_node::community::set_network_wait(std::time::Duration::from_millis(500));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(621);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let jo = start(dir.path(), &net, "Jo").await;
    let bob = start(dir.path(), &net, "Bob").await;

    // No thread is shown yet on Kim's node: nothing to answer.
    let (community, tomatoes) = {
        let (a, k, j) = (alice.identity(), kim.identity(), jimmy.identity());
        let early = found(&alice, vec![a], vec![a, k, j]).await;
        let unplaced = post(&alice, "Not placed anywhere").await;
        refused(
            &alice,
            say(early, unplaced, None, "Hello?"),
            "doesn't show that post as a thread",
        )
        .await;
        open_thread(&alice, &kim, &jimmy).await
    };

    // Kim answers in words: a recognized member from the founding.
    let lovely = reply(&kim, community, tomatoes, None, "Lovely. How many plants?").await;
    let member = |id, under, text: &str| (id, under, "member".to_string(), Some(text.to_string()));
    let newcomer =
        |id, under, text: &str| (id, under, "newcomer".to_string(), Some(text.to_string()));
    assert_eq!(
        lines(&kim, community, tomatoes).await,
        vec![member(lovely, None, "Lovely. How many plants?")]
    );

    // Jo subscribes through Alice's node. She holds no voucher: emoji.
    let alices = media(&alice).await;
    jo.subscribe_community(&community, Some(alices))
        .await
        .unwrap();
    hears(&alice, community, &[&kim]).await;
    hears(&jo, community, &[&alice]).await;
    assert_eq!(
        lines(&jo, community, tomatoes).await,
        vec![member(lovely, None, "Lovely. How many plants?")]
    );
    refused(
        &jo,
        say(community, tomatoes, None, "Mine are still green"),
        "emoji for now",
    )
    .await;
    // A second apart: a thread reads oldest first.
    pass(1000);
    let seedling = reply(&jo, community, tomatoes, None, "🌱").await;
    pass(1000);
    let clap = reply(&jo, community, tomatoes, Some(lovely), "👏").await;
    // An answer names a reply of the same thread that the node holds.
    refused(
        &jo,
        say(community, tomatoes, Some(tomatoes), "👏"),
        "doesn't hold the reply you're answering",
    )
    .await;

    // Pulls carry them round: Alice's node from Jo's, Kim's and Jimmy's
    // from Alice's. Jo's declaration comes with her first reply.
    hears(&alice, community, &[&jo]).await;
    hears(&kim, community, &[&alice]).await;
    // Jimmy's node lacked all three, and both declarations. Jo's replies
    // and the declarations are nobody's work: no member's standing is
    // behind them. Nor is Kim's reply this once: it had to wait for her
    // declaration, and a record let in from waiting is nobody's, as
    // before this stage.
    jimmy.take_standing_events();
    hears(&jimmy, community, &[&alice]).await;
    assert_eq!(worked_for(&jimmy), vec![]);
    let whole = vec![
        member(lovely, None, "Lovely. How many plants?"),
        newcomer(seedling, None, "🌱"),
        newcomer(clap, Some(lovely), "👏"),
    ];
    for node in [&alice, &kim, &jimmy, &jo] {
        assert_eq!(lines(node, community, tomatoes).await, whole);
    }

    // Kim takes hers back. Jo can't.
    refused(
        &jo,
        osp_proto::rpc::ClientRequest::CommunityReplyDelete {
            community,
            reply: lovely,
        },
        "only its author",
    )
    .await;
    unsay(&kim, community, lovely).await;
    assert_eq!(text_of(&kim, community, tomatoes, lovely).await, None);
    hears(&alice, community, &[&kim]).await;
    hears(&jimmy, community, &[&alice]).await;
    hears(&jo, community, &[&alice]).await;
    let after = vec![
        (lovely, None, "member".to_string(), None),
        newcomer(seedling, None, "🌱"),
        newcomer(clap, Some(lovely), "👏"),
    ];
    for node in [&alice, &kim, &jimmy, &jo] {
        assert_eq!(lines(node, community, tomatoes).await, after);
    }

    // Ten a day from Jo, and her node signs no eleventh.
    // (Two emoji: one alone would be the same reaction each time.)
    for _ in 0..8 {
        reply(&jo, community, tomatoes, None, "🍅🍅").await;
    }
    refused(&jo, say(community, tomatoes, None, "🍅🍅"), "ten a day").await;
    assert_eq!(lines(&jo, community, tomatoes).await.len(), 11);
    // Taking one back gives her no place back: it took one of the day's.
    // Carrying her delete is nobody's work either.
    unsay(&jo, community, seedling).await;
    refused(&jo, say(community, tomatoes, None, "🍅🍅"), "ten a day").await;
    alice.take_standing_events();
    hears(&alice, community, &[&jo]).await;
    assert_eq!(text_of(&alice, community, tomatoes, seedling).await, None);
    let credited = worked_for(&alice);
    assert!(!credited.contains(&jo.identity()), "{credited:?}");

    // Bob subscribes through Alice's node and holds Jo's ten.
    hears(&alice, community, &[&jo]).await;
    bob.subscribe_community(&community, Some(alices))
        .await
        .unwrap();
    hears(&bob, community, &[&alice, &alice]).await;
    assert_eq!(lines(&bob, community, tomatoes).await.len(), 11);

    // Kim answers again. Mallory's node stands in front of hers and says
    // Jo wrote every reply. To Bob's node that's an eleventh of Jo's
    // day: passed by in Mallory's list, and never asked for.
    let six = reply(&kim, community, tomatoes, None, "Six of mine made it").await;
    let (_router, mallory) = Liar::spawn(&net, media(&kim).await, Lie::Author(jo.identity())).await;
    let listed = bob
        .pull_community_from(&community, mallory.id())
        .await
        .unwrap();
    assert!(
        listed.passed_by >= 1 && listed.false_hints == 0,
        "{listed:?}"
    );
    assert!(!mallory.fetched().contains(&six));
    assert!(!in_thread(&bob, community, tomatoes, six).await);
    // Alice's node hears of it, and its list says who wrote it.
    hears(&alice, community, &[&kim]).await;
    hears(&bob, community, &[&alice]).await;
    assert_eq!(
        text_of(&bob, community, tomatoes, six).await.as_deref(),
        Some("Six of mine made it")
    );
    assert!(!mallory.fetched().contains(&six));
    // Jimmy's node holds Kim's declaration by now. Her new reply is work
    // for the node that serves it. Jo's eight, and her delete, aren't.
    jimmy.take_standing_events();
    hears(&jimmy, community, &[&alice]).await;
    assert!(in_thread(&jimmy, community, tomatoes, six).await);
    let credited = worked_for(&jimmy);
    assert!(credited.contains(&kim.identity()), "{credited:?}");
    assert!(!credited.contains(&jo.identity()), "{credited:?}");
    // Nothing waits anywhere, and no node holds more than it showed.
    for node in [&alice, &kim, &jimmy, &jo, &bob] {
        assert_eq!(rows(node, "community_pending"), 0);
    }

    for node in [alice, kim, jimmy, jo, bob] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
