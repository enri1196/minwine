//! crypt32's `unsafe`: that its handles can be copied to and from guest
//! memory (D1340).

pub use guest_common::ptr::*;

use nt_types::abi::Plain;

use crate::handle::{HBcryptAlg, HBcryptHash, HBcryptKey, HCertChainEngine, HCertStore, HCryptMsg};

// SAFETY: a `#[repr(transparent)]` `Ptr`: no padding, and any bits are a value.
unsafe impl Pod for HCertStore {}
// SAFETY: as above.
unsafe impl Pod for HCryptMsg {}
// SAFETY: as above.
unsafe impl Pod for HCertChainEngine {}
// SAFETY: as above.
unsafe impl Pod for HBcryptAlg {}
// SAFETY: as above.
unsafe impl Pod for HBcryptHash {}
// SAFETY: as above.
unsafe impl Pod for HBcryptKey {}

/// The address of `s`, for a function that only reads it.
pub fn start_of<T>(s: &[T]) -> GuestPtr<T> {
    GuestPtr::new(s.as_ptr() as u64)
}

/// The address of `s`, for a function that fills it in.
pub fn start_of_mut<T>(s: &mut [T]) -> GuestPtr<T> {
    GuestPtr::new(s.as_mut_ptr() as u64)
}

/// The structure at `p`.
pub fn read_struct<T: Plain>(p: GuestPtr<T>) -> Option<T> {
    const { assert!(T::SIZE <= 96) };
    let mut raw = [0u8; 96];
    read_bytes_into(p.cast(), &mut raw[..T::SIZE]);
    T::read_from(&raw[..T::SIZE])
}

/// The NUL-terminated string at `p` in `buf`, cut at the buffer's end.
pub fn read_text(p: GuestPtr<u8>, buf: &mut [u8]) -> &[u8] {
    let n = strlen(p.addr()).min(buf.len());
    read_bytes_into(p, &mut buf[..n]);
    &buf[..n]
}
