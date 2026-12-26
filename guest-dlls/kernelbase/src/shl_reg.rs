//! shlwapi's user-specific registry keys (`api-ms-win-downlevel-shlwapi-l1-1-0`,
//! M11, D1324): kernelbase's copy, which shlwapi.dll forwards to. An `HUSKEY`
//! is a [`UsKey`] block with one path opened under `HKEY_CURRENT_USER` and
//! `HKEY_LOCAL_MACHINE`; `shell::uskey` says which of the two a flag names.
//!
//! The functions of the group that no API set names are shlwapi's own
//! (`reg.rs` there), over the same block.

use guest_common::ptr::{self, GuestPtr, addr_of};
use guest_common::{exports, exports_aw, field};
use nt_types::{SPtr, narrow, wide_s};
use shell::text::Text;
use shell::uskey::{self, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, Roots, UsKey};

use crate::imports::HeapBlock;
use crate::registry as reg;
use crate::registry_a as ansi;
use crate::shl_path::widened;
use crate::shl_str::g;

const SUCCESS: u32 = 0;
const FILE_NOT_FOUND: u32 = 2;
const INVALID_HANDLE: u32 = 6;
const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_PARAMETER: u32 = 87;
const MORE_DATA: u32 = 234;

const KEY_QUERY_VALUE: u32 = 1;
const KEY_SET_VALUE: u32 = 2;

/// The keys of an `HUSKEY` under the two roots, 0 for one that is not there.
#[derive(Clone, Copy)]
struct Keys {
    user: u64,
    machine: u64,
}

/// The keys of a handle. A predefined `HKEY` stands for itself under both
/// roots (Learn allows them for `SHRegQueryUSValue`).
fn keys(h: u64) -> Result<Keys, u32> {
    if h == 0 {
        return Err(INVALID_HANDLE);
    }
    if (0xFFFF_FFFF_8000_0000..=0xFFFF_FFFF_8000_00FF).contains(&h) {
        return Ok(Keys { user: h, machine: h });
    }
    let p = GuestPtr::<UsKey>::new(h);
    if field!(p, UsKey.magic).read() != UsKey::MAGIC {
        return Err(INVALID_HANDLE);
    }
    Ok(Keys { user: wide_s(field!(p, UsKey.user).read()), machine: wide_s(field!(p, UsKey.machine).read()) })
}

fn close(key: u64) -> u32 {
    if key == 0 { SUCCESS } else { reg::RegCloseKey(narrow(key)) }
}

/// Open `path` below `root`: the key, 0 when it cannot be, and the error.
fn open_below(root: u64, path: u64, sam: u32) -> (u64, u32) {
    if root == 0 {
        return (0, FILE_NOT_FOUND);
    }
    let mut key: SPtr = 0;
    let r = reg::RegOpenKeyExW(narrow(root), narrow(path), 0, sam, narrow(addr_of(&mut key)));
    (if r == SUCCESS { wide_s(key) } else { 0 }, r)
}

/// `path` in UTF-16 opened below the roots, or below `relative`'s keys. It is
/// open when one of the two is; the error of none is the machine's (inferred).
fn open(path: u64, sam: u32, relative: u64, ignore_user: bool) -> Result<(Keys, HeapBlock), u32> {
    let (roots, base) = match relative {
        0 => (Keys { user: HKEY_CURRENT_USER, machine: HKEY_LOCAL_MACHINE }, 0),
        h => {
            let k = keys(h)?;
            let own = wide_s(narrow(h)) < 0xFFFF_FFFF_8000_0000;
            (k, if own { nt_types::wide(field!(GuestPtr::<UsKey>::new(h), UsKey.path).read()) } else { 0 })
        }
    };
    let (user, _) = if ignore_user { (0, SUCCESS) } else { open_below(roots.user, path, sam) };
    let (machine, r) = open_below(roots.machine, path, sam);
    if user == 0 && machine == 0 {
        return Err(r);
    }
    let units = |p: u64| (0..if p == 0 { 0 } else { g(p, true).len() }).map(move |i| g(p, true).at(i));
    let sep = (units(base).next().is_some() && units(path).next().is_some()).then_some(u16::from(b'\\'));
    let Some(full) = HeapBlock::from_units(units(base).chain(sep).chain(units(path))) else {
        close(user);
        close(machine);
        return Err(NOT_ENOUGH_MEMORY);
    };
    Ok((Keys { user, machine }, full))
}

/// The value `name` by `RegQueryValueEx`, of the user's key unless `ignore_user`
/// and else of the machine's, or the default data (Learn).
struct Query {
    name: u64,
    kind: u64,
    data: u64,
    size: u64,
    default: u64,
    default_size: u32,
    wide: bool,
}

impl Query {
    fn from(&self, k: Keys, ignore_user: bool) -> u32 {
        let had = if self.size == 0 { 0 } else { ptr::read_u32(self.size) };
        let mut r = FILE_NOT_FOUND;
        for key in [if ignore_user { 0 } else { k.user }, k.machine] {
            if key == 0 {
                continue;
            }
            if self.size != 0 {
                ptr::write_u32(self.size, had);
            }
            let f = if self.wide { reg::RegQueryValueExW } else { ansi::RegQueryValueExA };
            r = f(narrow(key), narrow(self.name), 0, narrow(self.kind), narrow(self.data), narrow(self.size));
            if r != FILE_NOT_FOUND {
                break;
            }
        }
        if r == SUCCESS { r } else { self.otherwise(r, had) }
    }

    /// The default data for the error `r`, when there is one.
    fn otherwise(&self, r: u32, had: u32) -> u32 {
        if self.default == 0 || self.default_size == 0 || (self.size == 0 && self.data != 0) {
            return r;
        }
        if self.size != 0 {
            ptr::write_u32(self.size, self.default_size);
        }
        if self.data == 0 {
            return SUCCESS;
        }
        if had < self.default_size {
            return MORE_DATA;
        }
        ptr::copy(self.data, self.default, u64::from(self.default_size));
        SUCCESS
    }
}

/// Set a value of `path` under one of the roots, or leave one that is there
/// when it is not `force`d; the key is made (inferred).
#[allow(clippy::too_many_arguments)]
fn store(root: u64, path: u64, name: u64, kind: u32, data: u64, size: u32, force: bool, wide: bool) -> u32 {
    let mut key: SPtr = 0;
    let sam = KEY_QUERY_VALUE | KEY_SET_VALUE;
    let r = reg::RegCreateKeyExW(narrow(root), narrow(path), 0, 0, 0, sam, 0, narrow(addr_of(&mut key)), 0);
    if r != SUCCESS {
        return r;
    }
    let query = if wide { reg::RegQueryValueExW } else { ansi::RegQueryValueExA };
    let set = if wide { reg::RegSetValueExW } else { ansi::RegSetValueExA };
    let there = !force && query(key, narrow(name), 0, 0, 0, 0) == SUCCESS;
    let r = if there { SUCCESS } else { set(key, narrow(name), 0, kind, narrow(data), size) };
    reg::RegCloseKey(key);
    r
}

/// The truth of a value under `key`: a string's, or whether a number is not 0
/// (inferred).
fn truth_of(key: u64, name: u64, wide: bool) -> Option<bool> {
    const ANY: u32 = 0xFFFF;
    if key == 0 {
        return None;
    }
    let (mut data, mut kind, mut size) = ([0u16; 16], 0u32, 32u32);
    let get = if wide { reg::RegGetValueW } else { ansi::RegGetValueA };
    let (kind_at, data_at, size_at) = (addr_of(&mut kind), addr_of(&mut data), addr_of(&mut size));
    if get(narrow(key), 0, narrow(name), ANY, narrow(kind_at), narrow(data_at), narrow(size_at)) != SUCCESS {
        return None;
    }
    match kind {
        1 => uskey::truth(&g(data_at, wide)),
        3 | 4 if size <= 4 => Some(data[0] | data[1] != 0),
        _ => None,
    }
}

exports! {
    /// `LONG SHRegCloseUSKey(HUSKEY hUSKey)`
    fn SHRegCloseUSKey(key: SPtr) -> u32 {
        let k = match keys(key) {
            Ok(k) => k,
            Err(e) => return e,
        };
        // A predefined key stays open.
        if k.user == key {
            return SUCCESS;
        }
        let p = GuestPtr::<UsKey>::new(key);
        field!(p, UsKey.magic).write(0);
        drop(HeapBlock::from_raw(nt_types::wide(field!(p, UsKey.path).read())));
        drop(HeapBlock::from_raw(key));
        let r = close(k.user);
        let s = close(k.machine);
        if r != SUCCESS { r } else { s }
    }
}

exports_aw! {
    /// `LONG SHRegOpenUSKey(PCTSTR pszPath, REGSAM samDesired, HUSKEY
    /// hRelativeUSKey, HUSKEY *phNewUSKey, BOOL fIgnoreHKCU)`
    fn SHRegOpenUSKeyA/SHRegOpenUSKeyW(path: Ptr, sam: u32, relative: SPtr, out: Ptr, ignore: u32; wide) -> u32 {
        if out == 0 {
            return INVALID_PARAMETER;
        }
        ptr::write_ptr(out, 0);
        if path == 0 {
            return INVALID_PARAMETER;
        }
        let Some((path, _w)) = widened(path, wide) else { return NOT_ENOUGH_MEMORY };
        let (k, full) = match open(path, sam, relative, ignore != 0) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let Some(block) = HeapBlock::new(size_of::<UsKey>() as u64) else {
            close(k.user);
            close(k.machine);
            return NOT_ENOUGH_MEMORY;
        };
        let p = GuestPtr::<UsKey>::new(block.addr());
        field!(p, UsKey.magic).write(UsKey::MAGIC);
        field!(p, UsKey.user).write(narrow(k.user));
        field!(p, UsKey.machine).write(narrow(k.machine));
        field!(p, UsKey.path).write(narrow(full.into_raw()));
        ptr::write_ptr(out, block.into_raw());
        SUCCESS
    }
    /// `LONG SHRegEnumUSKey(HUSKEY hUSKey, DWORD dwIndex, PTSTR pszName, DWORD
    /// *pcchName, SHREGENUM_FLAGS enumRegFlags)`
    fn SHRegEnumUSKeyA/SHRegEnumUSKeyW(key: SPtr, index: u32, name: Ptr, cch: Ptr, flags: u32; wide) -> u32 {
        let k = match keys(key) {
            Ok(k) => k,
            Err(e) => return e,
        };
        match uskey::reads(flags, k.user, k.machine) {
            None => INVALID_PARAMETER,
            Some(0) => FILE_NOT_FOUND,
            Some(k) => {
                let f = if wide { reg::RegEnumKeyExW } else { ansi::RegEnumKeyExA };
                f(narrow(k), index, narrow(name), narrow(cch), 0, 0, 0, 0)
            }
        }
    }
    /// `LONG SHRegDeleteUSValue(HUSKEY hUSKey, PCTSTR pszValue,
    /// SHREGDEL_FLAGS delRegFlags)`: from both, it succeeds when one had it
    /// (inferred).
    fn SHRegDeleteUSValueA/SHRegDeleteUSValueW(key: SPtr, name: Ptr, flags: u32; wide) -> u32 {
        let k = match keys(key) {
            Ok(k) => k,
            Err(e) => return e,
        };
        let delete = |key: u64| match key {
            0 => FILE_NOT_FOUND,
            _ if wide => reg::RegDeleteValueW(narrow(key), narrow(name)),
            _ => ansi::RegDeleteValueA(narrow(key), narrow(name)),
        };
        match uskey::roots(flags) {
            None => INVALID_PARAMETER,
            Some(Roots::User) => delete(k.user),
            Some(Roots::Machine) => delete(k.machine),
            Some(Roots::Either) => match delete(k.user) {
                FILE_NOT_FOUND => delete(k.machine),
                r => r,
            },
            Some(Roots::Both) => match (delete(k.user), delete(k.machine)) {
                (FILE_NOT_FOUND, r) | (r, FILE_NOT_FOUND) => r,
                (SUCCESS, r) => r,
                (r, _) => r,
            },
        }
    }
    /// `LONG SHRegQueryUSValue(HUSKEY hUSKey, PCTSTR pszValue, DWORD *pdwType,
    /// void *pvData, DWORD *pcbData, BOOL fIgnoreHKCU, void *pvDefaultData,
    /// DWORD dwDefaultDataSize)`
    fn SHRegQueryUSValueA/SHRegQueryUSValueW(
        key: SPtr, name: Ptr, kind: Ptr, data: Ptr, size: Ptr, ignore: u32, default: Ptr, default_size: u32; wide
    ) -> u32 {
        match keys(key) {
            Ok(k) => Query { name, kind, data, size, default, default_size, wide }.from(k, ignore != 0),
            Err(e) => e,
        }
    }
    /// `LONG SHRegGetUSValue(PCTSTR pszSubKey, PCTSTR pszValue, DWORD *pdwType,
    /// void *pvData, DWORD *pcbData, BOOL fIgnoreHKCU, void *pvDefaultData,
    /// DWORD dwDefaultDataSize)`
    fn SHRegGetUSValueA/SHRegGetUSValueW(
        path: Ptr, name: Ptr, kind: Ptr, data: Ptr, size: Ptr, ignore: u32, default: Ptr, default_size: u32; wide
    ) -> u32 {
        if path == 0 {
            return INVALID_PARAMETER;
        }
        let Some((path, _w)) = widened(path, wide) else { return NOT_ENOUGH_MEMORY };
        let q = Query { name, kind, data, size, default, default_size, wide };
        match open(path, KEY_QUERY_VALUE, 0, ignore != 0) {
            Ok((k, _path)) => {
                let r = q.from(k, ignore != 0);
                close(k.user);
                close(k.machine);
                r
            }
            Err(r) => q.otherwise(r, if size == 0 { 0 } else { ptr::read_u32(size) }),
        }
    }
    /// `BOOL SHRegGetBoolUSValue(PCTSTR pszSubKey, PCTSTR pszValue, BOOL
    /// fIgnoreHKCU, BOOL fDefault)`: a value that is no Boolean counts as none
    /// (inferred).
    fn SHRegGetBoolUSValueA/SHRegGetBoolUSValueW(path: Ptr, name: Ptr, ignore: u32, default: u32; wide) -> u32 {
        if path == 0 {
            return default;
        }
        let Some((path, _w)) = widened(path, wide) else { return default };
        let Ok((k, _path)) = open(path, KEY_QUERY_VALUE, 0, ignore != 0) else { return default };
        let found = truth_of(k.user, name, wide).or_else(|| truth_of(k.machine, name, wide));
        close(k.user);
        close(k.machine);
        found.map_or(default, u32::from)
    }
    /// `LONG SHRegSetUSValue(PCTSTR pszSubKey, PCTSTR pszValue, DWORD dwType,
    /// const void *pvData, DWORD cbData, DWORD dwFlags)`: Learn wants `REG_SZ`;
    /// any type is stored (inferred). No root is `ERROR_INVALID_PARAMETER`
    /// (inferred); the first error of two is returned.
    fn SHRegSetUSValueA/SHRegSetUSValueW(
        path: Ptr, name: Ptr, kind: u32, data: Ptr, size: u32, flags: u32; wide
    ) -> u32 {
        let Some(roots) = uskey::writes(flags).filter(|_| path != 0) else { return INVALID_PARAMETER };
        let Some((path, _w)) = widened(path, wide) else { return NOT_ENOUGH_MEMORY };
        let mut result = SUCCESS;
        for (root, force) in roots.into_iter().flatten() {
            let r = store(root, path, name, kind, data, size, force, wide);
            if result == SUCCESS {
                result = r;
            }
        }
        result
    }
}
