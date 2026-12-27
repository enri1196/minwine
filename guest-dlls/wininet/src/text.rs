//! The strings of the A and W forms (D835): what the program gives as UTF-8
//! for the host, and answers in the program's characters.

use alloc::vec::Vec;

use http_host::text::{Bytes, bytes, utf8, utf16};
use inet::Unit;

use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, Pod, start_of, start_of_mut};
use crate::{ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY};

/// `n` zeros, for a call that fills them in.
fn room<U: Unit>(n: usize) -> Result<Vec<U, ProcessHeap>, u32> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    v.resize(n, U::from_byte(0));
    Ok(v)
}

/// A character of the program: `u16` for a W function, UTF-16, and `u8` for an
/// A function, in the process's ANSI code page. The two forms are one function
/// over either (D1352).
pub(crate) trait Char: Unit + Pod {
    /// The NUL-terminated string at `at`, which is not NULL.
    fn string(at: GuestPtr<Self>) -> GuestSlice<Self>;

    /// `s` in UTF-8, an unpaired surrogate as U+FFFD.
    fn to_utf8(s: GuestSlice<Self>) -> Result<Bytes, u32>;

    /// `s`, which is UTF-8, in this character set.
    fn from_utf8(s: &[u8]) -> Result<Vec<Self, ProcessHeap>, u32>;
}

impl Char for u16 {
    fn string(at: GuestPtr<u16>) -> GuestSlice<u16> {
        ptr::wide_str(at)
    }

    fn to_utf8(s: GuestSlice<u16>) -> Result<Bytes, u32> {
        utf8(s)
    }

    fn from_utf8(s: &[u8]) -> Result<Vec<u16, ProcessHeap>, u32> {
        utf16(s)
    }
}

impl Char for u8 {
    fn string(at: GuestPtr<u8>) -> GuestSlice<u8> {
        GuestSlice::new(at, ptr::strlen(at.addr()))
    }

    fn to_utf8(s: GuestSlice<u8>) -> Result<Bytes, u32> {
        if s.is_empty() {
            return Ok(bytes());
        }
        let len = u32::try_from(s.len()).map_err(|_| ERROR_INVALID_PARAMETER)?;
        let mut wide = room::<u16>(s.len())?;
        let mut got = 0;
        let max = len.saturating_mul(2);
        k::RtlMultiByteToUnicodeN(start_of_mut(&mut wide), max, GuestPtr::of(&mut got), s.ptr(), len);
        utf8(GuestSlice::new(start_of(&wide), got as usize / 2))
    }

    fn from_utf8(s: &[u8]) -> Result<Vec<u8, ProcessHeap>, u32> {
        let wide = utf16(s)?;
        // At most two bytes for a unit (a double-byte code page).
        let mut ansi = room::<u8>(wide.len() * 2)?;
        let mut got = 0;
        let (max, len) = (ansi.len() as u32, (wide.len() * 2) as u32);
        if !wide.is_empty() {
            k::RtlUnicodeToMultiByteN(start_of_mut(&mut ansi), max, GuestPtr::of(&mut got), start_of(&wide), len);
        }
        ansi.truncate(got as usize);
        Ok(ansi)
    }
}

/// The program's NUL-terminated string in UTF-8; NULL is the empty one.
pub(crate) fn text_or_empty<C: Char>(at: GuestPtr<C>) -> Result<Bytes, u32> {
    if at.is_null() { Ok(bytes()) } else { C::to_utf8(C::string(at)) }
}

/// A string with a length, in characters: -1 is up to its NUL.
pub(crate) fn counted<C: Char>(at: GuestPtr<C>, len: u32) -> GuestSlice<C> {
    if len == u32::MAX { C::string(at) } else { GuestSlice::new(at, len as usize) }
}

/// Where a function gives an answer: the program's `lpBuffer`, and its size at
/// `lpdwBufferLength`, both in bytes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Output {
    pub buffer: GuestPtr<u8>,
    /// Not NULL.
    pub size: GuestPtr<u32>,
}

impl Output {
    /// `need` bytes fit; else `ERROR_INSUFFICIENT_BUFFER`, and the program gets
    /// that number.
    fn fits(self, need: usize) -> Result<(), u32> {
        if !self.buffer.is_null() && self.size.read() as usize >= need {
            return Ok(());
        }
        self.size.write(need as u32);
        Err(ERROR_INSUFFICIENT_BUFFER)
    }

    /// Give `s`, which is UTF-8, with its NUL, and its bytes without the NUL
    /// (D835 item 5).
    pub(crate) fn text<C: Char>(self, s: &[u8]) -> Result<(), u32> {
        let mut s = C::from_utf8(s)?;
        s.try_reserve(1).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        s.push(C::from_byte(0));
        self.fits(size_of_val(&s[..]))?;
        GuestSlice::new(self.buffer.cast(), s.len()).copy_from(&s);
        self.size.write(size_of_val(&s[1..]) as u32);
        Ok(())
    }

    /// Give a number or a structure.
    pub(crate) fn value<T: Pod>(self, v: T) -> Result<(), u32> {
        self.fits(size_of::<T>())?;
        self.buffer.cast().write(v);
        self.size.write(size_of::<T>() as u32);
        Ok(())
    }
}
