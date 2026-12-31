//! More font functions (P10, D1310): fonts a process adds and removes, what
//! a font's file holds, the DC's font, widths, kerning and text spacing, and
//! the ANSI forms of the text functions. The ANSI forms convert with the process's ANSI code page.

use nt_types::SPtr;
use nt_types::abi::{
    EnumLogFontExA, EnumLogFontExW, FontSignature, GlyphMetrics, KerningPair, Mat2, PolyText, Rect, Size,
};
use nt_types::window::{gdi_ext as x, gdi_ext::text as t};

use crate::bridge::{OrLast, Win32, dc, fail, text};
use crate::dc::GDI_ERROR;
use crate::ext::value;
use crate::font::{self, NtPath};
use crate::handle::*;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice, keeping, place};
use crate::text::{self as texts, Ansi, FontProcA, Units, unit_of};
use crate::types::*;
use guest_common::field;

const DEFAULT_CHARSET: i32 = 1;

// ------------------------------------------------------------ fonts added and removed

#[unsafe(no_mangle)]
pub extern "system" fn AddFontResourceExA(name: GuestPtr<u8>, flags: u32, reserved: GuestPtr<Unread>) -> i32 {
    Units::string(name).map(|w| font::AddFontResourceExW(w.at(), flags, reserved)).or_last()
}

#[unsafe(no_mangle)]
pub extern "system" fn AddFontResourceA(name: GuestPtr<u8>) -> i32 {
    AddFontResourceExA(name, 0, GuestPtr::null())
}

/// `BOOL RemoveFontResourceExW(LPCWSTR, DWORD flags, PVOID)`: undo one
/// AddFontResourceExW of the same file with the same flags. A DC that has
/// the font selected draws in another from then on (Learn keeps the font
/// until no DC uses it).
#[unsafe(no_mangle)]
pub extern "system" fn RemoveFontResourceExW(name: GuestPtr<u16>, flags: u32, _reserved: GuestPtr<Unread>) -> u32 {
    let Some(path) = NtPath::of(name) else { return 0 };
    text(t::REMOVE_FILE, (path.at(), path.len(), flags)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveFontResourceW(name: GuestPtr<u16>) -> u32 {
    RemoveFontResourceExW(name, 0, GuestPtr::null())
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveFontResourceExA(name: GuestPtr<u8>, flags: u32, reserved: GuestPtr<Unread>) -> u32 {
    Units::string(name).map(|w| RemoveFontResourceExW(w.at(), flags, reserved)).or_last()
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveFontResourceA(name: GuestPtr<u8>) -> u32 {
    RemoveFontResourceExA(name, 0, GuestPtr::null())
}

/// `HANDLE AddFontMemResourceEx(PVOID, DWORD size, PVOID reserved, DWORD
/// *count)`: the fonts of a file in memory, for this process and never
/// enumerated; NULL when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn AddFontMemResourceEx(
    data: GuestPtr<u8>,
    size: u32,
    reserved: GuestPtr<Unread>,
    count: GuestPtr<u32>,
) -> HFontMemory {
    if data.is_null() || size == 0 || !reserved.is_null() || count.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    text(t::ADD_MEMORY, (data, size, count)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveFontMemResourceEx(fonts: HFontMemory) -> u32 {
    text(t::REMOVE_MEMORY, (fonts,)).told()
}

/// `HFONT CreateFontIndirectExW(const ENUMLOGFONTEXDVW *)`: the LOGFONTW it
/// starts with. The design vector is for multiple master fonts, which
/// nothing here reads.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFontIndirectExW(font: GuestPtr<EnumLogFontExW>) -> HFont {
    texts::CreateFontIndirectW(font.cast())
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateFontIndirectExA(font: GuestPtr<EnumLogFontExA>) -> HFont {
    texts::CreateFontIndirectA(font.cast())
}

// ------------------------------------------------------------ the DC's font

/// `DWORD GetFontData(HDC, DWORD table, DWORD offset, PVOID, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetFontData(hdc: HDc, table: u32, offset: u32, buffer: GuestPtr<u8>, size: u32) -> u32 {
    text(t::FONT_DATA, (hdc, table, offset, buffer, size)).told_marked().unwrap_or(GDI_ERROR)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetFontUnicodeRanges(hdc: HDc, out: GuestPtr<GlyphSet>) -> u32 {
    text(t::UNICODE_RANGES, (hdc, out)).unheard().told()
}

/// `int GetTextFaceW(HDC, int c, LPWSTR)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetTextFaceW(hdc: HDc, count: i32, name: GuestPtr<u16>) -> i32 {
    text(t::FACE, (hdc, name, count)).unheard().told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextFaceA(hdc: HDc, count: i32, name: GuestPtr<u8>) -> i32 {
    // A face's name has at most 32 units, its NUL with them.
    let mut face = [0u16; 64];
    let to = ptr::start_of_mut(&mut face);
    let units = GetTextFaceW(hdc, face.len() as i32, to);
    if units <= 0 {
        return 0;
    }
    let a = match Ansi::of(GuestSlice::new(to, (units as usize).min(face.len()))) {
        Ok(a) => a,
        Err(e) => return fail(e),
    };
    if name.is_null() {
        return a.len() as i32;
    }
    if count <= 0 {
        return fail(Win32::INVALID_PARAMETER);
    }
    let n = a.len().min(count as u32).max(1);
    keeping(a, |a| {
        ptr::copy(name.addr(), a.bytes().ptr().addr(), u64::from(n));
        name.add(n as usize - 1).write(0);
    });
    // Without the NUL, unlike GetTextFaceW: Wine's answer, as Learn has the
    // two alike (D1310).
    n as i32 - 1
}

/// `int GetTextCharsetInfo(HDC, LPFONTSIGNATURE, DWORD flags)`: the
/// character set of the DC's font; DEFAULT_CHARSET on failure (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetTextCharsetInfo(hdc: HDc, signature: GuestPtr<FontSignature>, _flags: u32) -> i32 {
    text(t::CHARSET, (hdc, signature)).quiet(Win32::SUCCESS).told_marked().map_or(DEFAULT_CHARSET, |v| v as i32)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextCharset(hdc: HDc) -> i32 {
    GetTextCharsetInfo(hdc, GuestPtr::null(), 0)
}

/// `DWORD SetMapperFlags(HDC, DWORD)`: the flags before, GDI_ERROR on
/// failure. The one there is limits the mapper to bitmap fonts of the
/// device's aspect ratio, and there are only scalable fonts.
#[unsafe(no_mangle)]
pub extern "system" fn SetMapperFlags(hdc: HDc, flags: u32) -> u32 {
    value(hdc, x::VALUE_MAPPER, Some(flags)).unheard().told_marked().unwrap_or(GDI_ERROR)
}

// ------------------------------------------------------------ widths

/// The widths of `kind` for `count` numbers from `first` on, or for those
/// at `codes`.
fn widths(hdc: HDc, first: u32, count: u32, codes: GuestPtr<u16>, out: GuestPtr<Width>, kind: u64) -> u32 {
    text(t::CHAR_WIDTHS, (hdc, first, count, codes, out, kind)).told()
}

/// For the characters from `first` to `last`, UTF-16 units. Past 0xFFFF only
/// the functions for ABC widths go on (native run 51923981536, D1404), with
/// the low 16 bits (inferred).
fn widths_w(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>, kind: u64) -> u32 {
    if first > last || last > 0xFFFF && kind & t::WIDTH_ABC == 0 {
        return fail(Win32::INVALID_PARAMETER);
    }
    widths(hdc, first, last - first + 1, GuestPtr::null(), out, kind)
}

/// For the characters from `first` to `last` of the ANSI code page. One past
/// 255 would be of two bytes, and there is no such code page here.
fn widths_a(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>, kind: u64) -> u32 {
    if first > last || last > 0xFF {
        return fail(Win32::INVALID_PARAMETER);
    }
    let mut units = [0u16; 256];
    for (unit, b) in units.iter_mut().zip(first..=last) {
        *unit = unit_of(b as u8);
    }
    widths(hdc, 0, last - first + 1, ptr::start_of_mut(&mut units), out, kind)
}

/// For `count` glyphs: those at `glyphs`, or from `first` on without them.
fn widths_i(hdc: HDc, first: u32, count: u32, glyphs: GuestPtr<u16>, out: GuestPtr<Width>, kind: u64) -> u32 {
    widths(hdc, first, count, glyphs, out, kind | t::WIDTH_GLYPHS)
}

/// `BOOL GetCharWidth32W(HDC, UINT first, UINT last, LPINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidth32W(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>) -> u32 {
    widths_w(hdc, first, last, out, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidth32A(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>) -> u32 {
    widths_a(hdc, first, last, out, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthW(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>) -> u32 {
    widths_w(hdc, first, last, out, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthA(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>) -> u32 {
    widths_a(hdc, first, last, out, 0)
}

/// `BOOL GetCharWidthInfo(HDC, PCHWIDTHINFO)`: the least left and right side
/// bearing and the least width in the font, as native run 51923981536 has
/// them for one font; it is in no header (D1404, the meaning inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthInfo(hdc: HDc, info: GuestPtr<CharWidthInfo>) -> u32 {
    text(t::WIDTH_INFO, (hdc, info)).told()
}

/// `BOOL GetCharWidthFloatW(HDC, UINT first, UINT last, PFLOAT)`: sixteenths
/// of the widths (native run 51923981536, D1404).
#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthFloatW(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>) -> u32 {
    widths_w(hdc, first, last, out, t::WIDTH_FLOAT)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthFloatA(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>) -> u32 {
    widths_a(hdc, first, last, out, t::WIDTH_FLOAT)
}

/// `BOOL GetCharWidthI(HDC, UINT first, UINT count, LPWORD, LPINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetCharWidthI(
    hdc: HDc,
    first: u32,
    count: u32,
    glyphs: GuestPtr<u16>,
    out: GuestPtr<Width>,
) -> u32 {
    widths_i(hdc, first, count, glyphs, out, 0)
}

/// `BOOL GetCharABCWidthsW(HDC, UINT first, UINT last, LPABC)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsW(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>) -> u32 {
    widths_w(hdc, first, last, out, t::WIDTH_ABC)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsA(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>) -> u32 {
    widths_a(hdc, first, last, out, t::WIDTH_ABC)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsI(
    hdc: HDc,
    first: u32,
    count: u32,
    glyphs: GuestPtr<u16>,
    out: GuestPtr<Width>,
) -> u32 {
    widths_i(hdc, first, count, glyphs, out, t::WIDTH_ABC)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsFloatW(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>) -> u32 {
    widths_w(hdc, first, last, out, t::WIDTH_ABC | t::WIDTH_FLOAT)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsFloatA(hdc: HDc, first: u32, last: u32, out: GuestPtr<Width>) -> u32 {
    widths_a(hdc, first, last, out, t::WIDTH_ABC | t::WIDTH_FLOAT)
}

/// `BOOL GetCharABCWidthsFloatI(HDC, UINT first, UINT count, LPWORD,
/// LPABCFLOAT)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetCharABCWidthsFloatI(
    hdc: HDc,
    first: u32,
    count: u32,
    glyphs: GuestPtr<u16>,
    out: GuestPtr<Width>,
) -> u32 {
    widths_i(hdc, first, count, glyphs, out, t::WIDTH_ABC | t::WIDTH_FLOAT)
}

/// `BOOL GetTextExtentExPointI(HDC, LPWORD, int count, int max, LPINT fit,
/// LPINT dx, LPSIZE)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentExPointI(
    hdc: HDc,
    glyphs: GuestPtr<u16>,
    count: i32,
    max: i32,
    fit: GuestPtr<i32>,
    dx: GuestPtr<i32>,
    size: GuestPtr<Size>,
) -> u32 {
    if count < 0 {
        // Without an error (inferred: run 52106714478 refutes
        // ERROR_INVALID_PARAMETER).
        return 0;
    }
    if size.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    text(t::EXTENT_GLYPHS, (hdc, glyphs, count, max, fit, dx, size)).unheard().told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPointI(hdc: HDc, glyphs: GuestPtr<u16>, count: i32, size: GuestPtr<Size>) -> u32 {
    GetTextExtentExPointI(hdc, glyphs, count, 0, GuestPtr::null(), GuestPtr::null(), size)
}

// ------------------------------------------------------------ kerning

/// `DWORD GetKerningPairsW(HDC, DWORD, LPKERNINGPAIR)`: how many there are
/// without a buffer, else how many were written: a buffer for fewer than there
/// are is filled, unlike Learn says, and one for none is an error (native run
/// 51923981536, D1404).
#[unsafe(no_mangle)]
pub extern "system" fn GetKerningPairsW(hdc: HDc, count: u32, pairs: GuestPtr<KerningPair>) -> u32 {
    text(t::KERNING, (hdc, count, pairs)).unheard().told()
}

/// The byte of the ANSI code page that is the UTF-16 unit `c`.
fn byte_of(c: u16) -> Option<u8> {
    let (mut unit, mut b) = (c, [0u8; 4]);
    let to = GuestSlice::from(GuestPtr::of(&mut b));
    let written = texts::to_ansi(to, GuestSlice::new(GuestPtr::of(&mut unit), 1));
    let (mut back, mut units) = (0u16, 0u32);
    k::RtlMultiByteToUnicodeN(GuestPtr::of(&mut back), 2, GuestPtr::of(&mut units), to.ptr(), written);
    (written == 1 && units == 2 && back == c).then(|| to.get(0))
}

/// GetKerningPairsW's pairs of two characters of the ANSI code page, which
/// are the numbers of these.
#[unsafe(no_mangle)]
pub extern "system" fn GetKerningPairsA(hdc: HDc, count: u32, pairs: GuestPtr<KerningPair>) -> u32 {
    let all = GetKerningPairsW(hdc, 0, GuestPtr::null());
    if all == 0 {
        return 0;
    }
    let Some(w) = HeapBlock::new(size_of::<KerningPair>() as u64 * u64::from(all)) else {
        return fail(Win32::NOT_ENOUGH_MEMORY);
    };
    let all = GetKerningPairsW(hdc, all, w.start()).min(all) as usize;
    let (_, n) = keeping(w, |w| {
        let from = GuestSlice::new(w.start::<KerningPair>(), all);
        let ansi = || {
            from.iter().filter_map(|p| {
                Some(KerningPair { first: byte_of(p.first)?.into(), second: byte_of(p.second)?.into(), ..p })
            })
        };
        let n = ansi().count() as u32;
        if pairs.is_null() {
            return n;
        }
        if count == 0 {
            return fail(Win32::INVALID_PARAMETER);
        }
        for (i, p) in ansi().take(count as usize).enumerate() {
            pairs.add(i).write(p);
        }
        n.min(count)
    });
    n
}

/// GetKerningPairs, the name without a letter: GetKerningPairsA.
#[unsafe(no_mangle)]
pub extern "system" fn GetKerningPairs(hdc: HDc, count: u32, pairs: GuestPtr<KerningPair>) -> u32 {
    GetKerningPairsA(hdc, count, pairs)
}

// ------------------------------------------------------------ spacing

/// What the functions for a DC's character spacing give without one (Learn).
const NO_EXTRA: u32 = 0x8000_0000;

/// `int SetTextCharacterExtra(HDC, int)`: the space before the call.
#[unsafe(no_mangle)]
pub extern "system" fn SetTextCharacterExtra(hdc: HDc, extra: i32) -> i32 {
    value(hdc, x::VALUE_CHAR_EXTRA, Some(extra as u32)).unheard().told_marked().unwrap_or(NO_EXTRA) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextCharacterExtra(hdc: HDc) -> i32 {
    value(hdc, x::VALUE_CHAR_EXTRA, None).told_marked().unwrap_or(NO_EXTRA) as i32
}

/// `BOOL SetTextJustification(HDC, int extra, int count)`. No DC sets no last
/// error (native run 51923981536, D1404).
#[unsafe(no_mangle)]
pub extern "system" fn SetTextJustification(hdc: HDc, extra: i32, count: i32) -> u32 {
    if hdc.is_null() {
        return 0;
    }
    dc(x::VALUE, (hdc, x::VALUE_JUSTIFY, true, extra, count)).told_marked().is_some().into()
}

// ------------------------------------------------------------ ANSI forms

/// `DWORD GetGlyphIndicesA(HDC, LPCSTR, int, LPWORD, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetGlyphIndicesA(
    hdc: HDc,
    string: GuestPtr<u8>,
    count: i32,
    out: GuestPtr<u16>,
    flags: u32,
) -> u32 {
    if count < 0 {
        crate::bridge::set_last(Win32::INVALID_PARAMETER);
        return GDI_ERROR;
    }
    match Units::read(string, count) {
        Ok(w) => font::GetGlyphIndicesW(hdc, w.at(), w.len() as i32, out, flags),
        Err(e) => {
            crate::bridge::set_last(e);
            GDI_ERROR
        }
    }
}

/// GetGlyphOutline, the name without a letter: GetGlyphOutlineA.
#[unsafe(no_mangle)]
pub extern "system" fn GetGlyphOutline(
    hdc: HDc,
    ch: u32,
    format: u32,
    gm: GuestPtr<GlyphMetrics>,
    size: u32,
    buf: GuestPtr<u8>,
    mat: GuestPtr<Mat2>,
) -> u32 {
    font::GetGlyphOutlineA(hdc, ch, format, gm, size, buf, mat)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPointA(hdc: HDc, string: GuestPtr<u8>, count: i32, size: GuestPtr<Size>) -> u32 {
    texts::GetTextExtentPoint32A(hdc, string, count, size)
}

/// `int EnumFontsA(HDC, LPCSTR face, FONTENUMPROCA, LPARAM)`: as
/// EnumFontFamiliesA; the procedure's LOGFONTA and TEXTMETRICA are the
/// starts of the structures that one passes.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontsA(hdc: HDc, face: GuestPtr<u8>, proc: FontProcA, lparam: SPtr) -> i32 {
    texts::EnumFontFamiliesA(hdc, face, proc, lparam)
}

/// The strings of PolyTextOut, drawn one after the other until one fails:
/// none at all are drawn on no DC, too (run 52106714478).
fn poly_text(texts: GuestPtr<PolyText>, n: i32, out: impl Fn(&PolyText, GuestPtr<Rect>) -> u32) -> u32 {
    if n < 0 {
        return fail(Win32::INVALID_PARAMETER);
    }
    for i in 0..n as usize {
        let at = texts.add(i);
        if out(&at.read(), field!(at, PolyText.rect)) == 0 {
            return 0;
        }
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyTextOutW(hdc: HDc, strings: GuestPtr<PolyText>, n: i32) -> u32 {
    poly_text(strings, n, |p, rect| texts::ExtTextOutW(hdc, p.x, p.y, p.flags, rect, place(p.string), p.n, place(p.dx)))
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyTextOutA(hdc: HDc, strings: GuestPtr<PolyText>, n: i32) -> u32 {
    poly_text(strings, n, |p, rect| texts::ExtTextOutA(hdc, p.x, p.y, p.flags, rect, place(p.string), p.n, place(p.dx)))
}
