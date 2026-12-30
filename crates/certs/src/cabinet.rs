//! A cabinet file's Authenticode signature and digest (D1631).
//!
//! `CFHEADER`'s fields are [MS-CAB] §2.1's. Where a signature is, and which
//! bytes the digest leaves out, no specification says: both are observed on
//! the cabinets that Microsoft's DirectX redistributable of June 2010 ships.

use crate::crypto::Hasher;
use crate::pe::PeError;

/// `flags`' `cfhdrRESERVE_PRESENT`.
const RESERVE_PRESENT: u16 = 4;
/// `CFHEADER`'s fields: their offsets.
const FLAGS: usize = 30;
const CB_CF_HEADER: usize = 36;
const RESERVE: usize = 40;
/// The reserve of a signed cabinet: a word 0, a word 16, and the signature's
/// place, its length and eight more bytes.
const RESERVE_LEN: u16 = 20;
const RESERVE_HEAD: u32 = 0x0010_0000;

/// A signed cabinet.
#[derive(Clone, Copy, Debug)]
pub struct Cabinet<'a> {
    /// The whole file.
    file: &'a [u8],
    /// Where the signature is: behind all the cabinet's data.
    signature_at: usize,
    /// The PKCS #7 blob.
    pub signature: &'a [u8],
}

fn u16_at(file: &[u8], at: usize) -> Option<u16> {
    file.get(at..)?.first_chunk().map(|b| u16::from_le_bytes(*b))
}

fn u32_at(file: &[u8], at: usize) -> Option<u32> {
    file.get(at..)?.first_chunk().map(|b| u32::from_le_bytes(*b))
}

impl<'a> Cabinet<'a> {
    pub fn parse(file: &'a [u8]) -> Result<Cabinet<'a>, PeError> {
        let flags = u16_at(file, FLAGS).filter(|_| file.starts_with(b"MSCF")).ok_or(PeError::NotPe)?;
        if flags & RESERVE_PRESENT == 0
            || u16_at(file, CB_CF_HEADER) != Some(RESERVE_LEN)
            || u32_at(file, RESERVE) != Some(RESERVE_HEAD)
        {
            return Err(PeError::Unsigned);
        }
        let field = |at| u32_at(file, at).map(|v| v as usize).ok_or(PeError::BadTable);
        let (at, len) = (field(RESERVE + 4)?, field(RESERVE + 8)?);
        if at == 0 || len == 0 {
            return Err(PeError::Unsigned);
        }
        let end = at.checked_add(len).filter(|_| at >= RESERVE + usize::from(RESERVE_LEN)).ok_or(PeError::BadTable)?;
        Ok(Cabinet { file, signature_at: at, signature: file.get(at..end).ok_or(PeError::BadTable)? })
    }

    /// Feed the cabinet's digest input to `h`: the file up to its signature
    /// without the header's `reserved1`, `cbCFHeader` and `abReserve`. `false` if
    /// something follows the signature, which nothing vouches for.
    pub fn digest(&self, h: &mut impl Hasher) -> bool {
        let f = self.file;
        h.update(&f[..4]);
        h.update(&f[8..CB_CF_HEADER]);
        h.update(&f[CB_CF_HEADER + 2..RESERVE]);
        h.update(&f[RESERVE + usize::from(RESERVE_LEN)..self.signature_at]);
        self.signature_at + self.signature.len() == f.len()
    }
}
