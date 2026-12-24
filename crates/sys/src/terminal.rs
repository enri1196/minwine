//! One-run CLI terminal selection and bounded full-status publication (D94).
//!
//! The optional inherited fd must be a writable, nonblocking pipe/FIFO,
//! numbered >= 3. We retain a CLOEXEC duplicate until process exit and never
//! change the caller's open-file-description flags. One 16-byte write (below
//! PIPE_BUF) either publishes the entire record or fails without waiting.
//!
//! Descriptor calls go through `rustix`; ignoring `SIGPIPE` and `_exit` are
//! glibc's, through `libc` (D724).

use std::fmt::{self, Write as _};
use std::io;
use std::os::fd::{BorrowedFd, IntoRawFd};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};

use nt_types::abi::Plain;
use rustix::fs::OFlags;

nt_types::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// Version 1 of the record: `MWST`, u16 version, u16 size, u32 kind,
    /// u32 NTSTATUS; all integers little-endian. A record describes the
    /// first terminal winner. Written and parsed as bytes, never viewed in
    /// place.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Record {
        magic: [u8; 4] = 0,
        version: u16 = 4,
        size: u16 = 6,
        kind: u32 = 8,
        status: u32 = 12,
    }
}

/// The record's size, which it also states.
pub const RECORD_SIZE: usize = Record::SIZE;

impl Record {
    const MAGIC: [u8; 4] = *b"MWST";
    const VERSION: u16 = 1;

    const fn new(kind: u32, status: u32) -> Record {
        Record { magic: Record::MAGIC, version: Record::VERSION, size: RECORD_SIZE as u16, kind, status }
    }

    /// Exactly one valid record (D94's validation: length, magic, version,
    /// size, kind 1 to 4).
    fn parse(bytes: &[u8]) -> Option<Record> {
        let r = Record::read_from(bytes).filter(|_| bytes.len() == RECORD_SIZE)?;
        let valid = r.magic == Record::MAGIC
            && r.version == Record::VERSION
            && usize::from(r.size) == RECORD_SIZE
            && (1..=4).contains(&r.kind);
        valid.then_some(r)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    Guest = 1,
    Fault = 2,
    Panic = 3,
    Startup = 4,
}

struct Terminal {
    active: AtomicBool,
    winner: AtomicU64,
    published: AtomicBool,
    fd: AtomicI32,
}

impl Terminal {
    const fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            winner: AtomicU64::new(0),
            published: AtomicBool::new(false),
            fd: AtomicI32::new(-1),
        }
    }

    fn select(&self, kind: Kind, status: u32) -> u32 {
        self.choose(kind, status) as u32
    }

    fn choose(&self, kind: Kind, status: u32) -> u64 {
        let proposed = (kind as u64) << 32 | status as u64;
        if !self.active.load(Ordering::Acquire) {
            return proposed;
        }
        let winner = match self.winner.compare_exchange(0, proposed, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => proposed,
            Err(winner) => winner,
        };
        let fd = self.fd.load(Ordering::Relaxed);
        if fd >= 0 && !self.published.swap(true, Ordering::AcqRel) {
            let mut record = [0u8; RECORD_SIZE];
            Record::new((winner >> 32) as u32, winner as u32).write_to(&mut record);
            // SAFETY: the retained fd is a nonblocking pipe this process keeps
            // open until it exits; nothing ever closes it.
            let pipe = unsafe { BorrowedFd::borrow_raw(fd) };
            // write is async-signal-safe. No retry on EINTR/EAGAIN/EPIPE,
            // and no allocation, lock or formatting.
            let _ = rustix::io::write(pipe, &record);
        }
        winner
    }
}

static TERMINAL: Terminal = Terminal::new();
static DIAGNOSTIC_FD: AtomicI32 = AtomicI32::new(-1);

/// `O_NONBLOCK`, for `OpenOptionsExt::custom_flags`.
const O_NONBLOCK: i32 = OFlags::NONBLOCK.bits() as i32;

fn duplicate_pipe(fd: i32) -> io::Result<std::fs::File> {
    if fd < 3 {
        return Err(io::Error::other("--status-fd must be >= 3"));
    }
    // SAFETY: `fd` is the status descriptor the parent hands down
    // (`--status-fd`), open for the whole run; it is borrowed only for the
    // two fcntl calls below, which neither close it nor change its flags. A
    // number that is not open (a caller error) fails with EBADF.
    let borrowed = unsafe { BorrowedFd::borrow_raw(fd) };
    let flags = rustix::fs::fcntl_getfl(borrowed)?;
    if (flags & OFlags::RWMODE).is_empty() || !flags.contains(OFlags::NONBLOCK) {
        return Err(io::Error::other("--status-fd requires a writable nonblocking pipe"));
    }
    // Duplication creates a fresh owned descriptor >= 3. It does not change
    // the source descriptor or its shared status flags.
    let pipe = std::fs::File::from(rustix::io::fcntl_dupfd_cloexec(borrowed, 3)?);
    if !pipe.metadata()?.file_type().is_fifo() {
        return Err(io::Error::other("--status-fd requires a pipe/FIFO"));
    }
    Ok(pipe)
}

/// Initialize once, on the CLI main thread before starting guest threads.
/// No embedding/reset API. A failed validation leaves terminal state inactive.
pub fn initialize(fd: Option<i32>) -> io::Result<()> {
    let pipe = fd.map(duplicate_pipe).transpose()?;
    // Rust normally ignores SIGPIPE already. Make this explicit before a
    // status write so EPIPE cannot turn a reported status into signal death.
    // SAFETY: SIG_IGN installs no handler; no pointer is used.
    if unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) } == libc::SIG_ERR {
        return Err(io::Error::last_os_error());
    }
    if TERMINAL.active.load(Ordering::Acquire) {
        return Err(io::Error::other("terminal reporting already initialized"));
    }
    // A separate open-file description avoids modifying stderr's flags or
    // acquiring Rust's stderr lock. Full redirected stderr must not stall
    // a fatal path. Failure to open it simply drops the diagnostic.
    if let Ok(out) = std::fs::OpenOptions::new().append(true).custom_flags(O_NONBLOCK).open("/proc/self/fd/2") {
        DIAGNOSTIC_FD.store(out.into_raw_fd(), Ordering::Relaxed);
    }
    if let Some(pipe) = pipe {
        TERMINAL.fd.store(pipe.into_raw_fd(), Ordering::Relaxed);
    }
    TERMINAL.active.store(true, Ordering::Release);
    std::panic::set_hook(Box::new(|info| {
        // A console's terminal state goes back first (D652 item 1).
        crate::tty::restore_armed();
        let code = select(Kind::Panic, nt_types::NtStatus::INTERNAL_ERROR.to_raw());
        diagnostic(b"minwine: internal error: host panic; terminating with STATUS_INTERNAL_ERROR\n");
        // Where and why, in a second write: the line above still arrives
        // when a nearly full pipe has no room for this one.
        diagnostic(PanicLine::new(info.location(), info.payload_as_str()).bytes());
        // SAFETY: a host panic is fatal in this one-run CLI. _exit ends
        // every host thread without unwinding across guest frames/locks.
        unsafe { libc::_exit(code as i32) }
    }));
    Ok(())
}

/// The host panic's place and message as one line, for a single write (a pipe
/// takes at most `PIPE_BUF`, 4096 bytes, in one piece). It lives on the
/// stack: no allocation, no lock, and a long message is cut, so formatting it
/// cannot panic again.
struct PanicLine {
    /// The text, always ending with a newline at `len - 1` once made.
    bytes: [u8; 1024],
    len: usize,
}

impl PanicLine {
    fn new(location: Option<&std::panic::Location<'_>>, message: Option<&str>) -> PanicLine {
        let mut line = PanicLine { bytes: [0; 1024], len: 0 };
        let message = message.unwrap_or("(a payload that is not text)");
        // An error means the line is full; what fits is what is shown.
        let _ = match location {
            Some(at) => write!(line, "minwine: panicked at {at}: {message}"),
            None => write!(line, "minwine: panicked at an unknown place: {message}"),
        };
        line.bytes[line.len] = b'\n';
        line.len += 1;
        line
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl fmt::Write for PanicLine {
    /// Takes what fits, cut between characters, and leaves room for the
    /// newline.
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let room = self.bytes.len() - 1 - self.len;
        let taken = &s.as_bytes()[..s.floor_char_boundary(room)];
        self.bytes[self.len..][..taken.len()].copy_from_slice(taken);
        self.len += taken.len();
        if taken.len() == s.len() { Ok(()) } else { Err(fmt::Error) }
    }
}

/// Select and publish without locks, allocation or NT-layer access. Returns
/// the winner's status, which must also supply the Unix exit's low byte.
pub fn select(kind: Kind, status: u32) -> u32 {
    TERMINAL.select(kind, status)
}

/// Runtime errors participate in the same decision as syscall exits.
/// The kind lets the runtime preserve the CLI's startup-error exit behavior
/// when a guest exit races an initialization failure on another thread.
pub fn outcome(kind: Kind, status: u32) -> (Kind, u32) {
    let winner = TERMINAL.choose(kind, status);
    let kind = match winner >> 32 {
        1 => Kind::Guest,
        2 => Kind::Fault,
        3 => Kind::Panic,
        4 => Kind::Startup,
        _ => unreachable!("terminal kinds are only constructed by this module"),
    };
    (kind, winner as u32)
}

/// Parse one record: its kind (1 to 4) and NTSTATUS, or `None` unless the
/// bytes are exactly one valid version-1 record (D94's validation: length,
/// magic, version, kind). A child's parent reads it (D278).
pub fn parse(bytes: &[u8]) -> Option<(u32, u32)> {
    Record::parse(bytes).map(|r| (r.kind, r.status))
}

/// Best-effort fatal diagnostic. Returns false when CLI reporting is inactive
/// so the legacy signal handler can retain its existing stderr behavior.
pub fn diagnostic(bytes: &[u8]) -> bool {
    if !TERMINAL.active.load(Ordering::Acquire) {
        return false;
    }
    let fd = DIAGNOSTIC_FD.load(Ordering::Relaxed);
    if fd >= 0 {
        // SAFETY: the process retains this fd until it exits; nothing ever
        // closes it.
        let out = unsafe { BorrowedFd::borrow_raw(fd) };
        // write is async-signal-safe. Short/failed diagnostic writes are
        // ignored.
        let _ = rustix::io::write(out, bytes);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::fd::AsRawFd;
    use std::sync::{Arc, Barrier};

    fn pipe() -> (std::io::PipeReader, std::fs::File) {
        let (reader, writer) = std::io::pipe().unwrap();
        let file = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(O_NONBLOCK)
            .open(format!("/proc/self/fd/{}", writer.as_raw_fd()))
            .unwrap();
        (reader, file)
    }

    fn reporter(fd: i32) -> Terminal {
        let t = Terminal::new();
        t.fd.store(fd, Ordering::Relaxed);
        t.active.store(true, Ordering::Release);
        t
    }

    #[test]
    fn concurrent_terminal_selection_publishes_one_full_width_record() {
        for _ in 0..100 {
            let (mut reader, writer) = pipe();
            let t = Arc::new(reporter(writer.as_raw_fd()));
            let barrier = Arc::new(Barrier::new(8));
            let threads: Vec<_> = (0..8)
                .map(|i| {
                    let (t, barrier) = (t.clone(), barrier.clone());
                    std::thread::spawn(move || {
                        barrier.wait();
                        t.select(if i % 2 == 0 { Kind::Guest } else { Kind::Fault }, 0xC000_0000 + i)
                    })
                })
                .collect();
            let values: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
            assert!(values.iter().all(|&v| v == values[0]));
            assert_eq!(t.select(Kind::Panic, 0xC000_00E5), values[0]);
            drop(writer);
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes.len(), RECORD_SIZE, "one atomic record, no duplicates");
            assert_eq!(&bytes[..8], b"MWST\x01\x00\x10\x00");
            assert_eq!(u32::from_le_bytes(bytes[12..16].try_into().unwrap()), values[0]);
            let kind = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
            assert_eq!(kind, if values[0] % 2 == 0 { Kind::Guest as u32 } else { Kind::Fault as u32 });
        }
    }

    /// D94's validation, byte by byte: a child's parent reads the record
    /// with `parse` (D278), which no host test reached (D688 rule 13).
    #[test]
    fn parse_takes_exactly_one_version_1_record() {
        let mut r = *b"MWST\x01\x00\x10\x00\x02\x00\x00\x00\x05\x00\x00\xC0";
        assert_eq!(parse(&r), Some((2, 0xC000_0005)));
        assert_eq!(parse(&r[..15]), None, "short");
        assert_eq!(parse(&[&r[..], &[0]].concat()), None, "long");
        for (at, bad) in [(0, b'm'), (4, 2), (6, 17), (8, 0), (8, 5)] {
            let mut b = r;
            b[at] = bad;
            assert_eq!(parse(&b), None, "byte {at} = {bad}");
        }
        r[8] = 4;
        assert_eq!(parse(&r), Some((4, 0xC000_0005)));
    }

    #[test]
    fn full_and_closed_channels_do_not_block_or_change_the_winner() {
        let (mut reader, mut writer) = pipe();
        let fill = [0xCC; 4096];
        let mut filled = 0;
        loop {
            match writer.write(&fill) {
                Ok(n) => filled += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                other => panic!("filling pipe: {other:?}"),
            }
        }
        let t = reporter(writer.as_raw_fd());
        assert_eq!(t.select(Kind::Guest, 0xDEAD_BEEF), 0xDEAD_BEEF);
        let mut data = vec![0; filled];
        reader.read_exact(&mut data).unwrap();
        assert!(data.iter().all(|&b| b == 0xCC), "full pipe contains no partial record");
        assert_eq!(t.select(Kind::Fault, 5), 0xDEAD_BEEF);
        drop(writer);
        assert_eq!(reader.read(&mut [0; 1]).unwrap(), 0, "failed publication is never retried");
        let (reader, writer) = pipe();
        drop(reader);
        let t = reporter(writer.as_raw_fd());
        assert_eq!(t.select(Kind::Fault, 0xC000_0005), 0xC000_0005);
    }

    #[test]
    fn descriptor_validation_preserves_flags_and_rejects_other_fd_types() {
        assert!(duplicate_pipe(-1).is_err());
        assert!(duplicate_pipe(2).is_err());
        assert!(duplicate_pipe(i32::MAX).is_err());
        let (reader, writer) = std::io::pipe().unwrap();
        assert!(duplicate_pipe(reader.as_raw_fd()).is_err(), "read-only end");
        assert!(duplicate_pipe(writer.as_raw_fd()).is_err(), "blocking write end");
        let (reader, writer) = pipe();
        let duplicate = duplicate_pipe(writer.as_raw_fd()).unwrap();
        assert!(rustix::fs::fcntl_getfl(&writer).unwrap().contains(OFlags::NONBLOCK));
        assert_ne!(duplicate.as_raw_fd(), writer.as_raw_fd());
        drop((reader, writer, duplicate));
        let null = std::fs::OpenOptions::new().write(true).custom_flags(O_NONBLOCK).open("/dev/null").unwrap();
        assert!(duplicate_pipe(null.as_raw_fd()).is_err());
        let (socket, _) = std::os::unix::net::UnixStream::pair().unwrap();
        socket.set_nonblocking(true).unwrap();
        assert!(duplicate_pipe(socket.as_raw_fd()).is_err());
    }

    /// A host panic's place and message, cut to one line's room.
    #[test]
    fn a_panic_line_names_the_place_and_is_bounded() {
        let here = std::panic::Location::caller();
        let line = PanicLine::new(Some(here), Some("index 3"));
        assert_eq!(
            line.bytes(),
            format!("minwine: panicked at {}:{}:{}: index 3\n", here.file(), here.line(), here.column()).as_bytes()
        );
        assert_eq!(
            PanicLine::new(None, None).bytes(),
            b"minwine: panicked at an unknown place: (a payload that is not text)\n"
        );
        // Every length around the limit, with a two-byte character that the
        // cut may fall into.
        for n in 480..520 {
            let line = PanicLine::new(None, Some(&"\u{e9}".repeat(n)));
            assert!(line.bytes().len() <= 1024, "{n}");
            assert!(std::str::from_utf8(line.bytes()).unwrap().ends_with("\u{e9}\n"), "{n}");
        }
    }

    /// The CLI's hook prints the known line first, then the place and message
    /// (`fatal_faults_and_host_panics_use_the_same_terminal_winner` covers
    /// the full stderr and the status).
    #[test]
    fn a_host_panic_prints_its_place_and_message() {
        use std::process::{Command, Stdio};
        let (_reader, writer) = pipe();
        let forks = crate::test_forks::spawning();
        let child = Command::new("/bin/sh")
            .args(["-c", "exec 3>&1; exec 1>/dev/null; exec \"$@\"", "terminal-test"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "terminal::tests::terminal_child", "--nocapture"])
            .env("MINWINE_TERMINAL_TEST", "panic")
            .stdout(Stdio::from(writer))
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        drop(forks);
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(0xE5));
        let text = String::from_utf8(out.stderr).unwrap();
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("minwine: internal error: host panic; terminating with STATUS_INTERNAL_ERROR"));
        let place = lines.next().unwrap();
        assert!(place.starts_with(concat!("minwine: panicked at ", file!(), ":")), "{place}");
        assert!(place.ends_with(": host panic while holding a lock"), "{place}");
        assert_eq!(lines.next(), None);
    }

    /// Executed only in isolated subprocesses by the test below: initialize
    /// installs a process-global panic hook and fatal signal dispositions.
    #[test]
    fn terminal_child() {
        let Ok(mode) = std::env::var("MINWINE_TERMINAL_TEST") else { return };
        initialize(Some(3)).unwrap();
        match mode.as_str() {
            "panic" => {
                let held = std::sync::Mutex::new(());
                let _guard = held.lock().unwrap();
                panic!("host panic while holding a lock");
            }
            "fault" | "selected-fault" => {
                let _stack = crate::signals::install_fault_handlers().unwrap();
                if mode == "selected-fault" {
                    select(Kind::Guest, 0xDEAD_BEEF);
                }
                // SAFETY: intentional fatal host instruction in an isolated
                // subprocess, with the normal fault handler installed.
                unsafe { core::arch::asm!("ud2", options(noreturn)) }
            }
            _ => panic!("unknown subprocess mode"),
        }
    }

    #[test]
    fn fatal_faults_and_host_panics_use_the_same_terminal_winner() {
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};
        for (mode, kind, status) in [
            ("panic", Kind::Panic, 0xC000_00E5u32),
            ("fault", Kind::Fault, 0xC000_001D),
            ("selected-fault", Kind::Guest, 0xDEAD_BEEF),
        ] {
            let (mut reader, writer) = pipe();
            // Fill a separately owned blocking stderr pipe. The fatal
            // diagnostic must use its private nonblocking description.
            let (_diagnostic_reader, diagnostic_writer) = std::io::pipe().unwrap();
            let mut filler = std::fs::OpenOptions::new()
                .write(true)
                .custom_flags(O_NONBLOCK)
                .open(format!("/proc/self/fd/{}", diagnostic_writer.as_raw_fd()))
                .unwrap();
            loop {
                match filler.write(&[0xCC; 4096]) {
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    other => panic!("filling stderr: {other:?}"),
                }
            }
            drop(filler);
            let forks = crate::test_forks::spawning();
            let mut child = Command::new("/bin/sh")
                .args(["-c", "exec 3>&1; exec 1>/dev/null; exec \"$@\"", "terminal-test"])
                .arg(std::env::current_exe().unwrap())
                .args(["--exact", "terminal::tests::terminal_child", "--nocapture"])
                .env("MINWINE_TERMINAL_TEST", mode)
                .stdout(Stdio::from(writer))
                .stderr(Stdio::from(diagnostic_writer))
                .spawn()
                .unwrap();
            drop(forks);
            let deadline = Instant::now() + Duration::from_secs(10);
            let exit = loop {
                if let Some(status) = child.try_wait().unwrap() {
                    break status;
                }
                if Instant::now() >= deadline {
                    child.kill().unwrap();
                    child.wait().unwrap();
                    panic!("terminal subprocess stalled: {mode}");
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(exit.code(), Some((status & 255) as i32), "{mode}");
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes.len(), 16, "{mode}");
            assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), kind as u32);
            assert_eq!(u32::from_le_bytes(bytes[12..16].try_into().unwrap()), status);
        }
    }
}
