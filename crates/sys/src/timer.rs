//! The host clocks of the waitable timers (M9 Task 08, D253).
//!
//! [`monotonic_ns`] and [`realtime_ns`] are the clocks the reactor's absolute
//! io_uring timeouts use (D697): `CLOCK_MONOTONIC` for relative due times and
//! periods, `CLOCK_REALTIME` for absolute due times.

use rustix::time::{ClockId, Timespec};

/// `CLOCK_MONOTONIC`, in nanoseconds.
pub fn monotonic_ns() -> u64 {
    ns(rustix::time::clock_gettime(ClockId::Monotonic))
}

/// `CLOCK_REALTIME`, in nanoseconds since 1970 (0 for an earlier time).
pub fn realtime_ns() -> u64 {
    ns(rustix::time::clock_gettime(ClockId::Realtime))
}

fn ns(t: Timespec) -> u64 {
    u64::try_from(t.tv_sec).map_or(0, |s| s.saturating_mul(1_000_000_000).saturating_add(t.tv_nsec as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_readings_move_forward() {
        let (a, r) = (monotonic_ns(), realtime_ns());
        assert!(r > 1_600_000_000_000_000_000, "after 2020");
        assert!(monotonic_ns() >= a);
    }
}
