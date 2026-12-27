//! The host's sessions and requests (`MinwineHttp`, syscall 158,
//! `nt_types::http`): their ids, which it never gives again, their owners,
//! which close them, and the operations on them.

use nt_types::abi::Plain;
use nt_types::http::{self as nh, Completion, Outcome, SendHeader, Timeouts, op};
use nt_types::{NtStatus, RawCall, Sysno};

use guest_common::handle::Handle;
use guest_common::ptr;

use crate::text::{Bytes, push, remove_first, room};
use crate::{ERROR_INTERNAL_ERROR, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER};

/// A session of the host. It names one, and does not keep it open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionId(u64);

/// A request of the host, likewise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestId(u64);

/// An open session, closed when dropped.
#[derive(Debug)]
pub struct HostSession(SessionId);

/// An open request, closed when dropped: its future goes, with its
/// connection, a completion still queued for it is discarded, and a
/// synchronous call that waits on it ends (D751 item 5).
#[derive(Debug)]
pub struct HostRequest(RequestId);

/// Why the host did not do an operation. It is no plain error code, so that a
/// DLL says what it makes of `secure`: winhttp tells its status callback, and
/// wininet has an error for each fault of a certificate (D835 item 6).
#[derive(Clone, Copy, Debug)]
pub struct Failure {
    pub error: u32,
    /// `WINHTTP_CALLBACK_STATUS_FLAG_*` bits of a TLS failure.
    pub secure: u32,
}

/// An error that has nothing to do with TLS.
impl From<u32> for Failure {
    fn from(error: u32) -> Failure {
        Failure { error, secure: 0 }
    }
}

impl Failure {
    fn check(o: Outcome) -> Result<(), Failure> {
        if o.error == 0 { Ok(()) } else { Err(Failure { error: o.error, secure: o.secure }) }
    }
}

/// An asynchronous operation that ended.
#[derive(Debug)]
pub struct Completed {
    /// The `tag` that [`SessionId::open_request`] was given: the request's
    /// handle. By now it may be another request's, so look it up together with
    /// `id`.
    pub tag: u64,
    pub id: RequestId,
    /// An [`op`].
    pub operation: u32,
    pub outcome: Outcome,
    /// A receive's headers, or a read's bytes.
    pub data: Bytes,
}

/// What the completion queue had.
#[derive(Debug)]
pub enum Drained {
    Completed(Completed),
    /// Nothing: wait for its event, for at most so many milliseconds unless
    /// that is 0.
    Empty(u32),
}

/// The output that lets the host answer an operation in the call which
/// starts it (D1025), with `data` bytes of a read.
pub const fn room_for_completion(data: usize) -> usize {
    Outcome::SIZE + Completion::SIZE + data
}

enum Refused {
    /// The output was too small for so many bytes.
    TooSmall(usize),
    Error(u32),
}

/// One `MinwineHttp` call, and how many bytes of `out` it filled in.
fn gate(object: u64, operation: u32, input: &[u8], out: &mut [u8]) -> Result<usize, Refused> {
    let mut len = 0u32;
    let args = [
        object,
        u64::from(operation),
        if input.is_empty() { 0 } else { ptr::start_of(input).addr() },
        input.len() as u64,
        ptr::start_of_mut(out).addr(),
        out.len() as u64,
        ptr::addr_of(&mut len),
    ];
    let status = ptr::gate_call(&RawCall::new(Sysno::MinwineHttp, &args));
    let len = len as usize;
    match status {
        NtStatus::BUFFER_TOO_SMALL if len > out.len() && len <= nh::MAX_TRANSFER as usize => {
            Err(Refused::TooSmall(len))
        }
        NtStatus::INVALID_HANDLE => Err(Refused::Error(ERROR_INVALID_HANDLE)),
        NtStatus::INVALID_PARAMETER | NtStatus::ACCESS_VIOLATION => Err(Refused::Error(ERROR_INVALID_PARAMETER)),
        s if !s.is_success() => Err(Refused::Error(ERROR_INTERNAL_ERROR)),
        _ => Ok(len.clamp(Outcome::SIZE, out.len())),
    }
}

/// An operation's outcome and what followed it. `hint` is the output it
/// probably needs, which grows to the size that the host asks for.
fn call(object: u64, operation: u32, input: &[u8], hint: usize) -> Result<(Outcome, Bytes), u32> {
    let mut size = hint.max(Outcome::SIZE);
    loop {
        let mut out = room(size)?;
        match gate(object, operation, input, &mut out) {
            Ok(len) => {
                let outcome = Outcome::read_from(&out).ok_or(ERROR_INTERNAL_ERROR)?;
                // In place: what the host gave is gone there, so nothing may
                // fail from here on.
                out.truncate(len);
                remove_first(&mut out, Outcome::SIZE);
                return Ok((outcome, out));
            }
            Err(Refused::TooSmall(n)) => size = n,
            Err(Refused::Error(e)) => return Err(e),
        }
    }
}

/// The outcome of an operation that answers nothing else. It needs no memory.
fn outcome(object: u64, operation: u32, input: &[u8]) -> Outcome {
    let mut out = [0u8; Outcome::SIZE];
    match gate(object, operation, input, &mut out) {
        Ok(_) => Outcome::read_from(&out).unwrap_or(Outcome::error(ERROR_INTERNAL_ERROR)),
        Err(Refused::TooSmall(_)) => Outcome::error(ERROR_INTERNAL_ERROR),
        Err(Refused::Error(e)) => Outcome::error(e),
    }
}

/// [`outcome`]'s count, or its error.
fn count(object: u64, operation: u32, input: &[u8]) -> Result<u32, Failure> {
    let o = outcome(object, operation, input);
    Failure::check(o).map(|()| o.value)
}

/// A record's bytes, for the strings that follow it.
fn record<T: Plain>(r: &T, strings: &[&[u8]]) -> Result<Bytes, u32> {
    let mut v = room(T::SIZE)?;
    r.write_to(&mut v);
    for s in strings {
        push(&mut v, s)?;
    }
    Ok(v)
}

fn set_timeouts(object: u64, t: Timeouts) -> Result<(), Failure> {
    let mut rec = [0u8; <Timeouts as Plain>::SIZE];
    t.write_to(&mut rec);
    count(object, op::SET_TIMEOUTS, &rec).map(|_| ())
}

/// The id that an operation answered.
fn new_id((o, rest): (Outcome, Bytes)) -> Result<u64, Failure> {
    Failure::check(o)?;
    Ok(u64::read_from(&rest).ok_or(ERROR_INTERNAL_ERROR)?)
}

const ID_ROOM: usize = Outcome::SIZE + size_of::<u64>();

impl HostSession {
    /// `strings` are the ones that `header` counts: the agent, the proxy list
    /// and the bypass list.
    pub fn open(header: &nh::SessionHeader, strings: &[&[u8]]) -> Result<HostSession, Failure> {
        let input = record(header, strings)?;
        Ok(HostSession(SessionId(new_id(call(0, op::OPEN_SESSION, &input, ID_ROOM)?)?)))
    }

    pub fn id(&self) -> SessionId {
        self.0
    }

    /// Trust the DER certificate `cert` for TLS (D750 item 7).
    pub fn add_root(&self, cert: &[u8]) {
        outcome(self.0.0, op::ADD_ROOT, cert);
    }
}

impl Drop for HostSession {
    fn drop(&mut self) {
        outcome(self.0.0, op::CLOSE, &[]);
    }
}

impl SessionId {
    pub fn set_timeouts(self, t: Timeouts) -> Result<(), Failure> {
        set_timeouts(self.0, t)
    }

    /// `strings` are the ones that `header` counts: the server, the verb, the
    /// object, the referrer and the accepted types.
    pub fn open_request(self, header: &nh::RequestHeader, strings: &[&[u8]]) -> Result<HostRequest, Failure> {
        let input = record(header, strings)?;
        Ok(HostRequest(RequestId(new_id(call(self.0, op::OPEN_REQUEST, &input, ID_ROOM)?)?)))
    }
}

impl HostRequest {
    pub fn id(&self) -> RequestId {
        self.0
    }
}

impl Drop for HostRequest {
    fn drop(&mut self) {
        outcome(self.0.0, op::CLOSE, &[]);
    }
}

/// `SEND`'s input: the record, the extra headers, the body.
pub fn send_input(headers: &[u8], body: &[u8], total: u32) -> Result<Bytes, u32> {
    record(&SendHeader { headers_len: headers.len() as u32, total }, &[headers, body])
}

/// A synchronous request's operations wait for their completion inside the
/// call (D751 item 4).
impl RequestId {
    /// No request, until the host made one.
    pub const NONE: RequestId = RequestId(0);

    pub fn set_timeouts(self, t: Timeouts) -> Result<(), Failure> {
        set_timeouts(self.0, t)
    }

    /// `policy` is an `nh::redirect`.
    pub fn set_redirects(self, policy: u32) -> Result<(), Failure> {
        count(self.0, op::SET_REDIRECTS, &policy.to_le_bytes()).map(|_| ())
    }

    /// Send [`send_input`].
    pub fn send(self, input: &[u8]) -> Result<(), Failure> {
        Failure::check(outcome(self.0, op::SEND, input))
    }

    /// Give the host body bytes, and how many it took.
    pub fn write(self, bytes: &[u8]) -> Result<u32, Failure> {
        count(self.0, op::WRITE, bytes)
    }

    /// Wait for the response: its `HEADERS` answer.
    pub fn receive(self) -> Result<Bytes, Failure> {
        let checked = |(o, rest): (Outcome, Bytes)| Failure::check(o).map(|()| rest);
        // A receive answers the headers too, unless they did not fit.
        let rest = checked(call(self.0, op::RECEIVE, &[], 0x1_0000)?)?;
        if rest.is_empty() { checked(call(self.0, op::HEADERS, &[], 4096)?) } else { Ok(rest) }
    }

    /// How many bytes there are to read, 0 at the end.
    pub fn available(self) -> Result<u32, Failure> {
        count(self.0, op::AVAILABLE, &[])
    }

    /// At most `len` bytes of the body, and at most one transfer; the rest
    /// stays for the next read.
    pub fn read(self, len: u32) -> Result<Bytes, Failure> {
        let max = len.min(nh::MAX_TRANSFER - Outcome::SIZE as u32);
        let (o, data) = call(self.0, op::READ, &max.to_le_bytes(), Outcome::SIZE + max as usize)?;
        Failure::check(o).map(|()| data)
    }

    /// Start an asynchronous operation. `Ok(None)`: its completion will come
    /// through the queue. With [`room_for_completion`], one that is ready is
    /// answered here, as [`drain`] would (D1025); its outcome may be the
    /// operation's error. `Err`: the host refused it, and nothing follows.
    pub fn start(self, operation: u32, input: &[u8], room: usize) -> Result<Option<Completed>, Failure> {
        let (o, rest) = call(self.0, operation, input, room)?;
        match completion(o, rest) {
            Some(Drained::Completed(c)) => Ok(Some(c)),
            _ => Failure::check(o).map(|()| None),
        }
    }
}

/// Which of the host's objects a handle's timeouts are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostObject {
    Session(SessionId),
    Request(RequestId),
}

impl HostObject {
    pub fn set_timeouts(self, t: Timeouts) -> Result<(), Failure> {
        match self {
            HostObject::Session(s) => s.set_timeouts(t),
            HostObject::Request(r) => r.set_timeouts(t),
        }
    }
}

/// The answer of `DRAIN`, or of an operation answered in its call.
fn completion(outcome: Outcome, mut rest: Bytes) -> Option<Drained> {
    let c = Completion::read_from(&rest)?;
    if c.operation == 0 {
        return Some(Drained::Empty(c.wait_ms));
    }
    remove_first(&mut rest, Completion::SIZE);
    let id = RequestId(c.id);
    Some(Drained::Completed(Completed { tag: c.tag, id, operation: c.operation, outcome, data: rest }))
}

/// The oldest completion of the process's queue. `None`: there was no memory
/// for it, and it is still there.
pub fn drain() -> Option<Drained> {
    let (outcome, rest) = call(0, op::DRAIN, &[], 0x1_0000).ok()?;
    completion(outcome, rest)
}

/// Have `event` set when a completion comes into the queue.
pub fn queue(event: Handle) -> Result<(), Failure> {
    count(0, op::QUEUE, &event.wide().to_le_bytes()).map(|_| ())
}
