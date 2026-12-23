//! Our bcrypt.dll (M9 Task 35, D568 to D576, re-based on build 26100 by D588
//! and D589): the provider and object model and real random generation;
//! and Task 36's hash, multi-hash and key derivation objects (D579 to D593,
//! [`hash`], [`kdf`]).
//!
//! - Exports the nine Task 35 functions (D568 item 3), Task 36's eleven,
//!   and `BCryptGenerateSymmetricKey` and `BCryptDestroyKey` for the seven
//!   key derivation algorithms only (D579 item 2's extension; Task 37 owns
//!   them) (`exports.def`); the others stay absent until their task adds
//!   them.
//! - An algorithm handle is a 32-byte process-heap object whose first word
//!   is minwine's algorithm tag ([`cng::AlgorithmObject`], D569, D576 item 4), or one
//!   of Windows' pseudo-handles. A handle is read through guest memory, so
//!   an unmapped one faults as on Windows (D574 item 7); a wrong tag is
//!   `STATUS_INVALID_HANDLE`. Closing clears the tag, zeroes the object and
//!   frees it.
//! - Tables, argument rules and answers are `crates/cng`'s, built from the
//!   frozen 26100 matrix (D574 item 3, D576 item 1, D589 item 1).
//! - `BCryptGenRandom` opens `\Device\CNG` once per process at its first
//!   call and fills the caller's buffer with `IOCTL_KSEC_RNG` requests of at
//!   most 64 MiB through `NtDeviceIoControlFile` (D571, D575, D576 item 5).
//!   Nothing is buffered or generated here.
//! - `BCryptGetFipsAlgorithmMode` reads the prefix registry's policy at
//!   every call (D572, D574 item 9).
//! - Task 38's asymmetric keys and secrets ([`asym`], D616 to D621, D624):
//!   the eight key-pair, signature and agreement exports and the kind-5
//!   rows of the key dispatch.
//! - Task 39's configuration ([`config`], D630 to D637): the 20 context,
//!   function, property, resolution and registration exports over the
//!   prefix registry through ntdll's `Nt*Key` calls, read at every call,
//!   and `BCryptSetAuditingInterface`.
//! - Task 39 slice 3's router ([`router`], D636, D641): a registered
//!   provider's image driven through its `Get*Interface` tables; each
//!   export hands a wrapper of the provider's objects to its table first.
//! - Rust heap allocations (Task 38's RSA and DSA big integers, D617 item 4)
//!   go to [`imports::SecretHeap`], the DLL's `#[global_allocator]`:
//!   process-heap blocks wiped before they are freed (D623, D682 item 3).
//!   The objects above are owned (D682 item 1): a [`NewObject`] or an
//!   [`imports::SecretBlock`] (wiped before it is freed) until its handle
//!   is published, and taken back by its destroy; a block the program frees
//!   with `BCryptFreeBuffer` is an [`imports::HeapBlock`] until then.
#![no_std]
#![allow(non_snake_case)]

use nt_types::Ptr;
extern crate alloc;

mod asym;
mod config;
mod hash;
mod imports;
mod kdf;
mod key;
mod ptr;
mod router;

use cng::hash::ObjectHeader;
use cng::open::{self as cngopen};
use cng::pseudo::{self, Kind};
use cng::state::{self, Change, Setter, State};
use cng::status::*;
use cng::{AlgorithmObject, ObjectHead, fips, random, tag};
use core::sync::atomic::{AtomicU64, Ordering};
use guest_common::field;
use imports::{self as im, HeapBlock, SecretBlock};
use nt_types::abi::{BuffPtr, IoStatusBlock, KeyValuePartialInformation, ObjectAttributes, Plain, UnicodeString};
use ptr::GuestPtr;

guest_common::dll_entry!();

/// Every Rust heap allocation of bcrypt.dll and the crates it links, wiped
/// before it is freed (D623): the floor for the crates that allocate
/// through `Global` and take no allocator (D682 item 3).
#[global_allocator]
static HEAP: imports::SecretHeap = imports::SecretHeap::new();

const OBJ_CASE_INSENSITIVE: u32 = 0x40;
const SYNCHRONIZE_READ_DATA: u32 = 0x0010_0001;
const FILE_SHARE_READ_WRITE: u32 = 0x3;
const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;
const KEY_QUERY_VALUE: u32 = 0x1;
const KEY_VALUE_PARTIAL_INFORMATION: u32 = 2;

/// `s` (ASCII) as UTF-16 units.
const fn wide<const N: usize>(s: &str) -> [u16; N] {
    let b = s.as_bytes();
    assert!(b.len() == N);
    let mut out = [0u16; N];
    let mut i = 0;
    while i < N {
        out[i] = b[i] as u16;
        i += 1;
    }
    out
}

static CNG_DEVICE: [u16; 11] = wide(r"\Device\CNG");
static FIPS_KEY: [u16; fips::KEY.len()] = wide(fips::KEY);
static FIPS_VALUE: [u16; fips::VALUE.len()] = wide(fips::VALUE);

/// The provider object a pseudo-handle's `ProviderHandle` names (D576 item
/// 4): its first word is the provider tag, so no function takes it as an
/// algorithm handle.
static PROVIDER: [u32; 4] = [tag::PROVIDER, 0, 0, 0];

/// The process's `\Device\CNG` handle, 0 until the first BCryptGenRandom.
static DEVICE: AtomicU64 = AtomicU64::new(0);

/// The busy word of hash or key object `h`, held until the guard drops:
/// its state changes, and copies of it are taken, under the word.
fn lock(h: u64) -> guest_common::sync::BusyWord {
    guest_common::sync::BusyWord::lock(field!(header(h), ObjectHeader.busy).addr())
}

/// The [`ObjectHeader`] of the hash, key or secret object at `h`, in the
/// caller's buffer or a process-heap block (D581 item 1). The program can
/// reach it, so its words are reached through their addresses with
/// atomics and never through a reference (D688 rule 1); the tag is stored
/// last and cleared first.
fn header(h: u64) -> GuestPtr<ObjectHeader> {
    GuestPtr::new(h)
}

/// The tag of the object header at `h`.
fn head_tag(h: u64) -> GuestPtr<u32> {
    field!(field!(header(h), ObjectHeader.head), ObjectHead.tag)
}

/// The kind word ([`cng::hash::object_kind`]) of the object header at `h`.
fn head_kind(h: u64) -> GuestPtr<u32> {
    field!(field!(header(h), ObjectHeader.head), ObjectHead.word1)
}

/// A new hash or key object's memory (D593): the caller's buffer, or a
/// process-heap block (`PROVIDER_ALLOCATED`) owned until the object is
/// published, and wiped and freed if it never is.
struct NewObject {
    h: u64,
    block: Option<SecretBlock>,
}

impl NewObject {
    /// The object `place` says, a heap block being `len` bytes;
    /// `STATUS_NO_MEMORY` if the heap refuses.
    fn new(place: cng::hash::Place, len: u32) -> Result<NewObject, u32> {
        match place {
            cng::hash::Place::Caller(h) => Ok(NewObject { h, block: None }),
            cng::hash::Place::Heap => {
                let b = SecretBlock::new(u64::from(len)).ok_or(NO_MEMORY)?;
                Ok(NewObject { h: b.addr(), block: Some(b) })
            }
        }
    }

    /// The object's `PROVIDER_ALLOCATED` flag.
    fn flags(&self) -> u32 {
        if self.block.is_some() { cng::hash::object_flag::PROVIDER_ALLOCATED } else { 0 }
    }

    /// The handle, now the program's: its destroy wipes the object and
    /// [`free_object`]s it.
    fn publish(self) -> u64 {
        if let Some(b) = self.block {
            b.into_raw();
        }
        self.h
    }
}

/// Free destroyed object `h` (wiped already, its extent known only to its
/// kind), whose flags are `flags`: a `PROVIDER_ALLOCATED` one was a
/// [`NewObject`]'s heap block.
fn free_object(h: u64, flags: u32) {
    if flags & cng::hash::object_flag::PROVIDER_ALLOCATED != 0 {
        drop(HeapBlock::from_raw(h));
    }
}

fn provider_object() -> u64 {
    PROVIDER.as_ptr() as u64
}

/// A reader of the NUL-terminated UTF-16 string at `s`, one unit at a time.
fn units(s: u64) -> impl FnMut(usize) -> u16 {
    move |i| GuestPtr::<u16>::new(s).add(i).read()
}

/// The tag of the [`ObjectHead`] at `h`, read byte by byte with volatile
/// reads, so the read happens whatever `h`'s alignment (an unmapped `h`
/// faults here, as on Windows; an optimizer may not skip it).
fn tag_at(h: u64) -> u32 {
    let tag = field!(GuestPtr::<ObjectHead>::new(h), ObjectHead.tag).cast::<u8>();
    u32::from_le_bytes([0, 1, 2, 3].map(|i| ptr::read_u8(tag.add(i).addr())))
}

/// The algorithm index of algorithm object `o`: its head's second word.
fn alg_word(o: GuestPtr<AlgorithmObject>) -> GuestPtr<u32> {
    field!(field!(o, AlgorithmObject.head), ObjectHead.word1)
}

/// The tag of algorithm object `o`.
fn alg_tag(o: GuestPtr<AlgorithmObject>) -> GuestPtr<u32> {
    field!(field!(o, AlgorithmObject.head), ObjectHead.tag)
}

/// The state of the algorithm object at `h`: its tag is read first
/// ([`tag_at`]); a wrong tag, or a block not where the heap puts objects, is
/// `STATUS_INVALID_HANDLE`.
fn object(h: u64) -> Result<State, u32> {
    let t = tag_at(h);
    if t != tag::ALGORITHM || !h.is_multiple_of(16) {
        return Err(INVALID_HANDLE);
    }
    let o = GuestPtr::<AlgorithmObject>::new(h);
    let w = |p: GuestPtr<u32>| ptr::load_u32(p.addr());
    let words = [
        w(alg_word(o)),
        w(field!(o, AlgorithmObject.flags)),
        w(field!(o, AlgorithmObject.mode)),
        w(field!(o, AlgorithmObject.message_block)),
        w(field!(o, AlgorithmObject.effective_key)),
    ];
    pseudo::object_state(t, words, ptr::load_u64(field!(o, AlgorithmObject.curve).addr())).ok_or(INVALID_HANDLE)
}

/// Any algorithm handle's state and the value its `ProviderHandle` answers.
fn handle(h: u64) -> Result<(State, u64), u32> {
    match pseudo::classify(h) {
        Kind::Null | Kind::Unknown => Err(INVALID_HANDLE),
        Kind::Pseudo(s) => Ok((s, provider_object())),
        Kind::Pointer => object(h).map(|s| (s, h)),
    }
}

/// `NTSTATUS BCryptOpenAlgorithmProvider(BCRYPT_ALG_HANDLE *phAlgorithm,
/// LPCWSTR pszAlgId, LPCWSTR pszImplementation, ULONG dwFlags)` (D574 item
/// 5, D576 item 3): the exact name of an advertised algorithm, the primitive
/// provider (NULL, empty or its name in any case) and the flags the
/// algorithm's class takes; a process-heap object. Task 39 (D639 item 5,
/// Task 35's row extended): another provider's name, or no name where
/// `Default`'s resolution puts another provider first, goes through the
/// configuration ([`cng::config::open::open_algorithm`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptOpenAlgorithmProvider(out: Ptr, alg: Ptr, provider: Ptr, flags: u32) -> u32 {
    let out = nt_types::wide(out);
    let alg = nt_types::wide(alg);
    let provider = nt_types::wide(provider);
    if let Err(e) = cngopen::open_args(out == 0, alg == 0) {
        return e;
    }
    let found = cngopen::find_algorithm(units(alg));
    let primitive = || match found {
        Ok(a) => open_primitive(out, a, flags),
        Err(e) => e,
    };
    if provider != 0 && cngopen::provider_ok(units(provider)) {
        return primitive();
    }
    let name = config::string(alg).unwrap_or_default();
    let class = found.ok().map(|a| cng::tables::ALGS[a].class);
    let prov = config::string(provider);
    cng::config::open::open_algorithm(
        &mut config::NtRegistry,
        &mut config::NtLoader { out, flags },
        &name,
        prov.as_deref(),
        class,
        primitive,
    )
}

/// Task 35's open through the primitive provider (D574 item 5): the flags,
/// then the object.
fn open_primitive(out: u64, a: usize, flags: u32) -> u32 {
    if let Err(e) = cngopen::check_flags(a, flags) {
        return e;
    }
    let Some(o) = SecretBlock::new_zeroed(size_of::<AlgorithmObject>() as u64) else { return NO_MEMORY };
    let p = GuestPtr::<AlgorithmObject>::new(o.addr());
    let s = State::open(a, flags);
    ptr::store_u32(alg_word(p).addr(), s.alg as u32);
    ptr::store_u32(field!(p, AlgorithmObject.flags).addr(), s.flags);
    ptr::store_u32(field!(p, AlgorithmObject.mode).addr(), s.mode);
    ptr::store_u32(field!(p, AlgorithmObject.message_block).addr(), s.message_block);
    ptr::store_u32(field!(p, AlgorithmObject.effective_key).addr(), s.effective_key);
    ptr::store_u64(field!(p, AlgorithmObject.curve).addr(), s.curve);
    // The tag last: the object is a handle only once it is whole.
    ptr::store_u32(alg_tag(p).addr(), tag::ALGORITHM);
    // The program's handle: BCryptCloseAlgorithmProvider takes it back.
    ptr::write_ptr(out, o.into_raw());
    SUCCESS
}

/// `NTSTATUS BCryptCloseAlgorithmProvider(BCRYPT_ALG_HANDLE hAlgorithm,
/// ULONG dwFlags)` (D574 items 6 and 7): NULL and pseudo-handles are
/// `STATUS_INVALID_HANDLE`; an object's tag is cleared first (so a second
/// close, or one racing it, sees a stale handle), then the object is zeroed
/// and freed. `dwFlags` is ignored (D576 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptCloseAlgorithmProvider(h: Ptr, flags: u32) -> u32 {
    let h = nt_types::wide(h);
    if let Some(w) = router::of(h) {
        return router::close(&w, flags);
    }
    if let Some(e) = pseudo::close_status(pseudo::classify(h)) {
        return e;
    }
    if tag_at(h) != tag::ALGORITHM || !h.is_multiple_of(16) {
        return INVALID_HANDLE;
    }
    if !ptr::cas_u32(alg_tag(GuestPtr::new(h)).addr(), tag::ALGORITHM, 0) {
        return INVALID_HANDLE;
    }
    drop(SecretBlock::from_raw(h, size_of::<AlgorithmObject>() as u64));
    SUCCESS
}

/// `NTSTATUS BCryptGetProperty(BCRYPT_HANDLE hObject, LPCWSTR pszProperty,
/// PUCHAR pbOutput, ULONG cbOutput, ULONG *pcbResult, ULONG dwFlags)` (D574
/// item 3; hash objects: [`hash::get_property`], KDF keys:
/// [`kdf::get_property`], Task 36): a NULL output is a size query; a short buffer is
/// `STATUS_BUFFER_TOO_SMALL` with the size and nothing written. The
/// post-quantum algorithms write 0 to `*pcbResult` once the name is known
/// not to be empty, then check the flags and the output (D589 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptGetProperty(
    h: Ptr,
    name: Ptr,
    output: Ptr,
    cb_output: u32,
    result: Ptr,
    flags: u32,
) -> u32 {
    let h = nt_types::wide(h);
    let name = nt_types::wide(name);
    let output = nt_types::wide(output);
    let result = nt_types::wide(result);
    if let Some(w) = router::of(h) {
        return router::get_property(&w, name, output, cb_output, result, flags);
    }
    if hash::is_hash(h) {
        return hash::get_property(h, name, output, cb_output, result, flags);
    }
    if key::is_key(h) {
        return key::get_property(h, name, output, cb_output, result, flags);
    }
    if asym::is_secret(h) {
        return asym::secret_get_property(h, name, output, cb_output, result, flags);
    }
    let (s, provider) = match handle(h) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let name_reader = units(name);
    let g = state::get(&s, provider, name_reader, name == 0, result == 0, output == 0, cb_output, flags);
    if let Some(n) = g.size {
        ptr::write_u32(result, n);
    }
    if let Some(answer) = g.answer
        && let Err(e) = write_answer(&answer, output)
    {
        return e;
    }
    g.status
}

/// Write `answer` to the program's `output`, where the program sees it
/// (the curve and OID lists point into it): built in bcrypt.dll's buffer,
/// then copied out ([`ptr::copy_out`]); `STATUS_NO_MEMORY` if a long one
/// finds no heap.
fn write_answer(answer: &cng::prop::Answer, output: u64) -> Result<(), u32> {
    ptr::copy_out(output, answer.size() as usize, |o| answer.write(output, o))
}

/// `NTSTATUS BCryptSetProperty(BCRYPT_HANDLE hObject, LPCWSTR pszProperty,
/// PUCHAR pbInput, ULONG cbInput, ULONG dwFlags)` (D570 item 6, D574 items
/// 3 and 6, D576 items 2 and 3, D589 item 5): `ChainingMode` on ciphers,
/// `MessageBlockLength`, `EffectiveKeyLength` on RC2 and `ECCCurveName` on
/// the generic ECDH and ECDSA; a pseudo-handle is `STATUS_ACCESS_DENIED`;
/// what cannot be set is `STATUS_INVALID_HANDLE` or `STATUS_NOT_SUPPORTED`
/// by algorithm. Hash objects answer [`hash::set_property`]'s rules and KDF
/// keys [`kdf::set_property`]'s (Task 36).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptSetProperty(h: Ptr, name: Ptr, input: Ptr, cb_input: u32, flags: u32) -> u32 {
    let h = nt_types::wide(h);
    let name = nt_types::wide(name);
    let input = nt_types::wide(input);
    if let Some(w) = router::of(h) {
        return router::set_property(&w, name, input, cb_input, flags);
    }
    if let Some(e) = pseudo::set_status(pseudo::classify(h)) {
        return e;
    }
    if hash::is_hash(h) {
        return hash::set_property(h, name, input, cb_input, flags);
    }
    if key::is_key(h) {
        return key::set_property(h, name, input, cb_input, flags);
    }
    if asym::is_secret(h) {
        // r1 `agree-secret-handle set=0xc0000008`, `derive-hkdf-secret-* set-hash=0xc0000008`.
        return INVALID_HANDLE;
    }
    let s = match object(h) {
        Ok(s) => s,
        Err(e) => return e,
    };
    if let Err(e) = state::check_args(flags, name == 0, input == 0) {
        return e;
    }
    if let Err(e) = s.check_set_length(cb_input) {
        return e;
    }
    let change = state::find_property(units(name)).and_then(|p| s.setter(p)).and_then(|setter| match setter {
        Setter::Mode => s.set_mode(units(input)),
        Setter::MessageBlock | Setter::EffectiveKey => s.set_dword(setter, cb_input, || ptr::read_u32(input)),
        Setter::Curve => s.set_curve(cb_input, units(input)),
        Setter::CurveParams => {
            // The longest parameter blob is P-521's 425 bytes; a longer input
            // names no modelled curve.
            if cb_input > 1024 {
                Err(NOT_SUPPORTED)
            } else {
                ptr::probe_read(input, u64::from(cb_input));
                let mut params = [0u8; 1024];
                let params = &mut params[..cb_input as usize];
                ptr::read_bytes_into(GuestPtr::new(input), params);
                s.set_params(params)
            }
        }
    });
    let o = GuestPtr::<AlgorithmObject>::new(h);
    match change {
        Ok(Change::Mode(m)) => ptr::store_u32(field!(o, AlgorithmObject.mode).addr(), m),
        Ok(Change::MessageBlock(v)) => {
            ptr::store_u32(field!(o, AlgorithmObject.message_block).addr(), v);
            let flags = field!(o, AlgorithmObject.flags).addr();
            ptr::store_u32(flags, ptr::load_u32(flags) | state::MESSAGE_BLOCK_SET);
        }
        Ok(Change::EffectiveKey(v)) => ptr::store_u32(field!(o, AlgorithmObject.effective_key).addr(), v),
        Ok(Change::Curve(c)) => ptr::store_u64(field!(o, AlgorithmObject.curve).addr(), c),
        Err(e) => return e,
    }
    SUCCESS
}

/// `NTSTATUS BCryptEnumAlgorithms(ULONG dwAlgOperations, ULONG
/// *pAlgCount, BCRYPT_ALGORITHM_IDENTIFIER **ppAlgList, ULONG dwFlags)`
/// (D574 items 3 and 4): one process-heap block, the identifiers then the
/// names; BCryptFreeBuffer frees it.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumAlgorithms(mask: u32, count: Ptr, list: Ptr, flags: u32) -> u32 {
    let count = nt_types::wide(count);
    let list = nt_types::wide(list);
    if let Err(e) = cngopen::enum_check(mask, flags, count == 0, list == 0) {
        return e;
    }
    // Task 39 (D645 item 8): the algorithms registered providers list.
    let extra = cng::config::open::registered_algorithms(&mut config::NtRegistry, mask);
    let extra: alloc::vec::Vec<(&[u16], u32)> = extra.iter().map(|(n, c)| (n.as_slice(), *c)).collect();
    let size = cngopen::enum_size_with(mask, &extra);
    let Some(p) = HeapBlock::new(size as u64) else { return NO_MEMORY };
    // Built in bcrypt.dll's buffer, then copied into the block.
    let n = match ptr::copy_out(p.addr(), size, |o| cngopen::enum_write_with(mask, &extra, p.addr(), o)) {
        Ok(n) => n,
        Err(e) => return e,
    };
    ptr::write_u32(count, n);
    // The program's: BCryptFreeBuffer frees it.
    ptr::write_ptr(list, p.into_raw());
    SUCCESS
}

/// `NTSTATUS BCryptEnumProviders(LPCWSTR pszAlgId, ULONG *pImplCount,
/// BCRYPT_PROVIDER_NAME **ppImplList, ULONG dwFlags)` (D574 items 3 and 4):
/// the primitive provider for any advertised algorithm, named in any case;
/// an unknown one is `STATUS_NOT_FOUND` with the count 0 and the list NULL.
/// Task 39 extends it (D639 item 5): the configuration's providers for the
/// algorithm, in `Default`'s order.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumProviders(alg: Ptr, count: Ptr, list: Ptr, flags: u32) -> u32 {
    let alg = nt_types::wide(alg);
    let count = nt_types::wide(count);
    let list = nt_types::wide(list);
    if let Err(e) = cngopen::providers_check(alg == 0, flags, count == 0, list == 0) {
        return e;
    }
    // Task 39 (D639 item 5): the providers of Default's resolution, in
    // order, each once; Task 35's answer where it knows nothing.
    let class = cngopen::provider_algorithm(units(alg)).ok().map(|a| cng::tables::ALGS[a].class);
    let name = config::string(alg).unwrap_or_default();
    if let Some(names) = cng::config::open::enum_names(&mut config::NtRegistry, &name, class) {
        let size = size_of::<Ptr>() * names.len() + names.iter().map(|n| 2 * (n.len() + 1)).sum::<usize>();
        let Some(block) = HeapBlock::new(size as u64) else { return NO_MEMORY };
        // The name pointers, then the names, each stored where it lies.
        let pointers = GuestPtr::<Ptr>::new(block.addr());
        let mut at = pointers.add(names.len()).cast::<u16>();
        for (i, n) in names.iter().enumerate() {
            pointers.add(i).write(nt_types::narrow(at.addr()));
            for (j, &u) in n.iter().chain(&[0]).enumerate() {
                at.add(j).write(u);
            }
            at = at.add(n.len() + 1);
        }
        ptr::write_u32(count, names.len() as u32);
        // The program's: BCryptFreeBuffer frees it.
        ptr::write_ptr(list, block.into_raw());
        return SUCCESS;
    }
    match cngopen::provider_algorithm(units(alg)) {
        Ok(_) => {}
        Err(NOT_FOUND) => {
            ptr::write_u32(count, 0);
            ptr::write_ptr(list, 0);
            return NOT_FOUND;
        }
        Err(e) => return e,
    }
    let size = cngopen::providers_size();
    let Some(p) = HeapBlock::new(size as u64) else { return NO_MEMORY };
    // Built in bcrypt.dll's buffer, then copied into the block.
    let n = match ptr::copy_out(p.addr(), size, |o| cngopen::providers_write(p.addr(), o)) {
        Ok(n) => n,
        Err(e) => return e,
    };
    ptr::write_u32(count, n);
    // The program's: BCryptFreeBuffer frees it.
    ptr::write_ptr(list, p.into_raw());
    SUCCESS
}

/// `VOID BCryptFreeBuffer(PVOID pvBuffer)`: frees an enumeration block on
/// the process heap; NULL does nothing (D574 item 7).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptFreeBuffer(p: Ptr) {
    let p = nt_types::wide(p);
    drop(HeapBlock::from_raw(p));
}

/// The process's `\Device\CNG` handle, opened at the first use with
/// `SYNCHRONIZE | FILE_READ_DATA`, read and write sharing and synchronous
/// I/O (D574 item 8); a thread that loses the race closes its own.
fn device() -> Result<u64, u32> {
    let h = DEVICE.load(Ordering::Acquire);
    if h != 0 {
        return Ok(h);
    }
    let mut name = UnicodeString::counted(BuffPtr::of(&CNG_DEVICE), CNG_DEVICE.len());
    let mut oa = ObjectAttributes::new(ptr::addr_of(&mut name), OBJ_CASE_INSENSITIVE);
    let mut iosb = IoStatusBlock::default();
    let mut opened = 0u64;
    let st = im::NtOpenFile(
        ptr::addr_of(&mut opened),
        SYNCHRONIZE_READ_DATA,
        ptr::addr_of(&mut oa),
        ptr::addr_of(&mut iosb),
        FILE_SHARE_READ_WRITE,
        FILE_SYNCHRONOUS_IO_NONALERT,
    );
    if st != SUCCESS {
        return Err(st);
    }
    match DEVICE.compare_exchange(0, opened, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Ok(opened),
        Err(winner) => {
            im::NtClose(opened);
            Ok(winner)
        }
    }
}

/// `NTSTATUS BCryptGenRandom(BCRYPT_ALG_HANDLE hAlgorithm, PUCHAR pbBuffer,
/// ULONG cbBuffer, ULONG dwFlags)` (D571, D574 item 8, D576 item 5, D577): a
/// NULL handle with `BCRYPT_USE_SYSTEM_PREFERRED_RNG` (without it,
/// `STATUS_INVALID_HANDLE` before any other flag check), or an RNG algorithm
/// handle; the bytes come from `\Device\CNG`. An unwritable buffer raises
/// `STATUS_ACCESS_VIOLATION` as an exception, as Windows faults.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptGenRandom(h: Ptr, buffer: Ptr, len: u32, flags: u32) -> u32 {
    let h = nt_types::wide(h);
    let buffer = nt_types::wide(buffer);
    if let Err(e) = random::check_flags(h == 0, flags) {
        return e;
    }
    if let Some(w) = router::of(h) {
        return router::gen_random(&w, buffer, len, flags);
    }
    if h != 0 {
        match handle(h) {
            Ok((s, _)) => {
                if let Err(e) = random::check_handle(&s) {
                    return e;
                }
            }
            Err(e) => return e,
        }
    }
    match random::check_buffer(buffer == 0, len) {
        Ok(true) => {}
        Ok(false) => return SUCCESS,
        Err(e) => return e,
    }
    let dev = match device() {
        Ok(d) => d,
        Err(e) => return e,
    };
    for (off, n) in random::requests(len) {
        let mut iosb = IoStatusBlock::default();
        let st = im::NtDeviceIoControlFile(
            dev,
            0,
            0,
            0,
            ptr::addr_of(&mut iosb),
            random::IOCTL_KSEC_RNG,
            0,
            0,
            buffer + off as u64,
            n,
        );
        if st == ACCESS_VIOLATION {
            im::RtlRaiseStatus(st);
        }
        if st != SUCCESS {
            return st;
        }
    }
    SUCCESS
}

/// The policy's value: 1 if `Enabled` is a nonzero REG_DWORD, else 0 (an
/// absent key or value included).
fn fips_policy() -> u8 {
    let mut key_name = UnicodeString::counted(BuffPtr::of(&FIPS_KEY), FIPS_KEY.len());
    let mut oa = ObjectAttributes::new(ptr::addr_of(&mut key_name), OBJ_CASE_INSENSITIVE);
    let mut key = 0u64;
    if im::NtOpenKey(ptr::addr_of(&mut key), KEY_QUERY_VALUE, ptr::addr_of(&mut oa)) != SUCCESS {
        return 0;
    }
    let mut value = UnicodeString::counted(BuffPtr::of(&FIPS_VALUE), FIPS_VALUE.len());
    // KEY_VALUE_PARTIAL_INFORMATION and the data.
    let mut info = [0u8; 32];
    let mut got = 0u32;
    let st = im::NtQueryValueKey(
        key,
        ptr::addr_of(&mut value),
        KEY_VALUE_PARTIAL_INFORMATION,
        info.as_mut_ptr() as u64,
        info.len() as u32,
        ptr::addr_of(&mut got),
    );
    im::NtClose(key);
    if st != SUCCESS {
        return 0;
    }
    let v = KeyValuePartialInformation::read_from(&info).expect("32 bytes hold the fixed part");
    let at = KeyValuePartialInformation::SIZE;
    let n = (v.data_length as usize).min(info.len() - at);
    fips::enabled(v.type_, &info[at..at + n])
}

/// `NTSTATUS BCryptGetFipsAlgorithmMode(BOOLEAN *pfEnabled)` (D572, D574
/// item 9): the prefix registry's `FipsAlgorithmPolicy\Enabled`, read at
/// every call; a NULL pointer is `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptGetFipsAlgorithmMode(enabled: Ptr) -> u32 {
    let enabled = nt_types::wide(enabled);
    if enabled == 0 {
        return INVALID_PARAMETER;
    }
    ptr::write_u8(enabled, fips_policy());
    SUCCESS
}
