//! timerfd capability probe (M9 Task 02; the waitable-timer backend of Task 08).
//!
//! Built on `rustix`. A probe creates a timer descriptor and closes it. It arms
//! nothing.

use std::io;
use std::os::fd::OwnedFd;

use rustix::time::{TimerfdClockId, TimerfdFlags};

/// Create a close-on-exec timerfd on `clock`. Dropping the descriptor closes it.
pub fn create(clock: TimerfdClockId) -> io::Result<OwnedFd> {
    rustix::time::timerfd_create(clock, TimerfdFlags::CLOEXEC).map_err(io::Error::from)
}

/// Create and close a timerfd on each clock the waitable-timer backend uses.
pub fn probe_clocks() -> io::Result<()> {
    for clock in [TimerfdClockId::Monotonic, TimerfdClockId::Realtime] {
        drop(create(clock)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_clocks_create_and_close() {
        for clock in [TimerfdClockId::Monotonic, TimerfdClockId::Realtime] {
            drop(create(clock).expect("timerfd_create on Linux 2.6.25+"));
        }
    }
}
