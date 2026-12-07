//! `BCryptGenRandom`'s argument rules and device requests (D571 items 6 and
//! 7, D574 item 8, D575 item 5, D576 item 5).

use crate::class;
use crate::state::State;
use crate::status::*;

/// `BCRYPT_RNG_USE_ENTROPY_IN_BUFFER`: ignored since Windows 8.
pub const USE_ENTROPY_IN_BUFFER: u32 = 0x1;
/// `BCRYPT_USE_SYSTEM_PREFERRED_RNG`: only with a NULL handle.
pub const USE_SYSTEM_PREFERRED_RNG: u32 = 0x2;

/// `IOCTL_KSEC_RNG` on `\Device\CNG` (D571, D575).
pub const IOCTL_KSEC_RNG: u32 = 0x0039_0004;
/// The most one device request serves (D575 item 5).
pub const MAX_REQUEST: u32 = 64 << 20;

/// The flags, before a handle is looked at (`rng-*`). A NULL handle needs
/// bit 2, else `STATUS_INVALID_HANDLE` whatever else is set (r3's flag 8,
/// D577); with it, only bits 1 and 2 are known. A handle knows only bit 1.
pub fn check_flags(handle_null: bool, flags: u32) -> Result<(), u32> {
    if handle_null {
        if flags & USE_SYSTEM_PREFERRED_RNG == 0 {
            Err(INVALID_HANDLE)
        } else if flags & !(USE_ENTROPY_IN_BUFFER | USE_SYSTEM_PREFERRED_RNG) != 0 {
            Err(INVALID_PARAMETER)
        } else {
            Ok(())
        }
    } else if flags & !USE_ENTROPY_IN_BUFFER != 0 {
        Err(INVALID_PARAMETER)
    } else {
        Ok(())
    }
}

/// An algorithm handle generates only if its class is RNG (RNG,
/// FIPS186DSARNG, DUALECRNG: all read the device, D570 item 4); any other
/// is `STATUS_INVALID_HANDLE`.
pub fn check_handle(s: &State) -> Result<(), u32> {
    if s.class() == class::RNG { Ok(()) } else { Err(INVALID_HANDLE) }
}

/// The buffer, after the handle: NULL is `STATUS_INVALID_PARAMETER` even
/// with length 0; length 0 succeeds and writes nothing (`Ok(false)`).
pub fn check_buffer(buffer_null: bool, len: u32) -> Result<bool, u32> {
    if buffer_null { Err(INVALID_PARAMETER) } else { Ok(len != 0) }
}

/// The device requests that fill `len` bytes: (offset, length) pairs of at
/// most [`MAX_REQUEST`] bytes, in order.
pub fn requests(len: u32) -> impl Iterator<Item = (u32, u32)> {
    (0..len.div_ceil(MAX_REQUEST)).map(move |i| {
        let off = i * MAX_REQUEST;
        (off, (len - off).min(MAX_REQUEST))
    })
}

/// `ProcessPrng`'s device requests (D737): as [`requests`], for a `SIZE_T`
/// length, so a request never crosses 64 MiB and the offsets are 64-bit.
pub fn requests_sized(len: u64) -> impl Iterator<Item = (u64, u32)> {
    let max = u64::from(MAX_REQUEST);
    (0..len.div_ceil(max)).map(move |i| {
        let off = i * max;
        (off, (len - off).min(max) as u32)
    })
}
