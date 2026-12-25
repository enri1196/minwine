//! Bytes of a stream read forward, each length checked before it is
//! followed.

use alloc::vec::Vec;

use com::hr;

use crate::{Alloc, Result};

pub const CORRUPT: u32 = hr::STG_E_INVALIDHEADER;

/// The bytes of one structure.
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    pub b: &'a [u8],
    pub at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Reader { b, at: 0 }
    }
    pub fn left(&self) -> usize {
        self.b.len() - self.at
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.left() {
            return Err(CORRUPT);
        }
        self.at += n;
        Ok(&self.b[self.at - n..self.at])
    }
    pub fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// To the next multiple of 4; the end may cut the padding off.
    pub fn align(&mut self) {
        self.at = self.at.next_multiple_of(4).min(self.b.len());
    }
    /// A count of things that take `least` bytes each.
    pub fn count(&mut self, least: usize) -> Result<usize> {
        let n = self.u32()? as usize;
        if n > self.left() / least.max(1) { Err(CORRUPT) } else { Ok(n) }
    }
}

/// The UTF-16 units in `b`.
pub fn units<A: Alloc>(a: &A, b: &[u8]) -> Result<Vec<u16, A>> {
    let mut v = Vec::new_in(a.clone());
    v.try_reserve(b.len() / 2).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    v.extend(b.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)));
    Ok(v)
}

/// `b` at the end of `out`.
pub fn put<A: Alloc>(out: &mut Vec<u8, A>, b: &[u8]) -> Result<()> {
    out.try_reserve(b.len()).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    out.extend_from_slice(b);
    Ok(())
}

pub fn append_u32<A: Alloc>(out: &mut Vec<u8, A>, v: u32) -> Result<()> {
    put(out, &v.to_le_bytes())
}

pub fn append_units<A: Alloc>(out: &mut Vec<u8, A>, w: &[u16]) -> Result<()> {
    out.try_reserve(2 * w.len()).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    out.extend(w.iter().flat_map(|c| c.to_le_bytes()));
    Ok(())
}
