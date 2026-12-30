//! An X.509 certificate (RFC 5280) as borrowed spans of its encoding.

use crate::asn1::{self, Children, Malformed, Result, Tlv, tag};
use crate::oid;

/// `AlgorithmIdentifier`: the OID's content octets and the parameters'
/// encoding (empty when absent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Algorithm<'a> {
    pub oid: &'a [u8],
    pub params: &'a [u8],
}

impl<'a> Algorithm<'a> {
    pub fn parse(t: Tlv<'a>) -> Result<Algorithm<'a>> {
        let mut c = t.expect(tag::SEQUENCE)?.children();
        let oid = asn1::oid(c.next_tlv()?)?;
        let params = match c.next() {
            Some(p) => p?.raw,
            None => &[],
        };
        c.end()?;
        Ok(Algorithm { oid, params })
    }
}

/// One extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extension<'a> {
    pub oid: &'a [u8],
    pub critical: bool,
    /// The `extnValue` OCTET STRING's content (the extension's encoding).
    pub value: &'a [u8],
}

/// A certificate.
#[derive(Clone, Copy, Debug)]
pub struct Cert<'a> {
    /// The whole encoding.
    pub raw: &'a [u8],
    /// `tbsCertificate`'s encoding, what the signature covers.
    pub tbs: &'a [u8],
    /// `version` as stored (0 for v1, 2 for v3).
    pub version: u32,
    /// `serialNumber`'s content octets (big-endian, as encoded).
    pub serial: &'a [u8],
    pub signature_algorithm: Algorithm<'a>,
    /// The `Name` encodings.
    pub issuer: &'a [u8],
    pub subject: &'a [u8],
    /// Seconds since 1970.
    pub not_before: i64,
    pub not_after: i64,
    /// `subjectPublicKeyInfo`'s encoding.
    pub spki: &'a [u8],
    pub key_algorithm: Algorithm<'a>,
    pub key_unused_bits: u8,
    pub key: &'a [u8],
    /// `issuerUniqueID` and `subjectUniqueID` (unused bits, octets).
    pub issuer_uid: Option<(u8, &'a [u8])>,
    pub subject_uid: Option<(u8, &'a [u8])>,
    /// The `Extensions` SEQUENCE's content (empty when absent).
    pub extensions: &'a [u8],
    /// `signatureValue`'s octets.
    pub signature: &'a [u8],
    /// Do the signed part and the certificate name the same signature
    /// algorithm, as RFC 5280 §4.1.1.2 has it? Nothing signs the latter.
    pub names_one_algorithm: bool,
}

impl<'a> Cert<'a> {
    /// The certificate encoded in `bytes` exactly.
    pub fn parse(bytes: &'a [u8]) -> Result<Cert<'a>> {
        Cert::parse_tlv(Tlv::whole(bytes)?)
    }

    pub fn parse_tlv(t: Tlv<'a>) -> Result<Cert<'a>> {
        let mut c = t.expect(tag::SEQUENCE)?.children();
        let tbs = c.expect(tag::SEQUENCE)?;
        let outer_alg = Algorithm::parse(c.next_tlv()?)?;
        let (unused, signature) = asn1::bit_string(c.next_tlv()?)?;
        c.end()?;
        if unused != 0 {
            return Err(Malformed);
        }
        let mut f = tbs.children();
        let version = match f.optional(tag::context(0))? {
            Some(v) => {
                let n = asn1::small_uint(Tlv::whole(v.value)?)?;
                if n > 2 {
                    return Err(Malformed);
                }
                n as u32
            }
            None => 0,
        };
        let serial = f.expect(tag::INTEGER)?.value;
        if serial.is_empty() {
            return Err(Malformed);
        }
        let signature_algorithm = Algorithm::parse(f.next_tlv()?)?;
        if signature_algorithm.oid != outer_alg.oid {
            return Err(Malformed);
        }
        let issuer = f.expect(tag::SEQUENCE)?.raw;
        let mut validity = f.expect(tag::SEQUENCE)?.children();
        let not_before = asn1::time(validity.next_tlv()?)?;
        let not_after = asn1::time(validity.next_tlv()?)?;
        validity.end()?;
        let subject = f.expect(tag::SEQUENCE)?.raw;
        let spki_t = f.expect(tag::SEQUENCE)?;
        let mut k = spki_t.children();
        let key_algorithm = Algorithm::parse(k.next_tlv()?)?;
        let (key_unused_bits, key) = asn1::bit_string(k.next_tlv()?)?;
        k.end()?;
        let uid = |t: Option<Tlv<'a>>| -> Result<Option<(u8, &'a [u8])>> {
            t.map(|t| match t.value.split_first() {
                Some((&u, bits)) if u < 8 => Ok((u, bits)),
                _ => Err(Malformed),
            })
            .transpose()
        };
        let issuer_uid = uid(f.optional(tag::context_primitive(1))?)?;
        let subject_uid = uid(f.optional(tag::context_primitive(2))?)?;
        let extensions = match f.optional(tag::context(3))? {
            Some(e) => Tlv::whole(e.value)?.expect(tag::SEQUENCE)?.value,
            None => &[],
        };
        f.end()?;
        let cert = Cert {
            raw: t.raw,
            tbs: tbs.raw,
            version,
            serial,
            signature_algorithm,
            issuer,
            subject,
            not_before,
            not_after,
            spki: spki_t.raw,
            key_algorithm,
            key_unused_bits,
            key,
            issuer_uid,
            subject_uid,
            extensions,
            signature,
            names_one_algorithm: signature_algorithm == outer_alg,
        };
        for e in cert.extension_list() {
            e?;
        }
        Ok(cert)
    }

    /// The extensions, in order.
    pub fn extension_list(&self) -> impl Iterator<Item = Result<Extension<'a>>> + use<'a> {
        Children::new(self.extensions).map(|e| {
            let mut c = e?.expect(tag::SEQUENCE)?.children();
            let oid = asn1::oid(c.next_tlv()?)?;
            let critical = match c.optional(tag::BOOLEAN)? {
                Some(b) => asn1::boolean(b)?,
                None => false,
            };
            let value = c.expect(tag::OCTET_STRING)?.value;
            c.end()?;
            Ok(Extension { oid, critical, value })
        })
    }

    /// The extension `oid`'s value, if present.
    pub fn extension(&self, oid: &[u8]) -> Option<&'a [u8]> {
        self.extension_list().filter_map(|e| e.ok()).find(|e| e.oid == oid).map(|e| e.value)
    }

    /// The subject key identifier extension's key identifier.
    pub fn subject_key_id(&self) -> Option<&'a [u8]> {
        let v = self.extension(oid::SUBJECT_KEY_ID)?;
        Tlv::whole(v).ok()?.expect(tag::OCTET_STRING).ok().map(|t| t.value)
    }

    /// The authority key identifier extension's `keyIdentifier`.
    pub fn authority_key_id(&self) -> Option<&'a [u8]> {
        let v = self.extension(oid::AUTHORITY_KEY_ID)?;
        let seq = Tlv::whole(v).ok()?.expect(tag::SEQUENCE).ok()?;
        seq.children().filter_map(|t| t.ok()).find(|t| t.tag == tag::context_primitive(0)).map(|t| t.value)
    }

    /// Basic constraints: `(cA, pathLenConstraint)`, `None` when absent;
    /// a malformed extension is an error.
    pub fn basic_constraints(&self) -> Result<Option<(bool, Option<u64>)>> {
        let Some(v) = self.extension(oid::BASIC_CONSTRAINTS) else { return Ok(None) };
        let mut c = Tlv::whole(v)?.expect(tag::SEQUENCE)?.children();
        let ca = match c.optional(tag::BOOLEAN)? {
            Some(b) => asn1::boolean(b)?,
            None => false,
        };
        let len = c.optional(tag::INTEGER)?.map(asn1::small_uint).transpose()?;
        c.end()?;
        Ok(Some((ca, len)))
    }

    /// The extended key usage extension's purposes; `None` when absent
    /// (every usage allowed), `Err` when malformed.
    pub fn ext_key_usage(&self) -> Result<Option<Children<'a>>> {
        let Some(v) = self.extension(oid::EXT_KEY_USAGE) else { return Ok(None) };
        let seq = Tlv::whole(v)?.expect(tag::SEQUENCE)?;
        for p in seq.children() {
            asn1::oid(p?)?;
        }
        Ok(Some(seq.children()))
    }

    /// Whether the certificate's own extended key usage allows `purpose`
    /// (absent: yes).
    pub fn allows(&self, purpose: &[u8]) -> Result<bool> {
        Ok(match self.ext_key_usage()? {
            None => true,
            Some(c) => c.filter_map(|p| p.ok()).any(|p| p.value == purpose),
        })
    }

    /// Whether the extended key usage names `purpose` explicitly.
    pub fn names_usage(&self, purpose: &[u8]) -> bool {
        matches!(self.ext_key_usage(), Ok(Some(c)) if c.filter_map(|p| p.ok()).any(|p| p.value == purpose))
    }

    /// Self-issued: its subject is its issuer.
    pub fn is_self_issued(&self) -> bool {
        self.subject == self.issuer
    }

    /// Valid at `t` (seconds since 1970).
    pub fn valid_at(&self, t: i64) -> bool {
        self.not_before <= t && t <= self.not_after
    }

    /// The serial number compared as an integer with `other`'s content
    /// octets (big-endian), leading zero octets ignored.
    pub fn serial_is(&self, other: &[u8]) -> bool {
        strip(self.serial) == strip(other)
    }
}

/// Leading zero octets removed (keeping one for zero).
pub fn strip(v: &[u8]) -> &[u8] {
    let start = v.iter().position(|&b| b != 0).unwrap_or(v.len().saturating_sub(1));
    &v[start..]
}

/// One `GeneralName` choice of an alternative name extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeneralName<'a> {
    /// `otherName`: the type OID and the `[0] EXPLICIT` value's content.
    Other(&'a [u8], &'a [u8]),
    Rfc822(&'a [u8]),
    Dns(&'a [u8]),
    /// `directoryName`: the Name's encoding.
    Directory(&'a [u8]),
    Uri(&'a [u8]),
    /// Any other choice.
    Unsupported,
}

/// The choices of a `GeneralNames` encoding, malformed entries skipped.
pub fn general_names(v: &[u8]) -> impl Iterator<Item = GeneralName<'_>> {
    let seq = Tlv::whole(v).and_then(|t| t.expect(tag::SEQUENCE)).map(|t| t.value).unwrap_or(&[]);
    Children::new(seq).filter_map(|t| t.ok()).map(|t| match t.tag {
        0xA0 => {
            let mut c = t.children();
            match (c.next_tlv().and_then(asn1::oid), c.expect(tag::context(0))) {
                (Ok(o), Ok(v)) => GeneralName::Other(o, v.value),
                _ => GeneralName::Unsupported,
            }
        }
        0x81 => GeneralName::Rfc822(t.value),
        0x82 => GeneralName::Dns(t.value),
        0xA4 => Tlv::whole(t.value).map(|n| GeneralName::Directory(n.raw)).unwrap_or(GeneralName::Unsupported),
        0x86 => GeneralName::Uri(t.value),
        _ => GeneralName::Unsupported,
    })
}
