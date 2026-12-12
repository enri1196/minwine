//! winhttp.dll's host side (M9 Task 46, D750).
//!
//! The guest DLL keeps the `HINTERNET` handles and runs the callbacks; the
//! NT layer's `http` module keeps a [`Session`] and a [`Request`] per
//! handle. Each operation is a future on the process's executor
//! ([`rt::Exec`]), driven on minwine's io_uring reactor through hyper's
//! runtime traits (D751): hyper's HTTP/1.1 client and rustls' TLS, no
//! tokio runtime and no host thread per request.

pub mod proxy;
pub mod request;
pub mod rt;
pub mod tls;
pub mod url;

pub use proxy::Proxy;
pub use request::{Answer, Fail, Head, Op, Redirects, Request, Session, Target};

#[cfg(test)]
mod tests;
