//! Tier C (D744 §5): a bitmap copied from an HBITMAP, the encoder list
//! (PNG only) and saving a bitmap as a PNG file. The host encodes
//! (`crates/gdiplus` over zune-png); the file is written here through
//! kernelbase, so it goes where any program's file would.

use core::mem::size_of;

use nt_types::abi::{Bitmap, BitmapInfoHeader, Guid, ImageCodecInfo};

use crate::handle::{HBitmap, HPalette, MemoryDc, NewFile};
use crate::imports::{self as im, HeapBlock};
use crate::objects::{Gp, Image, PixelFormat};
use crate::ptr::GuestPtr;
use crate::status::Status;
use crate::{bridge, need_start};

/// Windows' built-in PNG encoder's identifier (inferred: not on Learn).
const PNG_ENCODER: Guid =
    Guid { data1: 0x557C_F406, data2: 0x1A04, data3: 0x11D3, data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E] };
/// The image formats (Learn, "Image File Format Constants"), which differ in
/// `Data1` alone.
pub(crate) mod image_format {
    use nt_types::abi::Guid;

    pub const MEMORY: u32 = 0xB96B_3CAA;
    pub const PNG: u32 = 0xB96B_3CAF;
    pub const GIF: u32 = 0xB96B_3CB0;

    pub const fn guid(data1: u32) -> Guid {
        Guid { data1, data2: 0x0728, data3: 0x11D3, data4: [0x9D, 0x7B, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E] }
    }
}
/// The PNG codec's strings (inferred), in the buffer's order.
const STRINGS: [&str; 4] = ["Built-in PNG Codec", "PNG", "*.PNG", "image/png"];
const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
/// `ImageCodecFlagsEncoder | Decoder | SupportBitmap | Builtin`.
const CODEC_FLAGS: u32 = 0x0001_0007;

/// The encoder list's size: one `ImageCodecInfo`, its strings with their
/// NULs, the signature and its mask.
const fn encoders_size() -> u32 {
    let mut n = size_of::<ImageCodecInfo>() as u32 + 16;
    let mut i = 0;
    while i < STRINGS.len() {
        n += 2 * (STRINGS[i].len() as u32 + 1);
        i += 1;
    }
    n
}
const ENCODERS_SIZE: u32 = encoders_size();

/// The `BITMAPINFO` that GetDIBits is given: the header, then room for the
/// colour masks, which it does not write for BI_RGB at 32 bpp.
#[repr(C)]
pub struct InfoWithMasks {
    header: BitmapInfoHeader,
    masks: [u32; 4],
}

impl InfoWithMasks {
    pub(crate) const fn of(header: BitmapInfoHeader) -> InfoWithMasks {
        InfoWithMasks { header, masks: [0; 4] }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateBitmapFromHBITMAP(
    hbitmap: HBitmap,
    _palette: HPalette,
    bitmap: GuestPtr<Gp<Image>>,
) -> Status {
    Status::of(|| {
        if bitmap.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        let (rows, w, h) = bitmap_rows(hbitmap)?;
        bitmap.write(Image::owning(rows, PixelFormat::RGB32, w, h, i64::from(w) * 4)?);
        Ok(())
    })
}

/// The pixels of an HBITMAP in 32 bits, the first row at the top, and its
/// width and height.
pub(crate) fn bitmap_rows(hbitmap: HBitmap) -> Result<(HeapBlock, u32, u32), Status> {
    let mut bm = Bitmap::default();
    if im::GetObjectW(hbitmap, size_of::<Bitmap>() as i32, GuestPtr::of(&mut bm)) == 0 {
        return Err(Status::InvalidParameter);
    }
    let (w, h) = (bm.width, bm.height.unsigned_abs() as i32);
    if w <= 0 || h <= 0 {
        return Err(Status::InvalidParameter);
    }
    let size = u64::from(w as u32) * u64::from(h as u32) * 4;
    if size > 1 << 31 {
        return Err(Status::OutOfMemory);
    }
    let rows = HeapBlock::new_zeroed(size).ok_or(Status::OutOfMemory)?;
    let mut info = InfoWithMasks::of(BitmapInfoHeader {
        size: 40,
        width: w,
        height: -h,
        planes: 1,
        bit_count: 32,
        ..BitmapInfoHeader::default()
    });
    let dc = MemoryDc::new();
    let at = rows.ptr();
    if im::GetDIBits(dc.dc(), hbitmap, 0, h as u32, at, GuestPtr::of(&mut info), 0) <= 0 {
        return Err(Status::GenericError);
    }
    Ok((rows, w as u32, h as u32))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetImageEncodersSize(count: GuestPtr<u32>, size: GuestPtr<u32>) -> Status {
    if count.is_null() || size.is_null() {
        return Status::InvalidParameter;
    }
    count.write(1);
    size.write(ENCODERS_SIZE);
    Status::Ok
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetImageEncoders(count: u32, size: u32, encoders: GuestPtr<ImageCodecInfo>) -> Status {
    if encoders.is_null() {
        return Status::InvalidParameter;
    }
    if count != 1 || size != ENCODERS_SIZE {
        return Status::GenericError;
    }
    // The strings after the array, each with its NUL, then the signature
    // and its mask.
    let mut units = encoders.add(1).cast::<u16>();
    let mut strings = [GuestPtr::<u16>::null(); 4];
    for (slot, s) in strings.iter_mut().zip(STRINGS) {
        *slot = units;
        for (k, b) in s.bytes().chain([0]).enumerate() {
            units.add(k).write(u16::from(b));
        }
        units = units.add(s.len() + 1);
    }
    let pattern = units.cast::<[u8; 8]>();
    let mask = pattern.add(1);
    pattern.write(SIGNATURE);
    mask.write([0xFF; 8]);
    encoders.write(ImageCodecInfo {
        clsid: PNG_ENCODER,
        format_id: image_format::guid(image_format::PNG),
        codec_name: strings[0].arg(),
        dll_name: 0,
        format_description: strings[1].arg(),
        filename_extension: strings[2].arg(),
        mime_type: strings[3].arg(),
        flags: CODEC_FLAGS,
        version: 1,
        sig_count: 1,
        sig_size: 8,
        sig_pattern: pattern.arg(),
        sig_mask: mask.arg(),
    });
    Status::Ok
}

impl Image {
    /// The bitmap encoded as PNG in a process-heap block, and its length.
    fn encode(&self) -> Result<(HeapBlock, u64), Status> {
        let raw = u64::from(self.width) * u64::from(self.height) * 4;
        let mut capacity = raw + raw / 8 + 4096;
        loop {
            let out = HeapBlock::new(capacity).ok_or(Status::OutOfMemory)?;
            let len = bridge::png(self, &out, capacity)?;
            if len <= capacity {
                return Ok((out, len));
            }
            capacity = len;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSaveImageToFile(
    image: Gp<Image>,
    filename: GuestPtr<u16>,
    encoder: GuestPtr<Guid>,
    _parameters: GuestPtr<u8>,
) -> Status {
    Status::of(|| {
        let image = image.get()?;
        if filename.is_null() || encoder.is_null() {
            return Err(Status::InvalidParameter);
        }
        if encoder.read() != PNG_ENCODER {
            return Err(Status::UnknownImageFormat);
        }
        let (png, len) = image.read().encode()?;
        NewFile::create(filename)?.write(png.ptr(), len as u32)
    })
}
