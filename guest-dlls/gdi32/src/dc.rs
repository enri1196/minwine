//! A DC's state, mapping and clipping, regions, pens and brushes, lines
//! and shapes, pixels, colour tables, alpha blending, palettes and the
//! display DC (D438): the host does the work behind bridge operation
//! GDI_DC. Structures a function only reads (RECT, LOGBRUSH) are read here,
//! so a bad pointer faults in the caller as on Windows.

use crate::ptr::GuestPtr;
use crate::{call, ptr, s};
use nt_types::abi::{LogBrush, Rect};
use nt_types::window::{self as op, gdi_dc as d};
use nt_types::{Ptr, SPtr};

const CLR_INVALID: u32 = 0xFFFF_FFFF;
const GDI_ERROR: u32 = 0xFFFF_FFFF;

fn dc(selector: u64, args: &[u64]) -> u64 {
    let mut a = [0u64; 12];
    a[0] = selector;
    a[1..=args.len()].copy_from_slice(args);
    call(op::GDI_DC, &a[..=args.len()])
}

/// A selector whose value carries [`d::OK`]: `None` on failure.
fn dc_ok(selector: u64, args: &[u64]) -> Option<u32> {
    let v = dc(selector, args);
    (v & d::OK != 0).then_some(v as u32)
}

fn state(hdc: u64, which: u64, set: Option<u32>) -> Option<u32> {
    dc_ok(d::STATE, &[hdc, which, u64::from(set.is_some()), u64::from(set.unwrap_or(0))])
}

fn point(hdc: u64, which: u64, x: i32, y: i32, out: u64) -> u32 {
    dc(d::POINT, &[hdc, which, s(x), s(y), out]) as u32
}

fn rect(at: u64) -> [i32; 4] {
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
    dc(d::COMBINE, &[dst, a, b, s(mode)]) as i32
}

/// `BOOL PtInRegion(HRGN hrgn, int x, int y)` (D905): whether the region
/// holds the pixel at `x`, `y`, asked as the region's intersection with
/// that pixel's one-pixel rectangle (a region's right and bottom edges are
/// outside it, as CombineRgn has them). A handle that is no region is
/// FALSE. The last error is left as it was, whatever the answer
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn PtInRegion(hrgn: SPtr, x: i32, y: i32) -> u32 {
    let hrgn = nt_types::wide_s(hrgn);
    let (Some(r), Some(b)) = (x.checked_add(1), y.checked_add(1)) else { return 0 };
    let saved = ptr::last_error();
    let pixel = crate::CreateRectRgn(x, y, r, b);
    let inside = pixel != 0
        && matches!(
            CombineRgn(nt_types::narrow(pixel), nt_types::narrow(hrgn), nt_types::narrow(pixel), RGN_AND),
            SIMPLEREGION | COMPLEXREGION
        );
    if pixel != 0 {
        crate::DeleteObject(nt_types::narrow(pixel));
    }
    ptr::set_last_error(saved);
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
    dc(d::SELECT_CLIP, &[hdc, hrgn, s(mode)]) as i32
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

// ------------------------------------------------------------ pens and brushes

#[unsafe(no_mangle)]
pub extern "system" fn CreatePen(style: i32, width: i32, color: u32) -> u64 {
    dc(d::PEN, &[u64::from(style as u32), s(width), u64::from(color)])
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
/// pattern or null brush; the DIB pattern styles are not there (NULL, as for
/// a style that does not exist).
#[unsafe(no_mangle)]
pub extern "system" fn CreateBrushIndirect(brush: Ptr) -> u64 {
    const BS_SOLID: u32 = 0;
    const BS_NULL: u32 = 1;
    const BS_HATCHED: u32 = 2;
    const BS_PATTERN: u32 = 3;
    const NULL_BRUSH: i32 = 5;
    let lb = GuestPtr::<LogBrush>::new(nt_types::wide(brush)).read();
    match lb.style {
        BS_SOLID => crate::CreateSolidBrush(lb.color),
        BS_NULL => crate::GetStockObject(NULL_BRUSH),
        BS_HATCHED => CreateHatchBrush(lb.hatch as i32, lb.color),
        BS_PATTERN => CreatePatternBrush(lb.hatch as SPtr),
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
