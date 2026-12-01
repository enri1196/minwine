//! Composite-ML-DSA and Composite-ML-KEM keys (M9 Task 38 slice 3, D616 item
//! 1, as native run r3 shows them): parameter sets, the composite blobs, the
//! IRTF seed's expansion, encapsulation and decapsulation, the 26100 signing
//! refusal and verification. Every part is a composition over [`pq`]
//! (`ml-dsa`, `ml-kem`), [`ecc`] (`p256`, `p384`, `ecdsa`, `elliptic-curve`
//! ECDH, `x25519-dalek`), `sha2`, `sha3` and `shake` (D617 item 3); this
//! module writes only the encodings and the concatenations the drafts
//! define.
//!
//! **Which revisions.** r3 prints every set's blobs in full and, for each
//! Composite-ML-KEM set, a Windows encapsulation (`secret`, `ct`) made with
//! the printed key and the decapsulation of that ciphertext with its first
//! byte flipped (`tampered-secret`). Checked against every revision
//! (`target/m9/task-38/s3/scripts/cmlkem.py`, `cmldsa.py`):
//! - the KEM combiner is `draft-ietf-lamps-pq-composite-kem` -10 to -23's
//!   `SHA3-256(mlkemSS ‖ tradSS ‖ tradCT ‖ tradPK ‖ Label)` with the labels
//!   `MLKEM768-P256`, `\.//^\` (X-Wing's) and `MLKEM1024-P384` (the labels
//!   of -09 and earlier, the `QSF-*` and OID domain separators, give other
//!   secrets); both `secret` and `tampered-secret` of all three sets
//!   reproduce;
//! - the IRTF seed (`COMPMLKEMPRIVATEIRTFSEEDBLOB`) expands as
//!   `draft-irtf-cfrg-hybrid-kems` §5.5's `expandDecapsKeyG` with
//!   `draft-irtf-cfrg-concrete-hybrid-kems` -02 to -04's groups: SHAKE256 of
//!   the 32-byte seed gives the ML-KEM seed d ‖ z (64 bytes) then the
//!   group's seed (P-256 128 bytes, P-384 48, X25519 32); a NIST curve's
//!   scalar is the first `Nscalar`-byte big-endian chunk in [1, n - 1]
//!   (concrete -00's reduction mod n and -01's XOF sampling give other
//!   scalars), X25519's the seed itself, which Windows stores clamped (r3
//!   `pq3-cmlkem-768-X25519 private=...`: RFC 7748's clamping of the
//!   expanded bytes);
//! - the keys are those drafts' `SerializePublicKey` and
//!   `SerializePrivateKey` (composite-kem -10 on: "Reverted back to the
//!   private key encoding mlkemSeed ‖ tradSK"; composite-sigs -13 on): the
//!   ML-DSA or ML-KEM public key then the uncompressed X9.62 point (or the
//!   X25519 u), and the 32- or 64-byte seed then RFC 5915's `ECPrivateKey`
//!   with the named curve and without `publicKey` (or the raw X25519
//!   scalar).
//!
//! Composite-ML-DSA's signature is
//! `draft-ietf-lamps-pq-composite-sigs` -13 to -19's (the same era as
//! composite-kem -10; -09 to -12 spell the labels without `ECDSA-`):
//! M′ = `CompositeAlgorithmSignatures2025` ‖ Label ‖ len(ctx) ‖ ctx ‖ PH(M),
//! ML-DSA over M′ with the label as its context, ECDSA over M′ with the
//! set's hash, DER `Ecdsa-Sig-Value`, the two concatenated. **Not
//! observed**: Windows 26100 signs nothing (r1 to r3 `composite-mldsa-*
//! sign=0xc000000d`), so no Windows signature exists; the construction is
//! checked against the drafts' published vectors instead
//! (`asym_composite_tests`).

extern crate alloc;

use super::pq::{self, KemCall, Mode};
use super::{Blob, Family, INVALID_SIGNATURE, Rng, Stage, ecc};
use crate::curves::Id;
use crate::hash::HashAlg;
use crate::status::*;
use alloc::vec::Vec;
use digest::{ExtendableOutput, Update, XofReader};
use zeroize::Zeroize;

/// A composite parameter set (SDK `bcrypt.h`; r1 `gen-pset-cml*`,
/// `composite-*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    MlDsa44P256,
    MlDsa65P256,
    MlDsa65P384,
    MlDsa87P384,
    MlKem768P256,
    MlKem768X25519,
    MlKem1024P384,
}

/// The traditional half.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trad {
    P256,
    P384,
    X25519,
}

impl Trad {
    pub fn id(self) -> Id {
        match self {
            Trad::P256 => Id::P256,
            Trad::P384 => Id::P384,
            Trad::X25519 => Id::X25519,
        }
    }

    /// The scalar's bytes (`Nscalar`).
    pub fn scalar_len(self) -> usize {
        if self == Trad::P384 { 48 } else { 32 }
    }

    /// The public key's (and an ECDH ciphertext's) bytes: the uncompressed
    /// point (`Nelem` 65, 97), X25519's u (32).
    pub fn public_len(self) -> usize {
        match self {
            Trad::P256 => 65,
            Trad::P384 => 97,
            Trad::X25519 => 32,
        }
    }

    /// RFC 5915 `ECPrivateKey` { version 1, privateKey, [0] namedCurve }
    /// around the scalar (r3 `pq3-cml*-*-P256 private=...30310201010420...
    /// a00a06082a8648ce3d030107`, `-P384 ...303e0201010430...
    /// a00706052b81040022`); X25519's raw scalar has none.
    fn template(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Trad::P256 => (
                &[0x30, 0x31, 0x02, 0x01, 0x01, 0x04, 0x20],
                &[0xA0, 0x0A, 0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07],
            ),
            Trad::P384 => {
                (&[0x30, 0x3E, 0x02, 0x01, 0x01, 0x04, 0x30], &[0xA0, 0x07, 0x06, 0x05, 0x2B, 0x81, 0x04, 0x00, 0x22])
            }
            Trad::X25519 => (&[], &[]),
        }
    }

    /// The private key's encoding length (r1 `composite-mldsa-*
    /// private=...cbkey:83`, `96`; `composite-mlkem-* cbkey:115`, `96`,
    /// `128`, less the 32- or 64-byte seed).
    pub fn private_len(self) -> usize {
        let (a, b) = self.template();
        a.len() + self.scalar_len() + b.len()
    }

    /// The longest DER `Ecdsa-Sig-Value` (two INTEGERs of the order's
    /// length plus a sign byte): 72, 104.
    fn der_max(self) -> usize {
        2 + 2 * (3 + self.scalar_len())
    }

    /// concrete-hybrid-kems -02 to -04's `Group_T.Nseed`.
    fn seed_len(self) -> usize {
        match self {
            Trad::P256 => 128,
            Trad::P384 => 48,
            Trad::X25519 => 32,
        }
    }
}

/// The first parameter-set code of the composites in the key's flag word,
/// above [`pq::Set`]'s (so neither reads the other's).
const CODE_BASE: u32 = 0x10;

/// `CompositeAlgorithmSignatures2025` (composite-sigs -13 to -19 §2.2).
pub const PREFIX: &[u8] = b"CompositeAlgorithmSignatures2025";

impl Set {
    pub const ALL: [Set; 7] = [
        Set::MlDsa44P256,
        Set::MlDsa65P256,
        Set::MlDsa65P384,
        Set::MlDsa87P384,
        Set::MlKem768P256,
        Set::MlKem768X25519,
        Set::MlKem1024P384,
    ];

    pub fn family(self) -> Family {
        if self.ml().family() == Family::MlDsa { Family::CompositeMlDsa } else { Family::CompositeMlKem }
    }

    /// `ParameterSetName` as Windows spells it (r1 `gen-pset-cmldsa-44-...
    /// pset=44-ECDSA-P256-SHA256`, `gen-pset-cmlkem-768-X25519
    /// pset=768-X25519`; `44` and `768` alone are refused).
    pub fn name(self) -> &'static str {
        match self {
            Set::MlDsa44P256 => "44-ECDSA-P256-SHA256",
            Set::MlDsa65P256 => "65-ECDSA-P256-SHA512",
            Set::MlDsa65P384 => "65-ECDSA-P384-SHA512",
            Set::MlDsa87P384 => "87-ECDSA-P384-SHA512",
            Set::MlKem768P256 => "768-P256",
            Set::MlKem768X25519 => "768-X25519",
            Set::MlKem1024P384 => "1024-P384",
        }
    }

    /// The ML-DSA or ML-KEM half.
    pub fn ml(self) -> pq::Set {
        match self {
            Set::MlDsa44P256 => pq::Set::MlDsa44,
            Set::MlDsa65P256 | Set::MlDsa65P384 => pq::Set::MlDsa65,
            Set::MlDsa87P384 => pq::Set::MlDsa87,
            Set::MlKem768P256 | Set::MlKem768X25519 => pq::Set::MlKem768,
            Set::MlKem1024P384 => pq::Set::MlKem1024,
        }
    }

    pub fn trad(self) -> Trad {
        match self {
            Set::MlDsa44P256 | Set::MlDsa65P256 | Set::MlKem768P256 => Trad::P256,
            Set::MlKem768X25519 => Trad::X25519,
            _ => Trad::P384,
        }
    }

    /// The KEM combiner's Label (composite-kem -10 to -23 §7, concrete
    /// hybrid KEMs -02 to -04) or the signature Label (composite-sigs -13
    /// to -19 §6).
    pub fn label(self) -> &'static [u8] {
        match self {
            Set::MlDsa44P256 => b"COMPSIG-MLDSA44-ECDSA-P256-SHA256",
            Set::MlDsa65P256 => b"COMPSIG-MLDSA65-ECDSA-P256-SHA512",
            Set::MlDsa65P384 => b"COMPSIG-MLDSA65-ECDSA-P384-SHA512",
            Set::MlDsa87P384 => b"COMPSIG-MLDSA87-ECDSA-P384-SHA512",
            Set::MlKem768P256 => b"MLKEM768-P256",
            Set::MlKem768X25519 => b"\\.//^\\",
            Set::MlKem1024P384 => b"MLKEM1024-P384",
        }
    }

    /// Composite-ML-DSA's pre-hash PH (SHA-256 for 44, SHA-512 otherwise).
    pub fn prehash(self) -> HashAlg {
        if self == Set::MlDsa44P256 { HashAlg::Sha256 } else { HashAlg::Sha512 }
    }

    /// The ECDSA half's hash (`ecdsa-with-SHA256` on P-256,
    /// `ecdsa-with-SHA384` on P-384).
    pub fn trad_hash(self) -> HashAlg {
        if self.trad() == Trad::P384 { HashAlg::Sha384 } else { HashAlg::Sha256 }
    }

    fn code(self) -> u32 {
        Set::ALL.iter().position(|&s| s == self).map_or(0, |i| CODE_BASE + i as u32 + 1)
    }

    /// The set's bits in the key's flag word.
    pub fn flag(self) -> u32 {
        self.code() << pq::SET_SHIFT
    }

    /// The set a key's flag word holds.
    pub fn of_flags(flags: u32) -> Option<Set> {
        let c = (flags >> pq::SET_SHIFT) & 0xFF;
        Set::ALL.get((c.checked_sub(CODE_BASE + 1)?) as usize).copied()
    }

    /// The public key's length (r1 `composite-mldsa-* public=...cbkey:1377`,
    /// `2017`, `2049`, `2689`; `composite-mlkem-* cbkey:1249`, `1216`,
    /// `1665`).
    pub fn public_len(self) -> usize {
        self.ml().public_len() + self.trad().public_len()
    }

    /// The private key's length (the LAMPS encoding: the seed and the
    /// traditional key).
    pub fn private_len(self) -> usize {
        self.ml().seed_len() + self.trad().private_len()
    }

    /// `SignatureLength`: the ML-DSA signature and the longest DER ECDSA
    /// signature (r3 `pq3-cmldsa-* siglen=2492`, `3381`, `3413`, `4731`).
    pub fn signature_len(self) -> usize {
        if self.family() == Family::CompositeMlDsa { self.ml().signature_len() + self.trad().der_max() } else { 0 }
    }

    /// `KEMCiphertextLength`: ML-KEM's and the ephemeral public key (r1
    /// `composite-mlkem-* ciphertext-length=1153`, `1120`, `1665`).
    pub fn ciphertext_len(self) -> usize {
        if self.family() == Family::CompositeMlKem { self.ml().ciphertext_len() + self.trad().public_len() } else { 0 }
    }
}

/// The parameter set named by `cb` bytes that `read` gives (UTF-16 units),
/// as [`pq::parameter_set`] reads ML-DSA's and ML-KEM's: one of the
/// family's names exactly, its NUL counted (r1 `gen-pset-cmldsa-44-...
/// set=0x0 set-no-nul=0xc000000d`, `gen-pset-cmlkem-768-X25519 set=0x0
/// set-no-nul=0xc00000bb`); anything else Composite-ML-DSA's
/// `STATUS_INVALID_PARAMETER` (`gen-pset-cmldsa-44 set=0xc000000d`) or
/// Composite-ML-KEM's `STATUS_NOT_SUPPORTED` (`gen-pset-cmlkem-768
/// set=0xc00000bb`).
pub fn parameter_set(f: Family, cb: usize, mut read: impl FnMut(usize) -> u16) -> Result<Set, u32> {
    for s in Set::ALL.iter().copied().filter(|s| s.family() == f) {
        let n = s.name().as_bytes();
        if cb == 2 * (n.len() + 1) && n.iter().enumerate().all(|(i, &c)| read(i) == u16::from(c)) && read(n.len()) == 0
        {
            return Ok(s);
        }
    }
    Err(if f == Family::CompositeMlDsa { INVALID_PARAMETER } else { NOT_SUPPORTED })
}

// ------------------------------------------------------------ material

/// What a key holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Public = 0,
    /// The LAMPS private key (generated Composite-ML-DSA keys, imported
    /// private blobs): no IRTF seed.
    Private = 1,
    /// A Composite-ML-KEM key of an IRTF seed (generated or imported).
    Seeded = 2,
}

/// The parts of stored material: the form byte, the 32-byte IRTF seed, the
/// LAMPS private key (ML seed ‖ traditional key encoding), the public key
/// (ML public key ‖ traditional public key), each as the blobs carry them.
#[derive(Clone, Copy, Debug)]
pub struct Parts<'a> {
    pub form: Form,
    pub seed: Option<&'a [u8]>,
    pub private: Option<&'a [u8]>,
    pub public: &'a [u8],
}

/// The IRTF seed's length (r1 `composite-mlkem-* seed=...cbkey:32`).
pub const SEED_LEN: usize = 32;

/// The parts of `m`, a key of set `s`.
pub fn parts(s: Set, m: &[u8]) -> Result<Parts<'_>, u32> {
    let (form, n_seed, n_priv) = match m.first() {
        Some(0) => (Form::Public, 0, 0),
        Some(1) => (Form::Private, 0, s.private_len()),
        Some(2) => (Form::Seeded, SEED_LEN, s.private_len()),
        _ => return Err(INVALID_HANDLE),
    };
    if m.len() != 1 + n_seed + n_priv + s.public_len() {
        return Err(INVALID_HANDLE);
    }
    let seed = (n_seed > 0).then(|| &m[1..1 + n_seed]);
    let private = (n_priv > 0).then(|| &m[1 + n_seed..1 + n_seed + n_priv]);
    Ok(Parts { form, seed, private, public: &m[1 + n_seed + n_priv..] })
}

fn material(form: Form, seed: &[u8], private: &[u8], public: &[u8]) -> Result<Vec<u8>, u32> {
    let mut v = Vec::new();
    v.try_reserve_exact(1 + seed.len() + private.len() + public.len()).map_err(|_| NO_MEMORY)?;
    v.push(form as u8);
    v.extend_from_slice(seed);
    v.extend_from_slice(private);
    v.extend_from_slice(public);
    Ok(v)
}

fn concat(parts: &[&[u8]]) -> Result<Vec<u8>, u32> {
    let mut v = Vec::new();
    v.try_reserve_exact(parts.iter().map(|p| p.len()).sum()).map_err(|_| NO_MEMORY)?;
    for p in parts {
        v.extend_from_slice(p);
    }
    Ok(v)
}

/// The traditional private key's encoding of scalar `d`.
fn trad_private(t: Trad, d: &[u8]) -> Result<Vec<u8>, u32> {
    let (a, b) = t.template();
    concat(&[a, d, b])
}

/// The scalar of traditional private key encoding `enc`; another encoding
/// is `STATUS_INVALID_PARAMETER` (not observed: only Windows' own encoding
/// is).
fn trad_scalar(t: Trad, enc: &[u8]) -> Result<&[u8], u32> {
    let (a, b) = t.template();
    if enc.len() != t.private_len() || !enc.starts_with(a) || !enc.ends_with(b) {
        return Err(INVALID_PARAMETER);
    }
    Ok(&enc[a.len()..a.len() + t.scalar_len()])
}

/// [`ecc`]'s X ‖ Y of a traditional public key (or ECDH ciphertext) `pk`:
/// the uncompressed point's coordinates, X25519's u and a zero Y. Another
/// prefix or a point off the curve (or a small-order u, as Windows' X25519
/// import refuses it, D625 item 1) `STATUS_INVALID_PARAMETER` (not
/// observed).
fn point(t: Trad, pk: &[u8]) -> Result<Vec<u8>, u32> {
    if pk.len() != t.public_len() {
        return Err(INVALID_PARAMETER);
    }
    let x_y = match t {
        Trad::X25519 => concat(&[pk, &[0u8; 32]])?,
        _ if pk[0] != 0x04 => return Err(INVALID_PARAMETER),
        _ => pk[1..].to_vec(),
    };
    if !ecc::point_ok(t.id(), &x_y) {
        return Err(INVALID_PARAMETER);
    }
    Ok(x_y)
}

/// The traditional public key of scalar `d` (a NIST scalar outside [1,
/// n - 1] `STATUS_INVALID_PARAMETER`, not observed).
fn trad_public(t: Trad, d: &[u8]) -> Result<Vec<u8>, u32> {
    let x_y = ecc::public_of(t.id(), d).ok_or(INVALID_PARAMETER)?;
    match t {
        Trad::X25519 => Ok(x_y[..32].to_vec()),
        _ => concat(&[&[0x04], &x_y]),
    }
}

/// The public key of LAMPS private key `private`: the ML half from its seed
/// (FIPS 203/204 `KeyGen_internal` through [`pq::from_seed`]), the
/// traditional point from its scalar (r3: each printed private blob gives
/// the printed public blob).
fn public_of(s: Set, private: &[u8]) -> Result<Vec<u8>, u32> {
    let ml = s.ml();
    let (seed, enc) = private.split_at(ml.seed_len());
    let mut mm = pq::from_seed(ml, seed)?;
    let r = (|| {
        let mp = pq::parts(ml, &mm)?.public;
        let tp = trad_public(s.trad(), trad_scalar(s.trad(), enc)?)?;
        concat(&[mp, &tp])
    })();
    mm.zeroize();
    r
}

/// The material of LAMPS private key `private` (form [`Form::Private`]).
pub fn from_private(s: Set, private: &[u8]) -> Result<Vec<u8>, u32> {
    if private.len() != s.private_len() {
        return Err(INVALID_BUFFER_SIZE);
    }
    let public = public_of(s, private)?;
    material(Form::Private, &[], private, &public)
}

/// The LAMPS private key of IRTF seed `seed` (hybrid-kems §5.5
/// `expandDecapsKeyG`, concrete hybrid KEMs -02 to -04): SHAKE256(seed)
/// gives the ML-KEM seed d ‖ z, then the group's seed; P-256 and P-384 take
/// its first `Nscalar`-byte chunk in [1, n - 1] (`RandomScalar`'s
/// rejection sampling; none `STATUS_INTERNAL_ERROR`, probability below
/// 2^-128), X25519 its 32 bytes, clamped as Windows stores them (r3
/// `pq3-cmlkem-768-X25519`).
pub fn expand(s: Set, seed: &[u8]) -> Result<Vec<u8>, u32> {
    let t = s.trad();
    let mut x = [0u8; 64 + 128];
    let n = 64 + t.seed_len();
    let mut h = shake::Shake256::default();
    h.update(seed);
    h.finalize_xof().read(&mut x[..n]);
    let (ml_seed, st) = x[..n].split_at(64);
    let mut d = [0u8; 48];
    let k = t.scalar_len();
    let found = match t {
        Trad::X25519 => {
            d[..32].copy_from_slice(&st[..32]);
            d[0] &= 248;
            d[31] &= 127;
            d[31] |= 64;
            true
        }
        _ => st.chunks_exact(k).any(|c| {
            d[..k].copy_from_slice(c);
            ecc::public_of(t.id(), c).is_some()
        }),
    };
    let r = if found {
        trad_private(t, &d[..k]).and_then(|mut enc| {
            let v = concat(&[ml_seed, &enc]);
            enc.zeroize();
            v
        })
    } else {
        Err(INTERNAL_ERROR)
    };
    x.zeroize();
    d.zeroize();
    r
}

const INTERNAL_ERROR: u32 = 0xC000_00E5;

/// The material of IRTF seed `seed` (form [`Form::Seeded`]).
pub fn from_seed(s: Set, seed: &[u8]) -> Result<Vec<u8>, u32> {
    if seed.len() != SEED_LEN || s.family() != Family::CompositeMlKem {
        return Err(INVALID_BUFFER_SIZE);
    }
    let mut private = expand(s, seed)?;
    let r = public_of(s, &private).and_then(|public| material(Form::Seeded, seed, &private, &public));
    private.zeroize();
    r
}

/// A new key of set `s` from Task 35's source (`BCryptFinalizeKeyPair`): a
/// Composite-ML-KEM key from a fresh IRTF seed (r3 `pq3-cmlkem-*`: a
/// generated key exports a seed blob that expands to its private blob); a
/// Composite-ML-DSA key from a fresh ML-DSA seed and a fresh ECDSA key
/// (composite-sigs §3.1 `KeyGen`; it exports no seed, r1 `seed=st:0xc000000d`).
pub fn generate(s: Set, rng: &mut Rng) -> Result<Vec<u8>, u32> {
    if s.family() == Family::CompositeMlKem {
        let mut seed = [0u8; SEED_LEN];
        rng.bytes(&mut seed)?;
        let r = from_seed(s, &seed);
        seed.zeroize();
        return r;
    }
    let t = s.trad();
    let mut seed = [0u8; 32];
    rng.bytes(&mut seed)?;
    let mut e = ecc::generate(t.id(), rng)?;
    let f = ecc::field_len(t.id());
    let r = trad_private(t, &e[2 * f..3 * f]).and_then(|mut enc| {
        let mut private = concat(&[&seed, &enc])?;
        enc.zeroize();
        let r = from_private(s, &private);
        private.zeroize();
        r
    });
    seed.zeroize();
    e.zeroize();
    r
}

// ------------------------------------------------------------ blobs

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Public,
    Private,
    Seed,
}

/// The magics (r1 `composite-mldsa-* public=magic:0x4b504d43
/// private=magic:0x4b534d43`, `composite-mlkem-* public=magic:0x504b4d43
/// private=magic:0x524b4d43 seed=magic:0x534b4d43`).
pub mod magic {
    /// 'CMPK'.
    pub const DSA_PUBLIC: u32 = 0x4B50_4D43;
    /// 'CMSK'.
    pub const DSA_PRIVATE: u32 = 0x4B53_4D43;
    /// 'CMKP'.
    pub const KEM_PUBLIC: u32 = 0x504B_4D43;
    /// 'CMKR'.
    pub const KEM_PRIVATE: u32 = 0x524B_4D43;
    /// 'CMKS'.
    pub const KEM_SEED: u32 = 0x534B_4D43;
}

/// Blob `b` on family `f`: its kind and magic. Composite-ML-DSA takes the
/// `PQDSA*` names (r1 `composite-mldsa-*`) but no seed
/// (`seed=st:0xc000000d`), and refuses other names
/// `STATUS_INVALID_PARAMETER` as ML-DSA does; Composite-ML-KEM takes the
/// `COMPMLKEM*` names and refuses others `STATUS_NOT_SUPPORTED` (r1
/// `composite-mlkem-* mlkem-public=st:0xc00000bb`); the symmetric names are
/// `STATUS_NOT_SUPPORTED`.
fn kind(f: Family, b: Blob) -> Result<(Kind, u32), u32> {
    Ok(match (f, b) {
        (_, Blob::Symmetric) => return Err(NOT_SUPPORTED),
        (Family::CompositeMlDsa, Blob::PqDsaPublic) => (Kind::Public, magic::DSA_PUBLIC),
        (Family::CompositeMlDsa, Blob::PqDsaPrivate) => (Kind::Private, magic::DSA_PRIVATE),
        (Family::CompositeMlDsa, _) => return Err(INVALID_PARAMETER),
        (Family::CompositeMlKem, Blob::CompMlKemPublic) => (Kind::Public, magic::KEM_PUBLIC),
        (Family::CompositeMlKem, Blob::CompMlKemPrivate) => (Kind::Private, magic::KEM_PRIVATE),
        (Family::CompositeMlKem, Blob::CompMlKemSeed) => (Kind::Seed, magic::KEM_SEED),
        _ => return Err(NOT_SUPPORTED),
    })
}

/// `BCryptExportKey` of a key of set `s` with material `m` as `b` (r3
/// `pq3-cml*`, every blob in full): the `BCRYPT_PARAMETER_SET_KEY_BLOB`
/// header and the name as ML-DSA's and ML-KEM's, then the key. A private or
/// seed blob of a public key `STATUS_INVALID_PARAMETER`, a seed blob of a
/// key without a seed (an imported LAMPS private key) `STATUS_NOT_SUPPORTED`
/// (ML-KEM's rules, not observed for the composites).
pub fn export(s: Set, m: &[u8], b: Blob) -> Result<Vec<u8>, u32> {
    let (k, mg) = kind(s.family(), b)?;
    let p = parts(s, m)?;
    let key = match k {
        Kind::Public => p.public,
        Kind::Private => p.private.ok_or(INVALID_PARAMETER)?,
        Kind::Seed => match p.form {
            Form::Seeded => p.seed.ok_or(INVALID_HANDLE)?,
            Form::Private => return Err(NOT_SUPPORTED),
            Form::Public => return Err(INVALID_PARAMETER),
        },
    };
    pq::write_blob(mg, s.name(), key)
}

fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// `BCryptImportKeyPair` of blob `b` into a composite handle of family `f`,
/// checked as [`pq::import`] checks ML-DSA's and ML-KEM's: the name
/// ([`kind`]); a short input, another magic (r1 `pqblob-cross
/// mldsa-into-composite=0xc000000d`, an ML-DSA blob) or lengths past the
/// input `STATUS_INVALID_PARAMETER`; the parameter set
/// ([`parameter_set`]); cbKey other than the set's
/// `STATUS_INVALID_BUFFER_SIZE`; then the key: a public key's ML-KEM half
/// FIPS 203's modulus check (`STATUS_UNSUCCESSFUL`) and its traditional
/// point ([`point`]); a private key's traditional encoding ([`trad_scalar`])
/// and scalar; a seed expanded ([`expand`]). r3 re-imports every printed
/// blob (`*-reimport=0x0 *-reexport-same=yes`); the refusals are not
/// observed.
pub fn import(f: Family, b: Blob, input: &[u8]) -> Result<(Set, Stage, Vec<u8>), u32> {
    let (k, mg) = kind(f, b)?;
    if input.len() < pq::HEADER || word(input, 0) != mg {
        return Err(INVALID_PARAMETER);
    }
    let cps = word(input, 4) as usize;
    let ck = word(input, 8) as usize;
    if (input.len() as u64) < pq::HEADER as u64 + cps as u64 + ck as u64 {
        return Err(INVALID_PARAMETER);
    }
    let name = &input[pq::HEADER..pq::HEADER + cps];
    let s = parameter_set(f, cps, |i| {
        if 2 * i + 1 < name.len() { u16::from_le_bytes([name[2 * i], name[2 * i + 1]]) } else { 0xFFFF }
    })?;
    let want = match k {
        Kind::Public => s.public_len(),
        Kind::Private => s.private_len(),
        Kind::Seed => SEED_LEN,
    };
    if ck != want {
        return Err(INVALID_BUFFER_SIZE);
    }
    let key = &input[pq::HEADER + cps..pq::HEADER + cps + ck];
    let m = match k {
        Kind::Public => {
            let (mp, tp) = key.split_at(s.ml().public_len());
            pq::check_public(s.ml(), mp)?;
            point(s.trad(), tp)?;
            material(Form::Public, &[], &[], key)?
        }
        Kind::Private => from_private(s, key)?,
        Kind::Seed => from_seed(s, key)?,
    };
    let stage = if k == Kind::Public { Stage::Public } else { Stage::Private };
    Ok((s, stage, m))
}

// ------------------------------------------------------------ properties

/// A composite key's property once `AlgorithmName`, `ProviderHandle` and
/// `PrimitiveType` are answered (r3 `pq3-cml*`): `ParameterSetName`;
/// Composite-ML-DSA's `SignatureLength` ([`Set::signature_len`]),
/// Composite-ML-KEM's `KEMSharedSecretLength` (32) and
/// `KEMCiphertextLength`; `PublicKeyLength` (the public key in bits:
/// `publen=11016`, `9992`); `KeyLength` `STATUS_NOT_SUPPORTED` on both
/// (`keylength=st:0xc00000bb`); a key without a parameter set
/// `STATUS_INVALID_HANDLE` (r1 `gen-pset-cml* pset-before=st:0xc0000008`);
/// every other name `STATUS_NOT_SUPPORTED`.
///
/// A key without a parameter set answers every one of these names, and
/// every other, `STATUS_INVALID_HANDLE`, except Composite-ML-KEM's
/// `KEMSharedSecretLength`, which is 32 already (Task 39's config probe r1
/// `props-pending-Composite-ML-DSA`, `props-pending-Composite-ML-KEM`,
/// D635 item 11).
pub fn property(f: Family, flags: u32, prop: crate::prop::Prop) -> Result<crate::prop::Answer, u32> {
    use crate::prop::{Answer, Prop};
    let set = || Set::of_flags(flags).ok_or(INVALID_HANDLE);
    let dsa = f == Family::CompositeMlDsa;
    match prop {
        Prop::ParameterSetName => Ok(Answer::Spelled(set()?.name(), 0)),
        Prop::SignatureLength if dsa => Ok(Answer::Dword(set()?.signature_len() as u32)),
        Prop::PublicKeyLength => Ok(Answer::Dword(8 * set()?.public_len() as u32)),
        Prop::KEMSharedSecretLength if !dsa => Ok(Answer::Dword(pq::SECRET_LEN as u32)),
        Prop::KEMCiphertextLength if !dsa => Ok(Answer::Dword(set()?.ciphertext_len() as u32)),
        _ => set().and(Err(NOT_SUPPORTED)),
    }
}

// ------------------------------------------------------------ Composite-ML-KEM

/// SHA3-256(mlkemSS ‖ tradSS ‖ tradCT ‖ tradPK ‖ Label) (composite-kem -10
/// to -23 §3.3 `KemCombiner`; hybrid-kems §5.5's C2PRI combiner).
fn combine(s: Set, mss: &[u8], tss: &[u8], tct: &[u8], tpk: &[u8]) -> [u8; pq::SECRET_LEN] {
    let mut out = [0u8; pq::SECRET_LEN];
    HashAlg::Sha3_256.digest(&[mss, tss, tct, tpk, s.label()], &mut out);
    out
}

/// Composite-ML-KEM `Encaps` with key `s`/`m` (r3 `pq3-cmlkem-kem-*
/// encaps=0x0 secret-res=32 ct-res=1153`, a public-only copy alike
/// `public-encaps=0x0`): FIPS 203 `ML-KEM.Encaps` ([`pq::encapsulate`]),
/// an ephemeral traditional key from Task 35's source ([`ecc::generate`])
/// whose public key is the traditional ciphertext and whose agreement with
/// the key's point is the traditional secret, then [`combine`]. The
/// ciphertext (ML-KEM's, then the traditional) and the secret.
pub fn encapsulate(s: Set, m: &[u8], rng: &mut Rng) -> Result<(Vec<u8>, [u8; pq::SECRET_LEN]), u32> {
    let p = parts(s, m)?;
    let (ml, t) = (s.ml(), s.trad());
    let (ek, tpk) = p.public.split_at(ml.public_len());
    let (mct, mut mss) = pq::encapsulate(ml, &pq::public_material(ml, ek)?, rng)?;
    let peer = point(t, tpk)?;
    let mut e = ecc::generate(t.id(), rng)?;
    let f = ecc::field_len(t.id());
    let tct = match t {
        Trad::X25519 => e[..32].to_vec(),
        _ => concat(&[&[0x04], &e[..2 * f]])?,
    };
    let r = ecc::agree(t.id(), &e[2 * f..3 * f], &peer).and_then(|mut tss| {
        let ss = combine(s, &mss, &tss, &tct, tpk);
        tss.zeroize();
        Ok((concat(&[&mct, &tct])?, ss))
    });
    e.zeroize();
    mss.zeroize();
    r
}

/// Composite-ML-KEM `Decaps` of ciphertext `ct` with key `s`/`m` (r3
/// `pq3-cmlkem-kem-* decaps=0x0 decaps-same=yes`; r3's `secret` is this of
/// its `ct` and its private key): a public key `STATUS_INVALID_PARAMETER`
/// (`public-decaps=0xc000000d`), a ciphertext of another length
/// `STATUS_INVALID_BUFFER_SIZE` (ML-KEM's rule); FIPS 203 `ML-KEM.Decaps`
/// of the ML-KEM part from the key's seed (a changed ciphertext gives its
/// implicit-rejection secret, combined as any other: r3
/// `decaps-tampered=0x0 tampered-secret=...`, reproduced), the
/// agreement of the key's scalar with the traditional part (a point off the
/// curve `STATUS_INVALID_PARAMETER`, not observed), then [`combine`].
pub fn decapsulate(s: Set, m: &[u8], ct: &[u8]) -> Result<[u8; pq::SECRET_LEN], u32> {
    let p = parts(s, m)?;
    let Some(private) = p.private else { return Err(INVALID_PARAMETER) };
    if ct.len() != s.ciphertext_len() {
        return Err(INVALID_BUFFER_SIZE);
    }
    let (ml, t) = (s.ml(), s.trad());
    let (mct, tct) = ct.split_at(ml.ciphertext_len());
    let (seed, enc) = private.split_at(ml.seed_len());
    let peer = point(t, tct)?;
    let mut mm = pq::from_seed(ml, seed)?;
    let r = pq::decapsulate(ml, &mm, mct);
    mm.zeroize();
    let mut mss = r?;
    let r = ecc::agree(t.id(), trad_scalar(t, enc)?, &peer).map(|mut tss| {
        let ss = combine(s, &mss, &tss, tct, &p.public[ml.public_len()..]);
        tss.zeroize();
        ss
    });
    mss.zeroize();
    r
}

/// [`pq::encapsulate_args`] with the set's ciphertext length.
pub fn encapsulate_args(
    s: Set,
    pcbs_null: bool,
    pcbc_null: bool,
    flags: u32,
    secret: Option<u32>,
    ct: Option<u32>,
) -> Result<KemCall, u32> {
    pq::encapsulate_args_len(s.ciphertext_len(), pcbs_null, pcbc_null, flags, secret, ct)
}

/// [`pq::decapsulate_args`] with the set's ciphertext length.
pub fn decapsulate_args(
    s: Set,
    stage: Stage,
    pcb_null: bool,
    flags: u32,
    ct: Option<u32>,
    secret: Option<u32>,
) -> Result<KemCall, u32> {
    pq::decapsulate_args_len(s.ciphertext_len(), stage, pcb_null, flags, ct, secret)
}

// ------------------------------------------------------------ Composite-ML-DSA

/// `BCryptSignHash` on a Composite-ML-DSA key of set `s` once the key is
/// known, as ML-DSA's ([`pq::sign`]): a size query answers
/// [`Set::signature_len`], a short buffer `STATUS_BUFFER_TOO_SMALL`, and
/// every signing call `STATUS_INVALID_PARAMETER` (r1 to r3
/// `composite-mldsa-* sign=0xc000000d sign-ctx=0xc000000d
/// sign-prehash=0xc000000d`, with a buffer longer than the signature).
/// Windows 26100 signs nothing with Composite-ML-DSA, and neither does
/// minwine.
pub fn sign(s: Set, output_null: bool, cb_output: u32) -> (u32, u32) {
    let size = s.signature_len() as u32;
    if output_null {
        (SUCCESS, size)
    } else if cb_output < size {
        (BUFFER_TOO_SMALL, 0)
    } else {
        (INVALID_PARAMETER, 0)
    }
}

/// M′ = Prefix ‖ Label ‖ len(ctx) ‖ ctx ‖ PH(M) (composite-sigs -13 to -19
/// §2.2 and §3.2 step 2).
pub fn message_representative(s: Set, ctx: &[u8], msg: &[u8]) -> Result<Vec<u8>, u32> {
    if ctx.len() > 255 {
        return Err(INVALID_PARAMETER);
    }
    let mut ph = [0u8; 64];
    let n = s.prehash().digest(&[msg], &mut ph);
    concat(&[PREFIX, s.label(), &[ctx.len() as u8], ctx, &ph[..n]])
}

/// The ECDSA half's digest of M′.
fn trad_digest(s: Set, mp: &[u8]) -> Vec<u8> {
    let mut h = [0u8; 48];
    let n = s.trad_hash().digest(&[mp], &mut h);
    h[..n].to_vec()
}

/// RFC 3279 §2.2.3 `Ecdsa-Sig-Value` (DER) of fixed-width r ‖ s (P-256 or
/// P-384), through the `ecdsa` crate's `der` encoding.
pub fn der_signature(rs: &[u8]) -> Vec<u8> {
    fn on<C>(rs: &[u8]) -> Vec<u8>
    where
        C: ecdsa::EcdsaCurve + elliptic_curve::CurveArithmetic,
        ecdsa::der::MaxSize<C>: elliptic_curve::array::ArraySize,
        <elliptic_curve::FieldBytesSize<C> as core::ops::Add>::Output:
            core::ops::Add<ecdsa::der::MaxOverhead> + elliptic_curve::array::ArraySize,
    {
        match ecdsa::Signature::<C>::from_slice(rs) {
            Ok(s) => s.to_der().as_bytes().to_vec(),
            Err(_) => Vec::new(),
        }
    }
    match rs.len() {
        64 => on::<p256::NistP256>(rs),
        96 => on::<p384::NistP384>(rs),
        _ => Vec::new(),
    }
}

/// The fixed-width r ‖ s (each `n` bytes, P-256 or P-384) of a DER
/// `Ecdsa-Sig-Value`, or `None` for anything but strict DER of a valid
/// signature (the `ecdsa` crate's decoding).
pub fn raw_signature(der: &[u8], n: usize) -> Option<Vec<u8>> {
    fn on<C>(der: &[u8]) -> Option<Vec<u8>>
    where
        C: ecdsa::EcdsaCurve + elliptic_curve::CurveArithmetic,
        ecdsa::der::MaxSize<C>: elliptic_curve::array::ArraySize,
        <elliptic_curve::FieldBytesSize<C> as core::ops::Add>::Output:
            core::ops::Add<ecdsa::der::MaxOverhead> + elliptic_curve::array::ArraySize,
    {
        ecdsa::Signature::<C>::from_der(der).ok().map(|s| s.to_bytes().to_vec())
    }
    match n {
        32 => on::<p256::NistP256>(der),
        48 => on::<p384::NistP384>(der),
        _ => None,
    }
}

/// Composite-ML-DSA `Verify` (composite-sigs -13 to -19 §3.3) of signature
/// `sig` over message `msg` with application context `ctx`, key `s`/`m`:
/// ML-DSA's `Verify` of M′ with the Label as its context ([`pq::verify`]),
/// then ECDSA's of M′ with the set's hash ([`ecc::verify`]). **Not
/// observed**: no Windows composite signature exists (26100 signs none);
/// the statuses follow ML-DSA's (D624 items 6 and 7, [`pq::verify`]): a
/// context over 255 bytes, a signature longer than [`Set::signature_len`]
/// or no longer than the ML-DSA part `STATUS_INVALID_PARAMETER`; a part that
/// does not decode or does not verify `STATUS_INVALID_SIGNATURE`.
pub fn verify(s: Set, m: &[u8], ctx: &[u8], msg: &[u8], sig: &[u8]) -> Result<(), u32> {
    let p = parts(s, m)?;
    let (ml, t) = (s.ml(), s.trad());
    let n = ml.signature_len();
    if ctx.len() > 255 || sig.len() <= n || sig.len() > s.signature_len() {
        return Err(INVALID_PARAMETER);
    }
    let mp = message_representative(s, ctx, msg)?;
    let (mpk, tpk) = p.public.split_at(ml.public_len());
    pq::verify(ml, &pq::public_material(ml, mpk)?, Mode::Pure(s.label()), &mp, &sig[..n])?;
    let rs = raw_signature(&sig[n..], t.scalar_len()).ok_or(INVALID_SIGNATURE)?;
    let x_y = point(t, tpk).map_err(|_| INVALID_HANDLE)?;
    ecc::verify(t.id(), &x_y, &trad_digest(s, &mp), &rs)
}

/// Composite-ML-DSA `Sign` (composite-sigs -13 to -19 §3.2) with key
/// `s`/`m`: ML-DSA's deterministic signature of M′ with the Label as its
/// context, ECDSA's (hedged with `rng`) in DER. bcrypt.dll never calls it
/// (26100 refuses to sign, [`sign`]); the host tests make the fixtures a
/// conformance case gives Windows to verify.
#[cfg(test)]
pub(crate) fn sign_message(s: Set, m: &[u8], ctx: &[u8], msg: &[u8], rng: &mut Rng) -> Result<Vec<u8>, u32> {
    use ml_dsa::{MlDsa44, MlDsa65, MlDsa87};
    let p = parts(s, m)?;
    let private = p.private.ok_or(INVALID_PARAMETER)?;
    let (ml, t) = (s.ml(), s.trad());
    let (seed, enc) = private.split_at(ml.seed_len());
    let mp = message_representative(s, ctx, msg)?;
    let xi: &ml_dsa::Seed = seed.try_into().map_err(|_| INVALID_HANDLE)?;
    let ms = match ml {
        pq::Set::MlDsa44 => ml_dsa::ExpandedSigningKey::<MlDsa44>::from_seed(xi)
            .sign_deterministic(&mp, s.label())
            .map(|g| g.encode().to_vec()),
        pq::Set::MlDsa65 => ml_dsa::ExpandedSigningKey::<MlDsa65>::from_seed(xi)
            .sign_deterministic(&mp, s.label())
            .map(|g| g.encode().to_vec()),
        _ => ml_dsa::ExpandedSigningKey::<MlDsa87>::from_seed(xi)
            .sign_deterministic(&mp, s.label())
            .map(|g| g.encode().to_vec()),
    }
    .map_err(|_| INVALID_PARAMETER)?;
    let rs = ecc::sign(t.id(), trad_scalar(t, enc)?, &trad_digest(s, &mp), rng)?;
    concat(&[&ms, &der_signature(&rs)])
}
