//! Reserve objects, sections made larger, sessions and activity references
//! (D1301): phnt's prototypes over the gate.

use nt_types::{Ptr, SPtr, Sysno, wide, wide_s};

use crate::stubs::call;

/// `NTSTATUS NtAllocateReserveObject(PHANDLE MemoryReserveHandle,
/// POBJECT_ATTRIBUTES ObjectAttributes, MEMORY_RESERVE_TYPE Type)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAllocateReserveObject(handle: Ptr, oa: Ptr, kind: u32) -> u32 {
    call(Sysno::NtAllocateReserveObject, &[wide(handle), wide(oa), kind.into()])
}

/// `NTSTATUS NtExtendSection(HANDLE SectionHandle, PLARGE_INTEGER
/// NewSectionSize)`
#[unsafe(no_mangle)]
pub extern "system" fn NtExtendSection(section: SPtr, size: Ptr) -> u32 {
    call(Sysno::NtExtendSection, &[wide_s(section), wide(size)])
}

/// `NTSTATUS NtOpenSession(PHANDLE SessionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenSession(handle: Ptr, access: u32, oa: Ptr) -> u32 {
    call(Sysno::NtOpenSession, &[wide(handle), access.into(), wide(oa)])
}

/// `NTSTATUS NtNotifyChangeSession(HANDLE SessionHandle, ULONG
/// ChangeSequenceNumber, PLARGE_INTEGER ChangeTimeStamp, IO_SESSION_EVENT
/// Event, IO_SESSION_STATE NewState, IO_SESSION_STATE PreviousState, PVOID
/// Payload, ULONG PayloadSize)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtNotifyChangeSession(
    session: SPtr,
    number: u32,
    time: Ptr,
    event: u32,
    new: u32,
    previous: u32,
    payload: Ptr,
    payload_size: u32,
) -> u32 {
    let args = [
        wide_s(session),
        number.into(),
        wide(time),
        event.into(),
        new.into(),
        previous.into(),
        wide(payload),
        payload_size.into(),
    ];
    call(Sysno::NtNotifyChangeSession, &args)
}

/// `NTSTATUS NtAcquireProcessActivityReference(PHANDLE
/// ActivityReferenceHandle, HANDLE ParentProcessHandle, PROCESS_ACTIVITY_TYPE
/// ProcessActivityType)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAcquireProcessActivityReference(handle: Ptr, process: SPtr, kind: u32) -> u32 {
    call(Sysno::NtAcquireProcessActivityReference, &[wide(handle), wide_s(process), kind.into()])
}
