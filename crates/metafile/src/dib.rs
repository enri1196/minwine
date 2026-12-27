//! The device-independent bitmaps in a record: a BITMAPINFO and its bits,
//! checked against the bytes the record has for them.

use crate::Fields;

pub const DIB_RGB_COLORS: u32 = 0;
pub const DIB_PAL_COLORS: u32 = 1;
/// No colour table: the values are the target's own (MS-EMF 2.1.9).
pub const DIB_PAL_INDICES: u32 = 2;
const BI_BITFIELDS: u32 = 3;
/// The largest side taken: what a bitmap here can have.
const MAX_SIDE: u32 = 1 << 24;

/// A DIB whose header, colour table and bits lie within the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dib<'a> {
    /// The header, its masks and its colour table.
    pub info: &'a [u8],
    pub bits: &'a [u8],
    pub usage: u32,
    pub width: u32,
    pub height: u32,
    /// The rows go from the top down.
    pub top_down: bool,
    pub bpp: u32,
    /// biCompression: BI_RGB (0) and BI_BITFIELDS (3) rows have a fixed
    /// length; the others' bits are coded.
    pub compression: u32,
}

/// The size of one colour in the table, `rgb` bytes for a colour itself.
fn entry(usage: u32, rgb: usize) -> usize {
    match usage {
        DIB_PAL_COLORS => 2,
        DIB_PAL_INDICES => 0,
        _ => rgb,
    }
}

/// For a caller's DIB with a header that begins with `info` (12 bytes for a
/// BITMAPCOREHEADER, 40 for the others): the size of the header with its
/// masks and colour table, and that of the bits, of which there are `lines`
/// rows at most.
pub fn sizes(info: &[u8], usage: u32, lines: u32) -> Option<(usize, usize)> {
    let (width, height, top_down, bpp, compression, len) = head(info, usage)?;
    let d = Dib { info, bits: &[], usage, width, height, top_down, bpp, compression };
    let bits = match d.stride() {
        Some(s) => usize::try_from(s.checked_mul(height.min(lines).into())?).ok()?,
        // Coded bits have their size in the header.
        None => Fields(info).u32(20)? as usize,
    };
    Some((len, bits))
}

/// The header's part of a DIB: (width, height, top down, bpp, compression,
/// the size of the header, masks and colour table).
fn head(info: &[u8], usage: u32) -> Option<(u32, u32, bool, u32, u32, usize)> {
    let f = Fields(info);
    let size = f.u32(0)?;
    // BITMAPCOREHEADER: words, and a table of RGBTRIPLEs.
    if size == 12 {
        let (w, h, bpp) = (f.u16(4)?, f.u16(6)?, u32::from(f.u16(10)?));
        let entry = entry(usage, 3);
        let colors = if bpp <= 8 { 1usize << bpp } else { 0 };
        return Some((w.into(), h.into(), false, bpp, 0, 12 + colors * entry));
    }
    if size < 40 {
        return None;
    }
    let (w, h) = (f.i32(4)?, f.i32(8)?);
    let (bpp, compression, used) = (u32::from(f.u16(14)?), f.u32(16)?, f.u32(32)?);
    let entry = entry(usage, 4);
    let colors = match bpp {
        1..=8 if used == 0 => 1usize << bpp,
        1..=8 => (used as usize).min(1 << bpp),
        // A table past 8 bpp is only a hint for a palette (Learn).
        _ => used as usize,
    };
    let masks = if size == 40 && compression == BI_BITFIELDS { 12 } else { 0 };
    let len = colors.checked_mul(entry)?.checked_add(masks)?.checked_add(size as usize)?;
    Some((u32::try_from(w).ok()?, h.unsigned_abs(), h < 0, bpp, compression, len))
}

/// Give a header that was read as a [`Dib`]'s another number of rows, from the
/// bottom up: biHeight, or a BITMAPCOREHEADER's bcHeight.
pub fn set_height(info: &mut [u8], rows: u32) {
    let core = Fields(info).u32(0) == Some(12);
    let (at, len) = if core { (6, 2) } else { (8, 4) };
    if let Some(height) = info.get_mut(at..at + len) {
        height.copy_from_slice(&rows.to_le_bytes()[..len]);
    }
}

impl<'a> Dib<'a> {
    /// `info` and `bits` as a DIB; `None` when a size does not fit.
    pub fn new(info: &'a [u8], bits: &'a [u8], usage: u32) -> Option<Dib<'a>> {
        Dib::scans(info, bits, usage, u32::MAX)
    }

    /// As [`Dib::new`], for bits that hold `lines` rows at most
    /// (SetDIBitsToDevice).
    pub fn scans(info: &'a [u8], bits: &'a [u8], usage: u32, lines: u32) -> Option<Dib<'a>> {
        let (width, height, top_down, bpp, compression, len) = head(info, usage)?;
        if info.len() < len || width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return None;
        }
        let info = &info[..len];
        let d = Dib { info, bits, usage, width, height, top_down, bpp, compression };
        match d.stride() {
            Some(s) => (bits.len() as u64 >= s * u64::from(height.min(lines))).then_some(d),
            // Whoever draws them reads as many as the header says.
            None => {
                let size = if info.len() < 40 { 0 } else { Fields(info).u32(20)? as usize };
                (size != 0 && size <= bits.len()).then_some(d)
            }
        }
    }

    /// A DIB in one piece, the bits after the colour table (WMF).
    pub fn packed(b: &'a [u8], usage: u32) -> Option<Dib<'a>> {
        Dib::packed_scans(b, usage, u32::MAX)
    }

    pub fn packed_scans(b: &'a [u8], usage: u32, lines: u32) -> Option<Dib<'a>> {
        let (info, bits) = b.split_at_checked(head(b, usage)?.5)?;
        Dib::scans(info, bits, usage, lines)
    }

    /// The length of a row in bytes, `None` for coded bits.
    pub fn stride(&self) -> Option<u64> {
        let plain = matches!(self.compression, 0 | BI_BITFIELDS) && matches!(self.bpp, 1 | 4 | 8 | 16 | 24 | 32);
        plain.then(|| (u64::from(self.width) * u64::from(self.bpp)).div_ceil(32) * 4)
    }
}
