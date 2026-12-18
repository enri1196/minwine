//! The primitives, over the RustCrypto crates already in the workspace:
//! HMAC-SHA-512 and HMAC-SHA-1, SHA-1, DPAPI's PBKDF2 variant, and
//! AES-256-CBC on whole blocks.

use aes::Aes256;
use cipher::array::Array;
use cipher::consts::U16;
use cipher::{BlockCipherDecrypt, BlockCipherEncrypt};
use digest::{Digest, KeyInit, Mac};
use hmac::Hmac;
use sha1::Sha1;
use sha2::Sha512;
use zeroize::Zeroize;

/// SHA-512's output, and so the session key's, the sign's and the master
/// key record's HMAC's length.
pub const SHA512_LEN: usize = 64;
/// SHA-1's output: the pre-keys' length.
pub const SHA1_LEN: usize = 20;
/// AES's block, and `CRYPTPROTECTMEMORY_BLOCK_SIZE`.
pub const BLOCK: usize = 16;
/// AES-256's key.
pub const AES256_KEY: usize = 32;

type HmacSha512 = Hmac<Sha512>;
type HmacSha1 = Hmac<Sha1>;

fn keyed512(key: &[u8]) -> HmacSha512 {
    <HmacSha512 as KeyInit>::new_from_slice(key).expect("HMAC takes a key of any length")
}

/// HMAC-SHA-512 of the parts, in order, under `key`.
pub fn hmac_sha512(key: &[u8], parts: &[&[u8]]) -> [u8; SHA512_LEN] {
    let mut m = keyed512(key);
    for p in parts {
        Mac::update(&mut m, p);
    }
    let mut out = [0u8; SHA512_LEN];
    out.copy_from_slice(&m.finalize().into_bytes());
    out
}

/// HMAC-SHA-1 of the parts, in order, under `key`.
pub fn hmac_sha1(key: &[u8], parts: &[&[u8]]) -> [u8; SHA1_LEN] {
    let mut m = <HmacSha1 as KeyInit>::new_from_slice(key).expect("HMAC takes a key of any length");
    for p in parts {
        Mac::update(&mut m, p);
    }
    let mut out = [0u8; SHA1_LEN];
    out.copy_from_slice(&m.finalize().into_bytes());
    out
}

/// SHA-1 of the parts, in order.
pub fn sha1(parts: &[&[u8]]) -> [u8; SHA1_LEN] {
    let mut h = Sha1::new();
    for p in parts {
        Digest::update(&mut h, p);
    }
    let mut out = [0u8; SHA1_LEN];
    out.copy_from_slice(&h.finalize());
    out
}

/// PBKDF2 with HMAC-SHA-512 as DPAPI computes it for a master key: as RFC
/// 8018, except that each iteration's HMAC runs over the running XOR of
/// the iterations so far, not over the previous HMAC's output. The public
/// descriptions (mimikatz's `isDpapiInternal`, impacket's and hashcat's
/// `-m 15900` loop) agree; the known-answer test checks it (D959).
pub fn pbkdf2_dpapi(password: &[u8], salt: &[u8], rounds: u32, out: &mut [u8]) {
    let keyed = keyed512(password);
    for (i, chunk) in out.chunks_mut(SHA512_LEN).enumerate() {
        let index = (i as u32 + 1).to_be_bytes();
        let mut m = keyed.clone();
        Mac::update(&mut m, salt);
        Mac::update(&mut m, &index);
        let mut acc = [0u8; SHA512_LEN];
        acc.copy_from_slice(&m.finalize().into_bytes());
        for _ in 1..rounds {
            let mut m = keyed.clone();
            Mac::update(&mut m, &acc);
            let next = m.finalize().into_bytes();
            acc.iter_mut().zip(next.iter()).for_each(|(a, b)| *a ^= b);
        }
        chunk.copy_from_slice(&acc[..chunk.len()]);
        acc.zeroize();
    }
}

fn aes256(key: &[u8; AES256_KEY]) -> Aes256 {
    <Aes256 as KeyInit>::new_from_slice(key).expect("a 32-byte key")
}

/// AES-256-CBC encryption of whole blocks in place.
pub fn cbc_encrypt(key: &[u8; AES256_KEY], iv: &[u8; BLOCK], data: &mut [u8]) {
    debug_assert!(data.len().is_multiple_of(BLOCK));
    let c = aes256(key);
    let mut prev = *iv;
    for b in data.as_chunks_mut::<BLOCK>().0 {
        let mut x = *b;
        x.iter_mut().zip(prev).for_each(|(a, p)| *a ^= p);
        let mut a = Array::<u8, U16>::from(x);
        c.encrypt_block(&mut a);
        b.copy_from_slice(&a);
        prev = *b;
    }
}

/// AES-256-CBC decryption of whole blocks in place.
pub fn cbc_decrypt(key: &[u8; AES256_KEY], iv: &[u8; BLOCK], data: &mut [u8]) {
    debug_assert!(data.len().is_multiple_of(BLOCK));
    let c = aes256(key);
    let mut prev = *iv;
    for b in data.as_chunks_mut::<BLOCK>().0 {
        let this = *b;
        let mut a = Array::<u8, U16>::from(this);
        c.decrypt_block(&mut a);
        b.copy_from_slice(&a);
        b.iter_mut().zip(prev).for_each(|(x, p)| *x ^= p);
        prev = this;
    }
}

/// Equal, in time that does not depend on where they differ.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
