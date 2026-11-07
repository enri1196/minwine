//! Process-handle and clone capability probes (M9 Task 02; used by Task 14).
//!
//! `pidfd_open` comes from `rustix`. The `clone3` probe has no wrapper in
//! `rustix`, so it issues the raw system call through `libc`. It passes a zero
//! size, which the kernel rejects with `EINVAL` before reading anything or
//! creating a process. Launching children is Task 14's work.

use std::io;
use std::os::fd::OwnedFd;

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
}
