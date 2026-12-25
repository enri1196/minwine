//! [`Crypto`] over bcrypt.dll's exports (D739 §2), for crypt32 and
//! wintrust: hashes through the algorithm pseudo-handles, keys imported as
//! `RSAPUBLICBLOB` or `ECCPUBLICBLOB` and checked with
//! `BCryptVerifySignature`. The calls themselves are the DLL's
//! ([`Calls`]); the blobs and handles are built here.

use nt_types::abi::{BcryptEccKeyBlob, BcryptRsaKeyBlob, Plain};

use crate::crypto::{Crypto, Curve, Digest, HashAlg, Hasher, PublicKey};

/// The bcrypt functions used, as a DLL imports them. Every pointer is a
/// guest address of the DLL's own buffers.
pub trait Calls {
    /// `BCryptCreateHash(alg, &h, NULL, 0, NULL, 0, 0)`: the hash handle.
    fn create_hash(alg: u64) -> Option<u64>;
    fn hash_data(hash: u64, data: &[u8]) -> bool;
    fn finish_hash(hash: u64, out: &mut [u8]) -> bool;
    fn destroy_hash(hash: u64);
    /// `BCryptImportKeyPair(alg, NULL, blob_type, &k, blob, len, 0)`.
    fn import_key(alg: u64, blob_type: &[u16], blob: &[u8]) -> Option<u64>;
    /// `BCryptVerifySignature(key, padding, digest, signature, flags)`,
    /// with a `BCRYPT_PKCS1_PADDING_INFO` naming `pkcs1` when it is given.
    fn verify(key: u64, pkcs1: Option<&[u16]>, flags: u32, digest: &[u8], signature: &[u8]) -> bool;
    fn destroy_key(key: u64);
}

/// The algorithm pseudo-handles (`bcrypt.h`, Windows 10 and later).
const MD5_ALG_HANDLE: u64 = 0x21;
const SHA1_ALG_HANDLE: u64 = 0x31;
const SHA256_ALG_HANDLE: u64 = 0x41;
const SHA384_ALG_HANDLE: u64 = 0x51;
const SHA512_ALG_HANDLE: u64 = 0x61;
const RSA_ALG_HANDLE: u64 = 0xE1;
/// `BCRYPT_ECDSA_ALG_HANDLE`: the curve comes from the blob's magic
/// (`crates/cng`'s pseudo-handle table, from 26100's runs).
const ECDSA_ALG_HANDLE: u64 = 0xF1;

/// `BCRYPT_RSAPUBLIC_MAGIC`, `BCRYPT_ECDSA_PUBLIC_P256/384/521_MAGIC`.
const RSA1: u32 = 0x3141_5352;
const ECS1: u32 = 0x3153_4345;
const ECS3: u32 = 0x3353_4345;
const ECS5: u32 = 0x3553_4345;

const BCRYPT_PAD_PKCS1: u32 = 0x2;
/// With `BCRYPT_PAD_PKCS1`: the `DigestInfo` may be missing (Windows runs'
/// `rsasign-optional-oid`, D624).
const BCRYPT_PAD_PKCS1_OPTIONAL_HASH_OID: u32 = 0x10;

const fn wide<const N: usize>(s: &str) -> [u16; N] {
    let b = s.as_bytes();
    assert!(b.len() + 1 == N);
    let mut out = [0u16; N];
    let mut i = 0;
    while i < b.len() {
        out[i] = b[i] as u16;
        i += 1;
    }
    out
}

/// The blob types and padding names, NUL-terminated.
static RSAPUBLICBLOB: [u16; 14] = wide("RSAPUBLICBLOB");
static ECCPUBLICBLOB: [u16; 14] = wide("ECCPUBLICBLOB");
static MD5: [u16; 4] = wide("MD5");
static SHA1: [u16; 5] = wide("SHA1");
static SHA256: [u16; 7] = wide("SHA256");
static SHA384: [u16; 7] = wide("SHA384");
static SHA512: [u16; 7] = wide("SHA512");

/// The largest RSA modulus a key blob takes here (16384 bits).
const MAX_MODULUS: usize = 2048;
pub const BLOB_MAX: usize = BcryptRsaKeyBlob::SIZE + 8 + MAX_MODULUS;

/// The provider.
#[derive(Debug)]
pub struct Cng<C>(core::marker::PhantomData<fn() -> C>);

impl<C> Default for Cng<C> {
    fn default() -> Self {
        Cng(core::marker::PhantomData)
    }
}

impl<C> Cng<C> {
    pub const fn new() -> Self {
        Cng(core::marker::PhantomData)
    }
}

/// A live bcrypt hash, destroyed when dropped.
#[derive(Debug)]
pub struct CngHasher<C: Calls> {
    handle: u64,
    len: usize,
    ok: bool,
    _c: core::marker::PhantomData<fn() -> C>,
}

impl<C: Calls> Hasher for CngHasher<C> {
    fn update(&mut self, data: &[u8]) {
        // bcrypt takes a ULONG length.
        for chunk in data.chunks(1 << 30) {
            self.ok &= C::hash_data(self.handle, chunk);
        }
    }

    fn finish(self) -> Digest {
        let mut out = [0u8; 64];
        let done = self.ok && C::finish_hash(self.handle, &mut out[..self.len]);
        // A failed hash gives a digest of the wrong length, which matches
        // nothing.
        if done { Digest::new(&out[..self.len]) } else { Digest::new(&[]) }
    }
}

impl<C: Calls> Drop for CngHasher<C> {
    fn drop(&mut self) {
        C::destroy_hash(self.handle);
    }
}

fn hash_handle(alg: HashAlg) -> u64 {
    match alg {
        HashAlg::Md5 => MD5_ALG_HANDLE,
        HashAlg::Sha1 => SHA1_ALG_HANDLE,
        HashAlg::Sha256 => SHA256_ALG_HANDLE,
        HashAlg::Sha384 => SHA384_ALG_HANDLE,
        HashAlg::Sha512 => SHA512_ALG_HANDLE,
    }
}

fn padding_name(alg: HashAlg) -> &'static [u16] {
    match alg {
        HashAlg::Md5 => &MD5,
        HashAlg::Sha1 => &SHA1,
        HashAlg::Sha256 => &SHA256,
        HashAlg::Sha384 => &SHA384,
        HashAlg::Sha512 => &SHA512,
    }
}

/// The public key blob of `key` in `out`: its algorithm handle, blob type
/// and bytes.
pub fn key_blob<'o>(key: &PublicKey<'_>, out: &'o mut [u8; BLOB_MAX]) -> Option<(u64, &'static [u16], &'o [u8])> {
    match *key {
        PublicKey::Rsa { n, e } => {
            if n.is_empty() || n.len() > MAX_MODULUS || e.is_empty() || e.len() > 8 {
                return None;
            }
            let bits = 8 * n.len() as u32 - n[0].leading_zeros();
            let head = BcryptRsaKeyBlob {
                magic: RSA1,
                bit_length: bits,
                cb_public_exp: e.len() as u32,
                cb_modulus: n.len() as u32,
                cb_prime1: 0,
                cb_prime2: 0,
            };
            head.write_to(out);
            let at = BcryptRsaKeyBlob::SIZE;
            out[at..at + e.len()].copy_from_slice(e);
            out[at + e.len()..at + e.len() + n.len()].copy_from_slice(n);
            Some((RSA_ALG_HANDLE, &RSAPUBLICBLOB, &out[..at + e.len() + n.len()]))
        }
        PublicKey::Ec { curve, x, y } => {
            let magic = match curve {
                Curve::P256 => ECS1,
                Curve::P384 => ECS3,
                Curve::P521 => ECS5,
            };
            let alg = ECDSA_ALG_HANDLE;
            let l = curve.field_len();
            BcryptEccKeyBlob { magic, cb_key: l as u32 }.write_to(out);
            let at = BcryptEccKeyBlob::SIZE;
            out[at..at + l].copy_from_slice(x);
            out[at + l..at + 2 * l].copy_from_slice(y);
            Some((alg, &ECCPUBLICBLOB, &out[..at + 2 * l]))
        }
    }
}

/// `CryptDecodeObjectEx`'s `CNG_RSA_PUBLIC_KEY_BLOB` (D1015): the PKCS #1
/// `RSAPublicKey` `der` (`SEQUENCE { modulus, publicExponent }`) as a
/// `BCRYPT_RSAKEY_BLOB` with `BCRYPT_RSAPUBLIC_MAGIC`, the exponent then the
/// modulus big-endian and `cbPrime1`/`cbPrime2` zero (Learn), each integer
/// without its leading zero octets (inferred from Learn's rule for
/// `RSA_CSP_PUBLICKEYBLOB`'s modulus). Not a DER `RSAPublicKey`, or bytes
/// after it: `CRYPT_E_ASN1_BADTAG` (inferred). A modulus over 16384 bits or
/// an exponent over 64 bits: `ERROR_NOT_SUPPORTED` (`limit crypt32-decode`;
/// Learn's `BCRYPT_RSAKEY_BLOB` page says exponents above 2^64 - 1 are not
/// supported since Windows 10 1903).
pub fn rsa_public_blob<'o>(der: &[u8], out: &'o mut [u8; BLOB_MAX]) -> Result<&'o [u8], u32> {
    use crate::asn1::{Tlv, tag, unsigned_bytes};
    let bad = crate::status::CRYPT_E_ASN1_BADTAG;
    let mut c = Tlv::whole(der).and_then(|t| t.expect(tag::SEQUENCE)).map_err(|_| bad)?.children();
    let n = c.next_tlv().and_then(unsigned_bytes).map_err(|_| bad)?;
    let e = c.next_tlv().and_then(unsigned_bytes).map_err(|_| bad)?;
    c.end().map_err(|_| bad)?;
    match key_blob(&PublicKey::Rsa { n, e }, out) {
        Some((_, _, blob)) => Ok(blob),
        None => Err(crate::status::ERROR_NOT_SUPPORTED),
    }
}

impl<C: Calls> Crypto for Cng<C> {
    type Hasher = CngHasher<C>;

    fn hasher(&mut self, alg: HashAlg) -> Option<CngHasher<C>> {
        let handle = C::create_hash(hash_handle(alg))?;
        Some(CngHasher { handle, len: alg.output_len(), ok: true, _c: core::marker::PhantomData })
    }

    fn verify(&mut self, key: &PublicKey<'_>, alg: HashAlg, digest: &[u8], signature: &[u8], bare: bool) -> bool {
        let mut buf = [0u8; BLOB_MAX];
        let Some((handle, blob_type, blob)) = key_blob(key, &mut buf) else { return false };
        let Some(k) = C::import_key(handle, blob_type, blob) else { return false };
        let (pkcs1, flags) = match key {
            PublicKey::Rsa { .. } if bare => {
                (Some(padding_name(alg)), BCRYPT_PAD_PKCS1 | BCRYPT_PAD_PKCS1_OPTIONAL_HASH_OID)
            }
            PublicKey::Rsa { .. } => (Some(padding_name(alg)), BCRYPT_PAD_PKCS1),
            PublicKey::Ec { .. } => (None, 0),
        };
        let ok = C::verify(k, pkcs1, flags, digest, signature);
        C::destroy_key(k);
        ok
    }
}
