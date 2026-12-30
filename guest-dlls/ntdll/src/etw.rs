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
//! The classic provider's calls (D1277), `EtwRegisterTraceGuidsW` to
//! `EtwTraceMessage`, are the same way without a session: the control callback
//! is never called, and no handle of a session is one. Their registrations are
//! the others' too: native run 51923981536 writes to one with
//! `EtwEventWriteEx` and ends it with `EtwEventUnregister` (D1400). An
//! activity id is the thread's own state, and kept.

use core::ffi::c_void;
use core::sync::atomic::{AtomicU64, Ordering};

use alloc::vec::Vec;
use guest_common::com::Guid;
use guest_common::field;
use nt_types::abi::{Luid, Teb};
use nt_types::{Ptr, narrow};

use crate::heap::ProcessHeap;
use crate::misc::{NtAllocateLocallyUniqueId, RtlSetLastWin32Error};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, LoadSize, try_load};

const ERROR_SUCCESS: u32 = 0;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_OUTOFMEMORY: u32 = 14;
const ERROR_GEN_FAILURE: u32 = 31;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOACCESS: u32 = 998;
const ERROR_FILE_CORRUPT: u32 = 1392;
const ERROR_NO_SYSTEM_RESOURCES: u32 = 1450;

/// A `REGHANDLE`, or the `TRACEHANDLE` of a classic registration: which slot of
/// [`LIVE`] the registration has, under a number that comes once in a process. So 0 is
/// none, and the handle of a registration that ended is never another's.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct RegHandle(u64);

/// The bits of a [`RegHandle`] that say its slot.
const SLOT_BITS: u32 = 11;
/// Live registrations per process: Windows refused the 2032nd of a program that had
/// made no other (native run A31), and has some of its own.
const SLOTS: usize = 1 << SLOT_BITS;

/// Each slot holds a live registration's handle, with [`HAS_TRAITS`] once its traits
/// are set, or 0.
static LIVE: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
const HAS_TRAITS: u64 = 1 << 63;

impl RegHandle {
    /// A handle nobody had yet, for `slot`.
    fn new(slot: usize) -> RegHandle {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        RegHandle(NEXT.fetch_add(1, Ordering::Relaxed) << SLOT_BITS | slot as u64)
    }

    fn slot(self) -> &'static AtomicU64 {
        &LIVE[self.0 as usize % SLOTS]
    }

    fn is_live(self) -> bool {
        self.0 >> SLOT_BITS != 0 && self.slot().load(Ordering::Acquire) & !HAS_TRAITS == self.0
    }

    fn has_traits(self) -> bool {
        self.slot().load(Ordering::Acquire) == self.0 | HAS_TRAITS
    }

    /// Put `new` where `had` is, if that is this handle's.
    fn change(self, had: u64, new: u64) -> bool {
        self.is_live() && self.slot().compare_exchange(had, new, Ordering::AcqRel, Ordering::Relaxed).is_ok()
    }

    /// End the registration; `ERROR_INVALID_HANDLE` when there is none.
    fn unregister(self) -> u32 {
        // With its traits last: they are never taken back.
        if self.change(self.0, 0) || self.change(self.0 | HAS_TRAITS, 0) { ERROR_SUCCESS } else { ERROR_INVALID_HANDLE }
    }
}

/// A registration whose caller has not got its handle yet: it ends with this.
struct Registration(RegHandle);

impl Registration {
    /// `None` when the process has as many as it may.
    fn new() -> Option<Registration> {
        LIVE.iter().enumerate().find_map(|(i, slot)| {
            if slot.load(Ordering::Relaxed) != 0 {
                return None;
            }
            let handle = RegHandle::new(i);
            let ours = slot.compare_exchange(0, handle.0, Ordering::AcqRel, Ordering::Relaxed).is_ok();
            ours.then_some(Registration(handle))
        })
    }

    /// Tell the caller, whose registration it is from now on.
    fn give(self, out: GuestPtr<RegHandle>) {
        let (registration, ()) = ptr::keeping(self, |registration| out.write(registration.0));
        core::mem::forget(registration);
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.0.unregister();
    }
}

/// `EVENT_DESCRIPTOR`, of which nothing is looked at.
type EventDescriptor = [u64; 2];
/// `EVENT_DATA_DESCRIPTOR`, likewise.
type EventData = [u64; 2];

/// `PENABLECALLBACK`, which is never called: no session.
type EnableCallback = extern "system" fn();

/// `ULONG EtwEventRegister(LPCGUID ProviderId, PENABLECALLBACK
/// EnableCallback, PVOID CallbackContext, PREGHANDLE RegHandle)`: a new
/// handle in `*RegHandle`. The callback is never called (no session). A
/// NULL provider or handle pointer is `ERROR_INVALID_PARAMETER` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventRegister(
    provider: GuestPtr<Guid>,
    _callback: FnPtr<EnableCallback>,
    _context: GuestPtr<c_void>,
    out: GuestPtr<RegHandle>,
) -> u32 {
    if provider.is_null() || out.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    // Which provider it is matters to a session only, but it has to be there (native
    // run A31).
    touch(provider);
    let Some(registration) = Registration::new() else { return ERROR_OUTOFMEMORY };
    registration.give(out);
    ERROR_SUCCESS
}

/// Read what is at `at`, for a fault now.
fn touch<T: ptr::Pod>(at: GuestPtr<T>) {
    core::hint::black_box(at.read());
}

/// `ULONG EtwEventUnregister(REGHANDLE RegHandle)`.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventUnregister(handle: RegHandle) -> u32 {
    handle.unregister()
}

/// A write to `handle`: nothing is written, no session enabled it. The descriptor is
/// read (native run A31), the data are not.
fn write(handle: RegHandle, descriptor: GuestPtr<EventDescriptor>) -> u32 {
    if !handle.is_live() {
        return ERROR_INVALID_HANDLE;
    }
    if descriptor.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    touch(descriptor);
    ERROR_SUCCESS
}

/// `ULONG EtwEventWrite(REGHANDLE RegHandle, PCEVENT_DESCRIPTOR
/// EventDescriptor, ULONG UserDataCount, PEVENT_DATA_DESCRIPTOR UserData)`.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventWrite(
    handle: RegHandle,
    descriptor: GuestPtr<EventDescriptor>,
    _count: u32,
    _data: GuestPtr<EventData>,
) -> u32 {
    write(handle, descriptor)
}

/// `ULONG EtwEventWriteTransfer(REGHANDLE RegHandle, PCEVENT_DESCRIPTOR
/// EventDescriptor, LPCGUID ActivityId, LPCGUID RelatedActivityId, ULONG
/// UserDataCount, PEVENT_DATA_DESCRIPTOR UserData)`.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventWriteTransfer(
    handle: RegHandle,
    descriptor: GuestPtr<EventDescriptor>,
    _activity: GuestPtr<Guid>,
    _related: GuestPtr<Guid>,
    _count: u32,
    _data: GuestPtr<EventData>,
) -> u32 {
    write(handle, descriptor)
}

/// `ULONG EtwEventSetInformation(REGHANDLE RegHandle, EVENT_INFO_CLASS
/// InformationClass, PVOID EventInformation, ULONG InformationLength)`:
/// of the classes Learn names, none changes anything visible without a session.
/// `EventProviderBinaryTrackInfo` takes nothing, `EventProviderUseDescriptorType` a
/// `BOOLEAN` (Learn; its other lengths are refused in native run A31) and
/// `EventProviderSetTraits` the traits, once; another class is `ERROR_NOT_SUPPORTED`
/// (the same run).
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventSetInformation(handle: RegHandle, class: u32, info: GuestPtr<u8>, len: u32) -> u32 {
    const BINARY_TRACK_INFO: u32 = 0;
    const SET_TRAITS: u32 = 2;
    const USE_DESCRIPTOR_TYPE: u32 = 3;
    if !handle.is_live() {
        return ERROR_INVALID_HANDLE;
    }
    match class {
        BINARY_TRACK_INFO if len == 0 => ERROR_SUCCESS,
        USE_DESCRIPTOR_TYPE if len == 1 && !info.is_null() => ERROR_SUCCESS,
        SET_TRAITS if len >= 3 && !info.is_null() => set_traits(handle, GuestSlice::new(info, len as usize)),
        BINARY_TRACK_INFO | USE_DESCRIPTOR_TYPE | SET_TRAITS => ERROR_INVALID_PARAMETER,
        _ => ERROR_NOT_SUPPORTED,
    }
}

/// Give `handle` the traits at `info`. Damaged ones are `ERROR_FILE_CORRUPT` (native
/// run 51923981536, D1400), those that cannot be read `ERROR_NOACCESS`, and a provider
/// that has traits keeps them: `ERROR_GEN_FAILURE` (native run A31, D1427).
fn set_traits(handle: RegHandle, info: GuestSlice<u8>) -> u32 {
    const PAGE: usize = nt_types::layout::PAGE_SIZE as usize;
    // They say their size in 16 bits, so more is damaged.
    let n = info.len().min(usize::from(u16::MAX) + 1);
    // Before they are looked at (native run A32).
    if handle.has_traits() {
        return ERROR_GEN_FAILURE;
    }
    let readable = |i| try_load(info.ptr().add(i), LoadSize::One).is_some();
    if !(0..n).step_by(PAGE).chain([n - 1]).all(readable) {
        return ERROR_NOACCESS;
    }
    let mut traits = Vec::new_in(ProcessHeap::new());
    if traits.try_reserve_exact(n).is_err() {
        return ERROR_NOT_ENOUGH_MEMORY;
    }
    traits.resize(n, 0u8);
    GuestSlice::new(info.ptr(), n).read_into(&mut traits);
    if !are_traits(&traits) {
        ERROR_FILE_CORRUPT
    } else if handle.change(handle.0, handle.0 | HAS_TRAITS) {
        ERROR_SUCCESS
    } else if handle.is_live() {
        ERROR_GEN_FAILURE
    } else {
        ERROR_INVALID_HANDLE
    }
}

/// Are these the traits of a provider (Learn, "Provider Traits"): the size of
/// all, the provider's name with its NUL, and entries of their size, a type
/// and data? What the data are is not looked at (native run A31).
fn are_traits(t: &[u8]) -> bool {
    let size = |t: &[u8]| t.first_chunk().map(|s| usize::from(u16::from_le_bytes(*s)));
    if size(t) != Some(t.len()) {
        return false;
    }
    let Some(end) = t[2..].iter().position(|&b| b == 0) else { return false };
    let mut rest = &t[2 + end + 1..];
    while !rest.is_empty() {
        match size(rest).filter(|&n| n >= 3).and_then(|n| rest.split_at_checked(n)) {
            Some((_, r)) => rest = r,
            None => return false,
        }
    }
    true
}

/// `BOOLEAN EtwEventEnabled(REGHANDLE RegHandle, PCEVENT_DESCRIPTOR
/// EventDescriptor)`: FALSE, no session enables a provider.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventEnabled(_handle: RegHandle, _descriptor: GuestPtr<EventDescriptor>) -> u8 {
    0
}

/// `BOOLEAN EtwEventProviderEnabled(REGHANDLE RegHandle, UCHAR Level,
/// ULONGLONG Keyword)`: FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventProviderEnabled(_handle: RegHandle, _level: u8, _keyword: u64) -> u8 {
    0
}

/// `ULONG EtwEventWriteEx(REGHANDLE RegHandle, PCEVENT_DESCRIPTOR
/// EventDescriptor, ULONG64 Filter, ULONG Flags, LPCGUID ActivityId, LPCGUID
/// RelatedActivityId, ULONG UserDataCount, PEVENT_DATA_DESCRIPTOR UserData)`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EtwEventWriteEx(
    handle: RegHandle,
    descriptor: GuestPtr<EventDescriptor>,
    _filter: u64,
    _flags: u32,
    _activity: GuestPtr<Guid>,
    _related: GuestPtr<Guid>,
    _count: u32,
    _data: GuestPtr<EventData>,
) -> u32 {
    write(handle, descriptor)
}

/// `ULONG EtwEventWriteFull(REGHANDLE RegHandle, PCEVENT_DESCRIPTOR
/// EventDescriptor, USHORT EventProperty, LPCGUID ActivityId, LPCGUID
/// RelatedActivityId, ULONG UserDataCount, PEVENT_DATA_DESCRIPTOR UserData)`
/// (Learn's developer notes).
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventWriteFull(
    handle: RegHandle,
    descriptor: GuestPtr<EventDescriptor>,
    _property: u16,
    _activity: GuestPtr<Guid>,
    _related: GuestPtr<Guid>,
    _count: u32,
    _data: GuestPtr<EventData>,
) -> u32 {
    write(handle, descriptor)
}

/// `ULONG EtwEventWriteString(REGHANDLE RegHandle, UCHAR Level, ULONGLONG
/// Keyword, PCWSTR String)`: `EtwEventWrite` of a descriptor made here (Learn),
/// so only the handle and a NULL string can be wrong; the string is not read (native
/// run A31).
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventWriteString(handle: RegHandle, _level: u8, _keyword: u64, string: GuestPtr<u16>) -> u32 {
    let mut descriptor: EventDescriptor = [0; 2];
    let descriptor = if string.is_null() { GuestPtr::null() } else { GuestPtr::of(&mut descriptor) };
    write(handle, descriptor)
}

/// `ULONG EtwEventActivityIdControl(ULONG ControlCode, LPGUID ActivityId)`: the
/// thread's activity id, in its TEB, is read, set, swapped or made anew.
#[unsafe(no_mangle)]
pub extern "system" fn EtwEventActivityIdControl(code: u32, id: GuestPtr<Guid>) -> u32 {
    /// `EVENT_ACTIVITY_CTRL_*`.
    const GET: u32 = 1;
    const SET: u32 = 2;
    const CREATE: u32 = 3;
    const GET_SET: u32 = 4;
    const CREATE_SET: u32 = 5;
    if id.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let own = field!(ptr::this_teb(), Teb.activity_id);
    let was = own.read();
    match code {
        GET => id.write(was),
        SET => own.write(id.read()),
        CREATE => id.write(new_activity()),
        GET_SET => {
            let new = id.read();
            id.write(was);
            own.write(new);
        }
        CREATE_SET => {
            id.write(was);
            own.write(new_activity());
        }
        _ => return ERROR_INVALID_PARAMETER,
    }
    ERROR_SUCCESS
}

/// An activity id no process has until the system restarts: the time and a
/// LUID, which names this process and counts.
fn new_activity() -> Guid {
    let (time, mut luid) = (crate::time::RtlGetSystemTimePrecise(), Luid { low_part: 0, high_part: 0 });
    NtAllocateLocallyUniqueId(GuestPtr::of(&mut luid));
    let id = u64::from(luid.low_part) | u64::from(luid.high_part as u32) << 32;
    (u128::from(time) | u128::from(id) << 64).to_le_bytes()
}

// ------------------------------------------------------------ classic providers

/// `TRACE_GUID_REGISTRATION`: an event class and its handle.
#[repr(C)]
pub struct TraceGuidRegistration {
    guid: GuestPtr<Guid>,
    handle: Ptr, // raw-address: a registration is a number
}

/// `WMIDPREQUEST`, which is never called: no session.
type ControlCallback = extern "system" fn();

/// `ULONG EtwRegisterTraceGuidsW(WMIDPREQUEST RequestAddress, PVOID
/// RequestContext, LPCGUID ControlGuid, ULONG GuidCount,
/// PTRACE_GUID_REGISTRATION TraceGuidReg, LPCWSTR MofImagePath, LPCWSTR
/// MofResourceName, PTRACEHANDLE RegistrationHandle)`: the callback is never
/// called (no session). `EventRegister`'s registrations are counted with these.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EtwRegisterTraceGuidsW(
    callback: FnPtr<ControlCallback>,
    _context: GuestPtr<c_void>,
    control: GuestPtr<Guid>,
    count: u32,
    classes: GuestPtr<TraceGuidRegistration>,
    _image: GuestPtr<u16>,
    _resource: GuestPtr<u16>,
    out: GuestPtr<RegHandle>,
) -> u32 {
    if callback.is_null() || control.is_null() || out.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let Some(registration) = Registration::new() else { return ERROR_NO_SYSTEM_RESOURCES };
    let (registration, ()) = ptr::keeping(registration, |_| {
        if !classes.is_null() {
            for i in 0..count as usize {
                // Handles of event classes only name them.
                field!(classes.add(i), TraceGuidRegistration.handle).write(narrow(RegHandle::new(0).0));
            }
        }
    });
    registration.give(out);
    ERROR_SUCCESS
}

/// `ULONG EtwUnregisterTraceGuids(TRACEHANDLE RegistrationHandle)`.
#[unsafe(no_mangle)]
pub extern "system" fn EtwUnregisterTraceGuids(handle: RegHandle) -> u32 {
    handle.unregister()
}

/// `TRACEHANDLE EtwGetTraceLoggerHandle(PVOID Buffer)`: the session's handle a
/// control callback's `WNODE_HEADER` has as its `HistoricalContext`; NULL is
/// `INVALID_HANDLE_VALUE`, a pointer's -1 (0xFFFFFFFF in a 32-bit process),
/// with `ERROR_INVALID_PARAMETER` (native run 51923981536, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn EtwGetTraceLoggerHandle(buffer: GuestPtr<WnodeHeader>) -> SessionHandle {
    if buffer.is_null() {
        RtlSetLastWin32Error(ERROR_INVALID_PARAMETER);
        return SessionHandle(nt_types::wide(Ptr::MAX)); // raw-address: INVALID_HANDLE_VALUE
    }
    field!(buffer, WnodeHeader.historical_context).read()
}

/// A session's `TRACEHANDLE`.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct SessionHandle(u64);

/// `WNODE_HEADER`, as far as it is read.
#[repr(C)]
pub struct WnodeHeader {
    buffer_size: u32,
    provider_id: u32,
    historical_context: SessionHandle,
}

/// `ULONG EtwGetTraceEnableFlags(TRACEHANDLE TraceHandle)`: a session's handle
/// has them in its upper half; whether a session has it is not asked (native
/// run 51923981536, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn EtwGetTraceEnableFlags(session: SessionHandle) -> u32 {
    (session.0 >> 32) as u32
}

/// `UCHAR EtwGetTraceEnableLevel(TRACEHANDLE TraceHandle)`, likewise from the
/// byte after the session's number.
#[unsafe(no_mangle)]
pub extern "system" fn EtwGetTraceEnableLevel(session: SessionHandle) -> u8 {
    (session.0 >> 16) as u8
}

/// `ULONG EtwTraceMessageVa(TRACEHANDLE LoggerHandle, ULONG MessageFlags,
/// LPCGUID MessageGuid, USHORT MessageNumber, va_list MessageArgList)`: no
/// session has the handle, whatever the flags are (native run 51923981536).
#[unsafe(no_mangle)]
pub extern "system" fn EtwTraceMessageVa(
    _session: SessionHandle,
    _flags: u32,
    _guid: GuestPtr<Guid>,
    _number: u16,
    _args: GuestPtr<c_void>,
) -> u32 {
    ERROR_INVALID_HANDLE
}

/// `ULONG __cdecl EtwTraceMessage(TRACEHANDLE LoggerHandle, ULONG MessageFlags,
/// LPCGUID MessageGuid, USHORT MessageNumber, ...)`: nothing is written, so the
/// arguments after the number are not looked at.
#[unsafe(no_mangle)]
pub extern "C" fn EtwTraceMessage(_session: SessionHandle, _flags: u32, _guid: GuestPtr<Guid>, _number: u16) -> u32 {
    ERROR_INVALID_HANDLE
}
