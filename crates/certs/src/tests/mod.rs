//! Host tests (D739): a RustCrypto `Crypto`, a DER writer, test keys,
//! certificates, signed PE images and timestamps made here, and the
//! checks against them and against the real programs' signatures.

use std::format;
use std::vec;
use std::vec::Vec;

use crypto_bigint::BoxedUint;
use rsa::traits::PublicKeyParts;
use rsa::{Pkcs1v15Sign, PrivateKey as RsaPrivateKey, PublicKey as RsaPublicKey};

use crate::asn1::{days_from_civil, tag};
use crate::crypto::{Crypto, Curve, Digest, HashAlg, Hasher, PublicKey};
use crate::oid;

mod chains;
pub mod distrust;
mod fixtures;
mod message;
mod nested;
mod real;
mod synthetic;

/// The crates `crates/cng` is built on, as the provider.
pub struct Rc;

pub enum RcHasher {
    Md5(md5::Md5),
    Sha1(sha1::Sha1),
    Sha256(sha2::Sha256),
    Sha384(sha2::Sha384),
    Sha512(sha2::Sha512),
}

impl Hasher for RcHasher {
    fn update(&mut self, data: &[u8]) {
        use sha2::Digest as _;
        match self {
            RcHasher::Md5(h) => h.update(data),
            RcHasher::Sha1(h) => h.update(data),
            RcHasher::Sha256(h) => h.update(data),
            RcHasher::Sha384(h) => h.update(data),
            RcHasher::Sha512(h) => h.update(data),
        }
    }

    fn finish(self) -> Digest {
        use sha2::Digest as _;
        match self {
            RcHasher::Md5(h) => Digest::new(&h.finalize()),
            RcHasher::Sha1(h) => Digest::new(&h.finalize()),
            RcHasher::Sha256(h) => Digest::new(&h.finalize()),
            RcHasher::Sha384(h) => Digest::new(&h.finalize()),
            RcHasher::Sha512(h) => Digest::new(&h.finalize()),
        }
    }
}

/// The DER `DigestInfo` prefix PKCS #1 v1.5 puts before a digest.
pub fn digest_info_prefix(alg: HashAlg) -> Vec<u8> {
    let o = oid_of(alg);
    let alg_id = seq(&[tlv(tag::OID, o), tlv(tag::NULL, &[])]);
    let mut p = seq(&[alg_id, tlv(tag::OCTET_STRING, &vec![0; alg.output_len()])]);
    p.truncate(p.len() - alg.output_len());
    p
}

fn oid_of(alg: HashAlg) -> &'static [u8] {
    match alg {
        HashAlg::Md5 => oid::MD5,
        HashAlg::Sha1 => oid::SHA1,
        HashAlg::Sha256 => oid::SHA256,
        HashAlg::Sha384 => oid::SHA384,
        HashAlg::Sha512 => oid::SHA512,
    }
}

impl Crypto for Rc {
    type Hasher = RcHasher;

    fn hasher(&mut self, alg: HashAlg) -> Option<RcHasher> {
        use sha2::Digest as _;
        Some(match alg {
            HashAlg::Md5 => RcHasher::Md5(md5::Md5::new()),
            HashAlg::Sha1 => RcHasher::Sha1(sha1::Sha1::new()),
            HashAlg::Sha256 => RcHasher::Sha256(sha2::Sha256::new()),
            HashAlg::Sha384 => RcHasher::Sha384(sha2::Sha384::new()),
            HashAlg::Sha512 => RcHasher::Sha512(sha2::Sha512::new()),
        })
    }

    fn verify(&mut self, key: &PublicKey<'_>, alg: HashAlg, digest: &[u8], signature: &[u8], bare: bool) -> bool {
        match *key {
            PublicKey::Rsa { n, e } => {
                let n = BoxedUint::from_be_slice_vartime(n);
                let e = BoxedUint::from_be_slice_vartime(e);
                let Ok(k) = RsaPublicKey::new(n, e) else { return false };
                let scheme = Pkcs1v15Sign { hash_len: Some(alg.output_len()), prefix: digest_info_prefix(alg).into() };
                k.verify(scheme, digest, signature).is_ok()
                    || bare && k.verify(Pkcs1v15Sign::new_unprefixed(), digest, signature).is_ok()
            }
            PublicKey::Ec { curve: Curve::P256, x, y } => {
                use p256::ecdsa::signature::hazmat::PrehashVerifier;
                let pt = [&[4u8][..], x, y].concat();
                let (Ok(k), Ok(s)) =
                    (p256::ecdsa::VerifyingKey::from_sec1_bytes(&pt), p256::ecdsa::Signature::from_slice(signature))
                else {
                    return false;
                };
                k.verify_prehash(digest, &s).is_ok()
            }
            PublicKey::Ec { curve: Curve::P384, x, y } => {
                use p384::ecdsa::signature::hazmat::PrehashVerifier;
                let pt = [&[4u8][..], x, y].concat();
                let (Ok(k), Ok(s)) =
                    (p384::ecdsa::VerifyingKey::from_sec1_bytes(&pt), p384::ecdsa::Signature::from_slice(signature))
                else {
                    return false;
                };
                k.verify_prehash(digest, &s).is_ok()
            }
            PublicKey::Ec { curve: Curve::P521, .. } => false,
        }
    }
}

// ----------------------------------------------------------- DER writer

pub fn tlv(t: u8, content: &[u8]) -> Vec<u8> {
    let mut v = vec![t];
    let n = content.len();
    if n < 0x80 {
        v.push(n as u8);
    } else {
        let bytes = n.to_be_bytes();
        let skip = bytes.iter().position(|&b| b != 0).unwrap();
        v.push(0x80 | (bytes.len() - skip) as u8);
        v.extend_from_slice(&bytes[skip..]);
    }
    v.extend_from_slice(content);
    v
}

pub fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    tlv(tag::SEQUENCE, &parts.concat())
}

/// A DER `SET OF`, its elements sorted.
pub fn set(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut p = parts.to_vec();
    p.sort();
    tlv(tag::SET, &p.concat())
}

pub fn oid_tlv(o: &[u8]) -> Vec<u8> {
    tlv(tag::OID, o)
}

/// A non-negative INTEGER from big-endian bytes.
pub fn uint(b: &[u8]) -> Vec<u8> {
    let b = crate::cert::strip(b);
    let mut v = Vec::new();
    if b[0] & 0x80 != 0 {
        v.push(0);
    }
    v.extend_from_slice(b);
    tlv(tag::INTEGER, &v)
}

pub fn small(n: u64) -> Vec<u8> {
    uint(&n.to_be_bytes())
}

pub fn octets(b: &[u8]) -> Vec<u8> {
    tlv(tag::OCTET_STRING, b)
}

pub fn explicit(n: u8, inner: &[u8]) -> Vec<u8> {
    tlv(tag::context(n), inner)
}

/// Seconds since 1970 of a UTC date and time.
pub fn at(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
    days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s
}

fn civil(t: i64) -> (i64, i64, i64, i64, i64, i64) {
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, secs / 3600, secs / 60 % 60, secs % 60)
}

pub fn utc_time(t: i64) -> Vec<u8> {
    let (y, m, d, h, mi, s) = civil(t);
    if (1950..2050).contains(&y) {
        tlv(tag::UTC_TIME, format!("{:02}{m:02}{d:02}{h:02}{mi:02}{s:02}Z", y % 100).as_bytes())
    } else {
        generalized_time(t, false)
    }
}

pub fn generalized_time(t: i64, fraction: bool) -> Vec<u8> {
    let (y, m, d, h, mi, s) = civil(t);
    let f = if fraction { ".25" } else { "" };
    tlv(tag::GENERALIZED_TIME, format!("{y:04}{m:02}{d:02}{h:02}{mi:02}{s:02}{f}Z").as_bytes())
}

/// A `Name` of single-attribute RDNs: `(oid, string tag, value)`.
pub fn name(attrs: &[(&[u8], u8, &str)]) -> Vec<u8> {
    let rdns: Vec<Vec<u8>> = attrs.iter().map(|(o, t, v)| set(&[seq(&[oid_tlv(o), tlv(*t, v.as_bytes())])])).collect();
    seq(&rdns)
}

pub fn cn(s: &str) -> Vec<u8> {
    name(&[
        (oid::C, tag::PRINTABLE_STRING, "XX"),
        (oid::O, tag::UTF8_STRING, "minwine tests"),
        (oid::CN, tag::UTF8_STRING, s),
    ])
}

// ------------------------------------------------------------- the keys

pub enum Key {
    Rsa(RsaPrivateKey),
    P256(p256::ecdsa::SigningKey),
    P384(p384::ecdsa::SigningKey),
}

fn hex(s: &str) -> BoxedUint {
    let s = if s.len() % 2 == 1 { format!("0{s}") } else { std::string::String::from(s) };
    let b: Vec<u8> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect();
    BoxedUint::from_be_slice_vartime(&b)
}

impl Key {
    /// One of the fixed RSA test keys (`root.rsa`, `other.rsa`).
    pub fn rsa(text: &str) -> Key {
        let field =
            |k: &str| hex(text.lines().find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix(' '))).unwrap());
        let k = RsaPrivateKey::from_components(field("n"), field("e"), field("d"), vec![field("p"), field("q")]);
        Key::Rsa(k.unwrap())
    }

    pub fn root() -> Key {
        Key::rsa(include_str!("root.rsa"))
    }

    pub fn other_root() -> Key {
        Key::rsa(include_str!("other.rsa"))
    }

    /// A P-256 key from a fixed scalar.
    pub fn p256(seed: u8) -> Key {
        let mut s = [0x11u8; 32];
        s[31] = seed;
        Key::P256(p256::ecdsa::SigningKey::from_slice(&s).unwrap())
    }

    pub fn p384(seed: u8) -> Key {
        let mut s = [0x22u8; 48];
        s[47] = seed;
        Key::P384(p384::ecdsa::SigningKey::from_slice(&s).unwrap())
    }

    pub fn spki(&self) -> Vec<u8> {
        match self {
            Key::Rsa(k) => {
                let p = k.as_ref();
                let rsa = seq(&[uint(&p.n().as_ref().to_be_bytes()), uint(&p.e().to_be_bytes())]);
                let alg = seq(&[oid_tlv(oid::RSA_ENCRYPTION), tlv(tag::NULL, &[])]);
                seq(&[alg, tlv(tag::BIT_STRING, &[&[0u8][..], &rsa].concat())])
            }
            Key::P256(k) => {
                let pt = k.verifying_key().to_sec1_point(false);
                let alg = seq(&[oid_tlv(oid::EC_PUBLIC_KEY), oid_tlv(oid::P256)]);
                seq(&[alg, tlv(tag::BIT_STRING, &[&[0u8][..], pt.as_bytes()].concat())])
            }
            Key::P384(k) => {
                let pt = k.verifying_key().to_sec1_point(false);
                let alg = seq(&[oid_tlv(oid::EC_PUBLIC_KEY), oid_tlv(oid::P384)]);
                seq(&[alg, tlv(tag::BIT_STRING, &[&[0u8][..], pt.as_bytes()].concat())])
            }
        }
    }

    /// The signature algorithm identifier for `hash` with this key.
    pub fn sig_alg(&self, hash: HashAlg) -> Vec<u8> {
        match self {
            Key::Rsa(_) => {
                let o = match hash {
                    HashAlg::Md5 => oid::MD5_WITH_RSA,
                    HashAlg::Sha1 => oid::SHA1_WITH_RSA,
                    HashAlg::Sha256 => oid::SHA256_WITH_RSA,
                    HashAlg::Sha384 => oid::SHA384_WITH_RSA,
                    HashAlg::Sha512 => oid::SHA512_WITH_RSA,
                };
                seq(&[oid_tlv(o), tlv(tag::NULL, &[])])
            }
            Key::P256(_) | Key::P384(_) => {
                let o = match hash {
                    HashAlg::Sha1 => oid::ECDSA_SHA1,
                    HashAlg::Sha384 => oid::ECDSA_SHA384,
                    HashAlg::Sha512 => oid::ECDSA_SHA512,
                    _ => oid::ECDSA_SHA256,
                };
                seq(&[oid_tlv(o)])
            }
        }
    }

    /// The signature of `data` hashed with `hash` (DER for ECDSA).
    pub fn sign(&self, hash: HashAlg, data: &[u8]) -> Vec<u8> {
        let d = Rc.digest(hash, &[data]).unwrap();
        match self {
            Key::Rsa(k) => {
                let scheme =
                    Pkcs1v15Sign { hash_len: Some(hash.output_len()), prefix: digest_info_prefix(hash).into() };
                k.sign(scheme, d.as_bytes()).unwrap()
            }
            Key::P256(k) => {
                use p256::ecdsa::signature::hazmat::PrehashSigner;
                let s: p256::ecdsa::Signature = k.sign_prehash(d.as_bytes()).unwrap();
                s.to_der().as_bytes().to_vec()
            }
            Key::P384(k) => {
                use p384::ecdsa::signature::hazmat::PrehashSigner;
                let s: p384::ecdsa::Signature = k.sign_prehash(d.as_bytes()).unwrap();
                s.to_der().as_bytes().to_vec()
            }
        }
    }
}

// ------------------------------------------------------ the certificates

/// What a test certificate says.
pub struct Spec<'k> {
    pub serial: u64,
    pub issuer: Vec<u8>,
    pub subject: Vec<u8>,
    pub not_before: i64,
    pub not_after: i64,
    pub key: &'k Key,
    /// `Some((ca, path length))` adds basic constraints.
    pub ca: Option<(bool, Option<u64>)>,
    /// Extended key usages; empty adds none.
    pub eku: Vec<&'static [u8]>,
    pub ski: Option<Vec<u8>>,
    pub aki: Option<Vec<u8>>,
    /// Subject alternative name `GeneralNames` content, if any.
    pub san: Option<Vec<u8>>,
}

impl<'k> Spec<'k> {
    pub fn new(serial: u64, issuer: Vec<u8>, subject: Vec<u8>, key: &'k Key) -> Spec<'k> {
        Spec {
            serial,
            issuer,
            subject,
            not_before: at(2020, 1, 1, 0, 0, 0),
            not_after: at(2049, 12, 31, 23, 59, 59),
            key,
            ca: None,
            eku: Vec::new(),
            ski: None,
            aki: None,
            san: None,
        }
    }

    /// The certificate, signed by `issuer` with SHA-256.
    pub fn sign(&self, issuer: &Key) -> Vec<u8> {
        self.sign_with(issuer, HashAlg::Sha256)
    }

    /// The certificate, signed by `issuer` with `hash`.
    pub fn sign_with(&self, issuer: &Key, hash: HashAlg) -> Vec<u8> {
        let mut exts = Vec::new();
        let ext = |o: &[u8], critical: bool, v: Vec<u8>| {
            let mut parts = vec![oid_tlv(o)];
            if critical {
                parts.push(tlv(tag::BOOLEAN, &[0xFF]));
            }
            parts.push(octets(&v));
            seq(&parts)
        };
        if let Some((ca, len)) = self.ca {
            let mut p = Vec::new();
            if ca {
                p.push(tlv(tag::BOOLEAN, &[0xFF]));
            }
            if let Some(l) = len {
                p.push(small(l));
            }
            exts.push(ext(oid::BASIC_CONSTRAINTS, true, seq(&p)));
        }
        if !self.eku.is_empty() {
            exts.push(ext(oid::EXT_KEY_USAGE, false, seq(&self.eku.iter().map(|o| oid_tlv(o)).collect::<Vec<_>>())));
        }
        if let Some(k) = &self.ski {
            exts.push(ext(oid::SUBJECT_KEY_ID, false, octets(k)));
        }
        if let Some(k) = &self.aki {
            exts.push(ext(oid::AUTHORITY_KEY_ID, false, seq(&[tlv(0x80, k)])));
        }
        if let Some(s) = &self.san {
            exts.push(ext(oid::SUBJECT_ALT_NAME, false, tlv(tag::SEQUENCE, s)));
        }
        let mut tbs = vec![
            explicit(0, &small(2)),
            small(self.serial),
            issuer.sig_alg(hash),
            self.issuer.clone(),
            seq(&[utc_time(self.not_before), utc_time(self.not_after)]),
            self.subject.clone(),
            self.key.spki(),
        ];
        if !exts.is_empty() {
            tbs.push(explicit(3, &seq(&exts)));
        }
        let tbs = seq(&tbs);
        let sig = issuer.sign(hash, &tbs);
        seq(&[tbs, issuer.sig_alg(hash), tlv(tag::BIT_STRING, &[&[0u8][..], &sig].concat())])
    }
}

/// The test PKI: a root, a code-signing leaf, a timestamping authority,
/// and their certificates.
pub struct Pki {
    /// The root's key: kept with the certificates it signed.
    pub _root_key: Key,
    pub leaf_key: Key,
    pub tsa_key: Key,
    pub root: Vec<u8>,
    pub leaf: Vec<u8>,
    pub tsa: Vec<u8>,
}

pub const ROOT_NAME: &str = "minwine Test Root";
pub const LEAF_NAME: &str = "minwine Test Publisher";

impl Pki {
    /// The PKI under `root_key`, with the leaf valid from `leaf_from` to
    /// `leaf_until`.
    pub fn new(root_key: Key, leaf_from: i64, leaf_until: i64) -> Pki {
        Pki::named(root_key, ROOT_NAME, 0xA0, leaf_from, leaf_until)
    }

    /// The PKI under a root named `root_name` with key identifier bytes
    /// `kid`.
    pub fn named(root_key: Key, root_name: &str, kid: u8, leaf_from: i64, leaf_until: i64) -> Pki {
        let leaf_key = Key::p256(1);
        let tsa_key = Key::p384(2);
        let mut r = Spec::new(1, cn(root_name), cn(root_name), &root_key);
        r.ca = Some((true, None));
        r.ski = Some(vec![kid; 20]);
        let root = r.sign(&root_key);
        let mut l = Spec::new(0x00F0_0D01, cn(root_name), leaf_name(), &leaf_key);
        l.not_before = leaf_from;
        l.not_after = leaf_until;
        l.eku = vec![oid::CODE_SIGNING];
        l.ski = Some(vec![0xC1; 20]);
        l.aki = Some(vec![kid; 20]);
        l.san = Some(tlv(0x81, b"publisher@example.invalid"));
        let leaf = l.sign(&root_key);
        let mut t = Spec::new(3, cn(root_name), cn("minwine Test TSA"), &tsa_key);
        t.eku = vec![oid::TIME_STAMPING];
        let tsa = t.sign(&root_key);
        Pki { _root_key: root_key, leaf_key, tsa_key, root, leaf, tsa }
    }

    pub fn standard() -> Pki {
        Pki::new(Key::root(), at(2024, 1, 1, 0, 0, 0), at(2049, 12, 31, 0, 0, 0))
    }
}

/// The leaf's subject: a multi-type name for the string tests.
pub fn leaf_name() -> Vec<u8> {
    name(&[
        (oid::C, tag::PRINTABLE_STRING, "FR"),
        (oid::S, tag::UTF8_STRING, "Île-de-France"),
        (oid::L, tag::PRINTABLE_STRING, "Paris"),
        (oid::O, tag::PRINTABLE_STRING, "minwine+tests"),
        (oid::CN, tag::UTF8_STRING, LEAF_NAME),
        (oid::E, tag::IA5_STRING, "test@example.invalid"),
    ])
}

// --------------------------------------------------------- signed images

/// A small PE32+ image: headers, one code and one data section, with an
/// empty security directory.
pub fn image() -> Vec<u8> {
    let mut f = vec![0u8; 0x600];
    f[0] = b'M';
    f[1] = b'Z';
    let nt = 0x80usize;
    f[0x3C..0x40].copy_from_slice(&(nt as u32).to_le_bytes());
    f[nt..nt + 4].copy_from_slice(b"PE\0\0");
    let fh = nt + 4;
    f[fh..fh + 2].copy_from_slice(&0x8664u16.to_le_bytes());
    f[fh + 2..fh + 4].copy_from_slice(&2u16.to_le_bytes());
    f[fh + 16..fh + 18].copy_from_slice(&240u16.to_le_bytes());
    f[fh + 18..fh + 20].copy_from_slice(&0x22u16.to_le_bytes());
    let opt = fh + 20;
    f[opt..opt + 2].copy_from_slice(&0x20Bu16.to_le_bytes());
    f[opt + 24..opt + 32].copy_from_slice(&0x1_4000_0000u64.to_le_bytes());
    f[opt + 32..opt + 36].copy_from_slice(&0x1000u32.to_le_bytes());
    f[opt + 36..opt + 40].copy_from_slice(&0x200u32.to_le_bytes());
    f[opt + 56..opt + 60].copy_from_slice(&0x3000u32.to_le_bytes());
    f[opt + 60..opt + 64].copy_from_slice(&0x200u32.to_le_bytes());
    f[opt + 64..opt + 68].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    f[opt + 68..opt + 70].copy_from_slice(&3u16.to_le_bytes());
    f[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
    let sec = opt + 240;
    for (i, (name, rva, raw)) in
        [(b".text\0\0\0", 0x1000u32, 0x200u32), (b".data\0\0\0", 0x2000, 0x400)].iter().enumerate()
    {
        let s = sec + 40 * i;
        f[s..s + 8].copy_from_slice(*name);
        f[s + 8..s + 12].copy_from_slice(&0x100u32.to_le_bytes());
        f[s + 12..s + 16].copy_from_slice(&rva.to_le_bytes());
        f[s + 16..s + 20].copy_from_slice(&0x200u32.to_le_bytes());
        f[s + 20..s + 24].copy_from_slice(&raw.to_le_bytes());
    }
    for (i, b) in f[0x200..0x600].iter_mut().enumerate() {
        *b = (i * 7 + 3) as u8;
    }
    f
}

/// The security directory entry's offset in [`image`].
pub const SECURITY_ENTRY: usize = 0x80 + 4 + 20 + 112 + 4 * 8;
/// The checksum's offset in [`image`].
pub const CHECKSUM: usize = 0x80 + 4 + 20 + 64;

/// The Authenticode digest of an unsigned [`image`]-like file, computed
/// the simple way: everything but the checksum and the security entry.
pub fn simple_digest(f: &[u8], alg: HashAlg) -> Vec<u8> {
    Rc.digest(alg, &[&f[..CHECKSUM], &f[CHECKSUM + 4..SECURITY_ENTRY], &f[SECURITY_ENTRY + 8..]])
        .unwrap()
        .as_bytes()
        .to_vec()
}

/// How a test image is stamped.
pub enum Stamp {
    None,
    Rfc3161(i64),
    Legacy(i64),
}

/// Sign `image` with `pki`'s leaf (P-256, SHA-256), its message holding
/// `certs`, timestamped as `stamp` says: the signed file.
pub fn sign(image: &[u8], pki: &Pki, certs: &[&[u8]], stamp: Stamp) -> Vec<u8> {
    sign_nested(image, pki, certs, stamp, &[])
}

/// [`sign`], the signer's unsigned attributes also holding one
/// `szOID_NESTED_SIGNATURE` attribute with the `ContentInfo`s `nested` as
/// its values (none without them).
pub fn sign_nested(image: &[u8], pki: &Pki, certs: &[&[u8]], stamp: Stamp, nested: &[&[u8]]) -> Vec<u8> {
    let leaf = crate::cert::Cert::parse(&pki.leaf).unwrap();
    let sid = seq(&[leaf.issuer.to_vec(), uint(leaf.serial)]);
    let ci = signed_data(image, &pki.leaf_key, sid, certs, |signature, all_certs| {
        let mut attrs = Vec::new();
        match stamp {
            Stamp::None => {}
            Stamp::Rfc3161(t) => {
                attrs.push(seq(&[oid_tlv(oid::RFC3161_COUNTER_SIGN), set(&[rfc3161(pki, signature, t)])]));
            }
            Stamp::Legacy(t) => {
                attrs.push(seq(&[oid_tlv(oid::COUNTER_SIGNATURE), set(&[legacy(pki, signature, t)])]));
                all_certs.push(pki.tsa.clone());
            }
        }
        if !nested.is_empty() {
            let values: Vec<Vec<u8>> = nested.iter().map(|n| n.to_vec()).collect();
            attrs.push(seq(&[oid_tlv(oid::NESTED_SIGNATURE), set(&values)]));
        }
        attrs
    });
    embed(image, &ci)
}

/// A self-signed certificate named `name` for `key` (RSA, SHA-256): the
/// shape of the NVIDIA nested signature's signer.
pub fn self_signed(key: &Key, name: &str) -> Vec<u8> {
    Spec::new(0x5E1F, cn(name), cn(name), key).sign(key)
}

/// A signature of `image` (SHA-256) by `cert`'s RSA `key`, the message
/// holding `cert` alone and no unsigned attributes: the `ContentInfo`
/// NVIDIA nests in its plug-ins' signatures.
pub fn rsa_signature(image: &[u8], key: &Key, cert: &[u8]) -> Vec<u8> {
    let c = crate::cert::Cert::parse(cert).unwrap();
    let sid = seq(&[c.issuer.to_vec(), uint(c.serial)]);
    signed_data(image, key, sid, &[cert], |_, _| Vec::new())
}

/// The Authenticode `ContentInfo` of `image` signed by `key` (SHA-256)
/// as `sid`, holding `certs`; `unsigned` gives the unsigned attributes
/// from the signature, adding to the certificates.
fn signed_data(
    image: &[u8],
    key: &Key,
    sid: Vec<u8>,
    certs: &[&[u8]],
    unsigned: impl FnOnce(&[u8], &mut Vec<Vec<u8>>) -> Vec<Vec<u8>>,
) -> Vec<u8> {
    let data = [oid_tlv(oid::SPC_PE_IMAGE_DATA), seq(&[tlv(0x03, &[0]), explicit(0, &explicit(2, &tlv(0x80, &[])))])];
    signed_digest(&data, &simple_digest(image, HashAlg::Sha256), key, sid, certs, unsigned)
}

/// The signature of [`signed_data`] over the SHA-256 `digest` of `data`.
fn signed_digest(
    data: &[Vec<u8>],
    digest: &[u8],
    key: &Key,
    sid: Vec<u8>,
    certs: &[&[u8]],
    unsigned: impl FnOnce(&[u8], &mut Vec<Vec<u8>>) -> Vec<Vec<u8>>,
) -> Vec<u8> {
    let sha256 = seq(&[oid_tlv(oid::SHA256), tlv(tag::NULL, &[])]);
    let indirect = seq(&[seq(data), seq(&[sha256.clone(), octets(digest)])]);
    let content_value = crate::asn1::Tlv::whole(&indirect).unwrap().value.to_vec();
    let attrs = vec![
        seq(&[oid_tlv(oid::CONTENT_TYPE), set(&[oid_tlv(oid::SPC_INDIRECT_DATA)])]),
        seq(&[
            oid_tlv(oid::MESSAGE_DIGEST),
            set(&[octets(Rc.digest(HashAlg::Sha256, &[&content_value]).unwrap().as_bytes())]),
        ]),
    ];
    let signed = set(&attrs);
    let signature = key.sign(HashAlg::Sha256, &signed);
    let mut implicit = signed.clone();
    implicit[0] = tag::context(0);
    let mut si = vec![small(1), sid, sha256.clone(), implicit, key.sig_alg(HashAlg::Sha256), octets(&signature)];
    let mut all_certs: Vec<Vec<u8>> = certs.iter().map(|c| c.to_vec()).collect();
    let extra = unsigned(&signature, &mut all_certs);
    if !extra.is_empty() {
        si.push(tlv(tag::context(1), &extra.concat()));
    }
    let sd = seq(&[
        small(1),
        set(&[sha256]),
        seq(&[oid_tlv(oid::SPC_INDIRECT_DATA), explicit(0, &indirect)]),
        tlv(tag::context(0), &all_certs.concat()),
        set(&[seq(&si)]),
    ]);
    seq(&[oid_tlv(oid::SIGNED_DATA), explicit(0, &sd)])
}

/// A cabinet of `pki`'s leaf (D1631): a header with a signature's reserve and
/// `body`, signed.
pub fn signed_cabinet(pki: &Pki, body: &[u8]) -> Vec<u8> {
    let mut f = vec![0u8; 60];
    f[..4].copy_from_slice(b"MSCF");
    let at = 60 + body.len() as u32;
    f[8..12].copy_from_slice(&at.to_le_bytes());
    f[24..26].copy_from_slice(&[3, 1]);
    f[30] = 4;
    f[34] = 9;
    f[36] = 20;
    f[42] = 0x10;
    f[44..48].copy_from_slice(&at.to_le_bytes());
    f.extend_from_slice(body);
    let digest = Rc.digest(HashAlg::Sha256, &[b"MSCF", &f[8..36], &f[38..40], body]).unwrap();
    let leaf = crate::cert::Cert::parse(&pki.leaf).unwrap();
    let sid = seq(&[leaf.issuer.to_vec(), uint(leaf.serial)]);
    let data = [oid_tlv(oid::SPC_CAB_DATA)];
    let ci = signed_digest(&data, digest.as_bytes(), &pki.leaf_key, sid, &[&pki.leaf], |_, _| Vec::new());
    f[48..52].copy_from_slice(&(ci.len() as u32).to_le_bytes());
    f.extend_from_slice(&ci);
    f
}

/// `image` with `pkcs7` as its attribute certificate, 8-aligned.
pub fn embed(image: &[u8], pkcs7: &[u8]) -> Vec<u8> {
    let mut f = image.to_vec();
    while !f.len().is_multiple_of(8) {
        f.push(0);
    }
    let at = f.len();
    let len = (8 + pkcs7.len()).next_multiple_of(8);
    f.extend_from_slice(&(8 + pkcs7.len() as u32).to_le_bytes());
    f.extend_from_slice(&0x0200u16.to_le_bytes());
    f.extend_from_slice(&2u16.to_le_bytes());
    f.extend_from_slice(pkcs7);
    f.resize(at + len, 0);
    f[SECURITY_ENTRY..SECURITY_ENTRY + 4].copy_from_slice(&(at as u32).to_le_bytes());
    f[SECURITY_ENTRY + 4..SECURITY_ENTRY + 8].copy_from_slice(&(len as u32).to_le_bytes());
    f
}

/// An RFC 3161 token over `signature` at `t`, signed by the TSA (P-384,
/// SHA-384), holding its certificate.
fn rfc3161(pki: &Pki, signature: &[u8], t: i64) -> Vec<u8> {
    let sha384 = seq(&[oid_tlv(oid::SHA384)]);
    let imprint = Rc.digest(HashAlg::Sha256, &[signature]).unwrap();
    let tst = seq(&[
        small(1),
        oid_tlv(&[0x2A, 0x03, 0x04]),
        seq(&[seq(&[oid_tlv(oid::SHA256), tlv(tag::NULL, &[])]), octets(imprint.as_bytes())]),
        small(77),
        generalized_time(t, true),
    ]);
    let attrs = vec![
        seq(&[oid_tlv(oid::CONTENT_TYPE), set(&[oid_tlv(oid::TST_INFO)])]),
        seq(&[oid_tlv(oid::MESSAGE_DIGEST), set(&[octets(Rc.digest(HashAlg::Sha384, &[&tst]).unwrap().as_bytes())])]),
    ];
    let signed = set(&attrs);
    let sig = pki.tsa_key.sign(HashAlg::Sha384, &signed);
    let mut implicit = signed;
    implicit[0] = tag::context(0);
    let tsa = crate::cert::Cert::parse(&pki.tsa).unwrap();
    let si = seq(&[
        small(1),
        seq(&[tsa.issuer.to_vec(), uint(tsa.serial)]),
        sha384.clone(),
        implicit,
        pki.tsa_key.sig_alg(HashAlg::Sha384),
        octets(&sig),
    ]);
    let sd = seq(&[
        small(3),
        set(&[sha384]),
        seq(&[oid_tlv(oid::TST_INFO), explicit(0, &octets(&tst))]),
        tlv(tag::context(0), &pki.tsa),
        set(&[si]),
    ]);
    seq(&[oid_tlv(oid::SIGNED_DATA), explicit(0, &sd)])
}

/// A PKCS #9 countersignature over `signature` at `t` by the TSA.
fn legacy(pki: &Pki, signature: &[u8], t: i64) -> Vec<u8> {
    let sha1 = seq(&[oid_tlv(oid::SHA1), tlv(tag::NULL, &[])]);
    let attrs = vec![
        seq(&[oid_tlv(oid::CONTENT_TYPE), set(&[oid_tlv(&[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x01])])]),
        seq(&[oid_tlv(oid::SIGNING_TIME), set(&[utc_time(t)])]),
        seq(&[
            oid_tlv(oid::MESSAGE_DIGEST),
            set(&[octets(Rc.digest(HashAlg::Sha1, &[signature]).unwrap().as_bytes())]),
        ]),
    ];
    let signed = set(&attrs);
    let sig = pki.tsa_key.sign(HashAlg::Sha1, &signed);
    let mut implicit = signed;
    implicit[0] = tag::context(0);
    let tsa = crate::cert::Cert::parse(&pki.tsa).unwrap();
    seq(&[
        small(1),
        seq(&[tsa.issuer.to_vec(), uint(tsa.serial)]),
        sha1,
        implicit,
        pki.tsa_key.sig_alg(HashAlg::Sha1),
        octets(&sig),
    ])
}

/// The current time of the tests: 2026-12-07 12:00 UTC.
pub fn now() -> i64 {
    at(2026, 12, 7, 12, 0, 0)
}

/// Collect a pushed string.
pub fn collect(f: impl FnOnce(&mut dyn FnMut(u16))) -> std::string::String {
    let mut v = Vec::new();
    f(&mut |u| v.push(u));
    std::string::String::from_utf16(&v).unwrap()
}
