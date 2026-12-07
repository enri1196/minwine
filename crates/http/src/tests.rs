//! Host tests against local servers only (no network; CI has none): a
//! loopback HTTP/1.1 server, a TLS server with a test CA generated here
//! (rcgen), and a proxy. A thread-based [`Reactor`] and a thread-parking
//! [`Park`] stand in for the NT layer's.

use crate::proxy::{Proxy, Server};
use crate::request::{Env, Fail, Request, Session, Target};
use crate::rt::{Park, Reactor, Sink, Stopped};
use crate::url::{Escape, Url, request_target};
use nt_types::http::{Timeouts, error, secure};
use rcgen::{CertificateParams, CertifiedIssuer, DnType, KeyPair};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Wake, Waker};
use std::thread;
use std::time::{Duration, Instant};

/// Each poll and timeout on its own thread.
#[derive(Debug, Default)]
struct ThreadReactor {
    next: AtomicU64,
    gone: Mutex<HashMap<u64, Arc<AtomicBool>>>,
}

impl ThreadReactor {
    fn arm(&self, run: impl FnOnce(&AtomicBool) + Send + 'static, sink: Sink) -> Option<u64> {
        let key = self.next.fetch_add(1, Ordering::Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        self.gone.lock().unwrap().insert(key, stop.clone());
        thread::spawn(move || {
            run(&stop);
            sink();
        });
        Some(key)
    }
}

impl Reactor for ThreadReactor {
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
}

struct Unpark(thread::Thread, Arc<AtomicBool>);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.1.store(true, Ordering::Release);
        self.0.unpark();
    }
}

struct ThreadPark(Arc<Unpark>);

impl ThreadPark {
    fn new() -> ThreadPark {
        ThreadPark(Arc::new(Unpark(thread::current(), Arc::new(AtomicBool::new(false)))))
    }
}

impl Park for ThreadPark {
    fn waker(&self) -> Waker {
        Waker::from(self.0.clone())
    }

    fn park(&self, limit: Option<Duration>) -> Result<(), Stopped> {
        if !self.0.1.swap(false, Ordering::AcqRel) {
            match limit {
                Some(d) => thread::park_timeout(d),
                None => thread::park_timeout(Duration::from_millis(200)),
            }
            self.0.1.store(false, Ordering::Release);
        }
        Ok(())
    }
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
        let _ = write!(w, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}\r\n", body.len());
        let _ = w.write_all(body);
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
        "/loop" => simple(w, "302 Found", "Location: /loop\r\n", b""),
        "/teapot" => simple(w, "418 I'm a little teapot", "", b"short and stout"),
        "/slow" => {
            thread::sleep(Duration::from_millis(1500));
            simple(w, "200 OK", "", b"late");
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

fn env(park: &ThreadPark) -> Env<'_> {
    Env { reactor: Arc::new(ThreadReactor::default()), park }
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

/// Send, receive and read the whole body.
fn fetch(s: &Arc<Session>, t: Target, headers: &str, body: &[u8]) -> Result<(Request, Vec<u8>), Fail> {
    let park = ThreadPark::new();
    let e = env(&park);
    let mut r = Request::open(s.clone(), t).map_err(Fail::err)?;
    r.send(&e, headers, body.to_vec())?;
    r.receive(&e)?;
    let mut all = Vec::new();
    loop {
        let n = r.available(&e)?;
        let chunk = r.read(&e, (n as usize).clamp(1, 4096))?;
        if chunk.is_empty() {
            assert_eq!(n, 0);
            break;
        }
        all.extend_from_slice(&chunk);
    }
    Ok((r, all))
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
fn redirects_followed_and_bounded() {
    let port = http_server();
    let (r, body) = fetch(&session(), target(false, "127.0.0.1", port, "GET", "/redirect"), "", b"").unwrap();
    assert_eq!(body, b"hello");
    assert_eq!(r.redirects(), [format!("http://127.0.0.1:{port}/plain")]);
    let looped = fetch(&session(), target(false, "127.0.0.1", port, "GET", "/loop"), "", b"");
    assert_eq!(looped.err(), Some(Fail::err(error::REDIRECT_FAILED)));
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
    let park = ThreadPark::new();
    let e = env(&park);
    let mut r = Request::open(session(), target(false, "127.0.0.1", port, "GET", "/plain")).unwrap();
    assert_eq!(r.receive(&e), Err(Fail::err(error::INCORRECT_HANDLE_STATE)));
    assert_eq!(r.available(&e), Err(Fail::err(error::INCORRECT_HANDLE_STATE)));
    r.send(&e, "", Vec::new()).unwrap();
    assert_eq!(r.send(&e, "", Vec::new()), Err(Fail::err(error::INCORRECT_HANDLE_STATE)));
    r.canceller().cancel();
    assert_eq!(r.receive(&e), Err(Fail::err(error::OPERATION_CANCELLED)));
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
