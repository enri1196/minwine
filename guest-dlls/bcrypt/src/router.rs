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

use crate::imports::{self as im, SecretBlock};
use crate::ptr;
use crate::tag_at;
use alloc::vec::Vec;
use cng::ObjectHead;
use cng::config::open::Outcome;
use cng::pseudo::{self, Kind as Handle};
use cng::router::{self as cr, Forwarder, Kind, Modules, Op, Peer, Retained, Routed, Stage, Wrapper};
use cng::status::*;
use cng::tag;
use guest_common::field;
use guest_common::sync::SpinLock;
use ptr::GuestPtr;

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

/// A wrapper: its address, contents, the algorithm wrapper it counts in and
/// its forwarder (its own block stays in memory for [`free_wrapper`]).
#[derive(Clone, Copy)]
pub struct W {
    at: u64,
    r: Routed,
    alg: u64,
    fwd: u64,
}

/// The [`Wrapper`] at `at`, a process-heap block whose address is the
/// program's handle: reached through its fields' addresses with atomics,
/// never through a reference (D688 rule 1); the tag is stored last and
/// cleared first.
fn wrapper(at: u64) -> GuestPtr<Wrapper> {
    GuestPtr::new(at)
}

/// The tag of the wrapper at `at`.
fn wrapper_tag(at: u64) -> GuestPtr<u32> {
    field!(field!(wrapper(at), Wrapper.head), ObjectHead.tag)
}

/// The `children` word of the wrapper at `at` (D645 item 4).
fn children(at: u64) -> GuestPtr<u32> {
    field!(wrapper(at), Wrapper.children)
}

/// The [`Forwarder`] at `at`, in the header of a caller's object buffer
/// (D645 item 3), which the program holds as the handle: reached through
/// its fields' addresses, its tag stored last and cleared first.
fn forwarder(at: u64) -> GuestPtr<Forwarder> {
    GuestPtr::new(at)
}

/// The tag of the forwarder at `at`.
fn forwarder_tag(at: u64) -> GuestPtr<u32> {
    field!(field!(forwarder(at), Forwarder.head), ObjectHead.tag)
}

/// The wrapper at `at` (its tag checked by the caller).
fn read_wrapper(at: u64) -> Option<W> {
    let p = wrapper(at);
    let kind = Kind::of_word(ptr::load_u32(field!(field!(p, Wrapper.head), ObjectHead.word1).addr()))?;
    let r = Routed {
        kind,
        iface: ptr::load_u32(field!(p, Wrapper.iface).addr()),
        version: ptr::load_u32(field!(p, Wrapper.version).addr()),
        table: ptr::load_u64(field!(p, Wrapper.table).addr()),
        handle: ptr::load_u64(field!(p, Wrapper.handle).addr()),
        module: ptr::load_u64(field!(p, Wrapper.module).addr()),
        parent: ptr::load_u64(field!(p, Wrapper.parent).addr()),
    };
    let alg = ptr::load_u64(field!(p, Wrapper.alg).addr());
    Some(W { at, r, alg, fwd: ptr::load_u64(field!(p, Wrapper.forward).addr()) })
}

/// The wrapper `h` names, if it is one: a pointer (not NULL or a
/// pseudo-handle) whose first word is the tag, 16-aligned, or a forwarder
/// in a caller's object buffer, 8-aligned, naming one (D645 item 3). The
/// tag is read first, so an unmapped `h` faults as the exports' own reads
/// do.
pub fn of(h: u64) -> Option<W> {
    if pseudo::classify(h) != Handle::Pointer {
        return None;
    }
    match tag_at(h) {
        tag::ROUTED if h.is_multiple_of(16) => read_wrapper(h),
        tag::ROUTED_REF if h.is_multiple_of(8) => {
            let at = ptr::load_u64(field!(forwarder(h), Forwarder.wrapper).addr());
            (at != 0 && at.is_multiple_of(16) && tag_at(at) == tag::ROUTED).then(|| read_wrapper(at)).flatten()
        }
        _ => None,
    }
}

/// What an argument naming another object is (D641 item 4, D644 item 6).
fn peer_of(h: u64) -> Peer {
    if h == 0 {
        return Peer::Null;
    }
    match of(h) {
        Some(w) => Peer::Routed(w.r),
        None => Peer::Other(h),
    }
}

fn entry(r: &Routed, op: Op) -> Result<u64, u32> {
    r.entry(op, ptr::read_u64)
}

/// Call `op` on `r` with `args` (the provider's handle first).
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

/// `f(old)` stored atomically at `at`; the old value.
fn update_u32(at: GuestPtr<u32>, f: impl Fn(u32) -> u32) -> u32 {
    let at = at.addr();
    loop {
        let old = ptr::load_u32(at);
        if ptr::cas_u32(at, old, f(old)) {
            return old;
        }
    }
}

/// A new wrapper of `r`, its tag last; `None` when the heap is exhausted.
/// Its handle goes to the program with `into_raw`, and [`free_wrapper`]
/// takes it back.
fn new_wrapper(r: &Routed, block: u64, alg: u64, fwd: u64) -> Option<SecretBlock> {
    let w = SecretBlock::new_zeroed(size_of::<Wrapper>() as u64)?;
    let p = wrapper(w.addr());
    ptr::store_u32(field!(field!(p, Wrapper.head), ObjectHead.word1).addr(), r.kind as u32);
    ptr::store_u32(field!(p, Wrapper.iface).addr(), r.iface);
    ptr::store_u32(field!(p, Wrapper.version).addr(), r.version);
    ptr::store_u64(field!(p, Wrapper.table).addr(), r.table);
    ptr::store_u64(field!(p, Wrapper.handle).addr(), r.handle);
    ptr::store_u64(field!(p, Wrapper.module).addr(), r.module);
    ptr::store_u64(field!(p, Wrapper.parent).addr(), r.parent);
    ptr::store_u64(field!(p, Wrapper.block).addr(), block);
    ptr::store_u64(field!(p, Wrapper.alg).addr(), alg);
    ptr::store_u64(field!(p, Wrapper.forward).addr(), fwd);
    // The tag last: the wrapper is a handle only once it is whole.
    ptr::store_u32(wrapper_tag(w.addr()).addr(), tag::ROUTED);
    Some(w)
}

/// The router's object block a wrapper held, taken back to be wiped (it
/// held the provider's object) and freed: the wrapper keeps no length, so
/// the heap's size of the block is wiped.
fn block_back(block: u64) -> Option<SecretBlock> {
    if block == 0 {
        return None;
    }
    let n = im::RtlSizeHeap(guest_common::heap::process_heap(), 0, block);
    SecretBlock::from_raw(block, if n == u64::MAX { 0 } else { n })
}

/// Wipe and free the wrapper at `at` and its object block.
fn free_wrapper(at: u64) {
    drop(block_back(ptr::load_u64(field!(wrapper(at), Wrapper.block).addr())));
    drop(SecretBlock::from_raw(at, size_of::<Wrapper>() as u64));
}

/// The provider's close of the algorithm wrapper at `at`, whose program
/// handle is gone (D645 item 4), and the wrapper freed.
fn final_close(at: u64) {
    if let Some(w) = read_wrapper(at) {
        let _ = call(&w.r, Op::Close, &[w.r.handle, 0]);
    }
    free_wrapper(at);
}

/// One object of the algorithm wrapper at `alg` fewer; the last one of a
/// closed algorithm closes it.
fn release(alg: u64) {
    if alg != 0 && cr::close_now_on_release(update_u32(children(alg), |c| c - 1)) {
        final_close(alg);
    }
}

/// The destroy entry of a new object `r` (when its wrapper cannot be made).
fn undo(r: &Routed) {
    let op = match r.kind {
        Kind::Algorithm => Op::Close,
        Kind::Hash => Op::DestroyHash,
        Kind::Key => Op::DestroyKey,
        Kind::Secret => Op::DestroySecret,
    };
    let args: &[u64] = if op == Op::Close { &[r.handle, 0] } else { &[r.handle] };
    let _ = call(r, op, args);
}

/// The router's own block for an object of `iface` the provider's
/// algorithm `alg` makes, sized by its `ObjectLength` (out=4) or `length`:
/// the provider's buffer and length, and the block, which must outlive the
/// provider's object.
fn own_block(alg: &Routed, iface: u32, length: Option<u32>) -> Result<(u64, u32, SecretBlock), u32> {
    let length = match length {
        Some(n) => n,
        None => dword_property(alg, &OBJECT_LENGTH)?,
    };
    let (size, at, n) = cr::own_block(iface, length).ok_or(NO_MEMORY)?;
    let block = SecretBlock::new_zeroed(u64::from(size)).ok_or(NO_MEMORY)?;
    Ok((block.addr() + u64::from(at), n, block))
}

/// The object buffer an entry hands the provider (D644 item 5, D645 items
/// 2 and 5): a caller's buffer past its header; no buffer, the router's own
/// block. The provider's buffer and length, and the router's block (`None`:
/// none).
fn object_buffer(
    r: &Routed,
    buffer: u64,
    cb: u32,
    length: Option<u32>,
) -> Result<(u64, u32, Option<SecretBlock>), u32> {
    if buffer != 0 {
        let (b, n) = cr::carve(r.iface, buffer, cb)?;
        return Ok((b, n, None));
    }
    own_block(&algorithm_of(r), r.iface, length).map(|(b, n, block)| (b, n, Some(block)))
}

/// An entry that makes an object (D641 item 3, D645 items 3 to 5): the
/// object buffer first (a NULL buffer asks the algorithm's `ObjectLength`,
/// or `length` when given), then the entry, then a NULL `out`
/// (`STATUS_INVALID_PARAMETER`, the provider not called). `buffer` is the
/// caller's object buffer and length for the entries that take one;
/// `args(local, buffer, length)` the entry's arguments with the provider's
/// out-pointer `local` and the object buffer it gets. A caller's buffer
/// holds a forwarder to the new wrapper and is the handle.
fn make(
    w: &W,
    op: Op,
    out: u64,
    buffer: Option<(u64, u32)>,
    length: Option<u32>,
    args: impl FnOnce(u64, u64, u32) -> Vec<u64>,
) -> u32 {
    let (b, n, block) = match buffer {
        Some((buffer, cb)) => match object_buffer(&w.r, buffer, cb, length) {
            Ok(v) => v,
            Err(e) => return e,
        },
        None => (0, 0, None),
    };
    let f = match entry(&w.r, op) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if out == 0 {
        return INVALID_PARAMETER;
    }
    let mut h = 0u64;
    let st = ptr::call(f, &args(ptr::addr_of(&mut h), b, n));
    if st != SUCCESS {
        return st;
    }
    let r = w.r.child(op, h);
    let alg = if w.r.kind == Kind::Algorithm { w.at } else { w.alg };
    let fwd = match buffer {
        Some((caller, _)) if caller != 0 && caller.is_multiple_of(8) => caller,
        _ => 0,
    };
    let Some(wrapped) = new_wrapper(&r, block.as_ref().map_or(0, SecretBlock::addr), alg, fwd) else {
        undo(&r);
        // `block` is freed after the provider's object is destroyed.
        return NO_MEMORY;
    };
    // The wrapper's now, and the wrapper the program's handle's:
    // `free_wrapper` takes both back.
    if let Some(b) = block {
        b.into_raw();
    }
    let p = wrapped.into_raw();
    update_u32(children(alg), |c| c + 1);
    let handle = if fwd != 0 {
        // The wrapper first, the tag last.
        ptr::store_u64(field!(forwarder(fwd), Forwarder.wrapper).addr(), p);
        ptr::store_u32(forwarder_tag(fwd).addr(), tag::ROUTED_REF);
        fwd
    } else {
        p
    };
    ptr::write_u64(out, handle);
    SUCCESS
}

/// A destroying entry (`Destroy*`): the tag cleared first, put back if the
/// provider fails; on success the forwarder cleared, the wrapper and its
/// block freed, and the object taken from its algorithm's count.
fn destroy(w: &W, op: Op, args: &[u64]) -> u32 {
    let f = match entry(&w.r, op) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if !ptr::cas_u32(wrapper_tag(w.at).addr(), tag::ROUTED, 0) {
        return INVALID_HANDLE;
    }
    let st = ptr::call(f, args);
    if st != SUCCESS {
        ptr::store_u32(wrapper_tag(w.at).addr(), tag::ROUTED);
        return st;
    }
    if w.fwd != 0 {
        ptr::cas_u32(forwarder_tag(w.fwd).addr(), tag::ROUTED_REF, 0);
    }
    free_wrapper(w.at);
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
        ptr::read_u64(addr)
    }
    fn get_interface(&mut self, f: u64, iface: u32, provider: &[u16], alg: &[u16]) -> (u32, u64) {
        let (p, a) = (z(provider), z(alg));
        let mut table = 0u64;
        let t = ptr::addr_of(&mut table);
        let st = if iface == cng::class::RNG {
            ptr::call(f, &[p.as_ptr() as u64, t, 0])
        } else {
            ptr::call(f, &[p.as_ptr() as u64, a.as_ptr() as u64, t, 0])
        };
        (st, table)
    }
    fn open(&mut self, f: u64, alg: &[u16], flags: u32) -> (u32, u64) {
        let a = z(alg);
        let mut h = 0u64;
        let st = ptr::call(f, &[ptr::addr_of(&mut h), a.as_ptr() as u64, u64::from(flags)]);
        (st, h)
    }
    fn property(&mut self, f: u64, h: u64, name: &str) -> u32 {
        let n: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let mut v = 0u32;
        let mut got = 0u32;
        ptr::call(f, &[h, n.as_ptr() as u64, ptr::addr_of(&mut v), 4, ptr::addr_of(&mut got), 0])
    }
    fn close(&mut self, f: u64, h: u64) {
        ptr::call(f, &[h, 0]);
    }
}

/// The router's open (D641 item 2, D644 items 2 to 4, D645 items 6 and 7)
/// of `alg` through `Get*Interface` at `f` of `module` (loaded once for
/// this open), its wrapper written to `out`. A module kept already drops
/// this open's extra loader reference; a new one is kept for the process,
/// unless the open fails before the provider's open is called. A refused
/// open-time property stops an open with no name.
pub fn open(out: u64, flags: u32, module: u64, f: u64, iface: u32, provider: &[u16], alg: &[u16]) -> Outcome {
    let new = match MODULES.with(|m| m.keep(module)) {
        Ok(Retained::New) => true,
        Ok(Retained::Existing) => {
            im::LdrUnloadDll(module);
            false
        }
        Err(e) => {
            im::LdrUnloadDll(module);
            return Outcome::of(e);
        }
    };
    let r = match cr::open(&mut Image, f, iface, provider, alg, flags) {
        Ok(r) => Routed { module, ..r },
        Err(e) => {
            if new && e.stage == Stage::Table {
                MODULES.with(|m| m.forget(module));
                im::LdrUnloadDll(module);
            }
            return Outcome { status: e.status, stop: e.stage == Stage::Property };
        }
    };
    let Some(wrapped) = new_wrapper(&r, 0, 0, 0) else {
        undo(&r);
        return Outcome::of(NO_MEMORY);
    };
    // The program's handle: BCryptCloseAlgorithmProvider takes it back
    // (`free_wrapper`).
    ptr::write_u64(out, wrapped.into_raw());
    Outcome::of(SUCCESS)
}

/// The process's choices of a provider for an unnamed open (D645 item 7):
/// (algorithm, provider).
static CHOICES: SpinLock<Vec<(Vec<u16>, Vec<u16>)>> = SpinLock::new(Vec::new());

/// The provider this process chose for `alg`, compared in any case.
pub fn chosen(alg: &[u16]) -> Option<Vec<u16>> {
    CHOICES.with(|c| c.iter().find(|(a, _)| cng::config::same(a, alg)).map(|(_, p)| p.clone()))
}

/// Record `provider` as this process's choice for `alg`.
pub fn choose(alg: &[u16], provider: &[u16]) {
    CHOICES.with(|c| {
        if !c.iter().any(|(a, _)| cng::config::same(a, alg)) {
            c.push((alg.to_vec(), provider.to_vec()));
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
    if !ptr::cas_u32(wrapper_tag(w.at).addr(), tag::ROUTED, 0) {
        return INVALID_HANDLE;
    }
    let old = update_u32(children(w.at), |c| c | Wrapper::CLOSED);
    if !cr::close_now_on_close(old) {
        return SUCCESS;
    }
    let st = ptr::call(f, &[w.r.handle, u64::from(flags)]);
    if st != SUCCESS {
        update_u32(children(w.at), |c| c & !Wrapper::CLOSED);
        ptr::store_u32(wrapper_tag(w.at).addr(), tag::ROUTED);
        return st;
    }
    free_wrapper(w.at);
    SUCCESS
}

/// `BCryptGetProperty`: the provider's answer; `ObjectLength` read into a
/// caller's buffer gains the router's overhead (D644 item 5, D645 item 2).
pub fn get_property(w: &W, name: u64, output: u64, cb: u32, result: u64, flags: u32) -> u32 {
    let st = call(&w.r, Op::GetProperty, &[w.r.handle, name, output, u64::from(cb), result, u64::from(flags)]);
    if st == SUCCESS && output != 0 && cb >= 4 && name != 0 && is_object_length(name) {
        ptr::write_u32(output, cr::caller_object_length(w.r.iface, ptr::read_u32(output)));
    }
    // D647 item 1: `MultiObjectLength`'s cbPerObject gains the overhead.
    if st == SUCCESS && output != 0 && cb >= 8 && name != 0 && is_named(name, &MULTI_OBJECT_LENGTH) {
        ptr::write_u32(output, cr::caller_multi_length(ptr::read_u32(output)));
    }
    st
}

/// Is the NUL-terminated string at `name` exactly `want` (NUL-terminated)?
fn is_named(name: u64, want: &[u16]) -> bool {
    let name = GuestPtr::<u16>::new(name);
    want.iter().enumerate().all(|(i, &u)| name.add(i).read() == u)
}

/// Is the NUL-terminated string at `name` exactly `ObjectLength`?
fn is_object_length(name: u64) -> bool {
    let name = GuestPtr::<u16>::new(name);
    OBJECT_LENGTH.iter().enumerate().all(|(i, &u)| name.add(i).read() == u)
}

pub fn set_property(w: &W, name: u64, input: u64, cb: u32, flags: u32) -> u32 {
    call(&w.r, Op::SetProperty, &[w.r.handle, name, input, u64::from(cb), u64::from(flags)])
}

#[allow(clippy::too_many_arguments)]
pub fn create_hash(w: &W, out: u64, buffer: u64, cb: u32, secret: u64, cb_secret: u32, flags: u32) -> u32 {
    let h = w.r.handle;
    make(w, Op::CreateHash, out, Some((buffer, cb)), None, |o, b, n| {
        alloc::vec![h, o, b, u64::from(n), secret, u64::from(cb_secret), u64::from(flags)]
    })
}

/// `BCryptCreateMultiHash` (D645 item 5): `MultiObjectLength` (an 8-byte
/// `BCRYPT_MULTI_OBJECT_LENGTH_STRUCT`) first, its refusal the status (r3
/// `hash-multi-plain-create`); past it the router's block for no buffer
/// holds `cbPerObject + n × cbPerElement` (to check).
#[allow(clippy::too_many_arguments)]
pub fn create_multi_hash(
    w: &W,
    out: u64,
    n: u32,
    buffer: u64,
    cb: u32,
    secret: u64,
    cb_secret: u32,
    flags: u32,
) -> u32 {
    // With a caller's buffer nothing is asked (D647 item 1: r4
    // `multi-create-objlen`, `-multilen`); without, MultiObjectLength sizes
    // the router's block (r4 `multi-create-null … obj=ext/102`).
    let length = if buffer != 0 {
        None
    } else {
        let mut m = [0u32; 2];
        let mut got = 0u32;
        let st = call(
            &w.r,
            Op::GetProperty,
            &[w.r.handle, MULTI_OBJECT_LENGTH.as_ptr() as u64, m.as_mut_ptr() as u64, 8, ptr::addr_of(&mut got), 0],
        );
        if st != SUCCESS {
            return st;
        }
        let Some(length) = cr::multi_length(m[0], m[1], n) else { return INVALID_PARAMETER };
        Some(length)
    };
    let h = w.r.handle;
    make(w, Op::CreateMultiHash, out, Some((buffer, cb)), length, |o, b, len| {
        alloc::vec![h, o, u64::from(n), b, u64::from(len), secret, u64::from(cb_secret), u64::from(flags)]
    })
}

pub fn hash_data(w: &W, input: u64, cb: u32, flags: u32) -> u32 {
    call(&w.r, Op::HashData, &[w.r.handle, input, u64::from(cb), u64::from(flags)])
}

pub fn finish_hash(w: &W, out: u64, cb: u32, flags: u32) -> u32 {
    call(&w.r, Op::FinishHash, &[w.r.handle, out, u64::from(cb), u64::from(flags)])
}

pub fn duplicate_hash(w: &W, out: u64, buffer: u64, cb: u32, flags: u32) -> u32 {
    let h = w.r.handle;
    make(w, Op::DuplicateHash, out, Some((buffer, cb)), None, |o, b, n| {
        alloc::vec![h, o, b, u64::from(n), u64::from(flags)]
    })
}

pub fn destroy_hash(w: &W) -> u32 {
    destroy(w, Op::DestroyHash, &[w.r.handle])
}

pub fn process_multi(w: &W, op_type: u32, ops: u64, cb: u32, flags: u32) -> u32 {
    call(&w.r, Op::ProcessMultiOperations, &[w.r.handle, u64::from(op_type), ops, u64::from(cb), u64::from(flags)])
}

#[allow(clippy::too_many_arguments)]
pub fn generate_symmetric_key(w: &W, out: u64, buffer: u64, cb: u32, secret: u64, cb_secret: u32, flags: u32) -> u32 {
    let h = w.r.handle;
    make(w, Op::GenerateKey, out, Some((buffer, cb)), None, |o, b, n| {
        alloc::vec![h, o, b, u64::from(n), secret, u64::from(cb_secret), u64::from(flags)]
    })
}

#[allow(clippy::too_many_arguments)]
pub fn import_key(
    w: &W,
    import_key: u64,
    blob: u64,
    out: u64,
    buffer: u64,
    cb: u32,
    input: u64,
    cb_input: u32,
    flags: u32,
) -> u32 {
    if let Err(e) = entry(&w.r, Op::ImportKey) {
        return e;
    }
    let kek = match w.r.peer(peer_of(import_key)) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let h = w.r.handle;
    make(w, Op::ImportKey, out, Some((buffer, cb)), None, |o, b, n| {
        alloc::vec![h, kek, blob, o, b, u64::from(n), input, u64::from(cb_input), u64::from(flags)]
    })
}

#[allow(clippy::too_many_arguments)]
pub fn export_key(w: &W, export_key: u64, blob: u64, output: u64, cb: u32, result: u64, flags: u32) -> u32 {
    let f = match entry(&w.r, Op::ExportKey) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let kek = match w.r.peer(peer_of(export_key)) {
        Ok(k) => k,
        Err(e) => return e,
    };
    ptr::call(f, &[w.r.handle, kek, blob, output, u64::from(cb), result, u64::from(flags)])
}

/// A routed key given as the export or import key of a primitive key
/// (D645 item 5): 26100 asks its `BlockLength` before refusing it (r3
/// `mix-aes-export-toy`).
pub fn ask_block_length(w: &W) {
    let _ = dword_property(&w.r, &BLOCK_LENGTH);
}

pub fn duplicate_key(w: &W, out: u64, buffer: u64, cb: u32, flags: u32) -> u32 {
    let h = w.r.handle;
    make(w, Op::DuplicateKey, out, Some((buffer, cb)), None, |o, b, n| {
        alloc::vec![h, o, b, u64::from(n), u64::from(flags)]
    })
}

pub fn destroy_key(w: &W) -> u32 {
    destroy(w, Op::DestroyKey, &[w.r.handle])
}

/// `BCryptEncrypt` (`decrypt` false) or `BCryptDecrypt`: ten arguments,
/// the key first.
pub fn crypt(w: &W, decrypt: bool, a: [u64; 9]) -> u32 {
    let op = if decrypt { Op::Decrypt } else { Op::Encrypt };
    call(&w.r, op, &[w.r.handle, a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8]])
}

pub fn generate_key_pair(w: &W, out: u64, length: u32, flags: u32) -> u32 {
    let h = w.r.handle;
    make(w, Op::GenerateKeyPair, out, None, None, |o, _, _| alloc::vec![h, o, u64::from(length), u64::from(flags)])
}

pub fn finalize_key_pair(w: &W, flags: u32) -> u32 {
    call(&w.r, Op::FinalizeKeyPair, &[w.r.handle, u64::from(flags)])
}

#[allow(clippy::too_many_arguments)]
pub fn import_key_pair(w: &W, import_key: u64, blob: u64, out: u64, input: u64, cb_input: u32, flags: u32) -> u32 {
    if let Err(e) = entry(&w.r, Op::ImportKeyPair) {
        return e;
    }
    let kek = match w.r.peer(peer_of(import_key)) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let h = w.r.handle;
    make(w, Op::ImportKeyPair, out, None, None, |o, _, _| {
        alloc::vec![h, kek, blob, o, input, u64::from(cb_input), u64::from(flags)]
    })
}

/// `BCryptSignHash`: the arguments after the key (`pPaddingInfo`,
/// `pbInput`, `cbInput`, `pbOutput`, `cbOutput`, `pcbResult`, `dwFlags`).
/// An asymmetric encryption table's key asks its `KeyStrength` first,
/// whose refusal is the status (D645 item 5). Past an answer (D647 item 3:
/// router probe r4 `asymsign-sign8`, `-sign16`): a size query (no output)
/// goes to the table's `SignHash` entry; a signature into a buffer answers
/// `STATUS_INVALID_PARAMETER` without calling the provider, with no padding
/// information and flags 0 (other paddings and flags are to check).
pub fn sign_hash(w: &W, a: [u64; 7]) -> u32 {
    if w.r.iface == cng::class::ASYMMETRIC_ENCRYPTION && w.r.kind == Kind::Key {
        if let Err(e) = dword_property(&w.r, &KEY_STRENGTH) {
            return e;
        }
        if a[3] != 0 {
            return INVALID_PARAMETER;
        }
    }
    call(&w.r, Op::SignHash, &[w.r.handle, a[0], a[1], a[2], a[3], a[4], a[5], a[6]])
}

/// `BCryptVerifySignature`: the arguments after the key (`pPaddingInfo`,
/// `pbHash`, `cbHash`, `pbSignature`, `cbSignature`, `dwFlags`). An
/// asymmetric encryption table's key encrypts the signature (no padding,
/// an output of the signature's length) and compares it with the hash:
/// `STATUS_INVALID_PARAMETER` when it differs (D645 item 5: r3
/// `asym-verify st=0xc000000d`, `Encrypt k=#2 in=8 … out=8`).
pub fn verify_signature(w: &W, a: [u64; 6]) -> u32 {
    if w.r.iface == cng::class::ASYMMETRIC_ENCRYPTION && w.r.kind == Kind::Key {
        let (hash, cb_hash, sig, cb_sig) = (a[1], a[2] as u32, a[3], a[4] as u32);
        let mut buf: Vec<u8> = alloc::vec![0; cb_sig as usize];
        let mut res = 0u32;
        let st = call(
            &w.r,
            Op::Encrypt,
            &[
                w.r.handle,
                sig,
                u64::from(cb_sig),
                0,
                0,
                0,
                buf.as_mut_ptr() as u64,
                u64::from(cb_sig),
                ptr::addr_of(&mut res),
                0,
            ],
        );
        if st != SUCCESS {
            return st;
        }
        // r4 answers STATUS_INVALID_PARAMETER even where the result equals
        // the hash (D647 item 3: `asymsign-verify8-computed`): with no
        // padding information and flags 0 no signature of r4 verifies.
        let _ = (hash, cb_hash);
        return INVALID_PARAMETER;
    }
    call(&w.r, Op::VerifySignature, &[w.r.handle, a[0], a[1], a[2], a[3], a[4], a[5]])
}

pub fn secret_agreement(w: &W, public: u64, out: u64, flags: u32) -> u32 {
    // The public key unwrapped within the table, else as given (D644 item
    // 6).
    let p = w.r.public(peer_of(public), public);
    let h = w.r.handle;
    make(w, Op::SecretAgreement, out, None, None, |o, _, _| alloc::vec![h, p, o, u64::from(flags)])
}

/// `BCryptDeriveKey`: the arguments after the secret.
pub fn derive_key(w: &W, a: [u64; 6]) -> u32 {
    call(&w.r, Op::DeriveKey, &[w.r.handle, a[0], a[1], a[2], a[3], a[4], a[5]])
}

pub fn destroy_secret(w: &W) -> u32 {
    destroy(w, Op::DestroySecret, &[w.r.handle])
}

pub fn gen_random(w: &W, buffer: u64, cb: u32, flags: u32) -> u32 {
    call(&w.r, Op::GenRandom, &[w.r.handle, buffer, u64::from(cb), u64::from(flags)])
}

pub fn key_derivation(w: &W, list: u64, out: u64, cb: u32, result: u64, flags: u32) -> u32 {
    call(&w.r, Op::KeyDerivation, &[w.r.handle, list, out, u64::from(cb), result, u64::from(flags)])
}

// ------------------------------------------------------------ compositions

/// A DWORD property of the provider's object `r` (its own handle), out=4.
fn dword_property(r: &Routed, name: &[u16]) -> Result<u32, u32> {
    let mut v = 0u32;
    let mut got = 0u32;
    let st =
        call(r, Op::GetProperty, &[r.handle, name.as_ptr() as u64, ptr::addr_of(&mut v), 4, ptr::addr_of(&mut got), 0]);
    if st != SUCCESS { Err(st) } else { Ok(v) }
}

/// A hash the router makes on the provider's algorithm `alg` for itself,
/// keyed with `secret`, in its own block (D645 item 5: `ObjectLength`,
/// then `CreateHash … obj=ext/…`): the hash's contents and its block.
fn own_hash(alg: &Routed, secret: (u64, u32)) -> Result<(Routed, SecretBlock), u32> {
    let (b, n, block) = own_block(alg, alg.iface, None)?;
    let mut h = 0u64;
    let st = call(
        alg,
        Op::CreateHash,
        &[alg.handle, ptr::addr_of(&mut h), b, u64::from(n), secret.0, u64::from(secret.1), 0],
    );
    if st != SUCCESS {
        return Err(st);
    }
    Ok((alg.child(Op::CreateHash, h), block))
}

/// `HashData` of each part of `parts`, then `FinishHash` into `out`.
fn feed(hash: &Routed, parts: &[(u64, u32)], out: (u64, u32)) -> u32 {
    for &(p, n) in parts {
        let st = call(hash, Op::HashData, &[hash.handle, p, u64::from(n), 0]);
        if st != SUCCESS {
            return st;
        }
    }
    call(hash, Op::FinishHash, &[hash.handle, out.0, u64::from(out.1), 0])
}

/// Destroy the router's own hash, then wipe and free its block.
fn drop_hash(hash: &Routed, block: SecretBlock) {
    let _ = call(hash, Op::DestroyHash, &[hash.handle]);
    drop(block);
}

/// One hash over `parts` into `out` (the router's own hash, destroyed
/// after); the first failure.
fn hash_once(alg: &Routed, secret: (u64, u32), parts: &[(u64, u32)], out: (u64, u32)) -> u32 {
    match own_hash(alg, secret) {
        Ok((hash, block)) => {
            let st = feed(&hash, parts, out);
            drop_hash(&hash, block);
            st
        }
        Err(e) => e,
    }
}

/// `BCryptHash` on a routed algorithm handle (D645 item 5: r3
/// `hash-oneshot`).
#[allow(clippy::too_many_arguments)]
pub fn hash(w: &W, secret: u64, cb_secret: u32, input: u64, cb_input: u32, out: u64, cb_out: u32) -> u32 {
    if let Err(e) = entry(&w.r, Op::CreateHash) {
        return e;
    }
    hash_once(&w.r, (secret, cb_secret), &[(input, cb_input)], (out, cb_out))
}

/// `BCryptDeriveKeyPBKDF2` with a routed algorithm handle (D645 item 5),
/// after the export's own argument checks: `IsKeyedHash` first, whose
/// refusal or zero is `STATUS_INVALID_HANDLE` (r3 `hash-pbkdf2
/// st=0xc0000008`); past it RFC 8018's PBKDF2, each PRF call a hash keyed
/// with the password in the router's own block, the block
/// `HashDigestLength` bytes (to check).
#[allow(clippy::too_many_arguments)]
pub fn pbkdf2(
    w: &W,
    password: u64,
    cb_password: u32,
    salt: u64,
    cb_salt: u32,
    rounds: u64,
    out: u64,
    cb_out: u32,
) -> u32 {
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
    let Some(own) = SecretBlock::new_zeroed(u64::from(n)) else { return NO_MEMORY };
    let block = own.addr();
    ptr::probe_read(password, u64::from(cb_password));
    ptr::probe_read(salt, u64::from(cb_salt));
    ptr::probe_write(out, u64::from(cb_out));
    let s = match ptr::copy_in(salt, cb_salt as usize) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let mut buf: Vec<u8> = alloc::vec![0; cb_out as usize];
    let r = cr::pbkdf2(hlen, &s, rounds, &mut buf, |parts, o| {
        let p: Vec<(u64, u32)> = parts.iter().map(|x| (x.as_ptr() as u64, x.len() as u32)).collect();
        let mut h = 0u64;
        let st = call(
            &w.r,
            Op::CreateHash,
            &[w.r.handle, ptr::addr_of(&mut h), block, u64::from(n), password, u64::from(cb_password), 0],
        );
        if st != SUCCESS {
            return Err(st);
        }
        let hash = w.r.child(Op::CreateHash, h);
        let st = feed(&hash, &p, (o.as_mut_ptr() as u64, o.len() as u32));
        let _ = call(&hash, Op::DestroyHash, &[h]);
        if st == SUCCESS { Ok(()) } else { Err(st) }
    });
    if r.is_ok() {
        ptr::copy(out, buf.as_ptr() as u64, u64::from(cb_out));
    }
    cng::hash::wipe(&mut buf);
    drop(own);
    r.err().unwrap_or(SUCCESS)
}

/// `BCryptDeriveKeyCapi` on a routed hash (D645 item 5: r3 `hash-capi`):
/// the hash's `HashDigestLength`, its `FinishHash`, then, when
/// CryptDeriveKey's expansion applies (a provider's hash is not SHA-2;
/// `aes` from `BCRYPT_CAPI_AES_FLAG` or an AES target), two hashes of the
/// pads on its algorithm in the router's own blocks, both destroyed after
/// both are finished.
pub fn derive_key_capi(w: &W, aes: bool, out: u64, cb: u32, flags: u32) -> u32 {
    if w.r.kind != Kind::Hash {
        return INVALID_HANDLE;
    }
    if out == 0 || cb == 0 || flags & !CAPI_AES_FLAG != 0 {
        return INVALID_PARAMETER;
    }
    let k = match dword_property(&w.r, &HASH_LENGTH) {
        Ok(k) if (1..=64).contains(&k) => k as usize,
        Ok(_) => return INVALID_PARAMETER,
        Err(e) => return e,
    };
    let n = cb as usize;
    if n > 2 * k {
        return INVALID_PARAMETER;
    }
    let mut v = [0u8; 64];
    let st = call(&w.r, Op::FinishHash, &[w.r.handle, v.as_mut_ptr() as u64, k as u64, 0]);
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
        let (h1, k1) = match own_hash(&alg, (0, 0)) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let mut st = feed(&h1, &[(b1.as_ptr() as u64, 64)], (x.as_mut_ptr() as u64, k as u32));
        let mut second = None;
        if st == SUCCESS {
            match own_hash(&alg, (0, 0)) {
                Ok((h2, k2)) => {
                    st = feed(&h2, &[(b2.as_ptr() as u64, 64)], (x.as_mut_ptr() as u64 + k as u64, k as u32));
                    second = Some((h2, k2));
                }
                Err(e) => st = e,
            }
        }
        drop_hash(&h1, k1);
        if let Some((h2, k2)) = second {
            drop_hash(&h2, k2);
        }
        cng::hash::wipe(&mut b1);
        cng::hash::wipe(&mut b2);
        if st != SUCCESS {
            return st;
        }
    }
    ptr::copy(out, x.as_ptr() as u64, n as u64);
    cng::hash::wipe(&mut v);
    cng::hash::wipe(&mut x);
    SUCCESS
}
