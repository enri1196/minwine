//! The profile functions Notepad++'s NppConverter plugin imports (D740
//! item 2), and `GetStringTypeExA` (item 6): `GetPrivateProfileSectionNamesW` and `GetPrivateProfileIntW`,
//! kernel32's own (`api-ms-win-core-privateprofile` is hosted by kernel32).
//! The file is read whole at each call; the parsing is
//! `rtl::profile`'s. The registry's `IniFileMapping` is not consulted
//! (`limit profile-ini-mapping`).

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr, addr_of};
use rtl::profile::{self, Encoding};

use crate::imports::{self, ProcessHeap};

type Units = Vec<u16, ProcessHeap>;

fn units(n: usize) -> Option<Units> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

/// The full name the profile functions open for `name` (doc): a name with
/// no path is in the Windows directory; NULL is win.ini.
fn file_name(name: u64) -> Option<Units> {
    let given = if name == 0 { None } else { Some(ptr::wide_str(GuestPtr::new(name))) };
    let has_path =
        given.is_some_and(|s| s.iter().any(|c| c == u16::from(b'\\') || c == u16::from(b'/') || c == u16::from(b':')));
    let mut out = Vec::new_in(ProcessHeap::new());
    out.try_reserve_exact(given.map_or(0, |s| s.len()) + 270).ok()?;
    if !has_path {
        let mut dir = units(260)?;
        let d = imports::GetWindowsDirectoryW(dir.as_mut_ptr() as u64, 260) as usize;
        if d == 0 || d >= 260 {
            return None;
        }
        out.extend_from_slice(&dir[..d]);
        out.push(u16::from(b'\\'));
    }
    match given {
        Some(s) => out.extend(s.iter()),
        None => out.extend("win.ini".encode_utf16()),
    }
    out.push(0);
    Some(out)
}

/// The file's text, or `None` when it cannot be read (no file: no
/// sections, no keys).
fn text(name: u64) -> Option<Units> {
    let path = file_name(name)?;
    let h = imports::CreateFileW(path.as_ptr() as u64, 0x8000_0000, 7, 0, 3, 0, 0);
    if h == u64::MAX {
        return None;
    }
    let bytes = (|| {
        let mut len = 0u64;
        if imports::GetFileSizeEx(h, addr_of(&mut len)) == 0 || len > 64 << 20 {
            return None;
        }
        let mut b: Vec<u8, ProcessHeap> = Vec::new_in(ProcessHeap::new());
        b.try_reserve_exact(len as usize + 1).ok()?;
        b.resize(len as usize, 0);
        let mut got = 0u32;
        if len != 0 && imports::ReadFile(h, b.as_mut_ptr() as u64, len as u32, addr_of(&mut got), 0) == 0 {
            return None;
        }
        b.truncate(got as usize);
        Some(b)
    })();
    imports::CloseHandle(h);
    let bytes = bytes?;
    match profile::decode(&bytes) {
        Encoding::Utf16(b) => {
            let mut u = units(b.len() / 2)?;
            for (d, c) in u.iter_mut().zip(b.as_chunks::<2>().0) {
                *d = u16::from_le_bytes(*c);
            }
            Some(u)
        }
        Encoding::Utf8(b) => convert(65001, b),
        Encoding::Ansi(b) => convert(0, b),
    }
}

fn convert(cp: u32, b: &[u8]) -> Option<Units> {
    if b.is_empty() {
        return Some(Vec::new_in(ProcessHeap::new()));
    }
    let n = imports::MultiByteToWideChar(cp, 0, b.as_ptr() as u64, b.len() as i32, 0, 0);
    let mut u = units(n.max(0) as usize)?;
    imports::MultiByteToWideChar(cp, 0, b.as_ptr() as u64, b.len() as i32, u.as_mut_ptr() as u64, n);
    Some(u)
}

/// `DWORD GetPrivateProfileSectionNamesW(LPWSTR lpszReturnBuffer, DWORD
/// nSize, LPCWSTR lpFileName)` (D740 item 2).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileSectionNamesW(out: u64, size: u32, name: u64) -> u32 {
    if out == 0 {
        return 0;
    }
    let t = text(name).unwrap_or_else(|| Vec::new_in(ProcessHeap::new()));
    let p = GuestPtr::<u16>::new(out);
    profile::double_nul_list(profile::section_names(&t), size as usize, |i, c| p.add(i).write(c))
}

/// `UINT GetPrivateProfileIntW(LPCWSTR lpAppName, LPCWSTR lpKeyName, INT
/// nDefault, LPCWSTR lpFileName)` (D740 item 2).
#[unsafe(no_mangle)]
pub extern "system" fn GetPrivateProfileIntW(section: u64, key: u64, default: i32, name: u64) -> u32 {
    if section == 0 || key == 0 {
        return default as u32;
    }
    let Some(t) = text(name) else { return default as u32 };
    let read = |p: u64| -> Option<Units> {
        let s = ptr::wide_str(GuestPtr::new(p));
        let mut v = units(s.len())?;
        s.read_into(&mut v);
        Some(v)
    };
    let (Some(s), Some(k)) = (read(section), read(key)) else { return default as u32 };
    match profile::value(&t, &s, &k) {
        Some(v) => profile::int(v),
        None => default as u32,
    }
}

/// `BOOL GetStringTypeExA(LCID Locale, DWORD dwInfoType, LPCSTR lpSrcStr,
/// int cchSrc, LPWORD lpCharType)` (D740 item 6): kernel32's own
/// (`api-ms-win-core-localization-ansi` is hosted by kernel32). Each byte
/// gets the type of the character it belongs to in the process's ANSI code
/// page (`rtl::bytechar`; the locale's code page is the process's in
/// minwine, D210), through `GetStringTypeW`. The same buffer for both is
/// `ERROR_INVALID_PARAMETER` (doc).
#[unsafe(no_mangle)]
pub extern "system" fn GetStringTypeExA(_locale: u32, kind: u32, src: u64, count: i32, out: u64) -> u32 {
    if src == 0 || out == 0 || src == out {
        imports::SetLastError(87);
        return 0;
    }
    let n = if count < 0 { ptr::strlen(src) + 1 } else { count as usize };
    let mut b: Vec<u8, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let Some(mut u) = units(n.max(1)) else {
        imports::SetLastError(8);
        return 0;
    };
    if b.try_reserve_exact(n).is_err() {
        imports::SetLastError(8);
        return 0;
    }
    b.resize(n, 0);
    ptr::read_bytes_into(GuestPtr::new(src), &mut b);
    let cp = imports::GetACP();
    for (i, d) in u.iter_mut().take(n).enumerate() {
        *d = rtl::bytechar::unit_of(&b, i, cp);
    }
    imports::GetStringTypeW(kind, u.as_ptr() as u64, n as i32, out)
}
