//! Our powrprof.dll (M10 target program, D770, D778): `CallNtPowerInformation`.
//! The target program asks it `ProcessorInformation` (a
//! `PROCESSOR_POWER_INFORMATION` per processor) for the CPU's clock rates,
//! and logs 0 MHz when the call fails.
//!
//! The call is minwine's syscall `MinwinePowerInformation` (Windows'
//! powrprof calls ntdll's `NtPowerInformation`, which minwine leaves
//! unexported: wontfix, D436). minwine answers `ProcessorInformation`
//! from the host's processors (D778: the clock
//! rates of the processors D777's topology describes; a buffer short of
//! them all is `STATUS_BUFFER_TOO_SMALL`, observed). Every other level is
//! `STATUS_NOT_SUPPORTED`: a limit of minwine's, not Windows behaviour
//! (Windows answers the documented levels with `STATUS_SUCCESS`).

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr;
use nt_types::Ptr;
use nt_types::{RawCall, Sysno};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// `NTSTATUS CallNtPowerInformation(POWER_INFORMATION_LEVEL
/// InformationLevel, PVOID InputBuffer, ULONG InputBufferLength, PVOID
/// OutputBuffer, ULONG OutputBufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn CallNtPowerInformation(
    level: u32,
    _input: Ptr,
    _input_len: u32,
    output: Ptr,
    output_len: u32,
) -> u32 {
    let output = nt_types::wide(output);
    ptr::gate_call(&RawCall::new(Sysno::MinwinePowerInformation, &[u64::from(level), output, u64::from(output_len)])).0
}
