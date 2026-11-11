//! eventfd and inotify capability probes (M9 Task 02; Tasks 16 and 31 use
//! them for readiness and directory notifications). Built on `rustix`.
//!
//! The eventfd probe signals and reads back (R6). The inotify probe creates a
//! private temporary directory, watches it for `MOVED_TO`, renames a file inside
//! it, reads the event back and removes what it made (R7).

use std::io;
use std::os::fd::OwnedFd;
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
/// without waiting (the io_uring reactor's command signal, D257).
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
    // struct inotify_event { int wd; uint32_t mask; uint32_t cookie; uint32_t len; char name[]; }
    if n < 16 {
        return Err(io::Error::other("inotify read returned no event header"));
    }
    let event_wd = i32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let mask = u32::from_ne_bytes([buf[4], buf[5], buf[6], buf[7]]);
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

    #[test]
    fn a_watch_on_a_missing_path_fails_and_leaks_nothing() {
        let fd = inotify().expect("inotify instance");
        assert!(add_watch(&fd, "/nonexistent/minwine-probe").is_err());
        drop(fd);
    }
}
