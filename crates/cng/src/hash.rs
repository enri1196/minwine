//! Hash, HMAC, AES-CMAC, AES-GMAC and SHA-3 family objects (M9 Task 36,
//! D581, D584, D586, D590 to D592): which state type an object holds, the
//! state types themselves over the RustCrypto crates (the XOFs in
//! [`crate::xof`]), the object header's layout, Windows' buffer rule, and
//! the argument rules of `BCryptCreateHash`, `BCryptHashData`,
//! `BCryptFinishHash`, `BCryptDuplicateHash`, `BCryptHash`, the hash
//! handles' `BCryptGetProperty` and `BCryptSetProperty`, and (slice 2c)
//! `BCryptCreateMultiHash` and `BCryptProcessMultiOperations`.
//!
//! `bcrypt.dll` keeps a state in guest memory (D581 item 1) and reaches it
//! through a typed view; the [`with_engine!`](crate::with_engine) macro
//! names the concrete type of an object's [`Kind`].

use crate::class;
use crate::open::flags;
use crate::prop::{Answer, Prop};
use crate::state::{self, State};
use crate::status::*;
use crate::tables::{self, ALGS};
use aes::{Aes128, Aes192, Aes256};
use cmac::Cmac;
use digest::{Digest, KeyInit, Mac};
use nt_types::Ptr;

/// The fixed-length hash functions of the matrix that HMAC and the KDFs
/// can name: the seven of build 19045 and SHA3-256/384/512 (D590).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HashAlg {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
    Md5,
    Md4,
    Md2,
    Sha3_256,
    Sha3_384,
    Sha3_512,
}

impl HashAlg {
    pub const ALL: [HashAlg; 10] = [
        HashAlg::Sha1,
        HashAlg::Sha256,
        HashAlg::Sha384,
        HashAlg::Sha512,
        HashAlg::Md5,
        HashAlg::Md4,
        HashAlg::Md2,
        HashAlg::Sha3_256,
        HashAlg::Sha3_384,
        HashAlg::Sha3_512,
    ];

    /// The algorithm name exactly as Windows spells it.
    pub fn name(self) -> &'static str {
        match self {
            HashAlg::Sha1 => "SHA1",
            HashAlg::Sha256 => "SHA256",
            HashAlg::Sha384 => "SHA384",
            HashAlg::Sha512 => "SHA512",
            HashAlg::Md5 => "MD5",
            HashAlg::Md4 => "MD4",
            HashAlg::Md2 => "MD2",
            HashAlg::Sha3_256 => "SHA3-256",
            HashAlg::Sha3_384 => "SHA3-384",
            HashAlg::Sha3_512 => "SHA3-512",
        }
    }

    pub fn from_name(name: &str) -> Option<HashAlg> {
        HashAlg::ALL.iter().copied().find(|h| h.name() == name)
    }

    /// The hash of matrix algorithm `alg`, if it is one of the seven.
    pub fn of_alg(alg: usize) -> Option<HashAlg> {
        HashAlg::from_name(ALGS.get(alg)?.name)
    }

    pub fn digest_len(self) -> usize {
        match self {
            HashAlg::Sha1 => 20,
            HashAlg::Sha256 | HashAlg::Sha3_256 => 32,
            HashAlg::Sha384 | HashAlg::Sha3_384 => 48,
            HashAlg::Sha512 | HashAlg::Sha3_512 => 64,
            HashAlg::Md5 | HashAlg::Md4 | HashAlg::Md2 => 16,
        }
    }

    /// SHA-256, SHA-384 and SHA-512 (CAPI_KDF's AES rule, D585 item 1).
    pub fn sha2(self) -> bool {
        matches!(self, HashAlg::Sha256 | HashAlg::Sha384 | HashAlg::Sha512)
    }

    /// The hash of the concatenation of `parts` into `out` (at most the
    /// digest length; the rest of a longer `out` is left alone).
    pub fn digest(self, parts: &[&[u8]], out: &mut [u8]) -> usize {
        fn run<D: Digest>(parts: &[&[u8]], out: &mut [u8]) -> usize {
            let mut d = D::new();
            for p in parts {
                d.update(p);
            }
            let r = d.finalize();
            let n = r.len().min(out.len());
            out[..n].copy_from_slice(&r[..n]);
            n
        }
        match self {
            HashAlg::Sha1 => run::<sha1::Sha1>(parts, out),
            HashAlg::Sha256 => run::<sha2::Sha256>(parts, out),
            HashAlg::Sha384 => run::<sha2::Sha384>(parts, out),
            HashAlg::Sha512 => run::<sha2::Sha512>(parts, out),
            HashAlg::Md5 => run::<md5::Md5>(parts, out),
            HashAlg::Md4 => run::<md4::Md4>(parts, out),
            HashAlg::Md2 => run::<md2::Md2>(parts, out),
            HashAlg::Sha3_256 => run::<sha3::Sha3_256>(parts, out),
            HashAlg::Sha3_384 => run::<sha3::Sha3_384>(parts, out),
            HashAlg::Sha3_512 => run::<sha3::Sha3_512>(parts, out),
        }
    }
}

/// The extendable-output algorithms of build 26100 (D590, D591).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Xof {
    Shake128,
    Shake256,
    CShake128,
    CShake256,
    Kmac128,
    Kmac256,
}

impl Xof {
    pub const ALL: [Xof; 6] =
        [Xof::Shake128, Xof::Shake256, Xof::CShake128, Xof::CShake256, Xof::Kmac128, Xof::Kmac256];

    /// The algorithm name exactly as Windows spells it.
    pub fn name(self) -> &'static str {
        match self {
            Xof::Shake128 => "SHAKE128",
            Xof::Shake256 => "SHAKE256",
            Xof::CShake128 => "CSHAKE128",
            Xof::CShake256 => "CSHAKE256",
            Xof::Kmac128 => "KMAC128",
            Xof::Kmac256 => "KMAC256",
        }
    }

    pub fn from_name(name: &str) -> Option<Xof> {
        Xof::ALL.iter().copied().find(|x| x.name() == name)
    }

    /// `HashDigestLength`: the default output length (D591 item 1).
    pub fn default_len(self) -> usize {
        match self {
            Xof::Shake128 | Xof::CShake128 | Xof::Kmac128 => 32,
            Xof::Shake256 | Xof::CShake256 | Xof::Kmac256 => 64,
        }
    }

    pub fn kmac(self) -> bool {
        matches!(self, Xof::Kmac128 | Xof::Kmac256)
    }

    pub fn cshake(self) -> bool {
        matches!(self, Xof::CShake128 | Xof::CShake256)
    }
}

/// What a hash object computes, which decides its state type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain(HashAlg),
    Hmac(HashAlg),
    Cmac,
    Gmac,
    Xof(Xof),
}

impl Kind {
    /// Every kind an algorithm handle can make.
    pub fn all() -> impl Iterator<Item = Kind> {
        HashAlg::ALL
            .iter()
            .flat_map(|&h| [Kind::Plain(h), Kind::Hmac(h)])
            .chain([Kind::Cmac, Kind::Gmac])
            .chain(Xof::ALL.iter().map(|&x| Kind::Xof(x)))
    }

    /// The object a hash algorithm handle makes: `alg` a matrix index,
    /// `hmac` the open's HMAC flag (AES-CMAC opened so computes the plain
    /// CMAC, D584 item 3; the XOFs cannot be opened so, D591 item 1).
    pub fn of(alg: usize, hmac: bool) -> Option<Kind> {
        let a = ALGS.get(alg)?;
        if a.class != class::HASH {
            return None;
        }
        match a.name {
            "AES-CMAC" => Some(Kind::Cmac),
            "AES-GMAC" => Some(Kind::Gmac),
            n => match Xof::from_name(n) {
                Some(x) => Some(Kind::Xof(x)),
                None => HashAlg::from_name(n).map(|h| if hmac { Kind::Hmac(h) } else { Kind::Plain(h) }),
            },
        }
    }

    /// The matrix index of the kind's algorithm.
    pub fn alg(self) -> usize {
        let name = match self {
            Kind::Plain(h) | Kind::Hmac(h) => h.name(),
            Kind::Cmac => "AES-CMAC",
            Kind::Gmac => "AES-GMAC",
            Kind::Xof(x) => x.name(),
        };
        tables::alg_index(name).unwrap_or(0)
    }

    /// The digest length: `HashDigestLength`, the only `cbOutput` a
    /// fixed-length hash takes, and an XOF's default.
    pub fn digest_len(self) -> usize {
        match self {
            Kind::Plain(h) | Kind::Hmac(h) => h.digest_len(),
            Kind::Cmac | Kind::Gmac => 16,
            Kind::Xof(x) => x.default_len(),
        }
    }

    /// Does the object take a secret? (`IsKeyedHash` 1.)
    pub fn keyed(self) -> bool {
        match self {
            Kind::Plain(_) => false,
            Kind::Xof(x) => x.kmac(),
            _ => true,
        }
    }

    /// Does `BCryptFinishHash` take any `cbOutput` and
    /// `BCRYPT_HASH_DONT_RESET_FLAG` (D592 item 4)?
    pub fn is_xof(self) -> bool {
        matches!(self, Kind::Xof(_))
    }

    /// Does the object take `CustomizationString` (CSHAKE and KMAC) and
    /// `FunctionNameString` (CSHAKE) (D592 item 5)?
    pub fn takes_s(self) -> bool {
        matches!(self, Kind::Xof(x) if x.cshake() || x.kmac())
    }

    pub fn takes_n(self) -> bool {
        matches!(self, Kind::Xof(x) if x.cshake())
    }

    /// Does the object keep N, S and its key in a process-heap block (D592
    /// item 5)?
    pub fn custom_block(self) -> bool {
        self.takes_s()
    }

    /// The bytes an object of this kind uses from its handle: the header
    /// and the state (D586 item 5).
    pub fn footprint(self) -> usize {
        HEADER as usize + crate::with_engine!(self, E => core::mem::size_of::<E>())
    }

    /// The state's alignment.
    pub fn align(self) -> usize {
        crate::with_engine!(self, E => core::mem::align_of::<E>())
    }

    /// The size of one multi-hash element's state.
    pub fn state_size(self) -> usize {
        crate::with_engine!(self, E => core::mem::size_of::<E>())
    }
}

/// A hash object's state: one of the crates' types, or [`CmacAny`],
/// [`Gmac`](crate::gmac::Gmac), [`Shake`](crate::xof::Shake) or
/// [`CShake`](crate::xof::CShake). Every operation is total: the secret was
/// checked by [`check_secret`] before [`Engine::new`].
pub trait Engine: Clone + Sized + 'static {
    /// The initial (keyed) state.
    fn new(secret: &[u8]) -> Self;
    fn update(&mut self, data: &[u8]);
    /// The value, `out` being the digest length (any length for an XOF).
    fn finish_into(self, out: &mut [u8]);
    /// Back to the initial keyed state.
    fn reset(&mut self);
    /// Can data be hashed and the value taken? (AES-GMAC needs its nonce.)
    fn ready(&self) -> bool {
        true
    }
    /// AES-GMAC's 12-byte nonce; other states have none.
    fn set_iv(&mut self, _iv: &[u8]) {}
    /// An XOF's output begins (nothing if it already has): `final_len` is
    /// `cbOutput` for an output that ends the message, `None` for a partial
    /// one (D592 item 4).
    fn start_output(&mut self, _final_len: Option<u64>) {}
    /// An XOF's next `out.len()` bytes, after [`Engine::start_output`].
    fn read(&mut self, _out: &mut [u8]) {}
    /// cSHAKE's and KMAC's new N, S (and KMAC's key): the initial state is
    /// rebuilt and the running state restarts from it (D592 item 5).
    fn customize(&mut self, _n: &[u8], _s: &[u8], _key: &[u8]) {}
}

macro_rules! plain_engine {
    ($($t:ty),*) => {$(
        impl Engine for $t {
            fn new(_secret: &[u8]) -> Self {
                <$t as Digest>::new()
            }
            fn update(&mut self, data: &[u8]) {
                Digest::update(self, data);
            }
            fn finish_into(self, out: &mut [u8]) {
                let r = Digest::finalize(self);
                out.copy_from_slice(&r);
            }
            fn reset(&mut self) {
                Digest::reset(self);
            }
        }
    )*};
}

plain_engine!(
    sha1::Sha1,
    sha2::Sha256,
    sha2::Sha384,
    sha2::Sha512,
    md5::Md5,
    md4::Md4,
    md2::Md2,
    sha3::Sha3_256,
    sha3::Sha3_384,
    sha3::Sha3_512
);

macro_rules! hmac_engine {
    ($($m:ty),*) => {$(
        impl Engine for $m {
            fn new(secret: &[u8]) -> Self {
                // HMAC takes a key of any length: this cannot fail.
                match <Self as KeyInit>::new_from_slice(secret) {
                    Ok(m) => m,
                    Err(_) => unreachable!(),
                }
            }
            fn update(&mut self, data: &[u8]) {
                Mac::update(self, data);
            }
            fn finish_into(self, out: &mut [u8]) {
                let r = Mac::finalize(self).into_bytes();
                out.copy_from_slice(&r);
            }
            fn reset(&mut self) {
                Mac::reset(self);
            }
        }
    )*};
}

hmac_engine!(
    hmac::HmacReset<sha1::Sha1>,
    hmac::HmacReset<sha2::Sha256>,
    hmac::HmacReset<sha2::Sha384>,
    hmac::HmacReset<sha2::Sha512>,
    hmac::HmacReset<md5::Md5>,
    hmac::HmacReset<md4::Md4>,
    hmac::HmacReset<md2::Md2>,
    hmac::SimpleHmacReset<sha3::Sha3_256>,
    hmac::SimpleHmacReset<sha3::Sha3_384>,
    hmac::SimpleHmacReset<sha3::Sha3_512>
);

/// AES-CMAC with a 16, 24 or 32-byte key.
#[derive(Clone)]
pub enum CmacAny {
    A128(Cmac<Aes128>),
    A192(Cmac<Aes192>),
    A256(Cmac<Aes256>),
}

impl CmacAny {
    /// A CMAC keyed with `key`, if its length is an AES key's.
    pub fn keyed(key: &[u8]) -> Option<CmacAny> {
        Some(match key.len() {
            16 => CmacAny::A128(Cmac::new_from_slice(key).ok()?),
            24 => CmacAny::A192(Cmac::new_from_slice(key).ok()?),
            32 => CmacAny::A256(Cmac::new_from_slice(key).ok()?),
            _ => return None,
        })
    }
}

impl core::fmt::Debug for CmacAny {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("CmacAny")
    }
}

impl Engine for CmacAny {
    fn new(secret: &[u8]) -> Self {
        match CmacAny::keyed(secret) {
            Some(c) => c,
            None => unreachable!(),
        }
    }
    fn update(&mut self, data: &[u8]) {
        match self {
            CmacAny::A128(m) => Mac::update(m, data),
            CmacAny::A192(m) => Mac::update(m, data),
            CmacAny::A256(m) => Mac::update(m, data),
        }
    }
    fn finish_into(self, out: &mut [u8]) {
        let r = match self {
            CmacAny::A128(m) => m.finalize().into_bytes(),
            CmacAny::A192(m) => m.finalize().into_bytes(),
            CmacAny::A256(m) => m.finalize().into_bytes(),
        };
        out.copy_from_slice(&r);
    }
    fn reset(&mut self) {
        match self {
            CmacAny::A128(m) => Mac::reset(m),
            CmacAny::A192(m) => Mac::reset(m),
            CmacAny::A256(m) => Mac::reset(m),
        }
    }
}

/// The state types, by kind (used by [`with_engine!`](crate::with_engine)).
pub mod engines {
    pub type Sha1 = sha1::Sha1;
    pub type Sha256 = sha2::Sha256;
    pub type Sha384 = sha2::Sha384;
    pub type Sha512 = sha2::Sha512;
    pub type Md5 = md5::Md5;
    pub type Md4 = md4::Md4;
    pub type Md2 = md2::Md2;
    pub type Sha3_256 = sha3::Sha3_256;
    pub type Sha3_384 = sha3::Sha3_384;
    pub type Sha3_512 = sha3::Sha3_512;
    pub type HmacSha1 = hmac::HmacReset<sha1::Sha1>;
    pub type HmacSha256 = hmac::HmacReset<sha2::Sha256>;
    pub type HmacSha384 = hmac::HmacReset<sha2::Sha384>;
    pub type HmacSha512 = hmac::HmacReset<sha2::Sha512>;
    pub type HmacMd5 = hmac::HmacReset<md5::Md5>;
    pub type HmacMd4 = hmac::HmacReset<md4::Md4>;
    pub type HmacMd2 = hmac::HmacReset<md2::Md2>;
    /// HMAC over SHA-3: `sha3` 0.12's hashers are not block-level cores, so
    /// `hmac`'s simple construction (D590 item 1).
    pub type HmacSha3_256 = hmac::SimpleHmacReset<sha3::Sha3_256>;
    pub type HmacSha3_384 = hmac::SimpleHmacReset<sha3::Sha3_384>;
    pub type HmacSha3_512 = hmac::SimpleHmacReset<sha3::Sha3_512>;
    pub type Cmac = super::CmacAny;
    pub type Gmac = crate::gmac::Gmac;
    pub type Shake128 = crate::xof::Shake<168>;
    pub type Shake256 = crate::xof::Shake<136>;
    pub type CShake128 = crate::xof::CShake<168, false>;
    pub type CShake256 = crate::xof::CShake<136, false>;
    pub type Kmac128 = crate::xof::CShake<168, true>;
    pub type Kmac256 = crate::xof::CShake<136, true>;
}

/// Run `$body` with `$E` the state type of kind `$kind`.
#[macro_export]
macro_rules! with_engine {
    ($kind:expr, $E:ident => $body:expr) => {{
        use $crate::hash::{HashAlg as __H, Kind as __K, Xof as __X, engines as __e};
        match $kind {
            __K::Plain(__H::Sha1) => {
                type $E = __e::Sha1;
                $body
            }
            __K::Plain(__H::Sha256) => {
                type $E = __e::Sha256;
                $body
            }
            __K::Plain(__H::Sha384) => {
                type $E = __e::Sha384;
                $body
            }
            __K::Plain(__H::Sha512) => {
                type $E = __e::Sha512;
                $body
            }
            __K::Plain(__H::Md5) => {
                type $E = __e::Md5;
                $body
            }
            __K::Plain(__H::Md4) => {
                type $E = __e::Md4;
                $body
            }
            __K::Plain(__H::Md2) => {
                type $E = __e::Md2;
                $body
            }
            __K::Plain(__H::Sha3_256) => {
                type $E = __e::Sha3_256;
                $body
            }
            __K::Plain(__H::Sha3_384) => {
                type $E = __e::Sha3_384;
                $body
            }
            __K::Plain(__H::Sha3_512) => {
                type $E = __e::Sha3_512;
                $body
            }
            __K::Hmac(__H::Sha1) => {
                type $E = __e::HmacSha1;
                $body
            }
            __K::Hmac(__H::Sha256) => {
                type $E = __e::HmacSha256;
                $body
            }
            __K::Hmac(__H::Sha384) => {
                type $E = __e::HmacSha384;
                $body
            }
            __K::Hmac(__H::Sha512) => {
                type $E = __e::HmacSha512;
                $body
            }
            __K::Hmac(__H::Md5) => {
                type $E = __e::HmacMd5;
                $body
            }
            __K::Hmac(__H::Md4) => {
                type $E = __e::HmacMd4;
                $body
            }
            __K::Hmac(__H::Md2) => {
                type $E = __e::HmacMd2;
                $body
            }
            __K::Hmac(__H::Sha3_256) => {
                type $E = __e::HmacSha3_256;
                $body
            }
            __K::Hmac(__H::Sha3_384) => {
                type $E = __e::HmacSha3_384;
                $body
            }
            __K::Hmac(__H::Sha3_512) => {
                type $E = __e::HmacSha3_512;
                $body
            }
            __K::Cmac => {
                type $E = __e::Cmac;
                $body
            }
            __K::Gmac => {
                type $E = __e::Gmac;
                $body
            }
            __K::Xof(__X::Shake128) => {
                type $E = __e::Shake128;
                $body
            }
            __K::Xof(__X::Shake256) => {
                type $E = __e::Shake256;
                $body
            }
            __K::Xof(__X::CShake128) => {
                type $E = __e::CShake128;
                $body
            }
            __K::Xof(__X::CShake256) => {
                type $E = __e::CShake256;
                $body
            }
            __K::Xof(__X::Kmac128) => {
                type $E = __e::Kmac128;
                $body
            }
            __K::Xof(__X::Kmac256) => {
                type $E = __e::Kmac256;
                $body
            }
        }
    }};
}

// ------------------------------------------------------------ object header

nt_types::abi_struct! {
    #[layout(size = 48, no_padding)]
    /// The object header (D581 item 1): the first 48 bytes of a hash,
    /// multi-hash, KDF-key, cipher-key, asymmetric-key or secret object, in
    /// the caller's buffer ([`Place::Caller`]) or a process-heap block. One
    /// aligned word per field: bcrypt.dll reaches each through its address
    /// with atomics (D688 rule 1: the program holds the memory, so no
    /// reference is formed over it), the tag stored last and cleared first.
    /// Its size is observable: the shortest buffer a program may pass is
    /// `ObjectLength - HASH_SLACK` (or `KEY_SLACK`), which must hold it and
    /// the state after it (the footprint asserts below, [`crate::kdf::KdfKey`]).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjectHeader {
        /// `tag` is a [`crate::tag`] value; `word1` the object's
        /// [`object_kind`], whether a thread holds it, and its number
        /// (D1424, D1434).
        pub head: crate::ObjectHead = 0,
        /// The matrix index of the object's algorithm.
        pub alg: u32 = 8,
        /// [`object_flag`].
        pub flags: u32 = 12,
        /// Not used, 0 (D581 item 8's busy word until D1434).
        pub busy: u32 = 16,
        /// The bytes the object uses from its handle (what destroy wipes).
        pub used: u32 = 20,
        /// The algorithm handle, for `ProviderHandle` (never dereferenced).
        pub provider: u64 = 24,
        /// The object's process-heap block, or 0.
        pub block: u64 = 32,
        /// A multi-hash's element count, a KDF key's secret length.
        pub count: u32 = 40,
        /// Reserved, 0 (a KDF key's HKDF hash, [`crate::kdf`]).
        pub extra: u32 = 44,
    }
}

/// The size of the [`ObjectHeader`]; the state follows it.
pub const HEADER: u64 = size_of::<ObjectHeader>() as u64;

/// The header's kind word.
pub mod object_kind {
    pub const SINGLE: u32 = 1;
    pub const MULTI: u32 = 2;
    pub const KDF_KEY: u32 = 3;
    /// A cipher key (Task 37, D608 item 4).
    pub const CIPHER_KEY: u32 = 4;
    /// Reserved for Task 38's asymmetric keys (D608 item 4).
    pub const ASYMMETRIC_KEY: u32 = 5;
}

/// The header's flag bits.
pub mod object_flag {
    /// Made from an HMAC open.
    pub const HMAC: u32 = 0x1;
    pub const REUSABLE: u32 = 0x2;
    /// The object is a process-heap block bcrypt.dll allocated.
    pub const PROVIDER_ALLOCATED: u32 = 0x4;
    /// A non-reusable hash after its finish.
    pub const FINISHED: u32 = 0x8;
    /// A KDF key's HKDF state is final ([`crate::kdf`]).
    pub const HKDF_FINAL: u32 = 0x10;
    /// A KDF key's PRK is its secret (`HkdfPrkAndFinalize`).
    pub const HKDF_PRK_IS_SECRET: u32 = 0x20;
}

// ------------------------------------------------------------ buffers

/// How much shorter than `ObjectLength` the shortest accepted buffer is,
/// past the padding to the handle: 22 for hash and multi-hash objects
/// (D584 item 2), 30 for KDF keys (D585 item 4).
pub const HASH_SLACK: u32 = 22;
pub const KEY_SLACK: u32 = 30;

/// Where an object goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A process-heap block of `ObjectLength` bytes.
    Heap,
    /// The caller's buffer; the handle is this 16-aligned address in it.
    Caller(u64),
}

/// The padding from `addr` to the next 16-aligned address.
pub fn padding(addr: u64) -> u64 {
    addr.wrapping_neg() & 15
}

/// Windows' buffer rule (D584 item 2): NULL and 0 allocate; NULL with a
/// length is `STATUS_INVALID_PARAMETER`; a buffer that cannot hold the
/// padding plus `object_length - slack` bytes is `STATUS_BUFFER_TOO_SMALL`.
pub fn place(buffer: u64, len: u32, object_length: u32, slack: u32) -> Result<Place, u32> {
    if buffer == 0 {
        return if len == 0 { Ok(Place::Heap) } else { Err(INVALID_PARAMETER) };
    }
    let need = padding(buffer) + u64::from(object_length.saturating_sub(slack));
    if u64::from(len) < need { Err(BUFFER_TOO_SMALL) } else { Ok(Place::Caller(buffer + padding(buffer))) }
}

/// `dwFlags` of `BCryptCreateHash` and `BCryptCreateMultiHash`: 0 or
/// `BCRYPT_HASH_REUSABLE_FLAG`; the answer is whether it was given.
pub fn create_flags(f: u32) -> Result<bool, u32> {
    if f & !flags::REUSABLE != 0 { Err(INVALID_PARAMETER) } else { Ok(f != 0) }
}

/// The secret a kind takes (D584 item 3, D592 item 3): none for a plain
/// hash, SHAKE or CSHAKE; any for HMAC (NULL with a length faults while it
/// is read); any for KMAC, but NULL with a length is
/// `STATUS_INVALID_PARAMETER`; 16, 24 or 32 bytes for AES-CMAC
/// (`STATUS_INVALID_PARAMETER`) and AES-GMAC (`STATUS_INVALID_BUFFER_SIZE`).
pub fn check_secret(kind: Kind, null: bool, len: u32) -> Result<(), u32> {
    let aes = matches!(len, 16 | 24 | 32);
    let given = !null || len != 0;
    match kind {
        Kind::Plain(_) if given => Err(INVALID_PARAMETER),
        Kind::Xof(x) if x.kmac() && null && len != 0 => Err(INVALID_PARAMETER),
        Kind::Xof(x) if !x.kmac() && given => Err(INVALID_PARAMETER),
        Kind::Cmac if !aes => Err(INVALID_PARAMETER),
        Kind::Gmac if !aes => Err(INVALID_BUFFER_SIZE),
        _ => Ok(()),
    }
}

/// Is a hash made with create flags `create_reusable` from handle `s`
/// reusable? The create flag, an open with `BCRYPT_HASH_REUSABLE_FLAG` or
/// 0x40, or a pseudo-handle (D584 item 3, D592 item 3).
pub fn reusable(s: &State, pseudo: bool, create_reusable: bool) -> bool {
    create_reusable || pseudo || s.flags & (flags::REUSABLE | flags::MULTI) != 0
}

/// The hash algorithm a handle names, for `BCryptCreateHash`,
/// `BCryptHash` and `BCryptCreateMultiHash`: anything but a hash is
/// `STATUS_NOT_SUPPORTED` (D584 item 3).
pub fn hash_kind(s: &State) -> Result<Kind, u32> {
    Kind::of(s.alg, s.hmac()).ok_or(NOT_SUPPORTED)
}

/// A handle's `ObjectLength` (the matrix's, D574).
pub fn object_length(s: &State) -> u32 {
    match s.property(Prop::ObjectLength, 0) {
        Ok(Answer::Dword(v)) => v,
        _ => 0,
    }
}

// ------------------------------------------------------------ data and finish

/// `BCryptHashData`'s and `BCryptFinishHash`'s flag check.
pub fn check_flags_zero(f: u32) -> Result<(), u32> {
    if f != 0 { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// `BCRYPT_HASH_DONT_RESET_FLAG` (D592 item 4).
pub const DONT_RESET: u32 = 0x1;

/// `BCryptFinishHash`'s flags and output (D584 item 4, D592 item 4): 0, or
/// `BCRYPT_HASH_DONT_RESET_FLAG` on an XOF (the answer: a partial output);
/// a NULL output, whatever its length, and a `cbOutput` other than the
/// digest length of a fixed-length hash are `STATUS_INVALID_PARAMETER`.
/// `BCryptHash` checks its output the same way with flags 0.
pub fn finish_args(kind: Kind, f: u32, null: bool, len: u32) -> Result<bool, u32> {
    let partial = match f {
        0 => false,
        DONT_RESET if kind.is_xof() => true,
        _ => return Err(INVALID_PARAMETER),
    };
    if null || (!kind.is_xof() && len as usize != kind.digest_len()) {
        return Err(INVALID_PARAMETER);
    }
    Ok(partial)
}

/// The size of the chunks an XOF's output is squeezed in (a stack buffer).
pub const CHUNK: usize = 1024;

/// An output of `total` bytes of engine `e`, handed to `sink` in chunks of
/// at most [`CHUNK`] bytes: a fixed-length hash's value (`total` its digest
/// length, `e` finalized, so callers pass a clone), or an XOF's next
/// `total` bytes, `partial` for `BCRYPT_HASH_DONT_RESET_FLAG` (`e` then
/// keeps squeezing). Temporaries are wiped.
pub fn output<E: Engine>(kind: Kind, e: &mut E, partial: bool, total: u64, mut sink: impl FnMut(&[u8])) {
    let mut buf = [0u8; CHUNK];
    if kind.is_xof() {
        e.start_output(if partial { None } else { Some(total) });
        let mut left = total;
        while left > 0 {
            let n = left.min(CHUNK as u64) as usize;
            e.read(&mut buf[..n]);
            sink(&buf[..n]);
            left -= n as u64;
        }
    } else {
        let n = kind.digest_len();
        e.clone().finish_into(&mut buf[..n]);
        sink(&buf[..n]);
    }
    wipe(&mut buf);
}

/// The state of an object for data, finish and DeriveKeyCapi: a
/// multi-hash or a finished non-reusable object is `STATUS_INVALID_HANDLE`.
pub fn check_live(object_kind: u32, object_flags: u32) -> Result<(), u32> {
    if object_kind != object_kind::SINGLE || object_flags & object_flag::FINISHED != 0 {
        Err(INVALID_HANDLE)
    } else {
        Ok(())
    }
}

// ------------------------------------------------------------ properties

/// `BCryptGetProperty` on a hash or multi-hash object (D584 item 7, D592
/// item 6).
pub fn property(alg: usize, hmac: bool, reusable: bool, prop: Prop, provider: u64) -> Result<Answer, u32> {
    let s = State::open(alg, if hmac { flags::HMAC } else { 0 });
    match prop {
        Prop::ProviderHandle => Ok(Answer::Handle(provider)),
        Prop::IsReusableHash => Ok(Answer::Dword(reusable as u32)),
        Prop::AlgorithmName | Prop::HashDigestLength | Prop::IsKeyedHash | Prop::PrimitiveType | Prop::HashOIDList => {
            s.property(prop, provider)
        }
        _ => Err(NOT_SUPPORTED),
    }
}

/// `BCryptGetProperty` on a hash or multi-hash object once the handle is
/// known (D584 item 7): the arguments as on algorithm handles, then
/// [`property`]; a short buffer reports the answer's size.
#[allow(clippy::too_many_arguments)]
pub fn get(
    alg: usize,
    hmac: bool,
    reusable: bool,
    provider: u64,
    name: impl FnMut(usize) -> u16,
    name_null: bool,
    result_null: bool,
    output_null: bool,
    cb_output: u32,
    f: u32,
) -> state::Get {
    let fail = |status| state::Get { status, size: None, answer: None };
    if let Err(e) = state::check_args(f, name_null, result_null) {
        return fail(e);
    }
    let answer = match state::find_property(name).and_then(|p| property(alg, hmac, reusable, p, provider)) {
        Ok(a) => a,
        Err(e) => return fail(e),
    };
    let (status, size) = state::fits(&answer, output_null, cb_output, answer.size());
    let answer = (status == SUCCESS && !output_null).then_some(answer);
    state::Get { status, size: Some(size), answer }
}

/// What a successful `BCryptSetProperty` on a hash object sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetHash {
    /// AES-GMAC's nonce (12 bytes).
    Iv,
    /// cSHAKE's N.
    FunctionName,
    /// cSHAKE's and KMAC's S.
    Customization,
}

/// `BCryptSetProperty` on a hash object (D584 items 7 and 8, D592 item 5),
/// once the property is known: `IV` on AES-GMAC (nonzero flags
/// `STATUS_INVALID_PARAMETER`, a length other than 12
/// `STATUS_INVALID_BUFFER_SIZE`, NULL `STATUS_REQUEST_OUT_OF_SEQUENCE`);
/// `CustomizationString` on CSHAKE and KMAC and `FunctionNameString` on
/// CSHAKE (nonzero flags or NULL with a length `STATUS_INVALID_PARAMETER`),
/// both `STATUS_INVALID_PARAMETER` on every other hash; any other name
/// `STATUS_NOT_SUPPORTED`.
pub fn set_property(kind: Kind, prop: Prop, f: u32, input_null: bool, cb: u32) -> Result<SetHash, u32> {
    match prop {
        Prop::IV if kind == Kind::Gmac => {
            if f != 0 {
                Err(INVALID_PARAMETER)
            } else if cb != 12 {
                Err(INVALID_BUFFER_SIZE)
            } else if input_null {
                Err(REQUEST_OUT_OF_SEQUENCE)
            } else {
                Ok(SetHash::Iv)
            }
        }
        Prop::CustomizationString | Prop::FunctionNameString => {
            let takes = if prop == Prop::FunctionNameString { kind.takes_n() } else { kind.takes_s() };
            if !takes || f != 0 || (input_null && cb != 0) {
                Err(INVALID_PARAMETER)
            } else if prop == Prop::FunctionNameString {
                Ok(SetHash::FunctionName)
            } else {
                Ok(SetHash::Customization)
            }
        }
        _ => Err(NOT_SUPPORTED),
    }
}

/// The process-heap block that holds a CSHAKE or KMAC object's key, N and
/// S (D592 item 5): three 32-bit lengths and a reserved word, then the
/// bytes in that order.
pub mod custom {
    use nt_types::abi::Plain;

    nt_types::abi_struct! {
        #[layout(size = 16, no_padding, plain)]
        /// The block's header: built and parsed as bytes ([`Plain`]), since
        /// bcrypt.dll copies the block whole and the program never holds it.
        #[repr(C)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct CustomHeader {
            pub key_len: u32 = 0,
            pub n_len: u32 = 4,
            pub s_len: u32 = 8,
            /// Reserved, 0.
            pub _r: u32 = 12,
        }
    }

    pub const HEADER: u64 = CustomHeader::SIZE as u64;

    /// The block's size for a key, N and S of these lengths.
    pub fn size(key: u32, n: u32, s: u32) -> u64 {
        HEADER + u64::from(key) + u64::from(n) + u64::from(s)
    }

    /// The key, N and S of a block's bytes.
    pub fn parts(block: &[u8]) -> (&[u8], &[u8], &[u8]) {
        let c = CustomHeader::read_from(block).expect("a block holds its header");
        let (k, n, s) = (c.key_len as usize, c.n_len as usize, c.s_len as usize);
        let h = HEADER as usize;
        (&block[h..h + k], &block[h + k..h + k + n], &block[h + k + n..h + k + n + s])
    }

    /// A block's header for these lengths.
    pub fn header(key: u32, n: u32, s: u32) -> [u8; CustomHeader::SIZE] {
        let mut b = [0u8; CustomHeader::SIZE];
        CustomHeader { key_len: key, n_len: n, s_len: s, _r: 0 }.write_to(&mut b);
        b
    }
}

// ------------------------------------------------------------ multi-hash

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 0x10)]
    /// `BCRYPT_MULTI_HASH_OPERATION` on x64 (mingw-w64's `bcrypt.h`; D584
    /// item 9): one element of `BCryptProcessMultiOperations`' array, in the
    /// program's memory, read field by field (the 4 bytes after `cbBuffer`
    /// are padding).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MultiHashOperation {
        pub i_hash: u32 = 0 | 0x0,
        /// [`HASH_DATA`] or [`FINISH_HASH`].
        pub hash_operation: u32 = 4 | 0x4,
        pub pb_buffer: Ptr = 8 | 0x8,
        pub cb_buffer: u32 = 16 | 0xc,
    }
}

/// The size of [`MultiHashOperation`], which `cbOperations` counts in.
const OPERATION_SIZE: u32 = size_of::<MultiHashOperation>() as u32;
/// `BCRYPT_OPERATION_TYPE_HASH`.
pub const OPERATION_TYPE_HASH: u32 = 1;
/// `BCRYPT_HASH_OPERATION_HASH_DATA`, `_FINISH_HASH`.
pub const HASH_DATA: u32 = 1;
pub const FINISH_HASH: u32 = 2;

/// A multi-hash object's total size for `n` elements (D584 item 9): 0
/// elements or a size above 0xFFFFFFFF is `STATUS_INVALID_PARAMETER`.
pub fn multi_size(per_object: u32, per_element: u32, n: u32) -> Result<u32, u32> {
    let total = u64::from(per_object) + u64::from(per_element) * u64::from(n);
    if n == 0 || total > u64::from(u32::MAX) { Err(INVALID_PARAMETER) } else { Ok(total as u32) }
}

/// A handle's `MultiObjectLength` pair.
pub fn multi_lengths(s: &State) -> (u32, u32) {
    match s.property(Prop::MultiObjectLength, 0) {
        Ok(Answer::Pair([a, b])) => (a, b),
        _ => (0, 0),
    }
}

/// The algorithm checks of `BCryptCreateMultiHash`, after its arguments
/// (D584 item 9, D592 item 7): a hash opened with 0x40, not HMAC-MD2,
/// HMAC-MD4 or AES-GMAC, or the pseudo-handle of a plain fixed-length hash;
/// else `STATUS_NOT_SUPPORTED`.
pub fn multi_kind(s: &State, pseudo: bool) -> Result<Kind, u32> {
    let k = hash_kind(s)?;
    let refused = matches!(k, Kind::Gmac | Kind::Hmac(HashAlg::Md2) | Kind::Hmac(HashAlg::Md4));
    let ok = if pseudo { matches!(k, Kind::Plain(_)) } else { s.flags & flags::MULTI != 0 && !refused };
    if ok { Ok(k) } else { Err(NOT_SUPPORTED) }
}

/// `BCryptProcessMultiOperations`' arguments after the handle: the number
/// of operations, or `STATUS_INVALID_PARAMETER`.
pub fn operations(op_type: u32, null: bool, cb: u32, f: u32) -> Result<usize, u32> {
    if op_type != OPERATION_TYPE_HASH || null || cb == 0 || !cb.is_multiple_of(OPERATION_SIZE) || f != 0 {
        Err(INVALID_PARAMETER)
    } else {
        Ok((cb / OPERATION_SIZE) as usize)
    }
}

/// One operation of the array, checked before any runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpCheck {
    Ok,
    /// An index past the elements: the call succeeds with nothing applied
    /// (D584 item 1, Windows 26100's answer).
    OutOfRange,
    Refused(u32),
}

/// Check operation (`i_hash`, `op`, `cb`) of an `n`-element object whose
/// digests are `digest` bytes.
pub fn check_operation(i_hash: u32, op: u32, cb: u32, n: u32, digest: usize) -> OpCheck {
    if i_hash >= n {
        OpCheck::OutOfRange
    } else if (op != HASH_DATA && op != FINISH_HASH) || (op == FINISH_HASH && cb as usize != digest) {
        OpCheck::Refused(INVALID_PARAMETER)
    } else {
        OpCheck::Ok
    }
}

/// The table index of AES (`BCryptDeriveKeyCapi`'s target, D585 item 1).
pub fn is_aes(alg: usize) -> bool {
    tables::ALGS.get(alg).is_some_and(|a| a.name == "AES")
}

// The footprints fit Windows' shortest buffers (D584 item 2, D586 item 5),
// for the target this crate is built for.
const _: () = {
    use core::mem::size_of;
    use engines::*;
    let h = HEADER as usize;
    assert!(h + size_of::<Sha1>() <= 304 && h + size_of::<Sha256>() <= 304);
    assert!(h + size_of::<Sha384>() <= 400 && h + size_of::<Sha512>() <= 400);
    assert!(h + size_of::<Md5>() <= 288 && h + size_of::<Md4>() <= 288 && h + size_of::<Md2>() <= 288);
    assert!(h + size_of::<HmacSha1>() <= 400 && h + size_of::<HmacSha256>() <= 400);
    assert!(h + size_of::<HmacSha384>() <= 560 && h + size_of::<HmacSha512>() <= 560);
    assert!(h + size_of::<HmacMd5>() <= 352);
    assert!(h + size_of::<HmacMd4>() <= 288 && h + size_of::<HmacMd2>() <= 288);
    assert!(h + size_of::<Cmac>() <= 784 && h + size_of::<Gmac>() <= 2896);
    assert!(core::mem::align_of::<Gmac>() <= 16 && core::mem::align_of::<Cmac>() <= 16);
    // The SHA-3 family (D592 item 3): ObjectLength 438 (HMAC 982), 838 for
    // CSHAKE and 854 for KMAC, less 22.
    assert!(h + size_of::<Sha3_256>() <= 416 && h + size_of::<Sha3_384>() <= 416 && h + size_of::<Sha3_512>() <= 416);
    assert!(h + size_of::<HmacSha3_256>() <= 960 && h + size_of::<HmacSha3_384>() <= 960);
    assert!(h + size_of::<HmacSha3_512>() <= 960);
    assert!(h + size_of::<Shake128>() <= 416 && h + size_of::<Shake256>() <= 416);
    assert!(h + size_of::<CShake128>() <= 816 && h + size_of::<CShake256>() <= 816);
    assert!(h + size_of::<Kmac128>() <= 832 && h + size_of::<Kmac256>() <= 832);
    assert!(core::mem::align_of::<Kmac128>() <= 16 && core::mem::align_of::<HmacSha3_256>() <= 16);
};

/// Wipe `b` (volatile writes, then a compiler fence: the `zeroize` crate).
pub fn wipe(b: &mut [u8]) {
    zeroize::Zeroize::zeroize(b);
}

/// An engine's value without changing it: a clone is finalized (and wiped
/// when dropped, D586 item 1).
pub fn peek<E: Engine>(e: &E, out: &mut [u8]) {
    e.clone().finish_into(out);
}
