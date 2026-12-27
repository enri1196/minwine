//! `InitiateSystemShutdown*` (D1230), which setups import to restart the
//! computer: refused, as user32's `ExitWindowsEx` (D1136). minwine has no
//! system to shut down and never shuts the host down.

use crate::error::{RPC_S_SERVER_UNAVAILABLE, Win32, fail};
use crate::ptr::GuestPtr;
use crate::store::{self, Text};

/// What Windows answers a caller without the shutdown privilege (inferred:
/// shutdown.exe reports this error then).
fn refused() -> u32 {
    fail(Win32::ACCESS_DENIED)
}

/// `BOOL InitiateSystemShutdownW(LPWSTR lpMachineName, LPWSTR lpMessage,
/// DWORD dwTimeout, BOOL bForceAppsClosed, BOOL bRebootAfterShutdown)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitiateSystemShutdownW(
    _machine: GuestPtr<u16>,
    _message: GuestPtr<u16>,
    _timeout: u32,
    _force: u32,
    _reboot: u32,
) -> u32 {
    refused()
}

/// `BOOL InitiateSystemShutdownA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitiateSystemShutdownA(
    _machine: GuestPtr<u8>,
    _message: GuestPtr<u8>,
    _timeout: u32,
    _force: u32,
    _reboot: u32,
) -> u32 {
    refused()
}

/// `BOOL InitiateSystemShutdownExW(..., DWORD dwReason)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitiateSystemShutdownExW(
    _machine: GuestPtr<u16>,
    _message: GuestPtr<u16>,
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
    _machine: GuestPtr<u8>,
    _message: GuestPtr<u8>,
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
pub extern "system" fn AbortSystemShutdownW(_machine: GuestPtr<u16>) -> u32 {
    refused()
}

/// `BOOL AbortSystemShutdownA(LPSTR lpMachineName)`.
#[unsafe(no_mangle)]
pub extern "system" fn AbortSystemShutdownA(_machine: GuestPtr<u8>) -> u32 {
    refused()
}

/// `InitiateShutdown` (D1308): refused too, with the error returned. Another
/// computer is looked for first, `RPC_S_SERVER_UNAVAILABLE` whatever the other
/// arguments are (native run 52106714478, D1417). A grace period to be
/// overridden is `ERROR_BAD_ARGUMENTS` (Learn).
fn initiate(machine: Text, grace: u32, flags: u32) -> Win32 {
    /// `SHUTDOWN_GRACE_OVERRIDE`.
    const GRACE_OVERRIDE: u32 = 0x20;
    const BAD_ARGUMENTS: Win32 = Win32(160);
    match store::this_computer(machine) {
        Err(e) => e,
        Ok(false) => RPC_S_SERVER_UNAVAILABLE,
        Ok(true) if grace != 0 && flags & GRACE_OVERRIDE != 0 => BAD_ARGUMENTS,
        Ok(true) => Win32::ACCESS_DENIED,
    }
}

/// `DWORD InitiateShutdownW(LPWSTR lpMachineName, LPWSTR lpMessage, DWORD
/// dwGracePeriod, DWORD dwShutdownFlags, DWORD dwReason)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitiateShutdownW(
    machine: GuestPtr<u16>,
    _message: GuestPtr<u16>,
    grace: u32,
    flags: u32,
    _reason: u32,
) -> Win32 {
    initiate(machine.into(), grace, flags)
}

/// `DWORD InitiateShutdownA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn InitiateShutdownA(
    machine: GuestPtr<u8>,
    _message: GuestPtr<u8>,
    grace: u32,
    flags: u32,
    _reason: u32,
) -> Win32 {
    initiate(machine.into(), grace, flags)
}
