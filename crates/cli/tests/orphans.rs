//! If the broker dies, the guest child dies too, and no process is
//! orphaned (D66). Its own test binary: it makes the whole process a child
//! subreaper, which would hand other tests' orphans to it as well.

mod common;

use std::process::Stdio;
use std::time::{Duration, Instant};

use common::{guest_pid, min_with_code, minwine, scratch_exe};
use sys::ring::process::{Child, ChildStatus, set_child_subreaper};

#[test]
fn killing_the_broker_kills_the_guest() {
    set_child_subreaper().unwrap();
    // The guest is blocked in the broker, reading stdin, which stays open.
    let exe = scratch_exe("orphan.exe", &min_with_code(&common::READ_STDIN));
    let mut broker = minwine("--gateway=ring").arg(&exe).stdin(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let guest = guest_pid(broker.id());
    // Let it reach the read.
    std::thread::sleep(Duration::from_millis(200));
    broker.kill().unwrap();
    broker.wait().unwrap();
    // The guest is our child now; PR_SET_PDEATHSIG has killed it.
    let child = Child::open(guest).expect("the orphaned guest was handed to us");
    let start = Instant::now();
    let status = child.wait_exit(Some(Duration::from_secs(5))).unwrap();
    assert_eq!(status, Some(ChildStatus::Signaled(9)), "the guest died of SIGKILL");
    assert!(start.elapsed() < Duration::from_secs(5), "promptly");
    assert_eq!(child.reap().unwrap(), ChildStatus::Signaled(9));
    drop(broker.stdin.take());
}
