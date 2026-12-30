//! Hashes and signature checks through the caller (D739 §2): bcrypt.dll's
//! exports in the guest, the RustCrypto crates in the host tests.

use crate::asn1::{self, Tlv, tag};
use crate::cert::{Algorithm, Cert};
use crate::oid;
use crate::status;

/// A hash algorithm crypt32 and wintrust support.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HashAlg {
    Md5,
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl HashAlg {
    /// The digest algorithm `oid`.
    pub fn from_oid(oid: &[u8]) -> Option<HashAlg> {
        Some(match oid {
            oid::MD5 => HashAlg::Md5,
            oid::SHA1 => HashAlg::Sha1,
            oid::SHA256 => HashAlg::Sha256,
            oid::SHA384 => HashAlg::Sha384,
            oid::SHA512 => HashAlg::Sha512,
            _ => return None,
        })
    }

    /// The digest's length in bytes.
    pub const fn output_len(self) -> usize {
        match self {
            HashAlg::Md5 => 16,
            HashAlg::Sha1 => 20,
            HashAlg::Sha256 => 32,
            HashAlg::Sha384 => 48,
            HashAlg::Sha512 => 64,
        }
    }

    /// bcrypt's algorithm name (`BCRYPT_*_ALGORITHM`), also the
    /// `pszAlgId` of `BCRYPT_PKCS1_PADDING_INFO`.
    pub const fn cng_name(self) -> &'static str {
        match self {
            HashAlg::Md5 => "MD5",
            HashAlg::Sha1 => "SHA1",
            HashAlg::Sha256 => "SHA256",
            HashAlg::Sha384 => "SHA384",
            HashAlg::Sha512 => "SHA512",
        }
    }
}

/// A digest (up to SHA-512's 64 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Digest {
    bytes: [u8; 64],
    len: usize,
}

impl Digest {
    pub fn new(b: &[u8]) -> Digest {
        let mut bytes = [0u8; 64];
        bytes[..b.len()].copy_from_slice(b);
        Digest { bytes, len: b.len() }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// An elliptic curve bcrypt verifies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    P256,
    P384,
    P521,
}

impl Curve {
    /// The size of a coordinate and of `r` and `s`.
    pub const fn field_len(self) -> usize {
        match self {
            Curve::P256 => 32,
            Curve::P384 => 48,
            Curve::P521 => 66,
        }
    }
}

/// A public key from a certificate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublicKey<'a> {
    /// The modulus and exponent, big-endian without leading zeros.
    Rsa { n: &'a [u8], e: &'a [u8] },
    /// The uncompressed point's X and Y, each `field_len` bytes.
    Ec { curve: Curve, x: &'a [u8], y: &'a [u8] },
}

impl<'a> PublicKey<'a> {
    /// The certificate's subject public key; `None` for a kind minwine does
    /// not verify with (`NTE_BAD_ALGID`).
    pub fn of(cert: &Cert<'a>) -> Option<PublicKey<'a>> {
        PublicKey::from_parts(&cert.key_algorithm, cert.key_unused_bits, cert.key)
    }

    /// The key of a `SubjectPublicKeyInfo` given by its parts (a
    /// `CERT_PUBLIC_KEY_INFO`'s algorithm, the bit string's unused bits and
    /// octets); `None` for a kind minwine does not verify with.
    pub fn from_parts(algorithm: &Algorithm<'a>, unused_bits: u8, key: &'a [u8]) -> Option<PublicKey<'a>> {
        if unused_bits != 0 {
            return None;
        }
        match algorithm.oid {
            oid::RSA_ENCRYPTION => {
                let mut c = Tlv::whole(key).ok()?.expect(tag::SEQUENCE).ok()?.children();
                let n = asn1::unsigned_bytes(c.next_tlv().ok()?).ok()?;
                let e = asn1::unsigned_bytes(c.next_tlv().ok()?).ok()?;
                c.end().ok()?;
                Some(PublicKey::Rsa { n, e })
            }
            oid::EC_PUBLIC_KEY => {
                let curve = match asn1::oid(Tlv::whole(algorithm.params).ok()?).ok()? {
                    oid::P256 => Curve::P256,
                    oid::P384 => Curve::P384,
                    oid::P521 => Curve::P521,
                    _ => return None,
                };
                let l = curve.field_len();
                match key.split_first() {
                    Some((4, xy)) if xy.len() == 2 * l => Some(PublicKey::Ec { curve, x: &xy[..l], y: &xy[l..] }),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// An incremental hash.
pub trait Hasher {
    fn update(&mut self, data: &[u8]);
    fn finish(self) -> Digest;
}

/// What crates/certs needs from a crypto provider.
pub trait Crypto {
    type Hasher: Hasher;
    /// A new hash of `alg`; `None` if the provider cannot make one.
    fn hasher(&mut self, alg: HashAlg) -> Option<Self::Hasher>;
    /// Whether `signature` is `key`'s signature of `digest` (made with
    /// `alg`): PKCS #1 v1.5 for RSA, `r || s` (each `field_len`) for ECDSA.
    /// With `bare` an RSA signature may also hold the digest alone, without
    /// the `DigestInfo` that names its hash (D1207).
    fn verify(&mut self, key: &PublicKey<'_>, alg: HashAlg, digest: &[u8], signature: &[u8], bare: bool) -> bool;

    /// The digest of `parts`, concatenated.
    fn digest(&mut self, alg: HashAlg, parts: &[&[u8]]) -> Option<Digest> {
        let mut h = self.hasher(alg)?;
        for p in parts {
            h.update(p);
        }
        Some(h.finish())
    }
}

/// A signature algorithm's key kind and hash, from the algorithm alone or
/// with `digest` when the algorithm is a bare key type
/// (`rsaEncryption`, `id-ecPublicKey`).
pub(crate) fn signature_kind(alg: &Algorithm<'_>, digest: Option<HashAlg>) -> Option<(bool, HashAlg)> {
    Some(match alg.oid {
        oid::MD5_WITH_RSA => (true, HashAlg::Md5),
        oid::SHA1_WITH_RSA | oid::OIW_SHA1_WITH_RSA => (true, HashAlg::Sha1),
        oid::SHA256_WITH_RSA => (true, HashAlg::Sha256),
        oid::SHA384_WITH_RSA => (true, HashAlg::Sha384),
        oid::SHA512_WITH_RSA => (true, HashAlg::Sha512),
        oid::RSA_ENCRYPTION => (true, digest?),
        oid::ECDSA_SHA1 => (false, HashAlg::Sha1),
        oid::ECDSA_SHA256 => (false, HashAlg::Sha256),
        oid::ECDSA_SHA384 => (false, HashAlg::Sha384),
        oid::ECDSA_SHA512 => (false, HashAlg::Sha512),
        oid::EC_PUBLIC_KEY => (false, digest?),
        _ => return None,
    })
}

/// An ECDSA signature's DER `SEQUENCE { r, s }` as `r || s`, each
/// `l` bytes, in `out`.
fn ecdsa_raw<'o>(der: &[u8], l: usize, out: &'o mut [u8; 132]) -> Option<&'o [u8]> {
    let mut c = Tlv::whole(der).ok()?.expect(tag::SEQUENCE).ok()?.children();
    let r = asn1::unsigned_bytes(c.next_tlv().ok()?).ok()?;
    let s = asn1::unsigned_bytes(c.next_tlv().ok()?).ok()?;
    c.end().ok()?;
    if r.len() > l || s.len() > l {
        return None;
    }
    out[l - r.len()..l].copy_from_slice(r);
    out[2 * l - s.len()..2 * l].copy_from_slice(s);
    Some(&out[..2 * l])
}

/// Check that `signer`'s key signed `data` with `alg` (`digest` names the
/// hash when `alg` is a bare key type). The error is the status
/// WinVerifyTrust would report for a signature step: `NTE_BAD_ALGID` for
/// an algorithm or key minwine does not verify, `NTE_BAD_SIGNATURE` for a
/// wrong signature.
pub fn verify_data(
    crypto: &mut impl Crypto,
    signer: &Cert<'_>,
    alg: &Algorithm<'_>,
    digest: Option<HashAlg>,
    data: &[&[u8]],
    signature: &[u8],
) -> Result<(), u32> {
    verify_key(crypto, PublicKey::of(signer), alg, digest, data, signature)
}

/// [`verify_data`] with the signer's key itself (`None`: a key minwine
/// does not verify with, `NTE_BAD_ALGID`).
pub fn verify_key(
    crypto: &mut impl Crypto,
    key: Option<PublicKey<'_>>,
    alg: &Algorithm<'_>,
    digest: Option<HashAlg>,
    data: &[&[u8]],
    signature: &[u8],
) -> Result<(), u32> {
    let (rsa, hash) = signature_kind(alg, digest).ok_or(status::NTE_BAD_ALGID)?;
    let key = key.ok_or(status::NTE_BAD_ALGID)?;
    let d = crypto.digest(hash, data).ok_or(status::NTE_BAD_ALGID)?;
    let ok = match key {
        // A PKCS #7 signer that names only `rsaEncryption` has its hash named
        // beside it, and some leave it out of the signature: Symantec's time
        // stamps do (D1207).
        PublicKey::Rsa { .. } if rsa => {
            crypto.verify(&key, hash, d.as_bytes(), signature, alg.oid == oid::RSA_ENCRYPTION)
        }
        PublicKey::Ec { curve, .. } if !rsa => {
            let mut buf = [0u8; 132];
            match ecdsa_raw(signature, curve.field_len(), &mut buf) {
                Some(raw) => crypto.verify(&key, hash, d.as_bytes(), raw, false),
                None => false,
            }
        }
        _ => return Err(status::NTE_BAD_ALGID),
    };
    if ok { Ok(()) } else { Err(status::NTE_BAD_SIGNATURE) }
}

/// Whether `issuer` signed `cert` (its signature algorithm names the hash). One
/// whose unsigned algorithm differs from the signed one is not signed: it would
/// have another thumbprint than the certificate it was made from (D1635).
pub fn signed_by(crypto: &mut impl Crypto, cert: &Cert<'_>, issuer: &Cert<'_>) -> bool {
    cert.names_one_algorithm
        && verify_data(crypto, issuer, &cert.signature_algorithm, None, &[cert.tbs], cert.signature).is_ok()
}
