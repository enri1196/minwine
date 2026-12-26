//! Our shlwapi.dll (M9 Task 22, D325): the `Path*` helpers forward to
//! kernelbase's (`exports.def`), and `PathIsDirectoryA/W`, shlwapi's alone
//! on Windows, is here, as are `GetAcceptLanguagesA/W` at Windows' ordinals
//! 14 and 15 (M9 Task 41, D667 item 1) and `SHLoadIndirectString` at
//! 487 (slice 3), shlwapi's own entries over kernelbase's. The other shlwapi functions the approved programs import
//! are missing exports (a logging thunk for a static import).
//!
//! M11 (D1324): what Windows' API sets put in kernelbase and shcore is there
//! and forwarded to; [`strings`] and the modules after it are shlwapi's own.
//! combase loads at the first call that needs it
//! ([`late`]), as Windows' delay-loaded imports do.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

use guest_common::ptr::GuestPtr;
use nt_types::abi::OsVersionInfoExW;
use nt_types::{Ptr, SPtr};
mod assoc;
mod base;
mod imports;
mod late;
mod paths;
mod ptr;
mod reg;
mod shared;
mod strings;
mod ui;

use imports as k;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();
// Every allocation names its allocator (D682 item 3).
guest_common::explicit_allocators_only!();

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
pub extern "system" fn PathIsDirectoryW(path: Ptr) -> u32 {
    let path = nt_types::wide(path);
    if path == 0 {
        return 0;
    }
    is_directory(|| k::GetFileAttributesW(path))
}

/// `BOOL PathIsDirectoryA(LPCSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathIsDirectoryA(path: Ptr) -> u32 {
    let path = nt_types::wide(path);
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
pub extern "system" fn PathIsNetworkPathW(path: Ptr) -> u32 {
    let path = nt_types::wide(path);
    if path == 0 {
        return 0;
    }
    k::PathIsUNCW(path)
}

/// `BOOL PathIsNetworkPathA(LPCSTR pszPath)`: `PathIsUNCA`'s answer.
#[unsafe(no_mangle)]
pub extern "system" fn PathIsNetworkPathA(path: Ptr) -> u32 {
    let path = nt_types::wide(path);
    if path == 0 {
        return 0;
    }
    k::PathIsUNCA(path)
}

/// `void ColorRGBToHLS(COLORREF clrRGB, WORD *pwHue, WORD *pwLuminance,
/// WORD *pwSaturation)` (D738): `shell::color`'s values; a NULL pointer
/// is not written (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ColorRGBToHLS(rgb: u32, hue: Ptr, lum: Ptr, sat: Ptr) {
    let hue = nt_types::wide(hue);
    let lum = nt_types::wide(lum);
    let sat = nt_types::wide(sat);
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

/// A NUL-terminated UTF-16 string in guest memory, read by unit.
struct Wide(u64);

impl shell::text::Text for Wide {
    fn at(&self, i: usize) -> u16 {
        guest_common::ptr::GuestPtr::<u16>::new(self.0).add(i).read()
    }
}

/// `BOOL PathMatchSpecW(LPCWSTR pszFile, LPCWSTR pszSpec)` (D740 item 4):
/// shlwapi's alone, as on Windows. `shell::matchspec` decides; NULL is
/// FALSE (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn PathMatchSpecW(file: SPtr, spec: Ptr) -> u32 {
    let file = nt_types::wide_s(file);
    let spec = nt_types::wide(spec);
    if file == 0 || spec == 0 {
        return 0;
    }
    u32::from(shell::matchspec::path_match_spec(&Wide(file), &Wide(spec)))
}

/// The most UTF-16 units `PathMatchSpecA` converts a string to (D909).
const MATCH_UNITS: usize = 4096;

/// A converted ANSI string, read by unit up to its NUL.
struct Units([u16; MATCH_UNITS]);

impl shell::text::Text for Units {
    fn at(&self, i: usize) -> u16 {
        self.0.get(i).copied().unwrap_or(0)
    }
}

/// The NUL-terminated ANSI string at `s` in UTF-16 (`CP_ACP`), with its
/// NUL; `None` if it does not fit.
fn ansi_units(s: u64) -> Option<Units> {
    let mut u = Units([0; MATCH_UNITS]);
    let n = k::MultiByteToWideChar(0, 0, s, -1, u.0.as_mut_ptr() as u64, MATCH_UNITS as i32);
    (n > 0).then_some(u)
}

/// `BOOL PathMatchSpecA(LPCSTR pszFile, LPCSTR pszSpec)` (D909):
/// `PathMatchSpecW`'s match on both strings in the ANSI code page. NULL is
/// FALSE (inferred, as the W form); a string longer than 4095 units is
/// FALSE (`limit path-match-spec-a-length`).
#[unsafe(no_mangle)]
pub extern "system" fn PathMatchSpecA(file: SPtr, spec: Ptr) -> u32 {
    let file = nt_types::wide_s(file);
    let spec = nt_types::wide(spec);
    if file == 0 || spec == 0 {
        return 0;
    }
    let (Some(f), Some(s)) = (ansi_units(file), ansi_units(spec)) else { return 0 };
    u32::from(shell::matchspec::path_match_spec(&f, &s))
}

/// A NUL-terminated string in the caller's buffer, of `T` units.
struct InPlace<T>(guest_common::ptr::GuestPtr<T>);

impl shell::text::Text for InPlace<u16> {
    fn at(&self, i: usize) -> u16 {
        self.0.add(i).read()
    }
}

impl shell::text::TextMut for InPlace<u16> {
    fn put(&mut self, i: usize, c: u16) {
        self.0.add(i).write(c);
    }
}

impl shell::text::Text for InPlace<u8> {
    fn at(&self, i: usize) -> u16 {
        self.0.add(i).read().into()
    }
}

impl shell::text::TextMut for InPlace<u8> {
    fn put(&mut self, i: usize, c: u16) {
        self.0.add(i).write(c as u8);
    }
}

/// `void PathRemoveBlanksW(LPWSTR pszPath)` (D1230): the spaces at both ends
/// removed, in place (Learn); NULL does nothing (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn PathRemoveBlanksW(path: Ptr) {
    if path != 0 {
        shell::legacy::remove_blanks(&mut InPlace::<u16>(guest_common::ptr::GuestPtr::new(nt_types::wide(path))));
    }
}

/// `void PathRemoveBlanksA(LPSTR pszPath)`.
#[unsafe(no_mangle)]
pub extern "system" fn PathRemoveBlanksA(path: Ptr) {
    if path != 0 {
        shell::legacy::remove_blanks(&mut InPlace::<u8>(guest_common::ptr::GuestPtr::new(nt_types::wide(path))));
    }
}

/// `BOOL IsOS(DWORD dwOS)`, also ordinal 437 (D1142): installers ask it
/// with `OS_WOW6432`. The questions about Windows 9x, Windows 2000's
/// editions, embedded Windows, and logon and server features minwine does
/// not have are FALSE.
pub extern "system" fn IsOS(os: u32) -> u32 {
    /// `VER_NT_WORKSTATION`.
    const WORKSTATION: u8 = 1;
    let mut info = OsVersionInfoExW {
        os_version_info_size: size_of::<OsVersionInfoExW>() as u32,
        major_version: 0,
        minor_version: 0,
        build_number: 0,
        platform_id: 0,
        csd_version: [0; 128],
        service_pack_major: 0,
        service_pack_minor: 0,
        suite_mask: 0,
        product_type: WORKSTATION,
        reserved: 0,
    };
    k::GetVersionExW(GuestPtr::of(&mut info).addr());
    let is = match os {
        // OS_NT, OS_NT4ORGREATER, OS_WIN2000ORGREATER and OS_XPORGREATER.
        1 | 3 | 7 | 18 => true,
        // OS_PROFESSIONAL: a workstation, not the home edition
        // (VER_SUITE_PERSONAL, OS_HOME).
        19 => info.product_type == WORKSTATION && info.suite_mask & 0x200 != 0,
        20 => info.product_type == WORKSTATION && info.suite_mask & 0x200 == 0,
        // OS_ANYSERVER.
        29 => info.product_type != WORKSTATION,
        // OS_WOW6432: is this 32-bit code under WOW64?
        30 => cfg!(target_pointer_width = "32"),
        _ => false,
    };
    u32::from(is)
}

// At Windows' ordinal, 437 (D1142).
guest_common::own_entry! { IsOS }
