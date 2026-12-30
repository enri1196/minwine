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
use nt_types::abi::{ProcessInformation, StartupInfoExW, StartupInfoW};
use nt_types::create_process::{
    ATTRIBUTE_ELEVATED, CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT,
};
use nt_types::file::attribute;
use nt_types::{Ptr, wide, wide_s};
use shell::execute::{self as x, Verb};
use shell::known::{PATH_UNITS, PathBuf};
use shell::lnk;
use shell::text::{QUOTE, SPACE, Text};

use crate::handle::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, HModule, Handle, Hwnd, Owned};
use crate::idl::Pidl;
use crate::imports::{self as k, LocalBlock};
use crate::link::LinkRef;
use crate::ptr::{self, GuestPtr, start_of_mut};
use crate::{reg_string, terminated, z};

nt_types::abi_struct! {
    #[layout(size = 112, x86 = 60, no_padding)]
    /// `SHELLEXECUTEINFOW`, what `ShellExecuteExW` reads (all but the
    /// window, the ID list, `hkeyClass`, the hot key and the icon) and
    /// writes: `hInstApp` and `hProcess`.
    #[repr(C)]
    pub struct ExecuteInfo {
        size: u32 = 0 | 0,
        mask: u32 = 4 | 4,
        hwnd: Hwnd = 8 | 8,
        verb: GuestPtr<u16> = 16 | 12,
        file: GuestPtr<u16> = 24 | 16,
        parameters: GuestPtr<u16> = 32 | 20,
        directory: GuestPtr<u16> = 40 | 24,
        show: i32 = 48 | 28,
        pad: [u8; nt_types::pick(4, 0)] = 52 | 32,
        inst_app: HModule = 56 | 32,
        id_list: Pidl = 64 | 36,
        class: GuestPtr<u16> = 72 | 40,
        key_class: Handle = 80 | 44,
        hot_key: u32 = 88 | 48,
        pad2: [u8; nt_types::pick(4, 0)] = 92 | 52,
        icon: Handle = 96 | 52,
        process: Handle = 104 | 56,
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

/// A `PROC_THREAD_ATTRIBUTE_LIST`, as large as
/// `InitializeProcThreadAttributeList` says.
pub enum AttributeList {}

/// A caller's string; NULL reads as an empty one.
struct Str(GuestPtr<u16>);

impl Text for Str {
    fn at(&self, i: usize) -> u16 {
        if self.0.is_null() { 0 } else { self.0.add(i).read() }
    }
}

/// What to start, as the caller gave it: a string may be NULL.
struct Request {
    verb: GuestPtr<u16>,
    file: GuestPtr<u16>,
    params: GuestPtr<u16>,
    dir: GuestPtr<u16>,
    show: i32,
    mask: u32,
    class: GuestPtr<u16>,
}

/// `SearchPathW` for the file at `name` in `path` (NULL: the standard search
/// order) with `.exe` for a missing extension.
fn search(path: GuestPtr<u16>, name: GuestPtr<u16>, out: &mut PathBuf) -> bool {
    let to = start_of_mut(&mut out.u);
    let n = k::SearchPathW(path, name, z(".exe").ptr(), PATH_UNITS as u32, to, GuestPtr::null()) as usize;
    let found = n != 0 && n < PATH_UNITS;
    out.len = if found { n } else { 0 };
    found
}

/// The full path of the program file `name`: in the directory asked for or
/// the current one, on the search path, or named under `App Paths`.
fn find(name: &mut PathBuf, dir: GuestPtr<u16>, out: &mut PathBuf) -> Result<(), u32> {
    let at = terminated(name);
    let mut here = PathBuf::new();
    let dir = if !dir.is_null() {
        dir
    } else {
        let n = k::GetCurrentDirectoryW(PATH_UNITS as u32, start_of_mut(&mut here.u)) as usize;
        here.len = n.min(PATH_UNITS - 1);
        terminated(&mut here)
    };
    if search(dir, at, out) {
        return Ok(());
    }
    let error = k::GetLastError();
    if search(GuestPtr::null(), at, out) {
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
        if [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().any(|root| reg_string(root, &mut key, "", out))
            && out.len > 0
        {
            return Ok(());
        }
    }
    Err(x::ERROR_FILE_NOT_FOUND)
}

/// Start what `r` asks for: the new process, or the error.
fn start(r: &Request) -> Result<Owned, u32> {
    let verb = x::verb(&Str(r.verb));
    if verb == Verb::Other || r.file.is_null() || x::is_url(&Str(r.file)) {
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
fn follow(path: &mut PathBuf, r: &Request) -> Result<Owned, u32> {
    let link = LinkRef::open(terminated(path)).ok_or(x::ERROR_NO_ASSOCIATION)?;
    let (target, dir) = (link.target(), link.directory());
    let mut to = PathBuf::new();
    if target.is_null() || !crate::read_wide(target, &mut to) || !x::is_program(to.units()) {
        return Err(x::ERROR_NO_ASSOCIATION);
    }
    let given = Str(r.params);
    let count = |s: &Str| s.len();
    let own = Str(link.arguments());
    let (a, b) = (count(&own), count(&given));
    let Some(block) = LocalBlock::new(2 * (a + b + 2) as u64) else { return Err(x::ERROR_NOT_ENOUGH_MEMORY) };
    let space = (a != 0 && b != 0).then_some(SPACE);
    let all = (0..a).map(|i| own.at(i)).chain(space).chain((0..b).map(|i| given.at(i))).chain([0]);
    let line = GuestPtr::<u16>::new(block.addr());
    for (i, c) in all.enumerate() {
        line.add(i).write(c);
    }
    let show = if r.show == lnk::SW_SHOWNORMAL as i32 { link.show() } else { r.show };
    let next = Request {
        file: target,
        params: if a + b == 0 { GuestPtr::null() } else { line },
        dir: if !dir.is_null() { dir } else { r.dir },
        show,
        ..*r
    };
    create(x::verb(&Str(r.verb)), &mut to, &next)
}

/// The directory a program starts in: `dir`, or the caller's current one
/// (NULL) when `dir` is no directory. `CreateProcessW` refuses such a one
/// with ERROR_DIRECTORY; the shell starts the program (D1636, inferred).
fn working_directory(dir: GuestPtr<u16>) -> GuestPtr<u16> {
    let is_directory = |a: u32| a != u32::MAX && a & attribute::DIRECTORY != 0;
    if !dir.is_null() && is_directory(k::GetFileAttributesW(dir)) { dir } else { GuestPtr::null() }
}

/// `CreateProcessW` of `"path" params`.
fn create(verb: Verb, path: &mut PathBuf, r: &Request) -> Result<Owned, u32> {
    let params = if r.params.is_null() { 0 } else { ptr::wcslen(r.params.addr()) };
    // Two quotes, a space and the NUL.
    let units = path.len + params + 4;
    let Some(block) = LocalBlock::new(2 * units as u64) else { return Err(x::ERROR_NOT_ENOUGH_MEMORY) };
    let line = GuestPtr::<u16>::new(block.addr());
    let quoted = [QUOTE].into_iter().chain(path.u[..path.len].iter().copied()).chain([QUOTE]);
    let given = (0..params).map(|i| r.params.add(i).read());
    let tail = (params != 0).then_some(SPACE).into_iter().chain(given).chain([0]);
    for (i, c) in quoted.chain(tail).enumerate() {
        line.add(i).write(c);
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
        k::InitializeProcThreadAttributeList(GuestPtr::null(), 1, 0, GuestPtr::of(&mut size));
        let Some(block) = LocalBlock::new(wide(size)) else { return Err(x::ERROR_NOT_ENOUGH_MEMORY) };
        let list = GuestPtr::<AttributeList>::new(block.addr());
        let mut yes = 1u32;
        let (value, bytes) = (GuestPtr::of(&mut yes), size_of::<u32>() as u64);
        let null = GuestPtr::null();
        if k::InitializeProcThreadAttributeList(list, 1, 0, GuestPtr::of(&mut size)) == 0
            || k::UpdateProcThreadAttribute(list, 0, ATTRIBUTE_ELEVATED, value, bytes, null, GuestPtr::null()) == 0
        {
            return Err(k::GetLastError());
        }
        si.startup_info.cb = size_of::<StartupInfoExW>() as u32;
        si.attribute_list = list.arg();
        flags |= EXTENDED_STARTUPINFO_PRESENT;
        attributes = Some(block);
    }
    let mut pi = ProcessInformation::default();
    let image = terminated(path);
    let (security, environment) = (GuestPtr::null(), GuestPtr::null());
    let (si, out) = (GuestPtr::of(&mut si), GuestPtr::of(&mut pi));
    let dir = working_directory(r.dir);
    let started = k::CreateProcessW(image, line, security, security, 0, flags, environment, dir, si, out) != 0;
    let error = k::GetLastError();
    drop(attributes);
    if !started {
        return Err(error);
    }
    drop(Owned::of_process(Handle::from_wide(wide_s(pi.thread))));
    Ok(Owned::of_process(Handle::from_wide(wide_s(pi.process))))
}

/// `ShellExecuteW`'s result: greater than 32, or the error's code with the
/// last error set.
fn run(r: &Request) -> HModule {
    match start(r) {
        Ok(_process) => HModule::from_wide(x::STARTED.into()),
        Err(e) => failed(e),
    }
}

/// `ShellExecute`'s answer for the error `e`, which is the last error now.
fn failed(e: u32) -> HModule {
    k::SetLastError(e);
    HModule::from_wide(x::inst_app(e).into())
}

/// `HINSTANCE ShellExecuteW(HWND, LPCWSTR verb, LPCWSTR file, LPCWSTR
/// parameters, LPCWSTR directory, INT show)`.
#[unsafe(no_mangle)]
pub extern "system" fn ShellExecuteW(
    _hwnd: Hwnd,
    verb: GuestPtr<u16>,
    file: GuestPtr<u16>,
    params: GuestPtr<u16>,
    dir: GuestPtr<u16>,
    show: i32,
) -> HModule {
    run(&Request { verb, file, params, dir, show, mask: 0, class: GuestPtr::null() })
}

/// A program's ANSI string as UTF-16, freed when dropped; none for a NULL.
pub(crate) struct Widened(Option<LocalBlock>);

impl Widened {
    pub(crate) fn of(s: GuestPtr<u8>) -> Result<Widened, u32> {
        if s.is_null() {
            return Ok(Widened(None));
        }
        let n = k::MultiByteToWideChar(0, 0, s, -1, GuestPtr::null(), 0);
        if n <= 0 {
            return Err(k::GetLastError());
        }
        let b = LocalBlock::new(2 * n as u64).ok_or(x::ERROR_NOT_ENOUGH_MEMORY)?;
        k::MultiByteToWideChar(0, 0, s, -1, GuestPtr::new(b.addr()), n);
        Ok(Widened(Some(b)))
    }

    /// The string; NULL stays NULL.
    pub(crate) fn ptr(&self) -> GuestPtr<u16> {
        self.0.as_ref().map_or(GuestPtr::null(), |b| GuestPtr::new(b.addr()))
    }
}

/// `HINSTANCE ShellExecuteA(...)`: as ShellExecuteW, the strings in the
/// ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn ShellExecuteA(
    hwnd: Hwnd,
    verb: GuestPtr<u8>,
    file: GuestPtr<u8>,
    params: GuestPtr<u8>,
    dir: GuestPtr<u8>,
    show: i32,
) -> HModule {
    let all = || Ok([Widened::of(verb)?, Widened::of(file)?, Widened::of(params)?, Widened::of(dir)?]);
    let strings: [Widened; 4] = match all() {
        Ok(s) => s,
        Err(e) => return failed(e),
    };
    let [verb, file, params, dir] = strings.each_ref().map(Widened::ptr);
    ShellExecuteW(hwnd, verb, file, params, dir, show)
}

/// `BOOL ShellExecuteExW(SHELLEXECUTEINFOW *pExecInfo)` (D907, D1138): as
/// ShellExecuteW, with `lpClass` (`SEE_MASK_CLASSNAME`) and the new
/// process's handle in `hProcess` (`SEE_MASK_NOCLOSEPROCESS`). A failure is
/// FALSE with the code in `hInstApp` and `hProcess` left alone. A NULL
/// block or another `cbSize` is ERROR_ACCESS_DENIED (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ShellExecuteExW(info: GuestPtr<ExecuteInfo>) -> u32 {
    if info.is_null() || field!(info, ExecuteInfo.size).read() != EXECUTE_INFO_SIZE {
        k::SetLastError(x::ERROR_ACCESS_DENIED);
        return 0;
    }
    let r = Request {
        verb: field!(info, ExecuteInfo.verb).read(),
        file: field!(info, ExecuteInfo.file).read(),
        params: field!(info, ExecuteInfo.parameters).read(),
        dir: field!(info, ExecuteInfo.directory).read(),
        show: field!(info, ExecuteInfo.show).read(),
        mask: field!(info, ExecuteInfo.mask).read(),
        class: field!(info, ExecuteInfo.class).read(),
    };
    match start(&r) {
        Ok(process) => {
            field!(info, ExecuteInfo.inst_app).write(HModule::from_wide(x::STARTED.into()));
            if r.mask & NOCLOSEPROCESS != 0 {
                // The caller's, for `CloseHandle`.
                field!(info, ExecuteInfo.process).write(process.into_raw());
            }
            1
        }
        Err(error) => {
            field!(info, ExecuteInfo.inst_app).write(HModule::from_wide(x::inst_app(error).into()));
            k::SetLastError(error);
            0
        }
    }
}
