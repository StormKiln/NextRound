//! Elapsed-time source for the running workout.
use std::time::Duration;

/// Time since an arbitrary fixed point. On iOS it keeps counting while the device sleeps, which
/// `Instant` does not, and unlike the wall clock it ignores changes to the date and time.
#[cfg(target_os = "ios")]
pub fn now() -> Duration {
    extern "C" {
        fn nr_clock_nanoseconds() -> u64;
    }
    Duration::from_nanos(unsafe { nr_clock_nanoseconds() })
}
#[cfg(not(target_os = "ios"))]
pub fn now() -> Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}
