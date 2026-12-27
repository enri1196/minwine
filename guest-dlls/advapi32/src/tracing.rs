//! Event tracing (`evntrace.h`, D1308). A provider's functions are ntdll's
//! (D771, D1277). minwine has no trace sessions: what starts one is refused
//! (`limit tracing-sessions`), what names one says that it is not running,
//! and a program that waits for a session's events is told the same by
//! `ProcessTrace`, where Learn has that answer. A log file cannot be read
//! (`limit tracing-files`): Learn does not document its format.

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::SpinLock;
use nt_types::abi::{EventTraceLogfileStart, EventTraceProperties};
use nt_types::{Ptr, SPtr, wide};

use crate::old::store::{self, Units, fail};
use crate::old::{self as k, ProcessHeap};

/// What the functions give back: `ERROR_SUCCESS` or the error.
type R<T> = Result<T, u32>;

const ERROR_SUCCESS: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_BAD_LENGTH: u32 = 24;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_BAD_PATHNAME: u32 = 161;
const ERROR_FILE_CORRUPT: u32 = 1392;
const ERROR_NO_SYSTEM_RESOURCES: u32 = 1450;
const ERROR_INVALID_TIME: u32 = 1901;
const ERROR_WMI_GUID_NOT_FOUND: u32 = 4200;
const ERROR_WMI_INSTANCE_NOT_FOUND: u32 = 4201;

fn code(r: R<()>) -> u32 {
    r.err().unwrap_or(ERROR_SUCCESS)
}

fn refused(what: &[u8], e: u32) -> u32 {
    guest_common::log::log(&[what, b": minwine has no event tracing sessions"]);
    e
}

/// `ULONG __cdecl TraceMessage(TRACEHANDLE SessionHandle, ULONG
/// MessageFlags, LPCGUID MessageGuid, USHORT MessageNumber, ...)` (D1203),
/// the older form of ETW's provider side: the session handle comes from
/// `GetTraceLoggerHandle` or `StartTrace`, neither of which minwine has, so
/// no handle names a session: `ERROR_INVALID_HANDLE` (Learn), returned and
/// not set. The arguments after the number are the caller's to clean up.
#[unsafe(no_mangle)]
pub extern "C" fn TraceMessage(_session: u64, _flags: u32, _guid: Ptr, _number: u32) -> u32 {
    ERROR_INVALID_HANDLE
}

// ---------------------------------------------------------------------------
// Controllers.

/// `sizeof(EVENT_TRACE_PROPERTIES)`.
const PROPERTIES: u32 = size_of::<EventTraceProperties>() as u32;
/// `SystemTraceControlGuid`, the kernel's own provider.
const SYSTEM_TRACE: [u8; 16] = 0x3969_a808_6000_829a_11d2_3204_9e81_4aad_u128.to_le_bytes();

/// A session's name: at most 1,024 characters (Learn).
fn session_name(name: Ptr, ansi: bool) -> R<Option<Units>> {
    store::text(wide(name), ansi, 1024, ERROR_INVALID_PARAMETER)
}

/// The properties, checked as Learn lists it: there, of a valid size, and
/// each name's place inside.
fn properties(p: Ptr) -> R<EventTraceProperties> {
    if p == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if GuestPtr::<u32>::new(wide(p)).read() < PROPERTIES {
        return Err(ERROR_BAD_LENGTH);
    }
    let e = GuestPtr::<EventTraceProperties>::new(wide(p)).read();
    let good = |o: u32| o == 0 || (o >= PROPERTIES && o < e.size);
    if good(e.log_file_name) && good(e.logger_name) { Ok(e) } else { Err(ERROR_INVALID_PARAMETER) }
}

/// Is there room for the session's name and a NUL where the properties say?
fn has_room(e: &EventTraceProperties, name: &Units, ansi: bool) -> bool {
    let n = (name.len() as u32 + 1) * if ansi { 1 } else { 2 };
    e.logger_name == 0 || e.size - e.logger_name >= n
}

fn kernel_logger(name: &Units) -> bool {
    name.iter().copied().eq("NT Kernel Logger".encode_utf16())
}

/// `StartTrace`: arguments Windows takes are `ERROR_NO_SYSTEM_RESOURCES`,
/// what it says when no more sessions can be made (Learn).
fn start(id: Ptr, name: Ptr, props: Ptr, ansi: bool) -> R<()> {
    if id == 0 || name == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let e = properties(props)?;
    ptr::write_u64(wide(id), 0);
    let name = session_name(name, ansi)?.unwrap_or(store::new_units());
    if e.guid == SYSTEM_TRACE && !kernel_logger(&name) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if !has_room(&e, &name, ansi) {
        return Err(ERROR_BAD_LENGTH);
    }
    if e.log_file_mode == 0 && e.log_file_name == 0 {
        return Err(ERROR_BAD_PATHNAME);
    }
    Err(refused(b"StartTrace", ERROR_NO_SYSTEM_RESOURCES))
}

/// `ULONG StartTraceW(CONTROLTRACE_ID *TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn StartTraceW(id: Ptr, name: Ptr, props: Ptr) -> u32 {
    code(start(id, name, props, false))
}

/// `ULONG StartTraceA(CONTROLTRACE_ID *TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn StartTraceA(id: Ptr, name: Ptr, props: Ptr) -> u32 {
    code(start(id, name, props, true))
}

/// `ControlTrace` and the functions it replaces: no session has a name, and
/// no id is one's, `ERROR_INVALID_HANDLE` without a name (native run
/// 52106714478, D1417).
fn control(id: u64, name: Ptr, props: Ptr, ansi: bool) -> R<()> {
    let e = properties(props)?;
    let unnamed = if id == 0 { ERROR_INVALID_PARAMETER } else { ERROR_INVALID_HANDLE };
    let name = session_name(name, ansi)?.ok_or(unnamed)?;
    if e.guid == SYSTEM_TRACE && !kernel_logger(&name) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if has_room(&e, &name, ansi) { Err(ERROR_WMI_INSTANCE_NOT_FOUND) } else { Err(ERROR_BAD_LENGTH) }
}

/// `ULONG ControlTraceW(CONTROLTRACE_ID TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties, ULONG ControlCode)`: a code that is
/// none of `EVENT_TRACE_CONTROL_*` is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ControlTraceW(id: u64, name: Ptr, props: Ptr, control_code: u32) -> u32 {
    control_trace(id, name, props, control_code, false)
}

/// `ULONG ControlTraceA(CONTROLTRACE_ID TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties, ULONG ControlCode)`
#[unsafe(no_mangle)]
pub extern "system" fn ControlTraceA(id: u64, name: Ptr, props: Ptr, control_code: u32) -> u32 {
    control_trace(id, name, props, control_code, true)
}

fn control_trace(id: u64, name: Ptr, props: Ptr, control_code: u32, ansi: bool) -> u32 {
    /// `EVENT_TRACE_CONTROL_CONVERT_TO_REALTIME`.
    const LAST: u32 = 5;
    if control_code > LAST { ERROR_INVALID_PARAMETER } else { code(control(id, name, props, ansi)) }
}

/// `ULONG StopTraceW(CONTROLTRACE_ID TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn StopTraceW(id: u64, name: Ptr, props: Ptr) -> u32 {
    code(control(id, name, props, false))
}

/// `ULONG StopTraceA(CONTROLTRACE_ID TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn StopTraceA(id: u64, name: Ptr, props: Ptr) -> u32 {
    code(control(id, name, props, true))
}

/// `ULONG QueryTraceW(CONTROLTRACE_ID TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryTraceW(id: u64, name: Ptr, props: Ptr) -> u32 {
    code(control(id, name, props, false))
}

/// `ULONG QueryTraceA(CONTROLTRACE_ID TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryTraceA(id: u64, name: Ptr, props: Ptr) -> u32 {
    code(control(id, name, props, true))
}

/// `ULONG UpdateTraceW(CONTROLTRACE_ID TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn UpdateTraceW(id: u64, name: Ptr, props: Ptr) -> u32 {
    code(control(id, name, props, false))
}

/// `ULONG UpdateTraceA(CONTROLTRACE_ID TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn UpdateTraceA(id: u64, name: Ptr, props: Ptr) -> u32 {
    code(control(id, name, props, true))
}

/// `ULONG FlushTraceW(CONTROLTRACE_ID TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn FlushTraceW(id: u64, name: Ptr, props: Ptr) -> u32 {
    code(control(id, name, props, false))
}

/// `ULONG FlushTraceA(CONTROLTRACE_ID TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn FlushTraceA(id: u64, name: Ptr, props: Ptr) -> u32 {
    code(control(id, name, props, true))
}

/// `ULONG QueryAllTracesW(PEVENT_TRACE_PROPERTIES *PropertyArray, ULONG
/// PropertyArrayCount, PULONG LoggerCount)` (Learn): no session runs, so an
/// array without a place is long enough: Windows says `ERROR_MORE_DATA` there
/// (native run 52106714478, D1417), as some session always runs. The most
/// sessions Learn lets a system have are 256.
#[unsafe(no_mangle)]
pub extern "system" fn QueryAllTracesW(array: Ptr, count: u32, sessions: Ptr) -> u32 {
    if array == 0 || sessions == 0 || count > 256 {
        return ERROR_INVALID_PARAMETER;
    }
    ptr::write_u32(wide(sessions), 0);
    ERROR_SUCCESS
}

/// `ULONG QueryAllTracesA(PEVENT_TRACE_PROPERTIES *PropertyArray, ULONG
/// PropertyArrayCount, PULONG LoggerCount)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryAllTracesA(array: Ptr, count: u32, sessions: Ptr) -> u32 {
    QueryAllTracesW(array, count, sessions)
}

/// `ULONG EnableTrace(ULONG Enable, ULONG EnableFlag, ULONG EnableLevel,
/// LPCGUID ControlGuid, CONTROLTRACE_ID TraceId)`: no id is a session's.
/// Learn has `ERROR_INVALID_PARAMETER` for 0; that another says the same is
/// inferred.
#[unsafe(no_mangle)]
pub extern "system" fn EnableTrace(_enable: u32, _flag: u32, _level: u32, _provider: Ptr, _id: u64) -> u32 {
    refused(b"EnableTrace", ERROR_INVALID_PARAMETER)
}

/// `ULONG EnableTraceEx(LPCGUID ProviderId, LPCGUID SourceId,
/// CONTROLTRACE_ID TraceId, ULONG IsEnabled, UCHAR Level, ULONGLONG
/// MatchAnyKeyword, ULONGLONG MatchAllKeyword, ULONG EnableProperty,
/// PEVENT_FILTER_DESCRIPTOR EnableFilterDesc)`, likewise.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnableTraceEx(
    _provider: Ptr,
    _source: Ptr,
    _id: u64,
    _enable: u32,
    _level: u32,
    _any: u64,
    _all: u64,
    _property: u32,
    _filter: Ptr,
) -> u32 {
    refused(b"EnableTraceEx", ERROR_INVALID_PARAMETER)
}

/// `ULONG EnableTraceEx2(CONTROLTRACE_ID TraceId, LPCGUID ProviderId, ULONG
/// ControlCode, UCHAR Level, ULONGLONG MatchAnyKeyword, ULONGLONG
/// MatchAllKeyword, ULONG Timeout, PENABLE_TRACE_PARAMETERS
/// EnableParameters)`, likewise.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnableTraceEx2(
    _id: u64,
    _provider: Ptr,
    _control: u32,
    _level: u32,
    _any: u64,
    _all: u64,
    _timeout: u32,
    _parameters: Ptr,
) -> u32 {
    refused(b"EnableTraceEx2", ERROR_INVALID_PARAMETER)
}

/// `ULONG EnumerateTraceGuids(PTRACE_GUID_PROPERTIES *GuidPropertiesArray,
/// ULONG PropertyArrayCount, PULONG GuidCount)`: the computer's providers are
/// not known (`limit tracing-providers`), `ERROR_NOT_SUPPORTED`, which Learn
/// does not list. An array without a place is no error of its own (native run
/// 52106714478, D1417: `ERROR_MORE_DATA`).
#[unsafe(no_mangle)]
pub extern "system" fn EnumerateTraceGuids(array: Ptr, _count: u32, found: Ptr) -> u32 {
    if array == 0 || found == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    refused(b"EnumerateTraceGuids", ERROR_NOT_SUPPORTED)
}

/// `ULONG EnumerateTraceGuidsEx(TRACE_QUERY_INFO_CLASS TraceQueryInfoClass,
/// PVOID InBuffer, ULONG InBufferSize, PVOID OutBuffer, ULONG OutBufferSize,
/// PULONG ReturnLength)`, likewise.
#[unsafe(no_mangle)]
pub extern "system" fn EnumerateTraceGuidsEx(
    _class: u32,
    input: Ptr,
    input_size: u32,
    out: Ptr,
    out_size: u32,
    returned: Ptr,
) -> u32 {
    if returned == 0 || (input == 0 && input_size != 0) || (out == 0 && out_size != 0) {
        return ERROR_INVALID_PARAMETER;
    }
    refused(b"EnumerateTraceGuidsEx", ERROR_NOT_SUPPORTED)
}

/// `ULONG EventAccessControl(LPGUID Guid, ULONG Operation, PSID Sid, ULONG
/// Rights, BOOLEAN AllowOrDeny)`: nothing would obey the rights
/// (`limit tracing-rights`), so none are kept: `ERROR_ACCESS_DENIED`, as for
/// who may not change them (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EventAccessControl(guid: Ptr, operation: u32, _sid: Ptr, _rights: u32, _allow: u32) -> u32 {
    /// `EventSecurityAddSACL`.
    const LAST: u32 = 3;
    if guid == 0 || operation > LAST {
        return ERROR_INVALID_PARAMETER;
    }
    refused(b"EventAccessControl", ERROR_ACCESS_DENIED)
}

/// `ULONG EventAccessQuery(LPGUID Guid, PSECURITY_DESCRIPTOR Buffer, PULONG
/// BufferSize)`, likewise.
#[unsafe(no_mangle)]
pub extern "system" fn EventAccessQuery(guid: Ptr, _descriptor: Ptr, size: Ptr) -> u32 {
    if guid == 0 || size == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    refused(b"EventAccessQuery", ERROR_ACCESS_DENIED)
}

/// `ULONG EventAccessRemove(LPGUID Guid)`: no provider has rights of its own to
/// remove, `ERROR_FILE_NOT_FOUND` (native run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn EventAccessRemove(guid: Ptr) -> u32 {
    if guid == 0 { ERROR_INVALID_PARAMETER } else { ERROR_FILE_NOT_FOUND }
}

// ---------------------------------------------------------------------------
// Consumers.

/// A session's events as they happen, the only kind of handle there is.
type RealTime = Box<u8, ProcessHeap>;

/// `OpenTrace`'s handles.
static OPEN: Table<RealTime, 64> = Table::new();

/// `INVALID_PROCESSTRACE_HANDLE`: `(UINT64)UINTPTR_MAX`.
const INVALID: u64 = usize::MAX as u64;

fn open(logfile: Ptr, ansi: bool) -> R<u64> {
    /// `PROCESS_TRACE_MODE_REAL_TIME`.
    const REAL_TIME: u32 = 0x100;
    const GENERIC_READ: u32 = 0x8000_0000;
    const SHARE_ALL: u32 = 7;
    const OPEN_EXISTING: u32 = 3;
    if logfile == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let l = GuestPtr::<EventTraceLogfileStart>::new(wide(logfile)).read();
    if l.mode & REAL_TIME != 0 && session_name(l.logger_name, ansi)?.is_some_and(|n| !n.is_empty()) {
        let b = guest_common::try_box!(0u8, ProcessHeap::new()).map_err(|_| store::NO_MEMORY)?;
        return OPEN.insert(b).map_err(|_| ERROR_NO_SYSTEM_RESOURCES);
    }
    let mut file = store::text(wide(l.log_file_name), ansi, 32767, ERROR_BAD_PATHNAME)?
        .filter(|f| !f.is_empty())
        .ok_or(ERROR_PATH_NOT_FOUND)?;
    file.try_reserve(1).map_err(|_| store::NO_MEMORY)?;
    file.push(0);
    let h = k::CreateFileW(file.as_ptr() as u64, GENERIC_READ, SHARE_ALL, 0, OPEN_EXISTING, 0, 0);
    if h == u64::MAX {
        return Err(k::GetLastError());
    }
    k::CloseHandle(h);
    guest_common::log::log(&[b"OpenTrace: minwine cannot read event trace files"]);
    Err(ERROR_FILE_CORRUPT)
}

fn opened(r: R<u64>) -> u64 {
    r.unwrap_or_else(|e| {
        fail(e);
        INVALID
    })
}

/// `PROCESSTRACE_HANDLE OpenTraceW(PEVENT_TRACE_LOGFILEW Logfile)`: a
/// session's name is taken without asking whether it runs, which
/// `ProcessTrace` says (Learn has the error there). A log file that is there
/// is `ERROR_FILE_CORRUPT`, as Windows says of a file that holds no trace, and
/// neither a name nor a file `ERROR_PATH_NOT_FOUND` (native run 52106714478,
/// D1417).
#[unsafe(no_mangle)]
pub extern "system" fn OpenTraceW(logfile: Ptr) -> u64 {
    opened(open(logfile, false))
}

/// `PROCESSTRACE_HANDLE OpenTraceA(PEVENT_TRACE_LOGFILEA Logfile)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenTraceA(logfile: Ptr) -> u64 {
    opened(open(logfile, true))
}

/// `ULONG ProcessTrace(PROCESSTRACE_HANDLE *HandleArray, ULONG HandleCount,
/// LPFILETIME StartTime, LPFILETIME EndTime)` (Learn): the session of a
/// handle is not running, `ERROR_WMI_INSTANCE_NOT_FOUND`, which comes before
/// Learn's one real-time session at a time (native run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn ProcessTrace(handles: Ptr, count: u32, start: Ptr, end: Ptr) -> u32 {
    /// Learn: the most handles.
    const MAX: u32 = 64;
    if handles == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    if !(1..=MAX).contains(&count) {
        return ERROR_BAD_LENGTH;
    }
    let array = GuestPtr::<u64>::new(wide(handles));
    if (0..count as usize).any(|i| OPEN.with(array.add(i).read(), |_| ()).is_none()) {
        return ERROR_INVALID_HANDLE;
    }
    let time = |p: Ptr| (p != 0).then(|| GuestPtr::<u64>::new(wide(p)).read());
    if time(start).zip(time(end)).is_some_and(|(s, e)| e < s) {
        return ERROR_INVALID_TIME;
    }
    ERROR_WMI_INSTANCE_NOT_FOUND
}

/// `ULONG CloseTrace(PROCESSTRACE_HANDLE TraceHandle)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CloseTrace(handle: u64) -> u32 {
    if OPEN.remove(handle).is_some() { ERROR_SUCCESS } else { ERROR_INVALID_HANDLE }
}

/// The event classes with a callback of `SetTraceCallback`'s: none is ever
/// called, as no event is ever consumed.
static CALLBACKS: SpinLock<[Option<[u8; 16]>; 64]> = SpinLock::new([None; 64]);

/// `ULONG SetTraceCallback(LPCGUID pGuid, PEVENT_CALLBACK EventCallback)`
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetTraceCallback(class: Ptr, callback: Ptr) -> u32 {
    if class == 0 || callback == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let class = GuestPtr::<[u8; 16]>::new(wide(class)).read();
    CALLBACKS.with(|c| {
        let at = c.iter().position(|c| *c == Some(class)).or_else(|| c.iter().position(Option::is_none));
        let Some(slot) = at.and_then(|i| c.get_mut(i)) else { return ERROR_NO_SYSTEM_RESOURCES };
        *slot = Some(class);
        ERROR_SUCCESS
    })
}

/// `ULONG RemoveTraceCallback(LPCGUID pGuid)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn RemoveTraceCallback(class: Ptr) -> u32 {
    if class == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let class = GuestPtr::<[u8; 16]>::new(wide(class)).read();
    CALLBACKS.with(|c| {
        let Some(slot) = c.iter_mut().find(|c| **c == Some(class)) else { return ERROR_WMI_GUID_NOT_FOUND };
        *slot = None;
        ERROR_SUCCESS
    })
}

// ---------------------------------------------------------------------------
// Classic providers.

/// `ULONG RegisterTraceGuidsA(WMIDPREQUEST RequestAddress, PVOID
/// RequestContext, LPCGUID ControlGuid, ULONG GuidCount,
/// PTRACE_GUID_REGISTRATION TraceGuidReg, LPCSTR MofImagePath, LPCSTR
/// MofResourceName, PTRACEHANDLE RegistrationHandle)`: `RegisterTraceGuidsW`,
/// which does not look at the two strings.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegisterTraceGuidsA(
    request: Ptr,
    context: Ptr,
    control: Ptr,
    count: u32,
    guids: Ptr,
    _image: Ptr,
    _resource: Ptr,
    out: Ptr,
) -> u32 {
    let [request, context, control, guids, out] = [request, context, control, guids, out].map(wide);
    k::EtwRegisterTraceGuidsW(request, context, control, count, guids, 0, 0, out)
}

/// The last transaction identifier given.
static INSTANCE: AtomicU32 = AtomicU32::new(0);

/// `ULONG CreateTraceInstanceId(HANDLE RegHandle, PEVENT_INSTANCE_INFO
/// InstInfo)` (Learn): an identifier the process has not had. The handle is
/// kept as it is.
#[unsafe(no_mangle)]
pub extern "system" fn CreateTraceInstanceId(class: SPtr, info: Ptr) -> u32 {
    if class == 0 || info == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let info = GuestPtr::<Ptr>::new(wide(info));
    info.write(class as Ptr);
    // `InstanceId` comes after the handle.
    let id = INSTANCE.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    GuestPtr::<u32>::new(info.add(1).addr()).write(id);
    ERROR_SUCCESS
}

/// `ULONG TraceEvent(TRACELOGGER_HANDLE TraceHandle, PEVENT_TRACE_HEADER
/// EventTrace)` (Learn): no handle is a session's, which Windows says before it
/// looks at the header's size and flags, and of 0 too (native run 52106714478,
/// D1417).
#[unsafe(no_mangle)]
pub extern "system" fn TraceEvent(_session: u64, event: Ptr) -> u32 {
    if event == 0 { ERROR_INVALID_PARAMETER } else { ERROR_INVALID_HANDLE }
}

/// `ULONG TraceEventInstance(TRACELOGGER_HANDLE TraceHandle,
/// PEVENT_INSTANCE_HEADER EventTrace, PEVENT_INSTANCE_INFO InstInfo,
/// PEVENT_INSTANCE_INFO ParentInstInfo)` (Learn), likewise, but the header's
/// size comes before the handle (the same run).
#[unsafe(no_mangle)]
pub extern "system" fn TraceEventInstance(_session: u64, event: Ptr, info: Ptr, _parent: Ptr) -> u32 {
    /// `sizeof(EVENT_INSTANCE_HEADER)`.
    const HEADER: u16 = 56;
    let bad = event == 0
        || GuestPtr::<u16>::new(wide(event)).read() < HEADER
        || info == 0
        || GuestPtr::<Ptr>::new(wide(info)).read() == 0;
    if bad { ERROR_INVALID_PARAMETER } else { ERROR_INVALID_HANDLE }
}
