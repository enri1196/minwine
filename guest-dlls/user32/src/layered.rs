//! UpdateLayeredWindow and UpdateLayeredWindowIndirect (D1314): the source
//! DC's image goes into a 32-bit bitmap of the host's, which composes it
//! ([`sel::UPDATE`]) and shows it instead of what the window draws.
//!
//! Learn's rules, and where it says nothing (inferred): an unknown flag, a
//! blend function other than AC_SRC_OVER, ULW_ALPHA without one and a size
//! without a source are ERROR_INVALID_PARAMETER (native run r2 confirmed it for
//! the flag and answers otherwise for the last two, D1419); a source with no
//! flag is opaque; without a source the window keeps its picture, and takes a
//! new constant alpha. AC_SRC_ALPHA with a source that has no alpha channel is
//! taken, as Windows does (the same run), and shows the source as it is.

use crate::old::ptr::{self, GuestPtr};
use crate::old::{call_e, geometry, mask, query::fail};
use guest_common::field;
use guest_common::ptr::Pod;
use nt_types::abi::{Bitmap, Point, Rect, Size, UpdateLayeredWindowInfo};
use nt_types::window::{self as op, gdi_dc, shape as sel};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
/// ERROR_INCORRECT_SIZE (Learn's words for ULW_EX_NORESIZE name no error;
/// inferred).
const ERROR_INCORRECT_SIZE: u32 = 1462;

const ULW_COLORKEY: u32 = 1;
const ULW_ALPHA: u32 = 2;
const ULW_OPAQUE: u32 = 4;
const ULW_EX_NORESIZE: u32 = 8;

const AC_SRC_ALPHA: u8 = 1;
const SRCCOPY: u64 = 0x00CC_0020;
const OBJ_BITMAP: u64 = 7;
/// A picture's largest side, as a native window's.
const MAX_SIDE: i32 = 16384;

const SWP_NOSIZE: u32 = 0x1;
const SWP_NOMOVE: u32 = 0x2;
const SWP_NOZORDER: u32 = 0x4;
const SWP_NOACTIVATE: u32 = 0x10;

fn s(v: i32) -> u64 {
    i64::from(v) as u64
}

/// A 32-bit bitmap with `size` pixels of `src` from `at` on, or the error. All
/// of them are in `src`'s bitmap: a rectangle that leaves it is an error, as
/// Learn says of AlphaBlend's (inferred here).
struct Picture {
    dc: u64,
    bitmap: u64,
    old: u64,
}

impl Picture {
    fn of(src: u64, at: Point, size: (i32, i32)) -> Result<Picture, u32> {
        let (w, h) = (s(size.0), s(size.1));
        if at.x.checked_add(size.0).is_none() || at.y.checked_add(size.1).is_none() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let mut p = Picture { dc: call_e(op::GDI_CREATE_DC, &[0]).0, bitmap: 0, old: 0 };
        // An AlphaBlend onto nothing: only its rules for the source.
        let opaque = 255 << 16;
        let (_, e) = call_e(op::GDI_DC, &[gdi_dc::ALPHA, p.dc, 0, 0, 0, 0, src, s(at.x), s(at.y), w, h, opaque]);
        if e != 0 {
            return Err(e);
        }
        p.bitmap = call_e(op::GDI_CREATE_BITMAP, &[w, h, 1, 32, 0]).0;
        if p.dc == 0 || p.bitmap == 0 {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        p.old = mask::select(p.dc, p.bitmap);
        let (ok, e) = call_e(op::GDI_BLT, &[p.dc, 0, 0, w, h, src, s(at.x), s(at.y), w, h, SRCCOPY, 0]);
        if ok == 0 { Err(if e == 0 { ERROR_INVALID_PARAMETER } else { e }) } else { Ok(p) }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        if self.old != 0 {
            mask::select(self.dc, self.old);
        }
        if self.dc != 0 {
            let mut free = op::FreeBits::default();
            call_e(op::GDI_DELETE_DC, &[self.dc, ptr::addr_of(&mut free)]);
        }
        if self.bitmap != 0 {
            mask::delete(self.bitmap);
        }
    }
}

/// Has the bitmap in `dc` an alpha channel?
fn has_alpha(dc: u64) -> bool {
    let bitmap = call_e(op::GDI_DC, &[gdi_dc::CURRENT_OBJECT, dc, OBJ_BITMAP]).0;
    crate::old::drawstate::object::<Bitmap>(bitmap).is_some_and(|b| b.bits_pixel == 32)
}

/// `BLENDFUNCTION` (`wingdi.h`).
#[derive(Clone, Copy)]
struct Blend {
    op: u8,
    flags: u8,
    /// `SourceConstantAlpha`.
    alpha: u8,
    /// `AlphaFormat`.
    format: u8,
}

fn blend_at(at: Ptr) -> Option<Blend> {
    given::<[u8; 4]>(at).map(|[op, flags, alpha, format]| Blend { op, flags, alpha, format })
}

#[derive(Default)]
struct Update {
    dst: Option<Point>,
    size: Option<Size>,
    src: u64,
    at: Point,
    key: u32,
    blend: Option<Blend>,
    flags: u32,
    dirty: Option<Rect>,
}

fn given<T: Pod>(at: Ptr) -> Option<T> {
    let at = wide(at);
    (at != 0).then(|| GuestPtr::<T>::new(at).read())
}

fn update(hwnd: u64, u: &Update) -> Result<(), u32> {
    let known = ULW_COLORKEY | ULW_ALPHA | ULW_OPAQUE | ULW_EX_NORESIZE;
    let blend = u.blend.filter(|_| u.flags & ULW_ALPHA != 0);
    if u.flags & !known != 0
        || (u.flags & ULW_ALPHA != 0 && blend.is_none())
        || blend.is_some_and(|b| b.op != 0 || b.flags != 0 || b.format & !AC_SRC_ALPHA != 0)
        || (u.src == 0 && u.size.is_some())
        || u.size.is_some_and(|z| !(1..=MAX_SIDE).contains(&z.cx) || !(1..=MAX_SIDE).contains(&z.cy))
    {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let per_pixel = u.src != 0 && blend.is_some_and(|b| b.format & AC_SRC_ALPHA != 0) && has_alpha(u.src);
    let told = |v: (u64, u32)| if v.1 == 0 { Ok(()) } else { Err(v.1) };
    told(call_e(op::SHAPE, &[sel::UPDATE, hwnd, 0, 0, 0, sel::UPDATE_CHECK, 0, 0]))?;
    let mut r = Rect::default();
    geometry::GetWindowRect(narrow(hwnd), narrow(ptr::addr_of(&mut r)));
    let now = (r.right.saturating_sub(r.left), r.bottom.saturating_sub(r.top));
    let size = u.size.map_or(now, |z| (z.cx, z.cy));
    if u.flags & ULW_EX_NORESIZE != 0 && size != now {
        return Err(ERROR_INCORRECT_SIZE);
    }
    let picture = match u.src {
        0 => None,
        _ if size.0 <= 0 || size.1 <= 0 => None,
        dc => Some(Picture::of(dc, u.at, size)?),
    };
    let to = u.dst.unwrap_or(Point { x: r.left, y: r.top });
    if (to.x, to.y) != (r.left, r.top) || size != now {
        let keep =
            if (to.x, to.y) == (r.left, r.top) { SWP_NOMOVE } else { 0 } | if size == now { SWP_NOSIZE } else { 0 };
        if geometry::set_window_pos(hwnd, 0, to.x, to.y, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE | keep, 0) == 0 {
            return Err(ptr::last_error());
        }
    }
    let mut how = 0;
    if u.flags & ULW_COLORKEY != 0 {
        how |= sel::UPDATE_KEY;
    }
    if per_pixel {
        how |= sel::UPDATE_ALPHA;
    }
    if blend.is_some() || u.src != 0 {
        how |= sel::UPDATE_CONSTANT;
    }
    let pack = |a: i32, b: i32| u64::from(a as u32) | u64::from(b as u32) << 32;
    let (mut from, mut end) = (0, 0);
    if let Some(d) = u.dirty {
        how |= sel::UPDATE_PART;
        (from, end) = (pack(d.left, d.top), pack(d.right, d.bottom));
    }
    let bitmap = picture.as_ref().map_or(0, |p| p.bitmap);
    let alpha = blend.map_or(255, |b| u64::from(b.alpha));
    told(call_e(op::SHAPE, &[sel::UPDATE, hwnd, bitmap, u64::from(u.key), alpha, how, from, end]))
}

fn answer(r: Result<(), u32>) -> u32 {
    r.map_or_else(fail, |()| 1)
}

/// `BOOL UpdateLayeredWindow(HWND, HDC dst, POINT *at, SIZE *size, HDC src,
/// POINT *from, COLORREF key, BLENDFUNCTION *blend, DWORD flags)`. The screen
/// DC only matters for palettes, which no display here has.
#[unsafe(no_mangle)]
pub extern "system" fn UpdateLayeredWindow(
    hwnd: SPtr,
    _dst_dc: SPtr,
    dst: Ptr,
    size: Ptr,
    src_dc: SPtr,
    src: Ptr,
    key: u32,
    blend: Ptr,
    flags: u32,
) -> u32 {
    if flags & ULW_EX_NORESIZE != 0 {
        // The flag is UpdateLayeredWindowIndirect's (Learn).
        return fail(ERROR_INVALID_PARAMETER);
    }
    let at = given(src).unwrap_or_default();
    let (dst, size, blend) = (given(dst), given(size), blend_at(blend));
    answer(update(wide_s(hwnd), &Update { dst, size, src: wide_s(src_dc), at, key, blend, flags, dirty: None }))
}

/// `BOOL UpdateLayeredWindowIndirect(HWND, const UPDATELAYEREDWINDOWINFO *)`:
/// the same from a structure, with the part of the window that is new.
#[unsafe(no_mangle)]
pub extern "system" fn UpdateLayeredWindowIndirect(hwnd: SPtr, info: Ptr) -> u32 {
    let info = wide(info);
    if info == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let p = GuestPtr::<UpdateLayeredWindowInfo>::new(info);
    if field!(p, UpdateLayeredWindowInfo.cb_size).read() as usize != size_of::<UpdateLayeredWindowInfo>() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let u = Update {
        dst: given(field!(p, UpdateLayeredWindowInfo.dst).read()),
        size: given(field!(p, UpdateLayeredWindowInfo.size).read()),
        src: wide_s(field!(p, UpdateLayeredWindowInfo.src_dc).read()),
        at: given(field!(p, UpdateLayeredWindowInfo.src).read()).unwrap_or_default(),
        key: field!(p, UpdateLayeredWindowInfo.key).read(),
        blend: blend_at(field!(p, UpdateLayeredWindowInfo.blend).read()),
        flags: field!(p, UpdateLayeredWindowInfo.flags).read(),
        dirty: given(field!(p, UpdateLayeredWindowInfo.dirty).read()),
    };
    answer(update(wide_s(hwnd), &u))
}
