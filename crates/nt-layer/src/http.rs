//! winhttp's host objects (M9 Task 46, D750, D751): the sessions and
//! requests behind `MinwineHttp` (`nt_types::http`), kept in a table of
//! their own with ids that are never reused. An `HINTERNET` is not a kernel
//! object on Windows, so these are not NT handles (D750 item 2).
//!
//! A request's operations (send, receive, available, read) are futures on
//! the process's executor (`http_client::rt::Exec`), which the io_uring
//! reactor drives on its own thread through `Executor::post`,
//! `Executor::poll_once` and `Executor::sleep_once` (D751 item 1). Under
//! the NT-layer lock a call only finds its object; a [`Wait`] starts the
//! operation without the lock. A synchronous request's caller then waits
//! for that request's completion, parked in the sync engine; an
//! asynchronous one's completion goes to the process's [`Queue`], whose
//! event winhttp.dll's callback thread waits on and which it drains with
//! `DRAIN` (D751 items 2 to 4). An asynchronous `AVAILABLE` or `READ` is
//! polled once on the calling thread first: one that is ready then is
//! answered in the call itself, nothing queued (D1025).

use crate::pending::Executor;
use crate::sync::{Engine, ReadySource, SyncBackend, SyncError, SyncObject, Timeout, WaitSpec};
use crate::{CallCtx, NtLayer, Unblocked};
use guest_mem::GuestPtr;
/// The process's executor of winhttp's futures (D751 item 1).
pub use http_client::rt::Exec;
use http_client::rt::{DEFERRED, Reactor, Signal, Sink};
use http_client::{Answer, Fail, Op, Proxy, Redirects, Request, Session, Target};
use nt_abi::{NtReply, Output};
use nt_types::Handle;
use nt_types::abi::Plain;
use nt_types::http::{
    self as nh, Completion, HeadersHeader, Outcome, Timeouts, error, op, proxy, redirect, request_flags,
};
use nt_types::status::NtStatus;
use std::collections::{HashMap, VecDeque};
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::task::{Wake, Waker};
use std::time::Duration;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// A finished operation, not yet answered.
#[derive(Debug)]
struct Finished {
    operation: u32,
    outcome: Outcome,
    data: Vec<u8>,
}

#[derive(Debug, Default)]
struct SlotState {
    /// The request; `None` while an operation runs on it.
    req: Option<Request>,
    /// The running operation's task (0: none).
    task: u64,
    done: Option<Finished>,
    /// A synchronous caller waiting for `done`.
    waiter: Option<ReadySource>,
    /// Timeouts set while an operation ran, for the next one (wininet's).
    timeouts: Option<Timeouts>,
    /// `CLOSE` or the process's end: nothing more completes.
    closed: bool,
    /// The submitting thread polls the operation now (D1025): its
    /// completion stays in `done` for that thread's answer, not queued.
    inline: bool,
}

/// One request.
#[derive(Debug)]
pub struct Slot {
    id: u64,
    tag: u64,
    asynchronous: bool,
    /// `request_flags::WININET`.
    wininet: bool,
    cancel: Arc<Signal>,
    st: Mutex<SlotState>,
}

impl Slot {
    /// Forget the request: drop its operation's future (its sockets close,
    /// its polls go) and wake a synchronous caller (D751 item 5).
    fn close(&self, exec: Option<&Arc<Exec>>) {
        let (task, req, waiter) = {
            let mut st = lock(&self.st);
            st.closed = true;
            st.done = None;
            (std::mem::take(&mut st.task), st.req.take(), st.waiter.take())
        };
        if let (Some(e), true) = (exec, task != 0) {
            e.cancel(task);
        }
        drop(req);
        if let Some(w) = waiter {
            w.notify();
        }
    }
}

/// The process's completion queue (D751 item 2).
#[derive(Debug, Default)]
pub struct Queue {
    items: Mutex<VecDeque<Arc<Slot>>>,
    /// The guest's auto-reset event (`QUEUE`), and its engine.
    event: Mutex<Option<(Engine, SyncObject)>>,
}

impl Queue {
    fn signal(&self) {
        if let Some((engine, ev)) = lock(&self.event).as_ref() {
            let _ = engine.set_event(ev);
        }
    }

    fn push(&self, slot: Arc<Slot>) {
        lock(&self.items).push_back(slot);
        self.signal();
    }
}

/// The executor's nudge for the callback thread: work waits for a turn.
struct QueueNudge(Weak<Queue>);

impl Wake for QueueNudge {
    fn wake(self: Arc<Self>) {
        if let Some(q) = self.0.upgrade() {
            q.signal();
        }
    }
}

#[derive(Debug)]
enum Obj {
    Session(Arc<Session>),
    Request(Arc<Slot>),
}

/// The process's sessions and requests.
#[derive(Debug, Default)]
pub struct Objects {
    next: u64,
    live: HashMap<u64, Obj>,
    exec: Option<Arc<Exec>>,
    queue: Arc<Queue>,
}

impl Objects {
    fn insert(&mut self, o: Obj) -> u64 {
        self.next += 1;
        self.live.insert(self.next, o);
        self.next
    }

    /// Live sessions and requests (for tests).
    pub fn len(&self) -> usize {
        self.live.len()
    }

    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    /// The executor, if a request has made one (for tests).
    pub fn executor(&self) -> Option<&Arc<Exec>> {
        self.exec.as_ref()
    }

    /// The process ends (D751 item 5): every request is closed and every
    /// task dropped; the queue empties.
    pub fn shutdown(&mut self) {
        for (_, o) in self.live.drain() {
            if let Obj::Request(s) = o {
                s.close(self.exec.as_ref());
            }
        }
        if let Some(e) = &self.exec {
            e.shutdown();
        }
        lock(&self.queue.items).clear();
        *lock(&self.queue.event) = None;
    }
}

impl Drop for Objects {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// The process's executor, made at the first use, on its reactor.
fn exec(b: &mut NtLayer) -> Arc<Exec> {
    if let Some(e) = &b.http.exec {
        return e.clone();
    }
    let e = Exec::new(Arc::new(ExecReactor(b.executor.clone())));
    e.watch(Waker::from(Arc::new(QueueNudge(Arc::downgrade(&b.http.queue)))));
    b.http.exec = Some(e.clone());
    e
}

/// What a request comes to under the lock.
pub(crate) enum Done {
    Reply(NtReply),
    Block(Wait),
}

/// `outcome` then `rest` at `output`, and the whole length at `ret`.
fn out(
    output: GuestPtr<u8>,
    output_length: u32,
    outcome: Outcome,
    rest: &[&[u8]],
    ret: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let mut bytes = vec![0u8; Outcome::SIZE];
    outcome.write_to(&mut bytes);
    for r in rest {
        bytes.extend_from_slice(r);
    }
    let total = bytes.len() as u32;
    let mut outputs = Vec::new();
    if let Some(p) = ret {
        outputs.push(Output::u32(p, total));
    }
    if bytes.len() > output_length as usize {
        return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
    }
    outputs.insert(0, Output::new(output.addr(), bytes));
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

fn failed(e: u32) -> Outcome {
    Outcome::error(e)
}

fn fail_outcome(f: Fail) -> Outcome {
    let Fail::Error { error, secure } = f;
    Outcome { error, secure, ..Outcome::default() }
}

/// `n` UTF-8 bytes from `input` at `*at`.
fn text(input: &[u8], at: &mut usize, n: u32) -> Result<String, NtStatus> {
    let end = at.checked_add(n as usize).ok_or(NtStatus::INVALID_PARAMETER)?;
    let s = input.get(*at..end).ok_or(NtStatus::INVALID_PARAMETER)?;
    *at = end;
    String::from_utf8(s.to_vec()).map_err(|_| NtStatus::INVALID_PARAMETER)
}

/// `HEADERS`' answer after its outcome: the record and its blocks.
fn headers_answer(r: &Request) -> Option<Vec<u8>> {
    let head = r.head()?;
    let mut response = String::new();
    for (n, v) in &head.headers {
        response.push_str(&format!("{n}: {v}\r\n"));
    }
    let mut redirects = String::new();
    for u in r.redirects() {
        redirects.push_str(u);
        redirects.push('\n');
    }
    let hh = HeadersHeader {
        status: u32::from(head.status),
        major: head.version.0,
        minor: head.version.1,
        reason_len: head.reason.len() as u32,
        response_len: response.len() as u32,
        request_len: r.request_text().len() as u32,
        redirects_len: redirects.len() as u32,
    };
    let mut rest = vec![0u8; <HeadersHeader as Plain>::SIZE];
    hh.write_to(&mut rest);
    for s in [head.reason.as_str(), &response, r.request_text(), &redirects] {
        rest.extend_from_slice(s.as_bytes());
    }
    Some(rest)
}

/// One `MinwineHttp` request, under the NT-layer lock.
#[allow(clippy::too_many_arguments)]
pub(crate) fn request(
    b: &mut NtLayer,
    ctx: &CallCtx,
    object: u64,
    operation: u32,
    input: Vec<u8>,
    output: GuestPtr<u8>,
    output_length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Result<Done, NtStatus> {
    let reply = |o: Outcome, rest: &[u8]| out(output, output_length, o, &[rest], return_length).map(Done::Reply);
    if !(op::OPEN_SESSION..=op::WRITE).contains(&operation) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    match operation {
        op::OPEN_SESSION => {
            if object != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let h = nh::SessionHeader::read_from(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            let mut at = <nh::SessionHeader as Plain>::SIZE;
            let agent = text(&input, &mut at, h.agent_len)?;
            let list = text(&input, &mut at, h.proxy_len)?;
            let bypass = text(&input, &mut at, h.bypass_len)?;
            let rule = match h.proxy {
                proxy::DIRECT => Proxy::direct(),
                proxy::ENVIRONMENT => Proxy::from_env(|n| std::env::var(n).ok()),
                proxy::NAMED => match Proxy::named(&list, &bypass) {
                    Some(p) => p,
                    None => return reply(failed(error::INVALID_PARAMETER), &[]),
                },
                _ => return Err(NtStatus::INVALID_PARAMETER),
            };
            let agent = (!agent.is_empty()).then_some(agent);
            let s = Session::new(agent, rule, h.timeouts);
            let id = b.http.insert(Obj::Session(Arc::new(s)));
            return reply(Outcome::ok(0), &id.to_le_bytes());
        }
        op::OPEN_REQUEST => {
            let session = match b.http.live.get(&object) {
                Some(Obj::Session(s)) => s.clone(),
                Some(_) => return reply(failed(error::INCORRECT_HANDLE_TYPE), &[]),
                None => return Err(NtStatus::INVALID_HANDLE),
            };
            let h = nh::RequestHeader::read_from(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            let mut at = <nh::RequestHeader as Plain>::SIZE;
            let host = text(&input, &mut at, h.host_len)?;
            let verb = text(&input, &mut at, h.verb_len)?;
            let object_name = text(&input, &mut at, h.object_len)?;
            let referrer = text(&input, &mut at, h.referrer_len)?;
            let accept = text(&input, &mut at, h.accept_len)?;
            let port = u16::try_from(h.port).ok().filter(|&p| p != 0).ok_or(NtStatus::INVALID_PARAMETER)?;
            let t = Target {
                secure: h.flags & request_flags::SECURE != 0,
                host,
                port,
                verb,
                object: object_name,
                escape: http_client::url::Escape {
                    percent: h.flags & request_flags::ESCAPE_PERCENT != 0,
                    disable: h.flags & request_flags::ESCAPE_DISABLE != 0,
                    disable_query: h.flags & request_flags::ESCAPE_DISABLE_QUERY != 0,
                },
                http10: h.version == 10,
                referrer: (!referrer.is_empty()).then_some(referrer),
                accept: (!accept.is_empty()).then_some(accept),
                resend: h.flags & request_flags::WININET != 0,
            };
            return match Request::open(session, t) {
                Ok(r) => {
                    let id = b.http.next + 1;
                    let slot = Slot {
                        id,
                        tag: h.tag,
                        asynchronous: h.flags & request_flags::ASYNC != 0,
                        wininet: h.flags & request_flags::WININET != 0,
                        cancel: r.canceller(),
                        st: Mutex::new(SlotState { req: Some(r), ..SlotState::default() }),
                    };
                    let id = b.http.insert(Obj::Request(Arc::new(slot)));
                    reply(Outcome::ok(0), &id.to_le_bytes())
                }
                Err(e) => reply(failed(e), &[]),
            };
        }
        op::QUEUE => {
            if object != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let h = u64::read_from(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            let ev = b.event_object(Handle(h))?;
            *lock(&b.http.queue.event) = Some((b.engine.clone(), ev));
            return reply(Outcome::ok(0), &[]);
        }
        op::DRAIN => {
            if object != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let exec = b.http.exec.clone();
            let queue = b.http.queue.clone();
            return Ok(Done::Block(Wait { exec, job: Job::Drain { queue }, output, output_length, return_length }));
        }
        _ => {}
    }
    let obj = match b.http.live.get(&object) {
        Some(Obj::Session(s)) => Obj::Session(s.clone()),
        Some(Obj::Request(r)) => Obj::Request(r.clone()),
        None => return Err(NtStatus::INVALID_HANDLE),
    };
    let slot = match (&obj, operation) {
        (_, op::CLOSE) => {
            if let Some(Obj::Request(s)) = b.http.live.remove(&object) {
                s.close(b.http.exec.as_ref());
            }
            return reply(Outcome::ok(0), &[]);
        }
        (Obj::Session(s), op::ADD_ROOT) => {
            s.add_root(&input);
            return reply(Outcome::ok(0), &[]);
        }
        (Obj::Session(s), op::SET_TIMEOUTS) => {
            *lock(&s.timeouts) = Timeouts::read_from(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            return reply(Outcome::ok(0), &[]);
        }
        (Obj::Session(_), _) => return reply(failed(error::INCORRECT_HANDLE_TYPE), &[]),
        (Obj::Request(s), _) => s.clone(),
    };
    let task = match operation {
        op::SET_TIMEOUTS => {
            let t = Timeouts::read_from(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            let mut st = lock(&slot.st);
            match st.req.as_mut() {
                Some(r) => r.timeouts = t,
                None if slot.wininet => st.timeouts = Some(t),
                None => return reply(failed(error::INCORRECT_HANDLE_STATE), &[]),
            }
            return reply(Outcome::ok(0), &[]);
        }
        op::CANCEL => {
            slot.cancel.set();
            return reply(Outcome::ok(0), &[]);
        }
        op::SET_REDIRECTS => {
            let policy = match u32::read_from(&input).ok_or(NtStatus::INVALID_PARAMETER)? {
                redirect::NEVER => Redirects::Never,
                redirect::NOT_TO_HTTP => Redirects::NotToHttp,
                redirect::ALWAYS => Redirects::Always,
                _ => return Err(NtStatus::INVALID_PARAMETER),
            };
            return match lock(&slot.st).req.as_mut() {
                Some(r) => {
                    r.redirect_policy = policy;
                    reply(Outcome::ok(0), &[])
                }
                None => reply(failed(error::INCORRECT_HANDLE_STATE), &[]),
            };
        }
        op::HEADERS => {
            let st = lock(&slot.st);
            return match st.req.as_ref().and_then(headers_answer) {
                Some(rest) => reply(Outcome::ok(0), &rest),
                None => reply(failed(error::INCORRECT_HANDLE_STATE), &[]),
            };
        }
        op::SEND => {
            let h = nh::SendHeader::read_from(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            let mut at = <nh::SendHeader as Plain>::SIZE;
            let headers = text(&input, &mut at, h.headers_len)?;
            let body = input[at..].to_vec();
            // The declared length may pass the body: the rest comes by
            // WRITE (D962). Less than the body is the guest's error.
            let more = h.total.checked_sub(body.len() as u32).ok_or(NtStatus::INVALID_PARAMETER)?;
            Op::Send { headers, body, more }
        }
        op::WRITE => Op::Write { data: input },
        op::RECEIVE => Op::Receive,
        op::AVAILABLE => Op::Available,
        op::READ => {
            let max = u32::read_from(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            let room = (output_length as usize).saturating_sub(Outcome::SIZE);
            // A synchronous read answers in this call's output; an
            // asynchronous one's DRAIN grows its buffer to fit.
            let max = if slot.asynchronous { max as usize } else { (max as usize).min(room) };
            Op::Read { max: max.min(nh::MAX_TRANSFER as usize) }
        }
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let exec = exec(b);
    Ok(Done::Block(Wait {
        exec: Some(exec),
        job: Job::Submit {
            engine: b.engine.clone(),
            owner: ctx.tid,
            queue: b.http.queue.clone(),
            slot,
            operation,
            op: task,
        },
        output,
        output_length,
        return_length,
    }))
}

#[derive(Debug)]
enum Job {
    /// Start an operation; a synchronous request's caller waits for it.
    Submit { engine: Engine, owner: u32, queue: Arc<Queue>, slot: Arc<Slot>, operation: u32, op: Op },
    /// The oldest completion of the queue.
    Drain { queue: Arc<Queue> },
}

/// A request's operation or a drain, run by the gateway without the
/// NT-layer lock.
#[derive(Debug)]
pub struct Wait {
    exec: Option<Arc<Exec>>,
    job: Job,
    output: GuestPtr<u8>,
    output_length: u32,
    return_length: Option<GuestPtr<u32>>,
}

/// The process's reactor as `http_client`'s (D750 item 3, D751 item 1).
#[derive(Debug)]
struct ExecReactor(Option<Arc<dyn Executor>>);

impl Reactor for ExecReactor {
    fn poll_once(&self, fd: Arc<OwnedFd>, interest: u32, sink: Sink) -> Option<u64> {
        let e = self.0.as_ref()?;
        let holder: sys::uring::Holder = fd;
        e.poll_once(holder, sys::ip::host_events(interest), Box::new(move |_| sink())).ok()
    }

    fn sleep_once(&self, after: Duration, sink: Sink) -> Option<u64> {
        let e = self.0.as_ref()?;
        e.sleep_once(after, Box::new(move |_| sink())).ok()
    }

    fn remove(&self, key: u64) {
        if let Some(e) = &self.0 {
            e.remove_poll(key);
        }
    }

    fn post(&self, job: Sink) -> bool {
        self.0.as_ref().is_some_and(|e| e.post(job).is_ok())
    }
}

struct Notify(ReadySource);

impl Wake for Notify {
    fn wake(self: Arc<Self>) {
        self.0.notify();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.notify();
    }
}

/// An operation's end: the request back in its slot, and the completion
/// answered to its waiter or queued (D751 item 2).
fn finish(slot: &Arc<Slot>, queue: &Queue, mut req: Request, operation: u32, r: Result<Answer, Fail>) {
    let (outcome, data) = match r {
        Ok(Answer::Sent(n) | Answer::Available(n) | Answer::Written(n)) => (Outcome::ok(n), Vec::new()),
        Ok(Answer::Received(n)) => {
            (Outcome { redirects: n, ..Outcome::default() }, headers_answer(&req).unwrap_or_default())
        }
        Ok(Answer::Read(v)) => (Outcome::ok(v.len() as u32), v),
        Err(f) => (fail_outcome(f), Vec::new()),
    };
    let (waiter, inline) = {
        let mut st = lock(&slot.st);
        if st.closed {
            drop(st);
            drop(req);
            return;
        }
        if let Some(t) = st.timeouts.take() {
            req.timeouts = t;
        }
        st.req = Some(req);
        st.task = 0;
        let waiter = st.waiter.take();
        // A synchronous caller that was torn down takes no answer.
        if slot.asynchronous || waiter.is_some() {
            st.done = Some(Finished { operation, outcome, data });
        }
        (waiter, st.inline)
    };
    if slot.asynchronous {
        // Completed in its submitting thread's poll: that thread answers it
        // (D1025).
        if !inline {
            queue.push(slot.clone());
        }
    } else if let Some(w) = waiter {
        w.notify();
    }
}

impl Wait {
    /// Run without the NT-layer lock.
    pub fn run(self) -> Unblocked {
        let Wait { exec, job, output, output_length, return_length } = self;
        let answer = |o: Outcome, rest: &[&[u8]]| {
            Unblocked::Reply(out(output, output_length, o, rest, return_length).unwrap_or_else(NtReply::Status))
        };
        match job {
            Job::Drain { queue } => {
                if let Some(e) = &exec
                    && e.needs_turns()
                {
                    e.turn();
                }
                let wait_ms = || {
                    let turns = exec.as_ref().is_some_and(|e| e.needs_turns());
                    if turns { DEFERRED.as_millis() as u32 } else { 0 }
                };
                let mut items = lock(&queue.items);
                loop {
                    let Some(slot) = items.front().cloned() else {
                        let c = Completion { wait_ms: wait_ms(), ..Completion::default() };
                        return answer(Outcome::ok(0), &[&nt_types::socket::encoded::<_, 24>(&c)]);
                    };
                    let mut st = lock(&slot.st);
                    let Some(d) = st.done.as_ref().filter(|_| !st.closed) else {
                        drop(st);
                        items.pop_front();
                        continue;
                    };
                    let c = Completion { tag: slot.tag, id: slot.id, operation: d.operation, wait_ms: 0 };
                    let rec = nt_types::socket::encoded::<_, 24>(&c);
                    // Too small an output keeps the completion queued.
                    if Outcome::SIZE + Completion::SIZE + d.data.len() > output_length as usize {
                        return answer(d.outcome, &[&rec, &d.data]);
                    }
                    let d = st.done.take().expect("checked above");
                    drop(st);
                    items.pop_front();
                    return answer(d.outcome, &[&rec, &d.data]);
                }
            }
            Job::Submit { engine, owner, queue, slot, operation, op } => {
                let Some(exec) = exec else { return answer(failed(error::INTERNAL_ERROR), &[]) };
                let src = (!slot.asynchronous).then(|| engine.ready_source());
                // An asynchronous AVAILABLE or READ whose output can hold
                // DRAIN's record is polled once now, on this thread (D1025).
                let inline = slot.asynchronous
                    && matches!(op, Op::Available | Op::Read { .. })
                    && output_length as usize >= Outcome::SIZE + Completion::SIZE;
                let fut = {
                    let mut st = lock(&slot.st);
                    if st.closed {
                        return answer(failed(error::OPERATION_CANCELLED), &[]);
                    }
                    // The one before has ended, but its caller has not taken
                    // its answer yet: it is still in progress (D1352).
                    if st.done.is_some() {
                        return answer(failed(error::INCORRECT_HANDLE_STATE), &[]);
                    }
                    let Some(req) = st.req.take() else {
                        return answer(failed(error::INCORRECT_HANDLE_STATE), &[]);
                    };
                    if let Err(f) = req.check(&op) {
                        st.req = Some(req);
                        return answer(fail_outcome(f), &[]);
                    }
                    st.waiter = src.clone();
                    st.inline = inline;
                    let (s, q, e) = (slot.clone(), queue.clone(), exec.clone());
                    let mut req = req;
                    let fut = async move {
                        let r = req.perform(&e, op).await;
                        finish(&s, &q, req, operation, r);
                    };
                    if !inline {
                        st.task = exec.spawn(fut);
                        None
                    } else {
                        Some(fut)
                    }
                };
                if let Some(fut) = fut {
                    // Not under the slot's lock: a completion in this poll
                    // takes it (`finish`).
                    let id = exec.spawn_polled(fut);
                    let mut st = lock(&slot.st);
                    st.inline = false;
                    if st.closed {
                        // Closed during the poll: the close found no task.
                        drop(st);
                        if id != 0 {
                            exec.cancel(id);
                        }
                        return answer(Outcome::ok(0), &[]);
                    }
                    let Some(d) = st.done.take() else {
                        st.task = id;
                        return answer(Outcome::ok(0), &[]);
                    };
                    // Completed in the poll, or on the reactor right after
                    // it: answered here, as DRAIN would, nothing queued.
                    st.task = 0;
                    let c = Completion { tag: slot.tag, id: slot.id, operation: d.operation, wait_ms: 0 };
                    if Outcome::SIZE + Completion::SIZE + d.data.len() <= output_length as usize {
                        drop(st);
                        let rec = nt_types::socket::encoded::<_, 24>(&c);
                        return answer(d.outcome, &[&rec, &d.data]);
                    }
                    // Its data does not fit: queued as D751's.
                    st.done = Some(d);
                    drop(st);
                    queue.push(slot.clone());
                    return answer(Outcome::ok(0), &[]);
                }
                let Some(src) = src else { return answer(Outcome::ok(0), &[]) };
                // A synchronous request: wait for this request's completion
                // (D751 item 4).
                let park = EnginePark { engine, owner, src: src.clone() };
                let key = exec.watch(park.waker());
                let r = loop {
                    {
                        let mut st = lock(&slot.st);
                        if let Some(d) = st.done.take() {
                            break Ok(d);
                        }
                        if st.closed {
                            break Ok(Finished {
                                operation,
                                outcome: failed(error::OPERATION_CANCELLED),
                                data: Vec::new(),
                            });
                        }
                    }
                    let limit = exec.needs_turns().then_some(DEFERRED);
                    if park.park(limit).is_err() {
                        break Err(());
                    }
                    if exec.needs_turns() {
                        exec.turn();
                    }
                };
                exec.forget(key);
                match r {
                    // A RECEIVE's headers that do not fit stay for HEADERS.
                    Ok(d) if Outcome::SIZE + d.data.len() > output_length as usize => answer(d.outcome, &[]),
                    Ok(d) => answer(d.outcome, &[&d.data]),
                    Err(()) => {
                        // Nobody waits for the answer any more.
                        let mut st = lock(&slot.st);
                        st.waiter = None;
                        st.done = None;
                        Unblocked::Cancelled
                    }
                }
            }
        }
    }
}

/// The calling thread parks in the sync engine on one ready source.
struct EnginePark {
    engine: Engine,
    owner: u32,
    src: ReadySource,
}

impl EnginePark {
    fn waker(&self) -> Waker {
        Waker::from(Arc::new(Notify(self.src.clone())))
    }

    /// Wait for a notification, at most `limit`; `Err` when the thread is
    /// being torn down (D72).
    fn park(&self, limit: Option<Duration>) -> Result<(), ()> {
        let r = self.engine.wait_with(WaitSpec {
            objs: &[self.src.object()],
            all: false,
            owner: self.owner,
            timeout: limit.map_or(Timeout::Infinite, Timeout::Relative),
            alertable: false,
            signal: None,
        });
        let st = self.src.observe();
        self.src.consume(st.seq);
        match r {
            Err(SyncError::Cancelled) => Err(()),
            _ => Ok(()),
        }
    }
}
