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

impl PartialEq for Termios {
    fn eq(&self, other: &Self) -> bool {
        self.to_bytes() == other.to_bytes()
    }
}

impl Eq for Termios {}

/// The size of [`Termios::to_bytes`]'s answer: `sizeof(struct termios)`
/// on x86-64 glibc.
pub const TERMIOS_SIZE: usize = std::mem::size_of::<libc::termios>();

impl Termios {
    /// The structure's bytes, for a record another process reads back with
    /// [`Termios::from_bytes`].
    pub fn to_bytes(&self) -> [u8; TERMIOS_SIZE] {
        let mut out = [0u8; TERMIOS_SIZE];
        // SAFETY: `libc::termios` is a plain C struct of integers (no
        // padding with indeterminate contents is read as anything but
        // bytes); `out` is exactly its size and does not overlap it.
        unsafe { std::ptr::copy_nonoverlapping((&raw const self.0).cast::<u8>(), out.as_mut_ptr(), TERMIOS_SIZE) };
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
    /// test, or a later slice's raw input (D652), asks for.
    pub fn with_line_and_echo(mut self, line: bool, echo: bool) -> Termios {
        let set = |flags: &mut libc::tcflag_t, bit: libc::tcflag_t, on: bool| {
            if on { *flags |= bit } else { *flags &= !bit }
        };
        set(&mut self.0.c_lflag, libc::ICANON, line);
        set(&mut self.0.c_lflag, libc::ECHO, echo);
        self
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
}
