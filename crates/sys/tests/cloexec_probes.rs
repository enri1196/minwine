//! R10 of the validation matrix: every descriptor a capability probe returns
//! carries FD_CLOEXEC. Each probe's returned descriptors are checked here; the
//! probes close their own temporaries.

use std::os::fd::AsFd;

use rustix::io::FdFlags;
use rustix::time::TimerfdClockId;
use sys::{fd, notify, process, timer};

fn assert_cloexec(what: &str, descriptor: impl AsFd) {
    let flags = rustix::io::fcntl_getfd(descriptor).expect("fcntl(F_GETFD)");
    assert!(flags.contains(FdFlags::CLOEXEC), "{what} must be close-on-exec");
}

#[test]
fn every_probe_descriptor_is_close_on_exec() {
    assert_cloexec("pidfd", process::pidfd_open(std::process::id() as i32).expect("pidfd_open(self)"));
    assert_cloexec("timerfd (monotonic)", timer::create(TimerfdClockId::Monotonic).expect("timerfd"));
    assert_cloexec("timerfd (realtime)", timer::create(TimerfdClockId::Realtime).expect("timerfd"));
    assert_cloexec("eventfd", notify::eventfd().expect("eventfd"));
    assert_cloexec("inotify", notify::inotify().expect("inotify"));
    assert_cloexec("memfd", fd::memfd_sealable().expect("memfd"));
    let (a, b) = fd::socketpair().expect("socketpair");
    assert_cloexec("socketpair end a", &a);
    assert_cloexec("socketpair end b", &b);
}
