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
//!   Nothing is generated here, nor buffered but for memory that the device
//!   cannot write (D1422).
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
//!   The objects above are owned (D682 item 1): an [`object::NewObject`] or an
//!   [`imports::SecretBlock`] (wiped before it is freed) until its handle
//!   is published, and taken back by its destroy; a block the program frees
//!   with `BCryptFreeBuffer` is an [`imports::HeapBlock`] until then.
#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod asym;
mod config;
mod handle;
mod hash;
mod imports;
mod kdf;
mod key;
mod object;
mod ptr;
mod router;

use cng::open::{self as cngopen, AlgorithmIdentifier, ProviderName};
use cng::pseudo::{self, Kind};
use cng::state::{self, Change, Setter, State};
use cng::status::*;
use cng::{AlgorithmObject, ObjectHead, fips, random, tag};
use core::cell::Cell;
use guest_common::atomic::Atomic;
use guest_common::field;
use handle::{HBcryptAlg, HBcryptHash, HBcryptKey, HBcryptObject, HBcryptSecret, Handle, HandleValue, Owned};
use imports::{self as im, HeapBlock, SecretBlock};
use nt_types::abi::{BuffPtr, IoStatusBlock, KeyValuePartialInformation, ObjectAttributes, Plain, UnicodeString};
use object::{Held, KIND_BITS, numbered, second_word, tag_at};
use ptr::{GuestPtr, GuestSlice, buffer};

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

fn provider_object() -> HBcryptAlg {
    HBcryptAlg::from_wide(PROVIDER.as_ptr() as u64)
}

/// What the value of a handle is: NULL, a pseudo-handle, or a pointer.
fn classify(h: impl HandleValue) -> Kind {
    pseudo::classify(h.wide())
}

/// Raise `STATUS_ACCESS_VIOLATION` as Windows' read of a NULL pointer with
/// a length does (D584 items 3, 4 and 6); a NULL slice is never formed.
fn fault() {
    im::RtlRaiseStatus(ACCESS_VIOLATION);
}

/// A reader of the NUL-terminated UTF-16 string at `s`, one unit at a time.
fn units(s: GuestPtr<u16>) -> impl FnMut(usize) -> u16 {
    move |i| s.add(i).read()
}

/// One of this DLL's algorithm objects, which a program holds by its address
/// (D1341): reached through field addresses only, as every
/// [`object`] is. Another algorithm may have the address once this one is
/// closed, so its second word has a number of its own beside its algorithm's
/// index, as a key's kind word has (D1433).
#[derive(Clone, Copy)]
struct Algorithm {
    at: GuestPtr<AlgorithmObject>,
    /// The object's second word ([`object::second_word`]).
    word: u32,
}

impl Algorithm {
    /// The algorithm object `h` names: its tag is read first
    /// ([`object::tag_at`]); a wrong tag, or a block not where the heap puts
    /// objects, is `STATUS_INVALID_HANDLE`.
    fn named(h: HBcryptAlg) -> Result<Algorithm, u32> {
        let at = GuestPtr::<AlgorithmObject>::new(h.wide());
        if tag_at(at.cast()) != tag::ALGORITHM || !h.wide().is_multiple_of(16) {
            return Err(INVALID_HANDLE);
        }
        let o = Algorithm { at, word: second_word(field!(at, AlgorithmObject.head)) };
        o.there().then_some(o).ok_or(INVALID_HANDLE)
    }

    fn head(self) -> GuestPtr<ObjectHead> {
        field!(self.at, AlgorithmObject.head)
    }

    fn flags(self) -> GuestPtr<u32> {
        field!(self.at, AlgorithmObject.flags)
    }

    fn mode(self) -> GuestPtr<u32> {
        field!(self.at, AlgorithmObject.mode)
    }

    fn message_block(self) -> GuestPtr<u32> {
        field!(self.at, AlgorithmObject.message_block)
    }

    fn effective_key(self) -> GuestPtr<u32> {
        field!(self.at, AlgorithmObject.effective_key)
    }

    fn curve(self) -> GuestPtr<u64> {
        field!(self.at, AlgorithmObject.curve)
    }

    /// Is the object still there, and not another one with its handle?
    fn there(self) -> bool {
        object::is_there(self.head(), tag::ALGORITHM, self.word)
    }

    fn state(self) -> Result<State, u32> {
        let [flags, mode, message_block, effective_key] =
            [self.flags(), self.mode(), self.message_block(), self.effective_key()].map(GuestPtr::load);
        let words = [self.word & KIND_BITS, flags, mode, message_block, effective_key];
        let state = pseudo::object_state(tag::ALGORITHM, words, self.curve().load());
        // The words are this object's if it is still there after they were read.
        state.filter(|_| self.there()).ok_or(INVALID_HANDLE)
    }

    fn hold(self) -> Result<Held, u32> {
        Held::take(self.head(), tag::ALGORITHM, self.word)
    }

    /// Set what a property changes. An object that is gone by now has it for
    /// nobody to see, as on Windows (native run A19).
    fn change(self, change: Change) {
        let Ok(_held) = self.hold() else { return };
        match change {
            Change::Mode(m) => self.mode().store(m),
            Change::MessageBlock(v) => {
                self.message_block().store(v);
                self.flags().store(self.flags().load() | state::MESSAGE_BLOCK_SET);
            }
            Change::EffectiveKey(v) => self.effective_key().store(v),
            Change::Curve(c) => self.curve().store(c),
        }
    }

    /// End the object, whose handle names nothing from here on; its block, or
    /// `STATUS_INVALID_HANDLE` if another thread ended it first.
    fn close(self) -> Result<Option<SecretBlock>, u32> {
        self.hold()?.end();
        Ok(SecretBlock::from_raw(self.at.addr(), size_of::<AlgorithmObject>() as u64))
    }
}

const _: () = assert!(cng::tables::ALGS.len() <= KIND_BITS as usize + 1);

/// Any algorithm handle's state and the value its `ProviderHandle` answers.
fn algorithm(h: HBcryptAlg) -> Result<(State, HBcryptAlg), u32> {
    match classify(h) {
        Kind::Null | Kind::Unknown => Err(INVALID_HANDLE),
        Kind::Pseudo(s) => Ok((s, provider_object())),
        Kind::Pointer => Ok((Algorithm::named(h)?.state()?, h)),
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
pub extern "system" fn BCryptOpenAlgorithmProvider(
    out: GuestPtr<HBcryptAlg>,
    alg: GuestPtr<u16>,
    provider: GuestPtr<u16>,
    flags: u32,
) -> u32 {
    if let Err(e) = cngopen::open_args(out.is_null(), alg.is_null()) {
        return e;
    }
    let found = cngopen::find_algorithm(units(alg));
    let opened = Cell::new(None);
    let primitive = || match found.and_then(|a| open_primitive(a, flags)) {
        Ok(o) => {
            opened.set(Some(Opened::Own(o)));
            SUCCESS
        }
        Err(e) => e,
    };
    let status = if !provider.is_null() && cngopen::provider_ok(units(provider)) {
        primitive()
    } else {
        let [name, prov] = config::strings([alg, provider]);
        cng::config::open::open_algorithm(
            &mut config::NtRegistry,
            &mut config::NtLoader { opened: &opened, flags },
            &name.unwrap_or_default(),
            prov.as_deref(),
            found.ok().map(|a| cng::tables::ALGS[a].class),
            primitive,
        )
    };
    // Only now, when the call has nothing else in the heap (D1435).
    if let Some(o) = opened.take() {
        ptr::give(out, o.handle(), || o.close());
    }
    status
}

/// An algorithm that is open, and whose handle the program does not have yet.
enum Opened {
    /// This DLL's own object.
    Own(Algorithm),
    /// A registered provider's, by its wrapper.
    Routed(router::W),
}

impl Opened {
    fn handle(&self) -> HBcryptAlg {
        match self {
            Opened::Own(o) => HBcryptAlg::from_wide(o.at.addr()),
            Opened::Routed(w) => HBcryptAlg::from_wide(w.addr()),
        }
    }

    fn close(&self) {
        match self {
            Opened::Own(o) => drop(o.close()),
            Opened::Routed(w) => {
                let _ = router::close(w, 0);
            }
        }
    }
}

/// Task 35's open through the primitive provider (D574 item 5): the flags,
/// then the object.
fn open_primitive(a: usize, flags: u32) -> Result<Algorithm, u32> {
    cngopen::check_flags(a, flags)?;
    let block = SecretBlock::new_zeroed(size_of::<AlgorithmObject>() as u64).ok_or(NO_MEMORY)?;
    let s = State::open(a, flags);
    let o = Algorithm { at: block.start(), word: numbered(s.alg as u32) };
    field!(o.head(), ObjectHead.word1).store(o.word);
    o.flags().store(s.flags);
    o.mode().store(s.mode);
    o.message_block().store(s.message_block);
    o.effective_key().store(s.effective_key);
    o.curve().store(s.curve);
    // The tag last: the object is a handle only once it is whole.
    field!(o.head(), ObjectHead.tag).store(tag::ALGORITHM);
    // The object's from here on: [`Algorithm::close`] takes it back.
    block.into_raw();
    Ok(o)
}

/// `NTSTATUS BCryptCloseAlgorithmProvider(BCRYPT_ALG_HANDLE hAlgorithm,
/// ULONG dwFlags)` (D574 items 6 and 7): NULL and pseudo-handles are
/// `STATUS_INVALID_HANDLE`; an object's tag is cleared first (so a second
/// close, or one racing it, sees a stale handle), then the object is zeroed
/// and freed ([`Algorithm::close`]). `dwFlags` is ignored (D576 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptCloseAlgorithmProvider(h: HBcryptAlg, flags: u32) -> u32 {
    if let Some(w) = router::of(h) {
        return router::close(&w, flags);
    }
    if let Some(e) = pseudo::close_status(classify(h)) {
        return e;
    }
    match Algorithm::named(h).and_then(Algorithm::close) {
        Ok(block) => {
            drop(block);
            SUCCESS
        }
        Err(e) => e,
    }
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
    h: HBcryptObject,
    name: GuestPtr<u16>,
    output: GuestPtr<u8>,
    cb_output: u32,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let get = Get { name, output: buffer(output, cb_output), result, flags };
    if let Some(w) = router::of(h) {
        return router::get_property(&w, &get);
    }
    // One of this DLL's objects, by its first word; an algorithm's handle
    // may also be a pseudo-handle.
    let tag = if classify(h) == Kind::Pointer { tag_at(GuestPtr::new(h.wide())) } else { 0 };
    match tag {
        tag::HASH => return hash::get_property(HBcryptHash::from_wide(h.wide()), &get),
        tag::KEY => return key::get_property(HBcryptKey::from_wide(h.wide()), &get),
        tag::SECRET => return asym::secret_get_property(HBcryptSecret::from_wide(h.wide()), &get),
        _ => {}
    }
    let (s, provider) = match algorithm(HBcryptAlg::from_wide(h.wide())) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let g = state::get(
        &s,
        provider.wide(),
        units(name),
        name.is_null(),
        result.is_null(),
        output.is_null(),
        cb_output,
        flags,
    );
    get.answer(g.size, g.answer.as_ref(), g.status)
}

/// A property that `BCryptGetProperty` asks for.
struct Get {
    name: GuestPtr<u16>,
    output: GuestSlice<u8>,
    result: GuestPtr<u32>,
    flags: u32,
}

impl Get {
    /// Write the size, if the rules write one, then the answer; the call's
    /// status.
    fn answer(&self, size: Option<u32>, answer: Option<&cng::prop::Answer>, status: u32) -> u32 {
        if let Some(n) = size {
            self.result.write(n);
        }
        if let Some(answer) = answer
            && let Err(e) = write_answer(answer, self.output.ptr())
        {
            return e;
        }
        status
    }
}

/// A property that `BCryptSetProperty` sets.
struct Set {
    name: GuestPtr<u16>,
    input: GuestSlice<u8>,
    flags: u32,
}

impl Set {
    /// The input as a DWORD.
    fn dword(&self) -> u32 {
        self.input.ptr().cast::<u32>().read()
    }

    /// The input as a string.
    fn string(&self) -> impl FnMut(usize) -> u16 {
        units(self.input.ptr().cast())
    }
}

/// Write `answer` to the program's `output`, where the program sees it
/// (the curve and OID lists point into it): built in bcrypt.dll's buffer,
/// then copied out ([`ptr::copy_out`]); `STATUS_NO_MEMORY` if a long one
/// finds no heap.
fn write_answer(answer: &cng::prop::Answer, output: GuestPtr<u8>) -> Result<(), u32> {
    ptr::copy_out(output, answer.size() as usize, |o| answer.write(output.addr(), o))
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
pub extern "system" fn BCryptSetProperty(
    h: HBcryptObject,
    name: GuestPtr<u16>,
    input: GuestPtr<u8>,
    cb_input: u32,
    flags: u32,
) -> u32 {
    let set = Set { name, input: buffer(input, cb_input), flags };
    if let Some(w) = router::of(h) {
        return router::set_property(&w, &set);
    }
    let class = classify(h);
    if let Some(e) = pseudo::set_status(class) {
        return e;
    }
    // One of this DLL's objects, by its first word.
    let tag = if class == Kind::Pointer { tag_at(GuestPtr::new(h.wide())) } else { 0 };
    match tag {
        tag::HASH => return hash::set_property(HBcryptHash::from_wide(h.wide()), &set),
        tag::KEY => return key::set_property(HBcryptKey::from_wide(h.wide()), &set),
        // r1 `agree-secret-handle set=0xc0000008`, `derive-hkdf-secret-* set-hash=0xc0000008`.
        tag::SECRET => return INVALID_HANDLE,
        _ => {}
    }
    let (o, s) = match Algorithm::named(HBcryptAlg::from_wide(h.wide())).and_then(|o| Ok((o, o.state()?))) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if let Err(e) = state::check_args(flags, name.is_null(), input.is_null()) {
        return e;
    }
    if let Err(e) = s.check_set_length(cb_input) {
        return e;
    }
    let change = state::find_property(units(name)).and_then(|p| s.setter(p)).and_then(|setter| match setter {
        Setter::Mode => s.set_mode(set.string()),
        Setter::MessageBlock | Setter::EffectiveKey => s.set_dword(setter, cb_input, || set.dword()),
        Setter::Curve => s.set_curve(cb_input, set.string()),
        Setter::CurveParams => {
            // The longest parameter blob is P-521's 425 bytes; a longer input
            // names no modelled curve.
            if cb_input > 1024 {
                Err(NOT_SUPPORTED)
            } else {
                ptr::probe_read(set.input);
                let mut params = [0u8; 1024];
                let params = &mut params[..cb_input as usize];
                set.input.read_into(params);
                s.set_params(params)
            }
        }
    });
    match change {
        Ok(c) => {
            o.change(c);
            SUCCESS
        }
        Err(e) => e,
    }
}

/// `NTSTATUS BCryptEnumAlgorithms(ULONG dwAlgOperations, ULONG
/// *pAlgCount, BCRYPT_ALGORITHM_IDENTIFIER **ppAlgList, ULONG dwFlags)`
/// (D574 items 3 and 4): one process-heap block, the identifiers then the
/// names; BCryptFreeBuffer frees it.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumAlgorithms(
    mask: u32,
    count: GuestPtr<u32>,
    list: GuestPtr<GuestPtr<AlgorithmIdentifier>>,
    flags: u32,
) -> u32 {
    if let Err(e) = cngopen::enum_check(mask, flags, count.is_null(), list.is_null()) {
        return e;
    }
    let made = algorithm_list(mask);
    made.map(|(block, n)| give_list(block, n, count, list)).err().unwrap_or(SUCCESS)
}

/// The list of `BCryptEnumAlgorithms`, and how many it has.
fn algorithm_list(mask: u32) -> Result<(HeapBlock, u32), u32> {
    // Task 39 (D645 item 8): the algorithms registered providers list.
    let extra = cng::config::open::registered_algorithms(&mut config::NtRegistry, mask);
    let extra: alloc::vec::Vec<(&[u16], u32)> = extra.iter().map(|(n, c)| (n.as_slice(), *c)).collect();
    let size = cngopen::enum_size_with(mask, &extra);
    let p = HeapBlock::new(size as u64).ok_or(NO_MEMORY)?;
    // Built in bcrypt.dll's buffer, then copied into the block.
    let n = ptr::copy_out(p.start(), size, |o| cngopen::enum_write_with(mask, &extra, p.addr(), o))?;
    Ok((p, n))
}

/// Give the program `block`, a list of `n`: the count at `count`, then the block
/// at `list`, which is the program's then and `BCryptFreeBuffer`'s to free.
fn give_list<T>(block: HeapBlock, n: u32, count: GuestPtr<u32>, list: GuestPtr<GuestPtr<T>>) {
    let (block, ()) = ptr::keeping(block, |block| {
        count.write(n);
        list.write(block.start());
    });
    block.into_raw();
}

/// `NTSTATUS BCryptEnumProviders(LPCWSTR pszAlgId, ULONG *pImplCount,
/// BCRYPT_PROVIDER_NAME **ppImplList, ULONG dwFlags)` (D574 items 3 and 4):
/// the primitive provider for any advertised algorithm, named in any case;
/// an unknown one is `STATUS_NOT_FOUND` with the count 0 and the list NULL.
/// Task 39 extends it (D639 item 5): the configuration's providers for the
/// algorithm, in `Default`'s order.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumProviders(
    alg: GuestPtr<u16>,
    count: GuestPtr<u32>,
    list: GuestPtr<GuestPtr<ProviderName>>,
    flags: u32,
) -> u32 {
    if let Err(e) = cngopen::providers_check(alg.is_null(), flags, count.is_null(), list.is_null()) {
        return e;
    }
    let known = cngopen::provider_algorithm(units(alg));
    let name = config::string(alg).unwrap_or_default();
    match provider_list(&name, known) {
        Ok((block, n)) => {
            drop(name);
            give_list(block, n, count, list);
            SUCCESS
        }
        Err(NOT_FOUND) => {
            drop(name);
            count.write(0);
            list.write(GuestPtr::null());
            NOT_FOUND
        }
        Err(e) => e,
    }
}

/// The list of `BCryptEnumProviders` for the algorithm `name`, `known` if it is
/// an advertised one, and how many it has.
fn provider_list(name: &[u16], known: Result<usize, u32>) -> Result<(HeapBlock, u32), u32> {
    // Task 39 (D639 item 5): the providers of Default's resolution, in
    // order, each once; Task 35's answer where it knows nothing.
    let class = known.ok().map(|a| cng::tables::ALGS[a].class);
    if let Some(names) = cng::config::open::enum_names(&mut config::NtRegistry, name, class) {
        let size = size_of::<ProviderName>() * names.len() + names.iter().map(|n| 2 * (n.len() + 1)).sum::<usize>();
        let block = HeapBlock::new(size as u64).ok_or(NO_MEMORY)?;
        // The name pointers, then the names, each stored where it lies.
        let array = block.start::<ProviderName>();
        let mut at = array.add(names.len()).cast::<u16>();
        for (i, n) in names.iter().enumerate() {
            field!(array.add(i), ProviderName.name).write(at.arg());
            for (j, &u) in n.iter().chain(&[0]).enumerate() {
                at.add(j).write(u);
            }
            at = at.add(n.len() + 1);
        }
        return Ok((block, names.len() as u32));
    }
    known?;
    let size = cngopen::providers_size();
    let p = HeapBlock::new(size as u64).ok_or(NO_MEMORY)?;
    // Built in bcrypt.dll's buffer, then copied into the block.
    let n = ptr::copy_out(p.start(), size, |o| cngopen::providers_write(p.addr(), o))?;
    Ok((p, n))
}

/// `VOID BCryptFreeBuffer(PVOID pvBuffer)`: frees an enumeration block on
/// the process heap; NULL does nothing (D574 item 7).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptFreeBuffer(p: GuestPtr<u8>) {
    drop(HeapBlock::from_raw(p.addr()));
}

/// The process's `\Device\CNG` handle, opened at the first use with
/// `SYNCHRONIZE | FILE_READ_DATA`, read and write sharing and synchronous
/// I/O (D574 item 8); a thread that loses the race closes its own.
fn device() -> Result<Handle, u32> {
    /// The process's handle, NULL until the first BCryptGenRandom.
    static DEVICE: Atomic<Handle> = Atomic::zero();
    let h = DEVICE.load();
    if !h.is_null() {
        return Ok(h);
    }
    let mut name = UnicodeString::counted(BuffPtr::of(&CNG_DEVICE), CNG_DEVICE.len());
    let mut oa = ObjectAttributes::new(GuestPtr::of(&mut name).addr(), OBJ_CASE_INSENSITIVE);
    let mut iosb = IoStatusBlock::default();
    let mut opened = Handle::NULL;
    let st = im::NtOpenFile(
        GuestPtr::of(&mut opened),
        SYNCHRONIZE_READ_DATA,
        GuestPtr::of(&mut oa),
        GuestPtr::of(&mut iosb),
        FILE_SHARE_READ_WRITE,
        FILE_SYNCHRONOUS_IO_NONALERT,
    );
    if st != SUCCESS {
        return Err(st);
    }
    match DEVICE.compare_exchange(Handle::NULL, opened) {
        Ok(()) => Ok(opened),
        Err(winner) => {
            im::NtClose(opened);
            Ok(winner)
        }
    }
}

/// Fill `out`, of at most [`random::MAX_REQUEST`] bytes, by one request to
/// the device `dev`.
fn random_request(dev: Handle, out: GuestSlice<u8>) -> u32 {
    let mut iosb = IoStatusBlock::default();
    im::NtDeviceIoControlFile(
        dev,
        Handle::NULL,
        0,
        0,
        GuestPtr::of(&mut iosb),
        random::IOCTL_KSEC_RNG,
        GuestPtr::null(),
        0,
        out.ptr(),
        ptr::cb(out),
    )
}

/// Fill `out`, which the device could not write, by writes of this thread's
/// own. One that faults raises the exception of that write, and the call goes
/// on once a handler has made the memory writable, as `ProcessPrng`'s does
/// (D1420, D1422).
fn random_through(dev: Handle, out: GuestSlice<u8>) -> u32 {
    let mut bytes = [0u8; 1024];
    let mut st = SUCCESS;
    for part in out.chunks(bytes.len()) {
        st = random_request(dev, ptr::slice_of_mut(&mut bytes[..part.len()]));
        if st != SUCCESS {
            break;
        }
        part.copy_from(&bytes[..part.len()]);
    }
    cng::hash::wipe(&mut bytes);
    st
}

/// `NTSTATUS BCryptGenRandom(BCRYPT_ALG_HANDLE hAlgorithm, PUCHAR pbBuffer,
/// ULONG cbBuffer, ULONG dwFlags)` (D571, D574 item 8, D576 item 5, D577): a
/// NULL handle with `BCRYPT_USE_SYSTEM_PREFERRED_RNG` (without it,
/// `STATUS_INVALID_HANDLE` before any other flag check), or an RNG algorithm
/// handle; the bytes come from `\Device\CNG`. An unwritable buffer raises
/// `STATUS_ACCESS_VIOLATION` as an exception, as Windows faults: that of
/// this thread's write ([`random_through`], D1422).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptGenRandom(h: HBcryptAlg, output: GuestPtr<u8>, len: u32, flags: u32) -> u32 {
    if let Err(e) = random::check_flags(h.is_null(), flags) {
        return e;
    }
    if let Some(w) = router::of(h) {
        return router::gen_random(&w, buffer(output, len), flags);
    }
    if !h.is_null() {
        match algorithm(h) {
            Ok((s, _)) => {
                if let Err(e) = random::check_handle(&s) {
                    return e;
                }
            }
            Err(e) => return e,
        }
    }
    match random::check_buffer(output.is_null(), len) {
        Ok(true) => {}
        Ok(false) => return SUCCESS,
        Err(e) => return e,
    }
    let dev = match device() {
        Ok(d) => d,
        Err(e) => return e,
    };
    for (off, n) in random::requests(len) {
        let part = buffer(output.add(off as usize), n);
        let st = match random_request(dev, part) {
            ACCESS_VIOLATION => random_through(dev, part),
            st => st,
        };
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
    let mut oa = ObjectAttributes::new(GuestPtr::of(&mut key_name).addr(), OBJ_CASE_INSENSITIVE);
    let mut key = Handle::NULL;
    if im::NtOpenKey(GuestPtr::of(&mut key), KEY_QUERY_VALUE, GuestPtr::of(&mut oa)) != SUCCESS {
        return 0;
    }
    let key = Owned(key);
    let mut value = UnicodeString::counted(BuffPtr::of(&FIPS_VALUE), FIPS_VALUE.len());
    // KEY_VALUE_PARTIAL_INFORMATION and the data.
    let mut info = [0u8; 32];
    let mut got = 0u32;
    let st = im::NtQueryValueKey(
        key.0,
        GuestPtr::of(&mut value),
        KEY_VALUE_PARTIAL_INFORMATION,
        ptr::start_of_mut(&mut info),
        info.len() as u32,
        GuestPtr::of(&mut got),
    );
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
pub extern "system" fn BCryptGetFipsAlgorithmMode(enabled: GuestPtr<u8>) -> u32 {
    if enabled.is_null() {
        return INVALID_PARAMETER;
    }
    enabled.write(fips_policy());
    SUCCESS
}
