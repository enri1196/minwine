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

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::hwnd::Hwnd;
use nt_types::Ptr;
use winsock::database;
use winsock::events::{self, FD_ACCEPT, FD_CLOSE, FD_CONNECT, FD_OOB, FD_READ, FD_WRITE};

use crate::error::*;
use crate::handle::{HModule, Handle, Socket};
use crate::imports::{self as im, ProcessHeap, RwLock};
use crate::kernel::{self, EventKind, Owned};
use crate::names::{self, Entry, HostAddress};
use crate::ptr::{self, GuestFn, GuestPtr};
use crate::sock;
use crate::started;
use crate::text::{Bytes, Place, bytes, needed, optional};
use crate::wait::{event_select, take_events};

guest_common::handle_types! {
    /// The task handle of a name request.
    HTask;
}

/// The name requests at once; one more is `WSAEWOULDBLOCK` ("cannot be
/// scheduled at this time due to resource constraints", Learn).
const MAX_REQUESTS: usize = 64;

/// The order in which the messages of one record are posted.
const ORDER: [i32; 6] = [FD_CONNECT, FD_ACCEPT, FD_OOB, FD_READ, FD_WRITE, FD_CLOSE];

/// Where a message goes.
#[derive(Clone, Copy)]
struct Target {
    hwnd: Hwnd,
    msg: u32,
}

/// user32's functions. ws2_32 does not import user32: it is loaded by the
/// first call that names a window, and stays.
#[derive(Clone, Copy)]
struct User32 {
    is_window: GuestFn<extern "system" fn(Hwnd) -> i32>,
    post_message: GuestFn<extern "system" fn(Hwnd, u32, Ptr, Ptr) -> i32>,
}

static USER32: RwLock<Option<User32>> = RwLock::new(None);

fn user32() -> R<User32> {
    if let Some(user32) = *USER32.read() {
        return Ok(user32);
    }
    let mut name = [0u16; 11];
    for (d, c) in name.iter_mut().zip("user32.dll".encode_utf16()) {
        *d = c;
    }
    let dll = im::LoadLibraryExW(ptr::start_of(&name), Handle::NULL, 0);
    if dll == HModule::NULL {
        return Err(WSAENOBUFS);
    }
    let function = |name: &[u8]| match im::GetProcAddress(dll, ptr::start_of(name)) {
        0 => Err(WSAENOBUFS),
        at => Ok(at),
    };
    let user32 = User32 {
        is_window: GuestFn::new(function(b"IsWindow\0")?),
        post_message: GuestFn::new(function(b"PostMessageW\0")?),
    };
    *USER32.write() = Some(user32);
    Ok(user32)
}

/// `WSAEINVAL` for a window that does not exist (Learn).
fn window(hwnd: Hwnd) -> R<()> {
    if user32()?.is_window.call((hwnd,)) == 0 { Err(WSAEINVAL) } else { Ok(()) }
}

impl Target {
    /// Post a message with `low` and the error in its `lParam`
    /// (`WSAMAKESELECTREPLY` and `WSAMAKEASYNCREPLY`). A window that is gone
    /// gets nothing.
    fn post(self, wparam: Ptr, low: u16, error: WsaError) {
        let lparam = u32::from(low) | error.code() << 16;
        if let Ok(user32) = user32() {
            user32.post_message.call((self.hwnd, self.msg, wparam, nt_types::narrow(u64::from(lparam))));
        }
    }
}

// --------------------------------------------------------------- selections

/// The sockets that post messages, and the event that their records set.
struct Selections {
    event: Owned,
    /// By the socket's number.
    sockets: Vec<(Socket, Target), ProcessHeap>,
}

impl Selections {
    fn find(&self, s: Socket) -> Result<usize, usize> {
        self.sockets.binary_search_by_key(&s, |(s, _)| *s)
    }

    fn target(&self, s: Socket) -> Option<Target> {
        self.find(s).ok().map(|i| self.sockets[i].1)
    }

    /// `s` posts to `to` from now on, and to nobody for `None`; what it did
    /// before.
    fn set(&mut self, s: Socket, to: Option<Target>) -> R<Option<Target>> {
        match (self.find(s), to) {
            (Ok(i), Some(to)) => Ok(Some(core::mem::replace(&mut self.sockets[i].1, to))),
            (Ok(i), None) => Ok(Some(self.sockets.remove(i).1)),
            (Err(i), Some(to)) => {
                self.sockets.try_reserve(1).map_err(|_| WSAENOBUFS)?;
                self.sockets.insert(i, (s, to));
                Ok(None)
            }
            (Err(_), None) => Ok(None),
        }
    }

    /// `s` posts to `to` once `select` has set its record up; if that fails, all
    /// stays as it was.
    fn change(&mut self, s: Socket, to: Option<Target>, select: impl FnOnce(Handle) -> R<()>) -> R<()> {
        let before = self.set(s, to)?;
        select(self.event.handle()).inspect_err(|_| {
            // There is room: an entry taken out left it, and a new one goes.
            let _ = self.set(s, before);
        })
    }
}

/// `None` before the first selection. A socket's record is set up and taken
/// under this lock, so that it always goes with the entry here, and so that
/// the number of a socket that is closed is not looked at again.
static SELECTIONS: RwLock<Option<Selections>> = RwLock::new(None);

/// Run `f` on the selections, the worker thread behind them.
fn with_selections<T>(f: impl FnOnce(&mut Selections) -> R<T>) -> R<T> {
    if SELECTIONS.read().is_none() {
        // Outside the lock: these take others, the loader's too.
        kernel::pin();
        let event = kernel::event(EventKind::Auto).map_err(|_| WSAENOBUFS)?;
        kernel::thread(selector, event.handle().wide()).ok_or(WSAENOBUFS)?;
        let mut selections = SELECTIONS.write();
        if selections.is_none() {
            *selections = Some(Selections { event, sockets: Vec::new_in(ProcessHeap::new()) });
        } else {
            drop(selections);
            // Another thread was faster: this worker finds that the event is
            // not the selections', and ends with it.
            im::NtSetEvent(event.into_handle(), GuestPtr::null());
        }
    }
    f(SELECTIONS.write().as_mut().ok_or(WSAENOBUFS)?)
}

/// The worker: each time the event is set, every selected socket's record is
/// taken, and posted outside the lock.
extern "system" fn selector(event: Ptr) -> u32 {
    let event = Handle::from_wide(nt_types::wide(event));
    while im::WaitForSingleObject(event, kernel::INFINITE) == kernel::WAIT_OBJECT_0 {
        if SELECTIONS.read().as_ref().is_none_or(|s| s.event.handle() != event) {
            drop(Owned::new(event));
            break;
        }
        // By number, not by place: the list may change between two sockets.
        let mut last = None;
        loop {
            let (s, to, record) = {
                let selections = SELECTIONS.read();
                let Some(list) = selections.as_ref().map(|s| &s.sockets) else { break };
                let i = list.partition_point(|(s, _)| Some(*s) <= last);
                let Some(&(s, to)) = list.get(i) else { break };
                (s, to, take_events(s, Handle::NULL))
            };
            if let Ok(record) = record {
                for event in ORDER.into_iter().filter(|event| record.network_events & event != 0) {
                    let error = WsaError::new(record.error_code[event.trailing_zeros() as usize] as u32);
                    to.post(nt_types::narrow(s.wide()), event as u16, error);
                }
            }
            last = Some(s);
        }
    }
    0
}

/// The socket's messages end: it is being closed, or `WSAEventSelect` takes its
/// record.
pub fn forget(s: Socket) {
    // No selection was ever made: the common case of a close.
    if SELECTIONS.read().is_none() {
        return;
    }
    if let Some(selections) = SELECTIONS.write().as_mut() {
        let _ = selections.set(s, None);
    }
}

/// `select` ends the record of `s`, and its messages with it; they go on when it
/// fails.
fn without_messages(s: Socket, select: impl FnOnce() -> R<()>) -> R<()> {
    if SELECTIONS.read().is_none() {
        return select();
    }
    match SELECTIONS.write().as_mut() {
        Some(selections) => selections.change(s, None, |_| select()),
        None => select(),
    }
}

/// An accepted socket has the listening one's selection (Learn). The host
/// has copied the record's mask and event; its messages start here.
pub fn accepted(listener: Socket, s: Socket) {
    if SELECTIONS.read().is_none() {
        return;
    }
    if let Some(selections) = SELECTIONS.write().as_mut()
        && let Some(to) = selections.target(listener)
        && selections.set(s, Some(to)).is_ok()
    {
        // What the host recorded before the line above.
        im::NtSetEvent(selections.event.handle(), GuestPtr::null());
    }
}

/// `int WSAAsyncSelect(SOCKET s, HWND hWnd, unsigned int wMsg, long lEvent)`
/// (D1203): the socket becomes non-blocking and its events are posted to the
/// window; `lEvent` 0 ends that, and the socket stays non-blocking.
pub extern "system" fn WSAAsyncSelect(s: Socket, hwnd: Hwnd, msg: u32, mask: i32) -> i32 {
    done(started().and_then(|()| {
        sock::info(s)?;
        let mask = events::mask_from(mask)?;
        if mask == 0 {
            without_messages(s, || event_select(s, Handle::NULL, 0))?;
            return sock::set_nonblocking(s, true);
        }
        window(hwnd)?;
        with_selections(|all| all.change(s, Some(Target { hwnd, msg }), |event| event_select(s, event, mask)))
    }))
}

// ------------------------------------------------------------ name requests

/// A name request that has not completed.
struct Request {
    task: HTask,
    to: Target,
    buffer: Buffer,
    /// What it asks, or the error its message brings; its thread takes it.
    question: Option<R<Question>>,
}

/// The program's buffer for an answer.
#[derive(Clone, Copy)]
struct Buffer {
    at: GuestPtr<u8>,
    len: i32,
}

/// The requests under way, and the last task handle given out; they count from
/// 1.
static REQUESTS: RwLock<Option<Vec<Request, ProcessHeap>>> = RwLock::new(None);
static ISSUED: AtomicU32 = AtomicU32::new(0);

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
    fn size(&self) -> usize {
        match self {
            Answer::Host(h) => h.size(),
            Answer::Entry(e) => e.size(),
        }
    }

    /// The structure and what it points to, as they will be at `at`.
    fn image(&self, at: GuestPtr<u8>) -> R<Bytes> {
        let mut image = bytes();
        image.try_reserve_exact(self.size()).map_err(|_| WSAENOBUFS)?;
        image.resize(self.size(), 0);
        let to = Place::image(&mut image, at);
        match self {
            Answer::Host(h) => h.write(to),
            Answer::Entry(e) => e.write(to),
        }
        Ok(image)
    }
}

impl Buffer {
    /// Put `answer` there: its size, or the size it takes (Learn), and the
    /// error. A buffer that the program has freed is `WSAEFAULT`, as a NULL one
    /// (inferred).
    fn put(self, answer: &Answer) -> (u16, WsaError) {
        let size = answer.size();
        if usize::try_from(self.len).unwrap_or(0) < size {
            return (size as u16, WSAENOBUFS);
        }
        if self.at.is_null() {
            return (0, WSAEFAULT);
        }
        match answer.image(self.at) {
            Ok(image) if kernel::write(self.at, &image) => (size as u16, WsaError::NONE),
            Ok(_) => (0, WSAEFAULT),
            Err(e) => (0, e),
        }
    }
}

/// The requests, locked: `f` on the one `task`, if it is still there.
fn with_request<T>(task: HTask, f: impl FnOnce(&mut Vec<Request, ProcessHeap>, usize) -> T) -> Option<T> {
    let mut requests = REQUESTS.write();
    let list = requests.as_mut()?;
    let i = list.iter().position(|r| r.task == task)?;
    Some(f(list, i))
}

/// The request `task`, unregistered.
fn retire(task: HTask) -> Option<Request> {
    with_request(task, |list, i| list.swap_remove(i))
}

/// A request's thread: the lookup, the program's buffer, the message. The
/// buffer is written under the lock, so that after a successful cancel the
/// program may free it.
extern "system" fn lookup(task: Ptr) -> u32 {
    let task = HTask::new(task);
    let Some(question) = with_request(task, |list, i| list[i].question.take()).flatten() else { return 0 };
    let answer = question.and_then(Question::answer);
    let told = with_request(task, |list, i| {
        let Request { to, buffer, .. } = list.swap_remove(i);
        let (size, error) = answer.as_ref().map_or_else(|e| (0, *e), |a| buffer.put(a));
        (to, size, error)
    });
    if let Some((to, size, error)) = told {
        to.post(task.raw(), size, error);
    }
    0
}

/// Start a request. `read` copies the program's arguments in: its outer error
/// is this call's, its inner one the message's.
fn ask(to: Target, buffer: Buffer, read: impl FnOnce() -> R<R<Question>>) -> HTask {
    let task = started().and_then(|()| {
        if to.hwnd.is_null() { user32().map(drop) } else { window(to.hwnd) }?;
        let question = read()?;
        let task = loop {
            let n = ISSUED.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
            if n != 0 {
                break HTask::from_wide(u64::from(n));
            }
        };
        let request = Request { task, to, buffer, question: Some(question) };
        {
            let mut requests = REQUESTS.write();
            let list = requests.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
            if list.len() == MAX_REQUESTS {
                return Err(WSAEWOULDBLOCK);
            }
            list.try_reserve(1).map_err(|_| WSAENOBUFS)?;
            list.push(request);
        }
        kernel::pin();
        if kernel::thread(lookup, task.wide()).is_none() {
            drop(retire(task));
            return Err(WSAEWOULDBLOCK);
        }
        Ok(task)
    });
    task.unwrap_or_else(|e| {
        e.set();
        HTask::NULL
    })
}

/// `HANDLE WSAAsyncGetHostByName(HWND hWnd, unsigned int wMsg, const char
/// *name, char *buf, int buflen)` (D1203): the task handle, which the
/// message's `wParam` carries, or 0 with the error set. The `hostent` and
/// what it points to are in `buf`; its size, or the size a buffer that is
/// too small should have, is the low half of `lParam`, and the error the
/// high half. A NULL window and a NULL buffer give a task handle too (native
/// run 51756426351, D1255): nobody gets the first one's message, and the
/// second one's has the error (inferred).
pub extern "system" fn WSAAsyncGetHostByName(
    hwnd: Hwnd,
    msg: u32,
    name: GuestPtr<u8>,
    at: GuestPtr<u8>,
    len: i32,
) -> HTask {
    ask(Target { hwnd, msg }, Buffer { at, len }, || names::queried(name).map(|n| Ok(Question::Host(n))))
}

/// `HANDLE WSAAsyncGetHostByAddr(HWND hWnd, unsigned int wMsg, const char
/// *addr, int len, int type, char *buf, int buflen)` (D1325):
/// `gethostbyaddr` as a request. Learn has the message bring the error of an
/// address that cannot be read, so this and the four calls below give a task
/// handle for any argument.
pub extern "system" fn WSAAsyncGetHostByAddr(
    hwnd: Hwnd,
    msg: u32,
    addr: GuestPtr<u8>,
    addr_len: i32,
    ty: i32,
    at: GuestPtr<u8>,
    len: i32,
) -> HTask {
    ask(Target { hwnd, msg }, Buffer { at, len }, || Ok(HostAddress::read(addr, addr_len, ty).map(Question::Address)))
}

/// `HANDLE WSAAsyncGetProtoByName(HWND hWnd, unsigned int wMsg, const char
/// *name, char *buf, int buflen)` (D1325): `getprotobyname` as a request, a
/// `protoent` in `buf`.
pub extern "system" fn WSAAsyncGetProtoByName(
    hwnd: Hwnd,
    msg: u32,
    name: GuestPtr<u8>,
    at: GuestPtr<u8>,
    len: i32,
) -> HTask {
    ask(Target { hwnd, msg }, Buffer { at, len }, || {
        let found = needed(name).and_then(|n| Entry::protocol(database::protocol_by_name(&n)));
        Ok(found.map(Question::Entry))
    })
}

/// `HANDLE WSAAsyncGetProtoByNumber(HWND hWnd, unsigned int wMsg, int number,
/// char *buf, int buflen)` (D1325).
pub extern "system" fn WSAAsyncGetProtoByNumber(
    hwnd: Hwnd,
    msg: u32,
    number: i32,
    at: GuestPtr<u8>,
    len: i32,
) -> HTask {
    ask(Target { hwnd, msg }, Buffer { at, len }, || {
        Ok(Entry::protocol(database::protocol_by_number(number)).map(Question::Entry))
    })
}

/// `HANDLE WSAAsyncGetServByName(HWND hWnd, unsigned int wMsg, const char
/// *name, const char *proto, char *buf, int buflen)` (D1325):
/// `getservbyname` as a request, a `servent` in `buf`; a NULL `proto` is any.
pub extern "system" fn WSAAsyncGetServByName(
    hwnd: Hwnd,
    msg: u32,
    name: GuestPtr<u8>,
    proto: GuestPtr<u8>,
    at: GuestPtr<u8>,
    len: i32,
) -> HTask {
    ask(Target { hwnd, msg }, Buffer { at, len }, || {
        let found = needed(name).and_then(|n| {
            let proto = optional(proto)?;
            Entry::service(database::service_by_name(&n, proto.as_deref()))
        });
        Ok(found.map(Question::Entry))
    })
}

/// `HANDLE WSAAsyncGetServByPort(HWND hWnd, unsigned int wMsg, int port,
/// const char *proto, char *buf, int buflen)` (D1325): the port in network
/// order.
pub extern "system" fn WSAAsyncGetServByPort(
    hwnd: Hwnd,
    msg: u32,
    port: i32,
    proto: GuestPtr<u8>,
    at: GuestPtr<u8>,
    len: i32,
) -> HTask {
    ask(Target { hwnd, msg }, Buffer { at, len }, || {
        let found = optional(proto)
            .and_then(|p| Entry::service(database::service_by_port(u16::from_be(port as u16), p.as_deref())));
        Ok(found.map(Question::Entry))
    })
}

/// `int WSACancelAsyncRequest(HANDLE hAsyncTaskHandle)`: no message comes
/// and the buffer is not touched after it. `WSAEALREADY` for a request that
/// has completed or was cancelled, `WSAEINVAL` for a handle never given out
/// (Learn).
pub extern "system" fn WSACancelAsyncRequest(task: HTask) -> i32 {
    done(started().and_then(|()| {
        if retire(task).is_some() {
            return Ok(());
        }
        let given = !task.is_null() && task.wide() <= u64::from(ISSUED.load(Ordering::Acquire));
        Err(if given { WSAEALREADY } else { WSAEINVAL })
    }))
}
