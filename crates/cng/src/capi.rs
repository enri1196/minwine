//! The legacy CryptoAPI's random-number part, as advapi32 exports it
//! (M9 Task 46 step 2, D738 item 6): `CryptAcquireContext`'s argument
//! rules and the process's context table. The bytes come from
//! bcryptprimitives' `ProcessPrng`; nothing here generates any.
//!
//! Its hashing (D747): MD5 and SHA-1 on every context, SHA-256 on a
//! `PROV_RSA_AES` one, the argument rules of `CryptCreateHash`,
//! `CryptHashData`, `CryptGetHashParam` and `CryptDestroyHash`, and the
//! process's hash table ([`Hashes`]).

use crate::names::{self, Matched};
use digest::Digest;
use nt_types::abi::Plain;
use zeroize::Zeroize;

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

/// The key errors (D904): minwine's CryptoAPI holds no keys.
pub const NTE_NO_KEY: u32 = 0x8009_000D;
pub const ERROR_NO_MORE_ITEMS: u32 = 259;

/// `CryptGetProvParam`'s parameters minwine answers (D904).
pub const PP_ENUMALGS: u32 = 1;
pub const PP_IMPTYPE: u32 = 3;
pub const PP_NAME: u32 = 4;
pub const PP_VERSION: u32 = 5;
pub const PP_PROVTYPE: u32 = 16;
/// `CryptGetProvParam`'s enumeration flag.
pub const CRYPT_FIRST: u32 = 1;
/// `CRYPT_IMPL_SOFTWARE`.
pub const CRYPT_IMPL_SOFTWARE: u32 = 2;
/// `PP_VERSION`'s answer: version 2.0 (D904, inferred).
pub const PROVIDER_VERSION: u32 = 0x200;
/// `AT_KEYEXCHANGE`, `AT_SIGNATURE`.
pub const AT_KEYEXCHANGE: u32 = 1;
pub const AT_SIGNATURE: u32 = 2;
/// `CryptSignHash`'s flags (Learn).
pub const SIGN_FLAGS: u32 = 0x1 | 0x2 | 0x4;

/// `CryptHashData`'s one flag, which the Microsoft providers ignore.
pub const CRYPT_USERDATA: u32 = 1;

/// The Microsoft providers minwine answers for, with their types (Learn,
/// "Microsoft Cryptographic Service Providers").
const PROVIDERS: [(&str, u32); 4] = [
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
const fn default_provider(ptype: u32) -> usize {
    if ptype == PROV_RSA_AES { 3 } else { 2 }
}

/// A provider's name and type (`i` from [`ENUM_ORDER`] or an opened
/// context's [`Opened::provider`]).
pub fn provider(i: usize) -> Option<(&'static str, u32)> {
    PROVIDERS.get(i).copied()
}

/// What `CryptAcquireContext` opened: the provider type and the provider's
/// index in the providers' table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    pub ptype: u32,
    pub provider: usize,
}

/// `CryptAcquireContext`'s answer for its arguments: `Ok(type)` for a
/// verification context of that provider type, or the error. `provider`
/// reads the provider name's unit `i` (`None`: NULL), `container` says
/// whether a container name was given.
pub fn acquire(
    provider: Option<&mut dyn FnMut(usize) -> u16>,
    container: bool,
    ptype: u32,
    flags: u32,
) -> Result<u32, u32> {
    acquire_provider(provider, container, ptype, flags).map(|o| o.ptype)
}

/// [`acquire`] with the provider it names (D904): a NULL name is the
/// type's default provider.
pub fn acquire_provider(
    provider: Option<&mut dyn FnMut(usize) -> u16>,
    container: bool,
    ptype: u32,
    flags: u32,
) -> Result<Opened, u32> {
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
    if verify {
        return if container { Err(NTE_BAD_KEYSET_PARAM) } else { Ok(Opened { ptype, provider: index }) };
    }
    // minwine keeps no key containers (D738: `limit crypt-keysets`).
    if flags & CRYPT_NEWKEYSET != 0 { Err(ERROR_NOT_SUPPORTED) } else { Err(NTE_BAD_KEYSET) }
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
}

impl Default for Contexts {
    fn default() -> Self {
        Self::new()
    }
}

impl Contexts {
    pub const fn new() -> Contexts {
        Contexts { slots: [0; SLOTS], providers: [0; SLOTS], cursors: [0; SLOTS] }
    }

    /// A new context of type `ptype` (its type's default provider), or
    /// `NTE_NO_MEMORY` when all are taken.
    pub fn open(&mut self, ptype: u32) -> Result<u64, u32> {
        self.open_provider(Opened { ptype, provider: default_provider(ptype) })
    }

    /// A new context of what [`acquire_provider`] opened.
    pub fn open_provider(&mut self, o: Opened) -> Result<u64, u32> {
        let i = self.slots.iter().position(|&t| t == 0).ok_or(NTE_NO_MEMORY)?;
        self.slots[i] = o.ptype as u8;
        self.providers[i] = o.provider as u8;
        self.cursors[i] = 0;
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
        let allowed = if param == PP_ENUMALGS { CRYPT_FIRST } else { 0 };
        if flags & !allowed != 0 {
            return Err(NTE_BAD_FLAGS);
        }
        let dword = |v: u32| ProvValue::Dword(v);
        match param {
            PP_NAME => Ok(ProvValue::Name(PROVIDERS[usize::from(self.providers[i])].0)),
            PP_PROVTYPE => Ok(dword(ptype)),
            PP_IMPTYPE => Ok(dword(CRYPT_IMPL_SOFTWARE)),
            PP_VERSION => Ok(dword(PROVIDER_VERSION)),
            PP_ENUMALGS => {
                let at = if flags & CRYPT_FIRST != 0 { 0 } else { usize::from(self.cursors[i]) };
                let algs = hash_algs(ptype);
                let alg = *algs.get(at).ok_or(ERROR_NO_MORE_ITEMS)?;
                if advance {
                    self.cursors[i] = (at + 1) as u8;
                }
                Ok(ProvValue::Alg(alg))
            }
            _ => Err(NTE_BAD_TYPE),
        }
    }

    fn slot(h: u64) -> Option<usize> {
        let off = h.checked_sub(HANDLE_BASE)?;
        (off % 16 == 0 && off / 16 < SLOTS as u64).then_some((off / 16) as usize)
    }

    /// Is `h` a live context?
    pub fn live(&self, h: u64) -> bool {
        Self::slot(h).is_some_and(|i| self.slots[i] != 0)
    }

    /// The provider type of live context `h`.
    pub fn kind(&self, h: u64) -> Option<u32> {
        Self::slot(h).map(|i| u32::from(self.slots[i])).filter(|&t| t != 0)
    }

    /// Release `h`; false when it is not a live context.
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
/// of type `ptype` (D747 §2, §3): the digest length, or the error.
pub fn hash_alg(ptype: u32, alg: u32, key: u64, flags: u32) -> Result<usize, u32> {
    if flags != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    // minwine has no CryptoAPI keys: a keyed hash's key is never valid,
    // and an unkeyed one must have none.
    if matches!(alg, CALG_HMAC | CALG_MAC) || key != 0 {
        return Err(NTE_BAD_KEY);
    }
    match alg {
        CALG_MD5 => Ok(16),
        CALG_SHA1 => Ok(20),
        CALG_SHA_256 if ptype == PROV_RSA_AES => Ok(32),
        // MD2, SSL3_SHAMD5 and the AES provider's SHA-384/512 are Windows'
        // and minwine's limit (`limit crypt-hash-algs`); the rest are no
        // Microsoft provider's.
        _ => Err(NTE_BAD_ALGID),
    }
}

/// A running hash of one of the three algorithms.
#[derive(Clone)]
enum Running {
    Md5(md5::Md5),
    Sha1(sha1::Sha1),
    Sha256(sha2::Sha256),
}

impl Running {
    fn new(alg: u32) -> Running {
        match alg {
            CALG_MD5 => Running::Md5(md5::Md5::new()),
            CALG_SHA1 => Running::Sha1(sha1::Sha1::new()),
            _ => Running::Sha256(sha2::Sha256::new()),
        }
    }

    fn update(&mut self, data: &[u8]) {
        match self {
            Running::Md5(d) => d.update(data),
            Running::Sha1(d) => d.update(data),
            Running::Sha256(d) => d.update(data),
        }
    }

    fn finish(self, out: &mut [u8; 32]) {
        fn put(out: &mut [u8; 32], r: &[u8]) {
            out[..r.len()].copy_from_slice(r);
        }
        match self {
            Running::Md5(d) => put(out, &d.finalize()),
            Running::Sha1(d) => put(out, &d.finalize()),
            Running::Sha256(d) => put(out, &d.finalize()),
        }
    }
}

#[derive(Clone)]
enum Value {
    Running(Running),
    /// Finished by `HP_HASHVAL` (D747 §5): the digest, then zeros.
    Done([u8; 32]),
}

#[derive(Clone)]
struct Hash {
    /// The context it was made on; 0 once that context is released (§7).
    ctx: u64,
    alg: u32,
    len: u8,
    value: Value,
}

/// How many hash objects a process may hold at once (D747 §3, inferred).
pub const HASH_SLOTS: usize = 1024;
/// The first hash handle; each slot's is 16 more than the last.
pub const HASH_BASE: u64 = 0x4348_0000;

/// A `CryptGetHashParam` value: `len` bytes of `bytes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    pub bytes: [u8; 32],
    pub len: usize,
}

/// One slot of [`Hashes`]. `Free` is tag 0 with nothing else set, so a
/// table of free slots is zero bytes (the DLL's `.bss`, not `.data`).
#[repr(u8)]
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
        Hashes { slots: [const { Slot::Free }; HASH_SLOTS] }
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
    /// on context `ctx` (of type `ptype`, `None` when not live).
    pub fn create(&mut self, ctx: u64, ptype: Option<u32>, alg: u32, key: u64, flags: u32) -> Result<u64, u32> {
        let ptype = ptype.ok_or(NTE_BAD_UID)?;
        let len = hash_alg(ptype, alg, key, flags)?;
        let i = self.slots.iter().position(Slot::is_free).ok_or(NTE_NO_MEMORY)?;
        self.slots[i] = Slot::Live(Hash { ctx, alg, len: len as u8, value: Value::Running(Running::new(alg)) });
        Ok(HASH_BASE + 16 * i as u64)
    }

    /// `CryptHashData`'s checks (D747 §4): can data be added to `h`?
    pub fn check_data(&mut self, h: u64, flags: u32) -> Result<(), u32> {
        let hash = self.get(h)?;
        if flags & !CRYPT_USERDATA != 0 {
            return Err(NTE_BAD_FLAGS);
        }
        match hash.value {
            Value::Running(_) => Ok(()),
            Value::Done(_) => Err(NTE_BAD_HASH_STATE),
        }
    }

    /// Add `data` to `h` (after [`Hashes::check_data`]; checked again, as
    /// another thread may have finished or destroyed it).
    pub fn update(&mut self, h: u64, data: &[u8]) -> Result<(), u32> {
        match &mut self.get(h)?.value {
            Value::Running(r) => {
                r.update(data);
                Ok(())
            }
            Value::Done(_) => Err(NTE_BAD_HASH_STATE),
        }
    }

    /// `CryptGetHashParam`'s value of `param` for `h` (D747 §5), after the
    /// `pdwDataLen` check; `HP_HASHVAL` finishes the hash.
    pub fn param(&mut self, h: u64, param: u32, flags: u32) -> Result<Param, u32> {
        let hash = self.get(h)?;
        if flags != 0 {
            return Err(NTE_BAD_FLAGS);
        }
        let mut bytes = [0u8; 32];
        let len = match param {
            HP_ALGID | HP_HASHSIZE => {
                // A DWORD.
                let v = if param == HP_ALGID { hash.alg } else { u32::from(hash.len) };
                bytes.iter_mut().zip(v.to_le_bytes()).for_each(|(b, v)| *b = v);
                4
            }
            HP_HASHVAL => {
                if let Value::Running(r) = &hash.value {
                    let mut out = [0u8; 32];
                    r.clone().finish(&mut out);
                    hash.value = Value::Done(out);
                }
                if let Value::Done(v) = &hash.value {
                    bytes = *v;
                }
                usize::from(hash.len)
            }
            _ => return Err(NTE_BAD_TYPE),
        };
        Ok(Param { bytes, len })
    }

    /// `CryptDestroyHash` (D747 §6): an orphaned hash is freed too.
    pub fn destroy(&mut self, h: u64) -> Result<(), u32> {
        let i = Self::slot(h).filter(|&i| !self.slots[i].is_free()).ok_or(NTE_BAD_HASH)?;
        if let Slot::Live(Hash { value: Value::Done(v), .. }) = &mut self.slots[i] {
            v.zeroize();
        }
        self.slots[i] = Slot::Free;
        Ok(())
    }

    /// `CryptReleaseContext` of `ctx`: its hashes are orphaned (D747 §7).
    pub fn orphan(&mut self, ctx: u64) {
        for hash in self.slots.iter_mut().filter_map(Slot::as_mut) {
            if hash.ctx == ctx {
                hash.ctx = 0;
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

/// An algorithm `PP_ENUMALGS` lists: its id, bit length and short name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlgInfo {
    pub alg: u32,
    pub bits: u32,
    pub name: &'static str,
}

const MD5_INFO: AlgInfo = AlgInfo { alg: CALG_MD5, bits: 128, name: "MD5" };
const SHA1_INFO: AlgInfo = AlgInfo { alg: CALG_SHA1, bits: 160, name: "SHA-1" };
const SHA256_INFO: AlgInfo = AlgInfo { alg: CALG_SHA_256, bits: 256, name: "SHA-256" };

/// The algorithms a context of `ptype` has (D904): the hashes D747 gives
/// it, and nothing else, since minwine has no keys (`limit
/// crypt-prov-params`: Windows' providers also list their ciphers,
/// signatures and key exchanges).
pub fn hash_algs(ptype: u32) -> &'static [AlgInfo] {
    if ptype == PROV_RSA_AES { &[MD5_INFO, SHA1_INFO, SHA256_INFO] } else { &[MD5_INFO, SHA1_INFO] }
}

/// A `CryptGetProvParam` value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProvValue {
    Dword(u32),
    /// An ANSI string, written with its NUL.
    Name(&'static str),
    /// A `PROV_ENUMALGS`.
    Alg(AlgInfo),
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

/// `sizeof(PROV_ENUMALGS)`.
pub const PROV_ENUMALGS_SIZE: usize = ProvEnumAlgs::SIZE;

impl ProvValue {
    /// The bytes written to `pbData` (at most 64) and their count.
    pub fn bytes(&self) -> ([u8; 64], usize) {
        let mut out = [0u8; 64];
        let src: &[u8] = match self {
            ProvValue::Dword(v) => &v.to_le_bytes(),
            // The longest name is 53 bytes; the NUL is the zero after it.
            ProvValue::Name(n) => n.as_bytes(),
            ProvValue::Alg(a) => {
                let mut name = [0u8; 20];
                name[..a.name.len()].copy_from_slice(a.name.as_bytes());
                let v = ProvEnumAlgs { ai_algid: a.alg, bit_len: a.bits, name_len: a.name.len() as u32 + 1, name };
                v.write_to(&mut out);
                return (out, ProvEnumAlgs::SIZE);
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

/// `CryptGetUserKey(hProv, dwKeySpec, phUserKey)` (D904): a verification
/// context has no key pair, so a live context is `NTE_NO_KEY` (Learn: "The
/// key requested by the dwKeySpec parameter is nonexistent").
pub fn user_key(contexts: &Contexts, prov: u64) -> u32 {
    if contexts.live(prov) { NTE_NO_KEY } else { NTE_BAD_UID }
}

/// `CryptDestroyKey`, `CryptExportKey` and `CryptDecrypt`'s answer for any
/// key handle (D904): minwine's CryptoAPI makes no keys (D747 §2), so no
/// handle names one: `NTE_BAD_KEY` (Learn; the choice over
/// `ERROR_INVALID_HANDLE` for a never-valid handle is inferred).
pub const fn no_key() -> u32 {
    NTE_BAD_KEY
}

impl Hashes {
    /// `CryptSignHash(hHash, dwKeySpec, szDescription, dwFlags, ...)`'s
    /// answer (D904): the hash's checks (`NTE_BAD_HASH`, `NTE_BAD_UID`),
    /// then the flags (`NTE_BAD_FLAGS`), the key spec (`NTE_BAD_ALGID`,
    /// Learn), then `NTE_NO_KEY`: a verification context has no key pair.
    pub fn sign(&mut self, h: u64, key_spec: u32, flags: u32) -> u32 {
        if let Err(e) = self.get(h) {
            return e;
        }
        if flags & !SIGN_FLAGS != 0 {
            return NTE_BAD_FLAGS;
        }
        if !matches!(key_spec, AT_KEYEXCHANGE | AT_SIGNATURE) {
            return NTE_BAD_ALGID;
        }
        NTE_NO_KEY
    }

    /// `CryptSetHashParam(hHash, dwParam, pbData, dwFlags)` (D904), with
    /// `value` reading `HP_HASHVAL`'s bytes (`len` of them, the hash's
    /// size): the value replaces the hash's and finishes it, so more data
    /// is `NTE_BAD_HASH_STATE` (Learn's `CryptHashData`). `HP_HMAC_INFO` on
    /// these unkeyed hashes and every other parameter is `NTE_BAD_TYPE`
    /// (inferred).
    pub fn set_param(&mut self, h: u64, param: u32, flags: u32, value: impl FnOnce(&mut [u8])) -> Result<(), u32> {
        let hash = self.get(h)?;
        if flags != 0 {
            return Err(NTE_BAD_FLAGS);
        }
        match param {
            HP_HASHVAL => {
                let mut v = [0u8; 32];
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
        let o = acquire_provider(None, false, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT).unwrap();
        let full = c.open_provider(o).unwrap();
        let mut base = name("microsoft base cryptographic provider v1.0");
        let o = acquire_provider(Some(&mut base), false, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT).unwrap();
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
        let first = c.prov_param(aes, PP_ENUMALGS, CRYPT_FIRST, false).unwrap();
        assert_eq!(first, ProvValue::Alg(MD5_INFO));
        assert_eq!(c.prov_param(aes, PP_ENUMALGS, CRYPT_FIRST, true), Ok(ProvValue::Alg(MD5_INFO)));
        assert_eq!(c.prov_param(aes, PP_ENUMALGS, 0, true), Ok(ProvValue::Alg(SHA1_INFO)));
        assert_eq!(c.prov_param(aes, PP_ENUMALGS, 0, true), Ok(ProvValue::Alg(SHA256_INFO)));
        assert_eq!(c.prov_param(aes, PP_ENUMALGS, 0, true), Err(ERROR_NO_MORE_ITEMS));
        assert_eq!(c.prov_param(full, PP_ENUMALGS, 0, true), Ok(ProvValue::Alg(MD5_INFO)));
        assert_eq!(c.prov_param(full, PP_ENUMALGS, 0, true), Ok(ProvValue::Alg(SHA1_INFO)));
        assert_eq!(c.prov_param(full, PP_ENUMALGS, 0, true), Err(ERROR_NO_MORE_ITEMS));
        let (bytes, len) = ProvValue::Alg(SHA1_INFO).bytes();
        assert_eq!(len, PROV_ENUMALGS_SIZE);
        assert_eq!(&bytes[..12], &[4, 0x80, 0, 0, 160, 0, 0, 0, 6, 0, 0, 0]);
        assert_eq!(&bytes[12..18], b"SHA-1\0");
        let (n, len) = ProvValue::Name("ab").bytes();
        assert_eq!(&n[..len], b"ab\0");
        let (d, len) = ProvValue::Dword(7).bytes();
        assert_eq!(&d[..len], &[7, 0, 0, 0]);
        // A context reopened in a slot starts its enumeration again.
        assert!(c.close(aes));
        let again = c.open(PROV_RSA_AES).unwrap();
        assert_eq!(again, aes);
        assert_eq!(c.prov_param(again, PP_ENUMALGS, 0, true), Ok(ProvValue::Alg(MD5_INFO)));
    }

    #[test]
    fn no_keys() {
        let mut c = Contexts::new();
        let mut t = Hashes::new();
        let (p, h) = new_hash(&mut c, &mut t, PROV_RSA_FULL, CALG_SHA1);
        assert_eq!(user_key(&c, p), NTE_NO_KEY);
        assert_eq!(user_key(&c, p + 16), NTE_BAD_UID);
        assert_eq!(no_key(), NTE_BAD_KEY);
        assert_eq!(t.sign(h, AT_SIGNATURE, 0), NTE_NO_KEY);
        assert_eq!(t.sign(h, AT_KEYEXCHANGE, 1), NTE_NO_KEY);
        assert_eq!(t.sign(h, 3, 0), NTE_BAD_ALGID);
        assert_eq!(t.sign(h, AT_SIGNATURE, 8), NTE_BAD_FLAGS);
        assert_eq!(t.sign(0, AT_SIGNATURE, 0), NTE_BAD_HASH);
        c.close(p);
        t.orphan(p);
        assert_eq!(t.sign(h, AT_SIGNATURE, 0), NTE_BAD_UID);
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
                acquire(Some(&mut r), container, ptype, flags)
            }
            None => acquire(None, container, ptype, flags),
        }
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
        assert_eq!(acq(None, true, 1, 0), Err(NTE_BAD_KEYSET));
        assert_eq!(acq(None, false, 1, CRYPT_DELETEKEYSET), Err(NTE_BAD_KEYSET));
        assert_eq!(acq(None, true, 1, CRYPT_NEWKEYSET), Err(ERROR_NOT_SUPPORTED));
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
        let h = t.create(p, c.kind(p), alg, 0, 0).unwrap();
        (p, h)
    }

    fn value(t: &mut Hashes, h: u64) -> std::vec::Vec<u8> {
        let v = t.param(h, HP_HASHVAL, 0).unwrap();
        v.bytes[..v.len].to_vec()
    }

    /// RFC 1321 A.5's test suite; FIPS 180-2's examples (B.1, B.2, B.3 and
    /// their SHA-256 counterparts) and the empty message.
    const VECTORS: &[(u32, &str, usize, &str)] = &[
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
            let h2 = t.create(p, c.kind(p), alg, 0, 0).unwrap();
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
        for alg in [CALG_MD5, CALG_SHA1] {
            assert!(hash_alg(PROV_RSA_FULL, alg, 0, 0).is_ok());
            assert!(hash_alg(PROV_RSA_AES, alg, 0, 0).is_ok());
        }
        assert_eq!(hash_alg(PROV_RSA_AES, CALG_SHA_256, 0, 0), Ok(32));
        assert_eq!(hash_alg(PROV_RSA_FULL, CALG_SHA_256, 0, 0), Err(NTE_BAD_ALGID));
        for alg in [CALG_MD2, CALG_MD4, CALG_SHA_384, CALG_SHA_512, CALG_SSL3_SHAMD5, 0x6610, 0, 0xFFFF_FFFF] {
            assert_eq!(hash_alg(PROV_RSA_AES, alg, 0, 0), Err(NTE_BAD_ALGID), "{alg:#x}");
        }
        assert_eq!(hash_alg(PROV_RSA_AES, CALG_HMAC, 0, 0), Err(NTE_BAD_KEY));
        assert_eq!(hash_alg(PROV_RSA_FULL, CALG_MAC, 0x1234, 0), Err(NTE_BAD_KEY));
        assert_eq!(hash_alg(PROV_RSA_FULL, CALG_MD5, 0x1234, 0), Err(NTE_BAD_KEY));
        assert_eq!(hash_alg(PROV_RSA_FULL, CALG_MD5, 0, 1), Err(NTE_BAD_FLAGS));
        // Flags before the algorithm.
        assert_eq!(hash_alg(PROV_RSA_FULL, 0, 0, 1), Err(NTE_BAD_FLAGS));
        let mut t = Hashes::new();
        assert_eq!(t.create(HANDLE_BASE, None, CALG_MD5, 0, 0), Err(NTE_BAD_UID));
        for _ in 0..HASH_SLOTS {
            t.create(HANDLE_BASE, Some(1), CALG_MD5, 0, 0).unwrap();
        }
        assert_eq!(t.create(HANDLE_BASE, Some(1), CALG_MD5, 0, 0), Err(NTE_NO_MEMORY));
        t.destroy(HASH_BASE + 16 * 5).unwrap();
        assert_eq!(t.create(HANDLE_BASE, Some(1), CALG_MD5, 0, 0), Ok(HASH_BASE + 16 * 5));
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
}
