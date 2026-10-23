//! Our kernelbase.dll (plan M4): thin Win32 wrappers over ntdll.

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr;
use nt_types::{Handle, NtStatus};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// Nothing to initialise yet; per-DLL initialisation arrives in M4.
guest_common::dll_entry!();

/// `DWORD GetLastError(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLastError() -> u32 {
    ptr::last_error()
}

/// `void SetLastError(DWORD dwErrCode)`
#[unsafe(no_mangle)]
pub extern "system" fn SetLastError(code: u32) {
    ptr::set_last_error(code)
}

/// `void ExitProcess(UINT uExitCode)`. Partial: no `DLL_PROCESS_DETACH`
/// notifications until the M4 loader exists.
#[unsafe(no_mangle)]
pub extern "system" fn ExitProcess(code: u32) -> ! {
    imports::terminate_process(Handle::CURRENT_PROCESS.0, code);
    // NtTerminateProcess on the current process does not return.
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}
