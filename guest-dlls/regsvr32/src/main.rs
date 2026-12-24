//! minwine's `regsvr32.exe` (M11, D1121).
//!
//! It loads the DLL on its command line and calls the DLL's
//! `DllRegisterServer` or, with `/u`, `DllUnregisterServer`, and with `/i`
//! its `DllInstall`. `shell::regsvr` reads the command line, where the host
//! tests it. A result is shown in a message box unless `/s` says not to
//! (the texts are minwine's). A DLL of the other width is handed to the
//! regsvr32 of the other system folder, as Windows' does, and its exit code
//! is this one's.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

mod imports;

use core::ffi::CStr;

use guest_common::ptr::{self, GuestPtr, addr_of};
use imports::{self as k, LocalBlock};
use nt_types::abi::{ProcessInformation, StartupInfoW};
use nt_types::wide_s;
use shell::argv;
use shell::regsvr::{self as r, Command};
use shell::text::Text;

const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 8;
const ERROR_BAD_EXE_FORMAT: u32 = 193;
const INFINITE: u32 = u32::MAX;
const MB_ICONINFORMATION: u32 = 0x40;
const MB_ICONERROR: u32 = 0x10;
/// The regsvr32 of the other width, below the Windows folder.
#[cfg(target_pointer_width = "64")]
const OTHER: &str = "\\SysWOW64\\regsvr32.exe";
#[cfg(target_pointer_width = "32")]
const OTHER: &str = "\\Sysnative\\regsvr32.exe";

/// The program's entry: never returns.
#[unsafe(no_mangle)]
pub extern "system" fn mainCRTStartup() -> u32 {
    let code = run();
    k::ExitProcess(code);
    code
}

/// The NUL-terminated string at an address.
#[derive(Clone, Copy)]
struct Str(u64);

impl Text for Str {
    fn at(&self, i: usize) -> u16 {
        GuestPtr::<u16>::new(self.0).add(i).read()
    }
}

/// The arguments one after the other, each with a NUL, in a block with room
/// for them.
struct Args {
    at: GuestPtr<u16>,
    n: usize,
    count: usize,
}

impl argv::Sink for Args {
    fn unit(&mut self, c: u16) {
        self.at.add(self.n).write(c);
        self.n += 1;
    }

    fn end(&mut self) {
        self.unit(0);
        self.count += 1;
    }
}

fn run() -> u32 {
    let line = Str(k::GetCommandLineW());
    let len = line.len();
    // An argument's NUL takes the place of the blank after it.
    let Some(block) = LocalBlock::new(2 * (len as u64 + 2)) else { return r::FAIL_ARGS };
    let mut args = Args { at: GuestPtr::new(block.addr()), n: 0, count: 0 };
    argv::split(|i| line.at(i), &mut args);
    let arg = |i: usize| {
        let mut at = block.addr();
        for _ in 0..=i {
            at += 2 * (Str(at).len() as u64 + 1);
        }
        Str(at)
    };
    let Some(c) = r::parse(args.count.saturating_sub(1), arg) else {
        let count = args.count.saturating_sub(1);
        let silent = (0..count).any(|i| r::is_silent(&arg(i)));
        report(silent, &["regsvr32 [/u] [/s] [/n] [/i[:cmdline]] dllname"], None);
        return r::FAIL_ARGS;
    };
    let dll = arg(c.dll);
    if k::OleInitialize(0) >> 31 != 0 {
        report(c.silent, &["OleInitialize failed."], None);
        return r::FAIL_OLE;
    }
    let code = register(&c, dll, c.install.map(|(i, skip)| arg(i).0 + 2 * skip as u64));
    k::OleUninitialize();
    code
}

fn register(c: &Command, dll: Str, install: Option<u64>) -> u32 {
    let module = k::LoadLibraryExW(dll.0, 0, LOAD_WITH_ALTERED_SEARCH_PATH);
    if module == 0 {
        let e = k::GetLastError();
        if let Some(code) = (e == ERROR_BAD_EXE_FORMAT).then(hand_over).flatten() {
            return code;
        }
        report(c.silent, &["The module \"", "\" could not be loaded."], Some(dll));
        return r::FAIL_LOAD;
    }
    let server = if c.unregister { c"DllUnregisterServer" } else { c"DllRegisterServer" };
    // Unregistering goes the other way round.
    let steps = [(!c.no_register).then_some((server, None)), install.map(|line| (c"DllInstall", Some(line)))];
    let [a, b] = steps;
    for (name, line) in if c.unregister { [b, a] } else { [a, b] }.into_iter().flatten() {
        let code = call(c, module, dll, name, line);
        if code != 0 {
            return code;
        }
    }
    report_ok(c, dll);
    0
}

/// Call the DLL's function `name`, `DllInstall(BOOL, LPCWSTR line)` or one
/// without arguments.
fn call(c: &Command, module: u64, dll: Str, name: &CStr, line: Option<u64>) -> u32 {
    let f = k::GetProcAddress(module, name.as_ptr() as u64);
    if f == 0 {
        report(c.silent, &["The module \"", "\" has no such entry point: ", name.to_str().unwrap_or("")], Some(dll));
        return r::FAIL_ENTRY;
    }
    let result = match line {
        Some(line) => ptr::call2(f, u64::from(!c.unregister), line),
        None => ptr::call0(f),
    } as u32;
    if result >> 31 != 0 {
        report(c.silent, &["\"", "\" failed in ", name.to_str().unwrap_or("")], Some(dll));
        return r::FAIL_REG;
    }
    0
}

/// Run the other width's regsvr32 with this command line: its exit code,
/// `None` if it did not start.
fn hand_over() -> Option<u32> {
    let mut path = [0u16; 300];
    let n = k::GetWindowsDirectoryW(addr_of(&mut path), 260) as usize;
    if n == 0 || n >= 260 {
        return None;
    }
    path[n..].iter_mut().zip(OTHER.encode_utf16()).for_each(|(to, c)| *to = c);
    let given = Str(k::GetCommandLineW());
    let len = given.len() as u64 + 1;
    let line = LocalBlock::new(2 * len)?;
    ptr::copy(line.addr(), given.0, 2 * len);
    let mut si = StartupInfoW { cb: size_of::<StartupInfoW>() as u32, ..StartupInfoW::default() };
    let mut pi = ProcessInformation::default();
    let (app, si, info) = (addr_of(&mut path), addr_of(&mut si), addr_of(&mut pi));
    if k::CreateProcessW(app, line.addr(), 0, 0, 0, 0, 0, 0, si, info) == 0 {
        return None;
    }
    let mut code = r::FAIL_LOAD;
    k::WaitForSingleObject(wide_s(pi.process), INFINITE);
    k::GetExitCodeProcess(wide_s(pi.process), addr_of(&mut code));
    Some(code)
}

fn report_ok(c: &Command, dll: Str) {
    let what = if c.unregister { " was unregistered." } else { " was registered." };
    show(c.silent, &["", what], Some(dll), MB_ICONINFORMATION);
}

fn report(silent: bool, parts: &[&str], dll: Option<Str>) {
    show(silent, parts, dll, MB_ICONERROR);
}

/// A message box of `parts`, the DLL's name after the first.
fn show(silent: bool, parts: &[&str], dll: Option<Str>, icon: u32) {
    if silent {
        return;
    }
    let mut text = [0u16; 512];
    let name = |i: usize| dll.filter(|_| i == 0).into_iter().flat_map(|d| (0..d.len()).map(move |i| d.at(i)));
    let all = parts.iter().enumerate().flat_map(|(i, p)| p.encode_utf16().chain(name(i)));
    text[..511].iter_mut().zip(all).for_each(|(to, c)| *to = c);
    let mut caption = [0u16; 9];
    caption.iter_mut().zip("RegSvr32".encode_utf16()).for_each(|(to, c)| *to = c);
    k::MessageBoxW(0, addr_of(&mut text), addr_of(&mut caption), icon);
}
