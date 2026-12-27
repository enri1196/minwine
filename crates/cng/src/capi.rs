//! The legacy CryptoAPI's random-number part, as advapi32 exports it
//! (M9 Task 46 step 2, D738 item 6): `CryptAcquireContext`'s argument
//! rules and the process's context table. The bytes come from
//! bcryptprimitives' `ProcessPrng`; nothing here generates any.
//!
//! Its hashing (D747): MD5 and SHA-1 on every context, SHA-256 on a
//! `PROV_RSA_AES` one, the argument rules of `CryptCreateHash`,
//! `CryptHashData`, `CryptGetHashParam` and `CryptDestroyHash`, and the
//! process's hash table ([`Hashes`]).
//!
//! D1309 adds the rest of the hashes (MD2, MD4, SSL3_SHAMD5, HMAC, SHA-384
//! and SHA-512), the session keys and their ciphers ([`keys`]) and the key
//! blobs ([`blob`]). RSA itself is bcrypt.dll's.

use crate::names::{self, Matched};
use digest::Digest;
use nt_types::abi::Plain;
use zeroize::Zeroize;

pub mod blob;
pub mod keys;

/// `PROV_RSA_FULL`.
pub const PROV_RSA_FULL: u32 = 1;
/// `PROV_RSA_AES`.
pub const PROV_RSA_AES: u32 = 24;

pub const CRYPT_VERIFYCONTEXT: u32 = 0xF000_0000;
pub const CRYPT_NEWKEYSET: u32 = 0x8;
pub const CRYPT_DELETEKEYSET: u32 = 0x10;
pub const CRYPT_MACHINE_KEYSET: u32 = 0x20;
pub const CRYPT_SILENT: u32 = 0x40;
pub const CRYPT_DEFAULT_CONTAINER_OPTIONAL: u32 = 0x80;

pub const NTE_BAD_UID: u32 = 0x8009_0001;
pub const NTE_BAD_FLAGS: u32 = 0x8009_0009;
pub const NTE_NO_MEMORY: u32 = 0x8009_000E;
pub const NTE_BAD_KEYSET: u32 = 0x8009_0016;
pub const NTE_PROV_TYPE_NOT_DEF: u32 = 0x8009_0017;
pub const NTE_KEYSET_NOT_DEF: u32 = 0x8009_0019;
pub const NTE_PROV_TYPE_NO_MATCH: u32 = 0x8009_001B;
pub const NTE_BAD_KEYSET_PARAM: u32 = 0x8009_001F;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_NOT_SUPPORTED: u32 = 50;
pub const ERROR_MORE_DATA: u32 = 234;
pub const ERROR_INTERNAL_ERROR: u32 = 1359;
pub const NTE_BAD_HASH: u32 = 0x8009_0002;
pub const NTE_BAD_KEY: u32 = 0x8009_0003;
pub const NTE_BAD_ALGID: u32 = 0x8009_0008;
pub const NTE_BAD_TYPE: u32 = 0x8009_000A;
pub const NTE_BAD_HASH_STATE: u32 = 0x8009_000C;

pub const CALG_MD2: u32 = 0x8001;
pub const CALG_MD4: u32 = 0x8002;
pub const CALG_MD5: u32 = 0x8003;
/// Also `CALG_SHA`.
pub const CALG_SHA1: u32 = 0x8004;
pub const CALG_MAC: u32 = 0x8005;
pub const CALG_SSL3_SHAMD5: u32 = 0x8008;
pub const CALG_HMAC: u32 = 0x8009;
pub const CALG_SHA_256: u32 = 0x800C;
pub const CALG_SHA_384: u32 = 0x800D;
pub const CALG_SHA_512: u32 = 0x800E;

pub const HP_ALGID: u32 = 1;
pub const HP_HASHVAL: u32 = 2;
pub const HP_HASHSIZE: u32 = 4;
pub const HP_HMAC_INFO: u32 = 5;

/// The key errors (D904, D1309).
pub const NTE_NO_KEY: u32 = 0x8009_000D;
pub const NTE_BAD_LEN: u32 = 0x8009_0004;
pub const NTE_BAD_DATA: u32 = 0x8009_0005;
pub const NTE_BAD_SIGNATURE: u32 = 0x8009_0006;
pub const NTE_BAD_VER: u32 = 0x8009_0007;
pub const NTE_BAD_KEY_STATE: u32 = 0x8009_000B;
pub const NTE_EXISTS: u32 = 0x8009_000F;
pub const NTE_PERM: u32 = 0x8009_0010;
pub const NTE_BAD_PROV_TYPE: u32 = 0x8009_0014;
pub const NTE_FAIL: u32 = 0x8009_0020;
pub const NTE_SILENT_CONTEXT: u32 = 0x8009_0022;
pub const ERROR_NO_MORE_ITEMS: u32 = 259;

/// `CryptGetProvParam`'s parameters minwine answers (D904).
pub const PP_ENUMALGS: u32 = 1;
pub const PP_IMPTYPE: u32 = 3;
pub const PP_NAME: u32 = 4;
pub const PP_VERSION: u32 = 5;
pub const PP_PROVTYPE: u32 = 16;
pub const PP_ENUMCONTAINERS: u32 = 2;
pub const PP_CONTAINER: u32 = 6;
pub const PP_ENUMALGS_EX: u32 = 22;
pub const PP_KEYSET_TYPE: u32 = 27;
pub const PP_SIG_KEYSIZE_INC: u32 = 34;
pub const PP_KEYX_KEYSIZE_INC: u32 = 35;
pub const PP_UNIQUE_CONTAINER: u32 = 36;
pub const PP_KEYSPEC: u32 = 39;
/// `CryptGetProvParam`'s enumeration flag.
pub const CRYPT_FIRST: u32 = 1;
/// `CRYPT_IMPL_SOFTWARE`.
pub const CRYPT_IMPL_SOFTWARE: u32 = 2;
/// `PP_VERSION`'s answer: version 2.0 (D904, inferred).
pub const PROVIDER_VERSION: u32 = 0x200;
/// `AT_KEYEXCHANGE`, `AT_SIGNATURE`.
pub const AT_KEYEXCHANGE: u32 = 1;
pub const AT_SIGNATURE: u32 = 2;
/// `CryptSignHash` and `CryptVerifySignature`: no hash OID in the padding.
pub const CRYPT_NOHASHOID: u32 = 1;
/// `CryptSignHash`'s flags (Learn).
pub const SIGN_FLAGS: u32 = 0x1 | 0x2 | 0x4;

/// `CryptHashData`'s one flag, which the Microsoft providers ignore.
pub const CRYPT_USERDATA: u32 = 1;

/// The Microsoft providers minwine answers for, with their types (Learn,
/// "Microsoft Cryptographic Service Providers").
pub const PROVIDERS: [(&str, u32); 4] = [
    ("Microsoft Base Cryptographic Provider v1.0", PROV_RSA_FULL),
    ("Microsoft Enhanced Cryptographic Provider v1.0", PROV_RSA_FULL),
    ("Microsoft Strong Cryptographic Provider", PROV_RSA_FULL),
    ("Microsoft Enhanced RSA and AES Cryptographic Provider", PROV_RSA_AES),
];

const VALID_FLAGS: u32 = CRYPT_VERIFYCONTEXT
    | CRYPT_NEWKEYSET
    | CRYPT_DELETEKEYSET
    | CRYPT_MACHINE_KEYSET
    | CRYPT_SILENT
    | CRYPT_DEFAULT_CONTAINER_OPTIONAL;

/// The providers in the order `CryptEnumProviders` lists them: the order
/// of their registry keys' names (D904; Windows lists more, `limit
/// crypt-providers`).
pub const ENUM_ORDER: [usize; 4] = [0, 1, 3, 2];

/// The provider a NULL name opens for a type: Windows' default provider of
/// that type (D904, inferred from the `Defaults\Provider Types` values
/// Windows 10 and 11 ship).
pub const fn default_provider(ptype: u32) -> usize {
    if ptype == PROV_RSA_AES { 3 } else { 2 }
}

/// A provider's name and type (`i` from [`ENUM_ORDER`] or an opened
/// context's [`Opened::provider`]).
pub fn provider(i: usize) -> Option<(&'static str, u32)> {
    PROVIDERS.get(i).copied()
}

/// What a `CryptAcquireContext` call asks for (D1309).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// A context with no key container (`CRYPT_VERIFYCONTEXT`).
    Verify,
    /// The existing key container.
    Open,
    /// A new one (`CRYPT_NEWKEYSET`).
    Create,
    /// Delete it (`CRYPT_DELETEKEYSET`); no context.
    Delete,
}

/// What `CryptAcquireContext` opened: the provider type and the provider's
/// index in the providers' table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    pub ptype: u32,
    pub provider: usize,
}

/// `CryptAcquireContext`'s arguments checked: what to do with the key
/// container, on which provider. The container itself is the caller's
/// (advapi32 keeps them in the registry, D1309). `provider` reads the
/// provider name's unit `i`; a NULL name (`None`) is the type's default
/// provider (D904). `container` says whether a container was named.
pub fn acquire_action(
    provider: Option<&mut dyn FnMut(usize) -> u16>,
    container: bool,
    ptype: u32,
    flags: u32,
) -> Result<(Action, Opened), u32> {
    if flags & !VALID_FLAGS != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    let verify = flags & CRYPT_VERIFYCONTEXT == CRYPT_VERIFYCONTEXT;
    if flags & CRYPT_VERIFYCONTEXT != 0 && !verify {
        // Part of the 0xF0000000 mask is not the flag.
        return Err(NTE_BAD_FLAGS);
    }
    if verify && flags & (CRYPT_NEWKEYSET | CRYPT_DELETEKEYSET) != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    if flags & CRYPT_NEWKEYSET != 0 && flags & CRYPT_DELETEKEYSET != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    if !matches!(ptype, PROV_RSA_FULL | PROV_RSA_AES) {
        return Err(NTE_PROV_TYPE_NOT_DEF);
    }
    let mut index = default_provider(ptype);
    if let Some(read) = provider {
        let list: [&str; 4] = PROVIDERS.map(|(n, _)| n);
        match names::compare(&list, read) {
            Matched::Exact(i) | Matched::OtherCase(i, _) => {
                if PROVIDERS[i].1 != ptype {
                    return Err(NTE_PROV_TYPE_NO_MATCH);
                }
                index = i;
            }
            Matched::Empty | Matched::None => return Err(NTE_KEYSET_NOT_DEF),
        }
    }
    let opened = Opened { ptype, provider: index };
    let action = if verify {
        if container {
            return Err(NTE_BAD_KEYSET_PARAM);
        }
        Action::Verify
    } else if flags & CRYPT_NEWKEYSET != 0 {
        Action::Create
    } else if flags & CRYPT_DELETEKEYSET != 0 {
        Action::Delete
    } else {
        Action::Open
    };
    Ok((action, opened))
}

/// How many contexts a process may hold at once.
pub const SLOTS: usize = 1024;
/// The first handle; each slot's is 16 more than the last.
pub const HANDLE_BASE: u64 = 0x4341_0000;

/// The process's live contexts: each slot holds the provider type, 0 when
/// free. A handle is a number derived from its slot, never a pointer.
#[derive(Debug)]
pub struct Contexts {
    slots: [u8; SLOTS],
    /// Each live slot's provider (an index into the providers' table).
    providers: [u8; SLOTS],
    /// Each live slot's `PP_ENUMALGS` position: the next algorithm.
    cursors: [u8; SLOTS],
    /// `CryptContextAddRef`'s references beyond the first.
    refs: [u32; SLOTS],
    /// Which opening of the slot this is, so that what was made on a
    /// released context is not taken for the next one's.
    stamps: [u32; SLOTS],
    opened: u32,
}

impl Default for Contexts {
    fn default() -> Self {
        Self::new()
    }
}

impl Contexts {
    pub const fn new() -> Contexts {
        Contexts {
            slots: [0; SLOTS],
            providers: [0; SLOTS],
            cursors: [0; SLOTS],
            refs: [0; SLOTS],
            stamps: [0; SLOTS],
            opened: 0,
        }
    }

    /// A new context of type `ptype` (its type's default provider), or
    /// `NTE_NO_MEMORY` when all are taken.
    pub fn open(&mut self, ptype: u32) -> Result<u64, u32> {
        self.open_provider(Opened { ptype, provider: default_provider(ptype) })
    }

    /// A new context of what [`acquire_action`] opened.
    pub fn open_provider(&mut self, o: Opened) -> Result<u64, u32> {
        let i = self.slots.iter().position(|&t| t == 0).ok_or(NTE_NO_MEMORY)?;
        self.slots[i] = o.ptype as u8;
        self.providers[i] = o.provider as u8;
        self.cursors[i] = 0;
        self.refs[i] = 0;
        self.opened = self.opened.wrapping_add(1);
        self.stamps[i] = self.opened;
        Ok(HANDLE_BASE + 16 * i as u64)
    }

    /// The provider (an index into the providers' table) of live context `h`.
    pub fn provider_of(&self, h: u64) -> Option<usize> {
        Self::slot(h).filter(|&i| self.slots[i] != 0).map(|i| usize::from(self.providers[i]))
    }

    /// `CryptGetProvParam(h, param, flags)`'s value (D904): `NTE_BAD_UID`
    /// for a context that is not live, `NTE_BAD_FLAGS` for a flag other
    /// than `PP_ENUMALGS`'s `CRYPT_FIRST`, `NTE_BAD_TYPE` for a parameter
    /// minwine does not answer (`limit crypt-prov-params`). `PP_ENUMALGS`
    /// gives the algorithm at the context's position (the first with
    /// `CRYPT_FIRST`), `ERROR_NO_MORE_ITEMS` past the last; the position
    /// moves on only when `advance` (the caller had room for the value).
    pub fn prov_param(&mut self, h: u64, param: u32, flags: u32, advance: bool) -> Result<ProvValue, u32> {
        let i = Self::slot(h).filter(|&i| self.slots[i] != 0).ok_or(NTE_BAD_UID)?;
        let ptype = u32::from(self.slots[i]);
        let allowed = if matches!(param, PP_ENUMALGS | PP_ENUMALGS_EX) { CRYPT_FIRST } else { 0 };
        if flags & !allowed != 0 {
            return Err(NTE_BAD_FLAGS);
        }
        let dword = |v: u32| ProvValue::Dword(v);
        match param {
            PP_NAME => Ok(ProvValue::Name(PROVIDERS[usize::from(self.providers[i])].0)),
            PP_PROVTYPE => Ok(dword(ptype)),
            PP_IMPTYPE => Ok(dword(CRYPT_IMPL_SOFTWARE)),
            PP_VERSION => Ok(dword(PROVIDER_VERSION)),
            PP_SIG_KEYSIZE_INC | PP_KEYX_KEYSIZE_INC => Ok(dword(8)),
            PP_ENUMALGS | PP_ENUMALGS_EX => {
                let at = if flags & CRYPT_FIRST != 0 { 0 } else { usize::from(self.cursors[i]) };
                let alg = keys::provider_algs(usize::from(self.providers[i]), at).ok_or(ERROR_NO_MORE_ITEMS)?;
                if advance {
                    self.cursors[i] = (at + 1) as u8;
                }
                Ok(if param == PP_ENUMALGS { ProvValue::Alg(alg) } else { ProvValue::AlgEx(alg) })
            }
            _ => Err(NTE_BAD_TYPE),
        }
    }

    /// The slot a handle names, live or not.
    pub fn slot(h: u64) -> Option<usize> {
        let off = h.checked_sub(HANDLE_BASE)?;
        (off % 16 == 0 && off / 16 < SLOTS as u64).then_some((off / 16) as usize)
    }

    /// The stamp of live context `h`: another one after it is released and
    /// its slot opened again.
    pub fn stamp(&self, h: u64) -> Option<u32> {
        Self::slot(h).filter(|&i| self.slots[i] != 0).map(|i| self.stamps[i])
    }

    /// Is `h` a live context?
    pub fn live(&self, h: u64) -> bool {
        Self::slot(h).is_some_and(|i| self.slots[i] != 0)
    }

    /// The provider type of live context `h`.
    pub fn kind(&self, h: u64) -> Option<u32> {
        Self::slot(h).map(|i| u32::from(self.slots[i])).filter(|&t| t != 0)
    }

    /// `CryptContextAddRef(h)`; false when it is not a live context.
    pub fn add_ref(&mut self, h: u64) -> bool {
        match Self::slot(h) {
            Some(i) if self.slots[i] != 0 && self.refs[i] < u32::MAX => {
                self.refs[i] += 1;
                true
            }
            _ => false,
        }
    }

    /// `CryptReleaseContext(h)`: one reference less. `Some(true)` when that
    /// was the last and the context is gone, `None` when `h` is not live.
    pub fn release(&mut self, h: u64) -> Option<bool> {
        let i = Self::slot(h).filter(|&i| self.slots[i] != 0)?;
        if self.refs[i] > 0 {
            self.refs[i] -= 1;
            return Some(false);
        }
        self.slots[i] = 0;
        Some(true)
    }

    /// Release `h`, whatever its references; false when it is not a live
    /// context.
    pub fn close(&mut self, h: u64) -> bool {
        match Self::slot(h) {
            Some(i) if self.slots[i] != 0 => {
                self.slots[i] = 0;
                true
            }
            _ => false,
        }
    }
}

/// `CryptCreateHash`'s answer for an algorithm, key and flags on a context
/// of type `ptype` (D747 §2, §3, D1309): the value's length (0 for a keyed
/// hash before `HP_HMAC_INFO`), or the error. `key` is whether a key handle
/// was given and is a live session key: `None` when it is not one, or none
/// was given.
pub fn hash_alg(ptype: u32, alg: u32, key: u64, live: bool, flags: u32) -> Result<usize, u32> {
    if flags != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    // A keyed hash needs a key, and an unkeyed one must have none.
    let keyed = matches!(alg, CALG_HMAC | CALG_MAC);
    if keyed != (key != 0) || (keyed && !live) {
        return Err(NTE_BAD_KEY);
    }
    match alg {
        CALG_HMAC => Ok(0),
        CALG_MD2 | CALG_MD4 | CALG_MD5 => Ok(16),
        CALG_SHA1 => Ok(20),
        CALG_SSL3_SHAMD5 => Ok(36),
        CALG_SHA_256 if ptype == PROV_RSA_AES => Ok(32),
        CALG_SHA_384 if ptype == PROV_RSA_AES => Ok(48),
        CALG_SHA_512 if ptype == PROV_RSA_AES => Ok(64),
        // CALG_MAC (a block cipher MAC) is minwine's limit (`limit
        // crypt-hash-algs`); the rest are no Microsoft provider's.
        _ => Err(NTE_BAD_ALGID),
    }
}

/// The longest hash value.
pub const MAX_HASH: usize = 64;

/// A running hash of one of the algorithms.
#[derive(Clone)]
pub(crate) enum Running {
    Md2(md2::Md2),
    Md4(md4::Md4),
    Md5(md5::Md5),
    Sha1(sha1::Sha1),
    /// `CALG_SSL3_SHAMD5`: MD5 then SHA-1 of the same data (SSL 3.0 and TLS
    /// 1.0's signature hash).
    ShaMd5(md5::Md5, sha1::Sha1),
    Sha256(sha2::Sha256),
    Sha384(sha2::Sha384),
    Sha512(sha2::Sha512),
}

impl Running {
    /// `None` for an algorithm that is no unkeyed hash.
    pub(crate) fn new(alg: u32) -> Option<Running> {
        Some(match alg {
            CALG_MD2 => Running::Md2(md2::Md2::new()),
            CALG_MD4 => Running::Md4(md4::Md4::new()),
            CALG_MD5 => Running::Md5(md5::Md5::new()),
            CALG_SHA1 => Running::Sha1(sha1::Sha1::new()),
            CALG_SSL3_SHAMD5 => Running::ShaMd5(md5::Md5::new(), sha1::Sha1::new()),
            CALG_SHA_256 => Running::Sha256(sha2::Sha256::new()),
            CALG_SHA_384 => Running::Sha384(sha2::Sha384::new()),
            CALG_SHA_512 => Running::Sha512(sha2::Sha512::new()),
            _ => return None,
        })
    }

    pub(crate) fn update(&mut self, data: &[u8]) {
        match self {
            Running::Md2(d) => d.update(data),
            Running::Md4(d) => d.update(data),
            Running::Md5(d) => d.update(data),
            Running::Sha1(d) => d.update(data),
            Running::ShaMd5(m, s) => {
                m.update(data);
                s.update(data);
            }
            Running::Sha256(d) => d.update(data),
            Running::Sha384(d) => d.update(data),
            Running::Sha512(d) => d.update(data),
        }
    }

    /// The value into `out`, and its length.
    pub(crate) fn finish(self, out: &mut [u8; MAX_HASH]) -> usize {
        fn put(out: &mut [u8], r: &[u8]) -> usize {
            out[..r.len()].copy_from_slice(r);
            r.len()
        }
        match self {
            Running::Md2(d) => put(out, &d.finalize()),
            Running::Md4(d) => put(out, &d.finalize()),
            Running::Md5(d) => put(out, &d.finalize()),
            Running::Sha1(d) => put(out, &d.finalize()),
            Running::ShaMd5(m, s) => {
                let n = put(out, &m.finalize());
                n + put(&mut out[n..], &s.finalize())
            }
            Running::Sha256(d) => put(out, &d.finalize()),
            Running::Sha384(d) => put(out, &d.finalize()),
            Running::Sha512(d) => put(out, &d.finalize()),
        }
    }
}

/// The block length HMAC pads a key to (RFC 2104) and the value's length,
/// for a hash HMAC takes here; `None` for the others.
pub fn hmac_hash(alg: u32) -> Option<(usize, usize)> {
    match alg {
        // MD2's compression block is 16 bytes, but RFC 2104's B is 64 for
        // MD5 and SHA-1 and Learn's default pad strings are 64 bytes: MD2
        // is left out rather than guessed at.
        CALG_MD4 | CALG_MD5 => Some((64, 16)),
        CALG_SHA1 => Some((64, 20)),
        CALG_SHA_256 => Some((64, 32)),
        CALG_SHA_384 => Some((128, 48)),
        CALG_SHA_512 => Some((128, 64)),
        _ => None,
    }
}

#[derive(Clone)]
#[expect(
    clippy::large_enum_variant,
    reason = "values live in a fixed table: this crate does not allocate for the CryptoAPI"
)]
enum Value {
    Running(Running),
    /// Finished by `HP_HASHVAL` (D747 §5): the digest, then zeros.
    Done([u8; MAX_HASH]),
    /// `CALG_HMAC` with this key, its hash not chosen yet (`HP_HMAC_INFO`).
    Keyed(u64),
    /// HMAC's inner and outer hash, both past the padded key.
    Hmac(Running, Running),
}

#[derive(Clone)]
struct Hash {
    /// The context it was made on; 0 once that context is released (§7).
    ctx: u64,
    /// Which release of a context that was ([`Hashes::releases`]).
    released: u32,
    alg: u32,
    len: u8,
    value: Value,
}

impl Hash {
    /// The value, the hash finished; `NTE_BAD_HASH_STATE` for an HMAC
    /// without its hash.
    fn finish(&mut self) -> Result<[u8; MAX_HASH], u32> {
        let mut out = [0u8; MAX_HASH];
        match &self.value {
            Value::Done(v) => return Ok(*v),
            Value::Keyed(_) => return Err(NTE_BAD_HASH_STATE),
            Value::Running(r) => {
                r.clone().finish(&mut out);
            }
            Value::Hmac(inner, outer) => {
                let n = inner.clone().finish(&mut out);
                let mut outer = outer.clone();
                outer.update(&out[..n]);
                out = [0; MAX_HASH];
                outer.finish(&mut out);
            }
        }
        self.value = Value::Done(out);
        Ok(out)
    }
}

/// How many hash objects a process may hold at once (D747 §3, inferred).
pub const HASH_SLOTS: usize = 1024;
/// The first hash handle; each slot's is 16 more than the last.
pub const HASH_BASE: u64 = 0x4348_0000;

/// A `CryptGetHashParam` value: `len` bytes of `bytes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    pub bytes: [u8; MAX_HASH],
    pub len: usize,
}

/// One slot of [`Hashes`]. `Free` is tag 0 with nothing else set, so a
/// table of free slots is zero bytes (the DLL's `.bss`, not `.data`).
#[repr(u8)]
#[expect(
    clippy::large_enum_variant,
    reason = "values live in a fixed table: this crate does not allocate for the CryptoAPI"
)]
enum Slot {
    Free = 0,
    Live(Hash) = 1,
}

impl Slot {
    fn as_mut(&mut self) -> Option<&mut Hash> {
        match self {
            Slot::Free => None,
            Slot::Live(h) => Some(h),
        }
    }

    fn is_free(&self) -> bool {
        matches!(self, Slot::Free)
    }
}

/// The process's live hash objects. A handle is a number derived from its
/// slot, never a pointer.
pub struct Hashes {
    slots: [Slot; HASH_SLOTS],
    /// The contexts released so far.
    releases: u32,
}

impl Default for Hashes {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for Hashes {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Hashes").field("live", &self.slots.iter().filter(|s| !s.is_free()).count()).finish()
    }
}

impl Hashes {
    pub const fn new() -> Hashes {
        Hashes { slots: [const { Slot::Free }; HASH_SLOTS], releases: 0 }
    }

    fn slot(h: u64) -> Option<usize> {
        let off = h.checked_sub(HASH_BASE)?;
        (off % 16 == 0 && off / 16 < HASH_SLOTS as u64).then_some((off / 16) as usize)
    }

    /// The live hash `h`, or `NTE_BAD_HASH`; `NTE_BAD_UID` when its
    /// context is gone (D747 §4, §7).
    fn get(&mut self, h: u64) -> Result<&mut Hash, u32> {
        let hash = Self::slot(h).and_then(|i| self.slots[i].as_mut()).ok_or(NTE_BAD_HASH)?;
        if hash.ctx == 0 {
            return Err(NTE_BAD_UID);
        }
        Ok(hash)
    }

    /// `CryptCreateHash` after its pointer check: a new empty hash of `alg`
    /// on context `ctx` (of type `ptype`, `None` when not live), `live`
    /// whether `key` is a session key.
    pub fn create(
        &mut self,
        ctx: u64,
        ptype: Option<u32>,
        alg: u32,
        key: u64,
        live: bool,
        flags: u32,
    ) -> Result<u64, u32> {
        let ptype = ptype.ok_or(NTE_BAD_UID)?;
        let len = hash_alg(ptype, alg, key, live, flags)?;
        let value = match Running::new(alg) {
            Some(r) => Value::Running(r),
            None => Value::Keyed(key),
        };
        self.place(Hash { ctx, released: 0, alg, len: len as u8, value })
    }

    /// A slot for `h`: a free one, else that of the hash orphaned longest
    /// ago, which the program should have destroyed before it released the
    /// context (Learn, `CryptReleaseContext`).
    fn place(&mut self, h: Hash) -> Result<u64, u32> {
        let i = match self.slots.iter().position(Slot::is_free) {
            Some(i) => i,
            None => {
                let orphan = |(i, s): (usize, &mut Slot)| s.as_mut().filter(|h| h.ctx == 0).map(|h| (h.released, i));
                let (_, i) = self.slots.iter_mut().enumerate().filter_map(orphan).min().ok_or(NTE_NO_MEMORY)?;
                self.empty(i);
                i
            }
        };
        self.slots[i] = Slot::Live(h);
        Ok(HASH_BASE + 16 * i as u64)
    }

    /// Free slot `i`, its value wiped.
    fn empty(&mut self, i: usize) {
        if let Slot::Live(Hash { value: Value::Done(v), .. }) = &mut self.slots[i] {
            v.zeroize();
        }
        self.slots[i] = Slot::Free;
    }

    /// `CryptDuplicateHash`: another hash in the same state.
    pub fn duplicate(&mut self, h: u64) -> Result<u64, u32> {
        let copy = self.get(h)?.clone();
        self.place(copy)
    }

    /// The hash's algorithm, context and value, the hash finished (for
    /// `CryptSignHash`, `CryptVerifySignature` and `CryptDeriveKey`).
    pub fn value(&mut self, h: u64) -> Result<(u32, u64, Param), u32> {
        let hash = self.get(h)?;
        let bytes = hash.finish()?;
        Ok((hash.alg, hash.ctx, Param { bytes, len: usize::from(hash.len) }))
    }

    /// The hash's context; `NTE_BAD_HASH` or `NTE_BAD_UID` as for any use.
    pub fn context(&mut self, h: u64) -> Result<u64, u32> {
        self.get(h).map(|x| x.ctx)
    }

    /// The key of an HMAC whose hash is not chosen yet, and whether
    /// `HP_HMAC_INFO` may be set: `NTE_BAD_TYPE` on an unkeyed hash
    /// (inferred), `NTE_BAD_HASH_STATE` once it is set.
    pub fn hmac_key(&mut self, h: u64) -> Result<u64, u32> {
        let hash = self.get(h)?;
        match hash.value {
            Value::Keyed(k) => Ok(k),
            _ if hash.alg == CALG_HMAC => Err(NTE_BAD_HASH_STATE),
            _ => Err(NTE_BAD_TYPE),
        }
    }

    /// `HP_HMAC_INFO` (RFC 2104): `key` padded with zeros to the hash's
    /// block (hashed first when longer) and XORed with the inner and the
    /// outer string, which default to 0x36 and 0x5C over the block. A string
    /// shorter than the block leaves the rest of the padded key as it is; a
    /// longer one is `NTE_BAD_LEN` (both inferred).
    pub fn set_hmac(
        &mut self,
        h: u64,
        alg: u32,
        key: &[u8],
        inner: Option<&[u8]>,
        outer: Option<&[u8]>,
    ) -> Result<(), u32> {
        let hash = self.get(h)?;
        if !matches!(hash.value, Value::Keyed(_)) {
            return Err(NTE_BAD_HASH_STATE);
        }
        let (block, len) = hmac_hash(alg).ok_or(NTE_BAD_ALGID)?;
        if [inner, outer].iter().flatten().any(|s| s.len() > block) {
            return Err(NTE_BAD_LEN);
        }
        let start = || Running::new(alg).ok_or(NTE_BAD_ALGID);
        let mut k = [0u8; 128];
        if key.len() > block {
            let mut r = start()?;
            r.update(key);
            let mut v = [0u8; MAX_HASH];
            let n = r.finish(&mut v);
            k[..n].copy_from_slice(&v[..n]);
            v.zeroize();
        } else {
            k[..key.len()].copy_from_slice(key);
        }
        let side = |text: Option<&[u8]>, default: u8| -> Result<Running, u32> {
            let mut pad = k;
            match text {
                Some(t) => pad.iter_mut().zip(t).for_each(|(a, b)| *a ^= b),
                None => pad.iter_mut().for_each(|a| *a ^= default),
            }
            let mut r = start()?;
            r.update(&pad[..block]);
            pad.zeroize();
            Ok(r)
        };
        let v = (side(inner, 0x36), side(outer, 0x5C));
        k.zeroize();
        hash.value = Value::Hmac(v.0?, v.1?);
        hash.len = len as u8;
        Ok(())
    }

    /// `CryptHashData`'s checks (D747 §4): can data be added to `h`?
    pub fn check_data(&mut self, h: u64, flags: u32) -> Result<(), u32> {
        let hash = self.get(h)?;
        if flags & !CRYPT_USERDATA != 0 {
            return Err(NTE_BAD_FLAGS);
        }
        match hash.value {
            Value::Running(_) | Value::Hmac(..) => Ok(()),
            Value::Done(_) => Err(NTE_BAD_HASH_STATE),
            // An HMAC without its hash (native run 52106714478, D1417).
            Value::Keyed(_) => Err(NTE_BAD_ALGID),
        }
    }

    /// Add `data` to `h` (after [`Hashes::check_data`]; checked again, as
    /// another thread may have finished or destroyed it).
    pub fn update(&mut self, h: u64, data: &[u8]) -> Result<(), u32> {
        match &mut self.get(h)?.value {
            Value::Running(r) | Value::Hmac(r, _) => {
                r.update(data);
                Ok(())
            }
            Value::Done(_) => Err(NTE_BAD_HASH_STATE),
            Value::Keyed(_) => Err(NTE_BAD_ALGID),
        }
    }

    /// `CryptGetHashParam`'s value of `param` for `h` (D747 §5), after the
    /// `pdwDataLen` check; `HP_HASHVAL` finishes the hash.
    pub fn param(&mut self, h: u64, param: u32, flags: u32) -> Result<Param, u32> {
        let hash = self.get(h)?;
        if flags != 0 {
            return Err(NTE_BAD_FLAGS);
        }
        let mut bytes = [0u8; MAX_HASH];
        let len = match param {
            HP_ALGID | HP_HASHSIZE => {
                // A DWORD.
                let v = if param == HP_ALGID { hash.alg } else { u32::from(hash.len) };
                bytes.iter_mut().zip(v.to_le_bytes()).for_each(|(b, v)| *b = v);
                4
            }
            HP_HASHVAL => {
                bytes = hash.finish()?;
                usize::from(hash.len)
            }
            _ => return Err(NTE_BAD_TYPE),
        };
        Ok(Param { bytes, len })
    }

    /// `CryptDestroyHash` (D747 §6): an orphaned hash is freed too.
    pub fn destroy(&mut self, h: u64) -> Result<(), u32> {
        let i = Self::slot(h).filter(|&i| !self.slots[i].is_free()).ok_or(NTE_BAD_HASH)?;
        self.empty(i);
        Ok(())
    }

    /// `CryptReleaseContext` of `ctx`: its hashes are orphaned (D747 §7).
    pub fn orphan(&mut self, ctx: u64) {
        self.releases = self.releases.wrapping_add(1);
        for hash in self.slots.iter_mut().filter_map(Slot::as_mut) {
            if hash.ctx == ctx {
                hash.ctx = 0;
                hash.released = self.releases;
            }
        }
    }
}

/// `CryptGetHashParam`'s buffer rule (D747 §5, Learn): `Ok(true)` to copy
/// the value and set the length, `Ok(false)` to set the length only (no
/// buffer), `Err(ERROR_MORE_DATA)` with the length set and nothing written.
pub fn fits(buffer: bool, capacity: u32, len: usize) -> Result<bool, u32> {
    match (buffer, (capacity as usize) < len) {
        (false, _) => Ok(false),
        (true, true) => Err(ERROR_MORE_DATA),
        (true, false) => Ok(true),
    }
}

/// An algorithm `PP_ENUMALGS` and `PP_ENUMALGS_EX` list: its id, its
/// default, least and most bits, the protocols it is for, and its short and
/// long name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlgInfo {
    pub alg: u32,
    pub bits: u32,
    pub min: u32,
    pub max: u32,
    pub protocols: u32,
    pub name: &'static str,
    pub long: &'static str,
}

/// A `CryptGetProvParam` value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProvValue {
    Dword(u32),
    /// An ANSI string, written with its NUL.
    Name(&'static str),
    /// A `PROV_ENUMALGS`.
    Alg(AlgInfo),
    /// A `PROV_ENUMALGS_EX`.
    AlgEx(AlgInfo),
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `PROV_ENUMALGS`: `ALG_ID`, `dwBitLen`, `dwNameLen`, `szName[20]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProvEnumAlgs {
        pub ai_algid: u32 = 0,
        pub bit_len: u32 = 4,
        pub name_len: u32 = 8,
        pub name: [u8; 20] = 12,
    }
}

nt_types::abi_struct! {
    #[layout(size = 88, no_padding, plain)]
    /// `PROV_ENUMALGS_EX` (Learn).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ProvEnumAlgsEx {
        pub ai_algid: u32 = 0,
        pub default_len: u32 = 4,
        pub min_len: u32 = 8,
        pub max_len: u32 = 12,
        pub protocols: u32 = 16,
        pub name_len: u32 = 20,
        pub name: [u8; 20] = 24,
        pub long_name_len: u32 = 44,
        pub long_name: [u8; 40] = 48,
    }
}

/// `sizeof(PROV_ENUMALGS)`.
pub const PROV_ENUMALGS_SIZE: usize = ProvEnumAlgs::SIZE;

impl ProvValue {
    /// The bytes written to `pbData` (at most 96) and their count.
    pub fn bytes(&self) -> ([u8; 96], usize) {
        fn put<const N: usize>(s: &str) -> [u8; N] {
            let mut b = [0u8; N];
            b[..s.len()].copy_from_slice(s.as_bytes());
            b
        }
        let mut out = [0u8; 96];
        let src: &[u8] = match self {
            ProvValue::Dword(v) => &v.to_le_bytes(),
            // The longest name is 53 bytes; the NUL is the zero after it.
            ProvValue::Name(n) => n.as_bytes(),
            ProvValue::Alg(a) => {
                let name_len = a.name.len() as u32 + 1;
                let v = ProvEnumAlgs { ai_algid: a.alg, bit_len: a.bits, name_len, name: put(a.name) };
                v.write_to(&mut out);
                return (out, ProvEnumAlgs::SIZE);
            }
            ProvValue::AlgEx(a) => {
                let v = ProvEnumAlgsEx {
                    ai_algid: a.alg,
                    default_len: a.bits,
                    min_len: a.min,
                    max_len: a.max,
                    protocols: a.protocols,
                    name_len: a.name.len() as u32 + 1,
                    name: put(a.name),
                    long_name_len: a.long.len() as u32 + 1,
                    long_name: put(a.long),
                };
                v.write_to(&mut out);
                return (out, ProvEnumAlgsEx::SIZE);
            }
        };
        out[..src.len()].copy_from_slice(src);
        let len = if matches!(self, ProvValue::Name(_)) { src.len() + 1 } else { src.len() };
        (out, len)
    }
}

/// `CryptEnumProviders(dwIndex, pdwReserved, dwFlags, ...)`'s provider
/// (D904): `ERROR_INVALID_PARAMETER` for a reserved pointer, `NTE_BAD_FLAGS`
/// for any flag (Learn), `ERROR_NO_MORE_ITEMS` past the last provider.
pub fn enum_provider(index: u32, reserved: bool, flags: u32) -> Result<(&'static str, u32), u32> {
    if reserved {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if flags != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    let i = *ENUM_ORDER.get(index as usize).ok_or(ERROR_NO_MORE_ITEMS)?;
    Ok(PROVIDERS[i])
}

/// `CryptEnumProviderTypes`, as [`enum_provider`]: the types with a provider,
/// and their names (Learn's sample prints the first).
pub fn enum_type(index: u32, reserved: bool, flags: u32) -> Result<(&'static str, u32), u32> {
    if reserved {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if flags != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    match index {
        0 => Ok(("RSA Full (Signature and Key Exchange)", PROV_RSA_FULL)),
        1 => Ok(("RSA Full and AES", PROV_RSA_AES)),
        _ => Err(ERROR_NO_MORE_ITEMS),
    }
}

/// `CryptSignHash` and `CryptVerifySignature`'s flags and key spec
/// (Learn): `NTE_BAD_FLAGS`, then `NTE_BAD_ALGID`.
pub fn sign_args(key_spec: u32, flags: u32) -> Result<(), u32> {
    if flags & !SIGN_FLAGS != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    if !matches!(key_spec, AT_KEYEXCHANGE | AT_SIGNATURE) {
        return Err(NTE_BAD_ALGID);
    }
    Ok(())
}

impl Hashes {
    /// `CryptSetHashParam(hHash, dwParam, pbData, dwFlags)` (D904), with
    /// `value` reading `HP_HASHVAL`'s bytes (`len` of them, the hash's
    /// size): the value replaces the hash's and finishes it, so more data
    /// is `NTE_BAD_HASH_STATE` (Learn's `CryptHashData`). `HP_HMAC_INFO` is
    /// [`Hashes::set_hmac`]; every other parameter is `NTE_BAD_TYPE`
    /// (inferred).
    pub fn set_param(&mut self, h: u64, param: u32, flags: u32, value: impl FnOnce(&mut [u8])) -> Result<(), u32> {
        let hash = self.get(h)?;
        if flags != 0 {
            return Err(NTE_BAD_FLAGS);
        }
        match param {
            HP_HASHVAL => {
                if matches!(hash.value, Value::Keyed(_)) {
                    return Err(NTE_BAD_HASH_STATE);
                }
                let mut v = [0u8; MAX_HASH];
                value(&mut v[..usize::from(hash.len)]);
                hash.value = Value::Done(v);
                Ok(())
            }
            _ => Err(NTE_BAD_TYPE),
        }
    }

    /// The size of hash `h`'s value (for `CryptSetHashParam`'s read).
    pub fn size_of(&mut self, h: u64) -> Option<usize> {
        self.get(h).ok().map(|hash| usize::from(hash.len))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_and_their_params() {
        // Enumeration in the registry keys' order.
        let names: std::vec::Vec<_> = (0..4).map(|i| enum_provider(i, false, 0).unwrap()).collect();
        assert_eq!(
            names,
            [
                ("Microsoft Base Cryptographic Provider v1.0", 1),
                ("Microsoft Enhanced Cryptographic Provider v1.0", 1),
                ("Microsoft Enhanced RSA and AES Cryptographic Provider", 24),
                ("Microsoft Strong Cryptographic Provider", 1),
            ]
        );
        assert_eq!(enum_provider(4, false, 0), Err(ERROR_NO_MORE_ITEMS));
        assert_eq!(enum_provider(0, true, 0), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(enum_provider(0, false, 1), Err(NTE_BAD_FLAGS));
        // A NULL name opens the type's default; a name, that provider.
        let mut c = Contexts::new();
        let (_, o) = acquire_action(None, false, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT).unwrap();
        let full = c.open_provider(o).unwrap();
        let mut base = name("microsoft base cryptographic provider v1.0");
        let (_, o) = acquire_action(Some(&mut base), false, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT).unwrap();
        let b = c.open_provider(o).unwrap();
        let aes = c.open(PROV_RSA_AES).unwrap();
        assert_eq!(
            c.prov_param(full, PP_NAME, 0, true),
            Ok(ProvValue::Name("Microsoft Strong Cryptographic Provider"))
        );
        assert_eq!(
            c.prov_param(b, PP_NAME, 0, true),
            Ok(ProvValue::Name("Microsoft Base Cryptographic Provider v1.0"))
        );
        assert_eq!(
            c.prov_param(aes, PP_NAME, 0, true),
            Ok(ProvValue::Name("Microsoft Enhanced RSA and AES Cryptographic Provider"))
        );
        assert_eq!(c.prov_param(aes, PP_PROVTYPE, 0, true), Ok(ProvValue::Dword(24)));
        assert_eq!(c.prov_param(b, PP_IMPTYPE, 0, true), Ok(ProvValue::Dword(CRYPT_IMPL_SOFTWARE)));
        assert_eq!(c.prov_param(b, PP_VERSION, 0, true), Ok(ProvValue::Dword(0x200)));
        assert_eq!(c.prov_param(b, PP_NAME, CRYPT_FIRST, true), Err(NTE_BAD_FLAGS));
        assert_eq!(c.prov_param(b, 6, 0, true), Err(NTE_BAD_TYPE));
        assert_eq!(c.prov_param(0, PP_NAME, 0, true), Err(NTE_BAD_UID));
        // The algorithms: a size query does not move the position.
        let alg = |c: &mut Contexts, h, f, advance| match c.prov_param(h, PP_ENUMALGS, f, advance) {
            Ok(ProvValue::Alg(a)) => Ok(a.alg),
            Ok(v) => panic!("{v:?}"),
            Err(e) => Err(e),
        };
        assert_eq!(alg(&mut c, aes, CRYPT_FIRST, false), Ok(keys::CALG_RC2));
        assert_eq!(alg(&mut c, aes, CRYPT_FIRST, true), Ok(keys::CALG_RC2));
        assert_eq!(alg(&mut c, aes, 0, true), Ok(keys::CALG_RC4));
        let mut n = 2;
        while alg(&mut c, aes, 0, true).is_ok() {
            n += 1;
        }
        assert_eq!((n, alg(&mut c, aes, 0, true)), (20, Err(ERROR_NO_MORE_ITEMS)));
        assert_eq!(c.prov_param(aes, PP_SIG_KEYSIZE_INC, 0, true), Ok(ProvValue::Dword(8)));
        let sha1 = keys::provider_algs(0, 3).unwrap();
        let (bytes, len) = ProvValue::Alg(sha1).bytes();
        assert_eq!(len, PROV_ENUMALGS_SIZE);
        assert_eq!(&bytes[..12], &[4, 0x80, 0, 0, 160, 0, 0, 0, 6, 0, 0, 0]);
        assert_eq!(&bytes[12..18], b"SHA-1\0");
        let (bytes, len) = ProvValue::AlgEx(sha1).bytes();
        assert_eq!((len, bytes[16], &bytes[24..30], bytes[44]), (88, 0x20, &b"SHA-1\0"[..], 30));
        assert_eq!(&bytes[48..78], b"Secure Hash Algorithm (SHA-1)\0");
        let rsa = |p: usize, at: usize| keys::provider_algs(p, at).map(|a| (a.bits, a.min, a.max));
        assert_eq!((rsa(0, 9), rsa(0, 10)), (Some((512, 384, 16384)), Some((512, 384, 1024))));
        assert_eq!((rsa(1, 11), rsa(3, 15)), (Some((1024, 384, 16384)), Some((1024, 384, 16384))));
        let (n, len) = ProvValue::Name("ab").bytes();
        assert_eq!(&n[..len], b"ab\0");
        let (d, len) = ProvValue::Dword(7).bytes();
        assert_eq!(&d[..len], &[7, 0, 0, 0]);
        // A context reopened in a slot starts its enumeration again.
        assert!(c.close(aes));
        let again = c.open(PROV_RSA_AES).unwrap();
        assert_eq!(again, aes);
        assert_eq!(alg(&mut c, again, 0, true), Ok(keys::CALG_RC2));
    }

    #[test]
    fn sign_arguments() {
        assert_eq!(sign_args(AT_SIGNATURE, 0), Ok(()));
        assert_eq!(sign_args(AT_KEYEXCHANGE, CRYPT_NOHASHOID), Ok(()));
        assert_eq!(sign_args(3, 0), Err(NTE_BAD_ALGID));
        assert_eq!(sign_args(3, 8), Err(NTE_BAD_FLAGS));
    }

    #[test]
    fn references() {
        let mut c = Contexts::new();
        let p = c.open(PROV_RSA_FULL).unwrap();
        assert!(c.add_ref(p) && !c.add_ref(p + 16) && !c.add_ref(0));
        assert_eq!(c.release(p), Some(false));
        assert!(c.live(p));
        assert_eq!(c.release(p), Some(true));
        assert_eq!((c.release(p), c.release(3)), (None, None));
        let old = c.open(PROV_RSA_FULL).unwrap();
        let stamp = c.stamp(old);
        assert!(stamp.is_some() && c.release(old) == Some(true) && c.stamp(old).is_none());
        assert_eq!(c.open(PROV_RSA_FULL), Ok(old));
        assert_ne!(c.stamp(old), stamp);
    }

    /// RFC 2202's cases 1, 2 and 6 (a key longer than the block), RFC
    /// 4231's case 2, through `HP_HMAC_INFO`.
    #[test]
    fn hmac() {
        let mut c = Contexts::new();
        let mut t = Hashes::new();
        let p = c.open(PROV_RSA_AES).unwrap();
        let cases: [(u32, std::vec::Vec<u8>, &[u8], &str); 5] = [
            (CALG_MD5, std::vec![0x0B; 16], b"Hi There", "9294727a3638bb1c13f48ef8158bfc9d"),
            (CALG_SHA1, std::vec![0x0B; 20], b"Hi There", "b617318655057264e28bc0b6fb378c8ef146be00"),
            (CALG_SHA1, b"Jefe".to_vec(), b"what do ya want for nothing?", "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79"),
            (
                CALG_SHA1,
                std::vec![0xAA; 80],
                b"Test Using Larger Than Block-Size Key - Hash Key First",
                "aa4ae5e15272d00e95705637ce8a3b55ed402112",
            ),
            (
                CALG_SHA_256,
                b"Jefe".to_vec(),
                b"what do ya want for nothing?",
                "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
            ),
        ];
        for (alg, key, data, want) in cases {
            let h = t.create(p, c.kind(p), CALG_HMAC, 77, true, 0).unwrap();
            assert_eq!(t.check_data(h, 0), Err(NTE_BAD_ALGID));
            assert_eq!(t.param(h, HP_HASHVAL, 0), Err(NTE_BAD_HASH_STATE));
            assert_eq!(t.hmac_key(h), Ok(77));
            assert_eq!(t.set_hmac(h, CALG_HMAC, &key, None, None), Err(NTE_BAD_ALGID));
            assert_eq!(t.set_hmac(h, alg, &key, Some(&[1; 129]), None), Err(NTE_BAD_LEN));
            t.set_hmac(h, alg, &key, None, None).unwrap();
            assert_eq!(t.hmac_key(h), Err(NTE_BAD_HASH_STATE));
            t.update(h, data).unwrap();
            // A copy taken midway gives the same value.
            let copy = t.duplicate(h).unwrap();
            assert_eq!(value(&mut t, h), unhex(want));
            assert_eq!(value(&mut t, copy), unhex(want));
            // The default strings given outright.
            let h = t.create(p, c.kind(p), CALG_HMAC, 77, true, 0).unwrap();
            t.set_hmac(h, alg, &key, Some(&[0x36; 64]), Some(&[0x5C; 64])).unwrap();
            t.update(h, data).unwrap();
            assert_eq!(value(&mut t, h), unhex(want));
        }
        let h = t.create(p, c.kind(p), CALG_MD5, 0, false, 0).unwrap();
        assert_eq!(t.hmac_key(h), Err(NTE_BAD_TYPE));
        assert_eq!(t.duplicate(0), Err(NTE_BAD_HASH));
    }

    #[test]
    fn a_set_hash_value() {
        let mut c = Contexts::new();
        let mut t = Hashes::new();
        let (_, h) = new_hash(&mut c, &mut t, PROV_RSA_FULL, CALG_SHA1);
        assert_eq!(t.size_of(h), Some(20));
        assert_eq!(t.set_param(h, HP_HASHVAL, 1, |_| {}), Err(NTE_BAD_FLAGS));
        assert_eq!(t.set_param(h, HP_HMAC_INFO, 0, |_| {}), Err(NTE_BAD_TYPE));
        assert_eq!(t.set_param(h, HP_ALGID, 0, |_| {}), Err(NTE_BAD_TYPE));
        assert_eq!(t.set_param(0, HP_HASHVAL, 0, |_| {}), Err(NTE_BAD_HASH));
        t.set_param(h, HP_HASHVAL, 0, |v| v.iter_mut().enumerate().for_each(|(i, b)| *b = i as u8)).unwrap();
        assert_eq!(value(&mut t, h), (0..20).collect::<std::vec::Vec<u8>>());
        assert_eq!(t.check_data(h, 0), Err(NTE_BAD_HASH_STATE));
        // Set again on a finished hash.
        t.set_param(h, HP_HASHVAL, 0, |v| v.fill(9)).unwrap();
        assert_eq!(value(&mut t, h), [9u8; 20]);
    }

    fn name(s: &str) -> impl FnMut(usize) -> u16 + '_ {
        move |i| s.encode_utf16().nth(i).unwrap_or(0)
    }

    fn acq(p: Option<&str>, container: bool, ptype: u32, flags: u32) -> Result<u32, u32> {
        match p {
            Some(s) => {
                let mut r = name(s);
                acquire_action(Some(&mut r), container, ptype, flags)
            }
            None => acquire_action(None, container, ptype, flags),
        }
        .map(|(a, o)| if a == Action::Verify { o.ptype } else { 100 + a as u32 })
    }

    #[test]
    fn verification_contexts() {
        assert_eq!(acq(None, false, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT), Ok(1));
        assert_eq!(acq(None, false, PROV_RSA_AES, CRYPT_VERIFYCONTEXT | CRYPT_SILENT), Ok(24));
        assert_eq!(acq(Some("microsoft strong cryptographic provider"), false, 1, CRYPT_VERIFYCONTEXT), Ok(1));
        assert_eq!(
            acq(Some("Microsoft Enhanced RSA and AES Cryptographic Provider"), false, 24, CRYPT_VERIFYCONTEXT),
            Ok(24)
        );
        assert_eq!(acq(None, true, 1, CRYPT_VERIFYCONTEXT), Err(NTE_BAD_KEYSET_PARAM));
    }

    #[test]
    fn errors() {
        assert_eq!(acq(None, false, 1, 0x100), Err(NTE_BAD_FLAGS));
        assert_eq!(acq(None, false, 1, 0x1000_0000), Err(NTE_BAD_FLAGS));
        assert_eq!(acq(None, false, 1, CRYPT_VERIFYCONTEXT | CRYPT_NEWKEYSET), Err(NTE_BAD_FLAGS));
        assert_eq!(acq(None, false, 1, CRYPT_NEWKEYSET | CRYPT_DELETEKEYSET), Err(NTE_BAD_FLAGS));
        assert_eq!(acq(None, false, 3, CRYPT_VERIFYCONTEXT), Err(NTE_PROV_TYPE_NOT_DEF));
        assert_eq!(
            acq(Some("Microsoft Base Cryptographic Provider v1.0"), false, 24, CRYPT_VERIFYCONTEXT),
            Err(NTE_PROV_TYPE_NO_MATCH)
        );
        assert_eq!(acq(Some("No Such Provider"), false, 1, CRYPT_VERIFYCONTEXT), Err(NTE_KEYSET_NOT_DEF));
        assert_eq!(acq(Some(""), false, 1, CRYPT_VERIFYCONTEXT), Err(NTE_KEYSET_NOT_DEF));
        // Key containers.
        assert_eq!(acq(None, true, 1, 0), Ok(100 + Action::Open as u32));
        assert_eq!(acq(None, false, 1, CRYPT_DELETEKEYSET), Ok(100 + Action::Delete as u32));
        assert_eq!(acq(None, true, 1, CRYPT_NEWKEYSET), Ok(100 + Action::Create as u32));
    }

    #[test]
    fn the_context_table() {
        let mut t = Contexts::new();
        let a = t.open(1).unwrap();
        let b = t.open(24).unwrap();
        assert_ne!(a, b);
        assert!(t.live(a) && t.live(b));
        assert!(!t.live(0) && !t.live(a + 1) && !t.live(HANDLE_BASE + 16 * SLOTS as u64));
        assert!(t.close(a));
        assert!(!t.close(a) && !t.live(a));
        for _ in 0..SLOTS - 1 {
            t.open(1).unwrap();
        }
        assert_eq!(t.open(1), Err(NTE_NO_MEMORY));
    }

    fn unhex(s: &str) -> std::vec::Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    /// A live context of `ptype` in `c`, a new hash of `alg` on it.
    fn new_hash(c: &mut Contexts, t: &mut Hashes, ptype: u32, alg: u32) -> (u64, u64) {
        let p = c.open(ptype).unwrap();
        let h = t.create(p, c.kind(p), alg, 0, false, 0).unwrap();
        (p, h)
    }

    fn value(t: &mut Hashes, h: u64) -> std::vec::Vec<u8> {
        let v = t.param(h, HP_HASHVAL, 0).unwrap();
        v.bytes[..v.len].to_vec()
    }

    /// RFC 1319 and RFC 1320's "abc"; RFC 1321 A.5's test suite; FIPS 180-2's examples (B.1, B.2, B.3 and
    /// their SHA-256 counterparts) and the empty message.
    const VECTORS: &[(u32, &str, usize, &str)] = &[
        (CALG_MD2, "abc", 1, "da853b0d3f88d99b30283a69e6ded6bb"),
        (CALG_MD4, "abc", 1, "a448017aaf21d8525fc10ae87aa6729d"),
        (CALG_SSL3_SHAMD5, "abc", 1, "900150983cd24fb0d6963f7d28e17f72a9993e364706816aba3e25717850c26c9cd0d89d"),
        (
            CALG_SHA_384,
            "abc",
            1,
            "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7",
        ),
        (
            CALG_SHA_512,
            "abc",
            1,
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        ),
        (CALG_MD5, "", 1, "d41d8cd98f00b204e9800998ecf8427e"),
        (CALG_MD5, "a", 1, "0cc175b9c0f1b6a831c399e269772661"),
        (CALG_MD5, "abc", 1, "900150983cd24fb0d6963f7d28e17f72"),
        (CALG_MD5, "message digest", 1, "f96b697d7cb7938d525a2f31aaf161d0"),
        (CALG_MD5, "abcdefghijklmnopqrstuvwxyz", 1, "c3fcd3d76192e4007dfb496cca67e13b"),
        (
            CALG_MD5,
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
            1,
            "d174ab98d277d9f5a5611c2c9f419d9f",
        ),
        (CALG_MD5, "1234567890", 8, "57edf4a22be3c955ac49da2e2107b67a"),
        (CALG_SHA1, "", 1, "da39a3ee5e6b4b0d3255bfef95601890afd80709"),
        (CALG_SHA1, "abc", 1, "a9993e364706816aba3e25717850c26c9cd0d89d"),
        (
            CALG_SHA1,
            "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            1,
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1",
        ),
        (CALG_SHA1, "a", 1_000_000, "34aa973cd4c4daa4f61eeb2bdbad27316534016f"),
        (CALG_SHA_256, "", 1, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
        (CALG_SHA_256, "abc", 1, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
        (
            CALG_SHA_256,
            "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            1,
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
        (CALG_SHA_256, "a", 1_000_000, "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"),
    ];

    #[test]
    fn known_answers_one_shot_and_in_pieces() {
        let mut c = Contexts::new();
        let mut t = Hashes::new();
        for &(alg, piece, times, want) in VECTORS {
            let want = unhex(want);
            let msg: std::vec::Vec<u8> = piece.bytes().cycle().take(piece.len() * times).collect();
            // One call.
            let (p, h) = new_hash(&mut c, &mut t, PROV_RSA_AES, alg);
            t.check_data(h, 0).unwrap();
            t.update(h, &msg).unwrap();
            assert_eq!(value(&mut t, h), want, "{alg:#x} {piece:?}x{times}");
            // In uneven pieces, CRYPT_USERDATA ignored.
            let h2 = t.create(p, c.kind(p), alg, 0, false, 0).unwrap();
            let (mut at, mut i) = (0, 0);
            while at < msg.len() {
                let n = [1, 7, 64, 1000, 0][i % 5].min(msg.len() - at);
                t.check_data(h2, CRYPT_USERDATA).unwrap();
                t.update(h2, &msg[at..at + n]).unwrap();
                (at, i) = (at + n, i + 1);
            }
            assert_eq!(value(&mut t, h2), want);
            t.destroy(h).unwrap();
            t.destroy(h2).unwrap();
            c.close(p);
        }
        // MD5 and SHA-1 on a PROV_RSA_FULL context too.
        let (_, h) = new_hash(&mut c, &mut t, PROV_RSA_FULL, CALG_MD5);
        t.update(h, b"abc").unwrap();
        assert_eq!(value(&mut t, h), unhex("900150983cd24fb0d6963f7d28e17f72"));
        let (_, h) = new_hash(&mut c, &mut t, PROV_RSA_FULL, CALG_SHA1);
        assert_eq!(value(&mut t, h), unhex("da39a3ee5e6b4b0d3255bfef95601890afd80709"));
    }

    #[test]
    fn creation_rules() {
        let get = |p, alg, key, flags| hash_alg(p, alg, key, key == 5, flags);
        for (alg, n) in [(CALG_MD2, 16), (CALG_MD4, 16), (CALG_MD5, 16), (CALG_SHA1, 20), (CALG_SSL3_SHAMD5, 36)] {
            assert_eq!(get(PROV_RSA_FULL, alg, 0, 0), Ok(n));
            assert_eq!(get(PROV_RSA_AES, alg, 0, 0), Ok(n));
        }
        for (alg, n) in [(CALG_SHA_256, 32), (CALG_SHA_384, 48), (CALG_SHA_512, 64)] {
            assert_eq!(get(PROV_RSA_AES, alg, 0, 0), Ok(n));
            assert_eq!(get(PROV_RSA_FULL, alg, 0, 0), Err(NTE_BAD_ALGID));
        }
        for alg in [0x6610, 0, 0xFFFF_FFFF] {
            assert_eq!(get(PROV_RSA_AES, alg, 0, 0), Err(NTE_BAD_ALGID), "{alg:#x}");
        }
        // Keyed hashes: a live session key, and nothing else.
        assert_eq!(get(PROV_RSA_AES, CALG_HMAC, 5, 0), Ok(0));
        assert_eq!(get(PROV_RSA_AES, CALG_HMAC, 0, 0), Err(NTE_BAD_KEY));
        assert_eq!(get(PROV_RSA_FULL, CALG_MAC, 0x1234, 0), Err(NTE_BAD_KEY));
        assert_eq!(get(PROV_RSA_FULL, CALG_MAC, 5, 0), Err(NTE_BAD_ALGID));
        assert_eq!(get(PROV_RSA_FULL, CALG_MD5, 0x1234, 0), Err(NTE_BAD_KEY));
        assert_eq!(get(PROV_RSA_FULL, CALG_MD5, 0, 1), Err(NTE_BAD_FLAGS));
        // Flags before the algorithm.
        assert_eq!(get(PROV_RSA_FULL, 0, 0, 1), Err(NTE_BAD_FLAGS));
        let mut t = Hashes::new();
        assert_eq!(t.create(HANDLE_BASE, None, CALG_MD5, 0, false, 0), Err(NTE_BAD_UID));
        for _ in 0..HASH_SLOTS {
            t.create(HANDLE_BASE, Some(1), CALG_MD5, 0, false, 0).unwrap();
        }
        assert_eq!(t.create(HANDLE_BASE, Some(1), CALG_MD5, 0, false, 0), Err(NTE_NO_MEMORY));
        t.destroy(HASH_BASE + 16 * 5).unwrap();
        assert_eq!(t.create(HANDLE_BASE, Some(1), CALG_MD5, 0, false, 0), Ok(HASH_BASE + 16 * 5));
    }

    #[test]
    fn params_and_states() {
        let mut c = Contexts::new();
        let mut t = Hashes::new();
        let (p, h) = new_hash(&mut c, &mut t, PROV_RSA_AES, CALG_SHA_256);
        let algid = t.param(h, HP_ALGID, 0).unwrap();
        assert_eq!((&algid.bytes[..4], algid.len), (&CALG_SHA_256.to_le_bytes()[..], 4));
        let size = t.param(h, HP_HASHSIZE, 0).unwrap();
        assert_eq!((&size.bytes[..4], size.len), (&32u32.to_le_bytes()[..], 4));
        assert_eq!(t.param(h, 3, 0), Err(NTE_BAD_TYPE));
        assert_eq!(t.param(h, 5, 0), Err(NTE_BAD_TYPE));
        assert_eq!(t.param(h, HP_HASHVAL, 1), Err(NTE_BAD_FLAGS));
        assert_eq!(t.check_data(h, 2), Err(NTE_BAD_FLAGS));
        // ALGID and HASHSIZE do not finish it; HASHVAL does, for good.
        t.check_data(h, 0).unwrap();
        t.update(h, b"ab").unwrap();
        let v = value(&mut t, h);
        assert_eq!(t.check_data(h, 0), Err(NTE_BAD_HASH_STATE));
        assert_eq!(t.update(h, b"c"), Err(NTE_BAD_HASH_STATE));
        assert_eq!(value(&mut t, h), v);
        // Bad handles.
        for bad in [0, h + 1, HASH_BASE + 16 * HASH_SLOTS as u64, p] {
            assert_eq!(t.check_data(bad, 0), Err(NTE_BAD_HASH));
            assert_eq!(t.param(bad, HP_ALGID, 0), Err(NTE_BAD_HASH));
            assert_eq!(t.destroy(bad), Err(NTE_BAD_HASH));
        }
        t.destroy(h).unwrap();
        assert_eq!(t.destroy(h), Err(NTE_BAD_HASH));
        assert_eq!(t.param(h, HP_ALGID, 0), Err(NTE_BAD_HASH));
        // The buffer rule.
        assert_eq!(fits(false, 0, 16), Ok(false));
        assert_eq!(fits(false, 100, 16), Ok(false));
        assert_eq!(fits(true, 15, 16), Err(ERROR_MORE_DATA));
        assert_eq!(fits(true, 16, 16), Ok(true));
        assert_eq!(fits(true, 64, 16), Ok(true));
    }

    #[test]
    fn released_contexts_orphan_their_hashes() {
        let mut c = Contexts::new();
        let mut t = Hashes::new();
        let (p, h) = new_hash(&mut c, &mut t, PROV_RSA_FULL, CALG_MD5);
        let (q, other) = new_hash(&mut c, &mut t, PROV_RSA_FULL, CALG_SHA1);
        assert!(c.close(p));
        t.orphan(p);
        assert_eq!(t.check_data(h, 0), Err(NTE_BAD_UID));
        assert_eq!(t.param(h, HP_HASHVAL, 0), Err(NTE_BAD_UID));
        // The slot reused does not revive it.
        assert_eq!(c.open(PROV_RSA_FULL), Ok(p));
        assert_eq!(t.check_data(h, 0), Err(NTE_BAD_UID));
        assert_eq!(t.destroy(h), Ok(()));
        // Another context's hash is untouched.
        assert_eq!(t.check_data(other, 0), Ok(()));
        assert_eq!(c.kind(q), Some(PROV_RSA_FULL));
        assert_eq!(c.kind(0), None);
    }

    /// Hashes a program never destroys do not use the table up: with every
    /// slot taken the one orphaned first makes room, a live one never.
    #[test]
    fn orphans_make_room() {
        let new = |t: &mut Hashes, ctx| t.create(ctx, Some(PROV_RSA_FULL), CALG_MD5, 0, false, 0);
        let (one, two, three) = (HANDLE_BASE, HANDLE_BASE + 16, HANDLE_BASE + 32);
        let mut t = Hashes::new();
        let first: std::vec::Vec<u64> = [two, one, three].map(|p| new(&mut t, p).unwrap()).to_vec();
        for _ in 3..HASH_SLOTS {
            new(&mut t, three).unwrap();
        }
        assert_eq!(new(&mut t, three), Err(NTE_NO_MEMORY));
        t.orphan(one);
        t.orphan(two);
        assert_eq!(t.check_data(first[1], 0), Err(NTE_BAD_UID));
        assert_eq!(new(&mut t, three), Ok(first[1]));
        assert_eq!(t.check_data(first[1], 0), Ok(()));
        assert_eq!(t.check_data(first[0], 0), Err(NTE_BAD_UID));
        assert_eq!(t.duplicate(first[1]), Ok(first[0]));
        assert_eq!(new(&mut t, three), Err(NTE_NO_MEMORY));
        // Far more than the table holds, a context at a time.
        t.orphan(three);
        for _ in 0..4 * HASH_SLOTS {
            new(&mut t, one).unwrap();
            t.orphan(one);
        }
    }
}
