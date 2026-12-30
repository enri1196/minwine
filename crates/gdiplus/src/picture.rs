//! Picture files as GDI+ bitmaps (D1623): PNG by zune-png, JPEG and GIF by
//! `automation`'s decoders, BMP, and the largest image of an ICO. A file that
//! is none of them, or is damaged, is `None`: GDI+'s `InvalidParameter`.
//!
//! The formats of the bitmaps are inferred: a BMP's own, 24 bits for a JPEG or
//! a PNG without alpha, 8 bits and its colours for a GIF, and 32 bits with
//! alpha for the rest. Of an animated GIF only the first image is there.

use automation::image::{self, Gif, Kind};
use automation::jpeg::Jpeg;
use zune_png::PngDecoder;
use zune_png::zune_core::bytestream::ZCursor;
use zune_png::zune_core::colorspace::ColorSpace;
use zune_png::zune_core::options::DecoderOptions;

use nt_types::abi::{BitmapCoreHeader, BitmapInfoHeader, Plain};

use crate::format::*;
use crate::pixels;

/// `Data1` of the GUIDs of GDI+'s image formats (Learn, "Image File Format
/// Constants"); the rest is the same in each.
pub mod kind {
    pub const BMP: u32 = 0xB96B_3CAB;
    pub const JPEG: u32 = 0xB96B_3CAE;
    pub const PNG: u32 = 0xB96B_3CAF;
    pub const GIF: u32 = 0xB96B_3CB0;
    pub const ICON: u32 = 0xB96B_3CB5;
}

/// The most pixels of a picture, and the longest side.
const MOST: u64 = 1 << 28;
const SIDE: u32 = 1 << 16;

/// A decoded picture: rows of whole `u32`s, the top one first.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub kind: u32,
    pub dpi: (f32, f32),
    pub palette: Vec<u32>,
    pub rows: Vec<u8>,
}

/// The bytes of a row, a multiple of four.
pub fn stride(format: u32, width: u32) -> u64 {
    (u64::from(pixels::bits(format).unwrap_or(0)) * u64::from(width)).div_ceil(32) * 4
}

impl Picture {
    fn new(width: u32, height: u32, format: u32, kind: u32) -> Option<Picture> {
        let fits = (1..=SIDE).contains(&width) && (1..=SIDE).contains(&height);
        if !fits || u64::from(width) * u64::from(height) > MOST {
            return None;
        }
        let rows = vec![0; (stride(format, width) * u64::from(height)) as usize];
        Some(Picture { width, height, format, kind, dpi: (96.0, 96.0), palette: Vec::new(), rows })
    }

    pub fn stride(&self) -> usize {
        stride(self.format, self.width) as usize
    }

    /// The picture's colours, row by row.
    fn colours(&self) -> Vec<u32> {
        let read = |row| pixels::read(self.format, row, 0, self.width, &self.palette);
        self.rows.chunks_exact(self.stride()).flat_map(read).collect()
    }

    fn put(&mut self, colours: &[u32]) {
        let (stride, width) = (self.stride(), self.width as usize);
        for (row, c) in self.rows.chunks_exact_mut(stride).zip(colours.chunks_exact(width)) {
            pixels::write(self.format, row, 0, c, &self.palette);
        }
    }
}

fn u16_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?).into())
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// The picture in `file`. The decoders are given what a program found
/// anywhere, so a panic in one is a damaged file too.
pub fn decode(file: &[u8]) -> Option<Picture> {
    std::panic::catch_unwind(|| match image::kind(file)? {
        Kind::Png => png(file, kind::PNG),
        Kind::Jpeg => jpeg(file),
        Kind::Gif => gif(file),
        Kind::Bitmap => bmp(file),
        Kind::Icon | Kind::Cursor => icon(file),
        _ => None,
    })
    .ok()
    .flatten()
}

/// The pixels of each metre in the pHYs chunk, as dots per inch.
fn png_dpi(file: &[u8]) -> Option<(f32, f32)> {
    let mut rest = file.get(8..)?;
    loop {
        let (len, after) = rest.split_first_chunk::<4>()?;
        let (kind, after) = after.split_first_chunk::<4>()?;
        let len = u32::from_be_bytes(*len) as usize;
        let body = after.get(..len)?;
        match kind {
            b"pHYs" if len == 9 && body[8] == 1 => {
                let dpi = |b: [u8; 4]| (f64::from(u32::from_be_bytes(b)) * 0.0254) as f32;
                let each = body.as_chunks::<4>().0;
                return Some((dpi(each[0]), dpi(each[1]))).filter(|d| d.0 > 0.0 && d.1 > 0.0);
            }
            b"IDAT" => return None,
            _ => rest = after.get(len + 4..)?,
        }
    }
}

fn png(file: &[u8], kind: u32) -> Option<Picture> {
    let options = DecoderOptions::new_safe()
        .set_max_width(SIDE as usize)
        .set_max_height(SIDE as usize)
        .png_set_strip_to_8bit(true)
        .png_set_decode_animated(false);
    let mut decoder = PngDecoder::new_with_options(ZCursor::new(file), options);
    decoder.decode_headers().ok()?;
    let (width, height) = decoder.dimensions()?;
    if width as u64 * height as u64 > MOST {
        return None;
    }
    let raw = decoder.decode_raw().ok()?;
    let space = decoder.colorspace()?;
    // The bytes of a pixel, and its alpha, red, green and blue.
    type Parts = fn(&[u8]) -> [u8; 4];
    let (n, colour): (usize, Parts) = match space {
        ColorSpace::Luma => (1, |p| [255, p[0], p[0], p[0]]),
        ColorSpace::LumaA => (2, |p| [p[1], p[0], p[0], p[0]]),
        ColorSpace::RGB => (3, |p| [255, p[0], p[1], p[2]]),
        ColorSpace::RGBA => (4, |p| [p[3], p[0], p[1], p[2]]),
        _ => return None,
    };
    if raw.len() < width * height * n {
        return None;
    }
    let format = if space == ColorSpace::RGB { RGB24 } else { ARGB32 };
    let mut picture = Picture::new(width as u32, height as u32, format, kind)?;
    let colours: Vec<u32> = raw.chunks_exact(n).map(|p| u32::from_be_bytes(colour(p))).collect();
    picture.put(&colours);
    picture.dpi = png_dpi(file).unwrap_or(picture.dpi);
    Some(picture)
}

fn jpeg(file: &[u8]) -> Option<Picture> {
    let jpeg = Jpeg::parse(file).ok()?;
    let mut dib = vec![0; usize::try_from(jpeg.dib_size()).ok()?];
    jpeg.dib(&mut dib).ok()?;
    let mut picture = from_dib(&dib, 40, kind::JPEG)?;
    // JFIF's density, in dots per inch (1) or per centimetre (2).
    if file.get(6..11) == Some(b"JFIF\0") {
        let at = |i: usize| f32::from(u16::from_be_bytes([file[i], file[i + 1]]));
        let unit = match file.get(13..18).map(|b| b[0]) {
            Some(1) => 1.0,
            Some(2) => 2.54,
            _ => 0.0,
        };
        if unit != 0.0 && at(14) > 0.0 && at(16) > 0.0 {
            picture.dpi = (at(14) * unit, at(16) * unit);
        }
    }
    Some(picture)
}

/// The transparent colour that a graphic control extension gives the first
/// image.
fn gif_transparent(file: &[u8]) -> Option<u8> {
    let flags = *file.get(10)?;
    let mut at = 13 + if flags & 0x80 != 0 { 3 << ((flags & 7) + 1) } else { 0 };
    let mut found = None;
    while file.get(at) == Some(&0x21) {
        if let Some([0xF9, 4, flags, _, _, index]) = file.get(at + 1..at + 7) {
            found = (flags & 1 != 0).then_some(*index);
        }
        at += 2;
        while let Some(&n) = file.get(at) {
            at += usize::from(n) + 1;
            if n == 0 {
                break;
            }
        }
    }
    found
}

fn gif(file: &[u8]) -> Option<Picture> {
    let gif = Gif::parse(file)?;
    let mut dib = vec![0; usize::try_from(gif.dib_size()).ok()?];
    gif.dib(&mut dib);
    let mut picture = from_dib(&dib, 40 + 256 * 4, kind::GIF)?;
    if let Some(c) = gif_transparent(file).and_then(|i| picture.palette.get_mut(usize::from(i))) {
        *c = 0;
    }
    Some(picture)
}

fn bmp(file: &[u8]) -> Option<Picture> {
    let bits = u32_at(file, 10)? as usize; // byte-offset: bfOffBits of the packed BITMAPFILEHEADER
    let dib = file.get(14..)?;
    from_dib(dib, bits.checked_sub(14)?, kind::BMP)
}

/// The picture of a DIB whose pixels are at `bits`.
fn from_dib(dib: &[u8], bits: usize, kind: u32) -> Option<Picture> {
    let size = u32::read_from(dib)? as usize;
    let core = size == BitmapCoreHeader::SIZE;
    let info = if core {
        let h = BitmapCoreHeader::read_from(dib)?;
        BitmapInfoHeader {
            width: h.width.into(),
            height: h.height.into(),
            bit_count: h.bit_count,
            ..BitmapInfoHeader::default()
        }
    } else {
        BitmapInfoHeader::read_from(dib).filter(|_| size >= BitmapInfoHeader::SIZE)?
    };
    let BitmapInfoHeader { width, height, bit_count: depth, compression: packing, .. } = info;
    if width <= 0 {
        return None;
    }
    const BITFIELDS: u32 = 3;
    let masks = (packing == BITFIELDS).then(|| <[u32; 3]>::read_from(dib.get(BitmapInfoHeader::SIZE..)?));
    let format = match (depth, packing, masks) {
        (1, 0, _) => INDEXED1,
        (4, 0 | 2, _) => INDEXED4,
        (8, 0 | 1, _) => INDEXED8,
        (16, 0, _) | (16, _, Some(Some([0x7C00, 0x3E0, 0x1F]))) => RGB555,
        (16, _, Some(Some([0xF800, 0x7E0, 0x1F]))) => RGB565,
        (24, 0, _) => RGB24,
        (32, 0, _) | (32, _, Some(Some([0xFF_0000, 0xFF00, 0xFF]))) => RGB32,
        _ => return None,
    };
    let mut picture = Picture::new(width as u32, height.unsigned_abs(), format, kind)?;
    if depth <= 8 {
        let used = info.clr_used;
        let count = if used == 0 || used > 1 << depth { 1 << depth } else { used } as usize;
        let one = if core { 3 } else { 4 };
        let table = dib.get(size..)?;
        let entry = |c: &[u8]| u32::from_be_bytes([255, c[2], c[1], c[0]]);
        picture.palette = table.chunks_exact(one).take(count).map(entry).collect();
    }
    let (x, y) = (info.x_pels_per_meter, info.y_pels_per_meter);
    if x > 0 && y > 0 && (x | y) < 1 << 24 {
        let dpi = |v: i32| (f64::from(v) * 0.0254) as f32;
        picture.dpi = (dpi(x), dpi(y));
    }
    let (stride, data) = (picture.stride(), dib.get(bits..)?);
    let unpacked;
    let data = if matches!(packing, 1 | 2) {
        unpacked = run_lengths(data, picture.width as usize, picture.height as usize, stride, depth == 4);
        &unpacked[..]
    } else {
        data
    };
    let rows = picture.rows.chunks_exact_mut(stride);
    let from = data.chunks_exact(stride);
    // A file that is cut off has no picture (inferred).
    if from.len() < rows.len() {
        return None;
    }
    let copy = |(to, from): (&mut [u8], &[u8])| to.copy_from_slice(from);
    if height > 0 {
        rows.rev().zip(from).for_each(copy)
    } else {
        rows.zip(from).for_each(copy)
    }
    Some(picture)
}

/// The pixels of `BI_RLE8` or, with `four`, `BI_RLE4` (Learn, "Bitmap
/// Compression"), the last row first.
fn run_lengths(data: &[u8], width: usize, height: usize, stride: usize, four: bool) -> Vec<u8> {
    let mut out = vec![0u8; stride * height];
    let (mut x, mut y) = (0, 0);
    let mut put = |x: usize, y: usize, v: u8| {
        if x < width && y < height {
            let at = y * stride;
            match four {
                true if x.is_multiple_of(2) => out[at + x / 2] |= v << 4,
                true => out[at + x / 2] |= v & 15,
                false => out[at + x] = v,
            }
        }
    };
    let nibble = |b: u8, i: usize| if i.is_multiple_of(2) { b >> 4 } else { b & 15 };
    let mut rest = data;
    while let [n, v, more @ ..] = rest {
        rest = more;
        match (*n, *v) {
            (0, 0) => (x, y) = (0, y + 1),
            (0, 1) => break,
            (0, 2) => {
                let [dx, dy, more @ ..] = rest else { break };
                (x, y, rest) = (x + usize::from(*dx), y + usize::from(*dy), more);
            }
            (0, n) => {
                let n = usize::from(n);
                let bytes = if four { n.div_ceil(2) } else { n };
                let Some((run, more)) = rest.split_at_checked(bytes.next_multiple_of(2)) else { break };
                for i in 0..n {
                    put(x + i, y, if four { nibble(run[i / 2], i) } else { run[i] });
                }
                (x, rest) = (x + n, more);
            }
            (n, v) => {
                for i in 0..usize::from(n) {
                    put(x + i, y, if four { nibble(v, i) } else { v });
                }
                x += usize::from(n);
            }
        }
    }
    out
}

/// The largest image of an icon, with the most colours, as its colour image
/// through its mask.
fn icon(file: &[u8]) -> Option<Picture> {
    // The file's own packed structures: an ICONDIR of 6 bytes with its count
    // at 4, then ICONDIRENTRYs of 16: width, height, colours, reserved,
    // planes, bits per pixel at 6, size at 8, place at 12.
    let count = u16_at(file, 4)? as usize; // byte-offset: idCount
    let entries = (0..count).filter_map(|i| file.get(6 + 16 * i..22 + 16 * i));
    let side = |b: u8| if b == 0 { 256 } else { u32::from(b) };
    let best = entries.max_by_key(|e| (side(e[0]) * side(e[1]), u16_at(e, 6)))?; // byte-offset: wBitCount
    let at = u32_at(best, 12)? as usize; // byte-offset: dwImageOffset
    let len = u32_at(best, 8)? as usize; // byte-offset: dwBytesInRes
    let image = file.get(at..at.checked_add(len)?)?;
    if image.starts_with(b"\x89PNG") {
        let mut whole = png(image, kind::ICON)?;
        if whole.format != ARGB32 {
            let colours = whole.colours();
            whole = Picture { dpi: whole.dpi, ..Picture::new(whole.width, whole.height, ARGB32, kind::ICON)? };
            whole.put(&colours);
        }
        return Some(whole);
    }
    // Its height is the image's and the mask's together.
    let head = BitmapInfoHeader::read_from(image)?;
    let (width, height) = (u32::try_from(head.width).ok()?, u32::try_from(head.height).ok()? / 2);
    let (size, depth, used) = (head.size as usize, head.bit_count, head.clr_used as usize);
    let mut dib = image.to_vec();
    BitmapInfoHeader { height: height as i32, ..head }.write_to(&mut dib);
    let colours = match depth {
        1..=8 if used == 0 => 1 << depth,
        1..=8 => used,
        _ => 0,
    };
    let bits = size.checked_add(colours.checked_mul(4)?)?;
    let mut inner = from_dib(&dib, bits, kind::ICON)?;
    if inner.format == RGB32 {
        inner.format = ARGB32;
    }
    let mut argb = inner.colours();
    // An image of 32 bits has its own alpha, unless it has none at all.
    if inner.format != ARGB32 || argb.iter().all(|c| c >> 24 == 0) {
        let mask = image.get(bits + inner.rows.len()..)?;
        let row = stride(INDEXED1, width) as usize;
        for (y, line) in argb.chunks_exact_mut(width as usize).enumerate() {
            let from = mask.get((height as usize - 1 - y) * row..)?.get(..row)?;
            for (x, c) in line.iter_mut().enumerate() {
                let hidden = from[x / 8] >> (7 - x % 8) & 1 != 0;
                *c = if hidden { 0 } else { *c | 0xFF00_0000 };
            }
        }
    }
    let mut whole = Picture::new(width, height, ARGB32, kind::ICON)?;
    whole.put(&argb);
    Some(whole)
}

#[cfg(test)]
mod tests;
