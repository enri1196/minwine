//! ws2_32.dll's guest-memory boundary: guest_common's helpers, and the
//! address of one of ws2_32's own buffers as the gate's argument. Every
//! pointer the program passes is a number read and written through
//! guest_common (D14: a bad one faults in the guest, as on Windows).

pub use guest_common::ptr::*;

use crate::lookup::{HLookup, HNameLookup};
use crate::sock::WsaProtocolInfoA;

/// The address of `b`'s first byte, as `MinwineSocket`'s input or output
/// argument; 0 for an empty buffer.
pub fn buf_addr(b: &[u8]) -> u64 {
    if b.is_empty() { 0 } else { b.as_ptr() as u64 }
}

/// The address of `b`'s first byte, for an output the gate writes; 0 for
/// an empty buffer.
pub fn buf_addr_mut(b: &mut [u8]) -> u64 {
    if b.is_empty() { 0 } else { b.as_mut_ptr() as u64 }
}

/// `dst.len()` bytes of guest memory at `src`, copied in.
pub fn read_in(src: u64, dst: &mut [u8]) {
    read_bytes_into(GuestPtr::new(src), dst)
}

/// `src` copied out to guest memory at `dst`.
pub fn write_out(dst: u64, src: &[u8]) {
    write_bytes(GuestPtr::new(dst), src)
}

// SAFETY: the bytes of a `WSAPROTOCOL_INFOA`; every value of them is one.
unsafe impl Pod for WsaProtocolInfoA {}
// SAFETY: a number; every value of it is one.
unsafe impl Pod for HLookup {}
// SAFETY: as above.
unsafe impl Pod for HNameLookup {}
