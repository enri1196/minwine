//! minwine's `steam.exe` (M11, D837).
//!
//! Under `--steam` the CLI runs this program, installed as
//! `C:\Program Files (x86)\Steam\steam.exe`, with the game and its
//! arguments after its own name. It plays the part Proton gives its own
//! `steam.exe`: the Windows client is not there, so this program records the
//! user's Linux Steam client where a game's `steam_api64.dll` looks for the
//! Windows one, then runs the game.
//!
//! 1. It asks the host through the Steam extension (`MinwineExtension`,
//!    [`op::CLIENT`]) whether the Linux client runs, and the client DLL's
//!    Windows path.
//! 2. When it runs, it writes `HKCU\Software\Valve\Steam\ActiveProcess`
//!    (volatile): `pid` (its own process id: it lives as long as the game),
//!    `SteamClientDll64` and `SteamClientDll`; and `InstallPath` of
//!    `HKLM\SOFTWARE\WOW6432Node\Valve\Steam`. Without a client it writes
//!    nothing, and the game finds no Steam, as on Windows.
//! 3. It starts the rest of its command line as its child, with its own
//!    environment, current directory and console, waits for it, clears
//!    `pid`, and exits with the game's exit code.
//!
//! The command-line rule lives in `steam_abi::helper`, where the host tests
//! it.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr::GuestPtr;
use guest_common::{log, ptr};
use nt_types::abi::{ProcessInformation, StartupInfoW};
use nt_types::{NtStatus, RawCall, Sysno};
use steam_abi::{BLOCK_SIZE, BLOCK_SLOTS, CLIENT_DIR, CLIENT_DLL_32, EXTENSION_ID, helper, op};

/// The longest command line Windows passes (`UNICODE_STRING` units), and
/// the longest string this program writes.
const MAX_COMMAND_LINE: usize = 32_768;
const MAX_TEXT: usize = 260;

const HKEY_CURRENT_USER: u64 = 0xFFFF_FFFF_8000_0001;
const HKEY_LOCAL_MACHINE: u64 = 0xFFFF_FFFF_8000_0002;
const REG_OPTION_NON_VOLATILE: u32 = 0;
const REG_OPTION_VOLATILE: u32 = 1;
const KEY_SET_VALUE: u32 = 0x2;
const REG_SZ: u32 = 1;
const REG_DWORD: u32 = 4;
const INFINITE: u32 = u32::MAX;
const WAIT_OBJECT_0: u32 = 0;

/// The program's entry: never returns.
#[unsafe(no_mangle)]
pub extern "system" fn mainCRTStartup() -> u32 {
    let code = run();
    imports::ExitProcess(code);
    code
}

fn run() -> u32 {
    let mut cmd = [0u16; MAX_COMMAND_LINE];
    let n = command_line(&mut cmd);
    let start = helper::child_command_line(&cmd[..n]);
    if start == n {
        log::log(&[b"steam.exe: no program to run after its name"]);
        return helper::EXIT_FAILED;
    }
    let active = publish();
    let code = launch(&mut cmd, start);
    if let Some(key) = active {
        set_dword(key, helper::PID, 0);
        imports::RegCloseKey(key);
    }
    code
}

/// The process's command line into `out`, NUL-terminated: its length.
fn command_line(out: &mut [u16; MAX_COMMAND_LINE]) -> usize {
    let p = imports::GetCommandLineW();
    let mut n = 0;
    if p != 0 {
        let line = ptr::wide_str(GuestPtr::new(p));
        n = line.len().min(MAX_COMMAND_LINE - 1);
        for (i, u) in out[..n].iter_mut().enumerate() {
            *u = line.ptr().add(i).read();
        }
    }
    out[n] = 0;
    n
}

/// One call of the Steam extension: operation `operation` with `args`.
fn call(operation: u64, args: &[u64]) -> Result<u64, NtStatus> {
    let mut block = [0u64; BLOCK_SLOTS];
    block[..args.len()].copy_from_slice(args);
    let mut result = 0u64;
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineExtension,
        &[u64::from(EXTENSION_ID), operation, ptr::addr_of(&mut block), BLOCK_SIZE as u64, ptr::addr_of(&mut result)],
    ));
    if status == NtStatus::SUCCESS { Ok(result) } else { Err(status) }
}

/// Hex digits of `v`, for log lines.
fn hex(v: u32, out: &mut [u8; 10]) -> &[u8] {
    out[0] = b'0';
    out[1] = b'x';
    for i in 0..8 {
        let d = ((v >> (28 - 4 * i)) & 0xf) as u8;
        out[2 + i] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
    }
    &out[..]
}

/// A NUL-terminated UTF-16 string of ASCII text, built in place.
struct Wide {
    u: [u16; MAX_TEXT],
    n: usize,
}

impl Wide {
    fn new(parts: &[&str]) -> Wide {
        let mut w = Wide { u: [0; MAX_TEXT], n: 0 };
        for b in parts.iter().flat_map(|p| p.bytes()) {
            if w.n < MAX_TEXT - 1 {
                w.u[w.n] = u16::from(b);
                w.n += 1;
            }
        }
        w
    }

    fn addr(&mut self) -> u64 {
        ptr::addr_of(&mut self.u)
    }

    /// Its size in bytes with the NUL, as `RegSetValueExW` takes a string.
    fn size(&self) -> u32 {
        (2 * (self.n + 1)) as u32
    }
}

/// Create (or open) `sub` of `root` for setting values.
fn create_key(root: u64, sub: &str, options: u32) -> Option<u64> {
    let mut name = Wide::new(&[sub]);
    let mut key = 0u64;
    let r = imports::RegCreateKeyExW(root, name.addr(), 0, 0, options, KEY_SET_VALUE, 0, ptr::addr_of(&mut key), 0);
    if r != 0 {
        let mut b = [0; 10];
        log::log(&[b"steam.exe: cannot create the key ", sub.as_bytes(), b", error ", hex(r, &mut b)]);
        return None;
    }
    Some(key)
}

fn set_string(key: u64, name: &str, value: &mut Wide) {
    let mut n = Wide::new(&[name]);
    let size = value.size();
    imports::RegSetValueExW(key, n.addr(), 0, REG_SZ, value.addr(), size);
}

fn set_dword(key: u64, name: &str, mut value: u32) {
    let mut n = Wide::new(&[name]);
    imports::RegSetValueExW(key, n.addr(), 0, REG_DWORD, ptr::addr_of(&mut value), 4);
}

/// Steps 1 and 2: the open `ActiveProcess` key when the client runs and the
/// values were written.
fn publish() -> Option<u64> {
    let mut path = Wide::new(&[]);
    match call(op::CLIENT, &[path.addr(), MAX_TEXT as u64]) {
        Ok(1) => {}
        Ok(_) => {
            log::log(&[b"steam.exe: the Linux Steam client is not running; the game starts without Steam"]);
            return None;
        }
        Err(s) => {
            let mut b = [0; 10];
            log::log(&[b"steam.exe: the host has no Steam extension, status ", hex(s.to_raw(), &mut b)]);
            return None;
        }
    }
    path.n = path.u.iter().position(|&u| u == 0).unwrap_or(MAX_TEXT - 1);
    if let Some(install) = create_key(HKEY_LOCAL_MACHINE, helper::INSTALL_KEY, REG_OPTION_NON_VOLATILE) {
        set_string(install, helper::INSTALL_PATH, &mut Wide::new(&[CLIENT_DIR]));
        imports::RegCloseKey(install);
    }
    let key = create_key(HKEY_CURRENT_USER, helper::ACTIVE_PROCESS_KEY, REG_OPTION_VOLATILE)?;
    set_string(key, helper::CLIENT_DLL_64, &mut path);
    set_string(key, helper::CLIENT_DLL_32, &mut Wide::new(&[CLIENT_DIR, "\\", CLIENT_DLL_32]));
    set_dword(key, helper::PID, imports::GetCurrentProcessId());
    Some(key)
}

/// Step 3: run `cmd[start..]` and wait; its exit code.
fn launch(cmd: &mut [u16; MAX_COMMAND_LINE], start: usize) -> u32 {
    let mut startup = StartupInfoW { cb: size_of::<StartupInfoW>() as u32, ..StartupInfoW::default() };
    let mut info = ProcessInformation::default();
    // No handle inheritance: the game gets copies of this program's
    // standard handles and shares its console (D328's rule without
    // `bInheritHandles`).
    let line = ptr::addr_of(cmd) + 2 * start as u64;
    let ok = imports::CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, ptr::addr_of(&mut startup), ptr::addr_of(&mut info));
    if ok == 0 {
        let mut b = [0; 10];
        log::log(&[b"steam.exe: the game could not be started, error ", hex(imports::GetLastError(), &mut b)]);
        return helper::EXIT_FAILED;
    }
    let (process, thread) = (info.process, info.thread);
    imports::CloseHandle(thread);
    let mut code = helper::EXIT_FAILED;
    if imports::WaitForSingleObject(process, INFINITE) != WAIT_OBJECT_0
        || imports::GetExitCodeProcess(process, ptr::addr_of(&mut code)) == 0
    {
        log::log(&[b"steam.exe: the game's exit code is unknown"]);
        code = helper::EXIT_FAILED;
    }
    imports::CloseHandle(process);
    code
}
