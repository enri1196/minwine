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
use guest_common::ptr::{self, GuestFn, GuestPtr, addr_of};
use nt_types::Ptr;

use crate::imports::{self as k, SecretHeap};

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
    /// The address of `name` (NUL-terminated), or `NTE_FAIL`.
    fn export(&self, name: &'static [u8]) -> Result<u64, u32> {
        let mut m = self.module.load(Ordering::Acquire);
        if m == 0 {
            let mut w = [0u16; 16];
            w.iter_mut().zip(self.name.bytes()).for_each(|(w, b)| *w = u16::from(b));
            m = k::LoadLibraryExW(w.as_ptr() as u64, 0, SEARCH_SYSTEM32);
            self.module.store(m, Ordering::Release);
        }
        let f = if m == 0 { 0 } else { k::GetProcAddress(m, name.as_ptr() as u64) };
        if f == 0 { Err(capi::NTE_FAIL) } else { Ok(f) }
    }
}

type P = Ptr;

fn n(v: u64) -> P {
    nt_types::narrow(v)
}

/// A constant ASCII string as UTF-16 with its NUL.
fn wide(s: &str) -> [u16; 20] {
    let mut w = [0u16; 20];
    w.iter_mut().zip(s.bytes()).for_each(|(w, b)| *w = u16::from(b));
    w
}

/// `BCRYPT_RSA_ALG_HANDLE`.
const RSA_ALG: u64 = 0xE1;
const PAD_NONE: u32 = 1;
const PAD_PKCS1: u32 = 2;
const PAD_OAEP: u32 = 4;
/// `STATUS_INVALID_SIGNATURE`.
const INVALID_SIGNATURE: u32 = 0xC000_A000;
const NO_MEMORY: u32 = 0xC000_0017;

/// The CryptoAPI error of an NTSTATUS, `other` for one without its own.
fn check(status: u32, other: u32) -> Result<(), u32> {
    match status {
        0 => Ok(()),
        NO_MEMORY => Err(capi::NTE_NO_MEMORY),
        _ => Err(other),
    }
}

/// A key bcrypt holds, destroyed on drop.
struct Key(u64);

impl Drop for Key {
    fn drop(&mut self) {
        if let Ok(f) = BCRYPT.export(b"BCryptDestroyKey\0") {
            GuestFn::<extern "system" fn(P) -> u32>::new(f).call((n(self.0),));
        }
    }
}

/// The RSA key of a `PUBLICKEYBLOB` or `PRIVATEKEYBLOB`: `NTE_BAD_DATA` when
/// bcrypt does not take it (its numbers do not make a key).
fn import(b: &[u8]) -> Result<Key, u32> {
    let info = blob::rsa(b)?;
    let mut public;
    let (kind, data) = if info.private {
        (wide("CAPIPRIVATEBLOB"), &b[..info.len])
    } else {
        public = secret(blob::bcrypt_public_len(info.bits)).ok_or(capi::NTE_NO_MEMORY)?;
        blob::to_bcrypt_public(b, info.bits, &mut public);
        (wide("RSAPUBLICBLOB"), &public[..])
    };
    let f = BCRYPT.export(b"BCryptImportKeyPair\0")?;
    let mut h = 0u64;
    let s = GuestFn::<extern "system" fn(P, P, P, P, P, u32, u32) -> u32>::new(f).call((
        n(RSA_ALG),
        0,
        n(kind.as_ptr() as u64),
        n(addr_of(&mut h)),
        n(data.as_ptr() as u64),
        data.len() as u32,
        0,
    ));
    check(s, capi::NTE_BAD_DATA)?;
    Ok(Key(h))
}

/// Do the numbers of a `PRIVATEKEYBLOB` make a key? `ERROR_INVALID_PARAMETER`
/// (native run 52106714478, a changed modulus; D1417).
pub fn check_private(b: &[u8]) -> Result<(), u32> {
    let invalid = |e| if e == capi::NTE_BAD_DATA { capi::ERROR_INVALID_PARAMETER } else { e };
    import(b).map(drop).map_err(invalid)
}

/// A new RSA key pair of `bits` as a `PRIVATEKEYBLOB` for `alg`.
pub fn generate(bits: u32, alg: u32) -> Result<Secret, u32> {
    // With RSA's own handle it makes none under 512 bits.
    let f = BCRYPT.export(b"BCryptGenerateKeyPair\0")?;
    let mut h = 0u64;
    let s = GuestFn::<extern "system" fn(P, P, u32, u32) -> u32>::new(f).call((
        n(cng::pseudo::CAPI_RSA),
        n(addr_of(&mut h)),
        bits,
        0,
    ));
    check(s, capi::NTE_FAIL)?;
    let key = Key(h);
    let f = BCRYPT.export(b"BCryptFinalizeKeyPair\0")?;
    check(GuestFn::<extern "system" fn(P, u32) -> u32>::new(f).call((n(key.0), 0)), capi::NTE_FAIL)?;
    let mut out = secret(blob::private_len(bits as usize)).ok_or(capi::NTE_NO_MEMORY)?;
    let kind = wide("CAPIPRIVATEBLOB");
    let f = BCRYPT.export(b"BCryptExportKey\0")?;
    let mut size = 0u32;
    let s = GuestFn::<extern "system" fn(P, P, P, P, u32, P, u32) -> u32>::new(f).call((
        n(key.0),
        0,
        n(kind.as_ptr() as u64),
        n(out.as_mut_ptr() as u64),
        out.len() as u32,
        n(addr_of(&mut size)),
        0,
    ));
    check(s, capi::NTE_FAIL)?;
    out[..blob::HEADER].copy_from_slice(&blob::header(blob::PRIVATEKEYBLOB, alg));
    blob::rsa(&out).map_err(|_| capi::NTE_FAIL)?;
    Ok(out)
}

/// `BCRYPT_PKCS1_PADDING_INFO` and `BCRYPT_OAEP_PADDING_INFO`: the first's
/// one field is the second's first.
#[repr(C)]
struct Padding {
    alg: usize,
    label: usize,
    label_len: u32,
}

/// The hash's name in CNG, for the `DigestInfo` of a signature. `None` for
/// `CALG_SSL3_SHAMD5`, which has no identifier and is signed without one
/// (TLS 1.0, RFC 2246 section 4.7).
fn hash_name(alg: u32) -> Result<Option<&'static str>, u32> {
    Ok(Some(match alg {
        capi::CALG_MD2 => "MD2",
        capi::CALG_MD4 => "MD4",
        capi::CALG_MD5 => "MD5",
        capi::CALG_SHA1 => "SHA1",
        capi::CALG_SHA_256 => "SHA256",
        capi::CALG_SHA_384 => "SHA384",
        capi::CALG_SHA_512 => "SHA512",
        capi::CALG_SSL3_SHAMD5 => return Ok(None),
        _ => return Err(capi::NTE_BAD_ALGID),
    }))
}

fn pkcs1(name: &Option<[u16; 20]>) -> Padding {
    Padding { alg: name.as_ref().map_or(0, |w| w.as_ptr() as usize), label: 0, label_len: 0 }
}

/// A PKCS #1 v1.5 signature of the hash value `value`, in the CryptoAPI's
/// byte order (least significant first). `oid` is whether the hash's
/// identifier goes into the padding.
pub fn sign(key: &[u8], alg: u32, oid: bool, value: &[u8]) -> Result<Secret, u32> {
    let bits = blob::rsa(key)?.bits;
    let name = hash_name(alg)?.filter(|_| oid).map(wide);
    let pad = pkcs1(&name);
    let h = import(key)?;
    let mut out = secret(bits as usize / 8).ok_or(capi::NTE_NO_MEMORY)?;
    let mut size = 0u32;
    let f = BCRYPT.export(b"BCryptSignHash\0")?;
    let s = GuestFn::<extern "system" fn(P, P, P, u32, P, u32, P, u32) -> u32>::new(f).call((
        n(h.0),
        n(core::ptr::from_ref(&pad) as u64),
        n(value.as_ptr() as u64),
        value.len() as u32,
        n(out.as_mut_ptr() as u64),
        out.len() as u32,
        n(addr_of(&mut size)),
        PAD_PKCS1,
    ));
    // A key too short for the padded hash.
    check(s, capi::NTE_BAD_LEN)?;
    out.reverse();
    Ok(out)
}

/// Whether `sig` (least significant byte first) is `value`'s signature;
/// `NTE_BAD_SIGNATURE` when it is not.
pub fn verify(key: &[u8], alg: u32, oid: bool, value: &[u8], sig: &[u8]) -> Result<(), u32> {
    let name = hash_name(alg)?.filter(|_| oid).map(wide);
    let pad = pkcs1(&name);
    let h = import(key)?;
    let mut be = copy(sig).ok_or(capi::NTE_NO_MEMORY)?;
    be.reverse();
    let f = BCRYPT.export(b"BCryptVerifySignature\0")?;
    let s = GuestFn::<extern "system" fn(P, P, P, u32, P, u32, u32) -> u32>::new(f).call((
        n(h.0),
        n(core::ptr::from_ref(&pad) as u64),
        n(value.as_ptr() as u64),
        value.len() as u32,
        n(be.as_ptr() as u64),
        be.len() as u32,
        PAD_PKCS1,
    ));
    if s == INVALID_SIGNATURE { Err(capi::NTE_BAD_SIGNATURE) } else { check(s, capi::NTE_BAD_SIGNATURE) }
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

type Crypt = extern "system" fn(P, P, u32, P, P, u32, P, u32, P, u32) -> u32;

fn crypt(name: &'static [u8], key: &[u8], pad: Pad, data: &[u8], out: &mut [u8], err: u32) -> Result<usize, u32> {
    let h = import(key)?;
    let sha1 = Some(wide("SHA1"));
    let info = pkcs1(&sha1);
    let (info, flags) = match pad {
        Pad::Pkcs1 => (0, PAD_PKCS1),
        Pad::Oaep => (core::ptr::from_ref(&info) as u64, PAD_OAEP),
        Pad::None => (0, PAD_NONE),
    };
    let mut size = 0u32;
    let s = GuestFn::<Crypt>::new(BCRYPT.export(name)?).call((
        n(h.0),
        n(data.as_ptr() as u64),
        data.len() as u32,
        n(info),
        0,
        0,
        n(out.as_mut_ptr() as u64),
        out.len() as u32,
        n(addr_of(&mut size)),
        flags,
    ));
    check(s, err)?;
    Ok((size as usize).min(out.len()))
}

/// `data` encrypted with the public half of `key`, least significant byte
/// first: `NTE_BAD_LEN` when it is too long for the padding (Learn).
pub fn encrypt(key: &[u8], pad: Pad, data: &[u8]) -> Result<Secret, u32> {
    let bits = blob::rsa(key)?.bits;
    let mut out = secret(bits as usize / 8).ok_or(capi::NTE_NO_MEMORY)?;
    crypt(b"BCryptEncrypt\0", key, pad, data, &mut out, capi::NTE_BAD_LEN)?;
    out.reverse();
    Ok(out)
}

/// The data of the block `data` (least significant byte first); without
/// padding, the whole block in that same order. `NTE_BAD_DATA` when it does
/// not decrypt.
pub fn decrypt(key: &[u8], pad: Pad, data: &[u8]) -> Result<Secret, u32> {
    let mut be = copy(data).ok_or(capi::NTE_NO_MEMORY)?;
    be.reverse();
    let mut out = secret(data.len()).ok_or(capi::NTE_NO_MEMORY)?;
    let len = crypt(b"BCryptDecrypt\0", key, pad, &be, &mut out, capi::NTE_BAD_DATA)?;
    out.truncate(len);
    if pad == Pad::None {
        out.reverse();
    }
    Ok(out)
}

/// `DATA_BLOB`.
#[repr(C)]
struct DataBlob {
    len: u32,
    data: usize,
}

const CRYPTPROTECT_UI_FORBIDDEN: u32 = 1;
const CRYPTPROTECT_LOCAL_MACHINE: u32 = 4;

/// `CryptProtectData` (or, `open`, `CryptUnprotectData`) of `data`: `None`
/// when it fails.
pub fn protect(data: &[u8], machine: bool, open: bool) -> Option<Secret> {
    let mut input = DataBlob { len: u32::try_from(data.len()).ok()?, data: data.as_ptr() as usize };
    let mut out = DataBlob { len: 0, data: 0 };
    let flags = CRYPTPROTECT_UI_FORBIDDEN | if machine { CRYPTPROTECT_LOCAL_MACHINE } else { 0 };
    let f = CRYPT32.export(if open { b"CryptUnprotectData\0" } else { b"CryptProtectData\0" }).ok()?;
    let ok = GuestFn::<extern "system" fn(P, P, P, P, P, u32, P) -> u32>::new(f).call((
        n(addr_of(&mut input)),
        0,
        0,
        0,
        0,
        flags,
        n(addr_of(&mut out)),
    ));
    if ok == 0 || out.data == 0 {
        return None;
    }
    let block = crate::imports::LocalBlock::from_raw(out.data as u64);
    let r = secret(out.len as usize).map(|mut v| {
        ptr::read_bytes_into(GuestPtr::new(out.data as u64), &mut v);
        v
    });
    ptr::fill(out.data as u64, u64::from(out.len), 0);
    drop(block);
    r
}
