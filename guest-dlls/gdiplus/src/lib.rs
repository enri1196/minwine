//! Our gdiplus.dll (M9 Task 46, D744, D746): the flat-API functions
//! SumatraPDF 3.6.1's scripted runs reach (D744's 35, D746's caption and
//! close-button set), with GDI+ 1.0's semantics as
//! Microsoft Learn gives them and minwine's readings where it is silent
//! (D744 lists them as inferred).
//!
//! - Start-up, `GdipAlloc`/`GdipFree` and the objects' bookkeeping are
//!   here and in `objects.rs`: each object is a process-heap block.
//! - `draw.rs` sends fills, lines and strings to the host's drawing
//!   (`crates/gdiplus`) through the GDI bridge's `GP_*` selectors.
//! - `codec.rs` copies an HBITMAP, lists the PNG encoder and saves a bitmap
//!   as PNG (encoded by the host, written here through kernelbase).
//!
//! Every other gdiplus export is absent (D54, D735).

#![no_std]
#![allow(non_snake_case)]

mod codec;
mod draw;
mod imports;
mod objects;
mod ptr;

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use nt_types::{Ptr, SPtr};

use nt_types::abi::{GdiplusStartupInput, GdiplusStartupOutput, LogFontA, LogFontW};
use nt_types::window::{self as op, GpTarget};
use nt_types::{RawCall, Sysno};

use guest_common::field;
use imports::HeapBlock;
use objects::{Brush, Font, Format, Graphics, Image, Pen};
use objects::{TAG_BRUSH, TAG_FONT, TAG_FORMAT, TAG_GRAPHICS, TAG_IMAGE, TAG_PEN};
use ptr::GuestPtr;

guest_common::dll_entry!();

/// GDI+'s `Status` values (Learn, `Status`).
pub(crate) mod status {
    pub const OK: u32 = 0;
    pub const GENERIC_ERROR: u32 = 1;
    pub const INVALID_PARAMETER: u32 = 2;
    pub const OUT_OF_MEMORY: u32 = 3;
    pub const NOT_IMPLEMENTED: u32 = 6;
    pub const WIN32_ERROR: u32 = 7;
    pub const UNKNOWN_IMAGE_FORMAT: u32 = 13;
    pub const UNSUPPORTED_GDIPLUS_VERSION: u32 = 17;
    pub const GDIPLUS_NOT_INITIALIZED: u32 = 18;
}
use status::*;

/// `Unit` (Learn).
const UNIT_WORLD: u32 = 0;
const UNIT_DISPLAY: u32 = 1;
const UNIT_PIXEL: u32 = 2;
const UNIT_POINT: u32 = 3;
const UNIT_INCH: u32 = 4;
const UNIT_DOCUMENT: u32 = 5;
const UNIT_MILLIMETER: u32 = 6;
const LOGPIXELSX: i32 = 88;
/// The resolution of a bitmap's graphics (D744: the display's).
const BITMAP_DPI: f32 = 96.0;

/// Start-ups not yet shut down.
static STARTS: AtomicU32 = AtomicU32::new(0);
/// GDI+'s generic default string format, made at its first request.
static GENERIC: AtomicU64 = AtomicU64::new(0);

/// The limits logged once per process.
static LOGGED: guest_common::log::Once = guest_common::log::Once::new();

/// Log a limit's line (D66) the first time `flag` is asked for.
pub(crate) fn limit(flag: u64, text: &[u8]) {
    LOGGED.log(flag, &[b"gdiplus: ", text]);
}

pub(crate) fn started() -> bool {
    STARTS.load(Ordering::Acquire) != 0
}

/// One GDI bridge call: the value and the Win32 error (0 for none).
pub(crate) fn bridge(args: &[u64]) -> (u64, u32) {
    let mut request = op::WindowCall::default();
    request.args[..args.len()].copy_from_slice(args);
    let mut result = op::WindowResult::default();
    let st = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::GDI_DC), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    if st != nt_types::NtStatus::SUCCESS {
        return (0, 998);
    }
    (result.value, result.error)
}

/// A bridge error as a Status (D744: a refused layout `NotImplemented`, a
/// bad argument or guest buffer `InvalidParameter`, the rest
/// `GenericError`).
pub(crate) fn status_of(error: u32) -> u32 {
    match error {
        0 => OK,
        120 => NOT_IMPLEMENTED,
        87 | 998 => INVALID_PARAMETER,
        8 | 14 => OUT_OF_MEMORY,
        _ => GENERIC_ERROR,
    }
}

/// Write a new object's address to `out`.
pub(crate) fn give(out: u64, obj: Option<u64>) -> u32 {
    match obj {
        Some(p) => {
            ptr::store_ptr(out, p);
            OK
        }
        None => OUT_OF_MEMORY,
    }
}

// ------------------------------------------------------------ start-up

/// `NotificationHook` (Learn, `GdiplusStartupOutput`): minwine runs no
/// background thread, so there is nothing to hook; the token is nonzero.
extern "system" fn notification_hook(token: SPtr) -> u32 {
    let token = nt_types::wide_s(token);
    if token == 0 {
        return INVALID_PARAMETER;
    }
    ptr::store_ptr(token, 1);
    OK
}

/// `NotificationUnhook`: nothing to undo.
extern "system" fn notification_unhook(_token: SPtr) {}

#[unsafe(no_mangle)]
pub extern "system" fn GdiplusStartup(token: SPtr, input: Ptr, output: Ptr) -> u32 {
    let token = nt_types::wide_s(token);
    let input = nt_types::wide(input);
    let output = nt_types::wide(output);
    if token == 0 || input == 0 {
        return INVALID_PARAMETER;
    }
    let i: GdiplusStartupInput = GuestPtr::new(input).read();
    if i.gdiplus_version != 1 && i.gdiplus_version != 2 {
        return UNSUPPORTED_GDIPLUS_VERSION;
    }
    if i.suppress_background_thread != 0 && output == 0 {
        return INVALID_PARAMETER;
    }
    if output != 0 {
        GuestPtr::<GdiplusStartupOutput>::new(output).write(GdiplusStartupOutput {
            notification_hook: nt_types::narrow(ptr::fn_addr(notification_hook as *const ())),
            notification_unhook: nt_types::narrow(ptr::fn_addr(notification_unhook as *const ())),
        });
    }
    let n = STARTS.fetch_add(1, Ordering::AcqRel) + 1;
    ptr::store_ptr(token, u64::from(n));
    OK
}

#[unsafe(no_mangle)]
pub extern "system" fn GdiplusShutdown(_token: SPtr) {
    let _ = STARTS.try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipAlloc(size: Ptr) -> u64 {
    let size = nt_types::wide(size);
    if !started() {
        return 0;
    }
    HeapBlock::new(size.max(1)).map_or(0, HeapBlock::into_raw)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFree(p: Ptr) {
    let p = nt_types::wide(p);
    drop(HeapBlock::from_raw(p));
}

// ------------------------------------------------------------ bitmaps

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateBitmapFromScan0(
    width: i32,
    height: i32,
    stride: i32,
    format: u32,
    scan0: Ptr,
    bitmap: Ptr,
) -> u32 {
    let scan0 = nt_types::wide(scan0);
    let bitmap = nt_types::wide(bitmap);
    if bitmap == 0 || width <= 0 || height <= 0 {
        return INVALID_PARAMETER;
    }
    if !started() {
        return GDIPLUS_NOT_INITIALIZED;
    }
    let Some(bpp) = format_bytes(format) else {
        limit(
            1,
            b"limit gdiplus-pixel-formats: GdipCreateBitmapFromScan0 takes 24bppRGB and the 32 bpp formats only (D744)",
        );
        return NOT_IMPLEMENTED;
    };
    let row = i64::from(width) * i64::from(bpp);
    let (stride, scan0, owned) = if scan0 == 0 {
        let stride = (row + 3) / 4 * 4;
        let Some(size) = u64::try_from(stride * i64::from(height)).ok().filter(|&s| s <= 1 << 31) else {
            return OUT_OF_MEMORY;
        };
        let Some(b) = HeapBlock::new_zeroed(size) else { return OUT_OF_MEMORY };
        let at = b.into_raw();
        (stride, at, at)
    } else {
        let s = i64::from(stride);
        if s == 0 || s % 4 != 0 || s.abs() < row {
            return INVALID_PARAMETER;
        }
        (s, scan0, 0)
    };
    let img = Image { tag: TAG_IMAGE, format, width: width as u32, height: height as u32, stride, scan0, owned };
    let r = give(bitmap, objects::create(img));
    if r != OK && owned != 0 {
        drop(HeapBlock::from_raw(owned));
    }
    r
}

/// The bytes per pixel of the formats minwine's bitmaps take (D744).
pub(crate) fn format_bytes(format: u32) -> Option<u32> {
    match format {
        0x0002_1808 => Some(3),
        0x0002_2009 | 0x0026_200A | 0x000E_200B => Some(4),
        _ => None,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDisposeImage(image: Ptr) -> u32 {
    let image = nt_types::wide(image);
    let Some(p) = objects::get::<Image>(image, TAG_IMAGE) else { return INVALID_PARAMETER };
    let owned = field!(p, Image.owned).read();
    if owned != 0 {
        drop(HeapBlock::from_raw(owned));
    }
    objects::destroy(image);
    OK
}

// ------------------------------------------------------------ graphics

fn new_graphics(target: GpTarget, dpi: f32, out: u64) -> u32 {
    // The world transform starts as the identity (D746, inferred).
    let target = GpTarget { m11: 1.0, m12: 0.0, m21: 0.0, m22: 1.0, dx: 0.0, dy: 0.0, ..target };
    let g = Graphics { tag: TAG_GRAPHICS, unit: UNIT_DISPLAY, dpi, quality: 0, target };
    give(out, objects::create(g))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetImageGraphicsContext(image: Ptr, graphics: Ptr) -> u32 {
    let image = nt_types::wide(image);
    let graphics = nt_types::wide(graphics);
    if graphics == 0 {
        return INVALID_PARAMETER;
    }
    let Some(p) = objects::get::<Image>(image, TAG_IMAGE) else { return INVALID_PARAMETER };
    let i = p.read();
    let t = GpTarget {
        bits: i.scan0,
        stride: i.stride,
        width: i.width,
        height: i.height,
        format: i.format,
        scale: 1.0,
        ..GpTarget::default()
    };
    new_graphics(t, BITMAP_DPI, graphics)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateFromHDC(hdc: SPtr, graphics: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let graphics = nt_types::wide(graphics);
    if graphics == 0 {
        return INVALID_PARAMETER;
    }
    if hdc == 0 {
        return OUT_OF_MEMORY;
    }
    if !started() {
        return GDIPLUS_NOT_INITIALIZED;
    }
    let dpi = match imports::GetDeviceCaps(hdc, LOGPIXELSX) {
        d if d > 0 => d as f32,
        _ => BITMAP_DPI,
    };
    new_graphics(GpTarget { hdc, scale: 1.0, ..GpTarget::default() }, dpi, graphics)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteGraphics(graphics: Ptr) -> u32 {
    let graphics = nt_types::wide(graphics);
    if objects::get::<Graphics>(graphics, TAG_GRAPHICS).is_none() {
        return INVALID_PARAMETER;
    }
    objects::destroy(graphics);
    OK
}

/// Set one of a graphics' modes to `v` when `ok(v)`.
fn set_mode(graphics: u64, v: i32, ok: bool, set: impl FnOnce(&mut Graphics, u32)) -> u32 {
    let Some(p) = objects::get::<Graphics>(graphics, TAG_GRAPHICS) else { return INVALID_PARAMETER };
    if !ok {
        return INVALID_PARAMETER;
    }
    let mut g = p.read();
    set(&mut g, v as u32);
    p.write(g);
    OK
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetSmoothingMode(graphics: Ptr, mode: i32) -> u32 {
    let graphics = nt_types::wide(graphics);
    set_mode(graphics, mode, (0..=5).contains(&mode), |g, v| g.target.smoothing = v)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetCompositingMode(graphics: Ptr, mode: i32) -> u32 {
    let graphics = nt_types::wide(graphics);
    set_mode(graphics, mode, (0..=1).contains(&mode), |g, v| g.target.compositing = v)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetCompositingQuality(graphics: Ptr, quality: i32) -> u32 {
    let graphics = nt_types::wide(graphics);
    set_mode(graphics, quality, (0..=4).contains(&quality), |g, v| {
        if v == 3 {
            limit(2, b"limit gdiplus-gamma: CompositingQualityGammaCorrected blends without gamma (D744)");
        }
        g.quality = v;
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetTextRenderingHint(graphics: Ptr, hint: i32) -> u32 {
    let graphics = nt_types::wide(graphics);
    set_mode(graphics, hint, (0..=5).contains(&hint), |g, v| g.target.text_hint = v)
}

/// Device pixels per unit `unit` at `dpi`; `None` for UnitWorld.
pub(crate) fn unit_scale(unit: u32, dpi: f32) -> Option<f32> {
    match unit {
        UNIT_DISPLAY | UNIT_PIXEL => Some(1.0),
        UNIT_POINT => Some(dpi / 72.0),
        UNIT_INCH => Some(dpi),
        UNIT_DOCUMENT => Some(dpi / 300.0),
        UNIT_MILLIMETER => Some(dpi / 25.4),
        _ => None,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetPageUnit(graphics: Ptr, unit: i32) -> u32 {
    let graphics = nt_types::wide(graphics);
    set_mode(graphics, unit, (1..=6).contains(&unit), |g, v| {
        g.unit = v;
        g.target.scale = unit_scale(v, g.dpi).unwrap_or(1.0);
    })
}

// ------------------------------------------------------------ world transforms

/// `a` then `b`, as GDI+'s row-vector matrices (m11, m12, m21, m22, dx,
/// dy).
fn then(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

/// Multiply a graphics' world transform by `n` (D746): `order`
/// MatrixOrderPrepend (0) puts `n` on the left (applied first),
/// MatrixOrderAppend (1) on the right (Learn, `MatrixOrder`). Another
/// order, or a factor or result that is not a finite REAL, is
/// `InvalidParameter` and changes nothing (inferred).
fn multiply_world(graphics: u64, n: [f32; 6], order: u32) -> u32 {
    let Some(p) = objects::get::<Graphics>(graphics, TAG_GRAPHICS) else { return INVALID_PARAMETER };
    if order > 1 || n.iter().any(|v| !v.is_finite()) {
        return INVALID_PARAMETER;
    }
    let mut g = p.read();
    let t = &g.target;
    let w = [t.m11, t.m12, t.m21, t.m22, t.dx, t.dy].map(f64::from);
    let n = n.map(f64::from);
    let r = if order == 0 { then(n, w) } else { then(w, n) }.map(|v| v as f32);
    if r.iter().any(|v| !v.is_finite()) {
        return INVALID_PARAMETER;
    }
    let t = &mut g.target;
    [t.m11, t.m12, t.m21, t.m22, t.dx, t.dy] = r;
    p.write(g);
    OK
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipScaleWorldTransform(graphics: Ptr, sx: f32, sy: f32, order: u32) -> u32 {
    let graphics = nt_types::wide(graphics);
    multiply_world(graphics, [sx, 0.0, 0.0, sy, 0.0, 0.0], order)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipTranslateWorldTransform(graphics: Ptr, dx: f32, dy: f32, order: u32) -> u32 {
    let graphics = nt_types::wide(graphics);
    multiply_world(graphics, [1.0, 0.0, 0.0, 1.0, dx, dy], order)
}

// ------------------------------------------------------------ brushes and pens

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateSolidFill(argb: u32, brush: Ptr) -> u32 {
    let brush = nt_types::wide(brush);
    if brush == 0 {
        return INVALID_PARAMETER;
    }
    if !started() {
        return GDIPLUS_NOT_INITIALIZED;
    }
    give(brush, objects::create(Brush { tag: TAG_BRUSH, argb }))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetSolidFillColor(brush: Ptr, argb: u32) -> u32 {
    let brush = nt_types::wide(brush);
    let Some(p) = objects::get::<Brush>(brush, TAG_BRUSH) else { return INVALID_PARAMETER };
    field!(p, Brush.argb).write(argb);
    OK
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteBrush(brush: Ptr) -> u32 {
    let brush = nt_types::wide(brush);
    if objects::get::<Brush>(brush, TAG_BRUSH).is_none() {
        return INVALID_PARAMETER;
    }
    objects::destroy(brush);
    OK
}

/// A new pen of `argb`, `width` and `unit` at `pen` (D744, D746).
fn new_pen(argb: u32, width: f32, unit: u32, pen: u64) -> u32 {
    if !matches!(unit, UNIT_WORLD | UNIT_PIXEL | UNIT_POINT | UNIT_INCH | UNIT_DOCUMENT | UNIT_MILLIMETER)
        || width.is_nan()
        || width < 0.0
    {
        return INVALID_PARAMETER;
    }
    if !started() {
        return GDIPLUS_NOT_INITIALIZED;
    }
    give(pen, objects::create(Pen { tag: TAG_PEN, argb, width, unit }))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreatePen1(argb: u32, width: f32, unit: u32, pen: Ptr) -> u32 {
    let pen = nt_types::wide(pen);
    if pen == 0 {
        return INVALID_PARAMETER;
    }
    new_pen(argb, width, unit, pen)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreatePen2(brush: Ptr, width: f32, unit: u32, pen: Ptr) -> u32 {
    let brush = nt_types::wide(brush);
    let pen = nt_types::wide(pen);
    if pen == 0 {
        return INVALID_PARAMETER;
    }
    let Some(b) = objects::get::<Brush>(brush, TAG_BRUSH) else { return INVALID_PARAMETER };
    new_pen(field!(b, Brush.argb).read(), width, unit, pen)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeletePen(pen: Ptr) -> u32 {
    let pen = nt_types::wide(pen);
    if objects::get::<Pen>(pen, TAG_PEN).is_none() {
        return INVALID_PARAMETER;
    }
    objects::destroy(pen);
    OK
}

// ------------------------------------------------------------ fonts

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateFontFromLogfontA(_hdc: SPtr, logfont: Ptr, font: Ptr) -> u32 {
    let logfont = nt_types::wide(logfont);
    let font = nt_types::wide(font);
    if logfont == 0 || font == 0 {
        return INVALID_PARAMETER;
    }
    if !started() {
        return GDIPLUS_NOT_INITIALIZED;
    }
    let a: LogFontA = GuestPtr::new(logfont).read();
    let mut w = LogFontW {
        height: a.height,
        width: a.width,
        escapement: a.escapement,
        orientation: a.orientation,
        weight: a.weight,
        italic: a.italic,
        underline: a.underline,
        strike_out: a.strike_out,
        char_set: a.char_set,
        out_precision: a.out_precision,
        clip_precision: a.clip_precision,
        quality: a.quality,
        pitch_and_family: a.pitch_and_family,
        face_name: [0; 32],
    };
    let mut face = a.face_name;
    face[31] = 0;
    let n = face.iter().position(|&c| c == 0).unwrap_or(31) as u32;
    let mut units = [0u16; 32];
    let mut written = 0u32;
    if n != 0 {
        imports::RtlMultiByteToUnicodeN(
            ptr::addr_of(&mut units),
            62,
            ptr::addr_of(&mut written),
            ptr::addr_of(&mut face),
            n,
        );
    }
    let k = ((written / 2) as usize).min(31);
    w.face_name[..k].copy_from_slice(&units[..k]);
    give(font, objects::create(Font { tag: TAG_FONT, _pad: 0, logfont: w }))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteFont(font: Ptr) -> u32 {
    let font = nt_types::wide(font);
    if objects::get::<Font>(font, TAG_FONT).is_none() {
        return INVALID_PARAMETER;
    }
    objects::destroy(font);
    OK
}

// ------------------------------------------------------------ string formats

/// GDI+'s generic default format (Learn, `StringFormat::GenericDefault`):
/// no flags, Near and Near, trimming Character.
const GENERIC_DEFAULT: Format = Format { tag: TAG_FORMAT, flags: 0, align: 0, line_align: 0, trimming: 1, generic: 1 };

#[unsafe(no_mangle)]
pub extern "system" fn GdipStringFormatGetGenericDefault(format: Ptr) -> u32 {
    let format = nt_types::wide(format);
    if format == 0 {
        return INVALID_PARAMETER;
    }
    if !started() {
        return GDIPLUS_NOT_INITIALIZED;
    }
    let mut p = GENERIC.load(Ordering::Acquire);
    if p == 0 {
        let Some(new) = objects::create(GENERIC_DEFAULT) else { return OUT_OF_MEMORY };
        p = match GENERIC.compare_exchange(0, new, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => new,
            Err(other) => {
                objects::destroy(new);
                other
            }
        };
    }
    ptr::store_ptr(format, p);
    OK
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCloneStringFormat(format: Ptr, out: Ptr) -> u32 {
    let format = nt_types::wide(format);
    let out = nt_types::wide(out);
    if out == 0 {
        return INVALID_PARAMETER;
    }
    let Some(p) = objects::get::<Format>(format, TAG_FORMAT) else { return INVALID_PARAMETER };
    let mut f = p.read();
    f.generic = 0;
    give(out, objects::create(f))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteStringFormat(format: Ptr) -> u32 {
    let format = nt_types::wide(format);
    let Some(p) = objects::get::<Format>(format, TAG_FORMAT) else { return INVALID_PARAMETER };
    if field!(p, Format.generic).read() == 0 {
        objects::destroy(format);
    }
    OK
}

/// Set one of a format's settings to `v` when `ok`.
fn set_format(format: u64, ok: bool, set: impl FnOnce(&mut Format)) -> u32 {
    let Some(p) = objects::get::<Format>(format, TAG_FORMAT) else { return INVALID_PARAMETER };
    if !ok {
        return INVALID_PARAMETER;
    }
    let mut f = p.read();
    set(&mut f);
    p.write(f);
    OK
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetStringFormatFlags(format: Ptr, flags: i32) -> u32 {
    let format = nt_types::wide(format);
    set_format(format, true, |f| f.flags = flags as u32)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetStringFormatAlign(format: Ptr, align: i32) -> u32 {
    let format = nt_types::wide(format);
    set_format(format, (0..=2).contains(&align), |f| f.align = align as u32)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetStringFormatLineAlign(format: Ptr, align: i32) -> u32 {
    let format = nt_types::wide(format);
    set_format(format, (0..=2).contains(&align), |f| f.line_align = align as u32)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetStringFormatTrimming(format: Ptr, trimming: i32) -> u32 {
    let format = nt_types::wide(format);
    set_format(format, (0..=5).contains(&trimming), |f| f.trimming = trimming as u32)
}
