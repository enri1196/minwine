//! The router for third-party providers (M9 Task 39 slice 3, D636, D641):
//! what bcrypt.dll needs to drive a registered provider's image through its
//! `Get*Interface` tables, as pure logic.
//!
//! - [`layout`], [`slot`]: the seven tables of `bcrypt_provider.h` (D633),
//!   their entries in order, and which entries a table's version defines
//!   (D641 item 1: every table at major 1 or more; the hash table's
//!   multi-hash entries from major 2);
//! - [`open`]: the open's sequence over a [`Provider`] (D641 item 2): the
//!   `Get*Interface` call, the table and version checks, the table's
//!   `OpenAlgorithmProvider`;
//! - [`Routed`]: a wrapper's contents ([`wrapper`]'s layout, D641 item 3),
//!   which entry an export calls ([`Routed::entry`]) and how an argument
//!   naming another object is unwrapped ([`Routed::peer`], D641 item 4);
//! - [`Modules`]: the process's provider modules and their live wrappers
//!   (D641 item 6);
//! - [`pbkdf2`]: RFC 8018's PBKDF2 over a provider's HMAC (D641 item 3's
//!   composition).
//!
//! bcrypt.dll (`guest-dlls/bcrypt/src/router.rs`) reads and writes guest
//! memory and calls the provider's entries; the host tests drive these
//! functions with a stand-in table (`router_tests.rs`).

use crate::class;
use crate::status::*;

/// The loader's major version of every table: `bcrypt.h`'s version 1.0,
/// which `BCRYPT_IS_INTERFACE_VERSION_COMPATIBLE` compares as "the
/// loader's major not above the provider's" (D641 item 1).
pub const LOADER_MAJOR: u16 = 1;

/// `BCRYPT_HASH_INTERFACE_MAJORVERSION_2`: the hash table's
/// `CreateMultiHash` and `ProcessMultiOperations` exist from this major on.
pub const HASH_MULTI_MAJOR: u16 = 2;

/// A table entry, named as `bcrypt_provider.h`'s fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Open,
    GetProperty,
    SetProperty,
    Close,
    CreateHash,
    HashData,
    FinishHash,
    DuplicateHash,
    DestroyHash,
    CreateMultiHash,
    ProcessMultiOperations,
    GenerateKey,
    Encrypt,
    Decrypt,
    ImportKey,
    ExportKey,
    DuplicateKey,
    DestroyKey,
    GenerateKeyPair,
    FinalizeKeyPair,
    ImportKeyPair,
    SignHash,
    VerifySignature,
    SecretAgreement,
    DeriveKey,
    DestroySecret,
    GenRandom,
    KeyDerivation,
}

/// What a wrapper wraps (D641 item 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Algorithm = 1,
    Hash = 2,
    Key = 3,
    Secret = 4,
}

impl Kind {
    pub fn of_word(w: u32) -> Option<Kind> {
        Some(match w {
            1 => Kind::Algorithm,
            2 => Kind::Hash,
            3 => Kind::Key,
            4 => Kind::Secret,
            _ => return None,
        })
    }
}

impl Op {
    /// The kind of object the export's handle argument must be; `None`
    /// for the property functions, which take any kind.
    pub fn object(self) -> Option<Kind> {
        use Op::*;
        Some(match self {
            GetProperty | SetProperty => return None,
            Open => return None,
            Close | CreateHash | CreateMultiHash | GenerateKey | ImportKey | GenerateKeyPair | ImportKeyPair
            | GenRandom => Kind::Algorithm,
            HashData | FinishHash | DuplicateHash | DestroyHash | ProcessMultiOperations => Kind::Hash,
            Encrypt | Decrypt | ExportKey | DuplicateKey | DestroyKey | FinalizeKeyPair | SignHash
            | VerifySignature | SecretAgreement | KeyDerivation => Kind::Key,
            DeriveKey | DestroySecret => Kind::Secret,
        })
    }

    /// The kind of object the entry makes, if any.
    pub fn makes(self) -> Option<Kind> {
        use Op::*;
        Some(match self {
            Open => Kind::Algorithm,
            CreateHash | CreateMultiHash | DuplicateHash => Kind::Hash,
            GenerateKey | ImportKey | DuplicateKey | GenerateKeyPair | ImportKeyPair => Kind::Key,
            SecretAgreement => Kind::Secret,
            _ => return None,
        })
    }
}

use Op::*;

const CIPHER: [Op; 11] = [
    Open,
    GetProperty,
    SetProperty,
    Close,
    GenerateKey,
    Encrypt,
    Decrypt,
    ImportKey,
    ExportKey,
    DuplicateKey,
    DestroyKey,
];
const HASH: [Op; 11] = [
    Open,
    GetProperty,
    SetProperty,
    Close,
    CreateHash,
    HashData,
    FinishHash,
    DuplicateHash,
    DestroyHash,
    CreateMultiHash,
    ProcessMultiOperations,
];
const ASYMMETRIC: [Op; 13] = [
    Open,
    GetProperty,
    SetProperty,
    Close,
    GenerateKeyPair,
    FinalizeKeyPair,
    Encrypt,
    Decrypt,
    ImportKeyPair,
    ExportKey,
    DestroyKey,
    SignHash,
    VerifySignature,
];
const AGREEMENT: [Op; 12] = [
    Open,
    GetProperty,
    SetProperty,
    Close,
    SecretAgreement,
    DeriveKey,
    DestroySecret,
    GenerateKeyPair,
    FinalizeKeyPair,
    ImportKeyPair,
    ExportKey,
    DestroyKey,
];
const SIGNATURE: [Op; 11] = [
    Open,
    GetProperty,
    SetProperty,
    Close,
    GenerateKeyPair,
    FinalizeKeyPair,
    SignHash,
    VerifySignature,
    ImportKeyPair,
    ExportKey,
    DestroyKey,
];
const RNG: [Op; 5] = [Open, GetProperty, SetProperty, Close, GenRandom];
const KEY_DERIVATION: [Op; 10] =
    [Open, GetProperty, SetProperty, Close, GenerateKey, DestroyKey, KeyDerivation, ExportKey, ImportKey, DuplicateKey];

/// The entries of interface `iface`'s table in `bcrypt_provider.h`'s
/// order (D633); empty for an interface without a table (KEM, 8).
pub fn layout(iface: u32) -> &'static [Op] {
    match iface {
        class::CIPHER => &CIPHER,
        class::HASH => &HASH,
        class::ASYMMETRIC_ENCRYPTION => &ASYMMETRIC,
        class::SECRET_AGREEMENT => &AGREEMENT,
        class::SIGNATURE => &SIGNATURE,
        class::RNG => &RNG,
        class::KEY_DERIVATION => &KEY_DERIVATION,
        _ => &[],
    }
}

/// How many entries a table of `iface` at major version `major` has: the
/// hash table's last two only from [`HASH_MULTI_MAJOR`] (D641 item 1).
pub fn entries(iface: u32, major: u16) -> usize {
    let n = layout(iface).len();
    if iface == class::HASH && major < HASH_MULTI_MAJOR { n - 2 } else { n }
}

/// The index of `op` in a table of `iface` at `major`, if that version
/// defines it.
pub fn slot(iface: u32, major: u16, op: Op) -> Option<usize> {
    layout(iface)[..entries(iface, major)].iter().position(|&o| o == op)
}

/// The byte offset of entry `slot`: `BCRYPT_INTERFACE_VERSION` (four bytes,
/// then four of padding on x64), then one pointer per entry.
pub fn entry_offset(slot: usize) -> u64 {
    8 + 8 * slot as u64
}

/// A table's version word (the first four bytes, little-endian): major,
/// minor.
pub fn version(word: u32) -> (u16, u16) {
    (word as u16, (word >> 16) as u16)
}

/// Is a provider table of major `major` compatible with the loader (D641
/// item 1)?
pub fn compatible(major: u16) -> bool {
    LOADER_MAJOR <= major
}

/// The layout of a wrapper (D641 item 3): a process-heap block, every
/// field aligned so it is read whole.
pub mod wrapper {
    /// `cng::tag::ROUTED`, written last and cleared first.
    pub const TAG: u64 = 0;
    /// [`super::Kind`].
    pub const KIND: u64 = 4;
    /// The interface (1 to 7).
    pub const IFACE: u64 = 8;
    /// The table's version word.
    pub const VERSION: u64 = 12;
    pub const TABLE: u64 = 16;
    /// The provider's handle.
    pub const HANDLE: u64 = 24;
    /// The module, for [`super::Modules`].
    pub const MODULE: u64 = 32;
    /// A hash's provider algorithm handle (0 for other kinds).
    pub const PARENT: u64 = 40;
    pub const SIZE: u64 = 48;
}

/// A wrapper's contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Routed {
    pub kind: Kind,
    pub iface: u32,
    pub version: u32,
    pub table: u64,
    pub handle: u64,
    pub module: u64,
    pub parent: u64,
}

/// An argument naming another object (D641 item 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peer {
    Null,
    Routed(Routed),
    /// Anything that is not a wrapper: a primitive provider's handle.
    Other,
}

impl Routed {
    pub fn major(&self) -> u16 {
        version(self.version).0
    }

    /// The address of the entry an export calls for `op` on this object,
    /// `read` giving the table's words: an object of the wrong kind is
    /// `STATUS_INVALID_HANDLE`; an entry the table's version does not
    /// define, or a NULL one, `STATUS_NOT_SUPPORTED` (D641 item 3).
    pub fn entry(&self, op: Op, read: impl FnOnce(u64) -> u64) -> Result<u64, u32> {
        if op.object().is_some_and(|k| k != self.kind) {
            return Err(INVALID_HANDLE);
        }
        let s = slot(self.iface, self.major(), op).ok_or(NOT_SUPPORTED)?;
        match read(self.table + entry_offset(s)) {
            0 => Err(NOT_SUPPORTED),
            f => Ok(f),
        }
    }

    /// The provider handle an argument naming another object passes: NULL
    /// as NULL, a wrapper of the same table its handle, anything else
    /// `STATUS_INVALID_HANDLE` (D641 item 4).
    pub fn peer(&self, other: Peer) -> Result<u64, u32> {
        match other {
            Peer::Null => Ok(0),
            Peer::Routed(o) if o.table == self.table && o.module == self.module => Ok(o.handle),
            _ => Err(INVALID_HANDLE),
        }
    }

    /// A new object `op` made from this one, with the provider's handle
    /// `handle`.
    pub fn child(&self, op: Op, handle: u64) -> Routed {
        let kind = op.makes().unwrap_or(self.kind);
        let parent = match (kind, self.kind) {
            (Kind::Hash, Kind::Algorithm) => self.handle,
            (Kind::Hash, Kind::Hash) => self.parent,
            _ => 0,
        };
        Routed { kind, handle, parent, ..*self }
    }
}

/// The calls an open makes into a provider image.
pub trait Provider {
    /// The 64-bit word at `addr` (the table).
    fn read(&mut self, addr: u64) -> u64;
    /// `Get*Interface` at `f` for `iface` as `(provider, alg, &table, 0)`
    /// (RNG without `alg`): its status and the table.
    fn get_interface(&mut self, f: u64, iface: u32, provider: &[u16], alg: &[u16]) -> (u32, u64);
    /// The table's `OpenAlgorithmProvider` at `f` as `(&handle, alg,
    /// flags)`: its status and the handle.
    fn open(&mut self, f: u64, alg: &[u16], flags: u32) -> (u32, u64);
}

/// The open's sequence through export `f` (D641 item 2): the export's
/// non-success unchanged; a NULL table, an incompatible version or a NULL
/// `OpenAlgorithmProvider` `STATUS_NOT_SUPPORTED`; the provider's open's
/// status unchanged. On success the algorithm's wrapper contents, its
/// module 0 (the caller sets it).
pub fn open(
    p: &mut impl Provider,
    f: u64,
    iface: u32,
    provider: &[u16],
    alg: &[u16],
    flags: u32,
) -> Result<Routed, u32> {
    if layout(iface).is_empty() {
        return Err(NOT_SUPPORTED);
    }
    let (status, table) = p.get_interface(f, iface, provider, alg);
    if status != SUCCESS {
        return Err(status);
    }
    if table == 0 {
        return Err(NOT_SUPPORTED);
    }
    let v = p.read(table) as u32;
    if !compatible(version(v).0) {
        return Err(NOT_SUPPORTED);
    }
    let r = Routed { kind: Kind::Algorithm, iface, version: v, table, handle: 0, module: 0, parent: 0 };
    let o = r.entry(Op::Open, |a| p.read(a))?;
    match p.open(o, alg, flags) {
        (SUCCESS, h) => Ok(Routed { handle: h, ..r }),
        (e, _) => Err(e),
    }
}

/// The process's provider modules (D641 item 6): each holds one loader
/// reference while any of its wrappers lives.
#[derive(Clone, Copy, Debug)]
pub struct Modules<const N: usize> {
    module: [u64; N],
    live: [u32; N],
}

/// What [`Modules::retain`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retained {
    /// The module is new: the open's loader reference is the table's now.
    New,
    /// It was there already: the open's extra loader reference is dropped.
    Existing,
}

impl<const N: usize> Default for Modules<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Modules<N> {
    pub const fn new() -> Self {
        Modules { module: [0; N], live: [0; N] }
    }

    /// One more wrapper of `module`; `STATUS_NO_MEMORY` when the table is
    /// full.
    pub fn retain(&mut self, module: u64) -> Result<Retained, u32> {
        if let Some(i) = self.module.iter().position(|&m| m == module && m != 0) {
            self.live[i] += 1;
            return Ok(Retained::Existing);
        }
        let i = self.module.iter().position(|&m| m == 0).ok_or(NO_MEMORY)?;
        self.module[i] = module;
        self.live[i] = 1;
        Ok(Retained::New)
    }

    /// One wrapper of `module` fewer: `true` when it was the last, and the
    /// module is to be unloaded.
    pub fn release(&mut self, module: u64) -> bool {
        let Some(i) = self.module.iter().position(|&m| m == module && m != 0) else { return false };
        self.live[i] -= 1;
        if self.live[i] == 0 {
            self.module[i] = 0;
            return true;
        }
        false
    }

    /// The live wrappers of `module`.
    pub fn live(&self, module: u64) -> u32 {
        self.module.iter().position(|&m| m == module && m != 0).map_or(0, |i| self.live[i])
    }
}

/// RFC 8018's PBKDF2 (§5.2) with a provider's HMAC as the PRF (D641 item
/// 3): `prf(parts, out)` is the HMAC keyed with the password of the
/// concatenation of `parts`, `hlen` bytes; its first failure is returned.
pub fn pbkdf2(
    hlen: usize,
    salt: &[u8],
    rounds: u64,
    out: &mut [u8],
    mut prf: impl FnMut(&[&[u8]], &mut [u8]) -> Result<(), u32>,
) -> Result<(), u32> {
    if hlen == 0 || hlen > 64 {
        return Err(NOT_SUPPORTED);
    }
    let mut u = [0u8; 64];
    let mut t = [0u8; 64];
    for (i, chunk) in out.chunks_mut(hlen).enumerate() {
        let index = (i as u32 + 1).to_be_bytes();
        prf(&[salt, &index], &mut u[..hlen])?;
        t[..hlen].copy_from_slice(&u[..hlen]);
        for _ in 1..rounds {
            let prev = u;
            prf(&[&prev[..hlen]], &mut u[..hlen])?;
            for (a, b) in t[..hlen].iter_mut().zip(&u[..hlen]) {
                *a ^= b;
            }
        }
        chunk.copy_from_slice(&t[..chunk.len()]);
    }
    crate::hash::wipe(&mut u);
    crate::hash::wipe(&mut t);
    Ok(())
}
