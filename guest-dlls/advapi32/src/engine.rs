//! What the CryptoAPI takes from other DLLs, loaded when first needed
//! (M11, D1309): RSA from bcrypt.dll, and the protection of what is stored
//! in the registry from crypt32.dll's `CryptProtectData`.
//!
//! advapi32 imports neither: crypt32 imports advapi32, and Windows' advapi32
//! loads the provider's DLL on demand too. RSA needs an allocator that
//! advapi32 does not have (D682 item 3), so each operation gives bcrypt the
//! key's blob, works, and destroys the key.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use cng::capi::{self, blob};
use nt_types::NtStatus;

use crate::error::{self, Win32};
use crate::handle::{HBcryptAlg, HBcryptKey, HModule, Handle};
use crate::imports::{self as k, LocalBlock, SecretHeap};
use crate::ptr::{self, DataBlob, GuestFn, GuestPtr, GuestSlice, Signature};

/// Bytes of secrets, wiped when dropped.
pub type Secret = Vec<u8, SecretHeap>;

/// `n` zero bytes, or `None` without memory.
pub fn secret(n: usize) -> Option<Secret> {
    let mut v = Vec::new_in(SecretHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

/// A copy of `b`.
pub fn copy(b: &[u8]) -> Option<Secret> {
    let mut v = secret(b.len())?;
    v.copy_from_slice(b);
    Some(v)
}

/// A copy of the bytes that `held` gives its argument, under a lock: no
/// memory is allocated there, as the program may hold the heap's lock and call
/// a function that takes this one (D1421).
pub fn copy_held(held: impl Fn(&mut dyn FnMut(&[u8])) -> Result<(), Win32>) -> Result<Secret, Win32> {
    let mut v = secret(0).ok_or(error::NTE_NO_MEMORY)?;
    loop {
        let (mut len, mut copied) = (0, false);
        held(&mut |b| {
            len = b.len();
            copied = len == v.len();
            if copied {
                v.copy_from_slice(b);
            }
        })?;
        if copied {
            return Ok(v);
        }
        v = secret(len).ok_or(error::NTE_NO_MEMORY)?;
    }
}

/// A DLL of System32, loaded at its first use and kept.
struct Dll {
    name: &'static str,
    module: AtomicU64,
}

static BCRYPT: Dll = Dll { name: "bcrypt.dll\0", module: AtomicU64::new(0) };
static CRYPT32: Dll = Dll { name: "crypt32.dll\0", module: AtomicU64::new(0) };

/// `LOAD_LIBRARY_SEARCH_SYSTEM32`.
const SEARCH_SYSTEM32: u32 = 0x800;

impl Dll {
    /// Its function `name` (NUL-terminated), or `NTE_FAIL`.
    fn export<F: Signature>(&self, name: &'static [u8]) -> Result<GuestFn<F>, Win32> {
        let mut m = HModule::from_wide(self.module.load(Ordering::Acquire));
        if m.is_null() {
            let mut w = [0u16; 16];
            w.iter_mut().zip(self.name.bytes()).for_each(|(w, b)| *w = u16::from(b));
            m = k::LoadLibraryExW(ptr::start_of(&w), Handle::NULL, SEARCH_SYSTEM32);
            self.module.store(m.wide(), Ordering::Release); // raw-address: kept in an atomic
        }
        if m.is_null() {
            return Err(error::NTE_FAIL);
        }
        match k::GetProcAddress(m, ptr::start_of(name)) {
            0 => Err(error::NTE_FAIL),
            f => Ok(GuestFn::new(f)), // raw-address: what GetProcAddress gives
        }
    }
}

/// A constant ASCII string as UTF-16 with its NUL.
fn utf16(s: &str) -> [u16; 20] {
    let mut w = [0u16; 20];
    w.iter_mut().zip(s.bytes()).for_each(|(w, b)| *w = u16::from(b));
    w
}

/// `BCRYPT_RSA_ALG_HANDLE`.
const RSA_ALG: HBcryptAlg = HBcryptAlg::from_wide(0xE1);
/// With RSA's own handle bcrypt makes no key under 512 bits.
const CAPI_RSA: HBcryptAlg = HBcryptAlg::from_wide(cng::pseudo::CAPI_RSA);
const PAD_NONE: u32 = 1;
const PAD_PKCS1: u32 = 2;
const PAD_OAEP: u32 = 4;
/// `STATUS_INVALID_SIGNATURE`.
const INVALID_SIGNATURE: NtStatus = NtStatus(0xC000_A000);

/// The CryptoAPI error of a status, `other` for one without its own.
fn check(status: NtStatus, other: Win32) -> Result<(), Win32> {
    match status {
        NtStatus::SUCCESS => Ok(()),
        NtStatus::NO_MEMORY => Err(error::NTE_NO_MEMORY),
        _ => Err(other),
    }
}

type Destroy = extern "system" fn(HBcryptKey) -> NtStatus;
type Import =
    extern "system" fn(HBcryptAlg, HBcryptKey, GuestPtr<u16>, GuestPtr<HBcryptKey>, GuestPtr<u8>, u32, u32) -> NtStatus;
type Generate = extern "system" fn(HBcryptAlg, GuestPtr<HBcryptKey>, u32, u32) -> NtStatus;
type Finalize = extern "system" fn(HBcryptKey, u32) -> NtStatus;
type Export =
    extern "system" fn(HBcryptKey, HBcryptKey, GuestPtr<u16>, GuestPtr<u8>, u32, GuestPtr<u32>, u32) -> NtStatus;
type Sign = extern "system" fn(
    HBcryptKey,
    GuestPtr<Padding>,
    GuestPtr<u8>,
    u32,
    GuestPtr<u8>,
    u32,
    GuestPtr<u32>,
    u32,
) -> NtStatus;
type Verify = extern "system" fn(HBcryptKey, GuestPtr<Padding>, GuestPtr<u8>, u32, GuestPtr<u8>, u32, u32) -> NtStatus;
/// `BCryptEncrypt` and `BCryptDecrypt`.
type Crypt = extern "system" fn(
    HBcryptKey,
    GuestPtr<u8>,
    u32,
    GuestPtr<Padding>,
    GuestPtr<u8>,
    u32,
    GuestPtr<u8>,
    u32,
    GuestPtr<u32>,
    u32,
) -> NtStatus;

/// A key bcrypt holds, destroyed on drop.
struct Key(HBcryptKey);

impl Drop for Key {
    fn drop(&mut self) {
        if let Ok(f) = BCRYPT.export::<Destroy>(b"BCryptDestroyKey\0") {
            f.call((self.0,));
        }
    }
}

/// The RSA key of a `PUBLICKEYBLOB` or `PRIVATEKEYBLOB`: `NTE_BAD_DATA` when
/// bcrypt does not take it (its numbers do not make a key).
fn import(b: &[u8]) -> Result<Key, Win32> {
    let info = blob::rsa(b).map_err(Win32)?;
    let mut public;
    let (kind, data) = if info.private {
        (utf16("CAPIPRIVATEBLOB"), &b[..info.len])
    } else {
        public = secret(blob::bcrypt_public_len(info.bits)).ok_or(error::NTE_NO_MEMORY)?;
        blob::to_bcrypt_public(b, info.bits, &mut public);
        (utf16("RSAPUBLICBLOB"), &public[..])
    };
    let mut key = HBcryptKey::NULL;
    let s = BCRYPT.export::<Import>(b"BCryptImportKeyPair\0")?.call((
        RSA_ALG,
        HBcryptKey::NULL,
        ptr::start_of(&kind),
        GuestPtr::of(&mut key),
        ptr::start_of(data),
        data.len() as u32,
        0,
    ));
    check(s, error::NTE_BAD_DATA)?;
    Ok(Key(key))
}

/// Do the numbers of a `PRIVATEKEYBLOB` make a key? `ERROR_INVALID_PARAMETER`
/// (native run 52106714478, a changed modulus; D1417).
pub fn check_private(b: &[u8]) -> Result<(), Win32> {
    let invalid = |e| if e == error::NTE_BAD_DATA { Win32::INVALID_PARAMETER } else { e };
    import(b).map(drop).map_err(invalid)
}

/// A new RSA key pair of `bits` as a `PRIVATEKEYBLOB` for `alg`.
pub fn generate(bits: u32, alg: u32) -> Result<Secret, Win32> {
    let mut key = HBcryptKey::NULL;
    let s = BCRYPT.export::<Generate>(b"BCryptGenerateKeyPair\0")?.call((CAPI_RSA, GuestPtr::of(&mut key), bits, 0));
    check(s, error::NTE_FAIL)?;
    let key = Key(key);
    check(BCRYPT.export::<Finalize>(b"BCryptFinalizeKeyPair\0")?.call((key.0, 0)), error::NTE_FAIL)?;
    let mut out = secret(blob::private_len(bits as usize)).ok_or(error::NTE_NO_MEMORY)?;
    let kind = utf16("CAPIPRIVATEBLOB");
    let mut size = 0u32;
    let len = out.len() as u32;
    let s = BCRYPT.export::<Export>(b"BCryptExportKey\0")?.call((
        key.0,
        HBcryptKey::NULL,
        ptr::start_of(&kind),
        ptr::start_of_mut(&mut out),
        len,
        GuestPtr::of(&mut size),
        0,
    ));
    check(s, error::NTE_FAIL)?;
    out[..blob::HEADER].copy_from_slice(&blob::header(blob::PRIVATEKEYBLOB, alg));
    blob::rsa(&out).map_err(|_| error::NTE_FAIL)?;
    Ok(out)
}

/// `BCRYPT_PKCS1_PADDING_INFO` and `BCRYPT_OAEP_PADDING_INFO`: the first's
/// one field is the second's first.
#[repr(C)]
struct Padding {
    alg: GuestPtr<u16>,
    label: GuestPtr<u8>,
    label_len: u32,
}

const _: () = assert!(size_of::<Padding>() == 3 * size_of::<usize>());

/// The hash's name in CNG, for the `DigestInfo` of a signature. `None` for
/// `CALG_SSL3_SHAMD5`, which has no identifier and is signed without one
/// (TLS 1.0, RFC 2246 section 4.7).
fn hash_name(alg: u32) -> Result<Option<&'static str>, Win32> {
    Ok(Some(match alg {
        capi::CALG_MD2 => "MD2",
        capi::CALG_MD4 => "MD4",
        capi::CALG_MD5 => "MD5",
        capi::CALG_SHA1 => "SHA1",
        capi::CALG_SHA_256 => "SHA256",
        capi::CALG_SHA_384 => "SHA384",
        capi::CALG_SHA_512 => "SHA512",
        capi::CALG_SSL3_SHAMD5 => return Ok(None),
        _ => return Err(error::NTE_BAD_ALGID),
    }))
}

fn pkcs1(name: &Option<[u16; 20]>) -> Padding {
    let alg = name.as_ref().map_or(GuestPtr::null(), |w| ptr::start_of(w));
    Padding { alg, label: GuestPtr::null(), label_len: 0 }
}

/// A PKCS #1 v1.5 signature of the hash value `value`, in the CryptoAPI's
/// byte order (least significant first). `oid` is whether the hash's
/// identifier goes into the padding.
pub fn sign(key: &[u8], alg: u32, oid: bool, value: &[u8]) -> Result<Secret, Win32> {
    let bits = blob::rsa(key).map_err(Win32)?.bits;
    let name = hash_name(alg)?.filter(|_| oid).map(utf16);
    let mut pad = pkcs1(&name);
    let key = import(key)?;
    let mut out = secret(bits as usize / 8).ok_or(error::NTE_NO_MEMORY)?;
    let mut size = 0u32;
    let len = out.len() as u32;
    let s = BCRYPT.export::<Sign>(b"BCryptSignHash\0")?.call((
        key.0,
        GuestPtr::of(&mut pad),
        ptr::start_of(value),
        value.len() as u32,
        ptr::start_of_mut(&mut out),
        len,
        GuestPtr::of(&mut size),
        PAD_PKCS1,
    ));
    // A key too short for the padded hash.
    check(s, error::NTE_BAD_LEN)?;
    out.reverse();
    Ok(out)
}

/// Whether `sig` (least significant byte first) is `value`'s signature;
/// `NTE_BAD_SIGNATURE` when it is not.
pub fn verify(key: &[u8], alg: u32, oid: bool, value: &[u8], sig: &[u8]) -> Result<(), Win32> {
    let name = hash_name(alg)?.filter(|_| oid).map(utf16);
    let mut pad = pkcs1(&name);
    let key = import(key)?;
    let mut be = copy(sig).ok_or(error::NTE_NO_MEMORY)?;
    be.reverse();
    let s = BCRYPT.export::<Verify>(b"BCryptVerifySignature\0")?.call((
        key.0,
        GuestPtr::of(&mut pad),
        ptr::start_of(value),
        value.len() as u32,
        ptr::start_of(&be),
        be.len() as u32,
        PAD_PKCS1,
    ));
    if s == INVALID_SIGNATURE { Err(error::NTE_BAD_SIGNATURE) } else { check(s, error::NTE_BAD_SIGNATURE) }
}

/// How an RSA block is padded.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pad {
    Pkcs1,
    /// `CRYPT_OAEP`: with SHA-1 and no label.
    Oaep,
    /// `CRYPT_DECRYPT_RSA_NO_PADDING_CHECK`: the block as it is.
    None,
}

fn crypt(name: &'static [u8], key: &[u8], pad: Pad, data: &[u8], out: &mut [u8], err: Win32) -> Result<usize, Win32> {
    let key = import(key)?;
    let sha1 = Some(utf16("SHA1"));
    let mut info = pkcs1(&sha1);
    let (info, flags) = match pad {
        Pad::Pkcs1 => (GuestPtr::null(), PAD_PKCS1),
        Pad::Oaep => (GuestPtr::of(&mut info), PAD_OAEP),
        Pad::None => (GuestPtr::null(), PAD_NONE),
    };
    let mut size = 0u32;
    let s = BCRYPT.export::<Crypt>(name)?.call((
        key.0,
        ptr::start_of(data),
        data.len() as u32,
        info,
        GuestPtr::null(),
        0,
        ptr::start_of_mut(out),
        out.len() as u32,
        GuestPtr::of(&mut size),
        flags,
    ));
    check(s, err)?;
    Ok((size as usize).min(out.len()))
}

/// `data` encrypted with the public half of `key`, least significant byte
/// first: `NTE_BAD_LEN` when it is too long for the padding (Learn).
pub fn encrypt(key: &[u8], pad: Pad, data: &[u8]) -> Result<Secret, Win32> {
    let bits = blob::rsa(key).map_err(Win32)?.bits;
    let mut out = secret(bits as usize / 8).ok_or(error::NTE_NO_MEMORY)?;
    crypt(b"BCryptEncrypt\0", key, pad, data, &mut out, error::NTE_BAD_LEN)?;
    out.reverse();
    Ok(out)
}

/// The data of the block `data` (least significant byte first); without
/// padding, the whole block in that same order. `NTE_BAD_DATA` when it does
/// not decrypt.
pub fn decrypt(key: &[u8], pad: Pad, data: &[u8]) -> Result<Secret, Win32> {
    let mut be = copy(data).ok_or(error::NTE_NO_MEMORY)?;
    be.reverse();
    let mut out = secret(data.len()).ok_or(error::NTE_NO_MEMORY)?;
    let len = crypt(b"BCryptDecrypt\0", key, pad, &be, &mut out, error::NTE_BAD_DATA)?;
    out.truncate(len);
    if pad == Pad::None {
        out.reverse();
    }
    Ok(out)
}

const CRYPTPROTECT_UI_FORBIDDEN: u32 = 1;
const CRYPTPROTECT_LOCAL_MACHINE: u32 = 4;

/// `CryptProtectData` and `CryptUnprotectData`: the second takes the address
/// for the description where the first takes the description.
type Protect = extern "system" fn(
    GuestPtr<DataBlob>,
    GuestPtr<u16>,
    GuestPtr<DataBlob>,
    GuestPtr<u8>,
    GuestPtr<u8>,
    u32,
    GuestPtr<DataBlob>,
) -> u32;

/// `CryptProtectData` (or, `open`, `CryptUnprotectData`) of `data`: `None`
/// when it fails.
pub fn protect(data: &[u8], machine: bool, open: bool) -> Option<Secret> {
    let mut input = DataBlob { len: u32::try_from(data.len()).ok()?, data: ptr::start_of(data) };
    let mut out = DataBlob { len: 0, data: GuestPtr::null() };
    let flags = CRYPTPROTECT_UI_FORBIDDEN | if machine { CRYPTPROTECT_LOCAL_MACHINE } else { 0 };
    let f = CRYPT32.export::<Protect>(if open { b"CryptUnprotectData\0" } else { b"CryptProtectData\0" }).ok()?;
    let ok = f.call((
        GuestPtr::of(&mut input),
        GuestPtr::null(),
        GuestPtr::null(),
        GuestPtr::null(),
        GuestPtr::null(),
        flags,
        GuestPtr::of(&mut out),
    ));
    if ok == 0 {
        return None;
    }
    let _block = LocalBlock::from_raw(out.data.addr())?; // raw-address: guest-common's blocks have no type
    let answer = GuestSlice::new(out.data, out.len as usize);
    let v = secret(answer.len()).map(|mut v| {
        answer.read_into(&mut v);
        v
    });
    answer.wipe();
    v
}
