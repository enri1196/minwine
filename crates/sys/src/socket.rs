//! `AF_UNIX` sockets for named pipes (M9 Task 15 step 2, D284), on `rustix`'s
//! safe wrappers, plus one `dup3` that replaces the description behind a
//! descriptor number the caller owns.
//!
//! - A pipe instance listens on a socket bound in its pipe's directory,
//!   reached through `/proc/self/fd/<dir>/<name>` so a long prefix path never
//!   meets the 108-byte `sun_path` limit ([`listen_at`], [`connect_at`]).
//! - The listen backlog is 0: Linux then queues exactly one connection, so a
//!   second client of a listening instance gets `EAGAIN`.
//! - [`accept_one`] shuts the listener's receive side first (later clients
//!   get `ECONNREFUSED`), then accepts the one queued connection.
//! - Message pipes are `SOCK_SEQPACKET` with `SO_PASSCRED` on every socket,
//!   so each record carries credentials and an empty record (a zero-length
//!   message) is told apart from the end of the connection ([`record_len`]).

use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

use rustix::event::{PollFd, PollFlags};
use rustix::net::{
    AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendFlags, Shutdown, SocketAddrUnix,
    SocketFlags, SocketType,
};

/// A byte pipe is a stream; a message pipe keeps record boundaries; a
/// mailslot is a datagram socket, each message a record (D1301).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stream,
    SeqPacket,
    Datagram,
}

fn socket_type(kind: Kind) -> SocketType {
    match kind {
        Kind::Stream => SocketType::STREAM,
        Kind::SeqPacket => SocketType::SEQPACKET,
        Kind::Datagram => SocketType::DGRAM,
    }
}

/// The ancillary space for one `SCM_CREDENTIALS` message.
const CRED_SPACE: usize = 64;

/// A new close-on-exec socket; a message socket passes credentials.
pub fn new_socket(kind: Kind, nonblocking: bool) -> io::Result<OwnedFd> {
    let mut flags = SocketFlags::CLOEXEC;
    if nonblocking {
        flags |= SocketFlags::NONBLOCK;
    }
    let s = rustix::net::socket_with(AddressFamily::UNIX, socket_type(kind), flags, None)?;
    prepare(&s, kind)?;
    Ok(s)
}

/// Settings every socket of a pipe of `kind` gets: a message socket passes
/// credentials (D284); every socket takes the largest send buffer the host
/// allows, so a write that fits a pipe's quota rarely waits for the
/// socket's room (D284, D287).
pub fn prepare(fd: impl AsFd, kind: Kind) -> io::Result<()> {
    if kind != Kind::Stream {
        rustix::net::sockopt::set_socket_passcred(&fd, true)?;
    }
    let max = std::fs::read_to_string("/proc/sys/net/core/wmem_max")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(212_992);
    let _ = rustix::net::sockopt::set_socket_send_buffer_size(&fd, max);
    Ok(())
}

/// The path that reaches `name` in the directory `dir` without spelling the
/// directory's own path.
fn path_in(dir: BorrowedFd<'_>, name: &str) -> io::Result<SocketAddrUnix> {
    Ok(SocketAddrUnix::new(format!("/proc/self/fd/{}/{name}", dir.as_raw_fd()))?)
}

/// A socket bound at `name` in `dir` and listening with a backlog of 0 (one
/// queued connection); a datagram socket takes what is sent there at once. The
/// caller removes a stale socket file first.
pub fn listen_at(dir: BorrowedFd<'_>, name: &str, kind: Kind) -> io::Result<OwnedFd> {
    let s = new_socket(kind, false)?;
    rustix::net::bind(&s, &path_in(dir, name)?)?;
    if kind != Kind::Datagram {
        rustix::net::listen(&s, 0)?;
    }
    Ok(s)
}

/// Connect to the listener at `name` in `dir` without waiting. Errors keep
/// their `errno`: `EAGAIN` (a connection is already queued there),
/// `ECONNREFUSED` (no listener, or one that stopped taking clients),
/// `ENOENT` (no socket file), `EPROTOTYPE` (another kind). The connected
/// socket is blocking.
pub fn connect_at(dir: BorrowedFd<'_>, name: &str, kind: Kind) -> io::Result<OwnedFd> {
    let s = new_socket(kind, true)?;
    rustix::net::connect(&s, &path_in(dir, name)?)?;
    crate::pipe::set_nonblocking(&s, false)?;
    Ok(s)
}

/// Readable now (or within `timeout_ms`; `None` waits): data, a record, a
/// queued connection on a listener, or the end of the connection.
pub fn readable(fd: impl AsFd, timeout_ms: Option<u32>) -> io::Result<bool> {
    let mut fds = [PollFd::new(&fd, PollFlags::IN | PollFlags::RDHUP)];
    let t = timeout_ms
        .map(|ms| rustix::time::Timespec { tv_sec: (ms / 1000) as i64, tv_nsec: ((ms % 1000) as i64) * 1_000_000 });
    loop {
        match rustix::event::poll(&mut fds, t.as_ref()) {
            Ok(_) => return Ok(!fds[0].revents().is_empty()),
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

/// The connection queued on `listener`, if one is: the listener's receive
/// side is shut first, so no later client can queue behind it.
pub fn accept_one(listener: impl AsFd) -> io::Result<Option<OwnedFd>> {
    if !readable(&listener, Some(0))? {
        return Ok(None);
    }
    let _ = rustix::net::shutdown(&listener, Shutdown::Read);
    match rustix::net::accept_with(&listener, SocketFlags::CLOEXEC | SocketFlags::NONBLOCK) {
        Ok(s) => {
            crate::pipe::set_nonblocking(&s, false)?;
            Ok(Some(s))
        }
        Err(rustix::io::Errno::AGAIN) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Shut both directions: blocked readers and the peer see the end.
pub fn shutdown_both(fd: impl AsFd) {
    let _ = rustix::net::shutdown(fd, Shutdown::Both);
}

/// Shut the receive side (a listener stops taking clients).
pub fn shutdown_read(fd: impl AsFd) {
    let _ = rustix::net::shutdown(fd, Shutdown::Read);
}

/// Make the descriptor number `target` refer to `with`'s open file
/// description (`dup3(with, target, O_CLOEXEC)`), atomically for every
/// thread; `with` is closed. The caller owns `target` (it borrows it from
/// the object that does) and keeps owning the number.
pub fn replace(target: BorrowedFd<'_>, with: OwnedFd) -> io::Result<()> {
    // SAFETY: `target` is an open descriptor its owner keeps open across
    // this call (it is borrowed). This second owner of the number exists only
    // to hand it to dup3, which changes which open file description it
    // refers to; it is never dropped (`ManuallyDrop`), so the number stays
    // its owner's.
    let mut number = std::mem::ManuallyDrop::new(unsafe { OwnedFd::from_raw_fd(target.as_raw_fd()) });
    rustix::io::dup3(&with, &mut number, rustix::io::DupFlags::CLOEXEC)?;
    drop(with);
    Ok(())
}

/// The length of the first queued record of a message socket, without
/// consuming it: `Some(len)` for a record (0 for an empty message), `None`
/// at the end of the connection. `WouldBlock` when nothing is queued and
/// `wait` is false.
pub fn record_len(fd: impl AsFd, wait: bool) -> io::Result<Option<usize>> {
    let mut flags = RecvFlags::PEEK | RecvFlags::TRUNC;
    if !wait {
        flags |= RecvFlags::DONTWAIT;
    }
    let mut one = [0u8; 1];
    let (bytes, creds) = recv_with_creds(fd.as_fd(), &mut one, flags)?;
    Ok(creds.then_some(bytes))
}

/// The length and first byte of the first queued record of a message
/// socket, without consuming it: `Some((len, first))` (`first` is 0 for an
/// empty record), `None` at the end; `WouldBlock` when nothing is queued.
pub fn record_head(fd: impl AsFd) -> io::Result<Option<(usize, u8)>> {
    let mut one = [0u8; 1];
    let (bytes, creds) =
        recv_with_creds(fd.as_fd(), &mut one, RecvFlags::PEEK | RecvFlags::TRUNC | RecvFlags::DONTWAIT)?;
    Ok(creds.then_some((bytes, if bytes > 0 { one[0] } else { 0 })))
}

/// Consume the first record into a buffer of `len` bytes (its whole length
/// from [`record_len`]): `Some(bytes)`, or `None` at the end.
pub fn recv_record(fd: impl AsFd, len: usize, wait: bool) -> io::Result<Option<Vec<u8>>> {
    let mut buf = vec![0u8; len];
    let flags = if wait { RecvFlags::empty() } else { RecvFlags::DONTWAIT };
    let (bytes, creds) = recv_with_creds(fd.as_fd(), &mut buf, flags)?;
    if !creds {
        return Ok(None);
    }
    buf.truncate(bytes.min(len));
    Ok(Some(buf))
}

/// Peek at most `max` bytes of the first record (`None` at the end).
pub fn peek_record(fd: impl AsFd, max: usize) -> io::Result<Option<Vec<u8>>> {
    let mut buf = vec![0u8; max];
    let (bytes, creds) = recv_with_creds(fd.as_fd(), &mut buf, RecvFlags::PEEK | RecvFlags::DONTWAIT)?;
    if !creds {
        return Ok(None);
    }
    buf.truncate(bytes.min(max));
    Ok(Some(buf))
}

fn recv_with_creds(fd: BorrowedFd<'_>, buf: &mut [u8], flags: RecvFlags) -> io::Result<(usize, bool)> {
    let mut space = [MaybeUninit::<u8>::uninit(); CRED_SPACE];
    loop {
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let mut iov = [io::IoSliceMut::new(buf)];
        match rustix::net::recvmsg(fd, &mut iov, &mut control, flags) {
            Ok(m) => {
                let creds = control.drain().any(|c| matches!(c, RecvAncillaryMessage::ScmCredentials(_)));
                return Ok((m.bytes, creds));
            }
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

/// Send one record (a whole message); blocking unless the description is
/// nonblocking. `EMSGSIZE` for a message larger than the send buffer.
pub fn send_record(fd: impl AsFd, data: &[u8]) -> io::Result<usize> {
    loop {
        match rustix::net::send(&fd, data, SendFlags::NOSIGNAL) {
            Ok(n) => return Ok(n),
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

/// Send one record made of `parts` (a header and its payload, at most two
/// parts, D285)
/// without copying them together; or, on a stream, as much of them as the
/// socket takes. Never waits when `wait` is false (`WouldBlock` then).
pub fn send_parts(fd: impl AsFd, parts: &[&[u8]], wait: bool) -> io::Result<usize> {
    let iov = [
        io::IoSlice::new(parts.first().copied().unwrap_or(&[])),
        io::IoSlice::new(parts.get(1).copied().unwrap_or(&[])),
    ];
    let iov = &iov[..parts.len().min(2)];
    assert!(parts.len() <= 2, "a header and a payload at most");
    let mut flags = SendFlags::NOSIGNAL;
    if !wait {
        flags |= SendFlags::DONTWAIT;
    }
    loop {
        let mut control = rustix::net::SendAncillaryBuffer::default();
        match rustix::net::sendmsg(&fd, iov, &mut control, flags) {
            Ok(n) => return Ok(n),
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

/// Consume the first record of a message socket into `head` (its first
/// `head.len()` bytes) and a new payload buffer of `len - head.len()`
/// bytes, where `len` is its whole length from [`record_len`]: `Some((head
/// bytes received, payload))`, or `None` at the end. Never waits.
pub fn recv_split(fd: impl AsFd, head: &mut [u8], len: usize) -> io::Result<Option<(usize, Vec<u8>)>> {
    let mut body = vec![0u8; len.saturating_sub(head.len())];
    let mut space = [MaybeUninit::<u8>::uninit(); CRED_SPACE];
    loop {
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let mut iov = [io::IoSliceMut::new(head), io::IoSliceMut::new(&mut body)];
        match rustix::net::recvmsg(fd.as_fd(), &mut iov, &mut control, RecvFlags::DONTWAIT) {
            Ok(m) => {
                if !control.drain().any(|c| matches!(c, RecvAncillaryMessage::ScmCredentials(_))) {
                    return Ok(None);
                }
                let h = m.bytes.min(head.len());
                body.truncate(m.bytes - h);
                return Ok(Some((h, body)));
            }
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

/// Writable now (or within `timeout_ms`): room in the send buffer, or the
/// connection's end (a send then fails at once).
pub fn writable(fd: impl AsFd, timeout_ms: Option<u32>) -> io::Result<bool> {
    let mut fds = [PollFd::new(&fd, PollFlags::OUT)];
    let t = timeout_ms
        .map(|ms| rustix::time::Timespec { tv_sec: (ms / 1000) as i64, tv_nsec: ((ms % 1000) as i64) * 1_000_000 });
    loop {
        match rustix::event::poll(&mut fds, t.as_ref()) {
            Ok(_) => return Ok(!fds[0].revents().is_empty()),
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

/// The socket's send buffer (`SO_SNDBUF`, as the kernel doubled it).
pub fn send_buffer(fd: impl AsFd) -> io::Result<usize> {
    Ok(rustix::net::sockopt::socket_send_buffer_size(fd)?)
}

/// Up to `max` queued bytes of a stream socket, not consumed; never waits.
pub fn peek_stream(fd: impl AsFd, max: usize) -> io::Result<Vec<u8>> {
    let mut buf = vec![0u8; max];
    if max == 0 {
        return Ok(buf);
    }
    let n = loop {
        match rustix::net::recv(&fd, &mut buf[..], RecvFlags::PEEK | RecvFlags::DONTWAIT) {
            Ok((n, _)) => break n,
            Err(rustix::io::Errno::INTR) => continue,
            Err(rustix::io::Errno::AGAIN) => break 0,
            Err(e) => return Err(e.into()),
        }
    };
    buf.truncate(n);
    Ok(buf)
}

/// The bytes queued for reading (`SIOCINQ`): for a message socket, the sum
/// of the queued records' lengths.
pub fn queued(fd: impl AsFd) -> io::Result<u64> {
    crate::pipe::available(fd)
}

/// Is the process at the other end of a stream socket this user's (D1326)?
pub fn peer_is_this_user(fd: impl AsFd) -> bool {
    rustix::net::sockopt::socket_peercred(fd).is_ok_and(|c| c.uid == rustix::process::getuid())
}

/// End a listening socket: a thread waiting in its accept comes back with an
/// error (D1326).
pub fn shut_listener(listener: impl AsFd) {
    let _ = rustix::net::shutdown(listener, Shutdown::Both);
}

/// A connected pair (tests).
pub fn pair(kind: Kind) -> io::Result<(OwnedFd, OwnedFd)> {
    let (a, b) = rustix::net::socketpair(AddressFamily::UNIX, socket_type(kind), SocketFlags::CLOEXEC, None)?;
    prepare(&a, kind)?;
    prepare(&b, kind)?;
    Ok((a, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn dir() -> (std::path::PathBuf, std::fs::File) {
        let p = std::env::temp_dir().join(format!("minwine-sock-{}-{}", std::process::id(), rand_suffix()));
        std::fs::create_dir_all(&p).unwrap();
        let f = std::fs::File::open(&p).unwrap();
        (p, f)
    }

    fn rand_suffix() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        N.fetch_add(1, Ordering::Relaxed)
    }

    #[test]
    fn a_shut_listener_ends_its_accept_and_a_pair_is_this_user_s() {
        use std::os::linux::net::SocketAddrExt;
        use std::os::unix::net::{SocketAddr, UnixListener};
        let name = format!("minwine-shut-{}-{}", std::process::id(), rand_suffix());
        let l = UnixListener::bind_addr(&SocketAddr::from_abstract_name(&name).unwrap()).unwrap();
        std::thread::scope(|s| {
            let accept = s.spawn(|| l.accept().is_err());
            std::thread::sleep(std::time::Duration::from_millis(50));
            shut_listener(&l);
            assert!(accept.join().unwrap());
        });
        let (a, _b) = pair(Kind::Stream).unwrap();
        assert!(peer_is_this_user(&a));
    }

    #[test]
    fn a_listener_queues_one_client_and_refuses_after_accept() {
        let (p, d) = dir();
        let l = listen_at(d.as_fd(), "s0", Kind::Stream).unwrap();
        assert!(accept_one(&l).unwrap().is_none(), "nothing queued");
        let c1 = connect_at(d.as_fd(), "s0", Kind::Stream).unwrap();
        let e = connect_at(d.as_fd(), "s0", Kind::Stream).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(11), "backlog 0 queues one connection");
        let a = accept_one(&l).unwrap().expect("the queued client");
        let e = connect_at(d.as_fd(), "s0", Kind::Stream).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(111), "a listener that accepted refuses");
        let e = connect_at(d.as_fd(), "s1", Kind::Stream).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(2), "no socket file");
        let e = connect_at(d.as_fd(), "s0", Kind::SeqPacket).unwrap_err();
        assert!(matches!(e.raw_os_error(), Some(91 | 111)), "another kind: {e}");
        let mut a = std::fs::File::from(a);
        let mut c1 = std::fs::File::from(c1);
        c1.write_all(b"abc").unwrap();
        let mut buf = [0u8; 8];
        assert_eq!(a.read(&mut buf).unwrap(), 3);
        drop((l, a, c1));
        std::fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn a_long_directory_path_is_reached_through_its_descriptor() {
        let (p, _) = dir();
        let long = p.join("x".repeat(200));
        std::fs::create_dir_all(&long).unwrap();
        let d = std::fs::File::open(&long).unwrap();
        let l = listen_at(d.as_fd(), "s7", Kind::SeqPacket).unwrap();
        assert!(long.join("s7").exists());
        let _c = connect_at(d.as_fd(), "s7", Kind::SeqPacket).unwrap();
        assert!(accept_one(&l).unwrap().is_some());
        std::fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn records_keep_boundaries_and_an_empty_one_is_not_the_end() {
        let _forks = crate::test_forks::closing();
        let (a, b) = pair(Kind::SeqPacket).unwrap();
        send_record(&a, b"hello").unwrap();
        send_record(&a, b"").unwrap();
        send_record(&a, b"world!!").unwrap();
        assert_eq!(queued(&b).unwrap(), 12);
        assert_eq!(record_len(&b, false).unwrap(), Some(5));
        assert_eq!(peek_record(&b, 3).unwrap().unwrap(), b"hel");
        assert_eq!(recv_record(&b, 5, false).unwrap().unwrap(), b"hello");
        assert_eq!(record_len(&b, false).unwrap(), Some(0), "an empty message");
        assert_eq!(recv_record(&b, 0, false).unwrap().unwrap(), b"");
        assert_eq!(record_len(&b, false).unwrap(), Some(7));
        assert_eq!(recv_record(&b, 7, false).unwrap().unwrap(), b"world!!");
        assert_eq!(record_len(&b, false).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        send_record(&a, b"").unwrap();
        drop(a);
        assert_eq!(record_len(&b, false).unwrap(), Some(0), "the empty message before the end");
        recv_record(&b, 0, false).unwrap();
        assert_eq!(record_len(&b, false).unwrap(), None, "then the end");
        assert_eq!(recv_record(&b, 4, false).unwrap(), None);
    }

    #[test]
    fn a_record_sent_in_parts_is_one_record_and_splits_on_receipt() {
        let _forks = crate::test_forks::closing();
        let (a, b) = pair(Kind::SeqPacket).unwrap();
        assert_eq!(send_parts(&a, &[b"M", b"hello"], false).unwrap(), 6);
        assert_eq!(send_parts(&a, &[b"M"], false).unwrap(), 1);
        assert_eq!(record_len(&b, false).unwrap(), Some(6), "one record of header and payload");
        let mut head = [0u8; 1];
        let (h, body) = recv_split(&b, &mut head, 6).unwrap().unwrap();
        assert_eq!((h, &head, body.as_slice()), (1, b"M", &b"hello"[..]));
        let (h, body) = recv_split(&b, &mut head, 1).unwrap().unwrap();
        assert_eq!((h, body.len()), (1, 0), "a header alone");
        assert_eq!(recv_split(&b, &mut head, 1).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        assert!(writable(&a, Some(0)).unwrap());
        drop(a);
        assert_eq!(recv_split(&b, &mut head, 1).unwrap(), None, "the end");
    }

    #[test]
    fn replace_swaps_the_description_behind_a_number() {
        let (a, b) = pair(Kind::Stream).unwrap();
        let (c, d) = pair(Kind::Stream).unwrap();
        let mut fa = std::fs::File::from(a);
        let raw = fa.as_raw_fd();
        replace(fa.as_fd(), c).unwrap();
        assert_eq!(fa.as_raw_fd(), raw, "the number stays");
        fa.write_all(b"z").unwrap();
        let mut buf = [0u8; 1];
        assert_eq!(std::fs::File::from(d).read(&mut buf).unwrap(), 1, "writes reach the new peer");
        drop(b);
    }

    #[test]
    fn shutdown_wakes_a_blocked_reader_with_the_end() {
        let (a, b) = pair(Kind::Stream).unwrap();
        let b = std::sync::Arc::new(std::fs::File::from(b));
        let r = b.clone();
        let t = std::thread::spawn(move || {
            let mut buf = [0u8; 4];
            (&*r).read(&mut buf).unwrap()
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
        shutdown_both(b.as_fd());
        assert_eq!(t.join().unwrap(), 0);
        drop(a);
    }
}
