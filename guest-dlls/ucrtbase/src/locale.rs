//! Locales (D107). Only the "C" locale exists so far. In it, as in UCRT, a
//! byte is the character of the same value: multibyte conversion maps
//! bytes to and from U+0000..U+00FF, and anything above is unmappable.

/// The multibyte character at the start of `bytes` as UTF-16: its units,
/// how many, and the bytes it took.
pub fn mb_to_wide(bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
    let b = *bytes.first()?;
    Some(([u16::from(b), 0], 1, 1))
}

/// Code point `c` in the current code page.
pub fn wide_to_mb(c: u32) -> Option<([u8; 4], usize)> {
    (c < 0x100).then_some(([c as u8, 0, 0, 0], 1))
}
