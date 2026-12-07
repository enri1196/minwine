//! GDI+'s PNG encoder (D744) over zune-png's `PngEncoder`: a bitmap's rows
//! as 8-bit RGBA (PixelFormat32bppARGB, straight alpha; 32bppPARGB
//! un-premultiplied) or 8-bit RGB (32bppRGB, 24bppRGB). The colour types
//! Windows writes are inferred. The file holds IHDR, IDAT and IEND.

use zune_png::PngEncoder;
use zune_png::zune_core::bit_depth::BitDepth;
use zune_png::zune_core::colorspace::ColorSpace;
use zune_png::zune_core::options::EncoderOptions;

use crate::compose::unpremultiply;
use crate::format;

/// Why a bitmap could not be encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A format the encoder does not take, or rows shorter than the size.
    Format,
    /// The encoder failed.
    Encoder,
}

/// Encode `height` rows of `width` pixels in GDI+ `fmt`, packed top row
/// first (`rows` holds `width * bytes(fmt)` bytes per row, B, G, R and
/// for 32 bpp A or an unused byte, as GDI+ lays pixels out in memory).
pub fn encode(rows: &[u8], width: u32, height: u32, fmt: u32) -> Result<Vec<u8>, Error> {
    let bpp = format::bytes(fmt).ok_or(Error::Format)? as usize;
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || rows.len() < w * h * bpp {
        return Err(Error::Format);
    }
    let alpha = matches!(fmt, format::ARGB32 | format::PARGB32);
    let mut data = Vec::with_capacity(w * h * if alpha { 4 } else { 3 });
    for px in rows[..w * h * bpp].chunks_exact(bpp) {
        match fmt {
            format::ARGB32 => data.extend_from_slice(&[px[2], px[1], px[0], px[3]]),
            format::PARGB32 => {
                let v = unpremultiply(u32::from_le_bytes([px[0], px[1], px[2], px[3]])).to_le_bytes();
                data.extend_from_slice(&[v[2], v[1], v[0], v[3]]);
            }
            _ => data.extend_from_slice(&[px[2], px[1], px[0]]),
        }
    }
    let opts = EncoderOptions::default()
        .set_width(w)
        .set_height(h)
        .set_depth(BitDepth::Eight)
        .set_colorspace(if alpha { ColorSpace::RGBA } else { ColorSpace::RGB });
    let mut out = Vec::new();
    PngEncoder::new(&data, opts).encode(&mut out).map_err(|_| Error::Encoder)?;
    Ok(out)
}

#[cfg(test)]
mod tests;
