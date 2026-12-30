//! Debug objects (D1326): phnt's prototypes over the gate.

use nt_types::abi::{ClientId, ObjectAttributes};
use nt_types::debug::WaitStateChange;
use nt_types::{NtStatus, Sysno};

use guest_common::handle::Handle;

use crate::ptr::GuestPtr;
use crate::stubs::{Slot, after_wait, call};

/// `DBGUI_WAIT_STATE_CHANGE`, in the program's own form.
#[cfg(not(target_arch = "x86"))]
pub type WaitChange = WaitStateChange;
#[cfg(target_arch = "x86")]
pub type WaitChange = [u32; rtl::debug::WORDS32];

/// `NTSTATUS NtCreateDebugObject(PHANDLE DebugObjectHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateDebugObject(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    flags: u32,
) -> NtStatus {
    call(Sysno::NtCreateDebugObject, &[handle.slot(), access.slot(), oa.slot(), flags.slot()])
}

/// `NTSTATUS NtDebugActiveProcess(HANDLE ProcessHandle, HANDLE
/// DebugObjectHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDebugActiveProcess(process: Handle, debug: Handle) -> NtStatus {
    call(Sysno::NtDebugActiveProcess, &[process.slot(), debug.slot()])
}

/// `NTSTATUS NtDebugContinue(HANDLE DebugObjectHandle, PCLIENT_ID ClientId,
/// NTSTATUS ContinueStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDebugContinue(debug: Handle, client_id: GuestPtr<ClientId>, status: NtStatus) -> NtStatus {
    call(Sysno::NtDebugContinue, &[debug.slot(), client_id.slot(), status.slot()])
}

/// `NTSTATUS NtRemoveProcessDebug(HANDLE ProcessHandle, HANDLE
/// DebugObjectHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtRemoveProcessDebug(process: Handle, debug: Handle) -> NtStatus {
    call(Sysno::NtRemoveProcessDebug, &[process.slot(), debug.slot()])
}

/// `NTSTATUS NtSetInformationDebugObject(HANDLE DebugObjectHandle,
/// DEBUGOBJECTINFOCLASS DebugObjectInformationClass, PVOID DebugInformation,
/// ULONG DebugInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationDebugObject(
    debug: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtSetInformationDebugObject, &[debug.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtWaitForDebugEvent(HANDLE DebugObjectHandle, BOOLEAN Alertable,
/// PLARGE_INTEGER Timeout, PDBGUI_WAIT_STATE_CHANGE WaitStateChange)`. The
/// call answers with the x64 structure, of which 32-bit code gets the x86 one.
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForDebugEvent(
    debug: Handle,
    alertable: u8,
    timeout: GuestPtr<i64>,
    out: GuestPtr<WaitChange>,
) -> NtStatus {
    let wait = |out: GuestPtr<WaitStateChange>| {
        let args = [debug.slot(), alertable.slot(), timeout.slot(), out.slot()];
        after_wait(call(Sysno::NtWaitForDebugEvent, &args))
    };
    #[cfg(not(target_arch = "x86"))]
    return wait(out);
    #[cfg(target_arch = "x86")]
    {
        if out.is_null() {
            return NtStatus::ACCESS_VIOLATION;
        }
        if !out.slot().is_multiple_of(4) {
            return NtStatus::DATATYPE_MISALIGNMENT;
        }
        // Any other bad address costs the event, as in WoW64 (native run
        // 52106714478, D1417).
        let mut w = WaitStateChange::default();
        match wait(GuestPtr::of(&mut w)) {
            NtStatus::SUCCESS => super::code(super::put(out, rtl::debug::narrow32(&w))),
            s => s,
        }
    }
}
