//! Process-handle and clone capability probes (M9 Task 02) and the child
//! launch boundary of M9 Task 14 (D278).
//!
//! The kernel is reached through `rustix` (D724). `clone3`, `close_range`,
//! `rt_sigprocmask`, `execve`, `_exit` and `getrusage` have no wrapper in
//! `rustix` 1.1.6 (outside its libc-free `runtime` module), so those go
//! through `libc`. The `clone3` probe passes a zero size, which the kernel
//! rejects with `EINVAL` before reading anything or creating a process.
//!
//! [`spawn`] starts an application child (D278): everything the child needs
//! ([`ExecPlan`]) is prepared before `clone3`, and the child runs only the
//! stub [`exec_stub`]: raw system calls on prepared values, then `execve`. No
//! allocation, lock, logging or standard library call runs in the copy.

use std::ffi::{CString, OsStr};
use std::io;
use std::mem::ManuallyDrop;
use std::os::fd::{AsFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;

use rustix::io::{DupFlags, Errno};
use rustix::process::{Pid, PidfdFlags};

const EINVAL: i32 = Errno::INVAL.raw_os_error();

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
    if r < 0 && err.raw_os_error() == Some(Errno::NOSYS.raw_os_error()) {
        return Err(err);
    }
    Ok(())
}

/// The argument block of `clone3(2)`, as the kernel reads it (`struct clone_args`
/// in `linux/sched.h`). Eleven 64-bit fields, 88 bytes. Neither `rustix` nor
/// `libc` (for x86-64 glibc) defines it.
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

const CLONE_PIDFD: u64 = libc::CLONE_PIDFD as u64;
const SIGCHLD: u64 = libc::SIGCHLD as u64;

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

/// `<linux/sched.h>`; `libc` 0.2.191 does not name it.
const CLONE_CLEAR_SIGHANDLER: u64 = 0x1_0000_0000;
/// The lowest descriptor a prepared child descriptor is moved to, so the
/// stub's `dup3` onto 3 and 4 never overwrites one it still needs.
const FIRST_FREE: RawFd = 5;

/// What the child's exec stub needs, all prepared before the clone (D278):
/// the program, argv and envp as C strings with their pointer arrays, and
/// the two descriptors that become the child's 3 and 4.
#[derive(Debug)]
pub struct ExecPlan {
    path: CString,
    _argv: Vec<CString>,
    argv_ptrs: Vec<*const libc::c_char>,
    _envp: Vec<CString>,
    envp_ptrs: Vec<*const libc::c_char>,
    fd3: OwnedFd,
    fd4: OwnedFd,
}

fn c_string(s: &OsStr) -> io::Result<CString> {
    CString::new(s.as_bytes()).map_err(|_| io::Error::from_raw_os_error(EINVAL))
}

fn pointers(strings: &[CString]) -> Vec<*const libc::c_char> {
    strings.iter().map(|s| s.as_ptr()).chain(std::iter::once(std::ptr::null())).collect()
}

impl ExecPlan {
    /// A plan to run `path` with `argv` (argv[0] included) and the host
    /// environment `env`, with duplicates of `fd3` and `fd4` as the child's
    /// descriptors 3 and 4. Every other descriptor is closed by `execve`.
    pub fn new<'a>(
        path: &OsStr,
        argv: &[&OsStr],
        env: impl IntoIterator<Item = (&'a OsStr, &'a OsStr)>,
        fd3: BorrowedFd<'_>,
        fd4: BorrowedFd<'_>,
    ) -> io::Result<ExecPlan> {
        let path = c_string(path)?;
        let argv: Vec<CString> = argv.iter().map(|a| c_string(a)).collect::<io::Result<_>>()?;
        let envp: Vec<CString> = env
            .into_iter()
            .map(|(k, v)| {
                let mut kv = k.as_bytes().to_vec();
                kv.push(b'=');
                kv.extend_from_slice(v.as_bytes());
                CString::new(kv).map_err(|_| io::Error::from_raw_os_error(EINVAL))
            })
            .collect::<io::Result<_>>()?;
        let (argv_ptrs, envp_ptrs) = (pointers(&argv), pointers(&envp));
        let fd3 = rustix::io::fcntl_dupfd_cloexec(fd3, FIRST_FREE)?;
        let fd4 = rustix::io::fcntl_dupfd_cloexec(fd4, FIRST_FREE)?;
        Ok(ExecPlan { path, _argv: argv, argv_ptrs, _envp: envp, envp_ptrs, fd3, fd4 })
    }
}

/// A started child: its pidfd (close-on-exec) and host pid.
#[derive(Debug)]
pub struct Spawned {
    pub pidfd: OwnedFd,
    pub pid: i32,
}

/// Why [`spawn`] failed.
#[derive(Debug)]
pub enum SpawnError {
    /// Before any child existed.
    Setup(io::Error),
    /// The child's `execve` (or a step before it) failed with this `errno`;
    /// the child has exited and been reaped.
    Exec(i32),
}

/// Raw values the stub uses: no allocation after the clone.
struct StubArgs<'a> {
    fd3: BorrowedFd<'a>,
    fd4: BorrowedFd<'a>,
    err: BorrowedFd<'a>,
    path: *const libc::c_char,
    argv: *const *const libc::c_char,
    envp: *const *const libc::c_char,
}

/// The child side of [`spawn`], between `clone3` and `execve` (D278). Only raw
/// system calls on prepared values; it never returns. The `errno` of the step
/// that failed goes to the error pipe.
fn exec_stub(a: &StubArgs<'_>) -> ! {
    let errno = exec_steps(a).raw_os_error();
    let _ = rustix::io::write(a.err, &errno.to_le_bytes());
    // SAFETY: _exit is async-signal-safe and does not return.
    unsafe { libc::_exit(127) }
}

/// The stub's steps up to `execve`; returns only with the error of the step
/// that failed.
fn exec_steps(a: &StubArgs<'_>) -> Errno {
    if let Err(e) = dup_onto(a.fd3, 3).and_then(|()| dup_onto(a.fd4, 4)) {
        return e;
    }
    // SAFETY: close_range with CLOSE_RANGE_CLOEXEC only marks the
    // descriptors from 5 up close-on-exec; the error pipe stays usable
    // until execve.
    let r = unsafe {
        libc::syscall(libc::SYS_close_range, FIRST_FREE as libc::c_uint, u32::MAX, libc::CLOSE_RANGE_CLOEXEC)
    };
    if r < 0 {
        return last_errno();
    }
    let empty = [0u64; 1];
    // SAFETY: rt_sigprocmask with a live 8-byte empty set and no old set:
    // the exec'd program starts with no signal blocked.
    let r = unsafe {
        libc::syscall(libc::SYS_rt_sigprocmask, libc::SIG_SETMASK, empty.as_ptr(), std::ptr::null::<u64>(), 8usize)
    };
    if r < 0 {
        return last_errno();
    }
    // SAFETY: path, argv and envp are NUL-terminated strings and
    // NULL-terminated pointer arrays the parent built before the clone; the
    // copy of its memory keeps them alive. execve returns only on failure.
    unsafe { libc::syscall(libc::SYS_execve, a.path, a.argv, a.envp) };
    last_errno()
}

/// `dup3(fd, target, 0)` in the child: `target` then refers to `fd`'s open
/// file description, without close-on-exec.
fn dup_onto(fd: BorrowedFd<'_>, target: RawFd) -> rustix::io::Result<()> {
    // SAFETY: only the exec stub runs in the child, and it owns every
    // descriptor number of the child's table. `target` is only the number
    // handed to dup3, which makes it refer to `fd`'s description; it is
    // never read, closed or dropped here (`ManuallyDrop`).
    let mut target = ManuallyDrop::new(unsafe { OwnedFd::from_raw_fd(target) });
    rustix::io::dup3(fd, &mut target, DupFlags::empty())
}

/// The `errno` a failed `libc` call left. Reading it allocates nothing.
fn last_errno() -> Errno {
    Errno::from_raw_os_error(io::Error::last_os_error().raw_os_error().unwrap_or(0))
}

/// Start a child running `plan` (D278): `clone3` with `CLONE_PIDFD |
/// CLONE_CLEAR_SIGHANDLER` and `SIGCHLD`, then the exec stub. Returns once
/// `execve` has succeeded (the error pipe reads end of file) or with its
/// `errno` (the child reaped).
pub fn spawn(plan: &ExecPlan) -> Result<Spawned, SpawnError> {
    let (reader, writer) = std::io::pipe().map_err(SpawnError::Setup)?;
    let err = rustix::io::fcntl_dupfd_cloexec(&writer, FIRST_FREE).map_err(|e| SpawnError::Setup(e.into()))?;
    drop(writer);
    let stub = StubArgs {
        fd3: plan.fd3.as_fd(),
        fd4: plan.fd4.as_fd(),
        err: err.as_fd(),
        path: plan.path.as_ptr(),
        argv: plan.argv_ptrs.as_ptr(),
        envp: plan.envp_ptrs.as_ptr(),
    };
    let mut pidfd: i32 = -1;
    let args = CloneArgs {
        flags: CLONE_PIDFD | CLONE_CLEAR_SIGHANDLER,
        pidfd: (&mut pidfd as *mut i32) as u64,
        exit_signal: SIGCHLD,
        ..CloneArgs::default()
    };
    // SAFETY: `args` is a live, correctly sized `clone_args` without
    // CLONE_VM: the child gets a copy of this address space and runs only
    // `exec_stub` on values prepared above.
    let child = unsafe { libc::syscall(libc::SYS_clone3, &args as *const CloneArgs, std::mem::size_of::<CloneArgs>()) };
    if child == 0 {
        exec_stub(&stub);
    }
    drop(err);
    if child < 0 {
        return Err(SpawnError::Setup(io::Error::last_os_error()));
    }
    // SAFETY: the kernel returned `pidfd` as a new descriptor owned by us
    // (CLONE_PIDFD descriptors are close-on-exec).
    let pidfd = unsafe { OwnedFd::from_raw_fd(pidfd) };
    let mut buf = [0u8; 4];
    let mut got = 0;
    let mut reader = reader;
    while got < 4 {
        match io::Read::read(&mut reader, &mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    if got == 4 {
        let _ = wait_exit(pidfd.as_fd(), false, false);
        return Err(SpawnError::Exec(i32::from_le_bytes(buf)));
    }
    Ok(Spawned { pidfd, pid: child as i32 })
}

/// How a child ended (`waitid`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// `_exit`/`exit_group` with this 8-bit code.
    Code(i32),
    /// Killed by this signal.
    Signal(i32),
}

/// `waitid(P_PIDFD, pidfd, WEXITED)`: `None` if the child has not ended and
/// `nohang` is set. With `keep` (`WNOWAIT`) the child stays a zombie, so its
/// `/proc` entry can still be read; without it the child is reaped.
pub fn wait_exit(pidfd: BorrowedFd<'_>, nohang: bool, keep: bool) -> io::Result<Option<Exit>> {
    use rustix::process::{WaitId, WaitIdOptions, waitid};
    let mut o = WaitIdOptions::EXITED;
    if nohang {
        o |= WaitIdOptions::NOHANG;
    }
    if keep {
        o |= WaitIdOptions::NOWAIT;
    }
    let s = loop {
        match waitid(WaitId::PidFd(pidfd), o) {
            Err(rustix::io::Errno::INTR) => continue,
            r => break r.map_err(io::Error::from)?,
        }
    };
    Ok(s.and_then(|s| match (s.exit_status(), s.terminating_signal()) {
        (Some(c), _) => Some(Exit::Code(c)),
        (None, Some(sig)) => Some(Exit::Signal(sig)),
        _ => None,
    }))
}

/// `SIGKILL` through a pidfd (D278: `TerminateProcess` of a child). `ESRCH`
/// (the child already ended and was reaped) is success.
pub fn pidfd_kill(pidfd: BorrowedFd<'_>) -> io::Result<()> {
    match rustix::process::pidfd_send_signal(pidfd, rustix::process::Signal::KILL) {
        Ok(()) | Err(rustix::io::Errno::SRCH) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// A child's status channel (D278): a close-on-exec pipe with both ends
/// nonblocking, `(read, write)`. The write end becomes the child's
/// descriptor 4, its D94 terminal channel (`terminal::initialize`).
pub fn status_pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let (r, w) = std::io::pipe()?;
    let (r, w) = (OwnedFd::from(r), OwnedFd::from(w));
    for fd in [&r, &w] {
        let fl = rustix::fs::fcntl_getfl(fd)?;
        rustix::fs::fcntl_setfl(fd, fl | rustix::fs::OFlags::NONBLOCK)?;
    }
    Ok((r, w))
}

/// The D94 terminal record waiting on a status pipe's read end: its kind and
/// full NTSTATUS, if one whole valid record is there.
pub fn read_status(fd: BorrowedFd<'_>) -> Option<(u32, u32)> {
    let mut buf = [0u8; crate::terminal::RECORD_SIZE];
    let n = rustix::io::read(fd, &mut buf).ok()?;
    crate::terminal::parse(&buf[..n])
}

/// Clock ticks per second of `/proc/<pid>/stat` times (`AT_CLKTCK`).
pub(crate) fn clock_ticks() -> u64 {
    match rustix::param::clock_ticks_per_second() {
        0 => 100,
        t => t,
    }
}

/// User and kernel time of process `pid` (live or a zombie not yet reaped),
/// in 100 ns units, from `/proc/<pid>/stat`.
pub fn times_of(pid: i32) -> io::Result<(u64, u64)> {
    stat_times(&format!("/proc/{pid}/stat"))
}

/// User and kernel time of host thread `tid` of this process, in 100 ns
/// units, from `/proc/self/task/<tid>/stat` (`GetThreadTimes`).
pub fn thread_times(tid: u32) -> io::Result<(u64, u64)> {
    stat_times(&format!("/proc/self/task/{tid}/stat"))
}

/// utime and stime of a `stat` file, in 100 ns units.
fn stat_times(path: &str) -> io::Result<(u64, u64)> {
    let stat = std::fs::read(path)?;
    // The command name may contain spaces and parentheses: fields resume
    // after the last ')'. utime and stime are fields 14 and 15 (1-based),
    // the 12th and 13th after the name.
    let end = stat.iter().rposition(|&b| b == b')').ok_or_else(|| io::Error::other("bad stat"))?;
    let rest = std::str::from_utf8(&stat[end + 1..]).map_err(|_| io::Error::other("bad stat"))?;
    let f: Vec<&str> = rest.split_ascii_whitespace().collect();
    let num = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok()).ok_or_else(|| io::Error::other("bad stat"));
    let per = 10_000_000 / clock_ticks().max(1);
    Ok((num(11)? * per, num(12)? * per))
}

/// What process `pid` has read and written, from `/proc/<pid>/io`: the
/// read calls, write calls, bytes read and bytes written (`syscr`, `syscw`,
/// `rchar`, `wchar`). They count every read and write call the process
/// makes, its runtime's own included.
pub fn io_of(pid: i32) -> io::Result<[u64; 4]> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/io"))?;
    let get = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix(':')?.trim().parse::<u64>().ok())
            .ok_or_else(|| io::Error::other("bad io"))
    };
    Ok([get("syscr")?, get("syscw")?, get("rchar")?, get("wchar")?])
}

/// One processor's times since boot, in 100 ns units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    /// Idle, waiting for I/O included.
    pub idle: u64,
    /// Kernel mode, interrupts included, the idle time not.
    pub kernel: u64,
    pub user: u64,
    /// Interrupt and softirq time, part of `kernel`.
    pub interrupt: u64,
}

/// Every online processor's times, from `/proc/stat`: Linux's number and
/// the times.
pub fn cpu_times() -> io::Result<Vec<(u32, CpuTimes)>> {
    Ok(parse_cpu_times(&std::fs::read_to_string("/proc/stat")?, 10_000_000 / clock_ticks().max(1)))
}

/// The `cpu<N>` lines of `/proc/stat`: user, nice, system, idle, iowait, irq
/// and softirq in clock ticks of `per` units (the guest times are part of
/// user and nice already).
fn parse_cpu_times(stat: &str, per: u64) -> Vec<(u32, CpuTimes)> {
    stat.lines()
        .filter_map(|l| {
            let mut f = l.strip_prefix("cpu")?.split_ascii_whitespace();
            let cpu: u32 = f.next().filter(|_| !l.starts_with("cpu "))?.parse().ok()?;
            let t: Vec<u64> = f.map_while(|v| v.parse().ok()).collect();
            let at = |i: usize| t.get(i).copied().unwrap_or(0) * per;
            let interrupt = at(5) + at(6);
            let times = CpuTimes { idle: at(3) + at(4), kernel: at(2) + interrupt, user: at(0) + at(1), interrupt };
            Some((cpu, times))
        })
        .collect()
}

/// When process `pid` started, as an NT system time (100 ns units since
/// 1601): the boot time from `/proc/stat` plus field 22 of
/// `/proc/<pid>/stat` (D534).
pub fn start_time_of(pid: i32) -> io::Result<u64> {
    let bad = || io::Error::other("bad stat");
    let stat = std::fs::read(format!("/proc/{pid}/stat"))?;
    let end = stat.iter().rposition(|&b| b == b')').ok_or_else(bad)?;
    let rest = std::str::from_utf8(&stat[end + 1..]).map_err(|_| bad())?;
    // starttime is field 22 (1-based), the 20th after the name.
    let ticks: u64 = rest.split_ascii_whitespace().nth(19).and_then(|v| v.parse().ok()).ok_or_else(bad)?;
    let boot = std::fs::read_to_string("/proc/stat")?;
    let btime: u64 =
        boot.lines().find_map(|l| l.strip_prefix("btime ")).and_then(|v| v.trim().parse().ok()).ok_or_else(bad)?;
    const UNIX_EPOCH_AS_FILETIME: u64 = 116_444_736_000_000_000;
    Ok(UNIX_EPOCH_AS_FILETIME + btime * 10_000_000 + ticks * (10_000_000 / clock_ticks().max(1)))
}

/// Process `pid`'s start time in clock ticks since boot (field 22 of
/// `/proc/<pid>/stat`), if it is alive: `None` for a process that is gone
/// or a zombie. With the start time a pid is a process identity that a
/// reused pid does not match (the console record's attached list, D652).
pub fn live_start_ticks(pid: i32) -> Option<u64> {
    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    let end = stat.iter().rposition(|&b| b == b')')?;
    let rest = std::str::from_utf8(&stat[end + 1..]).ok()?;
    let mut f = rest.split_ascii_whitespace();
    // The state is field 3, the first after the name.
    if matches!(f.next()?, "Z" | "X" | "x") {
        return None;
    }
    // starttime is field 22, the 19th after the state.
    f.nth(18)?.parse().ok()
}

/// This process's user and kernel time in 100 ns units (`getrusage`).
pub fn self_times() -> (u64, u64) {
    // SAFETY: an all-zero rusage is a valid value of the plain C struct.
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: getrusage writes the live `u`.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) } != 0 {
        return (0, 0);
    }
    let t = |v: libc::timeval| v.tv_sec as u64 * 10_000_000 + v.tv_usec as u64 * 10;
    (t(u.ru_utime), t(u.ru_stime))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(path: &str, args: &[&str], fd3: BorrowedFd<'_>, fd4: BorrowedFd<'_>) -> ExecPlan {
        let argv: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let env = [(OsStr::new("PATH"), OsStr::new("/usr/bin:/bin"))];
        ExecPlan::new(OsStr::new(path), &argv, env, fd3, fd4).unwrap()
    }

    #[test]
    fn processor_times_and_io_counters_are_read() {
        let stat = "cpu  9 9 9 9\ncpu0 1 2 3 4 5 6 7 8 9 0\ncpu12 1 0 0 0\nintr 5\n";
        let zero = CpuTimes::default();
        assert_eq!(
            parse_cpu_times(stat, 10),
            [(0, CpuTimes { idle: 90, kernel: 160, user: 30, interrupt: 130 }), (12, CpuTimes { user: 10, ..zero })]
        );
        assert!(cpu_times().unwrap().iter().any(|(_, t)| t.idle + t.user > 0));
        let me = std::process::id() as i32;
        let before = io_of(me).unwrap();
        let after = io_of(me).unwrap();
        assert!(after[0] > before[0] && after[2] > before[2], "reading them reads: {before:?} {after:?}");
        assert!(io_of(-1).is_err());
    }

    #[test]
    fn the_start_time_of_this_process_is_before_now_and_after_boot() {
        let t = start_time_of(std::process::id() as i32).unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
        // In 100 ns units, as the start time is: a start earlier in the same
        // second as `now` must not make `now - t` underflow.
        let now = 116_444_736_000_000_000 + (now.as_nanos() / 100) as u64;
        assert!(t <= now + 10_000_000, "{t} <= {now}");
        assert!(now.saturating_sub(t) < 10 * 86_400 * 10_000_000 * 365, "started within the last ten years");
        assert!(start_time_of(-1).is_err());
    }

    #[test]
    fn a_spawned_child_gets_descriptors_3_and_4_and_nothing_else_and_is_reaped() {
        let _forks = crate::test_forks::spawning();
        let (ours, theirs) = crate::fd::socketpair().unwrap();
        let (r4, w4) = std::io::pipe().unwrap();
        // A descriptor that is not close-on-exec must not reach the child.
        let leak = rustix::io::fcntl_dupfd_cloexec(&ours, 40).unwrap();
        crate::fd::set_cloexec(leak.as_fd(), false).unwrap();
        // The child lists its descriptors (through /proc/self/fd) on 4.
        let p = plan("/bin/sh", &["sh", "-c", "ls /proc/self/fd >&4; echo hi >&3"], theirs.as_fd(), w4.as_fd());
        let s = spawn(&p).unwrap();
        drop((theirs, w4, p, leak));
        assert_eq!(wait_exit(s.pidfd.as_fd(), false, false).unwrap(), Some(Exit::Code(0)));
        let mut listing = String::new();
        io::Read::read_to_string(&mut { r4 }, &mut listing).unwrap();
        let fds: Vec<&str> = listing.split_whitespace().collect();
        // 0-2 (inherited streams), 3, 4, and the descriptor ls opened for
        // /proc/self/fd; never 40.
        assert!(fds.contains(&"3") && fds.contains(&"4"), "{fds:?}");
        assert!(!fds.contains(&"40"), "a non-close-on-exec descriptor leaked: {fds:?}");
        assert!(fds.iter().all(|f| f.parse::<i32>().unwrap() <= 5), "{fds:?}");
        let mut buf = [0u8; 8];
        let r = crate::fd::recv_with_fds(ours.as_fd(), &mut buf).unwrap();
        assert_eq!(&buf[..r.len], b"hi\n");
    }

    #[test]
    fn an_exec_failure_returns_its_errno_and_leaves_no_child() {
        let _forks = crate::test_forks::spawning();
        let (_ours, theirs) = crate::fd::socketpair().unwrap();
        let (_r, w) = std::io::pipe().unwrap();
        let p = plan("/nonexistent/minwine-child", &["x"], theirs.as_fd(), w.as_fd());
        match spawn(&p) {
            Err(SpawnError::Exec(e)) => assert_eq!(e, 2, "ENOENT"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn exit_codes_signals_kill_and_zombie_times() {
        let _forks = crate::test_forks::spawning();
        let (_ours, theirs) = crate::fd::socketpair().unwrap();
        let (_r, w) = std::io::pipe().unwrap();
        let s = spawn(&plan("/bin/sh", &["sh", "-c", "exit 201"], theirs.as_fd(), w.as_fd())).unwrap();
        // A zombie keeps its /proc entry until reaped.
        assert_eq!(wait_exit(s.pidfd.as_fd(), false, true).unwrap(), Some(Exit::Code(201)));
        times_of(s.pid).unwrap();
        assert_eq!(wait_exit(s.pidfd.as_fd(), false, false).unwrap(), Some(Exit::Code(201)));
        let s = spawn(&plan("/bin/sh", &["sh", "-c", "sleep 30"], theirs.as_fd(), w.as_fd())).unwrap();
        assert_eq!(wait_exit(s.pidfd.as_fd(), true, true).unwrap(), None, "still running");
        pidfd_kill(s.pidfd.as_fd()).unwrap();
        assert_eq!(wait_exit(s.pidfd.as_fd(), false, false).unwrap(), Some(Exit::Signal(9)));
        // Killing a reaped child through its pidfd is not an error.
        pidfd_kill(s.pidfd.as_fd()).unwrap();
        let (u, k) = self_times();
        assert!(u + k > 0);
    }

    #[test]
    fn this_threads_times_read_and_an_unknown_thread_fails() {
        let mut x = 0u64;
        for i in 0..2_000_000u64 {
            x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(i));
        }
        let (u, k) = thread_times(crate::thread::gettid()).unwrap();
        assert!(
            u + k <= {
                let (pu, pk) = self_times();
                pu + pk + 10_000_000
            }
        );
        assert!(thread_times(u32::MAX).is_err());
    }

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
        let _forks = crate::test_forks::spawning();
        clone3_pidfd_child().expect("clone3 with CLONE_PIDFD and waitid(P_PIDFD)");
    }
}
