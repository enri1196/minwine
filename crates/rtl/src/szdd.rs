//! The files of MS-DOS' `COMPRESS.EXE` ("SZDD"), which `LZRead` and `LZCopy`
//! expand (D1304).
//!
//! Microsoft does not describe the format. The source of this module is Stuart
//! Caie's description of it (libmspack's documentation, "SZDD and KWAJ file
//! formats"): a header, then groups of a byte of eight flags, the lowest bit
//! first, and their eight items. A set flag is a byte as it is; a clear one is
//! a reference of two bytes into the last 4096 bytes written: twelve bits of a
//! place in that ring and four of a length, 3 to 18. The ring begins filled
//! with spaces and is written from 16 bytes before its end.

/// Bytes of the header.
pub const HEADER: usize = 14;
const SIGNATURE: [u8; 8] = [b'S', b'Z', b'D', b'D', 0x88, 0xF0, 0x27, 0x33];
const RING: usize = 4096;

/// What a file's first bytes say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Not one of `COMPRESS.EXE`'s.
    Plain,
    /// One in another mode than "A", the only one there is.
    UnknownMode,
    /// `last` is the character the compressor replaced in the name's end, 0
    /// for none told, and `size` how many bytes the file expands to.
    Compressed { last: u8, size: u32 },
}

/// The kind of the file that begins with `start` ([`HEADER`] bytes, fewer if
/// it has no more).
pub fn kind(start: &[u8]) -> Kind {
    let Some((&header, _)) = start.split_first_chunk::<HEADER>() else { return Kind::Plain };
    let [s @ .., mode, last, a, b, c, d] = header;
    match (s == SIGNATURE, mode) {
        (false, _) => Kind::Plain,
        (true, b'A') => Kind::Compressed { last, size: u32::from_le_bytes([a, b, c, d]) },
        (true, _) => Kind::UnknownMode,
    }
}

/// The state of an expansion, a byte at a time.
#[derive(Clone, Debug)]
pub struct Expander {
    ring: [u8; RING],
    at: usize,
    /// The flags not used yet, below a set bit that ends them.
    flags: u16,
    /// The reference being copied: where, and how many bytes more.
    from: usize,
    left: usize,
}

impl Default for Expander {
    fn default() -> Expander {
        Expander { ring: [b' '; RING], at: RING - 16, flags: 1, from: 0, left: 0 }
    }
}

impl Expander {
    /// The next byte, of the compressed ones that `more` gives; `None` when
    /// that has no more.
    pub fn next(&mut self, mut more: impl FnMut() -> Option<u8>) -> Option<u8> {
        if self.left == 0 {
            if self.flags == 1 {
                self.flags = 0x100 | u16::from(more()?);
            }
            let literal = self.flags & 1 != 0;
            self.flags >>= 1;
            let low = more()?;
            if literal {
                return Some(self.put(low));
            }
            let high = more()?;
            self.from = usize::from(low) | usize::from(high & 0xF0) << 4;
            self.left = usize::from(high & 0xF) + 3;
        }
        self.left -= 1;
        let c = self.ring[self.from];
        self.from = (self.from + 1) % RING;
        Some(self.put(c))
    }

    fn put(&mut self, c: u8) -> u8 {
        self.ring[self.at] = c;
        self.at = (self.at + 1) % RING;
        c
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;

    fn expand(data: &[u8]) -> Vec<u8> {
        let (mut e, mut from) = (Expander::default(), data.iter().copied());
        std::iter::from_fn(|| e.next(|| from.next())).collect()
    }

    #[test]
    fn headers_are_told_apart() {
        let mut h = [0u8; HEADER];
        h[..8].copy_from_slice(&SIGNATURE);
        h[8..].copy_from_slice(&[b'A', b'e', 0x34, 0x12, 0, 0]);
        assert_eq!(kind(&h), Kind::Compressed { last: b'e', size: 0x1234 });
        assert_eq!(kind(&h[..13]), Kind::Plain, "a file too short for a header");
        h[8] = b'B';
        assert_eq!(kind(&h), Kind::UnknownMode);
        h[7] = 0;
        assert_eq!(kind(&h), Kind::Plain);
        assert_eq!(kind(&[]), Kind::Plain);
    }

    #[test]
    fn literals_references_and_the_spaces_before_the_file() {
        // Three literals, a reference to them that overlaps itself, one to the
        // spaces the ring begins with, and a literal.
        let data = [0b10_0111, b'a', b'b', b'c', 0xF0, 0xF0 | 4, 0x00, 0x00, b'!'];
        assert_eq!(expand(&data), b"abcabcabca   !");
    }

    #[test]
    fn nine_literals_need_a_second_byte_of_flags() {
        let mut data = std::vec![0xFF];
        data.extend(b"12345678");
        data.extend([0x01, b'9']);
        assert_eq!(expand(&data), b"123456789");
    }

    #[test]
    fn the_ring_goes_round() {
        // 40 groups of eight references of 18 bytes to the byte before are
        // more than the ring holds.
        let (mut data, mut at) = (std::vec![0x01, b'x'], RING - 15);
        let mut refs = 7;
        for _ in 0..40 {
            for _ in 0..refs {
                let from = (at + RING - 1) % RING;
                data.extend([from as u8, (from >> 4) as u8 & 0xF0 | 0xF]);
                at = (at + 18) % RING;
            }
            data.push(0);
            refs = 8;
        }
        let out = expand(&data);
        assert_eq!(out.len(), 1 + 18 * (7 + 39 * 8));
        assert!(out.len() > RING && out.iter().all(|&c| c == b'x'));
    }

    #[test]
    fn a_file_cut_short_ends() {
        assert_eq!(expand(&[]), b"");
        assert_eq!(expand(&[0x01]), b"");
        assert_eq!(expand(&[0x01, b'a', 0xF0]), b"a", "half a reference");
    }
}
