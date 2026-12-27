//! ntdll's `A_SHAInit`, `A_SHAUpdate` and `A_SHAFinal` (D1275): SHA-1 over
//! the caller's context.
//!
//! ```c
//! typedef struct {
//!     UCHAR buffer[64];    /* the block being filled */
//!     ULONG state[5];
//!     ULONG count[2];      /* bytes hashed, high word first */
//! } A_SHA_CTX;
//! ```
//!
//! Native run 51923981536 has the text being hashed at the context's start
//! (D1400), not behind the state, as the `sha.h` of Microsoft's Windows Media
//! Format SDK has it, whose structure is 24 bytes larger; run 52106714478 has
//! the state and the count behind the block as here (D1416). The block function is the pinned `sha1` crate's.

/// The bytes of a context.
pub const STATE_LEN: usize = 92;
/// Those behind `buffer`.
const STATE_AT: usize = 64;

/// FIPS 180-4's initial state.
const INIT: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];

/// The context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sha1 {
    pub state: [u32; 5],
    /// Bytes hashed.
    pub count: u64,
    /// The first `count % 64` bytes are the unfinished block.
    pub block: [u8; 64],
}

impl Default for Sha1 {
    fn default() -> Self {
        Sha1 { state: INIT, count: 0, block: [0; 64] }
    }
}

impl Sha1 {
    pub fn from_bytes(b: &[u8; STATE_LEN]) -> Sha1 {
        let words = b[STATE_AT..].as_chunks().0;
        let word = |i: usize| u32::from_le_bytes(words[i]);
        let mut block = [0; 64];
        block.copy_from_slice(&b[..STATE_AT]);
        Sha1 { state: core::array::from_fn(word), count: u64::from(word(5)) << 32 | u64::from(word(6)), block }
    }

    pub fn to_bytes(&self) -> [u8; STATE_LEN] {
        let mut b = [0; STATE_LEN];
        let count = [(self.count >> 32) as u32, self.count as u32];
        let (block, words) = b.split_at_mut(STATE_AT);
        for (d, w) in words.as_chunks_mut().0.iter_mut().zip(self.state.into_iter().chain(count)) {
            *d = w.to_le_bytes();
        }
        block.copy_from_slice(&self.block);
        b
    }

    /// `A_SHAUpdate`.
    pub fn update(&mut self, data: &[u8]) {
        for &byte in data {
            let at = (self.count % 64) as usize;
            self.block[at] = byte;
            self.count = self.count.wrapping_add(1);
            if at == 63 {
                sha1::block_api::compress(&mut self.state, &[self.block]);
            }
        }
    }

    /// `A_SHAFinal`'s digest. The context starts over, a rule known from
    /// Wine (D1276).
    pub fn finish(&mut self) -> [u8; 20] {
        let bits = self.count.wrapping_mul(8);
        self.update(&[0x80]);
        while self.count % 64 != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        let mut digest = [0; 20];
        for (d, w) in digest.as_chunks_mut().0.iter_mut().zip(self.state) {
            *d = w.to_be_bytes();
        }
        *self = Sha1::default();
        digest
    }
}

#[cfg(test)]
mod tests {
    use sha1::Digest;

    use super::*;

    #[test]
    fn pieces_and_round_trips_match_one_pass() {
        let data: [u8; 300] = core::array::from_fn(|i| (i * 7 + 3) as u8);
        for len in [0, 1, 55, 56, 57, 63, 64, 65, 119, 120, 128, 300] {
            let want: [u8; 20] = sha1::Sha1::digest(&data[..len]).into();
            for split in [0, len / 3, len / 2, len] {
                let mut h = Sha1::default();
                h.update(&data[..split]);
                let mut h = Sha1::from_bytes(&h.to_bytes());
                h.update(&data[split..len]);
                assert_eq!(h.finish(), want, "len {len} split {split}");
                assert_eq!(h, Sha1::default());
            }
        }
        let h = Sha1 { count: 0x1_0000_0002, ..Sha1::default() };
        assert_eq!(h.to_bytes()[84..], [1, 0, 0, 0, 2, 0, 0, 0]);
        let mut h = Sha1::default();
        h.update(b"at the start");
        assert_eq!(h.to_bytes()[..12], *b"at the start");
        assert_eq!(Sha1::from_bytes(&h.to_bytes()), h);
    }
}
