//! Case mapping for names and strings.
//!
//! Windows uses its own upcase table. This is the Unicode simple case
//! mapping restricted to single UTF-16 units: a character whose mapping is
//! not a single BMP character is left alone, as are surrogates. ASCII,
//! Latin-1, Greek, Cyrillic and Latin Extended-A agree with the oracle
//! (`ntdll_rtl`).

fn map(c: u16, f: impl Fn(char) -> core::char::ToUppercase) -> u16 {
    let Some(ch) = char::from_u32(c as u32) else { return c };
    let mut m = f(ch);
    match (m.next(), m.next()) {
        (Some(u), None) if (u as u32) <= 0xFFFF => u as u16,
        _ => c,
    }
}

/// `RtlUpcaseUnicodeChar`.
pub fn upcase(c: u16) -> u16 {
    if c < 0x80 {
        return (c as u8).to_ascii_uppercase() as u16;
    }
    map(c, char::to_uppercase)
}

/// `RtlDowncaseUnicodeChar`.
pub fn downcase(c: u16) -> u16 {
    if c < 0x80 {
        return (c as u8).to_ascii_lowercase() as u16;
    }
    let Some(ch) = char::from_u32(c as u32) else { return c };
    let mut m = ch.to_lowercase();
    match (m.next(), m.next()) {
        (Some(l), None) if (l as u32) <= 0xFFFF => l as u16,
        _ => c,
    }
}

/// `RtlUpperChar`: only `a` to `z` change. Windows does not map the
/// upper half of the ANSI code page here (Wine's tests, which run against
/// Windows, assert this; checked under the oracle).
pub fn upper_char(c: u8) -> u8 {
    c.to_ascii_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mappings() {
        assert_eq!(upcase(b'a' as u16), b'A' as u16);
        assert_eq!(upcase(0xE9), 0xC9, "é");
        assert_eq!(upcase(0xFF), 0x178, "ÿ");
        assert_eq!(upcase(0xDF), 0xDF, "ß has no single-character uppercase");
        assert_eq!(upcase(0x3B1), 0x391, "α");
        assert_eq!(upcase(0xD800), 0xD800, "surrogates are left alone");
        assert_eq!(downcase(b'Q' as u16), b'q' as u16);
        assert_eq!(downcase(0xC9), 0xE9);
        assert_eq!(downcase(0x130), 0x130, "İ lowercases to two characters");
        assert_eq!(upper_char(b'z'), b'Z');
        assert_eq!(upper_char(b'5'), b'5');
        assert_eq!(upper_char(0xE9), 0xE9, "ASCII only");
        assert_eq!(upper_char(0xFF), 0xFF);
    }
}
