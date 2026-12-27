//! Host terminals as serial ports (D1305): the open and its checks, the line
//! settings, the flow control, the modem lines and the queues.
//!
//! Any terminal that is nobody's may be a port: a UART, a USB adapter, a
//! pseudoterminal. [`open`] refuses the user's own ones. Nothing here opens a
//! device by itself: the caller has the descriptor that found it. The tests use
//! pseudoterminals they make, never a device of the host.

use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::sync::{Mutex, PoisonError};

use rustix::fs::FileType;
use rustix::termios::{
    self as t, Action, ControlModes, InputModes, LocalModes, OptionalActions, OutputModes, QueueSelector,
    SpecialCodeIndex,
};

/// A terminal's major numbers that are never a port: the virtual consoles
/// (`/dev/ttyN`, minors below 64; the ones above are the UARTs), and `/dev/tty`,
/// `/dev/console` and `/dev/ptmx`.
const TTY_MAJOR: u32 = 4;
const FIRST_UART: u32 = 64;
const TTYAUX_MAJOR: u32 = 5;

/// `POLLIN` and `POLLOUT`, for the executor.
pub const POLLIN: u32 = libc::POLLIN as u32;
pub const POLLOUT: u32 = libc::POLLOUT as u32;

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

/// The controlling terminals of the processes there are, as `st_rdev`.
fn controlling() -> Vec<u64> {
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    let mut out: Vec<u64> = dir
        .flatten()
        .filter(|e| e.file_name().as_encoded_bytes().iter().all(u8::is_ascii_digit))
        .filter_map(|e| std::fs::read(e.path().join("stat")).ok())
        .filter_map(|s| tty_nr(&s))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// `tty_nr` of a `/proc/<pid>/stat` line, as `st_rdev`: the fifth field after the
/// name, which is in parentheses and may hold anything.
fn tty_nr(stat: &[u8]) -> Option<u64> {
    let after = stat.iter().rposition(|&b| b == b')')? + 1;
    let field = std::str::from_utf8(&stat[after..]).ok()?.split_ascii_whitespace().nth(4)?;
    let n = field.parse::<i32>().ok()? as u32;
    (n != 0).then(|| rustix::fs::makedev((n >> 8) & 0xFFF, (n & 0xFF) | ((n >> 12) & 0xFFF00)))
}

/// Is `fd` a terminal a program may have as a port? Not a virtual console or one
/// of the kernel's special ones, not a terminal this process has as a standard
/// stream, and not the controlling terminal of any process: a shell's window, a
/// login's line.
fn is_port(fd: BorrowedFd<'_>) -> bool {
    let Ok(st) = rustix::fs::fstat(fd) else { return false };
    if FileType::from_raw_mode(st.st_mode) != FileType::CharacterDevice || !t::isatty(fd) {
        return false;
    }
    let (major, minor) = (rustix::fs::major(st.st_rdev), rustix::fs::minor(st.st_rdev));
    if major == TTYAUX_MAJOR || major == TTY_MAJOR && minor < FIRST_UART {
        return false;
    }
    let ours = [rustix::stdio::stdin(), rustix::stdio::stdout(), rustix::stdio::stderr()];
    let ours = ours.iter().any(|fd| crate::tty::device_id(fd.as_fd()) == Some(st.st_rdev));
    !ours && !controlling().contains(&st.st_rdev)
}

/// The port `probe` found (a descriptor of it opened to look at it), opened for a
/// program: read-write if it writes, never waiting and never made a controlling
/// terminal, and then nobody else's to open. `PermissionDenied` for anything that
/// is not a terminal or is one [`is_port`] refuses, `ResourceBusy` for one that is
/// taken.
pub fn open(probe: BorrowedFd<'_>, write: bool) -> io::Result<OwnedFd> {
    use std::os::unix::fs::OpenOptionsExt;
    if !is_port(probe) {
        return Err(denied());
    }
    let flags = rustix::fs::OFlags::NOCTTY | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::CLOEXEC;
    // The same device, whatever its name leads to by now.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(write)
        .custom_flags(flags.bits() as i32)
        .open(format!("/proc/self/fd/{}", probe.as_raw_fd()))?;
    let fd = OwnedFd::from(file);
    if !is_port(fd.as_fd()) {
        return Err(denied());
    }
    exclusive(&fd)?;
    Ok(fd)
}

/// Make `fd`'s device this process's alone, `ResourceBusy` if another minwine has
/// it: by a lock, which ends with the process however it ends. A device of the
/// host's is closed to every other program too. A pseudoterminal is not: that
/// would outlive a killed process for as long as the other end is open.
fn exclusive(fd: &OwnedFd) -> io::Result<()> {
    rustix::fs::flock(fd, rustix::fs::FlockOperation::NonBlockingLockExclusive).map_err(|e| match e {
        rustix::io::Errno::WOULDBLOCK => rustix::io::Errno::BUSY,
        e => e,
    })?;
    if !is_pseudoterminal(rustix::fs::fstat(fd)?.st_rdev) {
        t::ioctl_tiocexcl(fd)?;
    }
    Ok(())
}

/// The parity bit of a character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parity {
    None,
    Odd,
    Even,
    Mark,
    Space,
}

/// A line's characters: `data` bits (5 to 8), the parity, and one stop bit or
/// two. Two with 5 data bits are one and a half, which is all a UART has there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub data: u8,
    pub parity: Parity,
    pub two_stops: bool,
}

/// What stops the sender: the CTS and RTS lines, which the host has only
/// together, and the XON and XOFF characters in each direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flow {
    pub lines: bool,
    pub output: bool,
    pub input: bool,
    pub xon: u8,
    pub xoff: u8,
}

/// A device's settings: what [`settings`] gave, changed, for [`apply`].
#[derive(Clone)]
pub struct Settings(t::Termios);

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings").field("baud", &self.baud()).field("line", &self.line()).finish_non_exhaustive()
    }
}

impl Settings {
    pub fn baud(&self) -> u32 {
        self.0.output_speed()
    }

    pub fn set_baud(&mut self, baud: u32) -> io::Result<()> {
        Ok(self.0.set_speed(baud)?)
    }

    pub fn line(&self) -> Line {
        let c = self.0.control_modes;
        let data = match c & ControlModes::CSIZE {
            ControlModes::CS5 => 5,
            ControlModes::CS6 => 6,
            ControlModes::CS7 => 7,
            _ => 8,
        };
        let (odd, stick) = (c.contains(ControlModes::PARODD), c.contains(ControlModes::CMSPAR));
        let parity = match (c.contains(ControlModes::PARENB), stick, odd) {
            (false, ..) => Parity::None,
            (true, false, true) => Parity::Odd,
            (true, false, false) => Parity::Even,
            (true, true, true) => Parity::Mark,
            (true, true, false) => Parity::Space,
        };
        Line { data, parity, two_stops: c.contains(ControlModes::CSTOPB) }
    }

    pub fn set_line(&mut self, l: Line) {
        let size = match l.data {
            5 => ControlModes::CS5,
            6 => ControlModes::CS6,
            7 => ControlModes::CS7,
            _ => ControlModes::CS8,
        };
        let c = &mut self.0.control_modes;
        c.remove(ControlModes::CSIZE);
        c.insert(size);
        c.set(ControlModes::CSTOPB, l.two_stops);
        c.set(ControlModes::PARENB, l.parity != Parity::None);
        c.set(ControlModes::PARODD, matches!(l.parity, Parity::Odd | Parity::Mark));
        c.set(ControlModes::CMSPAR, matches!(l.parity, Parity::Mark | Parity::Space));
        self.0.input_modes.set(InputModes::INPCK, l.parity != Parity::None);
    }

    pub fn flow(&self) -> Flow {
        let i = self.0.input_modes;
        Flow {
            lines: self.0.control_modes.contains(ControlModes::CRTSCTS),
            output: i.contains(InputModes::IXON),
            input: i.contains(InputModes::IXOFF),
            xon: self.0.special_codes[SpecialCodeIndex::VSTART],
            xoff: self.0.special_codes[SpecialCodeIndex::VSTOP],
        }
    }

    pub fn set_flow(&mut self, f: Flow) {
        self.0.control_modes.set(ControlModes::CRTSCTS, f.lines);
        self.0.input_modes.set(InputModes::IXON, f.output);
        self.0.input_modes.set(InputModes::IXOFF, f.input);
        self.0.special_codes[SpecialCodeIndex::VSTART] = f.xon;
        self.0.special_codes[SpecialCodeIndex::VSTOP] = f.xoff;
    }

    /// Bytes as they come and go: no line editing, no echo, no signals, nothing
    /// translated, a break and a bad character read as what the device makes of
    /// them, the modem's lines not a condition to talk, and a read that finds
    /// nothing says so.
    fn raw(mut self) -> Settings {
        let s = &mut self.0;
        s.input_modes -= InputModes::IGNBRK
            | InputModes::BRKINT
            | InputModes::PARMRK
            | InputModes::ISTRIP
            | InputModes::INLCR
            | InputModes::IGNCR
            | InputModes::ICRNL
            | InputModes::IUCLC
            | InputModes::IXANY
            | InputModes::IMAXBEL
            | InputModes::IUTF8;
        s.output_modes -= OutputModes::OPOST;
        s.local_modes -=
            LocalModes::ECHO | LocalModes::ECHONL | LocalModes::ICANON | LocalModes::ISIG | LocalModes::IEXTEN;
        s.control_modes |= ControlModes::CREAD | ControlModes::CLOCAL;
        s.special_codes[SpecialCodeIndex::VMIN] = 1;
        s.special_codes[SpecialCodeIndex::VTIME] = 0;
        self
    }
}

/// The settings of `fd` now.
pub fn settings(fd: BorrowedFd<'_>) -> io::Result<Settings> {
    Ok(Settings(t::tcgetattr(fd)?))
}

/// Give `fd` the settings. A device takes what it can do of them and says
/// nothing of the rest, so what it has afterwards is compared: `InvalidInput`,
/// with the old settings back, if the speed (within 2 %, as a divisor rounds),
/// the characters or the flow control are not the ones asked for.
pub fn apply(fd: BorrowedFd<'_>, new: &Settings) -> io::Result<()> {
    let old = settings(fd)?;
    t::tcsetattr(fd, OptionalActions::Now, &new.0)?;
    let now = settings(fd)?;
    let near = now.baud().abs_diff(new.baud()) <= new.baud() / 50;
    if near && now.line() == new.line() && now.flow() == new.flow() {
        return Ok(());
    }
    t::tcsetattr(fd, OptionalActions::Now, &old.0)?;
    Err(io::ErrorKind::InvalidInput.into())
}

/// The ports whose settings are to be put back, for [`restore_all`].
static OPEN: Mutex<Vec<(u64, OwnedFd, Settings)>> = Mutex::new(Vec::new());

/// A port's settings before a program had it, which come back when this drops, or
/// at the process's end ([`restore_all`]); it is then anybody's to open again.
#[derive(Debug)]
pub struct Saved(u64);

fn release(fd: &OwnedFd, saved: &Settings) {
    // What the program wrote is still on its way out; its settings go with it.
    let _ = t::tcsetattr(fd, OptionalActions::Now, &saved.0);
    let _ = t::ioctl_tiocnxcl(fd);
    let _ = rustix::fs::flock(fd, rustix::fs::FlockOperation::Unlock);
}

impl Saved {
    /// Keep `fd`'s settings and make it a port ([`Settings::raw`]).
    pub fn take(fd: BorrowedFd<'_>) -> io::Result<Saved> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let saved = settings(fd)?;
        let own = fd.try_clone_to_owned()?;
        let mut raw = saved.clone().raw();
        raw.set_flow(Flow { lines: false, output: false, input: false, ..saved.flow() });
        if let Err(e) = t::tcsetattr(fd, OptionalActions::Now, &raw.0) {
            release(&own, &saved);
            return Err(e.into());
        }
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        OPEN.lock().unwrap_or_else(PoisonError::into_inner).push((n, own, saved));
        Ok(Saved(n))
    }
}

impl Drop for Saved {
    fn drop(&mut self) {
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(i) = open.iter().position(|o| o.0 == self.0) {
            let (_, fd, saved) = open.swap_remove(i);
            release(&fd, &saved);
        }
    }
}

/// The process ends: every port it still has gets its settings back.
pub fn restore_all() {
    for (_, fd, saved) in OPEN.lock().unwrap_or_else(PoisonError::into_inner).drain(..) {
        release(&fd, &saved);
    }
}

/// How many bytes were written that the device has not sent.
pub fn unsent(fd: BorrowedFd<'_>) -> io::Result<u32> {
    let mut n: libc::c_int = 0;
    // SAFETY: TIOCOUTQ stores one int at the pointer, a live local's.
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCOUTQ, &raw mut n) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(u32::try_from(n).unwrap_or(0))
}

/// Discard what was received and not read, or written and not sent.
pub fn flush(fd: BorrowedFd<'_>, input: bool, output: bool) -> io::Result<()> {
    let queue = match (input, output) {
        (true, true) => QueueSelector::IOFlush,
        (true, false) => QueueSelector::IFlush,
        (false, true) => QueueSelector::OFlush,
        (false, false) => return Ok(()),
    };
    Ok(t::tcflush(fd, queue)?)
}

/// Stop sending, or go on, as if the other side had asked with XOFF or XON.
pub fn hold_output(fd: BorrowedFd<'_>, hold: bool) -> io::Result<()> {
    Ok(t::tcflow(fd, if hold { Action::OOff } else { Action::OOn })?)
}

/// The modem lines (`TIOCM_*`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    pub cts: bool,
    pub dsr: bool,
    pub ring: bool,
    pub carrier: bool,
    pub dtr: bool,
    pub rts: bool,
}

/// The modem lines now; an error from a device without any.
pub fn lines(fd: BorrowedFd<'_>) -> io::Result<Lines> {
    let mut n: libc::c_int = 0;
    // SAFETY: TIOCMGET stores one int at the pointer, a live local's.
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCMGET, &raw mut n) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let is = |bit| n & bit != 0;
    Ok(Lines {
        cts: is(libc::TIOCM_CTS),
        dsr: is(libc::TIOCM_DSR),
        ring: is(libc::TIOCM_RI),
        carrier: is(libc::TIOCM_CAR),
        dtr: is(libc::TIOCM_DTR),
        rts: is(libc::TIOCM_RTS),
    })
}

/// One of the two lines this side drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drive {
    Dtr,
    Rts,
}

/// Raise or lower a line.
pub fn drive(fd: BorrowedFd<'_>, line: Drive, on: bool) -> io::Result<()> {
    let bits: libc::c_int = match line {
        Drive::Dtr => libc::TIOCM_DTR,
        Drive::Rts => libc::TIOCM_RTS,
    };
    let request = if on { libc::TIOCMBIS } else { libc::TIOCMBIC };
    // SAFETY: TIOCMBIS and TIOCMBIC read one int at the pointer, a live local's.
    if unsafe { libc::ioctl(fd.as_raw_fd(), request, &raw const bits) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The majors of the pseudoterminals' slaves (`UNIX98_PTY_SLAVE_MAJOR`).
const PTY_MAJORS: std::ops::Range<u32> = 136..144;

/// Is the device with this `st_rdev` a pseudoterminal's slave?
pub fn is_pseudoterminal(rdev: u64) -> bool {
    PTY_MAJORS.contains(&rustix::fs::major(rdev))
}

/// Hold the line in a break, or end it; `Unsupported` for a pseudoterminal,
/// which has no line and whose driver says yes to it without doing anything.
pub fn set_break(fd: BorrowedFd<'_>, on: bool) -> io::Result<()> {
    if is_pseudoterminal(rustix::fs::fstat(fd)?.st_rdev) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let request = if on { libc::TIOCSBRK } else { libc::TIOCCBRK };
    // SAFETY: TIOCSBRK and TIOCCBRK take no argument.
    if unsafe { libc::ioctl(fd.as_raw_fd(), request) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// What went wrong on the line since the device is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Errors {
    pub framing: u32,
    pub overrun: u32,
    pub parity: u32,
    pub breaks: u32,
    pub queue_overrun: u32,
}

/// The kernel's `struct serial_icounter_struct`, all ints.
#[repr(C)]
#[derive(Default)]
struct Counters {
    /// `cts`, `dsr`, `rng`, `dcd`, `rx`, `tx`, `frame`, `overrun`, `parity`,
    /// `brk`, `buf_overrun`.
    counts: [libc::c_int; 11],
    reserved: [libc::c_int; 9],
}

/// The device's error counts (`TIOCGICOUNT`); an error from one that keeps none.
pub fn errors(fd: BorrowedFd<'_>) -> io::Result<Errors> {
    let mut c = Counters::default();
    // SAFETY: TIOCGICOUNT stores one serial_icounter_struct at the pointer, a
    // live local's of that layout.
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCGICOUNT, &raw mut c) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let n = |i: usize| c.counts[i] as u32;
    Ok(Errors { framing: n(6), overrun: n(7), parity: n(8), breaks: n(9), queue_overrun: n(10) })
}

/// Wait until one of `events` ([`POLLIN`], [`POLLOUT`]) is there, at most
/// `timeout`; an early return is one of the waits a caller repeats.
pub fn wait(fd: BorrowedFd<'_>, events: u32, timeout: Option<std::time::Duration>) {
    use rustix::event::{PollFd, PollFlags};
    let at = timeout.and_then(|d| rustix::time::Timespec::try_from(d).ok());
    let flags = PollFlags::from_bits_truncate(events as u16);
    let _ = rustix::event::poll(&mut [PollFd::from_borrowed_fd(fd, flags)], at.as_ref());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tty::{Pty, open_pty, tcgetattr};

    fn port(p: &Pty) -> OwnedFd {
        open(p.slave.as_fd(), true).unwrap()
    }

    #[test]
    fn a_stat_line_gives_the_controlling_terminal() {
        let line = |tty: &str| format!("7 (a ) 1 2 (b) S 1 7 7 {tty} 7 0 0").into_bytes();
        assert_eq!(tty_nr(&line("34823")), Some(rustix::fs::makedev(136, 7)));
        assert_eq!(tty_nr(&line("1025")), Some(rustix::fs::makedev(4, 1)));
        // Minor 300 of a pseudoterminal: its upper bits are above the major's.
        assert_eq!(tty_nr(&line("1083436")), Some(rustix::fs::makedev(136, 300)));
        assert_eq!(tty_nr(&line("0")), None);
        assert_eq!(tty_nr(b"7 (x) S"), None);
        assert_eq!(tty_nr(b""), None);
    }

    /// A pseudoterminal no process has as its own is a port, and then nobody
    /// else's until it is released.
    #[test]
    fn a_free_terminal_opens_once() {
        let p = open_pty().unwrap();
        let first = port(&p);
        let saved = Saved::take(first.as_fd()).unwrap();
        let again = open(p.slave.as_fd(), true).unwrap_err();
        assert_eq!(again.raw_os_error(), Some(libc::EBUSY));
        drop(saved);
        drop(first);
        port(&p);
    }

    /// As by a process that was killed: nothing released it, and the other end
    /// is still there.
    #[test]
    fn a_port_nobody_released_is_free_once_it_is_closed() {
        let p = open_pty().unwrap();
        drop(port(&p));
        port(&p);
    }

    #[test]
    fn what_is_no_port_is_refused() {
        let refused = |fd: BorrowedFd<'_>| open(fd, false).unwrap_err().kind() == io::ErrorKind::PermissionDenied;
        let null = std::fs::File::open("/dev/null").unwrap();
        assert!(refused(null.as_fd()));
        let (r, _w) = rustix::pipe::pipe().unwrap();
        assert!(refused(r.as_fd()));
        // `/dev/ptmx`, a master.
        let p = open_pty().unwrap();
        assert!(refused(p.master.as_fd()));
    }

    /// A terminal that is some process's controlling one, as a shell's window is.
    #[test]
    fn a_terminal_in_use_is_refused() {
        use std::os::unix::process::CommandExt;
        let p = open_pty().unwrap();
        let mut c = std::process::Command::new("sleep");
        c.arg("30").stdin(p.slave.try_clone().unwrap());
        c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        // SAFETY: the two calls between fork and exec are system calls without
        // locks or allocation.
        unsafe {
            c.pre_exec(|| {
                rustix::process::setsid()?;
                Ok(rustix::process::ioctl_tiocsctty(rustix::stdio::stdin())?)
            })
        };
        let forks = crate::test_forks::spawning();
        let mut child = c.spawn().unwrap();
        drop(forks);
        let r = open(p.slave.as_fd(), true).map_err(|e| e.kind());
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(r.unwrap_err(), io::ErrorKind::PermissionDenied);
        port(&p);
    }

    #[test]
    fn the_settings_come_back() {
        let p = open_pty().unwrap();
        let before = tcgetattr(p.slave.as_fd()).unwrap();
        let fd = port(&p);
        let saved = Saved::take(fd.as_fd()).unwrap();
        let raw = tcgetattr(p.slave.as_fd()).unwrap();
        assert!(!raw.canonical() && !raw.echo() && !raw.signals() && !raw.output_processing());
        drop(saved);
        assert_eq!(tcgetattr(p.slave.as_fd()).unwrap(), before);
    }

    #[test]
    fn a_device_that_does_not_take_a_setting_says_so() {
        let p = open_pty().unwrap();
        let fd = port(&p);
        let _saved = Saved::take(fd.as_fd()).unwrap();
        let mut s = settings(fd.as_fd()).unwrap();
        s.set_baud(250_000).unwrap();
        let flow = Flow { lines: true, output: true, input: true, xon: 0x11, xoff: 0x13 };
        s.set_flow(flow);
        apply(fd.as_fd(), &s).unwrap();
        let now = settings(fd.as_fd()).unwrap();
        assert_eq!((now.baud(), now.flow()), (250_000, flow));
        // A pseudoterminal has 8 bits and no parity.
        let mut bad = now.clone();
        bad.set_line(Line { data: 7, parity: Parity::Even, two_stops: false });
        bad.set_baud(300).unwrap();
        assert_eq!(apply(fd.as_fd(), &bad).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(settings(fd.as_fd()).unwrap().baud(), 250_000);
    }

    #[test]
    fn a_line_reads_back() {
        let p = open_pty().unwrap();
        let mut s = settings(p.slave.as_fd()).unwrap();
        for data in 5..=8 {
            for parity in [Parity::None, Parity::Odd, Parity::Even, Parity::Mark, Parity::Space] {
                for two_stops in [false, true] {
                    let l = Line { data, parity, two_stops };
                    s.set_line(l);
                    assert_eq!(s.line(), l);
                }
            }
        }
    }

    /// What a pseudoterminal has not is an error, never a value.
    #[test]
    fn a_pseudoterminal_has_no_modem() {
        let p = open_pty().unwrap();
        let fd = p.slave.as_fd();
        assert!(lines(fd).is_err());
        assert!(drive(fd, Drive::Dtr, true).is_err());
        assert!(errors(fd).is_err());
        assert_eq!(set_break(fd, true).unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(unsent(fd).unwrap(), 0);
        flush(fd, true, true).unwrap();
        hold_output(fd, true).unwrap();
        hold_output(fd, false).unwrap();
    }
}
