//! Tier C (D744 §5): a bitmap copied from an HBITMAP, the encoder list
//! (PNG only) and saving a bitmap as a PNG file. The host encodes
//! (`crates/gdiplus` over zune-png); the file is written here through
//! kernelbase, so it goes where any program's file would.

use core::mem::size_of;
use nt_types::Ptr;

use nt_types::abi::{Bitmap, BitmapInfoHeader, Guid, ImageCodecInfo};
use nt_types::window::gdi_dc as sel;

use crate::imports::{self, HeapBlock};
use crate::objects::{self, Image, TAG_IMAGE};
use crate::ptr::{self, GuestPtr};
use crate::status::*;
use crate::{bridge, give, started, status_of};

const GENERIC_WRITE: u32 = 0x4000_0000;
const CREATE_ALWAYS: u32 = 2;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const PIXEL_FORMAT_32BPP_RGB: u32 = 0x0002_2009;

/// Windows' built-in PNG encoder's identifier (inferred: not on Learn).
const PNG_ENCODER: Guid =
    Guid { data1: 0x557C_F406, data2: 0x1A04, data3: 0x11D3, data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E] };
/// `ImageFormatPNG` (Learn, "Image File Format Constants").
const FORMAT_PNG: Guid =
    Guid { data1: 0xB96B_3CAF, data2: 0x0728, data3: 0x11D3, data4: [0x9D, 0x7B, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E] };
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

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateBitmapFromHBITMAP(hbm: Ptr, _hpal: Ptr, bitmap: Ptr) -> u32 {
    let hbm = nt_types::wide(hbm);
    let bitmap = nt_types::wide(bitmap);
    if bitmap == 0 {
        return INVALID_PARAMETER;
    }
    if !started() {
        return GDIPLUS_NOT_INITIALIZED;
    }
    let mut bm = Bitmap::default();
    if imports::GetObjectW(hbm, size_of::<Bitmap>() as i32, ptr::addr_of(&mut bm)) == 0 {
        return INVALID_PARAMETER;
    }
    let (w, h) = (bm.width, bm.height.unsigned_abs() as i32);
    if w <= 0 || h <= 0 {
        return INVALID_PARAMETER;
    }
    let size = u64::from(w as u32) * u64::from(h as u32) * 4;
    if size > 1 << 31 {
        return OUT_OF_MEMORY;
    }
    let Some(bits) = HeapBlock::new_zeroed(size) else { return OUT_OF_MEMORY };
    // The header, then room for colour masks GetDIBits does not write for
    // BI_RGB at 32 bpp.
    let mut info = (
        BitmapInfoHeader { size: 40, width: w, height: -h, planes: 1, bit_count: 32, ..BitmapInfoHeader::default() },
        [0u32; 4],
    );
    let dc = imports::CreateCompatibleDC(0);
    let lines = imports::GetDIBits(dc, hbm, 0, h as u32, bits.addr(), ptr::addr_of(&mut info), 0);
    if dc != 0 {
        imports::DeleteDC(dc);
    }
    if lines <= 0 {
        return GENERIC_ERROR;
    }
    let at = bits.into_raw();
    let img = Image {
        tag: TAG_IMAGE,
        format: PIXEL_FORMAT_32BPP_RGB,
        width: w as u32,
        height: h as u32,
        stride: i64::from(w) * 4,
        scan0: at,
        owned: at,
    };
    let r = give(bitmap, objects::create(img));
    if r != OK {
        drop(HeapBlock::from_raw(at));
    }
    r
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetImageEncodersSize(count: Ptr, size: Ptr) -> u32 {
    let count = nt_types::wide(count);
    let size = nt_types::wide(size);
    if count == 0 || size == 0 {
        return INVALID_PARAMETER;
    }
    ptr::write_u32(count, 1);
    ptr::write_u32(size, ENCODERS_SIZE);
    OK
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetImageEncoders(count: u32, size: u32, encoders: Ptr) -> u32 {
    let encoders = nt_types::wide(encoders);
    if encoders == 0 {
        return INVALID_PARAMETER;
    }
    if count != 1 || size != ENCODERS_SIZE {
        return GENERIC_ERROR;
    }
    // The strings after the array, each with its NUL, then the signature
    // and its mask.
    let mut units = GuestPtr::<u16>::new(encoders + size_of::<ImageCodecInfo>() as u64);
    let mut strings = [0 as Ptr; 4];
    for (slot, s) in strings.iter_mut().zip(STRINGS) {
        *slot = nt_types::narrow(units.addr());
        for (k, b) in s.bytes().chain([0]).enumerate() {
            units.add(k).write(u16::from(b));
        }
        units = units.add(s.len() + 1);
    }
    let pattern = units.cast::<u8>();
    let mask = pattern.add(SIGNATURE.len());
    for (i, b) in SIGNATURE.iter().enumerate() {
        pattern.add(i).write(*b);
        mask.add(i).write(0xFF);
    }
    GuestPtr::<ImageCodecInfo>::new(encoders).write(ImageCodecInfo {
        clsid: PNG_ENCODER,
        format_id: FORMAT_PNG,
        codec_name: strings[0],
        dll_name: 0,
        format_description: strings[1],
        filename_extension: strings[2],
        mime_type: strings[3],
        flags: CODEC_FLAGS,
        version: 1,
        sig_count: 1,
        sig_size: 8,
        sig_pattern: nt_types::narrow(pattern.addr()),
        sig_mask: nt_types::narrow(mask.addr()),
    });
    OK
}

/// The bitmap encoded as PNG in a process-heap block, and its length.
fn encode(i: &Image) -> Result<(HeapBlock, u64), u32> {
    let raw = u64::from(i.width) * u64::from(i.height) * 4;
    let mut cap = raw + raw / 8 + 4096;
    loop {
        let buf = HeapBlock::new(cap).ok_or(OUT_OF_MEMORY)?;
        let (n, e) = bridge(&[
            sel::GP_PNG,
            i.scan0,
            i.stride as u64,
            u64::from(i.width),
            u64::from(i.height),
            u64::from(i.format),
            buf.addr(),
            cap,
        ]);
        if e != 0 {
            return Err(status_of(e));
        }
        if n <= cap {
            return Ok((buf, n));
        }
        cap = n;
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSaveImageToFile(image: Ptr, filename: Ptr, clsid: Ptr, _params: Ptr) -> u32 {
    let image = nt_types::wide(image);
    let filename = nt_types::wide(filename);
    let clsid = nt_types::wide(clsid);
    let Some(p) = objects::get::<Image>(image, TAG_IMAGE) else { return INVALID_PARAMETER };
    if filename == 0 || clsid == 0 {
        return INVALID_PARAMETER;
    }
    if GuestPtr::<Guid>::new(clsid).read() != PNG_ENCODER {
        return UNKNOWN_IMAGE_FORMAT;
    }
    let (buf, n) = match encode(&p.read()) {
        Ok(v) => v,
        Err(s) => return s,
    };
    let h = imports::CreateFileW(filename, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if h == INVALID_HANDLE_VALUE {
        return WIN32_ERROR;
    }
    let mut written = 0u32;
    let ok = imports::WriteFile(h, buf.addr(), n as u32, ptr::addr_of(&mut written), 0) != 0 && u64::from(written) == n;
    let error = ptr::last_error();
    imports::CloseHandle(h);
    if !ok {
        ptr::set_last_error(error);
        return WIN32_ERROR;
    }
    OK
}
