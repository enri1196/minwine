//! Our winhttp.dll (M9 Task 46, D750): the twelve WinHTTP functions
//! OpenTTD 15.3 imports, with real HTTP and HTTPS.
//!
//! - An `HINTERNET` is the address of one of this DLL's [`Inet`] objects,
//!   checked against a table of live handles before use (D682 item 6).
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
//! - [`crack`]: `WinHttpCrackUrl`; [`query`]: `WinHttpQueryHeaders`;
//!   the `machine-roots` crate: the prefix's machine root store for TLS
//!   (shared with wininet, D835); [`options`]:
//!   `WinHttpAddRequestHeaders`, `WinHttpSetOption` and the proxy and
//!   platform queries (D835).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod crack;
mod imports;
mod options;
mod query;

use alloc::boxed::Box;
use alloc::vec::Vec;
use nt_types::{Ptr, SPtr};

use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr, addr_of};
use guest_common::sync::SpinLock;
use imports::{self as k, ProcessHeap};
use nt_types::abi::Plain;
use nt_types::http::{self as nh, Completion, Outcome, op, request_flags};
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
/// `WINHTTP_INVALID_STATUS_CALLBACK`.
const INVALID_STATUS_CALLBACK: u64 = nt_types::wide(Ptr::MAX);

/// `WINHTTP_CALLBACK_STATUS_*` (SDK).
mod status {
    pub const HANDLE_CREATED: u32 = 0x400;
    pub const HANDLE_CLOSING: u32 = 0x800;
    pub const REDIRECT: u32 = 0x4000;
    pub const SECURE_FAILURE: u32 = 0x1_0000;
    pub const HEADERS_AVAILABLE: u32 = 0x2_0000;
    pub const DATA_AVAILABLE: u32 = 0x4_0000;
    pub const READ_COMPLETE: u32 = 0x8_0000;
    pub const WRITE_COMPLETE: u32 = 0x10_0000;
    pub const REQUEST_ERROR: u32 = 0x20_0000;
    pub const SENDREQUEST_COMPLETE: u32 = 0x40_0000;
}

/// `WINHTTP_ASYNC_RESULT::dwResult` (SDK).
mod api {
    pub const RECEIVE_RESPONSE: u64 = 1;
    pub const QUERY_DATA_AVAILABLE: u64 = 2;
    pub const READ_DATA: u64 = 3;
    pub const WRITE_DATA: u64 = 4;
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

/// The most operations completing inline at once on one request (D1025,
/// minwine's choice). A `READ_COMPLETE` callback that starts the next read
/// nests a callback frame, a `WinHttpReadData` frame and a [`deliver`]
/// frame on the program's stack per level. Four levels cover the patterns
/// seen (God of War Ragnarök needs one; OpenTTD's DATA_AVAILABLE and
/// READ_COMPLETE chain takes two per chunk) while keeping that stack small
/// on any thread: past them, a ready operation goes to the callback thread
/// and the stack unwinds.
const MAX_INLINE: usize = 4;

// A request's phase.
const OPEN: u32 = 0;
const SENT: u32 = 1;
const RECEIVED: u32 = 2;

/// One `HINTERNET`. It lives in [`HANDLES`] and is reached only under the
/// table's lock, for short steps: no callback and no host call runs with
/// the lock held.
struct Inet {
    kind: Kind,
    asynchronous: bool,
    /// The host object: the session's id (sessions and connects) or the
    /// request's (0 until the host made it).
    host: u64,
    cb: Callback,
    /// A connect's server name (UTF-8) and port.
    server: Bytes,
    port: u16,
    // A request's state.
    phase: u32,
    /// An asynchronous operation is accepted and its completion not yet
    /// delivered (D750 item 9's busy rule).
    busy: bool,
    /// That operation (`nh::op`) and its pointer: `lpOptional` of a send,
    /// the buffer of a read or of a write.
    op: u32,
    arg: u64,
    /// An asynchronous read's `lpdwNumberOfBytesRead`, written when it
    /// completes (D1017).
    read_out: u64,
    /// An asynchronous write's bytes not yet given to the host (their
    /// address and length) and the bytes it wrote so far (D962).
    write_at: u64,
    write_left: u32,
    write_done: u32,
    /// Callbacks for this handle running now: on the callback thread, or
    /// inline on a calling thread (D1025).
    calling: u32,
    /// An event a closing thread waits on until the callbacks of other
    /// threads end: set at each end of one.
    waiter: u64,
    /// The threads completing an operation inline now, one entry per
    /// nested call, 0 for a free entry (D1025): at most [`MAX_INLINE`].
    inline: [u32; MAX_INLINE],
    /// One of [`Inet::calling`] is a completion the callback thread took
    /// from the queue, not one inline.
    drained: bool,
    /// `WinHttpCloseHandle` was called: the handle is no longer live.
    closing: bool,
    /// The close found an asynchronous operation in flight: its
    /// `REQUEST_ERROR` comes before `HANDLE_CLOSING`.
    cancelled: bool,
    /// The callback thread closed the handle while another thread ran a
    /// callback for it: the last callback to end finishes the close (D1059).
    deferred: bool,
    /// `HANDLE_CLOSING` was delivered: no callback follows (Learn).
    ended: bool,
    /// `MinwineHttp`'s `HEADERS` answer after the response arrived.
    headers: Option<Bytes>,
    /// The timeouts the host holds for this session or request (D835).
    timeouts: nh::Timeouts,
    /// A connect's session handle (D835).
    session: u64,
    /// A session's or a request's `nh::redirect` policy (D835).
    redirects: u32,
    /// A request's headers from `WinHttpAddRequestHeaders`: `Name: value`
    /// lines, each ended by CRLF, sent before each send's own (D835).
    added: Bytes,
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
            op: 0,
            arg: 0,
            read_out: 0,
            write_at: 0,
            write_left: 0,
            write_done: 0,
            calling: 0,
            waiter: 0,
            inline: [0; MAX_INLINE],
            drained: false,
            closing: false,
            cancelled: false,
            deferred: false,
            ended: false,
            headers: None,
            timeouts: nh::Timeouts::DEFAULT,
            session: 0,
            redirects: nh::redirect::NOT_TO_HTTP,
            added: bytes(),
        }
    }

    /// Does a thread other than `me` run a callback for this handle?
    /// `callback_tid` is the callback thread's id.
    fn called_elsewhere(&self, me: u32, callback_tid: u32) -> bool {
        let inline = self.inline.iter().filter(|&&t| t == me).count() as u32;
        self.calling > inline + u32::from(self.drained && me == callback_tid)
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
    let mut hv = nt_types::narrow(h);
    notify(h, st, addr_of(&mut hv), size_of::<Ptr>() as u32);
}

/// `REQUEST_ERROR` with a `WINHTTP_ASYNC_RESULT { DWORD_PTR dwResult;
/// DWORD dwError; }` (16 bytes).
fn notify_error(h: u64, api: u64, error: u32) {
    let mut r = [nt_types::narrow(api), nt_types::narrow(u64::from(error))];
    notify(h, status::REQUEST_ERROR, addr_of(&mut r), size_of_val(&r) as u32);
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

// A synchronous request's operations, on the calling thread: each waits
// for its completion inside its `MinwineHttp` call (D751 item 4). `host` is
// the request's host id.

/// `SEND`'s input: the record, the extra headers, the body.
fn send_input(headers: &[u8], body: &[u8], total: u32) -> Result<Bytes, u32> {
    let mut input = bytes();
    let hdr = nh::SendHeader { headers_len: headers.len() as u32, total };
    let mut rec = [0u8; 8];
    hdr.write_to(&mut rec);
    input.try_reserve(8 + headers.len() + body.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    input.extend_from_slice(&rec);
    input.extend_from_slice(headers);
    input.extend_from_slice(body);
    Ok(input)
}

fn op_send(h: u64, host: u64, headers: &[u8], body: &[u8], total: u32) -> Outcome {
    let input = match send_input(headers, body, total) {
        Ok(i) => i,
        Err(e) => return Outcome::error(e),
    };
    let r = outcome(host, op::SEND, &input);
    if r.error == 0 {
        with_any(h, |o| o.phase = SENT);
    }
    r
}

/// A `RECEIVE` answers the headers too, unless they did not fit.
fn op_receive(h: u64, host: u64) -> Outcome {
    let (r, rest) = match call(host, op::RECEIVE, &[], 0x1_0000) {
        Ok(v) => v,
        Err(e) => return Outcome::error(e),
    };
    if r.error != 0 {
        return r;
    }
    let rest = if rest.is_empty() {
        match call(host, op::HEADERS, &[], 4096) {
            Ok((hd, rest)) if hd.error == 0 => rest,
            Ok((hd, _)) => return hd,
            Err(e) => return Outcome::error(e),
        }
    } else {
        rest
    };
    with_any(h, |o| {
        o.headers = Some(rest);
        o.phase = RECEIVED;
    });
    r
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

// Asynchronous requests (D751 items 2 and 3).

/// The process's completion queue event and callback thread.
struct Callbacks {
    event: u64,
    thread: u64,
    tid: u32,
}

static CALLBACKS: SpinLock<Callbacks> = SpinLock::new(Callbacks { event: 0, thread: 0, tid: 0 });

/// The callback thread's id, 0 before it exists.
fn callback_tid() -> u32 {
    CALLBACKS.with(|c| c.tid)
}

/// Make the queue's event and the callback thread, once per process, at
/// the first asynchronous operation (D751 item 3).
fn start_callbacks() -> Result<(), u32> {
    CALLBACKS.with(|c| {
        if c.thread != 0 {
            return Ok(());
        }
        if c.event == 0 {
            let mut ev = 0u64;
            // A SynchronizationEvent (auto-reset).
            if k::NtCreateEvent(addr_of(&mut ev), 0x1F_0003, 0, 1, 0) != 0 {
                return Err(ERROR_NOT_ENOUGH_MEMORY);
            }
            match call(0, op::QUEUE, &ev.to_le_bytes(), Outcome::SIZE) {
                Ok((r, _)) if r.error == 0 => c.event = ev,
                Ok((r, _)) => {
                    k::NtClose(ev);
                    return Err(r.error);
                }
                Err(e) => {
                    k::NtClose(ev);
                    return Err(e);
                }
            }
        }
        let mut tid = 0u32;
        let t = k::CreateThread(0, 0, guest_common::fn_addr!(callback_thread), c.event, 0, addr_of(&mut tid));
        if t == 0 {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        c.thread = t;
        c.tid = tid;
        Ok(())
    })
}

/// The callback thread (`param` is the queue's event): wait, then drain
/// and deliver until the queue is empty, for the process's lifetime.
extern "system" fn callback_thread(event: SPtr) -> u32 {
    let event = nt_types::wide_s(event);
    let mut wait_ms = 0u32;
    loop {
        if wait_ms == 0 {
            k::NtWaitForSingleObject(event, 0, 0);
        } else {
            // Relative, in 100 ns units.
            let mut t = -(i64::from(wait_ms) * 10_000);
            k::NtWaitForSingleObject(event, 0, addr_of(&mut t));
        }
        loop {
            match call(0, op::DRAIN, &[], 0x1_0000) {
                Ok((o, rest)) => {
                    let Some(c) = Completion::read_from(&rest) else {
                        wait_ms = 10;
                        break;
                    };
                    if c.operation == 0 {
                        wait_ms = c.wait_ms;
                        break;
                    }
                    let mut data = bytes();
                    if data.try_reserve_exact(rest.len() - Completion::SIZE).is_ok() {
                        data.extend_from_slice(&rest[Completion::SIZE..]);
                    }
                    deliver(o, c, data, true);
                }
                Err(_) => {
                    // Out of memory: try again shortly.
                    wait_ms = 10;
                    break;
                }
            }
        }
    }
}

/// The `WINHTTP_ASYNC_RESULT::dwResult` of an operation.
fn api_of(operation: u32) -> u64 {
    match operation {
        op::SEND => api::SEND_REQUEST,
        op::RECEIVE => api::RECEIVE_RESPONSE,
        op::AVAILABLE => api::QUERY_DATA_AVAILABLE,
        op::WRITE => api::WRITE_DATA,
        _ => api::READ_DATA,
    }
}

/// One completion's callbacks, in D750 item 9's order, if its handle is
/// still that request, not closing, with the operation in flight. The busy
/// flag is cleared before the callbacks, so they may start the next
/// operation (as OpenTTD does). `drained`: the callback thread took it from
/// the queue; else it completes inline on the calling thread (D1025).
fn deliver(o: Outcome, c: Completion, data: Bytes, drained: bool) {
    let h = c.tag;
    let mut data = Some(data);
    // An asynchronous write's next piece goes to the host before any
    // callback: one WRITE_COMPLETE for the whole buffer (D962).
    if c.operation == op::WRITE && o.error == 0 && write_on(h, c.id, o.value) {
        return;
    }
    let claimed = with_any(h, |x| {
        if x.kind != Kind::Request || x.host != c.id || x.closing || !x.busy {
            return None;
        }
        x.busy = false;
        x.calling += 1;
        x.drained |= drained;
        if c.operation == op::WRITE && o.error != 0 {
            x.write_left = 0;
            x.write_done = 0;
        }
        if o.error == 0 {
            match c.operation {
                op::SEND => x.phase = SENT,
                op::RECEIVE => {
                    x.headers = data.take();
                    x.phase = RECEIVED;
                }
                _ => {}
            }
        }
        Some(x.arg)
    })
    .flatten();
    let Some(arg) = claimed else { return };
    if o.error != 0 {
        if c.operation == op::SEND {
            notify_secure(h, o.secure);
        }
        notify_error(h, api_of(c.operation), o.error);
    } else {
        match c.operation {
            op::SEND => notify(h, status::SENDREQUEST_COMPLETE, arg, o.value),
            op::RECEIVE => {
                notify_redirects(h);
                notify(h, status::HEADERS_AVAILABLE, 0, 0);
            }
            op::AVAILABLE => {
                let mut n = o.value;
                if arg != 0 {
                    ptr::write_u32(arg, n);
                }
                notify(h, status::DATA_AVAILABLE, addr_of(&mut n), 4);
            }
            op::WRITE => {
                // Learn: a pointer to the DWORD of bytes written.
                let mut n = with_any(h, |x| core::mem::take(&mut x.write_done)).unwrap_or(o.value);
                notify(h, status::WRITE_COMPLETE, addr_of(&mut n), 4);
            }
            _ => {
                let got = data.as_ref().map_or(0, |d| d.len());
                if let Some(d) = &data
                    && !d.is_empty()
                {
                    ptr::write_bytes(GuestPtr::new(arg), d);
                }
                if let Some(out) = with_any(h, |x| core::mem::take(&mut x.read_out)).filter(|&p| p != 0) {
                    ptr::write_u32(out, got as u32);
                }
                notify(h, status::READ_COMPLETE, arg, got as u32);
            }
        }
    }
    end_call(h, c.id, drained);
}

/// One callback for the request `id` behind `h` ended, unless it closed the
/// request itself (`h` may be another object's by now). A closing thread
/// re-checks what it waits for; a close left to the last callback (D1059)
/// finishes here.
fn end_call(h: u64, id: u64, drained: bool) {
    let last = with_any(h, |x| {
        if x.host != id {
            return false;
        }
        x.calling -= 1;
        if drained {
            x.drained = false;
        }
        if x.waiter != 0 {
            k::NtSetEvent(x.waiter, 0);
        }
        // Nothing starts a callback on a closing handle: 0 comes once.
        x.deferred && x.calling == 0
    });
    if last == Some(true) {
        finish_close(h);
    }
}

/// Start an asynchronous QueryDataAvailable or ReadData (D1025): the host
/// polls it once, and when its answer is ready then, its completion runs
/// here, on the calling thread, before the call returns: the count to the
/// caller's pointer and the callback, as [`deliver`] runs them on the
/// callback thread. Otherwise it completes there later (D751). The calling
/// thread never waits. Past [`MAX_INLINE`] nested completions on the
/// handle, the host is not asked to answer at once (an output too short for
/// a completion), so a ready operation goes to the callback thread.
/// `out_hint` is the output a completion needs.
fn submit_inline(h: u64, operation: u32, input: &[u8], arg: u64, out_hint: usize) -> Result<(), u32> {
    let me = k::GetCurrentThreadId();
    let frame = with(h, |o| {
        let i = o.inline.iter().position(|&t| t == 0)?;
        o.inline[i] = me;
        Some(i)
    })?;
    let hint = if frame.is_some() { out_hint } else { Outcome::SIZE };
    let r = match start(h, operation, input, arg, hint) {
        Ok(Some((o, c, data))) => {
            deliver(o, c, data, false);
            Ok(())
        }
        Ok(None) => Ok(()),
        Err(e) => Err(e),
    };
    if let Some(i) = frame {
        with_any(h, |o| {
            if o.inline[i] == me {
                o.inline[i] = 0;
            }
        });
    }
    r
}

/// After an asynchronous write's piece of `n` bytes: give the host the
/// next piece, if any. True when one went (its completion follows) or the
/// handle is no longer that request's; false when the write is done or
/// the host refused the piece at once, the completion then delivered as
/// the write's (its error, if refused: [`deliver`] reads `write_left`).
fn write_on(h: u64, id: u64, n: u32) -> bool {
    let next = with_any(h, |x| {
        if x.kind != Kind::Request || x.host != id || x.closing || !x.busy {
            return None;
        }
        x.write_done = x.write_done.saturating_add(n);
        if x.write_left == 0 {
            return Some(None);
        }
        let len = x.write_left.min(nh::MAX_TRANSFER);
        let at = x.write_at;
        x.write_at += u64::from(len);
        x.write_left -= len;
        Some(Some((x.host, at, len)))
    })
    .flatten();
    let Some(Some((host, at, len))) = next else { return next.is_none() };
    let mut piece = bytes();
    if piece.try_reserve_exact(len as usize).is_err() {
        refused_write(h, id, ERROR_NOT_ENOUGH_MEMORY);
        return true;
    }
    piece.resize(len as usize, 0);
    ptr::read_bytes_into(GuestPtr::new(at), &mut piece);
    let e = match call(host, op::WRITE, &piece, Outcome::SIZE) {
        Ok((r, _)) if r.error == 0 => return true,
        Ok((r, _)) => r.error,
        Err(e) => e,
    };
    refused_write(h, id, e);
    true
}

/// The host refused an asynchronous write's later piece: the write ends
/// with that error. On the callback thread, for a completion it drained.
fn refused_write(h: u64, id: u64, e: u32) {
    let live = with_any(h, |x| {
        if x.host != id {
            return false;
        }
        x.write_left = 0;
        x.write_done = 0;
        let live = x.busy && !x.closing;
        x.busy = false;
        if live {
            x.calling += 1;
            x.drained = true;
        }
        live
    });
    if live == Some(true) {
        notify_error(h, api::WRITE_DATA, e);
        end_call(h, id, true);
    }
}

/// Start an asynchronous operation on `h`: accepted (a completion
/// follows), or the error of a call the host refused at once.
fn submit(h: u64, operation: u32, input: &[u8], arg: u64) -> Result<(), u32> {
    start(h, operation, input, arg, Outcome::SIZE).map(|_| ())
}

/// [`submit`] with an output of `out_hint` bytes: room for the host to
/// answer an `AVAILABLE` or `READ` at once (D1025). `Some` is that answer,
/// as `DRAIN` gives a completion; its outcome may be the operation's error.
fn start(
    h: u64,
    operation: u32,
    input: &[u8],
    arg: u64,
    out_hint: usize,
) -> Result<Option<(Outcome, Completion, Bytes)>, u32> {
    start_callbacks()?;
    let host = with(h, |o| {
        if o.busy {
            return Err(ERROR_WINHTTP_INCORRECT_HANDLE_STATE);
        }
        o.busy = true;
        o.op = operation;
        o.arg = arg;
        Ok(o.host)
    })??;
    let r = match call(host, operation, input, out_hint) {
        Ok((r, rest)) => match Completion::read_from(&rest).filter(|c| c.operation != 0) {
            Some(c) => {
                let mut data = bytes();
                if data.try_reserve_exact(rest.len() - Completion::SIZE).is_ok() {
                    data.extend_from_slice(&rest[Completion::SIZE..]);
                }
                return Ok(Some((r, c, data)));
            }
            None if r.error == 0 => return Ok(None),
            None => r.error,
        },
        Err(e) => e,
    };
    with_any(h, |o| o.busy = false);
    Err(r)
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
pub extern "system" fn WinHttpOpen(agent: Ptr, access: u32, proxy: Ptr, bypass: Ptr, flags: u32) -> u64 {
    let agent = nt_types::wide(agent);
    let proxy = nt_types::wide(proxy);
    let bypass = nt_types::wide(bypass);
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
    // The prefix's machine roots for TLS (D750 item 7).
    machine_roots::for_each_server_root(|cert| {
        let _ = call(id, op::ADD_ROOT, cert, Outcome::SIZE);
    });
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

/// `BOOL WinHttpCloseHandle(HINTERNET hInternet)` (D750 item 9, D751
/// item 5, D1059).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpCloseHandle(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let me = k::GetCurrentThreadId();
    let callbacks = callback_tid();
    let Ok((kind, host)) = with(h, |o| {
        o.closing = true;
        o.cancelled = o.asynchronous && o.busy;
        (o.kind, o.host)
    }) else {
        return fail(ERROR_INVALID_HANDLE);
    };
    if kind == Kind::Request {
        // The request's future goes, with its connection; a completion
        // still queued for it is discarded.
        let _ = call(host, op::CLOSE, &[], Outcome::SIZE);
        if me == callbacks {
            // Another thread is inside an inline callback for the handle
            // (D1025). Waiting for it here would stop every other request's
            // callbacks, and for good if it needs what this callback holds:
            // the last callback to end finishes the close (D1059).
            let deferred = with_any(h, |o| {
                o.deferred = o.called_elsewhere(me, callbacks);
                o.deferred
            });
            if deferred == Some(true) {
                return 1;
            }
        } else {
            wait_for_callbacks(h, me, callbacks);
        }
    }
    finish_close(h);
    1
}

/// Wait until no other thread runs a callback for `h`: it returns before
/// `HANDLE_CLOSING`, the last callback (Learn). This thread's own inline
/// callbacks (D1025), which the close runs inside, are not waited for.
fn wait_for_callbacks(h: u64, me: u32, callbacks: u32) {
    if with_any(h, |o| o.called_elsewhere(me, callbacks)) != Some(true) {
        return;
    }
    let mut ev = 0u64;
    // A SynchronizationEvent (auto-reset): set at each callback's end.
    if k::NtCreateEvent(addr_of(&mut ev), 0x1F_0003, 0, 1, 0) != 0 {
        return;
    }
    loop {
        let wait = with_any(h, |o| {
            let w = o.called_elsewhere(me, callbacks);
            o.waiter = if w { ev } else { 0 };
            w
        });
        if wait != Some(true) {
            break;
        }
        k::NtWaitForSingleObject(ev, 0, 0);
    }
    k::NtClose(ev);
}

/// The end of a close, once no other thread runs a callback for `h`: the
/// cancelled operation's `REQUEST_ERROR`, `HANDLE_CLOSING`, and the handle
/// goes.
fn finish_close(h: u64) {
    let Some((kind, host, cancelled, operation)) = with_any(h, |o| (o.kind, o.host, o.cancelled, o.op)) else { return };
    if cancelled {
        notify_error(h, api_of(operation), ERROR_WINHTTP_OPERATION_CANCELLED);
    }
    notify_handle(h, status::HANDLE_CLOSING);
    with_any(h, |o| o.ended = true);
    if kind == Kind::Session {
        let _ = call(host, op::CLOSE, &[], Outcome::SIZE);
    }
    drop(HANDLES.remove(h));
}

/// `HINTERNET WinHttpConnect(HINTERNET hSession, LPCWSTR pswzServerName,
/// INTERNET_PORT nServerPort, DWORD dwReserved)` (D750 item 10).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpConnect(session: Ptr, server: Ptr, port: Ptr, reserved: u32) -> u64 {
    let session = nt_types::wide(session);
    let server = nt_types::wide(server);
    let port = nt_types::wide(port);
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
        o.session = session;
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
    connect: Ptr,
    verb: Ptr,
    object: Ptr,
    version: Ptr,
    referrer: Ptr,
    accept: Ptr,
    flags: u32,
) -> u64 {
    let connect = nt_types::wide(connect);
    let verb = nt_types::wide(verb);
    let object = nt_types::wide(object);
    let version = nt_types::wide(version);
    let referrer = nt_types::wide(referrer);
    let accept = nt_types::wide(accept);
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
    let (asynchronous, session, cb, port, server, parent) = with_kind(connect, Kind::Connect, |o| {
        let mut s = bytes();
        s.extend_from_slice(&o.server);
        (o.asynchronous, o.host, o.cb, o.port, s, o.session)
    })?;
    // The session's timeouts (the host copies them into the request) and
    // redirect policy (D835).
    let (timeouts, redirects) =
        with_any(parent, |o| (o.timeouts, o.redirects)).unwrap_or((nh::Timeouts::DEFAULT, nh::redirect::NOT_TO_HTTP));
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
            let p = ptr::load_ptr(accept + (i * size_of::<Ptr>()) as u64);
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
    if asynchronous {
        rf |= request_flags::ASYNC;
    }
    // The handle first: the host tags the request's completions with it.
    let h = insert(Inet::new(Kind::Request, asynchronous, 0, cb), 0)?;
    let hdr = nh::RequestHeader {
        flags: rf,
        port: u32::from(port),
        version: if http10 { 10 } else { 11 },
        host_len: server.len() as u32,
        verb_len: verb.len() as u32,
        object_len: object.len() as u32,
        referrer_len: referrer.len() as u32,
        accept_len: types.len() as u32,
        tag: h,
    };
    let made = (|| {
        let mut input = record(&hdr)?;
        for s in [&server, &verb, &object, &referrer, &types] {
            push(&mut input, s)?;
        }
        let (r, rest) = call(session, op::OPEN_REQUEST, &input, Outcome::SIZE + 8)?;
        if r.error != 0 {
            return Err(r.error);
        }
        u64::read_from(&rest).ok_or(ERROR_WINHTTP_INTERNAL_ERROR)
    })();
    let made = made.and_then(|id| {
        if redirects != nh::redirect::NOT_TO_HTTP {
            let r = outcome(id, op::SET_REDIRECTS, &redirects.to_le_bytes());
            if r.error != 0 {
                let _ = call(id, op::CLOSE, &[], Outcome::SIZE);
                return Err(r.error);
            }
        }
        Ok(id)
    });
    match made {
        Ok(id) => {
            with_any(h, |o| {
                o.host = id;
                o.timeouts = timeouts;
                o.redirects = redirects;
            });
        }
        Err(e) => {
            drop(HANDLES.remove(h));
            return Err(e);
        }
    }
    notify_handle(h, status::HANDLE_CREATED);
    Ok(h)
}

/// `WINHTTP_STATUS_CALLBACK WinHttpSetStatusCallback(HINTERNET hInternet,
/// WINHTTP_STATUS_CALLBACK lpfnInternetCallback, DWORD
/// dwNotificationFlags, DWORD_PTR dwReserved)` (D750 item 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpSetStatusCallback(h: SPtr, func: Ptr, flags: u32, reserved: Ptr) -> u64 {
    let h = nt_types::wide_s(h);
    let func = nt_types::wide(func);
    let reserved = nt_types::wide(reserved);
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
pub extern "system" fn WinHttpSetTimeouts(h: SPtr, resolve: u32, connect: u32, send: u32, receive: u32) -> u32 {
    let h = nt_types::wide_s(h);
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
        if r.error != 0 {
            return Err(r.error);
        }
        with_any(h, |o| o.timeouts = t);
        Ok(1)
    })();
    r.unwrap_or_else(fail)
}

/// `BOOL WinHttpSendRequest(HINTERNET hRequest, LPCWSTR lpszHeaders, DWORD
/// dwHeadersLength, LPVOID lpOptional, DWORD dwOptionalLength, DWORD
/// dwTotalLength, DWORD_PTR dwContext)` (D750 items 4 and 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpSendRequest(
    h: SPtr,
    headers: Ptr,
    headers_len: u32,
    optional: Ptr,
    optional_len: u32,
    total: u32,
    context: Ptr,
) -> u32 {
    let h = nt_types::wide_s(h);
    let headers = nt_types::wide(headers);
    let optional = nt_types::wide(optional);
    let context = nt_types::wide(context);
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
    let (host, asynchronous, mut text) = with_kind(h, Kind::Request, |o| {
        if o.busy || o.phase == SENT {
            return Err(ERROR_WINHTTP_INCORRECT_HANDLE_STATE);
        }
        // The headers WinHttpAddRequestHeaders added come first (D835).
        let mut added = bytes();
        added.try_reserve(o.added.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        added.extend_from_slice(&o.added);
        Ok((o.host, o.asynchronous, added))
    })??;
    let own = match (headers, headers_len) {
        (0, _) | (_, 0) => bytes(),
        (p, u32::MAX) => utf8(p, None)?,
        (p, n) => utf8(p, Some(n as usize))?,
    };
    push(&mut text, &own)?;
    let (optional, optional_len) = if optional == 0 || optional_len == 0 { (0, 0) } else { (optional, optional_len) };
    if total != 0 && total < optional_len {
        return Err(ERROR_INVALID_PARAMETER);
    }
    // Learn: dwTotalLength past the optional data leaves the rest to
    // WinHttpWriteData (D962); 0 means the optional data is all.
    let total = total.max(optional_len);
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
        let input = send_input(&text, &body, total)?;
        submit(h, op::SEND, &input, optional)?;
        return Ok(1);
    }
    let r = op_send(h, host, &text, &body, total);
    if r.error != 0 {
        notify_secure(h, r.secure);
        return Err(r.error);
    }
    Ok(1)
}

/// `BOOL WinHttpWriteData(HINTERNET hRequest, LPCVOID lpBuffer, DWORD
/// dwNumberOfBytesToWrite, LPDWORD lpdwNumberOfBytesWritten)` (D962): the
/// body bytes WinHttpSendRequest's `dwTotalLength` declared past its
/// optional data, after the send and before the receive.
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpWriteData(h: SPtr, buf: Ptr, len: u32, written: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let written = nt_types::wide(written);
    let r = (|| {
        let (host, asynchronous) = request_in(h, SENT)?;
        if buf == 0 && len != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let first = len.min(nh::MAX_TRANSFER);
        let piece = |at: u64, n: u32| -> Result<Bytes, u32> {
            let mut v = bytes();
            v.try_reserve_exact(n as usize).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
            v.resize(n as usize, 0);
            if n > 0 {
                ptr::read_bytes_into(GuestPtr::new(at), &mut v);
            }
            Ok(v)
        };
        if asynchronous {
            // Learn: the buffer stays valid until WRITE_COMPLETE; the rest
            // of a buffer past one transfer goes piece by piece.
            let data = piece(buf, first)?;
            with(h, |o| {
                o.write_at = buf + u64::from(first);
                o.write_left = len - first;
                o.write_done = 0;
            })?;
            if let Err(e) = submit(h, op::WRITE, &data, buf) {
                with_any(h, |o| o.write_left = 0);
                return Err(e);
            }
            return Ok(1);
        }
        // As WinHttpReadData's count: zero before any work.
        if written != 0 {
            ptr::write_u32(written, 0);
        }
        let mut done = 0u32;
        loop {
            let n = (len - done).min(nh::MAX_TRANSFER);
            let r = outcome(host, op::WRITE, &piece(buf + u64::from(done), n)?);
            if r.error != 0 {
                return Err(r.error);
            }
            done += r.value;
            if done >= len || r.value == 0 {
                break;
            }
        }
        if written != 0 {
            ptr::write_u32(written, done);
        }
        Ok(1)
    })();
    r.unwrap_or_else(fail)
}

/// `BOOL WinHttpReceiveResponse(HINTERNET hRequest, LPVOID lpReserved)`
/// (D750 items 4, 5 and 9).
#[unsafe(no_mangle)]
pub extern "system" fn WinHttpReceiveResponse(h: SPtr, reserved: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let reserved = nt_types::wide(reserved);
    let r = (|| {
        let (host, asynchronous) = request_in(h, SENT)?;
        if reserved != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if asynchronous {
            submit(h, op::RECEIVE, &[], 0)?;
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
pub extern "system" fn WinHttpQueryDataAvailable(h: SPtr, available: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let available = nt_types::wide(available);
    let r = (|| {
        let (host, asynchronous) = request_in(h, RECEIVED)?;
        if asynchronous {
            // The count also goes to `lpdwNumberOfBytesAvailable` when the
            // operation completes, before DATA_AVAILABLE (D1017; inferred
            // from Learn's warning that a non-NULL pointer here "can cause a
            // memory fault": God of War Ragnarök reads it there). One whose
            // answer is ready completes in this call (D1025).
            submit_inline(h, op::AVAILABLE, &[], available, Outcome::SIZE + Completion::SIZE)?;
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
pub extern "system" fn WinHttpReadData(h: SPtr, buf: Ptr, len: u32, read: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let read = nt_types::wide(read);
    let r = (|| {
        let (host, asynchronous) = request_in(h, RECEIVED)?;
        if buf == 0 && len != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if asynchronous {
            // The completion's bytes come through DRAIN's output.
            let max = len.min(nh::MAX_TRANSFER - (Outcome::SIZE + Completion::SIZE) as u32);
            // `lpdwNumberOfBytesRead` gets the count when the read completes,
            // before READ_COMPLETE (D1017, inferred as for
            // WinHttpQueryDataAvailable).
            if read != 0 {
                ptr::write_u32(read, 0);
            }
            with(h, |o| o.read_out = read)?;
            // One whose bytes are buffered completes in this call (D1025).
            let need = Outcome::SIZE + Completion::SIZE + max as usize;
            submit_inline(h, op::READ, &max.to_le_bytes(), buf, need)?;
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
pub extern "system" fn WinHttpQueryHeaders(h: SPtr, level: u32, name: Ptr, buf: Ptr, len: Ptr, index: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let name = nt_types::wide(name);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    let index = nt_types::wide(index);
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
pub extern "system" fn WinHttpCrackUrl(url: Ptr, len: u32, flags: u32, uc: Ptr) -> u32 {
    let url = nt_types::wide(url);
    let uc = nt_types::wide(uc);
    crack::crack(url, len, flags, uc)
}
