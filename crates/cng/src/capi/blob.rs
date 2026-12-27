//! The CryptoAPI's key blobs (M11, D1309), as Learn lays them out ("Base
//! Provider Key BLOBs", `PLAINTEXTKEYBLOB`): a `BLOBHEADER`, then an RSA
//! key, a wrapped session key or a session key's bytes. Every length in a
//! blob is the caller's and is checked against the bytes there are.

use super::keys::{CALG_RSA_KEYX, CALG_RSA_SIGN};
use super::*;

pub const SIMPLEBLOB: u32 = 1;
pub const PUBLICKEYBLOB: u32 = 6;
pub const PRIVATEKEYBLOB: u32 = 7;
pub const PLAINTEXTKEYBLOB: u32 = 8;
pub const OPAQUEKEYBLOB: u32 = 9;
pub const PUBLICKEYBLOBEX: u32 = 0xA;
pub const SYMMETRICWRAPKEYBLOB: u32 = 0xB;

/// `CUR_BLOB_VERSION`.
const VERSION: u8 = 2;
/// `sizeof(BLOBHEADER)`.
pub const HEADER: usize = 8;
/// `BLOBHEADER` and `RSAPUBKEY`.
pub const RSA_HEADER: usize = 20;
const RSA1: u32 = u32::from_le_bytes(*b"RSA1");
const RSA2: u32 = u32::from_le_bytes(*b"RSA2");
/// The longest blob read: a 16384-bit private key's, and a wrapping
/// cipher's block of padding.
pub const MAX_BLOB: usize = RSA_HEADER + 9 * 1024 + 32;

/// `SIMPLEBLOB`'s and `PLAINTEXTKEYBLOB`'s header: a `BLOBHEADER` and a word.
const WORD_HEADER: usize = HEADER + 4;

/// Word `i` of a blob: every header is made of words.
fn word(b: &[u8], i: usize) -> Option<u32> {
    b.as_chunks::<4>().0.get(i).map(|&w| u32::from_le_bytes(w))
}

/// A `BLOBHEADER` of `kind` for `alg`.
pub fn header(kind: u32, alg: u32) -> [u8; HEADER] {
    let a = alg.to_le_bytes();
    [kind as u8, VERSION, 0, 0, a[0], a[1], a[2], a[3]]
}

/// The kind and algorithm of a blob: `NTE_BAD_DATA` when it is shorter than
/// its header, `NTE_BAD_VER` for another version (Learn).
pub fn parse_header(b: &[u8]) -> Result<(u32, u32), u32> {
    let alg = word(b, 1).ok_or(NTE_BAD_DATA)?;
    if b[1] != VERSION {
        return Err(NTE_BAD_VER);
    }
    Ok((u32::from(b[0]), alg))
}

/// The bytes a modulus of `bits` needs, the CRT half its.
const fn half(bits: usize) -> usize {
    bits.div_ceil(16)
}

/// The length of a `PRIVATEKEYBLOB` of a modulus of `bits`: the modulus, the
/// two primes, their exponents and the coefficient (half each), and the
/// private exponent.
pub const fn private_len(bits: usize) -> usize {
    RSA_HEADER + 2 * bits.div_ceil(8) + 5 * half(bits)
}

/// An RSA blob read by [`rsa`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rsa {
    pub alg: u32,
    pub bits: u32,
    pub private: bool,
    /// The bytes of the blob that count; any after them are ignored.
    pub len: usize,
}

/// Check a `PUBLICKEYBLOB` or `PRIVATEKEYBLOB`: `NTE_BAD_ALGID` for an
/// algorithm that is not RSA's, `NTE_BAD_LEN` for a blob shorter than its
/// modulus length needs (native run 52106714478, a public one; D1417), and
/// `NTE_BAD_DATA` for another magic, a modulus length that is not 384 to 16384
/// bits in bytes, or a blob without its header (inferred: Learn names the
/// errors without cases).
pub fn rsa(b: &[u8]) -> Result<Rsa, u32> {
    let (kind, alg) = parse_header(b)?;
    if !matches!(alg, CALG_RSA_KEYX | CALG_RSA_SIGN) {
        return Err(NTE_BAD_ALGID);
    }
    let (Some(magic), Some(bits), Some(_exponent)) = (word(b, 2), word(b, 3), word(b, 4)) else {
        return Err(NTE_BAD_DATA);
    };
    let private = match (kind, magic) {
        (PUBLICKEYBLOB, RSA1) => false,
        (PRIVATEKEYBLOB, RSA2) => true,
        (PUBLICKEYBLOB | PRIVATEKEYBLOB, _) => return Err(NTE_BAD_DATA),
        _ => return Err(NTE_BAD_TYPE),
    };
    if !(384..=16384).contains(&bits) || !bits.is_multiple_of(8) {
        return Err(NTE_BAD_DATA);
    }
    let len = if private { private_len(bits as usize) } else { RSA_HEADER + bits as usize / 8 };
    if b.len() < len {
        return Err(NTE_BAD_LEN);
    }
    Ok(Rsa { alg, bits, private, len })
}

/// The length of the `PUBLICKEYBLOB` within an RSA blob of `bits`.
pub fn public_len(bits: u32) -> usize {
    RSA_HEADER + bits as usize / 8
}

/// Turn the first [`public_len`] bytes of a private blob into the public
/// one: the header's kind and the magic differ.
pub fn make_public(b: &mut [u8]) {
    b[0] = PUBLICKEYBLOB as u8;
    b[8..12].copy_from_slice(b"RSA1");
}

/// `BCRYPT_RSAPUBLIC_BLOB`'s length for the public key of an RSA blob.
pub fn bcrypt_public_len(bits: u32) -> usize {
    24 + 4 + bits as usize / 8
}

/// Write `BCRYPT_RSAPUBLIC_BLOB` (Learn: `BCRYPT_RSAKEY_BLOB`, then the
/// public exponent and the modulus, big-endian) for the RSA blob `b`.
pub fn to_bcrypt_public(b: &[u8], bits: u32, out: &mut [u8]) {
    let n = bits as usize / 8;
    for (at, v) in [(0, RSA1), (4, bits), (8, 4), (12, n as u32), (16, 0), (20, 0)] {
        out[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    out[24..28].copy_from_slice(&b[16..20]);
    out[24..28].reverse();
    out[28..28 + n].copy_from_slice(&b[RSA_HEADER..RSA_HEADER + n]);
    out[28..28 + n].reverse();
}

/// The parts of a `SIMPLEBLOB`: the wrapping algorithm and the wrapped key.
/// `NTE_BAD_DATA` when it has none.
pub fn simple(b: &[u8]) -> Result<(u32, &[u8]), u32> {
    match (word(b, 2), b.get(WORD_HEADER..)) {
        (Some(alg), Some(key)) if !key.is_empty() => Ok((alg, key)),
        _ => Err(NTE_BAD_DATA),
    }
}

/// The key bytes of a `PLAINTEXTKEYBLOB`: `NTE_BAD_DATA` when the length it
/// gives is zero or more than there is.
pub fn plaintext(b: &[u8]) -> Result<&[u8], u32> {
    let n = word(b, 2).ok_or(NTE_BAD_DATA)? as usize;
    if n == 0 {
        return Err(NTE_BAD_DATA);
    }
    b.get(WORD_HEADER..).and_then(|k| k.get(..n)).ok_or(NTE_BAD_DATA)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capi::keys::CALG_RC2;

    fn public(bits: u32, data: usize) -> std::vec::Vec<u8> {
        let mut b = std::vec::Vec::from(header(PUBLICKEYBLOB, CALG_RSA_KEYX));
        b.extend(b"RSA1");
        b.extend(bits.to_le_bytes());
        b.extend(65537u32.to_le_bytes());
        b.extend((0..data).map(|i| i as u8));
        b
    }

    #[test]
    fn rsa_blobs_are_bounded() {
        let b = public(512, 64);
        assert_eq!(rsa(&b), Ok(Rsa { alg: CALG_RSA_KEYX, bits: 512, private: false, len: 84 }));
        // One byte short at every length, and bytes after the key.
        for n in 0..b.len() {
            let e = if n < RSA_HEADER { NTE_BAD_DATA } else { NTE_BAD_LEN };
            assert_eq!(rsa(&b[..n]), Err(e), "{n}");
        }
        assert_eq!(rsa(&public(512, 70)).unwrap().len, 84);
        for bits in [0, 8, 376, 513, 16392, u32::MAX, 0x8000_0000] {
            assert_eq!(rsa(&public(bits, 4096)), Err(NTE_BAD_DATA), "{bits}");
        }
        let mut c = b.clone();
        c[1] = 1;
        assert_eq!(rsa(&c), Err(NTE_BAD_VER));
        let mut c = b.clone();
        c[4..8].copy_from_slice(&CALG_RC2.to_le_bytes());
        assert_eq!(rsa(&c), Err(NTE_BAD_ALGID));
        let mut c = b.clone();
        c[0] = PLAINTEXTKEYBLOB as u8;
        assert_eq!(rsa(&c), Err(NTE_BAD_TYPE));
        // A private blob needs the private parts, and its own magic.
        let mut c = b.clone();
        c[0] = PRIVATEKEYBLOB as u8;
        assert_eq!(rsa(&c), Err(NTE_BAD_DATA));
        c[8..12].copy_from_slice(b"RSA2");
        assert_eq!(rsa(&c), Err(NTE_BAD_LEN));
        c.resize(private_len(512), 0);
        assert!(rsa(&c).unwrap().private);
        make_public(&mut c);
        assert_eq!(rsa(&c).unwrap(), rsa(&b).unwrap());
        // Learn's layout: 9 halves of the modulus and the header.
        assert_eq!(private_len(1024), 20 + 9 * 64);
        assert!(private_len(16384) <= MAX_BLOB);
    }

    #[test]
    fn the_public_key_for_bcrypt_is_big_endian() {
        let b = public(512, 64);
        let mut out = std::vec![0u8; bcrypt_public_len(512)];
        to_bcrypt_public(&b, 512, &mut out);
        assert_eq!(&out[..4], b"RSA1");
        assert_eq!(&out[24..28], &[0, 1, 0, 1]);
        assert_eq!((out[28], out[91]), (63, 0));
    }

    #[test]
    fn wrapped_and_plain_keys() {
        let mut b = std::vec::Vec::from(header(PLAINTEXTKEYBLOB, CALG_RC2));
        assert_eq!(b, [8, 2, 0, 0, 2, 0x66, 0, 0]);
        assert_eq!(parse_header(&b[..7]), Err(NTE_BAD_DATA));
        assert_eq!(plaintext(&b), Err(NTE_BAD_DATA));
        b.extend(3u32.to_le_bytes());
        b.extend([1, 2]);
        assert_eq!(plaintext(&b), Err(NTE_BAD_DATA));
        b.extend([3, 4]);
        assert_eq!(plaintext(&b), Ok(&[1, 2, 3][..]));
        b[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(plaintext(&b), Err(NTE_BAD_DATA));
        b[8..12].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(plaintext(&b), Err(NTE_BAD_DATA));
        assert_eq!(simple(&b[..12]), Err(NTE_BAD_DATA));
        assert_eq!(simple(&b).unwrap().1.len(), 4);
    }
}
