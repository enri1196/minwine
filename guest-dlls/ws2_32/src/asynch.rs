//! The window-message calls of Windows Sockets 1.1 (D1203):
//! `WSAAsyncSelect`, `WSAAsyncGetHostByName` and the other lookups (D1325),
//! and `WSACancelAsyncRequest`.
//!
//! `WSAAsyncSelect` is `WSAEventSelect` (D749 item 7) with one event of this
//! DLL shared by every socket: a worker thread, started by the first call,
//! waits for it, takes each selected socket's record and posts one message
//! per event. The record already gives an event once until the call that
//! enables it again, which is the documented rule for the messages too.
//! `WSAAsyncGetHostByName` runs `gethostbyname`'s lookup on a thread of its
//! own; the others do the same with theirs.

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use nt_types::{Ptr, SPtr};

use guest_common::handles::Table;
use guest_common::sync::SpinLock;
use nt_types::NtStatus;
use nt_types::abi::Plain;
use nt_types::socket::{self as ns, op};
use winsock::database;
use winsock::error::*;
use winsock::events::{self, FD_ACCEPT, FD_CLOSE, FD_CONNECT, FD_OOB, FD_READ, FD_WRITE};

use crate::imports::{self as im, ProcessHeap};
use crate::names::{self, Bytes, Entry, HostAddress};
use crate::{R, check, gate, int, ptr, started};

/// The sockets with a selection at once; one more is `WSAENOBUFS`.
const MAX_SELECTED: usize = 1024;
/// The name requests at once; one more is `WSAEWOULDBLOCK` ("cannot be
/// scheduled at this time due to resource constraints", Learn).
const MAX_REQUESTS: usize = 64;
const EVENT_ALL_ACCESS: u32 = 0x1F_0003;
/// `SynchronizationEvent` (auto reset).
const SYNCHRONIZATION_EVENT: u32 = 1;
const INFINITE: u32 = u32::MAX;
/// `GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
const PIN_FROM_ADDRESS: u32 = 1 | 4;

/// The order in which the messages of one record are posted.
const ORDER: [i32; 6] = [FD_CONNECT, FD_ACCEPT, FD_OOB, FD_READ, FD_WRITE, FD_CLOSE];

/// Where a message goes.
#[derive(Clone, Copy)]
struct Target {
    hwnd: u64,
    msg: u32,
}

static SELECTED: SpinLock<[Option<(u64, Target)>; MAX_SELECTED]> = SpinLock::new([None; MAX_SELECTED]);

/// The event the sockets' records set, or 0 before the first selection.
static EVENT: AtomicU64 = AtomicU64::new(0);
/// Whether the worker thread runs.
static WORKER: SpinLock<bool> = SpinLock::new(false);

/// user32's `IsWindow` and `PostMessageW`. ws2_32 does not import user32:
/// it is loaded by the first call that names a window, and stays.
static IS_WINDOW: AtomicU64 = AtomicU64::new(0);
static POST_MESSAGE: AtomicU64 = AtomicU64::new(0);

fn user32() -> R<()> {
    if POST_MESSAGE.load(Ordering::Acquire) != 0 {
        return Ok(());
    }
    let mut name = [0u16; 11];
    for (d, c) in name.iter_mut().zip("user32.dll".encode_utf16()) {
        *d = c;
    }
    let dll = im::LoadLibraryExW(ptr::addr_of(&mut name), 0, 0);
    if dll == 0 {
        return Err(WSAENOBUFS);
    }
    let of = |name: &[u8]| match im::GetProcAddress(dll, ptr::buf_addr(name)) {
        0 => Err(WSAENOBUFS),
        f => Ok(f),
    };
    IS_WINDOW.store(of(b"IsWindow\0")?, Ordering::Release);
    POST_MESSAGE.store(of(b"PostMessageW\0")?, Ordering::Release);
    Ok(())
}

/// `WSAEINVAL` for a window that does not exist (Learn).
fn window(hwnd: u64) -> R<()> {
    user32()?;
    if ptr::call1(IS_WINDOW.load(Ordering::Acquire), hwnd) as u32 == 0 { Err(WSAEINVAL) } else { Ok(()) }
}

/// A message with `low` and the error in its `lParam` (`WSAMAKESELECTREPLY`
/// and `WSAMAKEASYNCREPLY`). A window that is gone gets nothing.
fn post(to: Target, wparam: u64, low: u16, error: u32) {
    let lparam = u32::from(low) | error << 16;
    ptr::call4(POST_MESSAGE.load(Ordering::Acquire), to.hwnd, u64::from(to.msg), wparam, u64::from(lparam));
}

/// ws2_32 stays loaded while a thread of its own may run.
fn pin() {
    let mut module = 0u64;
    im::GetModuleHandleExW(PIN_FROM_ADDRESS, ptr::fn_addr(selector as *const ()), ptr::addr_of(&mut module));
}

/// The shared event, with the worker thread behind it.
fn event() -> R<u64> {
    let mut running = WORKER.lock();
    if !*running {
        let mut e = EVENT.load(Ordering::Acquire);
        if e == 0 {
            if !NtStatus(im::NtCreateEvent(ptr::addr_of(&mut e), EVENT_ALL_ACCESS, 0, SYNCHRONIZATION_EVENT, 0))
                .is_success()
            {
                return Err(WSAENOBUFS);
            }
            EVENT.store(e, Ordering::Release);
        }
        pin();
        let t = im::CreateThread(0, 0, ptr::fn_addr(selector as *const ()), 0, 0, 0);
        if t == 0 {
            return Err(WSAENOBUFS);
        }
        im::NtClose(t);
        *running = true;
    }
    Ok(EVENT.load(Ordering::Acquire))
}

/// The worker: each time the event is set, every selected socket's record is
/// taken and posted. A record is taken under the lock, so that a socket the
/// program closes is not looked at again; the messages are posted outside.
extern "system" fn selector(_: Ptr) -> u32 {
    let event = EVENT.load(Ordering::Acquire);
    loop {
        if im::WaitForSingleObject(event, INFINITE) != 0 {
            return 0;
        }
        for i in 0..MAX_SELECTED {
            let taken = {
                let slots = SELECTED.lock();
                slots[i].and_then(|(s, to)| take(s).map(|record| (s, to, record)))
            };
            let Some((s, to, (posted, errors))) = taken else { continue };
            for ev in ORDER {
                if posted & ev != 0 {
                    post(to, s, ev as u16, errors[ev.trailing_zeros() as usize] as u32);
                }
            }
        }
    }
}

/// The socket's recorded events and their errors, cleared; `None` when there
/// are none.
fn take(s: u64) -> Option<(i32, [i32; 10])> {
    let mut got = [0u8; ns::NETWORK_EVENTS_SIZE];
    check(gate(s, op::ENUM_EVENTS, &0u64.to_le_bytes(), ptr::buf_addr_mut(&mut got), got.len() as u32, 0)).ok()?;
    let ns::NetworkEvents { events, errors } = ns::NetworkEvents::read_from(&got)?;
    (events != 0).then(|| events::network_events_to(events, &errors))
}

/// The socket's messages end: it is being closed, or `WSAEventSelect` takes
/// its record over (Learn: each cancels the other).
pub(crate) fn forget(s: u64) {
    // No selection was ever made: the common case of a close.
    if EVENT.load(Ordering::Acquire) == 0 {
        return;
    }
    for e in SELECTED.lock().iter_mut() {
        if e.is_some_and(|(h, _)| h == s) {
            *e = None;
        }
    }
}

/// `s` posts to `to` from now on.
fn remember(s: u64, to: Target) -> R<()> {
    let mut slots = SELECTED.lock();
    let same = slots.iter().position(|e| e.is_some_and(|(h, _)| h == s));
    let at = same.or_else(|| slots.iter().position(Option::is_none)).ok_or(WSAENOBUFS)?;
    slots[at] = Some((s, to));
    Ok(())
}

/// An accepted socket has the listening one's selection (Learn). The host
/// has copied the record's mask and event; its messages start here.
pub(crate) fn accepted(listener: u64, s: u64) {
    let event = EVENT.load(Ordering::Acquire);
    if event == 0 {
        return;
    }
    let to = SELECTED.lock().iter().flatten().find(|(h, _)| *h == listener).map(|(_, to)| *to);
    if let Some(to) = to
        && remember(s, to).is_ok()
    {
        // What the host recorded before the line above.
        im::NtSetEvent(event, 0);
    }
}

fn event_select(s: u64, event: u64, mask: u32) -> R<()> {
    let input: [u8; <ns::EventSelect as Plain>::SIZE] = ns::encoded(&ns::EventSelect { event, mask });
    check(gate(s, op::EVENT_SELECT, &input, 0, 0, 0))
}

/// `int WSAAsyncSelect(SOCKET s, HWND hWnd, unsigned int wMsg, long lEvent)`
/// (D1203): the socket becomes non-blocking and its events are posted to the
/// window; `lEvent` 0 ends that, and the socket stays non-blocking.
pub extern "system" fn WSAAsyncSelect(s: SPtr, hwnd: SPtr, msg: u32, mask: i32) -> i32 {
    let s = nt_types::wide_s(s);
    let hwnd = nt_types::wide_s(hwnd);
    int(started().and_then(|()| {
        crate::sock::info(s)?;
        let m = events::mask_from(mask)?;
        if mask == 0 {
            forget(s);
            event_select(s, 0, 0)?;
            crate::sock::ioctl(s, ns::ioctl::NONBLOCK, 1)?;
            return Ok(0);
        }
        window(hwnd)?;
        let event = event()?;
        remember(s, Target { hwnd, msg })?;
        if let Err(e) = event_select(s, event, m) {
            forget(s);
            return Err(e);
        }
        Ok(0)
    }))
}

// ------------------------------------------------------------ name requests

/// A name request that has not completed: its task handle, its window and
/// the caller's buffer.
#[derive(Clone, Copy)]
struct Request {
    id: u32,
    to: Target,
    buf: u64,
    len: i32,
}

static REQUESTS: SpinLock<[Option<Request>; MAX_REQUESTS]> = SpinLock::new([None; MAX_REQUESTS]);
/// The task handles given out so far, which count from 1.
static ISSUED: AtomicU32 = AtomicU32::new(0);

/// What a request's thread starts with.
struct Job {
    id: u32,
    /// Or the error its message brings.
    question: R<Question>,
}

/// What a request asks. The two databases are in memory, so their entry is
/// found by the call and only its delivery is left to the thread.
enum Question {
    /// The addresses of a name.
    Host(Bytes),
    Address(HostAddress),
    Entry(Entry),
}

/// One lives at a time, on its request's own thread.
#[allow(clippy::large_enum_variant)]
enum Answer {
    Host(names::Host),
    Entry(Entry),
}

impl Question {
    fn answer(self) -> R<Answer> {
        match self {
            Question::Host(name) => names::lookup(&name).map(Answer::Host),
            Question::Address(a) => a.lookup().map(Answer::Host),
            Question::Entry(e) => Ok(Answer::Entry(e)),
        }
    }
}

impl Answer {
    fn size(&self) -> u64 {
        match self {
            Answer::Host(h) => h.size(),
            Answer::Entry(e) => e.size(),
        }
    }

    fn write(&self, base: u64) {
        match self {
            Answer::Host(h) => h.write(base),
            Answer::Entry(e) => e.write(base),
        }
    }
}

static JOBS: Table<Box<Job, ProcessHeap>, MAX_REQUESTS> = Table::new();

/// The request `id`, unregistered.
fn retire(id: u32) -> Option<Request> {
    REQUESTS.lock().iter_mut().find(|r| r.is_some_and(|r| r.id == id)).and_then(Option::take)
}

/// A request's thread: the lookup, the caller's buffer, the message. The
/// buffer is written under the lock, so that after a successful cancel the
/// program may free it.
extern "system" fn lookup(h: Ptr) -> u32 {
    let Some(job) = JOBS.remove(nt_types::wide(h)) else { return 0 };
    let Job { id, question } = *job;
    let found = question.and_then(Question::answer);
    let (request, size, error) = {
        let mut slots = REQUESTS.lock();
        let Some(slot) = slots.iter_mut().find(|r| r.is_some_and(|r| r.id == id)) else { return 0 };
        let Some(request) = slot.take() else { return 0 };
        match found {
            Ok(f) => {
                let size = f.size();
                if request.len < 0 || (request.len as u64) < size {
                    // The size it takes (Learn).
                    (request, size as u16, WSAENOBUFS)
                } else if request.buf == 0 {
                    (request, 0, WSAEFAULT)
                } else {
                    f.write(request.buf);
                    (request, size as u16, 0)
                }
            }
            Err(e) => (request, 0, e),
        }
    };
    post(request.to, u64::from(request.id), size, error);
    0
}

/// `HANDLE WSAAsyncGetHostByName(HWND hWnd, unsigned int wMsg, const char
/// *name, char *buf, int buflen)` (D1203): the task handle, which the
/// message's `wParam` carries, or 0 with the error set. The `hostent` and
/// what it points to are in `buf`; its size, or the size a buffer that is
/// too small should have, is the low half of `lParam`, and the error the
/// high half. A NULL window and a NULL buffer give a task handle too (native
/// run 51756426351, D1255): nobody gets the first one's message, and the
/// second one's has the error (inferred).
pub extern "system" fn WSAAsyncGetHostByName(hwnd: SPtr, msg: u32, name: Ptr, buf: Ptr, len: i32) -> u64 {
    let name = nt_types::wide(name);
    ask(hwnd, msg, buf, len, || names::queried(name).map(|n| Ok(Question::Host(n))))
}

/// `HANDLE WSAAsyncGetHostByAddr(HWND hWnd, unsigned int wMsg, const char
/// *addr, int len, int type, char *buf, int buflen)` (D1325):
/// `gethostbyaddr` as a request. Learn has the message bring the error of an
/// address that cannot be read, so this and the four calls below give a task
/// handle for any argument.
pub extern "system" fn WSAAsyncGetHostByAddr(
    hwnd: SPtr,
    msg: u32,
    addr: Ptr,
    addr_len: i32,
    ty: i32,
    buf: Ptr,
    len: i32,
) -> u64 {
    let addr = nt_types::wide(addr);
    ask(hwnd, msg, buf, len, || Ok(HostAddress::read(addr, addr_len, ty).map(Question::Address)))
}

/// A name or a protocol of a request: NULL, where one is needed, is
/// `WSAEFAULT`.
fn needed(name: u64) -> R<Bytes> {
    if name == 0 { Err(WSAEFAULT) } else { names::c_string(name) }
}

/// `HANDLE WSAAsyncGetProtoByName(HWND hWnd, unsigned int wMsg, const char
/// *name, char *buf, int buflen)` (D1325): `getprotobyname` as a request, a
/// `protoent` in `buf`.
pub extern "system" fn WSAAsyncGetProtoByName(hwnd: SPtr, msg: u32, name: Ptr, buf: Ptr, len: i32) -> u64 {
    let name = nt_types::wide(name);
    ask(hwnd, msg, buf, len, || {
        Ok(needed(name).and_then(|n| Entry::protocol(database::protocol_by_name(&n))).map(Question::Entry))
    })
}

/// `HANDLE WSAAsyncGetProtoByNumber(HWND hWnd, unsigned int wMsg, int number,
/// char *buf, int buflen)` (D1325).
pub extern "system" fn WSAAsyncGetProtoByNumber(hwnd: SPtr, msg: u32, number: i32, buf: Ptr, len: i32) -> u64 {
    ask(hwnd, msg, buf, len, || Ok(Entry::protocol(database::protocol_by_number(number)).map(Question::Entry)))
}

/// `HANDLE WSAAsyncGetServByName(HWND hWnd, unsigned int wMsg, const char
/// *name, const char *proto, char *buf, int buflen)` (D1325):
/// `getservbyname` as a request, a `servent` in `buf`; a NULL `proto` is any.
pub extern "system" fn WSAAsyncGetServByName(hwnd: SPtr, msg: u32, name: Ptr, proto: Ptr, buf: Ptr, len: i32) -> u64 {
    let (name, proto) = (nt_types::wide(name), nt_types::wide(proto));
    ask(hwnd, msg, buf, len, || {
        let found = needed(name).and_then(|n| {
            let proto = names::service_proto(proto)?;
            Entry::service(database::service_by_name(&n, proto.as_deref()))
        });
        Ok(found.map(Question::Entry))
    })
}

/// `HANDLE WSAAsyncGetServByPort(HWND hWnd, unsigned int wMsg, int port,
/// const char *proto, char *buf, int buflen)` (D1325): the port in network
/// order.
pub extern "system" fn WSAAsyncGetServByPort(hwnd: SPtr, msg: u32, port: i32, proto: Ptr, buf: Ptr, len: i32) -> u64 {
    let proto = nt_types::wide(proto);
    ask(hwnd, msg, buf, len, || {
        let found = names::service_proto(proto)
            .and_then(|p| Entry::service(database::service_by_port(u16::from_be(port as u16), p.as_deref())));
        Ok(found.map(Question::Entry))
    })
}

/// Start a request. `read` copies the caller's arguments in: its outer error
/// is this call's, its inner one the message's.
fn ask(hwnd: SPtr, msg: u32, buf: Ptr, len: i32, read: impl FnOnce() -> R<R<Question>>) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let buf = nt_types::wide(buf);
    crate::pointer(started().and_then(|()| {
        if hwnd == 0 { user32() } else { window(hwnd) }?;
        let question = read()?;
        let id = loop {
            let id = ISSUED.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
            if id != 0 {
                break id;
            }
        };
        let job = guest_common::try_box!(Job { id, question }, ProcessHeap::new()).map_err(|_| WSAENOBUFS)?;
        let request = Request { id, to: Target { hwnd, msg }, buf, len };
        *REQUESTS.lock().iter_mut().find(|r| r.is_none()).ok_or(WSAEWOULDBLOCK)? = Some(request);
        pin();
        let started =
            JOBS.insert(job).ok().map(|h| (h, im::CreateThread(0, 0, ptr::fn_addr(lookup as *const ()), h, 0, 0)));
        match started {
            Some((_, t)) if t != 0 => {
                im::NtClose(t);
                Ok(u64::from(id))
            }
            other => {
                if let Some((h, _)) = other {
                    drop(JOBS.remove(h));
                }
                retire(id);
                Err(WSAEWOULDBLOCK)
            }
        }
    }))
}

/// `int WSACancelAsyncRequest(HANDLE hAsyncTaskHandle)`: no message comes
/// and the buffer is not touched after it. `WSAEALREADY` for a request that
/// has completed or was cancelled, `WSAEINVAL` for a handle never given out
/// (Learn).
pub extern "system" fn WSACancelAsyncRequest(h: SPtr) -> i32 {
    let h = nt_types::wide_s(h);
    int(started().and_then(|()| {
        let id = u32::try_from(h).map_err(|_| WSAEINVAL)?;
        if retire(id).is_some() {
            return Ok(0);
        }
        Err(if id != 0 && id <= ISSUED.load(Ordering::Acquire) { WSAEALREADY } else { WSAEINVAL })
    }))
}
