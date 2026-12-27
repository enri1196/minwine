//! Status callbacks, the asynchronous operations that end in them (D751,
//! D1025), and the close of a handle, whose last callback is `HANDLE_CLOSING`.

use http_host::headers::Answer;
use http_host::host::{self, Completed, Drained};
use http_host::text::{bytes, copy, copy_in, utf16};
use nt_types::Ptr;
use nt_types::http::{self as nh, Outcome};

use crate::handle::{self, Context, Event, HInternet, Handle, StatusCallback};
use crate::imports::{self as k, RwLock};
use crate::object::{Common, HANDLES, Object, Operation, Phase, Request, RequestKey};
use crate::ptr::{AsyncResult, GuestPtr, GuestSlice, start_of_mut};
use crate::{ERROR_NOT_ENOUGH_MEMORY, ERROR_WINHTTP_OPERATION_CANCELLED, code};

/// A handle's status callback, the notifications it asks for, and its context.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Callback {
    pub function: StatusCallback,
    /// `WINHTTP_CALLBACK_FLAG_*`.
    pub flags: u32,
    pub context: Context,
}

/// What a callback tells the program: a `WINHTTP_CALLBACK_STATUS_*` with what
/// `lpvStatusInformation` points to.
pub(crate) enum Status<'a> {
    HandleCreated,
    HandleClosing,
    /// The URL, NUL-terminated.
    Redirect(&'a mut [u16]),
    /// `WINHTTP_CALLBACK_STATUS_FLAG_*`.
    SecureFailure(u32),
    /// The optional data and how many bytes were sent.
    SendRequestComplete(GuestPtr<u8>, u32),
    HeadersAvailable,
    DataAvailable(u32),
    /// The program's buffer and the bytes in it.
    ReadComplete(GuestPtr<u8>, u32),
    WriteComplete(u32),
    RequestError {
        operation: Operation,
        error: u32,
    },
}

impl Callback {
    pub(crate) const NONE: Callback = Callback { function: StatusCallback::NULL, flags: 0, context: Context::NULL };

    /// Call the program, if it asks for `status`. No lock may be held.
    fn call(self, mut h: HInternet, status: Status<'_>) {
        let handle = h;
        let mut number = 0u32;
        let mut result;
        let mut dword = |n: u32| {
            number = n;
            (GuestPtr::of(&mut number).cast(), size_of::<u32>() as u32)
        };
        let (code, (info, len)) = match status {
            Status::HandleCreated => (0x400, (GuestPtr::of(&mut h).cast(), size_of::<Ptr>() as u32)),
            Status::HandleClosing => (0x800, (GuestPtr::of(&mut h).cast(), size_of::<Ptr>() as u32)),
            // The length is without the NUL.
            Status::Redirect(url) => (0x4000, (start_of_mut(url).cast(), url.len() as u32 - 1)),
            Status::SecureFailure(flags) => (0x1_0000, dword(flags)),
            Status::HeadersAvailable => (0x2_0000, (GuestPtr::null(), 0)),
            Status::DataAvailable(n) => (0x4_0000, dword(n)),
            Status::ReadComplete(buffer, n) => (0x8_0000, (buffer, n)),
            // Learn: a pointer to the DWORD of bytes written.
            Status::WriteComplete(n) => (0x10_0000, dword(n)),
            Status::RequestError { operation, error } => {
                result = AsyncResult { api: operation.api() as Ptr, error };
                (0x20_0000, (GuestPtr::of(&mut result).cast(), size_of::<AsyncResult>() as u32))
            }
            Status::SendRequestComplete(optional, n) => (0x40_0000, (optional, n)),
        };
        if self.function.is_null() || self.function == StatusCallback::INVALID || self.flags & code == 0 {
            return;
        }
        self.function.call(handle, self.context, code, info, len);
    }
}

/// `HANDLE_CREATED` or `HANDLE_CLOSING`, which need a non-NULL context too
/// (D750 item 9).
fn tell_of_handle(h: HInternet, status: Status<'_>) {
    let callback = HANDLES.lock().any(h).filter(|inet| !inet.common.ended).map(|inet| inet.common.callback);
    if let Some(callback) = callback
        && !callback.context.is_null()
    {
        callback.call(h, status);
    }
}

/// `HANDLE_CREATED`, before the program gets `h` from the call.
pub(crate) fn created(h: HInternet) -> HInternet {
    tell_of_handle(h, Status::HandleCreated);
    h
}

impl RequestKey {
    /// Tell the program, unless the request is gone or its last callback was
    /// delivered.
    pub(crate) fn tell(self, status: Status<'_>) {
        let callback = HANDLES.lock().find(self).filter(|(common, _)| !common.ended).map(|(common, _)| common.callback);
        if let Some(callback) = callback {
            callback.call(self.handle, status);
        }
    }

    pub(crate) fn tell_secure_failure(self, flags: u32) {
        if flags != 0 {
            self.tell(Status::SecureFailure(flags));
        }
    }

    /// One `REDIRECT` for each redirect that the response followed.
    pub(crate) fn tell_redirects(self) {
        let urls = {
            let mut handles = HANDLES.lock();
            let headers = handles.find(self).and_then(|(_, request)| request.headers.as_ref());
            headers.and_then(|b| Answer::parse(b)).map(|a| a.redirects).filter(|urls| !urls.is_empty()).map(copy)
        };
        let Some(Ok(urls)) = urls else { return };
        for url in urls.split(|&b| b == b'\n').filter(|u| !u.is_empty()) {
            // Without memory for it, the program hears of the next one.
            let Ok(mut url) = utf16(url) else { continue };
            url.push(0);
            self.tell(Status::Redirect(&mut url));
        }
    }
}

// ------------------------------------------------------------ the callback thread

/// The process's completion queue event, and the thread that waits on it.
struct CallbackThread {
    event: Option<Event>,
    thread: Handle,
    /// 0 before there is one.
    id: u32,
}

static CALLBACK_THREAD: RwLock<CallbackThread> =
    RwLock::new(CallbackThread { event: None, thread: Handle::NULL, id: 0 });

/// The callback thread's id, 0 before it exists.
fn callback_thread_id() -> u32 {
    CALLBACK_THREAD.read().id
}

/// Make the queue's event and the callback thread, once per process, at the
/// first asynchronous operation (D751 item 3).
fn start_callbacks() -> Result<(), u32> {
    if callback_thread_id() != 0 {
        return Ok(());
    }
    let mut callbacks = CALLBACK_THREAD.write();
    if callbacks.id != 0 {
        return Ok(());
    }
    if callbacks.event.is_none() {
        let event = Event::new().ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        host::queue(event.handle()).map_err(code)?;
        callbacks.event = Some(event);
    }
    let Some(event) = callbacks.event.as_ref().map(Event::handle) else { return Err(ERROR_NOT_ENOUGH_MEMORY) };
    let mut id = 0;
    let start = guest_common::fn_addr!(callback_thread);
    let thread = k::CreateThread(GuestPtr::null(), 0, start, event, 0, GuestPtr::of(&mut id));
    if thread.is_null() {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    callbacks.thread = thread;
    callbacks.id = id;
    Ok(())
}

/// The callback thread (`event` is the queue's): wait, then drain and deliver
/// until the queue is empty, for the process's lifetime.
extern "system" fn callback_thread(event: Handle) -> u32 {
    let mut ms = 0;
    loop {
        handle::wait(event, ms);
        ms = loop {
            match host::drain() {
                Some(Drained::Completed(c)) => deliver(c, true),
                Some(Drained::Empty(ms)) => break ms,
                // Out of memory: try again shortly.
                None => break 10,
            }
        };
    }
}

// ------------------------------------------------------------ operations

/// A request's callbacks for one completion run while this lives. The last one
/// of a handle that was closed meanwhile may have to finish the close (D1059).
struct Calling {
    request: RequestKey,
    drained: bool,
}

impl Drop for Calling {
    fn drop(&mut self) {
        let last = {
            let mut handles = HANDLES.lock();
            // Gone: a callback closed the request itself.
            let Some((_, request)) = handles.find(self.request) else { return };
            let last = request.calls.end(self.drained);
            if let Some(waiter) = request.calls.waiter {
                // Under the lock: the closing thread takes `waiter` back
                // before it closes the event.
                k::NtSetEvent(waiter, GuestPtr::null());
            }
            last
        };
        if last {
            finish_close(self.request.handle);
        }
    }
}

/// One completion's callbacks, in D750 item 9's order, if its request still
/// waits for it. The operation is taken before the callbacks, so they may
/// start the next one (as OpenTTD does). `drained`: the callback thread took
/// it from the queue; else it completes inline on the calling thread (D1025).
pub(crate) fn deliver(c: Completed, drained: bool) {
    let request = RequestKey { handle: HInternet::from_wide(c.tag), id: c.id };
    let Completed { mut outcome, data, .. } = c;
    // An asynchronous write's next piece goes to the host before any
    // callback: one WRITE_COMPLETE for the whole buffer (D962).
    if c.operation == nh::op::WRITE && outcome.error == 0 {
        match write_on(request, outcome.value) {
            Next::Follows => return,
            Next::Done => {}
            Next::Refused(e) => outcome = Outcome::error(e),
        }
    }
    let ok = outcome.error == 0;
    let (operation, data) = {
        let mut handles = HANDLES.lock();
        let Some((_, inet)) = handles.find(request) else { return };
        let Some(operation) = inet.running.take() else { return };
        inet.calls.begin(drained);
        match operation {
            Operation::Send { .. } if ok => {
                inet.phase = Phase::Sent;
                (operation, data)
            }
            Operation::Receive if ok => {
                inet.phase = Phase::Received;
                inet.headers = Some(data);
                (operation, bytes())
            }
            _ => (operation, data),
        }
    };
    let _calling = Calling { request, drained };
    if !ok {
        if let Operation::Send { .. } = operation {
            request.tell_secure_failure(outcome.secure);
        }
        return request.tell(Status::RequestError { operation, error: outcome.error });
    }
    match operation {
        Operation::Send { optional } => request.tell(Status::SendRequestComplete(optional, outcome.value)),
        Operation::Receive => {
            request.tell_redirects();
            request.tell(Status::HeadersAvailable);
        }
        Operation::Available { count } => {
            put(count, outcome.value);
            request.tell(Status::DataAvailable(outcome.value));
        }
        Operation::Read { buffer, count } => {
            GuestSlice::new(buffer, data.len()).copy_from(&data);
            put(count, data.len() as u32);
            request.tell(Status::ReadComplete(buffer, data.len() as u32));
        }
        Operation::Write { written, .. } => request.tell(Status::WriteComplete(written)),
    }
}

/// Store `n` where the program asks for it, if it does.
pub(crate) fn put(at: GuestPtr<u32>, n: u32) {
    if !at.is_null() {
        at.write(n);
    }
}

/// What comes after a piece of an asynchronous write.
enum Next {
    /// Another completion, or nothing: the request was closed.
    Follows,
    Done,
    /// The host's error for the next piece.
    Refused(u32),
}

/// The first bytes of `left` that one call can give the host, taken off it.
pub(crate) fn next_piece(left: &mut GuestSlice<u8>) -> GuestSlice<u8> {
    let n = left.len().min(nh::MAX_TRANSFER as usize);
    let piece = GuestSlice::new(left.ptr(), n);
    *left = GuestSlice::new(left.ptr().add(n), left.len() - n);
    piece
}

/// After an asynchronous write's piece of `n` bytes, give the host the next
/// one, if any.
fn write_on(request: RequestKey, n: u32) -> Next {
    let piece = {
        let mut handles = HANDLES.lock();
        let running = handles.find(request).and_then(|(_, r)| r.running.as_mut());
        let Some(Operation::Write { left, written }) = running else { return Next::Follows };
        *written = written.saturating_add(n);
        if left.is_empty() {
            return Next::Done;
        }
        next_piece(left)
    };
    match copy_in(piece).and_then(|bytes| request.id.start(nh::op::WRITE, &bytes, 0).map_err(code)) {
        Ok(_) => Next::Follows,
        Err(e) => Next::Refused(e),
    }
}

/// How a request's asynchronous operation starts.
pub(crate) struct Start<'a> {
    pub operation: Operation,
    pub input: &'a [u8],
    /// The bytes of a read that the host may answer in the call: it completes
    /// here, on the calling thread, before this returns, if its answer is
    /// ready (D1025). `None`: it completes on the callback thread.
    pub inline: Option<usize>,
}

impl RequestKey {
    /// Start an operation: its completion follows, or it was refused with the
    /// error. `begin` checks the request's phase, and changes it, in the step
    /// that marks it busy, so of two threads one gets
    /// `ERROR_WINHTTP_INCORRECT_HANDLE_STATE` and changes nothing.
    ///
    /// An inline operation is polled once, and the calling thread never waits.
    /// Past [`Calls::enter`](crate::object::Calls::enter)'s limit of nested
    /// ones the host is not asked to answer at once, so an operation that is
    /// ready goes to the callback thread.
    pub(crate) fn start(
        self,
        start: Start<'_>,
        begin: impl FnOnce(&mut Common, &mut Request) -> Result<(), u32>,
    ) -> Result<(), u32> {
        start_callbacks()?;
        let Start { operation, input, inline } = start;
        let me = k::GetCurrentThreadId();
        let entry = {
            let mut handles = HANDLES.lock();
            let (common, request) = handles.again(self)?;
            request.idle()?;
            begin(common, request)?;
            request.running = Some(operation);
            inline.and_then(|_| request.calls.enter(me))
        };
        let _entry = entry.map(|entry| Inline { request: self, entry });
        let room = match (inline, entry) {
            (Some(data), Some(_)) => host::room_for_completion(data),
            _ => 0,
        };
        match self.id.start(operation.code(), input, room) {
            Ok(Some(c)) => deliver(c, false),
            Ok(None) => {}
            Err(failure) => {
                let mut handles = HANDLES.lock();
                // If a close took it meanwhile, its REQUEST_ERROR says how it
                // ended, and the call does not.
                if handles.find(self).and_then(|(_, request)| request.running.take()).is_some() {
                    return Err(failure.error);
                }
            }
        }
        Ok(())
    }
}

/// An entry of [`Calls::enter`](crate::object::Calls::enter), given back when
/// dropped.
struct Inline {
    request: RequestKey,
    entry: usize,
}

impl Drop for Inline {
    fn drop(&mut self) {
        if let Some((_, request)) = HANDLES.lock().find(self.request) {
            request.calls.leave(self.entry);
        }
    }
}

// ------------------------------------------------------------ the close

/// `WinHttpCloseHandle` (D750 item 9, D751 item 5, D1059).
pub(crate) fn close(h: HInternet) -> Result<(), u32> {
    let me = k::GetCurrentThreadId();
    let callback_thread = callback_thread_id();
    let request = {
        let mut handles = HANDLES.lock();
        let inet = handles.open(h)?;
        inet.common.closing = true;
        match &mut inet.object {
            Object::Request(r) => Some((RequestKey { handle: h, id: r.id }, r.close())),
            _ => None,
        }
    };
    if let Some((request, host)) = request {
        drop(host);
        if me != callback_thread {
            request.wait_for_callbacks(me, callback_thread);
        } else if let Some((_, r)) = HANDLES.lock().find(request) {
            // Another thread may be inside an inline callback for the handle
            // (D1025). Waiting for it here would stop every other request's
            // callbacks, and for good if it needs what this callback holds:
            // the last callback to end finishes the close (D1059).
            r.calls.deferred = r.calls.elsewhere(me, callback_thread);
            if r.calls.deferred {
                return Ok(());
            }
        }
    }
    finish_close(h);
    Ok(())
}

impl RequestKey {
    /// Wait until no other thread runs a callback for the request: they return
    /// before `HANDLE_CLOSING`, the last callback (Learn). This thread's own
    /// inline callbacks (D1025), which the close runs inside, are not waited
    /// for.
    fn wait_for_callbacks(self, me: u32, callback_thread: u32) {
        // Whether to wait, for `event` to be set when a callback ends.
        let elsewhere = |event: Option<&Event>| {
            let mut handles = HANDLES.lock();
            let Some((_, request)) = handles.find(self) else { return false };
            let elsewhere = request.calls.elsewhere(me, callback_thread);
            request.calls.waiter = event.filter(|_| elsewhere).map(Event::handle);
            elsewhere
        };
        if !elsewhere(None) {
            return;
        }
        let Some(event) = Event::new() else { return };
        while elsewhere(Some(&event)) {
            event.wait();
        }
    }
}

/// The end of a close, once no other thread runs a callback for `h`: the
/// cancelled operation's `REQUEST_ERROR`, `HANDLE_CLOSING`, and the handle
/// goes.
fn finish_close(h: HInternet) {
    let cancelled = {
        let mut handles = HANDLES.lock();
        let Some(inet) = handles.any(h) else { return };
        match &mut inet.object {
            Object::Request(r) => r.cancelled.take().map(|operation| (RequestKey { handle: h, id: r.id }, operation)),
            _ => None,
        }
    };
    if let Some((request, operation)) = cancelled {
        request.tell(Status::RequestError { operation, error: ERROR_WINHTTP_OPERATION_CANCELLED });
    }
    tell_of_handle(h, Status::HandleClosing);
    if let Some(inet) = HANDLES.lock().any(h) {
        inet.common.ended = true;
    }
    // A session closes on the host here, with nothing locked.
    drop(HANDLES.remove(h));
}
