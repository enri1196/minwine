//! `InitiateSystemShutdown*` (D1230), which setups import to restart the
//! computer: refused, as user32's `ExitWindowsEx` (D1136). minwine has no
//! system to shut down and never shuts the host down.

use guest_common::ptr;
use nt_types::Ptr;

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

/// `BOOL AbortSystemShutdownW(LPWSTR lpMachineName)` (D1308): no shutdown was
/// ever started, `ERROR_NO_SHUTDOWN_IN_PROGRESS` (its text; Learn names no
/// error).
#[unsafe(no_mangle)]
pub extern "system" fn AbortSystemShutdownW(_machine: Ptr) -> u32 {
    /// `ERROR_NO_SHUTDOWN_IN_PROGRESS`.
    const NONE: u32 = 1116;
    ptr::set_last_error(NONE);
    0
}

/// `BOOL AbortSystemShutdownA(LPSTR lpMachineName)`.
#[unsafe(no_mangle)]
pub extern "system" fn AbortSystemShutdownA(machine: Ptr) -> u32 {
    AbortSystemShutdownW(machine)
}

/// `DWORD InitiateShutdownW(LPWSTR lpMachineName, LPWSTR lpMessage, DWORD
/// dwGracePeriod, DWORD dwShutdownFlags, DWORD dwReason)` (D1308): refused
/// too, with the error returned. A grace period to be overridden is
/// `ERROR_BAD_ARGUMENTS` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn InitiateShutdownW(_machine: Ptr, _message: Ptr, grace: u32, flags: u32, _reason: u32) -> u32 {
    /// `SHUTDOWN_GRACE_OVERRIDE`.
    const GRACE_OVERRIDE: u32 = 0x20;
    const ERROR_BAD_ARGUMENTS: u32 = 160;
    if grace != 0 && flags & GRACE_OVERRIDE != 0 { ERROR_BAD_ARGUMENTS } else { ERROR_ACCESS_DENIED }
}

/// `DWORD InitiateShutdownA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitiateShutdownA(machine: Ptr, message: Ptr, grace: u32, flags: u32, reason: u32) -> u32 {
    InitiateShutdownW(machine, message, grace, flags, reason)
}
