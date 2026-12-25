//! Our shlwapi.dll (M9 Task 22, D325): the `Path*` helpers forward to
//! kernelbase's (`exports.def`), and `PathIsDirectoryA/W`, shlwapi's alone
//! on Windows, is here, as are `GetAcceptLanguagesA/W` at Windows' ordinals
//! 14 and 15 (M9 Task 41, D667 item 1) and `SHLoadIndirectString` at
//! 487 (slice 3), shlwapi's own entries over kernelbase's. The other shlwapi functions the approved programs import
//! are missing exports (a logging thunk for a static import).

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr::GuestPtr;
use nt_types::abi::OsVersionInfoExW;
use nt_types::{Ptr, SPtr};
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

/// `HKEY_CLASSES_ROOT`.
const HKEY_CLASSES_ROOT: u64 = 0xFFFF_FFFF_8000_0000;
const KEY_QUERY_VALUE: u32 = 1;
/// `RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ` (expanded, as `RegGetValue` does).
const RRF_RT_SZ: u32 = 0x2 | 0x4;
const S_FALSE: u32 = 1;
const E_POINTER: u32 = 0x8000_4003;
const E_INVALIDARG: u32 = 0x8007_0057;
/// `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)`.
const HRESULT_NOT_SUPPORTED: u32 = 0x8007_0032;
/// The longest key path or value built here, with its NUL.
const MAX_UNITS: usize = 1024;

/// A NUL-terminated string built in place.
struct Buf {
    u: [u16; MAX_UNITS],
    n: usize,
}

impl Buf {
    fn new() -> Buf {
        Buf { u: [0; MAX_UNITS], n: 0 }
    }

    /// Append; false when it does not fit.
    fn push(&mut self, s: impl Iterator<Item = u16>) -> bool {
        for c in s {
            if self.n + 1 >= MAX_UNITS {
                return false;
            }
            self.u[self.n] = c;
            self.n += 1;
        }
        self.u[self.n] = 0;
        true
    }

    fn guest(&self, i: usize) -> impl Iterator<Item = u16> + '_ {
        self.u[..i].iter().copied()
    }

    fn addr(&self) -> u64 {
        self.u.as_ptr() as u64
    }
}

/// The guest string at `p`, by unit.
fn units(p: u64) -> impl Iterator<Item = u16> {
    let s = guest_common::ptr::wide_str(guest_common::ptr::GuestPtr::new(p));
    (0..s.len()).map(move |i| s.ptr().add(i).read())
}

/// The default value of `HKEY_CLASSES_ROOT\<key>`, if it exists and is a
/// string.
fn default_value(key: &Buf) -> Option<Buf> {
    let mut out = Buf::new();
    let mut size = (2 * MAX_UNITS) as u32;
    let r = k::RegGetValueW(
        HKEY_CLASSES_ROOT,
        key.addr(),
        0,
        RRF_RT_SZ,
        0,
        out.addr(),
        guest_common::ptr::addr_of(&mut size),
    );
    if r != 0 {
        return None;
    }
    out.n = (size as usize / 2).saturating_sub(1).min(MAX_UNITS - 1);
    out.u[out.n] = 0;
    Some(out)
}

fn key_exists(key: &Buf) -> bool {
    let mut h = 0u64;
    let r = k::RegOpenKeyExW(HKEY_CLASSES_ROOT, key.addr(), 0, KEY_QUERY_VALUE, guest_common::ptr::addr_of(&mut h));
    if r == 0 {
        k::RegCloseKey(h);
    }
    r == 0
}

/// The command `ASSOCSTR_COMMAND` names (D740 item 5), or the HRESULT.
fn assoc_command(flags: u32, assoc: u64, extra: u64) -> Result<Buf, u32> {
    use shell::assoc::{Kind, NO_ASSOCIATION, first_verb, kind};
    let mut class = Buf::new();
    let fits = match kind(&Wide(assoc), flags) {
        Kind::Extension => {
            let mut ext = Buf::new();
            if !ext.push(units(assoc)) || !key_exists(&ext) {
                return Err(NO_ASSOCIATION);
            }
            match default_value(&ext).filter(|v| v.n != 0) {
                Some(progid) => class.push(progid.guest(progid.n)),
                None => class.push(ext.guest(ext.n)),
            }
        }
        Kind::Clsid => class.push("CLSID\\".encode_utf16().chain(units(assoc))),
        Kind::Executable => class.push("Applications\\".encode_utf16().chain(units(assoc))),
        Kind::ProgId => class.push(units(assoc)),
    };
    if !fits || !key_exists(&class) {
        return Err(NO_ASSOCIATION);
    }
    let mut shell = Buf::new();
    shell.push(class.guest(class.n).chain("\\shell".encode_utf16()));
    let verb = if extra != 0 {
        let mut v = Buf::new();
        v.push(units(extra));
        v
    } else {
        match default_value(&shell).filter(|v| v.n != 0) {
            Some(list) => {
                let mut v = Buf::new();
                v.push(list.guest(first_verb(&list.u[..list.n])));
                v
            }
            None => {
                let mut v = Buf::new();
                v.push("open".encode_utf16());
                v
            }
        }
    };
    let mut command = Buf::new();
    let ok = command.push(
        shell.guest(shell.n).chain("\\".encode_utf16()).chain(verb.guest(verb.n)).chain("\\command".encode_utf16()),
    );
    if !ok {
        return Err(NO_ASSOCIATION);
    }
    default_value(&command).ok_or(NO_ASSOCIATION)
}

/// `HRESULT AssocQueryStringW(ASSOCF flags, ASSOCSTR str, LPCWSTR pszAssoc,
/// LPCWSTR pszExtra, LPWSTR pszOut, DWORD *pcchOut)` (D740 item 5):
/// `ASSOCSTR_COMMAND` from `HKEY_CLASSES_ROOT`; the other strings are
/// `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)` (`limit assoc-strings`).
#[unsafe(no_mangle)]
pub extern "system" fn AssocQueryStringW(flags: u32, what: u32, assoc: Ptr, extra: Ptr, out: Ptr, pcch: Ptr) -> u32 {
    let assoc = nt_types::wide(assoc);
    let extra = nt_types::wide(extra);
    let out = nt_types::wide(out);
    let pcch = nt_types::wide(pcch);
    if assoc == 0 || pcch == 0 {
        return E_INVALIDARG;
    }
    if what != shell::assoc::ASSOCSTR_COMMAND {
        return HRESULT_NOT_SUPPORTED;
    }
    let value = match assoc_command(flags, assoc, extra) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let need = value.n + 1;
    let have = guest_common::ptr::read_u32(pcch) as usize;
    if out == 0 {
        guest_common::ptr::write_u32(pcch, need as u32);
        return S_FALSE;
    }
    if have < need && flags & shell::assoc::ASSOCF_NOTRUNCATE != 0 {
        guest_common::ptr::write_u32(pcch, need as u32);
        return E_POINTER;
    }
    if have == 0 {
        guest_common::ptr::write_u32(pcch, need as u32);
        return E_POINTER;
    }
    let n = value.n.min(have - 1);
    let p = guest_common::ptr::GuestPtr::<u16>::new(out);
    for (i, &c) in value.u[..n].iter().enumerate() {
        p.add(i).write(c);
    }
    p.add(n).write(0);
    guest_common::ptr::write_u32(pcch, (n + 1) as u32);
    0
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
