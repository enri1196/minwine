//! Our gdiplus.dll (M9 Task 46, D744, D746): the flat-API functions
//! SumatraPDF 3.6.1's scripted runs reach (D744's 35, D746's caption and
//! close-button set), with GDI+ 1.0's semantics as
//! Microsoft Learn gives them and minwine's readings where it is silent
//! (D744 lists them as inferred).
//!
//! - Start-up, `GdipAlloc`/`GdipFree` and the objects' functions are here;
//!   `objects.rs` has the objects, each a process-heap block, and [`Gp`], the
//!   program's pointer to one (D1356).
//! - `draw.rs` sends fills, lines and strings to the host's drawing
//!   (`crates/gdiplus`) through `bridge.rs`, the GDI bridge's `GP_*`
//!   selectors.
//! - `codec.rs` copies an HBITMAP, lists the PNG encoder and saves a bitmap
//!   as PNG (encoded by the host, written here through kernelbase).
//!
//! Every other gdiplus export is absent (D54, D735).

#![no_std]
#![allow(non_snake_case)]

mod bridge;
mod codec;
mod draw;
mod handle;
mod imports;
mod objects;
mod ptr;
mod status;

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::atomic::Atomic;
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{GdiplusStartupInput, GdiplusStartupOutput, LogFontA, LogFontW};
use nt_types::window::GpTarget;

use handle::HDc;
use imports::HeapBlock;
use objects::{Argb, Block, Brush, Font, Format, Gp, Graphics, Image, Pen, PixelFormat, Unit};
use ptr::{GuestPtr, start_of_mut};
use status::Status;

guest_common::dll_entry!();

const LOGPIXELSX: i32 = 88;
/// The resolution of a bitmap's graphics (D744: the display's).
const BITMAP_DPI: f32 = 96.0;

/// Start-ups not yet shut down.
static STARTS: AtomicU32 = AtomicU32::new(0);
/// GDI+'s generic default string format, made at its first request.
static GENERIC: Atomic<GuestPtr<Block<Format>>> = Atomic::zero();

/// The limits logged once per process.
static LOGGED: guest_common::log::Once = guest_common::log::Once::new();
const LIMIT_FORMATS: u64 = 1;
const LIMIT_GAMMA: u64 = 2;

/// Log a limit's line (D66) the first time `flag` is asked for.
fn limit(flag: u64, text: &[u8]) {
    LOGGED.log(flag, &[b"gdiplus: ", text]);
}

fn started() -> bool {
    STARTS.load(Ordering::Acquire) != 0
}

/// What creates an object needs GDI+ to be started.
pub(crate) fn need_start() -> Result<(), Status> {
    if started() { Ok(()) } else { Err(Status::GdiplusNotInitialized) }
}

/// A setting's value, which is one of `0..=last`.
fn up_to(last: u32, value: u32) -> Result<u32, Status> {
    if value <= last { Ok(value) } else { Err(Status::InvalidParameter) }
}

// ------------------------------------------------------------ start-up

/// `NotificationHook` (Learn, `GdiplusStartupOutput`): minwine runs no
/// background thread, so there is nothing to hook; the token is nonzero.
extern "system" fn notification_hook(token: GuestPtr<Ptr>) -> Status {
    if token.is_null() {
        return Status::InvalidParameter;
    }
    token.write(1);
    Status::Ok
}

/// `NotificationUnhook`: nothing to undo.
extern "system" fn notification_unhook(_token: Ptr) {}

#[unsafe(no_mangle)]
pub extern "system" fn GdiplusStartup(
    token: GuestPtr<Ptr>,
    input: GuestPtr<GdiplusStartupInput>,
    output: GuestPtr<GdiplusStartupOutput>,
) -> Status {
    if token.is_null() || input.is_null() {
        return Status::InvalidParameter;
    }
    let input = input.read();
    if input.gdiplus_version != 1 && input.gdiplus_version != 2 {
        return Status::UnsupportedGdiplusVersion;
    }
    if input.suppress_background_thread != 0 && output.is_null() {
        return Status::InvalidParameter;
    }
    if !output.is_null() {
        output.write(GdiplusStartupOutput {
            notification_hook: nt_types::narrow(ptr::fn_addr(notification_hook as *const ())),
            notification_unhook: nt_types::narrow(ptr::fn_addr(notification_unhook as *const ())),
        });
    }
    let n = STARTS.fetch_add(1, Ordering::AcqRel) + 1;
    token.write(n as Ptr);
    Status::Ok
}

#[unsafe(no_mangle)]
pub extern "system" fn GdiplusShutdown(_token: Ptr) {
    let _ = STARTS.try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipAlloc(size: Ptr) -> GuestPtr<u8> {
    if !started() {
        return GuestPtr::null();
    }
    HeapBlock::new(nt_types::wide(size).max(1)).map_or(GuestPtr::null(), |b| GuestPtr::new(b.into_raw()))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFree(block: GuestPtr<u8>) {
    drop(HeapBlock::from_raw(block.addr()));
}

// ------------------------------------------------------------ bitmaps

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateBitmapFromScan0(
    width: i32,
    height: i32,
    stride: i32,
    format: PixelFormat,
    scan0: GuestPtr<u8>,
    bitmap: GuestPtr<Gp<Image>>,
) -> Status {
    Status::of(|| {
        if bitmap.is_null() || width <= 0 || height <= 0 {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        let Some(bytes) = format.bytes() else {
            limit(
                LIMIT_FORMATS,
                b"limit gdiplus-pixel-formats: GdipCreateBitmapFromScan0 takes 24bppRGB and the 32 bpp formats only (D744)",
            );
            return Err(Status::NotImplemented);
        };
        let row = i64::from(width) * i64::from(bytes);
        let (width, height) = (width as u32, height as u32);
        let image = if scan0.is_null() {
            let stride = (row + 3) / 4 * 4;
            let size = stride.checked_mul(i64::from(height)).and_then(|s| u64::try_from(s).ok());
            let size = size.filter(|&s| s <= 1 << 31);
            let rows = size.and_then(HeapBlock::new_zeroed).ok_or(Status::OutOfMemory)?;
            Image::owning(rows, format, width, height, stride)?
        } else {
            let stride = i64::from(stride);
            if stride == 0 || stride % 4 != 0 || stride.abs() < row {
                return Err(Status::InvalidParameter);
            }
            Gp::create(Image { format, width, height, stride, rows: scan0, own: GuestPtr::null() })?
        };
        bitmap.write(image);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDisposeImage(image: Gp<Image>) -> Status {
    Status::of(|| {
        let own = image.get()?.read().own;
        drop(HeapBlock::from_raw(own.addr()));
        image.destroy();
        Ok(())
    })
}

// ------------------------------------------------------------ graphics

impl Graphics {
    /// A graphics that draws into `target`, with the settings a new one has.
    fn over(target: GpTarget, dpi: f32) -> Graphics {
        // The world transform starts as the identity (D746, inferred).
        let target = GpTarget { scale: 1.0, m11: 1.0, m22: 1.0, ..target };
        Graphics { target, dpi, unit: Unit::DISPLAY, quality: 0 }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetImageGraphicsContext(image: Gp<Image>, graphics: GuestPtr<Gp<Graphics>>) -> Status {
    Status::of(|| {
        if graphics.is_null() {
            return Err(Status::InvalidParameter);
        }
        let image = image.get()?.read();
        let target = GpTarget {
            bits: image.rows.addr(),
            stride: image.stride,
            width: image.width,
            height: image.height,
            format: image.format.0,
            ..GpTarget::default()
        };
        graphics.write(Gp::create(Graphics::over(target, BITMAP_DPI))?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateFromHDC(hdc: HDc, graphics: GuestPtr<Gp<Graphics>>) -> Status {
    Status::of(|| {
        if graphics.is_null() {
            return Err(Status::InvalidParameter);
        }
        if hdc.is_null() {
            return Err(Status::OutOfMemory);
        }
        need_start()?;
        let dpi = match imports::GetDeviceCaps(hdc, LOGPIXELSX) {
            d if d > 0 => d as f32,
            _ => BITMAP_DPI,
        };
        graphics.write(Gp::create(Graphics::over(GpTarget { hdc: hdc.wide(), ..GpTarget::default() }, dpi))?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteGraphics(graphics: Gp<Graphics>) -> Status {
    Status::of(|| graphics.get().map(|_| graphics.destroy()))
}

// Each of a graphics' settings is stored by itself, so that a thread that sets
// one never undoes another thread's (D1356).

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetSmoothingMode(graphics: Gp<Graphics>, mode: u32) -> Status {
    Status::of(|| {
        field!(graphics.target()?, GpTarget.smoothing).store(up_to(5, mode)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetCompositingMode(graphics: Gp<Graphics>, mode: u32) -> Status {
    Status::of(|| {
        field!(graphics.target()?, GpTarget.compositing).store(up_to(1, mode)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetCompositingQuality(graphics: Gp<Graphics>, quality: u32) -> Status {
    Status::of(|| {
        field!(graphics.get()?, Graphics.quality).store(up_to(4, quality)?);
        if quality == 3 {
            limit(LIMIT_GAMMA, b"limit gdiplus-gamma: CompositingQualityGammaCorrected blends without gamma (D744)");
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetTextRenderingHint(graphics: Gp<Graphics>, hint: u32) -> Status {
    Status::of(|| {
        field!(graphics.target()?, GpTarget.text_hint).store(up_to(5, hint)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetPageUnit(graphics: Gp<Graphics>, unit: Unit) -> Status {
    Status::of(|| {
        let g = graphics.get()?;
        // World is no page unit.
        let scale = unit.pixels(field!(g, Graphics.dpi).read()).ok_or(Status::InvalidParameter)?;
        field!(g, Graphics.unit).write(unit);
        field!(field!(g, Graphics.target), GpTarget.scale).store(scale);
        Ok(())
    })
}

// ------------------------------------------------------------ world transforms

/// GDI+'s row-vector matrix: m11, m12, m21, m22, dx, dy.
#[derive(Clone, Copy)]
struct Matrix([f64; 6]);

impl Matrix {
    /// This one, then `next`.
    fn then(self, next: Matrix) -> Matrix {
        let (a, b) = (self.0, next.0);
        Matrix([
            a[0] * b[0] + a[1] * b[2],
            a[0] * b[1] + a[1] * b[3],
            a[2] * b[0] + a[3] * b[2],
            a[2] * b[1] + a[3] * b[3],
            a[4] * b[0] + a[5] * b[2] + b[4],
            a[4] * b[1] + a[5] * b[3] + b[5],
        ])
    }
}

/// `MatrixOrder` (Learn).
const PREPEND: u32 = 0;
const APPEND: u32 = 1;

impl Gp<Graphics> {
    /// Multiply the world transform by `m` (D746): Prepend puts `m` on the
    /// left (applied first), Append on the right. Another order, or a factor
    /// or result that is not a finite REAL, is `InvalidParameter` and changes
    /// nothing (inferred).
    fn transform(self, m: [f32; 6], order: u32) -> Result<(), Status> {
        let target = self.target()?;
        if m.iter().any(|v| !v.is_finite()) {
            return Err(Status::InvalidParameter);
        }
        let t = target.read();
        let world = Matrix([t.m11, t.m12, t.m21, t.m22, t.dx, t.dy].map(f64::from));
        let m = Matrix(m.map(f64::from));
        let new = match order {
            PREPEND => m.then(world),
            APPEND => world.then(m),
            _ => return Err(Status::InvalidParameter),
        };
        let new = new.0.map(|v| v as f32);
        if new.iter().any(|v| !v.is_finite()) {
            return Err(Status::InvalidParameter);
        }
        let elements = [
            field!(target, GpTarget.m11),
            field!(target, GpTarget.m12),
            field!(target, GpTarget.m21),
            field!(target, GpTarget.m22),
            field!(target, GpTarget.dx),
            field!(target, GpTarget.dy),
        ];
        for (element, v) in elements.into_iter().zip(new) {
            element.store(v);
        }
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipScaleWorldTransform(graphics: Gp<Graphics>, sx: f32, sy: f32, order: u32) -> Status {
    Status::of(|| graphics.transform([sx, 0.0, 0.0, sy, 0.0, 0.0], order))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipTranslateWorldTransform(graphics: Gp<Graphics>, dx: f32, dy: f32, order: u32) -> Status {
    Status::of(|| graphics.transform([1.0, 0.0, 0.0, 1.0, dx, dy], order))
}

// ------------------------------------------------------------ brushes and pens

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateSolidFill(colour: Argb, brush: GuestPtr<Gp<Brush>>) -> Status {
    Status::of(|| {
        if brush.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        brush.write(Gp::create(Brush { colour })?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetSolidFillColor(brush: Gp<Brush>, colour: Argb) -> Status {
    Status::of(|| {
        brush.get()?.write(Brush { colour });
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteBrush(brush: Gp<Brush>) -> Status {
    Status::of(|| brush.get().map(|_| brush.destroy()))
}

impl Pen {
    /// A new pen object (D744, D746).
    fn create(colour: Argb, width: f32, unit: Unit) -> Result<Gp<Pen>, Status> {
        if !unit.measures_pens() || width.is_nan() || width < 0.0 {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        Gp::create(Pen { colour, width, unit })
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreatePen1(colour: Argb, width: f32, unit: Unit, pen: GuestPtr<Gp<Pen>>) -> Status {
    Status::of(|| {
        if pen.is_null() {
            return Err(Status::InvalidParameter);
        }
        pen.write(Pen::create(colour, width, unit)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreatePen2(brush: Gp<Brush>, width: f32, unit: Unit, pen: GuestPtr<Gp<Pen>>) -> Status {
    Status::of(|| {
        if pen.is_null() {
            return Err(Status::InvalidParameter);
        }
        pen.write(Pen::create(brush.get()?.read().colour, width, unit)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeletePen(pen: Gp<Pen>) -> Status {
    Status::of(|| pen.get().map(|_| pen.destroy()))
}

// ------------------------------------------------------------ fonts

/// An ANSI face name as UTF-16, at most 31 units and a NUL.
fn wide_face(mut face: [u8; 32]) -> [u16; 32] {
    let n = face.iter().position(|&c| c == 0).unwrap_or(31).min(31) as u32;
    let mut units = [0u16; 32];
    let mut written = 0u32;
    if n != 0 {
        imports::RtlMultiByteToUnicodeN(
            start_of_mut(&mut units),
            62,
            GuestPtr::of(&mut written),
            start_of_mut(&mut face),
            n,
        );
    }
    units[((written / 2) as usize).min(31)..].fill(0);
    units
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateFontFromLogfontA(
    _hdc: HDc,
    logfont: GuestPtr<LogFontA>,
    font: GuestPtr<Gp<Font>>,
) -> Status {
    Status::of(|| {
        if logfont.is_null() || font.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        let a = logfont.read();
        let logfont = LogFontW {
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
            face_name: wide_face(a.face_name),
        };
        font.write(Gp::create(Font { logfont })?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteFont(font: Gp<Font>) -> Status {
    Status::of(|| font.get().map(|_| font.destroy()))
}

// ------------------------------------------------------------ string formats

/// The one generic default format, made by the first thread that asks.
fn generic_default() -> Result<Gp<Format>, Status> {
    let there = GENERIC.load();
    if !there.is_null() {
        return Ok(Gp::from_block(there));
    }
    let new = Gp::create(Format::GENERIC)?;
    match GENERIC.compare_exchange(GuestPtr::null(), new.block()) {
        Ok(()) => Ok(new),
        Err(first) => {
            new.destroy();
            Ok(Gp::from_block(first))
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipStringFormatGetGenericDefault(format: GuestPtr<Gp<Format>>) -> Status {
    Status::of(|| {
        if format.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        format.write(generic_default()?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCloneStringFormat(format: Gp<Format>, copy: GuestPtr<Gp<Format>>) -> Status {
    Status::of(|| {
        if copy.is_null() {
            return Err(Status::InvalidParameter);
        }
        copy.write(Gp::create(Format { generic: 0, ..format.get()?.read() })?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteStringFormat(format: Gp<Format>) -> Status {
    Status::of(|| {
        if format.get()?.read().generic == 0 {
            format.destroy();
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetStringFormatFlags(format: Gp<Format>, flags: u32) -> Status {
    Status::of(|| {
        field!(format.get()?, Format.flags).store(flags);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetStringFormatAlign(format: Gp<Format>, align: u32) -> Status {
    Status::of(|| {
        field!(format.get()?, Format.align).store(up_to(2, align)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetStringFormatLineAlign(format: Gp<Format>, align: u32) -> Status {
    Status::of(|| {
        field!(format.get()?, Format.line_align).store(up_to(2, align)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetStringFormatTrimming(format: Gp<Format>, trimming: u32) -> Status {
    Status::of(|| {
        field!(format.get()?, Format.trimming).store(up_to(5, trimming)?);
        Ok(())
    })
}
