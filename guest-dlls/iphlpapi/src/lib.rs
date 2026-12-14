//! Our iphlpapi.dll (M11, D808): `GetAdaptersInfo`, which a target program
//! (2018) imports, and `GetAdaptersAddresses` (D880), which The target program's
//! a third-party DLL imports. The rest of iphlpapi stays absent (D735).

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

/// `AF_UNSPEC`, `AF_INET`, `AF_INET6`.
const AF_UNSPEC: u32 = 0;
const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;

/// `ULONG GetAdaptersAddresses(ULONG Family, ULONG Flags, PVOID Reserved,
/// PIP_ADAPTER_ADDRESSES AdapterAddresses, PULONG SizePointer)` (M11,
/// D880): `ERROR_NO_DATA`, "no addresses were found for the requested
/// parameters" (Learn), under the same `limit iphlpapi-adapters` as
/// `GetAdaptersInfo` (D808). A Windows machine always lists its loopback
/// interface here; minwine lists nothing. A family other than `AF_UNSPEC`,
/// `AF_INET` and `AF_INET6`, a non-NULL `Reserved` or a NULL `SizePointer`
/// is `ERROR_INVALID_PARAMETER` (Learn); `*SizePointer` is left as it was
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetAdaptersAddresses(family: u32, _flags: u32, reserved: u64, _out: u64, size: u64) -> u32 {
    if !matches!(family, AF_UNSPEC | AF_INET | AF_INET6) || reserved != 0 || size == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    ERROR_NO_DATA
}
