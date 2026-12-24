//! wininet's HTTP client (M11, D835): `InternetOpen`, `InternetConnect`,
//! `HttpOpenRequest`, `HttpAddRequestHeaders`, `HttpSendRequest`,
//! `InternetReadFile` and `InternetCloseHandle`.
//!
//! This DLL keeps the `HINTERNET` handles (each the address of one of its
//! [`Inet`] objects, checked against a table of live handles), checks the
//! arguments and gives wininet's errors. The requests run on the host
//! exactly as winhttp's do: each session and each request is a host object
//! of `MinwineHttp` (syscall 158, `nt_types::http`), driven by
//! `crates/http` on the reactor (D750, D751). Every call here is
//! synchronous: it waits inside its `MinwineHttp` call.

use alloc::boxed::Box;
use alloc::vec::Vec;
use nt_types::Ptr;

use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr, addr_of};
use guest_common::sync::SpinLock;
use nt_types::abi::Plain;
use nt_types::http::{self as nh, Outcome, op, request_flags};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::imports::ProcessHeap;
use crate::text::{Cs, arg};
use crate::{
    Bytes, ERROR_INCORRECT_HANDLE_STATE, ERROR_INCORRECT_HANDLE_TYPE, ERROR_INTERNAL_ERROR, ERROR_INVALID_HANDLE,
    ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY, ERROR_NOT_SUPPORTED, bytes,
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
const FLAG_SECURE: u32 = 0x0080_0000;
const FLAG_NO_AUTO_REDIRECT: u32 = 0x0020_0000;
const FLAG_IGNORE_REDIRECT_TO_HTTP: u32 = 0x0000_8000;
/// `HTTP_ADDREQ_FLAG_ADD | HTTP_ADDREQ_FLAG_REPLACE`.
const ADD_OR_REPLACE: u32 = inet::wininet::addreq::ADD | inet::wininet::addreq::REPLACE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Session,
    Connect,
    Request,
}

/// One `HINTERNET`. It lives in [`HANDLES`] and is reached only under the
/// table's lock, for short steps: no host call runs with the lock held.
pub struct Inet {
    pub kind: Kind,
    /// The handle this one was made from (0 for a session).
    pub parent: u64,
    /// The handles made from this one: closed with it (D835 item 1).
    pub children: Vec<u64, ProcessHeap>,
    /// The host object: the session's id (sessions and connects) or the
    /// request's.
    pub host: u64,
    pub context: u64,
    /// The timeouts the next requests made under this handle get; a
    /// request's own.
    pub timeouts: nh::Timeouts,
    /// A session's user agent (UTF-8).
    pub agent: Bytes,
    /// A connect's server (UTF-8) and port (0: the scheme's default).
    pub server: Bytes,
    pub port: u16,
    /// A request's `HttpOpenRequest` flags, and the
    /// `INTERNET_OPTION_SECURITY_FLAGS` it was given.
    pub flags: u32,
    pub security: u32,
    /// A request's headers (`HttpAddRequestHeaders`, and those
    /// `HttpSendRequest` was given): `Name: value` lines ended by CRLF.
    pub added: Bytes,
    /// `MinwineHttp`'s `HEADERS` answer once the response arrived.
    pub headers: Option<Bytes>,
}

impl Inet {
    fn new(kind: Kind, parent: u64, host: u64, timeouts: nh::Timeouts) -> Inet {
        Inet {
            kind,
            parent,
            children: Vec::new_in(ProcessHeap::new()),
            host,
            context: 0,
            timeouts,
            agent: bytes(),
            server: bytes(),
            port: 0,
            flags: 0,
            security: 0,
            added: bytes(),
            headers: None,
        }
    }
}

static HANDLES: Table<Box<Inet, ProcessHeap>, 512> = Table::new();

/// The options a NULL handle sets (D835 item 9): the timeouts new
/// sessions start with, and the connection limits.
pub struct Global {
    pub timeouts: nh::Timeouts,
    pub max_conns: u32,
    pub max_conns_1_0: u32,
}

pub static GLOBAL: SpinLock<Global> =
    SpinLock::new(Global { timeouts: nh::Timeouts::DEFAULT, max_conns: 6, max_conns_1_0: 4 });

/// `f` on the object behind `h`, else `ERROR_INVALID_HANDLE`.
pub fn with<R>(h: u64, f: impl FnOnce(&mut Inet) -> R) -> Result<R, u32> {
    HANDLES.with(h, |o| f(o)).ok_or(ERROR_INVALID_HANDLE)
}

/// As [`with`], of kind `kind`, else `ERROR_INTERNET_INCORRECT_HANDLE_TYPE`.
pub fn with_kind<R>(h: u64, kind: Kind, f: impl FnOnce(&mut Inet) -> R) -> Result<R, u32> {
    with(h, |o| if o.kind == kind { Ok(f(o)) } else { Err(ERROR_INCORRECT_HANDLE_TYPE) })?
}

/// A copy of some bytes of an object, under the table's lock.
pub fn copy(b: &[u8]) -> Result<Bytes, u32> {
    let mut v = bytes();
    v.try_reserve_exact(b.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    v.extend_from_slice(b);
    Ok(v)
}

/// The session `h` was made from (itself for a session), 0 if gone.
pub fn session_of(h: u64) -> u64 {
    let mut at = h;
    for _ in 0..3 {
        match HANDLES.with(at, |o| (o.kind, o.parent)) {
            Some((Kind::Session, _)) => return at,
            Some((_, p)) => at = p,
            None => return 0,
        }
    }
    0
}

/// One `MinwineHttp` call: its outcome and what followed it, or the error
/// of a status. The output buffer grows to the size the host asks for.
pub fn call(object: u64, operation: u32, input: &[u8], out_hint: usize) -> Result<(Outcome, Bytes), u32> {
    let mut cap = out_hint.max(Outcome::SIZE);
    loop {
        let mut out = bytes();
        out.try_reserve_exact(cap).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        out.resize(cap, 0);
        let mut ret = 0u32;
        let args = [
            object,
            u64::from(operation),
            if input.is_empty() { 0 } else { input.as_ptr() as u64 },
            input.len() as u64,
            out.as_mut_ptr() as u64,
            cap as u64,
            addr_of(&mut ret),
        ];
        let st = ptr::gate_call(&RawCall::new(Sysno::MinwineHttp, &args));
        if st == NtStatus::BUFFER_TOO_SMALL && (ret as usize) > cap && (ret as usize) <= nh::MAX_TRANSFER as usize {
            cap = ret as usize;
            continue;
        }
        if st == NtStatus::INVALID_HANDLE {
            return Err(ERROR_INVALID_HANDLE);
        }
        if st == NtStatus::INVALID_PARAMETER || st == NtStatus::ACCESS_VIOLATION {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if !st.is_success() {
            return Err(ERROR_INTERNAL_ERROR);
        }
        let o = Outcome::read_from(&out).ok_or(ERROR_INTERNAL_ERROR)?;
        let end = (ret as usize).clamp(Outcome::SIZE, cap);
        let rest = copy(&out[Outcome::SIZE..end])?;
        return Ok((o, rest));
    }
}

/// A host operation that answers only its outcome: `Ok`, or wininet's
/// error for it (`inet::wininet::error`, D835 item 6).
fn run(object: u64, operation: u32, input: &[u8]) -> Result<(), u32> {
    let (o, _) = call(object, operation, input, Outcome::SIZE)?;
    if o.error != 0 { Err(inet::wininet::error(o.error, o.secure)) } else { Ok(()) }
}

fn record<T: Plain>(r: &T, extra: usize) -> Result<Bytes, u32> {
    let mut v = bytes();
    v.try_reserve(T::SIZE + extra).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    v.resize(T::SIZE, 0);
    r.write_to(&mut v);
    Ok(v)
}

fn push(dst: &mut Bytes, s: &[u8]) -> Result<(), u32> {
    dst.try_reserve(s.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    dst.extend_from_slice(s);
    Ok(())
}

/// The id an `OPEN_SESSION` or `OPEN_REQUEST` answered.
fn opened(object: u64, operation: u32, input: &[u8]) -> Result<u64, u32> {
    let (r, rest) = call(object, operation, input, Outcome::SIZE + 8)?;
    if r.error != 0 {
        return Err(inet::wininet::error(r.error, r.secure));
    }
    u64::read_from(&rest).ok_or(ERROR_INTERNAL_ERROR)
}

/// Register `o` as a child of its parent; on failure its host object
/// `host` (if any) closes.
fn insert(o: Inet, host: u64) -> Result<u64, u32> {
    let parent = o.parent;
    let close_host = || {
        if host != 0 {
            let _ = call(host, op::CLOSE, &[], Outcome::SIZE);
        }
    };
    let h = match HANDLES.insert(Box::new_in(o, ProcessHeap::new())) {
        Ok(h) => h,
        Err(_) => {
            close_host();
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
    };
    if parent != 0 {
        let linked = HANDLES.with(parent, |p| {
            p.children.try_reserve(1).is_ok() && {
                p.children.push(h);
                true
            }
        });
        if linked != Some(true) {
            drop(HANDLES.remove(h));
            close_host();
            return Err(if linked.is_none() { ERROR_INVALID_HANDLE } else { ERROR_NOT_ENOUGH_MEMORY });
        }
    }
    Ok(h)
}

/// Close `h` and every handle made from it (D835 item 1): a session's and
/// a request's host objects go (a call waiting on the request ends with
/// `ERROR_INTERNET_OPERATION_CANCELLED`, D751 item 5).
fn close(h: u64) -> bool {
    let Some(mut o) = HANDLES.remove(h) else { return false };
    let children = core::mem::replace(&mut o.children, Vec::new_in(ProcessHeap::new()));
    for c in children {
        close(c);
    }
    if o.kind != Kind::Connect && o.host != 0 {
        let _ = call(o.host, op::CLOSE, &[], Outcome::SIZE);
    }
    if o.parent != 0 {
        HANDLES.with(o.parent, |p| p.children.retain(|&c| c != h));
    }
    true
}

/// `BOOL InternetCloseHandle(HINTERNET hInternet)` (D835 item 1).
#[unsafe(no_mangle)]
pub extern "system" fn InternetCloseHandle(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    if close(h) { 1 } else { crate::fail(ERROR_INVALID_HANDLE) }
}

/// `InternetOpen` (D835 item 2).
fn open(cs: Cs, agent: u64, access: u32, proxy: u64, bypass: u64, flags: u32) -> Result<u64, u32> {
    let mode = match access {
        OPEN_TYPE_DIRECT => nh::proxy::DIRECT,
        OPEN_TYPE_PRECONFIG | OPEN_TYPE_PRECONFIG_WITH_NO_AUTOPROXY => nh::proxy::ENVIRONMENT,
        OPEN_TYPE_PROXY => nh::proxy::NAMED,
        _ => return Err(ERROR_INVALID_PARAMETER),
    };
    let agent = if agent == 0 { bytes() } else { arg(agent, None, cs)? };
    // Learn: the proxy lists are read only for INTERNET_OPEN_TYPE_PROXY.
    let (list, skip) = if mode == nh::proxy::NAMED {
        if proxy == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        (arg(proxy, None, cs)?, if bypass == 0 { bytes() } else { arg(bypass, None, cs)? })
    } else {
        (bytes(), bytes())
    };
    if mode == nh::proxy::NAMED && list.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let timeouts = GLOBAL.with(|g| g.timeouts);
    let hdr = nh::SessionHeader {
        proxy: mode,
        agent_len: agent.len() as u32,
        proxy_len: list.len() as u32,
        bypass_len: skip.len() as u32,
        timeouts,
    };
    let mut input = record(&hdr, agent.len() + list.len() + skip.len())?;
    for s in [&agent, &list, &skip] {
        push(&mut input, s)?;
    }
    let id = opened(0, op::OPEN_SESSION, &input)?;
    // The prefix's machine roots for TLS, as winhttp's (D750 item 7).
    machine_roots::for_each_server_root(|cert| {
        let _ = call(id, op::ADD_ROOT, cert, Outcome::SIZE);
    });
    let mut o = Inet::new(Kind::Session, 0, id, timeouts);
    o.agent = agent;
    o.flags = flags;
    insert(o, id)
}

/// `HINTERNET InternetOpenW(LPCWSTR lpszAgent, DWORD dwAccessType, LPCWSTR
/// lpszProxy, LPCWSTR lpszProxyBypass, DWORD dwFlags)` (D835 item 2).
#[unsafe(no_mangle)]
pub extern "system" fn InternetOpenW(agent: Ptr, access: u32, proxy: Ptr, bypass: Ptr, flags: u32) -> u64 {
    let agent = nt_types::wide(agent);
    let proxy = nt_types::wide(proxy);
    let bypass = nt_types::wide(bypass);
    open(Cs::W, agent, access, proxy, bypass, flags).unwrap_or_else(crate::fail_null)
}

/// `InternetOpenA`: [`InternetOpenW`] with ANSI strings.
#[unsafe(no_mangle)]
pub extern "system" fn InternetOpenA(agent: Ptr, access: u32, proxy: Ptr, bypass: Ptr, flags: u32) -> u64 {
    let agent = nt_types::wide(agent);
    let proxy = nt_types::wide(proxy);
    let bypass = nt_types::wide(bypass);
    open(Cs::A, agent, access, proxy, bypass, flags).unwrap_or_else(crate::fail_null)
}

/// `InternetConnect` (D835 item 3): records the server and port; nothing
/// touches the network.
#[allow(clippy::too_many_arguments)]
fn connect(
    cs: Cs,
    session: u64,
    server: u64,
    port: u16,
    _user: u64,
    _password: u64,
    service: u32,
    context: u64,
) -> Result<u64, u32> {
    let (host, timeouts) = with_kind(session, Kind::Session, |o| (o.host, o.timeouts))?;
    match service {
        SERVICE_HTTP => {}
        SERVICE_FTP | SERVICE_GOPHER => return Err(ERROR_NOT_SUPPORTED),
        _ => return Err(ERROR_INVALID_PARAMETER),
    }
    if server == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let name = arg(server, None, cs)?;
    if name.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let mut o = Inet::new(Kind::Connect, session, host, timeouts);
    o.server = name;
    o.port = port;
    o.context = context;
    insert(o, 0)
}

/// `HINTERNET InternetConnectW(HINTERNET hInternet, LPCWSTR lpszServerName,
/// INTERNET_PORT nServerPort, LPCWSTR lpszUserName, LPCWSTR lpszPassword,
/// DWORD dwService, DWORD dwFlags, DWORD_PTR dwContext)` (D835 item 3).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn InternetConnectW(
    session: Ptr,
    server: Ptr,
    port: Ptr,
    user: Ptr,
    password: Ptr,
    service: u32,
    _flags: u32,
    context: Ptr,
) -> u64 {
    let session = nt_types::wide(session);
    let server = nt_types::wide(server);
    let port = nt_types::wide(port);
    let user = nt_types::wide(user);
    let password = nt_types::wide(password);
    let context = nt_types::wide(context);
    connect(Cs::W, session, server, port as u16, user, password, service, context).unwrap_or_else(crate::fail_null)
}

/// `InternetConnectA`: [`InternetConnectW`] with ANSI strings.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn InternetConnectA(
    session: Ptr,
    server: Ptr,
    port: Ptr,
    user: Ptr,
    password: Ptr,
    service: u32,
    _flags: u32,
    context: Ptr,
) -> u64 {
    let session = nt_types::wide(session);
    let server = nt_types::wide(server);
    let port = nt_types::wide(port);
    let user = nt_types::wide(user);
    let password = nt_types::wide(password);
    let context = nt_types::wide(context);
    connect(Cs::A, session, server, port as u16, user, password, service, context).unwrap_or_else(crate::fail_null)
}

/// `HttpOpenRequest` (D835 item 3): a host request on the session, with
/// the connect's timeouts and the flags' redirect policy; nothing touches
/// the network.
#[allow(clippy::too_many_arguments)]
fn open_request(
    cs: Cs,
    connect: u64,
    verb: u64,
    object: u64,
    version: u64,
    referrer: u64,
    accept: u64,
    flags: u32,
    context: u64,
) -> Result<u64, u32> {
    let (session, server, port, timeouts) =
        with_kind(connect, Kind::Connect, |o| Ok::<_, u32>((o.host, copy(&o.server)?, o.port, o.timeouts)))??;
    let secure = flags & FLAG_SECURE != 0;
    let mut verb = if verb == 0 { bytes() } else { arg(verb, None, cs)? };
    if verb.is_empty() {
        verb.extend_from_slice(b"GET");
    }
    let object = if object == 0 { bytes() } else { arg(object, None, cs)? };
    let version = if version == 0 { bytes() } else { arg(version, None, cs)? };
    let referrer = if referrer == 0 { bytes() } else { arg(referrer, None, cs)? };
    let mut types = bytes();
    if accept != 0 {
        for i in 0..64 {
            let p = ptr::read_ptr(accept + ptr::PTR_BYTES * i as u64);
            if p == 0 {
                break;
            }
            if !types.is_empty() {
                push(&mut types, b", ")?;
            }
            push(&mut types, &arg(p, None, cs)?)?;
        }
    }
    let port = match port {
        0 if secure => 443,
        0 => 80,
        p => p,
    };
    let hdr = nh::RequestHeader {
        flags: if secure { request_flags::SECURE } else { 0 },
        port: u32::from(port),
        version: if version.eq_ignore_ascii_case(b"HTTP/1.0") { 10 } else { 11 },
        host_len: server.len() as u32,
        verb_len: verb.len() as u32,
        object_len: object.len() as u32,
        referrer_len: referrer.len() as u32,
        accept_len: types.len() as u32,
        tag: 0,
    };
    let mut input = record(&hdr, 256)?;
    for s in [&server, &verb, &object, &referrer, &types] {
        push(&mut input, s)?;
    }
    let id = opened(session, op::OPEN_REQUEST, &input)?;
    let policy = if flags & FLAG_NO_AUTO_REDIRECT != 0 {
        nh::redirect::NEVER
    } else if flags & FLAG_IGNORE_REDIRECT_TO_HTTP != 0 {
        nh::redirect::ALWAYS
    } else {
        nh::redirect::NOT_TO_HTTP
    };
    let mut t = [0u8; 16];
    timeouts.write_to(&mut t);
    let set = run(id, op::SET_TIMEOUTS, &t).and_then(|()| {
        if policy == nh::redirect::NOT_TO_HTTP { Ok(()) } else { run(id, op::SET_REDIRECTS, &policy.to_le_bytes()) }
    });
    if let Err(e) = set {
        let _ = call(id, op::CLOSE, &[], Outcome::SIZE);
        return Err(e);
    }
    let mut o = Inet::new(Kind::Request, connect, id, timeouts);
    o.flags = flags;
    o.context = context;
    insert(o, id)
}

/// `HINTERNET HttpOpenRequestW(HINTERNET hConnect, LPCWSTR lpszVerb,
/// LPCWSTR lpszObjectName, LPCWSTR lpszVersion, LPCWSTR lpszReferrer,
/// LPCWSTR *lplpszAcceptTypes, DWORD dwFlags, DWORD_PTR dwContext)` (D835
/// item 3).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn HttpOpenRequestW(
    connect: Ptr,
    verb: Ptr,
    object: Ptr,
    version: Ptr,
    referrer: Ptr,
    accept: Ptr,
    flags: u32,
    context: Ptr,
) -> u64 {
    let connect = nt_types::wide(connect);
    let verb = nt_types::wide(verb);
    let object = nt_types::wide(object);
    let version = nt_types::wide(version);
    let referrer = nt_types::wide(referrer);
    let accept = nt_types::wide(accept);
    let context = nt_types::wide(context);
    open_request(Cs::W, connect, verb, object, version, referrer, accept, flags, context)
        .unwrap_or_else(crate::fail_null)
}

/// `HttpOpenRequestA`: [`HttpOpenRequestW`] with ANSI strings.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn HttpOpenRequestA(
    connect: Ptr,
    verb: Ptr,
    object: Ptr,
    version: Ptr,
    referrer: Ptr,
    accept: Ptr,
    flags: u32,
    context: Ptr,
) -> u64 {
    let connect = nt_types::wide(connect);
    let verb = nt_types::wide(verb);
    let object = nt_types::wide(object);
    let version = nt_types::wide(version);
    let referrer = nt_types::wide(referrer);
    let accept = nt_types::wide(accept);
    let context = nt_types::wide(context);
    open_request(Cs::A, connect, verb, object, version, referrer, accept, flags, context)
        .unwrap_or_else(crate::fail_null)
}

/// Apply each header line of `text` (CRLF or LF separated; empty lines
/// skipped) to `block` with `modifiers` (`inet::wininet::add_header`,
/// D835 item 4). The first line that fails stops the rest; the lines
/// before it stay.
fn add_lines(block: &mut Bytes, text: &[u8], modifiers: u32) -> Result<(), u32> {
    let text = core::str::from_utf8(text).map_err(|_| nh::error::INVALID_HEADER)?;
    for line in text.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.trim().is_empty()) {
        let edit = inet::wininet::add_header(core::str::from_utf8(block).unwrap_or(""), line, modifiers)?;
        let Some(e) = edit else { continue };
        let mut next = bytes();
        next.try_reserve(block.len() + line.len() + 4).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        next.extend_from_slice(&block[..e.start]);
        for p in e.parts {
            next.extend_from_slice(p.as_bytes());
        }
        next.extend_from_slice(&block[e.end..]);
        *block = next;
    }
    Ok(())
}

/// The headers string argument: `len` units, or up to the NUL for -1.
fn headers_arg(p: u64, len: u32, cs: Cs) -> Result<Bytes, u32> {
    arg(p, if len == u32::MAX { None } else { Some(len as usize) }, cs)
}

/// `HttpAddRequestHeaders` (D835 item 4).
fn add_headers(cs: Cs, h: u64, headers: u64, len: u32, modifiers: u32) -> Result<u32, u32> {
    let mut block = with_kind(h, Kind::Request, |o| copy(&o.added))??;
    if headers == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let text = headers_arg(headers, len, cs)?;
    add_lines(&mut block, &text, modifiers & 0xFFFF_0000)?;
    with(h, |o| o.added = block)?;
    Ok(1)
}

/// `BOOL HttpAddRequestHeadersW(HINTERNET hRequest, LPCWSTR lpszHeaders,
/// DWORD dwHeadersLength, DWORD dwModifiers)` (D835 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn HttpAddRequestHeadersW(h: Ptr, headers: Ptr, len: u32, modifiers: u32) -> u32 {
    let h = nt_types::wide(h);
    let headers = nt_types::wide(headers);
    add_headers(Cs::W, h, headers, len, modifiers).unwrap_or_else(crate::fail)
}

/// `HttpSendRequest` (D835 item 5): the headers given join the request's
/// (as `HTTP_ADDREQ_FLAG_ADD | HTTP_ADDREQ_FLAG_REPLACE`), then the host
/// sends the request and waits for the final response's headers.
fn send_request(cs: Cs, h: u64, headers: u64, len: u32, optional: u64, optional_len: u32) -> Result<u32, u32> {
    let (host, mut block) = with_kind(h, Kind::Request, |o| Ok::<_, u32>((o.host, copy(&o.added)?)))??;
    if headers != 0 && len != 0 {
        let text = headers_arg(headers, len, cs)?;
        add_lines(&mut block, &text, ADD_OR_REPLACE)?;
        let keep = copy(&block)?;
        with(h, |o| o.added = keep)?;
    }
    // The session's agent, unless the request names its own (so a later
    // INTERNET_OPTION_USER_AGENT applies).
    let agent = with(session_of(h), |o| copy(&o.agent)).unwrap_or_else(|_| Ok(bytes()))?;
    let named = core::str::from_utf8(&block).is_ok_and(|b| inet::winhttp::find(b, "user-agent", 0).is_some());
    if !agent.is_empty() && !named {
        for s in [b"User-Agent: ".as_slice(), &agent, b"\r\n"] {
            push(&mut block, s)?;
        }
    }
    let (optional, optional_len) = if optional == 0 { (0, 0) } else { (optional, optional_len) };
    let hdr = nh::SendHeader { headers_len: block.len() as u32, total: optional_len };
    let mut input = record(&hdr, block.len() + optional_len as usize)?;
    push(&mut input, &block)?;
    let at = input.len();
    input.try_reserve_exact(optional_len as usize).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    input.resize(at + optional_len as usize, 0);
    if optional_len > 0 {
        ptr::read_bytes_into(GuestPtr::new(optional), &mut input[at..]);
    }
    with(h, |o| o.headers = None)?;
    run(host, op::SEND, &input)?;
    let (r, rest) = call(host, op::RECEIVE, &[], 0x1_0000)?;
    if r.error != 0 {
        return Err(inet::wininet::error(r.error, r.secure));
    }
    let rest = if rest.is_empty() {
        let (hd, rest) = call(host, op::HEADERS, &[], 4096)?;
        if hd.error != 0 {
            return Err(inet::wininet::error(hd.error, hd.secure));
        }
        rest
    } else {
        rest
    };
    with(h, |o| o.headers = Some(rest))?;
    Ok(1)
}

/// `BOOL HttpSendRequestW(HINTERNET hRequest, LPCWSTR lpszHeaders, DWORD
/// dwHeadersLength, LPVOID lpOptional, DWORD dwOptionalLength)` (D835 item
/// 5).
#[unsafe(no_mangle)]
pub extern "system" fn HttpSendRequestW(h: Ptr, headers: Ptr, len: u32, optional: Ptr, optional_len: u32) -> u32 {
    let h = nt_types::wide(h);
    let headers = nt_types::wide(headers);
    let optional = nt_types::wide(optional);
    send_request(Cs::W, h, headers, len, optional, optional_len).unwrap_or_else(crate::fail)
}

/// `HttpSendRequestA`: [`HttpSendRequestW`] with ANSI headers.
#[unsafe(no_mangle)]
pub extern "system" fn HttpSendRequestA(h: Ptr, headers: Ptr, len: u32, optional: Ptr, optional_len: u32) -> u32 {
    let h = nt_types::wide(h);
    let headers = nt_types::wide(headers);
    let optional = nt_types::wide(optional);
    send_request(Cs::A, h, headers, len, optional, optional_len).unwrap_or_else(crate::fail)
}

/// `InternetReadFile` (D835 item 7): reads until `n` bytes or the end of
/// the body; TRUE with 0 bytes at the end.
fn read_file(h: u64, buf: u64, n: u32, read: u64) -> Result<u32, u32> {
    if read == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    ptr::write_u32(read, 0);
    let (host, received) = with(h, |o| (o.kind, o.host, o.headers.is_some())).and_then(|(kind, host, r)| {
        if kind == Kind::Request { Ok((host, r)) } else { Err(ERROR_INCORRECT_HANDLE_TYPE) }
    })?;
    if !received {
        return Err(ERROR_INCORRECT_HANDLE_STATE);
    }
    if buf == 0 && n != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let mut got = 0u32;
    while got < n {
        let max = (n - got).min(nh::MAX_TRANSFER - Outcome::SIZE as u32);
        let (r, data) = match call(host, op::READ, &max.to_le_bytes(), Outcome::SIZE + max as usize) {
            Ok(v) => v,
            Err(_) if got > 0 => break,
            Err(e) => return Err(e),
        };
        if r.error != 0 {
            if got > 0 {
                break;
            }
            return Err(inet::wininet::error(r.error, r.secure));
        }
        if data.is_empty() {
            break;
        }
        ptr::write_bytes(GuestPtr::new(buf + u64::from(got)), &data);
        got += data.len() as u32;
    }
    ptr::write_u32(read, got);
    Ok(1)
}

/// `BOOL InternetReadFile(HINTERNET hFile, LPVOID lpBuffer, DWORD
/// dwNumberOfBytesToRead, LPDWORD lpdwNumberOfBytesRead)` (D835 item 7).
#[unsafe(no_mangle)]
pub extern "system" fn InternetReadFile(h: Ptr, buf: Ptr, n: u32, read: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let buf = nt_types::wide(buf);
    let read = nt_types::wide(read);
    read_file(h, buf, n, read).unwrap_or_else(crate::fail)
}

/// Push a handle's new timeouts to its host object: a session's for the
/// requests the host opens after, a request's own (a connect has none).
pub fn apply_timeouts(h: u64, t: nh::Timeouts) -> Result<(), u32> {
    let (kind, host) = with(h, |o| {
        o.timeouts = t;
        (o.kind, o.host)
    })?;
    if kind == Kind::Connect {
        return Ok(());
    }
    let mut rec = [0u8; 16];
    t.write_to(&mut rec);
    run(host, op::SET_TIMEOUTS, &rec)
}
