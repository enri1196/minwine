//! Host terminals for the console object (M9 Task 40, D650, D651): whether a
//! descriptor is a TTY, its termios (saved and restored), its window size,
//! and a pseudoterminal pair the caller owns.
//!
//! Through `libc` (D651 item 1): the workspace's `rustix` is built without
//! its `termios` and `pty` features. Nothing here opens `/dev/tty` or
//! changes a descriptor's state unless asked to; tests use an owned PTY
//! ([`open_pty`]) and never the user's terminal.

use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

/// Is `fd` a terminal?
pub fn isatty(fd: BorrowedFd<'_>) -> bool {
    // SAFETY: isatty only inspects the descriptor.
    unsafe { libc::isatty(fd.as_raw_fd()) == 1 }
}

/// The terminal device `fd` refers to (`st_rdev`), if it is a character
/// device: two descriptors of one terminal answer the same value.
pub fn device_id(fd: BorrowedFd<'_>) -> Option<u64> {
    let st = rustix::fs::fstat(fd).ok()?;
    let kind = rustix::fs::FileType::from_raw_mode(st.st_mode);
    (kind == rustix::fs::FileType::CharacterDevice).then_some(st.st_rdev)
}

/// A terminal's `struct termios`, opaque.
#[derive(Clone, Copy)]
pub struct Termios(libc::termios);

impl std::fmt::Debug for Termios {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Termios")
            .field("iflag", &self.0.c_iflag)
            .field("oflag", &self.0.c_oflag)
            .field("cflag", &self.0.c_cflag)
            .field("lflag", &self.0.c_lflag)
            .finish_non_exhaustive()
    }
}

/// Field by field: the structure's padding is not part of the value.
impl PartialEq for Termios {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (&self.0, &other.0);
        a.c_iflag == b.c_iflag
            && a.c_oflag == b.c_oflag
            && a.c_cflag == b.c_cflag
            && a.c_lflag == b.c_lflag
            && a.c_line == b.c_line
            && a.c_cc == b.c_cc
            && a.c_ispeed == b.c_ispeed
            && a.c_ospeed == b.c_ospeed
    }
}

impl Eq for Termios {}

/// The size of [`Termios::to_bytes`]'s answer: `sizeof(struct termios)`
/// on x86-64 glibc.
pub const TERMIOS_SIZE: usize = std::mem::size_of::<libc::termios>();

impl Termios {
    /// The structure's bytes, for a record another process reads back with
    /// [`Termios::from_bytes`]: each field in native byte order at its
    /// offset, and zero in the padding after `c_cc` (copying the structure
    /// whole would read that padding, which is uninitialised).
    pub fn to_bytes(&self) -> [u8; TERMIOS_SIZE] {
        use std::mem::offset_of;
        type T = libc::termios;
        let t = &self.0;
        let mut out = [0u8; TERMIOS_SIZE];
        let mut put = |at: usize, b: &[u8]| out[at..at + b.len()].copy_from_slice(b);
        put(offset_of!(T, c_iflag), &t.c_iflag.to_ne_bytes());
        put(offset_of!(T, c_oflag), &t.c_oflag.to_ne_bytes());
        put(offset_of!(T, c_cflag), &t.c_cflag.to_ne_bytes());
        put(offset_of!(T, c_lflag), &t.c_lflag.to_ne_bytes());
        put(offset_of!(T, c_line), &[t.c_line]);
        put(offset_of!(T, c_cc), &t.c_cc);
        put(offset_of!(T, c_ispeed), &t.c_ispeed.to_ne_bytes());
        put(offset_of!(T, c_ospeed), &t.c_ospeed.to_ne_bytes());
        out
    }

    /// The structure [`Termios::to_bytes`] gave.
    pub fn from_bytes(b: &[u8; TERMIOS_SIZE]) -> Termios {
        // SAFETY: every bit pattern is a valid `libc::termios` (integers
        // and byte arrays only); the read is unaligned-safe.
        Termios(unsafe { std::ptr::read_unaligned(b.as_ptr().cast::<libc::termios>()) })
    }

    /// Is canonical (line) input on (`ICANON`)?
    pub fn canonical(&self) -> bool {
        self.0.c_lflag & libc::ICANON != 0
    }

    /// Is echo on (`ECHO`)?
    pub fn echo(&self) -> bool {
        self.0.c_lflag & libc::ECHO != 0
    }

    /// This state with canonical input and echo set or cleared: what a
    /// test asks for.
    pub fn with_line_and_echo(mut self, line: bool, echo: bool) -> Termios {
        let set = |flags: &mut libc::tcflag_t, bit: libc::tcflag_t, on: bool| {
            if on { *flags |= bit } else { *flags &= !bit }
        };
        set(&mut self.0.c_lflag, libc::ICANON, line);
        set(&mut self.0.c_lflag, libc::ECHO, echo);
        self
    }

    /// This state with `ICRNL` set or cleared: what a test asks for.
    pub fn with_cr_to_nl(mut self, on: bool) -> Termios {
        if on {
            self.0.c_iflag |= libc::ICRNL;
        } else {
            self.0.c_iflag &= !libc::ICRNL;
        }
        self
    }

    /// The input side of this state as a console owns it (D652 item 1):
    /// `ICANON`, `ECHO`, `ECHONL`, `IEXTEN` and `ISIG` off; `ICRNL`, `INLCR`,
    /// `IGNCR`, `ISTRIP` and `IXON` off; `VMIN` 1, `VTIME` 0. Output flags
    /// stay as they are.
    pub fn raw_input(mut self) -> Termios {
        self.0.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ECHONL | libc::IEXTEN | libc::ISIG);
        self.0.c_iflag &= !(libc::ICRNL | libc::INLCR | libc::IGNCR | libc::ISTRIP | libc::IXON);
        self.0.c_cc[libc::VMIN] = 1;
        self.0.c_cc[libc::VTIME] = 0;
        self
    }

    /// The output side as a console owns it (D653 item 2): `OPOST` off, so
    /// the terminal moves only as minwine's bytes say. Input flags stay.
    pub fn raw_output(mut self) -> Termios {
        self.0.c_oflag &= !libc::OPOST;
        self
    }

    /// Is output processing on (`OPOST`)?
    pub fn output_processing(&self) -> bool {
        self.0.c_oflag & libc::OPOST != 0
    }

    /// Does the line discipline add a carriage return to a line feed
    /// (`OPOST` and `ONLCR`)?
    pub fn output_returns(&self) -> bool {
        self.0.c_oflag & libc::OPOST != 0 && self.0.c_oflag & libc::ONLCR != 0
    }

    /// Does the line discipline turn a typed carriage return into a line
    /// feed (`ICRNL`)?
    pub fn maps_cr_to_nl(&self) -> bool {
        self.0.c_iflag & libc::ICRNL != 0
    }

    /// Is signal generation on (`ISIG`)?
    pub fn signals(&self) -> bool {
        self.0.c_lflag & libc::ISIG != 0
    }
}

/// How many bytes `fd` (a terminal) has for a read now (`FIONREAD`).
pub fn pending_bytes(fd: BorrowedFd<'_>) -> io::Result<usize> {
    let mut n: libc::c_int = 0;
    // SAFETY: FIONREAD writes one int to the live `n`.
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::FIONREAD, &mut n) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(n.max(0) as usize)
}

/// `read(fd, buf)`, retried on `EINTR`. The caller reads at most what
/// [`pending_bytes`] reported, so a terminal in raw input mode returns at
/// once.
pub fn read(fd: BorrowedFd<'_>, buf: &mut [u8]) -> io::Result<usize> {
    loop {
        // SAFETY: `buf` is a live, writable buffer of the length given.
        let r = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        if r >= 0 {
            return Ok(r as usize);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// `tcflush(fd, TCIFLUSH)`: discard what the terminal received and nobody
/// read.
pub fn flush_input(fd: BorrowedFd<'_>) -> io::Result<()> {
    // SAFETY: tcflush only acts on the descriptor.
    if unsafe { libc::tcflush(fd.as_raw_fd(), libc::TCIFLUSH) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Wait until `tty` is readable or `wake` (an eventfd) is signalled, at
/// most `timeout`: (the terminal is readable, the eventfd is). `EINTR` is
/// an early return with neither.
pub fn poll_input(tty: BorrowedFd<'_>, wake: BorrowedFd<'_>, timeout: std::time::Duration) -> io::Result<(bool, bool)> {
    let mut fds = [
        libc::pollfd { fd: tty.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        libc::pollfd { fd: wake.as_raw_fd(), events: libc::POLLIN, revents: 0 },
    ];
    let ms = timeout.as_millis().min(i32::MAX as u128) as libc::c_int;
    // SAFETY: `fds` is a live array of two pollfd structures.
    let r = unsafe { libc::poll(fds.as_mut_ptr(), 2, ms) };
    if r < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::Interrupted { Ok((false, false)) } else { Err(e) };
    }
    let ready = |f: &libc::pollfd| f.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0;
    Ok((ready(&fds[0]), ready(&fds[1])))
}

/// Wait until `fd` is readable, at most `timeout`: whether it is. `EINTR`
/// is an early return with `false`.
pub fn wait_readable(fd: BorrowedFd<'_>, timeout: std::time::Duration) -> io::Result<bool> {
    let mut p = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    let ms = timeout.as_millis().min(i32::MAX as u128) as libc::c_int;
    // SAFETY: `p` is one live pollfd structure.
    let r = unsafe { libc::poll(&mut p, 1, ms) };
    if r < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::Interrupted { Ok(false) } else { Err(e) };
    }
    Ok(p.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0)
}

/// Wait until `fd` is ready for `events` (`POLLIN` or `POLLOUT`) or `stop`
/// is readable, at most `timeout`: (fd ready or hung up, stop readable).
fn poll_two(fd: BorrowedFd<'_>, events: i16, stop: Option<BorrowedFd<'_>>, timeout: i32) -> io::Result<(bool, bool)> {
    let mut fds = [
        libc::pollfd { fd: fd.as_raw_fd(), events, revents: 0 },
        libc::pollfd { fd: stop.map_or(-1, |s| s.as_raw_fd()), events: libc::POLLIN, revents: 0 },
    ];
    // SAFETY: `fds` is a live array of two pollfd structures (a negative
    // descriptor is ignored by poll).
    let r = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) };
    if r < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::Interrupted { Ok((false, false)) } else { Err(e) };
    }
    let ready = fds[0].revents & (events | libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0;
    Ok((ready, fds[1].revents & libc::POLLIN != 0))
}

/// Why [`relay`] ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayEnd {
    /// `from` ended: end of file, or `EIO` (a PTY master whose slave is
    /// closed, a slave whose master is).
    Source,
    /// A write to `to` failed (its reader is gone).
    Sink,
    /// `stop` became readable.
    Stopped,
}

/// Copy bytes from `from` to `to` until one of [`RelayEnd`] happens,
/// waiting with `poll` (either descriptor may be nonblocking). Every byte
/// read is written before the next read. M9 Task 40 slice 6 (D655): a
/// pseudoconsole's relays between its pipes and its PTY's master, and
/// `minwine console-relay` between its terminal and a console's master.
pub fn relay(from: BorrowedFd<'_>, to: BorrowedFd<'_>, stop: Option<BorrowedFd<'_>>) -> io::Result<RelayEnd> {
    let mut buf = vec![0u8; 16 << 10];
    loop {
        let (ready, stopped) = poll_two(from, libc::POLLIN, stop, -1)?;
        if stopped {
            return Ok(RelayEnd::Stopped);
        }
        if !ready {
            continue;
        }
        // SAFETY: `buf` is a live, writable buffer of the length given.
        let n = unsafe { libc::read(from.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        if n == 0 {
            return Ok(RelayEnd::Source);
        }
        if n < 0 {
            let e = io::Error::last_os_error();
            match e.raw_os_error() {
                Some(libc::EINTR) | Some(libc::EAGAIN) => continue,
                Some(libc::EIO) => return Ok(RelayEnd::Source),
                _ => return Err(e),
            }
        }
        let mut done = 0usize;
        while done < n as usize {
            // SAFETY: the bytes `done..n` of `buf` are live and initialised.
            let w = unsafe { libc::write(to.as_raw_fd(), buf[done..].as_ptr().cast(), n as usize - done) };
            if w >= 0 {
                done += w as usize;
                continue;
            }
            let e = io::Error::last_os_error();
            match e.raw_os_error() {
                Some(libc::EINTR) => {}
                Some(libc::EAGAIN) => {
                    let (_, stopped) = poll_two(to, libc::POLLOUT, stop, -1)?;
                    if stopped {
                        return Ok(RelayEnd::Stopped);
                    }
                }
                _ => return Ok(RelayEnd::Sink),
            }
        }
    }
}

/// Open the descriptor `fd` of host process `pid` again (`/proc/<pid>/fd/
/// <fd>`), read-write, close-on-exec, never made a controlling terminal:
/// a new open file description of the same file. `AttachConsole` reopens
/// a family member's console record and terminal this way (D655 item 3).
pub fn open_proc_fd(pid: u32, fd: u32) -> io::Result<OwnedFd> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOCTTY)
        .open(format!("/proc/{pid}/fd/{fd}"))?;
    Ok(OwnedFd::from(f))
}

/// The terminal state the fatal paths put back (D652 item 1): a descriptor
/// of the terminal and the saved state, published for [`restore_armed`],
/// which a signal handler or the panic hook calls. One per process.
struct Armed {
    /// The descriptor (a duplicate this module owns), or -1.
    fd: std::sync::atomic::AtomicI32,
    state: std::cell::UnsafeCell<libc::termios>,
}

// SAFETY: `state` is written only by `arm_restore` under `ARMING`, while
// `fd` is -1 (no reader uses it then); readers load `fd` with Acquire after
// the writer's Release store.
unsafe impl Sync for Armed {}

static ARMED: Armed = Armed {
    fd: std::sync::atomic::AtomicI32::new(-1),
    // All zero until `arm_restore` writes it.
    state: std::cell::UnsafeCell::new(libc::termios {
        c_iflag: 0,
        c_oflag: 0,
        c_cflag: 0,
        c_lflag: 0,
        c_line: 0,
        c_cc: [0; libc::NCCS],
        c_ispeed: 0,
        c_ospeed: 0,
    }),
};
static ARMING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Arm the fatal paths of this process to put `saved` back on the terminal
/// `fd` (D652 item 1): [`restore_armed`], which the fatal signal path and
/// the panic hook call. A later call replaces the earlier one.
pub fn arm_restore(fd: BorrowedFd<'_>, saved: &Termios) -> io::Result<()> {
    let _g = ARMING.lock().unwrap_or_else(|p| p.into_inner());
    // SAFETY: F_DUPFD_CLOEXEC makes a new descriptor or fails.
    let dup = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 3) };
    if dup < 0 {
        return Err(io::Error::last_os_error());
    }
    let old = ARMED.fd.swap(-1, std::sync::atomic::Ordering::AcqRel);
    // SAFETY: `fd` is -1, so no reader uses `state`; ARMING keeps writers
    // apart.
    unsafe { *ARMED.state.get() = saved.0 };
    ARMED.fd.store(dup, std::sync::atomic::Ordering::Release);
    if old >= 0 {
        // SAFETY: `old` was this module's own duplicate.
        unsafe { libc::close(old) };
    }
    Ok(())
}

/// Disarm the fatal paths (the process detached, or restored the state
/// itself).
pub fn disarm_restore() {
    let _g = ARMING.lock().unwrap_or_else(|p| p.into_inner());
    let old = ARMED.fd.swap(-1, std::sync::atomic::Ordering::AcqRel);
    if old >= 0 {
        // SAFETY: `old` was this module's own duplicate.
        unsafe { libc::close(old) };
    }
}

/// Is a restore armed?
pub fn restore_is_armed() -> bool {
    ARMED.fd.load(std::sync::atomic::Ordering::Acquire) >= 0
}

/// Put the armed state back: one `tcsetattr`, async-signal-safe (POSIX
/// lists `tcsetattr`), no lock and no allocation. Nothing if none is armed.
pub fn restore_armed() {
    let fd = ARMED.fd.load(std::sync::atomic::Ordering::Acquire);
    if fd >= 0 {
        // SAFETY: `state` was published before `fd` (Release/Acquire), and
        // the kernel only reads it.
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, ARMED.state.get()) };
    }
}

/// `tcgetattr(fd)`.
pub fn tcgetattr(fd: BorrowedFd<'_>) -> io::Result<Termios> {
    // SAFETY: an all-zero `termios` is a valid value, overwritten below.
    let mut t: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: `t` is a live termios the kernel fills.
    if unsafe { libc::tcgetattr(fd.as_raw_fd(), &mut t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Termios(t))
}

/// `tcsetattr(fd, TCSANOW, t)`.
pub fn tcsetattr(fd: BorrowedFd<'_>, t: &Termios) -> io::Result<()> {
    // SAFETY: `t.0` is a valid termios the kernel only reads.
    if unsafe { libc::tcsetattr(fd.as_raw_fd(), libc::TCSANOW, &t.0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A terminal state put back when this guard drops: the state `fd` had
/// when [`SavedTermios::save`] ran. The descriptor is a duplicate the guard
/// owns.
#[derive(Debug)]
pub struct SavedTermios {
    fd: OwnedFd,
    saved: Termios,
}

impl SavedTermios {
    /// Save `fd`'s state now.
    pub fn save(fd: BorrowedFd<'_>) -> io::Result<SavedTermios> {
        let saved = tcgetattr(fd)?;
        Ok(SavedTermios { fd: fd.try_clone_to_owned()?, saved })
    }

    /// The state that will be restored.
    pub fn saved(&self) -> &Termios {
        &self.saved
    }

    /// Restore the saved state now (the drop does it again, harmlessly).
    pub fn restore(&self) -> io::Result<()> {
        tcsetattr(self.fd.as_fd(), &self.saved)
    }
}

impl Drop for SavedTermios {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

/// A terminal's window size in character cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WinSize {
    pub cols: u16,
    pub rows: u16,
}

/// `ioctl(fd, TIOCGWINSZ)`.
pub fn window_size(fd: BorrowedFd<'_>) -> io::Result<WinSize> {
    let mut w = libc::winsize { ws_row: 0, ws_col: 0, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: TIOCGWINSZ writes one `struct winsize` to the live `w`.
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCGWINSZ, &mut w) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(WinSize { cols: w.ws_col, rows: w.ws_row })
}

/// `ioctl(fd, TIOCSWINSZ)`: on a PTY's master, the size its slave reports
/// (and a `SIGWINCH` to the slave's foreground process group, if any).
pub fn set_window_size(fd: BorrowedFd<'_>, size: WinSize) -> io::Result<()> {
    let w = libc::winsize { ws_row: size.rows, ws_col: size.cols, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: TIOCSWINSZ reads one `struct winsize` from the live `w`.
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCSWINSZ, &w) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A pseudoterminal pair this process owns: the master and its slave, both
/// close-on-exec, the slave opened without becoming a controlling terminal.
#[derive(Debug)]
pub struct Pty {
    pub master: OwnedFd,
    pub slave: OwnedFd,
}

/// Open a new PTY pair (`posix_openpt`, `grantpt`, `unlockpt`, `ptsname_r`).
pub fn open_pty() -> io::Result<Pty> {
    // SAFETY: posix_openpt takes flags only and returns a new descriptor.
    let raw = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `raw` is a fresh descriptor nothing else owns.
    let master = unsafe { OwnedFd::from_raw_fd(raw) };
    // SAFETY: grantpt on the master this process owns.
    if unsafe { libc::grantpt(master.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: unlockpt on the master this process owns.
    if unsafe { libc::unlockpt(master.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut name = [0 as libc::c_char; 128];
    // SAFETY: `name` is a live buffer of the length given.
    let r = unsafe { libc::ptsname_r(master.as_raw_fd(), name.as_mut_ptr(), name.len()) };
    if r != 0 {
        return Err(io::Error::from_raw_os_error(r));
    }
    // SAFETY: ptsname_r NUL-terminated the name inside `name`.
    let path = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) };
    // SAFETY: `path` is a NUL-terminated string; open returns a new
    // descriptor or -1.
    let raw = unsafe { libc::open(path.as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `raw` is a fresh descriptor nothing else owns.
    let slave = unsafe { OwnedFd::from_raw_fd(raw) };
    Ok(Pty { master, slave })
}

/// A new open file description of the terminal `fd` refers to, read-write,
/// close-on-exec, never made a controlling terminal (through
/// `/proc/self/fd`). A console's own descriptor of its terminal: its
/// status flags are its own, not the inherited descriptor's.
pub fn reopen(fd: BorrowedFd<'_>) -> io::Result<OwnedFd> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOCTTY)
        .open(format!("/proc/self/fd/{}", fd.as_raw_fd()))?;
    Ok(OwnedFd::from(f))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn a_pty_slave_is_a_tty_and_a_pipe_is_not() {
        let p = open_pty().unwrap();
        assert!(isatty(p.slave.as_fd()));
        assert!(isatty(p.master.as_fd()), "a PTY master is a terminal too");
        let (r, _w) = rustix::pipe::pipe().unwrap();
        assert!(!isatty(r.as_fd()));
        let again = reopen(p.slave.as_fd()).unwrap();
        assert!(isatty(again.as_fd()));
        assert_eq!(device_id(again.as_fd()), device_id(p.slave.as_fd()));
        assert!(device_id(p.slave.as_fd()).is_some());
        assert_eq!(device_id(r.as_fd()), None);
        let other = open_pty().unwrap();
        assert_ne!(device_id(other.slave.as_fd()), device_id(p.slave.as_fd()));
    }

    /// The bytes are the fields at their offsets, and zero in the padding
    /// after `c_cc`; they read back as the same value.
    #[test]
    fn termios_bytes_are_its_fields_and_zero_padding() {
        use std::mem::offset_of;
        type T = libc::termios;
        let t = Termios::from_bytes(&[0xA5; TERMIOS_SIZE]);
        let b = t.to_bytes();
        let pad = offset_of!(T, c_cc) + libc::NCCS..offset_of!(T, c_ispeed);
        assert!(!pad.is_empty(), "x86-64 glibc's termios has padding after c_cc");
        for (i, &x) in b.iter().enumerate() {
            assert_eq!(x, if pad.contains(&i) { 0 } else { 0xA5 }, "byte {i}");
        }
        assert_eq!(Termios::from_bytes(&b), t);
        let p = open_pty().unwrap();
        let cooked = tcgetattr(p.slave.as_fd()).unwrap();
        assert_eq!(Termios::from_bytes(&cooked.to_bytes()), cooked);
        assert_ne!(cooked.raw_input(), cooked);
    }

    #[test]
    fn the_window_size_set_on_the_master_is_read_on_the_slave() {
        let p = open_pty().unwrap();
        set_window_size(p.master.as_fd(), WinSize { cols: 100, rows: 30 }).unwrap();
        assert_eq!(window_size(p.slave.as_fd()).unwrap(), WinSize { cols: 100, rows: 30 });
        set_window_size(p.master.as_fd(), WinSize { cols: 80, rows: 25 }).unwrap();
        assert_eq!(window_size(p.slave.as_fd()).unwrap(), WinSize { cols: 80, rows: 25 });
        let (r, _w) = rustix::pipe::pipe().unwrap();
        assert!(window_size(r.as_fd()).is_err());
    }

    #[test]
    fn termios_round_trips_through_bytes_and_is_restored_on_drop() {
        let p = open_pty().unwrap();
        let before = tcgetattr(p.slave.as_fd()).unwrap();
        assert!(before.canonical() && before.echo(), "a fresh PTY is cooked: {before:?}");
        assert_eq!(Termios::from_bytes(&before.to_bytes()), before);
        {
            let guard = SavedTermios::save(p.slave.as_fd()).unwrap();
            assert_eq!(guard.saved(), &before);
            tcsetattr(p.slave.as_fd(), &before.with_line_and_echo(false, false)).unwrap();
            let raw = tcgetattr(p.slave.as_fd()).unwrap();
            assert!(!raw.canonical() && !raw.echo());
        }
        assert_eq!(tcgetattr(p.slave.as_fd()).unwrap(), before, "the drop restored the state");
        let (r, _w) = rustix::pipe::pipe().unwrap();
        assert!(tcgetattr(r.as_fd()).is_err());
        assert!(SavedTermios::save(r.as_fd()).is_err());
    }

    #[test]
    fn raw_input_clears_the_line_discipline_and_keeps_output() {
        let p = open_pty().unwrap();
        let cooked = tcgetattr(p.slave.as_fd()).unwrap();
        let raw = cooked.raw_input();
        assert!(!raw.canonical() && !raw.echo() && !raw.signals());
        assert_eq!(raw.0.c_iflag & (libc::ICRNL | libc::INLCR | libc::IGNCR | libc::ISTRIP | libc::IXON), 0);
        assert_eq!(raw.0.c_lflag & (libc::ECHONL | libc::IEXTEN), 0);
        assert_eq!((raw.0.c_cc[libc::VMIN], raw.0.c_cc[libc::VTIME]), (1, 0));
        assert_eq!(raw.0.c_oflag, cooked.0.c_oflag, "output flags are slice 4's");
        assert!(cooked.output_processing() && cooked.output_returns(), "a fresh PTY returns at a line feed");
        let out = cooked.raw_output();
        assert!(!out.output_processing() && !out.output_returns());
        assert_eq!(out.0.c_lflag, cooked.0.c_lflag, "the input side stays");
        tcsetattr(p.slave.as_fd(), &raw).unwrap();
        let mut master = std::fs::File::from(p.master.try_clone().unwrap());
        master.write_all(b"a\r\x03").unwrap();
        let fd = p.slave.as_fd();
        let t = std::time::Instant::now();
        while pending_bytes(fd).unwrap() < 3 && t.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let wake = crate::notify::eventfd().unwrap();
        let (tty, woke) = poll_input(fd, wake.as_fd(), std::time::Duration::from_secs(1)).unwrap();
        assert!(tty && !woke);
        let mut buf = [0u8; 8];
        assert_eq!(read(fd, &mut buf).unwrap(), 3);
        assert_eq!(&buf[..3], b"a\r\x03", "no CR mapping, no signal");
        master.write_all(b"zz").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        flush_input(fd).unwrap();
        assert_eq!(pending_bytes(fd).unwrap(), 0);
        crate::notify::signal(&wake).unwrap();
        let (tty, woke) = poll_input(fd, wake.as_fd(), std::time::Duration::from_secs(1)).unwrap();
        assert!(!tty && woke);
    }

    /// Executed only in an isolated subprocess by the test below: arms the
    /// restore of its stdin (a PTY's slave), puts it in raw input mode and
    /// dies by a fault (or a panic) through the fatal paths.
    #[test]
    fn tty_crash_child() {
        let Ok(mode) = std::env::var("MINWINE_TTY_CRASH_TEST") else { return };
        // SAFETY: descriptor 0 is the PTY's slave the parent passed, open
        // for this whole subprocess.
        let fd = unsafe { BorrowedFd::borrow_raw(0) };
        let saved = tcgetattr(fd).unwrap();
        arm_restore(fd, &saved).unwrap();
        tcsetattr(fd, &saved.raw_input()).unwrap();
        crate::terminal::initialize(None).unwrap();
        match mode.as_str() {
            "fault" => {
                let _stack = crate::signals::install_fault_handlers().unwrap();
                // SAFETY: an intentional fatal host instruction in an
                // isolated subprocess, with the fault handler installed.
                unsafe { core::arch::asm!("ud2", options(noreturn)) }
            }
            _ => panic!("a host panic with the terminal in raw mode"),
        }
    }

    #[test]
    fn a_crash_puts_the_armed_terminal_state_back() {
        use std::process::{Command, Stdio};
        for mode in ["fault", "panic"] {
            let p = open_pty().unwrap();
            let cooked = tcgetattr(p.slave.as_fd()).unwrap();
            let forks = crate::test_forks::spawning();
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "tty::tests::tty_crash_child", "--nocapture"])
                .env("MINWINE_TTY_CRASH_TEST", mode)
                .stdin(Stdio::from(p.slave.try_clone().unwrap()))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            drop(forks);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            let status = loop {
                if let Some(s) = child.try_wait().unwrap() {
                    break s;
                }
                if std::time::Instant::now() >= deadline {
                    child.kill().unwrap();
                    child.wait().unwrap();
                    panic!("crash child stalled: {mode}");
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            };
            assert!(!status.success(), "{mode}: the child died");
            assert_eq!(tcgetattr(p.slave.as_fd()).unwrap(), cooked, "{mode}: the saved state is back");
        }
        // Arming and disarming in this process.
        let p = open_pty().unwrap();
        let cooked = tcgetattr(p.slave.as_fd()).unwrap();
        arm_restore(p.slave.as_fd(), &cooked).unwrap();
        assert!(restore_is_armed());
        tcsetattr(p.slave.as_fd(), &cooked.raw_input()).unwrap();
        restore_armed();
        assert_eq!(tcgetattr(p.slave.as_fd()).unwrap(), cooked);
        disarm_restore();
        assert!(!restore_is_armed());
        restore_armed();
    }

    #[test]
    fn sigwinch_signals_the_watched_eventfd() {
        let e = crate::notify::eventfd().unwrap();
        crate::signals::watch_window_size(e.as_fd()).unwrap();
        // SAFETY: raise only delivers SIGWINCH to this thread, whose handler
        // writes the eventfd.
        unsafe { libc::raise(libc::SIGWINCH) };
        assert_eq!(crate::notify::drain(&e).unwrap(), 1);
    }

    /// Executed only in an isolated subprocess by the test below (its
    /// SIGINT and SIGHUP handlers stay installed): the control signals
    /// note which came and signal the watched eventfd (D654 item 3).
    #[test]
    fn control_signals_child() {
        let Ok(_) = std::env::var("MINWINE_CONTROL_SIGNALS_TEST") else { return };
        let e = crate::notify::eventfd().unwrap();
        assert_eq!(crate::signals::take_control_signals(), Default::default());
        crate::signals::watch_control(e.as_fd()).unwrap();
        // SAFETY: raise only delivers the signal to this thread, whose
        // handler notes it and writes the eventfd.
        unsafe { libc::raise(libc::SIGINT) };
        assert_eq!(crate::notify::drain(&e).unwrap(), 1);
        let s = crate::signals::take_control_signals();
        assert!(s.interrupt && !s.hangup);
        // SAFETY: as above.
        unsafe { libc::raise(libc::SIGHUP) };
        // SAFETY: as above.
        unsafe { libc::raise(libc::SIGINT) };
        assert_eq!(crate::notify::drain(&e).unwrap(), 2);
        let s = crate::signals::take_control_signals();
        assert!(s.interrupt && s.hangup);
        assert_eq!(crate::signals::take_control_signals(), Default::default(), "taken once");
        std::process::exit(42);
    }

    #[test]
    fn control_signals_signal_the_watched_eventfd() {
        use std::process::{Command, Stdio};
        let forks = crate::test_forks::spawning();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tty::tests::control_signals_child", "--nocapture"])
            .env("MINWINE_CONTROL_SIGNALS_TEST", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        drop(forks);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("control signals child stalled");
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(status.code(), Some(42), "the child caught both signals and lived");
    }

    #[test]
    fn bytes_cross_the_pair() {
        let p = open_pty().unwrap();
        tcsetattr(p.slave.as_fd(), &tcgetattr(p.slave.as_fd()).unwrap().with_line_and_echo(false, false)).unwrap();
        let mut slave = std::fs::File::from(p.slave.try_clone().unwrap());
        let mut master = std::fs::File::from(p.master.try_clone().unwrap());
        slave.write_all(b"\x1b]0;t\x07").unwrap();
        let mut buf = [0u8; 16];
        let n = master.read(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"\x1b]0;t\x07");
        master.write_all(b"k").unwrap();
        let n = slave.read(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"k");
    }

    #[test]
    fn a_relay_copies_until_its_source_ends_or_it_is_stopped() {
        // A nonblocking socket to a pipe: everything crosses, then the
        // source's end ends the relay.
        let (a, b) = std::os::unix::net::UnixStream::pair().unwrap();
        b.set_nonblocking(true).unwrap();
        let (r, w) = std::io::pipe().unwrap();
        let mut a = a;
        a.write_all(b"hello").unwrap();
        drop(a);
        assert_eq!(relay(b.as_fd(), w.as_fd(), None).unwrap(), RelayEnd::Source);
        drop(w);
        let mut got = Vec::new();
        let mut r = r;
        r.read_to_end(&mut got).unwrap();
        assert_eq!(got, b"hello");
        // A stop ends a relay with nothing to copy.
        let (_a, b) = std::os::unix::net::UnixStream::pair().unwrap();
        let (_r, w) = std::io::pipe().unwrap();
        let stop = crate::notify::wake_eventfd().unwrap();
        let t = std::thread::spawn({
            let stop = stop.try_clone().unwrap();
            move || relay(b.as_fd(), w.as_fd(), Some(stop.as_fd())).unwrap()
        });
        std::thread::sleep(std::time::Duration::from_millis(20));
        crate::notify::signal(&stop).unwrap();
        assert_eq!(t.join().unwrap(), RelayEnd::Stopped);
        // A PTY master whose slave is closed ends with EIO: the source.
        let p = open_pty().unwrap();
        let (_r, w) = std::io::pipe().unwrap();
        drop(p.slave);
        assert_eq!(relay(p.master.as_fd(), w.as_fd(), None).unwrap(), RelayEnd::Source);
    }

    #[test]
    fn a_descriptor_reopens_through_proc() {
        let p = open_pty().unwrap();
        let again = open_proc_fd(std::process::id(), p.slave.as_raw_fd() as u32).unwrap();
        assert_eq!(device_id(again.as_fd()), device_id(p.slave.as_fd()));
        assert!(open_proc_fd(std::process::id(), 0x7FFF_FFF0).is_err());
    }
}
