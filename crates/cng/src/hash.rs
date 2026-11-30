//! Hash, HMAC, AES-CMAC and AES-GMAC objects (M9 Task 36, D581, D584,
//! D586): which state type an object holds, the state types themselves
//! over the RustCrypto crates, the object header's layout, Windows' buffer
//! rule, and the argument rules of `BCryptCreateHash`, `BCryptHashData`,
//! `BCryptFinishHash`, `BCryptDuplicateHash`, `BCryptHash`,
//! `BCryptCreateMultiHash` and `BCryptProcessMultiOperations`.
//!
//! `bcrypt.dll` keeps a state in guest memory (D581 item 1) and reaches it
//! through a typed view; the [`with_engine!`](crate::with_engine) macro
//! names the concrete type of an object's [`Kind`].

use crate::class;
use crate::open::flags;
use crate::prop::{Answer, Prop};
use crate::state::State;
use crate::status::*;
use crate::tables::{self, ALGS};
use aes::{Aes128, Aes192, Aes256};
use cmac::Cmac;
use digest::{Digest, KeyInit, Mac};

/// The seven hash functions of the matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HashAlg {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
    Md5,
    Md4,
    Md2,
}

impl HashAlg {
    pub const ALL: [HashAlg; 7] =
        [HashAlg::Sha1, HashAlg::Sha256, HashAlg::Sha384, HashAlg::Sha512, HashAlg::Md5, HashAlg::Md4, HashAlg::Md2];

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
            HashAlg::Sha256 => 32,
            HashAlg::Sha384 => 48,
            HashAlg::Sha512 => 64,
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
        }
    }
}

/// What a hash object computes, which decides its state type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain(HashAlg),
    Hmac(HashAlg),
    Cmac,
    Gmac,
}

impl Kind {
    /// The object a hash algorithm handle makes: `alg` a matrix index,
    /// `hmac` the open's HMAC flag (AES-CMAC opened so computes the plain
    /// CMAC, D584 item 3).
    pub fn of(alg: usize, hmac: bool) -> Option<Kind> {
        let a = ALGS.get(alg)?;
        if a.class != class::HASH {
            return None;
        }
        match a.name {
            "AES-CMAC" => Some(Kind::Cmac),
            "AES-GMAC" => Some(Kind::Gmac),
            _ => HashAlg::from_name(a.name).map(|h| if hmac { Kind::Hmac(h) } else { Kind::Plain(h) }),
        }
    }

    pub fn digest_len(self) -> usize {
        match self {
            Kind::Plain(h) | Kind::Hmac(h) => h.digest_len(),
            Kind::Cmac | Kind::Gmac => 16,
        }
    }

    /// Does the object take a secret?
    pub fn keyed(self) -> bool {
        !matches!(self, Kind::Plain(_))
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

/// A hash object's state: one of the crates' types, or [`CmacAny`] or
/// [`Gmac`]. Every operation is total: the secret was checked by
/// [`check_secret`] before [`Engine::new`].
pub trait Engine: Clone + Sized + 'static {
    /// The initial (keyed) state.
    fn new(secret: &[u8]) -> Self;
    fn update(&mut self, data: &[u8]);
    /// The value, `out` being the digest length.
    fn finish_into(self, out: &mut [u8]);
    /// Back to the initial keyed state.
    fn reset(&mut self);
    /// Can data be hashed and the value taken? (AES-GMAC needs its nonce.)
    fn ready(&self) -> bool {
        true
    }
    /// AES-GMAC's 12-byte nonce; other states have none.
    fn set_iv(&mut self, _iv: &[u8]) {}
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

plain_engine!(sha1::Sha1, sha2::Sha256, sha2::Sha384, sha2::Sha512, md5::Md5, md4::Md4, md2::Md2);

macro_rules! hmac_engine {
    ($($d:ty),*) => {$(
        impl Engine for hmac::HmacReset<$d> {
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

hmac_engine!(sha1::Sha1, sha2::Sha256, sha2::Sha384, sha2::Sha512, md5::Md5, md4::Md4, md2::Md2);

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
    pub type HmacSha1 = hmac::HmacReset<sha1::Sha1>;
    pub type HmacSha256 = hmac::HmacReset<sha2::Sha256>;
    pub type HmacSha384 = hmac::HmacReset<sha2::Sha384>;
    pub type HmacSha512 = hmac::HmacReset<sha2::Sha512>;
    pub type HmacMd5 = hmac::HmacReset<md5::Md5>;
    pub type HmacMd4 = hmac::HmacReset<md4::Md4>;
    pub type HmacMd2 = hmac::HmacReset<md2::Md2>;
    pub type Cmac = super::CmacAny;
    pub type Gmac = crate::gmac::Gmac;
}

/// Run `$body` with `$E` the state type of kind `$kind`.
#[macro_export]
macro_rules! with_engine {
    ($kind:expr, $E:ident => $body:expr) => {{
        use $crate::hash::{HashAlg as __H, Kind as __K, engines as __e};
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
            __K::Cmac => {
                type $E = __e::Cmac;
                $body
            }
            __K::Gmac => {
                type $E = __e::Gmac;
                $body
            }
        }
    }};
}

// ------------------------------------------------------------ object header

/// The object header (D581 item 1): one aligned word per field.
pub const HEADER: u64 = 48;

/// Header field offsets from the handle.
pub mod field {
    pub const TAG: u64 = 0;
    /// [`super::object_kind`].
    pub const KIND: u64 = 4;
    /// The matrix index of the object's algorithm.
    pub const ALG: u64 = 8;
    /// [`super::object_flag`].
    pub const FLAGS: u64 = 12;
    /// D581 item 8's busy word.
    pub const BUSY: u64 = 16;
    /// The bytes the object uses from its handle (what destroy wipes).
    pub const USED: u64 = 20;
    /// The algorithm handle, for `ProviderHandle` (never dereferenced).
    pub const PROVIDER: u64 = 24;
    /// The object's process-heap block, or 0.
    pub const BLOCK: u64 = 32;
    /// A multi-hash's element count, a KDF key's secret length.
    pub const COUNT: u64 = 40;
    /// Reserved, 0 (a KDF key's HKDF hash, [`crate::kdf`]).
    pub const EXTRA: u64 = 44;
    /// The state.
    pub const STATE: u64 = super::HEADER;
}

/// The header's kind word.
pub mod object_kind {
    pub const SINGLE: u32 = 1;
    pub const MULTI: u32 = 2;
    pub const KDF_KEY: u32 = 3;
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

/// The secret a kind takes (D584 item 3): none for a plain hash; any for
/// HMAC (NULL with a length faults while it is read); 16, 24 or 32 bytes
/// for AES-CMAC (`STATUS_INVALID_PARAMETER`) and AES-GMAC
/// (`STATUS_INVALID_BUFFER_SIZE`).
pub fn check_secret(kind: Kind, null: bool, len: u32) -> Result<(), u32> {
    let aes = matches!(len, 16 | 24 | 32);
    match kind {
        Kind::Plain(_) if !null || len != 0 => Err(INVALID_PARAMETER),
        Kind::Cmac if !aes => Err(INVALID_PARAMETER),
        Kind::Gmac if !aes => Err(INVALID_BUFFER_SIZE),
        _ => Ok(()),
    }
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

/// `BCryptFinishHash`'s output (D584 item 4): NULL or not exactly the
/// digest length is `STATUS_INVALID_PARAMETER`.
pub fn check_output(kind: Kind, null: bool, len: u32) -> Result<(), u32> {
    if null || len as usize != kind.digest_len() { Err(INVALID_PARAMETER) } else { Ok(()) }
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

/// `BCryptGetProperty` on a hash or multi-hash object (D584 item 7).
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

/// `BCryptSetProperty` on a hash object: only `IV` on AES-GMAC (D584 item
/// 8); every other name `STATUS_NOT_SUPPORTED`.
pub fn set_property(kind: Kind, prop: Prop) -> Result<(), u32> {
    if kind == Kind::Gmac && prop == Prop::IV { Ok(()) } else { Err(NOT_SUPPORTED) }
}

/// AES-GMAC's nonce input: exactly 12 bytes, else
/// `STATUS_INVALID_BUFFER_SIZE`; NULL `STATUS_REQUEST_OUT_OF_SEQUENCE`.
pub fn check_iv(null: bool, len: u32) -> Result<(), u32> {
    if len != 12 {
        Err(INVALID_BUFFER_SIZE)
    } else if null {
        Err(REQUEST_OUT_OF_SEQUENCE)
    } else {
        Ok(())
    }
}

// ------------------------------------------------------------ multi-hash

/// The size of `BCRYPT_MULTI_HASH_OPERATION`.
pub const OPERATION_SIZE: u32 = 24;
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
/// (D584 item 9): a hash opened with 0x40 (or one of its pseudo-handles),
/// not HMAC-MD2, HMAC-MD4 or AES-GMAC; else `STATUS_NOT_SUPPORTED`.
pub fn multi_kind(s: &State, pseudo: bool) -> Result<Kind, u32> {
    let k = hash_kind(s)?;
    let refused = matches!(k, Kind::Gmac | Kind::Hmac(HashAlg::Md2) | Kind::Hmac(HashAlg::Md4));
    if refused || (!pseudo && s.flags & flags::MULTI == 0) { Err(NOT_SUPPORTED) } else { Ok(k) }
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
