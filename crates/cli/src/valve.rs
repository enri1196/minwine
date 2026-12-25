//! Whether a file is Valve's, as Valve signed it (D1184): the check of the
//! user's own `Steam.dll` before it is copied into the prefix.
//!
//! The Authenticode digest covers the file, the signer's key signed the digest,
//! and the signer's certificate is Valve's, through its issuer, by one of the two
//! DigiCert roots Valve's files lead to. The roots come with the file and are
//! known by their SHA-256: a host's CA bundle need not have them, and Mozilla's no
//! longer has the older one. The chain is judged as `WinVerifyTrust` does, at the
//! time of the file's time stamp, which leads to one of these roots or to one that
//! `crates/certs` pins (Thawte Timestamping CA for the file of 2017, D1207).

use certs::crypto::{Crypto, Digest, HashAlg, Hasher, PublicKey};
use certs::name::{self, Para};
use certs::pe::Image;
use certs::pkcs7::SignedData;
use certs::roots::{Anchor, Usages, pinned};
use certs::trust::{Policy, WTD_HASH_ONLY_FLAG, verify_file};
use certs::{oid, status};
use crypto_bigint::BoxedUint;
use rsa::Pkcs1v15Sign;
use sha2::Digest as _;

/// The SHA-256 of the roots' certificates: DigiCert Assured ID Root CA (the files
/// of 2015 to 2018) and DigiCert Trusted Root G4 (those of today).
const ROOTS: [[u8; 32]; 2] = [
    [
        0x3e, 0x90, 0x99, 0xb5, 0x01, 0x5e, 0x8f, 0x48, 0x6c, 0x00, 0xbc, 0xea, 0x9d, 0x11, 0x1e, 0xe7, 0x21, 0xfa,
        0xba, 0x35, 0x5a, 0x89, 0xbc, 0xf1, 0xdf, 0x69, 0x56, 0x1e, 0x3d, 0xc6, 0x32, 0x5c,
    ],
    [
        0x55, 0x2f, 0x7b, 0xdc, 0xf1, 0xa7, 0xaf, 0x9e, 0x6c, 0xe6, 0x72, 0x01, 0x7f, 0x4f, 0x12, 0xab, 0xf7, 0x72,
        0x40, 0xc7, 0x8e, 0x76, 0x1a, 0xc2, 0x03, 0xd1, 0xd9, 0xd2, 0x0a, 0xc8, 0x99, 0x88,
    ],
];
/// The organization of Valve's certificates: until 2018, and today.
const ORGANIZATIONS: [&str; 2] = ["Valve", "Valve Corp."];

/// Whether `file` is a PE file that Valve signed, unchanged since.
pub fn signed(file: &[u8]) -> bool {
    is_signed_by(file, &ORGANIZATIONS, &ROOTS)
}

/// Whether one of `organizations` signed `file`, by a certificate that leads to one
/// of `roots`.
fn is_signed_by(file: &[u8], organizations: &[&str], roots: &[[u8; 32]]) -> bool {
    // The digest and the signer's signature alone: the chain follows.
    if verify_file(&mut Host, file, &[], &Policy::of_flags(WTD_HASH_ONLY_FLAG, 0)).result != status::ERROR_SUCCESS {
        return false;
    }
    let Ok(sd) = Image::parse(file).map_err(drop).and_then(|i| SignedData::parse(i.signature).map_err(drop)) else {
        return false;
    };
    let Some(signer) = sd.signer(0).and_then(|s| sd.find_cert(s.sid)) else { return false };
    let mut organization = Vec::new();
    name::get_name_string(&signer, name::CERT_NAME_ATTR_TYPE, 0, Para::Oid(oid::O), &mut |u| organization.push(u));
    if !organizations.iter().any(|o| o.encode_utf16().eq(organization.iter().copied())) {
        return false;
    }
    let mut anchors: Vec<Anchor<'_>> = sd
        .certificates()
        .filter(|c| roots.contains(&sha2::Sha256::digest(c.raw).into()))
        .map(|cert| Anchor { cert, usages: Usages::All })
        .collect();
    // These answer for a time stamp alone.
    for a in pinned().filter(|a| !a.usages.allows(oid::CODE_SIGNING)) {
        anchors.push(a);
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    verify_file(&mut Host, file, &anchors, &Policy::of_flags(0, now)).result == status::ERROR_SUCCESS
}

/// The RustCrypto crates as the provider: SHA-1 and SHA-2, and RSA, which are all
/// that Valve's signatures use.
struct Host;

enum Hash {
    Sha1(sha1::Sha1),
    Sha256(sha2::Sha256),
    Sha384(sha2::Sha384),
    Sha512(sha2::Sha512),
}

impl Hasher for Hash {
    fn update(&mut self, data: &[u8]) {
        match self {
            Hash::Sha1(h) => h.update(data),
            Hash::Sha256(h) => h.update(data),
            Hash::Sha384(h) => h.update(data),
            Hash::Sha512(h) => h.update(data),
        }
    }

    fn finish(self) -> Digest {
        match self {
            Hash::Sha1(h) => Digest::new(&h.finalize()),
            Hash::Sha256(h) => Digest::new(&h.finalize()),
            Hash::Sha384(h) => Digest::new(&h.finalize()),
            Hash::Sha512(h) => Digest::new(&h.finalize()),
        }
    }
}

/// What PKCS #1 v1.5 puts before a digest of `alg` (RFC 8017 §9.2, note 1).
fn digest_info(alg: HashAlg) -> Option<Box<[u8]>> {
    let length = alg.output_len() as u8;
    let sha2 =
        |n: u8| [0x30, 0x11 + length, 0x30, 0x0d, 6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, n, 5, 0, 4, length].into();
    match alg {
        HashAlg::Md5 => None,
        HashAlg::Sha1 => Some([0x30, 0x21, 0x30, 9, 6, 5, 0x2b, 0x0e, 3, 2, 0x1a, 5, 0, 4, length].into()),
        HashAlg::Sha256 => Some(sha2(1)),
        HashAlg::Sha384 => Some(sha2(2)),
        HashAlg::Sha512 => Some(sha2(3)),
    }
}

impl Crypto for Host {
    type Hasher = Hash;

    fn hasher(&mut self, alg: HashAlg) -> Option<Hash> {
        Some(match alg {
            HashAlg::Md5 => return None,
            HashAlg::Sha1 => Hash::Sha1(sha1::Sha1::new()),
            HashAlg::Sha256 => Hash::Sha256(sha2::Sha256::new()),
            HashAlg::Sha384 => Hash::Sha384(sha2::Sha384::new()),
            HashAlg::Sha512 => Hash::Sha512(sha2::Sha512::new()),
        })
    }

    fn verify(&mut self, key: &PublicKey<'_>, alg: HashAlg, digest: &[u8], signature: &[u8], bare: bool) -> bool {
        let PublicKey::Rsa { n, e } = *key else { return false };
        let Some(prefix) = digest_info(alg) else { return false };
        let key = rsa::PublicKey::new(BoxedUint::from_be_slice_vartime(n), BoxedUint::from_be_slice_vartime(e));
        let scheme = Pkcs1v15Sign { hash_len: Some(alg.output_len()), prefix };
        key.is_ok_and(|k| {
            k.verify(scheme, digest, signature).is_ok()
                || bare && k.verify(Pkcs1v15Sign::new_unprefixed(), digest, signature).is_ok()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_signed_is_not_valves() {
        assert!(!signed(b"") && !signed(b"MZ"));
        let own = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        assert!(!signed(&own));
    }

    /// The user's own files, not in CI (`cargo test -p cli -- --ignored`), and a pass
    /// without them. `Steam.dll` is of 2017, the client DLL of the client's own age.
    #[test]
    #[ignore = "reads the user's Steam folder"]
    fn valves_own_files_are_and_a_changed_one_is_not() {
        let Some(home) = std::env::var_os("HOME") else { return };
        let folder = std::path::Path::new(&home).join(".steam/root/legacycompat");
        for file in ["Steam.dll", "steamclient.dll"] {
            let Ok(mut bytes) = std::fs::read(folder.join(file)) else { continue };
            assert!(signed(&bytes), "{file}");
            assert!(!is_signed_by(&bytes, &["Another"], &ROOTS), "{file}: another's name");
            assert!(!is_signed_by(&bytes, &ORGANIZATIONS, &[[0; 32]]), "{file}: another root");
            bytes[0x1000] ^= 1;
            assert!(!signed(&bytes), "{file}: a changed byte");
        }
    }
}
