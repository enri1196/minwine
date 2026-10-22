//! Our ntdll.dll (plan M3).
//!
//! Syscall stubs build a [`RawCall`] and call through the gate page; they
//! never issue a `syscall` instruction. Argument types are the Win64
//! register widths: pointers and handles are `u64` (guest pointers are
//! numbers, plan §4.3), `ULONG` is `u32`, `NTSTATUS` is returned as `u32`.
//!
//! ntdll imports nothing (checked by `cargo xtask check-guest-binaries`).

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr::gate_call;
use nt_types::{RawCall, Sysno};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

/// `NTSTATUS NtTerminateProcess(HANDLE ProcessHandle, NTSTATUS ExitStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn NtTerminateProcess(process: u64, exit_status: u32) -> u32 {
    gate_call(&RawCall::new(Sysno::NtTerminateProcess, &[process, exit_status as u64])).to_raw()
}

/// `NTSTATUS NtWriteFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PVOID Buffer, ULONG Length,
/// PLARGE_INTEGER ByteOffset, PULONG Key)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWriteFile(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    buffer: u64,
    length: u32,
    byte_offset: u64,
    key: u64,
) -> u32 {
    let args = [file, event, apc_routine, apc_context, io_status, buffer, length as u64, byte_offset, key];
    gate_call(&RawCall::new(Sysno::NtWriteFile, &args)).to_raw()
}
