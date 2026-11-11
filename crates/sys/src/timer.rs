//! timerfd capability probe (M9 Task 02) and the waitable-timer backend
//! (M9 Task 08, D253).
//!
//! Built on `rustix`. A probe creates a timer descriptor on each clock, arms a
//! 1 ms relative timer, waits for it to expire, and reads the expiration count
//! (R5 of the validation matrix). Nothing else is armed, and no privileged wake
//! alarm clock is used.
//!
//! [`TimerSet`] is the runtime scheduler's descriptors: one timerfd per clock,
//! armed to an absolute deadline, and an eventfd that wakes the waiter. The
//! clock readings ([`monotonic_ns`], [`realtime_ns`]) are the clocks the two
//! timerfds use.

use std::io;
use std::os::fd::OwnedFd;

use rustix::event::{EventfdFlags, PollFd, PollFlags};
use rustix::time::{ClockId, Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec};

/// Create a close-on-exec timerfd on `clock`. Dropping the descriptor closes it.
pub fn create(clock: TimerfdClockId) -> io::Result<OwnedFd> {
    rustix::time::timerfd_create(clock, TimerfdFlags::CLOEXEC).map_err(io::Error::from)
}

/// A close-on-exec timerfd on the monotonic clock.
pub fn create_monotonic() -> io::Result<OwnedFd> {
    create(TimerfdClockId::Monotonic)
}

/// Arm `fd` (a timerfd) to expire once, `after` from now.
pub fn arm_once(fd: &OwnedFd, after: std::time::Duration) -> io::Result<()> {
    let value = Timespec { tv_sec: after.as_secs() as i64, tv_nsec: i64::from(after.subsec_nanos()) };
    let spec = Itimerspec { it_interval: Timespec { tv_sec: 0, tv_nsec: 0 }, it_value: value };
    rustix::time::timerfd_settime(fd, TimerfdTimerFlags::empty(), &spec).map(drop).map_err(io::Error::from)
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

/// A timerfd clock of a [`TimerSet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    Monotonic,
    Realtime,
}

/// Which descriptors of a [`TimerSet`] were ready when [`TimerSet::wait`]
/// returned. Each was drained.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ready {
    pub monotonic: bool,
    pub realtime: bool,
    pub woken: bool,
}

/// A monotonic and a realtime timerfd and an eventfd, all non-blocking and
/// close-on-exec, polled together. The descriptors close when it drops.
#[derive(Debug)]
pub struct TimerSet {
    monotonic: OwnedFd,
    realtime: OwnedFd,
    wake: OwnedFd,
}

impl TimerSet {
    pub fn new() -> io::Result<TimerSet> {
        let flags = TimerfdFlags::CLOEXEC | TimerfdFlags::NONBLOCK;
        let timerfd = |clock| rustix::time::timerfd_create(clock, flags).map_err(io::Error::from);
        Ok(TimerSet {
            monotonic: timerfd(TimerfdClockId::Monotonic)?,
            realtime: timerfd(TimerfdClockId::Realtime)?,
            wake: rustix::event::eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK).map_err(io::Error::from)?,
        })
    }

    /// Arm `clock`'s timerfd to the absolute time `at` (nanoseconds on that
    /// clock), or disarm it. A time at or before now expires at once
    /// (`TFD_TIMER_ABSTIME`); on the realtime clock a clock step moves it.
    /// Arming discards an expiration not read yet.
    pub fn arm(&self, clock: Clock, at: Option<u64>) -> io::Result<()> {
        let fd = match clock {
            Clock::Monotonic => &self.monotonic,
            Clock::Realtime => &self.realtime,
        };
        let zero = Timespec { tv_sec: 0, tv_nsec: 0 };
        let value = match at {
            None => zero,
            // A zero value would disarm: the earliest time is 1 ns.
            Some(at) => {
                let at = at.max(1);
                Timespec { tv_sec: (at / 1_000_000_000) as i64, tv_nsec: (at % 1_000_000_000) as _ }
            }
        };
        let spec = Itimerspec { it_interval: zero, it_value: value };
        rustix::time::timerfd_settime(fd, TimerfdTimerFlags::ABSTIME, &spec).map(drop).map_err(io::Error::from)
    }

    /// Wake [`TimerSet::wait`], now or at its next call. Any thread.
    pub fn wake(&self) -> io::Result<()> {
        match rustix::io::write(&self.wake, &1u64.to_ne_bytes()) {
            // The counter is full: a wake is pending anyway.
            Ok(_) | Err(rustix::io::Errno::AGAIN) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// Block until a timerfd expires or a wake comes, with no timeout, and
    /// drain what was ready.
    pub fn wait(&self) -> io::Result<Ready> {
        let mut fds = [
            PollFd::new(&self.monotonic, PollFlags::IN),
            PollFd::new(&self.realtime, PollFlags::IN),
            PollFd::new(&self.wake, PollFlags::IN),
        ];
        loop {
            match rustix::event::poll(&mut fds, None) {
                Ok(_) => break,
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(e.into()),
            }
        }
        let ready = [0, 1, 2].map(|i| fds[i].revents().intersects(PollFlags::IN | PollFlags::ERR));
        for (is, fd) in ready.iter().zip([&self.monotonic, &self.realtime, &self.wake]) {
            if *is {
                drain(fd)?;
            }
        }
        Ok(Ready { monotonic: ready[0], realtime: ready[1], woken: ready[2] })
    }
}

/// Read a timerfd's expiration count or an eventfd's counter, if any.
fn drain(fd: &OwnedFd) -> io::Result<()> {
    let mut buf = [0u8; 8];
    match rustix::io::read(fd, &mut buf) {
        // Nothing (re-armed or read meanwhile), or a realtime timerfd whose
        // clock was set (`ECANCELED` is only for TFD_TIMER_CANCEL_ON_SET).
        Ok(_) | Err(rustix::io::Errno::AGAIN) | Err(rustix::io::Errno::CANCELED) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timer_set_expires_on_both_clocks_and_wakes() {
        let set = TimerSet::new().expect("timerfds and an eventfd");
        // Nothing armed, a wake: only the wake is ready.
        set.wake().unwrap();
        assert_eq!(set.wait().unwrap(), Ready { woken: true, ..Ready::default() });
        // A deadline in the past expires at once on each clock.
        set.arm(Clock::Monotonic, Some(monotonic_ns().saturating_sub(1_000_000))).unwrap();
        assert!(set.wait().unwrap().monotonic);
        set.arm(Clock::Monotonic, None).unwrap();
        set.arm(Clock::Realtime, Some(1)).unwrap();
        assert!(set.wait().unwrap().realtime);
        set.arm(Clock::Realtime, None).unwrap();
        // A near deadline: 5 ms ahead.
        set.arm(Clock::Monotonic, Some(monotonic_ns() + 5_000_000)).unwrap();
        let r = set.wait().unwrap();
        assert!(r.monotonic && !r.woken, "{r:?}");
        // Disarmed and drained: a wake is all there is.
        set.arm(Clock::Monotonic, None).unwrap();
        set.wake().unwrap();
        set.wake().unwrap();
        assert_eq!(set.wait().unwrap(), Ready { woken: true, ..Ready::default() }, "two wakes, one drain");
        // A far deadline does not wake the waiter.
        set.arm(Clock::Realtime, Some(realtime_ns() + 3_600_000_000_000)).unwrap();
        set.wake().unwrap();
        assert_eq!(set.wait().unwrap(), Ready { woken: true, ..Ready::default() });
    }

    #[test]
    fn clock_readings_move_forward() {
        let (a, r) = (monotonic_ns(), realtime_ns());
        assert!(r > 1_600_000_000_000_000_000, "after 2020");
        assert!(monotonic_ns() >= a);
    }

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
