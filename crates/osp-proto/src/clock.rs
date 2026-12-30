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
    sync::atomic::{AtomicI64, Ordering},
    time::Duration,
};

/// How far the clock is from the system clock, in milliseconds: ahead as
/// it's moved forward, or anywhere once set at a run's start (`start_at`).
#[cfg(feature = "test-clock")]
static OFFSET_MS: AtomicI64 = AtomicI64::new(0);

/// Where the clock stands still, in Unix milliseconds, while a test holds
/// it (`hold_at`); 0 while it runs.
#[cfg(feature = "test-clock")]
static HELD_MS: AtomicI64 = AtomicI64::new(0);

/// The current time.
pub fn now() -> SystemTime {
    let now = SystemTime::now();
    #[cfg(feature = "test-clock")]
    let now = {
        let held = HELD_MS.load(Ordering::Relaxed);
        if held > 0 {
            return UNIX_EPOCH + Duration::from_millis(held.unsigned_abs());
        }
        let offset = OFFSET_MS.load(Ordering::Relaxed);
        let by = Duration::from_millis(offset.unsigned_abs());
        if offset >= 0 {
            now + by
        } else {
            now.checked_sub(by).unwrap_or(UNIX_EPOCH)
        }
    };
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
    let ms = i64::try_from(by.as_millis()).unwrap_or(i64::MAX);
    OFFSET_MS.fetch_add(ms, Ordering::Relaxed);
}

/// Holds the clock still at `ms`, in Unix milliseconds, for every reader
/// in this process, until it's held at a later time or `reset`: for a test
/// at the exact edge of a limit on a record's date, which a running clock
/// goes past. Forward only, as `advance`.
#[cfg(feature = "test-clock")]
pub fn hold_at(ms: i64) {
    HELD_MS.store(ms, Ordering::Relaxed);
}

/// Puts the clock back on the system time, at the end of a test file's run.
#[cfg(feature = "test-clock")]
pub fn reset() {
    HELD_MS.store(0, Ordering::Relaxed);
    OFFSET_MS.store(0, Ordering::Relaxed);
}

/// Moves the clock forward to the next 12:00 UTC, at most a day: for a
/// test that counts UTC days, so its run doesn't cross a midnight it
/// didn't move to itself. Before any node starts.
#[cfg(feature = "test-clock")]
pub fn to_next_midday() {
    const DAY_MS: i64 = 24 * 60 * 60 * 1000;
    let now = now_ms();
    let midday = now - now.rem_euclid(DAY_MS) + DAY_MS / 2;
    let next = if midday > now {
        midday
    } else {
        midday + DAY_MS
    };
    OFFSET_MS.fetch_add(next - now, Ordering::Relaxed);
}

/// Sets the clock to `ms`, in Unix milliseconds, for every reader in this
/// process: for an `osp-sim` run that starts at a fixed time, so a UTC
/// day's allowances begin at the same hours of the run whenever it's
/// launched. Like `reset`, it may move the clock back, so it's set before
/// any node starts. From then on the clock runs and moves forward as usual.
#[cfg(feature = "test-clock")]
pub fn start_at(ms: i64) {
    let system = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    OFFSET_MS.store(ms - system, Ordering::Relaxed);
}
