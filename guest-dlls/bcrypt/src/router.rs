//! The router for third-party providers (M9 Task 39 slice 3, D636, D641):
//! an algorithm opened through a registered provider's image, and every
//! object made from it, is a wrapper ([`cng::router::wrapper`]'s layout,
//! tag `cRTE`) of the provider's handle; each export that receives one
//! calls the matching entry of the provider's table with the provider's
//! handles (D641 item 3). The logic (layouts, versions, entries, peers,
//! the module table, PBKDF2) is [`cng::router`]'s.
//!
//! - The open ([`open`]) runs from `cng::config::open`'s
//!   [`cng::config::open::Loader::route`], after the image was loaded and
//!   its `Get*Interface` export found.
//! - A new object: the provider writes its handle to a local; the wrapper
//!   is allocated and handed out after it succeeds ([`make`]).
//! - Destroying or closing clears the tag first and puts it back if the
//!   provider fails ([`destroy`]); the last wrapper of a module unloads it
//!   (D641 item 6).
//! - No lock is held across a provider call (D641 item 8).

use crate::imports as im;
use crate::ptr::{self, Locked};
use crate::{process_heap, tag_at};
use alloc::vec::Vec;
use cng::pseudo::{self, Kind as Handle};
use cng::router::{self as cr, Kind, Modules, Op, Peer, Retained, Routed, wrapper};
use cng::status::*;
use cng::tag;

/// The provider modules of the process and their live wrappers.
static MODULES: Locked<Modules<64>> = Locked::new(Modules::new());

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

/// A wrapper: its address and contents.
#[derive(Clone, Copy)]
pub struct W {
    at: u64,
    r: Routed,
}

/// The wrapper at `h`, if `h` is one: a pointer (not NULL or a
/// pseudo-handle) whose first word is the tag, 16-aligned, of a known kind.
/// The tag is read first, so an unmapped `h` faults as the exports' own
/// reads do.
pub fn of(h: u64) -> Option<W> {
    if pseudo::classify(h) != Handle::Pointer || tag_at(h) != tag::ROUTED || !h.is_multiple_of(16) {
        return None;
    }
    let kind = Kind::of_word(ptr::load_u32(h + wrapper::KIND))?;
    let r = Routed {
        kind,
        iface: ptr::load_u32(h + wrapper::IFACE),
        version: ptr::load_u32(h + wrapper::VERSION),
        table: ptr::load_u64(h + wrapper::TABLE),
        handle: ptr::load_u64(h + wrapper::HANDLE),
        module: ptr::load_u64(h + wrapper::MODULE),
        parent: ptr::load_u64(h + wrapper::PARENT),
    };
    Some(W { at: h, r })
}

/// What an argument naming another object is (D641 item 4).
fn peer_of(h: u64) -> Peer {
    if h == 0 {
        return Peer::Null;
    }
    match of(h) {
        Some(w) => Peer::Routed(w.r),
        None => Peer::Other,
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

/// A new wrapper of `r`, its tag last; 0 when the heap is exhausted.
fn new_wrapper(r: &Routed) -> u64 {
    let p = im::RtlAllocateHeap(process_heap(), 0, wrapper::SIZE);
    if p == 0 {
        return 0;
    }
    ptr::store_u32(p + wrapper::TAG, 0);
    ptr::store_u32(p + wrapper::KIND, r.kind as u32);
    ptr::store_u32(p + wrapper::IFACE, r.iface);
    ptr::store_u32(p + wrapper::VERSION, r.version);
    ptr::store_u64(p + wrapper::TABLE, r.table);
    ptr::store_u64(p + wrapper::HANDLE, r.handle);
    ptr::store_u64(p + wrapper::MODULE, r.module);
    ptr::store_u64(p + wrapper::PARENT, r.parent);
    ptr::store_u32(p + wrapper::TAG, tag::ROUTED);
    p
}

fn free_wrapper(at: u64) {
    ptr::fill(at, wrapper::SIZE, 0);
    im::RtlFreeHeap(process_heap(), 0, at);
}

/// One wrapper of `module` fewer; the last unloads it.
fn release(module: u64) {
    if MODULES.with(|m| m.release(module)) {
        im::LdrUnloadDll(module);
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

/// Hand out a wrapper of `r` (its module retained already) at `out`.
fn hand_out(r: &Routed, out: u64) -> u32 {
    let p = new_wrapper(r);
    if p == 0 {
        undo(r);
        release(r.module);
        return NO_MEMORY;
    }
    ptr::write_u64(out, p);
    SUCCESS
}

/// An entry that makes an object (D641 item 3): a NULL `out` is
/// `STATUS_INVALID_PARAMETER` without calling the provider; `args(local)`
/// are the entry's arguments with the provider's out-pointer `local`.
fn make(w: &W, op: Op, out: u64, args: impl FnOnce(u64) -> Vec<u64>) -> u32 {
    let f = match entry(&w.r, op) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if out == 0 {
        return INVALID_PARAMETER;
    }
    let mut h = 0u64;
    let st = ptr::call(f, &args(ptr::addr_of(&mut h)));
    if st != SUCCESS {
        return st;
    }
    let r = w.r.child(op, h);
    if MODULES.with(|m| m.retain(r.module)).is_err() {
        undo(&r);
        return NO_MEMORY;
    }
    hand_out(&r, out)
}

/// A destroying entry (`Close`, `Destroy*`): the tag cleared first, put
/// back if the provider fails; on success the wrapper freed and the module
/// released.
fn destroy(w: &W, op: Op, args: &[u64]) -> u32 {
    let f = match entry(&w.r, op) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if !ptr::cas_u32(w.at + wrapper::TAG, tag::ROUTED, 0) {
        return INVALID_HANDLE;
    }
    let st = ptr::call(f, args);
    if st != SUCCESS {
        ptr::store_u32(w.at + wrapper::TAG, tag::ROUTED);
        return st;
    }
    free_wrapper(w.at);
    release(w.r.module);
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
}

/// The router's open (D641 item 2) of `alg` through `Get*Interface` at `f`
/// of `module` (loaded once for this open), its wrapper written to `out`.
/// On success the open's loader reference is the module table's (or
/// dropped when the module is there already, D641 item 6); on failure
/// the caller unloads it.
pub fn open(out: u64, flags: u32, module: u64, f: u64, iface: u32, provider: &[u16], alg: &[u16]) -> u32 {
    let r = match cr::open(&mut Image, f, iface, provider, alg, flags) {
        Ok(r) => Routed { module, ..r },
        Err(e) => return e,
    };
    let p = new_wrapper(&r);
    if p == 0 {
        undo(&r);
        return NO_MEMORY;
    }
    match MODULES.with(|m| m.retain(module)) {
        Ok(Retained::New) => {}
        Ok(Retained::Existing) => {
            im::LdrUnloadDll(module);
        }
        Err(e) => {
            free_wrapper(p);
            undo(&r);
            return e;
        }
    }
    ptr::write_u64(out, p);
    SUCCESS
}

// ------------------------------------------------------------ the exports

pub fn close(w: &W, flags: u32) -> u32 {
    destroy(w, Op::Close, &[w.r.handle, u64::from(flags)])
}

pub fn get_property(w: &W, name: u64, output: u64, cb: u32, result: u64, flags: u32) -> u32 {
    call(&w.r, Op::GetProperty, &[w.r.handle, name, output, u64::from(cb), result, u64::from(flags)])
}

pub fn set_property(w: &W, name: u64, input: u64, cb: u32, flags: u32) -> u32 {
    call(&w.r, Op::SetProperty, &[w.r.handle, name, input, u64::from(cb), u64::from(flags)])
}

#[allow(clippy::too_many_arguments)]
pub fn create_hash(w: &W, out: u64, buffer: u64, cb: u32, secret: u64, cb_secret: u32, flags: u32) -> u32 {
    let h = w.r.handle;
    make(w, Op::CreateHash, out, |o| {
        alloc::vec![h, o, buffer, u64::from(cb), secret, u64::from(cb_secret), u64::from(flags)]
    })
}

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
    let h = w.r.handle;
    make(w, Op::CreateMultiHash, out, |o| {
        alloc::vec![h, o, u64::from(n), buffer, u64::from(cb), secret, u64::from(cb_secret), u64::from(flags)]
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
    make(w, Op::DuplicateHash, out, |o| alloc::vec![h, o, buffer, u64::from(cb), u64::from(flags)])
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
    make(w, Op::GenerateKey, out, |o| {
        alloc::vec![h, o, buffer, u64::from(cb), secret, u64::from(cb_secret), u64::from(flags)]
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
    make(w, Op::ImportKey, out, |o| {
        alloc::vec![h, kek, blob, o, buffer, u64::from(cb), input, u64::from(cb_input), u64::from(flags)]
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

pub fn duplicate_key(w: &W, out: u64, buffer: u64, cb: u32, flags: u32) -> u32 {
    let h = w.r.handle;
    make(w, Op::DuplicateKey, out, |o| alloc::vec![h, o, buffer, u64::from(cb), u64::from(flags)])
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
    make(w, Op::GenerateKeyPair, out, |o| alloc::vec![h, o, u64::from(length), u64::from(flags)])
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
    make(w, Op::ImportKeyPair, out, |o| alloc::vec![h, kek, blob, o, input, u64::from(cb_input), u64::from(flags)])
}

/// `BCryptSignHash`: the arguments after the key.
pub fn sign_hash(w: &W, a: [u64; 7]) -> u32 {
    call(&w.r, Op::SignHash, &[w.r.handle, a[0], a[1], a[2], a[3], a[4], a[5], a[6]])
}

/// `BCryptVerifySignature`: the arguments after the key.
pub fn verify_signature(w: &W, a: [u64; 6]) -> u32 {
    call(&w.r, Op::VerifySignature, &[w.r.handle, a[0], a[1], a[2], a[3], a[4], a[5]])
}

pub fn secret_agreement(w: &W, public: u64, out: u64, flags: u32) -> u32 {
    if let Err(e) = entry(&w.r, Op::SecretAgreement) {
        return e;
    }
    let p = match w.r.peer(peer_of(public)) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let h = w.r.handle;
    make(w, Op::SecretAgreement, out, |o| alloc::vec![h, p, o, u64::from(flags)])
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

/// A DWORD property of the provider's object `r` (its own handle).
fn dword_property(r: &Routed, name: &[u16]) -> Result<u32, u32> {
    let mut v = 0u32;
    let mut got = 0u32;
    let st =
        call(r, Op::GetProperty, &[r.handle, name.as_ptr() as u64, ptr::addr_of(&mut v), 4, ptr::addr_of(&mut got), 0]);
    if st != SUCCESS { Err(st) } else { Ok(v) }
}

/// One hash of the provider's algorithm `alg` (an algorithm wrapper's
/// contents) over `parts`, keyed with `secret`, into `out`, with an object
/// buffer of `object` bytes (0: none): `CreateHash`, `HashData` per part,
/// `FinishHash`, `DestroyHash` (D641 item 3); the first failure.
fn hash_once(alg: &Routed, object: u32, secret: (u64, u32), parts: &[(u64, u32)], out: (u64, u32)) -> u32 {
    let buffer = if object == 0 { 0 } else { im::RtlAllocateHeap(process_heap(), 0, u64::from(object)) };
    if object != 0 && buffer == 0 {
        return NO_MEMORY;
    }
    let mut h = 0u64;
    let st = call(
        alg,
        Op::CreateHash,
        &[alg.handle, ptr::addr_of(&mut h), buffer, u64::from(object), secret.0, u64::from(secret.1), 0],
    );
    let st = if st == SUCCESS {
        let hash = alg.child(Op::CreateHash, h);
        let mut st = SUCCESS;
        for &(p, n) in parts {
            if st == SUCCESS {
                st = call(&hash, Op::HashData, &[h, p, u64::from(n), 0]);
            }
        }
        if st == SUCCESS {
            st = call(&hash, Op::FinishHash, &[h, out.0, u64::from(out.1), 0]);
        }
        let _ = call(&hash, Op::DestroyHash, &[h]);
        st
    } else {
        st
    };
    if buffer != 0 {
        cng::hash::wipe(ptr::bytes_mut(buffer, object as usize));
        im::RtlFreeHeap(process_heap(), 0, buffer);
    }
    st
}

/// `BCryptHash` on a routed algorithm handle (D641 item 3): `ObjectLength`,
/// then one hash in a process-heap buffer of that length.
#[allow(clippy::too_many_arguments)]
pub fn hash(w: &W, secret: u64, cb_secret: u32, input: u64, cb_input: u32, out: u64, cb_out: u32) -> u32 {
    if let Err(e) = entry(&w.r, Op::CreateHash) {
        return e;
    }
    let object = match dword_property(&w.r, &OBJECT_LENGTH) {
        Ok(n) => n,
        Err(e) => return e,
    };
    hash_once(&w.r, object, (secret, cb_secret), &[(input, cb_input)], (out, cb_out))
}

/// `BCryptDeriveKeyPBKDF2` with a routed HMAC algorithm handle (D641 item
/// 3), after the export's own argument checks: RFC 8018's PBKDF2, each PRF
/// call a hash keyed with the password with no object buffer, the block
/// `HashDigestLength` (`BCRYPT_HASH_LENGTH`) bytes.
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
    if let Err(e) = entry(&w.r, Op::CreateHash) {
        return e;
    }
    let hlen = match dword_property(&w.r, &HASH_LENGTH) {
        Ok(n) => n as usize,
        Err(e) => return e,
    };
    ptr::probe_read(password, u64::from(cb_password));
    ptr::probe_read(salt, u64::from(cb_salt));
    ptr::probe_write(out, u64::from(cb_out));
    let s: Vec<u8> = ptr::bytes(salt, cb_salt as usize).to_vec();
    let mut buf: Vec<u8> = alloc::vec![0; cb_out as usize];
    let r = cr::pbkdf2(hlen, &s, rounds, &mut buf, |parts, o| {
        let p: Vec<(u64, u32)> = parts.iter().map(|x| (x.as_ptr() as u64, x.len() as u32)).collect();
        match hash_once(&w.r, 0, (password, cb_password), &p, (o.as_mut_ptr() as u64, o.len() as u32)) {
            SUCCESS => Ok(()),
            e => Err(e),
        }
    });
    if r.is_ok() {
        ptr::copy(out, buf.as_ptr() as u64, u64::from(cb_out));
    }
    cng::hash::wipe(&mut buf);
    r.err().unwrap_or(SUCCESS)
}
