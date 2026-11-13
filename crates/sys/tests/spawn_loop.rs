//! M9 Task 14 (D278): 1,000 rounds of a child started through the clone3/exec
//! stub, waited for through its pidfd and closed, and of a start whose exec
//! fails. Afterwards this process holds exactly the descriptors it held
//! before and has no child left (no zombie). Its own test binary, so no
//! other test opens descriptors meanwhile.

use std::ffi::OsStr;
use std::os::fd::AsFd;

use sys::process::{ExecPlan, Exit, SpawnError, spawn, wait_exit};

fn descriptors() -> usize {
    std::fs::read_dir("/proc/self/fd").unwrap().count()
}

#[test]
fn a_thousand_spawns_and_failed_execs_leak_no_descriptor_and_leave_no_child() {
    let env = [(OsStr::new("PATH"), OsStr::new("/usr/bin:/bin"))];
    let before = descriptors();
    for i in 0..1000u32 {
        let (ours, theirs) = sys::fd::socketpair().unwrap();
        let (r, w) = sys::process::status_pipe().unwrap();
        let code = format!("exit {}", i % 256);
        let argv = [OsStr::new("sh"), OsStr::new("-c"), OsStr::new(&code)];
        let plan = ExecPlan::new(OsStr::new("/bin/sh"), &argv, env, theirs.as_fd(), w.as_fd()).unwrap();
        let s = spawn(&plan).unwrap();
        drop((plan, theirs, w));
        assert_eq!(wait_exit(s.pidfd.as_fd(), false, false).unwrap(), Some(Exit::Code((i % 256) as i32)));
        let plan =
            ExecPlan::new(OsStr::new("/nonexistent/minwine-child"), &argv, env, ours.as_fd(), r.as_fd()).unwrap();
        assert!(matches!(spawn(&plan), Err(SpawnError::Exec(2))), "round {i}");
        drop((plan, ours, r, s));
    }
    assert_eq!(descriptors(), before, "a descriptor leaked");
    // No child of this process is left, not even a zombie.
    let err = rustix::process::waitpid(None, rustix::process::WaitOptions::NOHANG).unwrap_err();
    assert_eq!(err, rustix::io::Errno::CHILD);
}
