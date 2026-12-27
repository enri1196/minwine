//! Debug objects (D1326): phnt's prototypes over the gate.

use nt_types::debug::WaitStateChange;
use nt_types::{NtStatus, Ptr, SPtr, Sysno, wide, wide_s};

use crate::ptr::addr_of;
use crate::stubs::call;

/// `NTSTATUS NtCreateDebugObject(PHANDLE DebugObjectHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateDebugObject(handle: Ptr, access: u32, oa: Ptr, flags: u32) -> u32 {
    call(Sysno::NtCreateDebugObject, &[wide(handle), access.into(), wide(oa), flags.into()])
}

/// `NTSTATUS NtDebugActiveProcess(HANDLE ProcessHandle, HANDLE
/// DebugObjectHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDebugActiveProcess(process: SPtr, debug: SPtr) -> u32 {
    call(Sysno::NtDebugActiveProcess, &[wide_s(process), wide_s(debug)])
}

/// `NTSTATUS NtDebugContinue(HANDLE DebugObjectHandle, PCLIENT_ID ClientId,
/// NTSTATUS ContinueStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDebugContinue(debug: SPtr, client_id: Ptr, status: u32) -> u32 {
    call(Sysno::NtDebugContinue, &[wide_s(debug), wide(client_id), status.into()])
}

/// `NTSTATUS NtRemoveProcessDebug(HANDLE ProcessHandle, HANDLE
/// DebugObjectHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtRemoveProcessDebug(process: SPtr, debug: SPtr) -> u32 {
    call(Sysno::NtRemoveProcessDebug, &[wide_s(process), wide_s(debug)])
}

/// `NTSTATUS NtSetInformationDebugObject(HANDLE DebugObjectHandle,
/// DEBUGOBJECTINFOCLASS DebugObjectInformationClass, PVOID DebugInformation,
/// ULONG DebugInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationDebugObject(debug: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    call(Sysno::NtSetInformationDebugObject, &[wide_s(debug), class.into(), wide(info), length.into(), wide(ret)])
}

/// `NTSTATUS NtWaitForDebugEvent(HANDLE DebugObjectHandle, BOOLEAN Alertable,
/// PLARGE_INTEGER Timeout, PDBGUI_WAIT_STATE_CHANGE WaitStateChange)`. The
/// call answers with the x64 structure, of which 32-bit code gets the x86 one.
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForDebugEvent(debug: SPtr, alertable: u8, timeout: Ptr, out: Ptr) -> u32 {
    let wait = |out: u64| {
        let args = [wide_s(debug), alertable.into(), wide(timeout), out];
        crate::stubs::after_wait(call(Sysno::NtWaitForDebugEvent, &args))
    };
    if cfg!(target_pointer_width = "64") {
        return wait(wide(out));
    }
    if out == 0 {
        return NtStatus::ACCESS_VIOLATION.0;
    }
    if !out.is_multiple_of(4) {
        return NtStatus::DATATYPE_MISALIGNMENT.0;
    }
    let put = |words: &[u32; rtl::debug::WORDS32]| {
        let mut bytes = [0u8; 4 * rtl::debug::WORDS32];
        for (b, w) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *b = w.to_le_bytes();
        }
        super::put(wide(out), &bytes)
    };
    // Any other bad address costs the event, as in WoW64 (native run
    // 52106714478, D1417).
    let mut w = WaitStateChange::default();
    match wait(addr_of(&mut w)) {
        0 => super::code(put(&rtl::debug::narrow32(&w))),
        s => s,
    }
}
