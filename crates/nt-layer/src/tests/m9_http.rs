//! M9 Task 46 follow-up (D750): winhttp's host objects through
//! `MinwineHttp`, against a std loopback server; no network. Calls go
//! through the real decoder over mock memory. Without an executor, a
//! request parks briefly between polls (D750 item 3); the reactor's polls
//! and timeouts are covered by the guest case `t46_winhttp`.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use nt_types::abi::Plain;
use nt_types::http::{self as nh, HeadersHeader, Outcome, error, op};

use super::*;

const IN: u64 = BUF;
const OUTB: u64 = BUF + 0x8000;
const RET: u64 = OUT + 8;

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
    let host = b"127.0.0.1";
    let mut input = vec![0u8; 32];
    nh::RequestHeader {
        flags,
        port: u32::from(port),
        version: 11,
        host_len: host.len() as u32,
        verb_len: 3,
        object_len: object.len() as u32,
        referrer_len: 0,
        accept_len: 0,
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
    let mut bad = vec![0u8; 32];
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
