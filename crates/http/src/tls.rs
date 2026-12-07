//! TLS through rustls' sans-I/O `ClientConnection`, as hyper's I/O over
//! any inner `hyper::rt::Read + Write` (the reactor's [`TcpStream`] or a
//! proxy tunnel) (D750 items 3 and 7).
//!
//! Ciphertext moves between the inner stream and the connection with
//! `read_tls`/`write_tls` over byte buffers; plaintext with `reader()` and
//! `writer()`. The trust roots are the host's CA bundle, loaded once per
//! process, plus the session's own (the prefix's machine root store).
//!
//! [`TcpStream`]: crate::rt::TcpStream

use nt_types::http::secure;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{CertificateError, ClientConfig, ClientConnection, RootCertStore};
use std::io::{self, Read, Write};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll, ready};

/// The host's CA bundle (`rustls-native-certs`), loaded at first use.
fn host_roots() -> &'static [CertificateDer<'static>] {
    static ROOTS: OnceLock<Vec<CertificateDer<'static>>> = OnceLock::new();
    ROOTS.get_or_init(|| rustls_native_certs::load_native_certs().certs)
}

/// A client configuration trusting the host's bundle and `extra`. Each
/// certificate that does not parse as a trust anchor is skipped.
pub fn client_config(extra: &[CertificateDer<'static>], with_host: bool) -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    if with_host {
        roots.add_parsable_certificates(host_roots().iter().cloned());
    }
    roots.add_parsable_certificates(extra.iter().cloned());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut cfg = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .expect("aws-lc-rs supports TLS 1.2 and 1.3")
        .with_root_certificates(roots)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Arc::new(cfg)
}

/// The `WINHTTP_CALLBACK_STATUS_FLAG_*` bits of a rustls failure (D750
/// item 7).
pub fn secure_flags(e: &rustls::Error) -> u32 {
    match e {
        rustls::Error::InvalidCertificate(c) => match c {
            CertificateError::UnknownIssuer => secure::INVALID_CA,
            CertificateError::Expired
            | CertificateError::ExpiredContext { .. }
            | CertificateError::NotValidYet
            | CertificateError::NotValidYetContext { .. } => secure::CERT_DATE_INVALID,
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
                secure::CERT_CN_INVALID
            }
            CertificateError::Revoked => secure::CERT_REVOKED,
            CertificateError::InvalidPurpose | CertificateError::InvalidPurposeContext { .. } => {
                secure::CERT_WRONG_USAGE
            }
            _ => secure::INVALID_CERT,
        },
        _ => secure::SECURITY_CHANNEL_ERROR,
    }
}

/// A rustls error carried through `io::Error` from the handshake.
#[derive(Debug)]
pub struct TlsFailure(pub rustls::Error);

impl std::fmt::Display for TlsFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for TlsFailure {}

/// The rustls error inside `e`, if it is one.
pub fn tls_failure(e: &io::Error) -> Option<&rustls::Error> {
    e.get_ref().and_then(|i| i.downcast_ref::<TlsFailure>()).map(|t| &t.0)
}

const CHUNK: usize = 16 * 1024;

/// TLS over `T`.
pub struct TlsStream<T> {
    io: T,
    conn: ClientConnection,
    /// Ciphertext read from `io` that rustls has not taken yet.
    incoming: Vec<u8>,
    /// Ciphertext rustls produced that `io` has not taken yet.
    outgoing: Vec<u8>,
    /// `io` reached its end.
    eof: bool,
    scratch: Vec<u8>,
}

impl<T> std::fmt::Debug for TlsStream<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TlsStream").field("eof", &self.eof).finish_non_exhaustive()
    }
}

impl<T: hyper::rt::Read + hyper::rt::Write + Unpin> TlsStream<T> {
    /// Start a client connection to `host` over `io`.
    pub fn new(io: T, config: Arc<ClientConfig>, host: &str) -> io::Result<TlsStream<T>> {
        let name =
            ServerName::try_from(host.to_string()).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let conn = ClientConnection::new(config, name).map_err(|e| io::Error::other(TlsFailure(e)))?;
        Ok(TlsStream { io, conn, incoming: Vec::new(), outgoing: Vec::new(), eof: false, scratch: Vec::new() })
    }

    /// Drive the handshake; ready when it is complete.
    pub fn poll_handshake(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        while self.conn.is_handshaking() {
            ready!(self.push(cx))?;
            if !self.conn.is_handshaking() {
                break;
            }
            if self.conn.wants_read() {
                if ready!(self.pull(cx))? == 0 && self.incoming.is_empty() && self.conn.is_handshaking() {
                    return Poll::Ready(Err(io::ErrorKind::UnexpectedEof.into()));
                }
            } else if !self.conn.wants_write() && self.outgoing.is_empty() {
                return Poll::Ready(Err(io::Error::other("the TLS handshake stalled")));
            }
        }
        self.push(cx)
    }

    /// Write rustls' pending ciphertext to `io`. Ready when all is taken.
    fn push(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        loop {
            if self.outgoing.is_empty() {
                if !self.conn.wants_write() {
                    return Poll::Ready(Ok(()));
                }
                self.conn.write_tls(&mut self.outgoing)?;
                continue;
            }
            let n = ready!(Pin::new(&mut self.io).poll_write(cx, &self.outgoing))?;
            if n == 0 {
                return Poll::Ready(Err(io::ErrorKind::WriteZero.into()));
            }
            self.outgoing.drain(..n);
        }
    }

    /// Read ciphertext from `io` and give it to rustls; the bytes read (0
    /// at the end of `io`).
    fn pull(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<usize>> {
        let n = if self.incoming.is_empty() {
            if self.eof {
                0
            } else {
                self.scratch.resize(CHUNK, 0);
                let mut rb = hyper::rt::ReadBuf::new(&mut self.scratch);
                ready!(Pin::new(&mut self.io).poll_read(cx, rb.unfilled()))?;
                let n = rb.filled().len();
                self.incoming.extend_from_slice(&self.scratch[..n]);
                if n == 0 {
                    self.eof = true;
                }
                n
            }
        } else {
            self.incoming.len()
        };
        if self.incoming.is_empty() {
            // Tell rustls the stream ended.
            let _ = self.conn.read_tls(&mut io::empty());
        } else {
            let mut src: &[u8] = &self.incoming;
            let taken = self.conn.read_tls(&mut src)?;
            self.incoming.drain(..taken);
        }
        if let Err(e) = self.conn.process_new_packets() {
            // Send the alert rustls queued, best effort.
            let _ = self.push(cx);
            return Poll::Ready(Err(io::Error::other(TlsFailure(e))));
        }
        Poll::Ready(Ok(n))
    }
}

impl<T: hyper::rt::Read + hyper::rt::Write + Unpin> hyper::rt::Read for TlsStream<T> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut buf: hyper::rt::ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        let want = buf.remaining().min(CHUNK);
        if want == 0 {
            return Poll::Ready(Ok(()));
        }
        loop {
            me.scratch.resize(CHUNK, 0);
            match me.conn.reader().read(&mut me.scratch[..want]) {
                Ok(n) => {
                    buf.put_slice(&me.scratch[..n]);
                    return Poll::Ready(Ok(()));
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                // The peer closed without close_notify: an end, as most
                // HTTP clients take it (the body's framing decides).
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Poll::Ready(Ok(())),
                Err(e) => return Poll::Ready(Err(e)),
            }
            // Pending writes (a key update's) go first; a stalled write
            // does not stop the read.
            if let Poll::Ready(Err(e)) = me.push(cx) {
                return Poll::Ready(Err(e));
            }
            if ready!(me.pull(cx))? == 0 && me.incoming.is_empty() {
                // Nothing more will come: what the reader has now is all.
                return match me.conn.reader().read(&mut me.scratch[..want]) {
                    Ok(n) => {
                        buf.put_slice(&me.scratch[..n]);
                        Poll::Ready(Ok(()))
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => Poll::Ready(Ok(())),
                    Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Poll::Ready(Ok(())),
                    Err(e) => Poll::Ready(Err(e)),
                };
            }
        }
    }
}

impl<T: hyper::rt::Read + hyper::rt::Write + Unpin> hyper::rt::Write for TlsStream<T> {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, data: &[u8]) -> Poll<io::Result<usize>> {
        let me = self.get_mut();
        // Keep rustls' buffer bounded: hand over what is queued first.
        if !me.outgoing.is_empty() || me.conn.wants_write() {
            ready!(me.push(cx))?;
        }
        let n = me.conn.writer().write(data)?;
        if let Poll::Ready(Err(e)) = me.push(cx) {
            return Poll::Ready(Err(e));
        }
        Poll::Ready(Ok(n))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        me.conn.writer().flush()?;
        ready!(me.push(cx))?;
        Pin::new(&mut me.io).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        me.conn.send_close_notify();
        ready!(me.push(cx))?;
        Pin::new(&mut me.io).poll_shutdown(cx)
    }
}
