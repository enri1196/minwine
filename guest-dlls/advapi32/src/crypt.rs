//! The CryptoAPI's contexts, providers, hashes and random numbers (D738,
//! D747, D904, D1309). The keys are in `cryptkey.rs`, the containers in
//! `keyset.rs`; the rules are `cng::capi`'s, tested on the host.

use cng::capi::{self, Action, keys};
use guest_common::ptr::{self, GuestPtr, read_u32, write_ptr, write_u32};
use guest_common::sync::SpinLock;
use nt_types::abi::HmacInfo;
use nt_types::{Ptr, SPtr};

use crate::imports as k;
use crate::{Wide, cryptkey, keyset};

/// The process's contexts (`cng::capi::Contexts`): a handle is a number.
static CONTEXTS: SpinLock<capi::Contexts> = SpinLock::new(capi::Contexts::new());

/// The process's hash objects (`cng::capi::Hashes`): a handle is a number.
/// Taken after `CONTEXTS` when both are held.
static HASHES: SpinLock<capi::Hashes> = SpinLock::new(capi::Hashes::new());

pub fn fail(e: u32) -> u32 {
    k::SetLastError(e);
    0
}

/// TRUE, or FALSE with the error.
pub fn done(r: Result<(), u32>) -> u32 {
    r.map_or_else(fail, |()| 1)
}

pub fn contexts<R>(f: impl FnOnce(&mut capi::Contexts) -> R) -> R {
    CONTEXTS.with(f)
}

pub fn hashes<R>(f: impl FnOnce(&mut capi::Hashes) -> R) -> R {
    HASHES.with(f)
}

/// The error for a NULL pointer an answer or a value needs.
pub fn need(p: u64) -> Result<(), u32> {
    if p == 0 { Err(capi::ERROR_INVALID_PARAMETER) } else { Ok(()) }
}

fn unit(p: u64, i: usize) -> u16 {
    GuestPtr::<u16>::new(p).add(i).read()
}

/// The type's default provider's name, when one was set (`CryptSetProvider`)
/// and the type is one minwine has.
fn default_name(ptype: u32) -> Option<alloc::vec::Vec<u16, k::ProcessHeap>> {
    matches!(ptype, capi::PROV_RSA_FULL | capi::PROV_RSA_AES)
        .then(|| keyset::default(ptype, false).or_else(|| keyset::default(ptype, true)))
        .flatten()
}

fn acquire(out: u64, container: u64, provider: u64, ptype: u32, flags: u32) -> Result<(), u32> {
    if flags & capi::CRYPT_DELETEKEYSET == 0 {
        need(out)?;
    }
    let set = if provider == 0 { default_name(ptype) } else { None };
    let mut read = |i: usize| match &set {
        Some(s) => s.get(i).copied().unwrap_or(0),
        None => unit(provider, i),
    };
    let named = provider != 0 || set.is_some();
    let (action, opened) = capi::acquire_action(
        named.then_some(&mut read as &mut dyn FnMut(usize) -> u16),
        container != 0 && unit(container, 0) != 0,
        ptype,
        flags,
    )?;
    let machine = flags & capi::CRYPT_MACHINE_KEYSET != 0;
    let name = if action == Action::Verify { None } else { Some(keyset::name(container)?) };
    match (&name, action) {
        (Some(n), Action::Open) => keyset::exists(n, machine)?,
        (Some(n), Action::Create) => keyset::create(n, machine)?,
        (Some(n), Action::Delete) => return keyset::delete(n, machine),
        _ => {}
    }
    let h = contexts(|c| c.open_provider(opened))?;
    if let Err(e) = keyset::attach(h, name, machine, flags & (capi::CRYPT_SILENT | capi::CRYPT_VERIFYCONTEXT) != 0) {
        contexts(|c| c.close(h));
        return Err(e);
    }
    write_ptr(out, h);
    // A success leaves no error, whatever there was before (native run
    // 52106714478, D1417).
    k::SetLastError(0);
    Ok(())
}

/// `BOOL CryptAcquireContextW(HCRYPTPROV *phProv, LPCWSTR szContainer,
/// LPCWSTR szProvider, DWORD dwProvType, DWORD dwFlags)` (D738 item 6,
/// D1309).
#[unsafe(no_mangle)]
pub extern "system" fn CryptAcquireContextW(out: Ptr, container: Ptr, provider: Ptr, ptype: u32, flags: u32) -> u32 {
    done(acquire(nt_types::wide(out), nt_types::wide(container), nt_types::wide(provider), ptype, flags))
}

/// The UTF-16 copy of an ANSI string argument.
pub fn ansi(s: u64) -> Result<Wide, u32> {
    Wide::from_ansi(s).ok_or(capi::NTE_NO_MEMORY)
}

/// `BOOL CryptAcquireContextA(...)`: the names in code page 1252 (D48).
#[unsafe(no_mangle)]
pub extern "system" fn CryptAcquireContextA(out: Ptr, container: Ptr, provider: Ptr, ptype: u32, flags: u32) -> u32 {
    done((|| {
        let (c, p) = (ansi(nt_types::wide(container))?, ansi(nt_types::wide(provider))?);
        acquire(nt_types::wide(out), c.ptr(), p.ptr(), ptype, flags)
    })())
}

/// `BOOL CryptReleaseContext(HCRYPTPROV hProv, DWORD dwFlags)`: a nonzero
/// `dwFlags` still releases the context, then fails (Learn). The context
/// goes with its last reference.
#[unsafe(no_mangle)]
pub extern "system" fn CryptReleaseContext(h: SPtr, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    // Its hashes are orphaned with it (D747 §7) and its key set leaves the
    // slot before the lock does: the next context may take the slot at once.
    let released = contexts(|c| {
        let last = c.release(h)?;
        if last {
            hashes(|t| t.orphan(h));
        }
        Some(last.then(|| keyset::detach(h)))
    });
    if released.is_none() {
        return fail(capi::NTE_BAD_UID);
    }
    drop(released);
    if flags != 0 { fail(capi::NTE_BAD_FLAGS) } else { 1 }
}

/// `BOOL CryptContextAddRef(HCRYPTPROV hProv, DWORD *pdwReserved, DWORD
/// dwFlags)`: one more `CryptReleaseContext` before the context goes.
#[unsafe(no_mangle)]
pub extern "system" fn CryptContextAddRef(h: SPtr, reserved: Ptr, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    if reserved != 0 || flags != 0 {
        return fail(capi::ERROR_INVALID_PARAMETER);
    }
    if contexts(|c| c.add_ref(h)) { 1 } else { fail(capi::NTE_BAD_UID) }
}

/// Fill `b` with random bytes.
pub fn random(b: &mut [u8]) {
    k::ProcessPrng(b.as_mut_ptr() as u64, b.len() as u64);
}

/// `BOOL CryptGenRandom(HCRYPTPROV hProv, DWORD dwLen, BYTE *pbBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptGenRandom(h: SPtr, len: u32, buffer: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    if !contexts(|c| c.live(h)) {
        return fail(capi::NTE_BAD_UID);
    }
    k::ProcessPrng(buffer, u64::from(len))
}

// ---------------------------------------------------------------------------
// Hashing (D747, D1309).

/// `BOOL CryptCreateHash(HCRYPTPROV hProv, ALG_ID Algid, HCRYPTKEY hKey,
/// DWORD dwFlags, HCRYPTHASH *phHash)` (D747 §3).
#[unsafe(no_mangle)]
pub extern "system" fn CryptCreateHash(prov: SPtr, alg: u32, key: Ptr, flags: u32, out: Ptr) -> u32 {
    let prov = nt_types::wide_s(prov);
    let key = nt_types::wide(key);
    let out = nt_types::wide(out);
    done((|| {
        need(out)?;
        let live = key != 0 && cryptkey::is_session(key);
        write_ptr(out, contexts(|c| hashes(|t| t.create(prov, c.kind(prov), alg, key, live, flags)))?);
        Ok(())
    })())
}

/// Hash `len` bytes at `data`, copied in 1 KiB pieces, none of them read
/// under the lock.
pub fn hash_guest(h: u64, data: u64, len: u64) -> Result<(), u32> {
    let mut piece = [0u8; 1024];
    let mut done = 0u64;
    while done < len {
        let n = (len - done).min(piece.len() as u64) as usize;
        ptr::read_bytes_into(GuestPtr::new(data + done), &mut piece[..n]);
        hashes(|t| t.update(h, &piece[..n]))?;
        done += n as u64;
    }
    Ok(())
}

/// `BOOL CryptHashData(HCRYPTHASH hHash, const BYTE *pbData, DWORD
/// dwDataLen, DWORD dwFlags)` (D747 §4).
#[unsafe(no_mangle)]
pub extern "system" fn CryptHashData(h: Ptr, data: Ptr, len: u32, flags: u32) -> u32 {
    let h = nt_types::wide(h);
    done(hashes(|t| t.check_data(h, flags)).and_then(|()| hash_guest(h, nt_types::wide(data), u64::from(len))))
}

/// `BOOL CryptHashSessionKey(HCRYPTHASH hHash, HCRYPTKEY hKey, DWORD
/// dwFlags)`: the key's bytes, most significant first, or as they are kept
/// with `CRYPT_LITTLE_ENDIAN` (Learn). Its salt is not hashed (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CryptHashSessionKey(h: Ptr, key: Ptr, flags: u32) -> u32 {
    const CRYPT_LITTLE_ENDIAN: u32 = 1;
    let h = nt_types::wide(h);
    let key = nt_types::wide(key);
    done((|| {
        hashes(|t| t.context(h))?;
        if flags & !CRYPT_LITTLE_ENDIAN != 0 {
            return Err(capi::NTE_BAD_FLAGS);
        }
        let mut b = cryptkey::session_bytes(key)?;
        if flags == 0 {
            b.reverse();
        }
        hashes(|t| t.update(h, &b))
    })())
}

/// `BOOL CryptDuplicateHash(HCRYPTHASH hHash, DWORD *pdwReserved, DWORD
/// dwFlags, HCRYPTHASH *phHash)`: a second hash in the same state.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDuplicateHash(h: Ptr, reserved: Ptr, flags: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if reserved != 0 || flags != 0 || out == 0 {
        return fail(capi::ERROR_INVALID_PARAMETER);
    }
    done(hashes(|t| t.duplicate(nt_types::wide(h))).map(|n| write_ptr(out, n)))
}

/// `BOOL CryptGetHashParam(HCRYPTHASH hHash, DWORD dwParam, BYTE *pbData,
/// DWORD *pdwDataLen, DWORD dwFlags)` (D747 §5).
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetHashParam(h: Ptr, param: u32, data: Ptr, len: Ptr, flags: u32) -> u32 {
    let h = nt_types::wide(h);
    let len = nt_types::wide(len);
    done((|| {
        need(len)?;
        let value = hashes(|t| t.param(h, param, flags))?;
        give(nt_types::wide(data), len, &value.bytes[..value.len]).map(drop)
    })())
}

/// `BOOL CryptDestroyHash(HCRYPTHASH hHash)` (D747 §6).
#[unsafe(no_mangle)]
pub extern "system" fn CryptDestroyHash(h: Ptr) -> u32 {
    done(hashes(|t| t.destroy(nt_types::wide(h))))
}

/// `HMAC_INFO`'s bytes: the algorithm, then the inner and the outer string,
/// each a pointer and a count.
fn hmac_info(h: u64, info: u64) -> Result<(), u32> {
    let key = hashes(|t| t.hmac_key(h))?;
    let info = GuestPtr::<HmacInfo>::new(info).read();
    let mut pads = [[0u8; 128]; 2];
    let mut lens = [None; 2];
    for (i, (p, n)) in [(info.inner, info.inner_len), (info.outer, info.outer_len)].into_iter().enumerate() {
        let (p, n) = (nt_types::wide(p), n as usize);
        // A NULL string is the default one (Learn). A count past the
        // longest block is refused before anything is read.
        if p != 0 && n != 0 {
            let dst = pads[i].get_mut(..n).ok_or(capi::NTE_BAD_LEN)?;
            ptr::read_bytes_into(GuestPtr::new(p), dst);
            lens[i] = Some(n);
        }
    }
    let key = cryptkey::session_material(key)?;
    let side = |i: usize| lens[i].map(|n| &pads[i][..n]);
    hashes(|t| t.set_hmac(h, info.alg, &key, side(0), side(1)))
}

/// `BOOL CryptSetHashParam(HCRYPTHASH hHash, DWORD dwParam, const BYTE
/// *pbData, DWORD dwFlags)` (D904, D1309): `HP_HASHVAL` sets the value, of
/// the hash's size, and finishes the hash; `HP_HMAC_INFO` chooses an HMAC's
/// hash and its pad strings.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetHashParam(h: Ptr, param: u32, data: Ptr, flags: u32) -> u32 {
    let h = nt_types::wide(h);
    let data = nt_types::wide(data);
    done((|| {
        if flags == 0 && param == capi::HP_HMAC_INFO {
            hashes(|t| t.hmac_key(h))?;
            need(data)?;
            return hmac_info(h, data);
        }
        // The bytes are read before the lock is taken.
        let mut value = [0u8; capi::MAX_HASH];
        if param == capi::HP_HASHVAL
            && flags == 0
            && let Some(n) = hashes(|t| t.size_of(h))
        {
            need(data)?;
            ptr::read_bytes_into(GuestPtr::new(data), &mut value[..n]);
        }
        hashes(|t| t.set_param(h, param, flags, |v| v.copy_from_slice(&value[..v.len()])))
    })())
}

// ---------------------------------------------------------------------------
// Providers (D904, D1309).

/// The size protocol of the CryptoAPI (Learn): `*len` set to
/// `bytes.len()`; with `data` NULL that is all, with a short buffer
/// `ERROR_MORE_DATA`, else the bytes are copied. `Ok(true)` when they were.
pub fn give(data: u64, len: u64, bytes: &[u8]) -> Result<bool, u32> {
    let fits = capi::fits(data != 0, read_u32(len), bytes.len());
    write_u32(len, bytes.len() as u32);
    if fits? {
        ptr::write_bytes(GuestPtr::new(data), bytes);
        return Ok(true);
    }
    Ok(false)
}

/// [`give`] of an ASCII name with its NUL, in `wide` or ANSI characters.
fn give_name(data: u64, len: u64, name: &str, wide: bool) -> Result<(), u32> {
    let mut b = [0u8; 2 * 64];
    let unit = if wide { 2 } else { 1 };
    for (i, c) in name.bytes().take(63).enumerate() {
        b[unit * i] = c;
    }
    give(data, len, &b[..unit * (name.len().min(63) + 1)]).map(drop)
}

struct Listed {
    index: u32,
    reserved: Ptr,
    flags: u32,
    ptype: Ptr,
    name: Ptr,
    len: Ptr,
}

/// Entry `index` of a list: its name and its type.
type Get = fn(u32, bool, u32) -> Result<(&'static str, u32), u32>;

fn listed(a: Listed, get: Get, wide: bool) -> u32 {
    done((|| {
        let len = nt_types::wide(a.len);
        need(len)?;
        let (n, t) = get(a.index, a.reserved != 0, a.flags)?;
        if a.ptype != 0 {
            write_u32(nt_types::wide(a.ptype), t);
        }
        give_name(nt_types::wide(a.name), len, n, wide)
    })())
}

/// `BOOL CryptEnumProvidersW(DWORD dwIndex, DWORD *pdwReserved, DWORD
/// dwFlags, DWORD *pdwProvType, LPWSTR szProvName, DWORD *pcbProvName)`
/// (D904): the four providers minwine opens, in their registry order;
/// the name's size in bytes with its NUL.
#[unsafe(no_mangle)]
pub extern "system" fn CryptEnumProvidersW(i: u32, reserved: Ptr, flags: u32, ptype: Ptr, name: Ptr, len: Ptr) -> u32 {
    listed(Listed { index: i, reserved, flags, ptype, name, len }, capi::enum_provider, true)
}

/// `BOOL CryptEnumProvidersA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptEnumProvidersA(i: u32, reserved: Ptr, flags: u32, ptype: Ptr, name: Ptr, len: Ptr) -> u32 {
    listed(Listed { index: i, reserved, flags, ptype, name, len }, capi::enum_provider, false)
}

/// `BOOL CryptEnumProviderTypesW(DWORD dwIndex, DWORD *pdwReserved, DWORD
/// dwFlags, DWORD *pdwProvType, LPWSTR szTypeName, DWORD *pcbTypeName)`: the
/// two types minwine has providers of.
#[unsafe(no_mangle)]
pub extern "system" fn CryptEnumProviderTypesW(
    i: u32,
    reserved: Ptr,
    flags: u32,
    ptype: Ptr,
    name: Ptr,
    len: Ptr,
) -> u32 {
    listed(Listed { index: i, reserved, flags, ptype, name, len }, capi::enum_type, true)
}

/// `BOOL CryptEnumProviderTypesA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptEnumProviderTypesA(
    i: u32,
    reserved: Ptr,
    flags: u32,
    ptype: Ptr,
    name: Ptr,
    len: Ptr,
) -> u32 {
    listed(Listed { index: i, reserved, flags, ptype, name, len }, capi::enum_type, false)
}

/// `BOOL CryptGetProvParam(HCRYPTPROV hProv, DWORD dwParam, BYTE *pbData,
/// DWORD *pdwDataLen, DWORD dwFlags)` (D904, D1309).
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetProvParam(prov: Ptr, param: u32, data: Ptr, len: Ptr, flags: u32) -> u32 {
    let prov = nt_types::wide(prov);
    let data = nt_types::wide(data);
    let len = nt_types::wide(len);
    done((|| {
        need(len)?;
        if !contexts(|c| c.live(prov)) {
            return Err(capi::NTE_BAD_UID);
        }
        match param {
            capi::PP_CONTAINER
            | capi::PP_UNIQUE_CONTAINER
            | capi::PP_ENUMCONTAINERS
            | capi::PP_KEYSET_TYPE
            | capi::PP_KEYSPEC => container_param(prov, param, data, len, flags),
            _ => {
                // The size first, without moving an enumeration; then the
                // value, which moves it only when the buffer takes it.
                let (bytes, n) = contexts(|c| c.prov_param(prov, param, flags, false))?.bytes();
                let given = give(data, len, &bytes[..n])?;
                if given && matches!(param, capi::PP_ENUMALGS | capi::PP_ENUMALGS_EX) {
                    let _ = contexts(|c| c.prov_param(prov, param, flags, true));
                }
                Ok(())
            }
        }
    })())
}

/// The parameters about the context's key container. A verification
/// context has no container: `NTE_BAD_KEYSET` for its name (inferred).
fn container_param(prov: u64, param: u32, data: u64, len: u64, flags: u32) -> Result<(), u32> {
    let allowed = if param == capi::PP_ENUMCONTAINERS { capi::CRYPT_FIRST | capi::CRYPT_MACHINE_KEYSET } else { 0 };
    if flags & !allowed != 0 {
        return Err(capi::NTE_BAD_FLAGS);
    }
    let (name, machine) = keyset::named(prov)?;
    let units = match param {
        capi::PP_KEYSET_TYPE => {
            let v = if machine { capi::CRYPT_MACHINE_KEYSET } else { 0 };
            return give(data, len, &v.to_le_bytes()).map(drop);
        }
        capi::PP_KEYSPEC => {
            return give(data, len, &(capi::AT_KEYEXCHANGE | capi::AT_SIGNATURE).to_le_bytes()).map(drop);
        }
        capi::PP_ENUMCONTAINERS => {
            let first = flags & capi::CRYPT_FIRST != 0;
            let machine = flags & capi::CRYPT_MACHINE_KEYSET != 0;
            // Without a buffer: the longest name, which any fits (Learn).
            if data == 0 {
                keyset::enumerate(prov, machine, first, false)?;
                write_u32(len, 260);
                return Ok(());
            }
            let probe = keyset::enumerate(prov, machine, first, false)?;
            if (read_u32(len) as usize) > probe.len() {
                keyset::enumerate(prov, machine, false, true)?;
            }
            probe
        }
        _ => name.ok_or(capi::NTE_BAD_KEYSET)?,
    };
    let mut b = [0u8; 261];
    b.iter_mut().zip(units.iter()).for_each(|(b, &u)| *b = rtl::cp1252::from_unicode(u).unwrap_or(b'?'));
    give(data, len, &b[..units.len().min(260) + 1]).map(drop)
}

/// `BOOL CryptSetProvParam(HCRYPTPROV hProv, DWORD dwParam, const BYTE
/// *pbData, DWORD dwFlags)`: `PP_CLIENT_HWND` is taken and has no effect, as
/// no provider here shows a window; `PP_DELETEKEY` deletes the pair the flag
/// names. The others (security descriptors, PINs, prompts) are
/// `NTE_BAD_TYPE` (`limit capi-prov-params`).
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetProvParam(prov: SPtr, param: u32, data: Ptr, flags: u32) -> u32 {
    const PP_CLIENT_HWND: u32 = 1;
    const PP_DELETEKEY: u32 = 24;
    let prov = nt_types::wide_s(prov);
    done(match param {
        // "Set hProv to NULL" for the window (Learn).
        PP_CLIENT_HWND => need(nt_types::wide(data)),
        _ if !contexts(|c| c.live(prov)) => Err(capi::NTE_BAD_UID),
        PP_DELETEKEY if matches!(flags, capi::AT_KEYEXCHANGE | capi::AT_SIGNATURE) => keyset::delete_pair(prov, flags),
        PP_DELETEKEY => Err(capi::NTE_BAD_FLAGS),
        _ => Err(capi::NTE_BAD_TYPE),
    })
}

const CRYPT_MACHINE_DEFAULT: u32 = 1;
const CRYPT_USER_DEFAULT: u32 = 2;
const CRYPT_DELETE_DEFAULT: u32 = 4;

fn set_provider(name: u64, ptype: u32, flags: u32) -> Result<(), u32> {
    let machine = match flags & !CRYPT_DELETE_DEFAULT {
        CRYPT_MACHINE_DEFAULT => true,
        CRYPT_USER_DEFAULT => false,
        _ => return Err(capi::NTE_BAD_FLAGS),
    };
    // Types run from 1 to 999 (Learn, `CryptSetProvider`).
    if !(1..=999).contains(&ptype) {
        return Err(capi::NTE_BAD_PROV_TYPE);
    }
    if flags & CRYPT_DELETE_DEFAULT != 0 {
        return keyset::set_default(ptype, machine, None);
    }
    need(name)?;
    keyset::set_default(ptype, machine, Some(name))
}

/// `BOOL CryptSetProviderW(LPCWSTR pszProvName, DWORD dwProvType)`: the
/// user's default provider of the type.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetProviderW(name: Ptr, ptype: u32) -> u32 {
    done(set_provider(nt_types::wide(name), ptype, CRYPT_USER_DEFAULT))
}

/// `BOOL CryptSetProviderA(LPCSTR pszProvName, DWORD dwProvType)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetProviderA(name: Ptr, ptype: u32) -> u32 {
    done(ansi(nt_types::wide(name)).and_then(|n| set_provider(n.ptr(), ptype, CRYPT_USER_DEFAULT)))
}

/// `BOOL CryptSetProviderExW(LPCWSTR pszProvName, DWORD dwProvType, DWORD
/// *pdwReserved, DWORD dwFlags)`: set or delete the computer's or the user's
/// default provider.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetProviderExW(name: Ptr, ptype: u32, reserved: Ptr, flags: u32) -> u32 {
    if reserved != 0 {
        return fail(capi::ERROR_INVALID_PARAMETER);
    }
    done(set_provider(nt_types::wide(name), ptype, flags))
}

/// `BOOL CryptSetProviderExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetProviderExA(name: Ptr, ptype: u32, reserved: Ptr, flags: u32) -> u32 {
    if reserved != 0 {
        return fail(capi::ERROR_INVALID_PARAMETER);
    }
    done(ansi(nt_types::wide(name)).and_then(|n| set_provider(n.ptr(), ptype, flags)))
}

fn default_provider(a: Listed, wide: bool) -> Result<(), u32> {
    let len = nt_types::wide(a.len);
    if a.reserved != 0 || len == 0 {
        return Err(capi::ERROR_INVALID_PARAMETER);
    }
    let machine = match a.flags {
        CRYPT_MACHINE_DEFAULT => true,
        // Taken without a flag too (native run 52106714478); that the user's
        // comes first then is inferred (D1417).
        CRYPT_USER_DEFAULT | 0 => false,
        _ => return Err(capi::NTE_BAD_FLAGS),
    };
    if !(1..=999).contains(&a.index) {
        return Err(capi::NTE_BAD_PROV_TYPE);
    }
    let data = nt_types::wide(a.name);
    // The user's, else the computer's, else the one Windows ships with.
    let set = if machine { None } else { keyset::default(a.index, false) };
    let Some(name) = set.or_else(|| keyset::default(a.index, true)) else {
        if !matches!(a.index, capi::PROV_RSA_FULL | capi::PROV_RSA_AES) {
            return Err(capi::NTE_PROV_TYPE_NOT_DEF);
        }
        let (n, _) = capi::PROVIDERS[capi::default_provider(a.index)];
        return give_name(data, len, n, wide);
    };
    let mut b = [0u8; 2 * 261];
    let unit = if wide { 2 } else { 1 };
    for (i, &u) in name.iter().take(260).enumerate() {
        match wide {
            true => b[2 * i..2 * i + 2].copy_from_slice(&u.to_le_bytes()),
            false => b[i] = rtl::cp1252::from_unicode(u).unwrap_or(b'?'),
        }
    }
    give(data, len, &b[..unit * (name.len().min(260) + 1)]).map(drop)
}

/// `BOOL CryptGetDefaultProviderW(DWORD dwProvType, DWORD *pdwReserved, DWORD
/// dwFlags, LPWSTR pszProvName, DWORD *pcbProvName)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetDefaultProviderW(ptype: u32, reserved: Ptr, flags: u32, name: Ptr, len: Ptr) -> u32 {
    done(default_provider(Listed { index: ptype, reserved, flags, ptype: 0, name, len }, true))
}

/// `BOOL CryptGetDefaultProviderA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetDefaultProviderA(ptype: u32, reserved: Ptr, flags: u32, name: Ptr, len: Ptr) -> u32 {
    done(default_provider(Listed { index: ptype, reserved, flags, ptype: 0, name, len }, false))
}

/// The provider of live context `h`, for the key functions.
pub fn provider(h: u64) -> Result<usize, u32> {
    contexts(|c| c.provider_of(h)).ok_or(capi::NTE_BAD_UID)
}

/// `CryptGenKey`'s and `CryptImportKey`'s flags on context `h`, for a key
/// `pair` or a session key.
pub fn key_flags(h: u64, flags: u32, pair: bool) -> Result<(), u32> {
    keys::check_flags(flags, keyset::silent(h), pair)
}
