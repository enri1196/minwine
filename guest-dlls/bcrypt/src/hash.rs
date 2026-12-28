//! Hash objects (M9 Task 36, D579 to D593): `BCryptCreateHash`,
//! `BCryptHashData`, `BCryptFinishHash`, `BCryptDuplicateHash`,
//! `BCryptDestroyHash`, `BCryptHash`, `BCryptCreateMultiHash`,
//! `BCryptProcessMultiOperations`, `BCryptDeriveKeyCapi`, and the
//! hash-handle answers of `BCryptGetProperty` and `BCryptSetProperty`,
//! for the eighteen hash-interface algorithms of build 26100 (D590).
//!
//! - An object is `crates/cng`'s 48-byte header followed by its state, in
//!   the caller's buffer or a process-heap block of `ObjectLength` bytes;
//!   the handle is the first 16-aligned address (D581 items 1 and 2, D584
//!   item 2, D586 item 5). CSHAKE and KMAC objects also own a process-heap
//!   block with their key, N and S (D592 item 5).
//! - The object is held only around reads and writes of the
//!   object itself, never across caller memory (D586 item 6): input is
//!   copied to the stack in chunks, an output is computed from a clone and
//!   committed after the caller's buffer was written.
//! - A multi-hash object (slice 2c, `BCryptCreateMultiHash` and
//!   `BCryptProcessMultiOperations`) is the header alone in its buffer; its
//!   element states live in one process-heap block it owns (D586 item 5).
//! - `BCryptDeriveKeyCapi` takes an object's value as a finish does
//!   (D585 items 1 and 3, D592 item 8, D593).
//! - The caller's memory an object or a block is built from is touched
//!   before anything is allocated (D593), and what a call has in the heap while
//!   it uses that memory is [`ptr::keeping`]'s, so a fault leaves nothing (D1435).
//! - Every status is Windows' as native runs r2 and r4 show it (D584,
//!   D592); the rules are `cng::hash`'s and `cng::kdf`'s.

use crate::handle::{HBcryptAlg, HBcryptHash};
use crate::imports::SecretBlock;
use crate::object::{Header, NewObject, Object, block_of, probe_place};
use crate::ptr::{self, GuestPtr, GuestSlice, slice_of};
use crate::{Get, Set, algorithm, classify, fault, router, units};
use cng::hash::custom::CustomHeader;
use cng::hash::{
    self as ch, Engine, Kind, MultiHashOperation, ObjectHeader, SetHash, custom, object_flag, object_kind,
};
use cng::pseudo;
use cng::state::{self, State};
use cng::status::*;
use cng::tag;
use guest_common::field;

/// A live-looking hash object, and what its header says it is.
#[derive(Clone, Copy)]
struct Hash {
    object: Object,
    kind: Kind,
}

impl Hash {
    /// The hash object `h` names ([`Object::named`]); a NULL or other value,
    /// or an unknown algorithm, is `None`.
    fn named(h: HBcryptHash) -> Option<Hash> {
        let object = Object::named(h, tag::HASH)?;
        let kind = Kind::of(object.alg as usize, object.flags & object_flag::HMAC != 0)?;
        Some(Hash { object, kind })
    }

    fn alg(&self) -> usize {
        self.kind.alg()
    }

    fn hmac(&self) -> bool {
        self.object.flags & object_flag::HMAC != 0
    }

    fn reusable(&self) -> bool {
        self.object.flags & object_flag::REUSABLE != 0
    }

    /// The `ObjectLength` of the algorithm and open the object was made from.
    fn object_length(&self) -> u32 {
        let open = if self.hmac() { cng::open::flags::HMAC } else { 0 };
        ch::object_length(&State::open(self.alg(), open))
    }
}

/// A new CSHAKE or KMAC block holding `parts`, the key, N and S, each this
/// DLL's copy. `None` when the heap is exhausted.
fn new_block(parts: [GuestSlice<u8>; 3]) -> Option<SecretBlock> {
    let [k, n, s] = parts.map(ptr::cb);
    let block = SecretBlock::new(custom::size(k, n, s))?;
    let at = block.start::<CustomHeader>();
    ptr::write_bytes(at.cast(), &custom::header(k, n, s));
    // The bytes start right after the header.
    let mut at = at.add(1).cast::<u8>();
    for part in parts {
        if !part.is_empty() {
            ptr::move_bytes(at, part);
        }
        at = at.add(part.len());
    }
    Some(block)
}

/// Copy what the engine gives, piece after piece, to `out`.
fn write_out(mut out: GuestPtr<u8>) -> impl FnMut(&[u8]) {
    move |b| {
        ptr::write_bytes(out, b);
        out = out.add(b.len());
    }
}

/// `NTSTATUS BCryptCreateHash(BCRYPT_ALG_HANDLE hAlgorithm, BCRYPT_HASH_HANDLE
/// *phHash, PUCHAR pbHashObject, ULONG cbHashObject, PUCHAR pbSecret, ULONG
/// cbSecret, ULONG dwFlags)` (D584 item 3, D592 item 3): the handle, then
/// `phHash`, the buffer, the flags and the secret.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptCreateHash(
    alg: HBcryptAlg,
    out: GuestPtr<HBcryptHash>,
    buffer: GuestPtr<u8>,
    cb_buffer: u32,
    secret: GuestPtr<u8>,
    cb_secret: u32,
    flags: u32,
) -> u32 {
    let (buffer, secret) = (ptr::buffer(buffer, cb_buffer), ptr::buffer(secret, cb_secret));
    if let Some(w) = router::of(alg) {
        return router::create_hash(&w, out, buffer, secret, flags);
    }
    let (s, provider) = match algorithm(alg) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let pseudo = matches!(classify(alg), pseudo::Kind::Pseudo(_));
    let kind = match ch::hash_kind(&s) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if out.is_null() {
        return INVALID_PARAMETER;
    }
    let object_length = ch::object_length(&s);
    let place = match ch::place(buffer.ptr().addr(), cb_buffer, object_length, ch::HASH_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let create_reusable = match ch::create_flags(flags) {
        Ok(r) => r,
        Err(e) => return e,
    };
    if let Err(e) = ch::check_secret(kind, secret.is_null(), cb_secret) {
        return e;
    }
    if secret.is_null() && cb_secret != 0 {
        fault();
        return ACCESS_VIOLATION;
    }
    // The caller's secret and buffer are touched before anything is
    // allocated, so a fault there leaks no key block (D593).
    ptr::probe_read(secret);
    probe_place(place, kind.footprint() as u32);
    let key = match ptr::copy_in(secret) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let block = if kind.custom_block() {
        match new_block([slice_of(&key), ptr::no_buffer(), ptr::no_buffer()]) {
            Some(b) => Some(b),
            None => return NO_MEMORY,
        }
    } else {
        None
    };
    let hash = match NewObject::<ObjectHeader>::new(place, buffer, object_length, block) {
        Ok(o) => o,
        Err(e) => return e,
    };
    let mut oflags = hash.allocated();
    if s.hmac() {
        oflags |= object_flag::HMAC;
    }
    if ch::reusable(&s, pseudo, create_reusable) {
        oflags |= object_flag::REUSABLE;
    }
    ptr::keeping(key, |key| {
        hash.give(out, |hash| {
            hash.describe(Header {
                kind: object_kind::SINGLE,
                alg: s.alg as u32,
                flags: oflags,
                used: kind.footprint() as u32,
                provider,
                count: 0,
                extra: 0,
            });
            cng::with_engine!(kind, E => hash.init_state(|| <E as Engine>::new(key)));
        });
    });
    SUCCESS
}

/// Has the hash what it needs to take data? If not,
/// `STATUS_REQUEST_OUT_OF_SEQUENCE`.
fn ready<E: Engine>(hash: Object) -> Result<(), u32> {
    if hash.lock()?.state_mut(|e: &mut E| e.ready()) { Ok(()) } else { Err(REQUEST_OUT_OF_SEQUENCE) }
}

fn update<E: Engine>(hash: Object, data: &[u8]) -> Result<(), u32> {
    hash.lock()?.state_mut(|e: &mut E| e.update(data));
    Ok(())
}

/// `NTSTATUS BCryptHashData(BCRYPT_HASH_HANDLE hHash, PUCHAR pbInput, ULONG
/// cbInput, ULONG dwFlags)` (D584 item 4, D592 item 4): flags before the
/// input; a finished object `STATUS_INVALID_HANDLE`; AES-GMAC without its
/// nonce `STATUS_REQUEST_OUT_OF_SEQUENCE`; after an XOF's partial output
/// the object restarts.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptHashData(h: HBcryptHash, input: GuestPtr<u8>, len: u32, flags: u32) -> u32 {
    let input = ptr::buffer(input, len);
    if let Some(w) = router::of(h) {
        return router::hash_data(&w, input, flags);
    }
    let Some(hash) = Hash::named(h) else { return INVALID_HANDLE };
    if let Err(e) = ch::check_flags_zero(flags) {
        return e;
    }
    if let Err(e) = ch::check_live(hash.object.kind(), hash.object.flags) {
        return e;
    }
    if let Err(e) = cng::with_engine!(hash.kind, E => ready::<E>(hash.object)) {
        return e;
    }
    if input.is_empty() {
        return SUCCESS;
    }
    if input.is_null() {
        fault();
        return ACCESS_VIOLATION;
    }
    let mut buf = [0u8; ch::CHUNK];
    let mut status = SUCCESS;
    for chunk in input.chunks(ch::CHUNK) {
        let data = &mut buf[..chunk.len()];
        chunk.read_into(data);
        if let Err(e) = cng::with_engine!(hash.kind, E => update::<E>(hash.object, data)) {
            status = e;
            break;
        }
    }
    ch::wipe(&mut buf);
    status
}

/// A clone of the hash's state to take its value from, outside the lock;
/// `STATUS_REQUEST_OUT_OF_SEQUENCE` before AES-GMAC has its nonce.
fn snapshot<E: Engine>(hash: Object) -> Result<E, u32> {
    hash.lock()?.state_mut(|e: &mut E| e.ready().then(|| e.clone())).ok_or(REQUEST_OUT_OF_SEQUENCE)
}

/// The hash after its value was taken: a reusable one restarts, another is
/// finished. One that was destroyed meanwhile has given its value before.
fn end<E: Engine>(hash: Hash) {
    let Ok(state) = hash.object.lock() else { return };
    if hash.reusable() {
        state.state_mut(|e: &mut E| e.reset());
    } else {
        state.flags().store(state.flags().load() | object_flag::FINISHED);
    }
}

/// Finish (or, `partial`, extract from) `hash` into `out`.
fn finish<E: Engine>(hash: Hash, partial: bool, out: GuestSlice<u8>) -> u32 {
    let mut c = match snapshot::<E>(hash.object) {
        Ok(c) => c,
        Err(e) => return e,
    };
    ch::output(hash.kind, &mut c, partial, out.len() as u64, write_out(out.ptr()));
    if partial {
        // As in `end`, a destroyed one has given its output.
        if let Ok(state) = hash.object.lock() {
            state.state_mut(|e: &mut E| *e = c);
        }
    } else {
        end::<E>(hash);
    }
    SUCCESS
}

/// `NTSTATUS BCryptFinishHash(BCRYPT_HASH_HANDLE hHash, PUCHAR pbOutput,
/// ULONG cbOutput, ULONG dwFlags)` (D584 item 4, D592 item 4): flags and
/// output first, nothing written on a refusal; the digest length exactly,
/// or any length for an XOF, whose `BCRYPT_HASH_DONT_RESET_FLAG` output
/// keeps the object squeezing; then a reusable object restarts and another
/// is finished.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptFinishHash(h: HBcryptHash, out: GuestPtr<u8>, cb: u32, flags: u32) -> u32 {
    let out = ptr::buffer(out, cb);
    if let Some(w) = router::of(h) {
        return router::finish_hash(&w, out, flags);
    }
    let Some(hash) = Hash::named(h) else { return INVALID_HANDLE };
    let partial = match ch::finish_args(hash.kind, flags, out.is_null(), cb) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if let Err(e) = ch::check_live(hash.object.kind(), hash.object.flags) {
        return e;
    }
    cng::with_engine!(hash.kind, E => finish::<E>(hash, partial, out))
}

/// Give the program a copy of `from` at `out`: its block, state and flags as they
/// are in one moment. `new` makes the object that is to be the copy and to own a
/// block.
fn duplicate<E: Engine>(
    from: Object,
    out: GuestPtr<HBcryptHash>,
    new: impl FnOnce(Option<SecretBlock>) -> Result<NewObject<ObjectHeader>, u32>,
) -> Result<(), u32> {
    let (block, (e, flags)) = from.look(|o| (o.state_mut(|e: &mut E| e.clone()), o.flags().load()))?;
    let copy = new(block_of(slice_of(&block))?)?;
    drop(block);
    copy.give(out, |copy| {
        copy.describe(Header {
            kind: object_kind::SINGLE,
            alg: from.alg,
            flags: flags & !object_flag::PROVIDER_ALLOCATED | copy.allocated(),
            used: from.used,
            provider: from.provider,
            count: 0,
            extra: 0,
        });
        copy.init_state(|| e);
    });
    Ok(())
}

/// `NTSTATUS BCryptDuplicateHash(BCRYPT_HASH_HANDLE hHash, BCRYPT_HASH_HANDLE
/// *phNewHash, PUCHAR pbHashObject, ULONG cbHashObject, ULONG dwFlags)`
/// (D584 item 5, D592 item 3): the copy keeps the reusable and finished
/// state, the key, a nonce, N and S, and an XOF's position.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDuplicateHash(
    h: HBcryptHash,
    out: GuestPtr<HBcryptHash>,
    buffer: GuestPtr<u8>,
    cb_buffer: u32,
    flags: u32,
) -> u32 {
    let buffer = ptr::buffer(buffer, cb_buffer);
    if let Some(w) = router::of(h) {
        return router::duplicate_hash(&w, out, buffer, flags);
    }
    let Some(hash) = Hash::named(h) else { return INVALID_HANDLE };
    if hash.object.kind() != object_kind::SINGLE || out.is_null() {
        return INVALID_PARAMETER;
    }
    let object_length = hash.object_length();
    let place = match ch::place(buffer.ptr().addr(), cb_buffer, object_length, ch::HASH_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if flags != 0 {
        return INVALID_PARAMETER;
    }
    probe_place(place, hash.object.used);
    let new = |block| NewObject::new(place, buffer, object_length, block);
    cng::with_engine!(hash.kind, E => duplicate::<E>(hash.object, out, new)).err().unwrap_or(SUCCESS)
}

/// `NTSTATUS BCryptDestroyHash(BCRYPT_HASH_HANDLE hHash)` (D581 item 5,
/// D584 item 4): NULL, another object or a destroyed one is
/// `STATUS_INVALID_PARAMETER`; the tag is cleared first, then the bytes
/// the object used and its block (a CSHAKE or KMAC object's key, N and S,
/// or a multi-hash object's element states, D586 item 5) are wiped, and a
/// provider object freed.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDestroyHash(h: HBcryptHash) -> u32 {
    if let Some(w) = router::of(h) {
        return router::destroy_hash(&w);
    }
    let Some(hash) = Object::named(h, tag::HASH) else { return INVALID_PARAMETER };
    if hash.destroy().is_ok() { SUCCESS } else { INVALID_PARAMETER }
}

/// The one-shot hash on `bcrypt.dll`'s stack (D581 item 3): wiped when
/// dropped (D586 item 1).
fn oneshot<E: Engine>(kind: Kind, secret: &[u8], input: GuestSlice<u8>, out: GuestSlice<u8>) -> u32 {
    let mut e = E::new(secret);
    for chunk in input.chunks(ch::CHUNK) {
        e.update(ptr::bytes(chunk.ptr().addr(), chunk.len()));
    }
    if let Err(err) = ch::finish_args(kind, 0, out.is_null(), ptr::cb(out)) {
        return err;
    }
    ch::output(kind, &mut e, false, out.len() as u64, write_out(out.ptr()));
    SUCCESS
}

/// `NTSTATUS BCryptHash(BCRYPT_ALG_HANDLE hAlgorithm, PUCHAR pbSecret, ULONG
/// cbSecret, PUCHAR pbInput, ULONG cbInput, PUCHAR pbOutput, ULONG
/// cbOutput)` (D584 item 6, D592 item 4): the handle and the secret, then
/// the input is hashed (a NULL input with a length faults), then the
/// output is checked; AES-GMAC, which cannot get its nonce,
/// `STATUS_REQUEST_OUT_OF_SEQUENCE`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptHash(
    alg: HBcryptAlg,
    secret: GuestPtr<u8>,
    cb_secret: u32,
    input: GuestPtr<u8>,
    cb_input: u32,
    out: GuestPtr<u8>,
    cb_out: u32,
) -> u32 {
    let secret = ptr::buffer(secret, cb_secret);
    let input = ptr::buffer(input, cb_input);
    let out = ptr::buffer(out, cb_out);
    if let Some(w) = router::of(alg) {
        return router::hash(&w, secret, input, out);
    }
    let s = match algorithm(alg) {
        Ok((s, _)) => s,
        Err(e) => return e,
    };
    let kind = match ch::hash_kind(&s) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = ch::check_secret(kind, secret.is_null(), cb_secret) {
        return e;
    }
    if kind == Kind::Gmac {
        return REQUEST_OUT_OF_SEQUENCE;
    }
    if (secret.is_null() && cb_secret != 0) || (input.is_null() && cb_input != 0) {
        fault();
        return ACCESS_VIOLATION;
    }
    let key = match ptr::copy_in(secret) {
        Ok(k) => k,
        Err(e) => return e,
    };
    // The program's input and output are used while the copy of its secret is ours.
    ptr::keeping(key, |key| cng::with_engine!(kind, E => oneshot::<E>(kind, key, input, out))).1
}

/// `BCryptGetProperty` on a hash object (D584 item 7, D592 item 6).
pub fn get_property(h: HBcryptHash, get: &Get) -> u32 {
    let Some(hash) = Hash::named(h) else { return INVALID_HANDLE };
    let g = ch::get(
        hash.alg(),
        hash.hmac(),
        hash.reusable(),
        hash.object.provider.wide(),
        units(get.name),
        get.name.is_null(),
        get.result.is_null(),
        get.output.is_null(),
        ptr::cb(get.output),
        get.flags,
    );
    get.answer(g.size, g.answer.as_ref(), g.status)
}

fn set_iv<E: Engine>(hash: Object, iv: &[u8]) -> Result<(), u32> {
    hash.lock()?.state_mut(|e: &mut E| e.set_iv(iv));
    Ok(())
}

/// Give the hash its new key, N and S `block`, a copy of which is `bytes`;
/// the block it had is wiped and freed after the lock. `false`, and nothing is
/// changed, if that one is not `old` any more: another thread was first.
fn customize<E: Engine>(hash: Object, old: &[u8], block: SecretBlock, bytes: &[u8]) -> Result<bool, u32> {
    let (k, n, s) = custom::parts(bytes);
    let state = hash.lock()?;
    if !state.block_is(old) {
        // `block` is wiped and freed once the hash is unlocked.
        drop(state);
        return Ok(false);
    }
    state.state_mut(|e: &mut E| e.customize(n, s, k));
    let had = state.take_block();
    state.set_block(Some(block));
    drop(state);
    drop(had);
    Ok(true)
}

/// `BCryptSetProperty` on a hash object (D584 items 7 and 8, D592 item 5):
/// AES-GMAC's `IV`, cSHAKE's `FunctionNameString` and the
/// `CustomizationString` of cSHAKE and KMAC; a new N or S rebuilds the
/// object's initial state and restarts it.
pub fn set_property(h: HBcryptHash, set: &Set) -> u32 {
    let Some(hash) = Hash::named(h) else { return INVALID_HANDLE };
    if set.name.is_null() {
        return INVALID_PARAMETER;
    }
    let input = set.input;
    let what = state::find_property(units(set.name))
        .and_then(|p| ch::set_property(hash.kind, p, set.flags, input.is_null(), ptr::cb(input)));
    match what {
        Err(e) => e,
        Ok(SetHash::Iv) => {
            let mut iv = [0u8; 12];
            GuestSlice::new(input.ptr(), iv.len()).read_into(&mut iv);
            cng::with_engine!(hash.kind, E => set_iv::<E>(hash.object, &iv)).err().unwrap_or(SUCCESS)
        }
        Ok(which) => {
            let given = match ptr::copy_in(input) {
                Ok(g) => g,
                Err(e) => return e,
            };
            // Again when another thread customizes the hash meanwhile.
            loop {
                let old = match hash.object.look(|_| ()) {
                    Ok((b, ())) => b,
                    Err(e) => return e,
                };
                let (k, n, s) = if old.is_empty() { (&[][..], &[][..], &[][..]) } else { custom::parts(&old) };
                let parts = match which {
                    SetHash::FunctionName => [slice_of(k), slice_of(&given), slice_of(s)],
                    _ => [slice_of(k), slice_of(n), slice_of(&given)],
                };
                let Some(block) = new_block(parts) else { return NO_MEMORY };
                let size = custom::size(ptr::cb(parts[0]), ptr::cb(parts[1]), ptr::cb(parts[2]));
                let bytes = match ptr::copy_in(GuestSlice::new(block.start(), size as usize)) {
                    Ok(b) => b,
                    Err(e) => return e,
                };
                match cng::with_engine!(hash.kind, E => customize::<E>(hash.object, &old, block, &bytes)) {
                    Ok(true) => return SUCCESS,
                    Ok(false) => {}
                    Err(e) => return e,
                }
            }
        }
    }
}

// ------------------------------------------------------------ multi-hash

/// `NTSTATUS BCryptCreateMultiHash(BCRYPT_ALG_HANDLE hAlgorithm,
/// BCRYPT_HASH_HANDLE *phHash, ULONG nHashes, PUCHAR pbHashObject, ULONG
/// cbHashObject, PUCHAR pbSecret, ULONG cbSecret, ULONG dwFlags)` (D584
/// item 9, D586 item 5, D592 item 7): the handle; `nHashes` and the total
/// size, the flags, `phHash` and the buffer; then the algorithm (opened
/// with `BCRYPT_MULTI_FLAG`, or a plain hash's pseudo-handle) and the
/// secret. The `n` element states live in one process-heap block; the
/// object is always reusable.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptCreateMultiHash(
    alg: HBcryptAlg,
    out: GuestPtr<HBcryptHash>,
    n: u32,
    buffer: GuestPtr<u8>,
    cb_buffer: u32,
    secret: GuestPtr<u8>,
    cb_secret: u32,
    flags: u32,
) -> u32 {
    let (buffer, secret) = (ptr::buffer(buffer, cb_buffer), ptr::buffer(secret, cb_secret));
    if let Some(w) = router::of(alg) {
        return router::create_multi_hash(&w, out, n, buffer, secret, flags);
    }
    let (s, provider) = match algorithm(alg) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let pseudo = matches!(classify(alg), pseudo::Kind::Pseudo(_));
    let (per_object, per_element) = ch::multi_lengths(&s);
    let total = match ch::multi_size(per_object, per_element, n) {
        Ok(t) => t,
        Err(e) => return e,
    };
    if ch::create_flags(flags).is_err() || out.is_null() {
        return INVALID_PARAMETER;
    }
    let place = match ch::place(buffer.ptr().addr(), cb_buffer, total, ch::HASH_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let kind = match ch::multi_kind(&s, pseudo) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = ch::check_secret(kind, secret.is_null(), cb_secret) {
        return e;
    }
    if secret.is_null() && cb_secret != 0 {
        fault();
        return ACCESS_VIOLATION;
    }
    ptr::probe_read(secret);
    probe_place(place, ch::HEADER as u32);
    let key = match ptr::copy_in(secret) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let (_, size) = cng::kdf::multi_block(kind, n);
    let Some(states) = SecretBlock::new(size) else { return NO_MEMORY };
    let hash = match NewObject::<ObjectHeader>::new(place, buffer, total, Some(states)) {
        Ok(o) => o,
        Err(e) => return e,
    };
    let mut oflags = object_flag::REUSABLE | hash.allocated();
    if s.hmac() {
        oflags |= object_flag::HMAC;
    }
    ptr::keeping(key, |key| {
        hash.give(out, |hash| {
            hash.describe(Header {
                kind: object_kind::MULTI,
                alg: s.alg as u32,
                flags: oflags,
                used: ch::HEADER as u32,
                provider,
                count: n,
                extra: 0,
            });
            for i in 0..n {
                cng::with_engine!(kind, E => hash.init_element(i, || <E as Engine>::new(key)));
            }
        });
    });
    SUCCESS
}

fn element_update<E: Engine>(hash: Object, i: u32, data: &[u8]) -> Result<(), u32> {
    hash.lock()?.element_mut(i, |e: &mut E| e.update(data));
    Ok(())
}

/// Finish element `i` into `out` (its digest length): the value of a clone,
/// written while the object is not held; then the element restarts (D586 item 6).
fn element_finish<E: Engine>(hash: Object, kind: Kind, i: u32, out: GuestPtr<u8>) -> Result<(), u32> {
    let mut c = hash.lock()?.element_mut(i, |e: &mut E| e.clone());
    ch::output(kind, &mut c, false, kind.digest_len() as u64, write_out(out));
    // As in `end`, a destroyed one has given its value.
    if let Ok(states) = hash.lock() {
        states.element_mut(i, |e: &mut E| e.reset());
    }
    Ok(())
}

/// One operation of a program's array, a `BCRYPT_MULTI_HASH_OPERATION`.
struct Operation {
    element: u32,
    op: u32,
    buffer: GuestSlice<u8>,
}

impl Operation {
    fn read(at: GuestPtr<MultiHashOperation>) -> Operation {
        Operation {
            element: field!(at, MultiHashOperation.i_hash).read(),
            op: field!(at, MultiHashOperation.hash_operation).read(),
            buffer: ptr::buffer(
                ptr::read_pointer(field!(at, MultiHashOperation.pb_buffer)),
                field!(at, MultiHashOperation.cb_buffer).read(),
            ),
        }
    }

    /// The rules for the operation on an object of `elements` elements.
    fn check(&self, elements: u32, digest: usize) -> ch::OpCheck {
        ch::check_operation(self.element, self.op, ptr::cb(self.buffer), elements, digest)
    }
}

/// `NTSTATUS BCryptProcessMultiOperations(BCRYPT_HASH_HANDLE hHash,
/// BCRYPT_MULTI_OPERATION_TYPE operationType, PVOID pOperations, ULONG
/// cbOperations, ULONG dwFlags)` (D584 item 9, D592 item 4, D593): the
/// handle (a multi-hash), the arguments, then the whole array is checked
/// before any operation runs (the first refused operation in array order
/// decides; an index past the elements is a success with nothing applied);
/// then the operations run in order, a fault stopping the call there.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptProcessMultiOperations(
    h: HBcryptHash,
    op_type: u32,
    ops: GuestPtr<MultiHashOperation>,
    cb: u32,
    flags: u32,
) -> u32 {
    if let Some(w) = router::of(h) {
        return router::process_multi(&w, op_type, ops, cb, flags);
    }
    let Some(hash) = Hash::named(h) else { return INVALID_HANDLE };
    if hash.object.kind() != object_kind::MULTI {
        return INVALID_HANDLE;
    }
    let count = match ch::operations(op_type, ops.is_null(), cb, flags) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let n = hash.object.count;
    let digest = hash.kind.digest_len();
    for i in 0..count {
        match Operation::read(ops.add(i)).check(n, digest) {
            ch::OpCheck::Ok => {}
            ch::OpCheck::OutOfRange => return SUCCESS,
            ch::OpCheck::Refused(e) => return e,
        }
    }
    let mut buf = [0u8; ch::CHUNK];
    let mut status = SUCCESS;
    'operations: for i in 0..count {
        // Read again: the array is the program's, so each operation is
        // checked again before it touches an element.
        let o = Operation::read(ops.add(i));
        if o.check(n, digest) != ch::OpCheck::Ok {
            return INVALID_PARAMETER;
        }
        if o.op == ch::FINISH_HASH {
            if o.buffer.is_null() {
                fault();
                return ACCESS_VIOLATION;
            }
            let done = cng::with_engine!(hash.kind, E => element_finish::<E>(hash.object, hash.kind, o.element, o.buffer.ptr()));
            if let Err(e) = done {
                status = e;
                break;
            }
            continue;
        }
        if !o.buffer.is_empty() && o.buffer.is_null() {
            fault();
            return ACCESS_VIOLATION;
        }
        for chunk in o.buffer.chunks(ch::CHUNK) {
            let data = &mut buf[..chunk.len()];
            chunk.read_into(data);
            if let Err(e) = cng::with_engine!(hash.kind, E => element_update::<E>(hash.object, o.element, data)) {
                status = e;
                break 'operations;
            }
        }
    }
    ch::wipe(&mut buf);
    status
}

// ------------------------------------------------------------ BCryptDeriveKeyCapi

/// Is `target` an AES algorithm handle or pseudo-handle (D585 item 1)?
/// Any other value, NULL included, is not.
fn target_is_aes(target: HBcryptAlg) -> bool {
    algorithm(target).is_ok_and(|(s, _)| ch::is_aes(s.alg))
}

/// The key from `hash`: its value as a finish takes it, then
/// CryptDeriveKey's construction; written, then the object is finished or
/// (reusable) restarts (D585 item 3, D586 item 6).
fn capi<E: Engine>(hash: Hash, aes: bool, out: GuestSlice<u8>) -> u32 {
    let mut c = match snapshot::<E>(hash.object) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let dl = hash.kind.digest_len();
    let mut value = [0u8; 64];
    let mut at = 0;
    ch::output(hash.kind, &mut c, false, dl as u64, |b| {
        value[at..at + b.len()].copy_from_slice(b);
        at += b.len();
    });
    let mut key = [0u8; 128];
    let n = out.len();
    let expand = cng::kdf::capi_object_expands(hash.kind, n, aes);
    cng::kdf::capi_object(hash.kind, &value[..dl], expand, &mut key[..n]);
    ch::wipe(&mut value);
    out.copy_from(&key[..n]);
    ch::wipe(&mut key);
    end::<E>(hash);
    SUCCESS
}

/// `NTSTATUS BCryptDeriveKeyCapi(BCRYPT_HASH_HANDLE hHash,
/// BCRYPT_ALG_HANDLE hTargetAlg, PUCHAR pbDerivedKey, ULONG cbDerivedKey,
/// ULONG dwFlags)` (D585 items 1 and 3, D592 item 8, D593): the hash
/// handle; the flags and output (at most twice the digest length, 16 bytes
/// on AES-CMAC); then a multi-hash or finished object
/// `STATUS_INVALID_HANDLE`, AES-GMAC without its nonce
/// `STATUS_REQUEST_OUT_OF_SEQUENCE`. The value is taken as a finish takes
/// it; an AES target decides the expansion with the output length.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDeriveKeyCapi(
    h: HBcryptHash,
    target: HBcryptAlg,
    out: GuestPtr<u8>,
    cb: u32,
    flags: u32,
) -> u32 {
    let out = ptr::buffer(out, cb);
    // A routed hash (D645 item 5: router probe r3 `hash-capi`); an AES
    // target as for the primitive provider's hashes.
    if let Some(w) = router::of(h) {
        let aes = algorithm(target).is_ok_and(|(s, _)| cng::tables::ALGS[s.alg].name == "AES");
        return router::derive_key_capi(&w, aes, out, flags);
    }
    let Some(hash) = Hash::named(h) else { return INVALID_HANDLE };
    if let Err(e) = cng::kdf::capi_args(hash.kind, flags, out.is_null(), cb) {
        return e;
    }
    if let Err(e) = ch::check_live(hash.object.kind(), hash.object.flags) {
        return e;
    }
    let aes = target_is_aes(target);
    cng::with_engine!(hash.kind, E => capi::<E>(hash, aes, out))
}
