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

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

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

fn live(handle: u64) -> bool {
    handle != 0 && LIVE.iter().any(|s| s.load(Ordering::Acquire) == handle)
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
    let handle = NEXT.fetch_add(1, Ordering::Relaxed);
    for s in &LIVE {
        if s.compare_exchange(0, handle, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            crate::ptr::write_u64(out, handle);
            return ERROR_SUCCESS;
        }
    }
    crate::ptr::write_u64(out, 0);
    ERROR_NO_SYSTEM_RESOURCES
}

/// `ULONG EtwEventUnregister(REGHANDLE RegHandle)`.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventUnregister(handle: u64) -> u32 {
    if handle != 0 {
        for s in &LIVE {
            if s.compare_exchange(handle, 0, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
                return ERROR_SUCCESS;
            }
        }
    }
    ERROR_INVALID_HANDLE
}

/// A write to `handle`: nothing is written, no session enabled it.
fn write(handle: u64, descriptor: u64) -> u32 {
    if !live(handle) {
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
    if !live(handle) {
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
