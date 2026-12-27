//! gdi32's further functions (P10, D1310): mapping, regions and clipping,
//! paths and curves, what a DC answers, palettes, bitmaps and pattern brushes. The
//! host does the work behind GDI_DC's selectors of `gdi_ext`.

use crate::dc::{CLR_INVALID, NO_DC, NOTHING, dc, dc_ok, quiet, rect, state, unheard};
use crate::imports as k;
use crate::ptr::{self, GuestPtr};
use crate::s;
use nt_types::abi::{AnsiString, Bitmap, BuffPtr, LogBrush, LogPen, Point, RasterizerStatus, Size};
use nt_types::window::{gdi_dc as d, gdi_ext as x};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const ERROR_INVALID_PARAMETER: u32 = 87;

fn fail(error: u32) -> u32 {
    ptr::set_last_error(error);
    0
}

// ------------------------------------------------------------ mapping

/// `BOOL LPtoDP(HDC, LPPOINT, int)`: in place, as DPtoLP.
#[unsafe(no_mangle)]
pub extern "system" fn LPtoDP(hdc: SPtr, points: Ptr, count: i32) -> u32 {
    if count < 0 {
        return 0;
    }
    unheard(|| dc(x::LP_TO_DP, &[wide_s(hdc), wide(points), count as u64])) as u32
}

/// `BOOL ModifyWorldTransform(HDC, const XFORM *, DWORD mode)`.
#[unsafe(no_mangle)]
pub extern "system" fn ModifyWorldTransform(hdc: SPtr, xform: Ptr, mode: u32) -> u32 {
    dc(x::MODIFY_WORLD, &[wide_s(hdc), u64::from(mode), wide(xform)]) as u32
}

/// `BOOL GetTransform(HDC, DWORD, LPXFORM)`: not documented; what the
/// numbers mean is known from Wine only.
#[unsafe(no_mangle)]
pub extern "system" fn GetTransform(hdc: SPtr, which: u32, xform: Ptr) -> u32 {
    dc(x::GET_TRANSFORM, &[wide_s(hdc), u64::from(which), wide(xform)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWorldTransform(hdc: SPtr, xform: Ptr) -> u32 {
    GetTransform(hdc, x::WORLD_TO_PAGE as u32, xform)
}

/// `BOOL CombineTransform(LPXFORM out, const XFORM *a, const XFORM *b)`: `a`
/// then `b`; `out` may be one of them (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CombineTransform(out: Ptr, a: Ptr, b: Ptr) -> u32 {
    if wide(out) == 0 || wide(a) == 0 || wide(b) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    dc(x::COMBINE_XFORM, &[wide(out), wide(a), wide(b)]) as u32
}

// ------------------------------------------------------------ regions

/// `HRGN CreateEllipticRgn(int, int, int, int)`: CreateRoundRectRgn with
/// corners as large as the rectangle (that both give the same pixels is
/// inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CreateEllipticRgn(l: i32, t: i32, r: i32, b: i32) -> u64 {
    let size = |a: i32, b: i32| b.saturating_sub(a).saturating_abs();
    quiet(NOTHING, || crate::dc::CreateRoundRectRgn(l, t, r, b, size(l, r), size(t, b)))
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateEllipticRgnIndirect(r: Ptr) -> u64 {
    let [l, t, rr, b] = rect(wide(r));
    CreateEllipticRgn(l, t, rr, b)
}

/// `HRGN CreatePolyPolygonRgn(const POINT *, const INT *, int, int mode)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreatePolyPolygonRgn(points: Ptr, counts: Ptr, n: i32, mode: i32) -> u64 {
    dc(x::POLY_RGN, &[wide(points), wide(counts), n.max(0) as u64, s(mode)])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreatePolygonRgn(points: Ptr, count: i32, mode: i32) -> u64 {
    let mut count = count;
    CreatePolyPolygonRgn(points, narrow(ptr::addr_of(&mut count)), 1, mode)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetRectRgn(hrgn: SPtr, l: i32, t: i32, r: i32, b: i32) -> u32 {
    unheard(|| dc(x::SET_RECT_RGN, &[wide_s(hrgn), s(l), s(t), s(r), s(b)])) as u32
}

/// `int OffsetRgn(HRGN, int, int)`: the region's type, 0 on failure.
#[unsafe(no_mangle)]
pub extern "system" fn OffsetRgn(hrgn: SPtr, dx: i32, dy: i32) -> i32 {
    unheard(|| dc(x::OFFSET_RGN, &[wide_s(hrgn), s(dx), s(dy)])) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn EqualRgn(a: SPtr, b: SPtr) -> u32 {
    dc(x::EQUAL_RGN, &[wide_s(a), wide_s(b)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn RectInRegion(hrgn: SPtr, r: Ptr) -> u32 {
    let [l, t, rr, b] = rect(wide(r));
    unheard(|| dc(x::RECT_IN_RGN, &[wide_s(hrgn), s(l), s(t), s(rr), s(b)])) as u32
}

/// `DWORD GetRegionData(HRGN, DWORD nCount, LPRGNDATA)`: the size without a
/// buffer; with one that is large enough the bytes used (Learn), else 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetRegionData(hrgn: SPtr, count: u32, data: Ptr) -> u32 {
    quiet(NOTHING, || dc(x::RGN_DATA, &[wide_s(hrgn), u64::from(count), wide(data)])) as u32
}

/// `HRGN ExtCreateRegion(const XFORM *, DWORD nCount, const RGNDATA *)`. The
/// header is read in the caller: a bad pointer faults there (native run
/// 51923981536).
#[unsafe(no_mangle)]
pub extern "system" fn ExtCreateRegion(xform: Ptr, count: u32, data: Ptr) -> u64 {
    const HEADER: u32 = 32;
    if wide(data) != 0 && count >= HEADER {
        for at in [0, u64::from(HEADER) - 4] {
            core::hint::black_box(GuestPtr::<u32>::new(wide(data) + at).read());
        }
    }
    dc(x::EXT_RGN, &[wide(xform), u64::from(count), wide(data)])
}

// ------------------------------------------------------------ clipping

#[unsafe(no_mangle)]
pub extern "system" fn OffsetClipRgn(hdc: SPtr, dx: i32, dy: i32) -> i32 {
    dc(x::OFFSET_CLIP, &[wide_s(hdc), s(dx), s(dy)]) as i32
}

/// `int GetRandomRgn(HDC, HRGN, INT)`: 1, 0 when the DC has no such region,
/// -1 on failure.
#[unsafe(no_mangle)]
pub extern "system" fn GetRandomRgn(hdc: SPtr, hrgn: SPtr, which: i32) -> i32 {
    quiet(NOTHING, || dc_ok(x::RANDOM_RGN, &[wide_s(hdc), wide_s(hrgn), s(which)])).map_or(-1, |v| v as i32)
}

/// `int GetMetaRgn(HDC, HRGN)`: 0 when there is no metaregion, too.
#[unsafe(no_mangle)]
pub extern "system" fn GetMetaRgn(hdc: SPtr, hrgn: SPtr) -> i32 {
    const META: u64 = 2;
    dc_ok(x::RANDOM_RGN, &[wide_s(hdc), wide_s(hrgn), META]).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMetaRgn(hdc: SPtr) -> i32 {
    dc(x::SET_META, &[wide_s(hdc)]) as i32
}

// ------------------------------------------------------------ paths

fn path(hdc: SPtr, op: u64) -> u32 {
    quiet(NO_DC, || dc(x::PATH, &[wide_s(hdc), op])) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn BeginPath(hdc: SPtr) -> u32 {
    path(hdc, x::path::BEGIN)
}

#[unsafe(no_mangle)]
pub extern "system" fn EndPath(hdc: SPtr) -> u32 {
    path(hdc, x::path::END)
}

#[unsafe(no_mangle)]
pub extern "system" fn AbortPath(hdc: SPtr) -> u32 {
    path(hdc, x::path::ABORT)
}

#[unsafe(no_mangle)]
pub extern "system" fn CloseFigure(hdc: SPtr) -> u32 {
    path(hdc, x::path::CLOSE_FIGURE)
}

#[unsafe(no_mangle)]
pub extern "system" fn FlattenPath(hdc: SPtr) -> u32 {
    path(hdc, x::path::FLATTEN)
}

#[unsafe(no_mangle)]
pub extern "system" fn WidenPath(hdc: SPtr) -> u32 {
    path(hdc, x::path::WIDEN)
}

#[unsafe(no_mangle)]
pub extern "system" fn StrokePath(hdc: SPtr) -> u32 {
    path(hdc, x::path::STROKE)
}

#[unsafe(no_mangle)]
pub extern "system" fn FillPath(hdc: SPtr) -> u32 {
    path(hdc, x::path::FILL)
}

#[unsafe(no_mangle)]
pub extern "system" fn StrokeAndFillPath(hdc: SPtr) -> u32 {
    path(hdc, x::path::STROKE_AND_FILL)
}

#[unsafe(no_mangle)]
pub extern "system" fn PathToRegion(hdc: SPtr) -> u64 {
    quiet(NO_DC, || dc(x::PATH, &[wide_s(hdc), x::path::TO_REGION]))
}

#[unsafe(no_mangle)]
pub extern "system" fn SelectClipPath(hdc: SPtr, mode: i32) -> u32 {
    quiet(NO_DC, || dc(x::PATH, &[wide_s(hdc), x::path::SELECT_CLIP, s(mode)])) as u32
}

/// `int GetPath(HDC, LPPOINT, LPBYTE, int)`: how many points, or -1.
#[unsafe(no_mangle)]
pub extern "system" fn GetPath(hdc: SPtr, points: Ptr, types: Ptr, count: i32) -> i32 {
    quiet(NO_DC, || dc_ok(x::GET_PATH, &[wide_s(hdc), wide(points), wide(types), s(count)])).map_or(-1, |v| v as i32)
}

// ------------------------------------------------------------ curves

#[unsafe(no_mangle)]
pub extern "system" fn PolyBezier(hdc: SPtr, points: Ptr, count: u32) -> u32 {
    dc(x::BEZIER, &[wide_s(hdc), wide(points), u64::from(count), 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyBezierTo(hdc: SPtr, points: Ptr, count: u32) -> u32 {
    dc(x::BEZIER, &[wide_s(hdc), wide(points), u64::from(count), 1]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn PolylineTo(hdc: SPtr, points: Ptr, count: u32) -> u32 {
    dc(x::POLYLINE_TO, &[wide_s(hdc), wide(points), u64::from(count)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyDraw(hdc: SPtr, points: Ptr, types: Ptr, count: i32) -> u32 {
    if count < 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    quiet(NO_DC, || dc(x::POLY_DRAW, &[wide_s(hdc), wide(points), wide(types), count as u64])) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyPolygon(hdc: SPtr, points: Ptr, counts: Ptr, n: i32) -> u32 {
    dc(x::POLY_POLY, &[wide_s(hdc), wide(points), wide(counts), n.max(0) as u64, 1]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn PolyPolyline(hdc: SPtr, points: Ptr, counts: Ptr, n: u32) -> u32 {
    dc(x::POLY_POLY, &[wide_s(hdc), wide(points), wide(counts), u64::from(n), 0]) as u32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ArcTo(hdc: SPtr, l: i32, t: i32, r: i32, b: i32, x1: i32, y1: i32, x2: i32, y2: i32) -> u32 {
    dc(x::ARC_TO, &[wide_s(hdc), s(l), s(t), s(r), s(b), s(x1), s(y1), s(x2), s(y2)]) as u32
}

/// `BOOL AngleArc(HDC, int x, int y, DWORD r, FLOAT start, FLOAT sweep)`.
#[unsafe(no_mangle)]
pub extern "system" fn AngleArc(hdc: SPtr, cx: i32, cy: i32, r: u32, start: f32, sweep: f32) -> u32 {
    let (start, sweep) = (u64::from(start.to_bits()), u64::from(sweep.to_bits()));
    dc(x::ANGLE_ARC, &[wide_s(hdc), s(cx), s(cy), u64::from(r), start, sweep]) as u32
}

pub(crate) fn value(hdc: SPtr, which: u64, set: Option<u32>) -> Option<u32> {
    dc_ok(x::VALUE, &[wide_s(hdc), which, u64::from(set.is_some()), u64::from(set.unwrap_or(0))])
}

#[unsafe(no_mangle)]
pub extern "system" fn SetArcDirection(hdc: SPtr, direction: i32) -> i32 {
    quiet(NO_DC, || value(hdc, x::VALUE_ARC_DIRECTION, Some(direction as u32))).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetArcDirection(hdc: SPtr) -> i32 {
    silent(|| value(hdc, x::VALUE_ARC_DIRECTION, None)).unwrap_or(0) as i32
}

/// `BOOL SetMiterLimit(HDC, FLOAT limit, PFLOAT old)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetMiterLimit(hdc: SPtr, limit: f32, old: Ptr) -> u32 {
    let Some(was) = quiet(NO_DC, || value(hdc, x::VALUE_MITER, Some(limit.to_bits()))) else { return 0 };
    if wide(old) != 0 {
        ptr::write_u32(wide(old), was);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMiterLimit(hdc: SPtr, out: Ptr) -> u32 {
    if wide(out) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let Some(v) = unheard(|| value(hdc, x::VALUE_MITER, None)) else { return 0 };
    ptr::write_u32(wide(out), v);
    1
}

// ------------------------------------------------------------ what a DC answers

fn get(hdc: SPtr, which: u64) -> Option<u32> {
    state(wide_s(hdc), which, None)
}

/// `f`, which without a DC leaves the last error as it was (native run
/// 51923981536).
fn silent(f: impl FnOnce() -> Option<u32>) -> Option<u32> {
    let saved = ptr::last_error();
    let v = f();
    if v.is_none() {
        ptr::set_last_error(saved);
    }
    v
}

/// A value of the DC's: 0xFFFFFFFF with ERROR_INVALID_PARAMETER without one
/// (native run 51923981536).
fn colour(hdc: SPtr, which: u64, set: Option<u32>) -> u32 {
    state(wide_s(hdc), which, set).unwrap_or_else(|| {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        CLR_INVALID
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GetStretchBltMode(hdc: SPtr) -> i32 {
    silent(|| get(hdc, 1)).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetPolyFillMode(hdc: SPtr) -> i32 {
    silent(|| get(hdc, 2)).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetGraphicsMode(hdc: SPtr) -> i32 {
    silent(|| get(hdc, 3)).unwrap_or(0) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetLayout(hdc: SPtr) -> u32 {
    colour(hdc, 4, None)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDCBrushColor(hdc: SPtr) -> u32 {
    colour(hdc, 5, None)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDCPenColor(hdc: SPtr) -> u32 {
    colour(hdc, 6, None)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDCPenColor(hdc: SPtr, color: u32) -> u32 {
    colour(hdc, 6, Some(color))
}

/// `BOOL SetPixelV(HDC, int, int, COLORREF)`: SetPixel without the colour.
#[unsafe(no_mangle)]
pub extern "system" fn SetPixelV(hdc: SPtr, px: i32, py: i32, color: u32) -> u32 {
    u32::from(crate::dc::SetPixel(hdc, px, py, color) != CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetNearestColor(hdc: SPtr, color: u32) -> u32 {
    unheard(|| dc_ok(x::NEAREST_COLOR, &[wide_s(hdc), u64::from(color)])).unwrap_or(CLR_INVALID)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBoundsRect(hdc: SPtr, r: Ptr, flags: u32) -> u32 {
    unheard(|| dc(x::BOUNDS, &[wide_s(hdc), 1, wide(r), u64::from(flags)])) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBoundsRect(hdc: SPtr, r: Ptr, flags: u32) -> u32 {
    unheard(|| dc(x::BOUNDS, &[wide_s(hdc), 0, wide(r), u64::from(flags)])) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetColorAdjustment(hdc: SPtr, adjustment: Ptr) -> u32 {
    dc(x::COLOR_ADJUST, &[wide_s(hdc), wide(adjustment), 1]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetColorAdjustment(hdc: SPtr, adjustment: Ptr) -> u32 {
    dc(x::COLOR_ADJUST, &[wide_s(hdc), wide(adjustment), 0]) as u32
}

/// `int EnumObjects(HDC, int type, GOBJENUMPROC, LPARAM)`: the procedure's
/// last value; it ends the enumeration with 0. A true-colour DC has pens and
/// brushes to show too, where Learn has 0 for too many of them (native run
/// 51923981536): each of the 20 static colours in a pen of width 0 of every
/// style from PS_SOLID to PS_DASHDOTDOT, and in a solid brush and one of each
/// hatch (run 52106714478).
#[unsafe(no_mangle)]
pub extern "system" fn EnumObjects(hdc: SPtr, kind: i32, proc: Ptr, lparam: SPtr) -> i32 {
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
    if get(hdc, 0).is_none() {
        return 0;
    }
    let call = |object: u64| ptr::call2(wide(proc), object, wide_s(lparam)) as i32;
    let mut last = 0;
    match kind {
        OBJ_PEN => {
            for (style, color) in (0..STYLES).flat_map(|s| COLOURS.map(|c| (s, c))) {
                let mut pen = LogPen { style, width: Point { x: 0, y: 0 }, color };
                last = call(ptr::addr_of(&mut pen));
                if last == 0 {
                    break;
                }
            }
        }
        OBJ_BRUSH => {
            let solid = COLOURS.map(|c| (0, c, 0)).into_iter();
            let hatched = (0..HATCHES).flat_map(|h| COLOURS.map(|c| (BS_HATCHED, c, h)));
            for (style, color, hatch) in solid.chain(hatched) {
                let mut brush = LogBrush { style, color, hatch: narrow(u64::from(hatch)) };
                last = call(ptr::addr_of(&mut brush));
                if last == 0 {
                    break;
                }
            }
        }
        _ => {
            fail(ERROR_INVALID_PARAMETER);
        }
    }
    last
}

/// `BOOL CancelDC(HDC)`: every call here ends before it returns, so there
/// is nothing under way to cancel.
#[unsafe(no_mangle)]
pub extern "system" fn CancelDC(hdc: SPtr) -> u32 {
    u32::from(get(hdc, 0).is_some())
}

/// `BOOL GetAspectRatioFilterEx(HDC, LPSIZE)`: no raster font is left out
/// for its aspect ratio, so the filter is 0, 0 (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetAspectRatioFilterEx(hdc: SPtr, size: Ptr) -> u32 {
    if get(hdc, 0).is_none() {
        return 0;
    }
    if wide(size) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    GuestPtr::<Size>::new(wide(size)).write(Size::default());
    1
}

/// `BOOL GetRasterizerCaps(LPRASTERIZER_STATUS, UINT cjBytes)`: TrueType is
/// available and in use; the first `cjBytes` bytes of the structure.
#[unsafe(no_mangle)]
pub extern "system" fn GetRasterizerCaps(out: Ptr, size: u32) -> u32 {
    /// TT_AVAILABLE | TT_ENABLED.
    const FLAGS: i16 = 3;
    const EN_US: i16 = 0x409;
    if wide(out) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let len = size_of::<RasterizerStatus>();
    let mut st = RasterizerStatus { size: len as i16, flags: FLAGS, language: EN_US };
    ptr::copy(wide(out), ptr::addr_of(&mut st), u64::from(size).min(len as u64));
    1
}

// ------------------------------------------------------------ palettes

#[unsafe(no_mangle)]
pub extern "system" fn SetPaletteEntries(hpal: SPtr, start: u32, count: u32, entries: Ptr) -> u32 {
    unheard(|| dc(x::SET_PALETTE, &[wide_s(hpal), u64::from(start), u64::from(count), wide(entries), 0])) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn AnimatePalette(hpal: SPtr, start: u32, count: u32, entries: Ptr) -> u32 {
    let n = unheard(|| dc(x::SET_PALETTE, &[wide_s(hpal), u64::from(start), u64::from(count), wide(entries), 1]));
    u32::from(n != 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn ResizePalette(hpal: SPtr, count: u32) -> u32 {
    unheard(|| dc(x::RESIZE_PALETTE, &[wide_s(hpal), u64::from(count)])) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetNearestPaletteIndex(hpal: SPtr, color: u32) -> u32 {
    quiet(NOTHING, || dc_ok(x::NEAREST_INDEX, &[wide_s(hpal), u64::from(color)])).unwrap_or(CLR_INVALID)
}

/// `UINT GetSystemPaletteUse(HDC)`: SYSPAL_ERROR (0), as Learn has it for a
/// DC that supports no palette, which is every one here (D438).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemPaletteUse(_hdc: SPtr) -> u32 {
    0
}

/// `UINT SetSystemPaletteUse(HDC, UINT)`: as GetSystemPaletteUse.
#[unsafe(no_mangle)]
pub extern "system" fn SetSystemPaletteUse(_hdc: SPtr, _use: u32) -> u32 {
    0
}

/// `BOOL UpdateColors(HDC)`: FALSE without an error, as native run
/// 51923981536 has it for a DC of a true-colour bitmap. A surface of such
/// colours has none to update.
#[unsafe(no_mangle)]
pub extern "system" fn UpdateColors(hdc: SPtr) -> u32 {
    // ERROR_INVALID_HANDLE without a DC (inferred).
    get(hdc, 0);
    0
}

// ------------------------------------------------------------ bitmaps and brushes

/// `LONG SetBitmapBits(HBITMAP, DWORD cb, const VOID *)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetBitmapBits(bitmap: SPtr, cb: u32, bits: Ptr) -> i32 {
    if wide(bits) == 0 {
        return 0;
    }
    quiet(NOTHING, || dc(x::SET_BITMAP_BITS, &[wide_s(bitmap), u64::from(cb), wide(bits)])) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetBitmapDimensionEx(bitmap: SPtr, w: i32, h: i32, old: Ptr) -> u32 {
    quiet(NOTHING, || dc(x::BITMAP_DIMENSION, &[wide_s(bitmap), 1, s(w), s(h), wide(old)])) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetBitmapDimensionEx(bitmap: SPtr, out: Ptr) -> u32 {
    if wide(out) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    quiet(NOTHING, || dc(x::BITMAP_DIMENSION, &[wide_s(bitmap), 0, 0, 0, wide(out)])) as u32
}

/// `HBITMAP CreateBitmapIndirect(const BITMAP *)`: CreateBitmap of the
/// structure's fields. A row of `bmBits` is as long as CreateBitmap has it,
/// a multiple of two bytes, whatever `bmWidthBytes` says (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CreateBitmapIndirect(bitmap: Ptr) -> u64 {
    let b = GuestPtr::<Bitmap>::new(wide(bitmap)).read();
    crate::CreateBitmap(b.width, b.height, u32::from(b.planes), u32::from(b.bits_pixel), b.bits)
}

/// `HBITMAP CreateDiscardableBitmap(HDC, int, int)`: CreateCompatibleBitmap;
/// no bitmap is discarded here.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDiscardableBitmap(hdc: SPtr, w: i32, h: i32) -> u64 {
    crate::CreateCompatibleBitmap(hdc, w, h)
}

/// `HBRUSH CreateDIBPatternBrushPt(const VOID *packedDib, UINT usage)`: NULL
/// without a DIB, which sets no error (native run 51923981536).
#[unsafe(no_mangle)]
pub extern "system" fn CreateDIBPatternBrushPt(dib: Ptr, usage: u32) -> u64 {
    if wide(dib) == 0 {
        return 0;
    }
    crate::touch(wide(dib));
    dc(x::DIB_PATTERN, &[wide(dib), 0, u64::from(usage)])
}

/// `HBRUSH CreateDIBPatternBrush(HGLOBAL packedDib, UINT usage)`: the
/// brush of the memory object's DIB.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDIBPatternBrush(dib: SPtr, usage: u32) -> u64 {
    let (Some(lock), Some(unlock)) = (kernel32("GlobalLock"), kernel32("GlobalUnlock")) else { return 0 };
    let at = ptr::call1(lock, wide_s(dib));
    if at == 0 {
        return 0;
    }
    let brush = CreateDIBPatternBrushPt(narrow(at), usage);
    let error = ptr::last_error();
    ptr::call1(unlock, wide_s(dib));
    ptr::set_last_error(error);
    brush
}

/// kernel32's export `name`. gdi32 imports ntdll alone; the calls of a
/// program that has a memory object have kernel32 loaded.
fn kernel32(name: &str) -> Option<u64> {
    const NAME: [u16; 12] = {
        let b = b"kernel32.dll";
        let mut w = [0u16; 12];
        let mut i = 0;
        while i < 12 {
            w[i] = b[i] as u16;
            i += 1;
        }
        w
    };
    let mut us = nt_types::abi::UnicodeString::counted(BuffPtr::of(&NAME), NAME.len());
    let (mut module, mut addr) = (0u64, 0u64);
    let mut st = k::LdrLoadDll(0, 0, ptr::addr_of(&mut us), ptr::addr_of(&mut module));
    if st == 0 {
        let mut a = AnsiString {
            length: name.len() as u16,
            maximum_length: name.len() as u16,
            buffer: BuffPtr::of(name.as_bytes()),
        };
        st = k::LdrGetProcedureAddress(module, ptr::addr_of(&mut a), 0, ptr::addr_of(&mut addr));
    }
    if st != 0 {
        ptr::set_last_error(k::RtlNtStatusToDosError(st));
    }
    (st == 0 && addr != 0).then_some(addr)
}

/// `BOOL PlgBlt(HDC, const POINT *corners, HDC, int, int, int, int,
/// HBITMAP mask, int, int)`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn PlgBlt(
    dst: SPtr,
    points: Ptr,
    src: SPtr,
    sx: i32,
    sy: i32,
    w: i32,
    h: i32,
    mask: SPtr,
    mx: i32,
    my: i32,
) -> u32 {
    let args = [wide_s(dst), wide(points), wide_s(src), s(sx), s(sy), s(w), s(h), wide_s(mask), s(mx), s(my)];
    dc(x::PLG_BLT, &args) as u32
}

// ------------------------------------------------------------ information contexts

/// `HDC CreateICW(LPCWSTR driver, LPCWSTR device, LPCWSTR, const DEVMODEW
/// *)`: a DC of the display that answers what CreateDCW's does; drawing on it
/// shows nothing (Learn: it is for information only).
#[unsafe(no_mangle)]
pub extern "system" fn CreateICW(driver: Ptr, device: Ptr, _port: Ptr, _mode: Ptr) -> u64 {
    dc(d::DISPLAY_DC, &[wide(driver), wide(device), 1])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateICA(driver: Ptr, device: Ptr, _port: Ptr, _mode: Ptr) -> u64 {
    let of = |name: Ptr| match wide(name) {
        0 => Some(None),
        a => crate::text::widen(a, ptr::strlen(a) as i32 + 1).map(|(b, _)| Some(b)),
    };
    let (Some(driver), Some(device)) = (of(driver), of(device)) else {
        return u64::from(fail(8));
    };
    let at = |b: &Option<k::HeapBlock>| b.as_ref().map_or(0, k::HeapBlock::addr);
    dc(d::DISPLAY_DC, &[at(&driver), at(&device), 1])
}
