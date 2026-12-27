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
//! (Windows answers the documented levels with `STATUS_SUCCESS`). A level past
//! the last is `STATUS_INVALID_PARAMETER` (native run B1).
//!
//! A level that only asks takes no input: "the lpInBuffer parameter must be
//! NULL; otherwise the function returns ERROR_INVALID_PARAMETER" (Learn). It is
//! `STATUS_INVALID_PARAMETER`, unless the input has no length, and so is an
//! output that is NULL or has no room (native run L1, D1442).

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
    /// The last level that Windows knows (observed: 97 is the first that it
    /// refuses).
    const LAST: u32 = 96;

    /// The levels that only ask, whose answers to bad arguments were observed:
    /// `SystemPowerCapabilities`, `SystemBatteryState`, `ProcessorInformation`,
    /// `SystemPowerInformation`, `LastWakeTime`, `LastSleepTime` and
    /// `SystemExecutionState`.
    fn only_asks(self) -> bool {
        matches!(self.0, 4 | 5 | 11 | 12 | 14 | 15 | 16)
    }
}

/// `NTSTATUS CallNtPowerInformation(POWER_INFORMATION_LEVEL
/// InformationLevel, PVOID InputBuffer, ULONG InputBufferLength, PVOID
/// OutputBuffer, ULONG OutputBufferLength)`. What the buffers hold depends on
/// the level.
#[unsafe(no_mangle)]
pub extern "system" fn CallNtPowerInformation(
    level: PowerInformationLevel,
    input: GuestPtr<u8>,
    input_len: u32,
    output: GuestPtr<u8>,
    output_len: u32,
) -> NtStatus {
    let takes_input = !input.is_null() && input_len != 0;
    let asks_wrongly = level.only_asks() && (takes_input || output.is_null() || output_len == 0);
    if asks_wrongly || level.0 > PowerInformationLevel::LAST {
        return NtStatus::INVALID_PARAMETER;
    }
    let args = [u64::from(level.0), output.addr(), u64::from(output_len)];
    ptr::gate_call(&RawCall::new(Sysno::MinwinePowerInformation, &args))
}
