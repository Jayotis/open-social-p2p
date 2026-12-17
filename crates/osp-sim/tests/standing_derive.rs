//! `osp-standing derive`, small: a generated community of 40 members, 6 of
//! them founding members, over 70 days, each with 3 issuers who renew every
//! 20 days: 372 vouchers. One node takes them in as their time comes and
//! recognizes all 40 at the end, as the generator's own count has it. A
//! second subscribes then, through the first, and runs its rounds until it
//! recognizes the same 40 from the records it fetched. The times it
//! reports are a CI runner's and say nothing of a member's machine: this
//! checks that the tool does what its report says. It moves the test
//! clock, so it's a test file of its own.

use osp_sim::standing::derive;

#[tokio::test(flavor = "multi_thread")]
async fn a_small_chain_is_kept_up_with_then_derived_from_records_alone() {
    let dir = tempfile::tempdir().unwrap();
    let plan = derive::Plan {
        members: 40,
        founding: 6,
        days: 70,
        issuers: 3,
        seed: 527,
        max_rounds: 200,
    };
    let found = derive::run(dir.path(), &plan).await.unwrap();
    let report = &found.report;
    assert!(
        report.starts_with("# Part 11: deriving 40 members"),
        "{report}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("report.md")).unwrap(),
        *report
    );

    // The chain: the 6 founding members are vouched for on days 3, 23, 43
    // and 63; of the 34 others, whose first vouchers come on days 4 to 37,
    // 6 are vouched for 4 times, 20 of them 3 times and 8 twice. 3 vouchers
    // each time.
    assert_eq!(found.vouchers, (6 * 4 + 6 * 4 + 20 * 3 + 8 * 2) * 3);
    assert_eq!(found.expected, 40, "{report}");

    // The keeper stored every voucher (the run fails otherwise) and
    // recognizes the members the generator counts, each of them.
    assert_eq!(found.differ, 0, "{report}");
    assert_eq!(found.keeper, 40, "{report}");
    assert!(
        report.contains("- That's the generator's own count, member for member."),
        "{report}"
    );

    // The newcomer, from the keeper's records alone.
    let rounds = found
        .rounds
        .unwrap_or_else(|| panic!("the newcomer didn't get there:\n{report}"));
    assert_eq!(found.newcomer, 40, "{report}");
    assert!(
        report.contains(&format!(
            "- It recognized every member the keeper does, with nothing left to walk and caught up, after **{rounds} rounds**"
        )),
        "{report}"
    );
    // One line of the table for each of its rounds, or about 20 of them.
    let lines = report
        .lines()
        .skip_while(|l| !l.starts_with("| After round"))
        .skip(2)
        .filter(|l| l.starts_with("| "))
        .count();
    assert!(
        lines >= rounds.min(10) && lines <= rounds.min(21),
        "{report}"
    );
    // The last line is the round it finished on, with all 40.
    let last = report.lines().last().unwrap();
    assert!(last.starts_with(&format!("| {rounds} | ")), "{report}");
    assert!(last.contains("| 40 |"), "{report}");
}
