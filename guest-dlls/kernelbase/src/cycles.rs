//! Cycle times (M11, D1107): of a thread, of a process, and the processors'
//! idle and interrupt cycles, which the NT layer's `cycles.rs` makes from
//! the host's CPU clocks. And `EnableProcessOptionalXStateFeatures`.
//!
//! Learn gives the units and the buffer rules; the errors not named there
//! are inferred.

use nt_types::NtStatus;
use nt_types::memory::{
    PROCESS_CYCLE_TIME, SYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION, SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION,
};
use nt_types::sync::thread as th;

use crate::answer::{R, Win32, boolean, check, of_status};
use crate::handle::Handle;
use crate::nt::{self, imports as ntdll};
use crate::ptr::GuestPtr;

/// `THREAD_CYCLE_TIME_INFORMATION`, `PROCESS_CYCLE_TIME_INFORMATION`: the cycles
/// used, and a word that is the kernel's own.
type CycleTime = [u64; 2];

/// `BOOL QueryThreadCycleTime(HANDLE ThreadHandle, PULONG64 CycleTime)`: the
/// cycles the thread has used, in user and kernel mode. NULL
/// faults (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn QueryThreadCycleTime(thread: Handle, cycles: GuestPtr<u64>) -> u32 {
    let info = nt::thread_information(thread, th::CYCLE_TIME).map_err(of_status);
    boolean(info.map(|[used, _]: CycleTime| cycles.write(used)))
}

/// `BOOL QueryProcessCycleTime(HANDLE ProcessHandle, PULONG64 CycleTime)`:
/// the cycles of all the process's threads, also the ended ones. For this
/// process they include the runtime's own threads'; another process's move
/// in the host's clock ticks.
#[unsafe(no_mangle)]
pub extern "system" fn QueryProcessCycleTime(process: Handle, cycles: GuestPtr<u64>) -> u32 {
    let info = nt::process_information(process, PROCESS_CYCLE_TIME).map_err(of_status);
    boolean(info.map(|[used, _]: CycleTime| cycles.write(used)))
}

/// What a query about each processor gave.
struct Asked {
    /// The bytes written, or those that there must be room for.
    bytes: u32,
    written: bool,
}

/// A `T` for each processor of `group` to the `length` bytes at `buffer`, which may be none.
fn processors<T>(class: u32, mut group: u16, buffer: GuestPtr<T>, length: u32) -> R<Asked> {
    let (mut bytes, length) = (0, if buffer.is_null() { 0 } else { length });
    let (input, at, needed) = (GuestPtr::of(&mut group).cast(), buffer.cast(), GuestPtr::of(&mut bytes));
    match ntdll::NtQuerySystemInformationEx(class, input, 2, at, length, needed) {
        // No room for one processor, or for all.
        NtStatus::BUFFER_TOO_SMALL | NtStatus::INFO_LENGTH_MISMATCH => Ok(Asked { bytes, written: false }),
        status => check(status).map(|()| Asked { bytes, written: true }),
    }
}

/// `BOOL QueryIdleProcessorCycleTimeEx(USHORT Group, PULONG BufferLength,
/// PULONG64 ProcessorIdleCycleTime)`: each processor's idle thread's cycles.
/// Learn: `BufferLength` is the buffer's bytes on input; on output the
/// elements written, or with a short buffer the bytes needed. To ask for the bytes with
/// no buffer succeeds, and no length faults (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn QueryIdleProcessorCycleTimeEx(group: u16, length: GuestPtr<u32>, buffer: GuestPtr<u64>) -> u32 {
    let asked = processors(SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION, group, buffer, length.read());
    boolean(asked.and_then(|Asked { bytes, written }| {
        length.write(if written { bytes / size_of::<u64>() as u32 } else { bytes });
        if written || buffer.is_null() { Ok(()) } else { Err(Win32::INSUFFICIENT_BUFFER) }
    }))
}

/// `BOOL QueryIdleProcessorCycleTime(PULONG BufferLength, PULONG64
/// ProcessorIdleCycleTime)`: of the caller's processor group.
#[unsafe(no_mangle)]
pub extern "system" fn QueryIdleProcessorCycleTime(length: GuestPtr<u32>, buffer: GuestPtr<u64>) -> u32 {
    QueryIdleProcessorCycleTimeEx(0, length, buffer)
}

/// `BOOL GetProcessorSystemCycleTime(USHORT Group,
/// PSYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION Buffer, PDWORD ReturnedLength)`:
/// each processor's cycles in DPCs and interrupts. `ReturnedLength` is the
/// buffer's bytes on input, the bytes written or needed on output (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessorSystemCycleTime(group: u16, buffer: GuestPtr<u64>, returned: GuestPtr<u32>) -> u32 {
    if returned.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let asked = processors(SYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION, group, buffer, returned.read());
    boolean(asked.and_then(|Asked { bytes, written }| {
        returned.write(bytes);
        if written { Ok(()) } else { Err(Win32::INSUFFICIENT_BUFFER) }
    }))
}

/// `BOOL EnableProcessOptionalXStateFeatures(DWORD64 Features)`: the
/// features that must be enabled before use (Learn: AMX's `XTILEDATA`).
/// minwine enables none (its contexts carry no such state), so this is TRUE
/// only for features `GetEnabledXStateFeatures` already names, else
/// `ERROR_NOT_SUPPORTED` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EnableProcessOptionalXStateFeatures(features: u64) -> u32 {
    let unknown = features & !crate::except::GetEnabledXStateFeatures() != 0;
    boolean(if unknown { Err(Win32::NOT_SUPPORTED) } else { Ok(()) })
}
