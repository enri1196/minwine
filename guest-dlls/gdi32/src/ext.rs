//! gdi32's further functions (P10, D1310): mapping, regions and clipping,
//! paths and curves, what a DC answers, palettes, bitmaps and pattern brushes. The
//! host does the work behind GDI_DC's selectors of `gdi_ext`.

use nt_types::abi::{Bitmap, LogBrush, LogPen, Point, RasterizerStatus, Rect, Size};
use nt_types::window::{gdi_dc as d, gdi_ext as x};
use nt_types::{Ptr, SPtr};

use crate::bridge::{Reply, Win32, dc, fail, host_dc, last, set_last};
use crate::dc::{CLR_INVALID, display_a, rect, state};
use crate::handle::*;
use crate::ptr::{self, FnPtr, GuestPtr, called, keeping, place};
use crate::section::BitmapInfo;
use crate::types::*;
use crate::{imports, module};

// ------------------------------------------------------------ mapping

/// `BOOL LPtoDP(HDC, LPPOINT, int)`: in place, as DPtoLP.
#[unsafe(no_mangle)]
pub extern "system" fn LPtoDP(hdc: HDc, points: GuestPtr<Point>, count: i32) -> u32 {
    if count < 0 {
        return 0;
    }
    dc(x::LP_TO_DP, (hdc, points, count)).unheard().told()
}

/// `BOOL ModifyWorldTransform(HDC, const XFORM *, DWORD mode)`.
#[unsafe(no_mangle)]
pub extern "system" fn ModifyWorldTransform(hdc: HDc, xform: GuestPtr<XForm>, mode: u32) -> u32 {
    dc(x::MODIFY_WORLD, (hdc, mode, xform)).told()
}

/// `BOOL GetTransform(HDC, DWORD, LPXFORM)`: not documented; what the
/// numbers mean is known from Wine only.
#[unsafe(no_mangle)]
pub extern "system" fn GetTransform(hdc: HDc, which: u32, xform: GuestPtr<XForm>) -> u32 {
    dc(x::GET_TRANSFORM, (hdc, which, xform)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWorldTransform(hdc: HDc, xform: GuestPtr<XForm>) -> u32 {
    GetTransform(hdc, x::WORLD_TO_PAGE as u32, xform)
}

/// `BOOL CombineTransform(LPXFORM out, const XFORM *a, const XFORM *b)`: `a`
/// then `b`; `out` may be one of them (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CombineTransform(out: GuestPtr<XForm>, a: GuestPtr<XForm>, b: GuestPtr<XForm>) -> u32 {
    if out.is_null() || a.is_null() || b.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    dc(x::COMBINE_XFORM, (out, a, b)).told()
}

// ------------------------------------------------------------ regions

/// `HRGN CreateEllipticRgn(int, int, int, int)`: CreateRoundRectRgn with
/// corners as large as the rectangle (that both give the same pixels is
/// inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CreateEllipticRgn(l: i32, t: i32, r: i32, b: i32) -> HRgn {
    let size = |a: i32, b: i32| b.saturating_sub(a).saturating_abs();
    dc(d::ROUND_RGN, (l, t, r, b, size(l, r), size(t, b))).quiet(Win32::SUCCESS).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateEllipticRgnIndirect(r: GuestPtr<Rect>) -> HRgn {
    let [l, t, rr, b] = rect(r);
    CreateEllipticRgn(l, t, rr, b)
}

/// `HRGN CreatePolyPolygonRgn(const POINT *, const INT *, int, int mode)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreatePolyPolygonRgn(points: GuestPtr<Point>, counts: GuestPtr<i32>, n: i32, mode: i32) -> HRgn {
    dc(x::POLY_RGN, (points, counts, n.max(0), mode)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreatePolygonRgn(points: GuestPtr<Point>, count: i32, mode: i32) -> HRgn {
    let mut count = count;
    CreatePolyPolygonRgn(points, GuestPtr::of(&mut count), 1, mode)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetRectRgn(hrgn: HRgn, l: i32, t: i32, r: i32, b: i32) -> u32 {
    dc(x::SET_RECT_RGN, (hrgn, l, t, r, b)).unheard().told()
}

/// `int OffsetRgn(HRGN, int, int)`: the region's type, 0 on failure.
#[unsafe(no_mangle)]
pub extern "system" fn OffsetRgn(hrgn: HRgn, dx: i32, dy: i32) -> i32 {
    dc(x::OFFSET_RGN, (hrgn, dx, dy)).unheard().told()
}

#[unsafe(no_mangle)]
pub extern "system" fn EqualRgn(a: HRgn, b: HRgn) -> u32 {
    dc(x::EQUAL_RGN, (a, b)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn RectInRegion(hrgn: HRgn, r: GuestPtr<Rect>) -> u32 {
    let [l, t, rr, b] = rect(r);
    dc(x::RECT_IN_RGN, (hrgn, l, t, rr, b)).unheard().told()
}

/// `DWORD GetRegionData(HRGN, DWORD nCount, LPRGNDATA)`: the size without a
/// buffer; with one that is large enough the bytes used (Learn), else 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetRegionData(hrgn: HRgn, count: u32, data: GuestPtr<RgnData>) -> u32 {
    dc(x::RGN_DATA, (hrgn, count, data)).quiet(Win32::SUCCESS).told()
}

/// `HRGN ExtCreateRegion(const XFORM *, DWORD nCount, const RGNDATA *)`. The
/// header is read in the caller: a bad pointer faults there (native run
/// 51923981536).
#[unsafe(no_mangle)]
pub extern "system" fn ExtCreateRegion(xform: GuestPtr<XForm>, count: u32, data: GuestPtr<RgnData>) -> HRgn {
    if !data.is_null() && count >= size_of::<RgnData>() as u32 {
        let _ = data.read_once();
    }
    dc(x::EXT_RGN, (xform, count, data)).told()
}

// ------------------------------------------------------------ clipping

#[unsafe(no_mangle)]
pub extern "system" fn OffsetClipRgn(hdc: HDc, dx: i32, dy: i32) -> i32 {
    dc(x::OFFSET_CLIP, (hdc, dx, dy)).told()
}

/// `int GetRandomRgn(HDC, HRGN, INT)`: 1, 0 when the DC has no such region,
/// -1 on failure.
#[unsafe(no_mangle)]
pub extern "system" fn GetRandomRgn(hdc: HDc, hrgn: HRgn, which: i32) -> i32 {
    dc(x::RANDOM_RGN, (hdc, hrgn, which)).quiet(Win32::SUCCESS).told_marked().map_or(-1, |v| v as i32)
}

/// `int GetMetaRgn(HDC, HRGN)`: 0 when there is no metaregion, too.
#[unsafe(no_mangle)]
pub extern "system" fn GetMetaRgn(hdc: HDc, hrgn: HRgn) -> i32 {
    const META: i32 = 2;
    dc(x::RANDOM_RGN, (hdc, hrgn, META)).told_marked().unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMetaRgn(hdc: HDc) -> i32 {
    dc(x::SET_META, (hdc,)).told()
}

// ------------------------------------------------------------ paths

fn path(hdc: HDc, op: u64) -> u32 {
    dc(x::PATH, (hdc, op)).quiet(Win32::INVALID_HANDLE).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn BeginPath(hdc: HDc) -> u32 {
    path(hdc, x::path::BEGIN)
}

#[unsafe(no_mangle)]
pub extern "system" fn EndPath(hdc: HDc) -> u32 {
    path(hdc, x::path::END)
}

#[unsafe(no_mangle)]
pub extern "system" fn AbortPath(hdc: HDc) -> u32 {
    path(hdc, x::path::ABORT)
}

#[unsafe(no_mangle)]
pub extern "system" fn CloseFigure(hdc: HDc) -> u32 {
    path(hdc, x::path::CLOSE_FIGURE)
}

#[unsafe(no_mangle)]
pub extern "system" fn FlattenPath(hdc: HDc) -> u32 {
    path(hdc, x::path::FLATTEN)
}

#[unsafe(no_mangle)]
pub extern "system" fn WidenPath(hdc: HDc) -> u32 {
    path(hdc, x::path::WIDEN)
}

#[unsafe(no_mangle)]
pub extern "system" fn StrokePath(hdc: HDc) -> u32 {
    path(hdc, x::path::STROKE)
}

#[unsafe(no_mangle)]
pub extern "system" fn FillPath(hdc: HDc) -> u32 {
    path(hdc, x::path::FILL)
}

#[unsafe(no_mangle)]
pub extern "system" fn StrokeAndFillPath(hdc: HDc) -> u32 {
    path(hdc, x::path::STROKE_AND_FILL)
}

#[unsafe(no_mangle)]
pub extern "system" fn PathToRegion(hdc: HDc) -> HRgn {
    dc(x::PATH, (hdc, x::path::TO_REGION)).quiet(Win32::INVALID_HANDLE).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn SelectClipPath(hdc: HDc, mode: i32) -> u32 {
    dc(x::PATH, (hdc, x::path::SELECT_CLIP, mode)).quiet(Win32::INVALID_HANDLE).told()
}

/// `int GetPath(HDC, LPPOINT, LPBYTE, int)`: how many points, or -1.
#[unsafe(no_mangle)]
pub extern "system" fn GetPath(hdc: HDc, points: GuestPtr<Point>, types: GuestPtr<u8>, count: i32) -> i32 {
    let reply = dc(x::GET_PATH, (hdc, points, types, count));
    reply.quiet(Win32::INVALID_HANDLE).told_marked().map_or(-1, |v| v as i32)
}

// ------------------------------------------------------------ curves

#[unsafe(no_mangle)]
pub extern "system" fn PolyBezier(hdc: HDc, points: GuestPtr<Point>, count: u32) -> u32 {
    dc(x::BEZIER, (hdc, points, count, false)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyBezierTo(hdc: HDc, points: GuestPtr<Point>, count: u32) -> u32 {
    dc(x::BEZIER, (hdc, points, count, true)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn PolylineTo(hdc: HDc, points: GuestPtr<Point>, count: u32) -> u32 {
    dc(x::POLYLINE_TO, (hdc, points, count)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyDraw(hdc: HDc, points: GuestPtr<Point>, types: GuestPtr<u8>, count: i32) -> u32 {
    if count < 0 {
        return fail(Win32::INVALID_PARAMETER);
    }
    dc(x::POLY_DRAW, (hdc, points, types, count)).quiet(Win32::INVALID_HANDLE).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyPolygon(hdc: HDc, points: GuestPtr<Point>, counts: GuestPtr<i32>, n: i32) -> u32 {
    dc(x::POLY_POLY, (hdc, points, counts, n.max(0), true)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyPolyline(hdc: HDc, points: GuestPtr<Point>, counts: GuestPtr<u32>, n: u32) -> u32 {
    dc(x::POLY_POLY, (hdc, points, counts, n, false)).told()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ArcTo(hdc: HDc, l: i32, t: i32, r: i32, b: i32, x1: i32, y1: i32, x2: i32, y2: i32) -> u32 {
    dc(x::ARC_TO, (hdc, l, t, r, b, x1, y1, x2, y2)).told()
}

/// `BOOL AngleArc(HDC, int x, int y, DWORD r, FLOAT start, FLOAT sweep)`.
#[unsafe(no_mangle)]
pub extern "system" fn AngleArc(hdc: HDc, cx: i32, cy: i32, r: u32, start: f32, sweep: f32) -> u32 {
    dc(x::ANGLE_ARC, (hdc, cx, cy, r, start.to_bits(), sweep.to_bits())).told()
}

/// One of the DC's values that [`x::VALUE`] has, set to `set`: the one before.
pub(crate) fn value(hdc: HDc, which: u64, set: Option<u32>) -> Reply {
    dc(x::VALUE, (hdc, which, set.is_some(), set.unwrap_or(0)))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetArcDirection(hdc: HDc, direction: i32) -> i32 {
    let was = value(hdc, x::VALUE_ARC_DIRECTION, Some(direction as u32));
    was.quiet(Win32::INVALID_HANDLE).told_marked().unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetArcDirection(hdc: HDc) -> i32 {
    value(hdc, x::VALUE_ARC_DIRECTION, None).marked().unwrap_or(0) as i32
}

/// `BOOL SetMiterLimit(HDC, FLOAT limit, PFLOAT old)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetMiterLimit(hdc: HDc, limit: f32, old: GuestPtr<f32>) -> u32 {
    let was = value(hdc, x::VALUE_MITER, Some(limit.to_bits()));
    let Some(was) = was.quiet(Win32::INVALID_HANDLE).told_marked() else { return 0 };
    if !old.is_null() {
        old.write(f32::from_bits(was));
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMiterLimit(hdc: HDc, out: GuestPtr<f32>) -> u32 {
    if out.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let Some(v) = value(hdc, x::VALUE_MITER, None).unheard().told_marked() else { return 0 };
    out.write(f32::from_bits(v));
    1
}

// ------------------------------------------------------------ what a DC answers

/// One of the DC's values; without a DC the last error stays (native run
/// 51923981536).
fn silent(hdc: HDc, which: u64) -> Option<u32> {
    dc(d::STATE, (hdc, which, false, 0u32)).marked()
}

/// A value of the DC's: 0xFFFFFFFF with ERROR_INVALID_PARAMETER without one
/// (native run 51923981536).
fn colour(hdc: HDc, which: u64, set: Option<u32>) -> u32 {
    state(hdc, which, set).unwrap_or_else(|| {
        set_last(Win32::INVALID_PARAMETER);
        CLR_INVALID
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GetStretchBltMode(hdc: HDc) -> i32 {
    silent(hdc, 1).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetPolyFillMode(hdc: HDc) -> i32 {
    silent(hdc, 2).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetGraphicsMode(hdc: HDc) -> i32 {
    silent(hdc, 3).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetLayout(hdc: HDc) -> u32 {
    colour(hdc, 4, None)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDCBrushColor(hdc: HDc) -> u32 {
    colour(hdc, 5, None)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDCPenColor(hdc: HDc) -> u32 {
    colour(hdc, 6, None)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDCPenColor(hdc: HDc, color: u32) -> u32 {
    colour(hdc, 6, Some(color))
}

/// `BOOL SetPixelV(HDC, int, int, COLORREF)`: SetPixel without the colour.
#[unsafe(no_mangle)]
pub extern "system" fn SetPixelV(hdc: HDc, px: i32, py: i32, color: u32) -> u32 {
    u32::from(crate::dc::SetPixel(hdc, px, py, color) != CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetNearestColor(hdc: HDc, color: u32) -> u32 {
    dc(x::NEAREST_COLOR, (hdc, color)).unheard().told_marked().unwrap_or(CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBoundsRect(hdc: HDc, r: GuestPtr<Rect>, flags: u32) -> u32 {
    dc(x::BOUNDS, (hdc, true, r, flags)).unheard().told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBoundsRect(hdc: HDc, r: GuestPtr<Rect>, flags: u32) -> u32 {
    dc(x::BOUNDS, (hdc, false, r, flags)).unheard().told()
}

#[unsafe(no_mangle)]
pub extern "system" fn SetColorAdjustment(hdc: HDc, adjustment: GuestPtr<ColorAdjustment>) -> u32 {
    dc(x::COLOR_ADJUST, (hdc, adjustment, true)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetColorAdjustment(hdc: HDc, adjustment: GuestPtr<ColorAdjustment>) -> u32 {
    dc(x::COLOR_ADJUST, (hdc, adjustment, false)).told()
}

/// `GOBJENUMPROC`: a `LOGPEN` or a `LOGBRUSH`, as the call's kind of object.
pub type ObjectProc = FnPtr<extern "system" fn(GuestPtr<u8>, SPtr) -> i32>;

/// `int EnumObjects(HDC, int type, GOBJENUMPROC, LPARAM)`: the procedure's
/// last value; it ends the enumeration with 0. A true-colour DC has pens and
/// brushes to show too, where Learn has 0 for too many of them (native run
/// 51923981536): each of the 20 static colours in a pen of width 0 of every
/// style from PS_SOLID to PS_DASHDOTDOT, and in a solid brush and one of each
/// hatch (run 52106714478).
#[unsafe(no_mangle)]
pub extern "system" fn EnumObjects(hdc: HDc, kind: i32, proc: ObjectProc, lparam: SPtr) -> i32 {
    const OBJ_PEN: i32 = 1;
    const OBJ_BRUSH: i32 = 2;
    const BS_HATCHED: u32 = 2;
    const STYLES: u32 = 5;
    const HATCHES: u32 = 6;
    /// In the order of that run.
    const COLOURS: [u32; 20] = [
        0, 0xFF_FFFF, 0xFF, 0xFF00, 0xFFFF, 0xFF_0000, 0xFF_00FF, 0xFF_FF00, 0x80_8080, 0xC0_C0C0, 0x80, 0x8000,
        0x8080, 0x80_0000, 0x80_0080, 0x80_8000, 0xC0_DCC0, 0xF0_C8A4, 0xF0_FBFF, 0xA4_A0A0,
    ];
    if state(hdc, 0, None).is_none() {
        return 0;
    }
    let mut last = 0;
    match kind {
        OBJ_PEN => {
            for (style, color) in (0..STYLES).flat_map(|s| COLOURS.map(|c| (s, c))) {
                let mut pen = LogPen { style, width: Point { x: 0, y: 0 }, color };
                last = called(proc).call((GuestPtr::of(&mut pen).cast(), lparam));
                if last == 0 {
                    break;
                }
            }
        }
        OBJ_BRUSH => {
            let solid = COLOURS.map(|c| (0, c, 0)).into_iter();
            let hatched = (0..HATCHES).flat_map(|h| COLOURS.map(|c| (BS_HATCHED, c, h)));
            for (style, color, hatch) in solid.chain(hatched) {
                let mut brush = LogBrush { style, color, hatch: hatch as Ptr };
                last = called(proc).call((GuestPtr::of(&mut brush).cast(), lparam));
                if last == 0 {
                    break;
                }
            }
        }
        _ => return fail(Win32::INVALID_PARAMETER),
    }
    last
}

/// `BOOL CancelDC(HDC)`: every call here ends before it returns, so there
/// is nothing under way to cancel.
#[unsafe(no_mangle)]
pub extern "system" fn CancelDC(hdc: HDc) -> u32 {
    u32::from(state(hdc, 0, None).is_some())
}

/// `BOOL GetAspectRatioFilterEx(HDC, LPSIZE)`: no raster font is left out
/// for its aspect ratio, so the filter is 0, 0 (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetAspectRatioFilterEx(hdc: HDc, size: GuestPtr<Size>) -> u32 {
    if state(hdc, 0, None).is_none() {
        return 0;
    }
    if size.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    size.write(Size::default());
    1
}

/// `BOOL GetRasterizerCaps(LPRASTERIZER_STATUS, UINT cjBytes)`: TrueType is
/// available and in use; the first `cjBytes` bytes of the structure.
#[unsafe(no_mangle)]
pub extern "system" fn GetRasterizerCaps(out: GuestPtr<RasterizerStatus>, size: u32) -> u32 {
    /// TT_AVAILABLE | TT_ENABLED.
    const FLAGS: i16 = 3;
    const EN_US: i16 = 0x409;
    if out.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let len = size_of::<RasterizerStatus>();
    let mut st = RasterizerStatus { size: len as i16, flags: FLAGS, language: EN_US };
    ptr::copy(out.addr(), GuestPtr::of(&mut st).addr(), u64::from(size).min(len as u64));
    1
}

// ------------------------------------------------------------ palettes

#[unsafe(no_mangle)]
pub extern "system" fn SetPaletteEntries(hpal: HPalette, start: u32, count: u32, entries: GuestPtr<Color>) -> u32 {
    dc(x::SET_PALETTE, (hpal, start, count, entries, false)).unheard().told()
}

#[unsafe(no_mangle)]
pub extern "system" fn AnimatePalette(hpal: HPalette, start: u32, count: u32, entries: GuestPtr<Color>) -> u32 {
    let n: u32 = dc(x::SET_PALETTE, (hpal, start, count, entries, true)).unheard().told();
    u32::from(n != 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn ResizePalette(hpal: HPalette, count: u32) -> u32 {
    dc(x::RESIZE_PALETTE, (hpal, count)).unheard().told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetNearestPaletteIndex(hpal: HPalette, color: u32) -> u32 {
    dc(x::NEAREST_INDEX, (hpal, color)).quiet(Win32::SUCCESS).told_marked().unwrap_or(CLR_INVALID)
}

/// `UINT GetSystemPaletteUse(HDC)`: SYSPAL_ERROR (0), as Learn has it for a
/// DC that supports no palette, which is every one here (D438).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemPaletteUse(_hdc: HDc) -> u32 {
    0
}

/// `UINT SetSystemPaletteUse(HDC, UINT)`: as GetSystemPaletteUse.
#[unsafe(no_mangle)]
pub extern "system" fn SetSystemPaletteUse(_hdc: HDc, _use: u32) -> u32 {
    0
}

/// `BOOL UpdateColors(HDC)`: FALSE without an error, as native run
/// 51923981536 has it for a DC of a true-colour bitmap. A surface of such
/// colours has none to update.
#[unsafe(no_mangle)]
pub extern "system" fn UpdateColors(hdc: HDc) -> u32 {
    // ERROR_INVALID_HANDLE without a DC (inferred).
    let _ = state(hdc, 0, None);
    0
}

// ------------------------------------------------------------ bitmaps and brushes

/// `LONG SetBitmapBits(HBITMAP, DWORD cb, const VOID *)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetBitmapBits(bitmap: HBitmap, cb: u32, bits: GuestPtr<u8>) -> i32 {
    if bits.is_null() {
        return 0;
    }
    dc(x::SET_BITMAP_BITS, (bitmap, cb, bits)).quiet(Win32::SUCCESS).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBitmapDimensionEx(bitmap: HBitmap, w: i32, h: i32, old: GuestPtr<Size>) -> u32 {
    dc(x::BITMAP_DIMENSION, (bitmap, true, w, h, old)).quiet(Win32::SUCCESS).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBitmapDimensionEx(bitmap: HBitmap, out: GuestPtr<Size>) -> u32 {
    if out.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    dc(x::BITMAP_DIMENSION, (bitmap, false, 0i32, 0i32, out)).quiet(Win32::SUCCESS).told()
}

/// `HBITMAP CreateBitmapIndirect(const BITMAP *)`: CreateBitmap of the
/// structure's fields. A row of `bmBits` is as long as CreateBitmap has it,
/// a multiple of two bytes, whatever `bmWidthBytes` says (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CreateBitmapIndirect(bitmap: GuestPtr<Bitmap>) -> HBitmap {
    let b = bitmap.read();
    crate::CreateBitmap(b.width, b.height, b.planes.into(), b.bits_pixel.into(), place(b.bits))
}

/// `HBITMAP CreateDiscardableBitmap(HDC, int, int)`: CreateCompatibleBitmap;
/// no bitmap is discarded here.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDiscardableBitmap(hdc: HDc, w: i32, h: i32) -> HBitmap {
    crate::CreateCompatibleBitmap(hdc, w, h)
}

/// `HBRUSH CreateDIBPatternBrushPt(const VOID *packedDib, UINT usage)`: NULL
/// without a DIB, which sets no error (native run 51923981536).
#[unsafe(no_mangle)]
pub extern "system" fn CreateDIBPatternBrushPt(dib: GuestPtr<BitmapInfo>, usage: u32) -> HBrush {
    if dib.is_null() {
        return HBrush::NULL;
    }
    crate::touch(dib);
    pattern(dib, usage).told()
}

/// The brush of the packed DIB at `dib`.
fn pattern(dib: GuestPtr<BitmapInfo>, usage: u32) -> Reply {
    dc(x::DIB_PATTERN, (dib, GuestPtr::<u8>::null(), usage))
}

/// `GlobalLock` and `GlobalUnlock`, of a kernel32 that the program has: gdi32
/// imports ntdll alone, and one that has a memory object has kernel32 loaded.
type Lock = extern "system" fn(Handle) -> GuestPtr<BitmapInfo>;
type Unlock = extern "system" fn(Handle) -> u32;

/// A memory object, locked: unlocked when this goes.
struct Locked {
    memory: Handle,
    unlock: ptr::GuestFn<Unlock>,
}

impl Drop for Locked {
    fn drop(&mut self) {
        // GlobalUnlock says with its error whether the object is unlocked.
        let error = last();
        self.unlock.call((self.memory,));
        set_last(error);
    }
}

/// `HBRUSH CreateDIBPatternBrush(HGLOBAL packedDib, UINT usage)`: the
/// brush of the memory object's DIB. A bad one faults here, unlocked again.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDIBPatternBrush(dib: Handle, usage: u32) -> HBrush {
    const KERNEL32: [u16; 12] = module::units(b"kernel32.dll");
    let found = module::load(&KERNEL32).and_then(|kernel32| {
        Ok((module::export::<Lock>(kernel32, "GlobalLock")?, module::export::<Unlock>(kernel32, "GlobalUnlock")?))
    });
    let (lock, unlock) = match found {
        Ok(f) => f,
        Err(status) => return fail(imports::RtlNtStatusToDosError(status.to_raw())),
    };
    let at = lock.call((dib,));
    if at.is_null() {
        return HBrush::NULL;
    }
    let (_, brush) = keeping(Locked { memory: dib, unlock }, |_| CreateDIBPatternBrushPt(at, usage));
    brush
}

/// `BOOL PlgBlt(HDC, const POINT *corners, HDC, int, int, int, int,
/// HBITMAP mask, int, int)`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn PlgBlt(
    dst: HDc,
    points: GuestPtr<Point>,
    src: HDc,
    sx: i32,
    sy: i32,
    w: i32,
    h: i32,
    mask: HBitmap,
    mx: i32,
    my: i32,
) -> u32 {
    dc(x::PLG_BLT, (dst, points, src, sx, sy, w, h, mask, mx, my)).told()
}

// ------------------------------------------------------------ information contexts

/// `HDC CreateICW(LPCWSTR driver, LPCWSTR device, LPCWSTR, const DEVMODEW
/// *)`: a DC of the display that answers what CreateDCW's does; drawing on it
/// shows nothing (Learn: it is for information only).
#[unsafe(no_mangle)]
pub extern "system" fn CreateICW(
    driver: GuestPtr<u16>,
    device: GuestPtr<u16>,
    _port: GuestPtr<u16>,
    _mode: GuestPtr<Unread>,
) -> HDc {
    host_dc(d::DISPLAY_DC, (driver, device, true)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateICA(
    driver: GuestPtr<u8>,
    device: GuestPtr<u8>,
    _port: GuestPtr<u8>,
    _mode: GuestPtr<Unread>,
) -> HDc {
    display_a(driver, device, true)
}
