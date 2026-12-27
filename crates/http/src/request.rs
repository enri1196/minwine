//! A WinHTTP session and request on hyper (D750 items 4 to 6 and 13).
//!
//! Each operation is a future ([`Request::perform`]) that the process's
//! executor drives on the reactor (D751 item 1), bounded by the request's
//! timeouts. `send` connects (through the proxy, if any), completes the
//! TLS handshake and runs until the request is written; `receive` until
//! the final response's headers, following redirects; `available` and
//! `read` take the body's frames. Between operations nothing of the
//! request runs but its connection's task.

use crate::proxy::{Proxy, Server};
use crate::rt::{self, Exec, Group, ReactorTimer, Signal, TcpStream};
use crate::tls::{self, TlsStream};
use crate::url::{Escape, Url, request_target};
use bytes::Bytes;
use http::header::{self, HeaderName, HeaderValue};
use http::{Method, Response, StatusCode, Version};
use http_body::Body as _;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::client::conn::http1;
use nt_types::http::{Timeouts, error};
use nt_types::socket::{Addr, HOST_NAME, family, kind, proto};
use rustls::ClientConfig;
use rustls::pki_types::CertificateDer;
use std::collections::VecDeque;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

/// How an operation failed: a WinHTTP or Win32 error, with TLS failure
/// flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fail {
    Error { error: u32, secure: u32 },
}

impl Fail {
    pub fn err(e: u32) -> Fail {
        Fail::Error { error: e, secure: 0 }
    }
}

/// The most redirects followed (D750 item 5).
pub const MAX_REDIRECTS: usize = 10;

fn limit(ms: u32) -> Option<Duration> {
    (ms != 0).then(|| Duration::from_millis(u64::from(ms)))
}

/// `fut` bounded by `ms` (0: none) on the reactor's timer.
async fn timed<F: Future>(exec: &Arc<Exec>, ms: u32, fut: F) -> Result<F::Output, Fail> {
    rt::timeout(&ReactorTimer(exec.clone()), limit(ms), fut).await.map_err(|_| Fail::err(error::TIMEOUT))
}

/// A session: what its requests share.
#[derive(Debug)]
pub struct Session {
    pub agent: Option<String>,
    pub proxy: Proxy,
    pub timeouts: Mutex<Timeouts>,
    /// Trust the host's CA bundle (the tests turn it off).
    pub host_roots: bool,
    roots: Mutex<Vec<CertificateDer<'static>>>,
    tls: Mutex<Option<Arc<ClientConfig>>>,
}

impl Session {
    pub fn new(agent: Option<String>, proxy: Proxy, timeouts: Timeouts) -> Session {
        Session {
            agent,
            proxy,
            timeouts: Mutex::new(timeouts),
            host_roots: true,
            roots: Mutex::new(Vec::new()),
            tls: Mutex::new(None),
        }
    }

    /// Trust only the roots added with [`Session::add_root`].
    pub fn without_host_roots(mut self) -> Session {
        self.host_roots = false;
        self
    }

    /// Trust `der` too.
    pub fn add_root(&self, der: &[u8]) {
        let mut roots = lock(&self.roots);
        roots.push(CertificateDer::from(der.to_vec()));
        *lock(&self.tls) = None;
    }

    /// Build and keep the rustls configuration (the host bundle is read once
    /// per process). It may block: never on the reactor's thread. `roots`
    /// stays locked, so that a root added meanwhile drops this result; `tls`,
    /// which the reactor's thread takes, is locked only to store it.
    fn build_tls(&self) -> Arc<ClientConfig> {
        let roots = lock(&self.roots);
        let c = tls::client_config(&roots, self.host_roots);
        *lock(&self.tls) = Some(c.clone());
        c
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// `WinHttpOpenRequest`'s arguments, checked by the guest.
#[derive(Clone, Debug, Default)]
pub struct Target {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub verb: String,
    pub object: String,
    pub escape: Escape,
    pub http10: bool,
    pub referrer: Option<String>,
    pub accept: Option<String>,
    /// Whether a send may come before the response was read to its end: it is
    /// given up then (wininet, native run 52106714478, D1417).
    pub resend: bool,
}

/// The final response's head.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Head {
    pub status: u16,
    pub version: (u16, u16),
    pub reason: String,
    /// In the order hyper keeps them, names in lower case.
    pub headers: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Open,
    Sent,
    Received,
}

/// One operation of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// `WinHttpSendRequest`: extra `Name: value` lines, the body, and `more`
    /// body bytes the program declared that [`Op::Write`] gives after the
    /// send (D962; the `Content-Length` is the body's plus `more`).
    Send { headers: String, body: Vec<u8>, more: u32 },
    /// `WinHttpWriteData`: the next of the body's declared bytes (D962).
    Write { data: Vec<u8> },
    /// `WinHttpReceiveResponse`.
    Receive,
    /// `WinHttpQueryDataAvailable`.
    Available,
    /// `WinHttpReadData`: at most `max` bytes.
    Read { max: usize },
}

/// What an operation that succeeded gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The body bytes written.
    Sent(u32),
    /// The redirects followed.
    Received(u32),
    /// The bytes available, 0 at the end.
    Available(u32),
    /// The bytes read, empty at the end.
    Read(Vec<u8>),
    /// The body bytes written.
    Written(u32),
}

/// The body bytes [`Op::Write`] gives after the send (D962), queued for
/// hyper, which takes them as the request's body.
#[derive(Debug, Default)]
struct Feed {
    st: Mutex<FeedState>,
}

#[derive(Debug, Default)]
struct FeedState {
    chunks: VecDeque<Bytes>,
    /// Every declared byte was queued, or the response was asked for.
    ended: bool,
    /// hyper, waiting for the next chunk.
    reader: Option<std::task::Waker>,
    /// A write, waiting for hyper to take its chunk.
    writer: Option<std::task::Waker>,
}

impl Feed {
    /// Queue `b`; `last` ends the body after it.
    fn push(&self, b: Bytes, last: bool) {
        let mut st = lock(&self.st);
        if !b.is_empty() {
            st.chunks.push_back(b);
        }
        st.ended |= last;
        if let Some(w) = st.reader.take() {
            w.wake();
        }
    }

    /// No more bytes come.
    fn end(&self) {
        self.push(Bytes::new(), true);
    }

    /// Ready once hyper took every queued chunk.
    fn poll_taken(&self, cx: &mut Context<'_>) -> Poll<()> {
        let mut st = lock(&self.st);
        if st.chunks.is_empty() {
            return Poll::Ready(());
        }
        st.writer = Some(cx.waker().clone());
        Poll::Pending
    }

    fn poll_next(&self, cx: &mut Context<'_>) -> Poll<Option<Bytes>> {
        let mut st = lock(&self.st);
        if let Some(b) = st.chunks.pop_front() {
            if st.chunks.is_empty()
                && let Some(w) = st.writer.take()
            {
                w.wake();
            }
            return Poll::Ready(Some(b));
        }
        if st.ended {
            return Poll::Ready(None);
        }
        st.reader = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// A request's body: whole at the send, or fed by writes after it with
/// its declared length (D962).
enum OutBody {
    Whole(Full<Bytes>),
    Fed { feed: Arc<Feed>, total: u64 },
}

impl http_body::Body for OutBody {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Bytes>, Self::Error>>> {
        match self.get_mut() {
            OutBody::Whole(b) => Pin::new(b).poll_frame(cx),
            OutBody::Fed { feed, .. } => feed.poll_next(cx).map(|b| b.map(|b| Ok(http_body::Frame::data(b)))),
        }
    }

    fn is_end_stream(&self) -> bool {
        match self {
            OutBody::Whole(b) => b.is_end_stream(),
            OutBody::Fed { .. } => false,
        }
    }

    fn size_hint(&self) -> http_body::SizeHint {
        match self {
            OutBody::Whole(b) => b.size_hint(),
            OutBody::Fed { total, .. } => http_body::SizeHint::with_exact(*total),
        }
    }
}

/// The I/O hyper gets: plain, TLS, or TLS through a proxy tunnel.
enum Io {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
    Tunnel(Box<TlsStream<hyper::upgrade::Upgraded>>),
}

/// hyper's I/O, noting when the request has been written: a write, then a
/// successful flush (hyper writes the head and a whole body before it
/// flushes; D750 item 4).
struct Marked {
    io: Io,
    sent: Arc<Signal>,
    wrote: bool,
}

macro_rules! each {
    ($io:expr, $s:ident => $e:expr) => {
        match $io {
            Io::Plain($s) => {
                let $s = Pin::new($s);
                $e
            }
            Io::Tls($s) => {
                let $s = Pin::new(&mut **$s);
                $e
            }
            Io::Tunnel($s) => {
                let $s = Pin::new(&mut **$s);
                $e
            }
        }
    };
}

impl hyper::rt::Read for Marked {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: hyper::rt::ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        each!(&mut me.io, s => s.poll_read(cx, buf))
    }
}

impl hyper::rt::Write for Marked {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, data: &[u8]) -> Poll<io::Result<usize>> {
        let me = self.get_mut();
        let r = each!(&mut me.io, s => s.poll_write(cx, data));
        if matches!(r, Poll::Ready(Ok(n)) if n > 0) {
            me.wrote = true;
        }
        r
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        let r = each!(&mut me.io, s => s.poll_flush(cx));
        if matches!(r, Poll::Ready(Ok(()))) && me.wrote {
            me.sent.set();
        }
        r
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        each!(&mut me.io, s => s.poll_shutdown(cx))
    }
}

type Pending = Pin<Box<dyn Future<Output = hyper::Result<Response<Incoming>>> + Send>>;

/// A connection with a request on it. Dropping it cancels its tasks.
struct Live {
    group: Group,
    sent: Arc<Signal>,
    response: Pending,
    /// Kept so the connection stays open while the response is read.
    sender: http1::SendRequest<OutBody>,
    /// An answer that came before the request was seen written.
    early: Option<hyper::Result<Response<Incoming>>>,
}

/// Which redirects a request follows (D835): WinHTTP's
/// `WINHTTP_OPTION_REDIRECT_POLICY` and `WINHTTP_DISABLE_REDIRECTS`,
/// wininet's `INTERNET_FLAG_NO_AUTO_REDIRECT` and
/// `INTERNET_FLAG_IGNORE_REDIRECT_TO_HTTP`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Redirects {
    /// None: the redirect response is the final response.
    Never,
    /// Every one but HTTPS to HTTP (Windows' default, D750 item 5).
    #[default]
    NotToHttp,
    /// Every one.
    Always,
}

/// One WinHTTP request.
pub struct Request {
    session: Arc<Session>,
    pub timeouts: Timeouts,
    pub redirect_policy: Redirects,
    target: Target,
    url: Url,
    method: Method,
    extra: Vec<(HeaderName, HeaderValue)>,
    body: Bytes,
    /// The body bytes the program declared and has not written yet, and
    /// the feed they go through (D962).
    more: u64,
    feed: Option<Arc<Feed>>,
    /// The bytes written after the send, for a redirect that sends the
    /// body again.
    written: Vec<Bytes>,
    phase: Phase,
    live: Option<Live>,
    head: Option<Head>,
    body_in: Option<Incoming>,
    /// The connection's tasks behind `body_in`.
    reader: Option<Group>,
    buf: VecDeque<Bytes>,
    eof: bool,
    /// How the body's connection failed. Every later read fails so too: a
    /// body that was cut off never looks like one that ended (D1352).
    broken: Option<Fail>,
    redirects: Vec<String>,
    request_text: String,
    cancel: Arc<Signal>,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Request").field("url", &self.url).field("phase", &self.phase).finish_non_exhaustive()
    }
}

/// An IP literal as its address, without a lookup (D751 item 1).
fn literal(host: &str) -> Option<Addr> {
    let mut a = Addr::default();
    match host.parse::<std::net::IpAddr>().ok()? {
        std::net::IpAddr::V4(v4) => {
            a.family = family::V4;
            a.ip[..4].copy_from_slice(&v4.octets());
        }
        std::net::IpAddr::V6(v6) => {
            a.family = family::V6;
            a.ip = v6.octets();
        }
    }
    Some(a)
}

/// glibc's resolver on a short-lived host thread (D750 item 3); `MINWINE`
/// is the host's own node name, then loopback (D749 item 10).
async fn resolve(exec: &Arc<Exec>, host: &str) -> Result<Vec<Addr>, u32> {
    if let Some(a) = literal(host) {
        return Ok(vec![a]);
    }
    exec.stats.lookups.fetch_add(1, Ordering::Relaxed);
    let host = host.to_string();
    rt::off_thread("winhttp-resolve", move || lookup(&host)).await.unwrap_or(Err(error::INTERNAL_ERROR))
}

/// `session`'s rustls configuration. The first one is built on a
/// short-lived host thread (D1060): it reads the host's CA bundle, which
/// neither the calling guest thread nor the reactor's waits for.
async fn tls_config(exec: &Arc<Exec>, session: &Arc<Session>) -> Result<Arc<ClientConfig>, Fail> {
    let built = lock(&session.tls).clone();
    if let Some(c) = built {
        return Ok(c);
    }
    exec.stats.tls_builds.fetch_add(1, Ordering::Relaxed);
    let s = session.clone();
    rt::off_thread("winhttp-tls", move || s.build_tls()).await.map_err(|_| Fail::err(error::INTERNAL_ERROR))
}

fn lookup(host: &str) -> Result<Vec<Addr>, u32> {
    let get = |h: &str| sys::resolver::getaddrinfo(Some(h), None, 0, family::UNSPEC, kind::STREAM, proto::TCP);
    let r = if host.eq_ignore_ascii_case(HOST_NAME) {
        sys::resolver::node_name().and_then(|n| get(&n).ok()).map_or_else(|| get("localhost"), Ok)
    } else {
        get(host)
    };
    match r {
        Ok(res) if !res.entries.is_empty() => Ok(res.entries.into_iter().map(|e| e.3).collect()),
        _ => Err(error::NAME_NOT_RESOLVED),
    }
}

/// A hyper error as WinHTTP's (D750 item 13).
fn hyper_fail(e: &hyper::Error) -> Fail {
    if e.is_parse() || e.is_parse_status() {
        Fail::err(error::INVALID_SERVER_RESPONSE)
    } else {
        Fail::err(error::CONNECTION_ERROR)
    }
}

/// An I/O error during the TLS handshake as WinHTTP's (D750 item 7).
fn handshake_fail(e: &io::Error) -> Fail {
    match tls::tls_failure(e) {
        Some(t) => Fail::Error { error: error::SECURE_FAILURE, secure: tls::secure_flags(t) },
        None => Fail::err(error::CONNECTION_ERROR),
    }
}

/// A `CONNECT` tunnel to `authority` through the proxy on `tcp`. (Not a
/// method: a future that borrows the request would need it `Sync`.)
async fn tunnel(
    exec: &Arc<Exec>,
    group: &Group,
    tcp: TcpStream,
    t: Timeouts,
    authority: String,
    agent: Option<String>,
) -> Result<hyper::upgrade::Upgraded, Fail> {
    let (mut sender, conn) = timed(exec, t.send, http1::Builder::new().handshake::<_, Full<Bytes>>(tcp))
        .await?
        .map_err(|e| hyper_fail(&e))?;
    hyper::rt::Executor::execute(group, async move {
        let _ = conn.with_upgrades().await;
    });
    let mut b = http::Request::builder().method(Method::CONNECT).uri(authority.as_str());
    b = b.header(header::HOST, authority.as_str());
    if let Some(a) = &agent {
        b = b.header(header::USER_AGENT, a.as_str());
    }
    let req = b.body(Full::new(Bytes::new())).map_err(|_| Fail::err(error::INVALID_URL))?;
    let resp = timed(exec, t.receive, sender.send_request(req)).await?.map_err(|_| Fail::err(error::CANNOT_CONNECT))?;
    if !resp.status().is_success() {
        return Err(Fail::err(error::CANNOT_CONNECT));
    }
    timed(exec, t.receive, hyper::upgrade::on(resp)).await?.map_err(|_| Fail::err(error::CANNOT_CONNECT))
}

/// `Name: value` lines (CRLF or LF separated) as headers.
pub fn parse_headers(text: &str) -> Result<Vec<(HeaderName, HeaderValue)>, u32> {
    let mut v = Vec::new();
    for line in text.split('\n').map(|l| l.trim_end_matches('\r')) {
        if line.trim().is_empty() {
            continue;
        }
        let (name, value) = line.split_once(':').ok_or(error::INVALID_PARAMETER)?;
        let name = HeaderName::from_bytes(name.trim().as_bytes()).map_err(|_| error::INVALID_PARAMETER)?;
        let value = HeaderValue::from_str(value.trim()).map_err(|_| error::INVALID_PARAMETER)?;
        v.push((name, value));
    }
    Ok(v)
}

impl Request {
    /// `WinHttpOpenRequest` on `session` (D750 item 4): nothing touches
    /// the network. `Err` is a WinHTTP error.
    pub fn open(session: Arc<Session>, target: Target) -> Result<Request, u32> {
        let method = Method::from_bytes(target.verb.as_bytes()).map_err(|_| error::INVALID_PARAMETER)?;
        let path = request_target(&target.object, target.escape).ok_or(error::INVALID_URL)?;
        if path.parse::<http::uri::PathAndQuery>().is_err() {
            return Err(error::INVALID_URL);
        }
        let host = target.host.trim_start_matches('[').trim_end_matches(']').to_string();
        if host.is_empty() {
            return Err(error::INVALID_URL);
        }
        let url = Url { secure: target.secure, host, port: target.port, target: path };
        let timeouts = *lock(&session.timeouts);
        Ok(Request {
            session,
            timeouts,
            redirect_policy: Redirects::default(),
            url,
            method,
            target,
            extra: Vec::new(),
            body: Bytes::new(),
            more: 0,
            feed: None,
            written: Vec::new(),
            phase: Phase::Open,
            live: None,
            head: None,
            body_in: None,
            reader: None,
            buf: VecDeque::new(),
            eof: false,
            broken: None,
            redirects: Vec::new(),
            request_text: String::new(),
            cancel: Arc::default(),
        })
    }

    /// The cancel that ends this request's operation in progress.
    pub fn canceller(&self) -> Arc<Signal> {
        self.cancel.clone()
    }

    /// The session.
    pub fn session(&self) -> &Arc<Session> {
        &self.session
    }

    /// The URL now (after redirects).
    pub fn url(&self) -> &Url {
        &self.url
    }

    /// The final response's head, once received.
    pub fn head(&self) -> Option<&Head> {
        self.head.as_ref()
    }

    /// The redirects followed, as URLs.
    pub fn redirects(&self) -> &[String] {
        &self.redirects
    }

    /// The last request as sent: its request line and headers, CRLF ended.
    pub fn request_text(&self) -> &str {
        &self.request_text
    }

    fn reset(&mut self) {
        self.live = None;
        self.head = None;
        self.body_in = None;
        self.reader = None;
        self.buf.clear();
        self.eof = false;
        self.broken = None;
        self.redirects.clear();
    }

    /// The checks a call makes before its operation starts (D751 item 3):
    /// the request's state and the arguments.
    pub fn check(&self, op: &Op) -> Result<(), Fail> {
        if self.cancel.is_set() {
            return Err(Fail::err(error::OPERATION_CANCELLED));
        }
        let state = || Fail::err(error::INCORRECT_HANDLE_STATE);
        match op {
            Op::Send { headers, body, more } => {
                // A new send after a whole response, or one that broke off:
                // the request starts again.
                let over = self.eof || self.broken.is_some() || self.target.resend;
                if self.phase == Phase::Sent || (self.phase == Phase::Received && !over) {
                    return Err(state());
                }
                let extra = parse_headers(headers).map_err(Fail::err)?;
                if (!body.is_empty() || *more > 0) && extra.iter().any(|(n, _)| n == header::TRANSFER_ENCODING) {
                    return Err(Fail::err(error::INVALID_PARAMETER));
                }
            }
            // Only the bytes the send declared, after it (D962, inferred).
            Op::Write { .. } if self.phase != Phase::Sent || self.feed.is_none() || self.more == 0 => {
                return Err(state());
            }
            Op::Write { data } if data.len() as u64 > self.more => {
                return Err(Fail::err(error::INVALID_PARAMETER));
            }
            Op::Receive if self.phase != Phase::Sent => return Err(state()),
            Op::Available | Op::Read { .. } if self.phase != Phase::Received => return Err(state()),
            _ => {}
        }
        Ok(())
    }

    /// Run `op` to its end on `exec` (D751 item 1), unless the request is
    /// cancelled first.
    pub async fn perform(&mut self, exec: &Arc<Exec>, op: Op) -> Result<Answer, Fail> {
        self.check(&op)?;
        let cancel = self.cancel.clone();
        let run = async {
            match op {
                Op::Send { headers, body, more } => self.send(exec, &headers, body, more).await.map(Answer::Sent),
                Op::Write { data } => self.write(exec, data).await.map(Answer::Written),
                Op::Receive => self.receive(exec).await.map(Answer::Received),
                Op::Available => self.available(exec).await.map(Answer::Available),
                Op::Read { max } => self.read(exec, max).await.map(Answer::Read),
            }
        };
        rt::unless(&cancel, run).await.unwrap_or(Err(Fail::err(error::OPERATION_CANCELLED)))
    }

    /// `WinHttpSendRequest`: `headers` are extra `Name: value` lines;
    /// `more` body bytes come by [`Request::write`] (D962). Returns the
    /// body bytes written.
    async fn send(&mut self, exec: &Arc<Exec>, headers: &str, body: Vec<u8>, more: u32) -> Result<u32, Fail> {
        self.extra = parse_headers(headers).map_err(Fail::err)?;
        self.reset();
        self.body = Bytes::from(body);
        self.more = u64::from(more);
        self.feed = (more > 0).then(Arc::default);
        self.written.clear();
        let n = self.body.len() as u32;
        self.establish(exec).await?;
        self.phase = Phase::Sent;
        Ok(n)
    }

    /// `WinHttpWriteData` (D962): `data` goes to the body's feed; done once
    /// hyper took it, or once the server answered first. Returns the bytes
    /// written.
    async fn write(&mut self, exec: &Arc<Exec>, data: Vec<u8>) -> Result<u32, Fail> {
        let state = || Fail::err(error::INCORRECT_HANDLE_STATE);
        let feed = self.feed.clone().ok_or_else(state)?;
        let ms = self.timeouts.send;
        let n = data.len();
        let b = Bytes::from(data);
        self.more = self.more.saturating_sub(n as u64);
        self.written.push(b.clone());
        feed.push(b, self.more == 0);
        let live = self.live.as_mut().ok_or_else(state)?;
        let Live { response, early, .. } = live;
        timed(
            exec,
            ms,
            std::future::poll_fn(|cx| {
                if early.is_none()
                    && let Poll::Ready(r) = response.as_mut().poll(cx)
                {
                    *early = Some(r);
                }
                if early.is_some() {
                    return Poll::Ready(());
                }
                feed.poll_taken(cx)
            }),
        )
        .await?;
        if let Some(Err(e)) = early {
            return Err(hyper_fail(e));
        }
        Ok(n as u32)
    }

    /// Connect to the URL now, start the request on it, and run until it
    /// is written.
    async fn establish(&mut self, exec: &Arc<Exec>) -> Result<(), Fail> {
        let group = Group::new(exec);
        let t = self.timeouts;
        let proxy = self.session.proxy.for_url(&self.url).cloned();
        let (host, port) = match &proxy {
            Some(Server { host, port }) => (host.clone(), *port),
            None => (self.url.host.clone(), self.url.port),
        };
        let addrs = timed(exec, t.resolve, resolve(exec, &host)).await?.map_err(Fail::err)?;
        let mut tcp = None;
        let mut last = Fail::err(error::CANNOT_CONNECT);
        for a in addrs {
            let mut a = a;
            a.port = port;
            match timed(exec, t.connect, TcpStream::connect(exec, &a)).await {
                Ok(Ok(s)) => {
                    tcp = Some(s);
                    break;
                }
                Ok(Err(_)) => last = Fail::err(error::CANNOT_CONNECT),
                Err(f) => last = f,
            }
        }
        let tcp = tcp.ok_or(last)?;
        let io = match (self.url.secure, &proxy) {
            (false, _) => Io::Plain(tcp),
            (true, None) => {
                let config = tls_config(exec, &self.session).await?;
                let mut s = TlsStream::new(tcp, config, &self.url.host).map_err(|e| handshake_fail(&e))?;
                timed(exec, t.send, std::future::poll_fn(|cx| s.poll_handshake(cx)))
                    .await?
                    .map_err(|e| handshake_fail(&e))?;
                Io::Tls(Box::new(s))
            }
            (true, Some(_)) => {
                let agent = self.session.agent.clone();
                let up = tunnel(exec, &group, tcp, t, self.url.host_port(), agent).await?;
                let config = tls_config(exec, &self.session).await?;
                let mut s = TlsStream::new(up, config, &self.url.host).map_err(|e| handshake_fail(&e))?;
                timed(exec, t.send, std::future::poll_fn(|cx| s.poll_handshake(cx)))
                    .await?
                    .map_err(|e| handshake_fail(&e))?;
                Io::Tunnel(Box::new(s))
            }
        };
        let sent = Arc::new(Signal::default());
        let marked = Marked { io, sent: sent.clone(), wrote: false };
        let (sender, conn) =
            timed(exec, t.send, http1::Builder::new().title_case_headers(true).handshake::<_, OutBody>(marked))
                .await?
                .map_err(|e| hyper_fail(&e))?;
        hyper::rt::Executor::execute(&group, async move {
            let _ = conn.await;
        });
        let req = self.build(proxy.is_some() && !self.url.secure)?;
        let mut sender = sender;
        let response: Pending = Box::pin(sender.send_request(req));
        let mut live = Live { group, sent, response, sender, early: None };
        let Live { sent, response, .. } = &mut live;
        let early = timed(
            exec,
            t.send,
            std::future::poll_fn(|cx| {
                if let Poll::Ready(r) = response.as_mut().poll(cx) {
                    return Poll::Ready(Some(r));
                }
                sent.poll_set(cx).map(|()| None)
            }),
        )
        .await?;
        if let Some(Err(e)) = &early {
            return Err(hyper_fail(e));
        }
        live.early = early;
        self.live = Some(live);
        Ok(())
    }

    /// The request for the URL now; `absolute` for a plain proxy.
    fn build(&mut self, absolute: bool) -> Result<http::Request<OutBody>, Fail> {
        let uri = if absolute { self.url.text() } else { self.url.target.clone() };
        let version = if self.target.http10 { Version::HTTP_10 } else { Version::HTTP_11 };
        let mut b = http::Request::builder().method(self.method.clone()).uri(uri.as_str()).version(version);
        let mut lines: Vec<(String, String)> = Vec::new();
        let has = |n: &HeaderName| self.extra.iter().any(|(e, _)| e == n);
        let mut add = |n: &str, v: String| lines.push((n.to_string(), v));
        if !has(&header::HOST) {
            add("Host", self.url.authority());
        }
        if let Some(a) = &self.session.agent
            && !has(&header::USER_AGENT)
        {
            add("User-Agent", a.clone());
        }
        if let Some(a) = &self.target.accept
            && !has(&header::ACCEPT)
        {
            add("Accept", a.clone());
        }
        if let Some(r) = &self.target.referrer
            && !has(&header::REFERER)
        {
            add("Referer", r.clone());
        }
        for (n, v) in &self.extra {
            add(n.as_str(), v.to_str().unwrap_or_default().to_string());
        }
        let total = self.body.len() as u64 + self.more;
        let wants_length = total > 0 || matches!(self.method, Method::POST | Method::PUT);
        if wants_length && !has(&header::CONTENT_LENGTH) && !has(&header::TRANSFER_ENCODING) {
            add("Content-Length", total.to_string());
        }
        let mut text =
            format!("{} {} {}\r\n", self.method, uri, if self.target.http10 { "HTTP/1.0" } else { "HTTP/1.1" });
        for (n, v) in &lines {
            b = b.header(n.as_str(), v.as_str());
            text.push_str(&format!("{n}: {v}\r\n"));
        }
        self.request_text = text;
        let body = match &self.feed {
            Some(feed) => {
                feed.push(self.body.clone(), self.more == 0);
                OutBody::Fed { feed: feed.clone(), total }
            }
            None => OutBody::Whole(Full::new(self.body.clone())),
        };
        b.body(body).map_err(|_| Fail::err(error::INVALID_PARAMETER))
    }

    /// The URL a response redirects to, if it is followed under the
    /// request's policy (D750 item 5, D835).
    fn redirect(&self, resp: &Response<Incoming>) -> Option<Url> {
        if self.redirect_policy == Redirects::Never || !matches!(resp.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            return None;
        }
        let loc = resp.headers().get(header::LOCATION)?.to_str().ok()?;
        let next = self.url.join(loc)?;
        let downgrade = self.url.secure && !next.secure;
        (!downgrade || self.redirect_policy == Redirects::Always).then_some(next)
    }

    /// `WinHttpReceiveResponse`: the final response's headers. Returns the
    /// redirects followed.
    async fn receive(&mut self, exec: &Arc<Exec>) -> Result<u32, Fail> {
        let r = self.receive_inner(exec).await;
        if r.is_err() {
            self.live = None;
            self.phase = Phase::Open;
        }
        r
    }

    async fn receive_inner(&mut self, exec: &Arc<Exec>) -> Result<u32, Fail> {
        // The response ends the body's writes (Learn, WinHttpWriteData);
        // bytes the program declared and did not write leave the body
        // short, which hyper fails (D962, inferred).
        if let Some(f) = self.feed.take() {
            f.end();
            let mut whole = self.body.to_vec();
            for w in self.written.drain(..) {
                whole.extend_from_slice(&w);
            }
            // A redirect that sends the body again sends what was written.
            self.body = Bytes::from(whole);
            self.more = 0;
        }
        loop {
            let mut live = self.live.take().ok_or(Fail::err(error::INCORRECT_HANDLE_STATE))?;
            let resp = match live.early.take() {
                Some(r) => r,
                None => timed(exec, self.timeouts.receive, live.response.as_mut()).await?,
            }
            .map_err(|e| hyper_fail(&e))?;
            if let Some(next) = self.redirect(&resp) {
                if self.redirects.len() >= MAX_REDIRECTS {
                    return Err(Fail::err(error::REDIRECT_FAILED));
                }
                let status = resp.status();
                drop(resp);
                drop(live);
                self.redirects.push(next.text());
                self.url = next;
                if matches!(status, StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND | StatusCode::SEE_OTHER)
                    && self.method != Method::HEAD
                {
                    if self.method != Method::GET {
                        self.method = Method::GET;
                    }
                    self.body = Bytes::new();
                    self.extra.retain(|(n, _)| n != header::CONTENT_LENGTH && n != header::CONTENT_TYPE);
                }
                self.establish(exec).await?;
                continue;
            }
            let (parts, body) = resp.into_parts();
            let reason = parts
                .extensions
                .get::<hyper::ext::ReasonPhrase>()
                .map(|r| String::from_utf8_lossy(r.as_bytes()).into_owned())
                .or_else(|| parts.status.canonical_reason().map(str::to_string))
                .unwrap_or_default();
            let version = match parts.version {
                Version::HTTP_10 => (1, 0),
                Version::HTTP_09 => (0, 9),
                _ => (1, 1),
            };
            let headers = parts
                .headers
                .iter()
                .map(|(n, v)| (n.as_str().to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
                .collect();
            self.head = Some(Head { status: parts.status.as_u16(), version, reason, headers });
            self.eof = self.method == Method::HEAD || body.is_end_stream();
            self.body_in = Some(body);
            // The sender stays alive with the connection's tasks: dropping
            // it now would let the connection close before the body is read.
            let Live { group, sender, .. } = live;
            hyper::rt::Executor::execute(&group, async move {
                let _keep = sender;
                std::future::pending::<()>().await;
            });
            self.reader = Some(group);
            self.phase = Phase::Received;
            return Ok(self.redirects.len() as u32);
        }
    }

    /// Wait for one more body frame, unless the end is reached.
    async fn fill(&mut self, exec: &Arc<Exec>) -> Result<(), Fail> {
        let ms = self.timeouts.receive;
        while self.buf.is_empty() && !self.eof {
            if let Some(f) = self.broken {
                return Err(f);
            }
            if self.reader.is_none() {
                return Err(Fail::err(error::INCORRECT_HANDLE_STATE));
            }
            let Some(body) = self.body_in.as_mut() else {
                self.eof = true;
                break;
            };
            let frame = timed(exec, ms, std::future::poll_fn(|cx| Pin::new(&mut *body).poll_frame(cx))).await?;
            match frame {
                None => {
                    self.eof = true;
                    // The connection's tasks go: its socket closes.
                    self.reader = None;
                }
                Some(Ok(f)) => {
                    if let Ok(d) = f.into_data()
                        && !d.is_empty()
                    {
                        self.buf.push_back(d);
                    }
                }
                Some(Err(e)) => {
                    let f = hyper_fail(&e);
                    self.broken = Some(f);
                    return Err(f);
                }
            }
        }
        Ok(())
    }

    /// `WinHttpQueryDataAvailable`: the bytes buffered, after waiting for
    /// some if none are (0 at the end).
    async fn available(&mut self, exec: &Arc<Exec>) -> Result<u32, Fail> {
        self.fill(exec).await?;
        Ok(self.buf.iter().map(Bytes::len).sum::<usize>().min(u32::MAX as usize) as u32)
    }

    /// `WinHttpReadData`: at most `max` body bytes, after waiting for some
    /// if none are buffered (empty at the end).
    async fn read(&mut self, exec: &Arc<Exec>, max: usize) -> Result<Vec<u8>, Fail> {
        if max == 0 {
            return Ok(Vec::new());
        }
        self.fill(exec).await?;
        let mut out = Vec::new();
        while out.len() < max {
            let Some(front) = self.buf.front_mut() else { break };
            let n = front.len().min(max - out.len());
            out.extend_from_slice(&front.split_to(n));
            if front.is_empty() {
                self.buf.pop_front();
            }
        }
        Ok(out)
    }
}
