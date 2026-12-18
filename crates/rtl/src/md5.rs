//! ntdll's `MD5Init`, `MD5Update` and `MD5Final` (D971) over the caller's
//! `MD5_CTX`:
//!
//! ```c
//! typedef struct {
//!     ULONG i[2];          /* bits hashed, low word first */
//!     ULONG buf[4];        /* the state A, B, C, D */
//!     unsigned char in[64]; /* the block being filled */
//!     unsigned char digest[16];
//! } MD5_CTX;
//! ```
//!
//! The layout and the three functions are documented (the `MD5_CTX`
//! structure and `MD5Init` in the Cryptography reference); the count and
//! buffer rules are RFC 1321's reference code, whose field names Windows'
//! structure keeps. All the state lives in the caller's structure: ntdll
//! reads it, [`Md5`] works on the copy and ntdll writes it back. The block
//! function is the pinned `md-5` crate's `block_api::compress` (D971).

/// The bytes of `i`, `buf` and `in`; `digest` follows them.
pub const STATE_LEN: usize = 88;
/// `sizeof(MD5_CTX)`.
pub const CTX_LEN: usize = STATE_LEN + 16;

/// RFC 1321's initial state.
const INIT: [u32; 4] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476];

/// An `MD5_CTX` without its digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Md5 {
    /// `i`: the number of bits hashed, modulo 2^64.
    pub count: [u32; 2],
    /// `buf`.
    pub state: [u32; 4],
    /// `in`: the first `count / 8 % 64` bytes are the unfinished block.
    pub block: [u8; 64],
}

impl Default for Md5 {
    fn default() -> Self {
        Md5::new()
    }
}

impl Md5 {
    /// What `MD5Init` stores: no bits, the initial state. `in` is left as
    /// zeroes here; ntdll does not write it (RFC 1321's `MD5Init` does not).
    pub const fn new() -> Md5 {
        Md5 { count: [0, 0], state: INIT, block: [0; 64] }
    }

    /// The `i`, `buf` and `in` fields from their bytes.
    pub fn from_bytes(b: &[u8; STATE_LEN]) -> Md5 {
        let word = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        let mut block = [0; 64];
        block.copy_from_slice(&b[24..88]);
        Md5 { count: [word(0), word(4)], state: [word(8), word(12), word(16), word(20)], block }
    }

    /// The `i`, `buf` and `in` fields as bytes.
    pub fn to_bytes(&self) -> [u8; STATE_LEN] {
        let mut b = [0; STATE_LEN];
        for (i, w) in self.count.iter().chain(self.state.iter()).enumerate() {
            b[4 * i..4 * i + 4].copy_from_slice(&w.to_le_bytes());
        }
        b[24..].copy_from_slice(&self.block);
        b
    }

    fn bits(&self) -> u64 {
        u64::from(self.count[0]) | u64::from(self.count[1]) << 32
    }

    /// `MD5Update`: hash `data` after what came before.
    pub fn update(&mut self, data: impl IntoIterator<Item = u8>) {
        let mut bits = self.bits();
        let mut at = (bits / 8 % 64) as usize;
        for byte in data {
            self.block[at] = byte;
            at += 1;
            bits = bits.wrapping_add(8);
            if at == 64 {
                md5::block_api::compress(&mut self.state, &[self.block]);
                at = 0;
            }
        }
        self.count = [bits as u32, (bits >> 32) as u32];
    }

    /// `MD5Final`: pad as RFC 1321 does (0x80, zeroes to 56 bytes past a
    /// block, the bit count), through [`update`](Self::update) so the count
    /// grows with the padding as the reference's does, and return the
    /// digest that goes in `digest`.
    pub fn finish(&mut self) -> [u8; 16] {
        let bits = self.bits();
        let used = (bits / 8 % 64) as usize;
        let pad = if used < 56 { 56 - used } else { 120 - used };
        self.update(core::iter::once(0x80).chain(core::iter::repeat_n(0, pad - 1)));
        self.update(bits.to_le_bytes());
        let mut digest = [0; 16];
        for (i, w) in self.state.iter().enumerate() {
            digest[4 * i..4 * i + 4].copy_from_slice(&w.to_le_bytes());
        }
        digest
    }
}

#[cfg(test)]
mod tests {
    use md5::Digest;

    use super::*;

    fn hex(d: [u8; 16]) -> [u8; 32] {
        let mut out = [0; 32];
        for (i, b) in d.iter().enumerate() {
            out[2 * i] = b"0123456789abcdef"[(b >> 4) as usize];
            out[2 * i + 1] = b"0123456789abcdef"[(b & 15) as usize];
        }
        out
    }

    #[test]
    fn rfc_1321_test_suite() {
        for (input, digest) in [
            ("", "d41d8cd98f00b204e9800998ecf8427e"),
            ("a", "0cc175b9c0f1b6a831c399e269772661"),
            ("abc", "900150983cd24fb0d6963f7d28e17f72"),
            ("message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
            ("abcdefghijklmnopqrstuvwxyz", "c3fcd3d76192e4007dfb496cca67e13b"),
            (
                "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
                "57edf4a22be3c955ac49da2e2107b67a",
            ),
        ] {
            let mut m = Md5::new();
            m.update(input.bytes());
            assert_eq!(&hex(m.finish()), digest.as_bytes(), "{input:?}");
        }
    }

    #[test]
    fn pieces_and_round_trips_match_one_pass() {
        let data: [u8; 300] = core::array::from_fn(|i| (i * 7 + 3) as u8);
        for len in [0, 1, 55, 56, 57, 63, 64, 65, 119, 120, 128, 300] {
            let want: [u8; 16] = md5::Md5::digest(&data[..len]).into();
            for split in [0, len / 3, len / 2, len] {
                let mut m = Md5::new();
                m.update(data[..split].iter().copied());
                // ntdll stores the context between calls.
                let mut m = Md5::from_bytes(&m.to_bytes());
                m.update(data[split..len].iter().copied());
                assert_eq!(m.finish(), want, "len {len} split {split}");
            }
        }
    }

    #[test]
    fn the_context_layout_is_md5_ctx() {
        let mut m = Md5::new();
        m.update([1, 2, 3]);
        let b = m.to_bytes();
        assert_eq!(&b[0..8], &[24, 0, 0, 0, 0, 0, 0, 0], "i: 24 bits, low word first");
        assert_eq!(&b[8..12], &0x6745_2301u32.to_le_bytes(), "buf[0]");
        assert_eq!(&b[24..27], &[1, 2, 3], "in");
        assert_eq!(CTX_LEN, 104);
        // The count grows with the padding, as RFC 1321's MD5Final's does.
        m.finish();
        assert_eq!(m.count, [512, 0]);
        // A count past 2^32 bits carries into i[1].
        let mut m = Md5 { count: [u32::MAX - 7, 0], ..Md5::new() };
        m.update([0]);
        assert_eq!(m.count, [0, 1]);
    }
}
