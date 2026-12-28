//! Hive files (D308): keys that are loaded from a file, restored from one and saved to one.

use core::sync::atomic::{AtomicU32, Ordering};

use nt_types::file::{access as acc, attribute, disposition, options as opt, share};

use super::key::{Key, OpenKey, below, joined, name_of, with_path};
use super::value::{Form, name};
use crate::answer::*;
use crate::handle::HKey;
use crate::nt::{self, Create, NtPath, OBJ_CASE_INSENSITIVE, imports as ntdll};
use crate::owned::File;
use crate::ptr::{self, GuestPtr};
use crate::text::{Text, Units, ptr_of, touch_out};
use crate::touch;

/// `REG_PROCESS_APPKEY`.
const PROCESS_APPKEY: u32 = 1;
/// `REG_APP_HIVE` and `REG_PROCESS_PRIVATE`, of `NtLoadKeyEx`.
const APP_HIVE: u32 = 0x10;
const PROCESS_PRIVATE: u32 = 0x20;
/// The formats of `NtSaveKeyEx`: `REG_STANDARD_FORMAT` and `REG_LATEST_FORMAT`.
const STANDARD_FORMAT: u32 = 1;
const LATEST_FORMAT: u32 = 2;
const NO_COMPRESSION: u32 = 4;

/// The NT path of the hive file that the program names.
fn hive_path<T: Form>(file: GuestPtr<T>) -> R<NtPath> {
    NtPath::new(ptr_of(&Text::optional(file)?)).map_err(of_status)
}

/// The full name of `sub` below `key`, or of `key` itself without a name.
fn place<T: Form>(key: HKey, sub: GuestPtr<T>) -> R<Units> {
    let sub = name(sub)?;
    below(&name_of(Key::of(key)?.handle())?, sub.units())
}

fn load<T: Form>(key: HKey, sub: GuestPtr<T>, file: GuestPtr<T>) -> R<()> {
    given(sub)?;
    given(file)?;
    touch!(sub, file);
    let (place, mut file) = (place(key, sub)?, hive_path(file)?);
    let mut file = file.attributes(OBJ_CASE_INSENSITIVE);
    with_path(&place, |place| ntdll::NtLoadKey(place, GuestPtr::of(&mut file)))
}

/// `LSTATUS RegLoadKeyW(HKEY hKey, LPCWSTR lpSubKey, LPCWSTR lpFile)`: the hive becomes
/// `hKey\lpSubKey`, directly below MACHINE or USER (run r6).
#[unsafe(no_mangle)]
pub extern "system" fn RegLoadKeyW(key: HKey, sub: GuestPtr<u16>, file: GuestPtr<u16>) -> Win32 {
    load(key, sub, file).into()
}

/// `LSTATUS RegLoadKeyA(HKEY hKey, LPCSTR lpSubKey, LPCSTR lpFile)`
#[unsafe(no_mangle)]
pub extern "system" fn RegLoadKeyA(key: HKey, sub: GuestPtr<u8>, file: GuestPtr<u8>) -> Win32 {
    load(key, sub, file).into()
}

fn unload<T: Form>(key: HKey, sub: GuestPtr<T>) -> R<()> {
    touch!(sub);
    with_path(&place(key, sub)?, ntdll::NtUnloadKey)
}

/// `LSTATUS RegUnLoadKeyW(HKEY hKey, LPCWSTR lpSubKey)`: the hive that `RegLoadKeyW` has made
/// `hKey\lpSubKey`, or `hKey` itself without a name (D1281). Any handle still open in it is
/// `ERROR_ACCESS_DENIED`.
#[unsafe(no_mangle)]
pub extern "system" fn RegUnLoadKeyW(key: HKey, sub: GuestPtr<u16>) -> Win32 {
    unload(key, sub).into()
}

/// `LSTATUS RegUnLoadKeyA(HKEY hKey, LPCSTR lpSubKey)` (D1281)
#[unsafe(no_mangle)]
pub extern "system" fn RegUnLoadKeyA(key: HKey, sub: GuestPtr<u8>) -> Win32 {
    unload(key, sub).into()
}

/// How many hives have been loaded for the process's own use.
static APP_HIVES: AtomicU32 = AtomicU32::new(0);

/// `\REGISTRY\A\{GUID}`, with a GUID of its own for each load.
fn app_place() -> R<Units> {
    const START: [u16; 13] = nt::units(r"\REGISTRY\A\{");
    let nth = u64::from(APP_HIVES.fetch_add(1, Ordering::Relaxed));
    let seed = ptr::rdtsc_ordered() ^ nth << 40 ^ ptr::peb().addr();
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut guid = nt::units::<37>("00000000-0000-0000-0000-000000000000}");
    for digit in guid.iter_mut().filter(|digit| **digit == u16::from(b'0')) {
        x = x.rotate_left(4) ^ (x >> 7).wrapping_mul(31);
        *digit = b"0123456789ABCDEF"[(x & 15) as usize].into();
    }
    joined(&[&START, &guid])
}

fn load_app<T: Form>(file: GuestPtr<T>, out: GuestPtr<HKey>, access: u32, options: u32, reserved: u32) -> R<()> {
    if file.is_null() || out.is_null() || reserved != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    touch!(file);
    touch_out(out);
    // Of an empty name the function says that the argument is wrong (run B30).
    if file.read() == T::default() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let (place, mut file) = (app_place()?, hive_path(file)?);
    let mut file = file.attributes(OBJ_CASE_INSENSITIVE);
    let flags = APP_HIVE | if options & PROCESS_APPKEY != 0 { PROCESS_PRIVATE } else { 0 };
    let mut key = HKey::NULL;
    with_path(&place, |place| {
        let (file, key) = (GuestPtr::of(&mut file), GuestPtr::of(&mut key));
        ntdll::NtLoadKeyEx(place, file, flags, HKey::NULL, crate::handle::Handle::NULL, access, key, GuestPtr::null())
    })?;
    out.write(OpenKey::new(key).into_handle());
    Ok(())
}

/// `LSTATUS RegLoadAppKeyW(LPCWSTR lpFile, PHKEY phkResult, REGSAM samDesired,
/// DWORD dwOptions, DWORD Reserved)`: the key is `\REGISTRY\A\{GUID}` (run r4).
#[unsafe(no_mangle)]
pub extern "system" fn RegLoadAppKeyW(
    file: GuestPtr<u16>,
    out: GuestPtr<HKey>,
    access: u32,
    options: u32,
    reserved: u32,
) -> Win32 {
    load_app(file, out, access, options, reserved).into()
}

/// `LSTATUS RegLoadAppKeyA(LPCSTR lpFile, PHKEY phkResult, REGSAM samDesired,
/// DWORD dwOptions, DWORD Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn RegLoadAppKeyA(
    file: GuestPtr<u8>,
    out: GuestPtr<HKey>,
    access: u32,
    options: u32,
    reserved: u32,
) -> Win32 {
    load_app(file, out, access, options, reserved).into()
}

/// Open the hive file that the program names, or make it, which must not be there yet, when
/// it is `new`.
fn hive_file<T: Form>(file: GuestPtr<T>, new: bool) -> R<File> {
    let (access, disposition) =
        if new { (acc::GENERIC_WRITE, disposition::FILE_CREATE) } else { (acc::GENERIC_READ, disposition::FILE_OPEN) };
    let create = Create {
        access: access | acc::SYNCHRONIZE,
        attributes: attribute::NORMAL,
        share: if new { 0 } else { share::READ },
        disposition,
        options: opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_NON_DIRECTORY_FILE,
    };
    let mut path = hive_path(file)?;
    create.file(&mut path.attributes(OBJ_CASE_INSENSITIVE)).map(|(file, _)| file).map_err(of_status)
}

fn restore<T: Form>(key: HKey, file: GuestPtr<T>, flags: u32) -> R<()> {
    touch!(file);
    let key = Key::of(key)?;
    check(ntdll::NtRestoreKey(key.handle(), hive_file(file, false)?.handle(), flags))
}

/// `LSTATUS RegRestoreKeyW(HKEY hKey, LPCWSTR lpFile, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn RegRestoreKeyW(key: HKey, file: GuestPtr<u16>, flags: u32) -> Win32 {
    restore(key, file, flags).into()
}

/// `LSTATUS RegRestoreKeyA(HKEY hKey, LPCSTR lpFile, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn RegRestoreKeyA(key: HKey, file: GuestPtr<u8>, flags: u32) -> Win32 {
    restore(key, file, flags).into()
}

/// Save the key to a new file. The file is made before the format is looked at, and a format
/// that is refused leaves it (run r7 `hive-save-bad-flags`: the next save to it is
/// `ERROR_ALREADY_EXISTS`).
fn save<T: Form>(key: HKey, file: GuestPtr<T>, flags: u32) -> R<()> {
    const COMPRESSED_NOT: u32 = LATEST_FORMAT | NO_COMPRESSION;
    touch!(file);
    let key = Key::of(key)?;
    let file = hive_file(file, true)?;
    let format = match flags {
        STANDARD_FORMAT => STANDARD_FORMAT,
        LATEST_FORMAT | COMPRESSED_NOT => LATEST_FORMAT,
        _ => return Err(Win32::INVALID_PARAMETER),
    };
    check(ntdll::NtSaveKeyEx(key.handle(), file.handle(), format))
}

/// `LSTATUS RegSaveKeyExW(HKEY hKey, LPCWSTR lpFile, const LPSECURITY_ATTRIBUTES
/// lpSecurityAttributes, DWORD Flags)`: `REG_STANDARD_FORMAT` or `REG_LATEST_FORMAT`, the
/// latter with or without `REG_NO_COMPRESSION`; a file that is there is
/// `ERROR_ALREADY_EXISTS` (run r4).
#[unsafe(no_mangle)]
pub extern "system" fn RegSaveKeyExW(
    key: HKey,
    file: GuestPtr<u16>,
    _security: GuestPtr<nt_types::abi::SecurityAttributes>,
    flags: u32,
) -> Win32 {
    save(key, file, flags).into()
}

/// `LSTATUS RegSaveKeyExA(HKEY hKey, LPCSTR lpFile, const LPSECURITY_ATTRIBUTES
/// lpSecurityAttributes, DWORD Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSaveKeyExA(
    key: HKey,
    file: GuestPtr<u8>,
    _security: GuestPtr<nt_types::abi::SecurityAttributes>,
    flags: u32,
) -> Win32 {
    save(key, file, flags).into()
}
