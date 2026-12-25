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
