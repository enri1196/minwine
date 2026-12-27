//! Asymmetric keys, signatures, encryption and secret agreement (M9 Task
//! 38, D616 to D621 as native run r1 settles them, D624): the algorithm
//! families, the key object's layout, the blob names, the generation and
//! property rules, and dispatch to [`rsa`], [`ecc`], [`dh`], [`dsa`],
//! [`capi`], [`pq`], [`composite`] and [`secret`].
//!
//! Slice 2a covers RSA, RSA_SIGN, and ECDH/ECDSA on every curve a crate
//! implements ([`crate::curves::Id`]); slice 2b adds DH, DSA, the CAPI
//! blobs, ML-DSA and ML-KEM (D624 item 9); slice 3 Composite-ML-DSA and
//! Composite-ML-KEM as native run r3 shows them ([`composite`]).
//!
//! The pure rules live here; `bcrypt.dll` (`guest-dlls/bcrypt/src/asym.rs`)
//! reads the program's arguments, keeps the key material in a process-heap
//! block, and writes the answers back. Every length is checked here before
//! a crate is called, so no crate assertion is reachable from a guest call
//! (D617 item 2).

pub mod capi;
pub mod composite;
pub mod dh;
pub mod dsa;
pub mod ecc;
#[rustfmt::skip]
pub mod ffdhe;
pub mod fips186;
pub mod pq;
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
use nt_types::Ptr;
use nt_types::abi::Plain;

pub use rng::Rng;

/// A blob header's bytes appended to `out`: how this module's key blobs
/// are built (D688 rule 12: header structs written through [`Plain`], and
/// read back with [`Plain::read_from`], never views of the program's
/// buffer).
pub(crate) fn push_header<T: Plain>(out: &mut Vec<u8>, header: T) {
    let at = out.len();
    out.resize(at + T::SIZE, 0);
    header.write_to(&mut out[at..]);
}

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

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 0x8)]
    /// `BCRYPT_PSS_PADDING_INFO` (mingw-w64's `bcrypt.h`): `pPaddingInfo`
    /// of a PSS signature, in the program's memory, read field by field.
    /// `alg_id` is also the only field of `BCRYPT_PKCS1_PADDING_INFO`, at
    /// the same offset.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BCryptPssPaddingInfo {
        pub alg_id: Ptr = 0 | 0x0,
        pub cb_salt: u32 = 8 | 0x4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 0xc)]
    /// `BCRYPT_OAEP_PADDING_INFO` (mingw-w64's `bcrypt.h`): `pPaddingInfo`
    /// of an OAEP encryption, in the program's memory, read field by field.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BCryptOaepPaddingInfo {
        pub alg_id: Ptr = 0 | 0x0,
        pub label: Ptr = 8 | 0x4,
        pub cb_label: u32 = 16 | 0x8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 0xc)]
    /// `BCRYPT_PQDSA_PADDING_INFO` (Microsoft Learn, "Using ML-DSA with
    /// CNG", D616; not in mingw-w64's `bcrypt.h`; the asym probe's `PQ_`
    /// asserts its 24 bytes): `pPaddingInfo` of an ML-DSA signature, in the
    /// program's memory, read field by field.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BCryptPqdsaPaddingInfo {
        pub ctx: Ptr = 0 | 0x0,
        pub cb_ctx: u32 = 8 | 0x4,
        pub prehash_alg_id: Ptr = 16 | 0x8,
    }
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

    /// Implemented so far (D624 item 9: slice 2a's RSA and ECC, slice 2b's
    /// DH, DSA, ML-DSA and ML-KEM, slice 3's composites).
    pub fn implemented(self) -> bool {
        self.is_rsa()
            || self.is_ecc()
            || self.is_pq()
            || self.is_composite()
            || matches!(self, Family::Dh | Family::Dsa)
    }

    /// Composite-ML-DSA and Composite-ML-KEM: keys of a composite parameter
    /// set ([`composite`]).
    pub fn is_composite(self) -> bool {
        matches!(self, Family::CompositeMlDsa | Family::CompositeMlKem)
    }

    /// ML-DSA and ML-KEM: keys of a parameter set ([`pq`]).
    pub fn is_pq(self) -> bool {
        matches!(self, Family::MlDsa | Family::MlKem)
    }

    /// DH and DSA: finite-field keys whose material is a blob of integers.
    pub fn is_ffc(self) -> bool {
        matches!(self, Family::Dh | Family::Dsa)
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

nt_types::abi_struct! {
    #[layout(size = 64, no_padding)]
    /// A kind-5 key object (D616 item 3, D618 item 7): always a process-heap
    /// block of this size, wiped whole when destroyed. The hash objects'
    /// 48-byte header ([`hash::ObjectHeader`]: tag `KEY`, kind
    /// `ASYMMETRIC_KEY`, the algorithm, the flags (`PROVIDER_ALLOCATED`
    /// always: an asymmetric key has no caller buffer), the busy word, the
    /// provider, the key material's process-heap block in `block`, its
    /// length in `count`, the object's size in `extra`, as a cipher key's
    /// extent is), then these words. bcrypt.dll reaches each field through
    /// its address (D688 rule 1).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AsymKey {
        pub head: hash::ObjectHeader = 0,
        /// The key's [`Stage`] as a word.
        pub state: u32 = 48,
        /// `KeyLength`.
        pub bits: u32 = 52,
        /// The curve's [`crate::curves::MODELLED`] index plus one, 0 for none.
        pub curve: u32 = 56,
        /// [`key_flag`].
        pub flags: u32 = 60,
    }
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
        Family::Dh => dh::length_ok(bits),
        Family::Dsa => dsa::length_ok(bits),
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
    // A key on a curve the handle took from `ECCParameters` answers no
    // curve name (task 38 r1 `eccblob-params key-curve=st:0xc000000d`).
    let nameless = fixed.is_none() && curves::decode(s.curve).is_some_and(|(_, m)| m & curves::NAMELESS != 0);
    let flags = if nameless && family.is_ecc() { key_flag::NAMELESS } else { 0 };
    Ok(Key { alg: s.alg, family, stage: Stage::Pending, bits, curve, flags })
}

/// The pending RSA key of the CryptoAPI's `CryptGenKey` on RSA's handle `s`:
/// its providers make keys from 384 bits (native run 51923981536,
/// `m11_waves_token_probe`, `provider-keys`), `BCryptGenerateKeyPair` from 512
/// (r1 `gen-lengths-RSA`).
pub fn generate_capi_rsa(s: &State, bits: u32) -> Result<Key, u32> {
    const LEAST: u32 = 384;
    let k = generate(s, bits.max(512), 0)?;
    if k.family != Family::Rsa || bits < LEAST || !bits.is_multiple_of(8) {
        return Err(INVALID_PARAMETER);
    }
    Ok(Key { bits, ..k })
}

/// `BCryptFinalizeKeyPair`'s checks on key `k` (r1 `gen-unfinalized-RSA`,
/// `gen-curve-on-key-*`, `gen-pset-*`): flags 0, a pending key (a finalized
/// one is `STATUS_INVALID_HANDLE`), a curve for ECC
/// (`STATUS_INVALID_PARAMETER`), a parameter set for ML-DSA and ML-KEM
/// (`STATUS_INVALID_HANDLE`, r1 `gen-pset-mldsa-none fin=0xc0000008`,
/// `gen-pset-mlkem-44 fin=0xc0000008`).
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
    if k.family.is_pq() && pq::Set::of_flags(k.flags).is_none() {
        return Err(INVALID_HANDLE);
    }
    // r1 `gen-pset-cmldsa-44 fin=0xc0000008`, `gen-pset-cmlkem-768 fin=0xc0000008`.
    if k.family.is_composite() && composite::Set::of_flags(k.flags).is_none() {
        return Err(INVALID_HANDLE);
    }
    Ok(())
}

/// Generate the material of pending key `k`.
pub fn finalize(k: &Key, rng: &mut Rng) -> Result<Vec<u8>, u32> {
    finalize_with(k, None, rng)
}

/// Generate the material of pending key `k`, whose material so far is
/// `params` (a DH or DSA key's parameter blob, set through `DHParameters` or
/// `DSAParameters`; D624 item 2's default groups otherwise).
pub fn finalize_with(k: &Key, params: Option<&[u8]>, rng: &mut Rng) -> Result<Vec<u8>, u32> {
    match (k.family, k.curve_id()) {
        (Family::Rsa | Family::RsaSign, _) => rsa::generate(k.bits, rng),
        (Family::Ecdh | Family::Ecdsa, Some(id)) => ecc::generate(id, rng),
        (Family::Dh, _) => dh::generate(k.bits, params, rng),
        (Family::Dsa, _) => dsa::generate(k.bits, params, rng),
        (Family::MlDsa | Family::MlKem, _) => match pq::Set::of_flags(k.flags) {
            Some(set) => pq::generate(set, rng),
            None => Err(INVALID_HANDLE),
        },
        (Family::CompositeMlDsa | Family::CompositeMlKem, _) => match composite::Set::of_flags(k.flags) {
            Some(set) => composite::generate(set, rng),
            None => Err(INVALID_HANDLE),
        },
        (Family::Ecdh | Family::Ecdsa, None) => Err(NOT_IMPLEMENTED),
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

/// Is `b` one the legacy CryptoAPI layouts ([`capi`])?
pub fn is_capi(b: Blob) -> bool {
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
            Blob::CapiPublic => capi::rsa_export(material, false, k.family == Family::RsaSign),
            Blob::CapiPrivate => capi::rsa_export(material, true, k.family == Family::RsaSign),
            _ => Err(NOT_SUPPORTED),
        },
        Family::Dh => match b {
            Blob::DhPublic | Blob::Public => dh::export(material, false),
            Blob::DhPrivate | Blob::Private => dh::export(material, true),
            Blob::CapiDhPublic => capi::dh_export(material, false),
            Blob::CapiDhPrivate => capi::dh_export(material, true),
            _ => Err(NOT_SUPPORTED),
        },
        Family::Dsa => match b {
            // `RSAPUBLICBLOB` answers the DSA public blob's size, and the
            // export itself is refused ([`refused_on_write`]).
            Blob::DsaPublic | Blob::Public | Blob::RsaPublic => dsa::export(material, false),
            Blob::DsaPrivate | Blob::Private => dsa::export(material, true),
            Blob::CapiDsaPublic => capi::dsa_export(material, false, capi::Dss::V3),
            Blob::CapiDsaPrivate => capi::dsa_export(material, true, capi::Dss::V3),
            Blob::V2CapiDsaPublic => capi::dsa_export(material, false, capi::Dss::V2),
            Blob::V2CapiDsaPrivate => capi::dsa_export(material, true, capi::Dss::V2),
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
        Family::MlDsa | Family::MlKem => match pq::Set::of_flags(k.flags) {
            Some(set) => pq::export(set, material, b),
            None => Err(INVALID_HANDLE),
        },
        Family::CompositeMlDsa | Family::CompositeMlKem => match composite::Set::of_flags(k.flags) {
            Some(set) => composite::export(set, material, b),
            None => Err(INVALID_HANDLE),
        },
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
                // r1 `rsablob-rsa1024-CAPIPUBLICBLOB-export reimport=0xc00000bb`.
                Blob::CapiPublic => return Err(NOT_SUPPORTED),
                Blob::CapiPrivate => {
                    let mut b = capi::rsa_import(input)?;
                    let r = rsa::import(rsa::Form::Private, &b, validate);
                    zeroize::Zeroize::zeroize(&mut b);
                    let (bits, stage, material) = r?;
                    return Ok((Key { alg: s.alg, family, stage, bits, curve: None, flags: 0 }, material));
                }
                _ => return Err(NOT_SUPPORTED),
            };
            let (bits, stage, material) = rsa::import(form, input, validate)?;
            Ok((Key { alg: s.alg, family, stage, bits, curve: None, flags: 0 }, material))
        }
        Family::Ecdh | Family::Ecdsa => {
            let fixed = fixed_curve(s.alg);
            let set = curves::decode(s.curve).map(|(c, _)| c);
            let (curve, stage, material, mut flags) =
                ecc::import(family, fixed.or(set), fixed.is_some(), b, input, validate)?;
            // A curve the handle took from `ECCParameters` has no name.
            if fixed.is_none() && curves::decode(s.curve).is_some_and(|(_, m)| m & curves::NAMELESS != 0) {
                flags |= key_flag::NAMELESS;
            }
            let bits = ecc::key_bits(MODELLED[curve].id);
            Ok((Key { alg: s.alg, family, stage, bits, curve: Some(curve), flags }, material))
        }
        Family::Dh => {
            let (bits, stage, material) = match b {
                Blob::DhPublic | Blob::Public => dh::import(false, input, validate)?,
                Blob::DhPrivate | Blob::Private => dh::import(true, input, validate)?,
                Blob::CapiDhPrivate => {
                    let mut b = capi::dh_import(input)?;
                    let r = dh::import(true, &b, validate);
                    zeroize::Zeroize::zeroize(&mut b);
                    r?
                }
                Blob::Symmetric => return Err(NOT_SUPPORTED),
                // r1 `rsablob-import-args into-dh=0xc000000d` (an
                // `RSAPUBLICBLOB`), `dhblob-dh-CAPIDHPUBLICBLOB-export
                // reimport=0xc000000d`.
                _ => return Err(INVALID_PARAMETER),
            };
            Ok((Key { alg: s.alg, family, stage, bits, curve: None, flags: 0 }, material))
        }
        Family::Dsa => {
            let (bits, stage, material) = match b {
                Blob::DsaPublic | Blob::Public => dsa::import(false, input, validate)?,
                Blob::DsaPrivate | Blob::Private => dsa::import(true, input, validate)?,
                Blob::CapiDsaPrivate | Blob::V2CapiDsaPrivate => {
                    let layout = if b == Blob::CapiDsaPrivate { capi::Dss::V3 } else { capi::Dss::V2 };
                    let mut b = capi::dsa_import(input, layout)?;
                    let r = dsa::import(true, &b, validate);
                    zeroize::Zeroize::zeroize(&mut b);
                    r?
                }
                Blob::Symmetric => return Err(NOT_SUPPORTED),
                // r1 `dsablob-dsa1024-CAPIDSAPUBLICBLOB-export
                // reimport=0xc000000d` (and `V2CAPIDSAPUBLICBLOB`'s); another
                // family's blob is not observed and answered as DH's.
                _ => return Err(INVALID_PARAMETER),
            };
            Ok((Key { alg: s.alg, family, stage, bits, curve: None, flags: 0 }, material))
        }
        Family::MlDsa | Family::MlKem => {
            let (set, stage, material) = pq::import(family, b, input)?;
            Ok((Key { alg: s.alg, family, stage, bits: set.key_bits(), curve: None, flags: set.flag() }, material))
        }
        Family::CompositeMlDsa | Family::CompositeMlKem => {
            let (set, stage, material) = composite::import(family, b, input)?;
            Ok((Key { alg: s.alg, family, stage, bits: 0, curve: None, flags: set.flag() }, material))
        }
    }
}

/// The status of a buffer too short for blob `b` (D608's
/// `STATUS_BUFFER_TOO_SMALL`; the CAPI names `NTE_BUFFER_TOO_SMALL`, r1
/// `rsablob-rsa1024-CAPIPUBLICBLOB-export short=0x80090028`,
/// `dhblob-dh-CAPIDHPUBLICBLOB-export short=0x80090028`).
pub fn short_status(b: Blob) -> u32 {
    if is_capi(b) { capi::NTE_BUFFER_TOO_SMALL } else { BUFFER_TOO_SMALL }
}

/// Does key `k` write 0 to `*pcbResult` before answering a property or an
/// export (r1 `props-mldsa44-sizes keylength-3=0xc0000023 cb3=0`,
/// `props-mlkem768-sizes keylength-null=0xc00000bb cb=0`,
/// `pqblob-*-export short=0xc0000023 short-res=0`,
/// `pqblob-mldsa44-RSAPUBLICBLOB-export query=0xc000000d query-res=0`), as
/// the post-quantum algorithm handles do (D589 item 4)? A buffer too short
/// then reports 0, not the size.
pub fn writes_zero_size(k: &Key) -> bool {
    k.family.is_pq() || k.family.is_composite()
}

/// An export whose size query and short buffer answer as usual but whose
/// write is refused (r1 `dsablob-dsa1024-RSAPUBLICBLOB-export query=0x0
/// query-res=436 short=0xc0000023 larger=0xc00000bb larger-res=436`, the
/// DSA public blob's size, and the same at 2048 bits). Windows also changes
/// 4 (1024) or 20 (2048) bytes of the output before failing (`wrote=4`,
/// `wrote=20`); minwine writes nothing (a recorded difference).
pub fn refused_on_write(k: &Key, b: Blob) -> Option<u32> {
    (k.family == Family::Dsa && b == Blob::RsaPublic).then_some(NOT_SUPPORTED)
}

// ------------------------------------------------------------ properties

/// A key property's answer: a table answer, or bytes computed from the
/// key's material (DH's `DHParameters`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answered {
    Fixed(Answer),
    Bytes(Vec<u8>),
}

/// A key's `BCryptGetProperty` answer with its material `m` (r1 `props-*`):
/// [`property`], plus what DH and DSA compute from their material.
pub fn key_property(k: &Key, m: &[u8], prop: Prop, provider: u64) -> Result<Answered, u32> {
    match (k.family, prop) {
        // r1 `props-dh DHParameters=len:268:...`, `SecretAgreementParam` the
        // same bytes; a pending key answers its parameters once set.
        (Family::Dh, Prop::DHParameters | Prop::SecretAgreementParam) => {
            dh::parameters(m).map(Answered::Bytes).map_err(|_| NOT_SUPPORTED)
        }
        // The modulus' bytes, not `KeyLength`'s (r2 `rsa2-bitlength-above
        // keylength=2048 blocklength=128 signaturelength=128`).
        (Family::Rsa | Family::RsaSign, Prop::BlockLength | Prop::SignatureLength) if k.stage != Stage::Pending => {
            Ok(Answered::Fixed(Answer::Dword(rsa::modulus_len(m) as u32)))
        }
        // r1 `props-dsa1024 SignatureLength=40`, `props-dsa2048 ...=64`:
        // twice q's length.
        (Family::Dsa, Prop::SignatureLength) => {
            let n = match dsa::signature_len(m) {
                0 if k.bits <= 1024 => 40,
                0 => 64,
                n => n as u32,
            };
            Ok(Answered::Fixed(Answer::Dword(n)))
        }
        _ => property(k, prop, provider).map(Answered::Fixed),
    }
}

/// The status of a property name bcrypt.dll does not know
/// ([`crate::state::find_property`]'s `STATUS_NOT_SUPPORTED`) on key `k`: a
/// composite key without a parameter set answers every name but four
/// `STATUS_INVALID_HANDLE`, unknown names included (Task 39's config probe
/// r1 `props-pending-Composite-ML-* ParameterSetNameList=st:0xc0000008`,
/// D635 item 11); any other key `STATUS_NOT_SUPPORTED`.
pub fn unknown_property(k: &Key) -> u32 {
    if k.family.is_composite() && composite::Set::of_flags(k.flags).is_none() { INVALID_HANDLE } else { NOT_SUPPORTED }
}

/// A key's `BCryptGetProperty` answer (r1 `props-*`): what each family
/// reports; everything else `STATUS_NOT_SUPPORTED`. `provider` is the
/// handle the key was made from. What depends on the key's material is
/// [`key_property`]'s.
pub fn property(k: &Key, prop: Prop, provider: u64) -> Result<Answer, u32> {
    let name = ALGS[k.alg].name;
    match prop {
        Prop::AlgorithmName => return Ok(Answer::Spelled(name, 0)),
        Prop::ProviderHandle => return Ok(Answer::Handle(provider)),
        // r1 `props-mldsa44 PrimitiveType=5`, `props-mlkem768 PrimitiveType=8`.
        Prop::PrimitiveType if k.family.is_pq() || k.family.is_composite() => return Ok(Answer::Dword(k.class())),
        _ if k.family.is_pq() => return pq::property(k.family, k.flags, prop),
        _ if k.family.is_composite() => return composite::property(k.family, k.flags, prop),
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
        // r1 `props-dh`, `props-dsa1024`, `props-dsa2048`: `KeyLength`,
        // `KeyStrength` and `PublicKeyLength` the modulus' bits (and DSA's
        // `SignatureLength`, [`key_property`]); everything else
        // `STATUS_NOT_SUPPORTED` (`BlockLength`, `DSAParameters`, ...).
        Family::Dh | Family::Dsa => match prop {
            Prop::PublicKeyLength => Ok(Answer::Dword(k.bits)),
            Prop::SignatureLength if k.family == Family::Dsa => Ok(Answer::Dword(if k.bits <= 1024 { 40 } else { 64 })),
            _ => Err(NOT_SUPPORTED),
        },
        _ => Err(NOT_IMPLEMENTED),
    }
}

/// What a key `BCryptSetProperty` changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetKey {
    /// Nothing.
    Nothing,
    Bits(u32),
    /// A finalized RSA key's recorded length (`KeyLength` and the material's
    /// `BitLength`, r2 `rsa2-keylength-after-finalize`).
    FinalBits(u32),
    /// A curve ([`MODELLED`] index).
    Curve(usize),
    /// A DH or DSA parameter blob for the pending key's material, and the
    /// length it gives the key.
    Params(u32, Vec<u8>),
    /// An ML-DSA or ML-KEM parameter set.
    ParameterSet(pq::Set),
    /// A Composite-ML-DSA or Composite-ML-KEM parameter set.
    CompositeSet(composite::Set),
}

/// A key's `BCryptSetProperty` (r1 `gen-unfinalized-RSA`,
/// `gen-curve-on-key-*`, `gen-named-curve-on-key`, `props-*-set`), once the
/// arguments and the name are known: RSA's `KeyLength` (4 bytes, a length
/// generation takes; a finalized key records it, r2); a generic
/// ECC key's `ECCCurveName` before finalizing; a pending DH key's
/// `DHParameters` ([`dh::set_parameters`]) and a pending DSA key's
/// `DSAParameters` ([`dsa::set_parameters`]); every other name on a DSA key
/// `STATUS_INVALID_HANDLE` (r1 `props-dsa1024-set KeyLength=0xc0000008`,
/// `ChainingMode`, `IV`, `ECCCurveName`, `ParameterSetName` alike); a pending
/// ML-DSA or ML-KEM key's `ParameterSetName` ([`pq::parameter_set`]; on a
/// finalized key `STATUS_INVALID_HANDLE`, r1 `gen-pset-mldsa-44
/// set-final=0xc0000008`, `props-mlkem768-set ParameterSetName=0xc0000008`);
/// every other name on an ML-DSA key `STATUS_INVALID_HANDLE` (r1
/// `props-mldsa44-set KeyLength=0xc0000008 ChainingMode=0xc0000008 ...`);
/// everything else `STATUS_NOT_SUPPORTED` (r1 `props-dh-set`,
/// `props-mlkem768-set KeyLength=0xc00000bb`). `bytes` reads the input.
pub fn set_property(
    k: &Key,
    prop: Prop,
    cb: u32,
    dword: impl FnOnce() -> u32,
    mut read: impl FnMut(usize) -> u16,
    bytes: impl FnOnce() -> Result<Vec<u8>, u32>,
) -> Result<SetKey, u32> {
    match (k.family, prop) {
        (Family::Dh, Prop::DHParameters) if k.stage == Stage::Pending => {
            let mut b = bytes()?;
            let r = dh::set_parameters(k.bits, &b);
            zeroize::Zeroize::zeroize(&mut b);
            r.map(|(bits, m)| SetKey::Params(bits, m))
        }
        (Family::Dsa, Prop::DSAParameters) if k.stage == Stage::Pending => {
            let mut b = bytes()?;
            let r = dsa::set_parameters(k.bits, &b);
            zeroize::Zeroize::zeroize(&mut b);
            r.map(|(bits, m)| SetKey::Params(bits, m))
        }
        (Family::Dsa, _) => Err(INVALID_HANDLE),
        (Family::MlDsa | Family::MlKem, Prop::ParameterSetName) => {
            if k.stage != Stage::Pending {
                return Err(INVALID_HANDLE);
            }
            pq::parameter_set(k.family, cb as usize, &mut read).map(SetKey::ParameterSet)
        }
        // r1 `gen-pset-cmldsa-44-ECDSA-P256-SHA256 set=0x0 set-final=0xc0000008`,
        // `gen-pset-cmlkem-768-X25519` alike.
        (Family::CompositeMlDsa | Family::CompositeMlKem, Prop::ParameterSetName) => {
            if k.stage != Stage::Pending {
                return Err(INVALID_HANDLE);
            }
            composite::parameter_set(k.family, cb as usize, &mut read).map(SetKey::CompositeSet)
        }
        // Composite-ML-DSA as ML-DSA (not observed).
        (Family::MlDsa | Family::CompositeMlDsa, _) => Err(INVALID_HANDLE),
        (Family::Rsa | Family::RsaSign, Prop::KeyLength) => {
            if cb != 4 {
                return Err(INVALID_PARAMETER);
            }
            let v = dword();
            if !rsa::length_ok(v) {
                return Err(INVALID_PARAMETER);
            }
            // A finalized key takes it as its recorded length: `KeyLength`
            // and the exported `BitLength` (r2 `rsa2-keylength-after-finalize
            // set-2048=0x0 keylength=2048 bitlength=2048 cbmod=128 set-5=0xc000000d`).
            if k.stage != Stage::Pending {
                return Ok(SetKey::FinalBits(v));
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
pub fn with(mut k: Key, change: &SetKey) -> Key {
    match *change {
        SetKey::Nothing => {}
        SetKey::Bits(b) | SetKey::FinalBits(b) | SetKey::Params(b, _) => k.bits = b,
        SetKey::Curve(c) => {
            k.curve = Some(c);
            k.flags &= !key_flag::NAMELESS;
            k.bits = ecc::key_bits(MODELLED[c].id);
        }
        SetKey::ParameterSet(set) => {
            k.flags = (k.flags & !(0xFF << pq::SET_SHIFT)) | set.flag();
            k.bits = set.key_bits();
        }
        SetKey::CompositeSet(set) => {
            k.flags = (k.flags & !(0xFF << pq::SET_SHIFT)) | set.flag();
            k.bits = 0;
        }
    }
    k
}

// ------------------------------------------------------------ key encapsulation

/// The KEM of an ML-KEM or Composite-ML-KEM key (`BCryptEncapsulate`,
/// `BCryptDecapsulate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kem {
    Ml(pq::Set),
    Composite(composite::Set),
}

impl Kem {
    /// Key `k`'s KEM: another family's key `STATUS_NOT_SUPPORTED` (r1
    /// `kem-other-keys rsa=0xc00000bb mldsa=0xc00000bb`), a pending key or
    /// one without a set `STATUS_INVALID_HANDLE` (not observed, as signing).
    pub fn of(k: &Key) -> Result<Kem, u32> {
        let kem = match k.family {
            Family::MlKem => pq::Set::of_flags(k.flags).map(Kem::Ml),
            Family::CompositeMlKem => composite::Set::of_flags(k.flags).map(Kem::Composite),
            _ => return Err(NOT_SUPPORTED),
        };
        if k.stage == Stage::Pending {
            return Err(INVALID_HANDLE);
        }
        kem.ok_or(INVALID_HANDLE)
    }

    pub fn ciphertext_len(self) -> usize {
        match self {
            Kem::Ml(s) => s.ciphertext_len(),
            Kem::Composite(s) => s.ciphertext_len(),
        }
    }

    /// [`pq::encapsulate_args`] with this KEM's ciphertext length.
    pub fn encapsulate_args(
        self,
        pcbs_null: bool,
        pcbc_null: bool,
        flags: u32,
        secret: Option<u32>,
        ct: Option<u32>,
    ) -> Result<pq::KemCall, u32> {
        pq::encapsulate_args_len(self.ciphertext_len(), pcbs_null, pcbc_null, flags, secret, ct)
    }

    /// [`pq::decapsulate_args`] with this KEM's ciphertext length.
    pub fn decapsulate_args(
        self,
        stage: Stage,
        pcb_null: bool,
        flags: u32,
        ct: Option<u32>,
        secret: Option<u32>,
    ) -> Result<pq::KemCall, u32> {
        pq::decapsulate_args_len(self.ciphertext_len(), stage, pcb_null, flags, ct, secret)
    }

    /// [`pq::encapsulate`] or [`composite::encapsulate`].
    pub fn encapsulate(self, m: &[u8], rng: &mut Rng) -> Result<(Vec<u8>, [u8; pq::SECRET_LEN]), u32> {
        match self {
            Kem::Ml(s) => pq::encapsulate(s, m, rng),
            Kem::Composite(s) => composite::encapsulate(s, m, rng),
        }
    }

    /// [`pq::decapsulate`] or [`composite::decapsulate`].
    pub fn decapsulate(self, m: &[u8], ct: &[u8]) -> Result<[u8; pq::SECRET_LEN], u32> {
        match self {
            Kem::Ml(s) => pq::decapsulate(s, m, ct),
            Kem::Composite(s) => composite::decapsulate(s, m, ct),
        }
    }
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
