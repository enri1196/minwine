//! Fonts and text output (M9 Task 26, D385): font objects and the DC's text
//! state live in the host, which realizes fonts on the system's fonts,
//! measures and draws. The A functions convert with the ANSI code page
//! (one UTF-16 unit per byte of a single-byte code page, whose lpDx and
//! lpnDx entries then match one to one).

use guest_common::field;
use nt_types::abi::{
    CharsetInfo, EnumLogFontExA, EnumLogFontExW, FontSignature, GcpResults, LogFontA, LogFontW, NewTextMetricA,
    NewTextMetricExA, NewTextMetricExW, OutlineTextMetricA, OutlineTextMetricW, Rect, Size, TextMetricA, TextMetricW,
};
use nt_types::window::gdi_text as t;
use nt_types::{Ptr, SPtr};

use crate::bridge::{Win32, fail, set_last, text};
use crate::dc::{CLR_INVALID, GDI_ERROR};
use crate::ext_font::GetKerningPairsW;
use crate::font::{GetGlyphIndicesW, GetOutlineTextMetricsW};
use crate::handle::*;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, called, keeping, place};

// ------------------------------------------------------------ the ANSI code page

/// Text of a program's in the ANSI code page as UTF-16, a NUL behind it.
pub(crate) struct Units {
    block: HeapBlock,
    len: u32,
}

impl Units {
    /// `count` bytes of `text`. A bad one leaves nothing behind.
    pub fn read(text: GuestPtr<u8>, count: i32) -> Result<Units, Win32> {
        let n = count.max(0) as u32;
        let block = HeapBlock::new(2 * (u64::from(n) + 1)).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let (block, len) = keeping(block, |b| {
            let mut written = 0u32;
            let read = n == 0 || k::RtlMultiByteToUnicodeN(b.start(), 2 * n, GuestPtr::of(&mut written), text, n) == 0;
            read.then_some(written / 2)
        });
        let u = Units { block, len: len.ok_or(Win32::NOT_ENOUGH_MEMORY)? };
        u.at().add(u.len as usize).write(0);
        Ok(u)
    }

    /// The string at `text`; ERROR_INVALID_PARAMETER for NULL.
    pub fn string(text: GuestPtr<u8>) -> Result<Units, Win32> {
        if text.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        Units::read(text, ptr::strlen(text.addr()) as i32)
    }

    pub fn at(&self) -> GuestPtr<u16> {
        self.block.start()
    }

    pub fn len(&self) -> u32 {
        self.len
    }
}

/// A name that a program may give, in the ANSI code page.
pub(crate) struct AnsiName(Option<Units>);

impl AnsiName {
    pub fn read(name: GuestPtr<u8>) -> Result<AnsiName, Win32> {
        if name.is_null() { Ok(AnsiName(None)) } else { Units::string(name).map(|u| AnsiName(Some(u))) }
    }

    /// The UTF-16 string, NULL for NULL.
    pub fn at(&self) -> GuestPtr<u16> {
        self.0.as_ref().map_or(GuestPtr::null(), Units::at)
    }
}

/// UTF-16 units in the ANSI code page.
pub(crate) struct Ansi {
    block: HeapBlock,
    len: u32,
}

impl Ansi {
    /// `from` is this DLL's own.
    pub fn of(from: GuestSlice<u16>) -> Result<Ansi, Win32> {
        // A unit takes at most three bytes (UTF-8).
        let room = 3 * from.len() as u32;
        let block = HeapBlock::new(u64::from(room.max(1))).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let len = to_ansi(GuestSlice::new(block.start(), room as usize), from);
        Ok(Ansi { block, len })
    }

    pub fn bytes(&self) -> GuestSlice<u8> {
        GuestSlice::new(self.block.start(), self.len as usize)
    }

    pub fn len(&self) -> u32 {
        self.len
    }
}

/// `from` in the ANSI code page at `to`, as much as there is room for: how many
/// bytes that is.
pub(crate) fn to_ansi(to: GuestSlice<u8>, from: GuestSlice<u16>) -> u32 {
    let mut written = 0u32;
    let (room, bytes) = (to.len() as u32, from.byte_len() as u32);
    k::RtlUnicodeToMultiByteN(to.ptr(), room, GuestPtr::of(&mut written), from.ptr(), bytes);
    written.min(room)
}

/// The UTF-16 unit of the ANSI code page's byte `b`.
pub(crate) fn unit_of(mut b: u8) -> u16 {
    let (mut unit, mut written) = (0u16, 0u32);
    k::RtlMultiByteToUnicodeN(GuestPtr::of(&mut unit), 2, GuestPtr::of(&mut written), GuestPtr::of(&mut b), 1);
    unit
}

/// The bytes of a face's name to its NUL, 31 of them at most, as UTF-16; what
/// the code page cannot say is no name.
pub(crate) fn face_from_a(name: &mut [u8]) -> [u16; 32] {
    let mut face = [0u16; 32];
    let n = name.iter().take(31).take_while(|&&c| c != 0).count();
    let to = ptr::start_of_mut(&mut face);
    let mut written = 0u32;
    if k::RtlMultiByteToUnicodeN(to, 62, GuestPtr::of(&mut written), ptr::start_of_mut(name), n as u32) != 0 {
        return [0; 32];
    }
    face
}

// ------------------------------------------------------------ fonts and text state

fn state(hdc: HDc, which: u32, set: Option<u32>, bad: u32) -> u32 {
    text(t::STATE, (hdc, which, set.is_some(), set.unwrap_or(0))).told_or(bad)
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateFontIndirectW(lf: GuestPtr<LogFontW>) -> HFont {
    if lf.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    text(t::CREATE_FONT, (lf,)).told()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateFontW(
    height: i32,
    width: i32,
    escapement: i32,
    orientation: i32,
    weight: i32,
    italic: u32,
    underline: u32,
    strikeout: u32,
    charset: u32,
    out_precision: u32,
    clip_precision: u32,
    quality: u32,
    pitch_family: u32,
    face: GuestPtr<u16>,
) -> HFont {
    let mut lf = LogFontW {
        height,
        width,
        escapement,
        orientation,
        weight,
        italic: italic as u8,
        underline: underline as u8,
        strike_out: strikeout as u8,
        char_set: charset as u8,
        out_precision: out_precision as u8,
        clip_precision: clip_precision as u8,
        quality: quality as u8,
        pitch_and_family: pitch_family as u8,
        ..LogFontW::default()
    };
    if !face.is_null() {
        // At most 31 units, read up to the face's NUL.
        let units = GuestSlice::new(face, 31).iter().take_while(|&c| c != 0);
        for (d, c) in lf.face_name.iter_mut().zip(units) {
            *d = c;
        }
    }
    CreateFontIndirectW(GuestPtr::of(&mut lf))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetTextColor(hdc: HDc, color: u32) -> u32 {
    state(hdc, 0, Some(color), CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextColor(hdc: HDc) -> u32 {
    state(hdc, 0, None, CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBkColor(hdc: HDc, color: u32) -> u32 {
    state(hdc, 1, Some(color), CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBkColor(hdc: HDc) -> u32 {
    state(hdc, 1, None, CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBkMode(hdc: HDc, mode: i32) -> i32 {
    state(hdc, 2, Some(mode as u32), 0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBkMode(hdc: HDc) -> i32 {
    state(hdc, 2, None, 0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetTextAlign(hdc: HDc, align: u32) -> u32 {
    state(hdc, 3, Some(align), GDI_ERROR)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextAlign(hdc: HDc) -> u32 {
    state(hdc, 3, None, GDI_ERROR)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextMetricsW(hdc: HDc, tm: GuestPtr<TextMetricW>) -> u32 {
    text(t::METRICS, (hdc, tm, false)).told()
}

/// `BOOL GetTextMetricsA(HDC, LPTEXTMETRICA)`: the characters as bytes
/// (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn GetTextMetricsA(hdc: HDc, tm: GuestPtr<TextMetricA>) -> u32 {
    text(t::METRICS, (hdc, tm, true)).told()
}

// ------------------------------------------------------------ extents and output

/// Where an extent function puts what it finds.
#[derive(Clone, Copy)]
struct Extents {
    /// How many characters are not past `max`, if the program wants to know.
    fit: GuestPtr<i32>,
    max: i32,
    /// Where each one ends.
    dx: GuestPtr<i32>,
    size: GuestPtr<Size>,
}

impl Extents {
    fn of(size: GuestPtr<Size>) -> Extents {
        Extents { fit: GuestPtr::null(), max: -1, dx: GuestPtr::null(), size }
    }

    fn within(max: i32, fit: GuestPtr<i32>, dx: GuestPtr<i32>, size: GuestPtr<Size>) -> Extents {
        Extents { fit, max: if fit.is_null() { -1 } else { max }, dx, size }
    }
}

/// The extent functions, whose text is not `kerned`. Without a place for the
/// size the last error is 0 (native run 51923981536, D1404).
fn extent(hdc: HDc, string: GuestPtr<u16>, count: i32, out: Extents, kerned: bool) -> u32 {
    if out.size.is_null() {
        return fail(Win32::SUCCESS);
    }
    if count < 0 {
        return fail(Win32::INVALID_PARAMETER);
    }
    text(t::EXTENT, (hdc, string, count, out.max, out.fit, out.dx, out.size, kerned)).told()
}

/// [`extent`] of `count` bytes in the ANSI code page.
fn extent_a(hdc: HDc, string: GuestPtr<u8>, count: i32, out: Extents) -> u32 {
    if count < 0 {
        return fail(Win32::INVALID_PARAMETER);
    }
    match Units::read(string, count) {
        Ok(u) => extent(hdc, u.at(), u.len() as i32, out, false),
        Err(e) => fail(e),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPoint32W(hdc: HDc, string: GuestPtr<u16>, count: i32, size: GuestPtr<Size>) -> u32 {
    extent(hdc, string, count, Extents::of(size), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPointW(hdc: HDc, string: GuestPtr<u16>, count: i32, size: GuestPtr<Size>) -> u32 {
    extent(hdc, string, count, Extents::of(size), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentExPointW(
    hdc: HDc,
    string: GuestPtr<u16>,
    count: i32,
    max: i32,
    fit: GuestPtr<i32>,
    dx: GuestPtr<i32>,
    size: GuestPtr<Size>,
) -> u32 {
    extent(hdc, string, count, Extents::within(max, fit, dx, size), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPoint32A(hdc: HDc, string: GuestPtr<u8>, count: i32, size: GuestPtr<Size>) -> u32 {
    extent_a(hdc, string, count, Extents::of(size))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentExPointA(
    hdc: HDc,
    string: GuestPtr<u8>,
    count: i32,
    max: i32,
    fit: GuestPtr<i32>,
    dx: GuestPtr<i32>,
    size: GuestPtr<Size>,
) -> u32 {
    extent_a(hdc, string, count, Extents::within(max, fit, dx, size))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ExtTextOutW(
    hdc: HDc,
    x: i32,
    y: i32,
    options: u32,
    rect: GuestPtr<Rect>,
    string: GuestPtr<u16>,
    count: u32,
    dx: GuestPtr<i32>,
) -> u32 {
    let n = if string.is_null() { 0 } else { count };
    text(t::OUT, (hdc, x, y, options, rect, string, n, dx)).told()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ExtTextOutA(
    hdc: HDc,
    x: i32,
    y: i32,
    options: u32,
    rect: GuestPtr<Rect>,
    string: GuestPtr<u8>,
    count: u32,
    dx: GuestPtr<i32>,
) -> u32 {
    match Units::read(string, if string.is_null() { 0 } else { count as i32 }) {
        Ok(u) => text(t::OUT, (hdc, x, y, options, rect, u.at(), u.len(), dx)).told(),
        Err(e) => fail(e),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn TextOutW(hdc: HDc, x: i32, y: i32, string: GuestPtr<u16>, count: i32) -> u32 {
    if count < 0 || string.is_null() && count != 0 {
        return fail(Win32::INVALID_PARAMETER);
    }
    ExtTextOutW(hdc, x, y, 0, GuestPtr::null(), string, count as u32, GuestPtr::null())
}

#[unsafe(no_mangle)]
pub extern "system" fn TextOutA(hdc: HDc, x: i32, y: i32, string: GuestPtr<u8>, count: i32) -> u32 {
    if count < 0 || string.is_null() && count != 0 {
        return fail(Win32::INVALID_PARAMETER);
    }
    ExtTextOutA(hdc, x, y, 0, GuestPtr::null(), string, count as u32, GuestPtr::null())
}

// ------------------------------------------------------------ enumerating fonts

const TRUETYPE_FONTTYPE: u32 = 4;

/// `FONTENUMPROCW`, with the structures that EnumFontFamiliesEx passes.
pub type FontProcW = FnPtr<extern "system" fn(GuestPtr<EnumLogFontExW>, GuestPtr<NewTextMetricExW>, u32, SPtr) -> i32>;
/// `FONTENUMPROCA`, as [`FontProcW`].
pub type FontProcA = FnPtr<extern "system" fn(GuestPtr<EnumLogFontExA>, GuestPtr<NewTextMetricExA>, u32, SPtr) -> i32>;

/// The fonts to enumerate: the host's records of [`t::ENUM_RECORD`] bytes.
struct Fonts {
    records: Option<HeapBlock>,
    count: usize,
}

impl Fonts {
    /// Those of the family `face`, or every family (`ex`: ExW's lfCharSet).
    fn find(face: GuestPtr<u16>, ex: Option<u8>) -> Result<Fonts, Win32> {
        let ask = |to: GuestPtr<u8>, room: u64| {
            text(t::ENUM, (face, to, room, ex.is_some(), u32::from(ex.unwrap_or(0)))).ok::<u64>()
        };
        let n = ask(GuestPtr::null(), 0)?;
        if n == 0 {
            return Ok(Fonts { records: None, count: 0 });
        }
        let records = HeapBlock::new(n * t::ENUM_RECORD).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        // The records written: no more than the block holds.
        let count = ask(records.start(), n)?.min(n) as usize;
        Ok(Fonts { records: Some(records), count })
    }

    /// Each font to `each` until it returns 0: its value, or 1 when there was
    /// none. The records go with a procedure that leaves by an exception, too.
    fn each(self, mut each: impl FnMut(GuestPtr<EnumLogFontExW>, GuestPtr<NewTextMetricExW>) -> i32) -> i32 {
        let Fonts { records: Some(records), count } = self else { return 1 };
        let (_, last) = keeping(records, |records| {
            let at = records.start::<u8>();
            let mut last = 1;
            for i in 0..count {
                let font = at.add(i * t::ENUM_RECORD as usize);
                last = each(font.cast(), font.add(t::ENUM_METRICS as usize).cast());
                if last == 0 {
                    break;
                }
            }
            last
        });
        last
    }
}

/// Each font of [`Fonts::find`] to `proc`.
fn enum_w(face: GuestPtr<u16>, charset: Option<u8>, proc: FontProcW, lparam: SPtr) -> i32 {
    match Fonts::find(face, charset) {
        Ok(fonts) => fonts.each(|font, tm| called(proc).call((font, tm, TRUETYPE_FONTTYPE, lparam))),
        Err(e) => fail(e),
    }
}

/// `int EnumFontFamiliesW(HDC, LPCWSTR face, FONTENUMPROCW, LPARAM)`: each
/// installed family (`face` NULL or empty), or each style of the family
/// named, to the procedure as (ENUMLOGFONTW*, NEWTEXTMETRICW*,
/// TRUETYPE_FONTTYPE, lParam) until it returns 0. The value is the last
/// call's, or 1 when nothing was enumerated. The fonts are the installed
/// ones; `hdc` names no device fonts, so it is not consulted.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontFamiliesW(_hdc: HDc, face: GuestPtr<u16>, proc: FontProcW, lparam: SPtr) -> i32 {
    enum_w(face, None, proc, lparam)
}

/// `int EnumFontsW(HDC, LPCWSTR face, FONTENUMPROCW, LPARAM)`: as
/// EnumFontFamiliesW; the procedure's LOGFONTW and TEXTMETRICW are the
/// starts of the structures that one passes.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontsW(hdc: HDc, face: GuestPtr<u16>, proc: FontProcW, lparam: SPtr) -> i32 {
    EnumFontFamiliesW(hdc, face, proc, lparam)
}

const DEFAULT_CHARSET: u8 = 1;

/// `int EnumFontFamiliesExW(HDC, LPLOGFONTW, FONTENUMPROCW, LPARAM, DWORD)`:
/// as EnumFontFamiliesW for lfFaceName, in the charset lfCharSet names:
/// DEFAULT_CHARSET gives each font once per charset its code page bits
/// cover, another charset only the fonts covering it. The procedure gets
/// ENUMLOGFONTEXW* and NEWTEXTMETRICEXW*. A NULL LOGFONT is read as an
/// empty one with DEFAULT_CHARSET; the flags are reserved.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontFamiliesExW(
    _hdc: HDc,
    lf: GuestPtr<LogFontW>,
    proc: FontProcW,
    lparam: SPtr,
    _flags: u32,
) -> i32 {
    if lf.is_null() {
        return enum_w(GuestPtr::null(), Some(DEFAULT_CHARSET), proc, lparam);
    }
    let mut lf = lf.read();
    // Any face's name ends within the structure.
    lf.face_name[31] = 0;
    enum_w(ptr::start_of_mut(&mut lf.face_name), Some(lf.char_set), proc, lparam)
}

/// `HFONT CreateFontIndirectA(const LOGFONTA *)`: CreateFontIndirectW's,
/// the face name in the ANSI code page (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn CreateFontIndirectA(lf: GuestPtr<LogFontA>) -> HFont {
    if lf.is_null() {
        return CreateFontIndirectW(GuestPtr::null());
    }
    let mut a = lf.read();
    let mut w = LogFontW {
        height: a.height,
        width: a.width,
        escapement: a.escapement,
        orientation: a.orientation,
        weight: a.weight,
        italic: a.italic,
        underline: a.underline,
        strike_out: a.strike_out,
        char_set: a.char_set,
        out_precision: a.out_precision,
        clip_precision: a.clip_precision,
        quality: a.quality,
        pitch_and_family: a.pitch_and_family,
        face_name: face_from_a(&mut a.face_name),
    };
    CreateFontIndirectW(GuestPtr::of(&mut w))
}

/// `HFONT CreateFontA(...)`: CreateFontW's, the face name in the ANSI code
/// page (D1200).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateFontA(
    height: i32,
    width: i32,
    escapement: i32,
    orientation: i32,
    weight: i32,
    italic: u32,
    underline: u32,
    strikeout: u32,
    charset: u32,
    out_precision: u32,
    clip_precision: u32,
    quality: u32,
    pitch_family: u32,
    face: GuestPtr<u8>,
) -> HFont {
    let mut name = [0u16; 32];
    if !face.is_null() {
        let mut bytes = [0u8; 32];
        // At most 31 bytes, read up to the face's NUL.
        let given = GuestSlice::new(face, 31).iter().take_while(|&c| c != 0);
        for (d, c) in bytes.iter_mut().zip(given) {
            *d = c;
        }
        name = face_from_a(&mut bytes);
    }
    CreateFontW(
        height,
        width,
        escapement,
        orientation,
        weight,
        italic,
        underline,
        strikeout,
        charset,
        out_precision,
        clip_precision,
        quality,
        pitch_family,
        ptr::start_of_mut(&mut name),
    )
}

/// The numbers of `w`, whose characters are bytes: GetTextMetricsA's.
fn metrics_a(w: &TextMetricW) -> TextMetricA {
    let byte = |c: u16| c.min(0xFF) as u8;
    TextMetricA {
        height: w.height,
        ascent: w.ascent,
        descent: w.descent,
        internal_leading: w.internal_leading,
        external_leading: w.external_leading,
        ave_char_width: w.ave_char_width,
        max_char_width: w.max_char_width,
        weight: w.weight,
        overhang: w.overhang,
        digitized_aspect_x: w.digitized_aspect_x,
        digitized_aspect_y: w.digitized_aspect_y,
        first_char: byte(w.first_char),
        last_char: byte(w.last_char),
        default_char: byte(w.default_char),
        break_char: byte(w.break_char),
        italic: w.italic,
        underlined: w.underlined,
        struck_out: w.struck_out,
        pitch_and_family: w.pitch_and_family,
        char_set: w.char_set,
        _pad0: [0; 3],
    }
}

/// GetOutlineTextMetricsW's bytes of one font, in memory of the DLL's own:
/// another thread may select another font between two calls, so that the
/// size and the numbers are those of one call.
fn outline_metrics(hdc: HDc) -> Option<(HeapBlock, u32)> {
    let mut room = 1024;
    loop {
        let Some(b) = HeapBlock::new_zeroed(u64::from(room)) else {
            set_last(Win32::NOT_ENOUGH_MEMORY);
            return None;
        };
        if GetOutlineTextMetricsW(hdc, room, b.start()) == 0 {
            return None;
        }
        let need = field!(b.start::<OutlineTextMetricW>(), OutlineTextMetricW.size).read();
        if need <= room {
            return Some((b, need));
        }
        room = need;
    }
}

/// `UINT GetOutlineTextMetricsA(HDC, UINT, LPOUTLINETEXTMETRICA)`:
/// GetOutlineTextMetricsW's numbers, TEXTMETRICA and the four names in the
/// ANSI code page, one after the other behind the structure; sizes and a
/// short buffer as there (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn GetOutlineTextMetricsA(hdc: HDc, size: u32, out: GuestPtr<OutlineTextMetricA>) -> u32 {
    let Some((w, need)) = outline_metrics(hdc) else { return 0 };
    // A unit takes at most three bytes (UTF-8).
    let room = 2 * need as usize;
    let Some(a) = HeapBlock::new(room as u64) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    let from = w.start::<OutlineTextMetricW>().read();
    let mut otm = OutlineTextMetricA::from_w(&from, metrics_a(&from.text_metrics));
    let mut end = size_of::<OutlineTextMetricA>();
    let mut name = |offset: Ptr| {
        let name = ptr::wide_str(w.start::<u8>().add(offset as usize).cast());
        // The NUL as well.
        let name = GuestSlice::new(name.ptr(), name.len() + 1);
        let at = end;
        end += to_ansi(GuestSlice::new(a.start::<u8>().add(at), room.saturating_sub(at)), name) as usize;
        nt_types::narrow(at as u64)
    };
    otm.family_name = name(from.family_name);
    otm.face_name = name(from.face_name);
    otm.style_name = name(from.style_name);
    otm.full_name = name(from.full_name);
    otm.size = end as u32;
    a.start::<OutlineTextMetricA>().write(otm);
    drop(w);
    if out.is_null() {
        return end as u32;
    }
    let n = (end as u32).min(size);
    keeping(a, |a| ptr::copy(out.addr(), a.addr(), u64::from(n)));
    n
}

/// `BOOL TranslateCharsetInfo(DWORD *src, LPCHARSETINFO, DWORD flags)`: the
/// character set, its ANSI code page and its FONTSIGNATURE bit, from a
/// character set or a code page (`src` is the value itself) or from fsCsb
/// (`src` points to it). A value no character set has fails, as does
/// TCI_SRCLOCALE, which is not there (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn TranslateCharsetInfo(src: GuestPtr<u32>, out: GuestPtr<CharsetInfo>, flags: u32) -> u32 {
    use nt_types::charset;
    if out.is_null() || flags == 3 && src.is_null() {
        return 0; // and no error (run C51)
    }
    let value = src.addr() as u32; // raw-address: with these flags `src` is the number itself
    let found = match flags {
        1 => charset::by_charset(value),
        2 => charset::by_code_page(value),
        3 => charset::by_signature(src.read_once()),
        0x1000 => return fail(Win32::NOT_SUPPORTED),
        _ => None,
    };
    let Some(c) = found else { return fail(Win32::INVALID_PARAMETER) };
    let fs = FontSignature { usb: [0; 4], csb: [1 << c.bit, 0] };
    out.write(CharsetInfo { charset: c.charset.into(), acp: c.code_page.into(), fs });
    1
}

/// `DWORD GetFontLanguageInfo(HDC)`: GCP_DBCS for a font of a double-byte
/// character set, GCP_USEKERNING for one with kerning pairs (native run
/// 51923981536, D1404): GetCharacterPlacement does no reordering, shaping
/// or ligation of its own. GCP_ERROR without a DC (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn GetFontLanguageInfo(hdc: HDc) -> u32 {
    const GCP_DBCS: u32 = 1;
    const GCP_USEKERNING: u32 = 8;
    const GCP_ERROR: u32 = 0x8000;
    let mut tm = TextMetricA::default();
    if GetTextMetricsA(hdc, GuestPtr::of(&mut tm)) == 0 {
        return GCP_ERROR;
    }
    let pairs = GetKerningPairsW(hdc, 0, GuestPtr::null());
    (if nt_types::charset::is_dbcs(tm.char_set) { GCP_DBCS } else { 0 }) | (if pairs != 0 { GCP_USEKERNING } else { 0 })
}

const GCP_JUSTIFY: u32 = 0x1_0000;
const GCP_MAXEXTENT: u32 = 0x10_0000;

/// `DWORD GetCharacterPlacementW(HDC, LPCWSTR, int count, int extent,
/// LPGCP_RESULTSW, DWORD flags)`: each unit's advance, caret position and
/// glyph in the DC's font, in the order of the string: nothing is
/// reordered or ligated, as GetFontLanguageInfo says. GCP_MAXEXTENT stops
/// before the unit that would pass `extent`. The advances are kerned with or
/// without GCP_USEKERNING (native run 51923981536, D1404). GCP_JUSTIFY is
/// refused with ERROR_NOT_SUPPORTED. The value is the width and height (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn GetCharacterPlacementW(
    hdc: HDc,
    string: GuestPtr<u16>,
    count: i32,
    extent_max: i32,
    results: GuestPtr<GcpResults>,
    flags: u32,
) -> u32 {
    if string.is_null() || count <= 0 || results.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    if flags & GCP_JUSTIFY != 0 {
        return fail(Win32::NOT_SUPPORTED);
    }
    let r = results.read();
    let n = (count as u32).min(r.n_glyphs) as usize;
    let Some(ends) = HeapBlock::new(4 * n.max(1) as u64) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    let mut size = Size::default();
    let out = Extents { dx: ends.start(), ..Extents::of(GuestPtr::of(&mut size)) };
    if n != 0 && extent(hdc, string, n as i32, out, true) == 0 {
        return 0;
    }
    let (_, width) = keeping(ends, |ends| {
        let ends = GuestSlice::new(ends.start::<i32>(), n);
        let fit = if flags & GCP_MAXEXTENT != 0 { ends.iter().take_while(|&e| e <= extent_max).count() } else { n };
        let mut start = 0;
        for (i, end) in ends.iter().take(fit).enumerate() {
            let put = |to: Ptr, v: i32| {
                if to != 0 {
                    place::<i32>(to).add(i).write(v);
                }
            };
            put(r.order, i as i32);
            put(r.dx, end - start);
            put(r.caret_pos, start);
            if r.class != 0 {
                const GCPCLASS_LATIN: u8 = 1;
                place::<u8>(r.class).add(i).write(GCPCLASS_LATIN);
            }
            start = end;
        }
        if r.glyphs != 0 {
            GetGlyphIndicesW(hdc, string, fit as i32, place(r.glyphs), 0);
        }
        if r.out_string != 0 {
            let to = place::<u16>(r.out_string);
            ptr::copy(to.addr(), string.addr(), 2 * fit as u64);
            if fit < r.n_glyphs as usize {
                to.add(fit).write(0);
            }
        }
        field!(results, GcpResults.n_glyphs).write(fit as u32);
        field!(results, GcpResults.max_fit).write(fit as i32);
        start
    });
    (width as u32 & 0xFFFF) | (size.cy as u32) << 16
}

/// `DWORD GetCharacterPlacementA(...)`: GetCharacterPlacementW's for text
/// in the ANSI code page, an entry for each of its characters (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn GetCharacterPlacementA(
    hdc: HDc,
    string: GuestPtr<u8>,
    count: i32,
    extent_max: i32,
    results: GuestPtr<GcpResults>,
    flags: u32,
) -> u32 {
    if string.is_null() || count <= 0 || results.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let w = match Units::read(string, count) {
        Ok(w) => w,
        Err(e) => return fail(e),
    };
    let (_, placed) = keeping(w, |w| {
        let given = results.read();
        let mut r = GcpResults { out_string: 0, ..given };
        let placed = GetCharacterPlacementW(hdc, w.at(), w.len() as i32, extent_max, GuestPtr::of(&mut r), flags);
        if placed == 0 {
            return 0;
        }
        if given.out_string != 0 {
            let to = GuestSlice::new(place::<u8>(given.out_string), given.n_glyphs as usize);
            let written = to_ansi(to, GuestSlice::new(w.at(), r.n_glyphs as usize));
            if written < given.n_glyphs {
                to.set(written as usize, 0);
            }
        }
        results.write(GcpResults { out_string: given.out_string, ..r });
        placed
    });
    placed
}

/// The units of `src` (to a NUL) in the ANSI code page in `dst`,
/// NUL-terminated within its bytes.
fn narrow(dst: GuestSlice<u8>, src: GuestSlice<u16>) {
    let room = dst.len() - 1;
    let n = src.iter().take_while(|&c| c != 0).count();
    let written = to_ansi(GuestSlice::new(dst.ptr(), room), GuestSlice::new(src.ptr(), n));
    dst.set(written as usize, 0);
}

/// `int EnumFontFamiliesA(HDC, LPCSTR face, FONTENUMPROCA, LPARAM)`: as
/// EnumFontFamiliesW, the face name read and the procedure's ENUMLOGFONTA
/// and NEWTEXTMETRICA written in the ANSI code page. They are the first 156
/// and 72 bytes of the ENUMLOGFONTEXA (188) and NEWTEXTMETRICEXA (96) it
/// gets, as W's procedure gets the Ex structs. The TEXTMETRIC characters
/// are bytes as in GetTextMetricsA.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontFamiliesA(_hdc: HDc, face: GuestPtr<u8>, proc: FontProcA, lparam: SPtr) -> i32 {
    match AnsiName::read(face).and_then(|face| Fonts::find(face.at(), None)) {
        Ok(fonts) => enum_a(fonts, proc, lparam),
        Err(e) => fail(e),
    }
}

/// `int EnumFontFamiliesExA(HDC, LPLOGFONTA, FONTENUMPROCA, LPARAM,
/// DWORD)`: EnumFontFamiliesExW's fonts as EnumFontFamiliesA passes them.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontFamiliesExA(
    _hdc: HDc,
    lf: GuestPtr<LogFontA>,
    proc: FontProcA,
    lparam: SPtr,
    _flags: u32,
) -> i32 {
    let (mut face, mut charset) = ([0u16; 32], DEFAULT_CHARSET);
    if !lf.is_null() {
        let mut lf = lf.read();
        (face, charset) = (face_from_a(&mut lf.face_name), lf.char_set);
    }
    match Fonts::find(ptr::start_of_mut(&mut face), Some(charset)) {
        Ok(fonts) => enum_a(fonts, proc, lparam),
        Err(e) => fail(e),
    }
}

/// Each of `fonts` to `proc` as EnumFontFamiliesA says.
fn enum_a(fonts: Fonts, proc: FontProcA, lparam: SPtr) -> i32 {
    fonts.each(|elf_w, ntm_w| {
        // ENUMLOGFONTEXA: LOGFONTA (LOGFONTW's fields before lfFaceName,
        // then lfFaceName narrowed), and the three names narrowed.
        let lf_w = field!(elf_w, EnumLogFontExW.elf_log_font);
        let lf = lf_w.read();
        let mut elf = EnumLogFontExA {
            elf_log_font: LogFontA {
                height: lf.height,
                width: lf.width,
                escapement: lf.escapement,
                orientation: lf.orientation,
                weight: lf.weight,
                italic: lf.italic,
                underline: lf.underline,
                strike_out: lf.strike_out,
                char_set: lf.char_set,
                out_precision: lf.out_precision,
                clip_precision: lf.clip_precision,
                quality: lf.quality,
                pitch_and_family: lf.pitch_and_family,
                face_name: [0; 32],
            },
            ..EnumLogFontExA::default()
        };
        let a = GuestPtr::of(&mut elf);
        narrow(
            field!(field!(a, EnumLogFontExA.elf_log_font), LogFontA.face_name).into(),
            field!(lf_w, LogFontW.face_name).into(),
        );
        narrow(field!(a, EnumLogFontExA.elf_full_name).into(), field!(elf_w, EnumLogFontExW.elf_full_name).into());
        narrow(field!(a, EnumLogFontExA.elf_style).into(), field!(elf_w, EnumLogFontExW.elf_style).into());
        narrow(field!(a, EnumLogFontExA.elf_script).into(), field!(elf_w, EnumLogFontExW.elf_script).into());
        // NEWTEXTMETRICEXA: TEXTMETRICW's fields with the four characters
        // as bytes, the ntm fields, then FONTSIGNATURE.
        let w = ntm_w.read();
        let mut ntm = NewTextMetricExA {
            ntm_tm: NewTextMetricA {
                tm: metrics_a(&w.ntm_tm.tm),
                ntm_flags: w.ntm_tm.ntm_flags,
                ntm_size_em: w.ntm_tm.ntm_size_em,
                ntm_cell_height: w.ntm_tm.ntm_cell_height,
                ntm_avg_width: w.ntm_tm.ntm_avg_width,
            },
            ntm_font_sig: w.ntm_font_sig,
        };
        called(proc).call((a, GuestPtr::of(&mut ntm), TRUETYPE_FONTTYPE, lparam))
    })
}
