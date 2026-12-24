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
//! algorithm's `ObjectLength`; its busy word is held around reads and
//! writes of the key only, never across the caller's data (D586 item 6,
//! D610 item 7).

use crate::asym;
use crate::kdf;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::{NewObject, free_object, head_kind, head_tag, header, lock, tag_at, units};
use alloc::vec::Vec;
use cng::aead::{self, AuthenticatedCipherModeInfo as Info};
use cng::cipher::{self as cc, BlockCipher, Call, Cipher, CipherKey, Dir, Iv, Key, SetCipher};
use cng::hash::{self as ch, ObjectHeader, Place};
use cng::key::{self as ck, Blob, KeyDataBlobHeader, Kind};
use cng::pseudo::{self, Kind as Handle};
use cng::state::{self, CBC, CFB, State};
use cng::status::*;
use cng::{class, tag};
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::Plain;

/// Is the value at `h` (a pointer, not a pseudo-handle) a key object? For
/// the property functions, which take every kind of handle.
pub fn is_key(h: u64) -> bool {
    pseudo::classify(h) == Handle::Pointer && tag_at(h) == tag::KEY
}

/// The kind of the key at `h` (D613 item 2): NULL, another object, a
/// misaligned value or a destroyed key is `STATUS_INVALID_HANDLE`; the tag
/// is read first, so an unmapped value, a pseudo-handle's included, faults.
fn key_kind(h: u64) -> Result<Kind, u32> {
    if h == 0 || tag_at(h) != tag::KEY || !h.is_multiple_of(16) {
        return Err(INVALID_HANDLE);
    }
    Kind::of_word(ptr::load_u32(head_kind(h).addr())).ok_or(INVALID_HANDLE)
}

/// The cipher key object at `h` (its header's kind checked by the caller),
/// in the caller's buffer or a process-heap block: reached through field
/// addresses only (D688 rule 1).
fn cipher_key(h: u64) -> GuestPtr<CipherKey> {
    GuestPtr::new(h)
}

/// The settings of cipher key `h` (its busy word held by the caller or not
/// needed: the words are aligned and read whole).
fn settings(h: u64) -> Option<Key> {
    let cipher = Cipher::of_alg(ptr::load_u32(field!(header(h), ObjectHeader.alg).addr()) as usize)?;
    Some(Key {
        cipher,
        mode: ptr::load_u32(field!(cipher_key(h), CipherKey.mode).addr()),
        segment: ptr::load_u32(field!(cipher_key(h), CipherKey.segment).addr()),
        effective: ptr::load_u32(field!(cipher_key(h), CipherKey.effective).addr()),
        unit: ptr::load_u32(field!(cipher_key(h), CipherKey.unit).addr()),
        key_len: ptr::load_u32(field!(header(h), ObjectHeader.count).addr()),
    })
}

/// A copy of cipher key `h`'s bytes and settings, taken under its busy word.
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
    fn of(h: u64) -> Option<Snapshot> {
        let busy = lock(h);
        let s = settings(h).map(|key| {
            let mut s = Snapshot { key, bytes: [0; cc::MAX_KEY], iv: [0; 16] };
            let n = (key.key_len as usize).min(cc::MAX_KEY);
            GuestSlice::new(field!(cipher_key(h), CipherKey.key).cast(), n).read_into(&mut s.bytes[..n]);
            GuestSlice::from(field!(cipher_key(h), CipherKey.iv)).read_into(&mut s.iv);
            s
        });
        drop(busy);
        s
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes[..self.key.key_len as usize]
    }
}

/// Where a new key goes: the caller's buffer (touched before anything is
/// allocated, D593 item 5) or a process-heap block of `object_length`;
/// the object and the key's extent (what destroy wipes, D613 item 3).
fn allocate(place: Place, buffer: u64, cb_buffer: u32, object_length: u32) -> Result<(NewObject, u32), u32> {
    let extent = match place {
        Place::Caller(h) => {
            let extent = (u64::from(cb_buffer) - (h - buffer)) as u32;
            ptr::probe_write(h, u64::from(extent));
            extent
        }
        Place::Heap => object_length,
    };
    Ok((NewObject::new(place, object_length)?, extent))
}

/// Build cipher key `k` over `bytes` in `obj` and publish it in `*out`.
#[allow(clippy::too_many_arguments)]
fn build(
    obj: NewObject,
    extent: u32,
    alg: usize,
    provider: u64,
    k: &Key,
    bytes: &[u8],
    iv: Option<&[u8; 16]>,
    out: u64,
) -> u32 {
    let (h, oflags) = (obj.h, obj.flags());
    let used = k.cipher.used(k.key_len);
    ptr::store_u32(head_tag(h).addr(), 0);
    // Zero from the kind word, after the tag, to the end of what the key uses.
    let from = head_kind(h).addr();
    ptr::fill(from, h + u64::from(used) - from, 0);
    ptr::store_u32(head_kind(h).addr(), Kind::Cipher.word());
    ptr::store_u32(field!(header(h), ObjectHeader.alg).addr(), alg as u32);
    ptr::store_u32(field!(header(h), ObjectHeader.flags).addr(), oflags);
    ptr::store_u32(field!(header(h), ObjectHeader.busy).addr(), 0);
    ptr::store_u32(field!(header(h), ObjectHeader.used).addr(), used);
    ptr::store_u64(field!(header(h), ObjectHeader.provider).addr(), provider);
    ptr::store_u64(field!(header(h), ObjectHeader.block).addr(), 0);
    ptr::store_u32(field!(header(h), ObjectHeader.count).addr(), k.key_len);
    ptr::store_u32(field!(header(h), ObjectHeader.extra).addr(), extent);
    ptr::store_u32(field!(cipher_key(h), CipherKey.mode).addr(), k.mode);
    ptr::store_u32(field!(cipher_key(h), CipherKey.segment).addr(), k.segment);
    ptr::store_u32(field!(cipher_key(h), CipherKey.effective).addr(), k.effective);
    ptr::store_u32(field!(cipher_key(h), CipherKey.unit).addr(), k.unit);
    ptr::copy(field!(cipher_key(h), CipherKey.key).addr(), bytes.as_ptr() as u64, bytes.len() as u64);
    if let Some(v) = iv {
        ptr::copy(field!(cipher_key(h), CipherKey.iv).addr(), v.as_ptr() as u64, 16);
    }
    if k.cipher == Cipher::Rc4 {
        let Some(r) = cc::rc4_new(bytes) else { return INTERNAL };
        ptr::init(field!(cipher_key(h), CipherKey.rc4).addr(), h + u64::from(used), r);
    }
    // The tag last: the key is a handle only once it is whole.
    ptr::store_u32(head_tag(h).addr(), tag::KEY);
    ptr::write_ptr(out, obj.publish());
    SUCCESS
}

const INTERNAL: u32 = 0xC000_00E5;

/// Make a cipher key of `bytes` (a length the algorithm takes) from
/// algorithm handle `s`, placed already.
#[allow(clippy::too_many_arguments)]
fn make_cipher(
    s: &State,
    provider: u64,
    place: Place,
    buffer: u64,
    cb_buffer: u32,
    bytes: &[u8],
    opaque: Option<cc::Opaque>,
    out: u64,
) -> u32 {
    let Some(cipher) = Cipher::of_alg(s.alg) else { return NOT_SUPPORTED };
    let (obj, extent) = match allocate(place, buffer, cb_buffer, cipher.object_length()) {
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
    build(obj, extent, s.alg, provider, &k, bytes, iv, out)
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
    alg: Ptr,
    out: Ptr,
    buffer: Ptr,
    cb_buffer: u32,
    secret: Ptr,
    cb_secret: u32,
    flags: u32,
) -> u32 {
    let alg = nt_types::wide(alg);
    let out = nt_types::wide(out);
    let buffer = nt_types::wide(buffer);
    let secret = nt_types::wide(secret);
    if let Some(w) = crate::router::of(alg) {
        return crate::router::generate_symmetric_key(&w, out, buffer, cb_buffer, secret, cb_secret, flags);
    }
    let (s, provider) = match crate::handle(alg) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match s.class() {
        class::KEY_DERIVATION => return kdf::generate(&s, provider, out, buffer, cb_buffer, secret, cb_secret, flags),
        class::CIPHER => {}
        _ => return NOT_SUPPORTED,
    }
    let Some(cipher) = Cipher::of_alg(s.alg) else { return NOT_SUPPORTED };
    if out == 0 {
        return INVALID_PARAMETER;
    }
    let place = match ch::place(buffer, cb_buffer, cipher.object_length(), ch::KEY_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if flags != 0 || secret == 0 {
        return INVALID_PARAMETER;
    }
    let n = match cipher.generate_len(cb_secret) {
        Ok(n) => n as usize,
        Err(e) => return e,
    };
    let mut bytes = [0u8; cc::MAX_KEY];
    ptr::probe_read(secret, n as u64);
    ptr::copy(bytes.as_mut_ptr() as u64, secret, n as u64);
    let st = make_cipher(&s, provider, place, buffer, cb_buffer, &bytes[..n], None, out);
    ch::wipe(&mut bytes);
    st
}

/// `NTSTATUS BCryptDestroyKey(BCRYPT_KEY_HANDLE hKey)` (D581 item 5, D610
/// item 7, D613 item 3): the tag is cleared first by compare-and-swap; a
/// KDF key's secret and bytes are wiped ([`kdf::destroy`]); a cipher key's
/// whole extent is wiped (Windows leaves the caller's buffer zero to its
/// end); a provider object is freed.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDestroyKey(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    if let Some(w) = crate::router::of(h) {
        return crate::router::destroy_key(&w);
    }
    let kind = match key_kind(h) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if !ptr::cas_u32(head_tag(h).addr(), tag::KEY, 0) {
        return INVALID_HANDLE;
    }
    match kind {
        Kind::Kdf => kdf::destroy(h),
        Kind::Asymmetric => asym::destroy(h),
        Kind::Cipher => {
            let flags = ptr::load_u32(field!(header(h), ObjectHeader.flags).addr());
            let extent = ptr::load_u32(field!(header(h), ObjectHeader.extra).addr());
            GuestSlice::new(GuestPtr::<u8>::new(h), extent as usize).wipe();
            free_object(h, flags);
        }
    }
    SUCCESS
}

/// `NTSTATUS BCryptDuplicateKey(BCRYPT_KEY_HANDLE hKey, BCRYPT_KEY_HANDLE
/// *phNewKey, PUCHAR pbKeyObject, ULONG cbKeyObject, ULONG dwFlags)` (D610
/// item 6, D613 items 2 and 11): the key, `phNewKey`, the buffer, the
/// flags; the copy keeps every setting, the IV and RC4's position.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDuplicateKey(h: Ptr, out: Ptr, buffer: Ptr, cb_buffer: u32, flags: u32) -> u32 {
    let h = nt_types::wide(h);
    let out = nt_types::wide(out);
    let buffer = nt_types::wide(buffer);
    if let Some(w) = crate::router::of(h) {
        return crate::router::duplicate_key(&w, out, buffer, cb_buffer, flags);
    }
    let kind = match key_kind(h) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = ck::duplicate_out(out == 0) {
        return e;
    }
    let object_length = match kind {
        Kind::Kdf => kdf::object_length(h),
        Kind::Cipher => match settings(h) {
            Some(k) => k.cipher.object_length(),
            None => return INVALID_HANDLE,
        },
        // r1 `keyops-* duplicate=0xc00000bb` for every asymmetric family.
        Kind::Asymmetric => return NOT_SUPPORTED,
    };
    let place = match ch::place(buffer, cb_buffer, object_length, ch::KEY_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if let Err(e) = ck::duplicate_flags(flags) {
        return e;
    }
    let (obj, extent) = match allocate(place, buffer, cb_buffer, object_length) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let (to, oflags) = (obj.h, obj.flags());
    let st = match kind {
        Kind::Kdf => kdf::duplicate(h, to, oflags),
        _ => {
            let busy = lock(h);
            let used = ptr::load_u32(field!(header(h), ObjectHeader.used).addr());
            ptr::copy(to, h, u64::from(used));
            drop(busy);
            ptr::store_u32(head_tag(to).addr(), 0);
            ptr::store_u32(field!(header(to), ObjectHeader.flags).addr(), oflags);
            ptr::store_u32(field!(header(to), ObjectHeader.busy).addr(), 0);
            ptr::store_u32(field!(header(to), ObjectHeader.extra).addr(), extent);
            SUCCESS
        }
    };
    if st != SUCCESS {
        return st;
    }
    ptr::store_u32(head_tag(to).addr(), tag::KEY);
    ptr::write_ptr(out, obj.publish());
    SUCCESS
}

/// The AES key that wraps or unwraps, `hExportKey`/`hImportKey` (D613
/// item 10): NULL, anything but a cipher key, or a cipher key
/// [`cc::kek_check`] refuses.
fn kek(h: u64) -> Result<(Snapshot, u32), u32> {
    // A third-party provider's key: 26100 asks its BlockLength, then
    // refuses it (Task 39, D645 item 5: router probe r3 `mix-aes-export-toy`).
    if let Some(w) = crate::router::of(h) {
        crate::router::ask_block_length(&w);
        return Err(INVALID_HANDLE);
    }
    match key_kind(h)? {
        Kind::Cipher => {}
        _ => return Err(INVALID_HANDLE),
    }
    let s = Snapshot::of(h).ok_or(INVALID_HANDLE)?;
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
    h: Ptr,
    export_key: Ptr,
    blob_type: Ptr,
    output: Ptr,
    cb_output: u32,
    result: Ptr,
    flags: u32,
) -> u32 {
    let h = nt_types::wide(h);
    let export_key = nt_types::wide(export_key);
    let blob_type = nt_types::wide(blob_type);
    let output = nt_types::wide(output);
    let result = nt_types::wide(result);
    if let Err(e) = ck::export_result(result == 0) {
        return e;
    }
    if let Some(w) = crate::router::of(h) {
        return crate::router::export_key(&w, export_key, blob_type, output, cb_output, result, flags);
    }
    let kind = match key_kind(h) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if kind == Kind::Asymmetric {
        // `*pcbResult` stays untouched until the size is known (r1
        // `rsablob-export-args flags1-res=untouched`).
        return asym::export(h, export_key, blob_type, output, cb_output, result, flags);
    }
    ptr::write_u32(result, 0);
    if let Err(e) = ck::export_args(flags, blob_type == 0) {
        return e;
    }
    let blob = match ck::blob(units(blob_type)) {
        Ok(b) => b,
        Err(e) => return e,
    };
    match kind {
        Kind::Kdf => {
            if blob != Blob::KeyData {
                return NOT_SUPPORTED;
            }
            let n = kdf::secret(h, 0);
            let size = ck::KEY_DATA_HEADER + n;
            match ck::export_fits(output == 0, cb_output, size) {
                Ok(true) => {}
                Ok(false) => {
                    ptr::write_u32(result, size);
                    return SUCCESS;
                }
                Err(e) => {
                    ptr::write_u32(result, size);
                    return e;
                }
            }
            ptr::probe_write(output, u64::from(size));
            let header = ck::key_data_header(n);
            ptr::copy(output, header.as_ptr() as u64, header.len() as u64);
            kdf::secret(h, key_data(output));
            ptr::write_u32(result, size);
            SUCCESS
        }
        Kind::Asymmetric => INVALID_HANDLE,
        Kind::Cipher => export_cipher(h, export_key, blob, output, cb_output, result),
    }
}

fn export_cipher(h: u64, export_key: u64, blob: Blob, output: u64, cb_output: u32, result: u64) -> u32 {
    let Some(s) = Snapshot::of(h) else { return INVALID_HANDLE };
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
    match ck::export_fits(output == 0, cb_output, size) {
        Ok(true) => {}
        Ok(false) => {
            ptr::write_u32(result, size);
            return SUCCESS;
        }
        Err(e) => {
            ptr::write_u32(result, size);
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
    ptr::probe_write(output, u64::from(size));
    ptr::copy(output, buf.as_ptr() as u64, u64::from(size));
    ch::wipe(&mut buf);
    ptr::write_u32(result, size);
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
    alg: Ptr,
    import_key: Ptr,
    blob_type: Ptr,
    out: Ptr,
    buffer: Ptr,
    cb_buffer: u32,
    input: Ptr,
    cb_input: u32,
    flags: u32,
) -> u32 {
    let alg = nt_types::wide(alg);
    let import_key = nt_types::wide(import_key);
    let blob_type = nt_types::wide(blob_type);
    let out = nt_types::wide(out);
    let buffer = nt_types::wide(buffer);
    let input = nt_types::wide(input);
    if let Some(w) = crate::router::of(alg) {
        return crate::router::import_key(&w, import_key, blob_type, out, buffer, cb_buffer, input, cb_input, flags);
    }
    let (s, provider) = match crate::handle(alg) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if let Err(e) = ck::import_out(out == 0, blob_type == 0) {
        return e;
    }
    let blob = match ck::blob(units(blob_type)) {
        Ok(b) => b,
        Err(e) => return e,
    };
    if s.class() == class::KEY_DERIVATION {
        return import_kdf(&s, provider, blob, out, buffer, cb_buffer, input, cb_input, flags);
    }
    let Some(cipher) = (s.class() == class::CIPHER).then(|| Cipher::of_alg(s.alg)).flatten() else {
        return NOT_SUPPORTED;
    };
    let place = match ch::place(buffer, cb_buffer, cipher.object_length(), ch::KEY_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if let Err(e) = ck::import_args(flags, input == 0) {
        return e;
    }
    let mut bytes = [0u8; cc::MAX_KEY];
    let (n, opaque) = match read_blob(cipher, blob, import_key, input, cb_input, &mut bytes) {
        Ok(v) => v,
        Err(e) => {
            ch::wipe(&mut bytes);
            return e;
        }
    };
    let st = make_cipher(&s, provider, place, buffer, cb_buffer, &bytes[..n], opaque, out);
    ch::wipe(&mut bytes);
    st
}

/// The key bytes of a blob for `cipher` (into `bytes`), their length, and
/// an opaque blob's settings.
fn read_blob(
    cipher: Cipher,
    blob: Blob,
    import_key: u64,
    input: u64,
    cb_input: u32,
    bytes: &mut [u8; cc::MAX_KEY],
) -> Result<(usize, Option<cc::Opaque>), u32> {
    match blob {
        Blob::KeyData => {
            if cb_input < ck::KEY_DATA_HEADER {
                return Err(BUFFER_TOO_SMALL);
            }
            let mut hdr = [0u8; KeyDataBlobHeader::SIZE];
            ptr::copy(hdr.as_mut_ptr() as u64, input, hdr.len() as u64);
            let declared = ck::key_data_len(&hdr, cb_input)?;
            let n = cipher.import_len(declared)? as usize;
            ptr::copy(bytes.as_mut_ptr() as u64, key_data(input), n as u64);
            Ok((n, None))
        }
        Blob::Opaque => {
            let mut b = [0u8; 576];
            if cb_input as usize > b.len() {
                return Err(INVALID_PARAMETER);
            }
            ptr::copy(b.as_mut_ptr() as u64, input, u64::from(cb_input));
            let at = cc::opaque_key_at(cipher);
            let r = cc::opaque_parse(cipher, &b[..cb_input as usize]).map(|o| {
                let n = o.key_len as usize;
                bytes[..n].copy_from_slice(&b[at..at + n]);
                (n, Some(o))
            });
            ch::wipe(&mut b);
            r
        }
        Blob::AesWrap => {
            let (w, segment) = kek(import_key)?;
            let mut b = [0u8; 80];
            let mut k = [0u8; 80];
            if cb_input as usize > b.len() {
                return Err(INVALID_PARAMETER);
            }
            ptr::copy(b.as_mut_ptr() as u64, input, u64::from(cb_input));
            let r = cc::unwrap(w.bytes(), segment, &b[..cb_input as usize], &mut k).and_then(|len| {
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
#[allow(clippy::too_many_arguments)]
fn import_kdf(
    s: &State,
    provider: u64,
    blob: Blob,
    out: u64,
    buffer: u64,
    cb_buffer: u32,
    input: u64,
    cb_input: u32,
    flags: u32,
) -> u32 {
    if blob != Blob::KeyData {
        return NOT_SUPPORTED;
    }
    if let Err(e) = ch::place(buffer, cb_buffer, ch::object_length(s), ch::KEY_SLACK) {
        return e;
    }
    if let Err(e) = ck::import_args(flags, input == 0) {
        return e;
    }
    if cb_input < ck::KEY_DATA_HEADER {
        return BUFFER_TOO_SMALL;
    }
    let mut hdr = [0u8; KeyDataBlobHeader::SIZE];
    ptr::copy(hdr.as_mut_ptr() as u64, input, hdr.len() as u64);
    let n = match ck::key_data_len(&hdr, cb_input) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if cng::kdf::Kdf::of_alg(s.alg) == Some(cng::kdf::Kdf::Hkdf) {
        return INVALID_PARAMETER;
    }
    kdf::generate(s, provider, out, buffer, cb_buffer, key_data(input), n, 0)
}

/// `BCryptEncrypt` and `BCryptDecrypt` (D611, D613 items 2 and 7).
#[allow(clippy::too_many_arguments)]
fn crypt(
    dir: Dir,
    h: u64,
    input: u64,
    cb_input: u32,
    padding_info: u64,
    iv: u64,
    cb_iv: u32,
    output: u64,
    cb_output: u32,
    result: u64,
    flags: u32,
) -> u32 {
    if let Err(e) = ck::crypt_result(result == 0) {
        return e;
    }
    match key_kind(h) {
        Ok(Kind::Cipher) => {}
        Ok(Kind::Kdf) => return NOT_SUPPORTED,
        Ok(Kind::Asymmetric) => {
            return asym::crypt(dir, h, input, cb_input, padding_info, output, cb_output, result, flags);
        }
        Err(e) => return e,
    }
    let Some(k) = settings(h) else { return INVALID_HANDLE };
    if k.authenticated() {
        let a = Args { input, cb_input, info: padding_info, iv, cb_iv, output, cb_output, result, flags };
        return crypt_auth(dir, h, &k, &a);
    }
    let call = Call {
        dir,
        cb_input,
        input_null: input == 0,
        output_null: output == 0,
        cb_output,
        iv_null: iv == 0,
        cb_iv,
        padding_info_null: padding_info == 0,
        flags,
    };
    let run = match cc::plan(&k, &call) {
        Ok(r) => r,
        Err(f) => {
            if let Some(n) = f.result {
                ptr::write_u32(result, n);
            }
            return f.status;
        }
    };
    ptr::write_u32(result, run.size);
    if run.query {
        return SUCCESS;
    }
    let n = u64::from(cb_input);
    ptr::probe_read(input, n);
    ptr::probe_write(output, u64::from(if run.unpad { cb_input - k.block() } else { run.size }));
    if k.cipher == Cipher::Rc4 {
        return rc4(h, input, output, cb_input);
    }
    let Some(mut snap) = Snapshot::of(h) else { return INVALID_HANDLE };
    if k.cipher == Cipher::Xts {
        let seq = ptr::read_u64(iv);
        ptr::copy(output, input, n);
        ptr::in_place(output, cb_input as usize, |data| cc::xts(snap.bytes(), k.unit, seq, dir, data));
        return SUCCESS;
    }
    let b = k.block() as usize;
    if run.iv == Iv::Given {
        ptr::copy(snap.iv.as_mut_ptr() as u64, iv, b as u64);
    }
    let Some(engine) = BlockCipher::new(&snap.key, snap.bytes()) else { return INTERNAL };
    let segment = if k.mode == CFB { k.segment } else { k.block() };
    let mut status = SUCCESS;
    let mut chain = snap.iv;
    if run.unpad {
        let m = cb_input as usize - b;
        let mut last = [0u8; 16];
        ptr::copy(last.as_mut_ptr() as u64, input + m as u64, b as u64);
        ptr::copy(output, input, m as u64);
        ptr::in_place(output, m, |data| engine.run(k.mode, segment, dir, &mut chain, data));
        engine.run(k.mode, segment, dir, &mut chain, &mut last[..b]);
        let (res, copy, st) = cc::unpad(&last[..b], cb_input);
        if m + copy > cb_output as usize {
            status = BUFFER_TOO_SMALL;
        } else {
            ptr::copy(output + m as u64, last.as_ptr() as u64, copy as u64);
            status = st;
        }
        ch::wipe(&mut last);
        ptr::write_u32(result, res);
    } else {
        ptr::copy(output, input, n);
        if run.pad {
            let pad = run.size - cb_input;
            ptr::fill(output + n, u64::from(pad), pad as u8);
        }
        ptr::in_place(output, run.size as usize, |data| engine.run(k.mode, segment, dir, &mut chain, data));
    }
    if matches!(k.mode, CBC | CFB) {
        if run.iv == Iv::Given {
            ptr::copy(iv, chain.as_ptr() as u64, b as u64);
        }
        let busy = lock(h);
        ptr::copy(field!(cipher_key(h), CipherKey.iv).addr(), chain.as_ptr() as u64, b as u64);
        drop(busy);
    }
    ch::wipe(&mut chain);
    status
}

/// A call's guest arguments.
struct Args {
    input: u64,
    cb_input: u32,
    info: u64,
    iv: u64,
    cb_iv: u32,
    output: u64,
    cb_output: u32,
    result: u64,
    flags: u32,
}

/// The program's `BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO`, reached field by
/// field (its padding is never read or written).
type InfoPtr = GuestPtr<Info>;

/// The key bytes of the `BCRYPT_KEY_DATA_BLOB` at `blob`: after its
/// [`KeyDataBlobHeader`].
fn key_data(blob: u64) -> u64 {
    GuestPtr::<u8>::new(blob).add(KeyDataBlobHeader::SIZE).addr()
}

/// `BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO` at `p` (read through guest
/// memory: an unmapped one faults, r1 `hazard-unmapped padinfo=`).
fn read_info(p: u64) -> aead::Info {
    let p = InfoPtr::new(p);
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

/// A copy of `len` bytes at `addr` (empty for a length of 0 or a NULL
/// address), or `STATUS_NO_MEMORY`.
fn guest_bytes(addr: u64, len: usize) -> Result<Vec<u8>, u32> {
    if len == 0 || addr == 0 { Ok(Vec::new()) } else { ptr::copy_in(addr, len) }
}

/// Copies of the call's nonce and AAD (D688 rule 7: small, and read before
/// the data is changed in place), or `STATUS_NO_MEMORY`. Taken where the
/// crate read them before, after the data was moved.
fn nonce_aad(info: InfoPtr, cb_nonce: u32) -> Result<(Vec<u8>, Vec<u8>), u32> {
    let nonce = guest_bytes(nt_types::wide(field!(info, Info.nonce).read()), cb_nonce as usize)?;
    let aad = guest_bytes(
        nt_types::wide(field!(info, Info.auth_data).read()),
        field!(info, Info.cb_auth_data).read() as usize,
    )?;
    Ok((nonce, aad))
}

/// `BCryptEncrypt`/`BCryptDecrypt` in GCM, CCM and ChaCha20-Poly1305 (D614
/// items 2 to 5): [`aead::plan`]'s rules; GCM's chain state in the caller's
/// structure, MAC context and `pbIV` (r2 `chain2-*`); a tag mismatch is
/// `STATUS_AUTH_TAG_MISMATCH` with no plaintext handed back (GCM and CCM
/// clear the output, ChaCha20-Poly1305 leaves it untouched).
fn crypt_auth(dir: Dir, h: u64, k: &Key, a: &Args) -> u32 {
    let mode = match (k.cipher, k.mode) {
        (Cipher::ChaCha, _) => aead::Mode::ChaCha,
        (_, state::GCM) => aead::Mode::Gcm,
        _ => aead::Mode::Ccm,
    };
    let info = (a.info != 0).then(|| read_info(a.info));
    let call = aead::Call {
        dir,
        cb_input: a.cb_input,
        input_null: a.input == 0,
        output_null: a.output == 0,
        cb_output: a.cb_output,
        iv_null: a.iv == 0,
        cb_iv: a.cb_iv,
        flags: a.flags,
    };
    let run = match aead::plan(mode, &call, info.as_ref()) {
        Ok(r) => r,
        Err(fl) => {
            if let Some(n) = fl.result {
                ptr::write_u32(a.result, n);
            }
            return fl.status;
        }
    };
    if run.query {
        ptr::write_u32(a.result, run.size);
        return SUCCESS;
    }
    // From here `*pcbResult` is written when the call returns, so a fault
    // on the way leaves it untouched (r1 `chain-gcm-dec-good
    // c1-st=exc:0xc0000005:untouched`).
    let st = auth_run(dir, h, a, mode, &run, info);
    ptr::write_u32(a.result, run.size);
    st
}

fn auth_run(dir: Dir, h: u64, a: &Args, mode: aead::Mode, run: &aead::Run, info: Option<aead::Info>) -> u32 {
    let Some(i) = info else { return INTERNAL };
    let info = InfoPtr::new(a.info);
    let n = a.cb_input as usize;
    ptr::probe_read(a.input, n as u64);
    ptr::probe_write(a.output, n as u64);
    let tag_at = field!(info, Info.tag).read();
    let t = i.cb_tag as usize;
    let mut want = [0u8; 16];
    let expect = if dir == Dir::Decrypt && !run.chained {
        ptr::probe_read(nt_types::wide(tag_at), t as u64);
        ptr::copy(want.as_mut_ptr() as u64, nt_types::wide(tag_at), t as u64);
        Some(&want[..t])
    } else {
        None
    };
    if dir == Dir::Encrypt && !run.chained {
        // A NULL or unmapped pbTag faults before anything is written (r1
        // `auth-gcm-tag null-tag-16=exc:0xc0000005`).
        ptr::probe_write(nt_types::wide(tag_at), t as u64);
    }
    let Some(snap) = Snapshot::of(h) else { return INVALID_HANDLE };
    if mode == aead::Mode::ChaCha {
        return chacha(dir, a, snap.bytes(), info, i.cb_nonce, expect, nt_types::wide(tag_at));
    }
    if n != 0 {
        ptr::copy(a.output, a.input, n as u64);
    }
    let (nonce, aad) = match nonce_aad(info, i.cb_nonce) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if mode == aead::Mode::Ccm {
        let r = ptr::in_place(a.output, n, |data| aead::ccm(snap.bytes(), &nonce, &aad, t, dir, data, expect));
        return match r {
            Ok(tag) => {
                if dir == Dir::Encrypt {
                    ptr::copy(nt_types::wide(tag_at), tag.as_ptr() as u64, t as u64);
                }
                SUCCESS
            }
            Err(e) => e,
        };
    }
    let mac = field!(info, Info.mac_context).read();
    let mut st = aead::GcmState { y: [0; 16], cb_data: i.cb_data, cb_aad: i.cb_aad };
    if run.cont {
        let mut m = [0u8; 16];
        ptr::copy(m.as_mut_ptr() as u64, nt_types::wide(mac), 16);
        st.y = aead::mac_context(&m);
    }
    let r = ptr::in_place(a.output, n, |data| aead::gcm(snap.bytes(), &nonce, &aad, run, dir, &mut st, data, expect));
    let tag = match r {
        Ok(tag) => tag,
        Err(e) => return e,
    };
    // The counter's bytes in pbIV: cbIV's, at most 16; a decryption writes
    // 12 at least (it does not check pbIV, r1 `chain-gcm-dec-good`).
    let ivn = u64::from(if dir == Dir::Decrypt && a.cb_iv < 12 { 12 } else { a.cb_iv.min(16) });
    if run.chained {
        // The running value, the next counter block, then the lengths and
        // the flag go back to the caller (r2 `chain2-gcm-16-16-32`).
        ptr::copy(nt_types::wide(mac), aead::mac_context(&st.y).as_ptr() as u64, 16);
        let counter = aead::gcm_counter(snap.bytes(), &nonce, st.cb_data);
        ptr::probe_write(a.iv, ivn);
        ptr::copy(a.iv, counter.as_ptr() as u64, ivn);
        field!(info, Info.cb_aad).write(st.cb_aad);
        field!(info, Info.cb_data).write(st.cb_data);
        field!(info, Info.flags).write(i.flags | aead::IN_PROGRESS);
        return SUCCESS;
    }
    if dir == Dir::Encrypt {
        ptr::copy(nt_types::wide(tag_at), tag.as_ptr() as u64, t as u64);
    }
    if run.cont {
        // The chain's last call clears its state (r2 `c3-st=0x0:32:aad=0:data=0:flags=0x0:mac=0...`).
        ptr::fill(nt_types::wide(mac), 16, 0);
        ptr::probe_write(a.iv, ivn);
        ptr::fill(a.iv, ivn, 0);
        field!(info, Info.cb_aad).write(0);
        field!(info, Info.cb_data).write(0);
        field!(info, Info.flags).write(i.flags & !aead::IN_PROGRESS);
    }
    SUCCESS
}

/// ChaCha20-Poly1305 through the crate: encryption in the output; a
/// decryption into a process-heap copy, so a tag mismatch leaves the output
/// untouched (r1 `auth-chacha-dec-tag-bit wrote=0`).
fn chacha(dir: Dir, a: &Args, key: &[u8], info: InfoPtr, cb_nonce: u32, expect: Option<&[u8]>, tag_at: u64) -> u32 {
    let n = a.cb_input as usize;
    if dir == Dir::Encrypt {
        if n != 0 {
            ptr::copy(a.output, a.input, n as u64);
        }
        let (nonce, aad) = match nonce_aad(info, cb_nonce) {
            Ok(v) => v,
            Err(e) => return e,
        };
        return match ptr::in_place(a.output, n, |data| aead::chacha(key, &nonce, &aad, dir, data, None)) {
            Ok(tag) => {
                ptr::copy(tag_at, tag.as_ptr() as u64, 16);
                SUCCESS
            }
            Err(e) => e,
        };
    }
    // The input was touched already; the copy is bcrypt.dll's own, wiped
    // when it is freed (D623).
    let mut data = match ptr::copy_in(a.input, n) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let (nonce, aad) = match nonce_aad(info, cb_nonce) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match aead::chacha(key, &nonce, &aad, dir, &mut data, expect) {
        Ok(_) => {
            ptr::write_bytes(GuestPtr::new(a.output), &data);
            SUCCESS
        }
        Err(e) => e,
    }
}

/// RC4 over `n` bytes: the input moved into the output, then the keystream
/// applied in chunks, each taken from the key's state under its busy word
/// (D610 item 7, D611 item 7).
fn rc4(h: u64, input: u64, output: u64, n: u32) -> u32 {
    ptr::copy(output, input, u64::from(n));
    let mut ks = [0u8; 1024];
    let mut chunk = [0u8; 1024];
    let mut at = 0usize;
    let used = u64::from(ptr::load_u32(field!(header(h), ObjectHeader.used).addr()));
    while at < n as usize {
        let len = (n as usize - at).min(ks.len());
        let busy = lock(h);
        let state = field!(cipher_key(h), CipherKey.rc4).addr();
        ptr::with_state(state, h + used, |r: &mut cc::Rc4| cc::rc4_keystream(r, &mut ks[..len]));
        drop(busy);
        // The chunk is read, XORed with the keystream and written back.
        let out = GuestSlice::new(GuestPtr::<u8>::new(output).add(at), len);
        out.read_into(&mut chunk[..len]);
        chunk[..len].iter_mut().zip(&ks[..len]).for_each(|(o, k)| *o ^= k);
        out.copy_from(&chunk[..len]);
        at += len;
    }
    ch::wipe(&mut ks);
    ch::wipe(&mut chunk);
    SUCCESS
}

/// `NTSTATUS BCryptEncrypt(BCRYPT_KEY_HANDLE hKey, PUCHAR pbInput, ULONG
/// cbInput, VOID *pPaddingInfo, PUCHAR pbIV, ULONG cbIV, PUCHAR pbOutput,
/// ULONG cbOutput, ULONG *pcbResult, ULONG dwFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEncrypt(
    h: Ptr,
    input: Ptr,
    cb_input: u32,
    padding_info: Ptr,
    iv: Ptr,
    cb_iv: u32,
    output: Ptr,
    cb_output: u32,
    result: Ptr,
    flags: u32,
) -> u32 {
    let h = nt_types::wide(h);
    let input = nt_types::wide(input);
    let padding_info = nt_types::wide(padding_info);
    let iv = nt_types::wide(iv);
    let output = nt_types::wide(output);
    let result = nt_types::wide(result);
    if let Some(w) = crate::router::of(h) {
        let a = [
            input,
            u64::from(cb_input),
            padding_info,
            iv,
            u64::from(cb_iv),
            output,
            u64::from(cb_output),
            result,
            u64::from(flags),
        ];
        return crate::router::crypt(&w, false, a);
    }
    crypt(Dir::Encrypt, h, input, cb_input, padding_info, iv, cb_iv, output, cb_output, result, flags)
}

/// `NTSTATUS BCryptDecrypt(...)`, the same arguments.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDecrypt(
    h: Ptr,
    input: Ptr,
    cb_input: u32,
    padding_info: Ptr,
    iv: Ptr,
    cb_iv: u32,
    output: Ptr,
    cb_output: u32,
    result: Ptr,
    flags: u32,
) -> u32 {
    let h = nt_types::wide(h);
    let input = nt_types::wide(input);
    let padding_info = nt_types::wide(padding_info);
    let iv = nt_types::wide(iv);
    let output = nt_types::wide(output);
    let result = nt_types::wide(result);
    if let Some(w) = crate::router::of(h) {
        let a = [
            input,
            u64::from(cb_input),
            padding_info,
            iv,
            u64::from(cb_iv),
            output,
            u64::from(cb_output),
            result,
            u64::from(flags),
        ];
        return crate::router::crypt(&w, true, a);
    }
    crypt(Dir::Decrypt, h, input, cb_input, padding_info, iv, cb_iv, output, cb_output, result, flags)
}

/// `BCryptGetProperty` on a key (D608 item 3, D613 item 6).
pub fn get_property(h: u64, name: u64, output: u64, cb_output: u32, result: u64, flags: u32) -> u32 {
    match key_kind(h) {
        Ok(Kind::Kdf) => return kdf::get_property(h, name, output, cb_output, result, flags),
        Ok(Kind::Cipher) => {}
        Ok(Kind::Asymmetric) => return asym::get_property(h, name, output, cb_output, result, flags),
        Err(e) => return e,
    }
    let Some(k) = settings(h) else { return INVALID_HANDLE };
    let provider = ptr::load_u64(field!(header(h), ObjectHeader.provider).addr());
    let g = cc::get(&k, provider, units(name), name == 0, result == 0, output == 0, cb_output, flags);
    if let Some(n) = g.size {
        ptr::write_u32(result, n);
    }
    match g.answer {
        Some(cc::KeyAnswer::Plain(a)) => {
            if let Err(e) = crate::write_answer(&a, output) {
                return e;
            }
        }
        Some(cc::KeyAnswer::Iv(n)) => {
            let mut iv = [0u8; 16];
            let busy = lock(h);
            GuestSlice::new(field!(cipher_key(h), CipherKey.iv).cast(), n as usize).read_into(&mut iv[..n as usize]);
            drop(busy);
            ptr::copy(output, iv.as_ptr() as u64, u64::from(n));
        }
        None => {}
    }
    g.status
}

/// `BCryptSetProperty` on a key (D608 item 3, D613 item 6): the arguments
/// as on algorithm handles, the name, then [`cc::set_property`].
pub fn set_property(h: u64, name: u64, input: u64, cb_input: u32, flags: u32) -> u32 {
    match key_kind(h) {
        Ok(Kind::Kdf) => return kdf::set_property(h, name, input, cb_input, flags),
        Ok(Kind::Cipher) => {}
        Ok(Kind::Asymmetric) => return asym::set_property(h, name, input, cb_input, flags),
        Err(e) => return e,
    }
    if let Err(e) = state::check_args(flags, name == 0, input == 0) {
        return e;
    }
    let prop = match state::find_property(units(name)) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let Some(k) = settings(h) else { return INVALID_HANDLE };
    let set = cc::set_property(&k, prop, cb_input, || ptr::read_u32(input), units(input));
    let change = match set {
        Ok(c) => c,
        Err(e) => return e,
    };
    let mut iv = [0u8; 16];
    if change == SetCipher::Iv {
        ptr::copy(iv.as_mut_ptr() as u64, input, u64::from(cb_input));
    }
    let busy = lock(h);
    match change {
        SetCipher::Mode(m) => ptr::store_u32(field!(cipher_key(h), CipherKey.mode).addr(), m),
        SetCipher::Segment(v) => ptr::store_u32(field!(cipher_key(h), CipherKey.segment).addr(), v),
        SetCipher::Effective(v) => ptr::store_u32(field!(cipher_key(h), CipherKey.effective).addr(), v),
        SetCipher::Unit(v) => ptr::store_u32(field!(cipher_key(h), CipherKey.unit).addr(), v),
        SetCipher::Iv => ptr::copy(field!(cipher_key(h), CipherKey.iv).addr(), iv.as_ptr() as u64, u64::from(cb_input)),
    }
    drop(busy);
    SUCCESS
}
