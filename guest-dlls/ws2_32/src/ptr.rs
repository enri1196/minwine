//! ws2_32.dll's guest-memory boundary: guest_common's helpers, and the
//! address of one of ws2_32's own buffers as the gate's argument. Every
//! pointer the program passes is a number read and written through
//! guest_common (D14: a bad one faults in the guest, as on Windows).

use nt_types::Ptr;

pub use guest_common::ptr::*;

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

/// Call the condition function of `WSAAccept` at `f`: `int CALLBACK
/// (LPWSABUF, LPWSABUF, LPQOS, LPQOS, LPWSABUF, LPWSABUF, GROUP *,
/// DWORD_PTR)`.
pub fn condition(f: u64, a: [u64; 8]) -> i32 {
    type Condition = extern "system" fn(Ptr, Ptr, Ptr, Ptr, Ptr, Ptr, Ptr, Ptr) -> i32;
    let a = a.map(nt_types::narrow);
    GuestFn::<Condition>::new(f).call((a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]))
}
