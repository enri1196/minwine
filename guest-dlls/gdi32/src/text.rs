//! Fonts and text output (M9 Task 26, D385): font objects and the DC's text
//! state live in the host, which realizes fonts on the system's fonts,
//! measures and draws. The A functions convert with the ANSI code page
//! (one UTF-16 unit per byte of a single-byte code page, whose lpDx and
//! lpnDx entries then match one to one).

use crate::imports as k;
use crate::{call, call_e, ptr, s};
use nt_types::window::{self as op, gdi_text as t};

const CLR_INVALID: u32 = 0xFFFF_FFFF;
const GDI_ERROR: u32 = 0xFFFF_FFFF;

/// A block of the process heap, freed when dropped.
struct Buf(u64);

impl Drop for Buf {
    fn drop(&mut self) {
        if self.0 != 0 {
            k::RtlFreeHeap(heap(), 0, self.0);
        }
    }
}

/// The process heap: PEB.ProcessHeap.
fn heap() -> u64 {
    ptr::read_u64(ptr::read_u64(ptr::teb() + 0x60) + 0x30)
}

/// `count` bytes of ANSI text as UTF-16 units: the buffer and how many.
fn widen(text: u64, count: i32) -> Option<(Buf, u64)> {
    let n = count.max(0) as u64;
    let b = Buf(k::RtlAllocateHeap(heap(), 0, 2 * n.max(1)));
    if b.0 == 0 {
        return None;
    }
    let mut written = 0u32;
    if n > 0 && k::RtlMultiByteToUnicodeN(b.0, (2 * n) as u32, ptr::addr_of(&mut written), text, n as u32) != 0 {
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
pub extern "system" fn CreateFontIndirectW(lf: u64) -> u64 {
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
    face: u64,
) -> u64 {
    let mut lf = [0u8; 92];
    for (i, v) in [height, width, escapement, orientation, weight].into_iter().enumerate() {
        lf[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
    }
    for (i, v) in [italic, underline, strikeout, charset, out_precision, clip_precision, quality, pitch_family]
        .into_iter()
        .enumerate()
    {
        lf[20 + i] = v as u8;
    }
    if face != 0 {
        for i in 0..31 {
            let c = ptr::read_u16(face + 2 * i as u64);
            if c == 0 {
                break;
            }
            lf[28 + 2 * i..30 + 2 * i].copy_from_slice(&c.to_le_bytes());
        }
    }
    CreateFontIndirectW(ptr::addr_of(&mut lf))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetTextColor(hdc: u64, color: u32) -> u32 {
    state(hdc, 0, Some(color), CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextColor(hdc: u64) -> u32 {
    state(hdc, 0, None, CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBkColor(hdc: u64, color: u32) -> u32 {
    state(hdc, 1, Some(color), CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBkColor(hdc: u64) -> u32 {
    state(hdc, 1, None, CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBkMode(hdc: u64, mode: i32) -> i32 {
    state(hdc, 2, Some(mode as u32), 0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBkMode(hdc: u64) -> i32 {
    state(hdc, 2, None, 0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetTextAlign(hdc: u64, align: u32) -> u32 {
    state(hdc, 3, Some(align), GDI_ERROR)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextAlign(hdc: u64) -> u32 {
    state(hdc, 3, None, GDI_ERROR)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextMetricsW(hdc: u64, tm: u64) -> u32 {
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
pub extern "system" fn GetTextExtentPoint32W(hdc: u64, text: u64, count: i32, size: u64) -> u32 {
    extent(hdc, text, count, -1, 0, 0, size)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPointW(hdc: u64, text: u64, count: i32, size: u64) -> u32 {
    extent(hdc, text, count, -1, 0, 0, size)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentExPointW(
    hdc: u64,
    text: u64,
    count: i32,
    max: i32,
    fit: u64,
    dx: u64,
    size: u64,
) -> u32 {
    extent(hdc, text, count, if fit != 0 { max } else { -1 }, fit, dx, size)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentPoint32A(hdc: u64, text: u64, count: i32, size: u64) -> u32 {
    let Some((b, n)) = widen(text, count) else {
        ptr::set_last_error(8);
        return 0;
    };
    extent(hdc, b.0, n as i32, -1, 0, 0, size)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTextExtentExPointA(
    hdc: u64,
    text: u64,
    count: i32,
    max: i32,
    fit: u64,
    dx: u64,
    size: u64,
) -> u32 {
    let Some((b, n)) = widen(text, count) else {
        ptr::set_last_error(8);
        return 0;
    };
    extent(hdc, b.0, n as i32, if fit != 0 { max } else { -1 }, fit, dx, size)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ExtTextOutW(
    hdc: u64,
    x: i32,
    y: i32,
    options: u32,
    rect: u64,
    text: u64,
    count: u32,
    dx: u64,
) -> u32 {
    let n = if text == 0 { 0 } else { u64::from(count) };
    call(op::GDI_TEXT, &[t::OUT, hdc, s(x), s(y), u64::from(options), rect, text, n, dx]) as u32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ExtTextOutA(
    hdc: u64,
    x: i32,
    y: i32,
    options: u32,
    rect: u64,
    text: u64,
    count: u32,
    dx: u64,
) -> u32 {
    let Some((b, n)) = widen(text, if text == 0 { 0 } else { count as i32 }) else {
        ptr::set_last_error(8);
        return 0;
    };
    call(op::GDI_TEXT, &[t::OUT, hdc, s(x), s(y), u64::from(options), rect, b.0, n, dx]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn TextOutW(hdc: u64, x: i32, y: i32, text: u64, count: i32) -> u32 {
    if count < 0 {
        ptr::set_last_error(87);
        return 0;
    }
    ExtTextOutW(hdc, x, y, 0, 0, text, count as u32, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn TextOutA(hdc: u64, x: i32, y: i32, text: u64, count: i32) -> u32 {
    if count < 0 {
        ptr::set_last_error(87);
        return 0;
    }
    ExtTextOutA(hdc, x, y, 0, 0, text, count as u32, 0)
}

/// `int EnumFontFamiliesW(HDC, LPCWSTR face, FONTENUMPROCW, LPARAM)`: each
/// installed family (`face` NULL or empty), or each style of the family
/// named, to the procedure as (ENUMLOGFONTW*, NEWTEXTMETRICW*,
/// TRUETYPE_FONTTYPE, lParam) until it returns 0. The value is the last
/// call's, or 1 when nothing was enumerated. The fonts are the installed
/// ones; `hdc` names no device fonts, so it is not consulted.
#[unsafe(no_mangle)]
pub extern "system" fn EnumFontFamiliesW(_hdc: u64, face: u64, proc: u64, lparam: u64) -> i32 {
    const TRUETYPE_FONTTYPE: u64 = 4;
    let size = t::ENUM_RECORD;
    let (n, e) = call_e(op::GDI_TEXT, &[t::ENUM, face, 0, 0]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if n == 0 {
        return 1;
    }
    let b = Buf(k::RtlAllocateHeap(heap(), 0, n * size));
    if b.0 == 0 {
        ptr::set_last_error(8);
        return 0;
    }
    let (n, e) = call_e(op::GDI_TEXT, &[t::ENUM, face, b.0, n]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    let mut ret = 1;
    for i in 0..n {
        let rec = b.0 + i * size;
        ret = ptr::call4(proc, rec, rec + 284, TRUETYPE_FONTTYPE, lparam) as i32;
        if ret == 0 {
            break;
        }
    }
    ret
}
