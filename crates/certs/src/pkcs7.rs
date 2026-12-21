//! PKCS #7 / CMS SignedData (RFC 2315, RFC 5652) as borrowed spans.

use crate::asn1::{self, Children, Malformed, Result, Tlv, tag};
use crate::cert::{Algorithm, Cert};
use crate::oid;

/// A SignedData.
#[derive(Clone, Copy, Debug)]
pub struct SignedData<'a> {
    /// The `ContentInfo`'s encoding (what `CMSG_CONTENT_PARAM`-style
    /// callers would see; kept for the message).
    pub raw: &'a [u8],
    pub version: u64,
    /// `encapContentInfo.eContentType`.
    pub content_type: &'a [u8],
    /// The content element inside `[0] EXPLICIT` (a SEQUENCE in PKCS #7
    /// v1.5 Authenticode, an OCTET STRING in CMS), if present.
    pub content: Option<Tlv<'a>>,
    /// `certificates`' content (the certificate choices, concatenated).
    certs: &'a [u8],
    /// `signerInfos`' content.
    signers: &'a [u8],
}

impl<'a> SignedData<'a> {
    /// A `ContentInfo` of type signedData at the start of `bytes`
    /// (trailing bytes ignored, as a `WIN_CERTIFICATE`'s padding is).
    pub fn parse(bytes: &'a [u8]) -> Result<SignedData<'a>> {
        let ci = Tlv::first(bytes)?.expect(tag::SEQUENCE)?;
        let mut c = ci.children();
        if asn1::oid(c.next_tlv()?)? != oid::SIGNED_DATA {
            return Err(Malformed);
        }
        let explicit = c.expect(tag::context(0))?;
        c.end()?;
        let sd = Tlv::whole(explicit.value)?.expect(tag::SEQUENCE)?;
        let mut f = sd.children();
        let version = asn1::small_uint(f.next_tlv()?)?;
        let digests = f.expect(tag::SET)?;
        for d in digests.children() {
            Algorithm::parse(d?)?;
        }
        let mut eci = f.expect(tag::SEQUENCE)?.children();
        let content_type = asn1::oid(eci.next_tlv()?)?;
        let content = match eci.optional(tag::context(0))? {
            Some(e) => Some(Tlv::whole(e.value)?),
            None => None,
        };
        eci.end()?;
        let certs = f.optional(tag::context(0))?.map_or(&[][..], |t| t.value);
        f.optional(tag::context(1))?;
        let signers = f.expect(tag::SET)?.value;
        f.end()?;
        let s = SignedData { raw: ci.raw, version, content_type, content, certs, signers };
        for t in Children::new(certs) {
            t?;
        }
        for si in s.signers() {
            si?;
        }
        Ok(s)
    }

    /// The bytes the content's digest covers: the value octets of the
    /// content element (PKCS #7 §9.3: without its tag and length; for CMS
    /// the OCTET STRING's octets).
    pub fn content_bytes(&self) -> &'a [u8] {
        self.content.map_or(&[], |c| c.value)
    }

    /// The certificates (other certificate choices are skipped; a
    /// certificate that does not parse is skipped too).
    pub fn certificates(&self) -> impl Iterator<Item = Cert<'a>> + Clone + use<'a> {
        Children::new(self.certs)
            .filter_map(|t| t.ok())
            .filter(|t| t.tag == tag::SEQUENCE)
            .filter_map(|t| Cert::parse_tlv(t).ok())
    }

    /// Every certificate choice's encoding, in order (for `CMSG_CERT_PARAM`).
    pub fn certificate_encodings(&self) -> impl Iterator<Item = &'a [u8]> + Clone + use<'a> {
        Children::new(self.certs).filter_map(|t| t.ok()).filter(|t| t.tag == tag::SEQUENCE).map(|t| t.raw)
    }

    pub fn signers(&self) -> impl Iterator<Item = Result<SignerInfo<'a>>> + use<'a> {
        Children::new(self.signers).map(|t| SignerInfo::parse(t?))
    }

    pub fn signer(&self, i: usize) -> Option<SignerInfo<'a>> {
        self.signers().nth(i).and_then(|s| s.ok())
    }

    pub fn signer_count(&self) -> usize {
        self.signers().count()
    }

    /// The certificate `sid` names.
    pub fn find_cert(&self, sid: SignerId<'_>) -> Option<Cert<'a>> {
        find_in(self.certificates(), sid)
    }
}

/// The first certificate of `certs` that `sid` names.
pub fn find_in<'a>(mut certs: impl Iterator<Item = Cert<'a>>, sid: SignerId<'_>) -> Option<Cert<'a>> {
    certs.find(|c| match sid {
        SignerId::IssuerSerial { issuer, serial } => c.issuer == issuer && c.serial_is(serial),
        SignerId::KeyId(k) => c.subject_key_id() == Some(k),
    })
}

/// A signer's identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignerId<'a> {
    /// `IssuerAndSerialNumber`: the issuer `Name`'s encoding and the
    /// serial's content octets.
    IssuerSerial { issuer: &'a [u8], serial: &'a [u8] },
    /// `[0] SubjectKeyIdentifier`.
    KeyId(&'a [u8]),
}

/// One attribute: its type and its values' encodings.
#[derive(Clone, Copy, Debug)]
pub struct Attribute<'a> {
    pub oid: &'a [u8],
    /// The `SET OF` values' content.
    pub values: &'a [u8],
}

impl<'a> Attribute<'a> {
    pub fn values(&self) -> impl Iterator<Item = Tlv<'a>> + use<'a> {
        Children::new(self.values).filter_map(|t| t.ok())
    }

    /// The single value.
    pub fn value(&self) -> Result<Tlv<'a>> {
        let mut v = Children::new(self.values);
        let t = v.next_tlv()?;
        v.end()?;
        Ok(t)
    }
}

/// The attributes of a `[0]`/`[1] IMPLICIT SET OF Attribute` content.
pub fn attributes(set: &[u8]) -> impl Iterator<Item = Attribute<'_>> + Clone {
    Children::new(set).filter_map(|t| t.ok()).filter_map(|t| {
        let mut c = t.expect(tag::SEQUENCE).ok()?.children();
        let oid = asn1::oid(c.next_tlv().ok()?).ok()?;
        let values = c.expect(tag::SET).ok()?.value;
        c.end().ok()?;
        Some(Attribute { oid, values })
    })
}

/// A SignerInfo.
#[derive(Clone, Copy, Debug)]
pub struct SignerInfo<'a> {
    pub raw: &'a [u8],
    pub version: u64,
    pub sid: SignerId<'a>,
    pub digest_algorithm: Algorithm<'a>,
    /// The `[0] IMPLICIT` signed attributes element, if present.
    pub signed_attrs: Option<Tlv<'a>>,
    pub signature_algorithm: Algorithm<'a>,
    pub signature: &'a [u8],
    /// The `[1] IMPLICIT` unsigned attributes' content (empty if absent).
    pub unsigned_attrs: &'a [u8],
    pub has_unsigned: bool,
}

impl<'a> SignerInfo<'a> {
    pub fn parse(t: Tlv<'a>) -> Result<SignerInfo<'a>> {
        let mut c = t.expect(tag::SEQUENCE)?.children();
        let version = asn1::small_uint(c.next_tlv()?)?;
        let sid_t = c.next_tlv()?;
        let sid = match sid_t.tag {
            tag::SEQUENCE => {
                let mut s = sid_t.children();
                let issuer = s.expect(tag::SEQUENCE)?.raw;
                let serial = s.expect(tag::INTEGER)?.value;
                s.end()?;
                SignerId::IssuerSerial { issuer, serial }
            }
            0x80 => SignerId::KeyId(sid_t.value),
            _ => return Err(Malformed),
        };
        let digest_algorithm = Algorithm::parse(c.next_tlv()?)?;
        let signed_attrs = c.optional(tag::context(0))?;
        let signature_algorithm = Algorithm::parse(c.next_tlv()?)?;
        let signature = c.expect(tag::OCTET_STRING)?.value;
        let unsigned = c.optional(tag::context(1))?;
        c.end()?;
        if let Some(a) = signed_attrs {
            for x in a.children() {
                let mut ac = x?.expect(tag::SEQUENCE)?.children();
                asn1::oid(ac.next_tlv()?)?;
                ac.expect(tag::SET)?;
                ac.end()?;
            }
        }
        Ok(SignerInfo {
            raw: t.raw,
            version,
            sid,
            digest_algorithm,
            signed_attrs,
            signature_algorithm,
            signature,
            unsigned_attrs: unsigned.map_or(&[], |u| u.value),
            has_unsigned: unsigned.is_some(),
        })
    }

    pub fn signed(&self) -> impl Iterator<Item = Attribute<'a>> + Clone + use<'a> {
        attributes(self.signed_attrs.map_or(&[], |t| t.value))
    }

    pub fn unsigned(&self) -> impl Iterator<Item = Attribute<'a>> + Clone + use<'a> {
        attributes(self.unsigned_attrs)
    }

    pub fn signed_attr(&self, oid: &[u8]) -> Option<Attribute<'a>> {
        self.signed().find(|a| a.oid == oid)
    }

    pub fn unsigned_attr(&self, oid: &[u8]) -> Option<Attribute<'a>> {
        self.unsigned().find(|a| a.oid == oid)
    }
}

/// `SpcIndirectDataContent` (Authenticode): the data type and the
/// digest's algorithm and value.
#[derive(Clone, Copy, Debug)]
pub struct IndirectData<'a> {
    pub data_type: &'a [u8],
    /// The data's optional value, its whole encoding (empty when absent;
    /// `SpcPeImageData` for a PE, D1027).
    pub data_value: &'a [u8],
    pub digest_algorithm: Algorithm<'a>,
    pub digest: &'a [u8],
}

impl<'a> IndirectData<'a> {
    pub fn parse(content: Tlv<'a>) -> Result<IndirectData<'a>> {
        let mut c = content.expect(tag::SEQUENCE)?.children();
        let mut data = c.expect(tag::SEQUENCE)?.children();
        let data_type = asn1::oid(data.next_tlv()?)?;
        let data_value = match data.next() {
            Some(v) => v?.raw,
            None => &[],
        };
        let mut info = c.expect(tag::SEQUENCE)?.children();
        let digest_algorithm = Algorithm::parse(info.next_tlv()?)?;
        let digest = info.expect(tag::OCTET_STRING)?.value;
        info.end()?;
        c.end()?;
        Ok(IndirectData { data_type, data_value, digest_algorithm, digest })
    }
}

/// RFC 3161's `TSTInfo`: the imprint and the time.
#[derive(Clone, Copy, Debug)]
pub struct TstInfo<'a> {
    pub imprint_algorithm: Algorithm<'a>,
    pub imprint: &'a [u8],
    /// `genTime`, seconds since 1970.
    pub time: i64,
}

impl<'a> TstInfo<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<TstInfo<'a>> {
        let mut c = Tlv::whole(bytes)?.expect(tag::SEQUENCE)?.children();
        if asn1::small_uint(c.next_tlv()?)? != 1 {
            return Err(Malformed);
        }
        asn1::oid(c.next_tlv()?)?;
        let mut mi = c.expect(tag::SEQUENCE)?.children();
        let imprint_algorithm = Algorithm::parse(mi.next_tlv()?)?;
        let imprint = mi.expect(tag::OCTET_STRING)?.value;
        mi.end()?;
        c.expect(tag::INTEGER)?;
        let time = asn1::time(c.expect(tag::GENERALIZED_TIME)?)?;
        Ok(TstInfo { imprint_algorithm, imprint, time })
    }
}
