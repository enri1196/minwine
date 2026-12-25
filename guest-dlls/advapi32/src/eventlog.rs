//! The legacy event log's writer (M11, D880): `RegisterEventSourceW`,
//! `ReportEventW` and `DeregisterEventSource`, which The target program's
//! a third-party DLL, GOG a third-party SDK and OpenSSL DLLs import. On Windows the
//! functions are sechost's, through advapi32, and the events go to the
//! Event Log service. minwine has neither, so advapi32 holds them and the
//! log an event goes to is minwine's own (D66): one line per event, its
//! source, type, event identifier and strings (`limit eventlog-minwine-log`,
//! D880). Nothing reads events back (`OpenEventLog` and `ReadEventLog` are
//! not exported).

use guest_common::handles::Table;
use guest_common::ptr::GuestPtr;

use crate::imports::{self as k, HeapBlock};
use nt_types::{Ptr, SPtr};

const FALSE: u32 = 0;
const TRUE: u32 = 1;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
/// `RPC_S_SERVER_UNAVAILABLE`: another computer's event log (inferred).
const RPC_S_SERVER_UNAVAILABLE: u32 = 1722;
/// The source name's bytes a handle keeps (UTF-8, cut).
const MAX_SOURCE: usize = 64;
/// The event sources open at once (`limit eventlog-sources`).
const MAX_SOURCES: usize = 64;

/// The open sources: each block is the source name's length byte and its
/// UTF-8 bytes. A handle is the block's address, as Windows' is an address
/// in the process.
static SOURCES: Table<HeapBlock, MAX_SOURCES> = Table::new();

fn fail(e: u32) -> u32 {
    k::SetLastError(e);
    FALSE
}

/// UTF-8 bytes of the UTF-16 string at `p` (at most `max` units read) into
/// `out` from `n`; the new length.
fn put_utf16(p: u64, max: usize, out: &mut [u8], mut n: usize) -> usize {
    let src = GuestPtr::<u16>::new(p);
    let units = (0..max).map(|i| src.add(i).read()).take_while(|&u| u != 0);
    for c in char::decode_utf16(units) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        // Line breaks would split minwine's log line.
        let c = if c == '\r' || c == '\n' { ' ' } else { c };
        let mut b = [0u8; 4];
        let s = c.encode_utf8(&mut b).as_bytes();
        if n + s.len() > out.len() {
            break;
        }
        out[n..n + s.len()].copy_from_slice(s);
        n += s.len();
    }
    n
}

/// `HANDLE RegisterEventSourceW(LPCWSTR lpUNCServerName, LPCWSTR
/// lpSourceName)` (Learn): a handle for `ReportEventW`. This computer only:
/// another server's name is `RPC_S_SERVER_UNAVAILABLE`; a NULL source is
/// `ERROR_INVALID_PARAMETER` (both inferred). The source need not be
/// registered under `Services\EventLog` (Learn: the Application log is
/// used then).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterEventSourceW(server: Ptr, source: Ptr) -> u64 {
    let server = nt_types::wide(server);
    let source = nt_types::wide(source);
    if !crate::local(server) {
        fail(RPC_S_SERVER_UNAVAILABLE);
        return 0;
    }
    if source == 0 {
        fail(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut name = [0u8; MAX_SOURCE];
    let n = put_utf16(source, 256, &mut name, 0);
    let Some(block) = HeapBlock::new(1 + MAX_SOURCE as u64) else {
        fail(ERROR_NOT_ENOUGH_MEMORY);
        return 0;
    };
    let at = GuestPtr::<u8>::new(block.addr());
    at.write(n as u8);
    for (i, &b) in name[..n].iter().enumerate() {
        at.add(1 + i).write(b);
    }
    match SOURCES.insert(block) {
        Ok(h) => h,
        Err(_) => {
            fail(ERROR_NOT_ENOUGH_MEMORY);
            0
        }
    }
}

/// `BOOL DeregisterEventSource(HANDLE hEventLog)` (Learn): the handle
/// closed; one that is not open is `ERROR_INVALID_HANDLE`.
#[unsafe(no_mangle)]
pub extern "system" fn DeregisterEventSource(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    match SOURCES.remove(h) {
        Some(_) => TRUE,
        None => fail(ERROR_INVALID_HANDLE),
    }
}

/// The word for an event type (`EVENTLOG_*_TYPE`, Learn), or `None`.
fn type_name(ty: u16) -> Option<&'static [u8]> {
    Some(match ty {
        0x0000 => b"success",
        0x0001 => b"error",
        0x0002 => b"warning",
        0x0004 => b"information",
        0x0008 => b"audit-success",
        0x0010 => b"audit-failure",
        _ => return None,
    })
}

/// `BOOL ReportEventW(HANDLE hEventLog, WORD wType, WORD wCategory, DWORD
/// dwEventID, PSID lpUserSid, WORD wNumStrings, DWORD dwDataSize, LPCWSTR
/// *lpStrings, LPVOID lpRawData)` (Learn): one minwine log line,
/// `event log: <source>: <type> <id>: <strings>`, cut at the log's line
/// length; the category, the SID and the raw data are not written. A
/// handle that is not open is `ERROR_INVALID_HANDLE`; an unknown type, or
/// strings promised with a NULL array, `ERROR_INVALID_PARAMETER` (both
/// inferred).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ReportEventW(
    h: SPtr,
    ty: u32,
    _category: u32,
    event_id: u32,
    _sid: Ptr,
    count: u32,
    _data_size: u32,
    strings: Ptr,
    _raw: Ptr,
) -> u32 {
    let h = nt_types::wide_s(h);
    let _sid = nt_types::wide(_sid);
    let strings = nt_types::wide(strings);
    let _raw = nt_types::wide(_raw);
    // WORD arguments arrive with undefined upper bits.
    let (ty, count) = (ty as u16, count as u16);
    let mut source = [0u8; MAX_SOURCE];
    let Some(len) = SOURCES.with(h, |b| {
        let at = GuestPtr::<u8>::new(b.addr());
        let n = usize::from(at.read()).min(MAX_SOURCE);
        for (i, s) in source[..n].iter_mut().enumerate() {
            *s = at.add(1 + i).read();
        }
        n
    }) else {
        return fail(ERROR_INVALID_HANDLE);
    };
    let Some(kind) = type_name(ty) else { return fail(ERROR_INVALID_PARAMETER) };
    if count != 0 && strings == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut text = [0u8; 200];
    let mut n = 0usize;
    for i in 0..usize::from(count) {
        let s = nt_types::wide(GuestPtr::<nt_types::Ptr>::new(strings).add(i).read());
        if i != 0 && n + 3 <= text.len() {
            text[n..n + 3].copy_from_slice(b" | ");
            n += 3;
        }
        if s != 0 {
            n = put_utf16(s, 4096, &mut text, n);
        }
    }
    // The identifier's code (its low word), in decimal.
    let mut id = [0u8; 5];
    let mut v = event_id & 0xFFFF;
    let mut d = id.len();
    loop {
        d -= 1;
        id[d] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    guest_common::log::log(&[b"event log: ", &source[..len], b": ", kind, b" ", &id[d..], b": ", &text[..n]]);
    TRUE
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
