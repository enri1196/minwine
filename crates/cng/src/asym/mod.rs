//! Asymmetric keys, signatures, encryption and secret agreement (M9 Task
//! 38, D616 to D621 as native run r1 settles them, D624): the algorithm
//! families, the key object's layout, the blob names, the generation and
//! property rules, and dispatch to [`rsa`], [`ecc`] and [`secret`].
//!
//! Slice 2a covers RSA, RSA_SIGN, and ECDH/ECDSA on every curve a crate
//! implements ([`crate::curves::Id`]); DH, DSA, ML-DSA, ML-KEM and the
//! composites answer `STATUS_NOT_IMPLEMENTED` (invariant 5) until slice 2b.
//!
//! The pure rules live here; `bcrypt.dll` (`guest-dlls/bcrypt/src/asym.rs`)
//! reads the program's arguments, keeps the key material in a process-heap
//! block, and writes the answers back. Every length is checked here before
//! a crate is called, so no crate assertion is reachable from a guest call
//! (D617 item 2).

pub mod ecc;
pub mod rng;
pub mod rsa;
pub mod secret;

extern crate alloc;

use crate::curves::{self, MODELLED};
use crate::hash;
use crate::names::{self, Matched};
use crate::prop::{Answer, Prop};
use crate::state::State;
use crate::status::*;
use crate::tables::{self, ALGS};
use alloc::vec::Vec;

pub use rng::Rng;

/// `NTE_BAD_DATA`: a malformed key blob (r1 `rsablob-malformed-public cb23=0x80090005`).
pub const NTE_BAD_DATA: u32 = 0x8009_0005;
/// `NTE_NOT_SUPPORTED` (r1 `rsablob-malformed-public bitlength0=0x80090029`).
pub const NTE_NOT_SUPPORTED: u32 = 0x8009_0029;
/// `STATUS_INVALID_SIGNATURE` (r1 `rsasign-verify sig-changed=0xc000a000`).
pub const INVALID_SIGNATURE: u32 = 0xC000_A000;

/// `BCRYPT_NO_KEY_VALIDATION`.
pub const NO_KEY_VALIDATION: u32 = 0x8;

/// The padding flags of `BCryptSignHash`, `BCryptVerifySignature`,
/// `BCryptEncrypt` and `BCryptDecrypt` (SDK `bcrypt.h`).
pub mod pad {
    pub const NONE: u32 = 0x1;
    pub const PKCS1: u32 = 0x2;
    pub const OAEP: u32 = 0x4;
    pub const PSS: u32 = 0x8;
    pub const PKCS1_OPTIONAL_HASH_OID: u32 = 0x10;
}

/// An asymmetric algorithm family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Rsa,
    RsaSign,
    Ecdh,
    Ecdsa,
    Dh,
    Dsa,
    MlDsa,
    MlKem,
    CompositeMlDsa,
    CompositeMlKem,
}

impl Family {
    /// The family of matrix algorithm `alg`, if it is asymmetric.
    pub fn of_alg(alg: usize) -> Option<Family> {
        let name = ALGS.get(alg)?.name;
        Some(match name {
            "RSA" => Family::Rsa,
            "RSA_SIGN" => Family::RsaSign,
            "ECDH" | "ECDH_P256" | "ECDH_P384" | "ECDH_P521" => Family::Ecdh,
            "ECDSA" | "ECDSA_P256" | "ECDSA_P384" | "ECDSA_P521" => Family::Ecdsa,
            "DH" => Family::Dh,
            "DSA" => Family::Dsa,
            "ML-DSA" => Family::MlDsa,
            "ML-KEM" => Family::MlKem,
            "Composite-ML-DSA" => Family::CompositeMlDsa,
            "Composite-ML-KEM" => Family::CompositeMlKem,
            _ => return None,
        })
    }

    pub fn is_rsa(self) -> bool {
        matches!(self, Family::Rsa | Family::RsaSign)
    }

    pub fn is_ecc(self) -> bool {
        matches!(self, Family::Ecdh | Family::Ecdsa)
    }

    /// Implemented in this slice (D624 item 9).
    pub fn implemented(self) -> bool {
        self.is_rsa() || self.is_ecc()
    }
}

/// The curve a named ECC algorithm fixes ([`MODELLED`] index).
pub fn fixed_curve(alg: usize) -> Option<usize> {
    match tables::row(false, alg, Prop::ECCCurveName)?.value {
        tables::Value::Str(s) => curves::by_name(s),
        _ => None,
    }
}

// ------------------------------------------------------------ the key object

/// A kind-5 key object (D616 item 3, D618 item 7): the hash objects'
/// 48-byte header ([`hash::field`]: tag `KEY`, kind `ASYMMETRIC_KEY`, the
/// algorithm, the flags (`PROVIDER_ALLOCATED` always: an asymmetric key has
/// no caller buffer), the busy word, the provider, the key material's
/// process-heap block in `BLOCK`, its length in `COUNT`, the object's size
/// in `EXTRA`), then these words.
pub mod layout {
    use crate::hash::HEADER;
    /// [`super::State`] as a word.
    pub const STATE: u64 = HEADER;
    /// `KeyLength`.
    pub const BITS: u64 = HEADER + 4;
    /// The curve's [`crate::curves::MODELLED`] index plus one, 0 for none.
    pub const CURVE: u64 = HEADER + 8;
    /// [`super::key_flag`].
    pub const FLAGS: u64 = HEADER + 12;
    /// The object's size: a process-heap block, wiped whole when destroyed.
    pub const SIZE: u32 = HEADER as u32 + 16;
}

/// A key's stage (D618 item 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Between `BCryptGenerateKeyPair` and `BCryptFinalizeKeyPair`.
    Pending,
    Public,
    Private,
}

impl Stage {
    pub fn word(self) -> u32 {
        match self {
            Stage::Pending => 0,
            Stage::Public => 1,
            Stage::Private => 2,
        }
    }

    pub fn of_word(w: u32) -> Option<Stage> {
        Some(match w {
            0 => Stage::Pending,
            1 => Stage::Public,
            2 => Stage::Private,
            _ => return None,
        })
    }
}

/// The key's flag word.
pub mod key_flag {
    /// The curve came from a full blob or from parameters: the key answers
    /// no `ECCCurveName` (r1 `eccblob-cross full-curve=st:0xc000000d`).
    pub const NAMELESS: u32 = 0x1;
}

/// What a key object's words say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub alg: usize,
    pub family: Family,
    pub stage: Stage,
    pub bits: u32,
    /// [`MODELLED`] index.
    pub curve: Option<usize>,
    pub flags: u32,
}

impl Key {
    pub fn of_words(alg: u32, stage: u32, bits: u32, curve: u32, flags: u32) -> Option<Key> {
        let alg = alg as usize;
        let family = Family::of_alg(alg)?;
        let curve = match curve {
            0 => None,
            c => Some(c as usize - 1).filter(|&c| c < MODELLED.len()),
        };
        Some(Key { alg, family, stage: Stage::of_word(stage)?, bits, curve, flags })
    }

    pub fn curve_word(&self) -> u32 {
        self.curve.map_or(0, |c| c as u32 + 1)
    }

    pub fn class(&self) -> u32 {
        ALGS[self.alg].class
    }

    pub fn curve_id(&self) -> Option<curves::Id> {
        self.curve.map(|c| MODELLED[c].id)
    }
}

// ------------------------------------------------------------ generation

/// `BCryptGenerateKeyPair`'s checks once the handle is known and `phKey` is
/// not NULL (r1 `gen-args`, `gen-lengths-*`, `prec-genkeypair`): a handle
/// that is not asymmetric is `STATUS_NOT_SUPPORTED`; flags are 0 (ML-KEM
/// also takes `BCRYPT_NO_KEY_VALIDATION`); the length is one the family
/// takes. The pending key's words.
pub fn generate(s: &State, bits: u32, flags: u32) -> Result<Key, u32> {
    let family = Family::of_alg(s.alg).ok_or(NOT_SUPPORTED)?;
    let flags_ok = flags == 0 || (flags == NO_KEY_VALIDATION && family == Family::MlKem);
    if !flags_ok {
        return Err(INVALID_PARAMETER);
    }
    let fixed = fixed_curve(s.alg);
    let set = curves::decode(s.curve).map(|(c, _)| c);
    let curve = fixed.or(set);
    let ok = match family {
        Family::Rsa | Family::RsaSign => rsa::length_ok(bits),
        Family::Ecdh | Family::Ecdsa => match curve {
            Some(c) => bits == 0 || bits == MODELLED[c].bits,
            None => bits == 0,
        },
        Family::Dh => bits == 0 || ((512..=4096).contains(&bits) && bits.is_multiple_of(8)),
        Family::Dsa => bits == 0 || ((512..=3072).contains(&bits) && bits.is_multiple_of(64)),
        _ => bits == 0,
    };
    if !ok {
        return Err(INVALID_PARAMETER);
    }
    if !family.implemented() {
        return Err(NOT_IMPLEMENTED);
    }
    let bits = match curve {
        Some(c) if family.is_ecc() => ecc::key_bits(MODELLED[c].id),
        _ => bits,
    };
    Ok(Key { alg: s.alg, family, stage: Stage::Pending, bits, curve, flags: 0 })
}

/// `BCryptFinalizeKeyPair`'s checks on key `k` (r1 `gen-unfinalized-RSA`,
/// `gen-curve-on-key-*`): flags 0, a pending key (a finalized one is
/// `STATUS_INVALID_HANDLE`), a curve for ECC (`STATUS_INVALID_PARAMETER`).
pub fn finalize_check(k: &Key, flags: u32) -> Result<(), u32> {
    if flags != 0 {
        return Err(INVALID_PARAMETER);
    }
    if k.stage != Stage::Pending {
        return Err(INVALID_HANDLE);
    }
    if k.family.is_ecc() && k.curve.is_none() {
        return Err(INVALID_PARAMETER);
    }
    Ok(())
}

/// Generate the material of pending key `k`.
pub fn finalize(k: &Key, rng: &mut Rng) -> Result<Vec<u8>, u32> {
    match (k.family, k.curve_id()) {
        (Family::Rsa | Family::RsaSign, _) => rsa::generate(k.bits, rng),
        (Family::Ecdh | Family::Ecdsa, Some(id)) => ecc::generate(id, rng),
        _ => Err(NOT_IMPLEMENTED),
    }
}

// ------------------------------------------------------------ blob names

/// The asymmetric blob names (D618 item 1), compared exactly as Task 37's
/// symmetric names are (D613 item 2): another case or a trailing space is
/// unknown (r1 `rsablob-rsa1024-rsapublicblob-export`, `...RSAPUBLICBLOB `).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blob {
    RsaPublic,
    RsaPrivate,
    RsaFullPrivate,
    Public,
    Private,
    CapiPublic,
    CapiPrivate,
    EccPublic,
    EccPrivate,
    EccFullPublic,
    EccFullPrivate,
    SslEccPublic,
    DhPublic,
    DhPrivate,
    CapiDhPublic,
    CapiDhPrivate,
    DsaPublic,
    DsaPrivate,
    CapiDsaPublic,
    CapiDsaPrivate,
    V2CapiDsaPublic,
    V2CapiDsaPrivate,
    PqDsaPublic,
    PqDsaPrivate,
    PqDsaSeed,
    MlKemPublic,
    MlKemPrivate,
    MlKemSeed,
    CompMlKemPublic,
    CompMlKemPrivate,
    CompMlKemSeed,
    /// Task 37's symmetric names (`KeyDataBlob`, `OpaqueKeyBlob`,
    /// `Rfc3565KeyWrapBlob`): no asymmetric key takes them.
    Symmetric,
}

const BLOB_NAMES: [&str; 34] = [
    "RSAPUBLICBLOB",
    "RSAPRIVATEBLOB",
    "RSAFULLPRIVATEBLOB",
    "PUBLICBLOB",
    "PRIVATEBLOB",
    "CAPIPUBLICBLOB",
    "CAPIPRIVATEBLOB",
    "ECCPUBLICBLOB",
    "ECCPRIVATEBLOB",
    "ECCFULLPUBLICBLOB",
    "ECCFULLPRIVATEBLOB",
    "SSLECCPUBLICBLOB",
    "DHPUBLICBLOB",
    "DHPRIVATEBLOB",
    "CAPIDHPUBLICBLOB",
    "CAPIDHPRIVATEBLOB",
    "DSAPUBLICBLOB",
    "DSAPRIVATEBLOB",
    "CAPIDSAPUBLICBLOB",
    "CAPIDSAPRIVATEBLOB",
    "V2CAPIDSAPUBLICBLOB",
    "V2CAPIDSAPRIVATEBLOB",
    "PQDSAPUBLICBLOB",
    "PQDSAPRIVATEBLOB",
    "PQDSAPRIVATESEEDBLOB",
    "MLKEMPUBLICBLOB",
    "MLKEMPRIVATEBLOB",
    "MLKEMPRIVATESEEDBLOB",
    "COMPMLKEMPUBLICBLOB",
    "COMPMLKEMPRIVATELAMPSBLOB",
    "COMPMLKEMPRIVATEIRTFSEEDBLOB",
    "KeyDataBlob",
    "OpaqueKeyBlob",
    "Rfc3565KeyWrapBlob",
];

const BLOBS: [Blob; 34] = [
    Blob::RsaPublic,
    Blob::RsaPrivate,
    Blob::RsaFullPrivate,
    Blob::Public,
    Blob::Private,
    Blob::CapiPublic,
    Blob::CapiPrivate,
    Blob::EccPublic,
    Blob::EccPrivate,
    Blob::EccFullPublic,
    Blob::EccFullPrivate,
    Blob::SslEccPublic,
    Blob::DhPublic,
    Blob::DhPrivate,
    Blob::CapiDhPublic,
    Blob::CapiDhPrivate,
    Blob::DsaPublic,
    Blob::DsaPrivate,
    Blob::CapiDsaPublic,
    Blob::CapiDsaPrivate,
    Blob::V2CapiDsaPublic,
    Blob::V2CapiDsaPrivate,
    Blob::PqDsaPublic,
    Blob::PqDsaPrivate,
    Blob::PqDsaSeed,
    Blob::MlKemPublic,
    Blob::MlKemPrivate,
    Blob::MlKemSeed,
    Blob::CompMlKemPublic,
    Blob::CompMlKemPrivate,
    Blob::CompMlKemSeed,
    Blob::Symmetric,
    Blob::Symmetric,
    Blob::Symmetric,
];

/// The blob type a program names: unknown names are
/// `STATUS_NOT_SUPPORTED` (r1 `rsablob-rsa1024-PKCS8_PRIVATEKEY-export`).
pub fn blob(read: impl FnMut(usize) -> u16) -> Result<Blob, u32> {
    match names::compare(&BLOB_NAMES, read) {
        Matched::Exact(i) => Ok(BLOBS[i]),
        _ => Err(NOT_SUPPORTED),
    }
}

/// Is `b` one the legacy CryptoAPI layouts (slice 2b, D624 item 9)?
fn capi(b: Blob) -> bool {
    matches!(
        b,
        Blob::CapiPublic
            | Blob::CapiPrivate
            | Blob::CapiDhPublic
            | Blob::CapiDhPrivate
            | Blob::CapiDsaPublic
            | Blob::CapiDsaPrivate
            | Blob::V2CapiDsaPublic
            | Blob::V2CapiDsaPrivate
    )
}

// ------------------------------------------------------------ export and import

/// `BCryptExportKey`'s blob of key `k` with `material` (r1 `rsablob-*`,
/// `eccblob-*`): a pending key is `STATUS_INVALID_HANDLE`; a name the
/// family does not export `STATUS_NOT_SUPPORTED`; a private blob of a
/// public key `STATUS_INVALID_PARAMETER` (D624 item 4).
pub fn export(k: &Key, material: &[u8], b: Blob) -> Result<Vec<u8>, u32> {
    if k.stage == Stage::Pending {
        return Err(INVALID_HANDLE);
    }
    match k.family {
        Family::Rsa | Family::RsaSign => match b {
            Blob::RsaPublic | Blob::Public => rsa::export(material, rsa::Form::Public),
            Blob::RsaPrivate | Blob::Private => rsa::export(material, rsa::Form::Private),
            Blob::RsaFullPrivate => rsa::export(material, rsa::Form::Full),
            Blob::CapiPublic | Blob::CapiPrivate => Err(NOT_IMPLEMENTED),
            _ => Err(NOT_SUPPORTED),
        },
        Family::Ecdh | Family::Ecdsa => {
            let Some(c) = k.curve else { return Err(INVALID_HANDLE) };
            let form = match b {
                Blob::EccPublic | Blob::Public => ecc::Form::Public,
                Blob::EccPrivate | Blob::Private => ecc::Form::Private,
                Blob::EccFullPublic => ecc::Form::FullPublic,
                Blob::EccFullPrivate => ecc::Form::FullPrivate,
                _ => return Err(NOT_SUPPORTED),
            };
            ecc::export(k.family, c, material, form)
        }
        _ => Err(NOT_IMPLEMENTED),
    }
}

/// `BCryptImportKeyPair`'s blob `input` into algorithm handle `s` with
/// `flags` already checked (r1 `rsablob-import-args`, `-malformed-*`,
/// `eccblob-cross`, `-malformed-*`): the key's words and its material.
pub fn import(s: &State, b: Blob, input: &[u8], flags: u32) -> Result<(Key, Vec<u8>), u32> {
    let family = Family::of_alg(s.alg).ok_or(NOT_SUPPORTED)?;
    let validate = flags & NO_KEY_VALIDATION == 0;
    match family {
        Family::Rsa | Family::RsaSign => {
            let form = match b {
                Blob::RsaPublic => rsa::Form::Public,
                Blob::RsaPrivate => rsa::Form::Private,
                Blob::RsaFullPrivate => rsa::Form::Full,
                Blob::Public => rsa::Form::Public,
                Blob::Private => rsa::Form::AnyPrivate,
                b if capi(b) => return Err(NOT_IMPLEMENTED),
                _ => return Err(NOT_SUPPORTED),
            };
            let (bits, stage, material) = rsa::import(form, input, validate)?;
            Ok((Key { alg: s.alg, family, stage, bits, curve: None, flags: 0 }, material))
        }
        Family::Ecdh | Family::Ecdsa => {
            let fixed = fixed_curve(s.alg);
            let set = curves::decode(s.curve).map(|(c, _)| c);
            let (curve, stage, material, flags) =
                ecc::import(family, fixed.or(set), fixed.is_some(), b, input, validate)?;
            let bits = ecc::key_bits(MODELLED[curve].id);
            Ok((Key { alg: s.alg, family, stage, bits, curve: Some(curve), flags }, material))
        }
        _ => {
            if b == Blob::Symmetric {
                return Err(NOT_SUPPORTED);
            }
            Err(NOT_IMPLEMENTED)
        }
    }
}

// ------------------------------------------------------------ properties

/// A key's `BCryptGetProperty` answer (r1 `props-*`): what each family
/// reports; everything else `STATUS_NOT_SUPPORTED`. `provider` is the
/// handle the key was made from.
pub fn property(k: &Key, prop: Prop, provider: u64) -> Result<Answer, u32> {
    let name = ALGS[k.alg].name;
    match prop {
        Prop::AlgorithmName => return Ok(Answer::Spelled(name, 0)),
        Prop::ProviderHandle => return Ok(Answer::Handle(provider)),
        // A generic ECC key without a curve has no length yet (r1
        // `gen-curve-on-key-ecdh-unknown keylength-before=st:0xc000000d`).
        Prop::KeyLength | Prop::KeyStrength if k.family.is_ecc() && k.curve.is_none() => {
            return Err(INVALID_PARAMETER);
        }
        Prop::KeyLength | Prop::KeyStrength if k.family.implemented() => return Ok(Answer::Dword(k.bits)),
        Prop::PrimitiveType => return Ok(Answer::Dword(k.class())),
        _ => {}
    }
    match k.family {
        Family::Rsa | Family::RsaSign => {
            let bytes = k.bits.div_ceil(8);
            match prop {
                Prop::BlockLength | Prop::SignatureLength => Ok(Answer::Dword(bytes)),
                Prop::PublicKeyLength => Ok(Answer::Dword(k.bits)),
                Prop::IsIfxTpmWeakKey => Ok(Answer::Dword(0)),
                _ => Err(NOT_SUPPORTED),
            }
        }
        Family::Ecdh | Family::Ecdsa => {
            let curve = k.curve.map(|c| MODELLED[c]);
            match prop {
                Prop::SignatureLength if k.family == Family::Ecdh => Err(INVALID_HANDLE),
                Prop::SignatureLength => match curve {
                    Some(c) => Ok(Answer::Dword(2 * ecc::order_len(c.id) as u32)),
                    None => Err(INVALID_PARAMETER),
                },
                Prop::ECCCurveName => match curve {
                    Some(c) if k.flags & key_flag::NAMELESS == 0 => Ok(Answer::Spelled(c.name, 0)),
                    _ => Err(INVALID_PARAMETER),
                },
                Prop::ECCParameters => curve.and_then(|c| c.params).map(Answer::Bytes).ok_or(INVALID_PARAMETER),
                Prop::PublicKeyLength => match curve {
                    Some(c) => Ok(Answer::Dword(ecc::field_bits(c.id))),
                    None => Err(INVALID_PARAMETER),
                },
                _ => Err(NOT_SUPPORTED),
            }
        }
        _ => Err(NOT_IMPLEMENTED),
    }
}

/// What a key `BCryptSetProperty` changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetKey {
    /// Nothing (RSA `KeyLength` on a finalized key, r1 `props-rsa1024-set`).
    Nothing,
    Bits(u32),
    /// A curve ([`MODELLED`] index).
    Curve(usize),
}

/// A key's `BCryptSetProperty` (r1 `gen-unfinalized-RSA`,
/// `gen-curve-on-key-*`, `gen-named-curve-on-key`, `props-*-set`), once the
/// arguments and the name are known: RSA's `KeyLength` (4 bytes, a length
/// generation takes; a finalized key accepts and keeps its own); a generic
/// ECC key's `ECCCurveName` before finalizing; everything else
/// `STATUS_NOT_SUPPORTED`.
pub fn set_property(
    k: &Key,
    prop: Prop,
    cb: u32,
    dword: impl FnOnce() -> u32,
    mut read: impl FnMut(usize) -> u16,
) -> Result<SetKey, u32> {
    match (k.family, prop) {
        (Family::Rsa | Family::RsaSign, Prop::KeyLength) => {
            if cb != 4 {
                return Err(INVALID_PARAMETER);
            }
            let v = dword();
            if k.stage != Stage::Pending {
                return Ok(SetKey::Nothing);
            }
            if !rsa::length_ok(v) {
                return Err(INVALID_PARAMETER);
            }
            Ok(SetKey::Bits(v))
        }
        (Family::Ecdh | Family::Ecdsa, Prop::ECCCurveName) => {
            if k.stage != Stage::Pending || fixed_curve(k.alg).is_some() {
                return Err(NOT_SUPPORTED);
            }
            let list = match tables::row(false, k.alg, Prop::ECCCurveNameList).map(|r| r.value) {
                Some(tables::Value::Curves(c)) => c,
                _ => return Err(NOT_SUPPORTED),
            };
            let units = (cb / 2) as usize;
            let i = match names::compare(list, |i| if i < units { read(i) } else { 0xFFFF }) {
                Matched::Exact(i) | Matched::OtherCase(i, _) => i,
                _ => return Err(INVALID_PARAMETER),
            };
            let c = curves::by_name(list[i]).ok_or(NOT_IMPLEMENTED)?;
            if MODELLED[c].agreement_only && k.family == Family::Ecdsa {
                return Err(NOT_SUPPORTED);
            }
            Ok(SetKey::Curve(c))
        }
        _ if !k.family.implemented() => Err(NOT_IMPLEMENTED),
        _ => Err(NOT_SUPPORTED),
    }
}

/// The key's words after `change`.
pub fn with(mut k: Key, change: SetKey) -> Key {
    match change {
        SetKey::Nothing => {}
        SetKey::Bits(b) => k.bits = b,
        SetKey::Curve(c) => {
            k.curve = Some(c);
            k.bits = ecc::key_bits(MODELLED[c].id);
        }
    }
    k
}

// ------------------------------------------------------------ hash identifiers

/// A hash an RSA padding structure names (`pszAlgId`), with its length and
/// its DigestInfo OID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hash {
    Plain(hash::HashAlg),
    Shake128,
    Shake256,
}

impl Hash {
    pub fn digest_len(self) -> usize {
        match self {
            Hash::Plain(h) => h.digest_len(),
            Hash::Shake128 => hash::Xof::Shake128.default_len(),
            Hash::Shake256 => hash::Xof::Shake256.default_len(),
        }
    }
}

/// The hash `pszAlgId` names, read from `max` units at most: exact names
/// only (r1 `rsasign-pkcs1-sha256 st=0xc00000bb`, `-XYZ`, `-AES`, `-HMAC`).
pub fn hash_name(read: impl FnMut(usize) -> u16) -> Result<Hash, u32> {
    use crate::kdf::{Lookup, Named, lookup};
    match lookup(usize::MAX, read) {
        Lookup::Known(Named::Hash(h)) => Ok(Hash::Plain(h)),
        Lookup::Known(Named::Xof(hash::Xof::Shake128)) => Ok(Hash::Shake128),
        Lookup::Known(Named::Xof(hash::Xof::Shake256)) => Ok(Hash::Shake256),
        _ => Err(NOT_SUPPORTED),
    }
}
