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
use core::mem::offset_of;
use crypto_bigint::BoxedUint;
use dsa::{Components, SigningKey, VerifyingKey};
use nt_types::abi::Plain;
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

nt_types::abi_struct! {
    #[layout(size = 52, no_padding, plain)]
    /// `BCRYPT_DSA_KEY_BLOB` (mingw-w64's `bcrypt.h`): a V1 key blob's
    /// header, p, g, y (and x) after it. The blob headers here are parsed
    /// and built as bytes (D688 rule 12).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DsaKeyBlob {
        pub magic: u32 = 0,
        pub cb_key: u32 = 4,
        /// Big-endian.
        pub count: [u8; 4] = 8,
        pub seed: [u8; 20] = 12,
        pub q: [u8; 20] = 32,
    }
}

nt_types::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// `BCRYPT_DSA_KEY_BLOB_V2` (mingw-w64's `bcrypt.h`): a V2 key blob's
    /// header, the seed, q, p, g, y (and x) after it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DsaKeyBlobV2 {
        pub magic: u32 = 0,
        pub cb_key: u32 = 4,
        pub hash_algorithm: u32 = 8,
        pub standard_version: u32 = 12,
        pub cb_seed_length: u32 = 16,
        pub cb_group_size: u32 = 20,
        /// Big-endian.
        pub count: [u8; 4] = 24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `BCRYPT_DSA_PARAMETER_HEADER` (mingw-w64's `bcrypt.h`): a V1
    /// parameter blob's header, p and g after it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DsaParameterHeader {
        pub cb_length: u32 = 0,
        pub magic: u32 = 4,
        pub cb_key_length: u32 = 8,
        /// Big-endian.
        pub count: [u8; 4] = 12,
        pub seed: [u8; 20] = 16,
        pub q: [u8; 20] = 36,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `BCRYPT_DSA_PARAMETER_HEADER_V2` (mingw-w64's `bcrypt.h`): a V2
    /// parameter blob's header, the seed, q, p and g after it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DsaParameterHeaderV2 {
        pub cb_length: u32 = 0,
        pub magic: u32 = 4,
        pub cb_key_length: u32 = 8,
        pub hash_algorithm: u32 = 12,
        pub standard_version: u32 = 16,
        pub cb_seed_length: u32 = 20,
        pub cb_group_size: u32 = 24,
        /// Big-endian.
        pub count: [u8; 4] = 28,
    }
}

/// The 20 bytes of a V1 blob's seed or q (every V1 [`Parts`] has 20,
/// [`fields`]).
fn v1_array(s: &[u8]) -> [u8; 20] {
    let mut a = [0u8; 20];
    let n = s.len().min(20);
    a[..n].copy_from_slice(&s[..n]);
    a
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

/// A blob's header words: what it holds, its version, cbKey (or
/// cbKeyLength), the V2 words, the seed's and q's lengths, and where Count
/// starts.
struct Head {
    kind: Kind,
    v2: bool,
    cb: u32,
    hash: u32,
    version: u32,
    seed_len: usize,
    group: usize,
    count: usize,
}

/// The header of `b`, a key blob or parameter blob, by its magic (a key
/// blob's first word, a parameter blob's second, after cbLength); `None`
/// for another magic or a blob shorter than its header.
fn head(b: &[u8]) -> Option<Head> {
    if b.len() < 8 {
        return None;
    }
    let kind = |magic| if magic == DSPV || magic == DPV2 { Kind::Private } else { Kind::Public };
    Some(match u32::read_from(b)? {
        DSPB | DSPV => {
            let h = DsaKeyBlob::read_from(b)?;
            let (seed_len, group, count) = (h.seed.len(), h.q.len(), offset_of!(DsaKeyBlob, count));
            Head { kind: kind(h.magic), v2: false, cb: h.cb_key, hash: 0, version: 0, seed_len, group, count }
        }
        DPB2 | DPV2 => {
            let h = DsaKeyBlobV2::read_from(b)?;
            Head {
                kind: kind(h.magic),
                v2: true,
                cb: h.cb_key,
                hash: h.hash_algorithm,
                version: h.standard_version,
                seed_len: h.cb_seed_length as usize,
                group: h.cb_group_size as usize,
                count: offset_of!(DsaKeyBlobV2, count),
            }
        }
        _ => match u32::read_from(&b[offset_of!(DsaParameterHeader, magic)..])? {
            DSPM => {
                let h = DsaParameterHeader::read_from(b)?;
                let (seed_len, group, count) = (h.seed.len(), h.q.len(), offset_of!(DsaParameterHeader, count));
                Head { kind: Kind::Params, v2: false, cb: h.cb_key_length, hash: 0, version: 0, seed_len, group, count }
            }
            DPM2 => {
                let h = DsaParameterHeaderV2::read_from(b)?;
                Head {
                    kind: Kind::Params,
                    v2: true,
                    cb: h.cb_key_length,
                    hash: h.hash_algorithm,
                    version: h.standard_version,
                    seed_len: h.cb_seed_length as usize,
                    group: h.cb_group_size as usize,
                    count: offset_of!(DsaParameterHeaderV2, count),
                }
            }
            _ => return None,
        },
    })
}

/// The fields of `b`, a key blob or parameter blob, with every length
/// checked against `b`'s (`None` for a short or inconsistent blob).
fn fields(b: &[u8]) -> Option<(Kind, Parts<'_>)> {
    let Head { kind, v2, cb, hash, version, seed_len, group, count } = head(b)?;
    let cb = cb as usize;
    let mut o = count;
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
    let (cb_key, count) = (p.cb as u32, p.counter.to_be_bytes());
    if p.v2 {
        let h = DsaKeyBlobV2 {
            magic,
            cb_key,
            hash_algorithm: p.hash,
            standard_version: p.version,
            cb_seed_length: p.seed.len() as u32,
            cb_group_size: p.group() as u32,
            count,
        };
        super::push_header(&mut out, h);
        out.extend_from_slice(p.seed);
        out.extend_from_slice(p.q);
    } else {
        super::push_header(&mut out, DsaKeyBlob { magic, cb_key, count, seed: v1_array(p.seed), q: v1_array(p.q) });
    }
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
    // cbLength, dwMagic and cbKeyLength: the words both headers start with.
    let word = |at: usize| input.get(at..).and_then(u32::read_from);
    let (Some(magic), Some(cb)) =
        (word(offset_of!(DsaParameterHeader, magic)), word(offset_of!(DsaParameterHeader, cb_key_length)))
    else {
        return Err(BUFFER_TOO_SMALL);
    };
    let v2 = match magic {
        DSPM => false,
        DPM2 => true,
        _ => return Err(INVALID_PARAMETER),
    };
    let cb = cb as usize;
    if bits != 0 && cb != key_cb {
        return Err(INVALID_PARAMETER);
    }
    let fixed = if v2 { DsaParameterHeaderV2::SIZE } else { DsaParameterHeader::SIZE };
    if input.len() < fixed + 2 * cb {
        return Err(BUFFER_TOO_SMALL);
    }
    // The blob without trailing bytes, cbLength made exact.
    let total = match DsaParameterHeaderV2::read_from(input) {
        Some(h) if v2 => fixed
            .saturating_add(h.cb_seed_length as usize)
            .saturating_add(h.cb_group_size as usize)
            .saturating_add(2 * cb),
        _ => fixed + 2 * cb,
    };
    if input.len() < total {
        return Err(BUFFER_TOO_SMALL);
    }
    let mut m = input[..total].to_vec();
    (total as u32).write_to(&mut m[offset_of!(DsaParameterHeader, cb_length)..]);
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
            let (cb_key_length, count) = (d.p.len() as u32, d.counter.to_be_bytes());
            // cbLength is the whole blob's, written once its length is known.
            if v2 {
                let h = DsaParameterHeaderV2 {
                    cb_length: 0,
                    magic: DPM2,
                    cb_key_length,
                    hash_algorithm: HASH_SHA256,
                    standard_version: FIPS186_3,
                    cb_seed_length: d.seed.len() as u32,
                    cb_group_size: d.q.len() as u32,
                    count,
                };
                super::push_header(&mut b, h);
                b.extend_from_slice(&d.seed);
                b.extend_from_slice(&d.q);
            } else {
                // FIPS 186-2's seed and q are 20 bytes; anything else fails
                // to parse below, as it did when written as bytes.
                let (Ok(seed), Ok(q)) = (d.seed.as_slice().try_into(), d.q.as_slice().try_into()) else {
                    return Err(INVALID_HANDLE);
                };
                let h = DsaParameterHeader { cb_length: 0, magic: DSPM, cb_key_length, count, seed, q };
                super::push_header(&mut b, h);
            }
            b.extend_from_slice(&d.p);
            b.extend_from_slice(&d.g);
            let n = b.len() as u32;
            n.write_to(&mut b[offset_of!(DsaParameterHeader, cb_length)..]);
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
