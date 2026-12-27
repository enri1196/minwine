//! The CryptoAPI's keys and signatures (M11, D1309): session keys worked
//! here with `cng::capi::keys`, RSA keys kept as `PRIVATEKEYBLOB`s and
//! `PUBLICKEYBLOB`s that `engine.rs` gives to bcrypt.dll.

use alloc::boxed::Box;
use core::cell::Cell;

use cng::capi::blob::{self, PLAINTEXTKEYBLOB, PRIVATEKEYBLOB, PUBLICKEYBLOB, SIMPLEBLOB};
use cng::capi::keys::{self, Dir, KeyValue, Session};
use cng::capi::{self, AT_KEYEXCHANGE, AT_SIGNATURE};
use guest_common::handles::HandleTable;

use crate::crypt::{self, give, need};
use crate::engine::{self, Pad, Secret};
use crate::error::{self, Win32, done, fail};
use crate::handle::{HCryptHash, HCryptKey, HCryptProv, Id};
use crate::imports::SecretHeap;
use crate::keyset;
use crate::ptr::{self, GuestPtr, GuestSlice};

/// A result of `cng::capi`, whose errors are numbers.
fn ok<T>(r: Result<T, u32>) -> Result<T, Win32> {
    r.map_err(Win32)
}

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

/// A context, and which of those that had its number: a key ends with its
/// own.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Context {
    prov: HCryptProv,
    /// `Contexts::stamp` of `prov`.
    stamp: u32,
}

impl Context {
    fn of(prov: HCryptProv) -> Option<Context> {
        crypt::contexts(|c| c.stamp(prov.wide())).map(|stamp| Context { prov, stamp })
    }

    fn live(self) -> bool {
        Context::of(self.prov) == Some(self)
    }
}

struct Key {
    /// See [`Live`].
    id: Id,
    context: Context,
    kind: Kind,
}

type Owner = Box<Key, SecretHeap>;

/// The process's keys; a handle is the key's address. Taken after the
/// contexts' lock when both are held.
static KEYS: HandleTable<Owner, 1024, HCryptKey> = HandleTable::new();

/// The error for a handle that is no key: `ERROR_INVALID_PARAMETER` for a
/// destroyed one (native run 52106714478, D1417), `NTE_BAD_KEY` for none.
fn no_key(h: HCryptKey) -> Win32 {
    if h.is_null() { error::NTE_BAD_KEY } else { Win32::INVALID_PARAMETER }
}

/// The context of key `h`, live or gone.
fn context(h: HCryptKey) -> Result<Context, Win32> {
    KEYS.lock().get(h).map(|k| k.context).ok_or(no_key(h))
}

/// Run `f` on live key `h` (no wait, no memory, not the program's either):
/// [`no_key`] for no key, `ERROR_INVALID_PARAMETER` when its context is gone
/// (the same run).
fn with<R>(h: HCryptKey, f: impl FnOnce(&mut Kind) -> Result<R, Win32>) -> Result<R, Win32> {
    with_key(h, |k| f(&mut k.kind))
}

fn with_key<R>(h: HCryptKey, f: impl FnOnce(&mut Key) -> Result<R, Win32>) -> Result<R, Win32> {
    let context = context(h)?;
    if !context.live() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let mut keys = KEYS.lock();
    // Another thread may have destroyed it meanwhile, and a new key be at its
    // address.
    let key = keys.get(h).filter(|k| k.context == context).ok_or(no_key(h))?;
    f(key)
}

fn add(prov: HCryptProv, kind: Kind) -> Result<HCryptKey, Win32> {
    let context = Context::of(prov).ok_or(error::NTE_BAD_UID)?;
    insert(context, kind)
}

/// The handle of a new key. A full table first loses the keys of released contexts,
/// the one released longest ago first, which the program should have
/// destroyed (Learn, `CryptReleaseContext`).
fn insert(context: Context, kind: Kind) -> Result<HCryptKey, Win32> {
    let key = Key { id: Id::next(), context, kind };
    let mut b = guest_common::try_box!(key, SecretHeap::new()).map_err(|_| error::NTE_NO_MEMORY)?;
    loop {
        b = match KEYS.insert(b) {
            Ok(h) => return Ok(h),
            Err(b) => b,
        };
        let gone = |c: &capi::Contexts, k: Context| c.stamp(k.prov.wide()) != Some(k.stamp);
        let dead = crypt::contexts(|c| KEYS.remove_least(|k| gone(c, k.context).then_some(k.context.stamp)));
        drop(dead.ok_or(error::NTE_NO_MEMORY)?);
    }
}

fn rsa(blob: Secret, exportable: bool) -> Result<Kind, Win32> {
    let info = ok(blob::rsa(&blob))?;
    let perms = keys::PERM_ALL | if exportable || !info.private { keys::PERM_EXPORT } else { 0 };
    Ok(Kind::Rsa(Rsa { blob, bits: info.bits, private: info.private, perms }))
}

/// A copy of what key `h` is, and the context of that key: both of one look, as
/// another key may have the handle at the next.
fn copied(h: HCryptKey) -> Result<(Context, Kind), Win32> {
    let other = Cell::new(None);
    // A session key has no blob: it is `other`, and the copy is empty.
    let blob = engine::copy_held(|copy| {
        with_key(h, |k| {
            match &k.kind {
                Kind::Session(s) => {
                    other.set(Some((k.context, Kind::Session(s.clone()))));
                    copy(&[]);
                }
                Kind::Rsa(r) => {
                    let empty = Secret::new_in(SecretHeap::new());
                    other.set(Some((k.context, Kind::Rsa(Rsa { blob: empty, ..*r }))));
                    copy(&r.blob);
                }
            }
            Ok(())
        })
    })?;
    match other.take().ok_or(no_key(h))? {
        (context, Kind::Rsa(r)) => Ok((context, Kind::Rsa(Rsa { blob, ..r }))),
        session => Ok(session),
    }
}

/// What a call needs of a key, taken out of the table.
enum What {
    Session { live: Live, block: usize, perms_ok: bool },
    Rsa { blob: Secret, alg: u32, bits: u32, private: bool, perms_ok: bool },
}

fn what(h: HCryptKey, perm: u32) -> Result<What, Win32> {
    let session = with_key(h, |k| {
        let live = Live { key: h, id: k.id };
        Ok(match &k.kind {
            Kind::Session(s) => Some(What::Session { live, block: s.block(), perms_ok: s.permits(perm) }),
            Kind::Rsa(_) => None,
        })
    })?;
    if let Some(session) = session {
        return Ok(session);
    }
    match copied(h)?.1 {
        // Another key by now.
        Kind::Session(_) => Err(no_key(h)),
        Kind::Rsa(r) => Ok(What::Rsa {
            alg: ok(blob::rsa(&r.blob))?.alg,
            blob: r.blob,
            bits: r.bits,
            private: r.private,
            perms_ok: r.perms & perm != 0,
        }),
    }
}

fn session<R>(h: HCryptKey, f: impl FnOnce(&mut Session) -> Result<R, Win32>) -> Result<R, Win32> {
    with(h, |k| match k {
        Kind::Session(s) => f(s),
        Kind::Rsa(_) => Err(error::NTE_BAD_KEY),
    })
}

/// The session key that a call found behind its handle. A handle is an address,
/// and a new key can have it as soon as this one is destroyed: a call that looks
/// at the key again must not take that one for it, with another block, other
/// rights or another algorithm (D1421). It fails as for a destroyed key.
#[derive(Clone, Copy)]
struct Live {
    key: HCryptKey,
    id: Id,
}

impl Live {
    fn of(key: HCryptKey) -> Result<Live, Win32> {
        with_key(key, |k| match k.kind {
            Kind::Session(_) => Ok(Live { key, id: k.id }),
            Kind::Rsa(_) => Err(error::NTE_BAD_KEY),
        })
    }

    fn session<R>(self, f: impl FnOnce(&mut Session) -> Result<R, Win32>) -> Result<R, Win32> {
        with_key(self.key, |k| match &mut k.kind {
            Kind::Session(s) if k.id == self.id => f(s),
            _ => Err(no_key(self.key)),
        })
    }

    fn bytes(self) -> Result<Secret, Win32> {
        engine::copy_held(|copy| {
            self.session(|s| {
                copy(s.key());
                Ok(())
            })
        })
    }

    /// Start its messages again.
    fn reset(self) -> Result<(), Win32> {
        self.session(|s| {
            s.reset();
            Ok(())
        })
    }
}

/// Is `h` a live session key?
pub fn is_session(h: HCryptKey) -> bool {
    session(h, |_| Ok(())).is_ok()
}

/// A session key's bytes.
pub fn session_bytes(h: HCryptKey) -> Result<Secret, Win32> {
    Live::of(h)?.bytes()
}

/// The bytes HMAC takes from a key: its own, then its salt (a zero salt
/// changes nothing, as HMAC pads with zeros; inferred).
pub fn session_material(h: HCryptKey) -> Result<Secret, Win32> {
    let live = Live::of(h)?;
    let mut v = live.bytes()?;
    let salt = live.session(|s| ok(s.param(keys::KP_SALT)))?;
    v.try_reserve_exact(salt.as_slice().len()).map_err(|_| error::NTE_NO_MEMORY)?;
    v.extend_from_slice(salt.as_slice());
    Ok(v)
}

/// `BOOL CryptGenKey(HCRYPTPROV hProv, ALG_ID Algid, DWORD dwFlags,
/// HCRYPTKEY *phKey)`: a session key, or an RSA key pair that becomes the
/// context's (`AT_KEYEXCHANGE`, `AT_SIGNATURE`, or its algorithm).
#[unsafe(no_mangle)]
pub extern "system" fn CryptGenKey(prov: HCryptProv, alg: u32, flags: u32, out: GuestPtr<HCryptKey>) -> u32 {
    done(generate(prov, alg, flags, out))
}

fn generate(prov: HCryptProv, alg: u32, flags: u32, out: GuestPtr<HCryptKey>) -> Result<(), Win32> {
    let provider = crypt::provider(prov)?;
    need(out)?;
    let pair = matches!(alg, AT_KEYEXCHANGE | AT_SIGNATURE | keys::CALG_RSA_KEYX | keys::CALG_RSA_SIGN);
    crypt::key_flags(prov, flags, pair)?;
    let spec = match alg {
        AT_KEYEXCHANGE | keys::CALG_RSA_KEYX => AT_KEYEXCHANGE,
        AT_SIGNATURE | keys::CALG_RSA_SIGN => AT_SIGNATURE,
        _ => {
            let s = ok(Session::generate(provider, alg, flags, crypt::random))?;
            out.write(add(prov, Kind::Session(s))?);
            return Ok(());
        }
    };
    let alg = rsa_alg(spec);
    let blob = engine::generate(ok(keys::rsa_bits(provider, alg, flags >> 16))?, alg)?;
    let exportable = flags & (keys::CRYPT_EXPORTABLE | keys::CRYPT_ARCHIVABLE) != 0;
    keyset::set_pair(prov, spec, &blob, exportable)?;
    out.write(add(prov, rsa(blob, exportable)?)?);
    Ok(())
}

fn rsa_alg(spec: u32) -> u32 {
    if spec == AT_SIGNATURE { keys::CALG_RSA_SIGN } else { keys::CALG_RSA_KEYX }
}

/// `BOOL CryptGetUserKey(HCRYPTPROV hProv, DWORD dwKeySpec, HCRYPTKEY
/// *phUserKey)`: the context's key pair; `NTE_NO_KEY` when it has none, or
/// for a key spec that is neither (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetUserKey(prov: HCryptProv, spec: u32, out: GuestPtr<HCryptKey>) -> u32 {
    done(user_key(prov, spec, out))
}

fn user_key(prov: HCryptProv, spec: u32, out: GuestPtr<HCryptKey>) -> Result<(), Win32> {
    crypt::provider(prov)?;
    need(out)?;
    if !matches!(spec, AT_KEYEXCHANGE | AT_SIGNATURE) {
        return Err(error::NTE_NO_KEY);
    }
    let (blob, exportable) = keyset::pair(prov, spec)?;
    out.write(add(prov, rsa(blob, exportable)?)?);
    Ok(())
}

/// `BOOL CryptDeriveKey(HCRYPTPROV hProv, ALG_ID Algid, HCRYPTHASH
/// hBaseData, DWORD dwFlags, HCRYPTKEY *phKey)`: a session key from a hash,
/// which it finishes.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDeriveKey(
    prov: HCryptProv,
    alg: u32,
    hash: HCryptHash,
    flags: u32,
    out: GuestPtr<HCryptKey>,
) -> u32 {
    done(derive(prov, alg, hash, flags, out))
}

fn derive(prov: HCryptProv, alg: u32, hash: HCryptHash, flags: u32, out: GuestPtr<HCryptKey>) -> Result<(), Win32> {
    let provider = crypt::provider(prov)?;
    need(out)?;
    crypt::key_flags(prov, flags, false)?;
    ok(keys::key_bytes(provider, alg, flags >> 16))?;
    let (hash_alg, v) = crypt::value(hash)?;
    let s = ok(Session::derive(provider, alg, flags, hash_alg, &v.bytes[..v.len]))?;
    out.write(add(prov, Kind::Session(s))?);
    Ok(())
}

/// `BOOL CryptDuplicateKey(HCRYPTKEY hKey, DWORD *pdwReserved, DWORD
/// dwFlags, HCRYPTKEY *phKey)`: the key and its state.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDuplicateKey(
    key: HCryptKey,
    reserved: GuestPtr<u32>,
    flags: u32,
    out: GuestPtr<HCryptKey>,
) -> u32 {
    if !reserved.is_null() || flags != 0 || out.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    // The copy ends with the key's context, not with the next one in its
    // slot.
    let copy = copied(key).and_then(|(context, kind)| insert(context, kind));
    done(copy.map(|h| out.write(h)))
}

/// `BOOL CryptDestroyKey(HCRYPTKEY hKey)`: the handle, not the container's
/// pair. A key of a released context is freed too.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDestroyKey(key: HCryptKey) -> u32 {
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

/// Encrypt or decrypt the program's `data` in place with session key `key`, in
/// pieces: it is copied, never touched under a lock. `hash` (or NULL) takes
/// the plaintext. Returns the length after padding or unpadding.
fn stream(
    key: Live,
    hash: HCryptHash,
    last: bool,
    dir: Dir,
    data: GuestSlice<u8>,
    block: usize,
) -> Result<usize, Win32> {
    let (data, len) = (data.ptr(), data.len());
    let encrypt = dir == Dir::Encrypt;
    let padded = last && block != 0;
    // Room for a piece and, when encrypting, the padding after it.
    let mut buf = [0u8; PIECE + keys::MAX_BLOCK];
    let (mut at, mut result) = (0, len);
    loop {
        let n = (len - at).min(PIECE);
        let end = at + n == len;
        let mut total = n;
        ptr::read_bytes_into(data.add(at), &mut buf[..n]);
        if encrypt {
            if !hash.is_null() {
                crypt::update(hash, &buf[..n])?;
            }
            if end && padded {
                total = (n / block + 1) * block;
                keys::pad(&mut buf[total - block..total], n % block);
                result = at + total;
            }
        }
        key.session(|s| ok(s.run(dir, &mut buf[..total])))?;
        let mut plain = total;
        let mut bad = None;
        if !encrypt && end && padded {
            match keys::unpad(&buf[total - block..total]) {
                Ok(k) => plain = total - block + k,
                Err(e) => bad = Some(Win32(e)),
            }
            result = at + plain;
        }
        ptr::write_bytes(data.add(at), &buf[..total]);
        if let Some(e) = bad {
            let _ = key.reset();
            return Err(e);
        }
        if !encrypt && !hash.is_null() {
            crypt::update(hash, &buf[..plain])?;
        }
        at += n;
        if end {
            break;
        }
    }
    if last {
        key.reset()?;
    }
    Ok(result)
}

const CRYPT_OAEP: u32 = 0x40;
const CRYPT_DECRYPT_RSA_NO_PADDING_CHECK: u32 = 0x20;

/// Check the hash an encryption call feeds.
fn check_hash(h: HCryptHash) -> Result<(), Win32> {
    if h.is_null() { Ok(()) } else { crypt::check(h, 0) }
}

/// `BOOL CryptEncrypt(HCRYPTKEY hKey, HCRYPTHASH hHash, BOOL Final, DWORD
/// dwFlags, BYTE *pbData, DWORD *pdwDataLen, DWORD dwBufLen)` (Learn): in
/// place; without a buffer, the size it needs.
#[unsafe(no_mangle)]
pub extern "system" fn CryptEncrypt(
    key: HCryptKey,
    hash: HCryptHash,
    last: u32,
    flags: u32,
    data: GuestPtr<u8>,
    len: GuestPtr<u32>,
    size: u32,
) -> u32 {
    done(encrypt(key, hash, last != 0, flags, data, len, size))
}

fn encrypt(
    key: HCryptKey,
    hash: HCryptHash,
    last: bool,
    flags: u32,
    data: GuestPtr<u8>,
    len: GuestPtr<u32>,
    size: u32,
) -> Result<(), Win32> {
    let what = what(key, keys::PERM_ENCRYPT)?;
    need(len)?;
    if flags & !CRYPT_OAEP != 0 {
        return Err(error::NTE_BAD_FLAGS);
    }
    let n = len.read() as usize;
    check_hash(hash)?;
    // Too small a buffer, or none: the size that it needs.
    let short = |out: u32| {
        len.write(out);
        if data.is_null() { Ok(()) } else { Err(Win32::MORE_DATA) }
    };
    match what {
        What::Session { perms_ok: false, .. } | What::Rsa { perms_ok: false, .. } => Err(error::NTE_PERM),
        What::Session { live, block, .. } => {
            if block != 0 && !last && !n.is_multiple_of(block) {
                return Err(error::NTE_BAD_DATA);
            }
            let out = match keys::padded_len(n as u32, block as u32) {
                _ if !last => n as u32,
                Ok(v) => v,
                // The size alone is answered, wrapped round: the call
                // succeeds (native run 52106714478) with 0 (native run
                // 52146788941, D1421).
                Err(_) if data.is_null() => 0,
                Err(e) => return Err(Win32(e)),
            };
            if data.is_null() || size < out {
                return short(out);
            }
            let r = stream(live, hash, last, Dir::Encrypt, GuestSlice::new(data, n), block)?;
            len.write(r as u32);
            Ok(())
        }
        What::Rsa { alg, .. } if alg != keys::CALG_RSA_KEYX => Err(error::NTE_BAD_KEY),
        What::Rsa { blob, bits, .. } => {
            let k = bits / 8;
            if data.is_null() || size < k {
                return short(k);
            }
            if n > k as usize {
                return Err(error::NTE_BAD_LEN);
            }
            let mut plain = engine::secret(n).ok_or(error::NTE_NO_MEMORY)?;
            ptr::read_bytes_into(data, &mut plain);
            let pad = if flags & CRYPT_OAEP != 0 { Pad::Oaep } else { Pad::Pkcs1 };
            let c = engine::encrypt(&blob, pad, &plain)?;
            if !hash.is_null() {
                crypt::update(hash, &plain)?;
            }
            ptr::write_bytes(data, &c);
            len.write(k);
            Ok(())
        }
    }
}

/// `BOOL CryptDecrypt(HCRYPTKEY hKey, HCRYPTHASH hHash, BOOL Final, DWORD
/// dwFlags, BYTE *pbData, DWORD *pdwDataLen)` (Learn): in place, the length
/// that of the plaintext.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDecrypt(
    key: HCryptKey,
    hash: HCryptHash,
    last: u32,
    flags: u32,
    data: GuestPtr<u8>,
    len: GuestPtr<u32>,
) -> u32 {
    done(decrypt(key, hash, last != 0, flags, data, len))
}

fn decrypt(
    key: HCryptKey,
    hash: HCryptHash,
    last: bool,
    flags: u32,
    data: GuestPtr<u8>,
    len: GuestPtr<u32>,
) -> Result<(), Win32> {
    let what = what(key, keys::PERM_DECRYPT)?;
    need(len)?;
    need(data)?;
    let pad = match flags {
        0 => Pad::Pkcs1,
        CRYPT_OAEP => Pad::Oaep,
        CRYPT_DECRYPT_RSA_NO_PADDING_CHECK => Pad::None,
        _ => return Err(error::NTE_BAD_FLAGS),
    };
    let n = len.read() as usize;
    check_hash(hash)?;
    match what {
        What::Session { perms_ok: false, .. } | What::Rsa { perms_ok: false, .. } => Err(error::NTE_PERM),
        What::Session { live, block, .. } => {
            if block != 0 && (!n.is_multiple_of(block) || (n == 0 && last)) {
                return Err(error::NTE_BAD_DATA);
            }
            let r = stream(live, hash, last, Dir::Decrypt, GuestSlice::new(data, n), block)?;
            len.write(r as u32);
            Ok(())
        }
        What::Rsa { alg, private, .. } if alg != keys::CALG_RSA_KEYX || !private => Err(error::NTE_BAD_KEY),
        What::Rsa { blob, bits, .. } => {
            let k = bits as usize / 8;
            if n != k {
                return Err(error::NTE_BAD_LEN);
            }
            let mut c = engine::secret(k).ok_or(error::NTE_NO_MEMORY)?;
            ptr::read_bytes_into(data, &mut c);
            let plain = engine::decrypt(&blob, pad, &c)?;
            if !hash.is_null() {
                crypt::update(hash, &plain)?;
            }
            ptr::write_bytes(data, &plain);
            len.write(plain.len() as u32);
            Ok(())
        }
    }
}

/// `BOOL CryptGetKeyParam(HCRYPTKEY hKey, DWORD dwParam, BYTE *pbData, DWORD
/// *pdwDataLen, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetKeyParam(
    key: HCryptKey,
    param: u32,
    data: GuestPtr<u8>,
    len: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    let value = with(key, |k| {
        if flags != 0 {
            return Err(error::NTE_BAD_FLAGS);
        }
        match k {
            Kind::Session(s) => ok(s.param(param)),
            Kind::Rsa(r) => Ok(KeyValue::dword(match param {
                keys::KP_ALGID => ok(blob::rsa(&r.blob))?.alg,
                keys::KP_KEYLEN | keys::KP_BLOCKLEN => r.bits,
                keys::KP_PERMISSIONS => r.perms,
                _ => return Err(error::NTE_BAD_TYPE),
            })),
        }
    });
    done(value.and_then(|v| {
        need(len)?;
        give(data, len, v.as_slice()).map(drop)
    }))
}

/// `BOOL CryptSetKeyParam(HCRYPTKEY hKey, DWORD dwParam, const BYTE *pbData,
/// DWORD dwFlags)`: `KP_SALT_EX` takes a `CRYPT_DATA_BLOB`, the others the
/// bytes their parameter has.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetKeyParam(key: HCryptKey, param: u32, data: GuestPtr<u8>, flags: u32) -> u32 {
    done(set_param(key, param, data, flags))
}

fn set_param(key: HCryptKey, param: u32, data: GuestPtr<u8>, flags: u32) -> Result<(), Win32> {
    let (live, n) = with_key(key, |k| {
        if flags != 0 {
            return Err(error::NTE_BAD_FLAGS);
        }
        let n = match &k.kind {
            Kind::Session(_) if param == keys::KP_SALT_EX => 0,
            Kind::Session(s) => ok(s.param_len(param))?,
            Kind::Rsa(_) => return Err(error::NTE_BAD_TYPE),
        };
        Ok((Live { key, id: k.id }, n))
    })?;
    need(data)?;
    let mut b = [0u8; keys::MAX_SALT];
    if param == keys::KP_SALT_EX {
        let salt = data.cast::<ptr::DataBlob>().read();
        let dst = b.get_mut(..salt.len as usize).ok_or(error::NTE_BAD_DATA)?;
        if !dst.is_empty() {
            need(salt.data)?;
            ptr::read_bytes_into(salt.data, dst);
        }
        return live.session(|s| ok(s.set_salt(dst)));
    }
    ptr::read_bytes_into(data, &mut b[..n]);
    live.session(|s| ok(s.set_param(param, &b[..n])))
}

// ---------------------------------------------------------------------------
// Blobs.

/// Encrypt the part of `b` after its header with session key `key` for a
/// `PRIVATEKEYBLOB` (Learn: "everything after the BLOBHEADER is encrypted"),
/// or decrypt it, by the key's settings from the start of a message.
fn wrap_private(key: HCryptKey, b: &mut Secret, dir: Dir) -> Result<(), Win32> {
    // A message of its own: the copy's chain starts again, and the key's is
    // left alone.
    let mut s = session(key, |s| Ok(s.clone()))?;
    s.reset();
    let block = s.block();
    let n = b.len() - blob::HEADER;
    if dir == Dir::Encrypt && block != 0 {
        let total = (n / block + 1) * block;
        b.try_reserve_exact(total - n).map_err(|_| error::NTE_NO_MEMORY)?;
        b.resize(blob::HEADER + total, 0);
        let at = b.len() - block;
        keys::pad(&mut b[at..], n % block);
    } else if block != 0 && (n == 0 || !n.is_multiple_of(block)) {
        return Err(error::NTE_BAD_DATA);
    }
    ok(s.run(dir, &mut b[blob::HEADER..]))?;
    if dir == Dir::Decrypt && block != 0 {
        let at = b.len() - block;
        let n = at + ok(keys::unpad(&b[at..]))?;
        b.truncate(n);
    }
    Ok(())
}

/// The RSA key that opens or wraps a `SIMPLEBLOB`: `key`'s, or with `key` NULL
/// the context's exchange pair.
fn exchange(prov: HCryptProv, key: HCryptKey, private: bool) -> Result<Secret, Win32> {
    let (blob, alg, has) = if key.is_null() {
        (keyset::pair(prov, AT_KEYEXCHANGE)?.0, keys::CALG_RSA_KEYX, true)
    } else {
        match what(key, keys::PERM_ALL)? {
            What::Rsa { blob, alg, private, .. } => (blob, alg, private),
            What::Session { .. } => return Err(error::NTE_BAD_KEY),
        }
    };
    if alg != keys::CALG_RSA_KEYX || (private && !has) { Err(error::NTE_BAD_KEY) } else { Ok(blob) }
}

fn export(key: HCryptKey, exp: HCryptKey, kind: u32, flags: u32) -> Result<Secret, Win32> {
    const CRYPT_OAEP_FLAG: u32 = 0x40;
    let what = what(key, keys::PERM_EXPORT)?;
    if flags & !CRYPT_OAEP_FLAG != 0 || (flags != 0 && kind != SIMPLEBLOB) {
        return Err(error::NTE_BAD_FLAGS);
    }
    let session_blob = |head: &[u8], body: &[u8]| {
        let mut v = engine::secret(blob::HEADER + 4 + body.len())?;
        v[..blob::HEADER + 4].copy_from_slice(head);
        v[blob::HEADER + 4..].copy_from_slice(body);
        Some(v)
    };
    match (what, kind) {
        (What::Rsa { mut blob, bits, .. }, PUBLICKEYBLOB) => {
            if !exp.is_null() {
                return Err(error::NTE_BAD_KEY);
            }
            blob.truncate(blob::public_len(bits));
            blob::make_public(&mut blob);
            Ok(blob)
        }
        (What::Rsa { private: false, .. }, PRIVATEKEYBLOB) => Err(error::NTE_BAD_KEY),
        (What::Rsa { perms_ok: false, .. }, PRIVATEKEYBLOB)
        | (What::Session { perms_ok: false, .. }, SIMPLEBLOB | PLAINTEXTKEYBLOB) => Err(error::NTE_BAD_KEY_STATE),
        (What::Rsa { mut blob, .. }, PRIVATEKEYBLOB) => {
            if !exp.is_null() {
                wrap_private(exp, &mut blob, Dir::Encrypt)?;
            }
            Ok(blob)
        }
        (What::Session { live, .. }, SIMPLEBLOB) => {
            if exp.is_null() {
                return Err(error::NTE_NO_KEY);
            }
            let with = exchange(HCryptProv::NULL, exp, false)?;
            let alg = live.session(|s| Ok(s.alg()))?;
            let pad = if flags != 0 { Pad::Oaep } else { Pad::Pkcs1 };
            let body = engine::encrypt(&with, pad, &live.bytes()?)?;
            let mut head = [0u8; blob::HEADER + 4];
            head[..blob::HEADER].copy_from_slice(&blob::header(SIMPLEBLOB, alg));
            head[blob::HEADER..].copy_from_slice(&keys::CALG_RSA_KEYX.to_le_bytes());
            session_blob(&head, &body).ok_or(error::NTE_NO_MEMORY)
        }
        (What::Session { live, .. }, PLAINTEXTKEYBLOB) => {
            if !exp.is_null() {
                return Err(error::NTE_BAD_KEY);
            }
            let (alg, body) = (live.session(|s| Ok(s.alg()))?, live.bytes()?);
            let mut head = [0u8; blob::HEADER + 4];
            head[..blob::HEADER].copy_from_slice(&blob::header(PLAINTEXTKEYBLOB, alg));
            head[blob::HEADER..].copy_from_slice(&(body.len() as u32).to_le_bytes());
            session_blob(&head, &body).ok_or(error::NTE_NO_MEMORY)
        }
        // A session key has no blob of a key pair (native run 52106714478 for
        // the public one, D1417).
        (What::Session { .. }, PUBLICKEYBLOB | PRIVATEKEYBLOB) => Err(error::NTE_BAD_KEY),
        // Another kind of blob than the key's; and OPAQUEKEYBLOB and
        // SYMMETRICWRAPKEYBLOB (`limit capi-blobs`).
        _ => Err(error::NTE_BAD_TYPE),
    }
}

/// `BOOL CryptExportKey(HCRYPTKEY hKey, HCRYPTKEY hExpKey, DWORD dwBlobType,
/// DWORD dwFlags, BYTE *pbData, DWORD *pdwDataLen)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptExportKey(
    key: HCryptKey,
    exp: HCryptKey,
    kind: u32,
    flags: u32,
    data: GuestPtr<u8>,
    len: GuestPtr<u32>,
) -> u32 {
    done(export(key, exp, kind, flags).and_then(|b| {
        need(len)?;
        give(data, len, &b).map(drop)
    }))
}

fn import(prov: HCryptProv, data: GuestSlice<u8>, pub_key: HCryptKey, flags: u32) -> Result<Kind, Win32> {
    const CRYPT_IPSEC_HMAC_KEY: u32 = 0x100;
    let provider = crypt::provider(prov)?;
    let common = flags & !CRYPT_IPSEC_HMAC_KEY & !CRYPT_OAEP;
    crypt::key_flags(prov, common, false)?;
    need(data.ptr())?;
    if !(blob::HEADER..=blob::MAX_BLOB).contains(&data.len()) {
        return Err(error::NTE_BAD_DATA);
    }
    let mut b = engine::secret(data.len()).ok_or(error::NTE_NO_MEMORY)?;
    data.read_into(&mut b);
    let (kind, alg) = ok(blob::parse_header(&b))?;
    let exportable = flags & keys::CRYPT_EXPORTABLE != 0;
    let make = |key: &[u8]| -> Result<Kind, Win32> {
        // An HMAC key travels as an RC2 key of any length (Learn).
        if alg == keys::CALG_RC2 && flags & CRYPT_IPSEC_HMAC_KEY != 0 {
            if key.len() > keys::MAX_KEY {
                return Err(error::NTE_BAD_DATA);
            }
        } else if keys::key_bytes(provider, alg, key.len() as u32 * 8) != Ok(key.len()) {
            return Err(if keys::is_cipher(alg) { error::NTE_BAD_DATA } else { error::NTE_BAD_ALGID });
        }
        let mut salt = [0u8; 11];
        crypt::random(&mut salt);
        Ok(Kind::Session(ok(Session::new(provider, alg, key, flags, &salt))?))
    };
    match kind {
        PUBLICKEYBLOB => {
            if !pub_key.is_null() {
                return Err(error::NTE_BAD_KEY);
            }
            let n = ok(blob::rsa(&b))?.len;
            b.truncate(n);
            rsa(b, true)
        }
        PRIVATEKEYBLOB => {
            crypt::key_flags(prov, common, true)?;
            if !pub_key.is_null() {
                wrap_private(pub_key, &mut b, Dir::Decrypt)?;
            }
            let info = ok(blob::rsa(&b))?;
            b.truncate(info.len);
            engine::check_private(&b)?;
            let spec = if info.alg == keys::CALG_RSA_SIGN { AT_SIGNATURE } else { AT_KEYEXCHANGE };
            keyset::set_pair(prov, spec, &b, exportable)?;
            rsa(b, exportable)
        }
        SIMPLEBLOB => {
            let (with, body) = ok(blob::simple(&b))?;
            if with != keys::CALG_RSA_KEYX {
                return Err(error::NTE_BAD_ALGID);
            }
            let wrap = exchange(prov, pub_key, true)?;
            let n = ok(blob::rsa(&wrap))?.bits as usize / 8;
            let body = body.get(..n).ok_or(error::NTE_BAD_DATA)?;
            let pad = if flags & CRYPT_OAEP != 0 { Pad::Oaep } else { Pad::Pkcs1 };
            make(&engine::decrypt(&wrap, pad, body)?)
        }
        PLAINTEXTKEYBLOB => make(ok(blob::plaintext(&b))?),
        _ => Err(error::NTE_BAD_TYPE),
    }
}

/// `BOOL CryptImportKey(HCRYPTPROV hProv, const BYTE *pbData, DWORD
/// dwDataLen, HCRYPTKEY hPubKey, DWORD dwFlags, HCRYPTKEY *phKey)`: a
/// private key becomes the context's pair (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CryptImportKey(
    prov: HCryptProv,
    data: GuestPtr<u8>,
    len: u32,
    pub_key: HCryptKey,
    flags: u32,
    out: GuestPtr<HCryptKey>,
) -> u32 {
    done(need(out).and_then(|()| {
        let kind = import(prov, GuestSlice::new(data, len as usize), pub_key, flags)?;
        out.write(add(prov, kind)?);
        Ok(())
    }))
}

// ---------------------------------------------------------------------------
// Signatures.

/// `CRYPT_X931_FORMAT` and `CRYPT_TYPE2_FORMAT` are `ERROR_NOT_SUPPORTED`
/// (`limit capi-sign-formats`; Learn: the second "is not used").
fn formats(flags: u32) -> Result<bool, Win32> {
    if flags & !capi::CRYPT_NOHASHOID != 0 {
        return Err(Win32::NOT_SUPPORTED);
    }
    Ok(flags & capi::CRYPT_NOHASHOID == 0)
}

/// `BOOL CryptSignHashW(HCRYPTHASH hHash, DWORD dwKeySpec, LPCWSTR
/// szDescription, DWORD dwFlags, BYTE *pbSignature, DWORD *pdwSigLen)`: a
/// PKCS #1 v1.5 signature of the hash, which it finishes, by the context's
/// key pair, `NTE_BAD_KEYSET` without one (native run 52106714478, D1417).
/// `szDescription` is ignored: Learn says it is no longer used.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSignHashW(
    h: HCryptHash,
    spec: u32,
    _description: GuestPtr<u16>,
    flags: u32,
    sig: GuestPtr<u8>,
    len: GuestPtr<u32>,
) -> u32 {
    done(sign(h, spec, flags, sig, len))
}

/// `BOOL CryptSignHashA(...)`: the description is the only string.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSignHashA(
    h: HCryptHash,
    spec: u32,
    _description: GuestPtr<u8>,
    flags: u32,
    sig: GuestPtr<u8>,
    len: GuestPtr<u32>,
) -> u32 {
    done(sign(h, spec, flags, sig, len))
}

fn sign(h: HCryptHash, spec: u32, flags: u32, sig: GuestPtr<u8>, len: GuestPtr<u32>) -> Result<(), Win32> {
    let prov = crypt::context(h)?;
    ok(capi::sign_args(spec, flags))?;
    let none = |e| if e == error::NTE_NO_KEY { error::NTE_BAD_KEYSET } else { e };
    let (key, _) = keyset::pair(prov, spec).map_err(none)?;
    need(len)?;
    let oid = formats(flags)?;
    let n = ok(blob::rsa(&key))?.bits / 8;
    if sig.is_null() || len.read() < n {
        len.write(n);
        return if sig.is_null() { Ok(()) } else { Err(Win32::MORE_DATA) };
    }
    let (alg, v) = crypt::value(h)?;
    let s = engine::sign(&key, alg, oid, &v.bytes[..v.len])?;
    ptr::write_bytes(sig, &s);
    len.write(n);
    Ok(())
}

/// `BOOL CryptVerifySignatureW(HCRYPTHASH hHash, const BYTE *pbSignature,
/// DWORD dwSigLen, HCRYPTKEY hPubKey, LPCWSTR szDescription, DWORD
/// dwFlags)`: `NTE_BAD_SIGNATURE` when it is not the hash's.
#[unsafe(no_mangle)]
pub extern "system" fn CryptVerifySignatureW(
    h: HCryptHash,
    sig: GuestPtr<u8>,
    len: u32,
    key: HCryptKey,
    _description: GuestPtr<u16>,
    flags: u32,
) -> u32 {
    done(verify(h, GuestSlice::new(sig, len as usize), key, flags))
}

/// `BOOL CryptVerifySignatureA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptVerifySignatureA(
    h: HCryptHash,
    sig: GuestPtr<u8>,
    len: u32,
    key: HCryptKey,
    _description: GuestPtr<u8>,
    flags: u32,
) -> u32 {
    done(verify(h, GuestSlice::new(sig, len as usize), key, flags))
}

fn verify(h: HCryptHash, sig: GuestSlice<u8>, key: HCryptKey, flags: u32) -> Result<(), Win32> {
    crypt::context(h)?;
    ok(capi::sign_args(AT_SIGNATURE, flags))?;
    let What::Rsa { blob, bits, .. } = what(key, keys::PERM_ALL)? else {
        return Err(error::NTE_BAD_KEY);
    };
    need(sig.ptr())?;
    let oid = formats(flags)?;
    if sig.len() != bits as usize / 8 {
        return Err(error::NTE_BAD_SIGNATURE);
    }
    let mut s = engine::secret(sig.len()).ok_or(error::NTE_NO_MEMORY)?;
    sig.read_into(&mut s);
    let (alg, v) = crypt::value(h)?;
    engine::verify(&blob, alg, oid, &v.bytes[..v.len], &s)
}
