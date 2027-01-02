//! The program's `sockaddr`s (D1441): one that a call reads, and a buffer
//! that a call answers in, looked at before anything is taken for it.

use nt_types::socket::{Addr, family};
use winsock::proto::{self, SOCKADDR_IN_SIZE, SOCKADDR_IN6_SIZE};

use crate::error::{R, WSAEFAULT};
use crate::ptr::{self, GuestPtr};

/// A `struct sockaddr`, whose size its family says.
pub struct SockAddr;

/// The program's `sockaddr` of `len` bytes.
pub fn read(at: GuestPtr<SockAddr>, len: i32) -> R<Addr> {
    let len = usize::try_from(len).map_err(|_| WSAEFAULT)?;
    if at.is_null() {
        return Err(WSAEFAULT);
    }
    let mut b = [0u8; SOCKADDR_IN6_SIZE];
    let n = len.min(b.len());
    ptr::read_bytes_into(at.cast(), &mut b[..n]);
    Ok(proto::sockaddr_from(&b[..n])?)
}

/// The family, `AF_*`, that the `sockaddr` at `at` gives.
pub fn family_at(at: GuestPtr<SockAddr>) -> i32 {
    let mut b = [0u8; 2];
    ptr::read_bytes_into(at.cast(), &mut b);
    u16::from_ne_bytes(b).into()
}

/// The bytes of a `sockaddr` of the family `fam`.
pub fn size(fam: u32) -> usize {
    if fam == family::V6 { SOCKADDR_IN6_SIZE } else { SOCKADDR_IN_SIZE }
}

/// The size of the `sockaddr` at `at`, by its family.
pub fn length_at(at: GuestPtr<SockAddr>) -> usize {
    size(proto::family_from(family_at(at)).unwrap_or(family::UNSPEC))
}

/// A buffer for an address, and where its size is and goes.
#[derive(Clone, Copy)]
pub struct AddressOut {
    at: GuestPtr<SockAddr>,
    len: GuestPtr<i32>,
}

impl AddressOut {
    /// `None` for a NULL buffer: the program does not ask for the address.
    pub fn new(at: GuestPtr<SockAddr>, len: GuestPtr<i32>) -> Option<AddressOut> {
        (!at.is_null()).then_some(AddressOut { at, len })
    }

    /// `WSAEFAULT` unless `*len` holds an address of the family that `fam`
    /// finds. That is asked only when the size does not say enough by itself.
    /// The size is read once, and both places are touched here: a bad one
    /// faults before a connection or a datagram is taken (D1441).
    pub fn room(self, fam: impl FnOnce() -> R<u32>) -> R<Room> {
        if self.len.is_null() {
            return Err(WSAEFAULT);
        }
        let len = usize::try_from(self.len.read()).unwrap_or(0);
        let need = if len >= SOCKADDR_IN6_SIZE { SOCKADDR_IN_SIZE } else { size(fam()?) };
        if len < need {
            return Err(WSAEFAULT);
        }
        self.at.cast::<[u8; SOCKADDR_IN_SIZE]>().probe_write();
        self.len.probe_write();
        Ok(Room(self))
    }
}

/// A buffer that was found to hold the address to come.
#[derive(Clone, Copy)]
pub struct Room(AddressOut);

impl Room {
    /// `a` and its size; nothing for an address of no family, which a peer
    /// without a name has.
    pub fn write(self, a: &Addr) {
        let (bytes, n) = proto::sockaddr_to(a);
        if n != 0 {
            ptr::write_bytes(self.0.at.cast(), &bytes[..n]);
            self.0.len.write(n as i32);
        }
    }

    /// Where the address and its size go, for an overlapped call to write.
    pub fn place(self) -> (u64, u64) {
        (self.0.at.addr(), self.0.len.addr()) // raw-address: the request has it as a number
    }
}
