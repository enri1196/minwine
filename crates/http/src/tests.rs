//! Host tests against local servers only (no network; CI has none): a
//! loopback HTTP/1.1 server, a TLS server with a test CA generated here
//! (rcgen), and a proxy. A [`Reactor`] with one thread that runs every
//! task (its polls and timeouts wait on helper threads) stands in for the
//! NT layer's io_uring reactor; [`NoReactor`] refuses everything, so the
//! waiting thread takes turns (D751 item 1).

use crate::proxy::{Proxy, Server};
use crate::request::{Answer, Fail, Op, Redirects, Request, Session, Target};
use crate::rt::{Exec, Reactor, Sink};
use crate::url::{Escape, Url, request_target};
use nt_types::http::{Timeouts, error, secure};
use rcgen::{CertificateParams, CertifiedIssuer, DnType, KeyPair};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// One thread runs every posted job and every sink, as the io_uring
/// reactor's thread does; each poll and timeout waits on a helper thread.
#[derive(Debug)]
struct TestReactor {
    tx: Mutex<mpsc::Sender<Sink>>,
    next: AtomicU64,
    gone: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    sleeps: AtomicU64,
}

impl TestReactor {
    fn new() -> Arc<TestReactor> {
        let (tx, rx) = mpsc::channel::<Sink>();
        thread::Builder::new()
            .name("test-reactor".into())
            .spawn(move || {
                for job in rx {
                    job();
                }
            })
            .unwrap();
        Arc::new(TestReactor {
            tx: Mutex::new(tx),
            next: AtomicU64::new(1),
            gone: Mutex::default(),
            sleeps: AtomicU64::new(0),
        })
    }

    fn arm(&self, run: impl FnOnce(&AtomicBool) + Send + 'static, sink: Sink) -> Option<u64> {
        let key = self.next.fetch_add(1, Ordering::Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        self.gone.lock().unwrap().insert(key, stop.clone());
        let tx = self.tx.lock().unwrap().clone();
        thread::spawn(move || {
            run(&stop);
            let _ = tx.send(sink);
        });
        Some(key)
    }
}

impl Reactor for TestReactor {
    fn poll_once(&self, fd: Arc<OwnedFd>, interest: u32, sink: Sink) -> Option<u64> {
        self.arm(
            move |stop| {
                while !stop.load(Ordering::Acquire) {
                    match sys::ip::poll_wait(fd.as_fd(), interest, 20) {
                        Ok(0) => continue,
                        _ => break,
                    }
                }
            },
            sink,
        )
    }

    fn sleep_once(&self, after: Duration, sink: Sink) -> Option<u64> {
        self.sleeps.fetch_add(1, Ordering::Relaxed);
        let end = Instant::now() + after;
        self.arm(
            move |stop| {
                while !stop.load(Ordering::Acquire) && Instant::now() < end {
                    thread::sleep(Duration::from_millis(2).min(end.saturating_duration_since(Instant::now())));
                }
            },
            sink,
        )
    }

    fn remove(&self, key: u64) {
        if let Some(s) = self.gone.lock().unwrap().remove(&key) {
            s.store(true, Ordering::Release);
        }
    }

    fn post(&self, job: Sink) -> bool {
        self.tx.lock().unwrap().send(job).is_ok()
    }
}

/// A reactor that refuses everything: no ring (D751 item 1).
#[derive(Debug)]
struct NoReactor;

impl Reactor for NoReactor {
    fn poll_once(&self, _: Arc<OwnedFd>, _: u32, _: Sink) -> Option<u64> {
        None
    }
    fn sleep_once(&self, _: Duration, _: Sink) -> Option<u64> {
        None
    }
    fn remove(&self, _: u64) {}
    fn post(&self, _: Sink) -> bool {
        false
    }
}

fn exec() -> Arc<Exec> {
    Exec::new(TestReactor::new())
}

/// Wait for `rx`, taking turns while the executor needs them.
fn wait<T>(exec: &Exec, rx: &mpsc::Receiver<T>) -> T {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok(v) => return v,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                assert!(Instant::now() < end, "an operation did not end");
                if exec.needs_turns() {
                    exec.turn();
                }
            }
            Err(e) => panic!("{e}"),
        }
    }
}

/// Run `op` on `req` as a task; the request back with the answer.
fn run(exec: &Arc<Exec>, mut req: Request, op: Op) -> (Request, Result<Answer, Fail>) {
    let (tx, rx) = mpsc::channel();
    let e = exec.clone();
    exec.spawn(async move {
        let r = req.perform(&e, op).await;
        let _ = tx.send((req, r));
    });
    wait(exec, &rx)
}

/// A request the test server got: its head and body.
#[derive(Debug, Default)]
struct Got {
    line: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn read_request(r: &mut impl BufRead) -> Option<Got> {
    let mut g = Got::default();
    r.read_line(&mut g.line).ok()?;
    if g.line.is_empty() {
        return None;
    }
    loop {
        let mut l = String::new();
        r.read_line(&mut l).ok()?;
        let l = l.trim_end().to_string();
        if l.is_empty() {
            break;
        }
        let (n, v) = l.split_once(':')?;
        g.headers.push((n.trim().to_ascii_lowercase(), v.trim().to_string()));
    }
    let len = g.headers.iter().find(|(n, _)| n == "content-length").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    g.body = vec![0; len];
    r.read_exact(&mut g.body).ok()?;
    Some(g)
}

/// The test server's answers, by path.
fn answer(g: &Got, w: &mut impl Write) {
    let path = g.line.split(' ').nth(1).unwrap_or("/").to_string();
    let path =
        path.rsplit_once("://").map_or(path.clone(), |(_, rest)| rest[rest.find('/').unwrap_or(0)..].to_string());
    let simple = |w: &mut dyn Write, status: &str, extra: &str, body: &[u8]| {
        // One write: `write!` on a socket sends each piece on its own, and a
        // client could then see the headers before the body.
        let mut out = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}\r\n", body.len()).into_bytes();
        out.extend_from_slice(body);
        let _ = w.write_all(&out);
    };
    match path.as_str() {
        "/plain" => simple(w, "200 OK", "Content-Type: text/plain\r\nX-Twice: a\r\nX-Twice: b\r\n", b"hello"),
        "/chunked" => {
            let _ = w.write_all(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n",
            );
        }
        "/big" => {
            let body: Vec<u8> = (0..1_000_000u32).map(|i| (i % 251) as u8).collect();
            simple(w, "200 OK", "", &body);
        }
        "/redirect" => simple(w, "302 Found", "Location: plain\r\n", b""),
        "/redirect307" => simple(w, "307 Temporary Redirect", "Location: echo\r\n", b""),
        "/loop" => simple(w, "302 Found", "Location: /loop\r\n", b""),
        "/teapot" => simple(w, "418 I'm a little teapot", "", b"short and stout"),
        "/slow" => {
            thread::sleep(Duration::from_millis(1500));
            simple(w, "200 OK", "", b"late");
        }
        "/cut" => {
            let _ = w.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n0123456789");
        }
        "/garbage" => {
            let _ = w.write_all(b"NOT HTTP AT ALL\r\n\r\n");
        }
        "/echo" => {
            let mut body = format!("{}\n", g.line.trim_end()).into_bytes();
            for (n, v) in &g.headers {
                body.extend_from_slice(format!("{n}: {v}\n").as_bytes());
            }
            body.extend_from_slice(b"\n");
            body.extend_from_slice(&g.body);
            simple(w, "200 OK", "", &body);
        }
        _ => simple(w, "404 Not Found", "", b""),
    }
    let _ = w.flush();
}

fn serve_conn(s: TcpStream) {
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut w = s;
    if let Some(g) = read_request(&mut r) {
        answer(&g, &mut w);
    }
}

/// A plain HTTP server on loopback; its port.
fn http_server() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    thread::spawn(move || {
        for s in l.incoming().flatten() {
            thread::spawn(move || serve_conn(s));
        }
    });
    port
}

/// A test CA and a server certificate signed by it.
struct Pki {
    ca_der: Vec<u8>,
    server: Arc<rustls::ServerConfig>,
}

fn pki(names: &[&str], expired: bool) -> Pki {
    let ca_key = KeyPair::generate().unwrap();
    let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    ca.distinguished_name.push(DnType::CommonName, "minwine test CA");
    let issuer = CertifiedIssuer::self_signed(ca, ca_key).unwrap();
    let key = KeyPair::generate().unwrap();
    let mut leaf = CertificateParams::new(names.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
    if expired {
        leaf.not_before = rcgen::date_time_ymd(2000, 1, 1);
        leaf.not_after = rcgen::date_time_ymd(2001, 1, 1);
    }
    let cert = leaf.signed_by(&key, &issuer).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let server = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into()))
        .unwrap();
    Pki { ca_der: issuer.der().to_vec(), server: Arc::new(server) }
}

/// A TLS server on loopback; its port.
fn tls_server(cfg: Arc<rustls::ServerConfig>) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    thread::spawn(move || {
        for s in l.incoming().flatten() {
            let cfg = cfg.clone();
            thread::spawn(move || {
                let conn = rustls::ServerConnection::new(cfg).unwrap();
                let mut tls = rustls::StreamOwned::new(conn, s);
                let mut r = BufReader::new(&mut tls);
                if let Some(g) = read_request(&mut r) {
                    let mut out = Vec::new();
                    answer(&g, &mut out);
                    let _ = tls.write_all(&out);
                    tls.conn.send_close_notify();
                    let _ = tls.flush();
                }
            });
        }
    });
    port
}

/// A proxy: absolute-form requests are answered as the HTTP server
/// would (and noted), `CONNECT` is tunnelled to `127.0.0.1:<port>`.
fn proxy_server(seen: Arc<Mutex<Vec<String>>>) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    thread::spawn(move || {
        for s in l.incoming().flatten() {
            let seen = seen.clone();
            thread::spawn(move || {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let Some(g) = read_request(&mut r) else { return };
                seen.lock().unwrap().push(g.line.trim_end().to_string());
                let mut w = s;
                if g.line.starts_with("CONNECT ") {
                    let target = g.line.split(' ').nth(1).unwrap().to_string();
                    let port: u16 = target.rsplit_once(':').unwrap().1.parse().unwrap();
                    let up = TcpStream::connect(("127.0.0.1", port)).unwrap();
                    let _ = w.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
                    let (mut a, mut b) = (up.try_clone().unwrap(), w.try_clone().unwrap());
                    let mut rest = r.buffer().to_vec();
                    let _ = a.write_all(&rest);
                    rest.clear();
                    let t = thread::spawn(move || {
                        let _ = std::io::copy(&mut r, &mut a);
                    });
                    let mut up2 = up;
                    let _ = std::io::copy(&mut up2, &mut b);
                    let _ = b.shutdown(std::net::Shutdown::Both);
                    let _ = t.join();
                } else {
                    answer(&g, &mut w);
                }
            });
        }
    });
    port
}

fn target(secure: bool, host: &str, port: u16, verb: &str, object: &str) -> Target {
    Target {
        secure,
        host: host.into(),
        port,
        verb: verb.into(),
        object: object.into(),
        escape: Escape::default(),
        ..Target::default()
    }
}

fn session() -> Arc<Session> {
    Arc::new(Session::new(Some("minwine-test/1".into()), Proxy::direct(), Timeouts::DEFAULT).without_host_roots())
}

/// Send, receive and read the whole body, as one future.
async fn fetch_on(exec: &Arc<Exec>, r: &mut Request, headers: &str, body: &[u8]) -> Result<Vec<u8>, Fail> {
    r.perform(exec, Op::Send { headers: headers.into(), body: body.to_vec(), more: 0 }).await?;
    r.perform(exec, Op::Receive).await?;
    let mut all = Vec::new();
    loop {
        let Answer::Available(n) = r.perform(exec, Op::Available).await? else { unreachable!() };
        let Answer::Read(chunk) = r.perform(exec, Op::Read { max: (n as usize).clamp(1, 4096) }).await? else {
            unreachable!()
        };
        if chunk.is_empty() {
            assert_eq!(n, 0);
            return Ok(all);
        }
        all.extend_from_slice(&chunk);
    }
}

/// [`fetch_on`] on a fresh executor.
fn fetch_with(
    exec: &Arc<Exec>,
    s: &Arc<Session>,
    t: Target,
    headers: &str,
    body: &[u8],
) -> Result<(Request, Vec<u8>), Fail> {
    let mut r = Request::open(s.clone(), t).map_err(Fail::err)?;
    let (tx, rx) = mpsc::channel();
    let e = exec.clone();
    let (headers, body) = (headers.to_string(), body.to_vec());
    exec.spawn(async move {
        let got = fetch_on(&e, &mut r, &headers, &body).await;
        let _ = tx.send((r, got));
    });
    let (r, got) = wait(exec, &rx);
    got.map(|b| (r, b))
}

fn fetch(s: &Arc<Session>, t: Target, headers: &str, body: &[u8]) -> Result<(Request, Vec<u8>), Fail> {
    fetch_with(&exec(), s, t, headers, body)
}

#[test]
fn plain_get_and_headers() {
    let port = http_server();
    let (r, body) = fetch(&session(), target(false, "127.0.0.1", port, "GET", "/plain"), "", b"").unwrap();
    assert_eq!(body, b"hello");
    let h = r.head().unwrap();
    assert_eq!((h.status, h.version, h.reason.as_str()), (200, (1, 1), "OK"));
    let twice: Vec<_> = h.headers.iter().filter(|(n, _)| n == "x-twice").map(|(_, v)| v.as_str()).collect();
    assert_eq!(twice, ["a", "b"]);
    assert!(r.request_text().starts_with("GET /plain HTTP/1.1\r\n"));
    assert!(r.request_text().contains(&format!("Host: 127.0.0.1:{port}\r\n")));
    assert!(r.request_text().contains("User-Agent: minwine-test/1\r\n"));
}

#[test]
fn only_a_wininet_request_is_sent_again_before_its_body_was_read() {
    // Native run 52106714478 (D1417).
    let port = http_server();
    let e = exec();
    for resend in [false, true] {
        let t = Target { resend, ..target(false, "127.0.0.1", port, "GET", "/cut") };
        let r = Request::open(session(), t).unwrap();
        let send = Op::Send { headers: String::new(), body: Vec::new(), more: 0 };
        let (r, _) = run(&e, r, send.clone());
        let (r, got) = run(&e, r, Op::Receive);
        assert_eq!(got, Ok(Answer::Received(0)));
        let (r, got) = run(&e, r, send);
        if !resend {
            assert_eq!(got, Err(Fail::err(error::INCORRECT_HANDLE_STATE)));
            continue;
        }
        assert_eq!(got, Ok(Answer::Sent(0)));
        let (r, got) = run(&e, r, Op::Receive);
        assert_eq!(got, Ok(Answer::Received(0)));
        assert_eq!(run(&e, r, Op::Read { max: 4 }).1, Ok(Answer::Read(b"0123".to_vec())));
    }
}

#[test]
fn a_body_that_is_cut_off_never_looks_ended() {
    // D1352: the read after the failed one answered the end of the body.
    let port = http_server();
    let e = exec();
    let r = Request::open(session(), target(false, "127.0.0.1", port, "GET", "/cut")).unwrap();
    let send = Op::Send { headers: String::new(), body: Vec::new(), more: 0 };
    let (r, _) = run(&e, r, send.clone());
    let (mut r, got) = run(&e, r, Op::Receive);
    assert_eq!(got, Ok(Answer::Received(0)));
    let mut all = Vec::new();
    let error = loop {
        let (back, got) = run(&e, r, Op::Read { max: 4 });
        r = back;
        match got {
            Ok(Answer::Read(b)) if !b.is_empty() => all.extend(b),
            other => break other,
        }
    };
    assert_eq!(all, b"0123456789");
    assert_eq!(error, Err(Fail::err(error::CONNECTION_ERROR)));
    for op in [Op::Read { max: 4 }, Op::Available] {
        let (back, got) = run(&e, r, op);
        r = back;
        assert_eq!(got, Err(Fail::err(error::CONNECTION_ERROR)));
    }
    // The request can be sent again.
    let (r, got) = run(&e, r, send);
    assert_eq!(got, Ok(Answer::Sent(0)));
    assert_eq!(run(&e, r, Op::Receive).1, Ok(Answer::Received(0)));
}

#[test]
fn chunked_and_reason_phrase() {
    let port = http_server();
    let (_, body) = fetch(&session(), target(false, "127.0.0.1", port, "GET", "/chunked"), "", b"").unwrap();
    assert_eq!(body, b"hello world");
    let (r, _) = fetch(&session(), target(false, "127.0.0.1", port, "GET", "/teapot"), "", b"").unwrap();
    assert_eq!(r.head().unwrap().status, 418);
    assert_eq!(r.head().unwrap().reason, "I'm a little teapot");
}

#[test]
fn large_body_in_pieces() {
    let port = http_server();
    let (_, body) = fetch(&session(), target(false, "127.0.0.1", port, "GET", "/big"), "", b"").unwrap();
    assert_eq!(body.len(), 1_000_000);
    assert!(body.iter().enumerate().all(|(i, &b)| b == (i % 251) as u8));
}

#[test]
fn post_with_extra_headers() {
    let port = http_server();
    let (_, body) = fetch(
        &session(),
        target(false, "localhost", port, "POST", "/echo"),
        "Content-Type: application/json\r\nX-One: 1\r\n",
        b"{\"a\":1}",
    )
    .unwrap();
    let text = String::from_utf8(body).unwrap();
    assert!(text.starts_with("POST /echo HTTP/1.1\n"), "{text}");
    assert!(text.contains(&format!("host: localhost:{port}\n")));
    assert!(text.contains("content-type: application/json\n"));
    assert!(text.contains("x-one: 1\n"));
    assert!(text.contains("content-length: 7\n"));
    assert!(text.ends_with("\n\n{\"a\":1}"));
    let bad = fetch(&session(), target(false, "localhost", port, "GET", "/echo"), "no colon here", b"");
    assert_eq!(bad.err(), Some(Fail::err(error::INVALID_PARAMETER)));
}

#[test]
fn a_body_written_after_the_send() {
    // D962: WinHttpSendRequest declares 7 bytes and gives 2; WinHttpWriteData
    // gives the rest; the server gets one body of the declared length.
    let port = http_server();
    let e = exec();
    let r = Request::open(session(), target(false, "127.0.0.1", port, "POST", "/echo")).unwrap();
    let state = Fail::err(error::INCORRECT_HANDLE_STATE);
    assert_eq!(r.check(&Op::Write { data: b"x".to_vec() }), Err(state));
    let (r, a) = run(&e, r, Op::Send { headers: String::new(), body: b"ab".to_vec(), more: 5 });
    assert_eq!(a, Ok(Answer::Sent(2)));
    assert_eq!(r.check(&Op::Write { data: b"too long".to_vec() }), Err(Fail::err(error::INVALID_PARAMETER)));
    let (r, a) = run(&e, r, Op::Write { data: b"cde".to_vec() });
    assert_eq!(a, Ok(Answer::Written(3)));
    let (r, a) = run(&e, r, Op::Write { data: b"fg".to_vec() });
    assert_eq!(a, Ok(Answer::Written(2)));
    assert_eq!(r.check(&Op::Write { data: b"h".to_vec() }), Err(state));
    let (r, a) = run(&e, r, Op::Receive);
    assert_eq!(a, Ok(Answer::Received(0)));
    let (_, a) = run(&e, r, Op::Read { max: 4096 });
    let Ok(Answer::Read(body)) = a else { panic!("{a:?}") };
    let text = String::from_utf8(body).unwrap();
    assert!(text.contains("content-length: 7\n"), "{text}");
    assert!(text.ends_with("\n\nabcdefg"), "{text}");
    // A 307 sends the whole body again, the written bytes included.
    let r = Request::open(session(), target(false, "127.0.0.1", port, "POST", "/redirect307")).unwrap();
    let (r, a) = run(&e, r, Op::Send { headers: String::new(), body: Vec::new(), more: 3 });
    assert_eq!(a, Ok(Answer::Sent(0)));
    let (r, a) = run(&e, r, Op::Write { data: b"xyz".to_vec() });
    assert_eq!(a, Ok(Answer::Written(3)));
    let (r, a) = run(&e, r, Op::Receive);
    assert_eq!(a, Ok(Answer::Received(1)));
    let (_, a) = run(&e, r, Op::Read { max: 4096 });
    let Ok(Answer::Read(body)) = a else { panic!("{a:?}") };
    let text = String::from_utf8(body).unwrap();
    assert!(text.starts_with("POST /echo HTTP/1.1\n"), "{text}");
    assert!(text.ends_with("\n\nxyz"), "{text}");
}

#[test]
fn redirects_followed_and_bounded() {
    let port = http_server();
    let (r, body) = fetch(&session(), target(false, "127.0.0.1", port, "GET", "/redirect"), "", b"").unwrap();
    assert_eq!(body, b"hello");
    assert_eq!(r.redirects(), [format!("http://127.0.0.1:{port}/plain")]);
    let looped = fetch(&session(), target(false, "127.0.0.1", port, "GET", "/loop"), "", b"");
    assert_eq!(looped.err(), Some(Fail::err(error::REDIRECT_FAILED)));
}

#[test]
fn a_request_that_follows_no_redirect_answers_the_redirect() {
    // D835: wininet's INTERNET_FLAG_NO_AUTO_REDIRECT, WinHTTP's
    // WINHTTP_OPTION_REDIRECT_POLICY_NEVER.
    let port = http_server();
    let e = exec();
    let mut r = Request::open(session(), target(false, "127.0.0.1", port, "GET", "/redirect")).unwrap();
    r.redirect_policy = Redirects::Never;
    let (r, a) = run(&e, r, Op::Send { headers: String::new(), body: Vec::new(), more: 0 });
    a.unwrap();
    let (r, a) = run(&e, r, Op::Receive);
    assert_eq!(a, Ok(Answer::Received(0)));
    let head = r.head().unwrap();
    assert_eq!(head.status, 302);
    assert!(head.headers.iter().any(|(n, v)| n == "location" && v == "plain"));
    assert!(r.redirects().is_empty());
    // The loop that fails under the default policy ends at its first answer.
    let mut r = Request::open(session(), target(false, "127.0.0.1", port, "GET", "/loop")).unwrap();
    r.redirect_policy = Redirects::Never;
    let (r, a) = run(&e, r, Op::Send { headers: String::new(), body: Vec::new(), more: 0 });
    a.unwrap();
    let (r, a) = run(&e, r, Op::Receive);
    assert_eq!(a, Ok(Answer::Received(0)));
    assert_eq!(r.head().unwrap().status, 302);
}

#[test]
fn timeouts_and_refusals() {
    let port = http_server();
    let s = session();
    *s.timeouts.lock().unwrap() = Timeouts { receive: 300, ..Timeouts::DEFAULT };
    let t0 = Instant::now();
    let slow = fetch(&s, target(false, "127.0.0.1", port, "GET", "/slow"), "", b"");
    assert_eq!(slow.err(), Some(Fail::err(error::TIMEOUT)));
    assert!(t0.elapsed() < Duration::from_millis(1400));
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let refused = fetch(&session(), target(false, "127.0.0.1", closed, "GET", "/"), "", b"");
    assert_eq!(refused.err(), Some(Fail::err(error::CANNOT_CONNECT)));
    let garbage = fetch(&session(), target(false, "127.0.0.1", port, "GET", "/garbage"), "", b"");
    assert_eq!(garbage.err(), Some(Fail::err(error::INVALID_SERVER_RESPONSE)));
}

#[test]
fn phases_are_checked() {
    let port = http_server();
    let e = exec();
    let r = Request::open(session(), target(false, "127.0.0.1", port, "GET", "/plain")).unwrap();
    let state = Fail::err(error::INCORRECT_HANDLE_STATE);
    assert_eq!(r.check(&Op::Receive), Err(state));
    assert_eq!(r.check(&Op::Available), Err(state));
    let (r, a) = run(&e, r, Op::Receive);
    assert_eq!(a, Err(state));
    // A header line that is not one fails the call before it starts.
    assert_eq!(
        r.check(&Op::Send { headers: "no colon".into(), body: Vec::new(), more: 0 }),
        Err(Fail::err(error::INVALID_PARAMETER))
    );
    let (r, a) = run(&e, r, Op::Send { headers: String::new(), body: Vec::new(), more: 0 });
    assert_eq!(a, Ok(Answer::Sent(0)));
    assert_eq!(r.check(&Op::Send { headers: String::new(), body: Vec::new(), more: 0 }), Err(state));
    r.canceller().set();
    let (_, a) = run(&e, r, Op::Receive);
    assert_eq!(a, Err(Fail::err(error::OPERATION_CANCELLED)));
}

#[test]
fn https_with_a_trusted_test_root() {
    let p = pki(&["localhost"], false);
    let port = tls_server(p.server.clone());
    let s = session();
    s.add_root(&p.ca_der);
    let (r, body) = fetch(&s, target(true, "localhost", port, "GET", "/chunked"), "", b"").unwrap();
    assert_eq!(body, b"hello world");
    assert_eq!(r.head().unwrap().status, 200);
    let (_, big) = fetch(&s, target(true, "localhost", port, "GET", "/big"), "", b"").unwrap();
    assert_eq!(big.len(), 1_000_000);
}

#[test]
fn https_certificate_errors() {
    let p = pki(&["localhost"], false);
    let port = tls_server(p.server.clone());
    // No root: unknown issuer.
    let r = fetch(&session(), target(true, "localhost", port, "GET", "/plain"), "", b"");
    assert_eq!(r.err(), Some(Fail::Error { error: error::SECURE_FAILURE, secure: secure::INVALID_CA }));
    // The root, but the wrong name.
    let s = session();
    s.add_root(&p.ca_der);
    let r = fetch(&s, target(true, "127.0.0.1", port, "GET", "/plain"), "", b"");
    assert_eq!(r.err(), Some(Fail::Error { error: error::SECURE_FAILURE, secure: secure::CERT_CN_INVALID }));
    // Expired.
    let old = pki(&["localhost"], true);
    let port = tls_server(old.server.clone());
    let s = session();
    s.add_root(&old.ca_der);
    let r = fetch(&s, target(true, "localhost", port, "GET", "/plain"), "", b"");
    assert_eq!(r.err(), Some(Fail::Error { error: error::SECURE_FAILURE, secure: secure::CERT_DATE_INVALID }));
    // A plain server on the TLS port.
    let plain = http_server();
    let r = fetch(&s, target(true, "localhost", plain, "GET", "/plain"), "", b"").err();
    assert!(matches!(r, Some(Fail::Error { error: error::SECURE_FAILURE | error::CONNECTION_ERROR, .. })), "{r:?}");
}

#[test]
fn through_a_proxy() {
    let origin = http_server();
    let p = pki(&["localhost"], false);
    let tls = tls_server(p.server.clone());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let proxy = proxy_server(seen.clone());
    let named = Proxy::named(&format!("127.0.0.1:{proxy}"), "").unwrap();
    let s = Arc::new(Session::new(None, named, Timeouts::DEFAULT).without_host_roots());
    s.add_root(&p.ca_der);
    let (_, body) = fetch(&s, target(false, "localhost", origin, "GET", "/plain"), "", b"").unwrap();
    assert_eq!(body, b"hello");
    let (_, body) = fetch(&s, target(true, "localhost", tls, "GET", "/plain"), "", b"").unwrap();
    assert_eq!(body, b"hello");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        seen,
        [format!("GET http://localhost:{origin}/plain HTTP/1.1"), format!("CONNECT localhost:{tls} HTTP/1.1")]
    );
}

#[test]
fn proxy_rules() {
    let p = Proxy::named("http=a:1 https=b:2", "<local>;*.example.org").unwrap();
    let u = |s: &str| Url::parse(s).unwrap();
    assert_eq!(p.for_url(&u("http://x.test/")), Some(&Server { host: "a".into(), port: 1 }));
    assert_eq!(p.for_url(&u("https://x.test/")), Some(&Server { host: "b".into(), port: 2 }));
    assert_eq!(p.for_url(&u("http://intranet/")), None);
    assert_eq!(p.for_url(&u("http://www.example.org/")), None);
    let env = Proxy::from_env(|n| match n {
        "https_proxy" => Some("http://p:3128".into()),
        "NO_PROXY" => Some("localhost,.corp".into()),
        _ => None,
    });
    assert_eq!(env.for_url(&u("https://x.test/")), Some(&Server { host: "p".into(), port: 3128 }));
    assert_eq!(env.for_url(&u("http://x.test/")), None);
    assert_eq!(env.for_url(&u("https://localhost/")), None);
    assert_eq!(env.for_url(&u("https://a.corp/")), None);
    assert!(Proxy::named("", "").is_none());
}

#[test]
fn urls_join_and_targets() {
    let base = Url::parse("https://h.test:8443/a/b/c?q=1").unwrap();
    assert_eq!(base.authority(), "h.test:8443");
    assert_eq!(base.join("d").unwrap().text(), "https://h.test:8443/a/b/d");
    assert_eq!(base.join("../d?x").unwrap().text(), "https://h.test:8443/a/d?x");
    assert_eq!(base.join("/z").unwrap().text(), "https://h.test:8443/z");
    assert_eq!(base.join("//o.test/p").unwrap().text(), "https://o.test/p");
    assert_eq!(base.join("http://o.test:80/p#f").unwrap().text(), "http://o.test/p");
    assert_eq!(base.join("?y").unwrap().text(), "https://h.test:8443/a/b/c?y");
    assert!(base.join("ftp://o.test/").is_none());
    assert_eq!(Url::parse("http://[::1]:81/x").unwrap().authority(), "[::1]:81");
    let e = Escape::default();
    assert_eq!(request_target("a b/é?x y", e).unwrap(), "/a%20b/%C3%A9?x%20y");
    assert_eq!(request_target("/100%", Escape { percent: true, ..e }).unwrap(), "/100%25");
    assert_eq!(request_target("/q?a b", Escape { disable_query: true, ..e }), None);
    assert_eq!(request_target("/a b", Escape { disable: true, ..e }), None);
}

/// A server whose every connection gets a head and ten of a thousand body
/// bytes, then waits; it reports each connection's end (the client closed
/// it) on the channel.
fn stalling_server() -> (u16, mpsc::Receiver<Instant>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for s in l.incoming().flatten() {
            let tx = tx.clone();
            thread::spawn(move || {
                let mut r = BufReader::new(s.try_clone().unwrap());
                if read_request(&mut r).is_none() {
                    return;
                }
                let mut w = s;
                let _ = w.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n0123456789");
                let _ = w.flush();
                let mut sink = [0u8; 64];
                // Blocks until the client closes (or 30 s pass).
                let _ = w.set_read_timeout(Some(Duration::from_secs(30)));
                while matches!(w.read(&mut sink), Ok(n) if n > 0) {}
                let _ = tx.send(Instant::now());
            });
        }
    });
    (port, rx)
}

#[test]
fn many_concurrent_requests_run_on_one_thread() {
    // D751: 64 requests in flight at once, every future polled on the
    // reactor's one thread, no thread made per request (an IP literal
    // needs no lookup thread either).
    let port = http_server();
    let e = exec();
    let s = session();
    let (tx, rx) = mpsc::channel();
    for i in 0..64 {
        let mut r = Request::open(s.clone(), target(false, "127.0.0.1", port, "GET", "/chunked")).unwrap();
        let (e2, tx) = (e.clone(), tx.clone());
        e.spawn(async move {
            let got = fetch_on(&e2, &mut r, "", b"").await;
            let _ = tx.send((i, got));
        });
    }
    let mut seen = [false; 64];
    for _ in 0..64 {
        let (i, got) = wait(&e, &rx);
        assert_eq!(got.unwrap(), b"hello world", "request {i}");
        seen[i] = true;
    }
    assert!(seen.iter().all(|&b| b));
    assert_eq!(e.stats.poll_threads(), 1, "every task polled on the reactor's thread");
    assert_eq!(e.stats.lookups.load(Ordering::Relaxed), 0, "no lookup thread for a literal");
    assert!(e.stats.most_live.load(Ordering::Relaxed) >= 64, "all in flight at once");
    // Each request's connection task went with its request.
    let end = Instant::now() + Duration::from_secs(5);
    while e.live() != 0 && Instant::now() < end {
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(e.live(), 0);
}

#[test]
fn a_name_is_looked_up_on_a_short_lived_thread() {
    let port = http_server();
    let e = exec();
    let (_, body) = fetch_with(&e, &session(), target(false, "localhost", port, "GET", "/plain"), "", b"").unwrap();
    assert_eq!(body, b"hello");
    assert_eq!(e.stats.lookups.load(Ordering::Relaxed), 1);
}

#[test]
fn the_tls_configuration_is_built_once_off_the_executor_and_only_for_https() {
    // D1060: plain HTTP builds none; a session's first HTTPS request builds
    // it on its own thread, and the next one finds it.
    let e = exec();
    let p = pki(&["localhost"], false);
    let port = tls_server(p.server.clone());
    let s = session();
    s.add_root(&p.ca_der);
    let builds = || e.stats.tls_builds.load(Ordering::Relaxed);
    fetch_with(&e, &s, target(false, "127.0.0.1", http_server(), "GET", "/redirect"), "", b"").unwrap();
    assert_eq!(builds(), 0);
    for _ in 0..2 {
        let (_, body) = fetch_with(&e, &s, target(true, "localhost", port, "GET", "/plain"), "", b"").unwrap();
        assert_eq!(body, b"hello");
        assert_eq!(builds(), 1);
    }
    // A root added later: the next request builds it again.
    s.add_root(&p.ca_der);
    fetch_with(&e, &s, target(true, "localhost", port, "GET", "/plain"), "", b"").unwrap();
    assert_eq!(builds(), 2);
    assert_eq!(e.stats.poll_threads(), 1, "every task polled on the reactor's thread");
}

#[test]
fn cancelling_a_read_mid_body_closes_the_connection() {
    // D751 item 5: WinHttpCloseHandle drops the operation's future; the
    // connection closes and no task is left.
    let (port, ended) = stalling_server();
    let e = exec();
    let r = Request::open(session(), target(false, "127.0.0.1", port, "GET", "/")).unwrap();
    let (r, a) = run(&e, r, Op::Send { headers: String::new(), body: Vec::new(), more: 0 });
    a.unwrap();
    let (r, a) = run(&e, r, Op::Receive);
    a.unwrap();
    let (r, a) = run(&e, r, Op::Read { max: 100 });
    assert_eq!(a, Ok(Answer::Read(b"0123456789".to_vec())));
    // The next read waits for bytes that never come.
    let (tx, rx) = mpsc::channel::<()>();
    let e2 = e.clone();
    let mut r = r;
    let id = e.spawn(async move {
        let _ = r.perform(&e2, Op::Read { max: 100 }).await;
        let _ = tx.send(());
    });
    thread::sleep(Duration::from_millis(100));
    assert!(rx.try_recv().is_err(), "the read is still waiting");
    let t0 = Instant::now();
    e.cancel(id);
    let at = ended.recv_timeout(Duration::from_secs(5)).expect("the server saw the close");
    assert!(at.duration_since(t0) < Duration::from_secs(5));
    let end = Instant::now() + Duration::from_secs(5);
    while e.live() != 0 && Instant::now() < end {
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(e.live(), 0, "the request's future and its connection task are gone");
    // Its result never came: the future was dropped.
    assert!(rx.try_recv().is_err());
}

#[test]
fn timeouts_are_reactor_timeouts() {
    let port = http_server();
    let reactor = TestReactor::new();
    let e = Exec::new(reactor.clone());
    let s = session();
    *s.timeouts.lock().unwrap() = Timeouts { receive: 200, ..Timeouts::DEFAULT };
    let t0 = Instant::now();
    let slow = fetch_with(&e, &s, target(false, "127.0.0.1", port, "GET", "/slow"), "", b"");
    assert_eq!(slow.err(), Some(Fail::err(error::TIMEOUT)));
    assert!(t0.elapsed() < Duration::from_millis(1400));
    assert!(reactor.sleeps.load(Ordering::Relaxed) >= 1, "the timeout was armed on the reactor");
}

#[test]
fn without_a_reactor_the_waiter_takes_turns() {
    // No ring (MINWINE_IO_URING=off): the waiting thread runs the work.
    let port = http_server();
    let e = Exec::new(Arc::new(NoReactor));
    let (_, body) = fetch_with(&e, &session(), target(false, "127.0.0.1", port, "GET", "/chunked"), "", b"").unwrap();
    assert_eq!(body, b"hello world");
    assert!(e.stats.refused.load(Ordering::Relaxed) > 0);
}

#[test]
fn shutdown_drops_every_request() {
    // D751 item 5: process exit with requests in flight leaves nothing.
    let (port, ended) = stalling_server();
    let e = exec();
    let s = session();
    for _ in 0..4 {
        let mut r = Request::open(s.clone(), target(false, "127.0.0.1", port, "GET", "/")).unwrap();
        let e2 = e.clone();
        e.spawn(async move {
            let _ = fetch_on(&e2, &mut r, "", b"").await;
        });
    }
    // Wait for the four bodies to stall.
    thread::sleep(Duration::from_millis(300));
    assert!(e.live() >= 4);
    e.shutdown();
    assert_eq!(e.live(), 0);
    for _ in 0..4 {
        ended.recv_timeout(Duration::from_secs(5)).expect("each connection closed");
    }
    assert_eq!(e.spawn(async {}), 0, "no task starts after shutdown");
}

#[test]
fn a_task_polled_at_spawn_finishes_there_or_goes_on_with_the_executor() {
    // D1025: the first poll runs on the spawning thread. Ready there: no
    // task is left and the executor never polls it.
    let e = exec();
    let here = thread::current().id();
    let (tx, rx) = mpsc::channel();
    let t = tx.clone();
    assert_eq!(e.spawn_polled(async move { t.send(thread::current().id()).unwrap() }), 0);
    assert_eq!(rx.try_recv().unwrap(), here, "finished on the spawning thread");
    assert_eq!(e.live(), 0);
    // Pending there: the waker it registered in that poll is the task's,
    // so a wake from elsewhere has the executor poll it again.
    let flag = Arc::new(crate::rt::Signal::default());
    let f = flag.clone();
    let id = e.spawn_polled(async move {
        std::future::poll_fn(|cx| f.poll_set(cx)).await;
        tx.send(thread::current().id()).unwrap();
    });
    assert_ne!(id, 0);
    assert_eq!(e.live(), 1);
    assert!(rx.try_recv().is_err(), "still pending");
    flag.set();
    let other = wait(&e, &rx);
    assert_ne!(other, here, "the executor's thread polled it");
    let end = Instant::now() + Duration::from_secs(5);
    while e.live() != 0 {
        assert!(Instant::now() < end, "the task did not end");
        thread::sleep(Duration::from_millis(2));
    }
    // After shutdown nothing runs.
    e.shutdown();
    assert_eq!(e.spawn_polled(async { panic!("not polled") }), 0);
}

#[test]
fn a_poll_on_another_thread_never_blocks_the_reactor() {
    // The reactor's thread also serves the process's file I/O and timers: a
    // task that wakes while its spawning thread still polls it (D1025) must
    // not make that thread wait for the poll to end.
    let e = exec();
    let (polling_tx, polling) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let (done_tx, done) = mpsc::channel();
    let e2 = e.clone();
    let spawner = thread::spawn(move || {
        let mut first = true;
        e2.spawn_polled(async move {
            std::future::poll_fn(move |cx| {
                if !std::mem::take(&mut first) {
                    return std::task::Poll::Ready(());
                }
                // Its only wake, which the reactor takes during this poll.
                cx.waker().wake_by_ref();
                polling_tx.send(()).unwrap();
                let _ = released.recv();
                std::task::Poll::Pending
            })
            .await;
            done_tx.send(()).unwrap();
        })
    });
    polling.recv_timeout(Duration::from_secs(5)).expect("the first poll started");
    // Queued behind the task being polled: it runs only once the reactor's
    // thread is past that one.
    let (other_tx, other) = mpsc::channel();
    e.spawn(async move { other_tx.send(()).unwrap() });
    let ran = other.recv_timeout(Duration::from_secs(5));
    assert!(done.try_recv().is_err(), "the first task is still in its first poll");
    release.send(()).unwrap();
    assert_ne!(spawner.join().unwrap(), 0, "pending after its first poll");
    ran.expect("the reactor's thread waited for the poll on the other thread");
    // The wake that came during the poll is not lost.
    done.recv_timeout(Duration::from_secs(5)).expect("the task was polled again");
}

/// Where an operation's request and answer come back.
type Answered = mpsc::Receiver<(Request, Result<Answer, Fail>)>;

/// Start `op` on `req` with its first poll now (D1025): whether that poll
/// finished it, and where its answer comes.
fn polled(exec: &Arc<Exec>, mut req: Request, op: Op) -> (bool, Answered) {
    let (tx, rx) = mpsc::channel();
    let e = exec.clone();
    let id = exec.spawn_polled(async move {
        let r = req.perform(&e, op).await;
        let _ = tx.send((req, r));
    });
    (id == 0, rx)
}

#[test]
fn a_receive_keeps_the_body_that_came_with_its_headers() {
    // D1025: a body sent with its headers is in hyper's body channel, its
    // end too, by the time the receive completes: AVAILABLE and READ
    // complete in their first poll, and after the last byte AVAILABLE
    // answers 0 in its first poll too (plain and TLS, with a reactor and
    // without).
    let port = http_server();
    let p = pki(&["localhost"], false);
    let tls_port = tls_server(p.server.clone());
    let s = session();
    s.add_root(&p.ca_der);
    let targets =
        [target(false, "127.0.0.1", port, "GET", "/plain"), target(true, "localhost", tls_port, "GET", "/plain")];
    for (e, t) in
        [exec(), Exec::new(Arc::new(NoReactor))].into_iter().flat_map(|e| targets.clone().map(|t| (e.clone(), t)))
    {
        for _ in 0..20 {
            let r = Request::open(s.clone(), t.clone()).unwrap();
            let (r, a) = run(&e, r, Op::Send { headers: String::new(), body: Vec::new(), more: 0 });
            a.unwrap();
            let (r, a) = run(&e, r, Op::Receive);
            a.unwrap();
            let (now, rx) = polled(&e, r, Op::Available);
            assert!(now, "AVAILABLE in its first poll");
            let (r, a) = rx.try_recv().unwrap();
            assert_eq!(a, Ok(Answer::Available(5)));
            let (now, rx) = polled(&e, r, Op::Read { max: 100 });
            assert!(now, "READ in its first poll");
            let (r, a) = rx.try_recv().unwrap();
            assert_eq!(a, Ok(Answer::Read(b"hello".to_vec())));
            let (now, rx) = polled(&e, r, Op::Available);
            assert!(now, "the end in its first poll");
            assert_eq!(rx.try_recv().unwrap().1, Ok(Answer::Available(0)));
        }
    }
}

#[test]
fn a_body_sent_after_the_headers_is_waited_for() {
    // D1025: bytes that have not arrived are not waited for in the first
    // poll: it is Pending, and the answer comes when they do.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (go_tx, go_rx) = mpsc::channel::<()>();
    thread::spawn(move || {
        let Some(s) = l.incoming().flatten().next() else { return };
        let mut r = BufReader::new(s.try_clone().unwrap());
        let _ = read_request(&mut r);
        let mut w = s;
        let _ = w.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n");
        let _ = w.flush();
        if go_rx.recv().is_ok() {
            let _ = w.write_all(b"late");
        }
        let _ = go_rx.recv();
    });
    let e = exec();
    let r = Request::open(session(), target(false, "127.0.0.1", port, "GET", "/")).unwrap();
    let (r, a) = run(&e, r, Op::Send { headers: String::new(), body: Vec::new(), more: 0 });
    a.unwrap();
    let (r, a) = run(&e, r, Op::Receive);
    a.unwrap();
    let (now, rx) = polled(&e, r, Op::Available);
    assert!(!now, "Pending: nothing has arrived");
    assert!(rx.try_recv().is_err());
    go_tx.send(()).unwrap();
    let (_, a) = wait(&e, &rx);
    assert_eq!(a, Ok(Answer::Available(4)));
    let _ = go_tx.send(());
}
