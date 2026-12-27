//! A DC's state, mapping and clipping, regions, pens and brushes, lines
//! and shapes, pixels, colour tables, alpha blending, palettes and the
//! display DC (D438): the host does the work behind bridge operation
//! GDI_DC. Structures a function only reads (RECT, LOGBRUSH) are read here,
//! so a bad pointer faults in the caller as on Windows.

use crate::imports::HeapBlock;
use crate::ptr::GuestPtr;
use crate::{call, ptr, s};
use nt_types::abi::{BitmapCoreHeader, BitmapInfoHeader, LogBrush, LogPen, Rect};
use nt_types::window::{self as op, gdi_dc as d};
use nt_types::{Ptr, SPtr};

pub(crate) const CLR_INVALID: u32 = 0xFFFF_FFFF;
pub(crate) const GDI_ERROR: u32 = 0xFFFF_FFFF;

pub(crate) fn dc(selector: u64, args: &[u64]) -> u64 {
    let mut a = [0u64; 12];
    a[0] = selector;
    a[1..=args.len()].copy_from_slice(args);
    call(op::GDI_DC, &a[..=args.len()])
}

/// `f`, whose error under WoW64 a program does not see: on native run
/// 51923981536 (D1404) a 32-bit program finds its last error as it was where a
/// 64-bit one finds the error of the function's kernel part. `keep` is an
/// error that both see, ERROR_INVALID_HANDLE of a call without a DC.
pub(crate) fn quiet<T>(keep: u32, f: impl FnOnce() -> T) -> T {
    if cfg!(target_pointer_width = "64") {
        return f();
    }
    let saved = ptr::last_error();
    let v = f();
    if ptr::last_error() != keep {
        ptr::set_last_error(saved);
    }
    v
}

/// [`quiet`]'s `keep` for the functions of a DC, and for the others.
pub(crate) const NO_DC: u32 = 6;
pub(crate) const NOTHING: u32 = 0;

/// A selector whose value carries [`d::OK`]: `None` on failure.
pub(crate) fn dc_ok(selector: u64, args: &[u64]) -> Option<u32> {
    let v = dc(selector, args);
    (v & d::OK != 0).then_some(v as u32)
}

pub(crate) fn state(hdc: u64, which: u64, set: Option<u32>) -> Option<u32> {
    dc_ok(d::STATE, &[hdc, which, u64::from(set.is_some()), u64::from(set.unwrap_or(0))])
}

fn point(hdc: u64, which: u64, x: i32, y: i32, out: u64) -> u32 {
    dc(d::POINT, &[hdc, which, s(x), s(y), out]) as u32
}

pub(crate) fn rect(at: u64) -> [i32; 4] {
    let r = GuestPtr::<Rect>::new(at).read();
    [r.left, r.top, r.right, r.bottom]
}

// ------------------------------------------------------------ state

#[unsafe(no_mangle)]
pub extern "system" fn SaveDC(hdc: SPtr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    dc(d::SAVE, &[hdc]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn RestoreDC(hdc: SPtr, level: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let mut free = op::FreeBits::default();
    let v = dc(d::RESTORE, &[hdc, s(level), ptr::addr_of(&mut free)]);
    crate::free_bits(&free);
    v as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetROP2(hdc: SPtr, mode: i32) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 0, Some(mode as u32)).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetROP2(hdc: SPtr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 0, None).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetStretchBltMode(hdc: SPtr, mode: i32) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 1, Some(mode as u32)).unwrap_or(0) as i32
}

/// Not imported by the targets: added so Polygon's WINDING mode can be
/// asked for (D438).
#[unsafe(no_mangle)]
pub extern "system" fn SetPolyFillMode(hdc: SPtr, mode: i32) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 2, Some(mode as u32)).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetGraphicsMode(hdc: SPtr, mode: i32) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 3, Some(mode as u32)).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetLayout(hdc: SPtr, layout: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 4, Some(layout)).unwrap_or(GDI_ERROR)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDCBrushColor(hdc: SPtr, color: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 5, Some(color)).unwrap_or(CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMapMode(hdc: SPtr, mode: i32) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    state(hdc, 7, Some(mode as u32)).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBrushOrgEx(hdc: SPtr, x: i32, y: i32, old: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let old = nt_types::wide(old);
    point(hdc, 3, x, y, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetViewportOrgEx(hdc: SPtr, x: i32, y: i32, old: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let old = nt_types::wide(old);
    point(hdc, 0, x, y, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowOrgEx(hdc: SPtr, x: i32, y: i32, old: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let old = nt_types::wide(old);
    point(hdc, 1, x, y, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn OffsetWindowOrgEx(hdc: SPtr, x: i32, y: i32, old: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let old = nt_types::wide(old);
    point(hdc, 2, x, y, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn OffsetViewportOrgEx(hdc: SPtr, x: i32, y: i32, old: Ptr) -> u32 {
    point(nt_types::wide_s(hdc), 5, x, y, nt_types::wide(old))
}

/// The viewport's or the window's extent (D1200): `how` 0 reads it, 1 sets
/// it to `x`, `y`, 2 scales it by `x` / `dx`, `y` / `dy`.
#[allow(clippy::too_many_arguments)]
fn extent(hdc: SPtr, window: bool, how: u64, x: i32, y: i32, dx: i32, dy: i32, out: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    dc(d::EXTENT, &[hdc, u64::from(window), how, s(x), s(y), s(dx), s(dy), nt_types::wide(out)]) as u32
}

/// `BOOL SetWindowExtEx(HDC, int x, int y, LPSIZE)`: ignored, and TRUE,
/// outside MM_ISOTROPIC and MM_ANISOTROPIC.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowExtEx(hdc: SPtr, x: i32, y: i32, old: Ptr) -> u32 {
    extent(hdc, true, 1, x, y, 0, 0, old)
}

/// `BOOL SetViewportExtEx(HDC, int x, int y, LPSIZE)`: as SetWindowExtEx.
#[unsafe(no_mangle)]
pub extern "system" fn SetViewportExtEx(hdc: SPtr, x: i32, y: i32, old: Ptr) -> u32 {
    extent(hdc, false, 1, x, y, 0, 0, old)
}

/// `BOOL ScaleWindowExtEx(HDC, int xn, int xd, int yn, int yd, LPSIZE)`.
#[unsafe(no_mangle)]
pub extern "system" fn ScaleWindowExtEx(hdc: SPtr, xn: i32, xd: i32, yn: i32, yd: i32, old: Ptr) -> u32 {
    extent(hdc, true, 2, xn, yn, xd, yd, old)
}

/// `BOOL ScaleViewportExtEx(HDC, int xn, int dx, int yn, int yd, LPSIZE)`.
#[unsafe(no_mangle)]
pub extern "system" fn ScaleViewportExtEx(hdc: SPtr, xn: i32, xd: i32, yn: i32, yd: i32, old: Ptr) -> u32 {
    extent(hdc, false, 2, xn, yn, xd, yd, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowExtEx(hdc: SPtr, out: Ptr) -> u32 {
    if out == 0 {
        return 0;
    }
    extent(hdc, true, 0, 0, 0, 0, 0, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetViewportExtEx(hdc: SPtr, out: Ptr) -> u32 {
    if out == 0 {
        return 0;
    }
    extent(hdc, false, 0, 0, 0, 0, 0, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMapMode(hdc: SPtr) -> i32 {
    state(nt_types::wide_s(hdc), 7, None).unwrap_or(0) as i32
}

/// `HGDIOBJ GetCurrentObject(HDC, UINT type)`: the selected pen, brush,
/// palette, font or bitmap; NULL for another type, OBJ_COLORSPACE (no DC
/// has one here) included.
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentObject(hdc: SPtr, kind: u32) -> u64 {
    dc(d::CURRENT_OBJECT, &[nt_types::wide_s(hdc), u64::from(kind)])
}

/// `DWORD GetObjectType(HGDIOBJ)`: `OBJ_*`, 0 for no object.
#[unsafe(no_mangle)]
pub extern "system" fn GetObjectType(h: SPtr) -> u32 {
    dc(d::OBJECT_TYPE, &[nt_types::wide_s(h)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn MoveToEx(hdc: SPtr, x: i32, y: i32, old: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let old = nt_types::wide(old);
    point(hdc, 4, x, y, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn DPtoLP(hdc: SPtr, points: Ptr, count: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let points = nt_types::wide(points);
    if count < 0 {
        return 0;
    }
    dc(d::DP_TO_LP, &[hdc, points, count as u64]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWorldTransform(hdc: SPtr, xform: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let xform = nt_types::wide(xform);
    if xform == 0 {
        return 0;
    }
    dc(d::WORLD, &[hdc, xform]) as u32
}

// ------------------------------------------------------------ regions and clipping

#[unsafe(no_mangle)]
pub extern "system" fn CombineRgn(dst: SPtr, a: SPtr, b: SPtr, mode: i32) -> i32 {
    let dst = nt_types::wide_s(dst);
    let a = nt_types::wide_s(a);
    let b = nt_types::wide_s(b);
    quiet(NOTHING, || dc(d::COMBINE, &[dst, a, b, s(mode)])) as i32
}

/// `BOOL PtInRegion(HRGN hrgn, int x, int y)` (D905): whether the region
/// holds the pixel at `x`, `y`, asked as the region's intersection with
/// that pixel's one-pixel rectangle (a region's right and bottom edges are
/// outside it, as CombineRgn has them). A handle that is no region is
/// FALSE with CombineRgn's ERROR_INVALID_HANDLE (native run 51923981536).
#[unsafe(no_mangle)]
pub extern "system" fn PtInRegion(hrgn: SPtr, x: i32, y: i32) -> u32 {
    let hrgn = nt_types::wide_s(hrgn);
    let (Some(r), Some(b)) = (x.checked_add(1), y.checked_add(1)) else { return 0 };
    let pixel = crate::CreateRectRgn(x, y, r, b);
    let inside = pixel != 0
        && matches!(
            CombineRgn(nt_types::narrow(pixel), nt_types::narrow(hrgn), nt_types::narrow(pixel), RGN_AND),
            SIMPLEREGION | COMPLEXREGION
        );
    if pixel != 0 {
        crate::DeleteObject(nt_types::narrow(pixel));
    }
    u32::from(inside)
}

/// CombineRgn's RGN_AND and its answers SIMPLEREGION and COMPLEXREGION.
const RGN_AND: i32 = 1;
const SIMPLEREGION: i32 = 2;
const COMPLEXREGION: i32 = 3;

#[unsafe(no_mangle)]
pub extern "system" fn CreateRectRgnIndirect(r: Ptr) -> u64 {
    let r = nt_types::wide(r);
    let [l, t, rr, b] = rect(r);
    crate::CreateRectRgn(l, t, rr, b)
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateRoundRectRgn(l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> u64 {
    dc(d::ROUND_RGN, &[s(l), s(t), s(r), s(b), s(w), s(h)])
}

#[unsafe(no_mangle)]
pub extern "system" fn SelectClipRgn(hdc: SPtr, hrgn: SPtr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let hrgn = nt_types::wide_s(hrgn);
    ExtSelectClipRgn(nt_types::narrow(hdc), nt_types::narrow(hrgn), 5)
}

#[unsafe(no_mangle)]
pub extern "system" fn ExtSelectClipRgn(hdc: SPtr, hrgn: SPtr, mode: i32) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let hrgn = nt_types::wide_s(hrgn);
    quiet(NO_DC, || dc(d::SELECT_CLIP, &[hdc, hrgn, s(mode)])) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn IntersectClipRect(hdc: SPtr, l: i32, t: i32, r: i32, b: i32) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    dc(d::CLIP_RECT, &[hdc, s(l), s(t), s(r), s(b), 0]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn ExcludeClipRect(hdc: SPtr, l: i32, t: i32, r: i32, b: i32) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    dc(d::CLIP_RECT, &[hdc, s(l), s(t), s(r), s(b), 1]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClipBox(hdc: SPtr, out: Ptr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let out = nt_types::wide(out);
    dc(d::CLIP_BOX, &[hdc, out]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClipRgn(hdc: SPtr, hrgn: SPtr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let hrgn = nt_types::wide_s(hrgn);
    dc_ok(d::GET_CLIP, &[hdc, hrgn]).map_or(-1, |v| v as i32)
}

#[unsafe(no_mangle)]
pub extern "system" fn RectVisible(hdc: SPtr, r: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let r = nt_types::wide(r);
    let [l, t, rr, b] = rect(r);
    dc(d::RECT_VISIBLE, &[hdc, s(l), s(t), s(rr), s(b)]) as u32
}

/// `BOOL PtVisible(HDC, int x, int y)`: whether the point is in the clipping
/// region; -1 without a DC.
#[unsafe(no_mangle)]
pub extern "system" fn PtVisible(hdc: SPtr, x: i32, y: i32) -> i32 {
    dc_ok(d::PT_VISIBLE, &[nt_types::wide_s(hdc), s(x), s(y)]).map_or(-1, |v| v as i32)
}

// ------------------------------------------------------------ pens and brushes

#[unsafe(no_mangle)]
pub extern "system" fn CreatePen(style: i32, width: i32, color: u32) -> u64 {
    dc(d::PEN, &[u64::from(style as u32), s(width), u64::from(color)])
}

/// `HPEN CreatePenIndirect(const LOGPEN *)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreatePenIndirect(pen: Ptr) -> u64 {
    let l = GuestPtr::<LogPen>::new(nt_types::wide(pen)).read();
    CreatePen(l.style as i32, l.width.x, l.color)
}

#[unsafe(no_mangle)]
pub extern "system" fn ExtCreatePen(style: u32, width: u32, brush: Ptr, count: u32, styles: Ptr) -> u64 {
    let brush = nt_types::wide(brush);
    let styles = nt_types::wide(styles);
    let lb = GuestPtr::<LogBrush>::new(brush).read();
    let args = [
        u64::from(style),
        u64::from(width),
        u64::from(lb.style),
        u64::from(lb.color),
        nt_types::wide(lb.hatch),
        u64::from(count),
        styles,
    ];
    dc(d::EXT_PEN, &args)
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateHatchBrush(style: i32, color: u32) -> u64 {
    dc(d::HATCH, &[s(style), u64::from(color)])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreatePatternBrush(bitmap: SPtr) -> u64 {
    let bitmap = nt_types::wide_s(bitmap);
    dc(d::PATTERN, &[bitmap])
}

/// `HBRUSH CreateBrushIndirect(const LOGBRUSH *plbrush)`: a solid, hatched,
/// pattern, DIB pattern or null brush (D1310); another style is NULL. The low
/// word of a DIB pattern's colour is its DIB_*_COLORS (Learn).
/// BS_DIBPATTERN8X8 is BS_DIBPATTERN (Learn), and native run 51923981536 makes
/// one of a pointer to a DIB that is no HGLOBAL too.
#[unsafe(no_mangle)]
pub extern "system" fn CreateBrushIndirect(brush: Ptr) -> u64 {
    const BS_SOLID: u32 = 0;
    const BS_NULL: u32 = 1;
    const BS_HATCHED: u32 = 2;
    const BS_PATTERN: u32 = 3;
    const BS_DIBPATTERN: u32 = 5;
    const BS_DIBPATTERNPT: u32 = 6;
    const BS_DIBPATTERN8X8: u32 = 8;
    const NULL_BRUSH: i32 = 5;
    let lb = GuestPtr::<LogBrush>::new(nt_types::wide(brush)).read();
    match lb.style {
        BS_SOLID => crate::CreateSolidBrush(lb.color),
        BS_NULL => crate::GetStockObject(NULL_BRUSH),
        BS_HATCHED => CreateHatchBrush(lb.hatch as i32, lb.color),
        BS_PATTERN => CreatePatternBrush(lb.hatch as SPtr),
        BS_DIBPATTERN => crate::ext::CreateDIBPatternBrush(lb.hatch as SPtr, lb.color & 0xFFFF),
        BS_DIBPATTERN8X8 => {
            let saved = ptr::last_error();
            match crate::ext::CreateDIBPatternBrush(lb.hatch as SPtr, lb.color & 0xFFFF) {
                0 => {
                    ptr::set_last_error(saved);
                    crate::ext::CreateDIBPatternBrushPt(lb.hatch, lb.color & 0xFFFF)
                }
                brush => brush,
            }
        }
        BS_DIBPATTERNPT => crate::ext::CreateDIBPatternBrushPt(lb.hatch, lb.color & 0xFFFF),
        _ => 0,
    }
}

// ------------------------------------------------------------ lines and shapes

#[unsafe(no_mangle)]
pub extern "system" fn LineTo(hdc: SPtr, x: i32, y: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    dc(d::LINE_TO, &[hdc, s(x), s(y)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn Polyline(hdc: SPtr, points: Ptr, count: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let points = nt_types::wide(points);
    if count < 2 {
        return 0;
    }
    dc(d::POLY, &[hdc, points, count as u64, 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn Polygon(hdc: SPtr, points: Ptr, count: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let points = nt_types::wide(points);
    if count < 2 {
        return 0;
    }
    dc(d::POLY, &[hdc, points, count as u64, 1]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn Rectangle(hdc: SPtr, l: i32, t: i32, r: i32, b: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    dc(d::SHAPE, &[hdc, 0, s(l), s(t), s(r), s(b), 0, 0]) as u32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RoundRect(hdc: SPtr, l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    dc(d::SHAPE, &[hdc, 1, s(l), s(t), s(r), s(b), s(w), s(h)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn Ellipse(hdc: SPtr, l: i32, t: i32, r: i32, b: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    dc(d::SHAPE, &[hdc, 2, s(l), s(t), s(r), s(b), 0, 0]) as u32
}

/// The arc of an ellipse, closed as `close` says (D1139).
#[allow(clippy::too_many_arguments)]
fn arc(hdc: SPtr, close: u64, l: i32, t: i32, r: i32, b: i32, x1: i32, y1: i32, x2: i32, y2: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    dc(d::ARC, &[hdc, close, s(l), s(t), s(r), s(b), s(x1), s(y1), s(x2), s(y2)]) as u32
}

/// `BOOL Arc(HDC, x1, y1, x2, y2, x3, y3, x4, y4)`: the ellipse in the
/// rectangle from the ray through (x3, y3) counterclockwise to the one
/// through (x4, y4).
#[unsafe(no_mangle)]
pub extern "system" fn Arc(hdc: SPtr, l: i32, t: i32, r: i32, b: i32, x3: i32, y3: i32, x4: i32, y4: i32) -> u32 {
    arc(hdc, 0, l, t, r, b, x3, y3, x4, y4)
}

/// `BOOL Chord(...)`: Arc closed by a line and filled.
#[unsafe(no_mangle)]
pub extern "system" fn Chord(hdc: SPtr, l: i32, t: i32, r: i32, b: i32, x3: i32, y3: i32, x4: i32, y4: i32) -> u32 {
    arc(hdc, 1, l, t, r, b, x3, y3, x4, y4)
}

/// `BOOL Pie(...)`: Arc closed through the centre and filled.
#[unsafe(no_mangle)]
pub extern "system" fn Pie(hdc: SPtr, l: i32, t: i32, r: i32, b: i32, x3: i32, y3: i32, x4: i32, y4: i32) -> u32 {
    arc(hdc, 2, l, t, r, b, x3, y3, x4, y4)
}

/// `BOOL LineDDA(x1, y1, x2, y2, LINEDDAPROC, LPARAM)`: each point of the
/// line, its last one left out, to the procedure: the pixels LineTo draws.
#[unsafe(no_mangle)]
pub extern "system" fn LineDDA(x1: i32, y1: i32, x2: i32, y2: i32, proc: Ptr, data: SPtr) -> u32 {
    let (proc, data) = (nt_types::wide(proc), nt_types::wide_s(data));
    let (dx, dy) = (i64::from(x2) - i64::from(x1), i64::from(y2) - i64::from(y1));
    let n = dx.abs().max(dy.abs());
    // `k` steps along an axis `v` long, to the nearest, a half going down.
    let at = |k: i64, v: i64| (2 * k * v + n - 1).div_euclid(2 * n);
    for k in 0..n {
        let (x, y) = (i64::from(x1) + at(k, dx), i64::from(y1) + at(k, dy));
        ptr::call3(proc, s(x as i32), s(y as i32), data);
    }
    1
}

// ------------------------------------------------------------ regions and fills

fn paint_region(hdc: SPtr, how: u64, hrgn: SPtr, brush: SPtr, w: i32, h: i32) -> u32 {
    let (hdc, hrgn, brush) = (nt_types::wide_s(hdc), nt_types::wide_s(hrgn), nt_types::wide_s(brush));
    dc(d::RGN_PAINT, &[hdc, how, hrgn, brush, s(w), s(h)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn FillRgn(hdc: SPtr, hrgn: SPtr, brush: SPtr) -> u32 {
    paint_region(hdc, 0, hrgn, brush, 0, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn FrameRgn(hdc: SPtr, hrgn: SPtr, brush: SPtr, w: i32, h: i32) -> u32 {
    paint_region(hdc, 1, hrgn, brush, w, h)
}

#[unsafe(no_mangle)]
pub extern "system" fn PaintRgn(hdc: SPtr, hrgn: SPtr) -> u32 {
    paint_region(hdc, 2, hrgn, nt_types::narrow(0), 0, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn InvertRgn(hdc: SPtr, hrgn: SPtr) -> u32 {
    paint_region(hdc, 3, hrgn, nt_types::narrow(0), 0, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn ExtFloodFill(hdc: SPtr, x: i32, y: i32, color: u32, kind: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    dc(d::FLOOD, &[hdc, s(x), s(y), u64::from(color), u64::from(kind)]) as u32
}

/// `BOOL FloodFill(HDC, x, y, COLORREF)`: ExtFloodFill's FLOODFILLBORDER.
#[unsafe(no_mangle)]
pub extern "system" fn FloodFill(hdc: SPtr, x: i32, y: i32, color: u32) -> u32 {
    ExtFloodFill(hdc, x, y, color, 0)
}

/// `int GetRgnBox(HRGN, LPRECT)`: the region's bounds; its type, or 0, which
/// sets no error.
#[unsafe(no_mangle)]
pub extern "system" fn GetRgnBox(hrgn: SPtr, out: Ptr) -> i32 {
    dc(d::RGN_BOX, &[nt_types::wide_s(hrgn), nt_types::wide(out)]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn MaskBlt(
    dst: SPtr,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    src: SPtr,
    sx: i32,
    sy: i32,
    mask: SPtr,
    mx: i32,
    my: i32,
    rop: u32,
) -> u32 {
    let (dst, src, mask) = (nt_types::wide_s(dst), nt_types::wide_s(src), nt_types::wide_s(mask));
    let size = u64::from(w as u32) | u64::from(h as u32) << 32;
    dc(d::MASK_BLT, &[dst, size, s(x), s(y), src, s(sx), s(sy), mask, s(mx), s(my), u64::from(rop)]) as u32
}

// ------------------------------------------------------------ what a DC answers

fn get_point(hdc: SPtr, which: u64, out: Ptr) -> u32 {
    dc(d::GET_POINT, &[nt_types::wide_s(hdc), which, nt_types::wide(out)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetViewportOrgEx(hdc: SPtr, out: Ptr) -> u32 {
    get_point(hdc, 0, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowOrgEx(hdc: SPtr, out: Ptr) -> u32 {
    get_point(hdc, 1, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBrushOrgEx(hdc: SPtr, out: Ptr) -> u32 {
    get_point(hdc, 3, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentPositionEx(hdc: SPtr, out: Ptr) -> u32 {
    get_point(hdc, 4, out)
}

/// `BOOL GetDCOrgEx(HDC, LPPOINT)`: the DC's origin on the screen.
#[unsafe(no_mangle)]
pub extern "system" fn GetDCOrgEx(hdc: SPtr, out: Ptr) -> u32 {
    get_point(hdc, 5, out)
}

/// `BOOL GdiFlush(void)`: every call here draws before it returns, so
/// there is no batch to flush.
#[unsafe(no_mangle)]
pub extern "system" fn GdiFlush() -> u32 {
    1
}

/// `BOOL UnrealizeObject(HGDIOBJ)`: a brush's origin is the DC's alone
/// (Learn: nothing happens to a brush), and a palette is never mapped into
/// a system palette (D438), so there is nothing to undo.
#[unsafe(no_mangle)]
pub extern "system" fn UnrealizeObject(h: SPtr) -> u32 {
    u32::from(nt_types::wide_s(h) != 0)
}

// ------------------------------------------------------------ pixels and DIBs

#[unsafe(no_mangle)]
pub extern "system" fn GetPixel(hdc: SPtr, x: i32, y: i32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    dc_ok(d::PIXEL, &[hdc, s(x), s(y), 0, 0]).unwrap_or(CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetPixel(hdc: SPtr, x: i32, y: i32, color: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    dc_ok(d::PIXEL, &[hdc, s(x), s(y), 1, u64::from(color)]).unwrap_or(u32::MAX)
}

/// `LONG GetBitmapBits(HBITMAP, LONG cb, LPVOID)`: up to `cb` bytes of the
/// bitmap's rows, top to bottom, each a multiple of two bytes; without a
/// buffer their size.
#[unsafe(no_mangle)]
pub extern "system" fn GetBitmapBits(bitmap: SPtr, cb: i32, bits: Ptr) -> i32 {
    let (bitmap, bits) = (nt_types::wide_s(bitmap), nt_types::wide(bits));
    if bits != 0 && cb <= 0 {
        return 0;
    }
    dc(d::BITMAP_BITS, &[bitmap, u64::from(cb as u32), bits]) as i32
}

/// `HBITMAP CreateDIBitmap(HDC, const BITMAPINFOHEADER *, DWORD flInit,
/// const VOID *bits, const BITMAPINFO *, UINT usage)`: a bitmap compatible
/// with the DC (monochrome without one) of the header's size; CBM_INIT
/// sets its pixels from the DIB.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDIBitmap(hdc: SPtr, header: Ptr, init: u32, bits: Ptr, info: Ptr, usage: u32) -> u64 {
    const CBM_INIT: u32 = 4;
    let at = nt_types::wide(header);
    if at == 0 {
        return 0;
    }
    let (w, h) = if GuestPtr::<u32>::new(at).read() == size_of::<BitmapCoreHeader>() as u32 {
        let c = GuestPtr::<BitmapCoreHeader>::new(at).read();
        (i32::from(c.width), i32::from(c.height))
    } else {
        let b = GuestPtr::<BitmapInfoHeader>::new(at).read();
        (b.width, b.height.saturating_abs())
    };
    let bitmap = if nt_types::wide_s(hdc) == 0 {
        crate::CreateBitmap(w, h, 1, 1, nt_types::narrow(0))
    } else {
        crate::CreateCompatibleBitmap(hdc, w, h)
    };
    if bitmap != 0 && init & CBM_INIT != 0 && nt_types::wide(bits) != 0 && nt_types::wide(info) != 0 {
        SetDIBits(hdc, nt_types::narrow(bitmap), 0, h as u32, bits, info, usage);
    }
    bitmap
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDIBits(
    hdc: SPtr,
    bitmap: SPtr,
    start: u32,
    lines: u32,
    bits: Ptr,
    info: Ptr,
    usage: u32,
) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let bitmap = nt_types::wide_s(bitmap);
    let bits = nt_types::wide(bits);
    let info = nt_types::wide(info);
    crate::touch(info);
    dc(d::SET_DIBITS, &[hdc, bitmap, u64::from(start), u64::from(lines), bits, info, u64::from(usage)]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDIBColorTable(hdc: SPtr, start: u32, count: u32, quads: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let quads = nt_types::wide(quads);
    dc(d::COLOR_TABLE, &[hdc, u64::from(start), u64::from(count), quads, 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDIBColorTable(hdc: SPtr, start: u32, count: u32, quads: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let quads = nt_types::wide(quads);
    dc(d::COLOR_TABLE, &[hdc, u64::from(start), u64::from(count), quads, 1]) as u32
}

/// `BOOL GdiAlphaBlend(HDC, int, int, int, int, HDC, int, int, int, int,
/// BLENDFUNCTION)`: the BLENDFUNCTION's four bytes come by value.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GdiAlphaBlend(
    dst: SPtr,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    src: SPtr,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    blend: u32,
) -> u32 {
    let dst = nt_types::wide_s(dst);
    let src = nt_types::wide_s(src);
    dc(d::ALPHA, &[dst, s(x), s(y), s(w), s(h), src, s(sx), s(sy), s(sw), s(sh), u64::from(blend)]) as u32
}

/// `BOOL GdiTransparentBlt(HDC, int, int, int, int, HDC, int, int, int,
/// int, UINT crTransparent)` (D737): msimg32's `TransparentBlt`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GdiTransparentBlt(
    dst: SPtr,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    src: SPtr,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    transparent: u32,
) -> u32 {
    let dst = nt_types::wide_s(dst);
    let src = nt_types::wide_s(src);
    dc(d::TRANSPARENT, &[dst, s(x), s(y), s(w), s(h), src, s(sx), s(sy), s(sw), s(sh), u64::from(transparent)]) as u32
}

/// `BOOL GdiGradientFill(HDC, PTRIVERTEX, ULONG nVertex, PVOID pMesh, ULONG
/// nMesh, ULONG ulMode)` (D737): msimg32's `GradientFill`.
#[unsafe(no_mangle)]
pub extern "system" fn GdiGradientFill(hdc: SPtr, vertices: Ptr, nv: u32, mesh: Ptr, nm: u32, mode: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let vertices = nt_types::wide(vertices);
    let mesh = nt_types::wide(mesh);
    dc(d::GRADIENT, &[hdc, vertices, u64::from(nv), mesh, u64::from(nm), u64::from(mode)]) as u32
}

// ------------------------------------------------------------ palettes

#[unsafe(no_mangle)]
pub extern "system" fn CreatePalette(logpalette: Ptr) -> u64 {
    let logpalette = nt_types::wide(logpalette);
    if logpalette == 0 {
        return 0;
    }
    dc(d::PALETTE, &[logpalette])
}

/// `UINT GetPaletteEntries(HPALETTE, UINT start, UINT count,
/// LPPALETTEENTRY)`: the entries copied; without a buffer the palette's
/// size.
#[unsafe(no_mangle)]
pub extern "system" fn GetPaletteEntries(hpal: SPtr, start: u32, count: u32, out: Ptr) -> u32 {
    let (hpal, out) = (nt_types::wide_s(hpal), nt_types::wide(out));
    dc(d::PALETTE_ENTRIES, &[hpal, u64::from(start), u64::from(count), out]) as u32
}

/// `UINT GetSystemPaletteEntries(HDC, UINT, UINT, LPPALETTEENTRY)`: 0, as
/// Learn has it for a device without a palette, which every display here
/// is (D438).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemPaletteEntries(_hdc: SPtr, _start: u32, _count: u32, _out: Ptr) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateHalftonePalette(_hdc: SPtr) -> u64 {
    dc(d::HALFTONE, &[])
}

#[unsafe(no_mangle)]
pub extern "system" fn SelectPalette(hdc: SPtr, hpal: SPtr, _background: u32) -> u64 {
    let hdc = nt_types::wide_s(hdc);
    let hpal = nt_types::wide_s(hpal);
    dc(d::SELECT_PALETTE, &[hdc, hpal])
}

#[unsafe(no_mangle)]
pub extern "system" fn RealizePalette(hdc: SPtr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    dc_ok(d::REALIZE, &[hdc]).unwrap_or(GDI_ERROR)
}

// ------------------------------------------------------------ the display DC

#[unsafe(no_mangle)]
pub extern "system" fn CreateDCW(driver: Ptr, device: Ptr, _output: Ptr, _mode: Ptr) -> u64 {
    let driver = nt_types::wide(driver);
    let device = nt_types::wide(device);
    let _output = nt_types::wide(_output);
    let _mode = nt_types::wide(_mode);
    dc(d::DISPLAY_DC, &[driver, device])
}

/// `HDC CreateDCA(LPCSTR driver, LPCSTR device, LPCSTR, const DEVMODEA *)`:
/// CreateDCW's, the names in the ANSI code page (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn CreateDCA(driver: Ptr, device: Ptr, _output: Ptr, _mode: Ptr) -> u64 {
    let wide = |name: Ptr| match nt_types::wide(name) {
        0 => Some(None),
        at => crate::text::widen(at, ptr::strlen(at) as i32 + 1).map(|(b, _)| Some(b)),
    };
    let (Some(driver), Some(device)) = (wide(driver), wide(device)) else {
        ptr::set_last_error(8);
        return 0;
    };
    let at = |b: &Option<HeapBlock>| b.as_ref().map_or(0, HeapBlock::addr);
    dc(d::DISPLAY_DC, &[at(&driver), at(&device)])
}

/// `int ExtEscape(HDC, int escape, int, LPCSTR, int, LPSTR)`: 0, Learn's
/// answer for an escape the driver does not implement, which is every one
/// here, QUERYESCSUPPORT's question about any included; SP_ERROR without a
/// DC (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn ExtEscape(hdc: SPtr, _escape: i32, _cin: i32, _in: Ptr, _cout: i32, _out: Ptr) -> i32 {
    const SP_ERROR: i32 = -1;
    if state(nt_types::wide_s(hdc), 0, None).is_some() { 0 } else { SP_ERROR }
}

/// `int Escape(HDC, int escape, int, LPCSTR, LPVOID)`: as ExtEscape.
#[unsafe(no_mangle)]
pub extern "system" fn Escape(hdc: SPtr, escape: i32, cin: i32, input: Ptr, output: Ptr) -> i32 {
    ExtEscape(hdc, escape, cin, input, 0, output)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDeviceGammaRamp(hdc: SPtr, ramp: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let ramp = nt_types::wide(ramp);
    dc(d::GAMMA, &[hdc, ramp, 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDeviceGammaRamp(hdc: SPtr, ramp: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let ramp = nt_types::wide(ramp);
    dc(d::GAMMA, &[hdc, ramp, 1]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetICMProfileW(hdc: SPtr, size: Ptr, name: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let size = nt_types::wide(size);
    let name = nt_types::wide(name);
    dc(d::ICM, &[hdc, size, name]) as u32
}
