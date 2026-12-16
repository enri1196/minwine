//! `CertGetEnhancedKeyUsage` and `CertGetIntendedKeyUsage` (D904): which
//! purposes a certificate's extended key usage extension and its
//! `CERT_ENHKEY_USAGE_PROP_ID` property give, and its key usage bits.

use crate::asn1::{self, Children, Tlv, tag};
use crate::cert::Cert;
use crate::oid;
use crate::status;

/// `CERT_FIND_EXT_ONLY_ENHKEY_USAGE_FLAG`.
pub const EXT_ONLY: u32 = 0x2;
/// `CERT_FIND_PROP_ONLY_ENHKEY_USAGE_FLAG`.
pub const PROP_ONLY: u32 = 0x4;

/// The purposes `CertGetEnhancedKeyUsage` reports (Learn): the extension's,
/// the property's, or with both the purposes on both lists.
#[derive(Clone, Copy, Debug)]
pub struct Enhanced<'a> {
    /// The `SEQUENCE OF OID` contents of the extension and the property
    /// that take part (`None`: that source is not used or absent).
    ext: Option<&'a [u8]>,
    prop: Option<&'a [u8]>,
}

impl<'a> Enhanced<'a> {
    /// Neither source exists: the certificate is good for every use
    /// (Learn: zero purposes with `CRYPT_E_NOT_FOUND` as the last error).
    pub fn all_uses(&self) -> bool {
        self.ext.is_none() && self.prop.is_none()
    }

    /// The purposes' OID content octets, in the extension's order (the
    /// property's when it is the only source).
    pub fn purposes(&self) -> impl Iterator<Item = &'a [u8]> + Clone + use<'a> {
        let (list, filter) = match (self.ext, self.prop) {
            (Some(e), p) => (e, p),
            (None, Some(p)) => (p, None),
            (None, None) => (&[][..], None),
        };
        oids(list).filter(move |o| filter.is_none_or(|f| oids(f).any(|x| x == *o)))
    }
}

/// The OIDs of a `SEQUENCE OF OID`'s content.
fn oids(content: &[u8]) -> impl Iterator<Item = &[u8]> + Clone {
    Children::new(content).filter_map(|t| t.ok().and_then(|t| asn1::oid(t).ok()))
}

/// A checked `SEQUENCE OF OID` encoding's content.
fn sequence_of_oids(e: &[u8]) -> Result<&[u8], u32> {
    let seq = Tlv::whole(e).and_then(|t| t.expect(tag::SEQUENCE)).map_err(|_| status::CRYPT_E_ASN1_BADTAG)?;
    if seq.children().all(|p| p.is_ok_and(|p| asn1::oid(p).is_ok())) {
        Ok(seq.value)
    } else {
        Err(status::CRYPT_E_ASN1_BADTAG)
    }
}

/// `CertGetEnhancedKeyUsage(cert, flags)` over `cert` and its usage
/// property `prop` (the encoded `SEQUENCE OF OID`, if the store has one).
/// With one of the two flags only that source is read, and its absence is
/// `CRYPT_E_NOT_FOUND` (inferred); both flags together are `E_INVALIDARG`
/// (inferred); a malformed source is `CRYPT_E_ASN1_BADTAG` (inferred).
pub fn enhanced<'a>(cert: &Cert<'a>, prop: Option<&'a [u8]>, flags: u32) -> Result<Enhanced<'a>, u32> {
    if flags & EXT_ONLY != 0 && flags & PROP_ONLY != 0 {
        return Err(status::E_INVALIDARG);
    }
    let ext = if flags & PROP_ONLY == 0 {
        cert.extension(oid::EXT_KEY_USAGE).map(sequence_of_oids).transpose()?
    } else {
        None
    };
    let prop = if flags & EXT_ONLY == 0 { prop.map(sequence_of_oids).transpose()? } else { None };
    let missing = (flags & EXT_ONLY != 0 && ext.is_none()) || (flags & PROP_ONLY != 0 && prop.is_none());
    if missing {
        return Err(status::CRYPT_E_NOT_FOUND);
    }
    Ok(Enhanced { ext, prop })
}

/// `szOID_KEY_USAGE`, 2.5.29.15, as `CERT_EXTENSION.pszObjId` has it.
pub const KEY_USAGE_DOTTED: &[u8] = b"2.5.29.15";

/// The key usage extension value's bits (its `BIT STRING`'s octets,
/// without the unused-bit count), or `CRYPT_E_ASN1_BADTAG` (inferred).
pub fn key_usage_bits(value: &[u8]) -> Result<&[u8], u32> {
    let t = Tlv::whole(value).map_err(|_| status::CRYPT_E_ASN1_BADTAG)?;
    asn1::bit_string(t).map(|(_, b)| b).map_err(|_| status::CRYPT_E_ASN1_BADTAG)
}

/// `CertGetIntendedKeyUsage`'s buffer (Learn): up to `out.len()` bytes of
/// `bits`, the rest zeroed; `None` zeroes it all.
pub fn fill_intended(bits: Option<&[u8]>, out: &mut [u8]) {
    out.fill(0);
    if let Some(b) = bits {
        let n = b.len().min(out.len());
        out[..n].copy_from_slice(&b[..n]);
    }
}
