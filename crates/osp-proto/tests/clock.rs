//! The clock tests can move (ADR 0045, part 2.1). In a file of its own, so
//! moving the clock doesn't move it under other tests.

use std::time::{Duration, UNIX_EPOCH};

use osp_proto::clock;

#[test]
fn readers_agree_and_advance_moves_them_all() {
    let before_ms = clock::now_ms();
    let before_secs = clock::now_secs();
    let day = Duration::from_secs(24 * 60 * 60);
    clock::advance(day);
    let ms = clock::now_ms();
    let secs = clock::now_secs();
    let text = osp_proto::parse_rfc3339_ms(&osp_proto::now_rfc3339()).unwrap();
    let at = clock::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64;
    clock::reset();

    let day_ms = day.as_millis() as i64;
    assert!(ms - before_ms >= day_ms && ms - before_ms < day_ms + 60_000);
    assert!(secs - before_secs >= day.as_secs());
    assert!((text - ms).abs() < 60_000);
    assert!((at - ms).abs() < 60_000);
    assert!(
        clock::now_ms() < before_ms + 60_000,
        "reset goes back to system time"
    );
}
