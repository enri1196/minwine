//! Finite-field Diffie-Hellman keys (D618 item 1, D620 item 1, D624 items
//! 2, 4, 8 and 9): `BCRYPT_DH_KEY_BLOB` and `DHParameters` translation with
//! checked lengths, default groups, generation and agreement over
//! `crypto-bigint` (D617 item 3: modular exponentiation is the primitive, and
//! it is the crate's).
//!
//! A key's material is its blob as Windows exports it: `DHPB` (cbKey, p, g,
//! y) for a public key, `DHPV` (cbKey, p, g, y, x) for a private one, every
//! integer big-endian at cbKey bytes (r1 `dhblob-dh-DHPRIVATEBLOB-export`: x
//! at the modulus' width, `fixture-dh` x of 1024 bits). A pending key with
//! `DHParameters` holds the parameter blob (`DHPM`: cbLength, magic,
//! cbKeyLength, p, g) until it is finalized.

extern crate alloc;

use super::fips186::{self as f, be, int, modulus, pow_mod};
use super::{Rng, Stage, ffdhe};
use crate::status::*;
use alloc::vec::Vec;
use crypto_bigint::BoxedUint;
use nt_types::abi::Plain;

pub const DHPB: u32 = 0x4250_4844;
pub const DHPV: u32 = 0x5650_4844;
/// `BCRYPT_DH_PARAMETERS_MAGIC`.
pub const DHPM: u32 = 0x4D50_4844;
nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `BCRYPT_DH_KEY_BLOB` (mingw-w64's `bcrypt.h`): the header of a DH key
    /// blob, p, g, y (and x) after it. A blob header (D688 rule 12), parsed
    /// and built as bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DhKeyBlob {
        pub magic: u32 = 0,
        pub cb_key: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `BCRYPT_DH_PARAMETER_HEADER` (mingw-w64's `bcrypt.h`): the header of
    /// a `DHParameters` blob, p and g after it; parsed and built as bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DhParameterHeader {
        pub cb_length: u32 = 0,
        pub magic: u32 = 4,
        pub cb_key_length: u32 = 8,
    }
}

/// `sizeof(BCRYPT_DH_KEY_BLOB)`.
pub const HEADER: usize = DhKeyBlob::SIZE;
/// `sizeof(BCRYPT_DH_PARAMETER_HEADER)`.
pub const PARAM_HEADER: usize = DhParameterHeader::SIZE;

/// The lengths generation takes (r1 `gen-lengths-DH`: 0, or 512 to 4096
/// bits in steps of 8).
pub fn length_ok(bits: u32) -> bool {
    bits == 0 || ((512..=4096).contains(&bits) && bits.is_multiple_of(8))
}

/// The integers of stored material (a key blob, or a pending key's
/// parameter blob).
#[derive(Clone, Copy, Debug)]
pub struct Parts<'a> {
    pub cb: usize,
    pub p: &'a [u8],
    pub g: &'a [u8],
    pub y: Option<&'a [u8]>,
    pub x: Option<&'a [u8]>,
}

/// The parts of stored `material`.
pub fn parts(m: &[u8]) -> Result<Parts<'_>, u32> {
    let h = DhKeyBlob::read_from(m).ok_or(INVALID_HANDLE)?;
    let (start, cb, n) = match (h.magic, DhParameterHeader::read_from(m)) {
        (DHPB, _) => (HEADER, h.cb_key as usize, 3),
        (DHPV, _) => (HEADER, h.cb_key as usize, 4),
        (_, Some(ph)) if ph.magic == DHPM => (PARAM_HEADER, ph.cb_key_length as usize, 2),
        _ => return Err(INVALID_HANDLE),
    };
    if m.len() != start + n * cb {
        return Err(INVALID_HANDLE);
    }
    let at = |i: usize| &m[start + i * cb..start + (i + 1) * cb];
    Ok(Parts { cb, p: at(0), g: at(1), y: (n >= 3).then(|| at(2)), x: (n == 4).then(|| at(3)) })
}

/// `BCryptImportKeyPair` of a `DHPUBLICBLOB` or `DHPRIVATEBLOB` (`PUBLICBLOB`
/// and `PRIVATEBLOB` too: DH has one magic of each kind) (r1
/// `dhblob-malformed`, `-*-export reimport=0x0`):
/// - the magic matches the type and the input is exactly the header's
///   length (`cb-minus1`, `cb-plus1`, `private-magic`, `cbkey-minus1`), and
///   cbKey is a length generation takes, else `STATUS_INVALID_PARAMETER`;
/// - an even p is `STATUS_INVALID_PARAMETER` (not observed: the arithmetic
///   needs an odd modulus; r1's `p-changed` keeps p odd and imports);
/// - p and g are not checked further (`g1=0x0`, `p-changed=0x0`);
/// - 1 < y < p - 1 unless `BCRYPT_NO_KEY_VALIDATION` (`y0`, `y1`,
///   `y-equals-p`, `y-p-minus-1` `STATUS_INVALID_PARAMETER`,
///   `y-p-minus-1-no-validation=0x0`);
/// - a private x of 0 is `STATUS_INVALID_PARAMETER` (`x0`); on groups other
///   than RFC 7919's, y is not recomputed or compared with g^x
///   (`x-changed=0x0`), and is kept as given; on RFC 7919's, validation
///   checks x < q and y = g^x (r4, below).
pub fn import(private: bool, input: &[u8], validate: bool) -> Result<(u32, Stage, Vec<u8>), u32> {
    let Some(h) = DhKeyBlob::read_from(input) else { return Err(INVALID_PARAMETER) };
    let magic = h.magic;
    let cb = u64::from(h.cb_key);
    let n = if private { 4 } else { 3 };
    let want = if private { DHPV } else { DHPB };
    if magic != want || !(64..=512).contains(&cb) || input.len() as u64 != HEADER as u64 + n * cb {
        return Err(INVALID_PARAMETER);
    }
    let p = parts(input).map_err(|_| INVALID_PARAMETER)?;
    let pm = modulus(p.p).ok_or(INVALID_PARAMETER)?;
    if validate {
        // SP 800-56A Rev. 3 §5.6.2.3.1's range check: 2 ≤ y ≤ p - 2.
        let y = int(p.y.unwrap_or(&[]), pm.bits_precision());
        let pm1 = pm.wrapping_sub(BoxedUint::one_with_precision(pm.bits_precision()));
        if y <= BoxedUint::one() || y >= pm1 {
            return Err(INVALID_PARAMETER);
        }
    }
    if let Some(x) = p.x
        && x.iter().all(|&b| b == 0)
    {
        return Err(INVALID_PARAMETER);
    }
    // On RFC 7919's groups a validated private key needs x below q = (p -
    // 1)/2 (`STATUS_INVALID_PARAMETER`, checked first) and y = g^x
    // (`STATUS_UNSUCCESSFUL`); any width below q is taken (r4
    // `case1-dh-default bits=2048`: `x-q-minus-1-pair=0x0`, `x-q=0xc000000d`,
    // `x-changed=0xc0000001`, `x-2e2046-pair=0x0`, `*-nv=0x0`; D628 item 3).
    if validate
        && let Some(x) = p.x
        && named_bits(p.p, p.g).is_some()
    {
        let q = pm.as_ref().shr(1);
        if int(x, pm.bits_precision()) >= q {
            return Err(INVALID_PARAMETER);
        }
        if be(&pow_mod(p.g, x, &pm), p.cb) != p.y.unwrap_or(&[]) {
            return Err(UNSUCCESSFUL);
        }
    }
    let stage = if private { Stage::Private } else { Stage::Public };
    Ok((8 * cb as u32, stage, input.to_vec()))
}

/// `BCryptExportKey` of stored `material`: `DHPB` or `DHPV` (a private blob
/// of a public key `STATUS_INVALID_PARAMETER`, D624 item 4).
pub fn export(m: &[u8], private: bool) -> Result<Vec<u8>, u32> {
    let p = parts(m)?;
    let y = p.y.ok_or(INVALID_HANDLE)?;
    if private && p.x.is_none() {
        return Err(INVALID_PARAMETER);
    }
    let mut out = Vec::with_capacity(HEADER + 4 * p.cb);
    super::push_header(&mut out, DhKeyBlob { magic: if private { DHPV } else { DHPB }, cb_key: p.cb as u32 });
    out.extend_from_slice(p.p);
    out.extend_from_slice(p.g);
    out.extend_from_slice(y);
    if private {
        out.extend_from_slice(p.x.unwrap_or(&[]));
    }
    Ok(out)
}

/// The `DHParameters` (and `SecretAgreementParam`) answer of stored
/// material: `BCRYPT_DH_PARAMETER_HEADER` (cbLength, `DHPM`, cbKeyLength)
/// then p and g (r1 `props-dh DHParameters=len:268:0c0100004448504d80000000`
/// followed by the fixture's p and g).
pub fn parameters(m: &[u8]) -> Result<Vec<u8>, u32> {
    let p = parts(m)?;
    Ok(param_blob(p.p, p.g))
}

fn param_blob(p: &[u8], g: &[u8]) -> Vec<u8> {
    let cb = p.len();
    let mut out = Vec::with_capacity(PARAM_HEADER + 2 * cb);
    let h = DhParameterHeader { cb_length: (PARAM_HEADER + 2 * cb) as u32, magic: DHPM, cb_key_length: cb as u32 };
    super::push_header(&mut out, h);
    out.extend_from_slice(p);
    out.extend_from_slice(g);
    out
}

/// `BCryptSetProperty(DHParameters)` on a pending key of `bits` (r1
/// `gen-dh-params`): an input shorter than the header and the key's p and g
/// (cbKeyLength's when the key has no length yet) is
/// `STATUS_BUFFER_TOO_SMALL` (`set-1024-on-2048-key`, `cb-short`); a magic
/// other than `DHPM` (`bad-magic`) and a cbKeyLength other than the key's
/// (`keylength-mismatch`) or no length generation takes are
/// `STATUS_INVALID_PARAMETER`; cbLength is not checked (`cblength-short=0x0`)
/// and a longer input is fine (`cb-long=0x0`); an even p is
/// `STATUS_INVALID_PARAMETER` (not observed, as at import). The key's
/// length and the parameter blob it keeps.
pub fn set_parameters(bits: u32, input: &[u8]) -> Result<(u32, Vec<u8>), u32> {
    let key_cb = (bits / 8) as usize;
    if input.len() < PARAM_HEADER + 2 * key_cb {
        return Err(BUFFER_TOO_SMALL);
    }
    let Some(h) = DhParameterHeader::read_from(input) else { return Err(BUFFER_TOO_SMALL) };
    if h.magic != DHPM {
        return Err(INVALID_PARAMETER);
    }
    let cb = h.cb_key_length as usize;
    if (bits != 0 && cb != key_cb) || !length_ok(8 * cb as u32) || cb == 0 {
        return Err(INVALID_PARAMETER);
    }
    if input.len() < PARAM_HEADER + 2 * cb {
        return Err(BUFFER_TOO_SMALL);
    }
    let p = &input[PARAM_HEADER..PARAM_HEADER + cb];
    let g = &input[PARAM_HEADER + cb..PARAM_HEADER + 2 * cb];
    modulus(p).ok_or(INVALID_PARAMETER)?;
    Ok((8 * cb as u32, param_blob(p, g)))
}

/// The default group of a `bits`-bit key finalized without `DHParameters`
/// (D624 item 2): RFC 7919's ffdhe2048, ffdhe3072 and ffdhe4096 (g = 2) at
/// those lengths, fresh FIPS 186 parameters at any other ([`f::generate`]).
pub fn default_group(bits: u32, rng: &mut Rng) -> Result<(Vec<u8>, Vec<u8>), u32> {
    let p: &[u8] = match bits {
        2048 => &ffdhe::FFDHE2048,
        3072 => &ffdhe::FFDHE3072,
        4096 => &ffdhe::FFDHE4096,
        _ => {
            let d = f::generate(bits, rng)?;
            return Ok((d.p, d.g));
        }
    };
    let mut g = alloc::vec![0u8; p.len()];
    g[p.len() - 1] = 2;
    Ok((p.to_vec(), g))
}

/// The private-key width of RFC 7919's groups (D628 item 3, r4
/// `case1-dh-default`): Windows' x on ffdhe2048 and ffdhe3072 is at most 256
/// bits (`xbits-*` 254 to 256 over 8 and 4 keys), always below q; on
/// ffdhe4096 r4's 2 keys have 382 and 383 bits, and 384 is taken (twice the
/// strength 152 rounded up to 192, as 2048's 112 and 3072's 128 round up to
/// 128; the probe's `case1` now draws 16 keys there for a later run). `None`
/// for any other group (g must be 2).
pub fn named_bits(p: &[u8], g: &[u8]) -> Option<u32> {
    let g2 = g.last() == Some(&2) && g[..g.len() - 1].iter().all(|&b| b == 0);
    if !g2 {
        return None;
    }
    if p == &ffdhe::FFDHE2048[..] || p == &ffdhe::FFDHE3072[..] {
        Some(256)
    } else if p == &ffdhe::FFDHE4096[..] {
        Some(384)
    } else {
        None
    }
}

/// Finalize a pending `bits`-bit key whose material is `params` (a
/// parameter blob) or nothing (the default group; a key without a length or
/// parameters is `STATUS_INVALID_PARAMETER`, not observed): on RFC 7919's
/// groups x random below 2^[`named_bits`] (r4), on any other x random in
/// [2, p - 2] at the modulus' width (r1's fixtures: x of 1024 and 1021
/// bits); y = g^x mod p. The `DHPV` material.
pub fn generate(bits: u32, params: Option<&[u8]>, rng: &mut Rng) -> Result<Vec<u8>, u32> {
    let (p, g) = match params {
        Some(m) => {
            let pp = parts(m)?;
            (pp.p.to_vec(), pp.g.to_vec())
        }
        None if bits == 0 => return Err(INVALID_PARAMETER),
        None => default_group(bits, rng)?,
    };
    let cb = p.len();
    let pm = modulus(&p).ok_or(INVALID_PARAMETER)?;
    let x = match named_bits(&p, &g) {
        // SP 800-56A Rev. 3 §5.6.1.1.4 with M = 2^N (below q): [1, 2^N - 1].
        Some(n) => {
            let mut top = alloc::vec![0u8; cb];
            top[cb - 1 - n as usize / 8] = 1 << (n % 8);
            f::random_in(rng, 1, &int(&top, pm.bits_precision()))
        }
        None => {
            let pm1 = pm.wrapping_sub(BoxedUint::one_with_precision(pm.bits_precision()));
            f::random_in(rng, 2, &pm1)
        }
    }
    .map_err(|e| rng.failure.unwrap_or(e))?;
    let xb = be(&x, cb);
    let y = be(&pow_mod(&g, &xb, &pm), cb);
    let mut m = Vec::with_capacity(HEADER + 4 * cb);
    super::push_header(&mut m, DhKeyBlob { magic: DHPV, cb_key: cb as u32 });
    m.extend_from_slice(&p);
    m.extend_from_slice(&g);
    m.extend_from_slice(&y);
    m.extend_from_slice(&xb);
    Ok(m)
}

/// Do two keys share a group (r1 `agree-mismatch dh-groups=0xc000000d`: a
/// 1024-bit and a 2048-bit group; p and g compared)?
pub fn same_group(a: &[u8], b: &[u8]) -> bool {
    match (parts(a), parts(b)) {
        (Ok(a), Ok(b)) => a.p == b.p && a.g == b.g,
        _ => false,
    }
}

/// The agreed value Z = y_peer^x mod p, big-endian at the modulus' width
/// (SP 800-56A Rev. 3 §5.7.1.1; r1 `agree-dh raw=` is Z reversed, the
/// `TRUNCATE` form, D624 item 8).
pub fn agree(private: &[u8], peer: &[u8]) -> Result<Vec<u8>, u32> {
    let a = parts(private)?;
    let b = parts(peer)?;
    let x = a.x.ok_or(INVALID_PARAMETER)?;
    let y = b.y.ok_or(INVALID_PARAMETER)?;
    let pm = modulus(a.p).ok_or(INVALID_PARAMETER)?;
    Ok(be(&pow_mod(y, x, &pm), a.cb))
}

/// Is stored material a private key?
pub fn is_private(m: &[u8]) -> bool {
    parts(m).is_ok_and(|p| p.x.is_some())
}
