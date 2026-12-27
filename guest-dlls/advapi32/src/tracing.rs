//! Event tracing (`evntrace.h`, D1308). A provider's functions are ntdll's
//! (D771, D1277). minwine has no trace sessions: what starts one is refused
//! (`limit tracing-sessions`), what names one says that it is not running,
//! and a program that waits for a session's events is told the same by
//! `ProcessTrace`, where Learn has that answer. A log file cannot be read
//! (`limit tracing-files`): Learn does not document its format.

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::handles::HandleTable;
use guest_common::sync::SpinLock;
use nt_types::Ptr;
use nt_types::abi::{EventTraceLogfileStart, EventTraceProperties, Guid};

use crate::error::{Win32, fail};
use crate::handle::{ClassHandle, Handle, Owned, SessionId, TraceHandle};
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{
    self, EventCallback, EventInstanceInfo, FnPtr, GuestPtr, Sid, TraceEventHeader, TraceGuidRegistration, TraceRequest,
};
use crate::store::{self, Text, Units};

const BAD_LENGTH: Win32 = Win32(24);
const NOT_SUPPORTED: Win32 = Win32(50);
const BAD_PATHNAME: Win32 = Win32(161);
const FILE_CORRUPT: Win32 = Win32(1392);
const NO_SYSTEM_RESOURCES: Win32 = Win32(1450);
const INVALID_TIME: Win32 = Win32(1901);
const WMI_GUID_NOT_FOUND: Win32 = Win32(4200);
const WMI_INSTANCE_NOT_FOUND: Win32 = Win32(4201);

/// What the functions give back: `ERROR_SUCCESS` or the error.
fn code(r: Result<(), Win32>) -> Win32 {
    r.err().unwrap_or(Win32::SUCCESS)
}

fn refused(what: &[u8], e: Win32) -> Win32 {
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
pub extern "C" fn TraceMessage(_session: SessionId, _flags: u32, _guid: GuestPtr<Guid>, _number: u32) -> Win32 {
    Win32::INVALID_HANDLE
}

// ---------------------------------------------------------------------------
// Controllers.

/// `sizeof(EVENT_TRACE_PROPERTIES)`.
const PROPERTIES: u32 = size_of::<EventTraceProperties>() as u32;
/// `SystemTraceControlGuid`, the kernel's own provider.
const SYSTEM_TRACE: [u8; 16] = 0x3969_a808_6000_829a_11d2_3204_9e81_4aad_u128.to_le_bytes();

/// A session's name: at most 1,024 characters (Learn).
fn session_name(name: Text) -> Result<Option<Units>, Win32> {
    name.copy(1024, Win32::INVALID_PARAMETER)
}

/// The properties, checked as Learn lists it: there, of a valid size, and
/// each name's place inside.
fn properties(p: GuestPtr<EventTraceProperties>) -> Result<EventTraceProperties, Win32> {
    if p.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let size = p.cast::<u32>().read_once();
    if size < PROPERTIES {
        return Err(BAD_LENGTH);
    }
    let e = EventTraceProperties { size, ..p.read() };
    let good = |o: u32| o == 0 || (o >= PROPERTIES && o < e.size);
    if good(e.log_file_name) && good(e.logger_name) { Ok(e) } else { Err(Win32::INVALID_PARAMETER) }
}

/// Is there room for the session's name and a NUL, in characters of `C`,
/// where the properties say?
fn has_room<C>(e: &EventTraceProperties, name: &Units) -> bool {
    let n = (name.len() + 1) * size_of::<C>();
    e.logger_name == 0 || (e.size - e.logger_name) as usize >= n
}

fn kernel_logger(name: &Units) -> bool {
    name.iter().copied().eq("NT Kernel Logger".encode_utf16())
}

/// `StartTrace`: arguments Windows takes are `ERROR_NO_SYSTEM_RESOURCES`,
/// what it says when no more sessions can be made (Learn).
fn start<C>(id: GuestPtr<SessionId>, name: GuestPtr<C>, props: GuestPtr<EventTraceProperties>) -> Result<(), Win32>
where
    Text: From<GuestPtr<C>>,
{
    if id.is_null() || name.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let e = properties(props)?;
    id.write(SessionId::NULL);
    let name = session_name(name.into())?.unwrap_or(store::new_units());
    if e.guid == SYSTEM_TRACE && !kernel_logger(&name) {
        return Err(Win32::INVALID_PARAMETER);
    }
    if !has_room::<C>(&e, &name) {
        return Err(BAD_LENGTH);
    }
    if e.log_file_mode == 0 && e.log_file_name == 0 {
        return Err(BAD_PATHNAME);
    }
    Err(refused(b"StartTrace", NO_SYSTEM_RESOURCES))
}

/// `ULONG StartTraceW(CONTROLTRACE_ID *TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn StartTraceW(
    id: GuestPtr<SessionId>,
    name: GuestPtr<u16>,
    props: GuestPtr<EventTraceProperties>,
) -> Win32 {
    code(start(id, name, props))
}

/// `ULONG StartTraceA(CONTROLTRACE_ID *TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn StartTraceA(
    id: GuestPtr<SessionId>,
    name: GuestPtr<u8>,
    props: GuestPtr<EventTraceProperties>,
) -> Win32 {
    code(start(id, name, props))
}

/// `ControlTrace` and the functions it replaces: no session has a name, and
/// no id is one's, `ERROR_INVALID_HANDLE` without a name (native run
/// 52106714478, D1417).
fn control<C>(id: SessionId, name: GuestPtr<C>, props: GuestPtr<EventTraceProperties>) -> Result<(), Win32>
where
    Text: From<GuestPtr<C>>,
{
    let e = properties(props)?;
    let unnamed = if id == SessionId::NULL { Win32::INVALID_PARAMETER } else { Win32::INVALID_HANDLE };
    let name = session_name(name.into())?.ok_or(unnamed)?;
    if e.guid == SYSTEM_TRACE && !kernel_logger(&name) {
        return Err(Win32::INVALID_PARAMETER);
    }
    if has_room::<C>(&e, &name) { Err(WMI_INSTANCE_NOT_FOUND) } else { Err(BAD_LENGTH) }
}

/// `ULONG ControlTraceW(CONTROLTRACE_ID TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties, ULONG ControlCode)`: a code that is
/// none of `EVENT_TRACE_CONTROL_*` is `ERROR_INVALID_PARAMETER` (native run
/// 52146788941, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn ControlTraceW(
    id: SessionId,
    name: GuestPtr<u16>,
    props: GuestPtr<EventTraceProperties>,
    control_code: u32,
) -> Win32 {
    control_trace(id, name, props, control_code)
}

/// `ULONG ControlTraceA(CONTROLTRACE_ID TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties, ULONG ControlCode)`
#[unsafe(no_mangle)]
pub extern "system" fn ControlTraceA(
    id: SessionId,
    name: GuestPtr<u8>,
    props: GuestPtr<EventTraceProperties>,
    control_code: u32,
) -> Win32 {
    control_trace(id, name, props, control_code)
}

fn control_trace<C>(id: SessionId, name: GuestPtr<C>, props: GuestPtr<EventTraceProperties>, control_code: u32) -> Win32
where
    Text: From<GuestPtr<C>>,
{
    /// `EVENT_TRACE_CONTROL_CONVERT_TO_REALTIME`.
    const LAST: u32 = 5;
    if control_code > LAST { Win32::INVALID_PARAMETER } else { code(control(id, name, props)) }
}

/// `ULONG StopTraceW(CONTROLTRACE_ID TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn StopTraceW(id: SessionId, name: GuestPtr<u16>, props: GuestPtr<EventTraceProperties>) -> Win32 {
    code(control(id, name, props))
}

/// `ULONG StopTraceA(CONTROLTRACE_ID TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn StopTraceA(id: SessionId, name: GuestPtr<u8>, props: GuestPtr<EventTraceProperties>) -> Win32 {
    code(control(id, name, props))
}

/// `ULONG QueryTraceW(CONTROLTRACE_ID TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryTraceW(id: SessionId, name: GuestPtr<u16>, props: GuestPtr<EventTraceProperties>) -> Win32 {
    code(control(id, name, props))
}

/// `ULONG QueryTraceA(CONTROLTRACE_ID TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryTraceA(id: SessionId, name: GuestPtr<u8>, props: GuestPtr<EventTraceProperties>) -> Win32 {
    code(control(id, name, props))
}

/// `ULONG UpdateTraceW(CONTROLTRACE_ID TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn UpdateTraceW(
    id: SessionId,
    name: GuestPtr<u16>,
    props: GuestPtr<EventTraceProperties>,
) -> Win32 {
    code(control(id, name, props))
}

/// `ULONG UpdateTraceA(CONTROLTRACE_ID TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn UpdateTraceA(id: SessionId, name: GuestPtr<u8>, props: GuestPtr<EventTraceProperties>) -> Win32 {
    code(control(id, name, props))
}

/// `ULONG FlushTraceW(CONTROLTRACE_ID TraceId, LPCWSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn FlushTraceW(id: SessionId, name: GuestPtr<u16>, props: GuestPtr<EventTraceProperties>) -> Win32 {
    code(control(id, name, props))
}

/// `ULONG FlushTraceA(CONTROLTRACE_ID TraceId, LPCSTR InstanceName,
/// PEVENT_TRACE_PROPERTIES Properties)`
#[unsafe(no_mangle)]
pub extern "system" fn FlushTraceA(id: SessionId, name: GuestPtr<u8>, props: GuestPtr<EventTraceProperties>) -> Win32 {
    code(control(id, name, props))
}

/// `ULONG QueryAllTracesW(PEVENT_TRACE_PROPERTIES *PropertyArray, ULONG
/// PropertyArrayCount, PULONG LoggerCount)` (Learn): no session runs, so an
/// array without a place is long enough: Windows says `ERROR_MORE_DATA` there
/// (native run 52106714478, D1417), as some session always runs. The most
/// sessions Learn lets a system have are 256.
#[unsafe(no_mangle)]
pub extern "system" fn QueryAllTracesW(
    array: GuestPtr<GuestPtr<EventTraceProperties>>,
    count: u32,
    sessions: GuestPtr<u32>,
) -> Win32 {
    if array.is_null() || sessions.is_null() || count > 256 {
        return Win32::INVALID_PARAMETER;
    }
    sessions.write(0);
    Win32::SUCCESS
}

/// `ULONG QueryAllTracesA(PEVENT_TRACE_PROPERTIES *PropertyArray, ULONG
/// PropertyArrayCount, PULONG LoggerCount)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryAllTracesA(
    array: GuestPtr<GuestPtr<EventTraceProperties>>,
    count: u32,
    sessions: GuestPtr<u32>,
) -> Win32 {
    QueryAllTracesW(array, count, sessions)
}

/// `ULONG EnableTrace(ULONG Enable, ULONG EnableFlag, ULONG EnableLevel,
/// LPCGUID ControlGuid, CONTROLTRACE_ID TraceId)`: no id is a session's.
/// Learn has `ERROR_INVALID_PARAMETER` for 0; another says the same (native run
/// 52146788941, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn EnableTrace(
    _enable: u32,
    _flag: u32,
    _level: u32,
    _provider: GuestPtr<Guid>,
    _id: SessionId,
) -> Win32 {
    refused(b"EnableTrace", Win32::INVALID_PARAMETER)
}

/// `ULONG EnableTraceEx(LPCGUID ProviderId, LPCGUID SourceId,
/// CONTROLTRACE_ID TraceId, ULONG IsEnabled, UCHAR Level, ULONGLONG
/// MatchAnyKeyword, ULONGLONG MatchAllKeyword, ULONG EnableProperty,
/// PEVENT_FILTER_DESCRIPTOR EnableFilterDesc)`, likewise.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnableTraceEx(
    _provider: GuestPtr<Guid>,
    _source: GuestPtr<Guid>,
    _id: SessionId,
    _enable: u32,
    _level: u32,
    _any: u64,
    _all: u64,
    _property: u32,
    _filter: Ptr, // raw-address: not read
) -> Win32 {
    refused(b"EnableTraceEx", Win32::INVALID_PARAMETER)
}

/// `ULONG EnableTraceEx2(CONTROLTRACE_ID TraceId, LPCGUID ProviderId, ULONG
/// ControlCode, UCHAR Level, ULONGLONG MatchAnyKeyword, ULONGLONG
/// MatchAllKeyword, ULONG Timeout, PENABLE_TRACE_PARAMETERS
/// EnableParameters)`, likewise.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnableTraceEx2(
    _id: SessionId,
    _provider: GuestPtr<Guid>,
    _control: u32,
    _level: u32,
    _any: u64,
    _all: u64,
    _timeout: u32,
    _parameters: Ptr, // raw-address: not read
) -> Win32 {
    refused(b"EnableTraceEx2", Win32::INVALID_PARAMETER)
}

/// `ULONG EnumerateTraceGuids(PTRACE_GUID_PROPERTIES *GuidPropertiesArray,
/// ULONG PropertyArrayCount, PULONG GuidCount)`: the computer's providers are
/// not known (`limit tracing-providers`), `ERROR_NOT_SUPPORTED`, which Learn
/// does not list. An array without a place is no error of its own (native run
/// 52106714478, D1417: `ERROR_MORE_DATA`).
#[unsafe(no_mangle)]
pub extern "system" fn EnumerateTraceGuids(array: GuestPtr<Ptr>, _count: u32, found: GuestPtr<u32>) -> Win32 {
    if array.is_null() || found.is_null() {
        return Win32::INVALID_PARAMETER;
    }
    refused(b"EnumerateTraceGuids", NOT_SUPPORTED)
}

/// `ULONG EnumerateTraceGuidsEx(TRACE_QUERY_INFO_CLASS TraceQueryInfoClass,
/// PVOID InBuffer, ULONG InBufferSize, PVOID OutBuffer, ULONG OutBufferSize,
/// PULONG ReturnLength)`, likewise.
#[unsafe(no_mangle)]
pub extern "system" fn EnumerateTraceGuidsEx(
    _class: u32,
    input: GuestPtr<u8>,
    input_size: u32,
    out: GuestPtr<u8>,
    out_size: u32,
    returned: GuestPtr<u32>,
) -> Win32 {
    if returned.is_null() || (input.is_null() && input_size != 0) || (out.is_null() && out_size != 0) {
        return Win32::INVALID_PARAMETER;
    }
    refused(b"EnumerateTraceGuidsEx", NOT_SUPPORTED)
}

/// `ULONG EventAccessControl(LPGUID Guid, ULONG Operation, PSID Sid, ULONG
/// Rights, BOOLEAN AllowOrDeny)`: nothing would obey the rights
/// (`limit tracing-rights`), so none are kept: `ERROR_ACCESS_DENIED`, as for
/// who may not change them (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EventAccessControl(
    guid: GuestPtr<Guid>,
    operation: u32,
    _sid: GuestPtr<Sid>,
    _rights: u32,
    _allow: u32,
) -> Win32 {
    /// `EventSecurityAddSACL`.
    const LAST: u32 = 3;
    if guid.is_null() || operation > LAST {
        return Win32::INVALID_PARAMETER;
    }
    refused(b"EventAccessControl", Win32::ACCESS_DENIED)
}

/// `ULONG EventAccessQuery(LPGUID Guid, PSECURITY_DESCRIPTOR Buffer, PULONG
/// BufferSize)`, likewise.
#[unsafe(no_mangle)]
pub extern "system" fn EventAccessQuery(guid: GuestPtr<Guid>, _descriptor: GuestPtr<u8>, size: GuestPtr<u32>) -> Win32 {
    if guid.is_null() || size.is_null() {
        return Win32::INVALID_PARAMETER;
    }
    refused(b"EventAccessQuery", Win32::ACCESS_DENIED)
}

/// `ULONG EventAccessRemove(LPGUID Guid)`: no provider has rights of its own to
/// remove, `ERROR_FILE_NOT_FOUND` (native run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn EventAccessRemove(guid: GuestPtr<Guid>) -> Win32 {
    if guid.is_null() { Win32::INVALID_PARAMETER } else { Win32::FILE_NOT_FOUND }
}

// ---------------------------------------------------------------------------
// Consumers.

/// A session's events as they happen, the only kind of handle there is.
type RealTime = Box<u8, ProcessHeap>;

/// `OpenTrace`'s handles.
static OPEN: HandleTable<RealTime, 64, TraceHandle> = HandleTable::new();

/// `INVALID_PROCESSTRACE_HANDLE`: `(UINT64)UINTPTR_MAX`.
const INVALID: TraceHandle = TraceHandle(usize::MAX as u64);

fn open<C>(logfile: GuestPtr<EventTraceLogfileStart>) -> Result<TraceHandle, Win32>
where
    Text: From<GuestPtr<C>>,
{
    /// `PROCESS_TRACE_MODE_REAL_TIME`.
    const REAL_TIME: u32 = 0x100;
    const GENERIC_READ: u32 = 0x8000_0000;
    const SHARE_ALL: u32 = 7;
    const OPEN_EXISTING: u32 = 3;
    if logfile.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let l = logfile.read();
    let text = |p| Text::from(ptr::field_at::<C>(p));
    if l.mode & REAL_TIME != 0 && session_name(text(l.logger_name))?.is_some_and(|n| !n.is_empty()) {
        let b = guest_common::try_box!(0u8, ProcessHeap::new()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        return OPEN.insert(b).map_err(|_| NO_SYSTEM_RESOURCES);
    }
    let name = text(l.log_file_name).copy(32767, BAD_PATHNAME)?;
    let mut file = name.filter(|f| !f.is_empty()).ok_or(Win32::PATH_NOT_FOUND)?;
    file.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    file.push(0);
    let (path, no) = (ptr::start_of(&file), Handle::NULL);
    drop(Owned::new(k::CreateFileW(path, GENERIC_READ, SHARE_ALL, GuestPtr::null(), OPEN_EXISTING, 0, no))?);
    guest_common::log::log(&[b"OpenTrace: minwine cannot read event trace files"]);
    Err(FILE_CORRUPT)
}

fn opened(r: Result<TraceHandle, Win32>) -> TraceHandle {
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
pub extern "system" fn OpenTraceW(logfile: GuestPtr<EventTraceLogfileStart>) -> TraceHandle {
    opened(open::<u16>(logfile))
}

/// `PROCESSTRACE_HANDLE OpenTraceA(PEVENT_TRACE_LOGFILEA Logfile)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenTraceA(logfile: GuestPtr<EventTraceLogfileStart>) -> TraceHandle {
    opened(open::<u8>(logfile))
}

/// `ULONG ProcessTrace(PROCESSTRACE_HANDLE *HandleArray, ULONG HandleCount,
/// LPFILETIME StartTime, LPFILETIME EndTime)` (Learn): the session of a
/// handle is not running, `ERROR_WMI_INSTANCE_NOT_FOUND`, which comes before
/// Learn's one real-time session at a time (native run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn ProcessTrace(
    handles: GuestPtr<TraceHandle>,
    count: u32,
    start: GuestPtr<u64>,
    end: GuestPtr<u64>,
) -> Win32 {
    /// Learn: the most handles.
    const MAX: u32 = 64;
    if handles.is_null() {
        return Win32::INVALID_PARAMETER;
    }
    if !(1..=MAX).contains(&count) {
        return BAD_LENGTH;
    }
    if (0..count as usize).any(|i| !OPEN.contains(handles.add(i).read())) {
        return Win32::INVALID_HANDLE;
    }
    let time = |p: GuestPtr<u64>| (!p.is_null()).then(|| p.read());
    if time(start).zip(time(end)).is_some_and(|(s, e)| e < s) {
        return INVALID_TIME;
    }
    WMI_INSTANCE_NOT_FOUND
}

/// `ULONG CloseTrace(PROCESSTRACE_HANDLE TraceHandle)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CloseTrace(handle: TraceHandle) -> Win32 {
    if OPEN.remove(handle).is_some() { Win32::SUCCESS } else { Win32::INVALID_HANDLE }
}

/// The event classes with a callback of `SetTraceCallback`'s: none is ever
/// called, as no event is ever consumed.
static CALLBACKS: SpinLock<[Option<Guid>; 64]> = SpinLock::new([None; 64]);

/// `ULONG SetTraceCallback(LPCGUID pGuid, PEVENT_CALLBACK EventCallback)`
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetTraceCallback(class: GuestPtr<Guid>, callback: FnPtr<EventCallback>) -> Win32 {
    if class.is_null() || callback.is_null() {
        return Win32::INVALID_PARAMETER;
    }
    let class = class.read();
    CALLBACKS.with(|c| {
        let at = c.iter().position(|c| *c == Some(class)).or_else(|| c.iter().position(Option::is_none));
        let Some(slot) = at.and_then(|i| c.get_mut(i)) else { return NO_SYSTEM_RESOURCES };
        *slot = Some(class);
        Win32::SUCCESS
    })
}

/// `ULONG RemoveTraceCallback(LPCGUID pGuid)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn RemoveTraceCallback(class: GuestPtr<Guid>) -> Win32 {
    if class.is_null() {
        return Win32::INVALID_PARAMETER;
    }
    let class = class.read();
    CALLBACKS.with(|c| {
        let Some(slot) = c.iter_mut().find(|c| **c == Some(class)) else { return WMI_GUID_NOT_FOUND };
        *slot = None;
        Win32::SUCCESS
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
    request: FnPtr<TraceRequest>,
    context: Ptr, // raw-address: the program's own, passed on
    control: GuestPtr<Guid>,
    count: u32,
    guids: GuestPtr<TraceGuidRegistration>,
    _image: GuestPtr<u8>,
    _resource: GuestPtr<u8>,
    out: GuestPtr<TraceHandle>,
) -> Win32 {
    let none = GuestPtr::null();
    k::EtwRegisterTraceGuidsW(request, nt_types::wide(context), control, count, guids, none, none, out)
}

/// The last transaction identifier given.
static INSTANCE: AtomicU32 = AtomicU32::new(0);

/// `ULONG CreateTraceInstanceId(HANDLE RegHandle, PEVENT_INSTANCE_INFO
/// InstInfo)` (Learn): an identifier the process has not had. The handle is
/// kept as it is.
#[unsafe(no_mangle)]
pub extern "system" fn CreateTraceInstanceId(class: ClassHandle, info: GuestPtr<EventInstanceInfo>) -> Win32 {
    if class.is_null() || info.is_null() {
        return Win32::INVALID_PARAMETER;
    }
    let id = INSTANCE.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    guest_common::field!(info, EventInstanceInfo.class).write(class);
    guest_common::field!(info, EventInstanceInfo.id).write(id);
    Win32::SUCCESS
}

/// `ULONG TraceEvent(TRACELOGGER_HANDLE TraceHandle, PEVENT_TRACE_HEADER
/// EventTrace)` (Learn): no handle is a session's, which Windows says before it
/// looks at the header's size and flags, and of 0 too (native run 52106714478,
/// D1417).
#[unsafe(no_mangle)]
pub extern "system" fn TraceEvent(_session: SessionId, event: GuestPtr<TraceEventHeader>) -> Win32 {
    if event.is_null() { Win32::INVALID_PARAMETER } else { Win32::INVALID_HANDLE }
}

/// `ULONG TraceEventInstance(TRACELOGGER_HANDLE TraceHandle,
/// PEVENT_INSTANCE_HEADER EventTrace, PEVENT_INSTANCE_INFO InstInfo,
/// PEVENT_INSTANCE_INFO ParentInstInfo)` (Learn), likewise, but the header's
/// size comes before the handle (the same run).
#[unsafe(no_mangle)]
pub extern "system" fn TraceEventInstance(
    _session: SessionId,
    event: GuestPtr<TraceEventHeader>,
    info: GuestPtr<EventInstanceInfo>,
    _parent: GuestPtr<EventInstanceInfo>,
) -> Win32 {
    /// `sizeof(EVENT_INSTANCE_HEADER)`.
    const HEADER: u16 = 56;
    let bad = event.is_null()
        || event.read().size < HEADER
        || info.is_null()
        || guest_common::field!(info, EventInstanceInfo.class).read().is_null();
    if bad { Win32::INVALID_PARAMETER } else { Win32::INVALID_HANDLE }
}
