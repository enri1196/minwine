//! `WinVerifyTrust`'s verdict for a PE file or a cabinet (D1631) under
//! `WINTRUST_ACTION_GENERIC_VERIFY_V2` (D739 §4).

use crate::asn1::{self, Tlv};
use crate::cabinet::Cabinet;
use crate::cert::{Algorithm, Cert};
use crate::chain::{self, Want};
use crate::crypto::{Crypto, HashAlg, Hasher, PublicKey, signature_kind, verify_key};
use crate::oid;
use crate::pe::{Image, PeError};
use crate::pkcs7::{IndirectData, SignedData, SignerInfo, TstInfo, find_in};
use crate::roots::Anchor;
use crate::status;

/// The provider flags, time and signature settings the verdict depends on.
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
    /// The signature checked (D1015): 0 the primary signature, `n` the
    /// `n`th secondary one ([`secondaries`]), as
    /// `WINTRUST_SIGNATURE_SETTINGS.dwIndex` with `WSS_VERIFY_SPECIFIC`.
    pub index: u32,
    /// `WINTRUST_SIGNATURE_SETTINGS.pCryptoPolicy` (D1015).
    pub strong: Option<Strong>,
}

pub const WTD_NO_POLICY_USAGE_FLAG: u32 = 0x4;
pub const WTD_HASH_ONLY_FLAG: u32 = 0x200;
pub const WTD_LIFETIME_SIGNING_FLAG: u32 = 0x800;

impl Policy {
    /// The policy of `dwProvFlags` at `now`, for the primary signature
    /// without a strong signature policy.
    pub fn of_flags(flags: u32, now: i64) -> Policy {
        Policy {
            now,
            hash_only: flags & WTD_HASH_ONLY_FLAG != 0,
            no_usage: flags & WTD_NO_POLICY_USAGE_FLAG != 0,
            lifetime: flags & WTD_LIFETIME_SIGNING_FLAG != 0,
            index: 0,
            strong: None,
        }
    }
}

/// A strong signature policy named by `CERT_STRONG_SIGN_PARA`'s OID
/// (D1015). Learn's rules for both: RSA or ECDSA keys only, RSA of at least
/// 2047 bits, ECDSA of at least 256 bits; MD2, MD4 and MD5 refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strong {
    /// `szOID_CERT_STRONG_SIGN_OS_1` (`szOID_CERT_STRONG_SIGN_OS_CURRENT`):
    /// SHA-2 hashes only.
    Sign,
    /// `szOID_CERT_STRONG_KEY_OS_1` (`szOID_CERT_STRONG_KEY_OS_CURRENT`):
    /// SHA-1 and SHA-2.
    Key,
}

/// What [`verify_file`] reports for a signature or certificate the strong
/// policy refuses: minwine's choice (D1015). Learn does not name the
/// status, and no native run has shown it.
pub const STRONG_SIGN_FAILURE: u32 = status::NTE_BAD_ALGID;

impl Strong {
    /// The policy of the NUL-less dotted OID `dotted`, `None` for another.
    pub fn of_oid(dotted: &[u8]) -> Option<Strong> {
        match dotted {
            b"1.3.6.1.4.1.311.72.1.1" => Some(Strong::Sign),
            b"1.3.6.1.4.1.311.72.2.1" => Some(Strong::Key),
            _ => None,
        }
    }

    pub fn hash(self, h: HashAlg) -> bool {
        match h {
            HashAlg::Md5 => false,
            HashAlg::Sha1 => self == Strong::Key,
            HashAlg::Sha256 | HashAlg::Sha384 | HashAlg::Sha512 => true,
        }
    }

    /// Whether `cert`'s public key is strong: RSA of at least 2047 bits or
    /// ECDSA (every curve minwine reads is at least 256 bits).
    pub fn key(cert: &Cert<'_>) -> bool {
        match PublicKey::of(cert) {
            Some(PublicKey::Rsa { n, .. }) => {
                n.first().is_some_and(|&b| 8 * n.len() as u32 - b.leading_zeros() >= 2047)
            }
            Some(PublicKey::Ec { .. }) => true,
            None => false,
        }
    }

    /// Whether a signature with `alg` (`digest` naming the hash of a bare
    /// key type) made with `signer`'s key passes.
    pub fn signature(self, alg: &Algorithm<'_>, digest: Option<HashAlg>, signer: &Cert<'_>) -> bool {
        signature_kind(alg, digest).is_some_and(|(_, h)| self.hash(h)) && Strong::key(signer)
    }

    /// The signature's own algorithms (inferred which, D1015): the PE
    /// digest's hash, the signer's digest and its signature with the
    /// signer's key.
    fn check_signer(self, p: &Parsed<'_>, signer_cert: &Cert<'_>) -> Result<(), u32> {
        let digest = HashAlg::from_oid(p.signer.digest_algorithm.oid);
        let ok = HashAlg::from_oid(p.indirect.digest_algorithm.oid).is_some_and(|h| self.hash(h))
            && digest.is_some_and(|h| self.hash(h))
            && self.signature(&p.signer.signature_algorithm, digest, signer_cert);
        if ok { Ok(()) } else { Err(STRONG_SIGN_FAILURE) }
    }

    /// The chain's certificates (inferred which, D1015): each one's
    /// signature with its issuer's key, but a self-signed root's own
    /// signature, which nothing relies on.
    fn check_chain(self, built: &chain::Built<'_>) -> Result<(), u32> {
        let els = built.elements();
        for (i, e) in els.iter().enumerate() {
            let ok = match els.get(i + 1) {
                Some(up) => self.signature(&e.cert.signature_algorithm, None, &up.cert),
                None if e.cert.is_self_issued() => true,
                None => false,
            };
            if !ok {
                return Err(STRONG_SIGN_FAILURE);
            }
        }
        Ok(())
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

/// A file of a format whose signatures are known.
pub trait Signed<'a> {
    /// The PKCS #7 blob.
    fn signature(&self) -> &'a [u8];
    /// What the signature has to name as its data.
    fn data_type(&self) -> &'static [u8];
    /// Feed what the signature covers to `h`; `false` if it cannot match.
    fn feed(&self, h: &mut impl Hasher) -> bool;
}

impl<'a> Signed<'a> for Image<'a> {
    fn signature(&self) -> &'a [u8] {
        self.signature
    }
    fn data_type(&self) -> &'static [u8] {
        oid::SPC_PE_IMAGE_DATA
    }
    fn feed(&self, h: &mut impl Hasher) -> bool {
        self.digest(h)
    }
}

/// A PE file or a cabinet with a signature.
#[derive(Clone, Copy, Debug)]
pub enum SignedFile<'a> {
    Image(Image<'a>),
    Cabinet(Cabinet<'a>),
}

impl<'a> SignedFile<'a> {
    pub fn parse(file: &'a [u8]) -> Result<SignedFile<'a>, PeError> {
        match Image::parse(file) {
            Err(PeError::NotPe) => Cabinet::parse(file).map(SignedFile::Cabinet),
            image => image.map(SignedFile::Image),
        }
    }
}

impl<'a> Signed<'a> for SignedFile<'a> {
    fn signature(&self) -> &'a [u8] {
        match self {
            SignedFile::Image(i) => i.signature,
            SignedFile::Cabinet(c) => c.signature,
        }
    }
    fn data_type(&self) -> &'static [u8] {
        match self {
            SignedFile::Image(i) => i.data_type(),
            SignedFile::Cabinet(_) => oid::SPC_CAB_DATA,
        }
    }
    fn feed(&self, h: &mut impl Hasher) -> bool {
        match self {
            SignedFile::Image(i) => i.digest(h),
            SignedFile::Cabinet(c) => c.digest(h),
        }
    }
}

/// The verdict for the file whose bytes are `file`, with `anchors` the
/// trusted roots. A file that is neither is `TRUST_E_SUBJECT_FORM_UNKNOWN`
/// (run 52106714478 shows the last error, and that the result is not
/// `TRUST_E_NOSIGNATURE`; D1417).
pub fn verify_file<'a>(crypto: &mut impl Crypto, file: &'a [u8], anchors: &[Anchor<'a>], policy: &Policy) -> Verdict {
    let file = match SignedFile::parse(file) {
        Ok(f) => f,
        Err(PeError::NotPe) => return Verdict::of(status::TRUST_E_SUBJECT_FORM_UNKNOWN),
        Err(PeError::Unsigned | PeError::BadTable) => return Verdict::no_signature(status::TRUST_E_NOSIGNATURE),
    };
    match verify_signed(crypto, &file, anchors, policy) {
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

/// The secondary signatures of a primary signature's `signer` (D1015): the
/// values of its `szOID_NESTED_SIGNATURE` unsigned attributes, in order,
/// each a `ContentInfo`'s encoding. That every value of every such
/// attribute counts is inferred (Learn says "secondary signatures found").
pub fn secondaries<'a>(signer: &SignerInfo<'a>) -> impl Iterator<Item = &'a [u8]> + use<'a> {
    signer.unsigned().filter(|a| a.oid == oid::NESTED_SIGNATURE).flat_map(|a| a.values()).map(|v| v.raw)
}

/// `WINTRUST_SIGNATURE_SETTINGS.cSecondarySigs` for `file` (D1015): the
/// number of [`secondaries`] of its primary signature, 0 when it has none of
/// the shape [`verify_file`] checks (inferred).
pub fn secondary_count(file: &[u8]) -> u32 {
    let Ok(file) = SignedFile::parse(file) else { return 0 };
    parse_signature(file.signature(), file.data_type()).map_or(0, |p| secondaries(&p.signer).count() as u32)
}

/// Signature `index` of `file` ([`Policy::index`]): the primary one, or
/// the `index`th secondary one. An index past the last secondary signature
/// is `TRUST_E_NOSIGNATURE` (inferred, D1015).
fn parse<'a>(file: &impl Signed<'a>, index: u32) -> Result<Parsed<'a>, u32> {
    let primary = parse_signature(file.signature(), file.data_type())?;
    if index == 0 {
        return Ok(primary);
    }
    let raw = secondaries(&primary.signer).nth(index as usize - 1).ok_or(status::TRUST_E_NOSIGNATURE)?;
    parse_signature(raw, file.data_type())
}

/// One Authenticode signature of data of type `of`, the `ContentInfo` at the
/// start of `bytes`.
fn parse_signature<'a>(bytes: &'a [u8], of: &[u8]) -> Result<Parsed<'a>, u32> {
    let bad = status::TRUST_E_NOSIGNATURE;
    let sd = SignedData::parse(bytes).map_err(|_| bad)?;
    if sd.content_type != oid::SPC_INDIRECT_DATA || sd.signer_count() != 1 {
        return Err(bad);
    }
    let signer = sd.signer(0).ok_or(bad)?;
    let indirect = IndirectData::parse(sd.content.ok_or(bad)?).map_err(|_| bad)?;
    if indirect.data_type != of {
        return Err(bad);
    }
    Ok(Parsed { sd, signer, indirect })
}

fn verify_signed<'a>(
    crypto: &mut impl Crypto,
    file: &impl Signed<'a>,
    anchors: &[Anchor<'a>],
    policy: &Policy,
) -> Result<(), u32> {
    let p = parse(file, policy.index)?;
    // Step 4: the file's digest.
    let alg = HashAlg::from_oid(p.indirect.digest_algorithm.oid).ok_or(status::NTE_BAD_ALGID)?;
    let mut h = crypto.hasher(alg).ok_or(status::NTE_BAD_ALGID)?;
    let whole = file.feed(&mut h);
    let d = h.finish();
    if !whole || d.as_bytes() != p.indirect.digest {
        return Err(status::TRUST_E_BAD_DIGEST);
    }
    // Step 5: the signer, and the strong policy on its algorithms (D1015).
    let signer_cert = p.sd.find_cert(p.signer.sid).ok_or(status::TRUST_E_NO_SIGNER_CERT)?;
    check_signer(crypto, &p.signer, &signer_cert, p.sd.content_bytes(), Some(oid::SPC_INDIRECT_DATA))?;
    if let Some(s) = policy.strong {
        s.check_signer(&p, &signer_cert)?;
    }
    if policy.hash_only {
        return Ok(());
    }
    // Step 6: the timestamp.
    let stamp = timestamp(crypto, &p.sd, &p.signer, anchors, policy)?;
    // Step 7: the chain, and the strong policy on its certificates.
    let lifetime = policy.lifetime || signer_cert.names_usage(oid::LIFETIME_SIGNING);
    let time = match stamp {
        Some(t) if !lifetime => t,
        _ => policy.now,
    };
    let want = Want { time, purpose: (!policy.no_usage).then_some(oid::CODE_SIGNING) };
    match chain::verify(crypto, &signer_cert, p.sd.certificates(), anchors, want) {
        status::ERROR_SUCCESS => {}
        e => return Err(e),
    }
    match policy.strong {
        Some(s) => s.check_chain(&chain::build(crypto, &signer_cert, p.sd.certificates(), anchors, want)),
        None => Ok(()),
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

/// The [`Provider`] view of `file`'s signature [`Policy::index`], `None`
/// when it has no signature of the shape [`verify_file`] checks or no
/// signer certificate.
pub fn provider<'a>(
    crypto: &mut impl Crypto,
    file: &impl Signed<'a>,
    anchors: &[Anchor<'a>],
    policy: &Policy,
) -> Option<Provider<'a>> {
    let p = parse(file, policy.index).ok()?;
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
    check_signer_key(crypto, signer, PublicKey::of(cert), content, content_type)
}

/// [`check_signer`] with the signer's key itself (D1027: crypt32's
/// `CryptMsgControl` takes a `CERT_PUBLIC_KEY_INFO`).
pub(crate) fn check_signer_key(
    crypto: &mut impl Crypto,
    signer: &SignerInfo<'_>,
    key: Option<PublicKey<'_>>,
    content: &[u8],
    content_type: Option<&[u8]>,
) -> Result<(), u32> {
    let alg = HashAlg::from_oid(signer.digest_algorithm.oid).ok_or(status::NTE_BAD_ALGID)?;
    let Some(attrs) = signer.signed_attrs else {
        return verify_key(crypto, key, &signer.signature_algorithm, Some(alg), &[content], signer.signature);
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
    verify_key(crypto, key, &signer.signature_algorithm, Some(alg), &[&set_tag, &attrs.raw[1..]], signer.signature)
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
    Some(Anchor::new(cert, usages))
}
