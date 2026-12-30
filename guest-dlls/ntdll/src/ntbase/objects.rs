//! Reserve objects, sections made larger, sessions and activity references
//! (D1301): phnt's prototypes over the gate.

use guest_common::handle::Handle;
use nt_types::abi::ObjectAttributes;
use nt_types::{NtStatus, Sysno};

use crate::ptr::GuestPtr;
use crate::stubs::{Slot, call};

/// `NTSTATUS NtAllocateReserveObject(PHANDLE MemoryReserveHandle,
/// POBJECT_ATTRIBUTES ObjectAttributes, MEMORY_RESERVE_TYPE Type)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAllocateReserveObject(
    handle: GuestPtr<Handle>,
    oa: GuestPtr<ObjectAttributes>,
    kind: u32,
) -> NtStatus {
    call(Sysno::NtAllocateReserveObject, &[handle.slot(), oa.slot(), kind.slot()])
}

/// `NTSTATUS NtExtendSection(HANDLE SectionHandle, PLARGE_INTEGER
/// NewSectionSize)`
#[unsafe(no_mangle)]
pub extern "system" fn NtExtendSection(section: Handle, size: GuestPtr<i64>) -> NtStatus {
    call(Sysno::NtExtendSection, &[section.slot(), size.slot()])
}

/// `NTSTATUS NtOpenSession(PHANDLE SessionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenSession(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
) -> NtStatus {
    call(Sysno::NtOpenSession, &[handle.slot(), access.slot(), oa.slot()])
}

/// `NTSTATUS NtNotifyChangeSession(HANDLE SessionHandle, ULONG
/// ChangeSequenceNumber, PLARGE_INTEGER ChangeTimeStamp, IO_SESSION_EVENT
/// Event, IO_SESSION_STATE NewState, IO_SESSION_STATE PreviousState, PVOID
/// Payload, ULONG PayloadSize)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtNotifyChangeSession(
    session: Handle,
    number: u32,
    time: GuestPtr<i64>,
    event: u32,
    new: u32,
    previous: u32,
    payload: GuestPtr<u8>,
    payload_size: u32,
) -> NtStatus {
    let args = [
        session.slot(),
        number.slot(),
        time.slot(),
        event.slot(),
        new.slot(),
        previous.slot(),
        payload.slot(),
        payload_size.slot(),
    ];
    call(Sysno::NtNotifyChangeSession, &args)
}

/// `NTSTATUS NtAcquireProcessActivityReference(PHANDLE
/// ActivityReferenceHandle, HANDLE ParentProcessHandle, PROCESS_ACTIVITY_TYPE
/// ProcessActivityType)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAcquireProcessActivityReference(
    handle: GuestPtr<Handle>,
    process: Handle,
    kind: u32,
) -> NtStatus {
    call(Sysno::NtAcquireProcessActivityReference, &[handle.slot(), process.slot(), kind.slot()])
}
