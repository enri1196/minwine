//! Our shlwapi.dll (M9 Task 22, D325): the `Path*` helpers forward to
//! kernelbase's (`exports.def`), and `PathIsDirectoryA/W`, shlwapi's alone
//! on Windows, is here, as are `GetAcceptLanguagesA/W` at Windows' ordinals
//! 14 and 15 (M9 Task 41, D667 item 1) and `SHLoadIndirectString` at
//! 487 (slice 3), shlwapi's own entries over kernelbase's. The other shlwapi functions the approved programs import
//! are missing exports (a logging thunk for a static import).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use imports as k;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

/// `FILE_ATTRIBUTE_DIRECTORY` for a directory, else FALSE; the last error
/// is the attribute query's on failure and untouched otherwise (run r2).
fn is_directory(attrs: impl FnOnce() -> u32) -> u32 {
    let saved = k::GetLastError();
    let a = attrs();
    if a == INVALID_FILE_ATTRIBUTES {
        return 0;
    }
    k::SetLastError(saved);
    a & FILE_ATTRIBUTE_DIRECTORY
}

/// `BOOL PathIsDirectoryW(LPCWSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathIsDirectoryW(path: u64) -> u32 {
    if path == 0 {
        return 0;
    }
    is_directory(|| k::GetFileAttributesW(path))
}

/// `BOOL PathIsDirectoryA(LPCSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathIsDirectoryA(path: u64) -> u32 {
    if path == 0 {
        return 0;
    }
    is_directory(|| k::GetFileAttributesA(path))
}

/// `BOOL PathIsNetworkPathW(LPCWSTR pszPath)` (D738): shlwapi's alone, as
/// on Windows. Learn counts two kinds of network path: a UNC path (`\\`
/// first), and a drive letter that is a mounted network drive. minwine
/// mounts no network drive (`GetDriveType` is never `DRIVE_REMOTE`), so the
/// answer is `PathIsUNCW`'s. NULL is FALSE (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn PathIsNetworkPathW(path: u64) -> u32 {
    if path == 0 {
        return 0;
    }
    k::PathIsUNCW(path)
}

/// `BOOL PathIsNetworkPathA(LPCSTR pszPath)`: `PathIsUNCA`'s answer.
#[unsafe(no_mangle)]
pub extern "system" fn PathIsNetworkPathA(path: u64) -> u32 {
    if path == 0 {
        return 0;
    }
    k::PathIsUNCA(path)
}

/// `void ColorRGBToHLS(COLORREF clrRGB, WORD *pwHue, WORD *pwLuminance,
/// WORD *pwSaturation)` (D738): `shell::color`'s values; a NULL pointer
/// is not written (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ColorRGBToHLS(rgb: u32, hue: u64, lum: u64, sat: u64) {
    let (h, l, s) = shell::color::rgb_to_hls(rgb);
    for (p, v) in [(hue, h), (lum, l), (sat, s)] {
        if p != 0 {
            guest_common::ptr::write_u16(p, v);
        }
    }
}

/// `COLORREF ColorHLSToRGB(WORD wHue, WORD wLuminance, WORD wSaturation)`
#[unsafe(no_mangle)]
pub extern "system" fn ColorHLSToRGB(hue: u16, lum: u16, sat: u16) -> u32 {
    shell::color::hls_to_rgb(hue, lum, sat)
}

/// `COLORREF ColorAdjustLuma(COLORREF clrRGB, int n, BOOL fScale)`
#[unsafe(no_mangle)]
pub extern "system" fn ColorAdjustLuma(rgb: u32, n: i32, scale: u32) -> u32 {
    shell::color::adjust_luma(rgb, n, scale != 0)
}

// `GetAcceptLanguagesA` (ordinal 14) and `GetAcceptLanguagesW` (ordinal
// 15), `HRESULT (LPSTR|LPWSTR pszLanguages, DWORD *pcchLanguages)`:
// shlwapi's own entries (D667 item 1), each an assembly label
// `shlwapi_<name>` that jumps through shlwapi's import of kernelbase's
// function of the same name (r1 found their answers identical), exported
// as `<name> = shlwapi_<name> @N`. A Rust function of that name would be
// the import's own symbol.
guest_common::own_entry! {
    import "shlwapi_":
    GetAcceptLanguagesA,
    GetAcceptLanguagesW,
    // `SHLoadIndirectString` (ordinal 487, M9 Task 41 slice 3): shlwapi's
    // own entry over kernelbase's, whose answers r2 found identical.
    SHLoadIndirectString,
}
