//! Our winhttp.dll (M9 Task 46, D750): the twelve WinHTTP functions
//! OpenTTD 15.3 imports, with real HTTP and HTTPS.
//!
//! - An `HINTERNET` is the address of one of this DLL's
//!   [`Inet`](object::Inet) objects, checked against a table of live handles
//!   before use (D682 item 6).
//!   Sessions and requests have a host object behind them; every host
//!   operation is one `MinwineHttp` request (syscall 158,
//!   `nt_types::http`).
//! - Every operation is a future on the host's reactor (D751). A
//!   synchronous request's call waits for its completion inside its
//!   `MinwineHttp` call. An asynchronous one (`WINHTTP_FLAG_ASYNC`)
//!   returns at once; its completion goes to the process's completion
//!   queue, which one callback thread per process (made at the first
//!   asynchronous operation) waits on, drains, and turns into status
//!   callbacks. An asynchronous QueryDataAvailable or ReadData whose answer
//!   is ready when it is called completes inside the call, its callback on
//!   the calling thread (D1025).
//! - [`handle`] and [`ptr`]: the types of what the program passes (D1351);
//!   [`object`]: what a handle names, and the table that finds it;
//!   [`callback`]: the asynchronous operations, the callbacks and the close;
//!   the `http-host` crate: the host's sessions and requests, shared with
//!   wininet (D1352).
//! - [`crack`]: `WinHttpCrackUrl`; [`query`]: `WinHttpQueryHeaders`;
//!   the `machine-roots` crate: the prefix's machine root store for TLS
//!   (shared with wininet, D835); [`options`]:
//!   `WinHttpAddRequestHeaders`, `WinHttpSetOption` and the proxy and
//!   platform queries (D835).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod callback;
mod crack;
mod handle;
mod imports;
mod object;
mod options;
mod ptr;
mod query;

use http_host::host::{Failure, HostSession, send_input};
use http_host::text::{bytes, copy, copy_in, push, utf8, utf8_or_empty};
use nt_types::Ptr;
use nt_types::abi::UrlComponents;
use nt_types::http::{self as nh, request_flags};

use callback::{Callback, Start, created, next_piece, put};
use handle::{Context, HInternet, StatusCallback};
use object::{Connect, HANDLES, Handles, Inet, Object, Operation, Phase, Request, RequestKey, SETTINGS, SessionKey};
use object::{Session, Settings};
use options::{change_timeouts, milliseconds};
use ptr::{GuestPtr, GuestSlice};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

// Win32 and WinHTTP errors (Learn; D750 item 13).
pub(crate) const ERROR_INVALID_HANDLE: u32 = 6;
pub(crate) const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
pub(crate) const ERROR_INVALID_DATA: u32 = 13;
pub(crate) const ERROR_NOT_SUPPORTED: u32 = 50;
pub(crate) const ERROR_INVALID_PARAMETER: u32 = 87;
pub(crate) const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
pub(crate) use nh::error::{
    HEADER_NOT_FOUND as ERROR_WINHTTP_HEADER_NOT_FOUND, INCORRECT_HANDLE_STATE as ERROR_WINHTTP_INCORRECT_HANDLE_STATE,
    INCORRECT_HANDLE_TYPE as ERROR_WINHTTP_INCORRECT_HANDLE_TYPE, INTERNAL_ERROR as ERROR_WINHTTP_INTERNAL_ERROR,
    OPERATION_CANCELLED as ERROR_WINHTTP_OPERATION_CANCELLED,
};

/// `WINHTTP_FLAG_ASYNC`, `WINHTTP_FLAG_SECURE_DEFAULTS` (SDK).
const WINHTTP_FLAG_ASYNC: u32 = 0x1000_0000;
const WINHTTP_FLAG_SECURE_DEFAULTS: u32 = 0x3000_0000;
/// `WINHTTP_ACCESS_TYPE_*` (SDK).
const ACCESS_DEFAULT: u32 = 0;
const ACCESS_NO_PROXY: u32 = 1;
const ACCESS_NAMED: u32 = 3;
const ACCESS_AUTOMATIC: u32 = 4;
/// `WinHttpOpenRequest`'s flags (SDK).
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_FLAG_ESCAPE_PERCENT: u32 = 0x4;
const WINHTTP_FLAG_NULL_CODEPAGE: u32 = 0x8;
const WINHTTP_FLAG_ESCAPE_DISABLE: u32 = 0x40;
const WINHTTP_FLAG_ESCAPE_DISABLE_QUERY: u32 = 0x80;
const WINHTTP_FLAG_BYPASS_PROXY_CACHE: u32 = 0x100;

/// The `BOOL` of a call, its error in the last error.
pub(crate) fn succeeded(r: Result<(), u32>) -> u32 {
    match r {
        Ok(()) => 1,
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// The host's error as a WinHTTP function's. The TLS failure flags are for the
/// status callback.
pub(crate) fn code(failure: Failure) -> u32 {
    failure.error
}

/// The handle of a call, or NULL with its error in the last error.
fn opened(r: Result<HInternet, u32>) -> HInternet {
    r.unwrap_or_else(|e| {
        ptr::set_last_error(e);
        HInternet::NULL
    })
}

/// `HINTERNET WinHttpOpen(LPCWSTR pszAgentW, DWORD dwAccessType, LPCWSTR
/// pszProxyW, LPCWSTR pszProxyBypassW, DWORD dwFlags)` (D750 items 7 and
/// 8).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpOpen(
    agent: GuestPtr<u16>,
    access: u32,
    proxy: GuestPtr<u16>,
    bypass: GuestPtr<u16>,
    flags: u32,
) -> HInternet {
    opened(open(agent, access, proxy, bypass, flags))
}

fn open(
    agent: GuestPtr<u16>,
    access: u32,
    proxy: GuestPtr<u16>,
    bypass: GuestPtr<u16>,
    flags: u32,
) -> Result<HInternet, u32> {
    if flags & !WINHTTP_FLAG_SECURE_DEFAULTS != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let mode = match access {
        ACCESS_NO_PROXY => nh::proxy::DIRECT,
        ACCESS_DEFAULT | ACCESS_AUTOMATIC => nh::proxy::ENVIRONMENT,
        ACCESS_NAMED => nh::proxy::NAMED,
        _ => return Err(ERROR_INVALID_PARAMETER),
    };
    let named = mode == nh::proxy::NAMED;
    if named == proxy.is_null() || (!named && !bypass.is_null()) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let agent = utf8_or_empty(agent)?;
    let list = utf8_or_empty(proxy)?;
    let skip = utf8_or_empty(bypass)?;
    if named && list.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let header = nh::SessionHeader {
        proxy: mode,
        agent_len: agent.len() as u32,
        proxy_len: list.len() as u32,
        bypass_len: skip.len() as u32,
        timeouts: Settings::DEFAULT.timeouts,
    };
    let host = HostSession::open(&header, &[&agent, &list, &skip]).map_err(code)?;
    // The prefix's machine roots for TLS (D750 item 7).
    machine_roots::for_each_server_root(|cert| host.add_root(cert));
    let session = Object::Session(Session { host, settings: Settings::DEFAULT });
    HANDLES.insert(Inet::new(flags & WINHTTP_FLAG_ASYNC != 0, Callback::NONE, session)?)
}

/// `BOOL WinHttpCloseHandle(HINTERNET hInternet)` (D750 item 9, D751
/// item 5, D1059).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpCloseHandle(h: HInternet) -> u32 {
    succeeded(callback::close(h))
}

/// `HINTERNET WinHttpConnect(HINTERNET hSession, LPCWSTR pswzServerName,
/// INTERNET_PORT nServerPort, DWORD dwReserved)` (D750 item 10). The port is
/// the low 16 bits of its argument.
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpConnect(
    session: HInternet,
    server: GuestPtr<u16>,
    port: u32,
    reserved: u32,
) -> HInternet {
    opened(connect(session, server, port as u16, reserved))
}

fn connect(h: HInternet, server: GuestPtr<u16>, port: u16, reserved: u32) -> Result<HInternet, u32> {
    let (asynchronous, callback, session) = {
        let mut handles = HANDLES.lock();
        let (common, session) = handles.session(h)?;
        (common.asynchronous, common.callback, SessionKey { handle: h, id: session.host.id() })
    };
    if server.is_null() || reserved != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let server = utf8_or_empty(server)?;
    if server.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let connect = Object::Connect(Connect { session, server, port });
    HANDLES.insert(Inet::new(asynchronous, callback, connect)?).map(created)
}

/// `HINTERNET WinHttpOpenRequest(HINTERNET hConnect, LPCWSTR pwszVerb,
/// LPCWSTR pwszObjectName, LPCWSTR pwszVersion, LPCWSTR pwszReferrer,
/// LPCWSTR *ppwszAcceptTypes, DWORD dwFlags)` (D750 items 4 and 10).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpOpenRequest(
    connect: HInternet,
    verb: GuestPtr<u16>,
    object: GuestPtr<u16>,
    version: GuestPtr<u16>,
    referrer: GuestPtr<u16>,
    accept: GuestPtr<GuestPtr<u16>>,
    flags: u32,
) -> HInternet {
    opened(open_request(connect, verb, object, version, referrer, accept, flags))
}

fn open_request(
    connect: HInternet,
    verb: GuestPtr<u16>,
    object: GuestPtr<u16>,
    version: GuestPtr<u16>,
    referrer: GuestPtr<u16>,
    accept: GuestPtr<GuestPtr<u16>>,
    flags: u32,
) -> Result<HInternet, u32> {
    let (asynchronous, callback, session, server, port) = {
        let mut handles = HANDLES.lock();
        let (common, connect) = handles.connect(connect)?;
        (common.asynchronous, common.callback, connect.session, copy(&connect.server)?, connect.port)
    };
    let known = WINHTTP_FLAG_SECURE
        | WINHTTP_FLAG_ESCAPE_PERCENT
        | WINHTTP_FLAG_NULL_CODEPAGE
        | WINHTTP_FLAG_ESCAPE_DISABLE
        | WINHTTP_FLAG_ESCAPE_DISABLE_QUERY
        | WINHTTP_FLAG_BYPASS_PROXY_CACHE;
    if flags & !known != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let secure = flags & WINHTTP_FLAG_SECURE != 0;
    let mut verb = utf8_or_empty(verb)?;
    if verb.is_empty() {
        push(&mut verb, b"GET")?;
    }
    let object = utf8_or_empty(object)?;
    let http10 = utf8_or_empty(version)?.eq_ignore_ascii_case(b"HTTP/1.0");
    let referrer = utf8_or_empty(referrer)?;
    let mut types = bytes();
    if !accept.is_null() {
        for t in (0..64).map(|i| accept.add(i).read()).take_while(|t| !t.is_null()) {
            if !types.is_empty() {
                push(&mut types, b", ")?;
            }
            push(&mut types, &utf8_or_empty(t)?)?;
        }
    }
    let port = match port {
        0 if secure => 443,
        0 => 80,
        p => p,
    };
    let mut host_flags = if asynchronous { request_flags::ASYNC } else { 0 };
    for (w, n) in [
        (WINHTTP_FLAG_SECURE, request_flags::SECURE),
        (WINHTTP_FLAG_ESCAPE_PERCENT, request_flags::ESCAPE_PERCENT),
        (WINHTTP_FLAG_ESCAPE_DISABLE, request_flags::ESCAPE_DISABLE),
        (WINHTTP_FLAG_ESCAPE_DISABLE_QUERY, request_flags::ESCAPE_DISABLE_QUERY),
    ] {
        if flags & w != 0 {
            host_flags |= n;
        }
    }
    // The object first: the host tags the request's completions with its
    // handle.
    let mut inet = Inet::new(asynchronous, callback, Object::Request(Request::new()))?;
    let header = nh::RequestHeader {
        flags: host_flags,
        port: u32::from(port),
        version: if http10 { 10 } else { 11 },
        host_len: server.len() as u32,
        verb_len: verb.len() as u32,
        object_len: object.len() as u32,
        referrer_len: referrer.len() as u32,
        accept_len: types.len() as u32,
        tag: Handles::handle_of(&inet).wide(),
    };
    let (host, settings) = {
        // The host copies its session's timeouts into the request, and so
        // does this DLL, with the redirect policy (D835).
        let _unchanged = SETTINGS.read();
        let settings = HANDLES.lock().settings_of(session).unwrap_or(Settings::DEFAULT);
        let host = session.id.open_request(&header, &[&server, &verb, &object, &referrer, &types]);
        (host.map_err(code)?, settings)
    };
    if settings.redirects != nh::redirect::NOT_TO_HTTP {
        host.id().set_redirects(settings.redirects).map_err(code)?;
    }
    if let Object::Request(request) = &mut inet.object {
        request.attach(host, settings);
    }
    HANDLES.insert(inet).map(created)
}

/// `WINHTTP_STATUS_CALLBACK WinHttpSetStatusCallback(HINTERNET hInternet,
/// WINHTTP_STATUS_CALLBACK lpfnInternetCallback, DWORD
/// dwNotificationFlags, DWORD_PTR dwReserved)` (D750 item 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpSetStatusCallback(
    h: HInternet,
    function: StatusCallback,
    flags: u32,
    reserved: Ptr,
) -> StatusCallback {
    set_status_callback(h, function, flags, reserved).unwrap_or_else(|e| {
        ptr::set_last_error(e);
        StatusCallback::INVALID
    })
}

/// The callback that `h` had.
fn set_status_callback(
    h: HInternet,
    function: StatusCallback,
    flags: u32,
    reserved: Ptr,
) -> Result<StatusCallback, u32> {
    let mut handles = HANDLES.lock();
    let callback = &mut handles.open(h)?.common.callback;
    if reserved != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    callback.flags = flags;
    Ok(core::mem::replace(&mut callback.function, function))
}

/// `BOOL WinHttpSetTimeouts(HINTERNET hInternet, int nResolveTimeout, int
/// nConnectTimeout, int nSendTimeout, int nReceiveTimeout)` (D750 item 6).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpSetTimeouts(h: HInternet, resolve: i32, connect: i32, send: i32, receive: i32) -> u32 {
    succeeded(change_timeouts(h, |t| {
        t.resolve = milliseconds(resolve)?;
        t.connect = milliseconds(connect)?;
        t.send = milliseconds(send)?;
        t.receive = milliseconds(receive)?;
        Ok(())
    }))
}

/// `BOOL WinHttpSendRequest(HINTERNET hRequest, LPCWSTR lpszHeaders, DWORD
/// dwHeadersLength, LPVOID lpOptional, DWORD dwOptionalLength, DWORD
/// dwTotalLength, DWORD_PTR dwContext)` (D750 items 4 and 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpSendRequest(
    h: HInternet,
    headers: GuestPtr<u16>,
    headers_len: u32,
    optional: GuestPtr<u8>,
    optional_len: u32,
    total: u32,
    context: Context,
) -> u32 {
    let optional = if optional.is_null() || optional_len == 0 {
        GuestSlice::new(GuestPtr::null(), 0)
    } else {
        GuestSlice::new(optional, optional_len as usize)
    };
    succeeded(send_request(h, headers, headers_len, optional, total, context))
}

fn send_request(
    h: HInternet,
    headers: GuestPtr<u16>,
    headers_len: u32,
    optional: GuestSlice<u8>,
    total: u32,
    context: Context,
) -> Result<(), u32> {
    let (request, asynchronous, mut text) = {
        let mut handles = HANDLES.lock();
        let (common, request) = handles.request(h)?;
        request.can_send()?;
        // The headers WinHttpAddRequestHeaders added come first (D835).
        (RequestKey { handle: h, id: request.id }, common.asynchronous, copy(&request.added)?)
    };
    if !headers.is_null() {
        let own = match headers_len {
            u32::MAX => ptr::wide_str(headers),
            n => GuestSlice::new(headers, n as usize),
        };
        push(&mut text, &utf8(own)?)?;
    }
    let optional_len = optional.len() as u32;
    if total != 0 && total < optional_len {
        return Err(ERROR_INVALID_PARAMETER);
    }
    // Learn: dwTotalLength past the optional data leaves the rest to
    // WinHttpWriteData (D962); 0 means the optional data is all.
    let input = send_input(&text, &copy_in(optional)?, total.max(optional_len))?;
    let begin = |common: &mut object::Common, request: &mut Request| {
        request.can_send()?;
        common.callback.context = context;
        request.headers = None;
        Ok(())
    };
    if asynchronous {
        let operation = Operation::Send { optional: optional.ptr() };
        return request.start(Start { operation, input: &input, inline: None }, begin);
    }
    {
        let mut handles = HANDLES.lock();
        let (common, request) = handles.again(request)?;
        begin(common, request)?;
    }
    if let Err(failure) = request.id.send(&input) {
        request.tell_secure_failure(failure.secure);
        return Err(failure.error);
    }
    if let Some((_, request)) = HANDLES.lock().find(request) {
        request.phase = Phase::Sent;
    }
    Ok(())
}

/// The request `h`, if it is in `phase` with no operation in progress, and
/// whether it is asynchronous.
fn request_in(h: HInternet, phase: Phase) -> Result<(RequestKey, bool), u32> {
    let mut handles = HANDLES.lock();
    let (common, request) = handles.request(h)?;
    request.ready(phase)?;
    Ok((RequestKey { handle: h, id: request.id }, common.asynchronous))
}

/// `BOOL WinHttpWriteData(HINTERNET hRequest, LPCVOID lpBuffer, DWORD
/// dwNumberOfBytesToWrite, LPDWORD lpdwNumberOfBytesWritten)` (D962): the
/// body bytes WinHttpSendRequest's `dwTotalLength` declared past its
/// optional data, after the send and before the receive.
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpWriteData(h: HInternet, buf: GuestPtr<u8>, len: u32, written: GuestPtr<u32>) -> u32 {
    succeeded(write_data(h, GuestSlice::new(buf, len as usize), written))
}

fn write_data(h: HInternet, mut left: GuestSlice<u8>, written: GuestPtr<u32>) -> Result<(), u32> {
    let (request, asynchronous) = request_in(h, Phase::Sent)?;
    if left.is_null() && !left.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if asynchronous {
        // Learn: the buffer stays valid until WRITE_COMPLETE; the rest
        // of a buffer past one transfer goes piece by piece.
        let input = copy_in(next_piece(&mut left))?;
        let operation = Operation::Write { left, written: 0 };
        return request.start(Start { operation, input: &input, inline: None }, |_, r| r.ready(Phase::Sent));
    }
    // As WinHttpReadData's count: zero before any work.
    put(written, 0);
    let mut done = 0;
    loop {
        // Again with what the host did not take.
        let mut rest = left;
        let n = request.id.write(&copy_in(next_piece(&mut rest))?).map_err(code)?;
        done += n;
        let n = (n as usize).min(left.len());
        left = GuestSlice::new(left.ptr().add(n), left.len() - n);
        if left.is_empty() || n == 0 {
            break;
        }
    }
    put(written, done);
    Ok(())
}

/// `BOOL WinHttpReceiveResponse(HINTERNET hRequest, LPVOID lpReserved)`
/// (D750 items 4, 5 and 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpReceiveResponse(h: HInternet, reserved: Ptr) -> u32 {
    succeeded(receive_response(h, reserved))
}

fn receive_response(h: HInternet, reserved: Ptr) -> Result<(), u32> {
    let (request, asynchronous) = request_in(h, Phase::Sent)?;
    if reserved != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if asynchronous {
        let start = Start { operation: Operation::Receive, input: &[], inline: None };
        return request.start(start, |_, r| r.ready(Phase::Sent));
    }
    let headers = request.id.receive().map_err(code)?;
    if let Some((_, request)) = HANDLES.lock().find(request) {
        request.headers = Some(headers);
        request.phase = Phase::Received;
    }
    request.tell_redirects();
    Ok(())
}

/// `BOOL WinHttpQueryDataAvailable(HINTERNET hRequest, LPDWORD
/// lpdwNumberOfBytesAvailable)` (D750 items 4 and 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpQueryDataAvailable(h: HInternet, available: GuestPtr<u32>) -> u32 {
    succeeded(query_data_available(h, available))
}

fn query_data_available(h: HInternet, available: GuestPtr<u32>) -> Result<(), u32> {
    let (request, asynchronous) = request_in(h, Phase::Received)?;
    if asynchronous {
        // The count also goes to `lpdwNumberOfBytesAvailable` when the
        // operation completes, before DATA_AVAILABLE (D1017; inferred
        // from Learn's warning that a non-NULL pointer here "can cause a
        // memory fault": God of War Ragnarök reads it there). One whose
        // answer is ready completes in this call (D1025).
        let start = Start { operation: Operation::Available { count: available }, input: &[], inline: Some(0) };
        return request.start(start, |_, r| r.ready(Phase::Received));
    }
    put(available, request.id.available().map_err(code)?);
    Ok(())
}

/// `BOOL WinHttpReadData(HINTERNET hRequest, LPVOID lpBuffer, DWORD
/// dwNumberOfBytesToRead, LPDWORD lpdwNumberOfBytesRead)` (D750 items 4
/// and 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpReadData(h: HInternet, buf: GuestPtr<u8>, len: u32, read: GuestPtr<u32>) -> u32 {
    succeeded(read_data(h, buf, len, read))
}

fn read_data(h: HInternet, buffer: GuestPtr<u8>, len: u32, count: GuestPtr<u32>) -> Result<(), u32> {
    let (request, asynchronous) = request_in(h, Phase::Received)?;
    if buffer.is_null() && len != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    // Learn: set to zero before any work.
    put(count, 0);
    if asynchronous {
        // The completion's bytes come through one transfer's output. The
        // count goes to `lpdwNumberOfBytesRead` when the read completes,
        // before READ_COMPLETE (D1017, inferred as for
        // WinHttpQueryDataAvailable). One whose bytes are buffered completes
        // in this call (D1025).
        let max = len.min(nh::MAX_TRANSFER - http_host::host::room_for_completion(0) as u32);
        let start = Start {
            operation: Operation::Read { buffer, count },
            input: &max.to_le_bytes(),
            inline: Some(max as usize),
        };
        return request.start(start, |_, r| r.ready(Phase::Received));
    }
    let data = request.id.read(len).map_err(code)?;
    GuestSlice::new(buffer, data.len()).copy_from(&data);
    put(count, data.len() as u32);
    Ok(())
}

/// `BOOL WinHttpQueryHeaders(HINTERNET hRequest, DWORD dwInfoLevel,
/// LPCWSTR pwszName, LPVOID lpBuffer, LPDWORD lpdwBufferLength, LPDWORD
/// lpdwIndex)` (D750 item 11).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpQueryHeaders(
    h: HInternet,
    level: u32,
    name: GuestPtr<u16>,
    buf: GuestPtr<u8>,
    len: GuestPtr<u32>,
    index: GuestPtr<u32>,
) -> u32 {
    let headers = || {
        let mut handles = HANDLES.lock();
        let (_, request) = handles.request(h)?;
        copy(request.headers.as_ref().ok_or(ERROR_WINHTTP_INCORRECT_HANDLE_STATE)?)
    };
    succeeded(headers().and_then(|block| query::query_headers(&block, level, name, buf, len, index)))
}

/// `BOOL WinHttpCrackUrl(LPCWSTR pwszUrl, DWORD dwUrlLength, DWORD
/// dwFlags, LPURL_COMPONENTS lpUrlComponents)` (D750 item 12).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpCrackUrl(
    url: GuestPtr<u16>,
    len: u32,
    flags: u32,
    components: GuestPtr<UrlComponents>,
) -> u32 {
    succeeded(crack::crack(url, len, flags, components))
}
