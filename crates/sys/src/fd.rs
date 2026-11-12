//! memfd and socketpair capability probes (M9 Task 02; the sealed bootstrap
//! metadata of Task 13 and its `SCM_RIGHTS` transfer). Built on `rustix`.
//!
//! The memfd probe creates a sealable memfd and adds a seal (R8). The socket
//! probe passes a memfd across an `AF_UNIX` socket with `SCM_RIGHTS` and checks
//! that the received descriptor names the same file (R9). Nothing else is written.

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::fs::{MemfdFlags, SealFlags};
use rustix::net::{
    AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage,
    SendFlags, SocketFlags, SocketType,
};

/// Create a sealable close-on-exec memfd, add the `SHRINK` seal, and check that
/// the seal is reported.
pub fn memfd_sealable() -> io::Result<OwnedFd> {
    let fd = rustix::fs::memfd_create("minwine-probe", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING)?;
    rustix::fs::fcntl_add_seals(&fd, SealFlags::SHRINK)?;
    let seals: SealFlags = rustix::fs::fcntl_get_seals(&fd)?;
    if !seals.contains(SealFlags::SHRINK) {
        return Err(io::Error::other("memfd does not report the SHRINK seal"));
    }
    Ok(fd)
}

/// Create a connected `AF_UNIX` `SOCK_SEQPACKET` pair (close-on-exec), the
/// transport for the bootstrap socket and its `SCM_RIGHTS` descriptors.
pub fn socketpair() -> io::Result<(OwnedFd, OwnedFd)> {
    rustix::net::socketpair(AddressFamily::UNIX, SocketType::SEQPACKET, SocketFlags::CLOEXEC, None)
        .map_err(io::Error::from)
}

/// Send a memfd over a socketpair with `SCM_RIGHTS` and check that the received
/// descriptor refers to the same file (same device and inode).
pub fn scm_rights_probe() -> io::Result<()> {
    let (sender, receiver) = socketpair()?;
    let file = memfd_sealable()?;
    let original = rustix::fs::fstat(&file).map_err(io::Error::from)?;

    let mut send_space = [std::mem::MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut send_buf = SendAncillaryBuffer::new(&mut send_space);
    let fds = [file.as_fd()];
    if !send_buf.push(SendAncillaryMessage::ScmRights(&fds)) {
        return Err(io::Error::other("SCM_RIGHTS control buffer is too small"));
    }
    rustix::net::sendmsg(&sender, &[std::io::IoSlice::new(b"fd")], &mut send_buf, SendFlags::empty())
        .map_err(io::Error::from)?;

    let mut data = [0u8; 2];
    let mut recv_space = [std::mem::MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut recv_buf = RecvAncillaryBuffer::new(&mut recv_space);
    rustix::net::recvmsg(&receiver, &mut [std::io::IoSliceMut::new(&mut data)], &mut recv_buf, RecvFlags::CMSG_CLOEXEC)
        .map_err(io::Error::from)?;

    let mut received = None;
    for message in recv_buf.drain() {
        if let RecvAncillaryMessage::ScmRights(fds) = message {
            received = fds.into_iter().next();
        }
    }
    let received = received.ok_or_else(|| io::Error::other("no descriptor arrived with SCM_RIGHTS"))?;
    let copy = rustix::fs::fstat(&received).map_err(io::Error::from)?;
    if (copy.st_dev, copy.st_ino) != (original.st_dev, original.st_ino) {
        return Err(io::Error::other("the received descriptor names a different file"));
    }
    Ok(())
}

/// The seals a bootstrap metadata memfd carries (D271): its size and contents
/// are fixed, and no seal can be removed.
const BOOT_SEALS: SealFlags = SealFlags::SHRINK.union(SealFlags::GROW).union(SealFlags::WRITE).union(SealFlags::SEAL);

/// Most descriptors one `SCM_RIGHTS` message carries (the kernel's `SCM_MAX_FD`).
pub const MAX_FDS_PER_MESSAGE: usize = 253;

/// A close-on-exec memfd holding exactly `bytes`, sealed against any change
/// (D271).
pub fn sealed_memfd(name: &str, bytes: &[u8]) -> io::Result<OwnedFd> {
    let fd = rustix::fs::memfd_create(name, MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING)?;
    let mut done = 0;
    while done < bytes.len() {
        let n = rustix::io::write(&fd, &bytes[done..])?;
        if n == 0 {
            return Err(io::Error::from(io::ErrorKind::WriteZero));
        }
        done += n;
    }
    rustix::fs::fcntl_add_seals(&fd, BOOT_SEALS)?;
    Ok(fd)
}

/// The contents of a memfd [`sealed_memfd`] made: refused unless it carries
/// every seal, its size is `expected` and at most `max` bytes.
pub fn read_sealed(fd: BorrowedFd<'_>, expected: u64, max: u64) -> io::Result<Vec<u8>> {
    let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_string());
    let seals = rustix::fs::fcntl_get_seals(fd).map_err(|_| invalid("not a sealable memfd"))?;
    if !seals.contains(BOOT_SEALS) {
        return Err(invalid("the memfd is not fully sealed"));
    }
    let size = rustix::fs::fstat(fd)?.st_size as u64;
    if size != expected || size > max {
        return Err(invalid("the memfd size is not the announced length"));
    }
    let mut out = vec![0u8; size as usize];
    let mut done = 0;
    while done < out.len() {
        let n = rustix::io::pread(fd, &mut out[done..], done as u64)?;
        if n == 0 {
            return Err(invalid("short memfd"));
        }
        done += n;
    }
    Ok(out)
}

/// Send one `SOCK_SEQPACKET` message: `data` and, with `SCM_RIGHTS`, `fds`
/// (at most [`MAX_FDS_PER_MESSAGE`]). The descriptors stay open here.
pub fn send_with_fds(sock: BorrowedFd<'_>, data: &[u8], fds: &[BorrowedFd<'_>]) -> io::Result<()> {
    if fds.len() > MAX_FDS_PER_MESSAGE {
        return Err(io::Error::from_raw_os_error(22));
    }
    let mut space = [std::mem::MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(MAX_FDS_PER_MESSAGE))];
    let mut buf = SendAncillaryBuffer::new(&mut space);
    if !fds.is_empty() && !buf.push(SendAncillaryMessage::ScmRights(fds)) {
        return Err(io::Error::other("SCM_RIGHTS control buffer is too small"));
    }
    let n = rustix::net::sendmsg(sock, &[std::io::IoSlice::new(data)], &mut buf, SendFlags::NOSIGNAL)?;
    if n != data.len() {
        return Err(io::Error::from(io::ErrorKind::WriteZero));
    }
    Ok(())
}

/// One received message: its bytes, its descriptors (close-on-exec), and
/// whether the kernel cut its data or its descriptors.
#[derive(Debug)]
pub struct Received {
    pub len: usize,
    pub fds: Vec<OwnedFd>,
    pub truncated: bool,
}

/// Receive one message into `buf`, with up to [`MAX_FDS_PER_MESSAGE`]
/// descriptors. `len` 0 with no descriptors is the peer's end.
pub fn recv_with_fds(sock: BorrowedFd<'_>, buf: &mut [u8]) -> io::Result<Received> {
    let mut space = [std::mem::MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(MAX_FDS_PER_MESSAGE))];
    let mut cmsg = RecvAncillaryBuffer::new(&mut space);
    let r = rustix::net::recvmsg(sock, &mut [std::io::IoSliceMut::new(buf)], &mut cmsg, RecvFlags::CMSG_CLOEXEC)?;
    let mut fds = Vec::new();
    for message in cmsg.drain() {
        if let RecvAncillaryMessage::ScmRights(received) = message {
            fds.extend(received);
        }
    }
    let truncated = r.flags.intersects(rustix::net::ReturnFlags::TRUNC | rustix::net::ReturnFlags::CTRUNC);
    Ok(Received { len: r.bytes.min(buf.len()), fds, truncated })
}

/// Set or clear `FD_CLOEXEC` on `fd` (a test harness handing a socket to a
/// child it starts with `std::process::Command`).
pub fn set_cloexec(fd: BorrowedFd<'_>, on: bool) -> io::Result<()> {
    let flags = if on { rustix::io::FdFlags::CLOEXEC } else { rustix::io::FdFlags::empty() };
    rustix::io::fcntl_setfd(fd, flags).map_err(io::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memfd_is_sealable_and_closes() {
        drop(memfd_sealable().expect("memfd_create with MFD_ALLOW_SEALING on Linux 3.17+"));
    }

    #[test]
    fn socketpair_creates_two_descriptors_and_closes_both() {
        let (a, b) = socketpair().expect("socketpair(AF_UNIX) on Linux");
        drop((a, b));
    }

    #[test]
    fn a_sealed_memfd_reads_back_and_refuses_changes() {
        let fd = sealed_memfd("minwine-test", b"hello sealed").unwrap();
        assert_eq!(read_sealed(fd.as_fd(), 12, 100).unwrap(), b"hello sealed");
        assert!(read_sealed(fd.as_fd(), 11, 100).is_err(), "wrong length");
        assert!(read_sealed(fd.as_fd(), 12, 4).is_err(), "too long");
        assert!(rustix::io::write(&fd, b"x").is_err(), "F_SEAL_WRITE");
        let open = memfd_sealable().unwrap();
        assert!(read_sealed(open.as_fd(), 0, 100).is_err(), "not fully sealed");
        let (a, _b) = socketpair().unwrap();
        assert!(read_sealed(a.as_fd(), 0, 100).is_err(), "not a memfd");
    }

    #[test]
    fn batches_of_descriptors_cross_and_truncation_is_reported() {
        let (a, b) = socketpair().unwrap();
        let files: Vec<OwnedFd> = (0..MAX_FDS_PER_MESSAGE).map(|_| memfd_sealable().unwrap()).collect();
        let borrowed: Vec<BorrowedFd<'_>> = files.iter().map(|f| f.as_fd()).collect();
        send_with_fds(a.as_fd(), b"batch", &borrowed).unwrap();
        let mut buf = [0u8; 16];
        let r = recv_with_fds(b.as_fd(), &mut buf).unwrap();
        assert_eq!((&buf[..r.len], r.fds.len(), r.truncated), (&b"batch"[..], MAX_FDS_PER_MESSAGE, false));
        assert!(send_with_fds(a.as_fd(), b"x", &[a.as_fd(); MAX_FDS_PER_MESSAGE + 1]).is_err());
        send_with_fds(a.as_fd(), b"0123456789", &[]).unwrap();
        let mut small = [0u8; 4];
        let r = recv_with_fds(b.as_fd(), &mut small).unwrap();
        assert!(r.truncated, "MSG_TRUNC");
        drop(a);
        let r = recv_with_fds(b.as_fd(), &mut buf).unwrap();
        assert_eq!((r.len, r.fds.len()), (0, 0), "end of stream");
    }

    #[test]
    fn a_memfd_crosses_a_socketpair_with_scm_rights() {
        scm_rights_probe().expect("SCM_RIGHTS round trip of a memfd");
    }
}
