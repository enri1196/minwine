//! `InitiateSystemShutdown*` (D1230), which setups import to restart the
//! computer: refused, as user32's `ExitWindowsEx` (D1136). minwine has no
//! system to shut down and never shuts the host down.

use guest_common::ptr;
use nt_types::{Ptr, wide};

/// What Windows answers a caller without the shutdown privilege (inferred:
/// shutdown.exe reports this error then).
const ERROR_ACCESS_DENIED: u32 = 5;

fn refused() -> u32 {
    ptr::set_last_error(ERROR_ACCESS_DENIED);
    0
}

/// `BOOL InitiateSystemShutdownW(LPWSTR lpMachineName, LPWSTR lpMessage,
/// DWORD dwTimeout, BOOL bForceAppsClosed, BOOL bRebootAfterShutdown)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitiateSystemShutdownW(
    _machine: Ptr,
    _message: Ptr,
    _timeout: u32,
    _force: u32,
    _reboot: u32,
) -> u32 {
    refused()
}

/// `BOOL InitiateSystemShutdownA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitiateSystemShutdownA(
    _machine: Ptr,
    _message: Ptr,
    _timeout: u32,
    _force: u32,
    _reboot: u32,
) -> u32 {
    refused()
}

/// `BOOL InitiateSystemShutdownExW(..., DWORD dwReason)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitiateSystemShutdownExW(
    _machine: Ptr,
    _message: Ptr,
    _timeout: u32,
    _force: u32,
    _reboot: u32,
    _reason: u32,
) -> u32 {
    refused()
}

/// `BOOL InitiateSystemShutdownExA(..., DWORD dwReason)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitiateSystemShutdownExA(
    _machine: Ptr,
    _message: Ptr,
    _timeout: u32,
    _force: u32,
    _reboot: u32,
    _reason: u32,
) -> u32 {
    refused()
}

/// `BOOL AbortSystemShutdownW(LPWSTR lpMachineName)` (D1308): the shutdown
/// privilege is asked for before whether there is a shutdown to stop (native
/// run 52106714478, an administrator who had not enabled it; D1417).
#[unsafe(no_mangle)]
pub extern "system" fn AbortSystemShutdownW(_machine: Ptr) -> u32 {
    refused()
}

/// `BOOL AbortSystemShutdownA(LPSTR lpMachineName)`.
#[unsafe(no_mangle)]
pub extern "system" fn AbortSystemShutdownA(machine: Ptr) -> u32 {
    AbortSystemShutdownW(machine)
}

/// `DWORD InitiateShutdownW(LPWSTR lpMachineName, LPWSTR lpMessage, DWORD
/// dwGracePeriod, DWORD dwShutdownFlags, DWORD dwReason)` (D1308): refused
/// too, with the error returned. Another computer is looked for first,
/// `RPC_S_SERVER_UNAVAILABLE` whatever the other arguments are (native run
/// 52106714478, D1417). A grace period to be overridden is
/// `ERROR_BAD_ARGUMENTS` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn InitiateShutdownW(machine: Ptr, _message: Ptr, grace: u32, flags: u32, _reason: u32) -> u32 {
    /// `SHUTDOWN_GRACE_OVERRIDE`.
    const GRACE_OVERRIDE: u32 = 0x20;
    const ERROR_BAD_ARGUMENTS: u32 = 160;
    const RPC_S_SERVER_UNAVAILABLE: u32 = 1722;
    if !crate::old::local(wide(machine)) {
        return RPC_S_SERVER_UNAVAILABLE;
    }
    if grace != 0 && flags & GRACE_OVERRIDE != 0 { ERROR_BAD_ARGUMENTS } else { ERROR_ACCESS_DENIED }
}

/// `DWORD InitiateShutdownA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitiateShutdownA(machine: Ptr, message: Ptr, grace: u32, flags: u32, reason: u32) -> u32 {
    match crate::old::Wide::from_ansi(wide(machine)).ok_or(8u32) {
        Ok(m) => InitiateShutdownW(nt_types::narrow(m.ptr()), message, grace, flags, reason),
        Err(_) => crate::old::store::NO_MEMORY,
    }
}
