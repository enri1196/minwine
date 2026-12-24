//! DrawStateW (D905): text, an icon, a bitmap or a program's drawing at a
//! point, in the normal state, and text in the disabled (embossed) and
//! mono states. The dithered state (DSS_UNION), and the disabled and mono
//! states of an icon, a bitmap or a program's drawing, need the image as a
//! mask, which this subset does not make: they fail with
//! ERROR_NOT_SUPPORTED (`limit user32-drawstate`), drawing nothing.

use crate::call_e;
use crate::draw::{DrawTextW, GetSysColor};
use crate::ptr;
use nt_types::Ptr;
use nt_types::SPtr;
use nt_types::abi::{Bitmap, LogBrush, Point, Rect};
use nt_types::window::{self as op, gdi_dc, gdi_text as t};

const DST_COMPLEX: u32 = 0;
const DST_TEXT: u32 = 1;
const DST_PREFIXTEXT: u32 = 2;
const DST_ICON: u32 = 3;
const DST_BITMAP: u32 = 4;
const DSS_UNION: u32 = 0x10;
const DSS_DISABLED: u32 = 0x20;
const DSS_MONO: u32 = 0x80;
const DSS_HIDEPREFIX: u32 = 0x200;
const DSS_PREFIXONLY: u32 = 0x400;
const DSS_RIGHT: u32 = 0x8000;
const DT_RIGHT: u32 = 0x2;
const DT_SINGLELINE: u32 = 0x20;
const DT_NOCLIP: u32 = 0x100;
const DT_CALCRECT: u32 = 0x400;
const DT_NOPREFIX: u32 = 0x800;
const DT_HIDEPREFIX: u32 = 0x10_0000;
const DT_PREFIXONLY: u32 = 0x20_0000;
const COLOR_3DSHADOW: i32 = 16;
const COLOR_3DHILIGHT: i32 = 20;
const DI_NORMAL: u32 = 3;
const SRCCOPY: u64 = 0x00CC_0020;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;

fn fail(e: u32) -> u32 {
    ptr::set_last_error(e);
    0
}

/// A DC's text state value `which` (0 the text colour, 2 the background
/// mode) set to `v`; the previous one.
fn text_state(hdc: u64, which: u64, v: u32) -> u32 {
    call_e(op::GDI_TEXT, &[t::STATE, hdc, which, 1, u64::from(v)]).0 as u32
}

/// GetObjectW's answer for `object` as a `T` (a LOGBRUSH, a BITMAP), if
/// it is one.
fn object<T: Default>(object: u64) -> Option<T> {
    let mut v = T::default();
    let size = core::mem::size_of::<T>();
    let (n, _) = call_e(op::GDI_OBJECT, &[object, size as u64, ptr::addr_of(&mut v), 0]);
    (n as usize >= size).then_some(v)
}

/// `f` with `hdc`'s viewport origin moved by `x`, `y`: a program's
/// drawing procedure draws from 0, 0 (inferred: Windows' way of placing
/// it is not observed).
fn at_origin(hdc: u64, x: i32, y: i32, f: impl FnOnce() -> u64) -> u64 {
    let mut old = Point::default();
    let s = |v: i32| i64::from(v) as u64;
    call_e(op::GDI_DC, &[gdi_dc::POINT, hdc, 0, 0, 0, ptr::addr_of(&mut old)]);
    call_e(op::GDI_DC, &[gdi_dc::POINT, hdc, 0, s(old.x.wrapping_add(x)), s(old.y.wrapping_add(y)), 0]);
    let v = f();
    call_e(op::GDI_DC, &[gdi_dc::POINT, hdc, 0, s(old.x), s(old.y), 0]);
    v
}

/// The text at `text` (`n` units) drawn on one line in the rectangle at
/// `x`, `y`, `cx` by `cy` with DrawText's `format`.
#[allow(clippy::too_many_arguments)]
fn text_at(hdc: u64, text: u64, n: i32, x: i32, y: i32, cx: i32, cy: i32, format: u32) -> bool {
    if n == 0 {
        return true;
    }
    let mut r = Rect { left: x, top: y, right: x.saturating_add(cx), bottom: y.saturating_add(cy) };
    DrawTextW(nt_types::narrow(hdc), nt_types::narrow(text), n, nt_types::narrow(ptr::addr_of(&mut r)), format) != 0
}

/// `BOOL DrawStateW(HDC hdc, HBRUSH hbrFore, DRAWSTATEPROC qfnCallBack,
/// LPARAM lData, WPARAM wData, int x, int y, int cx, int cy, UINT uFlags)`
/// (D905). Learn: `cx` and `cy` 0 take the image's size (text's from its
/// extent in the DC's font, a bitmap's from the bitmap, an icon's own);
/// text's length `wData` 0 means NUL-terminated; a procedure draws
/// DST_COMPLEX, and DST_TEXT or DST_PREFIXTEXT when one is given; DSS_MONO
/// uses `hbrFore`'s colour. The disabled state draws the text in the 3D
/// highlight colour one pixel right and down, then in the 3D shadow colour
/// over it (inferred from Windows' embossed look). A DST_COMPLEX without a
/// procedure, an unknown type, or DSS_MONO without a solid brush, is
/// ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn DrawStateW(
    hdc: SPtr,
    brush: SPtr,
    proc_: Ptr,
    data: SPtr,
    wdata: Ptr,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    flags: u32,
) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let brush = nt_types::wide_s(brush);
    let proc_ = nt_types::wide(proc_);
    let data = nt_types::wide_s(data);
    let wdata = nt_types::wide(wdata);
    let ty = flags & 0xF;
    let effect = flags & (DSS_UNION | DSS_DISABLED | DSS_MONO);
    let is_text = matches!(ty, DST_TEXT | DST_PREFIXTEXT);
    if !matches!(ty, DST_COMPLEX | DST_TEXT | DST_PREFIXTEXT | DST_ICON | DST_BITMAP)
        || (ty == DST_COMPLEX && proc_ == 0)
    {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if effect & DSS_UNION != 0 || (effect != 0 && (!is_text || proc_ != 0)) || effect == DSS_DISABLED | DSS_MONO {
        return fail(ERROR_NOT_SUPPORTED);
    }
    let (mut cx, mut cy) = (cx, cy);
    let mut format = DT_SINGLELINE | DT_NOCLIP;
    let mut n = 0i32;
    if is_text {
        n = if wdata == 0 { ptr::wcslen(data) as i32 } else { wdata as u32 as i32 };
        if ty == DST_TEXT {
            format |= DT_NOPREFIX;
        }
        if flags & DSS_HIDEPREFIX != 0 {
            format |= DT_HIDEPREFIX;
        }
        if flags & DSS_PREFIXONLY != 0 {
            format |= DT_PREFIXONLY;
        }
        if cx == 0 || cy == 0 {
            let mut r = Rect::default();
            DrawTextW(
                nt_types::narrow(hdc),
                nt_types::narrow(data),
                n,
                nt_types::narrow(ptr::addr_of(&mut r)),
                (format & !DT_PREFIXONLY) | DT_CALCRECT,
            );
            if cx == 0 {
                cx = r.right - r.left;
            }
            if cy == 0 {
                cy = r.bottom - r.top;
            }
        }
        if flags & DSS_RIGHT != 0 {
            format |= DT_RIGHT;
        }
    }
    if proc_ != 0 && (ty == DST_COMPLEX || is_text) {
        let r =
            at_origin(hdc, x, y, || ptr::call5(proc_, hdc, data, wdata, i64::from(cx) as u64, i64::from(cy) as u64));
        return u32::from(r as u32 != 0);
    }
    match ty {
        DST_ICON => {
            crate::cursor::DrawIconEx(nt_types::narrow(hdc), x, y, nt_types::narrow(data), cx, cy, 0, 0, DI_NORMAL)
        }
        DST_BITMAP => bitmap(hdc, data, x, y, cx, cy),
        _ => {
            let mode = text_state(hdc, 2, 1);
            let ok = match effect {
                DSS_DISABLED => {
                    let old = text_state(hdc, 0, GetSysColor(COLOR_3DHILIGHT));
                    let a = text_at(hdc, data, n, x + 1, y + 1, cx, cy, format);
                    text_state(hdc, 0, GetSysColor(COLOR_3DSHADOW));
                    let b = text_at(hdc, data, n, x, y, cx, cy, format);
                    text_state(hdc, 0, old);
                    a && b
                }
                DSS_MONO => {
                    // A BS_SOLID (0) brush's colour.
                    let Some(lb) = object::<LogBrush>(brush).filter(|b| b.style == 0) else {
                        text_state(hdc, 2, mode);
                        return fail(ERROR_INVALID_PARAMETER);
                    };
                    let old = text_state(hdc, 0, lb.color);
                    let a = text_at(hdc, data, n, x, y, cx, cy, format);
                    text_state(hdc, 0, old);
                    a
                }
                _ => text_at(hdc, data, n, x, y, cx, cy, format),
            };
            text_state(hdc, 2, mode);
            u32::from(ok)
        }
    }
}

/// A bitmap copied at `x`, `y` (`cx` or `cy` 0: the bitmap's width or
/// height), through a memory DC compatible with `hdc`.
fn bitmap(hdc: u64, hbm: u64, x: i32, y: i32, cx: i32, cy: i32) -> u32 {
    let Some((bw, bh)) = bitmap_size(hbm) else { return fail(ERROR_INVALID_PARAMETER) };
    let size = (if cx != 0 { cx } else { bw }, if cy != 0 { cy } else { bh });
    u32::from(draw_bitmap(hdc, hbm, (x, y), size, size))
}

/// The width and height of the bitmap `hbm`.
pub(crate) fn bitmap_size(hbm: u64) -> Option<(i32, i32)> {
    object::<Bitmap>(hbm).map(|b| (b.width, b.height.abs()))
}

/// The `from` pixels of the bitmap `hbm` as `to` pixels at `at` on `hdc`,
/// through a memory DC.
pub(crate) fn draw_bitmap(hdc: u64, hbm: u64, at: (i32, i32), to: (i32, i32), from: (i32, i32)) -> bool {
    let mem = call_e(op::GDI_CREATE_DC, &[hdc]).0;
    if mem == 0 {
        return false;
    }
    let mut free = op::FreeBits::default();
    let old = call_e(op::GDI_SELECT, &[mem, hbm, ptr::addr_of(&mut free)]).0;
    let s = |v: i32| i64::from(v) as u64;
    let [x, y, w, h, sw, sh] = [at.0, at.1, to.0, to.1, from.0, from.1].map(s);
    let stretch = u64::from(to != from);
    let ok = old != 0 && call_e(op::GDI_BLT, &[hdc, x, y, w, h, mem, 0, 0, sw, sh, SRCCOPY, stretch]).0 != 0;
    if old != 0 {
        call_e(op::GDI_SELECT, &[mem, old, ptr::addr_of(&mut free)]);
    }
    call_e(op::GDI_DELETE_DC, &[mem, ptr::addr_of(&mut free)]);
    ok
}
