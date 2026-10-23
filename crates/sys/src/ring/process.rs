//! The guest child as a process (D63, D65, D66): fork and exec, the pidfd
//! the broker watches, and the child's side of the ring descriptor.
//!
//! The broker forks while it has exactly one thread ([`spawn_guest`]
//! checks), so the child runs nothing but the async-signal-safe calls
//! between `fork` and `execveat`: `PR_SET_PDEATHSIG(SIGKILL)`, the parent
//! check, putting the ring on fd 3, close-on-exec on every other fd. The
//! new image (`minwine __guest`) gets a fixed argv and an empty
//! environment, so no broker memory reaches the guest.

use std::ffi::CStr;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::Ring;

/// The descriptor the ring arrives on in the child.
pub const RING_FD: i32 = 3;

const O_CLOEXEC: i32 = 0o2_000_000;
const O_PATH: i32 = 0o10_000_000;
const F_GETFD: i32 = 1;
const F_SETFD: i32 = 2;
const F_DUPFD_CLOEXEC: i32 = 1030;
const FD_CLOEXEC: i32 = 1;
const PR_SET_PDEATHSIG: i32 = 1;
const PR_SET_CHILD_SUBREAPER: i32 = 36;
const SIGKILL: i32 = 9;
const AT_EMPTY_PATH: i32 = 0x1000;
const CLOSE_RANGE_CLOEXEC: u32 = 4;
const SYS_EXECVEAT: i64 = 322;
const SYS_PIDFD_OPEN: i64 = 434;
const SYS_PIDFD_SEND_SIGNAL: i64 = 424;
const SYS_CLOSE_RANGE: i64 = 436;
const P_PIDFD: i32 = 3;
const WEXITED: i32 = 4;
const WNOHANG: i32 = 1;
const WNOWAIT: i32 = 0x0100_0000;
const CLD_EXITED: i32 = 1;
const POLLIN: i16 = 1;
const ESRCH: i32 = 3;
const EINTR: i32 = 4;

/// Exit statuses of the child between fork and exec (they never reach a
/// guest): the broker was gone already, or the exec failed.
pub const EXIT_ORPHANED: i32 = 125;
pub const EXIT_EXEC_FAILED: i32 = 127;

unsafe extern "C" {
    fn open(path: *const core::ffi::c_char, flags: i32, ...) -> i32;
    fn fork() -> i32;
    fn getpid() -> i32;
    fn getppid() -> i32;
    fn prctl(op: i32, ...) -> i32;
    fn dup2(old: i32, new: i32) -> i32;
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    fn syscall(nr: i64, ...) -> i64;
    fn waitid(idtype: i32, id: u32, info: *mut SigInfo, options: i32) -> i32;
    fn poll(fds: *mut PollFd, n: u64, timeout: i32) -> i32;
    fn _exit(code: i32) -> !;
}

/// `siginfo_t` as `waitid` fills it for `SIGCHLD` (x86-64): `si_code` at
/// 8, `si_pid` at 16, `si_status` at 24; 128 bytes in all.
#[repr(C)]
struct SigInfo {
    signo: i32,
    errno: i32,
    code: i32,
    _pad: i32,
    pid: i32,
    uid: u32,
    status: i32,
    _rest: [u8; 100],
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

/// How the child ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildStatus {
    /// `exit_group(code)`: the low 8 bits.
    Exited(i32),
    /// Killed by this signal.
    Signaled(i32),
}

/// A descriptor of our own executable, opened at startup, so the image the
/// child execs is the one that started (D63).
pub fn open_self_exe() -> io::Result<OwnedFd> {
    // SAFETY: the path is a NUL-terminated literal; open returns a new
    // descriptor or -1.
    let fd = unsafe { open(c"/proc/self/exe".as_ptr(), O_PATH | O_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just returned by the kernel and nothing else owns it.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// The number of threads in this process (`/proc/self/status`).
pub fn thread_count() -> io::Result<usize> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    status
        .lines()
        .find_map(|l| l.strip_prefix("Threads:"))
        .and_then(|n| n.trim().parse().ok())
        .ok_or_else(|| io::Error::other("no thread count in /proc/self/status"))
}

/// Yama's `ptrace_scope`, or `None` without Yama. `process_vm_*` on the
/// child works with 0 or 1 (the broker is its parent), not with 2 or 3
/// (D65).
pub fn ptrace_scope() -> Option<u32> {
    std::fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope").ok()?.trim().parse().ok()
}

/// Fork, and exec `exe` in the child with `argv`, an empty environment and
/// `ring` as fd 3 (D63). Refuses unless this process has exactly one
/// thread. Returns the child with a pidfd.
pub fn spawn_guest(exe: &OwnedFd, ring: &Ring, argv: &[&CStr]) -> io::Result<Child> {
    let threads = thread_count()?;
    if threads != 1 {
        return Err(io::Error::other(format!("the broker must fork with one thread, it has {threads}")));
    }
    // Everything the child needs is built before the fork: it allocates
    // nothing.
    let mut args: Vec<*const core::ffi::c_char> = argv.iter().map(|a| a.as_ptr()).collect();
    args.push(core::ptr::null());
    let env: [*const core::ffi::c_char; 1] = [core::ptr::null()];
    let (exe_fd, ring_fd) = (exe.as_raw_fd(), ring.fd().as_raw_fd());
    // SAFETY: getpid has no preconditions.
    let parent = unsafe { getpid() };
    // SAFETY: the process has one thread (checked), so the child is a
    // consistent copy; it only makes the raw calls in `exec_child`, which
    // never returns.
    let pid = unsafe { fork() };
    if pid < 0 {
        return Err(io::Error::last_os_error());
    }
    if pid == 0 {
        exec_child(parent, exe_fd, ring_fd, &args, &env);
    }
    Child::open(pid as u32).inspect_err(|_| {
        // Without a pidfd the broker cannot supervise it: kill it. It
        // stays a zombie until this process exits.
        // SAFETY: `pid` is our own child, not yet reaped, so the pid
        // cannot have been reused.
        unsafe {
            syscall(62 /* kill */, pid as i64, SIGKILL as i64)
        };
    })
}

/// The child between fork and exec.
fn exec_child(
    parent: i32,
    exe_fd: i32,
    ring_fd: i32,
    args: &[*const core::ffi::c_char],
    env: &[*const core::ffi::c_char],
) -> ! {
    // SAFETY: prctl(PR_SET_PDEATHSIG) only sets this process's parent-death
    // signal.
    unsafe { prctl(PR_SET_PDEATHSIG, SIGKILL as u64) };
    // The broker may have died before the prctl: then nobody would kill
    // us, so leave now.
    // SAFETY: getppid has no preconditions.
    if unsafe { getppid() } != parent {
        // SAFETY: _exit does not return and runs no destructors.
        unsafe { _exit(EXIT_ORPHANED) }
    }
    // The exe's descriptor may itself be fd 3: move it out of the way
    // before the ring takes that number.
    let exe_fd = if exe_fd == RING_FD {
        // SAFETY: F_DUPFD_CLOEXEC only creates a new descriptor (above 3).
        unsafe { fcntl(exe_fd, F_DUPFD_CLOEXEC, RING_FD + 1) }
    } else {
        exe_fd
    };
    let ok = exe_fd >= 0
        && if ring_fd == RING_FD {
            // SAFETY: plain fcntl on our own descriptor: keep it across exec.
            unsafe { fcntl(RING_FD, F_SETFD, 0) == 0 }
        } else {
            // SAFETY: dup2 onto fd 3 closes whatever was there; the new fd 3 is
            // not close-on-exec.
            unsafe { dup2(ring_fd, RING_FD) == RING_FD }
        };
    // Every other descriptor, std streams included, closes on exec.
    // SAFETY: close_range with CLOSE_RANGE_CLOEXEC only sets flags.
    let low = unsafe { syscall(SYS_CLOSE_RANGE, 0u32, (RING_FD - 1) as u32, CLOSE_RANGE_CLOEXEC) } == 0;
    // SAFETY: as above.
    let high = unsafe { syscall(SYS_CLOSE_RANGE, (RING_FD + 1) as u32, u32::MAX, CLOSE_RANGE_CLOEXEC) } == 0;
    if ok && low && high {
        // SAFETY: `args` and `env` are NULL-terminated arrays of
        // NUL-terminated strings that live until the call; `exe_fd` is our
        // executable. On success the call does not return.
        unsafe { syscall(SYS_EXECVEAT, exe_fd, c"".as_ptr(), args.as_ptr(), env.as_ptr(), AT_EMPTY_PATH) };
    }
    // SAFETY: _exit does not return and runs no destructors.
    unsafe { _exit(EXIT_EXEC_FAILED) }
}

static RING_TAKEN: AtomicBool = AtomicBool::new(false);

/// The child: take ownership of the ring descriptor on fd 3. Fails if fd 3
/// is not open, or on a second call.
pub fn take_ring_fd() -> io::Result<OwnedFd> {
    if RING_TAKEN.swap(true, Ordering::AcqRel) {
        return Err(io::Error::other("the ring descriptor was taken already"));
    }
    // SAFETY: F_GETFD only reads the descriptor flags.
    if unsafe { fcntl(RING_FD, F_GETFD) } < 0 {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no ring on fd 3"));
    }
    // SAFETY: F_SETFD only sets the descriptor flags.
    unsafe { fcntl(RING_FD, F_SETFD, FD_CLOEXEC) };
    // SAFETY: fd 3 is open (checked) and, by the exec contract (D63), the
    // ring; nothing else in this process owns it, and the flag above makes
    // this the only call that gets it.
    Ok(unsafe { OwnedFd::from_raw_fd(RING_FD) })
}

/// Make this process the reaper of its orphaned descendants (tests: the
/// child of a killed broker must come back to them, D66).
pub fn set_child_subreaper() -> io::Result<()> {
    // SAFETY: prctl(PR_SET_CHILD_SUBREAPER) only sets a process attribute.
    if unsafe { prctl(PR_SET_CHILD_SUBREAPER, 1u64) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A child process of ours, with a pidfd. Neither dropping it nor anything
/// else reaps it implicitly: the broker reaps only when every worker has
/// stopped (D65).
#[derive(Debug)]
pub struct Child {
    pid: u32,
    pidfd: OwnedFd,
}

impl Child {
    /// Open a pidfd for `pid`, a child of this process.
    pub fn open(pid: u32) -> io::Result<Child> {
        // SAFETY: pidfd_open returns a new descriptor or -1.
        let fd = unsafe { syscall(SYS_PIDFD_OPEN, pid as i64, 0u32) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` was just returned by the kernel and nothing else owns it.
        Ok(Child { pid, pidfd: unsafe { OwnedFd::from_raw_fd(fd as i32) } })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Wait until the child exits, at most `timeout` (`None`: forever).
    /// Returns its status without reaping it, so its pid stays reserved.
    pub fn wait_exit(&self, timeout: Option<Duration>) -> io::Result<Option<ChildStatus>> {
        let ms = timeout.map_or(-1, |d| d.as_millis().min(i32::MAX as u128) as i32);
        let mut p = PollFd { fd: self.pidfd.as_raw_fd(), events: POLLIN, revents: 0 };
        // SAFETY: `p` is one valid pollfd for the duration of the call.
        let r = unsafe { poll(&mut p, 1, ms) };
        if r < 0 {
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(EINTR) { Ok(None) } else { Err(e) };
        }
        if r == 0 {
            return Ok(None);
        }
        self.waitid(WEXITED | WNOWAIT | WNOHANG)
    }

    fn waitid(&self, options: i32) -> io::Result<Option<ChildStatus>> {
        let mut info = SigInfo { signo: 0, errno: 0, code: 0, _pad: 0, pid: 0, uid: 0, status: 0, _rest: [0; 100] };
        // SAFETY: `info` is a writable siginfo_t-sized buffer for the call.
        let r = unsafe { waitid(P_PIDFD, self.pidfd.as_raw_fd() as u32, &mut info, options) };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
        if info.pid == 0 {
            return Ok(None);
        }
        Ok(Some(if info.code == CLD_EXITED {
            ChildStatus::Exited(info.status)
        } else {
            ChildStatus::Signaled(info.status)
        }))
    }

    /// SIGKILL the child through its pidfd. A child that already exited is
    /// not an error.
    pub fn kill(&self) -> io::Result<()> {
        // SAFETY: pidfd_send_signal targets exactly this child, even if its
        // pid were reused.
        let r = unsafe { syscall(SYS_PIDFD_SEND_SIGNAL, self.pidfd.as_raw_fd(), SIGKILL, 0u64, 0u32) };
        if r != 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(ESRCH) {
                return Err(e);
            }
        }
        Ok(())
    }

    /// Reap the child, waiting for it to exit. Only once nothing may still
    /// use its pid (D65).
    pub fn reap(&self) -> io::Result<ChildStatus> {
        loop {
            match self.waitid(WEXITED) {
                Ok(Some(s)) => return Ok(s),
                Ok(None) => continue,
                Err(e) if e.raw_os_error() == Some(EINTR) => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_count_and_ptrace_scope() {
        assert!(thread_count().unwrap() >= 1);
        // Whatever the host says, it is a number when Yama is there.
        if std::path::Path::new("/proc/sys/kernel/yama/ptrace_scope").exists() {
            assert!(ptrace_scope().is_some());
        }
    }

    #[test]
    fn spawning_refuses_with_threads() {
        // The test harness runs tests on threads, so this process is never
        // single-threaded here.
        let ring = Ring::create(&[]).unwrap();
        let exe = open_self_exe().unwrap();
        let e = spawn_guest(&exe, &ring, &[c"x"]).unwrap_err();
        assert!(e.to_string().contains("one thread"), "{e}");
    }

    #[test]
    // The children are reaped through their pidfds, not std's handles.
    #[allow(clippy::zombie_processes)]
    fn a_child_is_watched_through_its_pidfd() {
        let c = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let child = Child::open(c.id()).unwrap();
        assert_eq!(child.wait_exit(Some(Duration::from_millis(10))).unwrap(), None);
        child.kill().unwrap();
        assert_eq!(child.wait_exit(None).unwrap(), Some(ChildStatus::Signaled(SIGKILL)));
        // Not reaped by the wait: it can be read again, then reaped.
        assert_eq!(child.wait_exit(None).unwrap(), Some(ChildStatus::Signaled(SIGKILL)));
        assert_eq!(child.reap().unwrap(), ChildStatus::Signaled(SIGKILL));
        child.kill().unwrap();
        let c = std::process::Command::new("sh").args(["-c", "exit 7"]).spawn().unwrap();
        let child = Child::open(c.id()).unwrap();
        assert_eq!(child.wait_exit(None).unwrap(), Some(ChildStatus::Exited(7)));
        assert_eq!(child.reap().unwrap(), ChildStatus::Exited(7));
    }
}
