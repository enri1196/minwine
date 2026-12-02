//! Our advapi32.dll (M9 Task 19, D307): the registry functions only. The
//! ones of `api-ms-win-core-registry-l1` (and `RegOverridePredefKey`,
//! whose predefined-key table is kernelbase's) are forwarders to
//! kernelbase (`exports.def`); this crate holds those of
//! `api-ms-win-core-registry-l2`: the Win 3.1 forms, the transacted forms,
//! remote registries, reflection, replace and the plain save. The
//! read-only token functions of D543 forward to kernelbase too. advapi32's
//! other families (the rest of security, services, event log,
//! cryptography) are not exported (D307).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr::{self, addr_of, read_u16, read_u32, write_u32, write_u64};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// `RegLoadMUIStringA/W` (M9 Task 41 slice 3, D667 item 1): advapi32's own
/// entries on 26100 (code, not forwarders, r1 `exports-advapi32-*`), each
/// an assembly label `advapi32_<name>` that jumps through advapi32's import
/// of kernelbase's function of the same name, exported as `<name> =
/// advapi32_<name>`. A Rust function of that name would be the import's own
/// symbol.
macro_rules! entries {
    ($($name:ident),* $(,)?) => {
        $(
            #[cfg(windows)]
            core::arch::global_asm!(
                ".text",
                concat!(".globl advapi32_", stringify!($name)),
                concat!(".def advapi32_", stringify!($name), "; .scl 2; .type 32; .endef"),
                ".p2align 4",
                concat!("advapi32_", stringify!($name), ":"),
                concat!("jmp qword ptr [rip + __imp_", stringify!($name), "]"),
            );
        )*
    };
}

entries! {
    RegLoadMUIStringA,
    RegLoadMUIStringW,
}

use imports as k;

const SUCCESS: u32 = 0;
const INVALID_HANDLE: u32 = 6;
const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_DATA: u32 = 13;
const BAD_NETPATH: u32 = 53;
const INVALID_PARAMETER: u32 = 87;
const MORE_DATA: u32 = 234;
const BADKEY: u32 = 1010;
const INVALID_TRANSACTION: u32 = 6700;
const REG_SZ: u32 = 1;
const KEY_ALL_ACCESS: u32 = 0xF003F;
const KEY_QUERY_VALUE: u32 = 0x1;
const KEY_SET_VALUE: u32 = 0x2;

/// A NUL-terminated UTF-16 string on the process heap.
struct Wide(u64);

impl Wide {
    /// From an ANSI (code page 1252, D48) string; NULL stays NULL.
    fn from_ansi(s: u64) -> Option<Wide> {
        if s == 0 {
            return Some(Wide(0));
        }
        let n = ptr::strlen(s);
        let p = k::RtlAllocateHeap(k::GetProcessHeap(), 0, 2 * (n as u64 + 1));
        if p == 0 {
            return None;
        }
        for i in 0..n as u64 {
            ptr::write_u16(p + 2 * i, rtl::cp1252::to_unicode(ptr::read_u8(s + i)));
        }
        ptr::write_u16(p + 2 * n as u64, 0);
        Some(Wide(p))
    }
}

impl Drop for Wide {
    fn drop(&mut self) {
        if self.0 != 0 {
            k::RtlFreeHeap(k::GetProcessHeap(), 0, self.0);
        }
    }
}

macro_rules! wide {
    ($($v:ident),*) => {
        $(let Some($v) = Wide::from_ansi($v) else { return NOT_ENOUGH_MEMORY };)*
    };
}

fn empty(s: u64) -> bool {
    s == 0 || read_u16(s) == 0
}

// ---------------------------------------------------------------------------
// The Win 3.1 functions (D307, r3 `default-old-*`).

/// `LSTATUS RegOpenKeyW(HKEY hKey, LPCWSTR lpSubKey, PHKEY phkResult)`: NULL or
/// `""` returns the same handle.
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyW(hkey: u64, sub: u64, out: u64) -> u32 {
    if out == 0 {
        return INVALID_PARAMETER;
    }
    if empty(sub) {
        write_u64(out, hkey);
        return SUCCESS;
    }
    k::RegOpenKeyExW(hkey, sub, 0, KEY_ALL_ACCESS, out)
}

/// `LSTATUS RegOpenKeyA(HKEY hKey, LPCSTR lpSubKey, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyA(hkey: u64, sub: u64, out: u64) -> u32 {
    wide!(sub);
    RegOpenKeyW(hkey, sub.0, out)
}

/// `LSTATUS RegCreateKeyW(HKEY hKey, LPCWSTR lpSubKey, PHKEY phkResult)`: NULL
/// is `ERROR_BADKEY`.
#[unsafe(no_mangle)]
pub extern "system" fn RegCreateKeyW(hkey: u64, sub: u64, out: u64) -> u32 {
    if sub == 0 || out == 0 {
        return BADKEY;
    }
    k::RegCreateKeyExW(hkey, sub, 0, 0, 0, KEY_ALL_ACCESS, 0, out, 0)
}

/// `LSTATUS RegCreateKeyA(HKEY hKey, LPCSTR lpSubKey, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegCreateKeyA(hkey: u64, sub: u64, out: u64) -> u32 {
    if sub == 0 || out == 0 {
        return BADKEY;
    }
    wide!(sub);
    RegCreateKeyW(hkey, sub.0, out)
}

/// `LSTATUS RegDeleteKeyW(HKEY hKey, LPCWSTR lpSubKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyW(hkey: u64, sub: u64) -> u32 {
    k::RegDeleteKeyExW(hkey, sub, 0, 0)
}

/// `LSTATUS RegDeleteKeyA(HKEY hKey, LPCSTR lpSubKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyA(hkey: u64, sub: u64) -> u32 {
    k::RegDeleteKeyExA(hkey, sub, 0, 0)
}

/// `LSTATUS RegEnumKeyW(HKEY hKey, DWORD dwIndex, LPWSTR lpName, DWORD cchName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegEnumKeyW(hkey: u64, index: u32, name: u64, cch: u32) -> u32 {
    let mut n = cch;
    k::RegEnumKeyExW(hkey, index, name, addr_of(&mut n), 0, 0, 0, 0)
}

/// `LSTATUS RegEnumKeyA(HKEY hKey, DWORD dwIndex, LPSTR lpName, DWORD cchName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegEnumKeyA(hkey: u64, index: u32, name: u64, cch: u32) -> u32 {
    let mut n = cch;
    k::RegEnumKeyExA(hkey, index, name, addr_of(&mut n), 0, 0, 0, 0)
}

/// The key a Win 3.1 value function works on: `hKey\lpSubKey`, or the key.
struct Sub {
    h: u64,
    owned: bool,
}

impl Drop for Sub {
    fn drop(&mut self) {
        if self.owned {
            k::RegCloseKey(self.h);
        }
    }
}

fn sub_key(hkey: u64, sub: u64, access: u32, create: bool) -> Result<Sub, u32> {
    if empty(sub) {
        return Ok(Sub { h: hkey, owned: false });
    }
    let mut h = 0u64;
    let r = if create {
        k::RegCreateKeyExW(hkey, sub, 0, 0, 0, access, 0, addr_of(&mut h), 0)
    } else {
        k::RegOpenKeyExW(hkey, sub, 0, access, addr_of(&mut h))
    };
    if r != SUCCESS { Err(r) } else { Ok(Sub { h, owned: true }) }
}

/// `RegQueryValue`'s default value: an absent one is an empty string
/// (size 2), a value of another type than `REG_SZ` `ERROR_INVALID_DATA`.
fn query_default(h: u64, data: u64, size: u64, ansi: bool) -> u32 {
    let mut t = 0u32;
    let r = if ansi {
        k::RegQueryValueExA(h, 0, 0, addr_of(&mut t), data, size)
    } else {
        k::RegQueryValueExW(h, 0, 0, addr_of(&mut t), data, size)
    };
    if r == 2 {
        let unit = if ansi { 1 } else { 2 };
        if data != 0 && size != 0 {
            if read_u32(size) < unit {
                write_u32(size, unit);
                return MORE_DATA;
            }
            if ansi {
                ptr::write_u8(data, 0);
            } else {
                ptr::write_u16(data, 0);
            }
        }
        if size != 0 {
            write_u32(size, unit);
        }
        return SUCCESS;
    }
    if (r == SUCCESS || r == MORE_DATA) && t != REG_SZ {
        return INVALID_DATA;
    }
    r
}

/// `LSTATUS RegQueryValueW(HKEY hKey, LPCWSTR lpSubKey, LPWSTR lpData, PLONG lpcbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryValueW(hkey: u64, sub: u64, data: u64, size: u64) -> u32 {
    match sub_key(hkey, sub, KEY_QUERY_VALUE, false) {
        Ok(s) => query_default(s.h, data, size, false),
        Err(r) => r,
    }
}

/// `LSTATUS RegQueryValueA(HKEY hKey, LPCSTR lpSubKey, LPSTR lpData, PLONG lpcbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryValueA(hkey: u64, sub: u64, data: u64, size: u64) -> u32 {
    wide!(sub);
    match sub_key(hkey, sub.0, KEY_QUERY_VALUE, false) {
        Ok(s) => query_default(s.h, data, size, true),
        Err(r) => r,
    }
}

/// `LSTATUS RegSetValueW(HKEY hKey, LPCWSTR lpSubKey, DWORD dwType, LPCWSTR lpData,
/// DWORD cbData)`: `REG_SZ` only; `cbData` is ignored; the path is created.
#[unsafe(no_mangle)]
pub extern "system" fn RegSetValueW(hkey: u64, sub: u64, t: u32, data: u64, _size: u32) -> u32 {
    if t != REG_SZ || data == 0 {
        return INVALID_PARAMETER;
    }
    let n = 2 * (ptr::wcslen(data) as u32 + 1);
    match sub_key(hkey, sub, KEY_SET_VALUE, true) {
        Ok(s) => k::RegSetValueExW(s.h, 0, 0, REG_SZ, data, n),
        Err(r) => r,
    }
}

/// `LSTATUS RegSetValueA(HKEY hKey, LPCSTR lpSubKey, DWORD dwType, LPCSTR lpData,
/// DWORD cbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSetValueA(hkey: u64, sub: u64, t: u32, data: u64, _size: u32) -> u32 {
    if t != REG_SZ || data == 0 {
        return INVALID_PARAMETER;
    }
    wide!(sub);
    let n = ptr::strlen(data) as u32 + 1;
    match sub_key(hkey, sub.0, KEY_SET_VALUE, true) {
        Ok(s) => k::RegSetValueExA(s.h, 0, 0, REG_SZ, data, n),
        Err(r) => r,
    }
}

// ---------------------------------------------------------------------------
// Transactions (D307): no transaction handle can exist.

fn transaction(txn: u64) -> u32 {
    if txn == 0 { INVALID_TRANSACTION } else { INVALID_HANDLE }
}

/// `LSTATUS RegCreateKeyTransactedW(..., HANDLE hTransaction, PVOID pExtendedParemeter)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegCreateKeyTransactedW(
    _hkey: u64,
    _sub: u64,
    _reserved: u32,
    _class: u64,
    _options: u32,
    _sam: u32,
    _sa: u64,
    _out: u64,
    _disposition: u64,
    txn: u64,
    _ext: u64,
) -> u32 {
    transaction(txn)
}

/// `LSTATUS RegCreateKeyTransactedA(...)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegCreateKeyTransactedA(
    _hkey: u64,
    _sub: u64,
    _reserved: u32,
    _class: u64,
    _options: u32,
    _sam: u32,
    _sa: u64,
    _out: u64,
    _disposition: u64,
    txn: u64,
    _ext: u64,
) -> u32 {
    transaction(txn)
}

/// `LSTATUS RegOpenKeyTransactedW(HKEY hKey, LPCWSTR lpSubKey, DWORD ulOptions,
/// REGSAM samDesired, PHKEY phkResult, HANDLE hTransaction, PVOID pExtendedParemeter)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyTransactedW(
    _h: u64,
    _s: u64,
    _o: u32,
    _sam: u32,
    _out: u64,
    txn: u64,
    _x: u64,
) -> u32 {
    transaction(txn)
}

/// `LSTATUS RegOpenKeyTransactedA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyTransactedA(
    _h: u64,
    _s: u64,
    _o: u32,
    _sam: u32,
    _out: u64,
    txn: u64,
    _x: u64,
) -> u32 {
    transaction(txn)
}

/// `LSTATUS RegDeleteKeyTransactedW(HKEY hKey, LPCWSTR lpSubKey, REGSAM samDesired,
/// DWORD Reserved, HANDLE hTransaction, PVOID pExtendedParameter)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyTransactedW(_h: u64, _s: u64, _sam: u32, _r: u32, txn: u64, _x: u64) -> u32 {
    transaction(txn)
}

/// `LSTATUS RegDeleteKeyTransactedA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyTransactedA(_h: u64, _s: u64, _sam: u32, _r: u32, txn: u64, _x: u64) -> u32 {
    transaction(txn)
}

// ---------------------------------------------------------------------------
// Remote registries (D307): this computer only.

/// Is `machine` NULL, empty, or this computer's name with or without `\\`?
fn local(machine: u64) -> bool {
    if empty(machine) {
        return true;
    }
    let mut at = machine;
    if read_u16(at) == b'\\' as u16 && read_u16(at + 2) == b'\\' as u16 {
        at += 4;
    }
    let mut own = [0u16; 64];
    let mut n = own.len() as u32;
    if k::GetComputerNameW(own.as_mut_ptr() as u64, addr_of(&mut n)) == 0 {
        return false;
    }
    let len = ptr::wcslen(at);
    len == n as usize && (0..len).all(|i| rtl::case::upcase(read_u16(at + 2 * i as u64)) == rtl::case::upcase(own[i]))
}

/// `LSTATUS RegConnectRegistryW(LPCWSTR lpMachineName, HKEY hKey, PHKEY phkResult)`:
/// a new handle to the local key (r3), `ERROR_BAD_NETPATH` for another
/// machine.
#[unsafe(no_mangle)]
pub extern "system" fn RegConnectRegistryW(machine: u64, hkey: u64, out: u64) -> u32 {
    if !local(machine) {
        return BAD_NETPATH;
    }
    if out == 0 {
        return INVALID_PARAMETER;
    }
    let empty_name = 0u16;
    k::RegCreateKeyExW(hkey, &empty_name as *const u16 as u64, 0, 0, 0, KEY_ALL_ACCESS, 0, out, 0)
}

/// `LSTATUS RegConnectRegistryA(LPCSTR lpMachineName, HKEY hKey, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegConnectRegistryA(machine: u64, hkey: u64, out: u64) -> u32 {
    wide!(machine);
    RegConnectRegistryW(machine.0, hkey, out)
}

/// `LSTATUS RegConnectRegistryExW(LPCWSTR lpMachineName, HKEY hKey, ULONG Flags,
/// PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegConnectRegistryExW(machine: u64, hkey: u64, _flags: u32, out: u64) -> u32 {
    RegConnectRegistryW(machine, hkey, out)
}

/// `LSTATUS RegConnectRegistryExA(LPCSTR lpMachineName, HKEY hKey, ULONG Flags,
/// PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegConnectRegistryExA(machine: u64, hkey: u64, _flags: u32, out: u64) -> u32 {
    RegConnectRegistryA(machine, hkey, out)
}

// ---------------------------------------------------------------------------
// The rest of l2.

/// `LSTATUS RegDisablePredefinedCache(void)`: succeeds (D307).
#[unsafe(no_mangle)]
pub extern "system" fn RegDisablePredefinedCache() -> u32 {
    SUCCESS
}

/// Does `hkey` name an open key? (`KEY_QUERY_VALUE` is not needed.)
fn valid(hkey: u64) -> u32 {
    let mut n = 0u32;
    match k::RegQueryInfoKeyW(hkey, 0, 0, 0, addr_of(&mut n), 0, 0, 0, 0, 0, 0, 0) {
        5 => SUCCESS,
        r => r,
    }
}

/// `LONG RegDisableReflectionKey(HKEY hBase)`: reflection is gone since
/// Windows 7; it succeeds (r3 `wow64-disable-reflection`).
#[unsafe(no_mangle)]
pub extern "system" fn RegDisableReflectionKey(hkey: u64) -> u32 {
    valid(hkey)
}

/// `LONG RegQueryReflectionKey(HKEY hBase, BOOL *bIsReflectionDisabled)`: always
/// disabled (r3 `wow64-query-reflection 0 1`).
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryReflectionKey(hkey: u64, disabled: u64) -> u32 {
    if disabled == 0 {
        return INVALID_PARAMETER;
    }
    let r = valid(hkey);
    if r == SUCCESS {
        write_u32(disabled, 1);
    }
    r
}

/// `LSTATUS RegCopyTreeA(HKEY hKeySrc, LPCSTR lpSubKey, HKEY hKeyDest)`
#[unsafe(no_mangle)]
pub extern "system" fn RegCopyTreeA(src: u64, sub: u64, dst: u64) -> u32 {
    wide!(sub);
    k::RegCopyTreeW(src, sub.0, dst)
}

/// `LSTATUS RegSaveKeyW(HKEY hKey, LPCWSTR lpFile, const LPSECURITY_ATTRIBUTES
/// lpSecurityAttributes)`: the standard format.
#[unsafe(no_mangle)]
pub extern "system" fn RegSaveKeyW(hkey: u64, file: u64, sa: u64) -> u32 {
    k::RegSaveKeyExW(hkey, file, sa, 1)
}

/// `LSTATUS RegSaveKeyA(HKEY hKey, LPCSTR lpFile, const LPSECURITY_ATTRIBUTES
/// lpSecurityAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSaveKeyA(hkey: u64, file: u64, sa: u64) -> u32 {
    k::RegSaveKeyExA(hkey, file, sa, 1)
}

/// `UNICODE_STRING`.
#[repr(C)]
struct UnicodeString {
    len: u16,
    max: u16,
    buf: u64,
}

/// `OBJECT_ATTRIBUTES`.
#[repr(C)]
struct ObjectAttributes {
    length: u32,
    root: u64,
    name: u64,
    attributes: u32,
    sd: u64,
    qos: u64,
}

/// An NT path from a DOS path, freed on drop.
struct NtPath(UnicodeString);

impl NtPath {
    fn new(dos: u64) -> Result<NtPath, u32> {
        let mut p = NtPath(UnicodeString { len: 0, max: 0, buf: 0 });
        let s = k::RtlDosPathNameToNtPathName_U_WithStatus(dos, addr_of(&mut p.0), 0, 0);
        if s != 0 { Err(k::RtlNtStatusToDosError(s)) } else { Ok(p) }
    }

    fn oa(&mut self) -> ObjectAttributes {
        ObjectAttributes { length: 48, root: 0, name: addr_of(&mut self.0), attributes: 0x40, sd: 0, qos: 0 }
    }
}

impl Drop for NtPath {
    fn drop(&mut self) {
        if self.0.buf != 0 {
            k::RtlFreeUnicodeString(addr_of(&mut self.0));
        }
    }
}

/// `LSTATUS RegReplaceKeyW(HKEY hKey, LPCWSTR lpSubKey, LPCWSTR lpNewFile,
/// LPCWSTR lpOldFile)`: a loaded hive's root only; the swap happens at its
/// unload (D308).
#[unsafe(no_mangle)]
pub extern "system" fn RegReplaceKeyW(hkey: u64, sub: u64, new: u64, old: u64) -> u32 {
    if new == 0 || old == 0 {
        return INVALID_PARAMETER;
    }
    // A handle of its own even for a predefined key: the NT call takes it.
    let mut h = 0u64;
    let r = if empty(sub) {
        let none = 0u16;
        k::RegCreateKeyExW(hkey, &none as *const u16 as u64, 0, 0, 0, KEY_ALL_ACCESS, 0, addr_of(&mut h), 0)
    } else {
        k::RegOpenKeyExW(hkey, sub, 0, KEY_ALL_ACCESS, addr_of(&mut h))
    };
    if r != SUCCESS {
        return r;
    }
    let s = Sub { h, owned: true };
    let (mut n, mut o) = match (NtPath::new(new), NtPath::new(old)) {
        (Ok(n), Ok(o)) => (n, o),
        (Err(r), _) | (_, Err(r)) => return r,
    };
    let (mut noa, mut ooa) = (n.oa(), o.oa());
    let st = k::NtReplaceKey(addr_of(&mut noa), s.h, addr_of(&mut ooa));
    if st == 0 { SUCCESS } else { k::RtlNtStatusToDosError(st) }
}

/// `LSTATUS RegReplaceKeyA(HKEY hKey, LPCSTR lpSubKey, LPCSTR lpNewFile, LPCSTR lpOldFile)`
#[unsafe(no_mangle)]
pub extern "system" fn RegReplaceKeyA(hkey: u64, sub: u64, new: u64, old: u64) -> u32 {
    wide!(sub, new, old);
    RegReplaceKeyW(hkey, sub.0, new.0, old.0)
}
