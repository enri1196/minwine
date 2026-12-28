//! Our shlwapi.dll (M9 Task 22, D325): the `Path*` helpers forward to
//! kernelbase's (`exports.def`), and `PathIsDirectoryA/W`, shlwapi's alone
//! on Windows, is here, as are `GetAcceptLanguagesA/W` at Windows' ordinals
//! 14 and 15 (M9 Task 41, D667 item 1) and `SHLoadIndirectString` at
//! 487 (slice 3), shlwapi's own entries over kernelbase's. The other shlwapi functions the approved programs import
//! are missing exports (a logging thunk for a static import).
//!
//! M11 (D1324): what Windows' API sets put in kernelbase and shcore is there
//! and forwarded to; [`strings`] and the other modules are shlwapi's own. All of it is
//! typed (D1467).
//! combase loads at the first call that needs it
//! ([`late`]), as Windows' delay-loaded imports do.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod assoc;
mod dates;
mod handle;
mod imports;
mod late;
mod paths;
mod ptr;
mod reg;
mod shared;
mod strings;
mod text;
mod ui;
mod uskey;

use nt_types::abi::OsVersionInfoExW;

use imports as k;
use ptr::GuestPtr;
use text::{Case, InPlace, Unit, letter};

/// `widths! { /// doc  fn NameA/NameW(text: GuestPtr<T>, …) -> … { … } … }`: the two
/// exports of a function that takes texts, with `T` as the unit of each.
macro_rules! widths {
    ($(
        $(#[$doc:meta])*
        fn $a:ident/$w:ident($($arg:ident: $ty:ty),* $(,)?) $(-> $ret:ty)? $body:block
    )*) => { $(
        const _: () = {
            type T = u8;
            $(#[$doc])*
            #[unsafe(no_mangle)]
            #[allow(clippy::too_many_arguments)]
            pub extern "system" fn $a($($arg: $ty),*) $(-> $ret)? $body
        };
        const _: () = {
            type T = u16;
            $(#[$doc])*
            #[unsafe(no_mangle)]
            #[allow(clippy::too_many_arguments)]
            pub extern "system" fn $w($($arg: $ty),*) $(-> $ret)? $body
        };
    )* };
}
use widths;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();
// Every allocation names its allocator (D682 item 3).
guest_common::explicit_allocators_only!();

/// `FILE_ATTRIBUTE_DIRECTORY` for a directory, else FALSE; the last error is the
/// attribute query's on failure and untouched otherwise (run r2). NULL is FALSE.
fn is_directory<T>(path: GuestPtr<T>, attributes: fn(GuestPtr<T>) -> u32) -> u32 {
    if path.is_null() {
        return 0;
    }
    let saved = k::GetLastError();
    match attributes(path) {
        paths::INVALID_FILE_ATTRIBUTES => 0,
        a => {
            k::SetLastError(saved);
            a & paths::DIRECTORY
        }
    }
}

/// `BOOL PathIsDirectoryW(LPCWSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathIsDirectoryW(path: GuestPtr<u16>) -> u32 {
    is_directory(path, k::GetFileAttributesW)
}

/// `BOOL PathIsDirectoryA(LPCSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathIsDirectoryA(path: GuestPtr<u8>) -> u32 {
    is_directory(path, k::GetFileAttributesA)
}

/// `BOOL PathIsNetworkPathW(LPCWSTR pszPath)` (D738): shlwapi's alone, as
/// on Windows. Learn counts two kinds of network path: a UNC path (`\\`
/// first), and a drive letter that is a mounted network drive. minwine
/// mounts no network drive (`GetDriveType` is never `DRIVE_REMOTE`), so the
/// answer is `PathIsUNCW`'s. NULL is FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn PathIsNetworkPathW(path: GuestPtr<u16>) -> u32 {
    if path.is_null() { 0 } else { k::PathIsUNCW(path) }
}

/// `BOOL PathIsNetworkPathA(LPCSTR pszPath)`: the W form's answer, `\\?\UNC\`
/// included, which `PathIsUNCA` does not know (run C41).
#[unsafe(no_mangle)]
pub extern "system" fn PathIsNetworkPathA(path: GuestPtr<u8>) -> u32 {
    let path = text::copied(text::optional(path));
    path.ok().flatten().map_or(0, |path| k::PathIsUNCW(path.ptr()))
}

/// `void ColorRGBToHLS(COLORREF clrRGB, WORD *pwHue, WORD *pwLuminance,
/// WORD *pwSaturation)` (D738): `shell::color`'s values. A NULL pointer faults
/// (run C41).
#[unsafe(no_mangle)]
pub extern "system" fn ColorRGBToHLS(rgb: u32, hue: GuestPtr<u16>, lum: GuestPtr<u16>, sat: GuestPtr<u16>) {
    let (h, l, s) = shell::color::rgb_to_hls(rgb);
    hue.write(h);
    lum.write(l);
    sat.write(s);
}

/// `COLORREF ColorHLSToRGB(WORD wHue, WORD wLuminance, WORD wSaturation)`
#[unsafe(no_mangle)]
pub extern "system" fn ColorHLSToRGB(hue: u16, lum: u16, sat: u16) -> u32 {
    shell::color::hls_to_colorref(hue, lum, sat)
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

/// `shell::matchspec` decides, with letters of one case for the other's.
fn matches(file: &impl shell::text::Text, spec: &impl shell::text::Text) -> u32 {
    use shell::matchspec::PMSF_MULTIPLE;
    shell::matchspec::path_match_by(file, spec, PMSF_MULTIPLE, |c| letter(c, Case::Upper)).into()
}

/// `BOOL PathMatchSpecW(LPCWSTR pszFile, LPCWSTR pszSpec)` (D740 item 4):
/// shlwapi's alone, as on Windows. NULL is FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn PathMatchSpecW(file: GuestPtr<u16>, spec: GuestPtr<u16>) -> u32 {
    if file.is_null() || spec.is_null() { 0 } else { matches(&InPlace(file), &InPlace(spec)) }
}

/// `BOOL PathMatchSpecA(LPCSTR pszFile, LPCSTR pszSpec)` (D909): `PathMatchSpecW`'s
/// match on both strings in the ANSI code page, of any length (run C44).
#[unsafe(no_mangle)]
pub extern "system" fn PathMatchSpecA(file: GuestPtr<u8>, spec: GuestPtr<u8>) -> u32 {
    if file.is_null() || spec.is_null() {
        return 0;
    }
    let (file, spec) = (u8::measure(file), u8::measure(spec));
    match (u8::copied(file), u8::copied(spec)) {
        (Ok(file), Ok(spec)) => matches(&file, &spec),
        _ => 0,
    }
}

widths! {
    /// `void PathRemoveBlanks(PTSTR pszPath)` (D1230): the spaces at both ends
    /// removed, in place (Learn); NULL does nothing.
    fn PathRemoveBlanksA/PathRemoveBlanksW(path: GuestPtr<T>) {
        if !path.is_null() {
            shell::legacy::remove_blanks(&mut InPlace(path));
        }
    }
}

/// An `OSVERSIONINFOEXW` that is still to be filled.
fn version_info() -> OsVersionInfoExW {
    OsVersionInfoExW {
        os_version_info_size: size_of::<OsVersionInfoExW>() as u32,
        major_version: 0,
        minor_version: 0,
        build_number: 0,
        platform_id: 0,
        csd_version: [0; 128],
        service_pack_major: 0,
        service_pack_minor: 0,
        suite_mask: 0,
        product_type: 0,
        reserved: 0,
    }
}

/// `BOOL IsOS(DWORD dwOS)`, also ordinal 437 (D1142): installers ask it
/// with `OS_WOW6432`. The questions about Windows 9x, Windows 2000's
/// editions, embedded Windows, and logon and server features minwine does
/// not have are FALSE.
pub extern "system" fn IsOS(os: u32) -> u32 {
    /// `VER_NT_WORKSTATION`.
    const WORKSTATION: u8 = 1;
    let mut info = version_info();
    info.product_type = WORKSTATION;
    k::GetVersionExW(GuestPtr::of(&mut info));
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
