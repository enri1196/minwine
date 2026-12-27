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
//!
//! `ProcessorInformation` takes no input: "the lpInBuffer parameter must be
//! NULL; otherwise the function returns ERROR_INVALID_PARAMETER" (Learn). The
//! function returns an `NTSTATUS`, so `STATUS_INVALID_PARAMETER` (inferred,
//! D1440).

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr::{self, GuestPtr};
use nt_types::{NtStatus, RawCall, Sysno};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// `POWER_INFORMATION_LEVEL`: which information a program asks for or sets.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct PowerInformationLevel(u32);

impl PowerInformationLevel {
    const PROCESSOR_INFORMATION: PowerInformationLevel = PowerInformationLevel(11);
}

/// `NTSTATUS CallNtPowerInformation(POWER_INFORMATION_LEVEL
/// InformationLevel, PVOID InputBuffer, ULONG InputBufferLength, PVOID
/// OutputBuffer, ULONG OutputBufferLength)`. What the buffers hold depends on
/// the level.
#[unsafe(no_mangle)]
pub extern "system" fn CallNtPowerInformation(
    level: PowerInformationLevel,
    input: GuestPtr<u8>,
    _input_len: u32,
    output: GuestPtr<u8>,
    output_len: u32,
) -> NtStatus {
    if level == PowerInformationLevel::PROCESSOR_INFORMATION && !input.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let args = [u64::from(level.0), output.addr(), u64::from(output_len)];
    ptr::gate_call(&RawCall::new(Sysno::MinwinePowerInformation, &args))
}
