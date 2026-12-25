//! Whole processes suspended and resumed, and state change objects (D1301):
//! `ntpsapi.h`'s prototypes over the gate.

use nt_types::{Ptr, SPtr, Sysno, wide, wide_s};

use crate::stubs::call;

/// `NTSTATUS NtSuspendProcess(HANDLE ProcessHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSuspendProcess(process: SPtr) -> u32 {
    call(Sysno::NtSuspendProcess, &[wide_s(process)])
}

/// `NTSTATUS NtResumeProcess(HANDLE ProcessHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtResumeProcess(process: SPtr) -> u32 {
    call(Sysno::NtResumeProcess, &[wide_s(process)])
}

/// `NTSTATUS NtCreateProcessStateChange(PHANDLE ProcessStateChangeHandle,
/// ACCESS_MASK DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, HANDLE
/// ProcessHandle, ULONG Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateProcessStateChange(
    handle: Ptr,
    access: u32,
    oa: Ptr,
    process: SPtr,
    reserved: u32,
) -> u32 {
    call(Sysno::NtCreateProcessStateChange, &[wide(handle), access.into(), wide(oa), wide_s(process), reserved.into()])
}

/// `NTSTATUS NtCreateThreadStateChange(PHANDLE ThreadStateChangeHandle,
/// ACCESS_MASK DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, HANDLE
/// ThreadHandle, ULONG Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateThreadStateChange(
    handle: Ptr,
    access: u32,
    oa: Ptr,
    thread: SPtr,
    reserved: u32,
) -> u32 {
    call(Sysno::NtCreateThreadStateChange, &[wide(handle), access.into(), wide(oa), wide_s(thread), reserved.into()])
}

/// `NTSTATUS NtChangeProcessState(HANDLE ProcessStateChangeHandle, HANDLE
/// ProcessHandle, PROCESS_STATE_CHANGE_TYPE StateChangeType, PVOID
/// ExtendedInformation, SIZE_T ExtendedInformationLength, ULONG Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn NtChangeProcessState(
    change: SPtr,
    process: SPtr,
    action: u32,
    info: Ptr,
    length: Ptr,
    reserved: u32,
) -> u32 {
    let args = [wide_s(change), wide_s(process), action.into(), wide(info), wide(length), reserved.into()];
    call(Sysno::NtChangeProcessState, &args)
}

/// `NTSTATUS NtChangeThreadState(HANDLE ThreadStateChangeHandle, HANDLE
/// ThreadHandle, THREAD_STATE_CHANGE_TYPE StateChangeType, PVOID
/// ExtendedInformation, SIZE_T ExtendedInformationLength, ULONG Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn NtChangeThreadState(
    change: SPtr,
    thread: SPtr,
    action: u32,
    info: Ptr,
    length: Ptr,
    reserved: u32,
) -> u32 {
    let args = [wide_s(change), wide_s(thread), action.into(), wide(info), wide(length), reserved.into()];
    call(Sysno::NtChangeThreadState, &args)
}
