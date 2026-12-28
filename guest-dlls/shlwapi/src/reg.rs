//! The functions of user-specific registry keys (`SHReg*US*`) that no API set
//! names, so that shlwapi has them itself (M11, D1324, D1467). kernelbase's
//! `shl_reg.rs` keeps the handles; what each function does at its limits is what runs
//! C43 and C45 of the typing work show.

use shell::uskey;

use crate::handle::{HKey, HUsKey, RegKey, Win32};
use crate::ptr::{GuestPtr, GuestSlice, keeping};
use crate::text::{Unit, at, copied, optional};
use crate::uskey::{Keys, adopt, keys, path};
use crate::{imports as k, late, widths};

/// An `LSTATUS` of a function's own body.
fn status(body: impl FnOnce() -> Result<(), Win32>) -> Win32 {
    body().into()
}

/// The registry's functions of one width.
trait Registry: Unit {
    #[allow(clippy::type_complexity)]
    const ENUM_VALUE: fn(
        HKey,
        u32,
        GuestPtr<Self>,
        GuestPtr<u32>,
        GuestPtr<u32>,
        GuestPtr<u32>,
        GuestPtr<u8>,
        GuestPtr<u32>,
    ) -> Win32;
    const DELETE_EMPTY_KEY: fn(HKey, GuestPtr<Self>) -> Win32;
    /// The counts and the longest names of a key's subkeys and values.
    fn info(
        key: HKey,
        keys: GuestPtr<u32>,
        key_len: GuestPtr<u32>,
        values: GuestPtr<u32>,
        value_len: GuestPtr<u32>,
    ) -> Win32;
}

macro_rules! registry {
    ($($unit:ty: $enum_value:path, $delete_empty_key:path, $query_info:path;)*) => { $(
        impl Registry for $unit {
            #[allow(clippy::type_complexity)]
            const ENUM_VALUE: fn(
                HKey, u32, GuestPtr<$unit>, GuestPtr<u32>, GuestPtr<u32>, GuestPtr<u32>, GuestPtr<u8>, GuestPtr<u32>,
            ) -> Win32 = $enum_value;
            const DELETE_EMPTY_KEY: fn(HKey, GuestPtr<$unit>) -> Win32 = $delete_empty_key;
            fn info(
                key: HKey, keys: GuestPtr<u32>, key_len: GuestPtr<u32>, values: GuestPtr<u32>, value_len: GuestPtr<u32>,
            ) -> Win32 {
                let no = GuestPtr::null();
                $query_info(
                    key, GuestPtr::null(), no, no, keys, key_len, no, values, value_len, no, no, GuestPtr::null(),
                )
            }
        }
    )* };
}

registry! {
    u8: k::RegEnumValueA, late::SHDeleteEmptyKeyA, k::RegQueryInfoKeyA;
    u16: k::RegEnumValueW, late::SHDeleteEmptyKeyW, k::RegQueryInfoKeyW;
}

/// What `read` answers of the key that `SHREGENUM_*` names. `SHREGENUM_BOTH` is "not
/// used" (Learn).
fn read(key: HUsKey, flags: u32, read: impl FnOnce(HKey) -> Win32) -> Win32 {
    const SHREGENUM_BOTH: u32 = 0x11;
    if key.is_null() {
        return Win32::INVALID_PARAMETER;
    }
    let keys = match keys(key) {
        Ok(keys) => keys,
        Err(e) => return e,
    };
    let of = |key: &Option<RegKey>| key.as_ref().map_or(HKey::NULL, RegKey::get);
    // Another thread may close the handle now: these keys stay until the answer is there. What
    // the program gave may be bad.
    keeping(keys, |keys| {
        match uskey::reads(flags, of(&keys.user).wide(), of(&keys.machine).wide()).map(HKey::from_wide) {
            None if flags == SHREGENUM_BOTH => Win32::CALL_NOT_IMPLEMENTED,
            None => Win32::INVALID_PARAMETER,
            Some(HKey::NULL) => Win32::FILE_NOT_FOUND,
            Some(key) => read(key),
        }
    })
    .1
}

widths! {
    /// `LONG SHRegCreateUSKey(PCTSTR pszPath, REGSAM samDesired, HUSKEY
    /// hRelativeUSKey, HUSKEY *phNewUSKey, DWORD dwFlags)`: a key that is there
    /// is opened, whether the flag forces it or not.
    fn SHRegCreateUSKeyA/SHRegCreateUSKeyW(
        name: GuestPtr<T>, sam: u32, relative: HUsKey, out: GuestPtr<HUsKey>, flags: u32,
    ) -> Win32 {
        const BAD_KEY: Win32 = Win32(1010);
        if out.is_null() || (name.is_null() && !T::WIDE) {
            return Win32::INVALID_PARAMETER;
        }
        // Without a name the W form faults where there is a key that it is below.
        let name = if relative.is_null() { optional(name) } else { Some(T::measure(name)) };
        out.write(HUsKey::NULL);
        status(|| {
            let roots = uskey::writes(flags).ok_or(Win32::INVALID_PARAMETER)?;
            let name = T::copied(name.ok_or(BAD_KEY)?)?;
            let full = if relative.is_null() {
                name
            } else {
                let mut full = path(relative)?;
                full.push([u16::from(b'\\')])?;
                full.push(name.units().iter().copied())?;
                full
            };
            let none = GuestPtr::null();
            for (root, _) in roots.into_iter().flatten() {
                let root = HKey::from_wide(root);
                RegKey::opened(|out| {
                    k::RegCreateKeyExW(root, full.ptr(), 0, none, 0, sam, GuestPtr::null(), out, GuestPtr::null())
                })?;
            }
            let machine_alone = roots[0].is_none().into();
            k::SHRegOpenUSKeyW(full.ptr(), sam, HUsKey::NULL, out, machine_alone).ok()
        })
    }
    /// `LONG SHRegDeleteEmptyUSKey(HUSKEY hUSKey, PCTSTR pszSubKey, SHREGDEL_FLAGS
    /// delRegFlags)`
    fn SHRegDeleteEmptyUSKeyA/SHRegDeleteEmptyUSKeyW(key: HUsKey, name: GuestPtr<T>, flags: u32) -> Win32 {
        if key.is_null() || name.is_null() {
            return Win32::INVALID_PARAMETER;
        }
        status(|| {
            let keys = keys(key)?;
            let delete = |key: &Option<RegKey>| {
                key.as_ref().map_or(Win32::FILE_NOT_FOUND, |key| T::DELETE_EMPTY_KEY(key.get(), name)).0
            };
            // The name may be bad.
            let delete = |keys: &mut Keys| uskey::delete(flags, || delete(&keys.user), || delete(&keys.machine));
            keeping(keys, delete).1.map_or(Win32::INVALID_PARAMETER, Win32).ok()
        })
    }
    /// `LONG SHRegEnumUSValue(HUSKEY hUSkey, DWORD dwIndex, PTSTR
    /// pszValueName, DWORD *pcchValueName, DWORD *pdwType, void *pvData, DWORD
    /// *pcbData, SHREGENUM_FLAGS enumRegFlags)`
    fn SHRegEnumUSValueA/SHRegEnumUSValueW(
        key: HUsKey, index: u32, name: GuestPtr<T>, cch: GuestPtr<u32>, kind: GuestPtr<u32>, data: GuestPtr<u8>,
        size: GuestPtr<u32>, flags: u32,
    ) -> Win32 {
        read(key, flags, |key| T::ENUM_VALUE(key, index, name, cch, GuestPtr::null(), kind, data, size))
    }
    /// `LONG SHRegQueryInfoUSKey(HUSKEY hUSKey, DWORD *pcSubKeys, DWORD
    /// *pcchMaxSubKeyLen, DWORD *pcValues, DWORD *pcchMaxValueNameLen,
    /// SHREGENUM_FLAGS enumRegFlags)`
    fn SHRegQueryInfoUSKeyA/SHRegQueryInfoUSKeyW(
        key: HUsKey, keys: GuestPtr<u32>, key_len: GuestPtr<u32>, values: GuestPtr<u32>, value_len: GuestPtr<u32>,
        flags: u32,
    ) -> Win32 {
        read(key, flags, |key| T::info(key, keys, key_len, values, value_len))
    }
    /// `LONG SHRegWriteUSValue(HUSKEY hUSKey, PCTSTR pszValue, DWORD dwType,
    /// const void *pvData, DWORD cbData, DWORD dwFlags)`: under each root by the
    /// handle's path, as `SHRegSetUSValue` writes it; nothing for flags without a root.
    fn SHRegWriteUSValueA/SHRegWriteUSValueW(
        key: HUsKey, name: GuestPtr<T>, kind: u32, data: GuestPtr<u8>, size: u32, flags: u32,
    ) -> Win32 {
        // REG_SZ, REG_EXPAND_SZ and REG_MULTI_SZ.
        let is_text = !T::WIDE && matches!(kind, 1 | 2 | 7) && !data.is_null() && size != 0;
        status(|| {
            let path = path(key)?;
            let name = copied(optional(name))?;
            let mut text = is_text.then(|| u8::copied(GuestSlice::new(data, size as usize))).transpose()?;
            let (data, size) = match &mut text {
                Some(text) => {
                    let size = 2 * text.units().len() as u32;
                    // A NUL right behind the text would be written with it, which Windows does
                    // not do here (run C43).
                    text.push([1])?;
                    (text.ptr().cast(), size)
                }
                None => (data, size),
            };
            if uskey::writes(flags).is_none() {
                return Ok(());
            }
            k::SHRegSetUSValueW(path.ptr(), at(&name), kind, data, size, flags).ok()?;
            adopt(key, &path, flags);
            Ok(())
        })
    }
}

/// `BOOL SHRegGetBoolValueFromHKCUHKLM(PCWSTR pszKey, PCWSTR pszValue, BOOL
/// fDefault)`: the value's truth, or `fDefault` without one. Learn also
/// calls `fDefault` "the expected state" and the result a match with it;
/// that this is the plain value is what run C43 shows.
#[unsafe(no_mangle)]
pub extern "system" fn SHRegGetBoolValueFromHKCUHKLM(path: GuestPtr<u16>, name: GuestPtr<u16>, default: u32) -> u32 {
    k::SHRegGetBoolUSValueW(path, name, 0, default)
}
