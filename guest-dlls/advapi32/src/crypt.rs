//! The CryptoAPI's contexts, providers, hashes and random numbers (D738,
//! D747, D904, D1309). The keys are in `cryptkey.rs`, the containers in
//! `keyset.rs`; the rules are `cng::capi`'s, tested on the host.

use cng::capi::{self, Action, keys};
use guest_common::sync::SpinLock;
use nt_types::abi::HmacInfo;

use crate::error::{self, Win32, done, fail};
use crate::handle::{HCryptHash, HCryptKey, HCryptProv};
use crate::imports as k;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::store::{Text, Units, Wide};
use crate::{cryptkey, keyset};

/// The process's contexts (`cng::capi::Contexts`): a handle is a number.
static CONTEXTS: SpinLock<capi::Contexts> = SpinLock::new(capi::Contexts::new());

/// The process's hash objects (`cng::capi::Hashes`): a handle is a number.
/// Taken after `CONTEXTS` when both are held.
static HASHES: SpinLock<capi::Hashes> = SpinLock::new(capi::Hashes::new());

pub fn contexts<R>(f: impl FnOnce(&mut capi::Contexts) -> R) -> R {
    CONTEXTS.with(f)
}

pub fn hashes<R>(f: impl FnOnce(&mut capi::Hashes) -> R) -> R {
    HASHES.with(f)
}

/// Work on context `h`, with the number it has in crates/cng's table.
fn context_of<R>(h: HCryptProv, f: impl FnOnce(&mut capi::Contexts, u64) -> R) -> R {
    contexts(|c| f(c, h.wide())) // raw-address: the key in that table
}

/// Work on hash `h`, likewise.
fn hash<R>(h: HCryptHash, f: impl FnOnce(&mut capi::Hashes, u64) -> R) -> R {
    hashes(|t| f(t, h.wide())) // raw-address: the key in that table
}

/// The error for a NULL pointer an answer or a value needs.
pub fn need<T>(p: GuestPtr<T>) -> Result<(), Win32> {
    if p.is_null() { Err(Win32::INVALID_PARAMETER) } else { Ok(()) }
}

/// The type's default provider's name, when one was set (`CryptSetProvider`)
/// and the type is one minwine has.
fn default_name(ptype: u32) -> Result<Option<Units>, Win32> {
    if matches!(ptype, capi::PROV_RSA_FULL | capi::PROV_RSA_AES) { keyset::default(ptype, true) } else { Ok(None) }
}

fn acquire(
    out: GuestPtr<HCryptProv>,
    container: Text,
    provider: GuestPtr<u16>,
    ptype: u32,
    flags: u32,
) -> Result<(), Win32> {
    if flags & capi::CRYPT_DELETEKEYSET == 0 {
        need(out)?;
    }
    let set = if provider.is_null() { default_name(ptype)? } else { None };
    let mut read = |i: usize| match &set {
        Some(s) => s.get(i).copied().unwrap_or(0),
        None => provider.add(i).read(),
    };
    let named = !provider.is_null() || set.is_some();
    /// More units than the name of any provider has.
    const LONGEST: usize = 260;
    Text::Wide(provider).touch(LONGEST);
    // Read once; a name that is too long is an error only where one is used.
    let container = container.copy(keyset::LONGEST, error::NTE_BAD_KEYSET_PARAM);
    let given = !matches!(&container, Ok(c) if c.as_ref().is_none_or(|c| c.is_empty()));
    let (action, opened) =
        capi::acquire_action(named.then_some(&mut read as &mut dyn FnMut(usize) -> u16), given, ptype, flags)
            .map_err(Win32)?;
    let machine = flags & capi::CRYPT_MACHINE_KEYSET != 0;
    let name = if action == Action::Verify { None } else { Some(keyset::name(container?)?) };
    match (&name, action) {
        (Some(n), Action::Open) => keyset::exists(n, machine)?,
        (Some(n), Action::Create) => keyset::create(n, machine)?,
        (Some(n), Action::Delete) => return keyset::delete(n, machine),
        _ => {}
    }
    let h = HCryptProv::from_wide(contexts(|c| c.open_provider(opened)).map_err(Win32)?);
    let silent = flags & (capi::CRYPT_SILENT | capi::CRYPT_VERIFYCONTEXT) != 0;
    if let Err(e) = keyset::attach(h, name.as_deref(), machine, silent) {
        context_of(h, |c, h| c.close(h));
        return Err(e);
    }
    out.write(h);
    // A success leaves no error, whatever there was before (native run
    // 52106714478, D1417).
    k::SetLastError(Win32::SUCCESS);
    Ok(())
}

/// `BOOL CryptAcquireContextW(HCRYPTPROV *phProv, LPCWSTR szContainer,
/// LPCWSTR szProvider, DWORD dwProvType, DWORD dwFlags)` (D738 item 6,
/// D1309).
#[unsafe(no_mangle)]
pub extern "system" fn CryptAcquireContextW(
    out: GuestPtr<HCryptProv>,
    container: GuestPtr<u16>,
    provider: GuestPtr<u16>,
    ptype: u32,
    flags: u32,
) -> u32 {
    done(acquire(out, container.into(), provider, ptype, flags))
}

/// The UTF-16 copy of an ANSI string argument.
fn ansi(s: GuestPtr<u8>) -> Result<Wide, Win32> {
    Wide::from_ansi(s).map_err(|_| error::NTE_NO_MEMORY)
}

/// `BOOL CryptAcquireContextA(...)`: the names in code page 1252 (D48).
#[unsafe(no_mangle)]
pub extern "system" fn CryptAcquireContextA(
    out: GuestPtr<HCryptProv>,
    container: GuestPtr<u8>,
    provider: GuestPtr<u8>,
    ptype: u32,
    flags: u32,
) -> u32 {
    done(ansi(provider).and_then(|p| acquire(out, container.into(), p.ptr(), ptype, flags)))
}

/// `BOOL CryptReleaseContext(HCRYPTPROV hProv, DWORD dwFlags)`: a nonzero
/// `dwFlags` still releases the context, then fails (Learn). The context
/// goes with its last reference.
#[unsafe(no_mangle)]
pub extern "system" fn CryptReleaseContext(h: HCryptProv, flags: u32) -> u32 {
    // Its hashes are orphaned with it (D747 §7) and its key set leaves the
    // slot before the lock does: the next context may take the slot at once.
    let released = contexts(|c| {
        let ctx = h.wide(); // raw-address: the key in crates/cng's tables
        let last = c.release(ctx)?;
        if last {
            hashes(|t| t.orphan(ctx));
        }
        Some(last.then(|| keyset::detach(h)))
    });
    if released.is_none() {
        return fail(error::NTE_BAD_UID);
    }
    drop(released);
    if flags != 0 { fail(error::NTE_BAD_FLAGS) } else { 1 }
}

/// `BOOL CryptContextAddRef(HCRYPTPROV hProv, DWORD *pdwReserved, DWORD
/// dwFlags)`: one more `CryptReleaseContext` before the context goes.
#[unsafe(no_mangle)]
pub extern "system" fn CryptContextAddRef(h: HCryptProv, reserved: GuestPtr<u32>, flags: u32) -> u32 {
    if !reserved.is_null() || flags != 0 {
        return fail(Win32::INVALID_PARAMETER);
    }
    if context_of(h, |c, h| c.add_ref(h)) { 1 } else { fail(error::NTE_BAD_UID) }
}

/// Fill `b` with random bytes.
pub fn random(b: &mut [u8]) {
    k::ProcessPrng(ptr::start_of_mut(b), b.len() as u64);
}

/// `BOOL CryptGenRandom(HCRYPTPROV hProv, DWORD dwLen, BYTE *pbBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptGenRandom(h: HCryptProv, len: u32, buffer: GuestPtr<u8>) -> u32 {
    if !live(h) {
        return fail(error::NTE_BAD_UID);
    }
    k::ProcessPrng(buffer, u64::from(len))
}

/// Is `h` an open context?
fn live(h: HCryptProv) -> bool {
    context_of(h, |c, h| c.live(h))
}

// ---------------------------------------------------------------------------
// Hashing (D747, D1309).

/// `BOOL CryptCreateHash(HCRYPTPROV hProv, ALG_ID Algid, HCRYPTKEY hKey,
/// DWORD dwFlags, HCRYPTHASH *phHash)` (D747 §3).
#[unsafe(no_mangle)]
pub extern "system" fn CryptCreateHash(
    prov: HCryptProv,
    alg: u32,
    key: HCryptKey,
    flags: u32,
    out: GuestPtr<HCryptHash>,
) -> u32 {
    done(need(out).and_then(|()| {
        let session = !key.is_null() && cryptkey::is_session(key);
        let (ctx, key) = (prov.wide(), key.wide()); // raw-address: the keys in crates/cng's tables
        let h = contexts(|c| hashes(|t| t.create(ctx, c.kind(ctx), alg, key, session, flags))).map_err(Win32)?;
        out.write(HCryptHash::from_wide(h));
        Ok(())
    }))
}

/// Add `data` to hash `h`.
pub fn update(h: HCryptHash, data: &[u8]) -> Result<(), Win32> {
    hash(h, |t, h| t.update(h, data)).map_err(Win32)
}

/// Check the hash `h` that a call is about to feed.
pub fn check(h: HCryptHash, flags: u32) -> Result<(), Win32> {
    hash(h, |t, h| t.check_data(h, flags)).map_err(Win32)
}

/// The context of hash `h`.
pub fn context(h: HCryptHash) -> Result<HCryptProv, Win32> {
    hash(h, |t, h| t.context(h)).map(HCryptProv::from_wide).map_err(Win32)
}

/// The algorithm and the value of hash `h`, which is finished.
pub fn value(h: HCryptHash) -> Result<(u32, capi::Param), Win32> {
    hash(h, |t, h| t.value(h)).map(|(alg, _, v)| (alg, v)).map_err(Win32)
}

/// The key of the HMAC `h` of the table `t`.
fn key_of(t: &mut capi::Hashes, h: u64) -> Result<HCryptKey, u32> {
    t.hmac_key(h).map(HCryptKey::from_wide)
}

fn hmac_key(h: HCryptHash) -> Result<HCryptKey, Win32> {
    hash(h, key_of).map_err(Win32)
}

/// Hash the program's `data`, copied in 1 KiB pieces, none of them read
/// under the lock.
fn hash_guest(h: HCryptHash, data: GuestSlice<u8>) -> Result<(), Win32> {
    let mut piece = [0u8; 1024];
    for part in data.chunks(piece.len()) {
        let copy = &mut piece[..part.len()];
        part.read_into(copy);
        update(h, copy)?;
    }
    Ok(())
}

/// `BOOL CryptHashData(HCRYPTHASH hHash, const BYTE *pbData, DWORD
/// dwDataLen, DWORD dwFlags)` (D747 §4).
#[unsafe(no_mangle)]
pub extern "system" fn CryptHashData(h: HCryptHash, data: GuestPtr<u8>, len: u32, flags: u32) -> u32 {
    done(check(h, flags).and_then(|()| hash_guest(h, GuestSlice::new(data, len as usize))))
}

/// `BOOL CryptHashSessionKey(HCRYPTHASH hHash, HCRYPTKEY hKey, DWORD
/// dwFlags)`: the key's bytes, most significant first, or as they are kept
/// with `CRYPT_LITTLE_ENDIAN` (Learn). Its salt is not hashed (native run
/// 52146788941, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn CryptHashSessionKey(h: HCryptHash, key: HCryptKey, flags: u32) -> u32 {
    const CRYPT_LITTLE_ENDIAN: u32 = 1;
    done(context(h).and_then(|_| {
        if flags & !CRYPT_LITTLE_ENDIAN != 0 {
            return Err(error::NTE_BAD_FLAGS);
        }
        let mut b = cryptkey::session_bytes(key)?;
        if flags == 0 {
            b.reverse();
        }
        update(h, &b)
    }))
}

/// `BOOL CryptDuplicateHash(HCRYPTHASH hHash, DWORD *pdwReserved, DWORD
/// dwFlags, HCRYPTHASH *phHash)`: a second hash in the same state.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDuplicateHash(
    h: HCryptHash,
    reserved: GuestPtr<u32>,
    flags: u32,
    out: GuestPtr<HCryptHash>,
) -> u32 {
    if !reserved.is_null() || flags != 0 || out.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let copy = hash(h, |t, h| t.duplicate(h)).map_err(Win32);
    done(copy.map(|n| out.write(HCryptHash::from_wide(n))))
}

/// `BOOL CryptGetHashParam(HCRYPTHASH hHash, DWORD dwParam, BYTE *pbData,
/// DWORD *pdwDataLen, DWORD dwFlags)` (D747 §5).
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetHashParam(
    h: HCryptHash,
    param: u32,
    data: GuestPtr<u8>,
    len: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    done(need(len).and_then(|()| {
        let value = hash(h, |t, h| t.param(h, param, flags)).map_err(Win32)?;
        give(data, len, &value.bytes[..value.len]).map(drop)
    }))
}

/// `BOOL CryptDestroyHash(HCRYPTHASH hHash)` (D747 §6).
#[unsafe(no_mangle)]
pub extern "system" fn CryptDestroyHash(h: HCryptHash) -> u32 {
    done(hash(h, |t, h| t.destroy(h)).map_err(Win32))
}

/// `HMAC_INFO`'s bytes: the algorithm, then the inner and the outer string,
/// each a pointer and a count.
fn hmac_info(h: HCryptHash, info: GuestPtr<HmacInfo>) -> Result<(), Win32> {
    let handle = hmac_key(h)?;
    let info = info.read();
    let mut pads = [[0u8; 128]; 2];
    let mut lens = [None; 2];
    for (i, (p, n)) in [(info.inner, info.inner_len), (info.outer, info.outer_len)].into_iter().enumerate() {
        let (p, n) = (ptr::field_at::<u8>(p), n as usize);
        // A NULL string is the default one (Learn). A count past the
        // longest block is refused before anything is read.
        if !p.is_null() && n != 0 {
            let dst = pads[i].get_mut(..n).ok_or(error::NTE_BAD_LEN)?;
            ptr::read_bytes_into(p, dst);
            lens[i] = Some(n);
        }
    }
    let key = cryptkey::session_material(handle)?;
    let side = |i: usize| lens[i].map(|n| &pads[i][..n]);
    hash(h, |t, h| {
        // Another hash may have the handle by now, with a key of its own.
        if key_of(t, h)? != handle {
            return Err(capi::NTE_BAD_HASH);
        }
        t.set_hmac(h, info.alg, &key, side(0), side(1))
    })
    .map_err(Win32)
}

/// `BOOL CryptSetHashParam(HCRYPTHASH hHash, DWORD dwParam, const BYTE
/// *pbData, DWORD dwFlags)` (D904, D1309): `HP_HASHVAL` sets the value, of
/// the hash's size, and finishes the hash; `HP_HMAC_INFO` chooses an HMAC's
/// hash and its pad strings.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetHashParam(h: HCryptHash, param: u32, data: GuestPtr<u8>, flags: u32) -> u32 {
    done(set_hash_param(h, param, data, flags))
}

fn set_hash_param(h: HCryptHash, param: u32, data: GuestPtr<u8>, flags: u32) -> Result<(), Win32> {
    if flags == 0 && param == capi::HP_HMAC_INFO {
        hmac_key(h)?;
        need(data)?;
        return hmac_info(h, data.cast());
    }
    // The bytes are read before the lock is taken.
    let mut value = [0u8; capi::MAX_HASH];
    let mut size = None;
    if param == capi::HP_HASHVAL
        && flags == 0
        && let Some(n) = hash(h, |t, h| t.size_of(h))
    {
        need(data)?;
        ptr::read_bytes_into(data, &mut value[..n]);
        size = Some(n);
    }
    hash(h, |t, h| {
        // Another hash, of another size, may have the handle by now.
        if size.is_some() && t.size_of(h) != size {
            return Err(capi::NTE_BAD_HASH);
        }
        t.set_param(h, param, flags, |v| v.copy_from_slice(&value[..v.len()]))
    })
    .map_err(Win32)
}

// ---------------------------------------------------------------------------
// Providers (D904, D1309).

/// The size protocol of the CryptoAPI (Learn): `*len` set to
/// `bytes.len()`; with `data` NULL that is all, with a short buffer
/// `ERROR_MORE_DATA`, else the bytes are copied. `Ok(true)` when they were.
pub fn give(data: GuestPtr<u8>, len: GuestPtr<u32>, bytes: &[u8]) -> Result<bool, Win32> {
    let fits = capi::fits(!data.is_null(), len.read(), bytes.len());
    len.write(bytes.len() as u32);
    if fits.map_err(Win32)? {
        ptr::write_bytes(data, bytes);
        return Ok(true);
    }
    Ok(false)
}

/// Where a name goes: the buffer, its size in bytes, and whether the name is
/// in UTF-16.
struct Buffer {
    data: GuestPtr<u8>,
    len: GuestPtr<u32>,
    wide: bool,
}

impl Buffer {
    fn utf16(data: GuestPtr<u16>, len: GuestPtr<u32>) -> Buffer {
        Buffer { data: data.cast(), len, wide: true }
    }

    fn ansi(data: GuestPtr<u8>, len: GuestPtr<u32>) -> Buffer {
        Buffer { data, len, wide: false }
    }

    /// [`give`] of `name`, of at most 260 units, and a NUL.
    fn give(&self, name: impl Iterator<Item = u16>) -> Result<(), Win32> {
        let mut b = [0u8; 2 * 261];
        let mut n = 0;
        for u in name.take(260) {
            match self.wide {
                true => b[2 * n..2 * n + 2].copy_from_slice(&u.to_le_bytes()),
                false => b[n] = rtl::cp1252::from_unicode(u).unwrap_or(b'?'),
            }
            n += 1;
        }
        give(self.data, self.len, &b[..if self.wide { 2 } else { 1 } * (n + 1)]).map(drop)
    }
}

/// Entry `index` of a list: its name and its type.
type Get = fn(u32, bool, u32) -> Result<(&'static str, u32), u32>;

fn listed(
    get: Get,
    index: u32,
    reserved: GuestPtr<u32>,
    flags: u32,
    ptype: GuestPtr<u32>,
    name: Buffer,
) -> Result<(), Win32> {
    need(name.len)?;
    let (n, t) = get(index, !reserved.is_null(), flags).map_err(Win32)?;
    if !ptype.is_null() {
        ptype.write(t);
    }
    name.give(n.bytes().map(u16::from))
}

/// `BOOL CryptEnumProvidersW(DWORD dwIndex, DWORD *pdwReserved, DWORD
/// dwFlags, DWORD *pdwProvType, LPWSTR szProvName, DWORD *pcbProvName)`
/// (D904): the four providers minwine opens, in their registry order;
/// the name's size in bytes with its NUL.
#[unsafe(no_mangle)]
pub extern "system" fn CryptEnumProvidersW(
    i: u32,
    reserved: GuestPtr<u32>,
    flags: u32,
    ptype: GuestPtr<u32>,
    name: GuestPtr<u16>,
    len: GuestPtr<u32>,
) -> u32 {
    done(listed(capi::enum_provider, i, reserved, flags, ptype, Buffer::utf16(name, len)))
}

/// `BOOL CryptEnumProvidersA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptEnumProvidersA(
    i: u32,
    reserved: GuestPtr<u32>,
    flags: u32,
    ptype: GuestPtr<u32>,
    name: GuestPtr<u8>,
    len: GuestPtr<u32>,
) -> u32 {
    done(listed(capi::enum_provider, i, reserved, flags, ptype, Buffer::ansi(name, len)))
}

/// `BOOL CryptEnumProviderTypesW(DWORD dwIndex, DWORD *pdwReserved, DWORD
/// dwFlags, DWORD *pdwProvType, LPWSTR szTypeName, DWORD *pcbTypeName)`: the
/// two types minwine has providers of.
#[unsafe(no_mangle)]
pub extern "system" fn CryptEnumProviderTypesW(
    i: u32,
    reserved: GuestPtr<u32>,
    flags: u32,
    ptype: GuestPtr<u32>,
    name: GuestPtr<u16>,
    len: GuestPtr<u32>,
) -> u32 {
    done(listed(capi::enum_type, i, reserved, flags, ptype, Buffer::utf16(name, len)))
}

/// `BOOL CryptEnumProviderTypesA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptEnumProviderTypesA(
    i: u32,
    reserved: GuestPtr<u32>,
    flags: u32,
    ptype: GuestPtr<u32>,
    name: GuestPtr<u8>,
    len: GuestPtr<u32>,
) -> u32 {
    done(listed(capi::enum_type, i, reserved, flags, ptype, Buffer::ansi(name, len)))
}

/// `BOOL CryptGetProvParam(HCRYPTPROV hProv, DWORD dwParam, BYTE *pbData,
/// DWORD *pdwDataLen, DWORD dwFlags)` (D904, D1309).
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetProvParam(
    prov: HCryptProv,
    param: u32,
    data: GuestPtr<u8>,
    len: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    done(prov_param(prov, param, data, len, flags))
}

fn prov_param(prov: HCryptProv, param: u32, data: GuestPtr<u8>, len: GuestPtr<u32>, flags: u32) -> Result<(), Win32> {
    need(len)?;
    if !live(prov) {
        return Err(error::NTE_BAD_UID);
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
            let get = |advance| context_of(prov, |c, h| c.prov_param(h, param, flags, advance)).map_err(Win32);
            let (bytes, n) = get(false)?.bytes();
            let given = give(data, len, &bytes[..n])?;
            if given && matches!(param, capi::PP_ENUMALGS | capi::PP_ENUMALGS_EX) {
                let _ = get(true);
            }
            Ok(())
        }
    }
}

/// The parameters about the context's key container. A verification
/// context has no container: `NTE_BAD_TYPE` for its name, and an empty unique
/// name (native run 52150693778, D1421).
fn container_param(
    prov: HCryptProv,
    param: u32,
    data: GuestPtr<u8>,
    len: GuestPtr<u32>,
    flags: u32,
) -> Result<(), Win32> {
    let allowed = if param == capi::PP_ENUMCONTAINERS { capi::CRYPT_FIRST | capi::CRYPT_MACHINE_KEYSET } else { 0 };
    if flags & !allowed != 0 {
        return Err(error::NTE_BAD_FLAGS);
    }
    let (name, machine) = keyset::named(prov)?;
    let ansi = |units: &[u16]| {
        let mut b = [0u8; keyset::LONGEST + 1];
        b.iter_mut().zip(units).for_each(|(b, &u)| *b = rtl::cp1252::from_unicode(u).unwrap_or(b'?'));
        give(data, len, &b[..units.len() + 1])
    };
    match param {
        capi::PP_KEYSET_TYPE => {
            let v = if machine { capi::CRYPT_MACHINE_KEYSET } else { 0 };
            give(data, len, &v.to_le_bytes()).map(drop)
        }
        capi::PP_KEYSPEC => give(data, len, &(capi::AT_KEYEXCHANGE | capi::AT_SIGNATURE).to_le_bytes()).map(drop),
        capi::PP_ENUMCONTAINERS => {
            let first = flags & capi::CRYPT_FIRST != 0;
            let (name, position) = keyset::enumerate(prov, flags & capi::CRYPT_MACHINE_KEYSET != 0, first)?;
            // Without a buffer: the longest name, which any fits (Learn).
            if data.is_null() {
                len.write(keyset::LONGEST as u32 + 1);
                return Ok(());
            }
            if ansi(&name)? { position.advance() } else { Ok(()) }
        }
        capi::PP_UNIQUE_CONTAINER if name.is_none() => ansi(&[]).map(drop),
        _ => ansi(&name.ok_or(error::NTE_BAD_TYPE)?).map(drop),
    }
}

/// `BOOL CryptSetProvParam(HCRYPTPROV hProv, DWORD dwParam, const BYTE
/// *pbData, DWORD dwFlags)`: `PP_CLIENT_HWND` is taken and has no effect, as
/// no provider here shows a window; `PP_DELETEKEY` deletes the pair the flag
/// names. The others (security descriptors, PINs, prompts) are
/// `NTE_BAD_TYPE` (`limit capi-prov-params`).
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetProvParam(prov: HCryptProv, param: u32, data: GuestPtr<u8>, flags: u32) -> u32 {
    const PP_CLIENT_HWND: u32 = 1;
    const PP_DELETEKEY: u32 = 24;
    done(match param {
        // "Set hProv to NULL" for the window (Learn).
        PP_CLIENT_HWND => need(data),
        _ if !live(prov) => Err(error::NTE_BAD_UID),
        PP_DELETEKEY if matches!(flags, capi::AT_KEYEXCHANGE | capi::AT_SIGNATURE) => keyset::delete_pair(prov, flags),
        PP_DELETEKEY => Err(error::NTE_BAD_FLAGS),
        _ => Err(error::NTE_BAD_TYPE),
    })
}

const CRYPT_MACHINE_DEFAULT: u32 = 1;
const CRYPT_USER_DEFAULT: u32 = 2;
const CRYPT_DELETE_DEFAULT: u32 = 4;

fn set_provider(name: Text, ptype: u32, flags: u32) -> Result<(), Win32> {
    let machine = match flags & !CRYPT_DELETE_DEFAULT {
        CRYPT_MACHINE_DEFAULT => true,
        CRYPT_USER_DEFAULT => false,
        _ => return Err(error::NTE_BAD_FLAGS),
    };
    // Types run from 1 to 999 (Learn, `CryptSetProvider`).
    if !(1..=999).contains(&ptype) {
        return Err(error::NTE_BAD_PROV_TYPE);
    }
    if flags & CRYPT_DELETE_DEFAULT != 0 {
        return keyset::set_default(ptype, machine, None);
    }
    let name = name.copy(keyset::LONGEST, Win32::INVALID_PARAMETER)?.ok_or(Win32::INVALID_PARAMETER)?;
    keyset::set_default(ptype, machine, Some(&name))
}

/// `BOOL CryptSetProviderW(LPCWSTR pszProvName, DWORD dwProvType)`: the
/// user's default provider of the type.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetProviderW(name: GuestPtr<u16>, ptype: u32) -> u32 {
    done(set_provider(name.into(), ptype, CRYPT_USER_DEFAULT))
}

/// `BOOL CryptSetProviderA(LPCSTR pszProvName, DWORD dwProvType)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetProviderA(name: GuestPtr<u8>, ptype: u32) -> u32 {
    done(set_provider(name.into(), ptype, CRYPT_USER_DEFAULT))
}

/// `BOOL CryptSetProviderExW(LPCWSTR pszProvName, DWORD dwProvType, DWORD
/// *pdwReserved, DWORD dwFlags)`: set or delete the computer's or the user's
/// default provider.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetProviderExW(
    name: GuestPtr<u16>,
    ptype: u32,
    reserved: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    if !reserved.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    done(set_provider(name.into(), ptype, flags))
}

/// `BOOL CryptSetProviderExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetProviderExA(name: GuestPtr<u8>, ptype: u32, reserved: GuestPtr<u32>, flags: u32) -> u32 {
    if !reserved.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    done(set_provider(name.into(), ptype, flags))
}

fn default_provider(ptype: u32, reserved: GuestPtr<u32>, flags: u32, name: Buffer) -> Result<(), Win32> {
    if !reserved.is_null() || name.len.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let machine = match flags {
        CRYPT_MACHINE_DEFAULT => true,
        // Taken without a flag too (native run 52106714478); that the user's
        // comes first then is inferred (D1417).
        CRYPT_USER_DEFAULT | 0 => false,
        _ => return Err(error::NTE_BAD_FLAGS),
    };
    if !(1..=999).contains(&ptype) {
        return Err(error::NTE_BAD_PROV_TYPE);
    }
    // The user's, else the computer's, else the one Windows ships with.
    if let Some(set) = keyset::default(ptype, !machine)? {
        return name.give(set.iter().copied());
    }
    if !matches!(ptype, capi::PROV_RSA_FULL | capi::PROV_RSA_AES) {
        return Err(error::NTE_PROV_TYPE_NOT_DEF);
    }
    let (n, _) = capi::PROVIDERS[capi::default_provider(ptype)];
    name.give(n.bytes().map(u16::from))
}

/// `BOOL CryptGetDefaultProviderW(DWORD dwProvType, DWORD *pdwReserved, DWORD
/// dwFlags, LPWSTR pszProvName, DWORD *pcbProvName)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetDefaultProviderW(
    ptype: u32,
    reserved: GuestPtr<u32>,
    flags: u32,
    name: GuestPtr<u16>,
    len: GuestPtr<u32>,
) -> u32 {
    done(default_provider(ptype, reserved, flags, Buffer::utf16(name, len)))
}

/// `BOOL CryptGetDefaultProviderA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetDefaultProviderA(
    ptype: u32,
    reserved: GuestPtr<u32>,
    flags: u32,
    name: GuestPtr<u8>,
    len: GuestPtr<u32>,
) -> u32 {
    done(default_provider(ptype, reserved, flags, Buffer::ansi(name, len)))
}

/// The provider of live context `h`, for the key functions.
pub fn provider(h: HCryptProv) -> Result<usize, Win32> {
    context_of(h, |c, h| c.provider_of(h)).ok_or(error::NTE_BAD_UID)
}

/// `CryptGenKey`'s and `CryptImportKey`'s flags on context `h`, for a key
/// `pair` or a session key.
pub fn key_flags(h: HCryptProv, flags: u32, pair: bool) -> Result<(), Win32> {
    keys::check_flags(flags, keyset::silent(h), pair).map_err(Win32)
}
