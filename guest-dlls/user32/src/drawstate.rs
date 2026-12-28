//! DrawState (D905, D1314): text, an icon, a bitmap or a program's drawing
//! at a point as it is, disabled (embossed), dithered, or in one brush. The
//! last three work on the image as a one-bit mask (`mask.rs`).

use crate::old::call_e;
use crate::old::draw::{DrawTextW, GetSysColorBrush};
use crate::old::mask::Canvas;
use crate::old::ptr;
use guest_common::field;
use nt_types::Ptr;
use nt_types::SPtr;
use nt_types::abi::{Bitmap, IconInfo, Point, Rect};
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
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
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

/// GetObjectW's answer for `object` as a `T` (a BITMAP), if
/// it is one.
pub(crate) fn object<T: Default>(object: u64) -> Option<T> {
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

/// An icon's own size, from its colour or mask bitmap.
pub(crate) fn icon_size(icon: u64) -> Option<(i32, i32)> {
    let mut i = IconInfo::default();
    if crate::old::cursor::GetIconInfo(nt_types::narrow(icon), nt_types::narrow(ptr::addr_of(&mut i))) == 0 {
        return None;
    }
    let i = ptr::GuestPtr::of(&mut i);
    let color = nt_types::wide_s(field!(i, IconInfo.color).read());
    let mask = nt_types::wide_s(field!(i, IconInfo.mask).read());
    // A black and white icon's one bitmap holds both of its masks.
    let size = if color != 0 { bitmap_size(color) } else { bitmap_size(mask).map(|(w, h)| (w, h / 2)) };
    for b in [color, mask] {
        if b != 0 {
            crate::old::mask::delete(b);
        }
    }
    size
}

/// What DrawState draws.
struct Image {
    ty: u32,
    /// The program's procedure, or 0.
    f: u64,
    data: u64,
    wdata: u64,
    /// A string in UTF-16, its units, and DrawText's format for it.
    units: u64,
    n: i32,
    format: u32,
    size: (i32, i32),
}

impl Image {
    fn draw(&self, hdc: u64, x: i32, y: i32) -> bool {
        let (cx, cy) = self.size;
        if self.f != 0 && matches!(self.ty, DST_COMPLEX | DST_TEXT | DST_PREFIXTEXT) {
            let (w, h) = (i64::from(cx) as u64, i64::from(cy) as u64);
            return at_origin(hdc, x, y, || ptr::call5(self.f, hdc, self.data, self.wdata, w, h)) as u32 != 0;
        }
        match self.ty {
            DST_ICON => {
                crate::old::cursor::DrawIconEx(
                    nt_types::narrow(hdc),
                    x,
                    y,
                    nt_types::narrow(self.data),
                    cx,
                    cy,
                    0,
                    0,
                    DI_NORMAL,
                ) != 0
            }
            DST_BITMAP => bitmap(hdc, self.data, x, y, cx, cy) != 0,
            _ => {
                let mode = text_state(hdc, 2, 1);
                let ok = text_at(hdc, self.units, self.n, x, y, cx, cy, self.format);
                text_state(hdc, 2, mode);
                ok
            }
        }
    }

    /// The image in one bit, what is not white being black.
    fn mask(&self, hdc: u64) -> Option<Canvas> {
        let whole = matches!(self.ty, DST_ICON | DST_BITMAP);
        let c = Canvas::new(hdc, self.size, !whole)?;
        if !self.draw(c.hdc, 0, 0) {
            return None;
        }
        if whole { c.into_mono() } else { Some(c) }
    }
}

/// DrawState's work. Learn: `cx` and `cy` 0 take the image's size (text's
/// from its extent in the DC's font, a bitmap's from the bitmap, an icon's
/// own); text's length `wdata` 0 means NUL-terminated; a procedure draws
/// DST_COMPLEX, and DST_TEXT or DST_PREFIXTEXT when one is given; for every
/// state but the normal one the image is first made monochrome.
///
/// The disabled state draws the image in the 3D highlight colour one pixel
/// right and down, then in the 3D shadow colour over it (inferred from
/// Windows' embossed look); DSS_UNION draws every second pixel in the DC's
/// text colour (inferred: the colour a monochrome bitmap's black takes); a
/// DST_COMPLEX without a procedure or a size, an unknown type, more than one
/// state, or DSS_MONO without a brush, is ERROR_INVALID_PARAMETER
/// (inferred).
#[allow(clippy::too_many_arguments)]
fn draw_state(
    hdc: u64,
    brush: u64,
    f: u64,
    data: u64,
    wdata: u64,
    at: (i32, i32),
    size: (i32, i32),
    flags: u32,
    ansi: bool,
) -> u32 {
    let ty = flags & 0xF;
    let effect = flags & (DSS_UNION | DSS_DISABLED | DSS_MONO);
    let is_text = matches!(ty, DST_TEXT | DST_PREFIXTEXT);
    if ty > DST_BITMAP
        || (ty == DST_COMPLEX && (f == 0 || size.0 == 0 || size.1 == 0))
        || effect.count_ones() > 1
        || (effect == DSS_MONO && brush == 0)
    {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut image = Image { ty, f, data, wdata, units: 0, n: 0, format: DT_SINGLELINE | DT_NOCLIP, size };
    let mut text = None;
    let measured = size.0 == 0 || size.1 == 0;
    if is_text && (f == 0 || measured) {
        if data == 0 {
            return fail(ERROR_INVALID_PARAMETER);
        }
        // A length of zero is the string's own.
        image.n = match wdata as u32 as i32 {
            0 if ansi => ptr::strlen(data) as i32,
            0 => ptr::wcslen(data) as i32,
            n => n.max(0),
        };
        image.units = data;
        if ansi {
            let Some((b, n)) = crate::old::tabbed::counted_a_to_w(data, image.n) else {
                return fail(ERROR_NOT_ENOUGH_MEMORY);
            };
            (image.units, image.n) = (b.addr(), n);
            text = Some(b);
        }
        if ty == DST_TEXT {
            image.format |= DT_NOPREFIX;
        }
        if flags & DSS_HIDEPREFIX != 0 {
            image.format |= DT_HIDEPREFIX;
        }
        if flags & DSS_PREFIXONLY != 0 {
            image.format |= DT_PREFIXONLY;
        }
        if flags & DSS_RIGHT != 0 {
            image.format |= DT_RIGHT;
        }
    }
    if measured {
        let own = match ty {
            DST_ICON => icon_size(data),
            DST_BITMAP => bitmap_size(data),
            _ => {
                let mut r = Rect::default();
                DrawTextW(
                    nt_types::narrow(hdc),
                    nt_types::narrow(image.units),
                    image.n,
                    nt_types::narrow(ptr::addr_of(&mut r)),
                    (image.format & !(DT_PREFIXONLY | DT_RIGHT)) | DT_CALCRECT,
                );
                let r = ptr::GuestPtr::of(&mut r).read();
                Some((r.right - r.left, r.bottom - r.top))
            }
        };
        let Some((w, h)) = own else { return fail(ERROR_INVALID_PARAMETER) };
        image.size = (if size.0 == 0 { w } else { size.0 }, if size.1 == 0 { h } else { size.1 });
    }
    if is_text && f == 0 && image.n == 0 {
        return 1;
    }
    let r = u32::from(match effect {
        0 => image.draw(hdc, at.0, at.1),
        _ => with_effect(&image, hdc, brush, at, effect),
    });
    drop(text);
    r
}

/// The image's mask in the colours of `effect`.
fn with_effect(image: &Image, hdc: u64, brush: u64, (x, y): (i32, i32), effect: u32) -> bool {
    let Some(m) = image.mask(hdc) else { return false };
    match effect {
        DSS_DISABLED => {
            m.stamp(hdc, x.saturating_add(1), y.saturating_add(1), GetSysColorBrush(COLOR_3DHILIGHT))
                && m.stamp(hdc, x, y, GetSysColorBrush(COLOR_3DSHADOW))
        }
        DSS_MONO => m.stamp(hdc, x, y, brush),
        _ => {
            let color = call_e(op::GDI_TEXT, &[t::STATE, hdc, 0, 0, 0]).0;
            let brush = call_e(op::GDI_BRUSH, &[color]).0;
            if brush == 0 {
                return false;
            }
            let ok = m.dither() && m.stamp(hdc, x, y, brush);
            crate::old::mask::delete(brush);
            ok
        }
    }
}

/// `BOOL DrawStateW(HDC hdc, HBRUSH hbrFore, DRAWSTATEPROC qfnCallBack,
/// LPARAM lData, WPARAM wData, int x, int y, int cx, int cy, UINT uFlags)`
/// (D905, D1314).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn DrawStateW(
    hdc: SPtr,
    brush: SPtr,
    f: Ptr,
    data: SPtr,
    wdata: Ptr,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    flags: u32,
) -> u32 {
    let (hdc, brush, f) = (nt_types::wide_s(hdc), nt_types::wide_s(brush), nt_types::wide(f));
    draw_state(hdc, brush, f, nt_types::wide_s(data), nt_types::wide(wdata), (x, y), (cx, cy), flags, false)
}

/// DrawStateA: a string without a procedure is in the ANSI code page, its
/// length in bytes.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn DrawStateA(
    hdc: SPtr,
    brush: SPtr,
    f: Ptr,
    data: SPtr,
    wdata: Ptr,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    flags: u32,
) -> u32 {
    let (hdc, brush, f) = (nt_types::wide_s(hdc), nt_types::wide_s(brush), nt_types::wide(f));
    draw_state(hdc, brush, f, nt_types::wide_s(data), nt_types::wide(wdata), (x, y), (cx, cy), flags, true)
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
