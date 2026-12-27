//! The CryptoAPI's keys and signatures (M11, D1309): session keys worked
//! here with `cng::capi::keys`, RSA keys kept as `PRIVATEKEYBLOB`s and
//! `PUBLICKEYBLOB`s that `engine.rs` gives to bcrypt.dll.

use alloc::boxed::Box;

use cng::capi::blob::{self, PLAINTEXTKEYBLOB, PRIVATEKEYBLOB, PUBLICKEYBLOB, SIMPLEBLOB};
use cng::capi::keys::{self, Dir, KeyValue, Session};
use cng::capi::{self, AT_KEYEXCHANGE, AT_SIGNATURE};
use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr, read_u32, write_ptr, write_u32};
use nt_types::Ptr;

use crate::crypt::{self, done, fail, give, hashes, need};
use crate::engine::{self, Pad, Secret};
use crate::imports::SecretHeap;
use crate::keyset;

/// An RSA key: its blob, and what may be done with it.
struct Rsa {
    blob: Secret,
    bits: u32,
    private: bool,
    perms: u32,
}

#[expect(clippy::large_enum_variant, reason = "a key is on the heap already, and is wiped there")]
enum Kind {
    Session(Session),
    Rsa(Rsa),
}

struct Key {
    ctx: u64,
    /// `Contexts::stamp` of `ctx`: the key ends with its context.
    stamp: u32,
    kind: Kind,
}

type Owner = Box<Key, SecretHeap>;

/// The process's keys; a handle is the key's address. Taken after the
/// contexts' lock when both are held.
static KEYS: Table<Owner, 1024> = Table::new();

/// The error for a handle that is no key: `ERROR_INVALID_PARAMETER` for a
/// destroyed one (native run 52106714478, D1417), `NTE_BAD_KEY` for none.
fn no_key(h: u64) -> u32 {
    if h == 0 { capi::NTE_BAD_KEY } else { capi::ERROR_INVALID_PARAMETER }
}

/// Run `f` on live key `h` (no wait, no program memory): [`no_key`] for no
/// key, `ERROR_INVALID_PARAMETER` when its context is gone (the same run).
fn with<R>(h: u64, f: impl FnOnce(&mut Kind) -> Result<R, u32>) -> Result<R, u32> {
    let (ctx, stamp) = KEYS.with(h, |k| (k.ctx, k.stamp)).ok_or(no_key(h))?;
    if crypt::contexts(|c| c.stamp(ctx)) != Some(stamp) {
        return Err(capi::ERROR_INVALID_PARAMETER);
    }
    KEYS.with(h, |k| f(&mut k.kind)).ok_or(no_key(h))?
}

fn add(ctx: u64, kind: Kind) -> Result<u64, u32> {
    let stamp = crypt::contexts(|c| c.stamp(ctx)).ok_or(capi::NTE_BAD_UID)?;
    insert(Key { ctx, stamp, kind })
}

/// `key`'s handle. A full table first loses the keys of released contexts,
/// the one released longest ago first, which the program should have
/// destroyed (Learn, `CryptReleaseContext`).
fn insert(key: Key) -> Result<u64, u32> {
    let mut b = guest_common::try_box!(key, SecretHeap::new()).map_err(|_| capi::NTE_NO_MEMORY)?;
    loop {
        b = match KEYS.insert(b) {
            Ok(h) => return Ok(h),
            Err(b) => b,
        };
        let dead = crypt::contexts(|c| KEYS.remove_least(|k| (c.stamp(k.ctx) != Some(k.stamp)).then_some(k.stamp)));
        drop(dead.ok_or(capi::NTE_NO_MEMORY)?);
    }
}

fn rsa(blob: Secret, exportable: bool) -> Result<Kind, u32> {
    let info = blob::rsa(&blob)?;
    let perms = keys::PERM_ALL | if exportable || !info.private { keys::PERM_EXPORT } else { 0 };
    Ok(Kind::Rsa(Rsa { blob, bits: info.bits, private: info.private, perms }))
}

/// What a call needs of a key, taken out of the table.
enum What {
    Session { block: usize, perms_ok: bool },
    Rsa { blob: Secret, alg: u32, bits: u32, private: bool, perms_ok: bool },
}

fn what(h: u64, perm: u32) -> Result<What, u32> {
    with(h, |k| {
        Ok(match k {
            Kind::Session(s) => What::Session { block: s.block(), perms_ok: s.permits(perm) },
            Kind::Rsa(r) => What::Rsa {
                blob: engine::copy(&r.blob).ok_or(capi::NTE_NO_MEMORY)?,
                alg: blob::rsa(&r.blob)?.alg,
                bits: r.bits,
                private: r.private,
                perms_ok: r.perms & perm != 0,
            },
        })
    })
}

fn session<R>(h: u64, f: impl FnOnce(&mut Session) -> Result<R, u32>) -> Result<R, u32> {
    with(h, |k| match k {
        Kind::Session(s) => f(s),
        Kind::Rsa(_) => Err(capi::NTE_BAD_KEY),
    })
}

/// Is `h` a live session key?
pub fn is_session(h: u64) -> bool {
    session(h, |_| Ok(())).is_ok()
}

/// A session key's bytes.
pub fn session_bytes(h: u64) -> Result<Secret, u32> {
    session(h, |s| engine::copy(s.key()).ok_or(capi::NTE_NO_MEMORY))
}

/// The bytes HMAC takes from a key: its own, then its salt (a zero salt
/// changes nothing, as HMAC pads with zeros; inferred).
pub fn session_material(h: u64) -> Result<Secret, u32> {
    session(h, |s| {
        let salt = s.param(keys::KP_SALT)?;
        let n = s.key().len();
        let mut v = engine::secret(n + salt.len).ok_or(capi::NTE_NO_MEMORY)?;
        v[..n].copy_from_slice(s.key());
        v[n..].copy_from_slice(salt.as_slice());
        Ok(v)
    })
}

/// `BOOL CryptGenKey(HCRYPTPROV hProv, ALG_ID Algid, DWORD dwFlags,
/// HCRYPTKEY *phKey)`: a session key, or an RSA key pair that becomes the
/// context's (`AT_KEYEXCHANGE`, `AT_SIGNATURE`, or its algorithm).
#[unsafe(no_mangle)]
pub extern "system" fn CryptGenKey(prov: Ptr, alg: u32, flags: u32, out: Ptr) -> u32 {
    let prov = nt_types::wide(prov);
    let out = nt_types::wide(out);
    done((|| {
        let provider = crypt::provider(prov)?;
        need(out)?;
        let pair = matches!(alg, AT_KEYEXCHANGE | AT_SIGNATURE | keys::CALG_RSA_KEYX | keys::CALG_RSA_SIGN);
        crypt::key_flags(prov, flags, pair)?;
        let spec = match alg {
            AT_KEYEXCHANGE | keys::CALG_RSA_KEYX => AT_KEYEXCHANGE,
            AT_SIGNATURE | keys::CALG_RSA_SIGN => AT_SIGNATURE,
            _ => {
                let s = Session::generate(provider, alg, flags, crypt::random)?;
                write_ptr(out, add(prov, Kind::Session(s))?);
                return Ok(());
            }
        };
        let alg = rsa_alg(spec);
        let blob = engine::generate(keys::rsa_bits(provider, alg, flags >> 16)?, alg)?;
        let exportable = flags & (keys::CRYPT_EXPORTABLE | keys::CRYPT_ARCHIVABLE) != 0;
        keyset::set_pair(prov, spec, &blob, exportable)?;
        write_ptr(out, add(prov, rsa(blob, exportable)?)?);
        Ok(())
    })())
}

fn rsa_alg(spec: u32) -> u32 {
    if spec == AT_SIGNATURE { keys::CALG_RSA_SIGN } else { keys::CALG_RSA_KEYX }
}

/// `BOOL CryptGetUserKey(HCRYPTPROV hProv, DWORD dwKeySpec, HCRYPTKEY
/// *phUserKey)`: the context's key pair; `NTE_NO_KEY` when it has none, or
/// for a key spec that is neither (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetUserKey(prov: Ptr, spec: u32, out: Ptr) -> u32 {
    let prov = nt_types::wide(prov);
    let out = nt_types::wide(out);
    done((|| {
        crypt::provider(prov)?;
        need(out)?;
        if !matches!(spec, AT_KEYEXCHANGE | AT_SIGNATURE) {
            return Err(capi::NTE_NO_KEY);
        }
        let (blob, exportable) = keyset::pair(prov, spec)?;
        write_ptr(out, add(prov, rsa(blob, exportable)?)?);
        Ok(())
    })())
}

/// `BOOL CryptDeriveKey(HCRYPTPROV hProv, ALG_ID Algid, HCRYPTHASH
/// hBaseData, DWORD dwFlags, HCRYPTKEY *phKey)`: a session key from a hash,
/// which it finishes.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDeriveKey(prov: Ptr, alg: u32, hash: Ptr, flags: u32, out: Ptr) -> u32 {
    let prov = nt_types::wide(prov);
    let out = nt_types::wide(out);
    done((|| {
        let provider = crypt::provider(prov)?;
        need(out)?;
        crypt::key_flags(prov, flags, false)?;
        keys::key_bytes(provider, alg, flags >> 16)?;
        let (hash_alg, _, v) = hashes(|t| t.value(nt_types::wide(hash)))?;
        let s = Session::derive(provider, alg, flags, hash_alg, &v.bytes[..v.len])?;
        write_ptr(out, add(prov, Kind::Session(s))?);
        Ok(())
    })())
}

/// `BOOL CryptDuplicateKey(HCRYPTKEY hKey, DWORD *pdwReserved, DWORD
/// dwFlags, HCRYPTKEY *phKey)`: the key and its state.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDuplicateKey(key: Ptr, reserved: Ptr, flags: u32, out: Ptr) -> u32 {
    let key = nt_types::wide(key);
    let out = nt_types::wide(out);
    if reserved != 0 || flags != 0 || out == 0 {
        return fail(capi::ERROR_INVALID_PARAMETER);
    }
    done((|| {
        // The copy ends with the key's context, not with the next one in its
        // slot.
        let (ctx, stamp) = KEYS.with(key, |k| (k.ctx, k.stamp)).ok_or(no_key(key))?;
        let kind = with(key, |k| {
            Ok(match k {
                Kind::Session(s) => Kind::Session(s.clone()),
                Kind::Rsa(r) => Kind::Rsa(Rsa { blob: engine::copy(&r.blob).ok_or(capi::NTE_NO_MEMORY)?, ..*r }),
            })
        })?;
        write_ptr(out, insert(Key { ctx, stamp, kind })?);
        Ok(())
    })())
}

/// `BOOL CryptDestroyKey(HCRYPTKEY hKey)`: the handle, not the container's
/// pair. A key of a released context is freed too.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDestroyKey(key: Ptr) -> u32 {
    let key = nt_types::wide(key);
    match KEYS.remove(key) {
        Some(k) => {
            drop(k);
            1
        }
        None => fail(no_key(key)),
    }
}

/// The largest piece of data worked at once, a multiple of every block.
const PIECE: usize = 1024;

/// Encrypt or decrypt `len` bytes at `data` in place with session key `key`,
/// in pieces: the program's memory is copied, never touched under a lock.
/// `hash` (or 0) takes the plaintext. Returns the length after padding or
/// unpadding.
fn stream(key: u64, hash: u64, last: bool, dir: Dir, data: u64, len: usize, block: usize) -> Result<usize, u32> {
    let encrypt = dir == Dir::Encrypt;
    let padded = last && block != 0;
    // Room for a piece and, when encrypting, the padding after it.
    let mut buf = [0u8; PIECE + keys::MAX_BLOCK];
    let (mut at, mut result) = (0, len);
    loop {
        let n = (len - at).min(PIECE);
        let end = at + n == len;
        let mut total = n;
        ptr::read_bytes_into(GuestPtr::new(data + at as u64), &mut buf[..n]);
        if encrypt {
            if hash != 0 {
                hashes(|t| t.update(hash, &buf[..n]))?;
            }
            if end && padded {
                total = (n / block + 1) * block;
                keys::pad(&mut buf[total - block..total], n % block);
                result = at + total;
            }
        }
        session(key, |s| s.run(dir, &mut buf[..total]))?;
        let mut plain = total;
        let mut bad = None;
        if !encrypt && end && padded {
            match keys::unpad(&buf[total - block..total]) {
                Ok(k) => plain = total - block + k,
                Err(e) => bad = Some(e),
            }
            result = at + plain;
        }
        ptr::write_bytes(GuestPtr::new(data + at as u64), &buf[..total]);
        if let Some(e) = bad {
            let _ = session(key, |s| {
                s.reset();
                Ok(())
            });
            return Err(e);
        }
        if !encrypt && hash != 0 {
            hashes(|t| t.update(hash, &buf[..plain]))?;
        }
        at += n;
        if end {
            break;
        }
    }
    if last {
        session(key, |s| {
            s.reset();
            Ok(())
        })?;
    }
    Ok(result)
}

const CRYPT_OAEP: u32 = 0x40;
const CRYPT_DECRYPT_RSA_NO_PADDING_CHECK: u32 = 0x20;

/// Check the hash an encryption call feeds.
fn check_hash(h: u64) -> Result<(), u32> {
    if h == 0 { Ok(()) } else { hashes(|t| t.check_data(h, 0)) }
}

/// `BOOL CryptEncrypt(HCRYPTKEY hKey, HCRYPTHASH hHash, BOOL Final, DWORD
/// dwFlags, BYTE *pbData, DWORD *pdwDataLen, DWORD dwBufLen)` (Learn): in
/// place; without a buffer, the size it needs.
#[unsafe(no_mangle)]
pub extern "system" fn CryptEncrypt(key: Ptr, hash: Ptr, last: u32, flags: u32, data: Ptr, len: Ptr, size: u32) -> u32 {
    let (key, hash) = (nt_types::wide(key), nt_types::wide(hash));
    let (data, len) = (nt_types::wide(data), nt_types::wide(len));
    done((|| {
        let what = what(key, keys::PERM_ENCRYPT)?;
        need(len)?;
        if flags & !CRYPT_OAEP != 0 {
            return Err(capi::NTE_BAD_FLAGS);
        }
        let n = read_u32(len) as usize;
        check_hash(hash)?;
        match what {
            What::Session { perms_ok: false, .. } | What::Rsa { perms_ok: false, .. } => Err(capi::NTE_PERM),
            What::Session { block, .. } => {
                if block != 0 && last == 0 && !n.is_multiple_of(block) {
                    return Err(capi::NTE_BAD_DATA);
                }
                let out = match keys::padded_len(n as u32, block as u32) {
                    _ if last == 0 => n as u32,
                    Ok(v) => v,
                    // The size alone is answered, wrapped round: the call
                    // succeeds (native run 52106714478); the size is inferred.
                    Err(_) if data == 0 => 0,
                    Err(e) => return Err(e),
                };
                if data == 0 || size < out {
                    write_u32(len, out);
                    return if data == 0 { Ok(()) } else { Err(capi::ERROR_MORE_DATA) };
                }
                let r = stream(key, hash, last != 0, Dir::Encrypt, data, n, block)?;
                write_u32(len, r as u32);
                Ok(())
            }
            What::Rsa { alg, .. } if alg != keys::CALG_RSA_KEYX => Err(capi::NTE_BAD_KEY),
            What::Rsa { blob, bits, .. } => {
                let k = bits / 8;
                if data == 0 || size < k {
                    write_u32(len, k);
                    return if data == 0 { Ok(()) } else { Err(capi::ERROR_MORE_DATA) };
                }
                if n > k as usize {
                    return Err(capi::NTE_BAD_LEN);
                }
                let mut plain = engine::secret(n).ok_or(capi::NTE_NO_MEMORY)?;
                ptr::read_bytes_into(GuestPtr::new(data), &mut plain);
                let pad = if flags & CRYPT_OAEP != 0 { Pad::Oaep } else { Pad::Pkcs1 };
                let c = engine::encrypt(&blob, pad, &plain)?;
                if hash != 0 {
                    hashes(|t| t.update(hash, &plain))?;
                }
                ptr::write_bytes(GuestPtr::new(data), &c);
                write_u32(len, k);
                Ok(())
            }
        }
    })())
}

/// `BOOL CryptDecrypt(HCRYPTKEY hKey, HCRYPTHASH hHash, BOOL Final, DWORD
/// dwFlags, BYTE *pbData, DWORD *pdwDataLen)` (Learn): in place, the length
/// that of the plaintext.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDecrypt(key: Ptr, hash: Ptr, last: u32, flags: u32, data: Ptr, len: Ptr) -> u32 {
    let (key, hash) = (nt_types::wide(key), nt_types::wide(hash));
    let (data, len) = (nt_types::wide(data), nt_types::wide(len));
    done((|| {
        let what = what(key, keys::PERM_DECRYPT)?;
        need(len)?;
        need(data)?;
        let pad = match flags {
            0 => Pad::Pkcs1,
            CRYPT_OAEP => Pad::Oaep,
            CRYPT_DECRYPT_RSA_NO_PADDING_CHECK => Pad::None,
            _ => return Err(capi::NTE_BAD_FLAGS),
        };
        let n = read_u32(len) as usize;
        check_hash(hash)?;
        match what {
            What::Session { perms_ok: false, .. } | What::Rsa { perms_ok: false, .. } => Err(capi::NTE_PERM),
            What::Session { block, .. } => {
                if block != 0 && (!n.is_multiple_of(block) || (n == 0 && last != 0)) {
                    return Err(capi::NTE_BAD_DATA);
                }
                let r = stream(key, hash, last != 0, Dir::Decrypt, data, n, block)?;
                write_u32(len, r as u32);
                Ok(())
            }
            What::Rsa { alg, private, .. } if alg != keys::CALG_RSA_KEYX || !private => Err(capi::NTE_BAD_KEY),
            What::Rsa { blob, bits, .. } => {
                let k = bits as usize / 8;
                if n != k {
                    return Err(capi::NTE_BAD_LEN);
                }
                let mut c = engine::secret(k).ok_or(capi::NTE_NO_MEMORY)?;
                ptr::read_bytes_into(GuestPtr::new(data), &mut c);
                let plain = engine::decrypt(&blob, pad, &c)?;
                if hash != 0 {
                    hashes(|t| t.update(hash, &plain))?;
                }
                ptr::write_bytes(GuestPtr::new(data), &plain);
                write_u32(len, plain.len() as u32);
                Ok(())
            }
        }
    })())
}

/// `BOOL CryptGetKeyParam(HCRYPTKEY hKey, DWORD dwParam, BYTE *pbData, DWORD
/// *pdwDataLen, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetKeyParam(key: Ptr, param: u32, data: Ptr, len: Ptr, flags: u32) -> u32 {
    let len = nt_types::wide(len);
    done((|| {
        let v = with(nt_types::wide(key), |k| {
            if flags != 0 {
                return Err(capi::NTE_BAD_FLAGS);
            }
            match k {
                Kind::Session(s) => s.param(param),
                Kind::Rsa(r) => Ok(KeyValue::dword(match param {
                    keys::KP_ALGID => blob::rsa(&r.blob)?.alg,
                    keys::KP_KEYLEN | keys::KP_BLOCKLEN => r.bits,
                    keys::KP_PERMISSIONS => r.perms,
                    _ => return Err(capi::NTE_BAD_TYPE),
                })),
            }
        })?;
        need(len)?;
        give(nt_types::wide(data), len, v.as_slice()).map(drop)
    })())
}

/// `BOOL CryptSetKeyParam(HCRYPTKEY hKey, DWORD dwParam, const BYTE *pbData,
/// DWORD dwFlags)`: `KP_SALT_EX` takes a `CRYPT_DATA_BLOB`, the others the
/// bytes their parameter has.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetKeyParam(key: Ptr, param: u32, data: Ptr, flags: u32) -> u32 {
    let key = nt_types::wide(key);
    let data = nt_types::wide(data);
    done((|| {
        let n = with(key, |k| {
            if flags != 0 {
                return Err(capi::NTE_BAD_FLAGS);
            }
            match k {
                Kind::Session(_) if param == keys::KP_SALT_EX => Ok(0),
                Kind::Session(s) => s.param_len(param),
                Kind::Rsa(_) => Err(capi::NTE_BAD_TYPE),
            }
        })?;
        need(data)?;
        let mut b = [0u8; keys::MAX_SALT];
        if param == keys::KP_SALT_EX {
            let n = read_u32(data) as usize;
            let dst = b.get_mut(..n).ok_or(capi::NTE_BAD_DATA)?;
            let p = ptr::read_ptr(data + ptr::PTR_BYTES);
            if n != 0 {
                need(p)?;
                ptr::read_bytes_into(GuestPtr::new(p), dst);
            }
            return session(key, |s| s.set_salt(&b[..n]));
        }
        ptr::read_bytes_into(GuestPtr::new(data), &mut b[..n]);
        session(key, |s| s.set_param(param, &b[..n]))
    })())
}

// ---------------------------------------------------------------------------
// Blobs.

/// Encrypt the part of `b` after its header with session key `key` for a
/// `PRIVATEKEYBLOB` (Learn: "everything after the BLOBHEADER is encrypted"),
/// or decrypt it, by the key's settings from the start of a message.
fn wrap_private(key: u64, b: &mut Secret, dir: Dir) -> Result<(), u32> {
    let block = session(key, |s| Ok(s.block()))?;
    // A message of its own: the copy's chain starts again, and the key's is
    // left alone.
    let mut s = session(key, |s| Ok(s.clone()))?;
    s.reset();
    let n = b.len() - blob::HEADER;
    if dir == Dir::Encrypt && block != 0 {
        let total = (n / block + 1) * block;
        b.try_reserve_exact(total - n).map_err(|_| capi::NTE_NO_MEMORY)?;
        b.resize(blob::HEADER + total, 0);
        let at = b.len() - block;
        keys::pad(&mut b[at..], n % block);
    } else if block != 0 && (n == 0 || !n.is_multiple_of(block)) {
        return Err(capi::NTE_BAD_DATA);
    }
    s.run(dir, &mut b[blob::HEADER..])?;
    if dir == Dir::Decrypt && block != 0 {
        let at = b.len() - block;
        let n = at + keys::unpad(&b[at..])?;
        b.truncate(n);
    }
    Ok(())
}

/// The RSA key that opens or wraps a `SIMPLEBLOB`: `key`'s, or with `key` 0
/// the context's exchange pair.
fn exchange(prov: u64, key: u64, private: bool) -> Result<Secret, u32> {
    let (blob, alg, has) = if key == 0 {
        (keyset::pair(prov, AT_KEYEXCHANGE)?.0, keys::CALG_RSA_KEYX, true)
    } else {
        match what(key, keys::PERM_ALL)? {
            What::Rsa { blob, alg, private, .. } => (blob, alg, private),
            What::Session { .. } => return Err(capi::NTE_BAD_KEY),
        }
    };
    if alg != keys::CALG_RSA_KEYX || (private && !has) { Err(capi::NTE_BAD_KEY) } else { Ok(blob) }
}

fn export(key: u64, exp: u64, kind: u32, flags: u32) -> Result<Secret, u32> {
    const CRYPT_OAEP_FLAG: u32 = 0x40;
    let what = what(key, keys::PERM_EXPORT)?;
    if flags & !CRYPT_OAEP_FLAG != 0 || (flags != 0 && kind != SIMPLEBLOB) {
        return Err(capi::NTE_BAD_FLAGS);
    }
    let session_blob = |head: &[u8], body: &[u8]| {
        let mut v = engine::secret(blob::HEADER + 4 + body.len())?;
        v[..blob::HEADER + 4].copy_from_slice(head);
        v[blob::HEADER + 4..].copy_from_slice(body);
        Some(v)
    };
    match (what, kind) {
        (What::Rsa { mut blob, bits, .. }, PUBLICKEYBLOB) => {
            if exp != 0 {
                return Err(capi::NTE_BAD_KEY);
            }
            blob.truncate(blob::public_len(bits));
            blob::make_public(&mut blob);
            Ok(blob)
        }
        (What::Rsa { private: false, .. }, PRIVATEKEYBLOB) => Err(capi::NTE_BAD_KEY),
        (What::Rsa { perms_ok: false, .. }, PRIVATEKEYBLOB)
        | (What::Session { perms_ok: false, .. }, SIMPLEBLOB | PLAINTEXTKEYBLOB) => Err(capi::NTE_BAD_KEY_STATE),
        (What::Rsa { mut blob, .. }, PRIVATEKEYBLOB) => {
            if exp != 0 {
                wrap_private(exp, &mut blob, Dir::Encrypt)?;
            }
            Ok(blob)
        }
        (What::Session { .. }, SIMPLEBLOB) => {
            if exp == 0 {
                return Err(capi::NTE_NO_KEY);
            }
            let with = exchange(0, exp, false)?;
            let alg = session(key, |s| Ok(s.alg()))?;
            let pad = if flags != 0 { Pad::Oaep } else { Pad::Pkcs1 };
            let body = engine::encrypt(&with, pad, &session_bytes(key)?)?;
            let mut head = [0u8; blob::HEADER + 4];
            head[..blob::HEADER].copy_from_slice(&blob::header(SIMPLEBLOB, alg));
            head[blob::HEADER..].copy_from_slice(&keys::CALG_RSA_KEYX.to_le_bytes());
            session_blob(&head, &body).ok_or(capi::NTE_NO_MEMORY)
        }
        (What::Session { .. }, PLAINTEXTKEYBLOB) => {
            if exp != 0 {
                return Err(capi::NTE_BAD_KEY);
            }
            let (alg, body) = (session(key, |s| Ok(s.alg()))?, session_bytes(key)?);
            let mut head = [0u8; blob::HEADER + 4];
            head[..blob::HEADER].copy_from_slice(&blob::header(PLAINTEXTKEYBLOB, alg));
            head[blob::HEADER..].copy_from_slice(&(body.len() as u32).to_le_bytes());
            session_blob(&head, &body).ok_or(capi::NTE_NO_MEMORY)
        }
        // A session key has no blob of a key pair (native run 52106714478 for
        // the public one, D1417).
        (What::Session { .. }, PUBLICKEYBLOB | PRIVATEKEYBLOB) => Err(capi::NTE_BAD_KEY),
        // Another kind of blob than the key's; and OPAQUEKEYBLOB and
        // SYMMETRICWRAPKEYBLOB (`limit capi-blobs`).
        _ => Err(capi::NTE_BAD_TYPE),
    }
}

/// `BOOL CryptExportKey(HCRYPTKEY hKey, HCRYPTKEY hExpKey, DWORD dwBlobType,
/// DWORD dwFlags, BYTE *pbData, DWORD *pdwDataLen)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptExportKey(key: Ptr, exp: Ptr, kind: u32, flags: u32, data: Ptr, len: Ptr) -> u32 {
    let len = nt_types::wide(len);
    done((|| {
        let b = export(nt_types::wide(key), nt_types::wide(exp), kind, flags)?;
        need(len)?;
        give(nt_types::wide(data), len, &b).map(drop)
    })())
}

fn import(prov: u64, data: u64, len: usize, pub_key: u64, flags: u32) -> Result<Kind, u32> {
    const CRYPT_IPSEC_HMAC_KEY: u32 = 0x100;
    let provider = crypt::provider(prov)?;
    let common = flags & !CRYPT_IPSEC_HMAC_KEY & !CRYPT_OAEP;
    crypt::key_flags(prov, common, false)?;
    need(data)?;
    if !(blob::HEADER..=blob::MAX_BLOB).contains(&len) {
        return Err(capi::NTE_BAD_DATA);
    }
    let mut b = engine::secret(len).ok_or(capi::NTE_NO_MEMORY)?;
    ptr::read_bytes_into(GuestPtr::new(data), &mut b);
    let (kind, alg) = blob::parse_header(&b)?;
    let exportable = flags & keys::CRYPT_EXPORTABLE != 0;
    let make = |key: &[u8]| -> Result<Kind, u32> {
        // An HMAC key travels as an RC2 key of any length (Learn).
        if alg == keys::CALG_RC2 && flags & CRYPT_IPSEC_HMAC_KEY != 0 {
            if key.len() > keys::MAX_KEY {
                return Err(capi::NTE_BAD_DATA);
            }
        } else if keys::key_bytes(provider, alg, key.len() as u32 * 8) != Ok(key.len()) {
            return Err(if keys::is_cipher(alg) { capi::NTE_BAD_DATA } else { capi::NTE_BAD_ALGID });
        }
        let mut salt = [0u8; 11];
        crypt::random(&mut salt);
        Ok(Kind::Session(Session::new(provider, alg, key, flags, &salt)?))
    };
    match kind {
        PUBLICKEYBLOB => {
            if pub_key != 0 {
                return Err(capi::NTE_BAD_KEY);
            }
            let n = blob::rsa(&b)?.len;
            b.truncate(n);
            rsa(b, true)
        }
        PRIVATEKEYBLOB => {
            crypt::key_flags(prov, common, true)?;
            if pub_key != 0 {
                wrap_private(pub_key, &mut b, Dir::Decrypt)?;
            }
            let info = blob::rsa(&b)?;
            b.truncate(info.len);
            engine::check_private(&b)?;
            let spec = if info.alg == keys::CALG_RSA_SIGN { AT_SIGNATURE } else { AT_KEYEXCHANGE };
            keyset::set_pair(prov, spec, &b, exportable)?;
            rsa(b, exportable)
        }
        SIMPLEBLOB => {
            let (with, body) = blob::simple(&b)?;
            if with != keys::CALG_RSA_KEYX {
                return Err(capi::NTE_BAD_ALGID);
            }
            let wrap = exchange(prov, pub_key, true)?;
            let n = blob::rsa(&wrap)?.bits as usize / 8;
            let body = body.get(..n).ok_or(capi::NTE_BAD_DATA)?;
            let pad = if flags & CRYPT_OAEP != 0 { Pad::Oaep } else { Pad::Pkcs1 };
            make(&engine::decrypt(&wrap, pad, body)?)
        }
        PLAINTEXTKEYBLOB => make(blob::plaintext(&b)?),
        _ => Err(capi::NTE_BAD_TYPE),
    }
}

/// `BOOL CryptImportKey(HCRYPTPROV hProv, const BYTE *pbData, DWORD
/// dwDataLen, HCRYPTKEY hPubKey, DWORD dwFlags, HCRYPTKEY *phKey)`: a
/// private key becomes the context's pair (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CryptImportKey(prov: Ptr, data: Ptr, len: u32, pub_key: Ptr, flags: u32, out: Ptr) -> u32 {
    let prov = nt_types::wide(prov);
    let out = nt_types::wide(out);
    done((|| {
        need(out)?;
        let kind = import(prov, nt_types::wide(data), len as usize, nt_types::wide(pub_key), flags)?;
        write_ptr(out, add(prov, kind)?);
        Ok(())
    })())
}

// ---------------------------------------------------------------------------
// Signatures.

/// `CRYPT_X931_FORMAT` and `CRYPT_TYPE2_FORMAT` are `ERROR_NOT_SUPPORTED`
/// (`limit capi-sign-formats`; Learn: the second "is not used").
fn formats(flags: u32) -> Result<bool, u32> {
    if flags & !capi::CRYPT_NOHASHOID != 0 {
        return Err(capi::ERROR_NOT_SUPPORTED);
    }
    Ok(flags & capi::CRYPT_NOHASHOID == 0)
}

/// `BOOL CryptSignHashW(HCRYPTHASH hHash, DWORD dwKeySpec, LPCWSTR
/// szDescription, DWORD dwFlags, BYTE *pbSignature, DWORD *pdwSigLen)`: a
/// PKCS #1 v1.5 signature of the hash, which it finishes, by the context's
/// key pair, `NTE_BAD_KEYSET` without one (native run 52106714478, D1417).
/// `szDescription` is ignored: Learn says it is no longer used.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSignHashW(h: Ptr, spec: u32, _description: Ptr, flags: u32, sig: Ptr, len: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let len = nt_types::wide(len);
    done((|| {
        let ctx = hashes(|t| t.context(h))?;
        capi::sign_args(spec, flags)?;
        let none = |e| if e == capi::NTE_NO_KEY { capi::NTE_BAD_KEYSET } else { e };
        let (key, _) = keyset::pair(ctx, spec).map_err(none)?;
        need(len)?;
        let oid = formats(flags)?;
        let n = blob::rsa(&key)?.bits / 8;
        let sig = nt_types::wide(sig);
        if sig == 0 || read_u32(len) < n {
            write_u32(len, n);
            return if sig == 0 { Ok(()) } else { Err(capi::ERROR_MORE_DATA) };
        }
        let (alg, _, v) = hashes(|t| t.value(h))?;
        let s = engine::sign(&key, alg, oid, &v.bytes[..v.len])?;
        ptr::write_bytes(GuestPtr::new(sig), &s);
        write_u32(len, n);
        Ok(())
    })())
}

/// `BOOL CryptSignHashA(...)`: the description is the only string.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSignHashA(h: Ptr, spec: u32, description: Ptr, flags: u32, sig: Ptr, len: Ptr) -> u32 {
    CryptSignHashW(h, spec, description, flags, sig, len)
}

/// `BOOL CryptVerifySignatureW(HCRYPTHASH hHash, const BYTE *pbSignature,
/// DWORD dwSigLen, HCRYPTKEY hPubKey, LPCWSTR szDescription, DWORD
/// dwFlags)`: `NTE_BAD_SIGNATURE` when it is not the hash's.
#[unsafe(no_mangle)]
pub extern "system" fn CryptVerifySignatureW(
    h: Ptr,
    sig: Ptr,
    len: u32,
    key: Ptr,
    _description: Ptr,
    flags: u32,
) -> u32 {
    let h = nt_types::wide(h);
    let sig = nt_types::wide(sig);
    done((|| {
        hashes(|t| t.context(h))?;
        capi::sign_args(AT_SIGNATURE, flags)?;
        let What::Rsa { blob, bits, .. } = what(nt_types::wide(key), keys::PERM_ALL)? else {
            return Err(capi::NTE_BAD_KEY);
        };
        need(sig)?;
        let oid = formats(flags)?;
        if len != bits / 8 {
            return Err(capi::NTE_BAD_SIGNATURE);
        }
        let mut s = engine::secret(len as usize).ok_or(capi::NTE_NO_MEMORY)?;
        ptr::read_bytes_into(GuestPtr::new(sig), &mut s);
        let (alg, _, v) = hashes(|t| t.value(h))?;
        engine::verify(&blob, alg, oid, &v.bytes[..v.len], &s)
    })())
}

/// `BOOL CryptVerifySignatureA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptVerifySignatureA(
    h: Ptr,
    sig: Ptr,
    len: u32,
    key: Ptr,
    description: Ptr,
    flags: u32,
) -> u32 {
    CryptVerifySignatureW(h, sig, len, key, description, flags)
}
