//! `CryptVerifyMessageSignature`'s check (D954): a PKCS #7 / CMS
//! SignedData, one signer of it, the signer's certificate and the content
//! the caller gets back.
//!
//! Learn's rules: the message must be a signed message
//! (`CRYPT_E_UNEXPECTED_MSG_TYPE`), `dwSignerIndex` must name a signer
//! (`CRYPT_E_NO_SIGNER`), and the signer's signature is checked against the
//! certificate's public key (`NTE_BAD_SIGNATURE`, `NTE_BAD_ALGID`). Neither
//! the certificate's chain nor its validity time is looked at.

use crate::asn1::{self, Tlv, tag};
use crate::cert::{Algorithm, Cert, strip};
use crate::crypto::{Crypto, PublicKey};
use crate::name::encode_dotted;
use crate::oid;
use crate::pkcs7::{SignedData, SignerId, SignerInfo, find_in};
use crate::status;
use crate::trust::{check_signer, check_signer_key};

/// `CRYPT_E_UNEXPECTED_MSG_TYPE`.
pub const CRYPT_E_UNEXPECTED_MSG_TYPE: u32 = 0x8009_100A;
/// `CRYPT_E_NO_SIGNER`.
pub const CRYPT_E_NO_SIGNER: u32 = 0x8009_200E;
/// `CRYPT_E_ASN1_EOD`.
pub const CRYPT_E_ASN1_EOD: u32 = 0x8009_3102;

/// A decoded message and the signer `dwSignerIndex` names.
#[derive(Clone, Copy, Debug)]
pub struct Message<'a> {
    pub sd: SignedData<'a>,
    pub signer: SignerInfo<'a>,
}

/// The error of a blob that is not a DER `ContentInfo`: the end of the
/// data before an element ends is `CRYPT_E_ASN1_EOD`, anything else
/// `CRYPT_E_ASN1_BADTAG` (inferred, D954 rule 2).
fn decode_error(blob: &[u8]) -> u32 {
    // A header that names more bytes than the blob holds, or no header.
    let short = match Tlv::first(blob) {
        Ok(_) => false,
        Err(_) => blob.len() < 2 || declared_len(blob).is_none_or(|n| n > blob.len()),
    };
    if short { CRYPT_E_ASN1_EOD } else { status::CRYPT_E_ASN1_BADTAG }
}

/// The whole length (header and value) the first element's header names,
/// `None` if the header itself is cut or not DER.
fn declared_len(b: &[u8]) -> Option<usize> {
    let first = *b.get(1)?;
    if first < 0x80 {
        return Some(2 + first as usize);
    }
    let n = (first & 0x7F) as usize;
    if n == 0 || n > 4 {
        return None;
    }
    let len = b.get(2..2 + n)?.iter().fold(0usize, |a, &x| (a << 8) | x as usize);
    Some(2 + n + len)
}

/// A `ContentInfo` decoded: a SignedData, or the type of another content.
#[derive(Clone, Copy, Debug)]
pub enum Decoded<'a> {
    Signed(SignedData<'a>),
    /// The content type's OID (content octets) of a message that is not
    /// signed.
    Other(&'a [u8]),
}

impl Decoded<'_> {
    /// Whether an [`Other`](Self::Other) type is one of PKCS #7's own
    /// (1.2.840.113549.1.7.1 to .6: data, signed, enveloped,
    /// signed-and-enveloped, digested, encrypted), which Windows decodes and
    /// minwine does not (`limit crypt32-msg-decode`, D1015).
    pub fn is_pkcs7_type(oid: &[u8]) -> bool {
        oid.len() == oid::SIGNED_DATA.len()
            && oid[..oid.len() - 1] == oid::SIGNED_DATA[..oid.len() - 1]
            && (1..=6).contains(&oid[oid.len() - 1])
    }
}

/// Decode the `ContentInfo` at the start of `blob` (D954 rule 2, D1015).
/// Bytes after it are ignored, as a `WIN_CERTIFICATE`'s alignment padding
/// is (inferred). Not a DER `ContentInfo`: `CRYPT_E_ASN1_EOD` or
/// `CRYPT_E_ASN1_BADTAG` ([`decode_error`]); a SignedData that does not
/// parse: `CRYPT_E_ASN1_BADTAG`.
pub fn decode_content_info(blob: &[u8]) -> Result<Decoded<'_>, u32> {
    let ci = match Tlv::first(blob) {
        Ok(t) if t.tag == tag::SEQUENCE => t,
        Ok(_) => return Err(status::CRYPT_E_ASN1_BADTAG),
        Err(_) => return Err(decode_error(blob)),
    };
    let mut c = ci.children();
    let ty = c.next_tlv().and_then(asn1::oid).map_err(|_| status::CRYPT_E_ASN1_BADTAG)?;
    if ty != oid::SIGNED_DATA {
        return Ok(Decoded::Other(ty));
    }
    SignedData::parse(blob).map(Decoded::Signed).map_err(|_| status::CRYPT_E_ASN1_BADTAG)
}

/// Decode `blob` and take signer `index`. A `ContentInfo` of another type
/// is not a signed message (`CRYPT_E_UNEXPECTED_MSG_TYPE`).
pub fn decode(blob: &[u8], index: u32) -> Result<Message<'_>, u32> {
    let sd = match decode_content_info(blob)? {
        Decoded::Signed(sd) => sd,
        Decoded::Other(_) => return Err(CRYPT_E_UNEXPECTED_MSG_TYPE),
    };
    let signer = sd.signer(index as usize).ok_or(CRYPT_E_NO_SIGNER)?;
    Ok(Message { sd, signer })
}

/// The content the caller gets (`CMSG_CONTENT_PARAM`, Learn: "If the inner
/// type is not data, the encoded BLOB that requires further decoding is
/// returned"): an OCTET STRING's octets (the `data` type, and every CMS
/// `eContent`), else the content element's whole encoding (PKCS #7's other
/// types, such as Authenticode's `SpcIndirectDataContent`, D954 rule 4,
/// D1027). Empty when the message carries no content.
pub fn content_of<'a>(sd: &SignedData<'a>) -> &'a [u8] {
    match sd.content {
        Some(t) if t.tag == tag::OCTET_STRING => t.value,
        Some(t) => t.raw,
        None => &[],
    }
}

/// The index of `sd`'s signer that `issuer` (a `Name`'s encoding) and
/// `serial` (big-endian) name (`CMSG_CTRL_VERIFY_SIGNATURE`'s `CERT_INFO`,
/// D1027): the issuer compared byte for byte, the serial as an integer
/// (leading zero octets ignored, inferred as for
/// `CertFindCertificateInStore`, D739 §3).
pub fn signer_index(sd: &SignedData<'_>, issuer: &[u8], serial: &[u8]) -> Option<usize> {
    sd.signers().position(|s| {
        matches!(s, Ok(SignerInfo { sid: SignerId::IssuerSerial { issuer: i, serial: n }, .. })
            if i == issuer && strip(n) == strip(serial))
    })
}

/// The key of a `CERT_PUBLIC_KEY_INFO` (D1027): its algorithm's dotted OID
/// (`buf` holds the encoded one), the parameters' encoding, and the key bit
/// string's unused bits and octets. `None` for a malformed OID or a key
/// minwine does not verify with.
pub fn key_of_info<'b>(
    dotted: &[u8],
    buf: &'b mut [u8; 64],
    params: &'b [u8],
    unused_bits: u32,
    key: &'b [u8],
) -> Option<PublicKey<'b>> {
    let oid = encode_dotted(dotted, buf)?;
    let unused = u8::try_from(unused_bits).ok()?;
    PublicKey::from_parts(&Algorithm { oid, params }, unused, key)
}

impl<'a> Message<'a> {
    /// The content the caller gets (`CMSG_CONTENT_PARAM`): [`content_of`].
    pub fn content(&self) -> &'a [u8] {
        content_of(&self.sd)
    }

    /// The certificate of the message the signer names, `None` if it holds
    /// none (`CertGetSubjectCertificateFromStore` on the message's store).
    pub fn signer_cert(&self) -> Option<Cert<'a>> {
        find_in(self.sd.certificates(), self.signer.sid)
    }

    /// The index of [`signer_cert`](Self::signer_cert) among the message's
    /// certificates (as `CMSG_CERT_PARAM` counts them).
    pub fn signer_cert_index(&self) -> Option<usize> {
        let found = self.signer_cert()?;
        self.sd.certificate_encodings().position(|e| e.as_ptr() == found.raw.as_ptr())
    }

    /// The issuer and the serial (big-endian, as encoded) the signer is
    /// identified by; a key-identifier signer has neither.
    pub fn issuer_serial(&self) -> Option<(&'a [u8], &'a [u8])> {
        match self.signer.sid {
            SignerId::IssuerSerial { issuer, serial } => Some((issuer, serial)),
            SignerId::KeyId(_) => None,
        }
    }

    /// Check the signer's signature with `cert`'s key: the message digest
    /// attribute against the content's digest, then the signature over the
    /// signed attributes (or over the content without them).
    /// `CRYPT_E_HASH_VALUE` for a wrong digest, `NTE_BAD_SIGNATURE` for a
    /// wrong signature, `NTE_BAD_ALGID` for an algorithm minwine does not
    /// verify. The content-type attribute is not compared (D954 rule 3).
    pub fn verify(&self, crypto: &mut impl Crypto, cert: &Cert<'_>) -> Result<(), u32> {
        check_signer(crypto, &self.signer, cert, self.sd.content_bytes(), None)
    }

    /// [`verify`](Self::verify) with the signer's key itself
    /// (`CryptMsgControl`'s verification, D1027; `None` is a key minwine
    /// does not verify with, `NTE_BAD_ALGID`).
    pub fn verify_key(&self, crypto: &mut impl Crypto, key: Option<PublicKey<'_>>) -> Result<(), u32> {
        check_signer_key(crypto, &self.signer, key, self.sd.content_bytes(), None)
    }
}

/// What the size protocol of an output buffer says to do (Learn's
/// `pbDecoded`/`pcbDecoded`, `pvStructInfo`/`pcbStructInfo`): the caller's
/// `*pcb` was `have`, a buffer was passed or not, and `need` bytes are to
/// be given. `*pcb` becomes `need` in every case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Give {
    /// No buffer: the size only, success.
    SizeOnly,
    /// The buffer holds it: write the bytes, success.
    Write,
    /// The buffer is short: `ERROR_MORE_DATA`, nothing written.
    MoreData,
}

/// The [`Give`] for `have`, a buffer or not, and `need`.
pub fn give(have: u32, buffer: bool, need: usize) -> Give {
    if !buffer {
        Give::SizeOnly
    } else if (have as usize) < need {
        Give::MoreData
    } else {
        Give::Write
    }
}
