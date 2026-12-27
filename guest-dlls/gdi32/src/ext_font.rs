//! More font functions (P10, D1310): fonts a process adds and removes, what
//! a font's file holds, the DC's font, widths, kerning and text spacing, and
//! the ANSI forms of the text functions. The ANSI forms convert with the process's ANSI code page.

use crate::call;
use crate::dc::{GDI_ERROR, NOTHING, quiet, unheard};
use crate::font::{self, NtPath};
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{self, widen};
use guest_common::field;
use nt_types::abi::{KerningPair, LogFontA, PolyText};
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
pub(crate) fn widen_z(text: Ptr) -> Option<HeapBlock> {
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

#[unsafe(no_mangle)]
pub extern "system" fn CreateFontIndirectExA(font: Ptr) -> u64 {
    text::CreateFontIndirectA(font)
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
    unheard(|| call(op::GDI_TEXT, &[t::UNICODE_RANGES, wide_s(hdc), wide(out)])) as u32
}

/// `int GetTextFaceW(HDC, int c, LPWSTR)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetTextFaceW(hdc: SPtr, count: i32, name: Ptr) -> i32 {
    unheard(|| call(op::GDI_TEXT, &[t::FACE, wide_s(hdc), wide(name), crate::s(count)])) as i32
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
    quiet(NOTHING, || text_ok(&[t::CHARSET, wide_s(hdc), wide(signature)])).map_or(DEFAULT_CHARSET, |v| v as i32)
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
    unheard(|| crate::ext::value(hdc, x::VALUE_MAPPER, Some(flags))).unwrap_or(GDI_ERROR)
}

// ------------------------------------------------------------ widths

/// The widths of `kind` for `count` numbers from `first` on, or for those
/// at `codes`.
fn widths(hdc: SPtr, first: u32, count: u32, codes: u64, out: Ptr, kind: u64) -> u32 {
    call(op::GDI_TEXT, &[t::CHAR_WIDTHS, wide_s(hdc), u64::from(first), u64::from(count), codes, wide(out), kind])
        as u32
}

/// For the characters from `first` to `last`, UTF-16 units. Past 0xFFFF only
/// the functions for ABC widths go on (native run 51923981536, D1404), with
/// the low 16 bits (inferred).
fn widths_w(hdc: SPtr, first: u32, last: u32, out: Ptr, kind: u64) -> u32 {
    if first > last || last > 0xFFFF && kind & t::WIDTH_ABC == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    widths(hdc, first, last - first + 1, 0, out, kind)
}

/// For the characters from `first` to `last` of the ANSI code page. One past
/// 255 would be of two bytes, and there is no such code page here.
fn widths_a(hdc: SPtr, first: u32, last: u32, out: Ptr, kind: u64) -> u32 {
    if first > last || last > 0xFF {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut units = [0u16; 256];
    let to = ptr::addr_of(&mut units);
    for b in first..=last {
        let (mut b, mut written) = (b as u8, 0u32);
        let at = to + 2 * u64::from(u32::from(b) - first);
        k::RtlMultiByteToUnicodeN(at, 2, ptr::addr_of(&mut written), ptr::addr_of(&mut b), 1);
    }
    widths(hdc, 0, last - first + 1, to, out, kind)
}

/// For `count` glyphs: those at `glyphs`, or from `first` on without them.
fn widths_i(hdc: SPtr, first: u32, count: u32, glyphs: Ptr, out: Ptr, kind: u64) -> u32 {
    widths(hdc, first, count, wide(glyphs), out, kind | t::WIDTH_GLYPHS)
}

/// `BOOL GetCharWidth32W(HDC, UINT first, UINT last, LPINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidth32W(hdc: SPtr, first: u32, last: u32, out: Ptr) -> u32 {
    widths_w(hdc, first, last, out, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidth32A(hdc: SPtr, first: u32, last: u32, out: Ptr) -> u32 {
    widths_a(hdc, first, last, out, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthW(hdc: SPtr, first: u32, last: u32, out: Ptr) -> u32 {
    widths_w(hdc, first, last, out, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthA(hdc: SPtr, first: u32, last: u32, out: Ptr) -> u32 {
    widths_a(hdc, first, last, out, 0)
}

/// `BOOL GetCharWidthInfo(HDC, PCHWIDTHINFO)`: the least left and right side
/// bearing and the least width in the font, as native run 51923981536 has
/// them for one font; it is in no header (D1404, the meaning inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthInfo(hdc: SPtr, info: Ptr) -> u32 {
    call(op::GDI_TEXT, &[t::WIDTH_INFO, wide_s(hdc), wide(info)]) as u32
}

/// `BOOL GetCharWidthFloatW(HDC, UINT first, UINT last, PFLOAT)`: sixteenths
/// of the widths (native run 51923981536, D1404).
#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthFloatW(hdc: SPtr, first: u32, last: u32, out: Ptr) -> u32 {
    widths_w(hdc, first, last, out, t::WIDTH_FLOAT)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthFloatA(hdc: SPtr, first: u32, last: u32, out: Ptr) -> u32 {
    widths_a(hdc, first, last, out, t::WIDTH_FLOAT)
}

/// `BOOL GetCharWidthI(HDC, UINT first, UINT count, LPWORD, LPINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthI(hdc: SPtr, first: u32, count: u32, glyphs: Ptr, out: Ptr) -> u32 {
    widths_i(hdc, first, count, glyphs, out, 0)
}

/// `BOOL GetCharABCWidthsW(HDC, UINT first, UINT last, LPABC)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsW(hdc: SPtr, first: u32, last: u32, out: Ptr) -> u32 {
    widths_w(hdc, first, last, out, t::WIDTH_ABC)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsA(hdc: SPtr, first: u32, last: u32, out: Ptr) -> u32 {
    widths_a(hdc, first, last, out, t::WIDTH_ABC)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsI(hdc: SPtr, first: u32, count: u32, glyphs: Ptr, out: Ptr) -> u32 {
    widths_i(hdc, first, count, glyphs, out, t::WIDTH_ABC)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsFloatW(hdc: SPtr, first: u32, last: u32, out: Ptr) -> u32 {
    widths_w(hdc, first, last, out, t::WIDTH_ABC | t::WIDTH_FLOAT)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsFloatA(hdc: SPtr, first: u32, last: u32, out: Ptr) -> u32 {
    widths_a(hdc, first, last, out, t::WIDTH_ABC | t::WIDTH_FLOAT)
}

/// `BOOL GetCharABCWidthsFloatI(HDC, UINT first, UINT count, LPWORD,
/// LPABCFLOAT)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsFloatI(hdc: SPtr, first: u32, count: u32, glyphs: Ptr, out: Ptr) -> u32 {
    widths_i(hdc, first, count, glyphs, out, t::WIDTH_ABC | t::WIDTH_FLOAT)
}

/// `BOOL GetTextExtentExPointI(HDC, LPWORD, int count, int max, LPINT fit,
/// LPINT dx, LPSIZE)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentExPointI(
    hdc: SPtr,
    glyphs: Ptr,
    count: i32,
    max: i32,
    fit: Ptr,
    dx: Ptr,
    size: Ptr,
) -> u32 {
    if count < 0 {
        // Without an error (inferred: run 52106714478 refutes
        // ERROR_INVALID_PARAMETER).
        return 0;
    }
    if wide(size) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let args = [wide_s(hdc), wide(glyphs), count as u64, crate::s(max), wide(fit), wide(dx), wide(size)];
    let all = [t::EXTENT_GLYPHS, args[0], args[1], args[2], args[3], args[4], args[5], args[6]];
    unheard(|| call(op::GDI_TEXT, &all)) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPointI(hdc: SPtr, glyphs: Ptr, count: i32, size: Ptr) -> u32 {
    GetTextExtentExPointI(hdc, glyphs, count, 0, 0, 0, size)
}

// ------------------------------------------------------------ kerning

/// `DWORD GetKerningPairsW(HDC, DWORD, LPKERNINGPAIR)`: how many there are
/// without a buffer, else how many were written: a buffer for fewer than there
/// are is filled, unlike Learn says, and one for none is an error (native run
/// 51923981536, D1404).
#[unsafe(no_mangle)]
pub extern "system" fn GetKerningPairsW(hdc: SPtr, count: u32, pairs: Ptr) -> u32 {
    unheard(|| call(op::GDI_TEXT, &[t::KERNING, wide_s(hdc), u64::from(count), wide(pairs)])) as u32
}

/// The byte of the ANSI code page that is the UTF-16 unit `c`.
fn byte_of(c: u16) -> Option<u8> {
    let (mut c, mut b, mut written) = (c, [0u8; 4], 0u32);
    k::RtlUnicodeToMultiByteN(ptr::addr_of(&mut b), 4, ptr::addr_of(&mut written), ptr::addr_of(&mut c), 2);
    let (mut back, mut units) = (0u16, 0u32);
    k::RtlMultiByteToUnicodeN(ptr::addr_of(&mut back), 2, ptr::addr_of(&mut units), ptr::addr_of(&mut b), written);
    (written == 1 && units == 2 && back == c).then_some(b[0])
}

/// GetKerningPairsW's pairs of two characters of the ANSI code page, which
/// are the numbers of these.
#[unsafe(no_mangle)]
pub extern "system" fn GetKerningPairsA(hdc: SPtr, count: u32, pairs: Ptr) -> u32 {
    let all = GetKerningPairsW(hdc, 0, 0);
    if all == 0 {
        return 0;
    }
    let Some(w) = HeapBlock::new(size_of::<KerningPair>() as u64 * u64::from(all)) else {
        return fail(ERROR_NOT_ENOUGH_MEMORY);
    };
    let all = GetKerningPairsW(hdc, all, narrow(w.addr())).min(all);
    let from = GuestSlice::new(GuestPtr::<KerningPair>::new(w.addr()), all as usize);
    let ansi = || {
        from.iter().filter_map(|p| {
            Some(KerningPair { first: byte_of(p.first)?.into(), second: byte_of(p.second)?.into(), ..p })
        })
    };
    let n = ansi().count() as u32;
    let to = GuestPtr::<KerningPair>::new(wide(pairs));
    if to.is_null() {
        return n;
    }
    if count == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    for (i, p) in ansi().take(count as usize).enumerate() {
        to.add(i).write(p);
    }
    n.min(count)
}

/// GetKerningPairs, the name without a letter: GetKerningPairsA.
#[unsafe(no_mangle)]
pub extern "system" fn GetKerningPairs(hdc: SPtr, count: u32, pairs: Ptr) -> u32 {
    GetKerningPairsA(hdc, count, pairs)
}

// ------------------------------------------------------------ spacing

/// What the functions for a DC's character spacing give without one (Learn).
const NO_EXTRA: u32 = 0x8000_0000;

/// `int SetTextCharacterExtra(HDC, int)`: the space before the call.
#[unsafe(no_mangle)]
pub extern "system" fn SetTextCharacterExtra(hdc: SPtr, extra: i32) -> i32 {
    unheard(|| crate::ext::value(hdc, x::VALUE_CHAR_EXTRA, Some(extra as u32))).unwrap_or(NO_EXTRA) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextCharacterExtra(hdc: SPtr) -> i32 {
    crate::ext::value(hdc, x::VALUE_CHAR_EXTRA, None).unwrap_or(NO_EXTRA) as i32
}

/// `BOOL SetTextJustification(HDC, int extra, int count)`. No DC sets no last
/// error (native run 51923981536, D1404).
#[unsafe(no_mangle)]
pub extern "system" fn SetTextJustification(hdc: SPtr, extra: i32, count: i32) -> u32 {
    if hdc == 0 {
        return 0;
    }
    let args = [wide_s(hdc), x::VALUE_JUSTIFY, 1, crate::s(extra), crate::s(count)];
    u32::from(crate::dc::dc_ok(x::VALUE, &args).is_some())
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

/// The strings of PolyTextOut, drawn one after the other until one fails:
/// none at all are drawn on no DC, too (run 52106714478).
fn poly_text(texts: Ptr, n: i32, out: impl Fn(&PolyText, Ptr) -> u32) -> u32 {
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
    poly_text(texts, n, |p, rect| text::ExtTextOutW(hdc, p.x, p.y, p.flags, rect, p.string, p.n, p.dx))
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyTextOutA(hdc: SPtr, texts: Ptr, n: i32) -> u32 {
    poly_text(texts, n, |p, rect| text::ExtTextOutA(hdc, p.x, p.y, p.flags, rect, p.string, p.n, p.dx))
}
