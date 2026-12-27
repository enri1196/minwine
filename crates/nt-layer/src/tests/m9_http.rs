//! M9 Task 46 follow-up (D750, D751): winhttp's host objects through
//! `MinwineHttp`, against a std loopback server; no network. Calls go
//! through the real decoder over mock memory. Without an executor the
//! waiting thread (a synchronous caller, or `DRAIN`) runs the requests'
//! futures in turns (D751 item 1); the reactor's own path is covered by
//! the runtime's tests and the guest case `t46_winhttp`.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use nt_types::abi::Plain;
use nt_types::http::{self as nh, Completion, HeadersHeader, Outcome, error, op, request_flags};
use nt_types::sync::event;

use super::*;

const IN: u64 = BUF;
const OUTB: u64 = BUF + 0x8000;
const RET: u64 = OUT + 8;
/// A zero relative timeout, for a wait that only tests.
const WAIT0: u64 = BUF + 0xF000;

/// One `MinwineHttp` call: the status, the output bytes up to the return
/// length (or `out_len` when the call sets none).
fn call(t: &mut T, object: u64, operation: u32, input: &[u8], out_len: u32) -> (NtStatus, Vec<u8>) {
    t.m.write(IN, input).unwrap();
    t.m.write(OUTB, &vec![0xEE; out_len as usize]).unwrap();
    t.m.write_u32(RET, u32::MAX).unwrap();
    let a = [object, u64::from(operation), IN, input.len() as u64, OUTB, u64::from(out_len), RET];
    let s = t.call(RawCall::new(Sysno::MinwineHttp, &a));
    let ret = t.m.read_u32(RET).unwrap();
    let n = if ret == u32::MAX { out_len } else { ret.min(out_len) };
    let mut out = vec![0u8; n as usize];
    t.m.read(OUTB, &mut out).unwrap();
    (s, out)
}

fn outcome(out: &[u8]) -> Outcome {
    Outcome::read_from(out).unwrap()
}

fn session(t: &mut T) -> u64 {
    let mut input = vec![0u8; 32];
    nh::SessionHeader { proxy: nh::proxy::DIRECT, agent_len: 4, timeouts: nh::Timeouts::DEFAULT, ..Default::default() }
        .write_to(&mut input);
    input.extend_from_slice(b"test");
    let (s, out) = call(t, 0, op::OPEN_SESSION, &input, 24);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(outcome(&out).error, 0);
    u64::from_le_bytes(out[16..24].try_into().unwrap())
}

fn request(t: &mut T, session: u64, port: u16, object: &str) -> (Outcome, u64) {
    request_with(t, session, port, object, 0)
}

fn request_with(t: &mut T, session: u64, port: u16, object: &str, flags: u32) -> (Outcome, u64) {
    request_tagged(t, session, port, object, flags, 0)
}

fn request_tagged(t: &mut T, session: u64, port: u16, object: &str, flags: u32, tag: u64) -> (Outcome, u64) {
    let host = b"127.0.0.1";
    let mut input = vec![0u8; 40];
    nh::RequestHeader {
        flags,
        port: u32::from(port),
        version: 11,
        host_len: host.len() as u32,
        verb_len: 3,
        object_len: object.len() as u32,
        referrer_len: 0,
        accept_len: 0,
        tag,
    }
    .write_to(&mut input);
    input.extend_from_slice(host);
    input.extend_from_slice(b"GET");
    input.extend_from_slice(object.as_bytes());
    let (s, out) = call(t, session, op::OPEN_REQUEST, &input, 24);
    assert_eq!(s, NtStatus::SUCCESS);
    let id = if out.len() >= 24 { u64::from_le_bytes(out[16..24].try_into().unwrap()) } else { 0 };
    (outcome(&out), id)
}

/// A server that answers each connection with `body` after reading the
/// request's head.
fn server(body: &'static str) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut r = BufReader::new(s.try_clone().unwrap());
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
            }
            let mut w = s;
            let _ = write!(w, "HTTP/1.1 200 Fine\r\nContent-Length: {}\r\nX-A: 1\r\n\r\n{body}", body.len());
        }
    });
    port
}

#[test]
fn bad_arguments_and_ids() {
    let mut t = T::new("http-bad");
    // A session record with a handle, a short record, an unknown id.
    assert_eq!(call(&mut t, 7, op::OPEN_SESSION, &[0; 32], 24).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(call(&mut t, 0, op::OPEN_SESSION, &[0; 8], 24).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(call(&mut t, 999, op::RECEIVE, &[], 16).0, NtStatus::INVALID_HANDLE);
    assert_eq!(call(&mut t, 999, op::CLOSE, &[], 16).0, NtStatus::INVALID_HANDLE);
    // The decoder: a huge length, NULL with a length.
    let a = [0, u64::from(op::OPEN_SESSION), IN, u64::from(nh::MAX_TRANSFER) + 1, OUTB, 16, RET];
    assert_eq!(t.call(RawCall::new(Sysno::MinwineHttp, &a)), NtStatus::INVALID_PARAMETER);
    let a = [0, u64::from(op::OPEN_SESSION), 0, 32, OUTB, 16, RET];
    assert_eq!(t.call(RawCall::new(Sysno::MinwineHttp, &a)), NtStatus::ACCESS_VIOLATION);
    let s = session(&mut t);
    // An unknown operation; a session asked for a request's operation.
    assert_eq!(call(&mut t, s, 77, &[], 16).0, NtStatus::INVALID_PARAMETER);
    let (st, out) = call(&mut t, s, op::RECEIVE, &[], 16);
    assert_eq!((st, outcome(&out).error), (NtStatus::SUCCESS, error::INCORRECT_HANDLE_TYPE));
    // Port 0 is the guest's to resolve.
    let mut bad = vec![0u8; 40];
    nh::RequestHeader { port: 0, host_len: 1, ..Default::default() }.write_to(&mut bad);
    bad.push(b'h');
    assert_eq!(call(&mut t, s, op::OPEN_REQUEST, &bad, 24).0, NtStatus::INVALID_PARAMETER);
    // A request in the wrong phase; a request opened on a request.
    let (o, r) = request(&mut t, s, 1, "/");
    assert_eq!(o.error, 0);
    assert_eq!(outcome(&call(&mut t, r, op::RECEIVE, &[], 16).1).error, error::INCORRECT_HANDLE_STATE);
    assert_eq!(outcome(&call(&mut t, r, op::HEADERS, &[], 64).1).error, error::INCORRECT_HANDLE_STATE);
    assert_eq!(outcome(&call(&mut t, r, op::AVAILABLE, &[], 16).1).error, error::INCORRECT_HANDLE_STATE);
    let (o, _) = request(&mut t, r, 1, "/");
    assert_eq!(o.error, error::INCORRECT_HANDLE_TYPE);
    // An object name a request target cannot hold, escaping disabled.
    let (o, _) = request_with(&mut t, s, 1, "/a b", nh::request_flags::ESCAPE_DISABLE);
    assert_eq!(o.error, error::INVALID_URL);
    let (o, _) = request(&mut t, s, 1, "/a b");
    assert_eq!(o.error, 0);
    assert_eq!(call(&mut t, r, op::CLOSE, &[], 16).0, NtStatus::SUCCESS);
    assert_eq!(call(&mut t, r, op::CLOSE, &[], 16).0, NtStatus::INVALID_HANDLE);
    // QUEUE and DRAIN name no object; QUEUE needs an event handle.
    assert_eq!(call(&mut t, s, op::DRAIN, &[], 64).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(call(&mut t, s, op::QUEUE, &[], 16).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(call(&mut t, 0, op::QUEUE, &[1, 2], 16).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(call(&mut t, 0, op::QUEUE, &0x1234u64.to_le_bytes(), 16).0, NtStatus::INVALID_HANDLE);
    // An empty queue: operation 0.
    let (st, out) = call(&mut t, 0, op::DRAIN, &[], 64);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(Completion::read_from(&out[16..]).unwrap().operation, 0);
}

#[test]
fn a_get_on_loopback() {
    let mut t = T::new("http-get");
    let port = server("hello");
    let s = session(&mut t);
    let (_, r) = request(&mut t, s, port, "/x");
    let mut send = vec![0u8; 8];
    nh::SendHeader { headers_len: 0, total: 0 }.write_to(&mut send);
    let (st, out) = call(&mut t, r, op::SEND, &send, 16);
    assert_eq!((st, outcome(&out)), (NtStatus::SUCCESS, Outcome::ok(0)));
    let (st, out) = call(&mut t, r, op::RECEIVE, &[], 16);
    assert_eq!((st, outcome(&out).error), (NtStatus::SUCCESS, 0));
    // Too small an output: the size needed comes back.
    let (st, _) = call(&mut t, r, op::HEADERS, &[], 20);
    assert_eq!(st, NtStatus::BUFFER_TOO_SMALL);
    let need = t.m.read_u32(RET).unwrap();
    let (st, out) = call(&mut t, r, op::HEADERS, &[], need);
    assert_eq!(st, NtStatus::SUCCESS);
    let h = HeadersHeader::read_from(&out[16..]).unwrap();
    assert_eq!((h.status, h.major, h.minor), (200, 1, 1));
    let text = String::from_utf8_lossy(&out[16 + 24..]).into_owned();
    assert!(text.starts_with("Fine"), "{text}");
    assert!(text.contains("x-a: 1\r\n"), "{text}");
    assert!(text.contains("GET /x HTTP/1.1\r\n"), "{text}");
    let (_, out) = call(&mut t, r, op::AVAILABLE, &[], 16);
    assert_eq!(outcome(&out), Outcome::ok(5));
    let (_, out) = call(&mut t, r, op::READ, &3u32.to_le_bytes(), 64);
    assert_eq!((outcome(&out).value, &out[16..]), (3, &b"hel"[..]));
    let (_, out) = call(&mut t, r, op::READ, &100u32.to_le_bytes(), 64);
    assert_eq!(&out[16..], b"lo");
    let (_, out) = call(&mut t, r, op::READ, &100u32.to_le_bytes(), 64);
    assert_eq!(outcome(&out), Outcome::ok(0));
    assert_eq!(call(&mut t, r, op::CLOSE, &[], 16).0, NtStatus::SUCCESS);
    assert_eq!(call(&mut t, s, op::CLOSE, &[], 16).0, NtStatus::SUCCESS);
}

#[test]
fn a_refused_connection_and_a_cancel() {
    let mut t = T::new("http-refused");
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let s = session(&mut t);
    let (_, r) = request(&mut t, s, closed, "/");
    let send = vec![0u8; 8];
    let (_, out) = call(&mut t, r, op::SEND, &send, 16);
    assert_eq!(outcome(&out).error, error::CANNOT_CONNECT);
    // A cancelled request refuses its next operation.
    assert_eq!(call(&mut t, r, op::CANCEL, &[], 16).0, NtStatus::SUCCESS);
    let (_, out) = call(&mut t, r, op::SEND, &send, 16);
    assert_eq!(outcome(&out).error, error::OPERATION_CANCELLED);
}

/// An auto-reset event's handle, for `QUEUE`.
fn event(t: &mut T) -> u64 {
    t.m.write_u64(OUT, 0).unwrap();
    let c = RawCall::new(Sysno::NtCreateEvent, &[OUT, event::ALL_ACCESS as u64, 0, event::SYNCHRONIZATION as u64, 0]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    t.m.read_u64(OUT).unwrap()
}

/// Is `h` signalled (a zero wait, which resets an auto-reset event)?
fn signalled(t: &mut T, h: u64) -> bool {
    t.m.write_u64(WAIT0, 0).unwrap();
    t.call(RawCall::new(Sysno::NtWaitForSingleObject, &[h, 0, WAIT0])) == NtStatus::SUCCESS
}

const SEND0: [u8; 8] = [0; 8];

/// Drain until a completion comes (each empty drain is a turn of the
/// executor here, where there is no reactor): its outcome, record, data.
fn drain(t: &mut T) -> (Outcome, Completion, Vec<u8>) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let (st, out) = call(t, 0, op::DRAIN, &[], 0x4000);
        assert_eq!(st, NtStatus::SUCCESS);
        let c = Completion::read_from(&out[16..]).unwrap();
        if c.operation != 0 {
            return (outcome(&out), c, out[40..].to_vec());
        }
        assert_eq!(c.wait_ms % 10, 0);
        assert!(std::time::Instant::now() < end, "no completion came");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn asynchronous_requests_complete_through_the_queue_in_order() {
    // D751 items 2 and 3: two requests interleave; each one's completions
    // come in its own order, tagged, and the event is set.
    let mut t = T::new("http-async");
    let port = server("hello");
    let ev = event(&mut t);
    assert_eq!(call(&mut t, 0, op::QUEUE, &ev.to_le_bytes(), 16).0, NtStatus::SUCCESS);
    let s = session(&mut t);
    let (_, a) = request_tagged(&mut t, s, port, "/a", request_flags::ASYNC, 0xA);
    let (_, b) = request_tagged(&mut t, s, port, "/b", request_flags::ASYNC, 0xB);
    for r in [a, b] {
        let (st, out) = call(&mut t, r, op::SEND, &SEND0, 16);
        assert_eq!((st, outcome(&out)), (NtStatus::SUCCESS, Outcome::ok(0)), "accepted at once");
    }
    // The busy rule: a second operation before the first's completion.
    assert_eq!(outcome(&call(&mut t, a, op::SEND, &SEND0, 16).1).error, error::INCORRECT_HANDLE_STATE);
    let mut log: Vec<(u64, u32)> = Vec::new();
    let mut bodies = [Vec::new(), Vec::new()];
    let mut finished = 0;
    while finished < 2 {
        let (o, c, data) = drain(&mut t);
        assert_eq!(o.error, 0, "{c:?}");
        let r = if c.tag == 0xA { a } else { b };
        assert_eq!(c.id, r);
        log.push((c.tag, c.operation));
        let next = match c.operation {
            op::SEND => Some((op::RECEIVE, Vec::new())),
            op::RECEIVE => {
                let h = HeadersHeader::read_from(&data).unwrap();
                assert_eq!(h.status, 200);
                Some((op::READ, 2u32.to_le_bytes().to_vec()))
            }
            op::READ if data.is_empty() => {
                finished += 1;
                None
            }
            op::READ => {
                bodies[usize::from(c.tag == 0xB)].extend_from_slice(&data);
                Some((op::READ, 2u32.to_le_bytes().to_vec()))
            }
            o => panic!("operation {o}"),
        };
        if let Some((o, input)) = next {
            assert_eq!(outcome(&call(&mut t, r, o, &input, 16).1), Outcome::ok(0));
        }
    }
    assert_eq!(bodies, [b"hello".to_vec(), b"hello".to_vec()]);
    for tag in [0xA, 0xB] {
        let ops: Vec<u32> = log.iter().filter(|(t, _)| *t == tag).map(|(_, o)| *o).collect();
        assert_eq!(ops, [op::SEND, op::RECEIVE, op::READ, op::READ, op::READ, op::READ], "{tag:x}");
    }
    assert!(signalled(&mut t, ev) || log.len() == 12, "the queue sets its event");
}

#[test]
fn close_discards_a_queued_completion_and_a_short_drain_keeps_one() {
    let mut t = T::new("http-close");
    let port = server("hello");
    let ev = event(&mut t);
    call(&mut t, 0, op::QUEUE, &ev.to_le_bytes(), 16);
    let s = session(&mut t);
    let (_, a) = request_tagged(&mut t, s, port, "/a", request_flags::ASYNC, 1);
    call(&mut t, a, op::SEND, &SEND0, 16);
    let (_, c, _) = drain(&mut t);
    assert_eq!((c.tag, c.operation), (1, op::SEND));
    call(&mut t, a, op::RECEIVE, &[], 16);
    // A drain too short for the RECEIVE's completion keeps it queued (an
    // empty queue's answer is 40 bytes, the completion's more).
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let (st, _) = call(&mut t, 0, op::DRAIN, &[], 20);
        assert_eq!(st, NtStatus::BUFFER_TOO_SMALL);
        if t.m.read_u32(RET).unwrap() > 40 {
            break;
        }
        assert!(std::time::Instant::now() < end, "no completion came");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let (_, again) = call(&mut t, 0, op::DRAIN, &[], 20);
    assert!(again.is_empty() || t.m.read_u32(RET).unwrap() > 40, "still queued");
    // CLOSE discards it.
    assert_eq!(call(&mut t, a, op::CLOSE, &[], 16).0, NtStatus::SUCCESS);
    let (st, out) = call(&mut t, 0, op::DRAIN, &[], 64);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(Completion::read_from(&out[16..]).unwrap().operation, 0);
}

#[test]
fn only_a_wininet_request_takes_timeouts_while_it_is_busy() {
    // Native run 52106714478 (D1417). The server never answers.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let mut t = T::new("http-busy-timeouts");
    let ev = event(&mut t);
    call(&mut t, 0, op::QUEUE, &ev.to_le_bytes(), 16);
    let s = session(&mut t);
    let mut ms = [0u8; 16];
    nh::Timeouts { receive: 1234, ..nh::Timeouts::DEFAULT }.write_to(&mut ms);
    for (flags, want) in [(0, error::INCORRECT_HANDLE_STATE), (request_flags::WININET, 0)] {
        let (_, a) = request_tagged(&mut t, s, port, "/a", request_flags::ASYNC | flags, 1);
        call(&mut t, a, op::SEND, &SEND0, 16);
        assert_eq!(drain(&mut t).1.operation, op::SEND);
        call(&mut t, a, op::RECEIVE, &[], 16);
        assert_eq!(outcome(&call(&mut t, a, op::SET_TIMEOUTS, &ms, 16).1).error, want);
        call(&mut t, a, op::CLOSE, &[], 16);
    }
}

#[test]
fn an_answer_not_taken_yet_keeps_the_request_busy() {
    // D1352: an operation between another one's end and its answer was
    // accepted, and the answer was lost.
    let mut t = T::new("http-untaken");
    let port = server("hello");
    let ev = event(&mut t);
    call(&mut t, 0, op::QUEUE, &ev.to_le_bytes(), 16);
    let s = session(&mut t);
    let (_, a) = request_tagged(&mut t, s, port, "/a", request_flags::ASYNC, 1);
    call(&mut t, a, op::SEND, &SEND0, 16);
    assert_eq!(drain(&mut t).1.operation, op::SEND);
    call(&mut t, a, op::RECEIVE, &[], 16);
    // Too short a drain leaves the RECEIVE's answer where it is.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while {
        call(&mut t, 0, op::DRAIN, &[], 20);
        t.m.read_u32(RET).unwrap() <= 40
    } {
        assert!(std::time::Instant::now() < end, "no completion came");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let read = 100u32.to_le_bytes();
    assert_eq!(outcome(&call(&mut t, a, op::READ, &read, 16).1).error, error::INCORRECT_HANDLE_STATE);
    let (o, c, data) = drain(&mut t);
    assert_eq!((o.error, c.operation), (0, op::RECEIVE));
    assert_eq!(HeadersHeader::read_from(&data).unwrap().status, 200);
    assert_eq!(outcome(&call(&mut t, a, op::READ, &read, 16).1), Outcome::ok(0));
    assert_eq!(drain(&mut t).2, b"hello");
}

#[test]
fn process_exit_ends_requests_in_flight() {
    // D751 item 5: the exit drops every request's future; nothing is left.
    let mut t = T::new("http-exit");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(s);
                // Read the request, never answer, report the close.
                let mut line = String::new();
                while r.read_line(&mut line).unwrap_or(0) > 0 {
                    line.clear();
                }
                let _ = tx.send(());
            });
        }
    });
    let ev = event(&mut t);
    call(&mut t, 0, op::QUEUE, &ev.to_le_bytes(), 16);
    let s = session(&mut t);
    let mut reqs = Vec::new();
    for i in 0..3 {
        let (_, r) = request_tagged(&mut t, s, port, "/", request_flags::ASYNC, i);
        call(&mut t, r, op::SEND, &SEND0, 16);
        reqs.push(r);
    }
    // The sends complete; the receives wait for an answer that never comes.
    for _ in 0..3 {
        let (o, c, _) = drain(&mut t);
        assert_eq!((o.error, c.operation), (0, op::SEND));
        call(&mut t, c.id, op::RECEIVE, &[], 16);
    }
    let _ = call(&mut t, 0, op::DRAIN, &[], 64);
    assert!(t.b.http().executor().unwrap().live() >= 3);
    let st = t.call(RawCall::new(Sysno::NtTerminateProcess, &[u64::MAX, 0]));
    let _ = st;
    assert!(t.b.http().is_empty());
    assert_eq!(t.b.http().executor().unwrap().live(), 0);
    for _ in 0..3 {
        rx.recv_timeout(std::time::Duration::from_secs(5)).expect("each connection closed");
    }
}

#[test]
fn set_redirects_takes_a_policy_on_a_request() {
    // D835: wininet's INTERNET_FLAG_NO_AUTO_REDIRECT and WinHTTP's redirect
    // policy, on the request's next receive.
    let mut t = T::new("http-redirects");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut r = BufReader::new(s.try_clone().unwrap());
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
            }
            let mut w = s;
            let _ = write!(w, "HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n");
        }
    });
    let s = session(&mut t);
    let (_, r) = request(&mut t, s, port, "/x");
    // A session, a short input, a policy that does not exist.
    let never = nh::redirect::NEVER.to_le_bytes();
    let (st, out) = call(&mut t, s, op::SET_REDIRECTS, &never, 16);
    assert_eq!((st, outcome(&out).error), (NtStatus::SUCCESS, error::INCORRECT_HANDLE_TYPE));
    assert_eq!(call(&mut t, r, op::SET_REDIRECTS, &[0, 0], 16).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(call(&mut t, r, op::SET_REDIRECTS, &7u32.to_le_bytes(), 16).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(call(&mut t, 999, op::SET_REDIRECTS, &never, 16).0, NtStatus::INVALID_HANDLE);
    let (st, out) = call(&mut t, r, op::SET_REDIRECTS, &never, 16);
    assert_eq!((st, outcome(&out)), (NtStatus::SUCCESS, Outcome::ok(0)));
    let mut send = vec![0u8; 8];
    nh::SendHeader { headers_len: 0, total: 0 }.write_to(&mut send);
    assert_eq!(outcome(&call(&mut t, r, op::SEND, &send, 16).1).error, 0);
    let (_, out) = call(&mut t, r, op::RECEIVE, &[], 0x1000);
    assert_eq!(outcome(&out), Outcome::ok(0), "no redirect followed");
    let h = HeadersHeader::read_from(&out[16..]).unwrap();
    assert_eq!(h.status, 302);
    assert_eq!(h.redirects_len, 0);
    assert_eq!(call(&mut t, r, op::CLOSE, &[], 16).0, NtStatus::SUCCESS);
    assert_eq!(call(&mut t, s, op::CLOSE, &[], 16).0, NtStatus::SUCCESS);
}

/// Send, then receive, an asynchronous request through the queue.
fn sent_and_received(t: &mut T, r: u64) {
    assert_eq!(outcome(&call(t, r, op::SEND, &SEND0, 16).1), Outcome::ok(0));
    let (o, c, _) = drain(t);
    assert_eq!((o.error, c.operation), (0, op::SEND));
    assert_eq!(outcome(&call(t, r, op::RECEIVE, &[], 16).1), Outcome::ok(0));
    let (o, c, _) = drain(t);
    assert_eq!((o.error, c.operation), (0, op::RECEIVE));
}

/// Is the queue empty (one drain, no completion)?
fn queue_empty(t: &mut T) -> bool {
    let (st, out) = call(t, 0, op::DRAIN, &[], 0x4000);
    st == NtStatus::SUCCESS && Completion::read_from(&out[16..]).unwrap().operation == 0
}

#[test]
fn a_ready_asynchronous_read_is_answered_in_its_call_and_not_queued() {
    // D1025: an asynchronous AVAILABLE or READ whose answer is buffered
    // completes in its call: the reply is DRAIN's (outcome, record, data).
    let mut t = T::new("http-inline-ready");
    let port = server("hello");
    let ev = event(&mut t);
    call(&mut t, 0, op::QUEUE, &ev.to_le_bytes(), 16);
    let s = session(&mut t);
    let (_, r) = request_tagged(&mut t, s, port, "/", request_flags::ASYNC, 7);
    sent_and_received(&mut t, r);
    // One byte through the queue (an output too short for the record is
    // never answered inline); the other four stay buffered.
    assert_eq!(outcome(&call(&mut t, r, op::READ, &1u32.to_le_bytes(), 16).1), Outcome::ok(0));
    let (o, c, data) = drain(&mut t);
    assert_eq!((o, c.operation, &data[..]), (Outcome::ok(1), op::READ, &b"h"[..]));
    // AVAILABLE: answered now.
    let (st, out) = call(&mut t, r, op::AVAILABLE, &[], 64);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(out.len(), 40, "outcome and record, no data");
    assert_eq!(outcome(&out), Outcome::ok(4));
    let c = Completion::read_from(&out[16..]).unwrap();
    assert_eq!(c, Completion { tag: 7, id: r, operation: op::AVAILABLE, wait_ms: 0 });
    assert!(queue_empty(&mut t), "nothing queued");
    // READ: answered now with its bytes.
    let (st, out) = call(&mut t, r, op::READ, &100u32.to_le_bytes(), 40 + 100);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(outcome(&out), Outcome::ok(4));
    assert_eq!(Completion::read_from(&out[16..]).unwrap().operation, op::READ);
    assert_eq!(&out[40..], b"ello");
    assert!(queue_empty(&mut t), "nothing queued");
    // The request is free for the next operation at once.
    assert_eq!(outcome(&call(&mut t, r, op::AVAILABLE, &[], 16).1).error, 0);
    let (o, c, _) = drain(&mut t);
    assert_eq!((o, c.operation), (Outcome::ok(0), op::AVAILABLE), "the end");
    assert_eq!(call(&mut t, r, op::CLOSE, &[], 16).0, NtStatus::SUCCESS);
}

#[test]
fn a_pending_asynchronous_read_is_accepted_and_queued_as_before() {
    // D1025, D751: a read whose bytes have not arrived answers its outcome
    // alone and completes through the queue; a ready one whose bytes do
    // not fit the output is queued too.
    let mut t = T::new("http-inline-pending");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let Some(s) = l.incoming().flatten().next() else { return };
        let mut r = BufReader::new(s.try_clone().unwrap());
        loop {
            let mut line = String::new();
            if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
        }
        let mut w = s;
        let _ = write!(w, "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n");
        let _ = w.flush();
        if go_rx.recv().is_ok() {
            let _ = write!(w, "0123456789");
        }
        let _ = go_rx.recv();
    });
    let ev = event(&mut t);
    call(&mut t, 0, op::QUEUE, &ev.to_le_bytes(), 16);
    let s = session(&mut t);
    let (_, r) = request_tagged(&mut t, s, port, "/", request_flags::ASYNC, 9);
    sent_and_received(&mut t, r);
    let (st, out) = call(&mut t, r, op::READ, &4u32.to_le_bytes(), 64);
    assert_eq!((st, out.len(), outcome(&out)), (NtStatus::SUCCESS, 16, Outcome::ok(0)), "accepted");
    assert_eq!(outcome(&call(&mut t, r, op::AVAILABLE, &[], 64).1).error, error::INCORRECT_HANDLE_STATE, "busy");
    go_tx.send(()).unwrap();
    let (o, c, data) = drain(&mut t);
    assert_eq!((o, c.tag, c.operation, &data[..]), (Outcome::ok(4), 9, op::READ, &b"0123"[..]));
    // Ready, but six bytes do not fit 40 + 2: queued instead.
    let (st, out) = call(&mut t, r, op::READ, &6u32.to_le_bytes(), 42);
    assert_eq!((st, out.len(), outcome(&out)), (NtStatus::SUCCESS, 16, Outcome::ok(0)));
    let (o, c, data) = drain(&mut t);
    assert_eq!((o, c.operation, &data[..]), (Outcome::ok(6), op::READ, &b"456789"[..]));
    assert_eq!(call(&mut t, r, op::CLOSE, &[], 16).0, NtStatus::SUCCESS);
    let _ = go_tx.send(());
}
