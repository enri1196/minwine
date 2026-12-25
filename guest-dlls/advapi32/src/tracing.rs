//! Event tracing.

use nt_types::Ptr;

const ERROR_INVALID_HANDLE: u32 = 6;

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
