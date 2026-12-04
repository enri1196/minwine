//! ML-DSA (FIPS 204) and ML-KEM (FIPS 203) keys (M9 Task 38 slice 2b, D624
//! items 1 and 9, as native runs r1 and r2 observe them): parameter sets,
//! `BCRYPT_PQDSA_KEY_BLOB` / `BCRYPT_MLKEM_KEY_BLOB` translation with checked
//! lengths, generation from seeds, ML-KEM encapsulation and decapsulation, and
//! ML-DSA verification, over RustCrypto's `ml-dsa` and `ml-kem` (the user's
//! decision of 2026-12-01, D624 item 1). No lattice arithmetic is written
//! here; this module checks lengths and encodings and calls the crates.
//!
//! A key's material is minwine's own layout (it never leaves the key
//! object): a form byte ([`Form`]), then the seed (a seeded private key:
//! FIPS 204's 32-byte xi, FIPS 203's 64-byte d || z), the expanded private
//! key (FIPS 204 `skEncode`, FIPS 203's dk = dk_pke || ek || H(ek) || z) for
//! a private key, and the public key (FIPS 204 `pkEncode`, FIPS 203's ek).
//! The exported blobs are these byte strings behind the blob header (r1
//! `pqblob-*-layout`).
//!
//! The parameter set lives in the key's flag word ([`Set::flag`]); a
//! pending key without one answers `STATUS_INVALID_HANDLE` to
//! `ParameterSetName` and to `BCryptFinalizeKeyPair` (r1
//! `gen-pset-mldsa-none pset-before=st:0xc0000008 fin=0xc0000008`).

extern crate alloc;

use super::{Blob, Family, Hash, INVALID_SIGNATURE, Rng, Stage};
use crate::hash::HashAlg;
use crate::status::*;
use alloc::vec::Vec;
use ml_dsa::signature::Keypair;
use ml_dsa::{MlDsa44, MlDsa65, MlDsa87, MlDsaParams};
use ml_kem::{Decapsulate, KeyExport, MlKem512, MlKem768, MlKem1024};
use nt_types::abi::Plain;
use zeroize::Zeroize;

/// A parameter set (r1 `gen-pset-*`, `pqblob-*-layout pset=`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    MlDsa44,
    MlDsa65,
    MlDsa87,
    MlKem512,
    MlKem768,
    MlKem1024,
}

impl Set {
    pub const ALL: [Set; 6] = [Set::MlDsa44, Set::MlDsa65, Set::MlDsa87, Set::MlKem512, Set::MlKem768, Set::MlKem1024];

    pub fn family(self) -> Family {
        match self {
            Set::MlDsa44 | Set::MlDsa65 | Set::MlDsa87 => Family::MlDsa,
            _ => Family::MlKem,
        }
    }

    /// `ParameterSetName` as Windows spells it (r1 `gen-pset-mldsa-44 ...
    /// pset=44`, `gen-pset-mlkem-768 ... pset=768`; `ML-DSA-44` and `44` on
    /// ML-KEM are refused).
    pub fn name(self) -> &'static str {
        match self {
            Set::MlDsa44 => "44",
            Set::MlDsa65 => "65",
            Set::MlDsa87 => "87",
            Set::MlKem512 => "512",
            Set::MlKem768 => "768",
            Set::MlKem1024 => "1024",
        }
    }

    fn code(self) -> u32 {
        Set::ALL.iter().position(|&s| s == self).map_or(0, |i| i as u32 + 1)
    }

    /// The set's bits in the key's flag word.
    pub fn flag(self) -> u32 {
        self.code() << SET_SHIFT
    }

    /// The set a key's flag word holds.
    pub fn of_flags(flags: u32) -> Option<Set> {
        let c = (flags >> SET_SHIFT) & 0xFF;
        Set::ALL.get((c as usize).checked_sub(1)?).copied()
    }

    /// FIPS 204 `pkEncode` / FIPS 203 ek length (r1 `pqblob-mldsa44-layout
    /// cbkey=1312`, `-mldsa65 1952`, `-mldsa87 2592`, `-mlkem512 800`,
    /// `-mlkem768 1184`, `-mlkem1024 1568`).
    pub fn public_len(self) -> usize {
        match self {
            Set::MlDsa44 => 1312,
            Set::MlDsa65 => 1952,
            Set::MlDsa87 => 2592,
            Set::MlKem512 => 800,
            Set::MlKem768 => 1184,
            Set::MlKem1024 => 1568,
        }
    }

    /// The expanded private key's length (r1 `priv-cbkey=2560`, `4032`,
    /// `4896`, `1632`, `2400`, `3168`).
    pub fn private_len(self) -> usize {
        match self {
            Set::MlDsa44 => 2560,
            Set::MlDsa65 => 4032,
            Set::MlDsa87 => 4896,
            Set::MlKem512 => 1632,
            Set::MlKem768 => 2400,
            Set::MlKem1024 => 3168,
        }
    }

    /// The seed's length (r1 `seed-cbkey=32` for ML-DSA, `64` for ML-KEM).
    pub fn seed_len(self) -> usize {
        if self.family() == Family::MlDsa { 32 } else { 64 }
    }

    /// FIPS 204's signature length (r1 `props-mldsa44 SignatureLength=2420`,
    /// `mldsa-mldsa65-pure res=3309`, `mldsa-mldsa87-pure res=4627`).
    pub fn signature_len(self) -> usize {
        match self {
            Set::MlDsa44 => 2420,
            Set::MlDsa65 => 3309,
            Set::MlDsa87 => 4627,
            _ => 0,
        }
    }

    /// FIPS 203's ciphertext length (r1 `kem-mlkem512 ciphertext-length=768`,
    /// `-mlkem768 1088`, `-mlkem1024 1568`).
    pub fn ciphertext_len(self) -> usize {
        match self {
            Set::MlKem512 => 768,
            Set::MlKem768 => 1088,
            Set::MlKem1024 => 1568,
            _ => 0,
        }
    }

    /// `KeyLength`: ML-DSA's expanded private key in bits (r1
    /// `props-mldsa44 KeyLength=20480`, `gen-pset-mldsa-44 keylength=20480`;
    /// 65 and 87 by the same rule, not observed); ML-KEM answers none (r1
    /// `props-mlkem768 KeyLength=st:0xc00000bb`).
    pub fn key_bits(self) -> u32 {
        if self.family() == Family::MlDsa { 8 * self.private_len() as u32 } else { 0 }
    }
}

/// The shift of [`Set::code`] in the key's flag word.
pub const SET_SHIFT: u32 = 8;

/// FIPS 203's shared secret length (r1 `kem-* secret-length=32`).
pub const SECRET_LEN: usize = 32;

/// The blob magics (SDK `bcrypt.h`; r1 `pqblob-*-layout`).
pub mod magic {
    /// `BCRYPT_PQDSA_PUBLIC_MAGIC` 'DSPK'.
    pub const DSA_PUBLIC: u32 = 0x4B50_5344;
    /// `BCRYPT_PQDSA_PRIVATE_MAGIC` 'DSSK'.
    pub const DSA_PRIVATE: u32 = 0x4B53_5344;
    /// `BCRYPT_PQDSA_PRIVATE_SEED_MAGIC` 'DSSS'.
    pub const DSA_SEED: u32 = 0x5353_5344;
    /// `BCRYPT_MLKEM_PUBLIC_MAGIC` 'MLKP'.
    pub const KEM_PUBLIC: u32 = 0x504B_4C4D;
    /// `BCRYPT_MLKEM_PRIVATE_MAGIC` 'MLKR'.
    pub const KEM_PRIVATE: u32 = 0x524B_4C4D;
    /// `BCRYPT_MLKEM_PRIVATE_SEED_MAGIC` 'MLKS'.
    pub const KEM_SEED: u32 = 0x534B_4C4D;
    // The composite blobs' magics are `composite::magic`'s.
}

nt_types::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `BCRYPT_PQDSA_KEY_BLOB` and `BCRYPT_MLKEM_KEY_BLOB` (the SDK's
    /// `bcrypt.h` as microsoft/win32metadata republishes it, D618; mingw-w64
    /// has neither): dwMagic, cbParameterSet, cbKey, then the parameter
    /// set's UTF-16 name and the key (r1 `pqblob-*-layout`). The composite
    /// blobs have the same header. A blob header (D688 rule 12): built by
    /// [`write_blob`] and parsed by [`blob_lengths`] as bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PqKeyBlob {
        pub magic: u32 = 0,
        pub cb_parameter_set: u32 = 4,
        pub cb_key: u32 = 8,
    }
}

/// `sizeof(BCRYPT_PQDSA_KEY_BLOB)` (dwMagic, cbParameterSet, cbKey).
pub const HEADER: usize = PqKeyBlob::SIZE;

/// The status a parameter set name the family does not know answers:
/// ML-DSA `STATUS_INVALID_PARAMETER` (r1 `gen-pset-mldsa-768 set=0xc000000d`,
/// `pqblob-mldsa44-malformed pset-other=0xc000000d`), ML-KEM
/// `STATUS_NOT_SUPPORTED` (r1 `gen-pset-mlkem-44 set=0xc00000bb`,
/// `pqblob-mlkem512-malformed pset-other=0xc00000bb`).
fn unknown_set(f: Family) -> u32 {
    if f == Family::MlDsa { INVALID_PARAMETER } else { NOT_SUPPORTED }
}

/// The parameter set named by `cb` bytes that `read` gives (UTF-16 units):
/// one of the family's names exactly, its NUL counted in `cb` (r1
/// `gen-pset-mldsa-44 set=0x0 set-no-nul=0xc000000d`, `gen-pset-mlkem-768
/// set=0x0 set-no-nul=0xc00000bb`); anything else [`unknown_set`].
pub fn parameter_set(f: Family, cb: usize, mut read: impl FnMut(usize) -> u16) -> Result<Set, u32> {
    for s in Set::ALL.iter().copied().filter(|s| s.family() == f) {
        let n = s.name().as_bytes();
        if cb == 2 * (n.len() + 1) && n.iter().enumerate().all(|(i, &c)| read(i) == u16::from(c)) && read(n.len()) == 0
        {
            return Ok(s);
        }
    }
    Err(unknown_set(f))
}

// ------------------------------------------------------------ material

/// What a key holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Public = 0,
    /// Imported from an expanded private blob: no seed (r1
    /// `pqblob-mldsa44-private-import export-seed=0xc00000bb`).
    Expanded = 1,
    Seeded = 2,
}

/// The parts of stored material.
#[derive(Clone, Copy, Debug)]
pub struct Parts<'a> {
    pub form: Form,
    pub seed: Option<&'a [u8]>,
    pub private: Option<&'a [u8]>,
    pub public: &'a [u8],
}

/// The parts of `m`, a key of set `s`.
pub fn parts(s: Set, m: &[u8]) -> Result<Parts<'_>, u32> {
    let (form, n_seed, n_priv) = match m.first() {
        Some(0) => (Form::Public, 0, 0),
        Some(1) => (Form::Expanded, 0, s.private_len()),
        Some(2) => (Form::Seeded, s.seed_len(), s.private_len()),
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

/// Run `$e` with `$P` the ML-KEM parameter set type of `$s` (an ML-DSA
/// set is `STATUS_INVALID_HANDLE`: never stored on an ML-KEM key).
macro_rules! kem {
    ($s:expr, $P:ident => $e:expr) => {
        match $s {
            Set::MlKem512 => {
                type $P = MlKem512;
                $e
            }
            Set::MlKem768 => {
                type $P = MlKem768;
                $e
            }
            Set::MlKem1024 => {
                type $P = MlKem1024;
                $e
            }
            _ => Err(INVALID_HANDLE),
        }
    };
}

/// Run `$e` with `$P` the ML-DSA parameter set type of `$s`.
macro_rules! dsa {
    ($s:expr, $P:ident => $e:expr) => {
        match $s {
            Set::MlDsa44 => {
                type $P = MlDsa44;
                $e
            }
            Set::MlDsa65 => {
                type $P = MlDsa65;
                $e
            }
            Set::MlDsa87 => {
                type $P = MlDsa87;
                $e
            }
            _ => Err(INVALID_HANDLE),
        }
    };
}

/// The material of form `$form` holding `$seed` and decapsulation key
/// `$dk`'s FIPS 203 expanded dk and ek.
macro_rules! kem_material {
    ($form:expr, $seed:expr, $dk:expr) => {{
        // FIPS 203's dk = dk_pke || ek || H(ek) || z: the crate marks the
        // expanded form deprecated in favour of seeds, but Windows exports
        // it (`MLKEMPRIVATEBLOB`).
        #[allow(deprecated)]
        let mut private = ml_kem::ExpandedKeyEncoding::to_expanded_bytes(&$dk);
        let public = $dk.encapsulation_key().to_bytes();
        let r = material($form, $seed, &private, &public);
        private.as_mut_slice().zeroize();
        r
    }};
}

/// The key of `seed` (FIPS 204 `ML-DSA.KeyGen_internal`, FIPS 203
/// `ML-KEM.KeyGen_internal` through the crates): seed, expanded private
/// key and public key (r2's fixtures: the printed seeds give the printed
/// public keys).
pub fn from_seed(s: Set, seed: &[u8]) -> Result<Vec<u8>, u32> {
    if seed.len() != s.seed_len() {
        return Err(INVALID_BUFFER_SIZE);
    }
    match s {
        Set::MlDsa44 => dsa_from_seed::<MlDsa44>(seed),
        Set::MlDsa65 => dsa_from_seed::<MlDsa65>(seed),
        Set::MlDsa87 => dsa_from_seed::<MlDsa87>(seed),
        _ => kem!(s, P => {
            let d = ml_kem::Seed::try_from(seed).map_err(|_| INVALID_BUFFER_SIZE)?;
            let dk = ml_kem::DecapsulationKey::<P>::from_seed(d);
            kem_material!(Form::Seeded, seed, dk)
        }),
    }
}

fn dsa_from_seed<P: MlDsaParams>(seed: &[u8]) -> Result<Vec<u8>, u32> {
    let xi: &ml_dsa::Seed = seed.try_into().map_err(|_| INVALID_BUFFER_SIZE)?;
    let sk = ml_dsa::SigningKey::<P>::from_seed(xi);
    // FIPS 204's skEncode: the crate marks the expanded form deprecated in
    // favour of seeds, but Windows exports it (`PQDSAPRIVATEBLOB`).
    #[allow(deprecated)]
    let mut private = sk.expanded_key().to_expanded();
    let public = sk.verifying_key().encode();
    let r = material(Form::Seeded, seed, &private, &public);
    private.as_mut_slice().zeroize();
    r
}

/// A new key of set `s` from Task 35's source (`BCryptFinalizeKeyPair`).
pub fn generate(s: Set, rng: &mut Rng) -> Result<Vec<u8>, u32> {
    let mut seed = [0u8; 64];
    let n = s.seed_len();
    rng.bytes(&mut seed[..n])?;
    let r = from_seed(s, &seed[..n]);
    seed.zeroize();
    r
}

// ------------------------------------------------------------ blobs

/// The blob type's kind for family `f`, or how the name is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Public,
    Private,
    Seed,
}

/// Blob `b` on family `f`: its kind and magic. The symmetric names are
/// `STATUS_NOT_SUPPORTED`; another family's name is ML-DSA's
/// `STATUS_INVALID_PARAMETER` (r1 `pqblob-mldsa44-RSAPUBLICBLOB-export
/// query=0xc000000d query-res=0`) and ML-KEM's `STATUS_NOT_SUPPORTED` (r1
/// `pqblob-mlkem512-RSAPUBLICBLOB-export query=0xc00000bb`,
/// `pqblob-cross mldsa-into-mlkem=0xc00000bb`); the other names are not
/// observed and answered alike.
fn kind(f: Family, b: Blob) -> Result<(Kind, u32), u32> {
    Ok(match (f, b) {
        (Family::MlDsa, Blob::PqDsaPublic) => (Kind::Public, magic::DSA_PUBLIC),
        (Family::MlDsa, Blob::PqDsaPrivate) => (Kind::Private, magic::DSA_PRIVATE),
        (Family::MlDsa, Blob::PqDsaSeed) => (Kind::Seed, magic::DSA_SEED),
        (Family::MlKem, Blob::MlKemPublic) => (Kind::Public, magic::KEM_PUBLIC),
        (Family::MlKem, Blob::MlKemPrivate) => (Kind::Private, magic::KEM_PRIVATE),
        (Family::MlKem, Blob::MlKemSeed) => (Kind::Seed, magic::KEM_SEED),
        (_, Blob::Symmetric) => return Err(NOT_SUPPORTED),
        (Family::MlDsa, _) => return Err(INVALID_PARAMETER),
        _ => return Err(NOT_SUPPORTED),
    })
}

fn key_len(s: Set, k: Kind) -> usize {
    match k {
        Kind::Public => s.public_len(),
        Kind::Private => s.private_len(),
        Kind::Seed => s.seed_len(),
    }
}

/// `BCryptExportKey` of a key of set `s` with material `m` as `b` (r1
/// `pqblob-*-export`, `-layout`): dwMagic, cbParameterSet (the UTF-16 name
/// with its NUL), cbKey, the name, the key. A private or seed blob of a
/// public key is `STATUS_INVALID_PARAMETER` (D624 item 4's rule, not
/// observed for these families); a seed blob of a key imported from an
/// expanded private blob `STATUS_NOT_SUPPORTED` (r1
/// `pqblob-*-private-import export-seed=0xc00000bb`).
pub fn export(s: Set, m: &[u8], b: Blob) -> Result<Vec<u8>, u32> {
    let (k, mg) = kind(s.family(), b)?;
    let p = parts(s, m)?;
    let key = match k {
        Kind::Public => p.public,
        Kind::Private => p.private.ok_or(INVALID_PARAMETER)?,
        Kind::Seed => match p.form {
            Form::Seeded => p.seed.ok_or(INVALID_HANDLE)?,
            Form::Expanded => return Err(NOT_SUPPORTED),
            Form::Public => return Err(INVALID_PARAMETER),
        },
    };
    write_blob(mg, s.name(), key)
}

/// A `BCRYPT_PARAMETER_SET_KEY_BLOB` (r1 `pqblob-*-layout`, r3
/// `pq3-cml*`): dwMagic `mg`, cbParameterSet (the UTF-16 name with its NUL),
/// cbKey, the name `set`, then `key`.
pub(crate) fn write_blob(mg: u32, set: &str, key: &[u8]) -> Result<Vec<u8>, u32> {
    let name = set.as_bytes();
    let cps = 2 * (name.len() + 1);
    let mut v = Vec::new();
    v.try_reserve_exact(HEADER + cps + key.len()).map_err(|_| NO_MEMORY)?;
    super::push_header(&mut v, PqKeyBlob { magic: mg, cb_parameter_set: cps as u32, cb_key: key.len() as u32 });
    for &c in name.iter().chain(&[0]) {
        v.extend_from_slice(&u16::from(c).to_le_bytes());
    }
    v.extend_from_slice(key);
    Ok(v)
}

/// A public key's material: the form [`Form::Public`] and `public`, of the
/// length set `s` takes (the ML-DSA and ML-KEM halves of a composite key).
pub(crate) fn public_material(s: Set, public: &[u8]) -> Result<Vec<u8>, u32> {
    if public.len() != s.public_len() {
        return Err(INVALID_BUFFER_SIZE);
    }
    material(Form::Public, &[], &[], public)
}

/// The public key checks of [`import`]: FIPS 203's modulus check on an
/// ML-KEM encapsulation key (`STATUS_UNSUCCESSFUL`, r1
/// `pqblob-mlkem768-fips203-checks ek-coefficient-fff=0xc0000001`); an ML-DSA
/// public key is any byte string of its length.
pub(crate) fn check_public(s: Set, public: &[u8]) -> Result<(), u32> {
    if public.len() != s.public_len() {
        return Err(INVALID_BUFFER_SIZE);
    }
    if s.family() == Family::MlDsa {
        return Ok(());
    }
    kem!(s, P => {
        let ek = public.try_into().map_err(|_| INVALID_BUFFER_SIZE)?;
        ml_kem::EncapsulationKey::<P>::new(ek).map(|_| ()).map_err(|_| UNSUCCESSFUL)
    })
}

/// The lengths (cbParameterSet, cbKey) of an imported blob `input` with the
/// header's magic `mg`: an input shorter than the header, another magic, or
/// one shorter than the header's lengths is `STATUS_INVALID_PARAMETER`
/// (ML-DSA's, ML-KEM's and the composite blobs alike).
pub(crate) fn blob_lengths(input: &[u8], mg: u32) -> Result<(usize, usize), u32> {
    let h = PqKeyBlob::read_from(input).filter(|h| h.magic == mg).ok_or(INVALID_PARAMETER)?;
    let (cps, ck) = (h.cb_parameter_set as usize, h.cb_key as usize);
    if (input.len() as u64) < HEADER as u64 + cps as u64 + ck as u64 {
        return Err(INVALID_PARAMETER);
    }
    Ok((cps, ck))
}

/// `BCryptImportKeyPair` of blob `b` into an ML-DSA or ML-KEM handle (r1
/// `pqblob-*-malformed`, `pqblob-mlkem768-fips203-checks`, `pqblob-cross`),
/// checked in this order:
/// - the name ([`kind`]);
/// - an input shorter than the header, a magic of another kind, or an input
///   shorter than the header's lengths `STATUS_INVALID_PARAMETER` (`cb11`,
///   `seed-magic-on-public`, `public-as-seed-type`, `cb-minus1`); a longer
///   input is fine (`cb-plus1=0x0`);
/// - the parameter set ([`parameter_set`]: `cbpset-odd`, `pset-no-nul`,
///   `pset-other`);
/// - cbKey other than the set's length `STATUS_INVALID_BUFFER_SIZE`
///   (`cbkey-minus1=0xc0000206`, `seed-cbkey-minus1=0xc0000206`);
/// - FIPS 203's input checks on ML-KEM keys: the encapsulation key's
///   modulus check (§7.2) and the decapsulation key's hash check (§7.3)
///   `STATUS_UNSUCCESSFUL` (`ek-coefficient-fff=0xc0000001`,
///   `dk-hash-changed=0xc0000001`; a changed z imports, `dk-z-changed=0x0`);
/// - an expanded ML-DSA key whose s1 or s2 has a coefficient outside
///   [-eta, eta] `STATUS_UNSUCCESSFUL` (not observed: FIPS 204's skDecode
///   has no such input, and the crate's decoder asserts on it; answered as
///   ML-KEM's failed checks).
///
/// `BCRYPT_NO_KEY_VALIDATION` does not skip these checks (not observed). An
/// ML-DSA public key is any byte string of its length (FIPS 204 checks
/// none).
pub fn import(f: Family, b: Blob, input: &[u8]) -> Result<(Set, Stage, Vec<u8>), u32> {
    let (k, mg) = kind(f, b)?;
    let (cps, ck) = blob_lengths(input, mg)?;
    let name = &input[HEADER..HEADER + cps];
    let s = parameter_set(f, cps, |i| {
        if 2 * i + 1 < name.len() { u16::from_le_bytes([name[2 * i], name[2 * i + 1]]) } else { 0xFFFF }
    })?;
    if ck != key_len(s, k) {
        return Err(INVALID_BUFFER_SIZE);
    }
    let key = &input[HEADER + cps..HEADER + cps + ck];
    let m = match (k, f) {
        (Kind::Seed, _) => from_seed(s, key)?,
        (Kind::Public, Family::MlDsa) => material(Form::Public, &[], &[], key)?,
        (Kind::Public, _) => kem!(s, P => {
            let ek = key.try_into().map_err(|_| INVALID_BUFFER_SIZE)?;
            ml_kem::EncapsulationKey::<P>::new(ek).map_err(|_| UNSUCCESSFUL)?;
            material(Form::Public, &[], &[], key)
        })?,
        (Kind::Private, Family::MlDsa) => {
            if !eta_ok(s, key) {
                return Err(UNSUCCESSFUL);
            }
            dsa!(s, P => {
                let sk = key.try_into().map_err(|_| INVALID_BUFFER_SIZE)?;
                // FIPS 204's skDecode (deprecated by the crate in favour of
                // seeds; its coefficient assertions are checked above).
                #[allow(deprecated)]
                let esk = ml_dsa::ExpandedSigningKey::<P>::from_expanded(sk);
                let public = esk.verifying_key().encode();
                material(Form::Expanded, &[], key, &public)
            })?
        }
        (Kind::Private, _) => kem!(s, P => {
            let dk = key.try_into().map_err(|_| INVALID_BUFFER_SIZE)?;
            #[allow(deprecated)]
            let dk = ml_kem::DecapsulationKey::<P>::from_expanded(dk).map_err(|_| UNSUCCESSFUL)?;
            let public = dk.encapsulation_key().to_bytes();
            material(Form::Expanded, &[], key, &public)
        })?,
    };
    let stage = if k == Kind::Public { Stage::Public } else { Stage::Private };
    Ok((s, stage, m))
}

/// Do the expanded ML-DSA key `sk`'s s1 and s2 decode to coefficients in
/// [-eta, eta] (FIPS 204 Algorithm 25 skDecode over BitUnpack(·, eta,
/// eta): every packed value at most 2 eta)? They follow rho, K and tr (128
/// bytes), packed little-endian in 3 bits (eta 2) or 4 bits (eta 4).
fn eta_ok(s: Set, sk: &[u8]) -> bool {
    let (k, l, eta) = match s {
        Set::MlDsa44 => (4, 4, 2u16),
        Set::MlDsa65 => (6, 5, 4),
        Set::MlDsa87 => (8, 7, 2),
        _ => return false,
    };
    let bits = if eta == 2 { 3 } else { 4 };
    let n = (k + l) * 256;
    let Some(packed) = sk.get(128..128 + n * bits / 8) else { return false };
    (0..n).all(|i| {
        let at = i * bits;
        let lo = u16::from(packed[at / 8]);
        let hi = u16::from(packed.get(at / 8 + 1).copied().unwrap_or(0));
        ((lo | hi << 8) >> (at % 8)) & ((1 << bits) - 1) <= 2 * eta
    })
}

// ------------------------------------------------------------ ML-KEM

/// FIPS 203 `ML-KEM.Encaps` with key `s`/`m` (r1 `kem-*`, r2
/// `pq2-mlkem768-exact encaps=0x0`): m from Task 35's source, the crate's
/// encapsulation of it. The ciphertext and the shared secret.
pub fn encapsulate(s: Set, m: &[u8], rng: &mut Rng) -> Result<(Vec<u8>, [u8; SECRET_LEN]), u32> {
    let p = parts(s, m)?;
    let mut msg = [0u8; 32];
    rng.bytes(&mut msg)?;
    let r = kem!(s, P => {
        let ek = p.public.try_into().map_err(|_| INVALID_HANDLE)?;
        let ek = ml_kem::EncapsulationKey::<P>::new(ek).map_err(|_| UNSUCCESSFUL)?;
        let mb: &ml_kem::B32 = msg[..].try_into().map_err(|_| INVALID_HANDLE)?;
        let (c, mut k) = ek.encapsulate_deterministic(mb);
        let mut v = Vec::new();
        v.try_reserve_exact(c.len()).map_err(|_| NO_MEMORY)?;
        v.extend_from_slice(&c);
        let mut out = [0u8; SECRET_LEN];
        out.copy_from_slice(&k);
        k.as_mut_slice().zeroize();
        Ok((v, out))
    });
    msg.zeroize();
    r
}

/// FIPS 203 `ML-KEM.Decaps` of ciphertext `ct` with key `s`/`m` (r2
/// `pq2-mlkem768-exact decaps=0x0 decaps-same=yes`): a public key is
/// `STATUS_INVALID_PARAMETER` (r1 `kem-*-public-only decaps=0xc000000d`), a
/// ciphertext of another length `STATUS_INVALID_BUFFER_SIZE` (r2
/// `decaps-ct-short=0xc0000206`); a changed ciphertext gives the implicit
/// rejection secret J(z || c) (r2 `decaps-tampered=0x0 tampered-same=no`).
pub fn decapsulate(s: Set, m: &[u8], ct: &[u8]) -> Result<[u8; SECRET_LEN], u32> {
    let p = parts(s, m)?;
    if p.form == Form::Public {
        return Err(INVALID_PARAMETER);
    }
    if ct.len() != s.ciphertext_len() {
        return Err(INVALID_BUFFER_SIZE);
    }
    kem!(s, P => {
        let dk = match (p.seed, p.private) {
            (Some(seed), _) => {
                let d = ml_kem::Seed::try_from(seed).map_err(|_| INVALID_HANDLE)?;
                ml_kem::DecapsulationKey::<P>::from_seed(d)
            }
            (None, Some(private)) => {
                let e = private.try_into().map_err(|_| INVALID_HANDLE)?;
                #[allow(deprecated)]
                let dk = ml_kem::DecapsulationKey::<P>::from_expanded(e).map_err(|_| UNSUCCESSFUL)?;
                dk
            }
            _ => return Err(INVALID_PARAMETER),
        };
        let c: &ml_kem::Ciphertext<P> = ct.try_into().map_err(|_| INVALID_BUFFER_SIZE)?;
        let mut k = dk.decapsulate(c);
        let mut out = [0u8; SECRET_LEN];
        out.copy_from_slice(&k);
        k.as_mut_slice().zeroize();
        Ok(out)
    })
}

// ------------------------------------------------------------ ML-DSA

/// What an ML-DSA verification checks (`BCryptVerifySignature`'s flags and
/// `BCRYPT_PQDSA_PADDING_INFO`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode<'a> {
    /// FIPS 204 `ML-DSA.Verify` (Algorithm 3) of the input with context
    /// string `ctx`.
    Pure(&'a [u8]),
    /// FIPS 204 `HashML-DSA.Verify` (Algorithm 5): the input is PH(M) of the
    /// named hash, with context string `ctx`.
    PreHash(&'a [u8], Hash),
    /// The input is FIPS 204's 64-byte mu (`BCRYPT_MLDSA_EXTERNAL_MU`):
    /// Algorithm 8 `ML-DSA.Verify_internal` from step 7 on.
    Mu,
}

/// The DER OID of a pre-hash function (FIPS 204 §5.4.1: the NIST CSOR
/// arc 2.16.840.1.101.3.4.2.*), for the hashes a CNG name gives: SHA-256,
/// SHA-384, SHA-512, SHA3-256, SHA3-384, SHA3-512, SHAKE128 (256-bit output)
/// and SHAKE256 (512-bit output). Anything else is `STATUS_NOT_SUPPORTED`.
pub fn prehash_oid(h: Hash) -> Result<[u8; 11], u32> {
    let last = match h {
        Hash::Plain(HashAlg::Sha256) => 1,
        Hash::Plain(HashAlg::Sha384) => 2,
        Hash::Plain(HashAlg::Sha512) => 3,
        Hash::Plain(HashAlg::Sha3_256) => 8,
        Hash::Plain(HashAlg::Sha3_384) => 9,
        Hash::Plain(HashAlg::Sha3_512) => 10,
        Hash::Shake128 => 11,
        Hash::Shake256 => 12,
        _ => return Err(NOT_SUPPORTED),
    };
    Ok([0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, last])
}

/// `BCryptVerifySignature` on an ML-DSA key `s`/`m` of signature `sig` over
/// `input` checked as `mode` (FIPS 204 Algorithms 3, 5 and 8 through the
/// crate). **Not observed**: Windows 26100 refuses every ML-DSA signing
/// call (r1 `mldsa-*`, r2 `pq2-mldsa44-flags`), so no run shows a
/// verification succeeding; the statuses follow the RSA and ECDSA rules
/// (D624 items 6 and 7): a context over 255 bytes, an input of the wrong
/// length (a pre-hash's digest length, mu's 64 bytes) and a signature of
/// another length `STATUS_INVALID_PARAMETER`; a signature that does not
/// decode or does not verify `STATUS_INVALID_SIGNATURE`.
pub fn verify(s: Set, m: &[u8], mode: Mode, input: &[u8], sig: &[u8]) -> Result<(), u32> {
    let p = parts(s, m)?;
    let mut prefix = Vec::new();
    match mode {
        Mode::Pure(ctx) if ctx.len() > 255 => return Err(INVALID_PARAMETER),
        Mode::Pure(_) => {}
        Mode::PreHash(ctx, h) => {
            let oid = prehash_oid(h)?;
            if ctx.len() > 255 || input.len() != h.digest_len() {
                return Err(INVALID_PARAMETER);
            }
            // M' = 1 || |ctx| || ctx || OID || PH(M) (Algorithm 5 step 18).
            prefix.try_reserve_exact(2 + ctx.len() + oid.len()).map_err(|_| NO_MEMORY)?;
            prefix.extend_from_slice(&[1, ctx.len() as u8]);
            prefix.extend_from_slice(ctx);
            prefix.extend_from_slice(&oid);
        }
        Mode::Mu if input.len() != 64 => return Err(INVALID_PARAMETER),
        Mode::Mu => {}
    }
    if sig.len() != s.signature_len() {
        return Err(INVALID_PARAMETER);
    }
    let ok = dsa!(s, P => {
        let pk = p.public.try_into().map_err(|_| INVALID_HANDLE)?;
        let vk = ml_dsa::VerifyingKey::<P>::decode(pk);
        let enc = sig.try_into().map_err(|_| INVALID_PARAMETER)?;
        let Some(sigma) = ml_dsa::Signature::<P>::decode(enc) else { return Err(INVALID_SIGNATURE) };
        Ok(match mode {
            Mode::Pure(ctx) => vk.verify_with_context(input, ctx, &sigma),
            Mode::PreHash(..) => {
                let mut mp = Vec::new();
                mp.try_reserve_exact(prefix.len() + input.len()).map_err(|_| NO_MEMORY)?;
                mp.extend_from_slice(&prefix);
                mp.extend_from_slice(input);
                vk.verify_internal(&mp, &sigma)
            }
            Mode::Mu => {
                let mu = input.try_into().map_err(|_| INVALID_PARAMETER)?;
                vk.verify_mu(mu, &sigma)
            }
        })
    })?;
    if ok { Ok(()) } else { Err(INVALID_SIGNATURE) }
}

// ------------------------------------------------------------ properties

/// A post-quantum key's property (r1 `props-mldsa44`, `props-mlkem768`),
/// once `AlgorithmName`, `ProviderHandle` and `PrimitiveType` are answered:
/// `ParameterSetName`, ML-DSA's `KeyLength` and `SignatureLength`, ML-KEM's
/// `KEMSharedSecretLength` and `KEMCiphertextLength`, and `PublicKeyLength`
/// (the public key in bits: `10496`, `9472`); a key without a parameter set
/// answers these `STATUS_INVALID_HANDLE` (r1 `gen-pset-*
/// pset-before=st:0xc0000008`); every other name `STATUS_NOT_SUPPORTED`
/// (`KeyStrength`, `BlockLength`, ML-KEM's `KeyLength` and `SignatureLength`).
pub fn property(f: Family, flags: u32, prop: crate::prop::Prop) -> Result<crate::prop::Answer, u32> {
    use crate::prop::{Answer, Prop};
    let set = || Set::of_flags(flags).ok_or(INVALID_HANDLE);
    let dsa = f == Family::MlDsa;
    match prop {
        Prop::ParameterSetName => Ok(Answer::Spelled(set()?.name(), 0)),
        Prop::KeyLength if dsa => Ok(Answer::Dword(set()?.key_bits())),
        Prop::SignatureLength if dsa => Ok(Answer::Dword(set()?.signature_len() as u32)),
        Prop::PublicKeyLength => Ok(Answer::Dword(8 * set()?.public_len() as u32)),
        Prop::KEMSharedSecretLength if !dsa => set().map(|_| Answer::Dword(SECRET_LEN as u32)),
        Prop::KEMCiphertextLength if !dsa => Ok(Answer::Dword(set()?.ciphertext_len() as u32)),
        _ => Err(NOT_SUPPORTED),
    }
}

// ------------------------------------------------------------ the exports' argument rules

/// The ML-DSA flags of `BCryptSignHash` and `BCryptVerifySignature` (SDK
/// `bcrypt.h`).
pub mod flag {
    /// `BCRYPT_PAD_PQDSA`: `pPaddingInfo` is a `BCRYPT_PQDSA_PADDING_INFO`
    /// (pbCtx, cbCtx, pszPrehashAlgId).
    pub const PQDSA: u32 = 0x20;
    /// `BCRYPT_MLDSA_EXTERNAL_MU`: the input is FIPS 204's mu.
    pub const EXTERNAL_MU: u32 = 0x40;
}

/// `BCryptSignHash` on an ML-DSA key of set `s` once the key is known: the
/// status and `*pcbResult`. Windows 26100 writes 0 to `*pcbResult`, answers
/// a size query (a NULL output) with the signature's length (r1
/// `mldsa-mldsa44-pure st=0x0 res=2420`) and a short buffer with
/// `STATUS_BUFFER_TOO_SMALL` (r1 `mldsa-*-context short=0xc0000023
/// short-res=0`), and refuses **every** actual signing call with
/// `STATUS_INVALID_PARAMETER`, for every flag (0, `BCRYPT_PAD_PQDSA`,
/// `BCRYPT_MLDSA_EXTERNAL_MU`, both), padding structure (none, empty, a
/// context, a SHA-256 pre-hash) and input length tried (r1
/// `mldsa-*-pure sign-null-pad=0xc000000d`, `mldsa-*-context`,
/// `-prehash`, `-external-mu`, `-public-only`, `keyops-mldsa44
/// sign-flags0=0xc000000d`; r2 `pq2-mldsa44-flags`, 64 calls). minwine
/// reproduces Windows' 26100 behaviour: it never signs with ML-DSA.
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

/// `BCryptVerifySignature`'s ML-DSA flags (not observed, see [`verify`]):
/// only `BCRYPT_PAD_PQDSA` and `BCRYPT_MLDSA_EXTERNAL_MU`; a padding
/// structure exactly with `BCRYPT_PAD_PQDSA`; else
/// `STATUS_INVALID_PARAMETER`.
pub fn verify_flags(flags: u32, info_null: bool) -> Result<(), u32> {
    if flags & !(flag::PQDSA | flag::EXTERNAL_MU) != 0 || (flags & flag::PQDSA != 0) == info_null {
        return Err(INVALID_PARAMETER);
    }
    // External mu takes no structure: 0x60 with an empty one is refused (r3
    // `pq3-mldsa44-acvp-mu-pass-tc91 verify-mu-empty-pad=0xc000000d`, D626).
    if flags & flag::EXTERNAL_MU != 0 && flags & flag::PQDSA != 0 {
        return Err(INVALID_PARAMETER);
    }
    Ok(())
}

/// The mode of a verification with `flags` (checked), context string
/// `ctx` and pre-hash `prehash`: external mu takes neither (not observed;
/// FIPS 204's mu already binds both, so they are refused,
/// `STATUS_INVALID_PARAMETER`).
pub fn verify_mode(flags: u32, ctx: &[u8], prehash: Option<Hash>) -> Result<Mode<'_>, u32> {
    match (flags & flag::EXTERNAL_MU != 0, prehash) {
        (true, None) if ctx.is_empty() => Ok(Mode::Mu),
        (true, _) => Err(INVALID_PARAMETER),
        (false, Some(h)) => Ok(Mode::PreHash(ctx, h)),
        (false, None) => Ok(Mode::Pure(ctx)),
    }
}

/// What a KEM call does once its arguments are checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KemCall {
    /// Write the sizes only.
    Query,
    Run,
}

/// `BCryptEncapsulate`'s argument rules on an ML-KEM key of set `s` (r1
/// `kem-*`, r2 `pq2-mlkem768-exact`): a NULL `pcbSecretKey` (or
/// `pcbCipherText`, not observed) and flags other than 0
/// `STATUS_INVALID_PARAMETER` (`null-pcbsecret=0xc000000d`,
/// `flags1=0xc000000d`); a NULL secret or ciphertext buffer a size query
/// (`query`, `null-ct=0x0 null-ct-res=768`, `null-secret=0x0`); a buffer
/// shorter than its value `STATUS_BUFFER_TOO_SMALL`, a longer one
/// `STATUS_INVALID_BUFFER_SIZE` (`short-secret=0xc0000023`,
/// `short-ct=0xc0000023`, `encaps=0xc0000206` with both 8 bytes larger,
/// r2 `encaps-ct-larger=0xc0000206`, `encaps-secret-larger=0xc0000206`); the
/// sizes are written by a query or a success only (`short-secret-res=untouched`,
/// `secret-res=untouched`).
pub fn encapsulate_args(
    s: Set,
    pcbs_null: bool,
    pcbc_null: bool,
    flags: u32,
    secret: Option<u32>,
    ct: Option<u32>,
) -> Result<KemCall, u32> {
    encapsulate_args_len(s.ciphertext_len(), pcbs_null, pcbc_null, flags, secret, ct)
}

/// [`encapsulate_args`] for a KEM whose ciphertext is `ct_len` bytes (ML-KEM's
/// and Composite-ML-KEM's alike: r3 `pq3-cmlkem-kem-* query-ct=1153
/// encaps=0x0`, r1 `composite-mlkem-* encaps=0xc0000206` with larger
/// buffers).
pub(crate) fn encapsulate_args_len(
    ct_len: usize,
    pcbs_null: bool,
    pcbc_null: bool,
    flags: u32,
    secret: Option<u32>,
    ct: Option<u32>,
) -> Result<KemCall, u32> {
    if pcbs_null || pcbc_null || flags != 0 {
        return Err(INVALID_PARAMETER);
    }
    let (Some(cs), Some(cc)) = (secret, ct) else { return Ok(KemCall::Query) };
    let (ws, wc) = (SECRET_LEN as u32, ct_len as u32);
    if cs < ws || cc < wc {
        return Err(BUFFER_TOO_SMALL);
    }
    if cs != ws || cc != wc {
        return Err(INVALID_BUFFER_SIZE);
    }
    Ok(KemCall::Run)
}

/// `BCryptDecapsulate`'s argument rules on an ML-KEM key of set `s`, stage
/// `stage` (r1 `kem-*-public-only`, r2 `pq2-mlkem768-exact`): a NULL
/// `pcbSecretKey` and flags other than 0 `STATUS_INVALID_PARAMETER` (not
/// observed, as `BCryptEncapsulate`); a public key
/// `STATUS_INVALID_PARAMETER` (`decaps=0xc000000d`); a NULL ciphertext
/// `STATUS_INVALID_PARAMETER` (not observed), one of another length
/// `STATUS_INVALID_BUFFER_SIZE` (`decaps-ct-short=0xc0000206`); a NULL
/// secret buffer a size query (`decaps-query=0x0 decaps-query-res=32`); a
/// short one `STATUS_BUFFER_TOO_SMALL` (`decaps-short=0xc0000023`), a longer
/// one `STATUS_INVALID_BUFFER_SIZE` (`decaps-larger=0xc0000206`).
pub fn decapsulate_args(
    s: Set,
    stage: Stage,
    pcb_null: bool,
    flags: u32,
    ct: Option<u32>,
    secret: Option<u32>,
) -> Result<KemCall, u32> {
    decapsulate_args_len(s.ciphertext_len(), stage, pcb_null, flags, ct, secret)
}

/// [`decapsulate_args`] for a KEM whose ciphertext is `ct_len` bytes (r3
/// `pq3-cmlkem-kem-* decaps-query-res=32 public-decaps=0xc000000d`).
pub(crate) fn decapsulate_args_len(
    ct_len: usize,
    stage: Stage,
    pcb_null: bool,
    flags: u32,
    ct: Option<u32>,
    secret: Option<u32>,
) -> Result<KemCall, u32> {
    if pcb_null || flags != 0 || stage != Stage::Private {
        return Err(INVALID_PARAMETER);
    }
    match ct {
        None => return Err(INVALID_PARAMETER),
        Some(c) if c as usize != ct_len => return Err(INVALID_BUFFER_SIZE),
        Some(_) => {}
    }
    match secret {
        None => Ok(KemCall::Query),
        Some(c) if (c as usize) < SECRET_LEN => Err(BUFFER_TOO_SMALL),
        Some(c) if c as usize > SECRET_LEN => Err(INVALID_BUFFER_SIZE),
        Some(_) => Ok(KemCall::Run),
    }
}
