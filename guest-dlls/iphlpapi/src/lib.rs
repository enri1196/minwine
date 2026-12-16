//! Our iphlpapi.dll (M11, D808): `GetAdaptersInfo`, which a target program
//! (2018) imports, and `GetAdaptersAddresses` (D880), which The target program's
//! a third-party DLL imports. D907: the ICMP echo calls Clair Obscur
//! imports (`IcmpCreateFile`, `IcmpSendEcho`, `IcmpCloseHandle`). The rest
//! of iphlpapi stays absent (D735).

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr;

mod imports;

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

/// `ERROR_INVALID_HANDLE`, `ERROR_NOT_SUPPORTED`, `ERROR_INSUFFICIENT_BUFFER`.
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
/// `sizeof(ICMP_ECHO_REPLY)` on x64.
const ECHO_REPLY_SIZE: u64 = 40;

/// `HANDLE IcmpCreateFile(void)` (D907): a handle a program closes with
/// `IcmpCloseHandle`. Windows' is a handle to the IP driver; minwine's
/// names an event of this process that nothing signals (inferred: no
/// program can tell, it is only passed back to the Icmp functions).
/// `INVALID_HANDLE_VALUE` with the error on a failure (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn IcmpCreateFile() -> u64 {
    let mut h = 0u64;
    // EVENT_ALL_ACCESS, a notification event, not signaled.
    let s = imports::NtCreateEvent(ptr::addr_of(&mut h), 0x1F_0003, 0, 0, 0);
    if s != 0 {
        ptr::set_last_error(imports::RtlNtStatusToDosError(s));
        return INVALID_HANDLE_VALUE;
    }
    h
}

/// `BOOL IcmpCloseHandle(HANDLE IcmpHandle)` (D907): closes the handle;
/// one that is not open is FALSE with `ERROR_INVALID_HANDLE` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn IcmpCloseHandle(h: u64) -> u32 {
    if imports::NtClose(h) != 0 {
        ptr::set_last_error(ERROR_INVALID_HANDLE);
        return 0;
    }
    1
}

/// `DWORD IcmpSendEcho(HANDLE IcmpHandle, IPAddr DestinationAddress, LPVOID
/// RequestData, WORD RequestSize, PIP_OPTION_INFORMATION RequestOptions,
/// LPVOID ReplyBuffer, DWORD ReplySize, DWORD Timeout)` (D907): 0 replies.
/// A reply buffer smaller than Learn's minimum (one `ICMP_ECHO_REPLY`, the
/// request's data and 8 bytes for an ICMP error) is
/// `ERROR_INSUFFICIENT_BUFFER` (inferred code); otherwise
/// `ERROR_NOT_SUPPORTED`: minwine's sockets carry TCP and UDP only, and no
/// echo request is sent (`limit icmp-echo`, a stub the target needs).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn IcmpSendEcho(
    _h: u64,
    _dest: u32,
    _data: u64,
    size: u16,
    _options: u64,
    reply: u64,
    reply_size: u32,
    _timeout: u32,
) -> u32 {
    if reply == 0 || u64::from(reply_size) < ECHO_REPLY_SIZE + u64::from(size) + 8 {
        ptr::set_last_error(ERROR_INSUFFICIENT_BUFFER);
        return 0;
    }
    ptr::set_last_error(ERROR_NOT_SUPPORTED);
    0
}

/// `NET_IF_COMPARTMENT_ID_PRIMARY`: the one network compartment a machine
/// without containers has (D909).
const COMPARTMENT_PRIMARY: u32 = 1;

/// `NET_IF_COMPARTMENT_ID GetCurrentThreadCompartmentId(void)` (D909): the
/// primary compartment, the only one minwine has (inferred: a thread of a
/// process outside a container is in it).
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThreadCompartmentId() -> u32 {
    COMPARTMENT_PRIMARY
}

/// `NETIO_STATUS SetCurrentThreadCompartmentId(NET_IF_COMPARTMENT_ID
/// CompartmentId)` (D909): moving to the primary compartment, where the
/// thread is, is `NO_ERROR`; another id names no compartment and is
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetCurrentThreadCompartmentId(id: u32) -> u32 {
    if id == COMPARTMENT_PRIMARY { 0 } else { ERROR_INVALID_PARAMETER }
}
