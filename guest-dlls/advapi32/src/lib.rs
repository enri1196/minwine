//! Our advapi32.dll (M9 Task 19, D307): the registry functions only. The
//! ones of `api-ms-win-core-registry-l1` (and `RegOverridePredefKey`,
//! whose predefined-key table is kernelbase's) are forwarders to
//! kernelbase (`exports.def`); this crate holds those of
//! `api-ms-win-core-registry-l2`: the Win 3.1 forms, the transacted forms,
//! remote registries, reflection, replace and the plain save. The
//! read-only token functions of D543 forward to kernelbase too. The
//! CryptoAPI's random-number part and `RtlGenRandom` are here (D738 item
//! 6), and its MD5, SHA-1 and SHA-256 hashing (D747), and `GetUserNameA/W`
//! (D782, `user.rs`), and
//! `ConvertStringSecurityDescriptorToSecurityDescriptorA/W` (D793,
//! `security.rs`), and `LookupPrivilegeValueA/W` (D798 item 5,
//! `security.rs`; the privileges' adjustment, `ImpersonateSelf` and
//! `RevertToSelf` forward to kernelbase), and the named and handle
//! security functions and `SetEntriesInAclA/W` (D844, `secinfo.rs`).
//! D880 adds the event log's writer (`eventlog.rs`), the service manager's
//! client over an empty database (`services.rs`), `BuildTrusteeWithSidW`,
//! and forwarders to kernelbase's absolute descriptor and ACL functions.
//! D951 adds the account lookups and SID strings (`account.rs`) and
//! `ConvertSecurityDescriptorToStringSecurityDescriptorW` (`security.rs`).
//! D1281 adds the rest of security: the ANSI forms (`ansi.rs`), privilege
//! names (`privname.rs`), trustees (`trustee.rs`), what an ACL says
//! (`aclentries.rs`), the source of inherited entries (`inheritance.rs`),
//! descriptors set over a tree (`tree.rs`) and conditional entries
//! (`condition.rs`); and `RegRenameKey` (`regkey.rs`) and `IsTextUnicode`
//! (`text.rs`). Token functions that need NT calls minwine lacks are left.
//! advapi32's other families (the rest of services and the event log, the rest of cryptography) are not exported (D307).

#![no_std]
#![allow(non_snake_case)]

mod account;
mod aclentries;
mod ansi;
mod condition;
mod eventlog;
mod imports;
mod inheritance;
mod privname;
mod regkey;
mod secinfo;
mod security;
mod services;
mod shutdown;
mod text;
mod tree;
mod trustee;
mod user;

use cng::capi;
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of, read_u16, read_u32, write_ptr, write_u32};
use guest_common::sync::SpinLock;
use nt_types::abi::{ObjectAttributes, UnicodeString};
use nt_types::{Ptr, SPtr};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// cng links `alloc`; nothing here allocates through it (D682 item 3).
guest_common::explicit_allocators_only!();

// `RegLoadMUIStringA/W` (M9 Task 41 slice 3, D667 item 1): advapi32's own
// entries on 26100 (code, not forwarders, r1 `exports-advapi32-*`), each
// an assembly label `advapi32_<name>` that jumps through advapi32's import
// of kernelbase's function of the same name, exported as `<name> =
// advapi32_<name>`. A Rust function of that name would be the import's own
// symbol.
guest_common::own_entry! {
    import "advapi32_":
    RegLoadMUIStringA,
    RegLoadMUIStringW,
}

use imports::{self as k, HeapBlock};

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

/// A NUL-terminated UTF-16 string on the process heap (`None` for NULL).
struct Wide(Option<HeapBlock>);

impl Wide {
    /// From an ANSI (code page 1252, D48) string; NULL stays NULL.
    fn from_ansi(s: u64) -> Option<Wide> {
        if s == 0 {
            return Some(Wide(None));
        }
        let n = ptr::strlen(s);
        let units = GuestSlice::new(GuestPtr::<u8>::new(s), n).iter().map(rtl::cp1252::to_unicode);
        Some(Wide(Some(HeapBlock::from_units(units)?)))
    }

    /// The string's address (0 for NULL).
    fn ptr(&self) -> u64 {
        self.0.as_ref().map_or(0, HeapBlock::addr)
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
pub extern "system" fn RegOpenKeyW(hkey: SPtr, sub: Ptr, out: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let out = nt_types::wide(out);
    if out == 0 {
        return INVALID_PARAMETER;
    }
    if empty(sub) {
        write_ptr(out, hkey);
        return SUCCESS;
    }
    k::RegOpenKeyExW(hkey, sub, 0, KEY_ALL_ACCESS, out)
}

/// `LSTATUS RegOpenKeyA(HKEY hKey, LPCSTR lpSubKey, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyA(hkey: SPtr, sub: Ptr, out: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let out = nt_types::wide(out);
    wide!(sub);
    RegOpenKeyW(nt_types::narrow(hkey), nt_types::narrow(sub.ptr()), nt_types::narrow(out))
}

/// `LSTATUS RegCreateKeyW(HKEY hKey, LPCWSTR lpSubKey, PHKEY phkResult)`: NULL
/// is `ERROR_BADKEY`.
#[unsafe(no_mangle)]
pub extern "system" fn RegCreateKeyW(hkey: SPtr, sub: Ptr, out: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let out = nt_types::wide(out);
    if sub == 0 || out == 0 {
        return BADKEY;
    }
    k::RegCreateKeyExW(hkey, sub, 0, 0, 0, KEY_ALL_ACCESS, 0, out, 0)
}

/// `LSTATUS RegCreateKeyA(HKEY hKey, LPCSTR lpSubKey, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegCreateKeyA(hkey: SPtr, sub: Ptr, out: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let out = nt_types::wide(out);
    if sub == 0 || out == 0 {
        return BADKEY;
    }
    wide!(sub);
    RegCreateKeyW(nt_types::narrow(hkey), nt_types::narrow(sub.ptr()), nt_types::narrow(out))
}

/// `LSTATUS RegDeleteKeyW(HKEY hKey, LPCWSTR lpSubKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyW(hkey: SPtr, sub: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    k::RegDeleteKeyExW(hkey, sub, 0, 0)
}

/// `LSTATUS RegDeleteKeyA(HKEY hKey, LPCSTR lpSubKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyA(hkey: SPtr, sub: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    k::RegDeleteKeyExA(hkey, sub, 0, 0)
}

/// `LSTATUS RegEnumKeyW(HKEY hKey, DWORD dwIndex, LPWSTR lpName, DWORD cchName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegEnumKeyW(hkey: SPtr, index: u32, name: Ptr, cch: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
    let mut n = cch;
    k::RegEnumKeyExW(hkey, index, name, addr_of(&mut n), 0, 0, 0, 0)
}

/// `LSTATUS RegEnumKeyA(HKEY hKey, DWORD dwIndex, LPSTR lpName, DWORD cchName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegEnumKeyA(hkey: SPtr, index: u32, name: Ptr, cch: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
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
pub extern "system" fn RegQueryValueW(hkey: SPtr, sub: Ptr, data: Ptr, size: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let data = nt_types::wide(data);
    let size = nt_types::wide(size);
    match sub_key(hkey, sub, KEY_QUERY_VALUE, false) {
        Ok(s) => query_default(s.h, data, size, false),
        Err(r) => r,
    }
}

/// `LSTATUS RegQueryValueA(HKEY hKey, LPCSTR lpSubKey, LPSTR lpData, PLONG lpcbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryValueA(hkey: SPtr, sub: Ptr, data: Ptr, size: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let data = nt_types::wide(data);
    let size = nt_types::wide(size);
    wide!(sub);
    match sub_key(hkey, sub.ptr(), KEY_QUERY_VALUE, false) {
        Ok(s) => query_default(s.h, data, size, true),
        Err(r) => r,
    }
}

/// `LSTATUS RegSetValueW(HKEY hKey, LPCWSTR lpSubKey, DWORD dwType, LPCWSTR lpData,
/// DWORD cbData)`: `REG_SZ` only; `cbData` is ignored; the path is created.
#[unsafe(no_mangle)]
pub extern "system" fn RegSetValueW(hkey: SPtr, sub: Ptr, t: u32, data: Ptr, _size: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let data = nt_types::wide(data);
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
pub extern "system" fn RegSetValueA(hkey: SPtr, sub: Ptr, t: u32, data: Ptr, _size: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let data = nt_types::wide(data);
    if t != REG_SZ || data == 0 {
        return INVALID_PARAMETER;
    }
    wide!(sub);
    let n = ptr::strlen(data) as u32 + 1;
    match sub_key(hkey, sub.ptr(), KEY_SET_VALUE, true) {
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
    _hkey: SPtr,
    _sub: Ptr,
    _reserved: u32,
    _class: Ptr,
    _options: u32,
    _sam: u32,
    _sa: Ptr,
    _out: Ptr,
    _disposition: Ptr,
    txn: SPtr,
    _ext: Ptr,
) -> u32 {
    let _hkey = nt_types::wide_s(_hkey);
    let _sub = nt_types::wide(_sub);
    let _class = nt_types::wide(_class);
    let _sa = nt_types::wide(_sa);
    let _out = nt_types::wide(_out);
    let _disposition = nt_types::wide(_disposition);
    let txn = nt_types::wide_s(txn);
    let _ext = nt_types::wide(_ext);
    transaction(txn)
}

/// `LSTATUS RegCreateKeyTransactedA(...)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegCreateKeyTransactedA(
    _hkey: SPtr,
    _sub: Ptr,
    _reserved: u32,
    _class: Ptr,
    _options: u32,
    _sam: u32,
    _sa: Ptr,
    _out: Ptr,
    _disposition: Ptr,
    txn: SPtr,
    _ext: Ptr,
) -> u32 {
    let _hkey = nt_types::wide_s(_hkey);
    let _sub = nt_types::wide(_sub);
    let _class = nt_types::wide(_class);
    let _sa = nt_types::wide(_sa);
    let _out = nt_types::wide(_out);
    let _disposition = nt_types::wide(_disposition);
    let txn = nt_types::wide_s(txn);
    let _ext = nt_types::wide(_ext);
    transaction(txn)
}

/// `LSTATUS RegOpenKeyTransactedW(HKEY hKey, LPCWSTR lpSubKey, DWORD ulOptions,
/// REGSAM samDesired, PHKEY phkResult, HANDLE hTransaction, PVOID pExtendedParemeter)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyTransactedW(
    _h: SPtr,
    _s: Ptr,
    _o: u32,
    _sam: u32,
    _out: Ptr,
    txn: SPtr,
    _x: Ptr,
) -> u32 {
    let _h = nt_types::wide_s(_h);
    let _s = nt_types::wide(_s);
    let _out = nt_types::wide(_out);
    let txn = nt_types::wide_s(txn);
    let _x = nt_types::wide(_x);
    transaction(txn)
}

/// `LSTATUS RegOpenKeyTransactedA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyTransactedA(
    _h: SPtr,
    _s: Ptr,
    _o: u32,
    _sam: u32,
    _out: Ptr,
    txn: SPtr,
    _x: Ptr,
) -> u32 {
    let _h = nt_types::wide_s(_h);
    let _s = nt_types::wide(_s);
    let _out = nt_types::wide(_out);
    let txn = nt_types::wide_s(txn);
    let _x = nt_types::wide(_x);
    transaction(txn)
}

/// `LSTATUS RegDeleteKeyTransactedW(HKEY hKey, LPCWSTR lpSubKey, REGSAM samDesired,
/// DWORD Reserved, HANDLE hTransaction, PVOID pExtendedParameter)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyTransactedW(_h: SPtr, _s: Ptr, _sam: u32, _r: u32, txn: SPtr, _x: Ptr) -> u32 {
    let _h = nt_types::wide_s(_h);
    let _s = nt_types::wide(_s);
    let txn = nt_types::wide_s(txn);
    let _x = nt_types::wide(_x);
    transaction(txn)
}

/// `LSTATUS RegDeleteKeyTransactedA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyTransactedA(_h: SPtr, _s: Ptr, _sam: u32, _r: u32, txn: SPtr, _x: Ptr) -> u32 {
    let _h = nt_types::wide_s(_h);
    let _s = nt_types::wide(_s);
    let txn = nt_types::wide_s(txn);
    let _x = nt_types::wide(_x);
    transaction(txn)
}

// ---------------------------------------------------------------------------
// Remote registries (D307): this computer only.

/// Is `machine` NULL, empty, or this computer's name with or without `\\`?
fn local(machine: u64) -> bool {
    if empty(machine) {
        return true;
    }
    let mut at = GuestPtr::<u16>::new(machine);
    if at.read() == b'\\' as u16 && at.add(1).read() == b'\\' as u16 {
        at = at.add(2);
    }
    let mut own = [0u16; 64];
    let mut n = own.len() as u32;
    if k::GetComputerNameW(own.as_mut_ptr() as u64, addr_of(&mut n)) == 0 {
        return false;
    }
    let len = ptr::wcslen(at.addr());
    len == n as usize && (0..len).all(|i| rtl::case::upcase(at.add(i).read()) == rtl::case::upcase(own[i]))
}

/// `LSTATUS RegConnectRegistryW(LPCWSTR lpMachineName, HKEY hKey, PHKEY phkResult)`:
/// a new handle to the local key (r3), `ERROR_BAD_NETPATH` for another
/// machine.
#[unsafe(no_mangle)]
pub extern "system" fn RegConnectRegistryW(machine: Ptr, hkey: SPtr, out: Ptr) -> u32 {
    let machine = nt_types::wide(machine);
    let hkey = nt_types::wide_s(hkey);
    let out = nt_types::wide(out);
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
pub extern "system" fn RegConnectRegistryA(machine: Ptr, hkey: SPtr, out: Ptr) -> u32 {
    let machine = nt_types::wide(machine);
    let hkey = nt_types::wide_s(hkey);
    let out = nt_types::wide(out);
    wide!(machine);
    RegConnectRegistryW(nt_types::narrow(machine.ptr()), nt_types::narrow(hkey), nt_types::narrow(out))
}

/// `LSTATUS RegConnectRegistryExW(LPCWSTR lpMachineName, HKEY hKey, ULONG Flags,
/// PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegConnectRegistryExW(machine: Ptr, hkey: SPtr, _flags: u32, out: Ptr) -> u32 {
    let machine = nt_types::wide(machine);
    let hkey = nt_types::wide_s(hkey);
    let out = nt_types::wide(out);
    RegConnectRegistryW(nt_types::narrow(machine), nt_types::narrow(hkey), nt_types::narrow(out))
}

/// `LSTATUS RegConnectRegistryExA(LPCSTR lpMachineName, HKEY hKey, ULONG Flags,
/// PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegConnectRegistryExA(machine: Ptr, hkey: SPtr, _flags: u32, out: Ptr) -> u32 {
    let machine = nt_types::wide(machine);
    let hkey = nt_types::wide_s(hkey);
    let out = nt_types::wide(out);
    RegConnectRegistryA(nt_types::narrow(machine), nt_types::narrow(hkey), nt_types::narrow(out))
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
pub extern "system" fn RegDisableReflectionKey(hkey: SPtr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    valid(hkey)
}

/// `LONG RegQueryReflectionKey(HKEY hBase, BOOL *bIsReflectionDisabled)`: always
/// disabled (r3 `wow64-query-reflection 0 1`).
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryReflectionKey(hkey: SPtr, disabled: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let disabled = nt_types::wide(disabled);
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
pub extern "system" fn RegCopyTreeA(src: SPtr, sub: Ptr, dst: SPtr) -> u32 {
    let src = nt_types::wide_s(src);
    let sub = nt_types::wide(sub);
    let dst = nt_types::wide_s(dst);
    wide!(sub);
    k::RegCopyTreeW(src, sub.ptr(), dst)
}

/// `LSTATUS RegSaveKeyW(HKEY hKey, LPCWSTR lpFile, const LPSECURITY_ATTRIBUTES
/// lpSecurityAttributes)`: the standard format.
#[unsafe(no_mangle)]
pub extern "system" fn RegSaveKeyW(hkey: SPtr, file: Ptr, sa: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let file = nt_types::wide(file);
    let sa = nt_types::wide(sa);
    k::RegSaveKeyExW(hkey, file, sa, 1)
}

/// `LSTATUS RegSaveKeyA(HKEY hKey, LPCSTR lpFile, const LPSECURITY_ATTRIBUTES
/// lpSecurityAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSaveKeyA(hkey: SPtr, file: Ptr, sa: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let file = nt_types::wide(file);
    let sa = nt_types::wide(sa);
    k::RegSaveKeyExA(hkey, file, sa, 1)
}

/// An NT path from a DOS path, freed on drop.
struct NtPath(UnicodeString);

impl NtPath {
    fn new(dos: u64) -> Result<NtPath, u32> {
        let mut p = NtPath(UnicodeString::default());
        let s = k::RtlDosPathNameToNtPathName_U_WithStatus(dos, addr_of(&mut p.0), 0, 0);
        if s != 0 { Err(k::RtlNtStatusToDosError(s)) } else { Ok(p) }
    }

    fn oa(&mut self) -> ObjectAttributes {
        // OBJ_CASE_INSENSITIVE.
        ObjectAttributes::new(addr_of(&mut self.0), 0x40)
    }
}

impl Drop for NtPath {
    fn drop(&mut self) {
        if !self.0.buffer.is_null() {
            k::RtlFreeUnicodeString(addr_of(&mut self.0));
        }
    }
}

/// `LSTATUS RegReplaceKeyW(HKEY hKey, LPCWSTR lpSubKey, LPCWSTR lpNewFile,
/// LPCWSTR lpOldFile)`: a loaded hive's root only; the swap happens at its
/// unload (D308).
#[unsafe(no_mangle)]
pub extern "system" fn RegReplaceKeyW(hkey: SPtr, sub: Ptr, new: Ptr, old: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let new = nt_types::wide(new);
    let old = nt_types::wide(old);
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
pub extern "system" fn RegReplaceKeyA(hkey: SPtr, sub: Ptr, new: Ptr, old: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let new = nt_types::wide(new);
    let old = nt_types::wide(old);
    wide!(sub, new, old);
    RegReplaceKeyW(
        nt_types::narrow(hkey),
        nt_types::narrow(sub.ptr()),
        nt_types::narrow(new.ptr()),
        nt_types::narrow(old.ptr()),
    )
}

// ---------------------------------------------------------------------------
// Random numbers through the legacy CryptoAPI and RtlGenRandom (M9 Task 46
// step 2, D738 item 6, amending D307): verification contexts of the RSA
// provider types, and bytes from bcryptprimitives' `ProcessPrng`. Key
// containers are not exported. Hashing (D747): MD5, SHA-1 and SHA-256 on
// those contexts, below.

/// The process's contexts (`cng::capi::Contexts`): a handle is a number.
static CONTEXTS: SpinLock<capi::Contexts> = SpinLock::new(capi::Contexts::new());

fn crypt_fail(e: u32) -> u32 {
    k::SetLastError(e);
    0
}

/// `CryptAcquireContext`'s body, the provider name read unit by unit by
/// `unit` (`None` for NULL).
fn acquire(out: u64, container: u64, provider: Option<&mut dyn FnMut(usize) -> u16>, ptype: u32, flags: u32) -> u32 {
    if out == 0 {
        return crypt_fail(capi::ERROR_INVALID_PARAMETER);
    }
    match capi::acquire_provider(provider, container != 0, ptype, flags)
        .and_then(|o| CONTEXTS.with(|c| c.open_provider(o)))
    {
        Ok(h) => {
            write_ptr(out, h);
            1
        }
        Err(e) => crypt_fail(e),
    }
}

/// `BOOL CryptAcquireContextW(HCRYPTPROV *phProv, LPCWSTR szContainer,
/// LPCWSTR szProvider, DWORD dwProvType, DWORD dwFlags)` (D738 item 6).
#[unsafe(no_mangle)]
pub extern "system" fn CryptAcquireContextW(out: Ptr, container: Ptr, provider: Ptr, ptype: u32, flags: u32) -> u32 {
    let out = nt_types::wide(out);
    let container = nt_types::wide(container);
    let provider = nt_types::wide(provider);
    let mut unit = |i: usize| GuestPtr::<u16>::new(provider).add(i).read();
    acquire(out, container, (provider != 0).then_some(&mut unit as &mut dyn FnMut(usize) -> u16), ptype, flags)
}

/// `BOOL CryptAcquireContextA(...)`: the names in code page 1252 (D48).
#[unsafe(no_mangle)]
pub extern "system" fn CryptAcquireContextA(out: Ptr, container: Ptr, provider: Ptr, ptype: u32, flags: u32) -> u32 {
    let out = nt_types::wide(out);
    let container = nt_types::wide(container);
    let provider = nt_types::wide(provider);
    let mut unit = |i: usize| rtl::cp1252::to_unicode(GuestPtr::<u8>::new(provider + i as u64).read());
    acquire(out, container, (provider != 0).then_some(&mut unit as &mut dyn FnMut(usize) -> u16), ptype, flags)
}

/// `BOOL CryptReleaseContext(HCRYPTPROV hProv, DWORD dwFlags)`: a nonzero
/// `dwFlags` still releases the context, then fails (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CryptReleaseContext(h: SPtr, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    // Its hashes are orphaned with it (D747 §7): contexts, then hashes.
    let closed = CONTEXTS.with(|c| {
        let closed = c.close(h);
        if closed {
            HASHES.with(|t| t.orphan(h));
        }
        closed
    });
    if !closed {
        return crypt_fail(capi::NTE_BAD_UID);
    }
    if flags != 0 {
        return crypt_fail(capi::NTE_BAD_FLAGS);
    }
    1
}

/// `BOOL CryptGenRandom(HCRYPTPROV hProv, DWORD dwLen, BYTE *pbBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn CryptGenRandom(h: SPtr, len: u32, buffer: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    if !CONTEXTS.with(|c| c.live(h)) {
        return crypt_fail(capi::NTE_BAD_UID);
    }
    k::ProcessPrng(buffer, u64::from(len))
}

// ---------------------------------------------------------------------------
// Hashing through the legacy CryptoAPI (D747): `CALG_MD5` and `CALG_SHA1` on
// every context, `CALG_SHA_256` on a `PROV_RSA_AES` one; no keyed hashes.

/// The process's hash objects (`cng::capi::Hashes`): a handle is a number.
/// Taken after `CONTEXTS` when both are held.
static HASHES: SpinLock<capi::Hashes> = SpinLock::new(capi::Hashes::new());

/// `BOOL CryptCreateHash(HCRYPTPROV hProv, ALG_ID Algid, HCRYPTKEY hKey,
/// DWORD dwFlags, HCRYPTHASH *phHash)` (D747 §3).
#[unsafe(no_mangle)]
pub extern "system" fn CryptCreateHash(prov: SPtr, alg: u32, key: u32, flags: u32, out: Ptr) -> u32 {
    let prov = nt_types::wide_s(prov);
    let key = u64::from(key);
    let out = nt_types::wide(out);
    if out == 0 {
        return crypt_fail(capi::ERROR_INVALID_PARAMETER);
    }
    match CONTEXTS.with(|c| HASHES.with(|t| t.create(prov, c.kind(prov), alg, key, flags))) {
        Ok(h) => {
            write_ptr(out, h);
            1
        }
        Err(e) => crypt_fail(e),
    }
}

/// `BOOL CryptHashData(HCRYPTHASH hHash, const BYTE *pbData, DWORD
/// dwDataLen, DWORD dwFlags)` (D747 §4): the data copied in 1 KiB pieces,
/// none of them read under the lock.
#[unsafe(no_mangle)]
pub extern "system" fn CryptHashData(h: u32, data: Ptr, len: u32, flags: u32) -> u32 {
    let h = u64::from(h);
    let data = nt_types::wide(data);
    if let Err(e) = HASHES.with(|t| t.check_data(h, flags)) {
        return crypt_fail(e);
    }
    let mut piece = [0u8; 1024];
    let mut done = 0u64;
    while done < u64::from(len) {
        let n = (u64::from(len) - done).min(piece.len() as u64) as usize;
        ptr::read_bytes_into(GuestPtr::new(data + done), &mut piece[..n]);
        if let Err(e) = HASHES.with(|t| t.update(h, &piece[..n])) {
            return crypt_fail(e);
        }
        done += n as u64;
    }
    1
}

/// `BOOL CryptGetHashParam(HCRYPTHASH hHash, DWORD dwParam, BYTE *pbData,
/// DWORD *pdwDataLen, DWORD dwFlags)` (D747 §5).
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetHashParam(h: u32, param: u32, data: Ptr, len: Ptr, flags: u32) -> u32 {
    let h = u64::from(h);
    let data = nt_types::wide(data);
    let len = nt_types::wide(len);
    if len == 0 {
        return crypt_fail(capi::ERROR_INVALID_PARAMETER);
    }
    let value = match HASHES.with(|t| t.param(h, param, flags)) {
        Ok(v) => v,
        Err(e) => return crypt_fail(e),
    };
    let fits = capi::fits(data != 0, read_u32(len), value.len);
    write_u32(len, value.len as u32);
    match fits {
        Ok(true) => {
            ptr::write_bytes(GuestPtr::new(data), &value.bytes[..value.len]);
            1
        }
        Ok(false) => 1,
        Err(e) => crypt_fail(e),
    }
}

/// `BOOL CryptDestroyHash(HCRYPTHASH hHash)` (D747 §6).
#[unsafe(no_mangle)]
pub extern "system" fn CryptDestroyHash(h: u32) -> u32 {
    let h = u64::from(h);
    match HASHES.with(|t| t.destroy(h)) {
        Ok(()) => 1,
        Err(e) => crypt_fail(e),
    }
}

// ---------------------------------------------------------------------------
// Providers, parameters and keys (D904). minwine's contexts are verification
// contexts with no key pair, and nothing makes a key (D747 §2): the key
// functions fail as Learn says they do for a key that does not exist.

/// The size protocol of `CryptGetProvParam` and `CryptEnumProviders`
/// (Learn): `*len` set to `bytes.len()`; with `data` NULL that is all,
/// with a short buffer `ERROR_MORE_DATA`, else the bytes are copied.
/// `Ok(true)` when they were.
fn give(data: u64, len: u64, bytes: &[u8]) -> Result<bool, u32> {
    let fits = capi::fits(data != 0, read_u32(len), bytes.len());
    write_u32(len, bytes.len() as u32);
    if fits? {
        ptr::write_bytes(GuestPtr::new(data), bytes);
        return Ok(true);
    }
    Ok(false)
}

/// `BOOL CryptEnumProvidersW(DWORD dwIndex, DWORD *pdwReserved, DWORD
/// dwFlags, DWORD *pdwProvType, LPWSTR szProvName, DWORD *pcbProvName)`
/// (D904): the four providers minwine opens, in their registry order;
/// the name's size in bytes with its NUL.
#[unsafe(no_mangle)]
pub extern "system" fn CryptEnumProvidersW(
    index: u32,
    reserved: Ptr,
    flags: u32,
    ptype: Ptr,
    name: Ptr,
    len: Ptr,
) -> u32 {
    let reserved = nt_types::wide(reserved);
    let ptype = nt_types::wide(ptype);
    let name = nt_types::wide(name);
    let len = nt_types::wide(len);
    if len == 0 {
        return crypt_fail(capi::ERROR_INVALID_PARAMETER);
    }
    let (n, t) = match capi::enum_provider(index, reserved != 0, flags) {
        Ok(p) => p,
        Err(e) => return crypt_fail(e),
    };
    let mut wide = [0u8; 2 * 64];
    for (i, b) in n.bytes().enumerate() {
        wide[2 * i] = b;
    }
    if ptype != 0 {
        write_u32(ptype, t);
    }
    match give(name, len, &wide[..2 * (n.len() + 1)]) {
        Ok(_) => 1,
        Err(e) => crypt_fail(e),
    }
}

/// `BOOL CryptGetProvParam(HCRYPTPROV hProv, DWORD dwParam, BYTE *pbData,
/// DWORD *pdwDataLen, DWORD dwFlags)` (D904): `PP_NAME`, `PP_PROVTYPE`,
/// `PP_IMPTYPE`, `PP_VERSION` and `PP_ENUMALGS` (the context's hashes).
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetProvParam(prov: Ptr, param: u32, data: Ptr, len: Ptr, flags: u32) -> u32 {
    let prov = nt_types::wide(prov);
    let data = nt_types::wide(data);
    let len = nt_types::wide(len);
    if len == 0 {
        return crypt_fail(capi::ERROR_INVALID_PARAMETER);
    }
    // The size first, without moving an enumeration; then the value, which
    // moves it only when the buffer takes it.
    let probe = match CONTEXTS.with(|c| c.prov_param(prov, param, flags, false)) {
        Ok(v) => v,
        Err(e) => return crypt_fail(e),
    };
    let (bytes, n) = probe.bytes();
    let room = data != 0 && read_u32(len) as usize >= n;
    if room && param == capi::PP_ENUMALGS {
        let _ = CONTEXTS.with(|c| c.prov_param(prov, param, flags, true));
    }
    match give(data, len, &bytes[..n]) {
        Ok(_) => 1,
        Err(e) => crypt_fail(e),
    }
}

/// `BOOL CryptGetUserKey(HCRYPTPROV hProv, DWORD dwKeySpec, HCRYPTKEY
/// *phUserKey)` (D904): `NTE_NO_KEY` on every live context.
#[unsafe(no_mangle)]
pub extern "system" fn CryptGetUserKey(prov: Ptr, _key_spec: u32, _out: Ptr) -> u32 {
    let prov = nt_types::wide(prov);
    crypt_fail(CONTEXTS.with(|c| capi::user_key(c, prov)))
}

/// `BOOL CryptDestroyKey(HCRYPTKEY hKey)` (D904): no handle names a key.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDestroyKey(_key: Ptr) -> u32 {
    crypt_fail(capi::no_key())
}

/// `BOOL CryptExportKey(HCRYPTKEY hKey, HCRYPTKEY hExpKey, DWORD dwBlobType,
/// DWORD dwFlags, BYTE *pbData, DWORD *pdwDataLen)` (D904): no handle names
/// a key.
#[unsafe(no_mangle)]
pub extern "system" fn CryptExportKey(
    _key: Ptr,
    _exp_key: Ptr,
    _blob_type: u32,
    _flags: u32,
    _data: Ptr,
    _len: Ptr,
) -> u32 {
    crypt_fail(capi::no_key())
}

/// `BOOL CryptDecrypt(HCRYPTKEY hKey, HCRYPTHASH hHash, BOOL Final, DWORD
/// dwFlags, BYTE *pbData, DWORD *pdwDataLen)` (D904): no handle names a
/// key.
#[unsafe(no_mangle)]
pub extern "system" fn CryptDecrypt(_key: Ptr, _hash: Ptr, _final: u32, _flags: u32, _data: Ptr, _len: Ptr) -> u32 {
    crypt_fail(capi::no_key())
}

/// `BOOL CryptSignHashW(HCRYPTHASH hHash, DWORD dwKeySpec, LPCWSTR
/// szDescription, DWORD dwFlags, BYTE *pbSignature, DWORD *pdwSigLen)`
/// (D904): the hash, flags and key spec checked, then `NTE_NO_KEY`, for the
/// size query too (a signature's size is its key's).
#[unsafe(no_mangle)]
pub extern "system" fn CryptSignHashW(
    h: Ptr,
    key_spec: u32,
    _description: Ptr,
    flags: u32,
    _sig: Ptr,
    len: Ptr,
) -> u32 {
    let h = nt_types::wide(h);
    let len = nt_types::wide(len);
    let e = HASHES.with(|t| t.sign(h, key_spec, flags));
    if len == 0 && e == capi::NTE_NO_KEY {
        return crypt_fail(capi::ERROR_INVALID_PARAMETER);
    }
    crypt_fail(e)
}

/// `BOOL CryptSetHashParam(HCRYPTHASH hHash, DWORD dwParam, const BYTE
/// *pbData, DWORD dwFlags)` (D904): `HP_HASHVAL` sets the value, of the
/// hash's size, and finishes the hash.
#[unsafe(no_mangle)]
pub extern "system" fn CryptSetHashParam(h: Ptr, param: u32, data: Ptr, flags: u32) -> u32 {
    let h = nt_types::wide(h);
    let data = nt_types::wide(data);
    if param == capi::HP_HASHVAL && data == 0 && HASHES.with(|t| t.size_of(h)).is_some() && flags == 0 {
        return crypt_fail(capi::ERROR_INVALID_PARAMETER);
    }
    // The bytes are read before the lock is taken.
    let mut value = [0u8; 32];
    if param == capi::HP_HASHVAL
        && flags == 0
        && let Some(n) = HASHES.with(|t| t.size_of(h))
    {
        ptr::read_bytes_into(GuestPtr::new(data), &mut value[..n]);
    }
    match HASHES.with(|t| t.set_param(h, param, flags, |v| v.copy_from_slice(&value[..v.len()]))) {
        Ok(()) => 1,
        Err(e) => crypt_fail(e),
    }
}

/// `BOOLEAN SystemFunction036(PVOID RandomBuffer, ULONG RandomBufferLength)`
/// (`RtlGenRandom`): TRUE, the bytes from `ProcessPrng`.
#[unsafe(no_mangle)]
pub extern "system" fn SystemFunction036(buffer: Ptr, len: u32) -> u8 {
    let buffer = nt_types::wide(buffer);
    k::ProcessPrng(buffer, u64::from(len)) as u8
}
