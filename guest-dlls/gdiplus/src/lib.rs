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
//! - What Windows Forms calls through System.Drawing (D1623): `region.rs` has
//!   regions, clips and saved settings, `matrix.rs` matrices and the world
//!   transform, `font.rs` families, collections, fonts and string formats, and
//!   `image.rs` pictures, pixels and drawing them, with `attributes.rs`.
//!
//! Every other gdiplus export is absent (D54, D735).

#![no_std]
#![allow(non_snake_case)]

mod attributes;
mod bridge;
mod brush;
mod codec;
mod draw;
mod font;
mod handle;
mod image;
mod imports;
mod matrix;
mod objects;
mod ptr;
mod region;
mod status;

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::atomic::Atomic;
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{GdiplusStartupInput, GdiplusStartupOutput};
use nt_types::window::GpTarget;

use handle::{HBitmap, HDc, Hwnd};
use imports::HeapBlock;
use objects::{Argb, Block, Brush, Format, Gp, Graphics, Image, Pen, PixelFormat, Unit};
use ptr::GuestPtr;
use status::Status;

guest_common::dll_entry!();

const LOGPIXELSX: i32 = 88;
/// The resolution of a bitmap's graphics (D744: the display's).
const BITMAP_DPI: f32 = 96.0;

/// Start-ups not yet shut down.
static STARTS: AtomicU32 = AtomicU32::new(0);
/// GDI+'s generic default string format, made at its first request.
static GENERIC: Atomic<GuestPtr<Block<Format>>> = Atomic::zero();
/// The generic typographic one.
static TYPOGRAPHIC: Atomic<GuestPtr<Block<Format>>> = Atomic::zero();

/// The limits logged once per process.
static LOGGED: guest_common::log::Once = guest_common::log::Once::new();
const LIMIT_FORMATS: u64 = 1;
const LIMIT_GAMMA: u64 = 2;
const LIMIT_DRAWN: u64 = 4;
const LIMIT_FRAMES: u64 = 8;
const LIMIT_WRAP: u64 = 16;
const LIMIT_GRAYS: u64 = 32;
const LIMIT_PENS: u64 = 64;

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
    HeapBlock::new(nt_types::wide(size).max(1)).map_or(GuestPtr::null(), HeapBlock::into_ptr)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFree(block: GuestPtr<u8>) {
    drop(HeapBlock::from_ptr(block));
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
        if !format.is_known() {
            limit(
                LIMIT_FORMATS,
                b"limit gdiplus-pixel-formats: bitmaps of 16 bpp gray, 48, 64 and extended pixel formats are not there (D744, D1623)",
            );
            return Err(Status::NotImplemented);
        }
        let (width, height) = (width as u32, height as u32);
        let image = if scan0.is_null() {
            Image::blank(format, width, height)?
        } else {
            let stride = i64::from(stride);
            let row = (i64::from(width) * i64::from(format.bits()) + 7) / 8;
            if stride == 0 || stride % 4 != 0 || stride.abs() < row {
                return Err(Status::InvalidParameter);
            }
            let image = Gp::create(Image::over(scan0, format, width, height, stride))?;
            image::with_colours(image)?
        };
        bitmap.write(image);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDisposeImage(image: Gp<Image>) -> Status {
    Status::of(|| {
        let Image { own, palette, lock, .. } = image.get()?.read();
        drop(HeapBlock::from_ptr(own));
        drop(HeapBlock::from_ptr(palette));
        drop(HeapBlock::from_ptr(lock.copy));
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
        Graphics {
            target,
            dpi,
            unit: Unit::DISPLAY,
            page_scale: 1.0,
            quality: 0,
            states: 0,
            saved: GuestPtr::null(),
            out: HDc::NULL,
            behind: HBitmap::NULL,
            window: Hwnd::NULL,
            of_window: 0,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetImageGraphicsContext(image: Gp<Image>, graphics: GuestPtr<Gp<Graphics>>) -> Status {
    Status::of(|| {
        if graphics.is_null() {
            return Err(Status::InvalidParameter);
        }
        let image = image.get()?.read();
        if image.format.is_indexed() {
            // Learn, `Graphics.FromImage`: no graphics on an indexed bitmap.
            return Err(Status::OutOfMemory);
        }
        if !image.format.is_drawn() {
            limit(LIMIT_DRAWN, b"limit gdiplus-drawn-formats: a graphics on a bitmap of 16 bpp is not there (D1623)");
            return Err(Status::NotImplemented);
        }
        let target = GpTarget {
            bits: bridge::slot(image.rows),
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
        graphics.write(Gp::create(Graphics::on(hdc))?);
        Ok(())
    })
}

impl Graphics {
    /// A graphics that draws into a device context.
    fn on(hdc: HDc) -> Graphics {
        let dpi = match imports::GetDeviceCaps(hdc, LOGPIXELSX) {
            d if d > 0 => d as f32,
            _ => BITMAP_DPI,
        };
        Graphics::over(GpTarget { hdc: hdc.wide(), ..GpTarget::default() }, dpi)
    }
}

/// A graphics on a window's client area, or on the screen without one.
#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateFromHWND(window: Hwnd, graphics: GuestPtr<Gp<Graphics>>) -> Status {
    Status::of(|| {
        if graphics.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        let hdc = imports::GetDC(window);
        if hdc.is_null() {
            return Err(Status::Win32Error);
        }
        let made = Gp::create(Graphics { window, of_window: 1, ..Graphics::on(hdc) });
        if made.is_err() {
            imports::ReleaseDC(window, hdc);
        }
        graphics.write(made?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteGraphics(graphics: Gp<Graphics>) -> Status {
    Status::of(|| {
        let g = graphics.get()?;
        image::put_away(g)?;
        region::drop_states(g);
        let Graphics { target, window, of_window, .. } = g.read();
        if of_window != 0 {
            imports::ReleaseDC(window, HDc::from_wide(target.hdc));
        }
        graphics.destroy();
        Ok(())
    })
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
        let target = graphics.target()?;
        // World is no page unit.
        let pixels = unit.pixels(field!(g, Graphics.dpi).read()).ok_or(Status::InvalidParameter)?;
        field!(g, Graphics.unit).write(unit);
        field!(target, GpTarget.scale).store(pixels * field!(g, Graphics.page_scale).read());
        Ok(())
    })
}

/// `PageScale`: how much larger a page unit is drawn. It is above zero and at
/// most 1,000,000,032 (Learn, `Graphics.PageScale`).
#[unsafe(no_mangle)]
pub extern "system" fn GdipSetPageScale(graphics: Gp<Graphics>, scale: f32) -> Status {
    Status::of(|| {
        let g = graphics.get()?;
        let target = graphics.target()?;
        if !(scale > 0.0 && scale <= 1_000_000_032.0) {
            return Err(Status::InvalidParameter);
        }
        let Graphics { dpi, unit, .. } = g.read();
        field!(g, Graphics.page_scale).write(scale);
        field!(target, GpTarget.scale).store(unit.pixels(dpi).unwrap_or(1.0) * scale);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetInterpolationMode(graphics: Gp<Graphics>, mode: u32) -> Status {
    Status::of(|| {
        field!(graphics.target()?, GpTarget.interpolation).store(up_to(7, mode)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetPixelOffsetMode(graphics: Gp<Graphics>, mode: u32) -> Status {
    Status::of(|| {
        field!(graphics.target()?, GpTarget.pixel_offset).store(up_to(4, mode)?);
        Ok(())
    })
}

/// A function that gives one of an object's settings.
macro_rules! getters {
    ($($(#[$doc:meta])* $name:ident($object:ty) -> $value:ty = |$o:ident| $body:expr;)*) => {$(
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "system" fn $name(object: $crate::objects::Gp<$object>, out: $crate::ptr::GuestPtr<$value>) -> $crate::status::Status {
            $crate::status::Status::of(|| {
                let $o = object.get()?.read();
                if out.is_null() {
                    return Err($crate::status::Status::InvalidParameter);
                }
                out.write($body);
                Ok(())
            })
        }
    )*};
}
pub(crate) use getters;

getters! {
    GdipGetDpiX(Graphics) -> f32 = |g| g.dpi;
    GdipGetDpiY(Graphics) -> f32 = |g| g.dpi;
    GdipGetPageUnit(Graphics) -> Unit = |g| g.unit;
    GdipGetPageScale(Graphics) -> f32 = |g| g.page_scale;
    GdipGetSmoothingMode(Graphics) -> u32 = |g| match g.target.smoothing {
        // A quality is answered as what it stands for (Learn, `SmoothingMode`;
        // inferred: Default and HighSpeed are None, HighQuality AntiAlias).
        0 | 1 => 3,
        2 => 4,
        mode => mode,
    };
    GdipGetCompositingMode(Graphics) -> u32 = |g| g.target.compositing;
    GdipGetCompositingQuality(Graphics) -> u32 = |g| g.quality;
    GdipGetTextRenderingHint(Graphics) -> u32 = |g| g.target.text_hint;
    /// Default and LowQuality are Bilinear, HighQuality is HighQualityBicubic
    /// (Learn, `InterpolationMode`: the qualities; which they are is inferred).
    GdipGetInterpolationMode(Graphics) -> u32 = |g| match g.target.interpolation {
        0 | 1 => 3,
        2 => 7,
        mode => mode,
    };
    GdipGetPixelOffsetMode(Graphics) -> u32 = |g| g.target.pixel_offset;
    GdipGetPenColor(Pen) -> Argb = |p| p.colour;
    GdipGetPenWidth(Pen) -> f32 = |p| p.width;
    GdipGetPenUnit(Pen) -> Unit = |p| p.unit;
}

/// `GdipFlush`: what is drawn is drawn at once, so there is nothing to wait
/// for. `intention` is a `FlushIntention`.
#[unsafe(no_mangle)]
pub extern "system" fn GdipFlush(graphics: Gp<Graphics>, intention: u32) -> Status {
    Status::of(|| graphics.get().and(up_to(1, intention)).map(drop))
}

// ------------------------------------------------------------ pens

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
        let brush = brush.get()?.read();
        if !brush.image.is_null() {
            limit(LIMIT_PENS, b"limit gdiplus-texture-pens: a pen that draws with a texture is not there (D1623)");
            return Err(Status::NotImplemented);
        }
        pen.write(Pen::create(brush.colour, width, unit)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeletePen(pen: Gp<Pen>) -> Status {
    Status::of(|| pen.get().map(|_| pen.destroy()))
}

// ------------------------------------------------------------ string formats

/// The one generic format that `place` holds, made by the first thread that
/// asks.
fn generic(place: &'static Atomic<GuestPtr<Block<Format>>>, format: Format) -> Result<Gp<Format>, Status> {
    let there = place.load();
    if !there.is_null() {
        return Ok(Gp::from_block(there));
    }
    let new = Gp::create(format)?;
    match place.compare_exchange(GuestPtr::null(), new.block()) {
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
        format.write(generic(&GENERIC, Format::GENERIC)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipStringFormatGetGenericTypographic(format: GuestPtr<Gp<Format>>) -> Status {
    Status::of(|| {
        if format.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        format.write(generic(&TYPOGRAPHIC, Format::TYPOGRAPHIC)?);
        Ok(())
    })
}

/// `flags` are `StringFormatFlags`; the rest is as in the generic default one
/// (Learn, `StringFormat::StringFormat`).
#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateStringFormat(flags: u32, language: u32, format: GuestPtr<Gp<Format>>) -> Status {
    Status::of(|| {
        if format.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        let language = language & 0xFFFF;
        format.write(Gp::create(Format { flags, language, generic: 0, ..Format::GENERIC })?);
        Ok(())
    })
}

getters! {
    GdipGetStringFormatFlags(Format) -> u32 = |f| f.flags;
    GdipGetStringFormatAlign(Format) -> u32 = |f| f.align;
    GdipGetStringFormatLineAlign(Format) -> u32 = |f| f.line_align;
    GdipGetStringFormatTrimming(Format) -> u32 = |f| f.trimming;
    GdipGetStringFormatHotkeyPrefix(Format) -> u32 = |f| f.hotkey;
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetStringFormatHotkeyPrefix(format: Gp<Format>, prefix: u32) -> Status {
    Status::of(|| {
        field!(format.get()?, Format.hotkey).store(up_to(2, prefix)?);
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
