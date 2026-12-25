//! More font functions (P10, D1310): fonts a process adds and removes, what
//! a font's file holds, the DC's font, and the ANSI forms of the text
//! functions. The ANSI forms convert with the process's ANSI code page.

use crate::call;
use crate::dc::{GDI_ERROR, state};
use crate::font::{self, NtPath};
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{self, widen};
use guest_common::field;
use nt_types::abi::{LogFontA, PolyText};
use nt_types::window::{self as op, gdi_dc as d, gdi_ext as x, gdi_ext::text as t};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const DEFAULT_CHARSET: i32 = 1;

fn fail(error: u32) -> u32 {
    ptr::set_last_error(error);
    0
}

/// A NUL-terminated ANSI string as UTF-16, its NUL with it.
fn widen_z(text: Ptr) -> Option<HeapBlock> {
    let at = wide(text);
    if at == 0 {
        fail(ERROR_INVALID_PARAMETER);
        return None;
    }
    let w = widen(at, ptr::strlen(at) as i32 + 1).map(|w| w.0);
    if w.is_none() {
        fail(ERROR_NOT_ENOUGH_MEMORY);
    }
    w
}

/// A GDI_TEXT value that carries [`d::OK`]: `None` on failure.
fn text_ok(args: &[u64]) -> Option<u32> {
    let v = call(op::GDI_TEXT, args);
    (v & d::OK != 0).then_some(v as u32)
}

// ------------------------------------------------------------ fonts added and removed

#[unsafe(no_mangle)]
pub extern "system" fn AddFontResourceExA(name: Ptr, flags: u32, reserved: Ptr) -> i32 {
    widen_z(name).map_or(0, |w| font::AddFontResourceExW(narrow(w.addr()), flags, reserved))
}

#[unsafe(no_mangle)]
pub extern "system" fn AddFontResourceA(name: Ptr) -> i32 {
    AddFontResourceExA(name, 0, 0)
}

/// `BOOL RemoveFontResourceExW(LPCWSTR, DWORD flags, PVOID)`: undo one
/// AddFontResourceExW of the same file with the same flags. A DC that has
/// the font selected draws in another from then on (Learn keeps the font
/// until no DC uses it).
#[unsafe(no_mangle)]
pub extern "system" fn RemoveFontResourceExW(name: Ptr, flags: u32, _reserved: Ptr) -> u32 {
    let Some(path) = NtPath::of(wide(name)) else { return 0 };
    call(op::GDI_TEXT, &[t::REMOVE_FILE, path.units_at(), path.len(), u64::from(flags)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveFontResourceW(name: Ptr) -> u32 {
    RemoveFontResourceExW(name, 0, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveFontResourceExA(name: Ptr, flags: u32, reserved: Ptr) -> u32 {
    widen_z(name).map_or(0, |w| RemoveFontResourceExW(narrow(w.addr()), flags, reserved))
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveFontResourceA(name: Ptr) -> u32 {
    RemoveFontResourceExA(name, 0, 0)
}

/// `HANDLE AddFontMemResourceEx(PVOID, DWORD size, PVOID reserved, DWORD
/// *count)`: the fonts of a file in memory, for this process and never
/// enumerated; NULL when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn AddFontMemResourceEx(data: Ptr, size: u32, reserved: Ptr, count: Ptr) -> u64 {
    if wide(data) == 0 || size == 0 || wide(reserved) != 0 || wide(count) == 0 {
        return u64::from(fail(ERROR_INVALID_PARAMETER));
    }
    call(op::GDI_TEXT, &[t::ADD_MEMORY, wide(data), u64::from(size), wide(count)])
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveFontMemResourceEx(handle: SPtr) -> u32 {
    call(op::GDI_TEXT, &[t::REMOVE_MEMORY, wide_s(handle)]) as u32
}

/// `HFONT CreateFontIndirectExW(const ENUMLOGFONTEXDVW *)`: the LOGFONTW it
/// starts with. The design vector is for multiple master fonts, which
/// nothing here reads.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFontIndirectExW(font: Ptr) -> u64 {
    text::CreateFontIndirectW(font)
}

// ------------------------------------------------------------ the DC's font

/// `DWORD GetFontData(HDC, DWORD table, DWORD offset, PVOID, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetFontData(hdc: SPtr, table: u32, offset: u32, buffer: Ptr, size: u32) -> u32 {
    let args = [t::FONT_DATA, wide_s(hdc), u64::from(table), u64::from(offset), wide(buffer), u64::from(size)];
    text_ok(&args).unwrap_or(GDI_ERROR)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetFontUnicodeRanges(hdc: SPtr, out: Ptr) -> u32 {
    call(op::GDI_TEXT, &[t::UNICODE_RANGES, wide_s(hdc), wide(out)]) as u32
}

/// `int GetTextFaceW(HDC, int c, LPWSTR)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetTextFaceW(hdc: SPtr, count: i32, name: Ptr) -> i32 {
    call(op::GDI_TEXT, &[t::FACE, wide_s(hdc), wide(name), crate::s(count)]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextFaceA(hdc: SPtr, count: i32, name: Ptr) -> i32 {
    let units = GetTextFaceW(hdc, 0, 0);
    if units <= 0 {
        return 0;
    }
    // A unit takes at most three bytes (UTF-8).
    let bytes = 3 * units as u32;
    let (Some(w), Some(a)) = (HeapBlock::new(2 * units as u64), HeapBlock::new(u64::from(bytes))) else {
        return fail(ERROR_NOT_ENOUGH_MEMORY) as i32;
    };
    let units = GetTextFaceW(hdc, units, narrow(w.addr())) as u32;
    let mut written = 0u32;
    k::RtlUnicodeToMultiByteN(a.addr(), bytes, ptr::addr_of(&mut written), w.addr(), 2 * units);
    let to = wide(name);
    if to == 0 {
        return written as i32;
    }
    if count <= 0 {
        return fail(ERROR_INVALID_PARAMETER) as i32;
    }
    let n = written.min(count as u32).max(1);
    ptr::copy(to, a.addr(), u64::from(n));
    GuestPtr::<u8>::new(to).add(n as usize - 1).write(0);
    // Without the NUL, unlike GetTextFaceW: Wine's answer, as Learn has the
    // two alike (D1310).
    n as i32 - 1
}

/// `int GetTextCharsetInfo(HDC, LPFONTSIGNATURE, DWORD flags)`: the
/// character set of the DC's font; DEFAULT_CHARSET on failure (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetTextCharsetInfo(hdc: SPtr, signature: Ptr, _flags: u32) -> i32 {
    text_ok(&[t::CHARSET, wide_s(hdc), wide(signature)]).map_or(DEFAULT_CHARSET, |v| v as i32)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextCharset(hdc: SPtr) -> i32 {
    GetTextCharsetInfo(hdc, 0, 0)
}

/// `DWORD SetMapperFlags(HDC, DWORD)`: the flags before, GDI_ERROR on
/// failure. The one there is limits the mapper to bitmap fonts of the
/// device's aspect ratio, and there are only scalable fonts.
#[unsafe(no_mangle)]
pub extern "system" fn SetMapperFlags(hdc: SPtr, flags: u32) -> u32 {
    crate::ext::value(hdc, x::VALUE_MAPPER, Some(flags)).unwrap_or(GDI_ERROR)
}

// ------------------------------------------------------------ ANSI forms

/// `DWORD GetGlyphIndicesA(HDC, LPCSTR, int, LPWORD, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetGlyphIndicesA(hdc: SPtr, text: Ptr, count: i32, out: Ptr, flags: u32) -> u32 {
    if count < 0 {
        return GDI_ERROR;
    }
    let Some((w, n)) = widen(wide(text), count) else {
        fail(ERROR_NOT_ENOUGH_MEMORY);
        return GDI_ERROR;
    };
    font::GetGlyphIndicesW(hdc, narrow(w.addr()), n as i32, out, flags)
}

/// GetGlyphOutline, the name without a letter: GetGlyphOutlineA.
#[unsafe(no_mangle)]
pub extern "system" fn GetGlyphOutline(hdc: SPtr, ch: u32, format: u32, gm: Ptr, size: u32, buf: Ptr, mat: Ptr) -> u32 {
    font::GetGlyphOutlineA(hdc, ch, format, gm, size, buf, mat)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPointA(hdc: SPtr, text: Ptr, count: i32, size: Ptr) -> u32 {
    text::GetTextExtentPoint32A(hdc, text, count, size)
}

/// `int EnumFontsA(HDC, LPCSTR face, FONTENUMPROCA, LPARAM)`: as
/// EnumFontFamiliesA; the procedure's LOGFONTA and TEXTMETRICA are the
/// starts of the structures that one passes.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontsA(hdc: SPtr, face: Ptr, proc: Ptr, lparam: SPtr) -> i32 {
    text::EnumFontFamiliesA(hdc, face, proc, lparam)
}

/// `int EnumFontFamiliesExA(HDC, LPLOGFONTA, FONTENUMPROCA, LPARAM,
/// DWORD)`: EnumFontFamiliesExW's fonts as EnumFontFamiliesA passes them.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontFamiliesExA(_hdc: SPtr, lf: Ptr, proc: Ptr, lparam: SPtr, _flags: u32) -> i32 {
    let mut face = [0u16; 32];
    let mut charset = DEFAULT_CHARSET as u8;
    if wide(lf) != 0 {
        let lf = GuestPtr::<LogFontA>::new(wide(lf));
        charset = field!(lf, LogFontA.char_set).read();
        let name = field!(lf, LogFontA.face_name).addr();
        let n = GuestSlice::new(GuestPtr::<u8>::new(name), 31).iter().take_while(|&c| c != 0).count() as u32;
        let mut written = 0u32;
        k::RtlMultiByteToUnicodeN(ptr::addr_of(&mut face), 62, ptr::addr_of(&mut written), name, n);
    }
    text::enum_a(ptr::addr_of(&mut face), Some(charset), wide(proc), wide_s(lparam))
}

/// The strings of PolyTextOut, drawn one after the other until one fails.
fn poly_text(hdc: SPtr, texts: Ptr, n: i32, out: impl Fn(&PolyText, Ptr) -> u32) -> u32 {
    if state(wide_s(hdc), 0, None).is_none() {
        return 0;
    }
    if n < 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let texts = GuestPtr::<PolyText>::new(wide(texts));
    for i in 0..n as usize {
        let at = texts.add(i);
        if out(&at.read(), field!(at, PolyText.rect).arg()) == 0 {
            return 0;
        }
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyTextOutW(hdc: SPtr, texts: Ptr, n: i32) -> u32 {
    poly_text(hdc, texts, n, |p, rect| text::ExtTextOutW(hdc, p.x, p.y, p.flags, rect, p.string, p.n, p.dx))
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyTextOutA(hdc: SPtr, texts: Ptr, n: i32) -> u32 {
    poly_text(hdc, texts, n, |p, rect| text::ExtTextOutA(hdc, p.x, p.y, p.flags, rect, p.string, p.n, p.dx))
}
