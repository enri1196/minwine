//! The blocks crypt32 hands out, as bytes for a given guest address
//! (D739 §3): a `CERT_CONTEXT` with its `CERT_INFO`, and a
//! `CMSG_SIGNER_INFO`, each followed by what it points to.

use nt_types::abi::{
    CertContext, CertExtension, CertInfo, CertPublicKeyInfo, CmsgSignerInfo, CryptAlgorithmIdentifier, CryptAttribute,
    CryptAttributes, CryptBitBlob, CryptBlob, Plain,
};

use crate::asn1;
use crate::cert::{Algorithm, Cert};
use crate::pkcs7::{Attribute, SignerId, SignerInfo};

/// `X509_ASN_ENCODING | PKCS_7_ASN_ENCODING`.
pub const ENCODING: u32 = 0x0001_0001;

/// Where the parts of a block go: a dry run counts, a real run writes into
/// `out` (`len` bytes long), each part's address being `base` plus its
/// offset.
struct Arena<'o> {
    out: Option<&'o mut [u8]>,
    base: u64,
    at: usize,
}

impl<'o> Arena<'o> {
    fn align(&mut self) {
        self.at = self.at.next_multiple_of(8);
    }

    /// Room for `n` bytes, 8-aligned: its offset.
    fn reserve(&mut self, n: usize) -> usize {
        self.align();
        let at = self.at;
        self.at += n;
        at
    }

    fn addr(&self, at: usize) -> u64 {
        self.base + at as u64
    }

    fn put<T: Plain>(&mut self, at: usize, v: &T) {
        if let Some(o) = self.out.as_deref_mut() {
            v.write_to(&mut o[at..]);
        }
    }

    /// `b`'s copy: its blob (NULL for an empty one).
    fn bytes(&mut self, b: &[u8]) -> CryptBlob {
        if b.is_empty() {
            return CryptBlob::default();
        }
        let at = self.at;
        self.at += b.len();
        if let Some(o) = self.out.as_deref_mut() {
            o[at..at + b.len()].copy_from_slice(b);
        }
        CryptBlob { cb_data: b.len() as u32, pb_data: self.addr(at) }
    }

    /// `b` reversed (an integer made little-endian).
    fn reversed(&mut self, b: &[u8]) -> CryptBlob {
        let at = self.at;
        self.at += b.len();
        if let Some(o) = self.out.as_deref_mut() {
            for (d, s) in o[at..at + b.len()].iter_mut().zip(b.iter().rev()) {
                *d = *s;
            }
        }
        CryptBlob { cb_data: b.len() as u32, pb_data: if b.is_empty() { 0 } else { self.addr(at) } }
    }

    /// The OID's dotted form, NUL-terminated: its address.
    fn oid(&mut self, oid: &[u8]) -> u64 {
        let start = self.at;
        struct W<'w, 'o>(&'w mut Arena<'o>);
        impl core::fmt::Write for W<'_, '_> {
            fn write_str(&mut self, s: &str) -> core::fmt::Result {
                let at = self.0.at;
                self.0.at += s.len();
                if let Some(o) = self.0.out.as_deref_mut() {
                    o[at..at + s.len()].copy_from_slice(s.as_bytes());
                }
                Ok(())
            }
        }
        let _ = asn1::write_dotted(oid, &mut W(self));
        self.bytes(&[0]);
        self.addr(start)
    }

    fn algorithm(&mut self, a: &Algorithm<'_>) -> CryptAlgorithmIdentifier {
        let psz_obj_id = self.oid(a.oid);
        CryptAlgorithmIdentifier { psz_obj_id, parameters: self.bytes(a.params) }
    }

    /// A span of the copy of `whole` at `copy`: its blob.
    fn within(&self, copy: CryptBlob, whole: &[u8], part: &[u8]) -> CryptBlob {
        if part.is_empty() {
            return CryptBlob::default();
        }
        let off = part.as_ptr() as usize - whole.as_ptr() as usize;
        debug_assert!(off + part.len() <= whole.len());
        CryptBlob { cb_data: part.len() as u32, pb_data: copy.pb_data + off as u64 }
    }
}

/// Write (or, with `out` `None`, measure) the context block of `cert` at
/// `base`, in store `store`: its size.
fn context(cert: &Cert<'_>, base: u64, store: u64, out: Option<&mut [u8]>) -> usize {
    let mut a = Arena { out, base, at: 0 };
    let ctx_at = a.reserve(CertContext::SIZE);
    let info_at = a.reserve(CertInfo::SIZE);
    let exts: usize = cert.extension_list().filter(|e| e.is_ok()).count();
    let ext_at = a.reserve(exts * CertExtension::SIZE);
    a.align();
    let enc = a.bytes(cert.raw);
    let serial = a.reversed(cert.serial);
    let signature_algorithm = a.algorithm(&cert.signature_algorithm);
    let key_algorithm = a.algorithm(&cert.key_algorithm);
    let bit = |a: &Arena<'_>, b: &[u8], unused: u8| {
        let blob = a.within(enc, cert.raw, b);
        CryptBitBlob { cb_data: blob.cb_data, pb_data: blob.pb_data, c_unused_bits: u32::from(unused) }
    };
    let uid = |a: &Arena<'_>, u: Option<(u8, &[u8])>| u.map_or(CryptBitBlob::default(), |(n, b)| bit(a, b, n));
    for (i, e) in cert.extension_list().filter_map(|e| e.ok()).enumerate() {
        let psz_obj_id = a.oid(e.oid);
        let x =
            CertExtension { psz_obj_id, f_critical: i32::from(e.critical), value: a.within(enc, cert.raw, e.value) };
        a.put(ext_at + i * CertExtension::SIZE, &x);
    }
    let info = CertInfo {
        dw_version: cert.version,
        serial_number: serial,
        signature_algorithm,
        issuer: a.within(enc, cert.raw, cert.issuer),
        not_before: asn1::filetime(cert.not_before),
        not_after: asn1::filetime(cert.not_after),
        subject: a.within(enc, cert.raw, cert.subject),
        subject_public_key_info: CertPublicKeyInfo {
            algorithm: key_algorithm,
            public_key: bit(&a, cert.key, cert.key_unused_bits),
        },
        issuer_unique_id: uid(&a, cert.issuer_uid),
        subject_unique_id: uid(&a, cert.subject_uid),
        c_extension: exts as u32,
        rg_extension: if exts == 0 { 0 } else { a.addr(ext_at) },
    };
    a.put(info_at, &info);
    let ctx = CertContext {
        dw_cert_encoding_type: ENCODING,
        pb_cert_encoded: enc.pb_data,
        cb_cert_encoded: enc.cb_data,
        p_cert_info: a.addr(info_at),
        h_cert_store: store,
    };
    a.put(ctx_at, &ctx);
    a.at
}

/// The size of `cert`'s context block.
pub fn context_size(cert: &Cert<'_>) -> usize {
    context(cert, 0, 0, None)
}

/// Write `cert`'s context block, for the address `base`, into `out`
/// (`context_size` bytes): the `CERT_CONTEXT` first, then its
/// `CERT_INFO`, its extensions, the encoded certificate and the strings.
pub fn write_context(cert: &Cert<'_>, base: u64, store: u64, out: &mut [u8]) {
    context(cert, base, store, Some(out));
}

fn attributes<'a>(a: &mut Arena<'_>, attrs: impl Iterator<Item = Attribute<'a>> + Clone) -> CryptAttributes {
    let n = attrs.clone().count();
    if n == 0 {
        return CryptAttributes::default();
    }
    let arr = a.reserve(n * CryptAttribute::SIZE);
    for (i, at) in attrs.enumerate() {
        let vals = at.values().count();
        let varr = a.reserve(vals * CryptBlob::SIZE);
        for (k, v) in at.values().enumerate() {
            let b = a.bytes(v.raw);
            a.put(varr + k * CryptBlob::SIZE, &b);
        }
        let psz_obj_id = a.oid(at.oid);
        let x = CryptAttribute { psz_obj_id, c_value: vals as u32, rg_value: if vals == 0 { 0 } else { a.addr(varr) } };
        a.put(arr + i * CryptAttribute::SIZE, &x);
    }
    CryptAttributes { c_attr: n as u32, rg_attr: a.addr(arr) }
}

fn signer_info(s: &SignerInfo<'_>, base: u64, out: Option<&mut [u8]>) -> usize {
    let mut a = Arena { out, base, at: 0 };
    let head = a.reserve(CmsgSignerInfo::SIZE);
    let auth_attrs = attributes(&mut a, s.signed());
    let unauth_attrs = attributes(&mut a, s.unsigned());
    a.align();
    let (issuer, serial_number) = match s.sid {
        SignerId::IssuerSerial { issuer, serial } => (a.bytes(issuer), a.reversed(serial)),
        // A key identifier signer has no issuer and serial; Windows puts
        // the identifier in a special name form (not modelled: empty).
        SignerId::KeyId(_) => (CryptBlob::default(), CryptBlob::default()),
    };
    let hash_algorithm = a.algorithm(&s.digest_algorithm);
    let hash_encryption_algorithm = a.algorithm(&s.signature_algorithm);
    let encrypted_hash = a.bytes(s.signature);
    let v = CmsgSignerInfo {
        dw_version: s.version as u32,
        issuer,
        serial_number,
        hash_algorithm,
        hash_encryption_algorithm,
        encrypted_hash,
        auth_attrs,
        unauth_attrs,
    };
    a.put(head, &v);
    a.at
}

/// The size of a `CMSG_SIGNER_INFO` block for `s`.
pub fn signer_info_size(s: &SignerInfo<'_>) -> usize {
    signer_info(s, 0, None)
}

/// Write `s`'s `CMSG_SIGNER_INFO` block, for the address `base`, into
/// `out` (`signer_info_size` bytes).
pub fn write_signer_info(s: &SignerInfo<'_>, base: u64, out: &mut [u8]) {
    signer_info(s, base, Some(out));
}
