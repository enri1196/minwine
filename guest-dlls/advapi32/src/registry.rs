//! The registry functions of `api-ms-win-core-registry-l2` (M9 Task 19,
//! D307): the Win 3.1 forms, the transacted forms, remote registries,
//! reflection, replace and the plain save, over kernelbase's l1 functions;
//! and `RegRenameKey` (M11, D1281), which is advapi32's own.

use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, FileTime, ObjectAttributes, SecurityAttributes, UnicodeString};

use crate::error::{BAD_NETPATH, BADKEY, INVALID_TRANSACTION, Win32};
use crate::handle::{HKey, Handle, RegKey};
use crate::imports as k;
use crate::ptr::{self, GuestPtr, Pod};
use crate::store::{self, REG_SZ, Text, Wide};

const KEY_ALL_ACCESS: u32 = 0xF003F;
const KEY_QUERY_VALUE: u32 = 0x1;
const KEY_SET_VALUE: u32 = 0x2;

/// Is `s` NULL or an empty string?
fn empty(s: GuestPtr<u16>) -> bool {
    s.is_null() || s.read() == 0
}

/// Answer an ANSI function with its Unicode one `f`, given `s` in UTF-16.
fn with_wide(s: GuestPtr<u8>, f: impl FnOnce(GuestPtr<u16>) -> Win32) -> Win32 {
    match Wide::from_ansi(s) {
        Ok(s) => f(s.ptr()),
        Err(e) => e,
    }
}

// ---------------------------------------------------------------------------
// The Win 3.1 functions (D307, r3 `default-old-*`).

/// `LSTATUS RegOpenKeyW(HKEY hKey, LPCWSTR lpSubKey, PHKEY phkResult)`: NULL or
/// `""` returns the same handle.
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyW(key: HKey, sub: GuestPtr<u16>, out: GuestPtr<HKey>) -> Win32 {
    if out.is_null() {
        return Win32::INVALID_PARAMETER;
    }
    if empty(sub) {
        out.write(key);
        return Win32::SUCCESS;
    }
    k::RegOpenKeyExW(key, sub, 0, KEY_ALL_ACCESS, out)
}

/// `LSTATUS RegOpenKeyA(HKEY hKey, LPCSTR lpSubKey, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyA(key: HKey, sub: GuestPtr<u8>, out: GuestPtr<HKey>) -> Win32 {
    with_wide(sub, |sub| RegOpenKeyW(key, sub, out))
}

/// `LSTATUS RegCreateKeyW(HKEY hKey, LPCWSTR lpSubKey, PHKEY phkResult)`: NULL
/// is `ERROR_BADKEY`.
#[unsafe(no_mangle)]
pub extern "system" fn RegCreateKeyW(key: HKey, sub: GuestPtr<u16>, out: GuestPtr<HKey>) -> Win32 {
    if sub.is_null() || out.is_null() {
        return BADKEY;
    }
    k::RegCreateKeyExW(key, sub, 0, GuestPtr::null(), 0, KEY_ALL_ACCESS, GuestPtr::null(), out, GuestPtr::null())
}

/// `LSTATUS RegCreateKeyA(HKEY hKey, LPCSTR lpSubKey, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegCreateKeyA(key: HKey, sub: GuestPtr<u8>, out: GuestPtr<HKey>) -> Win32 {
    if sub.is_null() || out.is_null() {
        return BADKEY;
    }
    with_wide(sub, |sub| RegCreateKeyW(key, sub, out))
}

/// `LSTATUS RegDeleteKeyW(HKEY hKey, LPCWSTR lpSubKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyW(key: HKey, sub: GuestPtr<u16>) -> Win32 {
    k::RegDeleteKeyExW(key, sub, 0, 0)
}

/// `LSTATUS RegDeleteKeyA(HKEY hKey, LPCSTR lpSubKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyA(key: HKey, sub: GuestPtr<u8>) -> Win32 {
    k::RegDeleteKeyExA(key, sub, 0, 0)
}

/// `LSTATUS RegEnumKeyW(HKEY hKey, DWORD dwIndex, LPWSTR lpName, DWORD cchName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegEnumKeyW(key: HKey, index: u32, name: GuestPtr<u16>, mut cch: u32) -> Win32 {
    let (class, time) = (GuestPtr::null(), GuestPtr::<FileTime>::null());
    k::RegEnumKeyExW(key, index, name, GuestPtr::of(&mut cch), 0, class, GuestPtr::null(), time)
}

/// `LSTATUS RegEnumKeyA(HKEY hKey, DWORD dwIndex, LPSTR lpName, DWORD cchName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegEnumKeyA(key: HKey, index: u32, name: GuestPtr<u8>, mut cch: u32) -> Win32 {
    let (class, time) = (GuestPtr::null(), GuestPtr::<FileTime>::null());
    k::RegEnumKeyExA(key, index, name, GuestPtr::of(&mut cch), 0, class, GuestPtr::null(), time)
}

/// The key a function works on: the one it is given, or a subkey opened for
/// it.
enum Subject {
    Given(HKey),
    Opened(RegKey),
}

impl Subject {
    fn handle(&self) -> HKey {
        match self {
            Subject::Given(key) => *key,
            Subject::Opened(key) => key.handle(),
        }
    }
}

/// `key\sub`, or `key` without a `sub`.
fn subject(
    key: HKey,
    sub: GuestPtr<u16>,
    open: impl FnOnce(HKey, GuestPtr<u16>) -> Result<RegKey, Win32>,
) -> Result<Subject, Win32> {
    if empty(sub) { Ok(Subject::Given(key)) } else { open(key, sub).map(Subject::Opened) }
}

/// `RegQueryValueExW` or `RegQueryValueExA`.
type Query<C> = fn(HKey, GuestPtr<C>, u64, GuestPtr<u32>, GuestPtr<u8>, GuestPtr<u32>) -> Win32;

/// `RegQueryValue`: the default value of `key\sub`. One that is not there is
/// an empty string, one of another type than `REG_SZ` `ERROR_INVALID_DATA`.
fn query_default<C: Pod + Default>(
    key: HKey,
    sub: GuestPtr<u16>,
    query: Query<C>,
    data: GuestPtr<C>,
    size: GuestPtr<u32>,
) -> Result<(), Win32> {
    let key = subject(key, sub, |key, sub| RegKey::open(key, sub, KEY_QUERY_VALUE))?;
    let mut ty = 0;
    let r = query(key.handle(), GuestPtr::null(), 0, GuestPtr::of(&mut ty), data.cast(), size).ok();
    match r {
        Err(Win32::FILE_NOT_FOUND) => {
            let unit = size_of::<C>() as u32;
            let room = if data.is_null() || size.is_null() { unit } else { size.read() };
            if !size.is_null() {
                size.write(unit);
            }
            if room < unit {
                return Err(Win32::MORE_DATA);
            }
            if !data.is_null() && !size.is_null() {
                data.write(C::default());
            }
            Ok(())
        }
        Ok(()) | Err(Win32::MORE_DATA) if ty != REG_SZ => Err(Win32::INVALID_DATA),
        r => r,
    }
}

/// `LSTATUS RegQueryValueW(HKEY hKey, LPCWSTR lpSubKey, LPWSTR lpData, PLONG lpcbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryValueW(
    key: HKey,
    sub: GuestPtr<u16>,
    data: GuestPtr<u16>,
    size: GuestPtr<u32>,
) -> Win32 {
    query_default(key, sub, k::RegQueryValueExW, data, size).into()
}

/// `LSTATUS RegQueryValueA(HKEY hKey, LPCSTR lpSubKey, LPSTR lpData, PLONG lpcbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryValueA(key: HKey, sub: GuestPtr<u8>, data: GuestPtr<u8>, size: GuestPtr<u32>) -> Win32 {
    with_wide(sub, |sub| query_default(key, sub, k::RegQueryValueExA, data, size).into())
}

/// `RegSetValueExW` or `RegSetValueExA`.
type Set<C> = fn(HKey, GuestPtr<C>, u32, u32, GuestPtr<u8>, u32) -> Win32;

/// `RegSetValue`: `data` as the default value of `key\sub`, which is made.
/// `REG_SZ` only. What is stored is a copy: its length is its own, whatever
/// the program does with the text meanwhile (D1421).
fn set_default<C: Pod + Default + PartialEq>(
    key: HKey,
    sub: GuestPtr<u16>,
    ty: u32,
    set: Set<C>,
    data: GuestPtr<C>,
) -> Result<(), Win32> {
    if ty != REG_SZ || data.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let data = store::with_nul(data)?;
    let size = u32::try_from(size_of_val(&data[..])).map_err(|_| Win32::INVALID_PARAMETER)?;
    let key = subject(key, sub, |key, sub| RegKey::create(key, sub, 0, KEY_SET_VALUE).map(|made| made.0))?;
    set(key.handle(), GuestPtr::null(), 0, REG_SZ, ptr::start_of(&data).cast(), size).ok()
}

/// `LSTATUS RegSetValueW(HKEY hKey, LPCWSTR lpSubKey, DWORD dwType, LPCWSTR lpData,
/// DWORD cbData)`: `cbData` is ignored.
#[unsafe(no_mangle)]
pub extern "system" fn RegSetValueW(key: HKey, sub: GuestPtr<u16>, ty: u32, data: GuestPtr<u16>, _size: u32) -> Win32 {
    set_default(key, sub, ty, k::RegSetValueExW, data).into()
}

/// `LSTATUS RegSetValueA(HKEY hKey, LPCSTR lpSubKey, DWORD dwType, LPCSTR lpData,
/// DWORD cbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSetValueA(key: HKey, sub: GuestPtr<u8>, ty: u32, data: GuestPtr<u8>, _size: u32) -> Win32 {
    with_wide(sub, |sub| set_default(key, sub, ty, k::RegSetValueExA, data).into())
}

// ---------------------------------------------------------------------------
// Transactions (D307): no transaction handle can exist.

fn transaction(txn: Handle) -> Win32 {
    if txn.is_null() { INVALID_TRANSACTION } else { Win32::INVALID_HANDLE }
}

/// `LSTATUS RegCreateKeyTransactedW(..., HANDLE hTransaction, PVOID pExtendedParemeter)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegCreateKeyTransactedW(
    _key: HKey,
    _sub: GuestPtr<u16>,
    _reserved: u32,
    _class: GuestPtr<u16>,
    _options: u32,
    _sam: u32,
    _sa: GuestPtr<SecurityAttributes>,
    _out: GuestPtr<HKey>,
    _disposition: GuestPtr<u32>,
    txn: Handle,
    _ext: GuestPtr<u8>,
) -> Win32 {
    transaction(txn)
}

/// `LSTATUS RegCreateKeyTransactedA(...)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegCreateKeyTransactedA(
    _key: HKey,
    _sub: GuestPtr<u8>,
    _reserved: u32,
    _class: GuestPtr<u8>,
    _options: u32,
    _sam: u32,
    _sa: GuestPtr<SecurityAttributes>,
    _out: GuestPtr<HKey>,
    _disposition: GuestPtr<u32>,
    txn: Handle,
    _ext: GuestPtr<u8>,
) -> Win32 {
    transaction(txn)
}

/// `LSTATUS RegOpenKeyTransactedW(HKEY hKey, LPCWSTR lpSubKey, DWORD ulOptions,
/// REGSAM samDesired, PHKEY phkResult, HANDLE hTransaction, PVOID pExtendedParemeter)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyTransactedW(
    _key: HKey,
    _sub: GuestPtr<u16>,
    _options: u32,
    _sam: u32,
    _out: GuestPtr<HKey>,
    txn: Handle,
    _ext: GuestPtr<u8>,
) -> Win32 {
    transaction(txn)
}

/// `LSTATUS RegOpenKeyTransactedA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyTransactedA(
    _key: HKey,
    _sub: GuestPtr<u8>,
    _options: u32,
    _sam: u32,
    _out: GuestPtr<HKey>,
    txn: Handle,
    _ext: GuestPtr<u8>,
) -> Win32 {
    transaction(txn)
}

/// `LSTATUS RegDeleteKeyTransactedW(HKEY hKey, LPCWSTR lpSubKey, REGSAM samDesired,
/// DWORD Reserved, HANDLE hTransaction, PVOID pExtendedParameter)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyTransactedW(
    _key: HKey,
    _sub: GuestPtr<u16>,
    _sam: u32,
    _reserved: u32,
    txn: Handle,
    _ext: GuestPtr<u8>,
) -> Win32 {
    transaction(txn)
}

/// `LSTATUS RegDeleteKeyTransactedA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyTransactedA(
    _key: HKey,
    _sub: GuestPtr<u8>,
    _sam: u32,
    _reserved: u32,
    txn: Handle,
    _ext: GuestPtr<u8>,
) -> Win32 {
    transaction(txn)
}

// ---------------------------------------------------------------------------
// Remote registries (D307): this computer only.

/// An empty name, with which `RegCreateKeyExW` makes another handle to a key.
static NO_NAME: [u16; 1] = [0];

/// `LSTATUS RegConnectRegistryW(LPCWSTR lpMachineName, HKEY hKey, PHKEY phkResult)`:
/// a new handle to the local key (r3), `ERROR_BAD_NETPATH` for another
/// machine.
#[unsafe(no_mangle)]
pub extern "system" fn RegConnectRegistryW(machine: GuestPtr<u16>, key: HKey, out: GuestPtr<HKey>) -> Win32 {
    match store::this_computer(machine.into()) {
        Ok(true) => {}
        Ok(false) => return BAD_NETPATH,
        Err(e) => return e,
    }
    if out.is_null() {
        return Win32::INVALID_PARAMETER;
    }
    RegCreateKeyW(key, ptr::start_of(&NO_NAME), out)
}

/// `LSTATUS RegConnectRegistryA(LPCSTR lpMachineName, HKEY hKey, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegConnectRegistryA(machine: GuestPtr<u8>, key: HKey, out: GuestPtr<HKey>) -> Win32 {
    with_wide(machine, |machine| RegConnectRegistryW(machine, key, out))
}

/// `LSTATUS RegConnectRegistryExW(LPCWSTR lpMachineName, HKEY hKey, ULONG Flags,
/// PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegConnectRegistryExW(
    machine: GuestPtr<u16>,
    key: HKey,
    _flags: u32,
    out: GuestPtr<HKey>,
) -> Win32 {
    RegConnectRegistryW(machine, key, out)
}

/// `LSTATUS RegConnectRegistryExA(LPCSTR lpMachineName, HKEY hKey, ULONG Flags,
/// PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegConnectRegistryExA(
    machine: GuestPtr<u8>,
    key: HKey,
    _flags: u32,
    out: GuestPtr<HKey>,
) -> Win32 {
    RegConnectRegistryA(machine, key, out)
}

// ---------------------------------------------------------------------------
// The rest of l2.

/// `LSTATUS RegDisablePredefinedCache(void)`: succeeds (D307).
#[unsafe(no_mangle)]
pub extern "system" fn RegDisablePredefinedCache() -> Win32 {
    Win32::SUCCESS
}

/// Does `key` name an open key? (`KEY_QUERY_VALUE` is not needed.)
fn valid(key: HKey) -> Result<(), Win32> {
    let mut subkeys = 0;
    let (class, no) = (GuestPtr::null(), GuestPtr::null());
    let time = GuestPtr::<FileTime>::null();
    match k::RegQueryInfoKeyW(key, class, no, 0, GuestPtr::of(&mut subkeys), no, no, no, no, no, no, time) {
        Win32::ACCESS_DENIED => Ok(()),
        e => e.ok(),
    }
}

/// `LONG RegDisableReflectionKey(HKEY hBase)`: reflection is gone since
/// Windows 7; it succeeds (r3 `wow64-disable-reflection`).
#[unsafe(no_mangle)]
pub extern "system" fn RegDisableReflectionKey(key: HKey) -> Win32 {
    valid(key).into()
}

/// `LONG RegEnableReflectionKey(HKEY hBase)`: valid keys succeed, as
/// `RegDisableReflectionKey`'s (D307, D1281).
#[unsafe(no_mangle)]
pub extern "system" fn RegEnableReflectionKey(key: HKey) -> Win32 {
    valid(key).into()
}

/// `LONG RegQueryReflectionKey(HKEY hBase, BOOL *bIsReflectionDisabled)`: always
/// disabled (r3 `wow64-query-reflection 0 1`).
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryReflectionKey(key: HKey, disabled: GuestPtr<u32>) -> Win32 {
    if disabled.is_null() {
        return Win32::INVALID_PARAMETER;
    }
    valid(key).map(|()| disabled.write(1)).into()
}

/// `LSTATUS RegCopyTreeA(HKEY hKeySrc, LPCSTR lpSubKey, HKEY hKeyDest)`
#[unsafe(no_mangle)]
pub extern "system" fn RegCopyTreeA(src: HKey, sub: GuestPtr<u8>, dst: HKey) -> Win32 {
    with_wide(sub, |sub| k::RegCopyTreeW(src, sub, dst))
}

/// `REG_STANDARD_FORMAT`.
const STANDARD_FORMAT: u32 = 1;

/// `LSTATUS RegSaveKeyW(HKEY hKey, LPCWSTR lpFile, const LPSECURITY_ATTRIBUTES
/// lpSecurityAttributes)`: the standard format.
#[unsafe(no_mangle)]
pub extern "system" fn RegSaveKeyW(key: HKey, file: GuestPtr<u16>, sa: GuestPtr<SecurityAttributes>) -> Win32 {
    k::RegSaveKeyExW(key, file, sa, STANDARD_FORMAT)
}

/// `LSTATUS RegSaveKeyA(HKEY hKey, LPCSTR lpFile, const LPSECURITY_ATTRIBUTES
/// lpSecurityAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSaveKeyA(key: HKey, file: GuestPtr<u8>, sa: GuestPtr<SecurityAttributes>) -> Win32 {
    k::RegSaveKeyExA(key, file, sa, STANDARD_FORMAT)
}

/// The Win32 error of a status, as a `Result`.
fn status(s: NtStatus) -> Result<(), Win32> {
    if s == NtStatus::SUCCESS { Ok(()) } else { Err(k::RtlNtStatusToDosError(s)) }
}

/// An NT path from a DOS path, freed on drop.
struct NtPath(UnicodeString);

impl NtPath {
    fn new(dos: GuestPtr<u16>) -> Result<NtPath, Win32> {
        let mut p = NtPath(UnicodeString::default());
        status(k::RtlDosPathNameToNtPathName_U_WithStatus(dos, GuestPtr::of(&mut p.0), GuestPtr::null(), 0))?;
        Ok(p)
    }

    fn attributes(&mut self) -> ObjectAttributes {
        // OBJ_CASE_INSENSITIVE.
        ObjectAttributes::new(ptr::addr_of(&mut self.0), 0x40)
    }
}

impl Drop for NtPath {
    fn drop(&mut self) {
        if !self.0.buffer.is_null() {
            k::RtlFreeUnicodeString(GuestPtr::of(&mut self.0));
        }
    }
}

fn replace(key: HKey, sub: GuestPtr<u16>, new: GuestPtr<u16>, old: GuestPtr<u16>) -> Result<(), Win32> {
    if new.is_null() || old.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    // A handle of its own even for a predefined key: the NT call takes it.
    let key = if empty(sub) {
        RegKey::create(key, ptr::start_of(&NO_NAME), 0, KEY_ALL_ACCESS)?.0
    } else {
        RegKey::open(key, sub, KEY_ALL_ACCESS)?
    };
    let mut new = NtPath::new(new)?;
    let mut old = NtPath::new(old)?;
    let (mut new, mut old) = (new.attributes(), old.attributes());
    status(k::NtReplaceKey(GuestPtr::of(&mut new), key.handle(), GuestPtr::of(&mut old)))
}

/// `LSTATUS RegReplaceKeyW(HKEY hKey, LPCWSTR lpSubKey, LPCWSTR lpNewFile,
/// LPCWSTR lpOldFile)`: a loaded hive's root only; the swap happens at its
/// unload (D308).
#[unsafe(no_mangle)]
pub extern "system" fn RegReplaceKeyW(key: HKey, sub: GuestPtr<u16>, new: GuestPtr<u16>, old: GuestPtr<u16>) -> Win32 {
    replace(key, sub, new, old).into()
}

/// `LSTATUS RegReplaceKeyA(HKEY hKey, LPCSTR lpSubKey, LPCSTR lpNewFile, LPCSTR lpOldFile)`
#[unsafe(no_mangle)]
pub extern "system" fn RegReplaceKeyA(key: HKey, sub: GuestPtr<u8>, new: GuestPtr<u8>, old: GuestPtr<u8>) -> Win32 {
    with_wide(sub, |sub| with_wide(new, |new| with_wide(old, |old| RegReplaceKeyW(key, sub, new, old))))
}

/// `DELETE | KEY_WRITE`: what `NtRenameKey` needs, and Learn's right for the
/// caller's own handle.
const RENAME_ACCESS: u32 = 0x0001_0000 | 0x2_0006;

/// `LSTATUS RegRenameKey(HKEY hKey, LPCWSTR lpSubKeyName, LPCWSTR
/// lpNewKeyName)` (Learn): the subkey, or `hKey` itself without a name. A
/// NULL new name is `ERROR_INVALID_PARAMETER` (native run 52146788941, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn RegRenameKey(key: HKey, sub: GuestPtr<u16>, name: GuestPtr<u16>) -> Win32 {
    rename(key, sub, name).into()
}

fn rename(key: HKey, sub: GuestPtr<u16>, name: GuestPtr<u16>) -> Result<(), Win32> {
    let max = usize::from(u16::MAX) / 2;
    let name = Text::Wide(name).copy(max, Win32::INVALID_PARAMETER)?.ok_or(Win32::INVALID_PARAMETER)?;
    let mut new = UnicodeString::counted(BuffPtr::new(ptr::start_of(&name).addr()), name.len());
    let key = if sub.is_null() { Subject::Given(key) } else { Subject::Opened(RegKey::open(key, sub, RENAME_ACCESS)?) };
    status(k::NtRenameKey(key.handle(), GuestPtr::of(&mut new)))
}
