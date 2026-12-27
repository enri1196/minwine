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
//! D1309 completes the CryptoAPI: contexts, hashes and providers
//! (`crypt.rs`), keys (`cryptkey.rs`), key containers (`keyset.rs`), over
//! bcrypt.dll's RSA (`engine.rs`).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod account;
mod aclentries;
mod ansi;
mod condition;
mod credentials;
mod crypt;
mod cryptkey;
mod engine;
mod eventlog;
mod imports;
mod inheritance;
mod keyset;
mod logon;
mod lsa;
mod objsec;
mod privname;
mod regkey;
mod secinfo;
mod security;
mod services;
mod shutdown;
mod store;
mod text;
mod tracing;
mod tree;
mod trustee;
mod user;

use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of, read_u16, read_u32, write_ptr, write_u32};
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

/// `BOOLEAN SystemFunction036(PVOID RandomBuffer, ULONG RandomBufferLength)`
/// (`RtlGenRandom`): TRUE, the bytes from `ProcessPrng`.
#[unsafe(no_mangle)]
pub extern "system" fn SystemFunction036(buffer: Ptr, len: u32) -> u8 {
    let buffer = nt_types::wide(buffer);
    k::ProcessPrng(buffer, u64::from(len)) as u8
}
