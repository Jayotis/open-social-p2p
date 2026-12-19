//! `osp-standing derive` on a community older than a voucher is kept for
//! its own sake: 12 members, 4 of them founding members, over 150 days,
//! each with 3 issuers who renew every 20 days.
//!
//! A voucher goes 60 days after its date unless a held one names it, so by
//! day 150 the keeper holds the last 60 days' vouchers and, behind them,
//! the older ones their proofs rest on, back to the founding members'. A
//! node that subscribes then is listed them oldest first, and has no use
//! for the old ones when it first sees them: nothing it holds names them
//! yet. Once its walks wait for them it asks for them by ID (ADR 0048,
//! "Issuer basis"), a generation a round, and ends recognizing everyone
//! the keeper does. Before it asked, it held the last 60 days' vouchers
//! for good with none of them proved, and recognized nobody.
//!
//! It moves the test clock, so it's a test file of its own.

use osp_sim::standing::derive;

#[tokio::test(flavor = "multi_thread")]
async fn a_newcomer_to_an_old_community_fetches_the_vouchers_its_walks_wait_for() {
    let dir = tempfile::tempdir().unwrap();
    let plan = derive::Plan {
        members: 12,
        founding: 4,
        days: 150,
        issuers: 3,
        seed: 528,
        max_rounds: 200,
    };
    let found = derive::run(dir.path(), &plan).await.unwrap();
    let report = &found.report;
    assert_eq!(found.expected, 12, "{report}");
    assert_eq!(found.differ, 0, "{report}");
    assert_eq!(found.keeper, 12, "{report}");
    let rounds = found
        .rounds
        .unwrap_or_else(|| panic!("the newcomer didn't get there:\n{report}"));
    assert_eq!(found.newcomer, 12, "{report}");
    // A generation of the chain a round: 150 days is fewer than 10 of them.
    assert!(rounds <= 20, "{rounds} rounds:\n{report}");
}
