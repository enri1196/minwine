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

extern crate alloc;

use crate::handle::{HBcryptAlg, HBcryptKey, HBcryptSecret, Padding};
use crate::kdf::param;
use crate::key::Args;
use crate::object::{Contents, Header, Layout, NewObject, Object, Retired, block_of};
use crate::ptr::{self, GuestPtr, GuestSlice, copy_in, slice_of};
use crate::{Get, Set, algorithm, fault, router, units};
use alloc::vec::Vec;
use cng::asym::rsa::{self as crsa, BCryptRsaKeyBlob, Crypt, Scheme};
use cng::asym::secret::{self as csec, Kdf, Secret};
use cng::asym::{
    self as ca, Answered, AsymKey, BCryptOaepPaddingInfo, BCryptPqdsaPaddingInfo, BCryptPssPaddingInfo, Family, Kem,
    Key, Rng, SetKey, Stage, composite, dh, dsa, ecc, pad, pq,
};
use cng::cipher::{CipherKey, Dir};
use cng::hash::{self as ch, object_kind};
use cng::kdf::{BCryptBuffer, BCryptBufferDesc, Param};
use cng::pseudo;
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
    crate::BCryptGenRandom(HBcryptAlg::NULL, ptr::start_of_mut(dst), dst.len() as u32, SYSTEM_RNG)
}

fn wipe_vec(v: &mut [u8]) {
    ch::wipe(v);
}

// ------------------------------------------------------------ key objects

/// The words of `key`, which is locked as `state`.
fn words_in(key: Object<AsymKey>, state: &Contents<AsymKey>) -> Result<Key, u32> {
    let words = [state.stage(), state.bits(), state.curve(), state.key_flags()].map(GuestPtr::load);
    let [stage, bits, curve, flags] = words;
    Key::of_words(key.alg, stage, bits, curve, flags).ok_or(INVALID_HANDLE)
}

fn key_words(key: Object<AsymKey>) -> Result<Key, u32> {
    words_in(key, &*key.lock()?)
}

fn store_words(key: &Contents<AsymKey>, k: &Key) {
    key.stage().store(k.stage.word());
    key.bits().store(k.bits);
    key.curve().store(k.curve_word());
    key.key_flags().store(k.flags);
}

/// The key's words and a copy of its material, which belong together: another
/// thread may have changed a key's length, or finished a pending one, since the
/// words were looked at first.
fn material(key: Object<AsymKey>) -> Result<(Key, Vec<u8>), u32> {
    let (m, k) = key.look(|state| words_in(key, state))?;
    Ok((k?, m))
}

/// What `f` finds in the key's words and a copy of its material, which is wiped
/// after it. `f` touches no memory of the program's: a fault there would leave
/// the copy (D1433).
fn with_material<R>(key: Object<AsymKey>, f: impl FnOnce(&Key, &[u8]) -> R) -> Result<R, u32> {
    let (k, mut m) = material(key)?;
    let found = f(&k, &m);
    wipe_vec(&mut m);
    Ok(found)
}

/// Make a key object of `k` (and `m`, its material, if it has one) and
/// publish it in `*out`.
fn make_key(k: &Key, provider: HBcryptAlg, m: Option<&[u8]>, out: GuestPtr<HBcryptKey>) -> u32 {
    let Some(key) = NewObject::<AsymKey>::zeroed() else { return NO_MEMORY };
    let m = m.unwrap_or_default();
    let block = match block_of(slice_of(m)) {
        Ok(b) => b,
        Err(e) => return e,
    };
    let size = size_of::<AsymKey>() as u32;
    key.describe(Header {
        kind: object_kind::ASYMMETRIC_KEY,
        alg: k.alg as u32,
        flags: key.allocated(),
        used: size,
        provider,
        block,
        count: m.len() as u32,
        extra: size,
    });
    store_words(&key, k);
    // The program's handle: BCryptDestroyKey takes it back (`destroy`).
    out.write(key.publish());
    SUCCESS
}

/// The kind-5 key `h` names and its words, or how the handle fails: NULL,
/// another object or a destroyed key `STATUS_INVALID_HANDLE`; a cipher or
/// KDF key `not_asym` (r1 `keyops-symmetric aes-sign=0xc00000bb`).
fn asym_key(h: HBcryptKey, not_asym: u32) -> Result<(Object<AsymKey>, Key), u32> {
    let key = Object::named(h, tag::KEY).ok_or(INVALID_HANDLE)?;
    let key = key.downcast::<AsymKey>().ok_or(not_asym)?;
    Ok((key, key_words(key)?))
}

/// `BCryptDestroyKey`'s kind-5 row (the handle is gone already): the
/// material and the object are wiped and freed.
pub fn destroy(key: Retired<AsymKey>) {
    drop(key.take_block());
    key.free_block();
}

// ------------------------------------------------------------ generation and import

/// `NTSTATUS BCryptGenerateKeyPair(BCRYPT_ALG_HANDLE hAlgorithm,
/// BCRYPT_KEY_HANDLE *phKey, ULONG dwLength, ULONG dwFlags)` (r1 `gen-*`,
/// `prec-genkeypair`): the handle, `phKey`, then [`ca::generate`]; a
/// pending key.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptGenerateKeyPair(alg: HBcryptAlg, out: GuestPtr<HBcryptKey>, bits: u32, flags: u32) -> u32 {
    if let Some(w) = router::of(alg) {
        return router::generate_key_pair(&w, out, bits, flags);
    }
    if alg.wide() == pseudo::CAPI_RSA {
        return generate_capi_rsa(out, bits, flags);
    }
    let (s, provider) = match algorithm(alg) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if out.is_null() {
        return INVALID_PARAMETER;
    }
    match ca::generate(&s, bits, flags) {
        Ok(k) => make_key(&k, provider, None, out),
        Err(e) => e,
    }
}

/// The key pair [`pseudo::CAPI_RSA`] stands for (D1405).
fn generate_capi_rsa(out: GuestPtr<HBcryptKey>, bits: u32, flags: u32) -> u32 {
    /// `BCRYPT_RSA_ALG_HANDLE`.
    const RSA_ALG: HBcryptAlg = HBcryptAlg::from_wide(0xE1);
    if out.is_null() || flags != 0 {
        return INVALID_PARAMETER;
    }
    let made = algorithm(RSA_ALG).and_then(|(s, provider)| Ok((ca::generate_capi_rsa(&s, bits)?, provider)));
    match made {
        Ok((k, provider)) => make_key(&k, provider, None, out),
        Err(e) => e,
    }
}

/// `NTSTATUS BCryptFinalizeKeyPair(BCRYPT_KEY_HANDLE hKey, ULONG dwFlags)`
/// (r1 `gen-unfinalized-RSA`, `gen-destroy-unfinalized-RSA`,
/// `keyops-symmetric aes-finalize`, `gen-dh-params`): the key,
/// [`ca::finalize_check`], then the material from Task 35's generator (over
/// the DH or DSA parameters a pending key holds, if any, which it replaces).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptFinalizeKeyPair(h: HBcryptKey, flags: u32) -> u32 {
    if let Some(w) = router::of(h) {
        return router::finalize_key_pair(&w, flags);
    }
    let (key, k) = match asym_key(h, NOT_SUPPORTED) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = ca::finalize_check(&k, flags) {
        return e;
    }
    let (k, mut params) = match material(key) {
        // Another thread finalized it first.
        Ok((k, _)) if k.stage != Stage::Pending => return INVALID_HANDLE,
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut f = fill;
    let mut rng = Rng::new(&mut f);
    let r = ca::finalize_with(&k, (!params.is_empty()).then_some(params.as_slice()), &mut rng);
    let mut m = match r {
        Ok(m) => m,
        Err(e) => {
            wipe_vec(&mut params);
            return e;
        }
    };
    let block = block_of(slice_of(&m));
    let count = m.len() as u32;
    wipe_vec(&mut m);
    let block = match block {
        Ok(b) => b,
        Err(e) => return e,
    };
    let state = match key.lock() {
        Ok(state) => state,
        Err(e) => return e,
    };
    if words_in(key, &state) != Ok(k) || !state.block_is(&params) {
        // Another thread finalized it first, or set its length or parameters:
        // the new block is dropped, once the key is unlocked, and the call
        // starts over, which refuses a key that is not pending.
        drop(state);
        drop(block);
        return BCryptFinalizeKeyPair(h, flags);
    }
    // The parameters the pending key held.
    let old = state.take_block();
    state.set_block(block);
    state.count().store(count);
    state.stage().store(Stage::Private.word());
    drop(state);
    drop(old);
    wipe_vec(&mut params);
    SUCCESS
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
    alg: HBcryptAlg,
    import_key: HBcryptKey,
    blob_type: GuestPtr<u16>,
    out: GuestPtr<HBcryptKey>,
    input: GuestPtr<u8>,
    cb_input: u32,
    flags: u32,
) -> u32 {
    let input = ptr::buffer(input, cb_input);
    if let Some(w) = router::of(alg) {
        return router::import_key_pair(&w, import_key, blob_type, out, input, flags);
    }
    let (s, provider) = match algorithm(alg) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if out.is_null() || blob_type.is_null() {
        return INVALID_PARAMETER;
    }
    let blob = match ca::blob(units(blob_type)) {
        Ok(b) => b,
        Err(e) => return e,
    };
    if !import_key.is_null() {
        return INVALID_HANDLE;
    }
    if flags & !ca::NO_KEY_VALIDATION != 0 {
        return INVALID_PARAMETER;
    }
    if Family::of_alg(s.alg).is_none() {
        return NOT_SUPPORTED;
    }
    if input.is_empty() {
        return ca::NTE_BAD_DATA;
    }
    let mut bytes = match copy_in(input) {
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
pub fn export(
    key: Object<AsymKey>,
    export_key: HBcryptKey,
    blob_type: GuestPtr<u16>,
    output: GuestSlice<u8>,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let k = match key_words(key) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if flags != 0 || blob_type.is_null() {
        return INVALID_PARAMETER;
    }
    if !export_key.is_null() {
        let cipher = Object::named(export_key, tag::KEY).and_then(Object::downcast::<CipherKey>);
        return if cipher.is_some() { NOT_SUPPORTED } else { INVALID_HANDLE };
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
        result.write(0);
    }
    let (k, mut m) = match material(key) {
        Ok(v) => v,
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
    let st = if output.is_null() {
        SUCCESS
    } else if output.len() < b.len() {
        ca::short_status(blob)
    } else if let Some(e) = ca::refused_on_write(&k, blob) {
        e
    } else {
        write_all(output.ptr(), &b);
        SUCCESS
    };
    let size = b.len() as u32;
    wipe_vec(&mut b);
    if !(zero && st != SUCCESS) {
        result.write(size);
    }
    st
}

/// `b` at `out`, which is touched to its end before any of it is written.
fn write_all(out: GuestPtr<u8>, b: &[u8]) {
    ptr::probe_write(GuestSlice::new(out, b.len()));
    ptr::write_bytes(out, b);
}

// ------------------------------------------------------------ signatures

/// The RSA scheme of `flags` and structure `padding` (r1
/// `rsasign-args`, `rsasign-pss-args`, `rsasign-verify`): PKCS#1 v1.5
/// (taken when both padding flags are set) or PSS with a structure;
/// `BCRYPT_PAD_PKCS1_OPTIONAL_HASH_OID` only at verification; any other flag
/// `STATUS_INVALID_PARAMETER`; flags 0 with a structure is PSS (r2). The
/// hash name is read later ([`rsa_scheme`]).
fn rsa_flags(flags: u32, padding: GuestPtr<Padding>, verify: bool) -> Result<(), u32> {
    let allowed = pad::PKCS1 | pad::PSS | if verify { pad::PKCS1_OPTIONAL_HASH_OID } else { 0 };
    if flags & !allowed != 0 || (flags & pad::PKCS1_OPTIONAL_HASH_OID != 0 && flags & pad::PKCS1 == 0) {
        return Err(INVALID_PARAMETER);
    }
    if padding.is_null() {
        return Err(INVALID_PARAMETER);
    }
    // Flags 0 with a structure is PSS, the structure read as
    // `BCRYPT_PSS_PADDING_INFO` (r2 `rsa2-flags0-pss-struct st=0x0`, a valid
    // PSS signature with the structure's salt; `rsa2-flags0-pkcs1-struct`
    // refused: the bytes after a PKCS#1 structure are a salt too long;
    // D625 item 3).
    Ok(())
}

/// The scheme the structure at `padding` names: PKCS#1 v1.5 when its flag is
/// set, PSS otherwise (flags 0 included).
fn rsa_scheme(flags: u32, padding: GuestPtr<Padding>) -> Result<Scheme, u32> {
    // `pszAlgId`, the first field of the PKCS#1 structure and of the PSS one.
    let info = padding.cast::<BCryptPssPaddingInfo>();
    let alg = ptr::read_pointer::<u16>(field!(info, BCryptPssPaddingInfo.alg_id));
    if flags & pad::PKCS1 != 0 {
        if alg.is_null() {
            return Ok(Scheme::Pkcs1(None));
        }
        let h = ca::hash_name(units(alg))?;
        return Ok(if flags & pad::PKCS1_OPTIONAL_HASH_OID != 0 {
            Scheme::Pkcs1Optional(h)
        } else {
            Scheme::Pkcs1(Some(h))
        });
    }
    let salt = field!(info, BCryptPssPaddingInfo.cb_salt).read();
    if alg.is_null() {
        return Err(INVALID_PARAMETER);
    }
    Ok(Scheme::Pss(ca::hash_name(units(alg))?, salt))
}

/// The ECDSA flags (r1 `eccsign-*-args`, r2 `ecc2-ecdsa-flags`): no
/// padding structure, flags 0, `BCRYPT_PAD_PKCS1` or `BCRYPT_PAD_PSS` (which
/// ECDSA ignores); anything else `STATUS_INVALID_PARAMETER`.
fn ecdsa_flags(flags: u32, padding: GuestPtr<Padding>) -> Result<(), u32> {
    if !padding.is_null() || flags & !(pad::PKCS1 | pad::PSS) != 0 { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// The DSA flags (r1 `dsasign-*-sign sign-pkcs1=0xc000000d`,
/// `pkcs1=0xc000000d`): flags 0 and no padding structure (a structure is
/// not observed and refused alike); anything else
/// `STATUS_INVALID_PARAMETER`.
fn dsa_flags(flags: u32, padding: GuestPtr<Padding>) -> Result<(), u32> {
    if !padding.is_null() || flags != 0 { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// The flag check of key `k`'s family.
fn sign_flags(k: &Key, flags: u32, padding: GuestPtr<Padding>, verify: bool) -> Result<(), u32> {
    match k.family {
        Family::Rsa | Family::RsaSign => rsa_flags(flags, padding, verify),
        Family::Dsa => dsa_flags(flags, padding),
        _ => ecdsa_flags(flags, padding),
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
    h: HBcryptKey,
    padding: GuestPtr<Padding>,
    input: GuestPtr<u8>,
    cb_input: u32,
    output: GuestPtr<u8>,
    cb_output: u32,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let (input, output) = (ptr::buffer(input, cb_input), ptr::buffer(output, cb_output));
    if result.is_null() {
        return INVALID_PARAMETER;
    }
    if let Some(w) = router::of(h) {
        return router::sign_hash(&w, padding, input, output, result, flags);
    }
    let (key, k) = match asym_key(h, NOT_SUPPORTED) {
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
            let (st, size) = pq::sign(set, output.is_null(), cb_output);
            result.write(size);
            return st;
        }
        // Nor with Composite-ML-DSA (r1 to r3 `composite-mldsa-*
        // sign=0xc000000d`, [`composite::sign`]).
        Family::CompositeMlDsa => {
            let Some(set) = composite::Set::of_flags(k.flags) else { return INVALID_HANDLE };
            let (st, size) = composite::sign(set, output.is_null(), cb_output);
            result.write(size);
            return st;
        }
        Family::Ecdh | Family::Dh | Family::MlKem | Family::CompositeMlKem => return NOT_SUPPORTED,
    }
    sign(key, padding, input, output, result, flags).err().unwrap_or(SUCCESS)
}

/// The length of a signature with key `k` of material `m`.
fn signature_len(k: &Key, m: &[u8]) -> Result<usize, u32> {
    Ok(match k.family {
        Family::Dsa => dsa::signature_len(m),
        _ if k.family.is_rsa() => crsa::modulus_len(m),
        _ => 2 * ecc::order_len(k.curve_id().ok_or(INVALID_HANDLE)?),
    })
}

/// [`BCryptSignHash`] from `*pcbResult` on. The key's material is looked at
/// anew for each thing that needs it, between the uses of the program's memory.
fn sign(
    key: Object<AsymKey>,
    padding: GuestPtr<Padding>,
    input: GuestSlice<u8>,
    output: GuestSlice<u8>,
    result: GuestPtr<u32>,
    flags: u32,
) -> Result<(), u32> {
    let (k, size) = with_material(key, |k, m| signature_len(k, m).map(|size| (*k, size)))??;
    result.write(size as u32);
    sign_flags(&k, flags, padding, false)?;
    if k.stage != Stage::Private {
        return Err(INVALID_PARAMETER);
    }
    if output.is_null() {
        return Ok(());
    }
    if output.len() < size {
        return Err(BUFFER_TOO_SMALL);
    }
    if input.is_null() {
        return Err(INVALID_PARAMETER);
    }
    let len = input.len();
    let mut f = fill;
    let mut rng = Rng::new(&mut f);
    let sig = if k.family.is_rsa() {
        let scheme = rsa_scheme(flags, padding)?;
        with_material(key, |_, m| crsa::sign_check(scheme, m, len))??;
        let msg = copy_in(input)?;
        with_material(key, |_, m| crsa::sign(m, scheme, &msg, &mut rng))??
    } else if k.family == Family::Dsa {
        // r1 `dsasign-dsa1024-lengths`: exactly q's length.
        if !with_material(key, |_, m| dsa::input_ok(m, len))? {
            return Err(INVALID_PARAMETER);
        }
        let msg = copy_in(input)?;
        with_material(key, |_, m| dsa::sign(m, &msg, &mut rng))??
    } else {
        if input.is_empty() {
            return Err(INVALID_PARAMETER);
        }
        let id = k.curve_id().ok_or(INVALID_HANDLE)?;
        let f = ecc::field_len(id);
        let msg = copy_in(input)?;
        with_material(key, |_, m| ecc::sign(id, &m[2 * f..3 * f], &msg, &mut rng))??
    };
    write_all(output.ptr(), &sig[..size]);
    Ok(())
}

/// `NTSTATUS BCryptVerifySignature(BCRYPT_KEY_HANDLE hKey, VOID
/// *pPaddingInfo, PUCHAR pbHash, ULONG cbHash, PUCHAR pbSignature, ULONG
/// cbSignature, ULONG dwFlags)` (r1 `rsasign-verify`, `eccsign-*-verify`,
/// `prec-verify`): the key; the flags and structure; a NULL hash or
/// signature `STATUS_INVALID_PARAMETER`; the hash name; the check
/// (`STATUS_INVALID_SIGNATURE` for a mismatch).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptVerifySignature(
    h: HBcryptKey,
    padding: GuestPtr<Padding>,
    hash: GuestPtr<u8>,
    cb_hash: u32,
    sig: GuestPtr<u8>,
    cb_sig: u32,
    flags: u32,
) -> u32 {
    let (hash, sig) = (ptr::buffer(hash, cb_hash), ptr::buffer(sig, cb_sig));
    if let Some(w) = router::of(h) {
        return router::verify_signature(&w, padding, hash, sig, flags);
    }
    let (key, k) = match asym_key(h, NOT_SUPPORTED) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if k.stage == Stage::Pending {
        return INVALID_HANDLE;
    }
    match k.family {
        Family::Rsa | Family::RsaSign | Family::Ecdsa | Family::Dsa => {}
        Family::MlDsa | Family::CompositeMlDsa => return verify_mldsa(key, &k, padding, hash, sig, flags),
        Family::Ecdh | Family::Dh | Family::MlKem | Family::CompositeMlKem => return NOT_SUPPORTED,
    }
    let rsa = k.family.is_rsa();
    if let Err(e) = sign_flags(&k, flags, padding, true) {
        return e;
    }
    if hash.is_null() || sig.is_null() {
        return INVALID_PARAMETER;
    }
    let scheme = if rsa {
        match rsa_scheme(flags, padding) {
            Ok(s) => Some(s),
            Err(e) => return e,
        }
    } else {
        None
    };
    let (msg, s) = match (copy_in(hash), copy_in(sig)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    let (k, mut m) = match material(key) {
        Ok(v) => v,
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
fn verify_mldsa(
    key: Object<AsymKey>,
    k: &Key,
    padding: GuestPtr<Padding>,
    input: GuestSlice<u8>,
    sig: GuestSlice<u8>,
    flags: u32,
) -> u32 {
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
    if let Err(e) = pq::verify_flags(flags, padding.is_null()) {
        return e;
    }
    if input.is_null() || sig.is_null() {
        return INVALID_PARAMETER;
    }
    let (ctx, alg) = if !padding.is_null() {
        let p = padding.cast::<BCryptPqdsaPaddingInfo>();
        let ctx = ptr::read_pointer::<u8>(field!(p, BCryptPqdsaPaddingInfo.ctx));
        (
            ptr::buffer(ctx, field!(p, BCryptPqdsaPaddingInfo.cb_ctx).read()),
            ptr::read_pointer::<u16>(field!(p, BCryptPqdsaPaddingInfo.prehash_alg_id)),
        )
    } else {
        (ptr::no_buffer(), GuestPtr::null())
    };
    if !ctx.is_empty() && ctx.is_null() {
        return INVALID_PARAMETER;
    }
    let prehash = if !alg.is_null() {
        match ca::hash_name(units(alg)) {
            Ok(x) => Some(x),
            Err(e) => return e,
        }
    } else {
        None
    };
    let (ctx, msg, s) = match (copy_in(ctx), copy_in(input), copy_in(sig)) {
        (Ok(a), Ok(b), Ok(c)) => (a, b, c),
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return e,
    };
    let mode = match pq::verify_mode(flags, &ctx, prehash) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let (_, mut m) = match material(key) {
        Ok(v) => v,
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

/// The ML-KEM or Composite-ML-KEM key `h` names, its words and its KEM, or
/// how the handle fails: NULL or not a key `STATUS_INVALID_HANDLE` (r1
/// `kem-other-keys null-key=0xc0000008`, `decaps-null-key=0xc0000008`);
/// another family's key `STATUS_NOT_SUPPORTED` (`rsa=0xc00000bb`,
/// `mldsa=0xc00000bb`); a pending key `STATUS_INVALID_HANDLE` (not observed,
/// as signing; [`Kem::of`]).
fn kem_key(h: HBcryptKey) -> Result<(Object<AsymKey>, Key, Kem), u32> {
    let (key, k) = asym_key(h, NOT_SUPPORTED)?;
    let kem = Kem::of(&k)?;
    Ok((key, k, kem))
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
    h: HBcryptKey,
    secret: GuestPtr<u8>,
    cb_secret: u32,
    pcb_secret: GuestPtr<u32>,
    ct: GuestPtr<u8>,
    cb_ct: u32,
    pcb_ct: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let (key, _, kem) = match kem_key(h) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let call = kem.encapsulate_args(
        pcb_secret.is_null(),
        pcb_ct.is_null(),
        flags,
        (!secret.is_null()).then_some(cb_secret),
        (!ct.is_null()).then_some(cb_ct),
    );
    match call {
        Ok(pq::KemCall::Query) => {
            pcb_secret.write(pq::SECRET_LEN as u32);
            pcb_ct.write(kem.ciphertext_len() as u32);
            return SUCCESS;
        }
        Ok(pq::KemCall::Run) => {}
        Err(e) => return e,
    }
    let (_, mut m) = match material(key) {
        Ok(v) => v,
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
    // Both touched before either is written.
    ptr::probe_write(GuestSlice::new(secret, k.len()));
    ptr::probe_write(GuestSlice::new(ct, c.len()));
    ptr::write_bytes(secret, &k);
    ptr::write_bytes(ct, &c);
    wipe_vec(&mut k);
    pcb_secret.write(pq::SECRET_LEN as u32);
    pcb_ct.write(c.len() as u32);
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
    h: HBcryptKey,
    ct: GuestPtr<u8>,
    cb_ct: u32,
    secret: GuestPtr<u8>,
    cb_secret: u32,
    pcb_secret: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let (key, k, kem) = match kem_key(h) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let call = kem.decapsulate_args(
        k.stage,
        pcb_secret.is_null(),
        flags,
        (!ct.is_null()).then_some(cb_ct),
        (!secret.is_null()).then_some(cb_secret),
    );
    match call {
        Ok(pq::KemCall::Query) => {
            pcb_secret.write(pq::SECRET_LEN as u32);
            return SUCCESS;
        }
        Ok(pq::KemCall::Run) => {}
        Err(e) => return e,
    }
    let c = match copy_in(ptr::buffer(ct, cb_ct)) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let (_, mut m) = match material(key) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let r = kem.decapsulate(&m, &c);
    wipe_vec(&mut m);
    let mut out = match r {
        Ok(v) => v,
        Err(e) => return e,
    };
    write_all(secret, &out);
    wipe_vec(&mut out);
    pcb_secret.write(pq::SECRET_LEN as u32);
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
pub fn crypt(dir: Dir, key: Object<AsymKey>, a: &Args) -> u32 {
    let k = match key_words(key) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if k.stage == Stage::Pending {
        return INVALID_HANDLE;
    }
    if k.family != Family::Rsa {
        return NOT_SUPPORTED;
    }
    if a.flags & !(pad::NONE | pad::PKCS1 | pad::OAEP) != 0 {
        return INVALID_PARAMETER;
    }
    crypt_rsa(dir, key, a).err().unwrap_or(SUCCESS)
}

/// [`crypt`] from the key's size on. Its material is looked at again after the
/// program's memory was read.
fn crypt_rsa(dir: Dir, key: Object<AsymKey>, a: &Args) -> Result<(), u32> {
    let Args { input, padding, output, result, flags, .. } = *a;
    let (size, private) = with_material(key, |_, m| (crsa::modulus_len(m), crsa::is_private(m)))?;
    // OAEP's label is read first: a NULL label with a length faults before
    // `*pcbResult` is written (r1 `rsaenc-oaep-null-label-len5
    // st=exc:0xc0000005 res=untouched`).
    let oaep = flags & pad::PKCS1 == 0 && flags & pad::OAEP != 0;
    let info = padding.cast::<BCryptOaepPaddingInfo>();
    let label = || {
        let at = ptr::read_pointer::<u8>(field!(info, BCryptOaepPaddingInfo.label));
        ptr::buffer(at, field!(info, BCryptOaepPaddingInfo.cb_label).read())
    };
    if oaep && !info.is_null() {
        ptr::probe_read(label());
    }
    // An encryption answers the ciphertext's length from here on, a
    // decryption 0 until it has a plaintext (r1 `rsaenc-pkcs1 len=118
    // st=0xc000000d res=128`, `rsaenc-oaep-null-alg res=128`,
    // `rsaenc-pkcs1-sizes dec-bad-block-res=0`).
    result.write(if dir == Dir::Encrypt { size as u32 } else { 0 });
    if dir == Dir::Encrypt {
        if output.is_null() {
            return Ok(());
        }
        if output.len() < size {
            return Err(BUFFER_TOO_SMALL);
        }
    }
    let scheme = if flags & pad::PKCS1 != 0 {
        Crypt::Pkcs1
    } else if flags & pad::OAEP != 0 {
        if info.is_null() {
            return Err(INVALID_PARAMETER);
        }
        let alg = ptr::read_pointer::<u16>(field!(info, BCryptOaepPaddingInfo.alg_id));
        let label = label();
        if alg.is_null() {
            return Err(INVALID_PARAMETER);
        }
        let hash = ca::hash_name(units(alg))?;
        Crypt::Oaep(hash, copy_in(label)?.into_boxed_slice())
    } else {
        Crypt::Raw
    };
    if input.is_null() || (dir == Dir::Decrypt && !private) {
        return Err(INVALID_PARAMETER);
    }
    let mut data = copy_in(input)?;
    let mut f = fill;
    let mut rng = Rng::new(&mut f);
    let r = with_material(key, |_, m| match dir {
        Dir::Encrypt => crsa::encrypt(m, &scheme, &data, &mut rng),
        Dir::Decrypt => crsa::decrypt(m, &scheme, &data, &mut rng),
    });
    wipe_vec(&mut data);
    let mut out = r??;
    let short = !output.is_null() && output.len() < out.len();
    if !short && !output.is_null() {
        write_all(output.ptr(), &out);
    }
    wipe_vec(&mut out);
    result.write(out.len() as u32);
    if short { Err(BUFFER_TOO_SMALL) } else { Ok(()) }
}

// ------------------------------------------------------------ properties

/// `BCryptGetProperty` on a kind-5 key (r1 `props-*`, D624 item 4).
pub fn get_property(key: Object<AsymKey>, get: &Get) -> u32 {
    let k = match key_words(key) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = state::check_args(get.flags, get.name.is_null(), get.result.is_null()) {
        return e;
    }
    let prop = match state::find_property(units(get.name)) {
        Ok(p) => p,
        Err(NOT_SUPPORTED) => return ca::unknown_property(&k),
        Err(e) => return e,
    };
    // An ML-DSA or ML-KEM key writes 0 first; a short buffer and a refused
    // name leave it (r1 `props-mldsa44-sizes keylength-3=0xc0000023 cb3=0`,
    // `props-mlkem768-sizes keylength-null=0xc00000bb cb=0`).
    let zero = ca::writes_zero_size(&k);
    if zero {
        get.result.write(0);
    }
    let (k, mut m) = if k.family.is_ffc() || (k.family.is_rsa() && k.stage != Stage::Pending) {
        match material(key) {
            Ok(v) => v,
            Err(e) => return e,
        }
    } else {
        (k, Vec::new())
    };
    let r = ca::key_property(&k, &m, prop, key.provider.wide());
    wipe_vec(&mut m);
    match r {
        Ok(Answered::Fixed(answer)) => fixed(get, &answer, if zero { 0 } else { answer.size() }),
        // DH's parameters (r1 `props-dh DHParameters=len:268:...`), with the
        // size conventions of every other answer.
        Ok(Answered::Bytes(b)) => {
            let out = get.output;
            let status = if out.is_null() || out.len() >= b.len() { SUCCESS } else { BUFFER_TOO_SMALL };
            get.result.write(b.len() as u32);
            if status == SUCCESS && !out.is_null() {
                write_all(out.ptr(), &b);
            }
            status
        }
        Err(e) => e,
    }
}

/// An answer of a fixed size; `short` is the size a buffer too short for it
/// is answered with.
fn fixed(get: &Get, answer: &cng::prop::Answer, short: u32) -> u32 {
    let out = get.output;
    let (status, size) = state::fits(answer, out.is_null(), ptr::cb(out), short);
    get.answer(Some(size), (status == SUCCESS && !out.is_null()).then_some(answer), status)
}

/// `BCryptSetProperty` on a kind-5 key (r1 `gen-unfinalized-RSA`,
/// `gen-curve-on-key-*`, `props-*-set`).
pub fn set_property(key: Object<AsymKey>, set: &Set) -> u32 {
    let k = match key_words(key) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = state::check_args(set.flags, set.name.is_null(), set.input.is_null()) {
        return e;
    }
    let prop = match state::find_property(units(set.name)) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let bytes = || copy_in(set.input);
    let change = match ca::set_property(&k, prop, ptr::cb(set.input), || set.dword(), set.string(), bytes) {
        Ok(c) => c,
        Err(e) => return e,
    };
    if change == SetKey::Nothing {
        return SUCCESS;
    }
    // DH and DSA parameters become the pending key's material.
    let mut block = match &change {
        SetKey::Params(_, m) => match block_of(slice_of(m)) {
            Ok(b) => Some((b, m.len() as u32)),
            Err(e) => return e,
        },
        _ => None,
    };
    let state = match key.lock() {
        Ok(state) => state,
        Err(e) => return e,
    };
    let mut old = None;
    let st = match words_in(key, &state) {
        Ok(now) if now.stage != Stage::Pending => match change {
            SetKey::FinalBits(b) => {
                store_words(&state, &ca::with(now, &change));
                // `BitLength` is the RSA blob's second word: the key's copy
                // holds it when it has 8 bytes.
                let blob = state.block();
                if blob.len() >= 8 {
                    let blob = blob.ptr().cast::<BCryptRsaKeyBlob>();
                    field!(blob, BCryptRsaKeyBlob.bit_length).store(b);
                }
                SUCCESS
            }
            _ => NOT_SUPPORTED,
        },
        Ok(now) => {
            store_words(&state, &ca::with(now, &change));
            if let Some((b, n)) = block.take() {
                old = state.take_block();
                // The key's now: `destroy` takes it back.
                state.set_block(b);
                state.count().store(n);
            }
            SUCCESS
        }
        Err(e) => e,
    };
    drop(state);
    // The material replaced, or the new block not taken, wiped and freed.
    drop((old, block));
    st
}

// ------------------------------------------------------------ secrets

/// The secret `h` names.
fn secret_object(h: HBcryptSecret) -> Option<Object<Secret>> {
    Object::named(h, tag::SECRET)?.downcast()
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
pub extern "system" fn BCryptSecretAgreement(
    private: HBcryptKey,
    public: HBcryptKey,
    out: GuestPtr<HBcryptSecret>,
    flags: u32,
) -> u32 {
    if let Some(w) = router::of(private) {
        return router::secret_agreement(&w, public, out, flags);
    }
    let (private, kp) = match asym_key(private, NOT_SUPPORTED) {
        Ok(k) => k,
        Err(e) => return e,
    };
    // A third-party provider's public key (Task 39, D644 item 6: router
    // probe r2 `mix-agree-ecdh-toy st=0xc000000d`).
    if router::of(public).is_some() {
        return INVALID_PARAMETER;
    }
    let (public, kq) = match asym_key(public, INVALID_HANDLE) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if out.is_null() || flags != 0 {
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
    let ((kp, mut mp), (_, mut mq)) = match (material(private), material(public)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    let r = agree(&kp, &mp, &mq);
    wipe_vec(&mut mp);
    wipe_vec(&mut mq);
    let mut z = match r {
        Ok(z) => z,
        Err(ACCESS_VIOLATION) => {
            fault();
            return ACCESS_VIOLATION;
        }
        Err(e) => return e,
    };
    let Some(secret) = NewObject::<Secret>::zeroed() else {
        wipe_vec(&mut z);
        return NO_MEMORY;
    };
    secret.describe(Header {
        kind: Secret::KIND,
        alg: kp.alg as u32,
        flags: 0,
        used: size_of::<Secret>() as u32,
        provider: private.provider,
        block: None,
        count: z.len() as u32,
        extra: 0,
    });
    secret.value().copy_from(&z);
    wipe_vec(&mut z);
    // The program's handle: BCryptDestroySecret takes it back.
    out.write(secret.publish());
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
pub extern "system" fn BCryptDestroySecret(h: HBcryptSecret) -> u32 {
    if let Some(w) = router::of(h) {
        return router::destroy_secret(&w);
    }
    let Some(secret) = secret_object(h).and_then(Object::retire) else { return INVALID_HANDLE };
    secret.free_block();
    SUCCESS
}

/// `BCryptGetProperty` on a secret (r1 `agree-secret-handle`): only
/// `ProviderHandle` answers; every other name is `STATUS_INVALID_HANDLE`.
pub fn secret_get_property(h: HBcryptSecret, get: &Get) -> u32 {
    let Some(secret) = secret_object(h) else { return INVALID_HANDLE };
    if let Err(e) = state::check_args(get.flags, get.name.is_null(), get.result.is_null()) {
        return e;
    }
    match state::find_property(units(get.name)) {
        Ok(cng::prop::Prop::ProviderHandle) => {}
        _ => return INVALID_HANDLE,
    }
    fixed(get, &cng::prop::Answer::Handle(secret.provider.wide()), 8)
}

/// Every buffer of a `BCryptBufferDesc`, in order (a NULL list is empty; a
/// NULL `pBuffers` with a count faults, r1 `derive-list null-buffers=exc`).
fn read_list(list: GuestPtr<BCryptBufferDesc>) -> Vec<(u32, Param)> {
    let mut v = Vec::new();
    if list.is_null() {
        return v;
    }
    let n = field!(list, BCryptBufferDesc.c_buffers).read();
    let array = ptr::read_pointer::<BCryptBuffer>(field!(list, BCryptBufferDesc.p_buffers));
    if n != 0 && array.is_null() {
        fault();
        return v;
    }
    for i in 0..n as usize {
        let e = array.add(i);
        let ty = field!(e, BCryptBuffer.buffer_type).read();
        let cb = field!(e, BCryptBuffer.cb_buffer).read();
        let at = ptr::read_pointer::<u8>(field!(e, BCryptBuffer.pv_buffer));
        v.push((ty, Param { cb, addr: at.addr() }));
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
    h: HBcryptSecret,
    kdf: GuestPtr<u16>,
    list: GuestPtr<BCryptBufferDesc>,
    output: GuestPtr<u8>,
    cb_output: u32,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let output = ptr::buffer(output, cb_output);
    if let Some(w) = router::of(h) {
        return router::derive_key(&w, kdf, list, output, result, flags);
    }
    let Some(secret) = secret_object(h) else { return INVALID_HANDLE };
    if let Err(e) = csec::args(result.is_null(), flags, kdf.is_null()) {
        return e;
    }
    let which = match csec::kdf_name(units(kdf)) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let params = read_list(list);
    let z_len = secret.count;
    let spent = secret.flags & csec::flag::SPENT != 0;
    let concat_default = match z_len {
        0..=32 => cng::hash::HashAlg::Sha256,
        33..=48 => cng::hash::HashAlg::Sha384,
        _ => cng::hash::HashAlg::Sha512,
    };
    let query = output.is_null() || output.is_empty();
    let mut read = |p: Param, i: usize| param(p).ptr().cast::<u16>().add(i).read();
    let mut int = |p: Param| param(p).ptr().cast::<u32>().read();
    let plan =
        match csec::plan(which, &params, flags, query, cb_output, z_len, concat_default, spent, &mut read, &mut int) {
            Ok(p) => p,
            Err(ACCESS_VIOLATION) => {
                fault();
                return ACCESS_VIOLATION;
            }
            Err(e) => return e,
        };
    if query {
        result.write(plan.out_len);
        return SUCCESS;
    }
    let mut bytes: Vec<(u32, Vec<u8>)> = Vec::new();
    for (t, p) in &params {
        match copy_in(param(*p)) {
            Ok(b) => bytes.push((*t, b)),
            Err(e) => return e,
        }
    }
    let mut z = Vec::new();
    if z.try_reserve_exact(z_len as usize).is_err() {
        return NO_MEMORY;
    }
    z.resize(z_len as usize, 0);
    let state = match secret.lock() {
        Ok(state) => state,
        Err(e) => return e,
    };
    if state.flags().load() != secret.flags {
        // Another thread used the secret up meanwhile: the call starts over,
        // which refuses it.
        drop(state);
        return BCryptDeriveKey(h, kdf, list, output.ptr(), cb_output, result, flags);
    }
    state.value().read_into(&mut z);
    if which == Kdf::Concat {
        // SP 800-56A's Z is destroyed after its use (D624 item 8).
        state.flags().store(state.flags().load() | csec::flag::SPENT);
        state.value().wipe();
    }
    drop(state);
    let mut out = alloc::vec![0u8; plan.out_len as usize];
    let view: Vec<(u32, &[u8])> = bytes.iter().map(|(t, b)| (*t, b.as_slice())).collect();
    csec::run(&plan, &z, &view, &mut out);
    wipe_vec(&mut z);
    for (_, b) in bytes.iter_mut() {
        wipe_vec(b);
    }
    write_all(output.ptr(), &out);
    wipe_vec(&mut out);
    result.write(plan.out_len);
    SUCCESS
}
