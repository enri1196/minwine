//! The checksum of an image file (D1277): Learn's PE format has the field,
//! `CheckSumMappedFile` the use; the sum is the well-known one, the file's
//! words added with their carries and its length added to that.

use pe_core::image::{IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE};

/// What the headers say of a file and what its bytes give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sums {
    pub header: u32,
    pub file: u32,
    /// `IMAGE_FILE_HEADER.Characteristics`.
    pub characteristics: u16,
}

/// The sums of the file of `len` bytes whose little-endian words `words`
/// gives (an odd last byte is the low half of one); `None` when it is no
/// image.
pub fn sums(len: u32, word: impl Fn(u32) -> u16) -> Option<Sums> {
    let dword = |at: u32| u32::from(word(at / 2)) | u32::from(word(at / 2 + 1)) << 16;
    if len < 0x40 || word(0) != IMAGE_DOS_SIGNATURE {
        return None;
    }
    let nt = dword(0x3C);
    // The signature, the file header, and the optional one up to CheckSum.
    if nt % 2 != 0 || nt.checked_add(24 + 68)? > len || dword(nt) != IMAGE_NT_SIGNATURE {
        return None;
    }
    let field = nt + 24 + 64;
    let folded = (0..len.div_ceil(2)).filter(|i| !(field / 2..field / 2 + 2).contains(i)).fold(0u32, |sum, i| {
        let sum = sum + u32::from(word(i));
        (sum & 0xFFFF) + (sum >> 16)
    });
    Some(Sums { header: dword(field), file: folded.wrapping_add(len), characteristics: word((nt + 22) / 2) })
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::{vec, vec::Vec};

    fn of(file: &[u8]) -> Option<Sums> {
        sums(file.len() as u32, |i| {
            let b = |at: usize| u16::from(file.get(at).copied().unwrap_or(0));
            b(2 * i as usize) | b(2 * i as usize + 1) << 8
        })
    }

    fn image(len: usize) -> Vec<u8> {
        let mut f = vec![0u8; len];
        f[..2].copy_from_slice(b"MZ");
        f[0x3C] = 0x40;
        f[0x40..0x44].copy_from_slice(b"PE\0\0");
        f[0x40 + 22..0x40 + 24].copy_from_slice(&0x2022u16.to_le_bytes());
        f
    }

    #[test]
    fn the_words_are_added_with_carries_and_the_length() {
        let mut f = image(0x100);
        // MZ, e_lfanew, PE, the characteristics.
        let base = 0x5A4D + 0x40 + 0x4550 + 0x2022 + 0x100;
        assert_eq!(of(&f), Some(Sums { header: 0, file: base, characteristics: 0x2022 }));
        f[0x40 + 88..0x40 + 92].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        assert_eq!(
            of(&f),
            Some(Sums { header: 0x1234_5678, file: base, characteristics: 0x2022 }),
            "the field is left out"
        );
        f[0xF0..0xF2].copy_from_slice(&[0xFF, 0xFF]);
        assert_eq!(of(&f).unwrap().file, base, "0xFFFF folds to nothing");
        f.push(7);
        assert_eq!(of(&f).unwrap().file, base + 1 + 7, "an odd byte is a word's low half");
    }

    #[test]
    fn no_image_has_no_sums() {
        assert_eq!(of(b"MZ"), None);
        assert_eq!(of(&[0; 0x100]), None);
        let mut f = image(0x100);
        f[0x3C] = 0xF0;
        assert_eq!(of(&f), None, "headers past the end");
        f[0x3C..0x40].fill(0xFF);
        assert_eq!(of(&f), None);
        let mut f = image(0x100);
        f[0x40] = b'Q';
        assert_eq!(of(&f), None);
    }
}
