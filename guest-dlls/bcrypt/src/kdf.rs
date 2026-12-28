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

use crate::handle::{HBcryptAlg, HBcryptKey};
use crate::object::{Contents, Header, NewObject, Object, Retired, block_of, probe_place};
use crate::ptr::{self, Answer, GuestPtr, GuestSlice};
use crate::{Get, Set, algorithm, fault, router, units};
use alloc::vec::Vec;
use cng::hash::{self as ch, object_flag, object_kind};
use cng::kdf::{self as ck, BCryptBuffer, BCryptBufferDesc, Hkdf, Kdf, KdfKey, List, Param, Prf, SetKey};
use cng::prop::Prop;
use cng::state::{self, State};
use cng::status::*;
use cng::tag;
use guest_common::{field, locked_field};

/// The KDF key `h` names ([`Object::named`]: a pseudo-handle value faults
/// too, as on Windows, D585 item 5) and its KDF; NULL or another object is
/// `None`.
fn key_object(h: HBcryptKey) -> Option<(Object<KdfKey>, Kdf)> {
    let key = Object::named(h, tag::KEY)?.downcast::<KdfKey>()?;
    Some((key, Kdf::of_alg(key.alg as usize)?))
}

/// The key's HKDF state.
fn hkdf_state(key: &Contents<KdfKey>) -> Hkdf {
    let f = key.flags().load();
    Hkdf {
        prf: Prf::from_code(key.extra().load()),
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
pub fn generate(
    s: &State,
    provider: HBcryptAlg,
    out: GuestPtr<HBcryptKey>,
    buffer: GuestSlice<u8>,
    secret: GuestSlice<u8>,
    flags: u32,
) -> u32 {
    if let Err(e) = ck::key_kdf(s) {
        return e;
    }
    if out.is_null() {
        return INVALID_PARAMETER;
    }
    let object_length = ch::object_length(s);
    let place = match ch::place(buffer.ptr().addr(), ptr::cb(buffer), object_length, ch::KEY_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if let Err(e) = ck::key_args(flags, secret.is_null(), ptr::cb(secret)) {
        return e;
    }
    // Touched before anything is allocated (D593).
    ptr::probe_read(secret);
    probe_place(place, KdfKey::USED);
    let block = match block_of(secret) {
        Ok(b) => b,
        Err(e) => return e,
    };
    let key = match NewObject::<KdfKey>::new(place, buffer, object_length) {
        Ok(o) => o,
        Err(e) => return e,
    };
    key.describe(Header {
        kind: object_kind::KDF_KEY,
        alg: s.alg as u32,
        flags: key.allocated(),
        used: KdfKey::USED,
        provider,
        block,
        count: ptr::cb(secret),
        extra: 0,
    });
    key.zero_body();
    out.write(key.publish());
    SUCCESS
}

/// `BCryptDestroyKey`'s work on a KDF key whose handle is gone (D581 items 5
/// and 7): the secret's block and the bytes the key used are wiped, and a
/// provider object freed.
pub fn destroy(key: Retired<KdfKey>) {
    drop(key.take_block());
    let used = key.used();
    key.free(used);
}

/// The `ObjectLength` of a KDF key's algorithm (for duplication).
pub fn object_length(key: Object<KdfKey>) -> u32 {
    ch::object_length(&State::open(key.alg as usize, 0))
}

/// The first buffer of each type of the `BCryptBufferDesc` at `list`
/// (D582 item 1, D585 item 5): `ulVersion` is not read; a NULL list is
/// empty; a NULL `pBuffers` with buffers faults.
fn read_list(list: GuestPtr<BCryptBufferDesc>) -> List {
    let mut l = List::default();
    if list.is_null() {
        return l;
    }
    let n = field!(list, BCryptBufferDesc.c_buffers).read();
    let array = ptr::read_pointer::<BCryptBuffer>(field!(list, BCryptBufferDesc.p_buffers));
    if n != 0 && array.is_null() {
        fault();
        return l;
    }
    for i in 0..n as usize {
        let e = array.add(i);
        let cb = field!(e, BCryptBuffer.cb_buffer).read();
        let at = ptr::read_pointer::<u8>(field!(e, BCryptBuffer.pv_buffer));
        l.add(field!(e, BCryptBuffer.buffer_type).read(), Param { cb, addr: at.addr() });
    }
    l
}

/// The program's memory that parameter `p` names.
pub fn param(p: Param) -> GuestSlice<u8> {
    ptr::buffer(GuestPtr::new(p.addr), p.cb)
}

/// An integer parameter of `p.cb` (4 or 8) bytes.
fn read_int(p: Param) -> u64 {
    let at = param(p).ptr();
    if p.cb == 8 { at.cast::<u64>().read() } else { u64::from(at.cast::<u32>().read()) }
}

/// `NTSTATUS BCryptKeyDerivation(BCRYPT_KEY_HANDLE hKey, BCryptBufferDesc
/// *pParameterList, PUCHAR pbDerivedKey, ULONG cbDerivedKey, ULONG
/// *pcbResult, ULONG dwFlags)` (D582, D585 item 5, D592 item 8, D593): the
/// key handle; the flags, `pcbResult` and the output (SP800_108_CTR_HMAC,
/// PBKDF2 and CAPI_KDF then store 0 in `*pcbResult`); the list; the KDF's
/// own rules; the derivation; `*pcbResult` the bytes written.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptKeyDerivation(
    h: HBcryptKey,
    list: GuestPtr<BCryptBufferDesc>,
    out: GuestPtr<u8>,
    cb: u32,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    if let Some(w) = router::of(h) {
        return router::key_derivation(&w, list, ptr::buffer(out, cb), result, flags);
    }
    let Some((key, kdf)) = key_object(h) else { return INVALID_HANDLE };
    match ck::derive_args(kdf, flags, result.is_null(), out.is_null(), cb, list.is_null()) {
        Ok(true) => result.write(0),
        Ok(false) => {}
        Err(e) => return e,
    }
    let l = read_list(list);
    // HKDF's PRK does not change once its state is final, which the plan asks
    // for.
    let (hkdf, prk_len) = match key.lock() {
        Ok(state) => (hkdf_state(&state), locked_field!(state, KdfKey.prk_len).read()),
        Err(e) => return e,
    };
    let read = &mut |p: Param, i: usize| param(p).ptr().cast::<u16>().add(i).read();
    let plan = match ck::plan(kdf, &l, cb, flags, key.count, hkdf, read, &mut read_int) {
        Ok(p) => p,
        Err(ACCESS_VIOLATION) => {
            fault();
            return ACCESS_VIOLATION;
        }
        Err(e) => return e,
    };
    // Touch what the derivation reads and writes before copying (D593).
    let mut params_len = 0;
    for &p in plan.reads.iter().flatten() {
        if p.faults() {
            fault();
            return ACCESS_VIOLATION;
        }
        ptr::probe_read(param(p));
        params_len += p.cb as usize;
    }
    ptr::probe_write(ptr::buffer(out, plan.out_len));
    // The key: HKDF's PRK (in the object) unless the secret is the PRK.
    let from_object = kdf == Kdf::Hkdf && !hkdf.prk_is_secret;
    let key_len = if from_object { prk_len } else { key.count } as usize;
    // One scratch buffer (bcrypt.dll's heap, wiped when it is freed): the
    // key, then the parameters the plan reads, in order.
    let mut scratch = Vec::new();
    if scratch.try_reserve_exact(key_len + params_len).is_err() {
        return NO_MEMORY;
    }
    scratch.resize(key_len + params_len, 0);
    let (key_bytes, mut rest) = scratch.split_at_mut(key_len);
    let mut params: [&[u8]; 5] = [&[]; 5];
    for (slot, &p) in params.iter_mut().zip(plan.reads.iter()) {
        if let Some(p) = p
            && p.cb != 0
        {
            let (bytes, tail) = core::mem::take(&mut rest).split_at_mut(p.cb as usize);
            param(p).read_into(bytes);
            *slot = bytes;
            rest = tail;
        }
    }
    let mut answer = match Answer::new(plan.out_len as usize) {
        Ok(a) => a,
        Err(e) => return e,
    };
    // The key last, and only while the program's memory is not used: a fault
    // there would leave the copy (D1434).
    let state = match key.lock() {
        Ok(state) => state,
        Err(e) => return e,
    };
    if from_object {
        locked_field!(state, KdfKey.prk).read_first(key_bytes);
    } else {
        state.block().read_into(key_bytes);
    }
    drop(state);
    ck::run(&plan, key_bytes, params, answer.bytes());
    drop(scratch);
    answer.give(out);
    result.write(plan.out_len);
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
    prf: HBcryptAlg,
    password: GuestPtr<u8>,
    cb_password: u32,
    salt: GuestPtr<u8>,
    cb_salt: u32,
    rounds: u64,
    out: GuestPtr<u8>,
    cb_out: u32,
    flags: u32,
) -> u32 {
    let password = ptr::buffer(password, cb_password);
    let salt = ptr::buffer(salt, cb_salt);
    let out = ptr::buffer(out, cb_out);
    let args =
        ck::pbkdf2_args(flags, rounds, out.is_null(), cb_out, salt.is_null(), cb_salt, password.is_null(), cb_password);
    if let Err(e) = args {
        return e;
    }
    // A routed HMAC handle (D641 item 3): PBKDF2 over its hash table.
    if let Some(w) = router::of(prf) {
        return router::pbkdf2(&w, password, salt, rounds, out);
    }
    let (s, _) = match algorithm(prf) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let (prf, rounds) = match ck::pbkdf2_prf(&s, cb_password, rounds) {
        Ok(v) => v,
        Err(e) => return e,
    };
    ptr::probe_read(password);
    ptr::probe_read(salt);
    ptr::probe_write(out);
    // Copies in bcrypt.dll's heap, wiped when they are freed (D623).
    let pw = match ptr::copy_in(password) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let sl = match ptr::copy_in(salt) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut answer = match Answer::new(out.len()) {
        Ok(a) => a,
        Err(e) => return e,
    };
    ck::pbkdf2(prf, &pw, &sl, rounds, answer.bytes());
    drop((pw, sl));
    answer.give(out.ptr());
    SUCCESS
}

/// `BCryptGetProperty` on a KDF key (D585 item 4).
pub fn get_property(h: HBcryptKey, get: &Get) -> u32 {
    let Some((key, _)) = key_object(h) else { return INVALID_HANDLE };
    let g = ck::key_get(
        key.alg as usize,
        key.count,
        key.provider.wide(),
        units(get.name),
        get.name.is_null(),
        get.result.is_null(),
        get.output.is_null(),
        ptr::cb(get.output),
        get.flags,
    );
    get.answer(g.size, g.answer.as_ref(), g.status)
}

/// `BCryptSetProperty` on a KDF key (D585 item 6, D592 item 9, D593): the
/// HKDF hash, then a salt (PRK = PRF(salt, secret), computed while
/// the key is not held) or the secret as the PRK; a salt before any hash raises
/// `STATUS_ACCESS_VIOLATION` as Windows does.
pub fn set_property(h: HBcryptKey, set: &Set) -> u32 {
    let Some((key, _)) = key_object(h) else { return INVALID_HANDLE };
    if set.name.is_null() {
        return INVALID_PARAMETER;
    }
    let prop = match state::find_property(units(set.name)) {
        Ok(p) => p,
        Err(e) => return e,
    };
    // Another thread that sets one meanwhile was first: this one starts over.
    loop {
        if let Some(status) = set_hkdf(key, prop, set) {
            return status;
        }
    }
}

/// `None`, and nothing is set, if the key's HKDF state changes meanwhile.
fn set_hkdf(key: Object<KdfKey>, prop: Prop, set: &Set) -> Option<u32> {
    let hk = match key.lock() {
        Ok(state) => hkdf_state(&state),
        Err(e) => return Some(e),
    };
    // The key, if it is still as it was.
    let commit = |change: &dyn Fn(&Contents<KdfKey>)| match key.lock() {
        Ok(state) if hkdf_state(&state) == hk => {
            change(&state);
            Some(SUCCESS)
        }
        Ok(_) => None,
        Err(e) => Some(e),
    };
    let add = |state: &Contents<KdfKey>, flags: u32| state.flags().store(state.flags().load() | flags);
    match ck::key_set(prop, set.flags, set.input.is_null(), ptr::cb(set.input), hk, set.string()) {
        Err(ACCESS_VIOLATION) => {
            fault();
            Some(ACCESS_VIOLATION)
        }
        Err(e) => Some(e),
        Ok(SetKey::Hash(prf)) => commit(&|state| state.extra().store(prf.code())),
        Ok(SetKey::Prk) => commit(&|state| add(state, object_flag::HKDF_FINAL | object_flag::HKDF_PRK_IS_SECRET)),
        Ok(SetKey::Salt) => {
            let Some(prf) = hk.prf else { return Some(INVALID_PARAMETER) };
            let ikm = match key.look(|_| ()) {
                Ok((v, ())) => v,
                Err(e) => return Some(e),
            };
            let salt = match ptr::copy_in(set.input) {
                Ok(v) => v,
                Err(e) => return Some(e),
            };
            let mut prk = [0u8; 64];
            let n = ck::hkdf_extract(prf, &salt, &ikm, &mut prk);
            let status = commit(&|state| {
                locked_field!(state, KdfKey.prk).write_first(&prk[..n]);
                locked_field!(state, KdfKey.prk_len).write(n as u32);
                add(state, object_flag::HKDF_FINAL);
            });
            ch::wipe(&mut prk);
            status
        }
    }
}
