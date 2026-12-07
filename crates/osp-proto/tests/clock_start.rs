//! A run's clock set to a fixed start (P12 4.6, run D). In a file of its
//! own, so setting the clock doesn't move it under other tests.

use std::time::Duration;

use osp_proto::clock;

#[test]
fn a_run_can_start_at_a_fixed_time_in_the_past() {
    // A run that started 2026-12-07T13:47:48.382Z, as run C did.
    let start = osp_proto::parse_rfc3339_ms("2026-12-07T13:47:48.382Z").unwrap();
    clock::start_at(start);
    let at = clock::now_ms();
    clock::advance(Duration::from_secs(3600));
    let hour_later = clock::now_ms();
    let text = osp_proto::now_rfc3339();
    clock::reset();

    assert!((0..60_000).contains(&(at - start)), "{at} from {start}");
    assert!((3_600_000..3_660_000).contains(&(hour_later - start)));
    assert!(text.starts_with("2026-12-07T14:47"), "{text}");
    assert!(
        clock::now_ms() > start + 3_600_000,
        "reset goes back to system time"
    );
}
