//! The character each byte of an ANSI string belongs to (D740 item 6),
//! for `GetStringTypeExA`, which reports one type per byte: in code page
//! 1252 each byte is its own character; in UTF-8 every byte of a sequence
//! gets the sequence's character (its first UTF-16 unit; a malformed byte
//! U+FFFD), inferred from Learn's "one type per ANSI character" for a
//! multibyte code page.

/// `CP_UTF8`.
pub const UTF8: u32 = 65001;

/// The UTF-16 unit standing for byte `i` of `bytes` in code page `cp`.
pub fn unit_of(bytes: &[u8], i: usize, cp: u32) -> u16 {
    let b = bytes[i];
    if b < 0x80 {
        return u16::from(b);
    }
    if cp != UTF8 {
        return crate::cp1252::to_unicode(b);
    }
    // The start of the sequence holding byte i: at most 3 continuation
    // bytes back.
    let mut start = i;
    while start > 0 && i - start < 3 && bytes[start] & 0xC0 == 0x80 {
        start -= 1;
    }
    let end = (start + 4).min(bytes.len());
    for len in 1..=end - start {
        if let Ok(s) = core::str::from_utf8(&bytes[start..start + len])
            && let Some(c) = s.chars().next()
            && start + c.len_utf8() > i
        {
            let mut u = [0u16; 2];
            return c.encode_utf16(&mut u)[0];
        }
    }
    0xFFFD
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_to_characters() {
        let s = "aé€".as_bytes();
        let units: [u16; 6] = core::array::from_fn(|i| unit_of(s, i, UTF8));
        assert_eq!(units, [0x61, 0xE9, 0xE9, 0x20AC, 0x20AC, 0x20AC]);
        assert_eq!(unit_of(&[0x80], 0, 1252), 0x20AC);
        assert_eq!(unit_of(&[0xC3], 0, UTF8), 0xFFFD);
    }
}
