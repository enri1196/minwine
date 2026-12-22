//! Pixel formats, bitmap layouts and the bits behind them.
//!
//! A raw pixel is the value as stored (an index, a 16-bit word, 24 or 32
//! bits); an RGB value is `0x00RRGGBB`. Raster operations work on raw
//! values of the destination's format, which is how Windows applies them:
//! on a 32 bpp DIB every one of the 32 bits takes part (run r1: DSTINVERT
//! turns a top byte 0xAA into 0x55, WHITENESS writes 0xFFFFFFFF).

use guest_mem::GuestMemory;

/// Where a bitmap's bits are not readable or writable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault;

/// Bitmap storage: owned memory or a range of guest memory.
pub trait Bits {
    fn read(&self, at: u64, buf: &mut [u8]) -> Result<(), Fault>;
    fn write(&mut self, at: u64, data: &[u8]) -> Result<(), Fault>;
    /// Exchange every byte with `data`, of the same length, without
    /// copying (D741): `false` (nothing done) where the bits cannot be
    /// exchanged, as guest memory cannot.
    fn swap_whole(&mut self, data: &mut Vec<u8>) -> bool {
        let _ = data;
        false
    }
}

impl Bits for Vec<u8> {
    fn swap_whole(&mut self, data: &mut Vec<u8>) -> bool {
        if data.len() != self.len() {
            return false;
        }
        std::mem::swap(self, data);
        true
    }
    fn read(&self, at: u64, buf: &mut [u8]) -> Result<(), Fault> {
        let at = usize::try_from(at).map_err(|_| Fault)?;
        let s = self.get(at..at.checked_add(buf.len()).ok_or(Fault)?).ok_or(Fault)?;
        buf.copy_from_slice(s);
        Ok(())
    }
    fn write(&mut self, at: u64, data: &[u8]) -> Result<(), Fault> {
        let at = usize::try_from(at).map_err(|_| Fault)?;
        let s = self.get_mut(at..at.checked_add(data.len()).ok_or(Fault)?).ok_or(Fault)?;
        s.copy_from_slice(data);
        Ok(())
    }
}

/// Bits in guest memory (a DIB section's, or a program's packed DIB): every
/// access is a guarded copy, so a bad pointer is an error, never a host
/// fault (Task 24 instruction 2).
#[derive(Clone, Copy)]
pub struct GuestBits<'a> {
    pub mem: &'a dyn GuestMemory,
    pub base: u64,
    pub len: u64,
}

impl std::fmt::Debug for GuestBits<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GuestBits({:#x}, {})", self.base, self.len)
    }
}

impl GuestBits<'_> {
    pub(crate) fn addr(&self, at: u64, n: usize) -> Result<u64, Fault> {
        let end = at.checked_add(n as u64).ok_or(Fault)?;
        if end > self.len {
            return Err(Fault);
        }
        self.base.checked_add(at).ok_or(Fault)
    }
}

impl Bits for GuestBits<'_> {
    fn read(&self, at: u64, buf: &mut [u8]) -> Result<(), Fault> {
        let a = self.addr(at, buf.len())?;
        self.mem.read(a, buf).map_err(|_| Fault)
    }
    fn write(&mut self, at: u64, data: &[u8]) -> Result<(), Fault> {
        let a = self.addr(at, data.len())?;
        self.mem.write(a, data).map_err(|_| Fault)
    }
}

/// How rows are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    /// Bytes per row.
    pub stride: u32,
    /// Row 0 first in memory (a negative DIB height).
    pub top_down: bool,
}

impl Layout {
    /// The byte offset of row `y` (0 is the top row).
    pub fn row(&self, y: u32) -> u64 {
        let r = if self.top_down { y } else { self.height - 1 - y };
        u64::from(r) * u64::from(self.stride)
    }

    pub fn size(&self) -> u64 {
        u64::from(self.stride) * u64::from(self.height)
    }

    pub fn bounds(&self) -> crate::rect::Rect {
        crate::rect::Rect::sized(self.width as i32, self.height as i32)
    }
}

/// DIB rows are 4-byte aligned; DDB rows 2-byte aligned (run r1:
/// bitmap-object-24bpp wb=10, dib-object-rgb-24 wb=16).
pub fn dib_stride(width: u32, bpp: u32) -> Option<u32> {
    let bits = u64::from(width).checked_mul(u64::from(bpp))?;
    u32::try_from(bits.checked_add(31)? / 32 * 4).ok()
}

pub fn ddb_stride(width: u32, bpp: u32) -> Option<u32> {
    let bits = u64::from(width).checked_mul(u64::from(bpp))?;
    u32::try_from(bits.checked_add(15)? / 16 * 2).ok()
}

/// A pixel format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pixel {
    /// A monochrome DDB: 0 is the text colour (black), 1 the background
    /// colour (white). Neither colour can be changed in this subset.
    Mono,
    /// A 1, 4 or 8 bpp colour table (RGB values).
    Indexed {
        bpp: u8,
        table: Vec<u32>,
    },
    /// 16 or 32 bpp with channel masks (BI_BITFIELDS, and 16 bpp BI_RGB
    /// as 5-5-5).
    Masks {
        bpp: u8,
        r: u32,
        g: u32,
        b: u32,
    },
    Rgb24,
    /// 32 bpp BI_RGB, and BI_BITFIELDS 0xFF0000/0xFF00/0xFF, which Windows
    /// treats the same (run r1: from-32bf and to-32bf copy the top byte).
    Rgb32,
}

pub const MASKS_555: [u32; 3] = [0x7C00, 0x03E0, 0x001F];

impl Pixel {
    /// A masks format, the 8-8-8 one as [`Pixel::Rgb32`].
    pub fn masks(bpp: u8, m: [u32; 3]) -> Pixel {
        if bpp == 32 && m == [0xFF0000, 0xFF00, 0xFF] {
            Pixel::Rgb32
        } else {
            Pixel::Masks { bpp, r: m[0], g: m[1], b: m[2] }
        }
    }

    pub fn bpp(&self) -> u32 {
        match self {
            Pixel::Mono => 1,
            Pixel::Indexed { bpp, .. } | Pixel::Masks { bpp, .. } => u32::from(*bpp),
            Pixel::Rgb24 => 24,
            Pixel::Rgb32 => 32,
        }
    }

    /// The bits a raw value has.
    pub fn raw_mask(&self) -> u32 {
        match self.bpp() {
            32 => u32::MAX,
            b => (1u32 << b) - 1,
        }
    }

    /// Raw to RGB.
    pub fn decode(&self, raw: u32) -> u32 {
        match self {
            Pixel::Mono => {
                if raw & 1 != 0 {
                    0xFFFFFF
                } else {
                    0
                }
            }
            Pixel::Indexed { table, .. } => table.get(raw as usize).copied().unwrap_or(0) & 0xFFFFFF,
            Pixel::Masks { r, g, b, .. } => (channel(raw, *r) << 16) | (channel(raw, *g) << 8) | channel(raw, *b),
            Pixel::Rgb24 | Pixel::Rgb32 => raw & 0xFFFFFF,
        }
    }

    /// RGB to raw: the nearest table entry, truncated channels, or for a
    /// monochrome bitmap 1 for the background colour only (run r1, mono-to:
    /// 0xFFFFFE is black).
    pub fn encode(&self, rgb: u32) -> u32 {
        let rgb = rgb & 0xFFFFFF;
        match self {
            Pixel::Mono => u32::from(rgb == 0xFFFFFF),
            Pixel::Indexed { table, .. } => nearest(table, rgb),
            Pixel::Masks { r, g, b, .. } => {
                put_channel(rgb >> 16 & 0xFF, *r) | put_channel(rgb >> 8 & 0xFF, *g) | put_channel(rgb & 0xFF, *b)
            }
            Pixel::Rgb24 | Pixel::Rgb32 => rgb,
        }
    }
}

/// The span of a mask: (shift, width).
fn span(mask: u32) -> (u32, u32) {
    if mask == 0 {
        return (0, 0);
    }
    let shift = mask.trailing_zeros();
    (shift, 32 - mask.leading_zeros() - shift)
}

/// A channel to 8 bits, its top bits repeated below (run r1, from-16:
/// 5 bits 0b01001 are 0x4A; from-565: 6 bits are `v << 2 | v >> 4`).
fn channel(raw: u32, mask: u32) -> u32 {
    let (shift, n) = span(mask);
    if n == 0 {
        return 0;
    }
    let v = (raw & mask) >> shift;
    if n >= 8 {
        return v >> (n - 8) & 0xFF;
    }
    let mut out = 0;
    let mut have = 0;
    while have < 8 {
        out = out << n | v;
        have += n;
    }
    out >> (have - 8)
}

/// An 8-bit channel into a mask, truncated (run r1, to-16: 0x80 is 0x10).
fn put_channel(v: u32, mask: u32) -> u32 {
    let (shift, n) = span(mask);
    if n == 0 {
        return 0;
    }
    let x = if n >= 8 { v << (n - 8) } else { v >> (8 - n) };
    (x << shift) & mask
}

/// The nearest colour, the first on a tie (run r1, to-1: white and black
/// between blue and green take index 0; to-1bw: 0x808080 is white).
pub fn nearest(table: &[u32], rgb: u32) -> u32 {
    let d = |c: u32| {
        let dr = (c >> 16 & 0xFF) as i32 - (rgb >> 16 & 0xFF) as i32;
        let dg = (c >> 8 & 0xFF) as i32 - (rgb >> 8 & 0xFF) as i32;
        let db = (c & 0xFF) as i32 - (rgb & 0xFF) as i32;
        dr * dr + dg * dg + db * db
    };
    let mut best = (0u32, i32::MAX);
    for (i, &c) in table.iter().enumerate() {
        let x = d(c);
        if x < best.1 {
            best = (i as u32, x);
        }
    }
    best.0
}

/// The 20 static colours of `DEFAULT_PALETTE` (Microsoft's documented
/// system palette entries), and the 16 colours of a 4 bpp device.
pub const DEFAULT_PALETTE: [u32; 20] = [
    0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xC0C0C0, 0xC0DCC0, 0xA6CAF0, 0xFFFBF0,
    0xA0A0A4, 0x808080, 0xFF0000, 0x00FF00, 0xFFFF00, 0x0000FF, 0xFF00FF, 0x00FFFF, 0xFFFFFF,
];
pub const VGA_PALETTE: [u32; 16] = [
    0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0xFF0000, 0x00FF00,
    0xFFFF00, 0x0000FF, 0xFF00FF, 0x00FFFF, 0xFFFFFF,
];

/// The 8x8 ordered-dither matrix Windows uses for solid brushes on
/// monochrome bitmaps (run r2, mono-dither-*: a pixel is white when the
/// brush's luminance exceeds `4 * m + 2`).
const BAYER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// A solid brush's monochrome pixel at device `(x, y)`.
pub fn dither_mono(rgb: u32, x: i32, y: i32) -> u32 {
    let (r, g, b) = (rgb >> 16 & 0xFF, rgb >> 8 & 0xFF, rgb & 0xFF);
    let luma = (r * 30 + g * 59 + b * 11) / 100;
    let m = u32::from(BAYER[y.rem_euclid(8) as usize][x.rem_euclid(8) as usize]);
    u32::from(luma > 4 * m + 2)
}

/// Raw values of row `y`, pixels `x0..x1`.
pub fn read_row(bits: &dyn Bits, l: &Layout, bpp: u32, y: u32, x0: u32, x1: u32) -> Result<Vec<u32>, Fault> {
    let mut out = Vec::new();
    read_row_into(bits, l, bpp, y, x0, x1, &mut Vec::new(), &mut out)?;
    Ok(out)
}

/// [`read_row`] into `out` (replacing its contents), with `scratch` for
/// the row's bytes: a caller reading many rows reuses both (D741).
#[allow(clippy::too_many_arguments)]
pub fn read_row_into(
    bits: &dyn Bits,
    l: &Layout,
    bpp: u32,
    y: u32,
    x0: u32,
    x1: u32,
    scratch: &mut Vec<u8>,
    out: &mut Vec<u32>,
) -> Result<(), Fault> {
    let (b0, b1) = byte_span(bpp, x0, x1);
    scratch.clear();
    scratch.resize((b1 - b0) as usize, 0);
    bits.read(l.row(y) + b0, scratch)?;
    out.clear();
    unpack(scratch, bpp, x0, x1, out);
    Ok(())
}

/// The raw values of pixels `x0..x1` from `buf`, the bytes of their span
/// ([`byte_span`]). Whole-byte depths are unpacked a pixel's bytes at a
/// time; the result is [`get`]'s for every pixel (D741).
fn unpack(buf: &[u8], bpp: u32, x0: u32, x1: u32, out: &mut Vec<u32>) {
    match bpp {
        8 => out.extend(buf.iter().map(|&b| u32::from(b))),
        16 => out.extend(buf.as_chunks::<2>().0.iter().map(|c| u32::from(u16::from_le_bytes(*c)))),
        24 => out.extend(buf.as_chunks::<3>().0.iter().map(|&[a, b, c]| u32::from_le_bytes([a, b, c, 0]))),
        32 => out.extend(buf.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c))),
        _ => {
            let b0 = u64::from(x0) * u64::from(bpp) / 8;
            out.extend((x0..x1).map(|x| get(buf, bpp, x, b0)));
        }
    }
}

/// Write raw values of row `y` from pixel `x0` on; bytes shared with
/// pixels outside are read first and kept.
pub fn write_row(bits: &mut dyn Bits, l: &Layout, bpp: u32, y: u32, x0: u32, vals: &[u32]) -> Result<(), Fault> {
    write_row_with(bits, l, bpp, y, x0, vals, &mut Vec::new())
}

/// [`write_row`] with `scratch` for the row's bytes, reused across rows
/// (D741).
pub fn write_row_with(
    bits: &mut dyn Bits,
    l: &Layout,
    bpp: u32,
    y: u32,
    x0: u32,
    vals: &[u32],
    scratch: &mut Vec<u8>,
) -> Result<(), Fault> {
    let x1 = x0 + vals.len() as u32;
    let (b0, b1) = byte_span(bpp, x0, x1);
    scratch.clear();
    scratch.resize((b1 - b0) as usize, 0);
    let at = l.row(y) + b0;
    match bpp {
        // Whole bytes: every byte of the span is written (D741).
        8 => scratch.iter_mut().zip(vals).for_each(|(b, &v)| *b = v as u8),
        16 => scratch.as_chunks_mut::<2>().0.iter_mut().zip(vals).for_each(|(c, &v)| *c = (v as u16).to_le_bytes()),
        24 => scratch
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(vals)
            .for_each(|(c, &v)| c.copy_from_slice(&v.to_le_bytes()[..3])),
        32 => scratch.as_chunks_mut::<4>().0.iter_mut().zip(vals).for_each(|(c, &v)| *c = v.to_le_bytes()),
        _ => {
            if bpp < 8 {
                bits.read(at, scratch)?;
            }
            for (i, &v) in vals.iter().enumerate() {
                put(scratch, bpp, x0 + i as u32, b0, v);
            }
        }
    }
    bits.write(at, scratch)
}

fn byte_span(bpp: u32, x0: u32, x1: u32) -> (u64, u64) {
    let b0 = u64::from(x0) * u64::from(bpp) / 8;
    let b1 = (u64::from(x1) * u64::from(bpp)).div_ceil(8);
    (b0, b1)
}

fn get(buf: &[u8], bpp: u32, x: u32, b0: u64) -> u32 {
    let bit = u64::from(x) * u64::from(bpp);
    let i = (bit / 8 - b0) as usize;
    match bpp {
        1 | 4 => {
            let shift = 8 - bpp - (bit % 8) as u32;
            u32::from(buf[i] >> shift) & ((1 << bpp) - 1)
        }
        8 => u32::from(buf[i]),
        16 => u32::from(u16::from_le_bytes([buf[i], buf[i + 1]])),
        24 => u32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], 0]),
        _ => u32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]),
    }
}

fn put(buf: &mut [u8], bpp: u32, x: u32, b0: u64, v: u32) {
    let bit = u64::from(x) * u64::from(bpp);
    let i = (bit / 8 - b0) as usize;
    match bpp {
        1 | 4 => {
            let shift = 8 - bpp - (bit % 8) as u32;
            let m = (((1u32 << bpp) - 1) << shift) as u8;
            buf[i] = (buf[i] & !m) | ((v << shift) as u8 & m);
        }
        8 => buf[i] = v as u8,
        16 => buf[i..i + 2].copy_from_slice(&(v as u16).to_le_bytes()),
        24 => buf[i..i + 3].copy_from_slice(&v.to_le_bytes()[..3]),
        _ => buf[i..i + 4].copy_from_slice(&v.to_le_bytes()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_expand_and_truncate_as_native_runs_show() {
        let p555 = Pixel::masks(16, MASKS_555);
        assert_eq!(p555.encode(0xFFFFFF), 0x7FFF);
        assert_eq!(p555.encode(0x808080), 0x4210);
        assert_eq!(p555.encode(0x996633), 0x4D86);
        assert_eq!(p555.decode(0x4D86) >> 16, (19 << 3) | (19 >> 2));
        let p565 = Pixel::masks(16, [0xF800, 0x7E0, 0x1F]);
        assert_eq!(p565.encode(0x808080), 0x8410);
        assert_eq!(p565.decode(0xFFFF), 0xFFFFFF);
        assert_eq!(Pixel::masks(32, [0xFF0000, 0xFF00, 0xFF]), Pixel::Rgb32);
        let bgr = Pixel::masks(32, [0xFF, 0xFF00, 0xFF0000]);
        assert_eq!(bgr.encode(0x123456), 0x563412);
    }

    #[test]
    fn rows_of_every_depth_round_trip_and_keep_neighbours() {
        for bpp in [1, 4, 8, 16, 24, 32] {
            let l = Layout { width: 13, height: 2, stride: dib_stride(13, bpp).unwrap(), top_down: false };
            let mut v = vec![0xA5u8; l.size() as usize];
            let mask = if bpp == 32 { u32::MAX } else { (1 << bpp) - 1 };
            let vals: Vec<u32> = (0..5u32).map(|i| i.wrapping_mul(0x9E37_79B9) & mask).collect();
            write_row(&mut v, &l, bpp, 1, 3, &vals).unwrap();
            assert_eq!(read_row(&v, &l, bpp, 1, 3, 8).unwrap(), vals, "{bpp}");
            // Pixels 0..3 and 8.. and row 0 are untouched.
            let before = read_row(&vec![0xA5u8; l.size() as usize], &l, bpp, 1, 0, 3).unwrap();
            assert_eq!(read_row(&v, &l, bpp, 1, 0, 3).unwrap(), before);
            assert!(v[l.row(0) as usize..][..l.stride as usize].iter().all(|&b| b == 0xA5));
        }
        let l = Layout { width: 4, height: 1, stride: 16, top_down: true };
        assert_eq!(read_row(&vec![0u8; 8], &l, 32, 0, 0, 4), Err(Fault));
    }

    /// D741: whole-byte rows unpacked and packed in bulk give what the
    /// per-pixel [`get`] and [`put`] give, at every depth, offset and
    /// length, and keep the bytes outside the span.
    #[test]
    fn bulk_rows_equal_pixel_by_pixel() {
        let mut seed = 0x00D7_4100_0000_0004u64;
        let mut next = move || {
            seed ^= seed >> 12;
            seed ^= seed << 25;
            seed ^= seed >> 27;
            seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
        };
        let (mut scratch, mut out) = (Vec::new(), Vec::new());
        for _ in 0..4000 {
            let bpp = [1, 4, 8, 16, 24, 32][(next() % 6) as usize];
            let width = (next() % 40 + 1) as u32;
            let l = Layout { width, height: 3, stride: dib_stride(width, bpp).unwrap(), top_down: next() % 2 == 0 };
            let bits: Vec<u8> = (0..l.size()).map(|_| next() as u8).collect();
            let x0 = (next() % u64::from(width)) as u32;
            let x1 = x0 + (next() % u64::from(width - x0 + 1)) as u32;
            let y = (next() % 3) as u32;
            // Reading.
            let (b0, b1) = byte_span(bpp, x0, x1);
            let span = &bits[(l.row(y) + b0) as usize..(l.row(y) + b1) as usize];
            let want: Vec<u32> = (x0..x1).map(|x| get(span, bpp, x, b0)).collect();
            read_row_into(&bits, &l, bpp, y, x0, x1, &mut scratch, &mut out).unwrap();
            assert_eq!(out, want, "{bpp} bpp, {x0}..{x1}");
            assert_eq!(read_row(&bits, &l, bpp, y, x0, x1).unwrap(), want);
            // Writing.
            let mask = if bpp == 32 { u32::MAX } else { (1 << bpp) - 1 };
            let vals: Vec<u32> = (x0..x1).map(|_| next() as u32 & mask).collect();
            let mut expect = bits.clone();
            let at = (l.row(y) + b0) as usize;
            let mut buf = expect[at..at + (b1 - b0) as usize].to_vec();
            for (i, &v) in vals.iter().enumerate() {
                put(&mut buf, bpp, x0 + i as u32, b0, v);
            }
            expect[at..at + buf.len()].copy_from_slice(&buf);
            let mut got = bits.clone();
            write_row_with(&mut got, &l, bpp, y, x0, &vals, &mut scratch).unwrap();
            assert_eq!(got, expect, "{bpp} bpp, {x0}..{x1}");
            let mut got = bits.clone();
            write_row(&mut got, &l, bpp, y, x0, &vals).unwrap();
            assert_eq!(got, expect);
        }
    }

    #[test]
    fn mono_dither_matches_native_counts() {
        // Run r2, mono-dither-*: white pixels per 8x8 block.
        let count = |rgb| (0..64).map(|i| dither_mono(rgb, i % 8, i / 8)).sum::<u32>();
        for (rgb, n) in [
            (0x808080, 32),
            (0xC0C0C0, 48),
            (0x404040, 16),
            (0x101010, 4),
            (0xF0F0F0, 60),
            (0xFEFEFE, 63),
            (0x010101, 0),
            (0x7F7F7F, 32),
            (0xFF0000, 19),
            (0x0000FF, 7),
            (0x00FF00, 37),
            (0x996633, 28),
        ] {
            assert_eq!(count(rgb), n, "{rgb:06x}");
        }
    }
}
