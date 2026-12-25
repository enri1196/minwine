//! Event Tracing for Windows, provider side (D771): `EtwEventRegister` and
//! the calls a registered provider makes, which advapi32's `Event*`
//! functions forward to.
//!
//! minwine has no ETW sessions, so no controller ever enables a provider:
//! registration hands out a handle and never calls the enable callback,
//! `EtwEventEnabled` and `EtwEventProviderEnabled` are FALSE, and a write
//! to a provider that is not enabled is `ERROR_SUCCESS` with nothing
//! written (Learn, EventWrite: an event is written only when a session has
//! enabled the provider). A handle that was never registered, or was
//! unregistered, is `ERROR_INVALID_HANDLE` (inferred; m10_witcher_imports
//! prints Windows' answer as an observe line).
//!
//! The classic provider's calls (D1167), `EtwRegisterTraceGuidsW` to
//! `EtwTraceMessage`, are the same way without a session: the control callback
//! is never called, and no handle of a session is one. An activity id is the
//! thread's own state, and kept.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use nt_types::abi::Teb;
use nt_types::{Ptr, narrow, wide};

use crate::misc::{NtAllocateLocallyUniqueId, RtlSetLastWin32Error};
use crate::ptr::{self, GuestPtr, addr_of, write_u64};

const ERROR_SUCCESS: u32 = 0;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_NO_SYSTEM_RESOURCES: u32 = 1450;

/// Live registrations per process (Windows' own limit is not documented).
const SLOTS: usize = 1024;

/// Each slot holds a live registration's handle, or 0.
static LIVE: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
/// The next handle: never 0, never reused within the process.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// What the handles of classic registrations have and others do not.
const CLASSIC: u64 = 1 << 62;

fn live(handle: u64) -> bool {
    handle != 0 && LIVE.iter().any(|s| s.load(Ordering::Acquire) == handle)
}

/// Keep a new registration's handle, with the bits `kind`; `None` when the
/// process has as many as it may.
fn register(kind: u64) -> Option<u64> {
    let handle = NEXT.fetch_add(1, Ordering::Relaxed) | kind;
    let free = |s: &&AtomicU64| s.compare_exchange(0, handle, Ordering::AcqRel, Ordering::Relaxed).is_ok();
    LIVE.iter().find(free).map(|_| handle)
}

/// End the registration `handle`; false when there is none.
fn unregister(handle: u64) -> bool {
    let ours = |s: &AtomicU64| s.compare_exchange(handle, 0, Ordering::AcqRel, Ordering::Relaxed).is_ok();
    handle != 0 && LIVE.iter().any(ours)
}

/// `ULONG EtwEventRegister(LPCGUID ProviderId, PENABLECALLBACK
/// EnableCallback, PVOID CallbackContext, PREGHANDLE RegHandle)`: a new
/// handle in `*RegHandle`. The callback is never called (no session). A
/// NULL provider or handle pointer is `ERROR_INVALID_PARAMETER` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventRegister(provider: Ptr, _callback: Ptr, _context: Ptr, out: Ptr) -> u32 {
    let provider = nt_types::wide(provider);
    let _callback = nt_types::wide(_callback);
    let _context = nt_types::wide(_context);
    let out = nt_types::wide(out);
    if provider == 0 || out == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let handle = register(0);
    write_u64(out, handle.unwrap_or(0));
    if handle.is_some() { ERROR_SUCCESS } else { ERROR_NO_SYSTEM_RESOURCES }
}

/// `ULONG EtwEventUnregister(REGHANDLE RegHandle)`.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventUnregister(handle: u64) -> u32 {
    if handle & CLASSIC == 0 && unregister(handle) { ERROR_SUCCESS } else { ERROR_INVALID_HANDLE }
}

/// A write to `handle`: nothing is written, no session enabled it.
fn write(handle: u64, descriptor: u64) -> u32 {
    if handle & CLASSIC != 0 || !live(handle) {
        return ERROR_INVALID_HANDLE;
    }
    if descriptor == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    ERROR_SUCCESS
}

/// `ULONG EtwEventWrite(REGHANDLE RegHandle, PCEVENT_DESCRIPTOR
/// EventDescriptor, ULONG UserDataCount, PEVENT_DATA_DESCRIPTOR UserData)`.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventWrite(handle: u64, descriptor: Ptr, _count: u32, _data: Ptr) -> u32 {
    let descriptor = nt_types::wide(descriptor);
    let _data = nt_types::wide(_data);
    write(handle, descriptor)
}

/// `ULONG EtwEventWriteTransfer(REGHANDLE RegHandle, PCEVENT_DESCRIPTOR
/// EventDescriptor, LPCGUID ActivityId, LPCGUID RelatedActivityId, ULONG
/// UserDataCount, PEVENT_DATA_DESCRIPTOR UserData)`.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventWriteTransfer(
    handle: u64,
    descriptor: Ptr,
    _activity: Ptr,
    _related: Ptr,
    _count: u32,
    _data: Ptr,
) -> u32 {
    let descriptor = nt_types::wide(descriptor);
    let _activity = nt_types::wide(_activity);
    let _related = nt_types::wide(_related);
    let _data = nt_types::wide(_data);
    write(handle, descriptor)
}

/// `ULONG EtwEventSetInformation(REGHANDLE RegHandle, EVENT_INFO_CLASS
/// InformationClass, PVOID EventInformation, ULONG InformationLength)`:
/// the classes Learn names (`EventProviderBinaryTrackInfo` to
/// `EventProviderUseDescriptorType`) are accepted and change nothing
/// visible without a session; another class is `ERROR_NOT_SUPPORTED`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventSetInformation(handle: u64, class: u32, _info: Ptr, _len: u32) -> u32 {
    let _info = nt_types::wide(_info);
    if handle & CLASSIC != 0 || !live(handle) {
        return ERROR_INVALID_HANDLE;
    }
    if class > 3 { ERROR_NOT_SUPPORTED } else { ERROR_SUCCESS }
}

/// `BOOLEAN EtwEventEnabled(REGHANDLE RegHandle, PCEVENT_DESCRIPTOR
/// EventDescriptor)`: FALSE, no session enables a provider.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventEnabled(_handle: u64, _descriptor: Ptr) -> u8 {
    let _descriptor = nt_types::wide(_descriptor);
    0
}

/// `BOOLEAN EtwEventProviderEnabled(REGHANDLE RegHandle, UCHAR Level,
/// ULONGLONG Keyword)`: FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventProviderEnabled(_handle: u64, _level: u8, _keyword: u64) -> u8 {
    0
}

/// `ULONG EtwEventWriteEx(REGHANDLE RegHandle, PCEVENT_DESCRIPTOR
/// EventDescriptor, ULONG64 Filter, ULONG Flags, LPCGUID ActivityId, LPCGUID
/// RelatedActivityId, ULONG UserDataCount, PEVENT_DATA_DESCRIPTOR UserData)`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EtwEventWriteEx(
    handle: u64,
    descriptor: Ptr,
    _filter: u64,
    _flags: u32,
    _activity: Ptr,
    _related: Ptr,
    _count: u32,
    _data: Ptr,
) -> u32 {
    write(handle, wide(descriptor))
}

/// `ULONG EtwEventWriteFull(REGHANDLE RegHandle, PCEVENT_DESCRIPTOR
/// EventDescriptor, USHORT EventProperty, LPCGUID ActivityId, LPCGUID
/// RelatedActivityId, ULONG UserDataCount, PEVENT_DATA_DESCRIPTOR UserData)`
/// (Learn's developer notes).
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventWriteFull(
    handle: u64,
    descriptor: Ptr,
    _property: u16,
    _activity: Ptr,
    _related: Ptr,
    _count: u32,
    _data: Ptr,
) -> u32 {
    write(handle, wide(descriptor))
}

/// `ULONG EtwEventWriteString(REGHANDLE RegHandle, UCHAR Level, ULONGLONG
/// Keyword, PCWSTR String)`: `EtwEventWrite` of a descriptor made here (Learn),
/// so only the handle and a NULL string can be wrong.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventWriteString(handle: u64, _level: u8, _keyword: u64, string: Ptr) -> u32 {
    write(handle, wide(string))
}

/// `ULONG EtwEventActivityIdControl(ULONG ControlCode, LPGUID ActivityId)`: the
/// thread's activity id, in its TEB, is read, set, swapped or made anew.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventActivityIdControl(code: u32, id: Ptr) -> u32 {
    /// `EVENT_ACTIVITY_CTRL_*`.
    const GET: u32 = 1;
    const SET: u32 = 2;
    const CREATE: u32 = 3;
    const GET_SET: u32 = 4;
    const CREATE_SET: u32 = 5;
    if id == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let id = GuestPtr::<[u8; 16]>::new(wide(id));
    let own = field!(ptr::this_teb(), Teb.activity_id);
    let was = own.read();
    match code {
        GET => id.write(was),
        SET => own.write(id.read()),
        CREATE => id.write(new_activity()),
        GET_SET => {
            own.write(id.read());
            id.write(was);
        }
        CREATE_SET => {
            own.write(new_activity());
            id.write(was);
        }
        _ => return ERROR_INVALID_PARAMETER,
    }
    ERROR_SUCCESS
}

/// An activity id no process has until the system restarts: the time and a
/// LUID, which names this process and counts.
fn new_activity() -> [u8; 16] {
    let (time, mut luid) = (crate::time::RtlGetSystemTimePrecise(), 0u64);
    NtAllocateLocallyUniqueId(narrow(addr_of(&mut luid)));
    (u128::from(time) | u128::from(luid) << 64).to_le_bytes()
}

// ------------------------------------------------------------ classic providers

/// `TRACE_GUID_REGISTRATION`.
#[repr(C)]
struct TraceGuidRegistration {
    guid: Ptr,
    handle: Ptr,
}

/// `ULONG EtwRegisterTraceGuidsW(WMIDPREQUEST RequestAddress, PVOID
/// RequestContext, LPCGUID ControlGuid, ULONG GuidCount,
/// PTRACE_GUID_REGISTRATION TraceGuidReg, LPCWSTR MofImagePath, LPCWSTR
/// MofResourceName, PTRACEHANDLE RegistrationHandle)`: the callback is never
/// called (no session). A process registers "up to 1,024 provider GUIDs",
/// `EventRegister`'s among them (Learn).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EtwRegisterTraceGuidsW(
    callback: Ptr,
    _context: Ptr,
    control: Ptr,
    count: u32,
    guids: Ptr,
    _image: Ptr,
    _resource: Ptr,
    out: Ptr,
) -> u32 {
    if callback == 0 || control == 0 || out == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let Some(handle) = register(CLASSIC) else { return ERROR_NO_SYSTEM_RESOURCES };
    if guids != 0 {
        let guids = GuestPtr::<TraceGuidRegistration>::new(wide(guids));
        for i in 0..count as usize {
            // Handles of event classes only name them.
            let class = NEXT.fetch_add(1, Ordering::Relaxed);
            field!(guids.add(i), TraceGuidRegistration.handle).write(narrow(class));
        }
    }
    write_u64(wide(out), handle);
    ERROR_SUCCESS
}

/// `ULONG EtwUnregisterTraceGuids(TRACEHANDLE RegistrationHandle)`.
#[unsafe(no_mangle)]
pub extern "system" fn EtwUnregisterTraceGuids(handle: u64) -> u32 {
    if handle & CLASSIC != 0 && unregister(handle) { ERROR_SUCCESS } else { ERROR_INVALID_PARAMETER }
}

/// `TRACEHANDLE EtwGetTraceLoggerHandle(PVOID Buffer)`: the session's handle a
/// control callback's `WNODE_HEADER` has as its `HistoricalContext`; NULL is
/// `INVALID_HANDLE_VALUE` with `ERROR_INVALID_PARAMETER` (Learn has the value,
/// the error is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EtwGetTraceLoggerHandle(buffer: Ptr) -> u64 {
    if buffer == 0 {
        RtlSetLastWin32Error(ERROR_INVALID_PARAMETER);
        return u64::MAX;
    }
    // `BufferSize` and `ProviderId` come first.
    GuestPtr::<u64>::new(wide(buffer)).add(1).read()
}

/// `ULONG EtwGetTraceEnableFlags(TRACEHANDLE TraceHandle)`: no session has the
/// handle, which is 0 with the last error (Learn); which one is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn EtwGetTraceEnableFlags(_handle: u64) -> u32 {
    RtlSetLastWin32Error(ERROR_INVALID_HANDLE);
    0
}

/// `UCHAR EtwGetTraceEnableLevel(TRACEHANDLE TraceHandle)`, likewise.
#[unsafe(no_mangle)]
pub extern "system" fn EtwGetTraceEnableLevel(_handle: u64) -> u8 {
    RtlSetLastWin32Error(ERROR_INVALID_HANDLE);
    0
}

/// `ULONG EtwTraceMessageVa(TRACEHANDLE LoggerHandle, ULONG MessageFlags,
/// LPCGUID MessageGuid, USHORT MessageNumber, va_list MessageArgList)`: no
/// session has the handle.
#[unsafe(no_mangle)]
pub extern "system" fn EtwTraceMessageVa(_session: u64, flags: u32, _guid: Ptr, _number: u16, _args: Ptr) -> u32 {
    trace_message(flags)
}

/// `ULONG __cdecl EtwTraceMessage(TRACEHANDLE LoggerHandle, ULONG MessageFlags,
/// LPCGUID MessageGuid, USHORT MessageNumber, ...)`: nothing is written, so the
/// arguments after the number are not looked at.
#[unsafe(no_mangle)]
pub extern "C" fn EtwTraceMessage(_session: u64, flags: u32, _guid: Ptr, _number: u16) -> u32 {
    trace_message(flags)
}

fn trace_message(flags: u32) -> u32 {
    /// `TRACE_MESSAGE_FLAG_MASK`.
    const KNOWN: u32 = 0xFFFF;
    if flags & !KNOWN != 0 { ERROR_INVALID_PARAMETER } else { ERROR_INVALID_HANDLE }
}
