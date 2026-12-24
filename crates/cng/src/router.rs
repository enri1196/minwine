//! The router for third-party providers (M9 Task 39 slice 3, D636, D641):
//! what bcrypt.dll needs to drive a registered provider's image through its
//! `Get*Interface` tables, as pure logic.
//!
//! - [`layout`], [`slot`], [`FunctionTable`]: the seven tables of
//!   `bcrypt_provider.h` (D633),
//!   their entries in order, and which entries a table's version defines
//!   (D641 item 1: every table at major 1 or more; the hash table's
//!   multi-hash entries from major 2);
//! - [`open`]: the open's sequence over a [`Provider`] (D641 item 2): the
//!   `Get*Interface` call, the table and version checks, the table's
//!   `OpenAlgorithmProvider`;
//! - [`Routed`]: a wrapper's contents ([`Wrapper`], D641 item 3),
//!   which entry an export calls ([`Routed::entry`]) and how an argument
//!   naming another object is unwrapped ([`Routed::peer`], D641 item 4);
//! - [`Modules`]: the provider modules the process keeps loaded (D644
//!   item 4); [`carve`] and [`own_block`]: the object-buffer header
//!   (D644 item 5);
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

nt_types::abi_struct! {
    #[layout(size = 4, no_padding)]
    /// `BCRYPT_INTERFACE_VERSION` (`bcrypt.h`): the first word of every
    /// provider table.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InterfaceVersion {
        pub major: u16 = 0,
        pub minor: u16 = 2,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, x86 = 0x4, no_padding)]
    /// The head of every `BCRYPT_*_FUNCTION_TABLE` of `bcrypt_provider.h`
    /// (D633: the header as microsoft/win32metadata republishes it;
    /// mingw-w64 ships no `bcrypt_provider.h`): `BCRYPT_INTERFACE_VERSION`,
    /// four bytes of padding on x64, then one pointer per entry, as many as
    /// [`entries`] gives for the interface and version, in [`layout`]'s
    /// order. A third-party provider's image holds the table; bcrypt.dll
    /// reads its words through their addresses ([`Routed::entry`]).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FunctionTable {
        pub version: InterfaceVersion = 0 | 0x0,
        pub _pad: [u8; nt_types::pick(4, 0)] = 4 | 0x4,
        /// The entries, `entries[slot]` the function of [`layout`]`[slot]`.
        pub entries: [nt_types::Ptr; 0] = 8 | 0x4,
    }
}

/// The byte offset of entry `slot` in a [`FunctionTable`].
pub fn entry_offset(slot: usize) -> u64 {
    (core::mem::offset_of!(FunctionTable, entries) + size_of::<nt_types::Ptr>() * slot) as u64
}

/// A table's version word (its [`InterfaceVersion`], read little-endian):
/// major, minor.
pub fn version(word: u32) -> (u16, u16) {
    (word as u16, (word >> 16) as u16)
}

/// Is a provider table of major `major` compatible with the loader (D641
/// item 1)?
pub fn compatible(major: u16) -> bool {
    LOADER_MAJOR <= major
}

nt_types::abi_struct! {
    #[layout(size = 80, no_padding)]
    /// A wrapper (D641 item 3): a process-heap block (a `SecretBlock`, its
    /// address the program's handle, D688 rule 4), every field aligned so
    /// it is read whole. bcrypt.dll reaches each field through its address
    /// with atomics, never through a reference (D688 rule 1): the tag is
    /// stored last and cleared first by compare-and-swap, and `children`
    /// changes by compare-and-swap.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Wrapper {
        /// `tag` is `cng::tag::ROUTED`; `word1` the [`Kind`].
        pub head: crate::ObjectHead = 0,
        /// The interface (1 to 7).
        pub iface: u32 = 8,
        /// The table's version word.
        pub version: u32 = 12,
        pub table: u64 = 16,
        /// The provider's handle.
        pub handle: u64 = 24,
        /// The module, for [`Modules`].
        pub module: u64 = 32,
        /// The provider's algorithm handle an object comes from (0 for an
        /// algorithm).
        pub parent: u64 = 40,
        /// The router's own object block (D644 item 5), 0 for none.
        pub block: u64 = 48,
        /// The algorithm wrapper an object counts in (D645 item 4); 0 for an
        /// algorithm.
        pub alg: u64 = 56,
        /// An algorithm wrapper's count of live objects, with
        /// [`Wrapper::CLOSED`] once the program closed it.
        pub children: u32 = 64,
        pub _pad: u32 = 68,
        /// The forwarder in the caller's buffer (D645 item 3), 0 for none.
        pub forward: u64 = 72,
    }
}

impl Wrapper {
    /// [`Wrapper::children`]'s bit for a closed algorithm handle.
    pub const CLOSED: u32 = 0x8000_0000;
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// The forwarder a routed object leaves in the header of a caller's
    /// buffer (D645 item 3), which the program holds as the handle:
    /// `cng::tag::ROUTED_REF`, then the wrapper's address. bcrypt.dll
    /// stores the wrapper, then the tag, and clears the tag by
    /// compare-and-swap; the head's second word is not written. It fits in
    /// the header the router keeps ([`KEY_HEADER_R3`]).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Forwarder {
        /// `tag` is `cng::tag::ROUTED_REF`; `word1` padding.
        pub head: crate::ObjectHead = 0,
        pub wrapper: u64 = 8,
    }
}

/// What a closing or a destroyed object does to an algorithm wrapper's
/// [`Wrapper::children`] word `old` (D645 item 4): is the provider's
/// algorithm to be closed now? The program's close sets
/// [`Wrapper::CLOSED`]: it closes at once when no object lives. An object
/// going takes one away: it closes when it was the last of a closed
/// algorithm.
pub fn close_now_on_close(old: u32) -> bool {
    old & !Wrapper::CLOSED == 0
}

pub fn close_now_on_release(old: u32) -> bool {
    old == Wrapper::CLOSED | 1
}

/// A [`Wrapper`]'s contents.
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

/// An argument naming another object (D641 item 4, D644 item 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peer {
    Null,
    Routed(Routed),
    /// Anything that is not a wrapper (a primitive provider's handle): its
    /// value.
    Other(u64),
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

    /// The provider handle an export or import key passes: NULL as NULL, a
    /// wrapper of the same table its handle, anything else
    /// `STATUS_INVALID_PARAMETER` with the provider not called (D644 item
    /// 6: r2 `mix-toy-export-aes st=0xc000000d`, `mix-toy-import-aes`).
    pub fn peer(&self, other: Peer) -> Result<u64, u32> {
        match other {
            Peer::Null => Ok(0),
            Peer::Routed(o) if self.same(&o) => Ok(o.handle),
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// The public key `BCryptSecretAgreement` passes: a wrapper of the same
    /// table its handle; anything else as the caller gave it (r2
    /// `mix-tp SecretAgreement priv=#35 pub=foreign`).
    pub fn public(&self, other: Peer, given: u64) -> u64 {
        match other {
            Peer::Routed(o) if self.same(&o) => o.handle,
            _ => given,
        }
    }

    fn same(&self, o: &Routed) -> bool {
        o.table == self.table && o.module == self.module
    }

    /// A new object `op` made from this one, with the provider's handle
    /// `handle`.
    pub fn child(&self, op: Op, handle: u64) -> Routed {
        let kind = op.makes().unwrap_or(self.kind);
        // The provider's algorithm handle the object comes from: a copy
        // with no buffer asks it for `ObjectLength` (D645 item 5), as do the
        // compositions of a hash.
        let parent = if self.kind == Kind::Algorithm { self.handle } else { self.parent };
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
    /// The table's `GetProperty` at `f` on `h` for the DWORD `name` (a
    /// 4-byte buffer, flags 0): its status.
    fn property(&mut self, f: u64, h: u64, name: &str) -> u32;
    /// The table's `CloseAlgorithmProvider` at `f` as `(h, 0)`.
    fn close(&mut self, f: u64, h: u64);
}

/// The DWORD property the router asks a new algorithm handle for before the
/// open succeeds (D644 item 2): `HashBlockLength` of a hash table,
/// `PaddingSchemes` of an asymmetric encryption table, nothing of the
/// others (r2 `hash-tp GetProperty h=#4 prop=HashBlockLength out=4`,
/// `asym-tp … prop=PaddingSchemes out=4`).
pub fn open_property(iface: u32) -> Option<&'static str> {
    match iface {
        class::HASH => Some("HashBlockLength"),
        class::ASYMMETRIC_ENCRYPTION => Some("PaddingSchemes"),
        _ => None,
    }
}

/// The open's sequence through export `f` (D641 item 2, D644 items 2 and
/// 3): the export's non-success unchanged; the table's version word read
/// whatever the table is (a NULL table faults, as on 26100); an
/// incompatible version or a NULL `OpenAlgorithmProvider`
/// `STATUS_NOT_SUPPORTED`; the provider's open's status unchanged; then
/// [`open_property`], whose refusal closes the handle again and is the
/// open's status. On success the algorithm's wrapper contents, its module
/// 0 (the caller sets it).
pub fn open(
    p: &mut impl Provider,
    f: u64,
    iface: u32,
    provider: &[u16],
    alg: &[u16],
    flags: u32,
) -> Result<Routed, Failure> {
    let before = |status| Failure { status, stage: Stage::Table };
    if layout(iface).is_empty() {
        return Err(before(NOT_SUPPORTED));
    }
    let (status, table) = p.get_interface(f, iface, provider, alg);
    if status != SUCCESS {
        return Err(before(status));
    }
    let v = p.read(table + core::mem::offset_of!(FunctionTable, version) as u64) as u32;
    if !compatible(version(v).0) {
        return Err(before(NOT_SUPPORTED));
    }
    let r = Routed { kind: Kind::Algorithm, iface, version: v, table, handle: 0, module: 0, parent: 0 };
    let o = r.entry(Op::Open, |a| p.read(a)).map_err(before)?;
    let r = match p.open(o, alg, flags) {
        (SUCCESS, h) => Routed { handle: h, ..r },
        (e, _) => return Err(Failure { status: e, stage: Stage::Open }),
    };
    if let Some(name) = open_property(iface) {
        let st = match r.entry(Op::GetProperty, |a| p.read(a)) {
            Ok(g) => p.property(g, r.handle, name),
            Err(e) => e,
        };
        if st != SUCCESS {
            if let Ok(c) = r.entry(Op::Close, |a| p.read(a)) {
                p.close(c, r.handle);
            }
            return Err(Failure { status: st, stage: Stage::Property });
        }
    }
    Ok(r)
}

/// Where an open failed (D645 items 6 and 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// `Get*Interface` or the table: a module loaded first for this open
    /// is unloaded again; an open with no name tries the next provider.
    Table,
    /// The provider's own open: the module is kept; the next provider is
    /// tried.
    Open,
    /// The open-time property: the module is kept, and an open with no name
    /// ends with this status.
    Property,
}

/// A failed open: its status and [`Stage`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    pub status: u32,
    pub stage: Stage,
}

/// The provider modules the process keeps (D641 item 6, D644 item 4):
/// 26100 never unloads an image whose table export it found, so each holds
/// one loader reference until the process ends.
#[derive(Clone, Copy, Debug)]
pub struct Modules<const N: usize> {
    module: [u64; N],
}

/// What [`Modules::keep`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retained {
    /// The module is new: the open's loader reference is kept.
    New,
    /// It was kept already: the open's extra loader reference is dropped.
    Existing,
}

impl<const N: usize> Default for Modules<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Modules<N> {
    pub const fn new() -> Self {
        Modules { module: [0; N] }
    }

    /// Keep `module`; `STATUS_NO_MEMORY` when the table is full.
    pub fn keep(&mut self, module: u64) -> Result<Retained, u32> {
        if module != 0 && self.module.contains(&module) {
            return Ok(Retained::Existing);
        }
        let i = self.module.iter().position(|&m| m == 0).ok_or(NO_MEMORY)?;
        self.module[i] = module;
        Ok(Retained::New)
    }

    /// Is `module` kept?
    pub fn kept(&self, module: u64) -> bool {
        module != 0 && self.module.contains(&module)
    }

    /// Stop keeping `module` (its first open failed before the provider's
    /// open was called, D645 item 6).
    pub fn forget(&mut self, module: u64) {
        if let Some(i) = self.module.iter().position(|&m| m == module && m != 0) {
            self.module[i] = 0;
        }
    }
}

/// Object buffers (D644 item 5, D645 item 2): the router keeps the first
/// `header` bytes of a caller's buffer and hands the provider the rest; a
/// routed handle's `ObjectLength` is the provider's plus `overhead`; the
/// router's own block for no buffer gives the provider its length plus
/// `extra`. A hash object (r3 `hash-tp CreateHash … obj=base+48/122`,
/// `hash-prop-objlen value=170` over the toy's 100, `obj=ext/122`) and a
/// key or secret (r2/r3 `cipher-tp GenerateKey … obj=base+32/94`,
/// `cipher-prop-objlen value=126` over 64, `obj=ext/94`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buffers {
    pub header: u32,
    pub overhead: u32,
    pub extra: u32,
}

/// The header 26100's router keeps at the start of a caller's hash object
/// buffer (r3 `hash-tp CreateHash … obj=base+48/122`): Windows' size, which
/// a program sees through the buffer the provider gets, not minwine's
/// [`crate::hash::ObjectHeader`].
pub const HASH_HEADER_R3: u32 = 48;

/// The header 26100's router keeps at the start of a caller's key or
/// secret object buffer (r2/r3 `cipher-tp GenerateKey … obj=base+32/94`).
pub const KEY_HEADER_R3: u32 = 32;

// minwine keeps a `Forwarder` in the header (D645 item 3): it fits the
// smaller one.
const _: () = assert!(size_of::<Forwarder>() as u32 <= KEY_HEADER_R3 && KEY_HEADER_R3 <= HASH_HEADER_R3);

/// The [`Buffers`] of interface `iface`'s objects.
pub fn buffers(iface: u32) -> Buffers {
    if iface == class::HASH {
        Buffers { header: HASH_HEADER_R3, overhead: 70, extra: 22 }
    } else {
        Buffers { header: KEY_HEADER_R3, overhead: 62, extra: 30 }
    }
}

/// The buffer and length the provider gets for a caller's `(buffer, cb)`
/// (not NULL): the rest after the header; a buffer shorter than the header
/// `STATUS_BUFFER_TOO_SMALL`, the provider not called (r3
/// `hash-create-small st=0xc0000023`, `cipher-key-small`).
pub fn carve(iface: u32, buffer: u64, cb: u32) -> Result<(u64, u32), u32> {
    let h = buffers(iface).header;
    if cb < h { Err(BUFFER_TOO_SMALL) } else { Ok((buffer + u64::from(h), cb - h)) }
}

/// For a NULL buffer, the router's own block for a provider object of
/// `object_length` bytes: the block's size and the offset and length the
/// provider gets.
pub fn own_block(iface: u32, object_length: u32) -> Option<(u32, u32, u32)> {
    let b = buffers(iface);
    let n = object_length.checked_add(b.extra)?;
    Some((n.checked_add(b.header)?, b.header, n))
}

/// `ObjectLength` as a caller reads it on a routed handle of `iface`.
pub fn caller_object_length(iface: u32, provider: u32) -> u32 {
    provider.wrapping_add(buffers(iface).overhead)
}

/// The length past the provider's `ObjectLength` that
/// `BCryptDeriveKeyPBKDF2`'s hashes get in the one block it asks for once
/// per call (D647 item 2: router probe r4 `pbkdf2-tp CreateHash …
/// obj=ext/114` over the toy's 100, where `BCryptHash` gives 122). Why it
/// differs from [`Buffers::extra`] is not observable.
pub const PBKDF2_EXTRA: u32 = 14;

/// `MultiObjectLength` as a caller reads it on a routed hash algorithm:
/// `cbPerObject` gains the hash overhead, `cbPerElement` stays (D647 item
/// 1: r4 `multi-prop-multilen per-object=102 per-element=24` over 32/24).
pub fn caller_multi_length(per_object: u32) -> u32 {
    per_object.wrapping_add(buffers(class::HASH).overhead)
}

/// `BCryptCreateMultiHash`'s block for no buffer (D645 item 5, past r3):
/// `BCRYPT_MULTI_OBJECT_LENGTH_STRUCT`'s `cbPerObject + n × cbPerElement`.
pub fn multi_length(per_object: u32, per_element: u32, n: u32) -> Option<u32> {
    per_element.checked_mul(n)?.checked_add(per_object)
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
