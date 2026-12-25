//! ANSI and UTF-16 arguments (M11, D1324).

use com::hr;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use shell::text::cut;

use crate::imports::{self as k, LocalBlock};
use crate::stream::task_text;

pub const CP_ACP: u32 = 0;

/// A string argument in UTF-16: its own text, NULL too, or a copy of an ANSI
/// one. `None` without memory.
pub fn widened(p: u64, wide: bool) -> Option<(u64, Option<LocalBlock>)> {
    if wide || p == 0 {
        return Some((p, None));
    }
    let n = k::MultiByteToWideChar(CP_ACP, 0, p, -1, 0, 0);
    let b = LocalBlock::new(2 * n.max(1) as u64)?;
    k::MultiByteToWideChar(CP_ACP, 0, p, -1, b.addr(), n);
    Some((b.addr(), Some(b)))
}

const CP_UTF8: u32 = 65001;

/// Copy as much of the UTF-16 string `text` as `room` units with a terminator
/// hold: the units written.
fn put_units(text: u64, to: u64, room: u32) -> u32 {
    let n = ptr::wcslen(text).min(room as usize - 1);
    ptr::copy(to, text, 2 * n as u64);
    GuestSlice::<u16>::new(GuestPtr::new(to), n + 1).set(n, 0);
    n as u32 + 1
}

/// The same for ANSI, where no character is cut.
fn put_bytes(text: u64, to: u64, room: u32) -> u32 {
    let len = ptr::strlen(text);
    let from = GuestSlice::<u8>::new(GuestPtr::new(text), len);
    let utf8 = k::GetACP() == CP_UTF8;
    let width = |b: u8| match b {
        0..0x80 => 1,
        _ if utf8 => match b {
            0xF0.. => 4,
            0xE0.. => 3,
            0xC0.. => 2,
            _ => 1,
        },
        _ => 1 + usize::from(k::IsDBCSLeadByte(b) != 0),
    };
    let n = cut(|i| from.get(i), len, room as usize - 1, width);
    ptr::copy(to, text, n as u64);
    GuestSlice::<u8>::new(GuestPtr::new(to), n + 1).set(n, 0);
    n as u32 + 1
}

/// Whether there is something to convert and room for it. Without a source the
/// output is empty (inferred).
fn usable(from: u64, to: u64, room: i32, wide: bool) -> bool {
    if to == 0 || room <= 0 {
        return false;
    }
    if from == 0 {
        if wide { ptr::write_u16(to, 0) } else { ptr::write_u8(to, 0) }
    }
    from != 0
}

guest_common::exports! {
    /// `int SHAnsiToAnsi(PCSTR pszSrc, PSTR pszDst, int cchBuf)`
    fn SHAnsiToAnsi(from: Ptr, to: Ptr, room: i32) -> u32 {
        if usable(from, to, room, false) { put_bytes(from, to, room as u32) } else { 0 }
    }
    /// `int SHUnicodeToUnicode(PCWSTR pwzSrc, PWSTR pwzDst, int cwchBuf)`
    fn SHUnicodeToUnicode(from: Ptr, to: Ptr, room: i32) -> u32 {
        if usable(from, to, room, true) { put_units(from, to, room as u32) } else { 0 }
    }
    /// `int SHAnsiToUnicode(PCSTR pszSrc, PWSTR pwszDst, int cwchBuf)`
    fn SHAnsiToUnicode(from: Ptr, to: Ptr, room: i32) -> u32 {
        if !usable(from, to, room, true) {
            return 0;
        }
        match widened(from, false) {
            Some((text, _w)) => put_units(text, to, room as u32),
            None => 0,
        }
    }
    /// `int SHUnicodeToAnsi(PCWSTR pwszSrc, PSTR pszDst, int cchBuf)`
    fn SHUnicodeToAnsi(from: Ptr, to: Ptr, room: i32) -> u32 {
        if !usable(from, to, room, false) {
            return 0;
        }
        let n = k::WideCharToMultiByte(CP_ACP, 0, from, -1, 0, 0, 0, 0);
        let Some(b) = LocalBlock::new_zeroed(n.max(0) as u64 + 1) else { return 0 };
        k::WideCharToMultiByte(CP_ACP, 0, from, -1, b.addr(), n, 0, 0);
        put_bytes(b.addr(), to, room as u32)
    }
}

guest_common::exports_aw! {
    /// `HRESULT SHStrDup(PCTSTR psz, PWSTR *ppwsz)`: no string is
    /// `E_INVALIDARG` (inferred).
    fn SHStrDupA/SHStrDupW(text: Ptr, out: Ptr; wide) -> u32 {
        ptr::write_ptr(out, 0);
        if text == 0 {
            return hr::E_INVALIDARG;
        }
        let copy = widened(text, wide).and_then(|(t, _w)| task_text(t));
        ptr::write_ptr(out, copy.unwrap_or(0));
        if copy.is_some() { hr::S_OK } else { hr::E_OUTOFMEMORY }
    }
}
