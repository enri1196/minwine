//! Windows' character sets, their ANSI code pages and their bits in
//! `FONTSIGNATURE.fsCsb` (Learn, "Code Page Bitfields" and the charset
//! values of `LOGFONT`), for gdi32's TranslateCharsetInfo (D1200).

/// One character set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Charset {
    /// The `*_CHARSET` value.
    pub charset: u8,
    pub code_page: u16,
    /// Its bit in `fsCsb[0]`.
    pub bit: u8,
}

const fn cs(charset: u8, code_page: u16, bit: u8) -> Charset {
    Charset { charset, code_page, bit }
}

/// In bit order. Code page 42 is `CP_SYMBOL`.
pub const CHARSETS: [Charset; 16] = [
    cs(0, 1252, 0),
    cs(238, 1250, 1),
    cs(204, 1251, 2),
    cs(161, 1253, 3),
    cs(162, 1254, 4),
    cs(177, 1255, 5),
    cs(178, 1256, 6),
    cs(186, 1257, 7),
    cs(163, 1258, 8),
    cs(222, 874, 16),
    cs(128, 932, 17),
    cs(134, 936, 18),
    cs(129, 949, 19),
    cs(136, 950, 20),
    cs(130, 1361, 21),
    cs(2, 42, 31),
];

/// The character set with the `*_CHARSET` value `v`.
pub fn by_charset(v: u32) -> Option<Charset> {
    CHARSETS.into_iter().find(|c| u32::from(c.charset) == v)
}

/// The character set whose ANSI code page is `v`.
pub fn by_code_page(v: u32) -> Option<Charset> {
    CHARSETS.into_iter().find(|c| u32::from(c.code_page) == v)
}

/// The first character set `fsCsb[0]` names.
pub fn by_signature(csb0: u32) -> Option<Charset> {
    CHARSETS.into_iter().find(|c| csb0 & (1 << c.bit) != 0)
}

/// Whether the character set `v` has double-byte characters.
pub fn is_dbcs(v: u8) -> bool {
    matches!(v, 128 | 129 | 130 | 134 | 136)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_finds_its_character_set() {
        for c in CHARSETS {
            assert_eq!(by_charset(c.charset.into()), Some(c));
            assert_eq!(by_code_page(c.code_page.into()), Some(c));
            assert_eq!(by_signature(1 << c.bit), Some(c));
        }
        assert_eq!(by_charset(1), None); // DEFAULT_CHARSET
        assert_eq!(by_charset(0x1_0000), None);
        assert_eq!(by_code_page(65001), None);
        assert_eq!(by_signature(0), None);
        assert_eq!(by_signature(1 << 9), None);
        assert_eq!(by_signature(0x8000_0006).unwrap().charset, 238);
        assert_eq!(CHARSETS.into_iter().filter(|c| is_dbcs(c.charset)).map(|c| c.code_page).min(), Some(932));
    }
}
