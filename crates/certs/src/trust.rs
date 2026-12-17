//! `WinVerifyTrust`'s verdict for a PE file under
//! `WINTRUST_ACTION_GENERIC_VERIFY_V2` (D739 §4).

use crate::asn1::{self, Tlv};
use crate::cert::Cert;
use crate::chain::{self, Want};
use crate::crypto::{Crypto, HashAlg, Hasher, verify_data};
use crate::oid;
use crate::pe::{Image, PeError};
use crate::pkcs7::{IndirectData, SignedData, SignerInfo, TstInfo, find_in};
use crate::roots::Anchor;
use crate::status;

/// The provider flags and time the verdict depends on.
#[derive(Clone, Copy, Debug)]
pub struct Policy {
    /// The current time, seconds since 1970.
    pub now: i64,
    /// `WTD_HASH_ONLY_FLAG`.
    pub hash_only: bool,
    /// `WTD_NO_POLICY_USAGE_FLAG`.
    pub no_usage: bool,
    /// `WTD_LIFETIME_SIGNING_FLAG`.
    pub lifetime: bool,
}

pub const WTD_NO_POLICY_USAGE_FLAG: u32 = 0x4;
pub const WTD_HASH_ONLY_FLAG: u32 = 0x200;
pub const WTD_LIFETIME_SIGNING_FLAG: u32 = 0x800;

impl Policy {
    /// The policy of `dwProvFlags` at `now`.
    pub fn of_flags(flags: u32, now: i64) -> Policy {
        Policy {
            now,
            hash_only: flags & WTD_HASH_ONLY_FLAG != 0,
            no_usage: flags & WTD_NO_POLICY_USAGE_FLAG != 0,
            lifetime: flags & WTD_LIFETIME_SIGNING_FLAG != 0,
        }
    }
}

/// `WinVerifyTrust`'s result and the last error it leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub result: u32,
    pub last_error: u32,
}

impl Verdict {
    pub const fn of(result: u32) -> Verdict {
        Verdict { result, last_error: result }
    }

    /// `TRUST_E_NOSIGNATURE` with `last_error` (the Learn sample's pairs).
    pub const fn no_signature(last_error: u32) -> Verdict {
        Verdict { result: status::TRUST_E_NOSIGNATURE, last_error }
    }
}

/// The verdict for the file whose bytes are `file`, with `anchors` the
/// trusted roots.
pub fn verify_file<'a>(crypto: &mut impl Crypto, file: &'a [u8], anchors: &[Anchor<'a>], policy: &Policy) -> Verdict {
    let image = match Image::parse(file) {
        Ok(i) => i,
        Err(PeError::NotPe) => return Verdict::no_signature(status::TRUST_E_SUBJECT_FORM_UNKNOWN),
        Err(PeError::Unsigned | PeError::BadTable) => return Verdict::no_signature(status::TRUST_E_NOSIGNATURE),
    };
    match verify_image(crypto, &image, anchors, policy) {
        Ok(()) => Verdict::of(status::ERROR_SUCCESS),
        Err(e) => Verdict::of(e),
    }
}

/// The signature's parts, checked for shape (step 3).
struct Parsed<'a> {
    sd: SignedData<'a>,
    signer: SignerInfo<'a>,
    indirect: IndirectData<'a>,
}

fn parse<'a>(image: &Image<'a>) -> Result<Parsed<'a>, u32> {
    let bad = status::TRUST_E_NOSIGNATURE;
    let sd = SignedData::parse(image.signature).map_err(|_| bad)?;
    if sd.content_type != oid::SPC_INDIRECT_DATA || sd.signer_count() != 1 {
        return Err(bad);
    }
    let signer = sd.signer(0).ok_or(bad)?;
    let indirect = IndirectData::parse(sd.content.ok_or(bad)?).map_err(|_| bad)?;
    if indirect.data_type != oid::SPC_PE_IMAGE_DATA {
        return Err(bad);
    }
    Ok(Parsed { sd, signer, indirect })
}

fn verify_image<'a>(
    crypto: &mut impl Crypto,
    image: &Image<'a>,
    anchors: &[Anchor<'a>],
    policy: &Policy,
) -> Result<(), u32> {
    let p = parse(image)?;
    // Step 4: the PE digest.
    let alg = HashAlg::from_oid(p.indirect.digest_algorithm.oid).ok_or(status::NTE_BAD_ALGID)?;
    let mut h = crypto.hasher(alg).ok_or(status::NTE_BAD_ALGID)?;
    let whole = image.digest(&mut h);
    let d = h.finish();
    if !whole || d.as_bytes() != p.indirect.digest {
        return Err(status::TRUST_E_BAD_DIGEST);
    }
    // Step 5: the signer.
    let signer_cert = p.sd.find_cert(p.signer.sid).ok_or(status::TRUST_E_NO_SIGNER_CERT)?;
    check_signer(crypto, &p.signer, &signer_cert, p.sd.content_bytes(), Some(oid::SPC_INDIRECT_DATA))?;
    if policy.hash_only {
        return Ok(());
    }
    // Step 6: the timestamp.
    let stamp = timestamp(crypto, &p.sd, &p.signer, anchors, policy)?;
    // Step 7: the chain.
    let lifetime = policy.lifetime || signer_cert.names_usage(oid::LIFETIME_SIGNING);
    let time = match stamp {
        Some(t) if !lifetime => t,
        _ => policy.now,
    };
    let purpose = (!policy.no_usage).then_some(oid::CODE_SIGNING);
    match chain::verify(crypto, &signer_cert, p.sd.certificates(), anchors, Want { time, purpose }) {
        status::ERROR_SUCCESS => Ok(()),
        e => Err(e),
    }
}

/// What `WinVerifyTrust`'s `WTD_STATEACTION_VERIFY` keeps for the
/// `WTHelper*` functions (D954): the signature's signer and the chain of
/// its certificate, built at the time the verdict checks it at.
#[derive(Clone, Copy, Debug)]
pub struct Provider<'a> {
    pub sd: SignedData<'a>,
    pub signer: SignerInfo<'a>,
    /// When the chain is checked, seconds since 1970: the timestamp's time,
    /// else now (as [`verify_file`]'s step 7).
    pub time: i64,
    /// The signer's certificate first, the root (when one is reached) last.
    pub chain: chain::Built<'a>,
    /// The signer's timestamp, if it has one whose signer certificate is
    /// found: `WTHelperGetProvSignerFromChain`'s countersigner 0.
    pub stamp: Option<Stamp<'a>>,
}

/// A timestamp's signer as WinTrust shows it (D954): an RFC 3161 token's
/// signer, or a PKCS #9 countersignature, with its time and the chain of
/// its certificate built at that time for time stamping.
#[derive(Clone, Copy, Debug)]
pub struct Stamp<'a> {
    pub signer: SignerInfo<'a>,
    /// The time it states, seconds since 1970.
    pub time: i64,
    pub chain: chain::Built<'a>,
}

/// The [`Stamp`] of `signer`, parsed but not checked (the verdict checks
/// it): `None` without a timestamp, or one whose parts do not parse.
fn stamp<'a>(
    crypto: &mut impl Crypto,
    sd: &SignedData<'a>,
    signer: &SignerInfo<'a>,
    anchors: &[Anchor<'a>],
    policy: &Policy,
) -> Option<Stamp<'a>> {
    let want = |time| Want { time, purpose: (!policy.no_usage).then_some(oid::TIME_STAMPING) };
    if let Some(a) = signer.unsigned_attr(oid::RFC3161_COUNTER_SIGN) {
        let token = SignedData::parse(a.value().ok()?.raw).ok()?;
        let tst = TstInfo::parse(token.content_bytes()).ok()?;
        let ts = token.signer(0)?;
        let bag = token.certificates().chain(sd.certificates());
        let tsa = find_in(bag.clone(), ts.sid)?;
        let chain = chain::build(crypto, &tsa, bag, anchors, want(tst.time));
        return Some(Stamp { signer: ts, time: tst.time, chain });
    }
    let a = signer.unsigned_attr(oid::COUNTER_SIGNATURE)?;
    let cs = SignerInfo::parse(a.value().ok()?).ok()?;
    let tsa = sd.find_cert(cs.sid)?;
    let time = cs.signed_attr(oid::SIGNING_TIME).and_then(|a| a.value().ok()).and_then(|v| asn1::time(v).ok())?;
    let chain = chain::build(crypto, &tsa, sd.certificates(), anchors, want(time));
    Some(Stamp { signer: cs, time, chain })
}

/// The [`Provider`] view of `image`'s signature, `None` when it has no
/// signature of the shape [`verify_file`] checks or no signer certificate.
pub fn provider<'a>(
    crypto: &mut impl Crypto,
    image: &Image<'a>,
    anchors: &[Anchor<'a>],
    policy: &Policy,
) -> Option<Provider<'a>> {
    let p = parse(image).ok()?;
    let signer_cert = p.sd.find_cert(p.signer.sid)?;
    let checked = timestamp(crypto, &p.sd, &p.signer, anchors, policy).ok().flatten();
    let lifetime = policy.lifetime || signer_cert.names_usage(oid::LIFETIME_SIGNING);
    let time = match checked {
        Some(t) if !lifetime => t,
        _ => policy.now,
    };
    let purpose = (!policy.no_usage).then_some(oid::CODE_SIGNING);
    let chain = chain::build(crypto, &signer_cert, p.sd.certificates(), anchors, Want { time, purpose });
    let stamp = stamp(crypto, &p.sd, &p.signer, anchors, policy);
    Some(Provider { sd: p.sd, signer: p.signer, time, chain, stamp })
}

/// A signer's signed attributes (content type, message digest of
/// `content`) and signature over them; without signed attributes, the
/// signature over `content` itself.
pub(crate) fn check_signer(
    crypto: &mut impl Crypto,
    signer: &SignerInfo<'_>,
    cert: &Cert<'_>,
    content: &[u8],
    content_type: Option<&[u8]>,
) -> Result<(), u32> {
    let alg = HashAlg::from_oid(signer.digest_algorithm.oid).ok_or(status::NTE_BAD_ALGID)?;
    let Some(attrs) = signer.signed_attrs else {
        return verify_data(crypto, cert, &signer.signature_algorithm, Some(alg), &[content], signer.signature);
    };
    if let Some(ct) = content_type {
        let got = signer.signed_attr(oid::CONTENT_TYPE).and_then(|a| a.value().ok()).and_then(|v| asn1::oid(v).ok());
        if got != Some(ct) {
            return Err(status::CRYPT_E_HASH_VALUE);
        }
    }
    let want = crypto.digest(alg, &[content]).ok_or(status::NTE_BAD_ALGID)?;
    let md = signer
        .signed_attr(oid::MESSAGE_DIGEST)
        .and_then(|a| a.value().ok())
        .and_then(|v| v.expect(asn1::tag::OCTET_STRING).ok())
        .ok_or(status::CRYPT_E_HASH_VALUE)?;
    if md.value != want.as_bytes() {
        return Err(status::CRYPT_E_HASH_VALUE);
    }
    // The signature covers the attributes' DER as a SET OF (RFC 5652 §5.4).
    let set_tag = [asn1::tag::SET];
    verify_data(crypto, cert, &signer.signature_algorithm, Some(alg), &[&set_tag, &attrs.raw[1..]], signer.signature)
}

/// The signer's timestamp time, if it has a timestamp; a timestamp that
/// does not verify is `TRUST_E_TIME_STAMP`.
fn timestamp<'a>(
    crypto: &mut impl Crypto,
    sd: &SignedData<'a>,
    signer: &SignerInfo<'a>,
    anchors: &[Anchor<'a>],
    policy: &Policy,
) -> Result<Option<i64>, u32> {
    let bad = status::TRUST_E_TIME_STAMP;
    let want = |time| Want { time, purpose: (!policy.no_usage).then_some(oid::TIME_STAMPING) };
    if let Some(a) = signer.unsigned_attr(oid::RFC3161_COUNTER_SIGN) {
        let token = SignedData::parse(a.value().map_err(|_| bad)?.raw).map_err(|_| bad)?;
        if token.content_type != oid::TST_INFO {
            return Err(bad);
        }
        let tst = TstInfo::parse(token.content_bytes()).map_err(|_| bad)?;
        let ts = token.signer(0).ok_or(bad)?;
        let tsa = find_in(token.certificates().chain(sd.certificates()), ts.sid).ok_or(bad)?;
        check_signer(crypto, &ts, &tsa, token.content_bytes(), Some(oid::TST_INFO)).map_err(|_| bad)?;
        let ialg = HashAlg::from_oid(tst.imprint_algorithm.oid).ok_or(bad)?;
        let imprint = crypto.digest(ialg, &[signer.signature]).ok_or(bad)?;
        if imprint.as_bytes() != tst.imprint {
            return Err(bad);
        }
        let bag = token.certificates().chain(sd.certificates());
        if chain::verify(crypto, &tsa, bag, anchors, want(tst.time)) != status::ERROR_SUCCESS {
            return Err(bad);
        }
        return Ok(Some(tst.time));
    }
    if let Some(a) = signer.unsigned_attr(oid::COUNTER_SIGNATURE) {
        let cs = SignerInfo::parse(a.value().map_err(|_| bad)?).map_err(|_| bad)?;
        let tsa = sd.find_cert(cs.sid).ok_or(bad)?;
        check_signer(crypto, &cs, &tsa, signer.signature, None).map_err(|_| bad)?;
        let time = cs
            .signed_attr(oid::SIGNING_TIME)
            .and_then(|a| a.value().ok())
            .and_then(|v| asn1::time(v).ok())
            .ok_or(bad)?;
        if chain::verify(crypto, &tsa, sd.certificates(), anchors, want(time)) != status::ERROR_SUCCESS {
            return Err(bad);
        }
        return Ok(Some(time));
    }
    Ok(None)
}

/// The anchor of a root store `Blob` value, if it holds a certificate.
pub fn store_anchor(blob: &[u8]) -> Option<Anchor<'_>> {
    let (der, usage) = crate::roots::store_element(blob)?;
    let cert = Cert::parse_tlv(Tlv::first(der).ok()?).ok()?;
    let usages = match usage {
        Some(u) if crate::roots::usage_list_ok(u) => crate::roots::Usages::Encoded(u),
        Some(_) => return None,
        None => crate::roots::Usages::All,
    };
    Some(Anchor { cert, usages })
}
