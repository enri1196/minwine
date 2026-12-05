//! eventfd and inotify capability probes (M9 Task 02; Tasks 16 and 31 use
//! them for readiness and directory notifications). Built on `rustix`.
//!
//! The eventfd probe signals and reads back (R6). The inotify probe creates a
//! private temporary directory, watches it for `MOVED_TO`, renames a file inside
//! it, reads the event back and removes what it made (R7).
//!
//! The inotify wrappers below serve directory change notifications (M9 Task
//! 16, D297): a non-blocking instance, watches by path with an explicit
//! mask, and a reader that parses `struct inotify_event` records.

use core::mem::{offset_of, size_of};
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use rustix::event::{EventfdFlags, PollFd, PollFlags};
use rustix::fs::inotify::{CreateFlags, WatchFlags};
use rustix::time::Timespec;

/// `IN_MOVED_TO` from `<sys/inotify.h>`.
const IN_MOVED_TO: u32 = 0x0000_0080;

/// Create a zero-initialised close-on-exec eventfd.
pub fn eventfd() -> io::Result<OwnedFd> {
    rustix::event::eventfd(0, EventfdFlags::CLOEXEC).map_err(io::Error::from)
}

/// A close-on-exec, non-blocking eventfd: a wake that a reader drains
/// without waiting. (The io_uring reactor's wake is a blocking [`eventfd`]
/// it reads in the ring, D723.)
pub fn wake_eventfd() -> io::Result<OwnedFd> {
    rustix::event::eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK).map_err(io::Error::from)
}

/// Add 1 to an eventfd's counter. A full counter already wakes its reader.
pub fn signal(fd: &OwnedFd) -> io::Result<()> {
    match rustix::io::write(fd, &1u64.to_ne_bytes()) {
        Ok(_) | Err(rustix::io::Errno::AGAIN) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Read and reset a non-blocking eventfd's counter (0 if it was 0).
pub fn drain(fd: &OwnedFd) -> io::Result<u64> {
    let mut buf = [0u8; 8];
    match rustix::io::read(fd, &mut buf) {
        Ok(_) => Ok(u64::from_ne_bytes(buf)),
        Err(rustix::io::Errno::AGAIN) => Ok(0),
        Err(e) => Err(e.into()),
    }
}

/// Create an eventfd, add 1 to its counter, and read it back: one `u64` of 1.
pub fn eventfd_probe() -> io::Result<()> {
    let fd = eventfd()?;
    if rustix::io::write(&fd, &1u64.to_ne_bytes()).map_err(io::Error::from)? != 8 {
        return Err(io::Error::other("eventfd write was short"));
    }
    let mut buf = [0u8; 8];
    if rustix::io::read(&fd, &mut buf).map_err(io::Error::from)? != 8 || u64::from_ne_bytes(buf) != 1 {
        return Err(io::Error::other("eventfd did not read back its counter"));
    }
    Ok(())
}

/// Create an inotify instance (close-on-exec).
pub fn inotify() -> io::Result<OwnedFd> {
    rustix::fs::inotify::init(CreateFlags::CLOEXEC).map_err(io::Error::from)
}

/// Watch `path` for `MOVED_TO` on `fd`. Returns the watch descriptor.
pub fn add_watch(fd: &OwnedFd, path: &str) -> io::Result<i32> {
    rustix::fs::inotify::add_watch(fd, path, WatchFlags::MOVED_TO).map_err(io::Error::from)
}

/// `IN_*` bits of `<sys/inotify.h>` (event masks and watch flags).
pub mod mask {
    pub const MODIFY: u32 = 0x0000_0002;
    pub const ATTRIB: u32 = 0x0000_0004;
    pub const MOVED_FROM: u32 = 0x0000_0040;
    pub const MOVED_TO: u32 = 0x0000_0080;
    pub const CREATE: u32 = 0x0000_0100;
    pub const DELETE: u32 = 0x0000_0200;
    pub const DELETE_SELF: u32 = 0x0000_0400;
    pub const MOVE_SELF: u32 = 0x0000_0800;
    pub const UNMOUNT: u32 = 0x0000_2000;
    pub const Q_OVERFLOW: u32 = 0x0000_4000;
    pub const IGNORED: u32 = 0x0000_8000;
    pub const ONLYDIR: u32 = 0x0100_0000;
    pub const DONT_FOLLOW: u32 = 0x0200_0000;
    pub const EXCL_UNLINK: u32 = 0x0400_0000;
    pub const ISDIR: u32 = 0x4000_0000;
}

/// One `struct inotify_event`, its name without the padding NULs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InotifyEvent {
    pub wd: i32,
    pub mask: u32,
    pub cookie: u32,
    pub name: Vec<u8>,
}

/// A close-on-exec, non-blocking inotify instance (D297).
pub fn inotify_nonblocking() -> io::Result<OwnedFd> {
    rustix::fs::inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).map_err(io::Error::from)
}

/// Add (or replace) the watch of `path` with the raw `mask`. Returns the
/// watch descriptor.
pub fn watch<Fd: AsFd>(fd: Fd, path: &std::path::Path, mask: u32) -> io::Result<i32> {
    rustix::fs::inotify::add_watch(fd, path, WatchFlags::from_bits_retain(mask)).map_err(io::Error::from)
}

/// Remove watch `wd`; its `IN_IGNORED` event follows in the queue.
pub fn unwatch<Fd: AsFd>(fd: Fd, wd: i32) -> io::Result<()> {
    rustix::fs::inotify::remove_watch(fd, wd).map_err(io::Error::from)
}

/// Read what is queued on a non-blocking inotify descriptor, without
/// waiting, and append the parsed events to `out`. Returns whether any
/// event was read (false when nothing was queued).
pub fn read_events<Fd: AsFd>(fd: Fd, out: &mut Vec<InotifyEvent>) -> io::Result<bool> {
    // Larger than one event with the longest name (16 + NAME_MAX + 1).
    let mut buf = vec![0u8; 64 * 1024];
    let n = loop {
        match rustix::io::read(&fd, &mut buf) {
            Ok(n) => break n,
            Err(rustix::io::Errno::INTR) => continue,
            Err(rustix::io::Errno::AGAIN) => return Ok(false),
            Err(e) => return Err(e.into()),
        }
    };
    parse_events(&buf[..n], out);
    Ok(n > 0)
}

/// The size of a `struct inotify_event`'s head (the `libc` crate's
/// `inotify_event`); its `len` bytes of name follow.
const EVENT_HEAD: usize = size_of::<libc::inotify_event>();
const _: () = assert!(EVENT_HEAD == 16);

/// The `struct inotify_event` head at the start of `b`, field by field at
/// `libc::inotify_event`'s offsets; `None` if `b` is shorter.
fn event_head(b: &[u8]) -> Option<libc::inotify_event> {
    let word = |at: usize| Some(u32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?));
    Some(libc::inotify_event {
        wd: word(offset_of!(libc::inotify_event, wd))? as i32,
        mask: word(offset_of!(libc::inotify_event, mask))?,
        cookie: word(offset_of!(libc::inotify_event, cookie))?,
        len: word(offset_of!(libc::inotify_event, len))?,
    })
}

/// Parse `struct inotify_event { int wd; uint32_t mask; uint32_t cookie;
/// uint32_t len; char name[len]; }` records. A truncated tail is ignored
/// (the kernel never returns one).
pub fn parse_events(mut b: &[u8], out: &mut Vec<InotifyEvent>) {
    while let Some(e) = event_head(b) {
        let Some(raw) = b.get(EVENT_HEAD..EVENT_HEAD + e.len as usize) else {
            break;
        };
        let name = raw[..raw.iter().position(|&c| c == 0).unwrap_or(raw.len())].to_vec();
        out.push(InotifyEvent { wd: e.wd, mask: e.mask, cookie: e.cookie, name });
        b = &b[EVENT_HEAD + e.len as usize..];
    }
}

/// Wait until `fd` is readable, at most `timeout` (`None`: no limit).
/// Returns whether it is readable.
pub fn wait_readable<Fd: AsFd>(fd: Fd, timeout: Option<std::time::Duration>) -> io::Result<bool> {
    let ts = timeout.map(|d| Timespec { tv_sec: d.as_secs() as i64, tv_nsec: d.subsec_nanos() as _ });
    let mut fds = [PollFd::new(&fd, PollFlags::IN)];
    loop {
        match rustix::event::poll(&mut fds, ts.as_ref()) {
            Ok(n) => return Ok(n > 0),
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

/// A fresh, unused directory under the system temporary directory.
fn scratch_dir() -> io::Result<PathBuf> {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("minwine-m9-inotify-{}-{nanos}", std::process::id()));
    std::fs::create_dir(&dir)?;
    Ok(dir)
}

/// Watch a private temporary directory for `MOVED_TO`, rename a file into it,
/// and check that the event arrives with the watch descriptor. The directory and
/// its file are removed before returning, on success or failure.
pub fn inotify_probe() -> io::Result<()> {
    let dir = scratch_dir()?;
    let result = watch_one_rename(&dir);
    let _ = std::fs::remove_file(dir.join("moved"));
    let _ = std::fs::remove_dir(&dir);
    result
}

fn watch_one_rename(dir: &std::path::Path) -> io::Result<()> {
    let fd = inotify()?;
    let dir_str = dir.to_str().ok_or_else(|| io::Error::other("temporary directory is not UTF-8"))?;
    let wd = add_watch(&fd, dir_str)?;
    std::fs::write(dir.join("staged"), b"")?;
    std::fs::rename(dir.join("staged"), dir.join("moved"))?;

    let mut fds = [PollFd::new(&fd, PollFlags::IN)];
    let one_second = Timespec { tv_sec: 1, tv_nsec: 0 };
    if rustix::event::poll(&mut fds, Some(&one_second)).map_err(io::Error::from)? == 0 {
        return Err(io::Error::new(io::ErrorKind::TimedOut, "no inotify event within 1 s"));
    }
    let mut buf = [0u8; 4096];
    let n = rustix::io::read(&fd, &mut buf).map_err(io::Error::from)?;
    let Some(event) = event_head(&buf[..n]) else {
        return Err(io::Error::other("inotify read returned no event header"));
    };
    let (event_wd, mask) = (event.wd, event.mask);
    if event_wd != wd || mask & IN_MOVED_TO == 0 {
        return Err(io::Error::other(format!("inotify event wd {event_wd} mask {mask:#x}, expected MOVED_TO on {wd}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eventfd_creates_and_closes() {
        drop(eventfd().expect("eventfd2 on Linux 2.6.27+"));
    }

    #[test]
    fn eventfd_signals_and_reads_back() {
        eventfd_probe().expect("eventfd write then read");
    }

    #[test]
    fn inotify_probe_sees_a_rename_into_its_watched_directory() {
        inotify_probe().expect("inotify MOVED_TO event on a temporary directory");
    }

    /// A private directory for one test, removed at the end.
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_nonblocking_instance_reports_creates_renames_and_deletes_with_names() {
        let dir = Scratch(scratch_dir().unwrap());
        let fd = inotify_nonblocking().unwrap();
        let mut events = Vec::new();
        assert!(!read_events(&fd, &mut events).unwrap(), "nothing queued: no wait");
        assert!(!wait_readable(&fd, Some(std::time::Duration::ZERO)).unwrap());
        let m = mask::CREATE | mask::DELETE | mask::MOVED_FROM | mask::MOVED_TO | mask::ONLYDIR;
        let wd = watch(&fd, &dir.0, m).unwrap();
        std::fs::write(dir.0.join("a"), b"x").unwrap();
        std::fs::rename(dir.0.join("a"), dir.0.join("b")).unwrap();
        std::fs::create_dir(dir.0.join("d")).unwrap();
        std::fs::remove_file(dir.0.join("b")).unwrap();
        assert!(wait_readable(&fd, Some(std::time::Duration::from_secs(1))).unwrap());
        while read_events(&fd, &mut events).unwrap() {}
        let seen: Vec<(u32, &[u8])> = events.iter().map(|e| (e.mask, e.name.as_slice())).collect();
        assert_eq!(
            seen,
            [
                (mask::CREATE, &b"a"[..]),
                (mask::MOVED_FROM, b"a"),
                (mask::MOVED_TO, b"b"),
                (mask::CREATE | mask::ISDIR, b"d"),
                (mask::DELETE, b"b"),
            ]
        );
        assert!(events.iter().all(|e| e.wd == wd));
        assert_eq!(events[1].cookie, events[2].cookie, "a rename's two halves share a cookie");
        assert_ne!(events[1].cookie, 0);
        // Removing the watch queues IN_IGNORED.
        unwatch(&fd, wd).unwrap();
        events.clear();
        while read_events(&fd, &mut events).unwrap() {}
        assert_eq!(events.last().map(|e| (e.wd, e.mask)), Some((wd, mask::IGNORED)));
        assert!(unwatch(&fd, wd).is_err(), "a removed watch descriptor is gone");
    }

    #[test]
    fn parse_events_splits_records_and_strips_name_padding() {
        let mut b = Vec::new();
        for (wd, m, cookie, name) in [(1i32, mask::CREATE, 0u32, &b"ab\0\0"[..]), (2, mask::Q_OVERFLOW, 0, b"")] {
            b.extend_from_slice(&wd.to_ne_bytes());
            b.extend_from_slice(&m.to_ne_bytes());
            b.extend_from_slice(&cookie.to_ne_bytes());
            b.extend_from_slice(&(name.len() as u32).to_ne_bytes());
            b.extend_from_slice(name);
        }
        b.extend_from_slice(&[0u8; 7]);
        let mut out = Vec::new();
        parse_events(&b, &mut out);
        assert_eq!(
            out,
            [
                InotifyEvent { wd: 1, mask: mask::CREATE, cookie: 0, name: b"ab".to_vec() },
                InotifyEvent { wd: 2, mask: mask::Q_OVERFLOW, cookie: 0, name: Vec::new() },
            ],
            "a truncated tail is ignored"
        );
    }

    #[test]
    fn a_watch_on_a_missing_path_fails_and_leaks_nothing() {
        let fd = inotify().expect("inotify instance");
        assert!(add_watch(&fd, "/nonexistent/minwine-probe").is_err());
        drop(fd);
    }
}
