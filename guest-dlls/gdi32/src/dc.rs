//! A DC's state, mapping and clipping, regions, pens and brushes, lines
//! and shapes, pixels, colour tables, alpha blending, palettes and the
//! display DC (D438): the host does the work behind bridge operation
//! GDI_DC. Structures a function only reads (RECT, LOGBRUSH) are read here,
//! so a bad pointer faults in the caller as on Windows.

use nt_types::SPtr;
use nt_types::abi::{BitmapCoreHeader, BitmapInfoHeader, LogBrush, LogPen, Point, Rect, Size};
use nt_types::window::{self as op, gdi_dc as d};

use crate::bridge::{Win32, dc, host_dc, last, set_last};
use crate::handle::*;
use crate::ptr::{FnPtr, GuestPtr, called, keeping};
use crate::section::{BitmapInfo, free_bits};
use crate::text::AnsiName;
use crate::types::*;

pub(crate) const CLR_INVALID: u32 = 0xFFFF_FFFF;
pub(crate) const GDI_ERROR: u32 = 0xFFFF_FFFF;

/// One of the DC's values ([`d::STATE`]), set to `set`: the one before, which
/// is the one now without `set`. `None` without a DC.
pub(crate) fn state(hdc: HDc, which: u64, set: Option<u32>) -> Option<u32> {
    dc(d::STATE, (hdc, which, set.is_some(), set.unwrap_or(0))).told_marked()
}

fn point(hdc: HDc, which: u64, x: i32, y: i32, out: GuestPtr<Point>) -> u32 {
    dc(d::POINT, (hdc, which, x, y, out)).told()
}

pub(crate) fn rect(at: GuestPtr<Rect>) -> [i32; 4] {
    let r = at.read();
    [r.left, r.top, r.right, r.bottom]
}

// ------------------------------------------------------------ state

#[unsafe(no_mangle)]
pub extern "system" fn SaveDC(hdc: HDc) -> i32 {
    dc(d::SAVE, (hdc,)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn RestoreDC(hdc: HDc, level: i32) -> u32 {
    let mut free = op::FreeBits::default();
    let done = dc(d::RESTORE, (hdc, level, GuestPtr::of(&mut free))).told();
    free_bits(&free);
    done
}

#[unsafe(no_mangle)]
pub extern "system" fn SetROP2(hdc: HDc, mode: i32) -> i32 {
    state(hdc, 0, Some(mode as u32)).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetROP2(hdc: HDc) -> i32 {
    state(hdc, 0, None).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetStretchBltMode(hdc: HDc, mode: i32) -> i32 {
    state(hdc, 1, Some(mode as u32)).unwrap_or(0) as i32
}

/// Not imported by the targets: added so Polygon's WINDING mode can be
/// asked for (D438).
#[unsafe(no_mangle)]
pub extern "system" fn SetPolyFillMode(hdc: HDc, mode: i32) -> i32 {
    state(hdc, 2, Some(mode as u32)).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetGraphicsMode(hdc: HDc, mode: i32) -> i32 {
    state(hdc, 3, Some(mode as u32)).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetLayout(hdc: HDc, layout: u32) -> u32 {
    state(hdc, 4, Some(layout)).unwrap_or(GDI_ERROR)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDCBrushColor(hdc: HDc, color: u32) -> u32 {
    state(hdc, 5, Some(color)).unwrap_or(CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMapMode(hdc: HDc, mode: i32) -> i32 {
    state(hdc, 7, Some(mode as u32)).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBrushOrgEx(hdc: HDc, x: i32, y: i32, old: GuestPtr<Point>) -> u32 {
    point(hdc, 3, x, y, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetViewportOrgEx(hdc: HDc, x: i32, y: i32, old: GuestPtr<Point>) -> u32 {
    point(hdc, 0, x, y, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowOrgEx(hdc: HDc, x: i32, y: i32, old: GuestPtr<Point>) -> u32 {
    point(hdc, 1, x, y, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn OffsetWindowOrgEx(hdc: HDc, x: i32, y: i32, old: GuestPtr<Point>) -> u32 {
    point(hdc, 2, x, y, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn OffsetViewportOrgEx(hdc: HDc, x: i32, y: i32, old: GuestPtr<Point>) -> u32 {
    point(hdc, 5, x, y, old)
}

/// The viewport's or the window's extent (D1200): `how` 0 reads it, 1 sets
/// it to `x`, `y`, 2 scales it by `x` / `dx`, `y` / `dy`.
#[allow(clippy::too_many_arguments)]
fn extent(hdc: HDc, window: bool, how: u64, x: i32, y: i32, dx: i32, dy: i32, out: GuestPtr<Size>) -> u32 {
    dc(d::EXTENT, (hdc, window, how, x, y, dx, dy, out)).told()
}

/// `BOOL SetWindowExtEx(HDC, int x, int y, LPSIZE)`: ignored, and TRUE,
/// outside MM_ISOTROPIC and MM_ANISOTROPIC.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowExtEx(hdc: HDc, x: i32, y: i32, old: GuestPtr<Size>) -> u32 {
    extent(hdc, true, 1, x, y, 0, 0, old)
}

/// `BOOL SetViewportExtEx(HDC, int x, int y, LPSIZE)`: as SetWindowExtEx.
#[unsafe(no_mangle)]
pub extern "system" fn SetViewportExtEx(hdc: HDc, x: i32, y: i32, old: GuestPtr<Size>) -> u32 {
    extent(hdc, false, 1, x, y, 0, 0, old)
}

/// `BOOL ScaleWindowExtEx(HDC, int xn, int xd, int yn, int yd, LPSIZE)`.
#[unsafe(no_mangle)]
pub extern "system" fn ScaleWindowExtEx(hdc: HDc, xn: i32, xd: i32, yn: i32, yd: i32, old: GuestPtr<Size>) -> u32 {
    extent(hdc, true, 2, xn, yn, xd, yd, old)
}

/// `BOOL ScaleViewportExtEx(HDC, int xn, int dx, int yn, int yd, LPSIZE)`.
#[unsafe(no_mangle)]
pub extern "system" fn ScaleViewportExtEx(hdc: HDc, xn: i32, xd: i32, yn: i32, yd: i32, old: GuestPtr<Size>) -> u32 {
    extent(hdc, false, 2, xn, yn, xd, yd, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowExtEx(hdc: HDc, out: GuestPtr<Size>) -> u32 {
    if out.is_null() {
        return 0;
    }
    extent(hdc, true, 0, 0, 0, 0, 0, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetViewportExtEx(hdc: HDc, out: GuestPtr<Size>) -> u32 {
    if out.is_null() {
        return 0;
    }
    extent(hdc, false, 0, 0, 0, 0, 0, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMapMode(hdc: HDc) -> i32 {
    state(hdc, 7, None).unwrap_or(0) as i32
}

/// `HGDIOBJ GetCurrentObject(HDC, UINT type)`: the selected pen, brush,
/// palette, font or bitmap; NULL for another type, OBJ_COLORSPACE (no DC
/// has one here) included.
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentObject(hdc: HDc, kind: u32) -> HGdiObj {
    dc(d::CURRENT_OBJECT, (hdc, kind)).told()
}

/// `DWORD GetObjectType(HGDIOBJ)`: `OBJ_*`, 0 for no object.
#[unsafe(no_mangle)]
pub extern "system" fn GetObjectType(h: HGdiObj) -> u32 {
    dc(d::OBJECT_TYPE, (h,)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn MoveToEx(hdc: HDc, x: i32, y: i32, old: GuestPtr<Point>) -> u32 {
    point(hdc, 4, x, y, old)
}

#[unsafe(no_mangle)]
pub extern "system" fn DPtoLP(hdc: HDc, points: GuestPtr<Point>, count: i32) -> u32 {
    if count < 0 {
        return 0;
    }
    dc(d::DP_TO_LP, (hdc, points, count)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWorldTransform(hdc: HDc, xform: GuestPtr<XForm>) -> u32 {
    if xform.is_null() {
        return 0;
    }
    dc(d::WORLD, (hdc, xform)).told()
}

// ------------------------------------------------------------ regions and clipping

#[unsafe(no_mangle)]
pub extern "system" fn CombineRgn(dst: HRgn, a: HRgn, b: HRgn, mode: i32) -> i32 {
    dc(d::COMBINE, (dst, a, b, mode)).quiet(Win32::SUCCESS).told()
}

/// `BOOL PtInRegion(HRGN hrgn, int x, int y)` (D905): whether the region
/// holds the pixel at `x`, `y`, asked as the region's intersection with
/// that pixel's one-pixel rectangle (a region's right and bottom edges are
/// outside it, as CombineRgn has them). A handle that is no region is
/// FALSE with CombineRgn's ERROR_INVALID_HANDLE (native run 51923981536).
#[unsafe(no_mangle)]
pub extern "system" fn PtInRegion(hrgn: HRgn, x: i32, y: i32) -> u32 {
    let (Some(r), Some(b)) = (x.checked_add(1), y.checked_add(1)) else { return 0 };
    let Some(pixel) = Owned::new(crate::CreateRectRgn(x, y, r, b)) else { return 0 };
    let common = CombineRgn(pixel.get(), hrgn, pixel.get(), RGN_AND);
    u32::from(matches!(common, SIMPLEREGION | COMPLEXREGION))
}

/// CombineRgn's RGN_AND and its answers SIMPLEREGION and COMPLEXREGION.
const RGN_AND: i32 = 1;
const SIMPLEREGION: i32 = 2;
const COMPLEXREGION: i32 = 3;

#[unsafe(no_mangle)]
pub extern "system" fn CreateRectRgnIndirect(r: GuestPtr<Rect>) -> HRgn {
    let [l, t, rr, b] = rect(r);
    crate::CreateRectRgn(l, t, rr, b)
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateRoundRectRgn(l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> HRgn {
    dc(d::ROUND_RGN, (l, t, r, b, w, h)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn SelectClipRgn(hdc: HDc, hrgn: HRgn) -> i32 {
    const RGN_COPY: i32 = 5;
    ExtSelectClipRgn(hdc, hrgn, RGN_COPY)
}

#[unsafe(no_mangle)]
pub extern "system" fn ExtSelectClipRgn(hdc: HDc, hrgn: HRgn, mode: i32) -> i32 {
    dc(d::SELECT_CLIP, (hdc, hrgn, mode)).quiet(Win32::INVALID_HANDLE).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn IntersectClipRect(hdc: HDc, l: i32, t: i32, r: i32, b: i32) -> i32 {
    dc(d::CLIP_RECT, (hdc, l, t, r, b, false)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn ExcludeClipRect(hdc: HDc, l: i32, t: i32, r: i32, b: i32) -> i32 {
    dc(d::CLIP_RECT, (hdc, l, t, r, b, true)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClipBox(hdc: HDc, out: GuestPtr<Rect>) -> i32 {
    dc(d::CLIP_BOX, (hdc, out)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClipRgn(hdc: HDc, hrgn: HRgn) -> i32 {
    dc(d::GET_CLIP, (hdc, hrgn)).told_marked().map_or(-1, |v| v as i32)
}

#[unsafe(no_mangle)]
pub extern "system" fn RectVisible(hdc: HDc, r: GuestPtr<Rect>) -> u32 {
    let [l, t, rr, b] = rect(r);
    dc(d::RECT_VISIBLE, (hdc, l, t, rr, b)).told()
}

/// `BOOL PtVisible(HDC, int x, int y)`: whether the point is in the clipping
/// region; -1 without a DC.
#[unsafe(no_mangle)]
pub extern "system" fn PtVisible(hdc: HDc, x: i32, y: i32) -> i32 {
    dc(d::PT_VISIBLE, (hdc, x, y)).told_marked().map_or(-1, |v| v as i32)
}

// ------------------------------------------------------------ pens and brushes

#[unsafe(no_mangle)]
pub extern "system" fn CreatePen(style: i32, width: i32, color: u32) -> HPen {
    dc(d::PEN, (style as u32, width, color)).told()
}

/// `HPEN CreatePenIndirect(const LOGPEN *)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreatePenIndirect(pen: GuestPtr<LogPen>) -> HPen {
    let l = pen.read();
    CreatePen(l.style as i32, l.width.x, l.color)
}

#[unsafe(no_mangle)]
pub extern "system" fn ExtCreatePen(
    style: u32,
    width: u32,
    brush: GuestPtr<LogBrush>,
    count: u32,
    styles: GuestPtr<u32>,
) -> HPen {
    let lb = brush.read();
    dc(d::EXT_PEN, (style, width, lb.style, lb.color, nt_types::wide(lb.hatch), count, styles)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateHatchBrush(style: i32, color: u32) -> HBrush {
    dc(d::HATCH, (style, color)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreatePatternBrush(bitmap: HBitmap) -> HBrush {
    dc(d::PATTERN, (bitmap,)).told()
}

/// `HBRUSH CreateBrushIndirect(const LOGBRUSH *plbrush)`: a solid, hatched,
/// pattern, DIB pattern or null brush (D1310); another style is NULL. The low
/// word of a DIB pattern's colour is its DIB_*_COLORS (Learn).
/// BS_DIBPATTERN8X8 is BS_DIBPATTERN (Learn), and native run 51923981536 makes
/// one of a pointer to a DIB that is no HGLOBAL too.
#[unsafe(no_mangle)]
pub extern "system" fn CreateBrushIndirect(brush: GuestPtr<LogBrush>) -> HBrush {
    use crate::ext::{CreateDIBPatternBrush, CreateDIBPatternBrushPt};
    const BS_SOLID: u32 = 0;
    const BS_NULL: u32 = 1;
    const BS_HATCHED: u32 = 2;
    const BS_PATTERN: u32 = 3;
    const BS_DIBPATTERN: u32 = 5;
    const BS_DIBPATTERNPT: u32 = 6;
    const BS_DIBPATTERN8X8: u32 = 8;
    const NULL_BRUSH: i32 = 5;
    let lb = brush.read();
    // What `lbHatch` is, the style says: a number, a handle or a pointer.
    let (usage, memory, packed) =
        (lb.color & 0xFFFF, Handle::from_wide(nt_types::wide(lb.hatch)), GuestPtr::new(nt_types::wide(lb.hatch)));
    match lb.style {
        BS_SOLID => crate::CreateSolidBrush(lb.color),
        BS_NULL => crate::GetStockObject(NULL_BRUSH).into(),
        BS_HATCHED => CreateHatchBrush(lb.hatch as i32, lb.color),
        BS_PATTERN => CreatePatternBrush(HBitmap::new(lb.hatch)),
        BS_DIBPATTERN => CreateDIBPatternBrush(memory, usage),
        BS_DIBPATTERN8X8 => {
            let saved = last();
            let brush = CreateDIBPatternBrush(memory, usage);
            if !brush.is_null() {
                return brush;
            }
            set_last(saved);
            CreateDIBPatternBrushPt(packed, usage)
        }
        BS_DIBPATTERNPT => CreateDIBPatternBrushPt(packed, usage),
        _ => HBrush::NULL,
    }
}

// ------------------------------------------------------------ lines and shapes

#[unsafe(no_mangle)]
pub extern "system" fn LineTo(hdc: HDc, x: i32, y: i32) -> u32 {
    dc(d::LINE_TO, (hdc, x, y)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn Polyline(hdc: HDc, points: GuestPtr<Point>, count: i32) -> u32 {
    if count < 2 {
        return 0;
    }
    dc(d::POLY, (hdc, points, count, false)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn Polygon(hdc: HDc, points: GuestPtr<Point>, count: i32) -> u32 {
    if count < 2 {
        return 0;
    }
    dc(d::POLY, (hdc, points, count, true)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn Rectangle(hdc: HDc, l: i32, t: i32, r: i32, b: i32) -> u32 {
    dc(d::SHAPE, (hdc, 0u64, l, t, r, b, 0i32, 0i32)).told()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RoundRect(hdc: HDc, l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> u32 {
    dc(d::SHAPE, (hdc, 1u64, l, t, r, b, w, h)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn Ellipse(hdc: HDc, l: i32, t: i32, r: i32, b: i32) -> u32 {
    dc(d::SHAPE, (hdc, 2u64, l, t, r, b, 0i32, 0i32)).told()
}

/// The arc of an ellipse, closed as `close` says (D1139).
#[allow(clippy::too_many_arguments)]
fn arc(hdc: HDc, close: u64, l: i32, t: i32, r: i32, b: i32, x1: i32, y1: i32, x2: i32, y2: i32) -> u32 {
    dc(d::ARC, (hdc, close, l, t, r, b, x1, y1, x2, y2)).told()
}

/// `BOOL Arc(HDC, x1, y1, x2, y2, x3, y3, x4, y4)`: the ellipse in the
/// rectangle from the ray through (x3, y3) counterclockwise to the one
/// through (x4, y4).
#[unsafe(no_mangle)]
pub extern "system" fn Arc(hdc: HDc, l: i32, t: i32, r: i32, b: i32, x3: i32, y3: i32, x4: i32, y4: i32) -> u32 {
    arc(hdc, 0, l, t, r, b, x3, y3, x4, y4)
}

/// `BOOL Chord(...)`: Arc closed by a line and filled.
#[unsafe(no_mangle)]
pub extern "system" fn Chord(hdc: HDc, l: i32, t: i32, r: i32, b: i32, x3: i32, y3: i32, x4: i32, y4: i32) -> u32 {
    arc(hdc, 1, l, t, r, b, x3, y3, x4, y4)
}

/// `BOOL Pie(...)`: Arc closed through the centre and filled.
#[unsafe(no_mangle)]
pub extern "system" fn Pie(hdc: HDc, l: i32, t: i32, r: i32, b: i32, x3: i32, y3: i32, x4: i32, y4: i32) -> u32 {
    arc(hdc, 2, l, t, r, b, x3, y3, x4, y4)
}

/// `LINEDDAPROC`.
pub type LineProc = FnPtr<extern "system" fn(i32, i32, SPtr)>;

/// `BOOL LineDDA(x1, y1, x2, y2, LINEDDAPROC, LPARAM)`: each point of the
/// line, its last one left out, to the procedure: the pixels LineTo draws.
#[unsafe(no_mangle)]
pub extern "system" fn LineDDA(x1: i32, y1: i32, x2: i32, y2: i32, proc: LineProc, data: SPtr) -> u32 {
    let (dx, dy) = (i64::from(x2) - i64::from(x1), i64::from(y2) - i64::from(y1));
    let n = dx.abs().max(dy.abs());
    // `k` steps along an axis `v` long, to the nearest, a half going down.
    let at = |k: i64, v: i64| (2 * k * v + n - 1).div_euclid(2 * n);
    for k in 0..n {
        let (x, y) = (i64::from(x1) + at(k, dx), i64::from(y1) + at(k, dy));
        // A NULL procedure is called as well: the program's fault.
        called(proc).call((x as i32, y as i32, data));
    }
    1
}

// ------------------------------------------------------------ regions and fills

fn paint_region(hdc: HDc, how: u64, hrgn: HRgn, brush: HBrush, w: i32, h: i32) -> u32 {
    dc(d::RGN_PAINT, (hdc, how, hrgn, brush, w, h)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn FillRgn(hdc: HDc, hrgn: HRgn, brush: HBrush) -> u32 {
    paint_region(hdc, 0, hrgn, brush, 0, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn FrameRgn(hdc: HDc, hrgn: HRgn, brush: HBrush, w: i32, h: i32) -> u32 {
    paint_region(hdc, 1, hrgn, brush, w, h)
}

#[unsafe(no_mangle)]
pub extern "system" fn PaintRgn(hdc: HDc, hrgn: HRgn) -> u32 {
    paint_region(hdc, 2, hrgn, HBrush::NULL, 0, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn InvertRgn(hdc: HDc, hrgn: HRgn) -> u32 {
    paint_region(hdc, 3, hrgn, HBrush::NULL, 0, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn ExtFloodFill(hdc: HDc, x: i32, y: i32, color: u32, kind: u32) -> u32 {
    dc(d::FLOOD, (hdc, x, y, color, kind)).told()
}

/// `BOOL FloodFill(HDC, x, y, COLORREF)`: ExtFloodFill's FLOODFILLBORDER.
#[unsafe(no_mangle)]
pub extern "system" fn FloodFill(hdc: HDc, x: i32, y: i32, color: u32) -> u32 {
    ExtFloodFill(hdc, x, y, color, 0)
}

/// `int GetRgnBox(HRGN, LPRECT)`: the region's bounds; its type, or 0, which
/// sets no error.
#[unsafe(no_mangle)]
pub extern "system" fn GetRgnBox(hrgn: HRgn, out: GuestPtr<Rect>) -> i32 {
    dc(d::RGN_BOX, (hrgn, out)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn MaskBlt(
    dst: HDc,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    src: HDc,
    sx: i32,
    sy: i32,
    mask: HBitmap,
    mx: i32,
    my: i32,
    rop: u32,
) -> u32 {
    let size = u64::from(w as u32) | u64::from(h as u32) << 32;
    dc(d::MASK_BLT, (dst, size, x, y, src, sx, sy, mask, mx, my, rop)).told()
}

// ------------------------------------------------------------ what a DC answers

fn get_point(hdc: HDc, which: u64, out: GuestPtr<Point>) -> u32 {
    dc(d::GET_POINT, (hdc, which, out)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetViewportOrgEx(hdc: HDc, out: GuestPtr<Point>) -> u32 {
    get_point(hdc, 0, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowOrgEx(hdc: HDc, out: GuestPtr<Point>) -> u32 {
    get_point(hdc, 1, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBrushOrgEx(hdc: HDc, out: GuestPtr<Point>) -> u32 {
    get_point(hdc, 3, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentPositionEx(hdc: HDc, out: GuestPtr<Point>) -> u32 {
    get_point(hdc, 4, out)
}

/// `BOOL GetDCOrgEx(HDC, LPPOINT)`: the DC's origin on the screen.
#[unsafe(no_mangle)]
pub extern "system" fn GetDCOrgEx(hdc: HDc, out: GuestPtr<Point>) -> u32 {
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
pub extern "system" fn UnrealizeObject(h: HGdiObj) -> u32 {
    u32::from(!h.is_null())
}

// ------------------------------------------------------------ pixels and DIBs

#[unsafe(no_mangle)]
pub extern "system" fn GetPixel(hdc: HDc, x: i32, y: i32) -> u32 {
    dc(d::PIXEL, (hdc, x, y, false, 0u32)).told_marked().unwrap_or(CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetPixel(hdc: HDc, x: i32, y: i32, color: u32) -> u32 {
    dc(d::PIXEL, (hdc, x, y, true, color)).told_marked().unwrap_or(CLR_INVALID)
}

/// `LONG GetBitmapBits(HBITMAP, LONG cb, LPVOID)`: up to `cb` bytes of the
/// bitmap's rows, top to bottom, each a multiple of two bytes; without a
/// buffer their size.
#[unsafe(no_mangle)]
pub extern "system" fn GetBitmapBits(bitmap: HBitmap, cb: i32, bits: GuestPtr<u8>) -> i32 {
    if !bits.is_null() && cb <= 0 {
        return 0;
    }
    dc(d::BITMAP_BITS, (bitmap, cb as u32, bits)).told()
}

/// `HBITMAP CreateDIBitmap(HDC, const BITMAPINFOHEADER *, DWORD flInit,
/// const VOID *bits, const BITMAPINFO *, UINT usage)`: a bitmap compatible
/// with the DC (monochrome without one) of the header's size; CBM_INIT
/// sets its pixels from the DIB. A bad BITMAPINFO faults before there is a
/// bitmap.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDIBitmap(
    hdc: HDc,
    header: GuestPtr<BitmapInfo>,
    init: u32,
    bits: GuestPtr<u8>,
    info: GuestPtr<BitmapInfo>,
    usage: u32,
) -> HBitmap {
    const CBM_INIT: u32 = 4;
    if header.is_null() {
        return HBitmap::NULL;
    }
    let (w, h) = if header.cast::<u32>().read_once() == size_of::<BitmapCoreHeader>() as u32 {
        let c = header.cast::<BitmapCoreHeader>().read();
        (i32::from(c.width), i32::from(c.height))
    } else {
        let b: BitmapInfoHeader = header.read();
        (b.width, b.height.saturating_abs())
    };
    let init = init & CBM_INIT != 0 && !bits.is_null() && !info.is_null();
    if init {
        crate::touch(info);
    }
    let bitmap = if hdc.is_null() {
        crate::CreateBitmap(w, h, 1, 1, GuestPtr::null())
    } else {
        crate::CreateCompatibleBitmap(hdc, w, h)
    };
    if init && !bitmap.is_null() {
        // The answer is the bitmap's, whether the DIB is one or not.
        let _: i32 = dc(d::SET_DIBITS, (hdc, bitmap, 0u32, h as u32, bits, info, usage)).told();
    }
    bitmap
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDIBits(
    hdc: HDc,
    bitmap: HBitmap,
    start: u32,
    lines: u32,
    bits: GuestPtr<u8>,
    info: GuestPtr<BitmapInfo>,
    usage: u32,
) -> i32 {
    crate::touch(info);
    dc(d::SET_DIBITS, (hdc, bitmap, start, lines, bits, info, usage)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDIBColorTable(hdc: HDc, start: u32, count: u32, quads: GuestPtr<Color>) -> u32 {
    dc(d::COLOR_TABLE, (hdc, start, count, quads, false)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDIBColorTable(hdc: HDc, start: u32, count: u32, quads: GuestPtr<Color>) -> u32 {
    dc(d::COLOR_TABLE, (hdc, start, count, quads, true)).told()
}

/// `BOOL GdiAlphaBlend(HDC, int, int, int, int, HDC, int, int, int, int,
/// BLENDFUNCTION)`: the BLENDFUNCTION's four bytes come by value.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GdiAlphaBlend(
    dst: HDc,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    src: HDc,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    blend: u32,
) -> u32 {
    dc(d::ALPHA, (dst, x, y, w, h, src, sx, sy, sw, sh, blend)).told()
}

/// `BOOL GdiTransparentBlt(HDC, int, int, int, int, HDC, int, int, int,
/// int, UINT crTransparent)` (D737): msimg32's `TransparentBlt`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GdiTransparentBlt(
    dst: HDc,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    src: HDc,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    transparent: u32,
) -> u32 {
    dc(d::TRANSPARENT, (dst, x, y, w, h, src, sx, sy, sw, sh, transparent)).told()
}

/// `BOOL GdiGradientFill(HDC, PTRIVERTEX, ULONG nVertex, PVOID pMesh, ULONG
/// nMesh, ULONG ulMode)` (D737): msimg32's `GradientFill`. The mesh has two or
/// three vertices' numbers an entry, as the mode says.
#[unsafe(no_mangle)]
pub extern "system" fn GdiGradientFill(
    hdc: HDc,
    vertices: GuestPtr<TriVertex>,
    nv: u32,
    mesh: GuestPtr<u32>,
    nm: u32,
    mode: u32,
) -> u32 {
    dc(d::GRADIENT, (hdc, vertices, nv, mesh, nm, mode)).told()
}

// ------------------------------------------------------------ palettes

#[unsafe(no_mangle)]
pub extern "system" fn CreatePalette(palette: GuestPtr<LogPalette>) -> HPalette {
    if palette.is_null() {
        return HPalette::NULL;
    }
    dc(d::PALETTE, (palette,)).told()
}

/// `UINT GetPaletteEntries(HPALETTE, UINT start, UINT count,
/// LPPALETTEENTRY)`: the entries copied; without a buffer the palette's
/// size.
#[unsafe(no_mangle)]
pub extern "system" fn GetPaletteEntries(hpal: HPalette, start: u32, count: u32, out: GuestPtr<Color>) -> u32 {
    dc(d::PALETTE_ENTRIES, (hpal, start, count, out)).told()
}

/// `UINT GetSystemPaletteEntries(HDC, UINT, UINT, LPPALETTEENTRY)`: 0, as
/// Learn has it for a device without a palette, which every display here
/// is (D438).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemPaletteEntries(_hdc: HDc, _start: u32, _count: u32, _out: GuestPtr<Color>) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateHalftonePalette(_hdc: HDc) -> HPalette {
    dc(d::HALFTONE, ()).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn SelectPalette(hdc: HDc, hpal: HPalette, _background: u32) -> HPalette {
    dc(d::SELECT_PALETTE, (hdc, hpal)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn RealizePalette(hdc: HDc) -> u32 {
    dc(d::REALIZE, (hdc,)).told_marked().unwrap_or(GDI_ERROR)
}

// ------------------------------------------------------------ the display DC

#[unsafe(no_mangle)]
pub extern "system" fn CreateDCW(
    driver: GuestPtr<u16>,
    device: GuestPtr<u16>,
    _output: GuestPtr<u16>,
    _mode: GuestPtr<Unread>,
) -> HDc {
    host_dc(d::DISPLAY_DC, (driver, device)).told()
}

/// `HDC CreateDCA(LPCSTR driver, LPCSTR device, LPCSTR, const DEVMODEA *)`:
/// CreateDCW's, the names in the ANSI code page (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn CreateDCA(
    driver: GuestPtr<u8>,
    device: GuestPtr<u8>,
    _output: GuestPtr<u8>,
    _mode: GuestPtr<Unread>,
) -> HDc {
    display_a(driver, device, false)
}

/// The display's DC, or one for information only, with the names in the ANSI
/// code page.
pub(crate) fn display_a(driver: GuestPtr<u8>, device: GuestPtr<u8>, info: bool) -> HDc {
    let made = AnsiName::read(driver).and_then(|driver| {
        // A bad second name leaves nothing of the first behind.
        let (driver, device) = keeping(driver, |_| AnsiName::read(device));
        let device = device?;
        Ok(host_dc(d::DISPLAY_DC, (driver.at(), device.at(), info)).told())
    });
    made.unwrap_or_else(crate::bridge::fail)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDeviceGammaRamp(hdc: HDc, ramp: GuestPtr<GammaRamp>) -> u32 {
    dc(d::GAMMA, (hdc, ramp, false)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDeviceGammaRamp(hdc: HDc, ramp: GuestPtr<GammaRamp>) -> u32 {
    dc(d::GAMMA, (hdc, ramp, true)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetICMProfileW(hdc: HDc, size: GuestPtr<u32>, name: GuestPtr<u16>) -> u32 {
    dc(d::ICM, (hdc, size, name)).told()
}
