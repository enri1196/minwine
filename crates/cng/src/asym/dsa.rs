//! DSA keys (D618 item 1, D619 item 2, D624 items 4 and 9):
//! `BCRYPT_DSA_KEY_BLOB` and `BCRYPT_DSA_KEY_BLOB_V2` translation with
//! checked lengths, FIPS 186 parameter validation at import, generation, and
//! signatures over the `dsa` crate (D617 item 1;
//! `Components::from_components_unchecked` takes Windows' 512 to 1024-bit
//! FIPS 186-2 sizes the checked constructor refuses).
//!
//! A key's material is its blob as Windows exports it, integers big-endian:
//! - up to 1024 bits `DSPB`/`DSPV` (cbKey, Count[4] big-endian, Seed[20],
//!   q[20], p, g, y [, x[20]]) (r1 `fixture-dsa1024`, `gen-dsa576`);
//! - above `DPB2`/`DPV2` (cbKey, hashAlgorithm, standardVersion,
//!   cbSeedLength, cbGroupSize, Count[4]; Seed, q, p, g, y [, x]) with
//!   SHA-256, FIPS 186-3, a 32-byte seed and a 32-byte q (r1
//!   `fixture-dsa2048`, `slowgen-dsa3072`, `dsablob-malformed-v2 hash=1
//!   version=1 cbseed=32 cbgroup=32`).
//!
//! A pending key with `DSAParameters` holds the parameter blob (`DSPM` or
//! `DPM2`) until it is finalized.

extern crate alloc;

use super::fips186::{self as f, be, bit_len, int, modulus, pow_mod, prec};
use super::{INVALID_SIGNATURE, Rng, Stage};
use crate::status::*;
use alloc::vec::Vec;
use crypto_bigint::BoxedUint;
use dsa::{Components, SigningKey, VerifyingKey};
use signature::hazmat::{PrehashVerifier, RandomizedPrehashSigner};

pub const DSPB: u32 = 0x4250_5344;
pub const DSPV: u32 = 0x5650_5344;
pub const DPB2: u32 = 0x3242_5044;
pub const DPV2: u32 = 0x3256_5044;
/// `BCRYPT_DSA_PARAMETERS_MAGIC`.
pub const DSPM: u32 = 0x4D50_5344;
/// `BCRYPT_DSA_PARAMETERS_MAGIC_V2`.
pub const DPM2: u32 = 0x324D_5044;
/// `DSA_HASH_ALGORITHM_SHA256`.
pub const HASH_SHA256: u32 = 1;
/// `DSA_FIPS186_3`.
pub const FIPS186_3: u32 = 1;
/// `Count` of a key whose parameters carry no seed (r1
/// `dsablob-malformed-v1 count-seed-ff=0x0`: Count and Seed all 0xFF import
/// without the seed check).
pub const NO_SEED: u32 = 0xFFFF_FFFF;

/// The lengths generation takes (r1 `gen-lengths-DSA`: 0, or 512 to 3072
/// bits in steps of 64).
pub fn length_ok(bits: u32) -> bool {
    bits == 0 || ((512..=3072).contains(&bits) && bits.is_multiple_of(64))
}

fn word(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]])
}

/// A key's or a parameter blob's fields.
#[derive(Clone, Debug)]
pub struct Parts<'a> {
    /// A V2 blob.
    pub v2: bool,
    pub cb: usize,
    pub hash: u32,
    pub version: u32,
    pub counter: u32,
    pub seed: &'a [u8],
    pub q: &'a [u8],
    pub p: &'a [u8],
    pub g: &'a [u8],
    pub y: Option<&'a [u8]>,
    pub x: Option<&'a [u8]>,
}

impl Parts<'_> {
    /// N in bytes.
    pub fn group(&self) -> usize {
        self.q.len()
    }

    pub fn method(&self) -> f::Method {
        if self.v2 { f::Method::Fips186_3(f::Hash::Sha256) } else { f::Method::Fips186_2 }
    }
}

/// What a blob holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Public,
    Private,
    Params,
}

/// The fields of `b`, a key blob or parameter blob, with every length
/// checked against `b`'s (`None` for a short or inconsistent blob).
fn fields(b: &[u8]) -> Option<(Kind, Parts<'_>)> {
    if b.len() < 8 {
        return None;
    }
    let (kind, v2, base) = match word(b, 0) {
        DSPB => (Kind::Public, false, 0),
        DSPV => (Kind::Private, false, 0),
        DPB2 => (Kind::Public, true, 0),
        DPV2 => (Kind::Private, true, 0),
        // Parameter blobs: cbLength first, then the magic.
        _ if word(b, 1) == DSPM => (Kind::Params, false, 4),
        _ if word(b, 1) == DPM2 => (Kind::Params, true, 4),
        _ => return None,
    };
    let w = |i: usize| (base + 4 * i + 4 <= b.len()).then(|| word(&b[base..], i));
    let cb = w(1)? as usize;
    let (hash, version, seed_len, group, at) = if v2 {
        let at = base + 24;
        (w(2)?, w(3)?, w(4)? as usize, w(5)? as usize, at)
    } else {
        (0, 0, 20, 20, base + 8)
    };
    let mut o = at;
    let mut take = |n: usize| -> Option<&[u8]> {
        let s = b.get(o..o.checked_add(n)?)?;
        o += n;
        Some(s)
    };
    let counter = u32::from_be_bytes(take(4)?.try_into().ok()?);
    let seed = take(seed_len)?;
    let q = take(group)?;
    let (p, g) = (take(cb)?, take(cb)?);
    let y = if kind == Kind::Params { None } else { Some(take(cb)?) };
    let x = if kind == Kind::Private { Some(take(group)?) } else { None };
    if o != b.len() {
        return None;
    }
    Some((kind, Parts { v2, cb, hash, version, counter, seed, q, p, g, y, x }))
}

/// The parts of stored `material`.
pub fn parts(m: &[u8]) -> Result<Parts<'_>, u32> {
    fields(m).map(|(_, p)| p).ok_or(INVALID_HANDLE)
}

/// The structural checks of a blob's fields (r1 `dsablob-malformed-v2`:
/// hashAlgorithm other than SHA-256 (`hash0`, `hash2`, `hash3`), a
/// standardVersion other than FIPS 186-3 (`version0`, `version2`), a seed
/// shorter than q or a q other than 32 bytes (`cbseed20`, `cbgroup20`,
/// `cbgroup33`; 28 bytes, FIPS 186-3's other SHA-256 size, is not observed
/// and accepted), and `v1-magic`/`v2-magic`; cbKey a length Windows uses
/// (V1 at most 1024 bits); p odd (the arithmetic's need, not observed).
fn structure_ok(p: &Parts) -> bool {
    let cb_ok = if p.v2 { (64..=384).contains(&p.cb) } else { (64..=128).contains(&p.cb) };
    let v2_ok = !p.v2
        || (p.hash == HASH_SHA256
            && p.version == FIPS186_3
            && matches!(p.group(), 28 | 32)
            && p.seed.len() >= p.group());
    cb_ok && v2_ok && modulus(p.p).is_some() && bit_len(p.q) >= 2
}

/// FIPS 186 validation of the domain parameters (r1 `dsablob-malformed-v1`
/// and `-v2`): p and q from Seed and Count ([`f::validate`], skipped when
/// Count is [`NO_SEED`]) and g (FIPS 186-3 §A.2.2): a failure is
/// `STATUS_UNSUCCESSFUL` (`count-changed`, `seed-changed`, `q-changed`,
/// `g1`).
fn domain_ok(p: &Parts) -> bool {
    let seeded = p.counter == NO_SEED
        || f::validate(p.method(), p.p, p.q, p.seed, p.counter, false, &mut |n: &BoxedUint| f::bpsw(n));
    seeded && f::g_valid(p.p, p.q, p.g)
}

/// The `dsa` crate's components (p at its width's precision, q at its own,
/// g at p's, as `dsa`'s Montgomery forms require).
fn components(p: &Parts) -> Option<Components> {
    let pp = prec(p.p.len());
    Components::from_components_unchecked(int(p.p, pp), int(p.q, prec(p.q.len())), int(p.g, pp)).ok()
}

fn verifying_key(p: &Parts) -> Option<VerifyingKey> {
    VerifyingKey::from_components(components(p)?, int(p.y?, prec(p.p.len()))).ok()
}

/// `BCryptImportKeyPair` of a DSA blob (r1 `dsablob-malformed-v1`, `-v2`,
/// `-*-export reimport=0x0`): the magic matches the type
/// (`DSAPUBLICBLOB`/`PUBLICBLOB` `DSPB` or `DPB2`, `DSAPRIVATEBLOB`/
/// `PRIVATEBLOB` `DSPV` or `DPV2`) and the input is exactly the header's
/// length (`cb-minus1`), and [`structure_ok`], else
/// `STATUS_INVALID_PARAMETER`; unless `BCRYPT_NO_KEY_VALIDATION`
/// (`q-changed-no-validation=0x0`), [`domain_ok`] (`STATUS_UNSUCCESSFUL`)
/// and y's order (2 ≤ y ≤ p - 1, y^q = 1: `y-changed`
/// `STATUS_INVALID_PARAMETER`); a private x in [1, q - 1] (`x0`,
/// `x-equals-q` `STATUS_INVALID_PARAMETER`) whose g^x is y unless
/// `BCRYPT_NO_KEY_VALIDATION` (`x-changed` `STATUS_UNSUCCESSFUL`).
pub fn import(private: bool, input: &[u8], validate: bool) -> Result<(u32, Stage, Vec<u8>), u32> {
    let (kind, p) = fields(input).ok_or(INVALID_PARAMETER)?;
    let want = if private { Kind::Private } else { Kind::Public };
    if kind != want || !structure_ok(&p) {
        return Err(INVALID_PARAMETER);
    }
    if validate {
        if !domain_ok(&p) {
            return Err(UNSUCCESSFUL);
        }
        if verifying_key(&p).is_none() {
            return Err(INVALID_PARAMETER);
        }
    }
    if let Some(x) = p.x {
        let xi = int(x, prec(p.q.len()));
        if xi == BoxedUint::zero() || xi >= int(p.q, prec(p.q.len())) {
            return Err(INVALID_PARAMETER);
        }
        if validate {
            let pm = modulus(p.p).ok_or(INVALID_PARAMETER)?;
            if be(&pow_mod(p.g, x, &pm), p.cb) != p.y.unwrap_or(&[]) {
                return Err(UNSUCCESSFUL);
            }
        }
    }
    let stage = if private { Stage::Private } else { Stage::Public };
    Ok((8 * p.cb as u32, stage, input.to_vec()))
}

/// Write a key blob of `p` (with y and, for `private`, x).
fn build(p: &Parts, y: &[u8], x: Option<&[u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    let magic = match (p.v2, x.is_some()) {
        (false, false) => DSPB,
        (false, true) => DSPV,
        (true, false) => DPB2,
        (true, true) => DPV2,
    };
    out.extend_from_slice(&magic.to_le_bytes());
    out.extend_from_slice(&(p.cb as u32).to_le_bytes());
    if p.v2 {
        for v in [p.hash, p.version, p.seed.len() as u32, p.group() as u32] {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out.extend_from_slice(&p.counter.to_be_bytes());
    out.extend_from_slice(p.seed);
    out.extend_from_slice(p.q);
    out.extend_from_slice(p.p);
    out.extend_from_slice(p.g);
    out.extend_from_slice(y);
    if let Some(x) = x {
        out.extend_from_slice(x);
    }
    out
}

/// `BCryptExportKey` of stored `material` (r1 `dsablob-*-DSAPUBLICBLOB`,
/// `-DSAPRIVATEBLOB`): the blob of the key's version; a private blob of a
/// public key `STATUS_INVALID_PARAMETER` (D624 item 4).
pub fn export(m: &[u8], private: bool) -> Result<Vec<u8>, u32> {
    let p = parts(m)?;
    let y = p.y.ok_or(INVALID_HANDLE)?;
    if private && p.x.is_none() {
        return Err(INVALID_PARAMETER);
    }
    Ok(build(&p, y, if private { p.x } else { None }))
}

/// `BCryptSetProperty(DSAParameters)` on a pending key of `bits` (not
/// observed: r1's `gen-dsa-from-params` stopped at
/// `get-params=0xc00000bb`; the rules mirror `DHParameters`' and the blob
/// import's): `BCRYPT_DSA_PARAMETER_HEADER` (cbLength, `DSPM`, cbKeyLength,
/// Count[4], Seed[20], q[20]; p, g) or `_V2` (cbLength, `DPM2`,
/// cbKeyLength, hashAlgorithm, standardVersion, cbSeedLength, cbGroupSize,
/// Count[4]; Seed, q, p, g). An input too short for its header and the
/// key's p and g is `STATUS_BUFFER_TOO_SMALL`; another magic, a cbKeyLength
/// other than the key's, or [`structure_ok`]'s failures
/// `STATUS_INVALID_PARAMETER`; [`domain_ok`]'s `STATUS_UNSUCCESSFUL`. The
/// key's length and the parameter blob it keeps.
pub fn set_parameters(bits: u32, input: &[u8]) -> Result<(u32, Vec<u8>), u32> {
    let key_cb = (bits / 8) as usize;
    if input.len() < 12 {
        return Err(BUFFER_TOO_SMALL);
    }
    let v2 = match word(input, 1) {
        DSPM => false,
        DPM2 => true,
        _ => return Err(INVALID_PARAMETER),
    };
    let cb = word(input, 2) as usize;
    if bits != 0 && cb != key_cb {
        return Err(INVALID_PARAMETER);
    }
    let fixed = if v2 { 32 } else { 56 };
    if input.len() < fixed + 2 * cb {
        return Err(BUFFER_TOO_SMALL);
    }
    // The blob without trailing bytes, cbLength made exact.
    let total = if v2 {
        let (sl, gs) = (word(input, 5) as usize, word(input, 6) as usize);
        fixed.saturating_add(sl).saturating_add(gs).saturating_add(2 * cb)
    } else {
        fixed + 2 * cb
    };
    if input.len() < total {
        return Err(BUFFER_TOO_SMALL);
    }
    let mut m = input[..total].to_vec();
    m[..4].copy_from_slice(&(total as u32).to_le_bytes());
    let (_, p) = fields(&m).ok_or(INVALID_PARAMETER)?;
    if !structure_ok(&p) || !length_ok(8 * cb as u32) {
        return Err(INVALID_PARAMETER);
    }
    if !domain_ok(&p) {
        return Err(UNSUCCESSFUL);
    }
    Ok((8 * cb as u32, m))
}

/// Finalize a pending `bits`-bit key whose material is `params` (a
/// parameter blob) or nothing (fresh parameters, [`f::generate`]; a key
/// without a length or parameters is `STATUS_INVALID_PARAMETER`, not
/// observed): x and y from the `dsa` crate's key generation over `rng`.
/// The private blob.
pub fn generate(bits: u32, params: Option<&[u8]>, rng: &mut Rng) -> Result<Vec<u8>, u32> {
    let owned;
    let p = match params {
        Some(m) => parts(m)?,
        None if bits == 0 => return Err(INVALID_PARAMETER),
        None => {
            let d = f::generate(bits, rng)?;
            let v2 = bits > 1024;
            let mut b = Vec::new();
            for v in [0u32, if v2 { DPM2 } else { DSPM }, d.p.len() as u32] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            if v2 {
                for v in [HASH_SHA256, FIPS186_3, d.seed.len() as u32, d.q.len() as u32] {
                    b.extend_from_slice(&v.to_le_bytes());
                }
            }
            b.extend_from_slice(&d.counter.to_be_bytes());
            b.extend_from_slice(&d.seed);
            b.extend_from_slice(&d.q);
            b.extend_from_slice(&d.p);
            b.extend_from_slice(&d.g);
            let n = b.len() as u32;
            b[..4].copy_from_slice(&n.to_le_bytes());
            owned = b;
            parts(&owned)?
        }
    };
    // `dsa`'s key generation asserts y's order: g must have order q.
    if !f::g_valid(p.p, p.q, p.g) {
        return Err(INVALID_PARAMETER);
    }
    let c = components(&p).ok_or(INVALID_PARAMETER)?;
    let k = SigningKey::try_generate_from_rng_with_components(rng, c).map_err(|e| e.0)?;
    let y = be(k.verifying_key().y(), p.cb);
    let mut x = be(k.x(), p.group());
    let out = build(&p, &y, Some(&x));
    zeroize::Zeroize::zeroize(&mut x);
    Ok(out)
}

/// The signature length of stored material: r ‖ s at q's width (r1
/// `props-dsa1024 SignatureLength=40`, `props-dsa2048 SignatureLength=64`).
pub fn signature_len(m: &[u8]) -> usize {
    parts(m).map_or(0, |p| 2 * p.group())
}

/// Is stored material a private key?
pub fn is_private(m: &[u8]) -> bool {
    parts(m).is_ok_and(|p| p.x.is_some())
}

/// `BCryptSignHash`'s input check (r1 `dsasign-dsa1024-lengths`,
/// `-dsa2048-lengths`): exactly q's length (20 bytes for 1024, 32 for 2048),
/// else `STATUS_INVALID_PARAMETER`.
pub fn input_ok(m: &[u8], len: usize) -> bool {
    parts(m).is_ok_and(|p| len == p.group())
}

/// Sign `hash` (checked by [`input_ok`]) with private material: a random
/// nonce from `rng` (r1 `dsasign-*-sign again-same=no`; FIPS 186-4 B.2.1
/// through `dsa`'s `RandomizedPrehashSigner`), r ‖ s big-endian at q's
/// width. A key the crate refuses (imported without validation) is
/// `STATUS_INVALID_PARAMETER`.
pub fn sign(m: &[u8], hash: &[u8], rng: &mut Rng) -> Result<Vec<u8>, u32> {
    let p = parts(m)?;
    let x = p.x.ok_or(INVALID_PARAMETER)?;
    let vk = verifying_key(&p).ok_or(INVALID_PARAMETER)?;
    let k = SigningKey::from_components(vk, int(x, prec(p.q.len()))).map_err(|_| INVALID_PARAMETER)?;
    let sig = k.sign_prehash_with_rng(rng, hash).map_err(|_| rng.failure.unwrap_or(INVALID_PARAMETER))?;
    let n = p.group();
    let mut out = be(sig.r(), n);
    out.extend_from_slice(&be(sig.s(), n));
    Ok(out)
}

/// Verify r ‖ s over `hash` (r1 `dsasign-*-sign verify=0x0`,
/// `s-changed=0xc000a000`, `short=0xc000000d`): a hash of another length
/// than q's or a signature of another length than 2·|q| is
/// `STATUS_INVALID_PARAMETER`; r or s of 0 or not below q, or a mismatch,
/// `STATUS_INVALID_SIGNATURE`.
pub fn verify(m: &[u8], hash: &[u8], sig: &[u8]) -> Result<(), u32> {
    let p = parts(m)?;
    let n = p.group();
    if hash.len() != n || sig.len() != 2 * n {
        return Err(INVALID_PARAMETER);
    }
    let vk = verifying_key(&p).ok_or(INVALID_PARAMETER)?;
    let qp = prec(n);
    let s = dsa::Signature::from_components(int(&sig[..n], qp), int(&sig[n..], qp)).ok_or(INVALID_SIGNATURE)?;
    vk.verify_prehash(hash, &s).map_err(|_| INVALID_SIGNATURE)
}
