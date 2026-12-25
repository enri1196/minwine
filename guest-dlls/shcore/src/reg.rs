//! The shell's registry helpers, which shlwapi.dll forwards here
//! (`api-ms-win-downlevel-shlwapi-l2-1-0`, M11, D1324): each is one or two of
//! kernelbase's `Reg*` functions, in the width it was called in. What Learn
//! leaves open is answered as those answer it (inferred).

use guest_common::ptr;
use guest_common::{exports, exports_aw};
use nt_types::{SPtr, wide_s};
use shell::uskey::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

use crate::imports::{self as k, LocalBlock};
use crate::text::widened;

const SUCCESS: u32 = 0;
const FILE_NOT_FOUND: u32 = 2;
const NOT_ENOUGH_MEMORY: u32 = 8;
const GEN_FAILURE: u32 = 31;
const INVALID_PARAMETER: u32 = 87;
const DIR_NOT_EMPTY: u32 = 145;
const MAX_PATH: u32 = 260;

const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
/// `RRF_RT_ANY`.
const ANY: u32 = 0xFFFF;
/// `RRF_RT_REG_SZ`: a `REG_EXPAND_SZ` too, once it is expanded.
const STRING: u32 = 2;

const KEY_SET_VALUE: u32 = 2;
const KEY_READ: u32 = 0x2_0019;
const DELETE: u32 = 0x1_0000;
const MAXIMUM_ALLOWED: u32 = 0x200_0000;

fn open(key: u64, sub: u64, sam: u32, wide: bool) -> Result<u64, u32> {
    let mut out: SPtr = 0;
    let f = if wide { k::RegOpenKeyExW } else { k::RegOpenKeyExA };
    match f(key, sub, 0, sam, ptr::addr_of(&mut out)) {
        SUCCESS => Ok(wide_s(out)),
        r => Err(r),
    }
}

/// `RegGetValue` in one width.
fn get(wide: bool) -> fn(u64, u64, u64, u32, u64, u64, u64) -> u32 {
    if wide { k::RegGetValueW } else { k::RegGetValueA }
}

/// `SRRF_*` flags as `RegGetValue`'s. The types and the flags from bit 28 on
/// are the same; `SRRF_RM_*` names the boot modes in which the value may be
/// read, and this is a normal boot always (the error for another is inferred).
fn restricted(flags: u32) -> Result<u32, u32> {
    const MODES: u32 = 0x7_0000;
    const NORMAL: u32 = 0x1_0000;
    if flags & MODES != 0 && flags & NORMAL == 0 { Err(GEN_FAILURE) } else { Ok(flags & !MODES) }
}

exports_aw! {
    /// `LSTATUS SHCopyKey(HKEY hkeySrc, PCTSTR pszSrcSubKey, HKEY hkeyDest,
    /// DWORD fReserved)`
    fn SHCopyKeyA/SHCopyKeyW(from: SPtr, sub: Ptr, to: SPtr, _reserved: u32; wide) -> u32 {
        let Some((sub, _w)) = widened(sub, wide) else { return NOT_ENOUGH_MEMORY };
        k::RegCopyTreeW(from, sub, to)
    }
    /// `LSTATUS SHDeleteEmptyKey(HKEY hkey, PCTSTR pszSubKey)`: a key with
    /// subkeys or values is `ERROR_DIR_NOT_EMPTY` (inferred: Learn only says
    /// that it is not deleted).
    fn SHDeleteEmptyKeyA/SHDeleteEmptyKeyW(key: SPtr, sub: Ptr; wide) -> u32 {
        let opened = match open(key, sub, KEY_READ | DELETE, wide) {
            Ok(k) => k,
            Err(e) => return e,
        };
        let (mut keys, mut values) = (0u32, 0u32);
        let r = k::RegQueryInfoKeyW(
            opened, 0, 0, 0, ptr::addr_of(&mut keys), 0, 0, ptr::addr_of(&mut values), 0, 0, 0, 0,
        );
        k::RegCloseKey(opened);
        match r {
            SUCCESS if keys != 0 || values != 0 => DIR_NOT_EMPTY,
            SUCCESS if wide => k::RegDeleteKeyExW(key, sub, 0, 0),
            SUCCESS => k::RegDeleteKeyExA(key, sub, 0, 0),
            r => r,
        }
    }
    /// `LSTATUS SHDeleteKey(HKEY hkey, PCTSTR pszSubKey)`: without a subkey,
    /// what is below the key (inferred).
    fn SHDeleteKeyA/SHDeleteKeyW(key: SPtr, sub: Ptr; wide) -> u32 {
        if wide { k::RegDeleteTreeW(key, sub) } else { k::RegDeleteTreeA(key, sub) }
    }
    /// `LSTATUS SHDeleteValue(HKEY hkey, PCTSTR pszSubKey, PCTSTR pszValue)`
    fn SHDeleteValueA/SHDeleteValueW(key: SPtr, sub: Ptr, name: Ptr; wide) -> u32 {
        if wide { k::RegDeleteKeyValueW(key, sub, name) } else { k::RegDeleteKeyValueA(key, sub, name) }
    }
    /// `LSTATUS SHEnumKeyEx(HKEY hkey, DWORD dwIndex, PTSTR pszName, DWORD
    /// *pcchName)`
    fn SHEnumKeyExA/SHEnumKeyExW(key: SPtr, index: u32, name: Ptr, cch: Ptr; wide) -> u32 {
        let f = if wide { k::RegEnumKeyExW } else { k::RegEnumKeyExA };
        f(key, index, name, cch, 0, 0, 0, 0)
    }
    /// `LSTATUS SHEnumValue(HKEY hkey, DWORD dwIndex, PTSTR pszValueName, DWORD
    /// *pcchValueName, DWORD *pdwType, void *pvData, DWORD *pcbData)`
    fn SHEnumValueA/SHEnumValueW(key: SPtr, index: u32, name: Ptr, cch: Ptr, kind: Ptr, data: Ptr, size: Ptr; wide) -> u32 {
        let f = if wide { k::RegEnumValueW } else { k::RegEnumValueA };
        f(key, index, name, cch, 0, kind, data, size)
    }
    /// `LSTATUS SHGetValue(HKEY hkey, PCTSTR pszSubKey, PCTSTR pszValue, DWORD
    /// *pdwType, void *pvData, DWORD *pcbData)`: strings end with a terminator,
    /// and a `REG_EXPAND_SZ` is expanded and named `REG_SZ`, as
    /// `SHRegGetValue` does it (inferred here).
    fn SHGetValueA/SHGetValueW(key: SPtr, sub: Ptr, name: Ptr, kind: Ptr, data: Ptr, size: Ptr; wide) -> u32 {
        get(wide)(key, sub, name, ANY, kind, data, size)
    }
    /// `LSTATUS SHSetValue(HKEY hkey, PCTSTR pszSubKey, PCTSTR pszValue, DWORD
    /// dwType, const void *pvData, DWORD cbData)`: a subkey that is not there
    /// is made (inferred), and any type is stored (Learn names `REG_SZ`).
    fn SHSetValueA/SHSetValueW(key: SPtr, sub: Ptr, name: Ptr, kind: u32, data: Ptr, size: u32; wide) -> u32 {
        let f = if wide { k::RegSetKeyValueW } else { k::RegSetKeyValueA };
        f(key, sub, name, kind, data, size)
    }
    /// `LSTATUS SHQueryInfoKey(HKEY hkey, DWORD *pcSubKeys, DWORD
    /// *pcchMaxSubKeyLen, DWORD *pcValues, DWORD *pcchMaxValueNameLen)`
    fn SHQueryInfoKeyA/SHQueryInfoKeyW(key: SPtr, keys: Ptr, key_len: Ptr, values: Ptr, value_len: Ptr; wide) -> u32 {
        let f = if wide { k::RegQueryInfoKeyW } else { k::RegQueryInfoKeyA };
        f(key, 0, 0, 0, keys, key_len, 0, values, value_len, 0, 0, 0)
    }
    /// `LSTATUS SHQueryValueEx(HKEY hkey, PCTSTR pszValue, DWORD *pdwReserved,
    /// DWORD *pdwType, void *pvData, DWORD *pcbData)`: as `SHGetValue`.
    fn SHQueryValueExA/SHQueryValueExW(key: SPtr, name: Ptr, reserved: Ptr, kind: Ptr, data: Ptr, size: Ptr; wide) -> u32 {
        if reserved != 0 {
            return INVALID_PARAMETER;
        }
        get(wide)(key, 0, name, ANY, kind, data, size)
    }
    /// `LSTATUS SHRegGetValue(HKEY hkey, PCTSTR pszSubKey, PCTSTR pszValue,
    /// SRRF srrfFlags, DWORD *pdwType, void *pvData, DWORD *pcbData)`
    fn SHRegGetValueA/SHRegGetValueW(
        key: SPtr, sub: Ptr, name: Ptr, flags: u32, kind: Ptr, data: Ptr, size: Ptr; wide
    ) -> u32 {
        restricted(flags).map_or_else(|e| e, |flags| get(wide)(key, sub, name, flags, kind, data, size))
    }
    /// `LSTATUS SHRegGetPath(HKEY hKey, PCTSTR pcszSubKey, PCTSTR pcszValue,
    /// PTSTR pszPath, DWORD dwFlags)`: `MAX_PATH` characters.
    fn SHRegGetPathA/SHRegGetPathW(key: SPtr, sub: Ptr, name: Ptr, path: Ptr, _reserved: u32; wide) -> u32 {
        if path == 0 {
            return INVALID_PARAMETER;
        }
        let mut size = MAX_PATH << u32::from(wide);
        get(wide)(key, sub, name, STRING, 0, path, ptr::addr_of(&mut size))
    }
    /// `LSTATUS SHRegSetPath(HKEY hKey, PCTSTR pcszSubKey, PCTSTR pcszValue,
    /// PCTSTR pcszPath, DWORD dwFlags)`: the subkey must exist (Learn).
    fn SHRegSetPathA/SHRegSetPathW(key: SPtr, sub: Ptr, name: Ptr, path: Ptr, _reserved: u32; wide) -> u32 {
        if path == 0 {
            return INVALID_PARAMETER;
        }
        let (Some((path, _p)), Some((name, _n))) = (widened(path, wide), widened(name, wide)) else {
            return NOT_ENOUGH_MEMORY;
        };
        let key = match open(key, sub, KEY_SET_VALUE, wide) {
            Ok(k) => k,
            Err(e) => return e,
        };
        let Some(buffer) = LocalBlock::new(2 * u64::from(MAX_PATH)) else {
            k::RegCloseKey(key);
            return NOT_ENOUGH_MEMORY;
        };
        let short = k::PathUnExpandEnvStringsW(path, buffer.addr(), MAX_PATH) != 0;
        let (text, kind) = if short { (buffer.addr(), REG_EXPAND_SZ) } else { (path, REG_SZ) };
        let r = k::RegSetValueExW(key, name, 0, kind, text, 2 * (k::lstrlenW(text) as u32 + 1));
        k::RegCloseKey(key);
        r
    }
}

exports! {
    /// `HKEY SHRegDuplicateHKey(HKEY hkey)`: NULL when it cannot be
    /// (inferred).
    fn SHRegDuplicateHKey(key: SPtr) -> u64 { open(key, 0, MAXIMUM_ALLOWED, true).unwrap_or(0) }
    /// `int SHRegGetIntW(HKEY hk, PCWSTR pwzKey, int iDefault)`
    fn SHRegGetIntW(key: SPtr, name: Ptr, default: i32) -> i32 {
        let mut text = [0u16; 32];
        let mut size = 64u32;
        let at = ptr::addr_of(&mut text);
        match get(true)(key, 0, name, STRING, 0, at, ptr::addr_of(&mut size)) {
            SUCCESS => k::StrToIntW(at),
            _ => default,
        }
    }
    /// `LSTATUS SHRegGetValueFromHKCUHKLM(PCWSTR pwszKey, PCWSTR pwszValue, SRRF
    /// srrfFlags, DWORD *pdwType, void *pvData, DWORD *pcbData)`
    fn SHRegGetValueFromHKCUHKLM(path: Ptr, name: Ptr, flags: u32, kind: Ptr, data: Ptr, size: Ptr) -> u32 {
        let flags = match restricted(flags) {
            Ok(f) => f,
            Err(e) => return e,
        };
        let had = if size == 0 { 0 } else { ptr::read_u32(size) };
        let r = k::RegGetValueW(HKEY_CURRENT_USER, path, name, flags, kind, data, size);
        if r != FILE_NOT_FOUND {
            return r;
        }
        if size != 0 {
            ptr::write_u32(size, had);
        }
        k::RegGetValueW(HKEY_LOCAL_MACHINE, path, name, flags, kind, data, size)
    }
}
