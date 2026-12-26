//! Asymmetric keys and secrets (M9 Task 38, D616 to D621 as D624 applies
//! native run r1): the ten Task 38 exports (the eight key-pair, signature
//! and agreement exports, and slice 2b's `BCryptEncapsulate` and
//! `BCryptDecapsulate`), and the kind-5 rows of the shared key dispatch
//! ([`crate::key`]): export, encryption, destruction and the key
//! properties.
//!
//! A kind-5 key is always a process-heap `cng::asym::AsymKey` of 64
//! bytes (asymmetric keys take no caller buffer, D616 item 3), its key
//! material a second process-heap block named by the header's `BLOCK` and
//! `COUNT`, read and replaced under the busy word and wiped before it is
//! freed. A secret is a process-heap object holding the agreement's value
//! (`cng::asym::secret::Secret`). The rules are `cng::asym`'s; this module
//! reads the program's arguments and writes the answers.

use nt_types::Ptr;
extern crate alloc;

use crate::imports::{self as im, SecretBlock};
use crate::ptr::{self, GuestPtr, GuestSlice, copy_in};
use crate::{head_kind, head_tag, header, lock, tag_at, units};
use alloc::vec::Vec;
use cng::asym::rsa::{self as crsa, BCryptRsaKeyBlob, Crypt, Scheme};
use cng::asym::secret::{self as csec, Kdf, Secret};
use cng::asym::{
    self as ca, Answered, AsymKey, BCryptOaepPaddingInfo, BCryptPqdsaPaddingInfo, BCryptPssPaddingInfo, Family, Kem,
    Key, Rng, SetKey, Stage, composite, dh, dsa, ecc, pad, pq,
};
use cng::cipher::Dir;
use cng::hash::{self as ch, ObjectHeader, object_flag, object_kind};
use cng::kdf::{BCryptBuffer, BCryptBufferDesc, Param};
use cng::state;
use cng::status::*;
use cng::tag;
use guest_common::field;

/// `BCRYPT_USE_SYSTEM_PREFERRED_RNG`.
const SYSTEM_RNG: u32 = 0x2;

/// Task 35's random source: `BCryptGenRandom` with the system's generator
/// (`\Device\CNG`, D571).
fn fill(dst: &mut [u8]) -> u32 {
    if dst.is_empty() {
        return SUCCESS;
    }
    crate::BCryptGenRandom(0, nt_types::narrow(dst.as_mut_ptr() as u64), dst.len() as u32, SYSTEM_RNG)
}

fn wipe_vec(v: &mut [u8]) {
    ch::wipe(v);
}

// ------------------------------------------------------------ key objects

/// The kind-5 key object at `h` (its header's kind checked by the caller),
/// a process-heap block a program holds as its handle: reached through
/// field addresses only (D688 rule 1).
fn asym_object(h: u64) -> GuestPtr<AsymKey> {
    GuestPtr::new(h)
}

/// The secret object at `h` (its tag checked by the caller), a
/// process-heap block a program holds as its handle: reached through field
/// addresses only (D688 rule 1).
fn secret_object(h: u64) -> GuestPtr<Secret> {
    GuestPtr::new(h)
}

/// The words of the kind-5 key at `h` (its kind already checked).
fn key_words(h: u64) -> Option<Key> {
    Key::of_words(
        ptr::load_u32(field!(header(h), ObjectHeader.alg).addr()),
        ptr::load_u32(field!(asym_object(h), AsymKey.state).addr()),
        ptr::load_u32(field!(asym_object(h), AsymKey.bits).addr()),
        ptr::load_u32(field!(asym_object(h), AsymKey.curve).addr()),
        ptr::load_u32(field!(asym_object(h), AsymKey.flags).addr()),
    )
}

fn store_words(h: u64, k: &Key) {
    ptr::store_u32(field!(asym_object(h), AsymKey.state).addr(), k.stage.word());
    ptr::store_u32(field!(asym_object(h), AsymKey.bits).addr(), k.bits);
    ptr::store_u32(field!(asym_object(h), AsymKey.curve).addr(), k.curve_word());
    ptr::store_u32(field!(asym_object(h), AsymKey.flags).addr(), k.flags);
}

/// A copy of the key's material, taken under its busy word.
fn material(h: u64) -> Result<Vec<u8>, u32> {
    let busy = lock(h);
    let block = ptr::load_u64(field!(header(h), ObjectHeader.block).addr());
    let n = ptr::load_u32(field!(header(h), ObjectHeader.count).addr()) as usize;
    let mut v = Vec::new();
    let r = v.try_reserve_exact(n).map_err(|_| NO_MEMORY);
    if r.is_ok() && block != 0 {
        v.resize(n, 0);
        GuestSlice::new(GuestPtr::<u8>::new(block), n).read_into(&mut v);
    }
    drop(busy);
    r.map(|_| v)
}

/// A new block holding `m`, a key's material: the key takes it with
/// `into_raw`, `m.len()` its `COUNT`, and gives it back to
/// [`material_back`].
fn material_block(m: &[u8]) -> Result<SecretBlock, u32> {
    let p = SecretBlock::new(m.len().max(1) as u64).ok_or(NO_MEMORY)?;
    ptr::copy(p.addr(), m.as_ptr() as u64, m.len() as u64);
    Ok(p)
}

/// A material block a key held (its `BLOCK` and `COUNT`), taken back to be
/// wiped and freed; `None` for none.
fn material_back(block: u64, count: u32) -> Option<SecretBlock> {
    SecretBlock::from_raw(block, u64::from(count))
}

/// Make a key object of `k` (and `m`, its material, if it has one) and
/// publish it in `*out`.
fn make_key(k: &Key, provider: u64, m: Option<&[u8]>, out: u64) -> u32 {
    let size = size_of::<AsymKey>() as u64;
    let Some(key) = SecretBlock::new_zeroed(size) else { return NO_MEMORY };
    let block = match m.map(material_block).transpose() {
        Ok(b) => b,
        Err(e) => return e,
    };
    let h = key.addr();
    ptr::store_u32(head_kind(h).addr(), object_kind::ASYMMETRIC_KEY);
    ptr::store_u32(field!(header(h), ObjectHeader.alg).addr(), k.alg as u32);
    ptr::store_u32(field!(header(h), ObjectHeader.flags).addr(), object_flag::PROVIDER_ALLOCATED);
    ptr::store_u32(field!(header(h), ObjectHeader.busy).addr(), 0);
    ptr::store_u32(field!(header(h), ObjectHeader.used).addr(), size as u32);
    ptr::store_u64(field!(header(h), ObjectHeader.provider).addr(), provider);
    // The key's: `destroy` takes it back.
    ptr::store_u64(field!(header(h), ObjectHeader.block).addr(), block.map_or(0, SecretBlock::into_raw));
    ptr::store_u32(field!(header(h), ObjectHeader.count).addr(), m.map_or(0, |m| m.len() as u32));
    ptr::store_u32(field!(header(h), ObjectHeader.extra).addr(), size as u32);
    store_words(h, k);
    // The tag last: the key is a handle only once it is whole.
    ptr::store_u32(head_tag(h).addr(), tag::KEY);
    // The program's handle: BCryptDestroyKey takes it back (`destroy`).
    ptr::write_ptr(out, key.into_raw());
    SUCCESS
}

/// The kind-5 key at `h` and its words, or how the handle fails: NULL,
/// another object or a destroyed key `STATUS_INVALID_HANDLE`; a cipher or
/// KDF key `not_asym` (r1 `keyops-symmetric aes-sign=0xc00000bb`).
fn asym_key(h: u64, not_asym: u32) -> Result<Key, u32> {
    if h == 0 || tag_at(h) != tag::KEY || !h.is_multiple_of(16) {
        return Err(INVALID_HANDLE);
    }
    if ptr::load_u32(head_kind(h).addr()) != object_kind::ASYMMETRIC_KEY {
        return Err(not_asym);
    }
    key_words(h).ok_or(INVALID_HANDLE)
}

/// `BCryptDestroyKey`'s kind-5 row (the tag is cleared already): the
/// material and the object are wiped and freed.
pub fn destroy(h: u64) {
    drop(material_back(
        ptr::load_u64(field!(header(h), ObjectHeader.block).addr()),
        ptr::load_u32(field!(header(h), ObjectHeader.count).addr()),
    ));
    drop(SecretBlock::from_raw(h, size_of::<AsymKey>() as u64));
}

// ------------------------------------------------------------ generation and import

/// `NTSTATUS BCryptGenerateKeyPair(BCRYPT_ALG_HANDLE hAlgorithm,
/// BCRYPT_KEY_HANDLE *phKey, ULONG dwLength, ULONG dwFlags)` (r1 `gen-*`,
/// `prec-genkeypair`): the handle, `phKey`, then [`ca::generate`]; a
/// pending key.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptGenerateKeyPair(alg: Ptr, out: Ptr, bits: u32, flags: u32) -> u32 {
    let alg = nt_types::wide(alg);
    let out = nt_types::wide(out);
    if let Some(w) = crate::router::of(alg) {
        return crate::router::generate_key_pair(&w, out, bits, flags);
    }
    let (s, provider) = match crate::handle(alg) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if out == 0 {
        return INVALID_PARAMETER;
    }
    match ca::generate(&s, bits, flags) {
        Ok(k) => make_key(&k, provider, None, out),
        Err(e) => e,
    }
}

/// `NTSTATUS minwine_generate_rsa_key(BCRYPT_KEY_HANDLE *phKey, ULONG
/// dwLength)`, minwine's own, for advapi32's `CryptGenKey` (D1309): a pending
/// RSA key as [`BCryptGenerateKeyPair`]'s, from 384 bits.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_generate_rsa_key(out: Ptr, bits: u32) -> u32 {
    /// `BCRYPT_RSA_ALG_HANDLE`.
    const RSA_ALG: u64 = 0xE1;
    if out == 0 {
        return INVALID_PARAMETER;
    }
    let made = crate::handle(RSA_ALG).and_then(|(s, provider)| Ok((ca::generate_capi_rsa(&s, bits)?, provider)));
    match made {
        Ok((k, provider)) => make_key(&k, provider, None, nt_types::wide(out)),
        Err(e) => e,
    }
}

/// `NTSTATUS BCryptFinalizeKeyPair(BCRYPT_KEY_HANDLE hKey, ULONG dwFlags)`
/// (r1 `gen-unfinalized-RSA`, `gen-destroy-unfinalized-RSA`,
/// `keyops-symmetric aes-finalize`, `gen-dh-params`): the key,
/// [`ca::finalize_check`], then the material from Task 35's generator (over
/// the DH or DSA parameters a pending key holds, if any, which it replaces).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptFinalizeKeyPair(h: Ptr, flags: u32) -> u32 {
    let h = nt_types::wide(h);
    if let Some(w) = crate::router::of(h) {
        return crate::router::finalize_key_pair(&w, flags);
    }
    let k = match asym_key(h, NOT_SUPPORTED) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = ca::finalize_check(&k, flags) {
        return e;
    }
    let mut params = match material(h) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let mut f = fill;
    let mut rng = Rng::new(&mut f);
    let r = ca::finalize_with(&k, (!params.is_empty()).then_some(params.as_slice()), &mut rng);
    wipe_vec(&mut params);
    let mut m = match r {
        Ok(m) => m,
        Err(e) => return e,
    };
    let block = match material_block(&m) {
        Ok(b) => b,
        Err(e) => {
            wipe_vec(&mut m);
            return e;
        }
    };
    let busy = lock(h);
    let st = if Stage::of_word(ptr::load_u32(field!(asym_object(h), AsymKey.state).addr())) == Some(Stage::Pending) {
        // The parameters the pending key held.
        let old = material_back(
            ptr::load_u64(field!(header(h), ObjectHeader.block).addr()),
            ptr::load_u32(field!(header(h), ObjectHeader.count).addr()),
        );
        // The key's now: `destroy` takes it back.
        ptr::store_u64(field!(header(h), ObjectHeader.block).addr(), block.into_raw());
        ptr::store_u32(field!(header(h), ObjectHeader.count).addr(), m.len() as u32);
        ptr::store_u32(field!(asym_object(h), AsymKey.state).addr(), Stage::Private.word());
        Ok(old)
    } else {
        // Another thread finalized it first: the new block is dropped.
        Err(INVALID_HANDLE)
    };
    drop(busy);
    wipe_vec(&mut m);
    match st {
        Ok(old) => {
            drop(old);
            SUCCESS
        }
        Err(e) => e,
    }
}

/// `NTSTATUS BCryptImportKeyPair(BCRYPT_ALG_HANDLE hAlgorithm,
/// BCRYPT_KEY_HANDLE hImportKey, LPCWSTR pszBlobType, BCRYPT_KEY_HANDLE
/// *phKey, PUCHAR pbInput, ULONG cbInput, ULONG dwFlags)` (r1
/// `rsablob-import-args`, `prec-importkeypair`, D624 item 4): the handle;
/// `phKey` and the type NULL `STATUS_INVALID_PARAMETER`; the type's name; a
/// non-NULL `hImportKey` `STATUS_INVALID_HANDLE`; the flags (0 or
/// `BCRYPT_NO_KEY_VALIDATION`); a handle that is not asymmetric
/// `STATUS_NOT_SUPPORTED`; an empty input `NTE_BAD_DATA`; the blob.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptImportKeyPair(
    alg: Ptr,
    import_key: Ptr,
    blob_type: Ptr,
    out: Ptr,
    input: Ptr,
    cb_input: u32,
    flags: u32,
) -> u32 {
    let alg = nt_types::wide(alg);
    let import_key = nt_types::wide(import_key);
    let blob_type = nt_types::wide(blob_type);
    let out = nt_types::wide(out);
    let input = nt_types::wide(input);
    if let Some(w) = crate::router::of(alg) {
        return crate::router::import_key_pair(&w, import_key, blob_type, out, input, cb_input, flags);
    }
    let (s, provider) = match crate::handle(alg) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if out == 0 || blob_type == 0 {
        return INVALID_PARAMETER;
    }
    let blob = match ca::blob(units(blob_type)) {
        Ok(b) => b,
        Err(e) => return e,
    };
    if import_key != 0 {
        return INVALID_HANDLE;
    }
    if flags & !ca::NO_KEY_VALIDATION != 0 {
        return INVALID_PARAMETER;
    }
    if Family::of_alg(s.alg).is_none() {
        return NOT_SUPPORTED;
    }
    if cb_input == 0 {
        return ca::NTE_BAD_DATA;
    }
    let mut bytes = match copy_in(input, cb_input as usize) {
        Ok(b) => b,
        Err(e) => return e,
    };
    let r = ca::import(&s, blob, &bytes, flags);
    wipe_vec(&mut bytes);
    match r {
        Ok((k, mut m)) => {
            let st = make_key(&k, provider, Some(&m), out);
            wipe_vec(&mut m);
            st
        }
        Err(e) => e,
    }
}

// ------------------------------------------------------------ export

/// `BCryptExportKey`'s kind-5 row, after `pcbResult` and the key (r1
/// `rsablob-*`, `eccblob-*`, `keyops-*`, `prec-export`): `*pcbResult` is
/// left alone until the size is known; a pending key, the flags, a NULL
/// type, `hExportKey` (a cipher key `STATUS_NOT_SUPPORTED`, anything else
/// `STATUS_INVALID_HANDLE`), the type's name; the blob's size (a NULL output
/// a query, a short buffer `STATUS_BUFFER_TOO_SMALL`), the blob. An ML-DSA or
/// ML-KEM key writes 0 to `*pcbResult` first and leaves it there when it
/// fails (r1 `pqblob-*-export short=0xc0000023 short-res=0`,
/// `pqblob-mldsa44-RSAPUBLICBLOB-export query=0xc000000d query-res=0`).
pub fn export(h: u64, export_key: u64, blob_type: u64, output: u64, cb_output: u32, result: u64, flags: u32) -> u32 {
    let Some(k) = key_words(h) else { return INVALID_HANDLE };
    if flags != 0 || blob_type == 0 {
        return INVALID_PARAMETER;
    }
    if export_key != 0 {
        let cipher =
            tag_at(export_key) == tag::KEY && ptr::load_u32(head_kind(export_key).addr()) == object_kind::CIPHER_KEY;
        return if cipher { NOT_SUPPORTED } else { INVALID_HANDLE };
    }
    let blob = match ca::blob(units(blob_type)) {
        Ok(b) => b,
        Err(e) => return e,
    };
    if k.stage == Stage::Pending {
        return INVALID_HANDLE;
    }
    let zero = ca::writes_zero_size(&k);
    if zero {
        ptr::write_u32(result, 0);
    }
    let mut m = match material(h) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let r = ca::export(&k, &m, blob);
    wipe_vec(&mut m);
    let mut b = match r {
        Ok(b) => b,
        Err(e) => return e,
    };
    // Windows writes 14 or 15 bytes past the size it reports for the DH
    // and DSA CAPI names (r1 `dhblob-dh-CAPIDHPUBLICBLOB-export larger-res=432
    // ... wrote=446`); minwine writes the reported size only (a recorded
    // difference, `cng::asym::capi`).
    let size = b.len() as u32;
    let st = if output == 0 {
        SUCCESS
    } else if cb_output < size {
        ca::short_status(blob)
    } else if let Some(e) = ca::refused_on_write(&k, blob) {
        e
    } else {
        ptr::probe_write(output, u64::from(size));
        ptr::copy(output, b.as_ptr() as u64, u64::from(size));
        SUCCESS
    };
    wipe_vec(&mut b);
    if !(zero && st != SUCCESS) {
        ptr::write_u32(result, size);
    }
    st
}

// ------------------------------------------------------------ signatures

/// The RSA scheme of `flags` and padding structure `info` (r1
/// `rsasign-args`, `rsasign-pss-args`, `rsasign-verify`): PKCS#1 v1.5
/// (taken when both padding flags are set) or PSS with a structure;
/// `BCRYPT_PAD_PKCS1_OPTIONAL_HASH_OID` only at verification; any other flag
/// `STATUS_INVALID_PARAMETER`; flags 0 with a structure is PSS (r2). The
/// hash name is read later ([`rsa_scheme`]).
fn rsa_flags(flags: u32, info: u64, verify: bool) -> Result<(), u32> {
    let allowed = pad::PKCS1 | pad::PSS | if verify { pad::PKCS1_OPTIONAL_HASH_OID } else { 0 };
    if flags & !allowed != 0 || (flags & pad::PKCS1_OPTIONAL_HASH_OID != 0 && flags & pad::PKCS1 == 0) {
        return Err(INVALID_PARAMETER);
    }
    if info == 0 {
        return Err(INVALID_PARAMETER);
    }
    // Flags 0 with a structure is PSS, the structure read as
    // `BCRYPT_PSS_PADDING_INFO` (r2 `rsa2-flags0-pss-struct st=0x0`, a valid
    // PSS signature with the structure's salt; `rsa2-flags0-pkcs1-struct`
    // refused: the bytes after a PKCS#1 structure are a salt too long;
    // D625 item 3).
    Ok(())
}

/// The scheme the structure at `info` names: PKCS#1 v1.5 when its flag is
/// set, PSS otherwise (flags 0 included).
fn rsa_scheme(flags: u32, info: u64) -> Result<Scheme, u32> {
    // `pszAlgId`, the first field of the PKCS#1 structure and of the PSS one.
    let info = GuestPtr::<BCryptPssPaddingInfo>::new(info);
    let alg = field!(info, BCryptPssPaddingInfo.alg_id).read();
    if flags & pad::PKCS1 != 0 {
        if alg == 0 {
            return Ok(Scheme::Pkcs1(None));
        }
        let h = ca::hash_name(units(nt_types::wide(alg)))?;
        return Ok(if flags & pad::PKCS1_OPTIONAL_HASH_OID != 0 {
            Scheme::Pkcs1Optional(h)
        } else {
            Scheme::Pkcs1(Some(h))
        });
    }
    let salt = field!(info, BCryptPssPaddingInfo.cb_salt).read();
    if alg == 0 {
        return Err(INVALID_PARAMETER);
    }
    Ok(Scheme::Pss(ca::hash_name(units(nt_types::wide(alg)))?, salt))
}

/// The ECDSA flags (r1 `eccsign-*-args`, r2 `ecc2-ecdsa-flags`): no
/// padding structure, flags 0, `BCRYPT_PAD_PKCS1` or `BCRYPT_PAD_PSS` (which
/// ECDSA ignores); anything else `STATUS_INVALID_PARAMETER`.
fn ecdsa_flags(flags: u32, info: u64) -> Result<(), u32> {
    if info != 0 || flags & !(pad::PKCS1 | pad::PSS) != 0 { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// The DSA flags (r1 `dsasign-*-sign sign-pkcs1=0xc000000d`,
/// `pkcs1=0xc000000d`): flags 0 and no padding structure (a structure is
/// not observed and refused alike); anything else
/// `STATUS_INVALID_PARAMETER`.
fn dsa_flags(flags: u32, info: u64) -> Result<(), u32> {
    if info != 0 || flags != 0 { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// The flag check of key `k`'s family.
fn sign_flags(k: &Key, flags: u32, info: u64, verify: bool) -> Result<(), u32> {
    match k.family {
        Family::Rsa | Family::RsaSign => rsa_flags(flags, info, verify),
        Family::Dsa => dsa_flags(flags, info),
        _ => ecdsa_flags(flags, info),
    }
}

/// `NTSTATUS BCryptSignHash(BCRYPT_KEY_HANDLE hKey, VOID *pPaddingInfo,
/// PUCHAR pbInput, ULONG cbInput, PUCHAR pbOutput, ULONG cbOutput, ULONG
/// *pcbResult, ULONG dwFlags)` (r1 `rsasign-*`, `eccsign-*`, `prec-sign`):
/// `pcbResult`; the key (a pending one `STATUS_INVALID_HANDLE`, a cipher
/// key or an agreement key `STATUS_NOT_SUPPORTED`); `*pcbResult` = the
/// signature's length; the flags and structure; a public key
/// `STATUS_INVALID_PARAMETER`; a NULL output a query; a short one
/// `STATUS_BUFFER_TOO_SMALL`; the input; the hash name and length; the
/// signature.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptSignHash(
    h: Ptr,
    info: Ptr,
    input: Ptr,
    cb_input: u32,
    output: Ptr,
    cb_output: u32,
    result: Ptr,
    flags: u32,
) -> u32 {
    let h = nt_types::wide(h);
    let info = nt_types::wide(info);
    let input = nt_types::wide(input);
    let output = nt_types::wide(output);
    let result = nt_types::wide(result);
    if result == 0 {
        return INVALID_PARAMETER;
    }
    if let Some(w) = crate::router::of(h) {
        return crate::router::sign_hash(
            &w,
            [info, input, u64::from(cb_input), output, u64::from(cb_output), result, u64::from(flags)],
        );
    }
    let k = match asym_key(h, NOT_SUPPORTED) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if k.stage == Stage::Pending {
        return INVALID_HANDLE;
    }
    match k.family {
        Family::Rsa | Family::RsaSign | Family::Ecdsa | Family::Dsa => {}
        // Windows 26100 signs nothing with ML-DSA: size queries answer, every
        // signing call is `STATUS_INVALID_PARAMETER` ([`pq::sign`]).
        Family::MlDsa => {
            let Some(set) = pq::Set::of_flags(k.flags) else { return INVALID_HANDLE };
            let (st, size) = pq::sign(set, output == 0, cb_output);
            ptr::write_u32(result, size);
            return st;
        }
        // Nor with Composite-ML-DSA (r1 to r3 `composite-mldsa-*
        // sign=0xc000000d`, [`composite::sign`]).
        Family::CompositeMlDsa => {
            let Some(set) = composite::Set::of_flags(k.flags) else { return INVALID_HANDLE };
            let (st, size) = composite::sign(set, output == 0, cb_output);
            ptr::write_u32(result, size);
            return st;
        }
        Family::Ecdh | Family::Dh | Family::MlKem | Family::CompositeMlKem => return NOT_SUPPORTED,
    }
    let mut m = match material(h) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let st = sign(&k, &m, info, input, cb_input, output, cb_output, result, flags);
    wipe_vec(&mut m);
    st
}

#[allow(clippy::too_many_arguments)]
fn sign(
    k: &Key,
    m: &[u8],
    info: u64,
    input: u64,
    cb_input: u32,
    output: u64,
    cb_output: u32,
    result: u64,
    flags: u32,
) -> u32 {
    let rsa = k.family.is_rsa();
    let size = if rsa {
        crsa::modulus_len(m) as u32
    } else if k.family == Family::Dsa {
        dsa::signature_len(m) as u32
    } else {
        let Some(id) = k.curve_id() else { return INVALID_HANDLE };
        2 * ecc::order_len(id) as u32
    };
    ptr::write_u32(result, size);
    if let Err(e) = sign_flags(k, flags, info, false) {
        return e;
    }
    if k.stage != Stage::Private {
        return INVALID_PARAMETER;
    }
    if output == 0 {
        return SUCCESS;
    }
    if cb_output < size {
        return BUFFER_TOO_SMALL;
    }
    if input == 0 {
        return INVALID_PARAMETER;
    }
    let mut f = fill;
    let mut rng = Rng::new(&mut f);
    let r = if rsa {
        let scheme = match rsa_scheme(flags, info) {
            Ok(s) => s,
            Err(e) => return e,
        };
        if let Err(e) = crsa::sign_check(scheme, m, cb_input as usize) {
            return e;
        }
        let msg = match copy_in(input, cb_input as usize) {
            Ok(v) => v,
            Err(e) => return e,
        };
        crsa::sign(m, scheme, &msg, &mut rng)
    } else if k.family == Family::Dsa {
        // r1 `dsasign-dsa1024-lengths`: exactly q's length.
        if !dsa::input_ok(m, cb_input as usize) {
            return INVALID_PARAMETER;
        }
        let msg = match copy_in(input, cb_input as usize) {
            Ok(v) => v,
            Err(e) => return e,
        };
        dsa::sign(m, &msg, &mut rng)
    } else {
        if cb_input == 0 {
            return INVALID_PARAMETER;
        }
        let Some(id) = k.curve_id() else { return INVALID_HANDLE };
        let f = ecc::field_len(id);
        let msg = match copy_in(input, cb_input as usize) {
            Ok(v) => v,
            Err(e) => return e,
        };
        ecc::sign(id, &m[2 * f..3 * f], &msg, &mut rng)
    };
    match r {
        Ok(sig) => {
            ptr::probe_write(output, u64::from(size));
            ptr::copy(output, sig.as_ptr() as u64, u64::from(size));
            SUCCESS
        }
        Err(e) => e,
    }
}

/// `NTSTATUS BCryptVerifySignature(BCRYPT_KEY_HANDLE hKey, VOID
/// *pPaddingInfo, PUCHAR pbHash, ULONG cbHash, PUCHAR pbSignature, ULONG
/// cbSignature, ULONG dwFlags)` (r1 `rsasign-verify`, `eccsign-*-verify`,
/// `prec-verify`): the key; the flags and structure; a NULL hash or
/// signature `STATUS_INVALID_PARAMETER`; the hash name; the check
/// (`STATUS_INVALID_SIGNATURE` for a mismatch).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptVerifySignature(
    h: Ptr,
    info: Ptr,
    hash: Ptr,
    cb_hash: u32,
    sig: Ptr,
    cb_sig: u32,
    flags: u32,
) -> u32 {
    let h = nt_types::wide(h);
    let info = nt_types::wide(info);
    let hash = nt_types::wide(hash);
    let sig = nt_types::wide(sig);
    if let Some(w) = crate::router::of(h) {
        return crate::router::verify_signature(
            &w,
            [info, hash, u64::from(cb_hash), sig, u64::from(cb_sig), u64::from(flags)],
        );
    }
    let k = match asym_key(h, NOT_SUPPORTED) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if k.stage == Stage::Pending {
        return INVALID_HANDLE;
    }
    match k.family {
        Family::Rsa | Family::RsaSign | Family::Ecdsa | Family::Dsa => {}
        Family::MlDsa | Family::CompositeMlDsa => return verify_mldsa(h, &k, info, hash, cb_hash, sig, cb_sig, flags),
        Family::Ecdh | Family::Dh | Family::MlKem | Family::CompositeMlKem => return NOT_SUPPORTED,
    }
    let rsa = k.family.is_rsa();
    if let Err(e) = sign_flags(&k, flags, info, true) {
        return e;
    }
    if hash == 0 || sig == 0 {
        return INVALID_PARAMETER;
    }
    let scheme = if rsa {
        match rsa_scheme(flags, info) {
            Ok(s) => Some(s),
            Err(e) => return e,
        }
    } else {
        None
    };
    let (msg, s) = match (copy_in(hash, cb_hash as usize), copy_in(sig, cb_sig as usize)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    let mut m = match material(h) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let r = match scheme {
        Some(scheme) => crsa::verify(&m, scheme, &msg, &s),
        None if k.family == Family::Dsa => dsa::verify(&m, &msg, &s),
        None => match k.curve_id() {
            Some(id) => {
                if msg.is_empty() {
                    Err(INVALID_PARAMETER)
                } else {
                    ecc::verify(id, &m[..2 * ecc::field_len(id)], &msg, &s)
                }
            }
            None => Err(INVALID_HANDLE),
        },
    };
    wipe_vec(&mut m);
    r.err().unwrap_or(SUCCESS)
}

/// `BCryptVerifySignature` on an ML-DSA or Composite-ML-DSA key (FIPS 204
/// through `cng::asym::pq::verify`, composite-sigs through
/// `cng::asym::composite::verify`; **not observed**: no run shows Windows
/// producing either signature): the flags and structure
/// ([`pq::verify_flags`]); a NULL input or signature
/// `STATUS_INVALID_PARAMETER`; the `BCRYPT_PQDSA_PADDING_INFO` (pbCtx,
/// cbCtx, pszPrehashAlgId; a NULL pbCtx with a length
/// `STATUS_INVALID_PARAMETER`, a pre-hash name as RSA's `pszAlgId` is read);
/// the mode ([`pq::verify_mode`]); the check. A composite signature takes
/// the message and an application context only: external mu and a
/// pre-hash name are `STATUS_INVALID_PARAMETER` (Composite-ML-DSA hashes
/// the message itself; not observed).
#[allow(clippy::too_many_arguments)]
fn verify_mldsa(h: u64, k: &Key, info: u64, input: u64, cb_input: u32, sig: u64, cb_sig: u32, flags: u32) -> u32 {
    let set = if k.family == Family::CompositeMlDsa {
        match composite::Set::of_flags(k.flags) {
            Some(c) => Err(c),
            None => return INVALID_HANDLE,
        }
    } else {
        match pq::Set::of_flags(k.flags) {
            Some(s) => Ok(s),
            None => return INVALID_HANDLE,
        }
    };
    if let Err(e) = pq::verify_flags(flags, info == 0) {
        return e;
    }
    if input == 0 || sig == 0 {
        return INVALID_PARAMETER;
    }
    let (ctx_at, cb_ctx, alg) = if info != 0 {
        let p = GuestPtr::<BCryptPqdsaPaddingInfo>::new(info);
        (
            field!(p, BCryptPqdsaPaddingInfo.ctx).read(),
            field!(p, BCryptPqdsaPaddingInfo.cb_ctx).read(),
            field!(p, BCryptPqdsaPaddingInfo.prehash_alg_id).read(),
        )
    } else {
        (0, 0, 0)
    };
    if cb_ctx != 0 && ctx_at == 0 {
        return INVALID_PARAMETER;
    }
    let prehash = if alg != 0 {
        match ca::hash_name(units(nt_types::wide(alg))) {
            Ok(x) => Some(x),
            Err(e) => return e,
        }
    } else {
        None
    };
    let (ctx, msg, s) = match (
        copy_in(nt_types::wide(ctx_at), cb_ctx as usize),
        copy_in(input, cb_input as usize),
        copy_in(sig, cb_sig as usize),
    ) {
        (Ok(a), Ok(b), Ok(c)) => (a, b, c),
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return e,
    };
    let mode = match pq::verify_mode(flags, &ctx, prehash) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let mut m = match material(h) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let r = match (set, mode) {
        (Ok(set), mode) => pq::verify(set, &m, mode, &msg, &s),
        (Err(c), pq::Mode::Pure(ctx)) => composite::verify(c, &m, ctx, &msg, &s),
        (Err(_), _) => Err(INVALID_PARAMETER),
    };
    wipe_vec(&mut m);
    r.err().unwrap_or(SUCCESS)
}

// ------------------------------------------------------------ key encapsulation

/// The ML-KEM or Composite-ML-KEM key at `h` and its KEM, or how the handle
/// fails: NULL or not a key `STATUS_INVALID_HANDLE` (r1 `kem-other-keys
/// null-key=0xc0000008`, `decaps-null-key=0xc0000008`); another family's
/// key `STATUS_NOT_SUPPORTED` (`rsa=0xc00000bb`, `mldsa=0xc00000bb`); a
/// pending key `STATUS_INVALID_HANDLE` (not observed, as signing;
/// [`Kem::of`]).
fn kem_key(h: u64) -> Result<(Key, Kem), u32> {
    let k = asym_key(h, NOT_SUPPORTED)?;
    let kem = Kem::of(&k)?;
    Ok((k, kem))
}

/// `NTSTATUS BCryptEncapsulate(BCRYPT_KEY_HANDLE hKey, PUCHAR pbSecretKey,
/// ULONG cbSecretKey, ULONG *pcbSecretKey, PUCHAR pbCipherText, ULONG
/// cbCipherText, ULONG *pcbCipherText, ULONG dwFlags)` (r1 `kem-*`, r2
/// `pq2-mlkem768-exact`): the key ([`kem_key`]), the arguments
/// ([`pq::encapsulate_args`]), FIPS 203's encapsulation with m from Task
/// 35's source (and, on a composite key, the ephemeral traditional key and
/// the combiner, `cng::asym::composite::encapsulate`, r3 `pq3-cmlkem-kem-*`);
/// the secret and the ciphertext, then their sizes.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptEncapsulate(
    h: Ptr,
    secret: Ptr,
    cb_secret: u32,
    pcb_secret: Ptr,
    ct: Ptr,
    cb_ct: u32,
    pcb_ct: Ptr,
    flags: u32,
) -> u32 {
    let h = nt_types::wide(h);
    let secret = nt_types::wide(secret);
    let pcb_secret = nt_types::wide(pcb_secret);
    let ct = nt_types::wide(ct);
    let pcb_ct = nt_types::wide(pcb_ct);
    let (_, kem) = match kem_key(h) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let call = kem.encapsulate_args(
        pcb_secret == 0,
        pcb_ct == 0,
        flags,
        (secret != 0).then_some(cb_secret),
        (ct != 0).then_some(cb_ct),
    );
    match call {
        Ok(pq::KemCall::Query) => {
            ptr::write_u32(pcb_secret, pq::SECRET_LEN as u32);
            ptr::write_u32(pcb_ct, kem.ciphertext_len() as u32);
            return SUCCESS;
        }
        Ok(pq::KemCall::Run) => {}
        Err(e) => return e,
    }
    let mut m = match material(h) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let mut f = fill;
    let mut rng = Rng::new(&mut f);
    let r = kem.encapsulate(&m, &mut rng);
    wipe_vec(&mut m);
    let (c, mut k) = match r {
        Ok(v) => v,
        Err(e) => return e,
    };
    ptr::probe_write(secret, k.len() as u64);
    ptr::probe_write(ct, c.len() as u64);
    ptr::copy(secret, k.as_ptr() as u64, k.len() as u64);
    ptr::copy(ct, c.as_ptr() as u64, c.len() as u64);
    wipe_vec(&mut k);
    ptr::write_u32(pcb_secret, pq::SECRET_LEN as u32);
    ptr::write_u32(pcb_ct, c.len() as u32);
    SUCCESS
}

/// `NTSTATUS BCryptDecapsulate(BCRYPT_KEY_HANDLE hKey, PUCHAR pbCipherText,
/// ULONG cbCipherText, PUCHAR pbSecretKey, ULONG cbSecretKey, ULONG
/// *pcbSecretKey, ULONG dwFlags)` (r1 `kem-*-public-only`, r2
/// `pq2-mlkem768-exact`): the key ([`kem_key`]), the arguments
/// ([`pq::decapsulate_args`]), FIPS 203's decapsulation (a changed
/// ciphertext gives the implicit-rejection secret, r2 `decaps-tampered=0x0`;
/// on a composite key combined with the traditional secret,
/// `cng::asym::composite::decapsulate`, r3 `tampered-secret`); the secret,
/// then its size.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDecapsulate(
    h: Ptr,
    ct: Ptr,
    cb_ct: u32,
    secret: Ptr,
    cb_secret: u32,
    pcb_secret: Ptr,
    flags: u32,
) -> u32 {
    let h = nt_types::wide(h);
    let ct = nt_types::wide(ct);
    let secret = nt_types::wide(secret);
    let pcb_secret = nt_types::wide(pcb_secret);
    let (k, kem) = match kem_key(h) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let call = kem.decapsulate_args(
        k.stage,
        pcb_secret == 0,
        flags,
        (ct != 0).then_some(cb_ct),
        (secret != 0).then_some(cb_secret),
    );
    match call {
        Ok(pq::KemCall::Query) => {
            ptr::write_u32(pcb_secret, pq::SECRET_LEN as u32);
            return SUCCESS;
        }
        Ok(pq::KemCall::Run) => {}
        Err(e) => return e,
    }
    let c = match copy_in(ct, cb_ct as usize) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut m = match material(h) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let r = kem.decapsulate(&m, &c);
    wipe_vec(&mut m);
    let mut out = match r {
        Ok(v) => v,
        Err(e) => return e,
    };
    ptr::probe_write(secret, out.len() as u64);
    ptr::copy(secret, out.as_ptr() as u64, out.len() as u64);
    wipe_vec(&mut out);
    ptr::write_u32(pcb_secret, pq::SECRET_LEN as u32);
    SUCCESS
}

// ------------------------------------------------------------ encryption

/// `BCryptEncrypt` and `BCryptDecrypt`'s kind-5 row, after `pcbResult` and
/// the key (r1 `rsaenc-*`, `prec-encrypt`, `keyops-*`): a pending key
/// `STATUS_INVALID_HANDLE`; anything but RSA `STATUS_NOT_SUPPORTED`; flags
/// among `BCRYPT_PAD_NONE`, `_PKCS1`, `_OAEP` (PKCS#1 taken over OAEP; 0 is
/// raw); an encryption's output size (a NULL output a query, a short one
/// `STATUS_BUFFER_TOO_SMALL`) before the padding structure; OAEP's
/// structure; the input; a decryption's plaintext size after decrypting.
/// `pbIV` is ignored (r1 `rsaenc-args with-iv=0x0`).
#[allow(clippy::too_many_arguments)]
pub fn crypt(
    dir: Dir,
    h: u64,
    input: u64,
    cb_input: u32,
    info: u64,
    output: u64,
    cb_output: u32,
    result: u64,
    flags: u32,
) -> u32 {
    let Some(k) = key_words(h) else { return INVALID_HANDLE };
    if k.stage == Stage::Pending {
        return INVALID_HANDLE;
    }
    if k.family != Family::Rsa {
        return NOT_SUPPORTED;
    }
    if flags & !(pad::NONE | pad::PKCS1 | pad::OAEP) != 0 {
        return INVALID_PARAMETER;
    }
    let mut m = match material(h) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let st = crypt_rsa(dir, &k, &m, input, cb_input, info, output, cb_output, result, flags);
    wipe_vec(&mut m);
    st
}

#[allow(clippy::too_many_arguments)]
fn crypt_rsa(
    dir: Dir,
    k: &Key,
    m: &[u8],
    input: u64,
    cb_input: u32,
    info: u64,
    output: u64,
    cb_output: u32,
    result: u64,
    flags: u32,
) -> u32 {
    let _ = k;
    let size = crsa::modulus_len(m) as u32;
    // OAEP's label is read first: a NULL label with a length faults before
    // `*pcbResult` is written (r1 `rsaenc-oaep-null-label-len5
    // st=exc:0xc0000005 res=untouched`).
    let oaep = flags & pad::PKCS1 == 0 && flags & pad::OAEP != 0;
    let oaep_info = GuestPtr::<BCryptOaepPaddingInfo>::new(info);
    if oaep && info != 0 {
        let label = field!(oaep_info, BCryptOaepPaddingInfo.label).read();
        ptr::probe_read(nt_types::wide(label), u64::from(field!(oaep_info, BCryptOaepPaddingInfo.cb_label).read()));
    }
    // An encryption answers the ciphertext's length from here on, a
    // decryption 0 until it has a plaintext (r1 `rsaenc-pkcs1 len=118
    // st=0xc000000d res=128`, `rsaenc-oaep-null-alg res=128`,
    // `rsaenc-pkcs1-sizes dec-bad-block-res=0`).
    ptr::write_u32(result, if dir == Dir::Encrypt { size } else { 0 });
    if dir == Dir::Encrypt {
        if output == 0 {
            return SUCCESS;
        }
        if cb_output < size {
            return BUFFER_TOO_SMALL;
        }
    }
    let scheme = if flags & pad::PKCS1 != 0 {
        Crypt::Pkcs1
    } else if flags & pad::OAEP != 0 {
        if info == 0 {
            return INVALID_PARAMETER;
        }
        let alg = field!(oaep_info, BCryptOaepPaddingInfo.alg_id).read();
        let label = field!(oaep_info, BCryptOaepPaddingInfo.label).read();
        let cb_label = field!(oaep_info, BCryptOaepPaddingInfo.cb_label).read();
        if alg == 0 {
            return INVALID_PARAMETER;
        }
        let hash = match ca::hash_name(units(nt_types::wide(alg))) {
            Ok(h) => h,
            Err(e) => return e,
        };
        let l = match copy_in(nt_types::wide(label), cb_label as usize) {
            Ok(v) => v,
            Err(e) => return e,
        };
        Crypt::Oaep(hash, l.into_boxed_slice())
    } else {
        Crypt::Raw
    };
    if input == 0 {
        return INVALID_PARAMETER;
    }
    if dir == Dir::Decrypt && !crsa::is_private(m) {
        return INVALID_PARAMETER;
    }
    let mut data = match copy_in(input, cb_input as usize) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut f = fill;
    let mut rng = Rng::new(&mut f);
    let r = match dir {
        Dir::Encrypt => crsa::encrypt(m, &scheme, &data, &mut rng),
        Dir::Decrypt => crsa::decrypt(m, &scheme, &data, &mut rng),
    };
    wipe_vec(&mut data);
    let mut out = match r {
        Ok(v) => v,
        Err(e) => return e,
    };
    let n = out.len() as u32;
    let st = if output == 0 {
        SUCCESS
    } else if cb_output < n {
        BUFFER_TOO_SMALL
    } else {
        ptr::probe_write(output, u64::from(n));
        ptr::copy(output, out.as_ptr() as u64, u64::from(n));
        SUCCESS
    };
    wipe_vec(&mut out);
    ptr::write_u32(result, n);
    st
}

// ------------------------------------------------------------ properties

/// `BCryptGetProperty` on a kind-5 key (r1 `props-*`, D624 item 4).
pub fn get_property(h: u64, name: u64, output: u64, cb_output: u32, result: u64, flags: u32) -> u32 {
    let Some(k) = key_words(h) else { return INVALID_HANDLE };
    if let Err(e) = state::check_args(flags, name == 0, result == 0) {
        return e;
    }
    let prop = match state::find_property(units(name)) {
        Ok(p) => p,
        Err(NOT_SUPPORTED) => return ca::unknown_property(&k),
        Err(e) => return e,
    };
    let provider = ptr::load_u64(field!(header(h), ObjectHeader.provider).addr());
    // An ML-DSA or ML-KEM key writes 0 first; a short buffer and a refused
    // name leave it (r1 `props-mldsa44-sizes keylength-3=0xc0000023 cb3=0`,
    // `props-mlkem768-sizes keylength-null=0xc00000bb cb=0`).
    let zero = ca::writes_zero_size(&k);
    if zero {
        ptr::write_u32(result, 0);
    }
    let mut m = if k.family.is_ffc() || (k.family.is_rsa() && k.stage != Stage::Pending) {
        match material(h) {
            Ok(m) => m,
            Err(e) => return e,
        }
    } else {
        Vec::new()
    };
    let r = ca::key_property(&k, &m, prop, provider);
    wipe_vec(&mut m);
    match r {
        Ok(Answered::Fixed(answer)) => {
            let short = if zero { 0 } else { answer.size() };
            let (status, size) = state::fits(&answer, output == 0, cb_output, short);
            ptr::write_u32(result, size);
            if status == SUCCESS
                && output != 0
                && let Err(e) = crate::write_answer(&answer, output)
            {
                return e;
            }
            status
        }
        // DH's parameters (r1 `props-dh DHParameters=len:268:...`), with the
        // size conventions of every other answer.
        Ok(Answered::Bytes(b)) => {
            let size = b.len() as u32;
            let status = if output == 0 || cb_output >= size { SUCCESS } else { BUFFER_TOO_SMALL };
            ptr::write_u32(result, size);
            if status == SUCCESS && output != 0 {
                ptr::probe_write(output, u64::from(size));
                ptr::copy(output, b.as_ptr() as u64, u64::from(size));
            }
            status
        }
        Err(e) => e,
    }
}

/// `BCryptSetProperty` on a kind-5 key (r1 `gen-unfinalized-RSA`,
/// `gen-curve-on-key-*`, `props-*-set`).
pub fn set_property(h: u64, name: u64, input: u64, cb_input: u32, flags: u32) -> u32 {
    let Some(k) = key_words(h) else { return INVALID_HANDLE };
    if let Err(e) = state::check_args(flags, name == 0, input == 0) {
        return e;
    }
    let prop = match state::find_property(units(name)) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let change = match ca::set_property(
        &k,
        prop,
        cb_input,
        || ptr::read_u32(input),
        units(input),
        || copy_in(input, cb_input as usize),
    ) {
        Ok(c) => c,
        Err(e) => return e,
    };
    if change == SetKey::Nothing {
        return SUCCESS;
    }
    // DH and DSA parameters become the pending key's material.
    let mut block = match &change {
        SetKey::Params(_, m) => match material_block(m) {
            Ok(b) => Some((b, m.len() as u32)),
            Err(e) => return e,
        },
        _ => None,
    };
    let busy = lock(h);
    let mut old = None;
    let st = match key_words(h) {
        Some(now) if now.stage != Stage::Pending => match change {
            SetKey::FinalBits(b) => {
                store_words(h, &ca::with(now, &change));
                // `BitLength` is the RSA blob's second word: the key's copy
                // holds it when it has 8 bytes.
                let block = ptr::load_u64(field!(header(h), ObjectHeader.block).addr());
                if block != 0 && ptr::load_u32(field!(header(h), ObjectHeader.count).addr()) >= 8 {
                    let blob = GuestPtr::<BCryptRsaKeyBlob>::new(block);
                    ptr::store_u32(field!(blob, BCryptRsaKeyBlob.bit_length).addr(), b);
                }
                SUCCESS
            }
            _ => NOT_SUPPORTED,
        },
        Some(now) if now.stage == Stage::Pending => {
            store_words(h, &ca::with(now, &change));
            if let Some((b, n)) = block.take() {
                old = material_back(
                    ptr::load_u64(field!(header(h), ObjectHeader.block).addr()),
                    ptr::load_u32(field!(header(h), ObjectHeader.count).addr()),
                );
                // The key's now: `destroy` takes it back.
                ptr::store_u64(field!(header(h), ObjectHeader.block).addr(), b.into_raw());
                ptr::store_u32(field!(header(h), ObjectHeader.count).addr(), n);
            }
            SUCCESS
        }
        _ => NOT_SUPPORTED,
    };
    drop(busy);
    // The material replaced, or the new block not taken, wiped and freed.
    drop((old, block));
    st
}

// ------------------------------------------------------------ secrets

/// Is the value at `h` (a pointer) a secret object? For the property
/// functions.
pub fn is_secret(h: u64) -> bool {
    cng::pseudo::classify(h) == cng::pseudo::Kind::Pointer && tag_at(h) == tag::SECRET
}

fn secret_ok(h: u64) -> bool {
    h != 0 && tag_at(h) == tag::SECRET && h.is_multiple_of(16)
}

/// `NTSTATUS BCryptSecretAgreement(BCRYPT_KEY_HANDLE hPrivKey,
/// BCRYPT_KEY_HANDLE hPubKey, BCRYPT_SECRET_HANDLE *phAgreedSecret, ULONG
/// dwFlags)` (r1 `agree-*`, `prec-agree`, D624 item 8): both keys
/// (`STATUS_INVALID_HANDLE`; a cipher key `STATUS_NOT_SUPPORTED`);
/// `phAgreedSecret` and the flags; a private key that does not agree
/// `STATUS_NOT_SUPPORTED`; keys of other families or curves
/// `STATUS_INVALID_PARAMETER`; a public-only private key faults (r1
/// `agree-mismatch public-priv=exc:0xc0000005`); the secret, owning Z.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptSecretAgreement(private: Ptr, public: Ptr, out: Ptr, flags: u32) -> u32 {
    let private = nt_types::wide(private);
    let public = nt_types::wide(public);
    let out = nt_types::wide(out);
    if let Some(w) = crate::router::of(private) {
        return crate::router::secret_agreement(&w, public, out, flags);
    }
    let kp = match asym_key(private, NOT_SUPPORTED) {
        Ok(k) => k,
        Err(e) => return e,
    };
    // A third-party provider's public key (Task 39, D644 item 6: router
    // probe r2 `mix-agree-ecdh-toy st=0xc000000d`).
    if crate::router::of(public).is_some() {
        return INVALID_PARAMETER;
    }
    let kq = match asym_key(public, INVALID_HANDLE) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if out == 0 || flags != 0 {
        return INVALID_PARAMETER;
    }
    match kp.family {
        Family::Ecdh | Family::Dh => {}
        _ => return NOT_SUPPORTED,
    }
    if kp.stage == Stage::Pending || kq.stage == Stage::Pending {
        return INVALID_HANDLE;
    }
    if kq.family != kp.family || kq.curve_id() != kp.curve_id() {
        return INVALID_PARAMETER;
    }
    let (mut mp, mut mq) = match (material(private), material(public)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    let r = agree(&kp, &mp, &mq);
    wipe_vec(&mut mp);
    wipe_vec(&mut mq);
    let r = match r {
        Err(ACCESS_VIOLATION) => {
            im::RtlRaiseStatus(ACCESS_VIOLATION);
            return ACCESS_VIOLATION;
        }
        r => r,
    };
    let mut z = match r {
        Ok(z) => z,
        Err(e) => return e,
    };
    let size = size_of::<Secret>() as u64;
    let Some(secret) = SecretBlock::new_zeroed(size) else {
        wipe_vec(&mut z);
        return NO_MEMORY;
    };
    let s = secret.addr();
    ptr::store_u32(field!(header(s), ObjectHeader.alg).addr(), kp.alg as u32);
    ptr::store_u32(field!(header(s), ObjectHeader.flags).addr(), 0);
    ptr::store_u32(field!(header(s), ObjectHeader.busy).addr(), 0);
    ptr::store_u32(field!(header(s), ObjectHeader.used).addr(), size as u32);
    ptr::store_u64(
        field!(header(s), ObjectHeader.provider).addr(),
        ptr::load_u64(field!(header(private), ObjectHeader.provider).addr()),
    );
    ptr::store_u32(field!(header(s), ObjectHeader.count).addr(), z.len() as u32);
    ptr::copy(field!(secret_object(s), Secret.z).addr(), z.as_ptr() as u64, z.len() as u64);
    wipe_vec(&mut z);
    ptr::store_u32(head_tag(s).addr(), tag::SECRET);
    // The program's handle: BCryptDestroySecret takes it back.
    ptr::write_ptr(out, secret.into_raw());
    SUCCESS
}

/// Z of private key `kp` (material `mp`) with peer material `mq` (same
/// family and curve): ECDH's x-coordinate; DH's y^x mod p, keys of other
/// groups `STATUS_INVALID_PARAMETER` (r1 `agree-mismatch dh-groups`). A
/// public-only private key is `STATUS_ACCESS_VIOLATION`, raised by the
/// caller (r1 `agree-mismatch public-priv=exc:0xc0000005`; DH's not
/// observed and answered alike).
fn agree(kp: &Key, mp: &[u8], mq: &[u8]) -> Result<Vec<u8>, u32> {
    if kp.family == Family::Dh {
        if !dh::same_group(mp, mq) {
            return Err(INVALID_PARAMETER);
        }
        if kp.stage != Stage::Private {
            return Err(ACCESS_VIOLATION);
        }
        return dh::agree(mp, mq);
    }
    let Some(id) = kp.curve_id() else { return Err(INVALID_HANDLE) };
    if kp.stage != Stage::Private {
        return Err(ACCESS_VIOLATION);
    }
    let f = ecc::field_len(id);
    if mp.len() < 3 * f || mq.len() < 2 * f {
        return Err(INVALID_HANDLE);
    }
    ecc::agree(id, &mp[2 * f..3 * f], &mq[..2 * f])
}

/// `NTSTATUS BCryptDestroySecret(BCRYPT_SECRET_HANDLE hSecret)` (r1
/// `agree-secret-handle`): anything but a live secret is
/// `STATUS_INVALID_HANDLE`; the tag is cleared first by compare-and-swap,
/// then the whole object is wiped and freed.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDestroySecret(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    if let Some(w) = crate::router::of(h) {
        return crate::router::destroy_secret(&w);
    }
    if !secret_ok(h) || !ptr::cas_u32(head_tag(h).addr(), tag::SECRET, 0) {
        return INVALID_HANDLE;
    }
    drop(SecretBlock::from_raw(h, size_of::<Secret>() as u64));
    SUCCESS
}

/// `BCryptGetProperty` on a secret (r1 `agree-secret-handle`): only
/// `ProviderHandle` answers; every other name is `STATUS_INVALID_HANDLE`.
pub fn secret_get_property(h: u64, name: u64, output: u64, cb_output: u32, result: u64, flags: u32) -> u32 {
    if !secret_ok(h) {
        return INVALID_HANDLE;
    }
    if let Err(e) = state::check_args(flags, name == 0, result == 0) {
        return e;
    }
    match state::find_property(units(name)) {
        Ok(cng::prop::Prop::ProviderHandle) => {}
        _ => return INVALID_HANDLE,
    }
    let answer = cng::prop::Answer::Handle(ptr::load_u64(field!(header(h), ObjectHeader.provider).addr()));
    let (status, size) = state::fits(&answer, output == 0, cb_output, 8);
    ptr::write_u32(result, size);
    if status == SUCCESS
        && output != 0
        && let Err(e) = crate::write_answer(&answer, output)
    {
        return e;
    }
    status
}

/// Every buffer of a `BCryptBufferDesc`, in order (a NULL list is empty; a
/// NULL `pBuffers` with a count faults, r1 `derive-list null-buffers=exc`).
fn read_list(list: u64) -> Vec<(u32, Param)> {
    let mut v = Vec::new();
    if list == 0 {
        return v;
    }
    let list = GuestPtr::<BCryptBufferDesc>::new(list);
    let n = field!(list, BCryptBufferDesc.c_buffers).read();
    let array = GuestPtr::<BCryptBuffer>::new(nt_types::wide(field!(list, BCryptBufferDesc.p_buffers).read()));
    if n != 0 && array.is_null() {
        im::RtlRaiseStatus(ACCESS_VIOLATION);
        return v;
    }
    for i in 0..n as usize {
        let e = array.add(i);
        let ty = field!(e, BCryptBuffer.buffer_type).read();
        let p = Param {
            cb: field!(e, BCryptBuffer.cb_buffer).read(),
            addr: nt_types::wide(field!(e, BCryptBuffer.pv_buffer).read()),
        };
        v.push((ty, p));
    }
    v
}

/// `NTSTATUS BCryptDeriveKey(BCRYPT_SECRET_HANDLE hSharedSecret, LPCWSTR
/// pwszKDF, BCryptBufferDesc *pParameterList, PUCHAR pbDerivedKey, ULONG
/// cbDerivedKey, ULONG *pcbResult, ULONG dwFlags)` (r1 `derive-*`,
/// `prec-derive`, D624 item 8): the secret; `pcbResult`, the flags, a NULL
/// name; the name; the list; [`csec::plan`]; a NULL output or a zero
/// length a size query; the derivation; `*pcbResult` the bytes written.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDeriveKey(
    h: Ptr,
    kdf: Ptr,
    list: Ptr,
    output: Ptr,
    cb_output: u32,
    result: Ptr,
    flags: u32,
) -> u32 {
    let h = nt_types::wide(h);
    let kdf = nt_types::wide(kdf);
    let list = nt_types::wide(list);
    let output = nt_types::wide(output);
    let result = nt_types::wide(result);
    if let Some(w) = crate::router::of(h) {
        return crate::router::derive_key(&w, [kdf, list, output, u64::from(cb_output), result, u64::from(flags)]);
    }
    if !secret_ok(h) {
        return INVALID_HANDLE;
    }
    if let Err(e) = csec::args(result == 0, flags, kdf == 0) {
        return e;
    }
    let which = match csec::kdf_name(units(kdf)) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let params = read_list(list);
    let z_len = ptr::load_u32(field!(header(h), ObjectHeader.count).addr());
    let spent = ptr::load_u32(field!(header(h), ObjectHeader.flags).addr()) & csec::flag::SPENT != 0;
    let concat_default = match z_len {
        0..=32 => cng::hash::HashAlg::Sha256,
        33..=48 => cng::hash::HashAlg::Sha384,
        _ => cng::hash::HashAlg::Sha512,
    };
    let query = output == 0 || cb_output == 0;
    let mut read = |p: Param, i: usize| GuestPtr::<u16>::new(p.addr).add(i).read();
    let mut int = |p: Param| ptr::read_u32(p.addr);
    let plan =
        match csec::plan(which, &params, flags, query, cb_output, z_len, concat_default, spent, &mut read, &mut int) {
            Ok(p) => p,
            Err(ACCESS_VIOLATION) => {
                im::RtlRaiseStatus(ACCESS_VIOLATION);
                return ACCESS_VIOLATION;
            }
            Err(e) => return e,
        };
    if query {
        ptr::write_u32(result, plan.out_len);
        return SUCCESS;
    }
    let mut bytes: Vec<(u32, Vec<u8>)> = Vec::new();
    for (t, p) in &params {
        match copy_in(p.addr, p.cb as usize) {
            Ok(b) => bytes.push((*t, b)),
            Err(e) => return e,
        }
    }
    let busy = lock(h);
    let z_at = GuestSlice::new(field!(secret_object(h), Secret.z).cast::<u8>(), z_len as usize);
    let mut z = Vec::new();
    if z.try_reserve_exact(z_at.len()).is_err() {
        drop(busy);
        return NO_MEMORY;
    }
    z.resize(z_at.len(), 0);
    z_at.read_into(&mut z);
    if which == Kdf::Concat {
        // SP 800-56A's Z is destroyed after its use (D624 item 8).
        ptr::store_u32(
            field!(header(h), ObjectHeader.flags).addr(),
            ptr::load_u32(field!(header(h), ObjectHeader.flags).addr()) | csec::flag::SPENT,
        );
        z_at.wipe();
    }
    drop(busy);
    let mut out = alloc::vec![0u8; plan.out_len as usize];
    let view: Vec<(u32, &[u8])> = bytes.iter().map(|(t, b)| (*t, b.as_slice())).collect();
    csec::run(&plan, &z, &view, &mut out);
    wipe_vec(&mut z);
    for (_, b) in bytes.iter_mut() {
        wipe_vec(b);
    }
    ptr::probe_write(output, u64::from(plan.out_len));
    ptr::copy(output, out.as_ptr() as u64, u64::from(plan.out_len));
    wipe_vec(&mut out);
    ptr::write_u32(result, plan.out_len);
    SUCCESS
}
