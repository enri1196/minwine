//! Descriptor hygiene of the M9 capability probes (M9 Task 02).
//!
//! One sequential test: the open-descriptor count is process-wide, so these
//! checks run alone in their own test binary, where no other test opens files.

use std::fs;

use sys::{fd, notify, process, uring};

fn open_fd_count() -> usize {
    fs::read_dir("/proc/self/fd").map(|d| d.count()).unwrap_or(0)
}

#[test]
fn probes_open_exactly_what_they_return_and_nothing_else() {
    let before = open_fd_count();

    let pidfd = process::pidfd_open(std::process::id() as i32).expect("pidfd_open(self)");
    assert_eq!(open_fd_count(), before + 1, "a pidfd is one descriptor");
    drop(pidfd);
    assert_eq!(open_fd_count(), before);

    assert!(process::pidfd_open(-1).is_err());
    assert!(process::pidfd_open(0).is_err());
    assert_eq!(open_fd_count(), before, "a refused pid leaks nothing");

    drop(notify::eventfd().expect("eventfd"));
    assert_eq!(open_fd_count(), before, "eventfd is closed on drop");

    notify::inotify_probe().expect("inotify probe");
    assert_eq!(open_fd_count(), before, "the inotify probe closes its instance");

    let watch_fd = notify::inotify().expect("inotify instance");
    assert!(notify::add_watch(&watch_fd, "/nonexistent/minwine-probe").is_err());
    drop(watch_fd);
    assert_eq!(open_fd_count(), before, "a failed watch leaks nothing");

    drop(fd::memfd_sealable().expect("memfd"));
    assert_eq!(open_fd_count(), before, "memfd is closed on drop");

    let (a, b) = fd::socketpair().expect("socketpair");
    assert_eq!(open_fd_count(), before + 2, "a socketpair is two descriptors");
    drop((a, b));
    assert_eq!(open_fd_count(), before);

    match uring::setup(8) {
        Ok(ring) => {
            assert!(open_fd_count() > before, "a live ring holds descriptors");
            drop(ring);
        }
        Err(e) => assert!(matches!(e.raw_os_error(), Some(38 | 1 | 13)), "unexpected io_uring_setup error: {e}"),
    }
    assert_eq!(open_fd_count(), before, "a dropped ring closes all its descriptors");

    // The `io_uring.timeout` check (D722) makes and drops its own ring.
    if let Err(e) = uring::timeout_probe() {
        assert!(matches!(e.raw_os_error(), Some(38 | 1 | 13)), "unexpected timeout probe error: {e}");
    }
    assert_eq!(open_fd_count(), before, "the timeout probe closes its ring");
}
