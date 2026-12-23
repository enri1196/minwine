//! Key derivation (M9 Task 36, D579, D581, D582, D585, D586, D592, D593):
//! `BCryptDeriveKeyPBKDF2`, `BCryptKeyDerivation`, and the KDF keys' row of
//! [`crate::key`]'s per-kind table (Task 37, D608 item 4, D613): creation,
//! destruction, duplication, the secret for `BCRYPT_KEY_DATA_BLOB`, and the
//! answers to `BCryptGetProperty` and `BCryptSetProperty`.
//!
//! - A KDF key is a `cng::kdf::KdfKey` object in the caller's buffer or a
//!   process-heap block of `ObjectLength` (702) bytes, the handle 16-aligned;
//!   its secret is copied into a process-heap block of its exact length,
//!   wiped and freed at destroy (D581 item 7).
//! - A derivation copies the key's secret (or HKDF's PRK) and the list's
//!   buffers it reads into one process-heap block, after touching every
//!   range of the caller's it reads or writes, and derives into the
//!   caller's output (D586 item 6, D593); the block is wiped and freed.
//! - The rules are `cng::kdf`'s, Windows' as native runs r2 and r4 show
//!   them (D585, D592).

use crate::imports::{self as im, SecretBlock};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::{NewObject, free_object, head_kind, head_tag, header, lock, tag_at, units};
use alloc::vec::Vec;
use cng::hash::{self as ch, ObjectHeader, Place, object_flag, object_kind};
use cng::kdf::{self as ck, BCryptBuffer, BCryptBufferDesc, Hkdf, Kdf, KdfKey, List, Param, Prf, SetKey};
use cng::state::{self, State};
use cng::status::*;
use cng::tag;
use guest_common::field;
use nt_types::Ptr;

/// The KDF key object at `h` (its header's kind checked by the caller), in
/// the caller's buffer or a process-heap block: reached through field
/// addresses only (D688 rule 1).
fn kdf_key(h: u64) -> GuestPtr<KdfKey> {
    GuestPtr::new(h)
}

fn fault() {
    im::RtlRaiseStatus(ACCESS_VIOLATION);
}

/// A block of `len` secret bytes, none for 0; `STATUS_NO_MEMORY` if the
/// heap refuses.
fn secret_block(len: u64) -> Result<Option<SecretBlock>, u32> {
    if len == 0 {
        return Ok(None);
    }
    SecretBlock::new(len).map(Some).ok_or(NO_MEMORY)
}

/// The KDF key at `h` (not NULL): its tag is read first, so an unmapped
/// value faults (a pseudo-handle value too, as on Windows, D585 item 5);
/// another object, a misaligned value or a destroyed key is `None`.
fn key_object(h: u64) -> Option<Kdf> {
    if tag_at(h) != tag::KEY || !h.is_multiple_of(16) || ptr::load_u32(head_kind(h).addr()) != object_kind::KDF_KEY {
        return None;
    }
    Kdf::of_alg(ptr::load_u32(field!(header(h), ObjectHeader.alg).addr()) as usize)
}

/// The key's HKDF state (its busy word held).
fn hkdf_state(h: u64) -> Hkdf {
    let f = ptr::load_u32(field!(header(h), ObjectHeader.flags).addr());
    Hkdf {
        prf: Prf::from_code(ptr::load_u32(field!(header(h), ObjectHeader.extra).addr())),
        finalized: f & object_flag::HKDF_FINAL != 0,
        prk_is_secret: f & object_flag::HKDF_PRK_IS_SECRET != 0,
    }
}

/// `BCryptGenerateSymmetricKey` on a key derivation algorithm (D579 item 2,
/// D585 item 4; reached through [`crate::key`]'s dispatch, D608 item 4):
/// `phKey`, the buffer (the padding plus `ObjectLength - 30` bytes), the
/// flags, then a non-NULL secret of at most 2048 bytes. `BCryptImportKey`
/// of a `BCRYPT_KEY_DATA_BLOB` comes here too, its key bytes as the secret
/// (D613 item 8).
#[allow(clippy::too_many_arguments)]
pub fn generate(
    s: &State,
    provider: u64,
    out: u64,
    buffer: u64,
    cb_buffer: u32,
    secret: u64,
    cb_secret: u32,
    flags: u32,
) -> u32 {
    if let Err(e) = ck::key_kdf(s) {
        return e;
    }
    if out == 0 {
        return INVALID_PARAMETER;
    }
    let object_length = ch::object_length(s);
    let place = match ch::place(buffer, cb_buffer, object_length, ch::KEY_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if let Err(e) = ck::key_args(flags, secret == 0, cb_secret) {
        return e;
    }
    // Touched before anything is allocated (D593).
    ptr::probe_read(secret, u64::from(cb_secret));
    if let Place::Caller(h) = place {
        ptr::probe_write(h, u64::from(KdfKey::USED));
    }
    let block = match secret_block(u64::from(cb_secret)) {
        Ok(b) => b,
        Err(e) => return e,
    };
    if let Some(b) = &block {
        ptr::copy(b.addr(), secret, u64::from(cb_secret));
    }
    let obj = match NewObject::new(place, object_length) {
        Ok(o) => o,
        Err(e) => return e,
    };
    let (h, oflags) = (obj.h, obj.flags());
    ptr::store_u32(head_tag(h).addr(), 0);
    ptr::store_u32(head_kind(h).addr(), object_kind::KDF_KEY);
    ptr::store_u32(field!(header(h), ObjectHeader.alg).addr(), s.alg as u32);
    ptr::store_u32(field!(header(h), ObjectHeader.flags).addr(), oflags);
    ptr::store_u32(field!(header(h), ObjectHeader.busy).addr(), 0);
    ptr::store_u32(field!(header(h), ObjectHeader.used).addr(), KdfKey::USED);
    ptr::store_u64(field!(header(h), ObjectHeader.provider).addr(), provider);
    // The key's: `destroy` takes it back.
    ptr::store_u64(field!(header(h), ObjectHeader.block).addr(), block.map_or(0, SecretBlock::into_raw));
    ptr::store_u32(field!(header(h), ObjectHeader.count).addr(), cb_secret);
    ptr::store_u32(field!(header(h), ObjectHeader.extra).addr(), 0);
    // Zero from the PRK's length to the end of the key.
    let from = field!(kdf_key(h), KdfKey.prk_len).addr();
    ptr::fill(from, h + u64::from(KdfKey::USED) - from, 0);
    // The tag last: the key is a handle only once it is whole.
    ptr::store_u32(head_tag(h).addr(), tag::KEY);
    ptr::write_ptr(out, obj.publish());
    SUCCESS
}

/// `BCryptDestroyKey`'s work on a KDF key whose tag the dispatch has
/// cleared (D581 items 5 and 7): the secret's block and the bytes the key
/// used are wiped, and a provider object freed.
pub fn destroy(h: u64) {
    let used = ptr::load_u32(field!(header(h), ObjectHeader.used).addr());
    let flags = ptr::load_u32(field!(header(h), ObjectHeader.flags).addr());
    let count = u64::from(ptr::load_u32(field!(header(h), ObjectHeader.count).addr()));
    drop(SecretBlock::from_raw(ptr::load_u64(field!(header(h), ObjectHeader.block).addr()), count));
    GuestSlice::new(GuestPtr::<u8>::new(h), used as usize).wipe();
    free_object(h, flags);
}

/// The `ObjectLength` of a KDF key's algorithm (for duplication).
pub fn object_length(h: u64) -> u32 {
    ch::object_length(&State::open(ptr::load_u32(field!(header(h), ObjectHeader.alg).addr()) as usize, 0))
}

/// `BCryptDuplicateKey`'s copy of KDF key `h` into `to` (placed and
/// touched; r1 `kdfkey-sp800-108-key dup=0x0 dup-keylen=256`): the header,
/// the HKDF state and PRK, and a copy of the secret's block.
pub fn duplicate(h: u64, to: u64, oflags: u32) -> u32 {
    let busy = lock(h);
    let len = ptr::load_u32(field!(header(h), ObjectHeader.count).addr());
    let block = match secret_block(u64::from(len)) {
        Ok(b) => b,
        Err(e) => {
            drop(busy);
            return e;
        }
    };
    ptr::copy(to, h, u64::from(KdfKey::USED));
    if let Some(b) = &block {
        ptr::copy(b.addr(), ptr::load_u64(field!(header(h), ObjectHeader.block).addr()), u64::from(len));
    }
    drop(busy);
    ptr::store_u32(head_tag(to).addr(), 0);
    let f = ptr::load_u32(field!(header(to), ObjectHeader.flags).addr()) & !object_flag::PROVIDER_ALLOCATED;
    ptr::store_u32(field!(header(to), ObjectHeader.flags).addr(), f | oflags);
    ptr::store_u32(field!(header(to), ObjectHeader.busy).addr(), 0);
    // The copy's: `destroy` takes it back.
    ptr::store_u64(field!(header(to), ObjectHeader.block).addr(), block.map_or(0, SecretBlock::into_raw));
    SUCCESS
}

/// The secret of KDF key `h`, copied into `out` (its length,
/// `BCryptExportKey`'s `BCRYPT_KEY_DATA_BLOB`, r1 `kdfkey-sp800-108-key
/// keydata=0x0`); the length alone with a 0 `out`.
pub fn secret(h: u64, out: u64) -> u32 {
    let busy = lock(h);
    let len = ptr::load_u32(field!(header(h), ObjectHeader.count).addr());
    if out != 0 && len != 0 {
        ptr::copy(out, ptr::load_u64(field!(header(h), ObjectHeader.block).addr()), u64::from(len));
    }
    drop(busy);
    len
}

/// The first buffer of each type of the `BCryptBufferDesc` at `list`
/// (D582 item 1, D585 item 5): `ulVersion` is not read; a NULL list is
/// empty; a NULL `pBuffers` with buffers faults.
fn read_list(list: u64) -> List {
    let mut l = List::default();
    if list == 0 {
        return l;
    }
    let list = GuestPtr::<BCryptBufferDesc>::new(list);
    let n = field!(list, BCryptBufferDesc.c_buffers).read();
    let array = GuestPtr::<BCryptBuffer>::new(nt_types::wide(field!(list, BCryptBufferDesc.p_buffers).read()));
    if n != 0 && array.is_null() {
        fault();
        return l;
    }
    for i in 0..n as usize {
        let e = array.add(i);
        let p = Param {
            cb: field!(e, BCryptBuffer.cb_buffer).read(),
            addr: nt_types::wide(field!(e, BCryptBuffer.pv_buffer).read()),
        };
        l.add(field!(e, BCryptBuffer.buffer_type).read(), p);
    }
    l
}

/// An integer parameter of `p.cb` (4 or 8) bytes.
fn read_int(p: Param) -> u64 {
    if p.cb == 8 { ptr::read_u64(p.addr) } else { u64::from(ptr::read_u32(p.addr)) }
}

/// `NTSTATUS BCryptKeyDerivation(BCRYPT_KEY_HANDLE hKey, BCryptBufferDesc
/// *pParameterList, PUCHAR pbDerivedKey, ULONG cbDerivedKey, ULONG
/// *pcbResult, ULONG dwFlags)` (D582, D585 item 5, D592 item 8, D593): the
/// key handle; the flags, `pcbResult` and the output (SP800_108_CTR_HMAC,
/// PBKDF2 and CAPI_KDF then store 0 in `*pcbResult`); the list; the KDF's
/// own rules; the derivation; `*pcbResult` the bytes written.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptKeyDerivation(h: Ptr, list: Ptr, out: Ptr, cb: u32, result: Ptr, flags: u32) -> u32 {
    let h = nt_types::wide(h);
    let list = nt_types::wide(list);
    let out = nt_types::wide(out);
    let result = nt_types::wide(result);
    if let Some(w) = crate::router::of(h) {
        return crate::router::key_derivation(&w, list, out, cb, result, flags);
    }
    if h == 0 {
        return INVALID_HANDLE;
    }
    let Some(kdf) = key_object(h) else { return INVALID_HANDLE };
    match ck::derive_args(kdf, flags, result == 0, out == 0, cb, list == 0) {
        Ok(true) => ptr::write_u32(result, 0),
        Ok(false) => {}
        Err(e) => return e,
    }
    let l = read_list(list);
    let busy = lock(h);
    let hkdf = hkdf_state(h);
    let secret_len = ptr::load_u32(field!(header(h), ObjectHeader.count).addr());
    drop(busy);
    let read = &mut |p: Param, i: usize| GuestPtr::<u16>::new(p.addr).add(i).read();
    let plan = match ck::plan(kdf, &l, cb, flags, secret_len, hkdf, read, &mut read_int) {
        Ok(p) => p,
        Err(ACCESS_VIOLATION) => {
            fault();
            return ACCESS_VIOLATION;
        }
        Err(e) => return e,
    };
    // Touch what the derivation reads and writes before copying (D593).
    let mut params_len = 0u64;
    for p in plan.reads.iter().flatten() {
        if p.faults() {
            fault();
            return ACCESS_VIOLATION;
        }
        ptr::probe_read(p.addr, u64::from(p.cb));
        params_len += u64::from(p.cb);
    }
    ptr::probe_write(out, u64::from(plan.out_len));
    // The key: HKDF's PRK (in the object) unless the secret is the PRK.
    let from_object = kdf == Kdf::Hkdf && !hkdf.prk_is_secret;
    let busy = lock(h);
    let key_len = if from_object {
        u64::from(ptr::load_u32(field!(kdf_key(h), KdfKey.prk_len).addr()))
    } else {
        u64::from(secret_len)
    };
    drop(busy);
    // One scratch buffer (bcrypt.dll's heap, wiped when it is freed): the
    // key, then the parameters the plan reads, in order.
    let total = (key_len + params_len) as usize;
    let mut scratch = Vec::new();
    if scratch.try_reserve_exact(total).is_err() {
        return NO_MEMORY;
    }
    scratch.resize(total, 0);
    let (key_bytes, mut rest) = scratch.split_at_mut(key_len as usize);
    let busy = lock(h);
    if from_object {
        GuestSlice::new(field!(kdf_key(h), KdfKey.prk).cast(), key_len as usize).read_into(key_bytes);
    } else if key_len != 0 {
        let block = GuestPtr::<u8>::new(ptr::load_u64(field!(header(h), ObjectHeader.block).addr()));
        GuestSlice::new(block, key_len as usize).read_into(key_bytes);
    }
    drop(busy);
    let mut params: [&[u8]; 5] = [&[]; 5];
    for (slot, p) in params.iter_mut().zip(plan.reads.iter()) {
        if let Some(p) = p
            && p.cb != 0
        {
            let (param, tail) = core::mem::take(&mut rest).split_at_mut(p.cb as usize);
            GuestSlice::new(GuestPtr::<u8>::new(p.addr), param.len()).read_into(param);
            *slot = param;
            rest = tail;
        }
    }
    if let Err(e) = ptr::copy_out(out, plan.out_len as usize, |o| ck::run(&plan, key_bytes, params, o)) {
        return e;
    }
    drop(scratch);
    ptr::write_u32(result, plan.out_len);
    SUCCESS
}

/// `NTSTATUS BCryptDeriveKeyPBKDF2(BCRYPT_ALG_HANDLE hPrf, PUCHAR
/// pbPassword, ULONG cbPassword, PUCHAR pbSalt, ULONG cbSalt, ULONGLONG
/// cIterations, PUCHAR pbDerivedKey, ULONG cbDerivedKey, ULONG dwFlags)`
/// (D585 item 2, D592 item 8): the arguments before the handle; then the
/// PRF (HMAC, AES-CMAC, KMAC); the password and salt are copied into one
/// process-heap block, wiped and freed after.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptDeriveKeyPBKDF2(
    prf: Ptr,
    password: Ptr,
    cb_password: u32,
    salt: Ptr,
    cb_salt: u32,
    rounds: u64,
    out: Ptr,
    cb_out: u32,
    flags: u32,
) -> u32 {
    let prf = nt_types::wide(prf);
    let password = nt_types::wide(password);
    let salt = nt_types::wide(salt);
    let out = nt_types::wide(out);
    let args = ck::pbkdf2_args(flags, rounds, out == 0, cb_out, salt == 0, cb_salt, password == 0, cb_password);
    if let Err(e) = args {
        return e;
    }
    // A routed HMAC handle (D641 item 3): PBKDF2 over its hash table.
    if let Some(w) = crate::router::of(prf) {
        return crate::router::pbkdf2(&w, password, cb_password, salt, cb_salt, rounds, out, cb_out);
    }
    let (s, _) = match crate::handle(prf) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let (prf, rounds) = match ck::pbkdf2_prf(&s, cb_password, rounds) {
        Ok(v) => v,
        Err(e) => return e,
    };
    ptr::probe_read(password, u64::from(cb_password));
    ptr::probe_read(salt, u64::from(cb_salt));
    ptr::probe_write(out, u64::from(cb_out));
    // Copies in bcrypt.dll's heap, wiped when they are freed (D623).
    let pw = match ptr::copy_in(password, cb_password as usize) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let sl = match ptr::copy_in(salt, cb_salt as usize) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match ptr::copy_out(out, cb_out as usize, |o| ck::pbkdf2(prf, &pw, &sl, rounds, o)) {
        Ok(()) => SUCCESS,
        Err(e) => e,
    }
}

/// `BCryptGetProperty` on a KDF key (D585 item 4).
pub fn get_property(h: u64, name: u64, output: u64, cb_output: u32, result: u64, flags: u32) -> u32 {
    if key_object(h).is_none() {
        return INVALID_HANDLE;
    }
    let alg = ptr::load_u32(field!(header(h), ObjectHeader.alg).addr()) as usize;
    let g = ck::key_get(
        alg,
        ptr::load_u32(field!(header(h), ObjectHeader.count).addr()),
        ptr::load_u64(field!(header(h), ObjectHeader.provider).addr()),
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
    if let Some(answer) = g.answer
        && let Err(e) = crate::write_answer(&answer, output)
    {
        return e;
    }
    g.status
}

/// `BCryptSetProperty` on a KDF key (D585 item 6, D592 item 9, D593): the
/// HKDF hash, then a salt (PRK = PRF(salt, secret), computed outside the
/// busy word) or the secret as the PRK; a salt before any hash raises
/// `STATUS_ACCESS_VIOLATION` as Windows does.
pub fn set_property(h: u64, name: u64, input: u64, cb_input: u32, flags: u32) -> u32 {
    if key_object(h).is_none() {
        return INVALID_HANDLE;
    }
    if name == 0 {
        return INVALID_PARAMETER;
    }
    let prop = match state::find_property(units(name)) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let busy = lock(h);
    let hk = hkdf_state(h);
    drop(busy);
    let set = ck::key_set(prop, flags, input == 0, cb_input, hk, |i| GuestPtr::<u16>::new(input).add(i).read());
    match set {
        Err(ACCESS_VIOLATION) => {
            fault();
            ACCESS_VIOLATION
        }
        Err(e) => e,
        Ok(SetKey::Hash(prf)) => {
            let busy = lock(h);
            ptr::store_u32(field!(header(h), ObjectHeader.extra).addr(), prf.code());
            drop(busy);
            SUCCESS
        }
        Ok(SetKey::Prk) => {
            let busy = lock(h);
            let f = ptr::load_u32(field!(header(h), ObjectHeader.flags).addr());
            ptr::store_u32(
                field!(header(h), ObjectHeader.flags).addr(),
                f | object_flag::HKDF_FINAL | object_flag::HKDF_PRK_IS_SECRET,
            );
            drop(busy);
            SUCCESS
        }
        Ok(SetKey::Salt) => {
            let Some(prf) = hk.prf else { return INVALID_PARAMETER };
            let busy = lock(h);
            let (block, len) = (
                ptr::load_u64(field!(header(h), ObjectHeader.block).addr()),
                ptr::load_u32(field!(header(h), ObjectHeader.count).addr()),
            );
            drop(busy);
            let ikm = match ptr::copy_in(block, len as usize) {
                Ok(v) => v,
                Err(e) => return e,
            };
            let salt = match ptr::copy_in(input, cb_input as usize) {
                Ok(v) => v,
                Err(e) => return e,
            };
            let mut prk = [0u8; 64];
            let n = ck::hkdf_extract(prf, &salt, &ikm, &mut prk);
            let busy = lock(h);
            ptr::copy(field!(kdf_key(h), KdfKey.prk).addr(), prk.as_ptr() as u64, n as u64);
            ptr::store_u32(field!(kdf_key(h), KdfKey.prk_len).addr(), n as u32);
            let f = ptr::load_u32(field!(header(h), ObjectHeader.flags).addr());
            ptr::store_u32(field!(header(h), ObjectHeader.flags).addr(), f | object_flag::HKDF_FINAL);
            drop(busy);
            ch::wipe(&mut prk);
            SUCCESS
        }
    }
}
