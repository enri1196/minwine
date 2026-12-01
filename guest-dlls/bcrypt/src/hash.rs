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
//! - The header's busy word is held only around reads and writes of the
//!   object itself, never across caller memory (D586 item 6): input is
//!   copied to the stack in chunks, an output is computed from a clone and
//!   committed after the caller's buffer was written.
//! - A multi-hash object (slice 2c, `BCryptCreateMultiHash` and
//!   `BCryptProcessMultiOperations`) is the header alone in its buffer; its
//!   element states live in one process-heap block it owns (D586 item 5).
//! - `BCryptDeriveKeyCapi` takes an object's value as a finish does
//!   (D585 items 1 and 3, D592 item 8, D593).
//! - The caller's memory an object or a block is built from is touched
//!   before anything is allocated, so a fault leaks nothing (D593).
//! - Every status is Windows' as native runs r2 and r4 show it (D584,
//!   D592); the rules are `cng::hash`'s and `cng::kdf`'s.

use crate::imports as im;
use crate::ptr;
use crate::{process_heap, provider_object, tag_at, units};
use cng::hash::{self as ch, Engine, Kind, Place, SetHash, custom, field, object_flag, object_kind};
use cng::pseudo::{self, Kind as Handle};
use cng::state::{self, State};
use cng::status::*;
use cng::tag;

/// A live-looking hash object: its tag, alignment, kind word and algorithm.
#[derive(Clone, Copy)]
struct Obj {
    h: u64,
    kind: Kind,
    okind: u32,
    flags: u32,
}

impl Obj {
    fn alg(&self) -> usize {
        self.kind.alg()
    }

    fn hmac(&self) -> bool {
        self.flags & object_flag::HMAC != 0
    }

    fn reusable(&self) -> bool {
        self.flags & object_flag::REUSABLE != 0
    }

    /// The `ObjectLength` of the algorithm and open the object was made from.
    fn object_length(&self) -> u32 {
        let open = if self.hmac() { cng::open::flags::HMAC } else { 0 };
        ch::object_length(&State::open(self.alg(), open))
    }
}

/// The hash object at `h` (not NULL): its tag is read first, so an unmapped
/// `h` faults as on Windows (D584 item 4); a wrong tag, a misaligned value
/// or an unknown algorithm is `None`.
fn object(h: u64) -> Option<Obj> {
    if tag_at(h) != tag::HASH || !h.is_multiple_of(16) {
        return None;
    }
    let flags = ptr::load_u32(h + field::FLAGS);
    let kind = Kind::of(ptr::load_u32(h + field::ALG) as usize, flags & object_flag::HMAC != 0)?;
    Some(Obj { h, kind, okind: ptr::load_u32(h + field::KIND), flags })
}

/// Is the value at `h` (a pointer, not a pseudo-handle) a hash object? For
/// the property functions, which take every kind of handle.
pub fn is_hash(h: u64) -> bool {
    pseudo::classify(h) == Handle::Pointer && tag_at(h) == tag::HASH
}

fn lock(h: u64) {
    while !ptr::cas_u32(h + field::BUSY, 0, 1) {
        im::NtYieldExecution();
    }
}

fn unlock(h: u64) {
    ptr::store_u32(h + field::BUSY, 0);
}

/// The state of the object at `h` (its busy word held).
fn st<'a, E: Engine>(h: u64) -> &'a mut E {
    ptr::state::<E>(h + field::STATE, h + u64::from(ptr::load_u32(h + field::USED)))
}

/// Raise `STATUS_ACCESS_VIOLATION` as Windows' read of a NULL pointer with
/// a length does (D584 items 3, 4 and 6); a NULL slice is never formed.
fn fault() {
    im::RtlRaiseStatus(ACCESS_VIOLATION);
}

fn wipe_free(block: u64, size: u64) {
    ch::wipe(ptr::bytes_mut(block, size as usize));
    im::RtlFreeHeap(process_heap(), 0, block);
}

/// The size of a CSHAKE or KMAC object's key, N and S block.
fn block_size(block: u64) -> u64 {
    let l = |o| ptr::load_u32(block + o);
    custom::size(l(custom::KEY_LEN), l(custom::N_LEN), l(custom::S_LEN))
}

/// A new key, N and S block: `key`, `n`, `s` each either bytes of the old
/// block or caller memory (address, length). 0 when the heap is exhausted.
fn new_block(parts: [(u64, u32); 3]) -> u64 {
    let size = custom::size(parts[0].1, parts[1].1, parts[2].1);
    let b = im::RtlAllocateHeap(process_heap(), 0, size);
    if b == 0 {
        return 0;
    }
    let head = custom::header(parts[0].1, parts[1].1, parts[2].1);
    ptr::copy(b, head.as_ptr() as u64, custom::HEADER);
    let mut at = b + custom::HEADER;
    for (src, len) in parts {
        if len != 0 {
            ptr::copy(at, src, u64::from(len));
        }
        at += u64::from(len);
    }
    b
}

/// The key, N and S of block `b` (empty when there is none).
fn block_parts<'a>(b: u64) -> (&'a [u8], &'a [u8], &'a [u8]) {
    if b == 0 { (&[], &[], &[]) } else { custom::parts(ptr::bytes(b, block_size(b) as usize)) }
}

fn init_state<E: Engine>(h: u64, end: u64, secret: &[u8]) {
    ptr::init::<E>(h + field::STATE, end, E::new(secret));
}

/// `NTSTATUS BCryptCreateHash(BCRYPT_ALG_HANDLE hAlgorithm, BCRYPT_HASH_HANDLE
/// *phHash, PUCHAR pbHashObject, ULONG cbHashObject, PUCHAR pbSecret, ULONG
/// cbSecret, ULONG dwFlags)` (D584 item 3, D592 item 3): the handle, then
/// `phHash`, the buffer, the flags and the secret.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptCreateHash(
    alg: u64,
    out: u64,
    buffer: u64,
    cb_buffer: u32,
    secret: u64,
    cb_secret: u32,
    flags: u32,
) -> u32 {
    if let Some(w) = crate::router::of(alg) {
        return crate::router::create_hash(&w, out, buffer, cb_buffer, secret, cb_secret, flags);
    }
    let (s, provider, pseudo) = match pseudo::classify(alg) {
        Handle::Null | Handle::Unknown => return INVALID_HANDLE,
        Handle::Pseudo(s) => (s, provider_object(), true),
        Handle::Pointer => match crate::object(alg) {
            Ok(s) => (s, alg, false),
            Err(e) => return e,
        },
    };
    let kind = match ch::hash_kind(&s) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if out == 0 {
        return INVALID_PARAMETER;
    }
    let object_length = ch::object_length(&s);
    let place = match ch::place(buffer, cb_buffer, object_length, ch::HASH_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let create_reusable = match ch::create_flags(flags) {
        Ok(r) => r,
        Err(e) => return e,
    };
    if let Err(e) = ch::check_secret(kind, secret == 0, cb_secret) {
        return e;
    }
    if secret == 0 && cb_secret != 0 {
        fault();
        return ACCESS_VIOLATION;
    }
    // The caller's secret and buffer are touched before anything is
    // allocated, so a fault there leaks no key block (D593).
    ptr::probe_read(secret, u64::from(cb_secret));
    if let Place::Caller(h) = place {
        ptr::probe_write(h, kind.footprint() as u64);
    }
    let block = if kind.custom_block() {
        let b = new_block([(secret, cb_secret), (0, 0), (0, 0)]);
        if b == 0 {
            return NO_MEMORY;
        }
        b
    } else {
        0
    };
    let (h, mut oflags) = match place {
        Place::Caller(h) => (h, 0),
        Place::Heap => {
            let p = im::RtlAllocateHeap(process_heap(), 0, u64::from(object_length));
            if p == 0 {
                if block != 0 {
                    wipe_free(block, block_size(block));
                }
                return NO_MEMORY;
            }
            (p, object_flag::PROVIDER_ALLOCATED)
        }
    };
    if s.hmac() {
        oflags |= object_flag::HMAC;
    }
    if ch::reusable(&s, pseudo, create_reusable) {
        oflags |= object_flag::REUSABLE;
    }
    let used = kind.footprint() as u32;
    ptr::store_u32(h + field::TAG, 0);
    ptr::store_u32(h + field::KIND, object_kind::SINGLE);
    ptr::store_u32(h + field::ALG, s.alg as u32);
    ptr::store_u32(h + field::FLAGS, oflags);
    ptr::store_u32(h + field::BUSY, 0);
    ptr::store_u32(h + field::USED, used);
    ptr::store_u64(h + field::PROVIDER, provider);
    ptr::store_u64(h + field::BLOCK, block);
    ptr::store_u32(h + field::COUNT, 0);
    ptr::store_u32(h + field::EXTRA, 0);
    let key = if block != 0 { block_parts(block).0 } else { ptr::bytes(secret, cb_secret as usize) };
    let end = h + u64::from(used);
    cng::with_engine!(kind, E => init_state::<E>(h, end, key));
    // The tag last: the object is a handle only once it is whole.
    ptr::store_u32(h + field::TAG, tag::HASH);
    ptr::write_u64(out, h);
    SUCCESS
}

fn ready<E: Engine>(h: u64) -> bool {
    lock(h);
    let r = st::<E>(h).ready();
    unlock(h);
    r
}

fn update<E: Engine>(h: u64, data: &[u8]) {
    lock(h);
    st::<E>(h).update(data);
    unlock(h);
}

/// `NTSTATUS BCryptHashData(BCRYPT_HASH_HANDLE hHash, PUCHAR pbInput, ULONG
/// cbInput, ULONG dwFlags)` (D584 item 4, D592 item 4): flags before the
/// input; a finished object `STATUS_INVALID_HANDLE`; AES-GMAC without its
/// nonce `STATUS_REQUEST_OUT_OF_SEQUENCE`; after an XOF's partial output
/// the object restarts.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptHashData(h: u64, input: u64, len: u32, flags: u32) -> u32 {
    if let Some(w) = crate::router::of(h) {
        return crate::router::hash_data(&w, input, len, flags);
    }
    if h == 0 {
        return INVALID_HANDLE;
    }
    let Some(o) = object(h) else { return INVALID_HANDLE };
    if let Err(e) = ch::check_flags_zero(flags) {
        return e;
    }
    if let Err(e) = ch::check_live(o.okind, o.flags) {
        return e;
    }
    if !cng::with_engine!(o.kind, E => ready::<E>(h)) {
        return REQUEST_OUT_OF_SEQUENCE;
    }
    if len == 0 {
        return SUCCESS;
    }
    if input == 0 {
        fault();
        return ACCESS_VIOLATION;
    }
    let mut buf = [0u8; ch::CHUNK];
    let mut done = 0u64;
    while done < u64::from(len) {
        let n = (u64::from(len) - done).min(ch::CHUNK as u64) as usize;
        ptr::copy(buf.as_mut_ptr() as u64, input + done, n as u64);
        cng::with_engine!(o.kind, E => update::<E>(h, &buf[..n]));
        done += n as u64;
    }
    ch::wipe(&mut buf);
    SUCCESS
}

/// Finish (or, `partial`, extract from) the object at `h` into `out`.
fn finish<E: Engine>(o: Obj, partial: bool, out: u64, cb: u32) -> u32 {
    let h = o.h;
    lock(h);
    if !st::<E>(h).ready() {
        unlock(h);
        return REQUEST_OUT_OF_SEQUENCE;
    }
    let mut c = st::<E>(h).clone();
    unlock(h);
    let mut at = out;
    ch::output(o.kind, &mut c, partial, u64::from(cb), |b| {
        ptr::copy(at, b.as_ptr() as u64, b.len() as u64);
        at += b.len() as u64;
    });
    lock(h);
    if partial {
        *st::<E>(h) = c;
    } else if o.reusable() {
        st::<E>(h).reset();
    } else {
        let f = ptr::load_u32(h + field::FLAGS);
        ptr::store_u32(h + field::FLAGS, f | object_flag::FINISHED);
    }
    unlock(h);
    SUCCESS
}

/// `NTSTATUS BCryptFinishHash(BCRYPT_HASH_HANDLE hHash, PUCHAR pbOutput,
/// ULONG cbOutput, ULONG dwFlags)` (D584 item 4, D592 item 4): flags and
/// output first, nothing written on a refusal; the digest length exactly,
/// or any length for an XOF, whose `BCRYPT_HASH_DONT_RESET_FLAG` output
/// keeps the object squeezing; then a reusable object restarts and another
/// is finished.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptFinishHash(h: u64, out: u64, cb: u32, flags: u32) -> u32 {
    if let Some(w) = crate::router::of(h) {
        return crate::router::finish_hash(&w, out, cb, flags);
    }
    if h == 0 {
        return INVALID_HANDLE;
    }
    let Some(o) = object(h) else { return INVALID_HANDLE };
    let partial = match ch::finish_args(o.kind, flags, out == 0, cb) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if let Err(e) = ch::check_live(o.okind, o.flags) {
        return e;
    }
    cng::with_engine!(o.kind, E => finish::<E>(o, partial, out, cb))
}

fn duplicate<E: Engine>(src: u64, dst: u64, end: u64) {
    lock(src);
    let c = st::<E>(src).clone();
    ptr::init::<E>(dst + field::STATE, end, c);
    unlock(src);
}

/// `NTSTATUS BCryptDuplicateHash(BCRYPT_HASH_HANDLE hHash, BCRYPT_HASH_HANDLE
/// *phNewHash, PUCHAR pbHashObject, ULONG cbHashObject, ULONG dwFlags)`
/// (D584 item 5, D592 item 3): the copy keeps the reusable and finished
/// state, the key, a nonce, N and S, and an XOF's position.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDuplicateHash(h: u64, out: u64, buffer: u64, cb_buffer: u32, flags: u32) -> u32 {
    if let Some(w) = crate::router::of(h) {
        return crate::router::duplicate_hash(&w, out, buffer, cb_buffer, flags);
    }
    if h == 0 {
        return INVALID_HANDLE;
    }
    let Some(o) = object(h) else { return INVALID_HANDLE };
    if o.okind != object_kind::SINGLE || out == 0 {
        return INVALID_PARAMETER;
    }
    let object_length = o.object_length();
    let place = match ch::place(buffer, cb_buffer, object_length, ch::HASH_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if flags != 0 {
        return INVALID_PARAMETER;
    }
    if let Place::Caller(d) = place {
        ptr::probe_write(d, u64::from(ptr::load_u32(h + field::USED)));
    }
    let old_block = ptr::load_u64(h + field::BLOCK);
    let block = if old_block != 0 {
        let size = block_size(old_block);
        let b = im::RtlAllocateHeap(process_heap(), 0, size);
        if b == 0 {
            return NO_MEMORY;
        }
        ptr::copy(b, old_block, size);
        b
    } else {
        0
    };
    let (d, alloc) = match place {
        Place::Caller(d) => (d, 0),
        Place::Heap => {
            let p = im::RtlAllocateHeap(process_heap(), 0, u64::from(object_length));
            if p == 0 {
                if block != 0 {
                    wipe_free(block, block_size(block));
                }
                return NO_MEMORY;
            }
            (p, object_flag::PROVIDER_ALLOCATED)
        }
    };
    let used = ptr::load_u32(h + field::USED);
    ptr::store_u32(d + field::TAG, 0);
    ptr::store_u32(d + field::KIND, object_kind::SINGLE);
    ptr::store_u32(d + field::ALG, ptr::load_u32(h + field::ALG));
    ptr::store_u32(d + field::BUSY, 0);
    ptr::store_u32(d + field::USED, used);
    ptr::store_u64(d + field::PROVIDER, ptr::load_u64(h + field::PROVIDER));
    ptr::store_u64(d + field::BLOCK, block);
    ptr::store_u32(d + field::COUNT, 0);
    ptr::store_u32(d + field::EXTRA, 0);
    let end = d + u64::from(used);
    cng::with_engine!(o.kind, E => duplicate::<E>(h, d, end));
    let f = ptr::load_u32(h + field::FLAGS) & !object_flag::PROVIDER_ALLOCATED;
    ptr::store_u32(d + field::FLAGS, f | alloc);
    ptr::store_u32(d + field::TAG, tag::HASH);
    ptr::write_u64(out, d);
    SUCCESS
}

/// `NTSTATUS BCryptDestroyHash(BCRYPT_HASH_HANDLE hHash)` (D581 item 5,
/// D584 item 4): NULL, another object or a destroyed one is
/// `STATUS_INVALID_PARAMETER`; the tag is cleared first, then the bytes
/// the object used and its block (a CSHAKE or KMAC object's key, N and S,
/// or a multi-hash object's element states, D586 item 5) are wiped, and a
/// provider object freed.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDestroyHash(h: u64) -> u32 {
    if let Some(w) = crate::router::of(h) {
        return crate::router::destroy_hash(&w);
    }
    if h == 0 || tag_at(h) != tag::HASH || !h.is_multiple_of(16) {
        return INVALID_PARAMETER;
    }
    if !ptr::cas_u32(h + field::TAG, tag::HASH, 0) {
        return INVALID_PARAMETER;
    }
    let used = ptr::load_u32(h + field::USED);
    let flags = ptr::load_u32(h + field::FLAGS);
    let block = ptr::load_u64(h + field::BLOCK);
    if block != 0 {
        let multi = ptr::load_u32(h + field::KIND) == object_kind::MULTI;
        let kind = Kind::of(ptr::load_u32(h + field::ALG) as usize, flags & object_flag::HMAC != 0);
        let size = match kind {
            Some(k) if multi => cng::kdf::multi_block(k, ptr::load_u32(h + field::COUNT)).1,
            _ => block_size(block),
        };
        wipe_free(block, size);
    }
    ch::wipe(ptr::bytes_mut(h, used as usize));
    if flags & object_flag::PROVIDER_ALLOCATED != 0 {
        im::RtlFreeHeap(process_heap(), 0, h);
    }
    SUCCESS
}

/// The one-shot hash on `bcrypt.dll`'s stack (D581 item 3): wiped when
/// dropped (D586 item 1).
fn oneshot<E: Engine>(kind: Kind, secret: &[u8], input: u64, len: u32, out: u64, cb: u32) -> u32 {
    let mut e = E::new(secret);
    let mut done = 0u64;
    while done < u64::from(len) {
        let n = (u64::from(len) - done).min(ch::CHUNK as u64) as usize;
        e.update(ptr::bytes(input + done, n));
        done += n as u64;
    }
    if let Err(err) = ch::finish_args(kind, 0, out == 0, cb) {
        return err;
    }
    let mut at = out;
    ch::output(kind, &mut e, false, u64::from(cb), |b| {
        ptr::copy(at, b.as_ptr() as u64, b.len() as u64);
        at += b.len() as u64;
    });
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
    alg: u64,
    secret: u64,
    cb_secret: u32,
    input: u64,
    cb_input: u32,
    out: u64,
    cb_out: u32,
) -> u32 {
    if let Some(w) = crate::router::of(alg) {
        return crate::router::hash(&w, secret, cb_secret, input, cb_input, out, cb_out);
    }
    let s = match crate::handle(alg) {
        Ok((s, _)) => s,
        Err(e) => return e,
    };
    let kind = match ch::hash_kind(&s) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = ch::check_secret(kind, secret == 0, cb_secret) {
        return e;
    }
    if kind == Kind::Gmac {
        return REQUEST_OUT_OF_SEQUENCE;
    }
    if (secret == 0 && cb_secret != 0) || (input == 0 && cb_input != 0) {
        fault();
        return ACCESS_VIOLATION;
    }
    let key = ptr::bytes(secret, cb_secret as usize);
    cng::with_engine!(kind, E => oneshot::<E>(kind, key, input, cb_input, out, cb_out))
}

/// `BCryptGetProperty` on a hash object (D584 item 7, D592 item 6).
pub fn get_property(h: u64, name: u64, output: u64, cb_output: u32, result: u64, flags: u32) -> u32 {
    let Some(o) = object(h) else { return INVALID_HANDLE };
    let provider = ptr::load_u64(h + field::PROVIDER);
    let g = ch::get(
        o.alg(),
        o.hmac(),
        o.reusable(),
        provider,
        units(name),
        name == 0,
        result == 0,
        output == 0,
        cb_output,
        flags,
    );
    if let Some(n) = g.size {
        ptr::write_u32(result, n);
    }
    if let Some(answer) = g.answer {
        answer.write(output, ptr::bytes_mut(output, answer.size() as usize));
    }
    g.status
}

fn set_iv<E: Engine>(h: u64, iv: &[u8]) {
    lock(h);
    st::<E>(h).set_iv(iv);
    unlock(h);
}

fn customize<E: Engine>(h: u64, block: u64) {
    let (k, n, s) = block_parts(block);
    lock(h);
    st::<E>(h).customize(n, s, k);
    ptr::store_u64(h + field::BLOCK, block);
    unlock(h);
}

/// `BCryptSetProperty` on a hash object (D584 items 7 and 8, D592 item 5):
/// AES-GMAC's `IV`, cSHAKE's `FunctionNameString` and the
/// `CustomizationString` of cSHAKE and KMAC; a new N or S rebuilds the
/// object's initial state and restarts it.
pub fn set_property(h: u64, name: u64, input: u64, cb_input: u32, flags: u32) -> u32 {
    let Some(o) = object(h) else { return INVALID_HANDLE };
    if name == 0 {
        return INVALID_PARAMETER;
    }
    let set = state::find_property(units(name)).and_then(|p| ch::set_property(o.kind, p, flags, input == 0, cb_input));
    match set {
        Err(e) => e,
        Ok(SetHash::Iv) => {
            let mut iv = [0u8; 12];
            ptr::copy(iv.as_mut_ptr() as u64, input, 12);
            cng::with_engine!(o.kind, E => set_iv::<E>(h, &iv));
            SUCCESS
        }
        Ok(which) => {
            let old = ptr::load_u64(h + field::BLOCK);
            let len = |off| if old == 0 { 0 } else { ptr::load_u32(old + off) };
            let (kl, nl, sl) = (len(custom::KEY_LEN), len(custom::N_LEN), len(custom::S_LEN));
            let at = old + custom::HEADER;
            let given = (if cb_input == 0 { 0 } else { input }, cb_input);
            // Touched before the new block is allocated (D593).
            ptr::probe_read(given.0, u64::from(cb_input));
            let parts = match which {
                SetHash::FunctionName => [(at, kl), given, (at + u64::from(kl + nl), sl)],
                _ => [(at, kl), (at + u64::from(kl), nl), given],
            };
            let block = new_block(parts);
            if block == 0 {
                return NO_MEMORY;
            }
            cng::with_engine!(o.kind, E => customize::<E>(h, block));
            if old != 0 {
                wipe_free(old, block_size(old));
            }
            SUCCESS
        }
    }
}

// ------------------------------------------------------------ multi-hash

/// Build element `i` of a multi-hash block in place.
fn init_element<E: Engine>(at: u64, end: u64, secret: &[u8]) {
    ptr::init::<E>(at, end, E::new(secret));
}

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
    alg: u64,
    out: u64,
    n: u32,
    buffer: u64,
    cb_buffer: u32,
    secret: u64,
    cb_secret: u32,
    flags: u32,
) -> u32 {
    if let Some(w) = crate::router::of(alg) {
        return crate::router::create_multi_hash(&w, out, n, buffer, cb_buffer, secret, cb_secret, flags);
    }
    let (s, provider, pseudo) = match pseudo::classify(alg) {
        Handle::Null | Handle::Unknown => return INVALID_HANDLE,
        Handle::Pseudo(s) => (s, provider_object(), true),
        Handle::Pointer => match crate::object(alg) {
            Ok(s) => (s, alg, false),
            Err(e) => return e,
        },
    };
    let (per_object, per_element) = ch::multi_lengths(&s);
    let total = match ch::multi_size(per_object, per_element, n) {
        Ok(t) => t,
        Err(e) => return e,
    };
    if ch::create_flags(flags).is_err() || out == 0 {
        return INVALID_PARAMETER;
    }
    let place = match ch::place(buffer, cb_buffer, total, ch::HASH_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let kind = match ch::multi_kind(&s, pseudo) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = ch::check_secret(kind, secret == 0, cb_secret) {
        return e;
    }
    if secret == 0 && cb_secret != 0 {
        fault();
        return ACCESS_VIOLATION;
    }
    ptr::probe_read(secret, u64::from(cb_secret));
    if let Place::Caller(h) = place {
        ptr::probe_write(h, ch::HEADER);
    }
    let (stride, size) = cng::kdf::multi_block(kind, n);
    let block = im::RtlAllocateHeap(process_heap(), 0, size);
    if block == 0 {
        return NO_MEMORY;
    }
    let (h, mut oflags) = match place {
        Place::Caller(h) => (h, object_flag::REUSABLE),
        Place::Heap => {
            let p = im::RtlAllocateHeap(process_heap(), 0, u64::from(total));
            if p == 0 {
                im::RtlFreeHeap(process_heap(), 0, block);
                return NO_MEMORY;
            }
            (p, object_flag::REUSABLE | object_flag::PROVIDER_ALLOCATED)
        }
    };
    if s.hmac() {
        oflags |= object_flag::HMAC;
    }
    let key = ptr::bytes(secret, cb_secret as usize);
    for i in 0..u64::from(n) {
        cng::with_engine!(kind, E => init_element::<E>(block + i * stride, block + size, key));
    }
    ptr::store_u32(h + field::TAG, 0);
    ptr::store_u32(h + field::KIND, object_kind::MULTI);
    ptr::store_u32(h + field::ALG, s.alg as u32);
    ptr::store_u32(h + field::FLAGS, oflags);
    ptr::store_u32(h + field::BUSY, 0);
    ptr::store_u32(h + field::USED, ch::HEADER as u32);
    ptr::store_u64(h + field::PROVIDER, provider);
    ptr::store_u64(h + field::BLOCK, block);
    ptr::store_u32(h + field::COUNT, n);
    ptr::store_u32(h + field::EXTRA, 0);
    ptr::store_u32(h + field::TAG, tag::HASH);
    ptr::write_u64(out, h);
    SUCCESS
}

/// Element `i`'s state (the object's busy word held).
fn element<'a, E: Engine>(h: u64, i: u32) -> &'a mut E {
    let block = ptr::load_u64(h + field::BLOCK);
    let n = ptr::load_u32(h + field::COUNT);
    let stride = core::mem::size_of::<E>() as u64;
    ptr::state::<E>(block + u64::from(i) * stride, block + u64::from(n) * stride)
}

fn element_update<E: Engine>(h: u64, i: u32, data: &[u8]) {
    lock(h);
    element::<E>(h, i).update(data);
    unlock(h);
}

/// Finish element `i` into `out` (its digest length): the value of a clone,
/// written outside the busy word; then the element restarts (D586 item 6).
fn element_finish<E: Engine>(h: u64, kind: Kind, i: u32, out: u64) {
    lock(h);
    let mut c = element::<E>(h, i).clone();
    unlock(h);
    let mut at = out;
    ch::output(kind, &mut c, false, kind.digest_len() as u64, |b| {
        ptr::copy(at, b.as_ptr() as u64, b.len() as u64);
        at += b.len() as u64;
    });
    lock(h);
    element::<E>(h, i).reset();
    unlock(h);
}

/// Operation `i` of the array at `ops`: (`iHash`, `hashOperation`,
/// `pbBuffer`, `cbBuffer`), `BCRYPT_MULTI_HASH_OPERATION`'s 24-byte layout.
fn operation(ops: u64, i: usize) -> (u32, u32, u64, u32) {
    let a = ops + (i as u64) * u64::from(ch::OPERATION_SIZE);
    (ptr::read_u32(a), ptr::read_u32(a + 4), ptr::read_u64(a + 8), ptr::read_u32(a + 16))
}

/// `NTSTATUS BCryptProcessMultiOperations(BCRYPT_HASH_HANDLE hHash,
/// BCRYPT_MULTI_OPERATION_TYPE operationType, PVOID pOperations, ULONG
/// cbOperations, ULONG dwFlags)` (D584 item 9, D592 item 4, D593): the
/// handle (a multi-hash), the arguments, then the whole array is checked
/// before any operation runs (the first refused operation in array order
/// decides; an index past the elements is a success with nothing applied);
/// then the operations run in order, a fault stopping the call there.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptProcessMultiOperations(h: u64, op_type: u32, ops: u64, cb: u32, flags: u32) -> u32 {
    if let Some(w) = crate::router::of(h) {
        return crate::router::process_multi(&w, op_type, ops, cb, flags);
    }
    if h == 0 {
        return INVALID_HANDLE;
    }
    let Some(o) = object(h) else { return INVALID_HANDLE };
    if o.okind != object_kind::MULTI {
        return INVALID_HANDLE;
    }
    let count = match ch::operations(op_type, ops == 0, cb, flags) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let n = ptr::load_u32(h + field::COUNT);
    let digest = o.kind.digest_len();
    for i in 0..count {
        let (ih, op, _, cbb) = operation(ops, i);
        match ch::check_operation(ih, op, cbb, n, digest) {
            ch::OpCheck::Ok => {}
            ch::OpCheck::OutOfRange => return SUCCESS,
            ch::OpCheck::Refused(e) => return e,
        }
    }
    let mut buf = [0u8; ch::CHUNK];
    for i in 0..count {
        // Read again: the array is the program's, so each operation is
        // checked again before it touches an element.
        let (ih, op, b, cbb) = operation(ops, i);
        if ch::check_operation(ih, op, cbb, n, digest) != ch::OpCheck::Ok {
            return INVALID_PARAMETER;
        }
        if op == ch::FINISH_HASH {
            if b == 0 {
                fault();
                return ACCESS_VIOLATION;
            }
            cng::with_engine!(o.kind, E => element_finish::<E>(h, o.kind, ih, b));
            continue;
        }
        if cbb != 0 && b == 0 {
            fault();
            return ACCESS_VIOLATION;
        }
        let mut done = 0u64;
        while done < u64::from(cbb) {
            let k = (u64::from(cbb) - done).min(ch::CHUNK as u64) as usize;
            ptr::copy(buf.as_mut_ptr() as u64, b + done, k as u64);
            cng::with_engine!(o.kind, E => element_update::<E>(h, ih, &buf[..k]));
            done += k as u64;
        }
    }
    ch::wipe(&mut buf);
    SUCCESS
}

// ------------------------------------------------------------ BCryptDeriveKeyCapi

/// Is `target` an AES algorithm handle or pseudo-handle (D585 item 1)?
/// Any other value, NULL included, is not.
fn target_is_aes(target: u64) -> bool {
    match pseudo::classify(target) {
        Handle::Pseudo(s) => ch::is_aes(s.alg),
        Handle::Pointer => crate::object(target).is_ok_and(|s| ch::is_aes(s.alg)),
        _ => false,
    }
}

/// The key from the object at `h`: its value as a finish takes it, then
/// CryptDeriveKey's construction; written, then the object is finished or
/// (reusable) restarts (D585 item 3, D586 item 6).
fn capi<E: Engine>(o: Obj, aes: bool, out: u64, cb: u32) -> u32 {
    let h = o.h;
    lock(h);
    if !st::<E>(h).ready() {
        unlock(h);
        return REQUEST_OUT_OF_SEQUENCE;
    }
    let mut c = st::<E>(h).clone();
    unlock(h);
    let dl = o.kind.digest_len();
    let mut value = [0u8; 64];
    let mut at = 0;
    ch::output(o.kind, &mut c, false, dl as u64, |b| {
        value[at..at + b.len()].copy_from_slice(b);
        at += b.len();
    });
    let mut key = [0u8; 128];
    let n = cb as usize;
    let expand = cng::kdf::capi_object_expands(o.kind, n, aes);
    cng::kdf::capi_object(o.kind, &value[..dl], expand, &mut key[..n]);
    ch::wipe(&mut value);
    ptr::copy(out, key.as_ptr() as u64, u64::from(cb));
    ch::wipe(&mut key);
    lock(h);
    if o.reusable() {
        st::<E>(h).reset();
    } else {
        let f = ptr::load_u32(h + field::FLAGS);
        ptr::store_u32(h + field::FLAGS, f | object_flag::FINISHED);
    }
    unlock(h);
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
pub extern "system" fn BCryptDeriveKeyCapi(h: u64, target: u64, out: u64, cb: u32, flags: u32) -> u32 {
    // A routed hash (D645 item 5: router probe r3 `hash-capi`); an AES
    // target as for the primitive provider's hashes.
    if let Some(w) = crate::router::of(h) {
        let aes = target != 0 && crate::handle(target).is_ok_and(|(s, _)| cng::tables::ALGS[s.alg].name == "AES");
        return crate::router::derive_key_capi(&w, aes, out, cb, flags);
    }
    if h == 0 {
        return INVALID_HANDLE;
    }
    let Some(o) = object(h) else { return INVALID_HANDLE };
    if let Err(e) = cng::kdf::capi_args(o.kind, flags, out == 0, cb) {
        return e;
    }
    if let Err(e) = ch::check_live(o.okind, o.flags) {
        return e;
    }
    let aes = target_is_aes(target);
    cng::with_engine!(o.kind, E => capi::<E>(o, aes, out, cb))
}
