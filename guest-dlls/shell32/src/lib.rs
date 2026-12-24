//! Our shell32.dll (M9 Task 22, D325, D326): the known-folder functions.
//!
//! A folder's path comes from `shell::known` (the table and the rules),
//! asked through [`System`], which answers from the prefix registry, the
//! process environment and the user's profile. The `HDROP` functions and
//! DragAcceptFiles are in [`drop`] (D435); CommandLineToArgvW is a
//! forwarder to shcore; SHAddToRecentDocs, which writes a shell link into
//! the Recent folder, is in [`recent`] (D748). ShellExecuteA and
//! ShellExecuteW, which start nothing, are in [`execute`] (D789).
//! SHFileOperation is in [`fileop`] and SHGetFileInfo in [`fileinfo`]
//! (D1136). The icons of files are in [`icons`] and the shell link object
//! in [`link`] (D1139), and SHGetDesktopFolder's `IShellFolder` in
//! [`folder`] (D1204). Everything else of Windows'
//! shell32 is a missing export.

#![no_std]
#![allow(non_snake_case)]

mod browse;
mod drop;
mod execute;
mod fileinfo;
mod fileop;
mod folder;
mod icons;
mod idl;
mod imports;
mod link;
mod mkdir;
mod notify;
mod recent;

use guest_common::ptr::{GuestPtr, GuestSlice, addr_of, write_ptr};
use nt_types::abi::KeyNameInformation;
use shell::hr;
use shell::known::{self, Csidl, Fixed, PathBuf, Sys, kf};
use shell::text::BACKSLASH;

use imports::{self as k, CoTaskBlock};
use nt_types::{Ptr, SPtr};

guest_common::dll_entry!();

// CommandLineToArgvW, shcore's (D435).
#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

const HKCU: u64 = 0xFFFF_FFFF_8000_0001;
const HKLM: u64 = 0xFFFF_FFFF_8000_0002;
const KEY_READ: u32 = 0x2_0019;
const KEY_SET_VALUE: u32 = 0x0002;
const RRF_RT_REG_SZ: u32 = 0x02;
const RRF_RT_REG_EXPAND_SZ: u32 = 0x04;
const RRF_NOEXPAND: u32 = 0x1000_0000;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const MAX_PATH: usize = 260;
const ERROR_ALREADY_EXISTS: u32 = 183;
const ERROR_NO_TOKEN: u32 = 1008;
const KEY_NAME_INFORMATION: u32 = 3;
/// The units of the name [`sid`] asks for.
const KEY_NAME_UNITS: usize = 510;
const SHGFP_TYPE_DEFAULT: u32 = 1;

const USF: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders";
const SF: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders";
const PROFILE_LIST: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\ProfileList";
const CURRENT_VERSION: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion";

// ------------------------------------------------------------ strings

/// A NUL-terminated UTF-16 string on the stack.
struct Z {
    u: [u16; 512],
}

impl Z {
    fn of(parts: &[&[u16]]) -> Z {
        let mut z = Z { u: [0; 512] };
        let mut n = 0;
        for p in parts {
            for &c in *p {
                if n + 1 < z.u.len() {
                    z.u[n] = c;
                    n += 1;
                }
            }
        }
        z.u[n] = 0;
        z
    }

    fn ptr(&mut self) -> u64 {
        addr_of(&mut self.u)
    }
}

/// A `&str` as UTF-16 on the stack, NUL-terminated.
fn z(s: &str) -> Z {
    let mut w = [0u16; 512];
    let mut n = 0;
    for c in s.encode_utf16() {
        if n + 1 < w.len() {
            w[n] = c;
            n += 1;
        }
    }
    Z::of(&[&w[..n]])
}

/// A path made NUL-terminated (in its own buffer's spare unit).
fn terminated(p: &mut PathBuf) -> u64 {
    p.u[p.len] = 0;
    addr_of(&mut p.u)
}

/// A guest UTF-16 string into `out`.
fn read_wide(p: u64, out: &mut PathBuf) -> bool {
    out.clear();
    let s = GuestPtr::<u16>::new(p);
    let mut i = 0;
    loop {
        let c = s.add(i).read();
        if c == 0 {
            return true;
        }
        if !out.push(c) {
            return false;
        }
        i += 1;
    }
}

// ------------------------------------------------------------ the system

#[derive(Clone, Copy, PartialEq, Eq)]
enum User {
    Current,
    /// The default user (`hToken` -1): its profile, no redirection.
    Default,
}

/// The token argument: NULL is the current user, -1 the default user;
/// minwine has no token objects, so any other value is not one (D326).
fn user_of(token: u64) -> Result<User, u32> {
    match token {
        0 => Ok(User::Current),
        u64::MAX => Ok(User::Default),
        _ => Err(hr::INVALID_HANDLE),
    }
}

/// A string value of the registry, expanded, into `out`.
fn reg_string(root: u64, sub: &mut Z, name: &str, out: &mut PathBuf) -> bool {
    let mut name = z(name);
    let mut buf = PathBuf::new();
    let mut size = (2 * known::PATH_UNITS) as u32;
    let mut ty = 0u32;
    let r = k::RegGetValueW(
        root,
        sub.ptr(),
        name.ptr(),
        RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
        addr_of(&mut ty),
        addr_of(&mut buf.u),
        addr_of(&mut size),
    );
    if r != 0 {
        return false;
    }
    out.clear();
    for &c in buf.u.iter().take(size as usize / 2) {
        if c == 0 || !out.push(c) {
            break;
        }
    }
    out.len > 0
}

nt_types::abi_struct! {
    #[layout(size = 1024, no_padding)]
    /// [`sid`]'s `KEY_NAME_INFORMATION` buffer: the fixed part, then room
    /// for a name of [`KEY_NAME_UNITS`] units. Before: a `[u16; 512]`, the
    /// length in units 0 and 1, the name from 2.
    #[repr(C)]
    struct KeyName {
        info: KeyNameInformation = 0,
        name: [u16; KEY_NAME_UNITS] = 4,
    }
}

/// The SID the current user's hive is mounted under.
fn sid(out: &mut [u16; 128]) -> usize {
    let mut h = 0u64;
    if k::RegOpenCurrentUser(KEY_READ, addr_of(&mut h)) != 0 {
        return 0;
    }
    let mut info = KeyName { info: KeyNameInformation::default(), name: [0; KEY_NAME_UNITS] };
    let mut rl = 0u32;
    let s = k::NtQueryKey(h, KEY_NAME_INFORMATION, addr_of(&mut info), size_of::<KeyName>() as u32, addr_of(&mut rl));
    k::RegCloseKey(h);
    if s != 0 {
        return 0;
    }
    // The name's byte length, then the name.
    let n = info.info.name_length as usize / 2;
    let name = &info.name[..n.min(KEY_NAME_UNITS)];
    let last = name.iter().rposition(|&c| c == BACKSLASH).map_or(0, |p| p + 1);
    let s = &name[last..];
    let m = s.len().min(out.len());
    out[..m].copy_from_slice(&s[..m]);
    m
}

struct System {
    user: User,
}

impl System {
    fn profile(&mut self, out: &mut PathBuf) -> bool {
        if self.user == User::Default {
            return reg_string(HKLM, &mut z(PROFILE_LIST), "Default", out);
        }
        let mut s = [0u16; 128];
        let n = sid(&mut s);
        if n > 0 {
            let list: [u16; 64] = {
                let mut w = [0u16; 64];
                for (i, c) in PROFILE_LIST.encode_utf16().enumerate() {
                    w[i] = c;
                }
                w
            };
            let mut key = Z::of(&[&list[..PROFILE_LIST.len()], &[BACKSLASH], &s[..n]]);
            if reg_string(HKLM, &mut key, "ProfileImagePath", out) {
                return true;
            }
        }
        // No profile entry: the environment's.
        let mut name = z("USERPROFILE");
        let mut buf = [0u16; MAX_PATH];
        let m = k::GetEnvironmentVariableW(name.ptr(), addr_of(&mut buf), MAX_PATH as u32) as usize;
        out.clear();
        m > 0 && m < MAX_PATH && buf[..m].iter().all(|&c| out.push(c))
    }
}

impl System {
    /// The default user's per-user value: the User Shell Folders value as
    /// written, when it is below `%USERPROFILE%`, taken below the default
    /// profile (run r2: the default user's `Startup` is spelled as the
    /// value spells it). A value elsewhere is the current user's own
    /// redirection, which the default user does not have.
    fn default_redirect(&mut self, name: &str, out: &mut PathBuf) -> bool {
        let mut raw = PathBuf::new();
        let mut name = z(name);
        let mut sub = z(USF);
        let mut size = (2 * known::PATH_UNITS) as u32;
        let mut ty = 0u32;
        let r = k::RegGetValueW(
            HKCU,
            sub.ptr(),
            name.ptr(),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
            addr_of(&mut ty),
            addr_of(&mut raw.u),
            addr_of(&mut size),
        );
        if r != 0 {
            return false;
        }
        raw.len = raw.u.iter().position(|&c| c == 0).unwrap_or(0);
        const VAR: &str = "%USERPROFILE%";
        let n = VAR.len();
        let starts = raw.len >= n
            && raw.u[..n].iter().zip(VAR.bytes()).all(|(&a, b)| shell::text::upper(a) == shell::text::upper(b as u16));
        if !starts || !self.profile(out) {
            return false;
        }
        raw.u[n..raw.len].iter().all(|&c| out.push(c))
    }
}

impl Sys for System {
    fn fixed(&mut self, f: Fixed, out: &mut PathBuf) -> bool {
        let (key, name, fallback) = match f {
            Fixed::Profile => return self.profile(out),
            Fixed::Windows => {
                let mut buf = [0u16; MAX_PATH];
                let n = k::GetWindowsDirectoryW(addr_of(&mut buf), MAX_PATH as u32) as usize;
                out.clear();
                return n > 0 && n < MAX_PATH && buf[..n].iter().all(|&c| out.push(c));
            }
            Fixed::ProgramData => (PROFILE_LIST, "ProgramData", "C:\\ProgramData"),
            Fixed::Public => (PROFILE_LIST, "Public", "C:\\Users\\Public"),
            Fixed::UserProfiles => (PROFILE_LIST, "ProfilesDirectory", "C:\\Users"),
            Fixed::ProgramFiles => (CURRENT_VERSION, "ProgramFilesDir", "C:\\Program Files"),
            Fixed::ProgramFilesX86 => (CURRENT_VERSION, "ProgramFilesDir (x86)", "C:\\Program Files (x86)"),
            Fixed::CommonFiles => (CURRENT_VERSION, "CommonFilesDir", "C:\\Program Files\\Common Files"),
            Fixed::CommonFilesX86 => (CURRENT_VERSION, "CommonFilesDir (x86)", "C:\\Program Files (x86)\\Common Files"),
            _ => return false,
        };
        if reg_string(HKLM, &mut z(key), name, out) {
            return true;
        }
        out.clear();
        out.push_str(fallback)
    }

    fn redirect(&mut self, common: bool, name: &str, out: &mut PathBuf) -> bool {
        if self.user == User::Default && !common {
            return self.default_redirect(name, out);
        }
        reg_string(if common { HKLM } else { HKCU }, &mut z(USF), name, out)
    }
}

// ------------------------------------------------------------ resolution

fn attributes(p: &mut PathBuf) -> u32 {
    k::GetFileAttributesW(terminated(p))
}

/// Create a directory and its missing parents (`KF_FLAG_CREATE`).
fn create(p: &mut PathBuf) -> Result<(), u32> {
    let n = p.len;
    let root = shell::cch::skip_root(&*p).unwrap_or(0);
    let mut i = root;
    loop {
        while i < n && p.u[i] != BACKSLASH {
            i += 1;
        }
        // The prefix up to `i`, made a string in place.
        let saved = if i < n { p.u[i] } else { 0 };
        p.u[i] = 0;
        let a = k::GetFileAttributesW(addr_of(&mut p.u));
        let r = if a == INVALID_FILE_ATTRIBUTES {
            if k::CreateDirectoryW(addr_of(&mut p.u), 0) == 0 && k::GetLastError() != ERROR_ALREADY_EXISTS {
                Err(hr::from_win32(k::GetLastError()))
            } else {
                Ok(())
            }
        } else if a & FILE_ATTRIBUTE_DIRECTORY == 0 {
            Err(hr::FILE_EXISTS)
        } else {
            Ok(())
        };
        if i < n {
            p.u[i] = saved;
        }
        r?;
        if i >= n {
            return Ok(());
        }
        i += 1;
    }
}

/// Folder `i`'s path, verified or created as the flags ask.
fn resolve(i: usize, flags: u32, user: User, out: &mut PathBuf) -> Result<(), u32> {
    known::path(i, flags, &mut System { user }, out)?;
    if out.len >= MAX_PATH * 4 {
        return Err(hr::FILENAME_EXCED_RANGE);
    }
    if flags & kf::CREATE != 0 {
        return create(out);
    }
    if flags & kf::DONT_VERIFY == 0 {
        let a = attributes(out);
        if a == INVALID_FILE_ATTRIBUTES {
            return Err(hr::from_win32(k::GetLastError()));
        }
        if a & FILE_ATTRIBUTE_DIRECTORY == 0 && !known::folder(i).stream {
            return Err(hr::FILE_EXISTS);
        }
    }
    Ok(())
}

fn read_guid(p: u64) -> known::Guid {
    GuestPtr::<known::Guid>::new(p).read()
}

/// `HRESULT SHGetKnownFolderPath(REFKNOWNFOLDERID rfid, DWORD dwFlags, HANDLE hToken,
/// PWSTR *ppszPath)`: the path in a CoTaskMem block of its exact size; NULL
/// on failure (D326).
#[unsafe(no_mangle)]
pub extern "system" fn SHGetKnownFolderPath(rfid: Ptr, flags: u32, token: SPtr, out: Ptr) -> u32 {
    let rfid = nt_types::wide(rfid);
    let token = nt_types::wide_s(token);
    let out = nt_types::wide(out);
    if out == 0 || rfid == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    // The flags first: an unknown folder with refused flags is
    // `E_INVALIDARG` (run r2).
    if !known::flags_ok(flags) {
        return hr::E_INVALIDARG;
    }
    let user = match user_of(token) {
        Ok(u) => u,
        Err(h) => return h,
    };
    let Some(i) = known::by_id(&read_guid(rfid)) else { return hr::FILE_NOT_FOUND };
    let mut p = PathBuf::new();
    if let Err(h) = resolve(i, flags, user, &mut p) {
        return h;
    }
    let Some(s) = CoTaskBlock::from_units(p.units().iter().copied()) else { return hr::E_OUTOFMEMORY };
    // The caller's, for `CoTaskMemFree`.
    write_ptr(out, s.into_raw());
    hr::S_OK
}

/// A CSIDL's folder, path and HRESULT, into `p`.
fn folder_path(csidl: u32, token: u64, ty: u32, p: &mut PathBuf) -> u32 {
    let i = match known::by_csidl(csidl) {
        Csidl::Invalid => return hr::E_INVALIDARG,
        Csidl::Virtual => return hr::E_FAIL,
        Csidl::Folder(i) => i,
    };
    let user = match user_of(token) {
        Ok(u) => u,
        Err(h) => return h,
    };
    // `SHGFP_TYPE_DEFAULT` is the default path, not verified (run r2).
    let default = ty == SHGFP_TYPE_DEFAULT;
    let mut flags = known::csidl::kf_flags(csidl, default);
    if default {
        flags |= kf::DONT_VERIFY;
    }
    match resolve(i, flags, user, p) {
        Ok(()) if p.len >= MAX_PATH => hr::FILENAME_EXCED_RANGE,
        Ok(()) => hr::S_OK,
        Err(h) => h,
    }
}

/// `HRESULT SHGetFolderPathW(HWND hwnd, int csidl, HANDLE hToken, DWORD dwFlags,
/// LPWSTR pszPath)`: the path into a `MAX_PATH` buffer, written only on
/// success.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetFolderPathW(_hwnd: SPtr, csidl: i32, token: SPtr, ty: u32, path: Ptr) -> u32 {
    let _hwnd = nt_types::wide_s(_hwnd);
    let token = nt_types::wide_s(token);
    let path = nt_types::wide(path);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    let mut p = PathBuf::new();
    let h = folder_path(csidl as u32, token, ty, &mut p);
    if h == hr::S_OK {
        let out = GuestSlice::<u16>::new(GuestPtr::new(path), p.len + 1);
        for (j, &c) in p.units().iter().enumerate() {
            out.set(j, c);
        }
        out.set(p.len, 0);
    }
    h
}

/// `HRESULT SHGetFolderPathA(...)`: the same in the process code page.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetFolderPathA(_hwnd: SPtr, csidl: i32, token: SPtr, ty: u32, path: Ptr) -> u32 {
    let _hwnd = nt_types::wide_s(_hwnd);
    let token = nt_types::wide_s(token);
    let path = nt_types::wide(path);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    let mut p = PathBuf::new();
    let h = folder_path(csidl as u32, token, ty, &mut p);
    if h == hr::S_OK {
        let src = terminated(&mut p);
        if k::WideCharToMultiByte(0, 0, src, -1, path, MAX_PATH as i32, 0, 0) == 0 {
            return hr::from_win32(k::GetLastError());
        }
    }
    h
}

/// The last error `SHGetSpecialFolderPath` leaves (run r2): 0 for a
/// virtual folder, `ERROR_NO_TOKEN` once a folder was looked up, untouched
/// for an unknown CSIDL.
fn special_error(csidl: u32) {
    match known::by_csidl(csidl) {
        Csidl::Invalid => {}
        Csidl::Virtual => k::SetLastError(0),
        Csidl::Folder(_) => k::SetLastError(ERROR_NO_TOKEN),
    }
}

const CSIDL_FLAG_CREATE: u32 = 0x8000;

/// `BOOL SHGetSpecialFolderPathW(HWND hwnd, LPWSTR pszPath, int csidl, BOOL fCreate)`
#[unsafe(no_mangle)]
pub extern "system" fn SHGetSpecialFolderPathW(hwnd: SPtr, path: Ptr, csidl: i32, create: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let path = nt_types::wide(path);
    let c = csidl as u32 | if create != 0 { CSIDL_FLAG_CREATE } else { 0 };
    let h = SHGetFolderPathW(nt_types::narrow(hwnd), c as i32, 0, 0, nt_types::narrow(path));
    special_error(c);
    (h == hr::S_OK) as u32
}

/// `BOOL SHGetSpecialFolderPathA(HWND hwnd, LPSTR pszPath, int csidl, BOOL fCreate)`
#[unsafe(no_mangle)]
pub extern "system" fn SHGetSpecialFolderPathA(hwnd: SPtr, path: Ptr, csidl: i32, create: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let path = nt_types::wide(path);
    let c = csidl as u32 | if create != 0 { CSIDL_FLAG_CREATE } else { 0 };
    let h = SHGetFolderPathA(nt_types::narrow(hwnd), c as i32, 0, 0, nt_types::narrow(path));
    special_error(c);
    (h == hr::S_OK) as u32
}

// ------------------------------------------------------------ redirection

/// Set a value of `sub` under `root` to the UTF-16 string `v`.
fn set_value(root: u64, sub: &str, name: &str, ty: u32, v: &mut PathBuf) -> u32 {
    let mut key = z(sub);
    let mut h = 0u64;
    let r = k::RegCreateKeyExW(root, key.ptr(), 0, 0, 0, KEY_SET_VALUE, 0, addr_of(&mut h), 0);
    if r != 0 {
        return r;
    }
    let mut n = z(name);
    let data = terminated(v);
    let r = k::RegSetValueExW(h, n.ptr(), 0, ty, data, 2 * (v.len as u32 + 1));
    k::RegCloseKey(h);
    r
}

/// `HRESULT SHSetKnownFolderPath(REFKNOWNFOLDERID rfid, DWORD dwFlags, HANDLE hToken,
/// PCWSTR pszPath)`: the folder's User Shell Folders value (written
/// unexpanded) and its Shell Folders value (D326). Nothing is created or
/// moved.
#[unsafe(no_mangle)]
pub extern "system" fn SHSetKnownFolderPath(rfid: Ptr, flags: u32, token: SPtr, path: Ptr) -> u32 {
    let rfid = nt_types::wide(rfid);
    let token = nt_types::wide_s(token);
    let path = nt_types::wide(path);
    if !known::set_flags_ok(flags) || rfid == 0 {
        return hr::E_INVALIDARG;
    }
    let Some(i) = known::by_id(&read_guid(rfid)) else { return hr::FILE_NOT_FOUND };
    if !known::redirectable(i) || path == 0 || token != 0 {
        return if token != 0 && token != u64::MAX { hr::INVALID_HANDLE } else { hr::E_INVALIDARG };
    }
    // The path as given, then expanded.
    let mut given = PathBuf::new();
    if !read_wide(path, &mut given) {
        return hr::FILENAME_EXCED_RANGE;
    }
    let mut full = PathBuf::new();
    let cap = (known::PATH_UNITS - 1) as u32;
    let n = k::ExpandEnvironmentStringsW(terminated(&mut given), addr_of(&mut full.u), cap) as usize;
    if n == 0 || n > cap as usize {
        return hr::BAD_PATHNAME;
    }
    full.len = n - 1;
    if full.len == 0 || shell::legacy::is_relative(&full) {
        return hr::BAD_PATHNAME;
    }
    // Without its trailing separators (a root keeps its own).
    while full.len > 3 && full.u[full.len - 1] == BACKSLASH {
        full.len -= 1;
    }
    let mut sys = System { user: User::Current };
    let mut profile = PathBuf::new();
    if !sys.profile(&mut profile) {
        profile.clear();
    }
    let mut windows = PathBuf::new();
    let drive: &[u16] = if sys.fixed(Fixed::Windows, &mut windows) && windows.len >= 2 { &windows.u[..2] } else { &[] };
    let mut value = PathBuf::new();
    let mut ok = true;
    known::unexpand(full.units(), profile.units(), drive, |c| ok &= value.push(c));
    if !ok {
        return hr::FILENAME_EXCED_RANGE;
    }
    let f = known::folder(i);
    let root = if f.category == known::Category::Common { HKLM } else { HKCU };
    let r = set_value(root, USF, f.usf, REG_EXPAND_SZ, &mut value);
    if r != 0 {
        return hr::from_win32(r);
    }
    let r = set_value(root, SF, f.usf, REG_SZ, &mut full);
    if r != 0 {
        return hr::from_win32(r);
    }
    hr::S_OK
}

/// `BOOL IsUserAnAdmin(void)`, also ordinal 680 (D1142): Learn's "wrapper
/// for CheckTokenMembership" with the Administrators group, which this
/// process's token has enabled when it runs elevated (D1138).
pub extern "system" fn IsUserAnAdmin() -> u32 {
    /// `WinBuiltinAdministratorsSid`.
    const ADMINISTRATORS: u32 = 26;
    // SECURITY_MAX_SID_SIZE, 68 bytes.
    let mut sid = [0u32; 17];
    let mut size = 68u32;
    let mut member = 0u32;
    let sid = GuestPtr::of(&mut sid).addr();
    let made = k::CreateWellKnownSid(ADMINISTRATORS, 0, sid, GuestPtr::of(&mut size).addr());
    u32::from(made != 0 && k::CheckTokenMembership(0, sid, GuestPtr::of(&mut member).addr()) != 0 && member != 0)
}

// At Windows' ordinal, 680 (D1142).
guest_common::own_entry! { IsUserAnAdmin }
