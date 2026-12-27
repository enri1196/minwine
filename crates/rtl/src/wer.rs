//! What a program may add to an error report (`WerRegister*`), D1305.
//!
//! The limits are Learn's and werapi.h's; what they leave open is marked
//! *(inferred)*.

/// `WER_MAX_REGISTERED_ENTRIES`, `_METADATA` and `_DUMPCOLLECTION`.
const ENTRIES: usize = 512;
const METADATA: usize = 8;
const PROCESSES: usize = 4;
/// `WER_MAX_MEM_BLOCK_SIZE`.
pub const BLOCK_SIZE: u32 = 64 * 1024;
/// `WER_MAX_REGISTERED_METADATA_KEY_LENGTH` and `_VALUE_LENGTH`: as many
/// characters are refused (D1416), so the NUL counts *(inferred)*.
const KEY: usize = 64;
const VALUE: usize = 128;
/// `WER_MAX_LOCAL_DUMP_SUBPATH_LENGTH`, the NUL counted.
pub const DUMP_PATH: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Memory,
    Excluded,
    File,
    Metadata,
    Process,
}

/// Does one more of `kind` fit beside the entries there are?
pub fn fits(there: impl Iterator<Item = Kind>, kind: Kind) -> bool {
    let (mut all, mut same) = (0, 0);
    for k in there {
        all += 1;
        same += usize::from(k == kind);
    }
    let most = match kind {
        Kind::Metadata => METADATA,
        Kind::Process => PROCESSES,
        _ => ENTRIES,
    };
    all < ENTRIES && same < most
}

/// A metadata key: a name of an XML element (XML 1.0, "NameStartChar" and
/// "NameChar"). A character above U+FFFF is refused *(inferred)*.
pub fn key(name: &[u16]) -> bool {
    let start = |c: u16| {
        u8::try_from(c).is_ok_and(|c| c.is_ascii_alphabetic() || c == b'_' || c == b':')
            || matches!(c, 0xC0..=0xD6 | 0xD8..=0xF6 | 0xF8..=0x2FF | 0x370..=0x37D | 0x37F..=0x1FFF
                | 0x200C..=0x200D | 0x2070..=0x218F | 0x2C00..=0x2FEF | 0x3001..=0xD7FF
                | 0xF900..=0xFDCF | 0xFDF0..=0xFFFD)
    };
    let next = |c: u16| {
        start(c)
            || u8::try_from(c).is_ok_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'.' | 0xB7))
            || matches!(c, 0x300..=0x36F | 0x203F..=0x2040)
    };
    name.len() < KEY && name.split_first().is_some_and(|(&c, rest)| start(c) && rest.iter().all(|&c| next(c)))
}

/// A metadata value: ASCII characters that print. An empty one is allowed
/// *(inferred)*.
pub fn value(text: &[u16]) -> bool {
    text.len() < VALUE && text.iter().all(|c| (0x20..0x7F).contains(c))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn limits() {
        let of = |kind, n| std::iter::repeat_n(kind, n);
        assert!(fits(of(Kind::Memory, 511), Kind::File));
        assert!(!fits(of(Kind::Memory, 512), Kind::File));
        assert!(!fits(of(Kind::Memory, 512), Kind::Process));
        assert!(fits(of(Kind::Metadata, 7), Kind::Metadata));
        assert!(!fits(of(Kind::Metadata, 8), Kind::Metadata));
        assert!(fits(of(Kind::Metadata, 8), Kind::Excluded));
        assert!(fits(of(Kind::Process, 3), Kind::Process));
        assert!(!fits(of(Kind::Process, 4), Kind::Process));
    }

    #[test]
    fn metadata() {
        for good in ["a", "_b", "Build.Number-2", "ns:name", "\u{e9}t\u{e9}"] {
            assert!(key(&w(good)), "{good}");
        }
        for bad in ["", "1a", "-a", ".a", "a b", "a<b", "a\u{1F600}", "a&"] {
            assert!(!key(&w(bad)), "{bad}");
        }
        assert!(key(&[u16::from(b'k'); 63]));
        assert!(!key(&[u16::from(b'k'); 64]));
        assert!(value(&w("")) && value(&w("1.2 ~ <ok>")));
        assert!(value(&[u16::from(b'v'); 127]));
        assert!(!value(&[u16::from(b'v'); 128]));
        assert!(!value(&w("a\tb")) && !value(&w("a\u{7f}")) && !value(&w("\u{e9}")));
    }
}
