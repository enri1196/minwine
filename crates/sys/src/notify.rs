//! eventfd and inotify capability probes (M9 Task 02; Tasks 16 and 31 use
//! them for readiness and directory notifications). Built on `rustix`.
//!
//! The inotify probe adds a watch on `/` for `MOVED_TO`, which needs no write
//! access and changes nothing, then closes the watch.

use std::io;
use std::os::fd::OwnedFd;

use rustix::event::EventfdFlags;
use rustix::fs::inotify::{CreateFlags, WatchFlags};

/// Create a zero-initialised close-on-exec eventfd.
pub fn eventfd() -> io::Result<OwnedFd> {
    rustix::event::eventfd(0, EventfdFlags::CLOEXEC).map_err(io::Error::from)
}

/// Create an inotify instance (close-on-exec).
pub fn inotify() -> io::Result<OwnedFd> {
    rustix::fs::inotify::init(CreateFlags::CLOEXEC).map_err(io::Error::from)
}

/// Watch `path` for `MOVED_TO` on `fd`. Returns the watch descriptor.
pub fn add_watch(fd: &OwnedFd, path: &str) -> io::Result<i32> {
    rustix::fs::inotify::add_watch(fd, path, WatchFlags::MOVED_TO).map_err(io::Error::from)
}

/// Create an inotify instance and add a watch on `/`, then close both.
pub fn inotify_probe() -> io::Result<()> {
    let fd = inotify()?;
    add_watch(&fd, "/")?;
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
    fn inotify_probe_creates_a_watch_and_closes_it() {
        inotify_probe().expect("inotify on Linux 2.6.13+");
    }

    #[test]
    fn a_watch_on_a_missing_path_fails_and_leaks_nothing() {
        let fd = inotify().expect("inotify instance");
        assert!(add_watch(&fd, "/nonexistent/minwine-probe").is_err());
        drop(fd);
    }
}
