//! Test-only adjustable clock for the serve-deadline boundaries.
//!
//! Enabled by the `test-clock` feature. With no offset applied, [`now`] is
//! exactly `std::time::Instant::now`, so production behavior is unchanged;
//! tests advance the offset inside an admission stub to move the absolute
//! deadline deterministically without sleeping.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

static OFFSET_NANOS: AtomicI64 = AtomicI64::new(0);

/// Current time plus the test offset (zero by default).
pub fn now() -> Instant {
    let base = Instant::now();
    let offset = OFFSET_NANOS.load(Ordering::SeqCst);
    if offset == 0 {
        base
    } else if offset > 0 {
        base + Duration::from_nanos(offset as u64)
    } else {
        base - Duration::from_nanos(offset.unsigned_abs())
    }
}

/// Advance the test clock (monotonic within one test process).
pub fn advance(duration: Duration) {
    let nanos = duration.as_nanos().min(i64::MAX as u128) as i64;
    OFFSET_NANOS.fetch_add(nanos, Ordering::SeqCst);
}

/// Restore the real clock.
pub fn reset() {
    OFFSET_NANOS.store(0, Ordering::SeqCst);
}
