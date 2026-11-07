//! memfd and socketpair capability probes (M9 Task 02; the sealed bootstrap
//! metadata of Task 13 and its `SCM_RIGHTS` transfer). Built on `rustix`.
//!
//! The memfd probe creates a sealable memfd and adds a seal (R8). The socket
//! probe passes a memfd across an `AF_UNIX` socket with `SCM_RIGHTS` and checks
//! that the received descriptor names the same file (R9). Nothing else is written.

use std::io;
use std::os::fd::{AsFd, OwnedFd};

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
    fn a_memfd_crosses_a_socketpair_with_scm_rights() {
        scm_rights_probe().expect("SCM_RIGHTS round trip of a memfd");
    }
}
