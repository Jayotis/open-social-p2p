//! A round counts the pulls it made, and apart from those that failed the
//! ones that stopped on a wait that ran out (`Pulled::pulls`, `failed`,
//! `timed_out`). Stage 6.5's check that the simulator's machine kept up
//! reads them: more than 2% of a day's pulls timing out
//! (`docs/testing/p12-threads.md`, "The check that the machine kept up").
//!
//! Bob's node carries Kim's Gardeners and has one peer there, a stand-in
//! the test runs (`support/stand_in.rs`). It answers; then it ends every
//! connection at once, as a node that refuses does; then it takes a list's
//! request and never answers it; then it's off the network. Each is one
//! pull. The second fails and no wait ran out. The third and the fourth
//! fail on a wait: a request's, and the connection's.
//! A pull that timed out names its peer (`Pulled::timed_out_of`), so a
//! harness that switched that node off can count the pull apart.
//!
//! This file moves the test clock, so it holds one test.

#[path = "support/stand_in.rs"]
mod stand_in;

use std::time::Duration;

use osp_node::{community::Pulled, simnet::SimNet};
use stand_in::{Kind, NEXT_ROUND, StandIn, found, start};

/// Pulls made, those that failed, and those of them that timed out.
fn counts(pulled: &Pulled) -> (usize, usize, usize) {
    (pulled.pulls, pulled.failed, pulled.timed_out)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_that_timed_out_is_counted_apart_from_one_that_failed() {
    osp_proto::clock::reset();
    osp_proto::clock::to_next_midday();
    // What a wait is cut to here, so the two that run out take seconds.
    osp_node::community::set_network_wait(Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(611);
    let kim = start(dir.path(), &net, "Kim").await;
    let bob = start(dir.path(), &net, "Bob").await;
    let gardeners = found(&kim, "Gardeners", &[bob.identity()]).await;
    let stand_in = StandIn::start(&net, kim.media_addr().await.unwrap().id).await;
    bob.subscribe_community(&gardeners, Some(stand_in.id()))
        .await
        .unwrap();
    // The next round of Bob's node in which his one peer is asked again.
    let round = || async {
        osp_proto::clock::advance(NEXT_ROUND);
        bob.pull_communities().await.expect("the round")
    };

    // Answered: a pull, and nothing failed.
    let pulled = round().await;
    assert_eq!(counts(&pulled), (1, 0, 0), "answered: {pulled:?}");
    assert!(pulled.timed_out_of.is_empty());

    // Refused at once: it failed, and no wait ran out.
    stand_in.gone(true);
    let pulled = round().await;
    assert_eq!(counts(&pulled), (1, 1, 0), "refused: {pulled:?}");
    assert!(pulled.timed_out_of.is_empty(), "a refusal names nobody");
    stand_in.gone(false);

    // A list asked for and never answered: the request's wait ran out.
    let held = stand_in.hold_next(Kind::Ids);
    let pulled = round().await;
    assert_eq!(counts(&pulled), (1, 1, 1), "no answer: {pulled:?}");
    assert_eq!(pulled.timed_out_of, [stand_in.id()]);
    held.release();

    // Off the network: the connection's wait ran out.
    assert!(net.set_online(stand_in.id(), false));
    let pulled = round().await;
    assert_eq!(counts(&pulled), (1, 1, 1), "out of reach: {pulled:?}");
    assert_eq!(pulled.timed_out_of, [stand_in.id()]);
    osp_proto::clock::reset();
}
