//! The shared key dispatch (M9 Task 37, D608 item 4, D613 item 2): the only
//! entry of the exports that take or make a key, `BCryptGenerateSymmetricKey`,
//! `BCryptImportKey`, `BCryptExportKey`, `BCryptDuplicateKey`,
//! `BCryptDestroyKey`, `BCryptEncrypt` and `BCryptDecrypt`, and the key
//! answers of `BCryptGetProperty` and `BCryptSetProperty`.
//!
//! Each export checks what is common to every key kind in Windows' order
//! (`cng::key`), then dispatches on the key's kind word: KDF keys
//! ([`crate::kdf`], Task 36), cipher keys (here, over `cng::cipher`), and
//! asymmetric keys, Task 38's row ([`crate::asym`], D616 item 3, D624). A cipher key is `cng::cipher`'s
//! layout in the caller's buffer or a process-heap block of the
//! algorithm's `ObjectLength`; it is held around reads and
//! writes of the key only, never across the caller's data (D586 item 6,
//! D610 item 7).

use crate::asym;
use crate::handle::{HBcryptAlg, HBcryptKey, Padding};
use crate::kdf;
use crate::object::{Contents, Header, Layout, NewObject, Object, probe_place, room};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::{Get, Set, algorithm, router, units};
use alloc::vec::Vec;
use cng::aead::{self, AuthenticatedCipherModeInfo as Info};
use cng::asym::AsymKey;
use cng::cipher::{self as cc, BlockCipher, Call, Cipher, CipherKey, Dir, Iv, Key, SetCipher};
use cng::hash::{self as ch, Place};
use cng::kdf::KdfKey;
use cng::key::{self as ck, Blob, KeyDataBlobHeader, Kind};
use cng::state::{self, CBC, CFB, State};
use cng::status::*;
use cng::{class, tag};
use guest_common::{field, locked_field};
use nt_types::abi::Plain;

/// A key object, by its kind.
#[derive(Clone, Copy)]
enum AnyKey {
    Kdf(Object<KdfKey>),
    Cipher(Object<CipherKey>),
    Asymmetric(Object<AsymKey>),
}

impl AnyKey {
    /// The key `h` names (D613 item 2, [`Object::named`]): NULL, another
    /// object, a misaligned value or a destroyed key is
    /// `STATUS_INVALID_HANDLE`; an unmapped value, a pseudo-handle's
    /// included, faults.
    fn named(h: HBcryptKey) -> Result<AnyKey, u32> {
        let key = Object::named(h, tag::KEY).ok_or(INVALID_HANDLE)?;
        let kdf = key.downcast().map(AnyKey::Kdf);
        let cipher = || key.downcast().map(AnyKey::Cipher);
        let asymmetric = || key.downcast().map(AnyKey::Asymmetric);
        kdf.or_else(cipher).or_else(asymmetric).ok_or(INVALID_HANDLE)
    }
}

/// The settings of `key`, which is locked as `state`.
fn settings(key: Object<CipherKey>, state: &Contents<CipherKey>) -> Result<Key, u32> {
    let cipher = Cipher::of_alg(key.alg as usize).ok_or(INVALID_HANDLE)?;
    Ok(Key {
        cipher,
        mode: state.mode().load(),
        segment: state.segment().load(),
        effective: state.effective().load(),
        unit: state.unit().load(),
        key_len: key.count,
    })
}

/// A copy of a cipher key's bytes and settings, taken under its lock.
struct Snapshot {
    key: Key,
    bytes: [u8; cc::MAX_KEY],
    iv: [u8; 16],
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        ch::wipe(&mut self.bytes);
        ch::wipe(&mut self.iv);
    }
}

impl Snapshot {
    fn of(key: Object<CipherKey>) -> Result<Snapshot, u32> {
        let state = key.lock()?;
        let mut s = Snapshot { key: settings(key, &state)?, bytes: [0; cc::MAX_KEY], iv: [0; 16] };
        let n = (s.key.key_len as usize).min(cc::MAX_KEY);
        locked_field!(state, CipherKey.key).read_first(&mut s.bytes[..n]);
        s.iv = locked_field!(state, CipherKey.iv).read();
        Ok(s)
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes[..self.key.key_len as usize]
    }
}

/// Where a new key goes: the caller's buffer (touched before anything is
/// allocated, D593 item 5) or a process-heap block of `object_length`. Its
/// room is a cipher key's extent (what destroy wipes, D613 item 3).
fn allocate<T: Layout>(place: Place, buffer: GuestSlice<u8>, object_length: u32) -> Result<NewObject<T>, u32> {
    probe_place(place, room(place, buffer, object_length));
    NewObject::new(place, buffer, object_length, None)
}

/// Build cipher key `k` over `bytes` in `key` and give the program its handle at
/// `out`.
#[allow(clippy::too_many_arguments)]
fn build(
    key: NewObject<CipherKey>,
    alg: usize,
    provider: HBcryptAlg,
    k: &Key,
    bytes: &[u8],
    iv: Option<&[u8; 16]>,
    out: GuestPtr<HBcryptKey>,
) -> u32 {
    let rc4 = if k.cipher == Cipher::Rc4 { cc::rc4_new(bytes) } else { None };
    if k.cipher == Cipher::Rc4 && rc4.is_none() {
        return INTERNAL;
    }
    key.give(out, |key| {
        key.describe(Header {
            kind: Kind::Cipher.word(),
            alg: alg as u32,
            flags: key.allocated(),
            used: k.cipher.used(k.key_len),
            provider,
            count: k.key_len,
            extra: key.room(),
        });
        key.zero_body();
        key.mode().store(k.mode);
        key.segment().store(k.segment);
        key.effective().store(k.effective);
        key.unit().store(k.unit);
        locked_field!(key, CipherKey.key).write_first(bytes);
        if let Some(v) = iv {
            locked_field!(key, CipherKey.iv).write(*v);
        }
        if let Some(r) = rc4 {
            key.init_rc4(r);
        }
    });
    SUCCESS
}

const INTERNAL: u32 = 0xC000_00E5;

/// Make a cipher key of `bytes` (a length the algorithm takes) from
/// algorithm handle `s`, placed already.
fn make_cipher(
    s: &State,
    provider: HBcryptAlg,
    place: Place,
    buffer: GuestSlice<u8>,
    bytes: &[u8],
    opaque: Option<cc::Opaque>,
    out: GuestPtr<HBcryptKey>,
) -> u32 {
    let Some(cipher) = Cipher::of_alg(s.alg) else { return NOT_SUPPORTED };
    let key = match allocate(place, buffer, cipher.object_length()) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut k = Key::new(cipher, s, bytes.len() as u32);
    // An opaque blob's data unit and effective length (D614 item 6).
    if let Some(o) = opaque {
        if cipher == Cipher::Xts {
            k.unit = o.unit;
        }
        if let Some(e) = o.effective {
            k.effective = e;
        }
    }
    let iv = opaque.as_ref().and_then(|o| o.iv.as_ref());
    build(key, s.alg, provider, &k, bytes, iv, out)
}

/// `NTSTATUS BCryptGenerateSymmetricKey(BCRYPT_ALG_HANDLE hAlgorithm,
/// BCRYPT_KEY_HANDLE *phKey, PUCHAR pbKeyObject, ULONG cbKeyObject, PUCHAR
/// pbSecret, ULONG cbSecret, ULONG dwFlags)` (D593 item 2's order, D613
/// items 2, 3 and 5): the handle; a key derivation algorithm makes a KDF key
/// ([`kdf::generate`]); a cipher `phKey`, the buffer, the flags, a non-NULL
/// secret of a length the algorithm takes (a longer one truncated); any
/// other class `STATUS_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptGenerateSymmetricKey(
    alg: HBcryptAlg,
    out: GuestPtr<HBcryptKey>,
    buffer: GuestPtr<u8>,
    cb_buffer: u32,
    secret: GuestPtr<u8>,
    cb_secret: u32,
    flags: u32,
) -> u32 {
    let (buffer, secret) = (ptr::buffer(buffer, cb_buffer), ptr::buffer(secret, cb_secret));
    if let Some(w) = router::of(alg) {
        return router::generate_symmetric_key(&w, out, buffer, secret, flags);
    }
    let (s, provider) = match algorithm(alg) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match s.class() {
        class::KEY_DERIVATION => return kdf::generate(&s, provider, out, buffer, secret, flags),
        class::CIPHER => {}
        _ => return NOT_SUPPORTED,
    }
    let Some(cipher) = Cipher::of_alg(s.alg) else { return NOT_SUPPORTED };
    if out.is_null() {
        return INVALID_PARAMETER;
    }
    let place = match ch::place(buffer.ptr().addr(), cb_buffer, cipher.object_length(), ch::KEY_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if flags != 0 || secret.is_null() {
        return INVALID_PARAMETER;
    }
    let n = match cipher.generate_len(cb_secret) {
        Ok(n) => n,
        Err(e) => return e,
    };
    let mut bytes = [0u8; cc::MAX_KEY];
    let secret = ptr::buffer(secret.ptr(), n);
    ptr::probe_read(secret);
    secret.read_into(&mut bytes[..n as usize]);
    let st = make_cipher(&s, provider, place, buffer, &bytes[..n as usize], None, out);
    ch::wipe(&mut bytes);
    st
}

/// `NTSTATUS BCryptDestroyKey(BCRYPT_KEY_HANDLE hKey)` (D581 item 5, D610
/// item 7, D613 item 3): the handle ends first, then the key's secrets and the
/// key are wiped, and a provider object is freed ([`Object::destroy`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDestroyKey(h: HBcryptKey) -> u32 {
    if let Some(w) = router::of(h) {
        return router::destroy_key(&w);
    }
    let destroyed = AnyKey::named(h).and_then(|key| match key {
        AnyKey::Kdf(key) => key.destroy(),
        AnyKey::Asymmetric(key) => key.destroy(),
        AnyKey::Cipher(key) => key.destroy(),
    });
    destroyed.err().unwrap_or(SUCCESS)
}

/// `NTSTATUS BCryptDuplicateKey(BCRYPT_KEY_HANDLE hKey, BCRYPT_KEY_HANDLE
/// *phNewKey, PUCHAR pbKeyObject, ULONG cbKeyObject, ULONG dwFlags)` (D610
/// item 6, D613 items 2 and 11): the key, `phNewKey`, the buffer, the
/// flags; the copy keeps every setting, the IV and RC4's position.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDuplicateKey(
    h: HBcryptKey,
    out: GuestPtr<HBcryptKey>,
    buffer: GuestPtr<u8>,
    cb_buffer: u32,
    flags: u32,
) -> u32 {
    let buffer = ptr::buffer(buffer, cb_buffer);
    if let Some(w) = router::of(h) {
        return router::duplicate_key(&w, out, buffer, flags);
    }
    let key = match AnyKey::named(h) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = ck::duplicate_out(out.is_null()) {
        return e;
    }
    let copied = match key {
        // r1 `kdfkey-sp800-108-key dup=0x0 dup-keylen=256`: the HKDF state, the
        // PRK and the secret too.
        AnyKey::Kdf(key) => copy_key(key, kdf::object_length(key), buffer, flags, out, |_| ()),
        AnyKey::Cipher(key) => match Cipher::of_alg(key.alg as usize) {
            Some(cipher) => {
                copy_key(key, cipher.object_length(), buffer, flags, out, |copy| copy.extra().store(copy.room()))
            }
            None => Err(INVALID_HANDLE),
        },
        // r1 `keyops-* duplicate=0xc00000bb` for every asymmetric family.
        AnyKey::Asymmetric(_) => Err(NOT_SUPPORTED),
    };
    copied.err().unwrap_or(SUCCESS)
}

/// Give the program a copy of `key` at `out`, an object of `object_length` bytes
/// in `buffer` or the heap, once `finish` has set what is the copy's own.
fn copy_key<T: Layout>(
    key: Object<T>,
    object_length: u32,
    buffer: GuestSlice<u8>,
    flags: u32,
    out: GuestPtr<HBcryptKey>,
    finish: impl FnOnce(&NewObject<T>),
) -> Result<(), u32> {
    let place = ch::place(buffer.ptr().addr(), ptr::cb(buffer), object_length, ch::KEY_SLACK)?;
    ck::duplicate_flags(flags)?;
    let room = room(place, buffer, object_length);
    probe_place(place, room);
    let copied = key.copied()?;
    let copy = NewObject::<T>::new(place, buffer, object_length, copied.block_for(room)?)?;
    ptr::keeping(copied, |copied| {
        copy.give(out, |copy| {
            copy.describe_copy(copied);
            finish(copy);
        });
    });
    Ok(())
}

/// The AES key that wraps or unwraps, `hExportKey`/`hImportKey` (D613
/// item 10): NULL, anything but a cipher key, or a cipher key
/// [`cc::kek_check`] refuses.
fn kek(h: HBcryptKey) -> Result<(Snapshot, u32), u32> {
    // A third-party provider's key: 26100 asks its BlockLength, then
    // refuses it (Task 39, D645 item 5: router probe r3 `mix-aes-export-toy`).
    if let Some(w) = router::of(h) {
        router::ask_block_length(&w);
        return Err(INVALID_HANDLE);
    }
    let AnyKey::Cipher(key) = AnyKey::named(h)? else { return Err(INVALID_HANDLE) };
    let s = Snapshot::of(key)?;
    let segment = cc::kek_check(&s.key)?;
    Ok((s, segment))
}

/// `NTSTATUS BCryptExportKey(BCRYPT_KEY_HANDLE hKey, BCRYPT_KEY_HANDLE
/// hExportKey, LPCWSTR pszBlobType, PUCHAR pbOutput, ULONG cbOutput, ULONG
/// *pcbResult, ULONG dwFlags)` (D610 item 5, D613 items 2 and 8 to 10):
/// `pcbResult`, the key, `*pcbResult` = 0, the flags, the blob type, the
/// blob's size (a size query with a NULL output; a short buffer
/// `STATUS_BUFFER_TOO_SMALL` with the size, nothing written), the blob.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptExportKey(
    h: HBcryptKey,
    export_key: HBcryptKey,
    blob_type: GuestPtr<u16>,
    output: GuestPtr<u8>,
    cb_output: u32,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let output = ptr::buffer(output, cb_output);
    if let Err(e) = ck::export_result(result.is_null()) {
        return e;
    }
    if let Some(w) = router::of(h) {
        return router::export_key(&w, export_key, blob_type, output, result, flags);
    }
    let key = match AnyKey::named(h) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let AnyKey::Asymmetric(key) = key {
        // `*pcbResult` stays untouched until the size is known (r1
        // `rsablob-export-args flags1-res=untouched`).
        return asym::export(key, export_key, blob_type, output, result, flags);
    }
    result.write(0);
    if let Err(e) = ck::export_args(flags, blob_type.is_null()) {
        return e;
    }
    let blob = match ck::blob(units(blob_type)) {
        Ok(b) => b,
        Err(e) => return e,
    };
    match key {
        AnyKey::Kdf(key) => export_kdf(key, blob, output, result),
        AnyKey::Cipher(key) => export_cipher(key, export_key, blob, output, result),
        AnyKey::Asymmetric(_) => INVALID_HANDLE,
    }
}

fn export_kdf(key: Object<KdfKey>, blob: Blob, output: GuestSlice<u8>, result: GuestPtr<u32>) -> u32 {
    if blob != Blob::KeyData {
        return NOT_SUPPORTED;
    }
    let n = key.count;
    let size = ck::KEY_DATA_HEADER + n;
    match ck::export_fits(output.is_null(), ptr::cb(output), size) {
        Ok(true) => {}
        Ok(false) => {
            result.write(size);
            return SUCCESS;
        }
        Err(e) => {
            result.write(size);
            return e;
        }
    }
    ptr::probe_write(ptr::buffer(output.ptr(), size));
    // Copied under the key's lock, and to the program's memory after it.
    let secret = match key.look(|_| ()) {
        Ok((s, ())) => s,
        Err(e) => return e,
    };
    // The secret first: a fault at the header would leave it.
    ptr::write_secret(key_data(output.ptr()), secret);
    ptr::write_bytes(output.ptr(), &ck::key_data_header(n));
    result.write(size);
    SUCCESS
}

fn export_cipher(
    key: Object<CipherKey>,
    export_key: HBcryptKey,
    blob: Blob,
    output: GuestSlice<u8>,
    result: GuestPtr<u32>,
) -> u32 {
    let s = match Snapshot::of(key) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let n = s.key.key_len;
    let mut wrapper = None;
    let size = match blob {
        Blob::KeyData => ck::KEY_DATA_HEADER + n,
        Blob::Opaque => match cc::opaque_size(s.key.cipher, n) {
            Some(size) => size,
            None => return INTERNAL,
        },
        Blob::AesWrap => {
            let w = match kek(export_key) {
                Ok(w) => w,
                Err(e) => return e,
            };
            if !n.is_multiple_of(8) {
                return INVALID_HANDLE;
            }
            wrapper = Some(w);
            n + 8
        }
    };
    match ck::export_fits(output.is_null(), ptr::cb(output), size) {
        Ok(true) => {}
        Ok(false) => {
            result.write(size);
            return SUCCESS;
        }
        Err(e) => {
            result.write(size);
            return e;
        }
    }
    let mut buf = [0u8; 576];
    let out = &mut buf[..size as usize];
    match blob {
        Blob::KeyData => {
            let (header, key) = out.split_at_mut(KeyDataBlobHeader::SIZE);
            header.copy_from_slice(&ck::key_data_header(n));
            key.copy_from_slice(s.bytes());
        }
        Blob::Opaque => cc::opaque_write(&s.key, s.bytes(), &s.iv, out),
        Blob::AesWrap => {
            let Some((w, segment)) = wrapper.as_ref() else { return INTERNAL };
            if let Err(e) = cc::wrap(w.bytes(), *segment, s.bytes(), out) {
                ch::wipe(&mut buf);
                return e;
            }
        }
    }
    ptr::probe_write(ptr::buffer(output.ptr(), size));
    ptr::write_bytes(output.ptr(), out);
    ch::wipe(&mut buf);
    result.write(size);
    SUCCESS
}

/// `NTSTATUS BCryptImportKey(BCRYPT_ALG_HANDLE hAlgorithm, BCRYPT_KEY_HANDLE
/// hImportKey, LPCWSTR pszBlobType, BCRYPT_KEY_HANDLE *phKey, PUCHAR
/// pbKeyObject, ULONG cbKeyObject, PUCHAR pbInput, ULONG cbInput, ULONG
/// dwFlags)` (D610 item 5, D613 items 2 and 8 to 10): the handle, `phKey`,
/// the blob type, the class (a cipher or a key derivation algorithm; any
/// other `STATUS_NOT_SUPPORTED`), the buffer, the flags and input, the blob.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptImportKey(
    alg: HBcryptAlg,
    import_key: HBcryptKey,
    blob_type: GuestPtr<u16>,
    out: GuestPtr<HBcryptKey>,
    buffer: GuestPtr<u8>,
    cb_buffer: u32,
    input: GuestPtr<u8>,
    cb_input: u32,
    flags: u32,
) -> u32 {
    let (buffer, input) = (ptr::buffer(buffer, cb_buffer), ptr::buffer(input, cb_input));
    if let Some(w) = router::of(alg) {
        return router::import_key(&w, import_key, blob_type, out, buffer, input, flags);
    }
    let (s, provider) = match algorithm(alg) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if let Err(e) = ck::import_out(out.is_null(), blob_type.is_null()) {
        return e;
    }
    let blob = match ck::blob(units(blob_type)) {
        Ok(b) => b,
        Err(e) => return e,
    };
    if s.class() == class::KEY_DERIVATION {
        return import_kdf(&s, provider, blob, out, buffer, input, flags);
    }
    let Some(cipher) = (s.class() == class::CIPHER).then(|| Cipher::of_alg(s.alg)).flatten() else {
        return NOT_SUPPORTED;
    };
    let place = match ch::place(buffer.ptr().addr(), cb_buffer, cipher.object_length(), ch::KEY_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if let Err(e) = ck::import_args(flags, input.is_null()) {
        return e;
    }
    let mut bytes = [0u8; cc::MAX_KEY];
    let (n, opaque) = match read_blob(cipher, blob, import_key, input, &mut bytes) {
        Ok(v) => v,
        Err(e) => {
            ch::wipe(&mut bytes);
            return e;
        }
    };
    let st = make_cipher(&s, provider, place, buffer, &bytes[..n], opaque, out);
    ch::wipe(&mut bytes);
    st
}

/// The key bytes of a blob for `cipher` (into `bytes`), their length, and
/// an opaque blob's settings.
fn read_blob(
    cipher: Cipher,
    blob: Blob,
    import_key: HBcryptKey,
    input: GuestSlice<u8>,
    bytes: &mut [u8; cc::MAX_KEY],
) -> Result<(usize, Option<cc::Opaque>), u32> {
    let cb_input = ptr::cb(input);
    match blob {
        Blob::KeyData => {
            if cb_input < ck::KEY_DATA_HEADER {
                return Err(BUFFER_TOO_SMALL);
            }
            let mut hdr = [0u8; KeyDataBlobHeader::SIZE];
            ptr::read_bytes_into(input.ptr(), &mut hdr);
            let declared = ck::key_data_len(&hdr, cb_input)?;
            let n = cipher.import_len(declared)? as usize;
            ptr::read_bytes_into(key_data(input.ptr()), &mut bytes[..n]);
            Ok((n, None))
        }
        Blob::Opaque => {
            let mut b = [0u8; 576];
            if input.len() > b.len() {
                return Err(INVALID_PARAMETER);
            }
            let given = &mut b[..input.len()];
            input.read_into(given);
            let at = cc::opaque_key_at(cipher);
            let r = cc::opaque_parse(cipher, given).map(|o| {
                let n = o.key_len as usize;
                bytes[..n].copy_from_slice(&given[at..at + n]);
                (n, Some(o))
            });
            ch::wipe(&mut b);
            r
        }
        Blob::AesWrap => {
            let (w, segment) = kek(import_key)?;
            let mut b = [0u8; 80];
            let mut k = [0u8; 80];
            if input.len() > b.len() {
                return Err(INVALID_PARAMETER);
            }
            let given = &mut b[..input.len()];
            input.read_into(given);
            let r = cc::unwrap(w.bytes(), segment, given, &mut k).and_then(|len| {
                let n = cipher.import_len(len as u32)? as usize;
                bytes[..n].copy_from_slice(&k[..n]);
                Ok((n, None))
            });
            ch::wipe(&mut k);
            r
        }
    }
}

/// `BCryptImportKey` into a key derivation algorithm (D613 item 8): a
/// `BCRYPT_KEY_DATA_BLOB` makes a KDF key of its bytes, refused by HKDF
/// with `STATUS_INVALID_PARAMETER`; the other blobs `STATUS_NOT_SUPPORTED`.
fn import_kdf(
    s: &State,
    provider: HBcryptAlg,
    blob: Blob,
    out: GuestPtr<HBcryptKey>,
    buffer: GuestSlice<u8>,
    input: GuestSlice<u8>,
    flags: u32,
) -> u32 {
    let cb_input = ptr::cb(input);
    if blob != Blob::KeyData {
        return NOT_SUPPORTED;
    }
    if let Err(e) = ch::place(buffer.ptr().addr(), ptr::cb(buffer), ch::object_length(s), ch::KEY_SLACK) {
        return e;
    }
    if let Err(e) = ck::import_args(flags, input.is_null()) {
        return e;
    }
    if cb_input < ck::KEY_DATA_HEADER {
        return BUFFER_TOO_SMALL;
    }
    let mut hdr = [0u8; KeyDataBlobHeader::SIZE];
    ptr::read_bytes_into(input.ptr(), &mut hdr);
    let n = match ck::key_data_len(&hdr, cb_input) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if cng::kdf::Kdf::of_alg(s.alg) == Some(cng::kdf::Kdf::Hkdf) {
        return INVALID_PARAMETER;
    }
    kdf::generate(s, provider, out, buffer, ptr::buffer(key_data(input.ptr()), n), 0)
}

/// `BCryptEncrypt` and `BCryptDecrypt` (D611, D613 items 2 and 7).
fn crypt(dir: Dir, h: HBcryptKey, a: &Args) -> u32 {
    if let Some(w) = router::of(h) {
        return router::crypt(&w, dir, a);
    }
    let Args { input, padding, iv, output, result, flags } = *a;
    if let Err(e) = ck::crypt_result(result.is_null()) {
        return e;
    }
    let key = match AnyKey::named(h) {
        Ok(AnyKey::Cipher(key)) => key,
        Ok(AnyKey::Kdf(_)) => return NOT_SUPPORTED,
        Ok(AnyKey::Asymmetric(key)) => return asym::crypt(dir, key, a),
        Err(e) => return e,
    };
    let k = match key.lock().and_then(|state| settings(key, &state)) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if k.authenticated() {
        return crypt_auth(dir, h, key, &k, a);
    }
    let call = Call {
        dir,
        cb_input: ptr::cb(input),
        input_null: input.is_null(),
        output_null: output.is_null(),
        cb_output: ptr::cb(output),
        iv_null: iv.is_null(),
        cb_iv: ptr::cb(iv),
        padding_info_null: padding.is_null(),
        flags,
    };
    let run = match cc::plan(&k, &call) {
        Ok(r) => r,
        Err(f) => {
            if let Some(n) = f.result {
                result.write(n);
            }
            return f.status;
        }
    };
    result.write(run.size);
    if run.query {
        return SUCCESS;
    }
    let (n, out) = (input.len(), output.ptr());
    ptr::probe_read(input);
    ptr::probe_write(ptr::buffer(out, if run.unpad { ptr::cb(input) - k.block() } else { run.size }));
    if k.cipher == Cipher::Rc4 {
        return rc4(key, input, out);
    }
    let mut snap = match Snapshot::of(key) {
        // The program changed a setting meanwhile: the call starts over with it.
        Ok(s) if s.key != k => return crypt(dir, h, a),
        Ok(s) => s,
        Err(e) => return e,
    };
    if k.cipher == Cipher::Xts {
        let seq = iv.ptr().cast::<u64>().read();
        ptr::move_bytes(out, input);
        ptr::in_place(GuestSlice::new(out, n), |data| cc::xts(snap.bytes(), k.unit, seq, dir, data));
        return SUCCESS;
    }
    let b = k.block() as usize;
    if run.iv == Iv::Given {
        ptr::read_bytes_into(iv.ptr(), &mut snap.iv[..b]);
    }
    let Some(engine) = BlockCipher::new(&snap.key, snap.bytes()) else { return INTERNAL };
    let segment = if k.mode == CFB { k.segment } else { k.block() };
    let mut status = SUCCESS;
    let mut chain = snap.iv;
    if run.unpad {
        let m = n - b;
        let mut last = [0u8; 16];
        ptr::read_bytes_into(input.ptr().add(m), &mut last[..b]);
        ptr::move_bytes(out, GuestSlice::new(input.ptr(), m));
        ptr::in_place(GuestSlice::new(out, m), |data| engine.run(k.mode, segment, dir, &mut chain, data));
        engine.run(k.mode, segment, dir, &mut chain, &mut last[..b]);
        let (res, copy, st) = cc::unpad(&last[..b], ptr::cb(input));
        if m + copy > output.len() {
            status = BUFFER_TOO_SMALL;
        } else {
            ptr::write_bytes(out.add(m), &last[..copy]);
            status = st;
        }
        ch::wipe(&mut last);
        result.write(res);
    } else {
        ptr::move_bytes(out, input);
        if run.pad {
            let pad = run.size as usize - n;
            GuestSlice::new(out.add(n), pad).fill(pad as u8);
        }
        ptr::in_place(ptr::buffer(out, run.size), |data| engine.run(k.mode, segment, dir, &mut chain, data));
    }
    if matches!(k.mode, CBC | CFB) {
        if run.iv == Iv::Given {
            ptr::write_bytes(iv.ptr(), &chain[..b]);
        }
        // A key destroyed meanwhile has done its work.
        if let Ok(state) = key.lock() {
            locked_field!(state, CipherKey.iv).write_first(&chain[..b]);
        }
    }
    ch::wipe(&mut chain);
    status
}

/// The arguments of `BCryptEncrypt` and `BCryptDecrypt` after the key.
#[derive(Clone, Copy)]
pub struct Args {
    pub input: GuestSlice<u8>,
    pub padding: GuestPtr<Padding>,
    pub iv: GuestSlice<u8>,
    pub output: GuestSlice<u8>,
    pub result: GuestPtr<u32>,
    pub flags: u32,
}

/// The program's `BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO`, reached field by
/// field (its padding is never read or written).
type InfoPtr = GuestPtr<Info>;

/// The key bytes of the `BCRYPT_KEY_DATA_BLOB` at `blob`: after its
/// [`KeyDataBlobHeader`].
fn key_data(blob: GuestPtr<u8>) -> GuestPtr<u8> {
    blob.add(KeyDataBlobHeader::SIZE)
}

/// `BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO` at `p` (read through guest
/// memory: an unmapped one faults, r1 `hazard-unmapped padinfo=`).
fn read_info(p: InfoPtr) -> aead::Info {
    aead::Info {
        cb_size: field!(p, Info.cb_size).read(),
        version: field!(p, Info.info_version).read(),
        nonce_null: field!(p, Info.nonce).read() == 0,
        cb_nonce: field!(p, Info.cb_nonce).read(),
        cb_tag: field!(p, Info.cb_tag).read(),
        mac_null: field!(p, Info.mac_context).read() == 0,
        cb_mac: field!(p, Info.cb_mac_context).read(),
        cb_aad: field!(p, Info.cb_aad).read(),
        cb_data: field!(p, Info.cb_data).read(),
        flags: field!(p, Info.flags).read(),
    }
}

/// A copy of `bytes` (empty for no bytes or a NULL address), or
/// `STATUS_NO_MEMORY`.
fn guest_bytes(bytes: GuestSlice<u8>) -> Result<Vec<u8>, u32> {
    if bytes.is_empty() || bytes.is_null() { Ok(Vec::new()) } else { ptr::copy_in(bytes) }
}

/// Copies of the call's nonce and AAD (D688 rule 7: small, and read before
/// the data is changed in place), or `STATUS_NO_MEMORY`. Taken where the
/// crate read them before, after the data was moved.
fn nonce_aad(info: InfoPtr, cb_nonce: u32) -> Result<(Vec<u8>, Vec<u8>), u32> {
    let nonce = guest_bytes(ptr::buffer(ptr::read_pointer(field!(info, Info.nonce)), cb_nonce))?;
    let (nonce, aad) = ptr::keeping(nonce, |_| {
        let aad = ptr::read_pointer(field!(info, Info.auth_data));
        guest_bytes(ptr::buffer(aad, field!(info, Info.cb_auth_data).read()))
    });
    Ok((nonce, aad?))
}

/// `BCryptEncrypt`/`BCryptDecrypt` in GCM, CCM and ChaCha20-Poly1305 (D614
/// items 2 to 5): [`aead::plan`]'s rules; GCM's chain state in the caller's
/// structure, MAC context and `pbIV` (r2 `chain2-*`); a tag mismatch is
/// `STATUS_AUTH_TAG_MISMATCH` with no plaintext handed back (GCM and CCM
/// clear the output, ChaCha20-Poly1305 leaves it untouched).
fn crypt_auth(dir: Dir, h: HBcryptKey, key: Object<CipherKey>, k: &Key, a: &Args) -> u32 {
    let mode = match (k.cipher, k.mode) {
        (Cipher::ChaCha, _) => aead::Mode::ChaCha,
        (_, state::GCM) => aead::Mode::Gcm,
        _ => aead::Mode::Ccm,
    };
    let info = (!a.padding.is_null()).then(|| read_info(a.padding.cast()));
    let call = aead::Call {
        dir,
        cb_input: ptr::cb(a.input),
        input_null: a.input.is_null(),
        output_null: a.output.is_null(),
        cb_output: ptr::cb(a.output),
        iv_null: a.iv.is_null(),
        cb_iv: ptr::cb(a.iv),
        flags: a.flags,
    };
    let run = match aead::plan(mode, &call, info.as_ref()) {
        Ok(r) => r,
        Err(fl) => {
            if let Some(n) = fl.result {
                a.result.write(n);
            }
            return fl.status;
        }
    };
    if run.query {
        a.result.write(run.size);
        return SUCCESS;
    }
    // From here `*pcbResult` is written when the call returns, so a fault
    // on the way leaves it untouched (r1 `chain-gcm-dec-good
    // c1-st=exc:0xc0000005:untouched`).
    let Some(st) = auth_run(dir, key, k, a, mode, &run, info) else {
        // As in `crypt`.
        return crypt(dir, h, a);
    };
    a.result.write(run.size);
    st
}

/// The run that was planned with the settings `k`; `None`, and nothing is
/// written, if the key has others by the time its bytes are taken.
fn auth_run(
    dir: Dir,
    key: Object<CipherKey>,
    k: &Key,
    a: &Args,
    mode: aead::Mode,
    run: &aead::Run,
    info: Option<aead::Info>,
) -> Option<u32> {
    let Some(i) = info else { return Some(INTERNAL) };
    let info: InfoPtr = a.padding.cast();
    // The output, which is as long as the input.
    let out = GuestSlice::new(a.output.ptr(), a.input.len());
    ptr::probe_read(a.input);
    ptr::probe_write(out);
    let tag_out = ptr::buffer(ptr::read_pointer(field!(info, Info.tag)), i.cb_tag);
    let t = tag_out.len();
    let mut want = [0u8; 16];
    let expect = if dir == Dir::Decrypt && !run.chained {
        ptr::probe_read(tag_out);
        tag_out.read_into(&mut want[..t]);
        Some(&want[..t])
    } else {
        None
    };
    if dir == Dir::Encrypt && !run.chained {
        // A NULL or unmapped pbTag faults before anything is written (r1
        // `auth-gcm-tag null-tag-16=exc:0xc0000005`).
        ptr::probe_write(tag_out);
    }
    let snap = match Snapshot::of(key) {
        Ok(s) if s.key != *k => return None,
        Ok(s) => s,
        Err(e) => return Some(e),
    };
    Some(auth_data(dir, &snap, a, mode, run, &i, out, tag_out, expect))
}

/// [`auth_run`]'s work with the key's bytes: the data, the tag and the chain's
/// state.
#[allow(clippy::too_many_arguments)]
fn auth_data(
    dir: Dir,
    snap: &Snapshot,
    a: &Args,
    mode: aead::Mode,
    run: &aead::Run,
    i: &aead::Info,
    out: GuestSlice<u8>,
    tag_out: GuestSlice<u8>,
    expect: Option<&[u8]>,
) -> u32 {
    let info: InfoPtr = a.padding.cast();
    if mode == aead::Mode::ChaCha {
        return chacha(dir, a.input, out, snap.bytes(), info, i.cb_nonce, expect);
    }
    if !a.input.is_empty() {
        ptr::move_bytes(out.ptr(), a.input);
    }
    let copied = match nonce_aad(info, i.cb_nonce) {
        Ok(v) => v,
        Err(e) => return e,
    };
    ptr::keeping(copied, |(nonce, aad)| block_data(dir, snap, a, mode, run, i, out, tag_out, expect, nonce, aad)).1
}

/// [`auth_data`] in GCM and CCM, once the data is in the output.
#[allow(clippy::too_many_arguments)]
fn block_data(
    dir: Dir,
    snap: &Snapshot,
    a: &Args,
    mode: aead::Mode,
    run: &aead::Run,
    i: &aead::Info,
    out: GuestSlice<u8>,
    tag_out: GuestSlice<u8>,
    expect: Option<&[u8]>,
    nonce: &[u8],
    aad: &[u8],
) -> u32 {
    let info: InfoPtr = a.padding.cast();
    let t = tag_out.len();
    if mode == aead::Mode::Ccm {
        let r = ptr::in_place(out, |data| aead::ccm(snap.bytes(), nonce, aad, t, dir, data, expect));
        return match r {
            Ok(tag) => {
                if dir == Dir::Encrypt {
                    tag_out.copy_from(&tag[..t]);
                }
                SUCCESS
            }
            Err(e) => e,
        };
    }
    let mac = ptr::read_pointer::<[u8; 16]>(field!(info, Info.mac_context));
    let mut st = aead::GcmState { y: [0; 16], cb_data: i.cb_data, cb_aad: i.cb_aad };
    if run.cont {
        st.y = aead::mac_context(&mac.read());
    }
    let r = ptr::in_place(out, |data| aead::gcm(snap.bytes(), nonce, aad, run, dir, &mut st, data, expect));
    let tag = match r {
        Ok(tag) => tag,
        Err(e) => return e,
    };
    // The counter's bytes in pbIV: cbIV's, at most 16; a decryption writes
    // 12 at least (it does not check pbIV, r1 `chain-gcm-dec-good`).
    let ivn = if dir == Dir::Decrypt && a.iv.len() < 12 { 12 } else { a.iv.len().min(16) };
    let iv = GuestSlice::new(a.iv.ptr(), ivn);
    if run.chained {
        // The running value, the next counter block, then the lengths and
        // the flag go back to the caller (r2 `chain2-gcm-16-16-32`).
        mac.write(aead::mac_context(&st.y));
        let counter = aead::gcm_counter(snap.bytes(), nonce, st.cb_data);
        ptr::probe_write(iv);
        iv.copy_from(&counter[..ivn]);
        field!(info, Info.cb_aad).write(st.cb_aad);
        field!(info, Info.cb_data).write(st.cb_data);
        field!(info, Info.flags).write(i.flags | aead::IN_PROGRESS);
        return SUCCESS;
    }
    if dir == Dir::Encrypt {
        tag_out.copy_from(&tag[..t]);
    }
    if run.cont {
        // The chain's last call clears its state (r2 `c3-st=0x0:32:aad=0:data=0:flags=0x0:mac=0...`).
        mac.write([0; 16]);
        ptr::probe_write(iv);
        iv.fill(0);
        field!(info, Info.cb_aad).write(0);
        field!(info, Info.cb_data).write(0);
        field!(info, Info.flags).write(i.flags & !aead::IN_PROGRESS);
    }
    SUCCESS
}

/// ChaCha20-Poly1305 through the crate: encryption in the output; a
/// decryption into a process-heap copy, so a tag mismatch leaves the output
/// untouched (r1 `auth-chacha-dec-tag-bit wrote=0`).
fn chacha(
    dir: Dir,
    input: GuestSlice<u8>,
    out: GuestSlice<u8>,
    key: &[u8],
    info: InfoPtr,
    cb_nonce: u32,
    expect: Option<&[u8]>,
) -> u32 {
    if dir == Dir::Encrypt {
        let tag_out = ptr::read_pointer::<[u8; 16]>(field!(info, Info.tag));
        if !input.is_empty() {
            ptr::move_bytes(out.ptr(), input);
        }
        let copied = match nonce_aad(info, cb_nonce) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let (_, sealed) = ptr::keeping(copied, |(nonce, aad)| {
            ptr::in_place(out, |data| aead::chacha(key, nonce, aad, dir, data, None))
        });
        return match sealed {
            Ok(tag) => {
                tag_out.write(tag);
                SUCCESS
            }
            Err(e) => e,
        };
    }
    // The input was touched already; the copy is bcrypt.dll's own, wiped
    // when it is freed (D623).
    let data = match ptr::copy_in(input) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let (mut data, copied) = ptr::keeping(data, |_| nonce_aad(info, cb_nonce));
    match copied.and_then(|(nonce, aad)| aead::chacha(key, &nonce, &aad, dir, &mut data, expect)) {
        Ok(_) => {
            ptr::write_secret(out.ptr(), data);
            SUCCESS
        }
        Err(e) => e,
    }
}

/// RC4: the input moved into the output, then the keystream applied in
/// chunks, each taken from the key's state under its lock (D610 item 7, D611
/// item 7).
fn rc4(key: Object<CipherKey>, input: GuestSlice<u8>, out: GuestPtr<u8>) -> u32 {
    ptr::move_bytes(out, input);
    let mut ks = [0u8; 1024];
    let mut chunk = [0u8; 1024];
    let mut status = SUCCESS;
    for out in GuestSlice::new(out, input.len()).chunks(ks.len()) {
        let (ks, chunk) = (&mut ks[..out.len()], &mut chunk[..out.len()]);
        match key.lock() {
            Ok(state) => state.rc4_mut(|r| cc::rc4_keystream(r, ks)),
            Err(e) => {
                status = e;
                break;
            }
        }
        // The chunk is read, XORed with the keystream and written back.
        out.read_into(chunk);
        chunk.iter_mut().zip(&*ks).for_each(|(o, k)| *o ^= k);
        out.copy_from(chunk);
    }
    ch::wipe(&mut ks);
    ch::wipe(&mut chunk);
    status
}

/// `NTSTATUS BCryptEncrypt(BCRYPT_KEY_HANDLE hKey, PUCHAR pbInput, ULONG
/// cbInput, VOID *pPaddingInfo, PUCHAR pbIV, ULONG cbIV, PUCHAR pbOutput,
/// ULONG cbOutput, ULONG *pcbResult, ULONG dwFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEncrypt(
    h: HBcryptKey,
    input: GuestPtr<u8>,
    cb_input: u32,
    padding: GuestPtr<Padding>,
    iv: GuestPtr<u8>,
    cb_iv: u32,
    output: GuestPtr<u8>,
    cb_output: u32,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let input = ptr::buffer(input, cb_input);
    let iv = ptr::buffer(iv, cb_iv);
    let output = ptr::buffer(output, cb_output);
    crypt(Dir::Encrypt, h, &Args { input, padding, iv, output, result, flags })
}

/// `NTSTATUS BCryptDecrypt(...)`, the same arguments.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDecrypt(
    h: HBcryptKey,
    input: GuestPtr<u8>,
    cb_input: u32,
    padding: GuestPtr<Padding>,
    iv: GuestPtr<u8>,
    cb_iv: u32,
    output: GuestPtr<u8>,
    cb_output: u32,
    result: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let input = ptr::buffer(input, cb_input);
    let iv = ptr::buffer(iv, cb_iv);
    let output = ptr::buffer(output, cb_output);
    crypt(Dir::Decrypt, h, &Args { input, padding, iv, output, result, flags })
}

/// `BCryptGetProperty` on a key (D608 item 3, D613 item 6).
pub fn get_property(h: HBcryptKey, get: &Get) -> u32 {
    let key = match AnyKey::named(h) {
        Ok(AnyKey::Kdf(_)) => return kdf::get_property(h, get),
        Ok(AnyKey::Cipher(key)) => key,
        Ok(AnyKey::Asymmetric(key)) => return asym::get_property(key, get),
        Err(e) => return e,
    };
    let looked = key.lock().and_then(|state| Ok((settings(key, &state)?, locked_field!(state, CipherKey.iv).read())));
    let (k, iv) = match looked {
        Ok(v) => v,
        Err(e) => return e,
    };
    let g = cc::get(
        &k,
        key.provider.wide(),
        units(get.name),
        get.name.is_null(),
        get.result.is_null(),
        get.output.is_null(),
        ptr::cb(get.output),
        get.flags,
    );
    match g.answer {
        Some(cc::KeyAnswer::Plain(a)) => get.answer(g.size, Some(&a), g.status),
        Some(cc::KeyAnswer::Iv(n)) => {
            let status = get.answer(g.size, None, g.status);
            ptr::write_bytes(get.output.ptr(), &iv[..n as usize]);
            status
        }
        None => get.answer(g.size, None, g.status),
    }
}

/// `BCryptSetProperty` on a key (D608 item 3, D613 item 6): the arguments
/// as on algorithm handles, the name, then [`cc::set_property`].
pub fn set_property(h: HBcryptKey, set: &Set) -> u32 {
    let key = match AnyKey::named(h) {
        Ok(AnyKey::Kdf(_)) => return kdf::set_property(h, set),
        Ok(AnyKey::Cipher(key)) => key,
        Ok(AnyKey::Asymmetric(key)) => return asym::set_property(key, set),
        Err(e) => return e,
    };
    if let Err(e) = state::check_args(set.flags, set.name.is_null(), set.input.is_null()) {
        return e;
    }
    let prop = match state::find_property(units(set.name)) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let k = match key.lock().and_then(|state| settings(key, &state)) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let change = match cc::set_property(&k, prop, ptr::cb(set.input), || set.dword(), set.string()) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let mut iv = [0u8; 16];
    let mut n = 0;
    if change == SetCipher::Iv {
        n = set.input.len();
        set.input.read_into(&mut iv[..n]);
    }
    let state = match key.lock() {
        Ok(state) => state,
        Err(e) => return e,
    };
    if settings(key, &state) != Ok(k) {
        // Another thread set one meanwhile: this one starts over with it.
        drop(state);
        return set_property(h, set);
    }
    match change {
        SetCipher::Mode(m) => state.mode().store(m),
        SetCipher::Segment(v) => state.segment().store(v),
        SetCipher::Effective(v) => state.effective().store(v),
        SetCipher::Unit(v) => state.unit().store(v),
        SetCipher::Iv => locked_field!(state, CipherKey.iv).write_first(&iv[..n]),
    }
    SUCCESS
}
