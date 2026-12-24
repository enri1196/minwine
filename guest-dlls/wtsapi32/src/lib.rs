//! Our wtsapi32.dll (M11, D858): the session notification registration
//! a target program imports, `WTSRegisterSessionNotification` and
//! `WTSUnRegisterSessionNotification`.
//!
//! A minwine process runs in one session that never changes: no other
//! session exists, no user logs on or off, locks or unlocks it, and no
//! console or remote connection comes or goes. A window registers for
//! `WM_WTSSESSION_CHANGE` and the message is never due, so it is never sent
//! (the user's call, 2026-12-13). That is the answer Windows gives a
//! session in which nothing happens, not a stub; no registration is kept,
//! because nothing would ever read it.
//!
//! The argument checks are Learn's contract where it has one: the flags
//! are `NOTIFY_FOR_THIS_SESSION` or `NOTIFY_FOR_ALL_SESSIONS`, and the
//! window is a window. Learn names no error code for either; minwine
//! answers FALSE with `ERROR_INVALID_PARAMETER` for both (inferred: no
//! native run observes them).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr;
use imports as im;
use nt_types::SPtr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const ERROR_INVALID_PARAMETER: u32 = 87;
/// `NOTIFY_FOR_THIS_SESSION` (0) and `NOTIFY_FOR_ALL_SESSIONS` (1).
const NOTIFY_FOR_ALL_SESSIONS: u32 = 1;

/// FALSE with `ERROR_INVALID_PARAMETER` (inferred, D858).
fn invalid() -> u32 {
    ptr::set_last_error(ERROR_INVALID_PARAMETER);
    0
}

/// `BOOL WTSRegisterSessionNotification(HWND hWnd, DWORD dwFlags)`: TRUE
/// for a window and either flag value, the last error untouched; the
/// session never changes, so no `WM_WTSSESSION_CHANGE` follows (D858).
#[unsafe(no_mangle)]
pub extern "system" fn WTSRegisterSessionNotification(hwnd: SPtr, flags: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if hwnd == 0 || im::IsWindow(hwnd) == 0 || flags > NOTIFY_FOR_ALL_SESSIONS {
        return invalid();
    }
    1
}

/// `BOOL WTSUnRegisterSessionNotification(HWND hWnd)`: TRUE for a window,
/// whether or not it registered (no registration is kept, D858).
#[unsafe(no_mangle)]
pub extern "system" fn WTSUnRegisterSessionNotification(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if hwnd == 0 || im::IsWindow(hwnd) == 0 {
        return invalid();
    }
    1
}
