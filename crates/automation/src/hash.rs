//! The hash of a name in a type library ([MS-OAUT] 2.2.51), over the name's
//! bytes in the ANSI code page.

use crate::hash_tables as t;

const PRIMARY: u32 = 0x3FF;
const CHINESE: u32 = 0x04;
const JAPANESE: u32 = 0x11;
const KOREAN: u32 = 0x12;

/// `ComputeHash`: the hash of `name` in the locale `lcid`.
pub fn of_name(lcid: u32, name: impl IntoIterator<Item = u8>) -> u32 {
    let (table, mask) = match lcid {
        _ if matches!(lcid & PRIMARY, CHINESE | JAPANESE | KOREAN) => return double_byte(lcid, name),
        0x0419 => (&t::EUR_1251, 0x30),
        0x0408 => (&t::GREEK, 0x80),
        0x040F => (&t::ICELAND, 0x90),
        0x041F => (&t::TURKISH, 0xA0),
        0x0814 => (&t::NORWEGIAN, 0xB0),
        0x1809 => (&t::IRELAND, 0xC0),
        0x040D => (&t::HEBREW, 0xE0),
        0x0405 | 0x040E | 0x0415 | 0x041B => (&t::EUR_1250, 0x20),
        _ if lcid == 0x0429 || lcid & 0xFF == 0x01 => (&t::ARABIC, 0xD0),
        _ => (&t::US_ENGLISH_1252, 0x10),
    };
    finish(name.into_iter().fold(START, |h, b| step(h, table, b)), mask)
}

const START: u32 = 0x0DEA_DBEE;

fn step(hash: u32, table: &[u8; 256], byte: u8) -> u32 {
    hash.wrapping_mul(37).wrapping_add(table[usize::from(byte)].into())
}

fn finish(hash: u32, mask: u32) -> u32 {
    (hash % 0x1_003F) & 0xFFFF | mask << 16
}

/// `ComputeHashDBCS`: some double-byte characters count as others.
fn double_byte(lcid: u32, name: impl IntoIterator<Item = u8>) -> u32 {
    type Lead = fn(u8) -> bool;
    let table = &t::US_ENGLISH_1252;
    let (substitutes, mask, lead): (&[(u16, u16)], u32, Lead) = match lcid & PRIMARY {
        JAPANESE => (&t::JAPANESE, 0x40, |b| matches!(b, 0x80..=0xA0 | 0xE0..)),
        KOREAN => (&t::KOREAN, 0x50, |b| matches!(b, 0x81..=0xFE)),
        // Traditional Chinese in Taiwan and Hong Kong.
        _ if matches!((lcid & 0xFFFF) / 1024, 1 | 3) => (&t::TRADITIONAL, 0x70, |b| matches!(b, 0x81..=0xFE)),
        _ => (&t::SIMPLIFIED, 0x60, |b| matches!(b, 0xA1..=0xFE)),
    };
    let mut hash = START;
    let mut bytes = name.into_iter();
    while let Some(b) = bytes.next() {
        let mut c = u16::from(b);
        if lead(b) {
            // A first byte without a second does not count.
            let Some(second) = bytes.next() else { break };
            c = u16::from_be_bytes([b, second]);
            c = substitutes.iter().find(|s| s.0 == c).map_or(c, |s| s.1);
        }
        let [high, low] = c.to_be_bytes();
        if high != 0 {
            hash = step(hash, table, high);
        }
        hash = step(hash, table, low);
    }
    finish(hash, mask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_either_case_are_the_same() {
        // By hand: (0x0DEADBEE * 37 + 65) mod 0x1003F.
        let a = 0x0DEA_DBEEu64 * 37 % (1 << 32) + 65;
        assert_eq!(of_name(0x409, *b"a"), ((a % 0x1_003F) & 0xFFFF) as u32 | 0x10_0000);
        assert_eq!(of_name(0x409, *b"AddRef"), of_name(0x409, *b"addref"));
        assert_ne!(of_name(0x409, *b"AddRef"), of_name(0x409, *b"Release"));
        assert_eq!(of_name(0x409, *b""), ((START % 0x1_003F) & 0xFFFF) | 0x10_0000);
    }

    #[test]
    fn a_locale_s_group_is_in_the_high_word() {
        for (lcid, mask) in [(0x419, 0x30), (0x408, 0x80), (0x415, 0x20), (0x401, 0xD0), (0x429, 0xD0), (0x411, 0x40)] {
            assert_eq!(of_name(lcid, *b"name") >> 16, mask);
        }
        for (lcid, mask) in [(0x412, 0x50), (0x404, 0x70), (0xC04, 0x70), (0x804, 0x60), (0x1004, 0x60), (0, 0x10)] {
            assert_eq!(of_name(lcid, *b"name") >> 16, mask);
        }
    }

    #[test]
    fn a_full_width_letter_counts_as_the_letter() {
        // Shift-JIS 0x8260 is a full-width A.
        assert_eq!(of_name(0x411, [0x82, 0x60, b'b']), of_name(0x411, *b"AB"));
        // Half a character is not one.
        assert_eq!(of_name(0x411, [b'a', 0x82]), of_name(0x411, *b"a"));
    }
}
