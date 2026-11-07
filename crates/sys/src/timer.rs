//! timerfd capability probe (M9 Task 02; the waitable-timer backend of Task 08).
//!
//! Built on `rustix`. A probe creates a timer descriptor on each clock, arms a
//! 1 ms relative timer, waits for it to expire, and reads the expiration count
//! (R5 of the validation matrix). Nothing else is armed, and no privileged wake
//! alarm clock is used.

use std::io;
use std::os::fd::OwnedFd;

use rustix::event::{PollFd, PollFlags};
use rustix::time::{Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec};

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

/// Arm a 1 ms one-shot timer on each clock, wait up to one second for it to
/// expire, and check that one expiration is read back.
pub fn arm_probe() -> io::Result<()> {
    for clock in [TimerfdClockId::Monotonic, TimerfdClockId::Realtime] {
        let fd = create(clock)?;
        let spec = Itimerspec {
            it_interval: Timespec { tv_sec: 0, tv_nsec: 0 },
            it_value: Timespec { tv_sec: 0, tv_nsec: 1_000_000 },
        };
        rustix::time::timerfd_settime(&fd, TimerfdTimerFlags::empty(), &spec).map_err(io::Error::from)?;
        let mut fds = [PollFd::new(&fd, PollFlags::IN)];
        let one_second = Timespec { tv_sec: 1, tv_nsec: 0 };
        let ready = rustix::event::poll(&mut fds, Some(&one_second)).map_err(io::Error::from)?;
        if ready == 0 {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "armed timerfd did not expire within 1 s"));
        }
        let mut buf = [0u8; 8];
        let n = rustix::io::read(&fd, &mut buf).map_err(io::Error::from)?;
        if n != 8 || u64::from_ne_bytes(buf) == 0 {
            return Err(io::Error::other("timerfd read returned no expiration count"));
        }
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

    #[test]
    fn an_armed_timer_expires_and_reads_back_on_both_clocks() {
        arm_probe().expect("timerfd arm, poll and read");
    }
}
