//! A test's clock moved to the next UTC midday, so a test that counts UTC
//! days doesn't cross a midnight while it runs. In a file of its own, so
//! moving the clock doesn't move it under other tests.

use osp_proto::clock;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[test]
fn a_test_can_move_to_the_next_midday() {
    // Just before a midnight, as when main's CI crossed one on 2026-12-08.
    let before = osp_proto::parse_rfc3339_ms("2026-12-07T23:59:58.000Z").unwrap();
    clock::start_at(before);
    clock::to_next_midday();
    let after_midnight = clock::now_ms();
    clock::to_next_midday();
    let next_day = clock::now_ms();
    clock::reset();

    let midday = osp_proto::parse_rfc3339_ms("2026-12-08T12:00:00.000Z").unwrap();
    assert!(
        (0..60_000).contains(&(after_midnight - midday)),
        "{after_midnight} from {midday}"
    );
    assert!(
        (0..60_000).contains(&(next_day - (midday + DAY_MS))),
        "a moment past midday goes on to the next day's"
    );
}
