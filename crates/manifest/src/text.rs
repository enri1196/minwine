//! Manifest bytes to text: UTF-8 (with or without a BOM) is used in place;
//! UTF-16 with a BOM, either byte order, is converted into a caller's
//! scratch buffer (no allocator here). Run r1 accepted all three.

use crate::Error;

/// The largest manifest Windows accepts (run r3: 8,372,224 bytes passed,
/// 64 KiB more failed with `ERROR_SXS_MANIFEST_TOO_BIG`; D313).
pub const MAX_SIZE: usize = 8 << 20;

/// The scratch bytes [`decode`] may need for `bytes`: 0 for UTF-8, up to
/// three UTF-8 bytes per UTF-16 unit otherwise.
pub fn scratch_len(bytes: &[u8]) -> usize {
    if is_utf16(bytes) { (bytes.len() / 2) * 3 } else { 0 }
}

fn is_utf16(b: &[u8]) -> bool {
    b.len() >= 2 && ((b[0] == 0xFF && b[1] == 0xFE) || (b[0] == 0xFE && b[1] == 0xFF))
}

/// Check the size bounds Windows applies before parsing.
pub fn check_size(len: usize) -> Result<(), Error> {
    if len == 0 {
        Err(Error::Empty)
    } else if len > MAX_SIZE {
        Err(Error::TooBig)
    } else {
        Ok(())
    }
}

/// The text of `bytes`, using `scratch` (at least [`scratch_len`] bytes)
/// for UTF-16 input.
pub fn decode<'a>(bytes: &'a [u8], scratch: &'a mut [u8]) -> Result<&'a str, Error> {
    check_size(bytes.len())?;
    if !is_utf16(bytes) {
        let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        return core::str::from_utf8(b).map_err(|_| Error::Encoding);
    }
    let le = bytes[0] == 0xFF;
    let body = &bytes[2..];
    if !body.len().is_multiple_of(2) {
        return Err(Error::Encoding);
    }
    let units = body
        .chunks_exact(2)
        .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) });
    let mut n = 0;
    for ch in char::decode_utf16(units) {
        let ch = ch.map_err(|_| Error::Encoding)?;
        let mut tmp = [0u8; 4];
        let s = ch.encode_utf8(&mut tmp);
        let dst = scratch.get_mut(n..n + s.len()).ok_or(Error::Buffer)?;
        dst.copy_from_slice(s.as_bytes());
        n += s.len();
    }
    core::str::from_utf8(&scratch[..n]).map_err(|_| Error::Encoding)
}
