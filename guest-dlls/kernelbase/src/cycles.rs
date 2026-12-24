//! Cycle times (M11, D1107): of a thread, of a process, and the processors'
//! idle and interrupt cycles, which the NT layer's `cycles.rs` makes from
//! the host's CPU clocks. And `EnableProcessOptionalXStateFeatures`.
//!
//! Learn gives the units and the buffer rules; the errors not named there
//! are inferred.

use guest_common::ptr::{GuestPtr, addr_of, read_u32, write_u32, write_u64};
use nt_types::NtStatus;
use nt_types::memory::{
    PROCESS_CYCLE_TIME, SYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION, SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION,
};
use nt_types::sync::thread as th;
use nt_types::{Ptr, SPtr};

use crate::base::{TRUE, bool_of, err, fail};
use crate::imports;

/// The first `ULONG64` of the information `s` was asked for, into `out`.
fn accumulated(s: u32, info: &[u64; 2], out: u64) -> u32 {
    if s == 0 {
        write_u64(out, info[0]);
    }
    bool_of(s)
}

/// `BOOL QueryThreadCycleTime(HANDLE ThreadHandle, PULONG64 CycleTime)`: the
/// cycles the thread has used, in user and kernel mode. NULL is
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn QueryThreadCycleTime(thread: SPtr, cycles: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let cycles = nt_types::wide(cycles);
    if cycles == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let mut info = [0u64; 2];
    let s = imports::NtQueryInformationThread(thread, th::CYCLE_TIME, addr_of(&mut info), 16, 0);
    accumulated(s, &info, cycles)
}

/// `BOOL QueryProcessCycleTime(HANDLE ProcessHandle, PULONG64 CycleTime)`:
/// the cycles of all the process's threads, also the ended ones. For this
/// process they include the runtime's own threads'; another process's move
/// in the host's clock ticks.
#[unsafe(no_mangle)]
pub extern "system" fn QueryProcessCycleTime(process: SPtr, cycles: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let cycles = nt_types::wide(cycles);
    if cycles == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let mut info = [0u64; 2];
    let s = imports::NtQueryInformationProcess(process, PROCESS_CYCLE_TIME, addr_of(&mut info), 16, 0);
    accumulated(s, &info, cycles)
}

/// A `ULONG64` per processor of `group` into the `length` bytes at `buffer`:
/// the bytes written, or `Err` with the bytes needed for
/// `ERROR_INSUFFICIENT_BUFFER` (0: another error, already set).
fn processors(class: u32, group: u16, buffer: u64, length: u32) -> Result<u32, u32> {
    let (mut group, mut needed) = (group, 0u32);
    let length = if buffer == 0 { 0 } else { length };
    let s = imports::NtQuerySystemInformationEx(class, addr_of(&mut group), 2, buffer, length, addr_of(&mut needed));
    if s == NtStatus::INFO_LENGTH_MISMATCH.to_raw() {
        fail(err::INSUFFICIENT_BUFFER);
        return Err(needed);
    }
    if s != 0 {
        bool_of(s);
        return Err(0);
    }
    Ok(needed)
}

/// `BOOL QueryIdleProcessorCycleTimeEx(USHORT Group, PULONG BufferLength,
/// PULONG64 ProcessorIdleCycleTime)`: each processor's idle thread's cycles.
/// Learn: `BufferLength` is the buffer's bytes on input; on output the
/// elements written, or with a short buffer (or NULL) the bytes needed.
#[unsafe(no_mangle)]
pub extern "system" fn QueryIdleProcessorCycleTimeEx(group: u16, length: Ptr, buffer: Ptr) -> u32 {
    let length = nt_types::wide(length);
    let buffer = nt_types::wide(buffer);
    if length == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    match processors(SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION, group, buffer, read_u32(length)) {
        Ok(bytes) => {
            write_u32(length, bytes / 8);
            TRUE
        }
        Err(needed) => {
            if needed != 0 {
                write_u32(length, needed);
            }
            0
        }
    }
}

/// `BOOL QueryIdleProcessorCycleTime(PULONG BufferLength, PULONG64
/// ProcessorIdleCycleTime)`: of the caller's processor group.
#[unsafe(no_mangle)]
pub extern "system" fn QueryIdleProcessorCycleTime(length: Ptr, buffer: Ptr) -> u32 {
    let length = nt_types::wide(length);
    let buffer = nt_types::wide(buffer);
    QueryIdleProcessorCycleTimeEx(0, nt_types::narrow(length), nt_types::narrow(buffer))
}

/// `BOOL GetProcessorSystemCycleTime(USHORT Group,
/// PSYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION Buffer, PDWORD ReturnedLength)`:
/// each processor's cycles in DPCs and interrupts. `ReturnedLength` is the
/// buffer's bytes on input, the bytes written or needed on output (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessorSystemCycleTime(group: u16, buffer: Ptr, returned: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    let returned = nt_types::wide(returned);
    if returned == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    match processors(SYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION, group, buffer, read_u32(returned)) {
        Ok(bytes) => {
            GuestPtr::<u32>::new(returned).write(bytes);
            TRUE
        }
        Err(needed) => {
            if needed != 0 {
                write_u32(returned, needed);
            }
            0
        }
    }
}

/// `BOOL EnableProcessOptionalXStateFeatures(DWORD64 Features)`: the
/// features that must be enabled before use (Learn: AMX's `XTILEDATA`).
/// minwine enables none (its contexts carry no such state), so this is TRUE
/// only for features `GetEnabledXStateFeatures` already names, else
/// `ERROR_NOT_SUPPORTED` (inferred). x64 only: 32-bit programs have none of
/// the `XSTATE` functions yet (D1143).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn EnableProcessOptionalXStateFeatures(features: u64) -> u32 {
    if features & !crate::except::GetEnabledXStateFeatures() != 0 {
        return fail(err::NOT_SUPPORTED);
    }
    TRUE
}
