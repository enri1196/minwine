//! ws2_32.dll's guest-memory boundary: guest_common's helpers. Every pointer the program passes is a number read and written through
//! guest_common (D14: a bad one faults in the guest, as on Windows).

pub use guest_common::ptr::*;

use crate::lookup::{HLookup, HNameLookup};
use crate::sock::WsaProtocolInfoA;

/// How an answer gets into the program's memory: whether all of it was there.
/// [`copy_out`] on the thread of the call, `kernel::write` on another one.
pub type CopyOut = fn(GuestPtr<u8>, &[u8]) -> bool;

/// Write `from` at `to`; a bad pointer is the calling thread's exception (D14).
pub fn copy_out(to: GuestPtr<u8>, from: &[u8]) -> bool {
    write_bytes(to, from);
    true
}

// SAFETY: the bytes of a `WSAPROTOCOL_INFOA`; every value of them is one.
unsafe impl Pod for WsaProtocolInfoA {}
// SAFETY: a number; every value of it is one.
unsafe impl Pod for HLookup {}
// SAFETY: as above.
unsafe impl Pod for HNameLookup {}
