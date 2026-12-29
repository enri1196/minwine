//! Pictures (D1623): from a stream, a file or an icon, their pixels and
//! colours, and drawing them. The host decodes, converts and draws
//! (`crates/gdiplus`).

use core::mem::size_of;

use guest_common::com::{IStream, stream_seek};
use guest_common::field;
use nt_types::abi::{BitmapData, BitmapInfoHeader, ColorPaletteHead, GpRect, Guid, IconInfo, RectF, StatStg};
use nt_types::window::{GpBits, GpTarget};

use crate::codec::{InfoWithMasks, bitmap_rows, image_format};
use crate::handle::{HBitmap, HDc, HIcon, MemoryDc, OldFile, OwnBitmap};
use crate::imports::{self as im, HeapBlock};
use crate::objects::{Argb, Image, ImageAttributes, Lock, Object, PixelFormat, Unit};
use crate::ptr::GuestPtr;
use crate::status::Status;
use crate::{Gp, Graphics, LIMIT_FRAMES, bridge, getters, limit, need_start};

/// The largest bitmap and picture file.
const MOST: u64 = 1 << 31;

const OPAQUE: u32 = 0xFF00_0000;
/// `PaletteFlags` (Learn).
const HAS_ALPHA: u32 = 1;
const HALFTONE: u32 = 4;

// ------------------------------------------------------------ making them

impl Image {
    /// A bitmap of zeros, an indexed one with the colours it starts with.
    pub(crate) fn blank(format: PixelFormat, width: u32, height: u32) -> Result<Gp<Image>, Status> {
        let stride = format.stride(width);
        let size = stride.checked_mul(height.into()).and_then(|s| u64::try_from(s).ok());
        let rows = size.filter(|&s| s <= MOST).and_then(HeapBlock::new_zeroed).ok_or(Status::OutOfMemory)?;
        with_colours(Image::owning(rows, format, width, height, stride)?)
    }
}

/// The colour `i` that a new indexed bitmap has: black and white; Windows'
/// sixteen; or, of 256, those, 24 that are clear, and a cube of six levels
/// (inferred).
fn first_colour(count: u32, i: u32) -> u32 {
    const SIXTEEN: [u32; 16] = [
        0, 0x80_0000, 0x8000, 0x80_8000, 0x80, 0x80_0080, 0x8080, 0x80_8080, 0xC0_C0C0, 0xFF_0000, 0xFF00, 0xFF_FF00,
        0xFF, 0xFF_00FF, 0xFFFF, 0xFF_FFFF,
    ];
    match (count, i) {
        (2, _) => OPAQUE | (i * 0xFF_FFFF),
        (_, 0..16) => OPAQUE | SIXTEEN[i as usize],
        (_, 16..40) => 0,
        _ => {
            let i = i - 40;
            OPAQUE | (i / 36 * 0x33) << 16 | (i / 6 % 6 * 0x33) << 8 | (i % 6 * 0x33)
        }
    }
}

/// Give a new indexed bitmap its first colours. Without memory it goes away.
pub(crate) fn with_colours(image: Gp<Image>) -> Result<Gp<Image>, Status> {
    let at = image.get()?;
    let i = at.read();
    if !i.format.is_indexed() {
        return Ok(image);
    }
    let count = 1u32 << i.format.bits();
    let Some(block) = HeapBlock::new(4 * u64::from(count)) else {
        drop(HeapBlock::from_ptr(i.own));
        image.destroy();
        return Err(Status::OutOfMemory);
    };
    let palette = block.into_ptr::<u32>();
    for n in 0..count {
        palette.add(n as usize).write(first_colour(count, n));
    }
    let palette_flags = if count == 256 { HAS_ALPHA | HALFTONE } else { 0 };
    at.write(Image { palette, colours: count, palette_flags, ..i });
    Ok(image)
}

/// The picture in a file's `len` bytes.
fn decoded(file: &HeapBlock, len: u64) -> Result<Gp<Image>, Status> {
    let info = bridge::decode(file.ptr(), len)?;
    let format = PixelFormat(info.format);
    let image = match Image::blank(format, info.width, info.height) {
        Ok(image) => image,
        Err(status) => {
            bridge::take(info.token, GuestPtr::null(), 0, GuestPtr::null())?;
            return Err(status);
        }
    };
    let at = image.get()?;
    let i = at.read();
    let mut flags = 0;
    bridge::take(info.token, i.rows, i.stride, i.palette)?;
    for n in info.colours..i.colours {
        i.palette.add(n as usize).write(OPAQUE);
    }
    for n in 0..info.colours.min(i.colours) {
        if i.palette.add(n as usize).read() >> 24 != 0xFF {
            flags = HAS_ALPHA;
        }
    }
    let colours = info.colours.min(i.colours);
    at.write(Image { kind: info.kind, dpi: [info.dpi_x, info.dpi_y], colours, palette_flags: flags, ..i });
    if info.kind == image_format::GIF {
        limit(LIMIT_FRAMES, b"limit gdiplus-gif-frames: of an animated GIF only the first image is there (D1623)");
    }
    Ok(image)
}

/// The rest of a stream, from where it is.
fn whole_stream(stream: GuestPtr<IStream>) -> Result<(HeapBlock, u64), Status> {
    let mut stat = StatStg::default();
    const NO_NAME: u32 = 1;
    let mut at = 0u64;
    let known = stream.stat(GuestPtr::of(&mut stat), NO_NAME) as i32 >= 0
        && stream.seek(0, stream_seek::CUR, GuestPtr::of(&mut at)) as i32 >= 0;
    // A stream that does not know its length is read until it ends.
    let mut room = if known { stat.size.saturating_sub(at).saturating_add(1) } else { 1 << 16 };
    if room > MOST {
        return Err(Status::OutOfMemory);
    }
    let mut block = HeapBlock::new(room).ok_or(Status::OutOfMemory)?;
    let mut len = 0u64;
    loop {
        if len == room {
            room *= 2;
            if room > MOST || !block.reallocate(0, room) {
                return Err(Status::OutOfMemory);
            }
        }
        let part = (room - len).min(1 << 20) as u32;
        let mut read = 0u32;
        let hr = stream.base().read_bytes(block.ptr::<u8>().add(len as usize), part, GuestPtr::of(&mut read));
        if (hr as i32) < 0 {
            return Err(Status::Win32Error);
        }
        if read == 0 {
            return Ok((block, len));
        }
        len += u64::from(read.min(part));
    }
}

/// A file's bytes.
pub(crate) fn whole_file(name: GuestPtr<u16>) -> Result<(HeapBlock, u64), Status> {
    let file = OldFile::open(name)?;
    let len = file.len()?;
    if len > MOST {
        return Err(Status::OutOfMemory);
    }
    let block = HeapBlock::new(len.max(1)).ok_or(Status::OutOfMemory)?;
    file.read(block.ptr(), len as u32)?;
    Ok((block, len))
}

/// The functions that make an image of a stream or a file. A bitmap and an
/// image are one here, and colours are not managed.
macro_rules! loaders {
    ($($name:ident($from:ty, $whole:ident);)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name(from: GuestPtr<$from>, image: GuestPtr<Gp<Image>>) -> Status {
            Status::of(|| {
                if from.is_null() || image.is_null() {
                    return Err(Status::InvalidParameter);
                }
                need_start()?;
                let (block, len) = $whole(from)?;
                image.write(decoded(&block, len)?);
                Ok(())
            })
        }
    )*};
}

loaders! {
    GdipLoadImageFromStream(IStream, whole_stream);
    GdipLoadImageFromStreamICM(IStream, whole_stream);
    GdipCreateBitmapFromStream(IStream, whole_stream);
    GdipCreateBitmapFromStreamICM(IStream, whole_stream);
    GdipLoadImageFromFile(u16, whole_file);
    GdipLoadImageFromFileICM(u16, whole_file);
    GdipCreateBitmapFromFile(u16, whole_file);
    GdipCreateBitmapFromFileICM(u16, whole_file);
}

/// A bitmap of 32 bits with alpha of an icon or a cursor.
#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateBitmapFromHICON(icon: HIcon, bitmap: GuestPtr<Gp<Image>>) -> Status {
    Status::of(|| {
        if bitmap.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        let mut info = IconInfo::default();
        if im::GetIconInfo(icon, GuestPtr::of(&mut info)) == 0 {
            return Err(Status::InvalidParameter);
        }
        let mask = OwnBitmap::new(HBitmap::from_wide(nt_types::wide_s(info.mask)));
        let colour = OwnBitmap::new(HBitmap::from_wide(nt_types::wide_s(info.color)));
        let (mask, mask_width, mask_height) = bitmap_rows(mask.ok_or(Status::InvalidParameter)?.bitmap())?;
        let mask = mask.ptr::<u32>();
        let (width, height, colours) = match &colour {
            Some(b) => {
                let (rows, w, h) = bitmap_rows(b.bitmap())?;
                (w, h, Some(rows))
            }
            // Without colours the mask has the AND image above the XOR one.
            None => (mask_width, mask_height / 2, None),
        };
        if width != mask_width || height == 0 || height > mask_height {
            return Err(Status::InvalidParameter);
        }
        let count = width as usize * height as usize;
        let xor = colours.as_ref().map_or(mask.add(count), |c| c.ptr());
        let own_alpha = colours.is_some() && (0..count).any(|i| xor.add(i).read() >> 24 != 0);
        let image = Image::blank(PixelFormat::ARGB32, width, height)?;
        let to = image.get()?.read().rows.cast::<u32>();
        for i in 0..count {
            let c = xor.add(i).read();
            let shown = mask.add(i).read() & 0xFF_FFFF == 0;
            to.add(i).write(match (own_alpha, shown) {
                (true, _) => c,
                (false, true) => c | OPAQUE,
                (false, false) => 0,
            });
        }
        bitmap.write(image);
        Ok(())
    })
}

/// A new object of `object` at `out`.
pub(crate) fn new_at<T: Object>(out: GuestPtr<Gp<T>>, object: T) -> Result<(), Status> {
    if out.is_null() {
        return Err(Status::InvalidParameter);
    }
    out.write(Gp::create(object)?);
    Ok(())
}

/// A copy of the part `area` of `image` in `format`.
pub(crate) fn part_of(image: &Image, area: GpRect, format: PixelFormat) -> Result<Gp<Image>, Status> {
    if !format.is_known() {
        return Err(Status::InvalidParameter);
    }
    let from = part_bits(image, area)?;
    let new = Image::blank(format, from.width, from.height)?;
    let at = new.get()?;
    let mut to = at.read();
    if format.is_indexed() && image.colours <= to.colours {
        for i in 0..image.colours as usize {
            to.palette.add(i).write(image.palette.add(i).read());
        }
        if format == image.format {
            to.colours = image.colours;
            to.palette_flags = image.palette_flags;
        }
    }
    to.dpi = image.dpi;
    at.write(to);
    match bridge::convert(from, to.bits()) {
        Ok(()) => Ok(new),
        Err(status) => {
            crate::GdipDisposeImage(new);
            Err(status)
        }
    }
}

/// The part `area` of an image's pixels, which is within it.
fn part_bits(image: &Image, area: GpRect) -> Result<GpBits, Status> {
    let within = |at: i32, len: i32, all: u32| at >= 0 && len > 0 && i64::from(at) + i64::from(len) <= i64::from(all);
    if !within(area.x, area.width, image.width) || !within(area.y, area.height, image.height) {
        return Err(Status::InvalidParameter);
    }
    let all = image.bits();
    Ok(GpBits {
        bits: all.bits.wrapping_add_signed(i64::from(area.y) * all.stride),
        x: area.x as u32,
        width: area.width as u32,
        height: area.height as u32,
        ..all
    })
}

impl Image {
    pub(crate) fn whole(&self) -> GpRect {
        GpRect { x: 0, y: 0, width: self.width as i32, height: self.height as i32 }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCloneImage(image: Gp<Image>, copy: GuestPtr<Gp<Image>>) -> Status {
    Status::of(|| {
        let from = image.get()?.read();
        if copy.is_null() {
            return Err(Status::InvalidParameter);
        }
        let new = part_of(&from, from.whole(), from.format)?;
        field!(new.get()?, Image.kind).write(from.kind);
        copy.write(new);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCloneBitmapAreaI(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    format: PixelFormat,
    from: Gp<Image>,
    copy: GuestPtr<Gp<Image>>,
) -> Status {
    Status::of(|| {
        let from = from.get()?.read();
        if copy.is_null() {
            return Err(Status::InvalidParameter);
        }
        copy.write(part_of(&from, GpRect { x, y, width, height }, format)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCloneBitmapArea(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    format: PixelFormat,
    from: Gp<Image>,
    copy: GuestPtr<Gp<Image>>,
) -> Status {
    // Whole pixels, the fractions cut off (inferred).
    GdipCloneBitmapAreaI(x as i32, y as i32, width as i32, height as i32, format, from, copy)
}

/// A device-independent bitmap of 32 bits, the first row at the top, and its
/// rows.
fn section(width: u32, height: u32) -> Result<(OwnBitmap, GuestPtr<u8>), Status> {
    let mut info = InfoWithMasks::of(BitmapInfoHeader {
        size: 40,
        width: width as i32,
        height: -(height as i32),
        planes: 1,
        bit_count: 32,
        ..BitmapInfoHeader::default()
    });
    let mut rows = GuestPtr::<u8>::null();
    let new = im::CreateDIBSection(
        HDc::NULL,
        GuestPtr::of(&mut info),
        0,
        GuestPtr::of(&mut rows),
        guest_common::handle::Handle::NULL,
        0,
    );
    Ok((OwnBitmap::new(new).ok_or(Status::OutOfMemory)?, rows))
}

/// The rows of a [`section`] for the host.
fn section_bits(rows: GuestPtr<u8>, width: u32, height: u32, format: PixelFormat) -> GpBits {
    GpBits {
        bits: bridge::slot(rows),
        stride: i64::from(width) * 4,
        width,
        height,
        format: format.0,
        ..GpBits::default()
    }
}

/// An HBITMAP of the program's: the bitmap over `background`, premultiplied
/// where that is not opaque.
#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateHBITMAPFromBitmap(
    bitmap: Gp<Image>,
    out: GuestPtr<HBitmap>,
    background: Argb,
) -> Status {
    Status::of(|| {
        let image = bitmap.get()?.read();
        if out.is_null() {
            return Err(Status::InvalidParameter);
        }
        let (width, height) = (image.width, image.height);
        let (new, rows) = section(width, height)?;
        let mut target = GpTarget {
            bits: bridge::slot(rows),
            stride: i64::from(width) * 4,
            width,
            height,
            format: PixelFormat::PARGB32.0,
            // SourceCopy; the pixels are drawn by their nearest.
            compositing: 1,
            interpolation: 5,
            scale: 1.0,
            m11: 1.0,
            m22: 1.0,
            ..GpTarget::default()
        };
        let all = RectF { width: width as f32, height: height as f32, ..RectF::default() };
        bridge::fill(GuestPtr::of(&mut target), bridge::Shape::Rectangle, background.into(), all)?;
        target.compositing = 0;
        bridge::image(GuestPtr::of(&mut target), image.bits(), all, all)?;
        out.write(new.into_bitmap());
        Ok(())
    })
}

// ------------------------------------------------------------ what they are

const BITMAP: u32 = 1;
/// `ImageFlags` (Learn): alpha, and whether any is not 0 or 255; a color space
/// of RGB; read-only.
const FLAG_HAS_ALPHA: u32 = 2;
const FLAG_RGB: u32 = 0x10;
const FLAG_REAL_DPI: u32 = 0x1000;
const FLAG_REAL_SIZE: u32 = 0x2000;

getters! {
    GdipGetImageWidth(Image) -> u32 = |i| i.width;
    GdipGetImageHeight(Image) -> u32 = |i| i.height;
    GdipGetImageHorizontalResolution(Image) -> f32 = |i| i.dpi[0];
    GdipGetImageVerticalResolution(Image) -> f32 = |i| i.dpi[1];
    GdipGetImagePixelFormat(Image) -> PixelFormat = |i| i.format;
    GdipGetImageType(Image) -> u32 = |_i| BITMAP;
    GdipGetImageRawFormat(Image) -> Guid = |i| image_format::guid(i.kind);
    /// The color space of a file is not looked at, and is RGB.
    GdipGetImageFlags(Image) -> u32 = |i| {
        let file = if i.kind == image_format::MEMORY { 0 } else { FLAG_RGB | FLAG_REAL_DPI | FLAG_REAL_SIZE };
        file | if i.format.has_alpha() { FLAG_HAS_ALPHA } else { 0 }
    };
    /// The size of the `ColorPalette`, which has room for a colour even without
    /// one (inferred).
    GdipGetImagePaletteSize(Image) -> i32 = |i| (size_of::<ColorPaletteHead>() as u32 + 4 * i.colours.max(1)) as i32;
    GdipImageGetFrameDimensionsCount(Image) -> u32 = |_i| 1;
    /// A picture's metadata is not kept: it has no properties.
    GdipGetPropertyCount(Image) -> u32 = |_i| 0;
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetImageDimension(image: Gp<Image>, width: GuestPtr<f32>, height: GuestPtr<f32>) -> Status {
    Status::of(|| {
        let image = image.get()?.read();
        if width.is_null() || height.is_null() {
            return Err(Status::InvalidParameter);
        }
        width.write(image.width as f32);
        height.write(image.height as f32);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetImageBounds(image: Gp<Image>, rect: GuestPtr<RectF>, unit: GuestPtr<Unit>) -> Status {
    Status::of(|| {
        let image = image.get()?.read();
        if rect.is_null() || unit.is_null() {
            return Err(Status::InvalidParameter);
        }
        rect.write(RectF { x: 0.0, y: 0.0, width: image.width as f32, height: image.height as f32 });
        unit.write(Unit::PIXEL);
        Ok(())
    })
}

/// The resolution becomes `dpi_x` and `dpi_y`, which are above zero.
#[unsafe(no_mangle)]
pub extern "system" fn GdipBitmapSetResolution(image: Gp<Image>, dpi_x: f32, dpi_y: f32) -> Status {
    Status::of(|| {
        let at = image.get()?;
        if !(dpi_x > 0.0 && dpi_y > 0.0 && dpi_x.is_finite() && dpi_y.is_finite()) {
            return Err(Status::InvalidParameter);
        }
        field!(at, Image.dpi).write([dpi_x, dpi_y]);
        Ok(())
    })
}

/// `FrameDimensionPage` and, for a GIF, `FrameDimensionTime` (Learn).
fn dimension(image: &Image) -> Guid {
    if image.kind == image_format::GIF {
        let data4 = [0x83, 0xA6, 0x7F, 0x45, 0x22, 0x9D, 0xC8, 0x72];
        return Guid { data1: 0x6AED_BD6D, data2: 0x3FB5, data3: 0x418A, data4 };
    }
    let data4 = [0x8E, 0x3F, 0xEE, 0x73, 0x33, 0xA7, 0xA4, 0x83];
    Guid { data1: 0x7462_DC86, data2: 0x6180, data3: 0x4C7E, data4 }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipImageGetFrameDimensionsList(image: Gp<Image>, ids: GuestPtr<Guid>, count: u32) -> Status {
    Status::of(|| {
        let image = image.get()?.read();
        if ids.is_null() || count != 1 {
            return Err(Status::InvalidParameter);
        }
        ids.write(dimension(&image));
        Ok(())
    })
}

/// A dimension that the image does not have is a `Win32Error` (inferred).
fn has_dimension(image: Gp<Image>, id: GuestPtr<Guid>) -> Result<(), Status> {
    let image = image.get()?.read();
    if id.is_null() || id.read() == dimension(&image) { Ok(()) } else { Err(Status::Win32Error) }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipImageGetFrameCount(image: Gp<Image>, id: GuestPtr<Guid>, count: GuestPtr<u32>) -> Status {
    Status::of(|| {
        has_dimension(image, id)?;
        if count.is_null() {
            return Err(Status::InvalidParameter);
        }
        count.write(1);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipImageSelectActiveFrame(image: Gp<Image>, id: GuestPtr<Guid>, frame: u32) -> Status {
    Status::of(|| {
        has_dimension(image, id)?;
        if frame == 0 { Ok(()) } else { Err(Status::Win32Error) }
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetPropertyItemSize(image: Gp<Image>, _id: u32, size: GuestPtr<u32>) -> Status {
    Status::of(|| {
        image.get()?;
        if size.is_null() {
            return Err(Status::InvalidParameter);
        }
        size.write(0);
        Err(Status::PropertyNotFound)
    })
}

/// `PropertyItem` (`gdiplusimaging.h`), which nothing is written to.
pub enum PropertyItem {}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetPropertyItem(
    image: Gp<Image>,
    _id: u32,
    _size: u32,
    item: GuestPtr<PropertyItem>,
) -> Status {
    Status::of(|| {
        image.get()?;
        Err(if item.is_null() { Status::InvalidParameter } else { Status::PropertyNotFound })
    })
}

// ------------------------------------------------------------ their colours

/// `size` is the buffer's, at least what `GdipGetImagePaletteSize` gives.
#[unsafe(no_mangle)]
pub extern "system" fn GdipGetImagePalette(image: Gp<Image>, palette: GuestPtr<ColorPaletteHead>, size: i32) -> Status {
    Status::of(|| {
        let image = image.get()?.read();
        if palette.is_null() || i64::from(size) < 8 + 4 * i64::from(image.colours) {
            return Err(Status::InvalidParameter);
        }
        palette.write(ColorPaletteHead { flags: image.palette_flags, count: image.colours });
        let entries = palette.add(1).cast::<u32>();
        for i in 0..image.colours as usize {
            entries.add(i).write(image.palette.add(i).read());
        }
        Ok(())
    })
}

/// Only an indexed bitmap has a palette, of at most as many colours as its
/// pixels can name (the limit is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GdipSetImagePalette(image: Gp<Image>, palette: GuestPtr<ColorPaletteHead>) -> Status {
    Status::of(|| {
        let at = image.get()?;
        let i = at.read();
        if palette.is_null() || !i.format.is_indexed() {
            return Err(Status::InvalidParameter);
        }
        let ColorPaletteHead { flags, count } = palette.read();
        if count == 0 || count > 1 << i.format.bits() {
            return Err(Status::InvalidParameter);
        }
        let entries = palette.add(1).cast::<u32>();
        for n in 0..count as usize {
            i.palette.add(n).write(entries.add(n).read());
        }
        at.write(Image { colours: count, palette_flags: flags, ..i });
        Ok(())
    })
}

// ------------------------------------------------------------ their pixels

/// The pixel (`x`, `y`) for the host.
fn pixel(image: Gp<Image>, x: i32, y: i32) -> Result<(Image, GpBits), Status> {
    let image = image.get()?.read();
    let bits = part_bits(&image, GpRect { x, y, width: 1, height: 1 })?;
    Ok((image, bits))
}

/// A pixel in 32 bits with alpha at `at`.
fn one(at: &mut u32) -> GpBits {
    section_bits(GuestPtr::of(at).cast(), 1, 1, PixelFormat::ARGB32)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipBitmapGetPixel(bitmap: Gp<Image>, x: i32, y: i32, colour: GuestPtr<Argb>) -> Status {
    Status::of(|| {
        let (_, at) = pixel(bitmap, x, y)?;
        if colour.is_null() {
            return Err(Status::InvalidParameter);
        }
        let mut argb = 0;
        bridge::convert(at, one(&mut argb))?;
        colour.write(Argb(argb));
        Ok(())
    })
}

/// Not on an indexed bitmap (Learn, `Bitmap.SetPixel`).
#[unsafe(no_mangle)]
pub extern "system" fn GdipBitmapSetPixel(bitmap: Gp<Image>, x: i32, y: i32, colour: Argb) -> Status {
    Status::of(|| {
        let (image, at) = pixel(bitmap, x, y)?;
        if image.format.is_indexed() {
            return Err(Status::InvalidParameter);
        }
        let mut argb = colour.0;
        bridge::convert(one(&mut argb), at)
    })
}

/// `ImageLockMode` (Learn).
const READ: u32 = 1;
const WRITE: u32 = 2;
const USER_BUFFER: u32 = 4;

/// Give the program the part `rect` of the pixels, all of them without one, in
/// `format`. In the bitmap's own format it has the bitmap's own rows, as on
/// Windows (inferred); in another a copy, which `GdipBitmapUnlockBits` brings
/// back when it was locked for writing.
#[unsafe(no_mangle)]
pub extern "system" fn GdipBitmapLockBits(
    bitmap: Gp<Image>,
    rect: GuestPtr<GpRect>,
    mode: u32,
    format: PixelFormat,
    data: GuestPtr<BitmapData>,
) -> Status {
    Status::of(|| {
        let at = bitmap.get()?;
        let image = at.read();
        if data.is_null() || mode & !(READ | WRITE | USER_BUFFER) != 0 || mode & (READ | WRITE) == 0 {
            return Err(Status::InvalidParameter);
        }
        if !format.is_known() {
            return Err(Status::InvalidParameter);
        }
        if image.lock.mode != 0 {
            return Err(Status::WrongState);
        }
        let from = part_bits(&image, if rect.is_null() { image.whole() } else { rect.read() })?;
        let bit = u64::from(from.x) * u64::from(format.bits());
        let own_rows = format == image.format && mode & USER_BUFFER == 0 && bit.is_multiple_of(8);
        let y = if rect.is_null() { 0 } else { rect.read().y as u32 };
        let mut lock = Lock { mode, x: from.x, y, copy: GuestPtr::null() };
        let (rows, stride) = if own_rows {
            (GuestPtr::<u8>::new(from.bits + bit / 8), image.stride) // raw-address: from the host's structure
        } else if mode & USER_BUFFER != 0 {
            let user = data.read();
            let row = (u64::from(from.width) * u64::from(format.bits())).div_ceil(8);
            if user.scan0 == 0 || u64::from(user.stride.unsigned_abs()) < row {
                return Err(Status::InvalidParameter);
            }
            (GuestPtr::new(nt_types::wide(user.scan0)), i64::from(user.stride))
        } else {
            let stride = format.stride(from.width);
            let block = HeapBlock::new_zeroed(stride as u64 * u64::from(from.height)).ok_or(Status::OutOfMemory)?;
            lock.copy = block.into_ptr();
            (lock.copy, stride)
        };
        if !own_rows && mode & READ != 0 {
            let to = GpBits { bits: bridge::slot(rows), stride, x: 0, format: format.0, ..from };
            if let Err(status) = bridge::convert(from, to) {
                drop(HeapBlock::from_ptr(lock.copy));
                return Err(status);
            }
        }
        field!(at, Image.lock).write(lock);
        data.write(BitmapData {
            width: from.width,
            height: from.height,
            stride: stride as i32,
            pixel_format: format.0,
            scan0: rows.arg(),
            ..data.read()
        });
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipBitmapUnlockBits(bitmap: Gp<Image>, data: GuestPtr<BitmapData>) -> Status {
    Status::of(|| {
        let at = bitmap.get()?;
        let image = at.read();
        if data.is_null() {
            return Err(Status::InvalidParameter);
        }
        let Lock { mode, x, y, copy } = image.lock;
        if mode == 0 {
            return Err(Status::WrongState);
        }
        let d = data.read();
        let mut done = Ok(());
        if mode & WRITE != 0 && (mode & USER_BUFFER != 0 || !copy.is_null()) {
            let area = GpRect { x: x as i32, y: y as i32, width: d.width as i32, height: d.height as i32 };
            done = part_bits(&image, area).and_then(|to| {
                let bits = nt_types::wide(d.scan0);
                bridge::convert(GpBits { bits, stride: d.stride.into(), x: 0, format: d.pixel_format, ..to }, to)
            });
        }
        drop(HeapBlock::from_ptr(copy));
        field!(at, Image.lock).write(Lock::NONE);
        done
    })
}

// ------------------------------------------------------------ drawing them

/// The callback of the drawing functions, which would end them early.
pub enum Abort {}

/// Draw the part `source`, in `unit`, into `to`.
fn draw(graphics: Gp<Graphics>, image: Gp<Image>, to: RectF, source: RectF, unit: Unit) -> Result<(), Status> {
    let target = graphics.target()?;
    let image = image.get()?.read();
    // Learn: the source's unit is Pixel for a bitmap; another is of its
    // resolution (inferred).
    let k = unit.pixels(image.dpi[0]).ok_or(Status::InvalidParameter)?;
    let source = RectF { x: source.x * k, y: source.y * k, width: source.width * k, height: source.height * k };
    if source.width == 0.0 || source.height == 0.0 {
        return Ok(());
    }
    // A negative source mirrors (inferred).
    let (mut source, mut to) = (source, to);
    if source.width < 0.0 {
        (source.x, source.width) = (source.x + source.width, -source.width);
        (to.x, to.width) = (to.x + to.width, -to.width);
    }
    if source.height < 0.0 {
        (source.y, source.height) = (source.y + source.height, -source.height);
        (to.y, to.height) = (to.y + to.height, -to.height);
    }
    bridge::image(target, image.bits(), source, to)
}

/// Draw the whole image into `to`.
fn draw_whole(graphics: Gp<Graphics>, image: Gp<Image>, to: RectF) -> Status {
    Status::of(|| {
        let i = image.get()?.read();
        let all = RectF { x: 0.0, y: 0.0, width: i.width as f32, height: i.height as f32 };
        draw(graphics, image, to, all, Unit::PIXEL)
    })
}

/// At its own size: that of its resolution on the graphics'.
#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawImage(graphics: Gp<Graphics>, image: Gp<Image>, x: f32, y: f32) -> Status {
    let size = || {
        let i = image.get()?.read();
        let g = graphics.get()?.read();
        let side = |pixels: u32, dpi: f32| pixels as f32 * g.dpi / dpi / g.target.scale;
        Ok((side(i.width, i.dpi[0]), side(i.height, i.dpi[1])))
    };
    match size() {
        Ok((width, height)) => draw_whole(graphics, image, RectF { x, y, width, height }),
        Err(status) => status,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawImageI(graphics: Gp<Graphics>, image: Gp<Image>, x: i32, y: i32) -> Status {
    GdipDrawImage(graphics, image, x as f32, y as f32)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawImageRect(
    graphics: Gp<Graphics>,
    image: Gp<Image>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Status {
    draw_whole(graphics, image, RectF { x, y, width, height })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawImageRectI(
    graphics: Gp<Graphics>,
    image: Gp<Image>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Status {
    GdipDrawImageRect(graphics, image, x as f32, y as f32, width as f32, height as f32)
}

/// `callback` is not called: the image is drawn at once.
#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawImageRectRect(
    graphics: Gp<Graphics>,
    image: Gp<Image>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    source_x: f32,
    source_y: f32,
    source_width: f32,
    source_height: f32,
    unit: Unit,
    attributes: Gp<ImageAttributes>,
    _callback: GuestPtr<Abort>,
    _callback_data: GuestPtr<u8>,
) -> Status {
    Status::of(|| {
        let source = RectF { x: source_x, y: source_y, width: source_width, height: source_height };
        let to = RectF { x, y, width, height };
        if attributes.is_null() {
            return draw(graphics, image, to, source, unit);
        }
        let changed = attributes.applied(&image.get()?.read())?;
        let drawn = draw(graphics, changed, to, source, unit);
        crate::GdipDisposeImage(changed);
        drawn
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawImageRectRectI(
    graphics: Gp<Graphics>,
    image: Gp<Image>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    source_x: i32,
    source_y: i32,
    source_width: i32,
    source_height: i32,
    unit: Unit,
    attributes: Gp<ImageAttributes>,
    callback: GuestPtr<Abort>,
    callback_data: GuestPtr<u8>,
) -> Status {
    let [x, y, width, height] = [x, y, width, height].map(|v| v as f32);
    let [sx, sy, sw, sh] = [source_x, source_y, source_width, source_height].map(|v| v as f32);
    GdipDrawImageRectRect(
        graphics,
        image,
        x,
        y,
        width,
        height,
        sx,
        sy,
        sw,
        sh,
        unit,
        attributes,
        callback,
        callback_data,
    )
}

// ------------------------------------------------------------ device contexts

/// What a clear pixel of the bitmap is in the device context's: no program
/// draws it by chance, and it is nearly black.
const CLEAR: u32 = 0x000D_0B0C;

/// The bitmap that a graphics draws into, for the host.
fn target_bits(t: &GpTarget) -> GpBits {
    GpBits { bits: t.bits, stride: t.stride, width: t.width, height: t.height, format: t.format, ..GpBits::default() }
}

/// The graphics' own device context, or for a bitmap a memory one with a copy
/// of its pixels. Until `GdipReleaseDC` the graphics is busy.
#[unsafe(no_mangle)]
pub extern "system" fn GdipGetDC(graphics: Gp<Graphics>, hdc: GuestPtr<HDc>) -> Status {
    Status::of(|| {
        let t = graphics.target()?.read();
        let g = graphics.get()?;
        if hdc.is_null() {
            return Err(Status::InvalidParameter);
        }
        let out = if t.hdc != 0 {
            HDc::from_wide(t.hdc)
        } else {
            let (bitmap, rows) = section(t.width, t.height)?;
            bridge::convert(target_bits(&t), section_bits(rows, t.width, t.height, PixelFormat::ARGB32))?;
            let pixels = rows.cast::<u32>();
            for i in 0..t.width as usize * t.height as usize {
                let at = pixels.add(i);
                if at.read() >> 24 == 0 {
                    at.write(CLEAR);
                }
            }
            let dc = MemoryDc::new();
            if dc.dc().is_null() {
                return Err(Status::OutOfMemory);
            }
            im::SelectObject(dc.dc(), bitmap.bitmap());
            field!(g, Graphics.behind).write(bitmap.into_bitmap());
            dc.into_dc()
        };
        field!(g, Graphics.out).write(out);
        hdc.write(out);
        Ok(())
    })
}

/// Bring what was drawn into the device context back to the bitmap. GDI knows
/// no alpha: what it drew is opaque (inferred, as Windows' own does).
pub(crate) fn put_away(g: GuestPtr<Graphics>) -> Result<(), Status> {
    let Graphics { target: t, out, behind, .. } = g.read();
    if out.is_null() {
        return Ok(());
    }
    field!(g, Graphics.out).write(HDc::NULL);
    let Some(bitmap) = OwnBitmap::new(behind) else { return Ok(()) };
    field!(g, Graphics.behind).write(HBitmap::NULL);
    drop(MemoryDc::of(out));
    let mut info = nt_types::abi::Bitmap::default();
    im::GetObjectW(bitmap.bitmap(), size_of::<nt_types::abi::Bitmap>() as i32, GuestPtr::of(&mut info));
    let rows = GuestPtr::<u8>::new(nt_types::wide(info.bits));
    if rows.is_null() {
        return Err(Status::GenericError);
    }
    let count = t.width as usize * t.height as usize;
    let old = HeapBlock::new(4 * count as u64).ok_or(Status::OutOfMemory)?;
    let old_bits = section_bits(old.ptr(), t.width, t.height, PixelFormat::ARGB32);
    bridge::convert(target_bits(&t), old_bits)?;
    let (old, new) = (old.ptr::<u32>(), rows.cast::<u32>());
    for i in 0..count {
        let (was, is) = (old.add(i).read(), new.add(i).read());
        let given = if was >> 24 == 0 { CLEAR } else { was };
        let c = match () {
            () if is == given => was,
            () if is >> 24 == 0 || is >> 24 == given >> 24 => is | OPAQUE,
            () => is,
        };
        new.add(i).write(c);
    }
    bridge::convert(section_bits(rows, t.width, t.height, PixelFormat::ARGB32), target_bits(&t))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipReleaseDC(graphics: Gp<Graphics>, hdc: HDc) -> Status {
    Status::of(|| {
        let g = graphics.get()?;
        if hdc.is_null() || field!(g, Graphics.out).read() != hdc {
            return Err(Status::InvalidParameter);
        }
        put_away(g)
    })
}
