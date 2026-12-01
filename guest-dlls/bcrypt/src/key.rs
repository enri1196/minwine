//! The shared key dispatch (M9 Task 37, D608 item 4, D613 item 2): the only
//! entry of the exports that take or make a key, `BCryptGenerateSymmetricKey`,
//! `BCryptImportKey`, `BCryptExportKey`, `BCryptDuplicateKey`,
//! `BCryptDestroyKey`, `BCryptEncrypt` and `BCryptDecrypt`, and the key
//! answers of `BCryptGetProperty` and `BCryptSetProperty`.
//!
//! Each export checks what is common to every key kind in Windows' order
//! (`cng::key`), then dispatches on the key's kind word: KDF keys
//! ([`crate::kdf`], Task 36), cipher keys (here, over `cng::cipher`), and
//! asymmetric keys, Task 38's row, which answers `STATUS_NOT_IMPLEMENTED`
//! until Task 38 adds it (invariant 5). A cipher key is `cng::cipher`'s
//! layout in the caller's buffer or a process-heap block of the
//! algorithm's `ObjectLength`; its busy word is held around reads and
//! writes of the key only, never across the caller's data (D586 item 6,
//! D610 item 7).

use crate::imports as im;
use crate::kdf;
use crate::ptr;
use crate::{process_heap, tag_at, units};
use cng::cipher::{self as cc, BlockCipher, Call, Cipher, Dir, Iv, Key, SetCipher, layout};
use cng::hash::{self as ch, Place, field, object_flag};
use cng::key::{self as ck, Blob, Kind};
use cng::pseudo::{self, Kind as Handle};
use cng::state::{self, CBC, CFB, State};
use cng::status::*;
use cng::{class, tag};

fn lock(h: u64) {
    while !ptr::cas_u32(h + field::BUSY, 0, 1) {
        im::NtYieldExecution();
    }
}

fn unlock(h: u64) {
    ptr::store_u32(h + field::BUSY, 0);
}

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
    Kind::of_word(ptr::load_u32(h + field::KIND)).ok_or(INVALID_HANDLE)
}

/// The settings of cipher key `h` (its busy word held by the caller or not
/// needed: the words are aligned and read whole).
fn settings(h: u64) -> Option<Key> {
    let cipher = Cipher::of_alg(ptr::load_u32(h + field::ALG) as usize)?;
    Some(Key {
        cipher,
        mode: ptr::load_u32(h + layout::MODE),
        segment: ptr::load_u32(h + layout::SEGMENT),
        effective: ptr::load_u32(h + layout::EFFECTIVE),
        unit: ptr::load_u32(h + layout::UNIT),
        key_len: ptr::load_u32(h + field::COUNT),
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
        lock(h);
        let s = settings(h).map(|key| {
            let mut s = Snapshot { key, bytes: [0; cc::MAX_KEY], iv: [0; 16] };
            let n = (key.key_len as usize).min(cc::MAX_KEY);
            s.bytes[..n].copy_from_slice(ptr::bytes(h + layout::KEY, n));
            s.iv.copy_from_slice(ptr::bytes(h + layout::IV, 16));
            s
        });
        unlock(h);
        s
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes[..self.key.key_len as usize]
    }
}

/// Where a new key goes: the caller's buffer (touched before anything is
/// allocated, D593 item 5) or a process-heap block of `object_length`;
/// the handle, the provider flag and the key's extent (what destroy wipes,
/// D613 item 3).
fn allocate(place: Place, buffer: u64, cb_buffer: u32, object_length: u32) -> Result<(u64, u32, u32), u32> {
    match place {
        Place::Caller(h) => {
            let extent = (u64::from(cb_buffer) - (h - buffer)) as u32;
            ptr::probe_write(h, u64::from(extent));
            Ok((h, 0, extent))
        }
        Place::Heap => {
            let p = im::RtlAllocateHeap(process_heap(), 0, u64::from(object_length));
            if p == 0 { Err(NO_MEMORY) } else { Ok((p, object_flag::PROVIDER_ALLOCATED, object_length)) }
        }
    }
}

/// Build cipher key `k` over `bytes` at `h` and publish it in `*out`.
#[allow(clippy::too_many_arguments)]
fn build(h: u64, oflags: u32, extent: u32, alg: usize, provider: u64, k: &Key, bytes: &[u8], out: u64) -> u32 {
    let used = k.cipher.used(k.key_len);
    ptr::store_u32(h + field::TAG, 0);
    ptr::fill(h + 4, u64::from(used) - 4, 0);
    ptr::store_u32(h + field::KIND, Kind::Cipher.word());
    ptr::store_u32(h + field::ALG, alg as u32);
    ptr::store_u32(h + field::FLAGS, oflags);
    ptr::store_u32(h + field::BUSY, 0);
    ptr::store_u32(h + field::USED, used);
    ptr::store_u64(h + field::PROVIDER, provider);
    ptr::store_u64(h + field::BLOCK, 0);
    ptr::store_u32(h + field::COUNT, k.key_len);
    ptr::store_u32(h + field::EXTRA, extent);
    ptr::store_u32(h + layout::MODE, k.mode);
    ptr::store_u32(h + layout::SEGMENT, k.segment);
    ptr::store_u32(h + layout::EFFECTIVE, k.effective);
    ptr::store_u32(h + layout::UNIT, k.unit);
    ptr::copy(h + layout::KEY, bytes.as_ptr() as u64, bytes.len() as u64);
    if k.cipher == Cipher::Rc4 {
        let Some(r) = cc::rc4_new(bytes) else { return INTERNAL };
        ptr::init(h + layout::RC4, h + u64::from(used), r);
    }
    // The tag last: the key is a handle only once it is whole.
    ptr::store_u32(h + field::TAG, tag::KEY);
    ptr::write_u64(out, h);
    SUCCESS
}

const INTERNAL: u32 = 0xC000_00E5;

/// Make a cipher key of `bytes` (a length the algorithm takes) from
/// algorithm handle `s`, placed already.
fn make_cipher(s: &State, provider: u64, place: Place, buffer: u64, cb_buffer: u32, bytes: &[u8], out: u64) -> u32 {
    let Some(cipher) = Cipher::of_alg(s.alg) else { return NOT_SUPPORTED };
    let (h, oflags, extent) = match allocate(place, buffer, cb_buffer, cipher.object_length()) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let k = Key::new(cipher, s, bytes.len() as u32);
    build(h, oflags, extent, s.alg, provider, &k, bytes, out)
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
    alg: u64,
    out: u64,
    buffer: u64,
    cb_buffer: u32,
    secret: u64,
    cb_secret: u32,
    flags: u32,
) -> u32 {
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
    let st = make_cipher(&s, provider, place, buffer, cb_buffer, &bytes[..n], out);
    ch::wipe(&mut bytes);
    st
}

/// `NTSTATUS BCryptDestroyKey(BCRYPT_KEY_HANDLE hKey)` (D581 item 5, D610
/// item 7, D613 item 3): the tag is cleared first by compare-and-swap; a
/// KDF key's secret and bytes are wiped ([`kdf::destroy`]); a cipher key's
/// whole extent is wiped (Windows leaves the caller's buffer zero to its
/// end); a provider object is freed.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDestroyKey(h: u64) -> u32 {
    let kind = match key_kind(h) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if !ptr::cas_u32(h + field::TAG, tag::KEY, 0) {
        return INVALID_HANDLE;
    }
    match kind {
        Kind::Kdf => kdf::destroy(h),
        Kind::Cipher | Kind::Asymmetric => {
            let flags = ptr::load_u32(h + field::FLAGS);
            let extent = ptr::load_u32(h + field::EXTRA);
            ch::wipe(ptr::bytes_mut(h, extent as usize));
            if flags & object_flag::PROVIDER_ALLOCATED != 0 {
                im::RtlFreeHeap(process_heap(), 0, h);
            }
        }
    }
    SUCCESS
}

/// `NTSTATUS BCryptDuplicateKey(BCRYPT_KEY_HANDLE hKey, BCRYPT_KEY_HANDLE
/// *phNewKey, PUCHAR pbKeyObject, ULONG cbKeyObject, ULONG dwFlags)` (D610
/// item 6, D613 items 2 and 11): the key, `phNewKey`, the buffer, the
/// flags; the copy keeps every setting, the IV and RC4's position.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDuplicateKey(h: u64, out: u64, buffer: u64, cb_buffer: u32, flags: u32) -> u32 {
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
        Kind::Asymmetric => return NOT_IMPLEMENTED,
    };
    let place = match ch::place(buffer, cb_buffer, object_length, ch::KEY_SLACK) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if let Err(e) = ck::duplicate_flags(flags) {
        return e;
    }
    let (to, oflags, extent) = match allocate(place, buffer, cb_buffer, object_length) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let st = match kind {
        Kind::Kdf => kdf::duplicate(h, to, oflags),
        _ => {
            lock(h);
            let used = ptr::load_u32(h + field::USED);
            ptr::copy(to, h, u64::from(used));
            unlock(h);
            ptr::store_u32(to + field::TAG, 0);
            ptr::store_u32(to + field::FLAGS, oflags);
            ptr::store_u32(to + field::BUSY, 0);
            ptr::store_u32(to + field::EXTRA, extent);
            SUCCESS
        }
    };
    if st != SUCCESS {
        if oflags != 0 {
            im::RtlFreeHeap(process_heap(), 0, to);
        }
        return st;
    }
    ptr::store_u32(to + field::TAG, tag::KEY);
    ptr::write_u64(out, to);
    SUCCESS
}

/// The AES key that wraps or unwraps, `hExportKey`/`hImportKey` (D613
/// item 10): NULL, anything but a cipher key, or a cipher key
/// [`cc::kek_check`] refuses.
fn kek(h: u64) -> Result<Snapshot, u32> {
    match key_kind(h)? {
        Kind::Cipher => {}
        _ => return Err(INVALID_HANDLE),
    }
    let s = Snapshot::of(h).ok_or(INVALID_HANDLE)?;
    cc::kek_check(&s.key)?;
    Ok(s)
}

/// `NTSTATUS BCryptExportKey(BCRYPT_KEY_HANDLE hKey, BCRYPT_KEY_HANDLE
/// hExportKey, LPCWSTR pszBlobType, PUCHAR pbOutput, ULONG cbOutput, ULONG
/// *pcbResult, ULONG dwFlags)` (D610 item 5, D613 items 2 and 8 to 10):
/// `pcbResult`, the key, `*pcbResult` = 0, the flags, the blob type, the
/// blob's size (a size query with a NULL output; a short buffer
/// `STATUS_BUFFER_TOO_SMALL` with the size, nothing written), the blob.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptExportKey(
    h: u64,
    export_key: u64,
    blob_type: u64,
    output: u64,
    cb_output: u32,
    result: u64,
    flags: u32,
) -> u32 {
    if let Err(e) = ck::export_result(result == 0) {
        return e;
    }
    let kind = match key_kind(h) {
        Ok(k) => k,
        Err(e) => return e,
    };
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
            ptr::copy(output, ck::key_data_header(n).as_ptr() as u64, 12);
            kdf::secret(h, output + 12);
            ptr::write_u32(result, size);
            SUCCESS
        }
        Kind::Asymmetric => NOT_IMPLEMENTED,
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
            None => return NOT_IMPLEMENTED,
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
    let mut buf = [0u8; 160];
    let out = &mut buf[..size as usize];
    match blob {
        Blob::KeyData => {
            out[..12].copy_from_slice(&ck::key_data_header(n));
            out[12..].copy_from_slice(s.bytes());
        }
        Blob::Opaque => cc::opaque_write(s.key.cipher, s.bytes(), out),
        Blob::AesWrap => {
            let Some(w) = wrapper.as_ref() else { return INTERNAL };
            if let Err(e) = cc::wrap(w.bytes(), s.bytes(), out) {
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
    alg: u64,
    import_key: u64,
    blob_type: u64,
    out: u64,
    buffer: u64,
    cb_buffer: u32,
    input: u64,
    cb_input: u32,
    flags: u32,
) -> u32 {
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
    let n = match read_blob(cipher, blob, import_key, input, cb_input, &mut bytes) {
        Ok(n) => n,
        Err(e) => {
            ch::wipe(&mut bytes);
            return e;
        }
    };
    let st = make_cipher(&s, provider, place, buffer, cb_buffer, &bytes[..n], out);
    ch::wipe(&mut bytes);
    st
}

/// The key bytes of a blob for `cipher` (into `bytes`), and their length.
fn read_blob(
    cipher: Cipher,
    blob: Blob,
    import_key: u64,
    input: u64,
    cb_input: u32,
    bytes: &mut [u8; cc::MAX_KEY],
) -> Result<usize, u32> {
    match blob {
        Blob::KeyData => {
            if cb_input < ck::KEY_DATA_HEADER {
                return Err(BUFFER_TOO_SMALL);
            }
            let mut hdr = [0u8; 12];
            ptr::copy(hdr.as_mut_ptr() as u64, input, 12);
            let declared = ck::key_data_len(&hdr, cb_input)?;
            let n = cipher.import_len(declared)? as usize;
            ptr::copy(bytes.as_mut_ptr() as u64, input + 12, n as u64);
            Ok(n)
        }
        Blob::Opaque => {
            let mut b = [0u8; 160];
            if cb_input as usize > b.len() {
                return Err(cc::opaque_parse(cipher, &[]).err().unwrap_or(INVALID_PARAMETER));
            }
            ptr::copy(b.as_mut_ptr() as u64, input, u64::from(cb_input));
            let r = cc::opaque_parse(cipher, &b[..cb_input as usize]).map(|n| {
                bytes[..n as usize].copy_from_slice(&b[cc::OPAQUE_HEADER..cc::OPAQUE_HEADER + n as usize]);
                n as usize
            });
            ch::wipe(&mut b);
            r
        }
        Blob::AesWrap => {
            let w = kek(import_key)?;
            let mut b = [0u8; 80];
            let mut k = [0u8; 80];
            if cb_input as usize > b.len() {
                return Err(INVALID_PARAMETER);
            }
            ptr::copy(b.as_mut_ptr() as u64, input, u64::from(cb_input));
            let r = cc::unwrap(w.bytes(), &b[..cb_input as usize], &mut k).and_then(|len| {
                let n = cipher.import_len(len as u32)? as usize;
                bytes[..n].copy_from_slice(&k[..n]);
                Ok(n)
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
    let mut hdr = [0u8; 12];
    ptr::copy(hdr.as_mut_ptr() as u64, input, 12);
    let n = match ck::key_data_len(&hdr, cb_input) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if cng::kdf::Kdf::of_alg(s.alg) == Some(cng::kdf::Kdf::Hkdf) {
        return INVALID_PARAMETER;
    }
    kdf::generate(s, provider, out, buffer, cb_buffer, input + 12, n, 0)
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
        Ok(Kind::Asymmetric) => return NOT_IMPLEMENTED,
        Err(e) => return e,
    }
    let Some(k) = settings(h) else { return INVALID_HANDLE };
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
        cc::xts(snap.bytes(), k.unit, seq, dir, ptr::bytes_mut(output, cb_input as usize));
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
        engine.run(k.mode, segment, dir, &mut chain, ptr::bytes_mut(output, m));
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
        engine.run(k.mode, segment, dir, &mut chain, ptr::bytes_mut(output, run.size as usize));
    }
    if matches!(k.mode, CBC | CFB) {
        if run.iv == Iv::Given {
            ptr::copy(iv, chain.as_ptr() as u64, b as u64);
        }
        lock(h);
        ptr::copy(h + layout::IV, chain.as_ptr() as u64, b as u64);
        unlock(h);
    }
    ch::wipe(&mut chain);
    status
}

/// RC4 over `n` bytes: the input moved into the output, then the keystream
/// applied in chunks, each taken from the key's state under its busy word
/// (D610 item 7, D611 item 7).
fn rc4(h: u64, input: u64, output: u64, n: u32) -> u32 {
    ptr::copy(output, input, u64::from(n));
    let mut ks = [0u8; 1024];
    let mut at = 0usize;
    let used = u64::from(ptr::load_u32(h + field::USED));
    while at < n as usize {
        let len = (n as usize - at).min(ks.len());
        lock(h);
        let r: &mut cc::Rc4 = ptr::state(h + layout::RC4, h + used);
        cc::rc4_keystream(r, &mut ks[..len]);
        unlock(h);
        let out = ptr::bytes_mut(output + at as u64, len);
        out.iter_mut().zip(&ks[..len]).for_each(|(o, k)| *o ^= k);
        at += len;
    }
    ch::wipe(&mut ks);
    SUCCESS
}

/// `NTSTATUS BCryptEncrypt(BCRYPT_KEY_HANDLE hKey, PUCHAR pbInput, ULONG
/// cbInput, VOID *pPaddingInfo, PUCHAR pbIV, ULONG cbIV, PUCHAR pbOutput,
/// ULONG cbOutput, ULONG *pcbResult, ULONG dwFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEncrypt(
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
    crypt(Dir::Encrypt, h, input, cb_input, padding_info, iv, cb_iv, output, cb_output, result, flags)
}

/// `NTSTATUS BCryptDecrypt(...)`, the same arguments.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDecrypt(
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
    crypt(Dir::Decrypt, h, input, cb_input, padding_info, iv, cb_iv, output, cb_output, result, flags)
}

/// `BCryptGetProperty` on a key (D608 item 3, D613 item 6).
pub fn get_property(h: u64, name: u64, output: u64, cb_output: u32, result: u64, flags: u32) -> u32 {
    match key_kind(h) {
        Ok(Kind::Kdf) => return kdf::get_property(h, name, output, cb_output, result, flags),
        Ok(Kind::Cipher) => {}
        Ok(Kind::Asymmetric) => return NOT_IMPLEMENTED,
        Err(e) => return e,
    }
    let Some(k) = settings(h) else { return INVALID_HANDLE };
    let provider = ptr::load_u64(h + field::PROVIDER);
    let g = cc::get(&k, provider, units(name), name == 0, result == 0, output == 0, cb_output, flags);
    if let Some(n) = g.size {
        ptr::write_u32(result, n);
    }
    match g.answer {
        Some(cc::KeyAnswer::Plain(a)) => a.write(output, ptr::bytes_mut(output, a.size() as usize)),
        Some(cc::KeyAnswer::Iv(n)) => {
            let mut iv = [0u8; 16];
            lock(h);
            iv[..n as usize].copy_from_slice(ptr::bytes(h + layout::IV, n as usize));
            unlock(h);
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
        Ok(Kind::Asymmetric) => return NOT_IMPLEMENTED,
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
    lock(h);
    match change {
        SetCipher::Mode(m) => ptr::store_u32(h + layout::MODE, m),
        SetCipher::Segment(v) => ptr::store_u32(h + layout::SEGMENT, v),
        SetCipher::Effective(v) => ptr::store_u32(h + layout::EFFECTIVE, v),
        SetCipher::Unit(v) => ptr::store_u32(h + layout::UNIT, v),
        SetCipher::Iv => ptr::copy(h + layout::IV, iv.as_ptr() as u64, u64::from(cb_input)),
    }
    unlock(h);
    SUCCESS
}
