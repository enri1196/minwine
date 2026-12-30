//! Our advpack.dll (M11, D1630): what setup programs ask of Internet Explorer's
//! installer library (Learn, "Advpack.dll"; `advpub.h`): whether the user is an
//! administrator, an INF's install section carried out by our setupapi.dll, a
//! setup command run, and a folder deleted with all that is in it.
//!
//! A section with one of the directives this library adds to INF files fails
//! with `ERROR_CALL_NOT_IMPLEMENTED` and is logged, before anything is changed.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;

use alloc::vec::Vec;

use guest_common::handle::Handle;
use guest_common::hwnd::Hwnd;
use guest_common::log::log;
use guest_common::ptr::{FnPtr, GuestPtr, last_error, start_of, start_of_mut, wide_str};
use nt_types::Ptr;
use nt_types::abi::{InfContext, ProcessInformation, StartupInfoW, Win32FindDataW};

use imports::{self as k, ProcessHeap};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();
guest_common::explicit_allocators_only!();

guest_common::handle_types! {
    /// An `HINF` of our setupapi.dll.
    HInf;
}

/// `PSP_FILE_CALLBACK_W`.
type Callback = extern "system" fn(Ptr, u32, Ptr, Ptr) -> u32;

type Units = Vec<u16, ProcessHeap>;
type R<T> = Result<T, u32>;

const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_PARAMETER: u32 = 87;
const CALL_NOT_IMPLEMENTED: u32 = 120;
const BACKSLASH: u16 = b'\\' as u16;
const QUOTE: u16 = b'"' as u16;

/// The `HRESULT` of a Win32 error, or of one that is an `HRESULT` already.
fn hresult(r: R<u32>) -> u32 {
    match r {
        Ok(status) => status,
        Err(e) if e & 0x8000_0000 != 0 => e,
        Err(e) => 0x8007_0000 | e,
    }
}

/// `Ok` for a function's `BOOL`, or the error it left.
fn done(answer: u32) -> R<()> {
    if answer != 0 { Ok(()) } else { Err(last_error()) }
}

/// `parts`, one after the other, and a NUL.
fn z(parts: &[&[u16]]) -> R<Units> {
    let mut out = Vec::new_in(ProcessHeap::new());
    out.try_reserve_exact(parts.iter().map(|p| p.len()).sum::<usize>() + 1).map_err(|_| NOT_ENOUGH_MEMORY)?;
    parts.iter().for_each(|p| out.extend_from_slice(p));
    out.push(0);
    Ok(out)
}

fn ascii(text: &str) -> R<Units> {
    let mut out = Vec::new_in(ProcessHeap::new());
    out.try_reserve_exact(text.len() + 1).map_err(|_| NOT_ENOUGH_MEMORY)?;
    out.extend(text.encode_utf16());
    out.push(0);
    Ok(out)
}

/// The program's text without its NUL, empty for no pointer.
fn wide(text: GuestPtr<u16>) -> R<Units> {
    let mut out = Vec::new_in(ProcessHeap::new());
    if !text.is_null() {
        let text = wide_str(text);
        out.try_reserve_exact(text.len()).map_err(|_| NOT_ENOUGH_MEMORY)?;
        out.extend(text.iter());
    }
    Ok(out)
}

/// [`wide`] of a text in the process code page.
fn ansi(text: GuestPtr<u8>) -> R<Units> {
    let mut out: Units = Vec::new_in(ProcessHeap::new());
    if !text.is_null() {
        let n = k::MultiByteToWideChar(0, 0, text, -1, GuestPtr::null(), 0).max(1);
        out.try_reserve_exact(n as usize).map_err(|_| NOT_ENOUGH_MEMORY)?;
        out.resize(n as usize, 0);
        k::MultiByteToWideChar(0, 0, text, -1, start_of_mut(&mut out), n);
        out.pop();
    }
    Ok(out)
}

/// `BOOL IsNTAdmin(DWORD dwReserved, DWORD *lpdwReserved)`: whether the thread's
/// user acts as an administrator, which is what every other function that is
/// asked says (D1138): so does an elevated process.
#[unsafe(no_mangle)]
pub extern "system" fn IsNTAdmin(_reserved: u32, _reserved2: GuestPtr<u32>) -> u32 {
    /// `S-1-5-32-544`, BUILTIN\Administrators.
    const ADMINISTRATORS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0];
    let mut is = 0;
    let asked = k::CheckTokenMembership(Handle::NULL, start_of(&ADMINISTRATORS), GuestPtr::of(&mut is));
    (asked != 0 && is != 0).into()
}

/// An open INF, closed at its end.
struct Inf(HInf);

impl Drop for Inf {
    fn drop(&mut self) {
        k::SetupCloseInfFile(self.0);
    }
}

/// The directives that are advpack's own.
const ABSENT: [&str; 12] = [
    "BeginPrompt",
    "EndPrompt",
    "CheckAdminRights",
    "Cleanup",
    "CustomDestination",
    "DelDirs",
    "PerUserInstall",
    "RegisterOCXs",
    "RequiredEngine",
    "RunPostSetupCommands",
    "RunPreSetupCommands",
    "UnRegisterOCXs",
];

/// Carry out a section of an INF, `DefaultInstall` for none. Its files are
/// beside it.
fn install(owner: Hwnd, name: &[u16], section: &[u16]) -> R<()> {
    /// `INF_STYLE_OLDNT` and `INF_STYLE_WIN4`.
    const ANY_STYLE: u32 = 3;
    /// `SPINST_ALL`: all that a section can ask for.
    const ALL: u32 = 0x3FF;
    if name.is_empty() {
        return Err(INVALID_PARAMETER);
    }
    let inf = k::SetupOpenInfFileW(start_of(&z(&[name])?), GuestPtr::null(), ANY_STYLE, GuestPtr::null());
    if inf.wide() == HInf::new(Ptr::MAX).wide() {
        return Err(last_error());
    }
    let inf = Inf(inf);
    let section = if section.is_empty() { ascii("DefaultInstall")? } else { z(&[section])? };
    let section = start_of(&section);
    for directive in ABSENT {
        let mut line = InfContext::default();
        if k::SetupFindFirstLineW(inf.0, section, start_of(&ascii(directive)?), GuestPtr::of(&mut line)) != 0 {
            log(&[b"advpack.dll: limit advpack-directives: an INF asks for ", directive.as_bytes()]);
            return Err(CALL_NOT_IMPLEMENTED);
        }
    }
    let callback = FnPtr::<Callback>::of(default_callback);
    let none = GuestPtr::null();
    done(k::SetupInstallFromInfSectionW(owner, inf.0, section, ALL, Handle::NULL, none, 0, callback, 0, 0, 0))
}

/// setupapi's default answers.
extern "system" fn default_callback(context: Ptr, what: u32, one: Ptr, two: Ptr) -> u32 {
    let wide = nt_types::wide;
    k::SetupDefaultQueueCallbackW(wide(context), what, wide(one), wide(two))
}

/// The next of a command's parts, which commas separate; one may be in quotes.
fn part<'a>(rest: &mut &'a [u16]) -> &'a [u16] {
    const COMMA: u16 = b',' as u16;
    const BLANK: u16 = b' ' as u16;
    let mut quoted = false;
    let end = rest.iter().position(|&u| {
        quoted ^= u == QUOTE;
        u == COMMA && !quoted
    });
    let (mut first, after) = match end {
        Some(end) => (&rest[..end], &rest[end + 1..]),
        None => (*rest, &rest[rest.len()..]),
    };
    *rest = after;
    while let [BLANK | QUOTE, inner @ ..] | [inner @ .., BLANK | QUOTE] = first {
        first = inner;
    }
    first
}

/// `LaunchINFSection`'s line: `file,section,flags,reboot`. No reboot is ever
/// needed, and nothing is shown.
fn launch(owner: Hwnd, line: R<Units>) -> u32 {
    let run = |line: Units| {
        let mut rest = &line[..];
        let (file, section) = (part(&mut rest), part(&mut rest));
        install(owner, file, section)
    };
    hresult(line.and_then(run).map(|()| 0))
}

/// `INT LaunchINFSectionW(HWND, HINSTANCE, PWSTR pszParams, INT nShow)`, for
/// rundll32.
#[unsafe(no_mangle)]
pub extern "system" fn LaunchINFSectionW(owner: Hwnd, _instance: Ptr, line: GuestPtr<u16>, _show: i32) -> u32 {
    launch(owner, wide(line))
}

#[unsafe(no_mangle)]
pub extern "system" fn LaunchINFSectionA(owner: Hwnd, _instance: Ptr, line: GuestPtr<u8>, _show: i32) -> u32 {
    launch(owner, ansi(line))
}

/// Run a command in a folder: `S_ASYNCHRONOUS` with its process, or its exit
/// code's `HRESULT` when nobody asks for the process.
fn command(line: &[u16], folder: &[u16], process: GuestPtr<Handle>) -> R<u32> {
    const S_ASYNCHRONOUS: u32 = 0x0004_01E8;
    const INFINITE: u32 = u32::MAX;
    let mut line = z(&[line])?;
    let folder = z(&[folder])?;
    let folder = if folder.len() == 1 { GuestPtr::null() } else { start_of(&folder) };
    let mut startup = StartupInfoW { cb: size_of::<StartupInfoW>() as u32, ..Default::default() };
    let mut made = ProcessInformation::default();
    let none = GuestPtr::null();
    done(k::CreateProcessW(
        GuestPtr::null(),
        start_of_mut(&mut line),
        none,
        none,
        0,
        0,
        none,
        folder,
        GuestPtr::of(&mut startup),
        GuestPtr::of(&mut made),
    ))?;
    let handle = |h| Handle::from_wide(nt_types::wide(h));
    k::CloseHandle(handle(made.thread));
    if !process.is_null() {
        process.write(handle(made.process));
        return Ok(S_ASYNCHRONOUS);
    }
    let mut code = 0;
    k::WaitForSingleObject(handle(made.process), INFINITE);
    let asked = done(k::GetExitCodeProcess(handle(made.process), GuestPtr::of(&mut code)));
    k::CloseHandle(handle(made.process));
    asked.and(if code == 0 { Ok(0) } else { Err(code) })
}

fn run(owner: Hwnd, texts: [R<Units>; 3], process: GuestPtr<Handle>, flags: u32) -> u32 {
    /// `RSC_FLAG_INF`: the command is an INF file.
    const IS_INF: u32 = 1;
    let run = || {
        let [name, section, folder] = texts;
        let (name, section, folder) = (name?, section?, folder?);
        if name.is_empty() {
            return Err(INVALID_PARAMETER);
        }
        if flags & IS_INF == 0 {
            return command(&name, &folder, process);
        }
        let whole = if folder.is_empty() || name.contains(&BACKSLASH) {
            name
        } else {
            let mut whole = z(&[&folder, &[BACKSLASH], &name])?;
            whole.pop();
            whole
        };
        install(owner, &whole, &section).map(|()| 0)
    };
    hresult(run())
}

/// `HRESULT RunSetupCommandW(HWND, LPCWSTR szCmdName, LPCWSTR szInfSection,
/// LPCWSTR szDir, LPCWSTR lpszTitle, HANDLE *phEXE, DWORD dwFlags, LPVOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RunSetupCommandW(
    owner: Hwnd,
    name: GuestPtr<u16>,
    section: GuestPtr<u16>,
    folder: GuestPtr<u16>,
    _title: GuestPtr<u16>,
    process: GuestPtr<Handle>,
    flags: u32,
    _reserved: Ptr,
) -> u32 {
    run(owner, [wide(name), wide(section), wide(folder)], process, flags)
}

#[unsafe(no_mangle)]
pub extern "system" fn RunSetupCommandA(
    owner: Hwnd,
    name: GuestPtr<u8>,
    section: GuestPtr<u8>,
    folder: GuestPtr<u8>,
    _title: GuestPtr<u8>,
    process: GuestPtr<Handle>,
    flags: u32,
    _reserved: Ptr,
) -> u32 {
    run(owner, [ansi(name), ansi(section), ansi(folder)], process, flags)
}

/// `ADN_*`.
mod adn {
    pub const UNLESS_EMPTY: u32 = 1;
    pub const SUBFOLDERS: u32 = 2;
    pub const FOLDER: u32 = 4;
    /// `ADN_DEL_UNC_PATHS`: a network path may go too.
    pub const NETWORK: u32 = 8;
}

const FOLDER: u32 = 0x10;
/// A link to another place: it goes, what it leads to stays.
const REPARSE_POINT: u32 = 0x400;

/// Delete the files of a folder and, unless the flags keep them, the folders in
/// it.
fn empty(folder: &[u16], flags: u32) -> R<()> {
    let mut found = Win32FindDataW::default();
    let all = z(&[folder, &[BACKSLASH, b'*' as u16]])?;
    let find = k::FindFirstFileW(start_of(&all), GuestPtr::of(&mut found));
    if find.wide() == Handle::from_wide(u64::MAX).wide() {
        return Err(last_error());
    }
    let mut result = Ok(());
    loop {
        let name = &found.file_name[..found.file_name.iter().position(|&u| u == 0).unwrap_or(0)];
        let itself = matches!(name, [46] | [46, 46]);
        if !itself {
            let one = z(&[folder, &[BACKSLASH], name]).and_then(|path| delete(&path[..path.len() - 1], flags));
            result = result.and(one);
        }
        if k::FindNextFileW(find, GuestPtr::of(&mut found)) == 0 {
            break;
        }
    }
    k::FindClose(find);
    result
}

fn delete(path: &[u16], flags: u32) -> R<()> {
    const NORMAL: u32 = 0x80;
    const NONE: u32 = u32::MAX;
    let name = z(&[path])?;
    let name = start_of(&name);
    let attributes = k::GetFileAttributesW(name);
    if attributes == NONE {
        return Err(last_error());
    }
    if attributes & FOLDER == 0 {
        k::SetFileAttributesW(name, NORMAL);
        return done(k::DeleteFileW(name));
    }
    if flags & adn::SUBFOLDERS != 0 {
        return Ok(());
    }
    if attributes & REPARSE_POINT == 0 {
        empty(path, flags)?;
    }
    done(k::RemoveDirectoryW(name))
}

/// `DelNode`: a file, or a folder and what is in it. A drive's root is refused.
fn del_node(path: R<Units>, flags: u32) -> u32 {
    let run = |path: Units| {
        let mut path = &path[..];
        while let [front @ .., BACKSLASH] = path {
            path = front;
        }
        let network = matches!(path, [BACKSLASH, BACKSLASH, ..]);
        if path.len() <= 2 || network && flags & adn::NETWORK == 0 {
            return Err(INVALID_PARAMETER);
        }
        let name = z(&[path])?;
        let attributes = k::GetFileAttributesW(start_of(&name));
        if attributes == u32::MAX {
            return Err(last_error());
        }
        if attributes & FOLDER == 0 {
            return delete(path, 0);
        }
        if flags & adn::UNLESS_EMPTY != 0 {
            return done(k::RemoveDirectoryW(start_of(&name)));
        }
        if attributes & REPARSE_POINT == 0 {
            empty(path, flags)?;
        }
        if flags & (adn::FOLDER | adn::SUBFOLDERS) != 0 {
            return Ok(());
        }
        done(k::RemoveDirectoryW(start_of(&name)))
    };
    /// `E_FAIL`: Learn names no other failure.
    const FAIL: u32 = 0x8000_4005;
    path.and_then(run).map_or(FAIL, |()| 0)
}

/// `HRESULT DelNodeW(LPCWSTR pszFileOrDirName, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn DelNodeW(path: GuestPtr<u16>, flags: u32) -> u32 {
    del_node(wide(path), flags)
}

#[unsafe(no_mangle)]
pub extern "system" fn DelNodeA(path: GuestPtr<u8>, flags: u32) -> u32 {
    del_node(ansi(path), flags)
}

/// `DelNodeRunDLL32`'s line: `"path",flags`.
fn del_line(line: R<Units>) -> u32 {
    let line = match line {
        Ok(line) => line,
        Err(e) => return hresult(Err(e)),
    };
    let mut rest = &line[..];
    let path = part(&mut rest);
    let digits = part(&mut rest).iter().map_while(|&u| char::from_u32(u.into())?.to_digit(10));
    let flags = digits.fold(0u32, |n, d| n.wrapping_mul(10).wrapping_add(d));
    del_node(
        z(&[path]).map(|mut path| {
            path.pop();
            path
        }),
        flags,
    )
}

/// `HRESULT DelNodeRunDLL32W(HWND, HINSTANCE, PWSTR pszParms, INT nShow)`
#[unsafe(no_mangle)]
pub extern "system" fn DelNodeRunDLL32W(_owner: Hwnd, _instance: Ptr, line: GuestPtr<u16>, _show: i32) -> u32 {
    del_line(wide(line))
}

#[unsafe(no_mangle)]
pub extern "system" fn DelNodeRunDLL32A(_owner: Hwnd, _instance: Ptr, line: GuestPtr<u8>, _show: i32) -> u32 {
    del_line(ansi(line))
}
