//! The wall clock every part of OSP reads (ADR 0045, part 2.1).
//!
//! A release build reads the system clock and nothing else. With the
//! `test-clock` feature (turned on by `osp-node`'s `sim` feature and by its
//! tests) the clock can be moved forward, so expiries of days are tested in
//! seconds. There's one clock per process: every node in a test or an
//! `osp-sim` run sees the same time. A test that moves the clock lives in a
//! test file of its own, so it doesn't move time under other tests.
//!
//! Timers stay on tokio. Code with a deadline compares it with [`now_ms`] on
//! each pass of a periodic check rather than sleeping until it, so a test
//! can move the clock and then run the check.

use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(feature = "test-clock")]
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

/// How far the clock has been moved forward, in milliseconds.
#[cfg(feature = "test-clock")]
static AHEAD_MS: AtomicU64 = AtomicU64::new(0);

/// The current time.
pub fn now() -> SystemTime {
    let now = SystemTime::now();
    #[cfg(feature = "test-clock")]
    let now = now + Duration::from_millis(AHEAD_MS.load(Ordering::Relaxed));
    now
}

/// The current time in Unix milliseconds, 0 if the system clock is before 1970.
pub fn now_ms() -> i64 {
    now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// The current time in Unix seconds, 0 if the system clock is before 1970.
pub fn now_secs() -> u64 {
    now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The current time as an RFC 3339 timestamp, the format used for `published`.
pub fn now_rfc3339() -> String {
    humantime::format_rfc3339_millis(now()).to_string()
}

/// Moves the clock forward by `by`, for every reader in this process.
/// Forward is the only way it moves: nothing in OSP expects time to go back.
#[cfg(feature = "test-clock")]
pub fn advance(by: Duration) {
    let ms = u64::try_from(by.as_millis()).unwrap_or(u64::MAX);
    AHEAD_MS.fetch_add(ms, Ordering::Relaxed);
}

/// Puts the clock back on the system time, at the end of a test file's run.
#[cfg(feature = "test-clock")]
pub fn reset() {
    AHEAD_MS.store(0, Ordering::Relaxed);
}
