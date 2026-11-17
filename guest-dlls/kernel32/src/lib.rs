//! Our kernel32.dll: forwarders to kernelbase, declared in `exports.def`,
//! and the functions Windows implements in kernel32 itself rather than in
//! kernelbase: the ANSI waitable-timer functions (M9 Task 08 follow-up,
//! D346; timer probe run r1: kernelbase does not export them).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// kernel32 is forwarders to kernelbase and ntdll (M4): nothing to initialise.
guest_common::dll_entry!();

/// `TIMER_ALL_ACCESS`, `CREATE_WAITABLE_TIMER_MANUAL_RESET`.
const TIMER_ALL_ACCESS: u32 = 0x001F_0003;
const MANUAL_RESET: u32 = 1;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;

/// A name in the ANSI code page as a new NUL-terminated UTF-16 string in
/// the process heap (0 stays 0), as kernelbase's `*A` named-object
/// functions convert theirs (D314); `Err` when out of memory.
struct Wide(u64);

impl Wide {
    fn of(name: u64) -> Result<Wide, ()> {
        if name == 0 {
            return Ok(Wide(0));
        }
        let n = ptr::strlen(name) as i32 + 1;
        let units = imports::MultiByteToWideChar(0, 0, name, n, 0, 0).max(1);
        let p = imports::HeapAlloc(imports::GetProcessHeap(), 0, 2 * units as u64);
        if p == 0 {
            return Err(());
        }
        imports::MultiByteToWideChar(0, 0, name, n, p, units);
        Ok(Wide(p))
    }
}

impl Drop for Wide {
    fn drop(&mut self) {
        if self.0 != 0 {
            imports::HeapFree(imports::GetProcessHeap(), 0, self.0);
        }
    }
}

fn with_wide(name: u64, f: impl FnOnce(u64) -> u64) -> u64 {
    match Wide::of(name) {
        Ok(w) => f(w.0),
        Err(()) => {
            imports::SetLastError(ERROR_NOT_ENOUGH_MEMORY);
            0
        }
    }
}

/// `HANDLE CreateWaitableTimerExA(LPSECURITY_ATTRIBUTES lpTimerAttributes,
/// LPCSTR lpTimerName, DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateWaitableTimerExA(sa: u64, name: u64, flags: u32, access: u32) -> u64 {
    with_wide(name, |w| imports::CreateWaitableTimerExW(sa, w, flags, access))
}

/// `HANDLE CreateWaitableTimerA(LPSECURITY_ATTRIBUTES lpTimerAttributes,
/// BOOL bManualReset, LPCSTR lpTimerName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateWaitableTimerA(sa: u64, manual: u32, name: u64) -> u64 {
    CreateWaitableTimerExA(sa, name, if manual != 0 { MANUAL_RESET } else { 0 }, TIMER_ALL_ACCESS)
}

/// `HANDLE OpenWaitableTimerA(DWORD dwDesiredAccess, BOOL bInheritHandle,
/// LPCSTR lpTimerName)`: a NULL name is ERROR_INVALID_PARAMETER (run r1
/// ansi-open-null-name).
#[unsafe(no_mangle)]
pub extern "system" fn OpenWaitableTimerA(access: u32, inherit: u32, name: u64) -> u64 {
    if name == 0 {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    with_wide(name, |w| imports::OpenWaitableTimerW(access, inherit, w))
}
