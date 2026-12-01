//! AES-GMAC (D580 item 3, D584 item 8): GCM's tag with an empty plaintext
//! (NIST SP 800-38D §6.4 and §7.1), the data streamed as the AAD, over the
//! `aes` and `ghash` crates. Windows takes only a 12-byte nonce, so `J0`
//! is always `IV || 0^31 || 1`.

use crate::hash::Engine;
use aes::cipher::{BlockCipherEncrypt, KeyInit};
use aes::{Aes128Enc, Aes192Enc, Aes256Enc, Block};
use ghash::GHash;
use ghash::universal_hash::UniversalHash;
use zeroize::Zeroize;

#[derive(Clone)]
enum Cipher {
    A128(Aes128Enc),
    A192(Aes192Enc),
    A256(Aes256Enc),
}

impl Cipher {
    fn encrypt(&self, b: &mut Block) {
        match self {
            Cipher::A128(c) => c.encrypt_block(b),
            Cipher::A192(c) => c.encrypt_block(b),
            Cipher::A256(c) => c.encrypt_block(b),
        }
    }
}

/// An AES-GMAC object's state: the key schedule, the GHASH state and its
/// keyed initial copy, the partial block of streamed data, the data's
/// length and the nonce.
#[derive(Clone)]
pub struct Gmac {
    cipher: Cipher,
    ghash: GHash,
    initial: GHash,
    partial: [u8; 16],
    partial_len: u8,
    nonce_set: bool,
    aad_len: u64,
    nonce: [u8; 12],
}

impl Gmac {
    /// A GMAC keyed with `key` (16, 24 or 32 bytes), if its length is an
    /// AES key's.
    pub fn keyed(key: &[u8]) -> Option<Gmac> {
        let cipher = match key.len() {
            16 => Cipher::A128(Aes128Enc::new_from_slice(key).ok()?),
            24 => Cipher::A192(Aes192Enc::new_from_slice(key).ok()?),
            32 => Cipher::A256(Aes256Enc::new_from_slice(key).ok()?),
            _ => return None,
        };
        let mut h = Block::default();
        cipher.encrypt(&mut h);
        let ghash = GHash::new(&h);
        h.zeroize();
        Some(Gmac {
            cipher,
            initial: ghash.clone(),
            ghash,
            partial: [0; 16],
            partial_len: 0,
            nonce_set: false,
            aad_len: 0,
            nonce: [0; 12],
        })
    }
}

impl core::fmt::Debug for Gmac {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Gmac")
    }
}

impl Engine for Gmac {
    fn new(secret: &[u8]) -> Self {
        match Gmac::keyed(secret) {
            Some(g) => g,
            None => unreachable!(),
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.aad_len = self.aad_len.wrapping_add(data.len() as u64);
        let p = self.partial_len as usize;
        if p > 0 {
            let take = (16 - p).min(data.len());
            self.partial[p..p + take].copy_from_slice(&data[..take]);
            self.partial_len = (p + take) as u8;
            data = &data[take..];
            if self.partial_len < 16 {
                return;
            }
            let b = Block::from(self.partial);
            self.ghash.update(&[b]);
            self.partial_len = 0;
        }
        let whole = data.len() / 16 * 16;
        for chunk in data[..whole].as_chunks::<16>().0 {
            let mut b = Block::default();
            b.copy_from_slice(chunk);
            self.ghash.update(&[b]);
        }
        let rest = &data[whole..];
        self.partial[..rest.len()].copy_from_slice(rest);
        self.partial_len = rest.len() as u8;
    }

    fn finish_into(mut self, out: &mut [u8]) {
        let p = self.partial_len as usize;
        if p > 0 {
            let partial = self.partial;
            self.ghash.update_padded(&partial[..p]);
        }
        let mut lengths = [0u8; 16];
        lengths[..8].copy_from_slice(&self.aad_len.wrapping_mul(8).to_be_bytes());
        self.ghash.update(&[Block::from(lengths)]);
        let s = self.ghash.clone().finalize();
        let mut j0 = Block::default();
        j0[..12].copy_from_slice(&self.nonce);
        j0[15] = 1;
        self.cipher.encrypt(&mut j0);
        for i in 0..16 {
            out[i] = s[i] ^ j0[i];
        }
        j0.zeroize();
    }

    fn reset(&mut self) {
        self.ghash = self.initial.clone();
        self.partial.zeroize();
        self.partial_len = 0;
        self.aad_len = 0;
        self.nonce.zeroize();
        self.nonce_set = false;
    }

    fn ready(&self) -> bool {
        self.nonce_set
    }

    fn set_iv(&mut self, iv: &[u8]) {
        if iv.len() == 12 {
            self.nonce.copy_from_slice(iv);
            self.nonce_set = true;
        }
    }
}

impl Drop for Gmac {
    fn drop(&mut self) {
        self.partial.zeroize();
        self.nonce.zeroize();
        self.aad_len = 0;
    }
}
