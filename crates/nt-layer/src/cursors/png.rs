//! PNG images in icon and cursor resources (D441): the Vista format, an
//! RT_ICON or RT_CURSOR image (or an `.ico` file's) stored as a whole PNG
//! file instead of a BITMAPINFOHEADER and its planes.
//!
//! The bytes come from the guest, so they are hostile. Before `zune-png`
//! sees them, [`decode`] walks the chunk list itself: every chunk must lie
//! inside the data, IHDR must come first and declare at most
//! [`MAX_SIDE`] pixels a side (refused before anything is allocated), the
//! critical chunks must be in the order the PNG specification sets, and an
//! unknown critical chunk fails the image. Only IHDR, PLTE, tRNS, IDAT and
//! IEND are handed on: ancillary chunks are dropped, so iCCP and zTXt
//! (compressed, unbounded) are never inflated and gAMA, cHRM, sRGB and
//! iCCP are ignored, and an APNG's frames are left out (its IDAT is the
//! default image). IDAT's inflation is bounded by zune-png from the
//! declared size. A grey or RGB image's tRNS colour is applied here, on the
//! full-precision samples. Any failure, a panic included, is a failed
//! image (`None`), as a bad image is on Windows.

use zune_png::PngDecoder;
use zune_png::zune_core::bit_depth::ByteEndian;
use zune_png::zune_core::bytestream::ZCursor;
use zune_png::zune_core::colorspace::ColorSpace;
use zune_png::zune_core::options::DecoderOptions;

/// The PNG signature.
pub const SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";

/// The largest width or height accepted: an icon directory entry's size is
/// a byte, 0 meaning 256 (ICONDIRENTRY, GRPICONDIRENTRY), and user32's DIB
/// images are limited to 256 the same way. At 256 x 256 the decoder's
/// largest buffer (16-bit RGBA) is 512 KiB.
pub const MAX_SIDE: u32 = 256;

/// Whether `data` starts as a PNG file does.
pub fn is_png(data: &[u8]) -> bool {
    data.starts_with(&SIGNATURE)
}

/// A decoded PNG image: its size and its pixels, top-down rows of B, G, R,
/// A bytes (straight alpha, as a 32-bpp icon DIB holds them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// What [`clean`] found in IHDR and tRNS.
#[derive(Clone, Copy, Debug)]
struct Header {
    width: u32,
    height: u32,
    depth: u8,
    colour: u8,
    /// A grey (one sample) or RGB (three samples) image's transparent
    /// colour, in the image's own bit depth.
    key: Option<[u16; 3]>,
}

fn be32(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// The PNG with only its critical chunks (and a palette image's tRNS), its
/// header; `None` for anything out of bounds, out of order or not allowed.
fn clean(d: &[u8]) -> Option<(Header, Vec<u8>)> {
    if !is_png(d) {
        return None;
    }
    let mut out = SIGNATURE.to_vec();
    let mut at = SIGNATURE.len();
    let mut hdr: Option<Header> = None;
    let mut palette: Option<usize> = None;
    let (mut trns, mut idat, mut idat_ended) = (false, false, false);
    loop {
        let len = be32(d, at)?;
        if len > 0x7FFF_FFFF {
            return None;
        }
        let end = at.checked_add(12)?.checked_add(len as usize)?;
        let whole = d.get(at..end)?;
        let ty: [u8; 4] = whole[4..8].try_into().ok()?;
        if !ty.iter().all(u8::is_ascii_alphabetic) {
            return None;
        }
        let body = &whole[8..whole.len() - 4];
        if idat && &ty != b"IDAT" {
            idat_ended = true;
        }
        let keep = match (&ty, hdr.as_mut()) {
            (b"IHDR", None) => {
                if len != 13 {
                    return None;
                }
                let (width, height) = (be32(body, 0)?, be32(body, 4)?);
                if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
                    return None;
                }
                let (depth, colour) = (body[8], body[9]);
                let allowed: &[u8] = match colour {
                    0 => &[1, 2, 4, 8, 16],
                    3 => &[1, 2, 4, 8],
                    2 | 4 | 6 => &[8, 16],
                    _ => return None,
                };
                if !allowed.contains(&depth) || body[10] != 0 || body[11] != 0 || body[12] > 1 {
                    return None;
                }
                hdr = Some(Header { width, height, depth, colour, key: None });
                true
            }
            (_, None) | (b"IHDR", Some(_)) => return None,
            (b"PLTE", Some(h)) => {
                if palette.is_some() || trns || idat || len == 0 || len % 3 != 0 || len > 768 {
                    return None;
                }
                match h.colour {
                    // A suggested palette of a true-colour image is not needed.
                    2 | 6 => false,
                    3 => {
                        palette = Some(len as usize / 3);
                        true
                    }
                    _ => return None,
                }
            }
            (b"tRNS", Some(h)) => {
                if trns || idat {
                    return None;
                }
                trns = true;
                let s = |i: usize| u16::from_be_bytes([body[2 * i], body[2 * i + 1]]);
                match (h.colour, len) {
                    (0, 2) => h.key = Some([s(0), 0, 0]),
                    (2, 6) => h.key = Some([s(0), s(1), s(2)]),
                    (3, n) if palette.is_some_and(|p| n as usize <= p) => {}
                    _ => return None,
                }
                h.colour == 3
            }
            (b"IDAT", Some(h)) => {
                if idat_ended || (h.colour == 3 && palette.is_none()) {
                    return None;
                }
                idat = true;
                true
            }
            (b"IEND", Some(_)) => {
                if !idat {
                    return None;
                }
                out.extend_from_slice(whole);
                return Some((hdr?, out));
            }
            // Another critical chunk (the type's first letter upper case).
            _ if ty[0] & 0x20 == 0 => return None,
            _ => false,
        };
        if keep {
            out.extend_from_slice(whole);
        }
        at = end;
    }
}

/// The 8-bit value of a `depth`-bit grey sample, as the decoder scales it.
fn scale_key(v: u16, depth: u8) -> Option<u8> {
    let max = (1u32 << depth) - 1;
    let v = u32::from(v);
    (v <= max).then(|| (v * 255 / max) as u8)
}

/// The image `data` holds, or `None` (see the module's rules).
pub fn decode(data: &[u8]) -> Option<Decoded> {
    let (h, png) = clean(data)?;
    std::panic::catch_unwind(|| convert(&h, &png)).ok().flatten()
}

fn convert(h: &Header, png: &[u8]) -> Option<Decoded> {
    let opts = DecoderOptions::new_safe()
        .set_max_width(MAX_SIDE as usize)
        .set_max_height(MAX_SIDE as usize)
        .set_byte_endian(ByteEndian::LE)
        .png_set_confirm_crc(true)
        .inflate_set_confirm_adler(true)
        .png_set_decode_animated(false);
    let mut dec = PngDecoder::new_with_options(ZCursor::new(png), opts);
    dec.decode_headers().ok()?;
    if dec.dimensions()? != (h.width as usize, h.height as usize) {
        return None;
    }
    let space = dec.colorspace()?;
    let raw = dec.decode_raw().ok()?;
    let wide = h.depth == 16;
    let n = space.num_components();
    let px = h.width as usize * h.height as usize;
    if raw.len() != px * n * if wide { 2 } else { 1 } {
        return None;
    }
    // Sample `i` of pixel `p`, at full precision.
    let sample = |p: usize, i: usize| -> u16 {
        let k = p * n + i;
        if wide { u16::from_le_bytes([raw[2 * k], raw[2 * k + 1]]) } else { u16::from(raw[k]) }
    };
    let byte = |v: u16| if wide { (v >> 8) as u8 } else { v as u8 };
    // The transparent colour in the decoded samples' terms.
    let key: Option<[u16; 3]> = h.key.and_then(|k| match (h.colour, h.depth) {
        (0, d) if d < 8 => scale_key(k[0], d).map(|v| [u16::from(v); 3]),
        (0, 8) => (k[0] <= 255).then_some([k[0]; 3]),
        (0, _) => Some([k[0]; 3]),
        (_, 8) => k.iter().all(|&v| v <= 255).then_some(k),
        _ => Some(k),
    });
    let mut bgra = Vec::with_capacity(4 * px);
    for p in 0..px {
        let (r, g, b, a) = match space {
            ColorSpace::Luma => {
                let v = sample(p, 0);
                (v, v, v, None)
            }
            ColorSpace::LumaA => {
                let v = sample(p, 0);
                (v, v, v, Some(sample(p, 1)))
            }
            ColorSpace::RGB => (sample(p, 0), sample(p, 1), sample(p, 2), None),
            ColorSpace::RGBA => (sample(p, 0), sample(p, 1), sample(p, 2), Some(sample(p, 3))),
            _ => return None,
        };
        let alpha = match a {
            Some(a) => byte(a),
            None if key.is_some_and(|k| [r, g, b] == k) => 0,
            None => 255,
        };
        bgra.extend_from_slice(&[byte(b), byte(g), byte(r), alpha]);
    }
    Some(Decoded { width: h.width, height: h.height, bgra })
}

#[cfg(test)]
mod tests;
