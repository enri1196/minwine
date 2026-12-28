//! The router for third-party providers (M9 Task 39 slices 3 to 3c, D636,
//! D641, D644): an algorithm opened through a registered provider's image,
//! and every object made from it, is a wrapper ([`cng::router::Wrapper`],
//! tag `cRTE`) of the provider's handle; each export that receives
//! one calls the matching entry of the provider's table with the provider's
//! handles (D641 item 3). The logic (layouts, versions, entries, peers,
//! the module table, the object-buffer header, PBKDF2) is
//! [`cng::router`]'s.
//!
//! - The open ([`open`]) runs from `cng::config::open`'s
//!   [`cng::config::open::Loader::route`], after the image was loaded and
//!   its `Get*Interface` export found; the module is kept loaded for the
//!   process from then on (D644 item 4).
//! - A new object: the provider writes its handle to a local; the wrapper
//!   is allocated and handed out after it succeeds ([`make`]). A caller's
//!   object buffer reaches the provider past a 32-byte header; with no
//!   buffer the router allocates one (D644 item 5).
//! - Destroying or closing clears the tag first and puts it back if the
//!   provider fails ([`destroy`]).
//! - No lock is held across a provider call (D641 item 8).

use crate::handle::{HBcryptHash, HBcryptKey, HBcryptSecret, HModule, HProvider, HandleValue, Padding};
use crate::imports::{self as im, SecretBlock};
use crate::key::Args;
use crate::ptr::{self, Entry, GuestPtr, GuestSlice, Pod, args, slice_of, slice_of_mut, start_of};
use crate::{Get, Set, classify, tag_at};
use alloc::boxed::Box;
use alloc::vec::Vec;
use cng::ObjectHead;
use cng::cipher::Dir;
use cng::config::open::Outcome;
use cng::hash::MultiHashOperation;
use cng::kdf::BCryptBufferDesc;
use cng::pseudo;
use cng::router::{self as cr, Forwarder, FunctionTable, Kind, Modules, Op, Peer, Retained, Routed, Stage, Wrapper};
use cng::status::*;
use cng::tag;
use guest_common::field;
use guest_common::sync::SpinLock;

/// The provider modules the process keeps loaded (D644 item 4, D645 item
/// 6).
static MODULES: SpinLock<Modules<64>> = SpinLock::new(Modules::new());

/// `s` (ASCII) as NUL-terminated UTF-16 (`N` is its length plus one).
const fn wz<const N: usize>(s: &str) -> [u16; N] {
    let b = s.as_bytes();
    assert!(b.len() + 1 == N);
    let mut out = [0u16; N];
    let mut i = 0;
    while i < b.len() {
        out[i] = b[i] as u16;
        i += 1;
    }
    out
}

static OBJECT_LENGTH: [u16; 13] = wz("ObjectLength");
/// `BCRYPT_HASH_LENGTH`.
static HASH_LENGTH: [u16; 17] = wz("HashDigestLength");
static MULTI_OBJECT_LENGTH: [u16; 18] = wz("MultiObjectLength");
static IS_KEYED_HASH: [u16; 12] = wz("IsKeyedHash");
static KEY_STRENGTH: [u16; 12] = wz("KeyStrength");
static BLOCK_LENGTH: [u16; 12] = wz("BlockLength");

/// `BCRYPT_CAPI_AES_FLAG`.
const CAPI_AES_FLAG: u32 = 0x10;

/// A wrapper: where it is, its contents, the algorithm wrapper it counts in
/// and its forwarder (its own block stays in memory for
/// [`WrapperPtr::free`]).
#[derive(Clone, Copy)]
pub struct W {
    at: WrapperPtr,
    r: Routed,
    alg: Option<WrapperPtr>,
    fwd: Option<ForwarderPtr>,
}

impl W {
    /// The provider's own handle.
    fn handle(&self) -> HProvider {
        own_handle(&self.r)
    }

    /// The wrapper's address, which is the program's handle but for an object in
    /// the program's buffer.
    pub fn addr(&self) -> u64 {
        self.at.addr()
    }

    /// End an object that was just made and that the program does not have.
    fn undo(&self) {
        let _ = match self.r.kind {
            Kind::Algorithm => close(self, 0),
            Kind::Hash => destroy(self, Op::DestroyHash),
            Kind::Key => destroy(self, Op::DestroyKey),
            Kind::Secret => destroy(self, Op::DestroySecret),
        };
    }
}

/// The provider's handle of `r`.
fn own_handle(r: &Routed) -> HProvider {
    HProvider::from_wide(r.handle)
}

/// A [`Wrapper`], a process-heap block whose address is the program's
/// handle: reached through its fields' addresses with atomics, never through
/// a reference (D688 rule 1); the tag is stored last and cleared first.
#[derive(Clone, Copy)]
struct WrapperPtr(GuestPtr<Wrapper>);

impl WrapperPtr {
    /// The wrapper at `at`, `None` for 0.
    fn at(at: u64) -> Option<WrapperPtr> {
        (at != 0).then(|| WrapperPtr(GuestPtr::new(at)))
    }

    fn addr(self) -> u64 {
        self.0.addr()
    }

    fn tag(self) -> GuestPtr<u32> {
        field!(field!(self.0, Wrapper.head), ObjectHead.tag)
    }

    /// The objects made from an algorithm's wrapper that live, and
    /// [`Wrapper::CLOSED`] (D645 item 4): `f(old)` stored; the old value.
    fn update_children(self, f: impl Fn(u32) -> u32) -> u32 {
        let children = field!(self.0, Wrapper.children);
        loop {
            let old = children.load();
            if children.compare_exchange(old, f(old)) {
                return old;
            }
        }
    }

    /// Take the program's handle away before the provider is asked to
    /// destroy the object: false if another thread did.
    fn unname(self) -> bool {
        self.tag().compare_exchange(tag::ROUTED, 0)
    }

    /// The handle back, for a provider that refused.
    fn name(self) {
        self.tag().store(tag::ROUTED);
    }

    /// The wrapper's contents (its tag checked by the caller).
    fn read(self) -> Option<W> {
        let p = self.0;
        let kind = Kind::of_word(field!(field!(p, Wrapper.head), ObjectHead.word1).load())?;
        let r = Routed {
            kind,
            iface: field!(p, Wrapper.iface).load(),
            version: field!(p, Wrapper.version).load(),
            table: field!(p, Wrapper.table).load(),
            handle: field!(p, Wrapper.handle).load(),
            module: field!(p, Wrapper.module).load(),
            parent: field!(p, Wrapper.parent).load(),
        };
        let alg = WrapperPtr::at(field!(p, Wrapper.alg).load());
        Some(W { at: self, r, alg, fwd: ForwarderPtr::at(field!(p, Wrapper.forward).load()) })
    }

    /// Wipe and free the wrapper and its object block.
    fn free(self) {
        drop(block_back(GuestPtr::new(field!(self.0, Wrapper.block).load())));
        drop(SecretBlock::from_raw(self.addr(), size_of::<Wrapper>() as u64));
    }
}

/// A [`Forwarder`], in the header of a caller's object buffer (D645 item 3),
/// which the program holds as the handle: reached through its fields'
/// addresses, its tag stored last and cleared first.
#[derive(Clone, Copy)]
struct ForwarderPtr(GuestPtr<Forwarder>);

impl ForwarderPtr {
    /// The forwarder at `at`, `None` for 0.
    fn at(at: u64) -> Option<ForwarderPtr> {
        (at != 0).then(|| ForwarderPtr(GuestPtr::new(at)))
    }

    fn tag(self) -> GuestPtr<u32> {
        field!(field!(self.0, Forwarder.head), ObjectHead.tag)
    }

    fn wrapper(self) -> GuestPtr<u64> {
        field!(self.0, Forwarder.wrapper)
    }

    /// Make it name `w`: the wrapper first, the tag last.
    fn name(self, w: WrapperPtr) {
        self.wrapper().store(w.addr());
        self.tag().store(tag::ROUTED_REF);
    }
}

/// The wrapper `h` names, if it is one: a pointer (not NULL or a
/// pseudo-handle) whose first word is the tag, 16-aligned, or a forwarder
/// in a caller's object buffer, 8-aligned, naming one (D645 item 3). The
/// tag is read first, so an unmapped `h` faults as the exports' own reads
/// do.
pub fn of(h: impl HandleValue) -> Option<W> {
    if classify(h) != pseudo::Kind::Pointer {
        return None;
    }
    let h = h.wide();
    match tag_at(GuestPtr::new(h)) {
        tag::ROUTED if h.is_multiple_of(16) => WrapperPtr::at(h)?.read(),
        tag::ROUTED_REF if h.is_multiple_of(8) => {
            let w = WrapperPtr::at(ForwarderPtr::at(h)?.wrapper().load())?;
            (w.addr().is_multiple_of(16) && tag_at(w.0.cast()) == tag::ROUTED).then(|| w.read()).flatten()
        }
        _ => None,
    }
}

/// What an argument naming another object is (D641 item 4, D644 item 6).
fn peer_of(h: HBcryptKey) -> Peer {
    if h.is_null() {
        return Peer::Null;
    }
    match of(h) {
        Some(w) => Peer::Routed(w.r),
        None => Peer::Other(h.wide()),
    }
}

/// The key `h` as `w`'s provider knows it, for its import or export.
fn key_for(w: &W, h: HBcryptKey) -> Result<HProvider, u32> {
    w.r.peer(peer_of(h)).map(HProvider::from_wide)
}

fn entry(r: &Routed, op: Op) -> Result<Entry, u32> {
    r.entry(op, ptr::read_ptr).map(Entry::new)
}

/// Call `op` on `r` with `args` ([`args!`], the provider's handle first).
fn call(r: &Routed, op: Op, args: &[u64]) -> u32 {
    match entry(r, op) {
        Ok(f) => ptr::call(f, args),
        Err(e) => e,
    }
}

/// The provider's algorithm object `r` comes from, as a [`Routed`] of its
/// own: the compositions and a copy with no buffer ask it.
fn algorithm_of(r: &Routed) -> Routed {
    if r.kind == Kind::Algorithm { *r } else { Routed { kind: Kind::Algorithm, handle: r.parent, parent: 0, ..*r } }
}

/// A new wrapper of `r`, its tag last; `None` when the heap is exhausted.
/// [`WrapperPtr::free`] ends it.
fn new_wrapper(
    r: &Routed,
    block: Option<&SecretBlock>,
    alg: Option<WrapperPtr>,
    fwd: Option<ForwarderPtr>,
) -> Option<W> {
    let w = WrapperPtr(GuestPtr::new(SecretBlock::new_zeroed(size_of::<Wrapper>() as u64)?.into_raw()));
    let p = w.0;
    field!(field!(p, Wrapper.head), ObjectHead.word1).store(r.kind as u32);
    field!(p, Wrapper.iface).store(r.iface);
    field!(p, Wrapper.version).store(r.version);
    field!(p, Wrapper.table).store(r.table);
    field!(p, Wrapper.handle).store(r.handle);
    field!(p, Wrapper.module).store(r.module);
    field!(p, Wrapper.parent).store(r.parent);
    field!(p, Wrapper.block).store(block.map_or(0, SecretBlock::addr));
    field!(p, Wrapper.alg).store(alg.map_or(0, WrapperPtr::addr));
    field!(p, Wrapper.forward).store(fwd.map_or(0, |f| f.0.addr()));
    // The tag last: the wrapper is a handle only once it is whole.
    w.name();
    Some(W { at: w, r: *r, alg, fwd })
}

/// The router's object block a wrapper held, taken back to be wiped (it
/// held the provider's object) and freed: the wrapper keeps no length, so
/// the heap's size of the block is wiped.
fn block_back(block: GuestPtr<u8>) -> Option<SecretBlock> {
    if block.is_null() {
        return None;
    }
    let n = im::RtlSizeHeap(guest_common::heap::process_heap(), 0, block.addr());
    SecretBlock::from_raw(block.addr(), if n == usize::MAX as u64 { 0 } else { n })
}

/// The provider's close of algorithm wrapper `at`, whose program handle is
/// gone (D645 item 4), and the wrapper freed.
fn final_close(at: WrapperPtr) {
    if let Some(w) = at.read() {
        let _ = call(&w.r, Op::Close, &args![w.handle(), 0u32]);
    }
    at.free();
}

/// One object of algorithm wrapper `alg` fewer; the last one of a closed
/// algorithm closes it.
fn release(alg: Option<WrapperPtr>) {
    if let Some(alg) = alg
        && cr::close_now_on_release(alg.update_children(|c| c - 1))
    {
        final_close(alg);
    }
}

/// The destroy entry of a new object `r` (when its wrapper cannot be made).
fn undo(r: &Routed) {
    let h = own_handle(r);
    let _ = match r.kind {
        Kind::Algorithm => call(r, Op::Close, &args![h, 0u32]),
        Kind::Hash => call(r, Op::DestroyHash, &args![h]),
        Kind::Key => call(r, Op::DestroyKey, &args![h]),
        Kind::Secret => call(r, Op::DestroySecret, &args![h]),
    };
}

/// The router's own block for an object of `iface` the provider's
/// algorithm `alg` makes, sized by its `ObjectLength` (out=4) or `length`:
/// the provider's part of it, and the block, which must outlive the
/// provider's object.
fn own_block(alg: &Routed, iface: u32, length: Option<u32>) -> Result<(GuestSlice<u8>, SecretBlock), u32> {
    let length = match length {
        Some(n) => n,
        None => dword_property(alg, &OBJECT_LENGTH)?,
    };
    let (size, at, n) = cr::own_block(iface, length).ok_or(NO_MEMORY)?;
    let block = SecretBlock::new_zeroed(u64::from(size)).ok_or(NO_MEMORY)?;
    Ok((ptr::buffer(block.start::<u8>().add(at as usize), n), block))
}

/// The object buffer an entry hands the provider (D644 item 5, D645 items
/// 2 and 5): a caller's buffer past its header; no buffer, the router's own
/// block. The provider's buffer, and the router's block (`None`: none).
fn object_buffer(
    r: &Routed,
    buffer: GuestSlice<u8>,
    length: Option<u32>,
) -> Result<(GuestSlice<u8>, Option<SecretBlock>), u32> {
    if !buffer.is_null() {
        let (b, n) = cr::carve(r.iface, buffer.ptr().addr(), ptr::cb(buffer))?;
        return Ok((ptr::buffer(GuestPtr::new(b), n), None));
    }
    own_block(&algorithm_of(r), r.iface, length).map(|(b, block)| (b, Some(block)))
}

/// An entry that makes an object (D641 item 3, D645 items 3 to 5): the
/// object buffer first (a NULL buffer asks the algorithm's `ObjectLength`,
/// or `length` when given), then the entry, then a NULL `out`
/// (`STATUS_INVALID_PARAMETER`, the provider not called). `buffer` is the
/// caller's object buffer for the entries that take one; `args(local,
/// buffer)` the entry's arguments with the provider's out-pointer `local`
/// and the object buffer it gets. A caller's buffer holds a forwarder to the
/// new wrapper and is the handle.
fn make<H: HandleValue + Pod, const N: usize>(
    w: &W,
    op: Op,
    out: GuestPtr<H>,
    buffer: Option<GuestSlice<u8>>,
    length: Option<u32>,
    args: impl FnOnce(GuestPtr<HProvider>, GuestSlice<u8>) -> [u64; N],
) -> u32 {
    let (theirs, block) = match buffer.map(|b| object_buffer(&w.r, b, length)) {
        Some(Ok(v)) => v,
        Some(Err(e)) => return e,
        None => (ptr::no_buffer(), None),
    };
    let f = match entry(&w.r, op) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if out.is_null() {
        return INVALID_PARAMETER;
    }
    let mut h = HProvider::NULL;
    let args = args(GuestPtr::of(&mut h), theirs);
    // The provider reads the program's memory.
    let (block, st) = ptr::keeping(block, |_| ptr::call(f, &args));
    if st != SUCCESS {
        return st;
    }
    let r = w.r.child(op, h.wide());
    let alg = if w.r.kind == Kind::Algorithm { Some(w.at) } else { w.alg };
    let fwd = buffer.map(|b| b.ptr().addr()).filter(|b| b.is_multiple_of(8)).and_then(ForwarderPtr::at);
    let Some(wrapped) = new_wrapper(&r, block.as_ref(), alg, fwd) else {
        undo(&r);
        // `block` is freed after the provider's object is destroyed.
        return NO_MEMORY;
    };
    // The wrapper's now: `WrapperPtr::free` takes it back.
    if let Some(b) = block {
        b.into_raw();
    }
    if let Some(alg) = alg {
        alg.update_children(|c| c + 1);
    }
    let give = || {
        let handle = match fwd {
            Some(fwd) => {
                fwd.name(wrapped.at);
                fwd.0.addr()
            }
            None => wrapped.addr(),
        };
        out.write(H::from_wide(handle));
    };
    ptr::give_by(give, || wrapped.undo());
    SUCCESS
}

/// A destroying entry (`Destroy*`): the handle gone first, back if the
/// provider fails; on success the forwarder cleared, the wrapper and its
/// block freed, and the object taken from its algorithm's count.
fn destroy(w: &W, op: Op) -> u32 {
    let f = match entry(&w.r, op) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if !w.at.unname() {
        return INVALID_HANDLE;
    }
    let st = ptr::call(f, &args![w.handle()]);
    if st != SUCCESS {
        w.at.name();
        return st;
    }
    if let Some(fwd) = w.fwd {
        fwd.tag().compare_exchange(tag::ROUTED_REF, 0);
    }
    w.at.free();
    release(w.alg);
    SUCCESS
}

// ------------------------------------------------------------ the open

/// [`cr::Provider`] over guest memory and calls.
struct Image;

/// `s` NUL-terminated.
fn z(s: &[u16]) -> Vec<u16> {
    let mut v = s.to_vec();
    v.push(0);
    v
}

impl cr::Provider for Image {
    fn read(&mut self, addr: u64) -> u64 {
        ptr::read_ptr(addr)
    }
    fn get_interface(&mut self, f: u64, iface: u32, provider: &[u16], alg: &[u16]) -> (u32, u64) {
        let (f, p, a) = (Entry::new(f), z(provider), z(alg));
        let mut table = GuestPtr::<FunctionTable>::null();
        let t = GuestPtr::of(&mut table);
        let st = if iface == cng::class::RNG {
            ptr::call(f, &args![start_of(&p), t, 0u32])
        } else {
            ptr::call(f, &args![start_of(&p), start_of(&a), t, 0u32])
        };
        (st, table.addr())
    }
    fn open(&mut self, f: u64, alg: &[u16], flags: u32) -> (u32, u64) {
        let a = z(alg);
        let mut h = HProvider::NULL;
        let st = ptr::call(Entry::new(f), &args![GuestPtr::of(&mut h), start_of(&a), flags]);
        (st, h.wide())
    }
    fn property(&mut self, f: u64, h: u64, name: &str) -> u32 {
        let n: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let mut v = 0u32;
        let mut got = 0u32;
        let (value, result) = (GuestPtr::of(&mut v), GuestPtr::of(&mut got));
        ptr::call(Entry::new(f), &args![HProvider::from_wide(h), start_of(&n), value, 4u32, result, 0u32])
    }
    fn close(&mut self, f: u64, h: u64) {
        ptr::call(Entry::new(f), &args![HProvider::from_wide(h), 0u32]);
    }
}

/// The router's open (D641 item 2, D644 items 2 to 4, D645 items 6 and 7)
/// of `alg` through `Get*Interface` at `f` of `module` (loaded once for
/// this open): its wrapper. A module kept already drops
/// this open's extra loader reference; a new one is kept for the process,
/// unless the open fails before the provider's open is called. A refused
/// open-time property stops an open with no name.
pub fn open(flags: u32, module: HModule, f: Entry, iface: u32, provider: &[u16], alg: &[u16]) -> Result<W, Outcome> {
    let new = match MODULES.with(|m| m.keep(module.wide())) {
        Ok(Retained::New) => true,
        Ok(Retained::Existing) => {
            im::LdrUnloadDll(module);
            false
        }
        Err(e) => {
            im::LdrUnloadDll(module);
            return Err(Outcome::of(e));
        }
    };
    let r = match cr::open(&mut Image, f.addr(), iface, provider, alg, flags) {
        Ok(r) => Routed { module: module.wide(), ..r },
        Err(e) => {
            if new && e.stage == Stage::Table {
                MODULES.with(|m| m.forget(module.wide()));
                im::LdrUnloadDll(module);
            }
            return Err(Outcome { status: e.status, stop: e.stage == Stage::Property });
        }
    };
    new_wrapper(&r, None, None, None).ok_or_else(|| {
        undo(&r);
        Outcome::of(NO_MEMORY)
    })
}

/// A choice of a provider for an unnamed open (D645 item 7), kept for the
/// process and never changed, so it is read without a lock.
struct Choice {
    alg: Vec<u16>,
    provider: Vec<u16>,
    before: Option<&'static Choice>,
}

/// The process's last choice. No memory is taken or freed under this lock: a
/// thread that has the heap may need it (D1433).
static CHOICES: SpinLock<Option<&'static Choice>> = SpinLock::new(None);

/// The choice for `alg`, in any case, among `last` and those before it.
fn choice_for(last: Option<&'static Choice>, alg: &[u16]) -> Option<&'static Choice> {
    core::iter::successors(last, |c| c.before).find(|c| cng::config::same(&c.alg, alg))
}

/// The provider this process chose for `alg`, compared in any case.
pub fn chosen(alg: &[u16]) -> Option<Vec<u16>> {
    let last = CHOICES.with(|last| *last);
    choice_for(last, alg).map(|c| c.provider.clone())
}

/// Record `provider` as this process's choice for `alg`, unless it has one.
pub fn choose(alg: &[u16], provider: &[u16]) {
    let mut choice = Some(Box::new(Choice { alg: alg.to_vec(), provider: provider.to_vec(), before: None }));
    CHOICES.with(|last| {
        if choice_for(*last, alg).is_none()
            && let Some(mut c) = choice.take()
        {
            c.before = *last;
            // The process's from here on.
            *last = Some(Box::leak(c));
        }
    });
}

// ------------------------------------------------------------ the exports

/// `BCryptCloseAlgorithmProvider` (D645 item 4): the program's handle goes
/// at once; the provider's algorithm is closed now when no object made from
/// it lives, else when the last one goes.
pub fn close(w: &W, flags: u32) -> u32 {
    let f = match entry(&w.r, Op::Close) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if !w.at.unname() {
        return INVALID_HANDLE;
    }
    let old = w.at.update_children(|c| c | Wrapper::CLOSED);
    if !cr::close_now_on_close(old) {
        return SUCCESS;
    }
    let st = ptr::call(f, &args![w.handle(), flags]);
    if st != SUCCESS {
        w.at.update_children(|c| c & !Wrapper::CLOSED);
        w.at.name();
        return st;
    }
    w.at.free();
    SUCCESS
}

/// `BCryptGetProperty`: the provider's answer; `ObjectLength` read into a
/// caller's buffer gains the router's overhead (D644 item 5, D645 item 2).
pub fn get_property(w: &W, get: &Get) -> u32 {
    let Get { name, output, result, flags } = *get;
    let st = call(&w.r, Op::GetProperty, &args![w.handle(), name, output.ptr(), ptr::cb(output), result, flags]);
    // The first DWORD of either answer: a length, or cbPerObject.
    let length = output.ptr().cast::<u32>();
    if st == SUCCESS && !output.is_null() && output.len() >= 4 && !name.is_null() && is_named(name, &OBJECT_LENGTH) {
        length.write(cr::caller_object_length(w.r.iface, length.read()));
    }
    // D647 item 1: `MultiObjectLength`'s cbPerObject gains the overhead.
    if st == SUCCESS
        && !output.is_null()
        && output.len() >= 8
        && !name.is_null()
        && is_named(name, &MULTI_OBJECT_LENGTH)
    {
        length.write(cr::caller_multi_length(length.read()));
    }
    st
}

/// Is the NUL-terminated string at `name` exactly `want` (NUL-terminated)?
fn is_named(name: GuestPtr<u16>, want: &[u16]) -> bool {
    want.iter().enumerate().all(|(i, &u)| name.add(i).read() == u)
}

pub fn set_property(w: &W, set: &Set) -> u32 {
    let (input, flags) = (set.input, set.flags);
    call(&w.r, Op::SetProperty, &args![w.handle(), set.name, input.ptr(), ptr::cb(input), flags])
}

pub fn create_hash(
    w: &W,
    out: GuestPtr<HBcryptHash>,
    buffer: GuestSlice<u8>,
    secret: GuestSlice<u8>,
    flags: u32,
) -> u32 {
    make(w, Op::CreateHash, out, Some(buffer), None, |o, b| {
        args![w.handle(), o, b.ptr(), ptr::cb(b), secret.ptr(), ptr::cb(secret), flags]
    })
}

/// `BCryptCreateMultiHash` (D645 item 5): `MultiObjectLength` (an 8-byte
/// `BCRYPT_MULTI_OBJECT_LENGTH_STRUCT`) first, its refusal the status (r3
/// `hash-multi-plain-create`); past it the router's block for no buffer
/// holds `cbPerObject + n × cbPerElement` (to check).
pub fn create_multi_hash(
    w: &W,
    out: GuestPtr<HBcryptHash>,
    n: u32,
    buffer: GuestSlice<u8>,
    secret: GuestSlice<u8>,
    flags: u32,
) -> u32 {
    // With a caller's buffer nothing is asked (D647 item 1: r4
    // `multi-create-objlen`, `-multilen`); without, MultiObjectLength sizes
    // the router's block (r4 `multi-create-null … obj=ext/102`).
    let length = if !buffer.is_null() {
        None
    } else {
        let mut m = [0u32; 2];
        let mut got = 0u32;
        let (value, result) = (GuestPtr::of(&mut m), GuestPtr::of(&mut got));
        let st =
            call(&w.r, Op::GetProperty, &args![w.handle(), start_of(&MULTI_OBJECT_LENGTH), value, 8u32, result, 0u32]);
        if st != SUCCESS {
            return st;
        }
        let Some(length) = cr::multi_length(m[0], m[1], n) else { return INVALID_PARAMETER };
        Some(length)
    };
    make(w, Op::CreateMultiHash, out, Some(buffer), length, |o, b| {
        args![w.handle(), o, n, b.ptr(), ptr::cb(b), secret.ptr(), ptr::cb(secret), flags]
    })
}

pub fn hash_data(w: &W, input: GuestSlice<u8>, flags: u32) -> u32 {
    call(&w.r, Op::HashData, &args![w.handle(), input.ptr(), ptr::cb(input), flags])
}

pub fn finish_hash(w: &W, out: GuestSlice<u8>, flags: u32) -> u32 {
    call(&w.r, Op::FinishHash, &args![w.handle(), out.ptr(), ptr::cb(out), flags])
}

pub fn duplicate_hash(w: &W, out: GuestPtr<HBcryptHash>, buffer: GuestSlice<u8>, flags: u32) -> u32 {
    make(w, Op::DuplicateHash, out, Some(buffer), None, |o, b| args![w.handle(), o, b.ptr(), ptr::cb(b), flags])
}

pub fn destroy_hash(w: &W) -> u32 {
    destroy(w, Op::DestroyHash)
}

pub fn process_multi(w: &W, op_type: u32, ops: GuestPtr<MultiHashOperation>, cb: u32, flags: u32) -> u32 {
    call(&w.r, Op::ProcessMultiOperations, &args![w.handle(), op_type, ops, cb, flags])
}

pub fn generate_symmetric_key(
    w: &W,
    out: GuestPtr<HBcryptKey>,
    buffer: GuestSlice<u8>,
    secret: GuestSlice<u8>,
    flags: u32,
) -> u32 {
    make(w, Op::GenerateKey, out, Some(buffer), None, |o, b| {
        args![w.handle(), o, b.ptr(), ptr::cb(b), secret.ptr(), ptr::cb(secret), flags]
    })
}

pub fn import_key(
    w: &W,
    import_key: HBcryptKey,
    blob: GuestPtr<u16>,
    out: GuestPtr<HBcryptKey>,
    buffer: GuestSlice<u8>,
    input: GuestSlice<u8>,
    flags: u32,
) -> u32 {
    if let Err(e) = entry(&w.r, Op::ImportKey) {
        return e;
    }
    let kek = match key_for(w, import_key) {
        Ok(k) => k,
        Err(e) => return e,
    };
    make(w, Op::ImportKey, out, Some(buffer), None, |o, b| {
        args![w.handle(), kek, blob, o, b.ptr(), ptr::cb(b), input.ptr(), ptr::cb(input), flags]
    })
}

pub fn export_key(
    w: &W,
    export_key: HBcryptKey,
    blob: GuestPtr<u16>,
    output: GuestSlice<u8>,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let f = match entry(&w.r, Op::ExportKey) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let kek = match key_for(w, export_key) {
        Ok(k) => k,
        Err(e) => return e,
    };
    ptr::call(f, &args![w.handle(), kek, blob, output.ptr(), ptr::cb(output), result, flags])
}

/// A routed key given as the export or import key of a primitive key
/// (D645 item 5): 26100 asks its `BlockLength` before refusing it (r3
/// `mix-aes-export-toy`).
pub fn ask_block_length(w: &W) {
    let _ = dword_property(&w.r, &BLOCK_LENGTH);
}

pub fn duplicate_key(w: &W, out: GuestPtr<HBcryptKey>, buffer: GuestSlice<u8>, flags: u32) -> u32 {
    make(w, Op::DuplicateKey, out, Some(buffer), None, |o, b| args![w.handle(), o, b.ptr(), ptr::cb(b), flags])
}

pub fn destroy_key(w: &W) -> u32 {
    destroy(w, Op::DestroyKey)
}

/// `BCryptEncrypt` or `BCryptDecrypt`: ten arguments, the key first.
pub fn crypt(w: &W, dir: Dir, a: &Args) -> u32 {
    let op = if dir == Dir::Decrypt { Op::Decrypt } else { Op::Encrypt };
    let Args { input, padding, iv, output, result, flags } = *a;
    let args = args![
        w.handle(),
        input.ptr(),
        ptr::cb(input),
        padding,
        iv.ptr(),
        ptr::cb(iv),
        output.ptr(),
        ptr::cb(output),
        result,
        flags,
    ];
    call(&w.r, op, &args)
}

pub fn generate_key_pair(w: &W, out: GuestPtr<HBcryptKey>, length: u32, flags: u32) -> u32 {
    make(w, Op::GenerateKeyPair, out, None, None, |o, _| args![w.handle(), o, length, flags])
}

pub fn finalize_key_pair(w: &W, flags: u32) -> u32 {
    call(&w.r, Op::FinalizeKeyPair, &args![w.handle(), flags])
}

pub fn import_key_pair(
    w: &W,
    import_key: HBcryptKey,
    blob: GuestPtr<u16>,
    out: GuestPtr<HBcryptKey>,
    input: GuestSlice<u8>,
    flags: u32,
) -> u32 {
    if let Err(e) = entry(&w.r, Op::ImportKeyPair) {
        return e;
    }
    let kek = match key_for(w, import_key) {
        Ok(k) => k,
        Err(e) => return e,
    };
    make(w, Op::ImportKeyPair, out, None, None, |o, _| {
        args![w.handle(), kek, blob, o, input.ptr(), ptr::cb(input), flags]
    })
}

/// `BCryptSignHash`.
/// An asymmetric encryption table's key asks its `KeyStrength` first,
/// whose refusal is the status (D645 item 5). Past an answer (D647 item 3:
/// router probe r4 `asymsign-sign8`, `-sign16`): a size query (no output)
/// goes to the table's `SignHash` entry; a signature into a buffer answers
/// `STATUS_INVALID_PARAMETER` without calling the provider, with no padding
/// information and flags 0 (other paddings and flags are to check).
pub fn sign_hash(
    w: &W,
    padding: GuestPtr<Padding>,
    input: GuestSlice<u8>,
    output: GuestSlice<u8>,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    if w.r.iface == cng::class::ASYMMETRIC_ENCRYPTION && w.r.kind == Kind::Key {
        if let Err(e) = dword_property(&w.r, &KEY_STRENGTH) {
            return e;
        }
        if !output.is_null() {
            return INVALID_PARAMETER;
        }
    }
    let args = args![w.handle(), padding, input.ptr(), ptr::cb(input), output.ptr(), ptr::cb(output), result, flags];
    call(&w.r, Op::SignHash, &args)
}

/// `BCryptVerifySignature`. An
/// asymmetric encryption table's key encrypts the signature (no padding,
/// an output of the signature's length) and compares it with the hash:
/// `STATUS_INVALID_PARAMETER` when it differs (D645 item 5: r3
/// `asym-verify st=0xc000000d`, `Encrypt k=#2 in=8 … out=8`).
pub fn verify_signature(
    w: &W,
    padding: GuestPtr<Padding>,
    hash: GuestSlice<u8>,
    sig: GuestSlice<u8>,
    flags: u32,
) -> u32 {
    if w.r.iface == cng::class::ASYMMETRIC_ENCRYPTION && w.r.kind == Kind::Key {
        let buf = match ptr::zeros(sig.len()) {
            Ok(b) => b,
            Err(e) => return e,
        };
        let mut res = 0u32;
        let result = GuestPtr::of(&mut res);
        let (_, st) = ptr::keeping(buf, |buf| {
            let (padding, iv, output) = (GuestPtr::null(), ptr::no_buffer(), slice_of_mut(buf));
            crypt(w, Dir::Encrypt, &Args { input: sig, padding, iv, output, result, flags: 0 })
        });
        if st != SUCCESS {
            return st;
        }
        // r4 answers STATUS_INVALID_PARAMETER even where the result equals
        // the hash (D647 item 3: `asymsign-verify8-computed`): with no
        // padding information and flags 0 no signature of r4 verifies.
        return INVALID_PARAMETER;
    }
    let args = args![w.handle(), padding, hash.ptr(), ptr::cb(hash), sig.ptr(), ptr::cb(sig), flags];
    call(&w.r, Op::VerifySignature, &args)
}

pub fn secret_agreement(w: &W, public: HBcryptKey, out: GuestPtr<HBcryptSecret>, flags: u32) -> u32 {
    // The public key unwrapped within the table, else as given (D644 item
    // 6).
    let p = HProvider::from_wide(w.r.public(peer_of(public), public.wide()));
    make(w, Op::SecretAgreement, out, None, None, |o, _| args![w.handle(), p, o, flags])
}

/// `BCryptDeriveKey`.
pub fn derive_key(
    w: &W,
    kdf: GuestPtr<u16>,
    list: GuestPtr<BCryptBufferDesc>,
    output: GuestSlice<u8>,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    call(&w.r, Op::DeriveKey, &args![w.handle(), kdf, list, output.ptr(), ptr::cb(output), result, flags])
}

pub fn destroy_secret(w: &W) -> u32 {
    destroy(w, Op::DestroySecret)
}

pub fn gen_random(w: &W, output: GuestSlice<u8>, flags: u32) -> u32 {
    call(&w.r, Op::GenRandom, &args![w.handle(), output.ptr(), ptr::cb(output), flags])
}

pub fn key_derivation(
    w: &W,
    list: GuestPtr<BCryptBufferDesc>,
    out: GuestSlice<u8>,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    call(&w.r, Op::KeyDerivation, &args![w.handle(), list, out.ptr(), ptr::cb(out), result, flags])
}

// ------------------------------------------------------------ compositions

/// A DWORD property of the provider's object `r` (its own handle), out=4.
fn dword_property(r: &Routed, name: &[u16]) -> Result<u32, u32> {
    let mut v = 0u32;
    let mut got = 0u32;
    let (value, result) = (GuestPtr::of(&mut v), GuestPtr::of(&mut got));
    let st = call(r, Op::GetProperty, &args![own_handle(r), start_of(name), value, 4u32, result, 0u32]);
    if st != SUCCESS { Err(st) } else { Ok(v) }
}

/// A hash the router makes on a provider's algorithm for itself, in its own
/// block, which is wiped and freed after the hash is destroyed.
struct OwnHash {
    hash: Routed,
    _block: SecretBlock,
}

impl Drop for OwnHash {
    fn drop(&mut self) {
        let _ = call(&self.hash, Op::DestroyHash, &args![own_handle(&self.hash)]);
    }
}

/// The router's own hash on `alg`, keyed with `secret` (D645 item 5:
/// `ObjectLength`, then `CreateHash … obj=ext/…`).
fn own_hash(alg: &Routed, secret: GuestSlice<u8>) -> Result<OwnHash, u32> {
    let (b, block) = own_block(alg, alg.iface, None)?;
    let (block, hash) = ptr::keeping(block, |_| new_hash(alg, b, secret));
    Ok(OwnHash { hash: hash?, _block: block })
}

/// `CreateHash` on the provider's algorithm `alg`, keyed with `secret`, in
/// `buffer`.
fn new_hash(alg: &Routed, buffer: GuestSlice<u8>, secret: GuestSlice<u8>) -> Result<Routed, u32> {
    let mut h = HProvider::NULL;
    let o = GuestPtr::of(&mut h);
    let args = args![own_handle(alg), o, buffer.ptr(), ptr::cb(buffer), secret.ptr(), ptr::cb(secret), 0u32];
    match call(alg, Op::CreateHash, &args) {
        SUCCESS => Ok(alg.child(Op::CreateHash, h.wide())),
        e => Err(e),
    }
}

/// `HashData` of each part of `parts`, then `FinishHash` into `out`.
fn feed(hash: &Routed, parts: &[GuestSlice<u8>], out: GuestSlice<u8>) -> u32 {
    let h = own_handle(hash);
    for p in parts {
        let st = call(hash, Op::HashData, &args![h, p.ptr(), ptr::cb(*p), 0u32]);
        if st != SUCCESS {
            return st;
        }
    }
    call(hash, Op::FinishHash, &args![h, out.ptr(), ptr::cb(out), 0u32])
}

/// One hash over `parts` into `out` (the router's own hash, destroyed
/// after); the first failure.
fn hash_once(alg: &Routed, secret: GuestSlice<u8>, parts: &[GuestSlice<u8>], out: GuestSlice<u8>) -> u32 {
    match own_hash(alg, secret) {
        Ok(own) => ptr::keeping(own, |own| feed(&own.hash, parts, out)).1,
        Err(e) => e,
    }
}

/// `BCryptHash` on a routed algorithm handle (D645 item 5: r3
/// `hash-oneshot`).
pub fn hash(w: &W, secret: GuestSlice<u8>, input: GuestSlice<u8>, out: GuestSlice<u8>) -> u32 {
    if let Err(e) = entry(&w.r, Op::CreateHash) {
        return e;
    }
    hash_once(&w.r, secret, &[input], out)
}

/// `BCryptDeriveKeyPBKDF2` with a routed algorithm handle (D645 item 5),
/// after the export's own argument checks: `IsKeyedHash` first, whose
/// refusal or zero is `STATUS_INVALID_HANDLE` (r3 `hash-pbkdf2
/// st=0xc0000008`); past it RFC 8018's PBKDF2, each PRF call a hash keyed
/// with the password in the router's own block, the block
/// `HashDigestLength` bytes (to check).
pub fn pbkdf2(w: &W, password: GuestSlice<u8>, salt: GuestSlice<u8>, rounds: u64, out: GuestSlice<u8>) -> u32 {
    if w.r.kind != Kind::Algorithm {
        return INVALID_HANDLE;
    }
    match dword_property(&w.r, &IS_KEYED_HASH) {
        Ok(v) if v != 0 => {}
        _ => return INVALID_HANDLE,
    }
    let hlen = match dword_property(&w.r, &HASH_LENGTH) {
        Ok(n) => n as usize,
        Err(e) => return e,
    };
    // One ObjectLength and one block for every PRF hash (D647 item 2).
    let length = match dword_property(&w.r, &OBJECT_LENGTH) {
        Ok(n) => n,
        Err(e) => return e,
    };
    let Some(n) = length.checked_add(cr::PBKDF2_EXTRA) else { return NO_MEMORY };
    ptr::probe_read(password);
    ptr::probe_read(salt);
    ptr::probe_write(out);
    let ([pw, s], mut buf) = match ptr::copies([password, salt]).and_then(|texts| Ok((texts, ptr::zeros(out.len())?))) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let Some(own) = SecretBlock::new_zeroed(u64::from(n)) else { return NO_MEMORY };
    let block = ptr::buffer(own.start(), n);
    // An empty password stays the program's: NULL is none.
    let password = if pw.is_empty() { password } else { slice_of(&pw) };
    let r = cr::pbkdf2(hlen, &s, rounds, &mut buf, |parts, o| {
        let p: Vec<GuestSlice<u8>> = parts.iter().map(|x| slice_of(x)).collect();
        let hash = new_hash(&w.r, block, password)?;
        let st = feed(&hash, &p, slice_of_mut(o));
        let _ = call(&hash, Op::DestroyHash, &args![own_handle(&hash)]);
        if st == SUCCESS { Ok(()) } else { Err(st) }
    });
    drop((own, pw, s));
    if r.is_ok() {
        ptr::write_secret(out.ptr(), buf);
    }
    r.err().unwrap_or(SUCCESS)
}

/// `BCryptDeriveKeyCapi` on a routed hash (D645 item 5: r3 `hash-capi`):
/// the hash's `HashDigestLength`, its `FinishHash`, then, when
/// CryptDeriveKey's expansion applies (a provider's hash is not SHA-2;
/// `aes` from `BCRYPT_CAPI_AES_FLAG` or an AES target), two hashes of the
/// pads on its algorithm in the router's own blocks, both destroyed after
/// both are finished.
pub fn derive_key_capi(w: &W, aes: bool, out: GuestSlice<u8>, flags: u32) -> u32 {
    if w.r.kind != Kind::Hash {
        return INVALID_HANDLE;
    }
    if out.is_null() || out.is_empty() || flags & !CAPI_AES_FLAG != 0 {
        return INVALID_PARAMETER;
    }
    let k = match dword_property(&w.r, &HASH_LENGTH) {
        Ok(k) if (1..=64).contains(&k) => k as usize,
        Ok(_) => return INVALID_PARAMETER,
        Err(e) => return e,
    };
    let n = out.len();
    if n > 2 * k {
        return INVALID_PARAMETER;
    }
    let mut v = [0u8; 64];
    let st = finish_hash(w, slice_of_mut(&mut v[..k]), 0);
    if st != SUCCESS {
        return st;
    }
    let mut x = [0u8; 128];
    if !cng::kdf::capi_expands(None, k, n, aes || flags & CAPI_AES_FLAG != 0) {
        x[..n].copy_from_slice(&v[..n]);
    } else {
        let alg = algorithm_of(&w.r);
        let mut b1 = [0x36u8; 64];
        let mut b2 = [0x5Cu8; 64];
        for i in 0..k {
            b1[i] ^= v[i];
            b2[i] ^= v[i];
        }
        let no_secret = ptr::no_buffer();
        let h1 = match own_hash(&alg, no_secret) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let mut st = feed(&h1.hash, &[slice_of(&b1)], slice_of_mut(&mut x[..k]));
        let mut second = None;
        if st == SUCCESS {
            match own_hash(&alg, no_secret) {
                Ok(h2) => {
                    st = feed(&h2.hash, &[slice_of(&b2)], slice_of_mut(&mut x[k..2 * k]));
                    second = Some(h2);
                }
                Err(e) => st = e,
            }
        }
        drop(h1);
        drop(second);
        cng::hash::wipe(&mut b1);
        cng::hash::wipe(&mut b2);
        if st != SUCCESS {
            return st;
        }
    }
    out.copy_from(&x[..n]);
    cng::hash::wipe(&mut v);
    cng::hash::wipe(&mut x);
    SUCCESS
}
