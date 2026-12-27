//! Device-independent bitmaps as pictures of objects: a `CF_DIB`'s bytes (a
//! header, its colours, the bits; [MS-WMF] 2.2.2.9), checked before anything
//! draws them, and the same as a bitmap file, which static objects are saved
//! as (Learn, `OleSave`).

use alloc::vec::Vec;

use crate::wire::{CORRUPT, Reader, append_u32, put};
use crate::{Alloc, Result};

const CORE: u32 = 12;
const INFO: u32 = 40;
const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;
/// The size of a `BITMAPFILEHEADER`, which begins with "BM".
const FILE_HEADER: usize = 14;
/// Hundredths of a millimetre in an inch, and pixels of a screen in one.
const HIMETRIC: u64 = 2540;
const SCREEN: u64 = 96;

/// What a bitmap's header says, after all of it was found to be there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dib {
    pub width: u32,
    /// Its rows, whichever is first.
    pub height: u32,
    /// Where the bits begin.
    pub bits: usize,
    /// How many colours of four bytes are before them.
    colours: usize,
    /// Whether its header is no `BITMAPCOREHEADER`, and its rows are not
    /// compressed.
    pub plain: bool,
    /// Pixels per metre, or 0.
    per_metre: [u32; 2],
}

fn u16(r: &mut Reader<'_>) -> Result<u32> {
    let b = r.take(2)?;
    Ok(u32::from(u16::from_le_bytes([b[0], b[1]])))
}

impl Dib {
    pub fn parse(b: &[u8]) -> Result<Dib> {
        let r = &mut Reader::new(b);
        let size = r.u32()?;
        let core = size == CORE;
        if !core && size < INFO || size as usize > b.len() {
            return Err(CORRUPT);
        }
        let (width, height) = if core { (u16(r)?, u16(r)?) } else { (r.u32()?, r.u32()?) };
        // The sign of a height says which row is first.
        let (width, height) = (width.cast_signed(), height.cast_signed().unsigned_abs());
        let (planes, depth) = (u16(r)?, u16(r)?);
        if width <= 0 || height == 0 || planes != 1 || !matches!(depth, 0 | 1 | 4 | 8 | 16 | 24 | 32) {
            return Err(CORRUPT);
        }
        let width = width.unsigned_abs();
        let (mut compression, mut image, mut per_metre, mut used) = (BI_RGB, 0, [0; 2], 0);
        if !core {
            (compression, image) = (r.u32()?, r.u32()?);
            per_metre = [r.u32()?, r.u32()?];
            used = r.u32()?;
        }
        let colours = match (used, depth) {
            (0, 1..=8) => 1 << depth,
            (n, _) if n > 256 => return Err(CORRUPT),
            (n, _) => n as usize,
        };
        let entry = if core { 3 } else { 4 };
        let masks = if size == INFO && compression == BI_BITFIELDS { 12 } else { 0 };
        let bits = size as usize + masks + colours * entry;
        let plain = !core && matches!(compression, BI_RGB | BI_BITFIELDS);
        let need = match compression {
            BI_RGB | BI_BITFIELDS => (u64::from(width) * u64::from(depth)).div_ceil(32) * 4 * u64::from(height),
            _ => u64::from(image),
        };
        if b.len() < bits || ((b.len() - bits) as u64) < need {
            return Err(CORRUPT);
        }
        Ok(Dib { width, height, bits, colours: if core { 0 } else { colours }, plain, per_metre })
    }

    /// The colour table of `b`, this bitmap: blue, green, red and a zero
    /// each; empty when it has none.
    pub fn colours<'a>(&self, b: &'a [u8]) -> &'a [u8] {
        &b[self.bits - 4 * self.colours..self.bits]
    }

    /// Its size in hundredths of a millimetre, by its own resolution or a
    /// screen's.
    pub fn extent(&self) -> [u32; 2] {
        let one = |pixels: u32, per_metre: u32| {
            let n = match i32::try_from(per_metre) {
                Ok(1..) => u64::from(pixels) * 100_000 / u64::from(per_metre),
                _ => u64::from(pixels) * HIMETRIC / SCREEN,
            };
            n.min(i32::MAX as u64) as u32
        };
        [one(self.width, self.per_metre[0]), one(self.height, self.per_metre[1])]
    }
}

/// The bitmap file of `dib`.
pub fn to_file<A: Alloc>(a: &A, dib: &[u8]) -> Result<Vec<u8, A>> {
    let bits = Dib::parse(dib)?.bits + FILE_HEADER;
    let size = u32::try_from(dib.len() + FILE_HEADER).map_err(|_| CORRUPT)?;
    let mut out = Vec::new_in(a.clone());
    put(&mut out, b"BM")?;
    for v in [size, 0, bits as u32] {
        append_u32(&mut out, v)?;
    }
    put(&mut out, dib)?;
    Ok(out)
}

/// The `CF_DIB` in a bitmap file, whose bits may begin after a gap.
pub fn from_file<A: Alloc>(a: &A, file: &[u8]) -> Result<Vec<u8, A>> {
    let r = &mut Reader::new(file);
    if r.take(2)? != b"BM" {
        return Err(CORRUPT);
    }
    r.take(8)?;
    let at = r.u32()? as usize;
    let dib = &file[FILE_HEADER..];
    // The bits are where the file says, not where the header would end.
    let head = Dib::parse(dib)?.bits;
    let bits = file.get(at..).filter(|_| at >= FILE_HEADER + head).ok_or(CORRUPT)?;
    let mut out = Vec::new_in(a.clone());
    put(&mut out, &dib[..head])?;
    put(&mut out, bits)?;
    Dib::parse(&out)?;
    Ok(out)
}
