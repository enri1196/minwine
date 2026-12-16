//! Strings: the caller's UTF-16 and ANSI in, the host's UTF-8, and the
//! documented `ERROR_MORE_DATA` protocol out.

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr, GuestSlice};

use crate::host::{self, Bytes};
use crate::imports::{self as k, ProcessHeap};
use crate::{ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, ERROR_NOT_ENOUGH_MEMORY, ERROR_SUCCESS};

pub(crate) type Wide = Vec<u16, ProcessHeap>;

/// `CP_ACP`.
const CP_ACP: u32 = 0;

pub(crate) fn wide() -> Wide {
    Vec::new_in(ProcessHeap::new())
}

pub(crate) fn copy(w: &[u16]) -> Option<Wide> {
    let mut out = wide();
    out.try_reserve_exact(w.len()).ok()?;
    out.extend_from_slice(w);
    Some(out)
}

/// The NUL-terminated UTF-16 string at `addr`; `None` for NULL or with no
/// room.
pub(crate) fn wide_in(addr: u64) -> Option<Wide> {
    if addr == 0 {
        return None;
    }
    let src = ptr::wide_str(GuestPtr::new(addr));
    let mut out = wide();
    out.try_reserve_exact(src.len()).ok()?;
    out.resize(src.len(), 0);
    src.read_into(&mut out);
    Some(out)
}

/// The NUL-terminated ANSI string at `addr`, in UTF-16 through the ANSI
/// code page; `None` for NULL or with no room.
pub(crate) fn ansi_in(addr: u64) -> Option<Wide> {
    if addr == 0 {
        return None;
    }
    let n = ptr::strlen(addr);
    if n == 0 {
        return Some(wide());
    }
    let len = i32::try_from(n).ok()?;
    let need = k::MultiByteToWideChar(CP_ACP, 0, addr, len, 0, 0);
    let mut out = wide();
    out.try_reserve_exact(usize::try_from(need).ok()?).ok()?;
    out.resize(need as usize, 0);
    let got = k::MultiByteToWideChar(CP_ACP, 0, addr, len, out.as_mut_ptr() as u64, need);
    out.truncate(usize::try_from(got).ok()?);
    Some(out)
}

/// UTF-16 as UTF-8, an unpaired surrogate as U+FFFD.
pub(crate) fn utf8_of(w: &[u16]) -> Option<Bytes> {
    let mut out = host::bytes();
    out.try_reserve(w.len() * 3).ok()?;
    for c in char::decode_utf16(w.iter().copied()) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        let mut b = [0u8; 4];
        out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
    }
    Some(out)
}

/// UTF-8 as UTF-16; a malformed sequence as U+FFFD.
pub(crate) fn wide_of_utf8(s: &[u8]) -> Option<Wide> {
    let mut out = wide();
    out.try_reserve(s.len()).ok()?;
    for chunk in s.utf8_chunks() {
        for c in chunk.valid().chars() {
            let mut b = [0u16; 2];
            out.extend_from_slice(c.encode_utf16(&mut b));
        }
        if !chunk.invalid().is_empty() {
            out.push(0xFFFD);
        }
    }
    Some(out)
}

/// `n` in decimal.
pub(crate) fn decimal(n: i32) -> Option<Wide> {
    let mut digits = [0u16; 11];
    let mut len = 0;
    let mut v = i64::from(n).unsigned_abs();
    loop {
        digits[len] = u16::from(b'0') + (v % 10) as u16;
        len += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    let mut out = wide();
    out.try_reserve_exact(len + 1).ok()?;
    if n < 0 {
        out.push(u16::from(b'-'));
    }
    out.extend(digits[..len].iter().rev());
    Some(out)
}

/// Learn's protocol for `n` units of text at `src` (the caller's
/// `szValueBuf` and `pcchValueBuf`, in units of `size` bytes): with room
/// for the text and its NUL, both, the count without the NUL back; with
/// less, `ERROR_MORE_DATA`, the count needed (without the NUL) back, and
/// as much as fits written with a NUL (inferred); with no buffer, the
/// count back and `ERROR_SUCCESS` (inferred: Learn says only not to rely
/// on it). A NULL count is `ERROR_INVALID_PARAMETER`.
fn out_units(n: usize, size: u64, buf: u64, count: u64, write: impl Fn(u64, usize)) -> u32 {
    if count == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let count = GuestPtr::<u32>::new(count);
    let room = count.read() as usize;
    count.write(n as u32);
    if buf == 0 {
        return ERROR_SUCCESS;
    }
    if room > n {
        write(buf, n);
        write_nul(buf + n as u64 * size, size);
        return ERROR_SUCCESS;
    }
    if room > 0 {
        write(buf, room - 1);
        write_nul(buf + (room as u64 - 1) * size, size);
    }
    ERROR_MORE_DATA
}

fn write_nul(at: u64, size: u64) {
    if size == 2 {
        ptr::write_u16(at, 0);
    } else {
        ptr::write_u8(at, 0);
    }
}

/// [`out_units`] for UTF-16 text.
pub(crate) fn out_w(s: &[u16], buf: u64, count: u64) -> u32 {
    out_units(s.len(), 2, buf, count, |at, n| GuestSlice::new(GuestPtr::new(at), n).copy_from(&s[..n]))
}

/// [`out_units`] for the text in the ANSI code page, counted in bytes.
pub(crate) fn out_a(s: &[u16], buf: u64, count: u64) -> u32 {
    let mut ansi = host::bytes();
    if !s.is_empty() {
        let Ok(len) = i32::try_from(s.len()) else { return ERROR_NOT_ENOUGH_MEMORY };
        let src = s.as_ptr() as u64;
        let need = k::WideCharToMultiByte(CP_ACP, 0, src, len, 0, 0, 0, 0);
        let Ok(need) = usize::try_from(need) else { return ERROR_NOT_ENOUGH_MEMORY };
        if ansi.try_reserve_exact(need).is_err() {
            return ERROR_NOT_ENOUGH_MEMORY;
        }
        ansi.resize(need, 0);
        let got = k::WideCharToMultiByte(CP_ACP, 0, src, len, ansi.as_mut_ptr() as u64, need as i32, 0, 0);
        ansi.truncate(usize::try_from(got).unwrap_or(0));
    }
    out_units(ansi.len(), 1, buf, count, |at, n| ptr::write_bytes(GuestPtr::new(at), &ansi[..n]))
}
