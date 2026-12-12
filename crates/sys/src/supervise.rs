//! `minwine run`'s supervisor (D841): the process the user started stays
//! until every guest process of the run has ended, as a Windows program's
//! launcher and the processes it starts are one run to Steam and to a
//! shell.
//!
//! [`fork_root`] splits the process in two before any thread starts: the
//! child (the root) runs the program; the parent becomes a child subreaper
//! (`PR_SET_CHILD_SUBREAPER`), so the root's descendants are reparented to
//! it when their own parents end, and [`Supervisor::wait`] waits for the
//! root and then for every descendant the caller counts as a guest. It
//! ends as the root ended ([`end_as`]): its exit code, or its signal.
//!
//! Signals: `SIGINT`, `SIGTERM`, `SIGHUP` and `SIGQUIT` sent to the
//! supervisor alone (`kill`, not the terminal) are passed to the root while
//! it runs, then to the guest descendants; one the terminal sends reaches
//! the whole foreground group, so it is not passed again. If the
//! supervisor itself is killed, the root gets `SIGKILL`
//! (`PR_SET_PDEATHSIG`), as when the root was the process started.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;

/// How the root ended (`waitid`'s `CLD_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// It exited with this status (its low 8 bits, as Linux keeps them).
    Code(i32),
    /// A signal ended it.
    Signal(i32),
}

/// Which side of [`fork_root`] this process is.
#[derive(Debug)]
pub enum Role {
    /// The root: run the program.
    Root,
    /// The supervisor of the root `pid`.
    Supervisor(Supervisor),
}

/// The parent side of [`fork_root`].
#[derive(Debug)]
pub struct Supervisor {
    root: i32,
    signals: OwnedFd,
}

/// The signals passed on to the run (and taken through the supervisor's
/// `signalfd`), and `SIGCHLD`.
const FORWARDED: [i32; 4] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT];

/// `si_code` of a signal the kernel sent (a terminal's `^C`, a hangup).
const SI_KERNEL: i32 = 0x80;

fn signal_set() -> libc::sigset_t {
    // SAFETY: an all-zero `sigset_t` is a valid value, emptied next.
    let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
    // SAFETY: `set` is a live `sigset_t`.
    unsafe { libc::sigemptyset(&mut set) };
    for s in FORWARDED.into_iter().chain([libc::SIGCHLD]) {
        // SAFETY: `set` is a live `sigset_t` and `s` a valid signal number.
        unsafe { libc::sigaddset(&mut set, s) };
    }
    set
}

/// Split the process into the root and its supervisor. Call it while the
/// process has a single thread: the child is a `fork` of it.
pub fn fork_root() -> io::Result<Role> {
    let me = rustix::process::getpid();
    rustix::process::set_child_subreaper(Some(me))?;
    // SAFETY: the caller has a single thread, so the child's copy of the
    // address space has no lock held by a thread that does not exist there.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        let e = io::Error::last_os_error();
        let _ = rustix::process::set_child_subreaper(None);
        return Err(e);
    }
    if pid == 0 {
        // The root is no subreaper (the setting is not inherited), and ends
        // with its supervisor.
        rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::KILL))?;
        if rustix::process::getppid() != Some(me) {
            // The supervisor ended before the request took effect.
            std::process::exit(1);
        }
        // A supervisor's blocked signals (a fork from one) are the root's
        // again.
        let set = signal_set();
        // SAFETY: `set` is a live `sigset_t`; the old mask is not wanted.
        unsafe { libc::sigprocmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut()) };
        return Ok(Role::Root);
    }
    let set = signal_set();
    // SAFETY: `set` is a live `sigset_t`; the old mask is not wanted.
    let r = unsafe { libc::sigprocmask(libc::SIG_BLOCK, &set, std::ptr::null_mut()) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `set` is a live `sigset_t`; -1 asks for a new descriptor.
    let fd = unsafe { libc::signalfd(-1, &set, libc::SFD_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `signalfd` returned a new descriptor that nothing else owns.
    let signals = unsafe { OwnedFd::from_raw_fd(fd) };
    Ok(Role::Supervisor(Supervisor { root: pid, signals }))
}

/// One ended child: its pid and how it ended, or `None` when none has.
fn reap_one() -> Option<(i32, Ending)> {
    // SAFETY: an all-zero `siginfo_t` is a valid value for `waitid` to fill.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a live `siginfo_t`; WNOHANG never blocks.
    let r = unsafe { libc::waitid(libc::P_ALL, 0, &mut info, libc::WEXITED | libc::WNOHANG) };
    if r != 0 {
        return None;
    }
    // SAFETY: after a successful `waitid` the `si_pid` field is set (0 when
    // no child had ended).
    let pid = unsafe { info.si_pid() };
    if pid == 0 {
        return None;
    }
    // SAFETY: as above, `si_status` is set for an ended child.
    let status = unsafe { info.si_status() };
    let ending = if info.si_code == libc::CLD_EXITED { Ending::Code(status) } else { Ending::Signal(status) };
    Some((pid, ending))
}

/// The pids of this process's children (`/proc/<pid>/task/<pid>/children`;
/// the supervisor has one thread), or by the parent field of every
/// `/proc/<pid>/stat` where that file is missing.
pub fn children_of(pid: i32) -> Vec<i32> {
    if let Ok(s) = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")) {
        return s.split_whitespace().filter_map(|p| p.parse().ok()).collect();
    }
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    dir.flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok())
        .filter(|&p| {
            let Ok(stat) = std::fs::read_to_string(format!("/proc/{p}/stat")) else { return false };
            // The command name may hold anything: the fields after its `)`.
            let rest = stat.rsplit_once(')').map_or("", |(_, r)| r);
            rest.split_whitespace().nth(1).and_then(|f| f.parse::<i32>().ok()) == Some(pid)
        })
        .collect()
}

/// Does the process `pid` run the executable `path` (`/proc/<pid>/exe`;
/// a file replaced since it started counts too)?
pub fn runs(pid: i32, path: &std::path::Path) -> bool {
    let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe")) else { return false };
    let exe = exe.as_os_str().as_encoded_bytes();
    let exe = exe.strip_suffix(b" (deleted)").unwrap_or(exe);
    exe == path.as_os_str().as_encoded_bytes()
}

fn send(pid: i32, signal: i32) {
    // SAFETY: `kill` reads no memory; a pid that has gone fails with ESRCH.
    unsafe { libc::kill(pid, signal) };
}

impl Supervisor {
    /// The root's pid.
    pub fn root(&self) -> i32 {
        self.root
    }

    /// Wait for the root, then for every child of this process `guest`
    /// accepts (the root's descendants are reparented here as their own
    /// parents end). Children `guest` does not accept are reaped when they
    /// end but not waited for. Returns how the root ended.
    pub fn wait(self, guest: impl Fn(i32) -> bool) -> Ending {
        let me = rustix::process::getpid().as_raw_nonzero().get();
        let mut root: Option<Ending> = None;
        loop {
            while let Some((pid, ending)) = reap_one() {
                if pid == self.root {
                    root = Some(ending);
                }
            }
            if let Some(ending) = root
                && !children_of(me).into_iter().any(&guest)
            {
                return ending;
            }
            // A signal, or SIGCHLD; a bounded wait also catches a child that
            // ended between the reaping above and this read.
            let mut pfd = libc::pollfd { fd: self.signals.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: `pfd` is one live `pollfd`.
            let ready = unsafe { libc::poll(&mut pfd, 1, Duration::from_secs(1).as_millis() as i32) };
            if ready <= 0 {
                continue;
            }
            // SAFETY: an all-zero `signalfd_siginfo` is a valid buffer.
            let mut info: libc::signalfd_siginfo = unsafe { std::mem::zeroed() };
            let size = std::mem::size_of::<libc::signalfd_siginfo>();
            // SAFETY: `info` is `size` writable bytes.
            let n = unsafe {
                libc::read(self.signals.as_raw_fd(), (&mut info as *mut libc::signalfd_siginfo).cast(), size)
            };
            if n != size as isize {
                continue;
            }
            let signo = info.ssi_signo as i32;
            if signo == libc::SIGCHLD || info.ssi_code == SI_KERNEL {
                continue;
            }
            match root {
                None => send(self.root, signo),
                Some(_) => children_of(me).into_iter().filter(|&p| guest(p)).for_each(|p| send(p, signo)),
            }
        }
    }
}

/// End this process as the root ended: its exit code, or its signal
/// raised again with the default action (128 + the signal if that does
/// not end it).
pub fn end_as(ending: Ending) -> ! {
    match ending {
        Ending::Code(code) => std::process::exit(code),
        Ending::Signal(signal) => {
            // SAFETY: SIG_DFL is a valid disposition for any catchable
            // signal; SIGKILL and SIGSTOP fail harmlessly.
            unsafe { libc::signal(signal, libc::SIG_DFL) };
            // SAFETY: an all-zero `sigset_t` is a valid value, emptied next.
            let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
            // SAFETY: `set` is a live `sigset_t`.
            unsafe { libc::sigemptyset(&mut set) };
            // SAFETY: `set` is a live `sigset_t` and `signal` a signal number.
            unsafe { libc::sigaddset(&mut set, signal) };
            // SAFETY: `set` is a live `sigset_t`; the old mask is not wanted.
            unsafe { libc::sigprocmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut()) };
            // SAFETY: `raise` reads no memory.
            unsafe { libc::raise(signal) };
            std::process::exit(128 + signal)
        }
    }
}
