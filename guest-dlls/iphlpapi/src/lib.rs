//! Our iphlpapi.dll (M11, D808): `GetAdaptersInfo`, which God of War
//! (2018) imports. The rest of iphlpapi stays absent (D735).

#![no_std]
#![allow(non_snake_case)]

guest_common::dll_entry!();

/// `ERROR_INVALID_PARAMETER`, `ERROR_NO_DATA`.
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NO_DATA: u32 = 232;

/// `ULONG GetAdaptersInfo(PIP_ADAPTER_INFO AdapterInfo, PULONG
/// SizePointer)`: `ERROR_NO_DATA`, "no adapter information exists for the
/// local computer" (Learn), the answer of a Windows machine without
/// network adapters. minwine does not hand the host's adapters (their
/// hardware addresses among them) to a program (`limit
/// iphlpapi-adapters`, D808). A NULL `SizePointer` is
/// `ERROR_INVALID_PARAMETER` (Learn); `*SizePointer` is left as it was
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetAdaptersInfo(_info: u64, size: u64) -> u32 {
    if size == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    ERROR_NO_DATA
}
