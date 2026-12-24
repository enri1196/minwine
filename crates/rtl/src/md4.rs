//! ntdll's `MD4Init`, `MD4Update` and `MD4Final` (D1165) over the caller's
//! `MD4_CTX`:
//!
//! ```c
//! typedef struct {
//!     ULONG buf[4];         /* the state A, B, C, D */
//!     ULONG i[2];           /* bits hashed, low word first */
//!     unsigned char in[64]; /* the block being filled */
//!     unsigned char digest[16];
//! } MD4_CTX;
//! ```
//!
//! The algorithm is RFC 1320. The pinned `md4` crate does not export its
//! block function, so it is here, checked against that crate.

/// The bytes of `buf`, `i` and `in`; `digest` follows them.
pub const STATE_LEN: usize = 88;

/// RFC 1320's initial state.
const INIT: [u32; 4] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476];

/// An `MD4_CTX` without its digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Md4 {
    /// `buf`.
    pub state: [u32; 4],
    /// `i`: the number of bits hashed, modulo 2^64.
    pub bits: u64,
    /// `in`: the first `bits / 8 % 64` bytes are the unfinished block.
    pub block: [u8; 64],
}

impl Default for Md4 {
    fn default() -> Self {
        Md4 { state: INIT, bits: 0, block: [0; 64] }
    }
}

/// RFC 1320's three rounds over one block.
fn compress(state: &mut [u32; 4], block: &[u8; 64]) {
    let x = |i: usize| u32::from_le_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
    // Which word each step of a round takes, the shifts of its four kinds of
    // step, and its constant.
    const ORDER: [[usize; 16]; 3] = [
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        [0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15],
        [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15],
    ];
    const SHIFT: [[u32; 4]; 3] = [[3, 7, 11, 19], [3, 5, 9, 13], [3, 9, 11, 15]];
    const ADD: [u32; 3] = [0, 0x5A82_7999, 0x6ED9_EBA1];
    let [mut a, mut b, mut c, mut d] = *state;
    for round in 0..3 {
        for step in 0..16 {
            let f = match round {
                0 => b & c | !b & d,
                1 => b & c | b & d | c & d,
                _ => b ^ c ^ d,
            };
            let sum = a.wrapping_add(f).wrapping_add(x(ORDER[round][step])).wrapping_add(ADD[round]);
            (a, d, c, b) = (d, c, b, sum.rotate_left(SHIFT[round][step % 4]));
        }
    }
    for (s, v) in state.iter_mut().zip([a, b, c, d]) {
        *s = s.wrapping_add(v);
    }
}

impl Md4 {
    /// The `buf`, `i` and `in` fields from their bytes.
    pub fn from_bytes(b: &[u8; STATE_LEN]) -> Md4 {
        let word = |i: usize| u32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]);
        let mut block = [0; 64];
        block.copy_from_slice(&b[24..]);
        Md4 { state: [word(0), word(1), word(2), word(3)], bits: u64::from(word(4)) | u64::from(word(5)) << 32, block }
    }

    /// The `buf`, `i` and `in` fields as bytes.
    pub fn to_bytes(&self) -> [u8; STATE_LEN] {
        let mut b = [0; STATE_LEN];
        let (words, block) = b.split_at_mut(24);
        let count = [self.bits as u32, (self.bits >> 32) as u32];
        for (d, w) in words.as_chunks_mut().0.iter_mut().zip(self.state.into_iter().chain(count)) {
            *d = w.to_le_bytes();
        }
        block.copy_from_slice(&self.block);
        b
    }

    /// `MD4Update`.
    pub fn update(&mut self, data: &[u8]) {
        for &byte in data {
            let at = (self.bits / 8 % 64) as usize;
            self.block[at] = byte;
            self.bits = self.bits.wrapping_add(8);
            if at == 63 {
                compress(&mut self.state, &self.block);
            }
        }
    }

    /// `MD4Final`: pad, and the digest that goes in `digest`.
    pub fn finish(&mut self) -> [u8; 16] {
        let bits = self.bits;
        self.update(&[0x80]);
        while self.bits / 8 % 64 != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_le_bytes());
        let mut digest = [0; 16];
        for (d, w) in digest.as_chunks_mut().0.iter_mut().zip(self.state) {
            *d = w.to_le_bytes();
        }
        digest
    }
}

#[cfg(test)]
mod tests {
    use md4::Digest;

    use super::*;

    #[test]
    fn pieces_and_round_trips_match_the_md4_crate() {
        let data: [u8; 300] = core::array::from_fn(|i| (i * 7 + 3) as u8);
        for len in [0, 1, 55, 56, 57, 63, 64, 65, 119, 120, 128, 300] {
            let want: [u8; 16] = md4::Md4::digest(&data[..len]).into();
            for split in [0, len / 3, len / 2, len] {
                let mut m = Md4::default();
                m.update(&data[..split]);
                let mut m = Md4::from_bytes(&m.to_bytes());
                m.update(&data[split..len]);
                assert_eq!(m.finish(), want, "len {len} split {split}");
            }
        }
    }

    #[test]
    fn rfc_1320_abc_and_the_layout() {
        let mut m = Md4::default();
        m.update(b"abc");
        let b = m.to_bytes();
        assert_eq!(b[..4], 0x6745_2301u32.to_le_bytes(), "buf[0]");
        assert_eq!(b[16..24], [24, 0, 0, 0, 0, 0, 0, 0], "i");
        assert_eq!(&b[24..27], b"abc");
        let want = [0xa4, 0x48, 0x01, 0x7a, 0xaf, 0x21, 0xd8, 0x52, 0x5f, 0xc1, 0x0a, 0xe8, 0x7a, 0xa6, 0x72, 0x9d];
        assert_eq!(m.finish(), want);
    }
}
