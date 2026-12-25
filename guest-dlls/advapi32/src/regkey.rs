//! `RegRenameKey` and `RegEnableReflectionKey` (M11, D1281), which are
//! advapi32's own: `api-ms-win-core-registry-l1` has neither.

use guest_common::ptr::{addr_of, wcslen};
use nt_types::abi::{BuffPtr, UnicodeString};
use nt_types::{Ptr, SPtr, wide, wide_s};

use crate::imports as k;

const SUCCESS: u32 = 0;
const INVALID_PARAMETER: u32 = 87;
/// `DELETE | KEY_WRITE`: what `NtRenameKey` needs, and Learn's right for the
/// caller's own handle.
const RENAME_ACCESS: u32 = 0x0001_0000 | 0x2_0006;

/// Learn: reflection was removed in Windows 7. Valid keys succeed, as
/// `RegDisableReflectionKey`'s (D307).
#[unsafe(no_mangle)]
pub extern "system" fn RegEnableReflectionKey(key: SPtr) -> u32 {
    crate::RegDisableReflectionKey(key)
}

/// `LSTATUS RegRenameKey(HKEY hKey, LPCWSTR lpSubKeyName, LPCWSTR
/// lpNewKeyName)` (Learn): the subkey, or `hKey` itself without a name. A
/// NULL new name is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RegRenameKey(key: SPtr, sub: Ptr, name: Ptr) -> u32 {
    let (key, sub, name) = (wide_s(key), wide(sub), wide(name));
    if name == 0 {
        return INVALID_PARAMETER;
    }
    let units = wcslen(name);
    if units > usize::from(u16::MAX) / 2 {
        return INVALID_PARAMETER;
    }
    let mut new = UnicodeString::counted(BuffPtr::new(name), units);
    let rename = |h: u64, new: &mut UnicodeString| match k::NtRenameKey(h, addr_of(new)) {
        0 => SUCCESS,
        s => k::RtlNtStatusToDosError(s),
    };
    if sub == 0 {
        return rename(key, &mut new);
    }
    let mut h = 0u64;
    match k::RegOpenKeyExW(key, sub, 0, RENAME_ACCESS, addr_of(&mut h)) {
        SUCCESS => {
            let e = rename(h, &mut new);
            k::RegCloseKey(h);
            e
        }
        e => e,
    }
}
