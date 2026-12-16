//! The functions of the 32-bit ntdll that kernelbase's and kernel32's
//! ported modules import before ntdll's own modules that hold them are
//! ported (D1111). Each is either the same rule as its x64 version, over
//! the TEB32, or fails visibly with a log line naming the module still to
//! port; the x64 build compiles none of this.

use guest_common::field;
use nt_types::abi::Teb;
use nt_types::{Handle, NtStatus, Ptr, SPtr};

use crate::ptr::{this_teb, write_u32};
use crate::stubs;

/// One log line saying `what` is not in the 32-bit ntdll yet.
fn not_yet(what: &[u8]) {
    guest_common::log::log(&[b"ntdll: ", what, b" is not in the 32-bit ntdll yet (D1111)"]);
}

/// `VOID RtlExitUserProcess(NTSTATUS ExitStatus)`: x64's order without its
/// locks, which guard against other threads, and a 32-bit process has
/// only its first thread yet (D1111). The other threads end, the DLLs get
/// `DLL_PROCESS_DETACH`, then the process ends.
#[unsafe(no_mangle)]
pub extern "system" fn RtlExitUserProcess(status: u32) -> ! {
    stubs::NtTerminateProcess(nt_types::narrow(Handle::NULL.0), status);
    stubs::LdrShutdownProcess();
    stubs::NtTerminateProcess(nt_types::narrow(Handle::CURRENT_PROCESS.0), status);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `ULONG RtlNtStatusToDosError(NTSTATUS Status)`: records the status as
/// the thread's last one, as x64's does.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNtStatusToDosError(status: u32) -> u32 {
    field!(this_teb(), Teb.last_status_value).write(status);
    rtl::error::dos_error(status)
}

/// `ULONG RtlGetThreadErrorMode(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetThreadErrorMode() -> u32 {
    field!(this_teb(), Teb.hard_error_mode).read()
}

/// `NTSTATUS RtlSetThreadErrorMode(ULONG NewMode, PULONG OldMode)`: the
/// `RTL_ERRORMODE_*` bits, as x64's.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetThreadErrorMode(mode: u32, old: Ptr) -> u32 {
    let old = nt_types::wide(old);
    if mode & !0x70 != 0 {
        return NtStatus::INVALID_PARAMETER_1.to_raw();
    }
    let at = field!(this_teb(), Teb.hard_error_mode);
    if old != 0 {
        write_u32(old, at.read());
    }
    at.write(mode);
    NtStatus::SUCCESS.to_raw()
}

/// `PVOID RtlAllocateHeap(PVOID, ULONG, SIZE_T)`: no 32-bit heap yet, so
/// NULL with `STATUS_NO_MEMORY` as the last status and
/// `ERROR_NOT_ENOUGH_MEMORY` as the last error, as a failed allocation.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateHeap(_heap: SPtr, _flags: u32, _size: Ptr) -> Ptr {
    not_yet(b"the heap (RtlAllocateHeap)");
    let teb = this_teb();
    field!(teb, Teb.last_error_value).write(rtl::error::dos_error(NtStatus::NO_MEMORY.to_raw()));
    field!(teb, Teb.last_status_value).write(NtStatus::NO_MEMORY.to_raw());
    0
}

/// `BOOLEAN RtlFreeHeap(PVOID, ULONG, PVOID)`: nothing was allocated, so
/// freeing NULL succeeds, as Windows' does, and anything else fails.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeHeap(_heap: SPtr, _flags: u32, p: Ptr) -> u8 {
    if p == 0 {
        return 1;
    }
    not_yet(b"the heap (RtlFreeHeap)");
    0
}

/// `VOID RtlFreeUnicodeString(PUNICODE_STRING)`: no 32-bit heap made the
/// buffer, so there is nothing of ours to free; logged.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeUnicodeString(_s: Ptr) {
    not_yet(b"the heap (RtlFreeUnicodeString)");
}

/// `NTSTATUS RtlDosPathNameToNtPathName_U_WithStatus(PCWSTR, PUNICODE_STRING,
/// PWSTR*, PRTL_RELATIVE_NAME_U)`: the path module is not ported yet.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosPathNameToNtPathName_U_WithStatus(_dos: Ptr, _nt: Ptr, _part: Ptr, _rel: Ptr) -> u32 {
    not_yet(b"path conversion (RtlDosPathNameToNtPathName_U_WithStatus)");
    NtStatus::NOT_IMPLEMENTED.to_raw()
}
