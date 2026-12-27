//! Bytes and strings on the process heap: the program's UTF-16, the host's
//! UTF-8. Each function reports a lack of memory.

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr, GuestSlice};

use crate::{ERROR_NOT_ENOUGH_MEMORY, ProcessHeap};

pub type Bytes = Vec<u8, ProcessHeap>;

pub fn bytes() -> Bytes {
    Vec::new_in(ProcessHeap::new())
}

/// `n` zero bytes, for a call that fills them in.
pub fn room(n: usize) -> Result<Bytes, u32> {
    let mut v = room_for(n)?;
    v.resize(n, 0);
    Ok(v)
}

pub fn push(dst: &mut Bytes, s: &[u8]) -> Result<(), u32> {
    dst.try_reserve(s.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    dst.extend_from_slice(s);
    Ok(())
}

/// None yet, with room for `n`.
pub fn room_for(n: usize) -> Result<Bytes, u32> {
    let mut v = bytes();
    v.try_reserve_exact(n).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    Ok(v)
}

pub fn copy(s: &[u8]) -> Result<Bytes, u32> {
    let mut v = room_for(s.len())?;
    v.extend_from_slice(s);
    Ok(v)
}

/// Take the first `n` bytes off, in place.
pub fn remove_first(v: &mut Bytes, n: usize) {
    v.copy_within(n.., 0);
    v.truncate(v.len() - n);
}

/// The program's bytes.
pub fn copy_in(s: GuestSlice<u8>) -> Result<Bytes, u32> {
    let mut v = room(s.len())?;
    s.read_into(&mut v);
    Ok(v)
}

/// The program's UTF-16 as UTF-8, an unpaired surrogate as U+FFFD.
pub fn utf8(s: GuestSlice<u16>) -> Result<Bytes, u32> {
    let mut out = bytes();
    for c in char::decode_utf16(s.iter()) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        push(&mut out, c.encode_utf8(&mut [0u8; 4]).as_bytes())?;
    }
    Ok(out)
}

/// [`utf8`] of a NUL-terminated string; NULL is the empty one.
pub fn utf8_or_empty(s: GuestPtr<u16>) -> Result<Bytes, u32> {
    if s.is_null() { Ok(bytes()) } else { utf8(ptr::wide_str(s)) }
}

/// UTF-8 as UTF-16.
pub fn utf16(s: &[u8]) -> Result<Vec<u16, ProcessHeap>, u32> {
    let mut v = Vec::new_in(ProcessHeap::new());
    // No more units than bytes, and room for a NUL.
    v.try_reserve_exact(s.len() + 1).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    v.extend(core::str::from_utf8(s).unwrap_or("").encode_utf16());
    Ok(v)
}
