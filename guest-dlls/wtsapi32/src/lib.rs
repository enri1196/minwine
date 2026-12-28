//! Our wtsapi32.dll (M11, D858): the session notification registration
//! a target program imports, `WTSRegisterSessionNotification` and
//! `WTSUnRegisterSessionNotification`.
//!
//! A minwine process runs in one session that never changes: no other
//! session exists, no user logs on or off, locks or unlocks it, and no
//! console or remote connection comes or goes. A window registers for
//! `WM_WTSSESSION_CHANGE` and the message is never due, so it is never sent
//! (the user's call, 2026-12-13). That is the answer Windows gives a
//! session in which nothing happens, not a stub.
//!
//! What is refused, and with which error, is Windows' (native run L1, D1442). The
//! registrations are counted, for a window has to have one to end one.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;

use alloc::vec::Vec;

use guest_common::hwnd::{self, Hwnd};
use guest_common::ptr::{self, GuestPtr};
use imports::{self as k, ProcessHeap, RwLock};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();
guest_common::explicit_allocators_only!();

/// Why a function fails (`winerror.h`).
#[derive(Clone, Copy)]
#[repr(u32)]
enum Error {
    FileNotFound = 2,
    NotEnoughMemory = 8,
    InvalidParameter = 87,
    WindowOfOtherThread = 1408,
}

/// TRUE, or FALSE with the last error.
fn answer(r: Result<(), Error>) -> u32 {
    match r {
        Ok(()) => 1,
        Err(e) => {
            ptr::set_last_error(e as u32);
            0
        }
    }
}

/// `NOTIFY_FOR_THIS_SESSION` (0) and `NOTIFY_FOR_ALL_SESSIONS` (1).
const NOTIFY_FOR_ALL_SESSIONS: u32 = 1;

/// The registered windows of this process, each as often as it is registered.
///
/// While it is held, `owner` is called, a query that the runtime answers at once. No call that waits for another
/// thread, sends a message or loads a DLL belongs there.
static REGISTERED: RwLock<Option<Vec<Hwnd, ProcessHeap>>> = RwLock::new(None);

/// The process whose window `hwnd` is, if it is one.
fn owner(hwnd: Hwnd) -> Option<u32> {
    let mut process = 0;
    (k::GetWindowThreadProcessId(hwnd, GuestPtr::of(&mut process)) != 0).then_some(process)
}

/// Only a window of this process may be registered.
fn check(hwnd: Hwnd) -> Result<(), Error> {
    match owner(hwnd) {
        // The desktop's window is one of no process here.
        None if k::IsWindow(hwnd) != 0 => Err(Error::WindowOfOtherThread),
        None => Err(Error::InvalidParameter),
        Some(process) if process != k::GetCurrentProcessId() => Err(Error::WindowOfOtherThread),
        Some(_) => Ok(()),
    }
}

fn register(hwnd: Hwnd, flags: u32) -> Result<(), Error> {
    if flags > NOTIFY_FOR_ALL_SESSIONS {
        return Err(Error::InvalidParameter);
    }
    check(hwnd)?;
    let mut registered = REGISTERED.write();
    let windows = registered.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
    // Those that are gone, whose handles may be given again.
    windows.retain(|&w| owner(w).is_some());
    windows.try_reserve(1).map_err(|_| Error::NotEnoughMemory)?;
    windows.push(hwnd);
    Ok(())
}

fn unregister(hwnd: Hwnd) -> Result<(), Error> {
    check(hwnd)?;
    let mut registered = REGISTERED.write();
    let windows = registered.as_mut().ok_or(Error::FileNotFound)?;
    let i = windows.iter().position(|&w| w == hwnd).ok_or(Error::FileNotFound)?;
    windows.swap_remove(i);
    Ok(())
}

/// `BOOL WTSRegisterSessionNotification(HWND hWnd, DWORD dwFlags)`: TRUE
/// for a window of this process and either flag value; the session never
/// changes, so no `WM_WTSSESSION_CHANGE` follows (D858).
#[unsafe(no_mangle)]
pub extern "system" fn WTSRegisterSessionNotification(hwnd: Hwnd, flags: u32) -> u32 {
    answer(register(hwnd, flags))
}

/// `BOOL WTSUnRegisterSessionNotification(HWND hWnd)`: TRUE as often as the
/// window was registered, then `ERROR_FILE_NOT_FOUND`.
#[unsafe(no_mangle)]
pub extern "system" fn WTSUnRegisterSessionNotification(hwnd: Hwnd) -> u32 {
    answer(unregister(hwnd))
}
