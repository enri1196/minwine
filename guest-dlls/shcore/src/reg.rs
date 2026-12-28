//! The shell's registry helpers, which shlwapi.dll forwards here
//! (`api-ms-win-downlevel-shlwapi-l2-1-0`, M11, D1324): each is one or two of
//! kernelbase's `Reg*` functions, in the width it was called in. What Learn leaves
//! open is answered as Windows did in runs C37 to C39 (D1466).

use nt_types::abi::FileTime;

use crate::handle::{HKey, RegKey, Win32};
use crate::imports as k;
use crate::ptr::{GuestPtr, start_of, start_of_mut};
use crate::text::{self, Text, Unit, optional};
use crate::widths;

const GEN_FAILURE: Win32 = Win32(31);
const DIR_NOT_EMPTY: Win32 = Win32(145);
const MAX_PATH: usize = 260;

const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
/// `RRF_RT_ANY`.
const ANY: u32 = 0xFFFF;

const KEY_READ: u32 = 0x2_0019;
const DELETE: u32 = 0x1_0000;
const MAXIMUM_ALLOWED: u32 = 0x200_0000;

type Count = GuestPtr<u32>;
type Str<T> = GuestPtr<T>;
type Data = GuestPtr<u8>;

macro_rules! registry {
    ($( $name:ident($($t:ty),*) = $a:ident/$w:ident; )*) => {
        /// kernelbase's functions in the width of a text.
        trait Registry: Unit {
            $( const $name: fn($($t),*) -> Win32; )*
        }
        impl Registry for u8 {
            $( const $name: fn($($t),*) -> Win32 = k::$a; )*
        }
        impl Registry for u16 {
            $( const $name: fn($($t),*) -> Win32 = k::$w; )*
        }
    };
}
registry! {
    OPEN(HKey, Str<Self>, u32, u32, GuestPtr<HKey>) = RegOpenKeyExA/RegOpenKeyExW;
    GET(HKey, Str<Self>, Str<Self>, u32, Count, Data, Count) = RegGetValueA/RegGetValueW;
    SET(HKey, Str<Self>, Str<Self>, u32, Data, u32) = RegSetKeyValueA/RegSetKeyValueW;
    DELETE_TREE(HKey, Str<Self>) = RegDeleteTreeA/RegDeleteTreeW;
    DELETE_VALUE(HKey, Str<Self>, Str<Self>) = RegDeleteKeyValueA/RegDeleteKeyValueW;
    ENUM_KEY(HKey, u32, Str<Self>, Count, Count, Str<Self>, Count, GuestPtr<FileTime>) = RegEnumKeyExA/RegEnumKeyExW;
    ENUM_VALUE(HKey, u32, Str<Self>, Count, Count, Count, Data, Count) = RegEnumValueA/RegEnumValueW;
    INFO(HKey, Str<Self>, Count, Count, Count, Count, Count, Count, Count, Count, Count, GuestPtr<FileTime>)
        = RegQueryInfoKeyA/RegQueryInfoKeyW;
}

/// `SRRF_*` flags as `RegGetValue`'s. The types and the flags from bit 28 on are
/// the same; `SRRF_RM_*` names the boot modes in which the value may be read, and
/// this is a normal boot always (run C37 for the error).
fn restricted(flags: u32) -> Result<u32, Win32> {
    const MODES: u32 = 0x7_0000;
    const NORMAL: u32 = 0x1_0000;
    if flags & MODES != 0 && flags & NORMAL == 0 { Err(GEN_FAILURE) } else { Ok(flags & !MODES) }
}

/// Delete the key when it has no subkeys. One with values alone counts as empty (run
/// 52106714478). It is opened once, so that the key which goes is the one that was
/// looked at.
fn delete_empty<T: Registry>(key: HKey, sub: Str<T>) -> Result<(), Win32> {
    let opened = RegKey::opened(|out| (T::OPEN)(key, sub, 0, KEY_READ | DELETE, out))?;
    let none = Count::null();
    let mut keys = 0u32;
    let count = GuestPtr::of(&mut keys);
    k::RegQueryInfoKeyW(opened.get(), none.cast(), none, none, count, none, none, none, none, none, none, none.cast())
        .ok()?;
    if keys != 0 {
        return Err(DIR_NOT_EMPTY);
    }
    if sub.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    k::RegDeleteKeyExW(opened.get(), start_of(&[0u16]), 0, 0).ok()
}

/// Delete the key and all below it, or what is below when there is no `sub`. An empty
/// name is the key itself (run C37).
fn delete_tree<T: Registry>(key: HKey, sub: Str<T>) -> Result<(), Win32> {
    if sub.is_null() || sub.read_once() != T::NUL {
        return (T::DELETE_TREE)(key, sub).ok();
    }
    // The program's name is not read again: it could be another one by now.
    k::RegDeleteTreeW(key, Str::null()).ok()?;
    k::RegDeleteKeyExW(key, start_of(&[0u16]), 0, 0).ok()
}

/// A path is stored with the variables that stand for its start, when there are some.
fn set_path<T: Unit>(key: HKey, sub: Str<T>, name: Str<T>, path: Str<T>) -> Result<(), Win32> {
    let (path, sub, name) = (T::measure(path), optional(sub), optional(name));
    let path: Text = T::copied(path).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    let sub = text::copied(sub).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    let name = text::copied(name).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    let mut short = [0u16; MAX_PATH];
    let shorter = k::PathUnExpandEnvStringsW(path.ptr(), start_of_mut(&mut short), MAX_PATH as u32) != 0;
    let (from, bytes, kind) = if shorter {
        let len = short.iter().position(|&c| c == 0).unwrap_or(MAX_PATH - 1);
        (start_of(&short), 2 * (len + 1), REG_EXPAND_SZ)
    } else {
        (path.ptr(), path.byte_len(), REG_SZ)
    };
    k::RegSetKeyValueW(key, text::at(&sub), text::at(&name), kind, from.cast(), bytes as u32).ok()
}

widths! {
    /// `LSTATUS SHCopyKey(HKEY hkeySrc, PCTSTR pszSrcSubKey, HKEY hkeyDest, DWORD
    /// fReserved)`
    fn SHCopyKeyA/SHCopyKeyW(from: HKey, sub: Str<T>, to: HKey, _reserved: u32) -> Win32 {
        match text::copied(optional(sub)) {
            Ok(sub) => k::RegCopyTreeW(from, text::at(&sub), to),
            Err(_) => Win32::NOT_ENOUGH_MEMORY,
        }
    }
    /// `LSTATUS SHDeleteEmptyKey(HKEY hkey, PCTSTR pszSubKey)`
    fn SHDeleteEmptyKeyA/SHDeleteEmptyKeyW(key: HKey, sub: Str<T>) -> Win32 {
        delete_empty(key, sub).into()
    }
    /// `LSTATUS SHDeleteKey(HKEY hkey, PCTSTR pszSubKey)`
    fn SHDeleteKeyA/SHDeleteKeyW(key: HKey, sub: Str<T>) -> Win32 {
        delete_tree(key, sub).into()
    }
    /// `LSTATUS SHDeleteValue(HKEY hkey, PCTSTR pszSubKey, PCTSTR pszValue)`
    fn SHDeleteValueA/SHDeleteValueW(key: HKey, sub: Str<T>, name: Str<T>) -> Win32 {
        (T::DELETE_VALUE)(key, sub, name)
    }
    /// `LSTATUS SHEnumKeyEx(HKEY hkey, DWORD dwIndex, PTSTR pszName, DWORD *pcchName)`
    fn SHEnumKeyExA/SHEnumKeyExW(key: HKey, index: u32, name: Str<T>, cch: Count) -> Win32 {
        let none = Count::null();
        (T::ENUM_KEY)(key, index, name, cch, none, none.cast(), none, none.cast())
    }
    /// `LSTATUS SHEnumValue(HKEY hkey, DWORD dwIndex, PTSTR pszValueName, DWORD
    /// *pcchValueName, DWORD *pdwType, void *pvData, DWORD *pcbData)`
    fn SHEnumValueA/SHEnumValueW(
        key: HKey, index: u32, name: Str<T>, cch: Count, kind: Count, data: Data, size: Count,
    ) -> Win32 {
        (T::ENUM_VALUE)(key, index, name, cch, Count::null(), kind, data, size)
    }
    /// `LSTATUS SHGetValue(HKEY hkey, PCTSTR pszSubKey, PCTSTR pszValue, DWORD
    /// *pdwType, void *pvData, DWORD *pcbData)`: strings end with a terminator, and a
    /// `REG_EXPAND_SZ` is expanded and named `REG_SZ`, as `SHRegGetValue` does it.
    fn SHGetValueA/SHGetValueW(
        key: HKey, sub: Str<T>, name: Str<T>, kind: Count, data: Data, size: Count,
    ) -> Win32 {
        (T::GET)(key, sub, name, ANY, kind, data, size)
    }
    /// `LSTATUS SHSetValue(HKEY hkey, PCTSTR pszSubKey, PCTSTR pszValue, DWORD dwType,
    /// const void *pvData, DWORD cbData)`: a subkey that is not there is made, and any
    /// type is stored (run C37).
    fn SHSetValueA/SHSetValueW(
        key: HKey, sub: Str<T>, name: Str<T>, kind: u32, data: Data, size: u32,
    ) -> Win32 {
        (T::SET)(key, sub, name, kind, data, size)
    }
    /// `LSTATUS SHQueryInfoKey(HKEY hkey, DWORD *pcSubKeys, DWORD *pcchMaxSubKeyLen,
    /// DWORD *pcValues, DWORD *pcchMaxValueNameLen)`
    fn SHQueryInfoKeyA/SHQueryInfoKeyW(
        key: HKey, keys: Count, key_len: Count, values: Count, value_len: Count,
    ) -> Win32 {
        let none = Count::null();
        (T::INFO)(key, none.cast(), none, none, keys, key_len, none, values, value_len, none, none, none.cast())
    }
    /// `LSTATUS SHQueryValueEx(HKEY hkey, PCTSTR pszValue, DWORD *pdwReserved, DWORD
    /// *pdwType, void *pvData, DWORD *pcbData)`: as `SHGetValue`; `pdwReserved` is not
    /// looked at (run C38).
    fn SHQueryValueExA/SHQueryValueExW(
        key: HKey, name: Str<T>, _reserved: Count, kind: Count, data: Data, size: Count,
    ) -> Win32 {
        (T::GET)(key, Str::null(), name, ANY, kind, data, size)
    }
    /// `LSTATUS SHRegGetValue(HKEY hkey, PCTSTR pszSubKey, PCTSTR pszValue, SRRF
    /// srrfFlags, DWORD *pdwType, void *pvData, DWORD *pcbData)`
    fn SHRegGetValueA/SHRegGetValueW(
        key: HKey, sub: Str<T>, name: Str<T>, flags: u32, kind: Count, data: Data, size: Count,
    ) -> Win32 {
        restricted(flags).map_or_else(|e| e, |flags| (T::GET)(key, sub, name, flags, kind, data, size))
    }
    /// `LSTATUS SHRegGetPath(HKEY hKey, PCTSTR pcszSubKey, PCTSTR pcszValue, PTSTR
    /// pszPath, DWORD dwFlags)`: `MAX_PATH` characters, of any type (run C38).
    fn SHRegGetPathA/SHRegGetPathW(
        key: HKey, sub: Str<T>, name: Str<T>, path: Str<T>, _reserved: u32,
    ) -> Win32 {
        let mut size = (MAX_PATH * size_of::<T>()) as u32;
        (T::GET)(key, sub, name, ANY, Count::null(), path.cast(), GuestPtr::of(&mut size))
    }
    /// `LSTATUS SHRegSetPath(HKEY hKey, PCTSTR pcszSubKey, PCTSTR pcszValue, PCTSTR
    /// pcszPath, DWORD dwFlags)`: a subkey that does not exist is made (run
    /// 52106714478, against Learn), and no path faults (run C37).
    fn SHRegSetPathA/SHRegSetPathW(
        key: HKey, sub: Str<T>, name: Str<T>, path: Str<T>, _reserved: u32,
    ) -> Win32 {
        set_path(key, sub, name, path).into()
    }
}

/// `HKEY SHRegDuplicateHKey(HKEY hkey)`: NULL when it cannot be (run C37).
#[unsafe(no_mangle)]
pub extern "system" fn SHRegDuplicateHKey(key: HKey) -> HKey {
    RegKey::opened(|out| k::RegOpenKeyExW(key, Str::null(), 0, MAXIMUM_ALLOWED, out))
        .map_or(HKey::NULL, RegKey::into_handle)
}

/// `int SHRegGetIntW(HKEY hk, PCWSTR pwzKey, int iDefault)`: the number that the
/// value starts with, of whatever type it is, when it starts with a digit and is no
/// longer than 19 characters (runs C38 and C39).
#[unsafe(no_mangle)]
pub extern "system" fn SHRegGetIntW(key: HKey, name: GuestPtr<u16>, default: i32) -> i32 {
    const MOST: usize = 20;
    let mut text = [0u16; MOST + 1];
    let mut size = (2 * MOST) as u32;
    let data = start_of_mut(&mut text);
    let got = k::RegGetValueW(key, Str::null(), name, ANY, Count::null(), data.cast(), GuestPtr::of(&mut size));
    let number = got.is_success() && (b'0'.into()..=b'9'.into()).contains(&text[0]);
    if number { k::StrToIntW(start_of(&text)) } else { default }
}

/// `LSTATUS SHRegGetValueFromHKCUHKLM(PCWSTR pwszKey, PCWSTR pwszValue, SRRF
/// srrfFlags, DWORD *pdwType, void *pvData, DWORD *pcbData)`
///
/// The size is read once: both roots have the room that the program said, whatever
/// the first one wrote there.
#[unsafe(no_mangle)]
pub extern "system" fn SHRegGetValueFromHKCUHKLM(
    path: Str<u16>,
    name: Str<u16>,
    flags: u32,
    kind: Count,
    data: Data,
    size: Count,
) -> Win32 {
    let flags = match restricted(flags) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let had = (!size.is_null()).then(|| size.read_once());
    let get = |root: HKey| {
        let mut room = had.unwrap_or(0);
        let at = if had.is_some() { GuestPtr::of(&mut room) } else { Count::null() };
        (k::RegGetValueW(root, path, name, flags, kind, data, at), room)
    };
    let (answer, had) = match get(HKey::CURRENT_USER) {
        (Win32::FILE_NOT_FOUND, _) => get(HKey::LOCAL_MACHINE),
        found => found,
    };
    if !size.is_null() {
        size.write(had);
    }
    answer
}
