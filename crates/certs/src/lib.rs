//! crypt32's and wintrust's pure logic (M9 Task 46 step 3, D739).
//!
//! - [`asn1`]: DER elements as borrowed spans (RustCrypto's `der` reads
//!   the headers, `const-oid` the object identifiers).
//! - [`cert`]: X.509 certificates; [`pkcs7`]: SignedData, signers,
//!   attributes, `SpcIndirectDataContent` and `TSTInfo`; [`message`]:
//!   `CryptVerifyMessageSignature`'s check (D954).
//! - [`name`]: `CertNameToStr` and `CertGetNameString`.
//! - [`pe`]: a PE's attribute certificate table and Authenticode digest;
//!   [`cabinet`]: a cabinet's signature and digest (D1631).
//! - [`pem`]: PEM certificate bundles (the host's CA bundle, D863).
//! - [`crypto`]: hashes and signature checks through the caller's
//!   [`crypto::Crypto`] (bcrypt.dll's exports in the guest).
//! - [`chain`], [`roots`], [`trust`]: chains to the pinned roots and the
//!   machine's root store, and `WinVerifyTrust`'s verdict; `distrust`: the
//!   certificates no chain may go through (D1635).
//! - [`layout`]: the `CERT_CONTEXT` and `CMSG_SIGNER_INFO` blocks.
//! - [`bcrypt`]: [`crypto::Crypto`] over bcrypt.dll's exports.
//! - [`usage`]: the enhanced and intended key usages (D904).
//! - [`policy`]: a built chain's usage and revocation bits and the base
//!   and SSL chain policies (D910).
//!
//! Nothing here allocates: every structure borrows the caller's bytes.

#![no_std]

#[cfg(test)]
extern crate std;

pub mod asn1;
pub mod bcrypt;
pub mod cabinet;
pub mod cert;
pub mod chain;
pub mod crypto;
mod distrust;
pub mod layout;
pub mod message;
pub mod name;
pub mod oid;
pub mod pe;
pub mod pem;
pub mod pkcs7;
pub mod policy;
pub mod roots;
pub mod status;
pub mod trust;
pub mod usage;

#[cfg(test)]
mod tests;

use cert::Cert;
use crypto::{Crypto, Digest, HashAlg};

/// `CERT_SHA1_HASH_PROP_ID`.
pub const CERT_SHA1_HASH_PROP_ID: u32 = 3;
/// `CERT_MD5_HASH_PROP_ID`.
pub const CERT_MD5_HASH_PROP_ID: u32 = 4;
/// `CERT_ACCESS_STATE_PROP_ID`.
pub const CERT_ACCESS_STATE_PROP_ID: u32 = 14;
/// `CERT_SIGNATURE_HASH_PROP_ID`.
pub const CERT_SIGNATURE_HASH_PROP_ID: u32 = 15;
/// `CERT_KEY_IDENTIFIER_PROP_ID`.
pub const CERT_KEY_IDENTIFIER_PROP_ID: u32 = 20;
/// `CERT_ISSUER_PUBLIC_KEY_MD5_HASH_PROP_ID`.
pub const CERT_ISSUER_PUBLIC_KEY_MD5_HASH_PROP_ID: u32 = 24;
/// `CERT_SUBJECT_PUBLIC_KEY_MD5_HASH_PROP_ID`.
pub const CERT_SUBJECT_PUBLIC_KEY_MD5_HASH_PROP_ID: u32 = 25;
/// `CERT_SHA256_HASH_PROP_ID`.
pub const CERT_SHA256_HASH_PROP_ID: u32 = 107;

/// A certificate property's value (D739 §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property<'a> {
    /// Bytes of the certificate.
    Bytes(&'a [u8]),
    /// A computed digest.
    Digest(Digest),
    /// The property exists only when set, and none can be set.
    NotFound,
    /// A computed property minwine does not compute (`limit crypt32-props`).
    Unsupported,
    /// The hash could not be made.
    Failed,
}

/// The value of property `id` of `cert`.
pub fn property<'a>(crypto: &mut impl Crypto, cert: &Cert<'a>, id: u32) -> Property<'a> {
    let hash = |crypto: &mut _, alg, data: &[u8]| match Crypto::digest(crypto, alg, &[data]) {
        Some(d) => Property::Digest(d),
        None => Property::Failed,
    };
    match id {
        CERT_KEY_IDENTIFIER_PROP_ID => match cert.subject_key_id() {
            Some(k) => Property::Bytes(k),
            None => hash(crypto, HashAlg::Sha1, cert.spki),
        },
        CERT_SHA1_HASH_PROP_ID => hash(crypto, HashAlg::Sha1, cert.raw),
        CERT_MD5_HASH_PROP_ID => hash(crypto, HashAlg::Md5, cert.raw),
        CERT_SHA256_HASH_PROP_ID => hash(crypto, HashAlg::Sha256, cert.raw),
        CERT_ACCESS_STATE_PROP_ID
        | CERT_SIGNATURE_HASH_PROP_ID
        | CERT_ISSUER_PUBLIC_KEY_MD5_HASH_PROP_ID
        | CERT_SUBJECT_PUBLIC_KEY_MD5_HASH_PROP_ID => Property::Unsupported,
        _ => Property::NotFound,
    }
}
