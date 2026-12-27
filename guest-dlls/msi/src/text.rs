//! Strings: the caller's UTF-16 and ANSI in, the host's UTF-8, and the
//! documented `ERROR_MORE_DATA` protocol out.

use alloc::vec::Vec;

use crate::host::{self, Bytes};
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, Pod, start_of, start_of_mut};
use crate::{ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, ERROR_NOT_ENOUGH_MEMORY};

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

/// `n` zero units, for a function that fills them in.
pub(crate) fn room(n: usize) -> Option<Wide> {
    let mut out = wide();
    out.try_reserve_exact(n).ok()?;
    out.resize(n, 0);
    Some(out)
}

/// A character of a program's strings: `u16` for a W function, UTF-16, and
/// `u8` for an A function, in the ANSI code page. What the two do alike is
/// one function over either (D1350).
pub(crate) trait Char: Pod {
    /// The ASCII character `c`.
    fn of(c: u8) -> Self;

    /// The NUL-terminated string at `at`, which is not NULL, in UTF-16.
    fn read(at: GuestPtr<Self>) -> Result<Wide, u32>;

    /// `f` on `s` in this character set.
    fn encoded<R>(s: &[u16], f: impl FnOnce(&[Self]) -> R) -> Result<R, u32>;
}

impl Char for u16 {
    fn of(c: u8) -> u16 {
        u16::from(c)
    }

    fn read(at: GuestPtr<u16>) -> Result<Wide, u32> {
        let src = ptr::wide_str(at);
        let mut out = room(src.len()).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        src.read_into(&mut out);
        Ok(out)
    }

    fn encoded<R>(s: &[u16], f: impl FnOnce(&[u16]) -> R) -> Result<R, u32> {
        Ok(f(s))
    }
}

impl Char for u8 {
    fn of(c: u8) -> u8 {
        c
    }

    fn read(at: GuestPtr<u8>) -> Result<Wide, u32> {
        let n = ptr::strlen(at.addr());
        if n == 0 {
            return Ok(wide());
        }
        let len = i32::try_from(n).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        let need = k::MultiByteToWideChar(CP_ACP, 0, at, len, GuestPtr::null(), 0);
        let mut out = usize::try_from(need).ok().and_then(room).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        let got = k::MultiByteToWideChar(CP_ACP, 0, at, len, start_of_mut(&mut out), need);
        out.truncate(usize::try_from(got).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?);
        Ok(out)
    }

    fn encoded<R>(s: &[u16], f: impl FnOnce(&[u8]) -> R) -> Result<R, u32> {
        let mut ansi = host::bytes();
        if !s.is_empty() {
            let len = i32::try_from(s.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
            let convert = |out: GuestPtr<u8>, room: i32| {
                k::WideCharToMultiByte(CP_ACP, 0, start_of(s), len, out, room, GuestPtr::null(), GuestPtr::null())
            };
            let need = convert(GuestPtr::null(), 0);
            let units = usize::try_from(need).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
            ansi.try_reserve_exact(units).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
            ansi.resize(units, 0);
            let got = convert(start_of_mut(&mut ansi), need);
            ansi.truncate(usize::try_from(got).unwrap_or(0));
        }
        Ok(f(&ansi))
    }
}

/// The program's NUL-terminated string at `at`, in UTF-16; NULL is
/// `ERROR_INVALID_PARAMETER`.
pub(crate) fn text_in<C: Char>(at: GuestPtr<C>) -> Result<Wide, u32> {
    if at.is_null() { Err(ERROR_INVALID_PARAMETER) } else { C::read(at) }
}

/// [`text_in`] where NULL is no string.
pub(crate) fn text_or_none<C: Char>(at: GuestPtr<C>) -> Result<Option<Wide>, u32> {
    if at.is_null() { Ok(None) } else { C::read(at).map(Some) }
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

/// Where a function gives a text back: the program's `szValueBuf` and
/// `pcchValueBuf`, the room and then the length in units of `C`.
#[derive(Clone, Copy)]
pub(crate) struct TextOut<C> {
    pub(crate) buf: GuestPtr<C>,
    pub(crate) count: GuestPtr<u32>,
}

impl<C: Char> TextOut<C> {
    /// A buffer without a count is `ERROR_INVALID_PARAMETER`, which some
    /// functions answer before they look for the text.
    pub(crate) fn check(self) -> Result<(), u32> {
        if !self.buf.is_null() && self.count.is_null() { Err(ERROR_INVALID_PARAMETER) } else { Ok(()) }
    }

    /// Learn's protocol: with room for the text and its NUL, both, the count
    /// without the NUL back; with less, `ERROR_MORE_DATA`, the count needed
    /// (without the NUL) back, and as much as fits written with a NUL
    /// (inferred); with no buffer, the count back and success (inferred:
    /// Learn says only not to rely on it). A NULL count is
    /// `ERROR_INVALID_PARAMETER`.
    pub(crate) fn write(self, s: &[u16]) -> Result<(), u32> {
        C::encoded(s, |units| self.write_units(units))?
    }

    fn write_units(self, s: &[C]) -> Result<(), u32> {
        if self.count.is_null() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let room = self.count.read() as usize;
        self.count.write(s.len() as u32);
        if self.buf.is_null() {
            return Ok(());
        }
        if room > 0 {
            let n = s.len().min(room - 1);
            GuestSlice::new(self.buf, n).copy_from(&s[..n]);
            self.buf.add(n).write(C::of(0));
        }
        if room > s.len() { Ok(()) } else { Err(ERROR_MORE_DATA) }
    }
}
