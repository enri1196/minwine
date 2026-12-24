//! `ShellExecuteA`, `ShellExecuteW` and `ShellExecuteExW` (D1138): a
//! program (`.exe`, `.com`, or a file given the class of one) is started
//! with `CreateProcessW`; the verb `runas` starts it elevated. A shell link
//! (`.lnk`) starts the program it points to (D1139).
//!
//! minwine's prefix registers no other file type, URL protocol or verb
//! handler, so any other request is SE_ERR_NOASSOC with the last error
//! ERROR_NO_ASSOCIATION, as D789 has it, and starts nothing: no document,
//! no URL, no host handler. Partial: a type an installer registers is not
//! looked up, a failure shows no message box (`SEE_MASK_FLAG_NO_UI` or not),
//! and a folder is not opened.

use core::mem::size_of;

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::abi::{ProcessInformation, StartupInfoExW, StartupInfoW};
use nt_types::create_process::{
    ATTRIBUTE_ELEVATED, CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT,
};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};
use shell::execute::{self as x, Verb};
use shell::known::{PATH_UNITS, PathBuf};
use shell::lnk;
use shell::text::{QUOTE, SPACE, Text};

use crate::imports::{self as k, LocalBlock};
use crate::link::Loaded;
use crate::{HKCU, HKLM, reg_string, terminated, z};

nt_types::abi_struct! {
    #[layout(size = 112, x86 = 60, no_padding)]
    /// `SHELLEXECUTEINFOW`, what `ShellExecuteExW` reads (all but the
    /// window, the ID list, `hkeyClass`, the hot key and the icon) and
    /// writes: `hInstApp` and `hProcess`.
    #[repr(C)]
    struct ExecuteInfo {
        size: u32 = 0 | 0,
        mask: u32 = 4 | 4,
        hwnd: SPtr = 8 | 8,
        verb: Ptr = 16 | 12,
        file: Ptr = 24 | 16,
        parameters: Ptr = 32 | 20,
        directory: Ptr = 40 | 24,
        show: i32 = 48 | 28,
        pad: [u8; nt_types::pick(4, 0)] = 52 | 32,
        inst_app: Ptr = 56 | 32,
        id_list: Ptr = 64 | 36,
        class: Ptr = 72 | 40,
        key_class: SPtr = 80 | 44,
        hot_key: u32 = 88 | 48,
        pad2: [u8; nt_types::pick(4, 0)] = 92 | 52,
        icon: SPtr = 96 | 52,
        process: SPtr = 104 | 56,
    }
}

/// `sizeof(SHELLEXECUTEINFOW)`.
const EXECUTE_INFO_SIZE: u32 = size_of::<ExecuteInfo>() as u32;

/// `SEE_MASK_CLASSNAME`, `SEE_MASK_NOCLOSEPROCESS`, `SEE_MASK_NO_CONSOLE`.
const CLASSNAME: u32 = 0x1;
const NOCLOSEPROCESS: u32 = 0x40;
const NO_CONSOLE: u32 = 0x8000;
/// `STARTF_USESHOWWINDOW`.
const USESHOWWINDOW: u32 = 0x1;
/// `App Paths`: a program's full path under its file name.
const APP_PATHS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\";

/// A caller's string; NULL reads as an empty one.
struct Str(u64);

impl Text for Str {
    fn at(&self, i: usize) -> u16 {
        if self.0 == 0 { 0 } else { GuestPtr::<u16>::new(self.0).add(i).read() }
    }
}

/// What to start.
struct Request {
    verb: u64,
    file: u64,
    params: u64,
    dir: u64,
    show: i32,
    mask: u32,
    class: u64,
}

/// `SearchPathW` for the file at `name` in `path` (0: the standard search
/// order) with `.exe` for a missing extension.
fn search(path: u64, name: u64, out: &mut PathBuf) -> bool {
    let n = k::SearchPathW(path, name, z(".exe").ptr(), PATH_UNITS as u32, addr_of(&mut out.u), 0) as usize;
    let found = n != 0 && n < PATH_UNITS;
    out.len = if found { n } else { 0 };
    found
}

/// The full path of the program file `name`: in the directory asked for or
/// the current one, on the search path, or named under `App Paths`.
fn find(name: &mut PathBuf, dir: u64, out: &mut PathBuf) -> Result<(), u32> {
    let at = terminated(name);
    let mut here = PathBuf::new();
    let dir = if dir != 0 {
        dir
    } else {
        here.len = (k::GetCurrentDirectoryW(PATH_UNITS as u32, addr_of(&mut here.u)) as usize).min(PATH_UNITS - 1);
        terminated(&mut here)
    };
    if search(dir, at, out) {
        return Ok(());
    }
    let error = k::GetLastError();
    if search(0, at, out) {
        return Ok(());
    }
    let mut ext = PathBuf::new();
    if name.u[..name.len].contains(&shell::text::BACKSLASH) {
        return Err(if error == x::ERROR_PATH_NOT_FOUND { error } else { x::ERROR_FILE_NOT_FOUND });
    }
    let whole = ext.push_str(APP_PATHS)
        && name.u[..name.len].iter().all(|&c| ext.push(c))
        && (x::is_program(&name.u[..name.len]) || ext.push_str(".exe"));
    if whole && ext.len < 512 {
        let mut key = crate::Z::of(&[&ext.u[..ext.len]]);
        if [HKCU, HKLM].into_iter().any(|root| reg_string(root, &mut key, "", out)) && out.len > 0 {
            return Ok(());
        }
    }
    Err(x::ERROR_FILE_NOT_FOUND)
}

/// Start what `r` asks for: the new process's handle, or the error.
fn start(r: &Request) -> Result<u64, u32> {
    let verb = x::verb(&Str(r.verb));
    if verb == Verb::Other || r.file == 0 || x::is_url(&Str(r.file)) {
        return Err(x::ERROR_NO_ASSOCIATION);
    }
    // The file, without the quotes a caller may put around it.
    let mut name = PathBuf::new();
    if !crate::read_wide(r.file, &mut name) {
        return Err(206); // ERROR_FILENAME_EXCED_RANGE
    }
    if let [QUOTE, inner @ .., QUOTE] = &name.u[..name.len] {
        let n = inner.len();
        name.u.copy_within(1..=n, 0);
        name.len = n;
    }
    let mut path = PathBuf::new();
    find(&mut name, r.dir, &mut path)?;
    if lnk::has_lnk_suffix(lnk::file_name(path.units())) {
        return follow(&mut path, r);
    }
    let by_class = r.mask & CLASSNAME != 0 && x::is_program_class(&Str(r.class));
    if !by_class && !x::is_program(&path.u[..path.len]) {
        return Err(x::ERROR_NO_ASSOCIATION);
    }
    create(verb, &mut path, r)
}

/// Start the target of the shell link at `path` (D1139): with the link's
/// arguments, then the caller's, in the link's directory and, when the
/// caller asks for a normal window, with the link's show command. A link to
/// a link is not followed.
fn follow(path: &mut PathBuf, r: &Request) -> Result<u64, u32> {
    let link = Loaded::open(terminated(path)).ok_or(x::ERROR_NO_ASSOCIATION)?;
    let [target, args, dir] = link.strings();
    let mut to = PathBuf::new();
    if target == 0 || !crate::read_wide(target, &mut to) || !x::is_program(to.units()) {
        return Err(x::ERROR_NO_ASSOCIATION);
    }
    let given = Str(r.params);
    let count = |s: &Str| s.len();
    let own = Str(args);
    let (a, b) = (count(&own), count(&given));
    let Some(line) = LocalBlock::new(2 * (a + b + 2) as u64) else { return Err(x::ERROR_NOT_ENOUGH_MEMORY) };
    let space = (a != 0 && b != 0).then_some(SPACE);
    let all = (0..a).map(|i| own.at(i)).chain(space).chain((0..b).map(|i| given.at(i))).chain([0]);
    for (i, c) in all.enumerate() {
        GuestPtr::<u16>::new(line.addr()).add(i).write(c);
    }
    let show = if r.show == lnk::SW_SHOWNORMAL as i32 { link.show() } else { r.show };
    let next = Request {
        file: target,
        params: if a + b == 0 { 0 } else { line.addr() },
        dir: if dir != 0 { dir } else { r.dir },
        show,
        ..*r
    };
    create(x::verb(&Str(r.verb)), &mut to, &next)
}

/// `CreateProcessW` of `"path" params`.
fn create(verb: Verb, path: &mut PathBuf, r: &Request) -> Result<u64, u32> {
    let params = if r.params == 0 { 0 } else { ptr::wcslen(r.params) };
    // Two quotes, a space and the NUL.
    let units = path.len + params + 4;
    let Some(line) = LocalBlock::new(2 * units as u64) else { return Err(x::ERROR_NOT_ENOUGH_MEMORY) };
    let at = GuestPtr::<u16>::new(line.addr());
    let quoted = [QUOTE].into_iter().chain(path.u[..path.len].iter().copied()).chain([QUOTE]);
    let given = (0..params).map(|i| GuestPtr::<u16>::new(r.params).add(i).read());
    let tail = (params != 0).then_some(SPACE).into_iter().chain(given).chain([0]);
    for (i, c) in quoted.chain(tail).enumerate() {
        at.add(i).write(c);
    }
    let mut flags = CREATE_UNICODE_ENVIRONMENT;
    if r.mask & NO_CONSOLE == 0 {
        flags |= CREATE_NEW_CONSOLE;
    }
    let mut si = StartupInfoExW {
        startup_info: StartupInfoW {
            cb: size_of::<StartupInfoW>() as u32,
            flags: USESHOWWINDOW,
            show_window: r.show as u16,
            ..StartupInfoW::default()
        },
        ..StartupInfoExW::default()
    };
    // `runas`: minwine asks nobody and elevates (D1138).
    let mut attributes = None;
    if verb == Verb::RunAs {
        let mut size: Ptr = 0;
        k::InitializeProcThreadAttributeList(0, 1, 0, addr_of(&mut size));
        let Some(list) = LocalBlock::new(wide(size)) else { return Err(x::ERROR_NOT_ENOUGH_MEMORY) };
        let mut yes = 1u32;
        let (value, bytes) = (addr_of(&mut yes), size_of::<u32>() as u64);
        if k::InitializeProcThreadAttributeList(list.addr(), 1, 0, addr_of(&mut size)) == 0
            || k::UpdateProcThreadAttribute(list.addr(), 0, ATTRIBUTE_ELEVATED, value, bytes, 0, 0) == 0
        {
            return Err(k::GetLastError());
        }
        si.startup_info.cb = size_of::<StartupInfoExW>() as u32;
        si.attribute_list = narrow(list.addr());
        flags |= EXTENDED_STARTUPINFO_PRESENT;
        attributes = Some(list);
    }
    let mut pi = ProcessInformation::default();
    let image = terminated(path);
    let started =
        k::CreateProcessW(image, line.addr(), 0, 0, 0, flags, 0, r.dir, addr_of(&mut si), addr_of(&mut pi)) != 0;
    let error = k::GetLastError();
    drop(attributes);
    if !started {
        return Err(error);
    }
    k::CloseHandle(wide_s(pi.thread));
    Ok(wide_s(pi.process))
}

/// `ShellExecuteW`'s result: greater than 32, or the error's code with the
/// last error set.
fn run(r: &Request) -> u64 {
    match start(r) {
        Ok(process) => {
            k::CloseHandle(process);
            x::STARTED.into()
        }
        Err(e) => {
            k::SetLastError(e);
            x::inst_app(e).into()
        }
    }
}

/// `HINSTANCE ShellExecuteW(HWND, LPCWSTR verb, LPCWSTR file, LPCWSTR
/// parameters, LPCWSTR directory, INT show)`.
#[unsafe(no_mangle)]
pub extern "system" fn ShellExecuteW(_hwnd: SPtr, verb: Ptr, file: Ptr, params: Ptr, dir: Ptr, show: i32) -> u64 {
    let r =
        Request { verb: wide(verb), file: wide(file), params: wide(params), dir: wide(dir), show, mask: 0, class: 0 };
    run(&r)
}

/// The ANSI string at `s` as UTF-16; NULL stays NULL.
pub(crate) fn widened(s: u64) -> Result<Option<LocalBlock>, u32> {
    if s == 0 {
        return Ok(None);
    }
    let n = k::MultiByteToWideChar(0, 0, s, -1, 0, 0);
    if n <= 0 {
        return Err(k::GetLastError());
    }
    let b = LocalBlock::new(2 * n as u64).ok_or(x::ERROR_NOT_ENOUGH_MEMORY)?;
    k::MultiByteToWideChar(0, 0, s, -1, b.addr(), n);
    Ok(Some(b))
}

/// `HINSTANCE ShellExecuteA(...)`: as ShellExecuteW, the strings in the
/// ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn ShellExecuteA(_hwnd: SPtr, verb: Ptr, file: Ptr, params: Ptr, dir: Ptr, show: i32) -> u64 {
    let all = || Ok([widened(wide(verb))?, widened(wide(file))?, widened(wide(params))?, widened(wide(dir))?]);
    let strings: [Option<LocalBlock>; 4] = match all() {
        Ok(s) => s,
        Err(e) => {
            k::SetLastError(e);
            return x::inst_app(e).into();
        }
    };
    let [verb, file, params, dir] = strings.each_ref().map(|s| s.as_ref().map_or(0, LocalBlock::addr));
    run(&Request { verb, file, params, dir, show, mask: 0, class: 0 })
}

/// `BOOL ShellExecuteExW(SHELLEXECUTEINFOW *pExecInfo)` (D907, D1138): as
/// ShellExecuteW, with `lpClass` (`SEE_MASK_CLASSNAME`) and the new
/// process's handle in `hProcess` (`SEE_MASK_NOCLOSEPROCESS`). A failure is
/// FALSE with the code in `hInstApp` and `hProcess` left alone. A NULL
/// block or another `cbSize` is ERROR_ACCESS_DENIED (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ShellExecuteExW(info: Ptr) -> u32 {
    let info = wide(info);
    let e = GuestPtr::<ExecuteInfo>::new(info);
    if info == 0 || field!(e, ExecuteInfo.size).read() != EXECUTE_INFO_SIZE {
        k::SetLastError(x::ERROR_ACCESS_DENIED);
        return 0;
    }
    let r = Request {
        verb: wide(field!(e, ExecuteInfo.verb).read()),
        file: wide(field!(e, ExecuteInfo.file).read()),
        params: wide(field!(e, ExecuteInfo.parameters).read()),
        dir: wide(field!(e, ExecuteInfo.directory).read()),
        show: field!(e, ExecuteInfo.show).read(),
        mask: field!(e, ExecuteInfo.mask).read(),
        class: wide(field!(e, ExecuteInfo.class).read()),
    };
    match start(&r) {
        Ok(process) => {
            field!(e, ExecuteInfo.inst_app).write(x::STARTED as Ptr);
            if r.mask & NOCLOSEPROCESS != 0 {
                field!(e, ExecuteInfo.process).write(process as SPtr);
            } else {
                k::CloseHandle(process);
            }
            1
        }
        Err(error) => {
            field!(e, ExecuteInfo.inst_app).write(x::inst_app(error) as Ptr);
            k::SetLastError(error);
            0
        }
    }
}
