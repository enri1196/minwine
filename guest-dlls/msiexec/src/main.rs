//! minwine's `msiexec.exe` (M11, installer slice 3d, D927).
//!
//! It installs and removes products through msi.dll, as Windows' msiexec
//! does: `/i` and `/x` of a package or a product code, with the UI and log
//! options and `PROPERTY=VALUE` pairs. `msi_engine::msiexec` parses the
//! command line, where the host tests it. The exit code is the install's
//! Windows error code; a command line msiexec does not take is
//! `ERROR_INVALID_COMMAND_LINE`, and a package that is not there
//! `ERROR_INSTALL_PACKAGE_OPEN_FAILED` (run 49606840429). The other
//! documented actions (administrative installs, advertising, patches,
//! repairs by `/f`) are `ERROR_CALL_NOT_IMPLEMENTED`, with a log line.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

mod imports;

use guest_common::log;
use guest_common::ptr::{self, GuestPtr};
use msi_engine::msiexec::{self, Action, Bad, Target};
use msi_engine::text::Fixed;

/// The longest command line Windows passes, in UTF-16 units.
const MAX_COMMAND_LINE: usize = 32_768;
/// Room for that line in UTF-8.
const MAX_UTF8: usize = MAX_COMMAND_LINE * 3;

const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const ERROR_INSTALL_PACKAGE_OPEN_FAILED: u32 = 1619;
const ERROR_INVALID_COMMAND_LINE: u32 = 1639;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const INSTALLSTATE_ABSENT: i32 = 2;
const INSTALLSTATE_DEFAULT: i32 = 5;
/// `INSTALLLOGMODE_VERBOSE`, what `/l*v` asks for.
const INSTALLLOGMODE_VERBOSE: u32 = 0x1000;

/// The program's entry: never returns.
#[unsafe(no_mangle)]
pub extern "system" fn mainCRTStartup() -> u32 {
    let code = run();
    imports::ExitProcess(code);
    code
}

fn run() -> u32 {
    let mut utf8 = [0u8; MAX_UTF8];
    let n = command_line(&mut utf8);
    let line = core::str::from_utf8(&utf8[..n]).unwrap_or("");
    // msi.dll's own option: run a DLL custom action of this width for the
    // process at the other end of two inherited pipes (D1151).
    if let Some((read, write)) = custom_action(after_program_name(line)) {
        return imports::minwine_custom_action(read, write);
    }
    let command = match msiexec::parse(after_program_name(line)) {
        Ok(c) => c,
        Err(Bad::Invalid) => {
            log::log(&[b"msiexec: not a command line msiexec takes"]);
            return ERROR_INVALID_COMMAND_LINE;
        }
        Err(Bad::Unsupported(option)) => {
            log::log(&[b"msiexec: option /", option.as_bytes(), b" is not done by minwine (D927)"]);
            return ERROR_CALL_NOT_IMPLEMENTED;
        }
    };
    imports::MsiSetInternalUI(command.ui.level(), 0);
    let mut wide = [0u16; MAX_COMMAND_LINE];
    if let Some(file) = command.log {
        let mut path: Fixed<MAX_COMMAND_LINE> = Fixed::default();
        file.write(&mut path);
        if wide_z(path.get().unwrap_or(""), &mut wide) {
            imports::MsiEnableLogW(INSTALLLOGMODE_VERBOSE, wide.as_ptr() as u64, 0);
        }
    }
    // The properties, after REMOVE=ALL for /x of a package.
    let mut properties: Fixed<MAX_UTF8> = Fixed::default();
    let by_package = matches!(command.target, Target::Package(_));
    if command.action == Action::Uninstall && by_package {
        msi_engine::Sink::push_str(&mut properties, "REMOVE=ALL");
    }
    for p in command.properties() {
        if properties.get().is_some_and(|s| !s.is_empty()) {
            msi_engine::Sink::push_str(&mut properties, " ");
        }
        msi_engine::Sink::push_str(&mut properties, p);
    }
    let mut props = [0u16; MAX_COMMAND_LINE];
    if !wide_z(properties.get().unwrap_or(""), &mut props) {
        return ERROR_INVALID_COMMAND_LINE;
    }
    match command.target {
        Target::Package(value) => {
            let mut path: Fixed<MAX_COMMAND_LINE> = Fixed::default();
            value.write(&mut path);
            if !wide_z(path.get().unwrap_or(""), &mut wide) {
                return ERROR_INVALID_COMMAND_LINE;
            }
            if imports::GetFileAttributesW(wide.as_ptr() as u64) == INVALID_FILE_ATTRIBUTES {
                return ERROR_INSTALL_PACKAGE_OPEN_FAILED;
            }
            imports::MsiInstallProductW(wide.as_ptr() as u64, props.as_ptr() as u64)
        }
        Target::Product(code) => {
            if !wide_z(code, &mut wide) {
                return ERROR_INVALID_COMMAND_LINE;
            }
            let state = if command.action == Action::Uninstall { INSTALLSTATE_ABSENT } else { INSTALLSTATE_DEFAULT };
            imports::MsiConfigureProductExW(wide.as_ptr() as u64, 0, state, props.as_ptr() as u64)
        }
    }
}

/// The two handles of `/MinwineCustomAction <read> <write>`.
fn custom_action(arguments: &str) -> Option<(u64, u64)> {
    let (read, write) = arguments.strip_prefix("/MinwineCustomAction ")?.trim().split_once(' ')?;
    Some((read.parse().ok()?, write.parse().ok()?))
}

/// The process's command line, in UTF-8, into `out`: its length.
fn command_line(out: &mut [u8; MAX_UTF8]) -> usize {
    let p = imports::GetCommandLineW();
    if p == 0 {
        return 0;
    }
    let line = ptr::wide_str(GuestPtr::new(p));
    let units = (0..line.len().min(MAX_COMMAND_LINE)).map(|i| line.ptr().add(i).read());
    let mut n = 0;
    for c in char::decode_utf16(units) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        n += c.encode_utf8(&mut out[n..]).len();
    }
    n
}

/// The command line after the program's name (`CommandLineToArgvW`'s rule
/// for the first argument: quoted to the next quotation mark, or up to a
/// blank).
fn after_program_name(line: &str) -> &str {
    let rest = match line.strip_prefix('"') {
        Some(quoted) => quoted.find('"').map_or("", |i| &quoted[i + 1..]),
        None => line.find([' ', '\t']).map_or("", |i| &line[i..]),
    };
    rest.trim_start_matches([' ', '\t'])
}

/// `s` as NUL-terminated UTF-16 in `out`; false if it does not fit.
fn wide_z(s: &str, out: &mut [u16]) -> bool {
    let mut n = 0;
    for u in s.encode_utf16() {
        if n + 1 >= out.len() {
            return false;
        }
        out[n] = u;
        n += 1;
    }
    out[n] = 0;
    true
}
