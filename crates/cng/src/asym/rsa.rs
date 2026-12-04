//! RSA and RSA_SIGN keys (D618 item 1, D619 items 1 and 7, D624 items 4 to
//! 6): `BCRYPT_RSAKEY_BLOB` translation with checked lengths, generation,
//! PKCS#1 v1.5 and PSS signatures, and raw, PKCS#1 v1.5 and OAEP
//! encryption over the `rsa` crate (D617 item 1).
//!
//! A key's material is its blob as Windows exports it: `RSA1` (e, n) for a
//! public key, `RSA3` (e, n, p, q, dp, dq, qInv, d) for a private one, the
//! integers big-endian at Windows' widths (r1 `gen-rsa-shape`: e in its
//! own bytes, n in ceil(bits / 8), p and q in ceil(cbModulus / 2), d = e^-1
//! mod (p - 1)(q - 1), qInv = q^-1 mod p, p and q in the order given).

extern crate alloc;

use super::{Hash, INVALID_SIGNATURE, NTE_BAD_DATA, NTE_NOT_SUPPORTED, Rng, Stage};
use crate::hash::HashAlg;
use crate::status::*;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use crypto_bigint::{BoxedUint, ConcatenatingMul, Integer, NonZero, Resize};
use nt_types::abi::Plain;
use rsa::traits::PublicKeyParts;
use rsa::{Oaep, Pkcs1v15Encrypt, Pkcs1v15Sign, PrivateKey, Pss, PublicKey};
use zeroize::Zeroize;

pub const RSA1: u32 = 0x3141_5352;
pub const RSA2: u32 = 0x3241_5352;
pub const RSA3: u32 = 0x3341_5352;
nt_types::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `BCRYPT_RSAKEY_BLOB` (mingw-w64's `bcrypt.h`): the header of an RSA
    /// key blob, the exponent, modulus and primes after it. A blob header
    /// (D688 rule 12): this module parses and builds the blobs as bytes
    /// through [`Plain`];
    /// bcrypt.dll's one projection is the `BitLength` a finalized key's
    /// `KeyLength` rewrites in its own copy of the blob, after checking the
    /// copy holds the field.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BCryptRsaKeyBlob {
        pub magic: u32 = 0,
        pub bit_length: u32 = 4,
        pub cb_public_exp: u32 = 8,
        pub cb_modulus: u32 = 12,
        pub cb_prime1: u32 = 16,
        pub cb_prime2: u32 = 20,
    }
}

/// `sizeof(BCRYPT_RSAKEY_BLOB)`.
pub const HEADER: usize = size_of::<BCryptRsaKeyBlob>();

/// The lengths generation takes (r1 `gen-lengths-RSA`: 512 to 16384 bits in
/// steps of 8).
pub fn length_ok(bits: u32) -> bool {
    (512..=16384).contains(&bits) && bits.is_multiple_of(8)
}

/// Which layout a blob type names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Public,
    Private,
    Full,
    /// `PRIVATEBLOB`: `RSA2` or `RSA3`, as the magic says.
    AnyPrivate,
}

/// The header of blob or material `b`; `None` if `b` is shorter.
fn header(b: &[u8]) -> Option<BCryptRsaKeyBlob> {
    BCryptRsaKeyBlob::read_from(b)
}

/// Big-endian bytes without leading zeros (one zero byte for 0).
fn trimmed(b: &[u8]) -> &[u8] {
    let i = b.iter().position(|&x| x != 0).unwrap_or(b.len().saturating_sub(1));
    &b[i..]
}

fn uint(b: &[u8]) -> BoxedUint {
    let b = trimmed(b);
    let bits = (8 * b.len() as u32).max(64).next_multiple_of(64);
    match BoxedUint::from_be_slice(b, bits) {
        Ok(v) => v,
        Err(_) => BoxedUint::zero_with_precision(64),
    }
}

fn bytes_of(v: &BoxedUint, width: usize) -> Vec<u8> {
    let b = v.to_be_bytes();
    let t = trimmed(&b);
    let mut out = vec![0u8; width.max(t.len())];
    let n = out.len();
    out[n - t.len()..].copy_from_slice(t);
    out
}

/// A key's integers, big-endian and trimmed.
struct Parts {
    bits: u32,
    e: Vec<u8>,
    n: Vec<u8>,
    p: Option<(Vec<u8>, Vec<u8>)>,
}

impl Drop for Parts {
    fn drop(&mut self) {
        if let Some((p, q)) = self.p.as_mut() {
            p.zeroize();
            q.zeroize();
        }
    }
}

/// The parts of stored material.
fn parts(material: &[u8]) -> Result<Parts, u32> {
    let h = header(material).ok_or(INVALID_HANDLE)?;
    let bits = h.bit_length;
    let (ce, cm, cp, cq) =
        (h.cb_public_exp as usize, h.cb_modulus as usize, h.cb_prime1 as usize, h.cb_prime2 as usize);
    let at = |o: usize, n: usize| material.get(o..o + n).ok_or(INVALID_HANDLE);
    let e = at(HEADER, ce)?.to_vec();
    let n = at(HEADER + ce, cm)?.to_vec();
    let p = if h.magic == RSA3 {
        Some((at(HEADER + ce + cm, cp)?.to_vec(), at(HEADER + ce + cm + cp, cq)?.to_vec()))
    } else {
        None
    };
    Ok(Parts { bits, e, n, p })
}

/// Windows' blob of `parts` in `form`.
fn build(p: &Parts, form: Form) -> Result<Vec<u8>, u32> {
    let e = trimmed(&p.e);
    let n = &p.n;
    let mut out = Vec::new();
    let magic = match form {
        Form::Public => RSA1,
        Form::Private => RSA2,
        Form::Full | Form::AnyPrivate => RSA3,
    };
    let primes = match form {
        Form::Public => None,
        _ => Some(p.p.as_ref().ok_or(INVALID_PARAMETER)?),
    };
    let half = n.len().div_ceil(2);
    let (pv, qv) = match primes {
        Some((pp, qq)) => (uint(pp), uint(qq)),
        None => (BoxedUint::zero_with_precision(64), BoxedUint::zero_with_precision(64)),
    };
    let cp = if primes.is_some() { half.max(trimmed(&bytes_of(&pv, 0)).len()) } else { 0 };
    let cq = if primes.is_some() { half.max(trimmed(&bytes_of(&qv, 0)).len()) } else { 0 };
    let h = BCryptRsaKeyBlob {
        magic,
        bit_length: p.bits,
        cb_public_exp: e.len() as u32,
        cb_modulus: n.len() as u32,
        cb_prime1: cp as u32,
        cb_prime2: cq as u32,
    };
    super::push_header(&mut out, h);
    out.extend_from_slice(e);
    out.extend_from_slice(n);
    if primes.is_some() {
        out.extend_from_slice(&bytes_of(&pv, cp));
        out.extend_from_slice(&bytes_of(&qv, cq));
        if magic == RSA3 {
            let (d, dp, dq, qinv) = crt(&uint(e), &pv, &qv).ok_or(INVALID_PARAMETER)?;
            for (v, w) in [(dp, cp), (dq, cq), (qinv, cp), (d, n.len())] {
                let mut b = bytes_of(&v, w);
                out.extend_from_slice(&b);
                b.zeroize();
            }
        }
    }
    Ok(out)
}

/// d = e^-1 mod (p - 1)(q - 1) (Windows' exponent, r1 `fixture-rsa*`),
/// dp, dq and qInv = q^-1 mod p, through crypto-bigint.
fn crt(e: &BoxedUint, p: &BoxedUint, q: &BoxedUint) -> Option<(BoxedUint, BoxedUint, BoxedUint, BoxedUint)> {
    let one = BoxedUint::one();
    let p1 = p.wrapping_sub(&one);
    let q1 = q.wrapping_sub(&one);
    let phi = p1.concatenating_mul(&q1);
    let phi_nz = NonZero::new(phi.clone()).into_option()?;
    let e = e.resize_unchecked(phi.bits_precision());
    let d = e.invert_mod(&phi_nz).into_option()?;
    let dp = d.rem(&NonZero::new(p1).into_option()?);
    let dq = d.rem(&NonZero::new(q1).into_option()?);
    let qr = q.resize_unchecked(p.bits_precision().max(q.bits_precision()));
    let pr = NonZero::new(p.resize_unchecked(qr.bits_precision())).into_option()?;
    let qinv = qr.rem(&pr).invert_mod(&pr).into_option()?;
    Some((d, dp, dq, qinv))
}

/// `BCryptImportKeyPair` of an RSA blob (r1 `rsablob-import-args`,
/// `-malformed-public`, `-malformed-private`, `-malformed-full`,
/// `-import-lengths`):
/// - the magic matches the type (`RSAPUBLICBLOB` and `PUBLICBLOB` take
///   `RSA1`, `RSAPRIVATEBLOB` `RSA2`, `RSAFULLPRIVATEBLOB` `RSA3`,
///   `PRIVATEBLOB` either private magic) and the input is exactly the
///   header's length, else `NTE_BAD_DATA`; so are a zero `cbPublicExp` or
///   `cbModulus`, primes declared in a public blob, and an input shorter
///   than the header;
/// - a zero `BitLength` is `NTE_NOT_SUPPORTED`; an exponent over 8 bytes
///   `STATUS_UNSUCCESSFUL`; a modulus longer than `BitLength`
///   `STATUS_INVALID_PARAMETER` (a longer `BitLength` is kept);
/// - a public key's exponent and modulus are not checked further (an even
///   one is accepted);
/// - a private blob needs both primes (`STATUS_INVALID_PARAMETER`), whose
///   product is the modulus unless `BCRYPT_NO_KEY_VALIDATION` is given; a
///   full blob's CRT values and d are recomputed from p and q (r1: a
///   changed dp still signs correctly, a changed d re-exports another).
pub fn import(form: Form, input: &[u8], validate: bool) -> Result<(u32, Stage, Vec<u8>), u32> {
    let Some(h) = header(input) else { return Err(NTE_BAD_DATA) };
    let magic = h.magic;
    let magic_ok = match form {
        Form::Public => magic == RSA1,
        Form::Private => magic == RSA2,
        Form::Full => magic == RSA3,
        Form::AnyPrivate => magic == RSA2 || magic == RSA3,
    };
    let bits = h.bit_length;
    let (ce, cm, cp, cq) =
        (u64::from(h.cb_public_exp), u64::from(h.cb_modulus), u64::from(h.cb_prime1), u64::from(h.cb_prime2));
    let len = match magic {
        RSA1 => HEADER as u64 + ce + cm + if cp != 0 || cq != 0 { u64::MAX / 4 } else { 0 },
        RSA2 => HEADER as u64 + ce + cm + cp + cq,
        _ => HEADER as u64 + ce + 2 * cm + 3 * cp + 2 * cq,
    };
    if !magic_ok || ce == 0 || cm == 0 || len != input.len() as u64 {
        return Err(NTE_BAD_DATA);
    }
    if bits == 0 {
        return Err(NTE_NOT_SUPPORTED);
    }
    if ce > 8 {
        return Err(UNSUCCESSFUL);
    }
    let (ce, cm, cp, cq) = (ce as usize, cm as usize, cp as usize, cq as usize);
    let e = trimmed(&input[HEADER..HEADER + ce]).to_vec();
    let n = trimmed(&input[HEADER + ce..HEADER + ce + cm]).to_vec();
    let n_bits = 8 * n.len() as u32 - n[0].leading_zeros();
    if n_bits > bits {
        return Err(INVALID_PARAMETER);
    }
    // The key's length is the larger of `BitLength` and the declared
    // modulus' bits (r2 `rsa2-bitlength-above keylength=2048`,
    // `rsa2-mod-leading-zero keylength=1032` for a 129-byte modulus with a
    // leading zero and `BitLength` 1024; D625 item 3).
    let bits = bits.max(8 * cm as u32);
    if magic == RSA1 {
        let p = Parts { bits, e, n, p: None };
        return Ok((bits, Stage::Public, build(&p, Form::Public)?));
    }
    if cp == 0 || cq == 0 {
        return Err(INVALID_PARAMETER);
    }
    let po = HEADER + ce + cm;
    let pp = trimmed(&input[po..po + cp]).to_vec();
    let qq = trimmed(&input[po + cp..po + cp + cq]).to_vec();
    let (pv, qv, nv) = (uint(&pp), uint(&qq), uint(&n));
    let product = pv.concatenating_mul(&qv);
    let matches = trimmed(&product.to_be_bytes()) == n.as_slice();
    let two = BoxedUint::from(2u64);
    let usable = matches && pv > two && qv > two && bool::from(nv.is_odd());
    if validate && !usable {
        return Err(INVALID_PARAMETER);
    }
    let p = Parts { bits, e, n, p: Some((pp, qq)) };
    match build(&p, Form::Full) {
        Ok(m) => Ok((bits, Stage::Private, m)),
        // Without validation an inconsistent key is kept as given; its
        // private operations fail (D624 item 5).
        Err(_) if !validate => {
            let mut m = input.to_vec();
            BCryptRsaKeyBlob { magic: RSA2, ..h }.write_to(&mut m);
            m.truncate(po + cp + cq);
            Ok((bits, Stage::Private, m))
        }
        Err(e) => Err(e),
    }
}

/// `BCryptExportKey` of stored `material` in `form`: a private form of a
/// public key is `STATUS_INVALID_PARAMETER` (D624 item 4).
pub fn export(material: &[u8], form: Form) -> Result<Vec<u8>, u32> {
    let p = parts(material)?;
    if form != Form::Public && header(material).is_some_and(|h| h.magic == RSA2) {
        // A key imported unvalidated: its private blob as given.
        if form == Form::Private {
            return Ok(material.to_vec());
        }
        return Err(INVALID_PARAMETER);
    }
    build(&p, form)
}

/// A new `bits`-bit key (65537, r1 `gen-rsa-shape exp=010001`), its
/// primes from the `rsa` crate's generator over `rng`.
pub fn generate(bits: u32, rng: &mut Rng) -> Result<Vec<u8>, u32> {
    let k = PrivateKey::new_unchecked(rng, bits as usize).map_err(|_| rng.failure.unwrap_or(INTERNAL_ERROR))?;
    let primes = rsa::traits::PrivateKeyParts::primes(&k);
    if primes.len() != 2 {
        return Err(INTERNAL_ERROR);
    }
    let p = Parts {
        bits,
        e: trimmed(&k.e().to_be_bytes()).to_vec(),
        n: trimmed(&k.n().as_ref().to_be_bytes()).to_vec(),
        p: Some((trimmed(&primes[0].to_be_bytes()).to_vec(), trimmed(&primes[1].to_be_bytes()).to_vec())),
    };
    build(&p, Form::Full)
}

pub const INTERNAL_ERROR: u32 = 0xC000_00E5;

/// The modulus length in bytes of stored `material`.
pub fn modulus_len(material: &[u8]) -> usize {
    header(material).map_or(0, |h| h.cb_modulus as usize)
}

pub fn is_private(material: &[u8]) -> bool {
    header(material).is_some_and(|h| h.magic != RSA1)
}

/// The crate's public key, or `None` for a modulus the arithmetic cannot
/// take (even; D624 item 5).
fn public_key(p: &Parts) -> Option<PublicKey> {
    let n = uint(&p.n);
    if !bool::from(n.is_odd()) || p.n.len() < 2 {
        return None;
    }
    let e = uint(&p.e);
    Some(PublicKey::new_unchecked(n, e))
}

fn private_key(p: &Parts) -> Option<PrivateKey> {
    let (pp, qq) = p.p.as_ref()?;
    let (pv, qv) = (uint(pp), uint(qq));
    let e = uint(&p.e);
    let (d, ..) = crt(&e, &pv, &qv)?;
    let n = uint(&p.n);
    PrivateKey::from_components_with_large_exponent(n.clone(), e.clone(), d.clone(), vec![pv.clone(), qv.clone()])
        .or_else(|_| PrivateKey::from_components_with_wide_primes(n, e, d, vec![pv, qv]))
        .ok()
}

// ------------------------------------------------------------ signatures

/// The DigestInfo prefix of `h` (RFC 8017 §9.2 note 1 for MD2, MD5, SHA-1
/// and SHA-2; the NIST CSOR OIDs for SHA-3 and SHAKE128, and RFC 1320's
/// for MD4, as native run r1's signatures carry them: a NULL parameter
/// everywhere, `rsasign-pkcs1-*`).
pub fn digest_info(h: Hash) -> Vec<u8> {
    let oid: &[u8] = match h {
        Hash::Plain(HashAlg::Md2) => &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x02, 0x02],
        Hash::Plain(HashAlg::Md4) => &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x02, 0x04],
        Hash::Plain(HashAlg::Md5) => &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x02, 0x05],
        Hash::Plain(HashAlg::Sha1) => &[0x2b, 0x0e, 0x03, 0x02, 0x1a],
        Hash::Plain(HashAlg::Sha256) => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01],
        Hash::Plain(HashAlg::Sha384) => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02],
        Hash::Plain(HashAlg::Sha512) => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03],
        Hash::Plain(HashAlg::Sha3_256) => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x08],
        Hash::Plain(HashAlg::Sha3_384) => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x09],
        Hash::Plain(HashAlg::Sha3_512) => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x0a],
        Hash::Shake128 => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x0b],
        Hash::Shake256 => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x0c],
    };
    // DigestInfo ::= SEQUENCE { SEQUENCE { OID, NULL }, OCTET STRING }:
    // the encoding up to the hash bytes.
    let hlen = h.digest_len() as u8;
    let alg_len = 2 + oid.len() as u8 + 2;
    let mut v = vec![0x30, alg_len + 2 + 2 + hlen, 0x30, alg_len, 0x06, oid.len() as u8];
    v.extend_from_slice(oid);
    v.extend_from_slice(&[0x05, 0x00, 0x04, hlen]);
    v
}

/// A signature scheme with its parameters, once the padding structure is
/// read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// PKCS#1 v1.5; `None`: no DigestInfo (a NULL `pszAlgId`).
    Pkcs1(Option<Hash>),
    /// PKCS#1 v1.5 verification with `BCRYPT_PAD_PKCS1_OPTIONAL_HASH_OID`:
    /// with or without the DigestInfo.
    Pkcs1Optional(Hash),
    Pss(Hash, u32),
}

/// emLen = ceil((modBits - 1) / 8) of RFC 8017 §9.1.1.
fn em_len(p: &Parts) -> usize {
    let n_bits = 8 * p.n.len() as u32 - p.n[0].leading_zeros();
    (n_bits as usize - 1).div_ceil(8)
}

/// The input length checks of `scheme` for stored `material` (r1
/// `rsasign-pkcs1-*`, `rsasign-pss*`): a hash of its algorithm's length
/// (PSS too: the crate signs only a hash of the PSS hash's length, where
/// Windows signs any length, a recorded difference, D624 item 6); without
/// a DigestInfo 1 to k - 11 bytes; a PSS salt of at most emLen - hLen - 2
/// (RFC 8017 §9.1.1, emLen = ceil((modBits - 1) / 8)).
pub fn sign_check(scheme: Scheme, material: &[u8], input_len: usize) -> Result<(), u32> {
    let p = parts(material)?;
    let k = p.n.len();
    match scheme {
        Scheme::Pkcs1(None) => {
            if input_len == 0 || input_len + 11 > k {
                return Err(INVALID_PARAMETER);
            }
        }
        Scheme::Pkcs1(Some(h)) | Scheme::Pkcs1Optional(h) => {
            if input_len != h.digest_len() {
                return Err(INVALID_PARAMETER);
            }
        }
        Scheme::Pss(h, salt) => {
            if input_len != h.digest_len() || salt as usize + h.digest_len() + 2 > em_len(&p) {
                return Err(INVALID_PARAMETER);
            }
        }
    }
    Ok(())
}

macro_rules! with_digest {
    ($h:expr, $D:ident => $body:expr, $none:expr) => {
        match $h {
            Hash::Plain(HashAlg::Sha1) => {
                type $D = sha1::Sha1;
                $body
            }
            Hash::Plain(HashAlg::Sha256) => {
                type $D = sha2::Sha256;
                $body
            }
            Hash::Plain(HashAlg::Sha384) => {
                type $D = sha2::Sha384;
                $body
            }
            Hash::Plain(HashAlg::Sha512) => {
                type $D = sha2::Sha512;
                $body
            }
            Hash::Plain(HashAlg::Md5) => {
                type $D = md5::Md5;
                $body
            }
            Hash::Plain(HashAlg::Md4) => {
                type $D = md4::Md4;
                $body
            }
            Hash::Plain(HashAlg::Md2) => {
                type $D = md2::Md2;
                $body
            }
            Hash::Plain(HashAlg::Sha3_256) => {
                type $D = sha3::Sha3_256;
                $body
            }
            Hash::Plain(HashAlg::Sha3_384) => {
                type $D = sha3::Sha3_384;
                $body
            }
            Hash::Plain(HashAlg::Sha3_512) => {
                type $D = sha3::Sha3_512;
                $body
            }
            // SHAKE as a fixed-length hash of its default length (32 or 64
            // bytes), MGF1 over it too (r3 `rsa2-hashes SHAKE128-pss-sig`,
            // `SHAKE128-oaep-ct`, opened with the fixture's key, D626 item 3).
            Hash::Shake128 => {
                type $D = digest::XofFixedWrapper<shake::Shake128, digest::consts::U32>;
                $body
            }
            Hash::Shake256 => {
                type $D = digest::XofFixedWrapper<shake::Shake256, digest::consts::U64>;
                $body
            }
        }
    };
}

/// Sign `input` (checked by [`sign_check`]) with private `material`.
pub fn sign(material: &[u8], scheme: Scheme, input: &[u8], rng: &mut Rng) -> Result<Vec<u8>, u32> {
    let p = parts(material)?;
    // An inconsistent key imported unvalidated (r2 `rsa2-unvalidated-private
    // sign=0xc0000001`).
    let key = private_key(&p).ok_or(UNSUCCESSFUL)?;
    let pkcs1 = |h: Option<Hash>| match h {
        None => Pkcs1v15Sign::new_unprefixed(),
        Some(h) => Pkcs1v15Sign { hash_len: Some(h.digest_len()), prefix: digest_info(h).into_boxed_slice() },
    };
    let r = match scheme {
        Scheme::Pkcs1(h) => key.sign_with_rng(rng, pkcs1(h), input),
        Scheme::Pkcs1Optional(h) => key.sign_with_rng(rng, pkcs1(Some(h)), input),
        Scheme::Pss(h, salt) => {
            with_digest!(h, D => key.sign_with_rng(rng, Pss::<D>::new_with_salt(salt as usize), input), return Err(NOT_SUPPORTED))
        }
    };
    let mut s = r.map_err(|_| rng.failure.unwrap_or(INVALID_PARAMETER))?;
    // The crate's output is the modulus' length already; keep Windows' k.
    let k = p.n.len();
    if s.len() < k {
        let mut padded = vec![0u8; k - s.len()];
        padded.extend_from_slice(&s);
        s.zeroize();
        return Ok(padded);
    }
    Ok(s)
}

/// Verify `sig` over `input` with `material`'s public key (r1
/// `rsasign-verify`, `-optional-oid`, `-pss`): a signature shorter than
/// the modulus is `STATUS_INVALID_PARAMETER`, any other mismatch
/// `STATUS_INVALID_SIGNATURE`.
pub fn verify(material: &[u8], scheme: Scheme, input: &[u8], sig: &[u8]) -> Result<(), u32> {
    let p = parts(material)?;
    let k = p.n.len();
    if sig.len() < k {
        return Err(INVALID_PARAMETER);
    }
    let input_ok = match scheme {
        Scheme::Pkcs1(None) => !input.is_empty(),
        Scheme::Pkcs1(Some(h)) | Scheme::Pkcs1Optional(h) => input.len() == h.digest_len(),
        // A salt longer than the modulus is refused before the signature is
        // looked at; a shorter one past emLen - hLen - 2 only fails to verify
        // (r4 `case1-pss-verify-rsa1024-sha256 salt-128=0xc000a000
        // salt-129=0xc000000d sig-long-salt-1073741824=0xc000000d`, the same
        // at 512 and 2048 bits and with SHA-512; D628 item 1).
        Scheme::Pss(h, salt) => input.len() == h.digest_len() && salt as usize <= k,
    };
    if !input_ok {
        return Err(INVALID_PARAMETER);
    }
    if sig.len() != k {
        return Err(INVALID_SIGNATURE);
    }
    // A modulus the arithmetic cannot take (an even one Windows imports)
    // verifies nothing (r2 `rsa2-mod-even verify=0xc000a000`).
    let Some(key) = public_key(&p) else { return Err(INVALID_SIGNATURE) };
    let ok = match scheme {
        Scheme::Pkcs1(None) => key.verify(Pkcs1v15Sign::new_unprefixed(), input, sig).is_ok(),
        Scheme::Pkcs1(Some(h)) => {
            let padding = Pkcs1v15Sign { hash_len: Some(h.digest_len()), prefix: digest_info(h).into_boxed_slice() };
            key.verify(padding, input, sig).is_ok()
        }
        Scheme::Pkcs1Optional(h) => {
            let with = Pkcs1v15Sign { hash_len: Some(h.digest_len()), prefix: digest_info(h).into_boxed_slice() };
            key.verify(with, input, sig).is_ok() || key.verify(Pkcs1v15Sign::new_unprefixed(), input, sig).is_ok()
        }
        Scheme::Pss(h, salt) => with_digest!(h, D => {
            let pss = Pss::<D> { blinded: false, digest: <D as digest::Digest>::new(), salt_len: Some(salt as usize) };
            key.verify(pss, input, sig).is_ok()
        }, return Err(NOT_SUPPORTED)),
    };
    if ok { Ok(()) } else { Err(INVALID_SIGNATURE) }
}

// ------------------------------------------------------------ encryption

/// An encryption scheme, once the flags and padding structure are read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Crypt {
    /// `BCRYPT_PAD_NONE`, and flags 0 (r1 `rsaenc-flags0` equals `none`).
    Raw,
    Pkcs1,
    /// OAEP with its hash and label.
    Oaep(Hash, Box<[u8]>),
}

/// `BCryptEncrypt` of `input` with `material` (r1 `rsaenc-*`): raw needs at
/// least k bytes whose value is below n; PKCS#1 v1.5 at most k - 11 bytes;
/// OAEP at most k - 2hLen - 2. The k-byte ciphertext.
pub fn encrypt(material: &[u8], scheme: &Crypt, input: &[u8], rng: &mut Rng) -> Result<Vec<u8>, u32> {
    let p = parts(material)?;
    let k = p.n.len();
    let key = public_key(&p).ok_or(INVALID_PARAMETER)?;
    let out = match scheme {
        Crypt::Raw => {
            if input.len() < k {
                return Err(INVALID_PARAMETER);
            }
            let m = uint(input);
            if m >= uint(&p.n) {
                return Err(INVALID_PARAMETER);
            }
            let c = rsa::hazmat::rsa_encrypt(&key, &m.resize_unchecked(key.n().as_ref().bits_precision()))
                .map_err(|_| INVALID_PARAMETER)?;
            bytes_of(&c, k)
        }
        Crypt::Pkcs1 => {
            if input.len() + 11 > k {
                return Err(INVALID_PARAMETER);
            }
            key.encrypt(rng, Pkcs1v15Encrypt, input).map_err(|_| rng.failure.unwrap_or(INVALID_PARAMETER))?
        }
        Crypt::Oaep(h, label) => {
            let hl = h.digest_len();
            if input.len() + 2 * hl + 2 > k {
                return Err(INVALID_PARAMETER);
            }
            with_digest!(*h, D => {
                let o = Oaep::<D> { digest: <D as digest::Digest>::new(), mgf_digest: <D as digest::Digest>::new(), label: Some(label.clone()) };
                key.encrypt(rng, o, input).map_err(|_| rng.failure.unwrap_or(INVALID_PARAMETER))?
            }, return Err(NOT_SUPPORTED))
        }
    };
    let mut c = out;
    if c.len() < k {
        let mut v = vec![0u8; k - c.len()];
        v.extend_from_slice(&c);
        c = v;
    }
    Ok(c)
}

/// `BCryptDecrypt` of `input` with private `material` (r1
/// `rsaenc-pkcs1-sizes`, `-oaep-*`, `-args`): the ciphertext is exactly k
/// bytes; a public key is `STATUS_INVALID_PARAMETER`; a block that does not
/// decode is `STATUS_INVALID_PARAMETER` (Windows rejects explicitly, so
/// PKCS#1 v1.5 decoding is RFC 8017 §7.2.2 step 3 over the crate's raw
/// decryption, D624 item 6, where the crate's own decryption answers with
/// implicit rejection). The plaintext (raw: all k bytes).
pub fn decrypt(material: &[u8], scheme: &Crypt, input: &[u8], rng: &mut Rng) -> Result<Vec<u8>, u32> {
    let p = parts(material)?;
    let k = p.n.len();
    if input.len() != k || p.p.is_none() {
        return Err(INVALID_PARAMETER);
    }
    let key = private_key(&p).ok_or(INVALID_PARAMETER)?;
    let raw = |rng: &mut Rng| -> Result<Vec<u8>, u32> {
        let c = uint(input);
        if c >= uint(&p.n) {
            return Err(INVALID_PARAMETER);
        }
        let c = c.resize_unchecked(key.n().as_ref().bits_precision());
        let m = rsa::hazmat::rsa_decrypt_and_check(&key, Some(rng), &c).map_err(|_| INVALID_PARAMETER)?;
        Ok(bytes_of(&m, k))
    };
    match scheme {
        Crypt::Raw => raw(rng),
        Crypt::Pkcs1 => {
            let mut em = raw(rng)?;
            let r = pkcs1_decode(&em, k);
            em.zeroize();
            r
        }
        Crypt::Oaep(h, label) => with_digest!(*h, D => {
            // RFC 8017 §7.1.2 step 3g's leading byte Y = 0: the crate's
            // decoding (rsa 0.10.0) does not check it (Wycheproof
            // `rsa_oaep_2048_sha256_mgf1sha256_test.json` tcId 23 "First byte
            // is 1" decrypts), so the raw block's first byte is checked here,
            // after the crate's decoding has run either way (D624 item 6).
            let mut em = raw(rng)?;
            let y_zero = em[0] == 0;
            em.zeroize();
            let o = Oaep::<D> { digest: <D as digest::Digest>::new(), mgf_digest: <D as digest::Digest>::new(), label: Some(label.clone()) };
            match key.decrypt_blinded(rng, o, input) {
                Ok(m) if y_zero => Ok(m),
                Ok(mut m) => {
                    m.zeroize();
                    Err(INVALID_PARAMETER)
                }
                Err(_) => Err(INVALID_PARAMETER),
            }
        }, Err(NOT_SUPPORTED)),
    }
}

/// EME-PKCS1-v1_5 decoding (RFC 8017 §7.2.2 step 3): EM = 0x00 ‖ 0x02 ‖ PS
/// ‖ 0x00 ‖ M with at least eight nonzero PS bytes. The scan runs over the
/// whole block whatever it finds, with masks instead of branches, and one
/// test decides, so the time does not depend on where the block fails.
fn pkcs1_decode(em: &[u8], k: usize) -> Result<Vec<u8>, u32> {
    if em.len() != k || k < 11 {
        return Err(INVALID_PARAMETER);
    }
    // All-ones when `x` is zero, else zero.
    let is_zero = |x: usize| ((x | x.wrapping_neg()) >> (usize::BITS - 1)).wrapping_sub(1);
    let mut bad = usize::from(em[0]) | (usize::from(em[1]) ^ 2);
    let mut found = 0usize;
    let mut index = 0usize;
    for (i, &b) in em.iter().enumerate().skip(2) {
        let first = is_zero(usize::from(b)) & !found;
        index |= i & first;
        found |= first;
    }
    bad |= !found & 1;
    // PS is at least 8 bytes: the zero is at index 10 or later.
    bad |= index.wrapping_sub(10) >> (usize::BITS - 1);
    if bad != 0 {
        return Err(INVALID_PARAMETER);
    }
    Ok(em[index + 1..].to_vec())
}
