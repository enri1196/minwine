//! Windows code page 1252, the ANSI code page of an en-US system and of the
//! oracle (checked: `RtlUnicodeToMultiByteN` maps U+20AC to 0x80). The
//! OEM code page and best-fit mappings arrive with NLS in M8 (D48).

/// 0x80 to 0x9F. The five bytes 1252 leaves undefined map to the C1
/// control with the same value, as Windows does.
const HIGH: [u16; 32] = [
    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x008D,
    0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A,
    0x0153, 0x009D, 0x017E, 0x0178,
];

/// The default character for a code point the code page lacks.
pub const DEFAULT_CHAR: u8 = b'?';

pub fn to_unicode(b: u8) -> u16 {
    match b {
        0x80..=0x9F => HIGH[(b - 0x80) as usize],
        _ => b as u16,
    }
}

/// The byte for `c`, if the code page has it.
pub fn from_unicode(c: u16) -> Option<u8> {
    match c {
        0..=0x7F | 0xA0..=0xFF => Some(c as u8),
        _ => HIGH.iter().position(|&h| h == c).map(|i| 0x80 + i as u8),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_byte() {
        for b in 0..=255u8 {
            assert_eq!(from_unicode(to_unicode(b)), Some(b), "{b:#x}");
        }
        assert_eq!(to_unicode(0x80), 0x20AC);
        assert_eq!(to_unicode(0x81), 0x81);
        assert_eq!(from_unicode(0x4E00), None);
        assert_eq!(from_unicode(0x100), None, "no best fit until M8");
    }
}
