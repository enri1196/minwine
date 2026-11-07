//! Process-handle and clone capability probes (M9 Task 02; used by Task 14).
//!
//! `pidfd_open` comes from `rustix`. The `clone3` probe has no wrapper in
//! `rustix`, so it issues the raw system call through `libc`. It passes a zero
//! size, which the kernel rejects with `EINVAL` before reading anything or
//! creating a process. Launching children is Task 14's work.

use std::io;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};

use rustix::process::{Pid, PidfdFlags};

const ENOSYS: i32 = 38;
const EINVAL: i32 = 22;

/// Open a pidfd for `pid`. The descriptor is closed when dropped.
pub fn pidfd_open(pid: i32) -> io::Result<OwnedFd> {
    // rustix panics on a non-positive pid, so refuse it here.
    if pid <= 0 {
        return Err(io::Error::from_raw_os_error(EINVAL));
    }
    let pid = Pid::from_raw(pid).ok_or_else(|| io::Error::from_raw_os_error(EINVAL))?;
    rustix::process::pidfd_open(pid, PidfdFlags::empty()).map_err(io::Error::from)
}

/// `Ok` if the kernel provides `clone3` (any answer but `ENOSYS`), otherwise
/// the `ENOSYS` error. The call uses a zero size and cannot create a process.
pub fn clone3_present() -> io::Result<()> {
    // SAFETY: a zero size makes the kernel return before it reads the
    // (null) argument pointer, so no memory is touched and no task is made.
    let r = unsafe { libc::syscall(libc::SYS_clone3, 0usize, 0usize) };
    let err = io::Error::last_os_error();
    if r < 0 && err.raw_os_error() == Some(ENOSYS) {
        return Err(err);
    }
    Ok(())
}

/// The argument block of `clone3(2)`, as the kernel reads it (`struct clone_args`
/// in `linux/sched.h`). Eleven 64-bit fields, 88 bytes.
#[repr(C)]
#[derive(Default)]
struct CloneArgs {
    flags: u64,
    pidfd: u64,
    child_tid: u64,
    parent_tid: u64,
    exit_signal: u64,
    stack: u64,
    stack_size: u64,
    tls: u64,
    set_tid: u64,
    set_tid_size: u64,
    cgroup: u64,
}

const CLONE_PIDFD: u64 = 0x1000;
const SIGCHLD: u64 = 17;

// The kernel's `struct clone_args` has no padding; a mismatch would make
// `clone3` read the wrong fields.
const _: () = assert!(std::mem::size_of::<CloneArgs>() == 88);

/// Probe a child through `clone3` with `CLONE_PIDFD`: the child exits at once
/// with status 0, and `waitid(P_PIDFD)` on the returned pidfd reports exactly
/// that. This is the R4 check of the validation matrix (Tasks 02 and 14).
///
/// The child runs no Rust code after the system call returns: it calls `_exit`
/// immediately, so no allocator, lock or destructor runs in the copy.
pub fn clone3_pidfd_child() -> io::Result<()> {
    let mut args = CloneArgs { flags: CLONE_PIDFD, exit_signal: SIGCHLD, ..CloneArgs::default() };
    let mut pidfd: i32 = -1;
    args.pidfd = (&mut pidfd as *mut i32) as u64;
    // SAFETY: `args` is a live, correctly sized `clone_args`; `pidfd` is the
    // out-parameter the kernel writes when `CLONE_PIDFD` is set.
    let child = unsafe { libc::syscall(libc::SYS_clone3, &args as *const CloneArgs, std::mem::size_of::<CloneArgs>()) };
    if child < 0 {
        return Err(io::Error::last_os_error());
    }
    if child == 0 {
        // SAFETY: `_exit` is async-signal-safe and does not return. Only the
        // child reaches this line.
        unsafe { libc::_exit(0) };
    }
    if pidfd < 0 {
        return Err(io::Error::other("clone3 with CLONE_PIDFD returned no pidfd"));
    }
    // SAFETY: the kernel just returned `pidfd` as a new descriptor owned by us.
    let fd = unsafe { OwnedFd::from_raw_fd(pidfd) };
    let status =
        rustix::process::waitid(rustix::process::WaitId::PidFd(fd.as_fd()), rustix::process::WaitIdOptions::EXITED)
            .map_err(io::Error::from)?;
    match status.and_then(|s| s.exit_status()) {
        Some(0) => Ok(()),
        other => Err(io::Error::other(format!("waitid(P_PIDFD) reported {other:?}, expected exit status 0"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pidfd_of_this_process_opens_and_closes() {
        let fd = pidfd_open(std::process::id() as i32).expect("pidfd_open(self) on Linux 5.3+");
        drop(fd);
    }

    #[test]
    fn pidfd_of_an_impossible_pid_fails_without_a_descriptor() {
        assert!(pidfd_open(-1).is_err());
    }

    #[test]
    fn clone3_exists_on_this_kernel() {
        clone3_present().expect("clone3 exists on Linux 5.3+");
    }

    #[test]
    fn a_clone3_child_is_waited_for_through_its_pidfd() {
        clone3_pidfd_child().expect("clone3 with CLONE_PIDFD and waitid(P_PIDFD)");
    }
}
