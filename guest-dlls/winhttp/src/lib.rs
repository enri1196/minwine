//! Our winhttp.dll (M9 Task 46, D750): the twelve WinHTTP functions
//! OpenTTD 15.3 imports, with real HTTP and HTTPS.
//!
//! - An `HINTERNET` is the address of one of this DLL's [`Inet`] objects,
//!   checked against a table of live handles before use (D682 item 6).
//!   Sessions and requests have a host object behind them; every host
//!   operation is one `MinwineHttp` request (syscall 158,
//!   `nt_types::http`).
//! - Synchronous requests make the blocking host call on the calling
//!   thread. Asynchronous ones (`WINHTTP_FLAG_ASYNC`) hand it to the
//!   request's worker thread, a guest thread made with `CreateThread`,
//!   which makes the call and then runs the status callback (D750 item 9).
//! - [`crack`]: `WinHttpCrackUrl`; [`query`]: `WinHttpQueryHeaders`;
//!   [`roots`]: the prefix's machine root store for TLS.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod crack;
mod imports;
mod query;
mod roots;

use alloc::boxed::Box;
use alloc::vec::Vec;

use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr, addr_of};
use imports::{self as k, ProcessHeap};
use nt_types::abi::Plain;
use nt_types::http::{self as nh, Outcome, op, request_flags};
use nt_types::{NtStatus, RawCall, Sysno};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

pub(crate) type Bytes = Vec<u8, ProcessHeap>;

pub(crate) fn bytes() -> Bytes {
    Vec::new_in(ProcessHeap::new())
}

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
/// `WINHTTP_INVALID_STATUS_CALLBACK`.
const INVALID_STATUS_CALLBACK: u64 = u64::MAX;

/// `WINHTTP_CALLBACK_STATUS_*` (SDK).
mod status {
    pub const HANDLE_CREATED: u32 = 0x400;
    pub const HANDLE_CLOSING: u32 = 0x800;
    pub const REDIRECT: u32 = 0x4000;
    pub const SECURE_FAILURE: u32 = 0x1_0000;
    pub const HEADERS_AVAILABLE: u32 = 0x2_0000;
    pub const DATA_AVAILABLE: u32 = 0x4_0000;
    pub const READ_COMPLETE: u32 = 0x8_0000;
    pub const REQUEST_ERROR: u32 = 0x20_0000;
    pub const SENDREQUEST_COMPLETE: u32 = 0x40_0000;
}

/// `WINHTTP_ASYNC_RESULT::dwResult` (SDK).
mod api {
    pub const RECEIVE_RESPONSE: u64 = 1;
    pub const QUERY_DATA_AVAILABLE: u64 = 2;
    pub const READ_DATA: u64 = 3;
    pub const SEND_REQUEST: u64 = 5;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Session,
    Connect,
    Request,
}

/// A handle's status callback, notification mask and context.
#[derive(Clone, Copy, Debug, Default)]
struct Callback {
    func: u64,
    flags: u32,
    context: u64,
}

// A request's phase.
const OPEN: u32 = 0;
const SENT: u32 = 1;
const RECEIVED: u32 = 2;

/// An asynchronous operation for the worker.
enum Op {
    Send { headers: Bytes, body: Bytes, optional: u64 },
    Receive,
    Available,
    Read { buf: u64, len: u32 },
}

/// A request's worker thread (D750 item 9).
#[derive(Default)]
struct Worker {
    /// Its thread handle, 0 before the first asynchronous call.
    thread: u64,
    tid: u32,
    /// Auto-reset: work is pending or the handle is closing.
    wake: u64,
    pending: Option<Op>,
}

/// One `HINTERNET`. It lives in [`HANDLES`] and is reached only under the
/// table's lock, for short steps: no callback and no host call runs with
/// the lock held.
struct Inet {
    kind: Kind,
    asynchronous: bool,
    /// The host object: the session's id (sessions and connects) or the
    /// request's.
    host: u64,
    cb: Callback,
    /// A connect's server name (UTF-8) and port.
    server: Bytes,
    port: u16,
    // A request's state.
    phase: u32,
    /// An asynchronous operation is accepted and its completion not yet
    /// delivered.
    busy: bool,
    /// `WinHttpCloseHandle` was called: the handle is no longer live.
    closing: bool,
    /// `HANDLE_CLOSING` was delivered: no callback follows (Learn).
    ended: bool,
    worker: Worker,
    /// `MinwineHttp`'s `HEADERS` answer after the response arrived.
    headers: Option<Bytes>,
}

impl Inet {
    fn new(kind: Kind, asynchronous: bool, host: u64, cb: Callback) -> Inet {
        Inet {
            kind,
            asynchronous,
            host,
            cb,
            server: bytes(),
            port: 0,
            phase: OPEN,
            busy: false,
            closing: false,
            ended: false,
            worker: Worker::default(),
            headers: None,
        }
    }
}

impl Drop for Inet {
    fn drop(&mut self) {
        for h in [self.worker.wake, self.worker.thread] {
            if h != 0 {
                k::NtClose(h);
            }
        }
    }
}

static HANDLES: Table<Box<Inet, ProcessHeap>, 512> = Table::new();

/// `f` on the object behind `h`, closing or not.
fn with_any<R>(h: u64, f: impl FnOnce(&mut Inet) -> R) -> Option<R> {
    HANDLES.with(h, |o| f(o))
}

/// `f` on the live object behind `h`, else `ERROR_INVALID_HANDLE`.
fn with<R>(h: u64, f: impl FnOnce(&mut Inet) -> R) -> Result<R, u32> {
    HANDLES.with(h, |o| if o.closing { None } else { Some(f(o)) }).flatten().ok_or(ERROR_INVALID_HANDLE)
}

/// As [`with`], of kind `kind`, else `ERROR_WINHTTP_INCORRECT_HANDLE_TYPE`.
fn with_kind<R>(h: u64, kind: Kind, f: impl FnOnce(&mut Inet) -> R) -> Result<R, u32> {
    with(h, |o| if o.kind == kind { Ok(f(o)) } else { Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE) })?
}

/// Set the last error; FALSE.
fn fail(e: u32) -> u32 {
    ptr::set_last_error(e);
    0
}

/// NULL with the last error set.
fn fail_null(e: u32) -> u64 {
    ptr::set_last_error(e);
    0
}

/// One `MinwineHttp` call: its outcome and what followed it, or the error
/// of a status. The output buffer grows to the size the host asks for.
pub(crate) fn call(object: u64, operation: u32, input: &[u8], out_hint: usize) -> Result<(Outcome, Bytes), u32> {
    let mut cap = out_hint.max(Outcome::SIZE);
    loop {
        let mut out = bytes();
        if out.try_reserve_exact(cap).is_err() {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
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
            return Err(ERROR_WINHTTP_INTERNAL_ERROR);
        }
        let o = Outcome::read_from(&out).ok_or(ERROR_WINHTTP_INTERNAL_ERROR)?;
        let end = (ret as usize).clamp(Outcome::SIZE, cap);
        let mut rest = bytes();
        if rest.try_reserve_exact(end - Outcome::SIZE).is_err() {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        rest.extend_from_slice(&out[Outcome::SIZE..end]);
        return Ok((o, rest));
    }
}

/// [`call`]'s outcome, an error status folded into it.
fn outcome(object: u64, operation: u32, input: &[u8]) -> Outcome {
    match call(object, operation, input, Outcome::SIZE) {
        Ok((o, _)) => o,
        Err(e) => Outcome::error(e),
    }
}

/// A NUL-terminated UTF-16 string at `p` as UTF-8 (replacement characters
/// for unpaired surrogates); `n` units, or up to the NUL when `None`.
pub(crate) fn utf8(p: u64, n: Option<usize>) -> Result<Bytes, u32> {
    let n = n.unwrap_or_else(|| ptr::wcslen(p));
    let units = (0..n).map(|i| GuestPtr::<u16>::new(p).add(i).read());
    let mut out = bytes();
    for c in char::decode_utf16(units) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        let mut b = [0u8; 4];
        let s = c.encode_utf8(&mut b);
        if out.try_reserve(s.len()).is_err() {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        out.extend_from_slice(s.as_bytes());
    }
    Ok(out)
}

/// UTF-8 as UTF-16 units.
pub(crate) fn utf16(s: &[u8]) -> Vec<u16, ProcessHeap> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.extend(core::str::from_utf8(s).unwrap_or("").encode_utf16());
    v
}

/// A record's bytes, for the strings that follow it.
fn record<T: Plain>(r: &T) -> Result<Bytes, u32> {
    let mut v = bytes();
    v.try_reserve(T::SIZE + 256).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    v.resize(T::SIZE, 0);
    r.write_to(&mut v);
    Ok(v)
}

/// Append a length-prefixed field's bytes to a request record.
fn push(dst: &mut Bytes, s: &[u8]) -> Result<u32, u32> {
    dst.try_reserve(s.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    dst.extend_from_slice(s);
    Ok(s.len() as u32)
}

/// Run `h`'s status callback for `st`, if it has one that asks for it and
/// the handle has not ended. The table's lock is not held during the call.
fn notify(h: u64, st: u32, info: u64, len: u32) {
    let Some(cb) = with_any(h, |o| (!o.ended).then_some(o.cb)).flatten() else { return };
    if cb.func == 0 || cb.func == INVALID_STATUS_CALLBACK || cb.flags & st == 0 {
        return;
    }
    ptr::call5(cb.func, h, cb.context, u64::from(st), info, u64::from(len));
}

/// `HANDLE_CREATED` and `HANDLE_CLOSING` need a non-NULL context too
/// (D750 item 9).
fn notify_handle(h: u64, st: u32) {
    if with_any(h, |o| o.cb.context).unwrap_or(0) == 0 {
        return;
    }
    let mut hv = h;
    notify(h, st, addr_of(&mut hv), 8);
}

/// `REQUEST_ERROR` with a `WINHTTP_ASYNC_RESULT { DWORD_PTR dwResult;
/// DWORD dwError; }` (16 bytes).
fn notify_error(h: u64, api: u64, error: u32) {
    let mut r = [api, u64::from(error)];
    notify(h, status::REQUEST_ERROR, addr_of(&mut r), 16);
}

fn notify_secure(h: u64, flags: u32) {
    if flags != 0 {
        let mut f = flags;
        notify(h, status::SECURE_FAILURE, addr_of(&mut f), 4);
    }
}

/// One `REDIRECT` per redirect the response followed, with its URL.
fn notify_redirects(h: u64) {
    let list = with_any(h, |o| {
        o.headers.as_ref().and_then(|b| query::redirects(b)).map(|r| {
            let mut v = bytes();
            v.extend_from_slice(r);
            v
        })
    });
    let Some(Some(list)) = list else { return };
    for url in list.split(|&b| b == b'\n').filter(|u| !u.is_empty()) {
        let mut w = utf16(url);
        let n = w.len() as u32;
        w.push(0);
        notify(h, status::REDIRECT, w.as_mut_ptr() as u64, n);
    }
}

// The operations, run on the calling thread (synchronous mode) or on the
// worker (asynchronous mode). `host` is the request's host id.

fn op_send(h: u64, host: u64, headers: &[u8], body: &[u8], total: u32) -> Outcome {
    let mut input = bytes();
    let hdr = nh::SendHeader { headers_len: headers.len() as u32, total };
    let mut rec = [0u8; 8];
    hdr.write_to(&mut rec);
    if input.try_reserve(8 + headers.len() + body.len()).is_err() {
        return Outcome::error(ERROR_NOT_ENOUGH_MEMORY);
    }
    input.extend_from_slice(&rec);
    input.extend_from_slice(headers);
    input.extend_from_slice(body);
    let r = outcome(host, op::SEND, &input);
    if r.error == 0 {
        with_any(h, |o| o.phase = SENT);
    }
    r
}

fn op_receive(h: u64, host: u64) -> Outcome {
    let r = outcome(host, op::RECEIVE, &[]);
    if r.error != 0 {
        return r;
    }
    match call(host, op::HEADERS, &[], 4096) {
        Ok((hd, rest)) if hd.error == 0 => {
            with_any(h, |o| {
                o.headers = Some(rest);
                o.phase = RECEIVED;
            });
            r
        }
        Ok((hd, _)) => hd,
        Err(e) => Outcome::error(e),
    }
}

/// At most one gate transfer per call; the rest stays for the next read.
fn op_read(host: u64, buf: u64, len: u32) -> Outcome {
    let max = len.min(nh::MAX_TRANSFER - Outcome::SIZE as u32);
    match call(host, op::READ, &max.to_le_bytes(), Outcome::SIZE + max as usize) {
        Ok((r, data)) => {
            if r.error == 0 && !data.is_empty() {
                ptr::write_bytes(GuestPtr::new(buf), &data);
            }
            Outcome { value: data.len() as u32, ..r }
        }
        Err(e) => Outcome::error(e),
    }
}

/// What the worker does next.
enum Next {
    Run(u64, Op),
    Wait(u64),
    Exit,
}

/// The worker thread's body (`param` is the request handle): run each
/// pending operation, then its callbacks, until the handle closes (D750
/// item 9).
extern "system" fn worker(h: u64) -> u32 {
    loop {
        let next = with_any(h, |o| match o.worker.pending.take() {
            Some(op) => Next::Run(o.host, op),
            None if o.closing => Next::Exit,
            None => Next::Wait(o.worker.wake),
        });
        match next {
            Some(Next::Run(host, op)) => run(h, host, op),
            Some(Next::Wait(wake)) => {
                k::NtWaitForSingleObject(wake, 0, 0);
            }
            Some(Next::Exit) => {
                // Closed from inside one of this thread's callbacks: the
                // handle is this thread's to free.
                if with_any(h, |o| o.ended).unwrap_or(false) {
                    drop(HANDLES.remove(h));
                }
                return 0;
            }
            None => return 0,
        }
    }
}

fn idle(h: u64) {
    with_any(h, |o| o.busy = false);
}

/// One asynchronous operation and its callbacks. `busy` is cleared before
/// the completion callback, so the callback may start the next operation.
fn run(h: u64, host: u64, op: Op) {
    match op {
        Op::Send { headers, body, optional } => {
            let r = op_send(h, host, &headers, &body, body.len() as u32);
            idle(h);
            if r.error == 0 {
                notify(h, status::SENDREQUEST_COMPLETE, optional, r.value);
            } else {
                notify_secure(h, r.secure);
                notify_error(h, api::SEND_REQUEST, r.error);
            }
        }
        Op::Receive => {
            let r = op_receive(h, host);
            if r.error == 0 {
                notify_redirects(h);
                idle(h);
                notify(h, status::HEADERS_AVAILABLE, 0, 0);
            } else {
                idle(h);
                notify_error(h, api::RECEIVE_RESPONSE, r.error);
            }
        }
        Op::Available => {
            let r = outcome(host, op::AVAILABLE, &[]);
            idle(h);
            if r.error == 0 {
                let mut n = r.value;
                notify(h, status::DATA_AVAILABLE, addr_of(&mut n), 4);
            } else {
                notify_error(h, api::QUERY_DATA_AVAILABLE, r.error);
            }
        }
        Op::Read { buf, len } => {
            let r = op_read(host, buf, len);
            idle(h);
            if r.error == 0 {
                notify(h, status::READ_COMPLETE, buf, r.value);
            } else {
                notify_error(h, api::READ_DATA, r.error);
            }
        }
    }
}

/// Hand `op` to `h`'s worker, starting it at the first call. `Err` when an
/// operation is already in progress or no thread could be made.
fn submit(h: u64, op: Op) -> Result<(), u32> {
    let start = with(h, |o| -> Result<bool, u32> {
        if o.busy {
            return Err(ERROR_WINHTTP_INCORRECT_HANDLE_STATE);
        }
        if o.worker.wake == 0 {
            let mut wake = 0u64;
            // A SynchronizationEvent (auto-reset).
            if k::NtCreateEvent(addr_of(&mut wake), 0x1F_0003, 0, 1, 0) != 0 {
                return Err(ERROR_NOT_ENOUGH_MEMORY);
            }
            o.worker.wake = wake;
        }
        o.busy = true;
        o.worker.pending = Some(op);
        k::NtSetEvent(o.worker.wake, 0);
        Ok(o.worker.thread == 0)
    })??;
    if start {
        let mut tid = 0u32;
        let t = k::CreateThread(0, 0, guest_common::fn_addr!(worker), h, 0, addr_of(&mut tid));
        let made = with_any(h, |o| {
            if t == 0 {
                o.worker.pending = None;
                o.busy = false;
            } else {
                o.worker.thread = t;
                o.worker.tid = tid;
            }
        });
        if t == 0 {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        if made.is_none() {
            k::NtClose(t);
        }
    }
    Ok(())
}

/// A request's host id, if it is in `phase` with no operation in progress.
fn request_in(h: u64, phase: u32) -> Result<(u64, bool), u32> {
    with_kind(h, Kind::Request, |o| {
        if o.phase != phase || o.busy {
            Err(ERROR_WINHTTP_INCORRECT_HANDLE_STATE)
        } else {
            Ok((o.host, o.asynchronous))
        }
    })?
}

/// `HINTERNET WinHttpOpen(LPCWSTR pszAgentW, DWORD dwAccessType, LPCWSTR
/// pszProxyW, LPCWSTR pszProxyBypassW, DWORD dwFlags)` (D750 items 7 and
/// 8).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpOpen(agent: u64, access: u32, proxy: u64, bypass: u64, flags: u32) -> u64 {
    open(agent, access, proxy, bypass, flags).unwrap_or_else(fail_null)
}

fn open(agent: u64, access: u32, proxy: u64, bypass: u64, flags: u32) -> Result<u64, u32> {
    if flags & !WINHTTP_FLAG_SECURE_DEFAULTS != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let mode = match access {
        ACCESS_NO_PROXY => nh::proxy::DIRECT,
        ACCESS_DEFAULT | ACCESS_AUTOMATIC => nh::proxy::ENVIRONMENT,
        ACCESS_NAMED => nh::proxy::NAMED,
        _ => return Err(ERROR_INVALID_PARAMETER),
    };
    if (mode == nh::proxy::NAMED) != (proxy != 0) || (mode != nh::proxy::NAMED && bypass != 0) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let agent = if agent == 0 { bytes() } else { utf8(agent, None)? };
    let list = if proxy == 0 { bytes() } else { utf8(proxy, None)? };
    let skip = if bypass == 0 { bytes() } else { utf8(bypass, None)? };
    if mode == nh::proxy::NAMED && list.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let hdr = nh::SessionHeader {
        proxy: mode,
        agent_len: agent.len() as u32,
        proxy_len: list.len() as u32,
        bypass_len: skip.len() as u32,
        timeouts: nh::Timeouts::DEFAULT,
    };
    let mut input = record(&hdr)?;
    for s in [&agent, &list, &skip] {
        push(&mut input, s)?;
    }
    let (r, rest) = call(0, op::OPEN_SESSION, &input, Outcome::SIZE + 8)?;
    if r.error != 0 {
        return Err(r.error);
    }
    let id = u64::read_from(&rest).ok_or(ERROR_WINHTTP_INTERNAL_ERROR)?;
    roots::add_machine_roots(id);
    insert(Inet::new(Kind::Session, flags & WINHTTP_FLAG_ASYNC != 0, id, Callback::default()), id)
}

/// Register `o`; on failure its host object `host` (if any) closes.
fn insert(o: Inet, host: u64) -> Result<u64, u32> {
    let b = Box::new_in(o, ProcessHeap::new());
    HANDLES.insert(b).map_err(|_| {
        if host != 0 {
            let _ = call(host, op::CLOSE, &[], Outcome::SIZE);
        }
        ERROR_NOT_ENOUGH_MEMORY
    })
}

/// `BOOL WinHttpCloseHandle(HINTERNET hInternet)` (D750 item 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpCloseHandle(h: u64) -> u32 {
    let me = k::GetCurrentThreadId();
    let Ok((kind, host, busy, thread, tid, wake)) = with(h, |o| {
        o.closing = true;
        (o.kind, o.host, o.busy, o.worker.thread, o.worker.tid, o.worker.wake)
    }) else {
        return fail(ERROR_INVALID_HANDLE);
    };
    if kind == Kind::Request {
        if busy {
            let _ = call(host, op::CANCEL, &[], Outcome::SIZE);
        }
        if thread != 0 && tid != me {
            // The worker finishes what it runs, callbacks included, and
            // exits before HANDLE_CLOSING, the last callback (Learn).
            k::NtSetEvent(wake, 0);
            k::NtWaitForSingleObject(thread, 0, 0);
        }
    }
    notify_handle(h, status::HANDLE_CLOSING);
    with_any(h, |o| o.ended = true);
    if kind != Kind::Connect {
        let _ = call(host, op::CLOSE, &[], Outcome::SIZE);
    }
    if kind == Kind::Request && thread != 0 && tid == me {
        // Inside one of the worker's own callbacks: the worker frees the
        // handle when it returns to its loop.
        k::NtSetEvent(wake, 0);
    } else {
        drop(HANDLES.remove(h));
    }
    1
}

/// `HINTERNET WinHttpConnect(HINTERNET hSession, LPCWSTR pswzServerName,
/// INTERNET_PORT nServerPort, DWORD dwReserved)` (D750 item 10).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpConnect(session: u64, server: u64, port: u64, reserved: u32) -> u64 {
    let r = (|| {
        let (asynchronous, host, cb) = with_kind(session, Kind::Session, |o| (o.asynchronous, o.host, o.cb))?;
        if server == 0 || reserved != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let name = utf8(server, None)?;
        if name.is_empty() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let mut o = Inet::new(Kind::Connect, asynchronous, host, cb);
        o.server = name;
        o.port = port as u16;
        let h = insert(o, 0)?;
        notify_handle(h, status::HANDLE_CREATED);
        Ok(h)
    })();
    r.unwrap_or_else(fail_null)
}

/// `HINTERNET WinHttpOpenRequest(HINTERNET hConnect, LPCWSTR pwszVerb,
/// LPCWSTR pwszObjectName, LPCWSTR pwszVersion, LPCWSTR pwszReferrer,
/// LPCWSTR *ppwszAcceptTypes, DWORD dwFlags)` (D750 items 4 and 10).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpOpenRequest(
    connect: u64,
    verb: u64,
    object: u64,
    version: u64,
    referrer: u64,
    accept: u64,
    flags: u32,
) -> u64 {
    open_request(connect, verb, object, version, referrer, accept, flags).unwrap_or_else(fail_null)
}

fn open_request(
    connect: u64,
    verb: u64,
    object: u64,
    version: u64,
    referrer: u64,
    accept: u64,
    flags: u32,
) -> Result<u64, u32> {
    let (asynchronous, session, cb, port, server) = with_kind(connect, Kind::Connect, |o| {
        let mut s = bytes();
        s.extend_from_slice(&o.server);
        (o.asynchronous, o.host, o.cb, o.port, s)
    })?;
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
    let mut verb = if verb == 0 { bytes() } else { utf8(verb, None)? };
    if verb.is_empty() {
        verb.extend_from_slice(b"GET");
    }
    let object = if object == 0 { bytes() } else { utf8(object, None)? };
    let version = if version == 0 { bytes() } else { utf8(version, None)? };
    let http10 = version.eq_ignore_ascii_case(b"HTTP/1.0");
    let referrer = if referrer == 0 { bytes() } else { utf8(referrer, None)? };
    let mut types = bytes();
    if accept != 0 {
        for i in 0..64 {
            let p = GuestPtr::<u64>::new(accept).add(i).read();
            if p == 0 {
                break;
            }
            if !types.is_empty() {
                types.extend_from_slice(b", ");
            }
            let t = utf8(p, None)?;
            types.extend_from_slice(&t);
        }
    }
    let port = match port {
        0 if secure => 443,
        0 => 80,
        p => p,
    };
    let mut rf = 0;
    for (w, n) in [
        (WINHTTP_FLAG_SECURE, request_flags::SECURE),
        (WINHTTP_FLAG_ESCAPE_PERCENT, request_flags::ESCAPE_PERCENT),
        (WINHTTP_FLAG_ESCAPE_DISABLE, request_flags::ESCAPE_DISABLE),
        (WINHTTP_FLAG_ESCAPE_DISABLE_QUERY, request_flags::ESCAPE_DISABLE_QUERY),
    ] {
        if flags & w != 0 {
            rf |= n;
        }
    }
    let hdr = nh::RequestHeader {
        flags: rf,
        port: u32::from(port),
        version: if http10 { 10 } else { 11 },
        host_len: server.len() as u32,
        verb_len: verb.len() as u32,
        object_len: object.len() as u32,
        referrer_len: referrer.len() as u32,
        accept_len: types.len() as u32,
    };
    let mut input = record(&hdr)?;
    for s in [&server, &verb, &object, &referrer, &types] {
        push(&mut input, s)?;
    }
    let (r, rest) = call(session, op::OPEN_REQUEST, &input, Outcome::SIZE + 8)?;
    if r.error != 0 {
        return Err(r.error);
    }
    let id = u64::read_from(&rest).ok_or(ERROR_WINHTTP_INTERNAL_ERROR)?;
    let h = insert(Inet::new(Kind::Request, asynchronous, id, cb), id)?;
    notify_handle(h, status::HANDLE_CREATED);
    Ok(h)
}

/// `WINHTTP_STATUS_CALLBACK WinHttpSetStatusCallback(HINTERNET hInternet,
/// WINHTTP_STATUS_CALLBACK lpfnInternetCallback, DWORD
/// dwNotificationFlags, DWORD_PTR dwReserved)` (D750 item 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpSetStatusCallback(h: u64, func: u64, flags: u32, reserved: u64) -> u64 {
    let r = with(h, |o| {
        if reserved != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let old = o.cb.func;
        o.cb.func = func;
        o.cb.flags = flags;
        Ok(old)
    });
    match r {
        Ok(Ok(old)) => old,
        Ok(Err(e)) | Err(e) => {
            ptr::set_last_error(e);
            INVALID_STATUS_CALLBACK
        }
    }
}

/// `BOOL WinHttpSetTimeouts(HINTERNET hInternet, int nResolveTimeout, int
/// nConnectTimeout, int nSendTimeout, int nReceiveTimeout)` (D750 item 6).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpSetTimeouts(h: u64, resolve: u32, connect: u32, send: u32, receive: u32) -> u32 {
    let r = (|| {
        let (kind, host) = with(h, |o| (o.kind, o.host))?;
        if kind == Kind::Connect {
            return Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);
        }
        let ms = |v: u32| -> Result<u32, u32> {
            match v as i32 {
                -1 | 0 => Ok(0),
                v if v < 0 => Err(ERROR_INVALID_PARAMETER),
                v => Ok(v as u32),
            }
        };
        let t = nh::Timeouts { resolve: ms(resolve)?, connect: ms(connect)?, send: ms(send)?, receive: ms(receive)? };
        let mut rec = [0u8; 16];
        t.write_to(&mut rec);
        let r = outcome(host, op::SET_TIMEOUTS, &rec);
        if r.error != 0 { Err(r.error) } else { Ok(1) }
    })();
    r.unwrap_or_else(fail)
}

/// `BOOL WinHttpSendRequest(HINTERNET hRequest, LPCWSTR lpszHeaders, DWORD
/// dwHeadersLength, LPVOID lpOptional, DWORD dwOptionalLength, DWORD
/// dwTotalLength, DWORD_PTR dwContext)` (D750 items 4 and 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpSendRequest(
    h: u64,
    headers: u64,
    headers_len: u32,
    optional: u64,
    optional_len: u32,
    total: u32,
    context: u64,
) -> u32 {
    send_request(h, headers, headers_len, optional, optional_len, total, context).unwrap_or_else(fail)
}

fn send_request(
    h: u64,
    headers: u64,
    headers_len: u32,
    optional: u64,
    optional_len: u32,
    total: u32,
    context: u64,
) -> Result<u32, u32> {
    let (host, asynchronous) = with_kind(h, Kind::Request, |o| {
        if o.busy || o.phase == SENT { Err(ERROR_WINHTTP_INCORRECT_HANDLE_STATE) } else { Ok((o.host, o.asynchronous)) }
    })??;
    let text = match (headers, headers_len) {
        (0, _) | (_, 0) => bytes(),
        (p, u32::MAX) => utf8(p, None)?,
        (p, n) => utf8(p, Some(n as usize))?,
    };
    let (optional, optional_len) = if optional == 0 || optional_len == 0 { (0, 0) } else { (optional, optional_len) };
    if total != 0 && total < optional_len {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if total > optional_len {
        // The rest would come by WinHttpWriteData, not exported (D750
        // item 4).
        return Err(ERROR_NOT_SUPPORTED);
    }
    let mut body = bytes();
    body.try_reserve_exact(optional_len as usize).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    body.resize(optional_len as usize, 0);
    if optional_len > 0 {
        ptr::read_bytes_into(GuestPtr::new(optional), &mut body);
    }
    with(h, |o| {
        o.cb.context = context;
        o.headers = None;
    })?;
    if asynchronous {
        submit(h, Op::Send { headers: text, body, optional })?;
        return Ok(1);
    }
    let r = op_send(h, host, &text, &body, optional_len);
    if r.error != 0 {
        notify_secure(h, r.secure);
        return Err(r.error);
    }
    Ok(1)
}

/// `BOOL WinHttpReceiveResponse(HINTERNET hRequest, LPVOID lpReserved)`
/// (D750 items 4, 5 and 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpReceiveResponse(h: u64, reserved: u64) -> u32 {
    let r = (|| {
        let (host, asynchronous) = request_in(h, SENT)?;
        if reserved != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if asynchronous {
            submit(h, Op::Receive)?;
            return Ok(1);
        }
        let r = op_receive(h, host);
        if r.error != 0 {
            return Err(r.error);
        }
        notify_redirects(h);
        Ok(1)
    })();
    r.unwrap_or_else(fail)
}

/// `BOOL WinHttpQueryDataAvailable(HINTERNET hRequest, LPDWORD
/// lpdwNumberOfBytesAvailable)` (D750 items 4 and 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpQueryDataAvailable(h: u64, available: u64) -> u32 {
    let r = (|| {
        let (host, asynchronous) = request_in(h, RECEIVED)?;
        if asynchronous {
            submit(h, Op::Available)?;
            return Ok(1);
        }
        let r = outcome(host, op::AVAILABLE, &[]);
        if r.error != 0 {
            return Err(r.error);
        }
        if available != 0 {
            ptr::write_u32(available, r.value);
        }
        Ok(1)
    })();
    r.unwrap_or_else(fail)
}

/// `BOOL WinHttpReadData(HINTERNET hRequest, LPVOID lpBuffer, DWORD
/// dwNumberOfBytesToRead, LPDWORD lpdwNumberOfBytesRead)` (D750 items 4
/// and 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpReadData(h: u64, buf: u64, len: u32, read: u64) -> u32 {
    let r = (|| {
        let (host, asynchronous) = request_in(h, RECEIVED)?;
        if buf == 0 && len != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if asynchronous {
            submit(h, Op::Read { buf, len })?;
            return Ok(1);
        }
        // Learn: set to zero before any work.
        if read != 0 {
            ptr::write_u32(read, 0);
        }
        let r = op_read(host, buf, len);
        if r.error != 0 {
            return Err(r.error);
        }
        if read != 0 {
            ptr::write_u32(read, r.value);
        }
        Ok(1)
    })();
    r.unwrap_or_else(fail)
}

/// `BOOL WinHttpQueryHeaders(HINTERNET hRequest, DWORD dwInfoLevel,
/// LPCWSTR pwszName, LPVOID lpBuffer, LPDWORD lpdwBufferLength, LPDWORD
/// lpdwIndex)` (D750 item 11).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpQueryHeaders(h: u64, level: u32, name: u64, buf: u64, len: u64, index: u64) -> u32 {
    let r = (|| {
        let block = with_kind(h, Kind::Request, |o| {
            o.headers.as_ref().map(|b| {
                let mut v = bytes();
                v.extend_from_slice(b);
                v
            })
        })?;
        let block = block.ok_or(ERROR_WINHTTP_INCORRECT_HANDLE_STATE)?;
        query::query_headers(&block, level, name, buf, len, index)
    })();
    r.unwrap_or_else(fail)
}

/// `BOOL WinHttpCrackUrl(LPCWSTR pwszUrl, DWORD dwUrlLength, DWORD
/// dwFlags, LPURL_COMPONENTS lpUrlComponents)` (D750 item 12).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpCrackUrl(url: u64, len: u32, flags: u32, uc: u64) -> u32 {
    crack::crack(url, len, flags, uc)
}
