//! Our powrprof.dll (M10 Witcher 3, D770): `CallNtPowerInformation`. The
//! Witcher 3 asks it `ProcessorInformation` (a `PROCESSOR_POWER_INFORMATION`
//! per processor) for the CPU's clock rates, and logs 0 MHz when the call
//! fails.
//!
//! minwine does not read the host's processor clock rates or power state
//! yet, so every level is answered `STATUS_NOT_SUPPORTED`: a limit of
//! minwine's, not Windows behaviour (Windows answers the documented levels
//! with `STATUS_SUCCESS`). A too-small buffer is not checked first.

#![no_std]
#![allow(non_snake_case)]

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// `STATUS_NOT_SUPPORTED`.
const STATUS_NOT_SUPPORTED: u32 = 0xC000_00BB;

/// `NTSTATUS CallNtPowerInformation(POWER_INFORMATION_LEVEL
/// InformationLevel, PVOID InputBuffer, ULONG InputBufferLength, PVOID
/// OutputBuffer, ULONG OutputBufferLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn CallNtPowerInformation(
    _level: u32,
    _input: u64,
    _input_len: u32,
    _output: u64,
    _output_len: u32,
) -> u32 {
    STATUS_NOT_SUPPORTED
}
