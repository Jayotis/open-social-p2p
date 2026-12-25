//! A peer whose list gives a false date hides nothing from a node with
//! one honest peer (ADR 0049, 6.0f; changes 5 and 6 of "What changes in
//! the code that exists"), on the simulated network with real nodes.
//!
//! What a list says of a record is a hint, never a fact: the author and
//! date in an entry aren't signed there. Jo's node keeps the last 30
//! days of Gardeners. Its first peer dates Kim's remark of today 40 days
//! back. A node dates a record it stores no later than it's signed, so
//! an early date can't be told from an honest one, and Jo's node passes
//! the remark by in that peer's list without asking for it. That's all
//! the lie buys: the same as leaving the remark out of the list, which
//! any peer can do. Nothing is remembered of the remark itself. When
//! Jo's node pulls from Alice's, an honest peer, the remark is listed
//! with its true date, fetched and shown.
//!
//! A remark stands in for stage 6.2's reply (`support/discussion.rs`).
//! A false author, or a date later than the signed one, is found when
//! the record comes (`community_discussion_sync.rs`).
//!
//! This file moves the test clock, so it holds one test.

#[path = "support/discussion.rs"]
mod discussion;

use discussion::*;
use osp_node::simnet::SimNet;
use osp_proto::SecretKey;

#[tokio::test(flavor = "multi_thread")]
async fn a_false_date_hides_nothing_from_a_node_with_one_honest_peer() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(631);
    let alices_node = start(dir.path(), &net, "Alice").await;
    let (alice, kim) = (SecretKey::generate(), SecretKey::generate());
    let gardeners = found(&alices_node, &alice, "Gardeners").await;
    let top = note(&alice, gardeners, "Tomatoes are in", now() - DAY);
    write(&alices_node, &top);
    let said = remark(&kim, gardeners, &top, &top, "Lovely", now());
    write(&alices_node, &said);

    let alices = media(&alices_node).await;
    let (_router, liar) = Liar::spawn(&net, alices, Lie::Earlier(40 * DAY)).await;
    let jo = start(dir.path(), &net, "Jo").await;
    jo.set_discussion_horizon(&gardeners, Some(now() - 30 * DAY));
    jo.subscribe_community(&gardeners, Some(liar.id()))
        .await
        .unwrap();
    // Passed by on the date the list gave, and never asked for.
    let pulled = pull(&jo).await;
    assert_eq!((pulled.passed_by, pulled.false_hints), (1, 0), "{pulled:?}");
    assert!(stored(&jo, &top));
    assert!(!stored(&jo, &said));
    assert!(!liar.fetched().contains(&said.id()));
    // That peer's list is past it: with this peer alone, Jo's node never
    // has the remark.
    let pulled = pull(&jo).await;
    assert_eq!(pulled.passed_by, 0, "{pulled:?}");
    assert!(!stored(&jo, &said));

    // Jo names Alice's node as well. It's tried in a round that follows,
    // and its list offers the remark as if no list had before.
    jo.subscribe_community(&gardeners, Some(alices))
        .await
        .unwrap();
    for _ in 0..3 {
        pull(&jo).await;
        if stored(&jo, &said) {
            break;
        }
        pass(HOUR);
    }
    assert!(stored(&jo, &said) && shown(&jo, &gardeners, &said));
    assert!(!liar.fetched().contains(&said.id()));
    assert_eq!(rows(&jo, "community_passed"), 0);
    assert!(!jo.community_behind(&gardeners).unwrap());
}
