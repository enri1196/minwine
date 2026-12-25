//! Fonts and text output (M9 Task 26, D385): font objects and the DC's text
//! state live in the host, which realizes fonts on the system's fonts,
//! measures and draws. The A functions convert with the ANSI code page
//! (one UTF-16 unit per byte of a single-byte code page, whose lpDx and
//! lpnDx entries then match one to one).

use crate::imports::{self as k, HeapBlock};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::{call, call_e, ptr, s};
use guest_common::field;
use nt_types::abi::{
    EnumLogFontExA, EnumLogFontExW, LogFontA, LogFontW, NewTextMetricA, NewTextMetricExA, NewTextMetricExW, TextMetricA,
};
use nt_types::window::{self as op, gdi_text as t};
use nt_types::{Ptr, SPtr};

const CLR_INVALID: u32 = 0xFFFF_FFFF;
const GDI_ERROR: u32 = 0xFFFF_FFFF;

/// `count` bytes of ANSI text as UTF-16 units: the buffer and how many.
pub(crate) fn widen(text: u64, count: i32) -> Option<(HeapBlock, u64)> {
    let n = count.max(0) as u64;
    let b = HeapBlock::new(2 * n.max(1))?;
    let mut written = 0u32;
    if n > 0 && k::RtlMultiByteToUnicodeN(b.addr(), (2 * n) as u32, ptr::addr_of(&mut written), text, n as u32) != 0 {
        return None;
    }
    Some((b, u64::from(written / 2)))
}

fn state(hdc: u64, which: u32, set: Option<u32>, bad: u32) -> u32 {
    let (v, e) =
        call_e(op::GDI_TEXT, &[t::STATE, hdc, u64::from(which), u64::from(set.is_some()), u64::from(set.unwrap_or(0))]);
    if e != 0 {
        ptr::set_last_error(e);
        return bad;
    }
    v as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateFontIndirectW(lf: Ptr) -> u64 {
    let lf = nt_types::wide(lf);
    if lf == 0 {
        ptr::set_last_error(87);
        return 0;
    }
    call(op::GDI_TEXT, &[t::CREATE_FONT, lf])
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
    face: Ptr,
) -> u64 {
    let face = nt_types::wide(face);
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
    if face != 0 {
        // At most 31 units, read up to the face's NUL.
        let units = GuestSlice::new(GuestPtr::<u16>::new(face), 31).iter().take_while(|&c| c != 0);
        for (d, c) in lf.face_name.iter_mut().zip(units) {
            *d = c;
        }
    }
    CreateFontIndirectW(nt_types::narrow(GuestPtr::of(&mut lf).addr()))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetTextColor(hdc: SPtr, color: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 0, Some(color), CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextColor(hdc: SPtr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 0, None, CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBkColor(hdc: SPtr, color: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 1, Some(color), CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBkColor(hdc: SPtr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 1, None, CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBkMode(hdc: SPtr, mode: i32) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 2, Some(mode as u32), 0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBkMode(hdc: SPtr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 2, None, 0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetTextAlign(hdc: SPtr, align: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 3, Some(align), GDI_ERROR)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextAlign(hdc: SPtr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 3, None, GDI_ERROR)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextMetricsW(hdc: SPtr, tm: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let tm = nt_types::wide(tm);
    call(op::GDI_TEXT, &[t::METRICS, hdc, tm, 0]) as u32
}

fn extent(hdc: u64, text: u64, count: i32, max: i32, fit: u64, dx: u64, size: u64) -> u32 {
    if count < 0 || size == 0 {
        ptr::set_last_error(87);
        return 0;
    }
    call(op::GDI_TEXT, &[t::EXTENT, hdc, text, count as u64, s(max), fit, dx, size]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPoint32W(hdc: SPtr, text: Ptr, count: i32, size: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let text = nt_types::wide(text);
    let size = nt_types::wide(size);
    extent(hdc, text, count, -1, 0, 0, size)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPointW(hdc: SPtr, text: Ptr, count: i32, size: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let text = nt_types::wide(text);
    let size = nt_types::wide(size);
    extent(hdc, text, count, -1, 0, 0, size)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentExPointW(
    hdc: SPtr,
    text: Ptr,
    count: i32,
    max: i32,
    fit: Ptr,
    dx: Ptr,
    size: Ptr,
) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let text = nt_types::wide(text);
    let fit = nt_types::wide(fit);
    let dx = nt_types::wide(dx);
    let size = nt_types::wide(size);
    extent(hdc, text, count, if fit != 0 { max } else { -1 }, fit, dx, size)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPoint32A(hdc: SPtr, text: Ptr, count: i32, size: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let text = nt_types::wide(text);
    let size = nt_types::wide(size);
    let Some((b, n)) = widen(text, count) else {
        ptr::set_last_error(8);
        return 0;
    };
    extent(hdc, b.addr(), n as i32, -1, 0, 0, size)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentExPointA(
    hdc: SPtr,
    text: Ptr,
    count: i32,
    max: i32,
    fit: Ptr,
    dx: Ptr,
    size: Ptr,
) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let text = nt_types::wide(text);
    let fit = nt_types::wide(fit);
    let dx = nt_types::wide(dx);
    let size = nt_types::wide(size);
    let Some((b, n)) = widen(text, count) else {
        ptr::set_last_error(8);
        return 0;
    };
    extent(hdc, b.addr(), n as i32, if fit != 0 { max } else { -1 }, fit, dx, size)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ExtTextOutW(
    hdc: SPtr,
    x: i32,
    y: i32,
    options: u32,
    rect: Ptr,
    text: Ptr,
    count: u32,
    dx: Ptr,
) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let rect = nt_types::wide(rect);
    let text = nt_types::wide(text);
    let dx = nt_types::wide(dx);
    let n = if text == 0 { 0 } else { u64::from(count) };
    call(op::GDI_TEXT, &[t::OUT, hdc, s(x), s(y), u64::from(options), rect, text, n, dx]) as u32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ExtTextOutA(
    hdc: SPtr,
    x: i32,
    y: i32,
    options: u32,
    rect: Ptr,
    text: Ptr,
    count: u32,
    dx: Ptr,
) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let rect = nt_types::wide(rect);
    let text = nt_types::wide(text);
    let dx = nt_types::wide(dx);
    let Some((b, n)) = widen(text, if text == 0 { 0 } else { count as i32 }) else {
        ptr::set_last_error(8);
        return 0;
    };
    call(op::GDI_TEXT, &[t::OUT, hdc, s(x), s(y), u64::from(options), rect, b.addr(), n, dx]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn TextOutW(hdc: SPtr, x: i32, y: i32, text: Ptr, count: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let text = nt_types::wide(text);
    if count < 0 {
        ptr::set_last_error(87);
        return 0;
    }
    ExtTextOutW(nt_types::narrow(hdc), x, y, 0, 0, nt_types::narrow(text), count as u32, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn TextOutA(hdc: SPtr, x: i32, y: i32, text: Ptr, count: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let text = nt_types::wide(text);
    if count < 0 {
        ptr::set_last_error(87);
        return 0;
    }
    ExtTextOutA(nt_types::narrow(hdc), x, y, 0, 0, nt_types::narrow(text), count as u32, 0)
}

const TRUETYPE_FONTTYPE: u64 = 4;

/// The fonts to enumerate (`ex`: ExW's lfCharSet), as host records of
/// `t::ENUM_RECORD` bytes, and how many; `None` with the last error set.
fn fonts(face: u64, ex: Option<u8>) -> Option<(Option<HeapBlock>, u64)> {
    let (is_ex, charset) = (u64::from(ex.is_some()), u64::from(ex.unwrap_or(0)));
    let (n, e) = call_e(op::GDI_TEXT, &[t::ENUM, face, 0, 0, is_ex, charset]);
    if e != 0 {
        ptr::set_last_error(e);
        return None;
    }
    if n == 0 {
        return Some((None, 0));
    }
    let Some(b) = HeapBlock::new(n * t::ENUM_RECORD) else {
        ptr::set_last_error(8);
        return None;
    };
    let (got, e) = call_e(op::GDI_TEXT, &[t::ENUM, face, b.addr(), n, is_ex, charset]);
    if e != 0 {
        ptr::set_last_error(e);
        return None;
    }
    // The records written: no more than the buffer holds.
    Some((Some(b), got.min(n)))
}

/// Each record to `each` until it returns 0: its value, or 1 when there
/// was none.
fn each_font(b: &Option<HeapBlock>, n: u64, mut each: impl FnMut(u64) -> i32) -> i32 {
    let base = b.as_ref().map_or(0, HeapBlock::addr);
    let mut ret = 1;
    for i in 0..n {
        ret = each(base + i * t::ENUM_RECORD);
        if ret == 0 {
            break;
        }
    }
    ret
}

/// `int EnumFontFamiliesW(HDC, LPCWSTR face, FONTENUMPROCW, LPARAM)`: each
/// installed family (`face` NULL or empty), or each style of the family
/// named, to the procedure as (ENUMLOGFONTW*, NEWTEXTMETRICW*,
/// TRUETYPE_FONTTYPE, lParam) until it returns 0. The value is the last
/// call's, or 1 when nothing was enumerated. The fonts are the installed
/// ones; `hdc` names no device fonts, so it is not consulted.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontFamiliesW(_hdc: SPtr, face: Ptr, proc: Ptr, lparam: SPtr) -> i32 {
    let _hdc = nt_types::wide_s(_hdc);
    let face = nt_types::wide(face);
    let proc = nt_types::wide(proc);
    let lparam = nt_types::wide_s(lparam);
    let Some((b, n)) = fonts(face, None) else {
        return 0;
    };
    each_font(&b, n, |rec| ptr::call4(proc, rec, rec + t::ENUM_METRICS, TRUETYPE_FONTTYPE, lparam) as i32)
}

/// `int EnumFontsW(HDC, LPCWSTR face, FONTENUMPROCW, LPARAM)`: as
/// EnumFontFamiliesW; the procedure's LOGFONTW and TEXTMETRICW are the
/// starts of the structures that one passes.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontsW(hdc: SPtr, face: Ptr, proc: Ptr, lparam: SPtr) -> i32 {
    EnumFontFamiliesW(hdc, face, proc, lparam)
}

/// `int EnumFontFamiliesExW(HDC, LPLOGFONTW, FONTENUMPROCW, LPARAM, DWORD)`:
/// as EnumFontFamiliesW for lfFaceName, in the charset lfCharSet names:
/// DEFAULT_CHARSET gives each font once per charset its code page bits
/// cover, another charset only the fonts covering it. The procedure gets
/// ENUMLOGFONTEXW* and NEWTEXTMETRICEXW*. A NULL LOGFONT is read as an
/// empty one with DEFAULT_CHARSET; the flags are reserved.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontFamiliesExW(_hdc: SPtr, lf: Ptr, proc: Ptr, lparam: SPtr, _flags: u32) -> i32 {
    let _hdc = nt_types::wide_s(_hdc);
    let lf = nt_types::wide(lf);
    let proc = nt_types::wide(proc);
    let lparam = nt_types::wide_s(lparam);
    const DEFAULT_CHARSET: u8 = 1;
    let (face, charset) = if lf == 0 {
        (0, DEFAULT_CHARSET)
    } else {
        let lf = GuestPtr::<LogFontW>::new(lf);
        (field!(lf, LogFontW.face_name).addr(), field!(lf, LogFontW.char_set).read())
    };
    let Some((b, n)) = fonts(face, Some(charset)) else {
        return 0;
    };
    each_font(&b, n, |rec| ptr::call4(proc, rec, rec + t::ENUM_METRICS, TRUETYPE_FONTTYPE, lparam) as i32)
}

/// The units of `src` (to a NUL) in the ANSI code page in `dst`,
/// NUL-terminated within its bytes.
fn narrow(dst: GuestSlice<u8>, src: GuestSlice<u16>) {
    let cap = dst.len() as u32;
    let n = src.iter().take_while(|&c| c != 0).count() as u32;
    let mut written = 0u32;
    if k::RtlUnicodeToMultiByteN(dst.ptr().addr(), cap - 1, ptr::addr_of(&mut written), src.ptr().addr(), 2 * n) != 0 {
        written = 0;
    }
    dst.set(written.min(cap - 1) as usize, 0);
}

/// `int EnumFontFamiliesA(HDC, LPCSTR face, FONTENUMPROCA, LPARAM)`: as
/// EnumFontFamiliesW, the face name read and the procedure's ENUMLOGFONTA
/// and NEWTEXTMETRICA written in the ANSI code page. They are the first 156
/// and 72 bytes of the ENUMLOGFONTEXA (188) and NEWTEXTMETRICEXA (96) it
/// gets, as W's procedure gets the Ex structs. The TEXTMETRIC characters
/// are bytes as in GetTextMetricsA.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontFamiliesA(_hdc: SPtr, face: Ptr, proc: Ptr, lparam: SPtr) -> i32 {
    let _hdc = nt_types::wide_s(_hdc);
    let face = nt_types::wide(face);
    let proc = nt_types::wide(proc);
    let lparam = nt_types::wide_s(lparam);
    let wide = if face == 0 {
        None
    } else {
        // The NUL converted too, so the host reads a terminated name.
        let Some((w, _)) = widen(face, ptr::strlen(face) as i32 + 1) else {
            ptr::set_last_error(8);
            return 0;
        };
        Some(w)
    };
    enum_a(wide.as_ref().map_or(0, HeapBlock::addr), None, proc, lparam)
}

/// Each font of [`fonts`] to `proc`, a FONTENUMPROCA, as EnumFontFamiliesA
/// says.
pub(crate) fn enum_a(face: u64, charset: Option<u8>, proc: u64, lparam: u64) -> i32 {
    let Some((b, n)) = fonts(face, charset) else {
        return 0;
    };
    each_font(&b, n, |rec| {
        // ENUMLOGFONTEXA: LOGFONTA (LOGFONTW's fields before lfFaceName,
        // then lfFaceName narrowed), and the three names narrowed.
        let elf_w = GuestPtr::<EnumLogFontExW>::new(rec);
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
        let w = GuestPtr::<NewTextMetricExW>::new(rec + t::ENUM_METRICS).read();
        let tm = w.ntm_tm.tm;
        let byte = |c: u16| c.min(0xFF) as u8;
        let mut ntm = NewTextMetricExA {
            ntm_tm: NewTextMetricA {
                tm: TextMetricA {
                    height: tm.height,
                    ascent: tm.ascent,
                    descent: tm.descent,
                    internal_leading: tm.internal_leading,
                    external_leading: tm.external_leading,
                    ave_char_width: tm.ave_char_width,
                    max_char_width: tm.max_char_width,
                    weight: tm.weight,
                    overhang: tm.overhang,
                    digitized_aspect_x: tm.digitized_aspect_x,
                    digitized_aspect_y: tm.digitized_aspect_y,
                    first_char: byte(tm.first_char),
                    last_char: byte(tm.last_char),
                    default_char: byte(tm.default_char),
                    break_char: byte(tm.break_char),
                    italic: tm.italic,
                    underlined: tm.underlined,
                    struck_out: tm.struck_out,
                    pitch_and_family: tm.pitch_and_family,
                    char_set: tm.char_set,
                    _pad0: [0; 3],
                },
                ntm_flags: w.ntm_tm.ntm_flags,
                ntm_size_em: w.ntm_tm.ntm_size_em,
                ntm_cell_height: w.ntm_tm.ntm_cell_height,
                ntm_avg_width: w.ntm_tm.ntm_avg_width,
            },
            ntm_font_sig: w.ntm_font_sig,
        };
        ptr::call4(proc, a.addr(), GuestPtr::of(&mut ntm).addr(), TRUETYPE_FONTTYPE, lparam) as i32
    })
}
