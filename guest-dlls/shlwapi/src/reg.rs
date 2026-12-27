//! The functions of user-specific registry keys (`SHReg*US*`) that no API set
//! names, so that shlwapi has them itself (M11, D1324). kernelbase's
//! `shl_reg.rs` makes the `HUSKEY` blocks they read.

use guest_common::ptr::{self, GuestPtr};
use guest_common::{exports, exports_aw, field};
use nt_types::{SPtr, wide_s};
use shell::text::Text;
use shell::uskey::{self, Roots, UsKey};

use crate::base::{self, Wide, g};
use crate::imports as k;
use crate::late;
use crate::paths::{at, terminated};

const SUCCESS: u32 = 0;
const FILE_NOT_FOUND: u32 = 2;
const INVALID_HANDLE: u32 = 6;
const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_PARAMETER: u32 = 87;

/// The block of a handle.
fn block(h: u64) -> Result<GuestPtr<UsKey>, u32> {
    let p = GuestPtr::<UsKey>::new(h);
    if h == 0 || field!(p, UsKey.magic).read() != UsKey::MAGIC {
        return Err(INVALID_HANDLE);
    }
    Ok(p)
}

/// Its keys under the user's and the machine's root.
fn keys(h: u64) -> Result<(u64, u64), u32> {
    let p = block(h)?;
    Ok((wide_s(field!(p, UsKey.user).read()), wide_s(field!(p, UsKey.machine).read())))
}

fn path(h: u64) -> Result<u64, u32> {
    Ok(nt_types::wide(field!(block(h)?, UsKey.path).read()))
}

/// The key an enumeration reads.
fn read_key(h: u64, flags: u32) -> Result<u64, u32> {
    let (user, machine) = keys(h)?;
    match uskey::reads(flags, user, machine) {
        None => Err(INVALID_PARAMETER),
        Some(0) => Err(FILE_NOT_FOUND),
        Some(key) => Ok(key),
    }
}

/// Make a key below one of the roots.
fn create(root: u64, path: u64, sam: u32) -> u32 {
    let mut key: SPtr = 0;
    let r = k::RegCreateKeyExW(root, path, 0, 0, 0, sam, 0, base::addr_of(&mut key), 0);
    if r == SUCCESS {
        k::RegCloseKey(wide_s(key));
    }
    r
}

/// Open the keys that a write to `flags`' roots made and the handle lacks, so
/// that it reads what it wrote (inferred).
fn adopt(h: u64, path: u64, flags: u32) {
    const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    let (Ok(p), Some(roots)) = (block(h), uskey::writes(flags)) else { return };
    for ((root, _), at) in
        roots.into_iter().zip([field!(p, UsKey.user), field!(p, UsKey.machine)]).filter_map(|(r, at)| Some((r?, at)))
    {
        if at.read() == 0 {
            let mut key: SPtr = 0;
            if k::RegOpenKeyExW(root, path, 0, MAXIMUM_ALLOWED, base::addr_of(&mut key)) == SUCCESS {
                at.write(key);
            }
        }
    }
}

/// The bytes of an ANSI registry string in UTF-16.
fn data_from_ansi(data: u64, size: u32) -> Option<Wide> {
    let n = k::MultiByteToWideChar(base::CP_ACP, 0, data, size as i32, 0, 0);
    let mut v = base::zeros::<u16>(n.max(0) as usize)?;
    k::MultiByteToWideChar(base::CP_ACP, 0, data, size as i32, v.as_mut_ptr() as u64, n);
    Some(v)
}

fn or_error(r: Result<u32, u32>) -> u32 {
    r.unwrap_or_else(|e| e)
}

exports_aw! {
    /// `LONG SHRegCreateUSKey(PCTSTR pszPath, REGSAM samDesired, HUSKEY
    /// hRelativeUSKey, HUSKEY *phNewUSKey, DWORD dwFlags)`: a key that is there
    /// is opened, whether the flag forces it or not (inferred); no root is
    /// `ERROR_INVALID_PARAMETER` (inferred).
    fn SHRegCreateUSKeyA/SHRegCreateUSKeyW(name: Ptr, sam: u32, relative: SPtr, out: Ptr, flags: u32; wide) -> u32 {
        if out == 0 {
            return INVALID_PARAMETER;
        }
        ptr::write_ptr(out, 0);
        let Some(roots) = uskey::writes(flags).filter(|_| name != 0) else { return INVALID_PARAMETER };
        let mut full = base::empty();
        let whole = |full: &mut Wide| {
            if relative != 0 {
                let base = g(path(relative)?, true);
                base::push(full, (0..base.len()).map(|i| base.at(i))).ok_or(NOT_ENOUGH_MEMORY)?;
                base::push(full, [0x5C]).ok_or(NOT_ENOUGH_MEMORY)?;
            }
            let own = terminated(name, wide).ok_or(NOT_ENOUGH_MEMORY)?;
            base::push(full, own.iter().copied()).ok_or(NOT_ENOUGH_MEMORY)
        };
        if let Err(e) = whole(&mut full) {
            return e;
        }
        for (root, _) in roots.into_iter().flatten() {
            let r = create(root, at(&full), sam);
            if r != SUCCESS {
                return r;
            }
        }
        k::SHRegOpenUSKeyW(at(&full), sam, 0, out, u32::from(roots[0].is_none()))
    }
    /// `LONG SHRegDeleteEmptyUSKey(HUSKEY hUSKey, PCTSTR pszSubKey,
    /// SHREGDEL_FLAGS delRegFlags)`: from both, it succeeds when one had it
    /// (inferred).
    fn SHRegDeleteEmptyUSKeyA/SHRegDeleteEmptyUSKeyW(key: SPtr, name: Ptr, flags: u32; wide) -> u32 {
        let (user, machine) = match keys(key) {
            Ok(k) => k,
            Err(e) => return e,
        };
        let delete = |key: u64| match key {
            0 => FILE_NOT_FOUND,
            _ if wide => late::SHDeleteEmptyKeyW(key, name),
            _ => late::SHDeleteEmptyKeyA(key, name),
        };
        match uskey::roots(flags) {
            None => INVALID_PARAMETER,
            Some(Roots::User) => delete(user),
            Some(Roots::Machine) => delete(machine),
            Some(Roots::Either) => match delete(user) {
                FILE_NOT_FOUND => delete(machine),
                r => r,
            },
            Some(Roots::Both) => match (delete(user), delete(machine)) {
                (FILE_NOT_FOUND, r) | (r, FILE_NOT_FOUND) | (SUCCESS, r) => r,
                (r, _) => r,
            },
        }
    }
    /// `LONG SHRegEnumUSValue(HUSKEY hUSkey, DWORD dwIndex, PTSTR
    /// pszValueName, DWORD *pcchValueName, DWORD *pdwType, void *pvData, DWORD
    /// *pcbData, SHREGENUM_FLAGS enumRegFlags)`
    fn SHRegEnumUSValueA/SHRegEnumUSValueW(
        key: SPtr, index: u32, name: Ptr, cch: Ptr, kind: Ptr, data: Ptr, size: Ptr, flags: u32; wide
    ) -> u32 {
        let f = if wide { k::RegEnumValueW } else { k::RegEnumValueA };
        or_error(read_key(key, flags).map(|key| f(key, index, name, cch, 0, kind, data, size)))
    }
    /// `LONG SHRegQueryInfoUSKey(HUSKEY hUSKey, DWORD *pcSubKeys, DWORD
    /// *pcchMaxSubKeyLen, DWORD *pcValues, DWORD *pcchMaxValueNameLen,
    /// SHREGENUM_FLAGS enumRegFlags)`
    fn SHRegQueryInfoUSKeyA/SHRegQueryInfoUSKeyW(
        key: SPtr, keys: Ptr, key_len: Ptr, values: Ptr, value_len: Ptr, flags: u32; wide
    ) -> u32 {
        let f = if wide { k::RegQueryInfoKeyW } else { k::RegQueryInfoKeyA };
        or_error(read_key(key, flags).map(|key| f(key, 0, 0, 0, keys, key_len, 0, values, value_len, 0, 0, 0)))
    }
    /// `LONG SHRegWriteUSValue(HUSKEY hUSKey, PCTSTR pszValue, DWORD dwType,
    /// const void *pvData, DWORD cbData, DWORD dwFlags)`: under each root by the
    /// handle's path, as `SHRegSetUSValue` writes it.
    fn SHRegWriteUSValueA/SHRegWriteUSValueW(
        key: SPtr, name: Ptr, kind: u32, data: Ptr, size: u32, flags: u32; wide
    ) -> u32 {
        // REG_SZ, REG_EXPAND_SZ and REG_MULTI_SZ.
        let text = !wide && matches!(kind, 1 | 2 | 7) && data != 0 && size != 0;
        let path = match path(key) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let name_w = if wide || name == 0 { None } else { terminated(name, false) };
        let data_w = if text { data_from_ansi(data, size) } else { None };
        if (!wide && name != 0 && name_w.is_none()) || (text && data_w.is_none()) {
            return NOT_ENOUGH_MEMORY;
        }
        let name = name_w.as_ref().map_or(name, at);
        let (data, size) = data_w.as_ref().map_or((data, size), |d| (at(d), 2 * d.len() as u32));
        let r = k::SHRegSetUSValueW(path, name, kind, data, size, flags);
        if r == SUCCESS {
            adopt(key, path, flags);
        }
        r
    }
}

exports! {
    /// `BOOL SHRegGetBoolValueFromHKCUHKLM(PCWSTR pszKey, PCWSTR pszValue, BOOL
    /// fDefault)`: the value's truth, or `fDefault` without one. Learn also
    /// calls `fDefault` "the expected state" and the result a match with it;
    /// that this is the plain value is inferred from the parameter's name.
    fn SHRegGetBoolValueFromHKCUHKLM(path: Ptr, name: Ptr, default: u32) -> u32 {
        k::SHRegGetBoolUSValueW(path, name, 0, default)
    }
}
