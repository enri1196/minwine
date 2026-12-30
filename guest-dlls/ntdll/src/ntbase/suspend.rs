//! Whole processes suspended and resumed, and state change objects (D1301):
//! `ntpsapi.h`'s prototypes over the gate.

use guest_common::handle::Handle;
use nt_types::abi::ObjectAttributes;
use nt_types::{NtStatus, Sysno};

use crate::ptr::GuestPtr;
use crate::stubs::{Slot, call};

/// `NTSTATUS NtSuspendProcess(HANDLE ProcessHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSuspendProcess(process: Handle) -> NtStatus {
    call(Sysno::NtSuspendProcess, &[process.slot()])
}

/// `NTSTATUS NtResumeProcess(HANDLE ProcessHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtResumeProcess(process: Handle) -> NtStatus {
    call(Sysno::NtResumeProcess, &[process.slot()])
}

/// `NTSTATUS NtCreateProcessStateChange(PHANDLE ProcessStateChangeHandle,
/// ACCESS_MASK DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, HANDLE
/// ProcessHandle, ULONG Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateProcessStateChange(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    process: Handle,
    reserved: u32,
) -> NtStatus {
    call(Sysno::NtCreateProcessStateChange, &[handle.slot(), access.slot(), oa.slot(), process.slot(), reserved.slot()])
}

/// `NTSTATUS NtCreateThreadStateChange(PHANDLE ThreadStateChangeHandle,
/// ACCESS_MASK DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, HANDLE
/// ThreadHandle, ULONG Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateThreadStateChange(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    thread: Handle,
    reserved: u32,
) -> NtStatus {
    call(Sysno::NtCreateThreadStateChange, &[handle.slot(), access.slot(), oa.slot(), thread.slot(), reserved.slot()])
}

/// `NTSTATUS NtChangeProcessState(HANDLE ProcessStateChangeHandle, HANDLE
/// ProcessHandle, PROCESS_STATE_CHANGE_TYPE StateChangeType, PVOID
/// ExtendedInformation, SIZE_T ExtendedInformationLength, ULONG Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn NtChangeProcessState(
    change: Handle,
    process: Handle,
    action: u32,
    info: GuestPtr<u8>,
    length: usize,
    reserved: u32,
) -> NtStatus {
    let args = [change.slot(), process.slot(), action.slot(), info.slot(), length.slot(), reserved.slot()];
    call(Sysno::NtChangeProcessState, &args)
}

/// `NTSTATUS NtChangeThreadState(HANDLE ThreadStateChangeHandle, HANDLE
/// ThreadHandle, THREAD_STATE_CHANGE_TYPE StateChangeType, PVOID
/// ExtendedInformation, SIZE_T ExtendedInformationLength, ULONG Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn NtChangeThreadState(
    change: Handle,
    thread: Handle,
    action: u32,
    info: GuestPtr<u8>,
    length: usize,
    reserved: u32,
) -> NtStatus {
    let args = [change.slot(), thread.slot(), action.slot(), info.slot(), length.slot(), reserved.slot()];
    call(Sysno::NtChangeThreadState, &args)
}
