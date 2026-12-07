//! winhttp's requests as futures on the real reactor (D751), through the
//! gateway and `MinwineHttp`, against std loopback servers (no network):
//! many requests in flight with every future polled on the reactor's
//! thread and no thread per request; a timeout on a reactor timer;
//! `CLOSE` mid-body; the process's exit with requests in flight.

use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Instant;

use nt_types::http::{self as nh, Completion, Outcome, error, op, request_flags};

use super::*;

const HIN: u64 = BUFS;
const HOUT: u64 = BUFS + 0x1_0000;
const HRET: u64 = OUT + 0x800;
const HOUT_LEN: u32 = 0x2_0000;

impl P {
    /// One `MinwineHttp` call: its status and output up to the length set.
    fn http(&self, object: u64, operation: u32, input: &[u8], out_len: u32) -> (NtStatus, Vec<u8>) {
        self.mem.write(HIN, input).unwrap();
        self.mem.write_u32(HRET, 0).unwrap();
        let a = [object, u64::from(operation), HIN, input.len() as u64, HOUT, u64::from(out_len), HRET];
        let s = self.call(Sysno::MinwineHttp, &a);
        let n = self.mem.read_u32(HRET).unwrap().min(out_len);
        let mut out = vec![0u8; n as usize];
        self.mem.read(HOUT, &mut out).unwrap();
        (s, out)
    }

    fn http_session(&self) -> u64 {
        let mut input = vec![0u8; 32];
        nh::SessionHeader { proxy: nh::proxy::DIRECT, timeouts: nh::Timeouts::DEFAULT, ..Default::default() }
            .write_to(&mut input);
        let (s, out) = self.http(0, op::OPEN_SESSION, &input, 24);
        assert_eq!(s, NtStatus::SUCCESS);
        u64::from_le_bytes(out[16..24].try_into().unwrap())
    }

    fn http_request(&self, session: u64, port: u16, flags: u32, tag: u64) -> u64 {
        let host = b"127.0.0.1";
        let mut input = vec![0u8; 40];
        nh::RequestHeader {
            flags,
            port: u32::from(port),
            version: 11,
            host_len: host.len() as u32,
            verb_len: 3,
            object_len: 1,
            tag,
            ..Default::default()
        }
        .write_to(&mut input);
        input.extend_from_slice(host);
        input.extend_from_slice(b"GET/");
        let (s, out) = self.http(session, op::OPEN_REQUEST, &input, 24);
        assert_eq!((s, Outcome::read_from(&out).unwrap().error), (NtStatus::SUCCESS, 0));
        u64::from_le_bytes(out[16..24].try_into().unwrap())
    }

    /// An auto-reset event registered as the completion queue's.
    fn http_queue(&self) -> Handle {
        let s = self.call(Sysno::NtCreateEvent, &[OUT, event::ALL_ACCESS as u64, 0, event::SYNCHRONIZATION as u64, 0]);
        assert_eq!(s, NtStatus::SUCCESS);
        let e = Handle(self.mem.read_u64(OUT).unwrap());
        assert_eq!(self.http(0, op::QUEUE, &e.0.to_le_bytes(), 16).0, NtStatus::SUCCESS);
        e
    }

    /// The oldest completion, waiting on the event for one.
    fn http_next(&self, e: Handle) -> (Outcome, Completion, Vec<u8>) {
        let end = Instant::now() + LIMIT;
        loop {
            let (s, out) = self.http(0, op::DRAIN, &[], HOUT_LEN);
            assert_eq!(s, NtStatus::SUCCESS);
            let c = Completion::read_from(&out[16..]).unwrap();
            if c.operation != 0 {
                return (Outcome::read_from(&out).unwrap(), c, out[40..].to_vec());
            }
            assert_eq!(c.wait_ms, 0, "the reactor runs everything: no turns");
            assert!(Instant::now() < end, "no completion came");
            assert_eq!(self.wait(e), NtStatus::SUCCESS);
        }
    }

    fn http_exec(&self) -> Arc<nt_layer::http::Exec> {
        self.gw.with_nt_layer(|nt| nt.http().executor().cloned()).unwrap()
    }

    /// Outstanding polls and timeouts of the reactor.
    fn polls(&self) -> usize {
        self.reactor().shared.polls.load(Ordering::Acquire)
    }
}

/// Answers each connection with a 20000-byte body (`stall`: a head and 10
/// bytes of it, then nothing) and reports each connection's end.
fn server(stall: bool) -> (u16, mpsc::Receiver<()>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                while r.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
                    line.clear();
                }
                let mut w = s;
                let _ = w.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 20000\r\n\r\n");
                if stall {
                    let _ = w.write_all(b"0123456789");
                } else {
                    let _ = w.write_all(&[b'x'; 20000]);
                }
                let _ = w.set_read_timeout(Some(Duration::from_secs(30)));
                let mut sink = [0u8; 64];
                while matches!(w.read(&mut sink), Ok(n) if n > 0) {}
                let _ = tx.send(());
            });
        }
    });
    (port, rx)
}

/// A server that reads each request and never answers.
fn silent_server() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            std::thread::spawn(move || {
                let mut r = BufReader::new(s);
                let mut line = String::new();
                while r.read_line(&mut line).unwrap_or(0) > 0 {
                    line.clear();
                }
            });
        }
    });
    port
}

fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + LIMIT;
    while !f() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn many_asynchronous_requests_share_the_reactor_thread() {
    if !ring_available() {
        return;
    }
    // D751: 64 requests in flight at once complete correctly; every future
    // is polled on one thread, the reactor's; none needed a turn on a
    // waiting thread, a lookup thread, or a thread of its own.
    const N_REQ: u64 = 64;
    let p = P::new("http-many");
    let (port, ended) = server(false);
    let e = p.http_queue();
    let s = p.http_session();
    let reqs: Vec<u64> = (0..N_REQ).map(|i| p.http_request(s, port, request_flags::ASYNC, i)).collect();
    let send = [0u8; 8];
    for &r in &reqs {
        let (st, out) = p.http(r, op::SEND, &send, 16);
        assert_eq!((st, Outcome::read_from(&out).unwrap()), (NtStatus::SUCCESS, Outcome::ok(0)));
    }
    let mut got = vec![0usize; N_REQ as usize];
    let mut order: Vec<Vec<u32>> = vec![Vec::new(); N_REQ as usize];
    let mut finished = 0;
    while finished < N_REQ {
        let (o, c, data) = p.http_next(e);
        assert_eq!(o.error, 0, "{c:?}");
        let i = c.tag as usize;
        assert_eq!(c.id, reqs[i]);
        order[i].push(c.operation);
        let next = match c.operation {
            op::SEND => Some((op::RECEIVE, Vec::new())),
            op::RECEIVE => Some((op::READ, 8192u32.to_le_bytes().to_vec())),
            op::READ if data.is_empty() => {
                finished += 1;
                None
            }
            op::READ => {
                got[i] += data.len();
                Some((op::READ, 8192u32.to_le_bytes().to_vec()))
            }
            other => panic!("operation {other}"),
        };
        if let Some((o, input)) = next {
            let (st, out) = p.http(c.id, o, &input, 16);
            assert_eq!((st, Outcome::read_from(&out).unwrap().error), (NtStatus::SUCCESS, 0));
        }
    }
    assert!(got.iter().all(|&n| n == 20000), "{got:?}");
    for o in &order {
        assert_eq!(o[..2], [op::SEND, op::RECEIVE]);
        assert!(o[2..].iter().all(|&x| x == op::READ));
    }
    let x = p.http_exec();
    let polled_on = x.stats.poll_threads();
    let refused = x.stats.refused.load(Ordering::Relaxed);
    let lookups = x.stats.lookups.load(Ordering::Relaxed);
    let most = x.stats.most_live.load(Ordering::Relaxed);
    eprintln!(
        "D751 many: {N_REQ} requests, tasks polled on {polled_on} thread(s), most tasks alive {most}, \
         polls {} posts {} refused {refused} lookup threads {lookups}",
        x.stats.polls.load(Ordering::Relaxed),
        x.stats.posts.load(Ordering::Relaxed),
    );
    assert_eq!(polled_on, 1, "every future on the reactor's thread");
    assert_eq!(refused, 0, "no work waited for a turn on a guest thread");
    assert_eq!(lookups, 0, "a literal needs no lookup thread");
    assert!(most >= N_REQ as usize, "all in flight at once");
    for &r in &reqs {
        assert_eq!(p.http(r, op::CLOSE, &[], 16).0, NtStatus::SUCCESS);
    }
    for _ in 0..N_REQ {
        ended.recv_timeout(LIMIT).expect("each connection closed");
    }
    wait_until("every task gone", || x.live() == 0);
    wait_until("every poll gone", || p.polls() == 0);
}

#[test]
fn a_receive_timeout_is_a_reactor_timeout() {
    if !ring_available() {
        return;
    }
    let p = P::new("http-timeout");
    let port = silent_server();
    let s = p.http_session();
    let r = p.http_request(s, port, 0, 0);
    let t = nh::Timeouts { receive: 200, ..nh::Timeouts::DEFAULT };
    let mut rec = [0u8; 16];
    t.write_to(&mut rec);
    assert_eq!(p.http(r, op::SET_TIMEOUTS, &rec, 16).0, NtStatus::SUCCESS);
    let (_, out) = p.http(r, op::SEND, &[0u8; 8], 16);
    assert_eq!(Outcome::read_from(&out).unwrap(), Outcome::ok(0));
    let t0 = Instant::now();
    let (_, out) = p.http(r, op::RECEIVE, &[], 16);
    assert_eq!(Outcome::read_from(&out).unwrap().error, error::TIMEOUT);
    let took = t0.elapsed();
    assert!(took >= Duration::from_millis(200) && took < Duration::from_secs(2), "{took:?}");
    let x = p.http_exec();
    assert_eq!(x.stats.refused.load(Ordering::Relaxed), 0, "the timer was the reactor's");
    assert_eq!(x.stats.poll_threads(), 1);
    p.http(r, op::CLOSE, &[], 16);
    wait_until("every poll gone", || p.polls() == 0);
}

#[test]
fn close_mid_body_drops_the_future_and_its_polls() {
    if !ring_available() {
        return;
    }
    let p = P::new("http-close");
    let (port, ended) = server(true);
    let e = p.http_queue();
    let s = p.http_session();
    let r = p.http_request(s, port, request_flags::ASYNC, 7);
    p.http(r, op::SEND, &[0u8; 8], 16);
    assert_eq!(p.http_next(e).1.operation, op::SEND);
    p.http(r, op::RECEIVE, &[], 16);
    assert_eq!(p.http_next(e).1.operation, op::RECEIVE);
    p.http(r, op::READ, &100u32.to_le_bytes(), 16);
    let (_, c, data) = p.http_next(e);
    assert_eq!((c.operation, data.as_slice()), (op::READ, &b"0123456789"[..]));
    // The next read waits for bytes that never come; CLOSE ends it.
    p.http(r, op::READ, &100u32.to_le_bytes(), 16);
    std::thread::sleep(Duration::from_millis(50));
    assert!(p.polls() >= 1, "the read's poll is armed");
    assert_eq!(p.http(r, op::CLOSE, &[], 16).0, NtStatus::SUCCESS);
    ended.recv_timeout(LIMIT).expect("the connection closed");
    let x = p.http_exec();
    wait_until("every task gone", || x.live() == 0);
    wait_until("every poll gone", || p.polls() == 0);
    // Nothing was queued for the closed request.
    let (_, out) = p.http(0, op::DRAIN, &[], 64);
    assert_eq!(Completion::read_from(&out[16..]).unwrap().operation, 0);
}

#[test]
fn the_process_exit_ends_requests_in_flight() {
    if !ring_available() {
        return;
    }
    let p = P::new("http-exit");
    let (port, ended) = server(true);
    let e = p.http_queue();
    let s = p.http_session();
    for i in 0..4 {
        let r = p.http_request(s, port, request_flags::ASYNC, i);
        p.http(r, op::SEND, &[0u8; 8], 16);
    }
    // The queue is the process's, so one request's completion may come
    // before another's earlier phase: drive each request by what arrives.
    // Each ends with a second read that waits for bytes that never come.
    let mut reads = 0;
    while reads < 4 {
        let (_, c, _) = p.http_next(e);
        match c.operation {
            op::SEND => p.http(c.id, op::RECEIVE, &[], 16),
            op::RECEIVE => p.http(c.id, op::READ, &100u32.to_le_bytes(), 16),
            op::READ => {
                reads += 1;
                p.http(c.id, op::READ, &100u32.to_le_bytes(), 16)
            }
            o => panic!("unexpected completion {o}"),
        };
    }
    let x = p.http_exec();
    assert!(x.live() >= 4);
    match p.gw.call(p.ctx, &RawCall::new(Sysno::NtTerminateProcess, &[u64::MAX, 0])) {
        gateway::Completion::ExitProcess(_) => {}
        c => panic!("{c:?}"),
    }
    assert_eq!(x.live(), 0, "every future dropped");
    for _ in 0..4 {
        ended.recv_timeout(LIMIT).expect("each connection closed");
    }
    wait_until("every poll gone", || p.polls() == 0);
    assert!(p.gw.with_nt_layer(|nt| nt.http().is_empty()));
}
