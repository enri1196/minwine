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
//!    `HKLM\SOFTWARE\WOW6432Node\Valve\Steam`, and `SteamPath` and `SteamExe`
//!    of `HKCU\Software\Valve\Steam` (D1028). Without a client it writes
//!    nothing, and the game finds no Steam, as on Windows.
//! 3. While the client runs, it also holds what a game may look for to see
//!    a running client (D900): the named events `Steam3Master_SharedMemLock`
//!    and `Global\Valve_SteamIPC_Class`, a hidden window of class
//!    `vguiPopupWindow` titled "Steam" with its own message thread, and
//!    `HKCU\Software\Valve\Steam\Apps\<SteamAppId>` with `Installed` and
//!    `Running` 1 and `Updating` 0.
//!    The oldest games also get the client's folder in front of `PATH`, where
//!    they look for Valve's `Steam.dll` (D1184).
//! 4. It starts the rest of its command line as its child, with its own
//!    environment, current directory and console, waits for it, clears
//!    `pid` and the app's `Running`, and exits with the game's exit code.
//!
//! The command-line rule lives in `steam_abi::helper`, where the host tests
//! it.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr::GuestPtr;
use guest_common::{log, ptr};
use nt_types::abi::{Msg, ProcessInformation, StartupInfoW, WndClassExW};
use nt_types::{NtStatus, RawCall, Sysno};
use steam_abi::{BLOCK_SIZE, BLOCK_SLOTS, CLIENT_DIR, CLIENT_DLL_32, EXTENSION_ID, HELPER_EXE, helper, op};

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
const WS_POPUP: u32 = 0x8000_0000;
/// How long the game's start waits for the client's window (D900).
const WINDOW_WAIT_MS: u32 = 5000;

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
    // D900: only with a client, so that without one the game still finds no
    // Steam, as on Windows.
    let app = if active.is_some() {
        presence();
        app_id().and_then(|id| {
            if helper::has_client_on_path(id) {
                client_on_path();
            }
            app_running(id)
        })
    } else {
        None
    };
    let code = launch(&mut cmd, start);
    if let Some(key) = app {
        set_dword(key, helper::RUNNING, 0);
        imports::RegCloseKey(key);
    }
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

    /// The same path as the Windows client writes it (D1028).
    fn client_spelling(mut self) -> Wide {
        for u in &mut self.u[..self.n] {
            *u = helper::client_path_unit(*u);
        }
        self
    }

    /// Its size in bytes with the NUL, as `RegSetValueExW` takes a string.
    fn size(&self) -> u32 {
        (2 * (self.n + 1)) as u32
    }
}

/// Create (or open) the key named by `sub`'s parts, under `root`, for
/// setting values.
fn create_key(root: u64, sub: &[&str], options: u32) -> Option<u64> {
    let mut name = Wide::new(sub);
    let mut key = 0u64;
    let r = imports::RegCreateKeyExW(root, name.addr(), 0, 0, options, KEY_SET_VALUE, 0, ptr::addr_of(&mut key), 0);
    if r != 0 {
        let mut b = [0; 10];
        let path = sub.first().copied().unwrap_or("");
        log::log(&[b"steam.exe: cannot create the key ", path.as_bytes(), b"..., error ", hex(r, &mut b)]);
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
    if let Some(install) = create_key(HKEY_LOCAL_MACHINE, &[helper::INSTALL_KEY], REG_OPTION_NON_VOLATILE) {
        set_string(install, helper::INSTALL_PATH, &mut Wide::new(&[CLIENT_DIR]));
        imports::RegCloseKey(install);
    }
    // The client's own key first, stable, so that the volatile one below it
    // does not make it volatile too (D900's `Apps` key needs a stable parent).
    if let Some(steam) = create_key(HKEY_CURRENT_USER, &[helper::STEAM_KEY], REG_OPTION_NON_VOLATILE) {
        // D1028: the client's folder and steam.exe, as the client spells them.
        set_string(steam, helper::STEAM_PATH, &mut Wide::new(&[CLIENT_DIR]).client_spelling());
        set_string(steam, helper::STEAM_EXE, &mut Wide::new(&[CLIENT_DIR, "\\", HELPER_EXE]).client_spelling());
        imports::RegCloseKey(steam);
    }
    let key = create_key(HKEY_CURRENT_USER, &[helper::ACTIVE_PROCESS_KEY], REG_OPTION_VOLATILE)?;
    set_string(key, helper::CLIENT_DLL_64, &mut path);
    set_string(key, helper::CLIENT_DLL_32, &mut Wide::new(&[CLIENT_DIR, "\\", CLIENT_DLL_32]));
    set_dword(key, helper::PID, imports::GetCurrentProcessId());
    Some(key)
}

/// Step 3, the events and the window (D900). The events' handles stay open
/// until this program exits, and the window lives on its own thread; the
/// game starts once the window exists or could not be made.
fn presence() {
    for name in helper::EVENTS {
        let mut n = Wide::new(&[name]);
        if imports::CreateEventW(0, 0, 0, n.addr()) == 0 {
            let mut b = [0; 10];
            log::log(&[
                b"steam.exe: cannot create the event ",
                name.as_bytes(),
                b", error ",
                hex(imports::GetLastError(), &mut b),
            ]);
        }
    }
    let ready = imports::CreateEventW(0, 1, 0, 0);
    let thread = imports::CreateThread(0, 0, window_thread as *const () as u64, ready, 0, 0);
    if thread == 0 {
        let mut b = [0; 10];
        log::log(&[b"steam.exe: cannot start the window's thread, error ", hex(imports::GetLastError(), &mut b)]);
    } else {
        imports::CloseHandle(thread);
        if ready != 0 && imports::WaitForSingleObject(ready, WINDOW_WAIT_MS) != WAIT_OBJECT_0 {
            log::log(&[b"steam.exe: the client's window was not made in time; the game starts anyway"]);
        }
    }
    // The thread may still set it after a timeout: the handle stays open.
}

/// The window's thread: a hidden popup of the client's class, then its
/// messages until the process ends.
extern "system" fn window_thread(ready: u64) -> u32 {
    let mut class = Wide::new(&[helper::WINDOW_CLASS]);
    let mut title = Wide::new(&[helper::WINDOW_TITLE]);
    let mut wc = WndClassExW {
        cb_size: size_of::<WndClassExW>() as u32,
        wnd_proc: window_proc as *const () as u64,
        class_name: class.addr(),
        ..WndClassExW::default()
    };
    let hwnd = if imports::RegisterClassExW(ptr::addr_of(&mut wc)) == 0 {
        0
    } else {
        imports::CreateWindowExW(0, class.addr(), title.addr(), WS_POPUP, 40, 40, 400, 300, 0, 0, 0, 0)
    };
    if hwnd == 0 {
        let mut b = [0; 10];
        log::log(&[b"steam.exe: cannot make the client's window, error ", hex(imports::GetLastError(), &mut b)]);
    }
    if ready != 0 {
        imports::SetEvent(ready);
    }
    if hwnd == 0 {
        return 0;
    }
    let mut msg = Msg::default();
    while imports::GetMessageW(ptr::addr_of(&mut msg), 0, 0, 0) > 0 {
        imports::TranslateMessage(ptr::addr_of(&mut msg));
        imports::DispatchMessageW(ptr::addr_of(&mut msg));
    }
    0
}

extern "system" fn window_proc(hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64 {
    imports::DefWindowProcW(hwnd, msg, wp, lp)
}

/// The game's app id, or `None` when `SteamAppId` names no app.
fn app_id() -> Option<u32> {
    let mut name = Wide::new(&["SteamAppId"]);
    let mut value = [0u16; 16];
    let n = imports::GetEnvironmentVariableW(name.addr(), ptr::addr_of(&mut value), value.len() as u32) as usize;
    if n == 0 || n >= value.len() {
        return None;
    }
    let mut ascii = [0u8; 16];
    for (a, &u) in ascii.iter_mut().zip(&value[..n]) {
        *a = u8::try_from(u).unwrap_or(b'?');
    }
    steam_abi::parse_app_id(&ascii[..n])
}

/// The client's folder in front of this program's `PATH`, which the game gets
/// (D1184). Without a `PATH`, or with one too long for that, it stays as it is.
fn client_on_path() {
    let mut name = Wide::new(&["PATH"]);
    let mut value = [0u16; MAX_COMMAND_LINE];
    let front = Wide::new(&[CLIENT_DIR, ";"]);
    value[..front.n].copy_from_slice(&front.u[..front.n]);
    let rest = ptr::addr_of(&mut value) + 2 * front.n as u64;
    let room = value.len() - front.n;
    let n = imports::GetEnvironmentVariableW(name.addr(), rest, room as u32) as usize;
    if n == 0 || n >= room {
        log::log(&[b"steam.exe: no PATH to put the client's folder in front of (D1184)"]);
        return;
    }
    imports::SetEnvironmentVariableW(name.addr(), ptr::addr_of(&mut value));
}

/// Step 3, the `Apps` key of game `id` (D900): the open key with `Running` set,
/// or `None` when the key cannot be made.
fn app_running(id: u32) -> Option<u64> {
    let mut digits = [0u8; 10];
    let key = create_key(
        HKEY_CURRENT_USER,
        &[helper::APPS_KEY, "\\", helper::decimal(id, &mut digits)],
        REG_OPTION_NON_VOLATILE,
    )?;
    set_dword(key, helper::INSTALLED, 1);
    set_dword(key, helper::RUNNING, 1);
    set_dword(key, helper::UPDATING, 0);
    Some(key)
}

/// Step 4: run `cmd[start..]` and wait; its exit code.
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
