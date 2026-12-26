//! A NUL-terminated string in a caller's buffer, read and written by unit.
//!
//! The shlwapi helpers work in place on the caller's buffer, as Windows'
//! do, so the guest DLLs hand them their guest pointer behind these traits
//! and the host tests a `Vec`. ANSI text is the same rules on bytes: the
//! process code page is 1252 or UTF-8 (D314), where the units the rules
//! look at (`\`, `/`, `:`, `.`, `"`, space) never occur inside a
//! multibyte character.

/// A string read by unit: a UTF-16 unit, or a byte widened for ANSI text.
/// Callers never read past the terminating NUL of a string they were
/// given.
pub trait Text {
    fn at(&self, i: usize) -> u16;

    /// The units before the terminating NUL.
    fn len(&self) -> usize {
        let mut n = 0;
        while self.at(n) != 0 {
            n += 1;
        }
        n
    }

    fn is_empty(&self) -> bool {
        self.at(0) == 0
    }
}

/// A string the function may write.
pub trait TextMut: Text {
    fn put(&mut self, i: usize, c: u16);
}

impl<T: Text + ?Sized> Text for &T {
    fn at(&self, i: usize) -> u16 {
        (**self).at(i)
    }
}

impl<T: Text + ?Sized> Text for &mut T {
    fn at(&self, i: usize) -> u16 {
        (**self).at(i)
    }
}

impl<T: TextMut + ?Sized> TextMut for &mut T {
    fn put(&mut self, i: usize, c: u16) {
        (**self).put(i, c)
    }
}

/// A slice of units, the end reading as NUL (tests, and literals).
impl Text for [u16] {
    fn at(&self, i: usize) -> u16 {
        self.get(i).copied().unwrap_or(0)
    }
}

pub const NUL: u16 = 0;
pub const BACKSLASH: u16 = b'\\' as u16;
pub const SLASH: u16 = b'/' as u16;
pub const COLON: u16 = b':' as u16;
pub const DOT: u16 = b'.' as u16;
pub const SPACE: u16 = b' ' as u16;
pub const QUOTE: u16 = b'"' as u16;
pub const QUESTION: u16 = b'?' as u16;

/// An ASCII letter, as drive letters are.
pub fn is_letter(c: u16) -> bool {
    (b'A' as u16..=b'Z' as u16).contains(&c) || (b'a' as u16..=b'z' as u16).contains(&c)
}

/// ASCII case folding, as path prefixes compare (`UNC`, `Volume{`).
pub fn upper(c: u16) -> u16 {
    if (b'a' as u16..=b'z' as u16).contains(&c) { c - 32 } else { c }
}

/// The address of an ASCII literal in UTF-16 with its terminator, as guest
/// code hands it to a function.
#[macro_export]
macro_rules! utf16z {
    ($s:expr) => {{
        static TEXT: [u16; $s.len() + 1] = $crate::text::utf16($s);
        TEXT.as_ptr() as u64
    }};
}

/// An ASCII text as UTF-16 with its terminator, in an array of exactly its
/// size.
pub const fn utf16<const N: usize>(s: &str) -> [u16; N] {
    assert!(s.is_ascii() && s.len() + 1 == N);
    let mut out = [0; N];
    let mut i = 0;
    while i < s.len() {
        out[i] = s.as_bytes()[i] as u16;
        i += 1;
    }
    out
}

/// Does `t` hold the ASCII text `s` at `at`, case-insensitively?
pub fn starts_with_ci(t: &(impl Text + ?Sized), at: usize, s: &str) -> bool {
    s.bytes().enumerate().all(|(i, b)| upper(t.at(at + i)) == upper(b as u16))
}

/// Does `t` hold the ASCII text `s` at `at`, exactly?
pub fn starts_with(t: &(impl Text + ?Sized), at: usize, s: &str) -> bool {
    s.bytes().enumerate().all(|(i, b)| t.at(at + i) == b as u16)
}

/// How many of the first `len` ANSI bytes fit into `room` without cutting a
/// character, where `width` tells a character's bytes by its first one.
pub fn cut(byte: impl Fn(usize) -> u8, len: usize, room: usize, width: impl Fn(u8) -> usize) -> usize {
    let mut n = 0;
    while n < len {
        let next = n + width(byte(n)).max(1);
        if next.min(len) > room {
            break;
        }
        n = next.min(len);
    }
    n
}

#[cfg(test)]
mod cut_tests {
    #[test]
    fn characters_stay_whole() {
        // Two bytes from 0x81 on, as in a double-byte code page.
        let width = |b: u8| if b >= 0x81 { 2 } else { 1 };
        let text = [b'a', 0x83, b'A', b'b', 0x83];
        let cut = |room| super::cut(|i| text[i], text.len(), room, width);
        assert_eq!([0, 1, 2, 3, 4, 5, 9].map(cut), [0, 1, 1, 3, 4, 5, 5]);
    }
}
