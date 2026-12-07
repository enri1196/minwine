//! winhttp's host objects (M9 Task 46, D750): the sessions and requests
//! behind `MinwineHttp` (`nt_types::http`), kept in a table of their own
//! with ids that are never reused. An `HINTERNET` is not a kernel object on
//! Windows, so these are not NT handles (D750 item 2).
//!
//! The operations that touch the network (send, receive, available, read)
//! only find their request under the NT-layer lock; they run in a [`Wait`]
//! without it, as D749's socket waits do. A [`Wait`] drives the request's
//! futures on the calling thread (`http_client::rt::block_on`), parking on
//! a sync-engine `ReadySource` that the reactor's polls and timeouts
//! notify, so thread or process termination ends it (D72). Requests run on
//! the process's io_uring reactor through `Executor::poll_once` and
//! `Executor::sleep_once` (D750 item 3).

use crate::pending::Executor;
use crate::sync::{Engine, ReadySource, SyncError, Timeout, WaitSpec};
use crate::{CallCtx, NtLayer, Unblocked};
use guest_mem::GuestPtr;
use http_client::rt::{Cancel, Park, Reactor, Sink, Stopped};
use http_client::{Env, Fail, Proxy, Request, Session, Target};
use nt_abi::{NtReply, Output};
use nt_types::abi::Plain;
use nt_types::http::{self as nh, HeadersHeader, Outcome, Timeouts, error, op, proxy, request_flags};
use nt_types::status::NtStatus;
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Wake, Waker};
use std::time::Duration;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// One request: taken out by the operation that runs on it.
#[derive(Debug)]
pub struct Slot {
    req: Mutex<Option<Request>>,
    cancel: Arc<Cancel>,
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
    rest: &[u8],
    ret: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let mut bytes = vec![0u8; Outcome::SIZE];
    outcome.write_to(&mut bytes);
    bytes.extend_from_slice(rest);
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

/// `n` UTF-8 bytes from `input` at `*at`.
fn text(input: &[u8], at: &mut usize, n: u32) -> Result<String, NtStatus> {
    let end = at.checked_add(n as usize).ok_or(NtStatus::INVALID_PARAMETER)?;
    let s = input.get(*at..end).ok_or(NtStatus::INVALID_PARAMETER)?;
    *at = end;
    String::from_utf8(s.to_vec()).map_err(|_| NtStatus::INVALID_PARAMETER)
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
    let reply = |o: Outcome, rest: &[u8]| out(output, output_length, o, rest, return_length).map(Done::Reply);
    if !(op::OPEN_SESSION..=op::CLOSE).contains(&operation) {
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
            };
            return match Request::open(session, t) {
                Ok(r) => {
                    let cancel = r.canceller();
                    let id = b.http.insert(Obj::Request(Arc::new(Slot { req: Mutex::new(Some(r)), cancel })));
                    reply(Outcome::ok(0), &id.to_le_bytes())
                }
                Err(e) => reply(failed(e), &[]),
            };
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
                s.cancel.cancel();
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
    let kind = match operation {
        op::SET_TIMEOUTS => {
            let t = Timeouts::read_from(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            return match lock(&slot.req).as_mut() {
                Some(r) => {
                    r.timeouts = t;
                    reply(Outcome::ok(0), &[])
                }
                None => reply(failed(error::INCORRECT_HANDLE_STATE), &[]),
            };
        }
        op::CANCEL => {
            slot.cancel.cancel();
            return reply(Outcome::ok(0), &[]);
        }
        op::HEADERS => {
            let g = lock(&slot.req);
            let Some(r) = g.as_ref() else { return reply(failed(error::INCORRECT_HANDLE_STATE), &[]) };
            let Some(head) = r.head() else { return reply(failed(error::INCORRECT_HANDLE_STATE), &[]) };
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
            return reply(Outcome::ok(0), &rest);
        }
        op::SEND => {
            let h = nh::SendHeader::read_from(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            let mut at = <nh::SendHeader as Plain>::SIZE;
            let headers = text(&input, &mut at, h.headers_len)?;
            let body = input[at..].to_vec();
            Kind::Send { headers, body }
        }
        op::RECEIVE => Kind::Receive,
        op::AVAILABLE => Kind::Available,
        op::READ => {
            let max = u32::read_from(&input).ok_or(NtStatus::INVALID_PARAMETER)?;
            let room = (output_length as usize).saturating_sub(Outcome::SIZE);
            Kind::Read { max: (max as usize).min(room) }
        }
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    Ok(Done::Block(Wait {
        engine: b.engine.clone(),
        executor: b.executor.clone(),
        owner: ctx.tid,
        slot,
        kind,
        output,
        output_length,
        return_length,
    }))
}

#[derive(Debug)]
enum Kind {
    Send { headers: String, body: Vec<u8> },
    Receive,
    Available,
    Read { max: usize },
}

/// A request's operation, run by the gateway without the NT-layer lock.
#[derive(Debug)]
pub struct Wait {
    engine: Engine,
    executor: Option<Arc<dyn Executor>>,
    owner: u32,
    slot: Arc<Slot>,
    kind: Kind,
    output: GuestPtr<u8>,
    output_length: u32,
    return_length: Option<GuestPtr<u32>>,
}

/// The process's reactor as `http_client`'s (D750 item 3).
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

/// The calling thread parks in the sync engine on one ready source.
struct EnginePark {
    engine: Engine,
    owner: u32,
    src: ReadySource,
}

impl Park for EnginePark {
    fn waker(&self) -> Waker {
        Waker::from(Arc::new(Notify(self.src.clone())))
    }

    fn park(&self, limit: Option<Duration>) -> Result<(), Stopped> {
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
            Err(SyncError::Cancelled) => Err(Stopped),
            _ => Ok(()),
        }
    }
}

impl Wait {
    /// Run without the NT-layer lock.
    pub fn run(self) -> Unblocked {
        let Wait { engine, executor, owner, slot, kind, output, output_length, return_length } = self;
        let reply = |o: Outcome, rest: &[u8]| {
            Unblocked::Reply(out(output, output_length, o, rest, return_length).unwrap_or_else(NtReply::Status))
        };
        let Some(mut req) = lock(&slot.req).take() else {
            return reply(failed(error::INCORRECT_HANDLE_STATE), &[]);
        };
        let park = EnginePark { src: engine.ready_source(), engine, owner };
        let env = Env { reactor: Arc::new(ExecReactor(executor)), park: &park };
        let r: Result<(Outcome, Vec<u8>), Fail> = match kind {
            Kind::Send { headers, body } => req.send(&env, &headers, body).map(|n| (Outcome::ok(n), Vec::new())),
            Kind::Receive => req.receive(&env).map(|n| (Outcome { redirects: n, ..Outcome::default() }, Vec::new())),
            Kind::Available => req.available(&env).map(|n| (Outcome::ok(n), Vec::new())),
            Kind::Read { max } => req.read(&env, max).map(|v| (Outcome::ok(v.len() as u32), v)),
        };
        *lock(&slot.req) = Some(req);
        match r {
            Ok((o, rest)) => reply(o, &rest),
            Err(Fail::Error { error, secure }) => reply(Outcome { error, secure, ..Outcome::default() }, &[]),
            Err(Fail::Stopped) => Unblocked::Cancelled,
        }
    }
}
