//! memfd and socketpair capability probes (M9 Task 02; the sealed bootstrap
//! metadata of Task 13 and its `SCM_RIGHTS` transfer). Built on `rustix`.
//!
//! The probes create the objects, check the seal support, and close them.
//! Nothing is written.

use std::io;
use std::os::fd::OwnedFd;

use rustix::fs::{MemfdFlags, SealFlags};
use rustix::net::{AddressFamily, SocketFlags, SocketType};

/// Create a sealable close-on-exec memfd and check that it reports seals.
pub fn memfd_sealable() -> io::Result<OwnedFd> {
    let fd = rustix::fs::memfd_create("minwine-probe", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING)?;
    let _seals: SealFlags = rustix::fs::fcntl_get_seals(&fd)?;
    Ok(fd)
}

/// Create a connected `AF_UNIX` `SOCK_SEQPACKET` pair (close-on-exec), the
/// transport for the bootstrap socket and its `SCM_RIGHTS` descriptors.
pub fn socketpair() -> io::Result<(OwnedFd, OwnedFd)> {
    rustix::net::socketpair(AddressFamily::UNIX, SocketType::SEQPACKET, SocketFlags::CLOEXEC, None)
        .map_err(io::Error::from)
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
}
