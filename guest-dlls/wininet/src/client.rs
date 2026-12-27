//! wininet's HTTP client (M11, D835): `InternetOpen`, `InternetConnect`,
//! `HttpOpenRequest`, `HttpAddRequestHeaders`, `HttpSendRequest`,
//! `InternetReadFile` and `InternetCloseHandle`.
//!
//! This DLL keeps the handles ([`crate::object`]), checks the arguments and
//! gives wininet's errors. The requests run on the host exactly as winhttp's
//! do: each session and each request is a host object of `MinwineHttp`
//! (syscall 158, [`http_host::host`]), driven by `crates/http` on the reactor
//! (D750, D751). Every call here is synchronous: it waits inside its
//! `MinwineHttp` call.

use http_host::headers::add_lines;
use http_host::host::{HostSession, send_input};
use http_host::text::{Bytes, bytes, copy, copy_in, push};
use nt_types::http::{self as nh, error as he, request_flags};

use crate::handle::{Context, HInternet};
use crate::object::{Connect, HANDLES, Inet, Object, Request, Session};
use crate::options::GLOBAL;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::text::{Char, counted, text_or_empty};
use crate::{
    ERROR_INCORRECT_HANDLE_STATE, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, FLAG_SECURE, code, opened, succeeded,
};

/// `INTERNET_OPEN_TYPE_*`.
const OPEN_TYPE_PRECONFIG: u32 = 0;
const OPEN_TYPE_DIRECT: u32 = 1;
const OPEN_TYPE_PROXY: u32 = 3;
const OPEN_TYPE_PRECONFIG_WITH_NO_AUTOPROXY: u32 = 4;
/// `INTERNET_SERVICE_*`.
const SERVICE_FTP: u32 = 1;
const SERVICE_GOPHER: u32 = 2;
const SERVICE_HTTP: u32 = 3;
/// `HttpOpenRequest`'s `INTERNET_FLAG_*`.
const FLAG_NO_AUTO_REDIRECT: u32 = 0x0020_0000;
const FLAG_IGNORE_REDIRECT_TO_HTTP: u32 = 0x0000_8000;
/// `HTTP_ADDREQ_FLAG_ADD | HTTP_ADDREQ_FLAG_REPLACE`.
const ADD_OR_REPLACE: u32 = inet::wininet::addreq::ADD | inet::wininet::addreq::REPLACE;

/// `BOOL InternetCloseHandle(HINTERNET hInternet)` (D835 item 1).
#[unsafe(no_mangle)]
pub extern "system" fn InternetCloseHandle(h: HInternet) -> u32 {
    succeeded(HANDLES.close(h))
}

/// `HINTERNET InternetOpenW(LPCWSTR lpszAgent, DWORD dwAccessType, LPCWSTR
/// lpszProxy, LPCWSTR lpszProxyBypass, DWORD dwFlags)` (D835 item 2).
#[unsafe(no_mangle)]
pub extern "system" fn InternetOpenW(
    agent: GuestPtr<u16>,
    access: u32,
    proxy: GuestPtr<u16>,
    bypass: GuestPtr<u16>,
    _flags: u32,
) -> HInternet {
    opened(open(agent, access, proxy, bypass))
}

/// `InternetOpenA`: [`InternetOpenW`] with ANSI strings.
#[unsafe(no_mangle)]
pub extern "system" fn InternetOpenA(
    agent: GuestPtr<u8>,
    access: u32,
    proxy: GuestPtr<u8>,
    bypass: GuestPtr<u8>,
    _flags: u32,
) -> HInternet {
    opened(open(agent, access, proxy, bypass))
}

fn open<C: Char>(agent: GuestPtr<C>, access: u32, proxy: GuestPtr<C>, bypass: GuestPtr<C>) -> Result<HInternet, u32> {
    let mode = match access {
        OPEN_TYPE_DIRECT => nh::proxy::DIRECT,
        OPEN_TYPE_PRECONFIG | OPEN_TYPE_PRECONFIG_WITH_NO_AUTOPROXY => nh::proxy::ENVIRONMENT,
        OPEN_TYPE_PROXY => nh::proxy::NAMED,
        _ => return Err(ERROR_INVALID_PARAMETER),
    };
    let agent = text_or_empty(agent)?;
    // Learn: the proxy lists are read only for INTERNET_OPEN_TYPE_PROXY.
    let (list, skip) = if mode == nh::proxy::NAMED {
        let list = text_or_empty(proxy)?;
        if list.is_empty() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        (list, text_or_empty(bypass)?)
    } else {
        (bytes(), bytes())
    };
    let timeouts = GLOBAL.lock().timeouts;
    let header = nh::SessionHeader {
        proxy: mode,
        agent_len: agent.len() as u32,
        proxy_len: list.len() as u32,
        bypass_len: skip.len() as u32,
        timeouts,
    };
    let host = HostSession::open(&header, &[&agent, &list, &skip]).map_err(code)?;
    // The prefix's machine roots for TLS, as winhttp's (D750 item 7).
    machine_roots::for_each_server_root(|cert| host.add_root(cert));
    let session = Object::Session(Session { host, agent });
    HANDLES.insert(Inet::new(None, Context::NULL, timeouts, session)?)
}

/// `HINTERNET InternetConnectW(HINTERNET hInternet, LPCWSTR lpszServerName,
/// INTERNET_PORT nServerPort, LPCWSTR lpszUserName, LPCWSTR lpszPassword,
/// DWORD dwService, DWORD dwFlags, DWORD_PTR dwContext)` (D835 item 3). The
/// port is the low 16 bits of its argument.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn InternetConnectW(
    session: HInternet,
    server: GuestPtr<u16>,
    port: u32,
    _user: GuestPtr<u16>,
    _password: GuestPtr<u16>,
    service: u32,
    _flags: u32,
    context: Context,
) -> HInternet {
    opened(connect(session, server, port as u16, service, context))
}

/// `InternetConnectA`: [`InternetConnectW`] with ANSI strings.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn InternetConnectA(
    session: HInternet,
    server: GuestPtr<u8>,
    port: u32,
    _user: GuestPtr<u8>,
    _password: GuestPtr<u8>,
    service: u32,
    _flags: u32,
    context: Context,
) -> HInternet {
    opened(connect(session, server, port as u16, service, context))
}

/// Record the server and port (D835 item 3); nothing touches the network.
fn connect<C: Char>(
    session: HInternet,
    server: GuestPtr<C>,
    port: u16,
    service: u32,
    context: Context,
) -> Result<HInternet, u32> {
    let (session, timeouts, host) = {
        let mut handles = HANDLES.lock();
        let (common, session) = handles.session(session)?;
        (common.key, common.timeouts, session.host.id())
    };
    match service {
        SERVICE_HTTP => {}
        SERVICE_FTP | SERVICE_GOPHER => return Err(ERROR_NOT_SUPPORTED),
        _ => return Err(ERROR_INVALID_PARAMETER),
    }
    let server = text_or_empty(server)?;
    if server.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let connect = Object::Connect(Connect { host, server, port });
    HANDLES.insert(Inet::new(Some(session), context, timeouts, connect)?)
}

/// `HINTERNET HttpOpenRequestW(HINTERNET hConnect, LPCWSTR lpszVerb,
/// LPCWSTR lpszObjectName, LPCWSTR lpszVersion, LPCWSTR lpszReferrer,
/// LPCWSTR *lplpszAcceptTypes, DWORD dwFlags, DWORD_PTR dwContext)` (D835
/// item 3).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn HttpOpenRequestW(
    connect: HInternet,
    verb: GuestPtr<u16>,
    object: GuestPtr<u16>,
    version: GuestPtr<u16>,
    referrer: GuestPtr<u16>,
    accept: GuestPtr<GuestPtr<u16>>,
    flags: u32,
    context: Context,
) -> HInternet {
    opened(open_request(connect, Wanted { verb, object, version, referrer, accept }, flags, context))
}

/// `HttpOpenRequestA`: [`HttpOpenRequestW`] with ANSI strings.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn HttpOpenRequestA(
    connect: HInternet,
    verb: GuestPtr<u8>,
    object: GuestPtr<u8>,
    version: GuestPtr<u8>,
    referrer: GuestPtr<u8>,
    accept: GuestPtr<GuestPtr<u8>>,
    flags: u32,
    context: Context,
) -> HInternet {
    opened(open_request(connect, Wanted { verb, object, version, referrer, accept }, flags, context))
}

/// `HttpOpenRequest`'s strings, each of which may be NULL.
struct Wanted<C> {
    verb: GuestPtr<C>,
    object: GuestPtr<C>,
    version: GuestPtr<C>,
    referrer: GuestPtr<C>,
    /// An array that ends with NULL.
    accept: GuestPtr<GuestPtr<C>>,
}

/// A host request on the session, with the connection's timeouts and the
/// flags' redirect policy; nothing touches the network.
fn open_request<C: Char>(
    connect: HInternet,
    wanted: Wanted<C>,
    flags: u32,
    context: Context,
) -> Result<HInternet, u32> {
    let (connect, timeouts, session, server, port) = {
        let mut handles = HANDLES.lock();
        let (common, connect) = handles.connect(connect)?;
        (common.key, common.timeouts, connect.host, copy(&connect.server)?, connect.port)
    };
    let mut verb = text_or_empty(wanted.verb)?;
    if verb.is_empty() {
        push(&mut verb, b"GET")?;
    }
    let object = text_or_empty(wanted.object)?;
    let http10 = text_or_empty(wanted.version)?.eq_ignore_ascii_case(b"HTTP/1.0");
    let referrer = text_or_empty(wanted.referrer)?;
    let mut types = bytes();
    if !wanted.accept.is_null() {
        for t in (0..64).map(|i| wanted.accept.add(i).read()).take_while(|t| !t.is_null()) {
            if !types.is_empty() {
                push(&mut types, b", ")?;
            }
            push(&mut types, &text_or_empty(t)?)?;
        }
    }
    let secure = flags & FLAG_SECURE != 0;
    let port = match port {
        0 if secure => 443,
        0 => 80,
        p => p,
    };
    let header = nh::RequestHeader {
        flags: request_flags::WININET | if secure { request_flags::SECURE } else { 0 },
        port: u32::from(port),
        version: if http10 { 10 } else { 11 },
        host_len: server.len() as u32,
        verb_len: verb.len() as u32,
        object_len: object.len() as u32,
        referrer_len: referrer.len() as u32,
        accept_len: types.len() as u32,
        tag: 0,
    };
    let host = session.open_request(&header, &[&server, &verb, &object, &referrer, &types]).map_err(code)?;
    host.id().set_timeouts(timeouts).map_err(code)?;
    let redirects = if flags & FLAG_NO_AUTO_REDIRECT != 0 {
        nh::redirect::NEVER
    } else if flags & FLAG_IGNORE_REDIRECT_TO_HTTP != 0 {
        nh::redirect::ALWAYS
    } else {
        nh::redirect::NOT_TO_HTTP
    };
    if redirects != nh::redirect::NOT_TO_HTTP {
        host.id().set_redirects(redirects).map_err(code)?;
    }
    let request = Object::Request(Request::new(host, secure));
    HANDLES.insert(Inet::new(Some(connect), context, timeouts, request)?)
}

/// `BOOL HttpAddRequestHeadersW(HINTERNET hRequest, LPCWSTR lpszHeaders,
/// DWORD dwHeadersLength, DWORD dwModifiers)` (D835 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn HttpAddRequestHeadersW(h: HInternet, headers: GuestPtr<u16>, len: u32, modifiers: u32) -> u32 {
    succeeded(add_headers(h, headers, len, modifiers))
}

fn add_headers<C: Char>(h: HInternet, headers: GuestPtr<C>, len: u32, modifiers: u32) -> Result<(), u32> {
    let key = HANDLES.lock().request(h)?.0.key;
    if headers.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let text = C::to_utf8(counted(headers, len))?;
    // The headers there are and the new ones in one step: another thread may
    // be adding some too.
    let mut handles = HANDLES.lock();
    handles.again(key)?;
    let (_, request) = handles.request(h)?;
    request.add(&text, modifiers & 0xFFFF_0000)
}

impl Request {
    /// Change the headers that go with every send, all of them or, on an error,
    /// none.
    fn add(&mut self, lines: &[u8], modifiers: u32) -> Result<(), u32> {
        let mut added = copy(&self.added)?;
        add_lines(&mut added, lines, modifiers)?;
        self.added = added;
        Ok(())
    }
}

/// `BOOL HttpSendRequestW(HINTERNET hRequest, LPCWSTR lpszHeaders, DWORD
/// dwHeadersLength, LPVOID lpOptional, DWORD dwOptionalLength)` (D835 item
/// 5).
#[unsafe(no_mangle)]
pub extern "system" fn HttpSendRequestW(
    h: HInternet,
    headers: GuestPtr<u16>,
    len: u32,
    optional: GuestPtr<u8>,
    optional_len: u32,
) -> u32 {
    succeeded(send_request(h, headers, len, GuestSlice::new(optional, optional_len as usize)))
}

/// `HttpSendRequestA`: [`HttpSendRequestW`] with ANSI headers.
#[unsafe(no_mangle)]
pub extern "system" fn HttpSendRequestA(
    h: HInternet,
    headers: GuestPtr<u8>,
    len: u32,
    optional: GuestPtr<u8>,
    optional_len: u32,
) -> u32 {
    succeeded(send_request(h, headers, len, GuestSlice::new(optional, optional_len as usize)))
}

/// Send the request and wait for the final response's headers. `headers` join
/// the request's own, as with `HTTP_ADDREQ_FLAG_ADD |
/// HTTP_ADDREQ_FLAG_REPLACE`, once the host accepts the send.
fn send_request<C: Char>(h: HInternet, headers: GuestPtr<C>, len: u32, optional: GuestSlice<u8>) -> Result<(), u32> {
    let request = HANDLES.claim(h, |_| Ok(()))?;
    let own = if headers.is_null() || len == 0 { bytes() } else { C::to_utf8(counted(headers, len))? };
    // The session's agent, unless the request names its own (so a later
    // INTERNET_OPTION_USER_AGENT applies).
    let agent = HANDLES.lock().agent_of(h)?;
    let mut lines = request.update(|r| copy(&r.added))??;
    add_lines(&mut lines, &own, ADD_OR_REPLACE)?;
    let named = core::str::from_utf8(&lines).is_ok_and(|b| inet::winhttp::find(b, "user-agent", 0).is_some());
    if !agent.is_empty() && !named {
        for s in [b"User-Agent: ".as_slice(), &agent, b"\r\n"] {
            push(&mut lines, s)?;
        }
    }
    let body = if optional.is_null() { bytes() } else { copy_in(optional)? };
    let input = send_input(&lines, &body, body.len() as u32)?;
    let sent = request.id.send(&input).map_err(code);
    // The host changed nothing. A response that was not read to its end is no
    // reason: it is given up (native run 52106714478, D1417).
    if sent == Err(ERROR_INCORRECT_HANDLE_STATE) {
        return sent;
    }
    request.update(|r| {
        r.headers = None;
        r.add(&own, ADD_OR_REPLACE)
    })??;
    sent?;
    let answer: Bytes = request.id.receive().map_err(code)?;
    request.update(|r| r.headers = Some(answer))
}

/// `BOOL InternetReadFile(HINTERNET hFile, LPVOID lpBuffer, DWORD
/// dwNumberOfBytesToRead, LPDWORD lpdwNumberOfBytesRead)` (D835 item 7).
#[unsafe(no_mangle)]
pub extern "system" fn InternetReadFile(h: HInternet, buffer: GuestPtr<u8>, len: u32, count: GuestPtr<u32>) -> u32 {
    succeeded(read_file(h, GuestSlice::new(buffer, len as usize), count))
}

/// Read until the buffer is full or the body ends; TRUE with 0 bytes at the
/// end. A connection that ends before the body does is the body's end too: a
/// program compares what came with the length it was told (native run
/// 52106714478, D1417, which saw it in the second read of two).
fn read_file(h: HInternet, buffer: GuestSlice<u8>, count: GuestPtr<u32>) -> Result<(), u32> {
    if count.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    count.write(0);
    let received = |r: &Request| if r.headers.is_some() { Ok(()) } else { Err(ERROR_INCORRECT_HANDLE_STATE) };
    let request = HANDLES.claim(h, received)?;
    if buffer.is_null() && !buffer.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let mut got = 0;
    while got < buffer.len() {
        let data = match request.id.read((buffer.len() - got) as u32) {
            Ok(data) if data.is_empty() => break,
            Ok(data) => data,
            // The program gets what came before the error, and the error from
            // its next call: the host keeps it.
            Err(_) if got > 0 => break,
            Err(cut) if cut.error == he::CONNECTION_ERROR => break,
            Err(failure) => return Err(code(failure)),
        };
        GuestSlice::new(buffer.ptr().add(got), data.len()).copy_from(&data);
        got += data.len();
    }
    count.write(got as u32);
    Ok(())
}
