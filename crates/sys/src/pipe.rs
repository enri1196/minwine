//! Anonymous pipes (M9 Task 15, D282), on `rustix`'s safe wrappers: no
//! `unsafe` here.
//!
//! - [`create`]: `pipe2(O_CLOEXEC)`, both ends blocking (io_uring arms its
//!   own poll for a blocking pipe, so the reactor needs no `O_NONBLOCK`),
//!   and a best-effort `F_SETPIPE_SZ` for the instance's quota.
//! - [`available`] (`FIONREAD`), [`peer_closed`] (a zero-timeout `poll`),
//!   [`set_nonblocking`] (`O_NONBLOCK` on the end's open file description,
//!   shared by every descriptor of it, the Windows `PIPE_NOWAIT`).
//! - [`peek`]: the queued bytes, not consumed (`tee(2)` into a scratch
//!   pipe), for `FSCTL_PIPE_PEEK`.
//!
//! `SIGPIPE` is ignored process-wide (Rust's startup and
//! [`crate::terminal::initialize`]), so a write with no reader is `EPIPE`.

use std::io;
use std::os::fd::{AsFd, OwnedFd};

use rustix::event::{PollFd, PollFlags};
use rustix::fs::OFlags;
use rustix::pipe::{PipeFlags, SpliceFlags};

/// The smallest Linux pipe buffer (one page).
pub const MIN_BUFFER: usize = 4096;

/// A new close-on-exec pipe `(read end, write end)` whose buffer is at least
/// `size` bytes when the kernel allows it. A size the kernel refuses (above
/// `/proc/sys/fs/pipe-max-size` for an unprivileged process) keeps its
/// default buffer: the quota a guest asked for stays what it reports.
pub fn create(size: u32) -> io::Result<(OwnedFd, OwnedFd)> {
    let (r, w) = rustix::pipe::pipe_with(PipeFlags::CLOEXEC)?;
    let _ = set_buffer(r.as_fd(), size as usize);
    Ok((r, w))
}

/// `F_SETPIPE_SZ` with at least [`MIN_BUFFER`]; the size the kernel set.
pub fn set_buffer(fd: impl AsFd, size: usize) -> io::Result<usize> {
    Ok(rustix::pipe::fcntl_setpipe_size(fd, size.max(MIN_BUFFER))?)
}

/// `F_GETPIPE_SZ`.
pub fn buffer(fd: impl AsFd) -> io::Result<usize> {
    Ok(rustix::pipe::fcntl_getpipe_size(fd)?)
}

/// The bytes queued in the pipe (`FIONREAD`; either end).
pub fn available(fd: impl AsFd) -> io::Result<u64> {
    Ok(rustix::io::ioctl_fionread(fd)?)
}

/// Is the other end gone? A read end reports `POLLHUP` when no writer is
/// left, a write end `POLLERR` when no reader is.
pub fn peer_closed(fd: impl AsFd) -> io::Result<bool> {
    let mut fds = [PollFd::new(&fd, PollFlags::empty())];
    rustix::event::poll(&mut fds, Some(&rustix::time::Timespec { tv_sec: 0, tv_nsec: 0 }))?;
    Ok(fds[0].revents().intersects(PollFlags::HUP | PollFlags::ERR))
}

/// Set or clear `O_NONBLOCK` on the end's open file description.
pub fn set_nonblocking(fd: impl AsFd, on: bool) -> io::Result<()> {
    let fd = fd.as_fd();
    let flags = rustix::fs::fcntl_getfl(fd)?;
    let flags = if on { flags | OFlags::NONBLOCK } else { flags & !OFlags::NONBLOCK };
    Ok(rustix::fs::fcntl_setfl(fd, flags)?)
}

/// Is `O_NONBLOCK` set on the end's open file description?
pub fn is_nonblocking(fd: impl AsFd) -> io::Result<bool> {
    Ok(rustix::fs::fcntl_getfl(fd)?.contains(OFlags::NONBLOCK))
}

/// Up to `max` of the bytes queued at the read end `fd`, without consuming
/// them: `tee(2)` duplicates them into a scratch pipe, which is then read.
/// Never blocks: an empty pipe gives no bytes.
pub fn peek(fd: impl AsFd, max: usize) -> io::Result<Vec<u8>> {
    let fd = fd.as_fd();
    if max == 0 {
        return Ok(Vec::new());
    }
    let (sr, sw) = rustix::pipe::pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
    // The scratch pipe holds whatever the source can.
    let _ = set_buffer(&sw, buffer(fd).unwrap_or(MIN_BUFFER));
    let n = loop {
        match rustix::pipe::tee(fd, &sw, max, SpliceFlags::NONBLOCK) {
            Ok(n) => break n,
            Err(rustix::io::Errno::INTR) => continue,
            Err(rustix::io::Errno::AGAIN) => break 0,
            Err(e) => return Err(e.into()),
        }
    };
    let mut out = vec![0u8; n];
    let mut got = 0;
    while got < n {
        match rustix::io::read(&sr, &mut out[got..]) {
            Ok(0) => break,
            Ok(k) => got += k,
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
    }
    out.truncate(got);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn files(size: u32) -> (std::fs::File, std::fs::File) {
        let (r, w) = create(size).unwrap();
        (std::fs::File::from(r), std::fs::File::from(w))
    }

    #[test]
    fn both_ends_are_close_on_exec_and_blocking() {
        let (r, w) = create(0).unwrap();
        for fd in [&r, &w] {
            assert!(rustix::io::fcntl_getfd(fd).unwrap().contains(rustix::io::FdFlags::CLOEXEC));
            assert!(!is_nonblocking(fd).unwrap());
        }
    }

    #[test]
    fn the_buffer_is_at_least_the_quota_and_a_refused_size_keeps_the_default() {
        let (r, _w) = create(4096).unwrap();
        assert_eq!(buffer(&r).unwrap(), 4096);
        let (r, _w) = create(5000).unwrap();
        assert!(buffer(&r).unwrap() >= 5000);
        let (r, _w) = create(1).unwrap();
        assert_eq!(buffer(&r).unwrap(), 4096, "never below one page");
        // Far above pipe-max-size for an unprivileged process: refused, the
        // pipe still works with the size it had.
        let (r, w) = create(u32::MAX).unwrap();
        assert!(buffer(&r).unwrap() >= MIN_BUFFER);
        drop((r, w));
    }

    #[test]
    fn available_counts_queued_bytes_at_either_end_and_peek_does_not_consume() {
        let (mut r, mut w) = files(0);
        assert_eq!(available(&r).unwrap(), 0);
        assert!(peek(&r, 16).unwrap().is_empty(), "an empty pipe peeks nothing, at once");
        w.write_all(b"hello").unwrap();
        assert_eq!(available(&r).unwrap(), 5);
        assert_eq!(available(&w).unwrap(), 5);
        assert_eq!(peek(&r, 3).unwrap(), b"hel");
        assert_eq!(peek(&r, 100).unwrap(), b"hello");
        assert_eq!(peek(&r, 0).unwrap(), b"");
        let mut buf = [0u8; 100];
        assert_eq!(r.read(&mut buf).unwrap(), 5, "a read returns what is queued");
        assert_eq!(&buf[..5], b"hello");
    }

    #[test]
    fn the_end_of_file_and_a_write_with_no_reader() {
        let _forks = crate::test_forks::closing();
        let (mut r, mut w) = files(0);
        assert!(!peer_closed(&r).unwrap());
        assert!(!peer_closed(&w).unwrap());
        w.write_all(b"abc").unwrap();
        drop(w);
        assert!(peer_closed(&r).unwrap(), "no writer left");
        let mut buf = [0u8; 10];
        assert_eq!(r.read(&mut buf).unwrap(), 3, "queued bytes first");
        assert_eq!(r.read(&mut buf).unwrap(), 0, "then the end of file");

        let (r, mut w) = files(0);
        drop(r);
        assert!(peer_closed(&w).unwrap(), "no reader left");
        // SIGPIPE is ignored: the write fails with EPIPE and this process
        // goes on.
        let e = w.write(b"x").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::BrokenPipe);
        assert_eq!(e.raw_os_error(), Some(32));
    }

    #[test]
    fn nonblocking_is_a_property_of_the_description_shared_by_duplicates() {
        let (mut r, _w) = files(0);
        let dup = r.try_clone().unwrap();
        set_nonblocking(&r, true).unwrap();
        assert!(is_nonblocking(&dup).unwrap(), "a duplicate shares the description");
        let mut buf = [0u8; 4];
        assert_eq!(r.read(&mut buf).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        set_nonblocking(&dup, false).unwrap();
        assert!(!is_nonblocking(&r).unwrap());
    }

    #[test]
    fn a_full_nonblocking_pipe_refuses_more() {
        let (_r, mut w) = files(4096);
        set_nonblocking(&w, true).unwrap();
        let cap = buffer(&w).unwrap();
        let mut total = 0;
        loop {
            match w.write(&[7u8; 1024]) {
                Ok(n) => total += n,
                Err(e) => {
                    assert_eq!(e.kind(), io::ErrorKind::WouldBlock);
                    break;
                }
            }
        }
        assert_eq!(total, cap);
        assert_eq!(available(&w).unwrap(), cap as u64);
    }
}
