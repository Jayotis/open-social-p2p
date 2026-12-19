//! ADR 0052's test: a round with nothing new costs a node's database the
//! same whether its community's history is short or four times as long.
//!
//! The same 20 members, each vouched for by 3 others every 20 days, with
//! a post and its file each day from a founding member: once over 60 days
//! and once over 240. In each, a keeper takes the history in and a second
//! node catches up from it; then both run rounds with nothing new, and
//! every statement on either database is counted in steps of SQLite's
//! engine (`osp_sim::standing::scale`). A statement that costs more in the
//! longer history reads history to do nothing, and the test names it.
//!
//! It moves the test clock, so it's a test file of its own.

use std::collections::BTreeMap;

use osp_node::StatementCost;
use osp_sim::standing::scale::{self, History, Idle};

/// The rounds counted in each history.
const ROUNDS: u64 = 10;

/// Statements known to cost more as the history grows, each by the start
/// of its text with why it's allowed to for now. The test fails on any
/// other, and on any of these that no longer grows, so the list can only
/// get shorter. ADR 0052 lists what is still to do.
const STILL_GROWING: &[(&str, &str)] = &[];

fn history(days: i64) -> History {
    History {
        members: 20,
        founding: 6,
        days,
        issuers: 3,
        seed: 52,
    }
}

/// A statement's steps a round in the short history and the long one, if
/// it costs more in the long one than a lookup's few steps could explain.
fn grew(short: Option<&StatementCost>, long: &StatementCost) -> Option<(u64, u64)> {
    let before = short.map_or(0, |c| c.steps) / ROUNDS;
    let after = long.steps / ROUNDS;
    // A tenth more, and 40 steps a round: a statement that looks one more
    // row up, or runs once more in ten rounds, isn't reading history.
    (after > before + before / 10 + 40).then_some((before, after))
}

fn growing(short: &Idle, long: &Idle) -> BTreeMap<String, (u64, u64)> {
    let mut found = BTreeMap::new();
    for (node, a, b) in [
        ("keeper", &short.keeper, &long.keeper),
        ("other", &short.other, &long.other),
    ] {
        for (sql, cost) in b {
            // What debug builds run to check the kept totals and the
            // sweeps against a whole read isn't the round's own work.
            if sql.starts_with(scale::CHECK) {
                continue;
            }
            if let Some(steps) = grew(a.get(sql), cost) {
                found.insert(format!("{node}: {sql}"), steps);
            }
        }
    }
    found
}

#[tokio::test(flavor = "multi_thread")]
async fn a_round_with_nothing_new_costs_the_same_in_a_history_four_times_as_long() {
    // `OSP_SCALE_DIR` names an empty directory to keep the nodes' homes in,
    // to look at their databases afterwards.
    let temp = tempfile::tempdir().unwrap();
    let dir = std::env::var_os("OSP_SCALE_DIR")
        .map_or_else(|| temp.path().to_owned(), std::path::PathBuf::from);
    let short = scale::idle_rounds(&dir.join("short"), &history(60), ROUNDS)
        .await
        .unwrap();
    let long = scale::idle_rounds(&dir.join("long"), &history(240), ROUNDS)
        .await
        .unwrap();
    // The long history is one: four times the posts, and over twice the
    // records still standing (a voucher stands until it runs out).
    assert!(
        long.records >= 2 * short.records && long.posts >= 4 * short.posts,
        "{} records and {} posts against {} and {}",
        long.records,
        long.posts,
        short.records,
        short.posts
    );
    println!(
        "short: {} records, {} posts, {} at the other; steps a round: keeper {}, other {}",
        short.records,
        short.posts,
        short.caught_up,
        short.steps_a_round(&short.keeper),
        short.steps_a_round(&short.other)
    );
    println!(
        "long: {} records, {} posts, {} at the other; steps a round: keeper {}, other {}",
        long.records,
        long.posts,
        long.caught_up,
        long.steps_a_round(&long.keeper),
        long.steps_a_round(&long.other)
    );

    let growing = growing(&short, &long);
    let allowed = |sql: &str| {
        STILL_GROWING.iter().any(|(start, _)| {
            sql.split_once(": ")
                .is_some_and(|(_, text)| text.starts_with(start))
        })
    };
    let new: Vec<String> = growing
        .iter()
        .filter(|(sql, _)| !allowed(sql))
        .map(|(sql, (before, after))| format!("{before} -> {after} steps a round: {sql}"))
        .collect();
    assert!(
        new.is_empty(),
        "these statements cost more in the longer history, with nothing new to do \
         (ADR 0052):\n{}",
        new.join("\n")
    );
    // An entry that no longer grows comes off the list.
    for (start, why) in STILL_GROWING {
        assert!(
            growing.keys().any(|sql| sql
                .split_once(": ")
                .is_some_and(|(_, text)| text.starts_with(start))),
            "no longer grows, so take it off the list ({why}): {start}"
        );
    }

    // No statement of an idle round is planned again as it runs: a plan
    // comes from the statement's text, never from the values bound to it.
    let replanned: Vec<String> = [&short.keeper, &short.other, &long.keeper, &long.other]
        .into_iter()
        .flatten()
        .filter(|(sql, cost)| !sql.starts_with(scale::CHECK) && cost.replanned > 0)
        .map(|(sql, cost)| format!("{} times in {} runs: {sql}", cost.replanned, cost.runs))
        .collect();
    assert!(
        replanned.is_empty(),
        "these statements were planned again while they ran (ADR 0052):\n{}",
        replanned.join("\n")
    );

    // And in all: the whole round's steps, at either node, within a tenth.
    for (node, a, b) in [
        ("keeper", &short.keeper, &long.keeper),
        ("other", &short.other, &long.other),
    ] {
        let (before, after) = (short.steps_a_round(a), long.steps_a_round(b));
        if STILL_GROWING.is_empty() {
            assert!(
                after <= before + before / 10 + 400,
                "{node}: {before} steps a round in the short history, {after} in the long one"
            );
        }
    }
}
